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

/// Common one/two-letter English words that should not flash command hints while an argument
/// is still only one or two characters long.
pub(crate) fn is_short_prose_token(input: &str) -> bool {
    matches!(
        input.trim().to_ascii_lowercase().as_str(),
        "a" | "i"
            | "am"
            | "an"
            | "as"
            | "at"
            | "be"
            | "by"
            | "do"
            | "go"
            | "he"
            | "hi"
            | "if"
            | "in"
            | "is"
            | "it"
            | "me"
            | "my"
            | "no"
            | "of"
            | "oh"
            | "ok"
            | "on"
            | "or"
            | "so"
            | "to"
            | "up"
            | "us"
            | "we"
    )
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
    let mut words = keyword.split_whitespace();
    let Some(first) = words.next() else {
        return false;
    };
    let mut idx = 0usize;
    let Some((tok, _, _)) = tokens.get(idx) else {
        return false;
    };
    if !tok.eq_ignore_ascii_case(first) {
        return false;
    }
    idx += 1;
    for word in words {
        let Some((tok, _, _)) = tokens.get(idx) else {
            return false;
        };
        if !tok.eq_ignore_ascii_case(word) {
            return false;
        }
        idx += 1;
    }
    true
}

fn keyword_rank(keyword: &str) -> (usize, usize) {
    (keyword.split_whitespace().count(), keyword.len())
}

fn longest_keyword(
    tokens: &[(&str, usize, usize)],
    keywords: &[&'static str],
) -> Option<(&'static str, usize)> {
    let keyword = keywords
        .iter()
        .copied()
        .filter(|keyword| matches_keyword(tokens, keyword))
        .max_by_key(|keyword| keyword_rank(keyword))?;
    Some((keyword, keyword_rank(keyword).0))
}

fn longest_choice<T: Copy>(
    tokens: &[(&str, usize, usize)],
    choices: &[(&'static str, T)],
) -> Option<(T, usize)> {
    let (keyword, value) = choices
        .iter()
        .copied()
        .filter(|(keyword, _)| matches_keyword(tokens, keyword))
        .max_by_key(|(keyword, _)| keyword_rank(keyword))?;
    Some((value, keyword_rank(keyword).0))
}

fn keyword_rest<'a>(
    tokens: &[(&str, usize, usize)],
    trimmed: &'a str,
    keyword_words: usize,
    connectors: &[&str],
) -> Option<&'a str> {
    if tokens.len() <= keyword_words {
        return None;
    }
    let mut arg_index = keyword_words;
    let has_connector = tokens.get(arg_index).is_some_and(|(token, _, _)| {
        connectors.iter().any(|connector| {
            token.eq_ignore_ascii_case(connector)
                && (tokens.len() > arg_index + 1 || *token == *connector)
        })
    });
    if has_connector {
        arg_index += 1;
    }
    let first = tokens.get(arg_index)?;
    Some(&trimmed[first.1..])
}

fn keyword_prefix<'a, T>(
    input: &'a str,
    connectors: &[&str],
    pick: impl FnOnce(&[(&str, usize, usize)]) -> Option<(T, usize)>,
) -> Option<(T, &'a str)> {
    let trimmed = command_text(input);
    if trimmed.is_empty() {
        return None;
    }
    let tokens = words_with_offsets(trimmed);
    let (value, keyword_words) = pick(&tokens)?;
    let arg = keyword_rest(&tokens, trimmed, keyword_words, connectors)?;
    Some((value, arg))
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
    let (keyword, arg) = keyword_prefix(input, connectors, |tokens| {
        longest_keyword(tokens, keywords)
    })?;
    Some(KeywordArg { keyword, arg })
}

/// Match a keyword from `choices` and return its mapped value with the remaining argument.
pub(crate) fn split_keyword_choice<'a, T: Copy>(
    input: &'a str,
    choices: &[(&'static str, T)],
    connectors: &[&str],
) -> Option<(T, &'a str)> {
    keyword_prefix(input, connectors, |tokens| longest_choice(tokens, choices))
}

/// Match a route keyword such as `drive` or `travel time`, optionally consume `from`, and split
/// the remaining `<origin> to <destination>` argument.
pub(crate) fn split_route<'a>(
    input: &'a str,
    keywords: &[&'static str],
) -> Option<(&'a str, &'a str)> {
    let (_, arg) = keyword_prefix(input, &["from"], |tokens| longest_keyword(tokens, keywords))?;
    split_on_word(arg, "to")
}

/// Split a bare route body such as `"London to Manchester"` into its two places.
pub(crate) fn split_route_body(input: &str) -> Option<(&str, &str)> {
    split_on_word(command_text(input), "to")
}

fn split_on_word<'a>(input: &'a str, word: &str) -> Option<(&'a str, &'a str)> {
    let tokens = words_with_offsets(input);
    tokens
        .iter()
        .filter(|(token, _, _)| token.eq_ignore_ascii_case(word))
        .find_map(|(_, start, end)| {
            let left = input[..*start].trim();
            let right = input[*end..].trim();
            (!left.is_empty() && !right.is_empty()).then_some((left, right))
        })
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
        // Uppercase `IN` is kept as a country code argument, while lowercase `in` stays incomplete.
        assert_eq!(
            split_keyword_arg("holiday IN", keywords, connectors),
            Some(KeywordArg {
                keyword: "holiday",
                arg: "IN",
            })
        );
        assert_eq!(
            split_keyword_arg("holiday IN Japan", keywords, connectors),
            Some(KeywordArg {
                keyword: "holiday",
                arg: "Japan",
            })
        );

        let choices = [("golden hour", 1_u8), ("sunrise", 2)];
        assert_eq!(
            split_keyword_choice("Golden Hour for Lisbon?", &choices, connectors),
            Some((1, "Lisbon"))
        );
        assert_eq!(
            split_keyword_choice("sunrise in Tokyo", &choices, connectors),
            Some((2, "Tokyo"))
        );
        assert_eq!(
            split_keyword_choice("sunrise in", &choices, connectors),
            None
        );
        assert_eq!(
            split_keyword_choice("sunny Tokyo", &choices, connectors),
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
        assert_eq!(
            split_route("drive To Kwa Wan to Central", keywords),
            Some(("To Kwa Wan", "Central"))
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
