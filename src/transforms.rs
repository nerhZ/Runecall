//! Pure-Rust clipboard text transformations (case, whitespace, JSON, URL, Base64, hashes).

use std::collections::HashSet;

use md5::Md5;
use sha2::{Digest, Sha256};

/// A single quick transform offered in the Action Panel (`Ctrl+K`) for text clipboard items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextTransform {
    Uppercase,
    Lowercase,
    TitleCase,
    CamelCase,
    PascalCase,
    SnakeCase,
    KebabCase,
    Trim,
    JsonPretty,
    JsonMinify,
    UrlEncode,
    UrlDecode,
    Base64Encode,
    Base64Decode,
    SortLines,
    SortLinesNatural,
    DedupeLines,
    JwtDecode,
    Sha256,
    Md5,
    HtmlEncode,
    HtmlDecode,
    Slugify,
    ReverseLines,
    NumberLines,
    RemoveBlankLines,
    ExtractUrls,
    ExtractEmails,
}

impl TextTransform {
    pub const fn label(self) -> &'static str {
        match self {
            TextTransform::Uppercase => "Copy as UPPERCASE",
            TextTransform::Lowercase => "Copy as lowercase",
            TextTransform::TitleCase => "Copy as Title Case",
            TextTransform::CamelCase => "Copy as camelCase",
            TextTransform::PascalCase => "Copy as PascalCase",
            TextTransform::SnakeCase => "Copy as snake_case",
            TextTransform::KebabCase => "Copy as kebab-case",
            TextTransform::Trim => "Copy Trimmed",
            TextTransform::JsonPretty => "Format JSON (Pretty)",
            TextTransform::JsonMinify => "Minify JSON",
            TextTransform::UrlEncode => "URL Encode",
            TextTransform::UrlDecode => "URL Decode",
            TextTransform::Base64Encode => "Base64 Encode",
            TextTransform::Base64Decode => "Base64 Decode",
            TextTransform::SortLines => "Sort Lines A-Z",
            TextTransform::SortLinesNatural => "Sort Lines Naturally",
            TextTransform::DedupeLines => "Dedupe Lines",
            TextTransform::JwtDecode => "Decode JWT Header + Payload",
            TextTransform::Sha256 => "Copy SHA-256 Hash",
            TextTransform::Md5 => "Copy MD5 Hash",
            TextTransform::HtmlEncode => "HTML Entity Encode",
            TextTransform::HtmlDecode => "HTML Entity Decode",
            TextTransform::Slugify => "Copy as slug-case",
            TextTransform::ReverseLines => "Reverse Lines",
            TextTransform::NumberLines => "Number Lines",
            TextTransform::RemoveBlankLines => "Remove Blank Lines",
            TextTransform::ExtractUrls => "Extract URLs",
            TextTransform::ExtractEmails => "Extract Emails",
        }
    }

    pub const fn hud_label(self) -> &'static str {
        match self {
            TextTransform::Uppercase => "Copied uppercase",
            TextTransform::Lowercase => "Copied lowercase",
            TextTransform::TitleCase => "Copied title case",
            TextTransform::CamelCase => "Copied camelCase",
            TextTransform::PascalCase => "Copied PascalCase",
            TextTransform::SnakeCase => "Copied snake_case",
            TextTransform::KebabCase => "Copied kebab-case",
            TextTransform::Trim => "Copied trimmed",
            TextTransform::JsonPretty => "Copied formatted JSON",
            TextTransform::JsonMinify => "Copied minified JSON",
            TextTransform::UrlEncode => "Copied URL-encoded",
            TextTransform::UrlDecode => "Copied URL-decoded",
            TextTransform::Base64Encode => "Copied Base64",
            TextTransform::Base64Decode => "Copied decoded Base64",
            TextTransform::SortLines => "Copied sorted lines",
            TextTransform::SortLinesNatural => "Copied naturally sorted lines",
            TextTransform::DedupeLines => "Copied deduped lines",
            TextTransform::JwtDecode => "Copied decoded JWT",
            TextTransform::Sha256 => "Copied SHA-256",
            TextTransform::Md5 => "Copied MD5",
            TextTransform::HtmlEncode => "Copied HTML-encoded",
            TextTransform::HtmlDecode => "Copied HTML-decoded",
            TextTransform::Slugify => "Copied slug",
            TextTransform::ReverseLines => "Copied reversed lines",
            TextTransform::NumberLines => "Copied numbered lines",
            TextTransform::RemoveBlankLines => "Copied without blank lines",
            TextTransform::ExtractUrls => "Copied extracted URLs",
            TextTransform::ExtractEmails => "Copied extracted emails",
        }
    }

    /// Return the relevant transforms for `text` so the Action Panel stays uncluttered.
    pub fn available_for(text: &str) -> Vec<Self> {
        let mut out = vec![
            TextTransform::Uppercase,
            TextTransform::Lowercase,
            TextTransform::TitleCase,
        ];
        let trimmed = text.trim();
        if has_two_words(trimmed) {
            out.extend([
                TextTransform::CamelCase,
                TextTransform::PascalCase,
                TextTransform::SnakeCase,
                TextTransform::KebabCase,
            ]);
        }
        if trimmed != text {
            out.push(TextTransform::Trim);
        }
        if (trimmed.starts_with('{') || trimmed.starts_with('['))
            && serde_json::from_str::<serde_json::Value>(trimmed).is_ok()
        {
            out.push(TextTransform::JsonPretty);
            out.push(TextTransform::JsonMinify);
        }
        out.push(TextTransform::UrlEncode);
        if trimmed.contains('%') && url_decode(trimmed).is_some() {
            out.push(TextTransform::UrlDecode);
        }
        out.push(TextTransform::Base64Encode);
        if trimmed.len() >= 4
            && trimmed.len().is_multiple_of(4)
            && !trimmed.contains(char::is_whitespace)
            && is_valid_base64_utf8(trimmed)
        {
            out.push(TextTransform::Base64Decode);
        }
        let (multi_line, has_dup_line, has_blank_line) = line_stats(text);
        if multi_line {
            out.push(TextTransform::SortLines);
            out.push(TextTransform::SortLinesNatural);
            if has_dup_line {
                out.push(TextTransform::DedupeLines);
            }
        }
        if !trimmed.contains(char::is_whitespace)
            && trimmed.bytes().filter(|&b| b == b'.').count() == 2
            && decode_jwt(trimmed).is_ok()
        {
            out.push(TextTransform::JwtDecode);
        }
        out.push(TextTransform::Sha256);
        out.push(TextTransform::Md5);
        out.push(TextTransform::HtmlEncode);
        if text.contains('&') && has_html_entity(text) {
            out.push(TextTransform::HtmlDecode);
        }
        if would_slugify(text) {
            out.push(TextTransform::Slugify);
        }
        if multi_line {
            out.push(TextTransform::ReverseLines);
            out.push(TextTransform::NumberLines);
            if has_blank_line {
                out.push(TextTransform::RemoveBlankLines);
            }
        }
        if has_url(text) {
            out.push(TextTransform::ExtractUrls);
        }
        if has_email(text) {
            out.push(TextTransform::ExtractEmails);
        }
        out
    }

    pub fn apply(self, text: &str) -> Result<String, String> {
        match self {
            TextTransform::Uppercase => Ok(text.to_uppercase()),
            TextTransform::Lowercase => Ok(text.to_lowercase()),
            TextTransform::TitleCase => Ok(title_case(text)),
            TextTransform::CamelCase
            | TextTransform::PascalCase
            | TextTransform::SnakeCase
            | TextTransform::KebabCase => {
                let words = split_words(text);
                if words.is_empty() {
                    return Ok(text.to_owned());
                }
                Ok(match self {
                    TextTransform::CamelCase => join_case(&words, false),
                    TextTransform::PascalCase => join_case(&words, true),
                    TextTransform::SnakeCase => words.join("_"),
                    TextTransform::KebabCase => words.join("-"),
                    _ => unreachable!(),
                })
            }
            TextTransform::Trim => Ok(text.trim().to_owned()),
            TextTransform::JsonPretty => {
                let value: serde_json::Value = serde_json::from_str(text.trim())
                    .map_err(|err| format!("Invalid JSON: {err}"))?;
                serde_json::to_string_pretty(&value)
                    .map_err(|err| format!("Could not format JSON: {err}"))
            }
            TextTransform::JsonMinify => {
                let value: serde_json::Value = serde_json::from_str(text.trim())
                    .map_err(|err| format!("Invalid JSON: {err}"))?;
                serde_json::to_string(&value).map_err(|err| format!("Could not minify JSON: {err}"))
            }
            TextTransform::UrlEncode => Ok(crate::search::url::encode_component(text)),
            TextTransform::UrlDecode => {
                url_decode(text).ok_or_else(|| "Invalid percent-encoding".to_owned())
            }
            TextTransform::Base64Encode => Ok(base64_encode(text.as_bytes())),
            TextTransform::Base64Decode => {
                let bytes =
                    base64_decode(text.trim()).ok_or_else(|| "Invalid Base64 input".to_owned())?;
                String::from_utf8(bytes).map_err(|_| "Decoded Base64 is not valid UTF-8".to_owned())
            }
            TextTransform::SortLines => {
                let mut lines: Vec<&str> = text.lines().collect();
                lines.sort_by_cached_key(|line| (line.to_lowercase(), *line));
                Ok(lines.join("\n"))
            }
            TextTransform::SortLinesNatural => {
                let mut lines: Vec<&str> = text.lines().collect();
                lines.sort_by(|a, b| natural_cmp(a, b).then_with(|| a.cmp(b)));
                Ok(lines.join("\n"))
            }
            TextTransform::DedupeLines => {
                let mut seen = HashSet::new();
                let mut out = Vec::new();
                for line in text.lines() {
                    if seen.insert(line) {
                        out.push(line);
                    }
                }
                Ok(out.join("\n"))
            }
            TextTransform::JwtDecode => decode_jwt(text),
            TextTransform::Sha256 => Ok(hex_lower(&Sha256::digest(text.as_bytes()))),
            TextTransform::Md5 => Ok(hex_lower(&Md5::digest(text.as_bytes()))),
            TextTransform::HtmlEncode => Ok(html_encode(text)),
            TextTransform::HtmlDecode => Ok(html_decode(text)),
            TextTransform::Slugify => Ok(slugify_text(text)),
            TextTransform::ReverseLines => {
                let lines: Vec<&str> = text.lines().collect();
                Ok(lines.into_iter().rev().collect::<Vec<_>>().join("\n"))
            }
            TextTransform::NumberLines => {
                use std::fmt::Write;
                let mut out = String::with_capacity(text.len() + text.lines().count() * 4);
                for (index, line) in text.lines().enumerate() {
                    if index > 0 {
                        out.push('\n');
                    }
                    let _ = write!(&mut out, "{}. {line}", index + 1);
                }
                Ok(out)
            }
            TextTransform::RemoveBlankLines => Ok(text
                .lines()
                .filter(|line| !line.trim().is_empty())
                .collect::<Vec<_>>()
                .join("\n")),
            TextTransform::ExtractUrls => Ok(extract_urls(text).join("\n")),
            TextTransform::ExtractEmails => Ok(extract_emails(text).join("\n")),
        }
    }
}

