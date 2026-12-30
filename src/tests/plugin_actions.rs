use super::*;

#[test]
fn plugin_query_syncs_across_push_pop_and_prefix_open() {
    use runecall_plugin_proto::ui::{
        ListItem, ListSection, ListView, NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.open_plugin_command_with_query(
            "demo".into(),
            "open".into(),
            "Open Demo".into(),
            "portal".into(),
            tx,
        );
    });
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "root".into(),
                title: "Root".into(),
                client_filtering: true,
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "p1".into(),
                        title: "Portal 2".into(),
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
    assert_eq!(rt.state.search.query.text, "portal");
    assert_eq!(
        rt.state.plugins.view.as_ref().unwrap().top().unwrap().query,
        "portal"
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
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    assert_eq!(rt.state.search.query.text, "");
    assert_eq!(rt.state.esc_layer(), EscLayer::PluginPop);

    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.plugins.view.as_ref().unwrap().stack.len(), 1);
    assert_eq!(rt.state.search.query.text, "portal");
}

#[test]
fn plugin_form_keys_and_validation_focus() {
    use runecall_plugin_proto::ui::{
        FilterOption, FormField, FormFieldKind, FormView, NavDirective, RenderFrame, View,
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
                id: "settings-form".into(),
                title: "Settings".into(),
                fields: vec![
                    FormField {
                        id: "token".into(),
                        label: "Token".into(),
                        required: true,
                        kind: FormFieldKind::Text {
                            value: String::new(),
                            placeholder: None,
                        },
                        ..FormField::default()
                    },
                    FormField {
                        id: "region".into(),
                        label: "Region".into(),
                        required: false,
                        kind: FormFieldKind::Dropdown {
                            value: Some("us".into()),
                            options: vec![
                                FilterOption {
                                    id: "us".into(),
                                    label: "US".into(),
                                },
                                FilterOption {
                                    id: "eu".into(),
                                    label: "EU".into(),
                                },
                            ],
                        },
                        ..FormField::default()
                    },
                    FormField {
                        id: "enabled".into(),
                        label: "Enabled".into(),
                        required: true,
                        kind: FormFieldKind::Checkbox {
                            value: false,
                            checkbox_label: Some("Enable".into()),
                        },
                        ..FormField::default()
                    },
                ],
                ..FormView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.search.query.focused);

    // Invalid submit keeps user in form and focuses first invalid field.
    rt.update(|s, tx| s.submit_plugin_form_ui(tx));
    assert_eq!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .form_focus_index,
        0
    );

    // Plain Enter / letters must not be hijacked into plugin query.
    send(&mut rt, key(Key::Text("a".into())));
    assert_eq!(rt.state.search.query.text, "");

    // Keyboard toggle/cycle helpers mutate form values.
    rt.update(|s, tx| {
        s.toggle_plugin_form_checkbox("enabled", tx);
        s.cycle_plugin_form_dropdown("region", 1, tx);
    });
    let values = &rt
        .state
        .plugins
        .view
        .as_ref()
        .unwrap()
        .top()
        .unwrap()
        .form_values;
    assert_eq!(values["enabled"], serde_json::json!(true));
    assert_eq!(values["region"], serde_json::json!("eu"));
}

