use super::*;

#[test]
fn appearance_and_theme_queries_open_the_appearance_tab() {
    for query in ["appearance", "theme", "themes"] {
        let (mut rt, _host) = runtime();
        paste(&mut rt, query);
        assert_eq!(rt.state.search.results[0].id, "builtin:appearance");
        assert_eq!(
            rt.state.search.results[0].action,
            crate::model::Action::Builtin(crate::model::BuiltinAction::OpenAppearance)
        );
        send(&mut rt, key(Key::Enter));
        rt.frame(1.0 / 60.0);
        assert!(rt.state.settings_ui.window_open);
        assert_eq!(
            rt.state.settings_ui.tab,
            crate::model::SettingsTab::Appearance
        );
        assert_eq!(rt.presented_focus_key(), Some("appearance-theme-warm"));
        for key in [
            "warm", "paper", "blush", "aero", "ocean", "violet", "rose", "forest", "oled",
        ] {
            assert!(
                rt.find(&format!("appearance-theme-{key}")).is_some(),
                "missing {key} theme card for query {query}"
            );
        }
    }
}

#[test]
fn guide_and_hotkey_queries_open_their_settings_tabs() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "help");
    assert_eq!(
        rt.state.search.results[0].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::OpenGuide)
    );
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.settings_ui.window_open);
    assert_eq!(rt.state.settings_ui.tab, crate::model::SettingsTab::Guide);
    assert_eq!(rt.presented_focus_key(), Some("guide-alias-cb"));

    let (mut rt, _host) = runtime();
    paste(&mut rt, "?");
    assert_eq!(rt.state.search.results[0].id, "builtin:guide");
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.settings_ui.tab, crate::model::SettingsTab::Guide);

    let (mut rt, _host) = runtime();
    paste(&mut rt, "hotkeys");
    assert_eq!(
        rt.state.search.results[0].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::OpenHotkeys)
    );
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.settings_ui.window_open);
    assert_eq!(rt.state.settings_ui.tab, crate::model::SettingsTab::Hotkeys);
    assert_eq!(rt.presented_focus_key(), Some("hotkey-main-record"));
    assert!(rt.find("hotkey-main").is_some());
    assert!(rt.find("hotkey-clipboard").is_some());
}

