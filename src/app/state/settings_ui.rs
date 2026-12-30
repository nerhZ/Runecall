//! settings_ui substate for AppState.

use crate::app::LibAddMode;
use crate::model::{Notice, SettingsTab};
use rune::TextEdit;

/// Standalone Settings window, tab, focus, placement, applications, and library form state.
pub struct SettingsUiState {
    pub tab: SettingsTab,
    pub window_open: bool,
    pub window: Option<rune::WindowHandle>,
    pub notice: Option<Notice>,
    pub pending_focus: Option<String>,
    pub focus_request: Option<String>,
    pub scroll_pending_top: bool,
    pub(in crate::app) modal_in_settings: bool,
    pub(in crate::app) placement_dirty: bool,
    pub(in crate::app) placement_since: Option<std::time::Instant>,
    pub suppress_launcher_return: bool,
    pub applications_filter: TextEdit,
    pub applications_visible: Vec<usize>,
    pub library: LibraryFormState,
}

/// Inline Settings -> Library creation form state.
pub struct LibraryFormState {
    pub mode: LibAddMode,
    pub name: TextEdit,
    pub target: TextEdit,
    pub extra: TextEdit,
}
