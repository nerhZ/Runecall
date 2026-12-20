//! Text from Screen keywords, result state, and selection geometry.

/// Minimum width and height accepted for a Text from Screen selection.
#[cfg_attr(not(windows), allow(dead_code))]
pub const MIN_SELECTION_SIZE: u32 = 4;

/// Shared keyword table for exact and fuzzy discovery of the Text from Screen command.
pub const KEYWORDS: &[&str] = &[
    "ocr",
    "screen ocr",
    "capture screen text",
    "capture screenshot text",
    "screen text",
    "screenshot text",
    "screen to text",
    "screenshot to text",
    "scan screen",
    "scan screen text",
    "scan screenshot text",
    "text from screen",
    "text in screen",
    "text on screen",
    "text from screenshot",
    "text in screenshot",
    "text on screenshot",
    "copy text from screen",
    "copy text in screen",
    "copy text on screen",
    "copy text from screenshot",
    "copy text in screenshot",
    "copy text on screenshot",
    "grab text from screen",
    "grab text in screen",
    "grab text on screen",
    "grab text from screenshot",
    "grab text in screenshot",
    "grab text on screenshot",
    "extract text from screen",
    "extract text in screen",
    "extract text on screen",
    "extract text from screenshot",
    "extract text in screenshot",
    "extract text on screenshot",
    "read text from screen",
    "read text in screen",
    "read text on screen",
    "read text from screenshot",
    "read text in screenshot",
    "read text on screenshot",
    "select text from screen",
    "select text in screen",
    "select text on screen",
    "select text from screenshot",
    "select text in screenshot",
    "select text on screenshot",
    "capture text from screen",
    "capture text in screen",
    "capture text on screen",
    "capture text from screenshot",
    "capture text in screenshot",
    "capture text on screenshot",
    "copy screen text",
    "copy screenshot text",
    "grab screen text",
    "grab screenshot text",
    "extract screen text",
    "extract screenshot text",
    "read screen text",
    "read screenshot text",
];

/// State shown in the Text from Screen sub-view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScreenOcrOutcome {
    Running,
    Text(String),
    Empty,
    Error(String),
}

impl ScreenOcrOutcome {
    pub fn text(&self) -> Option<&str> {
        match self {
            ScreenOcrOutcome::Text(text) => Some(text.as_str()),
            _ => None,
        }
    }

    pub fn is_running(&self) -> bool {
        matches!(self, ScreenOcrOutcome::Running)
    }
}

/// A normalized selection rectangle in captured desktop-buffer coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct ScreenSelection {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

/// Normalize a drag between two points into a clamped non-empty rectangle.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn normalize_drag(
    start: (i32, i32),
    end: (i32, i32),
    bounds_width: u32,
    bounds_height: u32,
) -> Option<ScreenSelection> {
    if bounds_width == 0 || bounds_height == 0 {
        return None;
    }
    let max_x = bounds_width.min(i32::MAX as u32) as i32;
    let max_y = bounds_height.min(i32::MAX as u32) as i32;
    let x0 = start.0.clamp(0, max_x).min(end.0.clamp(0, max_x));
    let x1 = start.0.clamp(0, max_x).max(end.0.clamp(0, max_x));
    let y0 = start.1.clamp(0, max_y).min(end.1.clamp(0, max_y));
    let y1 = start.1.clamp(0, max_y).max(end.1.clamp(0, max_y));
    let width = x1.saturating_sub(x0) as u32;
    let height = y1.saturating_sub(y0) as u32;
    if width == 0 || height == 0 {
        return None;
    }
    Some(ScreenSelection {
        left: x0 as u32,
        top: y0 as u32,
        width,
        height,
    })
}

/// Normalize a drag and reject tiny accidental selections.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn selection_from_drag(
    start: (i32, i32),
    end: (i32, i32),
    bounds_width: u32,
    bounds_height: u32,
) -> Option<ScreenSelection> {
    normalize_drag(start, end, bounds_width, bounds_height).filter(|selection| {
        selection.width >= MIN_SELECTION_SIZE && selection.height >= MIN_SELECTION_SIZE
    })
}

/// Crop a top-down BGRA capture buffer into opaque RGBA pixels for OCR.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn crop_bgra_to_rgba(
    pixels: &[u8],
    image_width: u32,
    image_height: u32,
    selection: ScreenSelection,
) -> Result<(u32, u32, Vec<u8>), String> {
    let expected = (image_width as usize)
        .checked_mul(image_height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| "Screen capture size overflow".to_owned())?;
    if image_width == 0 || image_height == 0 || pixels.len() != expected {
        return Err("Screen capture buffer has invalid dimensions".to_owned());
    }
    let right = selection
        .left
        .checked_add(selection.width)
        .ok_or_else(|| "Selection is out of bounds".to_owned())?;
    let bottom = selection
        .top
        .checked_add(selection.height)
        .ok_or_else(|| "Selection is out of bounds".to_owned())?;
    if selection.width == 0 || selection.height == 0 || right > image_width || bottom > image_height
    {
        return Err("Selection is out of bounds".to_owned());
    }
    let mut rgba = Vec::with_capacity(selection.width as usize * selection.height as usize * 4);
    for y in selection.top..bottom {
        let row_start = ((y as usize) * (image_width as usize) + selection.left as usize) * 4;
        let row_end = row_start + selection.width as usize * 4;
        for px in pixels[row_start..row_end].as_chunks::<4>().0 {
            rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
        }
    }
    Ok((selection.width, selection.height, rgba))
}

