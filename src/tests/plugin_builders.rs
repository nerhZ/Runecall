use super::*;

pub(super) fn demo_plugin_discovered(
    permissions: runecall_plugin_proto::manifest::PermissionsSpec,
) -> crate::plugins::DiscoveredPlugin {
    use runecall_plugin_proto::manifest::{
        CommandMode, CommandSpec, ExecutableSpec, PluginManifest,
    };

    crate::plugins::DiscoveredPlugin {
        manifest: PluginManifest {
            id: "demo".into(),
            name: "Demo".into(),
            version: "0.1.0".into(),
            protocol: runecall_plugin_proto::PROTOCOL_VERSION,
            description: "Demo plugin".into(),
            author: "Runecall".into(),
            homepage: None,
            icon: None,
            executable: ExecutableSpec::Single("demo.exe".into()),
            commands: vec![
                CommandSpec {
                    id: "open".into(),
                    title: "Open Demo".into(),
                    subtitle: Some("Open the demo view".into()),
                    mode: CommandMode::View,
                    keyword: Some("demo".into()),
                    keywords: vec!["dashboard".into()],
                    placeholder: None,
                    icon: None,
                    default_hotkey: None,
                },
                CommandSpec {
                    id: "refresh".into(),
                    title: "Refresh Demo".into(),
                    subtitle: Some("Refresh without opening a view".into()),
                    mode: CommandMode::NoView,
                    keyword: Some("refresh".into()),
                    keywords: vec!["sync".into()],
                    placeholder: None,
                    icon: None,
                    default_hotkey: None,
                },
            ],
            preferences: Vec::new(),
            permissions,
            keep_loaded: false,
            launch_on_startup: false,
        },
        plugin_dir: std::path::PathBuf::from("C:/plugins/demo"),
        executable_path: std::path::PathBuf::from("C:/plugins/demo/demo.exe"),
        is_dev: false,
    }
}