#[test]
fn plugin_custom_action_shortcut_dispatches_and_respects_confirm() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, ConfirmDialog, ListItem, ListSection,
        ListView, NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "shortcuts".into(),
                title: "Shortcuts".into(),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "item-1".into(),
                        title: "Track".into(),
                        actions: Some(ActionPanel {
                            sections: vec![ActionSection {
                                title: None,
                                actions: vec![Action {
                                    id: "uninstall".into(),
                                    title: "Uninstall".into(),
                                    shortcut: Some("Ctrl+Shift+U".into()),
                                    confirm: Some(ConfirmDialog {
                                        title: "Uninstall?".into(),
                                        destructive: true,
                                        ..ConfirmDialog::default()
                                    }),
                                    kind: ActionKind::Pop,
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
    let ev = with_mods(
        Key::Command('u'),
        Mods {
            ctrl: true,
            shift: true,
            ..Mods::NONE
        },
    );
    send(&mut rt, ev);
    let pending = rt
        .state
        .plugins
        .view
        .as_ref()
        .unwrap()
        .pending_confirm
        .as_ref()
        .expect("shortcut should trigger confirm dialog");
    assert_eq!(pending.action.id, "uninstall");
    assert!(!pending.focus_cancel);
}

#[test]
fn plugin_confirm_modal_tab_switches_to_cancel() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, ConfirmDialog, ListItem, ListSection,
        ListView, NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "confirm-list".into(),
                title: "Confirm".into(),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "c1".into(),
                        title: "Danger".into(),
                        actions: Some(ActionPanel {
                            sections: vec![ActionSection {
                                title: None,
                                actions: vec![Action {
                                    id: "delete".into(),
                                    title: "Delete".into(),
                                    confirm: Some(ConfirmDialog {
                                        title: "Delete item?".into(),
                                        destructive: true,
                                        ..ConfirmDialog::default()
                                    }),
                                    kind: ActionKind::Pop,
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
    send(&mut rt, key(Key::Enter));
    assert!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .pending_confirm
            .is_some()
    );

    send(&mut rt, key(Key::Tab));
    assert!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .pending_confirm
            .as_ref()
            .unwrap()
            .focus_cancel
    );

    send(&mut rt, key(Key::Enter));
    assert!(
        rt.state.plugins.view.is_some(),
        "cancel must not execute pop"
    );
    assert!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .pending_confirm
            .is_none()
    );
}

#[test]
fn plugin_action_drawer_locks_keys_and_closes_on_local_action() {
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
                id: "drawer-list".into(),
                title: "Drawer".into(),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "d1".into(),
                        title: "One".into(),
                        actions: Some(ActionPanel {
                            sections: vec![ActionSection {
                                title: None,
                                actions: vec![Action {
                                    id: "copy".into(),
                                    title: "Copy ID".into(),
                                    kind: ActionKind::CopyText {
                                        text: "d1".into(),
                                        conceal: false,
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
    rt.update(|s, tx| s.toggle_plugin_action_panel(tx));
    assert!(rt.state.plugins.view.as_ref().unwrap().action_panel_open);

    // Unhandled typing must stay locked while the action drawer is open.
    send(&mut rt, key(Key::Text("x".into())));
    assert_eq!(rt.state.search.query.text, "");
    assert!(rt.state.plugins.view.as_ref().unwrap().action_panel_open);

    // Local CopyText activation closes the drawer.
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.plugins.view.as_ref().unwrap().action_panel_open);
}

#[test]
fn plugin_list_right_arrow_opens_action_drawer_without_grid_capability() {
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
                id: "right-list".into(),
                title: "Right".into(),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "d1".into(),
                        title: "One".into(),
                        actions: Some(ActionPanel {
                            sections: vec![ActionSection {
                                title: None,
                                actions: vec![Action {
                                    id: "copy".into(),
                                    title: "Copy ID".into(),
                                    kind: ActionKind::CopyText {
                                        text: "d1".into(),
                                        conceal: false,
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

    // Empty query, no grid capability declared: Right opens the drawer,
    // mirroring built-in rows.
    send(&mut rt, key(Key::Right));
    assert!(rt.state.plugins.view.as_ref().unwrap().action_panel_open);

    // While the drawer is open it keeps key routing: Right must not toggle
    // it closed behind the filter input.
    send(&mut rt, key(Key::Right));
    assert!(rt.state.plugins.view.as_ref().unwrap().action_panel_open);

    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.plugins.view.as_ref().unwrap().action_panel_open);
}

#[test]
fn plugin_list_right_arrow_preserves_caret_movement_mid_query() {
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
                id: "caret-list".into(),
                title: "Caret".into(),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "d1".into(),
                        title: "One".into(),
                        actions: Some(ActionPanel {
                            sections: vec![ActionSection {
                                title: None,
                                actions: vec![Action {
                                    id: "copy".into(),
                                    title: "Copy ID".into(),
                                    kind: ActionKind::CopyText {
                                        text: "d1".into(),
                                        conceal: false,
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

    // Type a query, then move the caret into the middle of the text.
    send(&mut rt, key(Key::Text("ab".into())));
    assert_eq!(rt.state.search.query.text, "ab");
    send(&mut rt, key(Key::Left));
    assert_eq!(rt.state.search.query.focus, 1);

    // Right with the caret mid-text must move the caret, not open the drawer.
    send(&mut rt, key(Key::Right));
    assert!(!rt.state.plugins.view.as_ref().unwrap().action_panel_open);
    assert_eq!(rt.state.search.query.focus, 2);

    // Caret back at the end: Right now opens the drawer.
    send(&mut rt, key(Key::Right));
    assert!(rt.state.plugins.view.as_ref().unwrap().action_panel_open);
}

#[test]
fn plugin_grid_capability_reserves_right_arrow_plugin_wide() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, ListItem, ListSection, ListView,
        NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    // The plugin declared the grid capability at handshake: Right stays
    // reserved for navigation plugin-wide, even on list screens.
    rt.update(|s, tx| {
        s.finish_plugin_event(
            crate::plugins::PluginHostEvent::Capabilities {
                plugin_id: "demo".into(),
                capabilities: vec!["list".into(), "grid".into()],
            },
            tx,
        );
    });
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "grid-list".into(),
                title: "Grid plugin list".into(),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "d1".into(),
                        title: "One".into(),
                        actions: Some(ActionPanel {
                            sections: vec![ActionSection {
                                title: None,
                                actions: vec![Action {
                                    id: "copy".into(),
                                    title: "Copy ID".into(),
                                    kind: ActionKind::CopyText {
                                        text: "d1".into(),
                                        conceal: false,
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

    send(&mut rt, key(Key::Right));
    assert!(!rt.state.plugins.view.as_ref().unwrap().action_panel_open);

    // Ctrl+K remains the drawer shortcut for grid-capable plugins.
    send(&mut rt, with_mods(Key::Text("k".into()), ctrl()));
    assert!(rt.state.plugins.view.as_ref().unwrap().action_panel_open);
}

#[test]
fn plugin_split_detail_pane_right_arrow_focus_scroll_and_left_return() {
    use runecall_plugin_proto::ui::{
        DetailContent, ListItem, ListSection, ListView, MetadataItem, NavDirective, RenderFrame,
        Tone, View,
    };

    let (mut rt, _host) = runtime();
    // Instant scrolls so the measured offset reflects each key immediately.
    rt.update(|s, _| s.settings.reduced_motion = true);
    open_demo_plugin(&mut rt);
    let long_markdown = (0..80)
        .map(|i| format!("Line {i} of the note body."))
        .collect::<Vec<_>>()
        .join("\n\n");
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "pane-list".into(),
                title: "Pane".into(),
                showing_detail: true,
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "d1".into(),
                        title: "One".into(),
                        detail: Some(DetailContent {
                            markdown: Some(long_markdown),
                            metadata: vec![MetadataItem::Label {
                                title: "Words".into(),
                                value: "640".into(),
                                tone: Tone::Neutral,
                            }],
                            ..DetailContent::default()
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
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);

    let focused = |rt: &Runtime<AppState>| {
        rt.state
            .plugins
            .view
            .as_ref()
            .and_then(|view| view.top())
            .is_some_and(|entry| entry.split_detail_focused)
    };
    let scroll_offset = |rt: &Runtime<AppState>| {
        rt.state
            .plugins
            .view
            .as_ref()
            .and_then(|view| view.top())
            .map(|entry| entry.split_detail_scroll.offset())
            .unwrap_or(0.0)
    };

    // The pane measured its scroll range during the renders above.
    assert!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .split_detail_scroll
            .max()
            > 0.0,
        "split detail pane should overflow"
    );

    // Right arrow moves keyboard focus into the split detail pane.
    assert!(!focused(&rt));
    send(&mut rt, key(Key::Right));
    assert!(focused(&rt), "Right should focus the split detail pane");
    assert_eq!(rt.state.esc_layer(), EscLayer::PluginSplitDetail);

    // Home/End scroll the pane while it holds focus.
    let commits_before = rt.stats.commits;
    send(&mut rt, key(Key::End));
    assert!(
        rt.stats.commits > commits_before,
        "fade change must rebuild the view"
    );
    assert!(
        scroll_offset(&rt) > 0.0,
        "End should scroll the pane to its bottom"
    );
    let commits_before_home = rt.stats.commits;
    send(&mut rt, key(Key::Home));
    assert!(
        rt.stats.commits > commits_before_home,
        "Home fade change must rebuild the view"
    );
    assert_eq!(scroll_offset(&rt), 0.0);

    // Left arrow returns focus to the list.
    send(&mut rt, key(Key::Left));
    assert!(!focused(&rt), "Left should return focus to the list");

    // Right focuses again; Escape unwinds the pane focus before the query.
    send(&mut rt, key(Key::Right));
    assert!(focused(&rt));
    send(&mut rt, key(Key::Escape));
    assert!(
        !focused(&rt),
        "Escape should return focus to the list before clearing the query"
    );
}

#[test]
fn plugin_split_detail_scroll_remeasures_after_selection_change() {
    use runecall_plugin_proto::ui::{
        DetailContent, ListItem, ListSection, ListView, NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    rt.update(|s, _| s.settings.reduced_motion = true);
    open_demo_plugin(&mut rt);
    let long_markdown = (0..80)
        .map(|i| format!("Line {i} of the note body."))
        .collect::<Vec<_>>()
        .join("\n\n");
    let item = |id: &str, title: &str| ListItem {
        id: id.into(),
        title: title.into(),
        detail: Some(DetailContent {
            markdown: Some(long_markdown.clone()),
            ..DetailContent::default()
        }),
        ..ListItem::default()
    };
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "equal-pane-list".into(),
                title: "Pane".into(),
                showing_detail: true,
                sections: vec![ListSection {
                    items: vec![item("d1", "One"), item("d2", "Two")],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    let selected_index = |rt: &Runtime<AppState>| {
        rt.state
            .plugins
            .view
            .as_ref()
            .and_then(|view| view.top())
            .map(|entry| entry.selected_index)
            .unwrap_or(0)
    };
    let scroll_offset = |rt: &Runtime<AppState>| {
        rt.state
            .plugins
            .view
            .as_ref()
            .and_then(|view| view.top())
            .map(|entry| entry.split_detail_scroll.offset())
            .unwrap_or(0.0)
    };
    let scroll_max = |rt: &Runtime<AppState>| {
        rt.state
            .plugins
            .view
            .as_ref()
            .and_then(|view| view.top())
            .map(|entry| entry.split_detail_scroll.max())
            .unwrap_or(0.0)
    };
    assert!(scroll_max(&rt) > 0.0);

    // Selecting an equal-height neighbor calls restart(), which keeps the last scroll range
    // because Rune does not re-report unchanged viewport geometry.
    send(&mut rt, key(Key::Down));
    assert_eq!(selected_index(&rt), 1);
    rt.frame(1.0 / 60.0);
    assert!(scroll_max(&rt) > 0.0);

    send(&mut rt, key(Key::Right));
    send(&mut rt, key(Key::End));
    assert!(
        scroll_offset(&rt) > 0.0,
        "End should scroll the newly selected item's detail pane"
    );
}

#[test]
fn plugin_action_drawer_draws_focus_and_restores_query_on_close() {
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
                id: "drawer-focus-list".into(),
                title: "Drawer".into(),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "d1".into(),
                        title: "One".into(),
                        actions: Some(ActionPanel {
                            sections: vec![ActionSection {
                                title: None,
                                actions: vec![Action {
                                    id: "copy".into(),
                                    title: "Copy ID".into(),
                                    kind: ActionKind::CopyText {
                                        text: "d1".into(),
                                        conceal: false,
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
    assert_eq!(rt.presented_focus_key(), Some("query"));

    // Ctrl+K from the query draws focus into the drawer.
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(rt.state.plugins.view.as_ref().unwrap().action_panel_open);
    assert_eq!(
        rt.presented_focus_key(),
        Some("plugin-action-drawer"),
        "drawer should take keyboard focus when it opens"
    );

    // Escape closes the drawer and returns focus to the query.
    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.plugins.view.as_ref().unwrap().action_panel_open);
    assert_eq!(rt.presented_focus_key(), Some("query"));

    // Footer button opens the drawer; Ctrl+K closes it and restores query focus.
    tap_key(&mut rt, "footer-actions-button");
    assert!(rt.state.plugins.view.as_ref().unwrap().action_panel_open);
    assert_eq!(rt.presented_focus_key(), Some("plugin-action-drawer"));
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(!rt.state.plugins.view.as_ref().unwrap().action_panel_open);
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn plugin_action_drawer_restores_exact_form_field_and_blocks_typing() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, FormField, FormFieldKind, FormView,
        NavDirective, RenderFrame, View,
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
                id: "drawer-form".into(),
                title: "Setup".into(),
                fields: vec![
                    FormField {
                        id: "token".into(),
                        label: "Token".into(),
                        kind: FormFieldKind::Text {
                            value: String::new(),
                            placeholder: None,
                        },
                        ..FormField::default()
                    },
                    FormField {
                        id: "note".into(),
                        label: "Note".into(),
                        kind: FormFieldKind::Text {
                            value: String::new(),
                            placeholder: None,
                        },
                        ..FormField::default()
                    },
                ],
                actions: Some(ActionPanel {
                    sections: vec![ActionSection {
                        title: None,
                        actions: vec![Action {
                            id: "copy".into(),
                            title: "Copy".into(),
                            kind: ActionKind::CopyText {
                                text: "d1".into(),
                                conceal: false,
                            },
                            ..Action::default()
                        }],
                    }],
                }),
                ..FormView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );

    // Focus the second text field and type into it.
    rt.update(|_, tx| tx.focus("plugin-form-input-note", true));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("plugin-form-input-note"));
    paste(&mut rt, "hi");
    let value = |rt: &Runtime<AppState>| {
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .form_values["note"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    };
    assert_eq!(value(&rt), "hi");

    // Ctrl+K from the focused field opens the drawer and moves focus into it.
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(rt.state.plugins.view.as_ref().unwrap().action_panel_open);
    assert_eq!(
        rt.presented_focus_key(),
        Some("plugin-action-drawer"),
        "drawer should take focus from the form field"
    );

    // Typing while the drawer is open must not reach the form field.
    send(&mut rt, key(Key::Text("x".into())));
    assert_eq!(value(&rt), "hi", "drawer must block form field typing");

    // Escape restores focus to the exact field that held it, not the first field.
    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.plugins.view.as_ref().unwrap().action_panel_open);
    assert_eq!(rt.presented_focus_key(), Some("plugin-form-input-note"));
    assert_eq!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .form_focus_index,
        1,
        "the exact edited field should be tracked for hide/show restoration"
    );

    // Hide and re-show: the preserved form restores the same exact field.
    // Frames run between hide and show, mirroring the real app where the launcher
    // keeps committing frames while hidden.
    rt.update(|s, tx| s.hide(tx));
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.presented_focus_key(),
        Some("plugin-form-input-note"),
        "re-show should restore the exact edited field"
    );
    assert_eq!(value(&rt), "hi", "form values survive hide/show");
}

#[test]
fn plugin_action_drawer_preserves_oauth_in_flight() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, FormField, FormFieldKind, FormView,
        NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::Form(FormView {
                id: "oauth-form".into(),
                title: "Connect".into(),
                fields: vec![FormField {
                    id: "token".into(),
                    label: "Token".into(),
                    kind: FormFieldKind::Text {
                        value: String::new(),
                        placeholder: None,
                    },
                    ..FormField::default()
                }],
                actions: Some(ActionPanel {
                    sections: vec![ActionSection {
                        title: None,
                        actions: vec![Action {
                            id: "copy".into(),
                            title: "Copy".into(),
                            kind: ActionKind::CopyText {
                                text: "d1".into(),
                                conceal: false,
                            },
                            ..Action::default()
                        }],
                    }],
                }),
                ..FormView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    rt.update(|_, tx| tx.focus("plugin-form-input-token", true));
    rt.frame(1.0 / 60.0);
    paste(&mut rt, "abc");

    // An OAuth flow starts while the user has the form open.
    rt.update(|s, tx| s.set_plugin_oauth_in_flight(true, tx));

    // Opening the drawer mid-flow must not disturb the flow or the form.
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(rt.state.plugins.view.as_ref().unwrap().action_panel_open);
    assert_eq!(rt.presented_focus_key(), Some("plugin-action-drawer"));

    // Focus loss mid-flow (browser window) must not tear the app down.
    rt.update(|s, tx| s.on_window_focus(false, tx));
    assert!(
        rt.state.visible,
        "OAuth in flight suppresses focus-loss hide"
    );
    assert!(rt.state.plugins.view.is_some());
    assert!(rt.state.plugins.view.as_ref().unwrap().action_panel_open);

    // Closing the drawer mid-flow restores the exact field and keeps the flow alive.
    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.plugins.view.as_ref().unwrap().action_panel_open);
    assert_eq!(rt.presented_focus_key(), Some("plugin-form-input-token"));
    let values = &rt
        .state
        .plugins
        .view
        .as_ref()
        .unwrap()
        .top()
        .unwrap()
        .form_values;
    assert_eq!(values["token"], serde_json::json!("abc"));

    // Flow completion re-shows only when the app was hidden mid-flow.
    rt.update(|s, tx| s.set_plugin_oauth_in_flight(false, tx));
    assert!(rt.state.visible);
    assert_eq!(rt.presented_focus_key(), Some("plugin-form-input-token"));
}

#[test]
fn plugin_action_drawer_activation_restores_focus_only_when_view_unchanged() {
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
                id: "drawer-activate-list".into(),
                title: "Drawer".into(),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "d1".into(),
                        title: "One".into(),
                        actions: Some(ActionPanel {
                            sections: vec![ActionSection {
                                title: None,
                                actions: vec![
                                    Action {
                                        id: "copy".into(),
                                        title: "Copy ID".into(),
                                        kind: ActionKind::CopyText {
                                            text: "d1".into(),
                                            conceal: false,
                                        },
                                        ..Action::default()
                                    },
                                    Action {
                                        id: "pop".into(),
                                        title: "Back".into(),
                                        kind: ActionKind::Pop,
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
        },
    );

    // Activating a local action leaves the view unchanged: focus returns to the query.
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert_eq!(rt.presented_focus_key(), Some("plugin-action-drawer"));
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.plugins.view.as_ref().unwrap().action_panel_open);
    assert_eq!(
        rt.presented_focus_key(),
        Some("query"),
        "local action should restore the pre-drawer focus"
    );

    // Push a second level so the Pop action navigates instead of exiting the plugin.
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Push,
            view: Some(View::List(ListView {
                id: "drawer-activate-level2".into(),
                title: "Level 2".into(),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "d2".into(),
                        title: "Two".into(),
                        actions: Some(ActionPanel {
                            sections: vec![ActionSection {
                                title: None,
                                actions: vec![Action {
                                    id: "pop".into(),
                                    title: "Back".into(),
                                    kind: ActionKind::Pop,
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
    assert_eq!(
        rt.state.plugins.view.as_ref().unwrap().stack.len(),
        2,
        "push should stack a second level"
    );

    // Activating a navigation action moves to a new view: no stale focus restore.
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert_eq!(rt.presented_focus_key(), Some("plugin-action-drawer"));
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.plugins.view.as_ref().unwrap().action_panel_open);
    assert_eq!(
        rt.state.plugins.view.as_ref().unwrap().stack.len(),
        1,
        "Pop should return to the first level"
    );
    assert_eq!(
        rt.presented_focus_key(),
        Some("query"),
        "navigation action should land on the pop path focus, not a stale restore"
    );
}

#[test]
fn plugin_grid_left_right_navigates_with_non_empty_query() {
    use runecall_plugin_proto::ui::{
        GridItem, GridSection, GridView, NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::Grid(GridView {
                id: "grid".into(),
                title: "Grid".into(),
                columns: 4,
                client_filtering: true,
                sections: vec![GridSection {
                    items: (0..4)
                        .map(|index| GridItem {
                            id: format!("g{index}"),
                            title: format!("Item {index}"),
                            ..GridItem::default()
                        })
                        .collect(),
                    ..GridSection::default()
                }],
                ..GridView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    rt.update(|s, _tx| {
        s.search.query = rune::TextEdit::new("Item");
        s.search.query.focused = true;
    });
    send(&mut rt, key(Key::Right));
    assert_eq!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .selected_index,
        1
    );

    send(&mut rt, key(Key::Left));
    assert_eq!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .selected_index,
        0
    );

    send(
        &mut rt,
        with_mods(
            Key::Right,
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
            .selected_index,
        0
    );
}

#[test]
fn plugin_right_click_opens_floating_context_menu_on_list_and_grid() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, GridItem, GridSection, GridView, ListItem,
        ListSection, ListView, NavDirective, RenderFrame, Tone, View,
    };

    // List view: right-clicking row 1 selects it, opens floating menu with Toggle details,
    // and clicking Toggle details toggles showing_detail.
    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    let make_actions = || {
        Some(ActionPanel {
            sections: vec![ActionSection {
                title: Some("Item".into()),
                actions: vec![
                    Action {
                        id: "toggle-detail".into(),
                        title: "View details".into(),
                        icon: None,
                        shortcut: Some("Ctrl+D".into()),
                        footer_hint: false,
                        tone: Tone::Neutral,
                        confirm: None,
                        kind: ActionKind::ToggleDetail,
                    },
                    Action {
                        id: "copy".into(),
                        title: "Copy title".into(),
                        icon: None,
                        shortcut: None,
                        footer_hint: false,
                        tone: Tone::Neutral,
                        confirm: None,
                        kind: ActionKind::CopyText {
                            text: "Copied".into(),
                            conceal: false,
                        },
                    },
                ],
            }],
        })
    };
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "list".into(),
                title: "List".into(),
                sections: vec![ListSection {
                    items: vec![
                        ListItem {
                            id: "item-0".into(),
                            title: "First".into(),
                            actions: make_actions(),
                            ..ListItem::default()
                        },
                        ListItem {
                            id: "item-1".into(),
                            title: "Second".into(),
                            actions: make_actions(),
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

    right_click_key(&mut rt, "plugin-list-item-1");
    let view = rt.state.plugins.view.as_ref().unwrap();
    assert_eq!(view.top().unwrap().selected_index, 1);
    assert!(view.context_menu.is_some());
    assert!(!view.action_panel_open);
    assert_eq!(rt.state.esc_layer(), EscLayer::PluginContextMenu);
    assert!(rt.find("plugin-context-menu").is_some());
    assert_eq!(rt.presented_focus_key(), Some("plugin-context-menu"));
    assert!(!view.top().unwrap().showing_detail);

    // Moving hover between plugin context menu items must not flash brighter than selection tint.
    let (px0, py0) = rt.find("plugin-ctx-0").unwrap();
    let (px1, py1) = rt.find("plugin-ctx-1").unwrap();
    rt.pointer_move(px0, py0);
    settle(&mut rt);
    let sel = theme::selection_tint();
    let max_sel_channel = sel.r.max(sel.g).max(sel.b);
    rt.pointer_move(px1, py1);
    for frame in 0..20 {
        rt.frame(1.0 / 60.0);
        for key in ["plugin-ctx-0", "plugin-ctx-1"] {
            if let Some(eff) = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key))
                .and_then(|e| e.effective_fill)
            {
                assert!(
                    eff.r <= max_sel_channel + 0.002
                        && eff.g <= max_sel_channel + 0.002
                        && eff.b <= max_sel_channel + 0.002,
                    "frame {frame} {key} flashed brighter than selection tint: {eff:?} (max {max_sel_channel})"
                );
            }
        }
    }

    // Click "View details" in the floating context menu.
    tap_key(&mut rt, "plugin-ctx-0");
    let view = rt.state.plugins.view.as_ref().unwrap();
    assert!(view.context_menu.is_none());
    assert!(view.top().unwrap().showing_detail);
    assert_eq!(rt.presented_focus_key(), Some("query"));

    // Escape closes the menu without altering selection.
    right_click_key(&mut rt, "plugin-list-item-0");
    assert!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .context_menu
            .is_some()
    );
    send(&mut rt, key(Key::Escape));
    let view = rt.state.plugins.view.as_ref().unwrap();
    assert!(view.context_menu.is_none());
    assert_eq!(view.top().unwrap().selected_index, 0);

    // Grid view with `grid` capability: right-click opens context menu while Right stays grid nav.
    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    rt.update(|s, _| {
        s.plugins.capabilities.insert(
            "demo".into(),
            vec![runecall_plugin_proto::capabilities::GRID.into()],
        );
    });
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::Grid(GridView {
                id: "grid".into(),
                title: "Grid".into(),
                columns: 4,
                sections: vec![GridSection {
                    items: (0..3)
                        .map(|index| GridItem {
                            id: format!("g{index}"),
                            title: format!("Tile {index}"),
                            actions: make_actions(),
                            ..GridItem::default()
                        })
                        .collect(),
                    ..GridSection::default()
                }],
                ..GridView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    right_click_key(&mut rt, "plugin-grid-item-2");
    let view = rt.state.plugins.view.as_ref().unwrap();
    assert_eq!(view.top().unwrap().selected_index, 2);
    assert!(view.context_menu.is_some());
    assert!(rt.find("plugin-context-menu").is_some());
    // Left-clicking outside dismisses it and restores query focus.
    rt.pointer_down(900.0, 500.0);
    rt.pointer_up(900.0, 500.0);
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .context_menu
            .is_none()
    );
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn plugin_context_menu_survives_same_view_replace_and_closes_on_view_change() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, ListItem, ListSection, ListView,
        NavDirective, RenderFrame, Tone, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    let make_actions = |reversed: bool| {
        let mut actions = vec![
            Action {
                id: "detail".into(),
                title: "View details".into(),
                icon: None,
                shortcut: None,
                footer_hint: false,
                tone: Tone::Neutral,
                confirm: None,
                kind: ActionKind::ToggleDetail,
            },
            Action {
                id: "copy".into(),
                title: "Copy title".into(),
                icon: None,
                shortcut: None,
                footer_hint: false,
                tone: Tone::Neutral,
                confirm: None,
                kind: ActionKind::CopyText {
                    text: "Copied".into(),
                    conceal: false,
                },
            },
        ];
        if reversed {
            actions.reverse();
        }
        Some(ActionPanel {
            sections: vec![ActionSection {
                title: None,
                actions,
            }],
        })
    };
    let list_frame = |view_id: &str, reversed: bool| RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::List(ListView {
            id: view_id.into(),
            title: "List".into(),
            sections: vec![ListSection {
                items: vec![
                    ListItem {
                        id: "item-0".into(),
                        title: "First".into(),
                        actions: make_actions(reversed),
                        ..ListItem::default()
                    },
                    ListItem {
                        id: "item-1".into(),
                        title: "Second".into(),
                        actions: make_actions(reversed),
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
    };
    send_demo_frame(&mut rt, 0, list_frame("list", false));
    right_click_key(&mut rt, "plugin-list-item-1");
    send(&mut rt, key(Key::Down));
    assert_eq!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .context_menu
            .unwrap()
            .selected,
        1
    );

    // Same-view Replace response to selection_changed keeps the menu open and remaps selected
    // action by id ("copy" moved from index 1 to index 0).
    send_demo_frame(&mut rt, 0, list_frame("list", true));
    let view = rt.state.plugins.view.as_ref().unwrap();
    assert_eq!(view.context_menu.map(|m| m.selected), Some(0));
    assert!(rt.find("plugin-context-menu").is_some());

    // Replacing with a different view closes the menu and restores query focus.
    send_demo_frame(&mut rt, 0, list_frame("other-list", true));
    let view = rt.state.plugins.view.as_ref().unwrap();
    assert!(view.context_menu.is_none());
    assert!(rt.find("plugin-context-menu").is_none());
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn plugin_context_menu_opens_with_menu_key_and_shift_f10() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, DetailContent, DetailView, GridItem,
        GridSection, GridView, ListItem, ListSection, ListView, NavDirective, RenderFrame, Tone,
        View,
    };

    let make_actions = || {
        Some(ActionPanel {
            sections: vec![ActionSection {
                title: None,
                actions: vec![Action {
                    id: "copy".into(),
                    title: "Copy title".into(),
                    icon: None,
                    shortcut: None,
                    footer_hint: false,
                    tone: Tone::Neutral,
                    confirm: None,
                    kind: ActionKind::CopyText {
                        text: "Copied".into(),
                        conceal: false,
                    },
                }],
            }],
        })
    };

    // List view: Menu key opens context menu via active_descendant.
    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "list".into(),
                title: "List".into(),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "item-0".into(),
                        title: "First".into(),
                        actions: make_actions(),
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
    send(&mut rt, key(Key::ContextMenu));
    assert!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .context_menu
            .is_some()
    );
    assert!(rt.find("plugin-context-menu").is_some());

    // Grid view: Shift+F10 opens context menu via active_descendant.
    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::Grid(GridView {
                id: "grid".into(),
                title: "Grid".into(),
                columns: 4,
                sections: vec![GridSection {
                    items: vec![GridItem {
                        id: "g0".into(),
                        title: "Tile 0".into(),
                        actions: make_actions(),
                        ..GridItem::default()
                    }],
                    ..GridSection::default()
                }],
                ..GridView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    send(
        &mut rt,
        with_mods(
            Key::Function(10),
            Mods {
                shift: true,
                ..Mods::NONE
            },
        ),
    );
    assert!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .context_menu
            .is_some()
    );
    assert!(rt.find("plugin-context-menu").is_some());

    // Detail view: Menu key opens context menu through handle_plugin_key.
    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::Detail(DetailView {
                id: "detail".into(),
                title: "Detail".into(),
                content: DetailContent {
                    markdown: Some("Hello".into()),
                    ..DetailContent::default()
                },
                actions: make_actions(),
                ..DetailView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    send(&mut rt, key(Key::ContextMenu));
    assert!(
        rt.state
            .plugins
            .view
            .as_ref()
            .unwrap()
            .context_menu
            .is_some()
    );
    assert!(rt.find("plugin-context-menu").is_some());
}
