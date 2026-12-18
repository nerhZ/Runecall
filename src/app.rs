//! Application state, keyboard-driven transitions, and action dispatch.
//!
//! Views are pure functions of this state. Host calls are funneled through [`UiHost`] so tests
//! and headless runs use the exact same logic against recorded fakes.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use rune::{Key, KeyEvent, Pixels, TextEdit, Tx};

use crate::clipboard::ClipboardStore;
use crate::model::{
    Action, AppEntry, BuiltinAction, Catalog, ClipEntry, FileEntry, LaunchTarget, LocalPrefs,
    Modal, Notice, PanelAction, ResultRow, RowKind, Scope, Section, Settings, SubView, WindowEntry,
};
use crate::platform::{ClipboardCommand, IconRequest, UiHost};
use crate::search::worker::{SearchRequest, SearchService};
use crate::search::{MAX_ROWS, SearchOptions, SearchOutput, SearchSnapshot, search_snapshot};
use crate::usage::Usage;

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Current local date/time strings used by snippet placeholders.
pub fn local_date_time() -> (String, String) {
    let now = chrono::Local::now();
    (
        now.format("%Y-%m-%d").to_string(),
        now.format("%H:%M").to_string(),
    )
}

/// File-system locations the UI may need for built-in commands or persistence.
#[derive(Clone, Debug, Default)]
pub struct StatePaths {
    pub settings: Option<PathBuf>,
    pub commands: Option<PathBuf>,
    pub config_dir: Option<PathBuf>,
    pub usage: Option<PathBuf>,
    pub clipboard: Option<PathBuf>,
    pub state: Option<PathBuf>,
    pub clipboard_images: Option<PathBuf>,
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
    pub settings: Settings,
    pub local: LocalPrefs,
    pub search_service: Option<SearchService>,
    pub icons: HashMap<String, Pixels>,
}

/// One row of the rendered list: a muted section header or a selectable result row index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListEntry {
    Header { section: Section },
    Row(usize),
}

