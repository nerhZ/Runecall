pub mod artwork;
pub mod discovery;
pub mod host;
pub mod http;
pub mod marketplace;
pub mod oauth;
pub mod permissions;
pub mod store;
pub mod ui_state;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use runecall_plugin_proto::manifest::{CommandMode, CommandSpec, PluginManifest};
use runecall_plugin_proto::rpc::{
    ActionInvokedParams, CommandIndexSyncParams, CommandNoViewParams, CommandOpenParams,
    CommandOutcome, FormSubmittedParams, IndexEntry, LoadMoreParams, NavPoppedParams,
    SearchChangedParams, SelectionChangedParams,
};
use runecall_plugin_proto::ui::RenderFrame;

/// Placeholder returned for stored secret preferences instead of plaintext.
pub const SECRET_PREF_MASK: &str = "********";

#[derive(Clone, Debug, PartialEq)]
pub struct DiscoveredPlugin {
    pub manifest: PluginManifest,
    pub plugin_dir: PathBuf,
    pub executable_path: PathBuf,
    pub is_dev: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginIssue {
    pub path: PathBuf,
    pub plugin_id: Option<String>,
    pub message: String,
}

fn valid_plugin_keyword(raw: &str) -> Option<&str> {
    if raw.is_empty() || raw.len() > 16 || raw.starts_with('-') || raw.ends_with('-') {
        return None;
    }
    if !raw
        .bytes()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return None;
    }
    Some(raw)
}

/// Effective root keyword for a view-mode plugin command.
pub fn effective_plugin_keyword(
    plugin_id: &str,
    command: &CommandSpec,
    view_keywords: &BTreeMap<String, String>,
    plugin_keywords: &BTreeMap<String, String>,
) -> Option<String> {
    if command.mode != CommandMode::View {
        return None;
    }
    let key = format!("{plugin_id}:{}", command.id);
    let raw = match plugin_keywords.get(&key) {
        Some(value) => value.as_str(),
        None => command.keyword.as_deref()?,
    };
    if raw.is_empty() {
        return None;
    }
    let keyword = valid_plugin_keyword(raw)?;
    if crate::model::view_keyword_reserved_for_plugin(keyword, view_keywords) {
        return None;
    }
    Some(keyword.to_owned())
}

/// Effective global summon shortcut for a plugin command.
pub fn effective_plugin_hotkey(
    plugin_id: &str,
    command: &CommandSpec,
    overrides: &BTreeMap<String, String>,
) -> Option<String> {
    let key = format!("{plugin_id}:{}", command.id);
    if let Some(raw) = overrides.get(&key) {
        let trimmed = raw.trim();
        return (!trimmed.is_empty()).then(|| trimmed.to_owned());
    }
    command
        .default_hotkey
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// True when an installed plugin identifier is a safe lowercase slug.
pub fn valid_plugin_id(plugin_id: &str) -> bool {
    let bytes = plugin_id.as_bytes();
    if !(2..=64).contains(&bytes.len()) {
        return false;
    }
    if bytes.first() == Some(&b'-') || bytes.last() == Some(&b'-') {
        return false;
    }
    bytes
        .iter()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
}

/// Stable entry-hotkey ID for a plugin command.
pub fn plugin_entry_id(plugin_id: &str, command_id: &str) -> String {
    format!("plugin:{plugin_id}:{command_id}")
}

/// Stable entry-hotkey ID for a built-in Tool/View scope.
pub fn view_entry_id(scope: crate::model::Scope) -> String {
    format!("view:{}", scope.key())
}

/// True when a plugin ID is not present in the persisted disabled list.
pub fn plugin_enabled(plugin_id: &str, disabled_plugins: &[String]) -> bool {
    !disabled_plugins.iter().any(|id| id == plugin_id)
}

/// Validate and normalize a Settings keyword edit for a plugin view command.
/// Returns `Ok(None)` for an explicit clear, or the normalized keyword.
pub fn validate_plugin_keyword_edit(
    plugin_id: &str,
    command_id: &str,
    raw: &str,
    plugins: &[DiscoveredPlugin],
    view_keywords: &BTreeMap<String, String>,
    plugin_keywords: &BTreeMap<String, String>,
) -> Result<Option<String>, String> {
    let keyword = raw.trim().to_ascii_lowercase();
    if keyword.is_empty() {
        return Ok(None);
    }
    if valid_plugin_keyword(&keyword).is_none() {
        return Err(
            "Use 1 to 16 lowercase letters, digits, or hyphens, without leading or trailing hyphens"
                .to_owned(),
        );
    }
    if crate::model::view_keyword_reserved_for_plugin(&keyword, view_keywords) {
        return Err(format!("`{keyword}` is reserved by a built-in view"));
    }
    for plugin in plugins {
        for command in &plugin.manifest.commands {
            if plugin.manifest.id == plugin_id && command.id == command_id {
                continue;
            }
            let Some(existing) = effective_plugin_keyword(
                &plugin.manifest.id,
                command,
                view_keywords,
                plugin_keywords,
            ) else {
                continue;
            };
            if existing.eq_ignore_ascii_case(&keyword) {
                return Err(format!("`{keyword}` is already used by {}", command.title));
            }
        }
    }
    Ok(Some(keyword))
}

/// Match `<plugin keyword><whitespace><rest>` for the first view-mode command in plugin order.
pub fn route_plugin_prefix<'a>(
    text: &'a str,
    plugins: &'a [DiscoveredPlugin],
    view_keywords: &BTreeMap<String, String>,
    plugin_keywords: &BTreeMap<String, String>,
) -> Option<(&'a DiscoveredPlugin, &'a CommandSpec, &'a str)> {
    let trimmed = text.trim_start();
    for plugin in plugins {
        for command in &plugin.manifest.commands {
            let Some(keyword) = effective_plugin_keyword(
                &plugin.manifest.id,
                command,
                view_keywords,
                plugin_keywords,
            ) else {
                continue;
            };
            if trimmed.len() < keyword.len() || !trimmed.is_char_boundary(keyword.len()) {
                continue;
            }
            if !trimmed[..keyword.len()].eq_ignore_ascii_case(&keyword) {
                continue;
            }
            let rest = &trimmed[keyword.len()..];
            if rest.chars().next().is_some_and(char::is_whitespace) {
                return Some((plugin, command, rest.trim_start()));
            }
        }
    }
    None
}

