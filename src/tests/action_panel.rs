use super::*;

// ---- Action Panel ----------------------------------------------------------------------------

#[test]
fn action_panel_drawer_is_hidden_by_default_and_opens_from_triggers() {
    let (mut rt, _host) = runtime();
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.overlays.panel_open);
    assert!(rt.find("action-panel").is_none(), "drawer starts hidden");
    assert!(rt.find("footer-actions-button").is_some());
    assert!(rt.find("row-action-cue").is_some());
    assert!(rt.find("panel-filter").is_none());
    assert_eq!(rt.state.overlays.panel_actions[0], PanelAction::Primary);

    // Right arrow at the end of the query opens the overlay action drawer.
    send(&mut rt, key(Key::Right));
    assert!(rt.state.overlays.panel_open);
    assert_eq!(rt.presented_focus_key(), Some("panel-filter"));
    assert!(rt.find("action-panel").is_some());
    assert!(rt.find("action-panel-scrim").is_some());
    assert!(rt.find("panel-0").is_some());
    assert!(rt.find("panel-filter").is_some());

    // Left with an empty filter closes the drawer and returns to results.
    send(&mut rt, key(Key::Left));
    assert!(!rt.state.overlays.panel_open);
    assert_eq!(rt.presented_focus_key(), Some("query"));
    assert_eq!(rt.state.search.query.text, "");
    assert!(rt.state.visible);
    assert!(rt.find("action-panel").is_none());

    // Ctrl+K still toggles the drawer open/closed and filters actions.
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(rt.state.overlays.panel_open);
    paste(&mut rt, "copy");
    assert!(
        rt.state
            .overlays
            .panel_actions
            .iter()
            .all(|action| *action != PanelAction::Primary)
    );
    send(&mut rt, key(Key::Left));
    assert!(
        rt.state.overlays.panel_open,
        "Left edits the filter while it contains text"
    );
    assert_eq!(rt.state.overlays.panel_filter.text, "copy");
    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.overlays.panel_open);
    assert_eq!(rt.presented_focus_key(), Some("query"));
    assert!(rt.find("action-panel").is_none());

    // Clicking the prominent footer Actions button opens the drawer, and clicking the scrim closes it.
    settle(&mut rt);
    tap_key(&mut rt, "footer-actions-button");
    assert!(rt.state.overlays.panel_open);
    assert_eq!(rt.presented_focus_key(), Some("panel-filter"));
    tap_key(&mut rt, "action-panel-scrim");
    assert!(!rt.state.overlays.panel_open);
    assert_eq!(rt.presented_focus_key(), Some("query"));

    // Clicking the selected-row cue also opens the drawer.
    tap_key(&mut rt, "row-action-cue");
    assert!(rt.state.overlays.panel_open);
    assert_eq!(rt.presented_focus_key(), Some("panel-filter"));
}

#[test]
fn footer_actions_glow_respects_reduced_motion() {
    let (mut rt, _host) = runtime();
    rt.frame(1.0 / 60.0);
    assert!(
        rt.find("footer-actions-glow").is_some(),
        "rotating glow layer mounts when animations are enabled"
    );

    rt.update(|s, _| s.settings.reduced_motion = true);
    rt.frame(1.0 / 60.0);
    assert!(
        rt.find("footer-actions-glow").is_none(),
        "rotating glow layer is omitted under reduced motion"
    );
}

#[test]
fn right_arrow_only_enters_action_panel_at_query_end() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "visual code");
    rt.update(|s, _| {
        s.search.query.anchor = 2;
        s.search.query.focus = 2;
    });
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Right));
    assert!(
        !rt.state.overlays.panel_open,
        "Right inside query moves the caret"
    );
    assert_eq!(rt.state.search.query.focus, 3);
    assert_eq!(rt.state.search.query.text, "visual code");

    // A selection also keeps normal text editing behaviour.
    rt.update(|s, _| {
        s.search.query.anchor = 0;
        s.search.query.focus = 6;
    });
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Right));
    assert!(!rt.state.overlays.panel_open);

    rt.update(|s, _| {
        let end = s.search.query.text.len();
        s.search.query.anchor = end;
        s.search.query.focus = end;
    });
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Right));
    assert!(rt.state.overlays.panel_open);
    assert_eq!(rt.presented_focus_key(), Some("panel-filter"));
}

#[test]
fn clipboard_view_keeps_preview_and_action_panel_side_by_side() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "cb ");
    assert!(rt.find("clip-preview").is_some());
    assert!(rt.find("action-panel").is_none());
    assert!(rt.find("footer-actions-button").is_some());
    assert!(!rt.state.overlays.panel_open);

    send(&mut rt, key(Key::Right));
    assert!(rt.state.overlays.panel_open);
    assert_eq!(rt.presented_focus_key(), Some("panel-filter"));
    assert!(rt.find("clip-preview").is_some());
    assert!(rt.find("action-panel").is_some());

    send(&mut rt, key(Key::Left));
    assert!(!rt.state.overlays.panel_open);
    assert!(rt.find("action-panel").is_none());
    assert_eq!(rt.presented_focus_key(), Some("query"));
    assert_eq!(rt.state.search.scope, Scope::Clipboard);
}

