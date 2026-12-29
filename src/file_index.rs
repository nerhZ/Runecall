//! Background file index for the `f ` search keyword.
//!
//! Every enabled local drive (plus configured specific folders) is indexed by default. Scanning
//! is uncapped (every reachable file is kept), skips hidden entries, symlinks, reparse points, and
//! well-known system folders, and never blocks keystrokes (it runs on a worker thread). The index
//! is cached to disk for instant startup and updated incrementally from the filesystem watcher.

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Serialize};

use crate::model::{FileEntry, Settings};

const MAX_ISSUES: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefaultRoot {
    pub label: &'static str,
    pub path: PathBuf,
}

static DEFAULT_ROOTS: OnceLock<Vec<DefaultRoot>> = OnceLock::new();

/// Built-in user folders indexed by default (Desktop, Documents, Downloads, Pictures, Videos,
/// Music, and OneDrive), when they exist. Falls back to the Home folder when none of those exist.
pub fn default_root_entries() -> &'static [DefaultRoot] {
    DEFAULT_ROOTS
        .get_or_init(|| {
            let Some(dirs) = directories::UserDirs::new() else {
                return Vec::new();
            };
            let onedrive = dirs.home_dir().join("OneDrive");
            let candidates = [
                ("Desktop", dirs.desktop_dir().map(|p| p.to_path_buf())),
                ("Documents", dirs.document_dir().map(|p| p.to_path_buf())),
                ("Downloads", dirs.download_dir().map(|p| p.to_path_buf())),
                ("Pictures", dirs.picture_dir().map(|p| p.to_path_buf())),
                ("Videos", dirs.video_dir().map(|p| p.to_path_buf())),
                ("Music", dirs.audio_dir().map(|p| p.to_path_buf())),
                ("OneDrive", Some(onedrive)),
            ];
            let mut seen = Vec::new();
            let mut roots = Vec::new();
            for (label, path) in candidates {
                let Some(path) = path else { continue };
                if !path.is_dir() {
                    continue;
                }
                let key = normalized_path_key(&path);
                if seen.contains(&key) {
                    continue;
                }
                seen.push(key);
                roots.push(DefaultRoot { label, path });
            }
            if roots.is_empty() && dirs.home_dir().is_dir() {
                roots.push(DefaultRoot {
                    label: "Home",
                    path: dirs.home_dir().to_path_buf(),
                });
            }
            roots
        })
        .as_slice()
}

/// Whether a fixed drive root is enabled in Settings -> Files.
pub fn drive_enabled(settings: &Settings, root: &Path) -> bool {
    settings.file_search_index_drives
        && !settings.file_search_disabled_drives.iter().any(|disabled| {
            !disabled.trim().is_empty() && same_root(Path::new(disabled.trim()), root)
        })
}

fn enabled_drive_roots_from(settings: &Settings, system_roots: &[PathBuf]) -> Vec<PathBuf> {
    system_roots
        .iter()
        .filter(|root| root.is_dir() && drive_enabled(settings, root))
        .cloned()
        .collect()
}

/// Effective roots for background file search. Enabled drives seed the user's standard folders
/// first for scan priority, then add every enabled drive; specific folders adds the standard
/// folders plus configured extra folders.
#[cfg(test)]
pub fn configured_roots(settings: &Settings) -> Vec<PathBuf> {
    configured_roots_with_drives(settings, &crate::platform::system_index_roots())
}

/// Cached-drive variant of [`configured_roots`] for UI rendering and repeated app queries.
pub fn configured_roots_with_drives(settings: &Settings, system_roots: &[PathBuf]) -> Vec<PathBuf> {
    if !settings.file_search {
        return Vec::new();
    }
    let drives = enabled_drive_roots_from(settings, system_roots);
    let mut roots = Vec::new();
    if settings.file_search_specific_folders {
        for root in default_root_entries() {
            push_unique_root(&mut roots, root.path.clone());
        }
    } else if !drives.is_empty() {
        for root in default_root_entries() {
            if default_root_drive_enabled(settings, system_roots, &root.path) {
                push_unique_root(&mut roots, root.path.clone());
            }
        }
    }
    if settings.file_search_specific_folders {
        for raw in &settings.file_search_roots {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            push_unique_root(&mut roots, PathBuf::from(trimmed));
        }
    }
    for root in drives {
        push_unique_root(&mut roots, root);
    }
    roots
}

fn default_root_drive_enabled(settings: &Settings, system_roots: &[PathBuf], path: &Path) -> bool {
    let mut matched = false;
    for drive in system_roots {
        if path_within_roots(path, std::slice::from_ref(drive)) {
            matched = true;
            if drive_enabled(settings, drive) {
                return true;
            }
        }
    }
    !matched
}

fn push_unique_root(roots: &mut Vec<PathBuf>, path: PathBuf) {
    let key = normalized_path_key(&path);
    if !roots
        .iter()
        .any(|existing| normalized_path_key(existing) == key)
    {
        roots.push(path);
    }
}

/// True when two root paths refer to the same folder (case-insensitive on Windows).
pub fn same_root(a: &Path, b: &Path) -> bool {
    normalized_path_key(a) == normalized_path_key(b)
}

/// True when `path` equals or descends from any root in `roots`.
pub fn path_within_roots(path: &Path, roots: &[PathBuf]) -> bool {
    let key = normalized_path_key(path);
    roots
        .iter()
        .any(|root| key_is_same_or_child(&key, &normalized_path_key(root)))
}

#[derive(Clone, Debug, Default)]
pub struct FileScan {
    pub files: Vec<FileEntry>,
    pub issues: Vec<String>,
    /// Folders skipped because reading them needs administrator/root privileges.
    pub privileged_routes: Vec<PathBuf>,
}

#[derive(Default)]
struct PrivilegedRouteSet {
    routes: BTreeMap<String, PathBuf>,
}

