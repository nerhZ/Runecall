use super::*;

// ---- Plugin keyword auto-entry -----------------------------------------------------------------

#[test]
fn plugin_keyword_space_enters_plugin_view_immediately() {
    let (mut rt, host, _plugin) = runtime_with_keyword_plugin("kw", Some("sp"));
    paste(&mut rt, "sp ");
    assert_eq!(rt.state.overlays.subview, Some(SubView::Plugin));
    let view = rt.state.plugins.view.as_ref().expect("plugin view state");
    assert_eq!(view.plugin_id, "kw");
    assert_eq!(view.command_id, "search");
    assert_eq!(rt.state.search.query.text, "");
    assert!(rt.find("query-slot").is_some());
    assert!(rt.find("plugin-view").is_some());
    assert_eq!(last_command_open_query(&host, "kw").as_deref(), Some(""));
}

#[test]
fn plugin_keyword_query_prefills_search_and_command_open_query() {
    let (mut rt, host, _plugin) = runtime_with_keyword_plugin("kw", Some("sp"));
    paste(&mut rt, "sp daft punk");
    assert_eq!(rt.state.overlays.subview, Some(SubView::Plugin));
    assert_eq!(rt.state.search.query.text, "daft punk");
    assert_eq!(
        last_command_open_query(&host, "kw").as_deref(),
        Some("daft punk")
    );
    assert!(rt.find("query-slot").is_some());

    // The programmatic query path shares the same prefix routing.
    let (mut rt, host, _plugin) = runtime_with_keyword_plugin("kw", Some("sp"));
    rt.update(|s, _tx| s.set_query_text("sp eur"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.overlays.subview, Some(SubView::Plugin));
    assert_eq!(rt.state.search.query.text, "eur");
    assert_eq!(last_command_open_query(&host, "kw").as_deref(), Some("eur"));
}

#[test]
fn plugin_footer_shows_opted_in_shortcut_hints_only() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, ListItem, ListSection, ListView, View,
    };

    let (mut rt, _host, _plugin) = runtime_with_keyword_plugin("kw", Some("sp"));
    paste(&mut rt, "sp ");
    assert_eq!(rt.state.overlays.subview, Some(SubView::Plugin));

    let action = |id: &str, title: &str, shortcut: Option<&str>, footer_hint: bool| Action {
        id: id.into(),
        title: title.into(),
        shortcut: shortcut.map(str::to_owned),
        footer_hint,
        kind: ActionKind::Callback {
            payload: serde_json::Value::Null,
        },
        ..Default::default()
    };
    let frame = runecall_plugin_proto::ui::RenderFrame {
        nav: runecall_plugin_proto::ui::NavDirective::Replace,
        view: Some(View::List(ListView {
            id: "root".into(),
            title: "Notes".into(),
            sections: vec![ListSection {
                title: None,
                subtitle: None,
                items: vec![ListItem {
                    id: "alpha".into(),
                    title: "Alpha".into(),
                    actions: Some(ActionPanel {
                        sections: vec![ActionSection {
                            title: None,
                            actions: vec![
                                action("open-note", "Open in Obsidian", None, false),
                                action("preview-note", "Preview Note", Some("Ctrl+P"), false),
                                action("toggle-star", "Star Note", Some("Ctrl+S"), true),
                                action("refresh", "Refresh Vault", Some("Ctrl+R"), false),
                                action("no-key", "No Key Hint", None, true),
                            ],
                        }],
                    }),
                    ..Default::default()
                }],
            }],
            ..Default::default()
        })),
        ..Default::default()
    };
    finish_plugin_frame_for(&mut rt, "kw", "search", 0, frame);

    // The opted-in action carrying a shortcut renders as a footer hint.
    assert!(rt.find("footer-plugin-hint-toggle-star").is_some());
    // Actions without the opt-in, or without a shortcut, never render,
    // and the primary/secondary pair keeps its standard Enter/Ctrl+Enter hints.
    assert!(rt.find("footer-plugin-hint-refresh").is_none());
    assert!(rt.find("footer-plugin-hint-no-key").is_none());
    assert!(rt.find("footer-plugin-hint-open-note").is_none());
    assert!(rt.find("footer-plugin-hint-preview-note").is_none());
    assert!(rt.find("footer-actions-button").is_some());
}

