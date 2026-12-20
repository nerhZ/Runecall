//! Direct filesystem path browsing and file-name validation.
//!
//! Path browsing lists one directory on demand (no recursion or background index), triggered by
//! explicit paths such as `C:\`, `C:/dev`, `~\`, or `~/Documents`.

use std::fs;
use std::path::{Path, PathBuf};

pub const MAX_BROWSE_ENTRIES: usize = 500;
const MAX_BROWSE_READ: usize = 5_000;

/// A parsed explicit filesystem path query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedPathQuery {
    pub path: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowseEntry {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub size: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowseListing {
    pub entries: Vec<BrowseEntry>,
    pub truncated: bool,
    pub error: Option<String>,
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn is_path_separator(ch: char) -> bool {
    matches!(ch, '\\' | '/')
}

/// True when `text` begins with a Windows device namespace (`\\.\`, `\\?\`, `//./`, `//?/`,
/// including mixed-separator variants such as `\\./` or `\\?/`).
pub fn has_device_namespace_prefix(text: &str) -> bool {
    let mut chars = text.chars();
    matches!(
        (chars.next(), chars.next(), chars.next()),
        (Some(a), Some(b), Some('.' | '?')) if is_path_separator(a) && is_path_separator(b)
    )
}

/// True when `text` begins with a UNC root prefix using either separator style, excluding
/// device namespaces.
pub fn has_unc_prefix(text: &str) -> bool {
    if has_device_namespace_prefix(text) {
        return false;
    }
    let mut chars = text.chars();
    matches!(
        (chars.next(), chars.next()),
        (Some(a), Some(b)) if is_path_separator(a) && is_path_separator(b)
    )
}

fn parse_with_home(query: &str, home: Option<&Path>) -> Option<ParsedPathQuery> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Device namespaces are never browsable paths.
    if has_device_namespace_prefix(trimmed) {
        return None;
    }
    if trimmed == "~" || trimmed.starts_with("~/") || trimmed.starts_with(r"~\") {
        let home = home?;
        if trimmed.len() == 1 {
            return Some(ParsedPathQuery {
                path: home.to_path_buf(),
            });
        }
        // Confine `~/...` to the home directory. Empty separators collapse, drive prefixes and
        // `..` components are rejected instead of allowing the joined path to escape home.
        let mut path = home.to_path_buf();
        for part in trimmed[2..].split(['/', '\\']) {
            if part.is_empty() || part == "." {
                continue;
            }
            if part == ".." || part.contains(':') || part.chars().any(char::is_control) {
                return None;
            }
            path.push(part);
        }
        return Some(ParsedPathQuery { path });
    }
    let bytes = trimmed.as_bytes();
    if trimmed.starts_with('/') {
        return Some(ParsedPathQuery {
            path: PathBuf::from(trimmed),
        });
    }
    #[cfg(windows)]
    {
        if has_unc_prefix(trimmed) {
            return Some(ParsedPathQuery {
                path: PathBuf::from(trimmed),
            });
        }
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            if bytes.len() == 2 {
                let mut root = trimmed.to_owned();
                root.push(std::path::MAIN_SEPARATOR);
                return Some(ParsedPathQuery {
                    path: PathBuf::from(root),
                });
            }
            if matches!(bytes[2], b'/' | b'\\') {
                return Some(ParsedPathQuery {
                    path: PathBuf::from(trimmed),
                });
            }
        }
    }
    #[cfg(not(windows))]
    let _ = bytes;
    None
}

/// Parse an explicit absolute path query (`C:\`, `C:/dev`, `~\`, `~/Documents`, UNC paths).
pub fn parse_path_query(query: &str) -> Option<ParsedPathQuery> {
    parse_with_home(query, home_dir().as_deref())
}

/// Expand user-facing `~` paths for Settings folder inputs without allowing home escapes.
pub fn expand_user_path(raw: &str) -> Option<PathBuf> {
    parse_with_home(raw, home_dir().as_deref()).map(|parsed| parsed.path)
}

/// True when a Windows path query uses forward slashes for its root (`C:/...`, `~/...`, `/...`).
fn prefers_forward_slashes(query: &str) -> bool {
    let trimmed = query.trim();
    let bytes = trimmed.as_bytes();
    trimmed.starts_with('/')
        || trimmed.starts_with("~/")
        || (bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && bytes[2] == b'/')
}