#[test]
fn ctrl_k_opens_contextual_action_panel_and_executes_copy_path() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "visual");
    assert_eq!(rt.state.search.results[0].title, "Visual Studio Code");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(rt.state.overlays.panel_open);
    assert!(rt.find("action-panel").is_some());
    let actions = rt.state.overlays.panel_actions.clone();
    assert_eq!(actions[0], PanelAction::Primary);
    assert!(actions.contains(&PanelAction::RunAsAdmin));
    assert!(actions.contains(&PanelAction::OpenFileLocation));
    assert!(actions.contains(&PanelAction::CopyPath));
    assert!(actions.contains(&PanelAction::TogglePin));
    assert!(actions.contains(&PanelAction::ToggleHidden));
    assert!(actions.contains(&PanelAction::Uninstall));
    assert_eq!(actions.last(), Some(&PanelAction::Uninstall));
    assert_eq!(rt.state.panel_label(PanelAction::Primary), "Open");

    // Navigate to Copy Path and activate it.
    let index = actions
        .iter()
        .position(|a| *a == PanelAction::CopyPath)
        .unwrap();
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    assert_eq!(rt.state.overlays.panel_selected, index);
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.overlays.panel_open);
    assert_eq!(host.copied().len(), 1);
    assert!(host.copied()[0].ends_with("Visual Studio Code.lnk"));
    assert!(!rt.state.visible);
    assert_eq!(host.huds()[0].0, "Copied path");
}

#[test]
fn action_panel_uninstall_flow_confirms_and_reports_errors() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "visual");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    let actions = rt.state.overlays.panel_actions.clone();
    assert!(actions.contains(&PanelAction::Uninstall));
    assert_eq!(actions.last(), Some(&PanelAction::Uninstall));
    assert!(PanelAction::Uninstall.destructive());
    assert_eq!(rt.state.panel_label(PanelAction::Uninstall), "Uninstall…");

    // Filter to Uninstall, verify the confirmation modal, and cancel first.
    paste(&mut rt, "uninstall");
    assert_eq!(
        rt.state.overlays.panel_actions,
        vec![PanelAction::Uninstall]
    );
    send(&mut rt, key(Key::Enter));
    assert!(matches!(
        rt.state.overlays.modal,
        Modal::ConfirmUninstall { .. }
    ));
    assert_eq!(rt.presented_focus_key(), Some("modal-uninstall"));
    assert!(rt.state.visible);
    assert!(host.uninstall_requests().is_empty());
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert_eq!(rt.presented_focus_key(), Some("query"));

    // Confirming a classic app launches the matched uninstaller request.
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    paste(&mut rt, "uninstall");
    send(&mut rt, key(Key::Enter));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    let requests = host.uninstall_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].name, "Visual Studio Code");
    assert!(
        requests[0]
            .shortcut_path
            .as_ref()
            .is_some_and(|path| path.ends_with("Visual Studio Code.lnk"))
    );
    assert_eq!(requests[0].packaged_id, None);
    assert!(!rt.state.visible);
    assert!(
        host.huds()
            .iter()
            .any(|(title, body)| title == "Opened uninstaller" && body == "Visual Studio Code")
    );

    // Host failures surface as an error notice and keep the deck open, even if a queued blur
    // event from restore_for_launch arrives on the next event-loop turn.
    let (mut rt, host) = runtime();
    host.set_uninstall_error(Some(
        "No unique uninstaller was found for Visual Studio Code",
    ));
    paste(&mut rt, "visual");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    paste(&mut rt, "uninstall");
    rt.update(|s, _| s.focused_once = true);
    send(&mut rt, key(Key::Enter));
    send(&mut rt, key(Key::Enter));
    rt.update(|s, tx| s.on_window_focus(false, tx));
    assert!(rt.state.visible);
    let notice = rt
        .state
        .overlays
        .notice
        .as_ref()
        .expect("uninstall error notice");
    assert_eq!(notice.tone, NoticeTone::Error);
    assert!(
        notice
            .text
            .contains("Could not uninstall Visual Studio Code")
    );

    // Non-app rows do not offer Uninstall.
    let (mut rt, _host) = runtime();
    paste(&mut rt, "cb ");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(
        !rt.state
            .overlays
            .panel_actions
            .contains(&PanelAction::Uninstall)
    );

    // Noise/documentation rows do not offer Uninstall even when revealed by a noise search.
    let (mut rt, _host) = runtime();
    paste(&mut rt, "uninstall");
    let index = rt
        .state
        .search
        .results
        .iter()
        .position(|row| row.title == "Uninstall Helper" && row.kind == RowKind::App)
        .expect("noise app row should be revealed by searching uninstall");
    rt.update(|s, _| s.search.selected = index);
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(rt.state.overlays.panel_open);
    assert!(
        !rt.state
            .overlays
            .panel_actions
            .contains(&PanelAction::Uninstall),
        "noise app rows must not expose Uninstall"
    );
}

