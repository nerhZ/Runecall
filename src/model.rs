//! Shared data types for the command overlay.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Single source of truth for the application version, derived from `Cargo.toml`.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Which slice of the command deck is currently shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Scope {
    #[default]
    All,
    Applications,
    Windows,
    Clipboard,
    System,
    Commands,
    Emoji,
    Notes,
    Files,
}

impl Scope {
    #[cfg(test)]
    pub const ALL: [Scope; 9] = [
        Scope::All,
        Scope::Applications,
        Scope::Windows,
        Scope::Clipboard,
        Scope::System,
        Scope::Commands,
        Scope::Emoji,
        Scope::Notes,
        Scope::Files,
    ];

    #[cfg(test)]
    pub const fn index(self) -> usize {
        match self {
            Scope::All => 0,
            Scope::Applications => 1,
            Scope::Windows => 2,
            Scope::Clipboard => 3,
            Scope::System => 4,
            Scope::Commands => 5,
            Scope::Emoji => 6,
            Scope::Notes => 7,
            Scope::Files => 8,
        }
    }

    #[cfg(test)]
    pub const fn from_index(index: usize) -> Self {
        match index {
            1 => Scope::Applications,
            2 => Scope::Windows,
            3 => Scope::Clipboard,
            4 => Scope::System,
            5 => Scope::Commands,
            6 => Scope::Emoji,
            7 => Scope::Notes,
            8 => Scope::Files,
            _ => Scope::All,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Scope::All => "All",
            Scope::Applications => "Applications",
            Scope::Windows => "Windows",
            Scope::Clipboard => "Clipboard",
            Scope::System => "System",
            Scope::Notes => "Notes",
            Scope::Commands => "Commands",
            Scope::Emoji => "Emoji",
            Scope::Files => "Files",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Scope::All => "all",
            Scope::Applications => "applications",
            Scope::Windows => "windows",
            Scope::Clipboard => "clipboard",
            Scope::System => "system",
            Scope::Notes => "notes",
            Scope::Commands => "commands",
            Scope::Emoji => "emoji",
            Scope::Files => "files",
        }
    }

    /// Display title for a first-class view (the root dashboard and breadcrumb use these).
    pub const fn view_title(self) -> Option<&'static str> {
        match self {
            Scope::All => None,
            Scope::Applications => Some("Applications"),
            Scope::Clipboard => Some("Clipboard History"),
            Scope::Windows => Some("Switch Windows"),
            Scope::Notes => Some("Notes"),
            Scope::Emoji => Some("Emoji & Symbols"),
            Scope::System => Some("System & Controls"),
            Scope::Commands => Some("Commands & Snippets"),
            Scope::Files => Some("Files"),
        }
    }

    /// Short description shown on dashboard view rows.
    pub const fn view_description(self) -> Option<&'static str> {
        match self {
            Scope::All => None,
            Scope::Applications => Some("Installed and packaged applications"),
            Scope::Clipboard => Some("Search copied text, links, images, and files"),
            Scope::Windows => Some("Focus or snap open apps"),
            Scope::Notes => Some("Read-only Markdown scratchpad"),
            Scope::Emoji => Some("Search and copy any emoji or symbol"),
            Scope::System => Some("Commands, brightness, volume, and window snapping"),
            Scope::Commands => Some("Custom commands, quicklinks, and snippets"),
            Scope::Files => Some("Search indexed files and folders"),
        }
    }

    /// Primary root keyword displayed on pills and in the Guide.
    pub const fn view_keyword(self) -> &'static str {
        match self {
            Scope::All => "",
            Scope::Applications => "app",
            Scope::Clipboard => "cb",
            Scope::Windows => "win",
            Scope::Notes => "note",
            Scope::Emoji => "em",
            Scope::System => "sys",
            Scope::Commands => "cmd",
            Scope::Files => "f",
        }
    }

    #[cfg(test)]
    pub const fn next(self) -> Self {
        Self::from_index((self.index() + 1) % Self::ALL.len())
    }

    #[cfg(test)]
    pub const fn previous(self) -> Self {
        Self::from_index((self.index() + Self::ALL.len() - 1) % Self::ALL.len())
    }
}

/// First-class views that can be summoned with a global shortcut from Settings -> Hotkeys.
pub const TOOL_HOTKEY_SCOPES: [Scope; 6] = [
    Scope::Files,
    Scope::Windows,
    Scope::Notes,
    Scope::Emoji,
    Scope::System,
    Scope::Commands,
];

/// Resolve a persisted tool-hotkey scope key to its view scope.
pub fn tool_hotkey_scope(key: &str) -> Option<Scope> {
    TOOL_HOTKEY_SCOPES
        .into_iter()
        .find(|scope| scope.key() == key)
}

/// First-class views whose root keywords can be customized (Guide order).
pub const VIEW_SCOPES: [Scope; 8] = [
    Scope::Clipboard,
    Scope::Files,
    Scope::Windows,
    Scope::Notes,
    Scope::Emoji,
    Scope::System,
    Scope::Commands,
    Scope::Applications,
];

/// Root keywords that route into a first-class view. Longer forms are listed after their
/// short forms; matching always requires a word boundary or trailing whitespace.
pub const VIEW_KEYWORDS: &[(&str, Scope)] = &[
    ("app", Scope::Applications),
    ("apps", Scope::Applications),
    ("cb", Scope::Clipboard),
    ("clip", Scope::Clipboard),
    ("clipboard", Scope::Clipboard),
    ("f", Scope::Files),
    ("win", Scope::Windows),
    ("windows", Scope::Windows),
    ("note", Scope::Notes),
    ("notes", Scope::Notes),
    ("em", Scope::Emoji),
    ("emoji", Scope::Emoji),
    ("emojis", Scope::Emoji),
    ("sys", Scope::System),
    ("system", Scope::System),
    ("cmd", Scope::Commands),
    ("commands", Scope::Commands),
];

const RESERVED_ROOT_KEYWORDS: [&str; 10] = [
    "snip",
    "snippets",
    "calc",
    "gen",
    "generator",
    "generators",
    "web",
    "g",
    "search",
    "settings",
];

/// Validate and normalize a custom root keyword for a first-class view.
pub fn clean_view_keyword(raw: &str) -> Result<String, &'static str> {
    let keyword = raw.trim().to_ascii_lowercase();
    if keyword.is_empty() {
        return Err("Enter a keyword");
    }
    if keyword.len() > 16 {
        return Err("Use at most 16 characters");
    }
    if !keyword
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        return Err("Use only letters, numbers, - or _");
    }
    if !keyword
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric())
    {
        return Err("Start with a letter or number");
    }
    if RESERVED_ROOT_KEYWORDS.contains(&keyword.as_str()) {
        return Err("That keyword is reserved by another search shortcut");
    }
    Ok(keyword)
}

/// Effective primary keyword for `scope`, falling back to its built-in keyword.
pub fn view_keyword_for(scope: Scope, overrides: &BTreeMap<String, String>) -> String {
    overrides
        .get(scope.key())
        .and_then(|raw| clean_view_keyword(raw).ok())
        .unwrap_or_else(|| scope.view_keyword().to_owned())
}

/// True when `keyword` is already owned by a built-in, custom, or reserved root view keyword.
pub(crate) fn view_keyword_reserved_for_plugin(
    keyword: &str,
    overrides: &BTreeMap<String, String>,
) -> bool {
    VIEW_KEYWORDS
        .iter()
        .any(|&(builtin, _)| builtin.eq_ignore_ascii_case(keyword))
        || RESERVED_ROOT_KEYWORDS
            .iter()
            .any(|reserved| reserved.eq_ignore_ascii_case(keyword))
        || overrides.values().any(|raw| {
            clean_view_keyword(raw).is_ok_and(|custom| custom.eq_ignore_ascii_case(keyword))
        })
}

/// Return the other scope already using `keyword`, if any. Built-in long aliases stay reserved
/// for their own view.
pub fn view_keyword_conflict(
    scope: Scope,
    keyword: &str,
    overrides: &BTreeMap<String, String>,
) -> Option<Scope> {
    for other in VIEW_SCOPES {
        if other == scope {
            continue;
        }
        if view_keyword_for(other, overrides).eq_ignore_ascii_case(keyword) {
            return Some(other);
        }
        if VIEW_KEYWORDS.iter().any(|&(builtin, owner)| {
            owner == other && builtin != other.view_keyword() && builtin == keyword
        }) {
            return Some(other);
        }
    }
    None
}

/// Active keyword table: effective primary keywords first, then built-in long aliases.
pub fn view_route_keywords(overrides: &BTreeMap<String, String>) -> Vec<(String, Scope)> {
    let mut out: Vec<(String, Scope)> = Vec::new();
    for scope in VIEW_SCOPES {
        let keyword = view_keyword_for(scope, overrides);
        if !out
            .iter()
            .any(|(seen, _)| seen.eq_ignore_ascii_case(&keyword))
        {
            out.push((keyword, scope));
        }
    }
    for &(keyword, scope) in VIEW_KEYWORDS {
        if keyword == scope.view_keyword() {
            continue;
        }
        if !out
            .iter()
            .any(|(seen, _)| seen.eq_ignore_ascii_case(keyword))
        {
            out.push((keyword.to_owned(), scope));
        }
    }
    out
}

/// Match `<view keyword><whitespace><filter>` at the start of a root query.
pub fn route_view_prefix<'a>(
    query: &'a str,
    overrides: &BTreeMap<String, String>,
) -> Option<(Scope, &'a str)> {
    let trimmed = query.trim_start();
    for (keyword, scope) in view_route_keywords(overrides) {
        if trimmed.len() < keyword.len() || !trimmed.is_char_boundary(keyword.len()) {
            continue;
        }
        if !trimmed[..keyword.len()].eq_ignore_ascii_case(&keyword) {
            continue;
        }
        let rest = &trimmed[keyword.len()..];
        if rest.chars().next().is_some_and(char::is_whitespace) {
            return Some((scope, rest.trim_start()));
        }
    }
    None
}

/// Match a root query that is exactly a view keyword (for the top "open view" prompt row).
pub fn exact_view_keyword(query: &str, overrides: &BTreeMap<String, String>) -> Option<Scope> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return None;
    }
    view_route_keywords(overrides)
        .into_iter()
        .find(|(keyword, _)| trimmed.eq_ignore_ascii_case(keyword))
        .map(|(_, scope)| scope)
}

/// Root-only section filters (no dedicated view): `snip / snippets`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RootFilter {
    Snippets,
}

/// Match a root filter followed by whitespace without hijacking words like `snippy`.
pub fn route_root_filter(query: &str) -> Option<(RootFilter, &str)> {
    let trimmed = query.trim_start();
    for (keyword, filter) in [
        ("snip", RootFilter::Snippets),
        ("snippets", RootFilter::Snippets),
    ] {
        if trimmed.len() < keyword.len() || !trimmed.is_char_boundary(keyword.len()) {
            continue;
        }
        if !trimmed[..keyword.len()].eq_ignore_ascii_case(keyword) {
            continue;
        }
        let rest = &trimmed[keyword.len()..];
        if rest.chars().next().is_some_and(char::is_whitespace) {
            return Some((filter, rest.trim_start()));
        }
    }
    None
}

