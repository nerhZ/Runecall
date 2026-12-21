//! Background file index for the `f ` / `file ` search prefix.
//!
//! Desktop, Documents, and Downloads (plus any configured extra roots) are indexed by default.
//! Scanning is depth- and count-capped, skips hidden entries, symlinks, reparse points, and
//! well-known system folders, and never blocks keystrokes (it runs on a worker thread). The index
//! is cached to disk for instant startup and updated incrementally from the filesystem watcher.

use std::collections::{HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::model::{FileEntry, Settings};

pub const MAX_FILES: usize = 20_000;
pub const MAX_DEPTH: usize = 8;
const MAX_DIRS: usize = 40_000;
const MAX_ISSUES: usize = 6;
const CACHE_VERSION: u32 = 1;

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

/// Effective roots for background file search: defaults plus custom folders when enabled.
pub fn configured_roots(settings: &Settings) -> Vec<PathBuf> {
    if !settings.file_search {
        return Vec::new();
    }
    let mut roots = Vec::new();
    for root in default_root_entries() {
        push_unique_root(&mut roots, root.path.clone());
    }
    for raw in &settings.file_search_roots {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        push_unique_root(&mut roots, PathBuf::from(trimmed));
    }
    roots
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

#[derive(Clone, Debug, Default)]
pub struct FileScan {
    pub files: Vec<FileEntry>,
    pub issues: Vec<String>,
    pub capped: bool,
}

#[derive(Serialize, Deserialize)]
struct FileIndexCache {
    version: u32,
    roots: Vec<String>,
    files: Vec<String>,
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

fn normalized_path_key(path: &Path) -> String {
    let mut raw = path.to_string_lossy().replace('/', "\\");
    while raw.len() > 3 && raw.ends_with('\\') {
        raw.pop();
    }
    if cfg!(windows) {
        raw.to_ascii_lowercase()
    } else {
        raw
    }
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
            break;
        }
        if contains(&file_key[..=pos]) || contains(&file_key[..pos]) {
            return true;
        }
        boundary = pos;
    }
    false
}

fn skipped_dir_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    name.starts_with('.')
        || lower == "$recycle.bin"
        || lower == "system volume information"
        || lower == "windowsapps"
        || lower == "winsxs"
}

fn sort_and_dedup(files: &mut Vec<FileEntry>) {
    files.sort_by_cached_key(|file| {
        (
            file.name.to_ascii_lowercase(),
            normalized_path_key(&file.path),
        )
    });
    files.dedup_by(|a, b| normalized_path_key(&a.path) == normalized_path_key(&b.path));
}

