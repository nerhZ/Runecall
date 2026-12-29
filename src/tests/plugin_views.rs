use super::*;

// ---- Plugin views ----------------------------------------------------------------------------

#[test]
fn plugin_view_renders_list_grid_detail_and_form_with_stable_query_slot() {
    use runecall_plugin_proto::ui::{
        DetailContent, DetailView, FormField, FormFieldKind, FormView, GridAspect, GridItem,
        GridSection, GridView, IconRef, IconSource, NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    assert!(rt.find("query-slot").is_some());
    open_demo_plugin(&mut rt);
    assert_eq!(rt.state.overlays.subview, Some(SubView::Plugin));
    assert!(rt.state.plugins.view.as_ref().unwrap().loading);
    assert!(rt.find("query-slot").is_some());

    send_demo_frame(
        &mut rt,
        0,
        plugin_list_frame("root", "Root", true, &[("a", "Alpha"), ("b", "Beta")]),
    );
    assert!(rt.find("plugin-list").is_some());
    assert!(rt.find("plugin-list-item-0").is_some());
    assert!(rt.find("query-slot").is_some());

    let grid = RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::Grid(GridView {
            id: "grid".into(),
            title: "Grid".into(),
            columns: 4,
            aspect: GridAspect::Portrait2x3,
            sections: vec![GridSection {
                title: Some("Games".into()),
                subtitle: None,
                items: vec![GridItem {
                    id: "game-1".into(),
                    title: "Game One".into(),
                    image: IconRef {
                        source: IconSource::Emoji("🎮".into()),
                        tint: None,
                        rounded: true,
                    },
                    ..GridItem::default()
                }],
            }],
            ..GridView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    };
    send_demo_frame(&mut rt, 0, grid);
    assert!(rt.find("plugin-grid").is_some());
    assert!(rt.find("plugin-grid-item-0").is_some());
    assert!(rt.find("query-slot").is_some());

    let detail = RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::Detail(DetailView {
            id: "detail".into(),
            title: "Detail".into(),
            content: DetailContent {
                markdown: Some("# Heading\n\nBody copy".into()),
                image: Some(IconRef {
                    source: IconSource::Named("book".into()),
                    tint: None,
                    rounded: true,
                }),
                metadata: vec![runecall_plugin_proto::ui::MetadataItem::Label {
                    title: "Label".into(),
                    value: "Value".into(),
                    tone: runecall_plugin_proto::ui::Tone::Accent,
                }],
                markdown_first: false,
                separate_boxes: false,
            },
            actions: None,
            ..DetailView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    };
    send_demo_frame(&mut rt, 0, detail);
    assert!(rt.find("plugin-detail").is_some());
    assert!(rt.find("plugin-detail-meta").is_some());
    assert!(rt.find("query-slot").is_some());

    let form = RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::Form(FormView {
            id: "form".into(),
            title: "Form".into(),
            submit_label: "Save".into(),
            fields: vec![
                FormField {
                    id: "name".into(),
                    label: "Name".into(),
                    required: true,
                    kind: FormFieldKind::Text {
                        value: "Alex".into(),
                        placeholder: None,
                    },
                    ..FormField::default()
                },
                FormField {
                    id: "agree".into(),
                    label: "Agree".into(),
                    kind: FormFieldKind::Checkbox {
                        value: true,
                        checkbox_label: Some("I agree".into()),
                    },
                    ..FormField::default()
                },
            ],
            ..FormView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    };
    send_demo_frame(&mut rt, 0, form);
    assert!(rt.find("plugin-form").is_some());
    assert!(rt.find("plugin-form-submit").is_some());
    assert!(rt.find("query-slot").is_some());

    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.subview, None);
    assert!(rt.state.plugins.view.is_none());
    assert!(rt.find("query-slot").is_some());
    assert!(rt.find("plugin-view").is_none());
}

#[test]
fn plugin_retain_loading_preserves_mounted_list_and_final_swap() {
    use runecall_plugin_proto::ui::{NavDirective, RenderFrame, View};

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        plugin_list_frame("root", "Root", true, &[("a", "Alpha"), ("b", "Beta")]),
    );
    settle(&mut rt);

    let initial_list = rt.presented("plugin-list").expect("list laid out").0;
    let initial_path = element_paths_for_key(&rt, "plugin-list");
    let assert_list_rect = |rt: &Runtime<AppState>| {
        let actual = rt.presented("plugin-list").expect("list laid out").0;
        for index in 0..4 {
            assert!(
                (actual[index] - initial_list[index]).abs() < 0.05,
                "retained plugin list moved: {actual:?} vs {initial_list:?}"
            );
        }
    };
    rt.update(|s, _| {
        let entry = s.plugins.view.as_mut().unwrap().top_mut().unwrap();
        entry.selected_index = 1;
        entry.scroll_offset = 42.0;
        entry.scroll_max = 100.0;
        entry.scroll_measured = true;
    });

    let mut loading = plugin_list_frame("root", "Loading", true, &[]);
    loading.nav = NavDirective::Retain;
    let Some(View::List(view)) = loading.view.as_mut() else {
        panic!("list loading frame");
    };
    view.is_loading = true;
    send_demo_frame(&mut rt, 0, loading);

    assert!(rt.state.plugins.view.as_ref().unwrap().loading);
    assert!(rt.state.plugins.view.as_ref().unwrap().retained_loading);
    assert!(rt.find("plugin-list").is_some());
    assert!(rt.find("plugin-list-item-0").is_some());
    assert!(rt.find("plugin-loading").is_some());
    assert!(rt.find("plugin-loading-state").is_none());
    assert!(rt.find("query-slot").is_some());
    assert_eq!(rt.presented_focus_key(), Some("query"));
    assert_eq!(element_paths_for_key(&rt, "plugin-list"), initial_path);
    assert_list_rect(&rt);
    {
        let entry = rt.state.plugins.view.as_ref().unwrap().top().unwrap();
        assert_eq!(entry.selected_index, 1);
        assert_eq!(entry.scroll_offset, 42.0);
        let View::List(view) = &entry.view else {
            panic!("retained list");
        };
        assert_eq!(view.title, "Root");
        assert_eq!(view.sections[0].items.len(), 2);
    }

    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Noop,
            ..RenderFrame::default()
        },
    );
    assert!(rt.state.plugins.view.as_ref().unwrap().loading);
    assert!(rt.state.plugins.view.as_ref().unwrap().retained_loading);
    assert!(rt.find("plugin-list-item-0").is_some());
    assert_list_rect(&rt);

    let mut done = plugin_list_frame("root", "Root", true, &[("c", "Gamma"), ("d", "Delta")]);
    done.nav = NavDirective::Retain;
    send_demo_frame(&mut rt, 0, done);

    assert!(!rt.state.plugins.view.as_ref().unwrap().loading);
    assert!(!rt.state.plugins.view.as_ref().unwrap().retained_loading);
    assert!(rt.find("plugin-list").is_some());
    assert!(rt.find("query-slot").is_some());
    assert_eq!(rt.presented_focus_key(), Some("query"));
    assert_eq!(element_paths_for_key(&rt, "plugin-list"), initial_path);
    assert_list_rect(&rt);
    {
        let entry = rt.state.plugins.view.as_ref().unwrap().top().unwrap();
        assert_eq!(entry.selected_index, 1);
        assert_eq!(entry.scroll_offset, 42.0);
        let View::List(view) = &entry.view else {
            panic!("final list");
        };
        assert_eq!(view.sections[0].items[0].title, "Gamma");
        assert_eq!(view.sections[0].items[1].title, "Delta");
    }
}

