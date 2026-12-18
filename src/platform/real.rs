//! Native host backed by the retained Rune window.
//!
//! Shell launching, window switching, and clipboard capture are wired up in later stages; this
//! module owns the Rune-side window and entrance scheduling from the start.

use std::path::Path;

use rune::{Align, AppHandle, DisplayTarget, OverlayPlacement, ScreenEdge, Tx};

use crate::app::AppState;
use crate::model::{LaunchTarget, WindowEntry};
use crate::platform::{ClipboardCommand, UiHost};
use crate::theme::PANEL_TOP;

pub struct RealHost {
    handle: AppHandle<AppState>,
}

impl RealHost {
    pub fn new(handle: AppHandle<AppState>) -> Self {
        Self { handle }
    }

    pub fn app_handle(&self) -> &AppHandle<AppState> {
        &self.handle
    }
}

impl UiHost for RealHost {
    fn set_visible(&self, visible: bool, tx: &mut Tx) {
        if visible {
            self.handle.place(
                DisplayTarget::UnderPointer,
                OverlayPlacement::Edge {
                    edge: ScreenEdge::Top,
                    margin: PANEL_TOP,
                    align: Align::Center,
                    inset: 0.0,
                },
            );
            if let Some(token) = tx.activation_token() {
                self.handle.activate(token);
            } else {
                self.handle.open();
            }
            tx.focus_when_shown("query", false);
        } else {
            self.handle.hide();
        }
    }

    fn queue_entrance(&self) {
        let handle = self.handle.clone();
        let _ = handle.update(|s: &mut AppState, tx: &mut Tx| {
            if s.visible && !s.entered {
                s.entered = true;
                tx.animated();
            }
        });
    }

    fn quit(&self) {
        self.handle.quit();
    }

    fn launch(&self, _target: &LaunchTarget) -> Result<(), String> {
        Err("Launching is wired up in the next stage".to_owned())
    }

    fn focus_window(&self, _hwnd: isize) -> Result<(), String> {
        Err("Window switching is wired up in a later stage".to_owned())
    }

    fn copy_text(&self, _text: &str) -> Result<(), String> {
        Err("Clipboard access is wired up in a later stage".to_owned())
    }

    fn open_in_editor(&self, _path: &Path) -> Result<(), String> {
        Err("Opening commands.toml is wired up in a later stage".to_owned())
    }

    fn open_folder(&self, _path: &Path) -> Result<(), String> {
        Err("Opening the config folder is wired up in a later stage".to_owned())
    }

    fn clipboard_command(&self, _command: ClipboardCommand) {}

    fn list_windows(&self) -> Vec<WindowEntry> {
        Vec::new()
    }

    fn refresh_apps(&self) {}
}