/// The visual family of a result row; also drives its icon and category label.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowKind {
    Calculator,
    App,
    Command,
    Quicklink,
    Snippet,
    Url,
    Window,
    Clipboard,
    Emoji,
    Action,
    File,
    Timer,
    Brightness,
    Audio,
    Media,
    Note,
    Generator,
    Fallback,
    Plugin,
}

impl RowKind {
    /// Right-hand muted category label.
    pub const fn category(self) -> &'static str {
        match self {
            RowKind::Calculator => "Calculator",
            RowKind::App => "Application",
            RowKind::Command => "Command",
            RowKind::Quicklink => "Quicklink",
            RowKind::Snippet => "Snippet",
            RowKind::Emoji => "Emoji",
            RowKind::Url => "Link",
            RowKind::Window => "Window",
            RowKind::Clipboard => "Clipboard",
            RowKind::Action => "Command",
            RowKind::File => "File",
            RowKind::Timer => "Timer",
            RowKind::Brightness => "Display",
            RowKind::Audio => "Audio",
            RowKind::Media => "Media",
            RowKind::Note => "Note",
            RowKind::Generator => "Generator",
            RowKind::Fallback => "Fallback",
            RowKind::Plugin => "Plugin",
        }
    }

    /// Tie-break order when two candidates have equal scores.
    pub const fn rank(self) -> u8 {
        match self {
            RowKind::Calculator => 0,
            RowKind::Url => 1,
            RowKind::Quicklink => 2,
            RowKind::App => 3,
            RowKind::Command => 4,
            RowKind::Snippet => 5,
            RowKind::Window => 6,
            RowKind::Clipboard => 7,
            RowKind::Emoji => 7,
            RowKind::Action => 8,
            RowKind::File => 9,
            RowKind::Timer => 0,
            RowKind::Brightness => 0,
            RowKind::Audio => 0,
            RowKind::Media => 0,
            RowKind::Note => 4,
            RowKind::Generator => 0,
            RowKind::Fallback => 10,
            RowKind::Plugin => 5,
        }
    }
}

/// Muted uppercase section header grouping rows in mixed lists. Headers are decoration and
/// keyboard navigation skips them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Section {
    Top,
    Generators,
    Timers,
    Pinned,
    Recent,
    ToolsAndViews,
    OpenWindows,
    Clipboard,
    Commands,
    Applications,
    Files,
    Actions,
    Fallbacks,
    Notes,
}

impl Section {
    pub const fn label(self) -> &'static str {
        match self {
            Section::Top => "Top Result",
            Section::Generators => "Generators",
            Section::Timers => "Timers",
            Section::Pinned => "Pinned",
            Section::Recent => "Recent",
            Section::ToolsAndViews => "Tools & Views",
            Section::OpenWindows => "Open Windows",
            Section::Clipboard => "Clipboard",
            Section::Commands => "Commands",
            Section::Applications => "Applications",
            Section::Files => "Files",
            Section::Actions => "Runecall Commands",
            Section::Fallbacks => "Search & Run",
            Section::Notes => "Notes",
        }
    }

    /// Short alias badge shown beside the section header and supported as `<alias> <query>`.
    pub const fn alias(self) -> Option<&'static str> {
        match self {
            Section::Generators => Some("gen"),
            Section::OpenWindows => Some("win"),
            Section::Clipboard => Some("cb"),
            Section::Commands => Some("cmd"),
            Section::Applications => Some("app"),
            Section::Files => Some("f"),
            Section::Actions => Some("sys"),
            Section::Fallbacks => Some("web"),
            Section::Top
            | Section::Timers
            | Section::Pinned
            | Section::Recent
            | Section::ToolsAndViews
            | Section::Notes => None,
        }
    }
}

/// Type filter shown inside the Clipboard scope (`Ctrl+T` or clickable pills).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ClipFilter {
    #[default]
    All,
    Text,
    Url,
    Color,
    Image,
    Files,
}

impl ClipFilter {
    pub const ALL: [ClipFilter; 6] = [
        ClipFilter::All,
        ClipFilter::Text,
        ClipFilter::Url,
        ClipFilter::Color,
        ClipFilter::Image,
        ClipFilter::Files,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            ClipFilter::All => "All",
            ClipFilter::Text => "Text",
            ClipFilter::Url => "URL",
            ClipFilter::Color => "Colour",
            ClipFilter::Image => "Image",
            ClipFilter::Files => "Files",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            ClipFilter::All => ClipFilter::Text,
            ClipFilter::Text => ClipFilter::Url,
            ClipFilter::Url => ClipFilter::Color,
            ClipFilter::Color => ClipFilter::Image,
            ClipFilter::Image => ClipFilter::Files,
            ClipFilter::Files => ClipFilter::All,
        }
    }

    pub const fn matches(self, kind: ClipKind) -> bool {
        match self {
            ClipFilter::All => true,
            ClipFilter::Text => matches!(kind, ClipKind::Text),
            ClipFilter::Url => matches!(kind, ClipKind::Url),
            ClipFilter::Color => matches!(kind, ClipKind::Color),
            ClipFilter::Image => matches!(kind, ClipKind::Image),
            ClipFilter::Files => matches!(kind, ClipKind::Files),
        }
    }
}

/// Windows system commands executed through `UiHost::run_system_action`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemAction {
    LockScreen,
    Sleep,
    Restart,
    ShutDown,
    EmptyRecycleBin,
    ToggleDarkMode,
    ToggleMute,
    ToggleKeepAwake,
    Hibernate,
    SignOut,
    FlushDns,
    CopyLocalIp,
    DisplaySettings,
    SoundSettings,
    NetworkSettings,
    BluetoothSettings,
    WindowsUpdate,
    SnapLeft,
    SnapRight,
    SnapTop,
    SnapBottom,
    SnapTopLeft,
    SnapTopRight,
    SnapBottomLeft,
    SnapBottomRight,
    SnapLeftThird,
    SnapCenterThird,
    SnapRightThird,
    MaximizeWindow,
    CenterWindow,
    ToggleAlwaysOnTop,
    NextDisplay,
    PreviousDisplay,
}

impl SystemAction {
    pub const fn title(self) -> &'static str {
        match self {
            SystemAction::LockScreen => "Lock Screen",
            SystemAction::Sleep => "Sleep",
            SystemAction::Restart => "Restart…",
            SystemAction::ShutDown => "Shut Down…",
            SystemAction::EmptyRecycleBin => {
                if cfg!(target_os = "linux") {
                    "Empty Bin…"
                } else {
                    "Empty Recycle Bin…"
                }
            }
            SystemAction::ToggleDarkMode => "Toggle Dark / Light Mode",
            SystemAction::ToggleMute => "Mute / Unmute Audio",
            SystemAction::ToggleKeepAwake => "Keep Awake (Caffeine)",
            SystemAction::Hibernate => "Hibernate",
            SystemAction::SignOut => "Sign Out",
            SystemAction::FlushDns => "Flush DNS Cache",
            SystemAction::CopyLocalIp => "Copy Local IP Address",
            SystemAction::DisplaySettings => "Display Settings",
            SystemAction::SoundSettings => "Sound Settings",
            SystemAction::NetworkSettings => "Network Settings",
            SystemAction::BluetoothSettings => "Bluetooth Settings",
            SystemAction::WindowsUpdate => {
                if cfg!(target_os = "linux") {
                    "System Updates"
                } else {
                    "Windows Update"
                }
            }
            SystemAction::SnapLeft => "Window: Left Half",
            SystemAction::SnapRight => "Window: Right Half",
            SystemAction::SnapTop => "Window: Top Half",
            SystemAction::SnapBottom => "Window: Bottom Half",
            SystemAction::SnapTopLeft => "Window: Top Left Quarter",
            SystemAction::SnapTopRight => "Window: Top Right Quarter",
            SystemAction::SnapBottomLeft => "Window: Bottom Left Quarter",
            SystemAction::SnapBottomRight => "Window: Bottom Right Quarter",
            SystemAction::SnapLeftThird => "Window: Left Third",
            SystemAction::SnapCenterThird => "Window: Centre Third",
            SystemAction::SnapRightThird => "Window: Right Third",
            SystemAction::MaximizeWindow => "Window: Maximise",
            SystemAction::CenterWindow => "Window: Centre",
            SystemAction::ToggleAlwaysOnTop => "Window: Always on Top",
            SystemAction::NextDisplay => "Window: Move to Next Display",
            SystemAction::PreviousDisplay => "Window: Move to Previous Display",
        }
    }

    /// Canonical workflow step name for window snap actions.
    pub const fn workflow_name(self) -> Option<&'static str> {
        match self {
            SystemAction::SnapLeft => Some("left"),
            SystemAction::SnapRight => Some("right"),
            SystemAction::SnapTop => Some("top"),
            SystemAction::SnapBottom => Some("bottom"),
            SystemAction::SnapTopLeft => Some("top left"),
            SystemAction::SnapTopRight => Some("top right"),
            SystemAction::SnapBottomLeft => Some("bottom left"),
            SystemAction::SnapBottomRight => Some("bottom right"),
            SystemAction::SnapLeftThird => Some("left third"),
            SystemAction::SnapCenterThird => Some("center third"),
            SystemAction::SnapRightThird => Some("right third"),
            SystemAction::MaximizeWindow => Some("maximize"),
            SystemAction::CenterWindow => Some("center"),
            SystemAction::ToggleAlwaysOnTop => Some("always on top"),
            SystemAction::NextDisplay => Some("next display"),
            SystemAction::PreviousDisplay => Some("previous display"),
            _ => None,
        }
    }

    /// Parse a workflow `snap` action name (accepts common spelling variants).
    pub fn from_workflow_name(raw: &str) -> Option<Self> {
        let key = raw
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_lowercase();
        let action = match key.as_str() {
            "left" | "left half" => SystemAction::SnapLeft,
            "right" | "right half" => SystemAction::SnapRight,
            "top" | "top half" => SystemAction::SnapTop,
            "bottom" | "bottom half" => SystemAction::SnapBottom,
            "top left" | "top left quarter" => SystemAction::SnapTopLeft,
            "top right" | "top right quarter" => SystemAction::SnapTopRight,
            "bottom left" | "bottom left quarter" => SystemAction::SnapBottomLeft,
            "bottom right" | "bottom right quarter" => SystemAction::SnapBottomRight,
            "left third" => SystemAction::SnapLeftThird,
            "center third" | "centre third" | "middle third" => SystemAction::SnapCenterThird,
            "right third" => SystemAction::SnapRightThird,
            "maximize" | "maximise" | "max" => SystemAction::MaximizeWindow,
            "center" | "centre" => SystemAction::CenterWindow,
            "always on top" | "topmost" | "pin" => SystemAction::ToggleAlwaysOnTop,
            "next display" | "next monitor" => SystemAction::NextDisplay,
            "previous display" | "previous monitor" | "prev display" => {
                SystemAction::PreviousDisplay
            }
            _ => return None,
        };
        Some(action)
    }

    pub const fn is_window_snap(self) -> bool {
        matches!(
            self,
            SystemAction::SnapLeft
                | SystemAction::SnapRight
                | SystemAction::SnapTop
                | SystemAction::SnapBottom
                | SystemAction::SnapTopLeft
                | SystemAction::SnapTopRight
                | SystemAction::SnapBottomLeft
                | SystemAction::SnapBottomRight
                | SystemAction::SnapLeftThird
                | SystemAction::SnapCenterThird
                | SystemAction::SnapRightThird
                | SystemAction::MaximizeWindow
                | SystemAction::CenterWindow
                | SystemAction::ToggleAlwaysOnTop
                | SystemAction::NextDisplay
                | SystemAction::PreviousDisplay
        )
    }

    pub const fn confirm_label(self) -> &'static str {
        match self {
            SystemAction::Restart => "Restart",
            SystemAction::ShutDown => "Shut Down",
            SystemAction::Hibernate => "Hibernate",
            SystemAction::SignOut => "Sign Out",
            SystemAction::EmptyRecycleBin => "Empty Bin",
            _ => "Confirm",
        }
    }

    pub const fn confirm_body(self) -> &'static str {
        match self {
            SystemAction::Restart => {
                if cfg!(target_os = "linux") {
                    "Restart now? Unsaved work in open apps may be lost."
                } else {
                    "Restart Windows now? Unsaved work in open apps may be lost."
                }
            }
            SystemAction::ShutDown => {
                if cfg!(target_os = "linux") {
                    "Shut down now? Unsaved work in open apps may be lost."
                } else {
                    "Shut down Windows now? Unsaved work in open apps may be lost."
                }
            }
            SystemAction::Hibernate => {
                if cfg!(target_os = "linux") {
                    "Hibernate now? Unsaved work in open apps may be lost."
                } else {
                    "Hibernate Windows now? Unsaved work in open apps may be lost."
                }
            }
            SystemAction::SignOut => {
                if cfg!(target_os = "linux") {
                    "Sign out now? Unsaved work in open apps may be lost."
                } else {
                    "Sign out of Windows now? Unsaved work in open apps may be lost."
                }
            }
            SystemAction::EmptyRecycleBin => {
                if cfg!(target_os = "linux") {
                    "Permanently delete all items in the Bin? This cannot be undone."
                } else {
                    "Permanently delete all items in the Recycle Bin? This cannot be undone."
                }
            }
            _ => "",
        }
    }

    pub const fn destructive(self) -> bool {
        matches!(
            self,
            SystemAction::Restart
                | SystemAction::ShutDown
                | SystemAction::Hibernate
                | SystemAction::SignOut
                | SystemAction::EmptyRecycleBin
        )
    }

    pub const fn verb(self) -> &'static str {
        match self {
            SystemAction::LockScreen => "Lock",
            SystemAction::Sleep => "Sleep",
            SystemAction::Restart => "Restart",
            SystemAction::ShutDown => "Shut Down",
            SystemAction::Hibernate => "Hibernate",
            SystemAction::SignOut => "Sign Out",
            SystemAction::EmptyRecycleBin => "Empty",
            SystemAction::ToggleDarkMode
            | SystemAction::ToggleMute
            | SystemAction::ToggleKeepAwake
            | SystemAction::ToggleAlwaysOnTop => "Toggle",
            SystemAction::FlushDns => "Flush",
            SystemAction::CopyLocalIp => "Copy",
            SystemAction::DisplaySettings
            | SystemAction::SoundSettings
            | SystemAction::NetworkSettings
            | SystemAction::BluetoothSettings
            | SystemAction::WindowsUpdate => "Open",
            SystemAction::SnapLeft
            | SystemAction::SnapRight
            | SystemAction::SnapTop
            | SystemAction::SnapBottom
            | SystemAction::SnapTopLeft
            | SystemAction::SnapTopRight
            | SystemAction::SnapBottomLeft
            | SystemAction::SnapBottomRight
            | SystemAction::SnapLeftThird
            | SystemAction::SnapCenterThird
            | SystemAction::SnapRightThird
            | SystemAction::MaximizeWindow
            | SystemAction::CenterWindow
            | SystemAction::NextDisplay
            | SystemAction::PreviousDisplay => "Snap",
        }
    }
}

