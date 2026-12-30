use serde::{Deserialize, Serialize};

use super::*;

/// Clipboard entry classification.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClipKind {
    #[default]
    Text,
    Url,
    Color,
    Image,
    Files,
}

impl ClipKind {
    pub const fn label(self) -> &'static str {
        match self {
            ClipKind::Text => "Text",
            ClipKind::Url => "URL",
            ClipKind::Color => "Colour",
            ClipKind::Image => "Image",
            ClipKind::Files => "Files",
        }
    }
}

/// Version of the OCR preprocessing pipeline. Entries extracted by an older pipeline are
/// re-processed once in the background.
pub const OCR_PIPELINE_VERSION: u32 = 3;

pub(super) fn is_zero_u32(value: &u32) -> bool {
    *value == 0
}

/// One captured clipboard entry. This is what gets persisted to JSON.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipEntry {
    pub id: String,
    #[serde(default)]
    pub kind: ClipKind,
    pub text: String,
    /// Unix seconds when the entry was copied.
    pub copied_at: u64,
    /// Number of visual lines in the original text.
    #[serde(default)]
    pub lines: u32,
    /// Character count of the original text.
    #[serde(default)]
    pub chars: usize,
    /// PNG file name for image entries, relative to the clipboard-images folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_height: Option<u32>,
    /// Real filesystem paths for `CF_HDROP` file/folder clipboard entries.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// Locally extracted OCR text for image entries (`Some("")` means no text was found).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ocr_text: Option<String>,
    /// OCR pipeline version that produced `ocr_text` (0 for entries from older builds).
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub ocr_version: u32,
    /// Owning application name at capture time (e.g. "Zen Browser"), when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_app: Option<String>,
}

impl ClipEntry {
    pub fn from_text(id: String, text: String, copied_at: u64) -> Self {
        let kind = classify_text(&text);
        let lines = text.lines().count().max(1) as u32;
        let chars = text.chars().count();
        Self {
            id,
            kind,
            text,
            copied_at,
            lines,
            chars,
            image_file: None,
            image_width: None,
            image_height: None,
            files: Vec::new(),
            ocr_text: None,
            ocr_version: 0,
            source_app: None,
        }
    }

    pub fn from_image(
        id: String,
        image_file: String,
        width: u32,
        height: u32,
        copied_at: u64,
    ) -> Self {
        Self {
            id,
            kind: ClipKind::Image,
            text: format!("Image · {width}×{height}"),
            copied_at,
            lines: 0,
            chars: 0,
            image_file: Some(image_file),
            image_width: Some(width),
            image_height: Some(height),
            files: Vec::new(),
            ocr_text: None,
            ocr_version: 0,
            source_app: None,
        }
    }

    pub fn from_files(id: String, files: Vec<String>, copied_at: u64) -> Self {
        let text = files.join("\n");
        Self {
            id,
            kind: ClipKind::Files,
            chars: text.chars().count(),
            lines: files.len().max(1) as u32,
            text,
            copied_at,
            image_file: None,
            image_width: None,
            image_height: None,
            files,
            ocr_text: None,
            ocr_version: 0,
            source_app: None,
        }
    }

    pub fn with_source_app(mut self, source_app: Option<String>) -> Self {
        self.source_app = source_app;
        self
    }

    pub fn with_ocr_text(mut self, ocr_text: Option<String>) -> Self {
        self.ocr_text = ocr_text;
        self.ocr_version = if self.ocr_text.is_some() {
            OCR_PIPELINE_VERSION
        } else {
            0
        };
        self
    }

    pub fn is_image(&self) -> bool {
        self.kind == ClipKind::Image
    }

    pub fn is_files(&self) -> bool {
        self.kind == ClipKind::Files
    }

