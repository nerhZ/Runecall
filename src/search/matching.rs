use super::*;

pub(super) fn fuzzy_score(text: &str, needle: &str, matcher: &mut Matcher) -> Option<u32> {
    if needle.is_empty() {
        return Some(0);
    }
    matcher.fuzzy_match(text, needle)
}

/// Score a candidate across title, keyword list, and optional secondary text.
pub(super) fn score_fields<'a>(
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

pub(super) fn app_match(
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

pub(super) fn command_match(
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
pub(super) fn snippet_keywords(snippet: &crate::model::SnippetEntry) -> Vec<&str> {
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
pub(super) fn snippet_prefix_score(
    snippet: &crate::model::SnippetEntry,
    raw_query: &str,
) -> Option<f32> {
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

pub(super) fn snippet_match(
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

pub(super) fn window_match(
    window: &WindowEntry,
    needle: &str,
    matcher: &mut Matcher,
) -> Option<f32> {
    let app = (!window.app.is_empty()).then_some(window.app.as_str());
    score_fields(
        &window.title,
        std::iter::empty::<&str>(),
        app,
        needle,
        matcher,
    )
}

pub(super) fn clip_match(clip: &ClipEntry, needle: &str, matcher: &mut Matcher) -> Option<f32> {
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

pub(super) fn builtin_match(
    builtin: &BuiltinCandidate,
    needle: &str,
    matcher: &mut Matcher,
) -> Option<f32> {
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
pub(super) fn highlight_spans(
    text: &str,
    needle: &str,
    matcher: &mut Matcher,
) -> Vec<(usize, usize)> {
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
