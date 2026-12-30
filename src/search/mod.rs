//! Unified search, ranking, dynamic rows, sections, and fuzzy highlighting.

pub mod url;
pub mod worker;

mod aliases;
mod builtins;
mod clipboard;
mod emoji;
mod files;
mod generators;
mod matching;
mod rows;
mod suggestions;
mod system_controls;
mod timers;

use aliases::*;
use builtins::*;
use clipboard::*;
use emoji::*;
use files::*;
use generators::*;
use matching::*;
use rows::*;
use suggestions::*;
use system_controls::*;
use timers::*;

use std::borrow::Cow;
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::{Arc, OnceLock};

use nucleo_matcher::{Config, Matcher as NucleoMatcher, Utf32Str};
use unicode_segmentation::UnicodeSegmentation;

use runecall_plugin_proto::manifest::{CommandMode, CommandSpec};
use runecall_plugin_proto::rpc::IndexEntry;

use crate::audio::{AudioAction, AudioDevice, AudioFlow, AudioInfo, AudioQuery, AudioState};
use crate::brightness::{BrightnessAction, BrightnessQuery, BrightnessState};
use crate::clipboard::MAX_SEARCH_CHARS;
use crate::file_index;
use crate::media::{MediaAction, MediaQuery, MediaState};
use crate::model::{
    Action, AppEntry, AppTier, BuiltinAction, Catalog, ClipEntry, ClipFilter, ClipKind,
    CommandEntry, FileEntry, LaunchTarget, ResultRow, RowKind, Scope, Section, SystemAction,
    WindowEntry,
};
use crate::plugins::DiscoveredPlugin;
use crate::system_status::SystemStatusInfo;
use crate::timers::{TimerAction, TimerQuery, TimerState};
use crate::usage::Usage;

/// Hard cap on rows returned for one query.
pub const MAX_ROWS: usize = 64;
/// Maximum idle suggestions in the All scope.
pub const SUGGESTION_LIMIT: usize = 16;
/// Characters kept in the collapsed clipboard row title.
pub const CLIP_TITLE_CHARS: usize = 84;
/// Lines shown in the compact clipboard preview fallback.
pub const CLIP_PREVIEW_LINES: usize = 6;
/// Characters per preview line.
pub const CLIP_PREVIEW_LINE_CHARS: usize = 112;

/// Search knobs copied from settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchOptions {
    pub include_noise: bool,
    pub web_fallback: bool,
    pub run_command_fallback: bool,
}

/// Reusable fuzzy matcher with scratch buffers so candidate matching does not allocate per call.
struct Matcher {
    inner: NucleoMatcher,
    hay_buf: Vec<char>,
    needle_buf: Vec<char>,
    hay_lower: String,
    needle_lower: String,
}

impl Matcher {
    fn new(config: Config) -> Self {
        Self {
            inner: NucleoMatcher::new(config),
            hay_buf: Vec::new(),
            needle_buf: Vec::new(),
            hay_lower: String::new(),
            needle_lower: String::new(),
        }
    }

    fn fuzzy_match(&mut self, text: &str, needle: &str) -> Option<u32> {
        if text.is_ascii() && needle.is_ascii() {
            self.hay_lower.clear();
            self.hay_lower.push_str(text);
            self.hay_lower.make_ascii_lowercase();
            self.needle_lower.clear();
            self.needle_lower.push_str(needle);
            self.needle_lower.make_ascii_lowercase();
            self.hay_buf.clear();
            self.needle_buf.clear();
            let hay = Utf32Str::new(&self.hay_lower, &mut self.hay_buf);
            let pat = Utf32Str::new(&self.needle_lower, &mut self.needle_buf);
            self.inner.fuzzy_match(hay, pat).map(u32::from)
        } else {
            self.hay_buf.clear();
            self.needle_buf.clear();
            let hay = Utf32Str::new(text, &mut self.hay_buf);
            let pat = Utf32Str::new(needle, &mut self.needle_buf);
            self.inner.fuzzy_match(hay, pat).map(u32::from)
        }
    }

    fn fuzzy_indices(&mut self, text: &str, needle: &str, indices: &mut Vec<u32>) -> bool {
        if text.is_ascii() && needle.is_ascii() {
            self.hay_lower.clear();
            self.hay_lower.push_str(text);
            self.hay_lower.make_ascii_lowercase();
            self.needle_lower.clear();
            self.needle_lower.push_str(needle);
            self.needle_lower.make_ascii_lowercase();
            self.hay_buf.clear();
            self.needle_buf.clear();
            let hay = Utf32Str::new(&self.hay_lower, &mut self.hay_buf);
            let pat = Utf32Str::new(&self.needle_lower, &mut self.needle_buf);
            self.inner.fuzzy_indices(hay, pat, indices).is_some()
        } else {
            self.hay_buf.clear();
            self.needle_buf.clear();
            let hay = Utf32Str::new(text, &mut self.hay_buf);
            let pat = Utf32Str::new(needle, &mut self.needle_buf);
            self.inner.fuzzy_indices(hay, pat, indices).is_some()
        }
    }
}

/// Case-insensitive prefix check that avoids allocating a lowercase copy for ASCII text.
fn starts_with_ignore_case(haystack: &str, needle_lower: &str) -> bool {
    if haystack.is_ascii() && needle_lower.is_ascii() {
        let hay = haystack.as_bytes();
        let needle = needle_lower.as_bytes();
        hay.len() >= needle.len()
            && hay[..needle.len()]
                .iter()
                .zip(needle)
                .all(|(h, n)| h.to_ascii_lowercase() == *n)
    } else {
        haystack.to_lowercase().starts_with(needle_lower)
    }
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            include_noise: false,
            web_fallback: true,
            run_command_fallback: false,
        }
    }
}

/// Cooperative cancellation for a background search generation.
#[derive(Clone, Copy)]
pub struct SearchCancel<'a> {
    latest: &'a AtomicU64,
    generation: u64,
}

impl SearchCancel<'_> {
    fn is_cancelled(&self) -> bool {
        self.latest.load(AtomicOrdering::Acquire) > self.generation
    }
}

/// Everything search needs, borrowed for the duration of one computation.
pub struct SearchInput<'a> {
    pub query: &'a str,
    pub scope: Scope,
    pub cancel: Option<SearchCancel<'a>>,
    pub catalog: &'a Catalog,
    pub windows: &'a [WindowEntry],
    pub clipboard: &'a [ClipEntry],
    pub usage: &'a Usage,
    pub paused: bool,
    pub now: u64,
    pub max_rows: usize,
    pub pinned: &'a [String],
    pub hidden: &'a [String],
    pub aliases: &'a BTreeMap<String, String>,
    pub clip_filter: ClipFilter,
    pub eval_history: &'a [crate::eval::EvalHistoryEntry],
    pub currency: &'a crate::eval::CurrencyRates,
    pub eval_config: &'a crate::eval::EngineConfig,
    pub locale: &'a crate::eval::LocaleFormat,
    pub live_eval: Option<&'a crate::eval::EvaluationResult>,
    pub options: &'a SearchOptions,
    pub files: &'a [FileEntry],
    pub timers: &'a TimerState,
    pub brightness: &'a BrightnessState,
    pub system_status: &'a SystemStatusInfo,
    pub audio: &'a AudioState,
    pub media: &'a MediaState,
    pub paste_stack: &'a [String],
    pub emoji_tab: crate::emoji::EmojiTab,
    pub emoji_category: crate::emoji::EmojiCategory,
    pub emoticon_category: crate::kaomoji::EmoticonCategory,
    pub emoji_skin_tone: u8,
    pub view_keywords: &'a BTreeMap<String, String>,
    pub plugin_keywords: &'a BTreeMap<String, String>,
    pub plugins: &'a [DiscoveredPlugin],
    pub plugin_indices: &'a HashMap<String, Vec<IndexEntry>>,
}