#[test]
fn packaged_app_uninstall_starts_background_removal_and_completes() {
    let (mut rt, host) = runtime();
    let before_refresh = host.refresh_apps_calls();
    rt.update(|s, _| {
        s.catalog.data.apps = vec![
            crate::model::AppEntry {
                id: "uwp-zeta".into(),
                name: "Zeta Calc".into(),
                path: std::path::PathBuf::from(
                    r"shell:AppsFolder\Microsoft.ZetaCalc_8wekyb3d8bbwe!App",
                ),
                keywords: vec!["zcalc".into()],
                tier: crate::model::AppTier::App,
                packaged_id: Some("Microsoft.ZetaCalc_8wekyb3d8bbwe!App".into()),
                icon_key: None,
            },
            crate::model::AppEntry {
                id: "uwp-zeta-mail".into(),
                name: "Zeta Mail".into(),
                path: std::path::PathBuf::from(
                    r"shell:AppsFolder\Microsoft.ZetaCalc_8wekyb3d8bbwe!Mail",
                ),
                keywords: vec!["zmail".into()],
                tier: crate::model::AppTier::App,
                packaged_id: Some("Microsoft.ZetaCalc_8wekyb3d8bbwe!Mail".into()),
                icon_key: None,
            },
            crate::model::AppEntry {
                id: "uwp-other".into(),
                name: "Unrelated App".into(),
                path: std::path::PathBuf::from(r"shell:AppsFolder\Other.Vendor_1234567890!App"),
                keywords: vec!["zother".into()],
                tier: crate::model::AppTier::App,
                packaged_id: Some("Other.Vendor_1234567890!App".into()),
                icon_key: None,
            },
        ];
        s.catalog.data.apps_loaded = true;
        s.invalidate_snapshot();
        s.recompute(true);
    });
    host.set_uninstall_outcome(crate::platform::UninstallOutcome::Started);
    paste(&mut rt, "zcalc");
    assert_eq!(rt.state.search.results[0].id, "uwp-zeta");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    paste(&mut rt, "uninstall");
    send(&mut rt, key(Key::Enter));
    send(&mut rt, key(Key::Enter));
    let requests = host.uninstall_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(
        requests[0].packaged_id.as_deref(),
        Some("Microsoft.ZetaCalc_8wekyb3d8bbwe!App")
    );
    assert_eq!(requests[0].shortcut_path, None);
    assert!(!rt.state.visible);
    assert!(
        host.huds()
            .iter()
            .any(|(title, body)| title == "Uninstalling" && body == "Zeta Calc")
    );

    rt.update(|s, tx| {
        s.finish_packaged_uninstall(
            "Zeta Calc".into(),
            "Microsoft.ZetaCalc_8wekyb3d8bbwe!App".into(),
            Ok(()),
            tx,
        )
    });
    assert_eq!(host.refresh_apps_calls(), before_refresh + 1);
    assert!(
        rt.state
            .catalog
            .data
            .apps
            .iter()
            .all(|app| app.id != "uwp-zeta" && app.id != "uwp-zeta-mail"),
        "all sibling entries sharing the package family are pruned immediately"
    );
    assert!(
        rt.state
            .catalog
            .data
            .apps
            .iter()
            .any(|app| app.id == "uwp-other"),
        "unrelated packaged apps are retained"
    );
    assert!(rt.state.overlays.notice.as_ref().is_some_and(|notice| {
        notice.tone == NoticeTone::Success && notice.text == "Uninstalled Zeta Calc"
    }));
    assert!(
        host.huds()
            .iter()
            .any(|(title, body)| title == "Uninstalled" && body == "Zeta Calc")
    );

    rt.update(|s, tx| {
        s.finish_packaged_uninstall(
            "Zeta Calc".into(),
            "Microsoft.ZetaCalc_8wekyb3d8bbwe!App".into(),
            Err("Access denied".into()),
            tx,
        )
    });
    assert!(rt.state.overlays.notice.as_ref().is_some_and(|notice| {
        notice.tone == NoticeTone::Error
            && notice
                .text
                .contains("Could not uninstall Zeta Calc: Access denied")
    }));
    assert!(
        host.huds()
            .iter()
            .any(|(title, body)| title == "Uninstall failed" && body.contains("Access denied"))
    );
}

#[test]
fn classic_uninstall_completion_prunes_cached_app_immediately() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "visual");
    assert_eq!(rt.state.search.results[0].title, "Visual Studio Code");
    let shortcut = rt
        .state
        .catalog
        .data
        .apps
        .iter()
        .find(|app| app.name == "Visual Studio Code")
        .unwrap()
        .path
        .clone();
    let before_refresh = host.refresh_apps_calls();
    rt.update(|s, tx| s.finish_classic_uninstall("Visual Studio Code".into(), shortcut, tx));
    assert!(
        rt.state
            .catalog
            .data
            .apps
            .iter()
            .all(|app| app.name != "Visual Studio Code")
    );
    assert!(
        rt.state
            .search
            .results
            .iter()
            .all(|row| row.title != "Visual Studio Code"),
        "stale app row is removed from the visible results"
    );
    assert_eq!(host.refresh_apps_calls(), before_refresh + 1);
    assert!(rt.state.overlays.notice.as_ref().is_some_and(|notice| {
        notice.tone == NoticeTone::Success && notice.text == "Uninstalled Visual Studio Code"
    }));
    assert!(
        host.huds()
            .iter()
            .any(|(title, body)| title == "Uninstalled" && body == "Visual Studio Code")
    );
}

