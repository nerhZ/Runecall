use super::*;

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
    Files,
}

impl Scope {
    #[cfg(test)]
    pub const ALL: [Scope; 8] = [
        Scope::All,
        Scope::Applications,
        Scope::Windows,
        Scope::Clipboard,
        Scope::System,
        Scope::Commands,
        Scope::Emoji,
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
            Scope::Files => 7,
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
            7 => Scope::Files,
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
pub const TOOL_HOTKEY_SCOPES: [Scope; 5] = [
    Scope::Files,
    Scope::Windows,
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
pub const VIEW_SCOPES: [Scope; 7] = [
    Scope::Clipboard,
    Scope::Files,
    Scope::Windows,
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
    ("em", Scope::Emoji),
    ("emoji", Scope::Emoji),
    ("emojis", Scope::Emoji),
    ("emoticon", Scope::Emoji),
    ("emoticons", Scope::Emoji),
    ("sys", Scope::System),
    ("system", Scope::System),
    ("cmd", Scope::Commands),
    ("commands", Scope::Commands),
];

pub(super) const RESERVED_ROOT_KEYWORDS: [&str; 10] = [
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
