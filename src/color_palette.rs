//! All-colours palette command keywords and grid helpers.

/// Column count for the colour palette grid.
pub const COLUMNS: usize = 3;
/// Page step in rows for PageUp / PageDown navigation.
pub const PAGE_ROWS: usize = 6;

/// Format an opaque sRGB colour as uppercase `#RRGGBB`.
pub fn hex_for(rgba: [u8; 4]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgba[0], rgba[1], rgba[2])
}

/// Recognise the supported colour-palette keywords (US and UK spellings).
pub fn is_query(raw: &str) -> bool {
    let collapsed = raw
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    matches!(
        collapsed.as_str(),
        "show colours"
            | "show colors"
            | "all colours"
            | "all colors"
            | "colours"
            | "colors"
            | "colour list"
            | "color list"
            | "colour palette"
            | "color palette"
            | "css colours"
            | "css colors"
            | "colour names"
            | "color names"
            | "list colours"
            | "list colors"
            | "colour chart"
            | "color chart"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_colour_palette_keywords() {
        for query in [
            "show colours",
            "show colors",
            "Show  Colours",
            "all colours",
            "all colors",
            "colours",
            "colors",
            "colour list",
            "color list",
            "colour palette",
            "color palette",
            "css colours",
            "css colors",
            "colour names",
            "color names",
            "list colours",
            "list colors",
            "colour chart",
            "color chart",
        ] {
            assert!(
                is_query(query),
                "expected {query:?} to be a colour palette query"
            );
        }
        assert!(!is_query("show"));
        assert!(!is_query("all"));
        assert!(!is_query("colour"));
        assert!(!is_query("color"));
        assert!(!is_query("pick colour"));
        assert!(!is_query(""));
        assert_eq!(hex_for([154, 205, 50, 255]), "#9ACD32");
    }
}