/// Case-insensitive natural comparison: digit runs compare by numeric value so `file2`
/// sorts before `file10`. Operates lazily over lowercased char iterators with no heap allocation.
fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let mut a_it = a.chars().flat_map(char::to_lowercase).peekable();
    let mut b_it = b.chars().flat_map(char::to_lowercase).peekable();
    loop {
        match (a_it.peek().copied(), b_it.peek().copied()) {
            (Some(ac), Some(bc)) if ac.is_ascii_digit() && bc.is_ascii_digit() => {
                let mut a_len = 0usize;
                let mut b_len = 0usize;
                let mut a_sig = 0usize;
                let mut b_sig = 0usize;
                while let Some(&d) = a_it.peek() {
                    if d == '0' {
                        a_len += 1;
                        a_it.next();
                    } else {
                        break;
                    }
                }
                while let Some(&d) = b_it.peek() {
                    if d == '0' {
                        b_len += 1;
                        b_it.next();
                    } else {
                        break;
                    }
                }
                let mut first_diff = Ordering::Equal;
                loop {
                    let ad = a_it.peek().copied().filter(char::is_ascii_digit);
                    let bd = b_it.peek().copied().filter(char::is_ascii_digit);
                    match (ad, bd) {
                        (Some(x), Some(y)) => {
                            if first_diff == Ordering::Equal {
                                first_diff = x.cmp(&y);
                            }
                            a_sig += 1;
                            b_sig += 1;
                            a_len += 1;
                            b_len += 1;
                            a_it.next();
                            b_it.next();
                        }
                        (Some(_), None) => {
                            return Ordering::Greater;
                        }
                        (None, Some(_)) => {
                            return Ordering::Less;
                        }
                        (None, None) => break,
                    }
                }
                let ord = a_sig
                    .cmp(&b_sig)
                    .then(first_diff)
                    .then_with(|| a_len.cmp(&b_len));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(ac), Some(bc)) => match ac.cmp(&bc) {
                Ordering::Equal => {
                    a_it.next();
                    b_it.next();
                }
                other => return other,
            },
            (Some(_), None) => return Ordering::Greater,
            (None, Some(_)) => return Ordering::Less,
            (None, None) => return Ordering::Equal,
        }
    }
}