/// How output from a configured script command is presented.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScriptOutputMode {
    /// Detached with null stdio (the v0.3 behaviour).
    #[default]
    Silent,
    /// Run in the background and show a HUD toast when it completes.
    Toast,
    /// Show a scrollable output detail view inside the overlay while running/finished.
    Panel,
}

impl ScriptOutputMode {
    pub const fn config_name(self) -> &'static str {
        match self {
            ScriptOutputMode::Silent => "silent",
            ScriptOutputMode::Toast => "toast",
            ScriptOutputMode::Panel => "panel",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "silent" => Some(ScriptOutputMode::Silent),
            "toast" => Some(ScriptOutputMode::Toast),
            "panel" => Some(ScriptOutputMode::Panel),
            _ => None,
        }
    }

    pub const fn captures_output(self) -> bool {
        !matches!(self, ScriptOutputMode::Silent)
    }
}

/// Human-readable command line for display/copying (arguments are not interpreted by a shell).
pub fn format_command_line(program: &str, args: &[String]) -> String {
    fn quote(arg: &str) -> String {
        if !arg.is_empty() && !arg.chars().any(|ch| ch.is_whitespace() || ch == '"') {
            arg.to_owned()
        } else {
            format!("\"{}\"", arg.replace('"', "\\\""))
        }
    }
    let mut out = quote(program);
    for arg in args {
        out.push(' ');
        out.push_str(&quote(arg));
    }
    out
}

/// A concrete thing the host can launch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaunchTarget {
    /// A Start Menu shortcut (`.lnk` / `.url`) opened through the Windows shell.
    Shortcut(PathBuf),
    /// A packaged / UWP app identified by its `AppsFolder` parsing name (AUMID).
    PackagedApp {
        app_id: String,
        name: String,
        icon_key: Option<String>,
    },
    /// An executable or document with optional arguments.
    App { path: PathBuf, args: Vec<String> },
    /// A child process configured by the user.
    Script {
        program: String,
        args: Vec<String>,
        cwd: Option<PathBuf>,
        output: ScriptOutputMode,
        /// Optional invocation pattern (e.g. `deploy {env} {query}`) used to fill args.
        pattern: Option<String>,
    },
    /// An `http`/`https` URL passed to the default browser.
    Url(String),
    /// A fixed multi-step sequence run by the app in order.
    Workflow(Workflow),
}

/// How a workflow reacts when a step fails.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WorkflowOnError {
    /// Stop at the first failed step (default).
    #[default]
    Stop,
    /// Keep running remaining steps and report failures at the end.
    Continue,
}

impl WorkflowOnError {
    pub const fn config_name(self) -> &'static str {
        match self {
            WorkflowOnError::Stop => "stop",
            WorkflowOnError::Continue => "continue",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "stop" | "fail" | "fail-fast" => Some(WorkflowOnError::Stop),
            "continue" => Some(WorkflowOnError::Continue),
            _ => None,
        }
    }
}

/// One fixed-vocabulary step in a workflow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkflowStep {
    App {
        path: PathBuf,
        args: Vec<String>,
    },
    Url(String),
    Script {
        program: String,
        args: Vec<String>,
        cwd: Option<PathBuf>,
    },
    Snap(SystemAction),
    Timer {
        duration_secs: u64,
        label: String,
    },
    Wait {
        ms: u64,
    },
}

impl WorkflowStep {
    pub fn summary(&self) -> String {
        match self {
            WorkflowStep::App { path, .. } => {
                format!("app {}", path.display())
            }
            WorkflowStep::Url(url) => format!("url {url}"),
            WorkflowStep::Script { program, .. } => format!("script {program}"),
            WorkflowStep::Snap(action) => format!("snap {}", action.title()),
            WorkflowStep::Timer { label, .. } => format!("timer {label}"),
            WorkflowStep::Wait { ms } => format!("wait {ms}ms"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workflow {
    pub steps: Vec<WorkflowStep>,
    pub on_error: WorkflowOnError,
}

impl LaunchTarget {
    /// A filesystem path suitable for "Open file location" and "Copy path", when there is one.
    pub fn physical_path(&self) -> Option<&PathBuf> {
        match self {
            LaunchTarget::Shortcut(path) => Some(path),
            LaunchTarget::App { path, .. } => Some(path),
            LaunchTarget::Script { cwd: Some(cwd), .. } => Some(cwd),
            LaunchTarget::Script { cwd: None, .. } => None,
            _ => None,
        }
    }
}

/// Built-in commands, kept separate from user launch configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltinAction {
    ToggleClipboard,
    ClearClipboard,
    PasteStackNext,
    OpenCommands,
    OpenConfigFolder,
    OpenSettings,
    OpenAppearance,
    OpenHotkeys,
    OpenPlugins,
    OpenGuide,
    OpenPatchNotes,
    CheckForUpdates,
    OpenNotes,
    PublicIp,
    Timer,
    Stopwatch,
    Pomodoro,
    Brightness,
    AudioOutputs,
    AudioInputs,
    Volume,
    NowPlaying,
    MediaPlayPause,
    MediaNext,
    MediaPrevious,
    ScreenOcr,
    ColorPicker,
    ColorPalette,
    ReloadCatalog,
    SwitchScope(Scope),
    System(SystemAction),
    Quit,
}

impl BuiltinAction {
    /// Maintenance commands stay out of the idle suggestion list.
    #[cfg(test)]
    pub const fn maintenance(self) -> bool {
        matches!(
            self,
            BuiltinAction::OpenCommands
                | BuiltinAction::OpenConfigFolder
                | BuiltinAction::OpenSettings
                | BuiltinAction::OpenAppearance
                | BuiltinAction::OpenHotkeys
                | BuiltinAction::OpenPlugins
                | BuiltinAction::OpenGuide
                | BuiltinAction::OpenPatchNotes
                | BuiltinAction::CheckForUpdates
                | BuiltinAction::PublicIp
                | BuiltinAction::Timer
                | BuiltinAction::Stopwatch
                | BuiltinAction::Pomodoro
                | BuiltinAction::Brightness
                | BuiltinAction::AudioOutputs
                | BuiltinAction::AudioInputs
                | BuiltinAction::Volume
                | BuiltinAction::NowPlaying
                | BuiltinAction::MediaPlayPause
                | BuiltinAction::MediaNext
                | BuiltinAction::MediaPrevious
                | BuiltinAction::ScreenOcr
                | BuiltinAction::ColorPicker
                | BuiltinAction::ColorPalette
                | BuiltinAction::ReloadCatalog
                | BuiltinAction::SwitchScope(_)
                | BuiltinAction::System(_)
                | BuiltinAction::Quit
        )
    }
}

/// What pressing Enter on a row does.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Launch {
        name: String,
        target: LaunchTarget,
    },
    FocusWindow {
        hwnd: isize,
        pid: u32,
        title: String,
    },
    /// Paste after restoring the previous foreground window (default clipboard action).
    PasteClipboard {
        id: String,
        text: String,
    },
    CopyCalculator {
        expression: String,
        value: String,
    },
    PasteSnippet {
        id: String,
        name: String,
        text: String,
    },
    PasteStackNext,
    PasteEmoji {
        ch: String,
        name: String,
    },
    Timer(crate::timers::TimerAction),
    Brightness(crate::brightness::BrightnessAction),
    Audio(crate::audio::AudioAction),
    Media(crate::media::MediaAction),
    OpenNote {
        id: String,
    },
    OpenFile {
        path: PathBuf,
    },
    /// Open the folder inside Runecall's path browser (update the query to that directory).
    BrowseFolder {
        path: PathBuf,
    },
    SearchWeb {
        query: String,
    },
    RunCommand {
        command: String,
    },
    /// Fill an evaluation engine command template into the search bar without hiding.
    CompleteQuery {
        query: String,
    },
    PluginCommand {
        plugin_id: String,
        command_id: String,
        mode: runecall_plugin_proto::manifest::CommandMode,
        title: String,
    },
    PluginIndexEntry {
        plugin_id: String,
        entry: runecall_plugin_proto::rpc::IndexEntry,
    },
    Builtin(BuiltinAction),
}

impl Action {
    pub fn builtin(&self) -> Option<BuiltinAction> {
        match self {
            Action::Builtin(action) => Some(*action),
            _ => None,
        }
    }

