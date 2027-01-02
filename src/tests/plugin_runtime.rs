use super::*;

#[test]
fn plugin_view_is_loading_preserved_on_noop_and_respected_on_replace() {
    use runecall_plugin_proto::ui::{ListView, NavDirective, RenderFrame, Toast, View};

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "loading-list".into(),
                title: "Loading".into(),
                is_loading: true,
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    assert!(rt.state.plugins.view.as_ref().unwrap().loading);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Noop,
            view: None,
            toast: Some(Toast {
                title: "Working".into(),
                ..Toast::default()
            }),
            search_text: None,
            status_bar: None,
        },
    );
    assert!(rt.state.plugins.view.as_ref().unwrap().loading);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "loading-list".into(),
                title: "Done".into(),
                is_loading: false,
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    assert!(!rt.state.plugins.view.as_ref().unwrap().loading);
}

#[test]
fn plugin_viz_phase_survives_view_replacement_and_reopen() {
    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    rt.update(|s, _tx| s.plugins.viz_phase = 7);
    rt.update(|s, tx| s.exit_plugin_view(tx));
    assert!(rt.state.plugins.view.is_none());
    open_demo_plugin(&mut rt);
    assert_eq!(rt.state.plugins.viz_phase, 7);
}

#[test]
fn plugin_artwork_negative_cache_and_lru_eviction() {
    use crate::plugins::artwork::PluginArtworkResult;

    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.finish_plugin_artwork(
            PluginArtworkResult {
                generation: s.plugins.artwork_generation,
                lifecycle: crate::plugins::artwork::ArtworkLifecycle::Plugin,
                key: "missing-art".into(),
                pixels: None,
            },
            tx,
        );
    });
    rt.update(|s, tx| {
        for i in 0..260 {
            s.finish_plugin_artwork(
                PluginArtworkResult {
                    generation: s.plugins.artwork_generation,
                    lifecycle: crate::plugins::artwork::ArtworkLifecycle::Plugin,
                    key: format!("art-{i}"),
                    pixels: Some((1, 1, vec![255, 0, 0, 255])),
                },
                tx,
            );
        }
    });
    assert_eq!(rt.state.plugins.artwork.len(), 256);
    assert!(!rt.state.plugins.artwork.contains_key("art-0"));
    assert!(!rt.state.plugins.artwork.contains_key("art-3"));
    assert!(rt.state.plugins.artwork.contains_key("art-4"));
    assert!(rt.state.plugins.artwork.contains_key("art-259"));
    assert_eq!(rt.state.plugins.artwork_bytes, 256 * 4);
    assert_eq!(rt.state.plugins.artwork_sizes.len(), 256);
    assert_eq!(rt.state.plugins.artwork_order_len(), 256);

    // An oversized entry above the 48 MiB cap must be skipped without evicting cached entries.
    rt.update(|s, tx| {
        s.finish_plugin_artwork(
            PluginArtworkResult {
                generation: s.plugins.artwork_generation,
                lifecycle: crate::plugins::artwork::ArtworkLifecycle::Plugin,
                key: "oversized".into(),
                pixels: Some((
                    1,
                    1,
                    vec![0u8; crate::app::PluginsState::MAX_CACHED_ARTWORK_BYTES + 4],
                )),
            },
            tx,
        );
    });
    assert!(!rt.state.plugins.artwork.contains_key("oversized"));
    assert_eq!(rt.state.plugins.artwork.len(), 256);
    assert_eq!(rt.state.plugins.artwork_bytes, 256 * 4);
    assert!(rt.state.plugins.artwork.contains_key("art-4"));
    assert!(rt.state.plugins.artwork.contains_key("art-259"));
}

#[test]
fn apply_demo_clears_all_artwork_companion_collections() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.plugins.insert_artwork(
            "demo-old".into(),
            rune::Pixels::from_rgba(1, 1, vec![1, 2, 3, 255]),
            4,
        );
        s.plugins.artwork_pending.insert("pending-old".into());
        s.plugins.artwork_failed.insert("failed-old".into());
        crate::fixtures::apply_demo(s);
    });
    assert!(rt.state.plugins.artwork.is_empty());
    assert!(rt.state.plugins.artwork_sizes.is_empty());
    assert_eq!(rt.state.plugins.artwork_bytes, 0);
    assert_eq!(rt.state.plugins.artwork_order_len(), 0);
    assert!(rt.state.plugins.artwork_pending.is_empty());
    assert!(rt.state.plugins.artwork_failed.is_empty());
}

#[test]
fn plugin_grid_scene_tracks_artwork_accounting() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        crate::fixtures::scene_plugin_grid(s);
    });
    assert!(!rt.state.plugins.artwork.is_empty());
    assert_eq!(
        rt.state.plugins.artwork_sizes.len(),
        rt.state.plugins.artwork.len()
    );
    assert_eq!(
        rt.state.plugins.artwork_order_len(),
        rt.state.plugins.artwork.len()
    );
    assert!(rt.state.plugins.artwork_bytes > 0);
    let expected: usize = rt.state.plugins.artwork_sizes.values().sum();
    assert_eq!(rt.state.plugins.artwork_bytes, expected);
}

