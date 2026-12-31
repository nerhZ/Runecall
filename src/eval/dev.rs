//! Developer one-liners: Base64, URL encoding, JWT, JSON, Unicode, and Roman numerals.

use crate::eval::grammar::ConversionSpec;
use crate::eval::{EvalHint, EvalModule, EvaluationResult};

pub fn evaluate(input: &str) -> Option<EvaluationResult> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(result) = base64(trimmed) {
        return Some(result);
    }
    if let Some(result) = url_codec(trimmed) {
        return Some(result);
    }
    if let Some(rest) = strip_prefix_ci(trimmed, "jwt ") {
        return Some(jwt(trimmed, rest.trim()));
    }
    if let Some(result) = json(trimmed) {
        return Some(result);
    }
    if let Some(rest) = strip_prefix_ci(trimmed, "unicode ") {
        return Some(unicode(trimmed, rest.trim()));
    }
    if let Some(result) = roman(trimmed) {
        return Some(result);
    }
    None
}

fn strip_prefix_ci<'a>(input: &'a str, prefix: &str) -> Option<&'a str> {
    let end = prefix.len();
    let head = input.get(..end)?;
    head.eq_ignore_ascii_case(prefix).then(|| &input[end..])
}

fn strip_suffix_ci<'a>(input: &'a str, suffix: &str) -> Option<&'a str> {
    let start = input.len().checked_sub(suffix.len())?;
    let tail = input.get(start..)?;
    tail.eq_ignore_ascii_case(suffix)
        .then(|| input[..start].trim())
}

fn dev_result(
    raw_input: &str,
    expression: impl Into<String>,
    output: impl Into<String>,
    copy_value: impl Into<String>,
) -> EvaluationResult {
    EvaluationResult::new(
        EvalModule::Dev,
        raw_input,
        expression,
        output,
        copy_value,
        None,
        Vec::new(),
    )
}

fn dev_error(raw_input: &str, expression: &str, message: impl Into<String>) -> EvaluationResult {
    EvaluationResult::new(
        EvalModule::Dev,
        raw_input,
        expression.to_owned(),
        message,
        String::new(),
        None,
        Vec::new(),
    )
    .without_history()
}

const ROMAN_TO_ROMAN_SUFFIXES: &[&str] = &[" to roman numerals", " to roman numeral", " to roman"];
const ROMAN_TO_NUMBER_SUFFIXES: &[&str] = &[" to number", " to decimal"];

fn roman_number_target_prefix(raw: &str) -> bool {
    let typed = raw.to_ascii_lowercase();
    ROMAN_TO_ROMAN_SUFFIXES
        .iter()
        .filter_map(|suffix| suffix.strip_prefix(" to "))
        .any(|target| target.starts_with(&typed))
}

fn roman_number_left(left: &str) -> bool {
    left.parse::<u32>()
        .ok()
        .is_some_and(|number| (1..=3999).contains(&number))
}

fn roman_value_target_prefix(raw: &str) -> bool {
    let typed = raw.to_ascii_lowercase();
    ROMAN_TO_NUMBER_SUFFIXES
        .iter()
        .filter_map(|suffix| suffix.strip_prefix(" to "))
        .any(|target| target.starts_with(&typed))
}

fn roman_value_left(left: &str) -> bool {
    from_roman(left).is_some()
}

const ROMAN_FROM_NUMBER_HINT: ConversionSpec = ConversionSpec {
    module: EvalModule::Dev,
    key: "dev-roman",
    placeholder: "roman",
    subtitle: "Convert to Roman numerals",
    to_only: true,
    left_valid: roman_number_left,
    target_prefix: roman_number_target_prefix,
};

const ROMAN_TO_NUMBER_HINT: ConversionSpec = ConversionSpec {
    module: EvalModule::Dev,
    key: "dev-roman",
    placeholder: "number",
    subtitle: "Convert Roman numeral to number",
    to_only: true,
    left_valid: roman_value_left,
    target_prefix: roman_value_target_prefix,
};