/// Owned snapshot handed to the background search worker.
#[derive(Clone, Debug, Default)]
pub struct SearchSnapshot {
    pub catalog: Arc<Catalog>,
    pub windows: Vec<WindowEntry>,
    pub clipboard: Arc<Vec<ClipEntry>>,
    pub usage: Arc<Usage>,
    pub paused: bool,
    pub now: u64,
    pub max_rows: usize,
    pub pinned: Vec<String>,
    pub hidden: Vec<String>,
    pub aliases: BTreeMap<String, String>,
    pub clip_filter: ClipFilter,
    pub eval_history: Arc<Vec<crate::eval::EvalHistoryEntry>>,
    pub currency: crate::eval::CurrencyRates,
    pub eval_config: crate::eval::EngineConfig,
    pub locale: crate::eval::LocaleFormat,
    pub live_eval: Option<crate::eval::EvaluationResult>,
    pub options: SearchOptions,
    pub files: Arc<Vec<FileEntry>>,
    pub timers: TimerState,
    pub brightness: BrightnessState,
    pub system_status: SystemStatusInfo,
    pub audio: AudioState,
    pub media: MediaState,
    pub paste_stack: Vec<String>,
    pub emoji_tab: crate::emoji::EmojiTab,
    pub emoji_category: crate::emoji::EmojiCategory,
    pub emoticon_category: crate::kaomoji::EmoticonCategory,
    pub emoji_skin_tone: u8,
    pub view_keywords: BTreeMap<String, String>,
    pub plugin_keywords: BTreeMap<String, String>,
    pub plugins: Arc<Vec<DiscoveredPlugin>>,
    pub plugin_indices: Arc<HashMap<String, Vec<IndexEntry>>>,
}

impl SearchSnapshot {
    pub fn input<'a>(&'a self, query: &'a str, scope: Scope) -> SearchInput<'a> {
        self.input_with_cancel(query, scope, None)
    }

    pub fn input_with_cancel<'a>(
        &'a self,
        query: &'a str,
        scope: Scope,
        cancel: Option<SearchCancel<'a>>,
    ) -> SearchInput<'a> {
        SearchInput {
            query,
            scope,
            cancel,
            catalog: &self.catalog,
            windows: &self.windows,
            clipboard: &self.clipboard,
            usage: &self.usage,
            paused: self.paused,
            now: self.now,
            max_rows: self.max_rows,
            pinned: &self.pinned,
            hidden: &self.hidden,
            aliases: &self.aliases,
            clip_filter: self.clip_filter,
            eval_history: &self.eval_history,
            currency: &self.currency,
            eval_config: &self.eval_config,
            locale: &self.locale,
            live_eval: self.live_eval.as_ref(),
            options: &self.options,
            files: &self.files,
            timers: &self.timers,
            brightness: &self.brightness,
            system_status: &self.system_status,
            audio: &self.audio,
            media: &self.media,
            paste_stack: &self.paste_stack,
            emoji_tab: self.emoji_tab,
            emoji_category: self.emoji_category,
            emoticon_category: self.emoticon_category,
            emoji_skin_tone: self.emoji_skin_tone,
            view_keywords: &self.view_keywords,
            plugin_keywords: &self.plugin_keywords,
            plugins: &self.plugins,
            plugin_indices: &self.plugin_indices,
        }
    }
}

/// Ranked rows plus optional explicit-calculator feedback (only for queries starting with `=`).
#[derive(Clone, Debug, Default)]
pub struct SearchOutput {
    pub rows: Vec<ResultRow>,
    pub calc_error: Option<String>,
}

/// Run one search from an owned snapshot (used by workers and tests).
pub fn search_snapshot(snapshot: &SearchSnapshot, query: &str, scope: Scope) -> SearchOutput {
    search(&snapshot.input(query, scope))
}

/// Run one search that can cooperatively abandon stale background generations.
pub fn search_snapshot_with_cancel(
    snapshot: &SearchSnapshot,
    query: &str,
    scope: Scope,
    latest: Option<(&AtomicU64, u64)>,
) -> SearchOutput {
    let cancel = latest.map(|(latest, generation)| SearchCancel { latest, generation });
    search(&snapshot.input_with_cancel(query, scope, cancel))
}

pub(super) struct IdSets<'a> {
    pub(super) hidden: HashSet<&'a str>,
    pub(super) pinned: HashSet<&'a str>,
}

impl<'a> IdSets<'a> {
    pub(super) fn from_input(input: &SearchInput<'a>) -> Self {
        Self {
            hidden: input.hidden.iter().map(String::as_str).collect(),
            pinned: input.pinned.iter().map(String::as_str).collect(),
        }
    }

    pub(super) fn is_hidden(&self, id: &str) -> bool {
        !self.hidden.is_empty() && self.hidden.contains(id)
    }

    pub(super) fn is_pinned(&self, id: &str) -> bool {
        !self.pinned.is_empty() && self.pinned.contains(id)
    }
}

