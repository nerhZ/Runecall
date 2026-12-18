//! Application state, keyboard-driven transitions, and action dispatch.
//!
//! Views are pure functions of this state. Host calls are funneled through [`UiHost`] so tests
//! can run the exact same logic against recorded fakes.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use rune::{TextEdit, Tx};

use crate::clipboard::ClipboardStore;
use crate::model::{
    Action, AppEntry, BuiltinAction, Catalog, Modal, Notice, ResultRow, Scope, Settings,
    WindowEntry,
};
use crate::platform::{ClipboardCommand, UiHost};
use crate::search::{self, MAX_ROWS, SearchInput};
use crate::usage::Usage;

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// File-system locations the UI may need for built-in commands or persistence.
#[derive(Clone, Debug, Default)]
pub struct StatePaths {
    pub settings: Option<PathBuf>,
    pub commands: Option<PathBuf>,
    pub config_dir: Option<PathBuf>,
    pub usage: Option<PathBuf>,
    pub clipboard: Option<PathBuf>,
}

pub struct StateInit {
    pub host: Box<dyn UiHost>,
    pub clipboard: Arc<ClipboardStore>,
    pub paused_signal: Arc<AtomicBool>,
    pub visible_signal: Arc<AtomicBool>,
    pub catalog: Catalog,
    pub usage: Usage,
    pub paths: StatePaths,
    pub paused: bool,
    pub startup_warning: Option<String>,
    pub config_issues: Vec<String>,
}

pub struct AppState {
    pub host: Box<dyn UiHost>,
    pub clipboard: Arc<ClipboardStore>,
    pub paused_signal: Arc<AtomicBool>,
    pub visible_signal: Arc<AtomicBool>,

    // Window / visibility.
    pub visible: bool,
    pub entered: bool,
    pub focused_once: bool,
    pub startup_warning: Option<String>,

    // Query + results.
    pub query: TextEdit,
    pub scope: Scope,
    pub selected: usize,
    pub results: Vec<ResultRow>,
    pub calc_error: Option<String>,
    pub modal: Modal,
    pub notice: Option<Notice>,

    // Runtime data.
    pub catalog: Catalog,
    pub config_issues: Vec<String>,
    pub windows: Vec<WindowEntry>,
    pub window_count: usize,
    pub clipboard_count: usize,
    pub apps_loading: bool,
    pub paused: bool,
    pub usage: Usage,
    pub paths: StatePaths,
    pub hotkey: String,
    pub commands_mtime: Option<std::time::SystemTime>,

    /// Test hook: when true, wall-clock refreshes leave `now` untouched.
    pub freeze_clock: bool,
    pub now: u64,
}

impl AppState {
    pub fn new(init: StateInit) -> Self {
        let StateInit {
            host,
            clipboard,
            paused_signal,
            visible_signal,
            catalog,
            usage,
            paths,
            paused,
            startup_warning,
            config_issues,
        } = init;
        paused_signal.store(paused, Ordering::SeqCst);
        visible_signal.store(false, Ordering::Release);
        let mut query = TextEdit::new("");
        query.focused = true;
        let apps_loading = !catalog.apps_loaded;
        let clipboard_count = clipboard.len();
        Self {
            host,
            clipboard,
            paused_signal,
            visible_signal,
            visible: false,
            entered: false,
            focused_once: false,
            startup_warning,
            query,
            scope: Scope::All,
            selected: 0,
            results: Vec::new(),
            calc_error: None,
            modal: Modal::None,
            notice: None,
            catalog,
            config_issues,
            windows: Vec::new(),
            window_count: 0,
            clipboard_count,
            apps_loading,
            paused,
            usage,
            paths,
            hotkey: "alt+space".to_owned(),
            commands_mtime: None,
            freeze_clock: false,
            now: now_unix(),
        }
    }

    pub fn refresh_clock(&mut self) {
        if !self.freeze_clock {
            self.now = now_unix();
        }
    }