pub(crate) fn incomplete_with_split(
    split: Option<&crate::eval::IncompleteConversion<'_>>,
) -> Option<EvalHint> {
    let split = split?;
    ROMAN_FROM_NUMBER_HINT
        .hint_from_split(split)
        .or_else(|| ROMAN_TO_NUMBER_HINT.hint_from_split(split))
}

/// Hint while a suffix-based Roman numeral conversion is still waiting for its target.
#[cfg(test)]
pub fn incomplete(input: &str) -> Option<EvalHint> {
    let split = crate::eval::split_incomplete_conversion(input);
    incomplete_with_split(split.as_ref())
}

fn base64(input: &str) -> Option<EvaluationResult> {
    // Bare command words are incomplete; without this guard the generic `base64 ` encoder
    // below would treat "decode" / "encode" as the payload once trailing spaces are trimmed.
    if [
        "base64",
        "base64 decode",
        "base64 d",
        "base64 encode",
        "unbase64",
    ]
    .iter()
    .any(|bare| input.eq_ignore_ascii_case(bare))
    {
        return None;
    }
    if let Some(rest) = strip_prefix_ci(input, "base64 decode ")
        .or_else(|| strip_prefix_ci(input, "base64 d "))
        .or_else(|| strip_prefix_ci(input, "unbase64 "))
    {
        let payload = rest.trim();
        return Some(match crate::transforms::base64_decode(payload) {
            Some(bytes) => match String::from_utf8(bytes) {
                Ok(text) => {
                    let copy = if text.is_empty() {
                        "(empty)".to_owned()
                    } else {
                        text.clone()
                    };
                    dev_result(
                        input,
                        "base64 decode",
                        if text.is_empty() { copy.clone() } else { text },
                        copy,
                    )
                }
                Err(_) => dev_error(input, "base64 decode", "Decoded Base64 is not valid UTF-8"),
            },
            None => dev_error(input, "base64 decode", "Invalid Base64 input"),
        });
    }
    if let Some(rest) =
        strip_prefix_ci(input, "base64 encode ").or_else(|| strip_prefix_ci(input, "base64 "))
    {
        let payload = rest.trim_end();
        if payload.is_empty() {
            return None;
        }
        let encoded = crate::transforms::base64_encode(payload.as_bytes());
        return Some(dev_result(input, "base64 encode", encoded.clone(), encoded));
    }
    None
}

fn url_codec(input: &str) -> Option<EvaluationResult> {
    if let Some(rest) =
        strip_prefix_ci(input, "urlencode ").or_else(|| strip_prefix_ci(input, "url encode "))
    {
        let encoded = crate::search::url::encode_component(rest);
        return Some(dev_result(input, "URL encode", encoded.clone(), encoded));
    }
    if let Some(rest) =
        strip_prefix_ci(input, "urldecode ").or_else(|| strip_prefix_ci(input, "url decode "))
    {
        return Some(match crate::transforms::url_decode(rest) {
            Some(decoded) => dev_result(input, "URL decode", decoded.clone(), decoded),
            None => dev_error(input, "URL decode", "Invalid percent-encoding"),
        });
    }
    None
}

fn jwt(input: &str, token: &str) -> EvaluationResult {
    match crate::transforms::decode_jwt(token) {
        Ok(pretty) => {
            let compact = pretty.split_whitespace().collect::<Vec<_>>().join(" ");
            dev_result(
                input,
                "JWT · header + payload (signature not verified)",
                compact,
                pretty,
            )
        }
        Err(err) => dev_error(input, "JWT decode", err),
    }
}

