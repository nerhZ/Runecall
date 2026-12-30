//! files substate for AppState.

use crate::app::{FileClipboard, WindowScrollState};
use crate::model::FileEntry;
use rune::Live;
use std::path::PathBuf;
use std::sync::Arc;

/// File index, preview, path browser, and detached preview-window state.
pub struct FilesState {
    pub browser: PathBrowserState,
    pub preview_window: FilePreviewWindowState,
    pub index: FileIndexState,
    pub preview: FilePreviewState,
}

/// Direct path browsing history, multi-selection, and internal file clipboard.
pub struct PathBrowserState {
    /// Row IDs checked via `Ctrl+Space` for batch path-browser actions.
    pub multi_selected: Vec<String>,
    /// Internal file-manager clipboard populated by Copy/Cut File.
    pub clipboard: Option<FileClipboard>,
    /// Path-browser history stacks stored as query strings to preserve separator style.
    pub back: Vec<String>,
    pub forward: Vec<String>,
    pub active: bool,
}

/// Detached preview window lifecycle, wrap, and scroll state.
pub struct FilePreviewWindowState {
    pub open: bool,
    pub handle: Option<rune::WindowHandle>,
    pub wrap: bool,
    pub scroll: WindowScrollState,
}

/// Background file index, scan progress, and privileged scan state.
pub struct FileIndexState {
    /// Background-built file index (searched through the `f ` keyword or direct paths). Shared
    /// with `SearchSnapshot` so typing never deep-clones the full list.
    pub entries: Arc<Vec<FileEntry>>,
    pub loading: bool,
    pub dirs_scanned: usize,
    pub files_found: usize,
    /// Indeterminate progress-bar fill fraction while the background scan runs.
    pub scan_progress: Live<f32>,
    pub issues: Vec<String>,
    pub generation: u64,
    pub(in crate::app) roots: Vec<PathBuf>,
    pub(in crate::app) options: crate::file_index::FileScanOptions,
    /// Cached fixed-drive roots for Files/Diagnostics rendering and effective-root queries.
    pub drives: Vec<PathBuf>,
    /// Protected folders skipped by the last normal scan because they need admin/sudo access.
    pub privileged_routes: Vec<PathBuf>,
    pub privileged_loading: bool,
    pub(in crate::app) privileged_scanned_routes: Vec<PathBuf>,
    /// Files found by an elevated scan, kept separately so normal rescans and watcher batches
    /// never drop them.
    pub(in crate::app) privileged_files: Arc<Vec<FileEntry>>,
}

/// Inline selected-file preview state.
pub struct FilePreviewState {
    /// Latest bounded preview for the selected file/folder row.
    pub current: Option<crate::file_preview::FilePreview>,
    pub generation: u64,
    pub(in crate::app) path: Option<PathBuf>,
}
