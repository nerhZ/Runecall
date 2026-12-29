use super::*;

#[test]
fn plugin_auto_loading_preserves_newer_query_and_redispatches_when_has_more() {
    use runecall_plugin_proto::ui::{
        ListItem, ListSection, ListView, NavDirective, RenderFrame, View,
    };

    let (mut rt, host) = runtime();
    open_demo_plugin(&mut rt);

    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "playlist".into(),
                title: "Playlist".into(),
                client_filtering: true,
                has_more: true,
                next_cursor: Some("50".into()),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "t1".into(),
                        title: "Alpha Song".into(),
                        ..ListItem::default()
                    }],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );

    // First query starts auto_loading.
    let before = host.plugin_requests().len();
    rt.update(|s, tx| {
        s.search.query = rune::TextEdit::new("a");
        s.on_plugin_query_changed(tx);
    });
    let gen1 = rt.state.plugins.view.as_ref().unwrap().generation;
    assert!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .auto_loading
    );
    assert_eq!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .auto_loading_query
            .as_deref(),
        Some("a")
    );

    // Second keystroke while in-flight coalesces locally without bumping generation.
    rt.update(|s, tx| {
        s.search.query = rune::TextEdit::new("ab");
        s.on_plugin_query_changed(tx);
    });
    assert_eq!(rt.state.plugins.view.as_ref().unwrap().generation, gen1);
    assert_eq!(host.plugin_requests()[before..].len(), 1);

    // Stale search_text in the returning frame must not overwrite "ab", and has_more: true
    // must trigger a single non-debounced re-dispatch for "ab".
    send_demo_frame(
        &mut rt,
        gen1,
        RenderFrame {
            nav: NavDirective::Replace,
            search_text: Some("a".into()),
            view: Some(View::List(ListView {
                id: "playlist".into(),
                title: "Playlist".into(),
                client_filtering: true,
                has_more: true,
                next_cursor: Some("100".into()),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "t1".into(),
                        title: "Alpha Song".into(),
                        ..ListItem::default()
                    }],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );
    assert_eq!(rt.state.search.query.text, "ab");
    assert_eq!(
        rt.state.plugins.view.as_ref().unwrap().top().unwrap().query,
        "ab"
    );
    let gen2 = rt.state.plugins.view.as_ref().unwrap().generation;
    assert_eq!(gen2, gen1 + 1);
    let reqs = host.plugin_requests();
    assert_eq!(reqs[before..].len(), 2);
    assert!(matches!(
        &reqs[before + 1],
        crate::plugins::PluginHostRequest::EventSearchChanged { params, debounce: false, .. }
            if params.query == "ab" && params.view_id == "playlist"
    ));

    // Type "abc" while gen2 is in-flight, then finish with has_more: false:
    // query must still be preserved, and no extra RPC should be dispatched.
    rt.update(|s, tx| {
        s.search.query = rune::TextEdit::new("abc");
        s.on_plugin_query_changed(tx);
    });
    send_demo_frame(
        &mut rt,
        gen2,
        RenderFrame {
            nav: NavDirective::Replace,
            search_text: Some("ab".into()),
            view: Some(View::List(ListView {
                id: "playlist".into(),
                title: "Playlist".into(),
                client_filtering: true,
                has_more: false,
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "t1".into(),
                        title: "Alpha Song".into(),
                        ..ListItem::default()
                    }],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );
    assert_eq!(rt.state.search.query.text, "abc");
    assert_eq!(
        rt.state.plugins.view.as_ref().unwrap().top().unwrap().query,
        "abc"
    );
    assert_eq!(host.plugin_requests()[before..].len(), 2);
    assert!(
        !rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .auto_loading
    );
    assert_eq!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .auto_loading_query,
        None
    );
}

#[test]
fn plugin_ctrl_up_down_jumps_between_sections() {
    use runecall_plugin_proto::ui::{
        ListItem, ListSection, ListView, NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "search".into(),
                title: "Search".into(),
                sections: vec![
                    ListSection {
                        title: Some("Tracks".into()),
                        items: (0..2)
                            .map(|i| ListItem {
                                id: format!("t{i}"),
                                title: format!("Track {i}"),
                                ..ListItem::default()
                            })
                            .collect(),
                        ..ListSection::default()
                    },
                    ListSection {
                        title: Some("Albums".into()),
                        items: (0..3)
                            .map(|i| ListItem {
                                id: format!("a{i}"),
                                title: format!("Album {i}"),
                                ..ListItem::default()
                            })
                            .collect(),
                        ..ListSection::default()
                    },
                    ListSection {
                        title: Some("Artists".into()),
                        items: (0..2)
                            .map(|i| ListItem {
                                id: format!("ar{i}"),
                                title: format!("Artist {i}"),
                                ..ListItem::default()
                            })
                            .collect(),
                        ..ListSection::default()
                    },
                ],
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );
    let selected = |rt: &Runtime<AppState>| {
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .selected_index
    };
    assert_eq!(selected(&rt), 0);

    send(&mut rt, with_mods(Key::Down, ctrl()));
    assert_eq!(selected(&rt), 2);

    send(&mut rt, with_mods(Key::Down, ctrl()));
    assert_eq!(selected(&rt), 5);

    // From the second item of the last section, Ctrl+Down does not jump backward.
    rt.update(|s, _tx| {
        s.plugins
            .view
            .as_mut()
            .unwrap()
            .top_mut()
            .unwrap()
            .selected_index = 6;
    });
    send(&mut rt, with_mods(Key::Down, ctrl()));
    assert_eq!(selected(&rt), 6);

    send(&mut rt, with_mods(Key::Up, ctrl()));
    assert_eq!(selected(&rt), 2);

    send(&mut rt, with_mods(Key::Up, ctrl()));
    assert_eq!(selected(&rt), 0);
}

#[test]
fn plugin_toast_auto_dismiss_clears_matching_seq_only() {
    use runecall_plugin_proto::ui::{NavDirective, RenderFrame, Toast, ToastStyle};

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);

    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Noop,
            toast: Some(Toast {
                title: "First".into(),
                message: None,
                style: ToastStyle::Success,
            }),
            ..RenderFrame::default()
        },
    );
    assert!(rt.state.plugins.view.as_ref().unwrap().toast.is_some());

    // Simulate a second toast replacing the first; stale sequence clears nothing.
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Noop,
            toast: Some(Toast {
                title: "Second".into(),
                message: None,
                style: ToastStyle::Error,
            }),
            ..RenderFrame::default()
        },
    );
    rt.update(|s, tx| s.clear_plugin_toast_if_seq(1, tx));
    assert_eq!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .toast
            .as_ref()
            .map(|t| t.title.as_str()),
        Some("Second")
    );

    // Clearing with seq 2 removes the second toast.
    rt.update(|s, tx| s.clear_plugin_toast_if_seq(2, tx));
    assert!(rt.state.plugins.view.as_ref().unwrap().toast.is_none());
}