    /// Footer verb for Enter, e.g. `Open`, `Switch`, `Paste`, `Copy`.
    pub fn primary_verb(&self) -> &'static str {
        match self {
            Action::Launch { target, .. } => match target {
                LaunchTarget::Script { .. } | LaunchTarget::Workflow(_) => "Run",
                _ => "Open",
            },
            Action::FocusWindow { .. } => "Switch",
            Action::PasteClipboard { .. }
            | Action::PasteSnippet { .. }
            | Action::PasteStackNext => "Paste",
            Action::PasteEmoji { .. } => "Copy",
            Action::Timer(action) => action.primary_verb(),
            Action::Brightness(action) => action.primary_verb(),
            Action::Audio(action) => action.primary_verb(),
            Action::Media(action) => action.primary_verb(),
            Action::OpenNote { .. } => "Open",
            Action::CopyCalculator { .. } => "Copy",
            Action::OpenFile { .. } | Action::BrowseFolder { .. } => "Open",
            Action::SearchWeb { .. } => "Search web",
            Action::RunCommand { .. } => "Run",
            Action::CompleteQuery { .. } => "Fill",
            Action::PluginCommand { mode, .. } => match mode {
                runecall_plugin_proto::manifest::CommandMode::View => "Open",
                runecall_plugin_proto::manifest::CommandMode::NoView => "Run",
                runecall_plugin_proto::manifest::CommandMode::Index => "Sync",
            },
            Action::PluginIndexEntry { .. } => "Open",
            Action::Builtin(BuiltinAction::ClearClipboard) => "Clear",
            Action::Builtin(BuiltinAction::PasteStackNext) => "Paste",
            Action::Builtin(BuiltinAction::OpenGuide) => "Read",
            Action::Builtin(BuiltinAction::OpenPatchNotes) => "Read",
            Action::Builtin(BuiltinAction::CheckForUpdates) => "Check",
            Action::Builtin(BuiltinAction::OpenAppearance) => "Edit",
            Action::Builtin(BuiltinAction::OpenHotkeys) => "Edit",
            Action::Builtin(BuiltinAction::OpenPlugins) => "Edit",
            Action::Builtin(BuiltinAction::OpenCommands) => "Edit",
            Action::Builtin(BuiltinAction::OpenNotes) => "Open",
            Action::Builtin(BuiltinAction::PublicIp) => "Look up",
            Action::Builtin(BuiltinAction::Timer) => "Fill",
            Action::Builtin(BuiltinAction::Stopwatch | BuiltinAction::Pomodoro) => "Start",
            Action::Builtin(BuiltinAction::Brightness) => "Show",
            Action::Builtin(BuiltinAction::AudioOutputs | BuiltinAction::AudioInputs) => "List",
            Action::Builtin(BuiltinAction::Volume) => "Show",
            Action::Builtin(BuiltinAction::NowPlaying) => "Show",
            Action::Builtin(BuiltinAction::MediaPlayPause) => "Play/Pause",
            Action::Builtin(BuiltinAction::MediaNext) => "Next",
            Action::Builtin(BuiltinAction::MediaPrevious) => "Previous",
            Action::Builtin(BuiltinAction::ScreenOcr) => "Select",
            Action::Builtin(BuiltinAction::ColorPicker) => "Pick",
            Action::Builtin(BuiltinAction::ColorPalette) => "Browse",
            Action::Builtin(BuiltinAction::ReloadCatalog) => "Reload",
            Action::Builtin(BuiltinAction::ToggleClipboard) => "Toggle",
            Action::Builtin(BuiltinAction::System(sys)) => sys.verb(),
            Action::Builtin(BuiltinAction::Quit) => "Quit",
            Action::Builtin(_) => "Open",
        }
    }

    pub fn destructive(&self) -> bool {
        match self {
            Action::Builtin(BuiltinAction::ClearClipboard | BuiltinAction::Quit) => true,
            Action::Builtin(BuiltinAction::System(sys)) => sys.destructive(),
            _ => false,
        }
    }
}

/// One rendered result row. The view is a pure function of the state's rows.
#[derive(Clone, Debug, PartialEq)]
pub struct ResultRow {
    /// Stable identity used to preserve selection across refreshes.
    pub id: String,
    pub kind: RowKind,
    pub title: String,
    /// Short muted inline subtitle; may be empty.
    pub subtitle: String,
    pub section: Section,
    pub action: Action,
    /// Byte ranges in `title` to accent as fuzzy-match hits.
    pub spans: Vec<(usize, usize)>,
    /// Extra preview text (clipboard / detail panes).
    pub detail: Option<String>,
    /// True when the user pinned this row.
    pub pinned: bool,
    /// Optional user-assigned or built-in alias badge displayed on the row.
    pub alias: Option<String>,
    /// Display name of the owning application for window rows (used for icons).
    pub app: Option<String>,
    /// Optional icon cache key attached by the producer (e.g. resolved executable key for windows).
    pub icon_key: Option<String>,
    /// Structured payload for rows produced by the unified evaluation engine.
    pub eval: Option<Box<crate::eval::EvaluationResult>>,
    /// True for near-command suggestions that should show the ALMOST badge.
    pub almost: bool,
}

impl ResultRow {
    pub fn new(
        id: impl Into<String>,
        kind: RowKind,
        title: impl Into<String>,
        subtitle: impl Into<String>,
        action: Action,
    ) -> Self {
        Self {
            id: id.into(),
            kind,
            title: title.into(),
            subtitle: subtitle.into(),
            section: Section::Top,
            action,
            spans: Vec::new(),
            detail: None,
            pinned: false,
            alias: None,
            app: None,
            icon_key: None,
            eval: None,
            almost: false,
        }
    }

    pub fn with_eval(mut self, eval: crate::eval::EvaluationResult) -> Self {
        self.eval = Some(Box::new(eval));
        self
    }

    pub fn with_almost(mut self, almost: bool) -> Self {
        self.almost = almost;
        self
    }

    pub fn with_alias(mut self, alias: Option<String>) -> Self {
        self.alias = alias;
        self
    }

    pub fn in_section(mut self, section: Section) -> Self {
        self.section = section;
        self
    }

    pub fn pinned(mut self, pinned: bool) -> Self {
        self.pinned = pinned;
        self
    }

    pub fn with_detail(mut self, detail: Option<String>) -> Self {
        self.detail = detail;
        self
    }

    pub fn with_app(mut self, app: Option<String>) -> Self {
        self.app = app;
        self
    }

    pub fn with_icon_key(mut self, icon_key: Option<String>) -> Self {
        self.icon_key = icon_key;
        self
    }

    /// Footer verb for the primary action.
    pub fn enter_hint(&self) -> &'static str {
        self.action.primary_verb()
    }

    /// Muted category label shown on the right of the row.
    pub fn category(&self) -> &'static str {
        if self.kind == RowKind::Generator {
            return "Generator";
        }
        if self.kind == RowKind::Note {
            return "Note";
        }
        if matches!(self.action, Action::CompleteQuery { .. }) {
            return "Eval";
        }
        if matches!(
            self.action,
            Action::Builtin(
                BuiltinAction::SwitchScope(_)
                    | BuiltinAction::OpenSettings
                    | BuiltinAction::OpenGuide
            )
        ) {
            return "View";
        }
        if matches!(self.action, Action::BrowseFolder { .. }) {
            return "Folder";
        }
        match self.kind {
            RowKind::Url => "Link",
            RowKind::Quicklink => "Quicklink",
            RowKind::Fallback => "Search",
            _ => self.kind.category(),
        }
    }
}

pub const DEFAULT_PLUGIN_REGISTRY_URL: &str =
    "https://raw.githubusercontent.com/nerhZ/Runecall-Plugins/main/index.json";

pub fn default_plugin_registry_url() -> String {
    DEFAULT_PLUGIN_REGISTRY_URL.to_owned()
}

fn default_true() -> bool {
    true
}