#[test]
fn uninstall_completion_does_not_steal_focus_from_open_panel() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "visual");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(rt.state.overlays.panel_open);
    assert_eq!(rt.presented_focus_key(), Some("panel-filter"));
    rt.update(|s, tx| {
        s.finish_packaged_uninstall(
            "Other App".into(),
            "Other.Publisher_1234567890!App".into(),
            Ok(()),
            tx,
        )
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.overlays.panel_open);
    assert_eq!(
        rt.presented_focus_key(),
        Some("panel-filter"),
        "background uninstall completion must not pull focus back to the query"
    );
}

#[test]
fn launching_dead_shortcut_with_existing_lnk_prunes_catalog_entry() {
    let dir = tempfile::tempdir().unwrap();
    let shortcut = dir.path().join("Visual Studio Code.lnk");
    std::fs::write(&shortcut, "not a real link").unwrap();
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        let app = s
            .catalog
            .data
            .apps
            .iter_mut()
            .find(|app| app.name == "Visual Studio Code")
            .expect("fixture app");
        app.path = shortcut.clone();
        s.invalidate_snapshot();
    });
    host.set_shortcut_dead(&shortcut, true);
    host.set_launch_error(Some("file not found (error 2)"));
    paste(&mut rt, "visual");
    assert_eq!(rt.state.search.results[0].title, "Visual Studio Code");
    let before_refresh = host.refresh_apps_calls();
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.visible);
    assert!(
        rt.state
            .catalog
            .data
            .apps
            .iter()
            .all(|app| app.name != "Visual Studio Code"),
        "dead shortcut with an existing .lnk should be pruned"
    );
    assert!(
        rt.state
            .search
            .results
            .iter()
            .all(|row| row.title != "Visual Studio Code")
    );
    assert!(rt.state.overlays.notice.as_ref().is_some_and(|notice| {
        notice.tone == NoticeTone::Info
            && notice
                .text
                .contains("Visual Studio Code is no longer installed")
    }));
    assert_eq!(host.refresh_apps_calls(), before_refresh + 1);
}

#[test]
fn launching_missing_app_shortcut_prunes_stale_catalog_entry() {
    let (mut rt, host) = runtime();
    host.set_launch_error(Some("file not found (error 2)"));
    paste(&mut rt, "visual");
    assert_eq!(rt.state.search.results[0].title, "Visual Studio Code");
    let before_refresh = host.refresh_apps_calls();
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.visible);
    assert!(
        rt.state
            .catalog
            .data
            .apps
            .iter()
            .all(|app| app.name != "Visual Studio Code")
    );
    assert!(
        rt.state
            .search
            .results
            .iter()
            .all(|row| row.title != "Visual Studio Code")
    );
    assert!(rt.state.overlays.notice.as_ref().is_some_and(|notice| {
        notice.tone == NoticeTone::Info
            && notice
                .text
                .contains("Visual Studio Code is no longer installed")
    }));
    assert_eq!(host.refresh_apps_calls(), before_refresh + 1);
}

#[test]
fn action_panel_filters_actions_by_typing_and_clears_on_close() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "win ");
    paste(&mut rt, "terminal");
    assert_eq!(rt.state.search.results[0].title, "Windows Terminal");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(rt.state.overlays.panel_open);
    assert_eq!(rt.presented_focus_key(), Some("panel-filter"));
    let all_count = rt.state.overlays.panel_actions.len();

    // Typing filters while the panel stays open; no-results keeps the panel visible.
    paste(&mut rt, "path");
    assert!(rt.state.overlays.panel_open);
    assert_eq!(rt.state.overlays.panel_actions, vec![PanelAction::CopyPath]);
    assert_eq!(rt.state.overlays.panel_selected, 0);
    assert!(rt.find("panel-actions").is_some());

    paste(&mut rt, "zzzz");
    assert!(rt.state.overlays.panel_open);
    assert!(rt.state.overlays.panel_actions.is_empty());
    assert!(rt.find("panel-filter").is_some());

    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.overlays.panel_open);
    assert_eq!(rt.presented_focus_key(), Some("query"));
    assert!(rt.state.overlays.panel_filter.text.is_empty());

    // Reopening starts with the full unfiltered list again.
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert_eq!(rt.state.overlays.panel_actions.len(), all_count);
    assert!(!rt.state.overlays.panel_actions.is_empty());

    // Filtering to Copy Path and pressing Enter runs it.
    paste(&mut rt, "path");
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.overlays.panel_open);
    assert_eq!(host.copied(), vec!["Windows Terminal".to_owned()]);
}