#[test]
fn hotkeys_tab_records_and_clears_entry_hotkeys() {
    let dir = tempfile::tempdir().unwrap();
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.paths.commands = Some(dir.path().join("commands.toml"));
        s.catalog.data.commands.push(CommandEntry {
            id: "cmd:deploy".into(),
            name: "Deploy".into(),
            subtitle: "Ship it".into(),
            keywords: vec!["deploy".into()],
            target: LaunchTarget::Url("https://example.com".into()),
            quicklink: None,
            hotkey: String::new(),
        });
        s.invalidate_snapshot();
    });
    rt.update(|s, tx| s.open_hotkeys(tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("hotkey-entry-cmd-deploy-record").is_some());

    rt.update(|_, tx| tx.focus("hotkey-entry-cmd-deploy-record", true));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.presented_focus_key(),
        Some("hotkey-entry-cmd-deploy-record")
    );
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        rt.state.hotkeys.recording,
        Some(crate::model::HotkeyTarget::Entry("cmd:deploy".into()))
    );
    assert_eq!(
        rt.presented_focus_key(),
        Some("hotkey-entry-cmd-deploy-record")
    );
    send(
        &mut rt,
        with_mods(
            Key::Text("d".into()),
            Mods {
                ctrl: true,
                alt: true,
                ..Mods::NONE
            },
        ),
    );
    assert_eq!(
        rt.state.hotkeys.recording, None,
        "notice={:?}",
        rt.state.overlays.notice
    );
    let deploy_hotkey = |rt: &Runtime<AppState>| {
        rt.state
            .catalog
            .data
            .commands
            .iter()
            .find(|command| command.id == "cmd:deploy")
            .unwrap()
            .hotkey
            .clone()
    };
    assert_eq!(deploy_hotkey(&rt), "ctrl+alt+d");
    assert_eq!(
        rt.presented_focus_key(),
        Some("hotkey-entry-cmd-deploy-record")
    );
    assert!(host.hotkey_updates().iter().any(|(target, chord)| {
        *target == crate::model::HotkeyTarget::Entry("cmd:deploy".into()) && chord == "ctrl+alt+d"
    }));
    let saved = std::fs::read_to_string(dir.path().join("commands.toml")).unwrap();
    assert!(saved.contains("hotkey = \"ctrl+alt+d\""), "{saved}");

    // Reject a chord already bound to the main hotkey.
    send(&mut rt, key(Key::Enter));
    send(
        &mut rt,
        with_mods(
            Key::Text(" ".into()),
            Mods {
                alt: true,
                ..Mods::NONE
            },
        ),
    );
    assert_eq!(deploy_hotkey(&rt), "ctrl+alt+d");
    assert!(
        rt.state
            .settings_ui
            .notice
            .as_ref()
            .is_some_and(|notice| notice.tone == NoticeTone::Error)
    );
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.hotkeys.recording, None);

    // Clear restores an unbound entry and persists the empty hotkey.
    rt.update(|_, tx| tx.focus("hotkey-entry-cmd-deploy-clear", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert!(deploy_hotkey(&rt).is_empty());
    assert_eq!(
        rt.presented_focus_key(),
        Some("hotkey-entry-cmd-deploy-record")
    );
    let saved = std::fs::read_to_string(dir.path().join("commands.toml")).unwrap();
    assert!(!saved.contains("hotkey ="), "{saved}");
}

#[test]
fn custom_hotkeys_sync_and_trigger_commands_snippets_and_quicklinks() {
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.catalog.data.commands.push(CommandEntry {
            id: "cmd:open".into(),
            name: "Open Example".into(),
            subtitle: String::new(),
            keywords: vec![],
            target: LaunchTarget::Url("https://example.com".into()),
            quicklink: None,
            hotkey: "ctrl+alt+o".into(),
        });
        s.catalog.data.commands.push(CommandEntry {
            id: "cmd:conflict".into(),
            name: "Conflict".into(),
            subtitle: String::new(),
            keywords: vec![],
            target: LaunchTarget::Url("https://example.org".into()),
            quicklink: None,
            hotkey: "ctrl+alt+o".into(),
        });
        s.catalog.data.commands.push(CommandEntry {
            id: "cmd:gh".into(),
            name: "GitHub Search".into(),
            subtitle: String::new(),
            keywords: vec!["gh".into()],
            target: LaunchTarget::Url("https://github.com/search?q={query}".into()),
            quicklink: Some(Quicklink {
                pattern: "gh {query}".into(),
                url_template: "https://github.com/search?q={query}".into(),
            }),
            hotkey: "ctrl+alt+g".into(),
        });
        s.catalog.data.snippets.push(crate::model::SnippetEntry {
            id: "snippet:sig".into(),
            name: "Sign off".into(),
            keyword: None,
            pattern: None,
            text: "Best,{cursor}".into(),
            hotkey: "ctrl+alt+s".into(),
        });
        s.sync_entry_hotkeys();
    });
    let updates = host.hotkey_updates();
    assert!(updates.iter().any(|(target, chord)| {
        *target == crate::model::HotkeyTarget::Entry("cmd:open".into()) && chord == "ctrl+alt+o"
    }));
    assert!(updates.iter().any(|(target, chord)| {
        *target == crate::model::HotkeyTarget::Entry("cmd:gh".into()) && chord == "ctrl+alt+g"
    }));
    assert!(updates.iter().any(|(target, chord)| {
        *target == crate::model::HotkeyTarget::Entry("snippet:sig".into()) && chord == "ctrl+alt+s"
    }));
    assert!(!updates.iter().any(|(target, _)| {
        *target == crate::model::HotkeyTarget::Entry("cmd:conflict".into())
    }));
    assert!(
        rt.state
            .hotkeys
            .issues
            .iter()
            .any(|issue| issue.contains("Conflict") && issue.contains("already bound"))
    );

    // Triggering a command launches it while hidden.
    rt.update(|s, tx| {
        if s.visible {
            s.hide(tx);
        }
        s.run_entry_hotkey("cmd:open", tx);
    });
    assert_eq!(
        host.launches().last().cloned(),
        Some(LaunchTarget::Url("https://example.com".into()))
    );
    assert_eq!(host.launch_restore_flags().last().copied(), Some(false));

    // Triggering a snippet pastes expanded text.
    rt.update(|s, tx| s.run_entry_hotkey("snippet:sig", tx));
    assert_eq!(host.copied().last().cloned().as_deref(), Some("Best,"));
    let pasted = host.pasted();
    assert!(
        pasted
            .last()
            .is_some_and(|(text, left)| text == "Best," && *left == 0)
    );
    assert_eq!(host.paste_restore_flags().last().copied(), Some(false));

    // Triggering a parameterised quicklink opens the overlay prefilled for its argument.
    rt.update(|s, tx| s.run_entry_hotkey("cmd:gh", tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.search.query.text, "gh ");
}

