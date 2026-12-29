//! Application state, keyboard-driven transitions, and action dispatch.
//!
//! Views are pure functions of this state. Host calls are funneled through [`UiHost`] so tests
//! and headless runs use the exact same logic against recorded fakes.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rune::{Key, KeyEvent, Live, Pixels, TextEdit, Tx};
use runecall_plugin_proto::manifest::CommandMode;
use runecall_plugin_proto::rpc::{
    ActionInvokedParams, CommandIndexSyncParams, CommandNoViewParams, CommandOpenParams,
    FormSubmittedParams, LoadMoreParams, SearchChangedParams, SelectionChangedParams,
};
use runecall_plugin_proto::ui::{ActionKind as PluginActionKind, IconSource, Toast, ToastStyle};

use crate::clipboard::ClipboardStore;
use crate::eval::live::weather;
use crate::model::{
    Action, AppEntry, BuiltinAction, Catalog, ClipEntry, ClipFilter, FileEntry, HotkeyTarget,
    LaunchTarget, LocalPrefs, Modal, NewEntryKind, Notice, PanelAction, ResultRow, RowKind, Scope,
    ScriptOutputMode, Section, Settings, SettingsTab, SubView, SystemAction, WindowEntry,
};
use crate::platform::{
    AppUninstallRequest, ClipImageKind, ClipImageRequest, ClipboardCommand, FilePreviewRequest,
    FileScanRequest, FileWatchRequest, HotkeyErrorKind, IconRequest, OcrRequest,
    PrivilegedScanRequest, ScriptRunRequest, ScriptRunResult, UiHost, UninstallOutcome,
};
use crate::plugins::artwork::{
    ArtworkLifecycle, MARKETPLACE_ARTWORK_GENERATION, MARKETPLACE_ICON_SIZE, PluginArtworkRequest,
    PluginArtworkResult, artwork_cache_key, marketplace_icon_cache_key,
    marketplace_icon_network_host,
};
use crate::plugins::store::PluginStore;
use crate::plugins::ui_state::PluginViewState;
use crate::plugins::{
    DiscoveredPlugin, PluginHostEvent, PluginHostRequest, PluginIssue, PluginPaths,
};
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

/// Extra breathing room at the end of scrollable surfaces so the bottom fade mask never sits on
/// the last interactive row or its label. Shared with `src/view.rs` and `ScrollFades::from_metrics`.
pub const SCROLL_END_PAD: f32 = 28.0;
/// Number of leading results reachable directly with `Alt+1` through `Alt+9`.
pub const RESULT_SHORTCUT_LIMIT: usize = 9;
/// Minimum time a file search must remain pending before showing the status pill.
const SEARCH_STATUS_DELAY: Duration = Duration::from_millis(120);
/// Minimum time the searching status pill stays visible once shown.
const SEARCH_STATUS_MIN_VISIBLE: Duration = Duration::from_millis(250);
/// Transient Marketplace notice owned by an explicit plugin-update check.
const MANUAL_UPDATE_CHECKING_STATUS: &str = "Checking verified plugin updates...";

/// Scroll-derived fade visibility for a scroll viewport. The view reads only these booleans
/// while scrolling, so handlers can stay live-only until an edge fade appears or disappears.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScrollFades {
    pub top: bool,
    pub bottom: bool,
}

impl ScrollFades {
    fn from_metrics(measured: bool, offset: f32, max: f32) -> Self {
        Self {
            top: measured && offset > 4.0,
            // Every ScrollFades viewport reserves SCROLL_END_PAD of empty bottom padding, so once
            // only that padding (plus 4px) remains below the viewport, all real content is already
            // visible and the bottom fade should turn off.
            bottom: measured && max - offset > SCROLL_END_PAD + 4.0,
        }
    }
}

fn update_scroll_fades(
    measured: &mut bool,
    offset: &mut f32,
    max_store: &mut f32,
    fades: &mut ScrollFades,
    new_offset: f32,
    new_max: f32,
) -> bool {
    let new_max = new_max.max(0.0);
    let new_offset = new_offset.clamp(0.0, new_max);
    let old_measured = *measured;
    let old_fades = *fades;
    if !*measured || (*max_store - new_max).abs() > 0.25 || (*offset - new_offset).abs() > 0.25 {
        *max_store = new_max;
        *offset = new_offset;
        *measured = true;
    }
    *fades = ScrollFades::from_metrics(*measured, *offset, *max_store);
    old_measured != *measured || old_fades != *fades
}

/// Vertical geometry for the main results scrollbar: `(thumb_height, thumb_top)`.
pub fn list_scrollbar_thumb(offset: f32, max: f32, viewport: f32) -> (f32, f32) {
    const PAD: f32 = 6.0;
    let viewport = viewport.max(1.0);
    let track_h = (viewport - PAD * 2.0).max(8.0);
    let content_h = (viewport + max).max(viewport);
    let min_thumb = 18.0_f32.min(track_h);
    let thumb_h = (track_h * viewport / content_h).clamp(min_thumb, track_h);
    let progress = if max > 0.0 {
        (offset / max).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let thumb_top = PAD + (track_h - thumb_h) * progress;
    (thumb_h, thumb_top)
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
    pub eval_history: Option<PathBuf>,
    pub weather_cache: Option<PathBuf>,
    pub clipboard_images: Option<PathBuf>,
    pub file_index: Option<PathBuf>,
    pub timers: Option<PathBuf>,
    pub pending_update: Option<PathBuf>,
    pub plugins_dir: Option<PathBuf>,
    pub plugin_cache_dir: Option<PathBuf>,
    pub plugin_secrets_dir: Option<PathBuf>,
    pub plugin_index_dir: Option<PathBuf>,
    pub plugin_prefs_dir: Option<PathBuf>,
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
    pub live_eval_service: Option<crate::eval::live::LiveEvalService>,
    pub weather_service: Option<crate::eval::live::weather::WeatherService>,
    pub icons: HashMap<String, Pixels>,
    pub timers: crate::timers::TimerState,
    pub timer_service: Option<crate::timers::TimerService>,
    pub settings_window: Option<rune::WindowHandle>,
    pub preview_window: Option<rune::WindowHandle>,
}

/// One row of the rendered list: a muted section header or a selectable result row index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListEntry {
    Header { section: Section },
    Row(usize),
}

/// Editable numeric Appearance setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppearanceField {
    PanelOpacity,
    FontScale,
}

impl AppearanceField {
    const fn bounds(self) -> (u8, u8) {
        match self {
            AppearanceField::PanelOpacity => (
                crate::theme::PANEL_OPACITY_MIN,
                crate::theme::PANEL_OPACITY_MAX,
            ),
            AppearanceField::FontScale => (
                crate::theme::FONT_SCALE_MIN,
                crate::theme::FONT_SCALE_UI_MAX,
            ),
        }
    }
}

/// Inline creation form open in `Settings → Library`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LibAddMode {
    #[default]
    None,
    Command,
    Quicklink,
    Snippet,
    FileRoot,
    FileExclude,
}

/// Local Settings -> Plugins preference drafts for one plugin.
#[derive(Clone, Debug, Default)]
pub struct PluginPreferenceDraft {
    pub text: BTreeMap<String, TextEdit>,
    pub checked: BTreeMap<String, bool>,
    /// Field text as loaded when the draft was refreshed. A directory preference only
    /// earns a user-selection grant when its current text differs from this baseline
    /// at save time, so untouched saves can never launder manifest defaults into
    /// filesystem read roots.
    pub baseline_text: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EntryHotkeyOwner {
    Library,
    App,
    Plugin,
    Tool,
}

/// One layer of the Escape unwind chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EscLayer {
    Modal,
    ActionPanel,
    PluginConfirm,
    PluginActionPanel,
    PluginSplitDetail,
    PluginQuery,
    PluginPop,
    PluginExit,
    EmojiMenu,
    SubView,
    ClipFilter,
    Scope,
    Query,
    Hide,
    None,
}

/// State derived from the selected quicklink or parameterised script command for the inline
/// argument bar and Tab cycling.
#[derive(Clone, Debug)]
pub struct InvocationContext {
    pub pattern: crate::quicklink::Pattern,
    pub input: crate::quicklink::ParsedInput,
    pub active: Option<usize>,
}

/// Files copied or cut inside the path browser, ready to paste into another folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileClipboard {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
}

fn command_invocation_pattern(command: &crate::model::CommandEntry) -> Option<&str> {
    if let Some(link) = &command.quicklink {
        Some(link.pattern.as_str())
    } else if let LaunchTarget::Script {
        pattern: Some(pattern),
        ..
    } = &command.target
    {
        Some(pattern.as_str())
    } else {
        None
    }
}

fn snippet_invocation_pattern(snippet: &crate::model::SnippetEntry) -> Option<&str> {
    snippet.pattern.as_deref()
}

/// Lifecycle state of a captured script shown in the output detail view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScriptRunStatus {
    Running,
    Finished {
        success: bool,
        exit_code: Option<i32>,
    },
    Cancelled,
    Failed(String),
}

impl ScriptRunStatus {
    pub fn is_running(&self) -> bool {
        matches!(self, ScriptRunStatus::Running)
    }
}

/// UI state for the `panel` script output sub-view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptViewState {
    pub run_id: u64,
    pub name: String,
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    pub status: ScriptRunStatus,
    pub cancelling: bool,
    pub stdout: String,
    pub stderr: String,
    pub output_truncated: bool,
}

/// Combined stdout/stderr used by the script detail view and Copy Output.
pub fn combined_script_output(stdout: &str, stderr: &str) -> String {
    if stderr.is_empty() {
        return stdout.to_owned();
    }
    if stdout.is_empty() {
        return stderr.to_owned();
    }
    let mut out = stdout.trim_end_matches(['\r', '\n']).to_owned();
    out.push_str("\n\n[stderr]\n");
    out.push_str(stderr);
    out
}

impl Drop for AppState {
    fn drop(&mut self) {
        if self.timers_writable
            && self.timers.active_count() > 0
            && let Some(path) = &self.paths.timers
        {
            let _ = self.timers.save_file(path, self.now);
        }
        self.host
            .flush_file_index_cache_blocking(std::time::Duration::from_millis(750));
    }
}

type ManagedAliasList = Arc<Vec<(String, String, String)>>;
type ManagedItemList = Arc<Vec<(String, String, bool, bool)>>;

#[derive(Default)]
struct ManagedListsCache {
    aliases: Option<ManagedAliasList>,
    items: Option<ManagedItemList>,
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
    /// Row IDs checked via `Ctrl+Space` for batch path-browser actions.
    pub multi_selected: Vec<String>,
    /// Internal file-manager clipboard populated by Copy/Cut File.
    pub file_clipboard: Option<FileClipboard>,
    /// Path-browser history stacks stored as query strings to preserve separator style.
    pub path_back: Vec<String>,
    pub path_forward: Vec<String>,
    pub scope: Scope,
    pub emoji_tab: crate::emoji::EmojiTab,
    pub emoji_category: crate::emoji::EmojiCategory,
    pub emoticon_category: crate::kaomoji::EmoticonCategory,
    pub emoji_menu: Option<crate::emoji::EmojiDropdown>,
    pub emoji_menu_index: usize,
    pub clip_filter: ClipFilter,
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
    pub panel_filter: TextEdit,
    pub subview: Option<SubView>,
    pub script_view: Option<ScriptViewState>,
    pub screen_ocr: Option<crate::screen_ocr::ScreenOcrOutcome>,
    screen_ocr_generation: u64,
    color_pick_generation: u64,
    pub(crate) script_toasts: HashMap<u64, String>,
    pub(crate) script_run_seq: u64,
    pub timers: crate::timers::TimerState,
    pub timers_writable: bool,
    pub timer_last_tick: u64,
    pub timer_save_ticks: u8,
    _timer_service: Option<crate::timers::TimerService>,
    pub brightness: crate::brightness::BrightnessState,
    brightness_query_active: bool,
    pub system_status: crate::system_status::SystemStatusInfo,
    system_status_query_active: bool,
    pub audio: crate::audio::AudioState,
    audio_query_active: bool,
    pub media: crate::media::MediaState,
    media_query_active: bool,
    pub settings_tab: SettingsTab,
    pub plugin_settings_subtab: crate::model::PluginSettingsSubTab,
    pub plugin_settings_selected: Option<String>,
    pub plugin_keyword_edits: BTreeMap<String, TextEdit>,
    pub plugin_pref_edits: BTreeMap<String, PluginPreferenceDraft>,
    pub plugin_pref_errors: BTreeMap<String, String>,
    /// Resolved `$PREF_...` filesystem root statuses per plugin for Settings display.
    pub plugin_fs_root_statuses: BTreeMap<String, Vec<crate::plugins::PluginFsRootStatus>>,
    pub plugin_uninstall_confirm: Option<String>,
    pub plugin_dev_path_draft: TextEdit,
    pub expanded_plugin_cards: BTreeSet<String>,
    pub hovered_plugin_expand: Option<String>,
    pub marketplace_plugins: Vec<crate::plugins::marketplace::MarketplacePlugin>,
    pub marketplace_loading: bool,
    pub marketplace_error: Option<String>,
    pub marketplace_search: TextEdit,
    pub marketplace_confirm_install: Option<String>,
    pub marketplace_busy_plugin: Option<String>,
    pub marketplace_status: Option<Notice>,
    marketplace_loaded: bool,
    pub plugin_auto_update_check_active: bool,
    /// A manual app-update check also checks the marketplace, even when automatic plugin
    /// updates are disabled. This is set while that manual fetch is in flight or attached to
    /// an already-running registry fetch.
    pub plugin_manual_update_check_active: bool,
    /// Whether the transient Marketplace status belongs to the explicit plugin-update lifecycle.
    /// This keeps unrelated install completions from replacing its in-progress notice and lets
    /// the final drain clear only that notice.
    pub plugin_manual_update_status_active: bool,
    /// Terminal notice owned by the most recent manual plugin-update lifecycle. A later explicit
    /// check retires it only when it is still the displayed Marketplace notice.
    pub plugin_manual_update_terminal_status: Option<Notice>,
    /// Plugin IDs authorized by the current manual check. Keeping this per ID lets the existing
    /// queue retain its automatic-update behavior without weakening the disabled setting for
    /// unrelated entries.
    pub plugin_manual_update_ids: HashSet<String>,
    pub plugin_auto_update_queue: VecDeque<String>,
    pub plugin_auto_update_active: Option<String>,
    pub plugin_permission_updates: Vec<crate::plugins::marketplace::PendingPluginPermissionUpdate>,
    pub plugin_permission_banner_dismissed: bool,
    pub settings_window_open: bool,
    pub settings_window: Option<rune::WindowHandle>,
    pub preview_window_open: bool,
    pub preview_window: Option<rune::WindowHandle>,
    pub preview_window_wrap: bool,
    pub preview_window_scroll_offset: f32,
    pub preview_window_scroll_max: f32,
    pub preview_window_scroll_viewport: f32,
    pub preview_window_scroll_pending_reset: bool,
    pub settings_notice: Option<Notice>,
    pub settings_pending_focus: Option<String>,
    pub settings_focus_request: Option<String>,
    pub settings_scroll_pending_top: bool,
    modal_in_settings: bool,
    settings_placement_dirty: bool,
    settings_placement_since: Option<std::time::Instant>,
    pub settings_suppress_launcher_return: bool,
    pub applications_filter: TextEdit,
    pub applications_visible: Vec<usize>,
    managed_lists_cache: std::sync::RwLock<ManagedListsCache>,
    pub recording_hotkey: Option<HotkeyTarget>,
    registered_entry_hotkeys: HashMap<String, String>,
    pub entry_hotkey_issues: Vec<String>,
    pub lib_mode: LibAddMode,
    pub lib_name: TextEdit,
    pub lib_target: TextEdit,
    pub lib_extra: TextEdit,
    pub currency: crate::eval::CurrencyRates,
    pub eval_history: crate::eval::EvalHistory,
    pub locale: crate::eval::LocaleFormat,
    pub live_eval: Option<crate::eval::EvaluationResult>,
    pub live_eval_intent: Option<crate::eval::live::LiveIntent>,
    pub live_intent_active: bool,
    pub live_eval_generation: u64,
    live_eval_service: Option<crate::eval::live::LiveEvalService>,
    pub weather_cache: crate::eval::live::weather::WeatherCache,
    pub weather_inflight: HashSet<String>,
    pub weather_search_cache: HashMap<String, Vec<crate::eval::live::weather::WeatherPlace>>,
    pub weather_search_results: Vec<crate::eval::live::weather::WeatherPlace>,
    pub weather_search_selected: usize,
    pub weather_search_generation: u64,
    pub weather_search_pending: bool,
    pub weather_search_error: Option<String>,
    pub weather_city_query: TextEdit,
    /// `None` follows the auto-located place; `Some` is a city chosen in the weather view.
    pub weather_selected: Option<crate::eval::live::weather::WeatherPlace>,
    /// Previous rendered snapshot while the newly selected place has no cache entry.
    pub weather_retained_snapshot: Option<crate::eval::live::weather::WeatherSnapshot>,
    pub weather_return_query: String,
    pub weather_error: Option<String>,
    pub weather_hero_prev: Option<i64>,
    pub weather_hero_seen: Option<i64>,
    pub weather_hero_token: u64,
    /// Keep Weather data updates stationary except for the temperature roll.
    pub weather_stationary: bool,
    pub(crate) weather_service: Option<crate::eval::live::weather::WeatherService>,
    pub rem_base_draft: TextEdit,
    pub eval_currency_draft: TextEdit,
    pub eval_locale_draft: TextEdit,
    pub eval_tz_draft: TextEdit,
    pub eval_location_draft: TextEdit,
    pub panel_opacity_draft: TextEdit,
    pub font_scale_draft: TextEdit,
    pub(crate) appearance_edit_field: Option<AppearanceField>,
    pub(crate) appearance_replace_pending: bool,
    pub(crate) appearance_select_all_pending: bool,

    // Scroll metrics reported by Rune scroll viewports (points).
    pub list_scroll_offset: f32,
    pub list_scroll_max: f32,
    pub list_scroll_viewport: f32,
    pub list_scroll_measured: bool,
    pub preview_scroll_offset: f32,
    pub preview_scroll_max: f32,
    pub preview_scroll_measured: bool,
    pub settings_scroll_offset: f32,
    pub settings_scroll_max: f32,
    pub settings_scroll_measured: bool,
    pub eval_hist_scroll_offset: f32,
    pub eval_hist_scroll_max: f32,
    pub eval_hist_scroll_measured: bool,
    pub palette_scroll_offset: f32,
    pub palette_scroll_max: f32,
    pub palette_scroll_measured: bool,
    pub palette_selected: usize,
    pub patch_notes_scroll_offset: f32,
    pub patch_notes_scroll_max: f32,
    pub patch_notes_scroll_measured: bool,
    pub patch_notes_scroll_target: f32,
    pub panel_scroll_offset: f32,
    pub panel_scroll_max: f32,
    pub panel_scroll_measured: bool,
    pub script_scroll_offset: f32,
    pub script_scroll_max: f32,
    pub script_scroll_measured: bool,
    pub screen_ocr_scroll_offset: f32,
    pub screen_ocr_scroll_max: f32,
    pub screen_ocr_scroll_measured: bool,
    pub list_fade_top: bool,
    pub list_fade_bottom: bool,
    pub list_scroll_thumb_offset: Live<[f32; 2]>,
    pub preview_fade_top: bool,
    pub preview_fade_bottom: bool,
    pub preview_more: bool,
    pub panel_fades: ScrollFades,
    pub palette_fades: ScrollFades,
    pub screen_ocr_fades: ScrollFades,
    pub eval_hist_fades: ScrollFades,
    pub script_fades: ScrollFades,
    pub settings_fades: ScrollFades,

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
    pub plugins: Vec<DiscoveredPlugin>,
    pub plugin_issues: Vec<PluginIssue>,
    pub plugin_indices: HashMap<String, Vec<runecall_plugin_proto::rpc::IndexEntry>>,
    pub plugin_view: Option<PluginViewState>,
    pub plugin_form_edits: BTreeMap<String, TextEdit>,
    /// Capabilities each plugin declared during its handshake, keyed by plugin
    /// id. Used to reserve Right arrow for navigation plugin-wide when a
    /// plugin declares `grid`.
    pub plugin_capabilities: HashMap<String, Vec<String>>,
    pub plugin_viz_phase: u8,
    plugin_toast_seq: u64,
    pub plugin_artwork: HashMap<String, Pixels>,
    plugin_artwork_order: VecDeque<String>,
    pub plugin_artwork_pending: HashSet<String>,
    pub plugin_artwork_failed: HashSet<String>,
    pub plugin_artwork_generation: u64,
    /// Registry-provided Marketplace icons, independent of plugin-view artwork invalidation.
    pub marketplace_icons: HashMap<String, Pixels>,
    marketplace_icon_order: VecDeque<String>,
    pub marketplace_icon_pending: HashSet<String>,
    pub marketplace_icon_failed: HashSet<String>,
    pub marketplace_icon_monochrome: HashSet<String>,
    pub plugin_icons: HashMap<String, Pixels>,
    pub plugin_icons_monochrome: HashSet<String>,
    plugin_icon_mtimes: HashMap<String, (PathBuf, Option<std::time::SystemTime>)>,
    next_plugin_session_id: u64,
    plugin_oauth_in_flight: bool,
    /// Set when a plugin action ran its own focus handling (for example form validation
    /// errors); the drawer activation restore checks it so it never overrides that focus.
    plugin_action_took_focus: bool,
    plugins_initialized: bool,
    pub hotkey: String,
    pub settings: Settings,
    pub local: LocalPrefs,
    pub commands_mtime: Option<std::time::SystemTime>,
    /// Extracted icon pixels keyed by app id or icon key. Monogram fallback is used on a miss.
    pub icons: HashMap<String, Pixels>,
    icon_order: VecDeque<String>,
    icon_pending: HashSet<String>,
    icon_failed: HashSet<String>,
    /// Bounded 64 px thumbnails for clipboard image rows, loaded only while visible.
    pub clip_thumbs: HashMap<String, Pixels>,
    clip_thumb_order: VecDeque<String>,
    /// Bounded preview for the selected clipboard image: `(clip_id, pixels)`.
    pub clip_preview: Option<(String, Pixels)>,
    clip_image_pending: HashSet<String>,
    clip_image_failed: HashSet<String>,
    clip_asset_generation: u64,
    clip_preview_sequence: u64,
    /// Background-built file index (searched through the `f ` keyword or direct paths). Shared
    /// with `SearchSnapshot` so typing never deep-clones the full list.
    pub files: Arc<Vec<FileEntry>>,
    pub files_loading: bool,
    pub file_scan_dirs_scanned: usize,
    pub file_scan_files_found: usize,
    /// Indeterminate progress-bar fill fraction while the background scan runs.
    pub file_scan_progress: Live<f32>,
    pub file_issues: Vec<String>,
    pub file_index_generation: u64,
    file_index_roots: Vec<PathBuf>,
    file_index_options: crate::file_index::FileScanOptions,
    /// Cached fixed-drive roots for Files/Diagnostics rendering and effective-root queries.
    pub system_drives: Vec<PathBuf>,
    /// Protected folders skipped by the last normal scan because they need admin/sudo access.
    pub file_privileged_routes: Vec<PathBuf>,
    pub file_privileged_loading: bool,
    file_privileged_scanned_routes: Vec<PathBuf>,
    app_hotkey_missing_scans: HashMap<String, u8>,
    /// Files found by an elevated scan, kept separately so normal rescans and watcher batches
    /// never drop them.
    privileged_files: Arc<Vec<FileEntry>>,
    /// Clipboard image IDs with an OCR request currently in flight.
    pub ocr_pending: HashSet<String>,
    /// Image IDs whose OCR request failed this session (retried after restart/toggle).
    pub ocr_failed: HashSet<String>,
    /// Global shortcuts are registered once the event loop is running (the app starts
    /// windowless, so `App::on_ready` does not run until the first summon).
    pub(crate) shortcuts_ready: bool,
    pub(crate) shortcut_attempts: u8,
    /// Latest bounded preview for the selected file/folder row.
    pub file_preview: Option<crate::file_preview::FilePreview>,
    pub file_preview_generation: u64,
    file_preview_path: Option<PathBuf>,
    /// Guards preventing writes over unreadable/newer-version JSON files loaded at startup.
    pub local_writable: bool,
    pub startup_enabled: bool,
    pub path_browsing: bool,
    pub usage_writable: bool,

    // Search worker / snapshot cache.
    #[cfg(test)]
    pub(crate) search_service: Option<SearchService>,
    #[cfg(not(test))]
    search_service: Option<SearchService>,
    pub(crate) search_generation: u64,
    pub search_pending: bool,
    /// Debounced "Searching files..." indicator state.
    pub search_status_visible: bool,
    pub(crate) search_pending_since: Option<Instant>,
    pub(crate) search_status_shown_at: Option<Instant>,
    pub(crate) search_status_hide_at: Option<Instant>,
    search_snapshot: Option<Arc<SearchSnapshot>>,
    snapshot_dirty: bool,
    #[cfg(test)]
    pub snapshot_builds: u64,
    #[cfg(test)]
    pub(crate) pending_reset: bool,
    #[cfg(not(test))]
    pending_reset: bool,
    #[cfg(test)]
    pub(crate) pending_selection: Option<String>,
    #[cfg(not(test))]
    pending_selection: Option<String>,
    /// True after scope/filter tab switches so newly mounted rows settle crisply instead of flowing in.
    pub tab_switch_anim: bool,
    pub update_checking: bool,
    pub update_status: Option<String>,
    pub update_manual: bool,
    pub update_installing: bool,
    /// True for a real fresh install until onboarding is dismissed.
    pub show_onboarding: bool,
    /// Current first-run walkthrough slide.
    pub onboarding_slide: usize,
    /// Last slide navigation direction (-1 back, 1 forward) for the slide transition.
    pub onboarding_direction: i8,
    /// Monotonic start time of the current slide's demo animation loop.
    pub onboarding_motion_started: Option<f64>,
    /// Live loop bindings for the walkthrough illustration cues.
    pub onboarding_pulse: Live<f32>,
    pub onboarding_caret: Live<f32>,
    /// True once the configured main hotkey has been pressed on the welcome screen.
    pub onboarding_hotkey_ok: bool,

    /// Shader readiness and `Live<f32>` animation clock for the Frutiger Aero backdrop theme.
    pub aero: crate::aero::AeroBackdropState,
    /// Snapshot-fixture hook: renders an unclipped raw Aero generator scene when not `None`.
    pub aero_raw_scene: crate::aero::AeroRawScene,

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
            live_eval_service,
            weather_service,
            icons,
            timers,
            timer_service,
            settings_window,
            preview_window,
        } = init;
        paused_signal.store(paused, Ordering::SeqCst);
        visible_signal.store(false, Ordering::Release);
        clipboard.set_pinned(&local.pinned);
        host.set_reduced_motion(settings.reduced_motion);
        crate::theme::set_appearance(
            &settings.theme,
            settings.panel_opacity,
            settings.font_scale,
            settings.acrylic_material,
        );
        let startup_enabled = host.startup_enabled();
        let mut query = TextEdit::new("");
        query.focused = true;
        let apps_loading = !catalog.apps_loaded;
        let clipboard_count = clipboard.len();
        let hotkey = settings.hotkey.clone();
        let currency = paths
            .clipboard
            .as_deref()
            .and_then(|p| p.parent())
            .map(|dir| crate::eval::CurrencyRates::load_cache(&dir.join("currency.json")))
            .unwrap_or_default();
        let now = now_unix();
        let eval_history = paths
            .eval_history
            .as_deref()
            .and_then(|p| crate::eval::history::load_file(p, now).ok())
            .unwrap_or_default();
        let locale = crate::eval::LocaleFormat::resolve(
            &settings.evaluation.locale,
            &settings.evaluation.default_currency,
        );
        let weather_cache = paths
            .weather_cache
            .as_deref()
            .and_then(|path| crate::eval::live::weather::load_cache(path).ok())
            .unwrap_or_default();
        let weather_selected = weather_cache.selected_location.clone();
        let rem_base_draft = TextEdit::new(format!("{}", settings.evaluation.rem_base_px));
        let show_onboarding = local.onboarding_complete == Some(false);
        let eval_currency_draft = TextEdit::new(settings.evaluation.default_currency.clone());
        let eval_locale_draft = TextEdit::new(settings.evaluation.locale.clone());
        let eval_tz_draft = TextEdit::new(settings.evaluation.default_time_zone.clone());
        let eval_location_draft = TextEdit::new(settings.evaluation.default_location.clone());
        let panel_opacity_draft = TextEdit::new(settings.panel_opacity.to_string());
        let font_scale_draft = TextEdit::new(settings.font_scale.to_string());
        let mut state = Self {
            host,
            clipboard,
            paused_signal,
            visible_signal,
            visible: false,
            entered: false,
            focused_once: false,
            startup_warning,
            query,
            alias_draft: TextEdit::new(""),
            alias_opener_key: None,
            view_keyword_draft: TextEdit::new(""),
            view_keyword_error: None,
            rename_draft: TextEdit::new(""),
            rename_error: None,
            create_draft: TextEdit::new(""),
            create_error: None,
            move_draft: TextEdit::new(""),
            move_error: None,
            save_draft: TextEdit::new(""),
            save_error: None,
            backup_draft: TextEdit::new(""),
            backup_error: None,
            multi_selected: Vec::new(),
            file_clipboard: None,
            path_back: Vec::new(),
            path_forward: Vec::new(),
            scope: Scope::All,
            emoji_tab: crate::emoji::EmojiTab::Emoji,
            emoji_category: crate::emoji::EmojiCategory::from_index(usize::from(
                local.emoji_category,
            )),
            emoticon_category: crate::kaomoji::EmoticonCategory::All,
            emoji_menu: None,
            emoji_menu_index: 0,
            clip_filter: ClipFilter::All,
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
            panel_filter: TextEdit::new(""),
            subview: None,
            script_view: None,
            screen_ocr: None,
            screen_ocr_generation: 0,
            color_pick_generation: 0,
            script_toasts: HashMap::new(),
            script_run_seq: 0,
            timers,
            timers_writable: true,
            timer_last_tick: now,
            timer_save_ticks: 0,
            _timer_service: timer_service,
            brightness: crate::brightness::BrightnessState::Unknown,
            brightness_query_active: false,
            system_status: crate::system_status::SystemStatusInfo::default(),
            system_status_query_active: false,
            audio: crate::audio::AudioState::Unknown,
            audio_query_active: false,
            media: crate::media::MediaState::Unknown,
            media_query_active: false,
            settings_tab: SettingsTab::General,
            plugin_settings_subtab: crate::model::PluginSettingsSubTab::Installed,
            plugin_settings_selected: None,
            plugin_keyword_edits: BTreeMap::new(),
            plugin_pref_edits: BTreeMap::new(),
            plugin_pref_errors: BTreeMap::new(),
            plugin_fs_root_statuses: BTreeMap::new(),
            plugin_uninstall_confirm: None,
            plugin_dev_path_draft: TextEdit::new(""),
            expanded_plugin_cards: BTreeSet::new(),
            hovered_plugin_expand: None,
            marketplace_plugins: Vec::new(),
            marketplace_loading: false,
            marketplace_error: None,
            marketplace_search: TextEdit::new(""),
            marketplace_confirm_install: None,
            marketplace_busy_plugin: None,
            marketplace_status: None,
            marketplace_loaded: false,
            plugin_auto_update_check_active: false,
            plugin_manual_update_check_active: false,
            plugin_manual_update_status_active: false,
            plugin_manual_update_terminal_status: None,
            plugin_manual_update_ids: HashSet::new(),
            plugin_auto_update_queue: VecDeque::new(),
            plugin_auto_update_active: None,
            plugin_permission_updates: Vec::new(),
            plugin_permission_banner_dismissed: false,
            settings_window_open: false,
            settings_window,
            preview_window_open: false,
            preview_window,
            preview_window_wrap: true,
            preview_window_scroll_offset: 0.0,
            preview_window_scroll_max: 0.0,
            preview_window_scroll_viewport: 0.0,
            preview_window_scroll_pending_reset: false,
            settings_notice: None,
            settings_pending_focus: None,
            settings_focus_request: None,
            settings_scroll_pending_top: false,
            modal_in_settings: false,
            settings_placement_dirty: false,
            settings_placement_since: None,
            settings_suppress_launcher_return: false,
            applications_filter: TextEdit::new(""),
            applications_visible: Vec::new(),
            managed_lists_cache: std::sync::RwLock::new(ManagedListsCache::default()),
            recording_hotkey: None,
            registered_entry_hotkeys: HashMap::new(),
            entry_hotkey_issues: Vec::new(),
            lib_mode: LibAddMode::None,
            lib_name: TextEdit::new(""),
            lib_target: TextEdit::new(""),
            lib_extra: TextEdit::new(""),
            currency,
            eval_history,
            locale,
            live_eval: None,
            live_eval_intent: None,
            live_intent_active: false,
            live_eval_generation: 0,
            live_eval_service,
            weather_cache,
            weather_inflight: HashSet::new(),
            weather_search_cache: HashMap::new(),
            weather_search_results: Vec::new(),
            weather_search_selected: 0,
            weather_search_generation: 0,
            weather_search_pending: false,
            weather_search_error: None,
            weather_city_query: TextEdit::new(""),
            weather_selected,
            weather_retained_snapshot: None,
            weather_return_query: String::new(),
            weather_error: None,
            weather_hero_prev: None,
            weather_hero_seen: None,
            weather_hero_token: 0,
            weather_stationary: false,
            weather_service,
            rem_base_draft,
            eval_currency_draft,
            eval_locale_draft,
            eval_tz_draft,
            eval_location_draft,
            panel_opacity_draft,
            font_scale_draft,
            appearance_edit_field: None,
            appearance_replace_pending: false,
            appearance_select_all_pending: false,
            list_scroll_offset: 0.0,
            list_scroll_max: 0.0,
            list_scroll_viewport: 0.0,
            list_scroll_measured: false,
            preview_scroll_offset: 0.0,
            preview_scroll_max: 0.0,
            preview_scroll_measured: false,
            settings_scroll_offset: 0.0,
            settings_scroll_max: 0.0,
            settings_scroll_measured: false,
            eval_hist_scroll_offset: 0.0,
            eval_hist_scroll_max: 0.0,
            eval_hist_scroll_measured: false,
            palette_scroll_offset: 0.0,
            palette_scroll_max: 0.0,
            palette_scroll_measured: false,
            palette_selected: 0,
            patch_notes_scroll_offset: 0.0,
            patch_notes_scroll_max: 0.0,
            patch_notes_scroll_measured: false,
            patch_notes_scroll_target: 0.0,
            panel_scroll_offset: 0.0,
            panel_scroll_max: 0.0,
            panel_scroll_measured: false,
            script_scroll_offset: 0.0,
            script_scroll_max: 0.0,
            script_scroll_measured: false,
            screen_ocr_scroll_offset: 0.0,
            screen_ocr_scroll_max: 0.0,
            screen_ocr_scroll_measured: false,
            list_fade_top: false,
            list_fade_bottom: false,
            list_scroll_thumb_offset: Live::new([0.0, 6.0]),
            preview_fade_top: false,
            preview_fade_bottom: false,
            preview_more: false,
            panel_fades: ScrollFades::default(),
            palette_fades: ScrollFades::default(),
            screen_ocr_fades: ScrollFades::default(),
            eval_hist_fades: ScrollFades::default(),
            script_fades: ScrollFades::default(),
            settings_fades: ScrollFades::default(),
            catalog,
            config_issues,
            windows: Vec::new(),
            window_count: 0,
            clipboard_count,
            apps_loading,
            paused,
            usage,
            paths,
            plugins: Vec::new(),
            plugin_issues: Vec::new(),
            plugin_indices: HashMap::new(),
            plugin_view: None,
            plugin_form_edits: BTreeMap::new(),
            plugin_capabilities: HashMap::new(),
            plugin_viz_phase: 0,
            plugin_toast_seq: 0,
            plugin_artwork: HashMap::new(),
            plugin_artwork_order: VecDeque::new(),
            plugin_artwork_pending: HashSet::new(),
            plugin_artwork_failed: HashSet::new(),
            plugin_artwork_generation: 0,
            marketplace_icons: HashMap::new(),
            marketplace_icon_order: VecDeque::new(),
            marketplace_icon_pending: HashSet::new(),
            marketplace_icon_failed: HashSet::new(),
            marketplace_icon_monochrome: HashSet::new(),
            plugin_icons: HashMap::new(),
            plugin_icons_monochrome: HashSet::new(),
            plugin_icon_mtimes: HashMap::new(),
            next_plugin_session_id: 1,
            plugin_oauth_in_flight: false,
            plugin_action_took_focus: false,
            plugins_initialized: false,
            hotkey,
            settings,
            local,
            commands_mtime: None,
            icons,
            icon_order: VecDeque::new(),
            icon_pending: HashSet::new(),
            icon_failed: HashSet::new(),
            clip_thumbs: HashMap::new(),
            clip_thumb_order: VecDeque::new(),
            clip_preview: None,
            clip_image_pending: HashSet::new(),
            clip_image_failed: HashSet::new(),
            clip_asset_generation: 0,
            clip_preview_sequence: 0,
            shortcuts_ready: false,
            shortcut_attempts: 0,
            files: Arc::new(Vec::new()),
            files_loading: false,
            file_scan_dirs_scanned: 0,
            file_scan_files_found: 0,
            file_scan_progress: Live::new(0.35),
            file_issues: Vec::new(),
            file_index_generation: 0,
            file_index_roots: Vec::new(),
            file_index_options: crate::file_index::FileScanOptions::default(),
            system_drives: crate::platform::system_index_roots(),
            file_privileged_routes: Vec::new(),
            file_privileged_loading: false,
            file_privileged_scanned_routes: Vec::new(),
            app_hotkey_missing_scans: HashMap::new(),
            privileged_files: Arc::new(Vec::new()),
            ocr_pending: HashSet::new(),
            ocr_failed: HashSet::new(),
            file_preview: None,
            file_preview_generation: 0,
            file_preview_path: None,
            local_writable: true,
            startup_enabled,
            path_browsing: false,
            usage_writable: true,
            search_service,
            search_generation: 0,
            search_pending: false,
            search_status_visible: false,
            search_pending_since: None,
            search_status_shown_at: None,
            search_status_hide_at: None,
            search_snapshot: None,
            snapshot_dirty: true,
            #[cfg(test)]
            snapshot_builds: 0,
            pending_reset: true,
            pending_selection: None,
            tab_switch_anim: false,
            update_checking: false,
            update_status: None,
            update_manual: false,
            update_installing: false,
            show_onboarding,
            onboarding_slide: 0,
            onboarding_direction: 0,
            onboarding_motion_started: None,
            onboarding_pulse: Live::new(1.0),
            onboarding_caret: Live::new(1.0),
            onboarding_hotkey_ok: false,
            aero: crate::aero::AeroBackdropState::default(),
            aero_raw_scene: crate::aero::AeroRawScene::None,
            freeze_clock: false,
            now: now_unix(),
        };
        state.reload_plugins();
        state.sync_timer_worker();
        state
    }

    /// Discovered plugins that are not disabled in local state.
    pub fn enabled_plugins(&self) -> Vec<DiscoveredPlugin> {
        self.plugins
            .iter()
            .filter(|plugin| {
                crate::plugins::plugin_enabled(&plugin.manifest.id, &self.local.disabled_plugins)
            })
            .cloned()
            .collect()
    }

    /// True when a discovered plugin is enabled in local state.
    pub fn plugin_is_enabled(&self, plugin_id: &str) -> bool {
        crate::plugins::plugin_enabled(plugin_id, &self.local.disabled_plugins)
    }

    /// Rediscover installed/dev plugins and reload their cached root-search indices.
    pub fn reload_plugins(&mut self) {
        // The signature decides whether running workers receive PluginHostRequest::Reload
        // and replace their session manifest. It must cover every manifest field the
        // worker relies on, including preferences: a preference-only edit (default,
        // kind, secret flag) changes the schema hash that grant enforcement checks
        // against, so a worker keeping the old manifest would deny freshly
        // re-consented grants while Settings shows them as confirmed.
        let old_sigs: Vec<_> = self
            .plugins
            .iter()
            .map(|plugin| {
                (
                    plugin.manifest.id.clone(),
                    plugin.manifest.version.clone(),
                    plugin.plugin_dir.clone(),
                    plugin.executable_path.clone(),
                    plugin.manifest.permissions.clone(),
                    plugin.manifest.commands.len(),
                    crate::plugins::preferences_reload_signature_hash(&plugin.manifest.preferences),
                )
            })
            .collect();
        let (plugins, issues) = self.host.discover_plugins();
        let new_sigs: Vec<_> = plugins
            .iter()
            .map(|plugin| {
                (
                    plugin.manifest.id.clone(),
                    plugin.manifest.version.clone(),
                    plugin.plugin_dir.clone(),
                    plugin.executable_path.clone(),
                    plugin.manifest.permissions.clone(),
                    plugin.manifest.commands.len(),
                    crate::plugins::preferences_reload_signature_hash(&plugin.manifest.preferences),
                )
            })
            .collect();
        self.plugins = plugins;
        self.plugin_issues = issues;
        if self.plugins_initialized && old_sigs != new_sigs {
            self.host.plugin_request(PluginHostRequest::Reload);
        }
        self.plugins_initialized = true;
        let ids: Vec<String> = self
            .plugins
            .iter()
            .map(|plugin| plugin.manifest.id.clone())
            .collect();
        let store = PluginStore::new(PluginPaths::from_state_paths(&self.paths));
        // Revoke directory-preference grants that no longer match the discovered
        // manifest schema. This runs at startup and after every install/update
        // (finish_marketplace_install reloads), so kind/secret/default changes -
        // including directory -> text -> directory round trips - revoke the prior
        // grant even when no permission check ran under the intermediate schema.
        // This is the only persistent revocation path driven by manifest schema:
        // permission checks fail closed in memory but never delete grants, because
        // their manifest slice may be a stale snapshot (see merge_preference_fs_vars).
        // Errors here are not surfaced; a missed revocation still fails closed at
        // check time (schema-hash mismatch means no injection).
        for plugin in &self.plugins {
            let _ =
                store.revoke_stale_dir_grants(&plugin.manifest.id, &plugin.manifest.preferences);
        }
        self.plugin_indices = store.load_all_indices(&ids).into_iter().collect();
        self.reload_plugin_icons();
        if self.shortcuts_ready {
            self.sync_entry_hotkeys();
        }
        self.invalidate_snapshot();
        if self.settings_tab == SettingsTab::Plugins {
            self.refresh_plugin_settings_drafts();
        }
    }

    fn preference_value_text(value: Option<&serde_json::Value>) -> String {
        match value {
            Some(serde_json::Value::String(text)) => text.clone(),
            Some(serde_json::Value::Bool(flag)) => flag.to_string(),
            Some(serde_json::Value::Number(number)) => number.to_string(),
            Some(other) => other.to_string(),
            None => String::new(),
        }
    }

    /// Rebuild Settings -> Plugins keyword and preference edit buffers from host state.
    pub fn refresh_plugin_settings_drafts(&mut self) {
        let plugins = self.plugins.clone();
        if self
            .plugin_settings_selected
            .as_ref()
            .is_none_or(|selected| !plugins.iter().any(|plugin| &plugin.manifest.id == selected))
        {
            self.plugin_settings_selected =
                plugins.first().map(|plugin| plugin.manifest.id.clone());
        }
        let mut keyword_edits = BTreeMap::new();
        let mut fs_root_statuses = BTreeMap::new();
        let mut pref_edits = BTreeMap::new();
        let mut pref_errors = BTreeMap::new();
        for plugin in &plugins {
            let plugin_id = plugin.manifest.id.as_str();
            for command in &plugin.manifest.commands {
                if command.mode != CommandMode::View {
                    continue;
                }
                let key = format!("{plugin_id}:{}", command.id);
                let value = crate::plugins::effective_plugin_keyword(
                    plugin_id,
                    command,
                    &self.local.view_keywords,
                    &self.local.plugin_keywords,
                )
                .unwrap_or_default();
                keyword_edits.insert(key, TextEdit::new(value));
            }
            let stored = match self.host.read_plugin_preferences(plugin_id) {
                Ok(stored) => stored,
                Err(err) => {
                    pref_errors.insert(plugin_id.to_owned(), err);
                    BTreeMap::new()
                }
            };
            let mut draft = PluginPreferenceDraft::default();
            for preference in &plugin.manifest.preferences {
                if preference.kind == runecall_plugin_proto::manifest::PreferenceKind::Checkbox {
                    let checked = stored
                        .get(&preference.key)
                        .or(preference.default.as_ref())
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false);
                    draft.checked.insert(preference.key.clone(), checked);
                } else {
                    let text = Self::preference_value_text(
                        stored.get(&preference.key).or(preference.default.as_ref()),
                    );
                    draft
                        .baseline_text
                        .insert(preference.key.clone(), text.clone());
                    draft
                        .text
                        .insert(preference.key.clone(), TextEdit::new(text));
                }
            }
            pref_edits.insert(plugin_id.to_owned(), draft);
            let statuses = self
                .host
                .read_plugin_fs_root_statuses(
                    plugin_id,
                    &plugin.manifest.preferences,
                    &plugin.manifest.permissions.fs_read,
                )
                .unwrap_or_default();
            if !statuses.is_empty() {
                fs_root_statuses.insert(plugin_id.to_owned(), statuses);
            }
        }
        self.plugin_keyword_edits = keyword_edits;
        self.plugin_pref_edits = pref_edits;
        self.plugin_pref_errors = pref_errors;
        self.plugin_fs_root_statuses = fs_root_statuses;
    }

    pub fn plugin_pref_text_mut(&mut self, plugin_id: &str, key: &str) -> &mut TextEdit {
        self.plugin_pref_edits
            .entry(plugin_id.to_owned())
            .or_default()
            .text
            .entry(key.to_owned())
            .or_insert_with(|| TextEdit::new(""))
    }

    pub fn plugin_pref_checked_mut(&mut self, plugin_id: &str, key: &str) -> &mut bool {
        self.plugin_pref_edits
            .entry(plugin_id.to_owned())
            .or_default()
            .checked
            .entry(key.to_owned())
            .or_insert(false)
    }

    pub fn reload_plugins_from_settings(&mut self) {
        self.reload_plugins();
        self.refresh_plugin_settings_drafts();
        self.settings_notice = Some(Notice::info("Reloaded plugins"));
    }

    pub fn set_plugin_settings_subtab(
        &mut self,
        tab: crate::model::PluginSettingsSubTab,
        tx: &mut Tx,
    ) {
        self.plugin_settings_subtab = tab;
        self.plugin_uninstall_confirm = None;
        self.marketplace_confirm_install = None;
        self.settings_notice = None;
        if tab == crate::model::PluginSettingsSubTab::Marketplace {
            // A deliberate return to Marketplace retries failed artwork; pending and successful
            // requests remain deduplicated, and invalid URLs are still bounded by the failure set.
            self.marketplace_icon_failed.clear();
            self.ensure_marketplace_loaded(tx);
        }
    }

    pub fn toggle_plugin_card_expanded(&mut self, plugin_id: &str) {
        if !self.expanded_plugin_cards.remove(plugin_id) {
            self.expanded_plugin_cards.insert(plugin_id.to_owned());
        }
    }

    fn focus_plugin_card_editor(&mut self, plugin_id: &str, focus_key: String, tx: &mut Tx) {
        // Badge activation always opens the card; it must never toggle an already expanded card
        // shut. The owning editor mounts in the next frame, so defer focus until its key exists.
        // A previously mounted editor can retain `TextEdit::focused` while its card is collapsed.
        // Clear this plugin's text models so a remounted keyword or preference field cannot
        // outrank the explicitly requested command editor when all rows mount together.
        let keyword_prefix = format!("{plugin_id}:");
        for (key, edit) in &mut self.plugin_keyword_edits {
            if key.starts_with(&keyword_prefix) {
                edit.focused = false;
            }
        }
        if let Some(draft) = self.plugin_pref_edits.get_mut(plugin_id) {
            for edit in draft.text.values_mut() {
                edit.focused = false;
            }
        }
        self.expanded_plugin_cards.insert(plugin_id.to_owned());
        tx.focus_when_shown_in(format!("plugin-card-{plugin_id}"), focus_key, true);
        self.animate_if_enabled(tx);
    }

    pub fn edit_plugin_keyword_from_card(
        &mut self,
        plugin_id: &str,
        command_id: &str,
        tx: &mut Tx,
    ) {
        let focus_key = format!("plugin-keyword-input-{plugin_id}-{command_id}");
        self.focus_plugin_card_editor(plugin_id, focus_key, tx);
    }

    pub fn record_plugin_hotkey_from_card(
        &mut self,
        plugin_id: &str,
        command_id: &str,
        tx: &mut Tx,
    ) {
        let focus_key = format!("plugin-hotkey-{plugin_id}-{command_id}-record");
        self.focus_plugin_card_editor(plugin_id, focus_key, tx);
    }

    pub fn ensure_marketplace_loaded(&mut self, tx: &mut Tx) {
        if self.settings_tab != SettingsTab::Plugins
            || self.plugin_settings_subtab != crate::model::PluginSettingsSubTab::Marketplace
        {
            return;
        }
        if !self.marketplace_loaded && !self.marketplace_loading {
            self.refresh_marketplace(tx);
        }
    }

    pub fn refresh_marketplace(&mut self, tx: &mut Tx) {
        if self.marketplace_loading {
            return;
        }
        self.marketplace_loading = true;
        self.marketplace_error = None;
        self.marketplace_confirm_install = None;
        self.marketplace_status = None;
        let url = self.settings.plugin_registry_url.clone();
        self.host.spawn_plugin_registry_fetch(&url);
        self.animate_if_enabled(tx);
    }

    pub fn toggle_auto_update_plugins(&mut self, tx: &mut Tx) {
        self.settings.auto_update_plugins = !self.settings.auto_update_plugins;
        if let Some(err) = self.persist_settings() {
            self.settings_notice = Some(Notice::error(err));
        }
        if self.settings.auto_update_plugins {
            self.pump_plugin_auto_update_queue(tx);
        } else {
            // Disabling automatic updates must not cancel an explicit manual check that is
            // already draining its authorized IDs.
            self.plugin_auto_update_queue
                .retain(|id| self.plugin_manual_update_ids.contains(id));
        }
    }

    pub fn start_plugin_auto_update_check(&mut self) {
        if !self.settings.auto_update_plugins
            || self.marketplace_loading
            || self.plugin_manual_update_check_active
        {
            return;
        }
        if !self.plugins.iter().any(|plugin| !plugin.is_dev) {
            return;
        }
        self.plugin_auto_update_check_active = true;
        self.marketplace_loading = true;
        let url = self.settings.plugin_registry_url.clone();
        self.host.spawn_plugin_registry_fetch(&url);
    }

    /// Include verified Marketplace plugins in an explicit app-update check. If a registry
    /// fetch is already running, attach the manual intent to it instead of issuing a duplicate
    /// request; its completion will then use the manual authorization path. Registry and install
    /// workers are independent, so an install in flight does not drop the check: authorized
    /// installs remain queued until the existing busy-plugin guard clears.
    pub fn start_manual_plugin_update_check(&mut self, tx: &mut Tx) {
        if !self.plugins.iter().any(|plugin| !plugin.is_dev)
            || self.plugin_manual_update_check_active
            || !self.plugin_manual_update_ids.is_empty()
        {
            return;
        }
        // Retire manual-owned notices from an earlier drained check before starting a new one.
        // The ownership comparison leaves newer unrelated Marketplace notices intact. Repeated
        // checks while work is pending returned above and keep their notice.
        self.clear_manual_update_status();
        self.plugin_manual_update_check_active = true;
        if self.marketplace_busy_plugin.is_some() {
            // Make the otherwise easy-to-miss concurrent check visible in Settings immediately.
            self.plugin_manual_update_status_active = true;
            self.marketplace_status = Some(Notice::info(MANUAL_UPDATE_CHECKING_STATUS));
        }
        if self.marketplace_loading {
            return;
        }
        self.marketplace_loading = true;
        let url = self.settings.plugin_registry_url.clone();
        self.host.spawn_plugin_registry_fetch(&url);
        self.animate_if_enabled(tx);
    }

    pub fn review_plugin_permission_update(&mut self, plugin_id: &str, tx: &mut Tx) {
        self.open_settings_window(Some(SettingsTab::Plugins), tx);
        self.set_plugin_settings_subtab(crate::model::PluginSettingsSubTab::Marketplace, tx);
        self.request_marketplace_install_review(plugin_id);
        self.animate_if_enabled(tx);
    }

    pub fn dismiss_plugin_permission_banner(&mut self) {
        self.plugin_permission_banner_dismissed = true;
    }

    fn evaluate_plugin_updates(
        &mut self,
        trigger_auto_install: bool,
        manual_update: bool,
        tx: &mut Tx,
    ) {
        let mut permission_updates = Vec::new();
        let mut auto_queue = Vec::new();
        for installed in &self.plugins {
            if installed.is_dev {
                continue;
            }
            let Some(candidate) = self
                .marketplace_plugins
                .iter()
                .find(|plugin| plugin.id == installed.manifest.id)
            else {
                continue;
            };
            if !crate::plugins::marketplace::version_is_newer(
                &installed.manifest.version,
                &candidate.version,
            ) {
                continue;
            }
            let Some(artifact) = candidate.artifact_for_current_platform() else {
                continue;
            };
            if crate::plugins::marketplace::validate_marketplace_url(&artifact.url).is_err() {
                continue;
            }
            let installed_surface =
                crate::plugins::marketplace::ApprovedPluginSurface::from_manifest(
                    &installed.manifest,
                );
            let added = crate::plugins::marketplace::newly_added_permission_surface(
                &installed_surface,
                &candidate.permissions,
                candidate.preferences.as_deref(),
            );
            let verified = crate::plugins::marketplace::is_verified_marketplace_plugin(
                &self.settings.plugin_registry_url,
                candidate,
            );
            if !added.is_empty() {
                // A permission increase always leaves the manual/automatic install path and
                // uses the existing review banner, even if this ID was previously authorized.
                self.plugin_manual_update_ids.remove(&candidate.id);
                permission_updates.push(
                    crate::plugins::marketplace::PendingPluginPermissionUpdate {
                        plugin_id: candidate.id.clone(),
                        plugin_name: if candidate.name.trim().is_empty() {
                            installed.manifest.name.clone()
                        } else {
                            candidate.name.clone()
                        },
                        current_version: installed.manifest.version.clone(),
                        new_version: candidate.version.clone(),
                        added_permissions: added,
                    },
                );
            } else if verified
                && (manual_update || (trigger_auto_install && self.settings.auto_update_plugins))
            {
                if manual_update {
                    self.plugin_manual_update_ids.insert(candidate.id.clone());
                }
                auto_queue.push(candidate.id.clone());
            }
        }
        if permission_updates != self.plugin_permission_updates && !permission_updates.is_empty() {
            self.plugin_permission_banner_dismissed = false;
        }
        self.plugin_permission_updates = permission_updates;
        for id in auto_queue {
            if !self.plugin_auto_update_queue.contains(&id)
                && self.plugin_auto_update_active.as_deref() != Some(id.as_str())
            {
                self.plugin_auto_update_queue.push_back(id);
            }
        }
        self.pump_plugin_auto_update_queue(tx);
    }

    fn pump_plugin_auto_update_queue(&mut self, tx: &mut Tx) {
        if self.marketplace_busy_plugin.is_some()
            || (!self.settings.auto_update_plugins && self.plugin_manual_update_ids.is_empty())
        {
            return;
        }
        let Some(plugins_dir) = self.paths.plugins_dir.clone() else {
            return;
        };
        let manual_only = !self.settings.auto_update_plugins;
        let mut deferred = VecDeque::new();
        while let Some(plugin_id) = self.plugin_auto_update_queue.pop_front() {
            let manual = self.plugin_manual_update_ids.contains(&plugin_id);
            if manual_only && !manual {
                // Keep automatic entries queued for a future re-enable, but never let a manual
                // check authorize them while the setting is off.
                deferred.push_back(plugin_id);
                continue;
            }
            let request = (|| {
                let plugin = self
                    .marketplace_plugins
                    .iter()
                    .find(|plugin| plugin.id == plugin_id)
                    .cloned()?;
                let installed = self
                    .plugins
                    .iter()
                    .find(|installed| installed.manifest.id == plugin.id && !installed.is_dev)?;
                let installed_surface =
                    crate::plugins::marketplace::ApprovedPluginSurface::from_manifest(
                        &installed.manifest,
                    );
                if !crate::plugins::marketplace::is_verified_marketplace_plugin(
                    &self.settings.plugin_registry_url,
                    &plugin,
                ) || !crate::plugins::marketplace::version_is_newer(
                    &installed.manifest.version,
                    &plugin.version,
                ) || !crate::plugins::marketplace::newly_added_permission_surface(
                    &installed_surface,
                    &plugin.permissions,
                    plugin.preferences.as_deref(),
                )
                .is_empty()
                    || !crate::plugins::valid_plugin_id(&plugin.id)
                {
                    return None;
                }
                let artifact = plugin.artifact_for_current_platform().cloned()?;
                crate::plugins::marketplace::validate_marketplace_url(&artifact.url).ok()?;
                Some(crate::plugins::marketplace::MarketplaceInstallRequest {
                    plugin_id: plugin.id,
                    expected_version: Some(plugin.version),
                    max_allowed_surface: Some(installed_surface),
                    url: artifact.url,
                    sha256: artifact.sha256,
                    plugins_dir: plugins_dir.clone(),
                })
            })();
            let Some(request) = request else {
                // Metadata may have changed since the queue was filled. Revalidation fails
                // closed, including for an ID authorized by a manual check.
                self.plugin_manual_update_ids.remove(&plugin_id);
                continue;
            };
            self.marketplace_busy_plugin = Some(request.plugin_id.clone());
            self.plugin_auto_update_active = Some(request.plugin_id.clone());
            self.host.spawn_plugin_install(request);
            self.animate_if_enabled(tx);
            break;
        }
        self.plugin_auto_update_queue.extend(deferred);
        self.clear_drained_manual_update_ids();
        self.clear_manual_update_status_if_drained();
    }

    /// The registry intent and its authorized IDs form one manual status lifecycle. IDs remain
    /// present while their installs are active or queued, and are removed as each install ends.
    fn manual_update_work_pending(&self) -> bool {
        self.plugin_manual_update_check_active || !self.plugin_manual_update_ids.is_empty()
    }

    fn manual_update_status_pending(&self) -> bool {
        self.plugin_manual_update_status_active
            && self.manual_update_work_pending()
            && self
                .marketplace_status
                .as_ref()
                .is_some_and(|notice| notice.text.as_str() == MANUAL_UPDATE_CHECKING_STATUS)
    }

    fn clear_manual_update_checking_status(&mut self) {
        self.plugin_manual_update_status_active = false;
        if self
            .marketplace_status
            .as_ref()
            .is_some_and(|notice| notice.text.as_str() == MANUAL_UPDATE_CHECKING_STATUS)
        {
            self.marketplace_status = None;
        }
    }

    /// Release manual-owned current or terminal notices without erasing a newer unrelated one.
    fn clear_manual_update_status(&mut self) {
        self.clear_manual_update_checking_status();
        if let Some(terminal) = self.plugin_manual_update_terminal_status.take()
            && self.marketplace_status.as_ref() == Some(&terminal)
        {
            self.marketplace_status = None;
        }
    }

    fn clear_manual_update_status_if_drained(&mut self) {
        if self.plugin_manual_update_status_active && !self.manual_update_work_pending() {
            // Terminal notices remain visible until a later explicit check retires them.
            self.clear_manual_update_checking_status();
        }
    }

    fn clear_drained_manual_update_ids(&mut self) {
        if !self.plugin_manual_update_check_active
            && !self.marketplace_loading
            && self.plugin_auto_update_active.is_none()
            && self.plugin_auto_update_queue.is_empty()
        {
            self.plugin_manual_update_ids.clear();
        }
    }

    pub fn finish_marketplace_registry_fetch(
        &mut self,
        result: Result<String, String>,
        tx: &mut Tx,
    ) {
        let was_auto_check = std::mem::take(&mut self.plugin_auto_update_check_active);
        let was_manual_check = std::mem::take(&mut self.plugin_manual_update_check_active);
        let report_errors = was_manual_check || !was_auto_check;
        self.marketplace_loading = false;
        self.marketplace_confirm_install = None;
        match result {
            Ok(raw) => match crate::plugins::marketplace::parse_registry_index(&raw) {
                Ok(index) => {
                    self.marketplace_loaded = true;
                    self.marketplace_plugins = index.plugins;
                    self.marketplace_error = None;
                    let _ = self.host.write_plugin_registry_cache(&raw);
                    self.evaluate_plugin_updates(was_auto_check, was_manual_check, tx);
                    if was_manual_check {
                        if !self.plugin_permission_updates.is_empty() {
                            self.host.show_hud_for(
                                "Plugin review required",
                                "Permission changes need review in Settings",
                                crate::hud::UPDATE_TOAST_DURATION,
                            );
                        } else if !self.manual_update_work_pending() {
                            let notice = Notice::success("No verified plugin updates to install");
                            self.marketplace_status = Some(notice.clone());
                            self.plugin_manual_update_terminal_status = Some(notice);
                            self.host.show_hud_for(
                                "Plugin update check complete",
                                "No verified updates to install",
                                crate::hud::UPDATE_TOAST_DURATION,
                            );
                        }
                    }
                }
                Err(err) => {
                    if report_errors {
                        self.marketplace_loaded = true;
                        self.marketplace_error =
                            Some(format!("Could not parse plugin registry: {err}"));
                    }
                }
            },
            Err(fetch_err) => {
                if report_errors {
                    self.marketplace_loaded = true;
                }
                match self.host.read_plugin_registry_cache() {
                    Ok(Some(raw)) => {
                        match crate::plugins::marketplace::parse_registry_index(&raw) {
                            Ok(index) => {
                                self.marketplace_plugins = index.plugins;
                                // As with startup auto-checks, cached offline metadata can
                                // surface review banners but never authorizes an install.
                                self.evaluate_plugin_updates(false, false, tx);
                                if report_errors {
                                    self.marketplace_error = Some(format!(
                                        "Offline - showing cached catalog: {fetch_err}"
                                    ));
                                }
                            }
                            Err(cache_err) => {
                                if report_errors {
                                    self.marketplace_error = Some(format!(
                                        "Could not reach marketplace ({fetch_err}); cached catalog is invalid: {cache_err}"
                                    ));
                                }
                            }
                        }
                    }
                    Ok(None) => {
                        if report_errors {
                            self.marketplace_error =
                                Some(format!("Could not reach marketplace: {fetch_err}"));
                        }
                    }
                    Err(cache_err) => {
                        if report_errors {
                            self.marketplace_error = Some(format!(
                                "Could not reach marketplace ({fetch_err}); cache unavailable: {cache_err}"
                            ));
                        }
                    }
                }
            }
        }
        if was_manual_check && let Some(error) = self.marketplace_error.clone() {
            self.host.show_hud_for(
                "Could not check plugin updates",
                &error,
                crate::hud::UPDATE_TOAST_DURATION,
            );
        }
        self.clear_drained_manual_update_ids();
        if was_manual_check && self.marketplace_error.is_some() {
            // Registry errors already have a dedicated error banner and HUD. Do not leave the
            // manual in-progress notice behind as though the check were still running.
            self.clear_manual_update_status();
        } else {
            self.clear_manual_update_status_if_drained();
        }
        self.animate_if_enabled(tx);
    }

    pub fn request_marketplace_install_review(&mut self, plugin_id: &str) {
        if self.marketplace_busy_plugin.is_some() {
            self.marketplace_status = Some(Notice::info("Another plugin is currently installing"));
            return;
        }
        self.marketplace_confirm_install = Some(plugin_id.to_owned());
        self.marketplace_status = None;
    }

    pub fn cancel_marketplace_install(&mut self) {
        self.marketplace_confirm_install = None;
    }

    pub fn confirm_marketplace_install(&mut self, plugin_id: &str, tx: &mut Tx) {
        if self.marketplace_busy_plugin.is_some() {
            self.marketplace_status = Some(Notice::info("Another plugin is currently installing"));
            return;
        }
        let Some(plugin) = self
            .marketplace_plugins
            .iter()
            .find(|plugin| plugin.id == plugin_id)
            .cloned()
        else {
            return;
        };
        if self
            .plugins
            .iter()
            .any(|installed| installed.manifest.id == plugin_id && installed.is_dev)
        {
            self.marketplace_confirm_install = None;
            self.marketplace_status = Some(Notice::info(
                "This plugin is loaded from a Dev Folder and cannot be overwritten",
            ));
            return;
        }
        if !crate::plugins::valid_plugin_id(&plugin.id) {
            self.marketplace_confirm_install = None;
            self.marketplace_status = Some(Notice::error("Marketplace plugin ID is invalid"));
            return;
        }
        let Some(artifact) = plugin.artifact_for_current_platform().cloned() else {
            self.marketplace_confirm_install = None;
            self.marketplace_status = Some(Notice::error(format!(
                "No Marketplace build is available for {}",
                crate::plugins::marketplace::current_target_key()
            )));
            return;
        };
        if let Err(err) = crate::plugins::marketplace::validate_marketplace_url(&artifact.url) {
            self.marketplace_confirm_install = None;
            self.marketplace_status = Some(Notice::error(format!(
                "Marketplace artifact URL is invalid: {err}"
            )));
            return;
        }
        let Some(plugins_dir) = self.paths.plugins_dir.clone() else {
            self.marketplace_confirm_install = None;
            self.marketplace_status = Some(Notice::error("Plugins directory is unavailable"));
            return;
        };
        self.marketplace_confirm_install = None;
        self.marketplace_status = None;
        self.marketplace_busy_plugin = Some(plugin.id.clone());
        let approved_surface =
            crate::plugins::marketplace::ApprovedPluginSurface::from_registry(&plugin);
        self.host
            .spawn_plugin_install(crate::plugins::marketplace::MarketplaceInstallRequest {
                plugin_id: plugin.id,
                expected_version: Some(plugin.version),
                // The user approved exactly what the registry advertised on the review
                // card; extraction verifies the archive matches that surface, including
                // any declared preference schema.
                max_allowed_surface: Some(approved_surface),
                url: artifact.url,
                sha256: artifact.sha256,
                plugins_dir,
            });
        self.animate_if_enabled(tx);
    }

    pub fn finish_marketplace_install(
        &mut self,
        plugin_id: String,
        result: Result<PathBuf, String>,
        tx: &mut Tx,
    ) {
        let was_auto = self.plugin_auto_update_active.take().as_deref() == Some(plugin_id.as_str());
        let was_manual = self.plugin_manual_update_ids.remove(&plugin_id);
        // Once this completion removes its ID, any remaining fetch/IDs mean manual work is still
        // pending. Do not let a non-pump success replace that notice; the final drain can publish
        // its own terminal outcome.
        let preserve_manual_status = self.manual_update_status_pending();
        self.marketplace_busy_plugin = None;
        self.marketplace_confirm_install = None;
        match result {
            Err(err) => {
                // Surface failures for auto-updates too: a held-back update (for example
                // one whose archive adds permissions or changes the directory-preference
                // schema) must be visible instead of failing silently. Manual updates keep
                // their existing error wording and status lifecycle.
                let prefix = if was_auto && !was_manual {
                    "Auto-update held back"
                } else {
                    "Could not install"
                };
                let notice = Notice::error(format!("{prefix} {plugin_id}: {err}"));
                if !was_auto || was_manual {
                    // An error is a terminal outcome and takes precedence over the transient
                    // manual notice; a later successful drain must not erase it.
                    self.plugin_manual_update_status_active = false;
                    self.plugin_manual_update_terminal_status = if was_manual {
                        Some(notice.clone())
                    } else {
                        None
                    };
                    if was_manual {
                        self.host.show_hud_for(
                            "Could not update plugin",
                            &err,
                            crate::hud::UPDATE_TOAST_DURATION,
                        );
                    }
                }
                self.marketplace_status = Some(notice);
            }
            Ok(_path) => {
                self.reload_plugins();
                self.plugin_permission_updates
                    .retain(|update| update.plugin_id != plugin_id);
                let installed_info = self
                    .plugins
                    .iter()
                    .find(|plugin| plugin.manifest.id == plugin_id)
                    .map(|plugin| {
                        (
                            plugin.manifest.name.clone(),
                            plugin.manifest.version.clone(),
                        )
                    });
                if was_auto {
                    if let Some((name, version)) = installed_info {
                        self.host
                            .show_hud("Plugin updated", &format!("Updated {name} to v{version}"));
                    }
                } else if !preserve_manual_status {
                    self.plugin_manual_update_status_active = false;
                    let version = installed_info.map(|(_, version)| version);
                    let notice = Notice::success(match version {
                        Some(version) => format!("Installed {plugin_id} v{version}"),
                        None => format!("Installed {plugin_id}"),
                    });
                    self.plugin_manual_update_terminal_status = if was_manual {
                        Some(notice.clone())
                    } else {
                        None
                    };
                    self.marketplace_status = Some(notice);
                }
                if self.visible {
                    self.recompute(false);
                }
            }
        }
        self.pump_plugin_auto_update_queue(tx);
        self.clear_manual_update_status_if_drained();
        self.animate_if_enabled(tx);
    }

    pub fn toggle_plugin_pref_checkbox(&mut self, plugin_id: &str, key: &str) {
        let checked = self.plugin_pref_checked_mut(plugin_id, key);
        *checked = !*checked;
    }

    pub fn set_plugin_pref_text(&mut self, plugin_id: &str, key: &str, value: &str) {
        self.plugin_pref_text_mut(plugin_id, key).text = value.to_owned();
    }

    pub fn plugin_keyword_error(&self, plugin_id: &str, command_id: &str) -> Option<String> {
        let key = format!("{plugin_id}:{command_id}");
        let raw = self
            .plugin_keyword_edits
            .get(&key)
            .map(|edit| edit.text.as_str())
            .unwrap_or("");
        match crate::plugins::validate_plugin_keyword_edit(
            plugin_id,
            command_id,
            raw,
            &self.plugins,
            &self.local.view_keywords,
            &self.local.plugin_keywords,
        ) {
            Err(err) => Some(err),
            Ok(Some(keyword))
                if self
                    .local
                    .aliases
                    .values()
                    .any(|alias| alias.eq_ignore_ascii_case(&keyword)) =>
            {
                Some(format!("`{keyword}` is already used as a custom alias"))
            }
            _ => None,
        }
    }

    pub fn save_plugin_keyword(&mut self, plugin_id: &str, command_id: &str, tx: &mut Tx) {
        if let Some(error) = self.plugin_keyword_error(plugin_id, command_id) {
            self.settings_notice = Some(Notice::error(error));
            return;
        }
        let key = format!("{plugin_id}:{command_id}");
        let raw = self
            .plugin_keyword_edits
            .get(&key)
            .map(|edit| edit.text.trim().to_ascii_lowercase())
            .unwrap_or_default();
        let default = self
            .plugins
            .iter()
            .find(|plugin| plugin.manifest.id == plugin_id)
            .and_then(|plugin| {
                plugin
                    .manifest
                    .commands
                    .iter()
                    .find(|command| command.id == command_id)
            })
            .and_then(|command| command.keyword.clone());
        if !raw.is_empty() && default.as_deref() == Some(raw.as_str()) {
            self.local.plugin_keywords.remove(&key);
        } else {
            self.local.plugin_keywords.insert(key.clone(), raw.clone());
        }
        if let Some(edit) = self.plugin_keyword_edits.get_mut(&key) {
            edit.text = raw;
        }
        match self.persist_local_checked() {
            Err(err) => self.settings_notice = Some(Notice::error(err)),
            Ok(()) => {
                self.invalidate_snapshot();
                if self.visible {
                    self.recompute(false);
                }
                self.settings_notice =
                    Some(Notice::success(format!("Keyword updated for {command_id}")));
            }
        }
        let _ = tx;
    }

    pub fn reset_plugin_keyword(&mut self, plugin_id: &str, command_id: &str, tx: &mut Tx) {
        let key = format!("{plugin_id}:{command_id}");
        self.local.plugin_keywords.remove(&key);
        let default = self
            .plugins
            .iter()
            .find(|plugin| plugin.manifest.id == plugin_id)
            .and_then(|plugin| {
                plugin
                    .manifest
                    .commands
                    .iter()
                    .find(|command| command.id == command_id)
            })
            .and_then(|command| {
                crate::plugins::effective_plugin_keyword(
                    plugin_id,
                    command,
                    &self.local.view_keywords,
                    &self.local.plugin_keywords,
                )
            })
            .unwrap_or_default();
        if let Some(edit) = self.plugin_keyword_edits.get_mut(&key) {
            edit.text = default;
        }
        match self.persist_local_checked() {
            Err(err) => self.settings_notice = Some(Notice::error(err)),
            Ok(()) => {
                self.invalidate_snapshot();
                if self.visible {
                    self.recompute(false);
                }
                self.settings_notice =
                    Some(Notice::success(format!("Keyword reset for {command_id}")));
            }
        }
        let _ = tx;
    }

    pub fn toggle_plugin_enabled(&mut self, plugin_id: &str, tx: &mut Tx) {
        let was_enabled = self.plugin_is_enabled(plugin_id);
        let previous = self.local.disabled_plugins.clone();
        if was_enabled {
            if !self.local.disabled_plugins.iter().any(|id| id == plugin_id) {
                self.local.disabled_plugins.push(plugin_id.to_owned());
            }
            self.local.disabled_plugins.sort();
            self.local.disabled_plugins.dedup();
        } else {
            self.local.disabled_plugins.retain(|id| id != plugin_id);
        }
        if let Err(err) = self.persist_local_checked() {
            self.local.disabled_plugins = previous;
            self.settings_notice = Some(Notice::error(err));
            return;
        }
        if was_enabled {
            self.host.plugin_request(PluginHostRequest::StopPlugin {
                plugin_id: plugin_id.to_owned(),
            });
            if self.subview == Some(SubView::Plugin)
                && self
                    .plugin_view
                    .as_ref()
                    .is_some_and(|view| view.plugin_id == plugin_id)
            {
                self.close_subview(tx);
            }
        }
        self.sync_entry_hotkeys();
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
        self.settings_notice = Some(Notice::info(if was_enabled {
            format!("{plugin_id} disabled")
        } else {
            format!("{plugin_id} enabled")
        }));
    }

    pub fn restart_plugin(&mut self, plugin_id: &str) {
        self.host.plugin_request(PluginHostRequest::RestartPlugin {
            plugin_id: plugin_id.to_owned(),
        });
        self.settings_notice = Some(Notice::info(format!("Restarting {plugin_id}")));
    }

    pub fn request_uninstall_plugin(&mut self, plugin_id: &str, tx: &mut Tx) {
        if self.plugin_uninstall_confirm.as_deref() != Some(plugin_id) {
            self.plugin_uninstall_confirm = Some(plugin_id.to_owned());
            self.settings_notice = Some(Notice::info(
                "Click Uninstall again to confirm removing this plugin and its local data",
            ));
            return;
        }
        self.plugin_uninstall_confirm = None;
        match self.host.uninstall_plugin(plugin_id) {
            Err(err) => {
                self.settings_notice =
                    Some(Notice::error(format!("Could not uninstall plugin: {err}")));
            }
            Ok(()) => {
                self.local.disabled_plugins.retain(|id| id != plugin_id);
                let prefix = format!("{plugin_id}:");
                self.local
                    .plugin_keywords
                    .retain(|key, _| !key.starts_with(&prefix));
                self.local
                    .plugin_hotkeys
                    .retain(|key, _| !key.starts_with(&prefix));
                self.plugin_keyword_edits
                    .retain(|key, _| !key.starts_with(&prefix));
                self.plugin_pref_edits.remove(plugin_id);
                self.plugin_pref_errors.remove(plugin_id);
                self.expanded_plugin_cards.remove(plugin_id);
                if self.hovered_plugin_expand.as_deref() == Some(plugin_id) {
                    self.hovered_plugin_expand = None;
                }
                if self.subview == Some(SubView::Plugin)
                    && self
                        .plugin_view
                        .as_ref()
                        .is_some_and(|view| view.plugin_id == plugin_id)
                {
                    self.close_subview(tx);
                }
                if let Err(err) = self.persist_local_checked() {
                    self.settings_notice = Some(Notice::error(err));
                } else {
                    self.settings_notice =
                        Some(Notice::success(format!("Uninstalled {plugin_id}")));
                }
                self.reload_plugins();
                self.sync_entry_hotkeys();
                self.refresh_plugin_settings_drafts();
                if self.visible {
                    self.recompute(false);
                }
            }
        }
    }

    pub fn save_plugin_preferences(&mut self, plugin_id: &str) {
        if let Some(err) = self.plugin_pref_errors.get(plugin_id) {
            self.settings_notice = Some(Notice::error(format!(
                "Preferences could not be loaded: {err}"
            )));
            return;
        }
        let Some(plugin) = self
            .plugins
            .iter()
            .find(|plugin| plugin.manifest.id == plugin_id)
            .cloned()
        else {
            return;
        };
        let draft = self
            .plugin_pref_edits
            .get(plugin_id)
            .cloned()
            .unwrap_or_default();
        let mut values = BTreeMap::new();
        let mut secret_keys = Vec::new();
        // Directory preferences only earn a user-selection grant when the field has a
        // refreshed baseline (proving an actual Settings session loaded it) AND the
        // user changed the text from that baseline. Mutation-created drafts have no
        // baselines, so they can never launder author defaults into grants. Untouched
        // saves persist values but record no grants.
        let mut dir_grants = BTreeMap::new();
        for preference in &plugin.manifest.preferences {
            if preference.kind == runecall_plugin_proto::manifest::PreferenceKind::Checkbox {
                let value = draft
                    .checked
                    .get(&preference.key)
                    .copied()
                    .or_else(|| {
                        preference
                            .default
                            .as_ref()
                            .and_then(serde_json::Value::as_bool)
                    })
                    .unwrap_or(false);
                values.insert(preference.key.clone(), serde_json::Value::Bool(value));
            } else {
                let value = draft
                    .text
                    .get(&preference.key)
                    .map(|edit| edit.text.clone())
                    .unwrap_or_else(|| Self::preference_value_text(preference.default.as_ref()));
                if preference.is_effective_secret() {
                    secret_keys.push(preference.key.clone());
                } else if preference.kind
                    == runecall_plugin_proto::manifest::PreferenceKind::Directory
                    && let Some(baseline) = draft.baseline_text.get(&preference.key)
                    && value != *baseline
                {
                    dir_grants.insert(
                        preference.key.clone(),
                        crate::plugins::store::DirectoryGrantInput {
                            value: value.clone(),
                            schema_hash: crate::plugins::directory_preference_schema_hash(
                                preference,
                            ),
                        },
                    );
                }
                values.insert(preference.key.clone(), serde_json::Value::String(value));
            }
        }
        match self
            .host
            .write_plugin_preferences(plugin_id, &values, &secret_keys, &dir_grants)
        {
            Err(err) => {
                self.settings_notice =
                    Some(Notice::error(format!("Could not save preferences: {err}")));
            }
            Ok(()) => {
                self.settings_notice = Some(Notice::success(format!(
                    "Saved preferences for {plugin_id}"
                )));
                self.finish_plugin_preference_change(
                    plugin_id,
                    &plugin.manifest.preferences,
                    &plugin.manifest.permissions.fs_read,
                );
            }
        }
    }

    /// Shared post-change handling for preference saves and explicit directory-grant
    /// confirmations: move baselines forward (only for keys that already had a
    /// refreshed baseline, preserving grant provenance), invalidate all plugin artwork
    /// so folder changes cannot show stale images or stale failures, and refresh the
    /// resolved root statuses shown in Settings.
    fn finish_plugin_preference_change(
        &mut self,
        plugin_id: &str,
        preferences: &[runecall_plugin_proto::manifest::PreferenceSpec],
        fs_read: &[String],
    ) {
        if let Some(draft) = self.plugin_pref_edits.get_mut(plugin_id) {
            let baselined_keys: Vec<String> = draft.baseline_text.keys().cloned().collect();
            for key in baselined_keys {
                if let Some(edit) = draft.text.get(&key) {
                    draft.baseline_text.insert(key, edit.text.clone());
                }
            }
        }
        self.plugin_artwork.clear();
        self.plugin_artwork_order.clear();
        self.plugin_artwork_pending.clear();
        self.plugin_artwork_failed.clear();
        self.plugin_artwork_generation = self.plugin_artwork_generation.wrapping_add(1);
        self.host
            .cancel_plugin_artwork(self.plugin_artwork_generation);
        let statuses = self
            .host
            .read_plugin_fs_root_statuses(plugin_id, preferences, fs_read)
            .unwrap_or_default();
        if statuses.is_empty() {
            self.plugin_fs_root_statuses.remove(plugin_id);
        } else {
            self.plugin_fs_root_statuses
                .insert(plugin_id.to_owned(), statuses);
        }
    }

    /// Explicitly confirm the current value of a directory preference as a read-root
    /// grant. Offered in Settings only when the root status is AwaitingConfirmation
    /// (a stored value exists but no matching grant), so the button can never grant an
    /// author default: it confirms a value the user already has stored. The click is
    /// the explicit consent action; untouched and programmatic saves still record
    /// nothing. This is the consent-safe way to complete re-selection after an
    /// approved kind/schema change without making a meaningless edit.
    pub fn confirm_plugin_directory_preference(&mut self, plugin_id: &str, key: &str) {
        let Some(plugin) = self
            .plugins
            .iter()
            .find(|plugin| plugin.manifest.id == plugin_id)
            .cloned()
        else {
            return;
        };
        let Some(preference) = plugin
            .manifest
            .preferences
            .iter()
            .find(|preference| preference.key == key)
            .cloned()
        else {
            return;
        };
        if preference.kind != runecall_plugin_proto::manifest::PreferenceKind::Directory
            || preference.is_effective_secret()
        {
            return;
        }
        // Only confirm roots that are actually awaiting confirmation (stored value
        // present, grant missing or stale). Unset roots have no stored value and must
        // be entered by the user first.
        let awaiting = self
            .plugin_fs_root_statuses
            .get(plugin_id)
            .is_some_and(|statuses| {
                statuses.iter().any(|status| {
                    status.preference_key.as_deref() == Some(key)
                        && status.status
                            == crate::plugins::PluginFsRootStatusKind::AwaitingConfirmation
                })
            });
        if !awaiting {
            return;
        }
        // Provenance: confirming requires a refreshed Settings session for this key
        // (the draft carries a baseline and a text entry for it). Mutation-created
        // drafts have no baselines, so they cannot launder author defaults into
        // grants through this action either; untouched saves never call it at all.
        let draft = self
            .plugin_pref_edits
            .get(plugin_id)
            .cloned()
            .unwrap_or_default();
        let Some(edit) = draft.text.get(key) else {
            self.settings_notice = Some(Notice::error(
                "Open the plugin's Preferences and confirm access there".to_owned(),
            ));
            return;
        };
        if !draft.baseline_text.contains_key(key) {
            self.settings_notice = Some(Notice::error(
                "Open the plugin's Preferences and confirm access there".to_owned(),
            ));
            return;
        }
        let value = edit.text.clone();
        if value.trim().is_empty() {
            self.settings_notice = Some(Notice::error(
                "Enter a folder path before confirming access".to_owned(),
            ));
            return;
        }
        let mut values = BTreeMap::new();
        values.insert(key.to_owned(), serde_json::Value::String(value.clone()));
        let mut dir_grants = BTreeMap::new();
        dir_grants.insert(
            key.to_owned(),
            crate::plugins::store::DirectoryGrantInput {
                value,
                schema_hash: crate::plugins::directory_preference_schema_hash(&preference),
            },
        );
        match self
            .host
            .write_plugin_preferences(plugin_id, &values, &[], &dir_grants)
        {
            Err(err) => {
                self.settings_notice =
                    Some(Notice::error(format!("Could not confirm access: {err}")));
            }
            Ok(()) => {
                self.settings_notice = Some(Notice::success(format!(
                    "Confirmed read access for `{key}`"
                )));
                self.finish_plugin_preference_change(
                    plugin_id,
                    &plugin.manifest.preferences,
                    &plugin.manifest.permissions.fs_read,
                );
            }
        }
    }

    pub fn add_plugin_dev_folder(&mut self, tx: &mut Tx) {
        let raw = self.plugin_dev_path_draft.text.trim().to_owned();
        if raw.is_empty() {
            self.settings_notice = Some(Notice::info("Enter a plugin folder path first"));
            return;
        }
        if self.settings.plugin_dev_paths.iter().any(|path| {
            if cfg!(windows) {
                path.eq_ignore_ascii_case(&raw)
            } else {
                path == &raw
            }
        }) {
            self.settings_notice = Some(Notice::info("That dev folder is already listed"));
            return;
        }
        self.settings.plugin_dev_paths.push(raw);
        self.plugin_dev_path_draft = TextEdit::new("");
        if let Some(err) = self.persist_settings() {
            self.settings.plugin_dev_paths.pop();
            self.settings_notice = Some(Notice::error(err));
            return;
        }
        self.host
            .set_plugin_dev_paths(&self.settings.plugin_dev_paths);
        self.reload_plugins();
        self.refresh_plugin_settings_drafts();
        self.settings_notice = Some(Notice::success("Added plugin dev folder"));
        if self.visible {
            self.recompute(false);
        }
        let _ = tx;
    }

    pub fn remove_plugin_dev_folder(&mut self, path: &str, tx: &mut Tx) {
        let Some(index) = self
            .settings
            .plugin_dev_paths
            .iter()
            .position(|existing| existing == path)
        else {
            return;
        };
        let removed = self.settings.plugin_dev_paths.remove(index);
        if let Some(err) = self.persist_settings() {
            self.settings.plugin_dev_paths.insert(index, removed);
            self.settings_notice = Some(Notice::error(err));
            return;
        }
        self.host
            .set_plugin_dev_paths(&self.settings.plugin_dev_paths);
        self.reload_plugins();
        self.refresh_plugin_settings_drafts();
        self.settings_notice = Some(Notice::success("Removed plugin dev folder"));
        if self.visible {
            self.recompute(false);
        }
        let _ = tx;
    }

    pub fn set_plugin_oauth_in_flight(&mut self, active: bool, tx: &mut Tx) {
        let was_active = self.plugin_oauth_in_flight;
        self.plugin_oauth_in_flight = active;
        if was_active && !active && self.subview == Some(SubView::Plugin) && !self.visible {
            self.show(tx);
        }
    }

    /// Look up a decoded plugin icon, preferring a per-command override over the manifest icon.
    #[cfg(test)]
    pub fn plugin_icon(&self, plugin_id: &str, command_id: Option<&str>) -> Option<&Pixels> {
        self.plugin_icon_for(plugin_id, command_id)
            .map(|(pixels, _)| pixels)
    }

    pub fn plugin_icon_for(
        &self,
        plugin_id: &str,
        command_id: Option<&str>,
    ) -> Option<(&Pixels, bool)> {
        if let Some(command_id) = command_id {
            let key = format!("plugin:{plugin_id}:{command_id}");
            if let Some(pixels) = self.plugin_icons.get(&key) {
                return Some((pixels, self.plugin_icons_monochrome.contains(&key)));
            }
        }
        let key = format!("plugin:{plugin_id}");
        self.plugin_icons
            .get(&key)
            .map(|pixels| (pixels, self.plugin_icons_monochrome.contains(&key)))
    }

    fn reload_plugin_icons(&mut self) {
        let mut desired: Vec<(String, PathBuf, String)> = Vec::new();
        let mut active_keys: HashSet<String> = HashSet::new();
        for plugin in &self.plugins {
            let plugin_id = &plugin.manifest.id;
            if let Some(rel) = &plugin.manifest.icon {
                let key = format!("plugin:{plugin_id}");
                active_keys.insert(key.clone());
                desired.push((key, plugin.plugin_dir.clone(), rel.clone()));
            }
            for command in &plugin.manifest.commands {
                if let Some(rel) = &command.icon {
                    let key = format!("plugin:{plugin_id}:{}", command.id);
                    active_keys.insert(key.clone());
                    desired.push((key, plugin.plugin_dir.clone(), rel.clone()));
                }
            }
        }
        self.plugin_icons.retain(|key, _| active_keys.contains(key));
        self.plugin_icons_monochrome
            .retain(|key| active_keys.contains(key));
        self.plugin_icon_mtimes
            .retain(|key, _| active_keys.contains(key));

        for (key, plugin_dir, rel) in desired {
            let path = crate::plugins::join_relative_normalized(&plugin_dir, &rel);
            let mtime = std::fs::metadata(&path)
                .ok()
                .and_then(|m| m.modified().ok());
            if self.plugin_icon_mtimes.get(&key) == Some(&(path.clone(), mtime))
                && self.plugin_icons.contains_key(&key)
            {
                continue;
            }
            if let Some((width, height, rgba, is_monochrome)) =
                crate::plugins::artwork::load_plugin_icon_themed(&plugin_dir, &rel, 64)
            {
                self.plugin_icons
                    .insert(key.clone(), Pixels::from_rgba(width, height, rgba));
                if is_monochrome {
                    self.plugin_icons_monochrome.insert(key.clone());
                } else {
                    self.plugin_icons_monochrome.remove(&key);
                }
                self.plugin_icon_mtimes.insert(key, (path, mtime));
            } else {
                self.plugin_icons.remove(&key);
                self.plugin_icons_monochrome.remove(&key);
                self.plugin_icon_mtimes.remove(&key);
            }
        }
    }

    fn plugin_permissions(
        &self,
        plugin_id: &str,
    ) -> Option<runecall_plugin_proto::manifest::PermissionsSpec> {
        self.plugins
            .iter()
            .find(|plugin| plugin.manifest.id == plugin_id)
            .map(|plugin| plugin.manifest.permissions.clone())
    }

    /// Keep the text-field edit models in sync with the active FormView entry.
    pub(crate) fn sync_plugin_form_edits(&mut self) {
        use runecall_plugin_proto::ui::{FormFieldKind, View};

        let mut next = BTreeMap::new();
        if let Some(entry) = self.plugin_view.as_ref().and_then(|view| view.top())
            && let View::Form(form) = &entry.view
        {
            for field in &form.fields {
                let value = match &field.kind {
                    FormFieldKind::Text { value, .. }
                    | FormFieldKind::Password { value, .. }
                    | FormFieldKind::TextArea { value, .. } => entry
                        .form_values
                        .get(&field.id)
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned)
                        .unwrap_or_else(|| value.clone()),
                    FormFieldKind::Checkbox { .. } | FormFieldKind::Dropdown { .. } => continue,
                };
                let mut edit = TextEdit::new(value);
                if let Some(old) = self.plugin_form_edits.get(&field.id)
                    && old.text == edit.text
                {
                    edit.focused = old.focused;
                    edit.anchor = old.anchor.min(edit.text.len());
                    edit.focus = old.focus.min(edit.text.len());
                }
                if matches!(&field.kind, FormFieldKind::Password { .. }) {
                    edit = edit.secure();
                }
                next.insert(field.id.clone(), edit);
            }
        }
        self.plugin_form_edits = next;
    }

    pub fn on_plugin_form_field_changed(&mut self, field_id: &str, tx: &mut Tx) {
        let Some(text) = self
            .plugin_form_edits
            .get(field_id)
            .map(|edit| edit.text.clone())
        else {
            return;
        };
        if let Some(view) = self.plugin_view.as_mut() {
            view.set_form_value(field_id, serde_json::Value::String(text));
        }
        self.animate_if_enabled(tx);
    }

    /// Keep the timer worker parked while the overlay is hidden and no timer is running.
    /// While visible it ticks once per second so the clock, relative ages, and timestamped
    /// actions stay current.
    fn sync_timer_worker(&self) {
        if let Some(service) = &self._timer_service {
            service.set_active(
                self.visible || self.timers.has_running() || self.timers.has_reminders(),
            );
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

    /// Record the main list viewport's scroll range. Returns true when view-visible geometry or
    /// fade flags changed; otherwise the handler can stay live-only and only move the scrollbar
    /// thumb through its `Live` offset.
    pub fn update_list_scroll(&mut self, offset: f32, max: f32, viewport: f32) -> bool {
        let max = max.max(0.0);
        let viewport = viewport.max(0.0);
        let offset = offset.clamp(0.0, max);
        let old_measured = self.list_scroll_measured;
        let old_max = self.list_scroll_max;
        let old_viewport = self.list_scroll_viewport;
        let old_top = self.list_fade_top;
        let old_bottom = self.list_fade_bottom;
        let mut geometry_changed = !old_measured;
        if !old_measured || (old_max - max).abs() > 0.25 || (old_viewport - viewport).abs() > 0.25 {
            self.list_scroll_max = max;
            self.list_scroll_viewport = viewport;
            self.list_scroll_measured = true;
            geometry_changed = true;
        }
        self.list_scroll_offset = offset;
        self.list_fade_top = offset > 4.0;
        self.list_fade_bottom = max - offset > 4.0;
        let (_, thumb_top) = list_scrollbar_thumb(offset, max, viewport);
        self.list_scroll_thumb_offset.set([0.0, thumb_top]);
        geometry_changed || old_top != self.list_fade_top || old_bottom != self.list_fade_bottom
    }

    /// Record the clipboard preview body's scroll range.
    pub fn update_preview_scroll(&mut self, offset: f32, max: f32) -> bool {
        let max = max.max(0.0);
        let offset = offset.clamp(0.0, max);
        let old_measured = self.preview_scroll_measured;
        let old_top = self.preview_fade_top;
        let old_bottom = self.preview_fade_bottom;
        if !self.preview_scroll_measured
            || (self.preview_scroll_max - max).abs() > 0.25
            || (self.preview_scroll_offset - offset).abs() > 0.25
        {
            self.preview_scroll_max = max;
            self.preview_scroll_offset = offset;
            self.preview_scroll_measured = true;
        }
        let more = self.preview_scroll_measured
            && self.preview_scroll_max > 0.5
            && self.preview_scroll_offset < self.preview_scroll_max - 1.0;
        self.preview_more = more;
        self.preview_fade_top = self.preview_scroll_measured && self.preview_scroll_offset > 4.0;
        self.preview_fade_bottom = more;
        old_measured != self.preview_scroll_measured
            || old_top != self.preview_fade_top
            || old_bottom != self.preview_fade_bottom
    }

    pub fn reset_list_scroll(&mut self) {
        self.list_scroll_offset = 0.0;
        self.list_scroll_max = 0.0;
        self.list_scroll_viewport = 0.0;
        self.list_scroll_measured = false;
        self.list_fade_top = false;
        self.list_fade_bottom = false;
        self.list_scroll_thumb_offset.set([0.0, 6.0]);
    }

    pub fn reset_preview_scroll(&mut self) {
        self.preview_scroll_offset = 0.0;
        self.preview_scroll_max = 0.0;
        self.preview_scroll_measured = false;
        self.preview_fade_top = false;
        self.preview_fade_bottom = false;
        self.preview_more = false;
    }

    pub fn update_settings_scroll(&mut self, offset: f32, max: f32) -> bool {
        update_scroll_fades(
            &mut self.settings_scroll_measured,
            &mut self.settings_scroll_offset,
            &mut self.settings_scroll_max,
            &mut self.settings_fades,
            offset,
            max,
        )
    }

    pub fn reset_settings_scroll(&mut self) {
        self.settings_scroll_offset = 0.0;
        self.settings_scroll_max = 0.0;
        self.settings_scroll_measured = false;
        self.settings_fades = ScrollFades::default();
    }

    pub fn update_eval_hist_scroll(&mut self, offset: f32, max: f32) -> bool {
        update_scroll_fades(
            &mut self.eval_hist_scroll_measured,
            &mut self.eval_hist_scroll_offset,
            &mut self.eval_hist_scroll_max,
            &mut self.eval_hist_fades,
            offset,
            max,
        )
    }

    pub fn reset_eval_hist_scroll(&mut self) {
        self.eval_hist_scroll_offset = 0.0;
        self.eval_hist_scroll_max = 0.0;
        self.eval_hist_scroll_measured = false;
        self.eval_hist_fades = ScrollFades::default();
    }

    pub fn update_palette_scroll(&mut self, offset: f32, max: f32) -> bool {
        update_scroll_fades(
            &mut self.palette_scroll_measured,
            &mut self.palette_scroll_offset,
            &mut self.palette_scroll_max,
            &mut self.palette_fades,
            offset,
            max,
        )
    }

    pub fn reset_palette_scroll(&mut self) {
        self.palette_scroll_offset = 0.0;
        self.palette_scroll_max = 0.0;
        self.palette_scroll_measured = false;
        self.palette_fades = ScrollFades::default();
    }

    pub fn update_patch_notes_scroll(&mut self, offset: f32, max: f32, resync_target: bool) {
        let max = max.max(0.0);
        let offset = offset.clamp(0.0, max);
        if !self.patch_notes_scroll_measured
            || (self.patch_notes_scroll_max - max).abs() > 0.25
            || (self.patch_notes_scroll_offset - offset).abs() > 0.25
            || resync_target
        {
            self.patch_notes_scroll_max = max;
            self.patch_notes_scroll_offset = offset;
            self.patch_notes_scroll_measured = true;
            if resync_target {
                self.patch_notes_scroll_target = offset;
            }
        }
    }

    pub fn reset_patch_notes_scroll(&mut self) {
        self.patch_notes_scroll_offset = 0.0;
        self.patch_notes_scroll_max = 0.0;
        self.patch_notes_scroll_measured = false;
        self.patch_notes_scroll_target = 0.0;
    }

    pub fn update_panel_scroll(&mut self, offset: f32, max: f32) -> bool {
        update_scroll_fades(
            &mut self.panel_scroll_measured,
            &mut self.panel_scroll_offset,
            &mut self.panel_scroll_max,
            &mut self.panel_fades,
            offset,
            max,
        )
    }

    pub fn reset_panel_scroll(&mut self) {
        self.panel_scroll_offset = 0.0;
        self.panel_scroll_max = 0.0;
        self.panel_scroll_measured = false;
        self.panel_fades = ScrollFades::default();
    }

    pub fn update_script_scroll(&mut self, offset: f32, max: f32) -> bool {
        update_scroll_fades(
            &mut self.script_scroll_measured,
            &mut self.script_scroll_offset,
            &mut self.script_scroll_max,
            &mut self.script_fades,
            offset,
            max,
        )
    }

    pub fn reset_script_scroll(&mut self) {
        self.script_scroll_offset = 0.0;
        self.script_scroll_max = 0.0;
        self.script_scroll_measured = false;
        self.script_fades = ScrollFades::default();
    }

    pub fn update_screen_ocr_scroll(&mut self, offset: f32, max: f32) -> bool {
        update_scroll_fades(
            &mut self.screen_ocr_scroll_measured,
            &mut self.screen_ocr_scroll_offset,
            &mut self.screen_ocr_scroll_max,
            &mut self.screen_ocr_fades,
            offset,
            max,
        )
    }

    pub fn reset_screen_ocr_scroll(&mut self) {
        self.screen_ocr_scroll_offset = 0.0;
        self.screen_ocr_scroll_max = 0.0;
        self.screen_ocr_scroll_measured = false;
        self.screen_ocr_fades = ScrollFades::default();
    }

    pub fn invalidate_snapshot(&mut self) {
        self.snapshot_dirty = true;
        let mut cache = self
            .managed_lists_cache
            .write()
            .unwrap_or_else(|err| err.into_inner());
        cache.aliases = None;
        cache.items = None;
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
        #[cfg(test)]
        {
            self.snapshot_builds += 1;
        }
        let enabled_plugins: Vec<DiscoveredPlugin> = self.enabled_plugins();
        let plugin_indices: HashMap<_, _> = self
            .plugin_indices
            .iter()
            .filter(|(plugin_id, _)| {
                crate::plugins::plugin_enabled(plugin_id, &self.local.disabled_plugins)
            })
            .map(|(plugin_id, entries)| (plugin_id.clone(), entries.clone()))
            .collect();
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
            aliases: self.local.aliases.clone(),
            clip_filter: self.clip_filter,
            eval_history: self.eval_history.entries.clone(),
            currency: self.currency.clone(),
            eval_config: self.settings.evaluation.clone(),
            locale: self.locale.clone(),
            live_eval: self.live_eval.clone(),
            options: self.search_options(),
            files: Arc::clone(&self.files),
            timers: self.timers.clone(),
            brightness: self.brightness.clone(),
            system_status: self.system_status.clone(),
            audio: self.audio.clone(),
            media: self.media.clone(),
            paste_stack: self.local.paste_stack.clone(),
            emoji_tab: self.emoji_tab,
            emoji_category: self.emoji_category,
            emoticon_category: self.emoticon_category,
            emoji_skin_tone: self.local.emoji_skin_tone,
            view_keywords: self.local.view_keywords.clone(),
            plugin_keywords: self.local.plugin_keywords.clone(),
            plugins: enabled_plugins,
            plugin_indices,
        });
        self.search_snapshot = Some(Arc::clone(&snapshot));
        self.snapshot_dirty = false;
        snapshot
    }

    fn cancel_inflight_live_eval(&mut self) {
        self.live_eval_generation = self.live_eval_generation.wrapping_add(1);
        if let Some(service) = &self.live_eval_service {
            service.cancel(self.live_eval_generation);
        }
        if self.live_eval.is_some() || self.live_eval_intent.is_some() {
            self.invalidate_snapshot();
        }
        self.live_intent_active =
            crate::eval::live::detect_intent(&self.query.text, &self.settings.evaluation).is_some();
        self.live_eval = None;
        self.live_eval_intent = None;
    }

    fn cancel_capture_operations(&mut self) {
        self.screen_ocr_generation = self.screen_ocr_generation.wrapping_add(1);
        self.color_pick_generation = self.color_pick_generation.wrapping_add(1);
        self.screen_ocr = None;
    }

    fn release_render_caches(&mut self) {
        self.icons.clear();
        self.icon_order.clear();
        self.icon_pending.clear();
        self.icon_failed.clear();
        self.clip_thumbs.clear();
        self.clip_preview = None;
        self.clip_image_pending.clear();
        self.clip_image_failed.clear();
        self.clip_thumb_order.clear();
        self.clip_asset_generation = self.clip_asset_generation.wrapping_add(1);
        self.host
            .cancel_clipboard_images(self.clip_asset_generation);
        self.search_snapshot = None;
        self.snapshot_dirty = true;
    }

    fn reset_transient_state(&mut self) {
        self.cancel_inflight_live_eval();
        self.cancel_capture_operations();
        self.reset_file_preview();
        // Save Image belongs to the launcher even while Settings stays open underneath.
        self.save_draft = TextEdit::new("");
        self.save_error = None;
        if self.settings_window_open {
            // Keep Applications icons and Settings-owned drafts/modals alive while the launcher
            // briefly appears over the open Settings window.
            self.clip_thumbs.clear();
            self.clip_preview = None;
            self.clip_image_pending.clear();
            self.clip_image_failed.clear();
            self.clip_thumb_order.clear();
            self.clip_asset_generation = self.clip_asset_generation.wrapping_add(1);
            self.host
                .cancel_clipboard_images(self.clip_asset_generation);
            self.search_snapshot = None;
            self.snapshot_dirty = true;
            return;
        }
        self.release_render_caches();
        self.lib_mode = LibAddMode::None;
        self.lib_name = TextEdit::new("");
        self.lib_target = TextEdit::new("");
        self.lib_extra = TextEdit::new("");
        self.backup_draft = TextEdit::new("");
        self.backup_error = None;
    }

    /// Prepare state for a fresh summon: clear the query, reset overlays, reload runtime
    /// snapshots, and focus the search field when shown.
    pub fn prepare_for_open(&mut self, tx: &mut Tx) {
        self.refresh_clock();
        self.dismiss_preview_window();
        self.reset_transient_state();
        self.visible = true;
        self.entered = false;
        self.focused_once = false;
        self.visible_signal.store(true, Ordering::Release);
        self.activate_aero_backdrop(tx);
        let preserve_form = self.plugin_form_preserved_across_hide();
        self.query = TextEdit::new("");
        self.live_intent_active = false;
        self.query.focused = !preserve_form;
        self.scope = Scope::All;
        self.emoji_tab = crate::emoji::EmojiTab::Emoji;
        self.emoji_category =
            crate::emoji::EmojiCategory::from_index(usize::from(self.local.emoji_category));
        self.emoticon_category = crate::kaomoji::EmoticonCategory::All;
        self.emoji_menu = None;
        self.emoji_menu_index = 0;
        self.clip_filter = ClipFilter::All;
        self.selected = 0;
        if !self.modal_preserved_across_hide() {
            self.modal = Modal::None;
            self.modal_in_settings = false;
        }
        self.notice = None;
        self.panel_open = false;
        self.panel_selected = 0;
        self.panel_filter = TextEdit::new("");
        self.reset_panel_scroll();
        self.abort_script_view();
        if !preserve_form {
            self.subview = None;
        }
        self.calc_error = None;
        self.live_eval = None;
        self.live_eval_intent = None;
        self.weather_search_generation = self.weather_search_generation.wrapping_add(1);
        self.weather_city_query = TextEdit::new("");
        self.weather_search_results.clear();
        self.weather_search_selected = 0;
        self.weather_search_pending = false;
        self.weather_search_error = None;
        self.weather_return_query.clear();
        self.weather_error = None;
        self.weather_hero_prev = None;
        self.weather_hero_seen = None;
        self.multi_selected.clear();
        self.path_back.clear();
        self.path_forward.clear();
        self.create_error = None;
        self.reset_list_scroll();
        self.reset_preview_scroll();
        self.reload_commands_if_changed();
        self.reload_plugins();
        if let Some(dir) = self.paths.clipboard.as_deref().and_then(|p| p.parent()) {
            let cache = dir.join("currency.json");
            if self.currency.is_stale(self.now) {
                self.host.refresh_currency(cache, self.now, false);
            }
        }
        self.windows = self.host.list_windows();
        // Enforce retention on each summon; pinned entries are exempt.
        self.clipboard.set_pinned(&self.local.pinned);
        let before_prune = self.clipboard.len();
        self.clipboard.prune_with_pins(self.now, &self.local.pinned);
        if self.clipboard.len() != before_prune {
            self.host.clipboard_command(ClipboardCommand::Persist);
        }
        self.ensure_clipboard_ocr();
        self.invalidate_snapshot();
        self.refresh_runtime_counts();
        self.sync_timer_worker();
        self.sync_plugin_status_ticker();
        self.schedule_live_eval(false);
        // Summon is latency-sensitive: compute the initial state synchronously, then switch to
        // the background worker for typing. Bump generation so any in-flight worker result from
        // before hide/reopen is discarded.
        self.recompute_sync(true);
        self.maybe_show_onboarding(tx);
        if !matches!(self.modal, Modal::Onboarding) {
            if preserve_form {
                let focus_idx = self
                    .plugin_view
                    .as_ref()
                    .and_then(|view| view.top())
                    .map(|entry| entry.form_focus_index)
                    .unwrap_or(0);
                self.focus_plugin_form_field_when_shown(focus_idx, tx);
            } else {
                self.maybe_show_patch_notes(tx);
            }
        }
    }

    fn maybe_show_onboarding(&mut self, tx: &mut Tx) {
        if matches!(self.modal, Modal::Onboarding) {
            self.resume_onboarding(tx);
        } else if self.show_onboarding && self.local.onboarding_complete != Some(true) {
            self.open_onboarding(tx);
        }
    }

    fn resume_onboarding(&mut self, tx: &mut Tx) {
        self.onboarding_direction = 0;
        self.reset_onboarding_motion();
        self.panel_open = false;
        self.notice = None;
        tx.focus_when_shown("onboarding-dialog", true);
    }

    fn reset_onboarding_motion(&mut self) {
        self.onboarding_motion_started = None;
        self.onboarding_pulse.set(1.0);
        self.onboarding_caret.set(1.0);
    }

    pub fn open_onboarding(&mut self, tx: &mut Tx) {
        self.modal = Modal::Onboarding;
        self.modal_in_settings = false;
        self.onboarding_slide = 0;
        self.onboarding_direction = 0;
        self.reset_onboarding_motion();
        self.onboarding_hotkey_ok = false;
        self.panel_open = false;
        self.notice = None;
        tx.focus_when_shown("onboarding-dialog", true);
    }

    /// Replay the walkthrough from Settings, returning to the launcher with slide 1 open.
    pub fn replay_onboarding(&mut self, tx: &mut Tx) {
        let from_settings = self.in_settings_window(tx);
        if from_settings {
            self.close_settings_window(tx);
            if !self.visible {
                self.show(tx);
            }
        }
        self.open_onboarding(tx);
    }

    fn complete_onboarding(&mut self) {
        self.local.onboarding_complete = Some(true);
        self.local.onboarding_version = crate::onboarding::CURRENT_ONBOARDING_VERSION;
        self.show_onboarding = false;
        self.onboarding_hotkey_ok = false;
        self.onboarding_slide = 0;
        self.onboarding_direction = 0;
        self.reset_onboarding_motion();
        self.persist_local();
    }

    pub fn dismiss_onboarding(&mut self, tx: &mut Tx) {
        self.complete_onboarding();
        self.modal = Modal::None;
        self.maybe_show_patch_notes(tx);
        if !matches!(self.modal, Modal::PatchNotes) {
            tx.focus("query", false);
        }
    }

    fn onboarding_go_to(&mut self, slide: usize) {
        if !matches!(self.modal, Modal::Onboarding) {
            return;
        }
        let slide = slide.min(crate::onboarding::SLIDE_COUNT - 1);
        if slide == self.onboarding_slide {
            return;
        }
        self.onboarding_direction = if slide > self.onboarding_slide { 1 } else { -1 };
        self.onboarding_slide = slide;
        self.reset_onboarding_motion();
    }

    pub fn onboarding_next(&mut self, tx: &mut Tx) {
        if !matches!(self.modal, Modal::Onboarding) {
            return;
        }
        if self.onboarding_slide + 1 >= crate::onboarding::SLIDE_COUNT {
            self.dismiss_onboarding(tx);
        } else {
            self.onboarding_go_to(self.onboarding_slide + 1);
        }
    }

    pub fn onboarding_back(&mut self, _tx: &mut Tx) {
        if self.onboarding_slide > 0 {
            self.onboarding_go_to(self.onboarding_slide - 1);
        }
    }

    pub fn onboarding_jump(&mut self, slide: usize, _tx: &mut Tx) {
        self.onboarding_go_to(slide);
    }

    /// Drive the walkthrough's subtle looping illustration cues while the modal is visible.
    pub fn poll_onboarding_animation(&mut self, now: f64, tx: &mut Tx) {
        if !matches!(self.modal, Modal::Onboarding) || !self.visible {
            return;
        }
        if self.settings.reduced_motion || self.freeze_clock {
            self.onboarding_motion_started = None;
            self.onboarding_pulse.set(1.0);
            self.onboarding_caret.set(1.0);
            return;
        }
        let start = *self.onboarding_motion_started.get_or_insert(now);
        let t = (now - start).max(0.0) as f32;
        self.onboarding_pulse.set(1.0 + 0.055 * (t * 3.4).sin());
        self.onboarding_caret
            .set(if (t % 1.15) < 0.62 { 1.0 } else { 0.22 });
        tx.wake_after(std::time::Duration::from_millis(33));
    }

    /// Handle onboarding keys: Enter/Right advance, Left goes back, Esc skips via the modal unwind,
    /// and the configured main hotkey marks the live hotkey test as passed.
    fn handle_onboarding_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !matches!(self.modal, Modal::Onboarding) {
            return false;
        }
        let plain = !ev.mods.ctrl && !ev.mods.cmd && !ev.mods.alt && !ev.mods.shift;
        let focused = tx.focused().map(str::to_owned);
        let on_control = focused
            .as_deref()
            .is_some_and(|key| key.starts_with("onboarding-") && key != "onboarding-dialog");
        if plain {
            match ev.key {
                Key::Enter if !on_control => {
                    self.onboarding_next(tx);
                    return true;
                }
                Key::Right => {
                    if self.onboarding_slide + 1 < crate::onboarding::SLIDE_COUNT {
                        self.onboarding_next(tx);
                    }
                    return true;
                }
                Key::Left => {
                    self.onboarding_back(tx);
                    return true;
                }
                _ => {}
            }
        }
        let Some(chord) = shortcut_string_from_event(ev) else {
            return false;
        };
        if chord.eq_ignore_ascii_case(self.settings.hotkey.trim()) {
            self.onboarding_hotkey_ok = true;
            self.invalidate_snapshot();
            return true;
        }
        false
    }

    fn maybe_show_patch_notes(&mut self, tx: &mut Tx) {
        if crate::patch_notes::for_version(crate::model::APP_VERSION).is_none() {
            return;
        }
        let seen = crate::patch_notes::normalize_version(&self.local.patch_notes_seen_version);
        if seen != crate::model::APP_VERSION {
            self.open_patch_notes(tx);
        }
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
        self.dismiss_preview_window();
        if self.timers.active_count() > 0 {
            self.persist_timers();
        }
        self.host.flush_file_index_cache();
        self.reset_transient_state();
        self.visible = false;
        self.entered = false;
        self.focused_once = false;
        self.visible_signal.store(false, Ordering::Release);
        self.sync_timer_worker();
        self.sync_plugin_status_ticker();
        self.search_generation = self.search_generation.wrapping_add(1);
        self.search_pending = false;
        self.reset_search_status();
        if !self.modal_preserved_across_hide() {
            self.modal = Modal::None;
            self.modal_in_settings = false;
        }
        self.notice = None;
        if !self.settings_window_open {
            self.recording_hotkey = None;
        }
        self.panel_open = false;
        self.panel_filter = TextEdit::new("");
        self.reset_panel_scroll();
        let preserve_form = self.plugin_form_preserved_across_hide();
        self.abort_script_view();
        if preserve_form {
            // Track the exact edited field so re-show restores it, not just the first field.
            if let Some(index) = self.focused_plugin_form_field_index()
                && let Some(entry) = self.plugin_view.as_mut().and_then(|view| view.top_mut())
            {
                entry.form_focus_index = index;
            }
            if let Some(view) = self.plugin_view.as_mut() {
                view.action_panel_open = false;
                view.action_panel_index = 0;
                view.action_panel_return_focus = None;
                view.pending_confirm = None;
            }
        } else {
            self.plugin_view = None;
            self.plugin_form_edits.clear();
            self.subview = None;
            self.plugin_artwork.clear();
            self.plugin_artwork_order.clear();
            self.plugin_artwork_pending.clear();
            self.plugin_artwork_failed.clear();
            self.plugin_artwork_generation = self.plugin_artwork_generation.wrapping_add(1);
            self.host
                .cancel_plugin_artwork(self.plugin_artwork_generation);
            self.host.plugin_request(PluginHostRequest::ReapIdle);
        }
        self.tab_switch_anim = false;
        self.multi_selected.clear();
        self.path_back.clear();
        self.path_forward.clear();
        self.create_error = None;
        self.reset_list_scroll();
        self.reset_preview_scroll();
        self.panel_actions.clear();
        self.windows.clear();
        self.aero.reset();
        self.host.set_visible(false, tx);
    }

    pub fn toggle(&mut self, tx: &mut Tx) {
        if self.visible {
            if matches!(self.modal, Modal::Onboarding) {
                self.onboarding_hotkey_ok = true;
                self.invalidate_snapshot();
                return;
            }
            self.hide(tx);
        } else {
            self.show(tx);
        }
    }

    /// Global shortcut dedicated to Clipboard History: open straight into Clipboard scope, or
    /// hide if already showing Clipboard History.
    pub fn toggle_clipboard_scope(&mut self, tx: &mut Tx) {
        if self.visible && self.scope == Scope::Clipboard {
            self.hide(tx);
        } else if self.visible {
            self.set_scope(Scope::Clipboard, tx);
        } else {
            self.prepare_for_open(tx);
            self.scope = Scope::Clipboard;
            self.recompute_sync(true);
            self.host.set_visible(true, tx);
            if !self.host.queue_entrance() {
                self.entered = true;
            }
        }
    }

    /// Window focus callback: auto-dismiss once the panel has actually held focus and then loses
    /// it. The `focused_once` latch avoids racing the initial show.
    pub fn on_window_focus(&mut self, focused: bool, tx: &mut Tx) {
        if focused {
            if self.visible {
                self.focused_once = true;
                self.ensure_auto_weather(false);
            }
        } else if self.visible
            && self.focused_once
            && self.settings.close_on_focus_loss
            && !self.plugin_oauth_in_flight
            && !self.preview_window_open
        {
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
        self.dismiss_preview_window();
        if self.timers.active_count() > 0 {
            self.persist_timers();
        }
        self.host.flush_file_index_cache();
        self.reset_transient_state();
        self.visible = false;
        self.entered = false;
        self.focused_once = false;
        if !self.modal_preserved_across_hide() {
            self.modal = Modal::None;
            self.modal_in_settings = false;
        }
        self.notice = None;
        if !self.settings_window_open {
            self.recording_hotkey = None;
        }
        self.panel_open = false;
        self.panel_filter = TextEdit::new("");
        self.reset_panel_scroll();
        self.abort_script_view();
        self.plugin_view = None;
        self.plugin_form_edits.clear();
        self.subview = None;
        self.plugin_artwork.clear();
        self.plugin_artwork_order.clear();
        self.plugin_artwork_pending.clear();
        self.plugin_artwork_failed.clear();
        self.plugin_artwork_generation = self.plugin_artwork_generation.wrapping_add(1);
        self.host
            .cancel_plugin_artwork(self.plugin_artwork_generation);
        self.tab_switch_anim = false;
        self.multi_selected.clear();
        self.path_back.clear();
        self.path_forward.clear();
        self.create_error = None;
        self.reset_list_scroll();
        self.reset_preview_scroll();
        self.panel_actions.clear();
        self.windows.clear();
        self.search_generation = self.search_generation.wrapping_add(1);
        self.search_pending = false;
        self.visible_signal.store(false, Ordering::Release);
        self.aero.reset();
        self.sync_timer_worker();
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
        self.refresh_clock();
        self.refresh_brightness_for_query();
        self.refresh_system_status_for_query();
        self.refresh_audio_for_query();
        self.refresh_media_for_query();
        self.path_browsing = self.path_browse_dir().is_some();
        if self.search_service.is_none() {
            self.recompute_sync(reset_selection);
            return;
        }
        self.request_async(reset_selection);
    }

    /// Synchronous recompute for picker tab/category switches: the offline emoji/emoticon
    /// catalogues are cheap to filter, and computing inline lets the switch land as one instant
    /// commit (tab, geometry, and results together) instead of an async worker commit that would
    /// crossfade the wholesale result replacement.
    pub(crate) fn recompute_sync(&mut self, reset_selection: bool) {
        self.refresh_clock();
        self.refresh_brightness_for_query();
        self.refresh_system_status_for_query();
        self.refresh_audio_for_query();
        self.refresh_media_for_query();
        self.path_browsing = self.path_browse_dir().is_some();
        self.search_generation = self.search_generation.wrapping_add(1);
        self.search_pending = false;
        if reset_selection {
            // Mirror request_async's reset bookkeeping: a reset recompute drops any pending
            // selection/restore state left behind by an interrupted async search, so a later
            // non-reset recompute cannot resurrect a stale row id.
            self.pending_selection = None;
            self.pending_reset = false;
        }
        self.reset_search_status();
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
        self.begin_search_status();
        if let Some(service) = &self.search_service {
            service.request(SearchRequest {
                generation,
                snapshot,
                query: self.query.text.clone(),
                scope: self.scope,
            });
        }
    }

    fn file_search_status_applicable(&self) -> bool {
        self.visible
            && self.settings.file_search
            && ((self.scope == Scope::Files && !self.query.text.trim().is_empty())
                || (self.scope == Scope::All
                    && crate::file_index::has_explicit_file_prefix(&self.query.text)))
    }

    fn reset_search_status(&mut self) {
        self.search_status_visible = false;
        self.search_pending_since = None;
        self.search_status_shown_at = None;
        self.search_status_hide_at = None;
    }

    fn begin_search_status(&mut self) {
        if !self.file_search_status_applicable() {
            self.reset_search_status();
            return;
        }
        let now = Instant::now();
        self.search_status_hide_at = None;
        if self.search_status_visible {
            // Keep the pill continuously visible across rapid consecutive searches and renew the
            // minimum visible window from the latest keystroke.
            self.search_pending_since = None;
            self.search_status_shown_at = Some(now);
        } else {
            self.search_pending_since = Some(now);
        }
    }

    /// Called from the header's wake marker when pending/visible search status needs a timer.
    pub fn schedule_search_status_wake(&mut self, tx: &mut Tx) {
        if !self.file_search_status_applicable() {
            return;
        }
        let now = Instant::now();
        if self.search_pending && !self.search_status_visible {
            if let Some(since) = self.search_pending_since {
                let deadline = since + SEARCH_STATUS_DELAY;
                let wait = deadline.saturating_duration_since(now);
                tx.wake_after(if wait.is_zero() {
                    Duration::from_millis(1)
                } else {
                    wait
                });
            }
        } else if !self.search_pending
            && self.search_status_visible
            && let Some(deadline) = self.search_status_hide_at
        {
            let wait = deadline.saturating_duration_since(now);
            if !wait.is_zero() {
                tx.wake_after(wait);
            }
        }
    }

    fn finish_search_status(&mut self, tx: &mut Tx) {
        self.search_pending_since = None;
        if !self.search_status_visible {
            return;
        }
        let now = Instant::now();
        let shown = self.search_status_shown_at.unwrap_or(now);
        let deadline = shown + SEARCH_STATUS_MIN_VISIBLE;
        if now >= deadline {
            self.reset_search_status();
        } else {
            self.search_status_hide_at = Some(deadline);
            tx.wake_after(deadline - now);
        }
    }

    /// Debounce the file-search pill so fast searches never flash; once shown, keep it visible
    /// for a minimum window. Returns true when visibility changed and the view must rebuild.
    pub fn poll_search_status(&mut self, tx: &mut Tx) -> bool {
        let now = Instant::now();
        if !self.file_search_status_applicable() {
            let changed = self.search_status_visible;
            self.reset_search_status();
            return changed;
        }
        if self.search_pending {
            self.search_status_hide_at = None;
            if !self.search_status_visible {
                let since = *self.search_pending_since.get_or_insert(now);
                let deadline = since + SEARCH_STATUS_DELAY;
                if now >= deadline {
                    self.search_status_visible = true;
                    self.search_status_shown_at = Some(now);
                    self.search_pending_since = None;
                    return true;
                }
                tx.wake_after(deadline - now);
            }
        } else if self.search_status_visible {
            let shown = self.search_status_shown_at.unwrap_or(now);
            let deadline = shown + SEARCH_STATUS_MIN_VISIBLE;
            if now >= deadline {
                self.reset_search_status();
                return true;
            }
            self.search_status_hide_at = Some(deadline);
            tx.wake_after(deadline - now);
        } else {
            self.search_pending_since = None;
        }
        false
    }

    pub(crate) fn animate_if_enabled(&self, tx: &mut Tx) {
        if self.settings.reduced_motion {
            tx.instant();
        } else {
            tx.animated();
        }
    }

    /// Called on the UI thread when the search worker finishes a generation.
    pub fn finish_search(
        &mut self,
        generation: u64,
        output: SearchOutput,
        snapshot: Arc<SearchSnapshot>,
        tx: &mut Tx,
    ) {
        if generation != self.search_generation {
            return; // stale result
        }
        self.animate_if_enabled(tx);
        let reset = self.pending_reset;
        let panel_was_open = self.panel_open;
        self.apply_search_output(output, reset, true, &snapshot);
        self.finish_search_status(tx);
        if panel_was_open && !self.panel_open {
            tx.focus("query", false);
        }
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
        self.auto_close_panel_if_empty();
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

    /// Key for the virtualised row element that holds `row_index`, used with `scroll_into_view`.
    pub fn anchor_key(&self, row_index: usize) -> String {
        self.entries
            .iter()
            .position(|entry| *entry == ListEntry::Row(row_index))
            .map(|i| format!("list-{i}"))
            .unwrap_or_else(|| format!("list-{row_index}"))
    }

    /// Enter a first-class view from the root dashboard, consuming the prefix keyword and
    /// starting the view with `filter` as its query.
    pub fn enter_view(&mut self, scope: Scope, filter: &str, tx: &mut Tx) {
        if scope != Scope::All {
            self.record_usage(&format!("view:{}", scope.key()));
        }
        let len = filter.len();
        self.query = TextEdit::new(filter);
        self.query.focused = true;
        self.query.anchor = len;
        self.query.focus = len;
        if self.scope != scope {
            self.set_scope(scope, tx);
            return;
        }
        self.reset_panel_state();
        self.abort_script_view();
        if self.plugin_view.is_some() {
            self.plugin_view = None;
            self.plugin_form_edits.clear();
        }
        self.subview = None;
        self.tab_switch_anim = true;
        self.selected = 0;
        self.notice = None;
        self.multi_selected.clear();
        self.path_back.clear();
        self.path_forward.clear();
        self.lib_mode = LibAddMode::None;
        self.cancel_capture_operations();
        self.reset_file_preview();
        self.reset_list_scroll();
        self.reset_preview_scroll();
        self.invalidate_snapshot();
        self.maybe_schedule_live_eval();
        self.recompute(true);
        tx.scroll_to_instant("results-scroll", 0.0, 0.0);
        if scope == Scope::Emoji {
            tx.scroll_to_instant("emoji-scroll", 0.0, 0.0);
        }
        tx.focus("query", false);
    }

    /// Leave a view for the empty root dashboard (Esc or the header breadcrumb).
    pub fn back_to_all(&mut self, tx: &mut Tx) {
        self.query = TextEdit::new("");
        self.query.focused = true;
        self.set_scope(Scope::All, tx);
    }

    pub fn on_query_changed(&mut self, tx: &mut Tx) {
        self.animate_if_enabled(tx);
        if self.subview == Some(SubView::Plugin) && !self.modal.is_open() {
            self.on_plugin_query_changed(tx);
            return;
        }
        if self.scope == Scope::All
            && self.subview.is_none()
            && !self.modal.is_open()
            && let Some((scope, rest)) =
                crate::model::route_view_prefix(&self.query.text, &self.local.view_keywords)
        {
            let rest = rest.to_owned();
            self.enter_view(scope, &rest, tx);
            return;
        }
        if self.scope == Scope::All
            && self.subview.is_none()
            && !self.modal.is_open()
            && let Some((plugin_id, command_id, title, query)) =
                self.plugin_command_for_prefix(&self.query.text)
        {
            self.open_plugin_command_with_query(plugin_id, command_id, title, query, tx);
            return;
        }
        self.notice = None;
        self.panel_open = false;
        self.panel_selected = 0;
        self.panel_filter = TextEdit::new("");
        self.emoji_menu = None;
        self.reset_panel_scroll();
        self.abort_script_view();
        self.subview = None;
        self.tab_switch_anim = false;
        self.recording_hotkey = None;
        self.multi_selected.clear();
        self.path_back.clear();
        self.path_forward.clear();
        self.reset_list_scroll();
        self.reset_preview_scroll();
        self.maybe_schedule_live_eval();
        self.recompute(true);
        tx.scroll_to_instant("results-scroll", 0.0, 0.0);
        if self.scope == Scope::Emoji {
            tx.scroll_to_instant("emoji-scroll", 0.0, 0.0);
        }
    }

    /// Typing while focus sits on a non-text subview control closes the subview and resumes
    /// searching, preserving the launcher's type-to-search behaviour.
    fn close_subview_for_query_edit(&mut self, tx: &mut Tx) -> bool {
        if self.subview.is_none()
            || self.modal.is_open()
            || self.panel_open
            || self.recording_hotkey.is_some()
        {
            return false;
        }
        self.close_subview(tx);
        self.query.focused = true;
        let len = self.query.text.len();
        self.query.anchor = self.query.anchor.min(len);
        self.query.focus = self.query.focus.min(len);
        true
    }

    pub fn type_to_search_from_subview(&mut self, text: &str, tx: &mut Tx) -> bool {
        if !self.close_subview_for_query_edit(tx) {
            return false;
        }
        self.query.insert(text);
        self.on_query_changed(tx);
        tx.focus("query", false);
        true
    }

    /// Backspace/Delete on a non-text subview control closes the subview and edits the query.
    pub fn edit_query_from_subview(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !self.close_subview_for_query_edit(tx) {
            return false;
        }
        let _ = self.query.key(ev, None);
        self.on_query_changed(tx);
        tx.focus("query", false);
        true
    }

    pub fn selected_row(&self) -> Option<&ResultRow> {
        self.results.get(self.selected)
    }

    pub fn emoji_pinned_count(&self) -> usize {
        self.results
            .iter()
            .take_while(|row| row.pinned && row.kind == RowKind::Emoji)
            .count()
    }

    pub fn emoji_grid_columns(&self) -> usize {
        match self.emoji_tab {
            crate::emoji::EmojiTab::Emoji => crate::emoji::GRID_COLUMNS,
            crate::emoji::EmojiTab::Emoticons => crate::emoji::EMOTICON_GRID_COLUMNS,
        }
    }

    pub fn emoji_menu_option_count(&self, dropdown: crate::emoji::EmojiDropdown) -> usize {
        match (dropdown, self.emoji_tab) {
            (crate::emoji::EmojiDropdown::Category, crate::emoji::EmojiTab::Emoticons) => {
                crate::kaomoji::EmoticonCategory::ALL.len()
            }
            _ => dropdown.option_count(),
        }
    }

    pub fn set_emoji_tab(&mut self, tab: crate::emoji::EmojiTab, tx: &mut Tx) {
        if self.emoji_tab == tab {
            tx.focus("query", false);
            return;
        }
        // The emoji and emoticon grids share no geometry; land the switch in a single frame
        // instead of animating between two unrelated layouts. Results are recomputed inline so
        // the tab, geometry, and content all change in this one instant commit (an async worker
        // commit would crossfade the wholesale result swap).
        tx.instant();
        self.emoji_tab = tab;
        self.emoji_menu = None;
        self.emoji_menu_index = 0;
        self.selected = 0;
        self.reset_list_scroll();
        self.invalidate_snapshot();
        self.recompute_sync(true);
        tx.scroll_to_instant("emoji-scroll", 0.0, 0.0);
        tx.focus("query", false);
    }

    pub fn toggle_emoji_tab(&mut self, tx: &mut Tx) {
        let next = match self.emoji_tab {
            crate::emoji::EmojiTab::Emoji => crate::emoji::EmojiTab::Emoticons,
            crate::emoji::EmojiTab::Emoticons => crate::emoji::EmojiTab::Emoji,
        };
        self.set_emoji_tab(next, tx);
    }

    pub fn set_emoticon_category(
        &mut self,
        category: crate::kaomoji::EmoticonCategory,
        tx: &mut Tx,
    ) {
        // Category switches remount the grid; land the change in a single frame with inline
        // results (see set_emoji_tab) so two unrelated result sets never superimpose.
        tx.instant();
        self.emoticon_category = category;
        self.emoji_menu = None;
        self.emoji_menu_index = 0;
        self.selected = 0;
        self.reset_list_scroll();
        self.invalidate_snapshot();
        self.recompute_sync(true);
        tx.scroll_to_instant("emoji-scroll", 0.0, 0.0);
        tx.focus("query", false);
    }

    pub fn emoji_dropdown_open(&self, dropdown: crate::emoji::EmojiDropdown) -> bool {
        self.emoji_menu == Some(dropdown)
    }

    fn open_emoji_dropdown(&mut self, dropdown: crate::emoji::EmojiDropdown, tx: &mut Tx) {
        if self.scope != Scope::Emoji || self.modal.is_open() || self.subview.is_some() {
            return;
        }
        if dropdown == crate::emoji::EmojiDropdown::Tone
            && self.emoji_tab == crate::emoji::EmojiTab::Emoticons
        {
            return;
        }
        if self.panel_open {
            self.reset_panel_state();
        }
        self.emoji_menu = Some(dropdown);
        self.emoji_menu_index = match dropdown {
            crate::emoji::EmojiDropdown::Category => match self.emoji_tab {
                crate::emoji::EmojiTab::Emoji => self.emoji_category.index(),
                crate::emoji::EmojiTab::Emoticons => self.emoticon_category.index(),
            },
            crate::emoji::EmojiDropdown::Tone => usize::from(self.local.emoji_skin_tone.min(5)),
        };
        self.notice = None;
        tx.focus("query", false);
    }

    pub fn toggle_emoji_dropdown(&mut self, dropdown: crate::emoji::EmojiDropdown, tx: &mut Tx) {
        if self.emoji_menu == Some(dropdown) {
            self.close_emoji_dropdown(tx);
        } else {
            self.open_emoji_dropdown(dropdown, tx);
        }
    }

    pub fn close_emoji_dropdown(&mut self, tx: &mut Tx) {
        self.emoji_menu = None;
        tx.focus("query", false);
    }

    pub fn hover_emoji_menu(&mut self, index: usize) {
        let Some(dropdown) = self.emoji_menu else {
            return;
        };
        if index < self.emoji_menu_option_count(dropdown) && self.emoji_menu_index != index {
            self.emoji_menu_index = index;
        }
    }

    pub fn move_emoji_menu(&mut self, delta: isize) {
        let Some(dropdown) = self.emoji_menu else {
            return;
        };
        let len = self.emoji_menu_option_count(dropdown) as isize;
        if len > 0 {
            self.emoji_menu_index =
                (self.emoji_menu_index as isize + delta).rem_euclid(len) as usize;
        }
    }

    pub fn select_emoji_menu_option(&mut self, index: usize, tx: &mut Tx) {
        let Some(dropdown) = self.emoji_menu else {
            return;
        };
        if index >= self.emoji_menu_option_count(dropdown) {
            return;
        }
        self.emoji_menu_index = index;
        match dropdown {
            crate::emoji::EmojiDropdown::Category => match self.emoji_tab {
                crate::emoji::EmojiTab::Emoji => {
                    self.set_emoji_category(crate::emoji::EmojiCategory::from_index(index), tx);
                }
                crate::emoji::EmojiTab::Emoticons => {
                    self.set_emoticon_category(
                        crate::kaomoji::EmoticonCategory::from_index(index),
                        tx,
                    );
                }
            },
            crate::emoji::EmojiDropdown::Tone => self.set_emoji_skin_tone(index as u8, tx),
        }
    }

    fn confirm_emoji_menu(&mut self, tx: &mut Tx) {
        self.select_emoji_menu_option(self.emoji_menu_index, tx);
    }

    pub fn set_emoji_category(&mut self, category: crate::emoji::EmojiCategory, tx: &mut Tx) {
        // Category switches remount the grid; land the change in a single frame with inline
        // results (see set_emoji_tab) so two unrelated result sets never superimpose.
        tx.instant();
        self.emoji_category = category;
        self.local.emoji_category = category.index() as u8;
        self.persist_local();
        self.emoji_menu = None;
        self.emoji_menu_index = 0;
        self.selected = 0;
        self.reset_list_scroll();
        self.invalidate_snapshot();
        self.recompute_sync(true);
        tx.scroll_to_instant("emoji-scroll", 0.0, 0.0);
        tx.focus("query", false);
    }

    pub fn set_emoji_skin_tone(&mut self, tone: u8, tx: &mut Tx) {
        let tone = tone.min(5);
        self.emoji_menu = None;
        self.emoji_menu_index = 0;
        if self.local.emoji_skin_tone == tone {
            tx.focus("query", false);
            return;
        }
        let previous_id = self.selected_row().map(|row| row.id.clone());
        self.local.emoji_skin_tone = tone;
        self.persist_local();
        self.invalidate_snapshot();
        self.recompute(false);
        if self.search_service.is_none() {
            self.select_preserving_id(previous_id);
        } else {
            self.pending_selection = previous_id;
        }
        tx.focus("query", false);
    }

    /// Active invocation-pattern argument context for the selected quicklink, parameterised
    /// script command, or parameterised snippet whose keyword begins the current query.
    pub fn invocation_context(&self) -> Option<InvocationContext> {
        let row = self.selected_row()?;
        let pattern_str = match row.kind {
            RowKind::Quicklink | RowKind::Command => {
                let command = self.catalog.commands.iter().find(|cmd| cmd.id == row.id)?;
                command_invocation_pattern(command)?
            }
            RowKind::Snippet => {
                let snippet = self
                    .catalog
                    .snippets
                    .iter()
                    .find(|snippet| snippet.id == row.id)?;
                snippet_invocation_pattern(snippet)?
            }
            _ => return None,
        };
        let pattern = crate::quicklink::parse_pattern(pattern_str).ok()?;
        if !pattern.has_arguments() {
            return None;
        }
        let input = crate::quicklink::parse_input_with(&pattern, &self.query.text)?;
        let active =
            crate::quicklink::active_arg_index(&input, self.query.anchor, self.query.focus);
        Some(InvocationContext {
            pattern,
            input,
            active,
        })
    }

    #[cfg(test)]
    pub fn quicklink_context(&self) -> Option<InvocationContext> {
        self.invocation_context()
    }

    #[cfg(test)]
    pub fn search_generation_for_test(&self) -> u64 {
        self.search_generation
    }

    /// Select an argument range in the query field (or position the caret for a missing value).
    pub fn focus_invocation_arg(&mut self, index: usize, tx: &mut Tx) -> bool {
        let Some(context) = self.invocation_context() else {
            return false;
        };
        let Some(range) = context.input.ranges.get(index).cloned() else {
            return false;
        };
        if range.is_empty() {
            let mut appended = false;
            if !self.query.text.is_empty() && !self.query.text.ends_with(char::is_whitespace) {
                self.query.text.push(' ');
                appended = true;
            }
            let end = self.query.text.len();
            self.query.anchor = end;
            self.query.focus = end;
            tx.focus("query", false);
            if appended {
                self.query.focused = true;
                self.on_query_changed(tx);
            }
            return true;
        }
        self.query.anchor = range.start;
        self.query.focus = range.end;
        tx.focus("query", false);
        true
    }

    /// `Tab` / `Shift+Tab` through the active invocation pattern's argument placeholders.
    pub fn cycle_invocation_arg(&mut self, backwards: bool, tx: &mut Tx) -> bool {
        let Some(context) = self.invocation_context() else {
            return false;
        };
        let count = context.pattern.placeholders.len();
        if count == 0 {
            return false;
        }
        let active = context.active.unwrap_or(0).min(count - 1);
        let first_missing = context.input.missing_index();
        let target = if backwards {
            if active > 0 {
                active - 1
            } else if first_missing.is_none() {
                count - 1
            } else {
                active
            }
        } else if let Some(missing) = first_missing {
            if active < missing {
                (active + 1).min(missing)
            } else {
                missing
            }
        } else {
            (active + 1) % count
        };
        self.focus_invocation_arg(target, tx)
    }

    /// Block launching an incomplete parameterised quicklink/script: focus its first missing
    /// argument, or move a fuzzy title match into the keyword's argument flow.
    fn handle_incomplete_invocation_submit(&mut self, tx: &mut Tx) -> bool {
        let Some(row) = self.selected_row() else {
            return false;
        };
        let pattern_str = match row.kind {
            RowKind::Quicklink | RowKind::Command => {
                let Some(command) = self.catalog.commands.iter().find(|cmd| cmd.id == row.id)
                else {
                    return false;
                };
                let Some(pattern) = command_invocation_pattern(command) else {
                    return false;
                };
                pattern
            }
            RowKind::Snippet => {
                let Some(snippet) = self
                    .catalog
                    .snippets
                    .iter()
                    .find(|snippet| snippet.id == row.id)
                else {
                    return false;
                };
                let Some(pattern) = snippet_invocation_pattern(snippet) else {
                    return false;
                };
                pattern
            }
            _ => return false,
        };
        let Ok(pattern) = crate::quicklink::parse_pattern(pattern_str) else {
            return false;
        };
        if !pattern.has_arguments() {
            return false;
        }
        if let Some(input) = crate::quicklink::parse_input_with(&pattern, &self.query.text) {
            if input.is_complete() {
                return false;
            }
            let missing = input.missing_index().unwrap_or(0);
            self.focus_invocation_arg(missing, tx);
            return true;
        }
        let text = format!("{} ", pattern.keyword);
        self.query = TextEdit::new(text);
        self.query.focused = true;
        self.query.anchor = self.query.text.len();
        self.query.focus = self.query.text.len();
        self.on_query_changed(tx);
        if self.invocation_context().is_some() {
            self.focus_invocation_arg(0, tx);
        } else {
            tx.focus("query", false);
        }
        true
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
        self.auto_close_panel_if_empty();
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

    /// Jump to the first row of the previous or next visible result section, wrapping at the
    /// ends. Returns `false` when there are fewer than two section groups (for example inside a
    /// dedicated scope or a single-section result list).
    pub fn move_section_selection(&mut self, delta: isize, tx: &mut Tx) -> bool {
        if self.subview.is_some() || self.modal.is_open() || self.panel_open {
            return false;
        }
        let mut starts = Vec::new();
        let mut after_header = false;
        for entry in &self.entries {
            match entry {
                ListEntry::Header { .. } => after_header = true,
                ListEntry::Row(index) if after_header => {
                    starts.push(*index);
                    after_header = false;
                }
                _ => {}
            }
        }
        if starts.len() < 2 {
            return false;
        }
        let current = starts
            .iter()
            .rposition(|&start| start <= self.selected)
            .unwrap_or(0);
        let next = (current as isize + delta).rem_euclid(starts.len() as isize) as usize;
        let target = starts[next];
        if target != self.selected {
            self.selected = target;
            self.reset_preview_scroll();
            self.refresh_panel_actions();
            tx.scroll_into_view(self.anchor_key(target));
        }
        true
    }

    fn handle_emoji_picker_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let ctrl = ev.mods.ctrl || ev.mods.cmd;
        if ctrl && ev.mods.shift && !ev.mods.alt {
            let ch = match &ev.key {
                Key::Command(c) => Some(*c),
                Key::Text(t) if t.chars().count() == 1 => t.chars().next(),
                _ => None,
            };
            if let Some(ch) = ch {
                match ch.to_ascii_lowercase() {
                    'p' => {
                        self.emoji_menu = None;
                        self.run_panel_action(PanelAction::TogglePin, tx);
                        return true;
                    }
                    'v' => {
                        self.emoji_menu = None;
                        self.run_panel_action(PanelAction::PasteEmoji, tx);
                        return true;
                    }
                    _ => {}
                }
            }
        }
        if let Some(dropdown) = self.emoji_menu {
            if let Some(ch) = ctrl_char(ev) {
                match ch {
                    't' => {
                        self.toggle_emoji_dropdown(crate::emoji::EmojiDropdown::Category, tx);
                        return true;
                    }
                    'y' => {
                        self.toggle_emoji_dropdown(crate::emoji::EmojiDropdown::Tone, tx);
                        return true;
                    }
                    _ => {
                        self.emoji_menu = None;
                        return false;
                    }
                }
            }
            if !ev.mods.ctrl && !ev.mods.cmd && !ev.mods.alt {
                match &ev.key {
                    Key::Up => {
                        self.move_emoji_menu(-1);
                        return true;
                    }
                    Key::Down => {
                        self.move_emoji_menu(1);
                        return true;
                    }
                    Key::Home => {
                        self.emoji_menu_index = 0;
                        return true;
                    }
                    Key::End => {
                        self.emoji_menu_index =
                            self.emoji_menu_option_count(dropdown).saturating_sub(1);
                        return true;
                    }
                    Key::Enter => {
                        self.confirm_emoji_menu(tx);
                        return true;
                    }
                    Key::Escape => {
                        self.close_emoji_dropdown(tx);
                        return true;
                    }
                    Key::Left | Key::Right | Key::PageUp | Key::PageDown => {
                        // Close the dropdown without also moving the grid selection.
                        self.close_emoji_dropdown(tx);
                        return true;
                    }
                    _ => {}
                }
            }
            self.emoji_menu = None;
        }
        if let Some(ch) = ctrl_char(ev) {
            match ch {
                't' => {
                    self.toggle_emoji_dropdown(crate::emoji::EmojiDropdown::Category, tx);
                    return true;
                }
                'y' => {
                    if self.emoji_tab == crate::emoji::EmojiTab::Emoji {
                        self.toggle_emoji_dropdown(crate::emoji::EmojiDropdown::Tone, tx);
                    }
                    return true;
                }
                _ => {}
            }
        }
        if ev.key == Key::Tab && !ev.mods.ctrl && !ev.mods.cmd && !ev.mods.alt && !ev.mods.shift {
            self.toggle_emoji_tab(tx);
            return true;
        }
        if ev.mods.ctrl || ev.mods.cmd || ev.mods.alt || ev.mods.shift {
            return false;
        }
        let direction = match &ev.key {
            Key::Left => "left",
            Key::Right => "right",
            Key::Up => "up",
            Key::Down => "down",
            Key::PageUp => "page_up",
            Key::PageDown => "page_down",
            Key::Home => "home",
            Key::End => "end",
            _ => return false,
        };
        let len = self.results.len();
        if len == 0 {
            return true;
        }
        if let Some((next, row)) = crate::emoji::move_grid_selection(
            self.selected,
            len,
            self.emoji_pinned_count(),
            self.emoji_grid_columns(),
            direction,
        ) {
            if next != self.selected {
                self.selected = next;
                self.refresh_panel_actions();
            }
            tx.scroll_into_view(format!("emoji-grid-row-{row}"));
        }
        true
    }

    pub fn move_selection(&mut self, delta: isize, tx: &mut Tx) {
        if self.subview.is_some() || self.modal.is_open() {
            return;
        }
        if self.panel_open {
            self.move_panel(delta, tx);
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
        self.reset_panel_state();
        self.abort_script_view();
        if self.plugin_view.is_some() {
            self.plugin_view = None;
            self.plugin_form_edits.clear();
        }
        self.subview = None;
        if self.scope == scope {
            self.rebuild_entries();
            tx.focus("query", false);
            return;
        }
        self.scope = scope;
        self.tab_switch_anim = true;
        self.selected = 0;
        self.notice = None;
        self.multi_selected.clear();
        self.path_back.clear();
        self.path_forward.clear();
        self.lib_mode = LibAddMode::None;
        self.cancel_capture_operations();
        self.reset_file_preview();
        self.reset_list_scroll();
        self.reset_preview_scroll();
        self.invalidate_snapshot();
        self.maybe_schedule_live_eval();
        self.recompute(true);
        tx.scroll_to_instant("results-scroll", 0.0, 0.0);
        if scope == Scope::Emoji {
            tx.scroll_to_instant("emoji-scroll", 0.0, 0.0);
        }
        tx.focus("query", false);
    }

    pub fn set_clip_filter(&mut self, filter: ClipFilter, tx: &mut Tx) {
        self.reset_panel_state();
        if self.clip_filter == filter {
            self.query.focused = true;
            tx.focus("query", false);
            return;
        }
        self.query.focused = true;
        self.clip_filter = filter;
        self.tab_switch_anim = true;
        self.selected = 0;
        self.notice = None;
        self.reset_list_scroll();
        self.reset_preview_scroll();
        self.invalidate_snapshot();
        self.recompute(true);
        tx.scroll_to_instant("results-scroll", 0.0, 0.0);
        tx.focus("query", false);
    }

    pub fn cycle_clip_filter(&mut self, tx: &mut Tx) {
        self.set_clip_filter(self.clip_filter.next(), tx);
    }

    #[cfg(test)]
    pub fn available_scopes(&self) -> Vec<Scope> {
        Scope::ALL.to_vec()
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
        self.clip_thumbs.remove(id);
        self.clip_thumb_order.retain(|existing| existing != id);
        if self
            .clip_preview
            .as_ref()
            .is_some_and(|(current, _)| current == id)
        {
            self.clip_preview = None;
        }
        for key in [format!("thumb:{id}"), format!("preview:{id}")] {
            self.clip_image_pending.remove(&key);
            self.clip_image_failed.remove(&key);
        }
    }

    fn evict_all_clip_icons(&mut self) {
        self.clip_thumbs.clear();
        self.clip_thumb_order.clear();
        self.clip_preview = None;
        self.clip_image_pending.clear();
        self.clip_image_failed.clear();
    }

    fn prune_clip_icons(&mut self) {
        let live: HashSet<String> = self
            .clipboard
            .read()
            .entries
            .iter()
            .filter(|clip| clip.kind == crate::model::ClipKind::Image)
            .map(|clip| clip.id.clone())
            .collect();
        self.clip_thumbs.retain(|id, _| live.contains(id));
        self.clip_thumb_order.retain(|id| live.contains(id));
        if self
            .clip_preview
            .as_ref()
            .is_some_and(|(id, _)| !live.contains(id))
        {
            self.clip_preview = None;
        }
        let id_live = |key: &str| key.split_once(':').is_some_and(|(_, id)| live.contains(id));
        self.clip_image_pending.retain(|key| id_live(key));
        self.clip_image_failed.retain(|key| id_live(key));
    }

    // ---- Plugin views ------------------------------------------------------------------------

    /// Request bounded artwork for the icons visible in the active plugin view.
    pub(crate) fn queue_plugin_view_artwork(&mut self) {
        let Some(view) = self.plugin_view.as_ref() else {
            return;
        };
        let plugin_id = view.plugin_id.clone();
        let mut requests: Vec<(IconSource, u32, u32, bool)> = Vec::new();
        let push_icon = |requests: &mut Vec<(IconSource, u32, u32, bool)>,
                         icon: &Option<runecall_plugin_proto::ui::IconRef>,
                         width: u32,
                         height: u32,
                         priority: bool| {
            if let Some(icon) = icon
                && matches!(icon.source, IconSource::File(_) | IconSource::Url(_))
            {
                requests.push((icon.source.clone(), width, height, priority));
            }
        };
        if let Some(view) = self.plugin_view.as_ref()
            && let Some(bar) = &view.status_bar
        {
            push_icon(&mut requests, &bar.icon, 64, 64, true);
        }
        if let Some(entry) = view.top() {
            match &entry.view {
                runecall_plugin_proto::ui::View::List(list) => {
                    if let Some(item) = view.selected_list_item()
                        && let Some(detail) = item.detail
                    {
                        if let Some(image) = &detail.image {
                            push_icon(&mut requests, &Some(image.clone()), 480, 360, true);
                        }
                        for meta in detail.metadata {
                            if let runecall_plugin_proto::ui::MetadataItem::TagList {
                                tags, ..
                            } = meta
                            {
                                for tag in tags {
                                    push_icon(&mut requests, &tag.icon, 64, 64, false);
                                }
                            }
                        }
                    }
                    let indices = entry.list_item_indices();
                    let window = 48usize;
                    let scroll_start =
                        ((entry.scroll_offset / 64.0).floor() as usize).saturating_sub(8);
                    let sel_start = entry.selected_index.saturating_sub(12);
                    for start in [scroll_start, sel_start] {
                        let end = start.saturating_add(window).min(indices.len());
                        let start = start.min(end);
                        for &(section_index, item_index) in &indices[start..end] {
                            if let Some(item) = list
                                .sections
                                .get(section_index)
                                .and_then(|section| section.items.get(item_index))
                            {
                                push_icon(&mut requests, &item.icon, 64, 64, false);
                            }
                        }
                    }
                }
                runecall_plugin_proto::ui::View::Grid(grid) => {
                    if let Some(item) = view.selected_grid_item()
                        && let Some(detail) = item.detail
                        && let Some(image) = &detail.image
                    {
                        push_icon(&mut requests, &Some(image.clone()), 480, 360, true);
                    }
                    let (width, height) = match grid.aspect {
                        runecall_plugin_proto::ui::GridAspect::Square => (240, 240),
                        runecall_plugin_proto::ui::GridAspect::Portrait2x3 => (240, 360),
                        runecall_plugin_proto::ui::GridAspect::Landscape16x9 => (360, 203),
                    };
                    let sections = view.filtered_grid_items();
                    let items: Vec<_> = sections
                        .iter()
                        .flat_map(|section| section.items.iter())
                        .collect();
                    let columns = crate::plugins::ui_state::effective_grid_columns(grid.columns);
                    let window = 64usize;
                    let scroll_row = (entry.scroll_offset / 160.0).floor() as usize;
                    let scroll_start = scroll_row.saturating_sub(1) * columns;
                    let sel_start = (entry.selected_index / columns).saturating_sub(1) * columns;
                    for start in [scroll_start, sel_start] {
                        let end = start.saturating_add(window).min(items.len());
                        let start = start.min(end);
                        for item in &items[start..end] {
                            push_icon(
                                &mut requests,
                                &Some(item.image.clone()),
                                width,
                                height,
                                false,
                            );
                            if let Some(badge) = &item.badge {
                                push_icon(&mut requests, &badge.icon, 64, 64, false);
                            }
                        }
                    }
                }
                runecall_plugin_proto::ui::View::Detail(detail) => {
                    push_icon(&mut requests, &detail.content.image, 480, 360, true);
                    for meta in &detail.content.metadata {
                        if let runecall_plugin_proto::ui::MetadataItem::TagList { tags, .. } = meta
                        {
                            for tag in tags {
                                push_icon(&mut requests, &tag.icon, 64, 64, false);
                            }
                        }
                    }
                }
                runecall_plugin_proto::ui::View::Form(_) => {}
            }
        }
        if requests.is_empty() {
            return;
        }
        let Some((permissions, plugin_dir, preferences)) = self
            .plugins
            .iter()
            .find(|plugin| plugin.manifest.id == plugin_id)
            .map(|plugin| {
                (
                    plugin.manifest.permissions.clone(),
                    plugin.plugin_dir.clone(),
                    plugin.manifest.preferences.clone(),
                )
            })
        else {
            return;
        };
        let cache_dir = self
            .paths
            .plugin_cache_dir
            .clone()
            .unwrap_or_else(|| std::env::temp_dir().join("runecall-plugin-cache"))
            .join(&plugin_id);
        let mut fs_vars = crate::plugins::default_fs_vars(Some(&plugin_dir));
        let plugin_paths = PluginPaths::from_state_paths(&self.paths);
        let store = PluginStore::new(plugin_paths.clone());
        crate::plugins::merge_preference_fs_vars(&mut fs_vars, &store, &plugin_id, &preferences);
        let generation = self.plugin_artwork_generation;
        for (source, max_width, max_height, priority) in requests {
            let key = artwork_cache_key(&plugin_id, &source, max_width, max_height);
            if self.plugin_artwork.contains_key(&key)
                || self.plugin_artwork_pending.contains(&key)
                || self.plugin_artwork_failed.contains(&key)
            {
                continue;
            }
            self.plugin_artwork_pending.insert(key.clone());
            self.host.load_plugin_artwork(PluginArtworkRequest {
                generation,
                lifecycle: ArtworkLifecycle::Plugin,
                plugin_id: plugin_id.clone(),
                key,
                source,
                max_width,
                max_height,
                permissions: permissions.clone(),
                cache_dir: cache_dir.clone(),
                plugin_dir: plugin_dir.clone(),
                fs_vars: fs_vars.clone(),
                preferences: preferences.clone(),
                plugin_paths: plugin_paths.clone(),
                priority,
            });
        }
    }

    fn remember_marketplace_icon_failure(&mut self, key: String) {
        if self.marketplace_icons.contains_key(&key) {
            return;
        }
        const MAX_FAILED_MARKETPLACE_ICONS: usize = 512;
        if self.marketplace_icon_failed.len() >= MAX_FAILED_MARKETPLACE_ICONS {
            self.marketplace_icon_failed.clear();
        }
        self.marketplace_icon_failed.insert(key);
    }

    /// Resolve Marketplace artwork in display order: registry icon, installed icon, then None
    /// for the view's monogram fallback.
    pub fn marketplace_icon_for(
        &self,
        plugin_id: &str,
        icon_url: Option<&str>,
        installed: bool,
    ) -> Option<(&Pixels, bool)> {
        if let Some(icon_url) = icon_url {
            let key = marketplace_icon_cache_key(plugin_id, icon_url);
            if let Some(pixels) = self.marketplace_icons.get(&key) {
                return Some((pixels, self.marketplace_icon_monochrome.contains(&key)));
            }
        }
        if installed {
            return self.plugin_icon_for(plugin_id, None);
        }
        None
    }

    /// Queue one registry icon when its Marketplace card mounts. The exact URL host is the
    /// request's entire network allowlist; no installed manifest permissions are inherited.
    pub fn queue_marketplace_icon(&mut self, plugin_id: &str) {
        let Some(icon_url) = self
            .marketplace_plugins
            .iter()
            .find(|plugin| plugin.id == plugin_id)
            .and_then(|plugin| plugin.icon_url.clone())
        else {
            return;
        };
        let key = marketplace_icon_cache_key(plugin_id, &icon_url);
        if self.marketplace_icons.contains_key(&key)
            || self.marketplace_icon_pending.contains(&key)
            || self.marketplace_icon_failed.contains(&key)
        {
            return;
        }
        let Some(network_host) = marketplace_icon_network_host(&icon_url) else {
            self.remember_marketplace_icon_failure(key);
            return;
        };
        let cache_dir = self
            .paths
            .plugin_cache_dir
            .clone()
            .unwrap_or_else(|| std::env::temp_dir().join("runecall-plugin-cache"))
            .join("marketplace-icons");
        let request = PluginArtworkRequest {
            generation: MARKETPLACE_ARTWORK_GENERATION,
            lifecycle: ArtworkLifecycle::Marketplace,
            plugin_id: plugin_id.to_owned(),
            key: key.clone(),
            source: IconSource::Url(icon_url),
            max_width: MARKETPLACE_ICON_SIZE,
            max_height: MARKETPLACE_ICON_SIZE,
            permissions: runecall_plugin_proto::manifest::PermissionsSpec {
                network: vec![network_host],
                ..runecall_plugin_proto::manifest::PermissionsSpec::default()
            },
            cache_dir,
            plugin_dir: PathBuf::new(),
            fs_vars: HashMap::new(),
            preferences: Vec::new(),
            plugin_paths: PluginPaths::from_state_paths(&self.paths),
            priority: false,
        };
        self.marketplace_icon_pending.insert(key);
        self.host.load_plugin_artwork(request);
    }

    fn finish_marketplace_icon(&mut self, result: PluginArtworkResult, tx: &mut Tx) {
        self.marketplace_icon_pending.remove(&result.key);
        let Some((width, height, mut rgba)) = result.pixels else {
            self.remember_marketplace_icon_failure(result.key);
            return;
        };
        let monochrome = crate::plugins::artwork::normalize_monochrome_light_icon(&mut rgba);
        const MAX_CACHED_MARKETPLACE_ICONS: usize = 128;
        self.marketplace_icon_order
            .retain(|existing| existing != &result.key);
        self.marketplace_icons.remove(&result.key);
        self.marketplace_icon_monochrome.remove(&result.key);
        while self.marketplace_icons.len() >= MAX_CACHED_MARKETPLACE_ICONS {
            let Some(oldest) = self.marketplace_icon_order.pop_front() else {
                break;
            };
            self.marketplace_icons.remove(&oldest);
            self.marketplace_icon_monochrome.remove(&oldest);
        }
        self.marketplace_icon_order.push_back(result.key.clone());
        if monochrome {
            self.marketplace_icon_monochrome.insert(result.key.clone());
        } else {
            self.marketplace_icon_monochrome.remove(&result.key);
        }
        self.marketplace_icon_failed.remove(&result.key);
        self.marketplace_icons
            .insert(result.key, Pixels::from_rgba(width, height, rgba));
        self.animate_if_enabled(tx);
    }

    pub fn finish_plugin_artwork(&mut self, result: PluginArtworkResult, tx: &mut Tx) {
        if result.lifecycle == ArtworkLifecycle::Marketplace {
            self.finish_marketplace_icon(result, tx);
            return;
        }
        if result.generation != self.plugin_artwork_generation {
            return;
        }
        self.plugin_artwork_pending.remove(&result.key);
        let Some((width, height, rgba)) = result.pixels else {
            const MAX_FAILED_ARTWORK: usize = 512;
            if self.plugin_artwork_failed.len() >= MAX_FAILED_ARTWORK {
                self.plugin_artwork_failed.clear();
            }
            self.plugin_artwork_failed.insert(result.key);
            return;
        };
        const MAX_CACHED_ARTWORK: usize = 256;
        self.plugin_artwork_order
            .retain(|existing| existing != &result.key);
        while self.plugin_artwork.len() >= MAX_CACHED_ARTWORK {
            let Some(oldest) = self.plugin_artwork_order.pop_front() else {
                break;
            };
            self.plugin_artwork.remove(&oldest);
        }
        self.plugin_artwork_order.push_back(result.key.clone());
        self.plugin_artwork
            .insert(result.key, Pixels::from_rgba(width, height, rgba));
        self.animate_if_enabled(tx);
    }

    fn set_plugin_query_text(&mut self, text: &str) {
        let focused = self.query.focused;
        let mut edit = TextEdit::new(text);
        edit.focused = focused;
        self.query = edit;
    }

    fn schedule_active_plugin_toast_dismiss(&mut self) {
        self.plugin_toast_seq = self.plugin_toast_seq.wrapping_add(1);
        let seq = self.plugin_toast_seq;
        let delay = self
            .plugin_view
            .as_ref()
            .and_then(|view| view.toast.as_ref())
            .and_then(|toast| match toast.style {
                runecall_plugin_proto::ui::ToastStyle::Success
                | runecall_plugin_proto::ui::ToastStyle::Info => {
                    Some(std::time::Duration::from_secs(3))
                }
                runecall_plugin_proto::ui::ToastStyle::Error => {
                    Some(std::time::Duration::from_secs(5))
                }
                runecall_plugin_proto::ui::ToastStyle::Loading => None,
            });
        if let Some(delay) = delay {
            self.host.schedule_plugin_toast_clear(seq, delay);
        }
    }

    pub fn clear_plugin_toast_if_seq(&mut self, seq: u64, tx: &mut Tx) {
        if self.plugin_toast_seq != seq {
            return;
        }
        if let Some(view) = self.plugin_view.as_mut()
            && view.toast.is_some()
        {
            view.toast = None;
            self.animate_if_enabled(tx);
        }
    }

    fn plugin_toast_error(&mut self, message: impl Into<String>, tx: &mut Tx) {
        let toast = Toast {
            title: message.into(),
            message: None,
            style: ToastStyle::Error,
        };
        if let Some(view) = self.plugin_view.as_mut() {
            view.toast = Some(toast);
            self.schedule_active_plugin_toast_dismiss();
        } else {
            self.notice = Some(Notice::error(toast.title));
        }
        self.animate_if_enabled(tx);
    }

    fn plugin_toast_success(
        &mut self,
        title: impl Into<String>,
        message: Option<String>,
        tx: &mut Tx,
    ) {
        let toast = Toast {
            title: title.into(),
            message,
            style: ToastStyle::Success,
        };
        if let Some(view) = self.plugin_view.as_mut() {
            view.toast = Some(toast);
            self.schedule_active_plugin_toast_dismiss();
        } else {
            self.notice = Some(Notice::success(toast.title));
        }
        self.animate_if_enabled(tx);
    }

    pub fn open_plugin_command(
        &mut self,
        plugin_id: String,
        command_id: String,
        _title: String,
        tx: &mut Tx,
    ) {
        self.open_plugin_command_with_query(plugin_id, command_id, _title, String::new(), tx);
    }

    pub fn open_plugin_command_with_query(
        &mut self,
        plugin_id: String,
        command_id: String,
        _title: String,
        query: String,
        tx: &mut Tx,
    ) {
        self.prepare_plugin_command_state(plugin_id.clone(), command_id.clone(), query.clone());
        tx.focus("query", false);
        self.send_plugin_command_open(plugin_id, command_id, query);
    }

    fn open_plugin_command_without_tx(
        &mut self,
        plugin_id: String,
        command_id: String,
        query: String,
    ) {
        self.prepare_plugin_command_state(plugin_id.clone(), command_id.clone(), query.clone());
        self.send_plugin_command_open(plugin_id, command_id, query);
    }

    fn alloc_plugin_session_id(&mut self) -> u64 {
        let session_id = self.next_plugin_session_id;
        self.next_plugin_session_id = self.next_plugin_session_id.wrapping_add(1).max(1);
        session_id
    }

    fn prepare_plugin_command_state(
        &mut self,
        plugin_id: String,
        command_id: String,
        query: String,
    ) {
        self.record_usage(&format!("plugin:{plugin_id}:{command_id}"));
        let plugin_name = self
            .plugins
            .iter()
            .find(|plugin| plugin.manifest.id == plugin_id)
            .map(|plugin| plugin.manifest.name.clone())
            .unwrap_or_else(|| plugin_id.clone());
        let mut view = PluginViewState::new(plugin_id, plugin_name, command_id);
        view.session_id = self.alloc_plugin_session_id();
        view.generation = 1;
        view.loading = true;
        view.initial_query = (!query.is_empty()).then_some(query.clone());
        self.plugin_view = Some(view);
        self.sync_plugin_status_ticker();
        self.plugin_form_edits.clear();
        self.query = TextEdit::new(&query);
        self.query.focused = true;
        let previous = self.subview;
        if previous == Some(SubView::ScriptOutput) {
            self.abort_script_view();
        }
        self.reset_panel_state();
        self.subview = Some(SubView::Plugin);
        self.notice = None;
        self.reset_settings_scroll();
        self.reset_eval_hist_scroll();
        self.reset_palette_scroll();
        self.palette_selected = 0;
        if previous == Some(SubView::ScreenOcr) {
            self.reset_screen_ocr_scroll();
        }
        self.rebuild_entries();
        self.refresh_panel_actions();
    }

    fn send_plugin_command_open(&mut self, plugin_id: String, command_id: String, query: String) {
        let (session_id, generation) = self
            .plugin_view
            .as_ref()
            .map(|view| (view.session_id, view.generation))
            .unwrap_or((0, 1));
        self.host.plugin_request(PluginHostRequest::CommandOpen {
            plugin_id,
            session_id,
            generation,
            params: CommandOpenParams {
                command_id,
                query,
                arguments: serde_json::Value::Null,
            },
        });
    }

    fn plugin_command_for_prefix(&self, text: &str) -> Option<(String, String, String, String)> {
        let plugins = self.enabled_plugins();
        let (plugin, command, rest) = crate::plugins::route_plugin_prefix(
            text,
            &plugins,
            &self.local.view_keywords,
            &self.local.plugin_keywords,
        )?;
        Some((
            plugin.manifest.id.clone(),
            command.id.clone(),
            command.title.clone(),
            rest.to_owned(),
        ))
    }

    pub fn run_plugin_no_view(&mut self, plugin_id: String, command_id: String) {
        self.host.plugin_request(PluginHostRequest::CommandNoView {
            plugin_id,
            params: CommandNoViewParams {
                command_id,
                arguments: serde_json::Value::Null,
            },
        });
    }

    fn open_plugin_uri_for(&mut self, plugin_id: &str, uri: &str, tx: &mut Tx) {
        let Some(permissions) = self.plugin_permissions(plugin_id) else {
            self.plugin_toast_error("Plugin is no longer available", tx);
            return;
        };
        if let Err(error) = crate::plugins::permissions::check_open_uri(&permissions, uri) {
            self.plugin_toast_error(format!("Could not open link: {error}"), tx);
            return;
        }
        let restore_previous = self.visible;
        self.hide(tx);
        if let Err(error) = self
            .host
            .launch(&LaunchTarget::Url(uri.to_owned()), restore_previous)
        {
            self.reopen_with_error(format!("Could not open link: {error}"), tx);
        }
    }

    pub(crate) fn paste_external_text(&mut self, text: &str, tx: &mut Tx) {
        match self.host.copy_text(text) {
            Ok(()) => {
                let restore_previous = self.visible;
                self.hide(tx);
                if let Err(error) = self.host.paste_text(text, 0, restore_previous) {
                    self.host.show_hud("Copied - couldn't paste here", &error);
                }
            }
            Err(error) => self.plugin_toast_error(format!("Could not copy: {error}"), tx),
        }
    }

    fn check_plugin_clipboard_allowed(&self, plugin_id: &str) -> bool {
        let Some(plugin) = self
            .plugins
            .iter()
            .find(|plugin| plugin.manifest.id == plugin_id)
        else {
            return false;
        };
        crate::plugins::permissions::check_clipboard(&plugin.manifest.permissions).is_ok()
    }

    pub fn execute_plugin_index_entry(
        &mut self,
        plugin_id: String,
        entry: runecall_plugin_proto::rpc::IndexEntry,
        tx: &mut Tx,
    ) {
        match entry.action {
            PluginActionKind::OpenUri { uri } => {
                self.open_plugin_uri_for(&plugin_id, &uri, tx);
            }
            PluginActionKind::CopyText { text, conceal } => {
                if !self.check_plugin_clipboard_allowed(&plugin_id) {
                    self.notice = Some(Notice::error(
                        "Plugin is not permitted to access the clipboard",
                    ));
                    return;
                }
                let title = if conceal {
                    "Copied privately"
                } else {
                    "Copied"
                };
                self.copy_with_hud(&text, title, tx);
            }
            PluginActionKind::PasteText { text } => {
                if !self.check_plugin_clipboard_allowed(&plugin_id) {
                    self.notice = Some(Notice::error(
                        "Plugin is not permitted to access the clipboard",
                    ));
                    return;
                }
                self.paste_external_text(&text, tx);
            }
            PluginActionKind::Callback { payload } => {
                let Some(command_id) = payload
                    .get("command_id")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned)
                else {
                    return;
                };
                let Some(plugin) = self
                    .plugins
                    .iter()
                    .find(|plugin| plugin.manifest.id == plugin_id)
                    .cloned()
                else {
                    return;
                };
                let Some(command) = plugin
                    .manifest
                    .commands
                    .iter()
                    .find(|command| command.id == command_id)
                    .cloned()
                else {
                    return;
                };
                let arguments = payload
                    .get("arguments")
                    .cloned()
                    .unwrap_or(serde_json::Value::Null);
                match command.mode {
                    CommandMode::View => {
                        let query = payload
                            .get("query")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        let mut view = PluginViewState::new(
                            plugin_id.clone(),
                            plugin.manifest.name.clone(),
                            command_id.clone(),
                        );
                        view.session_id = self.alloc_plugin_session_id();
                        view.generation = 1;
                        view.loading = true;
                        view.initial_query = (!query.is_empty()).then_some(query.clone());
                        let session_id = view.session_id;
                        let generation = view.generation;
                        self.plugin_view = Some(view);
                        self.plugin_form_edits.clear();
                        self.query = TextEdit::new(query.clone());
                        self.query.focused = true;
                        self.open_subview(SubView::Plugin, tx);
                        self.host.plugin_request(PluginHostRequest::CommandOpen {
                            plugin_id,
                            session_id,
                            generation,
                            params: CommandOpenParams {
                                command_id,
                                query,
                                arguments,
                            },
                        });
                    }
                    CommandMode::NoView => {
                        self.host.plugin_request(PluginHostRequest::CommandNoView {
                            plugin_id,
                            params: CommandNoViewParams {
                                command_id,
                                arguments,
                            },
                        });
                    }
                    CommandMode::Index => {
                        self.host
                            .plugin_request(PluginHostRequest::CommandIndexSync {
                                plugin_id,
                                params: CommandIndexSyncParams { command_id },
                            });
                    }
                }
            }
            PluginActionKind::Pop
            | PluginActionKind::PopToRoot
            | PluginActionKind::ToggleDetail
            | PluginActionKind::SubmitForm => {}
        }
    }

    /// Apply an async result delivered by the plugin worker.
    pub fn finish_plugin_event(&mut self, event: PluginHostEvent, tx: &mut Tx) {
        match event {
            PluginHostEvent::Capabilities {
                plugin_id,
                capabilities,
            } => {
                self.plugin_capabilities.insert(plugin_id, capabilities);
            }
            PluginHostEvent::Frame {
                plugin_id,
                command_id,
                session_id,
                generation,
                frame,
            } => {
                let matches = self.plugin_view.as_ref().is_some_and(|view| {
                    view.plugin_id == plugin_id
                        && view.command_id == command_id
                        && session_id == Some(view.session_id)
                        && view.generation == generation
                });
                if !matches {
                    return;
                }
                let (prev_top_is_form, prev_top_id, prev_auto_loading_query) = self
                    .plugin_view
                    .as_ref()
                    .and_then(|view| view.top())
                    .map(|entry| {
                        (
                            matches!(entry.view, runecall_plugin_proto::ui::View::Form(_)),
                            entry.view_id().to_owned(),
                            entry.auto_loading_query.clone(),
                        )
                    })
                    .unwrap_or((false, String::new(), None));
                // A frame that arrives while the action drawer is open closes it via
                // reset_transient_overlays; capture the pre-drawer focus so it can be
                // restored instead of orphaning keyboard focus.
                let drawer_return_focus = self.plugin_view.as_ref().and_then(|view| {
                    if view.action_panel_open {
                        view.action_panel_return_focus.clone()
                    } else {
                        None
                    }
                });
                let drawer_before_identity = self.plugin_top_view_identity();
                let effect = self
                    .plugin_view
                    .as_mut()
                    .expect("checked above")
                    .apply_frame(*frame);
                self.schedule_active_plugin_toast_dismiss();
                self.sync_plugin_status_ticker();
                if effect.stationary {
                    tx.instant();
                } else {
                    self.animate_if_enabled(tx);
                }
                if effect.exit_plugin_view {
                    self.exit_plugin_view(tx);
                    return;
                }
                if effect.close_overlay {
                    self.plugin_view = None;
                    self.plugin_form_edits.clear();
                    self.subview = None;
                    self.hide(tx);
                    return;
                }
                let desired_query = self
                    .plugin_view
                    .as_ref()
                    .and_then(|view| view.top())
                    .map(|entry| entry.query.clone())
                    .unwrap_or_default();
                if self.query.text != desired_query {
                    self.set_plugin_query_text(&desired_query);
                }
                self.sync_plugin_form_edits();
                let (new_top_is_form, new_top_id) = self
                    .plugin_view
                    .as_ref()
                    .and_then(|view| view.top())
                    .map(|entry| {
                        (
                            matches!(entry.view, runecall_plugin_proto::ui::View::Form(_)),
                            entry.view_id().to_owned(),
                        )
                    })
                    .unwrap_or((false, String::new()));
                if new_top_is_form && (!prev_top_is_form || prev_top_id != new_top_id) {
                    self.focus_plugin_form_field(0, tx);
                } else if prev_top_is_form && !new_top_is_form {
                    self.query.focused = true;
                    tx.focus("query", false);
                }
                // Restore the pre-drawer focus when the frame closed the drawer. Form-ness
                // transitions run their own focus handling above; same-view frames and
                // navigation between non-form views (where HEAD kept focus on the query
                // throughout) restore the recorded key instead of orphaning focus.
                let view_changed = self.plugin_top_view_identity() != drawer_before_identity;
                let nav_between_non_forms = view_changed && !prev_top_is_form && !new_top_is_form;
                if let Some(key) = drawer_return_focus
                    && (!view_changed || nav_between_non_forms)
                    && self
                        .plugin_view
                        .as_ref()
                        .is_some_and(|view| !view.action_panel_open)
                {
                    self.restore_plugin_focus_key(&key, tx);
                }
                if let Some(sent_query) = prev_auto_loading_query {
                    let redispatch = self.plugin_view.as_mut().and_then(|view| {
                        let entry = view.top_mut()?;
                        if entry.view_id() == prev_top_id
                            && entry.client_filtering()
                            && entry.has_more()
                            && !entry.query.trim().is_empty()
                            && entry.query != sent_query
                        {
                            let query = entry.query.clone();
                            let view_id = entry.view_id().to_owned();
                            let filter_id = entry.filter_id();
                            entry.auto_loading = true;
                            entry.auto_loading_query = Some(query.clone());
                            view.generation = view.generation.wrapping_add(1);
                            view.loading = true;
                            Some((
                                view.plugin_id.clone(),
                                view.command_id.clone(),
                                view_id,
                                query,
                                filter_id,
                                view.session_id,
                                view.generation,
                            ))
                        } else {
                            None
                        }
                    });
                    if let Some((
                        plugin_id,
                        command_id,
                        view_id,
                        query,
                        filter_id,
                        session_id,
                        generation,
                    )) = redispatch
                    {
                        self.sync_plugin_status_ticker();
                        if effect.stationary {
                            tx.instant();
                        } else {
                            self.animate_if_enabled(tx);
                        }
                        self.host
                            .plugin_request(PluginHostRequest::EventSearchChanged {
                                plugin_id,
                                session_id,
                                generation,
                                debounce: false,
                                params: SearchChangedParams {
                                    command_id,
                                    view_id,
                                    query,
                                    filter_id,
                                },
                            });
                    }
                }
                self.queue_plugin_view_artwork();
            }
            PluginHostEvent::NoViewOutcome {
                plugin_id,
                command_id,
                outcome,
            } => {
                let mut shown_in_view = false;
                if let Some(view) = self.plugin_view.as_mut()
                    && view.plugin_id == plugin_id
                    && view.command_id == command_id
                    && let Some(toast) = &outcome.toast
                {
                    view.toast = Some(toast.clone());
                    shown_in_view = true;
                }
                if shown_in_view {
                    self.schedule_active_plugin_toast_dismiss();
                }
                if let Some(toast) = &outcome.toast
                    && !shown_in_view
                {
                    self.notice = Some(plugin_notice_from_toast(toast));
                    self.host
                        .show_hud(&toast.title, toast.message.as_deref().unwrap_or(""));
                }
                self.animate_if_enabled(tx);
                if outcome.close_overlay {
                    if self.subview == Some(SubView::Plugin) {
                        self.exit_plugin_view(tx);
                    }
                    if self.visible {
                        self.hide(tx);
                    }
                }
            }
            PluginHostEvent::IndexReplaced { plugin_id, entries } => {
                self.plugin_indices.insert(plugin_id, entries);
                self.invalidate_snapshot();
                if self.visible && self.subview.is_none() {
                    self.recompute(false);
                }
            }
            PluginHostEvent::Error {
                plugin_id,
                session_id,
                generation,
                message,
            } => {
                if let Some(sid) = session_id {
                    if let Some(view) = self.plugin_view.as_mut()
                        && view.plugin_id == plugin_id
                        && view.session_id == sid
                        && view.generation == generation
                    {
                        view.loading = false;
                        view.pending_status_action_id = None;
                        view.error = Some(message);
                        if let Some(entry) = view.top_mut() {
                            entry.auto_loading = false;
                            entry.auto_loading_query = None;
                        }
                        self.sync_plugin_status_ticker();
                        self.animate_if_enabled(tx);
                    }
                } else if self.visible {
                    self.notice = Some(Notice::error(message));
                    self.animate_if_enabled(tx);
                } else {
                    self.host.show_hud("Plugin error", &message);
                }
            }
        }
    }

    pub(crate) fn on_plugin_query_changed(&mut self, tx: &mut Tx) {
        let query = self.query.text.clone();
        let mut client_filtered = false;
        let mut debounce = true;
        let request = {
            let Some(view) = self.plugin_view.as_mut() else {
                return;
            };
            let Some(entry) = view.top_mut() else {
                return;
            };
            entry.query = query.clone();
            entry.selected_index = 0;
            entry.scroll_offset = 0.0;
            entry.scroll_measured = false;
            entry.refresh_list_cache();
            if entry.client_filtering() {
                client_filtered = true;
                if entry.has_more() && !query.trim().is_empty() && !entry.auto_loading {
                    entry.auto_loading = true;
                    entry.auto_loading_query = Some(query.clone());
                    debounce = false;
                    let view_id = entry.view_id().to_owned();
                    let filter_id = entry.filter_id();
                    view.generation = view.generation.wrapping_add(1);
                    view.loading = true;
                    Some((
                        view.plugin_id.clone(),
                        view.command_id.clone(),
                        view_id,
                        filter_id,
                        view.session_id,
                        view.generation,
                    ))
                } else {
                    None
                }
            } else {
                let view_id = entry.view_id().to_owned();
                let filter_id = entry.filter_id();
                view.generation = view.generation.wrapping_add(1);
                view.loading = true;
                Some((
                    view.plugin_id.clone(),
                    view.command_id.clone(),
                    view_id,
                    filter_id,
                    view.session_id,
                    view.generation,
                ))
            }
        };
        tx.scroll_to_instant("plugin-scroll", 0.0, 0.0);
        if client_filtered {
            self.queue_plugin_view_artwork();
        }
        if let Some((plugin_id, command_id, view_id, filter_id, session_id, generation)) = request {
            self.sync_plugin_status_ticker();
            self.animate_if_enabled(tx);
            self.host
                .plugin_request(PluginHostRequest::EventSearchChanged {
                    plugin_id,
                    session_id,
                    generation,
                    debounce,
                    params: SearchChangedParams {
                        command_id,
                        view_id,
                        query,
                        filter_id,
                    },
                });
        }
    }

    fn bump_plugin_generation(&mut self) -> Option<(String, String, String, u64, u64)> {
        let view = self.plugin_view.as_mut()?;
        view.pending_status_action_id = None;
        if let Some(entry) = view.top_mut() {
            entry.auto_loading = false;
        }
        let view_id = view.active_view_id().unwrap_or_default().to_owned();
        view.generation = view.generation.wrapping_add(1);
        Some((
            view.plugin_id.clone(),
            view.command_id.clone(),
            view_id,
            view.session_id,
            view.generation,
        ))
    }

    fn send_plugin_selection_changed(&mut self) {
        let Some(view) = self.plugin_view.as_ref() else {
            return;
        };
        let item_id = view.selected_item_id();
        let Some(view_id) = view.active_view_id().map(str::to_owned) else {
            return;
        };
        if item_id.is_empty() {
            return;
        }
        let session_id = view.session_id;
        let generation = view.generation;
        let plugin_id = view.plugin_id.clone();
        let command_id = view.command_id.clone();
        self.host
            .plugin_request(PluginHostRequest::EventSelectionChanged {
                plugin_id,
                session_id,
                generation,
                params: SelectionChangedParams {
                    command_id,
                    view_id,
                    item_id,
                },
            });
    }

    fn plugin_selected_anchor_key(&self) -> Option<String> {
        let view = self.plugin_view.as_ref()?;
        let entry = view.top()?;
        if view.selected_is_load_more() {
            return Some("plugin-load-more".to_owned());
        }
        match &entry.view {
            runecall_plugin_proto::ui::View::List(_) => {
                Some(format!("plugin-list-item-{}", entry.selected_index))
            }
            runecall_plugin_proto::ui::View::Grid(_) => {
                Some(format!("plugin-grid-item-{}", entry.selected_index))
            }
            runecall_plugin_proto::ui::View::Detail(_)
            | runecall_plugin_proto::ui::View::Form(_) => None,
        }
    }

    fn move_plugin_selection(&mut self, delta_row: isize, delta_col: isize, tx: &mut Tx) {
        let Some(view) = self.plugin_view.as_mut() else {
            return;
        };
        let before = view.top().map(|entry| entry.selected_index);
        let grid = view.top().is_some_and(|entry| entry.is_grid());
        if grid {
            view.move_grid_selection(delta_row, delta_col);
        } else {
            view.move_vertical_selection(delta_row);
        }
        let after = view.top().map(|entry| entry.selected_index);
        if before != after {
            if let Some(entry) = view.top_mut() {
                entry.split_detail_scroll_offset = 0.0;
                entry.split_detail_scroll_measured = false;
                entry.split_detail_scroll_fades = ScrollFades::default();
            }
            tx.scroll_to_instant("plugin-split-detail-scroll", 0.0, 0.0);
            if let Some(key) = self.plugin_selected_anchor_key() {
                tx.scroll_into_view(key);
            }
            self.send_plugin_selection_changed();
            self.queue_plugin_view_artwork();
            self.animate_if_enabled(tx);
        }
    }

    fn jump_plugin_section(&mut self, delta: isize, tx: &mut Tx) {
        let Some(view) = self.plugin_view.as_mut() else {
            return;
        };
        let before = view.top().map(|entry| entry.selected_index);
        view.jump_section_selection(delta);
        let after = view.top().map(|entry| entry.selected_index);
        if before != after {
            if let Some(entry) = view.top_mut() {
                entry.split_detail_scroll_offset = 0.0;
                entry.split_detail_scroll_measured = false;
                entry.split_detail_scroll_fades = ScrollFades::default();
            }
            tx.scroll_to_instant("plugin-split-detail-scroll", 0.0, 0.0);
            if let Some(key) = self.plugin_selected_anchor_key() {
                tx.scroll_into_view(key);
            }
            self.send_plugin_selection_changed();
            self.queue_plugin_view_artwork();
            self.animate_if_enabled(tx);
        }
    }

    fn request_plugin_load_more(&mut self, tx: &mut Tx) {
        let Some(view) = self.plugin_view.as_mut() else {
            return;
        };
        let Some(entry) = view.top() else {
            return;
        };
        if !entry.has_more() {
            return;
        }
        let cursor = entry.next_cursor();
        let view_id = entry.view_id().to_owned();
        view.generation = view.generation.wrapping_add(1);
        view.loading = true;
        let session_id = view.session_id;
        let generation = view.generation;
        let plugin_id = view.plugin_id.clone();
        let command_id = view.command_id.clone();
        self.animate_if_enabled(tx);
        self.host.plugin_request(PluginHostRequest::EventLoadMore {
            plugin_id,
            session_id,
            generation,
            params: LoadMoreParams {
                command_id,
                view_id,
                cursor,
            },
        });
    }

    fn activate_plugin_primary(&mut self, tx: &mut Tx) {
        let Some(view) = self.plugin_view.as_ref() else {
            return;
        };
        if view.selected_is_load_more() {
            self.request_plugin_load_more(tx);
            return;
        }
        let Some(action) = view.primary_action() else {
            return;
        };
        let item_id = view.selected_item_id();
        self.execute_plugin_action(action, &item_id, tx);
    }

    fn plugin_view_is_form(&self) -> bool {
        self.plugin_view
            .as_ref()
            .and_then(|view| view.top())
            .is_some_and(|entry| matches!(entry.view, runecall_plugin_proto::ui::View::Form(_)))
    }

    /// Active plugin forms (such as API key or OAuth setup flows) survive hide/reopen so the
    /// user can switch to a browser to copy a token or open a dashboard link without losing progress.
    fn plugin_form_preserved_across_hide(&self) -> bool {
        self.subview == Some(SubView::Plugin) && self.plugin_view_is_form()
    }

    pub fn invoke_plugin_form_action(
        &mut self,
        action: runecall_plugin_proto::ui::Action,
        tx: &mut Tx,
    ) {
        self.execute_plugin_action(action, "", tx);
    }

    fn plugin_form_field_target(&self, index: usize) -> Option<(String, Option<String>)> {
        self.plugin_view
            .as_ref()
            .and_then(|view| view.top())
            .and_then(|entry| match &entry.view {
                runecall_plugin_proto::ui::View::Form(form) => form
                    .fields
                    .get(index)
                    .map(|field| {
                        (
                            crate::plugin_view::plugin_form_control_key(field),
                            Some(format!("plugin-form-field-{}", field.id)),
                        )
                    })
                    .or_else(|| Some(("plugin-form-submit".to_owned(), None))),
                _ => None,
            })
    }

    /// Re-assert model focus flags so the requested control wins over any stale flag.
    fn apply_plugin_form_control_focus(&mut self, control_key: &str) {
        self.query.focused = false;
        for edit in self.plugin_form_edits.values_mut() {
            edit.focused = false;
        }
        if let Some(field_id) = control_key.strip_prefix("plugin-form-input-")
            && let Some(edit) = self.plugin_form_edits.get_mut(field_id)
        {
            edit.focused = true;
        }
    }

    fn focus_plugin_form_field(&mut self, index: usize, tx: &mut Tx) {
        let Some((control_key, block_key)) = self.plugin_form_field_target(index) else {
            return;
        };
        self.plugin_action_took_focus = true;
        self.apply_plugin_form_control_focus(&control_key);
        if let Some(block_key) = block_key {
            tx.scroll_into_view(block_key);
        }
        tx.focus(&control_key, false);
    }

    /// Deferred variant for re-show paths where the form controls remount on a later commit:
    /// a plain tx.focus ask is dropped when the element is not yet presented.
    fn focus_plugin_form_field_when_shown(&mut self, index: usize, tx: &mut Tx) {
        let Some((control_key, block_key)) = self.plugin_form_field_target(index) else {
            return;
        };
        self.apply_plugin_form_control_focus(&control_key);
        if let Some(block_key) = block_key {
            tx.scroll_into_view(block_key);
        }
        tx.focus_when_shown(&control_key, false);
    }

    fn submit_plugin_form(&mut self, tx: &mut Tx) {
        let values = {
            let Some(view) = self.plugin_view.as_mut() else {
                return;
            };
            match view.validate_form() {
                Ok(values) => values,
                Err(index) => {
                    self.focus_plugin_form_field(index, tx);
                    self.animate_if_enabled(tx);
                    return;
                }
            }
        };
        let Some(view) = self.plugin_view.as_mut() else {
            return;
        };
        let view_id = view.active_view_id().unwrap_or_default().to_owned();
        view.generation = view.generation.wrapping_add(1);
        view.loading = true;
        let session_id = view.session_id;
        let generation = view.generation;
        let plugin_id = view.plugin_id.clone();
        let command_id = view.command_id.clone();
        self.animate_if_enabled(tx);
        self.host
            .plugin_request(PluginHostRequest::EventFormSubmitted {
                plugin_id,
                session_id,
                generation,
                params: FormSubmittedParams {
                    command_id,
                    view_id,
                    values,
                },
            });
    }

    fn activate_plugin_secondary(&mut self, tx: &mut Tx) {
        let Some(view) = self.plugin_view.as_ref() else {
            return;
        };
        let is_form = matches!(
            view.top().map(|entry| &entry.view),
            Some(runecall_plugin_proto::ui::View::Form(_))
        );
        if is_form {
            self.submit_plugin_form(tx);
            return;
        }
        let Some(action) = view.secondary_action() else {
            return;
        };
        let item_id = view.selected_item_id();
        self.execute_plugin_action(action, &item_id, tx);
    }

    pub(crate) fn execute_plugin_action(
        &mut self,
        action: runecall_plugin_proto::ui::Action,
        item_id: &str,
        tx: &mut Tx,
    ) {
        let gated = self
            .plugin_view
            .as_mut()
            .is_some_and(|view| view.gate_action(item_id, &action));
        if gated {
            return;
        }
        self.perform_plugin_action(action, item_id, tx);
    }

    pub(crate) fn execute_plugin_status_action(
        &mut self,
        action: runecall_plugin_proto::ui::Action,
        item_id: &str,
        tx: &mut Tx,
    ) {
        if matches!(action.kind, PluginActionKind::Callback { .. })
            && let Some(view) = self.plugin_view.as_mut()
        {
            view.pending_status_action_id = Some(action.id.clone());
        }
        self.execute_plugin_action(action, item_id, tx);
    }

    fn perform_plugin_action(
        &mut self,
        action: runecall_plugin_proto::ui::Action,
        item_id: &str,
        tx: &mut Tx,
    ) {
        match action.kind {
            PluginActionKind::Callback { payload } => {
                let pending_status = self
                    .plugin_view
                    .as_ref()
                    .and_then(|view| view.pending_status_action_id.clone());
                let Some((plugin_id, command_id, view_id, session_id, generation)) =
                    self.bump_plugin_generation()
                else {
                    return;
                };
                if let Some(view) = self.plugin_view.as_mut() {
                    view.loading = true;
                    view.pending_status_action_id = pending_status;
                }
                self.sync_plugin_status_ticker();
                self.animate_if_enabled(tx);
                self.host
                    .plugin_request(PluginHostRequest::EventActionInvoked {
                        plugin_id,
                        session_id,
                        generation,
                        params: ActionInvokedParams {
                            command_id,
                            view_id,
                            item_id: item_id.to_owned(),
                            action_id: action.id,
                            payload,
                        },
                    });
            }
            PluginActionKind::OpenUri { uri } => {
                let plugin_id = self
                    .plugin_view
                    .as_ref()
                    .map(|view| view.plugin_id.clone())
                    .unwrap_or_default();
                self.open_plugin_uri_for(&plugin_id, &uri, tx);
            }
            PluginActionKind::CopyText { text, conceal } => {
                let plugin_id = self
                    .plugin_view
                    .as_ref()
                    .map(|view| view.plugin_id.clone())
                    .unwrap_or_default();
                if !self.check_plugin_clipboard_allowed(&plugin_id) {
                    self.plugin_toast_error("Clipboard access is not allowed by this plugin.", tx);
                    return;
                }
                let result = if conceal {
                    self.host.copy_text_concealed(&text)
                } else {
                    self.host.copy_text(&text)
                };
                match result {
                    Ok(()) => {
                        if conceal {
                            self.plugin_toast_success("Copied privately", None, tx);
                        } else {
                            self.plugin_toast_success("Copied", Some(preview_line(&text, 48)), tx);
                        }
                    }
                    Err(error) => {
                        self.plugin_toast_error(format!("Could not copy: {error}"), tx);
                    }
                }
            }
            PluginActionKind::PasteText { text } => {
                let plugin_id = self
                    .plugin_view
                    .as_ref()
                    .map(|view| view.plugin_id.clone())
                    .unwrap_or_default();
                if !self.check_plugin_clipboard_allowed(&plugin_id) {
                    self.plugin_toast_error("Clipboard access is not allowed by this plugin.", tx);
                    return;
                }
                self.paste_external_text(&text, tx);
            }
            PluginActionKind::Pop => self.pop_plugin_level(tx),
            PluginActionKind::PopToRoot => self.pop_plugin_to_root(tx),
            PluginActionKind::ToggleDetail => {
                if let Some(view) = self.plugin_view.as_mut()
                    && let Some(entry) = view.top_mut()
                {
                    entry.showing_detail = !entry.showing_detail;
                }
                self.animate_if_enabled(tx);
                self.queue_plugin_view_artwork();
            }
            PluginActionKind::SubmitForm => self.submit_plugin_form(tx),
        }
    }

    /// Focus key to restore when the plugin action drawer closes: the control that held
    /// keyboard focus before the drawer opened. Model focus flags are authoritative for
    /// bound text inputs (query and form fields); tx.focused() covers element-only controls.
    fn plugin_drawer_return_focus_key(&self, tx: &Tx) -> Option<String> {
        if self.query.focused {
            return Some("query".to_owned());
        }
        if let Some(entry) = self.plugin_view.as_ref().and_then(|view| view.top())
            && let runecall_plugin_proto::ui::View::Form(form) = &entry.view
        {
            for field in &form.fields {
                if self
                    .plugin_form_edits
                    .get(&field.id)
                    .is_some_and(|edit| edit.focused)
                {
                    return Some(crate::plugin_view::plugin_form_control_key(field));
                }
            }
        }
        // Element-only controls fall back to the framework's focused key; unkeyed
        // elements report fragile "#n" sibling-index pseudo-keys, which must not be
        // recorded as a restore target.
        tx.focused()
            .filter(|key| !key.starts_with('#'))
            .map(str::to_owned)
    }

    /// Index of the form field whose control key matches, for exact-field restoration.
    fn plugin_form_field_index_for_key(&self, key: &str) -> Option<usize> {
        let entry = self.plugin_view.as_ref()?.top()?;
        let runecall_plugin_proto::ui::View::Form(form) = &entry.view else {
            return None;
        };
        form.fields
            .iter()
            .position(|field| crate::plugin_view::plugin_form_control_key(field) == key)
    }

    /// Return keyboard focus to a control key, re-asserting the model focus flags that
    /// Rune text inputs bind to so the requested control wins deterministically.
    fn restore_plugin_focus_key(&mut self, key: &str, tx: &mut Tx) {
        self.query.focused = key == "query";
        for edit in self.plugin_form_edits.values_mut() {
            edit.focused = false;
        }
        if let Some(field_id) = key.strip_prefix("plugin-form-input-")
            && let Some(edit) = self.plugin_form_edits.get_mut(field_id)
        {
            edit.focused = true;
        }
        if let Some(index) = self.plugin_form_field_index_for_key(key)
            && let Some(entry) = self.plugin_view.as_mut().and_then(|view| view.top_mut())
        {
            entry.form_focus_index = index;
        }
        tx.focus(key, false);
    }

    /// Index of the form field currently holding model focus, for exact-field restoration.
    fn focused_plugin_form_field_index(&self) -> Option<usize> {
        let entry = self.plugin_view.as_ref()?.top()?;
        let runecall_plugin_proto::ui::View::Form(form) = &entry.view else {
            return None;
        };
        form.fields.iter().position(|field| {
            self.plugin_form_edits
                .get(&field.id)
                .is_some_and(|edit| edit.focused)
        })
    }

    /// Stable identity of the top plugin view, used to detect navigation during drawer actions.
    fn plugin_top_view_identity(&self) -> Option<(usize, String)> {
        use runecall_plugin_proto::ui::View;
        let view = self.plugin_view.as_ref()?;
        let entry = view.top()?;
        let (variant, id) = match &entry.view {
            View::List(v) => ("list", v.id.as_str()),
            View::Grid(v) => ("grid", v.id.as_str()),
            View::Detail(v) => ("detail", v.id.as_str()),
            View::Form(v) => ("form", v.id.as_str()),
        };
        Some((view.stack.len(), format!("{variant}:{id}")))
    }

    /// True when the plugin declared the `grid` capability during its
    /// handshake. Grid plugins reserve Right arrow for navigation
    /// plugin-wide, so the action drawer stays on Ctrl+K for them.
    fn plugin_declares_grid(&self, plugin_id: &str) -> bool {
        self.plugin_capabilities
            .get(plugin_id)
            .is_some_and(|capabilities| {
                capabilities
                    .iter()
                    .any(|capability| capability == runecall_plugin_proto::capabilities::GRID)
            })
    }

    pub fn toggle_plugin_action_panel(&mut self, tx: &mut Tx) {
        if self
            .plugin_view
            .as_ref()
            .is_some_and(|view| view.action_panel_open)
        {
            self.close_plugin_action_panel(tx);
            return;
        }
        let Some(view) = self.plugin_view.as_mut() else {
            return;
        };
        if view.flattened_actions().is_empty() {
            self.animate_if_enabled(tx);
            return;
        }
        let return_focus = self.plugin_drawer_return_focus_key(tx);
        // Record the exact field for hide/show restoration before focus moves to the drawer.
        if let Some(key) = return_focus.as_deref()
            && let Some(index) = self.plugin_form_field_index_for_key(key)
            && let Some(entry) = self.plugin_view.as_mut().and_then(|view| view.top_mut())
        {
            entry.form_focus_index = index;
        }
        // Clear model focus flags so the drawer can take keyboard focus from bound inputs.
        self.query.focused = false;
        for edit in self.plugin_form_edits.values_mut() {
            edit.focused = false;
        }
        let Some(view) = self.plugin_view.as_mut() else {
            return;
        };
        view.action_panel_open = true;
        view.action_panel_index = 0;
        view.action_panel_return_focus = return_focus;
        tx.focus("plugin-action-drawer", false);
        self.animate_if_enabled(tx);
    }

    fn close_plugin_action_panel(&mut self, tx: &mut Tx) {
        let return_focus = self.plugin_view.as_mut().and_then(|view| {
            view.action_panel_open = false;
            view.action_panel_index = 0;
            view.action_panel_return_focus.take()
        });
        if let Some(key) = return_focus {
            self.restore_plugin_focus_key(&key, tx);
        }
        self.animate_if_enabled(tx);
    }

    fn move_plugin_action_panel(&mut self, delta: isize, tx: &mut Tx) {
        let Some(view) = self.plugin_view.as_mut() else {
            return;
        };
        let count = view.flattened_actions().len();
        if count == 0 {
            view.action_panel_index = 0;
            return;
        }
        let next = (view.action_panel_index as isize + delta).clamp(0, count as isize - 1);
        view.action_panel_index = next as usize;
        tx.scroll_into_view(format!("plugin-action-{}", view.action_panel_index));
    }

    fn activate_plugin_drawer(&mut self, tx: &mut Tx) {
        let before_identity = self.plugin_top_view_identity();
        let (action, item_id, return_focus) = {
            let Some(view) = self.plugin_view.as_mut() else {
                return;
            };
            let rows = view.flattened_actions();
            let Some(row) = rows.get(view.action_panel_index.min(rows.len().saturating_sub(1)))
            else {
                return;
            };
            let action = row.action.clone();
            let item_id = view.selected_item_id();
            view.action_panel_open = false;
            view.action_panel_index = 0;
            view.action_panel_scroll_fades = ScrollFades::default();
            let return_focus = view.action_panel_return_focus.take();
            (action, item_id, return_focus)
        };
        self.animate_if_enabled(tx);
        self.plugin_action_took_focus = false;
        self.execute_plugin_action(action, &item_id, tx);
        // Restore the pre-drawer focus only when the action left the view unchanged and
        // did not run its own focus handling (for example form validation errors);
        // navigation actions run their own focus handling on the new view.
        let action_took_focus = std::mem::take(&mut self.plugin_action_took_focus);
        if !action_took_focus
            && self.plugin_top_view_identity() == before_identity
            && let Some(key) = return_focus
        {
            self.restore_plugin_focus_key(&key, tx);
        }
    }

    pub(crate) fn cancel_plugin_confirm(&mut self, tx: &mut Tx) {
        if let Some(view) = self.plugin_view.as_mut() {
            view.pending_confirm = None;
        }
        self.animate_if_enabled(tx);
    }

    pub(crate) fn confirm_plugin_confirm(&mut self, tx: &mut Tx) {
        let Some(pending) = self
            .plugin_view
            .as_mut()
            .and_then(|view| view.pending_confirm.take())
        else {
            return;
        };
        self.perform_plugin_action(pending.action, &pending.item_id, tx);
    }

    fn clear_plugin_query(&mut self, tx: &mut Tx) {
        let query = String::new();
        let request = {
            let Some(view) = self.plugin_view.as_mut() else {
                return;
            };
            let Some(entry) = view.top_mut() else {
                return;
            };
            entry.query.clear();
            entry.selected_index = 0;
            entry.scroll_offset = 0.0;
            entry.scroll_measured = false;
            if entry.client_filtering() {
                None
            } else {
                let view_id = entry.view_id().to_owned();
                let filter_id = entry.filter_id();
                view.generation = view.generation.wrapping_add(1);
                view.loading = true;
                Some((
                    view.plugin_id.clone(),
                    view.command_id.clone(),
                    view_id,
                    filter_id,
                    view.session_id,
                    view.generation,
                ))
            }
        };
        let focused = self.query.focused;
        let mut edit = TextEdit::new("");
        edit.focused = focused;
        self.query = edit;
        if let Some((plugin_id, command_id, view_id, filter_id, session_id, generation)) = request {
            self.host
                .plugin_request(PluginHostRequest::EventSearchChanged {
                    plugin_id,
                    session_id,
                    generation,
                    debounce: false,
                    params: SearchChangedParams {
                        command_id,
                        view_id,
                        query,
                        filter_id,
                    },
                });
        } else {
            self.queue_plugin_view_artwork();
        }
        self.animate_if_enabled(tx);
    }

    pub fn pop_plugin_level(&mut self, tx: &mut Tx) {
        let Some(view) = self.plugin_view.as_mut() else {
            return;
        };
        if view.stack.len() <= 1 {
            self.exit_plugin_view(tx);
            return;
        }
        let popped_view_id = view.active_view_id().unwrap_or_default().to_owned();
        view.stack.pop();
        view.refresh_loading_from_top();
        let active_view_id = view.active_view_id().unwrap_or_default().to_owned();
        let query = view
            .top()
            .map(|entry| entry.query.clone())
            .unwrap_or_default();
        view.action_panel_open = false;
        view.action_panel_index = 0;
        view.action_panel_return_focus = None;
        view.pending_confirm = None;
        view.generation = view.generation.wrapping_add(1);
        let session_id = view.session_id;
        let generation = view.generation;
        let plugin_id = view.plugin_id.clone();
        let command_id = view.command_id.clone();
        self.set_plugin_query_text(&query);
        self.sync_plugin_form_edits();
        if self.plugin_view_is_form() {
            self.focus_plugin_form_field(0, tx);
        } else {
            self.query.focused = true;
            tx.focus("query", false);
        }
        self.host.plugin_request(PluginHostRequest::EventNavPopped {
            plugin_id,
            session_id,
            generation,
            params: runecall_plugin_proto::rpc::NavPoppedParams {
                command_id,
                popped_view_id,
                active_view_id,
            },
        });
        self.animate_if_enabled(tx);
        self.queue_plugin_view_artwork();
    }

    fn pop_plugin_to_root(&mut self, tx: &mut Tx) {
        let Some(view) = self.plugin_view.as_mut() else {
            return;
        };
        if view.stack.len() <= 1 {
            self.exit_plugin_view(tx);
            return;
        }
        let popped_view_id = view.active_view_id().unwrap_or_default().to_owned();
        view.stack.truncate(1);
        view.refresh_loading_from_top();
        let active_view_id = view.active_view_id().unwrap_or_default().to_owned();
        let query = view
            .top()
            .map(|entry| entry.query.clone())
            .unwrap_or_default();
        view.action_panel_open = false;
        view.action_panel_index = 0;
        view.action_panel_return_focus = None;
        view.pending_confirm = None;
        view.generation = view.generation.wrapping_add(1);
        let session_id = view.session_id;
        let generation = view.generation;
        let plugin_id = view.plugin_id.clone();
        let command_id = view.command_id.clone();
        self.set_plugin_query_text(&query);
        self.sync_plugin_form_edits();
        if self.plugin_view_is_form() {
            self.focus_plugin_form_field(0, tx);
        } else {
            self.query.focused = true;
            tx.focus("query", false);
        }
        self.host.plugin_request(PluginHostRequest::EventNavPopped {
            plugin_id,
            session_id,
            generation,
            params: runecall_plugin_proto::rpc::NavPoppedParams {
                command_id,
                popped_view_id,
                active_view_id,
            },
        });
        self.animate_if_enabled(tx);
        self.queue_plugin_view_artwork();
    }

    fn sync_plugin_status_ticker(&self) {
        let active = self.visible
            && self.subview == Some(SubView::Plugin)
            && self
                .plugin_view
                .as_ref()
                .is_some_and(|view| view.status_bar_needs_ticker(self.settings.reduced_motion));
        self.host.set_plugin_status_ticker(active);
    }

    pub fn tick_plugin_status_viz(&mut self, tx: &mut Tx) {
        if !self.visible || self.subview != Some(SubView::Plugin) {
            self.host.set_plugin_status_ticker(false);
            return;
        }
        let reduced_motion = self.settings.reduced_motion;
        let Some(view) = self.plugin_view.as_mut() else {
            self.host.set_plugin_status_ticker(false);
            return;
        };
        if !view.status_bar_needs_ticker(reduced_motion) {
            self.host.set_plugin_status_ticker(false);
            return;
        }
        if !reduced_motion {
            self.plugin_viz_phase = self.plugin_viz_phase.wrapping_add(1);
        }
        let mut end_event = None;
        if let Some(bar) = &view.status_bar
            && let Some(rate) = bar.progress_per_sec
            && rate > 0.0
        {
            if bar.progress.is_some() {
                view.status_bar_progress_offset =
                    (view.status_bar_progress_offset + rate * 0.033).min(1.0);
            }
            if bar.elapsed_secs.is_some() {
                view.status_bar_elapsed_offset_secs += 0.033;
            }
            if view.status_bar_elapsed_past_end() {
                view.status_bar_end_notified = true;
                end_event = Some((
                    view.plugin_id.clone(),
                    view.session_id,
                    view.generation,
                    view.command_id.clone(),
                    view.active_view_id().unwrap_or_default().to_owned(),
                    view.selected_item_id(),
                ));
            }
        }
        if let Some((plugin_id, session_id, generation, command_id, view_id, item_id)) = end_event {
            self.host
                .plugin_request(PluginHostRequest::EventActionInvoked {
                    plugin_id,
                    session_id,
                    generation,
                    params: ActionInvokedParams {
                        command_id,
                        view_id,
                        item_id,
                        action_id: "__status_bar_elapsed_end".to_owned(),
                        payload: serde_json::Value::Null,
                    },
                });
        }
        self.animate_if_enabled(tx);
    }

    pub fn exit_plugin_view(&mut self, tx: &mut Tx) {
        if self.plugin_view.is_none() && self.subview != Some(SubView::Plugin) {
            return;
        }
        self.plugin_view = None;
        self.plugin_form_edits.clear();
        self.sync_plugin_status_ticker();
        self.query = TextEdit::new("");
        self.query.focused = true;
        self.invalidate_snapshot();
        if self.subview == Some(SubView::Plugin) {
            self.close_subview(tx);
        } else {
            tx.focus("query", false);
        }
    }

    // ---- Plugin UI helpers used by the native Rune view --------------------------------

    pub fn set_plugin_filter(&mut self, filter_id: String, tx: &mut Tx) {
        let query = self.query.text.clone();
        let request = {
            let Some(view) = self.plugin_view.as_mut() else {
                return;
            };
            let Some(entry) = view.top_mut() else {
                return;
            };
            if entry.filter_id.as_deref() == Some(filter_id.as_str()) {
                return;
            }
            entry.filter_id = Some(filter_id.clone());
            entry.selected_index = 0;
            entry.scroll_offset = 0.0;
            entry.scroll_measured = false;
            let view_id = entry.view_id().to_owned();
            view.generation = view.generation.wrapping_add(1);
            view.loading = true;
            Some((
                view.plugin_id.clone(),
                view.command_id.clone(),
                view_id,
                view.session_id,
                view.generation,
            ))
        };
        if let Some((plugin_id, command_id, view_id, session_id, generation)) = request {
            tx.scroll_to_instant("plugin-scroll", 0.0, 0.0);
            tx.focus("query", false);
            self.host
                .plugin_request(PluginHostRequest::EventSearchChanged {
                    plugin_id,
                    session_id,
                    generation,
                    debounce: false,
                    params: SearchChangedParams {
                        command_id,
                        view_id,
                        query,
                        filter_id: Some(filter_id),
                    },
                });
            self.animate_if_enabled(tx);
        }
    }

    fn cycle_plugin_filter(&mut self, delta: isize, tx: &mut Tx) -> bool {
        let next_id = {
            let Some(view) = self.plugin_view.as_ref() else {
                return false;
            };
            let Some(entry) = view.top() else {
                return false;
            };
            let filter = match &entry.view {
                runecall_plugin_proto::ui::View::List(list) => list.filter_dropdown.as_ref(),
                runecall_plugin_proto::ui::View::Grid(grid) => grid.filter_dropdown.as_ref(),
                runecall_plugin_proto::ui::View::Detail(_)
                | runecall_plugin_proto::ui::View::Form(_) => None,
            };
            let Some(filter) = filter else {
                return false;
            };
            if filter.options.len() <= 1 {
                return false;
            }
            let active = entry.filter_id.as_deref().or(filter.value.as_deref());
            let current = active
                .and_then(|id| filter.options.iter().position(|option| option.id == id))
                .unwrap_or(0);
            let next =
                (current as isize + delta).rem_euclid(filter.options.len() as isize) as usize;
            filter.options[next].id.clone()
        };
        self.set_plugin_filter(next_id, tx);
        true
    }

    pub fn activate_plugin_list_index(&mut self, index: usize, tx: &mut Tx) {
        let total = self
            .plugin_view
            .as_ref()
            .map(PluginViewState::current_item_count)
            .unwrap_or(0);
        if total == 0 {
            return;
        }
        let Some(view) = self.plugin_view.as_mut() else {
            return;
        };
        let target = index.min(total - 1);
        if let Some(entry) = view.top_mut() {
            if entry.selected_index != target {
                entry.selected_index = target;
            }
            if view.selected_is_load_more() {
                self.request_plugin_load_more(tx);
                return;
            }
        }
        let Some(view) = self.plugin_view.as_ref() else {
            return;
        };
        let Some(action) = view.primary_action() else {
            self.animate_if_enabled(tx);
            return;
        };
        let item_id = view.selected_item_id();
        self.execute_plugin_action(action, &item_id, tx);
    }

    pub fn activate_plugin_grid_index(&mut self, index: usize, tx: &mut Tx) {
        self.activate_plugin_list_index(index, tx);
    }

    pub fn activate_plugin_load_more_ui(&mut self, tx: &mut Tx) {
        self.request_plugin_load_more(tx);
    }

    pub fn activate_plugin_drawer_index(&mut self, index: usize, tx: &mut Tx) {
        if let Some(view) = self.plugin_view.as_mut() {
            view.action_panel_index = index;
        }
        self.activate_plugin_drawer(tx);
    }

    pub fn toggle_plugin_form_checkbox(&mut self, field_id: &str, tx: &mut Tx) {
        if let Some(view) = self.plugin_view.as_mut() {
            view.toggle_form_checkbox(field_id);
        }
        self.animate_if_enabled(tx);
    }

    pub fn cycle_plugin_form_dropdown(&mut self, field_id: &str, delta: isize, tx: &mut Tx) {
        if let Some(view) = self.plugin_view.as_mut() {
            view.cycle_form_dropdown(field_id, delta);
        }
        self.animate_if_enabled(tx);
    }

    pub fn submit_plugin_form_ui(&mut self, tx: &mut Tx) {
        self.submit_plugin_form(tx);
    }

    pub fn open_plugin_uri(&mut self, plugin_id: &str, uri: &str, tx: &mut Tx) {
        self.open_plugin_uri_for(plugin_id, uri, tx);
    }

    /// Record the plugin viewport's scroll range on the active nav entry.
    pub fn update_plugin_scroll(&mut self, offset: f32, max: f32) -> bool {
        let max = max.max(0.0);
        let offset = offset.clamp(0.0, max);
        let Some(view) = self.plugin_view.as_mut() else {
            return false;
        };
        let Some(entry) = view.top_mut() else {
            return false;
        };
        let old_measured = entry.scroll_measured;
        let old_max = entry.scroll_max;
        let old_offset = entry.scroll_offset;
        let old_top = entry.scroll_fades.top;
        let old_bottom = entry.scroll_fades.bottom;
        entry.scroll_offset = offset;
        entry.scroll_max = max;
        entry.scroll_measured = true;
        entry.scroll_fades = ScrollFades {
            top: offset > 4.0,
            bottom: max - offset > 4.0,
        };
        let should_prefetch = !old_measured || (old_offset - offset).abs() >= 40.0;
        let changed = !old_measured
            || (old_max - max).abs() > 0.25
            || (old_offset - offset).abs() > 0.25
            || old_top != entry.scroll_fades.top
            || old_bottom != entry.scroll_fades.bottom;
        if should_prefetch {
            self.queue_plugin_view_artwork();
        }
        changed
    }

    /// Record the plugin action drawer viewport's scroll fades.
    pub fn update_plugin_action_scroll(&mut self, offset: f32, max: f32) -> bool {
        let max = max.max(0.0);
        let offset = offset.clamp(0.0, max);
        let Some(view) = self.plugin_view.as_mut() else {
            return false;
        };
        let next = ScrollFades {
            top: offset > 4.0,
            bottom: max - offset > 4.0,
        };
        if view.action_panel_scroll_fades == next {
            return false;
        }
        view.action_panel_scroll_fades = next;
        true
    }

    /// Record the split detail pane viewport's scroll range on the active nav entry.
    pub fn update_plugin_split_detail_scroll(&mut self, offset: f32, max: f32) -> bool {
        let max = max.max(0.0);
        let offset = offset.clamp(0.0, max);
        let Some(view) = self.plugin_view.as_mut() else {
            return false;
        };
        let Some(entry) = view.top_mut() else {
            return false;
        };
        let old_measured = entry.split_detail_scroll_measured;
        let old_max = entry.split_detail_scroll_max;
        let old_offset = entry.split_detail_scroll_offset;
        let old_fades = entry.split_detail_scroll_fades;
        entry.split_detail_scroll_offset = offset;
        entry.split_detail_scroll_max = max;
        entry.split_detail_scroll_measured = true;
        entry.split_detail_scroll_fades = ScrollFades {
            top: offset > 4.0,
            bottom: max - offset > 4.0,
        };
        !old_measured
            || (old_max - max).abs() > 0.25
            || (old_offset - offset).abs() > 0.25
            || old_fades != entry.split_detail_scroll_fades
    }

    fn scroll_plugin_split_detail(&mut self, delta: f32, tx: &mut Tx) {
        let next = {
            let Some(view) = self.plugin_view.as_mut() else {
                return;
            };
            let Some(entry) = view.top_mut() else {
                return;
            };
            let max = entry.split_detail_scroll_max.max(0.0);
            let next = (entry.split_detail_scroll_offset + delta).clamp(0.0, max);
            entry.split_detail_scroll_offset = next;
            next
        };
        if self.settings.reduced_motion {
            tx.scroll_to_instant("plugin-split-detail-scroll", 0.0, next);
        } else {
            tx.scroll_to("plugin-split-detail-scroll", 0.0, next);
        }
        tx.live_only();
    }

    /// Move keyboard focus between the plugin list and its split detail pane.
    /// Right arrow from the list focuses the pane; Left arrow (or Escape)
    /// returns to the list.
    pub fn set_plugin_split_detail_focus(&mut self, focused: bool, tx: &mut Tx) {
        let changed = {
            let Some(view) = self.plugin_view.as_mut() else {
                return;
            };
            let Some(entry) = view.top_mut() else {
                return;
            };
            let has_pane = entry.showing_detail
                && matches!(
                    entry.view,
                    runecall_plugin_proto::ui::View::List(_)
                        | runecall_plugin_proto::ui::View::Grid(_)
                );
            if !has_pane || entry.split_detail_focused == focused {
                false
            } else {
                entry.split_detail_focused = focused;
                true
            }
        };
        if changed {
            self.animate_if_enabled(tx);
        }
    }

    fn scroll_plugin_split_detail_edge(&mut self, to_end: bool, tx: &mut Tx) {
        let next = {
            let Some(view) = self.plugin_view.as_mut() else {
                return;
            };
            let Some(entry) = view.top_mut() else {
                return;
            };
            let next = if to_end {
                entry.split_detail_scroll_max.max(0.0)
            } else {
                0.0
            };
            entry.split_detail_scroll_offset = next;
            next
        };
        if self.settings.reduced_motion {
            tx.scroll_to_instant("plugin-split-detail-scroll", 0.0, next);
        } else {
            tx.scroll_to("plugin-split-detail-scroll", 0.0, next);
        }
        tx.live_only();
    }

    /// Record the plugin detail metadata viewport's scroll range on the active nav entry.
    pub fn update_plugin_detail_meta_scroll(&mut self, offset: f32, max: f32) -> bool {
        let max = max.max(0.0);
        let offset = offset.clamp(0.0, max);
        let Some(view) = self.plugin_view.as_mut() else {
            return false;
        };
        let Some(entry) = view.top_mut() else {
            return false;
        };
        let old_measured = entry.detail_meta_scroll_measured;
        let old_max = entry.detail_meta_scroll_max;
        let old_offset = entry.detail_meta_scroll_offset;
        let old_top = entry.detail_meta_scroll_fades.top;
        let old_bottom = entry.detail_meta_scroll_fades.bottom;
        entry.detail_meta_scroll_offset = offset;
        entry.detail_meta_scroll_max = max;
        entry.detail_meta_scroll_measured = true;
        entry.detail_meta_scroll_fades = ScrollFades {
            top: offset > 4.0,
            bottom: max - offset > 4.0,
        };
        !old_measured
            || (old_max - max).abs() > 0.25
            || (old_offset - offset).abs() > 0.25
            || old_top != entry.detail_meta_scroll_fades.top
            || old_bottom != entry.detail_meta_scroll_fades.bottom
    }

    /// Switch keyboard scrolling focus between the DetailView main pane and metadata rail.
    pub fn set_plugin_detail_pane(&mut self, meta_focused: bool, tx: &mut Tx) {
        let changed = {
            let Some(view) = self.plugin_view.as_mut() else {
                return;
            };
            let Some(entry) = view.top_mut() else {
                return;
            };
            let has_meta = matches!(
                &entry.view,
                runecall_plugin_proto::ui::View::Detail(detail) if !detail.content.metadata.is_empty()
            );
            if !has_meta || entry.detail_meta_focused == meta_focused {
                false
            } else {
                entry.detail_meta_focused = meta_focused;
                true
            }
        };
        if changed {
            self.animate_if_enabled(tx);
        }
    }

    fn scroll_plugin_detail(&mut self, delta: f32, tx: &mut Tx) {
        let target = {
            let Some(view) = self.plugin_view.as_mut() else {
                return;
            };
            let Some(entry) = view.top_mut() else {
                return;
            };
            if entry.detail_meta_focused {
                let max = entry.detail_meta_scroll_max.max(0.0);
                let next = (entry.detail_meta_scroll_offset + delta).clamp(0.0, max);
                entry.detail_meta_scroll_offset = next;
                ("plugin-detail-meta-scroll", next)
            } else {
                let max = entry.scroll_max.max(0.0);
                let next = (entry.scroll_offset + delta).clamp(0.0, max);
                entry.scroll_offset = next;
                ("plugin-scroll", next)
            }
        };
        if self.settings.reduced_motion {
            tx.scroll_to_instant(target.0, 0.0, target.1);
        } else {
            tx.scroll_to(target.0, 0.0, target.1);
        }
        tx.live_only();
    }

    fn scroll_plugin_detail_edge(&mut self, to_end: bool, tx: &mut Tx) {
        let target = {
            let Some(view) = self.plugin_view.as_mut() else {
                return;
            };
            let Some(entry) = view.top_mut() else {
                return;
            };
            if entry.detail_meta_focused {
                let next = if to_end {
                    entry.detail_meta_scroll_max.max(0.0)
                } else {
                    0.0
                };
                entry.detail_meta_scroll_offset = next;
                ("plugin-detail-meta-scroll", next)
            } else {
                let next = if to_end {
                    entry.scroll_max.max(0.0)
                } else {
                    0.0
                };
                entry.scroll_offset = next;
                ("plugin-scroll", next)
            }
        };
        if self.settings.reduced_motion {
            tx.scroll_to_instant(target.0, 0.0, target.1);
        } else {
            tx.scroll_to(target.0, 0.0, target.1);
        }
        tx.live_only();
    }

    pub(crate) fn handle_plugin_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.subview != Some(SubView::Plugin) {
            return false;
        }
        let Some(view) = self.plugin_view.as_ref() else {
            return false;
        };
        if view.pending_confirm.is_some() {
            match ev.key {
                Key::Escape => self.cancel_plugin_confirm(tx),
                Key::Tab | Key::Left | Key::Right => {
                    let focus_cancel = {
                        let Some(pending) = self
                            .plugin_view
                            .as_mut()
                            .and_then(|view| view.pending_confirm.as_mut())
                        else {
                            return true;
                        };
                        pending.focus_cancel = !pending.focus_cancel;
                        pending.focus_cancel
                    };
                    tx.focus(
                        if focus_cancel {
                            "plugin-confirm-cancel"
                        } else {
                            "plugin-confirm-ok"
                        },
                        false,
                    );
                    self.animate_if_enabled(tx);
                }
                Key::Enter if !ev.mods.shift => {
                    let focus_cancel = self
                        .plugin_view
                        .as_ref()
                        .and_then(|view| view.pending_confirm.as_ref())
                        .is_some_and(|pending| pending.focus_cancel);
                    if focus_cancel {
                        self.cancel_plugin_confirm(tx);
                    } else {
                        self.confirm_plugin_confirm(tx);
                    }
                }
                _ => {}
            }
            return true;
        }
        let ctrl = ev.mods.ctrl || ev.mods.cmd;
        if ctrl && !ev.mods.shift && ctrl_char(ev) == Some('k') {
            self.toggle_plugin_action_panel(tx);
            return true;
        }
        if view.action_panel_open {
            if ev.key == Key::Escape {
                self.close_plugin_action_panel(tx);
                return true;
            }
            if !ev.mods.alt {
                match ev.key {
                    Key::Up => self.move_plugin_action_panel(-1, tx),
                    Key::Down => self.move_plugin_action_panel(1, tx),
                    Key::PageUp => self.move_plugin_action_panel(-4, tx),
                    Key::PageDown => self.move_plugin_action_panel(4, tx),
                    Key::Enter if !ev.mods.shift => self.activate_plugin_drawer(tx),
                    _ if ctrl && !ev.mods.shift => match ctrl_char(ev) {
                        Some('n') => self.move_plugin_action_panel(1, tx),
                        Some('p') => self.move_plugin_action_panel(-1, tx),
                        _ => {}
                    },
                    _ => {}
                }
            }
            return true;
        }
        if ev.key == Key::Escape {
            self.handle_escape(tx);
            return true;
        }
        if ctrl && !ev.mods.shift && ev.key == Key::Enter {
            self.activate_plugin_secondary(tx);
            return true;
        }
        if ctrl && ev.key == Key::Enter {
            return true;
        }
        let text_input_active = (self.query.focused && !self.query.text.is_empty())
            || self.plugin_form_edits.values().any(|edit| edit.focused);
        if !(is_text_edit_shortcut(ev) && text_input_active) {
            let status_action = view
                .status_bar
                .as_ref()
                .and_then(|bar| {
                    bar.actions.iter().find(|action| {
                        action
                            .shortcut
                            .as_deref()
                            .is_some_and(|shortcut| plugin_shortcut_matches(shortcut, ev))
                    })
                })
                .map(|action| (action.clone(), view.selected_item_id()));
            if let Some((action, item_id)) = status_action {
                self.execute_plugin_status_action(action, &item_id, tx);
                return true;
            }
            let matched_action = view
                .flattened_actions()
                .into_iter()
                .find(|row| {
                    row.action
                        .shortcut
                        .as_deref()
                        .is_some_and(|shortcut| plugin_shortcut_matches(shortcut, ev))
                })
                .map(|row| (row.action, view.selected_item_id()));
            if let Some((action, item_id)) = matched_action {
                self.execute_plugin_action(action, &item_id, tx);
                return true;
            }
        }
        if self.plugin_view_is_form() {
            return false;
        }
        if ev.key == Key::Backspace
            && !ctrl
            && !ev.mods.alt
            && self.query.text.is_empty()
            && view.stack.len() <= 1
        {
            self.exit_plugin_view(tx);
            return true;
        }
        let query_can_move_caret = self.query.focused && !self.query.text.is_empty();
        let detail_info = view.top().and_then(|entry| match &entry.view {
            runecall_plugin_proto::ui::View::Detail(detail) => Some((
                !detail.content.metadata.is_empty(),
                entry.detail_meta_focused,
            )),
            _ => None,
        });
        if ev.key == Key::Tab && !ctrl && !ev.mods.alt {
            if let Some((has_meta, meta_focused)) = detail_info {
                if has_meta {
                    self.set_plugin_detail_pane(!meta_focused, tx);
                }
                return true;
            }
            let delta = if ev.mods.shift { -1 } else { 1 };
            let _ = self.cycle_plugin_filter(delta, tx);
            return true;
        }
        if let Some((has_meta, _meta_focused)) = detail_info {
            if ctrl && !ev.mods.shift && !ev.mods.alt {
                match ctrl_char(ev) {
                    Some('n') => {
                        self.scroll_plugin_detail(64.0, tx);
                        return true;
                    }
                    Some('p') => {
                        self.scroll_plugin_detail(-64.0, tx);
                        return true;
                    }
                    _ => {}
                }
            }
            if !ctrl && !ev.mods.alt {
                match ev.key {
                    Key::Up => {
                        self.scroll_plugin_detail(-64.0, tx);
                        return true;
                    }
                    Key::Down => {
                        self.scroll_plugin_detail(64.0, tx);
                        return true;
                    }
                    Key::PageUp => {
                        self.scroll_plugin_detail(-220.0, tx);
                        return true;
                    }
                    Key::PageDown => {
                        self.scroll_plugin_detail(220.0, tx);
                        return true;
                    }
                    Key::Home if !ev.mods.shift && !query_can_move_caret => {
                        self.scroll_plugin_detail_edge(false, tx);
                        return true;
                    }
                    Key::End if !ev.mods.shift && !query_can_move_caret => {
                        self.scroll_plugin_detail_edge(true, tx);
                        return true;
                    }
                    Key::Right if !ev.mods.shift && has_meta && !query_can_move_caret => {
                        self.set_plugin_detail_pane(true, tx);
                        return true;
                    }
                    Key::Left if !ev.mods.shift && has_meta && !query_can_move_caret => {
                        self.set_plugin_detail_pane(false, tx);
                        return true;
                    }
                    Key::Enter if !ev.mods.shift => {
                        self.activate_plugin_primary(tx);
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }
        if ev.mods.alt
            && !ctrl
            && !ev.mods.shift
            && view.top().is_some_and(|entry| entry.showing_detail)
        {
            match ev.key {
                Key::Up => {
                    self.scroll_plugin_split_detail(-64.0, tx);
                    return true;
                }
                Key::Down => {
                    self.scroll_plugin_split_detail(64.0, tx);
                    return true;
                }
                Key::PageUp => {
                    self.scroll_plugin_split_detail(-200.0, tx);
                    return true;
                }
                Key::PageDown => {
                    self.scroll_plugin_split_detail(200.0, tx);
                    return true;
                }
                _ => {}
            }
        }
        if ctrl
            && !ev.mods.shift
            && !ev.mods.alt
            && view.top().is_some_and(|entry| {
                matches!(
                    entry.view,
                    runecall_plugin_proto::ui::View::List(_)
                        | runecall_plugin_proto::ui::View::Grid(_)
                )
            })
        {
            match ev.key {
                Key::Down => {
                    self.jump_plugin_section(1, tx);
                    return true;
                }
                Key::Up => {
                    self.jump_plugin_section(-1, tx);
                    return true;
                }
                _ => {}
            }
            match ctrl_char(ev) {
                Some('n') => {
                    self.move_plugin_selection(1, 0, tx);
                    return true;
                }
                Some('p') => {
                    self.move_plugin_selection(-1, 0, tx);
                    return true;
                }
                _ => {}
            }
        }
        if !(ev.mods.ctrl || ev.mods.cmd) && !ev.mods.alt {
            // While the split detail pane holds keyboard focus, the arrows
            // scroll it and Left returns to the list, so every plugin can
            // navigate list -> pane -> list with the same keys.
            if view.top().is_some_and(|entry| entry.split_detail_focused) {
                match ev.key {
                    Key::Up => {
                        self.scroll_plugin_split_detail(-64.0, tx);
                        return true;
                    }
                    Key::Down => {
                        self.scroll_plugin_split_detail(64.0, tx);
                        return true;
                    }
                    Key::PageUp => {
                        self.scroll_plugin_split_detail(-200.0, tx);
                        return true;
                    }
                    Key::PageDown => {
                        self.scroll_plugin_split_detail(200.0, tx);
                        return true;
                    }
                    Key::Home if !ev.mods.shift => {
                        self.scroll_plugin_split_detail_edge(false, tx);
                        return true;
                    }
                    Key::End if !ev.mods.shift => {
                        self.scroll_plugin_split_detail_edge(true, tx);
                        return true;
                    }
                    Key::Left if !ev.mods.shift => {
                        self.set_plugin_split_detail_focus(false, tx);
                        return true;
                    }
                    // Right keeps moving rightward: plugins without the
                    // `grid` capability open the action drawer from the pane
                    // (list -> pane -> drawer); grid plugins use Ctrl+K.
                    Key::Right
                        if !ev.mods.shift
                            && !view.top().is_some_and(|entry| entry.is_grid())
                            && !self.plugin_declares_grid(&view.plugin_id) =>
                    {
                        self.toggle_plugin_action_panel(tx);
                        return true;
                    }
                    Key::Enter if !ev.mods.shift => {
                        self.activate_plugin_primary(tx);
                        return true;
                    }
                    _ => return false,
                }
            }
            match ev.key {
                Key::Up => {
                    self.move_plugin_selection(-1, 0, tx);
                    return true;
                }
                Key::Down => {
                    self.move_plugin_selection(1, 0, tx);
                    return true;
                }
                Key::PageUp => {
                    self.move_plugin_selection(-4, 0, tx);
                    return true;
                }
                Key::PageDown => {
                    self.move_plugin_selection(4, 0, tx);
                    return true;
                }
                Key::Left if !ev.mods.shift && view.top().is_some_and(|entry| entry.is_grid()) => {
                    self.move_plugin_selection(0, -1, tx);
                    return true;
                }
                Key::Right if !ev.mods.shift && view.top().is_some_and(|entry| entry.is_grid()) => {
                    self.move_plugin_selection(0, 1, tx);
                    return true;
                }
                // Right arrow moves keyboard focus into the split detail pane
                // when one is showing, so the pane is reachable with the same
                // key in every plugin. Grid views keep Right for column
                // navigation.
                Key::Right
                    if !ev.mods.shift
                        && view
                            .top()
                            .is_some_and(|entry| !entry.is_grid() && entry.showing_detail)
                        && self.query.anchor == self.query.focus
                        && (self.query.text.is_empty()
                            || self.query.focus == self.query.text.len()) =>
                {
                    self.set_plugin_split_detail_focus(true, tx);
                    return true;
                }
                // Right arrow opens the action drawer on list views, mirroring
                // built-in rows - but only for plugins that did not declare the
                // `grid` capability and only when no split detail pane is
                // showing (the pane takes Right first): grid plugins keep
                // Right for navigation plugin-wide and use Ctrl+K for the
                // drawer instead, so one plugin never splits the key between
                // screens.
                Key::Right
                    if !ev.mods.shift
                        && view.top().is_some_and(|entry| !entry.is_grid())
                        && !self.plugin_declares_grid(&view.plugin_id)
                        && self.query.anchor == self.query.focus
                        && (self.query.text.is_empty()
                            || self.query.focus == self.query.text.len()) =>
                {
                    self.toggle_plugin_action_panel(tx);
                    return true;
                }
                Key::Enter if !ev.mods.shift => {
                    self.activate_plugin_primary(tx);
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    // ---- Escape unwind chain -----------------------------------------------------------------

    /// One layer of the Escape unwind chain, in priority order.
    pub fn esc_layer(&self) -> EscLayer {
        if self.modal.is_open() {
            EscLayer::Modal
        } else if self.panel_open {
            EscLayer::ActionPanel
        } else if self.subview == Some(SubView::Plugin)
            && let Some(view) = &self.plugin_view
        {
            if view.pending_confirm.is_some() {
                EscLayer::PluginConfirm
            } else if view.action_panel_open {
                EscLayer::PluginActionPanel
            } else if view.top().is_some_and(|entry| entry.split_detail_focused) {
                EscLayer::PluginSplitDetail
            } else if view
                .top()
                .is_some_and(|entry| !entry.query.trim().is_empty())
                || !self.query.text.trim().is_empty()
            {
                EscLayer::PluginQuery
            } else if view.stack.len() > 1 {
                EscLayer::PluginPop
            } else {
                EscLayer::PluginExit
            }
        } else if self.emoji_menu.is_some() {
            EscLayer::EmojiMenu
        } else if self.subview.is_some() {
            EscLayer::SubView
        } else if self.scope == Scope::Clipboard && self.clip_filter != ClipFilter::All {
            EscLayer::ClipFilter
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
            EscLayer::PluginConfirm => self.cancel_plugin_confirm(tx),
            EscLayer::PluginActionPanel => self.close_plugin_action_panel(tx),
            EscLayer::PluginSplitDetail => self.set_plugin_split_detail_focus(false, tx),
            EscLayer::PluginQuery => self.clear_plugin_query(tx),
            EscLayer::PluginPop => self.pop_plugin_level(tx),
            EscLayer::PluginExit => self.exit_plugin_view(tx),
            EscLayer::EmojiMenu => self.close_emoji_dropdown(tx),
            EscLayer::SubView => self.close_subview(tx),
            EscLayer::ClipFilter => self.set_clip_filter(ClipFilter::All, tx),
            EscLayer::Scope => self.back_to_all(tx),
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
        self.panel_selected = 0;
        self.panel_filter = TextEdit::new("");
        self.reset_panel_scroll();
        self.cancel_inflight_live_eval();
        self.multi_selected.clear();
        self.path_back.clear();
        self.path_forward.clear();
        self.reset_list_scroll();
        self.reset_preview_scroll();
        self.recompute(true);
        tx.scroll_to_instant("results-scroll", 0.0, 0.0);
        tx.focus("query", false);
    }

    // ---- Action Panel ------------------------------------------------------------------------

    pub fn open_panel(&mut self, tx: &mut Tx) -> bool {
        if self.scope == Scope::Emoji
            || self.modal.is_open()
            || self.subview.is_some()
            || self.selected_row().is_none()
        {
            return false;
        }
        self.emoji_menu = None;
        self.emoji_menu_index = 0;
        self.panel_filter = TextEdit::new("");
        self.panel_filter.focused = true;
        self.reset_panel_scroll();
        self.refresh_panel_actions();
        if self.panel_actions.is_empty() {
            return false;
        }
        self.panel_open = true;
        self.panel_selected = 0;
        self.notice = None;
        self.query.focused = false;
        tx.focus("panel-filter", false);
        true
    }

    fn reset_panel_state(&mut self) {
        self.panel_open = false;
        self.panel_selected = 0;
        self.panel_filter = TextEdit::new("");
        self.emoji_menu = None;
        self.reset_panel_scroll();
        self.refresh_panel_actions();
    }

    fn auto_close_panel_if_empty(&mut self) -> bool {
        if self.panel_open && self.selected_row().is_none() {
            self.reset_panel_state();
            self.query.focused = true;
            true
        } else {
            false
        }
    }

    fn reset_panel_for_action(&mut self, tx: &mut Tx) {
        self.reset_panel_state();
        self.query.focused = true;
        tx.focus("query", false);
    }

    pub fn close_panel(&mut self, tx: &mut Tx) {
        self.reset_panel_for_action(tx);
        self.recompute(false);
    }

    pub fn on_panel_filter_changed(&mut self, tx: &mut Tx) {
        if !self.panel_open {
            return;
        }
        self.animate_if_enabled(tx);
        self.refresh_panel_actions();
        self.reset_panel_scroll();
        tx.scroll_to_instant("panel-scroll", 0.0, 0.0);
    }

    fn panel_action_matches(&self, action: PanelAction, filter: &str) -> bool {
        let haystack = format!(
            "{} {}",
            self.panel_label(action).to_lowercase(),
            action.keywords()
        );
        filter
            .split_whitespace()
            .all(|token| haystack.contains(token))
    }

    fn build_panel_actions(&self) -> Vec<PanelAction> {
        let actions = self
            .selected_row()
            .map(|row| self.panel_actions_for(row))
            .unwrap_or_default();
        if !self.panel_open {
            return actions;
        }
        let filter = self.panel_filter.text.trim().to_lowercase();
        if filter.is_empty() {
            return actions;
        }
        actions
            .into_iter()
            .filter(|action| self.panel_action_matches(*action, &filter))
            .collect()
    }

    pub(crate) fn refresh_panel_actions(&mut self) {
        let previous = if self.panel_open {
            self.panel_actions.get(self.panel_selected).copied()
        } else {
            None
        };
        self.panel_actions = self.build_panel_actions();
        if self.panel_open {
            self.panel_selected = previous
                .and_then(|action| self.panel_actions.iter().position(|a| *a == action))
                .unwrap_or(0);
        } else {
            self.panel_selected = 0;
        }
        self.sync_file_preview();
        self.sync_visible_icons();
        self.sync_clip_assets();
    }

    fn sync_file_preview(&mut self) {
        let path = if self.subview.is_some() {
            None
        } else {
            self.selected_row().and_then(|row| match &row.action {
                Action::OpenFile { path } | Action::BrowseFolder { path } => Some(path.clone()),
                _ => None,
            })
        };
        if path == self.file_preview_path {
            return;
        }
        self.file_preview_path = path.clone();
        self.file_preview_generation = self.file_preview_generation.wrapping_add(1);
        self.file_preview = None;
        if let Some(path) = path {
            let generation = self.file_preview_generation;
            self.host
                .load_file_preview(FilePreviewRequest { generation, path });
        }
    }

    pub fn reset_file_preview(&mut self) {
        self.file_preview_generation = self.file_preview_generation.wrapping_add(1);
        self.file_preview_path = None;
        self.file_preview = None;
    }

    /// Completion hook from the preview worker; stale generations are discarded.
    pub fn finish_file_preview(
        &mut self,
        generation: u64,
        preview: crate::file_preview::FilePreview,
    ) {
        if generation != self.file_preview_generation {
            return;
        }
        if self
            .file_preview_path
            .as_deref()
            .is_some_and(|path| crate::path_browse::same_path(path, &preview.path))
        {
            self.file_preview = Some(preview);
        }
    }

    pub(crate) fn selected_preview_path(&self) -> Option<PathBuf> {
        self.selected_row().and_then(|row| match &row.action {
            Action::OpenFile { path } | Action::BrowseFolder { path } => Some(path.clone()),
            _ => None,
        })
    }

    pub fn can_open_preview_window(&self) -> bool {
        self.modal == Modal::None
            && self.subview.is_none()
            && !self.preview_window_open
            && self.selected_preview_path().is_some()
    }

    /// Open the detached preview window for the selected file or folder.
    pub fn open_preview_window(&mut self) {
        if self.preview_window_open {
            if let Some(handle) = &self.preview_window {
                handle.focus();
            }
            return;
        }
        if !self.can_open_preview_window() {
            return;
        }
        let Some(handle) = self.preview_window.clone() else {
            return;
        };
        self.sync_file_preview();
        self.preview_window_open = true;
        self.preview_window_wrap = true;
        self.preview_window_scroll_offset = 0.0;
        self.preview_window_scroll_max = 0.0;
        self.preview_window_scroll_pending_reset = true;
        self.place_preview_on_launcher_monitor(&handle);
        handle.open();
        handle.focus();
    }

    /// Reset the preview scroll from the preview window's own transaction once it becomes visible.
    pub fn poll_preview_window(&mut self, tx: &mut Tx) {
        if self.preview_window_open && self.preview_window_scroll_pending_reset {
            self.preview_window_scroll_pending_reset = false;
            tx.scroll_to_instant("preview-window-scroll", 0.0, 0.0);
        }
    }

    pub fn close_preview_window(&mut self, tx: &mut Tx) {
        let was_open = self.preview_window_open;
        self.preview_window_open = false;
        if was_open {
            self.focused_once = true;
            tx.focus_window(crate::file_preview_window::MAIN_WINDOW_KEY);
        }
        if tx.window_key() == Some(crate::file_preview_window::KEY) {
            tx.close_window();
        } else if let Some(handle) = &self.preview_window {
            handle.close();
        }
    }

    pub fn preview_window_closed(&mut self, tx: &mut Tx) {
        let was_open = self.preview_window_open;
        self.preview_window_open = false;
        if was_open {
            self.focused_once = true;
            tx.focus_window(crate::file_preview_window::MAIN_WINDOW_KEY);
        }
    }

    fn dismiss_preview_window(&mut self) {
        if self.preview_window_open {
            self.preview_window_open = false;
            if let Some(handle) = &self.preview_window {
                handle.close();
            }
        }
        self.preview_window_scroll_offset = 0.0;
        self.preview_window_scroll_max = 0.0;
        self.preview_window_scroll_viewport = 0.0;
        self.preview_window_scroll_pending_reset = false;
    }

    fn place_preview_on_launcher_monitor(&mut self, handle: &rune::WindowHandle) {
        let Some(monitor) = self.host.launcher_monitor() else {
            return;
        };
        let monitor_scale = if monitor.scale.is_finite() && monitor.scale > 0.0 {
            monitor.scale
        } else {
            1.0
        };
        let frame = crate::file_preview_window::frame_on_monitor(monitor);
        let has_native_window = handle.outer_size().is_some();
        let logical_scale = if monitor.logical_coordinates {
            monitor_scale
        } else if has_native_window {
            handle
                .placement()
                .map(|placement| placement.scale)
                .filter(|scale| scale.is_finite() && *scale > 0.0)
                .unwrap_or(monitor_scale)
        } else {
            monitor_scale
        };
        let target_size = if has_native_window {
            frame.size
        } else {
            frame.content_size
        };
        handle.set_outer_frame(
            (
                frame.position.0 as f64 / logical_scale,
                frame.position.1 as f64 / logical_scale,
            ),
            (
                target_size.0 as f32 / logical_scale as f32,
                target_size.1 as f32 / logical_scale as f32,
            ),
        );
    }

    pub fn handle_preview_window_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !self.preview_window_open {
            return false;
        }
        if ev.key == Key::Escape
            || (!(ev.mods.ctrl || ev.mods.cmd || ev.mods.alt || ev.mods.shift)
                && matches!(&ev.key, Key::Text(text) if text == " "))
        {
            self.close_preview_window(tx);
            return true;
        }
        if (ev.mods.ctrl || ev.mods.cmd)
            && !ev.mods.shift
            && !ev.mods.alt
            && ctrl_char(ev).is_some_and(|ch| ch.eq_ignore_ascii_case(&'y'))
        {
            self.preview_window_wrap = !self.preview_window_wrap;
            self.preview_window_scroll_offset = 0.0;
            tx.scroll_to_instant("preview-window-scroll", 0.0, 0.0);
            return true;
        }
        if ev.mods.ctrl || ev.mods.cmd || ev.mods.alt || ev.mods.shift {
            return false;
        }
        let page = (self.preview_window_scroll_viewport * 0.8).max(120.0);
        let delta = match ev.key {
            Key::Down => Some(56.0),
            Key::Up => Some(-56.0),
            Key::PageDown => Some(page),
            Key::PageUp => Some(-page),
            Key::Home => Some(-self.preview_window_scroll_max),
            Key::End => Some(self.preview_window_scroll_max),
            _ => None,
        };
        let Some(delta) = delta else {
            return false;
        };
        let target = (self.preview_window_scroll_offset + delta)
            .clamp(0.0, self.preview_window_scroll_max.max(0.0));
        self.preview_window_scroll_offset = target;
        tx.scroll_to("preview-window-scroll", 0.0, target);
        true
    }

    pub fn update_preview_window_scroll(&mut self, offset: f32, max: f32, viewport: f32) {
        self.preview_window_scroll_offset = offset.max(0.0);
        self.preview_window_scroll_max = max.max(0.0);
        self.preview_window_scroll_viewport = viewport.max(0.0);
    }

    fn app_row_is_uninstallable(&self, id: &str) -> bool {
        self.catalog
            .apps
            .iter()
            .find(|app| app.id == id)
            .is_some_and(|app| app.tier != crate::model::AppTier::Noise)
    }

    fn panel_actions_for(&self, row: &ResultRow) -> Vec<PanelAction> {
        let mut out = vec![PanelAction::Primary];
        match &row.action {
            Action::Launch { target, .. } => {
                let uninstallable = matches!(
                    target,
                    LaunchTarget::Shortcut(_)
                        | LaunchTarget::App { .. }
                        | LaunchTarget::PackagedApp { .. }
                );
                if uninstallable {
                    out.push(PanelAction::RunAsAdmin);
                }
                if target.physical_path().is_some() {
                    out.push(PanelAction::OpenFileLocation);
                    out.push(PanelAction::CopyPath);
                } else if matches!(target, LaunchTarget::Url(_)) {
                    out.push(PanelAction::CopyPath);
                    out.push(PanelAction::InspectUrl);
                }
                out.push(PanelAction::TogglePin);
                out.push(PanelAction::SetAlias);
                out.push(PanelAction::ToggleHidden);
                if row.kind == RowKind::App
                    && is_uninstallable_app_target(target)
                    && self.app_row_is_uninstallable(&row.id)
                {
                    out.push(PanelAction::Uninstall);
                }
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
                let clip = self.find_clip_by_text_or_id(&row.id);
                match clip.as_ref().map(|clip| clip.kind) {
                    Some(crate::model::ClipKind::Image) => {
                        out.push(PanelAction::CopyImage);
                        out.push(PanelAction::SaveImage);
                        if clip
                            .as_ref()
                            .and_then(|clip| clip.ocr_text.as_deref())
                            .is_some_and(|text| !text.trim().is_empty())
                        {
                            out.push(PanelAction::CopyOcrText);
                        }
                    }
                    Some(crate::model::ClipKind::Files) => out.push(PanelAction::CopyOnly),
                    _ => {
                        out.push(PanelAction::CopyOnly);
                        out.push(PanelAction::PastePlainText);
                        out.push(PanelAction::SaveAsSnippet);
                        out.push(PanelAction::PasteStackToggle);
                        if let Some(clip) = clip {
                            for tr in crate::transforms::TextTransform::available_for(&clip.text) {
                                out.push(PanelAction::Transform(tr));
                            }
                        }
                    }
                }
                out.push(PanelAction::TogglePin);
                out.push(PanelAction::ToggleHidden);
                out.push(PanelAction::DeleteClipboard);
            }
            Action::PasteSnippet { .. } => {
                out.push(PanelAction::CopyOnly);
                out.push(PanelAction::TogglePin);
                out.push(PanelAction::SetAlias);
                out.push(PanelAction::ToggleHidden);
            }
            Action::PasteEmoji { .. } => {
                out.push(PanelAction::PasteEmoji);
                out.push(PanelAction::TogglePin);
            }
            Action::PasteStackNext => {}
            Action::Timer(timer_action) => {
                if timer_action.timer_id().is_some() {
                    out.push(PanelAction::TimerReset);
                    if timer_action.timer_id() != Some("stopwatch") {
                        out.push(PanelAction::TimerCancel);
                    }
                    out.push(PanelAction::TimerCopyLabel);
                }
            }
            Action::Brightness(_) => {
                if !matches!(
                    self.brightness,
                    crate::brightness::BrightnessState::Unsupported(_)
                ) {
                    out.push(PanelAction::BrightnessUp);
                    out.push(PanelAction::BrightnessDown);
                    out.push(PanelAction::BrightnessMax);
                    out.push(PanelAction::BrightnessHalf);
                }
            }
            Action::Audio(audio_action) => {
                if !matches!(
                    audio_action,
                    crate::audio::AudioAction::SwitchDevice { .. }
                        | crate::audio::AudioAction::OpenSoundSettings
                ) && !matches!(self.audio, crate::audio::AudioState::Unavailable(_))
                {
                    out.push(PanelAction::VolumeUp);
                    out.push(PanelAction::VolumeDown);
                    out.push(PanelAction::VolumeMute);
                    out.push(PanelAction::VolumeMax);
                    out.push(PanelAction::VolumeHalf);
                    out.push(PanelAction::AudioOutputs);
                    out.push(PanelAction::AudioInputs);
                }
            }
            Action::Media(action) => {
                if self.media.ready().is_some() {
                    if !matches!(action, crate::media::MediaAction::TogglePlayPause) {
                        out.push(PanelAction::MediaToggle);
                    }
                    if !matches!(action, crate::media::MediaAction::Next) {
                        out.push(PanelAction::MediaNext);
                    }
                    if !matches!(action, crate::media::MediaAction::Previous) {
                        out.push(PanelAction::MediaPrevious);
                    }
                    out.push(PanelAction::MediaCopyInfo);
                }
            }
            Action::CopyCalculator { .. } => {
                out.push(PanelAction::PasteResult);
                out.push(PanelAction::PutInSearchBar);
                if let Some(eval) = &row.eval {
                    if eval.can_regenerate() {
                        out.push(PanelAction::Regenerate);
                    }
                    if eval.swapped_query().is_some() {
                        out.push(PanelAction::SwapUnits);
                    }
                    if eval.can_refresh_currencies() {
                        out.push(PanelAction::RefreshCurrencies);
                    }
                    if eval.can_refresh_public_ip() {
                        out.push(PanelAction::RefreshPublicIp);
                    }
                    if eval.external_url().is_some() {
                        out.push(PanelAction::OpenExternal);
                    }
                }
                out.push(PanelAction::ShowEvalHistory);
            }
            Action::OpenFile { .. } => {
                let path_browsing = self.is_path_browsing();
                out.push(PanelAction::PreviewFile);
                out.push(PanelAction::OpenFileLocation);
                out.push(PanelAction::OpenFolder);
                out.push(PanelAction::OpenInTerminal);
                if !path_browsing && self.settings.file_search {
                    out.push(PanelAction::ExcludeFolderFromSearch);
                }
                out.push(PanelAction::CopyPath);
                out.push(PanelAction::CopyFile);
                if !self.file_context_is_batch(row) {
                    out.push(PanelAction::CopyFileContents);
                }
                if path_browsing {
                    out.push(PanelAction::CutFile);
                }
                if !self.file_context_is_batch(row) {
                    out.push(PanelAction::RenameFile);
                }
                out.push(PanelAction::DuplicateFile);
                out.push(PanelAction::CompressZip);
                out.push(PanelAction::MoveFile);
                out.push(PanelAction::RecycleFile);
                if path_browsing {
                    if self.file_clipboard.is_some() {
                        out.push(PanelAction::PasteFiles);
                    }
                    out.push(PanelAction::NewFolder);
                    out.push(PanelAction::NewFile);
                    if self.browse_parent_target().is_some() {
                        out.push(PanelAction::ParentFolder);
                    }
                    if !self.path_back.is_empty() {
                        out.push(PanelAction::PathBack);
                    }
                    if !self.path_forward.is_empty() {
                        out.push(PanelAction::PathForward);
                    }
                } else if self.browse_parent_target().is_some() {
                    out.push(PanelAction::ParentFolder);
                }
                out.push(PanelAction::TogglePin);
                out.push(PanelAction::ToggleHidden);
            }
            Action::BrowseFolder { path } => {
                let path_browsing = self.is_path_browsing();
                let indexed_root = !path_browsing
                    && self
                        .effective_file_roots()
                        .iter()
                        .any(|root| crate::path_browse::same_path(root, path));
                out.push(PanelAction::PreviewFile);
                if indexed_root {
                    // Indexed root rows are navigation shortcuts; never expose rename, move,
                    // duplicate, compress, or recycle actions for the whole indexed folder.
                    out.push(PanelAction::OpenFolder);
                    out.push(PanelAction::OpenInTerminal);
                    out.push(PanelAction::CopyPath);
                    out.push(PanelAction::TogglePin);
                    out.push(PanelAction::ToggleHidden);
                } else {
                    if self.browse_parent_target().is_some() {
                        out.push(PanelAction::ParentFolder);
                    }
                    if path_browsing {
                        if self.file_clipboard.is_some() {
                            out.push(PanelAction::PasteFiles);
                        }
                        out.push(PanelAction::NewFolder);
                        out.push(PanelAction::NewFile);
                        if !self.path_back.is_empty() {
                            out.push(PanelAction::PathBack);
                        }
                        if !self.path_forward.is_empty() {
                            out.push(PanelAction::PathForward);
                        }
                    }
                    out.push(PanelAction::OpenFolder);
                    out.push(PanelAction::OpenInTerminal);
                    out.push(PanelAction::CopyPath);
                    out.push(PanelAction::CopyFile);
                    if path_browsing {
                        out.push(PanelAction::CutFile);
                    }
                    if !self.file_context_is_batch(row) {
                        out.push(PanelAction::RenameFile);
                    }
                    out.push(PanelAction::DuplicateFile);
                    out.push(PanelAction::CompressZip);
                    out.push(PanelAction::MoveFile);
                    out.push(PanelAction::RecycleFile);
                    out.push(PanelAction::TogglePin);
                    out.push(PanelAction::ToggleHidden);
                }
            }
            Action::Builtin(_) => {
                // Dashboard and keyword-prompt view rows are fixed navigation, not aliasable
                // managed items.
                if !row.id.starts_with("view:") && !row.id.starts_with("view-prompt:") {
                    out.push(PanelAction::SetAlias);
                }
            }
            Action::PluginCommand { .. } | Action::PluginIndexEntry { .. } => {
                out.push(PanelAction::TogglePin);
                out.push(PanelAction::ToggleHidden);
            }
            Action::SearchWeb { .. } | Action::RunCommand { .. } | Action::CompleteQuery { .. } => {
            }
        }
        out
    }

    fn browse_parent_target(&self) -> Option<PathBuf> {
        let parsed = crate::path_browse::parse_path_query(&self.query.text)?;
        crate::path_browse::parent_dir(&parsed.path)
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
            PanelAction::SetAlias => {
                if let Some(existing) = self.local.alias_for(&row.id) {
                    format!("Edit Alias ({existing})…")
                } else {
                    "Set Alias…".to_owned()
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
            PanelAction::CopyFile => {
                let count = self.context_paths(row).len();
                if count > 1 {
                    format!("Copy {count} Items")
                } else if matches!(row.action, Action::BrowseFolder { .. }) {
                    "Copy Folder".to_owned()
                } else {
                    "Copy File".to_owned()
                }
            }
            PanelAction::CutFile => {
                let count = self.context_paths(row).len();
                if count > 1 {
                    format!("Cut {count} Items")
                } else if matches!(row.action, Action::BrowseFolder { .. }) {
                    "Cut Folder".to_owned()
                } else {
                    "Cut File".to_owned()
                }
            }
            PanelAction::RenameFile => {
                if matches!(row.action, Action::BrowseFolder { .. }) {
                    "Rename Folder…".to_owned()
                } else {
                    "Rename File…".to_owned()
                }
            }
            PanelAction::MoveFile => {
                let count = self.context_paths(row).len();
                if count > 1 {
                    format!("Move {count} Items…")
                } else if matches!(row.action, Action::BrowseFolder { .. }) {
                    "Move Folder…".to_owned()
                } else {
                    "Move File…".to_owned()
                }
            }
            PanelAction::PasteStackToggle => {
                let in_stack = matches!(
                    &row.action,
                    Action::PasteClipboard { text, .. }
                        if crate::paste_stack::contains(&self.local.paste_stack, text)
                );
                if in_stack {
                    "Remove from Paste Stack".to_owned()
                } else {
                    "Add to Paste Stack".to_owned()
                }
            }
            PanelAction::DuplicateFile => {
                let count = self.context_paths(row).len();
                if count > 1 {
                    format!("Duplicate {count} Items")
                } else if matches!(row.action, Action::BrowseFolder { .. }) {
                    "Duplicate Folder".to_owned()
                } else {
                    "Duplicate File".to_owned()
                }
            }
            PanelAction::CompressZip => {
                let count = self.context_paths(row).len();
                if count > 1 {
                    format!("Compress {count} Items to ZIP")
                } else if matches!(row.action, Action::BrowseFolder { .. }) {
                    "Compress Folder to ZIP".to_owned()
                } else {
                    "Compress File to ZIP".to_owned()
                }
            }
            PanelAction::RecycleFile => {
                let count = self.context_paths(row).len();
                let bin = if cfg!(target_os = "linux") {
                    "Bin"
                } else {
                    "Recycle Bin"
                };
                if count > 1 {
                    format!("Move {count} Items to {bin}")
                } else {
                    format!("Move to {bin}")
                }
            }
            PanelAction::OpenFolder => {
                if matches!(row.action, Action::BrowseFolder { .. }) {
                    if cfg!(target_os = "linux") {
                        "Open in File Manager".to_owned()
                    } else {
                        "Open in Explorer".to_owned()
                    }
                } else {
                    "Open Folder".to_owned()
                }
            }
            PanelAction::CopyOnly => match row.kind {
                RowKind::Clipboard => {
                    if self
                        .find_clip_by_text_or_id(&row.id)
                        .is_some_and(|clip| clip.is_files())
                    {
                        "Copy Files".to_owned()
                    } else {
                        "Copy".to_owned()
                    }
                }
                RowKind::Snippet => "Copy Snippet".to_owned(),
                RowKind::Emoji => "Copy Emoji".to_owned(),
                RowKind::Calculator => "Copy Result".to_owned(),
                _ => "Copy".to_owned(),
            },
            PanelAction::PastePlainText => "Paste as Plain Text".to_owned(),
            PanelAction::KillProcess => "Kill Process…".to_owned(),
            PanelAction::OpenFileLocation => "Open File Location".to_owned(),
            PanelAction::OpenInTerminal => "Open in Terminal".to_owned(),
            PanelAction::ExcludeFolderFromSearch => {
                if let Some(parent) = self
                    .context_path(row)
                    .and_then(|path| path.parent().map(Path::to_path_buf))
                {
                    let name = parent
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| parent.display().to_string());
                    format!("Exclude Folder \"{name}\" from File Search")
                } else {
                    "Exclude Folder from File Search".to_owned()
                }
            }
            PanelAction::OpenExternal => row
                .eval
                .as_ref()
                .and_then(|e| e.external_url())
                .map(|(_, label)| label.to_owned())
                .unwrap_or_else(|| "Open in Browser".to_owned()),
            PanelAction::VolumeMute => match &self.audio {
                crate::audio::AudioState::Ready(info) if info.muted => "Unmute".to_owned(),
                _ => "Mute".to_owned(),
            },
            PanelAction::MediaToggle => match &self.media {
                state if state.is_playing() => "Pause".to_owned(),
                crate::media::MediaState::Ready(_) => "Play".to_owned(),
                _ => "Play/Pause".to_owned(),
            },
            PanelAction::RunAsAdmin => "Run as Administrator".to_owned(),
            _ => action.label().to_owned(),
        }
    }

    pub fn move_panel(&mut self, delta: isize, tx: &mut Tx) {
        let len = self.panel_actions.len();
        if len == 0 {
            return;
        }
        self.panel_selected =
            (self.panel_selected as isize + delta).rem_euclid(len as isize) as usize;
        tx.scroll_into_view(format!("panel-{}", self.panel_selected));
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
        // Close/filter-reset/focus restoration happens once for every action path.
        self.reset_panel_for_action(tx);
        match action {
            PanelAction::Primary => {
                self.panel_open = false;
                if self.handle_incomplete_invocation_submit(tx) {
                    return;
                }
                self.run_action(row.id, row.action, tx);
            }
            PanelAction::PreviewFile => {
                self.open_preview_window();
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
            PanelAction::SetAlias => {
                self.open_alias_modal(id, row.title, tx);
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
                        "Hidden from results - manage in Settings & Diagnostics",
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
                tx.focus_when_shown("modal-kill", true);
            }
            PanelAction::Uninstall => {
                let Action::Launch { target, .. } = &row.action else {
                    return;
                };
                if row.kind != RowKind::App
                    || !is_uninstallable_app_target(target)
                    || !self.app_row_is_uninstallable(&id)
                {
                    return;
                }
                self.modal = Modal::ConfirmUninstall {
                    name: row.title.clone(),
                    target: target.clone(),
                };
                self.notice = None;
                tx.focus_when_shown("modal-uninstall", true);
            }
            PanelAction::CopyOnly => {
                self.panel_open = false;
                match &row.action {
                    Action::PasteClipboard { id, text } => {
                        let id = id.clone();
                        let text = text.clone();
                        self.copy_clipboard_item(&id, &text, "Copied", tx);
                    }
                    Action::PasteSnippet { id, text, .. } => {
                        if let Some(args) = self.snippet_args_complete(id) {
                            let (expanded, _) = self.expand_snippet(text, &args);
                            self.copy_with_hud(&expanded, "Copied snippet", tx);
                        } else {
                            self.handle_incomplete_invocation_submit(tx);
                        }
                    }
                    Action::PasteEmoji { ch, .. } => {
                        let ch = ch.clone();
                        self.copy_with_hud(&ch, "Copied emoji", tx);
                    }
                    Action::CopyCalculator {
                        expression, value, ..
                    } => {
                        let expression = expression.clone();
                        let value = value.clone();
                        self.record_eval_row(&row);
                        self.copy_with_hud(&value, "Copied result", tx);
                        let _ = expression;
                    }
                    _ => {}
                }
            }
            PanelAction::PasteResult => {
                self.panel_open = false;
                if let Action::CopyCalculator { value, .. } = &row.action {
                    let value = value.clone();
                    self.record_eval_row(&row);
                    let restore_previous = self.visible;
                    self.hide(tx);
                    match self.host.paste_text(&value, 0, restore_previous) {
                        Ok(()) => self.host.show_hud("Pasted", &value),
                        Err(err) => {
                            let _ = self.host.copy_text(&value);
                            self.host.show_hud("Copied - couldn't paste here", &err);
                        }
                    }
                }
            }
            PanelAction::PutInSearchBar => {
                self.panel_open = false;
                if let Action::CopyCalculator { value, .. } = &row.action {
                    let value = value.clone();
                    self.apply_query_prefix(&value, tx);
                }
            }
            PanelAction::SwapUnits => {
                self.panel_open = false;
                if let Some(swapped) = row
                    .eval
                    .as_ref()
                    .and_then(|e| e.swapped_query())
                    .map(str::to_owned)
                {
                    self.apply_query_prefix(&swapped, tx);
                }
            }
            PanelAction::RefreshCurrencies => {
                self.panel_open = false;
                self.force_refresh_currencies(tx);
            }
            PanelAction::RefreshPublicIp => {
                self.panel_open = false;
                self.refresh_public_ip(tx);
            }
            PanelAction::OpenExternal => {
                self.panel_open = false;
                if let Some((url, _)) = row.eval.as_ref().and_then(|e| e.external_url()) {
                    let url = url.to_owned();
                    let restore_previous = self.visible;
                    self.hide(tx);
                    if let Err(err) = self.host.launch(&LaunchTarget::Url(url), restore_previous) {
                        self.reopen_with_error(format!("Could not open link: {err}"), tx);
                    }
                }
            }
            PanelAction::ShowEvalHistory => {
                self.panel_open = false;
                self.open_subview(SubView::EvalHistory, tx);
            }
            PanelAction::Regenerate => {
                self.panel_open = false;
                self.invalidate_snapshot();
                self.recompute(true);
                tx.focus("query", false);
            }
            PanelAction::PasteEmoji => {
                self.panel_open = false;
                if let Action::PasteEmoji { ch, name } = &row.action {
                    let ch = ch.clone();
                    let name = name.clone();
                    self.record_usage(&row.id);
                    match self.host.copy_text(&ch) {
                        Ok(()) => {
                            let restore_previous = self.visible;
                            self.hide(tx);
                            match self.host.paste_text(&ch, 0, restore_previous) {
                                Ok(()) => self.host.show_hud("Pasted", &format!("{ch} {name}")),
                                Err(err) => {
                                    self.host.show_hud("Copied - couldn't paste here", &err)
                                }
                            }
                        }
                        Err(err) => {
                            if !self.open_dependency_for_error("Copy to clipboard", &err, tx) {
                                self.notice =
                                    Some(Notice::error(format!("Could not copy emoji: {err}")));
                            }
                        }
                    }
                }
            }
            PanelAction::TimerReset => {
                self.panel_open = false;
                if let Action::Timer(action) = &row.action
                    && let Some(id) = action.timer_id()
                {
                    let id = id.to_owned();
                    self.run_timer_action(crate::timers::TimerAction::Reset { id }, tx);
                }
            }
            PanelAction::TimerCancel => {
                self.panel_open = false;
                if let Action::Timer(action) = &row.action
                    && let Some(id) = action.timer_id()
                {
                    let id = id.to_owned();
                    self.run_timer_action(crate::timers::TimerAction::Cancel { id }, tx);
                }
            }
            PanelAction::TimerCopyLabel => {
                self.panel_open = false;
                let label = match &row.action {
                    Action::Timer(action) if action.timer_id() == Some("stopwatch") => {
                        "Stopwatch".to_owned()
                    }
                    Action::Timer(action) => action
                        .timer_id()
                        .and_then(|id| self.timers.find(id))
                        .map(|timer| timer.label.clone())
                        .or_else(|| Some("Timer".to_owned()))
                        .unwrap_or_else(|| "Timer".to_owned()),
                    _ => "Timer".to_owned(),
                };
                self.copy_with_hud(&label, "Copied timer label", tx);
            }
            PanelAction::BrightnessUp => {
                self.panel_open = false;
                self.run_brightness_action(
                    crate::brightness::BrightnessAction::Adjust { delta: 10 },
                    tx,
                );
            }
            PanelAction::BrightnessDown => {
                self.panel_open = false;
                self.run_brightness_action(
                    crate::brightness::BrightnessAction::Adjust { delta: -10 },
                    tx,
                );
            }
            PanelAction::BrightnessMax => {
                self.panel_open = false;
                self.run_brightness_action(
                    crate::brightness::BrightnessAction::Set { percent: 100 },
                    tx,
                );
            }
            PanelAction::BrightnessHalf => {
                self.panel_open = false;
                self.run_brightness_action(
                    crate::brightness::BrightnessAction::Set { percent: 50 },
                    tx,
                );
            }
            PanelAction::VolumeUp => {
                self.panel_open = false;
                self.run_audio_action(crate::audio::AudioAction::AdjustVolume { delta: 10 }, tx);
            }
            PanelAction::VolumeDown => {
                self.panel_open = false;
                self.run_audio_action(crate::audio::AudioAction::AdjustVolume { delta: -10 }, tx);
            }
            PanelAction::VolumeMute => {
                self.panel_open = false;
                self.run_audio_action(crate::audio::AudioAction::ToggleMute, tx);
            }
            PanelAction::VolumeMax => {
                self.panel_open = false;
                self.run_audio_action(crate::audio::AudioAction::SetVolume { percent: 100 }, tx);
            }
            PanelAction::VolumeHalf => {
                self.panel_open = false;
                self.run_audio_action(crate::audio::AudioAction::SetVolume { percent: 50 }, tx);
            }
            PanelAction::AudioOutputs => {
                self.panel_open = false;
                self.apply_query_prefix("output devices", tx);
            }
            PanelAction::AudioInputs => {
                self.panel_open = false;
                self.apply_query_prefix("input devices", tx);
            }
            PanelAction::MediaToggle => {
                self.panel_open = false;
                self.run_media_action(crate::media::MediaAction::TogglePlayPause, tx);
            }
            PanelAction::MediaNext => {
                self.panel_open = false;
                self.run_media_action(crate::media::MediaAction::Next, tx);
            }
            PanelAction::MediaPrevious => {
                self.panel_open = false;
                self.run_media_action(crate::media::MediaAction::Previous, tx);
            }
            PanelAction::MediaCopyInfo => {
                self.panel_open = false;
                if let crate::media::MediaState::Ready(info) = &self.media {
                    let text = info.copy_text();
                    self.copy_with_hud(&text, "Copied track info", tx);
                }
            }
            PanelAction::SaveAsSnippet => {
                if let Action::PasteClipboard { text, .. } = &row.action {
                    let was_on_commands =
                        self.settings_window_open && self.settings_tab == SettingsTab::Commands;
                    let preview = preview_line(text, 28);
                    self.panel_open = false;
                    if was_on_commands {
                        // Queue the Settings focus request before focusing the existing window so
                        // its next poll drains a ready request.
                        self.settings_focus_request = Some("lib-extra".to_owned());
                    }
                    self.open_settings_window(Some(SettingsTab::Commands), tx);
                    self.lib_name = TextEdit::new(preview);
                    self.lib_target = TextEdit::new(text.clone());
                    self.lib_extra = TextEdit::new("");
                    self.lib_mode = LibAddMode::Snippet;
                    if !was_on_commands {
                        self.settings_pending_focus = Some("lib-extra".to_owned());
                        self.settings_focus_request = None;
                    }
                    tx.focus_window(crate::settings_window::KEY);
                }
            }
            PanelAction::PasteStackToggle => {
                self.panel_open = false;
                if let Action::PasteClipboard { text, .. } = &row.action {
                    let text = text.clone();
                    if crate::paste_stack::contains(&self.local.paste_stack, &text) {
                        crate::paste_stack::remove(&mut self.local.paste_stack, &text);
                        self.persist_local();
                        self.notice = Some(Notice::info("Removed from paste stack"));
                    } else {
                        match crate::paste_stack::add(&mut self.local.paste_stack, &text) {
                            Ok(count) => {
                                self.persist_local();
                                self.notice = Some(Notice::success(format!(
                                    "Added to paste stack ({count})"
                                )));
                            }
                            Err(err) => self.notice = Some(Notice::error(err)),
                        }
                    }
                    self.invalidate_snapshot();
                    self.recompute(false);
                    tx.focus("query", false);
                }
            }
            PanelAction::Transform(tr) => {
                self.panel_open = false;
                if let Action::PasteClipboard { text, .. } = &row.action {
                    match tr.apply(text) {
                        Ok(out) => self.copy_with_hud(&out, tr.hud_label(), tx),
                        Err(err) => self.notice = Some(Notice::error(err)),
                    }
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
                if let Err(err) = self.host.launch_admin(&target)
                    && !self.open_dependency_for_error("Run as Administrator", &err, tx)
                {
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
            PanelAction::ExcludeFolderFromSearch => {
                let Some(parent) = self
                    .context_path(&row)
                    .and_then(|path| path.parent().map(Path::to_path_buf))
                else {
                    self.notice = Some(Notice::error("No parent folder for this item"));
                    return;
                };
                let display_path = parent.to_string_lossy().into_owned();
                let already_excluded = self
                    .settings
                    .file_search_excludes
                    .iter()
                    .any(|root| crate::file_index::same_root(Path::new(root), &parent));
                if !already_excluded {
                    self.settings
                        .file_search_excludes
                        .push(display_path.clone());
                }
                if let Some(err) = self.persist_settings() {
                    if !already_excluded
                        && self
                            .settings
                            .file_search_excludes
                            .last()
                            .map(String::as_str)
                            == Some(display_path.as_str())
                    {
                        self.settings.file_search_excludes.pop();
                    }
                    self.notice = Some(Notice::error(err));
                    return;
                }
                self.panel_open = false;
                crate::file_index::remove_files_under_roots(
                    Arc::make_mut(&mut self.files),
                    std::slice::from_ref(&parent),
                );
                self.start_file_index();
                self.invalidate_snapshot();
                if self.visible {
                    self.recompute(false);
                }
                self.notice = Some(Notice::success(format!(
                    "Excluded folder from file search: {display_path}"
                )));
            }
            PanelAction::OpenFolder => {
                let Some(path) = self.context_path(&row) else {
                    self.notice = Some(Notice::error("No folder for this item"));
                    return;
                };
                let folder = if matches!(row.action, Action::BrowseFolder { .. }) {
                    path
                } else {
                    path.parent()
                        .map(PathBuf::from)
                        .filter(|p| !p.as_os_str().is_empty())
                        .unwrap_or(path)
                };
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
                let folder = if self.host.path_is_dir(&path) {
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
            PanelAction::InspectUrl => {
                if let Action::Launch {
                    target: LaunchTarget::Url(url),
                    ..
                } = &row.action
                {
                    let url = url.clone();
                    self.apply_query_prefix(&format!("inspect {url}"), tx);
                }
            }
            PanelAction::CopyFile => {
                let paths = self.context_paths(&row);
                if paths.is_empty() {
                    self.notice = Some(Notice::error("No file or folder for this item"));
                    return;
                }
                self.panel_open = false;
                match self.host.copy_files(&paths) {
                    Ok(()) => {
                        let count = paths.len();
                        self.file_clipboard = Some(FileClipboard { paths, cut: false });
                        self.multi_selected.clear();
                        self.hide(tx);
                        if count == 1 {
                            let is_dir = matches!(row.action, Action::BrowseFolder { .. });
                            self.host.show_hud(
                                if is_dir {
                                    "Copied folder"
                                } else {
                                    "Copied file"
                                },
                                &row.title,
                            );
                        } else {
                            self.host.show_hud(&format!("Copied {count} items"), "");
                        }
                    }
                    Err(err) => {
                        if !self.open_dependency_for_error("Copy files", &err, tx) {
                            self.notice =
                                Some(Notice::error(format!("Could not copy file: {err}")));
                        }
                    }
                }
            }
            PanelAction::CutFile => {
                let paths = self.context_paths(&row);
                if paths.is_empty() {
                    self.notice = Some(Notice::error("No file or folder to cut"));
                    return;
                }
                self.panel_open = false;
                let count = paths.len();
                self.file_clipboard = Some(FileClipboard { paths, cut: true });
                self.multi_selected.clear();
                self.refresh_panel_actions();
                self.notice = Some(Notice::info(if count == 1 {
                    format!(
                        "Cut \"{}\" - open a folder and choose Paste Files",
                        row.title
                    )
                } else {
                    format!("Cut {count} items - open a folder and choose Paste Files")
                }));
                tx.focus("query", false);
            }
            PanelAction::PasteFiles => {
                self.panel_open = false;
                self.paste_file_clipboard(tx);
            }
            PanelAction::NewFolder => {
                self.start_create_entry(NewEntryKind::Folder, tx);
            }
            PanelAction::NewFile => {
                self.start_create_entry(NewEntryKind::File, tx);
            }
            PanelAction::PathBack => {
                self.panel_open = false;
                if !self.navigate_path_history(false, tx) {
                    tx.focus("query", false);
                }
            }
            PanelAction::PathForward => {
                self.panel_open = false;
                if !self.navigate_path_history(true, tx) {
                    tx.focus("query", false);
                }
            }
            PanelAction::RenameFile => {
                let Some(path) = self.context_path(&row) else {
                    self.notice = Some(Notice::error("No file or folder to rename"));
                    return;
                };
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| row.title.clone());
                self.rename_draft = TextEdit::new(name.clone());
                self.rename_draft.anchor = 0;
                self.rename_draft.focus = self.rename_draft.text.len();
                self.rename_draft.focused = true;
                self.rename_error = None;
                self.panel_open = false;
                self.notice = None;
                self.modal = Modal::RenameFile {
                    path,
                    name: name.clone(),
                };
                tx.focus_when_shown("rename-input", false);
            }
            PanelAction::MoveFile => {
                let paths = self.context_paths(&row);
                if paths.is_empty() {
                    self.notice = Some(Notice::error("No file or folder to move"));
                    return;
                }
                let name = if paths.len() == 1 {
                    paths[0]
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| row.title.clone())
                } else {
                    format!("{} items", paths.len())
                };
                self.move_draft = TextEdit::new("");
                self.move_draft.focused = true;
                self.move_error = None;
                self.panel_open = false;
                self.notice = None;
                self.modal = Modal::MoveFile { paths, name };
                tx.focus_when_shown("move-input", false);
            }
            PanelAction::DuplicateFile => {
                self.panel_open = false;
                let paths = self.context_paths(&row);
                if paths.is_empty() {
                    self.notice = Some(Notice::error("No file or folder to duplicate"));
                    return;
                }
                let mut planned: Vec<PathBuf> = Vec::new();
                let mut changes = Vec::new();
                let mut last_name = String::new();
                for path in &paths {
                    let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) else {
                        self.notice = Some(Notice::error("Cannot duplicate this item"));
                        return;
                    };
                    let Some(file_name) = path.file_name() else {
                        self.notice = Some(Notice::error("Cannot duplicate this item"));
                        return;
                    };
                    let is_dir = self.host.path_is_dir(path);
                    let target =
                        unique_copy_target(self.host.as_ref(), parent, file_name, is_dir, &planned);
                    match self.host.copy_path(path, &target) {
                        Ok(()) => {
                            last_name = target
                                .file_name()
                                .map(|name| name.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            planned.push(target.clone());
                            changes.push((path.clone(), Some(target)));
                        }
                        Err(err) => {
                            if changes.is_empty() {
                                self.notice =
                                    Some(Notice::error(format!("Could not duplicate: {err}")));
                            } else {
                                self.notice = Some(Notice::error(format!(
                                    "Duplicated {} of {} items; could not duplicate {}: {err}",
                                    changes.len(),
                                    paths.len(),
                                    path.display()
                                )));
                                self.refresh_after_path_changes(&changes, tx);
                            }
                            return;
                        }
                    }
                }
                let count = changes.len();
                self.notice = Some(Notice::success(if count == 1 {
                    format!("Duplicated as \"{last_name}\"")
                } else {
                    format!("Duplicated {count} items")
                }));
                self.refresh_after_path_changes(&changes, tx);
            }
            PanelAction::CopyFileContents => {
                self.panel_open = false;
                let Some(path) = self.context_path(&row) else {
                    self.notice = Some(Notice::error("No file for this item"));
                    return;
                };
                if self.host.path_is_dir(&path) {
                    self.notice = Some(Notice::error("Folders do not have text contents"));
                    return;
                }
                match self
                    .host
                    .read_text_file(&path, crate::platform::MAX_COPY_FILE_BYTES)
                {
                    Ok(text) => self.copy_with_hud(&text, "Copied file contents", tx),
                    Err(err) => self.notice = Some(Notice::error(err)),
                }
            }
            PanelAction::CompressZip => {
                self.panel_open = false;
                let paths = self.context_paths(&row);
                if paths.is_empty() {
                    self.notice = Some(Notice::error("No file or folder to compress"));
                    return;
                }
                let Some(parent) = paths[0].parent().filter(|p| !p.as_os_str().is_empty()) else {
                    self.notice = Some(Notice::error("Cannot compress this location"));
                    return;
                };
                if paths.iter().skip(1).any(|path| {
                    !path
                        .parent()
                        .is_some_and(|other| crate::path_browse::same_path(other, parent))
                }) {
                    self.notice = Some(Notice::error(
                        "Select items from the same folder to compress",
                    ));
                    return;
                }
                let stem = if paths.len() == 1 {
                    paths[0]
                        .file_stem()
                        .or_else(|| paths[0].file_name())
                        .map(|stem| stem.to_string_lossy().into_owned())
                        .filter(|stem| !stem.is_empty())
                        .unwrap_or_else(|| "archive".to_owned())
                } else {
                    parent
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .filter(|name| !name.is_empty())
                        .unwrap_or_else(|| "archive".to_owned())
                };
                let target = unique_zip_target(self.host.as_ref(), parent, &stem);
                match self.host.compress_paths(&paths, &target) {
                    Ok(()) => {
                        let name = target
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "archive.zip".to_owned());
                        self.notice = Some(Notice::success(format!("Created \"{name}\"")));
                        self.refresh_after_path_changes(&[(target.clone(), Some(target))], tx);
                    }
                    Err(err) => {
                        self.notice = Some(Notice::error(format!("Could not compress: {err}")));
                    }
                }
            }
            PanelAction::RecycleFile => {
                let paths = self.context_paths(&row);
                if paths.is_empty() {
                    self.notice = Some(Notice::error("No file or folder to remove"));
                    return;
                }
                let name = if paths.len() == 1 {
                    paths[0]
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| row.title.clone())
                } else {
                    format!("{} items", paths.len())
                };
                self.panel_open = false;
                self.notice = None;
                self.modal = Modal::ConfirmRecycle { paths, name };
                tx.focus_when_shown("modal-recycle", true);
            }
            PanelAction::ParentFolder => {
                self.panel_open = false;
                self.browse_parent_folder(tx);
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
                        if !self.open_dependency_for_error("Copy image", &err, tx) {
                            self.notice =
                                Some(Notice::error(format!("Could not copy image: {err}")));
                        }
                    }
                }
            }
            PanelAction::SaveImage => {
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
                let default_path = self.default_image_save_path();
                self.save_draft = TextEdit::new(default_path);
                self.save_draft.anchor = 0;
                self.save_draft.focus = self.save_draft.text.len();
                self.save_draft.focused = true;
                self.save_error = None;
                self.notice = None;
                self.modal = Modal::SaveImage {
                    source: dir.join(file),
                };
                tx.focus_when_shown("save-input", false);
            }
            PanelAction::CopyOcrText => {
                self.panel_open = false;
                let text = self
                    .find_clip_by_text_or_id(&id)
                    .and_then(|clip| clip.ocr_text)
                    .filter(|text| !text.trim().is_empty());
                let Some(text) = text else {
                    self.notice = Some(Notice::info("No image text to copy"));
                    return;
                };
                self.copy_with_hud(&text, "Copied image text", tx);
            }
        }
    }

    fn default_image_save_path(&self) -> String {
        let stamp = chrono::DateTime::from_timestamp(self.now as i64, 0)
            .map(|dt| {
                dt.with_timezone(&chrono::Local)
                    .format("%Y%m%d-%H%M%S")
                    .to_string()
            })
            .unwrap_or_else(|| "image".to_owned());
        let dir = directories::UserDirs::new()
            .and_then(|dirs| dirs.picture_dir().map(Path::to_path_buf))
            .filter(|dir| dir.is_dir())
            .or_else(|| {
                std::env::var_os("USERPROFILE")
                    .or_else(|| std::env::var_os("HOME"))
                    .filter(|value| !value.is_empty())
                    .map(PathBuf::from)
            })
            .unwrap_or_else(|| PathBuf::from("."));
        dir.join(format!("runecall-{stamp}.png"))
            .to_string_lossy()
            .into_owned()
    }

    pub fn handle_save_image_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !matches!(self.modal, Modal::SaveImage { .. }) {
            return false;
        }
        match ev.key {
            Key::Escape => {
                self.cancel_modal(tx);
                true
            }
            Key::Enter => {
                self.confirm_save_image(tx);
                true
            }
            _ => false,
        }
    }

    pub fn confirm_save_image(&mut self, tx: &mut Tx) {
        let Modal::SaveImage { source } = self.modal.clone() else {
            return;
        };
        let raw = self.save_draft.text.trim().to_owned();
        if raw.is_empty() {
            self.save_error = Some("Enter a destination file path".to_owned());
            return;
        }
        let Some(parsed) = crate::path_browse::parse_path_query(&raw) else {
            self.save_error = Some(
                "Enter an absolute file path (for example C:\\Users\\you\\Pictures\\runecall.png)"
                    .to_owned(),
            );
            return;
        };
        let dest = parsed.path;
        if dest.file_name().is_none() {
            self.save_error = Some("Enter a file name".to_owned());
            return;
        }
        if self.host.path_is_dir(&dest) {
            self.save_error = Some("Destination is a folder; enter a file path".to_owned());
            return;
        }
        let Some(parent) = dest
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        else {
            self.save_error = Some("Cannot save to this location".to_owned());
            return;
        };
        if !self.host.path_exists(parent) {
            self.save_error = Some(format!("Folder does not exist: {}", parent.display()));
            return;
        }
        if !self.host.path_is_dir(parent) {
            self.save_error = Some(format!("Not a folder: {}", parent.display()));
            return;
        }
        if self.host.path_exists(&dest) {
            let name = dest
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            self.save_error = Some(format!("A file named \"{name}\" already exists"));
            return;
        }
        match self.host.save_clipboard_image(&source, &dest) {
            Ok(()) => {
                self.modal = Modal::None;
                self.save_error = None;
                self.notice = Some(Notice::success(format!(
                    "Saved image to {}",
                    dest.display()
                )));
                tx.focus("query", false);
            }
            Err(err) => self.save_error = Some(format!("Could not save image: {err}")),
        }
    }

    pub fn open_backup_modal(&mut self, mode: crate::model::BackupMode, tx: &mut Tx) {
        use crate::model::BackupMode;
        self.panel_open = false;
        self.settings_notice = None;
        self.backup_error = None;
        let draft = match mode {
            BackupMode::Export => self.default_backup_export_path(),
            BackupMode::Import => String::new(),
        };
        self.backup_draft = TextEdit::new(draft);
        self.backup_draft.anchor = 0;
        self.backup_draft.focus = self.backup_draft.text.len();
        self.backup_draft.focused = true;
        self.modal_in_settings = self.in_settings_window(tx);
        self.modal = Modal::Backup { mode };
        tx.focus_when_shown("backup-input", false);
    }

    fn default_backup_export_path(&self) -> String {
        let stamp = chrono::DateTime::from_timestamp(self.now as i64, 0)
            .map(|dt| {
                dt.with_timezone(&chrono::Local)
                    .format("%Y%m%d-%H%M%S")
                    .to_string()
            })
            .unwrap_or_else(|| "backup".to_owned());
        let dir = directories::UserDirs::new()
            .and_then(|dirs| dirs.document_dir().map(Path::to_path_buf))
            .filter(|dir| dir.is_dir())
            .or_else(|| {
                std::env::var_os("USERPROFILE")
                    .or_else(|| std::env::var_os("HOME"))
                    .filter(|value| !value.is_empty())
                    .map(PathBuf::from)
            })
            .unwrap_or_else(|| PathBuf::from("."));
        let mut candidate = dir.join(format!("runecall-backup-{stamp}.json"));
        for n in 2..=999u32 {
            if !self.host.path_exists(&candidate) {
                break;
            }
            candidate = dir.join(format!("runecall-backup-{stamp}-{n}.json"));
        }
        candidate.to_string_lossy().into_owned()
    }

    pub fn handle_backup_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !matches!(self.modal, Modal::Backup { .. }) {
            return false;
        }
        match ev.key {
            Key::Escape => {
                self.cancel_modal(tx);
                true
            }
            Key::Enter => {
                self.confirm_backup(tx);
                true
            }
            _ => false,
        }
    }

    pub fn confirm_backup(&mut self, tx: &mut Tx) {
        use crate::model::BackupMode;
        let Modal::Backup { mode } = self.modal.clone() else {
            return;
        };
        let raw = self.backup_draft.text.trim().to_owned();
        if raw.is_empty() {
            self.backup_error = Some(
                match mode {
                    BackupMode::Export => "Enter a destination file path",
                    BackupMode::Import => "Enter a backup file path",
                }
                .to_owned(),
            );
            return;
        }
        let Some(parsed) = crate::path_browse::parse_path_query(&raw) else {
            self.backup_error = Some(
                "Enter an absolute file path (for example C:\\Users\\you\\Documents\\runecall-backup.json)"
                    .to_owned(),
            );
            return;
        };
        let path = parsed.path;
        match mode {
            BackupMode::Export => self.export_backup_to(path, tx),
            BackupMode::Import => self.start_import_backup(path, tx),
        }
    }

    fn export_backup_to(&mut self, dest: PathBuf, tx: &mut Tx) {
        if dest.file_name().is_none() {
            self.backup_error = Some("Enter a file name".to_owned());
            return;
        }
        if self.host.path_is_dir(&dest) {
            self.backup_error = Some("Destination is a folder; enter a file path".to_owned());
            return;
        }
        let Some(parent) = dest
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        else {
            self.backup_error = Some("Cannot save to this location".to_owned());
            return;
        };
        if !self.host.path_exists(parent) || !self.host.path_is_dir(parent) {
            self.backup_error = Some(format!("Folder does not exist: {}", parent.display()));
            return;
        }
        if self.host.path_exists(&dest) {
            let name = dest
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            self.backup_error = Some(format!("A file named \"{name}\" already exists"));
            return;
        }
        let commands_toml = match self.paths.commands.clone() {
            Some(path) if self.host.path_exists(&path) => {
                match self
                    .host
                    .read_text_file(&path, crate::backup::MAX_BACKUP_BYTES)
                {
                    Ok(raw) => raw,
                    Err(err) => {
                        self.backup_error = Some(format!("Could not read commands.toml: {err}"));
                        return;
                    }
                }
            }
            _ => String::new(),
        };
        let bundle =
            crate::backup::build_bundle(&self.settings, &commands_toml, &self.local.aliases);
        let json = match crate::backup::serialize_bundle(&bundle) {
            Ok(json) => json,
            Err(err) => {
                self.backup_error = Some(err);
                return;
            }
        };
        if let Err(err) = crate::backup::validate_bundle_json(&json) {
            self.backup_error = Some(format!("Cannot export backup: {err}"));
            return;
        }
        match crate::config::write_atomic_bytes(&dest, json.as_bytes()) {
            Ok(()) => {
                self.modal = Modal::None;
                self.backup_error = None;
                self.settings_notice = Some(Notice::success(format!(
                    "Exported backup to {}",
                    dest.display()
                )));
                if self.in_settings_window(tx) {
                    let key = self.settings_initial_focus_key();
                    tx.focus_when_shown(key, true);
                } else {
                    tx.focus("query", false);
                }
            }
            Err(err) => self.backup_error = Some(format!("Could not export backup: {err}")),
        }
    }

    fn start_import_backup(&mut self, source: PathBuf, tx: &mut Tx) {
        if !self.host.path_exists(&source) {
            self.backup_error = Some(format!("Backup file does not exist: {}", source.display()));
            return;
        }
        if self.host.path_is_dir(&source) {
            self.backup_error = Some("Enter a backup file path, not a folder".to_owned());
            return;
        }
        let result = self
            .host
            .read_text_file(&source, crate::backup::MAX_BACKUP_BYTES)
            .and_then(|raw| crate::backup::validate_bundle_json(&raw));
        match result {
            Ok(_) => {
                self.backup_error = None;
                self.modal_in_settings = self.in_settings_window(tx);
                self.modal = Modal::ConfirmImportBackup { source };
                tx.focus_when_shown("modal-import", true);
            }
            Err(err) => self.backup_error = Some(err),
        }
    }

    pub fn confirm_import_backup(&mut self, tx: &mut Tx) {
        let Modal::ConfirmImportBackup { source } = self.modal.clone() else {
            return;
        };
        let result = self
            .host
            .read_text_file(&source, crate::backup::MAX_BACKUP_BYTES)
            .and_then(|raw| crate::backup::validate_bundle_json(&raw));
        match result {
            Ok(backup) => self.apply_backup(backup, tx),
            Err(err) => {
                self.modal = Modal::None;
                self.settings_notice = Some(Notice::error(err));
                if self.in_settings_window(tx) {
                    let key = self.settings_initial_focus_key();
                    tx.focus_when_shown(key, true);
                } else {
                    tx.focus("query", false);
                }
            }
        }
    }

    fn apply_backup(&mut self, backup: crate::backup::ValidatedBackup, tx: &mut Tx) {
        let (Some(settings_path), Some(commands_path)) =
            (self.paths.settings.clone(), self.paths.commands.clone())
        else {
            self.modal = Modal::None;
            self.settings_notice = Some(Notice::error("Config paths are unavailable"));
            return;
        };
        let previous_config = std::fs::read(&settings_path).ok();
        if let Err(err) = crate::config::save_settings(&settings_path, &backup.settings) {
            self.modal = Modal::None;
            self.settings_notice =
                Some(Notice::error(format!("Could not write config.toml: {err}")));
            return;
        }
        if let Err(err) =
            crate::config::write_atomic_bytes(&commands_path, backup.commands_toml.as_bytes())
        {
            let rollback_error = match &previous_config {
                Some(previous) => crate::config::write_atomic_bytes(&settings_path, previous).err(),
                None => std::fs::remove_file(&settings_path)
                    .err()
                    .filter(|error| error.kind() != std::io::ErrorKind::NotFound)
                    .map(|error| error.to_string()),
            };
            let mut message = format!("Could not write commands.toml: {err}");
            if let Some(rollback) = rollback_error {
                message.push_str(&format!("; config rollback also failed: {rollback}"));
            }
            self.modal = Modal::None;
            self.settings_notice = Some(Notice::error(message));
            return;
        }
        let parsed = crate::config::parse_commands(&backup.commands_toml);
        let command_count = parsed.commands.len();
        let snippet_count = parsed.snippets.len();
        let alias_count = backup.aliases.len();
        let previous_eval = self.settings.evaluation.clone();
        self.settings = backup.settings;
        self.hotkey = self.settings.hotkey.clone();
        self.host.set_reduced_motion(self.settings.reduced_motion);
        self.apply_appearance();
        self.activate_aero_backdrop(tx);
        let paused = !self.settings.clipboard_history;
        self.paused = paused;
        self.paused_signal.store(paused, Ordering::SeqCst);
        self.host.clipboard_command(if paused {
            ClipboardCommand::Persist
        } else {
            ClipboardCommand::Resume
        });
        self.host.sync_tray(paused);
        self.locale = crate::eval::LocaleFormat::resolve(
            &self.settings.evaluation.locale,
            &self.settings.evaluation.default_currency,
        );
        self.rem_base_draft = TextEdit::new(format!("{}", self.settings.evaluation.rem_base_px));
        self.eval_currency_draft = TextEdit::new(self.settings.evaluation.default_currency.clone());
        self.eval_locale_draft = TextEdit::new(self.settings.evaluation.locale.clone());
        self.eval_tz_draft = TextEdit::new(self.settings.evaluation.default_time_zone.clone());
        self.eval_location_draft = TextEdit::new(self.settings.evaluation.default_location.clone());
        self.sync_appearance_drafts();
        self.catalog.commands = parsed.commands;
        self.catalog.snippets = parsed.snippets;
        self.catalog.issues = parsed.issues;
        self.commands_mtime = std::fs::metadata(&commands_path)
            .ok()
            .and_then(|meta| meta.modified().ok());
        let mut hotkey_error = None;
        if self.shortcuts_ready {
            if let Err(err) = self
                .host
                .set_hotkey(HotkeyTarget::Main, &self.settings.hotkey)
            {
                hotkey_error = Some(err);
            }
            if self.settings.clipboard_hotkey.trim().is_empty() {
                let _ = self.host.set_hotkey(HotkeyTarget::Clipboard, "");
            } else if let Err(err) = self
                .host
                .set_hotkey(HotkeyTarget::Clipboard, &self.settings.clipboard_hotkey)
            {
                hotkey_error.get_or_insert(err);
            }
            self.sync_entry_hotkeys();
        }
        self.local.aliases = backup.aliases;
        self.persist_local();
        self.refresh_applications_visible();
        self.start_file_index();
        if self.settings.evaluation != previous_eval {
            self.cancel_inflight_live_eval();
            self.schedule_live_eval(true);
        }
        self.modal = Modal::None;
        self.backup_error = None;
        self.invalidate_snapshot();
        self.recompute(false);
        self.settings_notice = Some(match hotkey_error {
            Some(err) => Notice::error(format!(
                "Imported backup, but hotkey registration failed: {err}"
            )),
            None => Notice::success(format!(
                "Imported settings, {command_count} commands, {snippet_count} snippets, and {alias_count} aliases"
            )),
        });
        if self.in_settings_window(tx) {
            let key = self.settings_initial_focus_key();
            tx.focus_when_shown(key, true);
        } else {
            tx.focus("query", false);
        }
    }

    fn context_path(&self, row: &ResultRow) -> Option<PathBuf> {
        match &row.action {
            Action::Launch { target, .. } => target.physical_path().cloned(),
            Action::OpenFile { path } | Action::BrowseFolder { path } => Some(path.clone()),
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
        if self.handle_incomplete_invocation_submit(tx) {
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
        } else if self.selected_weather_card() {
            self.open_weather_view(tx);
        } else {
            self.activate_selected(tx);
        }
    }

    /// `Ctrl+Enter`: copy-only for clipboard items (never paste), or open the detached
    /// file preview for files and folders.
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
            Action::PasteSnippet { id, text, .. } => {
                if let Some(args) = self.snippet_args_complete(&id) {
                    let (expanded, _) = self.expand_snippet(&text, &args);
                    self.copy_with_hud(&expanded, "Copied snippet", tx);
                } else {
                    self.handle_incomplete_invocation_submit(tx);
                }
                true
            }
            Action::CopyCalculator {
                ref expression,
                ref value,
                ..
            } => {
                let value = value.clone();
                let _ = expression;
                self.record_eval_row(&row);
                match self.settings.evaluation.ctrl_enter_action {
                    crate::eval::EvalCtrlEnter::Paste => {
                        let restore_previous = self.visible;
                        self.hide(tx);
                        match self.host.paste_text(&value, 0, restore_previous) {
                            Ok(()) => self.host.show_hud("Pasted", &value),
                            Err(err) => {
                                let _ = self.host.copy_text(&value);
                                self.host.show_hud("Copied - couldn't paste here", &err);
                            }
                        }
                    }
                    crate::eval::EvalCtrlEnter::PutInSearchBar => {
                        self.apply_query_prefix(&value, tx);
                    }
                }
                true
            }
            Action::PasteEmoji { ch, .. } => {
                self.copy_with_hud(&ch, "Copied emoji", tx);
                true
            }
            Action::OpenFile { .. } | Action::BrowseFolder { .. } => {
                self.open_preview_window();
                true
            }
            _ => false,
        }
    }

    fn run_action(&mut self, row_id: String, action: Action, tx: &mut Tx) {
        match action {
            Action::Launch { name, target } => {
                let id = canonical_usage_id(&row_id).into_owned();
                self.record_usage(&id);
                if let LaunchTarget::Workflow(workflow) = target {
                    self.run_workflow(name, workflow, tx);
                } else if matches!(
                    target,
                    LaunchTarget::Script { output, .. } if output.captures_output()
                ) {
                    self.start_script_command(name, target, tx);
                } else {
                    let restore_previous = self.visible;
                    self.hide(tx);
                    if let Err(err) = self.host.launch(&target, restore_previous) {
                        let missing_shortcut = match &target {
                            LaunchTarget::Shortcut(path)
                                if self.host.shortcut_target_missing(path) =>
                            {
                                Some(path.clone())
                            }
                            _ => None,
                        };
                        if let Some(path) = missing_shortcut
                            && self.remove_catalog_app_for_shortcut(&path)
                        {
                            self.host.refresh_apps();
                            self.reopen_with_notice(
                                Notice::info(format!(
                                    "{name} is no longer installed - removed from results"
                                )),
                                tx,
                            );
                            self.invalidate_snapshot();
                            self.recompute(false);
                            tx.focus("query", false);
                        } else {
                            self.reopen_with_error(format!("Could not launch: {err}"), tx);
                        }
                    }
                }
            }
            Action::PluginCommand {
                plugin_id,
                command_id,
                mode,
                title,
            } => match mode {
                CommandMode::View => {
                    self.open_plugin_command(plugin_id, command_id, title, tx);
                }
                CommandMode::NoView => {
                    self.record_usage(&format!("plugin:{plugin_id}:{command_id}"));
                    self.run_plugin_no_view(plugin_id, command_id);
                }
                CommandMode::Index => {
                    self.record_usage(&format!("plugin:{plugin_id}:{command_id}"));
                    self.host
                        .plugin_request(PluginHostRequest::CommandIndexSync {
                            plugin_id,
                            params: CommandIndexSyncParams { command_id },
                        });
                }
            },
            Action::PluginIndexEntry { plugin_id, entry } => {
                self.record_usage(&format!("plugin-index:{plugin_id}:{}", entry.id));
                self.execute_plugin_index_entry(plugin_id, entry, tx);
            }
            Action::OpenFile { path } => {
                self.record_usage(&row_id);
                self.hide(tx);
                if let Err(err) = self.host.open_path(&path) {
                    self.reopen_with_error(format!("Could not open file: {err}"), tx);
                }
            }
            Action::BrowseFolder { path } => {
                self.record_usage(&row_id);
                self.browse_folder(&path, tx);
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
            Action::CopyCalculator {
                expression, value, ..
            } => {
                if let Some(eval) = self
                    .results
                    .iter()
                    .find(|r| r.id == row_id)
                    .and_then(|r| r.eval.as_ref())
                    && !eval.is_loading()
                {
                    if let Some((url, _)) = eval.external_url()
                        && value.trim().is_empty()
                    {
                        let url = url.to_owned();
                        let restore_previous = self.visible;
                        self.hide(tx);
                        if let Err(err) =
                            self.host.launch(&LaunchTarget::Url(url), restore_previous)
                        {
                            self.reopen_with_error(format!("Could not open link: {err}"), tx);
                        }
                        return;
                    }
                    self.eval_history.record(eval, self.now);
                    self.persist_eval_history();
                    self.invalidate_snapshot();
                } else if !value.trim().is_empty() {
                    self.eval_history.record_raw(
                        crate::eval::EvalModule::Math,
                        &expression,
                        &expression,
                        &value,
                        &value,
                        self.now,
                    );
                    self.persist_eval_history();
                    self.invalidate_snapshot();
                }
                if !value.trim().is_empty() {
                    self.copy_with_hud(&value, "Copied result", tx);
                }
            }
            Action::PasteEmoji { ch, name } => {
                self.record_usage(&row_id);
                match self.host.copy_text(&ch) {
                    Ok(()) => {
                        self.hide(tx);
                        self.host.show_hud("Copied Emoji", &format!("{ch} {name}"));
                    }
                    Err(err) => {
                        if !self.open_dependency_for_error("Copy to clipboard", &err, tx) {
                            self.notice =
                                Some(Notice::error(format!("Could not copy emoji: {err}")));
                        }
                    }
                }
            }
            Action::PasteSnippet { id, text, .. } => {
                let Some(args) = self.snippet_args_complete(&id) else {
                    self.handle_incomplete_invocation_submit(tx);
                    return;
                };
                self.record_usage(&id);
                let (expanded, cursor_left) = self.expand_snippet(&text, &args);
                match self.host.copy_text(&expanded) {
                    Ok(()) => {
                        let restore_previous = self.visible;
                        self.hide(tx);
                        match self
                            .host
                            .paste_text(&expanded, cursor_left, restore_previous)
                        {
                            Ok(()) => self
                                .host
                                .show_hud("Pasted snippet", preview_line(&expanded, 60).as_str()),
                            Err(err) => {
                                self.host.show_hud("Copied - couldn't paste here", &err);
                            }
                        }
                    }
                    Err(err) => {
                        if !self.open_dependency_for_error("Copy to clipboard", &err, tx) {
                            self.notice = Some(Notice::error(format!("Could not copy: {err}")));
                        }
                    }
                }
            }
            Action::PasteStackNext => {
                self.paste_next_stack(tx);
            }
            Action::SearchWeb { query } => {
                self.hide(tx);
                if let Err(err) = self.host.search_web(&query) {
                    self.reopen_with_error(format!("Could not open browser: {err}"), tx);
                }
            }
            Action::CompleteQuery { query } => {
                self.apply_query_prefix(&query, tx);
            }
            Action::Timer(timer_action) => {
                self.run_timer_action(timer_action, tx);
            }
            Action::Brightness(action) => {
                self.run_brightness_action(action, tx);
            }
            Action::Audio(action) => {
                self.run_audio_action(action, tx);
            }
            Action::Media(action) => {
                self.run_media_action(action, tx);
            }
            Action::RunCommand { command } => {
                self.record_usage(&row_id);
                let restore_previous = self.visible;
                self.hide(tx);
                let target = LaunchTarget::Script {
                    program: "cmd.exe".into(),
                    args: vec!["/C".into(), command],
                    cwd: None,
                    output: ScriptOutputMode::Silent,
                    pattern: None,
                };
                if let Err(err) = self.host.launch(&target, restore_previous) {
                    self.reopen_with_error(format!("Could not run command: {err}"), tx);
                }
            }
            Action::Builtin(action) => {
                match action {
                    BuiltinAction::SwitchScope(scope) if scope != Scope::All => {
                        self.record_usage(&format!("view:{}", scope.key()));
                    }
                    BuiltinAction::SwitchScope(_)
                    | BuiltinAction::Quit
                    | BuiltinAction::ClearClipboard
                    | BuiltinAction::ReloadCatalog => {}
                    BuiltinAction::System(sys) if sys.destructive() => {}
                    _ => {
                        let id = canonical_usage_id(&row_id).into_owned();
                        self.record_usage(&id);
                    }
                }
                self.run_builtin(action, tx);
            }
        }
    }

    // ---- Path browsing & file actions ------------------------------------------------------

    /// Current folder when the query is a path-browsing directory listing.
    fn path_browse_dir(&self) -> Option<PathBuf> {
        if self.scope != Scope::All || crate::path_browse::is_unc_query(&self.query.text) {
            return None;
        }
        let parsed = crate::path_browse::parse_path_query(&self.query.text)?;
        self.host.path_is_dir(&parsed.path).then_some(parsed.path)
    }

    pub fn is_path_browsing(&self) -> bool {
        self.path_browse_dir().is_some()
    }

    /// Paths targeted by a file/folder Action Panel action: the checked batch when the selected
    /// row is part of a multi-selection, otherwise just the selected row.
    pub(crate) fn context_paths(&self, row: &ResultRow) -> Vec<PathBuf> {
        let single = match &row.action {
            Action::OpenFile { path } | Action::BrowseFolder { path } => Some(path.clone()),
            _ => self.context_path(row),
        };
        let Some(single) = single else {
            return Vec::new();
        };
        if matches!(
            row.action,
            Action::OpenFile { .. } | Action::BrowseFolder { .. }
        ) && self.multi_selected.iter().any(|id| id == &row.id)
        {
            let paths: Vec<PathBuf> = self
                .results
                .iter()
                .filter(|candidate| self.multi_selected.iter().any(|id| id == &candidate.id))
                .filter_map(|candidate| match &candidate.action {
                    Action::OpenFile { path } | Action::BrowseFolder { path } => Some(path.clone()),
                    _ => None,
                })
                .collect();
            if !paths.is_empty() {
                return paths;
            }
        }
        vec![single]
    }

    /// Copy-only OS drag payload for a file/folder row. The checked batch is included when the
    /// dragged row is part of the multi-selection, matching the Action Panel's file operations.
    pub(crate) fn file_drag_item(&self, row: &ResultRow) -> Option<rune::DragItem> {
        if !matches!(
            row.action,
            Action::OpenFile { .. } | Action::BrowseFolder { .. }
        ) {
            return None;
        }
        let existing: Vec<PathBuf> = self
            .context_paths(row)
            .into_iter()
            .filter(|path| self.host.path_exists(path))
            .collect();
        if existing.is_empty() {
            return None;
        }
        Some(
            existing
                .iter()
                .fold(rune::DragItem::new(), |item, path| item.file(path)),
        )
    }

    /// Drag payload for the highlighted result when it represents a file or folder.
    pub(crate) fn selected_file_drag_item(&self) -> Option<rune::DragItem> {
        self.selected_row().and_then(|row| self.file_drag_item(row))
    }

    fn file_context_is_batch(&self, row: &ResultRow) -> bool {
        matches!(
            row.action,
            Action::OpenFile { .. } | Action::BrowseFolder { .. }
        ) && self.multi_selected.iter().any(|id| id == &row.id)
            && self.context_paths(row).len() > 1
    }

    /// Toggle the highlighted file/folder row in the multi-selection set (`Ctrl+Space`).
    pub fn toggle_multi_select(&mut self, tx: &mut Tx) -> bool {
        if self.modal.is_open()
            || self.subview.is_some()
            || self.panel_open
            || !self.is_path_browsing()
        {
            return false;
        }
        let Some(row) = self.selected_row() else {
            return false;
        };
        if !matches!(
            row.action,
            Action::OpenFile { .. } | Action::BrowseFolder { .. }
        ) {
            return false;
        }
        let id = row.id.clone();
        if let Some(pos) = self.multi_selected.iter().position(|item| item == &id) {
            self.multi_selected.remove(pos);
        } else {
            self.multi_selected.push(id);
        }
        self.refresh_panel_actions();
        let _ = tx;
        true
    }

    /// Navigate the query to a directory listing (keeps the current scope and focus).
    pub fn browse_folder(&mut self, path: &Path, tx: &mut Tx) {
        let text = crate::path_browse::dir_query_like(&self.query.text, path);
        let same_query = self.query.text.trim() == text.trim();
        if !same_query && crate::path_browse::parse_path_query(&self.query.text).is_some() {
            self.path_back.push(self.query.text.clone());
            self.path_forward.clear();
        }
        self.set_query_text(&text);
        tx.scroll_to_instant("results-scroll", 0.0, 0.0);
        tx.focus("query", false);
    }

    /// Move the query up to the parent directory of the current path query.
    pub fn browse_parent_folder(&mut self, tx: &mut Tx) -> bool {
        let Some(parent) = self.browse_parent_target() else {
            return false;
        };
        self.browse_folder(&parent, tx);
        true
    }

    /// Walk the path-browser history stack (`forward=false` is Back, `forward=true` is Forward).
    pub fn navigate_path_history(&mut self, forward: bool, tx: &mut Tx) -> bool {
        let target = if forward {
            self.path_forward.pop()
        } else {
            self.path_back.pop()
        };
        let Some(target) = target else {
            return false;
        };
        let current = self.query.text.clone();
        if crate::path_browse::parse_path_query(&current).is_some() {
            if forward {
                self.path_back.push(current);
            } else {
                self.path_forward.push(current);
            }
        }
        self.set_query_text(&target);
        tx.scroll_to_instant("results-scroll", 0.0, 0.0);
        tx.focus("query", false);
        true
    }

    /// Open the New Folder / New File modal for the current path-browser directory.
    pub fn start_create_entry(&mut self, kind: NewEntryKind, tx: &mut Tx) -> bool {
        if self.modal.is_open() || self.subview.is_some() {
            return false;
        }
        let Some(parent) = self.path_browse_dir() else {
            return false;
        };
        let name = kind.default_name().to_owned();
        self.create_draft = TextEdit::new(name.clone());
        self.create_draft.anchor = 0;
        self.create_draft.focus = name.len();
        self.create_draft.focused = true;
        self.create_error = None;
        self.panel_open = false;
        self.notice = None;
        self.modal = Modal::CreateEntry { parent, kind };
        tx.focus_when_shown("create-input", false);
        true
    }

    pub fn handle_create_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !matches!(self.modal, Modal::CreateEntry { .. }) {
            return false;
        }
        match ev.key {
            Key::Escape => {
                self.cancel_modal(tx);
                true
            }
            Key::Enter => {
                self.confirm_create_entry(tx);
                true
            }
            _ => false,
        }
    }

    pub fn confirm_create_entry(&mut self, tx: &mut Tx) {
        let Modal::CreateEntry { parent, kind } = self.modal.clone() else {
            return;
        };
        let name = match crate::path_browse::validate_entry_name(&self.create_draft.text) {
            Ok(name) => name,
            Err(err) => {
                self.create_error = Some(err);
                return;
            }
        };
        let target = parent.join(&name);
        if self.host.path_exists(&target) {
            self.create_error = Some(format!("A file or folder named \"{name}\" already exists"));
            return;
        }
        let result = match kind {
            NewEntryKind::Folder => self.host.create_folder(&target),
            NewEntryKind::File => self.host.create_file(&target),
        };
        match result {
            Ok(()) => {
                self.modal = Modal::None;
                self.create_error = None;
                self.notice = Some(Notice::success(format!(
                    "Created {} \"{name}\"",
                    kind.noun()
                )));
                let changes = vec![(target.clone(), Some(target))];
                self.refresh_after_path_changes(&changes, tx);
            }
            Err(err) => {
                self.create_error = Some(format!("Could not create {}: {err}", kind.noun()));
            }
        }
    }

    fn paste_file_clipboard(&mut self, tx: &mut Tx) {
        let Some(clip) = self.file_clipboard.clone() else {
            return;
        };
        let Some(dest) = self.path_browse_dir() else {
            self.notice = Some(Notice::error("Open a folder path before pasting files"));
            tx.focus("query", false);
            return;
        };
        let mut targets: Vec<(PathBuf, PathBuf)> = Vec::new();
        let mut planned: Vec<PathBuf> = Vec::new();
        for path in &clip.paths {
            if !self.host.path_exists(path) {
                self.notice = Some(Notice::error(format!(
                    "{} no longer exists",
                    path.display()
                )));
                tx.focus("query", false);
                return;
            }
            let Some(file_name) = path.file_name() else {
                self.notice = Some(Notice::error(format!("Cannot paste {}", path.display())));
                tx.focus("query", false);
                return;
            };
            if self.host.path_is_dir(path) && path_contains(path, &dest) {
                self.notice = Some(Notice::error(format!(
                    "Cannot {} \"{}\" into itself",
                    if clip.cut { "move" } else { "copy" },
                    file_name.to_string_lossy()
                )));
                tx.focus("query", false);
                return;
            }
            if clip.cut {
                if path
                    .parent()
                    .is_some_and(|parent| crate::path_browse::same_canonical_path(parent, &dest))
                {
                    self.notice = Some(Notice::error(format!(
                        "\"{}\" is already in that folder",
                        file_name.to_string_lossy()
                    )));
                    tx.focus("query", false);
                    return;
                }
                let target = dest.join(file_name);
                if self.host.path_exists(&target)
                    || planned
                        .iter()
                        .any(|planned| crate::path_browse::same_path(planned, &target))
                {
                    self.notice = Some(Notice::error(format!(
                        "A file or folder named \"{}\" already exists in {}",
                        file_name.to_string_lossy(),
                        dest.display()
                    )));
                    tx.focus("query", false);
                    return;
                }
                planned.push(target.clone());
                targets.push((path.clone(), target));
            } else {
                let is_dir = self.host.path_is_dir(path);
                let target =
                    unique_copy_target(self.host.as_ref(), &dest, file_name, is_dir, &planned);
                planned.push(target.clone());
                targets.push((path.clone(), target));
            }
        }
        let mut changes = Vec::new();
        let mut error = None;
        for (source, target) in &targets {
            let result = if clip.cut {
                self.host.move_path(source, target)
            } else {
                self.host.copy_path(source, target)
            };
            match result {
                Ok(()) => {
                    if clip.cut {
                        changes.push((source.clone(), Some(target.clone())));
                    } else {
                        changes.push((target.clone(), Some(target.clone())));
                    }
                }
                Err(err) => {
                    error = Some(err);
                    break;
                }
            }
        }
        if let Some(err) = error {
            self.notice = Some(Notice::error(format!("Could not paste: {err}")));
            if clip.cut && !changes.is_empty() {
                let moved: Vec<PathBuf> = changes.iter().map(|(old, _)| old.clone()).collect();
                if let Some(clipboard) = self.file_clipboard.as_mut() {
                    clipboard.paths.retain(|path| {
                        !moved
                            .iter()
                            .any(|moved| crate::path_browse::same_path(path, moved))
                    });
                    if clipboard.paths.is_empty() {
                        self.file_clipboard = None;
                    }
                }
            }
            if !changes.is_empty() {
                self.refresh_after_path_changes(&changes, tx);
            } else {
                tx.focus("query", false);
            }
            return;
        }
        let count = targets.len();
        let first_name = targets
            .first()
            .and_then(|(source, target)| {
                if clip.cut {
                    source.file_name()
                } else {
                    target.file_name()
                }
            })
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "item".to_owned());
        if clip.cut {
            self.file_clipboard = None;
        }
        self.multi_selected.clear();
        self.notice = Some(Notice::success(if clip.cut {
            if count == 1 {
                format!("Moved \"{first_name}\" here")
            } else {
                format!("Moved {count} items here")
            }
        } else if count == 1 {
            format!("Pasted \"{first_name}\"")
        } else {
            format!("Pasted {count} items")
        }));
        self.refresh_after_path_changes(&changes, tx);
    }

    /// Recompute after file/folder changes (rename, create, move, paste, recycle), updating the
    /// active path query and file index in one pass.
    fn refresh_after_path_changes(&mut self, changes: &[(PathBuf, Option<PathBuf>)], tx: &mut Tx) {
        self.reset_file_preview();
        if self.settings.file_search && !changes.is_empty() {
            let roots = self.effective_file_roots();
            let options = self.effective_file_scan_options();
            let mut changed = Vec::new();
            for (old_path, new_path) in changes {
                changed.push(old_path.clone());
                if let Some(new_path) = new_path {
                    changed.push(new_path.clone());
                }
            }
            let handled = self.paths.file_index.clone().is_some_and(|cache_path| {
                self.host.apply_file_watch(FileWatchRequest {
                    generation: self.file_index_generation,
                    roots: roots.clone(),
                    options: options.clone(),
                    changed: changed.clone(),
                    cache_path,
                })
            });
            if !handled
                && crate::file_index::apply_path_changes(
                    Arc::make_mut(&mut self.files),
                    &roots,
                    &options,
                    &changed,
                )
            {
                self.save_file_index_cache();
            }
        }
        self.multi_selected.clear();
        let old_query = self.query.text.clone();
        if let Some(parsed) = crate::path_browse::parse_path_query(&old_query)
            && let Some((old_path, new_path)) = changes
                .iter()
                .find(|(old_path, _)| crate::path_browse::same_path(&parsed.path, old_path))
        {
            if let Some(new_path) = new_path {
                let text = crate::path_browse::file_query_like(&old_query, new_path);
                self.set_query_text(&text);
            } else if let Some(parent) = crate::path_browse::parent_dir(old_path) {
                let text = crate::path_browse::dir_query_like(&old_query, &parent);
                self.set_query_text(&text);
            } else {
                self.set_query_text("");
            }
            tx.scroll_to_instant("results-scroll", 0.0, 0.0);
            tx.focus("query", false);
            return;
        }
        if let Some((_, Some(new_path))) = changes.last() {
            self.pending_selection =
                Some(crate::model::FileEntry::from_path(new_path.clone()).id());
        }
        self.invalidate_snapshot();
        self.recompute(false);
        tx.focus("query", false);
    }

    /// Recompute after a single file/folder change (kept as a wrapper for rename callers).
    fn refresh_after_path_change(&mut self, old_path: &Path, new_path: Option<&Path>, tx: &mut Tx) {
        let change = (old_path.to_path_buf(), new_path.map(Path::to_path_buf));
        self.refresh_after_path_changes(&[change], tx);
    }

    pub fn handle_rename_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !matches!(self.modal, Modal::RenameFile { .. }) {
            return false;
        }
        match ev.key {
            Key::Escape => {
                self.cancel_modal(tx);
                true
            }
            Key::Enter => {
                self.confirm_rename_file(tx);
                true
            }
            _ => false,
        }
    }

    pub fn confirm_rename_file(&mut self, tx: &mut Tx) {
        let Modal::RenameFile { path, name } = self.modal.clone() else {
            return;
        };
        let new_name = match crate::path_browse::validate_entry_name(&self.rename_draft.text) {
            Ok(name) => name,
            Err(err) => {
                self.rename_error = Some(err);
                return;
            }
        };
        if new_name == name {
            self.modal = Modal::None;
            self.rename_error = None;
            self.notice = Some(Notice::info("Name unchanged"));
            tx.focus("query", false);
            return;
        }
        let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        else {
            self.rename_error = Some("Cannot rename this item".to_owned());
            return;
        };
        let new_path = parent.join(&new_name);
        let case_only = name != new_name && name.eq_ignore_ascii_case(&new_name);
        if self.host.path_exists(&new_path) && !case_only {
            self.rename_error = Some(format!(
                "A file or folder named \"{new_name}\" already exists"
            ));
            return;
        }
        match self.host.rename_path(&path, &new_path) {
            Ok(()) => {
                self.modal = Modal::None;
                self.rename_error = None;
                self.notice = Some(Notice::success(format!("Renamed to \"{new_name}\"")));
                self.refresh_after_path_change(&path, Some(&new_path), tx);
            }
            Err(err) => {
                self.rename_error = Some(format!("Could not rename: {err}"));
            }
        }
    }

    pub fn handle_move_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !matches!(self.modal, Modal::MoveFile { .. }) {
            return false;
        }
        match ev.key {
            Key::Escape => {
                self.cancel_modal(tx);
                true
            }
            Key::Enter => {
                self.confirm_move_path(tx);
                true
            }
            _ => false,
        }
    }

    pub fn confirm_move_path(&mut self, tx: &mut Tx) {
        let Modal::MoveFile { paths, name } = self.modal.clone() else {
            return;
        };
        let raw = self.move_draft.text.trim().to_owned();
        if raw.is_empty() {
            self.move_error = Some("Enter a destination folder path".to_owned());
            return;
        }
        let Some(parsed) = crate::path_browse::parse_path_query(&raw) else {
            self.move_error =
                Some("Enter an absolute folder path (for example C:\\ or ~\\Documents)".to_owned());
            return;
        };
        let dest = parsed.path;
        if !self.host.path_exists(&dest) {
            self.move_error = Some(format!("Destination folder does not exist: {raw}"));
            return;
        }
        if !self.host.path_is_dir(&dest) {
            self.move_error = Some(format!("Destination is not a folder: {raw}"));
            return;
        }
        let mut targets: Vec<(PathBuf, PathBuf)> = Vec::new();
        for path in &paths {
            if self.host.path_is_dir(path) && path_contains(path, &dest) {
                self.move_error = Some(format!(
                    "Cannot move a folder into itself: {}",
                    path.display()
                ));
                return;
            }
            let Some(file_name) = path.file_name() else {
                self.move_error = Some("Cannot move this item".to_owned());
                return;
            };
            if path
                .parent()
                .is_some_and(|parent| crate::path_browse::same_canonical_path(parent, &dest))
            {
                self.move_error = Some(format!(
                    "\"{}\" is already in that folder",
                    file_name.to_string_lossy()
                ));
                return;
            }
            let target = dest.join(file_name);
            if self.host.path_exists(&target) {
                self.move_error = Some(format!(
                    "A file or folder named \"{}\" already exists in {}",
                    file_name.to_string_lossy(),
                    dest.display()
                ));
                return;
            }
            targets.push((path.clone(), target));
        }
        let mut changes = Vec::new();
        for (path, target) in &targets {
            match self.host.move_path(path, target) {
                Ok(()) => changes.push((path.clone(), Some(target.clone()))),
                Err(err) => {
                    if changes.is_empty() {
                        self.move_error = Some(format!("Could not move: {err}"));
                    } else {
                        self.modal = Modal::None;
                        self.move_error = None;
                        self.notice = Some(Notice::error(format!(
                            "Moved {} of {} items; could not move {}: {err}",
                            changes.len(),
                            targets.len(),
                            path.display()
                        )));
                        self.refresh_after_path_changes(&changes, tx);
                    }
                    return;
                }
            }
        }
        self.modal = Modal::None;
        self.move_error = None;
        let count = changes.len();
        self.notice = Some(Notice::success(if count == 1 {
            format!("Moved \"{name}\" to {}", dest.display())
        } else {
            format!("Moved {count} items to {}", dest.display())
        }));
        self.refresh_after_path_changes(&changes, tx);
    }

    pub fn confirm_recycle_path(&mut self, tx: &mut Tx) {
        let Modal::ConfirmRecycle { paths, name } = self.modal.clone() else {
            return;
        };
        self.modal = Modal::None;
        let mut changes = Vec::new();
        let mut failures = Vec::new();
        for path in &paths {
            match self.host.recycle_path(path) {
                Ok(()) => changes.push((path.clone(), None)),
                Err(err) => failures.push(format!("{}: {err}", path.display())),
            }
        }
        if failures.is_empty() {
            let count = changes.len();
            let bin = if cfg!(target_os = "linux") {
                "Bin"
            } else {
                "Recycle Bin"
            };
            self.notice = Some(Notice::success(if count == 1 {
                format!("Moved \"{name}\" to the {bin}")
            } else {
                format!("Moved {count} items to the {bin}")
            }));
            self.refresh_after_path_changes(&changes, tx);
        } else {
            let bin = if cfg!(target_os = "linux") {
                "Bin"
            } else {
                "Recycle Bin"
            };
            self.notice = Some(Notice::error(format!(
                "Could not move \"{name}\" to the {bin}: {}",
                failures.join("; ")
            )));
            if !changes.is_empty() {
                self.refresh_after_path_changes(&changes, tx);
            } else {
                tx.focus("query", false);
            }
        }
    }

    // ---- Captured script commands -----------------------------------------------------------

    fn start_script_command(&mut self, name: String, target: LaunchTarget, tx: &mut Tx) {
        let LaunchTarget::Script {
            program,
            args,
            cwd,
            output,
            ..
        } = target
        else {
            return;
        };
        self.script_run_seq = self.script_run_seq.wrapping_add(1);
        let run_id = self.script_run_seq;
        let request = ScriptRunRequest {
            run_id,
            program: program.clone(),
            args: args.clone(),
            cwd: cwd.clone(),
        };
        match output {
            ScriptOutputMode::Toast => match self.host.run_script(request) {
                Ok(()) => {
                    self.script_toasts.insert(run_id, name);
                    self.hide(tx);
                }
                Err(err) => {
                    self.notice = Some(Notice::error(format!("Could not start script: {err}")));
                }
            },
            ScriptOutputMode::Panel => {
                self.abort_script_view();
                match self.host.run_script(request) {
                    Ok(()) => {
                        self.script_view = Some(ScriptViewState {
                            run_id,
                            name,
                            program,
                            args,
                            cwd,
                            status: ScriptRunStatus::Running,
                            cancelling: false,
                            stdout: String::new(),
                            stderr: String::new(),
                            output_truncated: false,
                        });
                        self.reset_script_scroll();
                        self.open_subview(SubView::ScriptOutput, tx);
                    }
                    Err(err) => {
                        if self.subview == Some(SubView::ScriptOutput) {
                            self.subview = None;
                            self.rebuild_entries();
                            tx.focus("query", false);
                        }
                        self.notice = Some(Notice::error(format!("Could not start script: {err}")));
                    }
                }
            }
            ScriptOutputMode::Silent => {
                let restore_previous = self.visible;
                self.hide(tx);
                let target = LaunchTarget::Script {
                    program,
                    args,
                    cwd,
                    output,
                    pattern: None,
                };
                if let Err(err) = self.host.launch(&target, restore_previous) {
                    self.reopen_with_error(format!("Could not launch: {err}"), tx);
                }
            }
        }
    }

    pub fn finish_script_run(&mut self, run_id: u64, result: ScriptRunResult, tx: &mut Tx) {
        if let Some(name) = self.script_toasts.remove(&run_id) {
            let (title, body) = script_toast_summary(&name, &result);
            self.host.show_hud(&title, &body);
            return;
        }
        let Some(view) = self.script_view.as_mut() else {
            return;
        };
        if view.run_id != run_id {
            return;
        }
        let refocus_rerun =
            self.subview == Some(SubView::ScriptOutput) && tx.focus_within("script-cancel");
        view.cancelling = false;
        view.stdout = result.stdout;
        view.stderr = result.stderr;
        view.output_truncated = result.truncated;
        view.status = if result.cancelled {
            ScriptRunStatus::Cancelled
        } else if let Some(error) = result.error {
            ScriptRunStatus::Failed(error)
        } else {
            ScriptRunStatus::Finished {
                success: result.exit_code == Some(0),
                exit_code: result.exit_code,
            }
        };
        self.animate_if_enabled(tx);
        self.invalidate_snapshot();
        if refocus_rerun {
            tx.focus_when_shown("script-rerun", true);
        }
    }

    pub fn cancel_script_view(&mut self) {
        let cancel_id = if let Some(view) = &mut self.script_view
            && view.status.is_running()
            && !view.cancelling
        {
            view.cancelling = true;
            Some(view.run_id)
        } else {
            None
        };
        if let Some(run_id) = cancel_id {
            self.host.cancel_script(run_id);
        }
    }

    pub fn rerun_script_view(&mut self, tx: &mut Tx) {
        let Some(view) = self.script_view.as_ref() else {
            return;
        };
        if view.status.is_running() {
            return;
        }
        let name = view.name.clone();
        let target = LaunchTarget::Script {
            program: view.program.clone(),
            args: view.args.clone(),
            cwd: view.cwd.clone(),
            output: ScriptOutputMode::Panel,
            pattern: None,
        };
        self.start_script_command(name, target, tx);
    }

    pub fn copy_script_output(&mut self, tx: &mut Tx) {
        let Some(view) = self.script_view.as_ref() else {
            return;
        };
        let text = combined_script_output(&view.stdout, &view.stderr);
        if text.is_empty() {
            self.notice = Some(Notice::info("Script produced no output"));
            return;
        }
        match self.host.copy_text(&text) {
            Ok(()) => self.notice = Some(Notice::success("Copied script output")),
            Err(err) => {
                if !self.open_dependency_for_error("Copy to clipboard", &err, tx) {
                    self.notice = Some(Notice::error(format!("Could not copy: {err}")));
                }
            }
        }
    }

    pub fn copy_script_command(&mut self, tx: &mut Tx) {
        let Some(view) = self.script_view.as_ref() else {
            return;
        };
        let command = crate::model::format_command_line(&view.program, &view.args);
        match self.host.copy_text(&command) {
            Ok(()) => self.notice = Some(Notice::success("Copied script command")),
            Err(err) => {
                if !self.open_dependency_for_error("Copy to clipboard", &err, tx) {
                    self.notice = Some(Notice::error(format!("Could not copy: {err}")));
                }
            }
        }
    }

    fn abort_script_view(&mut self) {
        let run_id = self
            .script_view
            .take()
            .and_then(|view| view.status.is_running().then_some(view.run_id));
        if let Some(run_id) = run_id {
            self.host.cancel_script(run_id);
        }
        self.reset_script_scroll();
    }

    /// Copy the selected palette colour hex and close with the shared HUD toast.
    pub fn copy_palette_color(&mut self, index: usize, tx: &mut Tx) {
        let colors = crate::eval::color::named_colors();
        let Some(&(_, rgba)) = colors.get(index) else {
            return;
        };
        self.palette_selected = index;
        let hex = crate::color_palette::hex_for(rgba);
        self.copy_with_hud(&hex, "Copied colour", tx);
    }

    /// Keyboard navigation inside `SubView::ColorPalette`: arrows, PageUp/PageDown, Home/End,
    /// and Space to copy the selected swatch. Enter is handled by the query submit path.
    fn handle_color_palette_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.subview != Some(SubView::ColorPalette) || ev.mods.ctrl || ev.mods.cmd || ev.mods.alt
        {
            return false;
        }
        let colors = crate::eval::color::named_colors();
        if colors.is_empty() {
            return false;
        }
        let len = colors.len();
        let current = self.palette_selected.min(len - 1);
        let columns = crate::color_palette::COLUMNS;
        let page = columns * crate::color_palette::PAGE_ROWS;
        let next = match &ev.key {
            Key::Left => current.saturating_sub(1),
            Key::Right => (current + 1).min(len - 1),
            Key::Up => current.saturating_sub(columns),
            Key::Down => (current + columns).min(len - 1),
            Key::PageUp => current.saturating_sub(page),
            Key::PageDown => (current + page).min(len - 1),
            Key::Home => 0,
            Key::End => len - 1,
            Key::Text(text) if text == " " => {
                self.copy_palette_color(current, tx);
                return true;
            }
            _ => return false,
        };
        if self.palette_selected != next {
            self.palette_selected = next;
            let (name, _) = colors[next];
            tx.scroll_into_view(format!("color-palette-{name}"));
        }
        true
    }

    pub fn copy_with_hud(&mut self, text: &str, hud_title: &str, tx: &mut Tx) {
        match self.host.copy_text(text) {
            Ok(()) => {
                self.hide(tx);
                self.host
                    .show_hud(hud_title, preview_line(text, 60).as_str());
            }
            Err(err) => {
                if !self.open_dependency_for_error("Copy to clipboard", &err, tx) {
                    self.notice = Some(Notice::error(format!("Could not copy: {err}")));
                }
            }
        }
    }

    fn copy_clipboard_item(&mut self, id: &str, text: &str, hud_title: &str, tx: &mut Tx) {
        if self.clipboard_is_image(id) {
            let _ = self.copy_clipboard_image(id, tx);
            return;
        }
        if let Some(files) = self.clipboard_files(id) {
            self.copy_clipboard_files(id, &files, hud_title, tx);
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
                if !self.open_dependency_for_error("Clipboard", &err, tx) {
                    self.notice = Some(Notice::error(format!("Could not copy: {err}")));
                }
            }
        }
    }

    fn paste_clipboard_item(&mut self, id: &str, text: &str, cursor_left: usize, tx: &mut Tx) {
        if self.clipboard_is_image(id) {
            self.paste_clipboard_image(id, tx);
            return;
        }
        if let Some(files) = self.clipboard_files(id) {
            self.paste_clipboard_files(id, &files, tx);
            return;
        }
        match self.host.copy_text(text) {
            Ok(()) => {
                self.clipboard.promote(id, self.now);
                self.host.clipboard_command(ClipboardCommand::Persist);
                self.invalidate_snapshot();
                let restore_previous = self.visible;
                self.hide(tx);
                match self.host.paste_text(text, cursor_left, restore_previous) {
                    Ok(()) => self
                        .host
                        .show_hud("Pasted", preview_line(text, 60).as_str()),
                    Err(err) => {
                        // The item is already on the clipboard; never type into the wrong window.
                        self.host.show_hud("Copied - couldn't paste here", &err);
                    }
                }
            }
            Err(err) => {
                if !self.open_dependency_for_error("Clipboard", &err, tx) {
                    self.notice = Some(Notice::error(format!("Could not copy: {err}")));
                }
            }
        }
    }

    fn paste_next_stack(&mut self, tx: &mut Tx) {
        let Some(text) = crate::paste_stack::next(&self.local.paste_stack).map(str::to_owned)
        else {
            self.notice = Some(Notice::info("Paste stack is empty"));
            self.invalidate_snapshot();
            self.recompute(false);
            tx.focus("query", false);
            return;
        };
        self.paste_stack_text(text, tx);
    }

    fn paste_stack_text(&mut self, text: String, tx: &mut Tx) {
        match self.host.copy_text(&text) {
            Ok(()) => {
                crate::paste_stack::remove(&mut self.local.paste_stack, &text);
                self.persist_local();
                self.invalidate_snapshot();
                let restore_previous = self.visible;
                self.hide(tx);
                match self.host.paste_text(&text, 0, restore_previous) {
                    Ok(()) => self
                        .host
                        .show_hud("Pasted from stack", &crate::paste_stack::preview(&text, 60)),
                    Err(err) => {
                        self.host.show_hud("Copied - couldn't paste here", &err);
                    }
                }
            }
            Err(err) => {
                if !self.open_dependency_for_error("Clipboard", &err, tx) {
                    self.notice = Some(Notice::error(format!("Could not copy: {err}")));
                }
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

    fn clipboard_files(&self, id: &str) -> Option<Vec<PathBuf>> {
        let data = self.clipboard.read();
        let clip = data
            .entries
            .iter()
            .find(|clip| clip.id == id && clip.is_files())?;
        if clip.files.is_empty() {
            return None;
        }
        Some(clip.files.iter().map(PathBuf::from).collect())
    }

    fn files_hud_label(files: &[PathBuf], copied: bool) -> String {
        let noun = if files.len() == 1 { "file" } else { "files" };
        if copied {
            format!("Copied {noun}")
        } else {
            format!("Pasted {noun}")
        }
    }

    fn files_hud_body(files: &[PathBuf]) -> String {
        let first = files
            .first()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        if files.len() > 1 {
            format!("{first} +{} more", files.len() - 1)
        } else {
            first
        }
    }

    fn copy_clipboard_files(&mut self, id: &str, files: &[PathBuf], hud_title: &str, tx: &mut Tx) {
        match self.host.copy_files(files) {
            Ok(()) => {
                self.clipboard.promote(id, self.now);
                self.host.clipboard_command(ClipboardCommand::Persist);
                self.invalidate_snapshot();
                self.hide(tx);
                let title = if hud_title == "Copied" {
                    Self::files_hud_label(files, true)
                } else {
                    hud_title.to_owned()
                };
                self.host.show_hud(&title, &Self::files_hud_body(files));
            }
            Err(err) => {
                if !self.open_dependency_for_error("Clipboard", &err, tx) {
                    self.notice = Some(Notice::error(format!("Could not copy files: {err}")));
                }
            }
        }
    }

    fn paste_clipboard_files(&mut self, id: &str, files: &[PathBuf], tx: &mut Tx) {
        match self.host.copy_files(files) {
            Ok(()) => {
                self.clipboard.promote(id, self.now);
                self.host.clipboard_command(ClipboardCommand::Persist);
                self.invalidate_snapshot();
                let restore_previous = self.visible;
                self.hide(tx);
                match self.host.paste_text("", 0, restore_previous) {
                    Ok(()) => {
                        self.host.show_hud(
                            &Self::files_hud_label(files, false),
                            &Self::files_hud_body(files),
                        );
                    }
                    Err(err) => self
                        .host
                        .show_hud("Copied files - couldn't paste here", &err),
                }
            }
            Err(err) => {
                if !self.open_dependency_for_error("Clipboard", &err, tx) {
                    self.notice = Some(Notice::error(format!("Could not copy files: {err}")));
                }
            }
        }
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
                if !self.open_dependency_for_error("Clipboard", &err, tx) {
                    self.notice = Some(Notice::error(format!("Could not copy image: {err}")));
                }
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
                let restore_previous = self.visible;
                self.hide(tx);
                match self.host.paste_text("", 0, restore_previous) {
                    Ok(()) => self.host.show_hud("Pasted", "Image"),
                    Err(err) => self
                        .host
                        .show_hud("Copied image - couldn't paste here", &err),
                }
            }
            Err(err) => {
                if !self.open_dependency_for_error("Clipboard", &err, tx) {
                    self.notice = Some(Notice::error(format!("Could not copy image: {err}")));
                }
            }
        }
    }

    /// Named argument values for a parameterised snippet from the current query.
    /// Returns `None` when the snippet has a pattern but the query does not yet supply every
    /// argument, so callers route into the argument flow instead of pasting placeholders.
    fn snippet_args_complete(&self, snippet_id: &str) -> Option<Vec<(String, String)>> {
        let Some(snippet) = self
            .catalog
            .snippets
            .iter()
            .find(|snippet| snippet.id == snippet_id)
        else {
            return Some(Vec::new());
        };
        let Some(pattern_str) = snippet_invocation_pattern(snippet) else {
            return Some(Vec::new());
        };
        let pattern = crate::quicklink::parse_pattern(pattern_str).ok()?;
        if !pattern.has_arguments() {
            return Some(Vec::new());
        }
        let input = crate::quicklink::parse_input_with(&pattern, &self.query.text)?;
        if !input.is_complete() {
            return None;
        }
        Some(pattern.placeholders.into_iter().zip(input.values).collect())
    }

    fn expand_snippet(&self, text: &str, args: &[(String, String)]) -> (String, usize) {
        let (date, time) = local_date_time();
        let clipboard_text = self
            .clipboard
            .read()
            .entries
            .iter()
            .find(|c| !c.is_image() && !c.is_files())
            .map(|c| c.text.clone())
            .unwrap_or_default();
        let ctx = crate::snippets::SnippetContext {
            date,
            time,
            clipboard: clipboard_text,
            args: args.to_vec(),
        };
        crate::snippets::expand_snippet(text, &ctx)
    }

    // ---- Workflows -------------------------------------------------------------------------

    /// Run a fixed-vocabulary workflow in order, hiding the overlay first. The first launch
    /// restores the previous foreground window; later launches keep the new focus. A `wait` step
    /// sleeps briefly (capped at 5 seconds by config validation) to let apps settle.
    fn run_workflow(&mut self, name: String, workflow: crate::model::Workflow, tx: &mut Tx) {
        use crate::model::{WorkflowOnError, WorkflowStep};
        let restore_previous = self.visible;
        self.hide(tx);
        let mut first_launch = true;
        let mut failures: Vec<String> = Vec::new();
        for (index, step) in workflow.steps.iter().enumerate() {
            let step_number = index + 1;
            let result: Result<(), String> = match step {
                WorkflowStep::Wait { ms } => {
                    if *ms > 0 {
                        std::thread::sleep(std::time::Duration::from_millis(*ms));
                    }
                    Ok(())
                }
                WorkflowStep::App { path, args } => {
                    let target = LaunchTarget::App {
                        path: path.clone(),
                        args: args.clone(),
                    };
                    let restore = restore_previous && first_launch;
                    first_launch = false;
                    self.host.launch(&target, restore)
                }
                WorkflowStep::Url(url) => {
                    let target = LaunchTarget::Url(url.clone());
                    let restore = restore_previous && first_launch;
                    first_launch = false;
                    self.host.launch(&target, restore)
                }
                WorkflowStep::Script { program, args, cwd } => {
                    let target = LaunchTarget::Script {
                        program: program.clone(),
                        args: args.clone(),
                        cwd: cwd.clone(),
                        output: ScriptOutputMode::Silent,
                        pattern: None,
                    };
                    let restore = restore_previous && first_launch;
                    first_launch = false;
                    self.host.launch(&target, restore)
                }
                WorkflowStep::Snap(action) => self.host.run_system_action(*action).map(|_| ()),
                WorkflowStep::Timer {
                    duration_secs,
                    label,
                } => {
                    self.refresh_clock();
                    let now = self.now;
                    if self
                        .timers
                        .start_countdown(label.clone(), *duration_secs, now)
                        .is_some()
                    {
                        self.sync_timer_worker();
                        self.persist_timers();
                        Ok(())
                    } else {
                        Err(format!(
                            "Timers are limited to {} active timers",
                            crate::timers::MAX_TIMERS
                        ))
                    }
                }
            };
            if let Err(err) = result {
                let message = format!("step {step_number} ({}): {err}", step.summary());
                if workflow.on_error == WorkflowOnError::Stop {
                    self.reopen_with_error(format!("Workflow “{name}” stopped at {message}"), tx);
                    return;
                }
                failures.push(message);
            }
        }
        if !failures.is_empty() {
            let summary = if failures.len() == 1 {
                failures[0].clone()
            } else {
                format!("{} (and {} more)", failures[0], failures.len() - 1)
            };
            self.reopen_with_error(
                format!("Workflow “{name}” finished with errors: {summary}"),
                tx,
            );
        }
    }

    fn run_builtin(&mut self, action: BuiltinAction, tx: &mut Tx) {
        match action {
            BuiltinAction::ToggleClipboard => self.toggle_clipboard(tx),
            BuiltinAction::ClearClipboard => self.open_clear_modal(tx),
            BuiltinAction::PasteStackNext => self.paste_next_stack(tx),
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
            BuiltinAction::OpenSettings => {
                self.open_settings_window(Some(SettingsTab::General), tx)
            }
            BuiltinAction::OpenAppearance => self.open_appearance(tx),
            BuiltinAction::OpenHotkeys => self.open_hotkeys(tx),
            BuiltinAction::OpenPlugins => self.open_plugins(tx),
            BuiltinAction::OpenGuide => self.open_guide(tx),
            BuiltinAction::OpenPatchNotes => self.open_patch_notes(tx),
            BuiltinAction::CheckForUpdates => self.check_for_updates(tx),
            BuiltinAction::PublicIp => self.apply_query_prefix("my ip", tx),
            BuiltinAction::Timer => self.apply_query_prefix("timer ", tx),
            BuiltinAction::Stopwatch => {
                self.run_timer_action(crate::timers::TimerAction::StartStopwatch, tx)
            }
            BuiltinAction::Pomodoro => self.run_timer_action(
                crate::timers::TimerAction::StartPomodoro {
                    focus_secs: 25 * 60,
                    break_secs: 5 * 60,
                },
                tx,
            ),
            BuiltinAction::Brightness => self.apply_query_prefix("brightness", tx),
            BuiltinAction::AudioOutputs => self.apply_query_prefix("output devices", tx),
            BuiltinAction::AudioInputs => self.apply_query_prefix("input devices", tx),
            BuiltinAction::Volume => self.apply_query_prefix("volume", tx),
            BuiltinAction::NowPlaying => self.apply_query_prefix("now playing", tx),
            BuiltinAction::MediaPlayPause => {
                self.run_media_action(crate::media::MediaAction::TogglePlayPause, tx)
            }
            BuiltinAction::MediaNext => self.run_media_action(crate::media::MediaAction::Next, tx),
            BuiltinAction::MediaPrevious => {
                self.run_media_action(crate::media::MediaAction::Previous, tx)
            }
            BuiltinAction::ScreenOcr => self.start_screen_ocr(tx),
            BuiltinAction::ColorPicker => self.start_color_pick(tx),
            BuiltinAction::ColorPalette => self.open_subview(SubView::ColorPalette, tx),
            BuiltinAction::ReloadCatalog => self.reload_catalog(tx),
            BuiltinAction::SwitchScope(scope) => {
                self.query = TextEdit::new("");
                self.live_intent_active = false;
                self.query.focused = true;
                self.set_scope(scope, tx);
            }
            BuiltinAction::System(sys) => {
                if sys.destructive() {
                    self.modal = Modal::ConfirmSystem(sys);
                    self.panel_open = false;
                    self.notice = None;
                    tx.focus_when_shown("modal-system-confirm", true);
                } else {
                    self.execute_system_action(sys, tx);
                }
            }
            BuiltinAction::Quit => {
                if self.timers.active_count() > 0 {
                    self.persist_timers();
                }
                self.quit_application();
            }
        }
    }

    /// Refresh state that `hide()` cleared when an in-session flow (capture cancel/error, launch
    /// error, etc.) reopens the overlay without going through `prepare_for_open`.
    fn restore_windows_after_reopen(&mut self) {
        self.windows = self.host.list_windows();
        self.refresh_runtime_counts();
        self.invalidate_snapshot();
        self.sync_timer_worker();
        self.maybe_schedule_live_eval();
        self.recompute(false);
    }

    fn reopen_with_notice(&mut self, notice: Notice, tx: &mut Tx) {
        let was_visible = self.visible;
        self.visible = true;
        self.entered = true;
        self.visible_signal.store(true, Ordering::Release);
        if !was_visible {
            self.activate_aero_backdrop(tx);
        }
        self.notice = Some(notice);
        self.host.set_visible(true, tx);
        self.restore_windows_after_reopen();
        self.refresh_panel_actions();
    }

    fn reopen_with_error(&mut self, message: String, tx: &mut Tx) {
        self.reopen_with_notice(Notice::error(message), tx);
    }

    fn record_usage(&mut self, id: &str) {
        self.refresh_clock();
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
            eprintln!("runecall: usage: {err}");
        }
    }

    fn persist_local(&self) {
        if let Err(err) = self.persist_local_checked() {
            eprintln!("runecall: local state: {err}");
        }
    }

    fn persist_local_checked(&self) -> Result<(), String> {
        if !self.local_writable {
            return Ok(());
        }
        let Some(path) = &self.paths.state else {
            return Err("Local state path is unavailable".to_owned());
        };
        crate::prefs::save_file(path, &self.local)
    }

    pub fn quit_application(&mut self) {
        self.flush_settings_window_placement();
        self.settings_suppress_launcher_return = true;
        self.host.quit();
    }

    // ---- Sub-views ---------------------------------------------------------------------------

    pub fn set_settings_tab(&mut self, tab: SettingsTab) {
        let entering_applications = tab == SettingsTab::Applications && self.settings_tab != tab;
        let entering_appearance = tab == SettingsTab::Appearance && self.settings_tab != tab;
        let entering_plugins = tab == SettingsTab::Plugins && self.settings_tab != tab;
        self.settings_tab = tab;
        if entering_appearance {
            self.sync_appearance_drafts();
        }
        if entering_plugins {
            self.refresh_plugin_settings_drafts();
        } else if tab != SettingsTab::Plugins {
            self.marketplace_confirm_install = None;
            self.hovered_plugin_expand = None;
        }
        if matches!(tab, SettingsTab::Files | SettingsTab::Diagnostics) {
            self.refresh_system_drives();
        }
        if tab == SettingsTab::General {
            self.startup_enabled = self.host.startup_enabled();
        }
        self.recording_hotkey = None;
        self.settings_notice = None;
        self.reset_settings_scroll();
        if tab == SettingsTab::Applications {
            if entering_applications {
                self.icon_failed.clear();
            }
            self.refresh_applications_visible();
            self.sync_applications_icons();
        }
    }

    /// Ctrl+Tab / Ctrl+Shift+Tab from anywhere in Settings: cycle the sidebar sections,
    /// wrapping around. Each section focuses its first control.
    pub fn cycle_settings_tab(&mut self, backwards: bool, tx: &mut Tx) {
        let tabs = SettingsTab::ALL;
        let current = tabs
            .iter()
            .position(|tab| *tab == self.settings_tab)
            .unwrap_or(0);
        let next = if backwards {
            (current + tabs.len() - 1) % tabs.len()
        } else {
            (current + 1) % tabs.len()
        };
        self.recording_hotkey = None;
        self.settings_notice = None;
        let tab = tabs[next];
        self.set_settings_tab(tab);
        self.ensure_marketplace_loaded(tx);
        tx.scroll_to_instant("settings-scroll", 0.0, 0.0);
        let key = self.settings_initial_focus_key();
        self.settings_pending_focus = Some(key.clone());
        tx.focus_when_shown(key, true);
    }

    /// Move sidebar selection with Up/Down, keeping focus on the sidebar item.
    fn step_settings_sidebar_tab(&mut self, backwards: bool, tx: &mut Tx) {
        let tabs = SettingsTab::ALL;
        let current = tabs
            .iter()
            .position(|tab| *tab == self.settings_tab)
            .unwrap_or(0);
        let next = if backwards {
            (current + tabs.len() - 1) % tabs.len()
        } else {
            (current + 1) % tabs.len()
        };
        let tab = tabs[next];
        self.recording_hotkey = None;
        self.settings_notice = None;
        self.set_settings_tab(tab);
        self.ensure_marketplace_loaded(tx);
        tx.scroll_to_instant("settings-scroll", 0.0, 0.0);
        self.settings_pending_focus = None;
        tx.focus(format!("settings-tab-{}", tab.key()), true);
    }

    fn compute_applications_visible(&self) -> Vec<usize> {
        let query = self.applications_filter.text.trim().to_ascii_lowercase();
        let tokens: Vec<&str> = query.split_whitespace().collect();
        let mut indices: Vec<usize> = self
            .catalog
            .apps
            .iter()
            .enumerate()
            .filter_map(|(index, app)| {
                if tokens.is_empty() {
                    return Some(index);
                }
                let alias = self.local.alias_for(&app.id).unwrap_or("");
                tokens
                    .iter()
                    .all(|token| {
                        contains_ascii_case_insensitive(&app.name, token)
                            || contains_ascii_case_insensitive(alias, token)
                            || app
                                .keywords
                                .iter()
                                .any(|keyword| contains_ascii_case_insensitive(keyword, token))
                    })
                    .then_some(index)
            })
            .collect();
        indices.sort_by(|left, right| {
            let a = &self.catalog.apps[*left];
            let b = &self.catalog.apps[*right];
            cmp_ascii_case_insensitive(&a.name, &b.name).then_with(|| a.id.cmp(&b.id))
        });
        indices
    }

    /// Recompute the cached filtered/sorted Applications index list.
    pub fn refresh_applications_visible(&mut self) {
        self.applications_visible = self.compute_applications_visible();
    }

    #[cfg(debug_assertions)]
    pub fn debug_assert_applications_cache_current(&self) {
        debug_assert_eq!(
            self.applications_visible,
            self.compute_applications_visible(),
            "applications_visible cache is stale; refresh it from the mutating path"
        );
    }

    /// Cached installed apps matching the Applications search, sorted case-insensitively by name.
    pub fn applications_visible_indices(&self) -> &[usize] {
        &self.applications_visible
    }

    pub fn applications_filter_changed(&mut self) {
        self.refresh_applications_visible();
        self.sync_applications_icons();
    }

    pub fn sync_applications_icons(&mut self) {
        if !self.settings_window_open || self.settings_tab != SettingsTab::Applications {
            return;
        }
        let mut requests = Vec::new();
        for position in 0..self.applications_visible.len() {
            let Some(&index) = self.applications_visible.get(position) else {
                continue;
            };
            let Some(app) = self.catalog.apps.get(index) else {
                continue;
            };
            if self.icons.contains_key(&app.id)
                || self.icon_pending.contains(&app.id)
                || self.icon_failed.contains(&app.id)
            {
                continue;
            }
            let Some(request) = self.app_icon_request(app) else {
                continue;
            };
            self.icon_pending.insert(request.key.clone());
            requests.push(request);
        }
        if !requests.is_empty() {
            self.host.refresh_icons(requests);
        }
    }

    pub fn set_app_enabled(&mut self, id: &str, enabled: bool, _tx: &mut Tx) {
        let Some(name) = self
            .catalog
            .apps
            .iter()
            .find(|app| app.id == id)
            .map(|app| app.name.clone())
        else {
            return;
        };
        let currently_enabled = !self.local.is_hidden(id);
        if currently_enabled == enabled {
            return;
        }
        if enabled {
            self.local.hidden.retain(|hidden| hidden != id);
        } else {
            if !self.local.is_hidden(id) {
                self.local.hidden.push(id.to_owned());
            }
            self.local.pinned.retain(|pinned| pinned != id);
            self.clipboard.set_pinned(&self.local.pinned);
        }
        self.persist_local();
        self.invalidate_snapshot();
        self.recompute(false);
        self.settings_notice = Some(if enabled {
            Notice::success(format!("{name} is shown in Runecall search"))
        } else {
            Notice::info(format!("{name} is hidden from Runecall search"))
        });
    }

    pub fn open_alias_modal(&mut self, id: String, label: String, tx: &mut Tx) {
        self.open_alias_modal_with_opener(id, label, None, tx);
    }

    pub fn open_alias_modal_with_opener(
        &mut self,
        id: String,
        label: String,
        opener_key: Option<String>,
        tx: &mut Tx,
    ) {
        let existing = self.local.alias_for(&id).unwrap_or("").to_owned();
        self.alias_draft = TextEdit::new(existing);
        self.alias_draft.focused = true;
        self.alias_opener_key = opener_key;
        self.panel_open = false;
        self.modal_in_settings = self.in_settings_window(tx);
        self.modal = Modal::SetAlias { id, label };
        self.set_notice_for_tx(None, tx);
        tx.focus_when_shown("alias-input", false);
    }

    pub fn open_view_keyword_modal(
        &mut self,
        scope: Scope,
        opener_key: Option<String>,
        tx: &mut Tx,
    ) {
        let current = crate::model::view_keyword_for(scope, &self.local.view_keywords);
        self.view_keyword_draft = TextEdit::new(current);
        self.view_keyword_draft.focused = true;
        self.view_keyword_error = None;
        self.alias_opener_key = opener_key;
        self.panel_open = false;
        self.modal_in_settings = self.in_settings_window(tx);
        self.modal = Modal::SetViewKeyword { scope };
        self.set_notice_for_tx(None, tx);
        tx.focus_when_shown("view-keyword-input", false);
    }

    pub(crate) fn settings_initial_focus_key(&self) -> String {
        match self.settings_tab {
            SettingsTab::General => "toggle-startup".to_owned(),
            SettingsTab::Appearance => format!(
                "appearance-theme-{}",
                crate::theme::ThemePreset::from_key(&self.settings.theme).key()
            ),
            SettingsTab::Hotkeys => "hotkey-main-record".to_owned(),
            SettingsTab::Evaluation => "eval-opt-highlight".to_owned(),
            SettingsTab::Applications => "applications-search".to_owned(),
            SettingsTab::Files => "toggle-file-search".to_owned(),
            SettingsTab::Commands => "lib-add-cmd".to_owned(),
            SettingsTab::Plugins => "settings-plugin-subtab-installed".to_owned(),
            SettingsTab::Guide => format!(
                "guide-alias-{}",
                crate::model::view_keyword_for(Scope::Clipboard, &self.local.view_keywords)
            ),
            SettingsTab::Aliases => {
                if !self.managed_aliases().is_empty() {
                    "alias-edit-0".to_owned()
                } else if let Some((_, _, pinned, _)) = self.managed_items().first() {
                    if *pinned {
                        "manage-unpin-0".to_owned()
                    } else {
                        "manage-unhide-0".to_owned()
                    }
                } else {
                    "settings-tab-aliases".to_owned()
                }
            }
            SettingsTab::Diagnostics => "settings-open-folder".to_owned(),
        }
    }

    /// Sidebar keyboard navigation: Up/Down move between sections, Right enters the active
    /// section body, and Left returns to the sidebar from the active section's first control.
    pub fn handle_settings_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !self.settings_window_open || self.modal.is_open() {
            return false;
        }
        if ev.mods.ctrl || ev.mods.cmd || ev.mods.alt {
            return false;
        }
        let focused = tx.focused().map(str::to_owned);
        let initial_key = self.settings_initial_focus_key();
        let left_can_leave_body = !matches!(
            self.settings_tab,
            SettingsTab::Appearance | SettingsTab::Applications
        ) && focused
            .as_deref()
            .is_some_and(|key| key == initial_key && !key.ends_with("-input"));
        if ev.key == Key::Left && !ev.mods.shift && left_can_leave_body {
            let key = format!("settings-tab-{}", self.settings_tab.key());
            self.settings_pending_focus = None;
            tx.focus(key, true);
            return true;
        }
        if let Some(key) = focused.as_deref()
            && key.starts_with("settings-tab-")
        {
            if let Some(tab) = SettingsTab::ALL
                .into_iter()
                .find(|tab| format!("settings-tab-{}", tab.key()) == key)
                && tab != self.settings_tab
            {
                self.set_settings_tab(tab);
                self.ensure_marketplace_loaded(tx);
                tx.scroll_to_instant("settings-scroll", 0.0, 0.0);
            }
            match ev.key {
                Key::Up if !ev.mods.shift => {
                    self.step_settings_sidebar_tab(true, tx);
                    return true;
                }
                Key::Down if !ev.mods.shift => {
                    self.step_settings_sidebar_tab(false, tx);
                    return true;
                }
                Key::Right if !ev.mods.shift => {
                    let key = self.settings_initial_focus_key();
                    self.settings_pending_focus = None;
                    tx.focus(key, true);
                    return true;
                }
                _ => return false,
            }
        }
        if ev.mods.shift && ev.key == Key::Tab && focused.as_deref() == Some("settings-window-root")
        {
            let key = format!("settings-tab-{}", self.settings_tab.key());
            tx.focus(key, true);
            return true;
        }
        false
    }

    /// App-level key handling for the standalone Settings window (and the headless test runtime
    /// that renders the same view).
    pub fn handle_settings_window_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !self.settings_window_open {
            return false;
        }
        if self.recording_hotkey.is_some() {
            return self.handle_hotkey_record_key(ev, tx);
        }
        if self.handle_patch_notes_key(ev, tx) {
            return true;
        }
        if self.modal.is_open() && self.modal_owned_by_settings() {
            if ev.key == Key::Escape {
                self.cancel_modal(tx);
                return true;
            }
            return false;
        }
        if ctrl_tab_shortcut(ev) {
            self.cycle_settings_tab(ev.mods.shift, tx);
            return true;
        }
        if ev.key == Key::Escape {
            self.handle_settings_escape(tx);
            return true;
        }
        false
    }

    pub fn handle_settings_escape(&mut self, tx: &mut Tx) {
        if self.lib_mode != LibAddMode::None {
            self.set_lib_mode(LibAddMode::None, tx);
        } else {
            self.close_settings_window(tx);
        }
    }

    pub fn settings_window_closed(&mut self) {
        self.flush_settings_window_placement();
        self.settings_window_open = false;
        self.settings_scroll_pending_top = false;
        self.recording_hotkey = None;
        self.applications_filter = TextEdit::new("");
        self.refresh_applications_visible();
        self.lib_mode = LibAddMode::None;
        self.lib_name = TextEdit::new("");
        self.lib_target = TextEdit::new("");
        self.lib_extra = TextEdit::new("");
        self.backup_draft = TextEdit::new("");
        self.backup_error = None;
        self.settings_pending_focus = None;
        self.settings_focus_request = None;
        if self.modal_owned_by_settings() {
            self.modal = Modal::None;
        }
        self.modal_in_settings = false;
        self.settings_notice = None;
    }

    pub fn settings_window_open_failed(&mut self, reason: &str, tx: &mut Tx) {
        self.settings_window_closed();
        if !self.visible {
            self.show(tx);
        }
        self.notice = Some(Notice::error(format!(
            "Could not open Settings window: {reason}"
        )));
    }

    fn next_settings_window_placement(
        &self,
        placement: rune::WindowPlacement,
    ) -> Option<crate::model::SavedWindowPlacement> {
        if placement.minimized {
            return None;
        }
        let scale = if placement.scale.is_finite() && placement.scale > 0.0 {
            placement.scale
        } else {
            1.0
        };
        let previous = self.local.settings_window_placement;
        let (normal_position, normal_content_size, outer_size) = if placement.maximized {
            match placement.restore {
                Some((position, content_size)) => {
                    let outer_size = previous.and_then(|prev| {
                        let prev_scale = if prev.scale.is_finite() && prev.scale > 0.0 {
                            prev.scale
                        } else {
                            1.0
                        };
                        let prev_outer = prev.outer_size?;
                        if (prev_scale - scale).abs() <= 0.001 && prev.content_size == content_size
                        {
                            Some(prev_outer)
                        } else {
                            let border_w = ((prev_outer.0 as f32 - prev.content_size.0 as f32)
                                / prev_scale as f32)
                                .max(0.0);
                            let border_h = ((prev_outer.1 as f32 - prev.content_size.1 as f32)
                                / prev_scale as f32)
                                .max(0.0);
                            Some((
                                ((content_size.0 as f32 / scale as f32 + border_w) * scale as f32)
                                    .round()
                                    .max(1.0) as u32,
                                ((content_size.1 as f32 / scale as f32 + border_h) * scale as f32)
                                    .round()
                                    .max(1.0) as u32,
                            ))
                        }
                    });
                    (position, content_size, outer_size)
                }
                None => {
                    if let Some(prev) = previous {
                        let saved = crate::model::SavedWindowPlacement {
                            maximized: true,
                            restore: placement.restore.or(prev.restore),
                            ..prev
                        };
                        return (Some(prev) != Some(saved)).then_some(saved);
                    }
                    (placement.position, placement.content_size, None)
                }
            }
        } else {
            let outer_size = self
                .settings_window
                .as_ref()
                .and_then(|handle| handle.outer_size())
                .map(|(width, height)| {
                    (
                        (width * scale as f32).round().max(1.0) as u32,
                        (height * scale as f32).round().max(1.0) as u32,
                    )
                });
            (placement.position, placement.content_size, outer_size)
        };
        let saved = crate::model::SavedWindowPlacement {
            position: normal_position,
            content_size: normal_content_size,
            outer_size,
            scale: placement.scale,
            maximized: placement.maximized,
            restore: placement.restore,
        };
        (previous != Some(saved)).then_some(saved)
    }

    #[cfg(test)]
    pub fn record_settings_window_placement(&mut self, placement: rune::WindowPlacement) {
        let Some(saved) = self.next_settings_window_placement(placement) else {
            return;
        };
        self.local.settings_window_placement = Some(saved);
        self.settings_placement_dirty = false;
        self.settings_placement_since = None;
        self.persist_local();
    }

    /// Update in-memory placement while dragging/resizing; disk persistence is debounced.
    pub fn stage_settings_window_placement(&mut self, placement: rune::WindowPlacement) -> bool {
        let Some(saved) = self.next_settings_window_placement(placement) else {
            return false;
        };
        self.local.settings_window_placement = Some(saved);
        self.settings_placement_dirty = true;
        self.settings_placement_since = Some(std::time::Instant::now());
        true
    }

    pub fn flush_settings_window_placement(&mut self) {
        if !self.settings_placement_dirty {
            return;
        }
        self.settings_placement_dirty = false;
        self.settings_placement_since = None;
        self.persist_local();
    }

    pub fn poll_settings_window(&mut self, tx: &mut Tx) {
        if self.settings_placement_dirty
            && self
                .settings_placement_since
                .is_some_and(|since| since.elapsed() >= std::time::Duration::from_millis(350))
        {
            self.flush_settings_window_placement();
        }
        if self.settings_window_open && self.settings_scroll_pending_top {
            self.settings_scroll_pending_top = false;
            tx.scroll_to_instant("settings-scroll", 0.0, 0.0);
        }
        if self.settings_window_open
            && let Some(key) = self.settings_focus_request.take()
        {
            tx.focus_when_shown(key, true);
        }
    }

    fn modal_owned_by_settings(&self) -> bool {
        self.modal_in_settings
            && matches!(
                self.modal,
                Modal::SetAlias { .. }
                    | Modal::SetViewKeyword { .. }
                    | Modal::Backup { .. }
                    | Modal::ConfirmImportBackup { .. }
                    | Modal::PatchNotes
                    | Modal::ClearClipboard
            )
    }

    /// Settings-owned modals and the onboarding walkthrough survive the launcher hiding so the
    /// next summon resumes them where they left off.
    fn modal_preserved_across_hide(&self) -> bool {
        self.modal_owned_by_settings() || matches!(self.modal, Modal::Onboarding)
    }

    pub(crate) fn render_settings_modal(&self) -> bool {
        self.modal.is_open() && self.modal_owned_by_settings()
    }

    pub(crate) fn render_launcher_modal(&self) -> bool {
        self.modal.is_open() && !self.modal_owned_by_settings()
    }

    /// Route a shared action's notice to the active Settings or launcher window.
    fn set_notice_for_tx(&mut self, notice: Option<Notice>, tx: &Tx) {
        if self.in_settings_window(tx) {
            self.settings_notice = notice;
        } else {
            self.notice = notice;
        }
    }

    /// Route a tx-less shared action to Settings when the launcher is hidden behind it.
    fn set_context_notice(&mut self, notice: Notice) {
        if self.settings_window_open && !self.visible {
            self.settings_notice = Some(notice);
        } else {
            self.notice = Some(notice);
        }
    }

    pub fn in_settings_window(&self, tx: &Tx) -> bool {
        tx.window_key() == Some(crate::settings_window::KEY)
            || (self.settings_window_open && !self.visible)
    }

    pub fn open_settings_window(&mut self, tab: Option<SettingsTab>, tx: &mut Tx) {
        let already_open = self.settings_window_open;
        self.settings_suppress_launcher_return = false;
        // Keep already decoded launcher icons across the hide so Applications can paint them
        // immediately and avoid re-extracting icons the launcher just loaded.
        let preserved_icons = if self.visible {
            Some((
                std::mem::take(&mut self.icons),
                std::mem::take(&mut self.icon_order),
                std::mem::take(&mut self.icon_pending),
            ))
        } else {
            None
        };
        if self.visible {
            self.hide(tx);
        }
        if let Some((icons, icon_order, icon_pending)) = preserved_icons {
            self.icons = icons;
            self.icon_order = icon_order;
            self.icon_pending = icon_pending;
        }
        if !already_open {
            self.icon_failed.clear();
            self.recording_hotkey = None;
            self.settings_notice = None;
        }
        let previous_tab = self.settings_tab;
        if let Some(tab) = tab {
            self.settings_tab = tab;
        }
        let tab_changed = self.settings_tab != previous_tab;
        if (!already_open || tab_changed)
            && matches!(
                self.settings_tab,
                SettingsTab::Files | SettingsTab::Diagnostics
            )
        {
            self.refresh_system_drives();
        }
        if self.settings_tab == SettingsTab::General {
            self.startup_enabled = self.host.startup_enabled();
        }
        if !already_open || tab_changed {
            self.reset_settings_scroll();
            self.settings_scroll_pending_top = true;
            self.settings_focus_request = None;
            tx.scroll_to_instant("settings-scroll", 0.0, 0.0);
        }
        if self.settings_tab == SettingsTab::Appearance && (!already_open || tab_changed) {
            self.sync_appearance_drafts();
        }
        if self.settings_tab == SettingsTab::Plugins && (!already_open || tab_changed) {
            self.refresh_plugin_settings_drafts();
            if self.plugin_settings_subtab == crate::model::PluginSettingsSubTab::Marketplace {
                self.ensure_marketplace_loaded(tx);
            }
        }
        let key = self.settings_initial_focus_key();
        self.settings_pending_focus = if already_open && !tab_changed {
            None
        } else {
            Some(key)
        };
        self.settings_window_open = true;
        if self.settings_tab == SettingsTab::Applications {
            self.refresh_applications_visible();
        }
        self.sync_applications_icons();
        if let Some(handle) = self.settings_window.clone() {
            if !already_open {
                self.place_settings_on_launcher_monitor(&handle);
            }
            if already_open {
                handle.focus();
            } else {
                handle.open();
            }
        } else if let Some(key) = self.settings_pending_focus.take() {
            tx.focus_when_shown(key, true);
        }
    }

    fn place_settings_on_launcher_monitor(&mut self, handle: &rune::WindowHandle) {
        let Some(monitor) = self.host.launcher_monitor() else {
            return;
        };
        let monitor_scale = if monitor.scale.is_finite() && monitor.scale > 0.0 {
            monitor.scale
        } else {
            1.0
        };
        let frame =
            crate::settings_window::frame_on_monitor(self.local.settings_window_placement, monitor);
        let has_native_window = handle.outer_size().is_some();
        // Logical-coordinate monitors are already in the units Rune uses for `set_outer_frame`,
        // so they must not be divided by the window DPI scale again.
        let logical_scale = if monitor.logical_coordinates {
            monitor_scale
        } else if has_native_window {
            handle
                .placement()
                .map(|placement| placement.scale)
                .filter(|scale| scale.is_finite() && *scale > 0.0)
                .or_else(|| {
                    self.local
                        .settings_window_placement
                        .map(|placement| placement.scale)
                        .filter(|scale| scale.is_finite() && *scale > 0.0)
                })
                .unwrap_or(monitor_scale)
        } else {
            monitor_scale
        };
        // Pre-creation `set_outer_frame` feeds the window's inner size, while on a retained
        // native window it treats the size as the outer frame including custom-frame borders.
        let target_size = if has_native_window {
            (frame.size.0, frame.size.1)
        } else {
            (frame.content_size.0, frame.content_size.1)
        };
        handle.set_outer_frame(
            (
                frame.position.0 as f64 / logical_scale,
                frame.position.1 as f64 / logical_scale,
            ),
            (
                target_size.0 as f32 / logical_scale as f32,
                target_size.1 as f32 / logical_scale as f32,
            ),
        );
    }

    pub fn open_settings_tab(&mut self, tab: SettingsTab, tx: &mut Tx) {
        self.open_settings_window(Some(tab), tx);
    }

    pub fn close_settings_window(&mut self, tx: &mut Tx) {
        self.settings_window_closed();
        self.summon_launcher_after_settings(tx);
        if tx.window_key() == Some(crate::settings_window::KEY) {
            tx.close_window();
        } else if let Some(handle) = &self.settings_window {
            handle.close();
        }
    }

    pub fn settings_window_closed_callback(&mut self, tx: &mut Tx) {
        let was_open = self.settings_window_open;
        self.settings_window_closed();
        if was_open {
            self.summon_launcher_after_settings(tx);
        }
        self.host.schedule_memory_trim();
    }

    fn summon_launcher_after_settings(&mut self, tx: &mut Tx) {
        if self.settings_suppress_launcher_return {
            return;
        }
        if !self.visible {
            self.show(tx);
        } else {
            tx.focus_window(crate::settings_window::MAIN_WINDOW_KEY);
        }
    }

    fn hidden_pinned_initial_focus_key(&self) -> &'static str {
        match self.managed_items().first() {
            Some((_, _, true, _)) => "manage-unpin-0",
            Some((_, _, false, _)) => "manage-unhide-0",
            None => "hidden-pinned-back",
        }
    }

    fn eval_history_initial_focus_key(&self) -> &'static str {
        if self.eval_history.entries.is_empty() {
            "eval-hist-back"
        } else {
            "eval-hist-0"
        }
    }

    fn script_output_initial_focus_key(&self) -> Option<&'static str> {
        let view = self.script_view.as_ref()?;
        Some(if view.status.is_running() {
            "script-cancel"
        } else {
            "script-rerun"
        })
    }

    fn restore_hotkey_focus(&self, target: &HotkeyTarget, tx: &mut Tx) {
        if self.settings_window_open && self.modal == Modal::None {
            tx.focus(hotkey_record_key(target), true);
        }
    }

    pub fn start_recording_hotkey(&mut self, target: HotkeyTarget, tx: &mut Tx) {
        self.recording_hotkey = Some(target);
        self.settings_notice = Some(Notice::info(
            "Press a key combination (e.g. Ctrl+Shift+V), or Esc to cancel",
        ));
        // In the standalone Settings window the record button keeps focus and the app-level
        // key handler captures the chord. In the overlay fallback, capture on the query field.
        if !self.settings_window_open {
            tx.focus("query", false);
        }
    }

    pub fn cancel_recording_hotkey(&mut self, tx: &mut Tx) {
        let target = self.recording_hotkey.take();
        self.settings_notice = None;
        if let Some(target) = target {
            self.restore_hotkey_focus(&target, tx);
        }
    }

    #[cfg(test)]
    pub fn clear_clipboard_hotkey(&mut self, tx: &mut Tx) {
        self.clear_recorded_hotkey(HotkeyTarget::Clipboard, tx);
    }

    pub fn clear_recorded_hotkey(&mut self, target: HotkeyTarget, tx: &mut Tx) {
        self.recording_hotkey = None;
        match &target {
            HotkeyTarget::Main => {
                self.settings_notice = Some(Notice::error("Toggle Runecall needs a hotkey"));
                self.restore_hotkey_focus(&target, tx);
                return;
            }
            HotkeyTarget::Clipboard => {
                if let Err(err) = self.host.set_hotkey(HotkeyTarget::Clipboard, "") {
                    self.settings_notice = Some(Notice::error(err.to_string()));
                    self.restore_hotkey_focus(&target, tx);
                    return;
                }
                self.settings.clipboard_hotkey.clear();
                if let Some(err) = self.persist_settings() {
                    self.settings_notice = Some(Notice::error(err));
                } else {
                    self.settings_notice = Some(Notice::info("Clipboard hotkey disabled"));
                }
            }
            HotkeyTarget::Entry(id) => {
                let id = id.clone();
                if let Err(err) = self.host.set_hotkey(target.clone(), "") {
                    self.settings_notice = Some(Notice::error(err.to_string()));
                    self.restore_hotkey_focus(&target, tx);
                    return;
                }
                self.registered_entry_hotkeys.remove(&id);
                let owner = self.entry_hotkey_owner(&id);
                let name = self.update_entry_hotkey_value(&id, "");
                let result = match owner {
                    Some(
                        EntryHotkeyOwner::App | EntryHotkeyOwner::Plugin | EntryHotkeyOwner::Tool,
                    ) => self.persist_local_checked(),
                    _ => self.persist_library_catalog(),
                };
                if matches!(
                    owner,
                    Some(EntryHotkeyOwner::Plugin | EntryHotkeyOwner::Tool)
                ) {
                    self.sync_entry_hotkeys();
                }
                match result {
                    Err(err) => self.settings_notice = Some(Notice::error(err)),
                    Ok(()) => {
                        self.settings_notice = Some(Notice::info(match name {
                            Some(name) => format!("Hotkey cleared for {name}"),
                            None => "Hotkey cleared".to_owned(),
                        }));
                    }
                }
            }
        }
        self.restore_hotkey_focus(&target, tx);
    }

    fn entry_hotkey_owner(&self, id: &str) -> Option<EntryHotkeyOwner> {
        if self.plugin_command_for_entry_id(id).is_some() {
            return Some(EntryHotkeyOwner::Plugin);
        }
        if id
            .strip_prefix("view:")
            .and_then(crate::model::tool_hotkey_scope)
            .is_some()
        {
            return Some(EntryHotkeyOwner::Tool);
        }
        if self.catalog.commands.iter().any(|c| c.id == id)
            || self.catalog.snippets.iter().any(|s| s.id == id)
        {
            return Some(EntryHotkeyOwner::Library);
        }
        if self.catalog.apps.iter().any(|app| app.id == id) {
            return Some(EntryHotkeyOwner::App);
        }
        None
    }

    /// Resolve `plugin:<plugin_id>:<command_id>` against discovered manifests.
    fn plugin_command_for_entry_id(
        &self,
        id: &str,
    ) -> Option<(String, String, String, CommandMode)> {
        let rest = id.strip_prefix("plugin:")?;
        let (plugin_id, command_id) = rest.split_once(':')?;
        let plugin = self
            .plugins
            .iter()
            .find(|plugin| plugin.manifest.id == plugin_id)?;
        let command = plugin
            .manifest
            .commands
            .iter()
            .find(|command| command.id == command_id)?;
        Some((
            plugin.manifest.id.clone(),
            command.id.clone(),
            command.title.clone(),
            command.mode,
        ))
    }

    fn current_hotkey_for(&self, target: &HotkeyTarget) -> String {
        match target {
            HotkeyTarget::Main => self.settings.hotkey.clone(),
            HotkeyTarget::Clipboard => self.settings.clipboard_hotkey.clone(),
            HotkeyTarget::Entry(id) => {
                if let Some((plugin_id, command_id, _, _)) = self.plugin_command_for_entry_id(id)
                    && let Some(plugin) = self
                        .plugins
                        .iter()
                        .find(|plugin| plugin.manifest.id == plugin_id)
                    && let Some(command) = plugin
                        .manifest
                        .commands
                        .iter()
                        .find(|command| command.id == command_id)
                {
                    return crate::plugins::effective_plugin_hotkey(
                        &plugin_id,
                        command,
                        &self.local.plugin_hotkeys,
                    )
                    .unwrap_or_default();
                }
                if let Some(scope) = id
                    .strip_prefix("view:")
                    .and_then(crate::model::tool_hotkey_scope)
                {
                    return self
                        .local
                        .tool_hotkeys
                        .get(scope.key())
                        .cloned()
                        .unwrap_or_default();
                }
                self.catalog
                    .commands
                    .iter()
                    .find(|c| &c.id == id)
                    .map(|c| c.hotkey.clone())
                    .or_else(|| {
                        self.catalog
                            .snippets
                            .iter()
                            .find(|s| &s.id == id)
                            .map(|s| s.hotkey.clone())
                    })
                    .or_else(|| self.local.app_hotkeys.get(id).cloned())
                    .unwrap_or_default()
            }
        }
    }

    fn update_entry_hotkey_value(&mut self, id: &str, hotkey: &str) -> Option<String> {
        if let Some((plugin_id, command_id, title, _)) = self.plugin_command_for_entry_id(id) {
            let key = format!("{plugin_id}:{command_id}");
            self.local
                .plugin_hotkeys
                .insert(key, hotkey.trim().to_owned());
            return Some(title);
        }
        if let Some(scope) = id
            .strip_prefix("view:")
            .and_then(crate::model::tool_hotkey_scope)
        {
            let name = scope.view_title().unwrap_or(scope.label()).to_owned();
            if hotkey.trim().is_empty() {
                self.local.tool_hotkeys.remove(scope.key());
            } else {
                self.local
                    .tool_hotkeys
                    .insert(scope.key().to_owned(), hotkey.trim().to_owned());
            }
            return Some(name);
        }
        if let Some(command) = self.catalog.commands.iter_mut().find(|c| c.id == id) {
            command.hotkey = hotkey.to_owned();
            return Some(command.name.clone());
        }
        if let Some(snippet) = self.catalog.snippets.iter_mut().find(|s| s.id == id) {
            snippet.hotkey = hotkey.to_owned();
            return Some(snippet.name.clone());
        }
        if let Some(app) = self.catalog.apps.iter().find(|app| app.id == id) {
            let name = app.name.clone();
            if hotkey.trim().is_empty() {
                self.local.app_hotkeys.remove(id);
            } else {
                self.local
                    .app_hotkeys
                    .insert(id.to_owned(), hotkey.trim().to_owned());
            }
            return Some(name);
        }
        None
    }

    fn hotkey_conflict(&self, target: &HotkeyTarget, chord: &str) -> Option<String> {
        let matches = |existing: &str| {
            !existing.trim().is_empty() && existing.trim().eq_ignore_ascii_case(chord.trim())
        };
        if *target != HotkeyTarget::Main && matches(&self.settings.hotkey) {
            return Some("Already bound to Toggle Runecall".to_owned());
        }
        if *target != HotkeyTarget::Clipboard && matches(&self.settings.clipboard_hotkey) {
            return Some("Already bound to Clipboard History".to_owned());
        }
        for command in &self.catalog.commands {
            let same_target = matches!(target, HotkeyTarget::Entry(id) if id == &command.id);
            if !same_target && matches(&command.hotkey) {
                return Some(format!("Already bound to {}", command.name));
            }
        }
        for snippet in &self.catalog.snippets {
            let same_target = matches!(target, HotkeyTarget::Entry(id) if id == &snippet.id);
            if !same_target && matches(&snippet.hotkey) {
                return Some(format!("Already bound to {}", snippet.name));
            }
        }
        for (id, chord) in &self.local.app_hotkeys {
            let same_target = matches!(target, HotkeyTarget::Entry(target_id) if target_id == id);
            if !same_target && matches(chord) {
                let name = self
                    .catalog
                    .apps
                    .iter()
                    .find(|app| &app.id == id)
                    .map(|app| app.name.clone())
                    .unwrap_or_else(|| id.clone());
                return Some(format!("Already bound to {name}"));
            }
        }
        for plugin in self.plugins.iter().filter(|plugin| {
            crate::plugins::plugin_enabled(&plugin.manifest.id, &self.local.disabled_plugins)
        }) {
            for command in &plugin.manifest.commands {
                let Some(existing) = crate::plugins::effective_plugin_hotkey(
                    &plugin.manifest.id,
                    command,
                    &self.local.plugin_hotkeys,
                ) else {
                    continue;
                };
                let entry_id = crate::plugins::plugin_entry_id(&plugin.manifest.id, &command.id);
                let same_target =
                    matches!(target, HotkeyTarget::Entry(target_id) if target_id == &entry_id);
                if !same_target && matches(&existing) {
                    return Some(format!("Already bound to {}", command.title));
                }
            }
        }
        for (key, chord) in &self.local.tool_hotkeys {
            let Some(scope) = crate::model::tool_hotkey_scope(key) else {
                continue;
            };
            let entry_id = crate::plugins::view_entry_id(scope);
            let same_target =
                matches!(target, HotkeyTarget::Entry(target_id) if target_id == &entry_id);
            if !same_target && matches(chord) {
                let name = scope.view_title().unwrap_or(scope.label());
                return Some(format!("Already bound to {name}"));
            }
        }
        None
    }

    fn apply_recorded_hotkey(&mut self, target: HotkeyTarget, chord: &str, tx: &mut Tx) {
        let current = self.current_hotkey_for(&target);
        if current.eq_ignore_ascii_case(chord) {
            self.recording_hotkey = None;
            self.settings_notice = None;
            self.restore_hotkey_focus(&target, tx);
            return;
        }
        if let Some(conflict) = self.hotkey_conflict(&target, chord) {
            self.settings_notice = Some(Notice::error(format!(
                "{conflict} - try another combination"
            )));
            return;
        }
        if let Err(err) = self.host.set_hotkey(target.clone(), chord) {
            self.settings_notice = Some(Notice::error(format!("{err} - {}", err.rebind_hint())));
            return;
        }
        self.recording_hotkey = None;
        let label = crate::config::hotkey_label(chord);
        match &target {
            HotkeyTarget::Main => {
                self.settings.hotkey = chord.to_owned();
                self.hotkey = label.clone();
                if let Some(err) = self.persist_settings() {
                    self.settings_notice = Some(Notice::error(err));
                } else {
                    self.settings_notice = Some(Notice::success(format!(
                        "Runecall hotkey updated to {label} (active now)"
                    )));
                }
            }
            HotkeyTarget::Clipboard => {
                self.settings.clipboard_hotkey = chord.to_owned();
                if let Some(err) = self.persist_settings() {
                    self.settings_notice = Some(Notice::error(err));
                } else {
                    self.settings_notice = Some(Notice::success(format!(
                        "Clipboard History hotkey updated to {label} (active now)"
                    )));
                }
            }
            HotkeyTarget::Entry(id) => {
                let id = id.clone();
                self.registered_entry_hotkeys
                    .insert(id.clone(), chord.to_owned());
                let owner = self.entry_hotkey_owner(&id);
                let name = self.update_entry_hotkey_value(&id, chord);
                let result = match owner {
                    Some(
                        EntryHotkeyOwner::App | EntryHotkeyOwner::Plugin | EntryHotkeyOwner::Tool,
                    ) => self.persist_local_checked(),
                    _ => self.persist_library_catalog(),
                };
                if matches!(
                    owner,
                    Some(EntryHotkeyOwner::Plugin | EntryHotkeyOwner::Tool)
                ) {
                    self.sync_entry_hotkeys();
                }
                match result {
                    Err(err) => self.settings_notice = Some(Notice::error(err)),
                    Ok(()) => {
                        self.settings_notice = Some(Notice::success(match name {
                            Some(name) => format!("{name} hotkey updated to {label} (active now)"),
                            None => format!("Hotkey updated to {label} (active now)"),
                        }));
                    }
                }
            }
        }
        self.restore_hotkey_focus(&target, tx);
    }

    fn handle_hotkey_record_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(target) = self.recording_hotkey.clone() else {
            return false;
        };
        if ev.key == Key::Escape {
            self.cancel_recording_hotkey(tx);
            return true;
        }
        let Some(chord) = shortcut_string_from_event(ev) else {
            self.settings_notice = Some(Notice::info(if cfg!(target_os = "linux") {
                "Hold a modifier (Super, Alt, Ctrl, or Shift) with another key, or Esc to cancel"
            } else {
                "Hold a modifier (Win, Alt, Ctrl, or Shift) with another key, or Esc to cancel"
            }));
            return true;
        };
        self.apply_recorded_hotkey(target, &chord, tx);
        true
    }

    /// Reconcile custom command/snippet hotkeys from `commands.toml` and installed app hotkeys
    /// from local state with the host.
    pub fn sync_entry_hotkeys(&mut self) {
        let mut desired: Vec<(String, String, String)> = Vec::new();
        for command in &self.catalog.commands {
            if !command.hotkey.trim().is_empty() {
                desired.push((
                    command.id.clone(),
                    command.hotkey.trim().to_owned(),
                    command.name.clone(),
                ));
            }
        }
        for snippet in &self.catalog.snippets {
            if !snippet.hotkey.trim().is_empty() {
                desired.push((
                    snippet.id.clone(),
                    snippet.hotkey.trim().to_owned(),
                    snippet.name.clone(),
                ));
            }
        }
        for (id, chord) in &self.local.app_hotkeys {
            if chord.trim().is_empty() {
                continue;
            }
            if let Some(app) = self.catalog.apps.iter().find(|app| &app.id == id) {
                desired.push((app.id.clone(), chord.trim().to_owned(), app.name.clone()));
            }
        }
        for plugin in self.plugins.iter().filter(|plugin| {
            crate::plugins::plugin_enabled(&plugin.manifest.id, &self.local.disabled_plugins)
        }) {
            for command in &plugin.manifest.commands {
                if let Some(chord) = crate::plugins::effective_plugin_hotkey(
                    &plugin.manifest.id,
                    command,
                    &self.local.plugin_hotkeys,
                ) {
                    desired.push((
                        crate::plugins::plugin_entry_id(&plugin.manifest.id, &command.id),
                        chord,
                        command.title.clone(),
                    ));
                }
            }
        }
        for (key, chord) in &self.local.tool_hotkeys {
            let Some(scope) = crate::model::tool_hotkey_scope(key) else {
                continue;
            };
            let chord = chord.trim();
            if chord.is_empty() {
                continue;
            }
            desired.push((
                crate::plugins::view_entry_id(scope),
                chord.to_owned(),
                scope.view_title().unwrap_or(scope.label()).to_owned(),
            ));
        }
        let norm = |chord: &str| chord.trim().to_ascii_lowercase();
        let mut owners: HashMap<String, String> = HashMap::new();
        if !self.settings.hotkey.trim().is_empty() {
            owners.insert(norm(&self.settings.hotkey), "Toggle Runecall".to_owned());
        }
        if !self.settings.clipboard_hotkey.trim().is_empty() {
            owners.insert(
                norm(&self.settings.clipboard_hotkey),
                "Clipboard History".to_owned(),
            );
        }
        let mut issues = Vec::new();
        let mut valid: HashMap<String, String> = HashMap::new();
        for (id, chord, name) in desired {
            if !crate::config::valid_hotkey_chord(&chord) {
                issues.push(format!("Hotkey for {name}: invalid shortcut `{chord}`"));
                continue;
            }
            let key = norm(&chord);
            if let Some(owner) = owners.get(&key) {
                issues.push(format!(
                    "Hotkey {} for {name} is already bound to {owner}",
                    crate::config::hotkey_label(&chord)
                ));
                continue;
            }
            owners.insert(key, name);
            valid.insert(id, chord);
        }
        let stale: Vec<String> = self
            .registered_entry_hotkeys
            .keys()
            .filter(|id| !valid.contains_key(*id))
            .cloned()
            .collect();
        for id in stale {
            let _ = self.host.set_hotkey(HotkeyTarget::Entry(id.clone()), "");
            self.registered_entry_hotkeys.remove(&id);
        }
        for (id, chord) in valid {
            if self
                .registered_entry_hotkeys
                .get(&id)
                .is_some_and(|old| old.eq_ignore_ascii_case(&chord))
            {
                continue;
            }
            match self
                .host
                .set_hotkey(HotkeyTarget::Entry(id.clone()), &chord)
            {
                Ok(()) => {
                    self.registered_entry_hotkeys.insert(id, chord);
                }
                Err(err) => issues.push(format!("Hotkey for {id}: {err}")),
            }
        }
        self.entry_hotkey_issues = issues;
    }

    fn trigger_plugin_entry_hotkey(&mut self, plugin_id: &str, command_id: &str, tx: &mut Tx) {
        if !self.plugin_is_enabled(plugin_id) {
            return;
        }
        let Some(command) = self
            .plugins
            .iter()
            .find(|plugin| plugin.manifest.id == plugin_id)
            .and_then(|plugin| {
                plugin
                    .manifest
                    .commands
                    .iter()
                    .find(|command| command.id == command_id)
            })
            .cloned()
        else {
            return;
        };
        let same_view = self.subview == Some(SubView::Plugin)
            && self
                .plugin_view
                .as_ref()
                .is_some_and(|view| view.plugin_id == plugin_id && view.command_id == command_id);
        if self.visible && same_view {
            self.hide(tx);
            return;
        }
        if !self.visible {
            self.show(tx);
        }
        match command.mode {
            CommandMode::View => {
                self.open_plugin_command(
                    plugin_id.to_owned(),
                    command_id.to_owned(),
                    command.title,
                    tx,
                );
            }
            CommandMode::NoView => {
                self.run_plugin_no_view(plugin_id.to_owned(), command_id.to_owned());
            }
            CommandMode::Index => {
                self.host
                    .plugin_request(PluginHostRequest::CommandIndexSync {
                        plugin_id: plugin_id.to_owned(),
                        params: CommandIndexSyncParams {
                            command_id: command_id.to_owned(),
                        },
                    });
            }
        }
    }

    fn latest_clipboard_text(&self) -> String {
        self.clipboard
            .read()
            .entries
            .iter()
            .find(|clip| !clip.text.trim().is_empty() && clip.kind != crate::model::ClipKind::Image)
            .map(|clip| clip.text.clone())
            .unwrap_or_default()
    }

    fn try_dispatch_plugin_chord(
        &mut self,
        chord: &str,
        status_bar_only: bool,
        tx: &mut Tx,
    ) -> bool {
        if !self.visible || self.subview != Some(SubView::Plugin) {
            return false;
        }
        let matched = self.plugin_view.as_ref().and_then(|view| {
            let status_action =
                view.status_bar
                    .as_ref()
                    .and_then(|bar| {
                        bar.actions.iter().find(|action| {
                            action.shortcut.as_deref().is_some_and(|shortcut| {
                                plugin_shortcut_matches_chord(shortcut, chord)
                            })
                        })
                    })
                    .map(|action| (action.clone(), view.selected_item_id()));
            if status_action.is_some() || status_bar_only {
                return status_action;
            }
            view.flattened_actions()
                .into_iter()
                .find(|row| {
                    row.action
                        .shortcut
                        .as_deref()
                        .is_some_and(|shortcut| plugin_shortcut_matches_chord(shortcut, chord))
                })
                .map(|row| (row.action, view.selected_item_id()))
        });
        if let Some((action, item_id)) = matched {
            self.execute_plugin_status_action(action, &item_id, tx);
            return true;
        }
        false
    }

    /// Run a command, quicklink, snippet, or installed app bound to a global hotkey.
    pub fn run_entry_hotkey(&mut self, entry_id: &str, tx: &mut Tx) {
        self.refresh_clock();
        if self.visible && self.subview == Some(SubView::Plugin) {
            let is_active_plugin_cmd = entry_id
                .strip_prefix("plugin:")
                .and_then(|rest| rest.split_once(':'))
                .is_some_and(|(plugin_id, command_id)| {
                    self.plugin_view.as_ref().is_some_and(|view| {
                        view.plugin_id == plugin_id && view.command_id == command_id
                    })
                });
            let chord = self.registered_entry_hotkeys.get(entry_id).cloned();
            let is_summon_hotkey = entry_id.starts_with("plugin:") || entry_id.starts_with("view:");
            if !is_active_plugin_cmd {
                if let Some(chord) = chord.as_deref()
                    && self.try_dispatch_plugin_chord(chord, is_summon_hotkey, tx)
                {
                    return;
                }
                if !is_summon_hotkey {
                    // Swallow conflicting app/command/snippet hotkeys while inside a plugin view
                    // so they cannot launch external apps while the user is using plugin shortcuts.
                    return;
                }
            }
        }
        if let Some(rest) = entry_id.strip_prefix("plugin:")
            && let Some((plugin_id, command_id)) = rest.split_once(':')
        {
            self.trigger_plugin_entry_hotkey(plugin_id, command_id, tx);
            return;
        }
        if let Some(scope) = entry_id
            .strip_prefix("view:")
            .and_then(crate::model::tool_hotkey_scope)
        {
            if self.visible && self.scope == scope && self.subview.is_none() {
                self.hide(tx);
                return;
            }
            if !self.visible {
                self.show(tx);
            }
            self.enter_view(scope, "", tx);
            return;
        }
        if let Some(command) = self
            .catalog
            .commands
            .iter()
            .find(|command| command.id == entry_id)
            .cloned()
        {
            if let Some(pattern_str) = command_invocation_pattern(&command)
                && let Ok(pattern) = crate::quicklink::parse_pattern(pattern_str)
                && pattern.has_arguments()
            {
                if !self.visible {
                    self.show(tx);
                }
                let starter = format!("{} ", pattern.keyword);
                self.apply_query_prefix(&starter, tx);
                return;
            }
            let target = if let Some(link) = &command.quicklink {
                let pattern = crate::quicklink::parse_pattern(&link.pattern).ok();
                let clipboard = self.latest_clipboard_text();
                let expanded = crate::quicklink::expand_template(&link.url_template, |name| {
                    if name == "clipboard" {
                        Some(clipboard.clone())
                    } else {
                        pattern
                            .as_ref()
                            .and_then(|pattern| {
                                pattern
                                    .placeholders
                                    .iter()
                                    .position(|placeholder| placeholder == name)
                            })
                            .map(|_| String::new())
                    }
                })
                .unwrap_or_else(|_| link.url_template.clone());
                if matches!(command.target, LaunchTarget::App { .. }) {
                    LaunchTarget::App {
                        path: PathBuf::from(expanded),
                        args: Vec::new(),
                    }
                } else {
                    LaunchTarget::Url(expanded)
                }
            } else {
                command.target.clone()
            };
            if !self.visible
                && matches!(
                    target,
                    LaunchTarget::Script {
                        output: ScriptOutputMode::Panel,
                        ..
                    }
                )
            {
                self.show(tx);
            }
            self.run_action(
                command.id.clone(),
                Action::Launch {
                    name: command.name.clone(),
                    target,
                },
                tx,
            );
            return;
        }
        if let Some(snippet) = self
            .catalog
            .snippets
            .iter()
            .find(|snippet| snippet.id == entry_id)
            .cloned()
        {
            if let Some(pattern_str) = snippet_invocation_pattern(&snippet)
                && let Ok(pattern) = crate::quicklink::parse_pattern(pattern_str)
                && pattern.has_arguments()
            {
                if !self.visible {
                    self.show(tx);
                }
                let starter = format!("{} ", pattern.keyword);
                self.apply_query_prefix(&starter, tx);
                return;
            }
            self.run_action(
                snippet.id.clone(),
                Action::PasteSnippet {
                    id: snippet.id,
                    name: snippet.name,
                    text: snippet.text,
                },
                tx,
            );
            return;
        }
        if let Some(app) = self
            .catalog
            .apps
            .iter()
            .find(|app| app.id == entry_id)
            .cloned()
        {
            self.run_action(
                app.id.clone(),
                Action::Launch {
                    name: app.name.clone(),
                    target: app.launch_target(),
                },
                tx,
            );
        }
    }

    pub fn toggle_settings(&mut self, tx: &mut Tx) {
        self.open_settings_window(None, tx);
    }

    pub fn open_guide(&mut self, tx: &mut Tx) {
        self.open_settings_tab(SettingsTab::Guide, tx);
    }

    pub fn open_hotkeys(&mut self, tx: &mut Tx) {
        self.open_settings_tab(SettingsTab::Hotkeys, tx);
    }

    pub fn open_plugins(&mut self, tx: &mut Tx) {
        self.open_settings_tab(SettingsTab::Plugins, tx);
    }

    pub fn open_installed_plugins(&mut self, tx: &mut Tx) {
        self.set_plugin_settings_subtab(crate::model::PluginSettingsSubTab::Installed, tx);
        self.open_settings_tab(SettingsTab::Plugins, tx);
    }

    pub fn open_appearance(&mut self, tx: &mut Tx) {
        self.open_settings_tab(SettingsTab::Appearance, tx);
    }

    /// Fill a root filter or converter example into the search box (routes view keywords).
    pub fn apply_query_prefix(&mut self, text: &str, tx: &mut Tx) {
        let from_settings = self.in_settings_window(tx);
        if from_settings {
            self.close_settings_window(tx);
            if !self.visible {
                self.show(tx);
            }
        }
        self.animate_if_enabled(tx);
        self.tab_switch_anim = false;
        self.abort_script_view();
        self.subview = None;
        self.panel_open = false;
        self.modal = Modal::None;
        if let Some((scope, rest)) =
            crate::model::route_view_prefix(text, &self.local.view_keywords)
        {
            let rest = rest.to_owned();
            self.enter_view(scope, &rest, tx);
            return;
        }
        if let Some((plugin_id, command_id, title, query)) = self.plugin_command_for_prefix(text) {
            self.open_plugin_command_with_query(plugin_id, command_id, title, query, tx);
            return;
        }
        self.scope = Scope::All;
        self.query = TextEdit::new(text);
        self.query.focused = true;
        self.selected = 0;
        self.notice = None;
        self.multi_selected.clear();
        self.path_back.clear();
        self.path_forward.clear();
        self.reset_list_scroll();
        self.reset_preview_scroll();
        self.maybe_schedule_live_eval();
        self.recompute(true);
        tx.scroll_to_instant("results-scroll", 0.0, 0.0);
        tx.focus("query", false);
    }

    pub fn set_currency_rates(&mut self, rates: crate::eval::CurrencyRates, notify: bool) {
        self.currency = rates;
        if notify {
            self.set_context_notice(Notice::success(if self.currency.crypto_live {
                "Updated fiat & crypto rates"
            } else {
                "Updated fiat currency rates"
            }));
        }
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
    }

    pub fn force_refresh_currencies(&mut self, tx: &mut Tx) {
        if let Some(dir) = self.paths.clipboard.as_deref().and_then(|p| p.parent()) {
            let cache = dir.join("currency.json");
            self.host.refresh_currency(cache, self.now, true);
            self.set_notice_for_tx(
                Some(Notice::info("Refreshing currency & crypto rates…")),
                tx,
            );
        } else {
            self.set_notice_for_tx(Some(Notice::info("Currency cache path unavailable")), tx);
        }
    }

    pub fn record_eval_row(&mut self, row: &ResultRow) {
        if let Some(eval) = &row.eval {
            if !eval.is_loading() {
                self.eval_history.record(eval, self.now);
                self.persist_eval_history();
                self.invalidate_snapshot();
            }
        } else if let Action::CopyCalculator { expression, value } = &row.action {
            self.eval_history.record_raw(
                crate::eval::EvalModule::Math,
                expression,
                expression,
                value,
                value,
                self.now,
            );
            self.persist_eval_history();
            self.invalidate_snapshot();
        }
    }

    pub fn persist_eval_history(&self) {
        if let Some(path) = &self.paths.eval_history {
            let _ = crate::eval::history::save_file(path, &self.eval_history, self.now);
        }
    }

    pub fn clear_eval_history(&mut self) {
        self.eval_history.clear();
        self.persist_eval_history();
        self.invalidate_snapshot();
        self.recompute(false);
        self.notice = Some(Notice::success("Cleared evaluation history"));
    }

    pub fn remove_eval_history(&mut self, raw_input: &str) {
        self.eval_history.remove(raw_input);
        self.persist_eval_history();
        self.invalidate_snapshot();
        self.recompute(false);
    }

    pub fn maybe_schedule_live_eval(&mut self) {
        self.schedule_live_eval(false);
    }

    fn weather_result(
        &self,
        snapshot: &weather::WeatherSnapshot,
        raw_query: &str,
    ) -> crate::eval::EvaluationResult {
        weather::result_from_snapshot(
            raw_query,
            snapshot,
            &self.locale,
            self.settings.evaluation.weather_unit,
        )
    }

    pub(crate) fn weather_display_imperial(&self) -> bool {
        self.settings
            .evaluation
            .weather_unit
            .for_imperial(self.locale.uses_imperial)
    }

    pub(crate) fn selected_weather_snapshot(&self) -> Option<weather::WeatherSnapshot> {
        if let Some(place) = &self.weather_selected {
            self.weather_cache.snapshot_at(place).cloned()
        } else {
            self.weather_cache.auto_snapshot().cloned()
        }
    }

    pub(crate) fn displayed_weather_snapshot(&self) -> Option<weather::WeatherSnapshot> {
        self.selected_weather_snapshot()
            .or_else(|| self.weather_retained_snapshot.clone())
    }

    pub(crate) fn weather_inflight_key_selected(&self) -> String {
        if let Some(place) = &self.weather_selected {
            weather::place_inflight_key(place)
        } else {
            weather::AUTO_INFLIGHT_KEY.to_owned()
        }
    }

    fn active_compact_city_key(&self) -> Option<String> {
        if self.scope != Scope::All {
            return None;
        }
        match crate::eval::live::detect_intent(&self.query.text, &self.settings.evaluation) {
            Some(crate::eval::live::LiveIntent::Weather { city }) if !city.is_empty() => {
                Some(weather::city_inflight_key(&city))
            }
            _ => None,
        }
    }

    pub fn retry_selected_weather(&mut self, tx: &mut Tx) {
        self.weather_error = None;
        self.weather_stationary = true;
        self.ensure_selected_weather(true);
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
        tx.focus("query", false);
    }

    /// Warm the weather cache for the auto-located place without blocking the UI.
    pub fn start_weather_prewarm(&mut self) {
        if !self.settings.evaluation.enable_weather {
            return;
        }
        self.ensure_local_weather(false);
    }

    fn ensure_local_weather(&mut self, force: bool) {
        if let Some(place) = self.weather_selected.clone() {
            self.ensure_place_weather(&place, force);
        } else {
            self.ensure_auto_weather(force);
        }
    }

    fn desired_auto_source(&self) -> Option<String> {
        let default_location = self.settings.evaluation.default_location.trim();
        (!default_location.is_empty()).then(|| default_location.to_lowercase())
    }

    fn ensure_auto_weather(&mut self, force: bool) {
        if !self.settings.evaluation.enable_weather {
            return;
        }
        let key = weather::AUTO_INFLIGHT_KEY.to_owned();
        if self.weather_inflight.contains(&key) && !force {
            return;
        }
        let default_location = self.settings.evaluation.default_location.trim().to_owned();
        let desired_source = self.desired_auto_source();
        let fresh = self.weather_cache.auto_source == desired_source
            && self
                .weather_cache
                .auto_snapshot()
                .is_some_and(|snapshot| !snapshot.is_stale(self.now));
        if !force && fresh {
            return;
        }
        let Some(service) = self.weather_service.clone() else {
            return;
        };
        let now = self.now;
        let place_hint = if desired_source.is_none() && self.weather_cache.auto_source.is_none() {
            self.weather_cache.auto_location.clone().filter(|_| {
                now.saturating_sub(self.weather_cache.auto_location_at) < weather::GEO_TTL_SECS
            })
        } else {
            None
        };
        self.weather_inflight.insert(key);
        service.local(place_hint, default_location);
    }

    fn ensure_place_weather(&mut self, place: &weather::WeatherPlace, force: bool) {
        if !self.settings.evaluation.enable_weather {
            return;
        }
        let key = weather::place_inflight_key(place);
        if self.weather_inflight.contains(&key) {
            return;
        }
        if !force
            && self
                .weather_cache
                .snapshot_at(place)
                .is_some_and(|snapshot| !snapshot.is_stale(self.now))
        {
            return;
        }
        let Some(service) = self.weather_service.clone() else {
            return;
        };
        self.weather_inflight.insert(key);
        service.place(place.clone());
    }

    fn ensure_city_weather(&mut self, city: &str, force: bool) {
        if !self.settings.evaluation.enable_weather {
            return;
        }
        let city = city.trim();
        if city.is_empty() {
            self.ensure_local_weather(force);
            return;
        }
        let key = weather::city_inflight_key(city);
        if self.weather_inflight.contains(&key) {
            return;
        }
        if !force
            && self
                .weather_cache
                .snapshot_for_city(city)
                .is_some_and(|snapshot| !snapshot.is_stale(self.now))
        {
            return;
        }
        let Some(service) = self.weather_service.clone() else {
            return;
        };
        self.weather_inflight
            .retain(|key| !key.starts_with("city:"));
        self.weather_inflight.insert(key);
        service.city(city.to_owned());
    }

    fn ensure_selected_weather(&mut self, force: bool) {
        self.ensure_local_weather(force);
    }

    fn schedule_weather_live_eval(&mut self, city: &str, force: bool) {
        let q = self.query.text.clone();
        let intent = crate::eval::live::LiveIntent::Weather {
            city: city.to_owned(),
        };
        if !force && self.live_eval_intent.as_ref() == Some(&intent) && self.live_eval.is_some() {
            if let Some(cur) = &mut self.live_eval {
                cur.raw_input = q;
            }
            self.invalidate_snapshot();
            return;
        }
        let cached = if city.is_empty() {
            self.displayed_weather_snapshot()
        } else {
            self.weather_cache.snapshot_for_city(city).cloned()
        };
        if let Some(snapshot) = cached {
            let result = self.weather_result(&snapshot, &q);
            self.live_eval_intent = Some(intent);
            self.live_eval = Some(result);
            self.weather_error = None;
            self.invalidate_snapshot();
            if city.is_empty() {
                self.ensure_local_weather(force);
            } else {
                self.ensure_place_weather(&snapshot.place, force);
            }
            return;
        }
        let generation = self.live_eval_generation.wrapping_add(1);
        self.live_eval_generation = generation;
        self.live_eval_intent = Some(intent.clone());
        self.live_eval = Some(crate::eval::live::loading_placeholder(&q, &intent));
        self.invalidate_snapshot();
        if city.is_empty() {
            self.ensure_local_weather(force);
        } else {
            self.ensure_city_weather(city, force);
        }
    }

    /// Recompute the compact live weather card from the in-memory snapshot cache.
    fn refresh_live_eval_from_weather(&mut self) {
        if self.scope != Scope::All || !self.settings.evaluation.enable_weather {
            return;
        }
        let q = self.query.text.clone();
        let intent = if q.trim().is_empty() {
            Some(crate::eval::live::LiveIntent::Weather {
                city: String::new(),
            })
        } else {
            crate::eval::live::detect_intent(&q, &self.settings.evaluation)
        };
        let Some(crate::eval::live::LiveIntent::Weather { city }) = intent else {
            return;
        };
        let snapshot = if city.is_empty() {
            self.displayed_weather_snapshot()
        } else {
            self.weather_cache.snapshot_for_city(&city).cloned()
        };
        let Some(snapshot) = snapshot else {
            return;
        };
        let raw = if q.trim().is_empty() {
            "weather"
        } else {
            q.as_str()
        };
        let result = self.weather_result(&snapshot, raw);
        self.live_eval_intent = Some(crate::eval::live::LiveIntent::Weather { city });
        self.live_eval = Some(result);
    }

    fn persist_weather_cache(&self) {
        if let Some(path) = self.paths.weather_cache.as_deref() {
            let _ = weather::save_cache(path, &self.weather_cache);
        }
    }

    /// Update the rolling hero temperature bookkeeping after a place, unit, or data change.
    fn sync_weather_hero(&mut self) {
        if self.subview != Some(SubView::Weather) {
            return;
        }
        let Some(snapshot) = self.displayed_weather_snapshot() else {
            return;
        };
        let current =
            weather::display_temp_rounded(snapshot.current.temp_c, self.weather_display_imperial());
        match self.weather_hero_seen {
            None => self.weather_hero_seen = Some(current),
            Some(seen) if seen != current => {
                self.weather_hero_prev = Some(seen);
                self.weather_hero_seen = Some(current);
                self.weather_hero_token = self.weather_hero_token.wrapping_add(1);
            }
            Some(_) => {}
        }
    }

    pub fn finish_weather_refresh(&mut self, outcome: weather::WeatherRefreshOutcome, tx: &mut Tx) {
        if outcome.is_auto && outcome.auto_source != self.desired_auto_source() {
            return;
        }
        self.weather_inflight.remove(&outcome.inflight_key);
        if !self.settings.evaluation.enable_weather {
            self.invalidate_snapshot();
            return;
        }
        if outcome.inflight_key.starts_with("city:")
            && self.active_compact_city_key().as_deref() != Some(outcome.inflight_key.as_str())
        {
            return;
        }
        let now = self.now.max(outcome.snapshot.fetched_at);
        if outcome.is_auto {
            self.weather_cache.auto_location = Some(outcome.place.clone());
            self.weather_cache.auto_location_at = now;
            self.weather_cache.auto_source = outcome.auto_source.clone();
        }
        self.weather_cache.upsert(outcome.snapshot);
        self.persist_weather_cache();
        if self.selected_weather_snapshot().is_some() {
            self.weather_retained_snapshot = None;
        }
        self.weather_stationary = true;
        if self.weather_error.is_some() {
            let clears_selected_error = if outcome.is_auto {
                self.weather_selected.is_none()
            } else {
                self.weather_selected
                    .as_ref()
                    .is_some_and(|selected| selected.key() == outcome.place.key())
            };
            if clears_selected_error {
                self.weather_error = None;
            }
        }
        self.refresh_live_eval_from_weather();
        self.sync_weather_hero();
        self.invalidate_snapshot();
        if self.visible {
            self.animate_if_enabled(tx);
            self.recompute(false);
        }
    }

    pub fn finish_weather_error(&mut self, inflight_key: String, err: String, tx: &mut Tx) {
        if inflight_key.is_empty() {
            self.weather_inflight.clear();
        } else {
            self.weather_inflight.remove(&inflight_key);
        }
        if !self.settings.evaluation.enable_weather {
            return;
        }
        if inflight_key.starts_with("city:")
            && self.active_compact_city_key().as_deref() != Some(inflight_key.as_str())
        {
            return;
        }
        let selected_key = self.weather_inflight_key_selected();
        if inflight_key.is_empty() || inflight_key == selected_key {
            self.weather_error = Some(err.clone());
        }
        let current_weather_intent =
            crate::eval::live::detect_intent(&self.query.text, &self.settings.evaluation).or_else(
                || {
                    (self.query.text.trim().is_empty()
                        && matches!(
                            self.live_eval_intent,
                            Some(crate::eval::live::LiveIntent::Weather { .. })
                        ))
                    .then_some(crate::eval::live::LiveIntent::Weather {
                        city: String::new(),
                    })
                },
            );
        let current_weather_query = matches!(
            current_weather_intent,
            Some(crate::eval::live::LiveIntent::Weather { .. })
        );
        let has_snapshot = match current_weather_intent {
            Some(crate::eval::live::LiveIntent::Weather { city }) if !city.is_empty() => {
                self.weather_cache.snapshot_for_city(&city).is_some()
            }
            Some(crate::eval::live::LiveIntent::Weather { .. }) => {
                self.displayed_weather_snapshot().is_some()
            }
            _ => false,
        };
        if current_weather_query
            && !has_snapshot
            && matches!(
                self.live_eval_intent,
                Some(crate::eval::live::LiveIntent::Weather { .. })
            )
        {
            self.live_eval = None;
            self.live_eval_intent = None;
        }
        if current_weather_query && self.subview != Some(SubView::Weather) {
            self.notice = Some(Notice::error(err));
        }
        self.weather_stationary = true;
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
        let _ = tx;
    }

    pub fn finish_weather_search(
        &mut self,
        generation: u64,
        query: String,
        result: Result<Vec<weather::WeatherPlace>, String>,
        tx: &mut Tx,
    ) {
        if generation != self.weather_search_generation || self.subview != Some(SubView::Weather) {
            return;
        }
        self.weather_search_pending = false;
        match result {
            Ok(places) => {
                self.weather_search_cache
                    .insert(query.trim().to_ascii_lowercase(), places.clone());
                self.weather_search_results = places;
                self.weather_search_selected = 0;
                self.weather_search_error = None;
            }
            Err(err) => {
                self.weather_search_results.clear();
                self.weather_search_error = Some(err);
            }
        }
        self.invalidate_snapshot();
        if self.visible {
            self.animate_if_enabled(tx);
            self.recompute(false);
        }
    }

    pub fn on_weather_city_query_changed(&mut self, tx: &mut Tx) {
        let query = self.weather_city_query.text.trim().to_owned();
        let generation = self.weather_search_generation.wrapping_add(1);
        self.weather_search_generation = generation;
        self.weather_search_selected = 0;
        self.weather_search_error = None;
        if query.is_empty() {
            self.weather_search_results.clear();
            self.weather_search_pending = false;
            self.invalidate_snapshot();
            if self.visible {
                self.animate_if_enabled(tx);
                self.recompute(false);
            }
            return;
        }
        let key = query.to_ascii_lowercase();
        if let Some(cached) = self.weather_search_cache.get(&key).cloned() {
            self.weather_search_results = cached;
            self.weather_search_pending = false;
            self.invalidate_snapshot();
            if self.visible {
                self.recompute(false);
            }
            return;
        }
        // Show matching recent places immediately while the network search runs.
        let mut local: Vec<weather::WeatherPlace> = Vec::new();
        if key.chars().count() >= 2 {
            for snapshot in &self.weather_cache.snapshots {
                if snapshot.place.name.to_ascii_lowercase().contains(&key)
                    && !local.iter().any(|p| p.key() == snapshot.place.key())
                {
                    local.push(snapshot.place.clone());
                }
            }
        }
        local.truncate(6);
        self.weather_search_results = local;
        self.weather_search_pending = query.chars().count() >= 2;
        if let Some(service) = &self.weather_service
            && self.weather_search_pending
        {
            service.search(generation, query);
        }
        self.invalidate_snapshot();
        if self.visible {
            self.animate_if_enabled(tx);
            self.recompute(false);
        }
    }

    pub fn move_weather_search(&mut self, delta: isize, tx: &mut Tx) {
        let len = self.weather_search_results.len();
        if len == 0 {
            return;
        }
        self.weather_search_selected =
            (self.weather_search_selected as isize + delta).clamp(0, len as isize - 1) as usize;
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
        let _ = tx;
    }

    pub fn clear_weather_city_search(&mut self, tx: &mut Tx) {
        self.weather_city_query = TextEdit::new("");
        self.weather_search_generation = self.weather_search_generation.wrapping_add(1);
        self.weather_search_results.clear();
        self.weather_search_selected = 0;
        self.weather_search_pending = false;
        self.weather_search_error = None;
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
        tx.focus("query", false);
    }

    pub fn select_weather_place(&mut self, place: weather::WeatherPlace, tx: &mut Tx) {
        let retained = self.displayed_weather_snapshot();
        self.weather_selected = Some(place.clone());
        self.weather_cache.selected_location = Some(place.clone());
        self.persist_weather_cache();
        self.weather_error = None;
        self.weather_city_query = TextEdit::new("");
        self.weather_search_results.clear();
        self.weather_search_selected = 0;
        self.weather_search_pending = false;
        self.weather_search_error = None;
        self.weather_search_generation = self.weather_search_generation.wrapping_add(1);
        self.weather_retained_snapshot = if self.selected_weather_snapshot().is_some() {
            None
        } else {
            retained
        };
        self.weather_stationary = true;
        self.ensure_place_weather(&place, false);
        self.refresh_live_eval_from_weather();
        self.sync_weather_hero();
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
        tx.focus("query", false);
    }

    pub fn select_weather_search_result(&mut self, tx: &mut Tx) {
        let Some(place) = self
            .weather_search_results
            .get(
                self.weather_search_selected
                    .min(self.weather_search_results.len().saturating_sub(1)),
            )
            .cloned()
        else {
            return;
        };
        self.select_weather_place(place, tx);
    }

    pub fn set_weather_unit(&mut self, unit: weather::WeatherUnit, tx: &mut Tx) {
        if self.settings.evaluation.weather_unit == unit {
            return;
        }
        let previous = self.settings.evaluation.weather_unit;
        self.settings.evaluation.weather_unit = unit;
        if let Some(err) = self.persist_settings() {
            self.settings.evaluation.weather_unit = previous;
            self.notice = Some(Notice::error(format!("Could not save Weather unit: {err}")));
        } else {
            self.weather_stationary = true;
            self.refresh_live_eval_from_weather();
            self.sync_weather_hero();
        }
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
        tx.focus("query", false);
    }

    pub fn open_weather_view(&mut self, tx: &mut Tx) {
        if !self.settings.evaluation.enable_weather
            || self.subview.is_some()
            || self.modal.is_open()
        {
            return;
        }
        let query = self.query.text.clone();
        let city = match crate::eval::live::detect_intent(&query, &self.settings.evaluation) {
            Some(crate::eval::live::LiveIntent::Weather { city }) => Some(city),
            _ if query.trim().is_empty() && self.selected_weather_card() => Some(String::new()),
            _ => None,
        };
        let Some(city) = city else {
            return;
        };
        if !city.is_empty() {
            let Some(place) = self
                .weather_cache
                .snapshot_for_city(&city)
                .map(|snapshot| snapshot.place.clone())
            else {
                return;
            };
            self.weather_selected = Some(place.clone());
            self.weather_cache.selected_location = Some(place);
            self.persist_weather_cache();
        }
        self.weather_return_query = query;
        self.weather_city_query = TextEdit::new("");
        self.weather_search_results.clear();
        self.weather_search_selected = 0;
        self.weather_search_pending = false;
        self.weather_search_error = None;
        self.weather_search_generation = self.weather_search_generation.wrapping_add(1);
        self.weather_error = None;
        self.weather_hero_prev = None;
        self.weather_hero_seen = self.displayed_weather_snapshot().map(|snapshot| {
            weather::display_temp_rounded(snapshot.current.temp_c, self.weather_display_imperial())
        });
        self.weather_stationary = false;
        self.open_subview(SubView::Weather, tx);
        self.ensure_selected_weather(false);
        self.invalidate_snapshot();
    }

    pub fn close_weather_view(&mut self, tx: &mut Tx) {
        if self.subview != Some(SubView::Weather) {
            return;
        }
        self.subview = None;
        self.weather_stationary = false;
        self.query = TextEdit::new(self.weather_return_query.clone());
        self.query.focused = true;
        let len = self.query.text.len();
        self.query.anchor = len;
        self.query.focus = len;
        self.weather_return_query.clear();
        self.weather_city_query = TextEdit::new("");
        self.weather_search_results.clear();
        self.weather_search_selected = 0;
        self.weather_search_pending = false;
        self.weather_search_error = None;
        self.weather_search_generation = self.weather_search_generation.wrapping_add(1);
        self.weather_error = None;
        self.weather_hero_prev = None;
        self.weather_hero_seen = None;
        self.reset_list_scroll();
        self.reset_preview_scroll();
        self.reset_panel_state();
        self.invalidate_snapshot();
        self.maybe_schedule_live_eval();
        self.recompute(true);
        tx.focus("query", false);
    }

    pub fn weather_search_active(&self) -> bool {
        self.subview == Some(SubView::Weather) && !self.weather_city_query.text.trim().is_empty()
    }

    pub(crate) fn selected_weather_card(&self) -> bool {
        self.selected_row()
            .and_then(|row| row.eval.as_ref())
            .is_some_and(|eval| {
                eval.module == crate::eval::EvalModule::Weather && !eval.is_loading()
            })
    }

    fn weather_space_opens_view(&self) -> bool {
        if !self.selected_weather_card() {
            return false;
        }
        let trimmed = self.query.text.trim();
        if trimmed.is_empty() {
            return true;
        }
        // Keep exact `weather`/`forecast` editable so `weather london` still types a separator.
        // Space opens the view while typing an incomplete weather prefix (`w`..`weathe`).
        let lower = trimmed.to_ascii_lowercase();
        if !"weather".starts_with(&lower) || lower.len() >= "weather".len() {
            return false;
        }
        matches!(
            crate::eval::live::detect_intent(&self.query.text, &self.settings.evaluation),
            Some(crate::eval::live::LiveIntent::Weather { city }) if city.is_empty()
        )
    }

    fn schedule_live_eval(&mut self, force: bool) {
        let q = self.query.text.clone();
        if self.scope != Scope::All {
            self.live_intent_active = false;
            let generation = self.live_eval_generation.wrapping_add(1);
            self.live_eval_generation = generation;
            if self.live_eval.is_some() || self.live_eval_intent.is_some() {
                self.invalidate_snapshot();
            }
            self.live_eval = None;
            self.live_eval_intent = None;
            if let Some(svc) = &self.live_eval_service {
                svc.cancel(generation);
            }
            return;
        }
        if q.trim().is_empty() {
            self.live_intent_active = false;
            let generation = self.live_eval_generation.wrapping_add(1);
            self.live_eval_generation = generation;
            if let Some(svc) = &self.live_eval_service {
                svc.cancel(generation);
            }
            let cached = if self.settings.evaluation.enable_weather {
                self.displayed_weather_snapshot()
            } else {
                None
            };
            if let Some(snapshot) = cached {
                let result = self.weather_result(&snapshot, "weather");
                self.live_eval_intent = Some(crate::eval::live::LiveIntent::Weather {
                    city: String::new(),
                });
                self.live_eval = Some(result);
            } else {
                self.live_eval = None;
                self.live_eval_intent = None;
            }
            if self.settings.evaluation.enable_weather {
                self.ensure_local_weather(force);
            }
            self.invalidate_snapshot();
            return;
        }
        let intent = crate::eval::live::detect_intent(&q, &self.settings.evaluation);
        self.live_intent_active = intent.is_some();
        if let Some(crate::eval::live::LiveIntent::Weather { city }) = &intent {
            let city = city.clone();
            self.schedule_weather_live_eval(&city, force);
            return;
        }
        if let Some(intent) = intent {
            // If typing more letters of the same intent (e.g. `wea` -> `weat` -> `weather`), keep
            // the existing loaded/loading card intact with zero flicker and no extra HTTP fetch.
            // Do not advance the generation here: an in-flight request for the same intent stays
            // valid, while forced refreshes and reopen flows advance it below.
            if !force && self.live_eval_intent.as_ref() == Some(&intent) && self.live_eval.is_some()
            {
                if let Some(cur) = &mut self.live_eval {
                    cur.raw_input = q;
                }
                self.invalidate_snapshot();
                return;
            }
            let generation = self.live_eval_generation.wrapping_add(1);
            self.live_eval_generation = generation;
            self.live_eval_intent = Some(intent.clone());
            self.live_eval = Some(crate::eval::live::loading_placeholder(&q, &intent));
            self.invalidate_snapshot();
            if let Some(svc) = &self.live_eval_service {
                svc.request(crate::eval::live::LiveRequest {
                    generation,
                    query: q,
                    intent,
                    default_location: self.settings.evaluation.default_location.clone(),
                    locale: self.locale.clone(),
                    force,
                });
            }
        } else {
            let generation = self.live_eval_generation.wrapping_add(1);
            self.live_eval_generation = generation;
            if self.live_eval.is_some() || self.live_eval_intent.is_some() {
                self.live_eval = None;
                self.live_eval_intent = None;
                self.invalidate_snapshot();
            }
            if let Some(svc) = &self.live_eval_service {
                svc.cancel(generation);
            }
        }
    }

    pub fn refresh_public_ip(&mut self, tx: &mut Tx) {
        let query = self.query.text.clone();
        let is_public_ip = crate::eval::live::detect_intent(&query, &self.settings.evaluation)
            .is_some_and(|intent| matches!(intent, crate::eval::live::LiveIntent::PublicIp));
        if self.scope != Scope::All || !is_public_ip {
            return;
        }
        self.schedule_live_eval(true);
        if self.visible {
            self.recompute(false);
        }
        tx.focus("query", false);
    }

    pub fn finish_live_eval(
        &mut self,
        generation: u64,
        _query: String,
        result: Result<crate::eval::EvaluationResult, String>,
        tx: &mut Tx,
    ) {
        if generation != self.live_eval_generation {
            return;
        }
        if !self.visible || self.scope != Scope::All {
            return;
        }
        self.animate_if_enabled(tx);
        match result {
            Ok(mut eval_res) => {
                eval_res.raw_input = self.query.text.clone();
                self.live_eval = Some(eval_res);
            }
            Err(err) => {
                self.live_eval = None;
                self.live_eval_intent = None;
                self.notice = Some(Notice::error(err));
            }
        }
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
    }

    pub fn toggle_eval_flag(&mut self, which: &str) {
        let before = self.settings.evaluation.clone();
        let eval = &mut self.settings.evaluation;
        match which {
            "highlight" => eval.syntax_highlighting = !eval.syntax_highlighting,
            "color" => eval.enable_color_conversion = !eval.enable_color_conversion,
            "weather" => eval.enable_weather = !eval.enable_weather,
            "travel" => eval.enable_travel_time = !eval.enable_travel_time,
            "public_ip" => eval.enable_public_ip = !eval.enable_public_ip,
            "sun" => eval.enable_sun = !eval.enable_sun,
            "air_quality" => eval.enable_air_quality = !eval.enable_air_quality,
            "holidays" => eval.enable_holidays = !eval.enable_holidays,
            "dns" => eval.enable_dns = !eval.enable_dns,
            "ctrl_enter" => {
                eval.ctrl_enter_action = match eval.ctrl_enter_action {
                    crate::eval::EvalCtrlEnter::Paste => crate::eval::EvalCtrlEnter::PutInSearchBar,
                    crate::eval::EvalCtrlEnter::PutInSearchBar => crate::eval::EvalCtrlEnter::Paste,
                };
            }
            _ => return,
        }
        if let Some(err) = self.persist_settings() {
            self.settings.evaluation = before;
            self.settings_notice = Some(Notice::error(format!(
                "Could not save evaluation settings: {err}"
            )));
        }
        // Reconcile any loaded or in-flight live card immediately: disabling a source clears it
        // and cancels its generation; enabling one starts a fresh lookup for the current query.
        self.maybe_schedule_live_eval();
        self.invalidate_snapshot();
        self.recompute(false);
    }

    pub fn apply_eval_settings(&mut self) {
        let rem_str = self.rem_base_draft.text.trim();
        let Some(rem_px) = rem_str
            .parse::<f64>()
            .ok()
            .filter(|px| px.is_finite() && (4.0..=128.0).contains(px))
        else {
            self.settings_notice = Some(Notice::error(
                "CSS rem base must be a number between 4 and 128 px",
            ));
            return;
        };
        let before_eval = self.settings.evaluation.clone();
        let before_locale = self.locale.clone();
        self.settings.evaluation.rem_base_px = rem_px;
        self.settings.evaluation.default_currency =
            self.eval_currency_draft.text.trim().to_ascii_uppercase();
        self.settings.evaluation.locale = self.eval_locale_draft.text.trim().to_owned();
        self.settings.evaluation.default_time_zone = self.eval_tz_draft.text.trim().to_owned();
        self.settings.evaluation.default_location = self.eval_location_draft.text.trim().to_owned();
        let live_inputs_changed = before_eval.default_location
            != self.settings.evaluation.default_location
            || before_eval.locale != self.settings.evaluation.locale;
        self.locale = crate::eval::LocaleFormat::resolve(
            &self.settings.evaluation.locale,
            &self.settings.evaluation.default_currency,
        );
        if let Some(err) = self.persist_settings() {
            self.settings.evaluation = before_eval;
            self.locale = before_locale;
            self.settings_notice = Some(Notice::error(format!(
                "Could not save evaluation settings: {err}"
            )));
            return;
        }
        if live_inputs_changed {
            // Force a fresh lookup so cards that depend on default_location or locale update.
            self.schedule_live_eval(true);
        } else {
            self.maybe_schedule_live_eval();
        }
        self.invalidate_snapshot();
        self.recompute(false);
        self.settings_notice = Some(Notice::success("Saved evaluation settings"));
    }

    pub fn toggle_startup(&mut self) {
        let next = !self.startup_enabled;
        match self.host.set_startup_enabled(next) {
            Ok(()) => {
                self.startup_enabled = next;
                self.settings_notice = Some(Notice::success(if next {
                    if cfg!(target_os = "linux") {
                        "Runecall will start automatically on sign-in"
                    } else {
                        "Runecall will start with Windows"
                    }
                } else {
                    if cfg!(target_os = "linux") {
                        "Removed Runecall from autostart"
                    } else {
                        "Removed Runecall from Windows startup"
                    }
                }));
            }
            Err(err) => self.settings_notice = Some(Notice::error(err)),
        }
    }

    pub fn set_lib_mode(&mut self, mode: LibAddMode, tx: &mut Tx) {
        self.lib_mode = mode;
        self.lib_name = TextEdit::new("");
        self.lib_target = TextEdit::new("");
        self.lib_extra = TextEdit::new("");
        self.settings_notice = None;
        if mode != LibAddMode::None {
            tx.focus_when_shown(
                if matches!(mode, LibAddMode::FileRoot | LibAddMode::FileExclude) {
                    "lib-target"
                } else {
                    "lib-name"
                },
                tx.by_keys(),
            );
        } else if self.settings_window_open {
            tx.focus_when_shown("lib-add-cmd", true);
        }
    }

    fn persist_library_catalog(&mut self) -> Result<(), String> {
        let result = match self.paths.commands.clone() {
            Some(path) => {
                let saved = crate::config::save_commands_file(
                    &path,
                    &self.catalog.commands,
                    &self.catalog.snippets,
                );
                if saved.is_ok() {
                    self.commands_mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
                    self.sync_entry_hotkeys();
                }
                saved
            }
            None => Err("commands.toml path unavailable".to_owned()),
        };
        // The in-memory catalog changed even if the save failed, so refresh search state too.
        self.invalidate_snapshot();
        self.recompute(false);
        result
    }

    pub fn submit_library_form(&mut self, tx: &mut Tx) {
        let name = self.lib_name.text.trim().to_owned();
        let target = self.lib_target.text.trim().to_owned();
        let extra = self.lib_extra.text.trim().to_owned();
        match self.lib_mode {
            LibAddMode::None => {}
            LibAddMode::Command => {
                if name.is_empty() || target.is_empty() {
                    self.settings_notice = Some(Notice::error("Name and URL/path are required"));
                    return;
                }
                let is_url = target.starts_with("http://") || target.starts_with("https://");
                let launch = if is_url {
                    LaunchTarget::Url(target)
                } else {
                    LaunchTarget::App {
                        path: PathBuf::from(target),
                        args: Vec::new(),
                    }
                };
                let id = format!("cmd:{}", crate::catalog::slugify(&name));
                let hotkey = self
                    .catalog
                    .commands
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| c.hotkey.clone())
                    .unwrap_or_default();
                self.catalog.commands.retain(|c| c.id != id);
                self.catalog.commands.push(crate::model::CommandEntry {
                    id,
                    name: name.clone(),
                    subtitle: extra,
                    keywords: vec![name.to_ascii_lowercase()],
                    target: launch,
                    quicklink: None,
                    hotkey,
                });
                match self.persist_library_catalog() {
                    Ok(()) => {
                        self.set_lib_mode(LibAddMode::None, tx);
                        self.settings_notice =
                            Some(Notice::success(format!("Added command “{name}”")));
                    }
                    Err(err) => self.settings_notice = Some(Notice::error(err)),
                }
            }
            LibAddMode::Quicklink => {
                if name.is_empty() || target.is_empty() || extra.is_empty() {
                    self.settings_notice = Some(Notice::error(
                        "Name, keyword pattern, and URL/path are required",
                    ));
                    return;
                }
                let quicklink = match crate::config::build_quicklink(&extra, &target) {
                    Ok(quicklink) => quicklink,
                    Err(err) => {
                        self.settings_notice = Some(Notice::error(err));
                        return;
                    }
                };
                let launch = if quicklink.url_template.contains("://") {
                    LaunchTarget::Url(quicklink.url_template.clone())
                } else {
                    LaunchTarget::App {
                        path: PathBuf::from(&quicklink.url_template),
                        args: Vec::new(),
                    }
                };
                let id = format!("cmd:{}", crate::catalog::slugify(&name));
                let hotkey = self
                    .catalog
                    .commands
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| c.hotkey.clone())
                    .unwrap_or_default();
                self.catalog.commands.retain(|c| c.id != id);
                self.catalog.commands.push(crate::model::CommandEntry {
                    id,
                    name: name.clone(),
                    subtitle: extra.clone(),
                    keywords: vec![
                        extra
                            .split_whitespace()
                            .next()
                            .unwrap_or("")
                            .to_ascii_lowercase(),
                    ],
                    target: launch,
                    quicklink: Some(quicklink),
                    hotkey,
                });
                match self.persist_library_catalog() {
                    Ok(()) => {
                        self.set_lib_mode(LibAddMode::None, tx);
                        self.settings_notice =
                            Some(Notice::success(format!("Added quicklink “{name}”")));
                    }
                    Err(err) => self.settings_notice = Some(Notice::error(err)),
                }
            }
            LibAddMode::Snippet => {
                if name.is_empty() || target.is_empty() {
                    self.settings_notice =
                        Some(Notice::error("Name and snippet text are required"));
                    return;
                }
                let id = format!("snippet:{}", crate::catalog::slugify(&name));
                let hotkey = self
                    .catalog
                    .snippets
                    .iter()
                    .find(|s| s.id == id)
                    .map(|s| s.hotkey.clone())
                    .unwrap_or_default();
                let is_pattern = extra.contains(char::is_whitespace) || extra.contains(['{', '}']);
                let snippet = match crate::config::build_snippet_entry(
                    &name,
                    (!is_pattern && !extra.is_empty()).then_some(extra.as_str()),
                    is_pattern.then_some(extra.as_str()),
                    &target,
                    &hotkey,
                ) {
                    Ok(snippet) => snippet,
                    Err(err) => {
                        self.settings_notice = Some(Notice::error(err));
                        return;
                    }
                };
                self.catalog.snippets.retain(|s| s.id != id);
                self.catalog.snippets.push(snippet);
                match self.persist_library_catalog() {
                    Ok(()) => {
                        self.set_lib_mode(LibAddMode::None, tx);
                        self.settings_notice =
                            Some(Notice::success(format!("Saved snippet “{name}”")));
                    }
                    Err(err) => self.settings_notice = Some(Notice::error(err)),
                }
            }
            LibAddMode::FileRoot => {
                if target.is_empty() {
                    self.settings_notice = Some(Notice::error("Folder path is required"));
                    return;
                }
                let Some(path) = crate::path_browse::expand_user_path(&target) else {
                    self.settings_notice = Some(Notice::error(
                        "Enter an absolute folder path (for example C:\\ or ~\\Documents)",
                    ));
                    return;
                };
                if !self.host.path_is_dir(&path) {
                    self.settings_notice =
                        Some(Notice::error(format!("Folder does not exist: {target}")));
                    return;
                }
                let display_path = path.to_string_lossy().into_owned();
                let already_indexed = self
                    .settings
                    .file_search_roots
                    .iter()
                    .any(|root| crate::file_index::same_root(Path::new(root), &path))
                    || crate::file_index::default_root_entries()
                        .iter()
                        .any(|root| crate::file_index::same_root(&root.path, &path));
                let pushed = !already_indexed;
                let previous_specific = self.settings.file_search_specific_folders;
                if pushed {
                    self.settings.file_search_roots.push(display_path.clone());
                }
                // A configured folder only takes effect with specific-folder indexing on;
                // enable it so the add action has an immediate result.
                self.settings.file_search_specific_folders = true;
                if let Some(err) = self.persist_settings() {
                    if pushed
                        && self.settings.file_search_roots.last().map(String::as_str)
                            == Some(display_path.as_str())
                    {
                        self.settings.file_search_roots.pop();
                    }
                    self.settings.file_search_specific_folders = previous_specific;
                    self.settings_notice = Some(Notice::error(err));
                    return;
                }
                self.start_file_index();
                self.set_lib_mode(LibAddMode::None, tx);
                self.settings_notice = Some(Notice::success(if already_indexed {
                    format!("Folder already indexed: {display_path}")
                } else {
                    format!("Added folder {display_path}")
                }));
            }
            LibAddMode::FileExclude => {
                if target.is_empty() {
                    self.settings_notice = Some(Notice::error("Folder path is required"));
                    return;
                }
                let Some(path) = crate::path_browse::expand_user_path(&target) else {
                    self.settings_notice = Some(Notice::error(
                        "Enter an absolute folder path (for example C:\\flutter or ~\\Downloads)",
                    ));
                    return;
                };
                if !self.host.path_is_dir(&path) {
                    self.settings_notice =
                        Some(Notice::error(format!("Folder does not exist: {target}")));
                    return;
                }
                let display_path = path.to_string_lossy().into_owned();
                let already_excluded = self
                    .settings
                    .file_search_excludes
                    .iter()
                    .any(|root| crate::file_index::same_root(Path::new(root), &path));
                if !already_excluded {
                    self.settings
                        .file_search_excludes
                        .push(display_path.clone());
                }
                if let Some(err) = self.persist_settings() {
                    if !already_excluded
                        && self
                            .settings
                            .file_search_excludes
                            .last()
                            .map(String::as_str)
                            == Some(display_path.as_str())
                    {
                        self.settings.file_search_excludes.pop();
                    }
                    self.settings_notice = Some(Notice::error(err));
                    return;
                }
                self.start_file_index();
                self.set_lib_mode(LibAddMode::None, tx);
                self.settings_notice = Some(Notice::success(if already_excluded {
                    format!("Folder already excluded: {display_path}")
                } else {
                    format!("Excluded folder {display_path}")
                }));
            }
        }
    }

    pub fn remove_library_command(&mut self, id: &str) {
        self.catalog.commands.retain(|c| c.id != id);
        if let Err(err) = self.persist_library_catalog() {
            self.settings_notice = Some(Notice::error(err));
        } else {
            self.settings_notice = Some(Notice::info("Removed command"));
        }
    }

    pub fn remove_library_snippet(&mut self, id: &str) {
        self.catalog.snippets.retain(|s| s.id != id);
        if let Err(err) = self.persist_library_catalog() {
            self.settings_notice = Some(Notice::error(err));
        } else {
            self.settings_notice = Some(Notice::info("Removed snippet"));
        }
    }

    pub fn remove_file_root(&mut self, index: usize) {
        if index >= self.settings.file_search_roots.len() {
            return;
        }
        self.settings.file_search_roots.remove(index);
        if let Some(err) = self.persist_settings() {
            self.settings_notice = Some(Notice::error(err));
            return;
        }
        self.start_file_index();
        self.settings_notice = Some(Notice::info("Removed file search folder"));
    }

    pub fn remove_file_exclude(&mut self, index: usize) {
        if index >= self.settings.file_search_excludes.len() {
            return;
        }
        self.settings.file_search_excludes.remove(index);
        if let Some(err) = self.persist_settings() {
            self.settings_notice = Some(Notice::error(err));
            return;
        }
        self.start_file_index();
        self.settings_notice = Some(Notice::info("Removed excluded folder"));
    }

    pub fn toggle_file_search_include_system(&mut self) {
        self.settings.file_search_include_system = !self.settings.file_search_include_system;
        if let Some(err) = self.persist_settings() {
            self.settings_notice = Some(Notice::error(err));
        }
        self.start_file_index();
    }

    pub fn toggle_file_search(&mut self) {
        self.settings.file_search = !self.settings.file_search;
        if let Some(err) = self.persist_settings() {
            self.settings_notice = Some(Notice::error(err));
        }
        self.start_file_index();
    }

    pub fn toggle_file_search_index_drives(&mut self) {
        self.settings.file_search_index_drives = !self.settings.file_search_index_drives;
        if let Some(err) = self.persist_settings() {
            self.settings_notice = Some(Notice::error(err));
        }
        self.start_file_index();
    }

    pub fn toggle_file_search_drive(&mut self, root: &Path) {
        if !self.settings.file_search_index_drives {
            self.settings.file_search_index_drives = true;
            self.settings.file_search_disabled_drives = self
                .system_drives
                .iter()
                .filter(|drive| !crate::file_index::same_root(drive, root))
                .map(|drive| drive.to_string_lossy().into_owned())
                .collect();
        } else {
            let enabled = crate::file_index::drive_enabled(&self.settings, root);
            if enabled {
                if !self
                    .settings
                    .file_search_disabled_drives
                    .iter()
                    .any(|disabled| crate::file_index::same_root(Path::new(disabled.trim()), root))
                {
                    self.settings
                        .file_search_disabled_drives
                        .push(root.to_string_lossy().into_owned());
                }
            } else {
                self.settings
                    .file_search_disabled_drives
                    .retain(|disabled| {
                        !disabled.trim().is_empty()
                            && !crate::file_index::same_root(Path::new(disabled.trim()), root)
                    });
            }
        }
        if let Some(err) = self.persist_settings() {
            self.settings_notice = Some(Notice::error(err));
        }
        self.start_file_index();
    }

    pub fn toggle_file_search_specific_folders(&mut self) {
        self.settings.file_search_specific_folders = !self.settings.file_search_specific_folders;
        if let Some(err) = self.persist_settings() {
            self.settings_notice = Some(Notice::error(err));
        }
        self.start_file_index();
    }

    pub fn toggle_ocr_images(&mut self) {
        self.settings.ocr_images = !self.settings.ocr_images;
        if let Some(err) = self.persist_settings() {
            self.settings_notice = Some(Notice::error(err));
        }
        if self.settings.ocr_images {
            self.ensure_clipboard_ocr();
        } else {
            self.ocr_pending.clear();
            self.ocr_failed.clear();
            if self.clipboard.clear_ocr_text() {
                self.host.clipboard_command(ClipboardCommand::Persist);
            }
        }
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
    }

    pub fn toggle_include_noise(&mut self) {
        self.settings.include_start_menu_noise = !self.settings.include_start_menu_noise;
        if let Some(err) = self.persist_settings() {
            self.settings_notice = Some(Notice::error(err));
        }
        self.invalidate_snapshot();
        self.recompute(false);
    }

    pub fn toggle_web_fallback(&mut self) {
        self.settings.web_fallback = !self.settings.web_fallback;
        if let Some(err) = self.persist_settings() {
            self.settings_notice = Some(Notice::error(err));
        }
        self.invalidate_snapshot();
        self.recompute(false);
    }

    pub fn toggle_run_command_fallback(&mut self) {
        self.settings.run_command_fallback = !self.settings.run_command_fallback;
        if let Some(err) = self.persist_settings() {
            self.settings_notice = Some(Notice::error(err));
        }
        self.invalidate_snapshot();
        self.recompute(false);
    }

    pub fn toggle_close_on_focus_loss(&mut self) {
        self.settings.close_on_focus_loss = !self.settings.close_on_focus_loss;
        if let Some(err) = self.persist_settings() {
            self.settings_notice = Some(Notice::error(err));
        } else {
            self.settings_notice = Some(Notice::info(if self.settings.close_on_focus_loss {
                "Close on focus loss enabled"
            } else {
                "Close on focus loss disabled"
            }));
        }
    }

    fn activate_aero_backdrop(&mut self, tx: &mut Tx) {
        self.aero.reset();
        if crate::theme::animated_backdrop_enabled() && !self.settings.reduced_motion {
            tx.prewarm_shader(crate::aero::shader_spec());
            tx.request_poll();
        }
    }

    pub fn toggle_reduced_motion(&mut self, tx: &mut Tx) {
        self.settings.reduced_motion = !self.settings.reduced_motion;
        self.host.set_reduced_motion(self.settings.reduced_motion);
        self.sync_plugin_status_ticker();
        self.activate_aero_backdrop(tx);
        if let Some(err) = self.persist_settings() {
            self.settings_notice = Some(Notice::error(err));
        }
    }

    /// Advances the Frutiger Aero elapsed animation time (`Live<f32>`) from the monotonic
    /// `AppSpec::poll` wall clock once the shader reports ready, starting smoothly from `0.0`
    /// matching the embedded first-frame PNG and resuming reliably after dismiss/reshow cycles.
    ///
    /// While the pipeline is still compiling (`ShaderStatus::Pending`) on a non-software renderer,
    /// schedules a short wake so polling starts ticking as soon as compilation settles. Skips
    /// waking on permanent `SoftwareCpu` fallback so software rendering stays idle.
    pub fn poll_aero_animation(&mut self, now: f64, tx: &mut Tx) {
        if !self.visible
            || !crate::theme::animated_backdrop_enabled()
            || self.settings.reduced_motion
            || self.aero.software_cpu.get()
        {
            return;
        }
        match self.aero.shader_status.get() {
            rune::ShaderStatus::Ready => {
                self.aero.advance(now);
            }
            rune::ShaderStatus::Pending => {
                tx.wake_after(std::time::Duration::from_millis(16));
            }
            rune::ShaderStatus::Failed => {}
        }
    }

    // ---- Appearance -------------------------------------------------------------------------

    fn apply_appearance(&mut self) {
        crate::theme::set_appearance(
            &self.settings.theme,
            self.settings.panel_opacity,
            self.settings.font_scale,
            self.settings.acrylic_material,
        );
    }

    fn persist_appearance_change(&mut self, tx: &mut Tx) {
        self.apply_appearance();
        if let Some(err) = self.persist_settings() {
            self.settings_notice = Some(Notice::error(format!(
                "Could not save appearance settings: {err}"
            )));
        }
        self.invalidate_snapshot();
        self.recompute(false);
        if self.subview.is_none() && !self.in_settings_window(tx) {
            tx.focus("query", false);
        }
    }

    pub fn set_theme_preset(&mut self, theme: &str, tx: &mut Tx) {
        let key = crate::theme::ThemePreset::from_key(theme).key();
        if self.settings.theme == key {
            return;
        }
        self.settings.theme = key.to_owned();
        self.persist_appearance_change(tx);
        self.activate_aero_backdrop(tx);
    }

    fn appearance_committed_value(&self, field: AppearanceField) -> u8 {
        match field {
            AppearanceField::PanelOpacity => self.settings.panel_opacity,
            AppearanceField::FontScale => self.settings.font_scale,
        }
    }

    fn appearance_draft_mut(&mut self, field: AppearanceField) -> &mut TextEdit {
        match field {
            AppearanceField::PanelOpacity => &mut self.panel_opacity_draft,
            AppearanceField::FontScale => &mut self.font_scale_draft,
        }
    }

    fn appearance_draft(&self, field: AppearanceField) -> &TextEdit {
        match field {
            AppearanceField::PanelOpacity => &self.panel_opacity_draft,
            AppearanceField::FontScale => &self.font_scale_draft,
        }
    }

    pub fn appearance_field_active(&self, field: AppearanceField) -> bool {
        self.appearance_edit_field == Some(field)
    }

    pub fn sync_appearance_drafts(&mut self) {
        let opacity = self.settings.panel_opacity.to_string();
        let scale = self.settings.font_scale.to_string();
        self.panel_opacity_draft = TextEdit::new(opacity);
        self.font_scale_draft = TextEdit::new(scale);
        self.appearance_edit_field = None;
        self.appearance_replace_pending = false;
        self.appearance_select_all_pending = false;
    }

    /// Focus gained selects the whole value for type-to-replace; focus lost commits it.
    pub fn appearance_focus_changed(&mut self, field: AppearanceField, focused: bool, tx: &mut Tx) {
        if focused {
            let value = self.appearance_committed_value(field).to_string();
            let draft = self.appearance_draft_mut(field);
            draft.text = value;
            draft.anchor = 0;
            draft.focus = draft.text.len();
            self.appearance_edit_field = Some(field);
            self.appearance_replace_pending = true;
            self.appearance_select_all_pending = true;
        } else if self.appearance_edit_field == Some(field) {
            self.commit_appearance_field(field, tx);
        }
    }

    pub fn cancel_appearance_field(&mut self, field: AppearanceField) {
        let value = self.appearance_committed_value(field).to_string();
        let draft = self.appearance_draft_mut(field);
        draft.text = value;
        let len = draft.text.len();
        draft.anchor = len;
        draft.focus = len;
        self.appearance_edit_field = None;
        self.appearance_replace_pending = false;
        self.appearance_select_all_pending = false;
    }

    pub fn commit_appearance_field(&mut self, field: AppearanceField, tx: &mut Tx) {
        let raw = self.appearance_draft(field).text.trim().to_owned();
        let current = self.appearance_committed_value(field);
        let (min, max) = field.bounds();
        let next = raw
            .parse::<u16>()
            .ok()
            .map(|value| value.clamp(u16::from(min), u16::from(max)) as u8)
            .unwrap_or(current);
        let normalized = next.to_string();
        let draft = self.appearance_draft_mut(field);
        draft.text = normalized;
        let len = draft.text.len();
        draft.anchor = len;
        draft.focus = len;
        self.appearance_edit_field = None;
        // Keep the next typed digit replacing the whole locked value while focus remains.
        self.appearance_replace_pending = true;
        self.appearance_select_all_pending = false;
        if next == current {
            return;
        }
        match field {
            AppearanceField::PanelOpacity => self.settings.panel_opacity = next,
            AppearanceField::FontScale => self.settings.font_scale = next,
        }
        self.persist_appearance_change(tx);
    }

    /// Keep pasted or externally inserted text digits-only, at most three digits.
    pub fn appearance_draft_changed(&mut self, field: AppearanceField) {
        let sanitized: String = self
            .appearance_draft(field)
            .text
            .chars()
            .filter(char::is_ascii_digit)
            .take(3)
            .collect();
        let draft = self.appearance_draft_mut(field);
        if draft.text != sanitized {
            draft.text = sanitized;
        }
        let len = draft.text.len();
        draft.anchor = len;
        draft.focus = len;
        self.appearance_edit_field = Some(field);
        self.appearance_replace_pending = false;
        self.appearance_select_all_pending = false;
    }

    pub fn appearance_selection_changed(&mut self, field: AppearanceField) {
        if self.appearance_edit_field != Some(field) {
            return;
        }
        // A pointer press focuses the field and then places the click caret. Keep the whole-value
        // selection that focus gained so clicking a field still types to replace.
        if self.appearance_select_all_pending {
            let draft = self.appearance_draft_mut(field);
            draft.anchor = 0;
            draft.focus = draft.text.len();
            self.appearance_replace_pending = true;
            self.appearance_select_all_pending = false;
            return;
        }
        let draft = self.appearance_draft(field);
        let len = draft.text.len();
        let start = draft.anchor.min(draft.focus).min(len);
        let end = draft.anchor.max(draft.focus).min(len);
        // Keep quick-replace only while the whole value is selected; caret moves edit in place.
        self.appearance_replace_pending = len > 0 && start == 0 && end == len;
    }

    fn appearance_type_digit(&mut self, field: AppearanceField, digit: char) {
        if self.appearance_edit_field != Some(field) {
            self.appearance_edit_field = Some(field);
            self.appearance_replace_pending = true;
        }
        let replace = self.appearance_replace_pending;
        let draft = self.appearance_draft_mut(field);
        let len = draft.text.len();
        let (start, end) = if replace {
            (0, len)
        } else {
            let mut start = draft.anchor.min(draft.focus).min(len);
            let mut end = draft.anchor.max(draft.focus).min(len);
            while !draft.text.is_char_boundary(start) {
                start -= 1;
            }
            while !draft.text.is_char_boundary(end) {
                end += 1;
            }
            (start, end)
        };
        if !replace && len - (end - start) >= 3 {
            return;
        }
        let mut next = String::with_capacity(len + 1);
        next.push_str(&draft.text[..start]);
        next.push(digit);
        next.push_str(&draft.text[end..]);
        draft.text = next;
        let caret = start + digit.len_utf8();
        draft.anchor = caret;
        draft.focus = caret;
        self.appearance_replace_pending = false;
        self.appearance_select_all_pending = false;
    }

    pub fn handle_appearance_number_key(
        &mut self,
        field: AppearanceField,
        ev: &KeyEvent,
        tx: &mut Tx,
    ) -> bool {
        let shortcut = ev.mods.ctrl || ev.mods.cmd;
        if ev.mods.alt {
            return false;
        }
        if shortcut {
            if let Some(ch) = match &ev.key {
                Key::Command(c) => Some(*c),
                Key::Text(t) if t.chars().count() == 1 => t.chars().next(),
                _ => None,
            } && ch.eq_ignore_ascii_case(&'a')
            {
                self.appearance_edit_field = Some(field);
                self.appearance_replace_pending = true;
            }
            self.appearance_select_all_pending = false;
            return false;
        }
        if ev.key == Key::Enter {
            self.commit_appearance_field(field, tx);
            return true;
        }
        if ev.key == Key::Escape {
            self.cancel_appearance_field(field);
            return true;
        }
        if ev.mods.shift
            && matches!(
                ev.key,
                Key::Left | Key::Right | Key::Home | Key::End | Key::Up | Key::Down
            )
        {
            self.appearance_replace_pending = false;
            self.appearance_select_all_pending = false;
            return false;
        }
        if matches!(
            ev.key,
            Key::Left | Key::Right | Key::Home | Key::End | Key::Up | Key::Down | Key::Tab
        ) {
            self.appearance_replace_pending = false;
            self.appearance_select_all_pending = false;
            return false;
        }
        if matches!(ev.key, Key::Backspace | Key::Delete) {
            if self.appearance_edit_field != Some(field) {
                self.appearance_edit_field = Some(field);
                self.appearance_replace_pending = true;
            }
            if self.appearance_replace_pending {
                let draft = self.appearance_draft_mut(field);
                draft.text.clear();
                draft.anchor = 0;
                draft.focus = 0;
                self.appearance_replace_pending = false;
                self.appearance_select_all_pending = false;
                return true;
            }
            return false;
        }
        let digit = match &ev.key {
            Key::Text(t) if !ev.mods.shift && t.chars().count() == 1 => {
                t.chars().next().filter(char::is_ascii_digit)
            }
            Key::Command(c) if !ev.mods.shift && c.is_ascii_digit() => Some(*c),
            _ => None,
        };
        if let Some(digit) = digit {
            self.appearance_type_digit(field, digit);
            return true;
        }
        matches!(ev.key, Key::Text(_) | Key::Command(_))
    }

    pub fn reset_appearance_sizes(&mut self, tx: &mut Tx) {
        let defaults = (
            crate::theme::DEFAULT_PANEL_OPACITY,
            crate::theme::DEFAULT_FONT_SCALE,
        );
        if (self.settings.panel_opacity, self.settings.font_scale) == defaults {
            self.sync_appearance_drafts();
            return;
        }
        self.settings.panel_opacity = defaults.0;
        self.settings.font_scale = defaults.1;
        self.persist_appearance_change(tx);
        self.sync_appearance_drafts();
    }

    pub fn toggle_acrylic_material(&mut self, tx: &mut Tx) {
        // Light themes always render a solid tint; keep the stored preference for dark themes.
        if crate::theme::ThemePreset::from_key(&self.settings.theme).is_light() {
            return;
        }
        self.settings.acrylic_material = !self.settings.acrylic_material;
        self.persist_appearance_change(tx);
    }

    pub fn toggle_auto_update(&mut self) {
        self.settings.auto_update = !self.settings.auto_update;
        if let Some(err) = self.persist_settings() {
            self.settings_notice = Some(Notice::error(err));
        }
    }

    /// Start the launch auto-check (its HUD only appears once the delayed check begins).
    pub fn start_auto_update_check(&mut self) {
        if !self.settings.auto_update {
            return;
        }
        self.update_manual = false;
        self.update_installing = false;
        self.host.check_for_updates(false);
    }

    pub fn check_for_updates(&mut self, tx: &mut Tx) {
        if self.update_installing {
            return;
        }
        // An explicit check covers both the app and verified Marketplace plugins. The plugin
        // starter attaches to an in-flight registry request rather than fetching twice.
        self.start_manual_plugin_update_check(tx);
        if self.update_checking {
            if !self.update_manual {
                self.update_manual = true;
                self.update_status = Some("Update check already running...".to_owned());
                self.host.show_hud_for(
                    "Already checking for updates",
                    "",
                    crate::hud::UPDATE_TOAST_DURATION,
                );
            }
            return;
        }
        self.update_checking = true;
        self.update_manual = true;
        self.update_status = Some("Checking GitHub Releases...".to_owned());
        self.host.check_for_updates(true);
    }

    pub fn on_update_event(&mut self, event: crate::updater::UpdateCheckEvent, tx: &mut Tx) {
        use crate::updater::UpdateCheckEvent;
        match event {
            UpdateCheckEvent::Checking => {
                self.update_checking = true;
                self.update_installing = false;
                self.update_status = Some("Checking GitHub Releases...".to_owned());
                self.host.show_hud_for(
                    "Checking for updates...",
                    "GitHub Releases",
                    crate::hud::UPDATE_TOAST_DURATION,
                );
            }
            UpdateCheckEvent::Installing(ver) => {
                let ver = ver.trim().trim_start_matches('v').to_owned();
                self.update_checking = false;
                self.update_installing = true;
                self.update_status = Some(format!("Installing v{ver}..."));
                if let Some(path) = &self.paths.pending_update
                    && let Err(err) = crate::updater::write_pending_update(path, &ver)
                {
                    eprintln!("runecall: could not write pending update marker: {err}");
                }
                self.host.show_hud_for(
                    &format!("Installing v{ver}..."),
                    "Restarting automatically",
                    crate::hud::UPDATE_TOAST_DURATION,
                );
                let _ = tx;
            }
            UpdateCheckEvent::Launched => {
                if self.timers.active_count() > 0 {
                    self.persist_timers();
                }
                self.quit_application();
            }
            UpdateCheckEvent::Finished(result) => self.finish_update_check(result, tx),
        }
    }

    pub fn finish_update_check(&mut self, result: crate::updater::UpdateCheckResult, _tx: &mut Tx) {
        use crate::updater::UpdateCheckResult;
        self.update_checking = false;
        let manual = self.update_manual;
        let installing = self.update_installing;
        let already_checking = matches!(&result, UpdateCheckResult::AlreadyChecking);
        // A manual click that collides with an in-flight auto check should still report that
        // check's terminal result as a manual outcome. An in-flight install keeps its own
        // Installing status/HUD and its launch-failure handling instead.
        let preserve_manual = already_checking && manual && !installing;
        match result {
            UpdateCheckResult::UpToDate(ver) => {
                self.update_installing = false;
                let ver = ver.trim().trim_start_matches('v');
                if manual {
                    self.update_status = Some(format!("Up to date (v{ver})"));
                    self.host.show_hud_for(
                        "Up to date",
                        &format!("Runecall v{ver}"),
                        crate::hud::UPDATE_TOAST_DURATION,
                    );
                } else {
                    self.update_status = None;
                }
            }
            UpdateCheckResult::SkippedLocalBuild => {
                self.update_installing = false;
                if manual {
                    self.update_status = Some("Skipped on local Cargo build".to_owned());
                    self.host.show_hud_for(
                        "Update check skipped",
                        "Local Cargo build",
                        crate::hud::UPDATE_TOAST_DURATION,
                    );
                } else {
                    self.update_status = None;
                }
            }
            UpdateCheckResult::SkippedUnsupportedInstall(reason) => {
                self.update_installing = false;
                if manual {
                    self.update_status = Some(format!("Update skipped: {reason}"));
                    self.host.show_hud_for(
                        "Update check skipped",
                        &reason,
                        crate::hud::UPDATE_TOAST_DURATION,
                    );
                } else {
                    self.update_status = None;
                }
            }
            UpdateCheckResult::AlreadyChecking => {
                if !installing {
                    if manual {
                        self.update_status = Some("Update check already running...".to_owned());
                        self.host.show_hud_for(
                            "Already checking for updates",
                            "",
                            crate::hud::UPDATE_TOAST_DURATION,
                        );
                    } else {
                        self.update_status = None;
                    }
                }
            }
            UpdateCheckResult::Failed(err) => {
                self.update_installing = false;
                if let Some(path) = &self.paths.pending_update
                    && installing
                {
                    crate::updater::clear_pending_update(path);
                }
                if manual || installing {
                    self.update_status = Some(format!("Update failed: {err}"));
                    let title = if installing {
                        "Could not install update"
                    } else {
                        "Could not check for updates"
                    };
                    self.host
                        .show_hud_for(title, &err, crate::hud::UPDATE_TOAST_DURATION);
                } else {
                    self.update_status = None;
                }
            }
        }
        if !preserve_manual {
            self.update_manual = false;
        }
    }

    /// Show the post-update HUD when the pending marker matches the running version.
    pub fn report_updated_on_launch(&mut self) {
        let Some(path) = self.paths.pending_update.clone() else {
            return;
        };
        if let Some(version) = crate::updater::take_pending_update(&path, crate::model::APP_VERSION)
        {
            self.host.show_hud_for(
                &format!("Updated to version {version}"),
                "Runecall restarted",
                crate::hud::UPDATE_TOAST_DURATION,
            );
        }
    }

    pub fn remove_alias(&mut self, id: &str) {
        if self.local.aliases.remove(id).is_some() {
            self.persist_local();
            self.invalidate_snapshot();
            self.refresh_applications_visible();
            self.recompute(false);
            self.settings_notice = Some(Notice::info("Removed alias"));
        }
    }

    pub fn managed_aliases(&self) -> ManagedAliasList {
        if let Some(cached) = self
            .managed_lists_cache
            .read()
            .unwrap_or_else(|err| err.into_inner())
            .aliases
            .as_ref()
        {
            return Arc::clone(cached);
        }
        let mut labels: HashMap<&str, &str> = HashMap::new();
        for app in &self.catalog.apps {
            labels.insert(app.id.as_str(), app.name.as_str());
        }
        for command in &self.catalog.commands {
            labels.insert(command.id.as_str(), command.name.as_str());
        }
        for snippet in &self.catalog.snippets {
            labels.insert(snippet.id.as_str(), snippet.name.as_str());
        }
        let aliases = Arc::new(
            self.local
                .aliases
                .iter()
                .map(|(id, alias)| {
                    let label = labels
                        .get(id.as_str())
                        .map(|label| (*label).to_owned())
                        .unwrap_or_else(|| id.clone());
                    (id.clone(), alias.clone(), label)
                })
                .collect::<Vec<_>>(),
        );
        let mut cache = self
            .managed_lists_cache
            .write()
            .unwrap_or_else(|err| err.into_inner());
        if let Some(existing) = &cache.aliases {
            Arc::clone(existing)
        } else {
            cache.aliases = Some(Arc::clone(&aliases));
            aliases
        }
    }

    pub fn tray_open_settings(&mut self, tx: &mut Tx) {
        self.open_settings_window(Some(SettingsTab::General), tx);
    }

    pub fn open_subview(&mut self, view: SubView, tx: &mut Tx) {
        let previous = self.subview;
        if self.subview == Some(SubView::ScriptOutput) && view != SubView::ScriptOutput {
            self.abort_script_view();
        }
        self.reset_panel_state();
        self.subview = Some(view);
        self.notice = None;
        self.reset_settings_scroll();
        self.reset_eval_hist_scroll();
        self.reset_palette_scroll();
        self.palette_selected = 0;
        if view == SubView::ScreenOcr || previous == Some(SubView::ScreenOcr) {
            self.reset_screen_ocr_scroll();
        }
        self.rebuild_entries();
        self.refresh_panel_actions();
        match view {
            SubView::HiddenPinned => {
                let key = self.hidden_pinned_initial_focus_key();
                tx.focus_when_shown(key, true);
            }
            SubView::EvalHistory => {
                let key = self.eval_history_initial_focus_key();
                tx.focus_when_shown(key, true);
            }
            SubView::ScriptOutput => {
                if let Some(key) = self.script_output_initial_focus_key() {
                    tx.focus_when_shown(key, true);
                } else {
                    tx.focus("query", false);
                }
            }
            // These keep the query focused so their existing Enter shortcuts stay unchanged.
            SubView::ScreenOcr | SubView::ColorPalette | SubView::Weather | SubView::Plugin => {
                tx.focus("query", false)
            }
        }
    }

    pub fn close_subview(&mut self, tx: &mut Tx) {
        if self.subview == Some(SubView::Weather) {
            self.close_weather_view(tx);
            return;
        }
        if self.subview == Some(SubView::Plugin) {
            self.plugin_view = None;
            self.plugin_form_edits.clear();
        }
        if self.subview == Some(SubView::ScriptOutput) {
            self.abort_script_view();
        }
        if self.subview.take().is_some() {
            self.reset_list_scroll();
            self.reset_preview_scroll();
            self.reset_settings_scroll();
            self.reset_eval_hist_scroll();
            self.reset_palette_scroll();
            self.palette_selected = 0;
            self.reset_script_scroll();
            self.reset_screen_ocr_scroll();
            self.rebuild_entries();
            self.refresh_panel_actions();
            if self.snapshot_dirty {
                // Background ticks (for example a timer completing while a subview was open)
                // can invalidate the snapshot without recomputing while the subview is shown.
                // Entries/panel state are refreshed above so async recompute does not show a
                // stale headerless frame while the worker runs.
                self.recompute(false);
            }
            tx.focus("query", false);
        }
    }

    fn subview_submit(&mut self, tx: &mut Tx) {
        if self.subview == Some(SubView::Weather) {
            if self.weather_search_active() {
                self.select_weather_search_result(tx);
            } else {
                tx.focus("query", false);
            }
            return;
        }
        if self.subview == Some(SubView::ColorPalette) {
            self.copy_palette_color(self.palette_selected, tx);
            return;
        }
        if self.subview == Some(SubView::ScreenOcr)
            && matches!(
                self.screen_ocr,
                Some(crate::screen_ocr::ScreenOcrOutcome::Text(_))
            )
        {
            self.copy_screen_ocr_text_and_close(tx);
            return;
        }
        // Settings rows are pointer-activated; Enter on the empty query simply keeps the view.
        tx.focus("query", false);
    }

    // ---- Timers, stopwatch, Pomodoro --------------------------------------------------------

    pub fn persist_timers(&mut self) {
        if !self.timers_writable {
            return;
        }
        let Some(path) = self.paths.timers.clone() else {
            return;
        };
        if let Err(err) = self.timers.save_file(&path, self.now) {
            eprintln!("runecall: timers: {err}");
        }
    }

    pub fn advance_timers(&mut self, seconds: u64, tx: &mut Tx) {
        let active_before = self.timers.has_running() || self.timers.active_count() > 0;
        let mut notifications = if seconds == 0 {
            Vec::new()
        } else {
            self.timers.advance(seconds)
        };
        let reminder_notifications = self.timers.advance_reminders(self.now);
        notifications.extend(reminder_notifications);
        if active_before || !notifications.is_empty() {
            self.invalidate_snapshot();
        }
        if !notifications.is_empty() {
            self.persist_timers();
            self.timer_save_ticks = 0;
            for note in &notifications {
                self.host.notify(&note.title, &note.body);
            }
            if self.visible {
                self.notice = notifications
                    .first()
                    .map(|n| Notice::success(format!("{}: {}", n.title, n.body)));
            }
        } else if self.timers.has_running() {
            self.timer_save_ticks = self.timer_save_ticks.saturating_add(1);
            if self.timer_save_ticks >= 5 {
                self.timer_save_ticks = 0;
                self.persist_timers();
            }
        }
        let reminder_preview_active = matches!(self.scope, Scope::All | Scope::System)
            && crate::timers::parse_reminder_query(&self.query.text, self.now).is_some();
        if self.visible && (active_before || reminder_preview_active) && self.subview.is_none() {
            let shows_timers = matches!(self.scope, Scope::All | Scope::System)
                && (self.query.text.trim().is_empty()
                    || crate::timers::parse_query(&self.query.text).is_some()
                    || crate::timers::parse_reminder_query(&self.query.text, self.now).is_some());
            if shows_timers {
                self.invalidate_snapshot();
                self.recompute(false);
                let _ = tx;
            }
        }
        self.sync_timer_worker();
    }

    pub fn run_timer_action(&mut self, action: crate::timers::TimerAction, tx: &mut Tx) {
        use crate::timers::TimerAction;
        self.tick_timers(tx);
        let now = self.now;
        let mut started: Option<String> = None;
        let mut started_title = "Timer started";
        let mut changed = true;
        match action {
            TimerAction::AddReminder { mut spec } => {
                let due_result = if spec.due_unix <= now {
                    if spec.explicit_date {
                        Err("That reminder time is in the past.".to_owned())
                    } else {
                        crate::timers::next_reminder_due(now, spec.hour, spec.minute, spec.repeat)
                            .map(|due| spec.due_unix = due)
                    }
                } else {
                    Ok(())
                };
                match due_result.and_then(|_| self.timers.add_reminder(spec, now)) {
                    Ok(entry) => {
                        started_title = "Reminder set";
                        started = Some(format!(
                            "{} - {}",
                            entry.title(),
                            crate::timers::format_reminder_due(entry.due_unix, now)
                        ));
                    }
                    Err(err) => {
                        self.notice = Some(Notice::error(err));
                        changed = false;
                    }
                }
            }
            TimerAction::CancelReminder { id } => {
                changed = self.timers.cancel_reminder(&id);
            }
            TimerAction::Start {
                duration_secs,
                label,
            } => {
                if let Some(entry) = self
                    .timers
                    .start_countdown(label.clone(), duration_secs, now)
                {
                    started = Some(if entry.label == "Timer" {
                        entry.display_title()
                    } else {
                        format!("{} - {}", entry.label, entry.display_title())
                    });
                } else {
                    self.notice = Some(Notice::error(format!(
                        "Timers are limited to {} active timers",
                        crate::timers::MAX_TIMERS
                    )));
                    changed = false;
                }
            }
            TimerAction::StartPomodoro {
                focus_secs,
                break_secs,
            } => {
                if let Some(entry) = self.timers.start_pomodoro(focus_secs, break_secs, now) {
                    started = Some(format!("Pomodoro - {} focus", entry.display_title()));
                } else {
                    self.notice = Some(Notice::error(format!(
                        "Timers are limited to {} active timers",
                        crate::timers::MAX_TIMERS
                    )));
                    changed = false;
                }
            }
            TimerAction::StartStopwatch => {
                self.timers.start_stopwatch();
                started = Some("Stopwatch started".to_owned());
            }
            TimerAction::Pause { id } => {
                changed = self.timers.pause(&id);
            }
            TimerAction::Resume { id } => {
                changed = self.timers.resume(&id);
            }
            TimerAction::Reset { id } => {
                changed = self.timers.reset(&id);
            }
            TimerAction::Cancel { id } => {
                changed = self.timers.cancel(&id);
            }
        }
        if !changed {
            return;
        }
        self.sync_timer_worker();
        self.persist_timers();
        if let Some(message) = started {
            self.hide(tx);
            self.host.show_hud(started_title, &message);
            return;
        }
        self.invalidate_snapshot();
        self.recompute(false);
        tx.focus("query", false);
    }

    // ---- Display brightness ----------------------------------------------------------------

    fn refresh_system_status_for_query(&mut self) {
        let active = matches!(self.scope, Scope::All | Scope::System)
            && crate::system_status::parse_query(&self.query.text).is_some();
        if active && !self.system_status_query_active {
            self.system_status = self.host.read_system_status();
            self.invalidate_snapshot();
        }
        self.system_status_query_active = active;
    }

    /// Re-read the system status snapshot (used by tests and the Refresh action).
    #[cfg(test)]
    pub fn refresh_system_status(&mut self) {
        self.system_status = self.host.read_system_status();
        self.invalidate_snapshot();
    }

    fn refresh_brightness_for_query(&mut self) {
        let active = matches!(self.scope, Scope::All | Scope::System)
            && crate::brightness::parse_query(&self.query.text).is_some();
        if active && !self.brightness_query_active {
            self.read_brightness();
            self.invalidate_snapshot();
        }
        self.brightness_query_active = active;
    }

    fn read_brightness(&mut self) {
        self.brightness = match self.host.read_brightness() {
            Ok(info) => crate::brightness::BrightnessState::Supported(info),
            Err(err) => crate::brightness::BrightnessState::Unsupported(err),
        };
    }

    pub fn run_brightness_action(
        &mut self,
        action: crate::brightness::BrightnessAction,
        tx: &mut Tx,
    ) {
        use crate::brightness::BrightnessAction;
        let target = match action {
            BrightnessAction::OpenDisplaySettings => {
                self.execute_system_action(SystemAction::DisplaySettings, tx);
                return;
            }
            BrightnessAction::Refresh => {
                self.read_brightness();
                self.notice = match &self.brightness {
                    crate::brightness::BrightnessState::Unsupported(err) => {
                        Some(Notice::error(err.clone()))
                    }
                    _ => None,
                };
                self.invalidate_snapshot();
                self.recompute(false);
                if !self.promote_notice_to_dependency_modal("Brightness", tx) {
                    tx.focus("query", false);
                }
                return;
            }
            BrightnessAction::Set { percent } => percent.min(100),
            BrightnessAction::Adjust { delta } => {
                // Re-read the live OS brightness before applying a relative delta.
                self.read_brightness();
                let current = match &self.brightness {
                    crate::brightness::BrightnessState::Supported(info) => Some(info.percent),
                    _ => None,
                };
                let Some(current) = current else {
                    if let crate::brightness::BrightnessState::Unsupported(err) = &self.brightness {
                        self.notice = Some(Notice::error(err.clone()));
                    } else {
                        self.notice = Some(Notice::error("Current brightness is unavailable"));
                    }
                    self.invalidate_snapshot();
                    self.recompute(false);
                    if !self.promote_notice_to_dependency_modal("Brightness", tx) {
                        tx.focus("query", false);
                    }
                    return;
                };
                crate::brightness::apply_delta(current, delta)
            }
        };
        match self.host.set_brightness(target) {
            Ok(info) => {
                self.brightness = crate::brightness::BrightnessState::Supported(info);
                self.notice = Some(Notice::success(format!(
                    "Brightness set to {}%",
                    info.percent
                )));
            }
            Err(err) => {
                self.brightness = crate::brightness::BrightnessState::Unsupported(err.clone());
                self.notice = Some(Notice::error(err));
            }
        }
        self.invalidate_snapshot();
        self.recompute(false);
        if !self.promote_notice_to_dependency_modal("Brightness", tx) {
            tx.focus("query", false);
        }
    }

    // ---- Audio devices & volume ------------------------------------------------------------

    fn refresh_audio_for_query(&mut self) {
        let active = matches!(self.scope, Scope::All | Scope::System)
            && crate::audio::parse_query(&self.query.text).is_some();
        if active && !self.audio_query_active {
            self.read_audio();
            self.invalidate_snapshot();
        }
        self.audio_query_active = active;
    }

    fn read_audio(&mut self) {
        self.audio = match self.host.read_audio() {
            Ok(info) => crate::audio::AudioState::Ready(info),
            Err(err) => crate::audio::AudioState::Unavailable(err),
        };
    }

    fn audio_current(&mut self) -> Option<crate::audio::AudioInfo> {
        // Relative volume/mute actions must use live OS state, not a stale cached snapshot.
        self.read_audio();
        match &self.audio {
            crate::audio::AudioState::Ready(info) => Some(info.clone()),
            _ => None,
        }
    }

    fn apply_audio_volume(&mut self, percent: u8) -> bool {
        match self.host.set_audio_volume(percent.min(100)) {
            Ok(info) => {
                let message = format!("Volume set to {}%", info.volume);
                self.audio = crate::audio::AudioState::Ready(info);
                self.notice = Some(Notice::success(message));
                true
            }
            Err(err) => {
                self.notice = Some(Notice::error(err));
                false
            }
        }
    }

    fn apply_audio_mute(&mut self, muted: bool) -> bool {
        match self.host.set_audio_mute(muted) {
            Ok(info) => {
                let message = if info.muted {
                    "Volume muted"
                } else {
                    "Volume unmuted"
                };
                self.audio = crate::audio::AudioState::Ready(info);
                self.notice = Some(Notice::success(message));
                true
            }
            Err(err) => {
                self.notice = Some(Notice::error(err));
                false
            }
        }
    }

    pub fn run_audio_action(&mut self, action: crate::audio::AudioAction, tx: &mut Tx) {
        use crate::audio::AudioAction;
        use crate::audio::AudioState;
        match action {
            AudioAction::OpenSoundSettings => {
                self.execute_system_action(SystemAction::SoundSettings, tx);
                return;
            }
            AudioAction::Refresh => {
                self.read_audio();
                self.notice = match &self.audio {
                    AudioState::Unavailable(err) => Some(Notice::error(err.clone())),
                    _ => None,
                };
                self.invalidate_snapshot();
                self.recompute(false);
                if !self.promote_notice_to_dependency_modal("Audio", tx) {
                    tx.focus("query", false);
                }
                return;
            }
            _ => {}
        }
        let succeeded = match action {
            AudioAction::SwitchDevice { flow, id, name } => {
                match self.host.set_default_audio_device(flow, &id) {
                    Ok(info) => {
                        self.audio = AudioState::Ready(info);
                        self.notice =
                            Some(Notice::success(format!("{} set to {name}", flow.title())));
                        true
                    }
                    Err(err) => {
                        self.notice = Some(Notice::error(err));
                        false
                    }
                }
            }
            AudioAction::SetVolume { percent } => self.apply_audio_volume(percent),
            AudioAction::AdjustVolume { delta } => match self.audio_current() {
                Some(current) => {
                    let target = crate::audio::apply_delta(current.volume, delta);
                    self.apply_audio_volume(target)
                }
                None => {
                    if let AudioState::Unavailable(err) = &self.audio {
                        self.notice = Some(Notice::error(err.clone()));
                    } else {
                        self.notice = Some(Notice::error("Current volume is unavailable"));
                    }
                    false
                }
            },
            AudioAction::SetMute { muted } => self.apply_audio_mute(muted),
            AudioAction::ToggleMute => match self.audio_current() {
                Some(current) => self.apply_audio_mute(!current.muted),
                None => {
                    if let AudioState::Unavailable(err) = &self.audio {
                        self.notice = Some(Notice::error(err.clone()));
                    } else {
                        self.notice = Some(Notice::error("Current volume is unavailable"));
                    }
                    false
                }
            },
            AudioAction::OpenSoundSettings | AudioAction::Refresh => unreachable!("handled above"),
        };
        if !succeeded {
            // Refresh endpoints after a failed action so removed or stale devices disappear.
            self.read_audio();
        }
        self.invalidate_snapshot();
        self.recompute(false);
        if succeeded || !self.promote_notice_to_dependency_modal("Audio", tx) {
            tx.focus("query", false);
        }
    }

    // ---- SMTC media controls ----------------------------------------------------------------

    fn is_media_query_active(&self) -> bool {
        matches!(self.scope, Scope::All | Scope::System)
            && crate::media::parse_query(&self.query.text).is_some()
    }

    fn refresh_media_for_query(&mut self) {
        let active = self.is_media_query_active();
        if active && !self.media_query_active {
            self.read_media();
        }
        self.media_query_active = active;
    }

    fn read_media(&mut self) {
        let state = self.host.read_media();
        self.apply_media_state(state);
    }

    fn apply_media_state(&mut self, state: crate::media::MediaState) -> bool {
        if self.media == state {
            return false;
        }
        self.media = state;
        self.invalidate_snapshot();
        true
    }

    /// Completion hook from the real-host media worker for periodic or refreshed snapshots.
    pub fn finish_media_snapshot(&mut self, state: crate::media::MediaState, _tx: &mut Tx) {
        if self.apply_media_state(state) && self.visible && self.is_media_query_active() {
            self.recompute(false);
        }
    }

    /// Completion hook from the real-host media worker for a transport command.
    pub fn finish_media_command(
        &mut self,
        action: crate::media::MediaAction,
        result: Result<(), String>,
        state: crate::media::MediaState,
        tx: &mut Tx,
    ) {
        self.apply_media_state(state);
        match result {
            Ok(()) => {
                self.notice = Some(Notice::success(crate::media::command_success_message(
                    action,
                    &self.media,
                )));
            }
            Err(err) => {
                if !self.open_dependency_for_error("Media controls", &err, tx) {
                    self.notice = Some(Notice::error(err));
                }
            }
        }
        if self.visible && self.is_media_query_active() {
            self.invalidate_snapshot();
            self.recompute(false);
        }
    }

    pub fn run_media_action(&mut self, action: crate::media::MediaAction, tx: &mut Tx) {
        use crate::media::{MediaAction, MediaCommandAck, MediaState};
        if action == MediaAction::Refresh {
            self.read_media();
            self.notice = match &self.media {
                MediaState::Unavailable(err) => Some(Notice::error(err.clone())),
                _ => None,
            };
            self.invalidate_snapshot();
            self.recompute(false);
            if !self.promote_notice_to_dependency_modal("Media controls", tx) {
                tx.focus("query", false);
            }
            return;
        }
        let mut promoted = false;
        match self.host.media_command(action) {
            Ok(MediaCommandAck::State(state)) => {
                self.media = state;
                self.notice = Some(Notice::success(crate::media::command_success_message(
                    action,
                    &self.media,
                )));
                self.invalidate_snapshot();
                self.recompute(false);
            }
            Ok(MediaCommandAck::Pending) => {}
            Err(err) => {
                self.notice = Some(Notice::error(err));
                self.read_media();
                self.invalidate_snapshot();
                self.recompute(false);
                promoted = self.promote_notice_to_dependency_modal("Media controls", tx);
            }
        }
        if !promoted {
            tx.focus("query", false);
        }
    }

    // ---- Full-screen OCR --------------------------------------------------------------------

    pub fn start_screen_ocr(&mut self, tx: &mut Tx) {
        let missing = self.host.missing_screen_ocr_tools();
        if !missing.is_empty() {
            let prompt = self.missing_dependencies_prompt("Text from Screen", &missing);
            self.open_dependency_modal(prompt, tx);
            return;
        }
        // Hide first: hide cancels older in-flight captures, then this new generation starts below.
        self.hide(tx);
        self.screen_ocr_generation = self.screen_ocr_generation.wrapping_add(1);
        let generation = self.screen_ocr_generation;
        self.screen_ocr = Some(crate::screen_ocr::ScreenOcrOutcome::Running);
        self.reset_screen_ocr_scroll();
        self.notice = None;
        if let Err(err) = self.host.run_screen_ocr(generation)
            && generation == self.screen_ocr_generation
        {
            self.screen_ocr = Some(crate::screen_ocr::ScreenOcrOutcome::Error(err));
            self.open_screen_ocr_view(tx);
        }
    }

    pub fn retry_screen_ocr(&mut self, tx: &mut Tx) {
        self.start_screen_ocr(tx);
    }

    pub fn finish_screen_ocr(
        &mut self,
        generation: u64,
        result: Result<Option<String>, String>,
        tx: &mut Tx,
    ) {
        if generation != self.screen_ocr_generation {
            return;
        }
        let outcome = match result {
            Ok(Some(text)) if text.trim().is_empty() => crate::screen_ocr::ScreenOcrOutcome::Empty,
            Ok(Some(text)) => crate::screen_ocr::ScreenOcrOutcome::Text(text),
            Ok(None) => {
                self.screen_ocr = None;
                self.rebuild_entries();
                self.reopen_overlay_preserving(tx);
                tx.focus("query", false);
                return;
            }
            Err(err) => {
                if self.open_dependency_for_error("Text from Screen", &err, tx) {
                    self.screen_ocr = None;
                    return;
                }
                crate::screen_ocr::ScreenOcrOutcome::Error(err)
            }
        };
        self.screen_ocr = Some(outcome);
        self.reset_screen_ocr_scroll();
        self.animate_if_enabled(tx);
        self.open_screen_ocr_view(tx);
    }

    fn open_screen_ocr_view(&mut self, tx: &mut Tx) {
        if !self.visible {
            self.visible = true;
            self.entered = true;
            self.focused_once = false;
            self.visible_signal.store(true, Ordering::Release);
            self.activate_aero_backdrop(tx);
            self.host.set_visible(true, tx);
            self.restore_windows_after_reopen();
        }
        self.open_subview(SubView::ScreenOcr, tx);
    }

    pub fn copy_screen_ocr_text(&mut self, tx: &mut Tx) {
        let Some(text) = self
            .screen_ocr
            .as_ref()
            .and_then(|outcome| outcome.text())
            .map(str::to_owned)
        else {
            self.notice = Some(Notice::info("No screen text to copy"));
            return;
        };
        match self.host.copy_text(&text) {
            Ok(()) => self.notice = Some(Notice::success("Copied screen text")),
            Err(err) => {
                if !self.open_dependency_for_error("Copy to clipboard", &err, tx) {
                    self.notice = Some(Notice::error(format!("Could not copy: {err}")));
                }
            }
        }
    }

    /// Copy screen OCR text, hide the overlay, and show the HUD confirmation.
    pub fn copy_screen_ocr_text_and_close(&mut self, tx: &mut Tx) {
        let Some(text) = self
            .screen_ocr
            .as_ref()
            .and_then(|outcome| outcome.text())
            .map(str::to_owned)
        else {
            self.notice = Some(Notice::info("No screen text to copy"));
            return;
        };
        self.copy_with_hud(&text, "Copied screen text", tx);
    }

    // ---- Colour picker / eyedropper --------------------------------------------------------

    pub fn start_color_pick(&mut self, tx: &mut Tx) {
        let missing = self.host.missing_color_picker_tools();
        if !missing.is_empty() {
            let prompt = self.missing_dependencies_prompt("Pick Colour", &missing);
            self.open_dependency_modal(prompt, tx);
            return;
        }
        // Hide first so resetting transient capture state does not cancel this new pick.
        self.hide(tx);
        self.color_pick_generation = self.color_pick_generation.wrapping_add(1);
        let generation = self.color_pick_generation;
        self.notice = None;
        if let Err(err) = self.host.pick_screen_color(generation)
            && generation == self.color_pick_generation
        {
            self.reopen_overlay_preserving(tx);
            self.notice = Some(Notice::error(err));
            tx.focus("query", false);
        }
    }

    fn reopen_overlay_preserving(&mut self, tx: &mut Tx) {
        if !self.visible {
            self.visible = true;
            self.entered = true;
            self.focused_once = false;
            self.visible_signal.store(true, Ordering::Release);
            self.activate_aero_backdrop(tx);
            self.host.set_visible(true, tx);
            self.restore_windows_after_reopen();
            self.refresh_panel_actions();
        }
    }

    pub fn finish_color_pick(
        &mut self,
        generation: u64,
        result: Result<Option<String>, String>,
        tx: &mut Tx,
    ) {
        if generation != self.color_pick_generation {
            return;
        }
        match result {
            Ok(Some(hex)) => {
                self.reopen_overlay_preserving(tx);
                self.apply_query_prefix(&hex, tx);
                self.notice = Some(Notice::success(format!("Picked {hex}")));
            }
            Ok(None) => {
                self.reopen_overlay_preserving(tx);
                tx.focus("query", false);
            }
            Err(err) => {
                if self.open_dependency_for_error("Pick Colour", &err, tx) {
                    return;
                }
                self.reopen_overlay_preserving(tx);
                self.notice = Some(Notice::error(err));
                tx.focus("query", false);
            }
        }
    }

    pub fn open_markdown_link(&mut self, url: &str, tx: &mut Tx) {
        let Some(url) = crate::markdown::safe_link_url(url) else {
            return;
        };
        let restore_previous = self.visible;
        self.hide(tx);
        if let Err(err) = self.host.launch(&LaunchTarget::Url(url), restore_previous) {
            self.reopen_with_error(format!("Could not open link: {err}"), tx);
        }
    }

    /// Advance running timers to the current wall clock, unless the clock is frozen for tests.
    fn tick_timers(&mut self, tx: &mut Tx) {
        if self.freeze_clock {
            return;
        }
        let now = now_unix();
        if now != self.now {
            self.now = now;
            self.invalidate_snapshot();
        }
        let elapsed = now.saturating_sub(self.timer_last_tick);
        self.timer_last_tick = now;
        self.advance_timers(elapsed, tx);
    }

    /// Called once per second by the real host (or manually in tests). Advances running
    /// timers/stopwatch and emits completion notifications.
    pub fn on_background_tick(&mut self, tx: &mut Tx) {
        self.tick_timers(tx);
        self.sync_timer_worker();
    }

    /// Known items for the Hidden & Pinned manager: (id, label, pinned, hidden).
    pub fn managed_items(&self) -> ManagedItemList {
        if let Some(cached) = self
            .managed_lists_cache
            .read()
            .unwrap_or_else(|err| err.into_inner())
            .items
            .as_ref()
        {
            return Arc::clone(cached);
        }
        let mut out: Vec<(String, String, bool, bool)> = Vec::new();
        let mut emitted: HashSet<String> = HashSet::new();
        let mut push = |id: String, label: String| {
            if emitted.insert(id.clone()) {
                let pinned = self.local.is_pinned(&id);
                let hidden = self.local.is_hidden(&id);
                out.push((id, label, pinned, hidden));
            }
        };
        for app in &self.catalog.apps {
            if self.local.is_pinned(&app.id) || self.local.is_hidden(&app.id) {
                push(app.id.clone(), app.name.clone());
            }
        }
        for command in &self.catalog.commands {
            if self.local.is_pinned(&command.id) || self.local.is_hidden(&command.id) {
                push(command.id.clone(), command.name.clone());
            }
        }
        for snippet in &self.catalog.snippets {
            if self.local.is_pinned(&snippet.id) || self.local.is_hidden(&snippet.id) {
                push(snippet.id.clone(), snippet.name.clone());
            }
        }
        for clip in &self.clipboard.read().entries {
            if self.local.is_pinned(&clip.id) || self.local.is_hidden(&clip.id) {
                push(clip.id.clone(), clip.collapsed(48));
            }
        }
        for window in &self.windows {
            let id = window.id();
            if self.local.is_pinned(&id) || self.local.is_hidden(&id) {
                push(id, window.title.clone());
            }
        }
        // Pinned/hidden indexed files are few; derive their labels from their IDs instead of
        // scanning every entry in the 20k-file index on each render.
        for id in self.local.pinned.iter().chain(self.local.hidden.iter()) {
            if let Some(path) = id.strip_prefix("file:") {
                let label = Path::new(path)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(path)
                    .to_owned();
                push(id.clone(), label);
            } else if let Some(item) = id.strip_prefix("emoji:").and_then(crate::emoji::item_by_id)
            {
                push(id.clone(), format!("{} {}", item.ch, item.name));
            }
        }
        drop(push);
        // Include any orphaned IDs (e.g., deleted/renamed items or closed windows) so users can
        // always unhide/unpin them.
        for id in self.local.pinned.iter().chain(self.local.hidden.iter()) {
            if !emitted.contains(id) {
                let pinned = self.local.is_pinned(id);
                let hidden = self.local.is_hidden(id);
                emitted.insert(id.clone());
                out.push((id.clone(), id.clone(), pinned, hidden));
            }
        }
        let items = Arc::new(out);
        let mut cache = self
            .managed_lists_cache
            .write()
            .unwrap_or_else(|err| err.into_inner());
        if let Some(existing) = &cache.items {
            Arc::clone(existing)
        } else {
            cache.items = Some(Arc::clone(&items));
            items
        }
    }

    /// Unhide/unpin an item from the Hidden & Pinned manager.
    pub fn unhide_item(&mut self, id: &str, tx: &mut Tx) {
        if self.local.hidden.iter().any(|h| h == id) {
            self.local.toggle_hidden(id);
            self.persist_local();
            self.invalidate_snapshot();
            self.recompute(false);
            self.set_notice_for_tx(Some(Notice::success("Visible in results again")), tx);
        }
    }

    pub fn unpin_item(&mut self, id: &str, tx: &mut Tx) {
        if self.local.pinned.iter().any(|p| p == id) {
            self.local.toggle_pin(id);
            self.clipboard.set_pinned(&self.local.pinned);
            self.persist_local();
            self.invalidate_snapshot();
            self.recompute(false);
            self.set_notice_for_tx(Some(Notice::info("Unpinned")), tx);
        }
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
        if self.subview.is_none() {
            tx.focus("query", false);
        }
    }

    /// Tray toggle (kept for tests): update the menu and state without opening the panel.
    #[cfg(test)]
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
        to_save.hotkey = self.settings.hotkey.clone();
        to_save.clipboard_hotkey = self.settings.clipboard_hotkey.clone();
        to_save.clipboard_history = !self.paused;
        to_save.include_start_menu_noise = self.settings.include_start_menu_noise;
        to_save.web_fallback = self.settings.web_fallback;
        to_save.run_command_fallback = self.settings.run_command_fallback;
        to_save.close_on_focus_loss = self.settings.close_on_focus_loss;
        to_save.reduced_motion = self.settings.reduced_motion;
        to_save.auto_update = self.settings.auto_update;
        to_save.auto_update_plugins = self.settings.auto_update_plugins;
        to_save.theme = self.settings.theme.clone();
        to_save.panel_opacity = self.settings.panel_opacity;
        to_save.font_scale = self.settings.font_scale;
        to_save.acrylic_material = self.settings.acrylic_material;
        to_save.file_search = self.settings.file_search;
        to_save.file_search_index_drives = self.settings.file_search_index_drives;
        to_save.file_search_disabled_drives = self.settings.file_search_disabled_drives.clone();
        to_save.file_search_specific_folders = self.settings.file_search_specific_folders;
        to_save.file_search_roots = self.settings.file_search_roots.clone();
        to_save.file_search_include_system = self.settings.file_search_include_system;
        to_save.file_search_excludes = self.settings.file_search_excludes.clone();
        to_save.ocr_images = self.settings.ocr_images;
        to_save.evaluation = self.settings.evaluation.clone();
        crate::config::save_settings(&path, &to_save).err()
    }

    /// Tray "Clear clipboard history…" (kept for tests).
    #[cfg(test)]
    pub fn tray_clear_clipboard(&mut self, tx: &mut Tx) {
        if !self.visible {
            self.show(tx);
        }
        self.set_scope(Scope::Clipboard, tx);
        self.open_clear_modal(tx);
    }

    pub fn open_clear_modal(&mut self, tx: &mut Tx) {
        if self.clipboard.is_empty() {
            self.modal = Modal::None;
            self.modal_in_settings = false;
            self.set_notice_for_tx(Some(Notice::info("Clipboard history is already empty")), tx);
            return;
        }
        self.modal_in_settings = self.in_settings_window(tx);
        self.modal = Modal::ClearClipboard;
        self.panel_open = false;
        self.set_notice_for_tx(None, tx);
        tx.focus_when_shown("modal-clear", true);
    }

    pub fn open_patch_notes(&mut self, tx: &mut Tx) {
        self.modal_in_settings = self.in_settings_window(tx);
        self.modal = Modal::PatchNotes;
        self.panel_open = false;
        self.set_notice_for_tx(None, tx);
        self.reset_patch_notes_scroll();
        tx.focus_when_shown("patch-notes-dialog", true);
    }

    pub fn open_dependency_modal(&mut self, prompt: crate::model::DependencyPrompt, tx: &mut Tx) {
        let focus_key = if prompt.command.is_some() {
            "dependency-copy"
        } else {
            "dependency-close"
        };
        self.reopen_overlay_preserving(tx);
        self.modal = Modal::MissingDependencies(prompt);
        self.panel_open = false;
        self.notice = None;
        tx.focus_when_shown(focus_key, true);
    }

    fn missing_dependencies_prompt(
        &self,
        feature: &str,
        tools: &[String],
    ) -> crate::model::DependencyPrompt {
        let refs: Vec<&str> = tools.iter().map(String::as_str).collect();
        let command = self.host.dependency_install_command(&refs);
        crate::platform::dependency_prompt(feature, tools, command)
    }

    /// Open the missing-dependencies modal when `error` is a Linux missing-helper failure.
    fn open_dependency_for_error(&mut self, feature: &str, error: &str, tx: &mut Tx) -> bool {
        let tools = self.host.missing_tools_for_error(error);
        if !tools.is_empty() {
            let prompt = self.missing_dependencies_prompt(feature, &tools);
            self.open_dependency_modal(prompt, tx);
            return true;
        }
        false
    }

    /// Convert the current error notice into the dependency modal when it reports a missing tool.
    fn promote_notice_to_dependency_modal(&mut self, feature: &str, tx: &mut Tx) -> bool {
        let message = match self.notice.as_ref() {
            Some(notice) if notice.tone == crate::model::NoticeTone::Error => notice.text.clone(),
            _ => return false,
        };
        self.open_dependency_for_error(feature, &message, tx)
    }

    pub fn copy_dependency_command(&mut self, _tx: &mut Tx) {
        let command = match &self.modal {
            Modal::MissingDependencies(prompt) => match &prompt.command {
                Some(command) => command.clone(),
                None => return,
            },
            _ => return,
        };
        match self.host.copy_text(&command) {
            Ok(()) => {
                if let Modal::MissingDependencies(prompt) = &mut self.modal {
                    prompt.copied = true;
                    prompt.copy_error = None;
                }
            }
            Err(err) => {
                if let Modal::MissingDependencies(prompt) = &mut self.modal {
                    prompt.copied = false;
                    prompt.copy_error = Some(err);
                }
            }
        }
    }

    /// Ctrl+C in the missing-dependencies modal copies the install command.
    pub fn handle_dependency_modal_shortcut(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !matches!(self.modal, Modal::MissingDependencies(_)) {
            return false;
        }
        if ctrl_char(ev) == Some('c') {
            self.copy_dependency_command(tx);
            return true;
        }
        false
    }

    /// Keyboard controls for the patch notes modal: Enter closes, Up/Down scroll the notes.
    pub fn handle_patch_notes_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.modal != Modal::PatchNotes || ev.mods.ctrl || ev.mods.cmd || ev.mods.alt {
            return false;
        }
        match ev.key {
            Key::Enter => {
                self.cancel_modal(tx);
                true
            }
            Key::Up => {
                self.scroll_patch_notes(-72.0, tx);
                true
            }
            Key::Down => {
                self.scroll_patch_notes(72.0, tx);
                true
            }
            _ => false,
        }
    }

    fn scroll_patch_notes(&mut self, delta: f32, tx: &mut Tx) {
        let max = self.patch_notes_scroll_max.max(0.0);
        let target = (self.patch_notes_scroll_target + delta).clamp(0.0, max);
        self.patch_notes_scroll_target = target;
        if self.settings.reduced_motion {
            tx.scroll_to_instant("patch-notes-scroll", 0.0, target);
        } else {
            tx.scroll_to("patch-notes-scroll", 0.0, target);
        }
        tx.live_only();
    }

    fn mark_patch_notes_seen(&mut self) {
        let version = crate::model::APP_VERSION.to_owned();
        if crate::patch_notes::normalize_version(&self.local.patch_notes_seen_version) != version {
            self.local.patch_notes_seen_version = version;
            self.persist_local();
        }
    }

    pub fn cancel_modal(&mut self, tx: &mut Tx) {
        if matches!(self.modal, Modal::PatchNotes) {
            self.mark_patch_notes_seen();
            self.reset_patch_notes_scroll();
        }
        let was_onboarding = matches!(self.modal, Modal::Onboarding);
        if was_onboarding {
            self.complete_onboarding();
        }
        let was_view_keyword = matches!(self.modal, Modal::SetViewKeyword { .. });
        let alias_id = match &self.modal {
            Modal::SetAlias { id, .. } => Some(id.clone()),
            _ => None,
        };
        self.modal = Modal::None;
        self.view_keyword_error = None;
        self.rename_error = None;
        self.create_error = None;
        self.move_error = None;
        self.save_error = None;
        self.backup_error = None;
        if was_onboarding {
            self.maybe_show_patch_notes(tx);
        }
        if let Some(id) = alias_id {
            if self.in_settings_window(tx) {
                self.focus_after_alias_close(Some(&id), tx);
            } else if self.subview.is_none() {
                tx.focus("query", false);
            }
        } else if was_view_keyword {
            if let Some(key) = self.alias_opener_key.take() {
                tx.focus_when_shown(key, true);
            } else if self.subview.is_none() && !self.in_settings_window(tx) {
                tx.focus("query", false);
            }
        } else if self.subview.is_none()
            && !self.in_settings_window(tx)
            && !matches!(self.modal, Modal::PatchNotes)
        {
            tx.focus("query", false);
        }
    }

    pub fn confirm_clear_clipboard(&mut self, tx: &mut Tx) {
        let removed = self.clipboard.clear();
        self.evict_all_clip_icons();
        self.reset_list_scroll();
        self.modal = Modal::None;
        if removed > 0 {
            self.host.clipboard_command(ClipboardCommand::Persist);
            let noun = if removed == 1 { "entry" } else { "entries" };
            self.set_notice_for_tx(
                Some(Notice::success(format!(
                    "Cleared {removed} clipboard {noun}"
                ))),
                tx,
            );
            self.invalidate_snapshot();
        }
        self.recompute(false);
        if self.in_settings_window(tx) {
            tx.focus_when_shown("settings-check-updates", true);
        } else {
            tx.focus("query", false);
        }
    }

    pub fn confirm_uninstall_app(&mut self, tx: &mut Tx) {
        let Modal::ConfirmUninstall { name, target } = self.modal.clone() else {
            return;
        };
        self.modal = Modal::None;
        let Some(request) = app_uninstall_request(&name, &target) else {
            self.reopen_with_error(format!("{name} cannot be uninstalled"), tx);
            return;
        };
        match self.host.uninstall_app(request) {
            Ok(UninstallOutcome::Launched) => {
                self.hide(tx);
                self.host.show_hud("Opened uninstaller", &name);
            }
            Ok(UninstallOutcome::Started) => {
                self.hide(tx);
                self.host.show_hud("Uninstalling", &name);
            }
            Err(err) => {
                // A late launch failure can happen after restore_for_launch queued a blur event;
                // hiding first clears focused_once so that stale blur cannot dismiss the error.
                self.hide(tx);
                self.reopen_with_error(format!("Could not uninstall {name}: {err}"), tx);
            }
        }
    }

    pub fn finish_uninstall_app(&mut self, name: String, result: Result<(), String>, _tx: &mut Tx) {
        match result {
            Ok(()) => {
                self.notice = Some(Notice::success(format!("Uninstalled {name}")));
                self.host.show_hud("Uninstalled", &name);
                self.host.refresh_apps();
                self.invalidate_snapshot();
                if self.visible {
                    self.recompute(false);
                }
            }
            Err(err) => {
                self.notice = Some(Notice::error(format!("Could not uninstall {name}: {err}")));
                self.host
                    .show_hud("Uninstall failed", &format!("{name}: {err}"));
            }
        }
    }

    fn remove_catalog_app_for_shortcut(&mut self, path: &Path) -> bool {
        let before = self.catalog.apps.len();
        self.catalog.apps.retain(|app| {
            app.packaged_id.is_some() || !crate::path_browse::same_path(&app.path, path)
        });
        let changed = self.catalog.apps.len() != before;
        if changed {
            self.refresh_applications_visible();
            self.invalidate_snapshot();
        }
        changed
    }

    /// Called by the host once a classic uninstaller removes the app shortcut or target.
    pub fn finish_classic_uninstall(&mut self, name: String, shortcut_path: PathBuf, tx: &mut Tx) {
        self.remove_catalog_app_for_shortcut(&shortcut_path);
        self.finish_uninstall_app(name, Ok(()), tx);
    }

    /// Called by the host after a packaged app removal finishes.
    pub fn finish_packaged_uninstall(
        &mut self,
        name: String,
        packaged_id: String,
        result: Result<(), String>,
        tx: &mut Tx,
    ) {
        if result.is_ok() {
            let family = packaged_family_prefix(&packaged_id);
            let before = self.catalog.apps.len();
            self.catalog.apps.retain(|app| {
                app.packaged_id
                    .as_deref()
                    .is_none_or(|id| !packaged_family_prefix(id).eq_ignore_ascii_case(family))
            });
            if self.catalog.apps.len() != before {
                self.refresh_applications_visible();
            }
        }
        self.finish_uninstall_app(name, result, tx);
    }

    pub fn confirm_system_action(&mut self, tx: &mut Tx) {
        let Modal::ConfirmSystem(action) = self.modal.clone() else {
            return;
        };
        self.modal = Modal::None;
        self.execute_system_action(action, tx);
    }

    fn execute_system_action(&mut self, action: SystemAction, tx: &mut Tx) {
        match self.host.run_system_action(action) {
            Ok(msg) => {
                self.hide(tx);
                self.host.show_hud(&msg, "");
            }
            Err(err) => {
                let feature = action.title().trim_end_matches('.');
                if !self.open_dependency_for_error(feature, &err, tx) {
                    self.notice = Some(Notice::error(err));
                    tx.focus("query", false);
                }
            }
        }
    }

    pub fn handle_alias_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !matches!(self.modal, Modal::SetAlias { .. }) {
            return false;
        }
        match ev.key {
            Key::Escape => {
                self.cancel_modal(tx);
                true
            }
            Key::Enter => {
                self.confirm_set_alias(tx);
                true
            }
            _ => false,
        }
    }

    fn focus_after_alias_close(&mut self, id: Option<&str>, tx: &mut Tx) {
        if let Some(key) = self.alias_opener_key.take() {
            let target = if let Some(index) = key
                .strip_prefix("alias-edit-")
                .and_then(|suffix| suffix.parse::<usize>().ok())
            {
                let len = self.managed_aliases().len();
                if len == 0 {
                    "settings-tab-aliases".to_owned()
                } else {
                    format!("alias-edit-{}", index.min(len - 1))
                }
            } else if self.managed_aliases().is_empty() && key.starts_with("hotkeys-alias-edit-") {
                "hotkey-main-record".to_owned()
            } else {
                key
            };
            tx.focus_when_shown(target, true);
            return;
        }
        if self.in_settings_window(tx) {
            let still_visible = id.is_some_and(|id| {
                self.applications_visible_indices()
                    .iter()
                    .any(|&index| self.catalog.apps.get(index).is_some_and(|app| app.id == id))
            });
            let key = if still_visible {
                crate::model::application_control_key("alias", id.unwrap_or_default())
            } else {
                "applications-search".to_owned()
            };
            tx.focus_when_shown(key, true);
        } else {
            tx.focus("query", false);
        }
    }

    pub fn confirm_set_alias(&mut self, tx: &mut Tx) {
        let Modal::SetAlias { id, label } = self.modal.clone() else {
            return;
        };
        let saved = self.local.set_alias(&id, &self.alias_draft.text);
        self.persist_local();
        self.modal = Modal::None;
        self.invalidate_snapshot();
        self.refresh_applications_visible();
        self.recompute(false);
        self.set_notice_for_tx(
            Some(match saved {
                Some(alias) => Notice::success(format!("Alias \"{alias}\" set for {label}")),
                None => Notice::info(format!("Cleared alias for {label}")),
            }),
            tx,
        );
        self.focus_after_alias_close(Some(&id), tx);
    }

    pub fn clear_alias(&mut self, tx: &mut Tx) {
        self.alias_draft = TextEdit::new("");
        self.confirm_set_alias(tx);
    }

    pub fn handle_view_keyword_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !matches!(self.modal, Modal::SetViewKeyword { .. }) {
            return false;
        }
        match ev.key {
            Key::Escape => {
                self.cancel_modal(tx);
                true
            }
            Key::Enter => {
                self.confirm_set_view_keyword(tx);
                true
            }
            _ => false,
        }
    }

    pub fn confirm_set_view_keyword(&mut self, tx: &mut Tx) {
        let Modal::SetViewKeyword { scope } = self.modal.clone() else {
            return;
        };
        let label = scope.view_title().unwrap_or(scope.label());
        let raw = self.view_keyword_draft.text.trim();
        if raw.is_empty() {
            self.local.view_keywords.remove(scope.key());
            self.view_keyword_error = None;
            self.persist_local();
            self.modal = Modal::None;
            self.invalidate_snapshot();
            self.recompute(false);
            self.set_notice_for_tx(
                Some(Notice::info(format!(
                    "{label} keyword reset to {}",
                    scope.view_keyword()
                ))),
                tx,
            );
            self.focus_after_alias_close(None, tx);
            return;
        }
        let keyword = match crate::model::clean_view_keyword(raw) {
            Ok(keyword) => keyword,
            Err(err) => {
                self.view_keyword_error = Some(err.to_owned());
                tx.focus("view-keyword-input", false);
                return;
            }
        };
        if let Some(other) =
            crate::model::view_keyword_conflict(scope, &keyword, &self.local.view_keywords)
        {
            self.view_keyword_error = Some(format!(
                "\"{keyword}\" is already used by {}",
                other.view_title().unwrap_or(other.label())
            ));
            tx.focus("view-keyword-input", false);
            return;
        }
        if keyword == scope.view_keyword() {
            self.local.view_keywords.remove(scope.key());
        } else {
            self.local
                .view_keywords
                .insert(scope.key().to_owned(), keyword.clone());
        }
        self.view_keyword_error = None;
        self.persist_local();
        self.modal = Modal::None;
        self.invalidate_snapshot();
        self.recompute(false);
        self.set_notice_for_tx(
            Some(Notice::success(format!(
                "{label} keyword set to \"{keyword}\""
            ))),
            tx,
        );
        self.focus_after_alias_close(None, tx);
    }

    pub fn clear_view_keyword(&mut self, tx: &mut Tx) {
        self.view_keyword_draft = TextEdit::new("");
        self.confirm_set_view_keyword(tx);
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

    // ---- Catalogue / config reloads ----------------------------------------------------------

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
        if self.shortcuts_ready {
            self.sync_entry_hotkeys();
        }
        self.apps_loading = true;
        self.invalidate_snapshot();
        self.host.refresh_apps();
        self.start_file_index();
        self.notice = Some(Notice::success(if keep_last_good {
            "commands.toml has syntax errors - kept last-good commands"
        } else {
            "Reloaded commands; rescanning apps…"
        }));
        self.recompute(false);
        if self.subview.is_none() {
            tx.focus("query", false);
        }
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
        // a deliberately empty but valid file still clears the catalogue.
        let keep_last_good = result.parse_failed
            && !(self.catalog.commands.is_empty() && self.catalog.snippets.is_empty());
        if !keep_last_good {
            self.catalog.commands = result.commands;
            self.catalog.snippets = result.snippets;
        }
        if self.shortcuts_ready {
            self.sync_entry_hotkeys();
        }
        self.invalidate_snapshot();
        let prev_id = self.previous_row_id();
        if self.visible {
            self.recompute(false);
            self.select_preserving_id(prev_id);
        }
    }

    pub fn finish_app_scan(&mut self, apps: Vec<AppEntry>, issues: Vec<String>) {
        let complete_scan = issues.is_empty() && !apps.is_empty();
        self.catalog.apps = apps;
        self.catalog.scan_issues = issues;
        self.catalog.apps_loaded = true;
        self.apps_loading = false;
        self.refresh_applications_visible();
        if complete_scan {
            let before = self.local.app_hotkeys.len();
            let known_apps = &self.catalog.apps;
            let missing: Vec<String> = self
                .local
                .app_hotkeys
                .keys()
                .filter(|id| !known_apps.iter().any(|app| app.id.as_str() == id.as_str()))
                .cloned()
                .collect();
            // Keep a temporarily missing app's hotkey for one scan before pruning it.
            let mut prune: HashSet<String> = HashSet::new();
            for id in &missing {
                let count = self.app_hotkey_missing_scans.entry(id.clone()).or_insert(0);
                *count = count.saturating_add(1);
                if *count >= 2 {
                    prune.insert(id.clone());
                }
            }
            if !prune.is_empty() {
                self.local.app_hotkeys.retain(|id, _| !prune.contains(id));
            }
            self.app_hotkey_missing_scans.retain(|id, _| {
                !known_apps.iter().any(|app| &app.id == id)
                    && self.local.app_hotkeys.contains_key(id)
            });
            if self.local.app_hotkeys.len() != before {
                self.persist_local();
            }
        }
        if self.shortcuts_ready {
            self.sync_entry_hotkeys();
        }
        self.sync_applications_icons();
        self.invalidate_snapshot();
        self.recompute(false);
    }

    fn icon_request_for_row(&self, row: &crate::model::ResultRow) -> Option<IconRequest> {
        use crate::model::RowKind;
        match row.kind {
            RowKind::Window => {
                return row.icon_key.clone().map(|key| IconRequest {
                    key,
                    source: String::new(),
                    shell_parse: false,
                });
            }
            RowKind::App => {
                let app = self.catalog.apps.iter().find(|app| app.id == row.id)?;
                return self.app_icon_request(app);
            }
            RowKind::Command | RowKind::Quicklink => {
                let command = self.catalog.commands.iter().find(|cmd| cmd.id == row.id)?;
                let source = match &command.target {
                    LaunchTarget::Shortcut(path) | LaunchTarget::App { path, .. } => {
                        Some(path.to_string_lossy().into_owned())
                    }
                    _ => None,
                }?;
                return Some(IconRequest {
                    key: row.icon_key.clone().unwrap_or_else(|| command.id.clone()),
                    source,
                    shell_parse: false,
                });
            }
            _ => {}
        }
        row.icon_key.clone().map(|key| IconRequest {
            key,
            source: String::new(),
            shell_parse: false,
        })
    }

    fn app_icon_request(&self, app: &AppEntry) -> Option<IconRequest> {
        // Result rows look up app icons by their stable row/app id, while Applications rows can
        // fall back from `icon_key` to the same id. Keying requests by `app.id` lets both views
        // share one cached entry.
        let key = app.id.clone();
        // `shell:AppsFolder` AUMIDs are Windows-only; Linux Flatpak entries use the
        // desktop `Icon=` key stored in `app.icon_key`.
        #[cfg(windows)]
        if let Some(app_id) = &app.packaged_id {
            return Some(IconRequest {
                key,
                source: format!("shell:AppsFolder\\{app_id}"),
                shell_parse: true,
            });
        }
        app.icon_key.clone().map(|source| IconRequest {
            key,
            source,
            shell_parse: false,
        })
    }

    /// Request icons only for rows in the current results list, with a bounded pixel cache.
    pub fn sync_visible_icons(&mut self) {
        if !self.visible || self.subview.is_some() {
            return;
        }
        let candidates: Vec<IconRequest> = self
            .results
            .iter()
            .filter_map(|row| self.icon_request_for_row(row))
            .collect();
        let mut requests = Vec::new();
        for request in candidates {
            if self.icons.contains_key(&request.key)
                || self.icon_pending.contains(&request.key)
                || self.icon_failed.contains(&request.key)
            {
                continue;
            }
            self.icon_pending.insert(request.key.clone());
            requests.push(request);
        }
        if !requests.is_empty() {
            self.host.refresh_icons(requests);
        }
    }

    fn selected_clipboard_image_id(&self) -> Option<String> {
        if self.subview.is_some() || self.scope != Scope::Clipboard {
            return None;
        }
        let row = self.results.get(self.selected)?;
        let Action::PasteClipboard { id, .. } = &row.action else {
            return None;
        };
        let is_image = self
            .clipboard
            .read()
            .entries
            .iter()
            .any(|clip| clip.id == *id && clip.kind == crate::model::ClipKind::Image);
        is_image.then(|| id.clone())
    }

    fn sync_clip_assets(&mut self) {
        if !self.visible || self.subview.is_some() {
            self.clip_preview = None;
            let stale_previews: Vec<String> = self
                .clip_image_pending
                .iter()
                .filter(|key| key.starts_with("preview:"))
                .cloned()
                .collect();
            for key in stale_previews {
                self.clip_image_pending.remove(&key);
            }
            return;
        }
        let Some(dir) = self.paths.clipboard_images.clone() else {
            self.clip_preview = None;
            return;
        };
        let target_preview = self.selected_clipboard_image_id();
        if self
            .clip_preview
            .as_ref()
            .is_some_and(|(current, _)| Some(current) != target_preview.as_ref())
        {
            self.clip_preview = None;
        }
        let stale_preview_pending: Vec<String> = self
            .clip_image_pending
            .iter()
            .filter(|key| {
                key.starts_with("preview:")
                    && !target_preview
                        .as_ref()
                        .is_some_and(|id| *key == &format!("preview:{id}"))
            })
            .cloned()
            .collect();
        for key in stale_preview_pending {
            self.clip_image_pending.remove(&key);
        }
        let mut thumb_targets: Vec<(String, String)> = Vec::new();
        let mut preview_target: Option<(String, String)> = None;
        {
            let data = self.clipboard.read();
            for row in &self.results {
                let Action::PasteClipboard { id, .. } = &row.action else {
                    continue;
                };
                let Some(clip) = data
                    .entries
                    .iter()
                    .find(|clip| clip.id == *id && clip.kind == crate::model::ClipKind::Image)
                else {
                    continue;
                };
                let Some(file) = clip.image_file.as_deref() else {
                    continue;
                };
                if !crate::clipboard::is_safe_image_filename(file) {
                    continue;
                }
                thumb_targets.push((id.clone(), file.to_owned()));
                if target_preview.as_ref() == Some(id) {
                    preview_target = Some((id.clone(), file.to_owned()));
                }
            }
        }
        let generation = self.clip_asset_generation;
        let mut requests = Vec::new();
        for (id, file) in thumb_targets {
            let pending_key = format!("thumb:{id}");
            if self.clip_thumbs.contains_key(&id)
                || self.clip_image_pending.contains(&pending_key)
                || self.clip_image_failed.contains(&pending_key)
            {
                continue;
            }
            self.clip_image_pending.insert(pending_key);
            requests.push(ClipImageRequest {
                generation,
                sequence: 0,
                clip_id: id,
                path: dir.join(file),
                kind: ClipImageKind::Thumbnail,
            });
        }
        if let Some((id, file)) = preview_target {
            let pending_key = format!("preview:{id}");
            let have_preview = self
                .clip_preview
                .as_ref()
                .is_some_and(|(current, _)| current == &id);
            if !have_preview
                && !self.clip_image_pending.contains(&pending_key)
                && !self.clip_image_failed.contains(&pending_key)
            {
                self.clip_image_pending.insert(pending_key);
                self.clip_preview_sequence = self.clip_preview_sequence.wrapping_add(1);
                requests.push(ClipImageRequest {
                    generation,
                    sequence: self.clip_preview_sequence.max(1),
                    clip_id: id,
                    path: dir.join(file),
                    kind: ClipImageKind::Preview,
                });
            }
        }
        for request in requests {
            self.host.load_clipboard_image(request);
        }
    }

    fn clipboard_has_image(&self, id: &str) -> bool {
        self.clipboard
            .read()
            .entries
            .iter()
            .any(|clip| clip.id == id && clip.kind == crate::model::ClipKind::Image)
    }

    /// Completion hook for a bounded clipboard thumbnail or preview decode.
    pub fn finish_clip_image(
        &mut self,
        generation: u64,
        clip_id: &str,
        kind: ClipImageKind,
        pixels: Option<Pixels>,
    ) {
        if generation != self.clip_asset_generation {
            return;
        }
        let pending_key = match kind {
            ClipImageKind::Thumbnail => format!("thumb:{clip_id}"),
            ClipImageKind::Preview => format!("preview:{clip_id}"),
        };
        self.clip_image_pending.remove(&pending_key);
        if !self.visible {
            return;
        }
        let wanted = match kind {
            ClipImageKind::Thumbnail => self.clipboard_has_image(clip_id),
            ClipImageKind::Preview => {
                self.selected_clipboard_image_id().as_deref() == Some(clip_id)
            }
        };
        if !wanted {
            return;
        }
        let Some(pixels) = pixels else {
            self.clip_image_failed.insert(pending_key);
            return;
        };
        match kind {
            ClipImageKind::Thumbnail => {
                const MAX_CACHED_CLIP_THUMBS: usize = 96;
                if self.clip_thumbs.contains_key(clip_id) {
                    self.clip_thumb_order.retain(|existing| existing != clip_id);
                }
                self.clip_thumbs.insert(clip_id.to_owned(), pixels);
                self.clip_thumb_order.push_back(clip_id.to_owned());
                while self.clip_thumbs.len() > MAX_CACHED_CLIP_THUMBS {
                    let Some(oldest) = self.clip_thumb_order.pop_front() else {
                        break;
                    };
                    self.clip_thumbs.remove(&oldest);
                }
            }
            ClipImageKind::Preview => {
                self.clip_preview = Some((clip_id.to_owned(), pixels));
            }
        }
    }

    /// Request off-thread OCR for clipboard images that have not been processed yet.
    pub fn ensure_clipboard_ocr(&mut self) {
        if !self.settings.ocr_images {
            return;
        }
        let Some(dir) = self.paths.clipboard_images.clone() else {
            return;
        };
        let pending: Vec<(String, String)> = {
            let data = self.clipboard.read();
            data.entries
                .iter()
                .filter_map(|clip| {
                    let current_ocr = clip.ocr_text.is_some()
                        && clip.ocr_version >= crate::model::OCR_PIPELINE_VERSION;
                    if !clip.is_image()
                        || current_ocr
                        || self.ocr_pending.contains(&clip.id)
                        || self.ocr_failed.contains(&clip.id)
                    {
                        return None;
                    }
                    let file = clip.image_file.clone()?;
                    if !crate::clipboard::is_safe_image_filename(&file) {
                        return None;
                    }
                    Some((clip.id.clone(), file))
                })
                .collect()
        };
        for (id, file) in pending {
            self.ocr_pending.insert(id.clone());
            self.host.run_ocr(OcrRequest {
                id,
                path: dir.join(file),
            });
        }
    }

    /// Completion hook from the OCR worker. `None` means extraction failed.
    pub fn finish_clipboard_ocr(&mut self, id: &str, text: Option<String>) {
        self.ocr_pending.remove(id);
        if !self.settings.ocr_images {
            return;
        }
        let Some(text) = text else {
            self.ocr_failed.insert(id.to_owned());
            return;
        };
        self.ocr_failed.remove(id);
        if self.clipboard.set_ocr_text(id, text) {
            self.host.clipboard_command(ClipboardCommand::Persist);
            self.invalidate_snapshot();
            if self.visible {
                self.recompute(false);
            }
        }
    }

    /// Receive a batch of extracted icons from the native host worker.
    pub fn finish_icon_batch(&mut self, batch: Vec<(String, Pixels)>) {
        const MAX_CACHED_ICONS: usize = 192;
        if !self.visible && !self.settings_window_open {
            return;
        }
        // Applications can request an icon for every installed app, so allow enough room for
        // one icon per app while the Settings window is open to avoid evicting rows mid-list.
        let max_cached = if self.settings_window_open {
            MAX_CACHED_ICONS.max(self.catalog.apps.len())
        } else {
            MAX_CACHED_ICONS
        };
        for (key, pixels) in batch {
            self.icon_pending.remove(&key);
            self.icon_failed.remove(&key);
            if self.icons.contains_key(&key) {
                self.icon_order.retain(|existing| existing != &key);
            }
            self.icons.insert(key.clone(), pixels);
            self.icon_order.push_back(key);
        }
        while self.icons.len() > max_cached {
            let Some(oldest) = self.icon_order.pop_front() else {
                break;
            };
            self.icons.remove(&oldest);
        }
    }

    /// Receive icon requests the host could not resolve so they leave the pending set and can
    /// be retried later instead of leaving their rows on the letter fallback forever.
    pub fn finish_icon_misses(&mut self, keys: Vec<String>) {
        if !self.visible && !self.settings_window_open {
            return;
        }
        for key in keys {
            if self.icon_pending.remove(&key) {
                self.icon_failed.insert(key);
            }
        }
    }

    pub fn refresh_system_drives(&mut self) {
        self.system_drives = crate::platform::system_index_roots();
    }

    /// Effective roots for background file search: defaults plus custom folders.
    pub fn effective_file_roots(&self) -> Vec<PathBuf> {
        crate::file_index::configured_roots_with_drives(&self.settings, &self.system_drives)
    }

    /// Effective scan/exclusion options for background file search.
    pub fn effective_file_scan_options(&self) -> crate::file_index::FileScanOptions {
        crate::file_index::FileScanOptions::from_settings(&self.settings)
    }

    fn save_file_index_cache(&self) {
        let Some(path) = self.paths.file_index.as_deref() else {
            return;
        };
        if !self.settings.file_search {
            return;
        }
        let roots = self.effective_file_roots();
        if roots.is_empty() {
            return;
        }
        let options = self.effective_file_scan_options();
        if let Err(err) = crate::file_index::save_cache(path, &roots, &options, &self.files) {
            eprintln!("runecall: file index cache: {err}");
        }
    }

    /// Start (or clear) the background file index for the effective roots. The native host
    /// loads a matching disk cache on its worker and is ready immediately on a cache hit; a
    /// missing/mismatched cache triggers a scan. Explicit refreshes force a full scan.
    pub fn start_file_index(&mut self) {
        self.start_file_index_with_scan(false);
    }

    /// Rescan the enabled roots even when a valid cache is present.
    pub fn refresh_file_index(&mut self) {
        if !self.settings.file_search {
            self.settings_notice = Some(Notice::error(
                "Turn on File search before refreshing the index",
            ));
            return;
        }
        if self.files_loading {
            return;
        }
        self.start_file_index_with_scan(true);
    }

    fn start_file_index_with_scan(&mut self, force_scan: bool) {
        self.refresh_system_drives();
        self.file_index_generation = self.file_index_generation.wrapping_add(1);
        let generation = self.file_index_generation;
        self.file_issues.clear();
        self.file_scan_dirs_scanned = 0;
        self.file_scan_files_found = 0;
        self.file_scan_progress.set(0.15);
        self.file_privileged_routes.clear();
        self.file_privileged_loading = false;
        self.file_privileged_scanned_routes.clear();
        let roots = self.effective_file_roots();
        let options = self.effective_file_scan_options();
        if !self.settings.file_search || roots.is_empty() {
            self.files = Arc::new(Vec::new());
            self.privileged_files = Arc::new(Vec::new());
            self.file_index_roots.clear();
            self.file_index_options = crate::file_index::FileScanOptions::default();
            self.files_loading = false;
            self.host.refresh_files(FileScanRequest {
                generation,
                roots: Vec::new(),
                options,
                cache_path: self.paths.file_index.clone(),
                privileged_files: Arc::clone(&self.privileged_files),
                load_cache: false,
            });
            self.invalidate_snapshot();
            if self.visible {
                self.recompute(false);
            }
            return;
        }
        let roots_changed = roots.len() != self.file_index_roots.len()
            || roots.iter().any(|root| {
                !self
                    .file_index_roots
                    .iter()
                    .any(|old| crate::file_index::same_root(root, old))
            });
        let options_changed = options != self.file_index_options;
        if roots_changed && !self.privileged_files.is_empty() {
            crate::file_index::retain_files_under_roots(
                Arc::make_mut(&mut self.privileged_files),
                &roots,
            );
        }
        if options_changed && !self.files.is_empty() {
            let matches_options = crate::file_index::file_options_predicate(&roots, &options);
            Arc::make_mut(&mut self.files).retain(|file| matches_options(&file.path));
        }
        let async_cache = self.host.loads_file_index_cache_async();
        let needs_cache_load = !force_scan
            && self.paths.file_index.is_some()
            && (self.files.is_empty() || roots_changed || options_changed);
        if async_cache {
            if roots_changed && !self.files.is_empty() {
                crate::file_index::retain_files_under_roots(Arc::make_mut(&mut self.files), &roots);
            }
        } else {
            let mut cache_loaded = false;
            let mut privileged_loaded = false;
            if needs_cache_load && let Some(path) = self.paths.file_index.as_deref() {
                if let Some(cached) = crate::file_index::load_cache(path, &roots, &options) {
                    self.files = Arc::new(cached);
                    cache_loaded = true;
                }
                let privileged_path = crate::file_index::privileged_cache_path(path);
                if let Some(cached) = crate::file_index::load_cache(
                    &privileged_path,
                    &roots,
                    &crate::file_index::FileScanOptions::privileged(),
                ) {
                    self.privileged_files = Arc::new(cached);
                    privileged_loaded = true;
                }
            }
            if !cache_loaded && !self.files.is_empty() {
                crate::file_index::retain_files_under_roots(Arc::make_mut(&mut self.files), &roots);
            }
            if (cache_loaded || privileged_loaded) && !self.privileged_files.is_empty() {
                let base = Arc::unwrap_or_clone(std::mem::take(&mut self.files));
                self.files = Arc::new(crate::file_index::merge_file_lists(
                    base,
                    &self.privileged_files,
                ));
            }
        }
        self.files_loading = true;
        self.file_index_roots = roots.clone();
        self.file_index_options = options.clone();
        self.host.refresh_files(FileScanRequest {
            generation,
            roots,
            options,
            cache_path: self.paths.file_index.clone(),
            privileged_files: Arc::clone(&self.privileged_files),
            load_cache: async_cache && needs_cache_load,
        });
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
    }

    /// Start an elevated scan for protected folders discovered by the normal file scan.
    pub fn start_privileged_file_scan(&mut self) {
        if !self.settings.file_search {
            self.settings_notice = Some(Notice::error(
                "Turn on File search before indexing protected folders",
            ));
            return;
        }
        if self.file_privileged_loading {
            return;
        }
        let roots = self.effective_file_roots();
        if roots.is_empty() {
            self.settings_notice = Some(Notice::error("No folders are enabled for file search"));
            return;
        }
        let routes: Vec<PathBuf> = self
            .file_privileged_routes
            .iter()
            .filter(|route| crate::file_index::path_within_roots(route, &roots))
            .cloned()
            .collect();
        if routes.is_empty() {
            self.settings_notice = Some(Notice::info(
                "No administrator or sudo folders were skipped by the last scan",
            ));
            return;
        }
        self.file_privileged_loading = true;
        self.file_privileged_scanned_routes = routes.clone();
        self.file_scan_progress.set(0.15);
        let request = PrivilegedScanRequest {
            generation: self.file_index_generation,
            roots,
            routes,
            cache_path: self
                .paths
                .file_index
                .as_deref()
                .map(crate::file_index::privileged_cache_path),
            existing_files: Arc::clone(&self.files),
            existing_privileged: Arc::clone(&self.privileged_files),
        };
        if let Err(err) = self.host.scan_privileged_routes(request) {
            self.file_privileged_loading = false;
            self.file_privileged_scanned_routes.clear();
            self.settings_notice = Some(Notice::error(err));
        }
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
    }

    /// Called by the native worker when the background file scan completes.
    #[cfg(test)]
    pub fn finish_file_index(&mut self, files: Vec<FileEntry>, issues: Vec<String>) {
        let generation = self.file_index_generation;
        self.finish_file_index_for(generation, files, issues, Vec::new());
    }

    /// Live counters from the background scan worker while `files_loading` is true.
    pub fn update_file_scan_progress(
        &mut self,
        generation: u64,
        dirs_scanned: usize,
        files_found: usize,
    ) {
        if generation != self.file_index_generation
            || !self.settings.file_search
            || !self.files_loading
        {
            return;
        }
        self.file_scan_dirs_scanned = dirs_scanned;
        self.file_scan_files_found = files_found;
    }

    /// Pulses the indeterminate indexing bar while the Files section is open.
    pub fn poll_file_scan_progress(&mut self, now: f64, tx: &mut Tx) {
        if !(self.files_loading || self.file_privileged_loading) || !self.settings_window_open {
            return;
        }
        if self.settings_tab != SettingsTab::Files {
            return;
        }
        if self.settings.reduced_motion {
            self.file_scan_progress.set(0.35);
            return;
        }
        let wave = ((now * 4.2).sin() * 0.5 + 0.5) as f32;
        self.file_scan_progress.set(0.10 + 0.80 * wave);
        tx.wake_after(std::time::Duration::from_millis(16));
    }

    /// Completion hook carrying raw scan results (used by tests and headless hosts).
    #[cfg(test)]
    pub fn finish_file_index_for(
        &mut self,
        generation: u64,
        files: Vec<FileEntry>,
        issues: Vec<String>,
        privileged_routes: Vec<PathBuf>,
    ) {
        if generation != self.file_index_generation || !self.settings.file_search {
            return;
        }
        let merged = crate::file_index::merge_file_lists(files, &self.privileged_files);
        self.finish_file_index_computed_for(
            generation,
            Arc::new(merged),
            Arc::clone(&self.privileged_files),
            issues,
            privileged_routes,
        );
    }

    /// Completion hook when a matching disk cache was loaded and no scan is needed.
    pub fn finish_file_index_cache_ready_for(
        &mut self,
        generation: u64,
        files: Arc<Vec<FileEntry>>,
        privileged_files: Arc<Vec<FileEntry>>,
    ) {
        if generation != self.file_index_generation
            || !self.settings.file_search
            || !self.files_loading
        {
            return;
        }
        self.files = files;
        self.privileged_files = privileged_files;
        self.files_loading = false;
        self.file_scan_dirs_scanned = 0;
        self.file_scan_files_found = 0;
        self.file_scan_progress.set(0.0);
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
    }

    /// Completion hook for a background scan whose merge/sort already ran on the worker.
    pub fn finish_file_index_computed_for(
        &mut self,
        generation: u64,
        files: Arc<Vec<FileEntry>>,
        privileged_files: Arc<Vec<FileEntry>>,
        issues: Vec<String>,
        privileged_routes: Vec<PathBuf>,
    ) {
        if generation != self.file_index_generation || !self.settings.file_search {
            return;
        }
        self.files = files;
        self.privileged_files = privileged_files;
        self.file_issues = issues;
        self.file_privileged_routes = privileged_routes;
        self.files_loading = false;
        self.file_scan_dirs_scanned = 0;
        self.file_scan_files_found = 0;
        #[cfg(test)]
        self.save_file_index_cache();
        self.reset_list_scroll();
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
    }

    /// Completion hook for the elevated scan of protected folders (raw scan results).
    #[cfg(test)]
    pub fn finish_privileged_file_scan_for(
        &mut self,
        generation: u64,
        files: Vec<FileEntry>,
        issues: Vec<String>,
        privileged_routes: Vec<PathBuf>,
    ) {
        if generation != self.file_index_generation
            || !self.settings.file_search
            || !self.file_privileged_loading
        {
            return;
        }
        let roots = self.effective_file_roots();
        let scanned_routes = if self.file_privileged_scanned_routes.is_empty() {
            self.file_privileged_routes.clone()
        } else {
            self.file_privileged_scanned_routes.clone()
        };
        let (merged, merged_privileged, added) = crate::file_index::merge_privileged_scan(
            &self.files,
            &self.privileged_files,
            &scanned_routes,
            &roots,
            files,
        );
        let privileged_files = Arc::new(merged_privileged);
        if let Some(path) = self.paths.file_index.as_deref() {
            let privileged_path = crate::file_index::privileged_cache_path(path);
            if let Err(err) = crate::file_index::save_cache(
                &privileged_path,
                &roots,
                &crate::file_index::FileScanOptions::privileged(),
                &privileged_files,
            ) {
                eprintln!("runecall: privileged file index cache: {err}");
            }
        }
        self.finish_privileged_file_scan_computed_for(
            generation,
            Arc::new(merged),
            privileged_files,
            added,
            scanned_routes.len(),
            issues,
            privileged_routes,
        );
    }

    /// Completion hook for an elevated scan whose merge/sort already ran on the worker thread.
    #[allow(clippy::too_many_arguments)]
    pub fn finish_privileged_file_scan_computed_for(
        &mut self,
        generation: u64,
        files: Arc<Vec<FileEntry>>,
        privileged_files: Arc<Vec<FileEntry>>,
        added: usize,
        routes_scanned: usize,
        issues: Vec<String>,
        privileged_routes: Vec<PathBuf>,
    ) {
        if generation != self.file_index_generation
            || !self.settings.file_search
            || !self.file_privileged_loading
        {
            return;
        }
        self.files = files;
        self.privileged_files = privileged_files;
        self.file_issues.extend(issues);
        // Routes that remained unreadable even after elevation would only cause an endless UAC
        // prompt loop, so drop anything under the routes that were just submitted, while
        // preserving skipped routes outside this submission.
        let scanned_routes = std::mem::take(&mut self.file_privileged_scanned_routes);
        let prior_routes = std::mem::take(&mut self.file_privileged_routes);
        let mut remaining: Vec<PathBuf> = prior_routes
            .into_iter()
            .filter(|route| {
                !scanned_routes.iter().any(|scanned| {
                    crate::file_index::path_within_roots(route, std::slice::from_ref(scanned))
                })
            })
            .collect();
        for route in privileged_routes {
            if scanned_routes.iter().any(|scanned| {
                crate::file_index::path_within_roots(&route, std::slice::from_ref(scanned))
            }) {
                continue;
            }
            if !remaining
                .iter()
                .any(|existing| crate::file_index::same_root(existing, &route))
            {
                remaining.push(route);
            }
        }
        self.file_privileged_routes = remaining;
        self.file_privileged_loading = false;
        self.file_scan_progress.set(0.0);
        self.settings_notice = Some(if added == 0 {
            Notice::info("Privileged routes scanned - no extra files found")
        } else {
            Notice::success(format!(
                "Indexed {} file(s) from {routes_scanned} privileged folder(s)",
                crate::model::format_count(added)
            ))
        });
        self.reset_list_scroll();
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
    }

    /// Completion hook when privileged elevation was cancelled or failed.
    pub fn finish_privileged_file_scan_error_for(&mut self, generation: u64, error: String) {
        if generation != self.file_index_generation || !self.file_privileged_loading {
            return;
        }
        self.file_privileged_loading = false;
        self.file_privileged_scanned_routes.clear();
        self.file_scan_progress.set(0.0);
        self.settings_notice = Some(Notice::error(error));
    }

    /// Completion hook for a raw incremental file-index update (used by tests).
    #[cfg(test)]
    pub fn finish_file_watch_for(&mut self, generation: u64, files: Vec<FileEntry>) {
        if generation != self.file_index_generation || !self.settings.file_search {
            return;
        }
        let merged = crate::file_index::merge_file_lists(files, &self.privileged_files);
        self.finish_file_watch_computed_for(generation, Arc::new(merged));
    }

    /// Completion hook for a watcher batch already merged with privileged files off-thread.
    pub fn finish_file_watch_computed_for(&mut self, generation: u64, files: Arc<Vec<FileEntry>>) {
        if generation != self.file_index_generation || !self.settings.file_search {
            return;
        }
        let prev_id = self.previous_row_id();
        self.files = files;
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
            self.select_preserving_id(prev_id);
        }
    }

    /// Apply debounced create/remove/rename paths from the file watcher incrementally.
    pub fn on_file_paths_changed(&mut self, paths: Vec<PathBuf>) {
        if !self.settings.file_search || paths.is_empty() {
            return;
        }
        let roots = self.effective_file_roots();
        if roots.is_empty() {
            return;
        }
        let options = self.effective_file_scan_options();
        if let Some(cache_path) = self.paths.file_index.clone()
            && self.host.apply_file_watch(FileWatchRequest {
                generation: self.file_index_generation,
                roots: roots.clone(),
                options: options.clone(),
                changed: paths.clone(),
                cache_path,
            })
        {
            self.invalidate_snapshot();
            if self.visible {
                self.recompute(false);
            }
            return;
        }
        // Headless/test hosts apply synchronously so state transitions stay deterministic.
        if crate::file_index::apply_path_changes(
            Arc::make_mut(&mut self.files),
            &roots,
            &options,
            &paths,
        ) {
            self.save_file_index_cache();
            let prev_id = self.previous_row_id();
            self.invalidate_snapshot();
            if self.visible {
                self.recompute(false);
                self.select_preserving_id(prev_id);
            }
        }
    }

    /// Watcher error or buffer-overflow notification: schedule a fresh background full scan.
    pub fn on_file_watch_rescan(&mut self) {
        if self.settings.file_search {
            self.start_file_index_with_scan(true);
        }
    }

    /// Start the background Start Menu index if it has not been loaded yet.
    pub fn start_initial_index(&mut self) {
        if !self.catalog.apps_loaded {
            self.apps_loading = true;
            self.host.refresh_apps();
        }
    }

    /// Append an issue to the persistent startup warning banner.
    pub fn add_startup_warning(&mut self, message: String) {
        self.startup_warning = Some(match self.startup_warning.take() {
            Some(existing) => format!("{existing} - {message}"),
            None => message,
        });
    }

    /// Whether any persistent warning banner would be shown, without cloning issue strings.
    pub fn has_persistent_issues(&self) -> bool {
        self.startup_warning.is_some()
            || !self.config_issues.is_empty()
            || !self.entry_hotkey_issues.is_empty()
            || !self.file_issues.is_empty()
            || self.catalog.all_issues().next().is_some()
    }

    /// Issues shown in the persistent warning banner(s).
    pub fn persistent_issues(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(warning) = &self.startup_warning {
            out.push(warning.clone());
        }
        out.extend(self.config_issues.iter().cloned());
        out.extend(self.entry_hotkey_issues.iter().cloned());
        out.extend(self.file_issues.iter().cloned());
        out.extend(self.catalog.all_issues().cloned());
        out
    }

    /// Called by the native worker after it persists the store (and cleans orphaned images).
    pub fn on_clipboard_changed(&mut self) {
        self.prune_clip_icons();
        self.ensure_clipboard_ocr();
        self.reset_list_scroll();
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
    }

    /// Replace the query from tests, fixtures, or shortcut commands.
    pub fn set_query_text(&mut self, text: &str) {
        if let Some((plugin_id, command_id, _title, query)) = self.plugin_command_for_prefix(text) {
            self.open_plugin_command_without_tx(plugin_id, command_id, query);
            return;
        }
        let focused = self.query.focused;
        self.query = TextEdit::new(text);
        self.query.focused = focused;
        self.notice = None;
        self.panel_open = false;
        self.abort_script_view();
        self.subview = None;
        self.tab_switch_anim = false;
        self.recording_hotkey = None;
        self.multi_selected.clear();
        self.reset_list_scroll();
        self.reset_preview_scroll();
        self.invalidate_snapshot();
        self.maybe_schedule_live_eval();
        self.recompute(true);
    }

    /// Rebuild rows and panel actions after fixture mutation.
    pub fn refresh_overlays(&mut self) {
        self.rebuild_entries();
        self.refresh_panel_actions();
        self.auto_close_panel_if_empty();
    }

    // ---- Keyboard routing --------------------------------------------------------------------

    /// Key handler for the query input. Returns true when the key was consumed.
    pub fn handle_query_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.recording_hotkey.is_some() {
            return self.handle_hotkey_record_key(ev, tx);
        }
        if self.modal.is_open() {
            return false;
        }
        if self.panel_open {
            return self.handle_panel_filter_key(ev, tx);
        }
        if self.scope == Scope::Emoji
            && self.subview.is_none()
            && self.handle_emoji_picker_key(ev, tx)
        {
            return true;
        }
        if self.subview == Some(SubView::ScreenOcr)
            && (ev.mods.ctrl || ev.mods.cmd)
            && !ev.mods.shift
            && ev.key == Key::Enter
        {
            self.copy_screen_ocr_text(tx);
            return true;
        }
        if self.subview == Some(SubView::Plugin) && self.handle_plugin_key(ev, tx) {
            return true;
        }
        if self.subview == Some(SubView::Weather) {
            if ev.key == Key::Tab && !ev.mods.ctrl && !ev.mods.cmd && !ev.mods.alt && !ev.mods.shift
            {
                let unit = if self.weather_display_imperial() {
                    weather::WeatherUnit::Celsius
                } else {
                    weather::WeatherUnit::Fahrenheit
                };
                self.set_weather_unit(unit, tx);
                return true;
            }
            if ev.key == Key::Escape {
                if self.weather_search_active() {
                    self.clear_weather_city_search(tx);
                } else {
                    self.handle_escape(tx);
                }
                return true;
            }
            if !(ev.mods.ctrl || ev.mods.cmd || ev.mods.alt || ev.mods.shift)
                && matches!(ev.key, Key::Up | Key::Down)
                && !self.weather_search_results.is_empty()
            {
                self.move_weather_search(if ev.key == Key::Up { -1 } else { 1 }, tx);
                return true;
            }
        }
        if self.subview.is_some() {
            if ev.key == Key::Escape {
                self.handle_escape(tx);
                return true;
            }
            if let Some(ch) = ctrl_char(ev)
                && ch == ','
            {
                self.toggle_settings(tx);
                return true;
            }
            if self.handle_color_palette_key(ev, tx) {
                return true;
            }
            return false;
        }
        if !(ev.mods.ctrl || ev.mods.cmd || ev.mods.alt || ev.mods.shift)
            && matches!(&ev.key, Key::Text(text) if text == " ")
            && self.weather_space_opens_view()
        {
            self.open_weather_view(tx);
            return true;
        }
        // Alt+1..9 opens the corresponding numbered result directly. Action Drawer, modals,
        // subviews, and the Emoji grid keep their own keyboard models.
        if let Some(index) = alt_result_index(ev) {
            if self.scope != Scope::Emoji && index < self.results.len() {
                self.activate_index(index, tx);
            }
            return true;
        }
        if ev.mods.alt
            && !ev.mods.ctrl
            && !ev.mods.cmd
            && !ev.mods.shift
            && (ev.key == Key::Left || ev.key == Key::Right)
            && self.subview.is_none()
            && self.navigate_path_history(ev.key == Key::Right, tx)
        {
            return true;
        }
        if ev.mods.alt
            && ev.key == Key::Up
            && self.subview.is_none()
            && self.modal == Modal::None
            && self.browse_parent_folder(tx)
        {
            return true;
        }
        if ev.mods.alt
            && !ev.mods.ctrl
            && !ev.mods.cmd
            && !ev.mods.shift
            && self.subview.is_none()
            && (ev.key == Key::Up || ev.key == Key::Down)
        {
            self.move_section_selection(if ev.key == Key::Up { -1 } else { 1 }, tx);
            return true;
        }
        if let Some(kind) = new_entry_shortcut(ev) {
            self.start_create_entry(kind, tx);
            return true;
        }
        if ctrl_space_shortcut(ev) && self.toggle_multi_select(tx) {
            return true;
        }
        if paste_files_shortcut(ev)
            && self.path_browse_dir().is_some()
            && self.file_clipboard.is_some()
        {
            self.paste_file_clipboard(tx);
            return true;
        }
        if ev.key == Key::Right
            && !(ev.mods.ctrl || ev.mods.cmd || ev.mods.alt || ev.mods.shift)
            && self.query.anchor == self.query.focus
            && (self.query.text.is_empty() || self.query.focus == self.query.text.len())
            && self.selected_row().is_some()
            && self.open_panel(tx)
        {
            return true;
        }
        if ev.key == Key::Escape {
            self.handle_escape(tx);
            return true;
        }
        if let Some(ch) = ctrl_char(ev) {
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
                't' if self.scope == Scope::Clipboard => {
                    self.cycle_clip_filter(tx);
                    return true;
                }
                ',' => {
                    self.toggle_settings(tx);
                    return true;
                }
                '/' | '?' => {
                    self.open_guide(tx);
                    return true;
                }
                _ => {}
            }
        }
        // Shifted Ctrl combos map to Action Panel shortcuts (for example Ctrl+Shift+P to pin,
        // Ctrl+Shift+Enter to run as admin or copy extracted image text) instead of triggering
        // plain Ctrl actions.
        if (ev.mods.ctrl || ev.mods.cmd)
            && ev.mods.shift
            && let Some(action) = panel_shortcut_action(ev, &self.panel_actions)
        {
            self.run_panel_action(action, tx);
            return true;
        }
        // Never let an unmatched shifted Ctrl+Enter fall through to plain submit.
        if (ev.mods.ctrl || ev.mods.cmd) && ev.mods.shift && ev.key == Key::Enter {
            return true;
        }
        if (ev.mods.ctrl || ev.mods.cmd) && !ev.mods.shift {
            match ev.key {
                Key::Enter => {
                    self.ctrl_enter_selected(tx);
                    return true;
                }
                Key::Delete => return self.delete_selected_clip(tx),
                _ => {}
            }
        }
        // `Ctrl+Tab` drills into the highlighted folder while browsing a path;
        // `Ctrl+Shift+Tab` goes to the parent.
        if ev.key == Key::Tab && (ev.mods.ctrl || ev.mods.cmd) && !ev.mods.alt {
            if ev.mods.shift {
                if self.is_path_browsing() && self.browse_parent_folder(tx) {
                    return true;
                }
            } else if let Some(Action::BrowseFolder { path }) =
                self.selected_row().map(|row| row.action.clone())
            {
                self.browse_folder(&path, tx);
                return true;
            }
        }
        if ev.key == Key::Tab
            && !ev.mods.ctrl
            && !ev.mods.cmd
            && !ev.mods.alt
            && self.invocation_context().is_some()
        {
            self.cycle_invocation_arg(ev.mods.shift, tx);
            return true;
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
            // Plain Tab is reserved for quicklink/script arguments above; with no invocation
            // context it has no view-cycling role.
            Key::Tab => true,
            _ => false,
        }
    }

    /// Key handler for the Action Panel filter input. Unhandled keys edit the filter text.
    pub fn handle_panel_filter_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !self.panel_open {
            return false;
        }
        if ev.key == Key::Escape {
            self.handle_escape(tx);
            return true;
        }
        if ctrl_char(ev) == Some(',') {
            self.toggle_settings(tx);
            return true;
        }
        if self.scope == Scope::Emoji
            && let Some(ch) = ctrl_char(ev)
        {
            let dropdown = match ch {
                't' => Some(crate::emoji::EmojiDropdown::Category),
                'y' => Some(crate::emoji::EmojiDropdown::Tone),
                _ => None,
            };
            if let Some(dropdown) = dropdown {
                self.close_panel(tx);
                self.open_emoji_dropdown(dropdown, tx);
                return true;
            }
        }
        if ev.mods.alt
            && ev.key == Key::Up
            && self.panel_actions.contains(&PanelAction::ParentFolder)
        {
            self.run_panel_action(PanelAction::ParentFolder, tx);
            return true;
        }
        if ev.mods.alt
            && !ev.mods.ctrl
            && !ev.mods.cmd
            && !ev.mods.shift
            && ev.key == Key::Left
            && self.panel_actions.contains(&PanelAction::PathBack)
        {
            self.run_panel_action(PanelAction::PathBack, tx);
            return true;
        }
        if ev.mods.alt
            && !ev.mods.ctrl
            && !ev.mods.cmd
            && !ev.mods.shift
            && ev.key == Key::Right
            && self.panel_actions.contains(&PanelAction::PathForward)
        {
            self.run_panel_action(PanelAction::PathForward, tx);
            return true;
        }
        if !(ev.mods.ctrl || ev.mods.cmd) && !ev.mods.alt {
            match &ev.key {
                Key::Up => {
                    self.move_panel(-1, tx);
                    return true;
                }
                Key::Down => {
                    self.move_panel(1, tx);
                    return true;
                }
                Key::PageUp => {
                    self.move_panel(-5, tx);
                    return true;
                }
                Key::PageDown => {
                    self.move_panel(5, tx);
                    return true;
                }
                Key::Left if !ev.mods.shift && self.panel_filter.text.is_empty() => {
                    self.close_panel(tx);
                    return true;
                }
                Key::Tab => return true,
                Key::Enter if !ev.mods.shift => {
                    self.activate_panel(tx);
                    return true;
                }
                _ => {}
            }
        }
        if (ev.mods.ctrl || ev.mods.cmd)
            && !ev.mods.alt
            && !ev.mods.shift
            && let Some(ch) = ctrl_char(ev)
        {
            match ch {
                'k' => {
                    self.close_panel(tx);
                    return true;
                }
                'n' => {
                    self.move_panel(1, tx);
                    return true;
                }
                'p' => {
                    self.move_panel(-1, tx);
                    return true;
                }
                _ => {}
            }
        }
        if let Some(action) = panel_shortcut_action(ev, &self.panel_actions) {
            self.run_panel_action(action, tx);
            return true;
        }
        false
    }
}

fn plugin_notice_from_toast(toast: &Toast) -> Notice {
    match toast.style {
        ToastStyle::Info | ToastStyle::Loading => Notice::info(toast.title.clone()),
        ToastStyle::Success => Notice::success(toast.title.clone()),
        ToastStyle::Error => Notice::error(toast.title.clone()),
    }
}

/// Package family prefix of a packaged app AUMID (`PackageFamilyName!AppId`).
fn packaged_family_prefix(app_id: &str) -> &str {
    app_id.split_once('!').map_or(app_id, |(family, _)| family)
}

fn is_uninstallable_app_target(target: &LaunchTarget) -> bool {
    match target {
        LaunchTarget::Shortcut(path) => !path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("url")),
        LaunchTarget::App { .. } | LaunchTarget::PackagedApp { .. } => true,
        LaunchTarget::Url(_) | LaunchTarget::Script { .. } | LaunchTarget::Workflow(_) => false,
    }
}

fn app_uninstall_request(name: &str, target: &LaunchTarget) -> Option<AppUninstallRequest> {
    if !is_uninstallable_app_target(target) {
        return None;
    }
    match target {
        LaunchTarget::Shortcut(path) | LaunchTarget::App { path, .. } => {
            Some(AppUninstallRequest {
                name: name.to_owned(),
                shortcut_path: Some(path.clone()),
                packaged_id: None,
            })
        }
        LaunchTarget::PackagedApp { app_id, .. } => Some(AppUninstallRequest {
            name: name.to_owned(),
            shortcut_path: None,
            packaged_id: Some(app_id.clone()),
        }),
        LaunchTarget::Url(_) | LaunchTarget::Script { .. } | LaunchTarget::Workflow(_) => None,
    }
}

/// Map Action Panel direct shortcuts to the matching action when it is available on the row.
fn panel_shortcut_action(ev: &KeyEvent, actions: &[PanelAction]) -> Option<PanelAction> {
    let ctrl = ev.mods.ctrl || ev.mods.cmd;
    if !ctrl {
        return None;
    }
    let available = |action: PanelAction| actions.contains(&action);
    if ev.key == Key::Enter {
        if ev.mods.alt {
            return None;
        }
        if ev.mods.shift {
            return available(PanelAction::RunAsAdmin)
                .then_some(PanelAction::RunAsAdmin)
                .or_else(|| {
                    available(PanelAction::CopyOcrText).then_some(PanelAction::CopyOcrText)
                });
        }
        if available(PanelAction::CopyOnly) {
            return Some(PanelAction::CopyOnly);
        }
        if available(PanelAction::CopyImage) {
            return Some(PanelAction::CopyImage);
        }
        if available(PanelAction::PreviewFile) {
            return Some(PanelAction::PreviewFile);
        }
        return None;
    }
    if ev.key == Key::Delete && !ev.mods.shift && !ev.mods.alt {
        return available(PanelAction::DeleteClipboard).then_some(PanelAction::DeleteClipboard);
    }
    let ch = match &ev.key {
        Key::Command(c) => *c,
        Key::Text(t) if t.chars().count() == 1 => t.chars().next()?,
        _ => return None,
    };
    if ev.mods.alt && !ev.mods.shift && ch.eq_ignore_ascii_case(&'n') {
        return available(PanelAction::NewFile).then_some(PanelAction::NewFile);
    }
    if ev.mods.alt || !ev.mods.shift {
        return None;
    }
    let action = match ch.to_ascii_lowercase() {
        'c' => PanelAction::CopyPath,
        'e' => PanelAction::OpenFileLocation,
        't' => PanelAction::OpenInTerminal,
        'p' => PanelAction::TogglePin,
        'h' => PanelAction::ToggleHidden,
        'n' => PanelAction::NewFolder,
        'v' => {
            if available(PanelAction::PasteEmoji) {
                PanelAction::PasteEmoji
            } else if available(PanelAction::PasteFiles) {
                PanelAction::PasteFiles
            } else {
                PanelAction::PastePlainText
            }
        }
        _ => return None,
    };
    available(action).then_some(action)
}

fn script_toast_summary(name: &str, result: &ScriptRunResult) -> (String, String) {
    if result.cancelled {
        return ("Script cancelled".to_owned(), name.to_owned());
    }
    if let Some(error) = &result.error {
        return (format!("{name} failed"), preview_line(error, 70));
    }
    let failed = result.exit_code != Some(0);
    let output = if failed && !result.stderr.is_empty() {
        result.stderr.clone()
    } else {
        combined_script_output(&result.stdout, &result.stderr)
    };
    let preview = output
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| preview_line(line, 70))
        .filter(|line| !line.is_empty())
        .unwrap_or_else(|| {
            if failed {
                "No error output".to_owned()
            } else {
                "Completed".to_owned()
            }
        });
    match result.exit_code {
        Some(0) => (format!("{name} finished"), preview),
        Some(code) => (format!("{name} failed (exit {code})"), preview),
        None => (format!("{name} failed"), preview),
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

/// Convert a Rune `KeyEvent` into canonical lowercase shortcut syntax (e.g. `"ctrl+shift+v"`).
/// Returns `None` for bare non-function keys without a modifier.
fn shortcut_string_from_event(ev: &KeyEvent) -> Option<String> {
    let key_name = match &ev.key {
        Key::Text(t) => match t.as_str() {
            " " => "space".to_owned(),
            s if s.chars().count() == 1 => {
                let ch = s.chars().next()?;
                if ch.is_ascii_graphic() {
                    ch.to_ascii_lowercase().to_string()
                } else {
                    return None;
                }
            }
            _ => return None,
        },
        Key::Command(' ') => "space".to_owned(),
        Key::Command(c) if c.is_ascii_graphic() => c.to_ascii_lowercase().to_string(),
        Key::Function(n) => format!("f{n}"),
        Key::Enter => "enter".to_owned(),
        Key::Tab => "tab".to_owned(),
        Key::Backspace => "backspace".to_owned(),
        Key::Delete => "delete".to_owned(),
        Key::Home => "home".to_owned(),
        Key::End => "end".to_owned(),
        Key::PageUp => "pageup".to_owned(),
        Key::PageDown => "pagedown".to_owned(),
        Key::Up => "up".to_owned(),
        Key::Down => "down".to_owned(),
        Key::Left => "left".to_owned(),
        Key::Right => "right".to_owned(),
        _ => return None,
    };
    let mut parts: Vec<String> = Vec::new();
    if ev.mods.ctrl {
        parts.push("ctrl".to_owned());
    }
    if ev.mods.alt {
        parts.push("alt".to_owned());
    }
    if ev.mods.shift {
        parts.push("shift".to_owned());
    }
    if ev.mods.logo || (cfg!(any(target_os = "macos", target_os = "ios")) && ev.mods.cmd) {
        parts.push("super".to_owned());
    }
    let has_mod = !parts.is_empty();
    let is_fn = matches!(ev.key, Key::Function(_));
    if !has_mod && !is_fn {
        return None;
    }
    parts.push(key_name);
    let chord = parts.join("+");
    chord.parse::<rune::Shortcut>().ok()?;
    Some(chord)
}

fn unique_copy_target(
    host: &dyn UiHost,
    dest: &Path,
    file_name: &std::ffi::OsStr,
    is_dir: bool,
    planned: &[PathBuf],
) -> PathBuf {
    let raw = file_name.to_string_lossy();
    let original = dest.join(file_name);
    if !host.path_exists(&original)
        && !planned
            .iter()
            .any(|planned| crate::path_browse::same_path(planned, &original))
    {
        return original;
    }
    let (stem, ext) = if is_dir {
        (raw.into_owned(), String::new())
    } else {
        match raw.rfind('.') {
            Some(dot) if dot > 0 => (raw[..dot].to_owned(), raw[dot..].to_owned()),
            _ => (raw.into_owned(), String::new()),
        }
    };
    for n in 1..=9999u32 {
        let name = if n == 1 {
            format!("{stem} - Copy{ext}")
        } else {
            format!("{stem} - Copy ({n}){ext}")
        };
        let candidate = dest.join(name);
        if !host.path_exists(&candidate)
            && !planned
                .iter()
                .any(|planned| crate::path_browse::same_path(planned, &candidate))
        {
            return candidate;
        }
    }
    dest.join(format!("{stem} - Copy{ext}"))
}

fn unique_zip_target(host: &dyn UiHost, dir: &Path, stem: &str) -> PathBuf {
    let first = dir.join(format!("{stem}.zip"));
    if !host.path_exists(&first) {
        return first;
    }
    for n in 2..=9999u32 {
        let candidate = dir.join(format!("{stem} ({n}).zip"));
        if !host.path_exists(&candidate) {
            return candidate;
        }
    }
    first
}

fn shortcut_char(ev: &KeyEvent) -> Option<char> {
    match &ev.key {
        Key::Command(c) => Some(*c),
        Key::Text(t) if t.chars().count() == 1 => t.chars().next(),
        _ => None,
    }
}

/// `Ctrl+Shift+N` starts New Folder; `Ctrl+Alt+N` starts New File.
fn new_entry_shortcut(ev: &KeyEvent) -> Option<NewEntryKind> {
    if !(ev.mods.ctrl || ev.mods.cmd) {
        return None;
    }
    let ch = shortcut_char(ev)?;
    if !ch.eq_ignore_ascii_case(&'n') {
        return None;
    }
    if ev.mods.shift && !ev.mods.alt {
        Some(NewEntryKind::Folder)
    } else if ev.mods.alt && !ev.mods.shift {
        Some(NewEntryKind::File)
    } else {
        None
    }
}

fn ctrl_space_shortcut(ev: &KeyEvent) -> bool {
    (ev.mods.ctrl || ev.mods.cmd)
        && !ev.mods.alt
        && !ev.mods.shift
        && match &ev.key {
            Key::Command(' ') => true,
            Key::Text(t) => t == " ",
            _ => false,
        }
}

fn paste_files_shortcut(ev: &KeyEvent) -> bool {
    (ev.mods.ctrl || ev.mods.cmd)
        && ev.mods.shift
        && !ev.mods.alt
        && shortcut_char(ev).is_some_and(|ch| ch.eq_ignore_ascii_case(&'v'))
}

fn path_contains(parent: &Path, child: &Path) -> bool {
    crate::path_browse::path_contains(parent, child)
}

/// Detect plain `Alt+1` through `Alt+9` across Rune's `Command` and modified-text forms,
/// returning the zero-based result index.
fn alt_result_index(ev: &KeyEvent) -> Option<usize> {
    if !ev.mods.alt || ev.mods.ctrl || ev.mods.cmd || ev.mods.shift || ev.mods.logo {
        return None;
    }
    let ch = match &ev.key {
        Key::Command(c) => *c,
        Key::Text(t) if t.chars().count() == 1 => t.chars().next()?,
        _ => return None,
    };
    match ch {
        '1'..='9' => Some((ch as u8 - b'1') as usize),
        _ => None,
    }
}

/// Detect plain `Ctrl+K`, `Ctrl+N`, `Ctrl+P`, `Ctrl+,` across Rune's `Command` and
/// modified-text forms. Shifted combos are handled by the Action Panel shortcut table.
fn ctrl_char(ev: &KeyEvent) -> Option<char> {
    if !(ev.mods.ctrl || ev.mods.cmd) || ev.mods.alt || ev.mods.shift {
        return None;
    }
    match &ev.key {
        Key::Command(c) => Some(c.to_ascii_lowercase()),
        Key::Text(t) => t.chars().next().map(|c| c.to_ascii_lowercase()),
        _ => None,
    }
}

/// `App::on_close` hook for OS-initiated window close.
pub fn on_window_closed(s: &mut AppState, _tx: &mut Tx) {
    s.handle_window_closed();
    s.host.schedule_memory_trim();
}

fn contains_ascii_case_insensitive(haystack: &str, needle_lower: &str) -> bool {
    let needle = needle_lower.as_bytes();
    if needle.is_empty() {
        return true;
    }
    haystack
        .as_bytes()
        .windows(needle.len())
        .any(|window| window.eq_ignore_ascii_case(needle))
}

fn cmp_ascii_case_insensitive(left: &str, right: &str) -> std::cmp::Ordering {
    let mut left = left.bytes().map(|byte| byte.to_ascii_lowercase());
    let mut right = right.bytes().map(|byte| byte.to_ascii_lowercase());
    loop {
        match (left.next(), right.next()) {
            (Some(a), Some(b)) => match a.cmp(&b) {
                std::cmp::Ordering::Equal => continue,
                other => return other,
            },
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
        }
    }
}

/// App poll hook used to register global shortcuts once the native event loop is running and to
/// advance the Frutiger Aero `Live<f32>` animation clock while visible and ready.
pub fn poll_app(s: &mut AppState, now: f64, tx: &mut Tx) -> bool {
    const MAX_NOT_RUNNING_ATTEMPTS: u8 = 100;
    let mut changed = false;
    if !s.shortcuts_ready {
        let main_hk = s.settings.hotkey.clone();
        let clip_hk = s.settings.clipboard_hotkey.clone();
        let main_result = s.host.set_hotkey(HotkeyTarget::Main, &main_hk);
        let clip_result =
            (!clip_hk.is_empty()).then(|| s.host.set_hotkey(HotkeyTarget::Clipboard, &clip_hk));
        let not_running = main_result
            .as_ref()
            .err()
            .is_some_and(|err| err.kind == HotkeyErrorKind::NotRunning)
            || clip_result
                .as_ref()
                .and_then(|result| result.as_ref().err())
                .is_some_and(|err| err.kind == HotkeyErrorKind::NotRunning);
        if not_running && s.shortcut_attempts < MAX_NOT_RUNNING_ATTEMPTS {
            s.shortcut_attempts = s.shortcut_attempts.saturating_add(1);
            tx.wake_after(std::time::Duration::from_millis(50));
        } else {
            let mut add_warning = |s: &mut AppState, message: String| {
                eprintln!("runecall: {message}");
                s.add_startup_warning(message);
                changed = true;
            };
            if let Err(err) = main_result {
                add_warning(s, format!("{err}. {}", err.startup_hint()));
            }
            if let Some(Err(err)) = clip_result {
                add_warning(
                    s,
                    format!("Clipboard hotkey: {err}. {}", err.startup_hint()),
                );
            }
            s.shortcuts_ready = true;
            s.sync_entry_hotkeys();
            if !s.entry_hotkey_issues.is_empty() {
                changed = true;
            }
        }
    }
    s.poll_aero_animation(now, tx);
    s.poll_file_scan_progress(now, tx);
    s.poll_onboarding_animation(now, tx);
    if s.poll_search_status(tx) {
        changed = true;
    }
    changed
}

/// App-level key fallback used when focus is not in the query field.
pub fn handle_app_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !s.visible {
        if s.settings_window_open {
            return s.handle_settings_window_key(ev, tx);
        }
        return false;
    }
    if s.recording_hotkey.is_some() {
        return s.handle_hotkey_record_key(ev, tx);
    }
    if s.handle_onboarding_key(ev, tx) {
        return true;
    }
    if s.handle_dependency_modal_shortcut(ev, tx) {
        return true;
    }
    if s.handle_patch_notes_key(ev, tx) {
        return true;
    }
    if s.subview == Some(SubView::Plugin) && s.handle_plugin_key(ev, tx) {
        return true;
    }
    if ev.key == Key::Escape {
        s.handle_escape(tx);
        return true;
    }
    if s.panel_open {
        return s.handle_panel_filter_key(ev, tx);
    }
    if s.modal == Modal::None
        && s.subview == Some(SubView::ScreenOcr)
        && (ev.mods.ctrl || ev.mods.cmd)
        && !ev.mods.shift
        && ev.key == Key::Enter
    {
        s.copy_screen_ocr_text(tx);
        return true;
    }
    if s.modal == Modal::None
        && !s.panel_open
        && s.subview == Some(SubView::Plugin)
        && !s.plugin_view_is_form()
    {
        if let Some(text) = plain_text_key(ev) {
            s.query.focused = true;
            s.query.insert(&text);
            s.on_query_changed(tx);
            tx.focus("query", false);
            return true;
        }
        if plain_edit_key(ev) {
            s.query.focused = true;
            let _ = s.query.key(ev, None);
            s.on_query_changed(tx);
            tx.focus("query", false);
            return true;
        }
    }
    if s.modal == Modal::None && !s.panel_open && s.subview.is_some() {
        if let Some(text) = plain_text_key(ev) {
            return s.type_to_search_from_subview(&text, tx);
        }
        if plain_edit_key(ev) {
            return s.edit_query_from_subview(ev, tx);
        }
    }
    if s.modal == Modal::None && ctrl_char(ev) == Some(',') {
        s.toggle_settings(tx);
        return true;
    }
    false
}

fn canonical_usage_id(row_id: &str) -> std::borrow::Cow<'_, str> {
    if let Some(rest) = row_id.strip_prefix("plugin-prompt:") {
        std::borrow::Cow::Owned(format!("plugin:{rest}"))
    } else if let Some(rest) = row_id.strip_prefix("view-prompt:") {
        std::borrow::Cow::Owned(format!("view:{rest}"))
    } else if row_id == "tool:settings" {
        std::borrow::Cow::Borrowed("builtin:settings")
    } else if row_id == "tool:guide" {
        std::borrow::Cow::Borrowed("builtin:guide")
    } else {
        std::borrow::Cow::Borrowed(row_id)
    }
}

fn is_text_edit_shortcut(ev: &KeyEvent) -> bool {
    let ctrl = ev.mods.ctrl || ev.mods.cmd;
    ctrl && !ev.mods.shift
        && !ev.mods.alt
        && matches!(ctrl_char(ev), Some('a' | 'c' | 'v' | 'x' | 'z' | 'y'))
}

fn parse_plugin_shortcut(shortcut: &str) -> Option<(bool, bool, bool, String)> {
    let mut want_ctrl = false;
    let mut want_shift = false;
    let mut want_alt = false;
    let mut key_token: Option<String> = None;
    for raw in shortcut.split('+') {
        let token = raw.trim().to_ascii_lowercase();
        if token.is_empty() {
            continue;
        }
        match token.as_str() {
            "ctrl" | "control" | "cmd" | "command" | "meta" => want_ctrl = true,
            "shift" => want_shift = true,
            "alt" | "option" => want_alt = true,
            _ => {
                if key_token.is_some() {
                    return None;
                }
                key_token = Some(token);
            }
        }
    }
    let token = key_token?;
    let is_fn_key = token.starts_with('f')
        && token.len() >= 2
        && token.len() <= 3
        && token[1..]
            .parse::<u8>()
            .is_ok_and(|n| (1..=12).contains(&n));
    if !want_ctrl && !want_shift && !want_alt && !is_fn_key {
        return None;
    }
    Some((want_ctrl, want_shift, want_alt, token))
}

fn plugin_shortcut_matches_chord(shortcut: &str, chord: &str) -> bool {
    let Some(left) = parse_plugin_shortcut(shortcut) else {
        return false;
    };
    let Some(right) = parse_plugin_shortcut(chord) else {
        return false;
    };
    left == right
}

fn plugin_shortcut_matches(shortcut: &str, ev: &KeyEvent) -> bool {
    let Some((want_ctrl, want_shift, want_alt, token)) = parse_plugin_shortcut(shortcut) else {
        return false;
    };
    let has_ctrl = ev.mods.ctrl || ev.mods.cmd;
    if has_ctrl != want_ctrl || ev.mods.shift != want_shift || ev.mods.alt != want_alt {
        return false;
    }
    match token.as_str() {
        "enter" | "return" => ev.key == Key::Enter,
        "tab" => ev.key == Key::Tab,
        "space" => matches!(&ev.key, Key::Text(t) if t == " ") || ev.key == Key::Command(' '),
        "backspace" => ev.key == Key::Backspace,
        "delete" | "del" => ev.key == Key::Delete,
        "escape" | "esc" => ev.key == Key::Escape,
        "up" => ev.key == Key::Up,
        "down" => ev.key == Key::Down,
        "left" => ev.key == Key::Left,
        "right" => ev.key == Key::Right,
        "home" => ev.key == Key::Home,
        "end" => ev.key == Key::End,
        "pageup" => ev.key == Key::PageUp,
        "pagedown" => ev.key == Key::PageDown,
        "f1" => ev.key == Key::Function(1),
        "f2" => ev.key == Key::Function(2),
        "f3" => ev.key == Key::Function(3),
        "f4" => ev.key == Key::Function(4),
        "f5" => ev.key == Key::Function(5),
        "f6" => ev.key == Key::Function(6),
        "f7" => ev.key == Key::Function(7),
        "f8" => ev.key == Key::Function(8),
        "f9" => ev.key == Key::Function(9),
        "f10" => ev.key == Key::Function(10),
        "f11" => ev.key == Key::Function(11),
        "f12" => ev.key == Key::Function(12),
        s if s.len() == 1 => {
            let expected = s.as_bytes()[0].to_ascii_lowercase();
            match &ev.key {
                Key::Command(ch) => ch.is_ascii() && (*ch as u8).to_ascii_lowercase() == expected,
                Key::Text(text) if text.len() == 1 => {
                    text.as_bytes()[0].to_ascii_lowercase() == expected
                }
                _ => false,
            }
        }
        _ => false,
    }
}

/// `Ctrl+Tab` / `Ctrl+Shift+Tab` for cycling Settings tabs.
fn ctrl_tab_shortcut(ev: &KeyEvent) -> bool {
    (ev.mods.ctrl || ev.mods.cmd) && !ev.mods.alt && ev.key == Key::Tab
}

/// Backspace/Delete that should resume search and edit the query from a non-text subview control.
fn plain_edit_key(ev: &KeyEvent) -> bool {
    !ev.mods.ctrl && !ev.mods.cmd && !ev.mods.alt && matches!(ev.key, Key::Backspace | Key::Delete)
}

/// Printable text that should resume search when typed on a non-text subview control.
fn plain_text_key(ev: &KeyEvent) -> Option<String> {
    if ev.mods.ctrl || ev.mods.cmd || ev.mods.alt {
        return None;
    }
    let text = match &ev.key {
        Key::Text(text) => text.clone(),
        Key::Command(ch) if !ch.is_control() => ch.to_string(),
        _ => return None,
    };
    if text.is_empty() || text.chars().all(char::is_whitespace) {
        return None;
    }
    Some(text)
}

fn hotkey_record_key(target: &HotkeyTarget) -> String {
    match target {
        HotkeyTarget::Main => "hotkey-main-record".to_owned(),
        HotkeyTarget::Clipboard => "hotkey-clipboard-record".to_owned(),
        HotkeyTarget::Entry(id) => {
            format!("{}-record", crate::model::entry_hotkey_key(id))
        }
    }
}