#[test]
fn plugin_host_pop_clears_retained_loading() {
    use runecall_plugin_proto::ui::{Action, ActionKind, NavDirective, RenderFrame, View};

    for pop_to_root in [false, true] {
        let (mut rt, _host) = runtime();
        open_demo_plugin(&mut rt);
        send_demo_frame(
            &mut rt,
            0,
            plugin_list_frame("root", "Root", true, &[("a", "Alpha")]),
        );
        let mut push = plugin_list_frame("child", "Child", true, &[("b", "Beta")]);
        push.nav = NavDirective::Push;
        send_demo_frame(&mut rt, 0, push);
        assert_eq!(rt.state.plugins.view.as_ref().unwrap().stack.len(), 2);

        let mut loading = plugin_list_frame("child", "Loading", true, &[]);
        loading.nav = NavDirective::Retain;
        let Some(View::List(view)) = loading.view.as_mut() else {
            panic!("list loading frame");
        };
        view.is_loading = true;
        send_demo_frame(&mut rt, 0, loading);
        assert!(rt.state.plugins.view.as_ref().unwrap().retained_loading);

        if pop_to_root {
            rt.update(|s, tx| {
                s.execute_plugin_action(
                    Action {
                        id: "root".into(),
                        kind: ActionKind::PopToRoot,
                        ..Action::default()
                    },
                    "",
                    tx,
                );
            });
            rt.frame(1.0 / 60.0);
        } else {
            send(&mut rt, key(Key::Escape));
        }

        {
            let view = rt.state.plugins.view.as_ref().unwrap();
            assert_eq!(view.stack.len(), 1);
            assert_eq!(view.active_view_id(), Some("root"));
            assert!(
                !view.loading,
                "loading stayed set after pop_to_root={pop_to_root}"
            );
            assert!(
                !view.retained_loading,
                "retained loading stayed set after pop_to_root={pop_to_root}"
            );
        }
        assert!(rt.find("plugin-loading").is_none());

        send_demo_frame(
            &mut rt,
            0,
            RenderFrame {
                nav: NavDirective::Noop,
                ..RenderFrame::default()
            },
        );
        let view = rt.state.plugins.view.as_ref().unwrap();
        assert!(!view.loading);
        assert!(!view.retained_loading);
        assert!(rt.find("plugin-loading").is_none());
    }
}

