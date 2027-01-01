use super::*;

#[test]
fn settings_plugins_tab_manages_enable_keyword_preferences_and_dev_folders() {
    let dir = tempfile::tempdir().unwrap();
    let state_path = dir.path().join("state.json");
    let settings_path = dir.path().join("config.toml");
    let (mut rt, host) = runtime_with_discovered(vec![settings_plugin_discovered()]);
    rt.update(|s, _tx| {
        s.paths.state = Some(state_path);
        s.paths.settings = Some(settings_path);
        s.local_writable = true;
    });
    let mut stored = std::collections::BTreeMap::new();
    stored.insert(
        "client_secret".into(),
        serde_json::Value::String(crate::plugins::SECRET_PREF_MASK.into()),
    );
    host.set_plugin_preferences("demo-ui", stored);
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.find("settings-plugin-subtab-installed").is_some());
    assert!(rt.find("settings-plugin-subtab-marketplace").is_some());
    assert!(rt.find("plugin-card-demo-ui").is_some());
    assert!(rt.find("plugin-expand-demo-ui").is_some());
    assert!(rt.find("plugin-verified-demo-ui").is_some());
    assert!(
        !rt.state.plugins.settings.expanded_cards.contains("demo-ui"),
        "installed plugin cards start collapsed"
    );
    assert!(rt.find("plugin-keyword-input-demo-ui-search").is_none());
    assert!(rt.find("plugin-pref-input-demo-ui-api_base").is_none());
    assert!(rt.find("plugin-toggle-demo-ui").is_none());

    tap_key(&mut rt, "plugin-expand-demo-ui");
    assert!(rt.state.plugins.settings.expanded_cards.contains("demo-ui"));
    assert!(rt.find("plugin-toggle-demo-ui").is_some());
    assert!(rt.find("plugin-keyword-input-demo-ui-search").is_some());
    assert!(rt.find("plugin-pref-input-demo-ui-api_base").is_some());
    assert!(rt.find("plugin-pref-input-demo-ui-client_secret").is_some());
    assert!(rt.find("plugin-pref-check-demo-ui-auto_sync").is_some());
    assert!(rt.find("plugin-pref-option-demo-ui-region-GB").is_some());
    tap_key(&mut rt, "plugin-expand-demo-ui");
    assert!(!rt.state.plugins.settings.expanded_cards.contains("demo-ui"));
    assert!(rt.find("plugin-keyword-input-demo-ui-search").is_none());
    tap_key(&mut rt, "plugin-expand-demo-ui");
    assert!(rt.find("plugin-keyword-input-demo-ui-search").is_some());

    assert!(
        host.marketplace_registry_requests().is_empty(),
        "visiting Installed sub-tab must not trigger a marketplace fetch"
    );
    tap_key(&mut rt, "settings-plugin-subtab-marketplace");
    assert!(rt.find("settings-plugins-marketplace").is_some());
    assert!(rt.find("settings-plugins-installed").is_none());
    assert!(!host.marketplace_registry_requests().is_empty());
    tap_key(&mut rt, "settings-plugin-subtab-installed");
    assert!(rt.find("settings-plugins-installed").is_some());

    rt.update(|s, tx| s.toggle_plugin_enabled("demo-ui", tx));
    assert!(!rt.state.plugin_is_enabled("demo-ui"));
    assert!(host.plugin_requests().iter().any(|request| matches!(
        request,
        crate::plugins::PluginHostRequest::StopPlugin { plugin_id } if plugin_id == "demo-ui"
    )));
    rt.update(|s, tx| {
        s.plugins
            .settings
            .keyword_edits
            .get_mut("demo-ui:search")
            .unwrap()
            .text = "st".into();
        s.save_plugin_keyword("demo-ui", "search", tx);
    });
    assert_eq!(
        rt.state
            .local
            .plugin_keywords
            .get("demo-ui:search")
            .map(String::as_str),
        Some("st")
    );
    rt.update(|s, tx| {
        s.reset_plugin_keyword("demo-ui", "search", tx);
    });
    assert!(
        !rt.state
            .local
            .plugin_keywords
            .contains_key("demo-ui:search")
    );

    rt.update(|s, _tx| {
        s.plugin_pref_text_mut("demo-ui", "api_base").text = "https://changed.example".into();
        s.plugin_pref_text_mut("demo-ui", "client_secret").text = "new-secret".into();
        s.set_plugin_pref_text("demo-ui", "region", "GB");
        s.toggle_plugin_pref_checkbox("demo-ui", "auto_sync");
        s.save_plugin_preferences("demo-ui");
    });
    let writes = host.plugin_preference_writes();
    let (written_id, values, secret_keys, dir_grants) = writes.last().expect("preference write");
    assert_eq!(written_id, "demo-ui");
    assert!(
        dir_grants.is_empty(),
        "no directory preferences exist, so no grants are recorded"
    );
    assert_eq!(
        values.get("api_base"),
        Some(&serde_json::Value::String("https://changed.example".into()))
    );
    assert_eq!(
        values.get("client_secret"),
        Some(&serde_json::Value::String("new-secret".into()))
    );
    assert_eq!(
        values.get("region"),
        Some(&serde_json::Value::String("GB".into()))
    );
    assert_eq!(
        values.get("auto_sync"),
        Some(&serde_json::Value::Bool(false))
    );
    assert_eq!(secret_keys, &vec!["client_secret".to_owned()]);

    rt.update(|s, tx| {
        s.plugins.settings.dev_path_draft.text = "C:/dev/demo-plugin".into();
        s.add_plugin_dev_folder(tx);
    });
    assert_eq!(
        rt.state.settings.plugin_dev_paths,
        vec!["C:/dev/demo-plugin".to_owned()]
    );
    assert_eq!(
        host.plugin_dev_paths(),
        vec!["C:/dev/demo-plugin".to_owned()]
    );
    rt.update(|s, tx| s.remove_plugin_dev_folder("C:/dev/demo-plugin", tx));
    assert!(rt.state.settings.plugin_dev_paths.is_empty());
    assert!(host.plugin_dev_paths().is_empty());
}