fn format_path_with_style(path: &Path, forward: bool) -> String {
    let text = path.display().to_string();
    if cfg!(windows) {
        if forward {
            text.replace('\\', "/")
        } else {
            text.replace('/', "\\")
        }
    } else {
        text
    }
}

fn dir_query_with_style(path: &Path, forward: bool) -> String {
    let mut text = format_path_with_style(path, forward);
    if !text.ends_with(['\\', '/']) {
        text.push(if forward {
            '/'
        } else {
            std::path::MAIN_SEPARATOR
        });
    }
    text
}

fn style_forward_for_path(template: Option<&str>, path: &Path) -> bool {
    if !cfg!(windows) {
        return true;
    }
    let path_text = path.display().to_string();
    if path_text.starts_with(r"\\") {
        // UNC paths stay backslash-based unless the existing query explicitly uses `//`.
        return template.is_some_and(|t| t.trim_start().starts_with("//"));
    }
    match template {
        Some(t) => prefers_forward_slashes(t),
        None => prefers_forward_slashes(&path_text),
    }
}

/// Query text for opening a directory listing, with a trailing separator for easy extension.
pub fn dir_query(path: &Path) -> String {
    let forward = style_forward_for_path(None, path);
    dir_query_with_style(path, forward)
}

/// Like [`dir_query`], but preserves the separator style of `template` (the existing query) so
/// drilling into a forward-slash path keeps producing forward-slash queries.
pub fn dir_query_like(template: &str, path: &Path) -> String {
    if template.trim().is_empty() {
        return dir_query(path);
    }
    let forward = style_forward_for_path(Some(template), path);
    dir_query_with_style(path, forward)
}

/// Query text for an explicit file path.
pub fn file_query(path: &Path) -> String {
    path.display().to_string()
}

/// Like [`file_query`], but preserves the separator style of `template`.
pub fn file_query_like(template: &str, path: &Path) -> String {
    if template.trim().is_empty() {
        return file_query(path);
    }
    format_path_with_style(path, style_forward_for_path(Some(template), path))
}

/// Parent directory of `path`, ignoring empty parents.
pub fn parent_dir(path: &Path) -> Option<PathBuf> {
    let parent = path.parent()?;
    (!parent.as_os_str().is_empty()).then(|| parent.to_path_buf())
}

/// Lexically normalise a path by collapsing `.` and `..` components without touching the disk.
pub fn normalize_lexically(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                let popped = out
                    .components()
                    .next_back()
                    .is_some_and(|last| matches!(last, Component::Normal(_)));
                if popped {
                    out.pop();
                } else if !matches!(
                    out.components().next_back(),
                    Some(Component::RootDir | Component::Prefix(_))
                ) {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn normalized_path_text(path: &Path) -> String {
    let normalized = normalize_lexically(path);
    let mut text = normalized.to_string_lossy().replace('/', "\\");
    // `fs::canonicalize` returns verbatim `\\?\` paths on Windows; strip the prefix (and map
    // `\\?\UNC\` back to a normal UNC root) so canonical and lexical paths compare equal.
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
    if cfg!(windows) {
        text.make_ascii_lowercase();
    }
    text
}

/// Case-insensitive lexical path comparison on Windows, exact comparison elsewhere.
pub fn same_path(a: &Path, b: &Path) -> bool {
    normalized_path_text(a) == normalized_path_text(b)
}

fn canonical_existing_or_ancestor(path: &Path) -> Option<PathBuf> {
    let absolute = std::path::absolute(path).ok()?;
    if let Ok(canonical) = fs::canonicalize(&absolute) {
        return Some(normalize_lexically(&canonical));
    }
    let mut tail = Vec::new();
    let mut current = absolute.as_path();
    loop {
        if let Ok(canonical) = fs::canonicalize(current) {
            let mut resolved = normalize_lexically(&canonical);
            for part in tail.iter().rev() {
                resolved.push(part);
            }
            return Some(normalize_lexically(&resolved));
        }
        let name = current.file_name()?.to_os_string();
        tail.push(name);
        current = current.parent()?;
    }
}

/// Compare two paths after resolving links/junctions through their deepest existing ancestor.
pub fn same_canonical_path(a: &Path, b: &Path) -> bool {
    match (
        canonical_existing_or_ancestor(a),
        canonical_existing_or_ancestor(b),
    ) {
        (Some(a), Some(b)) => same_path(&a, &b),
        _ => same_path(a, b),
    }
}

/// True when `child` is `parent` or a descendant of it, resolving symlinks/junctions when possible.
pub fn path_contains(parent: &Path, child: &Path) -> bool {
    let parent = canonical_existing_or_ancestor(parent).unwrap_or_else(|| parent.to_path_buf());
    let child = canonical_existing_or_ancestor(child).unwrap_or_else(|| child.to_path_buf());
    let parent = normalized_path_text(&parent);
    let child = normalized_path_text(&child);
    child == parent
        || (child.starts_with(&parent)
            && (parent.ends_with('\\') || child.as_bytes().get(parent.len()) == Some(&b'\\')))
}

/// True when the trimmed query names a UNC network path (which must not be probed synchronously).
pub fn is_unc_query(query: &str) -> bool {
    cfg!(windows) && has_unc_prefix(query.trim())
}

fn is_reparse(path: &Path, metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
            && !crate::platform::is_cloud_reparse_point(path)
    }
    #[cfg(not(windows))]
    {
        let _ = (path, metadata);
        false
    }
}

fn is_hidden_or_system(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_HIDDEN: u32 = 0x0002;
        const FILE_ATTRIBUTE_SYSTEM: u32 = 0x0004;
        metadata.file_attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0
    }
    #[cfg(not(windows))]
    {
        let _ = metadata;
        false
    }
}