#[test]
fn plugin_root_search_usage_boost_pinned_and_commands_scope() {
    use crate::plugins::DiscoveredPlugin;
    use runecall_plugin_proto::manifest::{
        CommandMode, CommandSpec, ExecutableSpec, PermissionsSpec, PluginManifest,
    };

    let plugin = DiscoveredPlugin {
        manifest: PluginManifest {
            id: "spotify".into(),
            name: "Spotify".into(),
            version: "0.1.0".into(),
            protocol: runecall_plugin_proto::PROTOCOL_VERSION,
            description: "Music control".into(),
            author: "Tester".into(),
            homepage: None,
            icon: None,
            executable: ExecutableSpec::Single("spotify.exe".into()),
            commands: vec![
                CommandSpec {
                    id: "library".into(),
                    title: "Spotify Library".into(),
                    subtitle: None,
                    mode: CommandMode::View,
                    keyword: Some("sp".into()),
                    keywords: Vec::new(),
                    placeholder: None,
                    icon: None,
                    default_hotkey: None,
                },
                CommandSpec {
                    id: "toggle-play".into(),
                    title: "Play Pause Spotify".into(),
                    subtitle: None,
                    mode: CommandMode::NoView,
                    keyword: None,
                    keywords: Vec::new(),
                    placeholder: None,
                    icon: None,
                    default_hotkey: None,
                },
            ],
            preferences: Vec::new(),
            permissions: PermissionsSpec::default(),
            keep_loaded: false,
            launch_on_startup: false,
        },
        plugin_dir: std::path::PathBuf::from("."),
        executable_path: std::path::PathBuf::from("spotify.exe"),
        is_dev: false,
    };

    let (mut rt, _host) = runtime();
    rt.state.usage = Usage::default();
    rt.state.plugins.installed = vec![plugin];
    rt.state.local.pinned.push("plugin:spotify:library".into());
    rt.state
        .usage
        .record("plugin:spotify:toggle-play", rt.state.now);
    rt.state.invalidate_snapshot();

    // Idle suggestions include pinned plugin command and recent NoView plugin command.
    rt.update(|s, _tx| s.recompute(true));
    assert!(rt.state.search.results.iter().any(|row| {
        row.id == "plugin:spotify:library" && row.section == crate::model::Section::Pinned
    }));
    assert!(rt.state.search.results.iter().any(|row| {
        row.id == "plugin:spotify:toggle-play" && row.section == crate::model::Section::Recent
    }));

    // Commands scope surfaces NoView plugin commands.
    rt.update(|s, tx| s.set_scope(Scope::Commands, tx));
    rt.update(|s, _tx| s.recompute(true));
    assert!(
        rt.state
            .search
            .results
            .iter()
            .any(|row| row.id == "plugin:spotify:toggle-play")
    );
    assert!(
        !rt.state
            .search
            .results
            .iter()
            .any(|row| row.id == "plugin:spotify:library")
    );
}

