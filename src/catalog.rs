//! Start Menu shortcut discovery for the launcher index.
//!
//! Shortcuts are indexed as paths only; launching goes through Windows' shell so `.lnk` and
//! `.url` files resolve exactly as they do from the Start Menu.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::model::{AppEntry, AppTier};

const MAX_SCAN_DEPTH: usize = 8;
const MAX_SCAN_APPS: usize = 4_000;
#[cfg_attr(target_os = "linux", allow(dead_code))]
const MAX_SCAN_ISSUES: usize = 8;

#[derive(Clone, Debug, Default)]
pub struct AppScan {
    pub apps: Vec<AppEntry>,
    pub issues: Vec<String>,
}

/// User and machine Start Menu program folders, user first so user shortcuts win duplicates.
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn start_menu_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        roots.push(
            PathBuf::from(appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }
    if let Some(programdata) = std::env::var_os("PROGRAMDATA") {
        let common = PathBuf::from(programdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs");
        if !roots.iter().any(|root| same_path(root, &common)) {
            roots.push(common);
        }
    }
    roots
}

#[cfg_attr(target_os = "linux", allow(dead_code))]
fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy()
        .eq_ignore_ascii_case(&b.to_string_lossy())
}

/// Scan the current machine's Start Menu folders (Windows) or XDG `.desktop` entries (Linux).
pub fn scan_start_menu() -> AppScan {
    #[cfg(target_os = "linux")]
    {
        scan_desktop_entries(&desktop_app_roots())
    }
    #[cfg(not(target_os = "linux"))]
    {
        let mut scan = scan_roots(&start_menu_roots());
        let packaged = scan_packaged_apps();
        for issue in packaged.issues {
            push_issue(&mut scan.issues, issue);
        }
        let mut seen_ids: HashSet<String> = scan.apps.iter().map(|a| a.id.clone()).collect();
        let mut seen_names: HashSet<String> = scan
            .apps
            .iter()
            .map(|a| a.name.to_ascii_lowercase())
            .collect();
        for (name, app_id) in packaged.entries {
            let lower = name.to_ascii_lowercase();
            if lower.is_empty() || is_non_app_shortcut(&name, None) || !seen_names.insert(lower) {
                continue;
            }
            let id = unique_app_id(&format!("uwp-{name}"), &mut seen_ids);
            let mut keywords: Vec<String> = Vec::new();
            push_keywords(&mut keywords, &name);
            keywords.push("uwp".to_owned());
            keywords.push("packaged".to_owned());
            keywords.sort();
            keywords.dedup();
            let source = format!("shell:AppsFolder\\{app_id}");
            let entry = AppEntry {
                id,
                name: name.clone(),
                path: PathBuf::from(&source),
                keywords,
                tier: classify_shortcut(&name, "lnk", &[], None, ""),
                packaged_id: Some(app_id),
                icon_key: Some(source),
            };
            scan.apps.push(entry);
        }
        scan.apps.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
                .then_with(|| a.id.cmp(&b.id))
                .then_with(|| a.path.cmp(&b.path))
        });
        scan
    }
}

/// XDG application directories ordered from highest priority (user) to lowest (system).
#[cfg(target_os = "linux")]
pub fn desktop_app_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        roots.push(PathBuf::from(xdg).join("applications"));
    }
    if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
        let h = PathBuf::from(home);
        let user_apps = h.join(".local/share/applications");
        if !roots.contains(&user_apps) {
            roots.push(user_apps);
        }
        let user_flatpak = h.join(".local/share/flatpak/exports/share/applications");
        if !roots.contains(&user_flatpak) {
            roots.push(user_flatpak);
        }
    }
    roots.push(PathBuf::from("/var/lib/flatpak/exports/share/applications"));
    roots.push(PathBuf::from("/var/lib/snapd/desktop/applications"));
    if let Some(dirs) = std::env::var_os("XDG_DATA_DIRS").filter(|v| !v.is_empty()) {
        for dir in std::env::split_paths(&dirs) {
            let apps = dir.join("applications");
            if !roots.contains(&apps) {
                roots.push(apps);
            }
        }
    }
    for sys in ["/usr/local/share/applications", "/usr/share/applications"] {
        let p = PathBuf::from(sys);
        if !roots.contains(&p) {
            roots.push(p);
        }
    }
    roots
}