#[test]
fn settings_plugin_badge_focus_is_scoped_when_leaf_keys_collide() {
    let dir = tempfile::tempdir().unwrap();
    let (mut rt, _host) = runtime_with_discovered(vec![
        shortcut_badge_collision_plugin("ab", "c-de", "aa", "Alt+A"),
        shortcut_badge_collision_plugin("ab-c", "de", "bb", "Alt+B"),
    ]);
    rt.update(|s, _tx| {
        s.paths.state = Some(dir.path().join("state.json"));
        s.paths.settings = Some(dir.path().join("config.toml"));
        s.local_writable = true;
    });
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
    });
    rt.frame(1.0 / 60.0);

    // A is expanded and B is collapsed, so only B's badge has the colliding leaf key.
    tap_key(&mut rt, "plugin-expand-ab");
    tap_key(&mut rt, "plugin-keyword-badge-ab-c-de");
    settle(&mut rt);

    let keyword_paths = element_paths_for_key(&rt, "plugin-keyword-input-ab-c-de");
    println!("expanded: {:?}", rt.state.plugins.settings.expanded_cards);
    println!("keyword input paths: {keyword_paths:#?}");
    assert_eq!(keyword_paths.len(), 2, "both colliding editors must mount");
    assert!(
        keyword_paths
            .iter()
            .any(|path| path.split('/').any(|segment| segment == "plugin-card-ab"))
    );
    assert!(
        keyword_paths
            .iter()
            .any(|path| path.split('/').any(|segment| segment == "plugin-card-ab-c"))
    );

    paste(&mut rt, "zz");
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        rt.state
            .local
            .plugin_keywords
            .get("ab-c:de")
            .map(String::as_str),
        Some("bbzz"),
        "typing and Enter must append to B's draft and save through B's callbacks"
    );
    assert!(!rt.state.local.plugin_keywords.contains_key("ab:c-de"));
    assert_eq!(
        rt.state
            .plugins
            .settings
            .keyword_edits
            .get("ab:c-de")
            .map(|edit| edit.text.as_str()),
        Some("aa"),
        "A's draft must remain untouched"
    );

    // Repeat with A expanded and B collapsed for the analogous hotkey record key.
    rt.update(|s, _tx| {
        s.plugins.settings.expanded_cards.clear();
        s.plugins.settings.expanded_cards.insert("ab".into());
    });
    rt.frame(1.0 / 60.0);
    rt.update(|_, tx| tx.focus("plugin-hotkey-ab-c-de-record", true));
    rt.frame(1.0 / 60.0);
    tap_key(&mut rt, "plugin-hotkey-badge-ab-c-de");
    settle(&mut rt);

    let hotkey_paths = element_paths_for_key(&rt, "plugin-hotkey-ab-c-de-record");
    println!("hotkey record paths: {hotkey_paths:#?}");
    assert_eq!(
        hotkey_paths.len(),
        2,
        "both colliding record buttons must mount"
    );
    assert!(
        hotkey_paths
            .iter()
            .any(|path| path.split('/').any(|segment| segment == "plugin-card-ab"))
    );
    assert!(
        hotkey_paths
            .iter()
            .any(|path| path.split('/').any(|segment| segment == "plugin-card-ab-c"))
    );
    assert!(rt.state.hotkeys.recording.is_none());
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        rt.state.hotkeys.recording,
        Some(crate::model::HotkeyTarget::Entry(
            crate::plugins::plugin_entry_id("ab-c", "de")
        )),
        "Enter must start recording for B, not A"
    );
}

