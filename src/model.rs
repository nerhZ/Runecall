//! Shared data types for the command overlay.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Which slice of the command deck is currently shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Scope {
    #[default]
    All,
    Windows,
    Clipboard,
}

impl Scope {
    pub const ALL: [Scope; 3] = [Scope::All, Scope::Windows, Scope::Clipboard];

    pub const fn index(self) -> usize {
        match self {
            Scope::All => 0,
            Scope::Windows => 1,
            Scope::Clipboard => 2,
        }
    }

    pub const fn from_index(index: usize) -> Self {
        match index {
            1 => Scope::Windows,
            2 => Scope::Clipboard,
            _ => Scope::All,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Scope::All => "All",
            Scope::Windows => "Windows",
            Scope::Clipboard => "Clipboard",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Scope::All => "all",
            Scope::Windows => "windows",
            Scope::Clipboard => "clipboard",
        }
    }

    pub const fn next(self) -> Self {
        Self::from_index((self.index() + 1) % 3)
    }

    pub const fn previous(self) -> Self {
        Self::from_index((self.index() + 2) % 3)
    }
}

/// The visual family of a result row; also drives its icon treatment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowKind {
    Calculator,
    App,
    Command,
    Url,
    Window,
    Clipboard,
    Action,
}

impl RowKind {
    pub const fn label(self) -> &'static str {
        match self {
            RowKind::Calculator => "Calculator",
            RowKind::App => "Application",
            RowKind::Command => "Command",
            RowKind::Url => "Link",
            RowKind::Window => "Window",
            RowKind::Clipboard => "Clipboard",
            RowKind::Action => "Action",
        }
    }

    /// Tie-break order when two candidates have equal scores.
    pub const fn rank(self) -> u8 {
        match self {
            RowKind::Calculator => 0,
            RowKind::App => 1,
            RowKind::Command => 2,
            RowKind::Url => 3,
            RowKind::Action => 4,
            RowKind::Window => 5,
            RowKind::Clipboard => 6,
        }
    }
}

/// A concrete thing the host can launch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaunchTarget {
    /// A Start Menu shortcut (`.lnk` / `.url`) opened through the Windows shell.
    Shortcut(PathBuf),
    /// An executable or document with optional arguments.
    App { path: PathBuf, args: Vec<String> },
    /// A detached child process configured by the user.
    Script {
        program: String,
        args: Vec<String>,
        cwd: Option<PathBuf>,
    },
    /// An `http`/`https` URL passed to the default browser.
    Url(String),
}

impl LaunchTarget {
    pub fn kind_label(&self) -> &'static str {
        match self {
            LaunchTarget::Shortcut(_) => "Application",
            LaunchTarget::App { .. } => "Application",
            LaunchTarget::Script { .. } => "Script",
            LaunchTarget::Url(_) => "Link",
        }
    }
}

/// Built-in commands, kept separate from user launch configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltinAction {
    ToggleClipboard,
    ClearClipboard,
    OpenCommands,
    OpenConfigFolder,
    ReloadCatalog,
    Quit,
}

/// What pressing Enter on a row does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Launch { name: String, target: LaunchTarget },
    FocusWindow { hwnd: isize, title: String },
    CopyClipboard { id: String, text: String },
    CopyCalculator { expression: String, value: String },
    Builtin(BuiltinAction),
}

impl Action {
    pub fn builtin(&self) -> Option<BuiltinAction> {
        match self {
            Action::Builtin(action) => Some(*action),
            _ => None,
        }
    }
}

/// One rendered result row. The view is a pure function of a `Vec<ResultRow>`.
#[derive(Clone, Debug, PartialEq)]
pub struct ResultRow {
    /// Stable identity used to preserve selection across refreshes.
    pub id: String,
    pub kind: RowKind,
    pub title: String,
    pub subtitle: String,
    /// Short right-hand keycap label, e.g. `Open`, `Copy`, `Switch`.
    pub meta: String,
    pub action: Action,
    /// Byte ranges in `title` to accent as fuzzy-match hits.
    pub spans: Vec<(usize, usize)>,
    /// Extra preview text shown when this row is selected (clipboard history).
    pub detail: Option<String>,
}

impl ResultRow {
    pub fn new(
        id: impl Into<String>,
        kind: RowKind,
        title: impl Into<String>,
        subtitle: impl Into<String>,
        meta: impl Into<String>,
        action: Action,
    ) -> Self {
        Self {
            id: id.into(),
            kind,
            title: title.into(),
            subtitle: subtitle.into(),
            meta: meta.into(),
            action,
            spans: Vec::new(),
            detail: None,
        }
    }

    pub fn with_spans(mut self, spans: Vec<(usize, usize)>) -> Self {
        self.spans = spans;
        self
    }

    pub fn with_detail(mut self, detail: Option<String>) -> Self {
        self.detail = detail;
        self
    }

    /// Keycap hint for Enter in the footer for the selected row.
    pub fn enter_hint(&self) -> &'static str {
        match &self.action {
            Action::Launch { target, .. } => match target {
                LaunchTarget::Url(_) | LaunchTarget::Shortcut(_) | LaunchTarget::App { .. } => "Open",
                LaunchTarget::Script { .. } => "Run",
            },
            Action::FocusWindow { .. } => "Switch",
            Action::CopyClipboard { .. } => "Copy",
            Action::CopyCalculator { .. } => "Copy result",
            Action::Builtin(BuiltinAction::ClearClipboard) => "Clear…",
            Action::Builtin(BuiltinAction::Quit) => "Quit",
            Action::Builtin(_) => "Run",
        }
    }
}

