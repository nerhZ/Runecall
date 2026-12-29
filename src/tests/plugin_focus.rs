use super::*;

#[test]
fn plugin_frame_arriving_while_drawer_open_restores_focus() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, FormField, FormFieldKind, FormView,
        NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    let form_frame = |value: &str| RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::Form(FormView {
            id: "async-form".into(),
            title: "Setup".into(),
            fields: vec![FormField {
                id: "token".into(),
                label: "Token".into(),
                kind: FormFieldKind::Text {
                    value: value.into(),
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
    };
    send_demo_frame(&mut rt, 0, form_frame(""));

    // Focus the field and open the drawer.
    rt.update(|_, tx| tx.focus("plugin-form-input-token", true));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("plugin-form-input-token"));
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert_eq!(rt.presented_focus_key(), Some("plugin-action-drawer"));

    // An async frame arrives while the drawer is open (same form id, server refresh).
    send_demo_frame(&mut rt, 0, form_frame("server-value"));
    assert!(
        !rt.state.plugins.view.as_ref().unwrap().action_panel_open,
        "the frame closes the drawer"
    );
    assert_eq!(
        rt.presented_focus_key(),
        Some("plugin-form-input-token"),
        "focus must return to the pre-drawer field, not be orphaned"
    );

    // The next keystroke must edit the field, not tear down the plugin session.
    send(&mut rt, key(Key::Text("x".into())));
    assert!(
        rt.state.plugins.view.is_some(),
        "typing after an async frame must not close the plugin"
    );
    assert_eq!(rt.state.search.query.text, "");
    let values = &rt
        .state
        .plugins
        .view
        .as_ref()
        .unwrap()
        .top()
        .unwrap()
        .form_values;
    assert_eq!(
        values["token"],
        serde_json::json!("x"),
        "the keystroke lands in the restored field (same-form refresh preserves user values)"
    );
}

#[test]
fn plugin_drawer_submit_action_keeps_validation_error_focus() {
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
                id: "submit-form".into(),
                title: "Setup".into(),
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
                            id: "submit".into(),
                            title: "Submit".into(),
                            kind: ActionKind::SubmitForm,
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

    // Focus the second field, open the drawer, and activate the Submit action.
    rt.update(|_, tx| tx.focus("plugin-form-input-note", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert_eq!(rt.presented_focus_key(), Some("plugin-action-drawer"));
    send(&mut rt, key(Key::Enter));

    // Validation fails on the required empty token field: focus must stay on the
    // error field, not jump back to the pre-drawer control.
    assert_eq!(
        rt.presented_focus_key(),
        Some("plugin-form-input-token"),
        "validation error focus must not be overridden by the drawer restore"
    );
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
}

#[test]
fn plugin_list_nav_frame_while_drawer_open_restores_query_focus() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, ListItem, ListSection, ListView,
        NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    let list_frame = |nav: NavDirective, id: &str| RenderFrame {
        nav,
        view: Some(View::List(ListView {
            id: id.into(),
            title: "List".into(),
            sections: vec![ListSection {
                items: vec![ListItem {
                    id: "i1".into(),
                    title: "One".into(),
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
    send_demo_frame(&mut rt, 0, list_frame(NavDirective::Replace, "level-1"));
    assert_eq!(rt.presented_focus_key(), Some("query"));

    // Open the drawer from the query, then an async navigation frame arrives.
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert_eq!(rt.presented_focus_key(), Some("plugin-action-drawer"));
    send_demo_frame(&mut rt, 0, list_frame(NavDirective::Push, "level-2"));
    assert!(
        !rt.state.plugins.view.as_ref().unwrap().action_panel_open,
        "the navigation frame closes the drawer"
    );
    assert_eq!(rt.state.plugins.view.as_ref().unwrap().stack.len(), 2);
    assert_eq!(
        rt.presented_focus_key(),
        Some("query"),
        "list-to-list navigation must restore the pre-drawer query focus, not orphan it"
    );

    // Typing reaches the query, matching pre-drawer behavior.
    send(&mut rt, key(Key::Text("a".into())));
    assert_eq!(rt.state.search.query.text, "a");
    assert!(rt.state.plugins.view.is_some());
}