#[test]
fn settings_plugin_card_shortcut_badges_focus_owning_command_editors() {
    let (mut rt, _host) = runtime_with_discovered(vec![settings_plugin_discovered()]);
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
    });
    rt.frame(1.0 / 60.0);

    assert!(rt.find("plugin-keyword-badge-demo-ui-search").is_some());
    assert!(rt.find("plugin-hotkey-badge-demo-ui-search").is_some());
    assert!(
        rt.find("plugin-keyword-badge-demo-ui-connect").is_none(),
        "only the primary keyword is shown while collapsed"
    );
    assert!(
        rt.find("plugin-hotkey-badge-demo-ui-toggle").is_none(),
        "only the primary hotkey is shown while collapsed"
    );

    tap_key(&mut rt, "plugin-keyword-badge-demo-ui-search");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.plugins.settings.expanded_cards.contains("demo-ui"));
    assert!(rt.find("plugin-keyword-input-demo-ui-search").is_some());
    assert!(
        rt.find("plugin-keyword-badge-demo-ui-search").is_none(),
        "expanded cards show the editors instead of duplicate badges"
    );
    assert_eq!(
        rt.presented_focus_key(),
        Some("plugin-keyword-input-demo-ui-search")
    );

    tap_key(&mut rt, "plugin-expand-demo-ui");
    assert!(!rt.state.plugins.settings.expanded_cards.contains("demo-ui"));
    tap_key(&mut rt, "plugin-hotkey-badge-demo-ui-search");
    settle(&mut rt);
    assert!(rt.state.plugins.settings.expanded_cards.contains("demo-ui"));
    assert!(rt.find("plugin-hotkey-demo-ui-search-record").is_some());
    assert_eq!(
        rt.presented_focus_key(),
        Some("plugin-hotkey-demo-ui-search-record")
    );
    assert!(
        rt.state.hotkeys.recording.is_none(),
        "focusing the hotkey editor must not start recording implicitly"
    );

    // Clearing the first command's overrides moves each badge independently to the next
    // effective command in manifest order: connect for keyword, toggle for hotkey.
    rt.update(|s, _tx| {
        s.local
            .plugin_keywords
            .insert("demo-ui:search".into(), String::new());
        s.local
            .plugin_hotkeys
            .insert("demo-ui:search".into(), String::new());
    });
    tap_key(&mut rt, "plugin-expand-demo-ui");
    assert!(rt.find("plugin-keyword-badge-demo-ui-connect").is_some());
    assert!(rt.find("plugin-hotkey-badge-demo-ui-toggle").is_some());
    assert!(rt.find("plugin-keyword-badge-demo-ui-search").is_none());
    assert!(rt.find("plugin-hotkey-badge-demo-ui-search").is_none());

    tap_key(&mut rt, "plugin-keyword-badge-demo-ui-connect");
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.presented_focus_key(),
        Some("plugin-keyword-input-demo-ui-connect")
    );
    tap_key(&mut rt, "plugin-expand-demo-ui");
    tap_key(&mut rt, "plugin-hotkey-badge-demo-ui-toggle");
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.presented_focus_key(),
        Some("plugin-hotkey-demo-ui-toggle-record")
    );

    // The app method is insert-only even if called for an already expanded card.
    rt.update(|s, tx| s.record_plugin_hotkey_from_card("demo-ui", "toggle", tx));
    assert!(rt.state.plugins.settings.expanded_cards.contains("demo-ui"));
}

