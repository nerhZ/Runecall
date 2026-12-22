//! Snippet placeholder expansion.
//!
//! Supported placeholders: `{date}`, `{time}`, `{clipboard}`, `{cursor}`, `{uuid}`, `{random:N}`,
//! `{datetime:...}`, plus named pattern arguments such as `{name}`. Literal braces are written
//! `{{` and `}}`. Unknown placeholders are left untouched.

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SnippetContext {
    pub date: String,
    pub time: String,
    pub clipboard: String,
    /// Named argument values from a snippet invocation pattern, in pattern order.
    pub args: Vec<(String, String)>,
}

use unicode_segmentation::UnicodeSegmentation;

/// Names of brace placeholders in a template, ignoring escaped `{{` / `}}`.
pub fn placeholder_names(template: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = template;
    while !rest.is_empty() {
        let Some(pos) = rest.find(['{', '}']) else {
            break;
        };
        rest = &rest[pos..];
        if let Some(after) = rest.strip_prefix("{{") {
            rest = after;
            continue;
        }
        if let Some(after) = rest.strip_prefix("}}") {
            rest = after;
            continue;
        }
        if rest.starts_with('}') {
            rest = &rest[1..];
            continue;
        }
        let Some(end) = rest[1..].find('}').map(|i| i + 1) else {
            break;
        };
        names.push(rest[1..end].to_owned());
        rest = &rest[end + 1..];
    }
    names
}

fn placeholder_value(name: &str, ctx: &SnippetContext) -> Option<String> {
    match name {
        "date" => return Some(ctx.date.clone()),
        "time" => return Some(ctx.time.clone()),
        "clipboard" => return Some(ctx.clipboard.clone()),
        "uuid" => return crate::eval::generators::generate_uuid_v4().ok(),
        "random" => {
            return crate::eval::generators::random_alphanumeric(12).ok();
        }
        "datetime" => return datetime_value("iso"),
        _ => {}
    }
    if let Some(spec) = name.strip_prefix("random:") {
        let len = spec.trim().parse::<usize>().ok()?;
        if !(1..=256).contains(&len) {
            return None;
        }
        return crate::eval::generators::random_alphanumeric(len).ok();
    }
    if let Some(spec) = name.strip_prefix("datetime:") {
        return datetime_value(spec);
    }
    if let Some((_, value)) = ctx.args.iter().find(|(key, _)| key == name) {
        return Some(value.clone());
    }
    None
}

fn datetime_value(spec: &str) -> Option<String> {
    use chrono::SecondsFormat;
    use chrono::format::{Item, StrftimeItems};
    let now = chrono::Local::now();
    let value = match spec.trim() {
        "" | "iso" | "iso8601" => now.to_rfc3339_opts(SecondsFormat::Secs, true),
        "date" => now.format("%Y-%m-%d").to_string(),
        "time" => now.format("%H:%M").to_string(),
        "unix" => now.timestamp().to_string(),
        "unix_ms" => now.timestamp_millis().to_string(),
        format => {
            if StrftimeItems::new(format).any(|item| matches!(item, Item::Error)) {
                return None;
            }
            now.format(format).to_string()
        }
    };
    Some(value)
}