/// Keyboard availability and record controls in one small serialisable struct.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub hotkey: String,
    /// Optional global shortcut that opens directly into Clipboard History (empty disables it).
    pub clipboard_hotkey: String,
    pub clipboard_history: bool,
    /// Process names whose clipboard writes are never recorded (case-insensitive, with or without `.exe`).
    pub clipboard_denylist: Vec<String>,
    /// Include noise shortcuts (Help, Uninstall, ReadMe, Manual, URL-only junk) even in default results.
    pub include_start_menu_noise: bool,
    /// Background file search. Enabled by default.
    pub file_search: bool,
    /// Fixed-drive roots explicitly turned off in Settings -> Files when `file_search_index_drives` is enabled.
    pub file_search_disabled_drives: Vec<String>,
    /// Index whole local drives in addition to user/custom folders. Off by default.
    pub file_search_index_drives: bool,
    /// Index the built-in user folders (Desktop, Documents, Downloads, Pictures, Videos, Music, OneDrive) plus `file_search_roots`.
    pub file_search_specific_folders: bool,
    /// Additional folders for specific-folder indexing.
    pub file_search_roots: Vec<String>,
    /// Include OS, app, dependency, game library, and cache folders in file search.
    pub file_search_include_system: bool,
    /// Folder paths excluded from file search scanning and watching.
    pub file_search_excludes: Vec<String>,
    /// Extract searchable text from copied images locally. Enabled by default.
    pub ocr_images: bool,
    /// Offer a web-search fallback when local matches are weak.
    pub web_fallback: bool,
    /// Offer a "run command" fallback. Off by default so keystrokes never execute implicitly.
    pub run_command_fallback: bool,
    /// Hide the overlay automatically when another window takes focus.
    /// Defaults to `false` on Linux (focus-follows-mouse compositors) and `true` on Windows.
    pub close_on_focus_loss: bool,
    /// Disable typing, list, and panel animations when true (animations are enabled by default).
    pub reduced_motion: bool,
    /// Check GitHub Releases on startup and install updates automatically.
    pub auto_update: bool,
    /// Check the Plugin Marketplace registry on startup and auto-update verified plugins
    /// that do not request new permissions.
    #[serde(default = "default_true")]
    pub auto_update_plugins: bool,
    /// Theme key (`warm`, `paper`, `blush`, `aero`, `ocean`, `violet`, `rose`, `forest`, `oled`). Legacy configs may use `accent`.
    #[serde(alias = "accent")]
    pub theme: String,
    /// Panel background opacity percentage (60 to 100).
    pub panel_opacity: u8,
    /// Global font scale percentage (80 to 140).
    pub font_scale: u8,
    /// Use the Windows Acrylic popover material behind the panel and HUD.
    pub acrylic_material: bool,
    /// Unified evaluation engine settings (`[evaluation]`).
    pub evaluation: crate::eval::EngineConfig,
    /// Optional local plugin directories sideloaded for development.
    pub plugin_dev_paths: Vec<String>,
    /// HTTPS registry index used by Settings -> Plugins -> Marketplace.
    #[serde(default = "default_plugin_registry_url")]
    pub plugin_registry_url: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hotkey: "alt+space".to_owned(),
            clipboard_hotkey: String::new(),
            clipboard_history: true,
            clipboard_denylist: Vec::new(),
            include_start_menu_noise: false,
            file_search: true,
            file_search_disabled_drives: Vec::new(),
            file_search_index_drives: false,
            file_search_specific_folders: true,
            file_search_roots: Vec::new(),
            file_search_include_system: false,
            file_search_excludes: Vec::new(),
            ocr_images: true,
            web_fallback: true,
            run_command_fallback: false,
            close_on_focus_loss: !cfg!(target_os = "linux"),
            reduced_motion: false,
            auto_update: true,
            auto_update_plugins: true,
            theme: "warm".to_owned(),
            panel_opacity: crate::theme::DEFAULT_PANEL_OPACITY,
            font_scale: crate::theme::DEFAULT_FONT_SCALE,
            acrylic_material: true,
            evaluation: crate::eval::EngineConfig::default(),
            plugin_dev_paths: Vec::new(),
            plugin_registry_url: default_plugin_registry_url(),
        }
    }
}

/// Classification tier for Start Menu shortcuts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AppTier {
    /// Genuine user-facing application shown in idle suggestions and normal searches.
    #[default]
    App,
    /// Admin/dev/system tool or variant shortcut (e.g. VS Command Prompt, ODBC, Private Browsing).
    /// Hidden by default and revealed when specifically searched.
    Tool,
    /// Maintenance, doc, uninstaller, URL bookmark, or broken shortcut.
    /// Hidden unless the query asks for a noise term or `include_start_menu_noise = true`.
    Noise,
}

/// Start Menu application discovered from a `.lnk` / `.url` shortcut or packaged app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub keywords: Vec<String>,
    /// Filtering tier separating genuine apps from niche tools and Start Menu noise.
    pub tier: AppTier,
    /// `Some(app_id)` for packaged / UWP apps launched through `AppsFolder`.
    pub packaged_id: Option<String>,
    /// Optional key used to look up an extracted icon (normally the shortcut or executable path).
    pub icon_key: Option<String>,
}

impl AppEntry {
    pub fn shortcut(id: String, name: String, path: PathBuf, keywords: Vec<String>) -> Self {
        let icon_key = Some(path.to_string_lossy().into_owned());
        Self {
            id,
            name,
            path,
            keywords,
            tier: AppTier::App,
            packaged_id: None,
            icon_key,
        }
    }

    pub fn launch_target(&self) -> LaunchTarget {
        if let Some(app_id) = &self.packaged_id {
            LaunchTarget::PackagedApp {
                app_id: app_id.clone(),
                name: self.name.clone(),
                icon_key: self.icon_key.clone(),
            }
        } else {
            LaunchTarget::Shortcut(self.path.clone())
        }
    }
}

/// A quicklink expands a URL template with parameterised query text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quicklink {
    /// Command pattern such as `gh {query}` or `gh`.
    pub pattern: String,
    /// URL template with `{query}` placeholder (URL-encoded on expansion).
    pub url_template: String,
}

/// A reusable snippet pasted into the previous window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnippetEntry {
    pub id: String,
    pub name: String,
    pub keyword: Option<String>,
    /// Optional invocation pattern such as `;sig {name} {role}` for Tab-navigable arguments.
    pub pattern: Option<String>,
    pub text: String,
    pub hotkey: String,
}

/// User-configured app, script, URL, or quicklink.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandEntry {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub keywords: Vec<String>,
    pub target: LaunchTarget,
    pub quicklink: Option<Quicklink>,
    pub hotkey: String,
}

/// Everything searchable that is not derived from runtime state.
#[derive(Clone, Debug, Default)]
pub struct Catalog {
    pub apps: Vec<AppEntry>,
    pub commands: Vec<CommandEntry>,
    pub snippets: Vec<SnippetEntry>,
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
    pub pid: u32,
    pub minimized: bool,
    /// Cache key for the owning executable's icon (`exe:<canonical path key>` when known).
    pub icon_key: Option<String>,
}

impl WindowEntry {
    pub fn id(&self) -> String {
        format!("win:{:x}", self.hwnd as usize)
    }
}

/// One indexed local file for background async file search (`f ` keyword).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEntry {
    pub path: PathBuf,
    pub name: String,
    /// Lowercased full path used as secondary search text.
    pub search: String,
    /// Byte offset of the lowercased basename inside `search`.
    pub name_offset: u32,
    /// Precomputed relevance tier so search does not re-parse every extension.
    pub rank: u8,
    /// Last-modified timestamp as Unix epoch seconds (`0` when unknown).
    pub modified: u64,
}

impl FileEntry {
    pub fn from_path(path: PathBuf) -> Self {
        Self::from_path_with_meta(path, None, 0)
    }

    /// Build or rebuild an entry with an optional precomputed rank and Unix mtime.
    pub fn from_path_with_meta(path: PathBuf, rank: Option<u8>, modified: u64) -> Self {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_owned();
        let search = normalized_lower_path_text(&path);
        let name_offset = match (search.rfind('/'), search.rfind('\\')) {
            (Some(slash), Some(backslash)) => slash.max(backslash) + 1,
            (Some(index), None) | (None, Some(index)) => index + 1,
            (None, None) => 0,
        };
        let rank =
            rank.unwrap_or_else(|| crate::file_index::file_search_rank_for_path(&search, &name));
        Self {
            path,
            name,
            search,
            name_offset: name_offset as u32,
            rank,
            modified,
        }
    }

    /// Lowercased basename slice, already precomputed inside `search`.
    pub fn lower_name(&self) -> &str {
        &self.search[self.name_offset as usize..]
    }

    pub fn id(&self) -> String {
        format!("file:{}", normalized_file_path_text(&self.path))
    }

    /// Whether `id` is this entry's `file:` identifier, without allocating a fresh id string.
    pub fn id_matches(&self, id: &str) -> bool {
        let Some(rest) = id.strip_prefix("file:") else {
            return false;
        };
        let path = self.path.to_string_lossy();
        if cfg!(windows) {
            let mut id_chars = rest.chars();
            for ch in path.chars() {
                let mapped = if ch == '/' { '\\' } else { ch };
                if id_chars.next() != Some(mapped) {
                    return false;
                }
            }
            id_chars.next().is_none()
        } else {
            path == rest
        }
    }
}

/// Canonical separator text for file identity and path matching so `C:/a` and `C:\a` share
/// pin/hidden state and selection across path browsing and the file index.
fn normalized_file_path_text(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        text.replace('/', "\\")
    } else {
        text.into_owned()
    }
}

/// Lowercased normalized path text without a second intermediate allocation on the ASCII fast
/// path, used for every indexed file's secondary search text.
pub(crate) fn normalized_lower_path_text(path: &Path) -> String {
    let text = path.to_string_lossy();
    let mut out = String::with_capacity(text.len());
    if text.is_ascii() {
        for byte in text.bytes() {
            let byte = if cfg!(windows) && byte == b'/' {
                b'\\'
            } else {
                byte.to_ascii_lowercase()
            };
            out.push(char::from(byte));
        }
    } else {
        for ch in text.chars() {
            let ch = if cfg!(windows) && ch == '/' { '\\' } else { ch };
            if ch.is_ascii() {
                out.push(ch.to_ascii_lowercase());
            } else {
                for lower in ch.to_lowercase() {
                    out.push(lower);
                }
            }
        }
    }
    out
}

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

fn is_zero_u32(value: &u32) -> bool {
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
        Self {
            tone: NoticeTone::Info,
            text: text.into(),
        }
    }

    pub fn success(text: impl Into<String>) -> Self {
        Self {
            tone: NoticeTone::Success,
            text: text.into(),
        }
    }

    pub fn error(text: impl Into<String>) -> Self {
        Self {
            tone: NoticeTone::Error,
            text: text.into(),
        }
    }
}

/// Modal data describing missing Linux helper dependencies and an install command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DependencyPrompt {
    pub feature: String,
    pub tools: Vec<String>,
    pub command: Option<String>,
    pub copied: bool,
    pub copy_error: Option<String>,
}

/// Which direction a settings/commands/aliases backup dialog is running.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackupMode {
    Export,
    Import,
}

/// Modal overlays owned by the app state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Modal {
    #[default]
    None,
    ClearClipboard,
    KillProcess {
        pid: u32,
        name: String,
    },
    ConfirmUninstall {
        name: String,
        target: LaunchTarget,
    },
    ConfirmSystem(SystemAction),
    SetAlias {
        id: String,
        label: String,
    },
    SetViewKeyword {
        scope: Scope,
    },
    RenameFile {
        path: PathBuf,
        name: String,
    },
    CreateEntry {
        parent: PathBuf,
        kind: NewEntryKind,
    },
    MoveFile {
        paths: Vec<PathBuf>,
        name: String,
    },
    SaveImage {
        source: PathBuf,
    },
    Backup {
        mode: BackupMode,
    },
    ConfirmImportBackup {
        source: PathBuf,
    },
    ConfirmRecycle {
        paths: Vec<PathBuf>,
        name: String,
    },
    PatchNotes,
    NoteZoom {
        id: String,
    },
    Onboarding,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    MissingDependencies(DependencyPrompt),
}

