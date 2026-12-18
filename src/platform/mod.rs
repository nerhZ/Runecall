//! Host boundary between UI state and the operating system.
//!
//! Everything side-effecting goes through [`UiHost`], so headless tests and Rune fixture scenes
//! can drive the exact same state transitions without touching the desktop.

pub mod fake;
pub mod real;

#[cfg(windows)]
pub mod windows;

use std::path::Path;

use rune::Tx;

use crate::model::{LaunchTarget, WindowEntry};

/// Commands sent to the clipboard worker owned by the real host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardCommand {
    /// The UI changed the shared history (delete, clear, pause): write it to disk.
    Persist,
    /// Monitoring resumed: reset the clipboard sequence baseline before persisting.
    Resume,
}

pub trait UiHost {
    /// Show (place, activate, focus query) or hide the retained Rune window.
    fn set_visible(&self, visible: bool, tx: &mut Tx);
    /// Schedule the spring entrance once the first shown frame has committed.
    ///
    /// Returns `true` when the host will set `entered` asynchronously; `false` lets the state
    /// snap straight to entered (used by the headless in-memory host).
    fn queue_entrance(&self) -> bool;
    fn quit(&self);
    fn launch(&self, target: &LaunchTarget) -> Result<(), String>;
    fn focus_window(&self, hwnd: isize) -> Result<(), String>;
    fn copy_text(&self, text: &str) -> Result<(), String>;
    fn open_in_editor(&self, path: &Path) -> Result<(), String>;
    fn open_folder(&self, path: &Path) -> Result<(), String>;
    fn clipboard_command(&self, command: ClipboardCommand);
    /// Reflect the clipboard recording state in the tray menu.
    fn sync_tray(&self, paused: bool);
    fn list_windows(&self) -> Vec<WindowEntry>;
    /// Start a background Start Menu rescan; completion calls `AppState::finish_app_scan`.
    fn refresh_apps(&self);
}