fn entry_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// List one directory (folders first, then case-insensitive name order), or a single file path.
pub fn browse_path(path: &Path) -> BrowseListing {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(err) => {
            return BrowseListing {
                entries: Vec::new(),
                truncated: false,
                error: Some(format!("{}: {err}", path.display())),
            };
        }
    };
    if metadata.is_file() {
        return BrowseListing {
            entries: vec![BrowseEntry {
                path: path.to_path_buf(),
                name: entry_name(path),
                is_dir: false,
                size: Some(metadata.len()),
            }],
            truncated: false,
            error: None,
        };
    }
    if !metadata.is_dir() {
        return BrowseListing {
            entries: Vec::new(),
            truncated: false,
            error: Some(format!("{} is not a file or folder", path.display())),
        };
    }
    let read = match fs::read_dir(path) {
        Ok(read) => read,
        Err(err) => {
            return BrowseListing {
                entries: Vec::new(),
                truncated: false,
                error: Some(format!("could not read {}: {err}", path.display())),
            };
        }
    };
    let mut entries = Vec::new();
    let mut truncated = false;
    for item in read {
        let Ok(item) = item else {
            continue;
        };
        let name = item.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let entry_path = item.path();
        let Ok(metadata) = fs::symlink_metadata(&entry_path) else {
            continue;
        };
        let Ok(file_type) = item.file_type() else {
            continue;
        };
        if file_type.is_symlink()
            || is_reparse(&entry_path, &metadata)
            || is_hidden_or_system(&metadata)
        {
            continue;
        }
        let is_dir = file_type.is_dir();
        if !is_dir && !file_type.is_file() {
            continue;
        }
        if entries.len() >= MAX_BROWSE_READ {
            truncated = true;
            break;
        }
        entries.push(BrowseEntry {
            path: entry_path,
            name,
            is_dir,
            size: (!is_dir).then_some(metadata.len()),
        });
    }
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.path.cmp(&b.path))
    });
    if entries.len() > MAX_BROWSE_ENTRIES {
        entries.truncate(MAX_BROWSE_ENTRIES);
        truncated = true;
    }
    BrowseListing {
        entries,
        truncated,
        error: None,
    }
}

/// Human-readable byte size for path-browsing subtitles.
pub fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0usize;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if value >= 10.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn reserved_device_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end()
        .to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    let bytes = stem.as_bytes();
    bytes.len() == 4
        && (stem.starts_with("COM") || stem.starts_with("LPT"))
        && matches!(bytes[3], b'1'..=b'9')
}

