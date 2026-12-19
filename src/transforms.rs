//! Pure-Rust clipboard text transformations (case, whitespace, JSON, URL, Base64).

/// A single quick transform offered in the Action Panel (`Ctrl+K`) for text clipboard items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextTransform {
    Uppercase,
    Lowercase,
    TitleCase,
    Trim,
    JsonPretty,
    JsonMinify,
    UrlEncode,
    UrlDecode,
    Base64Encode,
    Base64Decode,
}

impl TextTransform {
    pub const fn label(self) -> &'static str {
        match self {
            TextTransform::Uppercase => "Copy as UPPERCASE",
            TextTransform::Lowercase => "Copy as lowercase",
            TextTransform::TitleCase => "Copy as Title Case",
            TextTransform::Trim => "Copy Trimmed",
            TextTransform::JsonPretty => "Format JSON (Pretty)",
            TextTransform::JsonMinify => "Minify JSON",
            TextTransform::UrlEncode => "URL Encode",
            TextTransform::UrlDecode => "URL Decode",
            TextTransform::Base64Encode => "Base64 Encode",
            TextTransform::Base64Decode => "Base64 Decode",
        }
    }

    pub const fn hud_label(self) -> &'static str {
        match self {
            TextTransform::Uppercase => "Copied uppercase",
            TextTransform::Lowercase => "Copied lowercase",
            TextTransform::TitleCase => "Copied title case",
            TextTransform::Trim => "Copied trimmed",
            TextTransform::JsonPretty => "Copied formatted JSON",
            TextTransform::JsonMinify => "Copied minified JSON",
            TextTransform::UrlEncode => "Copied URL-encoded",
            TextTransform::UrlDecode => "Copied URL-decoded",
            TextTransform::Base64Encode => "Copied Base64",
            TextTransform::Base64Decode => "Copied decoded Base64",
        }
    }

    /// Return the relevant transforms for `text` so the Action Panel stays uncluttered.
    pub fn available_for(text: &str) -> Vec<Self> {
        let mut out = vec![
            TextTransform::Uppercase,
            TextTransform::Lowercase,
            TextTransform::TitleCase,
        ];
        if text.trim() != text {
            out.push(TextTransform::Trim);
        }
        let trimmed = text.trim();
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
            && base64_decode(trimmed)
                .and_then(|b| String::from_utf8(b).ok())
                .is_some()
        {
            out.push(TextTransform::Base64Decode);
        }
        out
    }

    pub fn apply(self, text: &str) -> Result<String, String> {
        match self {
            TextTransform::Uppercase => Ok(text.to_uppercase()),
            TextTransform::Lowercase => Ok(text.to_lowercase()),
            TextTransform::TitleCase => Ok(title_case(text)),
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
        }
    }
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

fn url_decode(text: &str) -> Option<String> {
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

fn base64_encode(input: &[u8]) -> String {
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

fn base64_decode(input: &str) -> Option<Vec<u8>> {
    let bytes = input.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.as_chunks::<4>().0 {
        let v0 = b64_val(chunk[0])?;
        let v1 = b64_val(chunk[1])?;
        let pad2 = chunk[2] == b'=';
        let pad3 = chunk[3] == b'=';
        let v2 = if pad2 { 0 } else { b64_val(chunk[2])? };
        let v3 = if pad3 { 0 } else { b64_val(chunk[3])? };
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
}
