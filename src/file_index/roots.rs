use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use super::paths::*;
use crate::model::Settings;

pub(super) const MAX_ISSUES: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefaultRoot {
    pub label: &'static str,
    pub path: PathBuf,
}

pub(super) static DEFAULT_ROOTS: OnceLock<Vec<DefaultRoot>> = OnceLock::new();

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

pub(super) fn enabled_drive_roots_from(
    settings: &Settings,
    system_roots: &[PathBuf],
) -> Vec<PathBuf> {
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

pub(super) fn default_root_drive_enabled(
    settings: &Settings,
    system_roots: &[PathBuf],
    path: &Path,
) -> bool {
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

pub(super) fn push_unique_root(roots: &mut Vec<PathBuf>, path: PathBuf) {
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
