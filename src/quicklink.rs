//! Quicklink pattern parsing, argument extraction, and template expansion.
//!
//! A pattern starts with a keyword and may be followed by named placeholders:
//! `gh {owner} {repo} {query}`. Earlier placeholders consume one whitespace-delimited token;
//! the final placeholder consumes the rest of the query (preserving spaces, matching the
//! legacy `{query}` behaviour). URL templates may also use the special `{clipboard}`
//! placeholder.

use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pattern {
    pub keyword: String,
    pub placeholders: Vec<String>,
}

impl Pattern {
    pub fn has_arguments(&self) -> bool {
        !self.placeholders.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedInput {
    /// One value per placeholder; missing values are empty strings.
    pub values: Vec<String>,
    /// Byte ranges of each value in the original query. Missing values use `len..len`.
    pub ranges: Vec<Range<usize>>,
}

impl ParsedInput {
    pub fn is_complete(&self) -> bool {
        self.values.iter().all(|value| !value.is_empty())
    }

    pub fn missing_index(&self) -> Option<usize> {
        self.values.iter().position(|value| value.is_empty())
    }
}

fn valid_ident(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

fn placeholder_token(token: &str) -> Option<&str> {
    let inner = token.strip_prefix('{')?.strip_suffix('}')?;
    valid_ident(inner).then_some(inner)
}

/// Parse and validate a quicklink pattern such as `gh {owner} {repo} {query}`.
pub fn parse_pattern(raw: &str) -> Result<Pattern, String> {
    let raw = raw.trim();
    let mut tokens = raw.split_whitespace();
    let Some(keyword) = tokens.next() else {
        return Err("quicklink pattern is required (for example \"gh {query}\")".to_owned());
    };
    if keyword.contains('{') || keyword.contains('}') {
        return Err(format!("invalid quicklink pattern `{raw}`"));
    }
    let mut placeholders: Vec<String> = Vec::new();
    for token in tokens {
        let Some(name) = placeholder_token(token) else {
            return Err(format!(
                "quicklink pattern `{raw}` must be `<keyword>` followed by placeholders like `{{query}}`"
            ));
        };
        if name.eq_ignore_ascii_case("clipboard") {
            return Err(format!(
                "quicklink pattern `{raw}` cannot use the reserved {{clipboard}} placeholder"
            ));
        }
        if placeholders.iter().any(|existing| existing == name) {
            return Err(format!(
                "duplicate placeholder `{{{name}}}` in quicklink pattern `{raw}`"
            ));
        }
        placeholders.push(name.to_owned());
    }
    Ok(Pattern {
        keyword: keyword.to_owned(),
        placeholders,
    })
}

/// Collect placeholder names referenced by a URL/path template, validating brace syntax.
pub fn template_placeholders(template: &str) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        if rest[..open].contains('}') {
            return Err("unmatched `}` in template".to_owned());
        }
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            return Err("unmatched `{` in template".to_owned());
        };
        let name = &after[..close];
        if name.contains('{') || !valid_ident(name) {
            return Err(format!("invalid placeholder `{{{name}}}`"));
        }
        names.push(name.to_owned());
        rest = &after[close + 1..];
    }
    if rest.contains('}') {
        return Err("unmatched `}` in template".to_owned());
    }
    Ok(names)
}

/// Substitute `{name}` placeholders in a single pass so replacement text is never re-expanded.
pub fn expand_template(
    template: &str,
    mut lookup: impl FnMut(&str) -> Option<String>,
) -> Result<String, String> {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        if rest[..open].contains('}') {
            return Err("unmatched `}` in template".to_owned());
        }
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            return Err("unmatched `{` in template".to_owned());
        };
        let name = &after[..close];
        if name.contains('{') || !valid_ident(name) {
            return Err(format!("invalid placeholder `{{{name}}}`"));
        }
        let Some(value) = lookup(name) else {
            return Err(format!("unknown placeholder `{{{name}}}`"));
        };
        out.push_str(&value);
        rest = &after[close + 1..];
    }
    if rest.contains('}') {
        return Err("unmatched `}` in template".to_owned());
    }
    out.push_str(rest);
    Ok(out)
}

/// Remainder after a leading keyword (case-insensitive) and its byte offset in `query`.
fn remainder_span<'a>(keyword: &str, query: &'a str) -> Option<(usize, &'a str)> {
    let trimmed = query.trim_start();
    let leading = query.len() - trimmed.len();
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
    Some((leading + keyword.len(), rest))
}

/// Extract the raw text after the quicklink keyword when the query starts with it.
#[cfg(test)]
pub fn query_rest<'a>(keyword: &str, query: &'a str) -> Option<&'a str> {
    remainder_span(keyword, query).map(|(_, rest)| rest)
}

/// Parse query arguments for an already-parsed pattern. Returns `None` when the query does
/// not begin with the pattern's keyword.
pub fn parse_input_with(pattern: &Pattern, query: &str) -> Option<ParsedInput> {
    let (rest_start, rest) = remainder_span(&pattern.keyword, query)?;
    let count = pattern.placeholders.len();
    if count == 0 {
        if !rest.trim().is_empty() {
            return None;
        }
        return Some(ParsedInput {
            values: Vec::new(),
            ranges: Vec::new(),
        });
    }
    let len = query.len();
    let mut pos = rest_start;
    let mut values = Vec::with_capacity(count);
    let mut ranges = Vec::with_capacity(count);
    for index in 0..count {
        while pos < len {
            let ch = query[pos..].chars().next()?;
            if ch.is_whitespace() {
                pos += ch.len_utf8();
            } else {
                break;
            }
        }
        if pos >= len {
            values.push(String::new());
            ranges.push(len..len);
            continue;
        }
        if index + 1 == count {
            let end = pos + query[pos..].trim_end().len();
            values.push(query[pos..end].to_owned());
            ranges.push(pos..end);
            pos = len;
        } else {
            let mut end = pos;
            for (offset, ch) in query[pos..].char_indices() {
                if ch.is_whitespace() {
                    break;
                }
                end = pos + offset + ch.len_utf8();
            }
            values.push(query[pos..end].to_owned());
            ranges.push(pos..end);
            pos = end;
        }
    }
    Some(ParsedInput { values, ranges })
}