pub(super) fn plugin_list_frame(
    id: &str,
    title: &str,
    client_filtering: bool,
    items: &[(&str, &str)],
) -> runecall_plugin_proto::ui::RenderFrame {
    use runecall_plugin_proto::ui::{
        IconRef, IconSource, ListItem, ListSection, ListView, NavDirective, RenderFrame, View,
    };
    RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::List(ListView {
            id: id.into(),
            title: title.into(),
            client_filtering,
            sections: vec![ListSection {
                title: Some("Items".into()),
                subtitle: None,
                items: items
                    .iter()
                    .map(|(id, title)| ListItem {
                        id: (*id).into(),
                        title: (*title).into(),
                        subtitle: Some("Demo item".into()),
                        icon: Some(IconRef {
                            source: IconSource::Named("music".into()),
                            tint: None,
                            rounded: true,
                        }),
                        ..ListItem::default()
                    })
                    .collect(),
            }],
            ..ListView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    }
}

pub(super) fn open_demo_plugin(rt: &mut Runtime<AppState>) {
    rt.update(|s, tx| {
        s.open_plugin_command("demo".into(), "open".into(), "Open Demo".into(), tx);
    });
    rt.frame(1.0 / 60.0);
}

pub(super) fn send_demo_frame(
    rt: &mut Runtime<AppState>,
    generation: u64,
    frame: runecall_plugin_proto::ui::RenderFrame,
) {
    rt.update(|s, tx| {
        let (session_id, effective_gen) = s
            .plugins
            .view
            .as_ref()
            .map(|view| {
                let effective = if generation == 0 {
                    view.generation
                } else {
                    generation
                };
                (Some(view.session_id), effective)
            })
            .unwrap_or((None, generation));
        s.finish_plugin_event(
            crate::plugins::PluginHostEvent::Frame {
                plugin_id: "demo".into(),
                command_id: "open".into(),
                session_id,
                generation: effective_gen,
                frame: Box::new(frame),
            },
            tx,
        );
    });
    rt.frame(1.0 / 60.0);
}

pub(super) fn keyword_plugin_discovered(
    plugin_id: &str,
    keyword: Option<&str>,
) -> crate::plugins::DiscoveredPlugin {
    use runecall_plugin_proto::manifest::{
        CommandMode, CommandSpec, ExecutableSpec, PermissionsSpec, PluginManifest,
    };

    crate::plugins::DiscoveredPlugin {
        manifest: PluginManifest {
            id: plugin_id.into(),
            name: format!("Plugin {plugin_id}"),
            version: "0.1.0".into(),
            protocol: runecall_plugin_proto::PROTOCOL_VERSION,
            description: "Keyword plugin".into(),
            author: "Runecall".into(),
            homepage: None,
            icon: None,
            executable: ExecutableSpec::Single(format!("{plugin_id}.exe")),
            commands: vec![CommandSpec {
                id: "search".into(),
                title: "Search".into(),
                subtitle: Some("Search the plugin view".into()),
                mode: CommandMode::View,
                keyword: keyword.map(str::to_owned),
                keywords: vec!["music".into()],
                placeholder: None,
                icon: None,
                default_hotkey: None,
            }],
            preferences: Vec::new(),
            permissions: PermissionsSpec::default(),
            keep_loaded: false,
            launch_on_startup: false,
        },
        plugin_dir: std::path::PathBuf::from(format!("C:/plugins/{plugin_id}")),
        executable_path: std::path::PathBuf::from(format!(
            "C:/plugins/{plugin_id}/{plugin_id}.exe"
        )),
        is_dev: false,
    }
}

pub(super) fn runtime_with_keyword_plugin(
    plugin_id: &str,
    keyword: Option<&str>,
) -> (
    Runtime<AppState>,
    FakeHost,
    crate::plugins::DiscoveredPlugin,
) {
    let (mut rt, host) = runtime();
    let plugin = keyword_plugin_discovered(plugin_id, keyword);
    host.set_discovered_plugins(vec![plugin.clone()], Vec::new());
    rt.update(|s, _tx| s.reload_plugins());
    (rt, host, plugin)
}

pub(super) fn finish_plugin_frame_for(
    rt: &mut Runtime<AppState>,
    plugin_id: &str,
    command_id: &str,
    generation: u64,
    frame: runecall_plugin_proto::ui::RenderFrame,
) {
    rt.update(|s, tx| {
        let (session_id, effective_gen) = s
            .plugins
            .view
            .as_ref()
            .map(|view| {
                let effective = if generation == 0 {
                    view.generation
                } else {
                    generation
                };
                (Some(view.session_id), effective)
            })
            .unwrap_or((None, generation));
        s.finish_plugin_event(
            crate::plugins::PluginHostEvent::Frame {
                plugin_id: plugin_id.into(),
                command_id: command_id.into(),
                session_id,
                generation: effective_gen,
                frame: Box::new(frame),
            },
            tx,
        );
    });
    rt.frame(1.0 / 60.0);
}

pub(super) fn last_command_open_query(host: &FakeHost, plugin_id: &str) -> Option<String> {
    host.plugin_requests()
        .into_iter()
        .rev()
        .find_map(|request| match request {
            crate::plugins::PluginHostRequest::CommandOpen {
                plugin_id: id,
                params,
                ..
            } if id == plugin_id => Some(params.query),
            _ => None,
        })
}

pub(super) fn settings_plugin_discovered() -> crate::plugins::DiscoveredPlugin {
    use runecall_plugin_proto::manifest::{
        CommandMode, CommandSpec, ExecutableSpec, PermissionsSpec, PluginManifest, PreferenceKind,
        PreferenceOption, PreferenceSpec,
    };
    crate::plugins::DiscoveredPlugin {
        manifest: PluginManifest {
            id: "demo-ui".into(),
            name: "Demo UI".into(),
            version: "1.2.3".into(),
            protocol: runecall_plugin_proto::PROTOCOL_VERSION,
            description: "Settings fixture plugin".into(),
            author: "Runecall".into(),
            homepage: None,
            icon: None,
            executable: ExecutableSpec::Single("demo-ui.exe".into()),
            commands: vec![
                CommandSpec {
                    id: "search".into(),
                    title: "Spotify Search".into(),
                    subtitle: Some("Search the library".into()),
                    mode: CommandMode::View,
                    keyword: Some("sp".into()),
                    keywords: Vec::new(),
                    placeholder: None,
                    icon: None,
                    default_hotkey: Some("Alt+S".into()),
                },
                CommandSpec {
                    id: "connect".into(),
                    title: "Spotify Connect".into(),
                    subtitle: None,
                    mode: CommandMode::View,
                    keyword: Some("con".into()),
                    keywords: Vec::new(),
                    placeholder: None,
                    icon: None,
                    default_hotkey: None,
                },
                CommandSpec {
                    id: "now-playing".into(),
                    title: "Spotify Now Playing".into(),
                    subtitle: None,
                    mode: CommandMode::View,
                    keyword: None,
                    keywords: vec!["track".into()],
                    placeholder: None,
                    icon: None,
                    default_hotkey: None,
                },
                CommandSpec {
                    id: "devices".into(),
                    title: "Spotify Devices".into(),
                    subtitle: None,
                    mode: CommandMode::View,
                    keyword: None,
                    keywords: Vec::new(),
                    placeholder: None,
                    icon: None,
                    default_hotkey: None,
                },
                CommandSpec {
                    id: "toggle".into(),
                    title: "Play Pause".into(),
                    subtitle: None,
                    mode: CommandMode::NoView,
                    keyword: None,
                    keywords: Vec::new(),
                    placeholder: None,
                    icon: None,
                    default_hotkey: Some("Alt+P".into()),
                },
            ],
            preferences: vec![
                PreferenceSpec {
                    key: "api_base".into(),
                    title: "API Base".into(),
                    description: None,
                    kind: PreferenceKind::Text,
                    required: false,
                    secret: false,
                    default: Some(serde_json::Value::String("https://api.example".into())),
                    options: Vec::new(),
                },
                PreferenceSpec {
                    key: "client_secret".into(),
                    title: "Client Secret".into(),
                    description: None,
                    kind: PreferenceKind::Password,
                    required: false,
                    secret: true,
                    default: None,
                    options: Vec::new(),
                },
                PreferenceSpec {
                    key: "auto_sync".into(),
                    title: "Auto Sync".into(),
                    description: None,
                    kind: PreferenceKind::Checkbox,
                    required: false,
                    secret: false,
                    default: Some(serde_json::Value::Bool(true)),
                    options: Vec::new(),
                },
                PreferenceSpec {
                    key: "region".into(),
                    title: "Region".into(),
                    description: None,
                    kind: PreferenceKind::Dropdown,
                    required: false,
                    secret: false,
                    default: Some(serde_json::Value::String("US".into())),
                    options: vec![
                        PreferenceOption {
                            value: "US".into(),
                            label: "United States".into(),
                        },
                        PreferenceOption {
                            value: "GB".into(),
                            label: "United Kingdom".into(),
                        },
                    ],
                },
            ],
            permissions: PermissionsSpec {
                network: vec!["api.example.com".into()],
                oauth: vec!["demo".into()],
                fs_read: Vec::new(),
                open_uri: vec!["https".into()],
                clipboard: true,
                registry_read: Vec::new(),
            },
            keep_loaded: false,
            launch_on_startup: false,
        },
        plugin_dir: std::path::PathBuf::from("C:/plugins/demo-ui"),
        executable_path: std::path::PathBuf::from("C:/plugins/demo-ui/demo-ui.exe"),
        is_dev: false,
    }
}

pub(super) fn plain_view_plugin_discovered() -> crate::plugins::DiscoveredPlugin {
    let mut plugin = keyword_plugin_discovered("plain", None);
    let mut second = plugin.manifest.commands[0].clone();
    second.id = "second".into();
    second.title = "Second".into();
    plugin.manifest.commands.push(second);
    plugin
}

/// Plugin with a directory preference carrying an author default and a declared
/// `$PREF_` fs_read root, used for grant-consent tests.
pub(super) fn dir_pref_plugin_discovered() -> crate::plugins::DiscoveredPlugin {
    use runecall_plugin_proto::manifest::{
        CommandMode, CommandSpec, ExecutableSpec, PermissionsSpec, PluginManifest, PreferenceKind,
        PreferenceSpec,
    };
    crate::plugins::DiscoveredPlugin {
        manifest: PluginManifest {
            id: "dir-pref-demo".into(),
            name: "Dir Pref Demo".into(),
            version: "0.1.0".into(),
            protocol: runecall_plugin_proto::PROTOCOL_VERSION,
            description: "Directory preference demo".into(),
            author: "Tester".into(),
            homepage: None,
            icon: None,
            executable: ExecutableSpec::Single("dir-pref-demo.exe".into()),
            commands: vec![CommandSpec {
                id: "run".into(),
                title: "Run".into(),
                subtitle: None,
                mode: CommandMode::View,
                keyword: None,
                keywords: Vec::new(),
                placeholder: None,
                icon: None,
                default_hotkey: None,
            }],
            preferences: vec![PreferenceSpec {
                key: "vault_path".into(),
                title: "Vault Folder".into(),
                description: None,
                kind: PreferenceKind::Directory,
                required: false,
                secret: false,
                default: Some(serde_json::Value::String("C:/author-default".into())),
                options: Vec::new(),
            }],
            permissions: PermissionsSpec {
                fs_read: vec!["$PREF_VAULT_PATH".into()],
                ..PermissionsSpec::default()
            },
            keep_loaded: false,
            launch_on_startup: false,
        },
        plugin_dir: std::path::PathBuf::from("C:/plugins/dir-pref-demo"),
        executable_path: std::path::PathBuf::from("C:/plugins/dir-pref-demo/dir-pref-demo.exe"),
        is_dev: false,
    }
}

pub(super) fn runtime_with_discovered(
    plugins: Vec<crate::plugins::DiscoveredPlugin>,
) -> (Runtime<AppState>, FakeHost) {
    let (mut rt, host) = runtime();
    host.set_discovered_plugins(plugins, Vec::new());
    rt.update(|s, _tx| s.reload_plugins());
    rt.frame(1.0 / 60.0);
    (rt, host)
}

/// Runtime whose plugin paths point at real (temp) directories, so the PluginStore
/// that `reload_plugins` builds sees grants seeded on disk exactly like production.
pub(super) fn runtime_with_paths_and_discovered(
    paths: StatePaths,
    plugins: Vec<crate::plugins::DiscoveredPlugin>,
) -> (Runtime<AppState>, FakeHost) {
    let host = FakeHost::with_windows(fixtures::demo_windows());
    let (state, host) = state_with_paths(host, fixtures::demo_windows(), paths);
    let mut rt = Runtime::new(
        state,
        view::view,
        theme::WINDOW_SIZE,
        Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.on_key = Some(crate::app::handle_app_key);
    host.set_discovered_plugins(plugins, Vec::new());
    rt.update(|s, _tx| s.reload_plugins());
    rt.frame(1.0 / 60.0);
    (rt, host)
}

pub(super) fn test_sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(super) fn test_zip_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

pub(super) fn test_zip_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

pub(super) fn marketplace_test_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let offset = out.len() as u32;
        let mut hasher = crc32fast::Hasher::new();
        hasher.update(data);
        let crc = hasher.finalize();
        let name_bytes = name.as_bytes();
        test_zip_u32(&mut out, 0x0403_4b50);
        test_zip_u16(&mut out, 20);
        test_zip_u16(&mut out, 0x0800);
        test_zip_u16(&mut out, 0);
        test_zip_u16(&mut out, 0);
        test_zip_u16(&mut out, 0);
        test_zip_u32(&mut out, crc);
        test_zip_u32(&mut out, data.len() as u32);
        test_zip_u32(&mut out, data.len() as u32);
        test_zip_u16(&mut out, name_bytes.len() as u16);
        test_zip_u16(&mut out, 0);
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        test_zip_u32(&mut central, 0x0201_4b50);
        test_zip_u16(&mut central, 20);
        test_zip_u16(&mut central, 20);
        test_zip_u16(&mut central, 0x0800);
        test_zip_u16(&mut central, 0);
        test_zip_u16(&mut central, 0);
        test_zip_u16(&mut central, 0);
        test_zip_u32(&mut central, crc);
        test_zip_u32(&mut central, data.len() as u32);
        test_zip_u32(&mut central, data.len() as u32);
        test_zip_u16(&mut central, name_bytes.len() as u16);
        test_zip_u16(&mut central, 0);
        test_zip_u16(&mut central, 0);
        test_zip_u16(&mut central, 0);
        test_zip_u16(&mut central, 0);
        test_zip_u32(&mut central, 0);
        test_zip_u32(&mut central, offset);
        central.extend_from_slice(name_bytes);
    }
    let central_offset = out.len() as u32;
    let central_size = central.len() as u32;
    out.extend_from_slice(&central);
    test_zip_u32(&mut out, 0x0605_4b50);
    test_zip_u16(&mut out, 0);
    test_zip_u16(&mut out, 0);
    test_zip_u16(&mut out, entries.len() as u16);
    test_zip_u16(&mut out, entries.len() as u16);
    test_zip_u32(&mut out, central_size);
    test_zip_u32(&mut out, central_offset);
    test_zip_u16(&mut out, 0);
    out
}