#[test]
fn keyword_auto_entry_and_prompt_rows_record_canonical_usage_for_recents() {
    use crate::plugins::DiscoveredPlugin;
    use runecall_plugin_proto::manifest::{
        CommandMode, CommandSpec, ExecutableSpec, PermissionsSpec, PluginManifest,
    };

    let steam = DiscoveredPlugin {
        manifest: PluginManifest {
            id: "steam".into(),
            name: "Steam".into(),
            version: "0.1.0".into(),
            protocol: runecall_plugin_proto::PROTOCOL_VERSION,
            description: "Steam library".into(),
            author: "Tester".into(),
            homepage: None,
            icon: None,
            executable: ExecutableSpec::Single("steam.exe".into()),
            commands: vec![CommandSpec {
                id: "library".into(),
                title: "Steam Library".into(),
                subtitle: None,
                mode: CommandMode::View,
                keyword: Some("ste".into()),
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
        plugin_dir: std::path::PathBuf::from("."),
        executable_path: std::path::PathBuf::from("steam.exe"),
        is_dev: false,
    };

    let (mut rt, _host) = runtime();
    rt.state.usage = Usage::default();
    rt.state.plugins.installed = vec![steam];
    rt.state.invalidate_snapshot();

    // Auto-entering a plugin via keyword prefix records canonical plugin usage.
    rt.update(|s, tx| {
        s.search.query = rune::TextEdit::new("ste ");
        s.on_query_changed(tx);
    });
    assert_eq!(rt.state.overlays.subview, Some(SubView::Plugin));
    rt.update(|s, tx| {
        s.exit_plugin_view(tx);
        s.recompute(true);
    });
    assert_eq!(rt.state.search.results[0].id, "plugin:steam:library");
    assert_eq!(
        rt.state.search.results[0].section,
        crate::model::Section::Recent
    );

    // Advance clock by 1s and auto-enter Files view via `f `.
    rt.state.now += 1;
    rt.update(|s, tx| {
        s.search.query = rune::TextEdit::new("f ");
        s.on_query_changed(tx);
    });
    assert_eq!(rt.state.search.scope, Scope::Files);
    rt.update(|s, tx| {
        s.back_to_all(tx);
        s.recompute(true);
    });
    assert_eq!(rt.state.search.results[0].id, "view:files");
    assert_eq!(
        rt.state.search.results[0].section,
        crate::model::Section::Recent
    );
    assert_eq!(rt.state.search.results[1].id, "plugin:steam:library");
    assert!(
        rt.state
            .search
            .results
            .iter()
            .filter(|row| row.id == "view:files")
            .count()
            == 1,
        "view:files must not be duplicated in Tools & Views"
    );
}

#[test]
fn plugin_form_survives_hide_and_reopen_while_escape_still_exits() {
    use runecall_plugin_proto::ui::{
        FormField, FormFieldKind, FormView, NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    rt.update(|s, _| {
        let mut p = settings_plugin_discovered();
        p.manifest.id = "demo".into();
        p.manifest.permissions.clipboard = true;
        s.plugins.installed.push(p);
    });
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::Form(FormView {
                id: "setup-form".into(),
                title: "Setup".into(),
                fields: vec![FormField {
                    id: "client_id".into(),
                    label: "Client ID".into(),
                    required: true,
                    kind: FormFieldKind::Text {
                        value: String::new(),
                        placeholder: None,
                    },
                    ..FormField::default()
                }],
                ..FormView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    rt.update(|s, tx| {
        if let Some(edit) = s
            .plugins
            .view
            .as_mut()
            .and_then(|view| view.form_edits.get_mut("client_id"))
        {
            edit.text = "my-client-id".into();
        }
        s.on_plugin_form_field_changed("client_id", tx);
    });
    rt.update(|s, tx| s.hide(tx));
    assert!(!rt.state.visible);
    assert_eq!(rt.state.overlays.subview, Some(SubView::Plugin));
    assert_eq!(
        rt.state.plugins.view.as_ref().unwrap().form_edits["client_id"].text,
        "my-client-id"
    );

    rt.update(|s, tx| s.show(tx));
    assert!(rt.state.visible);
    assert_eq!(rt.state.overlays.subview, Some(SubView::Plugin));
    assert!(!rt.state.search.query.focused);
    assert_eq!(
        rt.state.plugins.view.as_ref().unwrap().form_edits["client_id"].text,
        "my-client-id"
    );

    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.subview, None);
    assert!(rt.state.plugins.view.is_none());
}

#[test]
fn plugin_form_renders_inline_non_destructive_actions_and_hides_destructive_ones() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, ConfirmDialog, FormView, NavDirective,
        RenderFrame, Tone, View,
    };

    let copy_action = Action {
        id: "copy-redirect".into(),
        title: "Copy Redirect URI".into(),
        tone: Tone::Neutral,
        kind: ActionKind::CopyText {
            text: "http://127.0.0.1:43821/callback".into(),
            conceal: false,
        },
        ..Action::default()
    };
    let open_dash = Action {
        id: "open-dash".into(),
        title: "Open Spotify Dashboard".into(),
        tone: Tone::Accent,
        kind: ActionKind::OpenUri {
            uri: "https://developer.spotify.com/dashboard".into(),
        },
        ..Action::default()
    };
    let disconnect = Action {
        id: "disconnect".into(),
        title: "Disconnect Spotify".into(),
        tone: Tone::Danger,
        confirm: Some(ConfirmDialog {
            title: "Disconnect?".into(),
            destructive: true,
            ..ConfirmDialog::default()
        }),
        kind: ActionKind::Callback {
            payload: serde_json::Value::Null,
        },
        ..Action::default()
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    rt.update(|s, _| {
        let mut p = settings_plugin_discovered();
        p.manifest.id = "demo".into();
        p.manifest.permissions.clipboard = true;
        s.plugins.installed.push(p);
    });
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::Form(FormView {
                id: "setup-form".into(),
                title: "Setup".into(),
                actions: Some(ActionPanel {
                    sections: vec![ActionSection {
                        title: None,
                        actions: vec![copy_action.clone(), open_dash, disconnect],
                    }],
                }),
                ..FormView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    rt.frame(1.0 / 60.0);

    assert!(rt.find("plugin-form-action-copy-redirect").is_some());
    assert!(rt.find("plugin-form-action-open-dash").is_some());
    assert!(rt.find("plugin-form-action-disconnect").is_none());

    rt.update(|s, tx| s.invoke_plugin_form_action(copy_action, tx));
    let toast = rt
        .state
        .plugins
        .view
        .as_ref()
        .unwrap()
        .toast
        .as_ref()
        .expect("toast after copy action");
    assert_eq!(toast.title, "Copied");
}

#[test]
fn plugin_status_bar_renders_and_handles_alt_shortcuts() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, IconRef, IconSource, ListItem, ListSection, ListView, NavDirective,
        RenderFrame, StatusActivity, StatusBar, StatusBarUpdate, View,
    };

    let (mut rt, host) = runtime();
    open_demo_plugin(&mut rt);
    let bar = StatusBar {
        icon: Some(IconRef {
            source: IconSource::Named("music".into()),
            tint: None,
            rounded: true,
        }),
        title: "Now Track".into(),
        subtitle: Some("Artist".into()),
        badge: None,
        progress: Some(0.5),
        progress_per_sec: Some(0.01),
        elapsed_secs: Some(60),
        total_secs: Some(180),
        activity: Some(StatusActivity::Equalizer { active: true }),
        actions: vec![
            Action {
                id: "toggle".into(),
                title: "Pause".into(),
                icon: Some(IconRef {
                    source: IconSource::Named("pause".into()),
                    tint: None,
                    rounded: false,
                }),
                shortcut: Some("Alt+1".into()),
                kind: ActionKind::Callback {
                    payload: serde_json::json!({"op": "toggle"}),
                },
                ..Action::default()
            },
            Action {
                id: "prev".into(),
                title: "Previous".into(),
                icon: Some(IconRef {
                    source: IconSource::Named("skip-back".into()),
                    tint: None,
                    rounded: false,
                }),
                shortcut: Some("Alt+2".into()),
                kind: ActionKind::Callback {
                    payload: serde_json::json!({"op": "prev"}),
                },
                ..Action::default()
            },
            Action {
                id: "next".into(),
                title: "Next".into(),
                icon: Some(IconRef {
                    source: IconSource::Named("skip-forward".into()),
                    tint: None,
                    rounded: false,
                }),
                shortcut: Some("Alt+3".into()),
                kind: ActionKind::Callback {
                    payload: serde_json::json!({"op": "next"}),
                },
                ..Action::default()
            },
        ],
    };
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "home".into(),
                title: "Home".into(),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "item-1".into(),
                        title: "Alpha".into(),
                        ..ListItem::default()
                    }],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            status_bar: Some(StatusBarUpdate::Set(bar)),
            ..RenderFrame::default()
        },
    );
    rt.frame(1.0 / 60.0);

    assert!(rt.find("plugin-status-bar").is_some());
    assert!(rt.find("plugin-status-action-0").is_some());
    assert!(rt.find("plugin-status-action-1").is_some());
    assert!(rt.find("plugin-status-action-2").is_some());

    // Ticker advances equalizer phase and smooth progress offset.
    let phase_before = rt.state.plugins.viz_phase;
    let offset_before = rt
        .state
        .plugins
        .view
        .as_ref()
        .unwrap()
        .status_bar_progress_offset;
    rt.update(|s, tx| s.tick_plugin_status_viz(tx));
    assert_eq!(rt.state.plugins.viz_phase, phase_before.wrapping_add(1));
    assert!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .status_bar_progress_offset
            > offset_before
    );
    for _ in 0..33 {
        rt.update(|s, tx| s.tick_plugin_status_viz(tx));
    }
    assert_eq!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .effective_status_time_label()
            .as_deref(),
        Some("01:01 / 03:00")
    );

    // Alt+1 / Alt+2 / Alt+3 dispatch status bar actions even with a non-empty query.
    rt.update(|s, _tx| {
        s.search.query = rune::TextEdit::new("Alpha");
        s.search.query.focused = true;
    });
    let before = host.plugin_requests().len();
    send(
        &mut rt,
        with_mods(
            Key::Text("1".into()),
            Mods {
                alt: true,
                ..Mods::NONE
            },
        ),
    );
    send(
        &mut rt,
        with_mods(
            Key::Text("2".into()),
            Mods {
                alt: true,
                ..Mods::NONE
            },
        ),
    );
    send(
        &mut rt,
        with_mods(
            Key::Text("3".into()),
            Mods {
                alt: true,
                ..Mods::NONE
            },
        ),
    );
    let dispatched: Vec<String> = host.plugin_requests()[before..]
        .iter()
        .filter_map(|req| match req {
            crate::plugins::PluginHostRequest::EventActionInvoked { params, .. } => {
                Some(params.action_id.clone())
            }
            _ => None,
        })
        .collect();
    assert_eq!(dispatched, vec!["toggle", "prev", "next"]);

    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Noop,
            status_bar: Some(StatusBarUpdate::Clear),
            ..RenderFrame::default()
        },
    );
    rt.frame(1.0 / 60.0);
    assert!(rt.find("plugin-status-bar").is_none());
}

