//! Native host backed by the retained Rune window.
//!
//! Owns the Rune window, fixed-top placement, entrance scheduling, Start Menu rescan, shell
//! launching, foreground restoration, window switching, and the clipboard worker handle.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use rune::{Align, AppHandle, DisplayTarget, OverlayPlacement, ScreenEdge, Tx};

use crate::app::AppState;
use crate::catalog;
use crate::clipboard::ClipboardStore;
use crate::model::{LaunchTarget, WindowEntry};
use crate::platform::windows::clipboard::{self as win_clipboard, ClipboardWorker};
use crate::platform::windows::{input, shell, windows as win_windows};
use crate::platform::{ClipboardCommand, UiHost};
use crate::theme;
use crate::tray::{self, TraySlot};

pub struct RealHost {
    handle: AppHandle<AppState>,
    scan_in_flight: Arc<AtomicBool>,
    clipboard_worker: ClipboardWorker,
    tray_slot: TraySlot,
    /// Foreground HWND captured immediately before the overlay is shown.
    previous_foreground: AtomicIsize,
}

impl RealHost {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        handle: AppHandle<AppState>,
        store: Arc<ClipboardStore>,
        paused: Arc<AtomicBool>,
        overlay_visible: Arc<AtomicBool>,
        clipboard_path: Option<PathBuf>,
        tray_slot: TraySlot,
    ) -> Self {
        let clipboard_worker = win_clipboard::spawn_worker(
            handle.clone(),
            store,
            paused,
            overlay_visible,
            clipboard_path,
        );
        Self {
            handle,
            scan_in_flight: Arc::new(AtomicBool::new(false)),
            clipboard_worker,
            tray_slot,
            previous_foreground: AtomicIsize::new(0),
        }
    }

    fn previous_foreground(&self) -> isize {
        self.previous_foreground.load(Ordering::Acquire)
    }

    /// Restore the window that was foreground before the overlay appeared. Used before launches
    /// so shell dialogs and newly opened apps are parented to, or follow, the user's context.
    fn restore_for_launch(&self) {
        let previous = self.previous_foreground();
        if previous != 0 {
            let _ = win_windows::focus_window(previous);
        }
    }
}

impl UiHost for RealHost {
    fn set_visible(&self, visible: bool, tx: &mut Tx) {
        if visible {
            let previous = win_windows::foreground_window();
            if previous != 0 {
                self.previous_foreground.store(previous, Ordering::Release);
            }
            let margin = win_windows::top_anchor_margin(theme::WINDOW_SIZE.1);
            self.handle.place(
                DisplayTarget::UnderPointer,
                OverlayPlacement::Edge {
                    edge: ScreenEdge::Top,
                    margin,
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

    fn queue_entrance(&self) -> bool {
        let handle = self.handle.clone();
        handle.update(|s: &mut AppState, tx: &mut Tx| {
            if s.visible && !s.entered {
                s.entered = true;
                tx.animated();
            }
        });
        true
    }

    fn quit(&self) {
        self.handle.quit();
    }

    fn launch(&self, target: &LaunchTarget) -> Result<(), String> {
        if !matches!(target, LaunchTarget::Script { .. }) {
            self.restore_for_launch();
        }
        shell::launch_target(target)
    }

    fn launch_admin(&self, target: &LaunchTarget) -> Result<(), String> {
        self.restore_for_launch();
        shell::launch_admin(target)
    }

    fn open_path(&self, path: &Path) -> Result<(), String> {
        self.restore_for_launch();
        shell::open_path(path)
    }

    fn focus_window(&self, hwnd: isize) -> Result<(), String> {
        win_windows::focus_window(hwnd)
    }

    fn copy_text(&self, text: &str) -> Result<(), String> {
        self.clipboard_worker.expect_self_copy(text);
        match win_clipboard::copy_text(text) {
            Ok(()) => Ok(()),
            Err(err) => {
                self.clipboard_worker.cancel_self_copy(text);
                Err(err)
            }
        }
    }

    fn paste_text(&self, _text: &str, cursor_left: usize) -> Result<(), String> {
        // The UI copies the text first through `copy_text` (with self-copy suppression), hides
        // the overlay, then calls here. Restore and verify the captured foreground window before
        // synthesizing Ctrl+V so we never paste into the wrong app.
        input::paste_after_restore(self.previous_foreground(), cursor_left)
    }

    fn reveal_path(&self, path: &Path) -> Result<(), String> {
        self.restore_for_launch();
        shell::reveal_path(path)
    }

    fn open_terminal(&self, dir: &Path) -> Result<(), String> {
        self.restore_for_launch();
        shell::open_terminal(dir)
    }

    fn kill_process(&self, pid: u32) -> Result<(), String> {
        win_windows::kill_process(pid)
    }

    fn copy_image(&self, path: &Path) -> Result<(), String> {
        self.clipboard_worker.expect_self_copy("[image]");
        match win_clipboard::copy_image_file(path) {
            Ok(()) => Ok(()),
            Err(err) => {
                self.clipboard_worker.cancel_self_copy("[image]");
                Err(err)
            }
        }
    }

    fn show_hud(&self, _title: &str, _body: &str) {
        // HUD surface is wired in the actions stage; no-op keeps headless/native behavior safe.
    }

    fn open_in_editor(&self, path: &Path) -> Result<(), String> {
        shell::open_in_editor(path)
    }

    fn open_folder(&self, path: &Path) -> Result<(), String> {
        shell::open_folder(path)
    }

    fn clipboard_command(&self, command: ClipboardCommand) {
        self.clipboard_worker.send(command);
    }

    fn sync_tray(&self, paused: bool) {
        tray::sync_menu(&self.tray_slot, paused);
    }

    fn list_windows(&self) -> Vec<WindowEntry> {
        win_windows::list_windows(std::process::id())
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
                handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                    s.finish_app_scan(scan.apps, scan.issues);
                });
            });
        if let Err(err) = spawned {
            self.scan_in_flight.store(false, Ordering::Release);
            eprintln!("rune-command: could not start Start Menu scan: {err}");
        }
    }
}
