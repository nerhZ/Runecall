//! Conservative detection of URLs typed into the search field.

use url::Url;

/// A normalized URL and its compact display label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypedUrl {
    pub url: String,
    pub display: String,
}

/// Percent-encode a query argument for URL templates (RFC 3986 unreserved characters pass).
pub fn encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(byte as char);
        } else {
            use std::fmt::Write as _;
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

const MAX_INPUT_CHARS: usize = 2048;

/// Detect an explicit `http(s)://` URL or a bare domain such as `github.com/rust-lang`.
///
/// Bare candidates must have an alphabetic final label of at least two letters, which keeps
/// decimal numbers and most dotted identifiers from turning into browser rows.
pub fn detect(input: &str) -> Option<TypedUrl> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_INPUT_CHARS {
        return None;
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }

    if let Some((scheme, _)) = trimmed.split_once("://")
        && !scheme.contains(['/', '?', '#'])
    {
        let parsed = Url::parse(trimmed).ok()?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return None;
        }
        parsed.host_str()?;
        let display = display_label(&parsed);
        return Some(TypedUrl {
            url: parsed.to_string(),
            display,
        });
    }

    // A scheme-like prefix like `mailto:` or `ftp:` is never reinterpreted as a bare host.
    if let Some((before, _)) = trimmed.split_once(':')
        && !before.contains(['/', '?', '#'])
        && !before.contains('.')
    {
        return None;
    }
    // Reject `user@example.com`, while allowing `@handle` in paths/queries (e.g. youtube.com/@foo).
    let authority = trimmed.split(['/', '?', '#']).next().unwrap_or(trimmed);
    if authority.contains('@') {
        return None;
    }

    let parsed = Url::parse(&format!("https://{trimmed}")).ok()?;
    let host = parsed.host_str()?;
    if !is_plausible_bare_host(host) {
        return None;
    }
    let display = display_label(&parsed);
    Some(TypedUrl {
        url: parsed.to_string(),
        display,
    })
}

fn is_plausible_bare_host(host: &str) -> bool {
    if host.len() > 253 || host.len() < 4 || !host.is_ascii() {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    for label in &labels {
        if label.is_empty() || label.len() > 63 {
            return false;
        }
        if label.starts_with('-') || label.ends_with('-') {
            return false;
        }
        if !label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return false;
        }
    }
    let tld = labels[labels.len() - 1];
    (2..=24).contains(&tld.len()) && tld.bytes().all(|b| b.is_ascii_alphabetic())
}

fn display_label(url: &Url) -> String {
    let host = url.host_str().unwrap_or_default();
    let host = host.strip_prefix("www.").unwrap_or(host);
    let mut out = host.to_owned();
    if let Some(port) = url.port() {
        out.push(':');
        out.push_str(&port.to_string());
    }
    let path = url.path().trim_end_matches('/');
    if !path.is_empty() {
        out.push_str(path);
    }
    if let Some(query) = url.query() {
        out.push('?');
        out.push_str(query);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_http_urls_are_normalized() {
        let u = detect("https://github.com/rust-lang/rust").unwrap();
        assert_eq!(u.url, "https://github.com/rust-lang/rust");
        assert_eq!(u.display, "github.com/rust-lang/rust");
        let u = detect("http://example.com").unwrap();
        assert_eq!(u.display, "example.com");
        assert_eq!(
            detect("https://www.example.com/").unwrap().display,
            "example.com"
        );
    }

    #[test]
    fn bare_domains_get_https() {
        let u = detect("github.com/rust-lang").unwrap();
        assert_eq!(u.url, "https://github.com/rust-lang");
        assert_eq!(u.display, "github.com/rust-lang");
        let u = detect("example.com:8443/path?q=1").unwrap();
        assert_eq!(u.url, "https://example.com:8443/path?q=1");
        assert_eq!(u.display, "example.com:8443/path?q=1");
    }

    #[test]
    fn non_web_or_ambiguous_input_is_rejected() {
        for input in [
            "",
            "hello world",
            "2+2",
            "2.5",
            "edge",
            "foo.rs.",
            "ftp://example.com/file",
            "mailto:dev@example.com",
            "user@example.com",
            "https://",
            "localhost:3000",
            "version.1",
            "e.g",
            "two\nlines.com",
            "https://exa mple.com",
        ] {
            assert!(detect(input).is_none(), "expected no URL for {input:?}");
        }
    }

    #[test]
    fn dotted_identifiers_with_alpha_tld_are_detected_by_design() {
        // The heuristic favours letting people open short domains quickly. Numeric endings,
        // spaces, and scheme-like prefixes remain excluded.
        let u = detect("foo.rs").unwrap();
        assert_eq!(u.url, "https://foo.rs/");
        assert_eq!(u.display, "foo.rs");
        assert!(detect("youtube.com/@fireship").is_some());
        assert!(detect("npmjs.com/package/@types/node").is_some());
    }
}