/// Expand a snippet. Returns the expanded text and how many extended grapheme clusters (matching
/// Windows caret steps, including `\r\n` and multi-scalar emoji) to move left after pasting.
pub fn expand_snippet(template: &str, ctx: &SnippetContext) -> (String, usize) {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    let mut cursor_byte: Option<usize> = None;
    while !rest.is_empty() {
        // Find the next brace of interest; copy ordinary text in bulk.
        let next = rest.find(['{', '}']);
        let Some(pos) = next else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];
        if let Some(after) = rest.strip_prefix("{{") {
            out.push('{');
            rest = after;
            continue;
        }
        if let Some(after) = rest.strip_prefix("}}") {
            out.push('}');
            rest = after;
            continue;
        }
        if rest.starts_with('}') {
            // Unmatched closing brace is literal.
            out.push('}');
            rest = &rest[1..];
            continue;
        }
        // Opening placeholder: find the closing brace on the same line.
        let Some(end) = rest[1..].find('}').map(|i| i + 1) else {
            out.push_str(rest);
            break;
        };
        let name = &rest[1..end];
        if name == "cursor" {
            cursor_byte = Some(out.len());
            rest = &rest[end + 1..];
            continue;
        }
        match placeholder_value(name, ctx) {
            Some(value) => {
                out.push_str(&value);
                rest = &rest[end + 1..];
            }
            None => {
                // Keep unknown placeholders verbatim, advancing past the opening brace only.
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    let cursor_left = match cursor_byte {
        Some(byte) => out[byte..].graphemes(true).count(),
        None => 0,
    };
    (out, cursor_left)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> SnippetContext {
        SnippetContext {
            date: "2026-12-18".into(),
            time: "09:41".into(),
            clipboard: "CLIP".into(),
            args: vec![
                ("name".into(), "Alex".into()),
                ("role".into(), "Engineer".into()),
            ],
        }
    }

    #[test]
    fn expands_known_placeholders_and_escapes() {
        let (out, left) = expand_snippet(
            "On {date} at {time}: {{literal}} {clipboard} {unknown}",
            &ctx(),
        );
        assert_eq!(out, "On 2026-12-18 at 09:41: {literal} CLIP {unknown}");
        assert_eq!(left, 0);
    }

    #[test]
    fn expands_named_arguments() {
        let (out, left) = expand_snippet("Hi {name}, the {role}!", &ctx());
        assert_eq!(out, "Hi Alex, the Engineer!");
        assert_eq!(left, 0);
        assert_eq!(
            placeholder_names("Hi {name}, {{name}} {date} {random:8} {datetime:%H}"),
            vec!["name", "date", "random:8", "datetime:%H"]
        );
    }

    #[test]
    fn expands_uuid_random_and_datetime_placeholders() {
        let (uuid, _) = expand_snippet("{uuid}", &ctx());
        assert_eq!(uuid.len(), 36);
        assert_eq!(uuid.chars().filter(|&c| c == '-').count(), 4);
        assert_eq!(uuid.as_bytes()[14], b'4');

        let (random, _) = expand_snippet("{random:16} {random}", &ctx());
        let parts: Vec<&str> = random.split(' ').collect();
        assert_eq!(parts[0].len(), 16);
        assert!(parts[0].chars().all(|c| c.is_ascii_alphanumeric()));
        assert_eq!(parts[1].len(), 12);
        assert!(parts[1].chars().all(|c| c.is_ascii_alphanumeric()));

        let (iso, _) = expand_snippet("{datetime:iso}", &ctx());
        assert!(iso.contains('T'));
        let (date, _) = expand_snippet("{datetime:date}", &ctx());
        assert_eq!(date.len(), 10);
        assert_eq!(&date[4..5], "-");
        let (custom, _) = expand_snippet("{datetime:%Y}", &ctx());
        assert_eq!(custom.len(), 4);
        let (unix, _) = expand_snippet("{datetime:unix}", &ctx());
        assert!(unix.chars().all(|c| c.is_ascii_digit()));

        // Invalid random lengths and invalid strftime specifiers stay literal instead of panicking.
        let (bad, _) = expand_snippet("{random:0} {random:999}", &ctx());
        assert_eq!(bad, "{random:0} {random:999}");
        let (bad_dt, _) = expand_snippet("{datetime:%Q} {datetime:%}", &ctx());
        assert_eq!(bad_dt, "{datetime:%Q} {datetime:%}");
    }

    #[test]
    fn cursor_is_removed_and_reports_left_move() {
        let (out, left) = expand_snippet("abc{cursor}def", &ctx());
        assert_eq!(out, "abcdef");
        assert_eq!(left, 3);
        let (out, left) = expand_snippet("é{cursor}é", &ctx());
        assert_eq!(out, "éé");
        assert_eq!(left, 1, "counts Unicode scalar values, not bytes");
        let (out, left) = expand_snippet("hello", &ctx());
        assert_eq!(out, "hello");
        assert_eq!(left, 0);
    }

    #[test]
    fn clipboard_placeholder_inside_cursor_position() {
        let (out, left) = expand_snippet(">{cursor}< {clipboard}", &ctx());
        assert_eq!(out, ">< CLIP");
        assert_eq!(left, 6);
    }

    #[test]
    fn cursor_counts_graphemes_for_crlf_and_emoji() {
        let (out, left) = expand_snippet("a{cursor}\r\nb", &ctx());
        assert_eq!(out, "a\r\nb");
        assert_eq!(left, 2, "CRLF is one caret step plus b");
        let (out, left) = expand_snippet("x{cursor}👨‍👩‍👧‍👦y", &ctx());
        assert_eq!(out, "x👨‍👩‍👧‍👦y");
        assert_eq!(left, 2, "ZWJ emoji is one grapheme step plus y");
    }
}
