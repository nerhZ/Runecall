use super::*;

#[test]
fn settings_hotkeys_tab_renders_tools_and_views_rows() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Hotkeys), tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.find("hotkeys-tools-card").is_some());
    for scope in crate::model::TOOL_HOTKEY_SCOPES {
        let entry_id = crate::plugins::view_entry_id(scope);
        let key = crate::model::entry_hotkey_key(&entry_id);
        assert!(
            rt.find(&key).is_some(),
            "missing Tools & Views hotkey row {key}"
        );
    }
}

#[test]
fn backspace_on_empty_plugin_query_at_root_exits_to_search() {
    use runecall_plugin_proto::ui::{ListView, NavDirective, RenderFrame, View};

    let (mut rt, _host, _plugin) = runtime_with_keyword_plugin("kw", Some("sp"));
    paste(&mut rt, "sp ");
    assert_eq!(rt.state.overlays.subview, Some(SubView::Plugin));
    finish_plugin_frame_for(
        &mut rt,
        "kw",
        "search",
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "root".into(),
                title: "Root".into(),
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    finish_plugin_frame_for(
        &mut rt,
        "kw",
        "search",
        0,
        RenderFrame {
            nav: NavDirective::Push,
            view: Some(View::List(ListView {
                id: "child".into(),
                title: "Child".into(),
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    assert_eq!(rt.state.plugins.view.as_ref().unwrap().stack.len(), 2);
    send(&mut rt, key(Key::Backspace));
    assert_eq!(
        rt.state.overlays.subview,
        Some(SubView::Plugin),
        "deeper plugin stacks do not exit on Backspace"
    );
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.plugins.view.as_ref().unwrap().stack.len(), 1);
    assert_eq!(rt.state.search.query.text, "");
    send(&mut rt, key(Key::Backspace));
    assert_eq!(rt.state.overlays.subview, None);
    assert!(rt.state.plugins.view.is_none());
    assert_eq!(rt.state.search.query.text, "");
    assert!(rt.find("query-slot").is_some());
}

#[test]
fn plugin_breadcrumb_shows_title_and_keyword_and_pops_or_exits() {
    use runecall_plugin_proto::ui::{ListView, NavDirective, RenderFrame, View};

    let (mut rt, _host, _plugin) = runtime_with_keyword_plugin("kw", Some("sp"));
    paste(&mut rt, "sp ");
    rt.frame(1.0 / 60.0);

    assert!(rt.find("plugin-breadcrumb").is_some());
    assert!(rt.find("brand-mark").is_none());
    assert!(rt.find("query-slot").is_some());

    finish_plugin_frame_for(
        &mut rt,
        "kw",
        "search",
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "root".into(),
                title: "Root".into(),
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    assert_eq!(rt.state.plugins.view.as_ref().unwrap().stack.len(), 1);

    finish_plugin_frame_for(
        &mut rt,
        "kw",
        "search",
        0,
        RenderFrame {
            nav: NavDirective::Push,
            view: Some(View::List(ListView {
                id: "child".into(),
                title: "Child".into(),
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    assert_eq!(rt.state.plugins.view.as_ref().unwrap().stack.len(), 2);

    tap_key(&mut rt, "plugin-breadcrumb");
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.overlays.subview,
        Some(SubView::Plugin),
        "breadcrumb click pops one level when stack depth > 1"
    );
    assert_eq!(rt.state.plugins.view.as_ref().unwrap().stack.len(), 1);

    tap_key(&mut rt, "plugin-breadcrumb");
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.overlays.subview, None,
        "breadcrumb click exits to All at stack depth 1"
    );
    assert!(rt.state.plugins.view.is_none());
    assert!(rt.find("plugin-breadcrumb").is_none());
    assert!(rt.find("query-slot").is_some());
}

#[test]
fn reload_plugins_loads_manifest_svg_and_command_png_icons() {
    use runecall_plugin_proto::manifest::{
        CommandMode, CommandSpec, ExecutableSpec, PermissionsSpec, PluginManifest,
    };

    let dir = tempfile::tempdir().unwrap();
    let plugin_dir = dir.path().join("plugin");
    std::fs::create_dir_all(plugin_dir.join("assets")).unwrap();
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="10" fill="#fff"/></svg>"##;
    std::fs::write(plugin_dir.join("assets").join("logo.svg"), svg).unwrap();
    let png = crate::platform::png_util::encode_png(
        2,
        2,
        &[
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ],
    )
    .unwrap();
    std::fs::write(plugin_dir.join("assets").join("cmd.png"), &png).unwrap();

    let discovered = crate::plugins::DiscoveredPlugin {
        manifest: PluginManifest {
            id: "icon-demo".into(),
            name: "Icon Demo".into(),
            version: "0.1.0".into(),
            protocol: runecall_plugin_proto::PROTOCOL_VERSION,
            description: "Icon test".into(),
            author: "Runecall".into(),
            homepage: None,
            icon: Some("assets/logo.svg".into()),
            executable: ExecutableSpec::Single("icon-demo.exe".into()),
            commands: vec![
                CommandSpec {
                    id: "override-cmd".into(),
                    title: "Override".into(),
                    subtitle: None,
                    mode: CommandMode::View,
                    keyword: Some("ov".into()),
                    keywords: Vec::new(),
                    placeholder: None,
                    icon: Some("assets/cmd.png".into()),
                    default_hotkey: None,
                },
                CommandSpec {
                    id: "inherit-cmd".into(),
                    title: "Inherit".into(),
                    subtitle: None,
                    mode: CommandMode::View,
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
        executable_path: plugin_dir.join("icon-demo.exe"),
        plugin_dir,
        is_dev: true,
    };

    let (mut rt, host) = runtime();
    host.set_discovered_plugins(vec![discovered], Vec::new());
    rt.update(|s, _tx| s.reload_plugins());

    let manifest_icon = rt
        .state
        .plugin_icon("icon-demo", None)
        .expect("manifest SVG icon loaded");
    let inherited_icon = rt
        .state
        .plugin_icon("icon-demo", Some("inherit-cmd"))
        .expect("inherited manifest icon");
    let override_icon = rt
        .state
        .plugin_icon("icon-demo", Some("override-cmd"))
        .expect("command PNG icon override loaded");

    assert!(std::ptr::eq(manifest_icon, inherited_icon));
    assert!(!std::ptr::eq(manifest_icon, override_icon));
}

#[test]
fn plugin_tab_and_shift_tab_cycle_filter_tabs_without_stealing_query_focus() {
    use runecall_plugin_proto::ui::{
        FilterDropdown, FilterOption, GridItem, GridSection, GridView, NavDirective, RenderFrame,
        View,
    };

    let (mut rt, host) = runtime();
    open_demo_plugin(&mut rt);
    let frame = RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::Grid(GridView {
            id: "steam-grid".into(),
            title: "Steam Library".into(),
            columns: 4,
            filter_dropdown: Some(FilterDropdown {
                id: "steam-filter".into(),
                value: Some("all".into()),
                placeholder: Some("Filter".into()),
                options: vec![
                    FilterOption {
                        id: "all".into(),
                        label: "All Games".into(),
                    },
                    FilterOption {
                        id: "recent".into(),
                        label: "Recently Played".into(),
                    },
                    FilterOption {
                        id: "largest".into(),
                        label: "Largest First".into(),
                    },
                    FilterOption {
                        id: "tools".into(),
                        label: "Tools & Extras".into(),
                    },
                ],
            }),
            sections: vec![GridSection {
                items: vec![GridItem {
                    id: "game-1".into(),
                    title: "Half-Life 2".into(),
                    ..GridItem::default()
                }],
                ..GridSection::default()
            }],
            ..GridView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    };
    send_demo_frame(&mut rt, 0, frame);

    let last_filter = |host: &FakeHost| -> Option<String> {
        host.plugin_requests()
            .into_iter()
            .rev()
            .find_map(|request| match request {
                crate::plugins::PluginHostRequest::EventSearchChanged { params, .. } => {
                    params.filter_id
                }
                _ => None,
            })
    };

    send(&mut rt, key(Key::Tab));
    assert_eq!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .filter_id
            .as_deref(),
        Some("recent")
    );
    assert_eq!(last_filter(&host).as_deref(), Some("recent"));
    assert_eq!(rt.presented_focus_key(), Some("query"));

    send(&mut rt, key(Key::Tab));
    send(&mut rt, key(Key::Tab));
    send(&mut rt, key(Key::Tab));
    assert_eq!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .filter_id
            .as_deref(),
        Some("all")
    );
    assert_eq!(last_filter(&host).as_deref(), Some("all"));

    send(
        &mut rt,
        with_mods(
            Key::Tab,
            Mods {
                shift: true,
                ..Mods::NONE
            },
        ),
    );
    assert_eq!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .filter_id
            .as_deref(),
        Some("tools")
    );
    assert_eq!(last_filter(&host).as_deref(), Some("tools"));
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn plugin_grid_down_arrow_scrolls_viewport_to_keep_selection_visible() {
    use runecall_plugin_proto::ui::{
        GridItem, GridSection, GridView, NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    let items: Vec<GridItem> = (0..24)
        .map(|index| GridItem {
            id: format!("game-{index}"),
            title: format!("Game {index}"),
            ..GridItem::default()
        })
        .collect();
    let frame = RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::Grid(GridView {
            id: "scroll-grid".into(),
            title: "Scrollable Library".into(),
            columns: 4,
            sections: vec![GridSection {
                items,
                ..GridSection::default()
            }],
            ..GridView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    };
    send_demo_frame(&mut rt, 0, frame);
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .scroll
            .offset(),
        0.0
    );

    for _ in 0..5 {
        send(&mut rt, key(Key::Down));
        rt.frame(1.0 / 60.0);
    }
    let entry_after_down = rt.state.plugins.view.as_ref().unwrap().top().unwrap();
    assert_eq!(entry_after_down.selected_index, 20);
    let bottom_offset = entry_after_down.scroll.offset();
    assert!(
        bottom_offset > 0.0,
        "Down arrow should scroll plugin grid viewport, got {bottom_offset}"
    );

    for _ in 0..5 {
        send(&mut rt, key(Key::Up));
        rt.frame(1.0 / 60.0);
    }
    let entry_after_up = rt.state.plugins.view.as_ref().unwrap().top().unwrap();
    assert_eq!(entry_after_up.selected_index, 0);
    assert!(
        entry_after_up.scroll.offset() < bottom_offset,
        "Up arrow should scroll viewport back up ({} vs {})",
        entry_after_up.scroll.offset(),
        bottom_offset
    );
}

#[test]
fn plugin_footer_actions_button_toggles_action_drawer() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, ListItem, ListSection, ListView,
        NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    let frame = RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::List(ListView {
            id: "actions-list".into(),
            title: "Actions List".into(),
            sections: vec![ListSection {
                items: vec![ListItem {
                    id: "item-1".into(),
                    title: "Half-Life 2".into(),
                    actions: Some(ActionPanel {
                        sections: vec![ActionSection {
                            title: None,
                            actions: vec![
                                Action {
                                    id: "launch".into(),
                                    title: "Launch".into(),
                                    kind: ActionKind::OpenUri {
                                        uri: "steam://rungameid/220".into(),
                                    },
                                    ..Action::default()
                                },
                                Action {
                                    id: "details".into(),
                                    title: "Details".into(),
                                    kind: ActionKind::Callback {
                                        payload: serde_json::json!({}),
                                    },
                                    ..Action::default()
                                },
                            ],
                        }],
                    }),
                    ..ListItem::default()
                }],
                ..ListSection::default()
            }],
            ..ListView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    };
    send_demo_frame(&mut rt, 0, frame);
    rt.frame(1.0 / 60.0);

    assert!(rt.find("footer-actions-button").is_some());
    assert!(rt.find("footer-plugin-enter-Launch").is_some());
    assert!(rt.find("footer-plugin-secondary-Details").is_some());

    tap_key(&mut rt, "footer-actions-button");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.plugins.view.as_ref().unwrap().action_panel_open);
    assert!(rt.find("plugin-action-drawer").is_some());

    tap_key(&mut rt, "footer-actions-button");
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.plugins.view.as_ref().unwrap().action_panel_open);
}

#[test]
fn plugin_grid_artwork_prefetches_beyond_first_24_items_on_navigation_and_scroll() {
    use runecall_plugin_proto::ui::{
        GridItem, GridSection, GridView, IconRef, IconSource, NavDirective, RenderFrame, View,
    };

    let (mut rt, host) = runtime();
    host.set_discovered_plugins(
        vec![keyword_plugin_discovered("demo", Some("dm"))],
        Vec::new(),
    );
    rt.update(|s, _tx| s.reload_plugins());
    open_demo_plugin(&mut rt);
    let items: Vec<GridItem> = (0..120)
        .map(|index| GridItem {
            id: format!("game-{index}"),
            title: format!("Game {index}"),
            image: IconRef {
                source: IconSource::File(format!("cover-{index}.jpg")),
                tint: None,
                rounded: true,
            },
            ..GridItem::default()
        })
        .collect();
    let frame = RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::Grid(GridView {
            id: "large-grid".into(),
            title: "Large Library".into(),
            columns: 8,
            sections: vec![GridSection {
                items,
                ..GridSection::default()
            }],
            ..GridView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    };
    send_demo_frame(&mut rt, 0, frame);

    let requested_files = |host: &FakeHost| -> std::collections::HashSet<String> {
        host.plugin_artwork_requests()
            .into_iter()
            .filter_map(|request| match request.source {
                IconSource::File(path) => Some(path),
                _ => None,
            })
            .collect()
    };

    let initial = requested_files(&host);
    assert!(initial.contains("cover-0.jpg"));
    assert!(
        initial.contains("cover-31.jpg"),
        "initial window should prefetch past the old 24-item cap"
    );
    assert!(
        initial.contains("cover-63.jpg"),
        "initial window should cover 64 items"
    );
    assert!(
        !initial.contains("cover-119.jpg"),
        "should not eagerly queue the entire 120-item library"
    );

    // Navigating past the initial window queues artwork around the new selection.
    for _ in 0..9 {
        send(&mut rt, key(Key::Down));
    }
    let after_nav = requested_files(&host);
    assert_eq!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .selected_index,
        72
    );
    assert!(
        after_nav.contains("cover-72.jpg"),
        "navigating to row 9 should prefetch cover-72.jpg"
    );

    // Scrolling deep into the grid queues artwork around the scroll viewport.
    rt.update(|s, _tx| {
        s.update_plugin_scroll(1920.0, 2200.0);
    });
    let after_scroll = requested_files(&host);
    assert!(
        after_scroll.contains("cover-112.jpg"),
        "scrolling to bottom should prefetch cover-112.jpg"
    );
}

#[test]
fn plugin_detail_view_scrolls_both_panes_with_arrow_keys() {
    use runecall_plugin_proto::ui::{
        DetailContent, DetailView, MetadataItem, NavDirective, RenderFrame, Tone, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);

    let mut markdown = String::from("# Long Game\n\n");
    for line in 0..40 {
        markdown.push_str(&format!(
            "Paragraph line {line} describing gameplay, highlights, and installation details.\n\n"
        ));
    }
    let metadata: Vec<MetadataItem> = (0..18)
        .map(|index| MetadataItem::Label {
            title: format!("Field {index}"),
            value: format!("Metadata value {index} with extra wrapped text"),
            tone: Tone::Neutral,
        })
        .collect();
    let frame = RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::Detail(DetailView {
            id: "detail-scroll".into(),
            title: "Long Game".into(),
            content: DetailContent {
                markdown: Some(markdown),
                metadata,
                ..DetailContent::default()
            },
            ..DetailView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    };
    send_demo_frame(&mut rt, 0, frame);
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);

    {
        let entry = rt.state.plugins.view.as_ref().unwrap().top().unwrap();
        assert!(!entry.detail_meta_focused);
        assert!(entry.scroll.max() > 0.0, "left detail pane should overflow");
        assert!(
            entry.detail_meta_scroll.max() > 0.0,
            "right DETAILS pane should overflow"
        );
    }

    send(&mut rt, key(Key::Down));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Down));
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
    let left_offset = rt
        .state
        .plugins
        .view
        .as_ref()
        .unwrap()
        .top()
        .unwrap()
        .scroll
        .offset();
    assert!(
        left_offset > 0.0,
        "Down arrow should scroll left detail pane, got {left_offset}"
    );
    assert_eq!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .detail_meta_scroll
            .offset(),
        0.0
    );

    send(&mut rt, key(Key::Right));
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .detail_meta_focused
    );

    send(&mut rt, key(Key::Down));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Down));
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
    let meta_offset = rt
        .state
        .plugins
        .view
        .as_ref()
        .unwrap()
        .top()
        .unwrap()
        .detail_meta_scroll
        .offset();
    assert!(
        meta_offset > 0.0,
        "Down arrow should scroll right DETAILS pane, got {meta_offset}"
    );

    send(&mut rt, key(Key::Left));
    rt.frame(1.0 / 60.0);
    assert!(
        !rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .detail_meta_focused
    );

    send(&mut rt, key(Key::Home));
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    let home_offset = rt
        .state
        .plugins
        .view
        .as_ref()
        .unwrap()
        .top()
        .unwrap()
        .scroll
        .offset();
    assert!(
        home_offset < left_offset,
        "Home should scroll left detail pane back toward top ({home_offset} vs {left_offset})"
    );
}

#[test]
fn plugin_detail_hero_artwork_is_queued_with_high_priority() {
    use runecall_plugin_proto::ui::{
        DetailContent, DetailView, GridItem, GridSection, GridView, IconRef, IconSource,
        NavDirective, RenderFrame, View,
    };

    let (mut rt, host) = runtime();
    host.set_discovered_plugins(
        vec![keyword_plugin_discovered("demo", Some("dm"))],
        Vec::new(),
    );
    rt.update(|s, _tx| s.reload_plugins());
    open_demo_plugin(&mut rt);

    let detail_frame = RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::Detail(DetailView {
            id: "detail-hero".into(),
            title: "Hero Game".into(),
            content: DetailContent {
                image: Some(IconRef {
                    source: IconSource::File("hero.jpg".into()),
                    tint: None,
                    rounded: true,
                }),
                ..DetailContent::default()
            },
            ..DetailView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    };
    send_demo_frame(&mut rt, 0, detail_frame);

    let grid_frame = RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::Grid(GridView {
            id: "priority-grid".into(),
            title: "Grid".into(),
            sections: vec![GridSection {
                items: vec![GridItem {
                    id: "tile-0".into(),
                    title: "Tile 0".into(),
                    image: IconRef {
                        source: IconSource::File("tile-0.jpg".into()),
                        tint: None,
                        rounded: true,
                    },
                    ..GridItem::default()
                }],
                ..GridSection::default()
            }],
            ..GridView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    };
    send_demo_frame(&mut rt, 0, grid_frame);

    let requests = host.plugin_artwork_requests();
    let hero = requests
        .iter()
        .find(|req| req.source == IconSource::File("hero.jpg".into()))
        .expect("detail hero artwork requested");
    assert!(hero.priority, "detail hero artwork must be high priority");

    let tile = requests
        .iter()
        .find(|req| req.source == IconSource::File("tile-0.jpg".into()))
        .expect("grid tile artwork requested");
    assert!(!tile.priority, "grid tile artwork must be normal priority");
}

#[test]
fn plugin_selection_move_does_not_drop_inflight_frame_and_noview_error_is_isolated() {
    use runecall_plugin_proto::ui::{
        ListItem, ListSection, ListView, NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    let initial_session = rt.state.plugins.view.as_ref().unwrap().session_id;
    let initial_gen = rt.state.plugins.view.as_ref().unwrap().generation;
    assert!(initial_session >= 1 && initial_gen >= 1);

    // Seed a list, trigger LoadMore, then press Down before the response arrives.
    send_demo_frame(
        &mut rt,
        initial_gen,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "list".into(),
                title: "List".into(),
                has_more: true,
                sections: vec![ListSection {
                    items: vec![
                        ListItem {
                            id: "a".into(),
                            title: "Alpha".into(),
                            ..ListItem::default()
                        },
                        ListItem {
                            id: "b".into(),
                            title: "Beta".into(),
                            ..ListItem::default()
                        },
                    ],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    let load_more_gen = rt.state.plugins.view.as_ref().unwrap().generation;
    send(&mut rt, key(Key::Down));
    assert_eq!(
        rt.state.plugins.view.as_ref().unwrap().generation,
        load_more_gen,
        "arrow movement must not bump the navigation/action generation"
    );

    // A NoView/IndexSync error (session_id: None) must not clobber the open plugin view.
    rt.update(|s, tx| {
        s.plugins.view.as_mut().unwrap().loading = true;
        s.finish_plugin_event(
            crate::plugins::PluginHostEvent::Error {
                plugin_id: "demo".into(),
                session_id: None,
                generation: 0,
                message: "background sync failed".into(),
            },
            tx,
        );
    });
    assert!(rt.state.plugins.view.as_ref().unwrap().loading);
    assert!(rt.state.plugins.view.as_ref().unwrap().error.is_none());

    // Duplicate NavDirective::Push with the same view_id must not create 2 deep.
    send_demo_frame(
        &mut rt,
        load_more_gen,
        RenderFrame {
            nav: NavDirective::Push,
            view: Some(View::List(ListView {
                id: "list".into(),
                title: "List".into(),
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    assert_eq!(rt.state.plugins.view.as_ref().unwrap().stack.len(), 1);
}

#[test]
fn plugin_oauth_in_flight_prevents_focus_loss_teardown() {
    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    rt.state.settings.close_on_focus_loss = true;
    rt.state.focused_once = true;
    rt.state.visible = true;

    rt.update(|s, tx| {
        s.set_plugin_oauth_in_flight(true, tx);
        s.on_window_focus(false, tx);
    });
    assert!(rt.state.visible);
    assert!(rt.state.plugins.view.is_some());

    rt.update(|s, tx| {
        s.set_plugin_oauth_in_flight(false, tx);
    });
    assert!(rt.state.visible);
}

#[test]
fn plugin_concealed_copy_omits_secret_from_toast_message() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, ListItem, ListSection, ListView,
        NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "secret-list".into(),
                title: "Secrets".into(),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "s1".into(),
                        title: "API Key".into(),
                        actions: Some(ActionPanel {
                            sections: vec![ActionSection {
                                title: None,
                                actions: vec![Action {
                                    id: "copy-secret".into(),
                                    title: "Copy Secret".into(),
                                    kind: ActionKind::CopyText {
                                        text: "super-secret-value-123".into(),
                                        conceal: true,
                                    },
                                    ..Action::default()
                                }],
                            }],
                        }),
                        ..ListItem::default()
                    }],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    rt.update(|s, _| {
        let mut p = settings_plugin_discovered();
        p.manifest.id = "demo".into();
        p.manifest.permissions.clipboard = true;
        s.plugins.installed.push(p);
    });
    send(&mut rt, key(Key::Enter));
    let toast = rt
        .state
        .plugins
        .view
        .as_ref()
        .unwrap()
        .toast
        .as_ref()
        .expect("toast after concealed copy");
    assert_eq!(toast.title, "Copied privately");
    assert!(
        toast.message.is_none(),
        "concealed copy toast must not leak the secret value"
    );
}