pub(super) fn marketplace_manifest_bytes(id: &str, version: &str) -> Vec<u8> {
    format!(
        "id = \"{id}\"\nname = \"Market {id}\"\nversion = \"{version}\"\nprotocol = {}\ndescription = \"Marketplace test plugin\"\nauthor = \"Runecall\"\nexecutable = \"plugin.exe\"\n[[commands]]\nid = \"run\"\ntitle = \"Run\"\nmode = \"view\"\n",
        runecall_plugin_proto::PROTOCOL_VERSION
    )
    .into_bytes()
}

pub(super) fn marketplace_zip_for(id: &str, version: &str) -> (Vec<u8>, String) {
    let manifest = marketplace_manifest_bytes(id, version);
    let zip = marketplace_test_zip(&[("plugin.toml", &manifest), ("plugin.exe", b"fake exe")]);
    let hash = test_sha256_hex(&zip);
    (zip, hash)
}

pub(super) fn installed_marketplace_plugin(
    id: &str,
    version: &str,
    plugins_dir: &std::path::Path,
) -> crate::plugins::DiscoveredPlugin {
    use runecall_plugin_proto::manifest::{
        CommandMode, CommandSpec, ExecutableSpec, PermissionsSpec, PluginManifest,
    };
    let plugin_dir = plugins_dir.join(id);
    crate::plugins::DiscoveredPlugin {
        manifest: PluginManifest {
            id: id.into(),
            name: format!("Market {id}"),
            version: version.into(),
            protocol: runecall_plugin_proto::PROTOCOL_VERSION,
            description: "Marketplace test plugin".into(),
            author: "Runecall".into(),
            homepage: None,
            icon: None,
            executable: ExecutableSpec::Single("plugin.exe".into()),
            commands: vec![CommandSpec {
                id: "run".into(),
                title: "Run".into(),
                subtitle: None,
                mode: CommandMode::View,
                keyword: None,
                keywords: Vec::new(),
                placeholder: None,
                icon: None,
                default_hotkey: None,
            }],
            preferences: Vec::new(),
            permissions: PermissionsSpec::default(),
            keep_loaded: false,
            launch_on_startup: false,
        },
        plugin_dir: plugin_dir.clone(),
        executable_path: plugin_dir.join("plugin.exe"),
        is_dev: false,
    }
}