#[test]
fn plugin_escape_unwinds_confirm_panel_query_pop_exit_in_order() {
    use runecall_plugin_proto::ui::{Action, ActionKind, ConfirmDialog, NavDirective};

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        plugin_list_frame("root", "Root", true, &[("item-1", "Item One")]),
    );
    let mut push = plugin_list_frame("child", "Child", true, &[("item-2", "Item Two")]);
    push.nav = NavDirective::Push;
    send_demo_frame(&mut rt, 0, push);
    assert_eq!(rt.state.plugins.view.as_ref().unwrap().stack.len(), 2);

    rt.update(|s, _tx| {
        let plugin = s.plugins.view.as_mut().unwrap();
        plugin.action_panel_open = true;
        plugin.action_panel_index = 0;
        plugin.top_mut().unwrap().query = "night".into();
        s.search.query = rune::TextEdit::new("night");
        let action = Action {
            id: "delete".into(),
            title: "Delete".into(),
            confirm: Some(ConfirmDialog {
                title: "Delete item?".into(),
                ..ConfirmDialog::default()
            }),
            kind: ActionKind::Callback {
                payload: serde_json::Value::Null,
            },
            ..Action::default()
        };
        assert!(plugin.gate_action("item-1", &action));
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.find("plugin-confirm-dialog").is_some());
    assert!(rt.find("plugin-action-drawer").is_some());

    let expected = [
        EscLayer::PluginConfirm,
        EscLayer::PluginActionPanel,
        EscLayer::PluginQuery,
        EscLayer::PluginPop,
        EscLayer::PluginExit,
    ];
    for (index, layer) in expected.into_iter().enumerate() {
        assert_eq!(rt.state.esc_layer(), layer, "step {index}");
        send(&mut rt, key(Key::Escape));
        let plugin = rt.state.plugins.view.as_ref();
        match layer {
            EscLayer::PluginConfirm => {
                assert!(plugin.unwrap().pending_confirm.is_none());
                assert!(plugin.unwrap().action_panel_open);
            }
            EscLayer::PluginActionPanel => {
                assert!(!plugin.unwrap().action_panel_open);
            }
            EscLayer::PluginQuery => {
                assert_eq!(plugin.unwrap().top().unwrap().query, "");
                assert_eq!(rt.state.search.query.text, "");
                assert_eq!(plugin.unwrap().stack.len(), 2);
            }
            EscLayer::PluginPop => {
                assert_eq!(plugin.unwrap().stack.len(), 1);
                assert_eq!(plugin.unwrap().active_view_id(), Some("root"));
            }
            EscLayer::PluginExit => {
                assert!(plugin.is_none());
                assert_eq!(rt.state.overlays.subview, None);
            }
            _ => unreachable!(),
        }
    }
    assert!(rt.find("query-slot").is_some());
}

#[test]
fn plugin_client_filtering_stays_local_without_event_search_changed() {
    let (mut rt, host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        plugin_list_frame(
            "root",
            "Root",
            true,
            &[("a", "Midnight City"), ("b", "Starburst")],
        ),
    );
    let before = host.plugin_requests();
    paste(&mut rt, "MIDNIGHT");
    rt.frame(1.0 / 60.0);
    let after = host.plugin_requests();
    assert_eq!(
        before.len(),
        after.len(),
        "client filtering must not send extra plugin requests"
    );
    assert!(
        !after.iter().any(|request| matches!(
            request,
            crate::plugins::PluginHostRequest::EventSearchChanged { .. }
        )),
        "client filtering must not dispatch EventSearchChanged"
    );
    let plugin = rt.state.plugins.view.as_ref().unwrap();
    let filtered = plugin.filtered_list_items();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].items.len(), 1);
    assert_eq!(filtered[0].items[0].title, "Midnight City");
    assert!(rt.find("plugin-list").is_some());
}