/// Kind of file-system entry created from the path browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewEntryKind {
    Folder,
    File,
}

impl NewEntryKind {
    pub const fn noun(self) -> &'static str {
        match self {
            NewEntryKind::Folder => "folder",
            NewEntryKind::File => "file",
        }
    }

    pub const fn default_name(self) -> &'static str {
        match self {
            NewEntryKind::Folder => "New folder",
            NewEntryKind::File => "New file.txt",
        }
    }
}

impl Modal {
    pub fn is_open(&self) -> bool {
        !matches!(self, Modal::None)
    }
}

/// Which global shortcut is being recorded or updated from Settings.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum HotkeyTarget {
    Main,
    Clipboard,
    /// A user command, quicklink, snippet, or installed app id.
    Entry(String),
}

fn stable_key_component(id: &str) -> String {
    let mut out = String::new();
    for ch in id.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch);
        } else {
            out.push('-');
        }
    }
    out
}

/// Stable Rune element key for a command/snippet/app hotkey row.
pub fn entry_hotkey_key(id: &str) -> String {
    format!("hotkey-entry-{}", stable_key_component(id))
}

/// Stable Rune element key for an Applications row action.
pub fn application_control_key(prefix: &str, id: &str) -> String {
    format!("applications-{prefix}-{}", stable_key_component(id))
}

/// Tabs inside the Settings window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsTab {
    #[default]
    General,
    Appearance,
    Hotkeys,
    Evaluation,
    Applications,
    Files,
    Commands,
    Plugins,
    Guide,
    Aliases,
    Diagnostics,
}

impl SettingsTab {
    pub const ALL: [SettingsTab; 11] = [
        SettingsTab::General,
        SettingsTab::Appearance,
        SettingsTab::Hotkeys,
        SettingsTab::Evaluation,
        SettingsTab::Applications,
        SettingsTab::Files,
        SettingsTab::Commands,
        SettingsTab::Plugins,
        SettingsTab::Guide,
        SettingsTab::Aliases,
        SettingsTab::Diagnostics,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            SettingsTab::General => "General",
            SettingsTab::Appearance => "Appearance",
            SettingsTab::Hotkeys => "Hotkeys",
            SettingsTab::Evaluation => "Evaluation",
            SettingsTab::Applications => "Applications",
            SettingsTab::Files => "Files",
            SettingsTab::Commands => "Commands & Snippets",
            SettingsTab::Plugins => "Plugins",
            SettingsTab::Guide => "Guide",
            SettingsTab::Aliases => "Aliases",
            SettingsTab::Diagnostics => "Diagnostics",
        }
    }

    /// Compact label for the fixed-width sidebar, which must fit at the largest font scale.
    pub const fn sidebar_label(self) -> &'static str {
        match self {
            SettingsTab::Commands => "Commands",
            other => other.label(),
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            SettingsTab::General => "general",
            SettingsTab::Appearance => "appearance",
            SettingsTab::Hotkeys => "hotkeys",
            SettingsTab::Evaluation => "eval",
            SettingsTab::Applications => "applications",
            SettingsTab::Files => "files",
            SettingsTab::Commands => "commands",
            SettingsTab::Plugins => "plugins",
            SettingsTab::Guide => "guide",
            SettingsTab::Aliases => "aliases",
            SettingsTab::Diagnostics => "diagnostics",
        }
    }
}

/// Tabs inside Settings -> Plugins.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PluginSettingsSubTab {
    #[default]
    Installed,
    Marketplace,
}

impl PluginSettingsSubTab {
    pub const fn label(self) -> &'static str {
        match self {
            PluginSettingsSubTab::Installed => "Installed",
            PluginSettingsSubTab::Marketplace => "Marketplace",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            PluginSettingsSubTab::Installed => "installed",
            PluginSettingsSubTab::Marketplace => "marketplace",
        }
    }
}

/// Sub-views that replace the result list inside the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubView {
    /// Manage pinned and hidden item ids.
    HiddenPinned,
    /// 90-day searchable evaluation engine history.
    EvalHistory,
    /// Captured output from a script command running/finished in `panel` output mode.
    ScriptOutput,
    /// Extracted text from full-screen OCR capture.
    ScreenOcr,
    /// Read-only note files with a filterable list and viewer.
    Notes,
    /// Scrollable swatch grid of all CSS named colours.
    ColorPalette,
    /// Native rendered plugin view and navigation stack.
    Plugin,
}

impl SubView {
    pub const fn title(self) -> &'static str {
        match self {
            SubView::HiddenPinned => "Hidden & Pinned",
            SubView::EvalHistory => "Evaluation History",
            SubView::ScriptOutput => "Script Output",
            SubView::ScreenOcr => "Text from Screen",
            SubView::Notes => "Notes",
            SubView::ColorPalette => "Colours",
            SubView::Plugin => "Plugin",
        }
    }
}

/// A row in the action panel opened with `Ctrl+K`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelAction {
    Primary,
    RunAsAdmin,
    Uninstall,
    OpenFileLocation,
    OpenFolder,
    OpenInTerminal,
    ExcludeFolderFromSearch,
    CopyPath,
    InspectUrl,
    SaveImage,
    SaveAsNote,
    CopyNoteContents,
    OpenNoteInEditor,
    OpenNoteFolder,
    PasteStackToggle,
    CopyFile,
    CutFile,
    PasteFiles,
    NewFolder,
    NewFile,
    PathBack,
    PathForward,
    RenameFile,
    MoveFile,
    DuplicateFile,
    CopyFileContents,
    CompressZip,
    RecycleFile,
    ParentFolder,
    PastePlainText,
    SaveAsSnippet,
    Transform(crate::transforms::TextTransform),
    CopyOnly,
    PasteResult,
    PutInSearchBar,
    SwapUnits,
    RefreshCurrencies,
    RefreshPublicIp,
    OpenExternal,
    ShowEvalHistory,
    TogglePin,
    SetAlias,
    ToggleHidden,
    KillProcess,
    DeleteClipboard,
    CopyImage,
    CopyOcrText,
    TimerReset,
    TimerCancel,
    TimerCopyLabel,
    BrightnessUp,
    BrightnessDown,
    BrightnessMax,
    BrightnessHalf,
    VolumeUp,
    VolumeDown,
    VolumeMute,
    VolumeMax,
    VolumeHalf,
    AudioOutputs,
    AudioInputs,
    MediaToggle,
    MediaNext,
    MediaPrevious,
    MediaCopyInfo,
    Regenerate,
    PasteEmoji,
}

impl PanelAction {
    pub fn label(self) -> String {
        match self {
            PanelAction::Primary => "Open".to_owned(),
            PanelAction::RunAsAdmin => "Run as Administrator".to_owned(),
            PanelAction::Uninstall => "Uninstall…".to_owned(),
            PanelAction::OpenFileLocation => "Open File Location".to_owned(),
            PanelAction::OpenFolder => "Open Folder".to_owned(),
            PanelAction::OpenInTerminal => "Open in Terminal".to_owned(),
            PanelAction::ExcludeFolderFromSearch => "Exclude Folder from File Search".to_owned(),
            PanelAction::CopyPath => "Copy Path".to_owned(),
            PanelAction::InspectUrl => "Inspect URL".to_owned(),
            PanelAction::SaveImage => "Save Image…".to_owned(),
            PanelAction::SaveAsNote => "Save as Note".to_owned(),
            PanelAction::CopyNoteContents => "Copy Note Contents".to_owned(),
            PanelAction::OpenNoteInEditor => "Open Note in Editor".to_owned(),
            PanelAction::OpenNoteFolder => "Show Notes Folder".to_owned(),
            PanelAction::PasteStackToggle => "Add to Paste Stack".to_owned(),
            PanelAction::CopyFile => "Copy File".to_owned(),
            PanelAction::CutFile => "Cut File".to_owned(),
            PanelAction::PasteFiles => "Paste Files Here".to_owned(),
            PanelAction::NewFolder => "New Folder…".to_owned(),
            PanelAction::NewFile => "New File…".to_owned(),
            PanelAction::PathBack => "Back".to_owned(),
            PanelAction::PathForward => "Forward".to_owned(),
            PanelAction::RenameFile => "Rename…".to_owned(),
            PanelAction::MoveFile => "Move To…".to_owned(),
            PanelAction::DuplicateFile => "Duplicate".to_owned(),
            PanelAction::CopyFileContents => "Copy File Contents".to_owned(),
            PanelAction::CompressZip => "Compress to ZIP".to_owned(),
            PanelAction::RecycleFile => "Move to Recycle Bin".to_owned(),
            PanelAction::ParentFolder => "Parent Folder".to_owned(),
            PanelAction::PastePlainText => "Paste as Plain Text".to_owned(),
            PanelAction::SaveAsSnippet => "Save as Snippet".to_owned(),
            PanelAction::Transform(t) => t.label().to_owned(),
            PanelAction::CopyOnly => "Copy".to_owned(),
            PanelAction::PasteResult => "Paste Answer".to_owned(),
            PanelAction::PutInSearchBar => "Put Answer in Search Bar".to_owned(),
            PanelAction::SwapUnits => "Swap Units".to_owned(),
            PanelAction::RefreshCurrencies => "Refresh Currencies".to_owned(),
            PanelAction::RefreshPublicIp => "Refresh Public IP".to_owned(),
            PanelAction::OpenExternal => "Open in Browser / Maps".to_owned(),
            PanelAction::ShowEvalHistory => "Show Evaluation History".to_owned(),
            PanelAction::TogglePin => "Pin".to_owned(),
            PanelAction::SetAlias => "Set Alias…".to_owned(),
            PanelAction::ToggleHidden => "Hide from Results".to_owned(),
            PanelAction::KillProcess => "Kill Process…".to_owned(),
            PanelAction::DeleteClipboard => "Delete Clipboard Item".to_owned(),
            PanelAction::CopyImage => "Copy Image".to_owned(),
            PanelAction::CopyOcrText => "Copy Text from Image".to_owned(),
            PanelAction::TimerReset => "Reset Timer".to_owned(),
            PanelAction::TimerCancel => "Cancel Timer".to_owned(),
            PanelAction::TimerCopyLabel => "Copy Label".to_owned(),
            PanelAction::BrightnessUp => "Brightness Up 10%".to_owned(),
            PanelAction::BrightnessDown => "Brightness Down 10%".to_owned(),
            PanelAction::BrightnessMax => "Brightness 100%".to_owned(),
            PanelAction::BrightnessHalf => "Brightness 50%".to_owned(),
            PanelAction::VolumeUp => "Volume Up 10%".to_owned(),
            PanelAction::VolumeDown => "Volume Down 10%".to_owned(),
            PanelAction::VolumeMute => "Mute".to_owned(),
            PanelAction::VolumeMax => "Volume 100%".to_owned(),
            PanelAction::VolumeHalf => "Volume 50%".to_owned(),
            PanelAction::AudioOutputs => "Output Devices".to_owned(),
            PanelAction::AudioInputs => "Input Devices".to_owned(),
            PanelAction::MediaToggle => "Play/Pause".to_owned(),
            PanelAction::MediaNext => "Next Track".to_owned(),
            PanelAction::MediaPrevious => "Previous Track".to_owned(),
            PanelAction::MediaCopyInfo => "Copy Track Info".to_owned(),
            PanelAction::Regenerate => "Regenerate".to_owned(),
            PanelAction::PasteEmoji => "Paste Emoji".to_owned(),
        }
    }