    /// Prepare state for a fresh summon: clear the query, reset the scope and overlays, reload
    /// runtime snapshots, and focus the search field when shown.
    pub fn prepare_for_open(&mut self, tx: &mut Tx) {
        self.refresh_clock();
        self.visible = true;
        self.entered = false;
        self.focused_once = false;
        self.visible_signal.store(true, Ordering::Release);
        self.query.clear();
        self.query.focused = true;
        self.scope = Scope::All;
        self.selected = 0;
        self.modal = Modal::None;
        self.notice = None;
        self.calc_error = None;
        self.reload_commands_if_changed();
        self.windows = self.host.list_windows();
        // Enforce retention on each summon; prune only rewrites history when something expired.
        let before_prune = self.clipboard.len();
        self.clipboard.prune(self.now);
        if self.clipboard.len() != before_prune {
            self.host.clipboard_command(ClipboardCommand::Persist);
        }
        self.refresh_runtime_counts();
        self.recompute(true);
        let _ = tx;
    }

    pub fn show(&mut self, tx: &mut Tx) {
        if self.visible {
            return;
        }
        self.prepare_for_open(tx);
        self.host.set_visible(true, tx);
        if !self.host.queue_entrance() {
            self.entered = true;
        }
    }

    pub fn hide(&mut self, tx: &mut Tx) {
        self.visible = false;
        self.entered = false;
        self.focused_once = false;
        self.visible_signal.store(false, Ordering::Release);
        self.modal = Modal::None;
        self.notice = None;
        self.host.set_visible(false, tx);
    }

    pub fn toggle(&mut self, tx: &mut Tx) {
        if self.visible {
            self.hide(tx);
        } else {
            self.show(tx);
        }
    }

    /// Window focus callback: auto-dismiss once the panel has actually held focus and then loses
    /// it. The `focused_once` latch avoids racing the initial show.
    pub fn on_window_focus(&mut self, focused: bool, tx: &mut Tx) {
        if focused {
            if self.visible {
                self.focused_once = true;
            }
        } else if self.visible && self.focused_once {
            self.hide(tx);
        }
    }

    /// Called by the host when the panel has committed its first shown frame.
    #[cfg(test)]
    pub fn begin_entrance(&mut self) {
        self.entered = true;
    }

    /// The OS closed our window (for example Alt+F4). The app keeps running in the tray, so
    /// clear in-window state and let the next summon recreate the retained window.
    pub fn handle_window_closed(&mut self) {
        self.visible = false;
        self.entered = false;
        self.focused_once = false;
        self.modal = Modal::None;
        self.notice = None;
        self.visible_signal.store(false, Ordering::Release);
    }

    pub fn refresh_runtime_counts(&mut self) {
        self.window_count = self.windows.len();
        self.clipboard_count = self.clipboard.len();
    }

    pub fn recompute(&mut self, reset_selection: bool) {
        let previous_id = if reset_selection {
            None
        } else {
            self.results.get(self.selected).map(|row| row.id.clone())
        };
        let output = {
            let clips = self.clipboard.read();
            self.window_count = self.windows.len();
            self.clipboard_count = clips.entries.len();
            search::search(&SearchInput {
                query: &self.query.text,
                scope: self.scope,
                catalog: &self.catalog,
                windows: &self.windows,
                clipboard: &clips.entries,
                usage: &self.usage,
                paused: self.paused,
                now: self.now,
                max_rows: MAX_ROWS,
            })
        };
        self.results = output.rows;
        self.calc_error = output.calc_error;
        self.selected = if reset_selection {
            0
        } else {
            previous_id
                .and_then(|id| self.results.iter().position(|row| row.id == id))
                .unwrap_or(self.selected)
        };
        if self.selected >= self.results.len() {
            self.selected = self.results.len().saturating_sub(1);
        }
    }

    /// Re-run search after the shared clipboard store changed (e.g. worker capture).
    pub fn on_clipboard_changed(&mut self) {
        if self.visible {
            self.recompute(false);
        }
    }

    /// Replace the search text programmatically (tests and fixture scenes).
    pub fn set_query_text(&mut self, text: &str) {
        let focused = self.query.focused;
        self.query = TextEdit::new(text);
        self.query.focused = focused;
        self.notice = None;
        self.recompute(true);
    }

