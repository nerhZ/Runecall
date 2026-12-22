//! Shared parsing for concise keyword-led commands with optional filler connectors.
//!
//! Command parsers use this so the shortest natural form (`time japan`, `sunrise tokyo`,
//! `drive bristol to bath`) behaves the same as the longer connector form (`time in japan`,
//! `sunrise in tokyo`, `drive from bristol to bath`).

/// A keyword-led command split into its matched keyword and remaining argument.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct KeywordArg<'a> {
    pub keyword: &'static str,
    pub arg: &'a str,
}

/// Trim surrounding whitespace and trailing question marks from a command query.
pub(crate) fn command_text(input: &str) -> &str {
    input.trim().trim_end_matches('?').trim()
}

/// Collapse internal runs of whitespace to single spaces.
pub(crate) fn normalize_phrase(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn words_with_offsets(input: &str) -> Vec<(&str, usize, usize)> {
    let mut out = Vec::new();
    let mut pos = 0;
    for token in input.split_whitespace() {
        let Some(rel) = input[pos..].find(token) else {
            break;
        };
        let start = pos + rel;
        let end = start + token.len();
        out.push((&input[start..end], start, end));
        pos = end;
    }
    out
}

fn matches_keyword(tokens: &[(&str, usize, usize)], keyword: &str) -> bool {
    let keywords: Vec<&str> = keyword.split_whitespace().collect();
    !keywords.is_empty()
        && tokens.len() >= keywords.len()
        && keywords
            .iter()
            .zip(tokens)
            .all(|(word, (token, _, _))| token.eq_ignore_ascii_case(word))
}

fn longest_keyword<'a>(
    tokens: &[(&str, usize, usize)],
    keywords: &[&'a str],
) -> Option<(&'a str, usize)> {
    keywords
        .iter()
        .filter(|keyword| matches_keyword(tokens, keyword))
        .map(|keyword| (*keyword, keyword.split_whitespace().count()))
        .max_by(|(a, a_words), (b, b_words)| {
            a_words.cmp(b_words).then_with(|| a.len().cmp(&b.len()))
        })
}

/// Match a whole keyword at the start of `input`, optionally consume one connector token, and
/// return the remaining argument. Matching is case-insensitive and whitespace-normalized.
///
/// Returns `None` when the keyword has no argument yet, so incomplete connector forms such as
/// `sunrise in` stay suggestions instead of starting a lookup.
pub(crate) fn split_keyword_arg<'a>(
    input: &'a str,
    keywords: &[&'static str],
    connectors: &[&str],
) -> Option<KeywordArg<'a>> {
    let trimmed = command_text(input);
    if trimmed.is_empty() {
        return None;
    }
    let tokens = words_with_offsets(trimmed);
    let (keyword, keyword_words) = longest_keyword(&tokens, keywords)?;
    if tokens.len() <= keyword_words {
        return None;
    }
    let mut arg_index = keyword_words;
    if connectors.iter().any(|connector| {
        tokens
            .get(arg_index)
            .is_some_and(|(token, _, _)| token.eq_ignore_ascii_case(connector))
    }) {
        arg_index += 1;
    }
    let first = tokens.get(arg_index)?;
    let last = tokens.last()?;
    let arg = &trimmed[first.1..last.2];
    (!arg.is_empty()).then_some(KeywordArg { keyword, arg })
}

/// Match a route keyword such as `drive` or `travel time`, optionally consume `from`, and split
/// the remaining `<origin> to <destination>` argument.
pub(crate) fn split_route<'a>(
    input: &'a str,
    keywords: &[&'static str],
) -> Option<(&'a str, &'a str)> {
    let trimmed = command_text(input);
    if trimmed.is_empty() {
        return None;
    }
    let tokens = words_with_offsets(trimmed);
    let (_, keyword_words) = longest_keyword(&tokens, keywords)?;
    if tokens.len() <= keyword_words {
        return None;
    }
    let mut arg_index = keyword_words;
    if tokens
        .get(arg_index)
        .is_some_and(|(token, _, _)| token.eq_ignore_ascii_case("from"))
    {
        arg_index += 1;
    }
    let first = tokens.get(arg_index)?;
    let arg = &trimmed[first.1..];
    split_on_word(arg, "to")
}

/// Split a bare route body such as `"London to Manchester"` into its two places.
pub(crate) fn split_route_body(input: &str) -> Option<(&str, &str)> {
    split_on_word(command_text(input), "to")
}

fn split_on_word<'a>(input: &'a str, word: &str) -> Option<(&'a str, &'a str)> {
    let tokens = words_with_offsets(input);
    let (_, start, end) = tokens
        .iter()
        .find(|(token, _, _)| token.eq_ignore_ascii_case(word))?;
    let left = input[..*start].trim();
    let right = input[*end..].trim();
    (!left.is_empty() && !right.is_empty()).then_some((left, right))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_longest_keyword_with_optional_connector() {
        let keywords = &["next bank holiday", "bank holiday", "holiday"];
        let connectors = &["in", "for"];
        assert_eq!(
            split_keyword_arg("next bank holiday japan", keywords, connectors),
            Some(KeywordArg {
                keyword: "next bank holiday",
                arg: "japan",
            })
        );
        assert_eq!(
            split_keyword_arg("Bank Holiday for Japan?", keywords, connectors),
            Some(KeywordArg {
                keyword: "bank holiday",
                arg: "Japan",
            })
        );
        assert_eq!(
            split_keyword_arg("holiday in Côte d'Ivoire", keywords, connectors),
            Some(KeywordArg {
                keyword: "holiday",
                arg: "Côte d'Ivoire",
            })
        );
        assert_eq!(split_keyword_arg("holiday in", keywords, connectors), None);
        assert_eq!(
            split_keyword_arg("next bank holiday", keywords, connectors),
            None
        );
        assert_eq!(
            split_keyword_arg("holidaymaker japan", keywords, connectors),
            None
        );
    }

    #[test]
    fn splits_routes_with_optional_from() {
        let keywords = &["travel time", "drive", "route"];
        assert_eq!(
            split_route("drive Bristol to Bath", keywords),
            Some(("Bristol", "Bath"))
        );
        assert_eq!(
            split_route("drive from Bristol to Bath?", keywords),
            Some(("Bristol", "Bath"))
        );
        assert_eq!(
            split_route("travel time New York to Los Angeles", keywords),
            Some(("New York", "Los Angeles"))
        );
        assert_eq!(split_route("drive from Bristol", keywords), None);
        assert_eq!(split_route("drive to Bath", keywords), None);
        assert_eq!(split_route("driveway Bristol to Bath", keywords), None);
    }

    #[test]
    fn collapses_whitespace_and_trailing_question_marks() {
        assert_eq!(command_text("  time   japan?  "), "time   japan");
        assert_eq!(normalize_phrase("  New   York "), "New York");
    }
}