#[test]
fn plugin_keep_loaded_toggle_overrides_manifest_and_clears_on_uninstall() {
    let dir = tempfile::tempdir().unwrap();
    let state_path = dir.path().join("state.json");
    let settings_path = dir.path().join("config.toml");
    let (mut rt, host) = runtime();
    let mut plugin = settings_plugin_discovered();
    plugin.manifest.keep_loaded = true;
    host.set_discovered_plugins(vec![plugin], Vec::new());
    rt.update(|s, tx| {
        s.paths.state = Some(state_path);
        s.paths.settings = Some(settings_path);
        s.local_writable = true;
        s.reload_plugins();
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
    });
    rt.frame(1.0 / 60.0);

    // Manifest default applies when no user override exists.
    assert!(rt.state.plugin_keep_loaded("demo-ui"));
    assert!(!rt.state.local.plugin_keep_loaded.contains_key("demo-ui"));

    // Expanding shows the toggle and flipping it persists an explicit `false` override.
    tap_key(&mut rt, "plugin-expand-demo-ui");
    assert!(rt.find("plugin-keep-loaded-demo-ui").is_some());
    rt.update(|s, tx| s.toggle_plugin_keep_loaded("demo-ui", tx));
    assert!(!rt.state.plugin_keep_loaded("demo-ui"));
    assert_eq!(
        rt.state.local.plugin_keep_loaded.get("demo-ui").copied(),
        Some(false)
    );
    let saved = crate::prefs::load_file(&rt.state.paths.state.clone().unwrap()).unwrap();
    assert_eq!(
        saved.plugin_keep_loaded.get("demo-ui").copied(),
        Some(false)
    );
    assert!(host.plugin_requests().iter().any(|request| matches!(
        request,
        crate::plugins::PluginHostRequest::SetPluginKeepLoaded {
            plugin_id,
            keep_loaded: false,
        } if plugin_id == "demo-ui"
    )));

    // Two-step uninstall clears the explicit override so a reinstall gets the manifest default.
    rt.update(|s, tx| s.request_uninstall_plugin("demo-ui", tx));
    rt.update(|s, tx| s.request_uninstall_plugin("demo-ui", tx));
    assert!(!rt.state.local.plugin_keep_loaded.contains_key("demo-ui"));
}