fn html_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

fn decode_html_entity(entity: &str) -> Option<char> {
    match entity {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some('\u{00A0}'),
        other if other.starts_with("#x") || other.starts_with("#X") => {
            u32::from_str_radix(&other[2..], 16)
                .ok()
                .and_then(char::from_u32)
        }
        other if other.starts_with('#') => other[1..].parse::<u32>().ok().and_then(char::from_u32),
        _ => None,
    }
}

fn has_html_entity(text: &str) -> bool {
    let mut rest = text;
    while let Some(pos) = rest.find('&') {
        let after = &rest[pos..];
        let Some(semi) = after.find(';') else {
            return false;
        };
        let entity = &after[1..semi];
        if let Some(ch) = decode_html_entity(entity) {
            let mut buf = [0u8; 4];
            if ch.encode_utf8(&mut buf) != &after[..=semi] {
                return true;
            }
        }
        rest = &after[semi + 1..];
    }
    false
}

fn html_decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos..];
        let Some(semi) = after.find(';') else {
            out.push_str(after);
            return out;
        };
        let entity = &after[1..semi];
        match decode_html_entity(entity) {
            Some(ch) => out.push(ch),
            None => {
                out.push_str(&after[..=semi]);
            }
        }
        rest = &after[semi + 1..];
    }
    out.push_str(rest);
    out
}