#[test]
fn plugin_client_filtering_with_has_more_dispatches_search_changed() {
    use runecall_plugin_proto::ui::{
        ListItem, ListSection, ListView, NavDirective, RenderFrame, View,
    };

    let (mut rt, host) = runtime();
    open_demo_plugin(&mut rt);

    // client_filtering: true + has_more: true -> filters locally AND notifies plugin.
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
                    items: vec![
                        ListItem {
                            id: "t1".into(),
                            title: "Alpha Song".into(),
                            ..ListItem::default()
                        },
                        ListItem {
                            id: "t2".into(),
                            title: "Beta Song".into(),
                            ..ListItem::default()
                        },
                    ],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );
    let before = host.plugin_requests().len();
    rt.update(|s, tx| {
        s.search.query = rune::TextEdit::new("Alpha");
        s.on_plugin_query_changed(tx);
    });
    let view = rt.state.plugins.view.as_ref().unwrap();
    let matched_items: usize = view
        .filtered_list_items()
        .iter()
        .map(|section| section.items.len())
        .sum();
    assert_eq!(matched_items, 1);
    assert_eq!(view.current_item_count(), 2);
    let sent_with_more = host.plugin_requests()[before..].iter().any(|req| {
        matches!(
            req,
            crate::plugins::PluginHostRequest::EventSearchChanged { params, debounce: false, .. }
                if params.query == "Alpha" && params.view_id == "playlist"
        )
    });
    assert!(sent_with_more);

    // client_filtering: true + has_more: false -> filters locally with zero RPCs.
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "playlist-done".into(),
                title: "Playlist Done".into(),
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
    let before_done = host.plugin_requests().len();
    rt.update(|s, tx| {
        s.search.query = rune::TextEdit::new("Alp");
        s.on_plugin_query_changed(tx);
    });
    let sent_without_more = host.plugin_requests()[before_done..].iter().any(|req| {
        matches!(
            req,
            crate::plugins::PluginHostRequest::EventSearchChanged { .. }
        )
    });
    assert!(!sent_without_more);
}

