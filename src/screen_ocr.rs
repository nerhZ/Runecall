//! Full-screen OCR keywords and result state.

/// State shown in the Screen OCR sub-view.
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

/// Recognise the supported full-screen OCR command keywords.
pub fn is_query(raw: &str) -> bool {
    let collapsed = raw
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    matches!(
        collapsed.as_str(),
        "ocr" | "screen ocr" | "capture screen text"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_screen_ocr_keywords() {
        for query in [
            "ocr",
            "OCR",
            "  screen   OCR ",
            "capture screen text",
            "Capture   Screen\tText",
        ] {
            assert!(
                is_query(query),
                "expected {query:?} to be a screen OCR query"
            );
        }
        assert!(!is_query("ocr text"));
        assert!(!is_query("screen capture"));
        assert!(!is_query("capture text"));
        assert!(!is_query(""));
    }

    #[test]
    fn exposes_text_only_for_text_outcomes() {
        assert_eq!(ScreenOcrOutcome::Text("hello".into()).text(), Some("hello"));
        assert_eq!(ScreenOcrOutcome::Empty.text(), None);
        assert_eq!(ScreenOcrOutcome::Error("boom".into()).text(), None);
        assert_eq!(ScreenOcrOutcome::Running.text(), None);
        assert!(ScreenOcrOutcome::Running.is_running());
    }
}