/// Validate a new file/folder name (without directory components) for Windows.
pub fn validate_entry_name(raw: &str) -> Result<String, String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err("Name cannot be empty".to_owned());
    }
    if name == "." || name == ".." {
        return Err("Name cannot be `.` or `..`".to_owned());
    }
    if name.chars().any(|ch| ch.is_control()) {
        return Err("Name cannot contain control characters".to_owned());
    }
    if let Some(bad) = name
        .chars()
        .find(|ch| matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'))
    {
        return Err(format!("Name cannot contain `{bad}`"));
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Err("Name cannot end with a dot or space".to_owned());
    }
    if name.encode_utf16().count() > 255 {
        return Err("Name is too long (255 characters max)".to_owned());
    }
    if reserved_device_name(name) {
        return Err(format!("`{name}` is a reserved Windows device name"));
    }
    Ok(name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn parses_explicit_paths_and_home_expansion() {
        assert!(parse_path_query("").is_none());
        assert!(parse_path_query("report").is_none());
        assert!(parse_path_query("C:report").is_none());
        let home = Path::new(r"C:\Users\Tester");
        assert_eq!(
            parse_with_home("~", Some(home)).unwrap().path,
            home.to_path_buf()
        );
        assert_eq!(
            parse_with_home(r"~\docs", Some(home)).unwrap().path,
            home.join("docs")
        );
        assert_eq!(
            parse_with_home("~/docs/notes", Some(home)).unwrap().path,
            home.join("docs/notes")
        );
        assert!(parse_with_home("~", None).is_none());
        assert_eq!(
            parse_with_home("~//docs", Some(home)).unwrap().path,
            home.join("docs"),
            "empty separators collapse inside home"
        );
        assert!(
            parse_with_home(r"~/C:\Windows", Some(home)).is_none(),
            "drive-prefixed home suffix must not escape home"
        );
        assert!(
            parse_with_home("~/../outside", Some(home)).is_none(),
            "parent traversal in ~/ must not escape home"
        );
        assert!(parse_path_query(r"\\.\PhysicalDrive0").is_none());
        assert!(parse_path_query(r"\\?\C:\Windows").is_none());
        assert!(parse_path_query(r"\\./PhysicalDrive0").is_none());
        assert!(parse_path_query(r"\\?/C:\Windows").is_none());
        assert!(parse_path_query(r"/\server\share").is_some());
        #[cfg(windows)]
        {
            assert!(parse_path_query(r"C:\").is_some());
            assert!(parse_path_query("C:/dev").is_some());
            assert!(parse_path_query(r"\\server\share").is_some());
            assert!(parse_path_query(r"\/server\share").is_some());
            assert_eq!(parse_path_query("C:").unwrap().path, PathBuf::from(r"C:\"));
            assert!(is_unc_query(r"\\server\share"));
            assert!(is_unc_query(r"\/server\share"));
            assert!(is_unc_query(r"/\server\share"));
            assert!(is_unc_query("//server/share"));
        }
        #[cfg(not(windows))]
        {
            assert!(parse_path_query("C:").is_none());
            assert!(parse_path_query("C:/dev").is_none());
            assert!(parse_path_query(r"\\server\share").is_none());
            assert!(parse_path_query(r"\/server\share").is_none());
            assert!(parse_path_query("/dev").is_some());
            assert!(!is_unc_query(r"\\server\share"));
            assert!(!is_unc_query("//server/share"));
        }
        assert!(!is_unc_query(r"\\?/C:\Windows"));
        assert!(!is_unc_query(r"\\./PhysicalDrive0"));
        assert!(!is_unc_query(r"C:\dev"));
    }

    #[cfg(windows)]
    #[test]
    fn verbatim_prefixes_compare_and_contain_like_plain_paths() {
        assert!(same_path(Path::new(r"\\?\C:\foo"), Path::new(r"C:\foo")));
        assert!(same_path(
            Path::new(r"\\?\UNC\server\share\dir"),
            Path::new(r"\\server\share\dir")
        ));
        assert!(path_contains(
            Path::new(r"\\?\C:\foo"),
            Path::new(r"C:\foo\bar")
        ));
        assert!(!path_contains(
            Path::new(r"C:\foo"),
            Path::new(r"\\?\C:\foobar")
        ));
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("nested");
        fs::create_dir(&nested).unwrap();
        let verbatim = PathBuf::from(format!(r"\\?\{}", nested.display()));
        assert!(path_contains(&verbatim, &nested));
        assert!(same_canonical_path(&verbatim, &nested));
    }

    #[test]
    fn dir_and_file_query_preserve_forward_slash_style() {
        #[cfg(windows)]
        {
            let nested = Path::new(r"C:\dev\project\nested");
            assert_eq!(dir_query_like("C:/dev/", nested), "C:/dev/project/nested/");
            assert_eq!(
                dir_query(Path::new("C:/dev/project/nested")),
                "C:/dev/project/nested/"
            );
            assert_eq!(
                dir_query_like(r"C:\dev", nested),
                "C:\\dev\\project\\nested\\"
            );
            assert_eq!(file_query_like("C:/dev/", nested), "C:/dev/project/nested");
            assert_eq!(
                file_query_like(r"C:\dev", nested),
                "C:\\dev\\project\\nested"
            );
            assert_eq!(dir_query(Path::new("C:")), "C:\\");
            let unc = Path::new(r"\\server\share\folder");
            assert_eq!(
                dir_query_like("C:/dev/", unc),
                "\\\\server\\share\\folder\\",
                "UNC target keeps backslashes when the query is drive-relative"
            );
            assert_eq!(
                dir_query_like("//server/share/", unc),
                "//server/share/folder/"
            );
            assert_eq!(dir_query(unc), "\\\\server\\share\\folder\\");
        }
        assert!(
            dir_query(Path::new("/tmp/demo")).ends_with("demo/"),
            "non-Windows paths always keep forward slashes"
        );
        assert_eq!(
            file_query(Path::new("/tmp/demo")),
            Path::new("/tmp/demo").display().to_string()
        );
    }

    #[test]
    fn browse_path_sorts_folders_first_and_filters_hidden_entries() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("beta.txt"), "12345").unwrap();
        fs::write(dir.path().join("Alpha.txt"), "x").unwrap();
        fs::write(dir.path().join(".hidden"), "secret").unwrap();
        fs::create_dir(dir.path().join("zeta")).unwrap();
        fs::create_dir(dir.path().join("Beta")).unwrap();
        let listing = browse_path(dir.path());
        assert!(listing.error.is_none(), "{:?}", listing.error);
        let names: Vec<&str> = listing.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["Beta", "zeta", "Alpha.txt", "beta.txt"]);
        assert!(listing.entries[0].is_dir);
        assert_eq!(listing.entries[3].size, Some(5));

        let file = dir.path().join("Alpha.txt");
        let single = browse_path(&file);
        assert_eq!(single.entries.len(), 1);
        assert!(!single.entries[0].is_dir);
        assert_eq!(single.entries[0].name, "Alpha.txt");
        assert_eq!(single.entries[0].size, Some(1));
        assert!(single.error.is_none());

        let missing = browse_path(&dir.path().join("missing"));
        assert!(missing.entries.is_empty());
        assert!(missing.error.is_some());
    }

    #[test]
    fn query_helpers_and_parent_navigation() {
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("nested");
        fs::create_dir(&nested).unwrap();
        fs::write(nested.join("file.txt"), "x").unwrap();
        let query = dir_query(&nested);
        assert!(query.ends_with(['\\', '/']));
        assert_eq!(parse_path_query(&query).unwrap().path, nested);
        assert_eq!(parent_dir(&nested.join("file.txt")), Some(nested.clone()));
        assert_eq!(
            file_query(&nested.join("file.txt")),
            nested.join("file.txt").display().to_string()
        );
        assert!(same_path(&nested, Path::new(&query)));
        let parent = parent_dir(&nested).unwrap();
        assert!(same_path(&parent, dir.path()));
        // Lexical `..` normalisation stops path-containment bypasses.
        let via_dotdot = dir.path().join("a").join("..").join("nested");
        assert!(same_path(&nested, &via_dotdot));
        let child = nested.join("file.txt");
        assert!(path_contains(dir.path(), &nested));
        assert!(path_contains(&nested, &child));
        assert!(!path_contains(&child, &nested));
        assert!(same_canonical_path(&nested, &via_dotdot));
    }

    #[test]
    fn sizes_and_entry_name_validation() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(1536), "1.5 KB");
        assert_eq!(format_size(15 * 1024 * 1024), "15 MB");

        assert_eq!(validate_entry_name("  new.txt  ").unwrap(), "new.txt");
        assert_eq!(validate_entry_name(" trailing ").unwrap(), "trailing");
        for bad in [
            "",
            "   ",
            ".",
            "..",
            "a/b",
            r"a\b",
            "a:b",
            "a*b",
            "trailing.",
            "CON",
            "nul.txt",
            "COM1",
            "lpt9.log",
            "bad\x01name",
        ] {
            assert!(
                validate_entry_name(bad).is_err(),
                "expected `{bad}` to be rejected"
            );
        }
        assert_eq!(
            validate_entry_name("COM10").unwrap(),
            "COM10",
            "only COM1..COM9 / LPT1..LPT9 are reserved"
        );
        assert!(validate_entry_name(&"a".repeat(256)).is_err());
    }
}
