//! URL inspector: break a URL into scheme, host, path, decoded query parameters, and fragment.

use crate::eval::{EvalModule, EvaluationResult};

fn strip_prefix_ci<'a>(input: &'a str, prefix: &str) -> Option<&'a str> {
    let end = prefix.len();
    let head = input.get(..end)?;
    head.eq_ignore_ascii_case(prefix).then(|| &input[end..])
}

pub fn evaluate(input: &str) -> Option<EvaluationResult> {
    let trimmed = input.trim();
    let (is_url_prefix, rest) = if let Some(rest) = strip_prefix_ci(trimmed, "inspect ") {
        (false, rest)
    } else {
        (true, strip_prefix_ci(trimmed, "url ")?)
    };
    let raw = rest.trim();
    if raw.is_empty() {
        return None;
    }
    // Leave the existing `url encode` / `url decode` dev commands (and their incomplete
    // prompts) to `dev` and the near-command hints instead of treating them as URLs.
    if is_url_prefix {
        let raw_lower = raw.to_ascii_lowercase();
        if "encode".starts_with(&raw_lower)
            || "decode".starts_with(&raw_lower)
            || raw_lower.starts_with("encode ")
            || raw_lower.starts_with("decode ")
        {
            return None;
        }
    }
    match url::Url::parse(raw) {
        Ok(url) if matches!(url.scheme(), "http" | "https") && url.host_str().is_some() => {
            Some(url_result(trimmed, &url))
        }
        Ok(url) if !matches!(url.scheme(), "http" | "https") => Some(error_result(
            trimmed,
            format!(
                "Only http:// and https:// URLs can be inspected (got `{}`)",
                url.scheme()
            ),
        )),
        Ok(_) => Some(error_result(trimmed, "URL has no host".to_owned())),
        Err(err) => Some(error_result(trimmed, format!("Invalid URL: {err}"))),
    }
}

fn url_result(raw_input: &str, url: &url::Url) -> EvaluationResult {
    let scheme = url.scheme();
    let host = url.host_str().unwrap_or("");
    let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
    let path = if url.path().is_empty() {
        "/"
    } else {
        url.path()
    };
    let pairs: Vec<(String, String)> = url
        .query_pairs()
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    let summary = if pairs.is_empty() {
        "No query parameters".to_owned()
    } else {
        pairs
            .iter()
            .map(|(key, value)| format!("{key} = {value}"))
            .collect::<Vec<_>>()
            .join(" · ")
    };
    let mut copy = format!(
        "URL: {}\nScheme: {scheme}\nHost: {host}{port}\nPath: {path}",
        url.as_str()
    );
    if pairs.is_empty() {
        copy.push_str("\nQuery: (none)");
    } else {
        copy.push_str("\nQuery:");
        for (key, value) in &pairs {
            copy.push_str(&format!("\n  {key} = {value}"));
        }
    }
    if let Some(fragment) = url.fragment() {
        copy.push_str(&format!("\nFragment: {fragment}"));
    }
    EvaluationResult::new(
        EvalModule::Dev,
        raw_input,
        format!("URL · {scheme} · {host}{port}{path}"),
        summary,
        copy,
        None,
        Vec::new(),
    )
}

fn error_result(raw_input: &str, message: String) -> EvaluationResult {
    EvaluationResult::new(
        EvalModule::Dev,
        raw_input,
        "URL inspector",
        message,
        String::new(),
        None,
        Vec::new(),
    )
    .without_history()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspects_scheme_host_path_query_and_fragment() {
        let result =
            evaluate("inspect https://example.com:8080/search?q=hello+world&lang=en%20GB#top")
                .unwrap();
        assert_eq!(result.module, EvalModule::Dev);
        assert_eq!(
            result.normalized_expression,
            "URL · https · example.com:8080/search"
        );
        assert_eq!(result.formatted_output, "q = hello world · lang = en GB");
        assert!(result.copy_value.contains("Scheme: https"));
        assert!(result.copy_value.contains("Host: example.com:8080"));
        assert!(result.copy_value.contains("Path: /search"));
        assert!(result.copy_value.contains("  q = hello world"));
        assert!(result.copy_value.contains("  lang = en GB"));
        assert!(result.copy_value.contains("Fragment: top"));
        assert!(result.is_history_eligible());
    }

    #[test]
    fn handles_missing_query_and_rejects_bad_urls() {
        let result = evaluate("url https://example.com").unwrap();
        assert_eq!(result.formatted_output, "No query parameters");
        assert!(result.copy_value.contains("Query: (none)"));
        assert!(evaluate("urlencode hello").is_none());
        assert!(evaluate("url ").is_none());
        // Existing `url encode` / `url decode` commands and partial prompts are not URLs.
        for query in [
            "url encode",
            "url decode",
            "url enc",
            "url dec",
            "url e",
            "url d",
            "url encode hello",
            "url decode hello%20world",
        ] {
            assert!(evaluate(query).is_none(), "{query} must not be a URL card");
        }
        // Explicit `inspect` still reports invalid input as an error card.
        for query in [
            "inspect encode",
            "inspect decode",
            "inspect e",
            "inspect d",
            "inspect decode hello",
        ] {
            let result = evaluate(query).unwrap_or_else(|| panic!("{query} should be a card"));
            assert!(result.formatted_output.contains("Invalid URL"), "{query}");
            assert!(!result.is_history_eligible());
        }

        let bad = evaluate("inspect not a url").unwrap();
        assert!(bad.formatted_output.contains("Invalid URL"));
        assert!(!bad.is_history_eligible());

        let scheme = evaluate("inspect ftp://example.com/file").unwrap();
        assert!(
            scheme
                .formatted_output
                .contains("Only http:// and https://")
        );
        assert!(!scheme.is_history_eligible());
    }
}
