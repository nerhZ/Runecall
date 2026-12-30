//! overlays substate for AppState.

use crate::app::ScriptViewState;
use crate::model::{Modal, Notice, PanelAction, SubView};
use rune::TextEdit;
use std::collections::HashMap;

/// Floating right-click context menu anchor (window logical points) and highlighted option index.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContextMenuState {
    pub x: f32,
    pub y: f32,
    pub selected: usize,
}

/// Modal forms, notices, action panels, subviews, scripts, screen capture, and palette state.
pub struct OverlayState {
    pub alias_draft: TextEdit,
    pub alias_opener_key: Option<String>,
    pub view_keyword_draft: TextEdit,
    pub view_keyword_error: Option<String>,
    pub rename_draft: TextEdit,
    pub rename_error: Option<String>,
    pub create_draft: TextEdit,
    pub create_error: Option<String>,
    pub move_draft: TextEdit,
    pub move_error: Option<String>,
    pub save_draft: TextEdit,
    pub save_error: Option<String>,
    pub backup_draft: TextEdit,
    pub backup_error: Option<String>,
    pub modal: Modal,
    pub notice: Option<Notice>,
    // Overlays.
    pub panel_open: bool,
    pub panel_selected: usize,
    pub panel_actions: Vec<PanelAction>,
    pub panel_filter: TextEdit,
    pub context_menu: Option<ContextMenuState>,
    pub context_menu_target_id: Option<String>,
    pub subview: Option<SubView>,
    pub script_view: Option<ScriptViewState>,
    pub screen_ocr: Option<crate::screen_ocr::ScreenOcrOutcome>,
    pub(in crate::app) screen_ocr_generation: u64,
    pub(in crate::app) color_pick_generation: u64,
    pub(crate) script_toasts: HashMap<u64, String>,
    pub(crate) script_run_seq: u64,
    pub palette_selected: usize,
}