#[test]
fn plugin_client_filter_auto_load_preserves_inflight_generation_across_keystrokes() {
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
                title: "Vibes".into(),
                client_filtering: true,
                has_more: true,
                next_cursor: Some("50".into()),
                sections: vec![ListSection {
                    items: (0..50)
                        .map(|i| ListItem {
                            id: format!("t{i}"),
                            title: format!("Track {i}"),
                            ..ListItem::default()
                        })
                        .collect(),
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );

    let before = host.plugin_requests().len();
    for partial in ["B", "Bi", "Bix", "Bixb", "Bixby"] {
        rt.update(|s, tx| {
            s.search.query = rune::TextEdit::new(partial);
            s.on_plugin_query_changed(tx);
        });
    }

    let search_requests: Vec<_> = host.plugin_requests()[before..]
        .iter()
        .filter_map(|req| match req {
            crate::plugins::PluginHostRequest::EventSearchChanged {
                generation,
                debounce,
                params,
                ..
            } => Some((*generation, *debounce, params.query.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(search_requests.len(), 1);
    let (inflight_gen, debounce, sent_query) = &search_requests[0];
    assert!(!debounce);
    assert_eq!(sent_query, "B");

    // Deliver the full 500-item playlist frame using the original in-flight generation.
    let mut all_items: Vec<ListItem> = (0..500)
        .map(|i| ListItem {
            id: format!("t{i}"),
            title: if i == 377 {
                "Bixby".into()
            } else {
                format!("Track {i}")
            },
            subtitle: if i == 377 {
                Some("Jackson 5 - Vibes".into())
            } else {
                None
            },
            ..ListItem::default()
        })
        .collect();
    all_items.push(ListItem {
        id: "t500".into(),
        title: "Outro".into(),
        ..ListItem::default()
    });
    send_demo_frame(
        &mut rt,
        *inflight_gen,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "playlist".into(),
                title: "Vibes".into(),
                client_filtering: true,
                has_more: false,
                sections: vec![ListSection {
                    items: all_items,
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );
    rt.frame(1.0 / 60.0);

    let view = rt.state.plugins.view.as_ref().unwrap();
    assert!(!view.top().unwrap().auto_loading);
    assert_eq!(view.current_item_count(), 1);
    let matched = view.selected_list_item().expect("matched Bixby item");
    assert_eq!(matched.id, "t377");
    assert_eq!(matched.title, "Bixby");
}

#[test]
fn plugin_loading_spinner_replaces_no_results_and_status_bar_action() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ListView, NavDirective, RenderFrame, StatusBar, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);

    let toggle_action = Action {
        id: "status-toggle".into(),
        title: "Play".into(),
        shortcut: Some("Alt+1".into()),
        kind: ActionKind::Callback {
            payload: serde_json::json!({}),
        },
        ..Action::default()
    };

    // Empty list while loading shows the loading state spinner, not "No results".
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "pl".into(),
                title: "Playlist".into(),
                client_filtering: true,
                is_loading: true,
                ..ListView::default()
            })),
            status_bar: Some(runecall_plugin_proto::ui::StatusBarUpdate::Set(StatusBar {
                title: "Song".into(),
                subtitle: Some("Artist".into()),
                actions: vec![toggle_action.clone()],
                ..StatusBar::default()
            })),
            ..RenderFrame::default()
        },
    );
    rt.frame(1.0 / 60.0);
    assert!(rt.find("plugin-loading-state").is_some());
    assert!(rt.find("plugin-empty-state").is_none());

    // Triggering a StatusBar callback marks that button pending and suppresses header loading pill.
    let generation = rt.state.plugins.view.as_ref().unwrap().generation;
    rt.update(|s, tx| {
        s.execute_plugin_status_action(toggle_action.clone(), "", tx);
    });
    rt.frame(1.0 / 60.0);
    let view = rt.state.plugins.view.as_ref().unwrap();
    assert_eq!(
        view.pending_status_action_id.as_deref(),
        Some("status-toggle")
    );
    assert!(rt.find("plugin-loading").is_none());

    // Delivering a frame clears pending_status_action_id.
    send_demo_frame(
        &mut rt,
        generation + 1,
        RenderFrame {
            nav: NavDirective::Noop,
            ..RenderFrame::default()
        },
    );
    assert!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .pending_status_action_id
            .is_none()
    );
}

