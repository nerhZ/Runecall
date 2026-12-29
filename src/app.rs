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

mod actions;
mod aliases;
mod appearance;
mod background;
mod backup;
mod capture_tools;
mod catalog;
mod clipboard_actions;
mod emoji;
mod escape;
mod eval;
mod files;
mod files_index;
mod hotkeys;
mod input;
mod lifecycle;
mod live_eval;
mod modals;
mod onboarding;
mod panel_actions;
mod panel_run;
mod panels;
mod persistence;
mod plugin_artwork;
mod plugin_events;
mod plugin_input;
mod plugins_settings;
mod scripts;
mod search;
mod search_runtime;
mod selection;
mod settings_toggles;
mod settings_window;
mod subviews;
mod system_controls;
mod timers;
mod updates;
mod view_state;
mod weather_state;
mod workflows;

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