    /// Mirror what typing does: clear stale status, reset selection, refresh results.
    pub fn on_query_changed(&mut self, tx: &mut Tx) {
        self.notice = None;
        self.recompute(true);
        tx.scroll_to_instant("results-scroll", 0.0, 0.0);
    }

    pub fn selected_row(&self) -> Option<&ResultRow> {
        self.results.get(self.selected)
    }

    pub fn hover_index(&mut self, index: usize) {
        if self.modal == Modal::None && index < self.results.len() {
            self.selected = index;
        }
    }

    pub fn move_selection(&mut self, delta: isize, tx: &mut Tx) {
        let len = self.results.len();
        if len == 0 {
            return;
        }
        let next = (self.selected as isize + delta).rem_euclid(len as isize) as usize;
        self.selected = next;
        tx.scroll_into_view(format!("row-{next}"));
    }

    pub fn set_scope(&mut self, scope: Scope, tx: &mut Tx) {
        if self.scope == scope {
            tx.focus("query", false);
            return;
        }
        self.scope = scope;
        self.selected = 0;
        self.notice = None;
        self.recompute(true);
        tx.scroll_to_instant("results-scroll", 0.0, 0.0);
        tx.focus("query", false);
    }

    pub fn cycle_scope(&mut self, backwards: bool, tx: &mut Tx) {
        let next = if backwards {
            self.scope.previous()
        } else {
            self.scope.next()
        };
        self.set_scope(next, tx);
    }

    pub fn activate_index(&mut self, index: usize, tx: &mut Tx) {
        if self.modal != Modal::None || index >= self.results.len() {
            return;
        }
        self.selected = index;
        self.activate_selected(tx);
    }

    pub fn activate_selected(&mut self, tx: &mut Tx) {
        if self.modal != Modal::None {
            return;
        }
        let Some(row) = self.results.get(self.selected).cloned() else {
            return;
        };
        self.run_action(row.id, row.action, tx);
    }

    fn run_action(&mut self, row_id: String, action: Action, tx: &mut Tx) {
        match action {
            Action::Launch { target, .. } => {
                self.record_usage(&row_id);
                self.hide(tx);
                if let Err(err) = self.host.launch(&target) {
                    self.reopen_with_error(format!("Could not launch: {err}"), tx);
                }
            }
            Action::FocusWindow { hwnd, .. } => match self.host.focus_window(hwnd) {
                Ok(()) => self.hide(tx),
                Err(err) => {
                    self.notice = Some(Notice::error(format!("Could not switch window: {err}")))
                }
            },
            Action::CopyClipboard { id, text } => match self.host.copy_text(&text) {
                Ok(()) => {
                    self.clipboard.promote(&id, self.now);
                    self.host.clipboard_command(ClipboardCommand::Persist);
                    self.hide(tx);
                }
                Err(err) => self.notice = Some(Notice::error(format!("Could not copy: {err}"))),
            },
            Action::CopyCalculator { value, .. } => match self.host.copy_text(&value) {
                Ok(()) => self.hide(tx),
                Err(err) => {
                    self.notice = Some(Notice::error(format!("Could not copy result: {err}")))
                }
            },
            Action::Builtin(action) => self.run_builtin(action, tx),
        }
    }

    fn run_builtin(&mut self, action: BuiltinAction, tx: &mut Tx) {
        match action {
            BuiltinAction::ToggleClipboard => self.toggle_clipboard(tx),
            BuiltinAction::ClearClipboard => self.open_clear_modal(tx),
            BuiltinAction::OpenCommands => {
                let Some(path) = self.paths.commands.clone() else {
                    self.notice = Some(Notice::error("commands.toml location is unavailable"));
                    return;
                };
                match self.host.open_in_editor(&path) {
                    Ok(()) => self.hide(tx),
                    Err(err) => {
                        self.notice = Some(Notice::error(format!(
                            "Could not open commands.toml: {err}"
                        )))
                    }
                }
            }
            BuiltinAction::OpenConfigFolder => {
                let Some(path) = self.paths.config_dir.clone() else {
                    self.notice = Some(Notice::error("Config folder location is unavailable"));
                    return;
                };
                match self.host.open_folder(&path) {
                    Ok(()) => self.hide(tx),
                    Err(err) => {
                        self.notice = Some(Notice::error(format!(
                            "Could not open config folder: {err}"
                        )))
                    }
                }
            }
            BuiltinAction::ReloadCatalog => self.reload_catalog(tx),
            BuiltinAction::Quit => {
                self.host.quit();
            }
        }
    }