/// Parse a single FreeDesktop `.desktop` file into an `AppEntry`.
#[cfg(target_os = "linux")]
pub fn parse_desktop_entry(path: &Path, content: &str, desktop_id: &str) -> Option<AppEntry> {
    let mut in_entry = false;
    let mut entry_type: Option<String> = None;
    let mut name: Option<String> = None;
    let mut generic_name: Option<String> = None;
    let mut comment: Option<String> = None;
    let mut icon: Option<String> = None;
    let mut exec_raw: Option<String> = None;
    let mut keywords_raw: Option<String> = None;
    let mut categories_raw: Option<String> = None;
    let mut flatpak_id: Option<String> = None;
    let mut no_display = false;
    let mut hidden = false;

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_entry = trimmed == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((key, val)) = trimmed.split_once('=') else {
            continue;
        };
        let val = val.trim();
        match key.trim() {
            "Type" => entry_type = Some(val.to_owned()),
            "Name" => name = Some(val.to_owned()),
            "GenericName" => generic_name = Some(val.to_owned()),
            "Comment" => comment = Some(val.to_owned()),
            "Icon" if !val.is_empty() => icon = Some(val.to_owned()),
            "Exec" if !val.is_empty() => exec_raw = Some(val.to_owned()),
            "Keywords" if !val.is_empty() => keywords_raw = Some(val.to_owned()),
            "Categories" if !val.is_empty() => categories_raw = Some(val.to_owned()),
            "X-Flatpak" if !val.is_empty() => flatpak_id = Some(val.to_owned()),
            "NoDisplay" => no_display = val.eq_ignore_ascii_case("true"),
            "Hidden" => hidden = val.eq_ignore_ascii_case("true"),
            _ => {}
        }
    }

    if entry_type.as_deref() != Some("Application") || no_display || hidden {
        return None;
    }
    let name = name?.trim().to_owned();
    if name.is_empty() {
        return None;
    }
    let _exec = exec_raw?;
    let mut keywords: Vec<String> = Vec::new();
    push_keywords(&mut keywords, &name);
    if let Some(gn) = generic_name.as_deref() {
        push_keywords(&mut keywords, gn);
    }
    if let Some(cm) = comment.as_deref() {
        push_keywords(&mut keywords, cm);
    }
    if let Some(kw) = keywords_raw.as_deref() {
        for part in kw.split(';') {
            let p = part.trim();
            if !p.is_empty() {
                keywords.push(p.to_ascii_lowercase());
            }
        }
    }
    if let Some(cats) = categories_raw.as_deref() {
        for part in cats.split(';') {
            let p = part.trim();
            if !p.is_empty() {
                keywords.push(p.to_ascii_lowercase());
            }
        }
    }
    keywords.sort();
    keywords.dedup();
    let tier = if is_non_app_shortcut(&name, None) {
        AppTier::Noise
    } else {
        AppTier::App
    };
    let id = slugify(&format!("desktop-{desktop_id}"));
    Some(AppEntry {
        id,
        name,
        path: path.to_path_buf(),
        keywords,
        tier,
        packaged_id: flatpak_id.map(|fid| format!("flatpak:{fid}")),
        icon_key: icon,
    })
}

/// Scan XDG `.desktop` roots, deduplicating by relative desktop ID so user entries win.
#[cfg(target_os = "linux")]
pub fn scan_desktop_entries(roots: &[PathBuf]) -> AppScan {
    let mut scan = AppScan::default();
    let mut seen_desktop_ids = HashSet::new();
    let mut seen_app_ids = HashSet::new();

    for root in roots {
        if !root.is_dir() {
            continue;
        }
        let mut stack = vec![(root.clone(), 0usize)];
        while let Some((dir, depth)) = stack.pop() {
            if depth > MAX_SCAN_DEPTH || scan.apps.len() >= MAX_SCAN_APPS {
                break;
            }
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Ok(meta) = fs::metadata(&path) else {
                    continue;
                };
                if meta.is_dir() {
                    stack.push((path, depth + 1));
                    continue;
                }
                if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                    continue;
                }
                let rel = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('/', "-");
                if !seen_desktop_ids.insert(rel.clone()) {
                    continue;
                }
                let Ok(content) = fs::read_to_string(&path) else {
                    continue;
                };
                if let Some(mut app) = parse_desktop_entry(&path, &content, &rel) {
                    app.id = unique_app_id(&app.id, &mut seen_app_ids);
                    scan.apps.push(app);
                    if scan.apps.len() >= MAX_SCAN_APPS {
                        break;
                    }
                }
            }
        }
    }

    scan.apps.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.id.cmp(&b.id))
            .then_with(|| a.path.cmp(&b.path))
    });
    scan
}

#[cfg_attr(target_os = "linux", allow(dead_code))]
struct PackagedScan {
    entries: Vec<(String, String)>,
    issues: Vec<String>,
}

/// Enumerate packaged apps visible in the Start Menu. Non-fatal: a failed query yields an issue
/// and the classic `.lnk`/`.url` index still works.
#[cfg_attr(target_os = "linux", allow(dead_code))]
fn scan_packaged_apps() -> PackagedScan {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let script = "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; Get-StartApps | Select-Object Name,AppID | ConvertTo-Json -Compress";
        let ps = crate::platform::windows::shell::system_binary(
            r"System32\WindowsPowerShell\v1.0\powershell.exe",
        );
        let output = Command::new(ps)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                script,
            ])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        match output {
            Ok(out) if out.status.success() => {
                let raw = String::from_utf8_lossy(&out.stdout);
                match parse_start_apps_json(&raw) {
                    Ok(entries) => PackagedScan {
                        entries,
                        issues: Vec::new(),
                    },
                    Err(err) => PackagedScan {
                        entries: Vec::new(),
                        issues: vec![format!("Start Menu (packaged apps): {err}")],
                    },
                }
            }
            Ok(out) => PackagedScan {
                entries: Vec::new(),
                issues: vec![format!(
                    "Start Menu (packaged apps): Get-StartApps exited with {}",
                    out.status
                )],
            },
            Err(err) => PackagedScan {
                entries: Vec::new(),
                issues: vec![format!(
                    "Start Menu (packaged apps): could not run PowerShell: {err}"
                )],
            },
        }
    }
    #[cfg(not(windows))]
    {
        PackagedScan {
            entries: Vec::new(),
            issues: Vec::new(),
        }
    }
}