fn fold_slug_char(ch: char) -> Option<char> {
    Some(match ch {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'æ' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'è' | 'é' | 'ê' | 'ë' | 'ē' => 'e',
        'ì' | 'í' | 'î' | 'ï' | 'ī' => 'i',
        'ñ' | 'ń' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' => 'o',
        'ù' | 'ú' | 'û' | 'ü' | 'ū' => 'u',
        'ý' | 'ÿ' => 'y',
        'ß' => 's',
        _ => return None,
    })
}

fn slugify_text(text: &str) -> String {
    let mut out = String::new();
    let mut pending_dash = false;
    for ch in text.chars().flat_map(char::to_lowercase) {
        let mapped = fold_slug_char(ch).unwrap_or(ch);
        if mapped.is_ascii_alphanumeric() {
            if pending_dash && !out.is_empty() {
                out.push('-');
            }
            pending_dash = false;
            out.push(mapped);
        } else if !out.is_empty() {
            pending_dash = true;
        }
    }
    out
}

fn trim_token_punctuation(token: &str) -> &str {
    token.trim_matches(|ch: char| {
        matches!(
            ch,
            '.' | ','
                | ';'
                | ':'
                | '!'
                | '?'
                | '('
                | ')'
                | '['
                | ']'
                | '{'
                | '}'
                | '<'
                | '>'
                | '"'
                | '\''
        )
    })
}

fn would_slugify(text: &str) -> bool {
    let mut orig = text.chars();
    let mut any_emitted = false;
    let mut pending_dash = false;
    let mut diverges = false;
    for ch in text.chars().flat_map(char::to_lowercase) {
        let mapped = fold_slug_char(ch).unwrap_or(ch);
        if mapped.is_ascii_alphanumeric() {
            if pending_dash && any_emitted && !diverges && orig.next() != Some('-') {
                diverges = true;
            }
            pending_dash = false;
            any_emitted = true;
            if !diverges && orig.next() != Some(mapped) {
                diverges = true;
            }
            if diverges {
                return true;
            }
        } else if any_emitted {
            pending_dash = true;
        } else {
            // Leading non-alphanumeric dropped from slug.
            return text.chars().any(|c| {
                c.to_lowercase()
                    .any(|lc| fold_slug_char(lc).unwrap_or(lc).is_ascii_alphanumeric())
            });
        }
    }
    any_emitted && (diverges || orig.next().is_some())
}

fn line_stats(text: &str) -> (bool, bool, bool) {
    let mut count = 0usize;
    let mut has_dup = false;
    let mut has_blank = false;
    let mut seen: HashSet<&str> = HashSet::new();
    for line in text.lines() {
        count += 1;
        if !has_blank && line.trim().is_empty() {
            has_blank = true;
        }
        if !has_dup && !seen.insert(line) {
            has_dup = true;
        }
    }
    (count >= 2, has_dup, has_blank)
}

fn is_url_token(candidate: &str) -> bool {
    let b = candidate.as_bytes();
    (b.len() >= 7 && b[..7].eq_ignore_ascii_case(b"http://"))
        || (b.len() >= 8 && b[..8].eq_ignore_ascii_case(b"https://"))
        || (b.len() >= 4 && b[..4].eq_ignore_ascii_case(b"www."))
}

fn is_email_token(candidate: &str) -> bool {
    let Some((local, domain)) = candidate.split_once('@') else {
        return false;
    };
    if local.is_empty() || domain.contains('@') || !domain.contains('.') {
        return false;
    }
    let valid_local = local
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-'));
    let valid_domain = domain.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    }) && domain
        .rsplit('.')
        .next()
        .is_some_and(|tld| tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic()));
    valid_local && valid_domain
}

fn has_url(text: &str) -> bool {
    text.split_whitespace()
        .map(trim_token_punctuation)
        .any(is_url_token)
}

fn has_email(text: &str) -> bool {
    text.contains('@')
        && text
            .split_whitespace()
            .map(trim_token_punctuation)
            .any(is_email_token)
}

fn extract_urls(text: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for token in text.split_whitespace() {
        let candidate = trim_token_punctuation(token);
        if is_url_token(candidate) && seen.insert(candidate) {
            out.push(candidate.to_owned());
        }
    }
    out
}

fn extract_emails(text: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for token in text.split_whitespace() {
        let candidate = trim_token_punctuation(token);
        if is_email_token(candidate) && seen.insert(candidate) {
            out.push(candidate.to_owned());
        }
    }
    out
}

fn join_case(words: &[String], pascal: bool) -> String {
    let mut out = String::new();
    for (index, word) in words.iter().enumerate() {
        if index == 0 && !pascal {
            out.push_str(word);
            continue;
        }
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
        }
    }
    out
}