#[test]
fn plugin_split_detail_separate_boxes_renders_preview_card() {
    use runecall_plugin_proto::ui::{
        DetailContent, ListItem, ListSection, ListView, MetadataItem, Tone, View,
    };

    let (mut rt, _host, _plugin) = runtime_with_keyword_plugin("kw", Some("sp"));
    paste(&mut rt, "sp ");
    assert_eq!(rt.state.overlays.subview, Some(SubView::Plugin));

    let frame_with = |separate_boxes: bool| runecall_plugin_proto::ui::RenderFrame {
        nav: runecall_plugin_proto::ui::NavDirective::Replace,
        view: Some(View::List(ListView {
            id: "root".into(),
            title: "Notes".into(),
            showing_detail: true,
            sections: vec![ListSection {
                title: None,
                subtitle: None,
                items: vec![ListItem {
                    id: "alpha".into(),
                    title: "Alpha".into(),
                    detail: Some(DetailContent {
                        markdown: Some("# Alpha\n\nBody".into()),
                        metadata: vec![MetadataItem::Label {
                            title: "Word Count".into(),
                            value: "2".into(),
                            tone: Tone::Neutral,
                        }],
                        markdown_first: true,
                        separate_boxes,
                        ..Default::default()
                    }),
                    ..Default::default()
                }],
            }],
            ..Default::default()
        })),
        ..Default::default()
    };

    finish_plugin_frame_for(&mut rt, "kw", "search", 0, frame_with(true));
    assert!(
        rt.find("plugin-split-markdown-card").is_some(),
        "separate_boxes should render the preview as its own card"
    );

    finish_plugin_frame_for(&mut rt, "kw", "search", 0, frame_with(false));
    assert!(
        rt.find("plugin-split-markdown-card").is_none(),
        "opting out should restore the embedded container look"
    );
}

#[test]
fn builtin_custom_and_reserved_keywords_win_over_plugin_keywords() {
    for (keyword, expected_scope) in [
        ("cb", Scope::Clipboard),
        ("f", Scope::Files),
        ("sys", Scope::System),
    ] {
        let (mut rt, _host, _plugin) = runtime_with_keyword_plugin("kw", Some(keyword));
        paste(&mut rt, &format!("{keyword} "));
        assert_eq!(
            rt.state.overlays.subview, None,
            "built-in keyword {keyword} must not enter the plugin"
        );
        assert!(rt.state.plugins.view.is_none());
        assert_eq!(rt.state.search.scope, expected_scope);
    }

    let (mut rt, _host, _plugin) = runtime_with_keyword_plugin("kw", Some("s"));
    rt.update(|s, _tx| {
        s.local
            .view_keywords
            .insert(Scope::System.key().to_owned(), "s".to_owned());
    });
    paste(&mut rt, "s brightness");
    assert_eq!(rt.state.overlays.subview, None);
    assert!(rt.state.plugins.view.is_none());
    assert_eq!(rt.state.search.scope, Scope::System);
    assert_eq!(rt.state.search.query.text, "brightness");

    let (mut rt, _host, _plugin) = runtime_with_keyword_plugin("kw", Some("settings"));
    paste(&mut rt, "settings ");
    assert_eq!(rt.state.overlays.subview, None);
    assert!(rt.state.plugins.view.is_none());
    assert_eq!(rt.state.search.query.text, "settings ");
}

#[test]
fn plugin_keyword_override_and_empty_disable() {
    let (mut rt, host, _plugin) = runtime_with_keyword_plugin("kw", Some("sp"));
    rt.update(|s, _tx| {
        s.local
            .plugin_keywords
            .insert("kw:search".into(), "ste".into());
    });
    paste(&mut rt, "sp ");
    assert_eq!(
        rt.state.overlays.subview, None,
        "override replaces the default keyword"
    );
    rt.update(|s, _tx| s.set_query_text(""));
    paste(&mut rt, "ste daft");
    assert_eq!(rt.state.overlays.subview, Some(SubView::Plugin));
    assert_eq!(rt.state.search.query.text, "daft");
    assert_eq!(
        last_command_open_query(&host, "kw").as_deref(),
        Some("daft")
    );

    let (mut rt, host, _plugin) = runtime_with_keyword_plugin("kw", Some("sp"));
    rt.update(|s, _tx| {
        s.local
            .plugin_keywords
            .insert("kw:search".into(), String::new());
    });
    paste(&mut rt, "sp ");
    assert_eq!(
        rt.state.overlays.subview, None,
        "empty override disables auto-entry"
    );
    assert!(rt.state.plugins.view.is_none());
    assert!(last_command_open_query(&host, "kw").is_none());
}
