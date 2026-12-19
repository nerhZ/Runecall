//! Eyedropper / color picker command keywords.

/// Recognize the supported color-picker keywords.
pub fn is_query(raw: &str) -> bool {
    let collapsed = raw
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    matches!(
        collapsed.as_str(),
        "eyedropper"
            | "pick color"
            | "pick colour"
            | "color picker"
            | "colour picker"
            | "color pick"
            | "colour pick"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_color_picker_keywords() {
        for query in [
            "eyedropper",
            "pick color",
            "Pick  Colour",
            "color picker",
            "colour picker",
            "color pick",
            "colour pick",
        ] {
            assert!(
                is_query(query),
                "expected {query:?} to be a color picker query"
            );
        }
        assert!(!is_query("pick colors"));
        assert!(!is_query("color"));
        assert!(!is_query(""));
    }
}