fn has_two_words(text: &str) -> bool {
    let mut iter = text.chars().peekable();
    let mut prev: Option<char> = None;
    let mut in_word = false;
    let mut word_count = 0usize;
    while let Some(ch) = iter.next() {
        if !ch.is_alphanumeric() {
            in_word = false;
            prev = Some(ch);
            continue;
        }
        let next = iter.peek().copied();
        let starts_new = if !in_word {
            true
        } else if ch.is_uppercase() {
            let prev_breaks = prev.is_some_and(|p| p.is_lowercase() || p.is_numeric());
            let acronym_breaks =
                prev.is_some_and(|p| p.is_uppercase()) && next.is_some_and(|n| n.is_lowercase());
            prev_breaks || acronym_breaks
        } else {
            false
        };
        if starts_new {
            word_count += 1;
            if word_count >= 2 {
                return true;
            }
            in_word = true;
        }
        prev = Some(ch);
    }
    false
}

fn is_valid_base64_utf8(input: &str) -> bool {
    // Reject non-base64 bytes early before allocating; then check strict UTF-8 on decoded output.
    let bytes = input.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return false;
    }
    let chunks = bytes.as_chunks::<4>().0;
    for (index, chunk) in chunks.iter().enumerate() {
        let last = index + 1 == chunks.len();
        let pad2 = chunk[2] == b'=';
        let pad3 = chunk[3] == b'=';
        if (pad2 || pad3) && !last {
            return false;
        }
        if pad2 && !pad3 {
            return false;
        }
        if b64_val(chunk[0]).is_none() || b64_val(chunk[1]).is_none() {
            return false;
        }
        let Some(v1) = b64_val(chunk[1]) else {
            return false;
        };
        let v2 = if pad2 {
            0
        } else if let Some(v) = b64_val(chunk[2]) {
            v
        } else {
            return false;
        };
        if pad3 {
            if !pad2 && (v2 & 0x03) != 0 {
                return false;
            }
        } else if b64_val(chunk[3]).is_none() {
            return false;
        }
        if pad2 && (v1 & 0x0f) != 0 {
            return false;
        }
    }
    base64_decode(input)
        .and_then(|b| String::from_utf8(b).ok())
        .is_some()
}
/// Split identifiers and prose into lowercase words for camel/snake/kebab conversions.
fn split_words(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut words = Vec::new();
    let mut current = String::new();
    for (index, &ch) in chars.iter().enumerate() {
        if !ch.is_alphanumeric() {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            continue;
        }
        if !current.is_empty() && ch.is_uppercase() {
            let prev = index.checked_sub(1).and_then(|i| chars.get(i)).copied();
            let next = chars.get(index + 1).copied();
            let prev_breaks = prev.is_some_and(|p| p.is_lowercase() || p.is_numeric());
            let acronym_breaks =
                prev.is_some_and(|p| p.is_uppercase()) && next.is_some_and(|n| n.is_lowercase());
            if prev_breaks || acronym_breaks {
                words.push(std::mem::take(&mut current));
            }
        }
        current.extend(ch.to_lowercase());
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0F) as usize] as char);
    }
    out
}

pub(crate) fn decode_jwt(text: &str) -> Result<String, String> {
    let trimmed = text.trim();
    let parts: Vec<&str> = trimmed.split('.').collect();
    if parts.len() != 3 || parts[0].is_empty() || parts[1].is_empty() {
        return Err("Invalid JWT: expected three dot-separated segments".to_owned());
    }
    let (header, header_obj) =
        decode_jwt_segment(parts[0]).map_err(|err| format!("Invalid JWT header: {err}"))?;
    let (payload, _) =
        decode_jwt_segment(parts[1]).map_err(|err| format!("Invalid JWT payload: {err}"))?;
    if parts[2].is_empty() {
        let alg = header_obj
            .get("alg")
            .and_then(|value| value.as_str())
            .unwrap_or_default();
        if !alg.eq_ignore_ascii_case("none") {
            return Err("Invalid JWT signature: missing for a signed token".to_owned());
        }
    } else if base64_url_decode(parts[2]).is_none() {
        return Err("Invalid JWT signature: segment is not valid base64url".to_owned());
    }
    Ok(format!("Header\n{header}\n\nPayload\n{payload}"))
}

fn decode_jwt_segment(
    segment: &str,
) -> Result<(String, serde_json::Map<String, serde_json::Value>), String> {
    let bytes =
        base64_url_decode(segment).ok_or_else(|| "segment is not valid base64url".to_owned())?;
    let raw = String::from_utf8(bytes).map_err(|_| "segment is not valid UTF-8".to_owned())?;
    let value: serde_json::Value =
        serde_json::from_str(&raw).map_err(|err| format!("segment is not JSON: {err}"))?;
    let serde_json::Value::Object(object) = value else {
        return Err("segment must be a JSON object".to_owned());
    };
    let pretty = serde_json::to_string_pretty(&object)
        .map_err(|err| format!("could not format segment JSON: {err}"))?;
    Ok((pretty, object))
}

fn b64_url_val(byte: u8) -> Option<u32> {
    match byte {
        b'A'..=b'Z' => Some(u32::from(byte - b'A')),
        b'a'..=b'z' => Some(u32::from(byte - b'a' + 26)),
        b'0'..=b'9' => Some(u32::from(byte - b'0' + 52)),
        b'-' => Some(62),
        b'_' => Some(63),
        _ => None,
    }
}

