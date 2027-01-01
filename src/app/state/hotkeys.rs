//! hotkeys substate for AppState.

use crate::model::HotkeyTarget;
use std::collections::HashMap;

/// Global hotkey recording, registration, and issue state.
pub struct HotkeysState {
    pub recording: Option<HotkeyTarget>,
    pub(in crate::app) registered: HashMap<String, String>,
    pub issues: Vec<String>,
    pub label: String,
    /// Global shortcuts are registered once the event loop is running (the app starts
    /// windowless, so `App::on_ready` does not run until the first summon).
    pub(crate) ready: bool,
    pub(crate) attempts: u16,
}