#[test]
fn plugin_no_view_command_dispatches_and_shows_toast_hud() {
    use runecall_plugin_proto::rpc::CommandOutcome;
    use runecall_plugin_proto::ui::{Toast, ToastStyle};

    let (mut rt, host) = runtime();
    rt.update(|s, _tx| s.run_plugin_no_view("demo".into(), "refresh".into()));
    assert!(host.plugin_requests().iter().any(|request| matches!(
        request,
        crate::plugins::PluginHostRequest::CommandNoView { plugin_id, params }
            if plugin_id == "demo" && params.command_id == "refresh"
    )));

    rt.update(|s, tx| {
        s.finish_plugin_event(
            crate::plugins::PluginHostEvent::NoViewOutcome {
                plugin_id: "demo".into(),
                command_id: "refresh".into(),
                outcome: CommandOutcome {
                    toast: Some(Toast {
                        title: "Library refreshed".into(),
                        message: Some("8 games synced".into()),
                        style: ToastStyle::Success,
                    }),
                    close_overlay: false,
                },
            },
            tx,
        );
    });
    rt.frame(1.0 / 60.0);
    let notice = rt.state.overlays.notice.as_ref().expect("notice shown");
    assert_eq!(notice.text, "Library refreshed");
    assert_eq!(notice.tone, NoticeTone::Success);
    assert!(
        host.huds()
            .iter()
            .any(|(title, body)| title == "Library refreshed" && body == "8 games synced")
    );
}

#[test]
fn cached_plugin_index_entries_search_without_plugin_requests() {
    use runecall_plugin_proto::manifest::PermissionsSpec;
    use runecall_plugin_proto::rpc::IndexEntry;
    use runecall_plugin_proto::ui::ActionKind;

    let (mut rt, host) = runtime();
    let plugin = demo_plugin_discovered(PermissionsSpec {
        open_uri: vec!["steam".into()],
        ..PermissionsSpec::default()
    });
    host.set_discovered_plugins(vec![plugin], Vec::new());
    rt.update(|s, _tx| {
        s.reload_plugins();
        s.plugins.indices.insert(
            "demo".into(),
            vec![IndexEntry {
                id: "hades-2".into(),
                title: "Hades II".into(),
                subtitle: Some("Steam library".into()),
                keywords: vec!["game".into(), "roguelike".into()],
                icon: None,
                action: ActionKind::OpenUri {
                    uri: "steam://run/1145350".into(),
                },
            }],
        );
        s.invalidate_snapshot();
    });
    let requests_before = host.plugin_requests().len();
    rt.update(|s, _tx| s.set_query_text("hades"));
    rt.frame(1.0 / 60.0);
    let row_index = rt
        .state
        .search
        .results
        .iter()
        .position(|row| row.id == "plugin-index:demo:hades-2")
        .expect("cached index entry should appear in root search");
    assert_eq!(rt.state.search.results[row_index].kind, RowKind::Plugin);
    assert!(matches!(
        rt.state.search.results[row_index].action,
        crate::model::Action::PluginIndexEntry { .. }
    ));
    assert_eq!(
        host.plugin_requests().len(),
        requests_before,
        "searching cached index entries must not spawn or message a plugin"
    );

    rt.update(|s, _tx| s.search.selected = row_index);
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert!(host.launches().iter().any(|target| matches!(
        target,
        LaunchTarget::Url(url) if url == "steam://run/1145350"
    )));
}

#[test]
fn plugin_fixture_scenes_render_their_native_views() {
    let cases = [
        ("plugin-list", "plugin-list"),
        ("plugin-grid", "plugin-grid"),
        ("plugin-detail", "plugin-detail"),
        ("plugin-form", "plugin-form"),
    ];
    for (scene_name, expected_key) in cases {
        let (mut rt, _host) = runtime();
        let scene = fixtures::SCENES
            .iter()
            .find(|(name, _)| *name == scene_name)
            .map(|(_, scene)| *scene)
            .expect("fixture scene exists");
        rt.update(|s, _tx| scene(s));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.overlays.subview,
            Some(SubView::Plugin),
            "{scene_name}"
        );
        assert!(rt.find("plugin-view").is_some(), "{scene_name}");
        assert!(
            rt.find(expected_key).is_some(),
            "{scene_name} -> {expected_key}"
        );
        assert!(
            rt.find("query-slot").is_some(),
            "{scene_name} keeps query slot"
        );
    }
}