    pub fn file_summary(&self) -> String {
        if !self.is_files() {
            return self.text.clone();
        }
        let first = self
            .files
            .first()
            .map(|path| {
                Path::new(path)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.clone())
            })
            .unwrap_or_else(|| "Files".to_owned());
        if self.files.len() > 1 {
            format!("{first} +{} more", self.files.len() - 1)
        } else {
            first
        }
    }

    /// Title for the simplified clipboard split-view row: images read `Image 738×620`, other
    /// clips use collapsed text.
    pub fn row_title(&self, max_chars: usize) -> String {
        if self.kind == ClipKind::Image {
            match (self.image_width, self.image_height) {
                (Some(width), Some(height)) => format!("Image {width}×{height}"),
                _ => "Image".to_owned(),
            }
        } else if self.is_files() {
            let summary = self.file_summary();
            if summary.chars().count() > max_chars {
                let mut out: String = summary.chars().take(max_chars.saturating_sub(1)).collect();
                out.push('…');
                out
            } else {
                summary
            }
        } else {
            self.collapsed(max_chars)
        }
    }

    /// Compact timestamp for the split-view row (`now`, `5m`, `1h`, `2d`, …).
    pub fn short_age(&self, now: u64) -> String {
        format_short_age(now.saturating_sub(self.copied_at))
    }

    /// Preview header metadata: `TEXT · 1h ago · Zen Browser` when the source app is known.
    pub fn preview_header(&self, now: u64) -> String {
        let mut out = format!(
            "{} · {}",
            self.kind.label().to_uppercase(),
            self.relative_time(now)
        );
        if let Some(source) = self
            .source_app
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            out.push_str(" · ");
            out.push_str(source);
        }
        out
    }

    /// Whitespace-collapsed, length-limited single-line preview used as the row title.
    pub fn collapsed(&self, max_chars: usize) -> String {
        if self.kind == ClipKind::Image {
            return self.text.clone();
        }
        if self.is_files() {
            return self.file_summary();
        }
        let mut out = String::new();
        let mut count = 0usize;
        let mut pending_space = false;
        let mut truncated = false;
        for ch in self.text.chars() {
            if ch.is_whitespace() {
                if !out.is_empty() {
                    pending_space = true;
                }
                continue;
            }
            if pending_space {
                if count + 1 >= max_chars {
                    truncated = true;
                    break;
                }
                out.push(' ');
                count += 1;
                pending_space = false;
            }
            if count >= max_chars {
                truncated = true;
                break;
            }
            out.push(ch);
            count += 1;
        }
        if truncated {
            out.push('…');
        }
        out
    }

    /// Multi-line preview for the selected clipboard row.
    pub fn preview(&self, max_lines: usize, max_line_chars: usize) -> String {
        if self.kind == ClipKind::Image {
            return self.text.clone();
        }
        if self.is_files() {
            let mut out = String::new();
            for (i, path) in self.files.iter().take(max_lines).enumerate() {
                if i > 0 {
                    out.push('\n');
                }
                let clipped: String = path.chars().take(max_line_chars).collect();
                out.push_str(&clipped);
                if path.chars().count() > max_line_chars {
                    out.push('…');
                }
            }
            if self.files.len() > max_lines {
                out.push_str("\n…");
            }
            return out;
        }
        let mut out = String::new();
        for (i, raw) in self.text.lines().enumerate() {
            if i >= max_lines {
                break;
            }
            let line: String = raw
                .trim_end_matches('\r')
                .chars()
                .take(max_line_chars)
                .collect();
            let clipped = raw.chars().count() > max_line_chars;
            if i > 0 {
                out.push('\n');
            }
            out.push_str(&line);
            if clipped {
                out.push('…');
            }
        }
        if self.text.lines().count() > max_lines {
            out.push('\n');
            out.push('…');
        }
        out
    }

    /// Compact relative age like `just now`, `4m ago`, `3h ago`, `2d ago`.
    pub fn relative_time(&self, now: u64) -> String {
        format_relative_age(now.saturating_sub(self.copied_at))
    }
}

/// Classify text as a colour, URL, or plain text for clipboard and search display.
pub fn classify_text(text: &str) -> ClipKind {
    let trimmed = text.trim();
    if crate::eval::color::parse_any_color(trimmed).is_some() {
        return ClipKind::Color;
    }
    if is_http_url(trimmed) {
        return ClipKind::Url;
    }
    ClipKind::Text
}

pub fn is_http_url(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.chars().any(char::is_whitespace) {
        return false;
    }
    url::Url::parse(trimmed)
        .ok()
        .is_some_and(|url| matches!(url.scheme(), "http" | "https") && url.host_str().is_some())
}