#[test]
fn plugin_auto_update_installs_same_permission_update_and_skips_dev() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    std::fs::create_dir_all(&plugins_dir).unwrap();
    let target = crate::plugins::marketplace::current_target_key();
    let registry = serde_json::json!({
        "schema_version": 1,
        "plugins": [
            {
                "id": "demo-auto",
                "name": "Demo Auto",
                "version": "1.1.0",
                "author": "Runecall / Nerhz",
                "verified": true,
                "permissions": {
                    "network": ["api.example.com"],
                    "clipboard": true
                },
                "artifacts": {
                    target: {
                        "url": "https://example.com/demo-auto-1.1.0.zip",
                        "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
                    }
                }
            },
            {
                "id": "demo-dev",
                "name": "Demo Dev",
                "version": "2.0.0",
                "author": "Runecall / Nerhz",
                "verified": true,
                "permissions": {},
                "artifacts": {
                    target: {
                        "url": "https://example.com/demo-dev-2.0.0.zip",
                        "sha256": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
                    }
                }
            }
        ]
    })
    .to_string();

    let (mut rt, host) = runtime();
    rt.update(|s, _tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = true;
        s.plugins.installed = vec![
            test_installed_plugin(
                "demo-auto",
                "Demo Auto",
                "1.0.0",
                false,
                runecall_plugin_proto::manifest::PermissionsSpec {
                    network: vec!["api.example.com".into()],
                    clipboard: true,
                    ..Default::default()
                },
            ),
            test_installed_plugin("demo-dev", "Demo Dev", "1.0.0", true, Default::default()),
        ];
        s.start_plugin_auto_update_check();
    });
    assert!(rt.state.plugins.updates.auto_update_check_active);
    assert_eq!(host.marketplace_registry_requests().len(), 1);

    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    let install_reqs = host.marketplace_install_requests();
    assert_eq!(install_reqs.len(), 1);
    assert_eq!(install_reqs[0].plugin_id, "demo-auto");
    assert_eq!(install_reqs[0].expected_version.as_deref(), Some("1.1.0"));
    assert_eq!(
        rt.state.plugins.updates.auto_update_active.as_deref(),
        Some("demo-auto")
    );
    assert!(rt.state.plugins.updates.permission_updates.is_empty());

    rt.update(|s, tx| {
        s.finish_marketplace_install("demo-auto".into(), Ok(plugins_dir.join("demo-auto")), tx);
    });
    assert!(rt.state.plugins.updates.auto_update_active.is_none());
    assert!(rt.state.plugins.marketplace.busy_plugin.is_none());
}