#[test]
fn plugin_launch_on_startup_requires_keep_loaded_and_clears_on_uninstall() {
    let dir = tempfile::tempdir().unwrap();
    let state_path = dir.path().join("state.json");
    let settings_path = dir.path().join("config.toml");
    let (mut rt, host) = runtime();
    let mut plugin = settings_plugin_discovered();
    plugin.manifest.keep_loaded = true;
    plugin.manifest.launch_on_startup = true;
    host.set_discovered_plugins(vec![plugin], Vec::new());
    rt.update(|s, tx| {
        s.paths.state = Some(state_path);
        s.paths.settings = Some(settings_path);
        s.local_writable = true;
        s.reload_plugins();
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
    });
    rt.frame(1.0 / 60.0);

    // Manifest defaults apply when no overrides exist.
    assert!(rt.state.plugin_keep_loaded("demo-ui"));
    assert!(rt.state.plugin_launch_on_startup("demo-ui"));
    assert!(
        !rt.state
            .local
            .plugin_launch_on_startup
            .contains_key("demo-ui")
    );

    tap_key(&mut rt, "plugin-expand-demo-ui");
    assert!(rt.find("plugin-launch-on-startup-demo-ui").is_some());

    // Explicit launch override persists.
    rt.update(|s, tx| s.toggle_plugin_launch_on_startup("demo-ui", tx));
    assert!(!rt.state.plugin_launch_on_startup("demo-ui"));
    assert_eq!(
        rt.state
            .local
            .plugin_launch_on_startup
            .get("demo-ui")
            .copied(),
        Some(false)
    );
    let saved = crate::prefs::load_file(&rt.state.paths.state.clone().unwrap()).unwrap();
    assert_eq!(
        saved.plugin_launch_on_startup.get("demo-ui").copied(),
        Some(false)
    );
    rt.update(|s, tx| s.toggle_plugin_launch_on_startup("demo-ui", tx));
    assert!(rt.state.plugin_launch_on_startup("demo-ui"));

    // Turning keep loaded off forces launch off and persists the explicit false override.
    rt.update(|s, tx| s.toggle_plugin_keep_loaded("demo-ui", tx));
    assert!(!rt.state.plugin_keep_loaded("demo-ui"));
    assert!(!rt.state.plugin_launch_on_startup("demo-ui"));
    assert_eq!(
        rt.state
            .local
            .plugin_launch_on_startup
            .get("demo-ui")
            .copied(),
        Some(false)
    );

    // The disabled UI row does not enable launch, and the app method rejects it too.
    rt.frame(1.0 / 60.0);
    assert!(rt.find("plugin-launch-on-startup-demo-ui").is_some());
    tap_key(&mut rt, "plugin-launch-on-startup-demo-ui");
    assert!(!rt.state.plugin_launch_on_startup("demo-ui"));
    rt.update(|s, tx| s.toggle_plugin_launch_on_startup("demo-ui", tx));
    assert!(!rt.state.plugin_launch_on_startup("demo-ui"));
    assert_eq!(
        rt.state
            .local
            .plugin_launch_on_startup
            .get("demo-ui")
            .copied(),
        Some(false)
    );

    // Re-enabling keep loaded keeps launch off until the user opts in again.
    rt.update(|s, tx| s.toggle_plugin_keep_loaded("demo-ui", tx));
    assert!(rt.state.plugin_keep_loaded("demo-ui"));
    assert!(!rt.state.plugin_launch_on_startup("demo-ui"));
    rt.update(|s, tx| s.toggle_plugin_launch_on_startup("demo-ui", tx));
    assert!(rt.state.plugin_launch_on_startup("demo-ui"));
    assert_eq!(
        rt.state
            .local
            .plugin_launch_on_startup
            .get("demo-ui")
            .copied(),
        Some(true)
    );

    // Two-step uninstall clears both overrides.
    rt.update(|s, tx| s.request_uninstall_plugin("demo-ui", tx));
    rt.update(|s, tx| s.request_uninstall_plugin("demo-ui", tx));
    assert!(!rt.state.local.plugin_keep_loaded.contains_key("demo-ui"));
    assert!(
        !rt.state
            .local
            .plugin_launch_on_startup
            .contains_key("demo-ui")
    );
}