/// Recognise the supported Text from Screen command keywords.
pub fn is_query(raw: &str) -> bool {
    let collapsed = raw
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    if matches!(collapsed.as_str(), "ocr" | "screen ocr") {
        return true;
    }
    let tokens: Vec<&str> = collapsed
        .split_whitespace()
        .filter(|token| !matches!(*token, "the" | "a" | "an"))
        .collect();
    match tokens.as_slice() {
        [first, second] => {
            (is_place(first) && *second == "text") || (*first == "scan" && is_place(second))
        }
        [first, second, third] => {
            (is_verb(first) && *second == "text" && is_place(third))
                || (is_verb(first) && is_place(second) && *third == "text")
                || (is_place(first) && *second == "to" && *third == "text")
                || (*first == "text" && is_prep(second) && is_place(third))
        }
        [first, second, third, fourth] => {
            is_verb(first) && *second == "text" && is_prep(third) && is_place(fourth)
        }
        _ => false,
    }
}

fn is_place(token: &str) -> bool {
    matches!(token, "screen" | "screenshot" | "screenshots")
}

fn is_prep(token: &str) -> bool {
    matches!(token, "from" | "in" | "on")
}

fn is_verb(token: &str) -> bool {
    matches!(
        token,
        "copy" | "grab" | "extract" | "read" | "select" | "capture" | "scan"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_text_from_screen_keywords() {
        for keyword in KEYWORDS {
            assert!(
                is_query(keyword),
                "shared keyword {keyword:?} must also be an exact query"
            );
        }
        for query in [
            "ocr",
            "OCR",
            "  screen   OCR ",
            "capture screen text",
            "Capture   Screen\tText",
            "text from screen",
            "text in screen",
            "text on screen",
            "text in screenshot",
            "text from the screen",
            "text in a screenshot",
            "copy text from screen",
            "copy text in screen",
            "copy text on screen",
            "copy the text in a screenshot",
            "grab text in screenshot",
            "extract text in screen",
            "read text from screenshot",
            "select text on screen",
            "screenshot text",
            "screenshot to text",
            "screen text",
            "scan screen",
        ] {
            assert!(
                is_query(query),
                "expected {query:?} to be a Text from Screen query"
            );
        }
        for query in [
            "ocr text",
            "screen capture",
            "capture text",
            "text",
            "extract text",
            "image to text",
            "text from file",
            "text in files",
            "pick colour",
            "",
        ] {
            assert!(
                !is_query(query),
                "expected {query:?} not to hijack other searches"
            );
        }
    }

    #[test]
    fn exposes_text_only_for_text_outcomes() {
        assert_eq!(ScreenOcrOutcome::Text("hello".into()).text(), Some("hello"));
        assert_eq!(ScreenOcrOutcome::Empty.text(), None);
        assert_eq!(ScreenOcrOutcome::Error("boom".into()).text(), None);
        assert_eq!(ScreenOcrOutcome::Running.text(), None);
        assert!(ScreenOcrOutcome::Running.is_running());
    }

    #[test]
    fn selection_geometry_normalizes_reverse_drags_and_clamps() {
        assert_eq!(
            selection_from_drag((120, 80), (20, 30), 200, 100),
            Some(ScreenSelection {
                left: 20,
                top: 30,
                width: 100,
                height: 50,
            })
        );
        assert_eq!(
            selection_from_drag((-10, -20), (500, 500), 200, 100),
            Some(ScreenSelection {
                left: 0,
                top: 0,
                width: 200,
                height: 100,
            })
        );
        assert_eq!(selection_from_drag((10, 10), (12, 10), 200, 100), None);
        assert_eq!(
            normalize_drag((10, 10), (12, 12), 200, 100).unwrap().width,
            2
        );
        assert_eq!(selection_from_drag((10, 10), (12, 12), 200, 100), None);
        assert_eq!(selection_from_drag((0, 0), (10, 10), 0, 100), None);
    }

    #[test]
    fn cropping_swaps_bgra_to_rgba_and_rejects_bad_bounds() {
        let pixels = vec![1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255];
        let selection = ScreenSelection {
            left: 0,
            top: 1,
            width: 2,
            height: 1,
        };
        let (width, height, rgba) = crop_bgra_to_rgba(&pixels, 2, 2, selection).unwrap();
        assert_eq!((width, height), (2, 1));
        assert_eq!(rgba, vec![9, 8, 7, 255, 12, 11, 10, 255]);

        let out_of_bounds = ScreenSelection {
            left: 1,
            top: 1,
            width: 2,
            height: 1,
        };
        assert!(crop_bgra_to_rgba(&pixels, 2, 2, out_of_bounds).is_err());
        assert!(crop_bgra_to_rgba(&pixels[..4], 2, 2, selection).is_err());
    }
}