fn json(input: &str) -> Option<EvaluationResult> {
    // Bare command words are incomplete and must not fall through to the `json ` pretty-printer.
    if ["json", "json minify", "json min"]
        .iter()
        .any(|bare| input.eq_ignore_ascii_case(bare))
    {
        return None;
    }
    if let Some(rest) =
        strip_prefix_ci(input, "json minify ").or_else(|| strip_prefix_ci(input, "json min "))
    {
        return Some(
            match serde_json::from_str::<serde_json::Value>(rest.trim()) {
                Ok(value) => match serde_json::to_string(&value) {
                    Ok(compact) => dev_result(input, "JSON minify", compact.clone(), compact),
                    Err(err) => dev_error(
                        input,
                        "JSON minify",
                        format!("Could not minify JSON: {err}"),
                    ),
                },
                Err(err) => dev_error(input, "JSON minify", format!("Invalid JSON: {err}")),
            },
        );
    }
    if let Some(rest) = strip_prefix_ci(input, "json ") {
        let payload = rest.trim();
        if payload.is_empty() {
            return None;
        }
        return Some(match serde_json::from_str::<serde_json::Value>(payload) {
            Ok(value) => match serde_json::to_string_pretty(&value) {
                Ok(pretty) => {
                    let compact = serde_json::to_string(&value).unwrap_or_else(|_| pretty.clone());
                    dev_result(input, "JSON pretty-print", compact, pretty)
                }
                Err(err) => dev_error(
                    input,
                    "JSON pretty-print",
                    format!("Could not format JSON: {err}"),
                ),
            },
            Err(err) => dev_error(input, "JSON pretty-print", format!("Invalid JSON: {err}")),
        });
    }
    None
}

fn unicode(input: &str, query: &str) -> EvaluationResult {
    if query.is_empty() {
        return dev_error(input, "Unicode", "Type unicode U+1F600 or unicode snowman");
    }
    let lower = query
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    let codepoint = if let Some(hex) = lower.strip_prefix("u+") {
        u32::from_str_radix(hex.trim(), 16).ok()
    } else if let Some(hex) = lower.strip_prefix("0x") {
        u32::from_str_radix(hex.trim(), 16).ok()
    } else if lower.chars().all(|c| c.is_ascii_digit()) {
        lower.parse::<u32>().ok()
    } else {
        common_unicode_name(&lower)
    };
    let Some(code) = codepoint else {
        return dev_error(
            input,
            "Unicode",
            format!("Unknown Unicode name or code point: {query}"),
        );
    };
    let Some(ch) = char::from_u32(code) else {
        return dev_error(
            input,
            "Unicode",
            format!("U+{code:04X} is not a valid Unicode scalar value"),
        );
    };
    let bytes = ch
        .to_string()
        .into_bytes()
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(" ");
    let display = if ch.is_control() || ch.is_whitespace() {
        format!("U+{code:04X}")
    } else {
        ch.to_string()
    };
    dev_result(
        input,
        format!(
            "Unicode U+{code:04X} · UTF-8 {bytes} · HTML &#{}; / &#x{code:X};",
            code
        ),
        display,
        ch.to_string(),
    )
}

fn common_unicode_name(name: &str) -> Option<u32> {
    Some(match name {
        "snowman" => 0x2603,
        "rocket" => 0x1F680,
        "grinning face" | "grinning" => 0x1F600,
        "grinning face with smiling eyes" => 0x1F601,
        "check mark" | "tick" => 0x2713,
        "check mark button" => 0x2705,
        "heart" | "red heart" => 0x2764,
        "star" => 0x2605,
        "sun" => 0x2600,
        "warning" => 0x26A0,
        "fire" => 0x1F525,
        "party popper" => 0x1F389,
        "thumbs up" => 0x1F44D,
        "thumbs down" => 0x1F44E,
        "sparkles" => 0x2728,
        "infinity" => 0x221E,
        "copyright" => 0x00A9,
        "registered" => 0x00AE,
        "trademark" => 0x2122,
        "euro sign" | "euro" => 0x20AC,
        "pound sign" | "pound" => 0x00A3,
        "degree sign" | "degree" => 0x00B0,
        "micro sign" | "micro" => 0x00B5,
        "en dash" => 0x2013,
        "em dash" => 0x2014,
        "ellipsis" => 0x2026,
        "bullet" => 0x2022,
        "arrow right" => 0x2192,
        "arrow left" => 0x2190,
        "arrow up" => 0x2191,
        "arrow down" => 0x2193,
        _ => return None,
    })
}