    pub const fn destructive(self) -> bool {
        matches!(
            self,
            PanelAction::Uninstall
                | PanelAction::KillProcess
                | PanelAction::DeleteClipboard
                | PanelAction::RecycleFile
                | PanelAction::TimerCancel
        )
    }

    /// Extra words matched by the Action Panel filter in addition to the visible label.
    pub const fn keywords(self) -> &'static str {
        match self {
            PanelAction::Primary => "open run launch enter",
            PanelAction::RunAsAdmin => "elevate admin uac administrator",
            PanelAction::Uninstall => "uninstall remove app application program",
            PanelAction::OpenFileLocation => "reveal explorer location containing folder",
            PanelAction::OpenFolder => "folder directory explorer",
            PanelAction::OpenInTerminal => "terminal shell console powershell cmd",
            PanelAction::ExcludeFolderFromSearch => {
                "exclude ignore hide folder directory file search blocklist"
            }
            PanelAction::CopyPath => "copy path url title",
            PanelAction::InspectUrl => {
                "inspect url parse breakdown query params host scheme path link"
            }
            PanelAction::SaveImage => "save image png export file as picture screenshot",
            PanelAction::SaveAsNote => "save note scratchpad clipboard text",
            PanelAction::CopyNoteContents => "copy note contents body text clipboard",
            PanelAction::OpenNoteInEditor => "open note editor external file",
            PanelAction::OpenNoteFolder => "show notes folder explorer directory",
            PanelAction::PasteStackToggle => {
                "paste stack queue add remove sequential multiple clips"
            }
            PanelAction::CopyFile => "copy file folder clipboard paste actual",
            PanelAction::CutFile => "cut file folder clipboard transfer",
            PanelAction::PasteFiles => "paste files here drop transfer",
            PanelAction::NewFolder => "new create folder directory mkdir",
            PanelAction::NewFile => "new create file document",
            PanelAction::PathBack => "back previous history navigate",
            PanelAction::PathForward => "forward next history navigate",
            PanelAction::RenameFile => "rename name",
            PanelAction::MoveFile => "move relocate destination folder file",
            PanelAction::DuplicateFile => "duplicate copy clone in place file folder",
            PanelAction::CopyFileContents => "copy file contents text read clipboard",
            PanelAction::CompressZip => "compress zip archive folder file",
            PanelAction::RecycleFile => "recycle delete remove trash bin",
            PanelAction::ParentFolder => "parent up directory folder navigate",
            PanelAction::PastePlainText => "paste plain unformatted text",
            PanelAction::SaveAsSnippet => "save snippet library",
            PanelAction::Transform(_) => "transform convert copy case",
            PanelAction::CopyOnly => "copy clipboard",
            PanelAction::PasteResult => "paste answer result",
            PanelAction::PutInSearchBar => "fill search query answer",
            PanelAction::SwapUnits => "swap units convert",
            PanelAction::RefreshCurrencies => "refresh currency rates",
            PanelAction::RefreshPublicIp => "refresh public ip address network",
            PanelAction::OpenExternal => "browser maps open external",
            PanelAction::ShowEvalHistory => "history evaluation eval",
            PanelAction::TogglePin => "pin unpin sticky",
            PanelAction::SetAlias => "alias rename shortcut",
            PanelAction::ToggleHidden => "hide unhide show results",
            PanelAction::KillProcess => "kill terminate process close task",
            PanelAction::DeleteClipboard => "delete remove trash clipboard",
            PanelAction::CopyImage => "copy image screenshot",
            PanelAction::CopyOcrText => {
                "copy text from image copy text in image text from image text in image text on image ocr extracted screenshot clipboard read extract"
            }
            PanelAction::TimerReset => "reset restart timer stopwatch pomodoro",
            PanelAction::TimerCancel => "cancel delete remove timer countdown",
            PanelAction::TimerCopyLabel => "copy label name timer",
            PanelAction::BrightnessUp => {
                "brightness bright screen display increase raise up lighter brighter 10"
            }
            PanelAction::BrightnessDown => {
                "brightness bright screen display decrease lower down dim darker 10"
            }
            PanelAction::BrightnessMax => "brightness bright screen display maximum max full 100",
            PanelAction::BrightnessHalf => "brightness bright screen display half 50",
            PanelAction::VolumeUp => "volume sound audio increase raise up louder 10",
            PanelAction::VolumeDown => "volume sound audio decrease lower down quieter 10",
            PanelAction::VolumeMute => "volume sound audio mute unmute silence toggle",
            PanelAction::VolumeMax => "volume sound audio maximum max full 100",
            PanelAction::VolumeHalf => "volume sound audio half 50",
            PanelAction::AudioOutputs => {
                "output devices speakers headphones audio sound playback switch"
            }
            PanelAction::AudioInputs => "input devices microphone mic recording audio sound switch",
            PanelAction::MediaToggle => "media play pause toggle resume stop music song",
            PanelAction::MediaNext => "media next skip track forward music song",
            PanelAction::MediaPrevious => "media previous prev skip back track music song",
            PanelAction::MediaCopyInfo => "copy track song title artist album info media",
            PanelAction::Regenerate => "regenerate reroll refresh random new",
            PanelAction::PasteEmoji => "paste emoji insert type",
        }
    }

    /// Direct shortcut label shown as a keycap and handled while the Action Panel is open.
    pub const fn shortcut_label(self) -> Option<&'static str> {
        match self {
            PanelAction::Primary => Some("Enter"),
            PanelAction::CopyOnly | PanelAction::CopyImage | PanelAction::CopyNoteContents => {
                Some("Ctrl+Enter")
            }
            PanelAction::PastePlainText => Some("Ctrl+Shift+V"),
            PanelAction::RunAsAdmin | PanelAction::CopyOcrText => Some("Ctrl+Shift+Enter"),
            PanelAction::OpenFileLocation => Some("Ctrl+Shift+E"),
            PanelAction::OpenInTerminal => Some("Ctrl+Shift+T"),
            PanelAction::CopyPath => Some("Ctrl+Shift+C"),
            PanelAction::NewFolder => Some("Ctrl+Shift+N"),
            PanelAction::NewFile => Some("Ctrl+Alt+N"),
            PanelAction::PasteEmoji => Some("Ctrl+Shift+V"),
            PanelAction::PathBack => Some("Alt+Left"),
            PanelAction::PathForward => Some("Alt+Right"),
            PanelAction::PasteFiles => Some("Ctrl+Shift+V"),
            PanelAction::ParentFolder => Some("Alt+Up"),
            PanelAction::TogglePin => Some("Ctrl+Shift+P"),
            PanelAction::ToggleHidden => Some("Ctrl+Shift+H"),
            PanelAction::DeleteClipboard => Some("Ctrl+Del"),
            _ => None,
        }
    }
}

/// Serializable window geometry for secondary windows restored across launches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedWindowPlacement {
    pub position: (i32, i32),
    pub content_size: (u32, u32),
    /// Physical outer frame size, including Rune's custom-frame borders, when recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outer_size: Option<(u32, u32)>,
    pub scale: f64,
    pub maximized: bool,
    pub restore: Option<((i32, i32), (u32, u32))>,
}

/// Persisted local UI preferences (pins and hidden IDs). Stored separately from settings so
/// normal config edits never race with pin changes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalPrefs {
    pub version: u32,
    pub pinned: Vec<String>,
    pub hidden: Vec<String>,
    /// Map of item ID -> short lowercase alias (e.g. `"app:visual-studio-code"` -> `"v"`).
    pub aliases: BTreeMap<String, String>,
    /// Map of installed app ID -> global shortcut chord recorded from Applications.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub app_hotkeys: BTreeMap<String, String>,
    /// Version whose patch notes the user has dismissed; empty on pre-feature installs.
    pub patch_notes_seen_version: String,
    /// Sequential clipboard paste stack (bounded text items, oldest first).
    pub paste_stack: Vec<String>,
    /// `Some(true)` once the welcome/onboarding screen has been dismissed, `Some(false)` on a
    /// fresh install that has not dismissed it yet, and `None` on legacy installs that predate
    /// onboarding (migrated to `Some(true)` silently).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onboarding_complete: Option<bool>,
    /// Highest onboarding tour version dismissed by the user.
    #[serde(default)]
    pub onboarding_version: u32,
    /// Last size and position of the standalone Settings window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings_window_placement: Option<SavedWindowPlacement>,
    /// Preferred emoji skin tone (0 = default yellow, 1..5 = Fitzpatrick tones).
    #[serde(default)]
    pub emoji_skin_tone: u8,
    /// Preferred emoji category filter index (0 = all categories).
    #[serde(default)]
    pub emoji_category: u8,
    /// Custom root keywords for first-class views, keyed by `Scope::key()`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub view_keywords: BTreeMap<String, String>,
    /// User overrides for plugin view-command keywords, keyed by `<plugin_id>:<command_id>`.
    #[serde(default)]
    pub plugin_keywords: BTreeMap<String, String>,
    /// Plugin IDs hidden from search, Tools & Views, indexing, and hotkeys.
    #[serde(default)]
    pub disabled_plugins: Vec<String>,
    /// Global shortcut overrides for plugin commands, keyed by `<plugin_id>:<command_id>`.
    /// A present empty value explicitly clears a manifest `default_hotkey`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub plugin_hotkeys: BTreeMap<String, String>,
    /// Global shortcut overrides for built-in Tools & Views, keyed by scope key.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tool_hotkeys: BTreeMap<String, String>,
}

impl LocalPrefs {
    pub fn is_pinned(&self, id: &str) -> bool {
        self.pinned.iter().any(|p| p == id)
    }

    pub fn is_hidden(&self, id: &str) -> bool {
        self.hidden.iter().any(|h| h == id)
    }

    pub fn alias_for(&self, id: &str) -> Option<&str> {
        self.aliases.get(id).map(String::as_str)
    }

    /// Assign or clear an alias for `id`. Normalised to trimmed lowercase.
    /// Ensures one alias maps to at most one item ID.
    pub fn set_alias(&mut self, id: &str, raw_alias: &str) -> Option<String> {
        let normalized = raw_alias
            .trim()
            .to_ascii_lowercase()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join("");
        if normalized.is_empty() {
            self.aliases.remove(id);
            return None;
        }
        self.aliases.retain(|_, v| v != &normalized);
        self.aliases.insert(id.to_owned(), normalized.clone());
        Some(normalized)
    }

