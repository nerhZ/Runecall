//! Direct application uninstall support.
//!
//! Classic Win32/MSI apps are matched to their registered interactive uninstaller in the Windows
//! Uninstall registry keys; packaged apps are removed directly with `Remove-AppxPackage`.

#![allow(unsafe_code)]

use std::collections::HashSet;
use std::ffi::OsStr;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use windows_sys::Win32::Foundation::ERROR_NO_MORE_ITEMS;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
    REG_DWORD, REG_EXPAND_SZ, REG_SZ, RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW,
};

use crate::platform::windows::shell::{self, system_binary};
use crate::platform::windows::shortcut;

const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// One classic app uninstall registration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UninstallEntry {
    pub display_name: String,
    pub display_icon: Option<String>,
    pub install_location: Option<String>,
    pub uninstall_string: String,
}

struct KeyGuard(HKEY);

impl Drop for KeyGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the handle was opened by RegOpenKeyExW and is closed exactly once here.
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn read_key_string(key: HKEY, value_name: &str) -> Option<String> {
    let name_w = wide(value_name);
    let mut kind: u32 = 0;
    let mut bytes: u32 = 0;
    // SAFETY: `key` is a live registry key opened for reading and `name_w` is NUL-terminated.
    let status = unsafe {
        RegQueryValueExW(
            key,
            name_w.as_ptr(),
            std::ptr::null_mut(),
            &mut kind,
            std::ptr::null_mut(),
            &mut bytes,
        )
    };
    if status != 0 || bytes == 0 || (kind != REG_SZ && kind != REG_EXPAND_SZ) {
        return None;
    }
    let mut buf = vec![0u16; (bytes as usize).div_ceil(2).max(1)];
    let mut out_bytes = (buf.len() * 2) as u32;
    // SAFETY: `buf` is sized for `out_bytes` bytes and `key` is a live registry key.
    let status = unsafe {
        RegQueryValueExW(
            key,
            name_w.as_ptr(),
            std::ptr::null_mut(),
            &mut kind,
            buf.as_mut_ptr().cast::<u8>(),
            &mut out_bytes,
        )
    };
    if status != 0 {
        return None;
    }
    let len = (out_bytes as usize / 2).min(buf.len());
    let slice = &buf[..len];
    let end = slice.iter().position(|&unit| unit == 0).unwrap_or(len);
    let raw = String::from_utf16_lossy(&slice[..end]);
    Some(if kind == REG_EXPAND_SZ {
        shortcut::expand_env_vars(&raw)
    } else {
        raw
    })
}

fn read_key_dword(key: HKEY, value_name: &str) -> Option<u32> {
    let name_w = wide(value_name);
    let mut value = 0u32;
    let mut kind: u32 = 0;
    let mut bytes = std::mem::size_of::<u32>() as u32;
    // SAFETY: `value` is a valid 4-byte out buffer and `name_w` is NUL-terminated.
    let status = unsafe {
        RegQueryValueExW(
            key,
            name_w.as_ptr(),
            std::ptr::null_mut(),
            &mut kind,
            (&mut value as *mut u32).cast::<u8>(),
            &mut bytes,
        )
    };
    (status == 0 && kind == REG_DWORD && bytes >= 4).then_some(value)
}