#[cfg(test)]
pub fn parse_input(pattern: &str, query: &str) -> Option<ParsedInput> {
    let parsed = parse_pattern(pattern).ok()?;
    parse_input_with(&parsed, query)
}

/// Which argument is active for a caret/selection in the query field.
pub fn active_arg_index(input: &ParsedInput, anchor: usize, focus: usize) -> Option<usize> {
    let count = input.ranges.len();
    if count == 0 {
        return None;
    }
    let sel_start = anchor.min(focus);
    let sel_end = anchor.max(focus);
    if sel_start != sel_end
        && let Some(index) = input
            .ranges
            .iter()
            .position(|range| !range.is_empty() && range.start == sel_start && range.end == sel_end)
    {
        return Some(index);
    }
    let caret = focus;
    if let Some(index) = input
        .ranges
        .iter()
        .position(|range| !range.is_empty() && range.start <= caret && caret <= range.end)
    {
        return Some(index);
    }
    if let Some(index) = input
        .ranges
        .iter()
        .position(|range| !range.is_empty() && range.start > caret)
        && input.values[..index].iter().all(|value| !value.is_empty())
    {
        return Some(index);
    }
    if let Some(index) = input.missing_index() {
        return Some(index);
    }
    Some(count - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_single_and_multi_placeholder_patterns() {
        let simple = parse_pattern("gh {query}").unwrap();
        assert_eq!(simple.keyword, "gh");
        assert_eq!(simple.placeholders, vec!["query"]);

        let multi = parse_pattern("gh {owner} {repo} {query}").unwrap();
        assert_eq!(multi.placeholders, vec!["owner", "repo", "query"]);

        let bare = parse_pattern("gh").unwrap();
        assert!(bare.placeholders.is_empty());

        assert!(parse_pattern("").is_err());
        assert!(parse_pattern("gh {query} extra").is_err());
        assert!(parse_pattern("gh {a} {a}").is_err());
        assert!(parse_pattern("gh {clipboard}").is_err());
        assert!(parse_pattern("{gh}").is_err());
    }

    #[test]
    fn template_placeholders_and_expansion_are_validation_checked() {
        assert_eq!(
            template_placeholders("https://x.test/{owner}/{repo}?q={query}&c={clipboard}").unwrap(),
            vec!["owner", "repo", "query", "clipboard"]
        );
        assert!(template_placeholders("https://x.test/{query").is_err());
        assert!(template_placeholders("https://x.test/query}").is_err());
        assert!(template_placeholders("https://x.test/{bad-name}").is_err());

        let expanded = expand_template("https://x.test/{a}/{b}", |name| match name {
            "a" => Some("{b}".to_owned()),
            "b" => Some("two".to_owned()),
            _ => None,
        })
        .unwrap();
        assert_eq!(expanded, "https://x.test/{b}/two");
        assert!(expand_template("{missing}", |_| None).is_err());
    }

    #[test]
    fn parses_arguments_with_ranges_and_remainders() {
        let pattern = parse_pattern("gh {owner} {repo} {query}").unwrap();
        let input = parse_input_with(&pattern, "gh rust-lang runecall find docs").unwrap();
        assert_eq!(input.values, vec!["rust-lang", "runecall", "find docs"]);
        assert!(input.is_complete());
        assert_eq!(
            &"gh rust-lang runecall find docs"[input.ranges[0].clone()],
            "rust-lang"
        );
        assert_eq!(
            &"gh rust-lang runecall find docs"[input.ranges[2].clone()],
            "find docs"
        );

        let partial = parse_input_with(&pattern, "gh rust-lang").unwrap();
        assert_eq!(partial.values, vec!["rust-lang", "", ""]);
        assert!(!partial.is_complete());
        assert_eq!(partial.missing_index(), Some(1));
        assert!(partial.ranges[1].is_empty());

        let bare = parse_input_with(&pattern, "github search");
        assert!(bare.is_none());
        assert_eq!(query_rest("gh", "  GH foo "), Some(" foo "));
        assert_eq!(query_rest("gh", "github"), None);
    }

    #[test]
    fn active_argument_tracks_caret_and_selection() {
        let pattern = parse_pattern("gh {owner} {repo} {query}").unwrap();
        let query = "gh rust-lang runecall find docs";
        let input = parse_input_with(&pattern, query).unwrap();
        assert_eq!(active_arg_index(&input, 0, 4), Some(0));
        assert_eq!(active_arg_index(&input, 0, 7), Some(0));
        let repo = input.ranges[1].clone();
        assert_eq!(active_arg_index(&input, repo.start, repo.end), Some(1));
        assert_eq!(active_arg_index(&input, 0, query.len()), Some(2));

        let partial = parse_input_with(&pattern, "gh rust-lang ").unwrap();
        assert_eq!(
            active_arg_index(&partial, partial.ranges[1].start, partial.ranges[1].end),
            Some(1)
        );
    }
}