fn roman(input: &str) -> Option<EvaluationResult> {
    if let Some(rest) = strip_prefix_ci(input, "roman ") {
        let query = rest.trim();
        if query.is_empty() {
            return None;
        }
        if query.chars().all(|c| c.is_ascii_digit()) {
            return Some(roman_from_query(input, query));
        }
        return Some(roman_decode(input, query));
    }
    for suffix in ROMAN_TO_ROMAN_SUFFIXES {
        if let Some(lhs) = strip_suffix_ci(input, suffix) {
            if lhs.is_empty() {
                return None;
            }
            return Some(roman_from_query(input, lhs));
        }
    }
    for suffix in ROMAN_TO_NUMBER_SUFFIXES {
        if let Some(lhs) = strip_suffix_ci(input, suffix) {
            if lhs.is_empty() || !lhs.chars().all(|c| "MDCLXVIivxlcdm".contains(c)) {
                return None;
            }
            return Some(roman_decode(input, lhs));
        }
    }
    None
}

fn roman_from_query(input: &str, query: &str) -> EvaluationResult {
    match query.parse::<u32>() {
        Ok(number) => match to_roman(number) {
            Some(roman) => dev_result(input, "Roman numeral", roman.clone(), roman),
            None => dev_error(input, "Roman numeral", "Roman numerals cover 1 to 3999"),
        },
        Err(_) => dev_error(
            input,
            "Roman numeral",
            "Enter a whole number from 1 to 3999",
        ),
    }
}

fn roman_decode(input: &str, query: &str) -> EvaluationResult {
    match from_roman(query) {
        Some(number) => {
            let value = number.to_string();
            dev_result(input, "Roman numeral", value.clone(), value)
        }
        None => dev_error(
            input,
            "Roman numeral",
            "Enter a valid Roman numeral from I to MMMCMXCIX",
        ),
    }
}

