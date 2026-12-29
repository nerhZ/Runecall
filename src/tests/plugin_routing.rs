use super::*;

#[test]
fn idle_tools_and_views_keeps_keyword_view_commands_and_query_finds_secondary_views() {
    let (mut rt, _host) = runtime_with_discovered(vec![
        settings_plugin_discovered(),
        plain_view_plugin_discovered(),
    ]);
    rt.update(|s, _tx| {
        s.invalidate_snapshot();
        s.recompute(false);
    });
    rt.frame(1.0 / 60.0);
    let demo_rows: Vec<_> = rt
        .state
        .search
        .results
        .iter()
        .filter(|row| row.id.starts_with("plugin:demo-ui:"))
        .collect();
    assert!(
        demo_rows
            .iter()
            .any(|row| { row.id == "plugin:demo-ui:search" && row.alias.as_deref() == Some("sp") })
    );
    assert!(
        demo_rows.iter().any(|row| {
            row.id == "plugin:demo-ui:connect" && row.alias.as_deref() == Some("con")
        })
    );
    assert!(
        !demo_rows
            .iter()
            .any(|row| row.id == "plugin:demo-ui:now-playing")
    );
    assert!(
        !demo_rows
            .iter()
            .any(|row| row.id == "plugin:demo-ui:devices")
    );
    assert!(
        rt.state
            .search
            .results
            .iter()
            .any(|row| row.id == "plugin:plain:search")
    );
    assert!(
        !rt.state
            .search
            .results
            .iter()
            .any(|row| row.id == "plugin:plain:second")
    );

    rt.update(|s, _tx| {
        s.local
            .aliases
            .insert("plugin:demo-ui:devices".into(), "dev".into());
        s.invalidate_snapshot();
        s.recompute(false);
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state.search.results.iter().any(|row| {
            row.id == "plugin:demo-ui:devices" && row.alias.as_deref() == Some("dev")
        })
    );
    assert!(
        !rt.state
            .search
            .results
            .iter()
            .any(|row| row.id == "plugin:demo-ui:now-playing")
    );

    rt.update(|s, _tx| {
        s.set_query_text("spotify");
        s.invalidate_snapshot();
        s.recompute(false);
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .search
            .results
            .iter()
            .any(|row| row.id == "plugin:demo-ui:now-playing")
    );
    rt.update(|s, _tx| {
        s.set_query_text("devices");
        s.invalidate_snapshot();
        s.recompute(false);
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .search
            .results
            .iter()
            .any(|row| row.id == "plugin:demo-ui:devices")
    );
}

#[test]
fn disabled_plugin_is_excluded_from_search_routing_indices_and_hotkeys() {
    let (mut rt, host) = runtime_with_discovered(vec![settings_plugin_discovered()]);
    rt.update(|s, _tx| {
        s.plugins.indices.insert(
            "demo-ui".into(),
            vec![runecall_plugin_proto::rpc::IndexEntry {
                id: "hidden-index".into(),
                title: "Hidden Indexed".into(),
                ..Default::default()
            }],
        );
        s.local.disabled_plugins = vec!["demo-ui".into()];
        s.hotkeys.ready = true;
        s.invalidate_snapshot();
        s.recompute(false);
        s.sync_entry_hotkeys();
    });
    rt.frame(1.0 / 60.0);
    assert!(
        !rt.state
            .search
            .results
            .iter()
            .any(|row| row.id.starts_with("plugin:demo-ui:"))
    );
    rt.update(|s, _tx| {
        s.set_query_text("now playing");
        s.invalidate_snapshot();
        s.recompute(false);
    });
    rt.frame(1.0 / 60.0);
    assert!(
        !rt.state
            .search
            .results
            .iter()
            .any(|row| row.id == "plugin:demo-ui:now-playing")
    );
    rt.update(|s, _tx| {
        s.set_query_text("hidden indexed");
        s.invalidate_snapshot();
        s.recompute(false);
    });
    rt.frame(1.0 / 60.0);
    assert!(
        !rt.state
            .search
            .results
            .iter()
            .any(|row| row.id == "plugin-index:demo-ui:hidden-index")
    );
    rt.update(|s, _tx| s.set_query_text(""));
    rt.frame(1.0 / 60.0);
    paste(&mut rt, "sp daft punk");
    assert_eq!(rt.state.overlays.subview, None);
    assert!(rt.state.plugins.view.is_none());
    assert_eq!(rt.state.search.query.text, "sp daft punk");
    assert!(!host.hotkey_updates().iter().any(|(target, chord)| {
        *target == crate::model::HotkeyTarget::Entry("plugin:demo-ui:search".into())
            && chord == "Alt+S"
    }));

    rt.update(|s, _tx| {
        s.local.disabled_plugins.clear();
        s.sync_entry_hotkeys();
    });
    assert!(host.hotkey_updates().iter().any(|(target, chord)| {
        *target == crate::model::HotkeyTarget::Entry("plugin:demo-ui:search".into())
            && chord == "Alt+S"
    }));
}

#[test]
fn plugin_and_tool_hotkeys_sync_conflict_and_toggle_views() {
    let (mut rt, host) = runtime_with_discovered(vec![settings_plugin_discovered()]);
    rt.update(|s, _tx| {
        s.hotkeys.ready = true;
        s.sync_entry_hotkeys();
    });
    assert!(host.hotkey_updates().iter().any(|(target, chord)| {
        *target == crate::model::HotkeyTarget::Entry("plugin:demo-ui:search".into())
            && chord == "Alt+S"
    }));
    assert!(host.hotkey_updates().iter().any(|(target, chord)| {
        *target == crate::model::HotkeyTarget::Entry("plugin:demo-ui:toggle".into())
            && chord == "Alt+P"
    }));
    rt.update(|s, _tx| {
        s.local.tool_hotkeys.insert("files".into(), "Alt+F".into());
        s.sync_entry_hotkeys();
    });
    assert!(host.hotkey_updates().iter().any(|(target, chord)| {
        *target == crate::model::HotkeyTarget::Entry("view:files".into()) && chord == "Alt+F"
    }));

    rt.update(|s, _tx| {
        s.local
            .tool_hotkeys
            .insert("windows".into(), "Alt+S".into());
        s.sync_entry_hotkeys();
    });
    assert!(
        rt.state
            .hotkeys
            .issues
            .iter()
            .any(|issue| issue.contains("already bound"))
    );
    assert!(!host.hotkey_updates().iter().any(|(target, chord)| {
        *target == crate::model::HotkeyTarget::Entry("view:windows".into()) && chord == "Alt+S"
    }));

    rt.update(|s, _tx| {
        s.local.tool_hotkeys.clear();
        s.sync_entry_hotkeys();
        s.local
            .plugin_hotkeys
            .insert("demo-ui:search".into(), String::new());
        s.sync_entry_hotkeys();
    });
    assert!(host.hotkey_updates().iter().any(|(target, chord)| {
        *target == crate::model::HotkeyTarget::Entry("plugin:demo-ui:search".into())
            && chord.is_empty()
    }));
    rt.update(|s, tx| s.run_entry_hotkey("plugin:demo-ui:search", tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.overlays.subview, Some(SubView::Plugin));
    let view = rt
        .state
        .plugins
        .view
        .as_ref()
        .expect("plugin view should open");
    assert_eq!(view.plugin_id, "demo-ui");
    assert_eq!(view.command_id, "search");
    assert!(host.plugin_requests().iter().any(|request| matches!(
        request,
        crate::plugins::PluginHostRequest::CommandOpen { plugin_id, params, .. }
            if plugin_id == "demo-ui" && params.command_id == "search"
    )));
    rt.update(|s, tx| s.run_entry_hotkey("plugin:demo-ui:search", tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.visible);
    assert!(!host.is_visible());

    rt.update(|s, tx| s.run_entry_hotkey("view:files", tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.search.scope, Scope::Files);
    rt.update(|s, tx| s.run_entry_hotkey("view:files", tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.visible);
    assert!(!host.is_visible());

    rt.update(|s, tx| s.show(tx));
    rt.update(|s, tx| s.run_entry_hotkey("plugin:demo-ui:toggle", tx));
    assert!(host.plugin_requests().iter().any(|request| matches!(
        request,
        crate::plugins::PluginHostRequest::CommandNoView { plugin_id, params }
            if plugin_id == "demo-ui" && params.command_id == "toggle"
    )));
}

#[test]
fn plugin_view_swallows_conflicting_app_hotkey_and_routes_to_status_bar() {
    let (mut rt, host) = runtime_with_discovered(vec![settings_plugin_discovered()]);
    rt.update(|s, tx| {
        s.catalog.data.apps.push(crate::model::AppEntry {
            id: "app:little-zen".into(),
            name: "Little Zen".into(),
            path: std::path::PathBuf::from(r"C:\Apps\Little Zen.lnk"),
            keywords: Vec::new(),
            icon_key: None,
            packaged_id: None,
            tier: crate::model::AppTier::App,
        });
        s.local
            .app_hotkeys
            .insert("app:little-zen".into(), "Alt+L".into());
        s.hotkeys.ready = true;
        s.sync_entry_hotkeys();
        s.show(tx);
        let mut view =
            crate::plugins::ui_state::PluginViewState::new("demo-ui", "Demo UI", "search");
        view.apply_frame(runecall_plugin_proto::ui::RenderFrame {
            nav: runecall_plugin_proto::ui::NavDirective::Replace,
            view: Some(runecall_plugin_proto::ui::View::List(
                runecall_plugin_proto::ui::ListView {
                    id: "root".into(),
                    title: "Demo UI".into(),
                    ..Default::default()
                },
            )),
            status_bar: Some(runecall_plugin_proto::ui::StatusBarUpdate::Set(
                runecall_plugin_proto::ui::StatusBar {
                    title: "Now Playing".into(),
                    actions: vec![runecall_plugin_proto::ui::Action {
                        id: "cycle-repeat".into(),
                        title: "Repeat".into(),
                        shortcut: Some("Alt+L".into()),
                        kind: runecall_plugin_proto::ui::ActionKind::Callback {
                            payload: serde_json::Value::Null,
                        },
                        ..Default::default()
                    }],
                    ..Default::default()
                },
            )),
            ..Default::default()
        });
        s.plugins.view = Some(view);
        s.overlays.subview = Some(SubView::Plugin);
    });
    let launches_before = host.launches().len();

    rt.update(|s, tx| s.run_entry_hotkey("app:little-zen", tx));
    assert_eq!(
        host.launches().len(),
        launches_before,
        "conflicting app hotkey must not launch while a plugin view is open"
    );
    assert!(host.plugin_requests().iter().any(|request| matches!(
        request,
        crate::plugins::PluginHostRequest::EventActionInvoked { plugin_id, params, .. }
            if plugin_id == "demo-ui" && params.action_id == "cycle-repeat"
    )));

    // After hiding Runecall, the app hotkey works normally again.
    rt.update(|s, tx| {
        s.hide(tx);
        s.run_entry_hotkey("app:little-zen", tx);
    });
    assert!(host.launches().len() > launches_before);
}