/// Zero-allocation display bucket covering both [`format_relative_age`] and [`format_short_age`]
/// so background ticks only recompute when a visible clipboard age label changes.
pub fn clip_age_display_bucket(age_secs: u64) -> (u8, u64) {
    if age_secs < 45 {
        (0, 0)
    } else if age_secs < 60 {
        (1, 0)
    } else if age_secs < 3_600 {
        (2, age_secs / 60)
    } else if age_secs < 86_400 {
        (3, age_secs / 3_600)
    } else if age_secs < 7 * 86_400 {
        (4, age_secs / 86_400)
    } else if age_secs < 30 * 86_400 {
        (5, age_secs / (7 * 86_400))
    } else if age_secs < 365 * 86_400 {
        (6, age_secs / (30 * 86_400))
    } else {
        (7, age_secs / (365 * 86_400))
    }
}

/// Compact age label for clipboard split-view rows: `now`, `5m`, `1h`, `2d`, `3w`, `4mo`, `1y`.
pub fn format_short_age(age_secs: u64) -> String {
    if age_secs < 60 {
        "now".to_owned()
    } else if age_secs < 3_600 {
        format!("{}m", age_secs / 60)
    } else if age_secs < 86_400 {
        format!("{}h", age_secs / 3_600)
    } else if age_secs < 7 * 86_400 {
        format!("{}d", age_secs / 86_400)
    } else if age_secs < 30 * 86_400 {
        format!("{}w", age_secs / (7 * 86_400))
    } else if age_secs < 365 * 86_400 {
        format!("{}mo", age_secs / (30 * 86_400))
    } else {
        format!("{}y", age_secs / (365 * 86_400))
    }
}

/// Group a count with thousands separators, e.g. `1234567` → `1,234,567`.
pub fn format_count(value: usize) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    let first = digits.len() % 3;
    if first > 0 {
        out.push_str(&digits[..first]);
    }
    for (i, chunk) in digits.as_bytes()[first..].chunks(3).enumerate() {
        if !(first == 0 && i == 0) {
            out.push(',');
        }
        out.push_str(std::str::from_utf8(chunk).unwrap_or_default());
    }
    out
}

/// Heuristic for rendering clipboard preview text in the monospace family (code / Markdown).
pub fn looks_like_code(text: &str) -> bool {
    let trimmed = text.trim_start();
    if trimmed.is_empty() {
        return false;
    }
    let code_starts = [
        "fn ",
        "pub fn ",
        "let ",
        "const ",
        "struct ",
        "enum ",
        "impl ",
        "use ",
        "mod ",
        "def ",
        "class ",
        "import ",
        "from ",
        "SELECT ",
        "select ",
        "INSERT ",
        "UPDATE ",
        "<?xml",
        "<!DOCTYPE",
        "<html",
        "#!/",
        "package ",
        "func ",
        "var ",
        "return ",
        "if (",
        "console.",
    ];
    if code_starts.iter().any(|prefix| trimmed.starts_with(prefix)) {
        return true;
    }
    if text.contains("```") || text.contains("~~~") {
        return true;
    }
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() >= 2 {
        // Markdown headings, bullets, JSON/YAML/TOML-looking lines, or indented code blocks.
        let markdown = lines.iter().any(|line| {
            let l = line.trim_start();
            l.starts_with("# ")
                || l.starts_with("## ")
                || l.starts_with("- ")
                || l.starts_with("* ")
        });
        let braces = text.matches('{').count() >= 1 && text.matches('}').count() >= 1;
        let semicolons = lines.iter().filter(|l| l.trim_end().ends_with(';')).count() >= 2;
        let indented = lines
            .iter()
            .filter(|l| l.starts_with("    ") || l.starts_with('\t'))
            .count()
            >= 2;
        let key_values = lines
            .iter()
            .filter(|l| {
                let l = l.trim();
                l.contains(" = ") || (l.contains(": ") && !l.ends_with('.'))
            })
            .count()
            >= 2;
        if markdown || braces || semicolons || indented || key_values {
            return true;
        }
    }
    false
}

pub fn format_relative_age(age_secs: u64) -> String {
    if age_secs < 45 {
        "just now".to_owned()
    } else if age_secs < 3600 {
        format!("{}m ago", (age_secs / 60).max(1))
    } else if age_secs < 86_400 {
        format!("{}h ago", age_secs / 3600)
    } else if age_secs < 7 * 86_400 {
        format!("{}d ago", age_secs / 86_400)
    } else if age_secs < 30 * 86_400 {
        format!("{}w ago", age_secs / (7 * 86_400))
    } else if age_secs < 365 * 86_400 {
        format!("{}mo ago", age_secs / (30 * 86_400))
    } else {
        format!("{}y ago", age_secs / (365 * 86_400))
    }
}
