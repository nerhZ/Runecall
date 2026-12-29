use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use super::changes::*;
use crate::model::{FileEntry, Settings};

#[derive(Clone, Debug, Default)]
pub struct FileScan {
    pub files: Vec<FileEntry>,
    pub issues: Vec<String>,
    /// Folders skipped because reading them needs administrator/root privileges.
    pub privileged_routes: Vec<PathBuf>,
}

#[derive(Default)]
pub(super) struct PrivilegedRouteSet {
    routes: BTreeMap<String, PathBuf>,
}

impl PrivilegedRouteSet {
    pub(super) fn push(&mut self, path: &Path) {
        let key = normalized_path_key(path);
        if self.routes.contains_key(&key) {
            return;
        }
        let mut boundary = key.len();
        while let Some(pos) = key[..boundary].rfind('\\') {
            if self.routes.contains_key(&key[..pos]) || self.routes.contains_key(&key[..=pos]) {
                return;
            }
            if pos == 0 {
                break;
            }
            boundary = pos;
        }
        let prefix = if key.ends_with('\\') {
            key.clone()
        } else {
            format!("{key}\\")
        };
        let descendants: Vec<String> = self
            .routes
            .range(prefix.clone()..)
            .take_while(|(existing, _)| existing.starts_with(&prefix))
            .map(|(existing, _)| existing.clone())
            .collect();
        for existing in descendants {
            self.routes.remove(&existing);
        }
        self.routes.insert(key, path.to_path_buf());
    }

    pub(super) fn into_routes(self) -> Vec<PathBuf> {
        self.routes.into_values().collect()
    }
}

#[cfg(test)]
pub(super) fn push_privileged_route(routes: &mut Vec<PathBuf>, path: &Path) {
    let mut set = PrivilegedRouteSet::default();
    for existing in routes.drain(..) {
        set.push(&existing);
    }
    set.push(path);
    *routes = set.into_routes();
}

pub(super) fn cmp_file_order(a: &FileEntry, b: &FileEntry) -> std::cmp::Ordering {
    a.search.cmp(&b.search).then_with(|| a.path.cmp(&b.path))
}

pub(super) fn is_file_list_sorted(files: &[FileEntry]) -> bool {
    files
        .windows(2)
        .all(|pair| cmp_file_order(&pair[0], &pair[1]) != std::cmp::Ordering::Greater)
}

/// Merge normal and privileged file lists, sorting by normalized path and removing duplicates.
/// Already-sorted inputs are merged linearly so large whole-drive indexes stay cheap.
pub fn merge_file_lists(mut base: Vec<FileEntry>, extra: &[FileEntry]) -> Vec<FileEntry> {
    if extra.is_empty() {
        dedup_normalized(&mut base);
        return base;
    }
    if base.is_empty() {
        let mut extra = extra.to_vec();
        if !is_file_list_sorted(&extra) {
            sort_and_dedup(&mut extra);
        }
        dedup_normalized(&mut extra);
        return extra;
    }
    if is_file_list_sorted(&base) && is_file_list_sorted(extra) {
        let mut merged = Vec::with_capacity(base.len() + extra.len());
        let mut base_iter = base.into_iter().peekable();
        let mut extra_index = 0usize;
        while let Some(base_file) = base_iter.peek() {
            if extra_index >= extra.len() {
                break;
            }
            match cmp_file_order(base_file, &extra[extra_index]) {
                std::cmp::Ordering::Less => {
                    merged.extend(base_iter.next());
                }
                std::cmp::Ordering::Greater => {
                    merged.push(extra[extra_index].clone());
                    extra_index += 1;
                }
                std::cmp::Ordering::Equal => {
                    merged.extend(base_iter.next());
                    extra_index += 1;
                }
            }
        }
        merged.extend(base_iter);
        if extra_index < extra.len() {
            merged.extend(extra[extra_index..].iter().cloned());
        }
        dedup_normalized(&mut merged);
        return merged;
    }
    let mut keys: HashSet<String> = base
        .iter()
        .map(|file| normalized_path_key(&file.path))
        .collect();
    for file in extra {
        if keys.insert(normalized_path_key(&file.path)) {
            base.push(file.clone());
        }
    }
    sort_and_dedup(&mut base);
    base
}