/// Load a cached index when the version and effective root set match.
pub fn load_cache(path: &Path, roots: &[PathBuf]) -> Option<Vec<FileEntry>> {
    if roots.is_empty() {
        return None;
    }
    let bytes = crate::secure_store::read_bytes(path).ok()??;
    let cache: FileIndexCache = serde_json::from_slice(&bytes).ok()?;
    if cache.version != CACHE_VERSION {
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
        .take(MAX_FILES)
        .map(FileEntry::from_path)
        .collect();
    sort_and_dedup(&mut files);
    Some(files)
}

/// Persist the index with its root set so stale roots are ignored on the next startup.
pub fn save_cache(path: &Path, roots: &[PathBuf], files: &[FileEntry]) -> Result<(), String> {
    let cache = FileIndexCache {
        version: CACHE_VERSION,
        roots: roots
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect(),
        files: files
            .iter()
            .map(|f| f.path.to_string_lossy().into_owned())
            .collect(),
    };
    let bytes = serde_json::to_vec(&cache)
        .map_err(|err| format!("Could not serialise file index cache: {err}"))?;
    crate::secure_store::write_encrypted(path, &bytes)
}

/// Scan the given roots without following links/reparse points. Files are returned sorted by
/// name then path so empty-prefix results are deterministic.
#[cfg(test)]
fn scan_file_roots(roots: &[PathBuf]) -> FileScan {
    scan_file_roots_cancellable(roots, None)
}

/// Cancellable variant used by the background file-index worker.
pub fn scan_file_roots_cancellable(roots: &[PathBuf], cancel: Option<&AtomicBool>) -> FileScan {
    let mut scan = FileScan::default();
    let push_issue = |scan: &mut FileScan, issue: String| {
        if scan.issues.len() < MAX_ISSUES {
            scan.issues.push(issue);
        }
    };

    let mut visited_dirs = 0usize;
    let mut queue: VecDeque<(PathBuf, usize)> = VecDeque::new();
    for root in roots {
        let metadata = match fs::symlink_metadata(root) {
            Ok(metadata) => metadata,
            Err(err) => {
                push_issue(
                    &mut scan,
                    format!("File search: could not read {}: {err}", root.display()),
                );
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
        queue.push_back((root.clone(), 0));
    }
    // Breadth-first traversal keeps shallow files across all roots represented before the
    // 20k cap can be consumed by one deep saves/cache directory.
    'queue: while let Some((dir, depth)) = queue.pop_front() {
        if cancel.is_some_and(|flag| flag.load(Ordering::Acquire)) {
            scan.capped = true;
            break;
        }
        visited_dirs += 1;
        if visited_dirs > MAX_DIRS {
            // Bounds are informational in Settings diagnostics, not a banner-level error.
            scan.capped = true;
            break;
        }
        let read = match fs::read_dir(&dir) {
            Ok(read) => read,
            Err(err) => {
                push_issue(
                    &mut scan,
                    format!("File search: could not read {}: {err}", dir.display()),
                );
                continue;
            }
        };
        let mut entries: Vec<_> = read.filter_map(Result::ok).collect();
        entries
            .sort_by_cached_key(|entry| entry.file_name().to_string_lossy().to_ascii_lowercase());
        let mut child_dirs: Vec<PathBuf> = Vec::new();
        for entry in entries {
            if cancel.is_some_and(|flag| flag.load(Ordering::Acquire)) {
                scan.capped = true;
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
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if is_reparse_or_symlink(&path, &metadata, file_type) || is_hidden_or_system(&metadata)
            {
                continue;
            }
            if file_type.is_dir() {
                if depth < MAX_DEPTH && !skipped_dir_name(&name) {
                    child_dirs.push(path);
                }
                continue;
            }
            if !file_type.is_file() {
                continue;
            }
            if scan.files.len() >= MAX_FILES {
                scan.capped = true;
                break 'queue;
            }
            scan.files.push(FileEntry::from_path(path));
        }
        for child in child_dirs {
            queue.push_back((child, depth + 1));
        }
    }

    sort_and_dedup(&mut scan.files);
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

/// Returns `(is_dir, depth)` when `path` is eligible relative to at least one root.
fn classify_existing(path: &Path, root_keys: &[String]) -> Option<(bool, usize)> {
    let metadata = fs::symlink_metadata(path).ok()?;
    for root_key in root_keys {
        let Some(chain) = chain_from_root(path, root_key) else {
            continue;
        };
        if chain.is_empty() {
            if metadata.is_dir() {
                return Some((true, 0));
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
                    if skipped_dir_name(&name) {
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
            } else if !meta.is_dir() || skipped_dir_name(&name) {
                eligible = false;
                break;
            }
        }
        if !eligible {
            continue;
        }
        if metadata.is_dir() {
            let depth = chain.len();
            if depth <= MAX_DEPTH {
                return Some((true, depth));
            }
        } else if metadata.is_file() {
            let parent_depth = chain.len().saturating_sub(1);
            if parent_depth <= MAX_DEPTH {
                return Some((false, parent_depth));
            }
        }
    }
    None
}

fn scan_subtree_into(
    files: &mut Vec<FileEntry>,
    keys: &mut HashSet<String>,
    start: &Path,
    start_depth: usize,
    cancel: Option<&AtomicBool>,
) -> bool {
    if start_depth > MAX_DEPTH {
        return false;
    }
    let mut added = false;
    let mut visited_dirs = 0usize;
    let mut stack: Vec<(PathBuf, usize)> = vec![(start.to_path_buf(), start_depth)];
    while let Some((dir, depth)) = stack.pop() {
        if keys.len() >= MAX_FILES {
            break;
        }
        if cancel.is_some_and(|flag| flag.load(Ordering::Acquire)) {
            break;
        }
        visited_dirs += 1;
        if visited_dirs > MAX_DIRS {
            break;
        }
        let Ok(read) = fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<_> = read.filter_map(Result::ok).collect();
        entries
            .sort_by_cached_key(|entry| entry.file_name().to_string_lossy().to_ascii_lowercase());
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
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if is_reparse_or_symlink(&path, &metadata, file_type) || is_hidden_or_system(&metadata)
            {
                continue;
            }
            if file_type.is_dir() {
                if depth < MAX_DEPTH && !skipped_dir_name(&name) {
                    child_dirs.push(path);
                }
                continue;
            }
            if !file_type.is_file() {
                continue;
            }
            if keys.len() >= MAX_FILES {
                break;
            }
            let key = normalized_path_key(&path);
            if keys.insert(key) {
                files.push(FileEntry::from_path(path));
                added = true;
            }
        }
        if keys.len() >= MAX_FILES {
            break;
        }
        for child in child_dirs.into_iter().rev() {
            stack.push((child, depth + 1));
        }
    }
    added
}

/// Apply create/remove/rename paths from the filesystem watcher to an in-memory index without
/// rescanning unrelated folders. Returns true when the index changed.
pub fn apply_path_changes(
    files: &mut Vec<FileEntry>,
    roots: &[PathBuf],
    changed: &[PathBuf],
) -> bool {
    if changed.is_empty() || roots.is_empty() {
        return false;
    }
    let root_keys = sorted_root_keys(roots);
    let mut keys: HashSet<String> = files
        .iter()
        .map(|file| normalized_path_key(&file.path))
        .collect();
    let mut remove_prefixes: Vec<String> = Vec::new();
    let mut add_files: Vec<PathBuf> = Vec::new();
    let mut scan_dirs: Vec<(PathBuf, usize)> = Vec::new();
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
                if let Some((true, depth)) = classify_existing(path, &root_keys) {
                    scan_dirs.push((path.clone(), depth));
                }
            }
            Ok(metadata) if metadata.is_file() => {
                if let Some((false, _)) = classify_existing(path, &root_keys) {
                    add_files.push(path.clone());
                } else {
                    remove_prefixes.push(key);
                }
            }
            _ => remove_prefixes.push(key),
        }
    }
    let mut modified = false;
    if !remove_prefixes.is_empty() {
        remove_prefixes.sort();
        remove_prefixes.dedup();
        files.retain(|file| {
            let file_key = normalized_path_key(&file.path);
            let remove = removal_prefixes_match(&file_key, &remove_prefixes);
            if remove {
                keys.remove(&file_key);
                modified = true;
                false
            } else {
                true
            }
        });
    }
    for path in add_files {
        let key = normalized_path_key(&path);
        if !keys.contains(&key) && keys.len() < MAX_FILES {
            keys.insert(key);
            files.push(FileEntry::from_path(path));
            modified = true;
        }
    }
    for (dir, depth) in scan_dirs {
        modified |= scan_subtree_into(files, &mut keys, &dir, depth, None);
    }
    if modified {
        sort_and_dedup(files);
    }
    modified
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

/// True when `query` explicitly starts a file search with trailing whitespace (`f ` or `file `).
/// Unlike [`file_prefix_len`], bare `"f"` / `"file"` return `false` so typing "firefox" or "file"
/// never hijacks `Scope::All` search.
pub fn has_explicit_file_prefix(query: &str) -> bool {
    let trimmed = query.trim_start();
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("f ") || lower.starts_with("file ")
}

/// Whether `query` uses the file-search prefix (`f ` or `file `).
pub fn file_prefix_len(query: &str) -> Option<usize> {
    let trimmed = query.trim_start();
    let lower = trimmed.to_ascii_lowercase();
    if lower == "f" || lower == "file" {
        return Some(trimmed.len());
    }
    if lower.starts_with("file ") {
        return Some(5);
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
            !names.contains(&"too-deep.txt"),
            "depth > MAX_DEPTH is skipped: {names:?}"
        );
        // Sorted by name.
        let mut sorted = names.clone();
        sorted.sort_by_key(|n| n.to_ascii_lowercase());
        assert_eq!(names, sorted);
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
        assert_eq!(file_prefix_len("file report"), Some(5));
        assert_eq!(file_prefix_len("FILE report"), Some(5));
        assert_eq!(file_prefix_len("file"), Some(4));
        assert_eq!(file_prefix_len("find"), None);
        assert_eq!(file_prefix_len("report"), None);
        assert_eq!(file_query_needle("f  report").unwrap(), "report");
        assert_eq!(file_query_needle("file src/main").unwrap(), "src/main");
        assert_eq!(file_query_needle("f ").unwrap(), "");
    }

    #[test]
    fn configured_roots_include_defaults_and_custom_folders_when_enabled() {
        let custom = PathBuf::from("C:/definitely/custom-root");
        let settings = Settings {
            file_search_roots: vec![
                " C:/definitely/custom-root ".into(),
                "C:/definitely/custom-root/".into(),
                String::new(),
            ],
            ..Settings::default()
        };
        let roots = configured_roots(&settings);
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
        assert_eq!(
            configured_roots(&Settings::default()).len(),
            default_root_entries().len()
        );

        let disabled = Settings {
            file_search: false,
            file_search_roots: vec![custom.to_string_lossy().into_owned()],
            ..Settings::default()
        };
        assert!(configured_roots(&disabled).is_empty());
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
        let mut raw: serde_json::Value = serde_json::from_slice(&plain).unwrap();
        raw["version"] = serde_json::json!(CACHE_VERSION + 1);
        fs::write(&path, serde_json::to_vec(&raw).unwrap()).unwrap();
        assert!(load_cache(&path, &roots).is_none(), "future version");

        fs::write(&path, b"not json").unwrap();
        assert!(load_cache(&path, &roots).is_none(), "corrupt cache");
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

        // Too deep beyond MAX_DEPTH (root + 9 nested folders).
        let deep_dir = root.join("a/b/c/d/e/f/g/h/i");
        touch(&deep_dir.join("too-deep.txt"));
        assert!(!apply_path_changes(&mut files, roots, &[deep_dir]));
        assert!(!files.iter().any(|f| f.name == "too-deep.txt"));

        // Dropping a root removes entries that lived under it.
        assert!(retain_files_under_roots(
            &mut files,
            &[dir.path().join("other")]
        ));
        assert!(files.is_empty());
    }
}