#[test]
fn plugin_auto_update_blocks_new_permissions_and_shows_review_banner() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let target = crate::plugins::marketplace::current_target_key();
    let registry = serde_json::json!({
        "schema_version": 1,
        "plugins": [
            {
                "id": "demo-perm",
                "name": "Demo Perm",
                "version": "1.2.0",
                "author": "Runecall / Nerhz",
                "verified": true,
                "permissions": {
                    "network": ["api.example.com"],
                    "fs_read": ["~/Documents"]
                },
                "artifacts": {
                    target: {
                        "url": "https://example.com/demo-perm-1.2.0.zip",
                        "sha256": "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc"
                    }
                }
            }
        ]
    })
    .to_string();

    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = true;
        s.plugins.installed = vec![test_installed_plugin(
            "demo-perm",
            "Demo Perm",
            "1.0.0",
            false,
            runecall_plugin_proto::manifest::PermissionsSpec {
                network: vec!["api.example.com".into()],
                ..Default::default()
            },
        )];
        s.show(tx);
        s.start_plugin_auto_update_check();
    });
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    rt.frame(1.0 / 60.0);

    // Must not auto-install when a new permission is requested.
    assert!(host.marketplace_install_requests().is_empty());
    assert_eq!(rt.state.plugins.updates.permission_updates.len(), 1);
    assert_eq!(
        rt.state.plugins.updates.permission_updates[0].added_permissions,
        vec!["Files read (~/Documents)"]
    );
    assert!(rt.find("plugin-permission-update-banner").is_some());
    assert!(rt.find("plugin-permission-banner-review").is_some());
    assert!(rt.find("plugin-permission-banner-dismiss").is_some());

    // Clicking Review opens Settings -> Plugins -> Marketplace with confirm review open.
    tap_key(&mut rt, "plugin-permission-banner-review");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.settings_ui.tab, crate::model::SettingsTab::Plugins);
    assert_eq!(
        rt.state.plugins.settings.subtab,
        crate::model::PluginSettingsSubTab::Marketplace
    );
    assert_eq!(
        rt.state.plugins.marketplace.confirm_install.as_deref(),
        Some("demo-perm")
    );
}

#[test]
fn plugin_auto_update_blocks_directory_preference_kind_change() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let target = crate::plugins::marketplace::current_target_key();
    // Registry candidate: same version bump, but vault_path flips from text to
    // directory and a $PREF_ fs_read root appears.
    let registry = serde_json::json!({
        "schema_version": 1,
        "plugins": [
            {
                "id": "dir-pref-demo",
                "name": "Dir Pref Demo",
                "version": "1.2.0",
                "author": "Runecall / Nerhz",
                "verified": true,
                "permissions": { "fs_read": ["$PREF_VAULT_PATH"] },
                "preferences": [
                    { "key": "vault_path", "title": "Vault", "kind": "directory" }
                ],
                "artifacts": {
                    target: {
                        "url": "https://example.com/dir-pref-demo-1.2.0.zip",
                        "sha256": "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc"
                    }
                }
            }
        ]
    })
    .to_string();

    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = true;
        // Installed v1.0.0: vault_path was a plain text preference, no fs_read root.
        let mut installed = dir_pref_plugin_discovered();
        installed.manifest.version = "1.0.0".into();
        installed.manifest.permissions.fs_read = Vec::new();
        installed.manifest.preferences[0].kind =
            runecall_plugin_proto::manifest::PreferenceKind::Text;
        installed.manifest.preferences[0].default = None;
        s.plugins.installed = vec![installed];
        s.show(tx);
        s.start_plugin_auto_update_check();
    });
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    rt.frame(1.0 / 60.0);

    // The kind change plus new root must hold back the auto-update and show a banner.
    assert!(
        host.marketplace_install_requests().is_empty(),
        "directory-preference kind change must not auto-install"
    );
    assert_eq!(rt.state.plugins.updates.permission_updates.len(), 1);
    let labels = &rt.state.plugins.updates.permission_updates[0].added_permissions;
    assert!(
        labels.iter().any(|label| label.contains("Files read")),
        "{labels:?}"
    );
    assert!(
        labels.iter().any(|label| label.contains("kind changed")),
        "{labels:?}"
    );
    assert!(rt.find("plugin-permission-update-banner").is_some());
}

#[test]
fn plugin_auto_update_respects_disabled_setting() {
    let (mut rt, host) = runtime();
    rt.update(|s, _tx| {
        s.settings.auto_update_plugins = false;
        s.plugins.installed = vec![test_installed_plugin(
            "demo-off",
            "Demo Off",
            "1.0.0",
            false,
            Default::default(),
        )];
        s.start_plugin_auto_update_check();
    });
    assert!(!rt.state.plugins.updates.auto_update_check_active);
    assert!(host.marketplace_registry_requests().is_empty());
}