fn base64_url_decode(input: &str) -> Option<Vec<u8>> {
    let (body, explicit_padding) = if let Some(body) = input.strip_suffix("==") {
        (body, 2usize)
    } else if let Some(body) = input.strip_suffix('=') {
        (body, 1usize)
    } else {
        (input, 0usize)
    };
    if body.contains('=') || body.len() % 4 == 1 {
        return None;
    }
    let expected_padding = (4 - body.len() % 4) % 4;
    if explicit_padding != 0 && explicit_padding != expected_padding {
        return None;
    }
    let mut values = Vec::with_capacity(body.len());
    for byte in body.bytes() {
        values.push(b64_url_val(byte)?);
    }
    let mut out = Vec::with_capacity(values.len() * 3 / 4);
    for (index, chunk) in values.chunks(4).enumerate() {
        let last = index + 1 == values.len().div_ceil(4);
        match chunk.len() {
            1 => return None,
            2 => {
                if !last || (chunk[1] & 0x0f) != 0 {
                    return None;
                }
                out.push(((chunk[0] << 2) | (chunk[1] >> 4)) as u8);
            }
            3 => {
                if !last || (chunk[2] & 0x03) != 0 {
                    return None;
                }
                out.push(((chunk[0] << 2) | (chunk[1] >> 4)) as u8);
                out.push((((chunk[1] & 0x0f) << 4) | (chunk[2] >> 2)) as u8);
            }
            4 => {
                out.push(((chunk[0] << 2) | (chunk[1] >> 4)) as u8);
                out.push((((chunk[1] & 0x0f) << 4) | (chunk[2] >> 2)) as u8);
                out.push((((chunk[2] & 0x03) << 6) | chunk[3]) as u8);
            }
            _ => return None,
        }
    }
    Some(out)
}

fn title_case(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut capitalize = true;
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            if capitalize {
                for upper in ch.to_uppercase() {
                    out.push(upper);
                }
                capitalize = false;
            } else {
                for lower in ch.to_lowercase() {
                    out.push(lower);
                }
            }
        } else {
            out.push(ch);
            capitalize = true;
        }
    }
    out
}

pub(crate) fn url_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                if i + 2 >= bytes.len() {
                    return None;
                }
                let hi = hex_val(bytes[i + 1])?;
                let lo = hex_val(bytes[i + 2])?;
                out.push((hi << 4) | lo);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

