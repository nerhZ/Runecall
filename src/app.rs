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
mod helpers;
mod hotkeys;
mod init;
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

pub(crate) use helpers::*;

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