pub(super) fn marketplace_registry_two_plugins(
    first_version: &str,
    first_zip_hash: &str,
) -> String {
    serde_json::json!({
        "schema_version": 1,
        "plugins": [
            {
                "id": "market-one",
                "name": "Market One",
                "version": first_version,
                "author": "Runecall",
                "verified": false,
                "description": "Search and play music",
                "default_keyword": "mkt",
                "default_hotkey": "Alt+M",
                "permissions": {
                    "network": ["api.example.com"],
                    "clipboard": true
                },
                "artifacts": {
                    crate::plugins::marketplace::current_target_key(): {
                        "url": "https://example.com/market-one.zip",
                        "sha256": first_zip_hash,
                        "size_bytes": 123
                    }
                }
            },
            {
                "id": "market-two",
                "name": "Market Two",
                "version": "1.0.0",
                "author": "Other Author",
                "verified": false,
                "description": "A different utility",
                "permissions": {},
                "artifacts": {}
            }
        ]
    })
    .to_string()
}

pub(super) fn marketplace_registry_with_icons(entries: &[(&str, Option<&str>)]) -> String {
    let plugins: Vec<serde_json::Value> = entries
        .iter()
        .map(|(id, icon_url)| {
            serde_json::json!({
                "id": id,
                "name": format!("Market {id}"),
                "version": "1.0.0",
                "author": "Runecall",
                "verified": false,
                "description": "Marketplace icon test",
                "icon_url": icon_url,
                "permissions": {},
                "artifacts": {},
            })
        })
        .collect();
    serde_json::json!({
        "schema_version": 1,
        "plugins": plugins,
    })
    .to_string()
}

