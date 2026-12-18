//! Opt-in background file index for the `f ` / `file ` search prefix.
//!
//! Scanning is depth- and count-capped, skips hidden entries, symlinks, reparse points, and
//! well-known system folders, and never blocks keystrokes (it runs on a worker thread).

use std::fs;
use std::path::PathBuf;

use crate::model::FileEntry;

pub const MAX_FILES: usize = 20_000;
pub const MAX_DEPTH: usize = 8;
const MAX_DIRS: usize = 40_000;
const MAX_ISSUES: usize = 6;

#[derive(Clone, Debug, Default)]
pub struct FileScan {
    pub files: Vec<FileEntry>,
    pub issues: Vec<String>,
    pub capped: bool,
}

fn is_reparse_or_symlink(metadata: &fs::Metadata, file_type: fs::FileType) -> bool {
    if file_type.is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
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

fn normalized_path_key(path: &std::path::Path) -> String {
    let raw = path.to_string_lossy().replace('/', "\\");
    if cfg!(windows) {
        raw.to_ascii_lowercase()
    } else {
        raw
    }
}

fn skipped_dir_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    name.starts_with('.')
        || lower == "$recycle.bin"
        || lower == "system volume information"
        || lower == "windowsapps"
        || lower == "winsxs"
}

/// Scan configured roots without following links/reparse points. Files are returned sorted by
/// name then path so empty-prefix results are deterministic.
pub fn scan_file_roots(roots: &[PathBuf]) -> FileScan {
    let mut scan = FileScan::default();
    let push_issue = |scan: &mut FileScan, issue: String| {
        if scan.issues.len() < MAX_ISSUES {
            scan.issues.push(issue);
        }
    };

    let mut visited_dirs = 0usize;
    'roots: for root in roots {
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
        let mut stack: Vec<(PathBuf, usize)> = vec![(root.clone(), 0)];
        while let Some((dir, depth)) = stack.pop() {
            visited_dirs += 1;
            if visited_dirs > MAX_DIRS {
                scan.capped = true;
                push_issue(
                    &mut scan,
                    format!("File search scan stopped after {MAX_DIRS} folders"),
                );
                break 'roots;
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
            entries.sort_by(|a, b| {
                a.file_name()
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .cmp(&b.file_name().to_string_lossy().to_ascii_lowercase())
            });
            let mut child_dirs: Vec<PathBuf> = Vec::new();
            for entry in entries {
                let file_name = entry.file_name();
                let name = file_name.to_string_lossy();
                if name.starts_with('.') {
                    continue;
                }
                let Ok(file_type) = entry.file_type() else {
                    continue;
                };
                let path = entry.path();
                let Ok(metadata) = fs::symlink_metadata(&path) else {
                    continue;
                };
                if is_reparse_or_symlink(&metadata, file_type) || is_hidden_or_system(&metadata) {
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
                    push_issue(
                        &mut scan,
                        format!("File search index capped at {MAX_FILES} files"),
                    );
                    break 'roots;
                }
                scan.files.push(FileEntry::from_path(path));
            }
            for child in child_dirs.into_iter().rev() {
                stack.push((child, depth + 1));
            }
        }
    }

    scan.files.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| normalized_path_key(&a.path).cmp(&normalized_path_key(&b.path)))
    });
    scan.files
        .dedup_by(|a, b| normalized_path_key(&a.path) == normalized_path_key(&b.path));
    scan
}

/// True when `query` explicitly starts a file search with trailing whitespace (`f ` or `file `).
/// Unlike [`file_prefix_len`], bare `"f"` / `"file"` return `false` so typing "firefox" or "file"
/// never hijacks `Scope::All` search.
pub fn has_explicit_file_prefix(query: &str) -> bool {
    let trimmed = query.trim_start();
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("f ") || lower.starts_with("file ")
}

/// Whether `query` uses the opt-in file-search prefix (`f ` or `file `).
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
}