#[test]
fn keep_loaded_plugin_retains_view_stack_across_hide_and_reopens_with_event() {
    use crate::plugins::PluginHostRequest;
    use runecall_plugin_proto::manifest::PermissionsSpec;
    use runecall_plugin_proto::ui::{
        ListItem, ListSection, ListView, NavDirective, RenderFrame, View,
    };

    let (mut rt, host) = runtime();
    let mut plugin =
        test_installed_plugin("demo", "Demo", "1.0.0", false, PermissionsSpec::default());
    plugin.manifest.keep_loaded = true;
    rt.update(|s, _tx| {
        s.plugins.installed = vec![plugin];
    });
    open_demo_plugin(&mut rt);

    // Push a second view onto the stack (Home -> Playlist).
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "home".into(),
                title: "Home".into(),
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Push,
            view: Some(View::List(ListView {
                id: "playlist-42".into(),
                title: "Late Night".into(),
                sections: vec![ListSection {
                    title: None,
                    subtitle: None,
                    items: vec![
                        ListItem {
                            id: "track-1".into(),
                            title: "Track One".into(),
                            ..ListItem::default()
                        },
                        ListItem {
                            id: "track-2".into(),
                            title: "Track Two".into(),
                            ..ListItem::default()
                        },
                    ],
                }],
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );
    let session_id = rt.state.plugins.view.as_ref().unwrap().session_id;
    let gen_before = rt.state.plugins.view.as_ref().unwrap().generation;
    rt.update(|s, _tx| {
        let view = s.plugins.view.as_mut().unwrap();
        let entry = view.top_mut().unwrap();
        entry.selected_index = 1;
        entry.query = "two".into();
        entry.scroll.update(120.0, 400.0);
        s.plugins.insert_artwork(
            "demo-art".into(),
            rune::Pixels::from_rgba(1, 1, vec![255, 0, 0, 255]),
            4,
        );
    });

    // Hiding retains the view stack while clearing decoded artwork.
    rt.update(|s, tx| s.hide(tx));
    assert!(rt.state.plugins.view.is_none());
    assert!(rt.state.plugins.artwork.is_empty());
    assert!(
        rt.state
            .plugins
            .retained_views
            .contains_key(&("demo".into(), "open".into()))
    );

    // Reopen with an empty query and check only newly emitted requests.
    let requests_before = host.plugin_requests().len();
    rt.update(|s, tx| {
        s.show(tx);
        s.open_plugin_command("demo".into(), "open".into(), "Open Demo".into(), tx);
    });
    rt.frame(1.0 / 60.0);

    let view = rt.state.plugins.view.as_ref().unwrap();
    assert_eq!(view.session_id, session_id);
    assert!(view.generation > gen_before);
    assert!(!view.loading);
    assert_eq!(view.stack.len(), 2);
    assert_eq!(view.active_view_id(), Some("playlist-42"));
    assert_eq!(view.top().unwrap().selected_index, 1);
    assert_eq!(view.top().unwrap().scroll.offset(), 120.0);
    assert_eq!(rt.state.search.query.text, "two");

    let all_requests = host.plugin_requests();
    let requests = &all_requests[requests_before..];
    assert!(!requests.iter().any(|req| matches!(
        req,
        PluginHostRequest::CommandOpen { plugin_id, .. } if plugin_id == "demo"
    )));
    assert!(requests.iter().any(|req| matches!(
        req,
        PluginHostRequest::EventReopened {
            plugin_id,
            session_id: sid,
            params,
            ..
        } if plugin_id == "demo"
            && *sid == session_id
            && params.command_id == "open"
            && params.active_view_id == "playlist-42"
    )));
}

#[test]
fn retained_plugin_view_respects_keep_loaded_query_and_invalidation() {
    use crate::plugins::PluginHostRequest;
    use runecall_plugin_proto::manifest::PermissionsSpec;
    use runecall_plugin_proto::ui::{ListView, NavDirective, RenderFrame, View};

    let (mut rt, host) = runtime();
    let mut plugin =
        test_installed_plugin("demo", "Demo", "1.0.0", false, PermissionsSpec::default());
    plugin.manifest.keep_loaded = false;
    rt.update(|s, _tx| {
        s.plugins.installed = vec![plugin.clone()];
    });

    // Non-keep_loaded plugins never retain views across hide.
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "home".into(),
                title: "Home".into(),
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );
    rt.update(|s, tx| s.hide(tx));
    assert!(rt.state.plugins.retained_views.is_empty());

    // Enable keep_loaded via manifest and verify CloseOverlay retains the view.
    let dir = tempfile::tempdir().unwrap();
    let state_path = dir.path().join("state.json");
    plugin.manifest.keep_loaded = true;
    rt.update(|s, _tx| {
        s.paths.state = Some(state_path);
        s.local_writable = true;
        s.plugins.installed = vec![plugin];
    });
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "playlist".into(),
                title: "Playlist".into(),
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::CloseOverlay,
            ..RenderFrame::default()
        },
    );
    assert!(
        rt.state
            .plugins
            .retained_views
            .contains_key(&("demo".into(), "open".into()))
    );

    // Non-empty query launch discards the retained view and sends CommandOpen.
    let requests_before = host.plugin_requests().len();
    rt.update(|s, tx| {
        s.open_plugin_command_with_query(
            "demo".into(),
            "open".into(),
            "Open Demo".into(),
            "daft punk".into(),
            tx,
        );
    });
    assert!(rt.state.plugins.retained_views.is_empty());
    let all_requests = host.plugin_requests();
    assert!(all_requests[requests_before..].iter().any(|req| matches!(
        req,
        PluginHostRequest::CommandOpen {
            plugin_id,
            params,
            ..
        } if plugin_id == "demo" && params.query == "daft punk"
    )));

    // Explicit invalidation paths clear retained views.
    let retain_one = |rt: &mut Runtime<AppState>| {
        open_demo_plugin(rt);
        send_demo_frame(
            rt,
            0,
            RenderFrame {
                nav: NavDirective::Replace,
                view: Some(View::List(ListView {
                    id: "playlist".into(),
                    title: "Playlist".into(),
                    ..ListView::default()
                })),
                ..RenderFrame::default()
            },
        );
        rt.update(|s, tx| s.hide(tx));
        assert!(
            rt.state
                .plugins
                .retained_views
                .contains_key(&("demo".into(), "open".into()))
        );
    };

    retain_one(&mut rt);
    rt.update(|s, _tx| s.restart_plugin("demo"));
    assert!(rt.state.plugins.retained_views.is_empty());

    retain_one(&mut rt);
    rt.update(|s, _tx| s.save_plugin_preferences("demo"));
    assert!(rt.state.plugins.retained_views.is_empty());

    retain_one(&mut rt);
    rt.update(|s, tx| s.toggle_plugin_keep_loaded("demo", tx));
    assert!(rt.state.plugins.retained_views.is_empty());
    rt.update(|s, tx| s.toggle_plugin_keep_loaded("demo", tx));

    retain_one(&mut rt);
    rt.update(|s, tx| s.toggle_plugin_enabled("demo", tx));
    assert!(rt.state.plugins.retained_views.is_empty());
    rt.update(|s, tx| s.toggle_plugin_enabled("demo", tx));

    // Esc/exit_plugin_view clears the view without retaining it.
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "home".into(),
                title: "Home".into(),
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );
    rt.update(|s, tx| s.exit_plugin_view(tx));
    assert!(rt.state.plugins.retained_views.is_empty());
}

