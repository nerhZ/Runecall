//! Unified search, ranking, dynamic rows, sections, and fuzzy highlighting.

pub mod calc;
pub mod convert;
pub mod url;
pub mod worker;

use std::borrow::Cow;

use nucleo_matcher::{Config, Matcher, Utf32Str};
use unicode_segmentation::UnicodeSegmentation;

use crate::clipboard::MAX_SEARCH_CHARS;
use crate::file_index;
use crate::model::{
    Action, AppEntry, BuiltinAction, Catalog, ClipEntry, ClipKind, CommandEntry, FileEntry,
    LaunchTarget, ResultRow, RowKind, Scope, Section, WindowEntry,
};
use crate::usage::Usage;

/// Hard cap on rows returned for one query.
pub const MAX_ROWS: usize = 48;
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

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            include_noise: false,
            web_fallback: true,
            run_command_fallback: false,
        }
    }
}

/// Everything search needs, borrowed for the duration of one computation.
pub struct SearchInput<'a> {
    pub query: &'a str,
    pub scope: Scope,
    pub catalog: &'a Catalog,
    pub windows: &'a [WindowEntry],
    pub clipboard: &'a [ClipEntry],
    pub usage: &'a Usage,
    pub paused: bool,
    pub now: u64,
    pub max_rows: usize,
    pub pinned: &'a [String],
    pub hidden: &'a [String],
    pub options: &'a SearchOptions,
    pub files: &'a [FileEntry],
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
    pub options: SearchOptions,
    pub files: Vec<FileEntry>,
}