/// Match an exact bare plugin keyword (trimmed, case-insensitive) for the first view-mode
/// command in plugin order. Returns `(plugin, command, effective_keyword)`.
pub fn exact_plugin_keyword<'a>(
    raw: &str,
    plugins: &'a [DiscoveredPlugin],
    view_keywords: &BTreeMap<String, String>,
    plugin_keywords: &BTreeMap<String, String>,
) -> Option<(&'a DiscoveredPlugin, &'a CommandSpec, String)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return None;
    }
    for plugin in plugins {
        for command in &plugin.manifest.commands {
            let Some(keyword) = effective_plugin_keyword(
                &plugin.manifest.id,
                command,
                view_keywords,
                plugin_keywords,
            ) else {
                continue;
            };
            if trimmed.eq_ignore_ascii_case(&keyword) {
                return Some((plugin, command, keyword));
            }
        }
    }
    None
}

/// Join a slash-normalized relative path onto `base` component-by-component so Windows
/// `\\?\` verbatim prefixes never receive literal `/` separators.
pub(crate) fn join_relative_normalized(base: &Path, relative: &str) -> PathBuf {
    let mut out = base.to_path_buf();
    for segment in relative.split(['/', '\\']) {
        if !segment.is_empty() && segment != "." {
            out.push(segment);
        }
    }
    out
}

/// Strip the Windows `\\?\` verbatim prefix for display/spawn paths after canonicalization.
pub(crate) fn clean_display_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        crate::platform::windows::shortcut::strip_extended_prefix(path)
    }
    #[cfg(not(windows))]
    {
        path.to_path_buf()
    }
}