    /// Toggle a pin. Returns the new pinned state.
    pub fn toggle_pin(&mut self, id: &str) -> bool {
        if let Some(pos) = self.pinned.iter().position(|p| p == id) {
            self.pinned.remove(pos);
            false
        } else {
            self.pinned.push(id.to_owned());
            true
        }
    }

    /// Toggle hidden. Returns the new hidden state.
    pub fn toggle_hidden(&mut self, id: &str) -> bool {
        if let Some(pos) = self.hidden.iter().position(|h| h == id) {
            self.hidden.remove(pos);
            false
        } else {
            self.hidden.push(id.to_owned());
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_keyword_routing_is_root_only_and_word_bounded() {
        use crate::model::{
            RootFilter, Scope, VIEW_KEYWORDS, clean_view_keyword, exact_view_keyword,
            route_root_filter, route_view_prefix, view_keyword_conflict, view_keyword_for,
        };
        let none = BTreeMap::new();

        assert_eq!(
            route_view_prefix("sys lock", &none),
            Some((Scope::System, "lock"))
        );
        assert_eq!(route_view_prefix("sys ", &none), Some((Scope::System, "")));
        assert_eq!(
            route_view_prefix("  Clipboard  cargo ", &none),
            Some((Scope::Clipboard, "cargo "))
        );
        assert_eq!(
            route_view_prefix("Sys lock", &none),
            Some((Scope::System, "lock"))
        );
        assert_eq!(route_view_prefix("sys", &none), None);
        assert_eq!(route_view_prefix("systematic", &none), None);
        assert_eq!(route_view_prefix("winrar", &none), None);
        assert_eq!(route_view_prefix("emma", &none), None);
        assert_eq!(exact_view_keyword(" notes ", &none), Some(Scope::Notes));
        assert_eq!(exact_view_keyword("note", &none), Some(Scope::Notes));
        assert_eq!(exact_view_keyword("note ", &none), Some(Scope::Notes));
        assert_eq!(exact_view_keyword("winrar", &none), None);
        assert_eq!(
            route_view_prefix("app edge", &none),
            Some((Scope::Applications, "edge"))
        );
        assert_eq!(
            route_view_prefix("apps code", &none),
            Some((Scope::Applications, "code"))
        );
        assert_eq!(
            route_view_prefix("emojis rocket", &none),
            Some((Scope::Emoji, "rocket"))
        );
        assert_eq!(exact_view_keyword("emojis", &none), Some(Scope::Emoji));
        assert_eq!(route_view_prefix("apple", &none), None);
        assert_eq!(exact_view_keyword("app", &none), Some(Scope::Applications));
        assert_eq!(route_view_prefix("f ", &none), Some((Scope::Files, "")));
        assert_eq!(
            route_view_prefix("f report", &none),
            Some((Scope::Files, "report"))
        );
        assert_eq!(exact_view_keyword("f", &none), Some(Scope::Files));
        for keyword in ["app", "cb", "f", "win", "note", "em", "sys", "cmd"] {
            assert!(
                VIEW_KEYWORDS.iter().any(|&(k, _)| k == keyword),
                "primary keyword {keyword} missing"
            );
        }
        assert_eq!(route_root_filter("snip "), Some((RootFilter::Snippets, "")));
        assert_eq!(
            route_root_filter("snippets tea"),
            Some((RootFilter::Snippets, "tea"))
        );
        assert_eq!(route_root_filter("snippy"), None);

        let mut custom = BTreeMap::new();
        custom.insert(Scope::System.key().to_owned(), "s".to_owned());
        assert_eq!(
            route_view_prefix("s brightness", &custom),
            Some((Scope::System, "brightness"))
        );
        assert_eq!(route_view_prefix("sys brightness", &custom), None);
        assert_eq!(
            route_view_prefix("system brightness", &custom),
            Some((Scope::System, "brightness"))
        );
        assert_eq!(view_keyword_for(Scope::System, &custom), "s");
        assert_eq!(
            view_keyword_conflict(Scope::Commands, "s", &custom),
            Some(Scope::System)
        );
        assert_eq!(
            view_keyword_conflict(Scope::Commands, "system", &custom),
            Some(Scope::System)
        );
        assert_eq!(
            view_keyword_conflict(Scope::Commands, "cmds", &custom),
            None
        );
        assert!(clean_view_keyword("My View").is_err());
        assert!(clean_view_keyword("snip").is_err());
        assert!(clean_view_keyword("gen").is_err());
        assert!(clean_view_keyword("generators").is_err());
        assert_eq!(clean_view_keyword(" Cmds ").unwrap(), "cmds");
    }

    #[test]
    fn scope_cycles_both_ways() {
        assert_eq!(Scope::All.next(), Scope::Applications);
        assert_eq!(Scope::Applications.next(), Scope::Windows);
        assert_eq!(Scope::Windows.next(), Scope::Clipboard);
        assert_eq!(Scope::Clipboard.next(), Scope::System);
        assert_eq!(Scope::System.next(), Scope::Commands);
        assert_eq!(Scope::Commands.next(), Scope::Emoji);
        assert_eq!(Scope::Emoji.next(), Scope::Notes);
        assert_eq!(Scope::Notes.next(), Scope::Files);
        assert_eq!(Scope::Files.next(), Scope::All);
        assert_eq!(Scope::All.previous(), Scope::Files);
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
        assert_eq!(
            short.chars().count(),
            25,
            "24 chars plus ellipsis: {short:?}"
        );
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
        let files = ClipEntry::from_files(
            "clip:5".into(),
            vec![r"C:\very-long-file-name.txt".into(), r"C:\b.txt".into()],
            10,
        );
        assert_eq!(files.preview(1, 10), "C:\\very-lo…\n…");
    }

    #[test]
    fn text_classification_detects_urls_colours_and_plain_text() {
        assert_eq!(
            ClipEntry::from_text("a".into(), "#7c88ff".into(), 1).kind,
            ClipKind::Color
        );
        assert_eq!(
            ClipEntry::from_text("b".into(), "rgb(124, 136, 255)".into(), 1).kind,
            ClipKind::Color
        );
        assert_eq!(
            ClipEntry::from_text("c".into(), "https://example.com/a".into(), 1).kind,
            ClipKind::Url
        );
        assert_eq!(
            ClipEntry::from_text("d".into(), "hello world".into(), 1).kind,
            ClipKind::Text
        );
        assert_eq!(
            ClipEntry::from_text("e".into(), "yellow green".into(), 1).kind,
            ClipKind::Color
        );
        assert_eq!(
            ClipEntry::from_text("f".into(), "notacolor".into(), 1).kind,
            ClipKind::Text
        );
        assert_eq!(
            crate::eval::color::parse_hex_color("#fff"),
            Some([255, 255, 255, 255])
        );
        assert_eq!(
            crate::eval::color::parse_hex_color("#102030"),
            Some([16, 32, 48, 255])
        );
        assert_eq!(crate::eval::color::parse_hex_color("#nope"), None);
        assert_eq!(
            crate::eval::color::parse_rgb_literal("rgba(1, 2, 3, 0.5)"),
            Some([1, 2, 3, 128])
        );
    }

    #[test]
    fn clipboard_split_metadata_helpers() {
        let image = ClipEntry::from_image("i".into(), "img.png".into(), 738, 620, 100);
        assert_eq!(image.row_title(84), "Image 738×620");
        let text = ClipEntry::from_text("t".into(), "hello world".into(), 100);
        assert_eq!(text.row_title(5), "hello…");
        assert_eq!(format_short_age(0), "now");
        assert_eq!(format_short_age(59), "now");
        assert_eq!(format_short_age(60), "1m");
        assert_eq!(format_short_age(3_600), "1h");
        assert_eq!(format_short_age(86_400), "1d");
        assert_eq!(format_short_age(7 * 86_400), "1w");
        assert_eq!(format_short_age(30 * 86_400), "1mo");
        assert_eq!(format_short_age(365 * 86_400), "1y");
        assert_eq!(text.short_age(100 + 5 * 60), "5m");
        assert_eq!(format_count(0), "0");
        assert_eq!(format_count(999), "999");
        assert_eq!(format_count(1_000), "1,000");
        assert_eq!(format_count(1_234_567), "1,234,567");
        let sourced = text.with_source_app(Some("Zen Browser".into()));
        assert_eq!(
            sourced.preview_header(100 + 3600),
            "TEXT · 1h ago · Zen Browser"
        );
    }

    #[test]
    fn code_detection_distinguishes_code_and_markdown_from_prose() {
        assert!(looks_like_code("fn main() {\n    println!(\"hi\");\n}"));
        assert!(looks_like_code("# Title\n\n- one\n- two"));
        assert!(looks_like_code("{\n  \"name\": \"rune\"\n}"));
        assert!(looks_like_code("key = value\nother = second"));
        assert!(!looks_like_code(
            "The quick brown fox jumps over the lazy dog.\nPack my box with five dozen liquor jugs."
        ));
        assert!(!looks_like_code("git rebase -i HEAD~3"));
        assert!(!looks_like_code("https://github.com/anomalyco/rune"));
    }

    #[test]
    fn prefs_toggle_and_report_state() {
        let mut prefs = LocalPrefs::default();
        assert!(prefs.toggle_pin("app:a"));
        assert!(prefs.is_pinned("app:a"));
        assert!(!prefs.toggle_pin("app:a"));
        assert!(!prefs.is_pinned("app:a"));
        assert!(prefs.toggle_hidden("app:b"));
        assert!(prefs.is_hidden("app:b"));
        assert!(!prefs.toggle_hidden("app:b"));
    }

    #[test]
    fn destructive_actions_and_maintenance_classification() {
        assert!(Action::Builtin(BuiltinAction::Quit).destructive());
        assert!(BuiltinAction::Quit.maintenance());
        assert!(!BuiltinAction::ToggleClipboard.maintenance());
        assert_eq!(
            Action::FocusWindow {
                hwnd: 1,
                pid: 2,
                title: "x".into()
            }
            .primary_verb(),
            "Switch"
        );
    }

    #[test]
    fn file_entry_ids_ignore_windows_separator_style() {
        #[cfg(windows)]
        {
            let forward = FileEntry::from_path(PathBuf::from(r"C:/Temp/Notes/report.pdf"));
            let native = FileEntry::from_path(PathBuf::from(r"C:\Temp\Notes\report.pdf"));
            assert_eq!(forward.id(), native.id());
            assert_eq!(forward.id(), r"file:C:\Temp\Notes\report.pdf");
            assert_eq!(forward.search, native.search);
        }
        let entry = FileEntry::from_path(PathBuf::from("note.txt"));
        assert_eq!(entry.id(), "file:note.txt");
        assert_eq!(entry.name, "note.txt");
    }
}
