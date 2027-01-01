use crate::plugins::*;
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
            keep_loaded: false,
            launch_on_startup: false,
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

#[test]
fn primary_shortcuts_follow_manifest_order_with_distinct_command_owners() {
    let mut toggle = command("toggle", None, CommandMode::NoView);
    toggle.default_hotkey = Some("Alt+P".into());
    let mut search = command("search", Some("sp"), CommandMode::View);
    search.default_hotkey = Some("Alt+S".into());
    let connect = command("connect", Some("con"), CommandMode::View);
    let discovered = plugin("demo", vec![toggle, search, connect]);
    let none = BTreeMap::new();

    let shortcuts = primary_plugin_shortcuts(&discovered, &none, &none, &none);
    assert_eq!(
        shortcuts.keyword,
        Some(("search".to_owned(), "sp".to_owned())),
        "the first view keyword wins even when an earlier command has a hotkey"
    );
    assert_eq!(
        shortcuts.hotkey,
        Some(("toggle".to_owned(), "Alt+P".to_owned())),
        "the first hotkey of any mode wins independently of the keyword owner"
    );
}

#[test]
fn primary_shortcuts_use_overrides_and_skip_cleared_or_invalid_values() {
    let mut toggle = command("toggle", None, CommandMode::NoView);
    toggle.default_hotkey = Some("Alt+P".into());
    let mut search = command("search", Some("sp"), CommandMode::View);
    search.default_hotkey = Some("Alt+S".into());
    let mut connect = command("connect", Some("con"), CommandMode::View);
    connect.default_hotkey = Some("Ctrl+Shift+C".into());
    let discovered = plugin("demo", vec![toggle, search, connect]);
    let none = BTreeMap::new();
    let mut keywords = BTreeMap::new();
    let mut hotkeys = BTreeMap::new();
    keywords.insert("demo:search".to_owned(), "music".to_owned());
    hotkeys.insert("demo:toggle".to_owned(), "Ctrl+Alt+P".to_owned());

    let overridden = primary_plugin_shortcuts(&discovered, &none, &keywords, &hotkeys);
    assert_eq!(
        overridden.keyword,
        Some(("search".to_owned(), "music".to_owned()))
    );
    assert_eq!(
        overridden.hotkey,
        Some(("toggle".to_owned(), "Ctrl+Alt+P".to_owned()))
    );

    keywords.insert("demo:search".to_owned(), String::new());
    hotkeys.insert("demo:toggle".to_owned(), String::new());
    let skipped = primary_plugin_shortcuts(&discovered, &none, &keywords, &hotkeys);
    assert_eq!(
        skipped.keyword,
        Some(("connect".to_owned(), "con".to_owned())),
        "an empty keyword override skips to the next view command"
    );
    assert_eq!(
        skipped.hotkey,
        Some(("search".to_owned(), "Alt+S".to_owned())),
        "an empty hotkey override skips to the next command"
    );

    keywords.insert("demo:connect".to_owned(), "NOT VALID".to_owned());
    hotkeys.insert("demo:search".to_owned(), String::new());
    hotkeys.insert("demo:connect".to_owned(), String::new());
    let cleared = primary_plugin_shortcuts(&discovered, &none, &keywords, &hotkeys);
    assert_eq!(cleared.keyword, None, "invalid overrides do not fall back");
    assert_eq!(cleared.hotkey, None);

    assert_eq!(
        primary_plugin_shortcuts(&plugin("empty", Vec::new()), &none, &none, &none),
        PrimaryPluginShortcuts::default()
    );
    assert_eq!(
        primary_plugin_shortcuts(
            &plugin("plain", vec![command("run", None, CommandMode::NoView)]),
            &none,
            &none,
            &none
        ),
        PrimaryPluginShortcuts::default()
    );
}

#[test]
fn primary_shortcuts_skip_hotkeys_that_registration_would_reject() {
    let mut first = command("first", Some("aa"), CommandMode::View);
    first.default_hotkey = Some("Alt+".into());
    let mut second = command("second", Some("bb"), CommandMode::View);
    second.default_hotkey = Some("Alt+S".into());
    let discovered = plugin("demo", vec![first, second]);
    let none = BTreeMap::new();

    let shortcuts = primary_plugin_shortcuts(&discovered, &none, &none, &none);
    assert_eq!(
        shortcuts.hotkey,
        Some(("second".to_owned(), "Alt+S".to_owned())),
        "an incomplete manifest chord must not become the primary badge"
    );

    let mut overrides = BTreeMap::new();
    overrides.insert("demo:first".to_owned(), "Alt+".to_owned());
    let overridden = primary_plugin_shortcuts(&discovered, &none, &none, &overrides);
    assert_eq!(
        overridden.hotkey,
        Some(("second".to_owned(), "Alt+S".to_owned())),
        "an invalid override must skip to the next registrable chord"
    );

    overrides.insert("demo:second".to_owned(), "not a chord".to_owned());
    assert_eq!(
        primary_plugin_shortcuts(&discovered, &none, &none, &overrides).hotkey,
        None,
        "no badge is shown when every effective chord is invalid"
    );
}