#[test]
fn hidden_hotkey_launch_refreshes_usage_timestamp() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.catalog.data.commands.push(CommandEntry {
            id: "cmd:clock".into(),
            name: "Clock Check".into(),
            subtitle: String::new(),
            keywords: vec![],
            target: LaunchTarget::Url("https://example.com".into()),
            quicklink: None,
            hotkey: String::new(),
        });
        s.invalidate_snapshot();
    });
    let before = crate::app::now_unix();
    rt.update(|s, tx| {
        if s.visible {
            s.hide(tx);
        }
        s.freeze_clock = false;
        s.now = before.saturating_sub(3600);
        s.run_entry_hotkey("cmd:clock", tx);
    });
    let entry = rt
        .state
        .usage
        .entries
        .get("cmd:clock")
        .expect("usage recorded");
    assert!(
        entry.last_used >= before,
        "stale last_used {} (expected >= {before})",
        entry.last_used
    );
}

#[test]
fn system_status_queries_render_and_refresh_from_the_host() {
    let (mut rt, host) = runtime();
    for (query, expected) in [
        ("battery", "82% · Charging"),
        ("disk", "C: · 211 GB free of 500 GB"),
        ("uptime", "3d 4h 12m"),
        ("local ip", "192.168.1.42"),
    ] {
        rt.update(|s, _| s.set_query_text(query));
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.search.results[0].title, expected, "query {query}");
    }
    rt.update(|s, _| s.set_query_text("disk"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results.len(), 2);
    assert_eq!(
        rt.state.search.results[1].title,
        "D: · 400 GB free of 1000 GB"
    );

    let mut status = crate::system_status::sample();
    status.battery = crate::system_status::Field::Ready(None);
    status.local_ip = crate::system_status::Field::Unavailable("No network adapter".into());
    host.set_system_status(status);
    rt.update(|s, _| s.refresh_system_status());
    rt.update(|s, _| s.set_query_text("not a status query"));
    rt.update(|s, _| s.set_query_text("battery"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].title, "No battery detected");
    rt.update(|s, _| s.set_query_text("not a status query"));
    rt.update(|s, _| s.set_query_text("local ip"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].title, "Local IP unavailable");
}

#[test]
fn settings_ctrl_tab_cycles_sections_and_patch_notes_opens_from_sidebar() {
    let (mut rt, _host) = runtime();
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    assert!(rt.state.settings_ui.window_open);
    assert_eq!(rt.state.settings_ui.tab, crate::model::SettingsTab::General);

    for expected in [
        crate::model::SettingsTab::Appearance,
        crate::model::SettingsTab::Hotkeys,
        crate::model::SettingsTab::Evaluation,
        crate::model::SettingsTab::Applications,
        crate::model::SettingsTab::Files,
        crate::model::SettingsTab::Commands,
        crate::model::SettingsTab::Plugins,
        crate::model::SettingsTab::Guide,
        crate::model::SettingsTab::Aliases,
        crate::model::SettingsTab::Diagnostics,
    ] {
        send(&mut rt, with_mods(Key::Tab, ctrl()));
        assert_eq!(rt.state.settings_ui.tab, expected);
    }
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.settings_ui.tab, crate::model::SettingsTab::General);
    assert_eq!(rt.presented_focus_key(), Some("toggle-startup"));

    // Reverse cycling wraps from General back to Diagnostics.
    let shift_ctrl = Mods {
        ctrl: true,
        cmd: true,
        shift: true,
        ..Mods::NONE
    };
    send(&mut rt, with_mods(Key::Tab, shift_ctrl));
    assert_eq!(
        rt.state.settings_ui.tab,
        crate::model::SettingsTab::Diagnostics
    );
    assert_eq!(rt.presented_focus_key(), Some("settings-open-folder"));

    // Enter on the sidebar What's new action opens the modal and Esc returns focus to it.
    rt.update(|_, tx| tx.focus("settings-patch-notes", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.modal, Modal::PatchNotes);
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert!(rt.state.settings_ui.window_open);
    assert_eq!(rt.presented_focus_key(), Some("settings-patch-notes"));

    // Esc with no modal or form open closes the standalone window and summons the launcher.
    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.settings_ui.window_open);
    assert!(rt.state.visible);
}

