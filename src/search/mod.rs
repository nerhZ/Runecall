//! Unified search, ranking, dynamic rows, and fuzzy highlighting.

pub mod calc;
pub mod url;

use std::borrow::Cow;

use nucleo_matcher::{Config, Matcher, Utf32Str};

use crate::clipboard::MAX_SEARCH_CHARS;
use crate::model::{
    Action, AppEntry, BuiltinAction, Catalog, ClipEntry, CommandEntry, LaunchTarget, ResultRow,
    RowKind, Scope, WindowEntry,
};
use crate::usage::Usage;

/// Hard cap on rows returned for one query.
pub const MAX_ROWS: usize = 48;
/// Characters kept in the collapsed clipboard row title.
pub const CLIP_TITLE_CHARS: usize = 84;
/// Lines shown in the clipboard preview strip.
pub const CLIP_PREVIEW_LINES: usize = 5;
/// Characters per preview line.
pub const CLIP_PREVIEW_LINE_CHARS: usize = 96;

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
}

/// Ranked rows plus optional explicit-calculator feedback (only for queries starting with `=`).
#[derive(Clone, Debug, Default)]
pub struct SearchOutput {
    pub rows: Vec<ResultRow>,
    pub calc_error: Option<String>,
}

/// Run one search.
pub fn search(input: &SearchInput<'_>) -> SearchOutput {
    let raw_query = input.query.trim();
    let has_clips = !input.clipboard.is_empty();

    // Explicit calculator mode bypasses every other source.
    if let Some((expression, result)) = calc::explicit_calculate(raw_query) {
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

    match input.scope {
        Scope::Clipboard if needle.is_empty() => {
            return clipboard_list_output(input, input.paused, has_clips);
        }
        Scope::Windows if needle.is_empty() => {
            return SearchOutput {
                rows: input
                    .windows
                    .iter()
                    .take(input.max_rows)
                    .map(window_row)
                    .collect(),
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
    if input.scope == Scope::All {
        if let Some(evaluation) = calc::auto_calculate(raw_query) {
            let expression = raw_query.trim();
            dynamic.push(calc_row(expression, &evaluation));
        }
        if let Some(typed) = url::detect(raw_query) {
            dynamic.push(ResultRow::new(
                format!("typed-url:{}", typed.url),
                RowKind::Url,
                typed.display,
                "Open in default browser",
                "Open",
                Action::Launch {
                    name: typed.url.clone(),
                    target: LaunchTarget::Url(typed.url),
                },
            ));
        }
    }

    let mut candidates: Vec<Candidate> = Vec::new();
    let mut order = 0usize;

    if matches!(input.scope, Scope::All) {
        for app in &input.catalog.apps {
            if let Some(score) = app_match(app, needle, input, &mut matcher) {
                candidates.push(Candidate {
                    row: app_row(app, false),
                    score,
                    rank: RowKind::App.rank(),
                    order,
                    id: app.id.clone(),
                });
                order += 1;
            }
        }
        for command in &input.catalog.commands {
            if let Some(score) = command_match(command, needle, input, &mut matcher) {
                candidates.push(Candidate {
                    row: command_row(command, false),
                    score,
                    rank: RowKind::Command.rank(),
                    order,
                    id: command.id.clone(),
                });
                order += 1;
            }
        }
    }

    if matches!(input.scope, Scope::All | Scope::Windows) {
        for window in input.windows {
            if let Some(score) = window_match(window, needle, &mut matcher) {
                candidates.push(Candidate {
                    row: window_row(window),
                    score,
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
            if let Some(score) = clip_match(clip, needle, &mut matcher) {
                candidates.push(Candidate {
                    row: clip_row(clip, input.now),
                    score,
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
            if let Some(score) = builtin_match(&builtin, needle, &mut matcher) {
                candidates.push(Candidate {
                    row: builtin.row,
                    score,
                    rank: RowKind::Action.rank(),
                    order,
                    id: builtin.id,
                });
                order += 1;
            }
        }
    }

    candidates.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.rank.cmp(&b.rank))
            .then_with(|| a.order.cmp(&b.order))
            .then_with(|| a.id.cmp(&b.id))
    });

    let remaining = input.max_rows.saturating_sub(dynamic.len());
    let mut rows: Vec<ResultRow> = dynamic;
    rows.extend(
        candidates
            .into_iter()
            .take(remaining)
            .map(|candidate| candidate.row),
    );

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

fn compact_query(query: &str) -> Cow<'_, str> {
    if query.chars().any(char::is_whitespace) {
        Cow::Owned(query.split_whitespace().collect())
    } else {
        Cow::Borrowed(query)
    }
}

fn clipboard_list_output(input: &SearchInput<'_>, paused: bool, has_clips: bool) -> SearchOutput {
    let mut rows: Vec<ResultRow> = input
        .clipboard
        .iter()
        .take(input.max_rows)
        .map(|clip| clip_row(clip, input.now))
        .collect();
    if rows.is_empty() && paused {
        let resume = builtin_candidates(true, has_clips)
            .into_iter()
            .find(|b| b.action == BuiltinAction::ToggleClipboard);
        if let Some(builtin) = resume {
            rows.push(builtin.row);
        }
    }
    SearchOutput {
        rows,
        calc_error: None,
    }
}

fn suggestions(input: &SearchInput<'_>, has_clips: bool) -> Vec<ResultRow> {
    const SUGGESTION_LIMIT: usize = 10;
    const RECENT_LIMIT: usize = 5;
    let mut rows: Vec<ResultRow> = Vec::new();
    let mut included: Vec<String> = Vec::new();

    // 1. Frequently/recently used launch entries.
    let mut recents: Vec<(String, f64, bool, usize)> = Vec::new();
    for (i, app) in input.catalog.apps.iter().enumerate() {
        let heat = input.usage.hotness(&app.id, input.now);
        if heat > 0.0 {
            recents.push((app.id.clone(), heat, true, i));
        }
    }
    for (i, command) in input.catalog.commands.iter().enumerate() {
        let heat = input.usage.hotness(&command.id, input.now);
        if heat > 0.0 {
            recents.push((command.id.clone(), heat, false, i));
        }
    }
    recents.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    for (id, _, is_app, index) in recents.into_iter().take(RECENT_LIMIT) {
        if rows.len() >= SUGGESTION_LIMIT {
            break;
        }
        let row = if is_app {
            app_row(&input.catalog.apps[index], true)
        } else {
            command_row(&input.catalog.commands[index], true)
        };
        included.push(id);
        rows.push(row);
    }

    // 2. Quick actions.
    for builtin in builtin_candidates(input.paused, has_clips) {
        let quick = matches!(
            builtin.action,
            BuiltinAction::ToggleClipboard
                | BuiltinAction::ClearClipboard
                | BuiltinAction::OpenCommands
                | BuiltinAction::ReloadCatalog
                | BuiltinAction::Quit
        );
        if quick && rows.len() < SUGGESTION_LIMIT {
            rows.push(builtin.row);
        }
    }

    // 3. Fill remaining slots with the first apps so a fresh install is immediately useful.
    if rows.len() < SUGGESTION_LIMIT && !input.catalog.apps.is_empty() {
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
            if included.iter().any(|id| id == &app.id) {
                continue;
            }
            included.push(app.id.clone());
            rows.push(app_row(app, false));
        }
    }

    rows.truncate(input.max_rows.min(SUGGESTION_LIMIT));
    rows
}

fn calc_row(expression: &str, evaluation: &calc::Evaluation) -> ResultRow {
    ResultRow::new(
        format!("calc:{expression}"),
        RowKind::Calculator,
        evaluation.formatted.clone(),
        format!("Calculator · {expression}"),
        "Copy",
        Action::CopyCalculator {
            expression: expression.to_owned(),
            value: evaluation.formatted.clone(),
        },
    )
}

fn app_row(app: &AppEntry, recent: bool) -> ResultRow {
    let subtitle = if recent {
        "Application · Recent"
    } else {
        "Application"
    };
    ResultRow::new(
        app.id.clone(),
        RowKind::App,
        app.name.clone(),
        subtitle,
        "Open",
        Action::Launch {
            name: app.name.clone(),
            target: LaunchTarget::Shortcut(app.path.clone()),
        },
    )
}

fn command_row(command: &CommandEntry, recent: bool) -> ResultRow {
    let kind = command.target.kind_label();
    let subtitle = if recent || command.subtitle.is_empty() {
        if recent {
            format!("{kind} · Recent")
        } else {
            kind.to_owned()
        }
    } else {
        format!("{kind} · {}", command.subtitle)
    };
    let meta = if matches!(command.target, LaunchTarget::Script { .. }) {
        "Run"
    } else {
        "Open"
    };
    ResultRow::new(
        command.id.clone(),
        RowKind::Command,
        command.name.clone(),
        subtitle,
        meta,
        Action::Launch {
            name: command.name.clone(),
            target: command.target.clone(),
        },
    )
}

fn window_row(window: &WindowEntry) -> ResultRow {
    let mut subtitle = String::from("Window");
    if !window.app.is_empty() {
        subtitle.push_str(" · ");
        subtitle.push_str(&window.app);
    }
    if window.minimized {
        subtitle.push_str(" · Minimized");
    }
    ResultRow::new(
        window.id(),
        RowKind::Window,
        window.title.clone(),
        subtitle,
        "Switch",
        Action::FocusWindow {
            hwnd: window.hwnd,
            title: window.title.clone(),
        },
    )
}

fn clip_row(clip: &ClipEntry, now: u64) -> ResultRow {
    let title = clip.collapsed(CLIP_TITLE_CHARS);
    let mut subtitle = String::from("Clipboard");
    if clip.lines > 1 {
        subtitle.push_str(&format!(" · {} lines", clip.lines));
    }
    subtitle.push_str(" · ");
    subtitle.push_str(&clip.relative_time(now));
    ResultRow::new(
        clip.id.clone(),
        RowKind::Clipboard,
        title,
        subtitle,
        "Copy",
        Action::CopyClipboard {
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
                "Run",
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
                "Run",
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
                "Clear…",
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
        id: "builtin:open-commands".into(),
        row: ResultRow::new(
            "builtin:open-commands",
            RowKind::Action,
            "Open commands.toml",
            "Add apps, scripts, and URLs",
            "Edit",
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
            "Show Rune Command settings and commands",
            "Open",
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
            "Run",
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
            "Quit Rune Command",
            "Stop the overlay, clipboard watcher, and tray icon",
            "Quit",
            Action::Builtin(BuiltinAction::Quit),
        ),
        action: BuiltinAction::Quit,
        keywords: &["quit", "exit", "close", "stop", "shutdown"],
    });
    out
}

fn fuzzy_score(text: &str, needle: &str, matcher: &mut Matcher) -> Option<u32> {
    if needle.is_empty() {
        return Some(0);
    }
    let mut hay_buf = Vec::new();
    let mut needle_buf = Vec::new();
    let hay = Utf32Str::new(text, &mut hay_buf);
    let pat = Utf32Str::new(needle, &mut needle_buf);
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
        if !needle.is_empty() && title.is_ascii() && needle.is_ascii() {
            if title.eq_ignore_ascii_case(needle) {
                score *= 1.08;
            } else if title
                .as_bytes()
                .get(..needle.len())
                .is_some_and(|p| p.eq_ignore_ascii_case(needle.as_bytes()))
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
    let keywords: Vec<&str> = command.keywords.iter().map(String::as_str).collect();
    let subtitle = (!command.subtitle.is_empty()).then_some(command.subtitle.as_str());
    let score = score_fields(&command.name, &keywords, subtitle, needle, matcher)?;
    Some(score * input.usage.boost(&command.id, input.now))
}

fn window_match(window: &WindowEntry, needle: &str, matcher: &mut Matcher) -> Option<f32> {
    let app = (!window.app.is_empty()).then_some(window.app.as_str());
    score_fields(&window.title, &[], app, needle, matcher)
}

fn clip_match(clip: &ClipEntry, needle: &str, matcher: &mut Matcher) -> Option<f32> {
    let collapsed = clip.collapsed(CLIP_TITLE_CHARS);
    let title_score = fuzzy_score(&collapsed, needle, matcher);
    let prefix_end = clip
        .text
        .char_indices()
        .nth(MAX_SEARCH_CHARS)
        .map_or(clip.text.len(), |(index, _)| index);
    let full_score = fuzzy_score(&clip.text[..prefix_end], needle, matcher);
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

fn highlight_spans(text: &str, needle: &str, matcher: &mut Matcher) -> Vec<(usize, usize)> {
    if needle.is_empty() || text.is_empty() || text.len() > 4096 {
        return Vec::new();
    }
    let mut hay_buf = Vec::new();
    let mut needle_buf = Vec::new();
    let hay = Utf32Str::new(text, &mut hay_buf);
    let pat = Utf32Str::new(needle, &mut needle_buf);
    let mut indices: Vec<u32> = Vec::new();
    if matcher.fuzzy_indices(hay, pat, &mut indices).is_none() {
        return Vec::new();
    }
    indices.sort_unstable();
    indices.dedup();

    let mut offsets: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    offsets.push(text.len());
    let char_count = offsets.len() - 1;
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for index in indices {
        let index = index as usize;
        if index >= char_count {
            continue;
        }
        let (start, end) = (offsets[index], offsets[index + 1]);
        if let Some(last) = spans.last_mut()
            && last.1 == start
        {
            last.1 = end;
        } else {
            spans.push((start, end));
        }
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    fn app(name: &str) -> AppEntry {
        AppEntry {
            id: format!("app:{}", name.to_lowercase()),
            name: name.to_owned(),
            path: format!("C:/Start Menu/{name}.lnk").into(),
            keywords: vec![],
        }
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
            minimized: false,
        }
    }

    fn catalog() -> Catalog {
        Catalog {
            apps: vec![
                app("Visual Studio Code"),
                app("Microsoft Edge"),
                app("Calculator"),
                app("Terminal"),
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
            ],
            issues: vec![],
            scan_issues: vec![],
            apps_loaded: true,
        }
    }

    fn windows() -> Vec<WindowEntry> {
        vec![
            window(101, "rune-command — Visual Studio Code", "Code"),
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
        ]
    }

    fn run<'a>(
        query: &'a str,
        scope: Scope,
        catalog: &'a Catalog,
        windows: &'a [WindowEntry],
        clipboard: &'a [ClipEntry],
        usage: &'a Usage,
        paused: bool,
    ) -> SearchOutput {
        search(&SearchInput {
            query,
            scope,
            catalog,
            windows,
            clipboard,
            usage,
            paused,
            now: NOW,
            max_rows: MAX_ROWS,
        })
    }

    #[test]
    fn fuzzy_search_ranks_apps_and_commands() {
        let catalog = catalog();
        let usage = Usage::default();
        let out = run("code", Scope::All, &catalog, &[], &[], &usage, false);
        assert_eq!(out.rows[0].title, "Visual Studio Code");
        assert_eq!(out.rows[0].kind, RowKind::App);
        assert!(
            !out.rows[0].spans.is_empty(),
            "matched letters are highlighted"
        );
        let title = &out.rows[0].title;
        for &(start, end) in &out.rows[0].spans {
            assert!(title.is_char_boundary(start) && title.is_char_boundary(end));
            assert!(start < end);
        }

        let out = run("ship", Scope::All, &catalog, &[], &[], &usage, false);
        assert_eq!(
            out.rows[0].title, "Deploy blog",
            "keyword match finds scripts"
        );
        assert!(out.rows[0].subtitle.contains("Script"));

        let out = run("visual code", Scope::All, &catalog, &[], &[], &usage, false);
        assert_eq!(
            out.rows[0].title, "Visual Studio Code",
            "spaces in a query are compacted"
        );
    }

    #[test]
    fn frecency_reorders_matches_but_never_invents_them() {
        let catalog = catalog();
        let mut usage = Usage::default();
        // Without usage, Microsoft Edge ranks below Visual Studio Code for "code" (name match).
        let base = run("code", Scope::All, &catalog, &[], &[], &usage, false);
        assert_eq!(base.rows[0].title, "Visual Studio Code");
        // Boost an unrelated app; it must not appear for "code".
        for _ in 0..20 {
            usage.record("app:terminal", NOW);
        }
        let out = run("code", Scope::All, &catalog, &[], &[], &usage, false);
        assert!(out.rows.iter().all(|r| r.title != "Terminal"));
        // Now boost a real match and check the ordering changes.
        for _ in 0..20 {
            usage.record("app:calculator", NOW);
        }
        let out = run("calc", Scope::All, &catalog, &[], &[], &usage, false);
        assert_eq!(out.rows[0].title, "Calculator");
    }

    #[test]
    fn calculator_is_inline_and_explicit_mode_is_exclusive() {
        let catalog = catalog();
        let usage = Usage::default();
        let out = run("2+2", Scope::All, &catalog, &[], &[], &usage, false);
        assert_eq!(out.rows[0].kind, RowKind::Calculator);
        assert_eq!(out.rows[0].title, "4");
        assert_eq!(out.rows[0].meta, "Copy");
        assert_eq!(
            out.rows
                .iter()
                .filter(|r| r.kind == RowKind::Calculator)
                .count(),
            1,
            "the calculator card is rendered once at the top"
        );

        let out = run("= sqrt(144)", Scope::All, &catalog, &[], &[], &usage, false);
        assert_eq!(out.rows.len(), 1);
        assert_eq!(out.rows[0].title, "12");
        assert!(out.calc_error.is_none());

        let out = run("=2+", Scope::All, &catalog, &[], &[], &usage, false);
        assert!(out.rows.is_empty());
        assert_eq!(out.calc_error.as_deref(), Some("Keep typing an expression"));

        let out = run("=1/0", Scope::All, &catalog, &[], &[], &usage, false);
        assert_eq!(out.calc_error.as_deref(), Some("Division by zero"));

        let out = run("42", Scope::All, &catalog, &[], &[], &usage, false);
        assert!(out.rows.iter().all(|r| r.kind != RowKind::Calculator));
    }

    #[test]
    fn calculator_is_not_injected_outside_all_scope() {
        let catalog = catalog();
        let usage = Usage::default();
        let out = run(
            "2+2",
            Scope::Windows,
            &catalog,
            &windows(),
            &clips(),
            &usage,
            false,
        );
        assert!(out.rows.iter().all(|r| r.kind != RowKind::Calculator));
        assert!(out.rows.iter().all(|r| r.kind == RowKind::Window));
    }

    #[test]
    fn typed_urls_create_a_dynamic_row_above_ranked_matches() {
        let catalog = catalog();
        let usage = Usage::default();
        let out = run(
            "github.com/rust-lang",
            Scope::All,
            &catalog,
            &[],
            &[],
            &usage,
            false,
        );
        assert_eq!(out.rows[0].kind, RowKind::Url);
        assert_eq!(out.rows[0].title, "github.com/rust-lang");
        assert!(matches!(
            &out.rows[0].action,
            Action::Launch { target: LaunchTarget::Url(url), .. } if url == "https://github.com/rust-lang"
        ));
        let out = run(
            "github.com",
            Scope::Windows,
            &catalog,
            &windows(),
            &[],
            &usage,
            false,
        );
        assert!(
            out.rows.iter().all(|r| r.kind != RowKind::Url),
            "URL rows are All-only"
        );
    }

    #[test]
    fn scopes_filter_sources() {
        let catalog = catalog();
        let usage = Usage::default();
        let wins = windows();
        let clips = clips();

        let out = run("", Scope::Windows, &catalog, &wins, &clips, &usage, false);
        let kinds: Vec<RowKind> = out.rows.iter().map(|r| r.kind).collect();
        assert_eq!(kinds, vec![RowKind::Window; 3]);
        assert_eq!(out.rows[0].title, "rune-command — Visual Studio Code");
        assert!(out.rows[0].subtitle.contains("Code"));

        let out = run("", Scope::Clipboard, &catalog, &wins, &clips, &usage, false);
        let kinds: Vec<RowKind> = out.rows.iter().map(|r| r.kind).collect();
        assert_eq!(kinds, vec![RowKind::Clipboard; 3]);
        assert_eq!(out.rows[0].title, "git rebase -i HEAD~3");
        assert!(
            out.rows[0]
                .detail
                .as_deref()
                .unwrap()
                .contains("git rebase")
        );
        assert!(out.rows[1].subtitle.contains("2 lines"));

        let out = run(
            "edge",
            Scope::Windows,
            &catalog,
            &wins,
            &clips,
            &usage,
            false,
        );
        assert_eq!(out.rows[0].kind, RowKind::Window);
        assert!(out.rows.iter().all(|r| r.kind == RowKind::Window));
        assert!(
            out.rows
                .iter()
                .any(|r| r.title.contains("Rust Documentation"))
        );

        let out = run(
            "cargo",
            Scope::Clipboard,
            &catalog,
            &wins,
            &clips,
            &usage,
            false,
        );
        assert_eq!(out.rows[0].title, "cargo test --all-targets");
        assert_eq!(out.rows[0].spans.first().map(|s| s.0), Some(0));
    }

    #[test]
    fn clipboard_matches_body_text_and_ui_copy_row() {
        let catalog = catalog();
        let usage = Usage::default();
        let clips = clips();
        let out = run(
            "lazy dog",
            Scope::Clipboard,
            &catalog,
            &[],
            &clips,
            &usage,
            false,
        );
        assert_eq!(out.rows.len(), 1);
        assert_eq!(out.rows[0].id, "clip-2");
        assert!(out.rows[0].subtitle.starts_with("Clipboard · 2 lines · "));
        assert!(
            out.rows[0]
                .detail
                .as_deref()
                .unwrap()
                .contains("Second line")
        );
    }

    #[test]
    fn all_scope_mixes_windows_clipboard_apps_and_actions() {
        let catalog = catalog();
        let usage = Usage::default();
        let wins = windows();
        let clips = clips();

        let out = run("git", Scope::All, &catalog, &wins, &clips, &usage, false);
        assert!(
            out.rows
                .iter()
                .any(|r| r.kind == RowKind::Clipboard && r.id == "clip-1")
        );
        assert!(
            out.rows
                .iter()
                .any(|r| r.kind == RowKind::Command && r.title == "Open GitHub")
        );

        let out = run(
            "terminal",
            Scope::All,
            &catalog,
            &wins,
            &clips,
            &usage,
            false,
        );
        assert!(out.rows.iter().any(|r| r.kind == RowKind::App));
        assert!(
            out.rows
                .iter()
                .any(|r| r.kind == RowKind::Window && r.title == "Windows Terminal")
        );
    }

    #[test]
    fn empty_all_suggestions_start_with_recent_launches() {
        let catalog = catalog();
        let mut usage = Usage::default();
        let out = run(
            "",
            Scope::All,
            &catalog,
            &windows(),
            &clips(),
            &usage,
            false,
        );
        assert!(
            out.rows
                .iter()
                .all(|r| r.kind == RowKind::Action || r.kind == RowKind::App)
        );
        assert_eq!(out.rows[0].title, "Pause clipboard history");
        assert!(
            out.rows
                .iter()
                .any(|r| r.title == "Clear clipboard history…")
        );
        assert!(out.rows.iter().any(|r| r.kind == RowKind::App));
        assert!(out.rows.len() <= 10);

        usage.record("app:terminal", NOW);
        usage.record("cmd:open-github", NOW);
        let out = run(
            "",
            Scope::All,
            &catalog,
            &windows(),
            &clips(),
            &usage,
            false,
        );
        assert_eq!(out.rows[0].title, "Terminal");
        assert!(out.rows[0].subtitle.contains("Recent"));
        assert_eq!(out.rows[1].title, "Open GitHub");
        assert!(
            out.rows.iter().filter(|r| r.id == "app:terminal").count() == 1,
            "no duplicate fill app"
        );
    }

    #[test]
    fn pause_action_label_tracks_state() {
        let catalog = catalog();
        let usage = Usage::default();
        let out = run("pause", Scope::All, &catalog, &[], &clips(), &usage, false);
        assert_eq!(out.rows[0].title, "Pause clipboard history");
        let out = run("resume", Scope::All, &catalog, &[], &clips(), &usage, true);
        assert_eq!(out.rows[0].title, "Resume clipboard history");
        assert_eq!(
            out.rows[0].action.builtin(),
            Some(BuiltinAction::ToggleClipboard)
        );
        // Without history there is nothing to clear.
        let out = run("clear", Scope::All, &catalog, &[], &[], &usage, false);
        assert!(
            out.rows
                .iter()
                .all(|r| r.action.builtin() != Some(BuiltinAction::ClearClipboard))
        );
    }

    #[test]
    fn paused_empty_clipboard_scope_offers_resume_row() {
        let catalog = catalog();
        let usage = Usage::default();
        let out = run("", Scope::Clipboard, &catalog, &[], &[], &usage, true);
        assert_eq!(out.rows.len(), 1);
        assert_eq!(out.rows[0].title, "Resume clipboard history");
        assert_eq!(
            out.rows[0].action.builtin(),
            Some(BuiltinAction::ToggleClipboard)
        );
        let out = run("", Scope::Clipboard, &catalog, &[], &[], &usage, false);
        assert!(out.rows.is_empty());
    }

    #[test]
    fn result_cap_is_respected() {
        let catalog = catalog();
        let usage = Usage::default();
        let windows_many: Vec<WindowEntry> = (0..120)
            .map(|i| window(i + 1, &format!("Document {i}"), "Editor"))
            .collect();
        let out = search(&SearchInput {
            query: "",
            scope: Scope::Windows,
            catalog: &catalog,
            windows: &windows_many,
            clipboard: &[],
            usage: &usage,
            paused: false,
            now: NOW,
            max_rows: 12,
        });
        assert_eq!(out.rows.len(), 12);
    }

    #[test]
    fn highlight_spans_handle_unicode_and_no_match() {
        let mut matcher = Matcher::new(Config::DEFAULT);
        let spans = highlight_spans("Café Notes", "cafe", &mut matcher);
        // "é" does not equal "e" under codepoint matching, so the fuzzy match uses c, a, f, e in order
        // only if an e exists; there is none, so no spans is valid. A real unicode match:
        let spans_ok = highlight_spans("Café Notes", "caf", &mut matcher);
        assert_eq!(
            spans_ok.first().map(|s| &"Café Notes"[s.0..s.1]),
            Some("Caf")
        );
        // Ensure byte boundaries remain valid for any spans returned.
        for &(start, end) in spans.iter().chain(spans_ok.iter()) {
            assert!("Café Notes".is_char_boundary(start));
            assert!("Café Notes".is_char_boundary(end));
        }
    }
}