/// Run one search.
pub fn search(input: &SearchInput<'_>) -> SearchOutput {
    let raw_query = input.query.trim();
    let has_clips = !input.clipboard.is_empty();
    let ids = IdSets::from_input(input);

    let eval_ctx = crate::eval::EngineContext {
        config: input.eval_config,
        now_unix: input.now,
        currency: input.currency,
        locale: input.locale,
    };

    // Explicit calculator mode applies to All scope (so Clipboard/Windows can search `=SUM(...)`).
    // When empty after `=`, show recent 90-day evaluation history if available.
    if input.scope == Scope::All
        && let Some((mode, result)) = crate::eval::evaluate_explicit_math(raw_query, &eval_ctx)
    {
        if mode == "empty" && !input.eval_history.is_empty() {
            let rows = input
                .eval_history
                .iter()
                .take(input.max_rows)
                .map(|entry| history_row(entry).in_section(Section::Recent))
                .collect();
            return SearchOutput {
                rows,
                calc_error: None,
            };
        }
        return match result {
            Ok(eval_res) => SearchOutput {
                rows: vec![eval_row(eval_res)],
                calc_error: None,
            },
            Err(err) => SearchOutput {
                rows: Vec::new(),
                calc_error: Some(err),
            },
        };
    }

    // Browse recent calculation history via `calc ` in root scope.
    if input.scope == Scope::All {
        let lower_raw = input.query.trim_start().to_ascii_lowercase();
        if let Some(rest) = lower_raw.strip_prefix("calc ")
            && rest.trim().is_empty()
            && !input.eval_history.is_empty()
        {
            let rows = input
                .eval_history
                .iter()
                .take(input.max_rows)
                .map(|entry| history_row(entry).in_section(Section::Recent))
                .collect();
            return SearchOutput {
                rows,
                calc_error: None,
            };
        }
    }

    let needle_storage = compact_query(raw_query);

    // Generator catalogue: exact `gen`/`generator`/`generators` (with optional filter) always
    // wins; bare intermediate prefixes (`gene`..`generato`) and conservative typos defer to any
    // exact custom view or plugin keyword configured for the same word.
    if matches!(input.scope, Scope::All | Scope::Commands) {
        if let Some(rest) = crate::eval::generators::exact_catalog_rest(raw_query) {
            return generator_catalog_output(input, rest);
        }
        let lower_raw = raw_query.to_ascii_lowercase();
        let approx_generator = crate::eval::generators::catalog_rest(raw_query).is_some()
            || command_typo_match(&lower_raw, "generator")
            || command_typo_match(&lower_raw, "generators");
        if approx_generator
            && !(input.scope == Scope::All && has_exact_route_prompt(input, &ids, raw_query))
        {
            return generator_catalog_output(input, "");
        }
    }

    // Display brightness: status, set, and relative adjustments for the pointer display.
    if matches!(input.scope, Scope::All | Scope::System)
        && let Some(output) = brightness_query_output(input, raw_query)
    {
        return output;
    }

    // System status: battery, local drive list, uptime, and local IP cards.
    if matches!(input.scope, Scope::All | Scope::System)
        && let Some(results) =
            crate::system_status::evaluate(raw_query, raw_query, input.system_status, input.now)
    {
        return SearchOutput {
            rows: results.into_iter().map(eval_row).collect(),
            calc_error: None,
        };
    }

    // Text from Screen: select a region on screen and extract its text.
    if matches!(input.scope, Scope::All | Scope::System)
        && crate::screen_ocr::is_query(raw_query)
        && let Some(output) = early_builtin_output(input, &ids, BuiltinAction::ScreenOcr)
    {
        return output;
    }

    // Colour picker / eyedropper.
    if matches!(input.scope, Scope::All | Scope::System)
        && crate::color_picker::is_query(raw_query)
        && let Some(output) = early_builtin_output(input, &ids, BuiltinAction::ColorPicker)
    {
        return output;
    }

    // All CSS named colours palette.
    if matches!(input.scope, Scope::All | Scope::System)
        && crate::color_palette::is_query(raw_query)
        && let Some(output) = early_builtin_output(input, &ids, BuiltinAction::ColorPalette)
    {
        return output;
    }

    // Media controls: Now Playing status and play/pause/next/previous transport commands.
    if matches!(input.scope, Scope::All | Scope::System)
        && let Some(output) = media_query_output(input, raw_query)
    {
        return output;
    }

    // Audio endpoints and volume: device lists, status, set, adjust, and mute commands.
    if matches!(input.scope, Scope::All | Scope::System)
        && let Some(output) = audio_query_output(input, raw_query)
    {
        return output;
    }

    // Timers, stopwatch, and Pomodoro: start rows and live active timer rows.
    if matches!(input.scope, Scope::All | Scope::System)
        && let Some(output) = timer_query_output(input, raw_query)
    {
        return output;
    }

    // Clock-time reminders: create rows and the active reminder list.
    if matches!(input.scope, Scope::All | Scope::System)
        && let Some(output) = reminder_query_output(input, raw_query)
    {
        return output;
    }

    // File search triggers only from the `f ` keyword in All. Wait for a follow-up query before
    // searching the index so the prefix alone never enumerates every indexed file.
    if input.scope == Scope::All && file_index::has_file_prefix(input.query) {
        if !file_index::has_explicit_file_prefix(input.query) {
            return SearchOutput::default();
        }
        return file_search_output(input, input.query.trim_start());
    }

    // Direct path browsing: explicit local paths list on demand without requiring configured
    // file search roots. UNC paths are not probed synchronously while typing; they render a
    // single shell-open row so a slow network share cannot stall search.
    if input.scope == Scope::All
        && let Some(parsed) = crate::path_browse::parse_path_query(raw_query)
    {
        if crate::path_browse::is_unc_query(raw_query) {
            let display = parsed.path.display().to_string();
            let row = ResultRow::new(
                format!("network:{display}"),
                RowKind::Action,
                "Open network location".to_owned(),
                display.clone(),
                Action::Launch {
                    name: display,
                    target: LaunchTarget::App {
                        path: parsed.path,
                        args: Vec::new(),
                    },
                },
            )
            .in_section(Section::Top);
            return SearchOutput {
                rows: vec![row],
                calc_error: None,
            };
        }
        let listing = crate::path_browse::browse_path(&parsed.path);
        return path_browse_output(input, &ids, listing);
    }

    // Explicit web search alias: `web <query>`, `search <query>`, or `g <query>`.
    // Always works even when passive web search fallback is turned off.
    if input.scope == Scope::All
        && let Some(rest) = parse_web_alias(input.query)
    {
        let query = rest.trim();
        let row = if query.is_empty() {
            ResultRow::new(
                "web:prompt",
                RowKind::Action,
                "Search the web…",
                "Type a query or URL and press Enter (uses browser default)",
                Action::CompleteQuery {
                    query: "web ".to_owned(),
                },
            )
            .in_section(Section::Top)
            .with_alias(Some("web".to_owned()))
        } else if let Some(typed) = url::detect(query) {
            ResultRow::new(
                format!("typed-url:{}", typed.url),
                RowKind::Url,
                typed.display,
                "Open in default browser",
                Action::Launch {
                    name: typed.url.clone(),
                    target: LaunchTarget::Url(typed.url),
                },
            )
            .in_section(Section::Top)
            .with_alias(Some("web".to_owned()))
        } else {
            ResultRow::new(
                format!("web:{query}"),
                RowKind::Fallback,
                format!("Search the web for “{query}”"),
                "Search with browser default",
                Action::SearchWeb {
                    query: query.to_owned(),
                },
            )
            .in_section(Section::Top)
            .with_alias(Some("web".to_owned()))
        };
        return SearchOutput {
            rows: vec![row],
            calc_error: None,
        };
    }

    // Root-only collection filters (`snip `). View keywords route in the app before search,
    // and bare prefixes never hijack words like `winrar` or `snippy`.
    let alias_filter = if input.scope == Scope::All {
        crate::model::route_root_filter(input.query)
    } else {
        None
    };
    let (raw_query, needle_storage) = if let Some((_kind, rest)) = alias_filter {
        let rest_trimmed = rest.trim();
        (rest_trimmed, compact_query(rest_trimmed).into_owned())
    } else {
        (raw_query, needle_storage.into_owned())
    };
    let needle: &str = &needle_storage;
    let alias_kind = alias_filter.map(|(k, _)| k);
    let allow_apps = alias_kind.is_none();
    let allow_commands = alias_kind.is_none();
    let allow_snippets =
        alias_kind.is_none() || alias_kind == Some(crate::model::RootFilter::Snippets);
    let allow_windows = alias_kind.is_none();
    let allow_clipboard = alias_kind.is_none();
    let allow_builtins = alias_kind.is_none();

    match input.scope {
        Scope::Files if needle.is_empty() => {
            return SearchOutput::default();
        }
        Scope::Files => {
            return file_search_with_needle(input, raw_query);
        }
        Scope::Clipboard if needle.is_empty() => {
            return clipboard_list_output(input, &ids, input.paused, has_clips);
        }
        Scope::Emoji => {
            return emoji_search_output(input, raw_query);
        }
        Scope::Windows if needle.is_empty() => {
            let mut rows: Vec<ResultRow> = input
                .windows
                .iter()
                .filter(|w| !ids.is_hidden(&w.id()))
                .map(|w| {
                    let pinned = ids.is_pinned(&w.id());
                    window_row(w, pinned)
                })
                .collect();
            rows.sort_by_key(|row| std::cmp::Reverse(row.pinned));
            rows.truncate(input.max_rows);
            return SearchOutput {
                rows,
                calc_error: None,
            };
        }
        Scope::All if needle.is_empty() && alias_kind.is_none() => {
            let mut rows = active_timer_rows(input);
            rows.extend(active_reminder_rows(input));
            let mut suggestions = suggestions(input, &ids, has_clips);
            // Prewarmed local weather leads the non-pinned idle suggestions, mirroring
            // Switchblade while keeping pinned items and active timers/reminders first.
            if input.eval_config.enable_weather
                && let Some(weather) = input
                    .live_eval
                    .filter(|eval| {
                        eval.module == crate::eval::EvalModule::Weather && !eval.is_loading()
                    })
                    .cloned()
            {
                let pinned_count = suggestions
                    .iter()
                    .take_while(|row| row.section == Section::Pinned)
                    .count();
                suggestions.insert(pinned_count, eval_row(weather).in_section(Section::Recent));
            }
            rows.extend(suggestions);
            return SearchOutput {
                rows,
                calc_error: None,
            };
        }
        _ => {}
    }

    let mut matcher = Matcher::new(Config::DEFAULT);
    let mut dynamic = Vec::new();
    let mut route_prompt: Option<ResultRow> = None;
    let mut route_prompt_plugin_cmd: Option<String> = None;
    let mut emitted_view_prompts: Vec<Scope> = Vec::new();
    let calc_error: Option<String> = None;
    if input.scope == Scope::All && alias_kind.is_none() {
        if let Some(eval_res) = crate::eval::evaluate(raw_query, &eval_ctx) {
            dynamic.push(eval_row(eval_res));
        } else if let Some(live) = input.live_eval
            && let Some(live_intent) =
                crate::eval::live::detect_intent(&live.raw_input, input.eval_config)
            && (live.raw_input.trim().eq_ignore_ascii_case(raw_query.trim())
                || Some(live_intent)
                    == crate::eval::live::detect_intent(raw_query, input.eval_config))
        {
            dynamic.push(eval_row(live.clone()));
        }
        if let Some(typed) = url::detect(raw_query) {
            dynamic.push(
                ResultRow::new(
                    format!("typed-url:{}", typed.url),
                    RowKind::Url,
                    typed.display,
                    "Open in default browser",
                    Action::Launch {
                        name: typed.url.clone(),
                        target: LaunchTarget::Url(typed.url),
                    },
                )
                .in_section(Section::Top),
            );
        }
        if let Some(scope) = crate::model::exact_view_keyword(raw_query, input.view_keywords) {
            let view_id = format!("view:{}", scope.key());
            if !ids.is_hidden(&view_id) {
                route_prompt = Some(view_prompt_row(scope, input.view_keywords));
                emitted_view_prompts.push(scope);
            }
        } else if let Some((plugin, command, keyword)) = crate::plugins::exact_plugin_keyword(
            raw_query,
            input.plugins,
            input.view_keywords,
            input.plugin_keywords,
        ) {
            let cmd_id = format!("plugin:{}:{}", plugin.manifest.id, command.id);
            if !ids.is_hidden(&cmd_id) {
                route_prompt = Some(plugin_prompt_row(plugin, command, keyword));
                route_prompt_plugin_cmd = Some(cmd_id);
            }
        }
    }

    let mut candidates: Vec<Candidate> = Vec::new();
    let mut order = 0usize;

    // Approximate built-in view matching mirrors plugin view keywords so intermediate prefixes
    // (`emo`, `emoj`, `fi`, `fil`, `file`, `clipb`, `wind`, `syst`, `comm`, `appl`) keep the
    // view prompt at the top instead of disappearing until the exact keyword finishes.
    if input.scope == Scope::All
        && alias_kind.is_none()
        && route_prompt.is_none()
        && !needle.is_empty()
    {
        for scope in crate::model::VIEW_SCOPES {
            let view_id = format!("view:{}", scope.key());
            if ids.is_hidden(&view_id) {
                continue;
            }
            if let Some(view_match) =
                view_keyword_match(scope, raw_query, needle, input.view_keywords)
            {
                let mut row = view_prompt_row(scope, input.view_keywords);
                row.pinned = ids.is_pinned(&view_id);
                candidates.push(Candidate {
                    row,
                    score: view_match.score(),
                    rank: RowKind::Action.rank(),
                    order,
                    id: format!("view-prompt:{}", scope.key()),
                });
                emitted_view_prompts.push(scope);
                order += 1;
            }
        }
    }

    if matches!(input.scope, Scope::All | Scope::Applications) && allow_apps {
        let query_tokens = alphanumeric_tokens(raw_query);
        let has_strong_app_match = query_tokens.len() == 1
            && input.catalog.apps.iter().any(|app| {
                if app.tier != AppTier::App || ids.is_hidden(&app.id) {
                    return false;
                }
                let q = &query_tokens[0];
                if app.name.is_ascii() {
                    starts_with_ignore_case(&app.name, q)
                        || app
                            .name
                            .split(|c: char| !c.is_alphanumeric())
                            .any(|w| w.eq_ignore_ascii_case(q))
                } else {
                    let name_lower = app.name.to_lowercase();
                    name_lower.starts_with(q)
                        || name_lower
                            .split(|c: char| !c.is_alphanumeric())
                            .any(|w| w == q)
                }
            });

        let applications_view = input.scope == Scope::Applications;
        for app in &input.catalog.apps {
            if ids.is_hidden(&app.id) {
                continue;
            }
            let alias_match = user_alias_match(
                input,
                &app.id,
                raw_query,
                needle,
                std::iter::once(app.name.as_str()).chain(app.keywords.iter().map(String::as_str)),
                &mut matcher,
            );
            let has_alias_match = alias_match.is_some();
            if !has_alias_match && !needle.is_empty() && !applications_view {
                match app.tier {
                    AppTier::App => {}
                    AppTier::Noise => {
                        if !noise_allowed(app, needle, input.options.include_noise) {
                            continue;
                        }
                    }
                    AppTier::Tool => {
                        if !tool_allowed(
                            app,
                            raw_query,
                            &query_tokens,
                            has_strong_app_match,
                            input.options.include_noise,
                        ) {
                            continue;
                        }
                    }
                }
            } else if needle.is_empty()
                && !applications_view
                && app.tier != AppTier::App
                && !input.options.include_noise
            {
                continue;
            }
            let matched = if needle.is_empty() {
                Some(0.0)
            } else if let Some(alias_match) = alias_match {
                Some(alias_match.score())
            } else {
                app_match(app, needle, input, &mut matcher)
            };
            if let Some(base_score) = matched {
                let score = if app.tier == AppTier::Tool && !has_alias_match {
                    base_score * 0.85
                } else {
                    base_score
                };
                let pinned = ids.is_pinned(&app.id);
                let mut row = app_row(app, false).with_alias(alias_for(input, &app.id));
                row.pinned = pinned;
                row.section = if has_alias_match {
                    Section::Top
                } else if pinned {
                    Section::Pinned
                } else {
                    Section::Applications
                };
                candidates.push(Candidate {
                    row,
                    score: if pinned && !has_alias_match {
                        score * 1.35
                    } else {
                        score
                    },
                    rank: RowKind::App.rank(),
                    order,
                    id: app.id.clone(),
                });
                order += 1;
            }
        }
    }
    if matches!(input.scope, Scope::All | Scope::Commands) && allow_commands {
        for command in &input.catalog.commands {
            if command.quicklink.is_some() {
                continue;
            }
            if ids.is_hidden(&command.id) {
                continue;
            }
            let alias_match = user_alias_match(
                input,
                &command.id,
                raw_query,
                needle,
                std::iter::once(command.name.as_str())
                    .chain(command.keywords.iter().map(String::as_str))
                    .chain(std::iter::once(command.subtitle.as_str())),
                &mut matcher,
            );
            let has_alias_match = alias_match.is_some();
            let script_pattern = script_pattern_for(command);
            let parsed_input = script_pattern
                .as_ref()
                .and_then(|pattern| crate::quicklink::parse_input_with(pattern, raw_query));
            let matched = if needle.is_empty() {
                Some(0.0)
            } else if let Some(alias_match) = alias_match {
                Some(alias_match.score())
            } else if let (Some(_), Some(parsed)) = (&script_pattern, &parsed_input) {
                let weight = if parsed.values.iter().all(|value| value.is_empty()) {
                    0.92
                } else {
                    1.0
                };
                Some(1_200.0 * weight * input.usage.boost(&command.id, input.now))
            } else {
                command_match(command, needle, input, &mut matcher)
            };
            if let Some(score) = matched {
                let pinned = ids.is_pinned(&command.id);
                let mut row = match (&script_pattern, &parsed_input) {
                    (Some(pattern), Some(parsed)) => script_command_row(command, pattern, parsed),
                    _ => command_row(command, false),
                }
                .with_alias(alias_for(input, &command.id));
                row.pinned = pinned;
                row.section = if has_alias_match {
                    Section::Top
                } else if pinned {
                    Section::Pinned
                } else {
                    Section::Commands
                };
                candidates.push(Candidate {
                    row,
                    score: if pinned && !has_alias_match {
                        score * 1.35
                    } else {
                        score
                    },
                    rank: RowKind::Command.rank(),
                    order,
                    id: command.id.clone(),
                });
                order += 1;
            }
        }
    }
    if matches!(input.scope, Scope::All | Scope::Commands) && allow_snippets {
        for snippet in &input.catalog.snippets {
            if ids.is_hidden(&snippet.id) {
                continue;
            }
            let alias_match = user_alias_match(
                input,
                &snippet.id,
                raw_query,
                needle,
                std::iter::once(snippet.name.as_str()).chain(snippet_keywords(snippet)),
                &mut matcher,
            );
            let has_alias_match = alias_match.is_some();
            let matched = if needle.is_empty() {
                Some(0.0)
            } else if let Some(alias_match) = alias_match {
                Some(alias_match.score())
            } else if let Some(prefix) = snippet_prefix_score(snippet, raw_query) {
                Some(prefix * input.usage.boost(&snippet.id, input.now))
            } else {
                snippet_match(snippet, needle, &mut matcher)
                    .map(|s| s * input.usage.boost(&snippet.id, input.now))
            };
            if let Some(score) = matched {
                let pinned = ids.is_pinned(&snippet.id);
                let mut row =
                    snippet_row(snippet, false)
                        .with_alias(alias_for(input, &snippet.id).or_else(|| {
                            snippet_keywords(snippet).first().map(|s| (*s).to_owned())
                        }));
                row.pinned = pinned;
                row.section = if has_alias_match {
                    Section::Top
                } else if pinned {
                    Section::Pinned
                } else {
                    Section::Commands
                };
                candidates.push(Candidate {
                    row,
                    score: if pinned && !has_alias_match {
                        score * 1.35
                    } else {
                        score
                    },
                    rank: RowKind::Snippet.rank(),
                    order,
                    id: snippet.id.clone(),
                });
                order += 1;
            }
        }
    }
    if matches!(input.scope, Scope::All | Scope::Commands) && allow_commands {
        // Quicklinks match by pattern prefix, not just by title.
        for command in &input.catalog.commands {
            let Some(link) = &command.quicklink else {
                continue;
            };
            if ids.is_hidden(&command.id) {
                continue;
            }
            let alias_match = user_alias_match(
                input,
                &command.id,
                raw_query,
                needle,
                std::iter::once(command.name.as_str())
                    .chain(command.keywords.iter().map(String::as_str))
                    .chain(std::iter::once(command.subtitle.as_str()))
                    .chain(std::iter::once(link.pattern.as_str())),
                &mut matcher,
            );
            let has_alias_match = alias_match.is_some();
            let matched = if needle.is_empty() {
                Some(0.0)
            } else if let Some(alias_match) = alias_match {
                Some(alias_match.score())
            } else {
                quicklink_match(command, link, needle, raw_query, input, &mut matcher)
            };
            if let Some(score) = matched {
                let pinned = ids.is_pinned(&command.id);
                let clip_text = input
                    .clipboard
                    .iter()
                    .find(|c| !c.is_image() && !c.is_files())
                    .map(|c| c.text.as_str())
                    .unwrap_or("");
                let mut row = quicklink_row(command, link, raw_query, clip_text)
                    .with_alias(alias_for(input, &command.id));
                row.pinned = pinned;
                row.section = if has_alias_match {
                    Section::Top
                } else if pinned {
                    Section::Pinned
                } else {
                    Section::Commands
                };
                candidates.push(Candidate {
                    row,
                    score: if pinned && !has_alias_match {
                        score * 1.35
                    } else {
                        score
                    },
                    rank: RowKind::Quicklink.rank(),
                    order,
                    id: command.id.clone(),
                });
                order += 1;
            }
        }
    }

    if matches!(input.scope, Scope::All | Scope::Windows) && allow_windows {
        for window in input.windows {
            let window_id = window.id();
            if ids.is_hidden(&window_id) {
                continue;
            }
            let matched = if needle.is_empty() {
                Some(0.0)
            } else {
                window_match(window, needle, &mut matcher)
            };
            if let Some(score) = matched {
                let pinned = ids.is_pinned(&window_id);
                let mut row = window_row(window, pinned).with_alias(alias_for(input, &window_id));
                row.section = if pinned {
                    Section::Pinned
                } else {
                    Section::OpenWindows
                };
                candidates.push(Candidate {
                    row,
                    score: if pinned { score * 1.35 } else { score },
                    rank: RowKind::Window.rank(),
                    order,
                    id: window_id,
                });
                order += 1;
            }
        }
    }

    if matches!(input.scope, Scope::All | Scope::Clipboard) && allow_clipboard {
        for clip in input.clipboard {
            if ids.is_hidden(&clip.id) {
                continue;
            }
            if input.scope == Scope::Clipboard && !input.clip_filter.matches(clip.kind) {
                continue;
            }
            let matched = if needle.is_empty() {
                Some(0.0)
            } else {
                clip_match(clip, needle, &mut matcher)
            };
            if let Some(score) = matched {
                let pinned = ids.is_pinned(&clip.id);
                let mut row = clip_row(clip, input.now).with_alias(alias_for(input, &clip.id));
                row.pinned = pinned;
                // Clipboard results always trail non-clipboard results in query searches,
                // including pinned clips, so command hits stay above clipboard.
                row.section = Section::Clipboard;
                candidates.push(Candidate {
                    row,
                    score: if pinned { score * 1.35 } else { score },
                    rank: RowKind::Clipboard.rank(),
                    order,
                    id: clip.id.clone(),
                });
                order += 1;
            }
        }
    }

    if matches!(input.scope, Scope::All | Scope::System) && allow_builtins {
        let needle_lower = needle.to_ascii_lowercase();
        let needle_no_apostrophes = needle_lower.replace(['\'', '\u{2019}'], "");
        let app_update_query = matches!(
            needle_lower.as_str(),
            "update"
                | "updates"
                | "checkforupdates"
                | "checkupdates"
                | "appupdate"
                | "runecallupdate"
        );
        let patch_notes_query = matches!(
            needle_no_apostrophes.as_str(),
            "patchnotes" | "whatsnew" | "whatisnew" | "changelog" | "releasenotes"
        );
        let windows_update_query = matches!(
            needle_lower.as_str(),
            "windowsupdate" | "systemupdates" | "systemupdate"
        );
        for builtin in builtin_candidates(input.paused, has_clips) {
            if ids.is_hidden(&builtin.id) {
                continue;
            }
            // Quicklinks already own their id when they matched above.
            if candidates.iter().any(|c| c.id == builtin.id) {
                continue;
            }
            // The live Public IP card already owns exact `my ip` / `public ip` queries.
            if input.scope == Scope::All
                && builtin.id == "builtin:public-ip"
                && input.live_eval.is_some()
                && input.eval_config.enable_public_ip
                && crate::eval::live::public_ip::parse_query(input.query.trim())
            {
                continue;
            }
            let alias_match = user_alias_match(
                input,
                &builtin.id,
                raw_query,
                needle,
                std::iter::once(builtin.row.title.as_str()).chain(builtin.keywords.iter().copied()),
                &mut matcher,
            );
            // Skip duplicate clipboard/windows launcher built-ins when the corresponding
            // `view-prompt:*` row is already emitted in All scope (unless matched by a user alias).
            if input.scope == Scope::All
                && alias_match.is_none()
                && ((builtin.id == "builtin:scope-clipboard"
                    && emitted_view_prompts.contains(&Scope::Clipboard))
                    || (builtin.id == "builtin:scope-windows"
                        && emitted_view_prompts.contains(&Scope::Windows)))
            {
                continue;
            }
            let has_alias_match = alias_match.is_some();
            // Generic app-update words belong to the app updater, not the OS updater or
            // changelog. Explicit phrases retain their own action; a user's alias still wins
            // over this built-in disambiguation.
            let update_collision = !has_alias_match
                && ((app_update_query
                    && matches!(
                        builtin.action,
                        BuiltinAction::OpenPatchNotes
                            | BuiltinAction::System(SystemAction::WindowsUpdate)
                    ))
                    || (patch_notes_query
                        && matches!(
                            builtin.action,
                            BuiltinAction::CheckForUpdates
                                | BuiltinAction::System(SystemAction::WindowsUpdate)
                        ))
                    || (windows_update_query
                        && matches!(
                            builtin.action,
                            BuiltinAction::CheckForUpdates | BuiltinAction::OpenPatchNotes
                        )));
            if update_collision {
                continue;
            }
            let trigger_score = builtin_top_trigger_score(builtin, raw_query, needle);
            let promoted = trigger_score.is_some() || has_alias_match;
            let matched = if needle.is_empty() {
                Some(0.0)
            } else if promoted {
                Some(
                    alias_match
                        .map(UserAliasMatch::score)
                        .into_iter()
                        .chain(trigger_score)
                        .fold(0.0f32, f32::max),
                )
            } else {
                builtin_match(builtin, needle, &mut matcher)
            };
            if let Some(score) = matched {
                let pinned = ids.is_pinned(&builtin.id);
                let badge =
                    alias_for(input, &builtin.id).or_else(|| builtin.alias.map(str::to_owned));
                let mut row = builtin.row.clone().with_alias(badge);
                row.pinned = pinned;
                row.section = if promoted {
                    Section::Top
                } else if pinned {
                    Section::Pinned
                } else {
                    Section::Actions
                };
                candidates.push(Candidate {
                    row,
                    score: if pinned && !promoted {
                        score * 1.35
                    } else {
                        score
                    },
                    rank: RowKind::Action.rank(),
                    order,
                    id: builtin.id.clone(),
                });
                order += 1;
            }
        }
    }

    let include_plugin_commands =
        (input.scope == Scope::All && alias_kind.is_none() && !needle.is_empty())
            || (input.scope == Scope::Commands && allow_commands);
    let include_plugin_index =
        input.scope == Scope::All && alias_kind.is_none() && !needle.is_empty();
    if include_plugin_commands {
        for plugin in input.plugins {
            let plugin_id = plugin.manifest.id.as_str();
            let plugin_name = plugin.manifest.name.as_str();
            for command in &plugin.manifest.commands {
                if matches!(command.mode, CommandMode::Index) {
                    continue;
                }
                if input.scope == Scope::Commands && command.mode != CommandMode::NoView {
                    continue;
                }
                let id = format!("plugin:{plugin_id}:{}", command.id);
                if ids.is_hidden(&id) || route_prompt_plugin_cmd.as_deref() == Some(id.as_str()) {
                    continue;
                }
                let effective_keyword = crate::plugins::effective_plugin_keyword(
                    plugin_id,
                    command,
                    input.view_keywords,
                    input.plugin_keywords,
                );
                let mut fields = vec![
                    plugin_name,
                    command.title.as_str(),
                    effective_keyword.as_deref().unwrap_or(""),
                ];
                if let Some(subtitle) = &command.subtitle {
                    fields.push(subtitle.as_str());
                }
                fields.extend(command.keywords.iter().map(String::as_str));
                // The effective keyword at index 2 stays available for ordinary matching and
                // full-field suppression, but cannot prove relevance for either alias path.
                let alias_relevance_fields: Vec<&str> = fields
                    .iter()
                    .copied()
                    .enumerate()
                    .filter_map(|(index, field)| (index != 2).then_some(field))
                    .collect();
                let custom_alias_match = user_alias_match(
                    input,
                    &id,
                    raw_query,
                    needle,
                    alias_relevance_fields.iter().copied(),
                    &mut matcher,
                );
                // Manifest and Settings plugin keywords share the approximate Top grades.
                // Exact bare keywords still use the dedicated route prompt above.
                let keyword_alias_match = effective_keyword.as_deref().and_then(|keyword| {
                    plugin_keyword_alias_match(
                        raw_query,
                        needle,
                        keyword,
                        &fields,
                        &alias_relevance_fields,
                        &mut matcher,
                    )
                });
                let alias_match = custom_alias_match.max(keyword_alias_match);
                let has_alias_match = alias_match.is_some();
                let pinned = ids.is_pinned(&id);
                let score = if needle.is_empty() {
                    0.0
                } else if let Some(alias_match) = alias_match {
                    alias_match.score()
                } else {
                    let Some(matched) = fields
                        .iter()
                        .filter_map(|field| matcher.fuzzy_match(field, needle))
                        .max()
                    else {
                        continue;
                    };
                    let boosted = (matched as f32 + 40.0) * input.usage.boost(&id, input.now);
                    if pinned { boosted * 1.35 } else { boosted }
                };
                let section = if has_alias_match {
                    Section::Top
                } else if pinned {
                    Section::Pinned
                } else if command.mode == CommandMode::View {
                    Section::ToolsAndViews
                } else {
                    Section::Commands
                };
                let alias = effective_keyword.or_else(|| alias_for(input, &id));
                let row = plugin_command_row(plugin, command, alias, section).pinned(pinned);
                candidates.push(Candidate {
                    row,
                    score,
                    rank: RowKind::Plugin.rank(),
                    order,
                    id,
                });
                order += 1;
            }
        }
    }
    if include_plugin_index {
        for (plugin_id, entries) in input.plugin_indices {
            for entry in entries {
                let id = format!("plugin-index:{plugin_id}:{}", entry.id);
                if ids.is_hidden(&id) {
                    continue;
                }
                let mut fields = vec![entry.title.as_str()];
                if let Some(subtitle) = &entry.subtitle {
                    fields.push(subtitle.as_str());
                }
                fields.extend(entry.keywords.iter().map(String::as_str));
                let alias_match = user_alias_match(
                    input,
                    &id,
                    raw_query,
                    needle,
                    fields.iter().copied(),
                    &mut matcher,
                );
                let has_alias_match = alias_match.is_some();
                let pinned = ids.is_pinned(&id);
                let score = if let Some(alias_match) = alias_match {
                    alias_match.score()
                } else {
                    let Some(matched) = fields
                        .iter()
                        .filter_map(|field| matcher.fuzzy_match(field, needle))
                        .max()
                    else {
                        continue;
                    };
                    let boosted = (matched as f32 + 38.0) * input.usage.boost(&id, input.now);
                    if pinned { boosted * 1.35 } else { boosted }
                };
                let section = if has_alias_match {
                    Section::Top
                } else if pinned {
                    Section::Pinned
                } else {
                    Section::Commands
                };
                let row = ResultRow::new(
                    id.clone(),
                    RowKind::Plugin,
                    entry.title.clone(),
                    entry
                        .subtitle
                        .clone()
                        .unwrap_or_else(|| "Plugin result".into()),
                    Action::PluginIndexEntry {
                        plugin_id: plugin_id.clone(),
                        entry: entry.clone(),
                    },
                )
                .in_section(section)
                .pinned(pinned)
                .with_alias(alias_for(input, &id));
                candidates.push(Candidate {
                    row,
                    score,
                    rank: RowKind::Plugin.rank(),
                    order,
                    id,
                });
                order += 1;
            }
        }
    }

    // When an application whose name contains Settings would be the top application match
    // (for example while typing `sett` or `setting`), put Runecall's own Settings result first.
    let top_application_is_settings = candidates
        .iter()
        .filter(|c| c.row.section == Section::Applications)
        .max_by(|a, b| {
            a.score
                .total_cmp(&b.score)
                .then_with(|| b.rank.cmp(&a.rank))
                .then_with(|| b.order.cmp(&a.order))
                .then_with(|| b.id.cmp(&a.id))
        })
        .and_then(|c| input.catalog.apps.iter().find(|app| app.id == c.id))
        .is_some_and(is_settings_app);
    if top_application_is_settings
        && let Some(settings) = candidates
            .iter_mut()
            .find(|c| c.id == "builtin:settings" && c.row.section == Section::Actions)
    {
        settings.row.section = Section::Top;
        settings.score = 2_000.0;
    }

    let weak =
        candidates.is_empty() || candidates.iter().map(|c| c.score).fold(0.0f32, f32::max) < 38.0;

    // Sort by section order first, then by score within each section.
    candidates.sort_by(|a, b| {
        section_order(a.row.section)
            .cmp(&section_order(b.row.section))
            .then_with(|| b.score.total_cmp(&a.score))
            .then_with(|| a.rank.cmp(&b.rank))
            .then_with(|| a.order.cmp(&b.order))
            .then_with(|| a.id.cmp(&b.id))
    });

    // Pre-emptive autocomplete suggestions for partial evaluation engine keywords (`wea` -> `weather`),
    // exact argument-taking keywords (`time in`), typo-near spellings, and related options directly
    // underneath an active default eval card (`wea` -> card + `weather <city>`).
    let mut hints: Vec<ResultRow> = Vec::new();
    let mut provisional_rows: Vec<ResultRow> = Vec::new();
    if input.scope == Scope::All && alias_kind.is_none() && !raw_query.is_empty() {
        if let Some(active_eval) = dynamic.first().and_then(|r| r.eval.as_deref()) {
            let related = crate::eval::predict::related_for(active_eval, input.eval_config);
            for rel in related {
                dynamic.push(
                    ResultRow::new(
                        format!("eval-predict:{}", rel.fill),
                        RowKind::Action,
                        rel.title,
                        rel.subtitle,
                        Action::CompleteQuery { query: rel.fill },
                    )
                    .in_section(Section::Top)
                    .with_alias(Some(rel.module.badge().to_owned())),
                );
            }
        } else if dynamic.is_empty() {
            // A typo hint must not steal selection from a strong real local match. Clipboard
            // matches stay last as usual, so they do not suppress command hints. Compute this
            // first so the typo DP is skipped entirely when it would be discarded.
            let has_strong_local = candidates
                .iter()
                .any(|c| c.row.section != Section::Clipboard && c.score >= 38.0);
            let suggestions = crate::eval::predict::suggest_detailed_with_typo(
                raw_query,
                &eval_ctx,
                !has_strong_local,
            );
            let typo_origin = suggestions.typo;
            let prefer_top = suggestions.prefer_top;
            let preds = suggestions.predictions;
            let mut added_prediction = false;
            if !preds.is_empty() && !(typo_origin && has_strong_local) {
                let q_lower = raw_query.to_ascii_lowercase();
                let has_strong_app = q_lower.len() < 3
                    && candidates.iter().any(|c| {
                        c.row.section == Section::Applications
                            && c.row.title.to_ascii_lowercase().starts_with(&q_lower)
                    });
                for (idx, pred) in preds.into_iter().enumerate() {
                    let provisional = pred.provisional;
                    let section = if provisional {
                        Section::Commands
                    } else if prefer_top && !has_strong_app {
                        Section::Top
                    } else {
                        Section::Commands
                    };
                    // Zero-arg date/time prefixes (`tod`, `tom`, `yes`) render directly as a live
                    // eval card when promoted to Top, followed by related options below. Typo
                    // hints stay as suggestions so near spellings are not silently rewritten.
                    if section == Section::Top
                        && idx == 0
                        && !typo_origin
                        && matches!(pred.fill.as_str(), "today" | "tomorrow" | "yesterday")
                        && let Some(mut eval_res) = crate::eval::evaluate(&pred.fill, &eval_ctx)
                    {
                        eval_res.normalized_expression =
                            format!("{} (from {})", eval_res.normalized_expression, raw_query);
                        let related =
                            crate::eval::predict::related_for(&eval_res, input.eval_config);
                        dynamic.push(eval_row(eval_res));
                        added_prediction = true;
                        for rel in related {
                            dynamic.push(
                                ResultRow::new(
                                    format!("eval-predict:{}", rel.fill),
                                    RowKind::Action,
                                    rel.title,
                                    rel.subtitle,
                                    Action::CompleteQuery { query: rel.fill },
                                )
                                .in_section(Section::Top)
                                .with_alias(Some(rel.module.badge().to_owned())),
                            );
                        }
                        continue;
                    }
                    let id = format!("eval-predict:{}", pred.fill);
                    let argument_started = pred.fill.ends_with(' ')
                        && raw_query.len() > pred.fill.len()
                        && raw_query.is_char_boundary(pred.fill.len())
                        && raw_query[..pred.fill.len()].eq_ignore_ascii_case(&pred.fill);
                    let connector_only = argument_started && {
                        let rest = raw_query[pred.fill.len()..].trim().to_ascii_lowercase();
                        matches!(rest.as_str(), "in" | "for" | "at" | "from")
                    };
                    let query = if connector_only {
                        format!("{} ", input.query.trim_end())
                    } else if argument_started {
                        input.query.to_owned()
                    } else {
                        pred.fill.clone()
                    };
                    let row = ResultRow::new(
                        id.clone(),
                        RowKind::Action,
                        pred.title,
                        pred.subtitle,
                        Action::CompleteQuery { query },
                    )
                    .in_section(section)
                    .with_alias(Some(pred.module.badge().to_owned()))
                    .with_almost(true);
                    added_prediction = true;
                    if provisional {
                        provisional_rows.push(row);
                    } else if section == Section::Top {
                        hints.push(row);
                    } else {
                        candidates.push(Candidate {
                            row,
                            score: 900.0 + pred.score * 10.0,
                            rank: 4,
                            order: idx,
                            id,
                        });
                    }
                }
                if candidates.iter().any(|c| c.id.starts_with("eval-predict:")) {
                    candidates.sort_by(|a, b| {
                        section_order(a.row.section)
                            .cmp(&section_order(b.row.section))
                            .then_with(|| b.score.total_cmp(&a.score))
                            .then_with(|| a.rank.cmp(&b.rank))
                            .then_with(|| a.order.cmp(&b.order))
                            .then_with(|| a.id.cmp(&b.id))
                    });
                }
            }
            if !added_prediction
                && let Some(hint) = crate::eval::incomplete_hint(raw_query, &eval_ctx)
            {
                let base = hint.fill.trim_end();
                let argument_started = raw_query.len() > base.len()
                    && raw_query.is_char_boundary(base.len())
                    && raw_query[..base.len()].eq_ignore_ascii_case(base);
                let query = if argument_started {
                    input.query.to_owned()
                } else {
                    hint.fill.clone()
                };
                provisional_rows.push(
                    ResultRow::new(
                        format!("eval-hint:{}", hint.key),
                        RowKind::Action,
                        hint.title,
                        hint.subtitle,
                        Action::CompleteQuery { query },
                    )
                    .in_section(Section::Commands)
                    .with_alias(Some(hint.module.badge().to_owned()))
                    .with_almost(true),
                );
            }
        }
    }

    // When a query resembles a conversion that fails and there are no local matches, surface the
    // conversion error instead of turning it into a web search fallback.
    if dynamic.is_empty()
        && hints.is_empty()
        && candidates.is_empty()
        && let Some(err) = calc_error
    {
        return SearchOutput {
            rows: Vec::new(),
            calc_error: Some(err),
        };
    }

    let mut fallback_rows = Vec::new();
    if input.scope == Scope::All
        && alias_kind.is_none()
        && !raw_query.is_empty()
        && dynamic.is_empty()
    {
        let query = raw_query.to_owned();
        if input.options.web_fallback {
            let subtitle =
                if candidates.is_empty() && hints.is_empty() && provisional_rows.is_empty() {
                    "No local matches · Search with browser default"
                } else if weak && hints.is_empty() && provisional_rows.is_empty() {
                    "No strong local match · Search with browser default"
                } else {
                    "Search with browser default"
                };
            fallback_rows.push(
                ResultRow::new(
                    format!("fallback:web:{query}"),
                    RowKind::Fallback,
                    format!("Search the web for “{query}”"),
                    subtitle,
                    Action::SearchWeb {
                        query: query.clone(),
                    },
                )
                .in_section(Section::Fallbacks),
            );
        }
        if weak && input.options.run_command_fallback && !query.contains(['\n', '\r']) {
            fallback_rows.push(
                ResultRow::new(
                    format!("fallback:run:{query}"),
                    RowKind::Fallback,
                    format!("Run “{query}”"),
                    "Execute in the default shell",
                    Action::RunCommand { command: query },
                )
                .in_section(Section::Fallbacks),
            );
        }
    }

    // Applications and System are complete browsers: never clip their lists at the normal
    // per-query row cap.
    let row_limit = if matches!(input.scope, Scope::Applications | Scope::System) {
        usize::MAX
    } else {
        input.max_rows
    };
    let remaining = row_limit.saturating_sub(hints.len() + dynamic.len());
    let mut top_candidates = Vec::new();
    let mut other_candidates = Vec::new();
    let mut clipboard_candidates = Vec::new();
    for candidate in candidates.into_iter().take(remaining) {
        if candidate.row.section == Section::Clipboard {
            clipboard_candidates.push(candidate.row);
        } else if candidate.row.section == Section::Top {
            top_candidates.push(candidate.row);
        } else {
            other_candidates.push(candidate.row);
        }
    }
    // A real Top candidate (for example `Pick Colour` on `pick` / `pick c` / `pick col`) stays
    // ahead of an incomplete generator usage-error card while keeping the hint visible below.
    let dynamic_is_generator_error = dynamic
        .first()
        .and_then(|row| row.eval.as_deref())
        .is_some_and(|eval| {
            eval.module == crate::eval::EvalModule::Generator && eval.copy_value.is_empty()
        });
    let mut rows: Vec<ResultRow> = route_prompt.into_iter().collect();
    if dynamic_is_generator_error && !top_candidates.is_empty() {
        rows.extend(top_candidates);
        rows.extend(dynamic);
    } else {
        rows.extend(dynamic);
        rows.extend(top_candidates);
    }
    rows.extend(hints);
    rows.extend(other_candidates);
    rows.extend(fallback_rows);
    rows.extend(clipboard_candidates);
    if !provisional_rows.is_empty() {
        let first_local = rows
            .iter()
            .position(|row| !matches!(row.section, Section::Fallbacks | Section::Clipboard));
        let insert_at = first_local.map_or(0, |index| index + 1);
        for (offset, mut row) in provisional_rows.into_iter().enumerate() {
            if first_local.is_none() {
                row.section = Section::Top;
            }
            rows.insert(insert_at + offset, row);
        }
    }
    rows.truncate(row_limit);
    for row in &mut rows {
        if row.kind != RowKind::Calculator {
            row.spans = highlight_spans(&row.title, needle, &mut matcher);
        }
    }

    SearchOutput {
        rows,
        calc_error: None,
    }
}

#[cfg(test)]
mod tests;