/// Resolve standard plugin filesystem permission variables (`$HOME`, `$STEAM_DIR`, etc.).
pub fn default_fs_vars(plugin_dir: Option<&Path>) -> HashMap<String, PathBuf> {
    let mut vars = HashMap::new();
    if let Some(dir) = plugin_dir {
        vars.insert("PLUGIN_DIR".to_owned(), dir.to_path_buf());
    }
    for key in [
        "HOME",
        "USERPROFILE",
        "LOCALAPPDATA",
        "APPDATA",
        "STEAM_DIR",
    ] {
        if let Some(value) = std::env::var_os(key) {
            vars.insert(key.to_owned(), PathBuf::from(value));
        }
    }
    if !vars.contains_key("HOME")
        && let Some(profile) = vars.get("USERPROFILE").cloned()
    {
        vars.insert("HOME".to_owned(), profile);
    }
    if !vars.contains_key("STEAM_DIR") {
        #[cfg(windows)]
        {
            if let Ok(Some(path)) =
                crate::platform::read_registry_value(r"HKCU\Software\Valve\Steam", "SteamPath")
                && !path.trim().is_empty()
            {
                vars.insert("STEAM_DIR".to_owned(), PathBuf::from(path));
            } else {
                let fallback = PathBuf::from(r"C:\Program Files (x86)\Steam");
                if fallback.exists() {
                    vars.insert("STEAM_DIR".to_owned(), fallback);
                }
            }
        }
        #[cfg(target_os = "linux")]
        {
            if let Some(home) = vars.get("HOME").cloned() {
                let local_share = home.join(".local/share/Steam");
                let dot_steam = home.join(".steam/steam");
                if local_share.exists() {
                    vars.insert("STEAM_DIR".to_owned(), local_share);
                } else if dot_steam.exists() {
                    vars.insert("STEAM_DIR".to_owned(), dot_steam);
                }
            }
        }
    }
    vars
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PluginPaths {
    pub plugins_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub secrets_dir: PathBuf,
    pub index_dir: PathBuf,
    pub prefs_dir: PathBuf,
}

impl PluginPaths {
    #[allow(dead_code)]
    pub fn from_app_paths(paths: &crate::config::AppPaths) -> Self {
        Self {
            plugins_dir: paths.plugins_dir.clone(),
            cache_dir: paths.plugin_cache_dir.clone(),
            secrets_dir: paths.plugin_secrets_dir.clone(),
            index_dir: paths.plugin_index_dir.clone(),
            prefs_dir: paths.plugin_prefs_dir.clone(),
        }
    }

    pub fn from_state_paths(paths: &crate::app::StatePaths) -> Self {
        Self {
            plugins_dir: paths.plugins_dir.clone().unwrap_or_default(),
            cache_dir: paths.plugin_cache_dir.clone().unwrap_or_default(),
            secrets_dir: paths.plugin_secrets_dir.clone().unwrap_or_default(),
            index_dir: paths.plugin_index_dir.clone().unwrap_or_default(),
            prefs_dir: paths.plugin_prefs_dir.clone().unwrap_or_default(),
        }
    }
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq)]
pub enum PluginHostRequest {
    Reload,
    RestartPlugin {
        plugin_id: String,
    },
    StopPlugin {
        plugin_id: String,
    },
    CommandOpen {
        plugin_id: String,
        session_id: u64,
        generation: u64,
        params: CommandOpenParams,
    },
    CommandNoView {
        plugin_id: String,
        params: CommandNoViewParams,
    },
    CommandIndexSync {
        plugin_id: String,
        params: CommandIndexSyncParams,
    },
    EventSearchChanged {
        plugin_id: String,
        session_id: u64,
        generation: u64,
        debounce: bool,
        params: SearchChangedParams,
    },
    EventLoadMore {
        plugin_id: String,
        session_id: u64,
        generation: u64,
        params: LoadMoreParams,
    },
    EventSelectionChanged {
        plugin_id: String,
        session_id: u64,
        generation: u64,
        params: SelectionChangedParams,
    },
    EventActionInvoked {
        plugin_id: String,
        session_id: u64,
        generation: u64,
        params: ActionInvokedParams,
    },
    EventFormSubmitted {
        plugin_id: String,
        session_id: u64,
        generation: u64,
        params: FormSubmittedParams,
    },
    EventNavPopped {
        plugin_id: String,
        session_id: u64,
        generation: u64,
        params: NavPoppedParams,
    },
    ReapIdle,
    ShutdownAll,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PluginHostEvent {
    Frame {
        plugin_id: String,
        command_id: String,
        session_id: Option<u64>,
        generation: u64,
        frame: Box<RenderFrame>,
    },
    NoViewOutcome {
        plugin_id: String,
        command_id: String,
        outcome: CommandOutcome,
    },
    IndexReplaced {
        plugin_id: String,
        entries: Vec<IndexEntry>,
    },
    Error {
        plugin_id: String,
        session_id: Option<u64>,
        generation: u64,
        message: String,
    },
}

#[cfg(test)]
mod keyword_tests {
    use super::*;
    use runecall_plugin_proto::manifest::{ExecutableSpec, PermissionsSpec, PluginManifest};
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    fn command(id: &str, keyword: Option<&str>, mode: CommandMode) -> CommandSpec {
        CommandSpec {
            id: id.into(),
            title: format!("Command {id}"),
            subtitle: None,
            mode,
            keyword: keyword.map(str::to_owned),
            keywords: Vec::new(),
            placeholder: None,
            icon: None,
            default_hotkey: None,
        }
    }