#[test]
fn plugin_toggle_detail_action_shows_and_hides_split_pane() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, DetailContent, ListItem, ListSection,
        ListView, NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    let view = ListView {
        id: "root".into(),
        title: "Root".into(),
        sections: vec![ListSection {
            title: Some("Items".into()),
            subtitle: None,
            items: vec![ListItem {
                id: "a".into(),
                title: "Alpha".into(),
                detail: Some(DetailContent {
                    markdown: Some("## Preview".into()),
                    ..DetailContent::default()
                }),
                ..ListItem::default()
            }],
        }],
        root_actions: Some(ActionPanel {
            sections: vec![ActionSection {
                title: Some("View".into()),
                actions: vec![Action {
                    id: "toggle-detail".into(),
                    title: "Toggle details".into(),
                    kind: ActionKind::ToggleDetail,
                    ..Action::default()
                }],
            }],
        }),
        ..ListView::default()
    };
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(view)),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    let showing_detail = |rt: &Runtime<AppState>| {
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .showing_detail
    };
    assert!(!showing_detail(&rt));
    assert!(rt.find("plugin-detail-pane").is_none());

    send(&mut rt, key(Key::Enter));
    assert!(
        showing_detail(&rt),
        "ToggleDetail must flip entry.showing_detail"
    );
    assert!(
        rt.find("plugin-detail-pane").is_some(),
        "split detail pane should render when entry.showing_detail is true"
    );

    send(&mut rt, key(Key::Enter));
    assert!(!showing_detail(&rt));
    assert!(
        rt.find("plugin-detail-pane").is_none(),
        "split detail pane should hide when entry.showing_detail is false"
    );
}

#[test]
fn plugin_form_text_field_typing_updates_submitted_values() {
    use runecall_plugin_proto::ui::{
        FormField, FormFieldKind, FormView, NavDirective, RenderFrame, View,
    };

    let (mut rt, host) = runtime();
    open_demo_plugin(&mut rt);
    let form = RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::Form(FormView {
            id: "settings".into(),
            title: "Settings".into(),
            submit_label: "Save".into(),
            fields: vec![
                FormField {
                    id: "name".into(),
                    label: "Name".into(),
                    required: true,
                    kind: FormFieldKind::Text {
                        value: String::new(),
                        placeholder: Some("Your name".into()),
                    },
                    ..FormField::default()
                },
                FormField {
                    id: "secret".into(),
                    label: "Secret".into(),
                    kind: FormFieldKind::Password {
                        value: "hunter2".into(),
                        placeholder: None,
                    },
                    ..FormField::default()
                },
                FormField {
                    id: "bio".into(),
                    label: "Bio".into(),
                    kind: FormFieldKind::TextArea {
                        value: "Initial bio".into(),
                        placeholder: None,
                    },
                    ..FormField::default()
                },
                FormField {
                    id: "agree".into(),
                    label: "Agree".into(),
                    kind: FormFieldKind::Checkbox {
                        value: true,
                        checkbox_label: Some("I agree".into()),
                    },
                    ..FormField::default()
                },
            ],
            ..FormView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    };
    send_demo_frame(&mut rt, 0, form);
    assert!(rt.find("plugin-form-input-name").is_some());
    assert!(rt.find("plugin-form-input-secret").is_some());
    assert!(rt.find("plugin-form-input-bio").is_some());
    assert!(
        rt.state
            .plugins
            .view
            .as_ref()
            .and_then(|view| view.form_edits.get("secret"))
            .is_some_and(rune::TextEdit::is_secure)
    );

    rt.update(|_, tx| tx.focus("plugin-form-input-name", true));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.presented_focus_key(),
        Some("plugin-form-input-name"),
        "form text field should accept focus"
    );
    paste(&mut rt, "Ada");
    let plugin = rt.state.plugins.view.as_ref().unwrap();
    assert_eq!(
        plugin.top().unwrap().form_values.get("name"),
        Some(&serde_json::Value::String("Ada".into()))
    );

    send(&mut rt, with_mods(Key::Enter, ctrl()));
    let submitted = host
        .plugin_requests()
        .into_iter()
        .rev()
        .find_map(|request| match request {
            crate::plugins::PluginHostRequest::EventFormSubmitted {
                plugin_id, params, ..
            } if plugin_id == "demo" => Some(params),
            _ => None,
        })
        .expect("Ctrl+Enter should submit the form");
    assert_eq!(
        submitted.values.get("name"),
        Some(&serde_json::Value::String("Ada".into()))
    );
    assert_eq!(
        submitted.values.get("secret"),
        Some(&serde_json::Value::String("hunter2".into()))
    );
    assert_eq!(
        submitted.values.get("bio"),
        Some(&serde_json::Value::String("Initial bio".into()))
    );
}