/// One layer of the Escape unwind chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EscLayer {
    Modal,
    ActionPanel,
    SubView,
    Scope,
    Query,
    Hide,
    None,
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
    pub entries: Vec<ListEntry>,
    pub show_sections: bool,
    pub calc_error: Option<String>,
    pub modal: Modal,
    pub notice: Option<Notice>,

    // Overlays.
    pub panel_open: bool,
    pub panel_selected: usize,
    pub panel_actions: Vec<PanelAction>,
    pub subview: Option<SubView>,

    // Scroll metrics reported by Rune scroll viewports (points).
    pub list_scroll_offset: f32,
    pub list_scroll_max: f32,
    pub list_scroll_viewport: f32,
    pub list_scroll_measured: bool,
    pub preview_scroll_offset: f32,
    pub preview_scroll_max: f32,
    pub preview_scroll_measured: bool,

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
    pub settings: Settings,
    pub local: LocalPrefs,
    pub commands_mtime: Option<std::time::SystemTime>,
    /// Extracted icon pixels keyed by app id or icon key. Monogram fallback is used on a miss.
    pub icons: HashMap<String, Pixels>,
    /// Opt-in background-built file index (searched only through `f ` / `file `).
    pub files: Vec<FileEntry>,
    pub files_loading: bool,
    pub file_issues: Vec<String>,
    /// Guards preventing writes over unreadable/newer-version JSON files loaded at startup.
    pub local_writable: bool,
    pub usage_writable: bool,

    // Search worker / snapshot cache.
    search_service: Option<SearchService>,
    search_generation: u64,
    pub search_pending: bool,
    search_snapshot: Option<Arc<SearchSnapshot>>,
    snapshot_dirty: bool,
    pending_reset: bool,
    pending_selection: Option<String>,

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
            settings,
            local,
            search_service,
            icons,
        } = init;
        paused_signal.store(paused, Ordering::SeqCst);
        visible_signal.store(false, Ordering::Release);
        clipboard.set_pinned(&local.pinned);
        let mut query = TextEdit::new("");
        query.focused = true;
        let apps_loading = !catalog.apps_loaded;
        let clipboard_count = clipboard.len();
        let hotkey = settings.hotkey.clone();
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
            entries: Vec::new(),
            show_sections: false,
            calc_error: None,
            modal: Modal::None,
            notice: None,
            panel_open: false,
            panel_selected: 0,
            panel_actions: Vec::new(),
            subview: None,
            list_scroll_offset: 0.0,
            list_scroll_max: 0.0,
            list_scroll_viewport: 0.0,
            list_scroll_measured: false,
            preview_scroll_offset: 0.0,
            preview_scroll_max: 0.0,
            preview_scroll_measured: false,
            catalog,
            config_issues,
            windows: Vec::new(),
            window_count: 0,
            clipboard_count,
            apps_loading,
            paused,
            usage,
            paths,
            hotkey,
            settings,
            local,
            commands_mtime: None,
            icons,
            files: Vec::new(),
            files_loading: false,
            file_issues: Vec::new(),
            local_writable: true,
            usage_writable: true,
            search_service,
            search_generation: 0,
            search_pending: false,
            search_snapshot: None,
            snapshot_dirty: true,
            pending_reset: true,
            pending_selection: None,
            freeze_clock: false,
            now: now_unix(),
        }
    }

    pub fn refresh_clock(&mut self) {
        if !self.freeze_clock {
            let now = now_unix();
            if now != self.now {
                self.now = now;
                self.invalidate_snapshot();
            }
        }
    }

    /// Mark cached search input stale after any catalog/runtime/prefs change.
    /// Record the main list viewport's scroll range, updating state only when it actually moved.
    pub fn update_list_scroll(&mut self, offset: f32, max: f32, viewport: f32) {
        let max = max.max(0.0);
        let viewport = viewport.max(0.0);
        let offset = offset.clamp(0.0, max);
        if !self.list_scroll_measured
            || (self.list_scroll_max - max).abs() > 0.25
            || (self.list_scroll_viewport - viewport).abs() > 0.25
            || (self.list_scroll_offset - offset).abs() > 0.25
        {
            self.list_scroll_max = max;
            self.list_scroll_viewport = viewport;
            self.list_scroll_offset = offset;
            self.list_scroll_measured = true;
        }
    }

    /// Record the clipboard preview body's scroll range.
    pub fn update_preview_scroll(&mut self, offset: f32, max: f32) {
        let max = max.max(0.0);
        let offset = offset.clamp(0.0, max);
        if !self.preview_scroll_measured
            || (self.preview_scroll_max - max).abs() > 0.25
            || (self.preview_scroll_offset - offset).abs() > 0.25
        {
            self.preview_scroll_max = max;
            self.preview_scroll_offset = offset;
            self.preview_scroll_measured = true;
        }
    }

    pub fn reset_list_scroll(&mut self) {
        self.list_scroll_offset = 0.0;
        self.list_scroll_max = 0.0;
        self.list_scroll_viewport = 0.0;
        self.list_scroll_measured = false;
    }

    pub fn reset_preview_scroll(&mut self) {
        self.preview_scroll_offset = 0.0;
        self.preview_scroll_max = 0.0;
        self.preview_scroll_measured = false;
    }

    pub fn invalidate_snapshot(&mut self) {
        self.snapshot_dirty = true;
    }

    fn search_options(&self) -> SearchOptions {
        SearchOptions {
            include_noise: self.settings.include_start_menu_noise,
            web_fallback: self.settings.web_fallback,
            run_command_fallback: self.settings.run_command_fallback,
        }
    }

    fn build_snapshot(&mut self) -> Arc<SearchSnapshot> {
        if !self.snapshot_dirty
            && let Some(snapshot) = &self.search_snapshot
        {
            return Arc::clone(snapshot);
        }
        let clips = self.clipboard.read().entries.clone();
        let snapshot = Arc::new(SearchSnapshot {
            catalog: self.catalog.clone(),
            windows: self.windows.clone(),
            clipboard: clips,
            usage: self.usage.clone(),
            paused: self.paused,
            now: self.now,
            max_rows: MAX_ROWS,
            pinned: self.local.pinned.clone(),
            hidden: self.local.hidden.clone(),
            options: self.search_options(),
            files: self.files.clone(),
        });
        self.search_snapshot = Some(Arc::clone(&snapshot));
        self.snapshot_dirty = false;
        snapshot
    }

    /// Prepare state for a fresh summon: clear the query, reset overlays, reload runtime
    /// snapshots, and focus the search field when shown.
    pub fn prepare_for_open(&mut self, tx: &mut Tx) {
        self.refresh_clock();
        self.visible = true;
        self.entered = false;
        self.focused_once = false;
        self.visible_signal.store(true, Ordering::Release);
        self.query = TextEdit::new("");
        self.query.focused = true;
        self.scope = Scope::All;
        self.selected = 0;
        self.modal = Modal::None;
        self.notice = None;
        self.panel_open = false;
        self.panel_selected = 0;
        self.subview = None;
        self.calc_error = None;
        self.reset_list_scroll();
        self.reset_preview_scroll();
        self.reload_commands_if_changed();
        self.windows = self.host.list_windows();
        // Ensure newly opened windows get icons extracted if missing from cache.
        if self.windows.iter().any(|w| {
            w.icon_key
                .as_ref()
                .is_some_and(|key| !self.icons.contains_key(key))
        }) {
            self.request_icons();
        }
        // Enforce retention on each summon; pinned entries are exempt.
        self.clipboard.set_pinned(&self.local.pinned);
        let before_prune = self.clipboard.len();
        self.clipboard.prune_with_pins(self.now, &self.local.pinned);
        if self.clipboard.len() != before_prune {
            self.host.clipboard_command(ClipboardCommand::Persist);
        }
        self.ensure_clip_images_loaded();
        self.invalidate_snapshot();
        self.refresh_runtime_counts();
        // Summon is latency-sensitive: compute the initial state synchronously, then switch to
        // the background worker for typing. Bump generation so any in-flight worker result from
        // before hide/reopen is discarded.
        self.recompute_sync(true);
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
        self.search_generation = self.search_generation.wrapping_add(1);
        self.search_pending = false;
        self.modal = Modal::None;
        self.notice = None;
        self.panel_open = false;
        self.subview = None;
        self.reset_list_scroll();
        self.reset_preview_scroll();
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
        self.panel_open = false;
        self.subview = None;
        self.reset_list_scroll();
        self.reset_preview_scroll();
        self.search_generation = self.search_generation.wrapping_add(1);
        self.search_pending = false;
        self.visible_signal.store(false, Ordering::Release);
    }

    pub fn refresh_runtime_counts(&mut self) {
        self.window_count = self.windows.len();
        self.clipboard_count = self.clipboard.len();
    }

    // ---- Search -----------------------------------------------------------------------------

    /// Recompute results. Uses the background worker when one is attached; otherwise immediate.
    pub fn recompute(&mut self, reset_selection: bool) {
        if self.search_service.is_some() && !self.visible {
            // Hidden state does not need result rows until the next summon, which computes sync.
            self.pending_reset = reset_selection;
            return;
        }
        self.invalidate_snapshot();
        if self.search_service.is_none() {
            self.recompute_sync(reset_selection);
            return;
        }
        self.request_async(reset_selection);
    }

    fn recompute_sync(&mut self, reset_selection: bool) {
        self.search_generation = self.search_generation.wrapping_add(1);
        self.search_pending = false;
        let snapshot = self.build_snapshot();
        let output = search_snapshot(&snapshot, &self.query.text, self.scope);
        self.apply_search_output(output, reset_selection, true, &snapshot);
    }

    fn request_async(&mut self, reset_selection: bool) {
        let snapshot = self.build_snapshot();
        let preserve_reset = reset_selection || (self.search_pending && self.pending_reset);
        let previous_id = if preserve_reset {
            None
        } else {
            self.pending_selection
                .clone()
                .or_else(|| self.results.get(self.selected).map(|row| row.id.clone()))
        };
        self.search_generation = self.search_generation.wrapping_add(1);
        let generation = self.search_generation;
        self.pending_reset = preserve_reset;
        self.pending_selection = previous_id;
        if preserve_reset {
            self.selected = 0;
        }
        self.search_pending = true;
        if let Some(service) = &self.search_service {
            service.request(SearchRequest {
                generation,
                snapshot,
                query: self.query.text.clone(),
                scope: self.scope,
            });
        }
    }

    /// Called on the UI thread when the search worker finishes a generation.
    pub fn finish_search(
        &mut self,
        generation: u64,
        output: SearchOutput,
        snapshot: Arc<SearchSnapshot>,
    ) {
        if generation != self.search_generation {
            return; // stale result
        }
        let reset = self.pending_reset;
        self.apply_search_output(output, reset, true, &snapshot);
    }

    fn apply_search_output(
        &mut self,
        output: SearchOutput,
        reset_selection: bool,
        from_snapshot: bool,
        snapshot: &Arc<SearchSnapshot>,
    ) {
        let keep_id = if reset_selection {
            None
        } else {
            self.pending_selection.take()
        };
        if from_snapshot {
            // The output matches this snapshot; if the cache is still marked dirty, keep it for
            // the next request only when nothing changed in between.
            if self.snapshot_dirty && self.search_snapshot.is_some() {
                // Leave dirty flag untouched: a newer state change requires a fresh snapshot.
            } else {
                self.search_snapshot = Some(Arc::clone(snapshot));
            }
        }
        self.search_pending = false;
        self.results = output.rows;
        self.calc_error = output.calc_error;
        self.rebuild_entries();
        self.clipboard_count = self.clipboard.len();
        self.window_count = self.windows.len();
        self.selected = if reset_selection {
            0
        } else {
            keep_id
                .and_then(|id| self.results.iter().position(|row| row.id == id))
                .unwrap_or(self.selected)
        };
        if self.selected >= self.results.len() {
            self.selected = self.results.len().saturating_sub(1);
        }
        self.refresh_panel_actions();
        if self.panel_open && self.panel_actions.is_empty() {
            self.panel_open = false;
        }
    }

    fn rebuild_entries(&mut self) {
        self.entries.clear();
        self.show_sections = self.scope == Scope::All
            && !self.results.is_empty()
            && !(self.results.len() == 1 && self.results[0].section == Section::Top)
            && self.subview.is_none();
        let mut last: Option<Section> = None;
        for (row_index, row) in self.results.iter().enumerate() {
            if self.show_sections && last != Some(row.section) {
                self.entries.push(ListEntry::Header {
                    section: row.section,
                });
                last = Some(row.section);
            }
            self.entries.push(ListEntry::Row(row_index));
        }
    }

    /// Key for the virtualized row element that holds `row_index`, used with `scroll_into_view`.
    pub fn anchor_key(&self, row_index: usize) -> String {
        self.entries
            .iter()
            .position(|entry| *entry == ListEntry::Row(row_index))
            .map(|i| format!("list-{i}"))
            .unwrap_or_else(|| format!("list-{row_index}"))
    }

    pub fn on_query_changed(&mut self, tx: &mut Tx) {
        self.notice = None;
        self.panel_open = false;
        self.subview = None;
        self.reset_list_scroll();
        self.reset_preview_scroll();
        self.recompute(true);
        tx.scroll_to_instant("results-scroll", 0.0, 0.0);
    }

    pub fn selected_row(&self) -> Option<&ResultRow> {
        self.results.get(self.selected)
    }

    fn previous_row_id(&self) -> Option<String> {
        self.results.get(self.selected).map(|row| row.id.clone())
    }

    fn select_preserving_id(&mut self, previous_id: Option<String>) {
        if let Some(id) = previous_id
            && let Some(pos) = self.results.iter().position(|row| row.id == id)
        {
            self.selected = pos;
        }
        if self.selected >= self.results.len() {
            self.selected = self.results.len().saturating_sub(1);
        }
        self.rebuild_entries();
        self.refresh_panel_actions();
        if self.panel_open && self.panel_actions.is_empty() {
            self.panel_open = false;
        }
    }

    pub fn hover_index(&mut self, index: usize) {
        if !self.modal.is_open()
            && self.subview.is_none()
            && !self.panel_open
            && index < self.results.len()
            && self.selected != index
        {
            self.selected = index;
            self.reset_preview_scroll();
            self.refresh_panel_actions();
        }
    }

    pub fn hover_panel(&mut self, index: usize) {
        if self.panel_open && index < self.panel_actions.len() && self.panel_selected != index {
            self.panel_selected = index;
        }
    }

    pub fn move_selection(&mut self, delta: isize, tx: &mut Tx) {
        if self.subview.is_some() || self.modal.is_open() {
            return;
        }
        if self.panel_open {
            self.move_panel(delta);
            return;
        }
        let len = self.results.len();
        if len == 0 {
            return;
        }
        let next = (self.selected as isize + delta).rem_euclid(len as isize) as usize;
        self.selected = next;
        self.reset_preview_scroll();
        self.refresh_panel_actions();
        tx.scroll_into_view(self.anchor_key(next));
    }

    pub fn set_scope(&mut self, scope: Scope, tx: &mut Tx) {
        self.panel_open = false;
        self.subview = None;
        if self.scope == scope {
            self.rebuild_entries();
            tx.focus("query", false);
            return;
        }
        self.scope = scope;
        self.selected = 0;
        self.notice = None;
        self.reset_list_scroll();
        self.reset_preview_scroll();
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

    pub fn delete_selected_clip(&mut self, tx: &mut Tx) -> bool {
        if self.scope != Scope::Clipboard || self.panel_open || self.subview.is_some() {
            return false;
        }
        let Some(row) = self.results.get(self.selected) else {
            return false;
        };
        let id = match &row.action {
            Action::PasteClipboard { id, .. } => id.clone(),
            _ => return false,
        };
        if !self.clipboard.remove(&id) {
            return false;
        }
        self.evict_clip_icon(&id);
        self.panel_open = false;
        self.reset_list_scroll();
        self.host.clipboard_command(ClipboardCommand::Persist);
        self.notice = Some(Notice::success("Removed clipboard entry"));
        self.invalidate_snapshot();
        self.recompute(false);
        tx.scroll_into_view(self.anchor_key(self.selected));
        tx.focus("query", false);
        true
    }

    fn evict_clip_icon(&mut self, id: &str) {
        self.icons.remove(&format!("clipimage:{id}"));
    }

    fn evict_all_clip_icons(&mut self) {
        self.icons.retain(|key, _| !key.starts_with("clipimage:"));
    }

    // ---- Escape unwind chain -----------------------------------------------------------------

    /// One layer of the Escape unwind chain, in priority order.
    pub fn esc_layer(&self) -> EscLayer {
        if self.modal.is_open() {
            EscLayer::Modal
        } else if self.panel_open {
            EscLayer::ActionPanel
        } else if self.subview.is_some() {
            EscLayer::SubView
        } else if self.scope != Scope::All {
            EscLayer::Scope
        } else if !self.query.text.is_empty() {
            EscLayer::Query
        } else if self.visible {
            EscLayer::Hide
        } else {
            EscLayer::None
        }
    }

    /// Unwind exactly one layer. Returns the layer that was dismissed.
    pub fn handle_escape(&mut self, tx: &mut Tx) -> EscLayer {
        let layer = self.esc_layer();
        match layer {
            EscLayer::Modal => self.cancel_modal(tx),
            EscLayer::ActionPanel => self.close_panel(tx),
            EscLayer::SubView => self.close_subview(tx),
            EscLayer::Scope => self.set_scope(Scope::All, tx),
            EscLayer::Query => self.clear_query(tx),
            EscLayer::Hide => self.hide(tx),
            EscLayer::None => {}
        }
        layer
    }

    pub fn clear_query(&mut self, tx: &mut Tx) {
        self.query = TextEdit::new("");
        self.query.focused = true;
        self.notice = None;
        self.panel_open = false;
        self.reset_list_scroll();
        self.reset_preview_scroll();
        self.recompute(true);
        tx.scroll_to_instant("results-scroll", 0.0, 0.0);
        tx.focus("query", false);
    }

    // ---- Action Panel ------------------------------------------------------------------------

    pub fn open_panel(&mut self, tx: &mut Tx) -> bool {
        if self.modal.is_open() || self.subview.is_some() || self.selected_row().is_none() {
            return false;
        }
        self.refresh_panel_actions();
        if self.panel_actions.is_empty() {
            return false;
        }
        self.panel_open = true;
        self.panel_selected = 0;
        self.notice = None;
        tx.focus("query", false);
        true
    }

    pub fn close_panel(&mut self, tx: &mut Tx) {
        self.panel_open = false;
        self.panel_selected = 0;
        tx.focus("query", false);
    }

    fn refresh_panel_actions(&mut self) {
        let actions = self
            .selected_row()
            .map(|row| self.panel_actions_for(row))
            .unwrap_or_default();
        self.panel_actions = actions;
        if self.panel_selected >= self.panel_actions.len() {
            self.panel_selected = 0;
        }
    }

    fn panel_actions_for(&self, row: &ResultRow) -> Vec<PanelAction> {
        let mut out = vec![PanelAction::Primary];
        match &row.action {
            Action::Launch { target, .. } => {
                if matches!(
                    target,
                    LaunchTarget::Shortcut(_)
                        | LaunchTarget::App { .. }
                        | LaunchTarget::PackagedApp { .. }
                ) {
                    out.push(PanelAction::RunAsAdmin);
                }
                if target.physical_path().is_some() {
                    out.push(PanelAction::OpenFileLocation);
                    out.push(PanelAction::CopyPath);
                } else if matches!(target, LaunchTarget::Url(_)) {
                    out.push(PanelAction::CopyPath);
                }
                out.push(PanelAction::TogglePin);
                out.push(PanelAction::ToggleHidden);
            }
            Action::FocusWindow { pid, .. } => {
                if *pid != 0 {
                    out.push(PanelAction::KillProcess);
                }
                out.push(PanelAction::CopyPath);
                out.push(PanelAction::TogglePin);
                out.push(PanelAction::ToggleHidden);
            }
            Action::PasteClipboard { .. } => {
                let is_image = self
                    .find_clip_by_text_or_id(&row.id)
                    .is_some_and(|clip| clip.kind == crate::model::ClipKind::Image);
                if !is_image {
                    out.push(PanelAction::CopyOnly);
                    out.push(PanelAction::PastePlainText);
                } else {
                    out.push(PanelAction::CopyImage);
                }
                out.push(PanelAction::TogglePin);
                out.push(PanelAction::ToggleHidden);
                out.push(PanelAction::DeleteClipboard);
            }
            Action::PasteSnippet { .. } => {
                out.push(PanelAction::CopyOnly);
                out.push(PanelAction::TogglePin);
                out.push(PanelAction::ToggleHidden);
            }
            Action::CopyCalculator { .. } => {}
            Action::OpenFile { .. } => {
                out.push(PanelAction::OpenFileLocation);
                out.push(PanelAction::OpenFolder);
                out.push(PanelAction::OpenInTerminal);
                out.push(PanelAction::CopyPath);
                out.push(PanelAction::TogglePin);
                out.push(PanelAction::ToggleHidden);
            }
            Action::Builtin(_) | Action::SearchWeb { .. } | Action::RunCommand { .. } => {}
        }
        out
    }

    fn find_clip_by_text_or_id(&self, id: &str) -> Option<ClipEntry> {
        self.clipboard
            .read()
            .entries
            .iter()
            .find(|c| c.id == id)
            .cloned()
    }

    pub fn panel_label(&self, action: PanelAction) -> String {
        let Some(row) = self.selected_row() else {
            return action.label().to_owned();
        };
        match action {
            PanelAction::Primary => row.enter_hint().to_owned(),
            PanelAction::TogglePin => {
                if self.local.is_pinned(&row.id) {
                    "Unpin".to_owned()
                } else {
                    "Pin".to_owned()
                }
            }
            PanelAction::ToggleHidden => {
                if self.local.is_hidden(&row.id) {
                    "Unhide from Results".to_owned()
                } else {
                    "Hide from Results".to_owned()
                }
            }
            PanelAction::CopyPath => match &row.action {
                Action::Launch {
                    target: LaunchTarget::Url(_),
                    ..
                } => "Copy URL".to_owned(),
                Action::FocusWindow { .. } => "Copy Window Title".to_owned(),
                _ => "Copy Path".to_owned(),
            },
            PanelAction::CopyOnly => match row.kind {
                RowKind::Clipboard => "Copy".to_owned(),
                RowKind::Snippet => "Copy Snippet".to_owned(),
                RowKind::Calculator => "Copy Result".to_owned(),
                _ => "Copy".to_owned(),
            },
            PanelAction::PastePlainText => "Paste as Plain Text".to_owned(),
            PanelAction::KillProcess => "Kill Process…".to_owned(),
            PanelAction::OpenFileLocation => "Open File Location".to_owned(),
            PanelAction::OpenFolder => "Open Folder".to_owned(),
            PanelAction::OpenInTerminal => "Open in Terminal".to_owned(),
            PanelAction::RunAsAdmin => "Run as Administrator".to_owned(),
            _ => action.label().to_owned(),
        }
    }

    pub fn move_panel(&mut self, delta: isize) {
        let len = self.panel_actions.len();
        if len == 0 {
            return;
        }
        self.panel_selected =
            (self.panel_selected as isize + delta).rem_euclid(len as isize) as usize;
    }

    pub fn activate_panel_index(&mut self, index: usize, tx: &mut Tx) {
        if index >= self.panel_actions.len() {
            return;
        }
        self.panel_selected = index;
        self.activate_panel(tx);
    }

    pub fn activate_panel(&mut self, tx: &mut Tx) {
        let Some(action) = self.panel_actions.get(self.panel_selected).copied() else {
            return;
        };
        self.run_panel_action(action, tx);
    }

    fn run_panel_action(&mut self, action: PanelAction, tx: &mut Tx) {
        let Some(row) = self.selected_row().cloned() else {
            return;
        };
        let id = row.id.clone();
        match action {
            PanelAction::Primary => {
                self.panel_open = false;
                self.run_action(row.id, row.action, tx);
            }
            PanelAction::TogglePin => {
                let pinned = self.local.toggle_pin(&id);
                if pinned {
                    self.local.hidden.retain(|h| h != &id);
                }
                self.clipboard.set_pinned(&self.local.pinned);
                self.persist_local();
                self.panel_open = false;
                self.invalidate_snapshot();
                self.reset_list_scroll();
                self.recompute(false);
                if self.search_service.is_none() {
                    self.select_preserving_id(Some(id));
                } else {
                    self.pending_selection = Some(id);
                }
                tx.focus("query", false);
                self.notice = Some(Notice::info(if pinned {
                    "Pinned to the top"
                } else {
                    "Unpinned"
                }));
            }
            PanelAction::ToggleHidden => {
                let hidden = self.local.toggle_hidden(&id);
                if hidden {
                    self.local.pinned.retain(|p| p != &id);
                }
                self.clipboard.set_pinned(&self.local.pinned);
                self.persist_local();
                self.panel_open = false;
                self.reset_list_scroll();
                self.invalidate_snapshot();
                if hidden {
                    self.recompute(true);
                    tx.scroll_to_instant("results-scroll", 0.0, 0.0);
                    self.notice = Some(Notice::info(
                        "Hidden from results — manage in Settings & Diagnostics",
                    ));
                } else {
                    self.recompute(false);
                    if self.search_service.is_none() {
                        self.select_preserving_id(Some(id));
                    } else {
                        self.pending_selection = Some(id);
                    }
                    self.notice = Some(Notice::info("Visible in results again"));
                }
                tx.focus("query", false);
            }
            PanelAction::DeleteClipboard => {
                if let Action::PasteClipboard { id: clip_id, .. } = &row.action
                    && self.clipboard.remove(clip_id)
                {
                    self.evict_clip_icon(clip_id);
                    self.reset_list_scroll();
                    self.host.clipboard_command(ClipboardCommand::Persist);
                    self.panel_open = false;
                    self.notice = Some(Notice::success("Removed clipboard entry"));
                    self.invalidate_snapshot();
                    self.recompute(false);
                    tx.focus("query", false);
                }
            }
            PanelAction::KillProcess => {
                let Action::FocusWindow { pid, title, .. } = &row.action else {
                    return;
                };
                let name = row.app.clone().unwrap_or_else(|| title.clone());
                self.panel_open = false;
                self.modal = Modal::KillProcess { pid: *pid, name };
                self.notice = None;
                tx.focus_when_shown("modal-cancel", true);
            }
            PanelAction::CopyOnly => {
                self.panel_open = false;
                match &row.action {
                    Action::PasteClipboard { id, text } => {
                        let id = id.clone();
                        let text = text.clone();
                        self.copy_clipboard_item(&id, &text, "Copied", tx);
                    }
                    Action::PasteSnippet { text, .. } => {
                        let (expanded, _) = self.expand_snippet(text);
                        self.copy_with_hud(&expanded, "Copied snippet", tx);
                    }
                    Action::CopyCalculator { value, .. } => {
                        let value = value.clone();
                        self.copy_with_hud(&value, "Copied result", tx);
                    }
                    _ => {}
                }
            }
            PanelAction::PastePlainText => {
                self.panel_open = false;
                match &row.action {
                    Action::PasteClipboard { id, text } => {
                        let id = id.clone();
                        let text = text.clone();
                        self.paste_clipboard_item(&id, &text, 0, tx);
                    }
                    Action::PasteSnippet { text, .. } => {
                        let text = text.clone();
                        self.run_action(
                            row.id,
                            Action::PasteSnippet {
                                id,
                                name: String::new(),
                                text,
                            },
                            tx,
                        );
                    }
                    _ => {}
                }
            }
            PanelAction::RunAsAdmin => {
                let Action::Launch { target, .. } = &row.action else {
                    return;
                };
                let target = target.clone();
                self.panel_open = false;
                self.record_usage(&id);
                self.hide(tx);
                if let Err(err) = self.host.launch_admin(&target) {
                    self.reopen_with_error(format!("Could not run as administrator: {err}"), tx);
                }
            }
            PanelAction::OpenFileLocation => {
                let Some(path) = self.context_path(&row) else {
                    self.notice = Some(Notice::error("No file location for this item"));
                    return;
                };
                self.panel_open = false;
                match self.host.reveal_path(&path) {
                    Ok(()) => self.hide(tx),
                    Err(err) => {
                        self.notice =
                            Some(Notice::error(format!("Could not open location: {err}")));
                    }
                }
            }
            PanelAction::OpenFolder => {
                let Some(path) = self.context_path(&row) else {
                    self.notice = Some(Notice::error("No folder for this item"));
                    return;
                };
                let folder = path
                    .parent()
                    .map(PathBuf::from)
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or(path);
                self.panel_open = false;
                match self.host.open_folder(&folder) {
                    Ok(()) => self.hide(tx),
                    Err(err) => {
                        self.notice = Some(Notice::error(format!("Could not open folder: {err}")));
                    }
                }
            }
            PanelAction::OpenInTerminal => {
                let Some(path) = self.context_path(&row) else {
                    self.notice = Some(Notice::error("No folder for this item"));
                    return;
                };
                let folder = if path.is_dir() {
                    path
                } else {
                    path.parent().map(PathBuf::from).unwrap_or(path)
                };
                self.panel_open = false;
                match self.host.open_terminal(&folder) {
                    Ok(()) => self.hide(tx),
                    Err(err) => {
                        self.notice =
                            Some(Notice::error(format!("Could not open terminal: {err}")));
                    }
                }
            }
            PanelAction::CopyPath => {
                self.panel_open = false;
                let (text, hud) = match &row.action {
                    Action::Launch {
                        target: LaunchTarget::Url(url),
                        ..
                    } => (url.clone(), "Copied URL"),
                    Action::FocusWindow { title, .. } => (title.clone(), "Copied window title"),
                    _ => match self.context_path(&row) {
                        Some(path) => (path.display().to_string(), "Copied path"),
                        None => {
                            self.notice = Some(Notice::error("No path for this item"));
                            return;
                        }
                    },
                };
                self.copy_with_hud(&text, hud, tx);
            }
            PanelAction::CopyImage => {
                self.panel_open = false;
                let Some(clip) = self.find_clip_by_text_or_id(&id) else {
                    return;
                };
                let Some(file) = clip.image_file.as_deref() else {
                    return;
                };
                if !crate::clipboard::is_safe_image_filename(file) {
                    self.notice = Some(Notice::error("Clipboard image file is unavailable"));
                    return;
                }
                let Some(dir) = self.paths.clipboard_images.clone() else {
                    self.notice = Some(Notice::error("Clipboard image folder is unavailable"));
                    return;
                };
                match self.host.copy_image(&dir.join(file)) {
                    Ok(()) => {
                        self.clipboard.promote(&id, self.now);
                        self.host.clipboard_command(ClipboardCommand::Persist);
                        self.invalidate_snapshot();
                        self.hide(tx);
                        self.host.show_hud("Copied image", "");
                    }
                    Err(err) => {
                        self.notice = Some(Notice::error(format!("Could not copy image: {err}")));
                    }
                }
            }
        }
    }

    fn context_path(&self, row: &ResultRow) -> Option<PathBuf> {
        match &row.action {
            Action::Launch { target, .. } => target.physical_path().cloned(),
            Action::OpenFile { path } => Some(path.clone()),
            Action::PasteClipboard { id, .. } => {
                let clip = self
                    .clipboard
                    .read()
                    .entries
                    .iter()
                    .find(|c| &c.id == id)
                    .cloned();
                let clip = clip?;
                let file = clip.image_file?;
                if !crate::clipboard::is_safe_image_filename(&file) {
                    return None;
                }
                self.paths.clipboard_images.as_ref().map(|d| d.join(file))
            }
            _ => None,
        }
    }

    // ---- Activation / actions ----------------------------------------------------------------

    pub fn activate_index(&mut self, index: usize, tx: &mut Tx) {
        if self.modal.is_open() || self.subview.is_some() || index >= self.results.len() {
            return;
        }
        self.selected = index;
        self.panel_open = false;
        self.activate_selected(tx);
    }

    pub fn activate_selected(&mut self, tx: &mut Tx) {
        if self.modal.is_open() || self.subview.is_some() {
            return;
        }
        if self.panel_open {
            self.activate_panel(tx);
            return;
        }
        let Some(row) = self.results.get(self.selected).cloned() else {
            return;
        };
        self.run_action(row.id, row.action, tx);
    }

    /// Called by the query field's submit handler (Enter).
    pub fn submit(&mut self, tx: &mut Tx) {
        if self.modal.is_open() {
            return;
        }
        if self.subview.is_some() {
            self.subview_submit(tx);
            return;
        }
        if self.panel_open {
            self.activate_panel(tx);
        } else {
            self.activate_selected(tx);
        }
    }

    /// `Ctrl+Enter`: copy-only for clipboard items (never paste).
    pub fn ctrl_enter_selected(&mut self, tx: &mut Tx) -> bool {
        if self.panel_open || self.subview.is_some() || self.modal.is_open() {
            return false;
        }
        let Some(row) = self.selected_row().cloned() else {
            return false;
        };
        match row.action {
            Action::PasteClipboard { id, text } => {
                self.copy_clipboard_item(&id, &text, "Copied", tx);
                true
            }
            Action::PasteSnippet { text, .. } => {
                let (expanded, _) = self.expand_snippet(&text);
                self.copy_with_hud(&expanded, "Copied snippet", tx);
                true
            }
            Action::CopyCalculator { value, .. } => {
                self.copy_with_hud(&value, "Copied result", tx);
                true
            }
            _ => false,
        }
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
            Action::OpenFile { path } => {
                self.record_usage(&row_id);
                self.hide(tx);
                if let Err(err) = self.host.open_path(&path) {
                    self.reopen_with_error(format!("Could not open file: {err}"), tx);
                }
            }
            Action::FocusWindow { hwnd, .. } => {
                self.hide(tx);
                if let Err(err) = self.host.focus_window(hwnd) {
                    self.reopen_with_error(format!("Could not switch window: {err}"), tx);
                }
            }
            Action::PasteClipboard { id, text } => {
                self.paste_clipboard_item(&id, &text, 0, tx);
            }
            Action::CopyCalculator { value, .. } => {
                self.copy_with_hud(&value, "Copied result", tx);
            }
            Action::PasteSnippet { text, .. } => {
                let (expanded, cursor_left) = self.expand_snippet(&text);
                match self.host.copy_text(&expanded) {
                    Ok(()) => {
                        self.hide(tx);
                        match self.host.paste_text(&expanded, cursor_left) {
                            Ok(()) => self
                                .host
                                .show_hud("Pasted snippet", preview_line(&expanded, 60).as_str()),
                            Err(err) => {
                                self.host.show_hud("Copied — couldn't paste here", &err);
                            }
                        }
                    }
                    Err(err) => {
                        self.notice = Some(Notice::error(format!("Could not copy: {err}")));
                    }
                }
            }
            Action::SearchWeb { query } => {
                let url = format!(
                    "https://duckduckgo.com/?q={}",
                    crate::search::url::encode_component(&query)
                );
                self.hide(tx);
                if let Err(err) = self.host.launch(&LaunchTarget::Url(url)) {
                    self.reopen_with_error(format!("Could not open browser: {err}"), tx);
                }
            }
            Action::RunCommand { command } => {
                self.record_usage(&row_id);
                self.hide(tx);
                let target = LaunchTarget::Script {
                    program: "cmd.exe".into(),
                    args: vec!["/C".into(), command],
                    cwd: None,
                };
                if let Err(err) = self.host.launch(&target) {
                    self.reopen_with_error(format!("Could not run command: {err}"), tx);
                }
            }
            Action::Builtin(action) => self.run_builtin(action, tx),
        }
    }

    fn copy_with_hud(&mut self, text: &str, hud_title: &str, tx: &mut Tx) {
        match self.host.copy_text(text) {
            Ok(()) => {
                self.hide(tx);
                self.host
                    .show_hud(hud_title, preview_line(text, 60).as_str());
            }
            Err(err) => {
                self.notice = Some(Notice::error(format!("Could not copy: {err}")));
            }
        }
    }

    fn copy_clipboard_item(&mut self, id: &str, text: &str, hud_title: &str, tx: &mut Tx) {
        if self.clipboard_is_image(id) {
            let _ = self.copy_clipboard_image(id, tx);
            return;
        }
        match self.host.copy_text(text) {
            Ok(()) => {
                self.clipboard.promote(id, self.now);
                self.host.clipboard_command(ClipboardCommand::Persist);
                self.invalidate_snapshot();
                self.hide(tx);
                self.host
                    .show_hud(hud_title, preview_line(text, 60).as_str());
            }
            Err(err) => {
                self.notice = Some(Notice::error(format!("Could not copy: {err}")));
            }
        }
    }

    fn paste_clipboard_item(&mut self, id: &str, text: &str, cursor_left: usize, tx: &mut Tx) {
        if self.clipboard_is_image(id) {
            self.paste_clipboard_image(id, tx);
            return;
        }
        match self.host.copy_text(text) {
            Ok(()) => {
                self.clipboard.promote(id, self.now);
                self.host.clipboard_command(ClipboardCommand::Persist);
                self.invalidate_snapshot();
                self.hide(tx);
                match self.host.paste_text(text, cursor_left) {
                    Ok(()) => self
                        .host
                        .show_hud("Pasted", preview_line(text, 60).as_str()),
                    Err(err) => {
                        // The item is already on the clipboard; never type into the wrong window.
                        self.host.show_hud("Copied — couldn't paste here", &err);
                    }
                }
            }
            Err(err) => {
                self.notice = Some(Notice::error(format!("Could not copy: {err}")));
            }
        }
    }

    fn clipboard_is_image(&self, id: &str) -> bool {
        self.clipboard
            .read()
            .entries
            .iter()
            .any(|clip| clip.id == id && clip.kind == crate::model::ClipKind::Image)
    }

    fn clipboard_image_path(&self, id: &str) -> Option<PathBuf> {
        let file = self
            .clipboard
            .read()
            .entries
            .iter()
            .find(|clip| clip.id == id)
            .and_then(|clip| clip.image_file.clone())?;
        if !crate::clipboard::is_safe_image_filename(&file) {
            return None;
        }
        self.paths
            .clipboard_images
            .as_ref()
            .map(|dir| dir.join(file))
    }

    /// Copy an image entry back to the clipboard, promote it and show the HUD.
    fn copy_clipboard_image(&mut self, id: &str, tx: &mut Tx) -> bool {
        let Some(path) = self.clipboard_image_path(id) else {
            self.notice = Some(Notice::error("Clipboard image file is unavailable"));
            return false;
        };
        match self.host.copy_image(&path) {
            Ok(()) => {
                self.clipboard.promote(id, self.now);
                self.host.clipboard_command(ClipboardCommand::Persist);
                self.invalidate_snapshot();
                self.hide(tx);
                self.host.show_hud("Copied image", "");
                true
            }
            Err(err) => {
                self.notice = Some(Notice::error(format!("Could not copy image: {err}")));
                false
            }
        }
    }

    /// Primary action for an image clip: copy the image, hide, then paste it into the previous
    /// window. A failed paste leaves the image copied and reports via HUD.
    fn paste_clipboard_image(&mut self, id: &str, tx: &mut Tx) {
        let Some(path) = self.clipboard_image_path(id) else {
            self.notice = Some(Notice::error("Clipboard image file is unavailable"));
            return;
        };
        match self.host.copy_image(&path) {
            Ok(()) => {
                self.clipboard.promote(id, self.now);
                self.host.clipboard_command(ClipboardCommand::Persist);
                self.invalidate_snapshot();
                self.hide(tx);
                match self.host.paste_text("", 0) {
                    Ok(()) => self.host.show_hud("Pasted", "Image"),
                    Err(err) => self
                        .host
                        .show_hud("Copied image — couldn't paste here", &err),
                }
            }
            Err(err) => {
                self.notice = Some(Notice::error(format!("Could not copy image: {err}")));
            }
        }
    }

    fn expand_snippet(&self, text: &str) -> (String, usize) {
        let (date, time) = local_date_time();
        let clipboard_text = self
            .clipboard
            .read()
            .entries
            .iter()
            .find(|c| !c.is_image())
            .map(|c| c.text.clone())
            .unwrap_or_default();
        let ctx = crate::snippets::SnippetContext {
            date,
            time,
            clipboard: clipboard_text,
        };
        crate::snippets::expand_snippet(text, &ctx)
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
            BuiltinAction::OpenSettings => self.open_subview(SubView::Settings, tx),
            BuiltinAction::ReloadCatalog => self.reload_catalog(tx),
            BuiltinAction::Quit => self.host.quit(),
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
        self.usage.prune(self.now);
        self.persist_usage();
        self.invalidate_snapshot();
    }

    fn persist_usage(&self) {
        if !self.usage_writable {
            return;
        }
        let Some(path) = &self.paths.usage else {
            return;
        };
        if let Err(err) = self.usage.save_file(path, self.now) {
            eprintln!("runekey: usage: {err}");
        }
    }

    fn persist_local(&self) {
        if !self.local_writable {
            return;
        }
        let Some(path) = &self.paths.state else {
            return;
        };
        if let Err(err) = crate::prefs::save_file(path, &self.local) {
            eprintln!("runekey: local state: {err}");
        }
    }

    // ---- Sub-views ---------------------------------------------------------------------------

    pub fn open_subview(&mut self, view: SubView, tx: &mut Tx) {
        self.panel_open = false;
        self.subview = Some(view);
        self.notice = None;
        self.rebuild_entries();
        tx.focus("query", false);
    }

    pub fn close_subview(&mut self, tx: &mut Tx) {
        if self.subview.take().is_some() {
            self.reset_list_scroll();
            self.reset_preview_scroll();
            self.rebuild_entries();
            tx.focus("query", false);
        }
    }

    fn subview_submit(&mut self, tx: &mut Tx) {
        // Settings rows are pointer-activated; Enter on the empty query simply keeps the view.
        tx.focus("query", false);
    }

    /// Known items for the Hidden & Pinned manager: (id, label, pinned, hidden).
    pub fn managed_items(&self) -> Vec<(String, String, bool, bool)> {
        let mut out = Vec::new();
        let mut push = |id: String, label: String, pinned: bool, hidden: bool| {
            out.push((id, label, pinned, hidden));
        };
        for app in &self.catalog.apps {
            let pinned = self.local.is_pinned(&app.id);
            let hidden = self.local.is_hidden(&app.id);
            if pinned || hidden {
                push(app.id.clone(), app.name.clone(), pinned, hidden);
            }
        }
        for command in &self.catalog.commands {
            let pinned = self.local.is_pinned(&command.id);
            let hidden = self.local.is_hidden(&command.id);
            if pinned || hidden {
                push(command.id.clone(), command.name.clone(), pinned, hidden);
            }
        }
        for snippet in &self.catalog.snippets {
            let pinned = self.local.is_pinned(&snippet.id);
            let hidden = self.local.is_hidden(&snippet.id);
            if pinned || hidden {
                push(snippet.id.clone(), snippet.name.clone(), pinned, hidden);
            }
        }
        for clip in &self.clipboard.read().entries {
            let pinned = self.local.is_pinned(&clip.id);
            let hidden = self.local.is_hidden(&clip.id);
            if pinned || hidden {
                push(clip.id.clone(), clip.collapsed(48), pinned, hidden);
            }
        }
        for window in &self.windows {
            let id = window.id();
            let pinned = self.local.is_pinned(&id);
            let hidden = self.local.is_hidden(&id);
            if pinned || hidden {
                push(id, window.title.clone(), pinned, hidden);
            }
        }
        for file in &self.files {
            let id = file.id();
            let pinned = self.local.is_pinned(&id);
            let hidden = self.local.is_hidden(&id);
            if pinned || hidden {
                push(id, file.name.clone(), pinned, hidden);
            }
        }
        // Include any orphaned IDs (e.g., deleted/renamed items or closed windows) so users can
        // always unhide/unpin them.
        for id in self.local.pinned.iter().chain(self.local.hidden.iter()) {
            if !out.iter().any(|(existing, _, _, _)| existing == id) {
                let pinned = self.local.is_pinned(id);
                let hidden = self.local.is_hidden(id);
                out.push((id.clone(), id.clone(), pinned, hidden));
            }
        }
        out
    }

    /// Unhide/unpin an item from the Hidden & Pinned manager.
    pub fn unhide_item(&mut self, id: &str, tx: &mut Tx) {
        if self.local.hidden.iter().any(|h| h == id) {
            self.local.toggle_hidden(id);
            self.persist_local();
            self.invalidate_snapshot();
            self.recompute(false);
            self.notice = Some(Notice::success("Visible in results again"));
        }
        tx.focus("query", false);
    }

    pub fn unpin_item(&mut self, id: &str, tx: &mut Tx) {
        if self.local.pinned.iter().any(|p| p == id) {
            self.local.toggle_pin(id);
            self.clipboard.set_pinned(&self.local.pinned);
            self.persist_local();
            self.invalidate_snapshot();
            self.recompute(false);
            self.notice = Some(Notice::info("Unpinned"));
        }
        tx.focus("query", false);
    }

    // ---- Clipboard controls ------------------------------------------------------------------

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
        self.settings.clipboard_history = !paused;
        self.paused_signal.store(paused, Ordering::SeqCst);
        self.host.clipboard_command(if paused {
            ClipboardCommand::Persist
        } else {
            ClipboardCommand::Resume
        });
        let error = self.persist_settings();
        self.host.sync_tray(paused);
        self.invalidate_snapshot();
        error
    }

    fn persist_settings(&mut self) -> Option<String> {
        let path = self.paths.settings.clone()?;
        // Re-read config.toml when it exists so toggling clipboard pause never overwrites an
        // invalid file or clobbers edits made since startup (e.g., hotkey / file_search_roots).
        let mut to_save = if path.exists() {
            let mut parse_issues = Vec::new();
            let loaded = crate::config::load_settings(&path, &mut parse_issues);
            if !parse_issues.is_empty() {
                return Some(format!(
                    "config.toml has errors and was left untouched ({})",
                    parse_issues[0]
                ));
            }
            loaded
        } else {
            let mut copy = self.settings.clone();
            copy.hotkey = self.hotkey.clone();
            copy
        };
        to_save.clipboard_history = !self.paused;
        crate::config::save_settings(&path, &to_save).err()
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
            self.modal = Modal::None;
            self.notice = Some(Notice::info("Clipboard history is already empty"));
            return;
        }
        self.modal = Modal::ClearClipboard;
        self.panel_open = false;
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
        self.evict_all_clip_icons();
        self.reset_list_scroll();
        self.modal = Modal::None;
        if removed > 0 {
            self.host.clipboard_command(ClipboardCommand::Persist);
            let noun = if removed == 1 { "entry" } else { "entries" };
            self.notice = Some(Notice::success(format!(
                "Cleared {removed} clipboard {noun}"
            )));
            self.invalidate_snapshot();
        }
        self.recompute(false);
        tx.focus("query", false);
    }

    pub fn confirm_kill_process(&mut self, tx: &mut Tx) {
        let Modal::KillProcess { pid, name } = self.modal.clone() else {
            return;
        };
        self.modal = Modal::None;
        match self.host.kill_process(pid) {
            Ok(()) => {
                self.notice = Some(Notice::success(format!("Killed {name}")));
                self.windows = self.host.list_windows();
                // Ensure newly opened windows get icons extracted if missing from cache.
                if self.windows.iter().any(|w| {
                    w.icon_key
                        .as_ref()
                        .is_some_and(|key| !self.icons.contains_key(key))
                }) {
                    self.request_icons();
                }
                self.invalidate_snapshot();
                self.recompute(false);
                tx.focus("query", false);
            }
            Err(err) => {
                self.notice = Some(Notice::error(format!(
                    "Could not kill {name}: {err} (it may be protected or elevated)"
                )));
                tx.focus("query", false);
            }
        }
    }

    // ---- Catalog / config reloads ------------------------------------------------------------

    fn reload_commands_if_changed(&mut self) {
        crate::config::reload_commands_if_changed(self);
    }

    pub fn reload_catalog(&mut self, tx: &mut Tx) {
        let result = crate::config::load_commands_from_paths(&self.paths);
        let keep_last_good = result.parse_failed
            && (!self.catalog.commands.is_empty() || !self.catalog.snippets.is_empty());
        if !keep_last_good {
            self.catalog.commands = result.commands;
            self.catalog.snippets = result.snippets;
        }
        self.catalog.issues = result.issues;
        self.commands_mtime = result.mtime;
        self.apps_loading = true;
        self.invalidate_snapshot();
        self.host.refresh_apps();
        self.request_icons();
        self.start_file_index();
        self.notice = Some(Notice::success(if keep_last_good {
            "commands.toml has syntax errors — kept last-good commands"
        } else {
            "Reloaded commands; rescanning apps…"
        }));
        self.recompute(false);
        tx.focus("query", false);
    }

    /// Called by the background watcher when `commands.toml` changed on disk.
    pub fn on_commands_file_changed(&mut self) {
        let result = crate::config::load_commands_from_paths(&self.paths);
        let changed = result.commands != self.catalog.commands
            || result.snippets != self.catalog.snippets
            || result.issues != self.catalog.issues;
        if !changed {
            self.commands_mtime = result.mtime;
            return;
        }
        self.commands_mtime = result.mtime;
        self.catalog.issues = result.issues.clone();
        // A syntax error / broken edit keeps the last-good commands and shows the parse issue;
        // a deliberately empty but valid file still clears the catalog.
        let keep_last_good = result.parse_failed
            && !(self.catalog.commands.is_empty() && self.catalog.snippets.is_empty());
        if !keep_last_good {
            self.catalog.commands = result.commands;
            self.catalog.snippets = result.snippets;
            self.request_icons();
        }
        self.invalidate_snapshot();
        let prev_id = self.previous_row_id();
        if self.visible {
            self.recompute(false);
            self.select_preserving_id(prev_id);
        }
    }

    pub fn finish_app_scan(&mut self, apps: Vec<AppEntry>, issues: Vec<String>) {
        self.catalog.apps = apps;
        self.catalog.scan_issues = issues;
        self.catalog.apps_loaded = true;
        self.apps_loading = false;
        self.invalidate_snapshot();
        self.request_icons();
        self.recompute(false);
    }

    /// Queue icon extraction for apps and executable/script commands.
    pub fn request_icons(&self) {
        let mut requests: Vec<IconRequest> = Vec::new();
        for app in &self.catalog.apps {
            if let Some(app_id) = &app.packaged_id {
                requests.push(IconRequest {
                    key: app.id.clone(),
                    source: format!("shell:AppsFolder\\{app_id}"),
                    shell_parse: true,
                });
            } else if let Some(source) = &app.icon_key {
                requests.push(IconRequest {
                    key: app.id.clone(),
                    source: source.clone(),
                    shell_parse: false,
                });
            }
        }
        for command in &self.catalog.commands {
            let source = match &command.target {
                LaunchTarget::Shortcut(path) => Some(path.clone()),
                LaunchTarget::App { path, .. } => Some(path.clone()),
                _ => None,
            };
            if let Some(path) = source {
                requests.push(IconRequest {
                    key: command.id.clone(),
                    source: path.to_string_lossy().into_owned(),
                    shell_parse: false,
                });
            }
        }
        if !requests.is_empty() {
            self.host.refresh_icons(requests);
        }
    }

    /// Request off-thread PNG decoding for any clipboard image not yet in the pixel cache.
    pub fn ensure_clip_images_loaded(&self) {
        let Some(dir) = &self.paths.clipboard_images else {
            return;
        };
        let pending: Vec<(String, String)> = self
            .clipboard
            .read()
            .entries
            .iter()
            .filter_map(|clip| {
                let file = clip.image_file.clone()?;
                if !crate::clipboard::is_safe_image_filename(&file) {
                    return None;
                }
                let key = format!("clipimage:{}", clip.id);
                (!self.icons.contains_key(&key)).then_some((key, file))
            })
            .collect();
        for (key, file) in pending {
            self.host.load_clipboard_image(key, dir.join(file));
        }
    }

    /// Receive a batch of extracted icons from the native host worker.
    pub fn finish_icon_batch(&mut self, batch: Vec<(String, Pixels)>) {
        for (key, pixels) in batch {
            self.icons.insert(key, pixels);
        }
    }

    /// Start (or clear) the opt-in file index from `file_search_roots`.
    pub fn start_file_index(&mut self) {
        let roots: Vec<PathBuf> = self
            .settings
            .file_search_roots
            .iter()
            .map(|r| r.trim())
            .filter(|r| !r.is_empty())
            .map(PathBuf::from)
            .collect();
        self.file_issues.clear();
        if roots.is_empty() {
            self.files.clear();
            self.files_loading = false;
            self.invalidate_snapshot();
            return;
        }
        self.files_loading = true;
        self.host.refresh_files(roots);
    }

    /// Called by the native worker when the opt-in file scan completes.
    pub fn finish_file_index(&mut self, files: Vec<FileEntry>, issues: Vec<String>) {
        self.files = files;
        self.file_issues = issues;
        self.files_loading = false;
        self.reset_list_scroll();
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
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
        out.extend(self.file_issues.iter().cloned());
        out.extend(self.catalog.all_issues().cloned());
        out
    }

    /// Called by the native worker after it persists the store (and cleans orphaned images).
    pub fn on_clipboard_changed(&mut self) {
        self.ensure_clip_images_loaded();
        self.reset_list_scroll();
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
    }

    /// Replace the query from tests, fixtures, or shortcut commands.
    pub fn set_query_text(&mut self, text: &str) {
        let focused = self.query.focused;
        self.query = TextEdit::new(text);
        self.query.focused = focused;
        self.notice = None;
        self.panel_open = false;
        self.subview = None;
        self.reset_list_scroll();
        self.reset_preview_scroll();
        self.recompute(true);
    }

    /// Rebuild rows and panel actions after fixture mutation.
    pub fn refresh_overlays(&mut self) {
        self.rebuild_entries();
        self.refresh_panel_actions();
        if self.panel_open && self.panel_actions.is_empty() {
            self.panel_open = false;
        }
    }

    // ---- Keyboard routing --------------------------------------------------------------------

    /// Key handler for the query input. Returns true when the key was consumed.
    pub fn handle_query_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.modal.is_open() {
            return false;
        }
        if ev.key == Key::Escape {
            self.handle_escape(tx);
            return true;
        }
        if self.panel_open {
            match &ev.key {
                Key::Up => {
                    self.move_panel(-1);
                    return true;
                }
                Key::Down => {
                    self.move_panel(1);
                    return true;
                }
                Key::Enter => {
                    self.activate_panel(tx);
                    return true;
                }
                _ => {}
            }
            if ctrl_char(ev) == Some('k') {
                self.close_panel(tx);
                return true;
            }
            if let Some(ch) = ctrl_char(ev) {
                match ch {
                    'n' => {
                        self.move_panel(1);
                        return true;
                    }
                    'p' => {
                        self.move_panel(-1);
                        return true;
                    }
                    _ => {}
                }
            }
            // Typing edits the query and closes the panel in on_query_changed.
        } else if let Some(ch) = ctrl_char(ev) {
            match ch {
                'k' => {
                    self.open_panel(tx);
                    return true;
                }
                'n' => {
                    self.move_selection(1, tx);
                    return true;
                }
                'p' => {
                    self.move_selection(-1, tx);
                    return true;
                }
                ',' => {
                    self.open_subview(SubView::Settings, tx);
                    return true;
                }
                _ => {}
            }
        }
        if let Some(scope) = scope_shortcut(ev) {
            self.set_scope(scope, tx);
            return true;
        }
        if ev.mods.ctrl || ev.mods.cmd {
            match ev.key {
                Key::Enter => {
                    self.ctrl_enter_selected(tx);
                    return true;
                }
                Key::Delete => return self.delete_selected_clip(tx),
                _ => {}
            }
        }
        match &ev.key {
            Key::Up => {
                self.move_selection(-1, tx);
                true
            }
            Key::Down => {
                self.move_selection(1, tx);
                true
            }
            Key::PageUp => {
                self.move_selection(-6, tx);
                true
            }
            Key::PageDown => {
                self.move_selection(6, tx);
                true
            }
            Key::Tab => {
                self.cycle_scope(ev.mods.shift, tx);
                true
            }
            _ => false,
        }
    }
}

