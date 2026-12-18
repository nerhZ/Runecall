//! Snippet placeholder expansion.
//!
//! Supported placeholders: `{date}`, `{time}`, `{clipboard}`, `{cursor}`. Literal braces are
//! written `{{` and `}}`. Unknown placeholders are left untouched.

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SnippetContext {
    pub date: String,
    pub time: String,
    pub clipboard: String,
}

use unicode_segmentation::UnicodeSegmentation;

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
        let replacement: Option<&str> = match name {
            "date" => Some(&ctx.date),
            "time" => Some(&ctx.time),
            "clipboard" => Some(&ctx.clipboard),
            "cursor" => {
                cursor_byte = Some(out.len());
                Some("")
            }
            _ => None,
        };
        match replacement {
            Some(value) => {
                out.push_str(value);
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