#[test]
fn patch_notes_search_builtin_opens_and_closes_from_query() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "patch notes");
    assert_eq!(rt.state.search.results[0].id, "builtin:patch-notes");
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.overlays.modal, Modal::PatchNotes);
    assert_eq!(rt.presented_focus_key(), Some("patch-notes-dialog"));
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn folder_ctrl_tab_and_ctrl_shift_tab_drill_in_and_go_to_parent() {
    let dir = tempfile::tempdir().unwrap();
    let sub = dir.path().join("sub");
    std::fs::create_dir(&sub).unwrap();
    std::fs::write(sub.join("file.txt"), "hello").unwrap();
    let (mut rt, _host) = runtime();
    let before = crate::path_browse::dir_query(dir.path());
    let inside = crate::path_browse::dir_query(&sub);
    rt.update(|s, _| s.set_query_text(&before));
    rt.frame(1.0 / 60.0);
    assert!(matches!(
        rt.state.search.results.first().map(|row| &row.action),
        Some(crate::model::Action::BrowseFolder { .. })
    ));
    // Plain Tab is inert on a highlighted folder; Ctrl+Tab drills in.
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.state.search.scope, Scope::All);
    assert_eq!(rt.state.search.query.text, before);

    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.search.query.text, inside);
    assert!(
        rt.state
            .selected_row()
            .is_some_and(|row| matches!(row.action, crate::model::Action::OpenFile { .. })),
        "drilling in selects a file row, yet Ctrl+Shift+Tab should still go to the parent"
    );
    send(&mut rt, ctrl_shift_tab());
    assert_eq!(rt.state.search.query.text, before);
    let empty = dir.path().join("empty");
    std::fs::create_dir(&empty).unwrap();
    let empty_query = crate::path_browse::dir_query(&empty);
    rt.update(|s, _| s.set_query_text(&empty_query));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.is_path_browsing());
    send(&mut rt, ctrl_shift_tab());
    assert_eq!(rt.state.search.query.text, before);
}

#[test]
fn eval_setting_changes_reconcile_live_cards() {
    let (mut rt, _host) = runtime();
    let parsed_sun = || {
        crate::eval::live::sun::parse_sun(
            "sunrise",
            "Tokyo, JP",
            r#"{"daily":{"sunrise":["2026-12-21T06:47"],"sunset":["2026-12-21T16:31"]}}"#,
            crate::eval::live::sun::SunKind::Sunrise,
        )
        .unwrap()
    };
    rt.update(|s, tx| {
        s.set_query_text("sunrise");
        s.maybe_schedule_live_eval();
        assert!(
            s.eval
                .live
                .as_ref()
                .is_some_and(|e| e.is_loading() && e.module == crate::eval::EvalModule::Sun)
        );
        let generation = s.eval.live_generation;
        s.finish_live_eval(generation, "sunrise".into(), Ok(parsed_sun()), tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].title, "06:47");

    // Disabling sun reconciles immediately, cancels in-flight generations, and drops the card.
    rt.update(|s, tx| {
        let stale_generation = s.eval.live_generation;
        s.toggle_eval_flag("sun");
        assert!(!s.settings.evaluation.enable_sun);
        assert!(s.eval.live.is_none());
        assert!(s.eval.live_intent.is_none());
        s.finish_live_eval(stale_generation, "sunrise".into(), Ok(parsed_sun()), tx);
        assert!(s.eval.live.is_none());
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .search
            .results
            .iter()
            .all(|row| row.title != "06:47")
    );

    // Search rendering also gates a stale live card when its source is disabled.
    rt.update(|s, _| {
        s.eval.live = Some(parsed_sun());
        s.eval.live_intent = None;
        s.invalidate_snapshot();
        s.recompute(false);
    });
    assert!(
        rt.state
            .search
            .results
            .iter()
            .all(|row| row.title != "06:47")
    );

    // Re-enabling schedules a fresh lookup; changing default_location forces another one.
    rt.update(|s, tx| {
        s.toggle_eval_flag("sun");
        assert!(s.settings.evaluation.enable_sun);
        assert!(s.eval.live.as_ref().is_some_and(|e| e.is_loading()));
        let generation = s.eval.live_generation;
        s.finish_live_eval(generation, "sunrise".into(), Ok(parsed_sun()), tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].title, "06:47");
    let before_location_generation = rt.state.eval.live_generation;
    rt.update(|s, _| {
        s.eval.location_draft = rune::TextEdit::new("London");
        s.apply_eval_settings();
        assert_eq!(s.settings.evaluation.default_location, "London");
        assert!(s.eval.live_generation > before_location_generation);
        assert!(s.eval.live.as_ref().is_some_and(|e| e.is_loading()));
    });
}