#[test]
fn action_panel_direct_shortcuts_run_available_actions() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "visual");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    let ctrl_shift = Mods {
        shift: true,
        ..ctrl()
    };

    // Ctrl+Shift+C copies the path without hunting through the list.
    send(&mut rt, with_mods(Key::Command('c'), ctrl_shift));
    assert!(!rt.state.overlays.panel_open);
    assert_eq!(host.copied().len(), 1);
    assert!(host.copied()[0].ends_with("Visual Studio Code.lnk"));

    // Ctrl+Shift+Enter runs as administrator.
    let (mut rt, host) = runtime();
    paste(&mut rt, "visual");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    send(&mut rt, with_mods(Key::Enter, ctrl_shift));
    assert_eq!(host.admin_launches().len(), 1);
    assert!(!rt.state.visible);

    // Adding Alt must not trigger RunAsAdmin.
    let (mut rt, host) = runtime();
    paste(&mut rt, "visual");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    let ctrl_alt_shift = Mods {
        alt: true,
        shift: true,
        ..ctrl()
    };
    send(&mut rt, with_mods(Key::Enter, ctrl_alt_shift));
    assert!(host.admin_launches().is_empty());
    assert!(rt.state.overlays.panel_open);
    assert!(rt.state.visible);

    // Ctrl+Enter in the panel copies a clipboard item without pasting.
    let (mut rt, host) = runtime();
    paste(&mut rt, "cb ");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    send(&mut rt, with_mods(Key::Enter, ctrl()));
    assert_eq!(host.copied().len(), 1);
    assert!(host.pasted().is_empty());
    assert!(!rt.state.visible);

    // Ctrl+Del deletes the selected clipboard item from inside the panel.
    let (mut rt, host) = runtime();
    paste(&mut rt, "cb ");
    let before = rt.state.clipboard.store.len();
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    send(&mut rt, with_mods(Key::Delete, ctrl()));
    assert_eq!(rt.state.clipboard.store.len(), before - 1);
    assert!(!rt.state.overlays.panel_open);
    assert!(rt.state.visible);
    assert_eq!(
        host.clipboard_commands().last(),
        Some(&crate::platform::ClipboardCommand::Persist)
    );
}

#[test]
fn action_panel_filters_and_runs_clipboard_transform() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "cb ");
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.search.results[1].id, "clip-demo-2");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(
        rt.state.overlays.panel_actions.len() > 10,
        "clipboard row exposes many transforms"
    );
    paste(&mut rt, "snake");
    assert_eq!(
        rt.state.overlays.panel_actions,
        vec![PanelAction::Transform(
            crate::transforms::TextTransform::SnakeCase
        )]
    );
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.copied().len(), 1);
    assert!(
        host.copied()[0].starts_with("the_quick_brown_fox_jumps_over_the_lazy_dog"),
        "copied: {}",
        host.copied()[0]
    );
    assert!(!rt.state.visible);
}

#[test]
fn action_panel_runs_as_administrator_and_handles_cancellation() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "visual");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    let index = rt
        .state
        .overlays
        .panel_actions
        .iter()
        .position(|a| *a == PanelAction::RunAsAdmin)
        .unwrap();
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.overlays.panel_selected, index);
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.admin_launches().len(), 1);
    assert!(matches!(
        host.admin_launches()[0],
        LaunchTarget::Shortcut(_)
    ));
    assert!(!rt.state.visible);

    // UAC cancellation (host error) reopens with an error notice and keeps state usable.
    let (mut rt, host) = runtime();
    host.set_admin_error(Some("The operation was cancelled by the user (error 1223)"));
    paste(&mut rt, "visual");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    send(&mut rt, key(Key::Down));
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.visible, "cancelled elevation reopens the deck");
    assert_eq!(
        rt.state.overlays.notice.as_ref().map(|n| n.tone),
        Some(NoticeTone::Error)
    );
    assert!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .unwrap()
            .text
            .contains("administrator")
    );
}

#[test]
fn action_panel_pins_hides_and_restores_items() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "calculator");
    assert_eq!(rt.state.search.results[0].title, "Calculator");
    let app_id = rt.state.search.results[0].id.clone();
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    let index = rt
        .state
        .overlays
        .panel_actions
        .iter()
        .position(|a| *a == PanelAction::TogglePin)
        .unwrap();
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.local.is_pinned(&app_id));
    assert_eq!(rt.state.search.query.text, "calculator", "pin keeps query");
    assert!(!rt.state.overlays.panel_open);

    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    let index = rt
        .state
        .overlays
        .panel_actions
        .iter()
        .position(|a| *a == PanelAction::ToggleHidden)
        .unwrap();
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.local.is_hidden(&app_id));
    assert!(!rt.state.local.is_pinned(&app_id), "hiding unpins");
    assert!(rt.state.search.results.iter().all(|r| r.id != app_id));

    // Restore from Settings → Hidden & Pinned.
    rt.update(|s, tx| s.open_subview(SubView::HiddenPinned, tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("managed-0").is_some());
    rt.update(|s, tx| s.unhide_item(&app_id.clone(), tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.local.is_hidden(&app_id));
    assert!(rt.state.managed_items().is_empty());
}

#[test]
fn kill_process_requires_confirmation_and_then_terminates() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "win ");
    paste(&mut rt, "terminal");
    assert_eq!(rt.state.search.results[0].title, "Windows Terminal");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    let index = rt
        .state
        .overlays
        .panel_actions
        .iter()
        .position(|a| *a == PanelAction::KillProcess)
        .unwrap();
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert!(matches!(
        rt.state.overlays.modal,
        Modal::KillProcess { pid: 4424, .. }
    ));
    assert!(rt.find("kill-dialog").is_some());
    assert_eq!(rt.presented_focus_key(), Some("modal-kill"));
    assert!(
        host.killed_pids().is_empty(),
        "nothing is killed before confirming"
    );

    // Esc cancels without killing.
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert!(host.killed_pids().is_empty());

    // Reopen and confirm.
    rt.update(|s, _| {
        s.overlays.modal = Modal::KillProcess {
            pid: 4424,
            name: "Windows Terminal".into(),
        }
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("modal-kill"));
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.killed_pids(), vec![4424]);
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert_eq!(
        rt.state.overlays.notice.as_ref().map(|n| n.tone),
        Some(NoticeTone::Success)
    );
}

