use std::collections::{BTreeSet, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::ignore::*;
use super::paths::*;
use super::roots::*;
use crate::model::FileEntry;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileScanProgress {
    pub dirs_scanned: usize,
    pub files_found: usize,
}

/// Scan the given roots without following links/reparse points. Files are returned sorted by
/// normalized path so cache front-coding and incremental merges stay linear.
#[cfg(test)]
pub(super) fn scan_file_roots(roots: &[PathBuf]) -> FileScan {
    scan_file_roots_with_progress(roots, &FileScanOptions::default(), None, &mut |_| {})
}

pub(super) fn metadata_modified_secs(metadata: &fs::Metadata) -> u64 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |dur| dur.as_secs())
}

pub(super) fn dir_has_cachedir_tag(entries: &[fs::DirEntry]) -> bool {
    entries
        .iter()
        .any(|entry| entry.file_name().eq_ignore_ascii_case("CACHEDIR.TAG"))
}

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

pub(super) fn chain_from_root<'a>(path: &'a Path, root_key: &str) -> Option<Vec<&'a Path>> {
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
pub(super) fn classify_existing(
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

pub(super) trait FileKeySink {
    fn insert_key(&mut self, key: String) -> bool;
}

impl FileKeySink for BTreeSet<Box<str>> {
    fn insert_key(&mut self, key: String) -> bool {
        self.insert(key.into_boxed_str())
    }
}

pub(super) struct NewKeyOverlay<'a> {
    pub(super) base: &'a BTreeSet<Box<str>>,
    pub(super) remove_prefixes: &'a [String],
    pub(super) added: HashSet<String>,
    pub(super) keys: Vec<String>,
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

pub(super) struct CollectedAdditions {
    pub(super) entries: Vec<FileEntry>,
    pub(super) keys: Vec<String>,
}

pub(super) fn scan_subtree_into(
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