/// Parse `Get-StartApps | ConvertTo-Json` output and keep only packaged app IDs (which contain
/// `!`). Classic Win32 entries are already indexed from Start Menu shortcuts.
#[cfg_attr(not(windows), allow(dead_code))]
fn parse_start_apps_json(raw: &str) -> Result<Vec<(String, String)>, String> {
    let trimmed = raw.trim().trim_start_matches('\u{feff}');
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let value: serde_json::Value = serde_json::from_str(trimmed)
        .map_err(|err| format!("invalid Get-StartApps JSON: {err}"))?;
    let items: Vec<&serde_json::Value> = match &value {
        serde_json::Value::Array(items) => items.iter().collect(),
        serde_json::Value::Object(_) => vec![&value],
        _ => return Err("unexpected Get-StartApps JSON shape".to_owned()),
    };
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for item in items {
        let Some(name) = item.get("Name").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(app_id) = item.get("AppID").and_then(|v| v.as_str()) else {
            continue;
        };
        let name = name.trim();
        let app_id = app_id.trim();
        if name.is_empty() || !app_id.contains('!') {
            continue;
        }
        if seen.insert(app_id.to_owned()) {
            out.push((name.to_owned(), app_id.to_owned()));
        }
    }
    Ok(out)
}

#[cfg_attr(target_os = "linux", allow(dead_code))]
const NOISE_NAME_TERMS: &[&str] = &[
    "help",
    "uninstall",
    "readme",
    "read me",
    "manual",
    "documentation",
    "module docs",
    "release notes",
    "license",
    "licence",
    "website",
    "homepage",
    "on the web",
    "faqs",
    "what is new",
    "install additional tools",
    "telemetry log",
    "sample desktop apps",
    "sample uwp apps",
    "support center",
    "support centre",
    "debuggable package manager",
];

#[cfg_attr(target_os = "linux", allow(dead_code))]
const NOISE_TARGET_EXTENSIONS: &[&str] = &[
    "chm", "htm", "html", "pdf", "txt", "md", "rtf", "doc", "docx", "hlp",
];

#[cfg_attr(target_os = "linux", allow(dead_code))]
const NOISE_TARGET_FILES: &[&str] = &["hh.exe", "winhlp32.exe", "msiexec.exe"];

#[cfg_attr(target_os = "linux", allow(dead_code))]
const TOOL_FOLDERS: &[&str] = &[
    "administrative tools",
    "visual studio tools",
    "windows kits",
    "windows software development kit",
    "windows performance toolkit",
    "microsoft office tools",
];

#[cfg_attr(target_os = "linux", allow(dead_code))]
const TOOL_NAME_TERMS: &[&str] = &[
    "private browsing",
    "command prompt for vs",
    "developer command prompt",
    "developer powershell",
    "node.js command prompt",
    "git cmd",
    "powershell ise",
    "tools for desktop apps",
    "tools for uwp apps",
    "odbc data sources",
];

#[cfg_attr(target_os = "linux", allow(dead_code))]
const SHELL_WRAPPERS: &[&str] = &["cmd.exe", "powershell.exe", "pwsh.exe", "conhost.exe"];