// ---- Floating right-click context menu -------------------------------------------------------

#[test]
fn context_menu_placement_flips_clamps_and_sanitizes() {
    let win = (960.0, 608.0);
    let menu = (264.0, 200.0);
    let margin = 10.0;

    assert_eq!(
        crate::view::place_context_menu((180.0, 120.0), menu, win, margin),
        (180.0, 120.0)
    );
    assert_eq!(
        crate::view::place_context_menu((900.0, 120.0), menu, win, margin),
        (636.0, 120.0),
        "right edge should flip menu to the left of the cursor"
    );
    assert_eq!(
        crate::view::place_context_menu((180.0, 520.0), menu, win, margin),
        (180.0, 320.0),
        "bottom edge should flip menu above the cursor"
    );
    assert_eq!(
        crate::view::place_context_menu((180.0, 300.0), (264.0, 460.0), win, margin),
        (180.0, 138.0),
        "tall menu should shift upward to stay inside the window"
    );
    assert_eq!(
        crate::view::place_context_menu((f32::NAN, f32::INFINITY), menu, win, margin),
        (10.0, 10.0),
        "non-finite coordinates sanitize to the safe margin"
    );
}

#[test]
fn right_click_opens_floating_context_menu_with_exact_actions_and_runs_pin() {
    let (mut rt, _host) = runtime();
    rt.frame(1.0 / 60.0);
    assert!(rt.state.search.results.len() >= 3);
    assert_eq!(rt.state.search.selected, 0);

    // Capture the second row's expected actions via the keyboard action list first.
    let target_id = rt.state.search.results[1].id.clone();
    let target_key = result_row_layout_key(&rt, &target_id);
    rt.update(|s, _| {
        s.search.selected = 1;
        s.refresh_panel_actions();
    });
    let expected_actions = rt.state.overlays.panel_actions.clone();
    let expected_labels: Vec<String> = expected_actions
        .iter()
        .map(|a| rt.state.panel_label(*a))
        .collect();
    assert!(expected_actions.contains(&PanelAction::TogglePin));

    // Return selection to row 0, then right-click row 1 directly.
    rt.update(|s, _| {
        s.search.selected = 0;
        s.refresh_panel_actions();
    });
    rt.frame(1.0 / 60.0);
    right_click_key(&mut rt, &target_key);

    assert_eq!(rt.state.search.selected, 1, "right-click selects row");
    assert!(rt.state.overlays.context_menu.is_some());
    assert!(
        !rt.state.overlays.panel_open,
        "right-click opens floating menu instead of side drawer"
    );
    assert!(rt.find("context-menu").is_some());
    assert!(rt.find("action-panel").is_none());
    assert_eq!(rt.presented_focus_key(), Some("context-menu"));
    assert_eq!(rt.state.esc_layer(), EscLayer::ContextMenu);
    assert_eq!(rt.state.overlays.panel_actions, expected_actions);
    let actual_labels: Vec<String> = rt
        .state
        .overlays
        .panel_actions
        .iter()
        .map(|a| rt.state.panel_label(*a))
        .collect();
    assert_eq!(actual_labels, expected_labels);

    // Clicking Pin inside the floating context menu pins the right-clicked row and closes.
    let pin_index = expected_actions
        .iter()
        .position(|a| *a == PanelAction::TogglePin)
        .unwrap();
    tap_key(&mut rt, &format!("context-menu-{pin_index}"));
    assert!(rt.state.overlays.context_menu.is_none());
    assert!(rt.find("context-menu").is_none());
    assert!(rt.state.local.is_pinned(&target_id));
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn context_menu_scrim_dismisses_blocks_hover_and_moves_on_second_right_click() {
    let (mut rt, _host) = runtime();
    rt.frame(1.0 / 60.0);
    let row0_id = rt.state.search.results[0].id.clone();
    let row1_id = rt.state.search.results[1].id.clone();
    let row2_id = rt.state.search.results[2].id.clone();
    let row0_key = result_row_layout_key(&rt, &row0_id);
    let row1_key = result_row_layout_key(&rt, &row1_id);
    let row2_key = result_row_layout_key(&rt, &row2_id);

    right_click_key(&mut rt, &row0_key);
    assert_eq!(rt.state.search.selected, 0);
    assert!(rt.state.overlays.context_menu.is_some());

    // Hovering another row while the context menu is open keeps selection locked.
    if let Some((rx, ry)) = rt.find(&row2_key) {
        rt.pointer_move(rx, ry);
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.search.selected, 0);

    // Right-clicking outside the open menu dismisses it (matching browser scrim behavior),
    // and the next right-click on row 1 opens row 1's menu cleanly.
    let (_, row1_y) = rt.find(&row1_key).expect("row 1 laid out");
    rt.secondary_down(120.0, row1_y);
    rt.secondary_up(120.0, row1_y);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.overlays.context_menu.is_none());
    assert_eq!(rt.state.search.selected, 0);

    rt.secondary_down(120.0, row1_y);
    rt.secondary_up(120.0, row1_y);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.selected, 1);
    assert!(rt.state.overlays.context_menu.is_some());

    // Left-clicking outside on the scrim closes the menu without activating any row.
    rt.pointer_down(900.0, 500.0);
    rt.pointer_up(900.0, 500.0);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.overlays.context_menu.is_none());
    assert!(rt.find("context-menu").is_none());
    assert!(rt.state.visible);
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn context_menu_keyboard_navigation_swallows_typing_and_switches_to_drawer() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "visual");
    let row0_id = rt.state.search.results[0].id.clone();
    let row0_key = result_row_layout_key(&rt, &row0_id);
    right_click_key(&mut rt, &row0_key);
    assert!(rt.state.overlays.context_menu.is_some());
    assert_eq!(rt.state.overlays.context_menu.unwrap().selected, 0);

    // Typing while the context menu is open must not mutate the query behind it.
    send(&mut rt, key(Key::Text("z".into())));
    assert_eq!(rt.state.search.query.text, "visual");
    assert!(rt.state.overlays.context_menu.is_some());

    // Arrow keys, Home, and End navigate menu options.
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.overlays.context_menu.unwrap().selected, 1);
    send(&mut rt, key(Key::End));
    let last = rt.state.overlays.panel_actions.len() - 1;
    assert_eq!(rt.state.overlays.context_menu.unwrap().selected, last);
    send(&mut rt, key(Key::Home));
    assert_eq!(rt.state.overlays.context_menu.unwrap().selected, 0);

    // Ctrl+K transitions from the floating context menu into the filterable Action Drawer.
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(rt.state.overlays.context_menu.is_none());
    assert!(rt.state.overlays.panel_open);
    assert_eq!(rt.presented_focus_key(), Some("panel-filter"));

    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.overlays.panel_open);

    // Reopen and verify Escape closes the floating context menu cleanly.
    right_click_key(&mut rt, &row0_key);
    assert!(rt.state.overlays.context_menu.is_some());
    send(&mut rt, key(Key::Escape));
    assert!(rt.state.overlays.context_menu.is_none());
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn right_click_works_on_clipboard_emoji_and_file_preview() {
    // Clipboard scope.
    let (mut rt, _host) = runtime();
    paste(&mut rt, "cb ");
    let clip_id = rt.state.search.results[0].id.clone();
    let clip_key = result_row_layout_key(&rt, &clip_id);
    right_click_key(&mut rt, &clip_key);
    assert!(rt.state.overlays.context_menu.is_some());
    assert!(
        rt.state
            .overlays
            .panel_actions
            .contains(&PanelAction::DeleteClipboard)
    );
    assert!(
        rt.state
            .overlays
            .panel_actions
            .contains(&PanelAction::TogglePin)
    );
    let del_index = rt
        .state
        .overlays
        .panel_actions
        .iter()
        .position(|a| *a == PanelAction::DeleteClipboard)
        .unwrap();
    assert!(
        rt.find(&format!("context-menu-sep-{del_index}")).is_some(),
        "destructive Delete Clipboard Item should have a separator above it"
    );
    send(&mut rt, key(Key::Escape));
    assert!(rt.state.overlays.context_menu.is_none());

    // Emoji scope.
    let (mut rt, _host) = runtime();
    paste(&mut rt, "em ");
    let emoji_id = rt.state.search.results[0].id.clone();
    let tile_key = format!("emoji-cell-{}", emoji_id.replace(':', "-"));
    right_click_key(&mut rt, &tile_key);
    assert!(rt.state.overlays.context_menu.is_some());
    assert_eq!(
        rt.state.overlays.panel_actions,
        vec![
            PanelAction::Primary,
            PanelAction::PasteEmoji,
            PanelAction::TogglePin,
        ]
    );
    send(&mut rt, key(Key::Escape));
    assert!(rt.state.overlays.context_menu.is_none());

    // File preview pane.
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.files.index.entries = std::sync::Arc::new(vec![crate::model::FileEntry::from_path(
            std::path::PathBuf::from(r"C:\Users\Demo\notes.txt"),
        )]);
        s.set_scope(Scope::Files, tx);
    });
    paste(&mut rt, "notes");
    assert!(rt.find("file-preview").is_some());
    right_click_key(&mut rt, "file-preview");
    assert!(rt.state.overlays.context_menu.is_some());
    assert!(
        rt.state
            .overlays
            .panel_actions
            .contains(&PanelAction::PreviewFile)
    );
    assert!(
        rt.state
            .overlays
            .panel_actions
            .contains(&PanelAction::OpenFileLocation)
    );
}