#[test]
fn plugin_auto_update_skips_unverified_and_custom_registry() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let target = crate::plugins::marketplace::current_target_key();
    let registry = serde_json::json!({
        "schema_version": 1,
        "plugins": [
            {
                "id": "demo-unverified",
                "name": "Demo Unverified",
                "version": "1.1.0",
                "author": "Unknown Author",
                "verified": false,
                "permissions": {},
                "artifacts": {
                    target: {
                        "url": "https://example.com/demo-unverified-1.1.0.zip",
                        "sha256": "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd"
                    }
                }
            }
        ]
    })
    .to_string();

    // Unverified plugin on official registry must NOT auto-update.
    let (mut rt, host) = runtime();
    rt.update(|s, _tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = true;
        s.plugins.installed = vec![test_installed_plugin(
            "demo-unverified",
            "Demo Unverified",
            "1.0.0",
            false,
            Default::default(),
        )];
        s.start_plugin_auto_update_check();
    });
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    assert!(host.marketplace_install_requests().is_empty());

    // Even a verified plugin on a custom unsigned registry must NOT auto-update.
    let custom_registry = serde_json::json!({
        "schema_version": 1,
        "plugins": [
            {
                "id": "demo-custom",
                "name": "Demo Custom",
                "version": "1.1.0",
                "author": "Runecall / Nerhz",
                "verified": true,
                "permissions": {},
                "artifacts": {
                    target: {
                        "url": "https://example.com/demo-custom-1.1.0.zip",
                        "sha256": "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee"
                    }
                }
            }
        ]
    })
    .to_string();
    let (mut rt, host) = runtime();
    rt.update(|s, _tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = true;
        s.settings.plugin_registry_url = "https://example.com/custom-index.json".into();
        s.plugins.installed = vec![test_installed_plugin(
            "demo-custom",
            "Demo Custom",
            "1.0.0",
            false,
            Default::default(),
        )];
        s.start_plugin_auto_update_check();
    });
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(custom_registry), tx));
    assert!(host.marketplace_install_requests().is_empty());
}

#[test]
fn plugin_auto_update_revalidates_before_pumping_queued_install() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let target = crate::plugins::marketplace::current_target_key();
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = true;
        s.plugins.installed = vec![test_installed_plugin(
            "demo-recheck",
            "Demo Recheck",
            "1.0.0",
            false,
            Default::default(),
        )];
        // Simulate an already-queued ID whose registry metadata now adds a new permission.
        s.plugins
            .updates
            .auto_update_queue
            .push_back("demo-recheck".into());
        s.plugins.marketplace.plugins = vec![crate::plugins::marketplace::MarketplacePlugin {
            id: "demo-recheck".into(),
            name: "Demo Recheck".into(),
            version: "1.1.0".into(),
            author: "Runecall / Nerhz".into(),
            verified: true,
            permissions: runecall_plugin_proto::manifest::PermissionsSpec {
                clipboard: true,
                ..Default::default()
            },
            artifacts: std::collections::BTreeMap::from([(
                target.to_owned(),
                crate::plugins::marketplace::MarketplaceArtifact {
                    url: "https://example.com/demo-recheck-1.1.0.zip".into(),
                    sha256: "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff"
                        .into(),
                    size_bytes: None,
                },
            )]),
            ..Default::default()
        }];
        s.plugins.marketplace.busy_plugin = Some("other".into());
        s.finish_marketplace_install("other".into(), Ok(plugins_dir.join("other")), tx);
    });
    assert!(rt.state.plugins.updates.auto_update_queue.is_empty());
    assert!(host.marketplace_install_requests().is_empty());
    assert!(rt.state.plugins.updates.auto_update_active.is_none());
}

#[test]
fn plugin_auto_update_offline_startup_uses_cache_and_retries_marketplace() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let target = crate::plugins::marketplace::current_target_key();
    let cached = serde_json::json!({
        "schema_version": 1,
        "plugins": [
            {
                "id": "demo-cached",
                "name": "Demo Cached",
                "version": "1.2.0",
                "author": "Runecall / Nerhz",
                "verified": true,
                "permissions": {
                    "clipboard": true
                },
                "artifacts": {
                    target: {
                        "url": "https://example.com/demo-cached-1.2.0.zip",
                        "sha256": "1111111111111111111111111111111111111111111111111111111111111111"
                    }
                }
            }
        ]
    })
    .to_string();

    let (mut rt, host) = runtime();
    host.write_plugin_registry_cache(&cached).unwrap();
    rt.update(|s, _tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = true;
        s.plugins.installed = vec![test_installed_plugin(
            "demo-cached",
            "Demo Cached",
            "1.0.0",
            false,
            Default::default(),
        )];
        s.start_plugin_auto_update_check();
    });
    assert_eq!(host.marketplace_registry_requests().len(), 1);
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Err("offline".into()), tx));

    // Permission update from cache surfaces, nothing auto-installs, and Marketplace stays unloaded so it retries.
    assert!(host.marketplace_install_requests().is_empty());
    assert_eq!(rt.state.plugins.updates.permission_updates.len(), 1);
    assert_eq!(
        rt.state.plugins.updates.permission_updates[0].plugin_id,
        "demo-cached"
    );
    assert!(rt.state.plugins.marketplace.error.is_none());

    // Opening Settings -> Plugins -> Marketplace triggers a fresh fetch.
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
        s.set_plugin_settings_subtab(crate::model::PluginSettingsSubTab::Marketplace, tx);
    });
    assert_eq!(host.marketplace_registry_requests().len(), 2);
}