/// Keyboard availability and record controls in one small serialisable struct.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub hotkey: String,
    pub clipboard_history: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hotkey: "alt+space".to_owned(),
            clipboard_history: true,
        }
    }
}

/// Start Menu application discovered from a `.lnk` / `.url` shortcut.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub keywords: Vec<String>,
}

/// User-configured app, script, or URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandEntry {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub keywords: Vec<String>,
    pub target: LaunchTarget,
}

/// Everything searchable that is not derived from runtime state.
#[derive(Clone, Debug, Default)]
pub struct Catalog {
    pub apps: Vec<AppEntry>,
    pub commands: Vec<CommandEntry>,
    /// Non-fatal `commands.toml` / configuration problems shown in a banner.
    pub issues: Vec<String>,
    /// Non-fatal Start Menu scan problems; replaced on each rescan.
    pub scan_issues: Vec<String>,
    pub apps_loaded: bool,
}

impl Catalog {
    pub fn all_issues(&self) -> impl Iterator<Item = &String> {
        self.issues.iter().chain(self.scan_issues.iter())
    }
}

/// One open top-level window from the window provider.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowEntry {
    pub hwnd: isize,
    pub title: String,
    /// Human-friendly owning application/process label.
    pub app: String,
    pub minimized: bool,
}

impl WindowEntry {
    pub fn id(&self) -> String {
        format!("win:{:x}", self.hwnd as usize)
    }
}

/// One captured clipboard text. This is what gets persisted to JSON.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipEntry {
    pub id: String,
    pub text: String,
    /// Unix seconds when the text was copied.
    pub copied_at: u64,
    /// Number of visual lines in the original text.
    pub lines: u32,
    /// Character count of the original text.
    pub chars: usize,
}

impl ClipEntry {
    pub fn from_text(id: String, text: String, copied_at: u64) -> Self {
        let lines = text.lines().count().max(1) as u32;
        let chars = text.chars().count();
        Self { id, text, copied_at, lines, chars }
    }

    /// Whitespace-collapsed, length-limited single-line preview used as the row title.
    pub fn collapsed(&self, max_chars: usize) -> String {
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
        let mut out = String::new();
        for (i, raw) in self.text.lines().enumerate() {
            if i >= max_lines {
                break;
            }
            let line: String = raw.trim_end_matches('\r').chars().take(max_line_chars).collect();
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

/// A transient inline status line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeTone {
    Info,
    Success,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub tone: NoticeTone,
    pub text: String,
}

impl Notice {
    pub fn info(text: impl Into<String>) -> Self {
        Self { tone: NoticeTone::Info, text: text.into() }
    }

    pub fn success(text: impl Into<String>) -> Self {
        Self { tone: NoticeTone::Success, text: text.into() }
    }

    pub fn error(text: impl Into<String>) -> Self {
        Self { tone: NoticeTone::Error, text: text.into() }
    }
}

/// Modal overlays owned by the app state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Modal {
    #[default]
    None,
    ClearClipboard,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_cycles_both_ways() {
        assert_eq!(Scope::All.next(), Scope::Windows);
        assert_eq!(Scope::Windows.next(), Scope::Clipboard);
        assert_eq!(Scope::Clipboard.next(), Scope::All);
        assert_eq!(Scope::All.previous(), Scope::Clipboard);
        for scope in Scope::ALL {
            assert_eq!(Scope::from_index(scope.index()), scope);
        }
    }

    #[test]
    fn relative_age_buckets() {
        assert_eq!(format_relative_age(0), "just now");
        assert_eq!(format_relative_age(44), "just now");
        assert_eq!(format_relative_age(45), "1m ago");
        assert_eq!(format_relative_age(59 * 60), "59m ago");
        assert_eq!(format_relative_age(3600), "1h ago");
        assert_eq!(format_relative_age(86_400), "1d ago");
        assert_eq!(format_relative_age(8 * 86_400), "1w ago");
        assert_eq!(format_relative_age(31 * 86_400), "1mo ago");
        assert_eq!(format_relative_age(366 * 86_400), "1y ago");
    }

    #[test]
    fn clip_collapsed_preview_collapses_whitespace_and_truncates() {
        let clip = ClipEntry::from_text(
            "clip:1".into(),
            "  first line\n\n second\tline   with     spaces and more text".into(),
            10,
        );
        let short = clip.collapsed(24);
        assert_eq!(short.chars().count(), 25, "24 chars plus ellipsis: {short:?}");
        assert!(short.ends_with('…'));
        assert!(!short.contains('\n'));
        assert!(!short.contains("  "));
        assert_eq!(clip.lines, 3);
        let full = ClipEntry::from_text("clip:2".into(), "hello world".into(), 10);
        assert_eq!(full.collapsed(24), "hello world");
    }

    #[test]
    fn clip_preview_limits_lines_and_marks_overflow() {
        let clip = ClipEntry::from_text("clip:3".into(), "a\nb\nc\nd\ne".into(), 10);
        assert_eq!(clip.preview(3, 10), "a\nb\nc\n…");
        let long = ClipEntry::from_text("clip:4".into(), "0123456789abcdef".into(), 10);
        assert_eq!(long.preview(3, 6), "012345…");
    }
}