impl SearchSnapshot {
    pub fn input<'a>(&'a self, query: &'a str, scope: Scope) -> SearchInput<'a> {
        SearchInput {
            query,
            scope,
            catalog: &self.catalog,
            windows: &self.windows,
            clipboard: &self.clipboard,
            usage: &self.usage,
            paused: self.paused,
            now: self.now,
            max_rows: self.max_rows,
            pinned: &self.pinned,
            hidden: &self.hidden,
            options: &self.options,
            files: &self.files,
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

/// Run one search.
pub fn search(input: &SearchInput<'_>) -> SearchOutput {
    let raw_query = input.query.trim();
    let has_clips = !input.clipboard.is_empty();

    // Explicit calculator mode applies to All scope (so Clipboard/Windows can search `=SUM(...)`).
    if input.scope == Scope::All
        && let Some((expression, result)) = calc::explicit_calculate(raw_query)
    {
        return match result {
            Ok(evaluation) => SearchOutput {
                rows: vec![calc_row(expression, &evaluation)],
                calc_error: None,
            },
            Err(err) => SearchOutput {
                rows: Vec::new(),
                calc_error: Some(match err {
                    calc::CalcError::Incomplete if expression.is_empty() => {
                        "Type an expression after =, for example =2+2".to_owned()
                    }
                    other => other.message(),
                }),
            },
        };
    }

    let needle_storage = compact_query(raw_query);
    let needle: &str = &needle_storage;

    // Opt-in file search: `f ` / `file ` prefix searches only the background-built file index.
    // Preserve trailing space so bare `f` / `file` keep searching apps and commands.
    if input.scope == Scope::All && file_index::has_explicit_file_prefix(input.query) {
        return file_search_output(input, input.query.trim_start());
    }

    match input.scope {
        Scope::Clipboard if needle.is_empty() => {
            return clipboard_list_output(input, input.paused, has_clips);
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
        Scope::All if needle.is_empty() => {
            return SearchOutput {
                rows: suggestions(input, has_clips),
                calc_error: None,
            };
        }
        _ => {}
    }

    let mut matcher = Matcher::new(Config::DEFAULT);
    let mut dynamic = Vec::new();
    let mut calc_error: Option<String> = None;
    if input.scope == Scope::All {
        if let Some(evaluation) = calc::auto_calculate(raw_query) {
            let expression = raw_query.trim();
            dynamic.push(calc_row(expression, &evaluation));
        } else if let Some(conversion) = convert::evaluate(raw_query, input.now) {
            match conversion {
                Ok(value) => dynamic.push(conversion_row(raw_query, &value)),
                // Keep normal search results visible when an input merely resembles a conversion
                // (e.g. "now to do", "10 km to mil" mid-typing, "2 d in blender").
                Err(err) => calc_error = Some(err),
            }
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
    }

    let mut candidates: Vec<Candidate> = Vec::new();
    let mut order = 0usize;

    if matches!(input.scope, Scope::All) {
        for app in &input.catalog.apps {
            if input.hidden.iter().any(|h| h == &app.id) {
                continue;
            }
            if app.noisy && !noise_allowed(app, needle, input.options.include_noise) {
                continue;
            }
            if let Some(score) = app_match(app, needle, input, &mut matcher) {
                let pinned = input.pinned.iter().any(|p| p == &app.id);
                let mut row = app_row(app, false);
                row.pinned = pinned;
                if pinned {
                    row.section = Section::Pinned;
                } else {
                    row.section = Section::Applications;
                }
                candidates.push(Candidate {
                    row,
                    score: if pinned { score * 1.35 } else { score },
                    rank: RowKind::App.rank(),
                    order,
                    id: app.id.clone(),
                });
                order += 1;
            }
        }
        for command in &input.catalog.commands {
            if command.quicklink.is_some() {
                continue;
            }
            if input.hidden.iter().any(|h| h == &command.id) {
                continue;
            }
            if let Some(score) = command_match(command, needle, input, &mut matcher) {
                let pinned = input.pinned.iter().any(|p| p == &command.id);
                let mut row = command_row(command, false);
                row.pinned = pinned;
                if pinned {
                    row.section = Section::Pinned;
                } else {
                    row.section = Section::Commands;
                }
                candidates.push(Candidate {
                    row,
                    score: if pinned { score * 1.35 } else { score },
                    rank: RowKind::Command.rank(),
                    order,
                    id: command.id.clone(),
                });
                order += 1;
            }
        }
        for snippet in &input.catalog.snippets {
            if input.hidden.iter().any(|h| h == &snippet.id) {
                continue;
            }
            if let Some(score) = snippet_match(snippet, needle, &mut matcher) {
                let score = score * input.usage.boost(&snippet.id, input.now);
                let pinned = input.pinned.iter().any(|p| p == &snippet.id);
                let mut row = snippet_row(snippet, false);
                row.pinned = pinned;
                row.section = if pinned {
                    Section::Pinned
                } else {
                    Section::Commands
                };
                candidates.push(Candidate {
                    row,
                    score: if pinned { score * 1.35 } else { score },
                    rank: RowKind::Snippet.rank(),
                    order,
                    id: snippet.id.clone(),
                });
                order += 1;
            }
        }
        // Quicklinks match by pattern prefix, not just by title.
        for command in &input.catalog.commands {
            let Some(link) = &command.quicklink else {
                continue;
            };
            if input.hidden.iter().any(|h| h == &command.id) {
                continue;
            }
            if let Some(score) =
                quicklink_match(command, link, needle, raw_query, input, &mut matcher)
            {
                let pinned = input.pinned.iter().any(|p| p == &command.id);
                let mut row = quicklink_row(command, link, raw_query);
                row.pinned = pinned;
                row.section = if pinned {
                    Section::Pinned
                } else {
                    Section::Commands
                };
                candidates.push(Candidate {
                    row,
                    score: if pinned { score * 1.35 } else { score },
                    rank: RowKind::Quicklink.rank(),
                    order,
                    id: command.id.clone(),
                });
                order += 1;
            }
        }
    }

    if matches!(input.scope, Scope::All | Scope::Windows) {
        for window in input.windows {
            if input.hidden.iter().any(|h| h == &window.id()) {
                continue;
            }
            if let Some(score) = window_match(window, needle, &mut matcher) {
                let pinned = input.pinned.iter().any(|p| p == &window.id());
                let mut row = window_row(window, pinned);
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

    if matches!(input.scope, Scope::All | Scope::Clipboard) {
        for clip in input.clipboard {
            if input.hidden.iter().any(|h| h == &clip.id) {
                continue;
            }
            if let Some(score) = clip_match(clip, needle, &mut matcher) {
                let pinned = input.pinned.iter().any(|p| p == &clip.id);
                let mut row = clip_row(clip, input.now);
                row.pinned = pinned;
                row.section = if pinned {
                    Section::Pinned
                } else {
                    Section::Clipboard
                };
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

    if matches!(input.scope, Scope::All) {
        for builtin in builtin_candidates(input.paused, has_clips) {
            if input.hidden.iter().any(|h| h == &builtin.id) {
                continue;
            }
            // Quicklinks already own their id when they matched above.
            if candidates.iter().any(|c| c.id == builtin.id) {
                continue;
            }
            if let Some(score) = builtin_match(&builtin, needle, &mut matcher) {
                let pinned = input.pinned.iter().any(|p| p == &builtin.id);
                let mut row = builtin.row;
                row.pinned = pinned;
                row.section = if pinned {
                    Section::Pinned
                } else {
                    Section::Actions
                };
                candidates.push(Candidate {
                    row,
                    score: if pinned { score * 1.35 } else { score },
                    rank: RowKind::Action.rank(),
                    order,
                    id: builtin.id,
                });
                order += 1;
            }
        }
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

    // When a query resembles a conversion that fails and there are no local matches, surface the
    // conversion error instead of turning it into a web search fallback.
    if dynamic.is_empty()
        && candidates.is_empty()
        && let Some(err) = calc_error
    {
        return SearchOutput {
            rows: Vec::new(),
            calc_error: Some(err),
        };
    }

    let mut fallback_rows = Vec::new();
    if input.scope == Scope::All && !raw_query.is_empty() && weak && dynamic.is_empty() {
        let query = raw_query.to_owned();
        if input.options.web_fallback {
            fallback_rows.push(
                ResultRow::new(
                    format!("fallback:web:{query}"),
                    RowKind::Fallback,
                    format!("Search the web for “{query}”"),
                    "No strong local match",
                    Action::SearchWeb {
                        query: query.clone(),
                    },
                )
                .in_section(Section::Fallbacks),
            );
        }
        if input.options.run_command_fallback && !query.contains(['\n', '\r']) {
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

    let remaining = input
        .max_rows
        .saturating_sub(dynamic.len() + fallback_rows.len());
    let mut rows: Vec<ResultRow> = dynamic;
    rows.extend(
        candidates
            .into_iter()
            .take(remaining)
            .map(|candidate| candidate.row),
    );
    rows.extend(fallback_rows);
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
        Section::Pinned => 1,
        Section::Applications => 2,
        Section::Commands => 3,
        Section::Actions => 4,
        Section::OpenWindows => 5,
        Section::Clipboard => 6,
        Section::Files => 7,
        Section::Fallbacks => 8,
        Section::Recent => 9,
    }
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

/// Build the curated idle state: Pinned, Recent, Open Windows, Commands, Applications.
fn suggestions(input: &SearchInput<'_>, _has_clips: bool) -> Vec<ResultRow> {
    const RECENT_LIMIT: usize = 3;
    const WINDOW_LIMIT: usize = 3;
    const CLIPBOARD_LIMIT: usize = 3;
    const COMMAND_LIMIT: usize = 3;
    let mut rows: Vec<ResultRow> = Vec::new();
    let mut included: Vec<String> = Vec::new();

    // 1. Pinned items (apps, commands, snippets, windows, clipboard entries).
    for id in input.pinned {
        if included.iter().any(|x| x == id) || input.hidden.iter().any(|h| h == id) {
            continue;
        }
        if let Some(app) = input.catalog.apps.iter().find(|a| &a.id == id) {
            included.push(id.clone());
            rows.push(app_row(app, false).pinned(true).in_section(Section::Pinned));
        } else if let Some(command) = input.catalog.commands.iter().find(|c| &c.id == id) {
            if command.quicklink.is_none() {
                included.push(id.clone());
                rows.push(
                    command_row(command, false)
                        .pinned(true)
                        .in_section(Section::Pinned),
                );
            }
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
        }
    }

    // 2. Recent / frequent launches.
    let mut recents: Vec<(String, f64, bool)> = Vec::new();
    for app in &input.catalog.apps {
        if input.hidden.iter().any(|h| h == &app.id)
            || included.iter().any(|x| x == &app.id)
            || (app.noisy && !input.options.include_noise)
        {
            continue;
        }
        let heat = input.usage.hotness(&app.id, input.now);
        if heat > 0.0 {
            recents.push((app.id.clone(), heat, true));
        }
    }
    for command in &input.catalog.commands {
        if command.quicklink.is_some()
            || input.hidden.iter().any(|h| h == &command.id)
            || included.iter().any(|x| x == &command.id)
        {
            continue;
        }
        let heat = input.usage.hotness(&command.id, input.now);
        if heat > 0.0 {
            recents.push((command.id.clone(), heat, false));
        }
    }
    recents.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    for (id, _, is_app) in recents.into_iter().take(RECENT_LIMIT) {
        let row = if is_app {
            let app = input.catalog.apps.iter().find(|a| a.id == id).unwrap();
            app_row(app, true)
        } else {
            let command = input.catalog.commands.iter().find(|c| c.id == id).unwrap();
            command_row(command, true)
        };
        included.push(id);
        rows.push(row.in_section(Section::Recent));
    }

    // 3. Active open windows.
    let mut window_count = 0usize;
    for window in input.windows {
        if window_count >= WINDOW_LIMIT {
            break;
        }
        let id = window.id();
        if input.hidden.iter().any(|h| h == &id) || included.iter().any(|x| x == &id) {
            continue;
        }
        included.push(id);
        rows.push(window_row(window, false).in_section(Section::OpenWindows));
        window_count += 1;
    }

    // 4. Recent clipboard entries (pinned ones were already shown above).
    let mut clipboard_count = 0usize;
    for clip in input.clipboard {
        if clipboard_count >= CLIPBOARD_LIMIT {
            break;
        }
        if input.hidden.iter().any(|h| h == &clip.id) || included.iter().any(|x| x == &clip.id) {
            continue;
        }
        included.push(clip.id.clone());
        rows.push(clip_row(clip, input.now).in_section(Section::Clipboard));
        clipboard_count += 1;
    }

    // 5. Custom commands and snippets (maintenance built-ins stay out of idle).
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

    // 6. Fill remaining slots with alphabetically first apps.
    let mut order: Vec<usize> = (0..input.catalog.apps.len()).collect();
    order.sort_by(|&a, &b| {
        let left = &input.catalog.apps[a];
        let right = &input.catalog.apps[b];
        left.name
            .to_lowercase()
            .cmp(&right.name.to_lowercase())
            .then_with(|| left.id.cmp(&right.id))
    });
    for index in order {
        if rows.len() >= SUGGESTION_LIMIT {
            break;
        }
        let app = &input.catalog.apps[index];
        if input.hidden.iter().any(|h| h == &app.id)
            || included.iter().any(|id| id == &app.id)
            || (app.noisy && !input.options.include_noise)
        {
            continue;
        }
        let row = app_row(app, false).in_section(Section::Applications);
        included.push(app.id.clone());
        rows.push(row);
    }

    rows.truncate(input.max_rows.min(SUGGESTION_LIMIT));
    rows
}

fn file_search_output(input: &SearchInput<'_>, raw_query: &str) -> SearchOutput {
    let raw_needle = file_index::file_query_needle(raw_query).unwrap_or("");
    let needle_storage = compact_query(raw_needle);
    let needle: &str = &needle_storage;
    if input.files.is_empty() {
        return SearchOutput::default();
    }
    let mut matcher = Matcher::new(Config::DEFAULT);
    let mut ranked: Vec<(bool, f32, &FileEntry)> = Vec::new();
    if needle.is_empty() {
        for file in input.files {
            let id = file.id();
            if input.hidden.iter().any(|h| h == &id) {
                continue;
            }
            let pinned = input.pinned.iter().any(|p| p == &id);
            ranked.push((pinned, 0.0, file));
        }
        ranked.sort_by_key(|(pinned, _, _)| std::cmp::Reverse(*pinned));
        ranked.truncate(input.max_rows);
    } else {
        let lower = needle.to_lowercase();
        for file in input.files {
            let id = file.id();
            if input.hidden.iter().any(|h| h == &id) {
                continue;
            }
            let name_score = fuzzy_score(&file.name, needle, &mut matcher).map(|s| {
                let mut score = s as f32;
                if file.name.to_lowercase().starts_with(&lower) {
                    score *= 1.2;
                }
                score
            });
            let path_score =
                fuzzy_score(&file.search, needle, &mut matcher).map(|s| s as f32 * 0.35);
            if let Some(score) = name_score
                .into_iter()
                .chain(path_score)
                .fold(None, |best, s| Some(best.map_or(s, |b: f32| b.max(s))))
            {
                let pinned = input.pinned.iter().any(|p| p == &id);
                ranked.push((pinned, score, file));
            }
        }
        ranked.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.total_cmp(&a.1))
                .then_with(|| a.2.name.to_lowercase().cmp(&b.2.name.to_lowercase()))
                .then_with(|| a.2.path.cmp(&b.2.path))
        });
        ranked.truncate(input.max_rows);
    }
    let mut rows: Vec<ResultRow> = ranked
        .into_iter()
        .map(|(pinned, _, file)| {
            let parent = file
                .path
                .parent()
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            let mut row = ResultRow::new(
                file.id(),
                RowKind::File,
                file.name.clone(),
                parent,
                Action::OpenFile {
                    path: file.path.clone(),
                },
            )
            .pinned(pinned)
            .in_section(Section::Files);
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
        .filter(|c| !input.hidden.iter().any(|h| h == &c.id))
        .map(|clip| clip_row(clip, input.now))
        .collect();
    for row in &mut rows {
        row.pinned = input.pinned.iter().any(|p| p == &row.id);
        row.section = Section::Clipboard;
    }
    // Pinned clipboard entries sort first, preserving recency inside each group, before truncating.
    rows.sort_by_key(|row| std::cmp::Reverse(row.pinned));
    rows.truncate(input.max_rows);
    if rows.is_empty()
        && paused
        && let Some(builtin) = builtin_candidates(true, has_clips)
            .into_iter()
            .find(|b| b.action == BuiltinAction::ToggleClipboard)
    {
        rows.push(builtin.row.in_section(Section::Actions));
    }
    SearchOutput {
        rows,
        calc_error: None,
    }
}

fn calc_row(expression: &str, evaluation: &calc::Evaluation) -> ResultRow {
    conversion_row(expression, &evaluation.formatted)
}

fn conversion_row(expression: &str, result: &str) -> ResultRow {
    ResultRow::new(
        format!("calc:{expression}"),
        RowKind::Calculator,
        result.to_owned(),
        expression.to_owned(),
        Action::CopyCalculator {
            expression: expression.to_owned(),
            value: result.to_owned(),
        },
    )
    .in_section(Section::Top)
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
        let rest = &trimmed[keyword.len()..];
        let weight = if rest.trim().is_empty() { 0.92 } else { 1.0 };
        return Some(1_200.0 * weight * input.usage.boost(&command.id, input.now));
    }
    let keywords: Vec<&str> = command.keywords.iter().map(String::as_str).collect();
    let score = score_fields(&command.name, &keywords, None, needle, matcher)?;
    Some(score * 0.8 * input.usage.boost(&command.id, input.now))
}

/// Extract the argument portion after the quicklink keyword, if present.
pub fn quicklink_argument<'a>(pattern: &str, query: &'a str) -> Option<&'a str> {
    let keyword = pattern.split_whitespace().next()?;
    let trimmed = query.trim_start();
    if trimmed.len() < keyword.len() || !trimmed.is_char_boundary(keyword.len()) {
        return None;
    }
    let (head, rest) = trimmed.split_at(keyword.len());
    if !head.eq_ignore_ascii_case(keyword) {
        return None;
    }
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    Some(rest.trim_start())
}

fn quicklink_row(command: &CommandEntry, link: &crate::model::Quicklink, query: &str) -> ResultRow {
    let argument = quicklink_argument(&link.pattern, query).unwrap_or("");
    let url = expand_quicklink(&link.url_template, argument);
    let subtitle = if argument.is_empty() {
        link.pattern.clone()
    } else {
        format!("{} · {}", command.name, argument)
    };
    ResultRow::new(
        command.id.clone(),
        RowKind::Quicklink,
        command.name.clone(),
        subtitle,
        Action::Launch {
            name: command.name.clone(),
            target: LaunchTarget::Url(url),
        },
    )
}

/// Expand `{query}` in a quicklink URL template, percent-encoding the argument.
pub fn expand_quicklink(template: &str, argument: &str) -> String {
    let encoded = url::encode_component(argument);
    template.replace("{query}", &encoded)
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

/// Clean inline subtitle for a window row: app label only when not redundant, plus `Minimized`.
pub fn window_subtitle(window: &WindowEntry) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if !window.app.is_empty() && !title_ends_with_app(&window.title, &window.app) {
        parts.push(&window.app);
    }
    if window.minimized {
        parts.push("Minimized");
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
        ClipKind::Color => format!("Color · {age}"),
        // The title already carries the dimensions for images.
        ClipKind::Image => age,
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
}

fn builtin_candidates(paused: bool, has_clips: bool) -> Vec<BuiltinCandidate> {
    let mut out = Vec::new();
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
        }
    };
    out.push(toggle);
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
    });
    out.push(BuiltinCandidate {
        id: "builtin:open-config-folder".into(),
        row: ResultRow::new(
            "builtin:open-config-folder",
            RowKind::Action,
            "Open config folder",
            "Show Runekey settings and commands",
            Action::Builtin(BuiltinAction::OpenConfigFolder),
        ),
        action: BuiltinAction::OpenConfigFolder,
        keywords: &[
            "config", "folder", "settings", "data", "location", "explorer",
        ],
    });
    out.push(BuiltinCandidate {
        id: "builtin:reload".into(),
        row: ResultRow::new(
            "builtin:reload",
            RowKind::Action,
            "Reload commands & apps",
            "Rescan Start Menu shortcuts and commands.toml",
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
    });
    out.push(BuiltinCandidate {
        id: "builtin:quit".into(),
        row: ResultRow::new(
            "builtin:quit",
            RowKind::Action,
            "Quit Runekey",
            "Stop the overlay, clipboard watcher, and tray icon",
            Action::Builtin(BuiltinAction::Quit),
        ),
        action: BuiltinAction::Quit,
        keywords: &["quit", "exit", "close", "stop", "shutdown"],
    });
    out
}

/// Nucleo 0.3's ASCII prefilter can disagree with the matrix matcher on mixed-case needles.
/// Folding pure-ASCII pairs to lowercase keeps byte indices identical and avoids that edge.
fn fold_ascii<'a>(text: &'a str, needle: &'a str) -> (Cow<'a, str>, Cow<'a, str>) {
    if text.is_ascii() && needle.is_ascii() {
        (
            Cow::Owned(text.to_ascii_lowercase()),
            Cow::Owned(needle.to_ascii_lowercase()),
        )
    } else {
        (Cow::Borrowed(text), Cow::Borrowed(needle))
    }
}

fn fuzzy_score(text: &str, needle: &str, matcher: &mut Matcher) -> Option<u32> {
    if needle.is_empty() {
        return Some(0);
    }
    let (hay_text, needle_text) = fold_ascii(text, needle);
    let mut hay_buf = Vec::new();
    let mut needle_buf = Vec::new();
    let hay = Utf32Str::new(hay_text.as_ref(), &mut hay_buf);
    let pat = Utf32Str::new(needle_text.as_ref(), &mut needle_buf);
    matcher.fuzzy_match(hay, pat).map(u32::from)
}

/// Score a candidate across title, keyword list, and optional secondary text.
fn score_fields(
    title: &str,
    keywords: &[&str],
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
    let keywords: Vec<&str> = app.keywords.iter().map(String::as_str).collect();
    let score = score_fields(&app.name, &keywords, None, needle, matcher)?;
    Some(score * input.usage.boost(&app.id, input.now))
}

fn command_match(
    command: &CommandEntry,
    needle: &str,
    input: &SearchInput<'_>,
    matcher: &mut Matcher,
) -> Option<f32> {
    // Quicklink commands are matched by their pattern/title in quicklink_match; also allow title.
    let keywords: Vec<&str> = command.keywords.iter().map(String::as_str).collect();
    let subtitle = (!command.subtitle.is_empty()).then_some(command.subtitle.as_str());
    let score = score_fields(&command.name, &keywords, subtitle, needle, matcher)?;
    Some(score * input.usage.boost(&command.id, input.now))
}

fn snippet_match(
    snippet: &crate::model::SnippetEntry,
    needle: &str,
    matcher: &mut Matcher,
) -> Option<f32> {
    let keyword = snippet.keyword.as_deref();
    let collapsed: String = snippet
        .text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let body: String = collapsed.chars().take(180).collect();
    let mut score = score_fields(&snippet.name, &[], Some(&body), needle, matcher);
    if let Some(keyword) = keyword
        && let Some(s) = fuzzy_score(keyword, needle, matcher)
    {
        let weighted = s as f32;
        score = Some(score.map_or(weighted, |b| b.max(weighted)));
    }
    score
}

fn window_match(window: &WindowEntry, needle: &str, matcher: &mut Matcher) -> Option<f32> {
    let app = (!window.app.is_empty()).then_some(window.app.as_str());
    score_fields(&window.title, &[], app, needle, matcher)
}

fn clip_match(clip: &ClipEntry, needle: &str, matcher: &mut Matcher) -> Option<f32> {
    let collapsed = clip.collapsed(CLIP_TITLE_CHARS);
    let title_score = fuzzy_score(&collapsed, needle, matcher);
    let full_score = if clip.kind == ClipKind::Image {
        None
    } else {
        let prefix_end = clip
            .text
            .char_indices()
            .nth(MAX_SEARCH_CHARS)
            .map_or(clip.text.len(), |(index, _)| index);
        fuzzy_score(&clip.text[..prefix_end], needle, matcher)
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
    score_fields(&builtin.row.title, builtin.keywords, None, needle, matcher)
}

/// Fuzzy match indices mapped to valid UTF-8 byte spans. Spans are widened to whole extended
/// grapheme clusters so combining marks and emoji are never partially highlighted.
fn highlight_spans(text: &str, needle: &str, matcher: &mut Matcher) -> Vec<(usize, usize)> {
    if needle.is_empty() || text.is_empty() || text.len() > 4096 {
        return Vec::new();
    }
    let (hay_text, needle_text) = fold_ascii(text, needle);
    let mut hay_buf = Vec::new();
    let mut needle_buf = Vec::new();
    let hay = Utf32Str::new(hay_text.as_ref(), &mut hay_buf);
    let pat = Utf32Str::new(needle_text.as_ref(), &mut needle_buf);
    let mut indices: Vec<u32> = Vec::new();
    if matcher.fuzzy_indices(hay, pat, &mut indices).is_none() {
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
    use crate::model::{LocalPrefs, Settings, parse_hex_color};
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
        app.noisy = true;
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
            window(101, "Runekey — Visual Studio Code", "Code"),
            window(202, "Rust Documentation — Microsoft Edge", "Edge"),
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
        options: SearchOptions,
        files: Vec<FileEntry>,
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
                options: SearchOptions::default(),
                files: vec![],
            }
        }
    }

    impl Fixture {
        fn run(&self, query: &str, scope: Scope) -> SearchOutput {
            search(&SearchInput {
                query,
                scope,
                catalog: &self.catalog,
                windows: &self.windows,
                clipboard: &self.clipboard,
                usage: &self.usage,
                paused: self.paused,
                now: NOW,
                max_rows: MAX_ROWS,
                pinned: &self.pinned,
                hidden: &self.hidden,
                options: &self.options,
                files: &self.files,
            })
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
        assert_eq!(out.rows[3].subtitle.split(' ').next(), Some("Color"));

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
        assert!(idle.rows.len() > 8);
        assert!(idle.rows.len() <= SUGGESTION_LIMIT);
        for row in &idle.rows {
            assert!(
                !matches!(row.action.builtin(), Some(b) if b.maintenance()),
                "idle rows must not contain maintenance commands: {}",
                row.title
            );
        }
        let sections: Vec<Section> = idle.rows.iter().map(|r| r.section).collect();
        // With no usage: Open Windows, Clipboard, Commands, Applications in that order.
        let first_window = sections.iter().position(|s| *s == Section::OpenWindows);
        let first_clipboard = sections.iter().position(|s| *s == Section::Clipboard);
        let first_command = sections.iter().position(|s| *s == Section::Commands);
        let first_app = sections.iter().position(|s| *s == Section::Applications);
        assert!(first_window.is_some());
        assert!(first_window < first_clipboard);
        assert!(first_clipboard < first_command);
        assert!(first_command < first_app);
        assert!(
            idle.rows.iter().any(|r| r.kind == RowKind::Clipboard),
            "idle All surfaces recent clipboard entries, not only apps"
        );
        assert!(
            idle.rows.iter().filter(|r| r.kind == RowKind::App).count() < idle.rows.len(),
            "applications do not crowd out every other section"
        );

        // Usage moves an app into Recent, ahead of windows and commands.
        for _ in 0..5 {
            f.usage.record("app:terminal", NOW);
        }
        let idle = f.run("", Scope::All);
        assert_eq!(idle.rows[0].title, "Terminal");
        assert_eq!(idle.rows[0].section, Section::Recent);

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
        assert_eq!(quicklink_argument("gh {query}", "gh foo"), Some("foo"));
        assert_eq!(quicklink_argument("gh {query}", "github"), None);
        assert_eq!(quicklink_argument("gh {query}", "中"), None);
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
        assert_eq!(
            expand_quicklink("https://x.test/?q={query}", "a&b"),
            "https://x.test/?q=a%26b"
        );
    }

    #[test]
    fn maintenance_commands_are_searchable() {
        let f = Fixture::default();
        for query in ["quit", "reload", "commands.toml", "settings"] {
            let out = f.run(query, Scope::All);
            assert!(!out.rows.is_empty(), "query {query} should find a command");
        }
        let out = f.run("quit", Scope::All);
        assert_eq!(out.rows[0].title, "Quit Runekey");
        assert!(out.rows[0].action.destructive());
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
            catalog: &f.catalog,
            windows: &windows_many,
            clipboard: &[],
            usage: &f.usage,
            paused: false,
            now: NOW,
            max_rows: 12,
            pinned: &[],
            hidden: &[],
            options: &f.options,
            files: &f.files,
        });
        assert_eq!(out.rows.len(), 12);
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
            options: f.options.clone(),
            files: f.files.clone(),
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

        let out = f.run("10 km to zzz", Scope::All);
        assert!(out.rows.is_empty());
        assert!(out.calc_error.unwrap().contains("Unknown unit"));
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

        let out = f.run("file ", Scope::All);
        assert_eq!(out.rows.len(), 3, "empty prefix lists indexed files");
        let out = f.run("f main", Scope::All);
        assert_eq!(out.rows.len(), 1);
        assert_eq!(out.rows[0].title, "main.rs");
        // Without the prefix, files never leak into normal results.
        let out = f.run("main", Scope::All);
        assert!(out.rows.iter().all(|r| r.kind != RowKind::File));
    }

    #[test]
    fn window_subtitles_hide_redundant_app_names_and_keep_minimized() {
        assert!(title_ends_with_app(
            "Runekey — Visual Studio Code",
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
            "Notepad · Minimized"
        );
        assert_eq!(
            window_subtitle(&make("Release notes — Notepad", "Notepad", true)),
            "Minimized"
        );
        let row = window_row(&make("Windows Terminal", "Windows Terminal", false), false);
        assert_eq!(row.subtitle, "");
        assert_eq!(
            row.icon_key.as_deref(),
            Some("exe:c:\\program files\\app.exe")
        );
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
}