#[cfg_attr(target_os = "linux", allow(dead_code))]
fn is_shell_wrapper(target: &Path, args: &str) -> bool {
    let trimmed = args.trim();
    if trimmed.is_empty() {
        return false;
    }
    let file = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !SHELL_WRAPPERS.contains(&file.as_str()) {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    const WRAPPER_FLAGS: &[&str] = &[
        "/k",
        "/c",
        "-k",
        "-c",
        "-command",
        "-encodedcommand",
        "-file",
        "-noexit",
    ];
    const SCRIPT_EXTS: &[&str] = &[".bat", ".cmd", ".ps1", ".psm1"];
    lower
        .split_whitespace()
        .any(|tok| WRAPPER_FLAGS.contains(&tok))
        || SCRIPT_EXTS.iter().any(|ext| lower.contains(ext))
}

#[cfg_attr(target_os = "linux", allow(dead_code))]
pub(crate) fn is_noise_target(target: &Path) -> bool {
    if let Some(ext) = target.extension().and_then(|e| e.to_str())
        && NOISE_TARGET_EXTENSIONS
            .iter()
            .any(|bad| ext.eq_ignore_ascii_case(bad))
    {
        return true;
    }
    let file = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    NOISE_TARGET_FILES.contains(&file.as_str())
        || file.starts_with("unins")
        || file.starts_with("uninstall")
}

/// Check if a resolved absolute target path is missing on disk.
/// Skips targets containing unexpanded `%VAR%` environment placeholders.
#[cfg_attr(target_os = "linux", allow(dead_code))]
fn is_broken_target(target: &Path) -> bool {
    #[cfg(windows)]
    {
        if !target.is_absolute() {
            return false;
        }
        let raw = target.to_string_lossy();
        if raw.contains('%') {
            return false;
        }
        !target.exists()
    }
    #[cfg(not(windows))]
    {
        let _ = target;
        false
    }
}

/// Classify a Start Menu shortcut using name, extension, parent folder chain, resolved target,
/// and shortcut arguments.
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn classify_shortcut(
    name: &str,
    extension: &str,
    folders: &[String],
    target: Option<&Path>,
    args: &str,
) -> AppTier {
    if extension.eq_ignore_ascii_case("url") {
        return AppTier::Noise;
    }
    let lower = name.to_lowercase();
    if NOISE_NAME_TERMS.iter().any(|term| lower.contains(term)) {
        return AppTier::Noise;
    }
    if let Some(target) = target
        && (is_noise_target(target) || is_broken_target(target))
    {
        return AppTier::Noise;
    }
    if folders.iter().any(|f| f.eq_ignore_ascii_case("startup")) {
        return AppTier::Noise;
    }
    if TOOL_NAME_TERMS.iter().any(|term| lower.contains(term)) {
        return AppTier::Tool;
    }
    if folders
        .iter()
        .any(|f| TOOL_FOLDERS.iter().any(|t| f.eq_ignore_ascii_case(t)))
    {
        return AppTier::Tool;
    }
    if let Some(target) = target
        && is_shell_wrapper(target, args)
    {
        return AppTier::Tool;
    }
    AppTier::App
}

/// Start Menu noise (Help, Uninstall, ReadMe, Manual, URL-only bookmarks) is hidden from
/// default results but stays indexed and searchable when the query explicitly asks for it.
#[cfg(test)]
pub fn is_noise_shortcut(name: &str, extension: &str) -> bool {
    classify_shortcut(name, extension, &[], None, "") == AppTier::Noise
}

const NON_APP_NAMES: &[&str] = &[
    "administrative tools",
    "windows administrative tools",
    "application verifier",
];

/// Shortcuts that are folder/control-panel/certification containers rather than applications.
/// These are omitted from the launcher index entirely (not just hidden from idle suggestions).
pub fn is_non_app_shortcut(name: &str, target: Option<&Path>) -> bool {
    let lower = name.trim().to_lowercase();
    if NON_APP_NAMES
        .iter()
        .any(|blocked| lower == *blocked || lower.starts_with("application verifier"))
    {
        return true;
    }
    if let Some(target) = target {
        // Folder shortcuts and the Application Verifier executable are not launchable apps.
        if target.is_dir() {
            return true;
        }
        let file = target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if file.eq_ignore_ascii_case("appverif.exe") {
            return true;
        }
    }
    false
}

#[cfg_attr(target_os = "linux", allow(dead_code))]
fn decode_text_lossy(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    if let Ok(utf8) = std::str::from_utf8(bytes) {
        return utf8.to_owned();
    }
    // Fallback for single-byte ANSI `.url` files.
    bytes.iter().map(|&b| b as char).collect()
}

#[cfg_attr(target_os = "linux", allow(dead_code))]
fn parse_url_shortcut(raw: &str) -> Option<String> {
    let mut in_section = false;
    let mut saw_section = false;
    for line in raw.lines() {
        let line = line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            saw_section = true;
            in_section = line.eq_ignore_ascii_case("[InternetShortcut]");
            continue;
        }
        if saw_section && !in_section {
            continue;
        }
        if let Some((key, value)) = line.split_once('=')
            && key.trim().eq_ignore_ascii_case("url")
        {
            let value = value.trim();
            if !value.is_empty() {
                // Only lowercase scheme + host; preserve case-sensitive paths and queries.
                if let Ok(parsed) = url::Url::parse(value) {
                    return Some(parsed.to_string());
                }
                return Some(value.to_owned());
            }
        }
    }
    None
}

/// Canonical dedupe identity for a Start Menu shortcut: resolved target path + args for `.lnk`,
/// URL for `.url`, falling back to the normalised folder/name key for unresolved shortcuts.
#[cfg_attr(target_os = "linux", allow(dead_code))]
fn shortcut_identity(
    path: &Path,
    extension: &str,
    folder_name_key: &str,
) -> (String, Option<PathBuf>, String) {
    if extension.eq_ignore_ascii_case("url")
        && let Ok(bytes) = fs::read(path)
    {
        let raw = decode_text_lossy(&bytes);
        if let Some(url) = parse_url_shortcut(&raw) {
            return (format!("url:{url}"), None, String::new());
        }
    }
    #[cfg(windows)]
    if extension.eq_ignore_ascii_case("lnk")
        && let Some((target, args)) =
            crate::platform::windows::shortcut::resolve_shortcut_target_and_args(path)
    {
        let key = crate::platform::windows::shortcut::canonical_path_key(&target);
        if args.is_empty() {
            return (format!("target:{key}"), Some(target), args);
        }
        let norm_args = args.to_ascii_lowercase();
        return (format!("target:{key}::{norm_args}"), Some(target), args);
    }
    (format!("name:{folder_name_key}"), None, String::new())
}