#[test]
fn manual_update_check_overrides_disabled_auto_update_for_verified_plugins() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let permissions = runecall_plugin_proto::manifest::PermissionsSpec {
        network: vec!["api.example.com".into()],
        clipboard: true,
        ..Default::default()
    };
    let registry = manual_update_registry("demo-manual", "1.1.0", true, permissions.clone());
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = false;
        s.plugins.installed = vec![test_installed_plugin(
            "demo-manual",
            "Demo Manual",
            "1.0.0",
            false,
            permissions.clone(),
        )];
        s.check_for_updates(tx);
        // Repeating the explicit action must not issue another registry request.
        s.check_for_updates(tx);
    });
    assert!(rt.state.plugins.updates.manual_update_check_active);
    assert_eq!(host.marketplace_registry_requests().len(), 1);

    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    let requests = host.marketplace_install_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].plugin_id, "demo-manual");
    let allowed = requests[0].max_allowed_surface.as_ref().unwrap();
    assert_eq!(allowed.permissions, permissions);
    assert_eq!(allowed.preferences, Some(Default::default()));
    assert_eq!(
        rt.state.plugins.updates.auto_update_active.as_deref(),
        Some("demo-manual")
    );
    assert!(rt.state.plugins.updates.permission_updates.is_empty());

    rt.update(|s, tx| {
        s.finish_marketplace_install(
            "demo-manual".into(),
            Ok(plugins_dir.join("demo-manual")),
            tx,
        );
    });
    assert!(rt.state.plugins.updates.auto_update_active.is_none());
    assert!(rt.state.plugins.updates.manual_update_ids.is_empty());
    assert!(rt.state.plugins.updates.auto_update_queue.is_empty());
}

#[test]
fn manual_update_check_never_installs_permission_increases_or_unverified_plugins() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let installed_permissions = runecall_plugin_proto::manifest::PermissionsSpec {
        network: vec!["api.example.com".into()],
        ..Default::default()
    };
    let mut candidate_permissions = installed_permissions.clone();
    candidate_permissions.fs_read.push("~/Documents".into());
    let registry = manual_update_registry("demo-permission", "1.2.0", true, candidate_permissions);
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = false;
        s.plugins.installed = vec![test_installed_plugin(
            "demo-permission",
            "Demo Permission",
            "1.0.0",
            false,
            installed_permissions,
        )];
        s.check_for_updates(tx);
    });
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    assert!(host.marketplace_install_requests().is_empty());
    assert_eq!(rt.state.plugins.updates.permission_updates.len(), 1);
    assert_eq!(
        rt.state.plugins.updates.permission_updates[0].added_permissions,
        vec!["Files read (~/Documents)"]
    );
    assert!(rt.state.plugins.updates.manual_update_ids.is_empty());
    assert_eq!(
        host.huds().last().map(|(title, _)| title.as_str()),
        Some("Plugin review required")
    );

    let registry = manual_update_registry("demo-unverified", "1.1.0", false, Default::default());
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = false;
        s.plugins.installed = vec![test_installed_plugin(
            "demo-unverified",
            "Demo Unverified",
            "1.0.0",
            false,
            Default::default(),
        )];
        s.check_for_updates(tx);
    });
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    assert!(host.marketplace_install_requests().is_empty());
    assert!(rt.state.plugins.updates.manual_update_ids.is_empty());
    assert_eq!(
        host.huds().last().map(|(title, _)| title.as_str()),
        Some("Plugin update check complete")
    );
    assert_eq!(
        rt.state
            .plugins
            .marketplace
            .status
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("No verified plugin updates to install")
    );
}

#[test]
fn manual_update_check_attaches_to_an_in_flight_auto_fetch() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let registry = manual_update_registry("demo-attached", "1.1.0", true, Default::default());
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = true;
        s.plugins.installed = vec![test_installed_plugin(
            "demo-attached",
            "Demo Attached",
            "1.0.0",
            false,
            Default::default(),
        )];
        s.start_plugin_auto_update_check();
        s.settings.auto_update_plugins = false;
        s.check_for_updates(tx);
    });
    assert_eq!(host.marketplace_registry_requests().len(), 1);
    assert!(rt.state.plugins.updates.manual_update_check_active);

    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    assert_eq!(host.marketplace_install_requests().len(), 1);
    assert_eq!(
        host.marketplace_install_requests()[0].plugin_id,
        "demo-attached"
    );
}