fn collect_uninstall_entries(root: HKEY, view: u32, out: &mut Vec<UninstallEntry>) {
    let key_path = wide(UNINSTALL_KEY);
    let mut root_key: HKEY = std::ptr::null_mut();
    // SAFETY: `root` is a predefined registry root, `key_path` is NUL-terminated, and
    // `root_key` is a valid out pointer.
    let status =
        unsafe { RegOpenKeyExW(root, key_path.as_ptr(), 0, KEY_READ | view, &mut root_key) };
    if status != 0 || root_key.is_null() {
        return;
    }
    let _root_guard = KeyGuard(root_key);

    let mut index = 0u32;
    loop {
        let mut name_buf = [0u16; 256];
        let mut name_len = name_buf.len() as u32;
        // SAFETY: the key is open for enumeration, `name_buf` holds 256 UTF-16 units, and all
        // optional out parameters are null.
        let status = unsafe {
            RegEnumKeyExW(
                root_key,
                index,
                name_buf.as_mut_ptr(),
                &mut name_len,
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if status == ERROR_NO_MORE_ITEMS || status != 0 {
            break;
        }
        index = index.saturating_add(1);

        let sub_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        let sub_w = wide(&sub_name);
        let mut sub_key: HKEY = std::ptr::null_mut();
        // SAFETY: `sub_w` is NUL-terminated and `sub_key` is a valid out pointer.
        let status = unsafe { RegOpenKeyExW(root_key, sub_w.as_ptr(), 0, KEY_READ, &mut sub_key) };
        if status != 0 || sub_key.is_null() {
            continue;
        }
        let _sub_guard = KeyGuard(sub_key);
        if read_key_dword(sub_key, "SystemComponent").unwrap_or(0) == 1 {
            continue;
        }
        if read_key_string(sub_key, "ParentKeyName").is_some_and(|value| !value.trim().is_empty()) {
            continue;
        }
        if read_key_string(sub_key, "ReleaseType").is_some_and(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "update" | "hotfix" | "security update"
            )
        }) {
            continue;
        }
        let Some(uninstall_string) = read_key_string(sub_key, "UninstallString")
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
        else {
            continue;
        };
        let display_name = read_key_string(sub_key, "DisplayName")
            .map(|value| value.trim().to_owned())
            .unwrap_or_default();
        if display_name.is_empty() {
            continue;
        }
        let display_icon = read_key_string(sub_key, "DisplayIcon")
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        let install_location = read_key_string(sub_key, "InstallLocation")
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        out.push(UninstallEntry {
            display_name,
            display_icon,
            install_location,
            uninstall_string,
        });
    }
}

/// Read all classic app uninstall registrations for the current user and machine (both views).
pub fn discover_uninstall_entries() -> Vec<UninstallEntry> {
    let mut entries = Vec::new();
    for (root, view) in [
        (HKEY_CURRENT_USER, KEY_WOW64_64KEY),
        (HKEY_CURRENT_USER, KEY_WOW64_32KEY),
        (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY),
        (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY),
    ] {
        collect_uninstall_entries(root, view, &mut entries);
    }
    let mut seen = HashSet::new();
    entries.retain(|entry| {
        seen.insert((
            entry.display_name.to_ascii_lowercase(),
            entry.uninstall_string.to_ascii_lowercase(),
        ))
    });
    entries
}

fn normalize_path_text(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return None;
    }
    let expanded = shortcut::expand_env_vars(trimmed);
    let normalized = crate::path_browse::normalize_lexically(Path::new(&expanded));
    let mut text = normalized.to_string_lossy().replace('/', "\\");
    if text
        .get(..8)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(r"\\?\UNC\"))
    {
        text = format!(r"\\{}", &text[8..]);
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        text = rest.to_owned();
    }
    while text.len() > 3 && text.ends_with('\\') {
        text.pop();
    }
    text.make_ascii_lowercase();
    (!text.is_empty()).then_some(text)
}

fn display_icon_path(raw: &str) -> Option<String> {
    let expanded = shortcut::expand_env_vars(raw.trim());
    let candidate = if let Some(rest) = expanded.strip_prefix('"') {
        rest.split('"').next().unwrap_or("").to_owned()
    } else if let Some((head, tail)) = expanded.rsplit_once(',') {
        let tail = tail.trim();
        if !tail.is_empty()
            && tail
                .trim_start_matches('-')
                .chars()
                .all(|ch| ch.is_ascii_digit())
        {
            head.to_owned()
        } else {
            expanded.clone()
        }
    } else {
        expanded
    };
    normalize_path_text(&candidate)
}