fn assert_no_hover_flash(rt: &mut Runtime<AppState>, key_a: &str, key_b: &str) {
    let (ax, ay) = rt
        .find(key_a)
        .unwrap_or_else(|| panic!("missing element {key_a}"));
    let (bx, by) = rt
        .find(key_b)
        .unwrap_or_else(|| panic!("missing element {key_b}"));
    rt.pointer_move(ax, ay);
    settle(rt);
    rt.pointer_move(bx, by);
    let mut saw_a = false;
    let mut saw_b = false;
    for frame in 0..20 {
        rt.frame(1.0 / 60.0);
        for (key, seen) in [(key_a, &mut saw_a), (key_b, &mut saw_b)] {
            if let Some(el) = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key))
            {
                *seen = true;
                if let Some(eff) = el.effective_fill {
                    assert_eq!(
                        eff, el.fill,
                        "frame {frame} {key} blended hover_fill over fill: eff={eff:?} fill={:?}",
                        el.fill
                    );
                }
            }
        }
    }
    assert!(saw_a, "never inspected painted element {key_a}");
    assert!(saw_b, "never inspected painted element {key_b}");
}

#[test]
fn context_menu_hover_switch_does_not_flash_brighter_than_selection() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "visual");
    let row0_id = rt.state.search.results[0].id.clone();
    let row0_key = result_row_layout_key(&rt, &row0_id);
    right_click_key(&mut rt, &row0_key);
    settle(&mut rt);

    assert_no_hover_flash(&mut rt, "context-menu-0", "context-menu-1");
}