fn hex_val(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

const B64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(crate) fn base64_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
        let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(B64_TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64_TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn b64_val(byte: u8) -> Option<u32> {
    match byte {
        b'A'..=b'Z' => Some(u32::from(byte - b'A')),
        b'a'..=b'z' => Some(u32::from(byte - b'a' + 26)),
        b'0'..=b'9' => Some(u32::from(byte - b'0' + 52)),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

pub(crate) fn base64_decode(input: &str) -> Option<Vec<u8>> {
    let bytes = input.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let chunks = bytes.as_chunks::<4>().0;
    let mut out = Vec::with_capacity(chunks.len() * 3);
    for (index, chunk) in chunks.iter().enumerate() {
        let last = index + 1 == chunks.len();
        let pad2 = chunk[2] == b'=';
        let pad3 = chunk[3] == b'=';
        if (pad2 || pad3) && !last {
            return None;
        }
        if pad2 && !pad3 {
            return None;
        }
        let v0 = b64_val(chunk[0])?;
        let v1 = b64_val(chunk[1])?;
        let v2 = if pad2 { 0 } else { b64_val(chunk[2])? };
        let v3 = if pad3 { 0 } else { b64_val(chunk[3])? };
        if pad2 && (v1 & 0x0f) != 0 {
            return None;
        }
        if pad3 && !pad2 && (v2 & 0x03) != 0 {
            return None;
        }
        let triple = (v0 << 18) | (v1 << 12) | (v2 << 6) | v3;
        out.push(((triple >> 16) & 0xFF) as u8);
        if !pad2 {
            out.push(((triple >> 8) & 0xFF) as u8);
        }
        if !pad3 {
            out.push((triple & 0xFF) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_trim_and_json_transforms_work() {
        assert_eq!(
            TextTransform::Uppercase.apply("hi there").unwrap(),
            "HI THERE"
        );
        assert_eq!(
            TextTransform::Lowercase.apply("HI THERE").unwrap(),
            "hi there"
        );
        assert_eq!(
            TextTransform::TitleCase.apply("hello world-wide").unwrap(),
            "Hello World-Wide"
        );
        assert_eq!(TextTransform::Trim.apply("  hi \n").unwrap(), "hi");
        let pretty = TextTransform::JsonPretty
            .apply(r#"{"a":1,"b":[2,3]}"#)
            .unwrap();
        assert!(pretty.contains('\n'));
        assert_eq!(
            TextTransform::JsonMinify.apply(&pretty).unwrap(),
            r#"{"a":1,"b":[2,3]}"#
        );
    }

    #[test]
    fn url_and_base64_roundtrip() {
        let enc = TextTransform::UrlEncode.apply("a b+c/d?").unwrap();
        assert_eq!(TextTransform::UrlDecode.apply(&enc).unwrap(), "a b+c/d?");
        let b64 = TextTransform::Base64Encode.apply("hello runecall").unwrap();
        assert_eq!(b64, "aGVsbG8gcnVuZWNhbGw=");
        assert_eq!(
            TextTransform::Base64Decode.apply(&b64).unwrap(),
            "hello runecall"
        );
        assert!(TextTransform::available_for(&b64).contains(&TextTransform::Base64Decode));
    }

    #[test]
    fn word_case_transforms_handle_separators_and_acronyms() {
        let input = "hello world_example-Test";
        assert_eq!(
            TextTransform::CamelCase.apply(input).unwrap(),
            "helloWorldExampleTest"
        );
        assert_eq!(
            TextTransform::PascalCase.apply(input).unwrap(),
            "HelloWorldExampleTest"
        );
        assert_eq!(
            TextTransform::SnakeCase.apply(input).unwrap(),
            "hello_world_example_test"
        );
        assert_eq!(
            TextTransform::KebabCase.apply(input).unwrap(),
            "hello-world-example-test"
        );
        assert_eq!(
            TextTransform::CamelCase.apply("XMLHttpRequest").unwrap(),
            "xmlHttpRequest"
        );
        assert_eq!(
            TextTransform::SnakeCase
                .apply("downloadURLForItem")
                .unwrap(),
            "download_url_for_item"
        );
        assert_eq!(TextTransform::SnakeCase.apply("!!!").unwrap(), "!!!");
        let available = TextTransform::available_for("hello world");
        assert!(available.contains(&TextTransform::CamelCase));
        assert!(available.contains(&TextTransform::KebabCase));
        assert!(!TextTransform::available_for("hello").contains(&TextTransform::CamelCase));
    }

    #[test]
    fn line_transforms_sort_and_dedupe() {
        let text = "b\na\nB\na\n";
        assert_eq!(TextTransform::SortLines.apply(text).unwrap(), "a\na\nB\nb");
        assert_eq!(
            TextTransform::DedupeLines.apply("b\na\nb\nc\na").unwrap(),
            "b\na\nc"
        );
        let available = TextTransform::available_for("b\na\nb");
        assert!(available.contains(&TextTransform::SortLines));
        assert!(available.contains(&TextTransform::SortLinesNatural));
        assert!(available.contains(&TextTransform::DedupeLines));
        assert!(!TextTransform::available_for("b\na").contains(&TextTransform::DedupeLines));
    }

    #[test]
    fn natural_sort_orders_digit_runs_and_ignores_case() {
        let text = "file10\nFile2\nfile1\nfile02\nfile2b\nfile2a\n";
        assert_eq!(
            TextTransform::SortLinesNatural.apply(text).unwrap(),
            "file1\nFile2\nfile2a\nfile2b\nfile02\nfile10"
        );
        let mixed = "item 9\nItem 10\nitem 1\nitem 01\nitem 100\n";
        assert_eq!(
            TextTransform::SortLinesNatural.apply(mixed).unwrap(),
            "item 1\nitem 01\nitem 9\nItem 10\nitem 100"
        );
        assert_eq!(
            TextTransform::SortLinesNatural
                .apply("v1.10\nv1.2\nv1.9")
                .unwrap(),
            "v1.2\nv1.9\nv1.10"
        );
    }

    #[test]
    fn jwt_decode_formats_header_and_payload() {
        let token = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIiwibmFtZSI6IkpvaG4gRG9lIiwiYWRtaW4iOnRydWV9.c2lnbmF0dXJl";
        let decoded = TextTransform::JwtDecode.apply(token).unwrap();
        assert!(decoded.contains("Header"));
        assert!(decoded.contains("\"alg\": \"HS256\""));
        assert!(decoded.contains("Payload"));
        assert!(decoded.contains("\"admin\": true"));
        assert!(TextTransform::available_for(token).contains(&TextTransform::JwtDecode));
        assert!(TextTransform::JwtDecode.apply("not.a.jwt").is_err());
        assert!(TextTransform::JwtDecode.apply("only-one-part").is_err());
    }

    #[test]
    fn strict_base64_and_jwt_reject_malformed_padding_and_non_objects() {
        assert_eq!(base64_decode("YQ==").unwrap(), b"a");
        assert_eq!(base64_decode("YWI=").unwrap(), b"ab");
        assert!(base64_decode("YQ==YQ==").is_none(), "non-final padding");
        assert!(base64_decode("YW=A").is_none(), "missing second pad");
        assert!(base64_decode("Y===").is_none());
        assert!(base64_decode("YR==").is_none(), "non-zero unused bits");

        assert_eq!(base64_url_decode("YQ").unwrap(), b"a");
        assert_eq!(base64_url_decode("YQ==").unwrap(), b"a");
        assert!(base64_url_decode("YQ=").is_none(), "wrong padding count");
        assert!(base64_url_decode("YQ===").is_none());
        assert!(
            base64_url_decode("a+b").is_none(),
            "standard base64 alphabet"
        );
        assert!(base64_url_decode("a/b").is_none());

        // A JSON array is not a valid JWT header/payload object.
        let array_header = format!(
            "{}.{}.c2ln",
            base64_url_encode(b"[1,2]"),
            base64_url_encode(br#"{"sub":"x"}"#)
        );
        assert!(TextTransform::JwtDecode.apply(&array_header).is_err());
        // Missing signature only allowed for alg=none.
        let unsigned = format!(
            "{}.{}. ",
            base64_url_encode(br#"{"alg":"none"}"#),
            base64_url_encode(br#"{"sub":"x"}"#)
        )
        .trim()
        .to_owned();
        assert!(TextTransform::JwtDecode.apply(&unsigned).is_ok());
    }

    fn base64_url_encode(input: &[u8]) -> String {
        base64_encode(input)
            .replace('+', "-")
            .replace('/', "_")
            .trim_end_matches('=')
            .to_owned()
    }

    #[test]
    fn hash_transforms_match_known_digests() {
        assert_eq!(
            TextTransform::Sha256.apply("hello").unwrap(),
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
        assert_eq!(
            TextTransform::Md5.apply("hello").unwrap(),
            "5d41402abc4b2a76b9719d911017c592"
        );
    }

    #[test]
    fn html_slug_line_and_extract_transforms_work() {
        let raw = "<a & \"b\"> 'quoted'";
        let encoded = TextTransform::HtmlEncode.apply(raw).unwrap();
        assert_eq!(encoded, "&lt;a &amp; &quot;b&quot;&gt; &#39;quoted&#39;");
        assert_eq!(TextTransform::HtmlDecode.apply(&encoded).unwrap(), raw);
        assert_eq!(
            TextTransform::HtmlDecode
                .apply("&#x1F600; &amp; &unknown;")
                .unwrap(),
            "😀 & &unknown;"
        );

        assert_eq!(
            TextTransform::Slugify.apply("Crème Brûlée!").unwrap(),
            "creme-brulee"
        );
        assert_eq!(
            TextTransform::Slugify.apply("  Hello, World  ").unwrap(),
            "hello-world"
        );

        assert_eq!(
            TextTransform::ReverseLines
                .apply("one\ntwo\nthree")
                .unwrap(),
            "three\ntwo\none"
        );
        assert_eq!(
            TextTransform::NumberLines.apply("one\ntwo").unwrap(),
            "1. one\n2. two"
        );
        assert_eq!(
            TextTransform::RemoveBlankLines
                .apply("one\n\n  \ntwo")
                .unwrap(),
            "one\ntwo"
        );
        assert_eq!(
            TextTransform::ExtractUrls
                .apply("Visit https://example.com/a?b=1, then www.test.org.")
                .unwrap(),
            "https://example.com/a?b=1\nwww.test.org"
        );
        assert_eq!(
            TextTransform::ExtractEmails
                .apply("mail a@b.com, or (c.d+e@sub.example.co.uk).")
                .unwrap(),
            "a@b.com\nc.d+e@sub.example.co.uk"
        );

        let available =
            TextTransform::available_for("one\n\ntwo https://example.com a@b.com &amp;");
        assert!(available.contains(&TextTransform::HtmlDecode));
        assert!(available.contains(&TextTransform::ReverseLines));
        assert!(available.contains(&TextTransform::NumberLines));
        assert!(available.contains(&TextTransform::RemoveBlankLines));
        assert!(available.contains(&TextTransform::ExtractUrls));
        assert!(available.contains(&TextTransform::ExtractEmails));
        assert!(!TextTransform::available_for("plain text").contains(&TextTransform::ExtractUrls));
        assert!(!TextTransform::available_for("hello").contains(&TextTransform::Slugify));
        assert!(!TextTransform::available_for("hello").contains(&TextTransform::HtmlDecode));
        assert!(!TextTransform::available_for("[1e400]").contains(&TextTransform::JsonPretty));
        assert!(!TextTransform::available_for("[1e400]").contains(&TextTransform::JsonMinify));

        // Valid JWT larger than 16 KiB must remain offered and decodable.
        let big_payload = format!(r#"{{"data":"{}"}}"#, "a".repeat(17_000));
        let jwt = format!(
            "{}.{}.{}",
            base64_encode(br#"{"alg":"HS256"}"#)
                .trim_end_matches('=')
                .replace('+', "-")
                .replace('/', "_"),
            base64_encode(big_payload.as_bytes())
                .trim_end_matches('=')
                .replace('+', "-")
                .replace('/', "_"),
            "c2ln"
        );
        assert!(jwt.len() > 16_384);
        assert!(TextTransform::available_for(&jwt).contains(&TextTransform::JwtDecode));
        assert!(TextTransform::JwtDecode.apply(&jwt).is_ok());
    }
}
