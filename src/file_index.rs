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

/// Built-in folders indexed by default (Desktop, Documents, Downloads), when they exist.
pub fn default_root_entries() -> &'static [DefaultRoot] {
    DEFAULT_ROOTS
        .get_or_init(|| {
            let Some(dirs) = directories::UserDirs::new() else {
                return Vec::new();
            };
            let candidates = [
                ("Desktop", dirs.desktop_dir().map(|p| p.to_path_buf())),
                ("Documents", dirs.document_dir().map(|p| p.to_path_buf())),
                ("Downloads", dirs.download_dir().map(|p| p.to_path_buf())),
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
            roots
        })
        .as_slice()
}

/// Whether a fixed drive root is enabled in Settings -> Files.
pub fn drive_enabled(settings: &Settings, root: &Path) -> bool {
    !settings
        .file_search_disabled_drives
        .iter()
        .any(|disabled| !disabled.trim().is_empty() && same_root(Path::new(disabled.trim()), root))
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
        return base;
    }
    if base.is_empty() {
        let mut extra = extra.to_vec();
        if !is_file_list_sorted(&extra) {
            sort_and_dedup(&mut extra);
        }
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

fn normalized_path_key_into(path: &Path, out: &mut String) {
    out.clear();
    for ch in path.to_string_lossy().chars() {
        let ch = if ch == '/' {
            '\\'
        } else if cfg!(windows) {
            ch.to_ascii_lowercase()
        } else {
            ch
        };
        out.push(ch);
    }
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

fn skipped_dir_path(path: &Path, name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let common = name.starts_with('.')
        || lower == "$recycle.bin"
        || lower == "system volume information"
        || lower == "windowsapps"
        || lower == "winsxs";
    #[cfg(not(windows))]
    {
        let root_mount = path.parent().is_some_and(|parent| parent == Path::new("/"));
        common
            || (root_mount
                && matches!(
                    lower.as_str(),
                    "proc" | "sys" | "dev" | "run" | "snap" | "tmp" | "lost+found"
                ))
    }
    #[cfg(windows)]
    {
        let _ = path;
        common
    }
}

fn sort_and_dedup(files: &mut Vec<FileEntry>) {
    files.sort_unstable_by(cmp_file_order);
    files.dedup_by(|a, b| normalized_path_key(&a.path) == normalized_path_key(&b.path));
}

const CACHE_MAGIC: &[u8; 8] = b"RNCIDX3\0";
const LEGACY_CACHE_VERSION: u32 = 2;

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

fn encode_binary_cache(roots: &[PathBuf], files: &[FileEntry]) -> Result<Vec<u8>, String> {
    let root_strings: Vec<String> = roots
        .iter()
        .map(|root| root.to_string_lossy().into_owned())
        .collect();
    let root_keys = sorted_root_keys(roots);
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
    push_varint(&mut out, root_strings.len() as u32);
    for root in &root_strings {
        let len = u32::try_from(root.len())
            .map_err(|_| "File search root is too long to cache".to_owned())?;
        push_varint(&mut out, len);
        out.extend_from_slice(root.as_bytes());
    }
    push_varint(&mut out, file_count);
    let mut previous: Vec<u8> = Vec::new();
    for file in selected {
        let raw = file.path.to_string_lossy();
        let bytes = raw.as_bytes();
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
        previous.clear();
        previous.extend_from_slice(bytes);
    }
    Ok(out)
}

fn decode_binary_cache(bytes: &[u8], roots: &[PathBuf]) -> Option<Vec<FileEntry>> {
    if !bytes.starts_with(CACHE_MAGIC) {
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
        cached_roots.push(String::from_utf8(raw.to_vec()).ok()?);
    }
    if sorted_root_keys(&cached_roots.iter().map(PathBuf::from).collect::<Vec<_>>())
        != sorted_root_keys(roots)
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
        let mut raw = Vec::with_capacity(prefix + suffix_len);
        raw.extend_from_slice(&previous[..prefix]);
        raw.extend_from_slice(suffix);
        let text = String::from_utf8(raw).ok()?;
        previous.clear();
        previous.extend_from_slice(text.as_bytes());
        files.push(FileEntry::from_path_with_rank(PathBuf::from(text), rank));
    }
    if pos != bytes.len() {
        return None;
    }
    Some(files)
}

fn decode_legacy_json_cache(bytes: &[u8], roots: &[PathBuf]) -> Option<Vec<FileEntry>> {
    let cache: LegacyFileIndexCache = serde_json::from_slice(bytes).ok()?;
    if cache.version != LEGACY_CACHE_VERSION {
        return None;
    }
    let cached_roots: Vec<PathBuf> = cache.roots.iter().map(PathBuf::from).collect();
    if sorted_root_keys(&cached_roots) != sorted_root_keys(roots) {
        return None;
    }
    let root_keys = sorted_root_keys(roots);
    let mut files: Vec<FileEntry> = cache
        .files
        .into_iter()
        .map(PathBuf::from)
        .filter(|path| {
            let key = normalized_path_key(path);
            root_keys
                .iter()
                .any(|root| key_is_same_or_child(&key, root))
        })
        .map(FileEntry::from_path)
        .collect();
    sort_and_dedup(&mut files);
    Some(files)
}

/// Load a cached index plus whether it came from the legacy JSON format.
pub fn load_cache_with_legacy(path: &Path, roots: &[PathBuf]) -> Option<(Vec<FileEntry>, bool)> {
    if roots.is_empty() {
        return None;
    }
    let bytes = crate::secure_store::read_bytes(path).ok()??;
    if bytes.starts_with(CACHE_MAGIC) {
        decode_binary_cache(&bytes, roots).map(|files| (files, false))
    } else {
        decode_legacy_json_cache(&bytes, roots).map(|files| (files, true))
    }
}

/// Load a cached index when the version and effective root set match.
pub fn load_cache(path: &Path, roots: &[PathBuf]) -> Option<Vec<FileEntry>> {
    load_cache_with_legacy(path, roots).map(|(files, _)| files)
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
pub fn encode_cache(roots: &[PathBuf], files: &[FileEntry]) -> Result<Vec<u8>, String> {
    let bytes = encode_binary_cache(roots, files)?;
    crate::secure_store::encrypt_bytes(&bytes)
}

/// Persist the index with its root set so stale roots are ignored on the next startup.
pub fn save_cache(path: &Path, roots: &[PathBuf], files: &[FileEntry]) -> Result<(), String> {
    let encrypted = encode_cache(roots, files)?;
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
    scan_file_roots_with_progress(roots, None, &mut |_| {})
}

/// Uncapped cancellable scan that reports directory/file counts at most every few hundred
/// entries so the UI can display live indexing progress.
pub fn scan_file_roots_with_progress(
    roots: &[PathBuf],
    cancel: Option<&AtomicBool>,
    progress: &mut dyn FnMut(FileScanProgress),
) -> FileScan {
    let mut scan = FileScan::default();
    let push_issue = |scan: &mut FileScan, issue: String| {
        if scan.issues.len() < MAX_ISSUES {
            scan.issues.push(issue);
        }
    };

    let mut dirs_scanned = 0usize;
    let mut last_reported_dirs = 0usize;
    let mut last_reported_files = 0usize;
    let mut seen_dirs = HashSet::new();
    let mut queue: VecDeque<PathBuf> = VecDeque::new();
    let mut privileged_routes = PrivilegedRouteSet::default();
    for root in roots {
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
        queue.push_back(root.clone());
    }
    // Breadth-first traversal prioritizes shallow files across all roots; overlapping roots
    // (for example Desktop plus its parent drive) are scanned once via `seen_dirs`.
    'queue: while let Some(dir) = queue.pop_front() {
        if cancel.is_some_and(|flag| flag.load(Ordering::Acquire)) {
            break;
        }
        if !seen_dirs.insert(normalized_path_key(&dir)) {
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
            {
                let Ok(metadata) = entry.metadata() else {
                    continue;
                };
                if is_reparse_or_symlink(&path, &metadata, file_type)
                    || is_hidden_or_system(&metadata)
                {
                    continue;
                }
            }
            #[cfg(not(windows))]
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                if !skipped_dir_path(&path, &name) {
                    child_dirs.push(path);
                }
                continue;
            }
            if !file_type.is_file() {
                continue;
            }
            scan.files.push(FileEntry::from_path(path));
        }
        for child in child_dirs {
            queue.push_back(child);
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
fn classify_existing(path: &Path, root_keys: &[String]) -> Option<bool> {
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
                    if skipped_dir_path(part, &name) {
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
            } else if !meta.is_dir() || skipped_dir_path(part, &name) {
                eligible = false;
                break;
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
    cancel: Option<&AtomicBool>,
) -> bool {
    let mut added = false;
    let mut stack: Vec<PathBuf> = vec![start.to_path_buf()];
    let mut seen_dirs = HashSet::new();
    while let Some(dir) = stack.pop() {
        if cancel.is_some_and(|flag| flag.load(Ordering::Acquire)) {
            break;
        }
        if !seen_dirs.insert(normalized_path_key(&dir)) {
            continue;
        }
        let Ok(read) = fs::read_dir(&dir) else {
            continue;
        };
        let entries: Vec<_> = read.filter_map(Result::ok).collect();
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
            {
                let Ok(metadata) = entry.metadata() else {
                    continue;
                };
                if is_reparse_or_symlink(&path, &metadata, file_type)
                    || is_hidden_or_system(&metadata)
                {
                    continue;
                }
            }
            #[cfg(not(windows))]
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                if !skipped_dir_path(&path, &name) {
                    child_dirs.push(path);
                }
                continue;
            }
            if !file_type.is_file() {
                continue;
            }
            let key = normalized_path_key(&path);
            if keys.insert_key(key) {
                files.push(FileEntry::from_path(path));
                added = true;
            }
        }
        for child in child_dirs.into_iter().rev() {
            stack.push(child);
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

    fn collect_additions(&self, keys: &BTreeSet<Box<str>>) -> CollectedAdditions {
        let mut entries = Vec::new();
        let mut overlay = NewKeyOverlay {
            base: keys,
            remove_prefixes: &self.remove_prefixes,
            added: HashSet::new(),
            keys: Vec::new(),
        };
        for path in &self.add_files {
            let key = normalized_path_key(path);
            if overlay.insert_key(key) {
                entries.push(FileEntry::from_path(path.clone()));
            }
        }
        for dir in &self.scan_dirs {
            scan_subtree_into(&mut entries, &mut overlay, dir, None);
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

    fn apply(self, files: &mut Vec<FileEntry>, keys: &mut BTreeSet<Box<str>>) -> bool {
        if self.remove_prefixes.is_empty() && self.add_files.is_empty() && self.scan_dirs.is_empty()
        {
            return false;
        }
        let removal = self.removal_affects(keys);
        let additions = self.collect_additions(keys);
        if !removal && additions.entries.is_empty() {
            return false;
        }
        self.apply_prepared(files, keys, additions, removal)
    }
}

/// Classify watcher paths without mutating or cloning the index.
pub fn plan_path_changes(roots: &[PathBuf], changed: &[PathBuf]) -> PathChangePlan {
    if changed.is_empty() || roots.is_empty() {
        return PathChangePlan::default();
    }
    let root_keys = sorted_root_keys(roots);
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
        match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.is_dir() => {
                remove_prefixes.push(key);
                if let Some(true) = classify_existing(path, &root_keys) {
                    scan_dirs.push(path.clone());
                }
            }
            Ok(metadata) if metadata.is_file() => {
                if let Some(false) = classify_existing(path, &root_keys) {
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
    changed: &[PathBuf],
) -> bool {
    let mut keys = file_index_keys(files);
    let plan = plan_path_changes(roots, changed);
    plan.apply(files, &mut keys)
}

/// Shared-`Arc` variant that clones the index only when the prepared additions or removals
/// are guaranteed to mutate it.
pub fn apply_path_changes_to_arc(
    files: &mut Arc<Vec<FileEntry>>,
    keys: &mut BTreeSet<Box<str>>,
    roots: &[PathBuf],
    changed: &[PathBuf],
) -> bool {
    let plan = plan_path_changes(roots, changed);
    let removal = plan.removal_affects(keys);
    let additions = plan.collect_additions(keys);
    if !removal && additions.entries.is_empty() {
        return false;
    }
    plan.apply_prepared(Arc::make_mut(files), keys, additions, removal)
}

/// Drop indexed files that live under any of `roots`.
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

/// Relevance ranking for indexed files: lower is more useful. Images, documents, and source
/// files rank above generated/game blobs, but every indexed file remains searchable.
pub fn file_search_rank(name: &str) -> u8 {
    let base = match file_extension_rank(name) {
        Some(ext) => ext,
        None => extensionless_rank(name).unwrap_or(5),
    };
    let camera_named = ["img_", "dsc_", "pxl_", "vid_", "screenshot"]
        .iter()
        .any(|prefix| starts_with_ascii_case_insensitive(name, prefix));
    if !camera_named && looks_generated_stem(name) {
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

/// Weight for a precomputed [`file_search_rank`], avoiding a second rank calculation.
pub fn file_search_weight_for_rank(rank: u8) -> f32 {
    match rank {
        0 => 3.2,
        1 => 2.6,
        2 => 2.2,
        3 => 1.8,
        4 => 1.4,
        5 => 1.0,
        6 => 0.7,
        7 => 0.55,
        8 => 0.45,
        _ => 0.35,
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
mod tests {
    use super::*;
    use std::path::Path;

    fn touch(path: &Path) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, "x").unwrap();
    }

    #[test]
    fn scans_nested_files_and_skips_hidden_and_system_folders() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        touch(&root.join("notes.txt"));
        touch(&root.join("src/main.rs"));
        touch(&root.join(".hidden/secret.txt"));
        touch(&root.join(".dotfile"));
        touch(&root.join(".git/config"));
        touch(&root.join("$RECYCLE.BIN/junk.bin"));
        touch(&root.join("deep/a/b/c/d/e/f/g/h/i/too-deep.txt"));
        let scan = scan_file_roots(std::slice::from_ref(&root));
        let names: Vec<&str> = scan.files.iter().map(|f| f.name.as_str()).collect();
        assert!(names.contains(&"notes.txt"));
        assert!(names.contains(&"main.rs"));
        assert!(
            !names
                .iter()
                .any(|n| *n == "secret.txt" || *n == "config" || *n == "junk.bin")
        );
        assert!(
            names.contains(&"too-deep.txt"),
            "every depth is indexed: {names:?}"
        );
        // Sorted by normalized path (the cache can front-code neighbouring paths).
        let keys: Vec<&str> = scan.files.iter().map(|f| f.search.as_str()).collect();
        let mut sorted = keys.clone();
        sorted.sort();
        assert_eq!(keys, sorted);
        assert!(scan.issues.is_empty(), "{:?}", scan.issues);
    }

    #[test]
    fn missing_or_file_roots_are_reported_without_panicking() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("plain.txt");
        fs::write(&file, "x").unwrap();
        let scan = scan_file_roots(&[dir.path().join("missing"), file]);
        assert!(scan.files.is_empty());
        assert_eq!(scan.issues.len(), 2);
        assert!(scan.issues[0].contains("File search"));
    }

    #[test]
    fn file_relevance_ranking_prioritizes_images_docs_and_code_over_blobs() {
        assert_eq!(file_search_rank("photo.png"), 0);
        assert_eq!(file_search_rank("report-notes.txt"), 1);
        assert_eq!(file_search_rank("main.rs"), 2);
        assert_eq!(file_search_rank("song.mp3"), 3);
        assert_eq!(file_search_rank("README"), 1);
        assert_eq!(file_search_rank("mystery.xyz"), 4);
        assert!(file_search_rank("0000000000A5A0E.bin") > file_search_rank("mystery.xyz"));
        assert!(file_search_rank("0000000000A5A0E.bin") > file_search_rank("main.rs"));
        assert!(file_search_rank("#e089c5.txt") > file_search_rank("report-notes.txt"));
        assert!(
            file_search_weight("photo.png") > file_search_weight("0000000000A5A0E.bin"),
            "useful files get a stronger broad-query multiplier"
        );
    }

    #[test]
    fn file_prefix_detection_and_needle() {
        assert_eq!(file_prefix_len("f "), Some(2));
        assert_eq!(file_prefix_len("f report"), Some(2));
        assert_eq!(file_prefix_len("F REPORT"), Some(2));
        assert_eq!(file_prefix_len("file report"), None);
        assert_eq!(file_prefix_len("file"), None);
        assert_eq!(file_prefix_len("find"), None);
        assert_eq!(file_prefix_len("report"), None);
        assert_eq!(file_query_needle("f  report").unwrap(), "report");
        assert_eq!(file_query_needle("f src/main").unwrap(), "src/main");
        assert_eq!(file_query_needle("f ").unwrap(), "");
        assert_eq!(file_query_needle("file src/main"), None);
        assert!(!has_explicit_file_prefix("f"));
        assert!(!has_explicit_file_prefix("f "));
        assert!(!has_explicit_file_prefix("file "));
        assert!(has_explicit_file_prefix("f report"));
        assert!(!has_explicit_file_prefix("file report"));
        assert!(has_file_prefix("f "));
        assert!(!has_file_prefix("file "));
        assert!(!has_file_prefix("f"));
        assert!(!has_file_prefix("file"));
    }

    #[test]
    fn configured_roots_cover_enabled_drives_and_specific_folders() {
        let custom = PathBuf::from("C:/definitely/custom-root");
        let defaults = configured_roots(&Settings::default());
        assert!(Settings::default().file_search_disabled_drives.is_empty());
        assert!(!Settings::default().file_search_specific_folders);
        for default in default_root_entries() {
            assert!(
                defaults.iter().any(|root| same_root(root, &default.path)),
                "missing default root {}",
                default.path.display()
            );
        }
        for system in crate::platform::system_index_roots() {
            if !system.is_dir() {
                continue;
            }
            assert!(
                defaults.iter().any(|root| same_root(root, &system)),
                "missing system root {}",
                system.display()
            );
        }
        assert!(
            !defaults.iter().any(|root| same_root(root, &custom)),
            "specific folders are off by default"
        );
        if !default_root_entries().is_empty() {
            assert!(
                same_root(&defaults[0], &default_root_entries()[0].path),
                "standard user folders are seeded first for scan priority"
            );
        }

        let all_drives: Vec<String> = crate::platform::system_index_roots()
            .into_iter()
            .map(|root| root.to_string_lossy().into_owned())
            .collect();
        let specific = Settings {
            file_search_disabled_drives: all_drives.clone(),
            file_search_specific_folders: true,
            file_search_roots: vec![
                " C:/definitely/custom-root ".into(),
                "C:/definitely/custom-root/".into(),
                String::new(),
            ],
            ..Settings::default()
        };
        let roots = configured_roots(&specific);
        for default in default_root_entries() {
            assert!(
                roots.iter().any(|root| same_root(root, &default.path)),
                "missing default root {}",
                default.path.display()
            );
        }
        assert_eq!(
            roots.iter().filter(|root| same_root(root, &custom)).count(),
            1,
            "duplicate and trailing-slash custom roots are folded: {roots:?}"
        );
        for system in crate::platform::system_index_roots() {
            assert!(
                !roots.iter().any(|root| same_root(root, &system)),
                "disabled drives stay off when only specific folders are enabled"
            );
        }

        let none = Settings {
            file_search_disabled_drives: all_drives.clone(),
            file_search_specific_folders: false,
            ..Settings::default()
        };
        assert!(configured_roots(&none).is_empty());

        if let Some(first) = crate::platform::system_index_roots().first() {
            let one_enabled = Settings {
                file_search_disabled_drives: all_drives
                    .iter()
                    .filter(|root| !same_root(Path::new(root), first))
                    .cloned()
                    .collect(),
                ..Settings::default()
            };
            assert!(drive_enabled(&one_enabled, first));
            let roots = configured_roots(&one_enabled);
            assert!(roots.iter().any(|root| same_root(root, first)));
            for system in crate::platform::system_index_roots().iter().skip(1) {
                assert!(!roots.iter().any(|root| same_root(root, system)));
            }
            assert!(!drive_enabled(&specific, first));
        }

        let disabled = Settings {
            file_search: false,
            file_search_specific_folders: false,
            file_search_roots: vec![custom.to_string_lossy().into_owned()],
            ..Settings::default()
        };
        assert!(configured_roots(&disabled).is_empty());
    }

    #[test]
    fn disabled_owning_drive_drops_default_folders_but_other_drives_remain() {
        let Some(default) = default_root_entries().first() else {
            return;
        };
        let Some(owner_drive) = crate::platform::system_index_roots()
            .into_iter()
            .find(|drive| path_within_roots(&default.path, std::slice::from_ref(drive)))
        else {
            return;
        };
        let other = tempfile::tempdir().unwrap();
        let settings = Settings {
            file_search_disabled_drives: vec![owner_drive.to_string_lossy().into_owned()],
            ..Settings::default()
        };
        let roots = configured_roots_with_drives(
            &settings,
            &[owner_drive.clone(), other.path().to_path_buf()],
        );
        assert!(
            !roots.iter().any(|root| same_root(root, &default.path)),
            "default folder on a disabled drive must not be seeded"
        );
        assert!(roots.iter().any(|root| same_root(root, other.path())));
    }

    #[cfg(unix)]
    #[test]
    fn unix_single_letter_root_examples_normalize_consistently() {
        assert_eq!(
            normalized_path_key(Path::new("/a/")),
            normalized_path_key(Path::new("/a"))
        );
        assert_eq!(
            normalized_path_key(Path::new("/")),
            normalized_path_key(Path::new("/"))
        );
    }

    #[test]
    fn removal_prefix_matches_unix_root_descendants() {
        let prefixes = vec!["\\".to_owned()];
        assert!(removal_prefixes_match(
            "\\home\\alice\\notes.txt",
            &prefixes
        ));
        assert!(removal_prefixes_match("\\", &prefixes));
        assert!(!removal_prefixes_match("x", &prefixes));
    }

    #[test]
    fn virtual_mount_names_only_skip_at_filesystem_root() {
        assert!(skipped_dir_path(
            Path::new("C:/root/WindowsApps"),
            "WindowsApps"
        ));
        #[cfg(not(windows))]
        {
            assert!(skipped_dir_path(Path::new("/proc"), "proc"));
            assert!(skipped_dir_path(Path::new("/dev"), "dev"));
            assert!(!skipped_dir_path(Path::new("/home/alice/dev"), "dev"));
            assert!(!skipped_dir_path(
                Path::new("/home/alice/Projects/run"),
                "run"
            ));

            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("root");
            touch(&root.join("dev/project/main.rs"));
            touch(&root.join("Projects/run/app.py"));
            let scan = scan_file_roots(std::slice::from_ref(&root));
            let names: Vec<&str> = scan.files.iter().map(|file| file.name.as_str()).collect();
            assert!(names.contains(&"main.rs"), "{names:?}");
            assert!(names.contains(&"app.py"), "{names:?}");
        }
    }

    #[test]
    fn privileged_route_filtering_and_file_merging_are_deduplicated() {
        let mut routes = Vec::new();
        push_privileged_route(&mut routes, Path::new("C:/root/a"));
        push_privileged_route(&mut routes, Path::new("C:/root/a/sub"));
        assert_eq!(routes, vec![PathBuf::from("C:/root/a")]);
        push_privileged_route(&mut routes, Path::new("C:/root"));
        assert_eq!(routes, vec![PathBuf::from("C:/root")]);

        assert!(dir_read_is_privileged(&std::io::Error::from(
            std::io::ErrorKind::PermissionDenied
        )));
        assert!(!dir_read_is_privileged(&std::io::Error::from(
            std::io::ErrorKind::NotFound
        )));

        let a = FileEntry::from_path(PathBuf::from("C:/root/a.txt"));
        let b = FileEntry::from_path(PathBuf::from("C:/root/b.txt"));
        let merged = merge_file_lists(vec![a.clone(), b.clone()], &[a.clone(), b.clone()]);
        assert_eq!(merged, vec![a.clone(), b.clone()]);
        let c = FileEntry::from_path(PathBuf::from("C:/root/c.txt"));
        let merged = merge_file_lists(vec![c.clone(), a.clone()], std::slice::from_ref(&b));
        assert_eq!(
            merged,
            vec![a.clone(), b.clone(), c.clone()],
            "unsorted inputs still sort and deduplicate"
        );
        let merged = merge_file_lists(vec![a.clone(), b.clone()], std::slice::from_ref(&c));
        assert_eq!(merged, vec![a.clone(), b.clone(), c]);
        assert_eq!(
            privileged_cache_path(Path::new("C:/data/file-index.json")),
            PathBuf::from("C:/data/file-index-privileged.json")
        );
    }

    #[test]
    fn privileged_scan_result_rebases_on_latest_normal_cache() {
        let roots = vec![PathBuf::from("C:/root")];
        let route = PathBuf::from("C:/root/protected");
        let old_privileged = FileEntry::from_path(route.join("old.txt"));
        let new_privileged = FileEntry::from_path(route.join("new.txt"));
        let normal = FileEntry::from_path(PathBuf::from("C:/root/normal.txt"));
        let watcher_added = FileEntry::from_path(PathBuf::from("C:/root/watcher.txt"));
        let (_, merged_privileged, added) = merge_privileged_scan(
            &[],
            std::slice::from_ref(&old_privileged),
            std::slice::from_ref(&route),
            &roots,
            vec![new_privileged.clone()],
        );
        assert_eq!(added, 1);
        assert_eq!(merged_privileged, vec![new_privileged.clone()]);
        let (_, rescanned, readded) = merge_privileged_scan(
            &[],
            std::slice::from_ref(&old_privileged),
            std::slice::from_ref(&route),
            &roots,
            vec![old_privileged.clone()],
        );
        assert_eq!(readded, 0, "re-scanning the same paths adds nothing new");
        assert_eq!(rescanned, vec![old_privileged.clone()]);
        let merged = merge_file_lists(
            vec![watcher_added.clone(), normal.clone()],
            &merged_privileged,
        );
        assert!(
            merged.contains(&watcher_added),
            "watcher additions made during the elevated scan are preserved"
        );
        assert!(merged.contains(&normal));
        assert!(merged.contains(&new_privileged));
        assert!(!merged.contains(&old_privileged));
    }

    #[test]
    fn cache_roundtrips_and_rejects_mismatched_roots_versions_and_corruption() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file-index.json");
        let roots = vec![dir.path().to_path_buf()];
        let file = dir.path().join("notes.txt");
        touch(&file);
        let files = vec![FileEntry::from_path(file.clone())];
        save_cache(&path, &roots, &files).unwrap();

        let loaded = load_cache(&path, &roots).expect("matching cache");
        assert_eq!(loaded, files);
        assert!(load_cache(&path, &[dir.path().join("other")]).is_none());
        let encrypted = fs::read(&path).unwrap();
        assert!(crate::secure_store::is_encrypted(&encrypted));

        let plain = crate::secure_store::read_bytes(&path).unwrap().unwrap();
        assert!(
            plain.starts_with(CACHE_MAGIC),
            "cache uses compact binary format"
        );
        let mut future = plain.clone();
        future[CACHE_MAGIC.len() - 1] = b'9';
        crate::secure_store::write_encrypted(&path, &future).unwrap();
        assert!(load_cache(&path, &roots).is_none(), "future version");

        crate::secure_store::write_encrypted(&path, b"not a cache").unwrap();
        assert!(load_cache(&path, &roots).is_none(), "corrupt cache");

        // Legacy JSON caches still load once and are upgraded on the next write.
        let legacy_path = dir.path().join("legacy-index.json");
        let legacy = LegacyFileIndexCache {
            version: LEGACY_CACHE_VERSION,
            roots: roots
                .iter()
                .map(|root| root.to_string_lossy().into_owned())
                .collect(),
            files: vec![file.to_string_lossy().into_owned()],
        };
        let legacy_bytes = serde_json::to_vec(&legacy).unwrap();
        crate::secure_store::write_encrypted(&legacy_path, &legacy_bytes).unwrap();
        let (migrated, was_legacy) =
            load_cache_with_legacy(&legacy_path, &roots).expect("legacy cache loads");
        assert!(was_legacy);
        assert_eq!(migrated, files);
        let future_legacy = serde_json::json!({"version": 9, "roots": [], "files": []});
        crate::secure_store::write_encrypted(
            &legacy_path,
            &serde_json::to_vec(&future_legacy).unwrap(),
        )
        .unwrap();
        assert!(load_cache(&legacy_path, &roots).is_none());
    }

    #[test]
    fn removal_prefix_lookup_handles_drive_roots_and_boundaries() {
        let mut prefixes = vec![
            r"c:\".to_owned(),
            r"c:\a".to_owned(),
            r"c:\a\b".to_owned(),
            r"d:\x".to_owned(),
        ];
        prefixes.sort();
        prefixes.dedup();
        assert!(removal_prefixes_match(r"c:\other.txt", &prefixes));
        assert!(removal_prefixes_match(r"c:\a\b\c.txt", &prefixes));
        assert!(removal_prefixes_match(r"c:\a", &prefixes));
        assert!(!removal_prefixes_match(r"e:\file.txt", &prefixes));
        assert!(!removal_prefixes_match(r"x:\file.txt", &prefixes));
        // Boundaries: `c:\ab` must not match prefix `c:\a`.
        let only_a = vec![r"c:\a".to_owned()];
        assert!(!removal_prefixes_match(r"c:\ab", &only_a));
        let only_d = vec![r"d:\x".to_owned()];
        assert!(!removal_prefixes_match(r"d:\xy\z.txt", &only_d));
    }

    #[test]
    fn apply_path_changes_handles_create_delete_and_rename_incrementally() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        touch(&root.join("keep.txt"));
        touch(&root.join("old.txt"));
        let roots = std::slice::from_ref(&root);
        let mut files = scan_file_roots(roots).files;
        assert_eq!(files.len(), 2);

        // Create a new file.
        let created = root.join("new.txt");
        touch(&created);
        assert!(apply_path_changes(
            &mut files,
            roots,
            std::slice::from_ref(&created)
        ));
        assert!(files.iter().any(|f| f.name == "new.txt"));

        // Rename old.txt -> renamed.txt (From path gone, To path exists).
        let old = root.join("old.txt");
        let renamed = root.join("renamed.txt");
        fs::rename(&old, &renamed).unwrap();
        assert!(apply_path_changes(
            &mut files,
            roots,
            &[old, renamed.clone()]
        ));
        assert!(!files.iter().any(|f| f.name == "old.txt"));
        assert!(files.iter().any(|f| f.name == "renamed.txt"));

        // Delete the renamed file.
        fs::remove_file(&renamed).unwrap();
        assert!(apply_path_changes(&mut files, roots, &[renamed]));
        assert!(!files.iter().any(|f| f.name == "renamed.txt"));
        assert!(files.iter().any(|f| f.name == "keep.txt"));
    }

    #[test]
    fn apply_path_changes_scans_new_folders_and_removes_deleted_folders() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        touch(&root.join("keep.txt"));
        let roots = std::slice::from_ref(&root);
        let mut files = scan_file_roots(roots).files;

        let folder = root.join("project");
        let nested = folder.join("src");
        touch(&nested.join("main.rs"));
        touch(&folder.join(".hidden.txt"));
        // Creating a directory event scans only that subtree.
        assert!(apply_path_changes(
            &mut files,
            roots,
            std::slice::from_ref(&folder)
        ));
        assert!(files.iter().any(|f| f.name == "main.rs"));
        assert!(!files.iter().any(|f| f.name == ".hidden.txt"));

        fs::remove_dir_all(&folder).unwrap();
        assert!(apply_path_changes(&mut files, roots, &[folder]));
        assert!(!files.iter().any(|f| f.name == "main.rs"));
        assert!(files.iter().any(|f| f.name == "keep.txt"));
    }

    #[test]
    fn apply_path_changes_ignores_skipped_deep_and_outside_paths() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        touch(&root.join("keep.txt"));
        let roots = std::slice::from_ref(&root);
        let mut files = scan_file_roots(roots).files;

        // Hidden directories and skipped system folder names stay excluded.
        let dot_dir = root.join(".secret");
        touch(&dot_dir.join("hidden.txt"));
        assert!(!apply_path_changes(&mut files, roots, &[dot_dir]));
        assert!(!files.iter().any(|f| f.name == "hidden.txt"));

        let system_dir = root.join("WindowsApps");
        touch(&system_dir.join("app.exe"));
        assert!(!apply_path_changes(&mut files, roots, &[system_dir]));
        assert!(!files.iter().any(|f| f.name == "app.exe"));

        // Older entries under a now-excluded folder are dropped.
        assert!(files.iter().any(|f| f.name == "keep.txt"));

        // Outside the roots is ignored.
        let outside = dir.path().join("outside.txt");
        touch(&outside);
        assert!(!apply_path_changes(&mut files, roots, &[outside]));

        // Deeply nested folders are still indexed; there is no depth limit.
        let deep_dir = root.join("a/b/c/d/e/f/g/h/i");
        touch(&deep_dir.join("too-deep.txt"));
        assert!(apply_path_changes(&mut files, roots, &[deep_dir]));
        assert!(files.iter().any(|f| f.name == "too-deep.txt"));

        // Dropping a root removes entries that lived under it.
        assert!(retain_files_under_roots(
            &mut files,
            &[dir.path().join("other")]
        ));
        assert!(files.is_empty());
    }
}