#[test]
fn reopened_replace_and_pop_to_root_reset_retained_stack() {
    use runecall_plugin_proto::manifest::PermissionsSpec;
    use runecall_plugin_proto::ui::{
        FormField, FormFieldKind, FormView, ListItem, ListSection, ListView, NavDirective,
        RenderFrame, StatusBar, StatusBarUpdate, View,
    };

    let (mut rt, host) = runtime();
    let mut plugin =
        test_installed_plugin("demo", "Demo", "1.0.0", false, PermissionsSpec::default());
    plugin.manifest.keep_loaded = true;
    rt.update(|s, _tx| {
        s.plugins.installed = vec![plugin.clone()];
    });

    // 1. Replace from event.reopened (even with matching view_id) resets the whole stack.
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "home".into(),
                title: "Home".into(),
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Push,
            view: Some(View::List(ListView {
                id: "playlist-1".into(),
                title: "Playlist".into(),
                sections: vec![ListSection {
                    title: None,
                    subtitle: None,
                    items: vec![
                        ListItem {
                            id: "t1".into(),
                            title: "One".into(),
                            ..ListItem::default()
                        },
                        ListItem {
                            id: "t2".into(),
                            title: "Two".into(),
                            ..ListItem::default()
                        },
                    ],
                }],
                ..ListView::default()
            })),
            status_bar: Some(StatusBarUpdate::Set(StatusBar {
                title: "Track".into(),
                progress: Some(0.2),
                elapsed_secs: Some(20),
                total_secs: Some(200),
                progress_per_sec: Some(0.5),
                ..StatusBar::default()
            })),
            ..RenderFrame::default()
        },
    );
    rt.update(|s, _tx| {
        let entry = s.plugins.view.as_mut().unwrap().top_mut().unwrap();
        entry.selected_index = 1;
        entry.query = "stale".into();
        entry.scroll.update(90.0, 300.0);
    });
    rt.update(|s, tx| s.hide(tx));
    rt.update(|s, _tx| {
        let retained = s
            .plugins
            .retained_views
            .get_mut(&("demo".into(), "open".into()))
            .unwrap();
        retained.retained_at = Some(std::time::Instant::now() - std::time::Duration::from_secs(10));
    });
    rt.update(|s, tx| {
        s.show(tx);
        s.open_plugin_command("demo".into(), "open".into(), "Open Demo".into(), tx);
    });
    let view = rt.state.plugins.view.as_ref().unwrap();
    assert!(view.pending_reopen_generation == Some(view.generation));
    assert!(view.status_bar_progress_offset >= 0.8);
    assert!(view.status_bar_elapsed_offset_secs >= 9.0);
    // Simulate a Replace reply sharing the old top's view_id (e.g. dead-process fallback).
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "playlist-1".into(),
                title: "Fresh Root".into(),
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );
    let view = rt.state.plugins.view.as_ref().unwrap();
    assert!(view.pending_reopen_generation.is_none());
    assert_eq!(view.stack.len(), 1);
    assert_eq!(view.top().unwrap().query, "");
    assert_eq!(view.top().unwrap().selected_index, 0);
    assert_eq!(view.top().unwrap().scroll.offset(), 0.0);
    assert_eq!(rt.state.search.query.text, "");

    // 2. PopToRoot with a view also resets the retained stack to that view.
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Push,
            view: Some(View::List(ListView {
                id: "child".into(),
                title: "Child".into(),
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );
    rt.update(|s, tx| s.hide(tx));
    rt.update(|s, tx| {
        s.show(tx);
        s.open_plugin_command("demo".into(), "open".into(), "Open Demo".into(), tx);
    });
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::PopToRoot,
            view: Some(View::List(ListView {
                id: "new-home".into(),
                title: "New Home".into(),
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );
    let view = rt.state.plugins.view.as_ref().unwrap();
    assert!(view.pending_reopen_generation.is_none());
    assert_eq!(view.stack.len(), 1);
    assert_eq!(view.active_view_id(), Some("new-home"));

    // 3. Loading views are never retained.
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "loading".into(),
                title: "Loading".into(),
                is_loading: true,
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );
    rt.update(|s, tx| s.hide(tx));
    assert!(rt.state.plugins.retained_views.is_empty());

    // 4. Manifest reload of an unrelated plugin clears all retained views.
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "home".into(),
                title: "Home".into(),
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );
    rt.update(|s, tx| s.hide(tx));
    assert!(
        rt.state
            .plugins
            .retained_views
            .contains_key(&("demo".into(), "open".into()))
    );
    let mut other =
        test_installed_plugin("other", "Other", "1.0.0", false, PermissionsSpec::default());
    host.set_discovered_plugins(vec![plugin.clone(), other.clone()], Vec::new());
    rt.update(|s, _tx| s.reload_plugins());
    assert!(rt.state.plugins.retained_views.is_empty());
    // Ensure reload after another plugin's version bump also clears demo's retained view.
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "home".into(),
                title: "Home".into(),
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );
    rt.update(|s, tx| s.hide(tx));
    other.manifest.version = "1.1.0".into();
    host.set_discovered_plugins(vec![plugin, other], Vec::new());
    rt.update(|s, _tx| s.reload_plugins());
    assert!(rt.state.plugins.retained_views.is_empty());

    // 5. Reattached form view restores focus to the remembered field after remount.
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::Form(FormView {
                id: "setup".into(),
                title: "Setup".into(),
                fields: vec![
                    FormField {
                        id: "first".into(),
                        label: "First".into(),
                        kind: FormFieldKind::Text {
                            value: String::new(),
                            placeholder: None,
                        },
                        ..FormField::default()
                    },
                    FormField {
                        id: "second".into(),
                        label: "Second".into(),
                        kind: FormFieldKind::Text {
                            value: String::new(),
                            placeholder: None,
                        },
                        ..FormField::default()
                    },
                ],
                ..FormView::default()
            })),
            ..RenderFrame::default()
        },
    );
    rt.update(|s, _tx| {
        s.plugins
            .view
            .as_mut()
            .unwrap()
            .top_mut()
            .unwrap()
            .form_focus_index = 1;
    });
    rt.update(|s, tx| {
        s.plugins.retained_views.insert(
            ("demo".into(), "open".into()),
            s.plugins.view.take().unwrap(),
        );
        s.overlays.subview = None;
        s.open_plugin_command("demo".into(), "open".into(), "Open Demo".into(), tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .form_edits
            .get("second")
            .unwrap()
            .focused
    );

    // 6. Same-ID Form replacement on reopen reset focuses field 0 even when field text changed.
    rt.update(|s, _tx| {
        s.plugins.retained_views.insert(
            ("demo".into(), "open".into()),
            s.plugins.view.take().unwrap(),
        );
        s.overlays.subview = None;
        s.open_plugin_command("demo".into(), "open".into(), "Open Demo".into(), _tx);
    });
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::Form(FormView {
                id: "setup".into(),
                title: "Setup".into(),
                fields: vec![FormField {
                    id: "first".into(),
                    label: "First".into(),
                    kind: FormFieldKind::Text {
                        value: "fresh".into(),
                        placeholder: None,
                    },
                    ..FormField::default()
                }],
                ..FormView::default()
            })),
            ..RenderFrame::default()
        },
    );
    assert!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .form_edits
            .get("first")
            .unwrap()
            .focused
    );

    // 7. Noop reply (mapped from null on EventReopened) clears pending_reopen_generation and keeps stack.
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "home".into(),
                title: "Home".into(),
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Push,
            view: Some(View::List(ListView {
                id: "child".into(),
                title: "Child".into(),
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );
    rt.update(|s, tx| s.hide(tx));
    rt.update(|s, tx| {
        s.show(tx);
        s.open_plugin_command("demo".into(), "open".into(), "Open Demo".into(), tx);
    });
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Noop,
            ..RenderFrame::default()
        },
    );
    let view = rt.state.plugins.view.as_ref().unwrap();
    assert!(view.pending_reopen_generation.is_none());
    assert_eq!(view.stack.len(), 2);

    // 8. PopToRoot with None truncates to root without clearing stack[0]; Error clears pending flag.
    rt.update(|s, tx| s.hide(tx));
    rt.update(|s, tx| {
        s.show(tx);
        s.open_plugin_command("demo".into(), "open".into(), "Open Demo".into(), tx);
    });
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::PopToRoot,
            view: None,
            ..RenderFrame::default()
        },
    );
    let view = rt.state.plugins.view.as_ref().unwrap();
    assert!(view.pending_reopen_generation.is_none());
    assert_eq!(view.stack.len(), 1);
    assert_eq!(view.active_view_id(), Some("home"));

    rt.update(|s, tx| s.hide(tx));
    rt.update(|s, tx| {
        s.show(tx);
        s.open_plugin_command("demo".into(), "open".into(), "Open Demo".into(), tx);
    });
    let (sid, generation) = {
        let v = rt.state.plugins.view.as_ref().unwrap();
        (v.session_id, v.generation)
    };
    rt.update(|s, tx| {
        s.finish_plugin_event(
            crate::plugins::PluginHostEvent::Error {
                plugin_id: "demo".into(),
                session_id: Some(sid),
                generation,
                message: "boom".into(),
            },
            tx,
        );
    });
    assert!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .pending_reopen_generation
            .is_none()
    );

    // 9. Reopen stack reset ignores stale drawer_return_focus and restores focus to query.
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "home".into(),
                title: "Home".into(),
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );
    rt.update(|s, tx| s.hide(tx));
    rt.update(|s, tx| {
        s.show(tx);
        s.open_plugin_command("demo".into(), "open".into(), "Open Demo".into(), tx);
        let view = s.plugins.view.as_mut().unwrap();
        view.action_panel_open = true;
        view.action_panel_return_focus = Some("stale-old-item".into());
    });
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "fresh".into(),
                title: "Fresh".into(),
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );
    assert!(rt.state.search.query.focused);
}