/// Compute the updated full index and privileged-only index after an elevated scan.
/// Intended to run on the background file index worker so large sorts never block the UI.
pub fn merge_privileged_scan(
    existing_files: &[FileEntry],
    existing_privileged: &[FileEntry],
    scanned_routes: &[PathBuf],
    roots: &[PathBuf],
    mut extra: Vec<FileEntry>,
) -> (Vec<FileEntry>, Vec<FileEntry>, usize) {
    retain_files_under_roots(&mut extra, roots);
    let existing_keys: HashSet<String> = existing_privileged
        .iter()
        .chain(existing_files.iter())
        .map(|file| normalized_path_key(&file.path))
        .collect();
    let mut remaining_privileged = existing_privileged.to_vec();
    remove_files_under_roots(&mut remaining_privileged, scanned_routes);
    let mut counted: HashSet<String> = HashSet::new();
    let added = extra
        .iter()
        .filter(|file| {
            let key = normalized_path_key(&file.path);
            counted.insert(key.clone()) && !existing_keys.contains(&key)
        })
        .count();
    let merged_privileged = merge_file_lists(remaining_privileged, &extra);
    let mut base = existing_files.to_vec();
    remove_files_under_roots(&mut base, scanned_routes);
    let merged = merge_file_lists(base, &extra);
    (merged, merged_privileged, added)
}

pub fn dir_read_is_privileged(err: &std::io::Error) -> bool {
    err.kind() == std::io::ErrorKind::PermissionDenied
}

pub(super) fn is_reparse_or_symlink(
    path: &Path,
    metadata: &fs::Metadata,
    file_type: fs::FileType,
) -> bool {
    if file_type.is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            // OneDrive Files-On-Demand entries are cloud reparse points; listing their metadata
            // does not hydrate content, so they remain indexable. Junctions, symlinks, mount
            // points, and device reparse points are skipped.
            return !crate::platform::is_cloud_reparse_point(path);
        }
    }
    #[cfg(not(windows))]
    let _ = (path, metadata);
    false
}

pub(super) fn is_hidden_or_system(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_HIDDEN: u32 = 0x0002;
        const FILE_ATTRIBUTE_SYSTEM: u32 = 0x0004;
        if metadata.file_attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0 {
            return true;
        }
    }
    #[cfg(not(windows))]
    let _ = metadata;
    false
}

pub(super) fn lexical_normalize(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => match out.components().next_back() {
                Some(Component::Normal(_)) => {
                    out.pop();
                }
                // A drive prefix without a root is drive-relative (`C:..\\file`),
                // so its parent traversal must remain significant. Only an actual
                // root clamps `..` (for example, `C:\\..\\file`).
                Some(Component::RootDir) => {}
                Some(Component::Prefix(_)) => out.push(Component::ParentDir.as_os_str()),
                _ => out.push(Component::ParentDir.as_os_str()),
            },
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        out.push(".");
    }
    out
}

#[cfg(not(windows))]
pub(super) fn push_unix_path_key_byte(byte: u8, out: &mut String) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    match byte {
        b'/' => out.push('\\'),
        b'\\' => out.push_str("%5C"),
        b'%' => out.push_str("%25"),
        0x80..=0xFF => {
            out.push('%');
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 0x0F)]));
        }
        _ => out.push(char::from(byte)),
    }
}

/// Build a reversible Unix path key. Unix `/` maps to the canonical key separator, while
/// literal backslashes, percent signs, and invalid UTF-8 bytes are escaped so distinct
/// files cannot collapse to the same lossy string.
#[cfg(not(windows))]
pub(super) fn push_unix_path_key(path: &Path, out: &mut String) {
    use std::os::unix::ffi::OsStrExt;

    let bytes = path.as_os_str().as_bytes();
    if let Ok(text) = std::str::from_utf8(bytes) {
        for ch in text.chars() {
            match ch {
                '/' => out.push('\\'),
                '\\' => out.push_str("%5C"),
                '%' => out.push_str("%25"),
                _ => out.push(ch),
            }
        }
    } else {
        for &byte in bytes {
            push_unix_path_key_byte(byte, out);
        }
    }
}

pub(super) fn normalized_path_key_into(path: &Path, out: &mut String) {
    out.clear();
    let normalized = lexical_normalize(path);
    #[cfg(windows)]
    for ch in normalized.to_string_lossy().chars() {
        let ch = if ch == '/' {
            '\\'
        } else {
            ch.to_ascii_lowercase()
        };
        out.push(ch);
    }
    #[cfg(not(windows))]
    push_unix_path_key(&normalized, out);
    let root_len = if cfg!(windows) { 3 } else { 1 };
    while out.len() > root_len && out.ends_with('\\') {
        out.pop();
    }
}

pub(super) fn normalized_path_key(path: &Path) -> String {
    let mut raw = String::new();
    normalized_path_key_into(path, &mut raw);
    raw
}

pub(super) fn key_is_same_or_child(key: &str, base: &str) -> bool {
    if key == base {
        return true;
    }
    if base == "." {
        let absolute =
            key.starts_with('\\') || (cfg!(windows) && key.as_bytes().get(1) == Some(&b':'));
        let parent = key == ".." || key.starts_with("..\\");
        return !absolute && !parent;
    }
    if !key.starts_with(base) {
        return false;
    }
    if base.ends_with('\\') {
        return key.len() > base.len();
    }
    key.as_bytes().get(base.len()) == Some(&b'\\')
}