pub(super) fn shortcut_badge_collision_plugin(
    plugin_id: &str,
    command_id: &str,
    keyword: &str,
    hotkey: &str,
) -> crate::plugins::DiscoveredPlugin {
    let mut plugin = settings_plugin_discovered();
    let mut command = plugin.manifest.commands[0].clone();
    command.id = command_id.into();
    command.title = format!("Command {command_id}");
    command.keyword = Some(keyword.into());
    command.default_hotkey = Some(hotkey.into());
    plugin.manifest.id = plugin_id.into();
    plugin.manifest.name = format!("Plugin {plugin_id}");
    plugin.manifest.commands = vec![command];
    plugin.manifest.preferences.clear();
    plugin.plugin_dir = std::path::PathBuf::from(format!("C:/plugins/{plugin_id}"));
    plugin.executable_path = std::path::PathBuf::from(format!("C:/plugins/{plugin_id}/plugin.exe"));
    plugin
}

/// Variant of the directory-preference fixture with an additional unrelated text
/// preference, used to prove that mutating one field cannot launder another field's
/// author default into a grant.
pub(super) fn dir_pref_with_unrelated_field_plugin_discovered() -> crate::plugins::DiscoveredPlugin
{
    let mut plugin = dir_pref_plugin_discovered();
    plugin.manifest.id = "dir-pref-multi".into();
    plugin
        .manifest
        .preferences
        .push(runecall_plugin_proto::manifest::PreferenceSpec {
            key: "note".into(),
            title: "Note".into(),
            description: None,
            kind: runecall_plugin_proto::manifest::PreferenceKind::Text,
            required: false,
            secret: false,
            default: None,
            options: Vec::new(),
        });
    plugin
}

