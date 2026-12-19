//! Eyedropper / colour picker command keywords.

/// Recognise the supported colour-picker keywords.
pub fn is_query(raw: &str) -> bool {
    let collapsed = raw
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    matches!(
        collapsed.as_str(),
        "eyedropper"
            | "pick a color"
            | "pick a colour"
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
    fn recognises_colour_picker_keywords() {
        for query in [
            "eyedropper",
            "pick a color",
            "pick a colour",
            "Pick  A  Color",
            "Pick  Colour",
            "color picker",
            "colour picker",
            "color pick",
            "colour pick",
        ] {
            assert!(
                is_query(query),
                "expected {query:?} to be a colour picker query"
            );
        }
        assert!(!is_query("pick colors"));
        assert!(!is_query("colour"));
        assert!(!is_query("color"));
        assert!(!is_query(""));
    }
}