#[test]
fn startup_preload_requests_enabled_launch_plugins_with_primary_view() {
    let (mut rt, host) = runtime();
    let spotify = {
        let mut plugin = settings_plugin_discovered();
        plugin.manifest.keep_loaded = true;
        plugin.manifest.launch_on_startup = true;
        plugin
    };
    let action_only = {
        let mut plugin = settings_plugin_discovered();
        plugin.manifest.id = "actions".into();
        plugin.manifest.name = "Actions".into();
        plugin.manifest.keep_loaded = true;
        plugin.manifest.launch_on_startup = true;
        plugin
            .manifest
            .commands
            .retain(|command| command.mode == runecall_plugin_proto::manifest::CommandMode::NoView);
        plugin
    };
    let override_on = {
        let mut plugin = settings_plugin_discovered();
        plugin.manifest.id = "override".into();
        plugin.manifest.name = "Override".into();
        plugin.manifest.keep_loaded = true;
        plugin.manifest.launch_on_startup = false;
        plugin
    };
    let non_keep = {
        let mut plugin = settings_plugin_discovered();
        plugin.manifest.id = "nonkeep".into();
        plugin.manifest.name = "Nonkeep".into();
        plugin.manifest.keep_loaded = false;
        plugin.manifest.launch_on_startup = true;
        plugin
    };
    let disabled = {
        let mut plugin = settings_plugin_discovered();
        plugin.manifest.id = "disabled".into();
        plugin.manifest.name = "Disabled".into();
        plugin.manifest.keep_loaded = true;
        plugin.manifest.launch_on_startup = true;
        plugin
    };
    host.set_discovered_plugins(
        vec![
            spotify,
            action_only.clone(),
            override_on,
            non_keep,
            disabled,
        ],
        Vec::new(),
    );
    rt.update(|s, _tx| {
        s.local.disabled_plugins = vec!["disabled".into()];
        s.local
            .plugin_launch_on_startup
            .insert("override".into(), true);
        s.reload_plugins();
    });

    let before = host.plugin_requests().len();
    rt.update(|s, _tx| s.start_plugin_startup_preload());
    let mut preloads: Vec<(String, Option<String>)> = host.plugin_requests()[before..]
        .iter()
        .filter_map(|request| match request {
            crate::plugins::PluginHostRequest::PreloadPlugin {
                plugin_id,
                command_id,
            } => Some((plugin_id.clone(), command_id.clone())),
            _ => None,
        })
        .collect();
    preloads.sort();
    assert_eq!(
        preloads,
        vec![
            ("actions".into(), None),
            ("demo-ui".into(), Some("search".into())),
            ("override".into(), Some("search".into())),
        ]
    );

    // Explicit false overrides the manifest default on the next startup.
    rt.update(|s, _tx| {
        s.local
            .plugin_launch_on_startup
            .insert("demo-ui".into(), false);
    });
    let before = host.plugin_requests().len();
    rt.update(|s, _tx| s.start_plugin_startup_preload());
    let preloads: Vec<(String, Option<String>)> = host.plugin_requests()[before..]
        .iter()
        .filter_map(|request| match request {
            crate::plugins::PluginHostRequest::PreloadPlugin {
                plugin_id,
                command_id,
            } => Some((plugin_id.clone(), command_id.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        preloads,
        vec![
            ("actions".into(), None),
            ("override".into(), Some("search".into())),
        ]
    );
}

#[test]
fn changing_manifest_keep_loaded_triggers_worker_reload() {
    let (mut rt, host) = runtime();
    let mut plugin = settings_plugin_discovered();
    plugin.manifest.keep_loaded = false;
    host.set_discovered_plugins(vec![plugin.clone()], Vec::new());
    rt.update(|s, _tx| s.reload_plugins());
    let before = reload_request_count(&host);

    plugin.manifest.keep_loaded = true;
    host.set_discovered_plugins(vec![plugin], Vec::new());
    rt.update(|s, _tx| s.reload_plugins());
    assert_eq!(reload_request_count(&host), before + 1);
}

#[test]
fn changing_manifest_launch_on_startup_triggers_worker_reload() {
    let (mut rt, host) = runtime();
    let mut plugin = settings_plugin_discovered();
    plugin.manifest.keep_loaded = true;
    plugin.manifest.launch_on_startup = false;
    host.set_discovered_plugins(vec![plugin.clone()], Vec::new());
    rt.update(|s, _tx| s.reload_plugins());
    let before = reload_request_count(&host);

    plugin.manifest.launch_on_startup = true;
    host.set_discovered_plugins(vec![plugin], Vec::new());
    rt.update(|s, _tx| s.reload_plugins());
    assert_eq!(reload_request_count(&host), before + 1);
}