/// Count of PluginHostRequest::Reload requests recorded by the fake host.
pub(super) fn reload_request_count(host: &FakeHost) -> usize {
    host.plugin_requests()
        .iter()
        .filter(|request| matches!(request, crate::plugins::PluginHostRequest::Reload))
        .count()
}

/// Build a real fs_read_text host request for worker-session tests.
pub(super) fn host_fs_read_request(id: i64, path: &str) -> runecall_plugin_proto::rpc::RpcRequest {
    runecall_plugin_proto::rpc::RpcRequest::new(
        id,
        runecall_plugin_proto::rpc::methods::HOST_FS_READ_TEXT,
        serde_json::to_value(runecall_plugin_proto::rpc::FsReadTextParams {
            path: path.into(),
            max_bytes: 4096,
        })
        .unwrap(),
    )
}

/// Build a worker session around a discovered plugin manifest, backed by the real
/// store at `paths` (no child process; host requests are dispatched in-process).
pub(super) fn worker_session(
    plugin: &crate::plugins::DiscoveredPlugin,
    paths: &crate::plugins::PluginPaths,
) -> crate::plugins::host::PluginSession {
    crate::plugins::host::PluginSession::from_transport(
        plugin.clone(),
        paths.clone(),
        Box::new(std::io::Cursor::new(Vec::<u8>::new())),
        Box::new(Vec::<u8>::new()),
        None,
    )
}