#[test]
fn manual_update_check_during_install_fetches_and_queues_until_completion() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let registry = manual_update_registry("demo-manual", "1.1.0", true, Default::default());
    let installed = test_installed_plugin(
        "demo-manual",
        "Demo Manual",
        "1.0.0",
        false,
        Default::default(),
    );
    let other = test_installed_plugin("other", "Other", "1.0.0", false, Default::default());
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = false;
        s.plugins.installed = vec![installed.clone(), other.clone()];
        s.plugins.marketplace.busy_plugin = Some("other".into());
        s.check_for_updates(tx);
        // A repeated explicit action coalesces with the same in-flight manual check.
        s.check_for_updates(tx);
    });

    assert!(rt.state.plugins.updates.manual_update_check_active);
    assert_eq!(host.marketplace_registry_requests().len(), 1);
    assert!(rt.state.plugins.marketplace.status.is_some());
    assert_eq!(
        rt.state
            .plugins
            .marketplace
            .status
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Checking verified plugin updates...")
    );

    // The registry can finish while the unrelated install is still running. Authorization is
    // retained, but the existing queue must not start a second install concurrently.
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    assert!(host.marketplace_install_requests().is_empty());
    assert!(
        rt.state
            .plugins
            .updates
            .manual_update_ids
            .contains("demo-manual")
    );
    assert_eq!(rt.state.plugins.updates.auto_update_queue.len(), 1);

    host.set_discovered_plugins(vec![installed.clone(), other.clone()], Vec::new());
    rt.update(|s, tx| {
        s.finish_marketplace_install("other".into(), Ok(plugins_dir.join("other")), tx);
    });
    assert_eq!(
        rt.state
            .plugins
            .marketplace
            .status
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Checking verified plugin updates...")
    );
    let requests = host.marketplace_install_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].plugin_id, "demo-manual");
    assert_eq!(
        rt.state.plugins.marketplace.busy_plugin.as_deref(),
        Some("demo-manual")
    );

    let updated = test_installed_plugin(
        "demo-manual",
        "Demo Manual",
        "1.1.0",
        false,
        Default::default(),
    );
    host.set_discovered_plugins(vec![updated, other.clone()], Vec::new());
    rt.update(|s, tx| {
        s.finish_marketplace_install(
            "demo-manual".into(),
            Ok(plugins_dir.join("demo-manual")),
            tx,
        );
    });
    assert!(rt.state.plugins.updates.auto_update_active.is_none());
    assert!(rt.state.plugins.marketplace.busy_plugin.is_none());
    assert!(rt.state.plugins.updates.manual_update_ids.is_empty());
    assert!(rt.state.plugins.updates.auto_update_queue.is_empty());
    assert!(rt.state.plugins.installed.iter().any(|plugin| {
        plugin.manifest.id == "demo-manual" && plugin.manifest.version == "1.1.0"
    }));
    assert!(rt.state.plugins.marketplace.status.is_none());
}

#[test]
fn manual_update_check_completes_when_install_finishes_before_registry() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let registry = manual_update_registry("demo-manual", "1.1.0", true, Default::default());
    let installed = test_installed_plugin(
        "demo-manual",
        "Demo Manual",
        "1.0.0",
        false,
        Default::default(),
    );
    let other = test_installed_plugin("other", "Other", "1.0.0", false, Default::default());
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = false;
        s.plugins.installed = vec![installed.clone(), other.clone()];
        s.plugins.marketplace.busy_plugin = Some("other".into());
        s.check_for_updates(tx);
    });

    assert!(rt.state.plugins.updates.manual_update_check_active);
    assert_eq!(host.marketplace_registry_requests().len(), 1);
    assert!(rt.state.plugins.marketplace.status.is_some());
    assert_eq!(
        rt.state
            .plugins
            .marketplace
            .status
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Checking verified plugin updates...")
    );

    // Finishing the install first must not cancel or consume the pending registry intent.
    host.set_discovered_plugins(vec![installed.clone(), other.clone()], Vec::new());
    rt.update(|s, tx| {
        s.finish_marketplace_install("other".into(), Ok(plugins_dir.join("other")), tx);
    });
    assert_eq!(
        rt.state
            .plugins
            .marketplace
            .status
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Checking verified plugin updates...")
    );
    assert!(host.marketplace_install_requests().is_empty());
    assert!(rt.state.plugins.updates.manual_update_check_active);
    assert!(rt.state.plugins.marketplace.busy_plugin.is_none());

    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    let requests = host.marketplace_install_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].plugin_id, "demo-manual");
    assert_eq!(
        rt.state.plugins.marketplace.busy_plugin.as_deref(),
        Some("demo-manual")
    );

    let updated = test_installed_plugin(
        "demo-manual",
        "Demo Manual",
        "1.1.0",
        false,
        Default::default(),
    );
    host.set_discovered_plugins(vec![updated, other.clone()], Vec::new());
    rt.update(|s, tx| {
        s.finish_marketplace_install(
            "demo-manual".into(),
            Ok(plugins_dir.join("demo-manual")),
            tx,
        );
    });
    assert!(rt.state.plugins.updates.auto_update_active.is_none());
    assert!(rt.state.plugins.marketplace.busy_plugin.is_none());
    assert!(rt.state.plugins.updates.manual_update_ids.is_empty());
    assert!(rt.state.plugins.updates.auto_update_queue.is_empty());
    assert!(rt.state.plugins.marketplace.status.is_none());
}

