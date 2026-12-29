use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::ignore::*;
use super::paths::*;
use super::roots::*;
use super::scan::*;
use crate::model::FileEntry;

/// Build the normalized path-key set for an in-memory file index.
pub fn file_index_keys(files: &[FileEntry]) -> BTreeSet<Box<str>> {
    files
        .iter()
        .map(|file| normalized_path_key(&file.path).into_boxed_str())
        .collect()
}

pub(super) fn key_set_has_prefix_or_child(keys: &BTreeSet<Box<str>>, prefix: &str) -> bool {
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
pub(super) struct DefaultStacks {
    roots: Vec<(String, Arc<IgnoreStack>)>,
}

impl DefaultStacks {
    pub(super) fn new(roots: &[PathBuf], include_system: bool) -> Self {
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

    pub(super) fn is_empty(&self) -> bool {
        self.roots.is_empty()
    }

    /// Whether the built-in defaults exclude `path` under any root, emulating the scan's
    /// directory pruning by testing each ancestor directory up to the root.
    pub(super) fn excludes(&self, path: &Path, is_dir: bool) -> bool {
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