impl PrivilegedRouteSet {
    fn push(&mut self, path: &Path) {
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

    fn into_routes(self) -> Vec<PathBuf> {
        self.routes.into_values().collect()
    }
}

#[cfg(test)]
fn push_privileged_route(routes: &mut Vec<PathBuf>, path: &Path) {
    let mut set = PrivilegedRouteSet::default();
    for existing in routes.drain(..) {
        set.push(&existing);
    }
    set.push(path);
    *routes = set.into_routes();
}

fn cmp_file_order(a: &FileEntry, b: &FileEntry) -> std::cmp::Ordering {
    a.search.cmp(&b.search).then_with(|| a.path.cmp(&b.path))
}

fn is_file_list_sorted(files: &[FileEntry]) -> bool {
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

fn is_reparse_or_symlink(path: &Path, metadata: &fs::Metadata, file_type: fs::FileType) -> bool {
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

fn is_hidden_or_system(metadata: &fs::Metadata) -> bool {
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

fn lexical_normalize(path: &Path) -> PathBuf {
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
fn push_unix_path_key_byte(byte: u8, out: &mut String) {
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
fn push_unix_path_key(path: &Path, out: &mut String) {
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

fn normalized_path_key_into(path: &Path, out: &mut String) {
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

fn normalized_path_key(path: &Path) -> String {
    let mut raw = String::new();
    normalized_path_key_into(path, &mut raw);
    raw
}

fn key_is_same_or_child(key: &str, base: &str) -> bool {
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

fn sorted_root_keys(roots: &[PathBuf]) -> Vec<String> {
    let mut keys: Vec<String> = roots.iter().map(|p| normalized_path_key(p)).collect();
    keys.sort();
    keys.dedup();
    keys
}

/// True when `file_key` equals or descends from any sorted/deduplicated removal prefix.
/// Checks each path ancestor with a binary search so the cost is O(depth * log P), not O(P).
fn removal_prefixes_match(file_key: &str, remove_prefixes: &[String]) -> bool {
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

fn path_is_excluded(path: &Path, exclude_keys: &[String]) -> bool {
    if exclude_keys.is_empty() {
        return false;
    }
    let key = normalized_path_key(path);
    removal_prefixes_match(&key, exclude_keys)
}

fn is_filesystem_root(path: &Path) -> bool {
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

fn skipped_dir_path(path: &Path, name: &str, include_system: bool) -> bool {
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

fn dedup_normalized(files: &mut Vec<FileEntry>) {
    let mut seen = HashSet::with_capacity(files.len());
    files.retain(|file| seen.insert(normalized_path_key(&file.path)));
}

fn sort_and_dedup(files: &mut Vec<FileEntry>) {
    files.sort_unstable_by(cmp_file_order);
    // `cmp_file_order` is not necessarily adjacent for lexically equivalent paths.
    dedup_normalized(files);
}

const CACHE_MAGIC: &[u8; 8] = b"RNCIDX9\0";
/// Previous cache magics that stay recognizable as intact-but-stale. They never load (load
/// paths gate on `CACHE_MAGIC` alone), but `valid_cache_format_bytes` accepts them so
/// `save_cache` can replace them after a rescan instead of refusing forever. Bumped whenever
/// compiled-in scan rules (such as the built-in ignore defaults) change the indexed set.
const STALE_CACHE_MAGICS: &[&[u8; 8]] = &[b"RNCIDX8\0", b"RNCIDX7\0", b"RNCIDX6\0"];
const LEGACY_CACHE_VERSION: u32 = 2;

/// Whether the bytes carry the current or a known stale cache magic.
fn any_cache_magic(bytes: &[u8]) -> bool {
    bytes.starts_with(CACHE_MAGIC)
        || STALE_CACHE_MAGICS
            .iter()
            .any(|magic| bytes.starts_with(*magic))
}

#[derive(Serialize, Deserialize)]
struct LegacyFileIndexCache {
    version: u32,
    roots: Vec<String>,
    files: Vec<String>,
}

fn push_varint(out: &mut Vec<u8>, mut value: u32) {
    while value >= 0x80 {
        out.push((value as u8) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn push_varint_u64(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push((value as u8) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn take_varint_u64(bytes: &[u8], pos: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    let mut shift = 0u32;
    loop {
        let byte = *bytes.get(*pos)?;
        *pos += 1;
        if shift >= 64 {
            return None;
        }
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
        shift += 7;
    }
}

fn take_varint(bytes: &[u8], pos: &mut usize) -> Option<u32> {
    let mut value = 0u32;
    let mut shift = 0u32;
    loop {
        let byte = *bytes.get(*pos)?;
        *pos += 1;
        if shift >= 32 {
            return None;
        }
        value |= u32::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
        shift += 7;
    }
}

#[cfg(unix)]
fn cache_path_bytes(path: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    path.as_os_str().as_bytes().to_vec()
}

#[cfg(windows)]
fn cache_path_bytes(path: &Path) -> Vec<u8> {
    path.to_string_lossy().into_owned().into_bytes()
}

#[cfg(unix)]
fn cache_path_from_bytes(bytes: &[u8]) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    Some(PathBuf::from(std::ffi::OsString::from_vec(bytes.to_vec())))
}

#[cfg(windows)]
fn cache_path_from_bytes(bytes: &[u8]) -> Option<PathBuf> {
    String::from_utf8(bytes.to_vec()).ok().map(PathBuf::from)
}

fn encode_binary_cache(
    roots: &[PathBuf],
    options: &FileScanOptions,
    files: &[FileEntry],
) -> Result<Vec<u8>, String> {
    let root_bytes: Vec<Vec<u8>> = roots.iter().map(|root| cache_path_bytes(root)).collect();
    let root_keys = sorted_root_keys(roots);
    let mut exclude_bytes: Vec<Vec<u8>> = options
        .excludes
        .iter()
        .map(|path| cache_path_bytes(path))
        .collect();
    exclude_bytes.sort();
    exclude_bytes.dedup();
    let mut key_buf = String::new();
    let mut selected: Vec<&FileEntry> = Vec::with_capacity(files.len());
    for file in files {
        normalized_path_key_into(&file.path, &mut key_buf);
        if root_keys
            .iter()
            .any(|root| key_is_same_or_child(&key_buf, root))
        {
            selected.push(file);
        }
    }
    let file_count =
        u32::try_from(selected.len()).map_err(|_| "File index is too large to cache".to_owned())?;
    let mut out = Vec::with_capacity(selected.len().saturating_mul(21) + 64);
    out.extend_from_slice(CACHE_MAGIC);
    push_varint(&mut out, root_bytes.len() as u32);
    for root in &root_bytes {
        let len = u32::try_from(root.len())
            .map_err(|_| "File search root is too long to cache".to_owned())?;
        push_varint(&mut out, len);
        out.extend_from_slice(root);
    }
    out.push(u8::from(options.include_system));
    push_varint(&mut out, exclude_bytes.len() as u32);
    for exclude in &exclude_bytes {
        let len = u32::try_from(exclude.len())
            .map_err(|_| "Excluded folder path is too long to cache".to_owned())?;
        push_varint(&mut out, len);
        out.extend_from_slice(exclude);
    }
    push_varint(&mut out, file_count);
    let mut previous: Vec<u8> = Vec::new();
    for file in selected {
        let raw = cache_path_bytes(&file.path);
        let bytes = raw.as_slice();
        let mut prefix = 0usize;
        let max_prefix = previous.len().min(bytes.len());
        while prefix < max_prefix && previous[prefix] == bytes[prefix] {
            prefix += 1;
        }
        let suffix = &bytes[prefix..];
        push_varint(&mut out, prefix as u32);
        push_varint(&mut out, suffix.len() as u32);
        out.extend_from_slice(suffix);
        out.push(file.rank);
        push_varint_u64(&mut out, file.modified);
        previous.clear();
        previous.extend_from_slice(bytes);
    }
    Ok(out)
}

fn decode_binary_header(bytes: &[u8]) -> Option<(Vec<PathBuf>, FileScanOptions, usize)> {
    // Accepts current and known-stale magics; load paths gate on `CACHE_MAGIC` themselves so
    // stale caches are validated for replaceability but never loaded.
    if !any_cache_magic(bytes) {
        return None;
    }
    let mut pos = CACHE_MAGIC.len();
    let root_count = take_varint(bytes, &mut pos)? as usize;
    if root_count > 64 {
        return None;
    }
    let mut cached_roots = Vec::with_capacity(root_count);
    for _ in 0..root_count {
        let len = take_varint(bytes, &mut pos)? as usize;
        let end = pos.checked_add(len)?;
        let raw = bytes.get(pos..end)?;
        pos = end;
        cached_roots.push(cache_path_from_bytes(raw)?);
    }
    let include_system = match *bytes.get(pos)? {
        0 => false,
        1 => true,
        _ => return None,
    };
    pos += 1;
    let exclude_count = take_varint(bytes, &mut pos)? as usize;
    if exclude_count > 1024 {
        return None;
    }
    let mut cached_excludes = Vec::with_capacity(exclude_count);
    for _ in 0..exclude_count {
        let len = take_varint(bytes, &mut pos)? as usize;
        let end = pos.checked_add(len)?;
        let raw = bytes.get(pos..end)?;
        pos = end;
        cached_excludes.push(cache_path_from_bytes(raw)?);
    }
    Some((
        cached_roots,
        FileScanOptions {
            include_system,
            excludes: cached_excludes,
        },
        pos,
    ))
}

fn decode_binary_cache(
    bytes: &[u8],
    roots: &[PathBuf],
    options: &FileScanOptions,
) -> Option<Vec<FileEntry>> {
    let (cached_roots, cached_options, mut pos) = decode_binary_header(bytes)?;
    let root_keys = sorted_root_keys(roots);
    if sorted_root_keys(&cached_roots) != root_keys
        || cached_options.include_system != options.include_system
        || sorted_root_keys(&cached_options.excludes) != sorted_root_keys(&options.excludes)
    {
        return None;
    }
    let file_count = take_varint(bytes, &mut pos)? as usize;
    if file_count > bytes.len().saturating_sub(pos) {
        return None;
    }
    let mut files = Vec::with_capacity(file_count);
    let mut previous = Vec::<u8>::new();
    for _ in 0..file_count {
        let prefix = take_varint(bytes, &mut pos)? as usize;
        let suffix_len = take_varint(bytes, &mut pos)? as usize;
        if prefix > previous.len() {
            return None;
        }
        let end = pos.checked_add(suffix_len)?;
        let suffix = bytes.get(pos..end)?;
        pos = end;
        let rank = *bytes.get(pos)?;
        pos += 1;
        let modified = take_varint_u64(bytes, &mut pos)?;
        let mut raw = Vec::with_capacity(prefix + suffix_len);
        raw.extend_from_slice(&previous[..prefix]);
        raw.extend_from_slice(suffix);
        let path = cache_path_from_bytes(&raw)?;
        let key = normalized_path_key(&path);
        if !root_keys
            .iter()
            .any(|root| key_is_same_or_child(&key, root))
        {
            return None;
        }
        previous.clear();
        previous.extend_from_slice(&raw);
        files.push(FileEntry::from_path_with_meta(path, Some(rank), modified));
    }
    if pos != bytes.len() {
        return None;
    }
    let exclude_keys = sorted_root_keys(&options.excludes);
    files.retain(|file| !path_is_excluded(&file.path, &exclude_keys));
    Some(files)
}

fn decode_legacy_json_cache(
    bytes: &[u8],
    roots: &[PathBuf],
    options: &FileScanOptions,
) -> Option<Vec<FileEntry>> {
    let cache: LegacyFileIndexCache = serde_json::from_slice(bytes).ok()?;
    if cache.version != LEGACY_CACHE_VERSION {
        return None;
    }
    let cached_roots: Vec<PathBuf> = cache.roots.iter().map(PathBuf::from).collect();
    if sorted_root_keys(&cached_roots) != sorted_root_keys(roots) {
        return None;
    }
    let root_keys = sorted_root_keys(roots);
    let exclude_keys = sorted_root_keys(&options.excludes);
    // Legacy caches predate the built-in defaults, so no negation of them can exist yet;
    // filter default-excluded entries instead of letting stale rules survive the upgrade.
    let defaults = DefaultStacks::new(roots, options.include_system);
    let mut files = Vec::with_capacity(cache.files.len());
    for path in cache.files.into_iter().map(PathBuf::from) {
        let key = normalized_path_key(&path);
        if !root_keys
            .iter()
            .any(|root| key_is_same_or_child(&key, root))
        {
            return None;
        }
        // Exclusions remain a filter for backwards compatibility, but an
        // entry outside every declared root makes the cache invalid.
        if !path_is_excluded(&path, &exclude_keys)
            && (defaults.is_empty() || !defaults.excludes(&path, false))
        {
            files.push(FileEntry::from_path(path));
        }
    }
    sort_and_dedup(&mut files);
    Some(files)
}

pub(crate) fn valid_cache_bytes(
    bytes: &[u8],
    roots: &[PathBuf],
    options: &FileScanOptions,
) -> bool {
    if bytes.starts_with(CACHE_MAGIC) {
        decode_binary_cache(bytes, roots, options).is_some()
    } else {
        decode_legacy_json_cache(bytes, roots, options).is_some()
    }
}

/// Validate a cache using the roots/options encoded in the cache itself. This
/// distinguishes a stale but intact cache from damaged or unrelated bytes when
/// deciding whether a save may replace an existing file.
fn valid_cache_format_bytes(bytes: &[u8]) -> bool {
    if any_cache_magic(bytes) {
        let Some((roots, options, _)) = decode_binary_header(bytes) else {
            return false;
        };
        decode_binary_cache(bytes, &roots, &options).is_some()
    } else {
        let Ok(cache) = serde_json::from_slice::<LegacyFileIndexCache>(bytes) else {
            return false;
        };
        let roots: Vec<PathBuf> = cache.roots.iter().map(PathBuf::from).collect();
        decode_legacy_json_cache(bytes, &roots, &FileScanOptions::default()).is_some()
    }
}

/// Migrate only a complete cache for the current roots and scan options.
pub(crate) fn migrate_cache_if_plaintext(
    path: &Path,
    roots: &[PathBuf],
    options: &FileScanOptions,
) -> Result<bool, String> {
    if roots.is_empty() {
        return Ok(false);
    }
    crate::secure_store::migrate_file_if_plaintext_with_validator(path, |bytes| {
        valid_cache_bytes(bytes, roots, options)
    })
}

/// Load a cached index plus whether it came from the legacy JSON format.
pub fn load_cache_with_legacy(
    path: &Path,
    roots: &[PathBuf],
    options: &FileScanOptions,
) -> Option<(Vec<FileEntry>, bool)> {
    if roots.is_empty() {
        return None;
    }
    let bytes = crate::secure_store::read_bytes_with_validator(path, |bytes| {
        valid_cache_bytes(bytes, roots, options)
    })
    .ok()??;
    if bytes.starts_with(CACHE_MAGIC) {
        decode_binary_cache(&bytes, roots, options).map(|files| (files, false))
    } else {
        decode_legacy_json_cache(&bytes, roots, options).map(|files| (files, true))
    }
}

/// Load a cached index when the version and effective root set match.
pub fn load_cache(
    path: &Path,
    roots: &[PathBuf],
    options: &FileScanOptions,
) -> Option<Vec<FileEntry>> {
    load_cache_with_legacy(path, roots, options).map(|(files, _)| files)
}

/// Cache file holding files found by an elevated privileged-route scan.
pub fn privileged_cache_path(index_cache: &Path) -> PathBuf {
    let name = index_cache
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file-index.json".to_owned());
    let privileged_name = match name.strip_suffix(".json") {
        Some(stem) => format!("{stem}-privileged.json"),
        None => format!("{name}-privileged"),
    };
    index_cache.with_file_name(privileged_name)
}

/// Serialize and encrypt a file index cache without touching the disk.
pub fn encode_cache(
    roots: &[PathBuf],
    options: &FileScanOptions,
    files: &[FileEntry],
) -> Result<Vec<u8>, String> {
    let bytes = encode_binary_cache(roots, options, files)?;
    crate::secure_store::encrypt_bytes(&bytes)
}

pub(crate) fn ensure_cache_replaceable(path: &Path) -> Result<(), String> {
    let existing = crate::secure_store::read_bytes_with_validator(path, valid_cache_format_bytes)
        .map_err(|err| {
        format!(
            "refusing to replace damaged file index cache {}: {err}",
            path.display()
        )
    })?;
    if existing.is_some_and(|bytes| !valid_cache_format_bytes(&bytes)) {
        return Err(format!(
            "refusing to replace invalid file index cache {}",
            path.display()
        ));
    }
    Ok(())
}

/// Persist the index with its root set so stale roots are ignored on the next startup.
/// Existing damaged or unrecognized files are preserved rather than replaced.
pub fn save_cache(
    path: &Path,
    roots: &[PathBuf],
    options: &FileScanOptions,
    files: &[FileEntry],
) -> Result<(), String> {
    let encrypted = encode_cache(roots, options, files)?;
    ensure_cache_replaceable(path)?;
    crate::config::write_atomic_bytes(path, &encrypted)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileScanProgress {
    pub dirs_scanned: usize,
    pub files_found: usize,
}

/// Scan the given roots without following links/reparse points. Files are returned sorted by
/// normalized path so cache front-coding and incremental merges stay linear.
#[cfg(test)]
fn scan_file_roots(roots: &[PathBuf]) -> FileScan {
    scan_file_roots_with_progress(roots, &FileScanOptions::default(), None, &mut |_| {})
}

fn metadata_modified_secs(metadata: &fs::Metadata) -> u64 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |dur| dur.as_secs())
}

fn dir_has_cachedir_tag(entries: &[fs::DirEntry]) -> bool {
    entries
        .iter()
        .any(|entry| entry.file_name().eq_ignore_ascii_case("CACHEDIR.TAG"))
}

/// `.gitignore` is discovered in every directory (pre-existing behavior); `.runeignore` is
/// read only at each search root and governs that root's whole subtree.
pub(crate) const GITIGNORE_FILE: &str = ".gitignore";
pub(crate) const RUNEIGNORE_FILE: &str = ".runeignore";

/// Ignore file names that classify as ignore-file events for the watcher and change planner
/// (case-insensitive). Discovery itself is narrower: see `IgnoreStack::from_dir`.
pub(crate) const IGNORE_FILE_NAMES: &[&str] = &[GITIGNORE_FILE, RUNEIGNORE_FILE];

/// Whether a file name is one of the ignore files (case-insensitive, matching the existing
/// platform case behavior for ignore file discovery).
pub(crate) fn is_ignore_file_name(name: &std::ffi::OsStr) -> bool {
    IGNORE_FILE_NAMES
        .iter()
        .any(|candidate| name.eq_ignore_ascii_case(*candidate))
}

const MAX_IGNORE_FILE_BYTES: u64 = 64 * 1024;

#[derive(Clone, Debug)]
struct IgnoreRule {
    pattern: String,
    negated: bool,
    dir_only: bool,
    anchored: bool,
}

#[derive(Clone, Debug)]
struct IgnoreStack {
    base_dir: String,
    rules: Arc<[IgnoreRule]>,
    parent: Option<Arc<IgnoreStack>>,
}

/// Built-in exclusions applied at any depth below every scanned root. They form the
/// lowest-priority ignore layer, so per-directory ignore files (including negations) override
/// them wherever the directory-pruning model allows. `include_system` and privileged scans
/// bypass this layer entirely.
const DEFAULT_IGNORE_RULES: &str = "\
# User documents, images, media, data, and archives remain searchable.
# Configuration files (JSON and XML remain searchable as data formats)
*.toml
*.yaml
*.yml
*.ini
*.cfg
*.conf
*.config
*.properties
*.env
# Python environments and build artifacts
.venv/
venv/
__pycache__/
*.py[cod]
*.egg-info/
build/
dist/
.pytest_cache/
.mypy_cache/
.ruff_cache/
# Version control, editors, and OS noise
.git/
.github/
.vscode/
.idea/
.DS_Store
*.log
";

static DEFAULT_RULES: OnceLock<Arc<[IgnoreRule]>> = OnceLock::new();

fn default_ignore_rules() -> &'static Arc<[IgnoreRule]> {
    DEFAULT_RULES.get_or_init(|| Arc::from(parse_ignore_rules(DEFAULT_IGNORE_RULES)))
}

/// The built-in defaults as the bottom ignore layer for one scanned root. The rule list is
/// shared across roots and scans; only the small stack node is allocated per root.
fn default_ignore_stack(root: &Path) -> Option<Arc<IgnoreStack>> {
    let rules = default_ignore_rules();
    if rules.is_empty() {
        return None;
    }
    Some(Arc::new(IgnoreStack {
        base_dir: normalize_ignore_path(root),
        rules: Arc::clone(rules),
        parent: None,
    }))
}

fn normalize_ignore_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        let ch = if ch == '\\' {
            '/'
        } else if cfg!(windows) {
            ch.to_ascii_lowercase()
        } else {
            ch
        };
        out.push(ch);
    }
    while out.len() > 1 && out.ends_with('/') {
        out.pop();
    }
    out
}

fn normalize_ignore_pattern(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        let ch = if ch == '\\' {
            '/'
        } else if cfg!(windows) {
            ch.to_ascii_lowercase()
        } else {
            ch
        };
        out.push(ch);
    }
    out
}

fn parse_ignore_rules(contents: &str) -> Vec<IgnoreRule> {
    let mut rules = Vec::new();
    for raw_line in contents.lines() {
        let line = raw_line.trim_end_matches(['\r', '\n']);
        let trimmed = line.trim_end();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut s = trimmed;
        let mut negated = false;
        if let Some(rest) = s.strip_prefix('!') {
            negated = true;
            s = rest;
        } else if let Some(rest) = s.strip_prefix(r"\#").or_else(|| s.strip_prefix(r"\!")) {
            s = rest;
        }
        if s.is_empty() {
            continue;
        }
        let dir_only = s.ends_with('/');
        if dir_only {
            s = s.trim_end_matches('/');
        }
        if s.is_empty() {
            continue;
        }
        let norm = normalize_ignore_pattern(s);
        let anchored = norm.contains('/');
        let pattern = norm.strip_prefix('/').unwrap_or(&norm).to_owned();
        if pattern.is_empty() {
            continue;
        }
        rules.push(IgnoreRule {
            pattern,
            negated,
            dir_only,
            anchored,
        });
    }
    rules
}

/// Backtracking star stack for `glob_match`. Patterns rarely contain more than a handful of
/// `*` so the common case never touches the heap; pathological patterns overflow to a Vec.
struct StarStack {
    inline: [(usize, usize, bool); 8],
    overflow: Vec<(usize, usize, bool)>,
    depth: usize,
}

impl StarStack {
    fn new() -> Self {
        Self {
            inline: [(0, 0, false); 8],
            overflow: Vec::new(),
            depth: 0,
        }
    }

    fn push(&mut self, entry: (usize, usize, bool)) {
        if self.depth < self.inline.len() {
            self.inline[self.depth] = entry;
        } else {
            self.overflow.push(entry);
        }
        self.depth += 1;
    }

    fn pop(&mut self) -> Option<(usize, usize, bool)> {
        if self.depth == 0 {
            return None;
        }
        self.depth -= 1;
        if self.depth < self.inline.len() {
            Some(self.inline[self.depth])
        } else {
            self.overflow.pop()
        }
    }
}

/// Step budget for one glob match. Loop iterations and character-class bytes scanned both
/// charge it, so a single pathological rule cannot multiply work per indexed entry without
/// bound (ignore files up to 64 KiB are accepted, so an uncharged class scan could otherwise
/// cost text_len × class_len per match call).
const MAX_GLOB_STEPS: usize = 8192;

/// Outcome of matching a `[...]` character class against one text byte.
enum ClassMatch {
    /// Well-formed class matched; the pattern resumes at the contained index.
    Matched(usize),
    /// Well-formed class did not match the byte (also returned when the step budget runs out
    /// mid-scan, which only happens for pathological classes far larger than any real one).
    NoMatch,
    /// Unterminated class: the `[` compares as a literal byte.
    Literal,
}

/// Match the `[...]` class opening at `open` (pattern[open] == b'[') against byte `c`.
/// Supports ranges (`a-z`), negation (`[!...]` / `[^...]`), and a literal `]` as the first
/// class character. Classes never match `/`, mirroring `?`. Allocation-free; every scanned
/// byte charges the caller's step budget so re-scans during backtracking stay bounded.
fn class_match(p: &[u8], open: usize, c: u8, steps: &mut usize) -> ClassMatch {
    let mut i = open + 1;
    let negated = matches!(p.get(i), Some(b'!') | Some(b'^'));
    if negated {
        i += 1;
    }
    let mut first = true;
    let mut matched = false;
    while let Some(&b) = p.get(i) {
        *steps += 1;
        if *steps > MAX_GLOB_STEPS {
            return ClassMatch::NoMatch;
        }
        if b == b']' && !first {
            return if matched != negated {
                ClassMatch::Matched(i + 1)
            } else {
                ClassMatch::NoMatch
            };
        }
        first = false;
        // Range `lo-hi`; a `-` directly before the closing `]` stays a literal.
        if p.get(i + 1) == Some(&b'-')
            && let Some(&hi) = p.get(i + 2)
            && hi != b']'
        {
            if b <= c && c <= hi {
                matched = true;
            }
            i += 3;
            continue;
        }
        if b == c {
            matched = true;
        }
        i += 1;
    }
    ClassMatch::Literal
}

fn glob_match(pattern: &str, text: &str) -> bool {
    let p = pattern.as_bytes();
    let t = text.as_bytes();
    let mut pi = 0usize;
    let mut ti = 0usize;
    let mut stars = StarStack::new();
    let mut steps = 0usize;
    loop {
        steps += 1;
        if steps > MAX_GLOB_STEPS {
            return false;
        }
        if ti < t.len() && pi < p.len() && p[pi] == b'*' {
            if pi + 1 < p.len() && p[pi + 1] == b'*' {
                let mut next = pi + 2;
                if next < p.len() && p[next] == b'/' {
                    next += 1;
                }
                stars.push((next, ti, true));
                pi = next;
            } else {
                stars.push((pi + 1, ti, false));
                pi += 1;
            }
            continue;
        }
        if ti < t.len() && pi < p.len() {
            if p[pi] == b'[' && t[ti] != b'/' {
                match class_match(p, pi, t[ti], &mut steps) {
                    ClassMatch::Matched(next) => {
                        pi = next;
                        ti += 1;
                        continue;
                    }
                    ClassMatch::NoMatch => {}
                    ClassMatch::Literal => {
                        if t[ti] == b'[' {
                            pi += 1;
                            ti += 1;
                            continue;
                        }
                    }
                }
            } else if p[pi] == t[ti] || (p[pi] == b'?' && t[ti] != b'/') {
                pi += 1;
                ti += 1;
                continue;
            }
        }
        if ti == t.len() {
            while pi < p.len() && p[pi] == b'*' {
                if pi + 1 < p.len() && p[pi + 1] == b'*' {
                    pi += 2;
                    if pi < p.len() && p[pi] == b'/' {
                        pi += 1;
                    }
                } else {
                    pi += 1;
                }
            }
            if pi == p.len() {
                return true;
            }
        }
        let mut backtracked = false;
        while let Some((sp, mut st, any)) = stars.pop() {
            if st < t.len() && (any || t[st] != b'/') {
                st += 1;
                stars.push((sp, st, any));
                pi = sp;
                ti = st;
                backtracked = true;
                break;
            }
        }
        if !backtracked {
            return false;
        }
    }
}

impl IgnoreStack {
    /// Build the ignore chain for one directory. `.gitignore` is read in every directory;
    /// `.runeignore` only when `dir` is a search root (`is_root`), chaining above `.gitignore`
    /// so the root's Runecall-specific rules win. Nested `.runeignore` files have no effect.
    fn from_dir(
        dir: &Path,
        parent: Option<Arc<IgnoreStack>>,
        is_root: bool,
    ) -> Option<Arc<IgnoreStack>> {
        let stack = Self::from_named_file(dir, GITIGNORE_FILE, parent);
        if is_root {
            Self::from_named_file(dir, RUNEIGNORE_FILE, stack)
        } else {
            stack
        }
    }

    fn from_named_file(
        dir: &Path,
        file_name: &str,
        parent: Option<Arc<IgnoreStack>>,
    ) -> Option<Arc<IgnoreStack>> {
        let ignore_path = dir.join(file_name);
        let Ok(meta) = fs::symlink_metadata(&ignore_path) else {
            return parent;
        };
        if !meta.is_file() || meta.len() > MAX_IGNORE_FILE_BYTES {
            return parent;
        }
        let Ok(contents) = fs::read_to_string(&ignore_path) else {
            return parent;
        };
        let rules = parse_ignore_rules(&contents);
        if rules.is_empty() {
            return parent;
        }
        Some(Arc::new(Self {
            base_dir: normalize_ignore_path(dir),
            rules: Arc::from(rules),
            parent,
        }))
    }

    fn from_entries(
        dir: &Path,
        entries: &[fs::DirEntry],
        parent: Option<Arc<IgnoreStack>>,
        is_root: bool,
    ) -> Option<Arc<IgnoreStack>> {
        let has_gitignore = entries
            .iter()
            .any(|entry| entry.file_name().eq_ignore_ascii_case(GITIGNORE_FILE));
        let has_runeignore = is_root
            && entries
                .iter()
                .any(|entry| entry.file_name().eq_ignore_ascii_case(RUNEIGNORE_FILE));
        if !has_gitignore && !has_runeignore {
            return parent;
        }
        Self::from_dir(dir, parent, is_root)
    }

    fn for_ancestor_chain(
        dir: &Path,
        root_keys: &[String],
        include_system: bool,
    ) -> Option<Arc<IgnoreStack>> {
        let mut best_chain: Option<Vec<PathBuf>> = None;
        for root_key in root_keys {
            let mut chain = Vec::new();
            let mut current = Some(dir);
            while let Some(part) = current {
                chain.push(part.to_path_buf());
                if normalized_path_key(part) == *root_key {
                    best_chain = Some(chain);
                    break;
                }
                current = part.parent();
            }
            if best_chain.is_some() {
                break;
            }
        }
        let chain = best_chain?;
        let mut stack: Option<Arc<IgnoreStack>> = None;
        for (idx, ancestor) in chain.into_iter().rev().enumerate() {
            if idx == 0 && !include_system {
                // The built-in defaults form the lowest-priority layer at the chain root.
                stack = default_ignore_stack(&ancestor);
            }
            // Any chain element that is itself a search root also contributes its
            // `.runeignore` (overlapping roots); `.gitignore` is read everywhere.
            let is_root = root_keys.contains(&normalized_path_key(&ancestor));
            stack = Self::from_dir(&ancestor, stack, is_root);
        }
        stack
    }

    fn is_ignored(&self, path: &Path, is_dir: bool) -> bool {
        let norm_path = normalize_ignore_path(path);
        let basename = norm_path.rsplit('/').next().unwrap_or(norm_path.as_str());
        let mut ignored = false;
        self.eval_chain(&norm_path, basename, is_dir, &mut ignored);
        ignored
    }

    /// Evaluate the chain outermost-first so the last matching rule wins, recursing through
    /// parents instead of collecting a layer list so the hot path stays allocation-light.
    fn eval_chain(&self, norm_path: &str, basename: &str, is_dir: bool, ignored: &mut bool) {
        if let Some(parent) = self.parent.as_deref() {
            parent.eval_chain(norm_path, basename, is_dir, ignored);
        }
        let rel = if self.base_dir == "/" {
            norm_path.strip_prefix('/').unwrap_or(norm_path)
        } else {
            let Some(rest) = norm_path
                .strip_prefix(self.base_dir.as_str())
                .and_then(|rest| rest.strip_prefix('/'))
            else {
                return;
            };
            rest
        };
        apply_rules(&self.rules, rel, basename, is_dir, ignored);
    }
}

/// Apply one rule list to a path already relativized to the rule base. `rel` feeds anchored
/// rules and `basename` feeds the rest; the last matching rule wins through `ignored`.
fn apply_rules(rules: &[IgnoreRule], rel: &str, basename: &str, is_dir: bool, ignored: &mut bool) {
    for rule in rules {
        if rule.dir_only && !is_dir {
            continue;
        }
        let matched = if rule.anchored {
            glob_match(&rule.pattern, rel)
        } else {
            glob_match(&rule.pattern, basename)
        };
        if matched {
            *ignored = !rule.negated;
        }
    }
}

/// Uncapped cancellable scan that reports directory/file counts at most every few hundred
/// entries so the UI can display live indexing progress.
pub fn scan_file_roots_with_progress(
    roots: &[PathBuf],
    options: &FileScanOptions,
    cancel: Option<&AtomicBool>,
    progress: &mut dyn FnMut(FileScanProgress),
) -> FileScan {
    let mut scan = FileScan::default();
    let push_issue = |scan: &mut FileScan, issue: String| {
        if scan.issues.len() < MAX_ISSUES {
            scan.issues.push(issue);
        }
    };

    let exclude_keys = sorted_root_keys(&options.excludes);
    let root_keys = sorted_root_keys(roots);
    let mut dirs_scanned = 0usize;
    let mut last_reported_dirs = 0usize;
    let mut last_reported_files = 0usize;
    let mut seen_dirs = HashSet::new();
    let mut queue: VecDeque<(PathBuf, Option<Arc<IgnoreStack>>)> = VecDeque::new();
    let mut privileged_routes = PrivilegedRouteSet::default();
    for root in roots {
        if path_is_excluded(root, &exclude_keys) {
            continue;
        }
        let metadata = match fs::symlink_metadata(root) {
            Ok(metadata) => metadata,
            Err(err) => {
                if dir_read_is_privileged(&err) {
                    privileged_routes.push(root);
                } else {
                    push_issue(
                        &mut scan,
                        format!("File search: could not read {}: {err}", root.display()),
                    );
                }
                continue;
            }
        };
        if !metadata.is_dir() {
            push_issue(
                &mut scan,
                format!("File search: {} is not a folder", root.display()),
            );
            continue;
        }
        // The built-in defaults seed each root's ignore chain unless system folders are
        // included; ignore files chain on top of them (`.runeignore` only at the root).
        let seed = if options.include_system {
            None
        } else {
            default_ignore_stack(root)
        };
        queue.push_back((root.clone(), seed));
    }
    // Breadth-first traversal prioritizes shallow files across all roots; overlapping roots
    // (for example Desktop plus its parent drive) are scanned once via `seen_dirs`.
    'queue: while let Some((dir, parent_ignore)) = queue.pop_front() {
        if cancel.is_some_and(|flag| flag.load(Ordering::Acquire)) {
            break;
        }
        let dir_key = normalized_path_key(&dir);
        if !seen_dirs.insert(dir_key.clone()) {
            continue;
        }
        dirs_scanned += 1;
        let read = match fs::read_dir(&dir) {
            Ok(read) => read,
            Err(err) => {
                if dir_read_is_privileged(&err) {
                    privileged_routes.push(&dir);
                } else {
                    push_issue(
                        &mut scan,
                        format!("File search: could not read {}: {err}", dir.display()),
                    );
                }
                continue;
            }
        };
        let entries: Vec<_> = read.filter_map(Result::ok).collect();
        if !options.include_system && dir_has_cachedir_tag(&entries) {
            continue;
        }
        let ignore = if !options.include_system {
            IgnoreStack::from_entries(&dir, &entries, parent_ignore, root_keys.contains(&dir_key))
        } else {
            None
        };
        let mut child_dirs: Vec<PathBuf> = Vec::new();
        for entry in entries {
            if cancel.is_some_and(|flag| flag.load(Ordering::Acquire)) {
                break 'queue;
            }
            let file_name = entry.file_name();
            let name = file_name.to_string_lossy();
            if name.starts_with('.') {
                continue;
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            #[cfg(windows)]
            let modified = {
                let Ok(metadata) = entry.metadata() else {
                    continue;
                };
                if is_reparse_or_symlink(&path, &metadata, file_type)
                    || is_hidden_or_system(&metadata)
                {
                    continue;
                }
                metadata_modified_secs(&metadata)
            };
            #[cfg(not(windows))]
            let modified = {
                if file_type.is_symlink() {
                    continue;
                }
                entry
                    .metadata()
                    .ok()
                    .map_or(0, |meta| metadata_modified_secs(&meta))
            };
            if file_type.is_dir() {
                if !path_is_excluded(&path, &exclude_keys)
                    && !skipped_dir_path(&path, &name, options.include_system)
                    && !ignore
                        .as_deref()
                        .is_some_and(|stack| stack.is_ignored(&path, true))
                {
                    child_dirs.push(path);
                }
                continue;
            }
            if !file_type.is_file() {
                continue;
            }
            if path_is_excluded(&path, &exclude_keys)
                || ignore
                    .as_deref()
                    .is_some_and(|stack| stack.is_ignored(&path, false))
            {
                continue;
            }
            scan.files
                .push(FileEntry::from_path_with_meta(path, None, modified));
        }
        for child in child_dirs {
            queue.push_back((child, ignore.clone()));
        }
        if dirs_scanned.saturating_sub(last_reported_dirs) >= 128
            || scan.files.len().saturating_sub(last_reported_files) >= 2048
        {
            last_reported_dirs = dirs_scanned;
            last_reported_files = scan.files.len();
            progress(FileScanProgress {
                dirs_scanned,
                files_found: scan.files.len(),
            });
        }
    }
    progress(FileScanProgress {
        dirs_scanned,
        files_found: scan.files.len(),
    });

    sort_and_dedup(&mut scan.files);
    scan.privileged_routes = privileged_routes.into_routes();
    scan
}

fn chain_from_root<'a>(path: &'a Path, root_key: &str) -> Option<Vec<&'a Path>> {
    let mut chain = Vec::new();
    let mut current = Some(path);
    while let Some(part) = current {
        if normalized_path_key(part) == root_key {
            return Some(chain);
        }
        chain.push(part);
        current = part.parent();
    }
    None
}

/// Returns the directory flag when `path` is eligible relative to at least one root.
fn classify_existing(
    path: &Path,
    root_keys: &[String],
    options: &FileScanOptions,
    exclude_keys: &[String],
) -> Option<bool> {
    if path_is_excluded(path, exclude_keys) {
        return None;
    }
    let metadata = fs::symlink_metadata(path).ok()?;
    for root_key in root_keys {
        let Some(chain) = chain_from_root(path, root_key) else {
            continue;
        };
        if chain.is_empty() {
            if metadata.is_dir() {
                return Some(true);
            }
            continue;
        }
        let mut eligible = true;
        for (idx, part) in chain.iter().enumerate() {
            let Ok(meta) = fs::symlink_metadata(part) else {
                eligible = false;
                break;
            };
            if is_reparse_or_symlink(part, &meta, meta.file_type()) || is_hidden_or_system(&meta) {
                eligible = false;
                break;
            }
            let name = part
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if idx == 0 {
                if meta.is_dir() {
                    if skipped_dir_path(part, &name, options.include_system) {
                        eligible = false;
                        break;
                    }
                } else if meta.is_file() {
                    if name.starts_with('.') {
                        eligible = false;
                        break;
                    }
                } else {
                    eligible = false;
                    break;
                }
            } else if !meta.is_dir() || skipped_dir_path(part, &name, options.include_system) {
                eligible = false;
                break;
            }
        }
        if !eligible {
            continue;
        }
        if !options.include_system {
            let mut dir_check = if metadata.is_dir() {
                Some(path)
            } else {
                path.parent()
            };
            while let Some(dir) = dir_check {
                if dir.join("CACHEDIR.TAG").exists() {
                    eligible = false;
                    break;
                }
                if normalized_path_key(dir) == *root_key {
                    break;
                }
                dir_check = dir.parent();
            }
            if eligible {
                let check_dir = if metadata.is_dir() {
                    path
                } else {
                    path.parent().unwrap_or(path)
                };
                if let Some(ignore) = IgnoreStack::for_ancestor_chain(
                    check_dir,
                    std::slice::from_ref(root_key),
                    options.include_system,
                ) {
                    if ignore.is_ignored(path, metadata.is_dir()) {
                        eligible = false;
                    } else {
                        // Directory-only and descendant rules in an ancestor ignore file hide
                        // files below an ignored directory, so check each ancestor directory too.
                        let mut ancestor = Some(check_dir);
                        while let Some(dir) = ancestor {
                            if ignore.is_ignored(dir, true) {
                                eligible = false;
                                break;
                            }
                            if normalized_path_key(dir) == *root_key {
                                break;
                            }
                            ancestor = dir.parent();
                        }
                    }
                }
            }
        }
        if !eligible {
            continue;
        }
        if metadata.is_dir() {
            return Some(true);
        }
        if metadata.is_file() {
            return Some(false);
        }
    }
    None
}

trait FileKeySink {
    fn insert_key(&mut self, key: String) -> bool;
}

impl FileKeySink for BTreeSet<Box<str>> {
    fn insert_key(&mut self, key: String) -> bool {
        self.insert(key.into_boxed_str())
    }
}

struct NewKeyOverlay<'a> {
    base: &'a BTreeSet<Box<str>>,
    remove_prefixes: &'a [String],
    added: HashSet<String>,
    keys: Vec<String>,
}

impl FileKeySink for NewKeyOverlay<'_> {
    fn insert_key(&mut self, key: String) -> bool {
        let remains_indexed = self.base.contains(key.as_str())
            && (self.remove_prefixes.is_empty()
                || !removal_prefixes_match(&key, self.remove_prefixes));
        if remains_indexed {
            return false;
        }
        if self.added.insert(key.clone()) {
            self.keys.push(key);
            true
        } else {
            false
        }
    }
}

struct CollectedAdditions {
    entries: Vec<FileEntry>,
    keys: Vec<String>,
}

fn scan_subtree_into(
    files: &mut Vec<FileEntry>,
    keys: &mut impl FileKeySink,
    start: &Path,
    root_keys: &[String],
    options: &FileScanOptions,
    exclude_keys: &[String],
    cancel: Option<&AtomicBool>,
) -> bool {
    let mut added = false;
    let initial_ignore = if !options.include_system {
        start
            .parent()
            .and_then(|parent| {
                IgnoreStack::for_ancestor_chain(parent, root_keys, options.include_system)
            })
            // When `start` is itself a search root its parent lies outside every root, so the
            // ancestor walk finds no chain; seed the built-in defaults directly so rescans
            // triggered at the root (ignore-file edits, dir-create events) keep them.
            .or_else(|| default_ignore_stack(start))
    } else {
        None
    };
    let mut stack: Vec<(PathBuf, Option<Arc<IgnoreStack>>)> =
        vec![(start.to_path_buf(), initial_ignore)];
    let mut seen_dirs = HashSet::new();
    while let Some((dir, parent_ignore)) = stack.pop() {
        if cancel.is_some_and(|flag| flag.load(Ordering::Acquire)) {
            break;
        }
        if path_is_excluded(&dir, exclude_keys) {
            continue;
        }
        let dir_key = normalized_path_key(&dir);
        if !seen_dirs.insert(dir_key.clone()) {
            continue;
        }
        let Ok(read) = fs::read_dir(&dir) else {
            continue;
        };
        let entries: Vec<_> = read.filter_map(Result::ok).collect();
        if !options.include_system && dir_has_cachedir_tag(&entries) {
            continue;
        }
        let ignore = if !options.include_system {
            IgnoreStack::from_entries(&dir, &entries, parent_ignore, root_keys.contains(&dir_key))
        } else {
            None
        };
        let mut child_dirs: Vec<PathBuf> = Vec::new();
        for entry in entries {
            if cancel.is_some_and(|flag| flag.load(Ordering::Acquire)) {
                return added;
            }
            let file_name = entry.file_name();
            let name = file_name.to_string_lossy();
            if name.starts_with('.') {
                continue;
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            #[cfg(windows)]
            let modified = {
                let Ok(metadata) = entry.metadata() else {
                    continue;
                };
                if is_reparse_or_symlink(&path, &metadata, file_type)
                    || is_hidden_or_system(&metadata)
                {
                    continue;
                }
                metadata_modified_secs(&metadata)
            };
            #[cfg(not(windows))]
            let modified = {
                if file_type.is_symlink() {
                    continue;
                }
                entry
                    .metadata()
                    .ok()
                    .map_or(0, |meta| metadata_modified_secs(&meta))
            };
            if file_type.is_dir() {
                if !path_is_excluded(&path, exclude_keys)
                    && !skipped_dir_path(&path, &name, options.include_system)
                    && !ignore
                        .as_deref()
                        .is_some_and(|stack| stack.is_ignored(&path, true))
                {
                    child_dirs.push(path);
                }
                continue;
            }
            if !file_type.is_file() {
                continue;
            }
            if path_is_excluded(&path, exclude_keys)
                || ignore
                    .as_deref()
                    .is_some_and(|stack| stack.is_ignored(&path, false))
            {
                continue;
            }
            let key = normalized_path_key(&path);
            if keys.insert_key(key) {
                files.push(FileEntry::from_path_with_meta(path, None, modified));
                added = true;
            }
        }
        for child in child_dirs.into_iter().rev() {
            stack.push((child, ignore.clone()));
        }
    }
    added
}

/// Build the normalized path-key set for an in-memory file index.
pub fn file_index_keys(files: &[FileEntry]) -> BTreeSet<Box<str>> {
    files
        .iter()
        .map(|file| normalized_path_key(&file.path).into_boxed_str())
        .collect()
}

fn key_set_has_prefix_or_child(keys: &BTreeSet<Box<str>>, prefix: &str) -> bool {
    if keys.contains(prefix) {
        return true;
    }
    let mut start = prefix.to_owned();
    if !start.ends_with('\\') {
        start.push('\\');
    }
    keys.range::<str, _>((
        std::ops::Bound::Included(start.as_str()),
        std::ops::Bound::Unbounded,
    ))
    .next()
    .is_some_and(|candidate| key_is_same_or_child(candidate, prefix))
}

#[derive(Default)]
pub struct PathChangePlan {
    root_keys: Vec<String>,
    remove_prefixes: Vec<String>,
    add_files: Vec<PathBuf>,
    scan_dirs: Vec<PathBuf>,
}

impl PathChangePlan {
    fn removal_affects(&self, keys: &BTreeSet<Box<str>>) -> bool {
        self.remove_prefixes
            .iter()
            .any(|prefix| key_set_has_prefix_or_child(keys, prefix))
    }

    fn collect_additions(
        &self,
        keys: &BTreeSet<Box<str>>,
        options: &FileScanOptions,
    ) -> CollectedAdditions {
        let exclude_keys = sorted_root_keys(&options.excludes);
        let mut entries = Vec::new();
        let mut overlay = NewKeyOverlay {
            base: keys,
            remove_prefixes: &self.remove_prefixes,
            added: HashSet::new(),
            keys: Vec::new(),
        };
        for path in &self.add_files {
            if path_is_excluded(path, &exclude_keys) {
                continue;
            }
            let key = normalized_path_key(path);
            if overlay.insert_key(key) {
                let modified = fs::symlink_metadata(path)
                    .ok()
                    .map_or(0, |meta| metadata_modified_secs(&meta));
                entries.push(FileEntry::from_path_with_meta(path.clone(), None, modified));
            }
        }
        for dir in &self.scan_dirs {
            scan_subtree_into(
                &mut entries,
                &mut overlay,
                dir,
                &self.root_keys,
                options,
                &exclude_keys,
                None,
            );
        }
        CollectedAdditions {
            entries,
            keys: overlay.keys,
        }
    }

    fn apply_prepared(
        &self,
        files: &mut Vec<FileEntry>,
        keys: &mut BTreeSet<Box<str>>,
        additions: CollectedAdditions,
        removal: bool,
    ) -> bool {
        let mut modified = false;
        if removal && !self.remove_prefixes.is_empty() {
            let mut key_buf = String::new();
            files.retain(|file| {
                normalized_path_key_into(&file.path, &mut key_buf);
                let remove = removal_prefixes_match(&key_buf, &self.remove_prefixes);
                if remove {
                    keys.remove(key_buf.as_str());
                    modified = true;
                    false
                } else {
                    true
                }
            });
        }
        if !additions.entries.is_empty() {
            for key in additions.keys {
                keys.insert(key.into_boxed_str());
            }
            let mut new_entries = additions.entries;
            sort_and_dedup(&mut new_entries);
            *files = merge_file_lists(std::mem::take(files), &new_entries);
            modified = true;
        }
        modified
    }

    fn apply(
        self,
        files: &mut Vec<FileEntry>,
        keys: &mut BTreeSet<Box<str>>,
        options: &FileScanOptions,
    ) -> bool {
        if self.remove_prefixes.is_empty() && self.add_files.is_empty() && self.scan_dirs.is_empty()
        {
            return false;
        }
        let removal = self.removal_affects(keys);
        let additions = self.collect_additions(keys, options);
        if !removal && additions.entries.is_empty() {
            return false;
        }
        self.apply_prepared(files, keys, additions, removal)
    }
}

/// Classify watcher paths without mutating or cloning the index.
pub fn plan_path_changes(
    roots: &[PathBuf],
    options: &FileScanOptions,
    changed: &[PathBuf],
) -> PathChangePlan {
    if changed.is_empty() || roots.is_empty() {
        return PathChangePlan::default();
    }
    let root_keys = sorted_root_keys(roots);
    let exclude_keys = sorted_root_keys(&options.excludes);
    let mut remove_prefixes: Vec<String> = Vec::new();
    let mut add_files: Vec<PathBuf> = Vec::new();
    let mut scan_dirs: Vec<PathBuf> = Vec::new();
    let mut seen = HashSet::new();
    for path in changed {
        let key = normalized_path_key(path);
        if !seen.insert(key.clone()) {
            continue;
        }
        if !root_keys
            .iter()
            .any(|root| key_is_same_or_child(&key, root))
        {
            continue;
        }
        if removal_prefixes_match(&key, &exclude_keys) {
            remove_prefixes.push(key);
            continue;
        }
        if !options.include_system && path.file_name().is_some_and(is_ignore_file_name) {
            // `.gitignore` applies per directory, but `.runeignore` only at search roots, so
            // events for a nested `.runeignore` cannot change the index and are skipped.
            let is_root_runeignore = path
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case(RUNEIGNORE_FILE))
                && path
                    .parent()
                    .is_some_and(|parent| root_keys.contains(&normalized_path_key(parent)));
            let is_gitignore = path
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case(GITIGNORE_FILE));
            if !is_gitignore && !is_root_runeignore {
                continue;
            }
            // A created or edited ignore file changes which descendants belong in the index;
            // rescan its parent directory so newly ignored files are dropped and unignored
            // files are picked up.
            if let Some(parent) = path.parent()
                && let Some(true) = classify_existing(parent, &root_keys, options, &exclude_keys)
            {
                remove_prefixes.push(normalized_path_key(parent));
                if !scan_dirs.iter().any(|dir| same_root(dir, parent)) {
                    scan_dirs.push(parent.to_path_buf());
                }
            } else {
                remove_prefixes.push(key);
            }
            continue;
        }
        match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.is_dir() => {
                remove_prefixes.push(key);
                if let Some(true) = classify_existing(path, &root_keys, options, &exclude_keys) {
                    scan_dirs.push(path.clone());
                }
            }
            Ok(metadata) if metadata.is_file() => {
                if let Some(false) = classify_existing(path, &root_keys, options, &exclude_keys) {
                    // Replace any existing entry so the refreshed mtime and rank are applied.
                    remove_prefixes.push(key);
                    add_files.push(path.clone());
                } else {
                    remove_prefixes.push(key);
                }
            }
            _ => remove_prefixes.push(key),
        }
    }
    remove_prefixes.sort();
    remove_prefixes.dedup();
    PathChangePlan {
        root_keys,
        remove_prefixes,
        add_files,
        scan_dirs,
    }
}

/// Apply create/remove/rename paths from the filesystem watcher to an in-memory index without
/// rescanning unrelated folders. Returns true when the index changed.
pub fn apply_path_changes(
    files: &mut Vec<FileEntry>,
    roots: &[PathBuf],
    options: &FileScanOptions,
    changed: &[PathBuf],
) -> bool {
    let mut keys = file_index_keys(files);
    let plan = plan_path_changes(roots, options, changed);
    plan.apply(files, &mut keys, options)
}

/// Shared-`Arc` variant that clones the index only when the prepared additions or removals
/// are guaranteed to mutate it.
pub fn apply_path_changes_to_arc(
    files: &mut Arc<Vec<FileEntry>>,
    keys: &mut BTreeSet<Box<str>>,
    roots: &[PathBuf],
    options: &FileScanOptions,
    changed: &[PathBuf],
) -> bool {
    let plan = plan_path_changes(roots, options, changed);
    let removal = plan.removal_affects(keys);
    let additions = plan.collect_additions(keys, options);
    if !removal && additions.entries.is_empty() {
        return false;
    }
    plan.apply_prepared(Arc::make_mut(files), keys, additions, removal)
}

/// Prebuilt built-in-default ignore stacks per root, for pure-path default checks where
/// disk-backed ignore files cannot be consulted (options pruning, legacy cache loads).
struct DefaultStacks {
    roots: Vec<(String, Arc<IgnoreStack>)>,
}

impl DefaultStacks {
    fn new(roots: &[PathBuf], include_system: bool) -> Self {
        let roots = if include_system {
            Vec::new()
        } else {
            roots
                .iter()
                .filter_map(|root| {
                    let stack = default_ignore_stack(root)?;
                    Some((normalized_path_key(root), stack))
                })
                .collect()
        };
        Self { roots }
    }

    fn is_empty(&self) -> bool {
        self.roots.is_empty()
    }

    /// Whether the built-in defaults exclude `path` under any root, emulating the scan's
    /// directory pruning by testing each ancestor directory up to the root.
    fn excludes(&self, path: &Path, is_dir: bool) -> bool {
        let key = normalized_path_key(path);
        self.roots.iter().any(|(root_key, stack)| {
            if !key_is_same_or_child(&key, root_key) {
                return false;
            }
            if stack.is_ignored(path, is_dir) {
                return true;
            }
            let mut ancestor = path.parent();
            while let Some(dir) = ancestor {
                if normalized_path_key(dir) == *root_key {
                    break;
                }
                if stack.is_ignored(dir, true) {
                    return true;
                }
                ancestor = dir.parent();
            }
            false
        })
    }
}

/// Build a pure-path predicate used to drop stale in-memory entries right after scan options
/// change. It applies excludes, skipped system directories, and the built-in defaults; the
/// full rescan that follows any options change remains authoritative for filesystem-dependent
/// rules such as CACHEDIR.TAG and per-directory ignore files. Setup is hoisted out of the
/// per-path calls so retaining a large index stays allocation-conscious.
pub fn file_options_predicate(
    roots: &[PathBuf],
    options: &FileScanOptions,
) -> impl Fn(&Path) -> bool + use<> {
    let exclude_keys = sorted_root_keys(&options.excludes);
    let root_keys = sorted_root_keys(roots);
    let defaults = DefaultStacks::new(roots, options.include_system);
    let include_system = options.include_system;
    move |path| {
        if path_is_excluded(path, &exclude_keys) {
            return false;
        }
        if !defaults.is_empty() && defaults.excludes(path, false) {
            return false;
        }
        let mut ancestor = path.parent();
        while let Some(dir) = ancestor {
            let key = normalized_path_key(dir);
            if root_keys.contains(&key) {
                break;
            }
            if !root_keys
                .iter()
                .any(|root| key_is_same_or_child(&key, root))
            {
                break;
            }
            let Some(name) = dir.file_name().map(|name| name.to_string_lossy()) else {
                break;
            };
            if skipped_dir_path(dir, &name, include_system) {
                return false;
            }
            ancestor = dir.parent();
        }
        true
    }
}

pub fn remove_files_under_roots(files: &mut Vec<FileEntry>, roots: &[PathBuf]) -> bool {
    if roots.is_empty() {
        return false;
    }
    let root_keys = sorted_root_keys(roots);
    let before = files.len();
    files.retain(|file| {
        let key = normalized_path_key(&file.path);
        !root_keys
            .iter()
            .any(|root| key_is_same_or_child(&key, root))
    });
    files.len() != before
}

/// Drop indexed files that are no longer under any current root.
pub fn retain_files_under_roots(files: &mut Vec<FileEntry>, roots: &[PathBuf]) -> bool {
    if roots.is_empty() {
        let had_files = !files.is_empty();
        files.clear();
        return had_files;
    }
    let root_keys = sorted_root_keys(roots);
    let before = files.len();
    files.retain(|file| {
        let key = normalized_path_key(&file.path);
        root_keys
            .iter()
            .any(|root| key_is_same_or_child(&key, root))
    });
    files.len() != before
}

fn starts_with_ascii_case_insensitive(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

#[cfg(test)]
fn file_extension_rank(name: &str) -> Option<u8> {
    let dot = name.rfind('.')?;
    if dot == 0 || dot + 1 >= name.len() {
        return None;
    }
    let ext = &name[dot + 1..];
    if ext.is_ascii() && ext.len() <= 16 {
        let mut buf = [0u8; 16];
        for (slot, byte) in buf.iter_mut().zip(ext.bytes()) {
            *slot = byte.to_ascii_lowercase();
        }
        let lower = std::str::from_utf8(&buf[..ext.len()]).ok()?;
        Some(extension_rank(lower))
    } else {
        Some(extension_rank(&ext.to_ascii_lowercase()))
    }
}

#[cfg(test)]
fn extension_rank(ext: &str) -> u8 {
    match ext {
        // Pictures first: screenshots, photos, design exports.
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "tif" | "tiff" | "ico"
        | "heic" | "avif" | "psd" => 0,
        // Documents and readable text.
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "markdown"
        | "csv" | "tsv" | "rtf" | "odt" | "ods" | "odp" | "epub" | "mobi" | "tex" => 1,
        // Source code, configuration, and structured data.
        "rs" | "py" | "pyw" | "js" | "mjs" | "cjs" | "ts" | "tsx" | "jsx" | "json" | "toml"
        | "yaml" | "yml" | "xml" | "html" | "htm" | "css" | "scss" | "sass" | "less" | "c"
        | "h" | "cc" | "cpp" | "cxx" | "hpp" | "cs" | "java" | "kt" | "kts" | "go" | "rb"
        | "php" | "swift" | "m" | "mm" | "lua" | "sh" | "bash" | "zsh" | "fish" | "ps1"
        | "psm1" | "bat" | "cmd" | "sql" | "r" | "dart" | "vue" | "svelte" | "ini" | "cfg"
        | "conf" | "env" | "gradle" | "cmake" => 2,
        // Media and archives.
        "mp3" | "wav" | "flac" | "m4a" | "ogg" | "opus" | "mp4" | "mkv" | "mov" | "avi"
        | "webm" | "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" => 3,
        // Game/cache/system blobs stay searchable but rank below documents and code.
        "bin" | "dat" | "pak" | "dll" | "exe" | "sys" | "msi" | "cab" | "dmp" | "pdb" | "obj"
        | "lib" | "a" | "o" | "class" | "pyc" | "pyo" | "so" | "db" | "sqlite" | "sqlite3"
        | "cache" | "idx" | "bak" | "tmp" | "old" | "lock" => 6,
        _ => 4,
    }
}

fn extensionless_rank(name: &str) -> Option<u8> {
    const DOCS: &[&str] = &[
        "readme",
        "license",
        "licence",
        "changelog",
        "notes",
        "todo",
        "authors",
        "copying",
    ];
    const BUILDS: &[&str] = &[
        "makefile",
        "dockerfile",
        "justfile",
        "procfile",
        "gemfile",
        "rakefile",
    ];
    if DOCS.iter().any(|word| name.eq_ignore_ascii_case(word)) {
        Some(1)
    } else if BUILDS.iter().any(|word| name.eq_ignore_ascii_case(word)) {
        Some(2)
    } else {
        None
    }
}

fn looks_generated_stem(name: &str) -> bool {
    let stem = match name.rfind('.') {
        Some(dot) if dot > 0 => &name[..dot],
        _ => name,
    };
    let trimmed = stem.trim_matches(|ch: char| matches!(ch, '#' | '-' | '_' | ' ' | '.'));
    let len = trimmed.chars().count();
    if len < 4 {
        return false;
    }
    let mut alnum = 0usize;
    let mut letters = 0usize;
    let mut digits = 0usize;
    let mut vowels = 0usize;
    let mut hexish = true;
    for ch in trimmed.chars() {
        if ch.is_ascii_alphanumeric() {
            alnum += 1;
            if ch.is_ascii_digit() {
                digits += 1;
            } else {
                letters += 1;
                if matches!(ch.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u') {
                    vowels += 1;
                }
            }
            if !ch.is_ascii_hexdigit() {
                hexish = false;
            }
        } else if !matches!(ch, '-' | '_' | ' ') {
            hexish = false;
        }
    }
    if alnum == 0 {
        return true;
    }
    if digits == 0 {
        return false;
    }
    if letters == 0 {
        return digits >= 4;
    }
    if len >= 8 && hexish && digits >= 4 {
        return true;
    }
    if len >= 12 && digits >= 3 && letters >= 3 && vowels <= 1 {
        return true;
    }
    digits * 10 >= alnum * 6 && len >= 6
}

static USER_CONTENT_PREFIXES: OnceLock<Vec<String>> = OnceLock::new();

/// Directory prefix formatted exactly like [`FileEntry::search`] so it can be matched with
/// `starts_with` on every platform.
fn rank_dir_prefix(path: &Path) -> String {
    let mut key = crate::model::normalized_lower_path_text(path);
    let separator = if cfg!(windows) { '\\' } else { '/' };
    if !key.ends_with('\\') && !key.ends_with('/') {
        key.push(separator);
    }
    key
}

fn user_content_prefixes() -> &'static [String] {
    USER_CONTENT_PREFIXES
        .get_or_init(|| {
            let mut prefixes = Vec::new();
            let push_prefix = |prefixes: &mut Vec<String>, path: &Path| {
                let key = rank_dir_prefix(path);
                if !prefixes.contains(&key) {
                    prefixes.push(key);
                }
            };
            if let Some(dirs) = directories::UserDirs::new() {
                for dir in [
                    dirs.desktop_dir(),
                    dirs.document_dir(),
                    dirs.download_dir(),
                    dirs.picture_dir(),
                    dirs.video_dir(),
                    dirs.audio_dir(),
                ]
                .into_iter()
                .flatten()
                {
                    push_prefix(&mut prefixes, dir);
                }
                let onedrive = dirs.home_dir().join("OneDrive");
                if onedrive.is_dir() {
                    push_prefix(&mut prefixes, &onedrive);
                }
            }
            prefixes
        })
        .as_slice()
}

fn dir_slice_lower(path_lower: &str) -> &str {
    match (path_lower.rfind('/'), path_lower.rfind('\\')) {
        (Some(slash), Some(backslash)) => &path_lower[..=slash.max(backslash)],
        (Some(index), None) | (None, Some(index)) => &path_lower[..=index],
        (None, None) => "",
    }
}

fn is_user_content_path(dir_lower: &str) -> bool {
    if dir_lower.is_empty() {
        return false;
    }
    if user_content_prefixes()
        .iter()
        .any(|prefix| dir_lower.starts_with(prefix.as_str()))
    {
        return true;
    }
    dir_lower
        .split(['\\', '/'])
        .filter(|seg| !seg.is_empty())
        .any(|seg| {
            matches!(
                seg,
                "desktop"
                    | "documents"
                    | "downloads"
                    | "pictures"
                    | "videos"
                    | "music"
                    | "onedrive"
            )
        })
}

fn is_noise_path(dir_lower: &str) -> bool {
    if dir_lower.is_empty() {
        return false;
    }
    #[cfg(not(windows))]
    if ["/usr/", "/lib/", "/lib64/", "/var/", "/etc/", "/opt/"]
        .iter()
        .any(|prefix| dir_lower.starts_with(prefix))
    {
        return true;
    }
    let mut prev: Option<&str> = None;
    for seg in dir_lower.split(['\\', '/']).filter(|seg| !seg.is_empty()) {
        if matches!(
            seg,
            "windows"
                | "program files"
                | "program files (x86)"
                | "programdata"
                | "appdata"
                | "perflogs"
                | "recovery"
                | "msocache"
                | "windowsapps"
                | "winsxs"
                | "steamlibrary"
                | "steamapps"
                | "curseforge"
                | "epic games"
                | "riot games"
                | "node_modules"
                | "__pycache__"
                | "site-packages"
                | "dist-packages"
                | "dart-sdk"
                | "rustup"
                | "nuget"
                | "gradle"
                | "gpucache"
                | "code cache"
                | "shadercache"
                | "cacheddata"
                | "cache"
                | "caches"
                | "temp"
                | "tmp"
                | "textures"
                | "shaders"
                | "locales"
                | "my games"
                | "saved games"
                | "electronic arts"
                | "rockstar games"
                | "paradox interactive"
                | "wargaming.net"
                | "ubisoft"
                | "blizzard"
        ) {
            return true;
        }
        if let Some(p) = prev
            && matches!(
                (p, seg),
                ("android", "sdk")
                    | ("cargo", "registry")
                    | ("obs-studio", "data")
                    | ("resources", "app")
                    | ("target", "debug")
                    | ("target", "release")
            )
        {
            return true;
        }
        prev = Some(seg);
    }
    false
}

fn path_extension_lower(name: &str) -> Option<String> {
    let dot = name.rfind('.')?;
    if dot == 0 || dot + 1 >= name.len() {
        return None;
    }
    Some(name[dot + 1..].to_ascii_lowercase())
}

fn is_camera_named(name: &str) -> bool {
    ["img_", "dsc_", "pxl_", "vid_", "screenshot"]
        .iter()
        .any(|prefix| starts_with_ascii_case_insensitive(name, prefix))
}

/// Path-aware relevance ranking for indexed files: lower is more useful (`0..=15`).
/// Documents, user images, and source code in user folders rank highest; OS, app, game,
/// SDK, cache, and asset directories are heavily demoted but remain searchable.
pub fn file_search_rank_for_path(path_lower: &str, name: &str) -> u8 {
    let dir_lower = dir_slice_lower(path_lower);
    let in_user_content = is_user_content_path(dir_lower);
    let is_noise = is_noise_path(dir_lower);
    let camera_named = is_camera_named(name);

    let base: u8 = match path_extension_lower(name).as_deref() {
        Some(
            "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "markdown"
            | "csv" | "tsv" | "rtf" | "odt" | "ods" | "odp" | "epub" | "mobi" | "tex",
        ) => 0,
        Some(
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "tif" | "tiff" | "heic"
            | "avif" | "psd",
        ) => {
            if (in_user_content && !is_noise) || camera_named {
                0
            } else {
                2
            }
        }
        Some("ico") => 3,
        Some(
            "rs" | "py" | "pyw" | "js" | "mjs" | "cjs" | "ts" | "tsx" | "jsx" | "json" | "toml"
            | "yaml" | "yml" | "xml" | "html" | "htm" | "css" | "scss" | "sass" | "less" | "c"
            | "h" | "cc" | "cpp" | "cxx" | "hpp" | "cs" | "java" | "kt" | "kts" | "go" | "rb"
            | "php" | "swift" | "m" | "mm" | "lua" | "sh" | "bash" | "zsh" | "fish" | "ps1"
            | "psm1" | "bat" | "cmd" | "sql" | "r" | "dart" | "vue" | "svelte" | "ini" | "cfg"
            | "conf" | "env" | "gradle" | "cmake",
        ) => 1,
        Some(
            "mp3" | "wav" | "flac" | "m4a" | "ogg" | "opus" | "mp4" | "mkv" | "mov" | "avi"
            | "webm" | "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz",
        ) => 2,
        Some(
            "bin" | "dat" | "pak" | "dll" | "exe" | "sys" | "msi" | "cab" | "dmp" | "pdb" | "obj"
            | "lib" | "a" | "o" | "class" | "pyc" | "pyo" | "so" | "db" | "sqlite" | "sqlite3"
            | "cache" | "idx" | "bak" | "tmp" | "old" | "lock",
        ) => 6,
        Some(_) => 3,
        None => match extensionless_rank(name) {
            Some(1) => 0,
            Some(2) => 1,
            _ => 4,
        },
    };

    let path_mod: u8 = if is_noise {
        6
    } else if in_user_content {
        0
    } else {
        1
    };

    let depth = dir_lower
        .bytes()
        .filter(|byte| matches!(byte, b'\\' | b'/'))
        .count();
    let depth_mod: u8 = if depth > 9 {
        2
    } else if depth > 6 {
        1
    } else {
        0
    };

    let gen_mod: u8 = if !camera_named && looks_generated_stem(name) {
        3
    } else {
        0
    };

    base.saturating_add(path_mod)
        .saturating_add(depth_mod)
        .saturating_add(gen_mod)
        .min(15)
}

/// Relevance ranking for indexed files: lower is more useful. Images, documents, and source
/// files rank above generated/game blobs, but every indexed file remains searchable.
#[cfg(test)]
pub fn file_search_rank(name: &str) -> u8 {
    let base = match file_extension_rank(name) {
        Some(ext) => ext,
        None => extensionless_rank(name).unwrap_or(5),
    };
    if !is_camera_named(name) && looks_generated_stem(name) {
        (base + 3).min(9)
    } else {
        base
    }
}

/// Multiplier applied to fuzzy match scores so useful files sort ahead of junk for broad queries.
#[cfg(test)]
pub fn file_search_weight(name: &str) -> f32 {
    file_search_weight_for_rank(file_search_rank(name))
}

/// Weight for a precomputed [`file_search_rank_for_path`], avoiding a second rank calculation.
pub fn file_search_weight_for_rank(rank: u8) -> f32 {
    match rank {
        0 => 3.4,
        1 => 3.0,
        2 => 2.6,
        3 => 2.2,
        4 => 1.8,
        5 => 1.4,
        6 => 0.9,
        7 => 0.45,
        8 => 0.38,
        9 => 0.30,
        10 => 0.24,
        11 => 0.18,
        _ => 0.12,
    }
}

/// True when `query` starts with the file-search prefix (`f `), including the pending form
/// with no follow-up query yet.
pub fn has_file_prefix(query: &str) -> bool {
    query.trim_start().to_ascii_lowercase().starts_with("f ")
}

/// True when `query` starts a file search with both the `f ` prefix and a non-empty follow-up
/// query (`f report`). Bare `f` and the empty prefix (`f `) return `false` so typing the prefix
/// does not enumerate every indexed file until a query is typed.
pub fn has_explicit_file_prefix(query: &str) -> bool {
    let trimmed = query.trim_start();
    trimmed.to_ascii_lowercase().starts_with("f ") && !trimmed[2..].trim().is_empty()
}

/// Whether `query` uses the file-search prefix (`f `).
pub fn file_prefix_len(query: &str) -> Option<usize> {
    let trimmed = query.trim_start();
    let lower = trimmed.to_ascii_lowercase();
    if lower == "f" {
        return Some(trimmed.len());
    }
    if lower.starts_with("f ") {
        return Some(2);
    }
    None
}

/// The portion of a file query after its prefix, with leading whitespace trimmed.
pub fn file_query_needle(query: &str) -> Option<&str> {
    let prefix = file_prefix_len(query)?;
    Some(query.trim_start()[prefix..].trim())
}

#[cfg(test)]
mod tests;