fn to_roman(mut number: u32) -> Option<String> {
    if !(1..=3999).contains(&number) {
        return None;
    }
    const TABLE: &[(u32, &str)] = &[
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut out = String::new();
    for (value, symbol) in TABLE {
        while number >= *value {
            out.push_str(symbol);
            number -= value;
        }
    }
    Some(out)
}

fn from_roman(input: &str) -> Option<u32> {
    let upper = input.trim().to_ascii_uppercase();
    if upper.is_empty() {
        return None;
    }
    let value_of = |ch: char| -> Option<u32> {
        Some(match ch {
            'I' => 1,
            'V' => 5,
            'X' => 10,
            'L' => 50,
            'C' => 100,
            'D' => 500,
            'M' => 1000,
            _ => return None,
        })
    };
    let chars: Vec<char> = upper.chars().collect();
    let mut total: i64 = 0;
    for (index, ch) in chars.iter().enumerate() {
        let value = value_of(*ch)? as i64;
        let next = chars.get(index + 1).and_then(|next| value_of(*next));
        if next.is_some_and(|next| value < next as i64) {
            total -= value;
        } else {
            total += value;
        }
    }
    let total = u32::try_from(total).ok()?;
    if total == 0 || total > 3999 {
        return None;
    }
    (to_roman(total).as_deref() == Some(upper.as_str())).then_some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(query: &str) -> String {
        evaluate(query).unwrap().formatted_output
    }

    #[test]
    fn base64_and_url_codecs_roundtrip_and_report_errors() {
        let encoded = evaluate("base64 hello world").unwrap();
        assert_eq!(encoded.module, EvalModule::Dev);
        assert_eq!(encoded.formatted_output, "aGVsbG8gd29ybGQ=");
        assert_eq!(encoded.copy_value, "aGVsbG8gd29ybGQ=");
        assert_eq!(output("base64 encode hello world"), "aGVsbG8gd29ybGQ=");
        assert_eq!(output("base64 decode aGVsbG8gd29ybGQ="), "hello world");
        assert_eq!(output("base64 d aGVsbG8gd29ybGQ="), "hello world");
        assert_eq!(output("unbase64 aGVsbG8gd29ybGQ="), "hello world");
        for incomplete in [
            "base64",
            "base64 decode",
            "base64 d",
            "base64 encode",
            "unbase64",
        ] {
            assert!(
                evaluate(incomplete).is_none(),
                "incomplete `{incomplete}` must not encode the command word"
            );
        }
        let bad = evaluate("base64 decode !!!").unwrap();
        assert_eq!(bad.formatted_output, "Invalid Base64 input");
        assert!(!bad.is_history_eligible());

        assert_eq!(output("urlencode a b+c/d?"), "a%20b%2Bc%2Fd%3F");
        assert_eq!(output("urldecode a%20b%2Bc%2Fd%3F"), "a b+c/d?");
        assert_eq!(output("url decode hello%20world"), "hello world");
        assert_eq!(output("url encode hello world"), "hello%20world");
        assert!(evaluate("urlencode").is_none());
    }

    #[test]
    fn jwt_and_json_decode_and_format() {
        let token = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJ4In0.c2ln";
        let result = evaluate(&format!("jwt {token}")).unwrap();
        assert!(result.formatted_output.contains("HS256"));
        assert!(result.copy_value.contains("\"sub\": \"x\""));
        assert!(result.normalized_expression.contains("not verified"));
        assert!(
            evaluate("jwt not-a-token")
                .unwrap()
                .formatted_output
                .contains("Invalid JWT")
        );

        let pretty = evaluate(r#"json {"a":1,"b":[2,3]}"#).unwrap();
        assert_eq!(
            pretty.copy_value,
            "{\n  \"a\": 1,\n  \"b\": [\n    2,\n    3\n  ]\n}"
        );
        assert_eq!(output(r#"json minify { "a" : 1 }"#), r#"{"a":1}"#);
        assert!(evaluate("json").is_none());
        assert!(evaluate("json minify").is_none());
        assert!(evaluate("json min").is_none());
        assert!(
            evaluate("json {bad")
                .unwrap()
                .formatted_output
                .contains("Invalid JSON")
        );
    }

    #[test]
    fn unicode_and_roman_conversions_work() {
        let emoji = evaluate("unicode U+1F600").unwrap();
        assert_eq!(emoji.formatted_output, "😀");
        assert_eq!(emoji.copy_value, "😀");
        assert!(emoji.normalized_expression.contains("U+1F600"));
        assert!(emoji.normalized_expression.contains("F0 9F 98 80"));
        assert_eq!(output("unicode 128512"), "😀");
        assert_eq!(output("unicode snowman"), "☃");
        assert_eq!(output("unicode U+2603"), "☃");
        assert!(
            evaluate("unicode U+D800")
                .unwrap()
                .formatted_output
                .contains("not a valid")
        );
        assert!(
            evaluate("unicode not a symbol")
                .unwrap()
                .formatted_output
                .contains("Unknown Unicode")
        );

        assert_eq!(output("1994 to roman"), "MCMXCIV");
        assert_eq!(output("roman 1994"), "MCMXCIV");
        assert_eq!(output("roman MCMXCIV"), "1994");
        assert_eq!(output("MCMXCIV to number"), "1994");
        assert!(
            evaluate("4000 to roman")
                .unwrap()
                .formatted_output
                .contains("1 to 3999")
        );
        assert!(
            evaluate("roman IIII")
                .unwrap()
                .formatted_output
                .contains("valid Roman")
        );
        assert_eq!(output("roman 42"), "XLII");
    }

    #[test]
    fn hints_incomplete_roman_suffix_conversions() {
        let hint = incomplete("1994 to ro").unwrap();
        assert_eq!(hint.module, EvalModule::Dev);
        assert_eq!(hint.title, "1994 to roman");
        assert_eq!(hint.fill, "1994 to ");
        assert_eq!(
            incomplete("MCMXCIV to n").unwrap().title,
            "MCMXCIV to number"
        );
        assert!(incomplete("1994 to").is_none());
        assert!(incomplete("10 km to m").is_none());
        assert!(incomplete("go to r").is_none());
        assert!(incomplete("how to ro").is_none());
        assert!(incomplete("did to n").is_none());
        assert!(incomplete("dim to n").is_none());
    }
}