    fn plugin(id: &str, commands: Vec<CommandSpec>) -> DiscoveredPlugin {
        DiscoveredPlugin {
            manifest: PluginManifest {
                id: id.into(),
                name: format!("Plugin {id}"),
                version: "0.1.0".into(),
                protocol: runecall_plugin_proto::PROTOCOL_VERSION,
                description: "test".into(),
                author: "test".into(),
                homepage: None,
                icon: None,
                executable: ExecutableSpec::Single("plugin.exe".into()),
                commands,
                preferences: Vec::new(),
                permissions: PermissionsSpec::default(),
            },
            plugin_dir: PathBuf::from(format!("C:/plugins/{id}")),
            executable_path: PathBuf::from(format!("C:/plugins/{id}/plugin.exe")),
            is_dev: false,
        }
    }

    #[test]
    fn effective_keyword_honors_defaults_overrides_and_disable() {
        let none = BTreeMap::new();
        let search = command("search", Some("sp"), CommandMode::View);
        assert_eq!(
            effective_plugin_keyword("music", &search, &none, &none).as_deref(),
            Some("sp")
        );
        assert_eq!(
            effective_plugin_keyword(
                "music",
                &command("sync", Some("sync"), CommandMode::NoView),
                &none,
                &none
            ),
            None
        );
        assert_eq!(
            effective_plugin_keyword(
                "music",
                &command("index", None, CommandMode::Index),
                &none,
                &none
            ),
            None
        );

        let mut overrides = BTreeMap::new();
        overrides.insert("music:search".to_owned(), "ste".to_owned());
        assert_eq!(
            effective_plugin_keyword("music", &search, &none, &overrides).as_deref(),
            Some("ste")
        );
        overrides.insert("music:search".to_owned(), String::new());
        assert_eq!(
            effective_plugin_keyword("music", &search, &none, &overrides),
            None,
            "empty override disables the default keyword"
        );
        for invalid in ["SP", "sp-", "-sp", "this-keyword-is-too-long", "s p"] {
            overrides.insert("music:search".to_owned(), invalid.to_owned());
            assert_eq!(
                effective_plugin_keyword("music", &search, &none, &overrides),
                None,
                "invalid override {invalid:?} must be rejected"
            );
        }
    }

    #[test]
    fn effective_keyword_rejects_builtin_custom_and_reserved_collisions() {
        let none = BTreeMap::new();
        for keyword in ["cb", "f", "sys", "settings", "snip", "web", "g"] {
            let command = command("search", Some(keyword), CommandMode::View);
            assert_eq!(
                effective_plugin_keyword("music", &command, &none, &none),
                None,
                "keyword {keyword:?} collides with a view or reserved keyword"
            );
        }
        let custom = BTreeMap::from([("system".to_owned(), "s".to_owned())]);
        let custom_command = command("search", Some("s"), CommandMode::View);
        assert_eq!(
            effective_plugin_keyword("music", &custom_command, &custom, &none),
            None,
            "custom view keyword must win"
        );
        let mut overrides = BTreeMap::new();
        overrides.insert("music:search".to_owned(), "snip".to_owned());
        assert_eq!(
            effective_plugin_keyword(
                "music",
                &command("search", Some("sp"), CommandMode::View),
                &none,
                &overrides
            ),
            None
        );
    }

    #[test]
    fn route_plugin_prefix_matches_view_commands_in_plugin_order() {
        let none = BTreeMap::new();
        let first = plugin(
            "first",
            vec![
                command("search", Some("sp"), CommandMode::View),
                command("refresh", Some("pv"), CommandMode::NoView),
            ],
        );
        let second = plugin(
            "second",
            vec![command("search", Some("sp"), CommandMode::View)],
        );
        let plugins = vec![first, second];

        let (found_plugin, found_command, rest) =
            route_plugin_prefix("sp daft punk", &plugins, &none, &none).unwrap();
        assert_eq!(found_plugin.manifest.id, "first");
        assert_eq!(found_command.id, "search");
        assert_eq!(rest, "daft punk");

        let (found_plugin, _, rest) =
            route_plugin_prefix("  SP   daftpunk ", &plugins, &none, &none).unwrap();
        assert_eq!(found_plugin.manifest.id, "first");
        assert_eq!(rest, "daftpunk ");

        let (_, _, rest) = route_plugin_prefix("sp ", &plugins, &none, &none).unwrap();
        assert_eq!(rest, "");
        assert!(route_plugin_prefix("sp", &plugins, &none, &none).is_none());
        assert!(route_plugin_prefix("spring", &plugins, &none, &none).is_none());
        assert!(
            route_plugin_prefix("pv daft", &plugins, &none, &none).is_none(),
            "no-view commands must not auto-enter the plugin view"
        );

        let mut overrides = BTreeMap::new();
        overrides.insert("first:search".to_owned(), "st".to_owned());
        let (fallback_plugin, _, rest) =
            route_plugin_prefix("sp daft", &plugins, &none, &overrides).unwrap();
        assert_eq!(
            fallback_plugin.manifest.id, "second",
            "renaming the first plugin keyword lets the next matching plugin win"
        );
        assert_eq!(rest, "daft");
        let (first_plugin, _, rest) =
            route_plugin_prefix("st daft", &plugins, &none, &overrides).unwrap();
        assert_eq!(first_plugin.manifest.id, "first");
        assert_eq!(rest, "daft");
        overrides.insert("first:search".to_owned(), String::new());
        assert!(route_plugin_prefix("st daft", &plugins, &none, &overrides).is_none());
        assert_eq!(
            route_plugin_prefix("sp daft", &plugins, &none, &overrides)
                .unwrap()
                .0
                .manifest
                .id,
            "second"
        );

        let colliding_plugin = plugin(
            "bad",
            vec![command("search", Some("cb"), CommandMode::View)],
        );
        let colliding = vec![colliding_plugin];
        assert!(route_plugin_prefix("cb music", &colliding, &none, &none).is_none());
    }