/// Scan arbitrary root folders. Exposed for tests and deterministic fixtures.
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn scan_roots(roots: &[PathBuf]) -> AppScan {
    let mut scan = AppScan::default();
    let mut seen_keys: HashSet<String> = HashSet::new();
    let mut seen_ids: HashSet<String> = HashSet::new();

    'roots: for root in roots {
        let mut stack: Vec<(PathBuf, Vec<String>, usize)> = vec![(root.clone(), Vec::new(), 0)];
        while let Some((dir, folders, depth)) = stack.pop() {
            let read = match fs::read_dir(&dir) {
                Ok(read) => read,
                Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
                Err(err) => {
                    push_issue(
                        &mut scan.issues,
                        format!("Start Menu: could not read {}: {err}", dir.display()),
                    );
                    continue;
                }
            };
            let mut entries: Vec<_> = read.filter_map(Result::ok).collect();
            entries.sort_by(|a, b| {
                let left = a.file_name().to_string_lossy().to_ascii_lowercase();
                let right = b.file_name().to_string_lossy().to_ascii_lowercase();
                left.cmp(&right)
            });

            let mut child_dirs: Vec<(PathBuf, String)> = Vec::new();
            for entry in entries {
                let file_name = entry.file_name();
                let file_name = file_name.to_string_lossy();
                let file_type = match entry.file_type() {
                    Ok(file_type) => file_type,
                    Err(_) => continue,
                };
                if file_type.is_symlink() {
                    // Avoid cycles through junctions/symlinks; Start Menu shortcuts are plain files.
                    continue;
                }
                if file_type.is_dir() {
                    if depth < MAX_SCAN_DEPTH {
                        child_dirs.push((entry.path(), file_name.to_string()));
                    }
                    continue;
                }
                if !file_type.is_file() {
                    continue;
                }
                let path = entry.path();
                let extension = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or_default()
                    .to_owned();
                if !extension.eq_ignore_ascii_case("lnk") && !extension.eq_ignore_ascii_case("url")
                {
                    continue;
                }
                let Some(name) = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .map(|s| s.trim().to_owned())
                else {
                    continue;
                };
                if name.is_empty() || name.starts_with('.') {
                    continue;
                }
                let normalized_folder: Vec<String> = folders
                    .iter()
                    .map(|part| part.to_ascii_lowercase())
                    .collect();
                let fallback_key = format!(
                    "{}/{}",
                    normalized_folder.join("/"),
                    name.to_ascii_lowercase()
                );
                let (key, resolved_target, resolved_args) =
                    shortcut_identity(&path, &extension, &fallback_key);
                if is_non_app_shortcut(&name, resolved_target.as_deref()) {
                    continue;
                }
                if !seen_keys.insert(key) {
                    continue;
                }
                if scan.apps.len() >= MAX_SCAN_APPS {
                    push_issue(
                        &mut scan.issues,
                        format!("Start Menu scan stopped after {MAX_SCAN_APPS} shortcuts"),
                    );
                    break 'roots;
                }
                let id = unique_app_id(&name, &mut seen_ids);
                let mut keywords: Vec<String> = Vec::new();
                for folder in &folders {
                    push_keywords(&mut keywords, folder);
                }
                push_keywords(&mut keywords, &name);
                keywords.sort();
                keywords.dedup();
                let mut entry = AppEntry::shortcut(id, name.clone(), path, keywords);
                entry.tier = classify_shortcut(
                    &name,
                    &extension,
                    &folders,
                    resolved_target.as_deref(),
                    &resolved_args,
                );
                if let Some(target) = resolved_target {
                    entry.icon_key = Some(target.to_string_lossy().into_owned());
                }
                scan.apps.push(entry);
            }
            // Push children in reverse so the alphabetically first folder pops first.
            for (child, folder) in child_dirs.into_iter().rev() {
                let mut next = folders.clone();
                next.push(folder);
                stack.push((child, next, depth + 1));
            }
        }
    }

    scan.apps.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.id.cmp(&b.id))
            .then_with(|| a.path.cmp(&b.path))
    });
    scan
}

#[cfg_attr(target_os = "linux", allow(dead_code))]
fn push_issue(issues: &mut Vec<String>, issue: String) {
    if issues.len() < MAX_SCAN_ISSUES {
        issues.push(issue);
    }
}

fn push_keywords(out: &mut Vec<String>, text: &str) {
    for token in text.split(|c: char| !c.is_alphanumeric()) {
        if !token.is_empty() {
            out.push(token.to_lowercase());
        }
    }
}

pub fn slugify(name: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = true;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash {
            slug.push('-');
            last_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        slug.push_str("command");
    }
    slug
}