#[test]
fn manual_update_status_drains_after_auto_queue_completion() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let registry = manual_update_registry_pair("demo-a", "demo-b", "1.1.0");
    let first = test_installed_plugin("demo-a", "Demo A", "1.0.0", false, Default::default());
    let second = test_installed_plugin("demo-b", "Demo B", "1.0.0", false, Default::default());
    let (mut rt, host) = runtime();

    // Start the ordinary automatic queue: A is active and B is waiting.
    rt.update(|s, _tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = true;
        s.plugins.installed = vec![first.clone(), second.clone()];
        s.start_plugin_auto_update_check();
    });
    assert_eq!(host.marketplace_registry_requests().len(), 1);
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry.clone()), tx));
    assert_eq!(
        rt.state.plugins.marketplace.busy_plugin.as_deref(),
        Some("demo-a")
    );
    assert_eq!(rt.state.plugins.updates.auto_update_queue.len(), 1);
    assert_eq!(host.marketplace_install_requests().len(), 1);

    // The explicit check overlaps A and attaches a second registry fetch.
    rt.update(|s, tx| s.check_for_updates(tx));
    assert!(rt.state.plugins.updates.manual_update_check_active);
    assert_eq!(host.marketplace_registry_requests().len(), 2);
    assert_eq!(
        rt.state
            .plugins
            .marketplace
            .status
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Checking verified plugin updates...")
    );
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    assert_eq!(host.marketplace_install_requests().len(), 1);
    assert!(
        rt.state
            .plugins
            .updates
            .manual_update_ids
            .contains("demo-a")
    );
    assert!(
        rt.state
            .plugins
            .updates
            .manual_update_ids
            .contains("demo-b")
    );
    assert_eq!(
        rt.state
            .plugins
            .marketplace
            .status
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Checking verified plugin updates...")
    );

    // A completes as an automatic/manual-authorized install; B must remain pending and the
    // in-progress notice must remain until B drains.
    let first_updated =
        test_installed_plugin("demo-a", "Demo A", "1.1.0", false, Default::default());
    host.set_discovered_plugins(vec![first_updated.clone(), second.clone()], Vec::new());
    rt.update(|s, tx| {
        s.finish_marketplace_install("demo-a".into(), Ok(plugins_dir.join("demo-a")), tx);
    });
    assert_eq!(host.marketplace_install_requests().len(), 2);
    assert_eq!(
        rt.state.plugins.marketplace.busy_plugin.as_deref(),
        Some("demo-b")
    );
    assert_eq!(
        rt.state
            .plugins
            .marketplace
            .status
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Checking verified plugin updates...")
    );

    let second_updated =
        test_installed_plugin("demo-b", "Demo B", "1.1.0", false, Default::default());
    host.set_discovered_plugins(vec![first_updated, second_updated], Vec::new());
    rt.update(|s, tx| {
        s.finish_marketplace_install("demo-b".into(), Ok(plugins_dir.join("demo-b")), tx);
    });
    assert!(rt.state.plugins.updates.auto_update_active.is_none());
    assert!(rt.state.plugins.marketplace.busy_plugin.is_none());
    assert!(rt.state.plugins.updates.manual_update_ids.is_empty());
    assert!(rt.state.plugins.updates.auto_update_queue.is_empty());
    assert!(rt.state.plugins.marketplace.status.is_none());
}

#[test]
fn manual_update_check_error_clears_busy_status() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let installed = test_installed_plugin(
        "demo-manual",
        "Demo Manual",
        "1.0.0",
        false,
        Default::default(),
    );
    let other = test_installed_plugin("other", "Other", "1.0.0", false, Default::default());
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = false;
        s.plugins.installed = vec![installed, other];
        s.plugins.marketplace.busy_plugin = Some("other".into());
        s.check_for_updates(tx);
    });
    assert_eq!(
        rt.state
            .plugins
            .marketplace
            .status
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Checking verified plugin updates...")
    );

    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Err("offline".into()), tx));
    assert!(rt.state.plugins.marketplace.error.is_some());
    assert!(rt.state.plugins.marketplace.status.is_none());
    assert!(host.marketplace_install_requests().is_empty());
}

#[test]
fn manual_update_check_no_updates_replaces_busy_status() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let registry = manual_update_registry("demo-manual", "1.0.0", true, Default::default());
    let installed = test_installed_plugin(
        "demo-manual",
        "Demo Manual",
        "1.0.0",
        false,
        Default::default(),
    );
    let other = test_installed_plugin("other", "Other", "1.0.0", false, Default::default());
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = false;
        s.plugins.installed = vec![installed, other];
        s.plugins.marketplace.busy_plugin = Some("other".into());
        s.check_for_updates(tx);
    });
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    assert_eq!(
        rt.state
            .plugins
            .marketplace
            .status
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("No verified plugin updates to install")
    );
    assert!(host.marketplace_install_requests().is_empty());
}