    #[test]
    fn exact_plugin_keyword_matches_bare_view_commands_with_overrides() {
        let none = BTreeMap::new();
        let plugins = vec![plugin(
            "steam",
            vec![
                command("library", Some("ste"), CommandMode::View),
                command("open-steam", Some("os"), CommandMode::NoView),
                command("sync-library", None, CommandMode::Index),
            ],
        )];

        let (found_plugin, found_command, keyword) =
            exact_plugin_keyword("  STE ", &plugins, &none, &none).unwrap();
        assert_eq!(found_plugin.manifest.id, "steam");
        assert_eq!(found_command.id, "library");
        assert_eq!(keyword, "ste");

        assert!(exact_plugin_keyword("ste foo", &plugins, &none, &none).is_none());
        assert!(exact_plugin_keyword("", &plugins, &none, &none).is_none());
        assert!(exact_plugin_keyword("   ", &plugins, &none, &none).is_none());
        assert!(exact_plugin_keyword("os", &plugins, &none, &none).is_none());

        let mut overrides = BTreeMap::new();
        overrides.insert("steam:library".to_owned(), "gm".to_owned());
        assert!(exact_plugin_keyword("ste", &plugins, &none, &overrides).is_none());
        let (_, _, keyword) = exact_plugin_keyword("gm", &plugins, &none, &overrides).unwrap();
        assert_eq!(keyword, "gm");

        overrides.insert("steam:library".to_owned(), String::new());
        assert!(exact_plugin_keyword("gm", &plugins, &none, &overrides).is_none());
        assert!(exact_plugin_keyword("ste", &plugins, &none, &overrides).is_none());

        let colliding = vec![plugin(
            "bad",
            vec![command("search", Some("cb"), CommandMode::View)],
        )];
        assert!(exact_plugin_keyword("cb", &colliding, &none, &none).is_none());

        let custom_view = BTreeMap::from([("system".to_owned(), "ste".to_owned())]);
        assert!(exact_plugin_keyword("ste", &plugins, &custom_view, &none).is_none());
    }

    #[test]
    fn effective_plugin_hotkey_honors_default_override_and_clear() {
        let mut cmd = command("search", Some("sp"), CommandMode::View);
        cmd.default_hotkey = Some("Alt+S".into());
        let none = BTreeMap::new();
        assert_eq!(
            effective_plugin_hotkey("spotify", &cmd, &none).as_deref(),
            Some("Alt+S")
        );

        let mut overrides = BTreeMap::new();
        overrides.insert("spotify:search".to_owned(), " Ctrl+Shift+S ".to_owned());
        assert_eq!(
            effective_plugin_hotkey("spotify", &cmd, &overrides).as_deref(),
            Some("Ctrl+Shift+S")
        );

        overrides.insert("spotify:search".to_owned(), String::new());
        assert_eq!(
            effective_plugin_hotkey("spotify", &cmd, &overrides),
            None,
            "an explicit empty override clears a manifest default"
        );
        overrides.insert("spotify:search".to_owned(), "   ".into());
        assert_eq!(effective_plugin_hotkey("spotify", &cmd, &overrides), None);

        cmd.default_hotkey = Some("   ".into());
        assert_eq!(effective_plugin_hotkey("spotify", &cmd, &none), None);
    }
}