fn normalize_display_name(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn name_tokens(name: &str) -> Vec<String> {
    name.split(|ch: char| !ch.is_alphanumeric())
        .filter(|token| !token.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn name_tokens_match(app_key: &str, display_key: &str) -> bool {
    let app_tokens = name_tokens(app_key);
    if app_tokens.is_empty() {
        return false;
    }
    let display_tokens: HashSet<String> = name_tokens(display_key).into_iter().collect();
    app_tokens
        .iter()
        .all(|token| display_tokens.contains(token))
}

fn meaningful_tokens(name: &str) -> Vec<String> {
    name_tokens(name)
        .into_iter()
        .filter(|token| token.chars().count() >= 2 && token.chars().any(char::is_alphabetic))
        .collect()
}

fn tokens_overlap(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let (shorter, longer) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    shorter.len() >= 3 && longer.starts_with(shorter)
}

fn names_partially_overlap(app_key: &str, display_key: &str) -> bool {
    let app_tokens = meaningful_tokens(app_key);
    let display_tokens = meaningful_tokens(display_key);
    app_tokens.iter().any(|app_token| {
        display_tokens
            .iter()
            .any(|display_token| tokens_overlap(app_token, display_token))
    })
}

fn uninstaller_lives_in(command: &str, location_key: &str) -> bool {
    let Ok((exe, _)) = split_uninstall_command(command) else {
        return false;
    };
    normalize_path_text(&exe).is_some_and(|exe_key| is_same_or_child(&exe_key, location_key))
}

fn is_same_or_child(key: &str, base: &str) -> bool {
    if key == base {
        return true;
    }
    if !key.starts_with(base) {
        return false;
    }
    if base.ends_with('\\') {
        return key.len() > base.len();
    }
    key.as_bytes().get(base.len()) == Some(&b'\\')
}

/// Pick a unique high-confidence uninstall registration for `target` and `app_name`.
pub fn select_uninstall_entry(
    app_name: &str,
    target: &Path,
    entries: &[UninstallEntry],
) -> Option<UninstallEntry> {
    let target_key = normalize_path_text(&target.to_string_lossy())?;
    let app_key = normalize_display_name(app_name);
    let mut best: Option<(u32, &UninstallEntry)> = None;
    let mut tied = false;
    for entry in entries {
        if entry.uninstall_string.trim().is_empty() || entry.display_name.trim().is_empty() {
            continue;
        }
        let display_key = normalize_display_name(&entry.display_name);
        let display_exact = !app_key.is_empty() && display_key == app_key;
        let location_match = entry
            .install_location
            .as_deref()
            .and_then(normalize_path_text)
            .filter(|location| is_same_or_child(&target_key, location));
        let uninstaller_inside_location = location_match
            .as_deref()
            .is_some_and(|location| uninstaller_lives_in(&entry.uninstall_string, location));
        let mut score = 0u32;
        if entry
            .display_icon
            .as_deref()
            .and_then(display_icon_path)
            .is_some_and(|icon| icon == target_key)
        {
            score = score.saturating_add(1000);
        }
        if display_exact {
            score = score.saturating_add(400);
        } else if location_match.is_some()
            && (name_tokens_match(&app_key, &display_key)
                || (uninstaller_inside_location && names_partially_overlap(&app_key, &display_key)))
        {
            score = score.saturating_add(300);
        }
        // InstallLocation alone is not enough: shared roots such as an Office suite directory
        // contain many component apps that do not have their own uninstall registration.
        if let Some(location) = location_match {
            score = score
                .saturating_add(150)
                .saturating_add(location.len().min(50) as u32);
        }
        if score < 400 {
            continue;
        }
        match best {
            None => {
                best = Some((score, entry));
                tied = false;
            }
            Some((best_score, _)) if score > best_score => {
                best = Some((score, entry));
                tied = false;
            }
            Some((best_score, _)) if score == best_score => tied = true,
            _ => {}
        }
    }
    if tied {
        return None;
    }
    best.map(|(_, entry)| entry.clone())
}

/// Split a registry `UninstallString` into executable and raw argument string.
pub fn split_uninstall_command(command: &str) -> Result<(String, String), String> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Err("the uninstall command is empty".to_owned());
    }
    if let Some(rest) = trimmed.strip_prefix('"') {
        let Some(end) = rest.find('"') else {
            return Err("the uninstall command has an unterminated quote".to_owned());
        };
        let exe = rest[..end].trim();
        if exe.is_empty() {
            return Err("the uninstall command has no executable".to_owned());
        }
        return Ok((exe.to_owned(), rest[end + 1..].trim().to_owned()));
    }
    match trimmed.find(char::is_whitespace) {
        Some(first) => {
            let boundaries: Vec<usize> = trimmed
                .char_indices()
                .filter_map(|(index, ch)| ch.is_whitespace().then_some(index))
                .collect();
            for &index in boundaries.iter().rev() {
                let candidate = trimmed[..index].trim_end();
                if candidate.is_empty() || !candidate.contains(['\\', '/']) {
                    continue;
                }
                let expanded = shortcut::expand_env_vars(candidate);
                if Path::new(&expanded).is_file() {
                    return Ok((expanded, trimmed[index..].trim().to_owned()));
                }
            }
            Ok((
                trimmed[..first].to_owned(),
                trimmed[first..].trim().to_owned(),
            ))
        }
        None => Ok((trimmed.to_owned(), String::new())),
    }
}

/// Prepared classic uninstaller command, validated before any focus or launch side effects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedUninstall {
    pub target: PathBuf,
    pub executable: String,
    pub args: String,
}