pub(super) fn sorted_root_keys(roots: &[PathBuf]) -> Vec<String> {
    let mut keys: Vec<String> = roots.iter().map(|p| normalized_path_key(p)).collect();
    keys.sort();
    keys.dedup();
    keys
}

/// True when `file_key` equals or descends from any sorted/deduplicated removal prefix.
/// Checks each path ancestor with a binary search so the cost is O(depth * log P), not O(P).
pub(super) fn removal_prefixes_match(file_key: &str, remove_prefixes: &[String]) -> bool {
    let contains = |candidate: &str| {
        remove_prefixes
            .binary_search_by(|prefix| prefix.as_str().cmp(candidate))
            .is_ok()
    };
    if contains(file_key) {
        return true;
    }
    let mut boundary = file_key.len();
    while let Some(pos) = file_key[..boundary].rfind('\\') {
        if pos == 0 {
            if contains(&file_key[..=0]) {
                return true;
            }
            break;
        }
        if contains(&file_key[..=pos]) || contains(&file_key[..pos]) {
            return true;
        }
        boundary = pos;
    }
    false
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileScanOptions {
    pub include_system: bool,
    pub excludes: Vec<PathBuf>,
}

impl FileScanOptions {
    pub fn from_settings(settings: &Settings) -> Self {
        let excludes = settings
            .file_search_excludes
            .iter()
            .map(|raw| raw.trim())
            .filter(|trimmed| !trimmed.is_empty())
            .map(PathBuf::from)
            .collect();
        Self {
            include_system: settings.file_search_include_system,
            excludes,
        }
    }

    /// Options for elevated user-approved privileged-route scans.
    pub fn privileged() -> Self {
        Self {
            include_system: true,
            excludes: Vec::new(),
        }
    }
}

pub(super) fn path_is_excluded(path: &Path, exclude_keys: &[String]) -> bool {
    if exclude_keys.is_empty() {
        return false;
    }
    let key = normalized_path_key(path);
    removal_prefixes_match(&key, exclude_keys)
}

pub(super) fn is_filesystem_root(path: &Path) -> bool {
    if path.parent().is_none() {
        return true;
    }
    let raw = path.to_string_lossy();
    let bytes = raw.as_bytes();
    raw == "/"
        || raw == "\\"
        || (bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
        || (bytes.len() == 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'\\' | b'/'))
}

pub(super) fn skipped_dir_path(path: &Path, name: &str, include_system: bool) -> bool {
    let lower = name.to_ascii_lowercase();
    let always_skip = name.starts_with('.')
        || matches!(
            lower.as_str(),
            "$recycle.bin" | "system volume information" | "windowsapps" | "winsxs"
        );
    #[cfg(not(windows))]
    let root_mount = path.parent().is_some_and(|parent| parent == Path::new("/"));
    #[cfg(not(windows))]
    let always_skip = always_skip
        || (root_mount
            && matches!(
                lower.as_str(),
                "proc" | "sys" | "dev" | "run" | "snap" | "tmp" | "lost+found"
            ));
    if always_skip {
        return true;
    }
    if include_system {
        return false;
    }
    let at_root = path.parent().is_some_and(is_filesystem_root);
    if at_root
        && matches!(
            lower.as_str(),
            "windows"
                | "program files"
                | "program files (x86)"
                | "programdata"
                | "perflogs"
                | "recovery"
                | "msocache"
                | "intel"
                | "amd"
                | "nvidia"
                | "steamlibrary"
        )
    {
        return true;
    }
    #[cfg(not(windows))]
    if root_mount
        && matches!(
            lower.as_str(),
            "usr" | "lib" | "lib64" | "var" | "etc" | "opt" | "boot" | "sbin" | "bin"
        )
    {
        return true;
    }
    matches!(
        lower.as_str(),
        "node_modules"
            | "__pycache__"
            | "venv"
            | "site-packages"
            | "dist-packages"
            | "steamapps"
            | "curseforge"
            | "dart-sdk"
            | "gpucache"
            | "code cache"
            | "shadercache"
            | "cacheddata"
            | "appdata"
            | "my games"
            | "saved games"
            | "electronic arts"
            | "rockstar games"
            | "paradox interactive"
            | "wargaming.net"
            | "ubisoft"
            | "blizzard"
    )
}

pub(super) fn dedup_normalized(files: &mut Vec<FileEntry>) {
    let mut seen = HashSet::with_capacity(files.len());
    files.retain(|file| seen.insert(normalized_path_key(&file.path)));
}

pub(super) fn sort_and_dedup(files: &mut Vec<FileEntry>) {
    files.sort_unstable_by(cmp_file_order);
    // `cmp_file_order` is not necessarily adjacent for lexically equivalent paths.
    dedup_normalized(files);
}
