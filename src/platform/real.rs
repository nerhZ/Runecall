//! Native host backed by the retained Rune window.
//!
//! Owns the Rune window, fixed-top placement, entrance scheduling, Start Menu/icon workers,
//! `commands.toml` watcher, shell launching, foreground restoration, window switching, and the
//! clipboard worker handle.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use rune::{
    Align, AppHandle, DisplayTarget, OverlayHandle, OverlayPlacement, Pixels, ScreenEdge, Tx,
};

use crate::app::AppState;
use crate::catalog;
use crate::clipboard::ClipboardStore;
use crate::model::{LaunchTarget, WindowEntry};
use crate::platform::windows::clipboard::{self as win_clipboard, ClipboardWorker};
use crate::platform::windows::{icons, input, shell, windows as win_windows};
use crate::platform::{ClipboardCommand, IconRequest, UiHost};
use crate::theme;
use crate::tray::{self, TraySlot};
use crate::watcher::{self, CommandsWatcher};

pub struct RealHost {
    handle: AppHandle<AppState>,
    scan_in_flight: Arc<AtomicBool>,
    icon_scan_in_flight: Arc<AtomicBool>,
    file_scan_in_flight: Arc<AtomicBool>,
    icon_cache_dir: PathBuf,
    clipboard_worker: ClipboardWorker,
    tray_slot: TraySlot,
    _commands_watcher: Option<CommandsWatcher>,
    hud: Option<OverlayHandle<crate::hud::HudState>>,
    hud_seq: Arc<std::sync::atomic::AtomicU64>,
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
        commands_path: Option<PathBuf>,
        clipboard_denylist: Vec<String>,
        hud: Option<OverlayHandle<crate::hud::HudState>>,
        tray_slot: TraySlot,
    ) -> Self {
        let icon_cache_dir = clipboard_path
            .as_ref()
            .and_then(|p| p.parent().map(|dir| dir.join("icon-cache")))
            .unwrap_or_else(|| std::env::temp_dir().join("rune-command-icon-cache"));
        let commands_watcher =
            commands_path.and_then(|path| {
                match watcher::spawn_commands_watcher(handle.clone(), path) {
                    Ok(watcher) => Some(watcher),
                    Err(err) => {
                        eprintln!("rune-command: commands watcher: {err}");
                        None
                    }
                }
            });
        let clipboard_worker = win_clipboard::spawn_worker(
            handle.clone(),
            store,
            paused,
            overlay_visible,
            clipboard_path,
            clipboard_denylist,
        );
        Self {
            handle,
            scan_in_flight: Arc::new(AtomicBool::new(false)),
            icon_scan_in_flight: Arc::new(AtomicBool::new(false)),
            file_scan_in_flight: Arc::new(AtomicBool::new(false)),
            icon_cache_dir,
            clipboard_worker,
            tray_slot,
            _commands_watcher: commands_watcher,
            hud,
            hud_seq: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            previous_foreground: AtomicIsize::new(0),
        }
    }

    fn previous_foreground(&self) -> isize {
        self.previous_foreground.load(Ordering::Acquire)
    }

    /// Restore the window that was foreground before the overlay appeared. Used before launches
    /// so shell dialogs and newly opened apps follow the user's previous context.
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

    fn show_hud(&self, title: &str, body: &str) {
        let Some(hud) = &self.hud else {
            return;
        };
        let seq = self
            .hud_seq
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1;
        let title = title.to_owned();
        let body = body.to_owned();
        hud.update(move |s: &mut crate::hud::HudState, _tx: &mut Tx| {
            s.title = title;
            s.body = body;
        });
        hud.show();
        let hud = hud.clone();
        let seqs = Arc::clone(&self.hud_seq);
        let _ = std::thread::Builder::new()
            .name("rune-command-hud".to_owned())
            .spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(1700));
                if seqs.load(std::sync::atomic::Ordering::SeqCst) == seq {
                    hud.hide();
                }
            });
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

    fn refresh_icons(&self, requests: Vec<IconRequest>) {
        if requests.is_empty() || self.icon_scan_in_flight.swap(true, Ordering::AcqRel) {
            return;
        }
        // Window rows borrow the owning application's icon by its display label. Resolve those
        // through the window process image path; skip the generic UWP frame host label.
        let mut all = requests;
        let own_pid = std::process::id();
        for window in win_windows::list_windows(own_pid) {
            if window.app.is_empty() || window.app == "Windows app" {
                continue;
            }
            let key = format!("appname:{}", window.app);
            if all.iter().any(|r| r.key == key) {
                continue;
            }
            if let Some(path) = win_windows::process_image_path(window.pid) {
                all.push(IconRequest {
                    key,
                    source: path.to_string_lossy().into_owned(),
                    shell_parse: false,
                });
            }
        }
        let handle = self.handle.clone();
        let in_flight = Arc::clone(&self.icon_scan_in_flight);
        let cache_dir = self.icon_cache_dir.clone();
        let spawned = std::thread::Builder::new()
            .name("rune-command-icons".to_owned())
            .spawn(move || {
                icons::init_com();
                let mut batch: Vec<(String, Pixels)> = Vec::new();
                for request in all {
                    let png = match icons::cached_icon_png(
                        &cache_dir,
                        &request.source,
                        request.shell_parse,
                    ) {
                        Ok(png) => png,
                        Err(_) => continue,
                    };
                    if let Ok((width, height, rgba)) = icons::decode_png(&png) {
                        batch.push((request.key, Pixels::from_rgba(width, height, rgba)));
                        // Publish in small batches so cold caches fill rows progressively.
                        if batch.len() >= 12 {
                            let done = std::mem::take(&mut batch);
                            handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                                s.finish_icon_batch(done);
                            });
                        }
                    }
                }
                in_flight.store(false, Ordering::Release);
                if !batch.is_empty() {
                    handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                        s.finish_icon_batch(batch);
                    });
                }
            });
        if let Err(err) = spawned {
            self.icon_scan_in_flight.store(false, Ordering::Release);
            eprintln!("rune-command: could not start icon worker: {err}");
        }
    }

    fn load_clipboard_image(&self, key: String, path: PathBuf) {
        let handle = self.handle.clone();
        let _ = std::thread::Builder::new()
            .name("rune-command-clipimage".to_owned())
            .spawn(move || {
                let Ok(bytes) = std::fs::read(&path) else {
                    return;
                };
                let Ok((width, height, rgba)) = icons::decode_png(&bytes) else {
                    return;
                };
                let pixels = Pixels::from_rgba(width, height, rgba);
                handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                    s.finish_icon_batch(vec![(key, pixels)]);
                });
            });
    }

    fn refresh_files(&self, roots: Vec<PathBuf>) {
        if roots.is_empty() || self.file_scan_in_flight.swap(true, Ordering::AcqRel) {
            return;
        }
        let handle = self.handle.clone();
        let in_flight = Arc::clone(&self.file_scan_in_flight);
        let spawned = std::thread::Builder::new()
            .name("rune-command-files".to_owned())
            .spawn(move || {
                let scan = crate::file_index::scan_file_roots(&roots);
                in_flight.store(false, Ordering::Release);
                handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                    s.finish_file_index(scan.files, scan.issues);
                });
            });
        if let Err(err) = spawned {
            self.file_scan_in_flight.store(false, Ordering::Release);
            eprintln!("rune-command: could not start file indexer: {err}");
        }
    }
}