#[test]
fn plugin_status_bar_renders_nine_actions_without_header_collision() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, IconRef, IconSource, ListView, NavDirective, RenderFrame,
        StatusActivity, StatusBar, StatusBarUpdate, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);

    let action = |id: &str, title: &str, icon: &str, shortcut: &str| Action {
        id: id.into(),
        title: title.into(),
        icon: Some(IconRef {
            source: IconSource::Named(icon.into()),
            tint: None,
            rounded: false,
        }),
        shortcut: Some(shortcut.into()),
        kind: ActionKind::Callback {
            payload: serde_json::json!({}),
        },
        ..Action::default()
    };
    let bar = StatusBar {
        icon: Some(IconRef {
            source: IconSource::Named("music".into()),
            tint: None,
            rounded: true,
        }),
        title: "Chillout Lounge".into(),
        subtitle: Some("Tsundere Twintails".into()),
        badge: None,
        progress: Some(0.6),
        progress_per_sec: None,
        elapsed_secs: Some(43),
        total_secs: Some(71),
        activity: Some(StatusActivity::Equalizer { active: true }),
        actions: vec![
            action("toggle", "Pause", "pause", "Alt+1"),
            action("prev", "Previous", "skip-back", "Alt+2"),
            action("next", "Next", "skip-forward", "Alt+3"),
            action("rewind", "-15s", "rewind-15", "Alt+Left"),
            action("forward", "+15s", "forward-15", "Alt+Right"),
            action("vol-down", "Vol -", "volume-down", "Alt+-"),
            action("vol-up", "Vol +", "volume-up", "Alt+="),
            action("shuffle", "Shuffle Off", "shuffle", "Alt+H"),
            action("repeat", "Repeat Off", "repeat-off", "Alt+R"),
        ],
    };
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "home".into(),
                title: "Spotify".into(),
                ..ListView::default()
            })),
            status_bar: Some(StatusBarUpdate::Set(bar.clone())),
            ..RenderFrame::default()
        },
    );
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Push,
            view: Some(View::List(ListView {
                id: "playlist-1".into(),
                title: "★ frutiger aero 🐋🌱".into(),
                showing_detail: true,
                ..ListView::default()
            })),
            status_bar: Some(StatusBarUpdate::Set(bar)),
            ..RenderFrame::default()
        },
    );
    rt.frame(1.0 / 60.0);

    for index in 0..9 {
        assert!(
            rt.find(&format!("plugin-status-action-{index}")).is_some(),
            "status action {index} should be rendered"
        );
    }
    let elements = rt.elements();
    let rect = |key: &str| {
        elements
            .iter()
            .find(|el| el.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}"))
            .target
    };
    let header = rect("plugin-header");
    let slot = rect("plugin-status-bar-slot");
    let info = rect("status-info");
    let progress = rect("status-progress");
    let actions = rect("status-actions");
    let stack_pill = rect("plugin-stack-pill");
    assert!(
        progress[0] + progress[2] <= info[0] + info[2] + 0.5,
        "progress {progress:?} overflows info {info:?}"
    );
    assert!(
        info[0] + info[2] <= actions[0],
        "info {info:?} overlaps actions {actions:?}"
    );
    assert!(
        actions[0] + actions[2] <= slot[0] + slot[2] + 0.5,
        "actions {actions:?} overflow status bar {slot:?}"
    );
    assert!(
        slot[0] + slot[2] <= stack_pill[0],
        "status bar {slot:?} overlaps stack pill {stack_pill:?}"
    );
    assert!(
        stack_pill[0] + stack_pill[2] <= header[0] + header[2] + 0.5,
        "stack pill {stack_pill:?} overflows header {header:?}"
    );
}