/// Resolve a shortcut, match its registry uninstaller, and validate the command without launching.
pub fn prepare_uninstall_for_app(name: &str, path: &Path) -> Result<PreparedUninstall, String> {
    let target: PathBuf = if path
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
    {
        shortcut::resolve_shortcut_target(path)
            .ok_or_else(|| format!("Could not resolve the shortcut for {name}"))?
    } else {
        path.to_path_buf()
    };
    if crate::catalog::is_noise_target(&target) {
        return Err(format!(
            "{name} is a documentation or helper shortcut and has no application uninstaller"
        ));
    }
    let entries = discover_uninstall_entries();
    let entry = select_uninstall_entry(name, &target, &entries).ok_or_else(|| {
        format!(
            "No standalone uninstaller was found for {name}. If it is part of a suite, modify or remove the suite from Windows Settings"
        )
    })?;
    let (executable, args) = split_uninstall_command(&entry.uninstall_string)?;
    Ok(PreparedUninstall {
        target,
        executable,
        args,
    })
}

/// Launch a previously validated classic uninstaller command.
pub fn launch_prepared_uninstaller(name: &str, prepared: &PreparedUninstall) -> Result<(), String> {
    shell::shell_execute_verb(
        "open",
        OsStr::new(&prepared.executable),
        (!prepared.args.is_empty()).then_some(prepared.args.as_str()),
        None,
    )
    .map_err(|err| format!("Could not start the uninstaller for {name}: {err}"))
}

/// Extract and validate the package family name from a packaged app AUMID.
pub fn package_family_name(app_id: &str) -> Result<String, String> {
    let Some((pfn, _)) = app_id.trim().split_once('!') else {
        return Err("packaged app ID is missing its application suffix".to_owned());
    };
    let pfn = pfn.trim();
    if pfn.is_empty() {
        return Err("packaged app ID has no package family name".to_owned());
    }
    if !pfn
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
    {
        return Err(format!("invalid package family name `{pfn}`"));
    }
    Ok(pfn.to_owned())
}