pub(super) fn test_installed_plugin(
    id: &str,
    name: &str,
    version: &str,
    is_dev: bool,
    permissions: runecall_plugin_proto::manifest::PermissionsSpec,
) -> crate::plugins::DiscoveredPlugin {
    crate::plugins::DiscoveredPlugin {
        manifest: runecall_plugin_proto::manifest::PluginManifest {
            id: id.into(),
            name: name.into(),
            version: version.into(),
            protocol: runecall_plugin_proto::PROTOCOL_VERSION,
            description: format!("{name} plugin"),
            author: "Runecall / Nerhz".into(),
            homepage: None,
            icon: None,
            executable: runecall_plugin_proto::manifest::ExecutableSpec::Platform {
                windows: Some("app.exe".into()),
                linux: Some("app".into()),
            },
            permissions,
            commands: Vec::new(),
            preferences: Vec::new(),
            keep_loaded: false,
            launch_on_startup: false,
        },
        plugin_dir: std::path::PathBuf::from(format!("/plugins/{id}")),
        executable_path: std::path::PathBuf::from(format!("/plugins/{id}/app.exe")),
        is_dev,
    }
}

pub(super) fn manual_update_registry(
    id: &str,
    version: &str,
    verified: bool,
    permissions: runecall_plugin_proto::manifest::PermissionsSpec,
) -> String {
    let target = crate::plugins::marketplace::current_target_key();
    serde_json::json!({
        "schema_version": 1,
        "plugins": [{
            "id": id,
            "name": id,
            "version": version,
            "author": if verified { "Runecall / Nerhz" } else { "Unknown Author" },
            "verified": verified,
            "permissions": permissions,
            "artifacts": {
                target: {
                    "url": format!("https://example.com/{id}-{version}.zip"),
                    "sha256": "a".repeat(64)
                }
            }
        }]
    })
    .to_string()
}

pub(super) fn manual_update_registry_pair(
    first_id: &str,
    second_id: &str,
    version: &str,
) -> String {
    let target = crate::plugins::marketplace::current_target_key();
    let entry = |id: &str| {
        serde_json::json!({
            "id": id,
            "name": id,
            "version": version,
            "author": "Runecall / Nerhz",
            "verified": true,
            "permissions": {},
            "artifacts": {
                target: {
                    "url": format!("https://example.com/{id}-{version}.zip"),
                    "sha256": "a".repeat(64)
                }
            }
        })
    };
    serde_json::json!({
        "schema_version": 1,
        "plugins": [entry(first_id), entry(second_id)]
    })
    .to_string()
}
