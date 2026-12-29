use super::*;

pub(super) fn eval_row(eval: crate::eval::EvaluationResult) -> ResultRow {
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

pub(super) fn history_row(entry: &crate::eval::EvalHistoryEntry) -> ResultRow {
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

pub(super) fn app_row(app: &AppEntry, recent: bool) -> ResultRow {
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

pub(super) fn script_pattern_for(command: &CommandEntry) -> Option<crate::quicklink::Pattern> {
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

pub(super) fn script_command_row(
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

pub(super) fn command_row(command: &CommandEntry, recent: bool) -> ResultRow {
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

pub(super) fn snippet_row(snippet: &crate::model::SnippetEntry, recent: bool) -> ResultRow {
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

pub(super) fn quicklink_match(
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

pub(super) fn quicklink_row(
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

pub(super) fn window_row(window: &WindowEntry, pinned: bool) -> ResultRow {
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

pub(super) fn clip_row(clip: &ClipEntry, now: u64) -> ResultRow {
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