fn preview_line(text: &str, max_chars: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max_chars {
        line
    } else {
        let mut out: String = line.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

/// Detect `Ctrl+K`, `Ctrl+N`, `Ctrl+P`, `Ctrl+,` across Rune's `Command` and modified-text forms.
fn ctrl_char(ev: &KeyEvent) -> Option<char> {
    if !(ev.mods.ctrl || ev.mods.cmd) || ev.mods.alt {
        return None;
    }
    match &ev.key {
        Key::Command(c) => Some(c.to_ascii_lowercase()),
        Key::Text(t) => t.chars().next().map(|c| c.to_ascii_lowercase()),
        _ => None,
    }
}

/// `Alt+1..3` (and the older `Ctrl+1..3` alias) jump directly to a scope.
fn scope_shortcut(ev: &KeyEvent) -> Option<Scope> {
    let ch = match &ev.key {
        Key::Command(c) => *c,
        Key::Text(t) if ev.mods.alt || ev.mods.ctrl || ev.mods.cmd => t.chars().next()?,
        _ => return None,
    };
    match ch {
        '1' => Some(Scope::All),
        '2' => Some(Scope::Windows),
        '3' => Some(Scope::Clipboard),
        _ => None,
    }
}

/// `App::on_close` hook for OS-initiated window close.
pub fn on_window_closed(s: &mut AppState, _tx: &mut Tx) {
    s.handle_window_closed();
}

/// App-level key fallback used when focus is not in the query field.
pub fn handle_app_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !s.visible {
        return false;
    }
    if ev.key == Key::Escape {
        s.handle_escape(tx);
        return true;
    }
    if s.panel_open {
        match ev.key {
            Key::Up => {
                s.move_panel(-1);
                return true;
            }
            Key::Down => {
                s.move_panel(1);
                return true;
            }
            Key::Enter => {
                s.activate_panel(tx);
                return true;
            }
            _ => {}
        }
    }
    false
}