fn unique_app_id(name: &str, seen: &mut HashSet<String>) -> String {
    let slug = slugify(name);
    let base = if slug == "command" && !name.is_ascii() {
        // Keep non-ASCII app names stable and independent of Start Menu scan order.
        format!("app:u-{:016x}", crate::theme::stable_hash(name))
    } else {
        format!("app:{slug}")
    };
    if seen.insert(base.clone()) {
        return base;
    }
    let mut suffix = 2usize;
    loop {
        let candidate = format!("{base}-{suffix}");
        if seen.insert(candidate.clone()) {
            return candidate;
        }
        suffix += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, bytes: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, bytes).unwrap();
    }

    #[test]
    fn scans_lnk_and_url_shortcuts_recursively_with_keywords() {
        let dir = tempfile::tempdir().unwrap();
        let user = dir.path().join("user");
        let common = dir.path().join("common");
        write(&user.join("Visual Studio Code/Visual Studio Code.lnk"), "");
        write(&common.join("Google Chrome.lnk"), "");
        write(
            &common.join("Docs/Rust Book.url"),
            "[InternetShortcut]\nURL=https://doc.rust-lang.org/\n",
        );
        write(&common.join("Docs/notes.txt"), "not a shortcut");
        write(&common.join("desktop.ini"), "[.ShellClassInfo]");
        write(&user.join(".hidden.lnk"), "");

        let scan = scan_roots(&[user, common]);
        assert!(scan.issues.is_empty(), "{:?}", scan.issues);
        let names: Vec<&str> = scan.apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["Google Chrome", "Rust Book", "Visual Studio Code"]
        );

        let chrome = &scan.apps[0];
        assert!(chrome.path.ends_with("Google Chrome.lnk"));
        assert!(chrome.keywords.contains(&"chrome".to_owned()));
        let book = &scan.apps[1];
        assert!(book.path.extension().unwrap().eq_ignore_ascii_case("url"));
        assert!(
            book.keywords.contains(&"docs".to_owned()),
            "parent folder is searchable: {:?}",
            book.keywords
        );
        let code = &scan.apps[2];
        assert!(code.keywords.contains(&"visual".to_owned()));
        assert!(code.keywords.contains(&"studio".to_owned()));
        assert!(code.keywords.contains(&"code".to_owned()));
        assert!(code.id.starts_with("app:visual-studio-code"));
    }

    #[test]
    fn duplicate_url_shortcuts_with_the_same_target_are_deduped() {
        let dir = tempfile::tempdir().unwrap();
        let user = dir.path().join("user");
        let common = dir.path().join("common");
        write(
            &user.join("Docs/Rust Reference.url"),
            "[InternetShortcut]\nURL=https://doc.rust-lang.org/std/\n",
        );
        write(
            &common.join("Rust Docs.url"),
            "[InternetShortcut]\nURL=https://DOC.rust-lang.org/std/\n",
        );
        write(
            &common.join("Other.url"),
            "[InternetShortcut]\nURL=https://example.com/\n",
        );
        let scan = scan_roots(&[user, common]);
        let names: Vec<&str> = scan.apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, vec!["Other", "Rust Reference"]);
    }

    #[test]
    fn duplicate_shortcuts_across_roots_are_ignored_user_first() {
        let dir = tempfile::tempdir().unwrap();
        let user = dir.path().join("user");
        let common = dir.path().join("common");
        write(&user.join("Notepad.lnk"), "user");
        write(&common.join("Notepad.lnk"), "common");
        let scan = scan_roots(&[user, common]);
        assert_eq!(scan.apps.len(), 1);
        let bytes = fs::read(&scan.apps[0].path).unwrap();
        assert_eq!(bytes, b"user");
    }

    #[test]
    fn same_name_in_different_folders_gets_unique_ids() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        write(&root.join("Alpha/Uninstall.lnk"), "");
        write(&root.join("Beta/Uninstall.lnk"), "");
        let scan = scan_roots(&[root]);
        assert_eq!(scan.apps.len(), 2);
        assert_ne!(scan.apps[0].id, scan.apps[1].id);
        assert!(scan.apps.iter().all(|a| a.id.starts_with("app:uninstall")));
        // Sorted by name then id, deterministic.
        assert_eq!(scan.apps[0].id, "app:uninstall");
        assert_eq!(scan.apps[1].id, "app:uninstall-2");
    }

    #[test]
    fn missing_root_is_empty_without_issues() {
        let dir = tempfile::tempdir().unwrap();
        let scan = scan_roots(&[dir.path().join("does-not-exist")]);
        assert!(scan.apps.is_empty());
        assert!(scan.issues.is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn non_app_container_shortcuts_are_filtered() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Some Folder");
        fs::create_dir_all(&folder).unwrap();
        assert!(is_non_app_shortcut("Administrative Tools", None));
        assert!(is_non_app_shortcut("Application Verifier (X64)", None));
        assert!(is_non_app_shortcut("Application Verifier (WOW)", None));
        assert!(is_non_app_shortcut("Something", Some(&folder)));
        assert!(is_non_app_shortcut(
            "Custom name",
            Some(Path::new(r"C:\Windows\System32\appverif.exe"))
        ));
        assert!(!is_non_app_shortcut("Access", None));
        assert!(!is_non_app_shortcut(
            "Antigravity",
            Some(Path::new(r"C:\Apps\Antigravity.exe"))
        ));

        let root = dir.path().join("root");
        write(&root.join("Administrative Tools.lnk"), "");
        write(&root.join("Application Verifier (X64).lnk"), "");
        write(&root.join("Application Verifier (WOW).lnk"), "");
        write(&root.join("Access.lnk"), "");
        write(&root.join("Antigravity.lnk"), "");
        let scan = scan_roots(&[root]);
        let names: Vec<&str> = scan.apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, vec!["Access", "Antigravity"]);
    }

    #[test]
    fn noise_shortcuts_are_flagged_but_still_indexed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        write(&root.join("Discord.lnk"), "");
        write(&root.join("Discord Help.lnk"), "");
        write(&root.join("Uninstall Tool.lnk"), "");
        write(&root.join("Project ReadMe.lnk"), "");
        write(&root.join("User Manual.lnk"), "");
        write(
            &root.join("Rust Docs.url"),
            "[InternetShortcut]\nURL=https://doc.rust-lang.org/\n",
        );
        let scan = scan_roots(&[root]);
        let find = |name: &str| scan.apps.iter().find(|a| a.name == name).unwrap();
        assert_eq!(find("Discord").tier, AppTier::App);
        assert_eq!(find("Discord Help").tier, AppTier::Noise);
        assert_eq!(find("Uninstall Tool").tier, AppTier::Noise);
        assert_eq!(find("Project ReadMe").tier, AppTier::Noise);
        assert_eq!(find("User Manual").tier, AppTier::Noise);
        assert_eq!(
            find("Rust Docs").tier,
            AppTier::Noise,
            "URL-only shortcuts are noise by default"
        );
        assert!(
            scan.apps.iter().any(|a| a
                .path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("url"))),
            "URL shortcuts stay indexed for explicit searches"
        );
    }

    #[test]
    fn noise_terms_are_case_insensitive() {
        assert!(is_noise_shortcut("APP HELP", "lnk"));
        assert!(is_noise_shortcut("README first", "lnk"));
        assert!(is_noise_shortcut("Helpful Notes", "lnk"));
        assert!(is_noise_shortcut("Anything", "URL"));
        assert!(!is_noise_shortcut("Calculator", "lnk"));
    }

    #[cfg(windows)]
    #[test]
    fn classifies_tools_shells_folders_docs_and_private_browsing() {
        let admin = vec!["Administrative Tools".to_owned()];
        let vs_vc = vec![
            "Visual Studio 2026".to_owned(),
            "Visual Studio Tools".to_owned(),
            "VC".to_owned(),
        ];
        let kits = vec![
            "Windows Kits".to_owned(),
            "Windows Performance Toolkit".to_owned(),
        ];
        let startup = vec!["Startup".to_owned()];

        assert_eq!(
            classify_shortcut("ODBC Data Sources (64-bit)", "lnk", &admin, None, ""),
            AppTier::Tool
        );
        assert_eq!(
            classify_shortcut("Registry Editor", "lnk", &admin, None, ""),
            AppTier::Tool
        );
        assert_eq!(
            classify_shortcut(
                "x64 Native Tools Command Prompt for VS",
                "lnk",
                &vs_vc,
                Some(Path::new(r"C:\Windows\System32\cmd.exe")),
                "/k \"C:\\VS\\vcvars64.bat\""
            ),
            AppTier::Tool
        );
        assert_eq!(
            classify_shortcut(
                "Custom Env Prompt",
                "lnk",
                &[],
                Some(Path::new(r"C:\Windows\System32\cmd.exe")),
                "/k setup.bat"
            ),
            AppTier::Tool
        );
        assert_eq!(
            classify_shortcut(
                "Command Prompt",
                "lnk",
                &[],
                Some(Path::new(r"C:\Windows\System32\cmd.exe")),
                ""
            ),
            AppTier::App
        );
        assert_eq!(
            classify_shortcut("GPUView", "lnk", &kits, None, ""),
            AppTier::Tool
        );
        assert_eq!(
            classify_shortcut("Firefox Private Browsing", "lnk", &[], None, ""),
            AppTier::Tool
        );
        assert_eq!(
            classify_shortcut("Zen Private Browsing", "lnk", &[], None, ""),
            AppTier::Tool
        );
        assert_eq!(
            classify_shortcut("Python 3.13 Module Docs (64-bit)", "lnk", &[], None, ""),
            AppTier::Noise
        );
        assert_eq!(
            classify_shortcut("What is new in the latest version", "lnk", &[], None, ""),
            AppTier::Noise
        );
        assert_eq!(
            classify_shortcut(
                "Some Guide",
                "lnk",
                &[],
                Some(Path::new(r"C:\Docs\guide.chm")),
                ""
            ),
            AppTier::Noise
        );
        assert_eq!(
            classify_shortcut(
                "Remove App",
                "lnk",
                &[],
                Some(Path::new(r"C:\App\unins000.exe")),
                ""
            ),
            AppTier::Noise
        );
        assert_eq!(
            classify_shortcut("Tailscale", "lnk", &startup, None, ""),
            AppTier::Noise
        );
        assert_eq!(
            classify_shortcut(
                "Task Manager",
                "lnk",
                &["System Tools".to_owned()],
                None,
                ""
            ),
            AppTier::App
        );
        assert_eq!(
            classify_shortcut("HWiNFO® 64", "lnk", &[], None, ""),
            AppTier::App
        );
        assert_eq!(
            classify_shortcut(
                "PowerShell 7 (x64)",
                "lnk",
                &[],
                Some(Path::new(r"C:\Program Files\PowerShell\7\pwsh.exe")),
                "-WorkingDirectory ~"
            ),
            AppTier::App
        );
        assert_eq!(
            classify_shortcut(
                "Dev PowerShell Wrapper",
                "lnk",
                &[],
                Some(Path::new(
                    r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe"
                )),
                "-NoExit -Command \"Import-Module Dev\""
            ),
            AppTier::Tool
        );
        assert_eq!(
            classify_shortcut("Google Docs", "lnk", &[], None, ""),
            AppTier::App
        );
    }

    #[test]
    #[ignore = "diagnostic: dumps the live deduped Start Menu index with --nocapture"]
    fn debug_dump_start_menu_apps() {
        let scan = scan_start_menu();
        let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        let mut app_count = 0usize;
        let mut tool_count = 0usize;
        let mut noise_count = 0usize;
        for app in &scan.apps {
            *counts.entry(app.name.to_ascii_lowercase()).or_default() += 1;
            match app.tier {
                AppTier::App => app_count += 1,
                AppTier::Tool => tool_count += 1,
                AppTier::Noise => noise_count += 1,
            }
        }
        eprintln!(
            "indexed total: {} (apps: {}, tools: {}, noise: {}), issues: {}",
            scan.apps.len(),
            app_count,
            tool_count,
            noise_count,
            scan.issues.len()
        );
        eprintln!("--- TOOLS ---");
        for app in scan.apps.iter().filter(|a| a.tier == AppTier::Tool) {
            eprintln!("  [TOOL]  {}", app.name);
        }
        eprintln!("--- APPS MATCHING '64' OR 'VS' OR 'PRIVATE' ---");
        for app in scan.apps.iter().filter(|a| {
            let l = a.name.to_ascii_lowercase();
            l.contains("64") || l.contains(" vs") || l.contains("private")
        }) {
            eprintln!("  [{:?}] {} -> icon={:?}", app.tier, app.name, app.icon_key);
        }
        let dupes: Vec<_> = counts.iter().filter(|(_, count)| **count > 1).collect();
        eprintln!("duplicate display names: {dupes:?}");
    }

    #[test]
    fn start_apps_json_keeps_only_packaged_ids_and_cleans_bom() {
        let raw = "\u{feff}[{\"Name\":\"Settings\",\"AppID\":\"windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel\"},{\"Name\":\"Notepad\",\"AppID\":\"C:\\\\Windows\\\\notepad.exe\"},{\"Name\":\"Settings\",\"AppID\":\"windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel\"},{\"Name\":\"Store\",\"AppID\":\"Microsoft.WindowsStore_8wekyb3d8bbwe!App\"}]";
        let parsed = parse_start_apps_json(raw).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].0, "Settings");
        assert!(parsed[0].1.contains('!'));
        assert_eq!(parsed[1].0, "Store");
        let single =
            "{\"Name\":\"Photos\",\"AppID\":\"Microsoft.Windows.Photos_8wekyb3d8bbwe!App\"}";
        assert_eq!(parse_start_apps_json(single).unwrap().len(), 1);
        assert!(
            parse_start_apps_json("not json")
                .unwrap_err()
                .contains("JSON")
        );
        assert!(parse_start_apps_json("  ").unwrap().is_empty());
    }

    #[test]
    fn slugify_handles_punctuation_and_empty_names() {
        assert_eq!(slugify("Visual Studio Code"), "visual-studio-code");
        assert_eq!(slugify("  C++ & Rust!! "), "c-rust");
        assert_eq!(slugify("!!!"), "command");
        assert_eq!(slugify("微信"), "command");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn parses_desktop_entry_and_skips_hidden() {
        let content = "[Desktop Entry]\n\
Type=Application\n\
Name=Zen Browser\n\
GenericName=Web Browser\n\
Comment=Fast browser\n\
Exec=zen-browser %u\n\
Icon=zen-browser\n\
Keywords=web;browser;\n\
Categories=Network;WebBrowser;\n";
        let entry = parse_desktop_entry(
            Path::new("/usr/share/applications/zen.desktop"),
            content,
            "zen.desktop",
        )
        .expect("should parse valid desktop entry");
        assert_eq!(entry.name, "Zen Browser");
        assert_eq!(entry.icon_key.as_deref(), Some("zen-browser"));
        assert!(entry.keywords.contains(&"web".to_owned()));
        assert!(entry.keywords.contains(&"network".to_owned()));

        let hidden =
            "[Desktop Entry]\nType=Application\nName=Hidden App\nExec=foo\nNoDisplay=true\n";
        assert!(parse_desktop_entry(Path::new("/tmp/h.desktop"), hidden, "h.desktop").is_none());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn scans_desktop_roots_with_user_override() {
        let tmp = tempfile::tempdir().unwrap();
        let user = tmp.path().join("user");
        let sys = tmp.path().join("sys");
        fs::create_dir_all(&user).unwrap();
        fs::create_dir_all(&sys).unwrap();
        fs::write(
            user.join("app.desktop"),
            "[Desktop Entry]\nType=Application\nName=User App\nExec=user-app\n",
        )
        .unwrap();
        fs::write(
            sys.join("app.desktop"),
            "[Desktop Entry]\nType=Application\nName=System App\nExec=sys-app\n",
        )
        .unwrap();
        let scan = scan_desktop_entries(&[user, sys]);
        assert_eq!(scan.apps.len(), 1);
        assert_eq!(scan.apps[0].name, "User App");
    }
}