#[test]
fn results_clipboard_and_action_drawer_hover_switches_do_not_flash() {
    // Main results list (virtual_rows keys rows as list-{entry_index}).
    let (mut rt, _host) = runtime();
    rt.frame(1.0 / 60.0);
    let id0 = rt.state.search.results[0].id.clone();
    let id1 = rt.state.search.results[1].id.clone();
    let r0 = result_row_layout_key(&rt, &id0);
    let r1 = result_row_layout_key(&rt, &id1);
    assert_no_hover_flash(&mut rt, &r0, &r1);

    // Action Drawer options.
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    settle(&mut rt);
    assert_no_hover_flash(&mut rt, "panel-0", "panel-1");

    // Clipboard rows.
    let (mut rt, _host) = runtime();
    paste(&mut rt, "cb ");
    settle(&mut rt);
    let cid0 = rt.state.search.results[0].id.clone();
    let cid1 = rt.state.search.results[1].id.clone();
    let c0 = result_row_layout_key(&rt, &cid0);
    let c1 = result_row_layout_key(&rt, &cid1);
    assert_no_hover_flash(&mut rt, &c0, &c1);
}

#[test]
fn context_menu_closes_and_restores_focus_when_refresh_changes_or_empties_target() {
    use crate::search::SearchOutput;

    let (mut rt, _host) = runtime();
    rt.frame(1.0 / 60.0);
    let row0_id = rt.state.search.results[0].id.clone();
    let row0_key = result_row_layout_key(&rt, &row0_id);
    let alt_row = rt.state.search.results[1].clone();
    let alt_id = alt_row.id.clone();
    assert_ne!(row0_id, alt_id);

    // 1. Background refresh replaces row 0 with a different item: menu must close and restore
    //    query focus instead of retargeting to the new row 0.
    right_click_key(&mut rt, &row0_key);
    assert!(rt.state.overlays.context_menu.is_some());
    assert_eq!(
        rt.state.overlays.context_menu_target_id.as_deref(),
        Some(row0_id.as_str())
    );
    assert!(!rt.state.search.query.focused);
    rt.update(|s, tx| {
        let generation = s.search.generation;
        let snapshot = std::sync::Arc::new(crate::search::SearchSnapshot::default());
        s.finish_search(
            generation,
            SearchOutput {
                rows: vec![alt_row],
                calc_error: None,
            },
            snapshot,
            tx,
        );
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.overlays.context_menu.is_none());
    assert!(rt.state.overlays.context_menu_target_id.is_none());
    assert!(rt.state.search.query.focused);
    assert_eq!(rt.presented_focus_key(), Some("query"));

    // 2. Background refresh empties results: menu must close and restore query focus.
    let (mut rt, _host) = runtime();
    rt.frame(1.0 / 60.0);
    let row0_id = rt.state.search.results[0].id.clone();
    let row0_key = result_row_layout_key(&rt, &row0_id);
    right_click_key(&mut rt, &row0_key);
    assert!(rt.state.overlays.context_menu.is_some());
    rt.update(|s, tx| {
        let generation = s.search.generation;
        let snapshot = std::sync::Arc::new(crate::search::SearchSnapshot::default());
        s.finish_search(generation, SearchOutput::default(), snapshot, tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.overlays.context_menu.is_none());
    assert!(rt.state.search.query.focused);
    assert_eq!(rt.presented_focus_key(), Some("query"));

    // 3. Guard direct activation if target_id does not match the selected row.
    let (mut rt, _host) = runtime();
    rt.frame(1.0 / 60.0);
    let row0_id = rt.state.search.results[0].id.clone();
    let row1_id = rt.state.search.results[1].id.clone();
    let row0_key = result_row_layout_key(&rt, &row0_id);
    right_click_key(&mut rt, &row0_key);
    let pin_index = rt
        .state
        .overlays
        .panel_actions
        .iter()
        .position(|a| *a == PanelAction::TogglePin)
        .unwrap();
    rt.update(|s, tx| {
        s.search.selected = 1;
        s.activate_context_menu_index(pin_index, tx);
    });
    assert!(rt.state.overlays.context_menu.is_none());
    assert!(!rt.state.local.is_pinned(&row1_id));
    assert!(!rt.state.local.is_pinned(&row0_id));
}