/// Remove a packaged app for the current user. Runs on a background worker.
pub fn remove_packaged_app(app_id: &str) -> Result<(), String> {
    let pfn = package_family_name(app_id)?;
    let script = "$ErrorActionPreference='Stop'; \
        $pkgs = @(Get-AppxPackage | Where-Object { $_.PackageFamilyName -eq $env:RUNECALL_UNINSTALL_PFN }); \
        if ($pkgs.Count -eq 0) { throw 'Package not found' }; \
        $pkgs | ForEach-Object { Remove-AppxPackage -Package $_.PackageFullName -ErrorAction Stop }";
    let powershell = system_binary(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let output = Command::new(powershell)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ])
        .env("RUNECALL_UNINSTALL_PFN", pfn)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|err| format!("could not run PowerShell: {err}"))?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let detail = stderr
            .lines()
            .chain(stdout.lines())
            .map(str::trim)
            .find(|line| !line.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("PowerShell exited with {}", output.status));
        Err(detail)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(
        name: &str,
        icon: Option<&str>,
        location: Option<&str>,
        uninstall: &str,
    ) -> UninstallEntry {
        UninstallEntry {
            display_name: name.to_owned(),
            display_icon: icon.map(str::to_owned),
            install_location: location.map(str::to_owned),
            uninstall_string: uninstall.to_owned(),
        }
    }

    #[test]
    fn selects_unique_best_match_by_icon_location_or_name() {
        let target = Path::new(r"C:\Program Files\Demo\demo.exe");
        let entries = vec![
            entry(
                "Demo App",
                Some(r#""C:\Program Files\Demo\demo.exe",0"#),
                None,
                r#""C:\Program Files\Demo\uninstall.exe" /ui"#,
            ),
            entry(
                "Demo App",
                None,
                Some(r"C:\Program Files\Other\"),
                r"C:\Program Files\Other\uninstall.exe",
            ),
        ];
        let selected = select_uninstall_entry("Demo", target, &entries).unwrap();
        assert_eq!(
            selected.uninstall_string,
            r#""C:\Program Files\Demo\uninstall.exe" /ui"#
        );

        // InstallLocation alone must not select an unrelated or suite-level uninstaller.
        let by_location = vec![entry(
            "Unrelated label",
            None,
            Some(r"C:\Program Files\Demo"),
            r"C:\Program Files\Demo\uninstall.exe",
        )];
        assert!(select_uninstall_entry("Demo", target, &by_location).is_none());

        let friendlier_name = Path::new(r"C:\Program Files\Mozilla Firefox\firefox.exe");
        let variant = vec![entry(
            "Mozilla Firefox (x64 en-US)",
            None,
            Some(r"C:\Program Files\Mozilla Firefox"),
            r"C:\Program Files\Mozilla Firefox\uninstall.exe",
        )];
        assert!(select_uninstall_entry("Firefox", friendlier_name, &variant).is_some());

        let by_name = vec![entry(
            "Demo App",
            None,
            None,
            r"C:\Program Files\Demo\uninstall.exe",
        )];
        assert!(select_uninstall_entry("demo app", target, &by_name).is_some());
    }

    #[test]
    fn rejects_suite_install_location_false_positive_for_access() {
        let target = Path::new(r"C:\Program Files\Microsoft Office\root\Office16\MSACCESS.EXE");
        let suite = vec![entry(
            "Microsoft 365 Apps for enterprise - en-us",
            Some(r"C:\Program Files\Common Files\Microsoft Shared\ClickToRun\OfficeClickToRun.exe"),
            Some(r"C:\Program Files\Microsoft Office"),
            r#""C:\Program Files\Common Files\Microsoft Shared\ClickToRun\OfficeClickToRun.exe" scenario=install scenariosubtype=ARP sourcetype=None productstoremove=O365ProPlusRetail.16_en-us_x-none culture=en-us version.16=16.0"#,
        )];
        assert!(
            select_uninstall_entry("Access", target, &suite).is_none(),
            "the Microsoft 365 suite uninstaller must not be selected for the Access component"
        );
        assert!(
            select_uninstall_entry("Microsoft Access", target, &suite).is_none(),
            "a partial name token must not override an uninstaller outside the install location"
        );
    }

    #[test]
    fn rejects_documentation_and_helper_targets() {
        for path in [
            r"C:\Program Files\7-Zip\7-zip.chm",
            r"C:\Program Files\Git\ReleaseNotes.html",
            r"C:\Program Files\HWiNFO\HWiNFO.pdf",
            r"C:\Program Files\Demo\unins000.exe",
        ] {
            let err = prepare_uninstall_for_app("7-Zip Help", Path::new(path)).unwrap_err();
            assert!(
                err.contains("documentation or helper shortcut"),
                "unexpected error for {path}: {err}"
            );
        }
    }

    #[test]
    fn accepts_standalone_variants_when_uninstaller_lives_inside_install_location() {
        let furmark_target = Path::new(r"C:\Program Files\Geeks3D\FurMark2_x64\FurMark_GUI.exe");
        let furmark = vec![entry(
            "Geeks3D FurMark 2.8.0.0 x64",
            None,
            Some(r"C:\Program Files\Geeks3D\FurMark2_x64\"),
            r#""C:\Program Files\Geeks3D\FurMark2_x64\unins000.exe""#,
        )];
        assert!(
            select_uninstall_entry("FurMark2 x64", furmark_target, &furmark).is_some(),
            "concatenated and version-suffixed display names should match via install location"
        );

        let git = vec![entry(
            "Git",
            Some(r"C:\Program Files\Git\git.ico"),
            Some(r"C:\Program Files\Git\"),
            r#""C:\Program Files\Git\unins000.exe""#,
        )];
        assert!(
            select_uninstall_entry(
                "Git Bash",
                Path::new(r"C:\Program Files\Git\git-bash.exe"),
                &git
            )
            .is_some(),
            "launcher shortcuts with an extra word should still find the Git uninstaller"
        );
        assert!(
            select_uninstall_entry(
                "Git GUI",
                Path::new(r"C:\Program Files\Git\git-gui.exe"),
                &git
            )
            .is_some()
        );
    }

    #[test]
    fn rejects_ambiguous_or_missing_matches() {
        let target = Path::new(r"C:\Program Files\Demo\demo.exe");
        let ambiguous = vec![
            entry("Demo App", None, None, "unins1.exe"),
            entry("Demo App", None, None, "unins2.exe"),
        ];
        assert!(select_uninstall_entry("Demo App", target, &ambiguous).is_none());
        let unrelated = vec![entry("Other App", None, None, "other.exe")];
        assert!(select_uninstall_entry("Demo App", target, &unrelated).is_none());
        assert!(
            select_uninstall_entry("Demo App", target, &[entry("Demo App", None, None, " ")])
                .is_none()
        );
    }

    #[test]
    fn splits_quoted_and_unquoted_uninstall_commands() {
        assert_eq!(
            split_uninstall_command(r#""C:\Program Files\Demo\uninst.exe" /S /ui"#).unwrap(),
            (
                r"C:\Program Files\Demo\uninst.exe".to_owned(),
                "/S /ui".to_owned()
            )
        );
        assert_eq!(
            split_uninstall_command(r"MsiExec.exe /X{12345678-1234-1234-1234-123456789012}")
                .unwrap(),
            (
                "MsiExec.exe".to_owned(),
                "/X{12345678-1234-1234-1234-123456789012}".to_owned()
            )
        );
        assert_eq!(
            split_uninstall_command(r#""C:\Demo\uninst.exe""#).unwrap(),
            (r"C:\Demo\uninst.exe".to_owned(), String::new())
        );
        assert!(split_uninstall_command("   ").is_err());
        assert!(split_uninstall_command(r#""C:\Demo\uninst.exe"#).is_err());

        // Unquoted command paths with spaces resolve using the longest existing file prefix.
        let dir = tempfile::tempdir().unwrap();
        let exe = dir
            .path()
            .join("Program Files")
            .join("Demo App")
            .join("uninstall.exe");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, "x").unwrap();
        let command = format!("{} /S /ui", exe.display());
        let (parsed_exe, parsed_args) = split_uninstall_command(&command).unwrap();
        assert_eq!(Path::new(&parsed_exe), exe);
        assert_eq!(parsed_args, "/S /ui");
    }

    #[test]
    fn extracts_display_icon_paths_and_package_family_names() {
        assert_eq!(
            display_icon_path(r#""C:\Program Files\Demo\demo.exe",0"#).as_deref(),
            Some(r"c:\program files\demo\demo.exe")
        );
        assert_eq!(
            display_icon_path(r"C:\Program Files\Demo\demo.exe,-1").as_deref(),
            Some(r"c:\program files\demo\demo.exe")
        );
        assert_eq!(
            package_family_name("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App").unwrap(),
            "Microsoft.WindowsCalculator_8wekyb3d8bbwe"
        );
        assert!(package_family_name("Microsoft.WindowsCalculator_8wekyb3d8bbwe").is_err());
        assert!(package_family_name("Bad Name!App").is_err());
        assert!(package_family_name("Bad;Name!App").is_err());
        assert!(package_family_name("!App").is_err());
    }
}