#[test]
fn no_update_notice_does_not_survive_into_a_later_check_that_installs() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let no_updates = manual_update_registry("demo-manual", "1.0.0", true, Default::default());
    let found_update = manual_update_registry("demo-manual", "1.1.0", true, Default::default());
    let installed = test_installed_plugin(
        "demo-manual",
        "Demo Manual",
        "1.0.0",
        false,
        Default::default(),
    );
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = false;
        s.plugins.installed = vec![installed];
        s.check_for_updates(tx);
    });
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(no_updates), tx));
    assert_eq!(
        rt.state
            .plugins
            .marketplace
            .status
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("No verified plugin updates to install")
    );

    // Start a later check and capture each status before asserting the whole sequence. This
    // keeps the before-fix evidence for the start, registry, and final install states together.
    rt.update(|s, tx| s.check_for_updates(tx));
    let after_start = rt.state.plugins.marketplace.status.clone();
    assert!(rt.state.plugins.updates.manual_update_check_active);
    assert_eq!(host.marketplace_registry_requests().len(), 2);
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(found_update), tx));
    let after_registry = rt.state.plugins.marketplace.status.clone();
    assert_eq!(host.marketplace_install_requests().len(), 1);
    assert_eq!(
        host.marketplace_install_requests()[0].plugin_id,
        "demo-manual"
    );

    let updated = test_installed_plugin(
        "demo-manual",
        "Demo Manual",
        "1.1.0",
        false,
        Default::default(),
    );
    host.set_discovered_plugins(vec![updated], Vec::new());
    rt.update(|s, tx| {
        s.finish_marketplace_install(
            "demo-manual".into(),
            Ok(plugins_dir.join("demo-manual")),
            tx,
        );
    });
    let after_install = rt.state.plugins.marketplace.status.clone();
    assert!(rt.state.plugins.updates.auto_update_active.is_none());
    assert!(rt.state.plugins.marketplace.busy_plugin.is_none());
    assert!(rt.state.plugins.updates.manual_update_ids.is_empty());
    assert!(rt.state.plugins.updates.auto_update_queue.is_empty());
    assert_eq!(
        (after_start, after_registry, after_install),
        (None, None, None),
        "a prior no-update notice must be retired when a later check finds and installs an update"
    );
}

#[test]
fn manual_terminal_error_is_retired_by_a_later_check() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let found_update = manual_update_registry("demo-manual", "1.1.0", true, Default::default());
    let no_updates = manual_update_registry("demo-manual", "1.0.0", true, Default::default());
    let installed = test_installed_plugin(
        "demo-manual",
        "Demo Manual",
        "1.0.0",
        false,
        Default::default(),
    );
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = false;
        s.plugins.installed = vec![installed];
        s.check_for_updates(tx);
    });
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(found_update), tx));
    assert_eq!(host.marketplace_install_requests().len(), 1);
    rt.update(|s, tx| {
        s.finish_marketplace_install("demo-manual".into(), Err("boom".into()), tx);
    });
    assert_eq!(
        rt.state
            .plugins
            .marketplace
            .status
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Could not install demo-manual: boom")
    );

    rt.update(|s, tx| s.check_for_updates(tx));
    let after_start = rt.state.plugins.marketplace.status.clone();
    assert!(rt.state.plugins.updates.manual_update_check_active);
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(no_updates), tx));
    let after_no_update = rt.state.plugins.marketplace.status.clone();
    assert_eq!(host.marketplace_install_requests().len(), 1);
    assert_eq!(after_start, None, "the prior manual error must be retired");
    assert_eq!(
        after_no_update.as_ref().map(|notice| notice.text.as_str()),
        Some("No verified plugin updates to install"),
        "the current check must keep its own no-update success notice"
    );
}

#[test]
fn new_manual_check_preserves_newer_unrelated_notice() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let no_updates = manual_update_registry("demo-manual", "1.0.0", true, Default::default());
    let installed = test_installed_plugin(
        "demo-manual",
        "Demo Manual",
        "1.0.0",
        false,
        Default::default(),
    );
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = false;
        s.plugins.installed = vec![installed];
        s.check_for_updates(tx);
    });
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(no_updates), tx));
    assert_eq!(
        rt.state
            .plugins
            .marketplace
            .status
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("No verified plugin updates to install")
    );

    let unrelated = crate::model::Notice::info("Unrelated Marketplace notice");
    rt.update(|s, _tx| s.plugins.marketplace.status = Some(unrelated.clone()));
    rt.update(|s, tx| s.check_for_updates(tx));
    assert_eq!(
        rt.state.plugins.marketplace.status,
        Some(unrelated),
        "retiring an older manual notice must not erase a newer unrelated notice"
    );
}
