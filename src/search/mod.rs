//! Unified search, ranking, dynamic rows, sections, and fuzzy highlighting.

pub mod url;
pub mod worker;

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
    pub notes: &'a crate::notes::NoteStore,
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
    pub catalog: Catalog,
    pub windows: Vec<WindowEntry>,
    pub clipboard: Vec<ClipEntry>,
    pub usage: Usage,
    pub paused: bool,
    pub now: u64,
    pub max_rows: usize,
    pub pinned: Vec<String>,
    pub hidden: Vec<String>,
    pub aliases: BTreeMap<String, String>,
    pub clip_filter: ClipFilter,
    pub eval_history: Vec<crate::eval::EvalHistoryEntry>,
    pub currency: crate::eval::CurrencyRates,
    pub eval_config: crate::eval::EngineConfig,
    pub locale: crate::eval::LocaleFormat,
    pub live_eval: Option<crate::eval::EvaluationResult>,
    pub options: SearchOptions,
    pub files: Arc<Vec<FileEntry>>,
    pub timers: TimerState,
    pub notes: crate::notes::NoteStore,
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
    pub plugins: Vec<DiscoveredPlugin>,
    pub plugin_indices: HashMap<String, Vec<IndexEntry>>,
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
            notes: &self.notes,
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

/// Run one search.
pub fn search(input: &SearchInput<'_>) -> SearchOutput {
    let raw_query = input.query.trim();
    let has_clips = !input.clipboard.is_empty();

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

    // Generator catalogue: typing `gen` lists every developer generator.
    if matches!(input.scope, Scope::All | Scope::Commands)
        && let Some(rest) = crate::eval::generators::catalog_rest(raw_query)
    {
        return generator_catalog_output(input, rest);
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
        && let Some(output) = early_builtin_output(input, BuiltinAction::ScreenOcr)
    {
        return output;
    }

    // Colour picker / eyedropper.
    if matches!(input.scope, Scope::All | Scope::System)
        && crate::color_picker::is_query(raw_query)
        && let Some(output) = early_builtin_output(input, BuiltinAction::ColorPicker)
    {
        return output;
    }

    // All CSS named colours palette.
    if matches!(input.scope, Scope::All | Scope::System)
        && crate::color_palette::is_query(raw_query)
        && let Some(output) = early_builtin_output(input, BuiltinAction::ColorPalette)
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
        return path_browse_output(input, listing);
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
            return clipboard_list_output(input, input.paused, has_clips);
        }
        Scope::Emoji => {
            return emoji_search_output(input, raw_query);
        }
        Scope::Notes => {
            return notes_scope_output(input, raw_query);
        }
        Scope::Windows if needle.is_empty() => {
            let mut rows: Vec<ResultRow> = input
                .windows
                .iter()
                .filter(|w| !input.hidden.iter().any(|h| h == &w.id()))
                .map(|w| {
                    let pinned = noexcept_pinned(input, &w.id());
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
            if !rows.is_empty() {
                rows.extend(suggestions(input, has_clips));
            } else {
                rows = suggestions(input, has_clips);
            }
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
            route_prompt = Some(view_prompt_row(scope, input.view_keywords));
        } else if let Some((plugin, command, keyword)) = crate::plugins::exact_plugin_keyword(
            raw_query,
            input.plugins,
            input.view_keywords,
            input.plugin_keywords,
        ) {
            let cmd_id = format!("plugin:{}:{}", plugin.manifest.id, command.id);
            if !input.hidden.iter().any(|hidden| hidden == &cmd_id) {
                route_prompt = Some(plugin_prompt_row(plugin, command, keyword));
                route_prompt_plugin_cmd = Some(cmd_id);
            }
        }
    }

    let mut candidates: Vec<Candidate> = Vec::new();
    let mut order = 0usize;

    if matches!(input.scope, Scope::All | Scope::Applications) && allow_apps {
        let query_tokens = alphanumeric_tokens(raw_query);
        let has_strong_app_match = query_tokens.len() == 1
            && input.catalog.apps.iter().any(|app| {
                if app.tier != AppTier::App || input.hidden.iter().any(|h| h == &app.id) {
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
            if input.hidden.iter().any(|h| h == &app.id) {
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
                let pinned = input.pinned.iter().any(|p| p == &app.id);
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
            if input.hidden.iter().any(|h| h == &command.id) {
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
                let pinned = input.pinned.iter().any(|p| p == &command.id);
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
            if input.hidden.iter().any(|h| h == &snippet.id) {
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
                let pinned = input.pinned.iter().any(|p| p == &snippet.id);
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
            if input.hidden.iter().any(|h| h == &command.id) {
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
                let pinned = input.pinned.iter().any(|p| p == &command.id);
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
            if input.hidden.iter().any(|h| h == &window.id()) {
                continue;
            }
            let matched = if needle.is_empty() {
                Some(0.0)
            } else {
                window_match(window, needle, &mut matcher)
            };
            if let Some(score) = matched {
                let pinned = input.pinned.iter().any(|p| p == &window.id());
                let mut row = window_row(window, pinned).with_alias(alias_for(input, &window.id()));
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
                    id: window.id(),
                });
                order += 1;
            }
        }
    }

    if matches!(input.scope, Scope::All | Scope::Clipboard) && allow_clipboard {
        for clip in input.clipboard {
            if input.hidden.iter().any(|h| h == &clip.id) {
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
                let pinned = input.pinned.iter().any(|p| p == &clip.id);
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

    // Saved notes are searchable from All alongside apps and commands, instead of being hidden
    // behind an exact `note`/`notes` alias shortcut. Explicit section aliases such as `app `
    // stay isolated to their section.
    if input.scope == Scope::All && alias_kind.is_none() && !needle.is_empty() {
        let note_tokens: Vec<String> = raw_query
            .split_whitespace()
            .map(|token| token.to_lowercase())
            .collect();
        for note in &input.notes.notes {
            let id = format!("note:{}", note.id);
            if input.hidden.iter().any(|h| h == &id) {
                continue;
            }
            let title = note.display_title();
            let snippet = note_snippet(&note.body, 72);
            let alias_match = user_alias_match(
                input,
                &id,
                raw_query,
                needle,
                [title.as_str(), snippet.as_str()],
                &mut matcher,
            );
            let has_alias_match = alias_match.is_some();
            if !has_alias_match && !input.tokens_match_note(note, &note_tokens) {
                continue;
            }
            let age = crate::model::format_short_age(input.now.saturating_sub(note.updated_at));
            let subtitle = if snippet.is_empty() {
                format!("Updated {age}")
            } else {
                format!("{snippet} - {age}")
            };
            let pinned = input.pinned.iter().any(|p| p == &id);
            let score = if let Some(alias_match) = alias_match {
                alias_match.score()
            } else {
                score_fields(
                    &title,
                    std::iter::empty::<&str>(),
                    (!snippet.is_empty()).then_some(snippet.as_str()),
                    needle,
                    &mut matcher,
                )
                .unwrap_or(45.0)
            };
            let mut row = ResultRow::new(
                id.clone(),
                RowKind::Note,
                title,
                subtitle,
                Action::OpenNote {
                    id: note.id.clone(),
                },
            )
            .with_alias(alias_for(input, &id));
            row.pinned = pinned;
            row.section = if has_alias_match {
                Section::Top
            } else if pinned {
                Section::Pinned
            } else {
                Section::Notes
            };
            candidates.push(Candidate {
                row,
                score: if pinned && !has_alias_match {
                    score * 1.35
                } else {
                    score
                },
                rank: RowKind::Note.rank(),
                order,
                id,
            });
            order += 1;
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
            if input.hidden.iter().any(|h| h == &builtin.id) {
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
            let exact_builtin_alias = builtin
                .alias
                .is_some_and(|a| !needle.is_empty() && a.eq_ignore_ascii_case(needle));
            let exact_alias = alias_match == Some(UserAliasMatch::Exact) || exact_builtin_alias;
            let has_alias_match = alias_match.is_some() || exact_builtin_alias;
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
            let exact_notes = builtin.action == BuiltinAction::OpenNotes
                && matches!(needle, "note" | "notes" | "scratchpad");
            let exact_settings = builtin.action == BuiltinAction::OpenSettings
                && needle.eq_ignore_ascii_case("settings");
            let exact_appearance = builtin.action == BuiltinAction::OpenAppearance
                && matches!(
                    needle_lower.as_str(),
                    "appearance"
                        | "appearancesettings"
                        | "theme"
                        | "themes"
                        | "themesettings"
                        | "lookandfeel"
                        | "style"
                        | "styling"
                );
            let exact_guide = builtin.action == BuiltinAction::OpenGuide
                && matches!(
                    needle_lower.as_str(),
                    "help"
                        | "?"
                        | "guide"
                        | "docs"
                        | "documentation"
                        | "manual"
                        | "tutorial"
                        | "shortcuts"
                        | "keyboardshortcuts"
                        | "howto"
                        | "howdoi"
                        | "faq"
                        | "reference"
                        | "tips"
                );
            let exact_hotkeys = builtin.action == BuiltinAction::OpenHotkeys
                && matches!(
                    needle_lower.as_str(),
                    "hotkeys" | "globalhotkeys" | "keybindings" | "bindings"
                );
            let exact_plugins = builtin.action == BuiltinAction::OpenPlugins
                && matches!(
                    needle_lower.as_str(),
                    "plugin" | "plugins" | "marketplace" | "pluginmarketplace" | "extensions"
                );
            let exact_patch_notes =
                builtin.action == BuiltinAction::OpenPatchNotes && patch_notes_query;
            let exact_app_update =
                builtin.action == BuiltinAction::CheckForUpdates && app_update_query;
            let exact_windows_update = builtin.action
                == BuiltinAction::System(SystemAction::WindowsUpdate)
                && windows_update_query;
            let exact = exact_alias
                || exact_notes
                || exact_settings
                || exact_appearance
                || exact_guide
                || exact_hotkeys
                || exact_plugins
                || exact_patch_notes
                || exact_app_update
                || exact_windows_update;
            let matched = if needle.is_empty() {
                Some(0.0)
            } else if exact {
                Some(2_000.0)
            } else if let Some(alias_match) = alias_match {
                Some(alias_match.score())
            } else {
                builtin_match(builtin, needle, &mut matcher)
            };
            if let Some(score) = matched {
                let pinned = input.pinned.iter().any(|p| p == &builtin.id);
                let badge =
                    alias_for(input, &builtin.id).or_else(|| builtin.alias.map(str::to_owned));
                let mut row = builtin.row.clone().with_alias(badge);
                row.pinned = pinned;
                row.section = if exact || alias_match.is_some() {
                    Section::Top
                } else if pinned {
                    Section::Pinned
                } else {
                    Section::Actions
                };
                candidates.push(Candidate {
                    row,
                    score: if pinned && !has_alias_match {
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
                if input.hidden.iter().any(|hidden| hidden == &id)
                    || route_prompt_plugin_cmd.as_deref() == Some(id.as_str())
                {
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
                let pinned = input.pinned.iter().any(|p| p == &id);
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
                if input.hidden.iter().any(|hidden| hidden == &id) {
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
                let pinned = input.pinned.iter().any(|p| p == &id);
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
    let mut non_clipboard_candidates = Vec::new();
    let mut clipboard_candidates = Vec::new();
    for candidate in candidates.into_iter().take(remaining) {
        if candidate.row.section == Section::Clipboard {
            clipboard_candidates.push(candidate.row);
        } else {
            non_clipboard_candidates.push(candidate.row);
        }
    }
    let mut rows: Vec<ResultRow> = route_prompt.into_iter().collect();
    rows.extend(hints);
    rows.extend(dynamic);
    rows.extend(non_clipboard_candidates);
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

struct Candidate {
    row: ResultRow,
    score: f32,
    rank: u8,
    order: usize,
    id: String,
}

fn noexcept_pinned(input: &SearchInput<'_>, id: &str) -> bool {
    input.pinned.iter().any(|p| p == id)
}

/// Section ordering for query results. Dynamic rows are emitted first, then grouped.
fn section_order(section: Section) -> u8 {
    match section {
        Section::Top => 0,
        Section::Generators => 1,
        Section::Timers => 2,
        Section::Pinned => 3,
        Section::Applications => 4,
        Section::ToolsAndViews => 5,
        Section::Commands => 6,
        Section::Notes => 7,
        Section::Actions => 8,
        Section::OpenWindows => 9,
        Section::Files => 10,
        Section::Fallbacks => 11,
        Section::Recent => 12,
        Section::Clipboard => 13,
    }
}

/// Match an explicit web search alias prefix followed by whitespace (`"web "`, `"search "`, `"g "`).
fn parse_web_alias(query: &str) -> Option<&str> {
    let trimmed = query.trim_start();
    let lower = trimmed.to_ascii_lowercase();
    for prefix in ["web", "search", "g"] {
        if let Some(rest) = lower.strip_prefix(prefix)
            && rest.starts_with(char::is_whitespace)
            && trimmed.is_char_boundary(prefix.len())
        {
            return Some(&trimmed[prefix.len()..]);
        }
    }
    None
}

fn is_exact_user_alias(id: &str, needle: &str, aliases: &BTreeMap<String, String>) -> bool {
    !needle.is_empty()
        && aliases
            .get(id)
            .is_some_and(|a| a.eq_ignore_ascii_case(needle))
}

/// Deliberate Top-result grades for a user alias. Exact matches retain the historical score;
/// prefixes and typo/fuzzy matches remain above ordinary local results without tying with them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum UserAliasMatch {
    Fuzzy,
    Prefix,
    Exact,
}

impl UserAliasMatch {
    fn score(self) -> f32 {
        match self {
            Self::Exact => 2_000.0,
            Self::Prefix => 1_700.0,
            Self::Fuzzy => 1_400.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum AliasFieldMatch {
    Typo,
    Fuzzy,
    Prefix,
    Exact,
}

/// Normalise only for approximate alias comparisons. Exact aliases still use the original
/// compact query above, so existing punctuation and whitespace semantics do not change.
fn alias_search_text(text: &str) -> String {
    text.chars()
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Optimal-string-alignment distance (insert/delete/substitute plus adjacent transposition).
/// Inputs are bounded by the caller; three rows keep the per-alias comparison small.
fn alias_typo_distance(query: &[char], target: &[char]) -> usize {
    let width = target.len() + 1;
    let mut previous_previous = vec![0; width];
    let mut previous: Vec<usize> = (0..width).collect();
    let mut current = vec![0; width];
    for (i, query_ch) in query.iter().enumerate() {
        let i = i + 1;
        current[0] = i;
        for (j, target_ch) in target.iter().enumerate() {
            let j = j + 1;
            let substitution = previous[j - 1] + usize::from(query_ch != target_ch);
            current[j] = substitution.min(previous[j] + 1).min(current[j - 1] + 1);
            if i >= 2 && j >= 2 && query[i - 1] == target[j - 2] && query[i - 2] == target[j - 1] {
                current[j] = current[j].min(previous_previous[j - 2] + 1);
            }
        }
        std::mem::swap(&mut previous_previous, &mut previous);
        std::mem::swap(&mut previous, &mut current);
    }
    previous[target.len()]
}

/// Match likely typos against a nearby prefix as well as the whole target. This covers both
/// `sptoify` -> `spotify` and the still-being-typed `sptoif` -> `spotif` without allowing a
/// short, unrelated query to become a match through a large suffix deletion.
fn alias_typo_match(query: &str, target: &str) -> bool {
    let query: Vec<char> = query.chars().collect();
    let target: Vec<char> = target.chars().collect();
    let query_len = query.len();
    let target_len = target.len();
    if !(4..=64).contains(&query_len)
        || !(4..=64).contains(&target_len)
        || query.first() != target.first()
        || query_len > target_len + 1
    {
        return false;
    }
    let limit = match query_len {
        4 => 1,
        5..=8 => 2,
        _ => 3,
    };
    let min_prefix = query_len.saturating_sub(1).max(4);
    let max_prefix = (query_len + 1).min(target_len);
    (min_prefix..=max_prefix)
        .any(|prefix_len| alias_typo_distance(&query, &target[..prefix_len]) <= limit)
}

fn alias_field_text_match(
    query: &str,
    target: &str,
    matcher: &mut Matcher,
) -> Option<AliasFieldMatch> {
    let target = alias_search_text(target);
    if query.is_empty() || target.is_empty() {
        return None;
    }
    if target == query {
        return Some(AliasFieldMatch::Exact);
    }
    if target.starts_with(query) && target.chars().count() > query.chars().count() {
        return Some(AliasFieldMatch::Prefix);
    }
    let query_chars: Vec<char> = query.chars().collect();
    let target_chars: Vec<char> = target.chars().collect();
    if query_chars.len() < 3
        || query_chars.len() > 64
        || target_chars.len() > 64
        || query_chars.first() != target_chars.first()
    {
        return None;
    }
    if matcher.fuzzy_match(&target, query).is_some() {
        return Some(AliasFieldMatch::Fuzzy);
    }
    alias_typo_match(query, &target).then_some(AliasFieldMatch::Typo)
}

/// Check the whole field and its individual words, so `Open Spotify` can still be relevant to
/// an alias extended through `spo` / `sptoif` without making every word in a subtitle eligible.
fn alias_field_match(query: &str, target: &str, matcher: &mut Matcher) -> Option<AliasFieldMatch> {
    let mut best = alias_field_text_match(query, target, matcher);
    for word in target
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| word.chars().count() >= 4)
    {
        let candidate = alias_field_text_match(query, word, matcher);
        if candidate > best {
            best = candidate;
        }
    }
    best
}

/// Grade an alias string through its approximate search life. A query that merely extends a
/// short alias must also match the aliased item's fields; this is what prevents `spzzz` or
/// unrelated prose from inheriting the Top boost merely because it starts with `sp`. Exact
/// matching remains with the caller because custom aliases and plugin keywords have different
/// exact-route behavior.
fn approximate_alias_match<'a>(
    raw_query: &str,
    needle: &str,
    alias: &str,
    target_fields: impl IntoIterator<Item = &'a str>,
    matcher: &mut Matcher,
) -> Option<UserAliasMatch> {
    let query = raw_query.trim();
    if query.is_empty() || query.split_whitespace().count() != 1 || needle.is_empty() {
        // compact_query removes whitespace for ordinary fuzzy search, but an alias boost must
        // never turn a multi-token query into an exact or approximate alias match.
        return None;
    }
    let alias = alias.trim();
    if alias.is_empty() {
        return None;
    }
    let query_normalized = alias_search_text(needle);
    let alias_normalized = alias_search_text(alias);
    if query_normalized.is_empty() || alias_normalized.is_empty() {
        return None;
    }
    let query_len = query_normalized.chars().count();
    let alias_len = alias_normalized.chars().count();
    let mut target_fields = target_fields.into_iter();
    if alias_normalized.starts_with(&query_normalized) && alias_len > query_len {
        if query_len > 1 {
            // Multiple characters are deliberate evidence that the user is typing the alias.
            return Some(UserAliasMatch::Prefix);
        }
        // One keystroke is too weak to pin an unrelated item. Keep the approximate alias alive
        // only when the target itself is relevant; exact aliases still take the early return.
        for field in target_fields.by_ref() {
            if alias_field_match(&query_normalized, field, matcher).is_some() {
                return Some(UserAliasMatch::Prefix);
            }
        }
        return None;
    }
    let alias_prefix = query_normalized.starts_with(&alias_normalized) && query_len > alias_len;
    let alias_typo = alias_typo_match(&query_normalized, &alias_normalized);
    if !alias_prefix && !(alias_typo && alias_len >= 4) {
        return None;
    }
    if alias_typo && !alias_prefix && alias_len >= 4 {
        // Longer aliases have enough signal to tolerate a typo on their own. Short aliases
        // always need the target-relevance check below.
        return Some(UserAliasMatch::Fuzzy);
    }
    let mut target_match = None;
    for field in target_fields {
        let candidate = alias_field_match(&query_normalized, field, matcher);
        if candidate > target_match {
            target_match = candidate;
        }
    }
    let target_match = target_match?;
    if alias_prefix {
        Some(
            if matches!(
                target_match,
                AliasFieldMatch::Prefix | AliasFieldMatch::Exact
            ) {
                UserAliasMatch::Prefix
            } else {
                UserAliasMatch::Fuzzy
            },
        )
    } else {
        alias_typo.then_some(UserAliasMatch::Fuzzy)
    }
}

/// Grade a persisted custom alias, retaining its original exact-match semantics.
fn user_alias_match<'a>(
    input: &SearchInput<'_>,
    id: &str,
    raw_query: &str,
    needle: &str,
    target_fields: impl IntoIterator<Item = &'a str>,
    matcher: &mut Matcher,
) -> Option<UserAliasMatch> {
    let query = raw_query.trim();
    if query.is_empty() || query.split_whitespace().count() != 1 || needle.is_empty() {
        return None;
    }
    if is_exact_user_alias(id, needle, input.aliases) {
        return Some(UserAliasMatch::Exact);
    }
    let alias = input.aliases.get(id)?;
    approximate_alias_match(raw_query, needle, alias, target_fields, matcher)
}

/// Grade an effective plugin view keyword through the same approximate life as a custom alias.
/// Exact bare keywords still use the dedicated route prompt. Full-field plugin searches keep
/// their established ordinary section placement instead of gaining a new Top boost. Suppression
/// uses every search field, while relevance excludes the keyword's own field.
fn plugin_keyword_alias_match(
    raw_query: &str,
    needle: &str,
    keyword: &str,
    suppression_fields: &[&str],
    relevance_fields: &[&str],
    matcher: &mut Matcher,
) -> Option<UserAliasMatch> {
    let query_normalized = alias_search_text(needle);
    if !query_normalized.is_empty()
        && suppression_fields
            .iter()
            .any(|field| alias_search_text(field) == query_normalized)
    {
        return None;
    }
    approximate_alias_match(
        raw_query,
        needle,
        keyword,
        relevance_fields.iter().copied(),
        matcher,
    )
}

fn alias_for(input: &SearchInput<'_>, id: &str) -> Option<String> {
    input.aliases.get(id).cloned()
}

/// Identify an application whose name contains the word Settings.
fn is_settings_app(app: &AppEntry) -> bool {
    app.name
        .split(|ch: char| !ch.is_alphanumeric())
        .any(|word| word.eq_ignore_ascii_case("Settings"))
}

fn compact_query(query: &str) -> Cow<'_, str> {
    if query.chars().any(char::is_whitespace) {
        Cow::Owned(query.split_whitespace().collect())
    } else {
        Cow::Borrowed(query)
    }
}

const NOISE_TERMS: &[&str] = &[
    "help",
    "uninstall",
    "uninstaller",
    "readme",
    "manual",
    "documentation",
    "releasenotes",
    "license",
    "licence",
    "website",
    "homepage",
    "ontheweb",
    "unins",
];

/// Noise shortcuts stay hidden unless the query explicitly asks for a noise kind.
fn noise_allowed(_app: &AppEntry, needle: &str, include_noise: bool) -> bool {
    if include_noise {
        return true;
    }
    let lower = needle.to_lowercase();
    NOISE_TERMS.iter().any(|term| lower.contains(term))
}

fn alphanumeric_tokens(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Tool/variant shortcuts stay hidden on idle and broad queries (e.g. "64", "vs") and surface
/// only when the query specifically names them.
fn tool_allowed(
    app: &AppEntry,
    raw_query: &str,
    query_tokens: &[String],
    has_strong_app_match: bool,
    include_noise: bool,
) -> bool {
    if include_noise {
        return true;
    }
    if query_tokens.is_empty() {
        return false;
    }
    let lower_query = raw_query.to_lowercase();
    let name_lower = app.name.to_lowercase();
    if name_lower.contains("private browsing") {
        return lower_query.contains("private");
    }
    let total_chars: usize = query_tokens.iter().map(|t| t.chars().count()).sum();
    if total_chars < 3 {
        return false;
    }
    let name_tokens = alphanumeric_tokens(&name_lower);
    if query_tokens.len() >= 2 {
        return total_chars >= 5
            && query_tokens
                .iter()
                .all(|qt| name_tokens.iter().any(|nt| nt.starts_with(qt)));
    }
    if has_strong_app_match {
        return false;
    }
    let q = &query_tokens[0];
    let q_len = q.chars().count();
    if q_len < 4 {
        return false;
    }
    name_tokens
        .iter()
        .any(|nt| nt == q || (q_len >= 5 && nt.starts_with(q)))
}

/// Build the curated idle state: Pinned, Recent, Open Windows, Commands, Applications.
/// Fixed first-row entry for a view keyword typed without trailing whitespace. Enter opens the
/// complete view instead of running a partial fuzzy match.
fn view_prompt_row(scope: Scope, view_keywords: &BTreeMap<String, String>) -> ResultRow {
    ResultRow::new(
        format!("view-prompt:{}", scope.key()),
        RowKind::Action,
        scope.view_title().unwrap_or(scope.label()),
        format!("Open view - {}", scope.view_description().unwrap_or("")),
        Action::Builtin(BuiltinAction::SwitchScope(scope)),
    )
    .with_alias(Some(crate::model::view_keyword_for(scope, view_keywords)))
    .in_section(Section::Top)
}

/// Dashboard row that opens a first-class view.
fn view_row(scope: Scope, view_keywords: &BTreeMap<String, String>) -> ResultRow {
    ResultRow::new(
        format!("view:{}", scope.key()),
        RowKind::Action,
        scope.view_title().unwrap_or(scope.label()),
        scope.view_description().unwrap_or(""),
        Action::Builtin(BuiltinAction::SwitchScope(scope)),
    )
    .with_alias(Some(crate::model::view_keyword_for(scope, view_keywords)))
    .in_section(Section::ToolsAndViews)
}

/// Result row for a plugin command.
fn plugin_command_row(
    plugin: &DiscoveredPlugin,
    command: &CommandSpec,
    alias: Option<String>,
    section: Section,
) -> ResultRow {
    let plugin_id = plugin.manifest.id.as_str();
    let subtitle = command
        .subtitle
        .clone()
        .unwrap_or_else(|| format!("{} plugin", plugin.manifest.name));
    ResultRow::new(
        format!("plugin:{plugin_id}:{}", command.id),
        RowKind::Plugin,
        command.title.clone(),
        subtitle,
        Action::PluginCommand {
            plugin_id: plugin_id.to_owned(),
            command_id: command.id.clone(),
            mode: command.mode,
            title: command.title.clone(),
        },
    )
    .with_alias(alias)
    .in_section(section)
}

/// Fixed first-row entry for an exact bare plugin view keyword.
fn plugin_prompt_row(
    plugin: &DiscoveredPlugin,
    command: &CommandSpec,
    keyword: String,
) -> ResultRow {
    let plugin_id = plugin.manifest.id.as_str();
    let subtitle = format!(
        "Open view - {}",
        command
            .subtitle
            .as_deref()
            .unwrap_or(plugin.manifest.name.as_str())
    );
    ResultRow::new(
        format!("plugin-prompt:{plugin_id}:{}", command.id),
        RowKind::Plugin,
        command.title.clone(),
        subtitle,
        Action::PluginCommand {
            plugin_id: plugin_id.to_owned(),
            command_id: command.id.clone(),
            mode: command.mode,
            title: command.title.clone(),
        },
    )
    .with_alias(Some(keyword))
    .in_section(Section::Top)
}

fn recent_quicklink_row(
    command: &CommandEntry,
    link: &crate::model::Quicklink,
    clip_text: &str,
) -> ResultRow {
    if crate::quicklink::parse_pattern(&link.pattern)
        .ok()
        .is_some_and(|p| p.has_arguments())
    {
        let keyword = link.pattern.split_whitespace().next().unwrap_or("");
        ResultRow::new(
            command.id.clone(),
            RowKind::Quicklink,
            command.name.clone(),
            link.pattern.clone(),
            Action::CompleteQuery {
                query: format!("{keyword} "),
            },
        )
    } else {
        quicklink_row(command, link, "", clip_text)
    }
}

fn is_recentable_builtin(action: &Action) -> bool {
    match action {
        Action::Builtin(
            BuiltinAction::SwitchScope(_)
            | BuiltinAction::Quit
            | BuiltinAction::ClearClipboard
            | BuiltinAction::OpenNotes
            | BuiltinAction::ReloadCatalog,
        ) => false,
        Action::Builtin(BuiltinAction::System(sys)) => !sys.destructive(),
        _ => true,
    }
}

fn suggestions(input: &SearchInput<'_>, has_clips: bool) -> Vec<ResultRow> {
    const RECENT_LIMIT: usize = 4;
    const COMMAND_LIMIT: usize = 2;
    const DASHBOARD_SCOPES: [Scope; 7] = [
        Scope::Clipboard,
        Scope::Files,
        Scope::Windows,
        Scope::Notes,
        Scope::Emoji,
        Scope::System,
        Scope::Commands,
    ];
    let builtins = builtin_candidates(input.paused, has_clips);
    let clip_text = input
        .clipboard
        .iter()
        .find(|c| !c.is_image() && !c.is_files())
        .map(|c| c.text.as_str())
        .unwrap_or("");
    let mut rows: Vec<ResultRow> = Vec::new();
    let mut included: Vec<String> = Vec::new();

    // 1. Pinned items (apps, commands, quicklinks, snippets, windows, clipboard, plugins, views, notes, builtins).
    for id in input.pinned {
        if included.iter().any(|x| x == id) || input.hidden.iter().any(|h| h == id) {
            continue;
        }
        if let Some(app) = input.catalog.apps.iter().find(|a| &a.id == id) {
            included.push(id.clone());
            rows.push(app_row(app, false).pinned(true).in_section(Section::Pinned));
        } else if let Some(command) = input.catalog.commands.iter().find(|c| &c.id == id) {
            included.push(id.clone());
            let row = match &command.quicklink {
                Some(link) => recent_quicklink_row(command, link, clip_text),
                None => command_row(command, false),
            }
            .with_alias(alias_for(input, id))
            .pinned(true)
            .in_section(Section::Pinned);
            rows.push(row);
        } else if let Some(snippet) = input.catalog.snippets.iter().find(|s| &s.id == id) {
            included.push(id.clone());
            rows.push(
                snippet_row(snippet, false)
                    .pinned(true)
                    .in_section(Section::Pinned),
            );
        } else if let Some(window) = input.windows.iter().find(|w| &w.id() == id) {
            included.push(id.clone());
            rows.push(window_row(window, true).in_section(Section::Pinned));
        } else if let Some(clip) = input.clipboard.iter().find(|c| &c.id == id) {
            included.push(id.clone());
            rows.push(
                clip_row(clip, input.now)
                    .pinned(true)
                    .in_section(Section::Pinned),
            );
        } else if let Some(rest) = id.strip_prefix("plugin:")
            && let Some((plugin_id, command_id)) = rest.split_once(':')
            && let Some(plugin) = input
                .plugins
                .iter()
                .find(|plugin| plugin.manifest.id == plugin_id)
            && let Some(command) = plugin
                .manifest
                .commands
                .iter()
                .find(|command| command.id == command_id && command.mode != CommandMode::Index)
        {
            let alias = crate::plugins::effective_plugin_keyword(
                plugin_id,
                command,
                input.view_keywords,
                input.plugin_keywords,
            )
            .or_else(|| alias_for(input, id));
            included.push(id.clone());
            rows.push(plugin_command_row(plugin, command, alias, Section::Pinned).pinned(true));
        } else if let Some(rest) = id.strip_prefix("plugin-index:")
            && let Some((plugin_id, entry_id)) = rest.split_once(':')
            && let Some(entry) = input
                .plugin_indices
                .get(plugin_id)
                .and_then(|entries| entries.iter().find(|entry| entry.id == entry_id))
        {
            included.push(id.clone());
            rows.push(
                ResultRow::new(
                    id.clone(),
                    RowKind::Plugin,
                    entry.title.clone(),
                    entry
                        .subtitle
                        .clone()
                        .unwrap_or_else(|| "Plugin result".into()),
                    Action::PluginIndexEntry {
                        plugin_id: plugin_id.to_owned(),
                        entry: entry.clone(),
                    },
                )
                .in_section(Section::Pinned)
                .pinned(true)
                .with_alias(alias_for(input, id)),
            );
        } else if let Some(scope_key) = id.strip_prefix("view:")
            && let Some(scope) = DASHBOARD_SCOPES
                .iter()
                .copied()
                .find(|scope| scope.key() == scope_key)
        {
            included.push(id.clone());
            rows.push(
                view_row(scope, input.view_keywords)
                    .pinned(true)
                    .in_section(Section::Pinned),
            );
        } else if let Some(note_id) = id.strip_prefix("note:")
            && let Some(note) = input.notes.notes.iter().find(|note| note.id == note_id)
        {
            let title = note.display_title();
            let snippet = note_snippet(&note.body, 72);
            let age = crate::model::format_short_age(input.now.saturating_sub(note.updated_at));
            let subtitle = if snippet.is_empty() {
                format!("Updated {age}")
            } else {
                format!("{snippet} - {age}")
            };
            included.push(id.clone());
            rows.push(
                ResultRow::new(
                    id.clone(),
                    RowKind::Note,
                    title,
                    subtitle,
                    Action::OpenNote {
                        id: note.id.clone(),
                    },
                )
                .with_alias(alias_for(input, id))
                .pinned(true)
                .in_section(Section::Pinned),
            );
        } else if let Some(builtin) = builtins.iter().find(|b| &b.id == id) {
            let badge = alias_for(input, &builtin.id).or_else(|| builtin.alias.map(str::to_owned));
            included.push(id.clone());
            rows.push(
                builtin
                    .row
                    .clone()
                    .with_alias(badge)
                    .pinned(true)
                    .in_section(Section::Pinned),
            );
        }
    }

    // 2. Recent launches across all item kinds, ordered by most recently used.
    enum RecentTarget {
        App(usize),
        Command(usize),
        Snippet(usize),
        PluginCommand(usize, usize),
        PluginIndex(String, usize),
        View(Scope),
        Builtin(usize),
        Note(usize),
    }
    let mut recents: Vec<(String, u64, f64, RecentTarget)> = Vec::new();
    for (idx, app) in input.catalog.apps.iter().enumerate() {
        if input.hidden.iter().any(|h| h == &app.id)
            || included.iter().any(|x| x == &app.id)
            || (app.tier != AppTier::App && !input.options.include_noise)
        {
            continue;
        }
        let last_used = input.usage.last_used(&app.id);
        if last_used > 0 {
            let heat = input.usage.hotness(&app.id, input.now);
            recents.push((app.id.clone(), last_used, heat, RecentTarget::App(idx)));
        }
    }
    for (idx, command) in input.catalog.commands.iter().enumerate() {
        if input.hidden.iter().any(|h| h == &command.id)
            || included.iter().any(|x| x == &command.id)
        {
            continue;
        }
        let last_used = input.usage.last_used(&command.id);
        if last_used > 0 {
            let heat = input.usage.hotness(&command.id, input.now);
            recents.push((
                command.id.clone(),
                last_used,
                heat,
                RecentTarget::Command(idx),
            ));
        }
    }
    for (idx, snippet) in input.catalog.snippets.iter().enumerate() {
        if input.hidden.iter().any(|h| h == &snippet.id)
            || included.iter().any(|x| x == &snippet.id)
        {
            continue;
        }
        let last_used = input.usage.last_used(&snippet.id);
        if last_used > 0 {
            let heat = input.usage.hotness(&snippet.id, input.now);
            recents.push((
                snippet.id.clone(),
                last_used,
                heat,
                RecentTarget::Snippet(idx),
            ));
        }
    }
    for (p_idx, plugin) in input.plugins.iter().enumerate() {
        for (c_idx, command) in plugin.manifest.commands.iter().enumerate() {
            if matches!(command.mode, CommandMode::Index) {
                continue;
            }
            let id = format!("plugin:{}:{}", plugin.manifest.id, command.id);
            if input.hidden.iter().any(|h| h == &id) || included.iter().any(|x| x == &id) {
                continue;
            }
            let last_used = input.usage.last_used(&id);
            if last_used > 0 {
                let heat = input.usage.hotness(&id, input.now);
                recents.push((
                    id,
                    last_used,
                    heat,
                    RecentTarget::PluginCommand(p_idx, c_idx),
                ));
            }
        }
    }
    for (plugin_id, entries) in input.plugin_indices {
        for (e_idx, entry) in entries.iter().enumerate() {
            let id = format!("plugin-index:{plugin_id}:{}", entry.id);
            if input.hidden.iter().any(|h| h == &id) || included.iter().any(|x| x == &id) {
                continue;
            }
            let last_used = input.usage.last_used(&id);
            if last_used > 0 {
                let heat = input.usage.hotness(&id, input.now);
                recents.push((
                    id,
                    last_used,
                    heat,
                    RecentTarget::PluginIndex(plugin_id.clone(), e_idx),
                ));
            }
        }
    }
    for scope in DASHBOARD_SCOPES {
        let id = format!("view:{}", scope.key());
        if input.hidden.iter().any(|h| h == &id) || included.iter().any(|x| x == &id) {
            continue;
        }
        let last_used = input.usage.last_used(&id);
        if last_used > 0 {
            let heat = input.usage.hotness(&id, input.now);
            recents.push((id, last_used, heat, RecentTarget::View(scope)));
        }
    }
    for (idx, builtin) in builtins.iter().enumerate() {
        if !is_recentable_builtin(&builtin.row.action)
            || input.hidden.iter().any(|h| h == &builtin.id)
            || included.iter().any(|x| x == &builtin.id)
        {
            continue;
        }
        let last_used = input.usage.last_used(&builtin.id);
        if last_used > 0 {
            let heat = input.usage.hotness(&builtin.id, input.now);
            recents.push((
                builtin.id.clone(),
                last_used,
                heat,
                RecentTarget::Builtin(idx),
            ));
        }
    }
    for (idx, note) in input.notes.notes.iter().enumerate() {
        let id = format!("note:{}", note.id);
        if input.hidden.iter().any(|h| h == &id) || included.iter().any(|x| x == &id) {
            continue;
        }
        let last_used = input.usage.last_used(&id);
        if last_used > 0 {
            let heat = input.usage.hotness(&id, input.now);
            recents.push((id, last_used, heat, RecentTarget::Note(idx)));
        }
    }
    recents.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| b.2.total_cmp(&a.2))
            .then_with(|| a.0.cmp(&b.0))
    });
    for (id, _, _, target) in recents.into_iter().take(RECENT_LIMIT) {
        let row = match target {
            RecentTarget::App(idx) => {
                app_row(&input.catalog.apps[idx], true).with_alias(alias_for(input, &id))
            }
            RecentTarget::Command(idx) => {
                let command = &input.catalog.commands[idx];
                match &command.quicklink {
                    Some(link) => recent_quicklink_row(command, link, clip_text),
                    None => command_row(command, true),
                }
                .with_alias(alias_for(input, &id))
            }
            RecentTarget::Snippet(idx) => {
                let snippet = &input.catalog.snippets[idx];
                snippet_row(snippet, false).with_alias(
                    alias_for(input, &id)
                        .or_else(|| snippet_keywords(snippet).first().map(|s| (*s).to_owned())),
                )
            }
            RecentTarget::PluginCommand(p_idx, c_idx) => {
                let plugin = &input.plugins[p_idx];
                let command = &plugin.manifest.commands[c_idx];
                let alias = crate::plugins::effective_plugin_keyword(
                    &plugin.manifest.id,
                    command,
                    input.view_keywords,
                    input.plugin_keywords,
                )
                .or_else(|| alias_for(input, &id));
                plugin_command_row(plugin, command, alias, Section::Recent)
            }
            RecentTarget::PluginIndex(plugin_id, e_idx) => {
                let entry = &input.plugin_indices[&plugin_id][e_idx];
                ResultRow::new(
                    id.clone(),
                    RowKind::Plugin,
                    entry.title.clone(),
                    entry
                        .subtitle
                        .clone()
                        .unwrap_or_else(|| "Plugin result".into()),
                    Action::PluginIndexEntry {
                        plugin_id,
                        entry: entry.clone(),
                    },
                )
                .with_alias(alias_for(input, &id))
            }
            RecentTarget::View(scope) => view_row(scope, input.view_keywords),
            RecentTarget::Builtin(idx) => {
                let builtin = &builtins[idx];
                let badge =
                    alias_for(input, &builtin.id).or_else(|| builtin.alias.map(str::to_owned));
                builtin.row.clone().with_alias(badge)
            }
            RecentTarget::Note(idx) => {
                let note = &input.notes.notes[idx];
                let title = note.display_title();
                let snippet = note_snippet(&note.body, 72);
                let age = crate::model::format_short_age(input.now.saturating_sub(note.updated_at));
                let subtitle = if snippet.is_empty() {
                    format!("Updated {age}")
                } else {
                    format!("{snippet} - {age}")
                };
                ResultRow::new(
                    id.clone(),
                    RowKind::Note,
                    title,
                    subtitle,
                    Action::OpenNote {
                        id: note.id.clone(),
                    },
                )
                .with_alias(alias_for(input, &id))
            }
        };
        included.push(id);
        rows.push(row.in_section(Section::Recent));
    }

    // 3. Tools & Views entry points (the Option 4 dashboard list).
    for scope in DASHBOARD_SCOPES {
        let view_id = format!("view:{}", scope.key());
        if input.hidden.iter().any(|h| h == &view_id)
            || included.iter().any(|item| item == &view_id)
        {
            continue;
        }
        rows.push(view_row(scope, input.view_keywords));
    }
    let mut plugin_tool_count = 0usize;
    for plugin in input.plugins {
        let view_commands: Vec<_> = plugin
            .manifest
            .commands
            .iter()
            .filter(|command| command.mode == CommandMode::View)
            .map(|command| {
                let id = format!("plugin:{}:{}", plugin.manifest.id, command.id);
                let keyword = crate::plugins::effective_plugin_keyword(
                    &plugin.manifest.id,
                    command,
                    input.view_keywords,
                    input.plugin_keywords,
                );
                let user_alias = alias_for(input, &id);
                let has_label = keyword.is_some() || user_alias.is_some();
                (command, keyword, user_alias, has_label)
            })
            .collect();
        let has_labeled = view_commands.iter().any(|(_, _, _, has_label)| *has_label);
        for (index, (command, keyword, user_alias, has_label)) in
            view_commands.into_iter().enumerate()
        {
            if has_labeled {
                if !has_label {
                    continue;
                }
            } else if index > 0 {
                continue;
            }
            let id = format!("plugin:{}:{}", plugin.manifest.id, command.id);
            if input.hidden.iter().any(|hidden| hidden == &id)
                || included.iter().any(|item| item == &id)
            {
                continue;
            }
            let alias = keyword.or(user_alias);
            rows.push(plugin_command_row(
                plugin,
                command,
                alias,
                Section::ToolsAndViews,
            ));
            plugin_tool_count += 1;
        }
    }
    for (tool_id, builtin_id, title, subtitle, action) in [
        (
            "tool:settings",
            "builtin:settings",
            "Settings",
            "Themes, hotkeys, aliases, and diagnostics",
            BuiltinAction::OpenSettings,
        ),
        (
            "tool:guide",
            "builtin:guide",
            "Guide",
            "Keyboard shortcuts, section aliases, and examples",
            BuiltinAction::OpenGuide,
        ),
    ] {
        if input.hidden.iter().any(|h| h == builtin_id || h == tool_id)
            || included
                .iter()
                .any(|item| item == builtin_id || item == tool_id)
        {
            continue;
        }
        rows.push(
            ResultRow::new(
                tool_id,
                RowKind::Action,
                title,
                subtitle,
                Action::Builtin(action),
            )
            .in_section(Section::ToolsAndViews),
        );
    }

    // 4. Custom commands and snippets (maintenance built-ins stay out of idle).
    let mut command_count = 0usize;
    for command in &input.catalog.commands {
        if command_count >= COMMAND_LIMIT {
            break;
        }
        if command.quicklink.is_some()
            || input.hidden.iter().any(|h| h == &command.id)
            || included.iter().any(|x| x == &command.id)
        {
            continue;
        }
        let row = command_row(command, false).in_section(Section::Commands);
        included.push(command.id.clone());
        rows.push(row);
        command_count += 1;
    }
    for snippet in &input.catalog.snippets {
        if command_count >= COMMAND_LIMIT {
            break;
        }
        if input.hidden.iter().any(|h| h == &snippet.id)
            || included.iter().any(|x| x == &snippet.id)
        {
            continue;
        }
        let row = snippet_row(snippet, false).in_section(Section::Commands);
        included.push(snippet.id.clone());
        rows.push(row);
        command_count += 1;
    }

    for row in &mut rows {
        if row.alias.is_none() {
            row.alias = alias_for(input, &row.id);
        }
    }
    let idle_limit = SUGGESTION_LIMIT.saturating_add(plugin_tool_count);
    rows.truncate(idle_limit);
    rows
}

fn emoji_search_output(input: &SearchInput<'_>, query: &str) -> SearchOutput {
    let picker = input.scope == Scope::Emoji;
    if picker && input.emoji_tab == crate::emoji::EmojiTab::Emoticons {
        let items = crate::kaomoji::query(input.emoticon_category, query);
        let hidden = &input.hidden;
        let pinned_list = &input.pinned;
        let mut candidates: Vec<(String, &crate::kaomoji::EmoticonItem, bool, usize)> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for item in items {
            let row_id = format!("emoticon:{}", item.id);
            if hidden.iter().any(|h| h == &row_id) || !seen.insert(row_id.clone()) {
                continue;
            }
            let pin_pos = pinned_list.iter().position(|p| p == &row_id);
            candidates.push((
                row_id,
                item,
                pin_pos.is_some(),
                pin_pos.unwrap_or(usize::MAX),
            ));
        }
        candidates.sort_by_key(|(_, _, pinned, pin_pos)| (!*pinned, *pin_pos));
        let rows = candidates
            .into_iter()
            .map(|(row_id, item, pinned, _)| {
                ResultRow::new(
                    row_id,
                    RowKind::Emoji,
                    format!("{}  {}", item.ch, item.name),
                    item.keywords,
                    Action::PasteEmoji {
                        ch: item.ch.to_owned(),
                        name: item.name.to_owned(),
                    },
                )
                .pinned(pinned)
                .in_section(Section::Top)
            })
            .collect();
        return SearchOutput {
            rows,
            calc_error: None,
        };
    }
    let category = if picker {
        input.emoji_category
    } else {
        crate::emoji::EmojiCategory::All
    };
    let explicit_tone = crate::emoji::mentions_skin_tone(query);
    let items = crate::emoji::query(category, query, picker && explicit_tone);
    let hidden = &input.hidden;
    let pinned_list = &input.pinned;

    let mut candidates: Vec<(String, &crate::emoji::EmojiItem, bool, usize)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for item in items {
        let resolved = if explicit_tone {
            item
        } else {
            crate::emoji::resolve_skin_tone(item, input.emoji_skin_tone)
        };
        let row_id = format!("emoji:{}", item.id);
        if hidden.iter().any(|hidden| hidden == &row_id) || !seen.insert(row_id.clone()) {
            continue;
        }
        let pin_pos = pinned_list.iter().position(|pinned| pinned == &row_id);
        candidates.push((
            row_id,
            resolved,
            pin_pos.is_some(),
            pin_pos.unwrap_or(usize::MAX),
        ));
    }
    candidates.sort_by_key(|(_, _, pinned, pin_pos)| (!*pinned, *pin_pos));
    let rows = candidates
        .into_iter()
        .take(if picker { usize::MAX } else { input.max_rows })
        .map(|(row_id, item, pinned, _)| {
            ResultRow::new(
                row_id,
                RowKind::Emoji,
                format!("{}  {}", item.ch, item.name),
                item.keywords,
                Action::PasteEmoji {
                    ch: item.ch.to_owned(),
                    name: item.name.to_owned(),
                },
            )
            .pinned(pinned)
            .in_section(Section::Top)
        })
        .collect();
    SearchOutput {
        rows,
        calc_error: None,
    }
}

fn path_browse_output(
    input: &SearchInput<'_>,
    listing: crate::path_browse::BrowseListing,
) -> SearchOutput {
    let mut rows = Vec::new();
    for entry in listing.entries {
        if rows.len() >= input.max_rows {
            break;
        }
        let id = crate::model::FileEntry::from_path(entry.path.clone()).id();
        if input.hidden.iter().any(|hidden| hidden == &id) {
            continue;
        }
        let pinned = input.pinned.iter().any(|pinned| pinned == &id);
        let subtitle = if entry.is_dir {
            "Folder".to_owned()
        } else {
            match entry.size {
                Some(size) => format!("File · {}", crate::path_browse::format_size(size)),
                None => "File".to_owned(),
            }
        };
        let action = if entry.is_dir {
            Action::BrowseFolder {
                path: entry.path.clone(),
            }
        } else {
            Action::OpenFile {
                path: entry.path.clone(),
            }
        };
        rows.push(
            ResultRow::new(id.clone(), RowKind::File, entry.name, subtitle, action)
                .pinned(pinned)
                .in_section(Section::Files)
                .with_alias(alias_for(input, &id)),
        );
    }
    SearchOutput {
        rows,
        calc_error: None,
    }
}

fn file_search_output(input: &SearchInput<'_>, raw_query: &str) -> SearchOutput {
    let raw_needle = file_index::file_query_needle(raw_query).unwrap_or("");
    file_search_with_needle(input, raw_needle)
}

/// Case-insensitive ordering that avoids lowercase allocations for ASCII file names.
fn cmp_name_case_insensitive(a: &str, b: &str) -> std::cmp::Ordering {
    if a.is_ascii() && b.is_ascii() {
        a.bytes()
            .map(|byte| byte.to_ascii_lowercase())
            .cmp(b.bytes().map(|byte| byte.to_ascii_lowercase()))
    } else {
        a.to_lowercase().cmp(&b.to_lowercase())
    }
}

#[derive(Clone, Copy)]
struct FileMatch<'a> {
    index: usize,
    pinned: bool,
    score: f32,
    rank: u8,
    file: &'a FileEntry,
}

impl PartialEq for FileMatch<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == std::cmp::Ordering::Equal
    }
}

impl Eq for FileMatch<'_> {}

impl PartialOrd for FileMatch<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for FileMatch<'_> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        // Greater means lower priority, so BinaryHeap keeps the current worst match on top.
        other
            .pinned
            .cmp(&self.pinned)
            .then_with(|| other.score.total_cmp(&self.score))
            .then_with(|| self.rank.cmp(&other.rank))
            .then_with(|| cmp_name_case_insensitive(&self.file.name, &other.file.name))
            .then_with(|| self.file.path.cmp(&other.file.path))
    }
}

fn push_file_match<'a>(
    heap: &mut BinaryHeap<FileMatch<'a>>,
    max_rows: usize,
    candidate: FileMatch<'a>,
) {
    if max_rows == 0 {
        return;
    }
    if heap.len() < max_rows {
        heap.push(candidate);
        return;
    }
    if heap
        .peek()
        .is_some_and(|worst| candidate.cmp(worst) == std::cmp::Ordering::Less)
    {
        heap.pop();
        heap.push(candidate);
    }
}

fn is_name_boundary(name_lower: &str, position: usize) -> bool {
    if position == 0 {
        return true;
    }
    if !name_lower.is_char_boundary(position) {
        return true;
    }
    name_lower[..position]
        .chars()
        .next_back()
        .is_none_or(|ch| !ch.is_alphanumeric())
}

fn is_subsequence_ignore_case(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if haystack.is_ascii() && needle_lower.is_ascii() {
        let mut needle = needle_lower.bytes();
        let mut want = needle.next().unwrap_or(0);
        for byte in haystack.bytes() {
            if byte == want {
                match needle.next() {
                    Some(next) => want = next,
                    None => return true,
                }
            }
        }
        false
    } else {
        let lower = haystack.to_lowercase();
        let hay = lower.as_bytes();
        let needle = needle_lower.as_bytes();
        let mut index = 0usize;
        for &byte in needle {
            while index < hay.len() && hay[index] != byte {
                index += 1;
            }
            if index >= hay.len() {
                return false;
            }
            index += 1;
        }
        true
    }
}

fn direct_file_name_score(name_lower: &str, tokens: &[String]) -> Option<f32> {
    if tokens.is_empty() {
        return Some(0.0);
    }
    if tokens.len() == 1 {
        let token = tokens[0].as_str();
        let position = name_lower.find(token)?;
        if name_lower == token {
            return Some(1.0);
        }
        let stem = name_lower
            .rsplit_once('.')
            .map_or(name_lower, |(stem, _)| stem);
        if !stem.is_empty() && stem == token {
            return Some(0.98);
        }
        if position == 0 {
            return Some(0.95);
        }
        return Some(if is_name_boundary(name_lower, position) {
            0.85
        } else {
            0.72
        });
    }
    let mut all_on_boundaries = true;
    for token in tokens {
        let position = name_lower.find(token.as_str())?;
        if !is_name_boundary(name_lower, position) {
            all_on_boundaries = false;
        }
    }
    Some(if all_on_boundaries { 0.84 } else { 0.70 })
}

fn direct_file_path_match(search_lower: &str, tokens: &[String]) -> bool {
    match tokens {
        [token] => search_lower.contains(token.as_str()),
        _ => tokens
            .iter()
            .all(|token| search_lower.contains(token.as_str())),
    }
}

fn fuzzy_file_score(
    file: &FileEntry,
    name_lower: &str,
    compact_lower: &str,
    matcher: &mut Matcher,
) -> Option<f32> {
    // Fuzzy fallback only checks lowercased basenames behind a cheap subsequence gate, so sparse
    // typo queries never fuzzy-score million-file path strings.
    if !is_subsequence_ignore_case(name_lower, compact_lower) {
        return None;
    }
    let score = fuzzy_score(&file.name, compact_lower, matcher)?;
    let raw = score as f32;
    let mut score = (raw / (raw + 120.0)) * 0.50;
    if name_lower == compact_lower {
        score *= 1.5;
    } else if name_lower.starts_with(compact_lower) {
        score *= 1.2;
    }
    Some(score * file_index::file_search_weight_for_rank(file.rank))
}

fn mtime_recency_factor(modified: u64, now: u64) -> f32 {
    if modified == 0 || now == 0 {
        return 0.0;
    }
    let age_days = now.saturating_sub(modified) as f64 / 86_400.0;
    0.5f64.powf(age_days / 30.0) as f32
}

fn mtime_recency_boost(modified: u64, now: u64) -> f32 {
    1.0 + 0.45 * mtime_recency_factor(modified, now)
}

fn file_search_with_needle(input: &SearchInput<'_>, raw_needle: &str) -> SearchOutput {
    let needle_storage = compact_query(raw_needle);
    let needle: &str = &needle_storage;
    if input.files.is_empty() || input.max_rows == 0 {
        return SearchOutput::default();
    }
    let tokens: Vec<String> = raw_needle
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    let compact_lower = tokens.join("");
    let mut matcher = Matcher::new(Config::DEFAULT);
    let mut heap: BinaryHeap<FileMatch<'_>> = BinaryHeap::with_capacity(input.max_rows + 1);
    let mut direct_count = 0usize;

    let file_usage_factors: HashMap<String, f32> = input
        .usage
        .entries
        .keys()
        .filter_map(|id| {
            let rest = id.strip_prefix("file:")?;
            let factor = input.usage.factor(id, input.now);
            if factor <= 0.0 {
                return None;
            }
            let normalized = if cfg!(windows) {
                rest.replace('/', "\\").to_lowercase()
            } else {
                rest.to_lowercase()
            };
            Some((normalized, factor))
        })
        .collect();
    let usage_boost = |file: &FileEntry| -> f32 {
        file_usage_factors
            .get(file.search.as_str())
            .map_or(1.0, |factor| 1.0 + 0.35 * factor)
    };

    let has_hidden = !input.hidden.is_empty();
    let pinned_file_ids: Vec<&str> = input
        .pinned
        .iter()
        .filter(|id| id.starts_with("file:"))
        .map(String::as_str)
        .collect();
    let pinned_indices: HashSet<usize> = if pinned_file_ids.is_empty() {
        HashSet::new()
    } else {
        input
            .files
            .iter()
            .enumerate()
            .filter(|(_, file)| pinned_file_ids.iter().any(|pinned| file.id_matches(pinned)))
            .map(|(index, _)| index)
            .collect()
    };
    let has_pinned = !pinned_indices.is_empty();
    if tokens.is_empty() {
        for (index, file) in input.files.iter().enumerate() {
            if index & 0x1fff == 0 && input.cancel.is_some_and(|cancel| cancel.is_cancelled()) {
                return SearchOutput::default();
            }
            if has_hidden && input.hidden.iter().any(|hidden| file.id_matches(hidden)) {
                continue;
            }
            direct_count += 1;
            let pinned = pinned_indices.contains(&index);
            let score = file_usage_factors
                .get(file.search.as_str())
                .copied()
                .unwrap_or(0.0)
                + 0.25 * mtime_recency_factor(file.modified, input.now);
            push_file_match(
                &mut heap,
                input.max_rows,
                FileMatch {
                    index,
                    pinned,
                    score,
                    rank: file.rank,
                    file,
                },
            );
        }
    } else {
        // Pass 1: basename matches only. This is the common case and skips path scanning once
        // enough basename matches have filled the bounded result heap.
        for (index, file) in input.files.iter().enumerate() {
            if index & 0x1fff == 0 && input.cancel.is_some_and(|cancel| cancel.is_cancelled()) {
                return SearchOutput::default();
            }
            if has_hidden && input.hidden.iter().any(|hidden| file.id_matches(hidden)) {
                continue;
            }
            if let Some(base) = direct_file_name_score(file.lower_name(), &tokens) {
                direct_count += 1;
                let score = base
                    * file_index::file_search_weight_for_rank(file.rank)
                    * usage_boost(file)
                    * mtime_recency_boost(file.modified, input.now);
                let pinned = pinned_indices.contains(&index);
                push_file_match(
                    &mut heap,
                    input.max_rows,
                    FileMatch {
                        index,
                        pinned,
                        score,
                        rank: file.rank,
                        file,
                    },
                );
            }
        }
        // Pass 2: path-only matches rank below every basename match, so they are only needed
        // when the heap is not already full of basename hits.
        if direct_count < input.max_rows {
            let direct_indices: HashSet<usize> =
                heap.iter().map(|candidate| candidate.index).collect();
            for (index, file) in input.files.iter().enumerate() {
                if index & 0x1fff == 0 && input.cancel.is_some_and(|cancel| cancel.is_cancelled()) {
                    return SearchOutput::default();
                }
                if direct_indices.contains(&index)
                    || (has_hidden && input.hidden.iter().any(|hidden| file.id_matches(hidden)))
                {
                    continue;
                }
                if direct_file_path_match(&file.search, &tokens) {
                    direct_count += 1;
                    let score = 0.06
                        * file_index::file_search_weight_for_rank(file.rank)
                        * usage_boost(file)
                        * mtime_recency_boost(file.modified, input.now);
                    let pinned = pinned_indices.contains(&index);
                    push_file_match(
                        &mut heap,
                        input.max_rows,
                        FileMatch {
                            index,
                            pinned,
                            score,
                            rank: file.rank,
                            file,
                        },
                    );
                }
            }
        }
    }

    // Fuzzy matching is only a fallback for sparse/typo queries so common substring queries
    // never pay the full fuzzy cost across a multi-million-file index.
    if !tokens.is_empty() && direct_count < input.max_rows {
        let direct_indices: HashSet<usize> = heap.iter().map(|candidate| candidate.index).collect();
        for (index, file) in input.files.iter().enumerate() {
            if index & 0x1fff == 0 && input.cancel.is_some_and(|cancel| cancel.is_cancelled()) {
                return SearchOutput::default();
            }
            if direct_indices.contains(&index)
                || (has_hidden && input.hidden.iter().any(|hidden| file.id_matches(hidden)))
            {
                continue;
            }
            let name_lower = file.lower_name();
            if let Some(score) = fuzzy_file_score(file, name_lower, &compact_lower, &mut matcher) {
                let score =
                    score * usage_boost(file) * mtime_recency_boost(file.modified, input.now);
                let pinned = pinned_indices.contains(&index);
                push_file_match(
                    &mut heap,
                    input.max_rows,
                    FileMatch {
                        index,
                        pinned,
                        score,
                        rank: file.rank,
                        file,
                    },
                );
            }
        }
    }

    // Pinned file rows outrank unpinned matches, so evaluate any pinned file skipped by the
    // basename threshold or path/fuzzy fallback passes above.
    if has_pinned && !tokens.is_empty() {
        for &index in &pinned_indices {
            if heap.iter().any(|candidate| candidate.index == index) {
                continue;
            }
            let Some(file) = input.files.get(index) else {
                continue;
            };
            if has_hidden && input.hidden.iter().any(|hidden| file.id_matches(hidden)) {
                continue;
            }
            let name_lower = file.lower_name();
            let weight = file_index::file_search_weight_for_rank(file.rank)
                * usage_boost(file)
                * mtime_recency_boost(file.modified, input.now);
            let score = direct_file_name_score(name_lower, &tokens)
                .map(|base| base * weight)
                .or_else(|| direct_file_path_match(&file.search, &tokens).then_some(0.06 * weight))
                .or_else(|| {
                    fuzzy_file_score(file, name_lower, &compact_lower, &mut matcher).map(|score| {
                        score * usage_boost(file) * mtime_recency_boost(file.modified, input.now)
                    })
                });
            if let Some(score) = score {
                push_file_match(
                    &mut heap,
                    input.max_rows,
                    FileMatch {
                        index,
                        pinned: true,
                        score,
                        rank: file.rank,
                        file,
                    },
                );
            }
        }
    }

    let ranked = heap.into_sorted_vec();
    let mut rows: Vec<ResultRow> = ranked
        .into_iter()
        .map(|candidate| {
            let file = candidate.file;
            let parent = file
                .path
                .parent()
                .map(|path| path.display().to_string())
                .unwrap_or_default();
            let id = file.id();
            let mut row = ResultRow::new(
                id.clone(),
                RowKind::File,
                file.name.clone(),
                parent,
                Action::OpenFile {
                    path: file.path.clone(),
                },
            )
            .pinned(candidate.pinned)
            .in_section(Section::Files)
            .with_alias(alias_for(input, &id));
            if !needle.is_empty() {
                row.spans = highlight_spans(&file.name, needle, &mut matcher);
            }
            row
        })
        .collect();
    rows.truncate(input.max_rows);
    SearchOutput {
        rows,
        calc_error: None,
    }
}

fn clipboard_list_output(input: &SearchInput<'_>, paused: bool, has_clips: bool) -> SearchOutput {
    let mut rows: Vec<ResultRow> = input
        .clipboard
        .iter()
        .filter(|c| !input.hidden.iter().any(|h| h == &c.id) && input.clip_filter.matches(c.kind))
        .map(|clip| clip_row(clip, input.now).with_alias(alias_for(input, &clip.id)))
        .collect();
    for row in &mut rows {
        row.pinned = input.pinned.iter().any(|p| p == &row.id);
        row.section = Section::Clipboard;
    }
    // Pinned clipboard entries sort first, preserving recency inside each group, before truncating.
    rows.sort_by_key(|row| std::cmp::Reverse(row.pinned));
    rows.truncate(input.max_rows);
    if input.max_rows > 0
        && let Some(next) = input.paste_stack.first()
    {
        let remaining = input.paste_stack.len();
        let row = ResultRow::new(
            "paste-stack-next",
            RowKind::Action,
            format!("Paste Stack · {remaining} left"),
            format!(
                "Next: {} - Enter pastes and removes it",
                crate::paste_stack::preview(next, 52)
            ),
            Action::PasteStackNext,
        )
        .in_section(Section::Clipboard);
        if rows.len() >= input.max_rows {
            rows.truncate(input.max_rows - 1);
        }
        rows.insert(0, row);
    }
    if rows.is_empty()
        && paused
        && let Some(builtin) = builtin_candidates(true, has_clips)
            .iter()
            .find(|b| b.action == BuiltinAction::ToggleClipboard)
    {
        rows.push(builtin.row.clone().in_section(Section::Actions));
    }
    SearchOutput {
        rows,
        calc_error: None,
    }
}

fn notes_row() -> ResultRow {
    ResultRow::new(
        "builtin:notes",
        RowKind::Action,
        "Open Notes",
        "Read-only notes saved as files in the notes folder",
        Action::Builtin(BuiltinAction::OpenNotes),
    )
    .in_section(Section::Top)
}

fn generator_catalog_output(input: &SearchInput<'_>, filter: &str) -> SearchOutput {
    let tokens: Vec<String> = filter
        .split_whitespace()
        .map(|token| token.to_ascii_lowercase())
        .collect();
    let rows = crate::eval::generators::CATALOG
        .iter()
        .filter(|entry| {
            if tokens.is_empty() {
                return true;
            }
            let haystack = format!(
                "{} {} {} {}",
                entry.title, entry.subtitle, entry.fill, entry.keywords
            )
            .to_ascii_lowercase();
            tokens.iter().all(|token| haystack.contains(token))
        })
        .take(input.max_rows)
        .map(|entry| {
            ResultRow::new(
                format!("generator:{}", entry.fill.trim().replace(' ', "-")),
                RowKind::Generator,
                entry.title,
                entry.subtitle,
                Action::CompleteQuery {
                    query: entry.fill.to_owned(),
                },
            )
            .in_section(Section::Generators)
        })
        .collect();
    SearchOutput {
        rows,
        calc_error: None,
    }
}

fn note_snippet(body: &str, max_chars: usize) -> String {
    let text = body.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= max_chars {
        return text;
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn notes_scope_output(input: &SearchInput<'_>, raw_query: &str) -> SearchOutput {
    let query = raw_query.trim();
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(|token| token.to_lowercase())
        .collect();
    let mut rows = Vec::new();
    if tokens.is_empty() {
        rows.push(notes_row());
    }
    for note in &input.notes.notes {
        let id = format!("note:{}", note.id);
        if input.hidden.iter().any(|hidden| hidden == &id) {
            continue;
        }
        if input.tokens_match_note(note, &tokens) {
            let snippet = note_snippet(&note.body, 72);
            let age = crate::model::format_short_age(input.now.saturating_sub(note.updated_at));
            let subtitle = if snippet.is_empty() {
                format!("Updated {age}")
            } else {
                format!("{snippet} - {age}")
            };
            rows.push(
                ResultRow::new(
                    format!("note:{}", note.id),
                    RowKind::Note,
                    note.display_title(),
                    subtitle,
                    Action::OpenNote {
                        id: note.id.clone(),
                    },
                )
                .in_section(Section::Top),
            );
        }
        if rows.len() >= input.max_rows {
            break;
        }
    }
    SearchOutput {
        rows,
        calc_error: None,
    }
}

impl SearchInput<'_> {
    fn tokens_match_note(&self, note: &crate::notes::NoteEntry, tokens: &[String]) -> bool {
        if tokens.is_empty() {
            return true;
        }
        let haystack = format!("{}\n{}", note.title, note.body).to_lowercase();
        tokens.iter().all(|token| haystack.contains(token))
    }
}

fn timer_entry_row(entry: &crate::timers::TimerEntry) -> ResultRow {
    let action = if entry.running {
        TimerAction::Pause {
            id: entry.id.clone(),
        }
    } else {
        TimerAction::Resume {
            id: entry.id.clone(),
        }
    };
    ResultRow::new(
        format!("timer:{}", entry.id),
        RowKind::Timer,
        entry.display_title(),
        entry.status_text(),
        Action::Timer(action),
    )
    .in_section(Section::Timers)
}

fn stopwatch_row(state: &crate::timers::StopwatchState) -> ResultRow {
    let action = if state.running {
        TimerAction::Pause {
            id: "stopwatch".to_owned(),
        }
    } else {
        TimerAction::Resume {
            id: "stopwatch".to_owned(),
        }
    };
    ResultRow::new(
        "timer:stopwatch",
        RowKind::Timer,
        state.display_title(),
        state.status_text(),
        Action::Timer(action),
    )
    .in_section(Section::Timers)
}

fn active_timer_rows(input: &SearchInput<'_>) -> Vec<ResultRow> {
    let mut rows: Vec<ResultRow> = input
        .timers
        .timers
        .iter()
        .take(input.max_rows)
        .map(timer_entry_row)
        .collect();
    if input.timers.stopwatch.is_active() && rows.len() < input.max_rows {
        rows.push(stopwatch_row(&input.timers.stopwatch));
    }
    rows
}

fn reminder_row(entry: &crate::timers::ReminderEntry, now: u64) -> ResultRow {
    ResultRow::new(
        format!("reminder:{}", entry.id),
        RowKind::Timer,
        entry.title(),
        entry.status_text(now),
        Action::Timer(TimerAction::CancelReminder {
            id: entry.id.clone(),
        }),
    )
    .in_section(Section::Timers)
}

fn active_reminder_rows(input: &SearchInput<'_>) -> Vec<ResultRow> {
    input
        .timers
        .reminders
        .iter()
        .take(input.max_rows)
        .map(|entry| reminder_row(entry, input.now))
        .collect()
}

fn reminder_query_output(input: &SearchInput<'_>, raw_query: &str) -> Option<SearchOutput> {
    let query = crate::timers::parse_reminder_query(raw_query, input.now)?;
    let mut rows = Vec::new();
    match query {
        crate::timers::ReminderQuery::Add(spec) => {
            let when = crate::timers::format_reminder_due(spec.due_unix, input.now);
            rows.push(
                ResultRow::new(
                    format!("reminder:new:{}:{}:{}", spec.hour, spec.minute, spec.label),
                    RowKind::Timer,
                    format!("Set reminder - {}", spec.label),
                    format!(
                        "{:02}:{:02} - {} - {when}",
                        spec.hour,
                        spec.minute,
                        spec.repeat.label()
                    ),
                    Action::Timer(TimerAction::AddReminder { spec }),
                )
                .in_section(Section::Top),
            );
            rows.extend(active_reminder_rows(input));
        }
        crate::timers::ReminderQuery::List => {
            rows = active_reminder_rows(input);
            if rows.is_empty() {
                rows.push(
                    ResultRow::new(
                        "reminder:help",
                        RowKind::Timer,
                        "Set a reminder",
                        "Type remind 17:00 standup, remind daily 09:00 standup, or remind weekdays 09:00 standup",
                        Action::CompleteQuery {
                            query: "remind ".to_owned(),
                        },
                    )
                    .in_section(Section::Top),
                );
            }
        }
        crate::timers::ReminderQuery::Invalid(message) => {
            rows.push(
                ResultRow::new(
                    "reminder:invalid",
                    RowKind::Timer,
                    "Reminder",
                    message,
                    Action::CompleteQuery {
                        query: "remind ".to_owned(),
                    },
                )
                .in_section(Section::Top),
            );
        }
    }
    rows.truncate(input.max_rows);
    Some(SearchOutput {
        rows,
        calc_error: None,
    })
}

fn brightness_query_output(input: &SearchInput<'_>, raw_query: &str) -> Option<SearchOutput> {
    let query = crate::brightness::parse_query(raw_query)?;
    let row = if let BrightnessQuery::Invalid(message) = &query {
        ResultRow::new(
            "brightness:invalid",
            RowKind::Brightness,
            "Brightness",
            message.clone(),
            Action::CompleteQuery {
                query: "brightness ".to_owned(),
            },
        )
    } else if let BrightnessState::Unsupported(message) = input.brightness {
        ResultRow::new(
            "brightness:unsupported",
            RowKind::Brightness,
            "Brightness unavailable",
            brightness_unavailable_subtitle(message),
            Action::Brightness(BrightnessAction::OpenDisplaySettings),
        )
    } else {
        match (&query, input.brightness) {
            (BrightnessQuery::Status, BrightnessState::Supported(info)) => ResultRow::new(
                "brightness:status",
                RowKind::Brightness,
                format!("Brightness {}%", info.percent),
                "Display under pointer - Ctrl+K for controls or type brightness 50",
                Action::Brightness(BrightnessAction::Refresh),
            ),
            (BrightnessQuery::Status, _) => ResultRow::new(
                "brightness:status",
                RowKind::Brightness,
                "Brightness",
                "Current level unavailable - Enter to refresh",
                Action::Brightness(BrightnessAction::Refresh),
            ),
            (BrightnessQuery::Set { percent }, BrightnessState::Supported(info)) => ResultRow::new(
                format!("brightness:set:{percent}"),
                RowKind::Brightness,
                format!("Set brightness to {percent}%"),
                if percent == &info.percent {
                    format!("Already at {percent}%")
                } else {
                    format!("Current {}%", info.percent)
                },
                Action::Brightness(BrightnessAction::Set { percent: *percent }),
            ),
            (BrightnessQuery::Set { percent }, _) => ResultRow::new(
                format!("brightness:set:{percent}"),
                RowKind::Brightness,
                format!("Set brightness to {percent}%"),
                "Current level unavailable",
                Action::Brightness(BrightnessAction::Set { percent: *percent }),
            ),
            (BrightnessQuery::Adjust { delta }, BrightnessState::Supported(info)) => {
                let target = crate::brightness::apply_delta(info.percent, *delta);
                let step = delta.unsigned_abs();
                let title = if *delta >= 0 {
                    format!("Brightness up {step}%")
                } else {
                    format!("Brightness down {step}%")
                };
                ResultRow::new(
                    format!("brightness:adjust:{delta}"),
                    RowKind::Brightness,
                    title,
                    format!("Current {}% -> {target}%", info.percent),
                    Action::Brightness(BrightnessAction::Adjust { delta: *delta }),
                )
            }
            (BrightnessQuery::Adjust { delta }, _) => {
                let step = delta.unsigned_abs();
                let title = if *delta >= 0 {
                    format!("Brightness up {step}%")
                } else {
                    format!("Brightness down {step}%")
                };
                ResultRow::new(
                    format!("brightness:adjust:{delta}"),
                    RowKind::Brightness,
                    title,
                    "Current level unavailable",
                    Action::Brightness(BrightnessAction::Adjust { delta: *delta }),
                )
            }
            (BrightnessQuery::Invalid(_), _) => unreachable!("invalid handled above"),
        }
    };
    Some(SearchOutput {
        rows: vec![row.in_section(Section::Top)],
        calc_error: None,
    })
}

fn brightness_unavailable_subtitle(message: &str) -> String {
    if message.to_ascii_lowercase().contains("not supported") {
        "Not supported on this display - Enter opens Display Settings".to_owned()
    } else {
        let trimmed = message.trim().trim_end_matches('.');
        if trimmed.is_empty() {
            "Unavailable - Enter opens Display Settings".to_owned()
        } else {
            format!("{trimmed} - Enter opens Display Settings")
        }
    }
}

fn early_builtin_output(input: &SearchInput<'_>, action: BuiltinAction) -> Option<SearchOutput> {
    let builtin = builtin_candidates(input.paused, !input.clipboard.is_empty())
        .iter()
        .find(|candidate| candidate.action == action)?;
    if input.hidden.iter().any(|hidden| hidden == &builtin.id) {
        return None;
    }
    let pinned = input.pinned.iter().any(|id| id == &builtin.id);
    let badge = alias_for(input, &builtin.id).or_else(|| builtin.alias.map(str::to_owned));
    let mut row = builtin.row.clone().with_alias(badge);
    row.pinned = pinned;
    row.section = Section::Top;
    Some(SearchOutput {
        rows: vec![row],
        calc_error: None,
    })
}

fn media_query_output(input: &SearchInput<'_>, raw_query: &str) -> Option<SearchOutput> {
    let query = crate::media::parse_query(raw_query)?;
    let row = match input.media {
        MediaState::Unavailable(message) => ResultRow::new(
            "media:unavailable",
            RowKind::Media,
            "Media controls unavailable",
            media_unavailable_subtitle(message),
            Action::Media(MediaAction::Refresh),
        ),
        state => match query {
            MediaQuery::Status => media_status_row(state),
            command => media_command_row(command, state),
        },
    };
    Some(SearchOutput {
        rows: vec![row.in_section(Section::Top)],
        calc_error: None,
    })
}

fn media_unavailable_subtitle(message: &str) -> String {
    let trimmed = message.trim().trim_end_matches('.');
    if trimmed.is_empty() {
        "Media controls are unavailable - Enter retries".to_owned()
    } else {
        format!("{trimmed} - Enter retries")
    }
}

fn media_status_row(state: &MediaState) -> ResultRow {
    match state {
        MediaState::Ready(info) => ResultRow::new(
            "media:status",
            RowKind::Media,
            info.display_title().to_owned(),
            info.status_line(),
            Action::Media(MediaAction::TogglePlayPause),
        ),
        MediaState::NoSession => ResultRow::new(
            "media:status",
            RowKind::Media,
            "Nothing playing",
            "Start playback in a media app, then press Enter to refresh",
            Action::Media(MediaAction::Refresh),
        ),
        MediaState::Unknown => ResultRow::new(
            "media:status",
            RowKind::Media,
            "Now Playing",
            "Checking media session - Enter to refresh",
            Action::Media(MediaAction::Refresh),
        ),
        MediaState::Unavailable(message) => ResultRow::new(
            "media:unavailable",
            RowKind::Media,
            "Media controls unavailable",
            media_unavailable_subtitle(message),
            Action::Media(MediaAction::Refresh),
        ),
    }
}

fn media_command_row(query: MediaQuery, state: &MediaState) -> ResultRow {
    let (action, id, title) = match query {
        MediaQuery::Play => (MediaAction::Play, "media:play", "Play"),
        MediaQuery::Pause => (MediaAction::Pause, "media:pause", "Pause"),
        MediaQuery::Toggle => (MediaAction::TogglePlayPause, "media:toggle", "Play/Pause"),
        MediaQuery::Next => (MediaAction::Next, "media:next", "Next track"),
        MediaQuery::Previous => (MediaAction::Previous, "media:previous", "Previous track"),
        MediaQuery::Status => unreachable!("status is not a transport command"),
    };
    let subtitle = match state {
        MediaState::Ready(info) => info.command_subtitle(),
        MediaState::NoSession => "No active media session".to_owned(),
        MediaState::Unknown => "Checking media session".to_owned(),
        MediaState::Unavailable(message) => media_unavailable_subtitle(message),
    };
    ResultRow::new(id, RowKind::Media, title, subtitle, Action::Media(action))
}

fn audio_query_output(input: &SearchInput<'_>, raw_query: &str) -> Option<SearchOutput> {
    let query = crate::audio::parse_query(raw_query)?;
    let mut rows: Vec<ResultRow> = match &query {
        AudioQuery::Invalid(message) => vec![ResultRow::new(
            "audio:invalid",
            RowKind::Audio,
            "Audio",
            message.clone(),
            Action::CompleteQuery {
                query: "volume ".to_owned(),
            },
        )],
        _ => match input.audio {
            AudioState::Unavailable(message) => {
                let title = match query {
                    AudioQuery::OutputDevices | AudioQuery::InputDevices => {
                        "Audio devices unavailable"
                    }
                    _ => "Volume unavailable",
                };
                vec![ResultRow::new(
                    "audio:unavailable",
                    RowKind::Audio,
                    title,
                    audio_unavailable_subtitle(message),
                    Action::Audio(AudioAction::OpenSoundSettings),
                )]
            }
            AudioState::Unknown => vec![audio_unknown_row(&query)],
            AudioState::Ready(info) => match &query {
                AudioQuery::OutputDevices => audio_device_rows(info, AudioFlow::Output),
                AudioQuery::InputDevices => audio_device_rows(info, AudioFlow::Input),
                AudioQuery::Status => vec![audio_volume_status_row(info)],
                AudioQuery::SetVolume { percent } => {
                    vec![audio_volume_set_row(info, *percent)]
                }
                AudioQuery::AdjustVolume { delta } => {
                    vec![audio_volume_adjust_row(info, *delta)]
                }
                AudioQuery::SetMute { muted } => vec![audio_volume_mute_row(info, *muted)],
                AudioQuery::Invalid(_) => unreachable!("invalid handled above"),
            },
        },
    };
    rows.truncate(input.max_rows);
    Some(SearchOutput {
        rows: rows
            .into_iter()
            .map(|row| row.in_section(Section::Top))
            .collect(),
        calc_error: None,
    })
}

fn audio_unavailable_subtitle(message: &str) -> String {
    let trimmed = message.trim().trim_end_matches('.');
    if trimmed.is_empty() {
        "Audio is unavailable - Enter opens Sound Settings".to_owned()
    } else {
        format!("{trimmed} - Enter opens Sound Settings")
    }
}

fn audio_adjust_title(delta: i16) -> String {
    let step = delta.unsigned_abs();
    if delta >= 0 {
        format!("Volume up {step}%")
    } else {
        format!("Volume down {step}%")
    }
}

fn audio_unknown_row(query: &AudioQuery) -> ResultRow {
    match query {
        AudioQuery::OutputDevices => ResultRow::new(
            "audio:output:refresh",
            RowKind::Audio,
            "Output devices",
            "Press Enter to refresh audio devices",
            Action::Audio(AudioAction::Refresh),
        ),
        AudioQuery::InputDevices => ResultRow::new(
            "audio:input:refresh",
            RowKind::Audio,
            "Input devices",
            "Press Enter to refresh audio devices",
            Action::Audio(AudioAction::Refresh),
        ),
        AudioQuery::Status => ResultRow::new(
            "audio:volume:status",
            RowKind::Audio,
            "Volume",
            "Current level unavailable - Enter to refresh",
            Action::Audio(AudioAction::Refresh),
        ),
        AudioQuery::SetVolume { percent } => ResultRow::new(
            format!("audio:volume:set:{percent}"),
            RowKind::Audio,
            format!("Set volume to {percent}%"),
            "Current level unavailable",
            Action::Audio(AudioAction::SetVolume { percent: *percent }),
        ),
        AudioQuery::AdjustVolume { delta } => ResultRow::new(
            format!("audio:volume:adjust:{delta}"),
            RowKind::Audio,
            audio_adjust_title(*delta),
            "Current level unavailable",
            Action::Audio(AudioAction::AdjustVolume { delta: *delta }),
        ),
        AudioQuery::SetMute { muted } => {
            let title = if *muted {
                "Mute volume"
            } else {
                "Unmute volume"
            };
            ResultRow::new(
                format!("audio:volume:mute:{muted}"),
                RowKind::Audio,
                title,
                "Current level unavailable",
                Action::Audio(AudioAction::SetMute { muted: *muted }),
            )
        }
        AudioQuery::Invalid(_) => unreachable!("invalid handled above"),
    }
}

fn audio_device_rows(info: &AudioInfo, flow: AudioFlow) -> Vec<ResultRow> {
    let devices: Vec<&AudioDevice> = info
        .devices(flow)
        .iter()
        .filter(|device| !device.id.trim().is_empty())
        .collect();
    if devices.is_empty() {
        let (title, subtitle) = match flow {
            AudioFlow::Output => ("No output devices", "No active playback devices were found"),
            AudioFlow::Input => ("No input devices", "No active recording devices were found"),
        };
        return vec![ResultRow::new(
            format!("audio:{}:none", flow.key()),
            RowKind::Audio,
            title,
            subtitle,
            Action::Audio(AudioAction::Refresh),
        )];
    }
    devices
        .into_iter()
        .map(|device| {
            let name = if device.name.trim().is_empty() {
                format!("{} device", flow.title())
            } else {
                device.name.clone()
            };
            let subtitle = if device.is_default {
                format!("Current default {}", flow.label())
            } else {
                format!("{} device", flow.title())
            };
            ResultRow::new(
                format!("audio:{}:{}", flow.key(), device.id),
                RowKind::Audio,
                name.clone(),
                subtitle,
                Action::Audio(AudioAction::SwitchDevice {
                    flow,
                    id: device.id.clone(),
                    name,
                }),
            )
        })
        .collect()
}

fn audio_volume_status_row(info: &AudioInfo) -> ResultRow {
    let output = info.default_output_name().unwrap_or("Default output");
    ResultRow::new(
        "audio:volume:status",
        RowKind::Audio,
        info.volume_title(),
        format!("{output} - Ctrl+K for controls or type volume 30"),
        Action::Audio(AudioAction::Refresh),
    )
}

fn audio_volume_set_row(info: &AudioInfo, percent: u8) -> ResultRow {
    let subtitle = if percent == info.volume {
        if info.muted {
            format!("Already at {percent}% (muted)")
        } else {
            format!("Already at {percent}%")
        }
    } else if info.muted {
        format!("Current {}% (muted)", info.volume)
    } else {
        format!("Current {}%", info.volume)
    };
    ResultRow::new(
        format!("audio:volume:set:{percent}"),
        RowKind::Audio,
        format!("Set volume to {percent}%"),
        subtitle,
        Action::Audio(AudioAction::SetVolume { percent }),
    )
}

fn audio_volume_adjust_row(info: &AudioInfo, delta: i16) -> ResultRow {
    let target = crate::audio::apply_delta(info.volume, delta);
    let current = if info.muted {
        format!("{}% (muted)", info.volume)
    } else {
        format!("{}%", info.volume)
    };
    ResultRow::new(
        format!("audio:volume:adjust:{delta}"),
        RowKind::Audio,
        audio_adjust_title(delta),
        format!("Current {current} -> {target}%"),
        Action::Audio(AudioAction::AdjustVolume { delta }),
    )
}

fn audio_volume_mute_row(info: &AudioInfo, muted: bool) -> ResultRow {
    let (title, subtitle) = if muted {
        (
            "Mute volume",
            if info.muted {
                format!("Already muted at {}%", info.volume)
            } else {
                format!("Current {}%", info.volume)
            },
        )
    } else {
        (
            "Unmute volume",
            if info.muted {
                format!("Currently muted at {}%", info.volume)
            } else {
                format!("Already on at {}%", info.volume)
            },
        )
    };
    ResultRow::new(
        format!("audio:volume:mute:{muted}"),
        RowKind::Audio,
        title,
        subtitle,
        Action::Audio(AudioAction::SetMute { muted }),
    )
}

fn timer_query_output(input: &SearchInput<'_>, raw_query: &str) -> Option<SearchOutput> {
    let query = crate::timers::parse_query(raw_query)?;
    let mut rows = Vec::new();
    match query {
        TimerQuery::Timer {
            duration_secs,
            label,
        } => {
            let subtitle = if label.is_empty() {
                "Countdown".to_owned()
            } else {
                format!("Countdown - {label}")
            };
            rows.push(
                ResultRow::new(
                    format!("timer:new:{duration_secs}:{label}"),
                    RowKind::Timer,
                    format!(
                        "Start timer - {}",
                        crate::timers::format_countdown(duration_secs)
                    ),
                    subtitle,
                    Action::Timer(TimerAction::Start {
                        duration_secs,
                        label,
                    }),
                )
                .in_section(Section::Top),
            );
            rows.extend(active_timer_rows(input));
        }
        TimerQuery::Pomodoro {
            focus_secs,
            break_secs,
        } => {
            rows.push(
                ResultRow::new(
                    format!("timer:new:pomodoro:{focus_secs}:{break_secs}"),
                    RowKind::Timer,
                    format!(
                        "Start Pomodoro - {} / {}",
                        crate::timers::format_countdown(focus_secs),
                        crate::timers::format_countdown(break_secs)
                    ),
                    format!("Focus {}m, break {}m", focus_secs / 60, break_secs / 60),
                    Action::Timer(TimerAction::StartPomodoro {
                        focus_secs,
                        break_secs,
                    }),
                )
                .in_section(Section::Top),
            );
            rows.extend(active_timer_rows(input));
        }
        TimerQuery::Stopwatch => {
            if input.timers.stopwatch.is_active() {
                rows.push(stopwatch_row(&input.timers.stopwatch).in_section(Section::Top));
            } else {
                rows.push(
                    ResultRow::new(
                        "timer:new:stopwatch",
                        RowKind::Timer,
                        "Start stopwatch",
                        "Stopwatch - count elapsed time",
                        Action::Timer(TimerAction::StartStopwatch),
                    )
                    .in_section(Section::Top),
                );
            }
        }
        TimerQuery::List => {
            rows = active_timer_rows(input);
            if rows.is_empty() {
                rows.push(
                    ResultRow::new(
                        "timer:help",
                        RowKind::Timer,
                        "Set a timer",
                        "Type timer 15m tea, stopwatch, or pomodoro",
                        Action::CompleteQuery {
                            query: "timer ".to_owned(),
                        },
                    )
                    .in_section(Section::Top),
                );
            }
        }
        TimerQuery::Invalid(message) => {
            rows.push(
                ResultRow::new(
                    "timer:invalid",
                    RowKind::Timer,
                    "Timer",
                    message,
                    Action::CompleteQuery {
                        query: "timer ".to_owned(),
                    },
                )
                .in_section(Section::Top),
            );
        }
    }
    rows.truncate(input.max_rows);
    Some(SearchOutput {
        rows,
        calc_error: None,
    })
}

fn eval_row(eval: crate::eval::EvaluationResult) -> ResultRow {
    let id = eval.id.clone();
    let title = eval.formatted_output.clone();
    let subtitle = eval.normalized_expression.clone();
    let expr = eval.raw_input.clone();
    let value = eval.copy_value.clone();
    ResultRow::new(
        id,
        RowKind::Calculator,
        title,
        subtitle,
        Action::CopyCalculator {
            expression: expr,
            value,
        },
    )
    .in_section(Section::Top)
    .with_eval(eval)
}

fn history_row(entry: &crate::eval::EvalHistoryEntry) -> ResultRow {
    let eval = crate::eval::EvaluationResult::new(
        entry.module,
        entry.raw_input.clone(),
        entry.normalized_expression.clone(),
        entry.formatted_output.clone(),
        entry.copy_value.clone(),
        None,
        Vec::new(),
    );
    eval_row(eval)
}

fn app_row(app: &AppEntry, recent: bool) -> ResultRow {
    let subtitle = if recent {
        "Recently used".to_owned()
    } else {
        String::new()
    };
    ResultRow::new(
        app.id.clone(),
        RowKind::App,
        app.name.clone(),
        subtitle,
        Action::Launch {
            name: app.name.clone(),
            target: app.launch_target(),
        },
    )
    .with_app(Some(app.name.clone()))
}

fn script_pattern_for(command: &CommandEntry) -> Option<crate::quicklink::Pattern> {
    let LaunchTarget::Script {
        pattern: Some(raw), ..
    } = &command.target
    else {
        return None;
    };
    crate::quicklink::parse_pattern(raw)
        .ok()
        .filter(crate::quicklink::Pattern::has_arguments)
}

fn script_command_row(
    command: &CommandEntry,
    pattern: &crate::quicklink::Pattern,
    input: &crate::quicklink::ParsedInput,
) -> ResultRow {
    let values = input.values.as_slice();
    let target = match &command.target {
        LaunchTarget::Script {
            program,
            args,
            cwd,
            output,
            pattern: configured,
        } => {
            let args = args
                .iter()
                .map(|arg| {
                    crate::quicklink::expand_template(arg, |name| {
                        let index = pattern.placeholders.iter().position(|p| p == name)?;
                        Some(values.get(index).cloned().unwrap_or_default())
                    })
                    .unwrap_or_else(|_| arg.clone())
                })
                .collect();
            LaunchTarget::Script {
                program: program.clone(),
                args,
                cwd: cwd.clone(),
                output: *output,
                pattern: configured.clone(),
            }
        }
        other => other.clone(),
    };
    let subtitle = if input.is_complete() {
        input.values.join(" ")
    } else {
        command.subtitle.clone()
    };
    ResultRow::new(
        command.id.clone(),
        RowKind::Command,
        command.name.clone(),
        subtitle,
        Action::Launch {
            name: command.name.clone(),
            target,
        },
    )
}

fn command_row(command: &CommandEntry, recent: bool) -> ResultRow {
    let subtitle = if recent {
        "Recently used".to_owned()
    } else {
        command.subtitle.clone()
    };
    ResultRow::new(
        command.id.clone(),
        RowKind::Command,
        command.name.clone(),
        subtitle,
        Action::Launch {
            name: command.name.clone(),
            target: command.target.clone(),
        },
    )
}

fn snippet_row(snippet: &crate::model::SnippetEntry, recent: bool) -> ResultRow {
    let subtitle = if recent {
        "Recently used".to_owned()
    } else {
        snippet
            .text
            .lines()
            .next()
            .unwrap_or("")
            .chars()
            .take(60)
            .collect()
    };
    ResultRow::new(
        snippet.id.clone(),
        RowKind::Snippet,
        snippet.name.clone(),
        subtitle,
        Action::PasteSnippet {
            id: snippet.id.clone(),
            name: snippet.name.clone(),
            text: snippet.text.clone(),
        },
    )
    .with_detail(Some(snippet.text.clone()))
}

fn quicklink_match(
    command: &CommandEntry,
    link: &crate::model::Quicklink,
    needle: &str,
    raw_query: &str,
    input: &SearchInput<'_>,
    matcher: &mut Matcher,
) -> Option<f32> {
    let keyword = link
        .pattern
        .split_whitespace()
        .next()
        .unwrap_or(&link.pattern);
    // Prefix match on the quicklink keyword is the fast path; title/keyword fuzzy matches also work.
    // The argument must come from the raw query so whitespace between keyword and args survives.
    let trimmed = raw_query.trim_start();
    let prefix_matches = trimmed.len() >= keyword.len()
        && trimmed.is_char_boundary(keyword.len())
        && trimmed[..keyword.len()].eq_ignore_ascii_case(keyword)
        && (trimmed.len() == keyword.len()
            || trimmed[keyword.len()..].starts_with(char::is_whitespace));
    if prefix_matches {
        let pattern = crate::quicklink::parse_pattern(&link.pattern).ok()?;
        crate::quicklink::parse_input_with(&pattern, raw_query)?;
        let rest = &trimmed[keyword.len()..];
        let weight = if rest.trim().is_empty() { 0.92 } else { 1.0 };
        return Some(1_200.0 * weight * input.usage.boost(&command.id, input.now));
    }
    let score = score_fields(
        &command.name,
        command.keywords.iter().map(String::as_str),
        None,
        needle,
        matcher,
    )?;
    Some(score * 0.8 * input.usage.boost(&command.id, input.now))
}

fn quicklink_row(
    command: &CommandEntry,
    link: &crate::model::Quicklink,
    query: &str,
    clipboard_text: &str,
) -> ResultRow {
    let is_local = matches!(command.target, LaunchTarget::App { .. });
    let pattern = crate::quicklink::parse_pattern(&link.pattern).ok();
    let parsed = pattern
        .as_ref()
        .and_then(|pattern| crate::quicklink::parse_input_with(pattern, query));
    let values = parsed
        .as_ref()
        .map(|input| input.values.as_slice())
        .unwrap_or(&[]);
    let mut local_error: Option<String> = None;
    let expanded = pattern.as_ref().and_then(|pattern| {
        crate::quicklink::expand_template(&link.url_template, |name| {
            let value = if name == "clipboard" {
                clipboard_text.to_owned()
            } else {
                let index = pattern.placeholders.iter().position(|p| p == name)?;
                values.get(index).cloned().unwrap_or_default()
            };
            if is_local {
                if let Err(err) = crate::config::validate_local_quicklink_component(&value) {
                    local_error = Some(err);
                    return None;
                }
                Some(value)
            } else {
                Some(url::encode_component(&value))
            }
        })
        .ok()
    });
    let subtitle = match (&pattern, &parsed) {
        (Some(pattern), Some(input)) if pattern.has_arguments() && input.is_complete() => {
            input.values.join(" ")
        }
        _ => link.pattern.clone(),
    };
    if is_local && expanded.is_none() {
        let keyword = link
            .pattern
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_owned();
        return ResultRow::new(
            command.id.clone(),
            RowKind::Quicklink,
            command.name.clone(),
            local_error.unwrap_or_else(|| "Enter a valid file or folder name".to_owned()),
            Action::CompleteQuery {
                query: format!("{keyword} "),
            },
        );
    }
    let expanded = expanded.unwrap_or_else(|| link.url_template.clone());
    let target = if is_local {
        LaunchTarget::App {
            path: std::path::PathBuf::from(expanded),
            args: Vec::new(),
        }
    } else {
        LaunchTarget::Url(expanded)
    };
    ResultRow::new(
        command.id.clone(),
        RowKind::Quicklink,
        command.name.clone(),
        subtitle,
        Action::Launch {
            name: command.name.clone(),
            target,
        },
    )
}

/// True when a window title already ends with the owning app's display name, so showing the
/// app again as a subtitle would be redundant.
pub fn title_ends_with_app(title: &str, app: &str) -> bool {
    let title_lower = title.trim().to_lowercase();
    let app_lower = app.trim().to_lowercase();
    if app_lower.is_empty() {
        return true;
    }
    if title_lower == app_lower {
        return true;
    }
    let is_boundary = |ch: Option<char>| ch.is_none_or(|c| !c.is_alphanumeric());
    for (pos, _) in title_lower.match_indices(&app_lower) {
        let before = title_lower[..pos].chars().last();
        let after = title_lower[pos + app_lower.len()..].chars().next();
        if is_boundary(before) && is_boundary(after) {
            return true;
        }
    }
    false
}

/// Clean inline subtitle for a window row: app label only when not redundant, plus `Minimised`.
pub fn window_subtitle(window: &WindowEntry) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if !window.app.is_empty() && !title_ends_with_app(&window.title, &window.app) {
        parts.push(&window.app);
    }
    if window.minimized {
        parts.push("Minimised");
    }
    parts.join(" · ")
}

fn window_row(window: &WindowEntry, pinned: bool) -> ResultRow {
    ResultRow::new(
        window.id(),
        RowKind::Window,
        window.title.clone(),
        window_subtitle(window),
        Action::FocusWindow {
            hwnd: window.hwnd,
            pid: window.pid,
            title: window.title.clone(),
        },
    )
    .pinned(pinned)
    .with_app(Some(window.app.clone()))
    .with_icon_key(window.icon_key.clone())
}

fn clip_row(clip: &ClipEntry, now: u64) -> ResultRow {
    let title = clip.row_title(CLIP_TITLE_CHARS);
    let age = clip.relative_time(now);
    let subtitle = match clip.kind {
        ClipKind::Text => {
            if clip.lines > 1 {
                format!("{} lines · {age}", clip.lines)
            } else {
                age
            }
        }
        ClipKind::Url => format!("URL · {age}"),
        ClipKind::Color => format!("Colour · {age}"),
        // The title already carries the dimensions for images.
        ClipKind::Image => age,
        ClipKind::Files => {
            let noun = if clip.files.len() == 1 {
                "file"
            } else {
                "files"
            };
            format!("{} {noun} · {age}", clip.files.len())
        }
    };
    ResultRow::new(
        clip.id.clone(),
        RowKind::Clipboard,
        title,
        subtitle,
        Action::PasteClipboard {
            id: clip.id.clone(),
            text: clip.text.clone(),
        },
    )
    .with_detail(Some(
        clip.preview(CLIP_PREVIEW_LINES, CLIP_PREVIEW_LINE_CHARS),
    ))
}

struct BuiltinCandidate {
    id: String,
    row: ResultRow,
    action: BuiltinAction,
    keywords: &'static [&'static str],
    alias: Option<&'static str>,
}

fn os_text(linux: &'static str, windows: &'static str) -> &'static str {
    if cfg!(target_os = "linux") {
        linux
    } else {
        windows
    }
}

fn system_builtin(
    action: SystemAction,
    subtitle: &str,
    keywords: &'static [&'static str],
) -> BuiltinCandidate {
    // Keep existing built-in IDs stable when a control's display label is localised.
    let id_source = match action {
        SystemAction::MaximizeWindow => "Window: Maximize",
        SystemAction::CenterWindow => "Window: Center",
        SystemAction::EmptyRecycleBin => "Empty Recycle Bin…",
        SystemAction::WindowsUpdate => "Windows Update",
        _ => action.title(),
    };
    let id = format!(
        "builtin:sys:{}",
        id_source
            .to_ascii_lowercase()
            .replace(|c: char| !c.is_ascii_alphanumeric(), "-")
            .trim_matches('-')
    );
    BuiltinCandidate {
        id: id.clone(),
        row: ResultRow::new(
            id,
            RowKind::Action,
            action.title(),
            subtitle,
            Action::Builtin(BuiltinAction::System(action)),
        ),
        action: BuiltinAction::System(action),
        keywords,
        alias: None,
    }
}

/// Count visible built-in system commands (excluding hidden IDs).
#[cfg(test)]
pub fn system_command_count(paused: bool, has_clips: bool, hidden: &[String]) -> usize {
    builtin_candidates(paused, has_clips)
        .iter()
        .filter(|b| !hidden.iter().any(|h| h == &b.id))
        .count()
}

struct BuiltinTables {
    unpaused_with_clips: Vec<BuiltinCandidate>,
    unpaused_without_clips: Vec<BuiltinCandidate>,
    paused_with_clips: Vec<BuiltinCandidate>,
    paused_without_clips: Vec<BuiltinCandidate>,
}

/// Built-in command rows are static strings, so build each paused/clipboard variant once and
/// hand out a shared slice instead of allocating dozens of rows on every search or frame.
fn builtin_candidates(paused: bool, has_clips: bool) -> &'static [BuiltinCandidate] {
    static TABLES: OnceLock<BuiltinTables> = OnceLock::new();
    let tables = TABLES.get_or_init(|| BuiltinTables {
        unpaused_with_clips: build_builtin_candidates(false, true),
        unpaused_without_clips: build_builtin_candidates(false, false),
        paused_with_clips: build_builtin_candidates(true, true),
        paused_without_clips: build_builtin_candidates(true, false),
    });
    match (paused, has_clips) {
        (false, true) => &tables.unpaused_with_clips,
        (false, false) => &tables.unpaused_without_clips,
        (true, true) => &tables.paused_with_clips,
        (true, false) => &tables.paused_without_clips,
    }
}

fn build_builtin_candidates(paused: bool, has_clips: bool) -> Vec<BuiltinCandidate> {
    let mut out = Vec::new();
    out.push(BuiltinCandidate {
        id: "builtin:scope-clipboard".into(),
        row: ResultRow::new(
            "builtin:scope-clipboard",
            RowKind::Action,
            "Open Clipboard History",
            "Browse, filter, and paste copied items",
            Action::Builtin(BuiltinAction::SwitchScope(Scope::Clipboard)),
        ),
        action: BuiltinAction::SwitchScope(Scope::Clipboard),
        keywords: &["clipboard", "history", "cb", "clip", "paste", "copies"],
        alias: Some("cb"),
    });
    out.push(BuiltinCandidate {
        id: "builtin:scope-windows".into(),
        row: ResultRow::new(
            "builtin:scope-windows",
            RowKind::Action,
            "Open Window Switcher",
            "Switch between open desktop windows",
            Action::Builtin(BuiltinAction::SwitchScope(Scope::Windows)),
        ),
        action: BuiltinAction::SwitchScope(Scope::Windows),
        keywords: &["windows", "switch", "win", "open"],
        alias: Some("win"),
    });
    out.extend([
        system_builtin(
            SystemAction::LockScreen,
            os_text("Lock this session", "Lock this Windows session"),
            &["lock", "screen", "win+l", "security", "system", "sys"],
        ),
        system_builtin(
            SystemAction::Sleep,
            "Put the PC to sleep",
            &["sleep", "suspend", "power", "system", "sys"],
        ),
        system_builtin(
            SystemAction::Restart,
            os_text(
                "Restart the computer (confirmation required)",
                "Restart Windows (confirmation required)",
            ),
            &["restart", "reboot", "power", "system", "sys"],
        ),
        system_builtin(
            SystemAction::ShutDown,
            os_text(
                "Shut down the computer (confirmation required)",
                "Shut down Windows (confirmation required)",
            ),
            &["shutdown", "shut", "down", "power", "off", "system", "sys"],
        ),
        system_builtin(
            SystemAction::EmptyRecycleBin,
            os_text(
                "Permanently delete items in the Bin",
                "Permanently delete items in the Recycle Bin",
            ),
            &[
                "empty",
                "empty bin",
                "empty recycle bin",
                "recycle",
                "bin",
                "trash",
                "clean",
                "system",
                "sys",
            ],
        ),
        system_builtin(
            SystemAction::ToggleDarkMode,
            os_text(
                "Switch the desktop colour scheme",
                "Switch Windows app and system theme",
            ),
            &[
                "dark",
                "light",
                "mode",
                "theme",
                "appearance",
                "system",
                "sys",
            ],
        ),
        system_builtin(
            SystemAction::ToggleMute,
            "Toggle system audio mute",
            &[
                "mute", "unmute", "audio", "sound", "volume", "system", "sys",
            ],
        ),
        system_builtin(
            SystemAction::ToggleKeepAwake,
            "Prevent sleep and display timeout until toggled off",
            &[
                "keep",
                "awake",
                "keep awake",
                "caffeine",
                "sleep",
                "prevent",
                "presentation",
                "system",
                "sys",
            ],
        ),
        system_builtin(
            SystemAction::Hibernate,
            os_text(
                "Hibernate the computer (confirmation required)",
                "Hibernate Windows (confirmation required)",
            ),
            &["hibernate", "power", "sleep", "system", "sys"],
        ),
        system_builtin(
            SystemAction::SignOut,
            os_text(
                "Sign out (confirmation required)",
                "Sign out of Windows (confirmation required)",
            ),
            &[
                "sign", "out", "sign out", "logoff", "logout", "account", "system", "sys",
            ],
        ),
        system_builtin(
            SystemAction::FlushDns,
            os_text(
                "Flush the DNS cache in the background",
                "Run ipconfig /flushdns in the background",
            ),
            &[
                "dns", "flush", "network", "cache", "ipconfig", "system", "sys",
            ],
        ),
        system_builtin(
            SystemAction::CopyLocalIp,
            "Copy your primary local IPv4 address",
            &["ip", "address", "local", "ipv4", "network", "copy", "sys"],
        ),
        system_builtin(
            SystemAction::DisplaySettings,
            os_text("Open Display Settings", "Open Windows Display Settings"),
            &[
                "display",
                "monitor",
                "resolution",
                "brightness",
                "settings",
                "sys",
            ],
        ),
        system_builtin(
            SystemAction::SoundSettings,
            os_text("Open Sound Settings", "Open Windows Sound Settings"),
            &["sound", "audio", "speaker", "microphone", "settings", "sys"],
        ),
        system_builtin(
            SystemAction::NetworkSettings,
            os_text("Open Network Settings", "Open Windows Network Settings"),
            &["network", "wifi", "ethernet", "internet", "settings", "sys"],
        ),
        system_builtin(
            SystemAction::BluetoothSettings,
            os_text("Open Bluetooth Settings", "Open Windows Bluetooth Settings"),
            &["bluetooth", "devices", "headphones", "settings", "sys"],
        ),
        system_builtin(
            SystemAction::WindowsUpdate,
            os_text("Open System Updates", "Open Windows Update"),
            &["windows", "windows update", "system updates", "sys"],
        ),
        system_builtin(
            SystemAction::SnapLeft,
            "Tile the active window to the left half",
            &[
                "snap",
                "tile",
                "left",
                "half",
                "snap left",
                "left half",
                "window",
                "manage",
                "sys",
            ],
        ),
        system_builtin(
            SystemAction::SnapRight,
            "Tile the active window to the right half",
            &[
                "snap",
                "tile",
                "right",
                "half",
                "snap right",
                "right half",
                "window",
                "manage",
                "sys",
            ],
        ),
        system_builtin(
            SystemAction::SnapTop,
            "Tile the active window to the top half",
            &[
                "snap", "tile", "top", "half", "snap top", "top half", "window", "manage", "sys",
            ],
        ),
        system_builtin(
            SystemAction::SnapBottom,
            "Tile the active window to the bottom half",
            &[
                "snap",
                "tile",
                "bottom",
                "half",
                "snap bottom",
                "bottom half",
                "window",
                "manage",
                "sys",
            ],
        ),
        system_builtin(
            SystemAction::SnapTopLeft,
            "Tile the active window to the top left quarter",
            &[
                "snap",
                "tile",
                "top",
                "left",
                "top left",
                "corner",
                "quarter",
                "snap top left",
                "top left quarter",
                "window",
                "manage",
                "sys",
            ],
        ),
        system_builtin(
            SystemAction::SnapTopRight,
            "Tile the active window to the top right quarter",
            &[
                "snap",
                "tile",
                "top",
                "right",
                "top right",
                "corner",
                "quarter",
                "snap top right",
                "top right quarter",
                "window",
                "manage",
                "sys",
            ],
        ),
        system_builtin(
            SystemAction::SnapBottomLeft,
            "Tile the active window to the bottom left quarter",
            &[
                "snap",
                "tile",
                "bottom",
                "left",
                "bottom left",
                "corner",
                "quarter",
                "snap bottom left",
                "bottom left quarter",
                "window",
                "manage",
                "sys",
            ],
        ),
        system_builtin(
            SystemAction::SnapBottomRight,
            "Tile the active window to the bottom right quarter",
            &[
                "snap",
                "tile",
                "bottom",
                "right",
                "bottom right",
                "corner",
                "quarter",
                "snap bottom right",
                "bottom right quarter",
                "window",
                "manage",
                "sys",
            ],
        ),
        system_builtin(
            SystemAction::SnapLeftThird,
            "Tile the active window to the left third",
            &[
                "snap",
                "tile",
                "left",
                "third",
                "left third",
                "snap left third",
                "window",
                "manage",
                "sys",
            ],
        ),
        system_builtin(
            SystemAction::SnapCenterThird,
            "Tile the active window to the centre third",
            &[
                "snap",
                "tile",
                "third",
                "center third",
                "centre third",
                "middle third",
                "snap center third",
                "window",
                "manage",
                "sys",
            ],
        ),
        system_builtin(
            SystemAction::SnapRightThird,
            "Tile the active window to the right third",
            &[
                "snap",
                "tile",
                "right",
                "third",
                "right third",
                "snap right third",
                "window",
                "manage",
                "sys",
            ],
        ),
        system_builtin(
            SystemAction::MaximizeWindow,
            "Maximise the active window",
            &[
                "maximize", "maximise", "full", "window", "manage", "snap", "sys",
            ],
        ),
        system_builtin(
            SystemAction::CenterWindow,
            "Centre and size the active window",
            &[
                "center", "centre", "middle", "window", "manage", "snap", "sys",
            ],
        ),
        system_builtin(
            SystemAction::ToggleAlwaysOnTop,
            "Keep the active window above other windows",
            &[
                "always",
                "on",
                "top",
                "always on top",
                "alwaysontop",
                "topmost",
                "pin",
                "float",
                "window",
                "manage",
                "sys",
            ],
        ),
        system_builtin(
            SystemAction::NextDisplay,
            "Move active window to the next monitor",
            &[
                "next", "display", "monitor", "screen", "window", "move", "sys",
            ],
        ),
        system_builtin(
            SystemAction::PreviousDisplay,
            "Move active window to the previous monitor",
            &[
                "previous", "prev", "display", "monitor", "screen", "window", "move", "sys",
            ],
        ),
    ]);
    let toggle = if paused {
        BuiltinCandidate {
            id: "builtin:toggle-clipboard".into(),
            row: ResultRow::new(
                "builtin:toggle-clipboard",
                RowKind::Action,
                "Resume clipboard history",
                "Clipboard history is paused",
                Action::Builtin(BuiltinAction::ToggleClipboard),
            ),
            action: BuiltinAction::ToggleClipboard,
            keywords: &[
                "clipboard",
                "history",
                "resume",
                "start",
                "record",
                "capture",
                "unpause",
            ],
            alias: None,
        }
    } else {
        BuiltinCandidate {
            id: "builtin:toggle-clipboard".into(),
            row: ResultRow::new(
                "builtin:toggle-clipboard",
                RowKind::Action,
                "Pause clipboard history",
                "Stop recording new clipboard text",
                Action::Builtin(BuiltinAction::ToggleClipboard),
            ),
            action: BuiltinAction::ToggleClipboard,
            keywords: &["clipboard", "history", "pause", "stop", "record", "privacy"],
            alias: None,
        }
    };
    out.push(toggle);
    out.push(BuiltinCandidate {
        id: "builtin:paste-stack-next".into(),
        row: ResultRow::new(
            "builtin:paste-stack-next",
            RowKind::Action,
            "Paste Next from Stack",
            "Paste the next stacked clip and remove it",
            Action::Builtin(BuiltinAction::PasteStackNext),
        ),
        action: BuiltinAction::PasteStackNext,
        keywords: &["paste", "stack", "queue", "next", "sequential", "clipboard"],
        alias: None,
    });
    if has_clips {
        out.push(BuiltinCandidate {
            id: "builtin:clear-clipboard".into(),
            row: ResultRow::new(
                "builtin:clear-clipboard",
                RowKind::Action,
                "Clear clipboard history…",
                "Remove all saved clipboard entries",
                Action::Builtin(BuiltinAction::ClearClipboard),
            ),
            action: BuiltinAction::ClearClipboard,
            keywords: &[
                "clipboard",
                "history",
                "clear",
                "delete",
                "wipe",
                "forget",
                "remove",
            ],
            alias: None,
        });
    }
    out.push(BuiltinCandidate {
        id: "builtin:settings".into(),
        row: ResultRow::new(
            "builtin:settings",
            RowKind::Action,
            "Settings & Diagnostics",
            "Indexes, clipboard totals, hotkey and config paths",
            Action::Builtin(BuiltinAction::OpenSettings),
        ),
        action: BuiltinAction::OpenSettings,
        keywords: &[
            "settings",
            "diagnostics",
            "stats",
            "index",
            "about",
            "preferences",
            "hidden",
            "pinned",
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:appearance".into(),
        row: ResultRow::new(
            "builtin:appearance",
            RowKind::Action,
            "Open Appearance",
            "Themes, panel opacity, font scale, and Acrylic",
            Action::Builtin(BuiltinAction::OpenAppearance),
        ),
        action: BuiltinAction::OpenAppearance,
        keywords: &[
            "appearance",
            "appearance settings",
            "appearancesettings",
            "theme",
            "themes",
            "theme settings",
            "themesettings",
            "look and feel",
            "lookandfeel",
            "customize",
            "customise",
            "style",
            "styling",
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:hotkeys".into(),
        row: ResultRow::new(
            "builtin:hotkeys",
            RowKind::Action,
            "Open Hotkeys",
            "Manage global hotkeys for Runecall, commands, quicklinks, and snippets",
            Action::Builtin(BuiltinAction::OpenHotkeys),
        ),
        action: BuiltinAction::OpenHotkeys,
        keywords: &[
            "hotkeys",
            "global hotkeys",
            "globalhotkeys",
            "keybindings",
            "key bindings",
            "bindings",
            "shortcuts",
            "keyboard shortcuts",
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:plugins".into(),
        row: ResultRow::new(
            "builtin:plugins",
            RowKind::Action,
            "Open Plugins",
            "Manage installed plugins, aliases, hotkeys, and browse the Marketplace",
            Action::Builtin(BuiltinAction::OpenPlugins),
        ),
        action: BuiltinAction::OpenPlugins,
        keywords: &[
            "plugin",
            "plugins",
            "marketplace",
            "plugin marketplace",
            "extensions",
            "plugin settings",
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:guide".into(),
        row: ResultRow::new(
            "builtin:guide",
            RowKind::Action,
            "Open Guide",
            "Keyboard shortcuts, commands, and how-to (Ctrl+/)",
            Action::Builtin(BuiltinAction::OpenGuide),
        ),
        action: BuiltinAction::OpenGuide,
        keywords: &[
            "help",
            "?",
            "guide",
            "docs",
            "documentation",
            "manual",
            "tutorial",
            "shortcuts",
            "keyboard shortcuts",
            "keyboardshortcuts",
            "how to",
            "howto",
            "how do i",
            "howdoi",
            "faq",
            "reference",
            "tips",
            "using runecall",
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:check-for-updates".into(),
        row: ResultRow::new(
            "builtin:check-for-updates",
            RowKind::Action,
            "Check for Updates",
            "Check Runecall and verified plugins for updates",
            Action::Builtin(BuiltinAction::CheckForUpdates),
        ),
        action: BuiltinAction::CheckForUpdates,
        keywords: &[
            "update",
            "updates",
            "check for updates",
            "check updates",
            "app update",
            "runecall update",
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:patch-notes".into(),
        row: ResultRow::new(
            "builtin:patch-notes",
            RowKind::Action,
            "Open Patch Notes",
            "What's new, release notes, and recent changes",
            Action::Builtin(BuiltinAction::OpenPatchNotes),
        ),
        action: BuiltinAction::OpenPatchNotes,
        keywords: &[
            "patch notes",
            "patchnotes",
            "what's new",
            "whats new",
            "whatsnew",
            "what is new",
            "changelog",
            "release notes",
            "releasenotes",
            "what's changed",
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:notes".into(),
        row: ResultRow::new(
            "builtin:notes",
            RowKind::Action,
            "Open Notes",
            "Read-only notes saved as files in the notes folder",
            Action::Builtin(BuiltinAction::OpenNotes),
        ),
        action: BuiltinAction::OpenNotes,
        keywords: &[
            "note",
            "notes",
            "scratchpad",
            "notepad",
            "memo",
            "text",
            "write",
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:public-ip".into(),
        row: ResultRow::new(
            "builtin:public-ip",
            RowKind::Action,
            "My IP",
            "Look up your public IP address (also public ip)",
            Action::Builtin(BuiltinAction::PublicIp),
        ),
        action: BuiltinAction::PublicIp,
        keywords: &[
            "my ip",
            "public ip",
            "what is my ip",
            "my public ip",
            "ip address",
            "external ip",
            "internet",
            "network",
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:timer".into(),
        row: ResultRow::new(
            "builtin:timer",
            RowKind::Action,
            "Timer",
            "Start a countdown - type timer 15m tea",
            Action::Builtin(BuiltinAction::Timer),
        ),
        action: BuiltinAction::Timer,
        keywords: &["timer", "countdown", "alarm", "minutes", "hours"],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:stopwatch".into(),
        row: ResultRow::new(
            "builtin:stopwatch",
            RowKind::Action,
            "Stopwatch",
            "Start counting elapsed time",
            Action::Builtin(BuiltinAction::Stopwatch),
        ),
        action: BuiltinAction::Stopwatch,
        keywords: &["stopwatch", "stop watch", "elapsed", "timer"],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:pomodoro".into(),
        row: ResultRow::new(
            "builtin:pomodoro",
            RowKind::Action,
            "Pomodoro",
            "Start a 25 minute focus / 5 minute break cycle",
            Action::Builtin(BuiltinAction::Pomodoro),
        ),
        action: BuiltinAction::Pomodoro,
        keywords: &["pomodoro", "focus", "break", "timer", "tomato"],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:brightness".into(),
        row: ResultRow::new(
            "builtin:brightness",
            RowKind::Action,
            "Brightness",
            "Adjust the current display - type brightness 50, brightness up, or down",
            Action::Builtin(BuiltinAction::Brightness),
        ),
        action: BuiltinAction::Brightness,
        keywords: &[
            "brightness",
            "bright",
            "screen",
            "display",
            "monitor",
            "dim",
            "backlight",
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:audio-outputs".into(),
        row: ResultRow::new(
            "builtin:audio-outputs",
            RowKind::Action,
            "Output Devices",
            "List active speakers and headphones and switch the default output",
            Action::Builtin(BuiltinAction::AudioOutputs),
        ),
        action: BuiltinAction::AudioOutputs,
        keywords: &[
            "output devices",
            "output device",
            "outputs",
            "output",
            "speakers",
            "headphones",
            "playback",
            "audio",
            "sound",
            "default output",
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:audio-inputs".into(),
        row: ResultRow::new(
            "builtin:audio-inputs",
            RowKind::Action,
            "Input Devices",
            "List microphones and recording inputs and switch the default input",
            Action::Builtin(BuiltinAction::AudioInputs),
        ),
        action: BuiltinAction::AudioInputs,
        keywords: &[
            "input devices",
            "input device",
            "inputs",
            "input",
            "microphone",
            "microphones",
            "mic",
            "recording",
            "audio",
            "sound",
            "default input",
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:volume".into(),
        row: ResultRow::new(
            "builtin:volume",
            RowKind::Action,
            "Volume",
            "Check or set output volume - type volume 30, up, down, mute",
            Action::Builtin(BuiltinAction::Volume),
        ),
        action: BuiltinAction::Volume,
        keywords: &[
            "volume", "sound", "audio", "mute", "unmute", "speaker", "speakers", "louder",
            "quieter",
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:now-playing".into(),
        row: ResultRow::new(
            "builtin:now-playing",
            RowKind::Action,
            "Now Playing",
            "Show the current track and playback controls",
            Action::Builtin(BuiltinAction::NowPlaying),
        ),
        action: BuiltinAction::NowPlaying,
        keywords: &[
            "now playing",
            "nowplaying",
            "what's playing",
            "whats playing",
            "media",
            "current track",
            "song",
            "music",
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:media-play-pause".into(),
        row: ResultRow::new(
            "builtin:media-play-pause",
            RowKind::Action,
            "Play/Pause",
            "Toggle playback in the active media app",
            Action::Builtin(BuiltinAction::MediaPlayPause),
        ),
        action: BuiltinAction::MediaPlayPause,
        keywords: &[
            "play pause",
            "play/pause",
            "toggle",
            "media",
            "music",
            "pause",
            "play",
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:media-next".into(),
        row: ResultRow::new(
            "builtin:media-next",
            RowKind::Action,
            "Next Track",
            "Skip to the next track",
            Action::Builtin(BuiltinAction::MediaNext),
        ),
        action: BuiltinAction::MediaNext,
        keywords: &["next track", "next", "skip", "forward", "media", "music"],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:media-previous".into(),
        row: ResultRow::new(
            "builtin:media-previous",
            RowKind::Action,
            "Previous Track",
            "Go back to the previous track",
            Action::Builtin(BuiltinAction::MediaPrevious),
        ),
        action: BuiltinAction::MediaPrevious,
        keywords: &[
            "previous track",
            "previous",
            "prev",
            "skip back",
            "media",
            "music",
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:screen-ocr".into(),
        row: ResultRow::new(
            "builtin:screen-ocr",
            RowKind::Action,
            "Text from Screen",
            "Select a region on screen and copy its text",
            Action::Builtin(BuiltinAction::ScreenOcr),
        ),
        action: BuiltinAction::ScreenOcr,
        keywords: crate::screen_ocr::KEYWORDS,
        alias: Some("TXT"),
    });
    out.push(BuiltinCandidate {
        id: "builtin:color-picker".into(),
        row: ResultRow::new(
            "builtin:color-picker",
            RowKind::Action,
            "Pick Colour",
            "Eyedropper - pick a pixel from anywhere on the screen and open it as a colour card",
            Action::Builtin(BuiltinAction::ColorPicker),
        ),
        action: BuiltinAction::ColorPicker,
        keywords: &[
            "eyedropper",
            "pick a color",
            "pick a colour",
            "pick color",
            "pick colour",
            "color picker",
            "colour picker",
            "color pick",
            "colour pick",
            "eyedrop",
            "screen color",
            "screen colour",
        ],
        alias: Some("PICK"),
    });
    out.push(BuiltinCandidate {
        id: "builtin:color-palette".into(),
        row: ResultRow::new(
            "builtin:color-palette",
            RowKind::Action,
            "All Colours",
            "Browse every CSS named colour with swatches and hex codes",
            Action::Builtin(BuiltinAction::ColorPalette),
        ),
        action: BuiltinAction::ColorPalette,
        keywords: &[
            "show colours",
            "show colors",
            "all colours",
            "all colors",
            "colours",
            "colors",
            "colour list",
            "color list",
            "colour palette",
            "color palette",
            "css colours",
            "css colors",
            "colour names",
            "color names",
            "list colours",
            "list colors",
            "colour chart",
            "color chart",
            "palette",
        ],
        alias: Some("COL"),
    });
    out.push(BuiltinCandidate {
        id: "builtin:open-commands".into(),
        row: ResultRow::new(
            "builtin:open-commands",
            RowKind::Action,
            "Open commands.toml",
            "Add apps, scripts, quicklinks, and snippets",
            Action::Builtin(BuiltinAction::OpenCommands),
        ),
        action: BuiltinAction::OpenCommands,
        keywords: &[
            "commands",
            "config",
            "configure",
            "scripts",
            "urls",
            "edit",
            "apps",
            "toml",
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:open-config-folder".into(),
        row: ResultRow::new(
            "builtin:open-config-folder",
            RowKind::Action,
            "Open config folder",
            "Show Runecall settings and commands",
            Action::Builtin(BuiltinAction::OpenConfigFolder),
        ),
        action: BuiltinAction::OpenConfigFolder,
        keywords: &[
            "config", "folder", "settings", "data", "location", "explorer",
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:reload".into(),
        row: ResultRow::new(
            "builtin:reload",
            RowKind::Action,
            "Reload commands & apps",
            os_text(
                "Rescan installed apps and commands.toml",
                "Rescan Start Menu shortcuts and commands.toml",
            ),
            Action::Builtin(BuiltinAction::ReloadCatalog),
        ),
        action: BuiltinAction::ReloadCatalog,
        keywords: &[
            "reload",
            "refresh",
            "rescan",
            "apps",
            "commands",
            "index",
            "start menu",
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:quit".into(),
        row: ResultRow::new(
            "builtin:quit",
            RowKind::Action,
            "Quit Runecall",
            "Stop the overlay, clipboard watcher, and tray icon",
            Action::Builtin(BuiltinAction::Quit),
        ),
        action: BuiltinAction::Quit,
        keywords: &["quit", "exit", "close", "stop", "shutdown"],
        alias: None,
    });
    out
}

fn fuzzy_score(text: &str, needle: &str, matcher: &mut Matcher) -> Option<u32> {
    if needle.is_empty() {
        return Some(0);
    }
    matcher.fuzzy_match(text, needle)
}

/// Score a candidate across title, keyword list, and optional secondary text.
fn score_fields<'a>(
    title: &str,
    keywords: impl IntoIterator<Item = &'a str>,
    subtitle: Option<&str>,
    needle: &str,
    matcher: &mut Matcher,
) -> Option<f32> {
    let mut best: Option<f32> = None;
    if let Some(score) = fuzzy_score(title, needle, matcher) {
        let mut score = score as f32;
        if !needle.is_empty() && !title.is_empty() {
            if title.eq_ignore_ascii_case(needle) {
                score *= 1.08;
            } else if let Some(prefix) = title.get(..needle.len())
                && prefix.eq_ignore_ascii_case(needle)
            {
                score *= 1.04;
            }
        }
        best = Some(score);
    }
    for keyword in keywords {
        if let Some(score) = fuzzy_score(keyword, needle, matcher) {
            let weighted = score as f32 * 0.82;
            best = Some(best.map_or(weighted, |b| b.max(weighted)));
        }
    }
    if let Some(subtitle) = subtitle
        && let Some(score) = fuzzy_score(subtitle, needle, matcher)
    {
        let weighted = score as f32 * 0.45;
        best = Some(best.map_or(weighted, |b| b.max(weighted)));
    }
    best
}

fn app_match(
    app: &AppEntry,
    needle: &str,
    input: &SearchInput<'_>,
    matcher: &mut Matcher,
) -> Option<f32> {
    let score = score_fields(
        &app.name,
        app.keywords.iter().map(String::as_str),
        None,
        needle,
        matcher,
    )?;
    Some(score * input.usage.boost(&app.id, input.now))
}

fn command_match(
    command: &CommandEntry,
    needle: &str,
    input: &SearchInput<'_>,
    matcher: &mut Matcher,
) -> Option<f32> {
    // Quicklink commands are matched by their pattern/title in quicklink_match; also allow title.
    let subtitle = (!command.subtitle.is_empty()).then_some(command.subtitle.as_str());
    let score = score_fields(
        &command.name,
        command.keywords.iter().map(String::as_str),
        subtitle,
        needle,
        matcher,
    )?;
    Some(score * input.usage.boost(&command.id, input.now))
}

/// Invocation keywords for a snippet: the pattern's first token and the stored keyword.
fn snippet_keywords(snippet: &crate::model::SnippetEntry) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    if let Some(keyword) = snippet
        .pattern
        .as_deref()
        .and_then(|pattern| pattern.split_whitespace().next())
    {
        out.push(keyword);
    }
    if let Some(keyword) = snippet.keyword.as_deref()
        && !out.iter().any(|seen| seen.eq_ignore_ascii_case(keyword))
    {
        out.push(keyword);
    }
    out
}

/// Strong match when the raw query starts with a parameterised snippet's keyword (with
/// arguments following). Keyword-only snippets never match arbitrary trailing text.
fn snippet_prefix_score(snippet: &crate::model::SnippetEntry, raw_query: &str) -> Option<f32> {
    snippet.pattern.as_ref()?;
    let trimmed = raw_query.trim_start();
    for keyword in snippet_keywords(snippet) {
        let prefix_matches = trimmed.len() >= keyword.len()
            && trimmed.is_char_boundary(keyword.len())
            && trimmed[..keyword.len()].eq_ignore_ascii_case(keyword)
            && (trimmed.len() == keyword.len()
                || trimmed[keyword.len()..].starts_with(char::is_whitespace));
        if !prefix_matches {
            continue;
        }
        let rest = &trimmed[keyword.len()..];
        let weight = if rest.trim().is_empty() { 0.92 } else { 1.0 };
        return Some(1_200.0 * weight);
    }
    None
}

fn snippet_match(
    snippet: &crate::model::SnippetEntry,
    needle: &str,
    matcher: &mut Matcher,
) -> Option<f32> {
    let collapsed: String = snippet
        .text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let body: String = collapsed.chars().take(180).collect();
    let mut score = score_fields(
        &snippet.name,
        std::iter::empty::<&str>(),
        Some(&body),
        needle,
        matcher,
    );
    for keyword in snippet_keywords(snippet) {
        if let Some(s) = fuzzy_score(keyword, needle, matcher) {
            let weighted = s as f32;
            score = Some(score.map_or(weighted, |b| b.max(weighted)));
        }
    }
    score
}

fn window_match(window: &WindowEntry, needle: &str, matcher: &mut Matcher) -> Option<f32> {
    let app = (!window.app.is_empty()).then_some(window.app.as_str());
    score_fields(
        &window.title,
        std::iter::empty::<&str>(),
        app,
        needle,
        matcher,
    )
}

fn clip_match(clip: &ClipEntry, needle: &str, matcher: &mut Matcher) -> Option<f32> {
    let collapsed = clip.collapsed(CLIP_TITLE_CHARS);
    let title_score = fuzzy_score(&collapsed, needle, matcher);
    let searchable = if clip.kind == ClipKind::Image {
        clip.ocr_text.as_deref().unwrap_or("")
    } else {
        clip.text.as_str()
    };
    let full_score = if searchable.trim().is_empty() {
        None
    } else {
        let prefix_end = searchable
            .char_indices()
            .nth(MAX_SEARCH_CHARS)
            .map_or(searchable.len(), |(index, _)| index);
        fuzzy_score(&searchable[..prefix_end], needle, matcher)
    };
    let mut best: Option<f32> = None;
    if let Some(score) = title_score {
        best = Some(score as f32);
    }
    if let Some(score) = full_score {
        let weighted = score as f32 * 0.8;
        best = Some(best.map_or(weighted, |b| b.max(weighted)));
    }
    best
}

fn builtin_match(builtin: &BuiltinCandidate, needle: &str, matcher: &mut Matcher) -> Option<f32> {
    if builtin.action == BuiltinAction::CheckForUpdates {
        // Update discovery is intentionally prefix-based. Generic subsequence matching made
        // unrelated queries such as `code` match "Check for Updates" through scattered letters.
        let needle = needle.to_ascii_lowercase();
        let query_len = needle.chars().count();
        if query_len < 3 {
            return None;
        }
        return builtin
            .keywords
            .iter()
            .filter_map(|keyword| {
                let keyword = compact_query(keyword).to_ascii_lowercase();
                keyword
                    .starts_with(&needle)
                    .then_some(900.0 + query_len as f32)
            })
            .max_by(|a, b| a.total_cmp(b));
    }
    let score = score_fields(
        &builtin.row.title,
        builtin.keywords.iter().copied(),
        None,
        needle,
        matcher,
    )?;
    let exact_keyword = builtin
        .keywords
        .iter()
        .any(|keyword| keyword.eq_ignore_ascii_case(needle));
    Some(if exact_keyword {
        score.max(1_000.0)
    } else {
        score
    })
}

/// Fuzzy match indices mapped to valid UTF-8 byte spans. Spans are widened to whole extended
/// grapheme clusters so combining marks and emoji are never partially highlighted.
fn highlight_spans(text: &str, needle: &str, matcher: &mut Matcher) -> Vec<(usize, usize)> {
    if needle.is_empty() || text.is_empty() || text.len() > 4096 {
        return Vec::new();
    }
    let mut indices: Vec<u32> = Vec::new();
    if !matcher.fuzzy_indices(text, needle, &mut indices) {
        return Vec::new();
    }
    indices.sort_unstable();
    indices.dedup();

    let char_offsets: Vec<usize> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(text.len()))
        .collect();
    let char_count = char_offsets.len() - 1;
    let graphemes: Vec<(usize, usize)> = text
        .grapheme_indices(true)
        .map(|(start, g)| (start, start + g.len()))
        .collect();
    let widen = |start: usize, end: usize| -> (usize, usize) {
        let g_start = graphemes
            .iter()
            .find(|(s, e)| *s <= start && start < *e)
            .map(|(s, _)| *s)
            .unwrap_or(start);
        let g_end = graphemes
            .iter()
            .find(|(s, e)| *s < end && end <= *e)
            .map(|(_, e)| *e)
            .unwrap_or(end);
        (g_start, g_end)
    };

    let mut spans: Vec<(usize, usize)> = Vec::new();
    for index in indices {
        let index = index as usize;
        if index >= char_count {
            continue;
        }
        let (start, end) = widen(char_offsets[index], char_offsets[index + 1]);
        if let Some(last) = spans.last_mut()
            && last.1 >= start
        {
            last.1 = last.1.max(end);
        } else {
            spans.push((start, end));
        }
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eval::color::parse_hex_color;
    use crate::model::{LocalPrefs, Settings};
    use crate::usage::Usage;

    const NOW: u64 = 1_800_000_000;

    fn app(name: &str) -> AppEntry {
        AppEntry::shortcut(
            format!("app:{}", name.to_lowercase().replace(' ', "-")),
            name.to_owned(),
            format!("C:/Start Menu/{name}.lnk").into(),
            vec![],
        )
    }

    fn noisy_app(name: &str) -> AppEntry {
        let mut app = app(name);
        app.tier = AppTier::Noise;
        app
    }

    fn tool_app(name: &str) -> AppEntry {
        let mut app = app(name);
        app.tier = AppTier::Tool;
        app
    }

    fn command(
        name: &str,
        subtitle: &str,
        keywords: &[&str],
        target: LaunchTarget,
    ) -> CommandEntry {
        CommandEntry {
            id: format!("cmd:{}", name.to_lowercase().replace(' ', "-")),
            name: name.to_owned(),
            subtitle: subtitle.to_owned(),
            keywords: keywords.iter().map(|s| (*s).to_owned()).collect(),
            target,
            quicklink: None,
            hotkey: String::new(),
        }
    }

    fn clip(id: &str, text: &str, ago_secs: u64) -> ClipEntry {
        ClipEntry::from_text(id.to_owned(), text.to_owned(), NOW - ago_secs)
    }

    fn window(hwnd: isize, title: &str, app: &str) -> WindowEntry {
        WindowEntry {
            hwnd,
            title: title.to_owned(),
            app: app.to_owned(),
            pid: hwnd as u32,
            minimized: false,
            icon_key: None,
        }
    }

    fn catalog() -> Catalog {
        Catalog {
            apps: vec![
                app("Visual Studio Code"),
                app("Microsoft Edge"),
                app("Calculator"),
                app("Terminal"),
                noisy_app("Uninstall Tool"),
                noisy_app("Calculator Help"),
            ],
            commands: vec![
                command(
                    "Deploy blog",
                    "Publish and purge cache",
                    &["ship", "release"],
                    LaunchTarget::Script {
                        program: "pwsh".into(),
                        args: vec!["-File".into(), "deploy.ps1".into()],
                        cwd: None,
                        output: crate::model::ScriptOutputMode::Silent,
                        pattern: None,
                    },
                ),
                command(
                    "Open GitHub",
                    "Repositories and pull requests",
                    &["git", "web"],
                    LaunchTarget::Url("https://github.com".into()),
                ),
                command(
                    "GitHub Search",
                    "Search GitHub repositories",
                    &["gh"],
                    LaunchTarget::Url("https://github.com/".into()),
                )
                .with_quicklink("gh {query}", "https://github.com/search?q={query}"),
            ],
            snippets: vec![],
            issues: vec![],
            scan_issues: vec![],
            apps_loaded: true,
        }
    }

    trait CommandExt {
        fn with_quicklink(self, pattern: &str, url: &str) -> Self;
    }
    impl CommandExt for CommandEntry {
        fn with_quicklink(mut self, pattern: &str, url: &str) -> Self {
            self.target = LaunchTarget::Url(url.to_owned());
            self.quicklink = Some(crate::model::Quicklink {
                pattern: pattern.to_owned(),
                url_template: url.to_owned(),
            });
            self
        }
    }

    fn windows() -> Vec<WindowEntry> {
        vec![
            window(101, "Runecall - Visual Studio Code", "Code"),
            window(202, "Rust Documentation - Microsoft Edge", "Edge"),
            window(303, "Windows Terminal", "WindowsTerminal"),
        ]
    }

    fn clips() -> Vec<ClipEntry> {
        vec![
            clip("clip-1", "git rebase -i HEAD~3", 30),
            clip(
                "clip-2",
                "The quick brown fox jumps over the lazy dog.\nSecond line with https://example.com",
                600,
            ),
            clip("clip-3", "cargo test --all-targets", 7_200),
            clip("clip-4", "#7c88ff", 30_000),
        ]
    }

    struct Fixture {
        catalog: Catalog,
        windows: Vec<WindowEntry>,
        clipboard: Vec<ClipEntry>,
        usage: Usage,
        paused: bool,
        pinned: Vec<String>,
        hidden: Vec<String>,
        aliases: BTreeMap<String, String>,
        clip_filter: ClipFilter,
        eval_history: Vec<crate::eval::EvalHistoryEntry>,
        currency: crate::eval::CurrencyRates,
        eval_config: crate::eval::EngineConfig,
        locale: crate::eval::LocaleFormat,
        options: SearchOptions,
        files: Vec<FileEntry>,
        timers: crate::timers::TimerState,
        notes: crate::notes::NoteStore,
        brightness: BrightnessState,
        system_status: SystemStatusInfo,
        audio: AudioState,
        media: MediaState,
        emoji_tab: crate::emoji::EmojiTab,
        emoji_category: crate::emoji::EmojiCategory,
        emoticon_category: crate::kaomoji::EmoticonCategory,
        emoji_skin_tone: u8,
        view_keywords: BTreeMap<String, String>,
        plugin_keywords: BTreeMap<String, String>,
        plugins: Vec<DiscoveredPlugin>,
        plugin_indices: HashMap<String, Vec<IndexEntry>>,
    }

    impl Default for Fixture {
        fn default() -> Self {
            Self {
                catalog: catalog(),
                windows: windows(),
                clipboard: clips(),
                usage: Usage::default(),
                paused: false,
                pinned: vec![],
                hidden: vec![],
                aliases: BTreeMap::new(),
                clip_filter: ClipFilter::All,
                eval_history: Vec::new(),
                currency: crate::eval::CurrencyRates::default(),
                eval_config: crate::eval::EngineConfig::default(),
                locale: crate::eval::LocaleFormat::for_tag("en-US"),
                options: SearchOptions::default(),
                files: vec![],
                timers: crate::timers::TimerState::default(),
                notes: crate::notes::NoteStore::default(),
                brightness: BrightnessState::Supported(crate::brightness::BrightnessInfo {
                    percent: 60,
                    min: 0,
                    max: 100,
                }),
                system_status: crate::system_status::sample(),
                audio: AudioState::Ready(AudioInfo {
                    outputs: vec![
                        AudioDevice {
                            id: "out:speakers".into(),
                            name: "Speakers".into(),
                            is_default: true,
                        },
                        AudioDevice {
                            id: "out:headphones".into(),
                            name: "Headphones".into(),
                            is_default: false,
                        },
                    ],
                    inputs: vec![AudioDevice {
                        id: "in:microphone".into(),
                        name: "Microphone".into(),
                        is_default: true,
                    }],
                    volume: 60,
                    muted: false,
                }),
                media: MediaState::Ready(crate::media::MediaInfo {
                    title: "Midnight City".into(),
                    artist: "M83".into(),
                    album: "Hurry Up, We're Dreaming".into(),
                    app: "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".into(),
                    playback: crate::media::MediaPlayback::Playing,
                }),
                emoji_tab: crate::emoji::EmojiTab::Emoji,
                emoji_category: crate::emoji::EmojiCategory::All,
                emoticon_category: crate::kaomoji::EmoticonCategory::All,
                emoji_skin_tone: 0,
                view_keywords: BTreeMap::new(),
                plugin_keywords: BTreeMap::new(),
                plugins: Vec::new(),
                plugin_indices: HashMap::new(),
            }
        }
    }

    impl Fixture {
        fn run(&self, query: &str, scope: Scope) -> SearchOutput {
            self.run_with_max(query, scope, MAX_ROWS)
        }

        fn input<'a>(&'a self, query: &'a str, scope: Scope, max_rows: usize) -> SearchInput<'a> {
            SearchInput {
                query,
                scope,
                cancel: None,
                catalog: &self.catalog,
                windows: &self.windows,
                clipboard: &self.clipboard,
                usage: &self.usage,
                paused: self.paused,
                now: NOW,
                max_rows,
                pinned: &self.pinned,
                hidden: &self.hidden,
                aliases: &self.aliases,
                clip_filter: self.clip_filter,
                eval_history: &self.eval_history,
                currency: &self.currency,
                eval_config: &self.eval_config,
                locale: &self.locale,
                live_eval: None,
                options: &self.options,
                files: &self.files,
                timers: &self.timers,
                notes: &self.notes,
                brightness: &self.brightness,
                system_status: &self.system_status,
                audio: &self.audio,
                media: &self.media,
                paste_stack: &[],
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

        fn run_with_max(&self, query: &str, scope: Scope, max_rows: usize) -> SearchOutput {
            search(&self.input(query, scope, max_rows))
        }
    }

    #[test]
    fn fuzzy_search_ranks_apps_and_commands() {
        let f = Fixture::default();
        let out = f.run("code", Scope::All);
        assert_eq!(out.rows[0].title, "Visual Studio Code");
        assert_eq!(out.rows[0].kind, RowKind::App);
        assert!(!out.rows[0].spans.is_empty());
        let title = &out.rows[0].title;
        for &(start, end) in &out.rows[0].spans {
            assert!(title.is_char_boundary(start) && title.is_char_boundary(end));
            assert!(start < end);
        }

        let out = f.run("ship", Scope::All);
        assert_eq!(out.rows[0].title, "Deploy blog");
        assert_eq!(out.rows[0].subtitle, "Publish and purge cache");

        let out = f.run("visual code", Scope::All);
        assert_eq!(out.rows[0].title, "Visual Studio Code");
    }

    #[test]
    fn frecency_and_pins_reorder_matches_but_never_invent_them() {
        let mut f = Fixture::default();
        for _ in 0..20 {
            f.usage.record("app:terminal", NOW);
        }
        let out = f.run("code", Scope::All);
        assert!(out.rows.iter().all(|r| r.title != "Terminal"));
        for _ in 0..20 {
            f.usage.record("app:calculator", NOW);
        }
        let out = f.run("calc", Scope::All);
        assert_eq!(out.rows[0].title, "Calculator");

        // Pinned match moves into the Pinned section.
        f.pinned = vec!["app:microsoft-edge".into()];
        let out = f.run("e", Scope::All);
        let edge = out
            .rows
            .iter()
            .find(|r| r.title == "Microsoft Edge")
            .unwrap();
        assert!(edge.pinned);
        assert_eq!(edge.section, Section::Pinned);
    }

    #[test]
    fn calculator_is_inline_and_explicit_mode_is_exclusive() {
        let f = Fixture::default();
        let out = f.run("2+2", Scope::All);
        assert_eq!(out.rows[0].kind, RowKind::Calculator);
        assert_eq!(out.rows[0].title, "4");
        assert_eq!(out.rows[0].enter_hint(), "Copy");
        assert_eq!(out.rows[0].section, Section::Top);
        assert_eq!(
            out.rows
                .iter()
                .filter(|r| r.kind == RowKind::Calculator)
                .count(),
            1
        );

        let out = f.run("= sqrt(144)", Scope::All);
        assert_eq!(out.rows.len(), 1);
        assert_eq!(out.rows[0].title, "12");
        assert!(out.calc_error.is_none());

        let out = f.run("=2+", Scope::All);
        assert!(out.rows.is_empty());
        assert_eq!(out.calc_error.as_deref(), Some("Keep typing an expression"));

        let out = f.run("=1/0", Scope::All);
        assert_eq!(out.calc_error.as_deref(), Some("Division by zero"));
    }

    #[test]
    fn calculator_is_not_injected_outside_all_scope() {
        let f = Fixture::default();
        let out = f.run("2+2", Scope::Windows);
        assert!(out.rows.iter().all(|r| r.kind == RowKind::Window));
    }

    #[test]
    fn typed_urls_create_a_dynamic_row_above_ranked_matches() {
        let f = Fixture::default();
        let out = f.run("github.com/rust-lang", Scope::All);
        assert_eq!(out.rows[0].kind, RowKind::Url);
        assert_eq!(out.rows[0].section, Section::Top);
        assert_eq!(out.rows[0].title, "github.com/rust-lang");
        assert!(matches!(
            &out.rows[0].action,
            Action::Launch { target: LaunchTarget::Url(url), .. } if url == "https://github.com/rust-lang"
        ));
        let out = f.run("github.com", Scope::Windows);
        assert!(out.rows.iter().all(|r| r.kind != RowKind::Url));
    }

    #[test]
    fn scopes_filter_sources() {
        let f = Fixture::default();
        let out = f.run("", Scope::Windows);
        assert!(out.rows.iter().all(|r| r.kind == RowKind::Window));
        assert_eq!(out.rows.len(), 3);

        let out = f.run("", Scope::Clipboard);
        assert!(out.rows.iter().all(|r| r.kind == RowKind::Clipboard));
        assert_eq!(out.rows[0].title, "git rebase -i HEAD~3");
        assert!(out.rows[1].subtitle.contains("2 lines"));
        assert_eq!(out.rows[3].subtitle.split(' ').next(), Some("Colour"));

        let out = f.run("edge", Scope::Windows);
        assert_eq!(out.rows[0].kind, RowKind::Window);
        assert!(out.rows.iter().all(|r| r.kind == RowKind::Window));
        assert!(
            out.rows
                .iter()
                .any(|r| r.title.contains("Rust Documentation"))
        );

        let out = f.run("cargo", Scope::Clipboard);
        assert_eq!(out.rows[0].title, "cargo test --all-targets");
        assert_eq!(out.rows[0].spans.first().map(|s| s.0), Some(0));
    }

    #[test]
    fn sections_group_query_results_in_order() {
        let f = Fixture::default();
        let out = f.run("code", Scope::All);
        let sections: Vec<Section> = out.rows.iter().map(|r| r.section).collect();
        // Applications before Open Windows before Commands/Actions.
        let first_window = sections.iter().position(|s| *s == Section::OpenWindows);
        let first_app = sections.iter().position(|s| *s == Section::Applications);
        assert!(first_app.is_some());
        if let Some(w) = first_window {
            assert!(first_app.unwrap() < w);
        }
        // Sections are contiguous.
        let mut seen: Vec<Section> = Vec::new();
        for s in sections {
            if seen.last() != Some(&s) {
                assert!(!seen.contains(&s), "section {s:?} appears twice");
                seen.push(s);
            }
        }
    }

    #[test]
    fn clipboard_matches_body_text_and_ui_paste_verb() {
        let f = Fixture::default();
        let out = f.run("lazy dog", Scope::Clipboard);
        assert_eq!(out.rows.len(), 1);
        assert_eq!(out.rows[0].id, "clip-2");
        assert_eq!(out.rows[0].enter_hint(), "Paste");
        assert!(
            out.rows[0]
                .detail
                .as_deref()
                .unwrap()
                .contains("Second line")
        );
    }

    #[test]
    fn tool_shortcuts_stay_hidden_until_specifically_searched() {
        let mut f = Fixture::default();
        f.catalog.apps.extend([
            app("HWiNFO 64"),
            app("Node.js"),
            app("PowerShell 7 (x64)"),
            app("Zen"),
            tool_app("ODBC Data Sources (64-bit)"),
            tool_app("x64 Native Tools Command Prompt for VS"),
            tool_app("Node.js command prompt"),
            tool_app("Windows PowerShell ISE 5.1"),
            tool_app("Zen Private Browsing"),
        ]);

        // Idle hides all tools.
        let idle = f.run("", Scope::All);
        assert!(idle.rows.iter().all(|r| !r.title.contains("ODBC")));
        assert!(idle.rows.iter().all(|r| !r.title.contains("Native Tools")));
        assert!(
            idle.rows
                .iter()
                .all(|r| !r.title.contains("Private Browsing"))
        );

        // Broad query "64" shows genuine apps only.
        let q64 = f.run("64", Scope::All);
        let titles64: Vec<&str> = q64.rows.iter().map(|r| r.title.as_str()).collect();
        assert!(titles64.contains(&"HWiNFO 64"));
        assert!(titles64.contains(&"PowerShell 7 (x64)"));
        assert!(!titles64.contains(&"ODBC Data Sources (64-bit)"));
        assert!(!titles64.contains(&"x64 Native Tools Command Prompt for VS"));

        // "vs" hides VS developer command prompt.
        let qvs = f.run("vs", Scope::All);
        assert!(
            qvs.rows
                .iter()
                .all(|r| !r.title.contains("Command Prompt for VS"))
        );

        // Single-word matches that already match a genuine app hide sibling tool wrappers.
        let qnode = f.run("node", Scope::All);
        assert!(qnode.rows.iter().any(|r| r.title == "Node.js"));
        assert!(
            qnode
                .rows
                .iter()
                .all(|r| r.title != "Node.js command prompt")
        );
        let qps = f.run("powershell", Scope::All);
        assert!(qps.rows.iter().any(|r| r.title == "PowerShell 7 (x64)"));
        assert!(
            qps.rows
                .iter()
                .all(|r| r.title != "Windows PowerShell ISE 5.1")
        );

        // Private Browsing stays hidden on "zen" and appears on "private".
        let qzen = f.run("zen", Scope::All);
        assert!(qzen.rows.iter().any(|r| r.title == "Zen"));
        assert!(qzen.rows.iter().all(|r| r.title != "Zen Private Browsing"));
        let qpriv = f.run("private", Scope::All);
        assert!(qpriv.rows.iter().any(|r| r.title == "Zen Private Browsing"));

        // Specific single-word or multi-word tool queries reveal them.
        assert!(
            f.run("odbc", Scope::All)
                .rows
                .iter()
                .any(|r| r.title == "ODBC Data Sources (64-bit)")
        );
        assert!(
            f.run("x64 native", Scope::All)
                .rows
                .iter()
                .any(|r| r.title == "x64 Native Tools Command Prompt for VS")
        );
        assert!(
            f.run("powershell ise", Scope::All)
                .rows
                .iter()
                .any(|r| r.title == "Windows PowerShell ISE 5.1")
        );
    }

    #[test]
    fn hidden_rows_are_excluded_and_noise_is_filtered_by_default() {
        let mut f = Fixture::default();
        let idle = f.run("", Scope::All);
        assert!(idle.rows.iter().all(|r| !r.title.contains("Uninstall")));
        assert!(idle.rows.iter().all(|r| !r.title.contains("Help")));

        // Explicitly searching a noise kind reveals it.
        let noisy = f.run("uninstall", Scope::All);
        assert!(noisy.rows.iter().any(|r| r.title == "Uninstall Tool"));

        // Opting in reveals noise for ordinary queries.
        f.options.include_noise = true;
        let out = f.run("calculator", Scope::All);
        assert!(out.rows.iter().any(|r| r.title == "Calculator Help"));

        f.hidden = vec!["app:terminal".into(), "clip-3".into()];
        let out = f.run("terminal", Scope::All);
        assert!(out.rows.iter().all(|r| r.id != "app:terminal"));
        let out = f.run("", Scope::Clipboard);
        assert!(out.rows.iter().all(|r| r.id != "clip-3"));
    }

    #[test]
    fn idle_state_is_curated_without_maintenance_commands() {
        let mut f = Fixture::default();
        let idle = f.run("", Scope::All);
        assert!(idle.rows.len() >= 8);
        assert!(idle.rows.len() <= SUGGESTION_LIMIT);
        for row in &idle.rows {
            if row.id.starts_with("view:")
                || matches!(row.id.as_str(), "tool:settings" | "tool:guide")
            {
                continue;
            }
            assert!(
                !matches!(row.action.builtin(), Some(b) if b.maintenance()),
                "idle rows must not contain maintenance commands: {}",
                row.title
            );
        }
        let sections: Vec<Section> = idle.rows.iter().map(|r| r.section).collect();
        // Option 4 dashboard: Tools & Views then Commands. No Open Windows/Clipboard/app fill.
        let view_ids: Vec<&str> = idle
            .rows
            .iter()
            .filter(|r| r.id.starts_with("view:"))
            .map(|r| r.id.as_str())
            .collect();
        assert_eq!(
            view_ids,
            [
                "view:clipboard",
                "view:files",
                "view:windows",
                "view:notes",
                "view:emoji",
                "view:system",
                "view:commands"
            ]
        );
        assert!(sections.iter().all(|s| matches!(
            s,
            Section::ToolsAndViews | Section::Commands | Section::Recent | Section::Pinned
        )));
        let first_views = sections
            .iter()
            .position(|s| *s == Section::ToolsAndViews)
            .expect("views section");
        let first_command = sections
            .iter()
            .position(|s| *s == Section::Commands)
            .expect("commands section");
        assert!(first_views < first_command);
        let view_aliases: Vec<&str> = idle
            .rows
            .iter()
            .filter(|r| r.id.starts_with("view:"))
            .filter_map(|r| r.alias.as_deref())
            .collect();
        assert_eq!(view_aliases, ["cb", "f", "win", "note", "em", "sys", "cmd"]);
        let tool_ids: Vec<&str> = idle
            .rows
            .iter()
            .filter(|r| r.id.starts_with("tool:"))
            .map(|r| r.id.as_str())
            .collect();
        assert_eq!(tool_ids, ["tool:settings", "tool:guide"]);

        // Usage adds apps to Recent (capped at two), ahead of Tools & Views and Commands.
        for _ in 0..5 {
            f.usage.record("app:terminal", NOW);
        }
        f.usage.record("app:microsoft-edge", NOW);
        let idle = f.run("", Scope::All);
        assert_eq!(idle.rows[0].title, "Terminal");
        assert_eq!(idle.rows[0].section, Section::Recent);
        assert_eq!(idle.rows[1].title, "Microsoft Edge");
        assert_eq!(idle.rows[1].section, Section::Recent);
        assert_eq!(idle.rows[2].section, Section::ToolsAndViews);

        // Pinned items lead.
        f.pinned = vec!["app:calculator".into()];
        let idle = f.run("", Scope::All);
        assert_eq!(idle.rows[0].title, "Calculator");
        assert_eq!(idle.rows[0].section, Section::Pinned);
    }

    #[test]
    fn quicklinks_expand_argument_and_encode_it() {
        let f = Fixture::default();
        let out = f.run("gh rust lang", Scope::All);
        assert_eq!(out.rows[0].kind, RowKind::Quicklink);
        assert_eq!(out.rows[0].title, "GitHub Search");
        match &out.rows[0].action {
            Action::Launch {
                target: LaunchTarget::Url(url),
                ..
            } => assert_eq!(url, "https://github.com/search?q=rust%20lang"),
            other => panic!("unexpected action {other:?}"),
        }
        assert_eq!(crate::quicklink::query_rest("gh", "gh foo"), Some(" foo"));
        assert_eq!(crate::quicklink::query_rest("gh", "github"), None);
        assert_eq!(crate::quicklink::query_rest("gh", "?"), None);
        let by_title = f.run("github search", Scope::All);
        let gh_rows: Vec<_> = by_title
            .rows
            .iter()
            .filter(|r| r.title == "GitHub Search")
            .collect();
        assert_eq!(gh_rows.len(), 1, "quicklink must not emit duplicate rows");
        assert_eq!(gh_rows[0].kind, RowKind::Quicklink);
        assert!(
            !f.run("f", Scope::All).rows.is_empty(),
            "bare 'f' must not hijack Scope::All"
        );
        assert!(
            !f.run("file", Scope::All).rows.is_empty(),
            "bare 'file' must not hijack Scope::All"
        );
        let encoded = crate::quicklink::expand_template("https://x.test/?q={query}", |name| {
            (name == "query").then(|| crate::search::url::encode_component("a&b"))
        })
        .unwrap();
        assert_eq!(encoded, "https://x.test/?q=a%26b");
    }

    #[test]
    fn multi_placeholder_quicklinks_expand_each_argument() {
        let mut f = Fixture::default();
        f.catalog.commands.push(
            command(
                "GitHub Repo Search",
                "Search inside a repository",
                &["ghrepo"],
                LaunchTarget::Url("https://github.com/".into()),
            )
            .with_quicklink(
                "ghrepo {owner} {repo} {query}",
                "https://github.com/{owner}/{repo}/search?q={query}&ref=main",
            ),
        );
        let out = f.run("ghrepo rust-lang runecall find docs", Scope::All);
        assert_eq!(out.rows[0].kind, RowKind::Quicklink);
        assert_eq!(out.rows[0].title, "GitHub Repo Search");
        assert_eq!(out.rows[0].subtitle, "rust-lang runecall find docs");
        match &out.rows[0].action {
            Action::Launch {
                target: LaunchTarget::Url(url),
                ..
            } => assert_eq!(
                url,
                "https://github.com/rust-lang/runecall/search?q=find%20docs&ref=main"
            ),
            other => panic!("unexpected action {other:?}"),
        }

        let partial = f.run("ghrepo rust-lang", Scope::All);
        assert_eq!(partial.rows[0].kind, RowKind::Quicklink);
        assert_eq!(partial.rows[0].subtitle, "ghrepo {owner} {repo} {query}");
        let parsed =
            crate::quicklink::parse_input("ghrepo {owner} {repo} {query}", "ghrepo rust-lang")
                .unwrap();
        assert!(!parsed.is_complete());
        assert_eq!(parsed.missing_index(), Some(1));
    }

    #[test]
    fn script_commands_match_prefix_pattern_and_expand_args() {
        let mut f = Fixture::default();
        f.catalog.commands.push(command(
            "Deploy service",
            "Publish a service",
            &["deploy"],
            LaunchTarget::Script {
                program: "pwsh".into(),
                args: vec![
                    "-File".into(),
                    "deploy.ps1".into(),
                    "{env}".into(),
                    "{query}".into(),
                ],
                cwd: None,
                output: crate::model::ScriptOutputMode::Toast,
                pattern: Some("deploy {env} {query}".into()),
            },
        ));
        let out = f.run("deploy prod rollback now", Scope::All);
        let row = out
            .rows
            .iter()
            .find(|row| row.title == "Deploy service")
            .expect("script row");
        assert_eq!(row.kind, RowKind::Command);
        assert_eq!(row.subtitle, "prod rollback now");
        match &row.action {
            Action::Launch {
                target:
                    LaunchTarget::Script {
                        args,
                        output,
                        pattern,
                        ..
                    },
                ..
            } => {
                assert_eq!(args, &["-File", "deploy.ps1", "prod", "rollback now"]);
                assert_eq!(*output, crate::model::ScriptOutputMode::Toast);
                assert_eq!(pattern.as_deref(), Some("deploy {env} {query}"));
            }
            other => panic!("unexpected action {other:?}"),
        }

        let partial = f.run("deploy prod", Scope::All);
        let row = partial
            .rows
            .iter()
            .find(|row| row.title == "Deploy service")
            .expect("partial script row");
        assert_eq!(row.subtitle, "Publish a service");
        let parsed = crate::quicklink::parse_input("deploy {env} {query}", "deploy prod").unwrap();
        assert!(!parsed.is_complete());
        assert_eq!(parsed.missing_index(), Some(1));

        // Fuzzy title matches still surface the command when not in keyword form.
        let title = f.run("publish service", Scope::All);
        assert!(title.rows.iter().any(|row| row.title == "Deploy service"));
    }

    #[test]
    fn settings_query_puts_runecall_settings_above_settings_app() {
        let mut f = Fixture::default();
        f.catalog.apps.push(app("Settings"));
        f.catalog.apps.push(app("Settings Plus"));
        for query in ["settings", "Settings", "setting", "sett", "stgs"] {
            let out = f.run(query, Scope::All);
            assert_eq!(
                out.rows[0].id, "builtin:settings",
                "query {query:?} should put Runecall settings first"
            );
            assert_eq!(out.rows[0].section, Section::Top);
            assert!(matches!(
                out.rows[0].action,
                Action::Builtin(BuiltinAction::OpenSettings)
            ));
            assert!(
                out.rows.iter().any(|row| row.id == "app:settings"),
                "the Windows Settings app should remain available below"
            );
        }
        // Once a different application legitimately outranks Settings, do not force the
        // Runecall built-in into Top.
        let out = f.run("settings plus", Scope::All);
        assert_ne!(out.rows[0].id, "builtin:settings");
        assert_eq!(out.rows[0].id, "app:settings-plus");

        // Any app whose name contains the word Settings triggers the same promotion.
        let mut f = Fixture::default();
        f.catalog.apps.push(app("Settings Companion"));
        for query in ["setting", "sett"] {
            let out = f.run(query, Scope::All);
            assert_eq!(
                out.rows[0].id, "builtin:settings",
                "query {query:?} should promote Runecall settings for Settings Companion"
            );
            assert_eq!(out.rows[0].section, Section::Top);
            assert!(
                out.rows
                    .iter()
                    .any(|row| row.id == "app:settings-companion")
            );
        }

        // Settings can appear anywhere in the app name, such as WSL Settings or My Settings.
        for name in ["WSL Settings", "My Settings"] {
            let mut f = Fixture::default();
            f.catalog.apps.push(app(name));
            let out = f.run("setting", Scope::All);
            assert_eq!(
                out.rows[0].id, "builtin:settings",
                "{name} should trigger the promotion"
            );
            assert_eq!(out.rows[0].section, Section::Top);
            assert!(out.rows.iter().any(|row| row.title == name));
        }
    }

    #[test]
    fn maintenance_commands_are_searchable() {
        let f = Fixture::default();
        for query in ["quit", "reload", "commands.toml", "settings"] {
            let out = f.run(query, Scope::All);
            assert!(!out.rows.is_empty(), "query {query} should find a command");
        }
        let out = f.run("quit", Scope::All);
        assert_eq!(out.rows[0].title, "Quit Runecall");
        assert!(out.rows[0].action.destructive());
    }

    #[test]
    fn near_command_hints_show_almost_badge_and_keep_web_fallback() {
        let f = Fixture::default();
        let out = f.run("time in", Scope::All);
        assert_eq!(out.rows[0].id, "eval-predict:time ");
        assert_eq!(out.rows[0].section, Section::Top);
        assert!(out.rows[0].almost);
        assert!(matches!(
            &out.rows[0].action,
            Action::CompleteQuery { query } if query == "time in "
        ));
        let web_pos = out
            .rows
            .iter()
            .position(|row| matches!(row.action, Action::SearchWeb { .. }))
            .expect("web fallback should stay visible below the near command");
        assert!(web_pos > 0);
        assert_eq!(out.rows[web_pos].section, Section::Fallbacks);
        assert_eq!(out.rows[web_pos].subtitle, "Search with browser default");

        // The hint stays visible while typing an unfinished argument and preserves the typed text.
        let partial = f.run("time in mi", Scope::All);
        assert_eq!(partial.rows[0].id, "eval-predict:time ");
        assert!(partial.rows[0].almost);
        assert!(matches!(
            &partial.rows[0].action,
            Action::CompleteQuery { query } if query == "time in mi"
        ));
        assert!(
            partial
                .rows
                .iter()
                .any(|row| matches!(row.action, Action::SearchWeb { .. }))
        );
        let trailing = f.run("time in zzz ", Scope::All);
        assert_eq!(trailing.rows[0].id, "eval-predict:time ");
        assert!(matches!(
            &trailing.rows[0].action,
            Action::CompleteQuery { query } if query == "time in zzz "
        ));

        // Provisional hints sit below the strongest local result, then promote to Top Result.
        let local = Fixture {
            windows: vec![window(98765, "Time Machine - Movie", "Movie")],
            ..Default::default()
        };
        let provisional = local.run("time m", Scope::All);
        assert_eq!(provisional.rows[0].section, Section::OpenWindows);
        assert_eq!(provisional.rows[1].id, "eval-predict:time ");
        assert_eq!(provisional.rows[1].section, Section::Commands);
        assert!(provisional.rows[1].almost);
        assert!(matches!(
            &provisional.rows[1].action,
            Action::CompleteQuery { query } if query == "time m"
        ));
        assert!(
            provisional
                .rows
                .iter()
                .any(|row| matches!(row.action, Action::SearchWeb { .. }))
        );
        let promoted = local.run("time min", Scope::All);
        assert_eq!(promoted.rows[0].id, "eval-predict:time ");
        assert_eq!(promoted.rows[0].section, Section::Top);
        assert_eq!(promoted.rows[1].section, Section::OpenWindows);
        let tight = local.run_with_max("time m", Scope::All, 1);
        assert_eq!(tight.rows.len(), 1);
        assert_eq!(tight.rows[0].section, Section::OpenWindows);
        let tight_pair = local.run_with_max("time m", Scope::All, 2);
        assert_eq!(tight_pair.rows.len(), 2);
        assert_eq!(tight_pair.rows[0].section, Section::OpenWindows);
        assert_eq!(tight_pair.rows[1].id, "eval-predict:time ");

        // Other exact incomplete hints stay available once their evaluator stops erroring.
        let weather = f.run("weather in", Scope::All);
        assert_eq!(weather.rows[0].id, "eval-predict:weather ");
        assert!(weather.rows[0].almost);
        assert!(
            weather
                .rows
                .iter()
                .any(|row| matches!(row.action, Action::SearchWeb { .. }))
        );
        let json_minify = f.run("json minify", Scope::All);
        assert_eq!(json_minify.rows[0].id, "eval-predict:json minify ");
        assert!(json_minify.rows[0].almost);
        assert!(
            json_minify
                .rows
                .iter()
                .any(|row| matches!(row.action, Action::SearchWeb { .. }))
        );
        let long_exact = f.run("percentage difference between", Scope::All);
        assert_eq!(
            long_exact.rows[0].id,
            "eval-predict:percentage difference between "
        );
        assert!(long_exact.rows[0].almost);
        let verbose = f.run("what is the time in london", Scope::All);
        assert!(
            verbose
                .rows
                .iter()
                .all(|row| !row.id.starts_with("eval-predict:") && row.kind != RowKind::Calculator),
            "verbose what-is time phrase must not produce an eval hint or card"
        );

        let typo = f.run("tiem in", Scope::All);
        assert_eq!(typo.rows[0].id, "eval-predict:time ");
        assert!(typo.rows[0].almost);
        assert!(
            typo.rows
                .iter()
                .any(|row| matches!(row.action, Action::SearchWeb { .. }))
        );

        // Ordinary words do not get typo-hinted, and real candidates outrank typo suggestions.
        for query in [
            "contract", "desk", "unset", "todays", "tie in", "aq in", "url code",
        ] {
            let out = f.run(query, Scope::All);
            assert!(
                out.rows.iter().all(|row| !row.almost),
                "{query} must not produce an ALMOST typo hint"
            );
        }
        let mut app_match = Fixture::default();
        app_match.catalog.apps.push(app("Weatherly"));
        let out = app_match.run("weathr", Scope::All);
        assert!(out.rows.iter().all(|row| !row.almost));
        assert!(
            out.rows
                .iter()
                .any(|row| row.title == "Weatherly" && row.section == Section::Applications)
        );

        // A typo of a zero-arg keyword stays an ALMOST suggestion instead of becoming a full card.
        let toady = f.run("toady", Scope::All);
        assert!(toady.rows.iter().all(|row| row.kind != RowKind::Calculator));
        assert!(toady.rows.iter().any(|row| row.almost));

        let decode = f.run("base64 decode", Scope::All);
        assert_eq!(decode.rows[0].id, "eval-predict:base64 decode ");
        assert!(decode.rows[0].almost);
        assert!(
            decode
                .rows
                .iter()
                .any(|row| matches!(row.action, Action::SearchWeb { .. }))
        );

        let mut off = Fixture::default();
        off.eval_config.enable_dns = false;
        let dns = off.run("dns", Scope::All);
        assert!(
            dns.rows
                .iter()
                .all(|row| !row.id.starts_with("eval-predict:"))
        );
        assert!(
            dns.rows
                .iter()
                .any(|row| matches!(row.action, Action::SearchWeb { .. }))
        );
    }

    #[test]
    fn mid_command_incomplete_eval_hints_keep_web_fallback() {
        let f = Fixture::default();
        for (query, id, title) in [
            ("45 yen in", "eval-hint:currency", "45 yen in <currency>"),
            ("45 yen to", "eval-hint:currency", "45 yen to <currency>"),
            ("10 km to", "eval-hint:unit-target", "10 km to <unit>"),
            (
                "2 inches in px at",
                "eval-hint:unit-resolution",
                "2 inches in px at <ppi> ppi",
            ),
            (
                "2rem in px at",
                "eval-hint:unit-css-base",
                "2rem in px at <px base>",
            ),
            (
                "2rem in px at 18p",
                "eval-hint:unit-css-base",
                "2rem in px at <px base>",
            ),
            (
                "10 mm to poi at 72 ppi",
                "eval-hint:unit-resolution",
                "10 mm to poi at <ppi> ppi",
            ),
            (
                "10 km to nautical mi",
                "eval-hint:unit-target",
                "10 km to <unit>",
            ),
            ("45 yen in te", "eval-hint:currency", "45 yen in <currency>"),
            (
                "45 yen in pol",
                "eval-hint:currency",
                "45 yen in <currency>",
            ),
            (
                "#ff6363 to",
                "eval-hint:color-format",
                "#ff6363 to <format>",
            ),
            ("3pm to", "eval-hint:datetime-timezone", "3pm to <timezone>"),
            (
                "3pm to Europe/Lo",
                "eval-hint:datetime-timezone",
                "3pm to <timezone>",
            ),
            (
                "3pm to America/New",
                "eval-hint:datetime-timezone",
                "3pm to <timezone>",
            ),
            ("now to", "eval-hint:datetime-epoch", "now to <format>"),
            ("255 to", "eval-hint:math-base", "255 to <base>"),
            (
                "3.14159 to nearest",
                "eval-hint:math-rounding",
                "3.14159 to nearest <precision>",
            ),
            ("2 power", "eval-hint:math-power", "2 power <exponent>"),
            ("52% of", "eval-hint:math-percentage", "52% of <value>"),
            ("1994 to ro", "eval-hint:dev-roman", "1994 to roman"),
            ("forecast for", "eval-predict:forecast ", "forecast <city>"),
            ("weather for", "eval-predict:weather ", "weather <city>"),
            (
                "route from London",
                "eval-predict:route ",
                "route <a> to <b>",
            ),
            ("holiday in", "eval-predict:holiday ", "holiday <country>"),
        ] {
            let out = f.run(query, Scope::All);
            let pos = out
                .rows
                .iter()
                .position(|row| row.id == id)
                .unwrap_or_else(|| {
                    panic!(
                        "query {query} missing hint {id}; got {:?}",
                        out.rows
                            .iter()
                            .map(|row| row.id.as_str())
                            .collect::<Vec<_>>()
                    )
                });
            assert!(pos <= 1, "query {query} hint pos {pos}");
            let hint = &out.rows[pos];
            assert!(hint.almost, "query {query}");
            assert_eq!(
                hint.section,
                if pos == 0 {
                    Section::Top
                } else {
                    Section::Commands
                },
                "query {query}"
            );
            assert_eq!(hint.title, title, "query {query}");
            assert!(
                out.rows
                    .iter()
                    .any(|row| matches!(row.action, Action::SearchWeb { .. })),
                "query {query} should keep web fallback"
            );
        }

        let currency = f.run("45 yen in gb", Scope::All);
        assert_eq!(currency.rows[0].id, "eval-hint:currency");
        assert!(currency.rows[0].almost);
        assert!(matches!(
            &currency.rows[0].action,
            Action::CompleteQuery { query } if query == "45 yen in gb"
        ));
        assert!(
            currency
                .rows
                .iter()
                .any(|row| matches!(row.action, Action::SearchWeb { .. }))
        );

        for query in [
            "45 yen in gbp",
            "10 km to mi",
            "#ff6363 to rgb",
            "3pm to minnesota",
            "255 to hex",
            "3.14159 to nearest hundredth",
            "MCMXCIV to number",
        ] {
            let out = f.run(query, Scope::All);
            assert_eq!(out.rows[0].kind, RowKind::Calculator, "query {query}");
            assert!(!out.rows[0].almost, "query {query}");
        }
        let spaced = f.run("time  at mi", Scope::All);
        assert_eq!(spaced.rows[0].id, "eval-hint:datetime-location");
        assert!(matches!(
            &spaced.rows[0].action,
            Action::CompleteQuery { query } if query == "time  at mi"
        ));
        assert_eq!(spaced.rows[0].title, "time  at <location>");
        for query in [
            "hello in",
            "45 yen in extra words",
            "10 km to x y",
            "go to r",
            "how to ro",
            "did to n",
            "dim to n",
            "20% off sale",
            "50% of people",
            "2 power rangers",
            "2 to the power of love",
            "52% of a",
            "20% off a",
            "2 power x",
            "gold to silver",
            "red to green",
            "green to blue",
            "black to white",
            "gold to go",
            "red to london",
            "3pm to 5pm",
            "3pm to 5",
            "3pm to home",
            "3pm in home",
            "14:30 in londonn",
            "3pm to europe/lo",
            "3pm to europe/london",
            "3pm to america/new_york",
            "45 yen in london",
            "10 km to london",
            "10 km to x y",
            "2rem in px at banana",
        ] {
            let out = f.run(query, Scope::All);
            assert!(
                out.rows.iter().all(|row| !row.almost),
                "query {query} must not produce an ALMOST hint"
            );
        }
    }

    #[test]
    fn weak_matches_offer_web_and_optional_run_fallback() {
        let mut f = Fixture::default();
        let out = f.run("zzzqqq nonexistent thing", Scope::All);
        assert!(out.rows.iter().any(|r| r.section == Section::Fallbacks));
        assert!(
            out.rows
                .iter()
                .any(|r| matches!(r.action, Action::SearchWeb { .. }))
        );
        assert!(
            out.rows
                .iter()
                .all(|r| !matches!(r.action, Action::RunCommand { .. }))
        );

        f.options.run_command_fallback = true;
        let out = f.run("zzzqqq nonexistent thing", Scope::All);
        assert!(
            out.rows
                .iter()
                .any(|r| matches!(r.action, Action::RunCommand { .. }))
        );

        f.options.web_fallback = false;
        let out = f.run("zzzqqq nonexistent thing", Scope::All);
        assert!(
            out.rows
                .iter()
                .all(|r| !matches!(r.action, Action::SearchWeb { .. }))
        );
        assert!(
            out.rows
                .iter()
                .any(|r| matches!(r.action, Action::RunCommand { .. }))
        );

        f.options.run_command_fallback = false;
        let out = f.run("zzzqqq nonexistent thing", Scope::All);
        assert!(out.rows.iter().all(|r| r.section != Section::Fallbacks));
    }

    #[test]
    fn web_alias_and_always_offered_web_option() {
        let mut f = Fixture::default();
        // Bare `web ` prompts cleanly even when passive web fallback is off.
        f.options.web_fallback = false;
        let prompt = f.run("web ", Scope::All);
        assert_eq!(prompt.rows.len(), 1);
        assert_eq!(prompt.rows[0].section, Section::Top);
        assert!(matches!(
            prompt.rows[0].action,
            Action::CompleteQuery { .. }
        ));

        // Explicit `web <query>` routes directly to SearchWeb.
        for prefix in ["web ", "search ", "g "] {
            let out = f.run(&format!("{prefix}rust async"), Scope::All);
            assert_eq!(out.rows.len(), 1);
            assert_eq!(out.rows[0].section, Section::Top);
            assert_eq!(
                out.rows[0].action,
                Action::SearchWeb {
                    query: "rust async".into()
                }
            );
        }

        // Bare word without whitespace (`website`) is not hijacked.
        let bare = f.run("website", Scope::All);
        assert!(bare.rows.iter().all(|r| r.id != "web:prompt"));

        // With web_fallback on, web search appears even alongside a strong local match.
        f.options.web_fallback = true;
        let strong = f.run("note", Scope::All);
        assert!(strong.rows.iter().any(|r| r.section != Section::Fallbacks));
        assert!(strong.rows.iter().any(
            |r| matches!(r.action, Action::SearchWeb { .. }) && r.section == Section::Fallbacks
        ));
        // And when nothing matches locally, web search is the sole row with the empty-match hint.
        let none = f.run("zzzqqq nonexistent thing", Scope::All);
        assert!(matches!(
            none.rows.first().map(|r| &r.action),
            Some(Action::SearchWeb { .. })
        ));
        assert!(none.rows[0].subtitle.contains("No local matches"));

        // Direct domains open the exact site both bare and via `web <domain>`.
        for (input, expected) in [
            ("youtube.com", "https://youtube.com/"),
            ("roblox.com", "https://roblox.com/"),
            ("www.youtube.com", "https://www.youtube.com/"),
            ("web youtube.com", "https://youtube.com/"),
            ("g roblox.com", "https://roblox.com/"),
        ] {
            let out = f.run(input, Scope::All);
            assert!(
                matches!(
                    out.rows.first().map(|r| &r.action),
                    Some(Action::Launch { target: LaunchTarget::Url(url), .. }) if url == expected
                ),
                "expected {input:?} to open {expected:?}, got {:?}",
                out.rows.first().map(|r| &r.action)
            );
        }

        // Clipboard matches appear last, strictly below the web search row.
        f.clipboard
            .push(clip("clip-order-test", "zxqvcliponly phrase", 5));
        let clip_query = f.run("zxqvcliponly", Scope::All);
        let web_pos = clip_query
            .rows
            .iter()
            .position(|r| matches!(r.action, Action::SearchWeb { .. }))
            .expect("web search row should be present");
        let clip_pos = clip_query
            .rows
            .iter()
            .position(|r| r.section == Section::Clipboard)
            .expect("clipboard row should be present");
        assert!(
            web_pos < clip_pos,
            "expected web search ({web_pos}) before clipboard ({clip_pos})"
        );
        assert_eq!(
            clip_query.rows.last().map(|r| r.section),
            Some(Section::Clipboard)
        );
        assert!(section_order(Section::Fallbacks) < section_order(Section::Clipboard));
    }

    #[test]
    fn pause_action_label_tracks_state_and_explicit_search_finds_it() {
        let mut f = Fixture::default();
        let out = f.run("pause", Scope::All);
        assert_eq!(out.rows[0].title, "Pause clipboard history");
        f.paused = true;
        let out = f.run("resume", Scope::All);
        assert_eq!(out.rows[0].title, "Resume clipboard history");
        assert_eq!(
            out.rows[0].action.builtin(),
            Some(BuiltinAction::ToggleClipboard)
        );
    }

    #[test]
    fn paused_empty_clipboard_scope_offers_resume_row() {
        let mut f = Fixture::default();
        f.clipboard.clear();
        f.paused = true;
        let out = f.run("", Scope::Clipboard);
        assert_eq!(out.rows.len(), 1);
        assert_eq!(out.rows[0].title, "Resume clipboard history");
        f.paused = false;
        let out = f.run("", Scope::Clipboard);
        assert!(out.rows.is_empty());
    }

    #[test]
    fn pinned_clipboard_entries_sort_first() {
        let f = Fixture {
            pinned: vec!["clip-3".into()],
            ..Fixture::default()
        };
        let out = f.run("", Scope::Clipboard);
        assert_eq!(out.rows[0].id, "clip-3");
        assert!(out.rows[0].pinned);
    }

    #[test]
    fn result_cap_is_respected() {
        let f = Fixture::default();
        let windows_many: Vec<WindowEntry> = (0..120)
            .map(|i| window(i + 1, &format!("Document {i}"), "Editor"))
            .collect();
        let out = search(&SearchInput {
            query: "",
            scope: Scope::Windows,
            cancel: None,
            catalog: &f.catalog,
            windows: &windows_many,
            clipboard: &[],
            usage: &f.usage,
            paused: false,
            now: NOW,
            max_rows: 12,
            pinned: &[],
            hidden: &[],
            aliases: &f.aliases,
            clip_filter: ClipFilter::All,
            eval_history: &f.eval_history,
            currency: &f.currency,
            eval_config: &f.eval_config,
            locale: &f.locale,
            live_eval: None,
            options: &f.options,
            files: &f.files,
            timers: &f.timers,
            notes: &f.notes,
            brightness: &f.brightness,
            system_status: &f.system_status,
            audio: &f.audio,
            media: &f.media,
            paste_stack: &[],
            emoji_tab: crate::emoji::EmojiTab::Emoji,
            emoji_category: crate::emoji::EmojiCategory::All,
            emoticon_category: crate::kaomoji::EmoticonCategory::All,
            emoji_skin_tone: 0,
            view_keywords: &f.view_keywords,
            plugin_keywords: &f.plugin_keywords,
            plugins: &f.plugins,
            plugin_indices: &f.plugin_indices,
        });
        assert_eq!(out.rows.len(), 12);
    }

    #[test]
    fn aliases_section_prefixes_clip_filter_and_system_commands() {
        let mut f = Fixture::default();
        f.aliases
            .insert("app:visual-studio-code".into(), "v".into());
        let aliased = f.run("v", Scope::All);
        assert_eq!(aliased.rows[0].id, "app:visual-studio-code");
        assert_eq!(aliased.rows[0].section, Section::Top);
        assert_eq!(aliased.rows[0].alias.as_deref(), Some("v"));

        // Exact view keyword `cb` puts the clipboard view prompt at Top Result.
        let cb = f.run("cb", Scope::All);
        assert_eq!(cb.rows[0].id, "view-prompt:clipboard");
        assert_eq!(
            cb.rows[0].action,
            Action::Builtin(BuiltinAction::SwitchScope(Scope::Clipboard))
        );
        assert_eq!(cb.rows[0].alias.as_deref(), Some("cb"));
        assert_eq!(cb.rows[0].category(), "View");

        // Clipboard view lists only clipboard items; its own filter narrows within it.
        let cb_list = f.run("", Scope::Clipboard);
        assert!(!cb_list.rows.is_empty());
        assert!(cb_list.rows.iter().all(|r| r.kind == RowKind::Clipboard));
        let cb_git = f.run("git", Scope::Clipboard);
        assert!(cb_git.rows.iter().all(|r| r.kind == RowKind::Clipboard));
        assert!(cb_git.rows.iter().any(|r| r.title.contains("git rebase")));

        // Bare `win` keeps WinRAR searchable below the Windows view prompt.
        f.catalog.apps.push(app("WinRAR"));
        let win_bare = f.run("win", Scope::All);
        assert_eq!(win_bare.rows[0].id, "view-prompt:windows");
        assert!(
            win_bare
                .rows
                .iter()
                .any(|r| r.id == "app:winrar" || r.title == "WinRAR")
        );
        let win_scoped = f.run("", Scope::Windows);
        assert!(!win_scoped.rows.is_empty());
        assert!(win_scoped.rows.iter().all(|r| r.kind == RowKind::Window));

        // Clipboard type filter restricts Clipboard view entries.
        f.clip_filter = ClipFilter::Color;
        let colors = f.run("", Scope::Clipboard);
        assert_eq!(colors.rows.len(), 1);
        assert!(colors.rows[0].title.contains("#7c88ff"));
        f.clip_filter = ClipFilter::All;

        // System view exposes the complete built-in catalogue and filters within it.
        let all_sys = f.run("", Scope::System);
        assert!(
            all_sys.rows.len() >= system_command_count(false, true, &[]),
            "System view must not clip the built-in command catalogue"
        );
        assert!(
            all_sys
                .rows
                .iter()
                .all(|r| r.kind == RowKind::Action && r.section == Section::Actions)
        );
        let sys = f.run("lock", Scope::System);
        assert!(
            sys.rows
                .iter()
                .any(|r| r.action
                    == Action::Builtin(BuiltinAction::System(SystemAction::LockScreen)))
        );
        let dark = f.run("dark mode", Scope::All);
        assert!(dark.rows.iter().any(|r| {
            r.action == Action::Builtin(BuiltinAction::System(SystemAction::ToggleDarkMode))
        }));
    }

    fn assert_alias_query_life(f: &Fixture, id: &str) {
        for query in ["sp", "spo", "spot", "spoti", "spotif", "sptoif", "sptoify"] {
            let out = f.run(query, Scope::All);
            let row = out
                .rows
                .iter()
                .find(|row| row.id == id)
                .unwrap_or_else(|| panic!("missing {id} for alias query {query:?}"));
            assert_eq!(row.section, Section::Top, "alias query {query:?}");
            assert_eq!(
                out.rows[0].id,
                id,
                "alias query {query:?} should keep {id} first; got {:?}",
                out.rows
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>()
            );
        }
        for query in [
            "spzzz",
            "spaghetti",
            "s p",
            "sp o",
            "sp ot",
            "sp spotify",
            "unrelated",
        ] {
            let out = f.run(query, Scope::All);
            assert!(
                out.rows
                    .iter()
                    .all(|row| row.id != id || row.section != Section::Top),
                "unrelated or multi-token query {query:?} must not boost {id}: {:?}",
                out.rows
                    .iter()
                    .map(|row| (row.id.as_str(), row.section))
                    .collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn app_alias_stays_top_through_prefixes_and_typos() {
        let mut f = Fixture::default();
        f.catalog.apps.push(app("Spotify"));
        f.aliases.insert("app:spotify".into(), "sp".into());
        assert_alias_query_life(&f, "app:spotify");
        assert!(
            UserAliasMatch::Exact.score() > UserAliasMatch::Prefix.score()
                && UserAliasMatch::Prefix.score() > UserAliasMatch::Fuzzy.score()
        );
    }

    #[test]
    fn single_keystroke_alias_prefix_requires_target_relevance() {
        let mut f = Fixture::default();
        f.catalog.apps.push(app("Figma"));
        f.aliases.insert("app:figma".into(), "sp".into());

        let unrelated = f.run("s", Scope::All);
        assert!(
            unrelated
                .rows
                .iter()
                .all(|row| row.id != "app:figma" || row.section != Section::Top),
            "one keystroke must not pin an unrelated aliased app: {:?}",
            unrelated
                .rows
                .iter()
                .map(|row| (row.id.as_str(), row.section))
                .collect::<Vec<_>>()
        );

        // An exact alias remains an intentional Top match, even for an unrelated target.
        let exact = f.run("sp", Scope::All);
        assert_eq!(
            exact
                .rows
                .iter()
                .find(|row| row.id == "app:figma")
                .map(|row| row.section),
            Some(Section::Top)
        );

        // A relevant target can still use the alias while the user types its first character.
        f.catalog.apps.push(app("Spotify"));
        f.aliases.insert("app:spotify".into(), "sp".into());
        let relevant = f.run("s", Scope::All);
        assert_eq!(
            relevant
                .rows
                .iter()
                .find(|row| row.id == "app:spotify")
                .map(|row| row.section),
            Some(Section::Top)
        );
    }

    #[test]
    fn command_alias_stays_top_through_prefixes_and_typos() {
        let mut f = Fixture::default();
        f.catalog.commands.push(command(
            "Spotify",
            "Open Spotify",
            &["music"],
            LaunchTarget::Url("https://spotify.com".into()),
        ));
        f.aliases.insert("cmd:spotify".into(), "sp".into());
        assert_alias_query_life(&f, "cmd:spotify");
    }

    #[test]
    fn plugin_command_alias_stays_top_through_prefixes_and_typos() {
        let mut f = Fixture::default();
        let mut plugin = steam_like_plugin();
        plugin.manifest.id = "spotify".into();
        plugin.manifest.name = "Spotify".into();
        plugin.manifest.commands.truncate(1);
        plugin.manifest.commands[0].id = "open".into();
        plugin.manifest.commands[0].title = "Open Spotify".into();
        plugin.manifest.commands[0].mode = CommandMode::NoView;
        plugin.manifest.commands[0].keyword = None;
        plugin.manifest.commands[0].keywords = vec!["music".into()];
        f.plugins.push(plugin);
        f.aliases.insert("plugin:spotify:open".into(), "sp".into());
        assert_alias_query_life(&f, "plugin:spotify:open");
    }

    #[test]
    fn plugin_view_keyword_stays_top_through_intermediate_prefixes() {
        let mut f = Fixture::default();
        let mut plugin = steam_like_plugin();
        plugin.manifest.id = "spotify".into();
        plugin.manifest.name = "Spotify".into();
        plugin.manifest.commands.truncate(1);
        plugin.manifest.commands[0].id = "library".into();
        plugin.manifest.commands[0].title = "Spotify".into();
        plugin.manifest.commands[0].subtitle =
            Some("Search, browse, and control Spotify and Spotifast".into());
        plugin.manifest.commands[0].mode = CommandMode::View;
        plugin.manifest.commands[0].keyword = Some("sp".into());
        plugin.manifest.commands[0].keywords =
            vec!["spotify".into(), "spotifast".into(), "music".into()];
        f.plugins.push(plugin);

        for query in ["spo", "spot", "spoti", "spotif", "sptoif", "sptoify"] {
            let out = f.run(query, Scope::All);
            let row = out
                .rows
                .iter()
                .find(|row| row.id == "plugin:spotify:library")
                .unwrap_or_else(|| panic!("missing plugin row for keyword query {query:?}"));
            assert_eq!(row.section, Section::Top, "plugin keyword query {query:?}");
            assert_eq!(
                out.rows[0].id, "plugin:spotify:library",
                "plugin keyword query {query:?} should keep the plugin first"
            );
        }

        let exact = f.run("sp", Scope::All);
        assert_eq!(exact.rows[0].id, "plugin-prompt:spotify:library");
        assert_eq!(exact.rows[0].section, Section::Top);

        // Full-field searches keep their established ordinary section placement.
        let full = f.run("spotify", Scope::All);
        let full_row = full
            .rows
            .iter()
            .find(|row| row.id == "plugin:spotify:library")
            .unwrap();
        assert_eq!(full_row.section, Section::ToolsAndViews);

        for query in ["spzzz", "spaghetti", "sp spotify"] {
            let out = f.run(query, Scope::All);
            assert!(
                out.rows.iter().all(|row| {
                    row.id != "plugin:spotify:library" || row.section != Section::Top
                }),
                "unrelated or multi-token query {query:?} must not boost the plugin"
            );
        }

        // An explicit empty override disables both the keyword pill and approximate boost.
        f.plugin_keywords
            .insert("spotify:library".into(), String::new());
        for query in ["spo", "spot"] {
            let out = f.run(query, Scope::All);
            let row = out
                .rows
                .iter()
                .find(|row| row.id == "plugin:spotify:library")
                .unwrap();
            assert_eq!(row.section, Section::ToolsAndViews);
            assert_eq!(row.alias, None);
        }
    }

    #[test]
    fn one_character_plugin_keyword_requires_independent_target_relevance() {
        let mut f = Fixture::default();
        let mut plugin = steam_like_plugin();
        plugin.manifest.id = "deezer".into();
        plugin.manifest.name = "Deezer".into();
        plugin.manifest.commands.truncate(1);
        plugin.manifest.commands[0].id = "library".into();
        plugin.manifest.commands[0].title = "Deezer".into();
        plugin.manifest.commands[0].subtitle = None;
        plugin.manifest.commands[0].mode = CommandMode::View;
        plugin.manifest.commands[0].keyword = Some("sp".into());
        plugin.manifest.commands[0].keywords = vec!["music".into()];
        f.plugins.push(plugin);

        for query in ["s", "spo"] {
            let out = f.run(query, Scope::All);
            assert!(
                out.rows.iter().all(|row| {
                    row.id != "plugin:deezer:library" || row.section != Section::Top
                }),
                "keyword {query:?} supplied its own relevance evidence"
            );
        }

        f.plugins[0].manifest.name = "Spotify".into();
        f.plugins[0].manifest.commands[0].title = "Spotify".into();
        f.plugins[0].manifest.commands[0].keywords = vec!["spotify".into()];
        let relevant = f.run("s", Scope::All);
        let row = relevant
            .rows
            .iter()
            .find(|row| row.id == "plugin:deezer:library")
            .unwrap();
        assert_eq!(row.section, Section::Top);
    }

    #[test]
    fn plugin_keyword_full_field_suppression_includes_keyword() {
        let mut f = Fixture::default();
        let mut plugin = steam_like_plugin();
        plugin.manifest.id = "deezer".into();
        plugin.manifest.name = "Deezer".into();
        plugin.manifest.commands.truncate(1);
        plugin.manifest.commands[0].id = "library".into();
        plugin.manifest.commands[0].title = "Deezer Radio".into();
        plugin.manifest.commands[0].subtitle = None;
        plugin.manifest.commands[0].mode = CommandMode::View;
        plugin.manifest.commands[0].keyword = Some("now-playing".into());
        plugin.manifest.commands[0].keywords = Vec::new();
        f.plugins.push(plugin);

        for query in ["nowplaying", "now-playing!"] {
            let out = f.run(query, Scope::All);
            assert!(
                out.rows.iter().all(|row| {
                    row.id != "plugin:deezer:library" || row.section != Section::Top
                }),
                "normalized exact keyword {query:?} must keep ordinary placement"
            );
        }

        f.plugins[0].manifest.commands[0].keyword = Some("music".into());
        let mut second = f.plugins[0].manifest.commands[0].clone();
        second.id = "second".into();
        second.title = "Deezer Second".into();
        f.plugins[0].manifest.commands.push(second);
        let duplicate = f.run("music", Scope::All);
        assert_eq!(duplicate.rows[0].id, "plugin-prompt:deezer:library");
        assert!(
            duplicate
                .rows
                .iter()
                .all(|row| { row.id != "plugin:deezer:second" || row.section != Section::Top }),
            "a duplicate keyword must not boost the non-prompt command"
        );
    }

    #[test]
    fn one_character_custom_alias_ignores_plugin_keyword_field() {
        let mut f = Fixture::default();
        let mut plugin = steam_like_plugin();
        plugin.manifest.id = "deezer".into();
        plugin.manifest.name = "Deezer".into();
        plugin.manifest.commands.truncate(1);
        plugin.manifest.commands[0].id = "library".into();
        plugin.manifest.commands[0].title = "Deezer".into();
        plugin.manifest.commands[0].subtitle = None;
        plugin.manifest.commands[0].mode = CommandMode::View;
        plugin.manifest.commands[0].keyword = Some("sp".into());
        plugin.manifest.commands[0].keywords = vec!["music".into()];
        f.plugins.push(plugin);
        f.aliases
            .insert("plugin:deezer:library".into(), "sp".into());

        let unrelated = f.run("s", Scope::All);
        assert!(
            unrelated
                .rows
                .iter()
                .all(|row| { row.id != "plugin:deezer:library" || row.section != Section::Top }),
            "the plugin keyword must not prove a custom alias relevant"
        );

        f.plugins[0].manifest.name = "Spotify".into();
        f.plugins[0].manifest.commands[0].title = "Spotify".into();
        f.plugins[0].manifest.commands[0].keywords = vec!["spotify".into()];
        let relevant = f.run("s", Scope::All);
        let row = relevant
            .rows
            .iter()
            .find(|row| row.id == "plugin:deezer:library")
            .unwrap();
        assert_eq!(row.section, Section::Top);
    }

    #[test]
    fn plugin_index_alias_stays_top_through_prefixes_and_typos() {
        let mut f = Fixture::default();
        f.plugin_indices.insert(
            "spotify".into(),
            vec![IndexEntry {
                id: "now-playing".into(),
                title: "Spotify Now Playing".into(),
                subtitle: None,
                keywords: vec!["music".into()],
                icon: None,
                action: Default::default(),
            }],
        );
        f.aliases
            .insert("plugin-index:spotify:now-playing".into(), "sp".into());
        assert_alias_query_life(&f, "plugin-index:spotify:now-playing");
    }

    #[test]
    fn snippet_and_note_aliases_use_the_same_approximate_grades() {
        let mut snippets = Fixture::default();
        snippets.catalog.snippets.push(crate::model::SnippetEntry {
            id: "snip:spotify".into(),
            name: "Spotify".into(),
            keyword: Some("music".into()),
            pattern: None,
            text: "Open Spotify".into(),
            hotkey: String::new(),
        });
        snippets.aliases.insert("snip:spotify".into(), "sp".into());
        assert_alias_query_life(&snippets, "snip:spotify");

        let mut notes = Fixture::default();
        notes.notes.notes.push(crate::notes::NoteEntry {
            id: "spotify.md".into(),
            title: "Spotify".into(),
            body: "Music player".into(),
            created_at: NOW,
            updated_at: NOW,
            truncated: false,
        });
        notes.aliases.insert("note:spotify.md".into(), "sp".into());
        assert_alias_query_life(&notes, "note:spotify.md");
    }

    #[test]
    fn builtin_alias_uses_prefix_and_typo_grades() {
        let mut f = Fixture::default();
        f.aliases.insert("builtin:patch-notes".into(), "pa".into());
        for query in ["pa", "pat", "patc", "patch", "patdh"] {
            let out = f.run(query, Scope::All);
            assert_eq!(
                out.rows[0].id,
                "builtin:patch-notes",
                "query {query:?}: {:?}",
                out.rows
                    .iter()
                    .map(|row| (row.id.as_str(), row.section))
                    .collect::<Vec<_>>()
            );
            assert_eq!(out.rows[0].section, Section::Top, "query {query:?}");
        }
        for query in ["paaaa", "p a", "pa tch", "patch notes unrelated"] {
            let out = f.run(query, Scope::All);
            assert!(
                out.rows
                    .iter()
                    .all(|row| { row.id != "builtin:patch-notes" || row.section != Section::Top }),
                "query {query:?} must not inherit the alias boost"
            );
        }
    }

    #[test]
    fn emoji_calc_history_currency_and_window_snaps() {
        let mut f = Fixture::default();
        // Emoji view via `em ` / `emoji ` routing (search-side: Scope::Emoji).
        let em = f.run("rocket", Scope::Emoji);
        assert!(!em.rows.is_empty());
        assert_eq!(em.rows[0].kind, RowKind::Emoji);
        assert!(em.rows[0].title.contains('🚀'));
        let em_prompt = f.run("em", Scope::All);
        assert_eq!(em_prompt.rows[0].id, "view-prompt:emoji");
        assert_eq!(
            em_prompt.rows[0].action,
            Action::Builtin(BuiltinAction::SwitchScope(Scope::Emoji))
        );

        // Calc history via empty `=` and `calc `.
        f.eval_history.push(crate::eval::EvalHistoryEntry {
            id: "evalhist:1".into(),
            module: crate::eval::EvalModule::Math,
            raw_input: "2+2".into(),
            normalized_expression: "2+2".into(),
            formatted_output: "4".into(),
            copy_value: "4".into(),
            evaluated_at: NOW,
        });
        let eq = f.run("=", Scope::All);
        assert_eq!(eq.rows[0].title, "4");
        assert_eq!(eq.rows[0].subtitle, "2+2");
        let calc = f.run("calc ", Scope::All);
        assert_eq!(calc.rows[0].title, "4");

        // Currency conversion (offline baseline).
        let fx = f.run("100 usd to gbp", Scope::All);
        assert!(fx.rows[0].title.contains("79.00 GBP"));

        // Window snap commands inside the System view.
        let snap = f.run("left", Scope::System);
        assert!(snap
            .rows
            .iter()
            .any(|r| r.action == Action::Builtin(BuiltinAction::System(SystemAction::SnapLeft))));
    }

    #[test]
    fn highlight_spans_handle_unicode_graphemes_and_no_match() {
        let mut matcher = Matcher::new(Config::DEFAULT);
        let spans = highlight_spans("Café Notes", "cafe", &mut matcher);
        for &(start, end) in &spans {
            assert!("Café Notes".is_char_boundary(start));
            assert!("Café Notes".is_char_boundary(end));
        }
        let spans_ok = highlight_spans("Café Notes", "caf", &mut matcher);
        assert_eq!(
            spans_ok.first().map(|s| &"Café Notes"[s.0..s.1]),
            Some("Caf")
        );
        // A match on a combining-mark grapheme widens to the whole cluster.
        let text = "e\u{301}clair";
        let spans = highlight_spans(text, "e", &mut matcher);
        assert_eq!(spans.first().map(|s| &text[s.0..s.1]), Some("e\u{301}"));
    }

    #[test]
    fn snapshot_and_sync_search_agree() {
        let f = Fixture::default();
        let snapshot = SearchSnapshot {
            catalog: f.catalog.clone(),
            windows: f.windows.clone(),
            clipboard: f.clipboard.clone(),
            usage: f.usage.clone(),
            paused: f.paused,
            now: NOW,
            max_rows: MAX_ROWS,
            pinned: f.pinned.clone(),
            hidden: f.hidden.clone(),
            aliases: f.aliases.clone(),
            clip_filter: f.clip_filter,
            eval_history: f.eval_history.clone(),
            currency: f.currency.clone(),
            eval_config: f.eval_config.clone(),
            locale: f.locale.clone(),
            live_eval: None,
            options: f.options.clone(),
            files: Arc::new(f.files.clone()),
            timers: f.timers.clone(),
            notes: f.notes.clone(),
            brightness: f.brightness.clone(),
            system_status: f.system_status.clone(),
            audio: f.audio.clone(),
            media: f.media.clone(),
            paste_stack: Vec::new(),
            emoji_tab: crate::emoji::EmojiTab::Emoji,
            emoji_category: f.emoji_category,
            emoticon_category: crate::kaomoji::EmoticonCategory::All,
            emoji_skin_tone: f.emoji_skin_tone,
            view_keywords: f.view_keywords.clone(),
            plugin_keywords: f.plugin_keywords.clone(),
            plugins: f.plugins.clone(),
            plugin_indices: f.plugin_indices.clone(),
        };
        let a = search_snapshot(&snapshot, "code", Scope::All);
        let b = f.run("code", Scope::All);
        assert_eq!(a.rows, b.rows);
    }

    #[test]
    fn converters_appear_as_top_calculator_cards() {
        let f = Fixture::default();
        let out = f.run("10 km to mi", Scope::All);
        assert_eq!(out.rows[0].kind, RowKind::Calculator);
        assert_eq!(out.rows[0].title, "6.2137 mi");
        assert_eq!(out.rows[0].subtitle, "10 km to mi");
        assert_eq!(out.rows[0].section, Section::Top);
        assert!(matches!(
            out.rows[0].action,
            Action::CopyCalculator { ref value, .. } if value == "6.2137 mi"
        ));

        let out = f.run("#7c88ff to rgb", Scope::All);
        assert_eq!(out.rows[0].title, "rgb(124, 136, 255)");
        let out = f.run("1700000000 to utc", Scope::All);
        assert_eq!(out.rows[0].title, "2023-11-14 22:13:20 UTC");
        let out = f.run("14:30 utc to jst", Scope::All);
        assert!(
            out.rows[0].title.contains("23:30"),
            "{:?}",
            out.rows[0].title
        );

        // Unrecognised target falls back gracefully to normal search (no calculator row).
        let out = f.run("10 km to zzz", Scope::All);
        assert!(out.rows.iter().all(|r| r.kind != RowKind::Calculator));
        assert!(out.calc_error.is_none());
    }

    #[test]
    fn file_prefix_searches_only_indexed_files() {
        let f = Fixture {
            files: vec![
                FileEntry::from_path("C:/dev/report/final-report.md".into()),
                FileEntry::from_path("C:/dev/src/main.rs".into()),
                FileEntry::from_path("C:/dev/docs/report-notes.txt".into()),
            ],
            ..Fixture::default()
        };
        let out = f.run("f report", Scope::All);
        assert_eq!(out.rows.len(), 2);
        assert!(out.rows.iter().all(|r| r.kind == RowKind::File));
        assert_eq!(out.rows[0].section, Section::Files);
        assert!(out.rows.iter().any(|r| r.title.contains("report")));
        assert!(
            out.rows
                .iter()
                .all(|r| matches!(r.action, Action::OpenFile { .. }))
        );
        assert!(
            out.rows.iter().any(|r| matches!(
                &r.action,
                Action::OpenFile { path } if path.ends_with("final-report.md")
            )),
            "every matching report file is offered"
        );
        assert!(!out.rows[0].spans.is_empty());

        let out = f.run("f ", Scope::All);
        assert!(
            out.rows.is_empty(),
            "empty file prefix waits for a follow-up query instead of listing every file"
        );
        let out = f.run("file report", Scope::All);
        assert!(
            out.rows.iter().all(|r| r.kind != RowKind::File),
            "only the f keyword triggers file search"
        );
        let out = f.run("f main", Scope::All);
        assert_eq!(out.rows.len(), 1);
        assert_eq!(out.rows[0].title, "main.rs");
        // Without the prefix, files never leak into normal results.
        let out = f.run("main", Scope::All);
        assert!(out.rows.iter().all(|r| r.kind != RowKind::File));

        // Scope::Files waits for a query before listing files, then filters matching files.
        let files_view = f.run("", Scope::Files);
        assert!(files_view.rows.is_empty());
        let files_filtered = f.run("report", Scope::Files);
        assert_eq!(files_filtered.rows.len(), 2);
        assert!(files_filtered.rows.iter().all(|r| r.kind == RowKind::File));

        // Idle main screen lists Files under Tools & Views with its `f` badge.
        let idle = f.run("", Scope::All);
        let files_entry = idle
            .rows
            .iter()
            .find(|r| {
                matches!(
                    r.action,
                    Action::Builtin(BuiltinAction::SwitchScope(Scope::Files))
                )
            })
            .expect("Files view row in Tools & Views");
        assert_eq!(files_entry.section, Section::ToolsAndViews);
        assert_eq!(files_entry.alias.as_deref(), Some("f"));
    }

    #[test]
    fn file_search_matches_tokens_paths_and_ranks_exact_names_first() {
        let f = Fixture {
            files: vec![
                FileEntry::from_path("C:/dev/report.txt".into()),
                FileEntry::from_path("C:/dev/report-final.txt".into()),
                FileEntry::from_path("C:/dev/my-report.txt".into()),
                FileEntry::from_path("C:/dev/blog/2026/release-report.md".into()),
                FileEntry::from_path("C:/dev/src/main.rs".into()),
                FileEntry::from_path("C:/dev/other.txt".into()),
            ],
            ..Fixture::default()
        };

        let ranked = f.run("f report", Scope::All);
        let titles: Vec<&str> = ranked.rows.iter().map(|row| row.title.as_str()).collect();
        assert_eq!(
            &titles[..3],
            &["report.txt", "report-final.txt", "my-report.txt"],
            "exact, prefix, and word-boundary names rank in order"
        );

        let path = f.run("f src main", Scope::All);
        assert_eq!(path.rows.len(), 1);
        assert_eq!(path.rows[0].title, "main.rs");

        let tokens = f.run("f report 2026", Scope::All);
        assert!(
            tokens
                .rows
                .iter()
                .any(|row| row.title == "release-report.md")
        );
        assert!(
            tokens.rows.iter().all(|row| row.title != "report.txt"),
            "every token must match the name or path"
        );

        let fuzzy = f.run("f repot", Scope::All);
        assert!(
            fuzzy.rows.iter().any(|row| row.title == "report.txt"),
            "fuzzy fallback still finds sparse typo matches"
        );
    }

    #[test]
    fn pinned_path_only_file_match_survives_full_basename_heap() {
        let pinned = FileEntry::from_path("C:/Reports/2026/archive.csv".into());
        let pinned_id = pinned.id();
        let mut files: Vec<FileEntry> = (0..MAX_ROWS + 6)
            .map(|index| FileEntry::from_path(format!("C:/dev/report-{index:02}.txt").into()))
            .collect();
        files.push(pinned);
        let f = Fixture {
            files,
            pinned: vec![pinned_id],
            ..Fixture::default()
        };
        let out = f.run("f report", Scope::All);
        assert!(
            out.rows.len() <= MAX_ROWS,
            "file results stay bounded to the row cap"
        );
        assert_eq!(
            out.rows[0].title, "archive.csv",
            "a pinned path-only match is kept above full basename hits"
        );
        assert!(out.rows[0].pinned);
    }

    #[test]
    fn file_search_can_abandon_a_stale_generation() {
        let f = Fixture {
            files: vec![FileEntry::from_path("C:/dev/report.txt".into())],
            ..Fixture::default()
        };
        let snapshot = SearchSnapshot {
            catalog: f.catalog.clone(),
            windows: f.windows.clone(),
            clipboard: f.clipboard.clone(),
            usage: f.usage.clone(),
            paused: f.paused,
            now: NOW,
            max_rows: MAX_ROWS,
            pinned: f.pinned.clone(),
            hidden: f.hidden.clone(),
            aliases: f.aliases.clone(),
            clip_filter: f.clip_filter,
            eval_history: f.eval_history.clone(),
            currency: f.currency.clone(),
            eval_config: f.eval_config.clone(),
            locale: f.locale.clone(),
            live_eval: None,
            options: f.options.clone(),
            files: Arc::new(f.files.clone()),
            timers: f.timers.clone(),
            notes: f.notes.clone(),
            brightness: f.brightness.clone(),
            system_status: f.system_status.clone(),
            audio: f.audio.clone(),
            media: f.media.clone(),
            paste_stack: Vec::new(),
            emoji_tab: crate::emoji::EmojiTab::Emoji,
            emoji_category: f.emoji_category,
            emoticon_category: crate::kaomoji::EmoticonCategory::All,
            emoji_skin_tone: f.emoji_skin_tone,
            view_keywords: f.view_keywords.clone(),
            plugin_keywords: f.plugin_keywords.clone(),
            plugins: f.plugins.clone(),
            plugin_indices: f.plugin_indices.clone(),
        };
        let latest = std::sync::atomic::AtomicU64::new(2);
        let cancelled =
            search_snapshot_with_cancel(&snapshot, "f report", Scope::All, Some((&latest, 1)));
        assert!(
            cancelled.rows.is_empty(),
            "a stale file search stops before delivering rows"
        );
    }

    #[test]
    fn file_search_ranks_useful_files_before_generated_blobs_but_keeps_them_searchable() {
        let f = Fixture {
            files: vec![
                FileEntry::from_path(
                    "C:/Users/me/Documents/Game/Profiles/0000000000A5A0E.bin".into(),
                ),
                FileEntry::from_path(
                    "C:/Users/me/Documents/Game/Profiles/0000000000B6B1F.bin".into(),
                ),
                FileEntry::from_path("C:/Users/me/Documents/final-notes.txt".into()),
                FileEntry::from_path("C:/Users/me/Pictures/family-photo.png".into()),
            ],
            ..Fixture::default()
        };
        let out = f.run("f .", Scope::All);
        let titles: Vec<&str> = out.rows.iter().map(|row| row.title.as_str()).collect();
        assert_eq!(titles[0], "family-photo.png");
        assert_eq!(titles[1], "final-notes.txt");
        assert!(titles.iter().any(|title| title.ends_with(".bin")));
        assert!(
            titles
                .iter()
                .position(|title| title.ends_with(".bin"))
                .unwrap()
                > 1
        );

        let out = f.run("f 0000000000A5A0E.bin", Scope::All);
        assert_eq!(out.rows.len(), 1);
        assert_eq!(out.rows[0].title, "0000000000A5A0E.bin");
    }

    #[test]
    fn file_search_boosts_recently_opened_files_and_demotes_app_assets() {
        let alpha = FileEntry::from_path("C:/Users/me/Documents/alpha-notes.txt".into());
        let zebra = FileEntry::from_path("C:/Users/me/Documents/zebra-notes.txt".into());
        let app_asset = FileEntry::from_path(
            "C:/Program Files/obs-studio/data/obs-studio/themes/notes.png".into(),
        );
        let mut usage = Usage::default();
        usage.record(&zebra.id(), NOW);
        let f = Fixture {
            files: vec![app_asset, alpha, zebra],
            usage,
            ..Fixture::default()
        };
        let out = f.run("f notes", Scope::All);
        assert_eq!(out.rows[0].title, "zebra-notes.txt");
        assert_eq!(out.rows[1].title, "alpha-notes.txt");
        assert_eq!(out.rows[2].title, "notes.png");

        // Bare "f " intentionally does not enumerate every indexed file.
        assert!(f.run("f ", Scope::All).rows.is_empty());

        // Direct empty-needle ranking surfaces recently opened files first.
        let empty = file_search_with_needle(&f.input("", Scope::All, MAX_ROWS), "");
        assert_eq!(empty.rows[0].title, "zebra-notes.txt");
    }

    #[test]
    fn file_search_boosts_recently_modified_files() {
        let old = FileEntry::from_path_with_meta(
            "C:/Users/me/Documents/alpha-notes.txt".into(),
            None,
            NOW.saturating_sub(365 * 86_400),
        );
        let recent = FileEntry::from_path_with_meta(
            "C:/Users/me/Documents/zebra-notes.txt".into(),
            None,
            NOW.saturating_sub(3_600),
        );
        let f = Fixture {
            files: vec![old, recent],
            ..Fixture::default()
        };
        let out = f.run("f notes", Scope::All);
        assert_eq!(out.rows[0].title, "zebra-notes.txt");
        assert_eq!(out.rows[1].title, "alpha-notes.txt");
    }

    #[test]
    fn direct_path_queries_browse_directories_without_index() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        std::fs::write(dir.path().join("notes.txt"), "hello").unwrap();
        let f = Fixture::default();
        let query = crate::path_browse::dir_query(dir.path());
        let out = f.run(&query, Scope::All);
        assert_eq!(out.rows.len(), 2);
        assert!(out.rows.iter().all(|r| r.kind == RowKind::File));
        assert_eq!(out.rows[0].title, "sub");
        assert_eq!(out.rows[0].subtitle, "Folder");
        assert!(matches!(out.rows[0].action, Action::BrowseFolder { .. }));
        assert_eq!(out.rows[0].section, Section::Files);
        assert_eq!(out.rows[1].title, "notes.txt");
        assert_eq!(out.rows[1].subtitle, "File · 5 B");
        assert!(matches!(out.rows[1].action, Action::OpenFile { .. }));

        let file_query = crate::path_browse::file_query(&dir.path().join("notes.txt"));
        let out = f.run(&file_query, Scope::All);
        assert_eq!(out.rows.len(), 1);
        assert_eq!(out.rows[0].title, "notes.txt");
        assert!(matches!(
            &out.rows[0].action,
            Action::OpenFile { path } if path.ends_with("notes.txt")
        ));

        let missing = crate::path_browse::file_query(&dir.path().join("missing"));
        let out = f.run(&missing, Scope::All);
        assert!(out.rows.is_empty());
    }

    #[test]
    fn window_subtitles_hide_redundant_app_names_and_keep_minimised() {
        assert!(title_ends_with_app(
            "Runecall - Visual Studio Code",
            "Visual Studio Code"
        ));
        assert!(title_ends_with_app("Windows Terminal", "Windows Terminal"));
        assert!(!title_ends_with_app("Weekly planning notes", "Notepad"));
        assert!(!title_ends_with_app("MyNotepad", "Notepad"));
        let make = |title: &str, app: &str, minimized: bool| WindowEntry {
            hwnd: 7,
            title: title.to_owned(),
            app: app.to_owned(),
            pid: 70,
            minimized,
            icon_key: Some("exe:c:\\program files\\app.exe".into()),
        };
        assert_eq!(
            window_subtitle(&make("Windows Terminal", "Windows Terminal", false)),
            ""
        );
        assert_eq!(
            window_subtitle(&make("Weekly planning notes", "Notepad", true)),
            "Notepad · Minimised"
        );
        assert_eq!(
            window_subtitle(&make("Release notes - Notepad", "Notepad", true)),
            "Minimised"
        );
        let row = window_row(&make("Windows Terminal", "Windows Terminal", false), false);
        assert_eq!(row.subtitle, "");
        assert_eq!(
            row.icon_key.as_deref(),
            Some("exe:c:\\program files\\app.exe")
        );
    }

    #[test]
    fn us_and_uk_spellings_return_the_same_results() {
        let f = Fixture::default();
        for (us, uk) in [
            ("pick a color", "pick a colour"),
            ("pick color", "pick colour"),
            ("color picker", "colour picker"),
            ("color pick", "colour pick"),
        ] {
            assert_eq!(
                f.run(us, Scope::All).rows,
                f.run(uk, Scope::All).rows,
                "US {us:?} and UK {uk:?} should return the same search results"
            );
        }
        for (us, uk) in [("center", "centre"), ("maximize", "maximise")] {
            let us_rows = f.run(us, Scope::All).rows;
            let uk_rows = f.run(uk, Scope::All).rows;
            let find_command = |rows: &[ResultRow]| {
                rows.iter()
                    .find(|row| row.kind == RowKind::Action)
                    .map(|row| {
                        (
                            row.id.clone(),
                            row.title.clone(),
                            row.subtitle.clone(),
                            row.action.clone(),
                        )
                    })
            };
            let us_command = find_command(&us_rows);
            let uk_command = find_command(&uk_rows);
            assert!(
                us_command.is_some(),
                "US {us:?} should surface a command row"
            );
            assert_eq!(
                us_command, uk_command,
                "US {us:?} and UK {uk:?} should surface the same command row"
            );
        }
    }

    #[test]
    fn default_settings_are_unchanged_and_parse_optional_fields() {
        let defaults = Settings::default();
        assert!(defaults.web_fallback);
        assert!(!defaults.run_command_fallback);
        assert!(defaults.clipboard_denylist.is_empty());
        assert!(parse_hex_color("#abcdef").is_some());
        let _ = LocalPrefs::default();
    }

    #[test]
    fn new_scope_tabs_return_only_their_items_in_requested_order() {
        assert_eq!(
            Scope::ALL,
            [
                Scope::All,
                Scope::Applications,
                Scope::Windows,
                Scope::Clipboard,
                Scope::System,
                Scope::Commands,
                Scope::Emoji,
                Scope::Notes,
                Scope::Files,
            ]
        );
        let f = Fixture::default();
        let apps = f.run("", Scope::Applications);
        assert!(!apps.rows.is_empty());
        assert!(apps.rows.iter().all(|r| r.kind == RowKind::App));
        let apps_filtered = f.run("terminal", Scope::Applications);
        assert_eq!(apps_filtered.rows.len(), 1);
        assert_eq!(apps_filtered.rows[0].kind, RowKind::App);
        assert!(apps_filtered.rows[0].title.contains("Terminal"));
        let sys = f.run("", Scope::System);
        assert!(!sys.rows.is_empty());
        assert!(sys.rows.iter().all(|r| r.kind == RowKind::Action));
        let cmds = f.run("", Scope::Commands);
        assert!(!cmds.rows.is_empty());
        assert!(cmds.rows.iter().all(|r| matches!(
            r.kind,
            RowKind::Command | RowKind::Quicklink | RowKind::Snippet
        )));
        let emojis = f.run("rocket", Scope::Emoji);
        assert!(!emojis.rows.is_empty());
        assert_eq!(emojis.rows[0].kind, RowKind::Emoji);
        assert!(emojis.rows[0].title.contains('🚀'));
        let notes = f.run("", Scope::Notes);
        assert_eq!(notes.rows[0].id, "builtin:notes");
        assert!(matches!(
            notes.rows[0].action,
            Action::Builtin(BuiltinAction::OpenNotes)
        ));
    }

    #[test]
    fn applications_view_includes_tool_and_noise_tier_apps() {
        let mut f = Fixture::default();
        f.catalog.apps.push(tool_app("Windows PowerShell ISE"));
        f.catalog.apps.push(noisy_app("ReadMe Website"));
        let all = f.run("", Scope::Applications);
        assert!(
            all.rows
                .iter()
                .any(|row| row.title.contains("PowerShell ISE")),
            "Tool-tier apps are listed in the Applications view"
        );
        assert!(
            all.rows
                .iter()
                .any(|row| row.title.contains("ReadMe Website")),
            "Noise-tier apps are listed in the Applications view"
        );
        let short = f.run("ise", Scope::Applications);
        assert!(
            short
                .rows
                .iter()
                .any(|row| row.title.contains("PowerShell ISE")),
            "short filters still find Tool-tier apps in the Applications view"
        );
        let all_scope = f.run("", Scope::All);
        assert!(
            all_scope
                .rows
                .iter()
                .all(|row| !row.title.contains("ReadMe Website")),
            "root All search still suppresses Noise-tier shortcuts"
        );
    }

    #[test]
    fn early_builtin_rows_use_shared_ids_and_respect_hidden_pin_and_alias() {
        let mut f = Fixture::default();
        let picker = f.run("eyedropper", Scope::All);
        assert_eq!(picker.rows.len(), 1);
        assert_eq!(picker.rows[0].id, "builtin:color-picker");
        assert_eq!(picker.rows[0].alias.as_deref(), Some("PICK"));
        let ocr = f.run("screen ocr", Scope::All);
        assert_eq!(ocr.rows[0].id, "builtin:screen-ocr");
        assert_eq!(ocr.rows[0].alias.as_deref(), Some("TXT"));
        assert_eq!(ocr.rows[0].title, "Text from Screen");

        f.aliases.insert("builtin:color-picker".into(), "pc".into());
        f.pinned.push("builtin:color-picker".into());
        let aliased = f.run("eyedropper", Scope::All);
        assert_eq!(aliased.rows[0].alias.as_deref(), Some("pc"));
        assert!(aliased.rows[0].pinned);

        f.hidden.push("builtin:color-picker".into());
        let hidden = f.run("eyedropper", Scope::All);
        assert!(
            hidden
                .rows
                .iter()
                .all(|row| row.id != "builtin:color-picker"),
            "hidden built-in must not be resurrected by the early keyword path"
        );
    }

    #[test]
    fn colour_palette_keywords_use_the_shared_early_builtin_row() {
        let mut f = Fixture::default();
        for (us, uk) in [
            ("show colors", "show colours"),
            ("all colors", "all colours"),
            ("colors", "colours"),
            ("color list", "colour list"),
            ("color palette", "colour palette"),
            ("css colors", "css colours"),
            ("color names", "colour names"),
            ("list colors", "list colours"),
            ("color chart", "colour chart"),
        ] {
            let us_out = f.run(us, Scope::All);
            let uk_out = f.run(uk, Scope::All);
            assert_eq!(us_out.rows.len(), 1, "{us:?}");
            assert_eq!(us_out.rows, uk_out.rows, "US {us:?} and UK {uk:?}");
            assert_eq!(us_out.rows[0].id, "builtin:color-palette");
            assert_eq!(us_out.rows[0].title, "All Colours");
            assert_eq!(
                us_out.rows[0].action,
                crate::model::Action::Builtin(BuiltinAction::ColorPalette)
            );
            assert_eq!(us_out.rows[0].alias.as_deref(), Some("COL"));
        }

        let system = f.run("SHOW  COLOURS", Scope::System);
        assert_eq!(system.rows.len(), 1);
        assert_eq!(system.rows[0].id, "builtin:color-palette");
        let fuzzy = f.run("palette", Scope::All);
        assert!(
            fuzzy
                .rows
                .iter()
                .any(|row| row.id == "builtin:color-palette"),
            "fuzzy palette queries should still surface the built-in"
        );

        f.aliases
            .insert("builtin:color-palette".into(), "cl".into());
        f.pinned.push("builtin:color-palette".into());
        let aliased = f.run("show colours", Scope::All);
        assert_eq!(aliased.rows[0].alias.as_deref(), Some("cl"));
        assert!(aliased.rows[0].pinned);

        f.hidden.push("builtin:color-palette".into());
        let hidden = f.run("show colours", Scope::All);
        assert!(
            hidden
                .rows
                .iter()
                .all(|row| row.id != "builtin:color-palette"),
            "hidden built-in must not be resurrected by the early keyword path"
        );
    }

    #[test]
    fn notes_query_keeps_apps_and_saved_notes_below_the_builtin() {
        let mut f = Fixture::default();
        f.catalog.apps.push(app("Notepad"));
        f.notes.notes.push(crate::notes::NoteEntry {
            id: "Release notes.md".into(),
            title: "Release notes".into(),
            body: "ship the release notes".into(),
            created_at: 10,
            updated_at: 11,
            truncated: false,
        });
        f.notes.active_id = Some("Release notes.md".into());
        let out = f.run("note", Scope::All);
        assert_eq!(out.rows[0].id, "view-prompt:notes");
        assert!(out.rows.iter().any(|row| row.id == "builtin:notes"));
        assert!(
            out.rows.iter().any(|row| row.id == "app:notepad"),
            "Notepad should remain visible for note query"
        );
        assert!(
            out.rows.iter().any(|row| row.kind == RowKind::Note),
            "matching saved notes should appear in All search"
        );
    }

    #[test]
    fn saved_notes_keep_section_isolation_aliases_and_their_own_section() {
        let mut f = Fixture::default();
        f.catalog.apps.push(app("Notepad"));
        f.notes.notes.push(crate::notes::NoteEntry {
            id: "Old archive notes.md".into(),
            title: "Old archive notes".into(),
            body: "legacy body mentions notepad".into(),
            created_at: 10,
            updated_at: 11,
            truncated: false,
        });
        f.notes.active_id = Some("Old archive notes.md".into());
        let note_id = format!("note:{}", f.notes.notes[0].id);

        let app_only = f.run("notepad", Scope::Applications);
        assert!(!app_only.rows.is_empty());
        assert!(
            app_only.rows.iter().all(|row| row.kind == RowKind::App),
            "Applications view must not mix saved notes into applications"
        );

        let normal = f.run("archive", Scope::All);
        let note = normal
            .rows
            .iter()
            .find(|row| row.id == note_id)
            .expect("saved note matches free-text All search");
        assert_eq!(note.section, Section::Notes);

        f.aliases.insert(note_id.clone(), "arc".into());
        let aliased = f.run("arc", Scope::All);
        let note = aliased
            .rows
            .iter()
            .find(|row| row.id == note_id)
            .expect("exact user alias finds the note");
        assert_eq!(note.section, Section::Top);
        assert_eq!(note.alias.as_deref(), Some("arc"));

        f.pinned.push(note_id.clone());
        let pinned = f.run("archive", Scope::All);
        let note = pinned
            .rows
            .iter()
            .find(|row| row.id == note_id)
            .expect("pinned note still matches");
        // `archive` extends the `arc` alias and exactly matches the note title, so the
        // approximate-alias Top grade deliberately takes precedence over its pinned section.
        assert_eq!(note.section, Section::Top);
    }

    #[test]
    fn audio_timer_and_file_outputs_respect_row_caps_and_aliases() {
        let mut f = Fixture::default();
        if let AudioState::Ready(info) = &mut f.audio {
            for i in 0..8 {
                info.outputs.push(crate::audio::AudioDevice {
                    id: format!("out:extra-{i}"),
                    name: format!("Extra {i}"),
                    is_default: false,
                });
            }
        }
        let audio = f.run_with_max("output devices", Scope::All, 3);
        assert_eq!(audio.rows.len(), 3);
        assert!(audio.rows.iter().all(|row| row.kind == RowKind::Audio));

        for i in 0..8 {
            f.timers.start_countdown(format!("task {i}"), 60, NOW);
        }
        let timers = f.run_with_max("timer", Scope::All, 2);
        assert_eq!(timers.rows.len(), 2);
        assert!(timers.rows.iter().all(|row| row.kind == RowKind::Timer));

        let file = FileEntry::from_path(std::path::PathBuf::from(r"C:\docs\report.txt"));
        let file_id = file.id();
        f.files.push(file);
        f.aliases.insert(file_id.clone(), "rep".to_owned());
        let files = f.run("f report", Scope::All);
        let row = files
            .rows
            .iter()
            .find(|row| row.id == file_id)
            .expect("indexed file row");
        assert_eq!(row.alias.as_deref(), Some("rep"));
    }

    #[test]
    fn system_scope_shows_every_counted_builtin_including_quit() {
        let f = Fixture::default();
        let count = system_command_count(false, true, &[]);
        assert!(count > 48, "expected >48 built-ins, got {count}");
        let out = f.run("", Scope::System);
        assert_eq!(out.rows.len(), count);
        assert!(out.rows.iter().any(|row| row.id == "builtin:quit"));
    }

    #[test]
    fn appearance_and_theme_queries_open_appearance_above_apps() {
        let mut f = Fixture::default();
        f.catalog.apps.push(app("Theme Park"));
        f.catalog.apps.push(app("Appearance"));
        for query in [
            "appearance",
            "Appearance",
            "theme",
            "themes",
            "appearance settings",
            "theme settings",
        ] {
            let out = f.run(query, Scope::All);
            assert_eq!(
                out.rows[0].id, "builtin:appearance",
                "query {query:?} should open Appearance first"
            );
            assert_eq!(out.rows[0].section, Section::Top);
            assert_eq!(
                out.rows[0].action,
                Action::Builtin(BuiltinAction::OpenAppearance)
            );
        }
    }

    #[test]
    fn guide_and_hotkeys_queries_open_their_screens_above_apps() {
        let mut f = Fixture::default();
        f.catalog.apps.push(app("Help"));
        f.catalog.apps.push(app("Docs"));
        for query in [
            "help",
            "Help",
            "?",
            "guide",
            "docs",
            "documentation",
            "manual",
            "tutorial",
            "shortcuts",
            "keyboard shortcuts",
            "how to",
        ] {
            let out = f.run(query, Scope::All);
            assert_eq!(
                out.rows[0].id, "builtin:guide",
                "query {query:?} should open the Guide first"
            );
            assert_eq!(out.rows[0].section, Section::Top);
            assert_eq!(
                out.rows[0].action,
                Action::Builtin(BuiltinAction::OpenGuide)
            );
        }
        for query in ["hotkeys", "global hotkeys", "keybindings", "bindings"] {
            let out = f.run(query, Scope::All);
            assert_eq!(
                out.rows[0].id, "builtin:hotkeys",
                "query {query:?} should open Hotkeys first"
            );
            assert_eq!(
                out.rows[0].action,
                Action::Builtin(BuiltinAction::OpenHotkeys)
            );
        }
        for query in ["plugin", "plugins", "marketplace"] {
            let out = f.run(query, Scope::All);
            assert_eq!(
                out.rows[0].id, "builtin:plugins",
                "query {query:?} should open Plugins first"
            );
            assert_eq!(
                out.rows[0].action,
                Action::Builtin(BuiltinAction::OpenPlugins)
            );
        }
        // Similar prefix queries still surface the Guide as a normal built-in match.
        let out = f.run("hel", Scope::All);
        assert!(out.rows.iter().any(|row| row.id == "builtin:guide"));
    }

    #[test]
    fn system_status_queries_render_instant_cards() {
        let f = Fixture::default();
        let battery = f.run("battery", Scope::All);
        assert_eq!(battery.rows.len(), 1);
        assert_eq!(battery.rows[0].kind, RowKind::Calculator);
        assert_eq!(battery.rows[0].title, "82% · Charging");
        assert_eq!(battery.rows[0].section, Section::Top);

        let disks = f.run("disk", Scope::All);
        assert_eq!(disks.rows.len(), 2, "disk lists every volume");
        assert_eq!(disks.rows[0].title, "C: · 211 GB free of 500 GB");
        assert_eq!(disks.rows[1].title, "D: · 400 GB free of 1000 GB");
        assert!(disks.rows.iter().all(|row| row.kind == RowKind::Calculator));

        let uptime = f.run("uptime", Scope::All);
        assert_eq!(uptime.rows[0].title, "3d 4h 12m");
        let local = f.run("local ip", Scope::All);
        assert_eq!(local.rows[0].title, "192.168.1.42");
        let memory = f.run("memory", Scope::All);
        assert_eq!(memory.rows[0].title, "9.00 GB free of 16.0 GB");
        assert_eq!(memory.rows[0].kind, RowKind::Calculator);
        let system_scope = f.run("disk", Scope::System);
        assert_eq!(system_scope.rows.len(), 2);
    }

    #[test]
    fn window_builtins_include_corner_snaps_and_always_on_top() {
        let f = Fixture::default();
        for (query, expected) in [
            ("snap top left", SystemAction::SnapTopLeft),
            ("snap top right", SystemAction::SnapTopRight),
            ("snap bottom left", SystemAction::SnapBottomLeft),
            ("snap bottom right", SystemAction::SnapBottomRight),
            ("snap left third", SystemAction::SnapLeftThird),
            ("snap center third", SystemAction::SnapCenterThird),
            ("snap right third", SystemAction::SnapRightThird),
            ("always on top", SystemAction::ToggleAlwaysOnTop),
        ] {
            let out = f.run(query, Scope::All);
            assert!(
                out.rows
                    .iter()
                    .any(|row| row.action == Action::Builtin(BuiltinAction::System(expected))),
                "query {query:?} should surface {expected:?}"
            );
        }
    }

    #[test]
    fn dev_commands_evaluate_through_the_shared_engine() {
        let f = Fixture::default();
        let b64 = f.run("base64 hello", Scope::All);
        assert_eq!(b64.rows[0].title, "aGVsbG8=");
        let roman = f.run("1994 to roman", Scope::All);
        assert_eq!(roman.rows[0].title, "MCMXCIV");
        let unicode = f.run("unicode snowman", Scope::All);
        assert_eq!(unicode.rows[0].title, "☃");
        let json = f.run(r#"json {"a":1}"#, Scope::All);
        assert_eq!(json.rows[0].title, r#"{"a":1}"#);
    }

    #[test]
    fn patch_notes_queries_open_the_changelog_above_apps() {
        let mut f = Fixture::default();
        f.catalog.apps.push(app("Changelog"));
        for query in [
            "patch notes",
            "Patch Notes",
            "what's new",
            "whats new",
            "changelog",
            "release notes",
        ] {
            let out = f.run(query, Scope::All);
            assert_eq!(
                out.rows[0].id, "builtin:patch-notes",
                "query {query:?} should open Patch Notes first"
            );
            assert_eq!(out.rows[0].section, Section::Top);
            assert_eq!(
                out.rows[0].action,
                Action::Builtin(BuiltinAction::OpenPatchNotes)
            );
        }
        let partial = f.run("patch n", Scope::All);
        assert!(
            partial
                .rows
                .iter()
                .any(|row| row.id == "builtin:patch-notes")
        );
    }

    #[test]
    fn app_update_queries_are_distinct_from_patch_notes_and_windows_update() {
        let mut f = Fixture::default();
        for query in ["update", "updates", "check for updates"] {
            let out = f.run(query, Scope::All);
            assert_eq!(
                out.rows[0].id, "builtin:check-for-updates",
                "query {query:?} should check Runecall first"
            );
            assert_eq!(out.rows[0].section, Section::Top);
            assert_eq!(
                out.rows[0].action,
                Action::Builtin(BuiltinAction::CheckForUpdates)
            );
            assert!(
                out.rows.iter().all(|row| {
                    row.id != "builtin:patch-notes" && row.id != "builtin:sys:windows-update"
                }),
                "generic app-update query {query:?} must not collide with other update actions"
            );
        }

        let patch = f.run("patch notes", Scope::All);
        assert_eq!(patch.rows[0].id, "builtin:patch-notes");
        assert_eq!(
            patch.rows[0].action,
            Action::Builtin(BuiltinAction::OpenPatchNotes)
        );
        assert!(patch.rows.iter().all(|row| {
            row.id != "builtin:check-for-updates" && row.id != "builtin:sys:windows-update"
        }));
        for query in ["windows update", "system updates"] {
            let out = f.run(query, Scope::All);
            assert_eq!(
                out.rows[0].id, "builtin:sys:windows-update",
                "query {query:?} should keep the OS update action distinct"
            );
            assert_eq!(
                out.rows[0].action,
                Action::Builtin(BuiltinAction::System(SystemAction::WindowsUpdate))
            );
            assert!(
                out.rows.iter().all(|row| {
                    row.id != "builtin:check-for-updates" && row.id != "builtin:patch-notes"
                }),
                "explicit OS-update query {query:?} must not collide with app updates"
            );
        }

        let partial = f.run("upd", Scope::All);
        assert!(
            partial
                .rows
                .iter()
                .any(|row| row.id == "builtin:check-for-updates"),
            "deliberate update prefixes remain discoverable"
        );
        let unrelated = f.run("code", Scope::All);
        assert!(
            unrelated
                .rows
                .iter()
                .all(|row| row.id != "builtin:check-for-updates"),
            "scattered letters in the update title must not match unrelated queries"
        );

        let idle = f.run("", Scope::All);
        assert!(
            idle.rows
                .iter()
                .all(|row| row.id != "builtin:check-for-updates"),
            "maintenance actions stay out of the idle dashboard"
        );
        f.usage.record("builtin:check-for-updates", NOW);
        let recent = f.run("", Scope::All);
        assert!(
            recent.rows.iter().any(|row| {
                row.id == "builtin:check-for-updates" && row.section == Section::Recent
            }),
            "the action follows the existing recent-search convention"
        );
    }

    #[test]
    fn state_time_lookups_and_clock_conversions_render_cards() {
        let f = Fixture::default();
        let verbose = f.run("what is the time in minnesota", Scope::All);
        assert!(
            verbose
                .rows
                .iter()
                .all(|row| row.kind != RowKind::Calculator),
            "verbose what-is time phrase should not render a card"
        );
        let minnesota = f.run("time in minnesota", Scope::All);
        assert_eq!(minnesota.rows[0].kind, RowKind::Calculator);
        assert!(
            minnesota.rows[0].title.contains("CST"),
            "{:?}",
            minnesota.rows[0].title
        );
        let california = f.run("time in california", Scope::All);
        assert!(california.rows[0].title.contains("PST"));
        let local_to_minn = f.run("3pm to minnesota", Scope::All);
        assert!(local_to_minn.rows[0].title.contains("CST"));
        let london_to_minn = f.run("3pm london to minnesota", Scope::All);
        assert!(
            london_to_minn.rows[0].title.contains("09:00"),
            "{:?}",
            london_to_minn.rows[0].title
        );
        assert!(london_to_minn.rows[0].title.contains("CST"));
        let unknown = f.run("time in atlantis", Scope::All);
        assert!(
            unknown
                .rows
                .iter()
                .all(|row| row.kind != RowKind::Calculator)
        );
    }

    fn steam_like_plugin() -> DiscoveredPlugin {
        use runecall_plugin_proto::manifest::{ExecutableSpec, PermissionsSpec, PluginManifest};
        use std::path::PathBuf;
        DiscoveredPlugin {
            manifest: PluginManifest {
                id: "steam".into(),
                name: "Steam".into(),
                version: "0.1.0".into(),
                protocol: runecall_plugin_proto::PROTOCOL_VERSION,
                description: "Browse and launch installed Steam games".into(),
                author: "Runecall".into(),
                homepage: None,
                icon: None,
                executable: ExecutableSpec::Single("runecall-steam.exe".into()),
                commands: vec![
                    CommandSpec {
                        id: "library".into(),
                        title: "Steam Library".into(),
                        subtitle: Some("Browse and launch installed Steam games".into()),
                        mode: CommandMode::View,
                        keyword: Some("ste".into()),
                        keywords: vec!["steam".into(), "games".into(), "play".into()],
                        placeholder: Some("Search Steam games...".into()),
                        icon: None,
                        default_hotkey: None,
                    },
                    CommandSpec {
                        id: "sync-library".into(),
                        title: "Sync Steam Library".into(),
                        subtitle: Some("Refresh installed Steam games".into()),
                        mode: CommandMode::Index,
                        keyword: None,
                        keywords: Vec::new(),
                        placeholder: None,
                        icon: None,
                        default_hotkey: None,
                    },
                    CommandSpec {
                        id: "open-steam".into(),
                        title: "Open Steam".into(),
                        subtitle: Some("Bring Steam to the front".into()),
                        mode: CommandMode::NoView,
                        keyword: None,
                        keywords: vec!["steam".into(), "store".into()],
                        placeholder: None,
                        icon: None,
                        default_hotkey: None,
                    },
                ],
                preferences: Vec::new(),
                permissions: PermissionsSpec::default(),
            },
            plugin_dir: PathBuf::from("C:/plugins/runecall-steam"),
            executable_path: PathBuf::from("C:/plugins/runecall-steam/runecall-steam.exe"),
            is_dev: true,
        }
    }

    #[test]
    fn plugin_view_commands_get_top_prompt_alias_pill_and_tools_section() {
        let mut f = Fixture::default();
        f.catalog.apps.push(app("Steam"));
        f.plugins.push(steam_like_plugin());

        // 1. Bare exact keyword promotes the plugin prompt to Top without duplicating the row.
        let ste = f.run("ste", Scope::All);
        assert_eq!(ste.rows[0].id, "plugin-prompt:steam:library");
        assert_eq!(ste.rows[0].section, Section::Top);
        assert_eq!(ste.rows[0].alias.as_deref(), Some("ste"));
        assert!(
            ste.rows.iter().all(|row| row.id != "plugin:steam:library"),
            "exact keyword prompt must not duplicate the regular plugin row"
        );
        assert!(
            ste.rows.iter().any(|row| row.title == "Steam"),
            "Steam app stays searchable below the exact keyword prompt"
        );

        // 2. Searching "steam" puts view command in Tools & Views above Commands with its keyword
        // pill, while no-view stays in Commands with no pill.
        let steam = f.run("steam", Scope::All);
        let lib_pos = steam
            .rows
            .iter()
            .position(|row| row.id == "plugin:steam:library")
            .expect("Steam Library row");
        let open_pos = steam
            .rows
            .iter()
            .position(|row| row.id == "plugin:steam:open-steam")
            .expect("Open Steam row");
        assert_eq!(steam.rows[lib_pos].section, Section::ToolsAndViews);
        assert_eq!(steam.rows[lib_pos].alias.as_deref(), Some("ste"));
        assert_eq!(steam.rows[open_pos].section, Section::Commands);
        assert_eq!(steam.rows[open_pos].alias, None);
        assert!(lib_pos < open_pos);
        if let Some(fb_pos) = steam
            .rows
            .iter()
            .position(|row| row.section == Section::Fallbacks)
        {
            assert!(lib_pos < fb_pos);
        }

        // 3. Idle dashboard includes view commands with alias pills and omits no-view/index.
        let idle = f.run("", Scope::All);
        let idle_lib = idle
            .rows
            .iter()
            .find(|row| row.id == "plugin:steam:library")
            .expect("Steam Library on idle dashboard");
        assert_eq!(idle_lib.section, Section::ToolsAndViews);
        assert_eq!(idle_lib.alias.as_deref(), Some("ste"));
        assert!(idle.rows.iter().all(
            |row| row.id != "plugin:steam:open-steam" && row.id != "plugin:steam:sync-library"
        ));

        // 4. Overrides change the effective keyword; empty override disables prompt and pill.
        f.plugin_keywords
            .insert("steam:library".to_owned(), "gm".to_owned());
        let gm = f.run("gm", Scope::All);
        assert_eq!(gm.rows[0].id, "plugin-prompt:steam:library");
        assert_eq!(gm.rows[0].alias.as_deref(), Some("gm"));
        let ste_after_override = f.run("ste", Scope::All);
        assert!(
            ste_after_override
                .rows
                .iter()
                .all(|row| row.id != "plugin-prompt:steam:library")
        );
        let steam_override = f.run("steam", Scope::All);
        let lib_override = steam_override
            .rows
            .iter()
            .find(|row| row.id == "plugin:steam:library")
            .unwrap();
        assert_eq!(lib_override.alias.as_deref(), Some("gm"));

        f.plugin_keywords
            .insert("steam:library".to_owned(), String::new());
        let gm_disabled = f.run("gm", Scope::All);
        assert!(
            gm_disabled
                .rows
                .iter()
                .all(|row| row.id != "plugin-prompt:steam:library")
        );
        let steam_disabled = f.run("steam", Scope::All);
        let lib_disabled = steam_disabled
            .rows
            .iter()
            .find(|row| row.id == "plugin:steam:library")
            .unwrap();
        assert_eq!(lib_disabled.alias, None);

        // 5. Built-in view keywords win over colliding plugin keywords.
        f.plugin_keywords.clear();
        f.plugins[0].manifest.commands[0].keyword = Some("cb".into());
        let cb = f.run("cb", Scope::All);
        assert_eq!(cb.rows[0].id, "view-prompt:clipboard");

        // 6. Hidden plugin view commands stay out of Top prompt, search, and idle dashboard.
        f.plugins[0].manifest.commands[0].keyword = Some("ste".into());
        f.hidden.push("plugin:steam:library".to_owned());
        let ste_hidden = f.run("ste", Scope::All);
        assert!(
            ste_hidden
                .rows
                .iter()
                .all(|row| row.id != "plugin-prompt:steam:library"
                    && row.id != "plugin:steam:library")
        );
        let steam_hidden = f.run("steam", Scope::All);
        assert!(
            steam_hidden
                .rows
                .iter()
                .all(|row| row.id != "plugin:steam:library")
        );
        let idle_hidden = f.run("", Scope::All);
        assert!(
            idle_hidden
                .rows
                .iter()
                .all(|row| row.id != "plugin:steam:library")
        );
    }

    #[test]
    fn recent_section_prioritizes_most_recently_used_across_all_item_kinds() {
        let mut f = Fixture::default();
        f.plugins.push(steam_like_plugin());
        let quicklink_id = f
            .catalog
            .commands
            .iter()
            .find(|c| c.quicklink.is_some())
            .expect("fixture quicklink")
            .id
            .clone();
        let snippet_id = "snip:sig".to_owned();
        f.catalog.snippets.push(crate::model::SnippetEntry {
            id: snippet_id.clone(),
            name: "Signature".into(),
            keyword: Some(";sig".into()),
            pattern: None,
            text: "Best regards".into(),
            hotkey: String::new(),
        });

        for _ in 0..10 {
            f.usage.record("app:terminal", NOW - 3_600);
        }
        f.usage.record("plugin:steam:library", NOW - 10);
        f.usage.record("view:files", NOW - 5);
        f.usage.record(&snippet_id, NOW - 2);
        f.usage.record(&quicklink_id, NOW);

        let idle = f.run("", Scope::All);
        let recent_ids: Vec<&str> = idle
            .rows
            .iter()
            .filter(|row| row.section == Section::Recent)
            .map(|row| row.id.as_str())
            .collect();
        assert_eq!(
            recent_ids,
            vec![
                quicklink_id.as_str(),
                snippet_id.as_str(),
                "view:files",
                "plugin:steam:library",
            ]
        );
        assert!(
            idle.rows
                .iter()
                .all(|row| row.section != Section::ToolsAndViews
                    || (row.id != "view:files" && row.id != "plugin:steam:library")),
            "items already shown in Recent must not be duplicated in Tools & Views"
        );
    }

    #[test]
    fn open_notes_builtin_stays_out_of_recent() {
        let mut f = Fixture::default();
        f.usage.record("builtin:notes", NOW);
        f.usage.record("view:notes", NOW - 1);

        let idle = f.run("", Scope::All);
        assert!(
            idle.rows.iter().all(|row| row.id != "builtin:notes"),
            "Open Notes duplicates the Notes view and must not appear in Recent"
        );
        assert!(
            idle.rows
                .iter()
                .any(|row| row.id == "view:notes" && row.section == Section::Recent),
            "the Notes view itself must still appear in Recent"
        );
    }

    #[test]
    fn hidden_builtin_ids_hide_tools_and_views_entries() {
        let f = Fixture {
            hidden: vec!["builtin:settings".into(), "builtin:guide".into()],
            ..Fixture::default()
        };

        let idle = f.run("", Scope::All);
        assert!(
            idle.rows.iter().all(|row| row.id != "tool:settings"
                && row.id != "builtin:settings"
                && row.id != "tool:guide"
                && row.id != "builtin:guide"),
            "hidden builtin ids must suppress their Tools & Views aliases"
        );
    }

    #[test]
    fn idle_tools_and_views_shows_all_installed_plugins_past_max_rows() {
        let mut plugins = Vec::new();
        for i in 1..=6 {
            let mut plugin = steam_like_plugin();
            plugin.manifest.id = format!("demo-{i}");
            plugin.manifest.name = format!("Demo {i}");
            plugin.manifest.commands = vec![CommandSpec {
                id: "open".into(),
                title: format!("Demo Plugin {i}"),
                subtitle: Some(format!("Open demo {i}")),
                mode: CommandMode::View,
                keyword: Some(format!("d{i}")),
                keywords: Vec::new(),
                placeholder: None,
                icon: None,
                default_hotkey: None,
            }];
            plugins.push(plugin);
        }
        let f = Fixture {
            plugins,
            ..Fixture::default()
        };
        let idle = f.run("", Scope::All);
        for i in 1..=6 {
            let row = idle
                .rows
                .iter()
                .find(|r| r.id == format!("plugin:demo-{i}:open"))
                .unwrap_or_else(|| panic!("plugin demo-{i} missing from idle Tools & Views"));
            assert_eq!(row.section, Section::ToolsAndViews);
            let expected_kw = format!("d{i}");
            assert_eq!(row.alias.as_deref(), Some(expected_kw.as_str()));
        }
        assert!(idle.rows.iter().any(|r| r.id == "tool:settings"));
        assert!(idle.rows.iter().any(|r| r.id == "tool:guide"));
    }

    #[test]
    fn regression_hidden_notes_and_bare_quicklink_arguments() {
        let mut f = Fixture::default();
        f.notes.notes.push(crate::notes::NoteEntry {
            id: "secret.md".into(),
            title: "Secret".into(),
            body: "hidden body".into(),
            created_at: NOW,
            updated_at: NOW,
            truncated: false,
        });
        f.hidden.push("note:secret.md".into());
        let notes = f.run("Secret", Scope::Notes);
        assert!(!notes.rows.iter().any(|row| row.id == "note:secret.md"));

        f.catalog.commands.push(
            command(
                "ZZ Fixed",
                "",
                &[],
                LaunchTarget::Url("https://example.com".into()),
            )
            .with_quicklink("zzfixed", "https://example.com"),
        );
        let rejected = f.run("zzfixed unrelated", Scope::All);
        assert!(!rejected.rows.iter().any(|row| row.id == "cmd:zz-fixed"));
        let exact = f.run("zzfixed", Scope::All);
        assert!(exact.rows.iter().any(|row| row.id == "cmd:zz-fixed"));
    }
}