    fn reopen_with_error(&mut self, message: String, tx: &mut Tx) {
        self.visible = true;
        self.entered = true;
        self.visible_signal.store(true, Ordering::Release);
        self.notice = Some(Notice::error(message));
        self.host.set_visible(true, tx);
    }

    fn record_usage(&mut self, id: &str) {
        self.usage.record(id, self.now);
        self.persist_usage();
    }

    fn persist_usage(&self) {
        let Some(path) = &self.paths.usage else {
            return;
        };
        if let Err(err) = self.usage.save_file(path, self.now) {
            eprintln!("rune-command: usage: {err}");
        }
    }

    // ---- Clipboard controls -----------------------------------------------------------------

    pub fn toggle_clipboard(&mut self, tx: &mut Tx) {
        let next = !self.paused;
        let save_error = self.apply_clipboard_pause(next);
        self.notice = Some(match save_error {
            Some(err) => Notice::error(format!(
                "Clipboard state changed, but saving config.toml failed: {err}"
            )),
            None => Notice::success(if next {
                "Clipboard history paused"
            } else {
                "Clipboard history resumed"
            }),
        });
        self.recompute(false);
        tx.focus("query", false);
    }

    /// Tray toggle: update the menu and state without opening the panel when it is hidden.
    pub fn tray_toggle_clipboard(&mut self, tx: &mut Tx) {
        if self.visible {
            self.toggle_clipboard(tx);
            return;
        }
        let _ = self.apply_clipboard_pause(!self.paused);
    }

    fn apply_clipboard_pause(&mut self, paused: bool) -> Option<String> {
        self.paused = paused;
        self.paused_signal.store(paused, Ordering::SeqCst);
        self.host.clipboard_command(if paused {
            ClipboardCommand::Persist
        } else {
            ClipboardCommand::Resume
        });
        let error = self.persist_settings();
        self.host.sync_tray(paused);
        error
    }

    fn persist_settings(&mut self) -> Option<String> {
        let path = self.paths.settings.clone()?;
        let settings = Settings {
            hotkey: self.hotkey.clone(),
            clipboard_history: !self.paused,
        };
        crate::config::save_settings(&path, &settings).err()
    }

    /// Tray "Clear clipboard history…": show the deck in Clipboard scope and open the confirmation.
    pub fn tray_clear_clipboard(&mut self, tx: &mut Tx) {
        if !self.visible {
            self.show(tx);
        }
        self.set_scope(Scope::Clipboard, tx);
        self.open_clear_modal(tx);
    }

    /// Tray "Edit commands.toml": open the file without a needless open/hide flicker when hidden.
    pub fn tray_open_commands(&mut self, tx: &mut Tx) {
        let Some(path) = self.paths.commands.clone() else {
            self.show_with_notice(Notice::error("commands.toml location is unavailable"), tx);
            return;
        };
        match self.host.open_in_editor(&path) {
            Ok(()) => {
                if self.visible {
                    self.hide(tx);
                }
            }
            Err(err) => {
                self.show_with_notice(
                    Notice::error(format!("Could not open commands.toml: {err}")),
                    tx,
                );
            }
        }
    }

    /// Tray "Open config folder".
    pub fn tray_open_config_folder(&mut self, tx: &mut Tx) {
        let Some(path) = self.paths.config_dir.clone() else {
            self.show_with_notice(Notice::error("Config folder location is unavailable"), tx);
            return;
        };
        match self.host.open_folder(&path) {
            Ok(()) => {
                if self.visible {
                    self.hide(tx);
                }
            }
            Err(err) => {
                self.show_with_notice(
                    Notice::error(format!("Could not open config folder: {err}")),
                    tx,
                );
            }
        }
    }

