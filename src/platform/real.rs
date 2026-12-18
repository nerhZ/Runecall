//! Native host backed by the retained Rune window.
//!
//! This module owns the Rune-side window, entrance scheduling, Start Menu rescan, and shell
//! launching. Window switching and clipboard capture share this host boundary.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rune::{Align, AppHandle, DisplayTarget, OverlayPlacement, ScreenEdge, Tx};

use crate::app::AppState;
use crate::catalog;
use crate::model::{LaunchTarget, WindowEntry};
use crate::platform::windows::shell;
use crate::platform::{ClipboardCommand, UiHost};
use crate::theme::PANEL_TOP;

pub struct RealHost {
    handle: AppHandle<AppState>,
    scan_in_flight: Arc<AtomicBool>,
}

impl RealHost {
    pub fn new(handle: AppHandle<AppState>) -> Self {
        Self { handle, scan_in_flight: Arc::new(AtomicBool::new(false)) }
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

    fn launch(&self, target: &LaunchTarget) -> Result<(), String> {
        shell::launch_target(target)
    }

    fn focus_window(&self, _hwnd: isize) -> Result<(), String> {
        Err("Window switching is wired up in the next stage".to_owned())
    }

    fn copy_text(&self, _text: &str) -> Result<(), String> {
        Err("Clipboard capture is wired up in the next stage".to_owned())
    }

    fn open_in_editor(&self, path: &Path) -> Result<(), String> {
        shell::open_in_editor(path)
    }

    fn open_folder(&self, path: &Path) -> Result<(), String> {
        shell::open_folder(path)
    }

    fn clipboard_command(&self, _command: ClipboardCommand) {}

    fn list_windows(&self) -> Vec<WindowEntry> {
        Vec::new()
    }

    fn refresh_apps(&self) {
        if self.scan_in_flight.swap(true, Ordering::AcqRel) {
            return;
        }
        let handle = self.handle.clone();
        let in_flight = Arc::clone(&self.scan_in_flight);
        let spawned = std::thread::Builder::new()
            .name("rune-command-scan".to_owned())
            .spawn(move || {
                let scan = catalog::scan_start_menu();
                in_flight.store(false, Ordering::Release);
                let _ = handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                    s.finish_app_scan(scan.apps, scan.issues);
                });
            });
        if let Err(err) = spawned {
            self.scan_in_flight.store(false, Ordering::Release);
            eprintln!("rune-command: could not start Start Menu scan: {err}");
        }
    }
}