    /// Tray "Reload commands & apps": show feedback even when the deck was hidden.
    pub fn tray_reload(&mut self, tx: &mut Tx) {
        if !self.visible {
            self.show(tx);
        }
        self.reload_catalog(tx);
    }

    fn show_with_notice(&mut self, notice: Notice, tx: &mut Tx) {
        if !self.visible {
            self.show(tx);
        }
        self.notice = Some(notice);
    }

    pub fn open_clear_modal(&mut self, tx: &mut Tx) {
        if self.clipboard.is_empty() {
            self.notice = Some(Notice::info("Clipboard history is already empty"));
            return;
        }
        self.modal = Modal::ClearClipboard;
        self.notice = None;
        tx.focus_when_shown("modal-cancel", true);
    }

    pub fn dismiss_modal(&mut self) {
        self.modal = Modal::None;
    }

    pub fn cancel_modal(&mut self, tx: &mut Tx) {
        self.modal = Modal::None;
        tx.focus("query", false);
    }

    pub fn confirm_clear_clipboard(&mut self, tx: &mut Tx) {
        let removed = self.clipboard.clear();
        self.modal = Modal::None;
        if removed > 0 {
            self.host.clipboard_command(ClipboardCommand::Persist);
            let noun = if removed == 1 { "entry" } else { "entries" };
            self.notice = Some(Notice::success(format!(
                "Cleared {removed} clipboard {noun}"
            )));
        }
        self.recompute(false);
        tx.focus("query", false);
    }

    /// Delete the selected clipboard entry. Returns true when a row was removed.
    pub fn delete_selected_clip(&mut self, tx: &mut Tx) -> bool {
        if self.scope != Scope::Clipboard {
            return false;
        }
        let Some(row) = self.results.get(self.selected) else {
            return false;
        };
        let Action::CopyClipboard { id, .. } = &row.action else {
            return false;
        };
        let id = id.clone();
        if !self.clipboard.remove(&id) {
            return false;
        }
        self.host.clipboard_command(ClipboardCommand::Persist);
        self.notice = Some(Notice::success("Removed clipboard entry"));
        self.recompute(false);
        tx.scroll_into_view(format!("row-{}", self.selected));
        true
    }

    // ---- Catalog / config reloads (expanded in the catalogs stage) ---------------------------

    fn reload_commands_if_changed(&mut self) {
        // Implemented with the configuration loader; this hook keeps open-time reload visible.
        crate::config::reload_commands_if_changed(self);
    }

    pub fn reload_catalog(&mut self, tx: &mut Tx) {
        let result = crate::config::load_commands_from_paths(&self.paths);
        self.catalog.commands = result.commands;
        self.catalog.issues = result.issues;
        self.commands_mtime = result.mtime;
        self.apps_loading = true;
        self.host.refresh_apps();
        self.notice = Some(Notice::success("Reloaded commands; rescanning apps…"));
        self.recompute(false);
        tx.focus("query", false);
    }

    pub fn finish_app_scan(&mut self, apps: Vec<AppEntry>, issues: Vec<String>) {
        self.catalog.apps = apps;
        self.catalog.scan_issues = issues;
        self.catalog.apps_loaded = true;
        self.apps_loading = false;
        self.recompute(false);
    }

    /// Start the background Start Menu index if it has not been loaded yet.
    pub fn start_initial_index(&mut self) {
        if !self.catalog.apps_loaded {
            self.apps_loading = true;
            self.host.refresh_apps();
        }
    }

    /// Issues shown in the persistent warning banner(s).
    pub fn persistent_issues(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(warning) = &self.startup_warning {
            out.push(warning.clone());
        }
        out.extend(self.config_issues.iter().cloned());
        out.extend(self.catalog.all_issues().cloned());
        out
    }
}

/// `App::on_close` hook for OS-initiated window close.
pub fn on_window_closed(s: &mut AppState, _tx: &mut Tx) {
    s.handle_window_closed();
}

/// App-level key fallback used when focus is not in the query field and no modal is active.
pub fn handle_app_key(s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
    if ev.key == rune::Key::Escape && s.visible && s.modal == Modal::None {
        s.hide(tx);
        true
    } else {
        false
    }
}
