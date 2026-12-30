use super::*;

#[test]
fn settings_view_shows_totals_and_hidden_pinned_manager() {
    let (mut rt, _host) = runtime();
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    assert!(rt.state.settings_ui.window_open);
    assert!(!rt.state.visible, "opening Settings hides the launcher");
    assert!(rt.find("settings-window-root").is_some());
    assert!(rt.find("settings-card").is_some());
    assert!(rt.find("settings-sidebar").is_some());
    assert!(rt.find("settings-logo").is_some());
    assert!(rt.find("settings-minimize").is_none());
    assert!(rt.find("settings-maximize").is_none());
    assert!(rt.find("settings-close").is_some());
    assert!(rt.find("settings-tab-general").is_some());
    assert!(rt.find("settings-tab-hotkeys").is_some());
    assert!(rt.find("settings-tab-files").is_some());
    assert!(rt.find("settings-tab-commands").is_some());
    assert!(rt.find("settings-tab-guide").is_some());
    assert!(rt.find("settings-tab-aliases").is_some());
    assert!(rt.find("settings-tab-diagnostics").is_some());
    assert!(rt.find("hotkey-main").is_none());
    assert!(rt.find("toggle-startup").is_some());
    assert!(rt.find("toggle-clipboard").is_some());
    assert!(rt.find("toggle-file-search").is_none());
    assert!(rt.find("settings-reload").is_some());
    tap_key(&mut rt, "settings-tab-hotkeys");
    assert!(rt.find("hotkey-main").is_some());
    assert!(rt.find("hotkey-clipboard").is_some());
    tap_key(&mut rt, "settings-tab-files");
    assert!(rt.find("toggle-file-search").is_some());
    assert!(rt.find("toggle-file-search-entire-system").is_none());
    for root in crate::platform::system_index_roots() {
        assert!(rt.find(&crate::view::file_drive_key(&root)).is_some());
    }
    assert!(rt.find("toggle-file-search-specific-folders").is_some());
    assert!(rt.find("lib-add-root").is_some());
    if !crate::file_index::default_root_entries().is_empty() {
        assert!(rt.find("lib-default-root-0").is_some());
    }
    tap_key(&mut rt, "settings-tab-commands");
    assert!(rt.find("lib-add-cmd").is_some());
    assert!(rt.find("lib-add-root").is_none());
    // Typing in the standalone Settings window never leaks into the hidden launcher query.
    for ch in ["c", "o", "d", "e"] {
        send(&mut rt, key(Key::Text(ch.into())));
    }
    assert!(rt.state.settings_ui.window_open);
    assert!(rt.state.search.query.text.is_empty());
    assert_eq!(rt.state.overlays.subview, None);

    // Closing Settings returns to the tray; the launcher can be summoned and searched normally.
    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.settings_ui.window_open);
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("settings-button").is_some());
    assert!(rt.find("scope-chip").is_none());
    for ch in ["c", "o", "d", "e"] {
        send(&mut rt, key(Key::Text(ch.into())));
    }
    assert_eq!(rt.state.search.results[0].title, "Visual Studio Code");

    rt.update(|s, tx| s.open_subview(SubView::HiddenPinned, tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("hidden-pinned-view").is_some());
    assert!(rt.find("hidden-pinned-back").is_some());
}

#[test]
fn settings_window_switches_tabs_and_persists_placement() {
    let dir = tempfile::tempdir().unwrap();
    let state_path = dir.path().join("state.json");
    let (mut rt, _host) = runtime();
    rt.update(|s, _| s.paths.state = Some(state_path.clone()));
    rt.update(|s, tx| s.open_settings_window(Some(crate::model::SettingsTab::General), tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.settings_ui.window_open);
    assert_eq!(rt.state.settings_ui.tab, crate::model::SettingsTab::General);
    assert_eq!(rt.presented_focus_key(), Some("toggle-startup"));

    rt.update(|s, tx| s.open_settings_window(Some(crate::model::SettingsTab::Hotkeys), tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.settings_ui.window_open);
    assert_eq!(rt.state.settings_ui.tab, crate::model::SettingsTab::Hotkeys);
    assert_eq!(rt.presented_focus_key(), Some("hotkey-main-record"));

    let placement = rune::WindowPlacement {
        position: (120, 140),
        content_position: (120, 140),
        content_size: (1040, 720),
        scale: 1.0,
        maximized: false,
        minimized: false,
        full_screen: false,
        restore: None,
        display: None,
        work_area: None,
    };
    rt.update(|s, _| s.record_settings_window_placement(placement));
    let loaded = crate::prefs::load_file(&state_path).unwrap();
    let saved = loaded.settings_window_placement.expect("placement saved");
    assert_eq!(saved.position, (120, 140));
    assert_eq!(saved.content_size, (1040, 720));
    assert!(saved.outer_size.is_none());
    assert!(!saved.maximized);
}

#[test]
fn settings_window_open_failure_reports_on_launcher() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.visible = false;
        s.settings_ui.window_open = true;
    });
    rt.update(|s, tx| s.settings_window_open_failed("no display", tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.settings_ui.window_open);
    assert!(rt.state.visible);
    assert!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .is_some_and(|notice| notice.text.contains("no display"))
    );
}

#[test]
fn save_as_snippet_opens_library_settings_form() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.set_scope(Scope::Clipboard, tx);
        s.set_query_text("");
        if let Some(index) = s
            .search
            .results
            .iter()
            .position(|row| row.id == "clip-demo-1")
        {
            s.search.selected = index;
        }
        s.refresh_panel_actions();
    });
    rt.frame(1.0 / 60.0);
    let save_index = rt
        .state
        .overlays
        .panel_actions
        .iter()
        .position(|action| *action == PanelAction::SaveAsSnippet)
        .expect("text clip exposes Save as Snippet");
    rt.update(|s, tx| s.activate_panel_index(save_index, tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.settings_ui.window_open);
    assert!(!rt.state.visible);
    assert_eq!(
        rt.state.settings_ui.tab,
        crate::model::SettingsTab::Commands
    );
    assert_eq!(
        rt.state.settings_ui.library.mode,
        crate::app::LibAddMode::Snippet
    );
    assert_eq!(
        rt.state.settings_ui.library.target.text,
        "cargo test --workspace --all-targets"
    );
    assert_eq!(rt.presented_focus_key(), Some("lib-extra"));
}

#[test]
fn save_as_snippet_focuses_settings_when_commands_already_open() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| s.open_settings_window(Some(crate::model::SettingsTab::Commands), tx));
    settle(&mut rt);
    rt.update(|s, tx| {
        s.show(tx);
        s.set_scope(Scope::Clipboard, tx);
        s.set_query_text("");
        if let Some(index) = s
            .search
            .results
            .iter()
            .position(|row| row.id == "clip-demo-1")
        {
            s.search.selected = index;
        }
        s.refresh_panel_actions();
    });
    rt.frame(1.0 / 60.0);
    let save_index = rt
        .state
        .overlays
        .panel_actions
        .iter()
        .position(|action| *action == PanelAction::SaveAsSnippet)
        .expect("text clip exposes Save as Snippet");
    rt.update(|s, tx| s.activate_panel_index(save_index, tx));
    settle(&mut rt);
    assert!(rt.state.settings_ui.window_open);
    assert_eq!(
        rt.state.settings_ui.tab,
        crate::model::SettingsTab::Commands
    );
    assert_eq!(
        rt.state.settings_ui.library.mode,
        crate::app::LibAddMode::Snippet
    );
    assert!(
        rt.state.settings_ui.focus_request.is_none(),
        "the mounted Commands form consumed the focus request without polling"
    );
    assert_eq!(rt.presented_focus_key(), Some("lib-extra"));
}

#[test]
fn launcher_modal_and_save_draft_do_not_leak_into_open_settings() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::General), tx);
        s.open_alias_modal(
            "app:visual-studio-code".into(),
            "Visual Studio Code".into(),
            tx,
        );
    });
    settle(&mut rt);
    assert!(matches!(rt.state.overlays.modal, Modal::SetAlias { .. }));
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert!(
        matches!(rt.state.overlays.modal, Modal::SetAlias { .. }),
        "Settings-owned modal survives the launcher overlay"
    );
    rt.update(|s, _| {
        s.overlays.modal = Modal::KillProcess {
            pid: 1,
            name: "launcher process".into(),
        };
        s.overlays.save_draft = rune::TextEdit::new("C:/tmp/image.png");
        s.overlays.save_error = Some("launcher save error".into());
    });
    rt.update(|s, tx| s.hide(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.overlays.modal,
        Modal::None,
        "launcher-owned modal is cleared instead of rendering in Settings"
    );
    assert!(rt.state.overlays.save_draft.text.is_empty());
    assert!(rt.state.overlays.save_error.is_none());
    assert!(rt.state.settings_ui.window_open);
}

#[test]
fn settings_left_arrow_respects_text_inputs_and_theme_grid() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| s.open_settings_window(Some(crate::model::SettingsTab::Applications), tx));
    settle(&mut rt);
    assert_eq!(rt.presented_focus_key(), Some("applications-search"));
    send(&mut rt, key(Key::Left));
    assert_eq!(
        rt.presented_focus_key(),
        Some("applications-search"),
        "Left belongs to the Applications text input"
    );

    rt.update(|s, tx| s.open_settings_window(Some(crate::model::SettingsTab::Appearance), tx));
    settle(&mut rt);
    assert_eq!(rt.presented_focus_key(), Some("appearance-theme-warm"));
    send(&mut rt, key(Key::Left));
    assert_ne!(
        rt.presented_focus_key(),
        Some("settings-tab-appearance"),
        "Left stays in the theme grid instead of jumping to the sidebar"
    );

    rt.update(|s, tx| s.open_settings_window(Some(crate::model::SettingsTab::General), tx));
    settle(&mut rt);
    assert_eq!(rt.presented_focus_key(), Some("toggle-startup"));
    send(&mut rt, key(Key::Left));
    assert_eq!(rt.presented_focus_key(), Some("settings-tab-general"));
}

#[test]
fn settings_applications_lists_filters_requests_icons_and_toggles_enabled() {
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.local.set_alias("app:visual-studio-code", "vsc");
        s.local.hidden.push("app:spotify".into());
    });
    rt.update(|s, tx| s.open_settings_window(Some(crate::model::SettingsTab::Applications), tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.settings_ui.tab,
        crate::model::SettingsTab::Applications
    );
    assert_eq!(rt.presented_focus_key(), Some("applications-search"));
    assert!(rt.find("settings-tab-applications").is_some());
    assert!(rt.find("applications-row-app-visual-studio-code").is_some());
    assert!(rt.find("applications-row-app-spotify").is_some());
    assert!(rt.find("applications-enable-app-spotify").is_some());
    let icon_key = host
        .icon_requests()
        .iter()
        .find(|request| request.key == "app:visual-studio-code")
        .map(|request| request.key.clone())
        .expect("Applications requests icons for visible app rows");
    rt.update(|s, _| {
        s.finish_icon_batch(vec![(
            icon_key.clone(),
            rune::Pixels::from_rgba(1, 1, vec![0, 128, 255, 255]),
        )]);
    });
    assert!(
        rt.state.catalog.icons.contains_key(&icon_key),
        "icon batches are cached while the Settings window is open even with the launcher hidden"
    );

    paste(&mut rt, "vsc");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.settings_ui.applications_filter.text, "vsc");
    assert!(rt.find("applications-row-app-visual-studio-code").is_some());
    assert!(rt.find("applications-row-app-microsoft-edge").is_none());

    rt.update(|s, _| {
        s.settings_ui.applications_filter = rune::TextEdit::new("");
        s.applications_filter_changed();
    });
    rt.frame(1.0 / 60.0);
    tap_key(&mut rt, "applications-enable-app-spotify");
    assert!(!rt.state.local.is_hidden("app:spotify"));
    assert!(rt.find("applications-row-app-spotify").is_some());
    tap_key(&mut rt, "applications-enable-app-spotify");
    assert!(rt.state.local.is_hidden("app:spotify"));
    assert!(rt.find("applications-row-app-spotify").is_some());
}

#[test]
fn every_settings_pane_scrolls_with_virtualized_content() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        for i in 0..20 {
            s.catalog.data.commands.push(CommandEntry {
                id: format!("cmd:virtual-{i}"),
                name: format!("Virtual Command {i}"),
                subtitle: "Virtual command for settings scroll coverage".into(),
                keywords: Vec::new(),
                target: LaunchTarget::Url(format!("https://example.com/{i}")),
                quicklink: None,
                hotkey: String::new(),
            });
            s.local
                .set_alias(&format!("cmd:virtual-{i}"), &format!("vc{i}"));
            s.local.pinned.push(format!("app:orphan-{i}"));
            s.config_issues
                .push(format!("Virtual diagnostic issue {i}"));
        }
        s.invalidate_snapshot();
    });
    for tab in crate::model::SettingsTab::ALL {
        rt.update(|s, tx| s.open_settings_window(Some(tab), tx));
        settle(&mut rt);
        let max = rt.state.scroll.settings.max();
        if max <= 0.0 {
            assert_eq!(rt.state.scroll.settings.offset(), 0.0);
            continue;
        }
        let before = rt.state.scroll.settings.offset();
        for _ in 0..8 {
            rt.wheel(480.0, 320.0, -240.0);
            rt.frame(1.0 / 60.0);
        }
        settle(&mut rt);
        assert!(
            rt.state.scroll.settings.offset() > before,
            "{tab:?} should move when scrolled with the wheel (max {max})"
        );
    }
    // Guide rows are virtualized too, so scrolling remounts the window rather than carrying
    // the entire reference sheet through every frame.
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Guide), tx);
    });
    settle(&mut rt);
    let guide_before = rt.state.scroll.settings.offset();
    for _ in 0..10 {
        rt.wheel(780.0, 300.0, -240.0);
        rt.frame(1.0 / 60.0);
    }
    settle(&mut rt);
    assert!(rt.state.scroll.settings.offset() > guide_before);
}

#[test]
fn settings_sidebar_scrolls_navigation_and_keeps_bottom_hint_visible() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| s.open_settings_window(Some(crate::model::SettingsTab::General), tx));
    settle(&mut rt);
    assert!(rt.find("settings-sidebar-nav-scroll").is_some());
    let hint = rt
        .presented("settings-sidebar-hint")
        .expect("sidebar hint laid out")
        .0;
    let sidebar_bottom = hint[1] + hint[3];
    let diagnostics_before = rt
        .presented("settings-tab-diagnostics")
        .expect("diagnostics nav item laid out")
        .0;
    for _ in 0..8 {
        rt.wheel(120.0, 300.0, -240.0);
        rt.frame(1.0 / 60.0);
    }
    settle(&mut rt);
    let diagnostics_after = rt
        .presented("settings-tab-diagnostics")
        .expect("diagnostics nav item laid out after scrolling")
        .0;
    assert!(
        diagnostics_after[1] < diagnostics_before[1] - 1.0,
        "sidebar navigation scrolls with the wheel ({diagnostics_before:?} -> {diagnostics_after:?})"
    );
    assert!(
        diagnostics_after[1] + diagnostics_after[3] <= sidebar_bottom,
        "scrolled Diagnostics item stays above the fixed sidebar hint"
    );
    let hint_after = rt
        .presented("settings-sidebar-hint")
        .expect("sidebar hint remains laid out")
        .0;
    assert_eq!(hint_after, hint, "sidebar hint stays fixed at the bottom");
}

#[test]
fn main_page_app_icon_requests_use_result_row_ids() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "code");
    let row_id = rt.state.search.results[0].id.clone();
    assert_eq!(row_id, "app:visual-studio-code");
    let request = host
        .icon_requests()
        .into_iter()
        .find(|request| request.key == row_id)
        .expect("main-page app icon requests use the result row id the view looks up");
    rt.update(|s, _| {
        s.finish_icon_batch(vec![(
            request.key.clone(),
            rune::Pixels::from_rgba(1, 1, vec![255, 128, 0, 255]),
        )]);
    });
    assert!(rt.state.catalog.icons.contains_key(&row_id));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].id, row_id);
}

#[test]
fn settings_applications_virtualizes_long_install_lists() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        let base = s.catalog.data.apps[0].clone();
        s.catalog.data.apps = (0..300)
            .map(|i| {
                let mut app = base.clone();
                app.id = format!("app:virtual-{i:03}");
                app.name = format!("Virtual App {i:03}");
                app.path = std::path::PathBuf::from(format!("C:/Apps/Virtual App {i:03}.lnk"));
                app.icon_key = Some(app.path.to_string_lossy().into_owned());
                app
            })
            .collect();
        s.catalog.data.apps_loaded = true;
    });
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Applications), tx);
    });
    settle(&mut rt);
    let before_keys: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|element| {
            !element.exiting
                && element
                    .key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("applications-row-app-virtual-"))
        })
        .filter_map(|element| element.key)
        .collect();
    assert!(!before_keys.is_empty(), "Applications mounts visible rows");
    assert!(
        before_keys.len() < 300,
        "Applications must virtualize long lists instead of mounting all 300 rows (mounted {})",
        before_keys.len()
    );
    assert!(
        rt.state.scroll.settings.max() > 0.0,
        "Applications scroll content is taller than its viewport"
    );
    let before_offset = rt.state.scroll.settings.offset();
    for _ in 0..20 {
        rt.wheel(600.0, 360.0, -300.0);
        rt.frame(1.0 / 60.0);
    }
    settle(&mut rt);
    assert!(
        rt.state.scroll.settings.offset() > before_offset,
        "Applications scroll viewport moves with the wheel"
    );
    let later_rows_mounted = rt.elements().into_iter().any(|element| {
        element.key.as_deref().is_some_and(|key| {
            key.starts_with("applications-row-app-virtual-")
                && !before_keys.iter().any(|old| old == key)
        })
    });
    assert!(
        later_rows_mounted,
        "scrolled Applications rows mount lazily"
    );
}

#[test]
fn settings_applications_preserve_cached_icons_and_retry_missed_icons() {
    let (mut rt, host) = runtime();
    let icon_key = "app:visual-studio-code".to_owned();
    let edge_key = rt
        .state
        .catalog
        .data
        .apps
        .iter()
        .map(|app| app.id.clone())
        .find(|id| {
            id != &icon_key
                && !host
                    .icon_requests()
                    .iter()
                    .any(|request| &request.key == id)
        })
        .expect("an app icon not already requested by the initial launcher rows");
    rt.update(|s, _| {
        s.finish_icon_batch(vec![(
            icon_key.clone(),
            rune::Pixels::from_rgba(1, 1, vec![0, 128, 255, 255]),
        )]);
    });
    assert!(rt.state.catalog.icons.contains_key(&icon_key));

    let before_open = host.icon_requests().len();
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Applications), tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state.catalog.icons.contains_key(&icon_key),
        "icons decoded by the launcher survive opening Settings"
    );
    let opened = host.icon_requests();
    assert!(
        !opened[before_open..]
            .iter()
            .any(|request| request.key == icon_key),
        "cached launcher icons are not requested again"
    );
    assert!(
        opened[before_open..]
            .iter()
            .any(|request| request.key == edge_key),
        "other visible applications still request icons"
    );

    // A failed extraction clears pending and is retried when Applications is entered again;
    // before this fix its key stayed pending forever and the row remained on the letter tile.
    rt.update(|s, _| s.finish_icon_misses(vec![edge_key.clone()]));
    let after_miss = host.icon_requests().len();
    rt.update(|s, _| s.set_settings_tab(crate::model::SettingsTab::General));
    rt.update(|s, _| {
        s.set_settings_tab(crate::model::SettingsTab::Applications);
    });
    assert!(
        host.icon_requests()[after_miss..]
            .iter()
            .any(|request| request.key == edge_key)
    );
}

#[test]
fn settings_applications_alias_hotkey_and_launch_work() {
    let (mut rt, host) = runtime();
    rt.update(|s, tx| s.open_settings_window(Some(crate::model::SettingsTab::Applications), tx));
    rt.frame(1.0 / 60.0);

    let alias_key = crate::model::application_control_key("alias", "app:visual-studio-code");
    // The taller Applications rows put the alphabetical last real app below the bottom edge of
    // the smaller headless runtime viewport; scroll it into view before pointer activation.
    rt.update(|_, tx| tx.scroll_to_instant("settings-scroll", 0.0, 220.0));
    rt.frame(1.0 / 60.0);
    tap_key(&mut rt, &alias_key);
    assert!(matches!(rt.state.overlays.modal, Modal::SetAlias { .. }));
    paste(&mut rt, "vsc");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert_eq!(
        rt.state.local.alias_for("app:visual-studio-code"),
        Some("vsc")
    );
    assert_eq!(rt.presented_focus_key(), Some(alias_key.as_str()));
    assert!(
        rt.find("applications-alias-app-visual-studio-code")
            .is_some()
    );

    // Cancelling the alias modal returns focus to the Applications alias button.
    tap_key(&mut rt, &alias_key);
    assert!(matches!(rt.state.overlays.modal, Modal::SetAlias { .. }));
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert_eq!(
        rt.state.local.alias_for("app:visual-studio-code"),
        Some("vsc")
    );
    assert_eq!(rt.presented_focus_key(), Some(alias_key.as_str()));

    let record_key = format!(
        "{}-record",
        crate::model::entry_hotkey_key("app:visual-studio-code")
    );
    rt.update(|_, tx| tx.focus(&record_key, true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        rt.state.hotkeys.recording,
        Some(crate::model::HotkeyTarget::Entry(
            "app:visual-studio-code".into()
        ))
    );
    send(
        &mut rt,
        with_mods(
            Key::Text("v".into()),
            Mods {
                ctrl: true,
                cmd: true,
                shift: true,
                ..Mods::NONE
            },
        ),
    );
    assert_eq!(
        rt.state.local.app_hotkeys.get("app:visual-studio-code"),
        Some(&"ctrl+shift+v".to_owned())
    );
    assert!(host.hotkey_updates().iter().any(|(target, chord)| {
        *target == crate::model::HotkeyTarget::Entry("app:visual-studio-code".into())
            && chord == "ctrl+shift+v"
    }));
    assert_eq!(rt.presented_focus_key(), Some(record_key.as_str()));

    let clear_key = format!(
        "{}-clear",
        crate::model::entry_hotkey_key("app:visual-studio-code")
    );
    rt.update(|_, tx| tx.focus(&clear_key, true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert!(
        !rt.state
            .local
            .app_hotkeys
            .contains_key("app:visual-studio-code")
    );
    assert_eq!(
        host.hotkey_updates().last(),
        Some(&(
            crate::model::HotkeyTarget::Entry("app:visual-studio-code".into()),
            String::new()
        ))
    );

    // App hotkeys are registered and launch the app, and appear in the Hotkeys section too.
    rt.update(|s, _| {
        s.local
            .app_hotkeys
            .insert("app:visual-studio-code".into(), "ctrl+shift+v".into());
        s.hotkeys.ready = true;
        s.sync_entry_hotkeys();
    });
    assert!(host.hotkey_updates().iter().any(|(target, chord)| {
        *target == crate::model::HotkeyTarget::Entry("app:visual-studio-code".into())
            && chord == "ctrl+shift+v"
    }));
    rt.update(|s, tx| {
        s.show(tx);
        s.set_query_text("");
        s.run_entry_hotkey("app:visual-studio-code", tx);
    });
    assert!(host.launches().iter().any(|target| match target {
        LaunchTarget::Shortcut(path) => path.to_string_lossy().ends_with("Visual Studio Code.lnk"),
        _ => false,
    }));
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Hotkeys), tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.find("hotkeys-tools-card").is_some());
    rt.update(|_, tx| tx.scroll_to_instant("settings-scroll", 0.0, 9999.0));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("hotkeys-apps-card").is_some());
    assert!(rt.find("hotkey-entry-app-visual-studio-code").is_some());

    // A chord already assigned to another app is rejected.
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Applications), tx);
    });
    rt.frame(1.0 / 60.0);
    let edge_record = format!(
        "{}-record",
        crate::model::entry_hotkey_key("app:microsoft-edge")
    );
    rt.update(|_, tx| tx.focus(&edge_record, true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    send(
        &mut rt,
        with_mods(
            Key::Text("v".into()),
            Mods {
                ctrl: true,
                cmd: true,
                shift: true,
                ..Mods::NONE
            },
        ),
    );
    assert!(
        rt.state
            .settings_ui
            .notice
            .as_ref()
            .is_some_and(|notice| notice.text.contains("Already bound to Visual Studio Code"))
    );
    assert!(
        !rt.state
            .local
            .app_hotkeys
            .contains_key("app:microsoft-edge")
    );
}

#[test]
fn closing_settings_summons_launcher_or_focuses_existing_overlay() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| s.open_settings_window(None, tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.visible);
    tap_key(&mut rt, "settings-close");
    assert!(!rt.state.settings_ui.window_open);
    assert!(rt.state.visible);
    assert_eq!(rt.presented_focus_key(), Some("query"));

    // Native window close while hidden also summons the launcher.
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| s.open_settings_window(None, tx));
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| s.settings_window_closed_callback(tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.settings_ui.window_open);
    assert!(rt.state.visible);

    // If the launcher is already visible behind Settings, closing keeps its query.
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| s.open_settings_window(None, tx));
    rt.update(|s, tx| {
        s.show(tx);
        s.set_query_text("cargo");
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    rt.update(|s, tx| s.settings_window_closed_callback(tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.settings_ui.window_open);
    assert!(rt.state.visible);
    assert_eq!(rt.state.search.query.text, "cargo");

    // Quitting/relaunching suppresses the return-to-launcher behavior.
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.open_settings_window(None, tx);
        s.settings_ui.suppress_launcher_return = true;
    });
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| s.settings_window_closed_callback(tx));
    assert!(!rt.state.settings_ui.window_open);
    assert!(!rt.state.visible);

    // Opening Settings again clears the one-shot quit/relaunch suppression.
    rt.update(|s, tx| s.open_settings_window(None, tx));
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| s.settings_window_closed_callback(tx));
    assert!(rt.state.visible);
}

#[test]
fn launcher_hide_preserves_open_settings_drafts_and_modals() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Commands), tx);
        s.set_lib_mode(crate::app::LibAddMode::Command, tx);
        s.settings_ui.library.name = rune::TextEdit::new("My command");
        s.settings_ui.library.target = rune::TextEdit::new("https://example.com");
        s.open_alias_modal("app:visual-studio-code".into(), "VS Code".into(), tx);
        s.start_recording_hotkey(crate::model::HotkeyTarget::Clipboard, tx);
        s.settings_ui.notice = Some(crate::model::Notice::info("Settings notice"));
    });
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.settings_ui.library.name.text, "My command");
    assert!(
        matches!(rt.state.overlays.modal, Modal::SetAlias { .. }),
        "settings modal survives summoning the launcher"
    );
    assert_eq!(
        rt.state.hotkeys.recording,
        Some(crate::model::HotkeyTarget::Clipboard)
    );
    assert!(
        rt.state
            .settings_ui
            .notice
            .as_ref()
            .is_some_and(|notice| notice.text == "Settings notice")
    );

    rt.update(|s, tx| s.hide(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.settings_ui.library.name.text, "My command");
    assert!(rt.state.settings_ui.window_open);

    rt.update(|s, tx| s.settings_window_closed_callback(tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.settings_ui.window_open);
    assert!(rt.state.settings_ui.library.mode == crate::app::LibAddMode::None);
    assert!(rt.state.hotkeys.recording.is_none());
    assert!(rt.state.overlays.modal == Modal::None);
}

#[test]
fn launcher_notice_does_not_leak_into_open_settings() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Applications), tx);
        s.settings_ui.notice = Some(crate::model::Notice::success("Settings saved"));
    });
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state.overlays.notice.is_none(),
        "preserved Settings notice is not shown in the launcher"
    );
    rt.update(|s, _| s.overlays.notice = Some(crate::model::Notice::info("Launcher copied")));
    assert_eq!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Launcher copied")
    );
    assert_eq!(
        rt.state
            .settings_ui
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Settings saved"),
        "launcher notice does not overwrite the Settings notice"
    );
    rt.update(|s, _tx| {
        s.settings_ui.notice = Some(crate::model::Notice::error("Settings write failed"));
    });
    assert_eq!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Launcher copied"),
        "Settings notice does not overwrite the launcher notice"
    );
    rt.update(|s, tx| s.hide(tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.overlays.notice.is_none());
    assert_eq!(
        rt.state
            .settings_ui
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Settings write failed")
    );
}

#[test]
fn app_uninstall_refreshes_cached_applications_rows() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| s.open_settings_window(Some(crate::model::SettingsTab::Applications), tx));
    settle(&mut rt);
    let path = rt.state.catalog.data.apps[0].path.clone();
    let app_id = rt.state.catalog.data.apps[0].id.clone();
    rt.update(|s, tx| s.finish_classic_uninstall("Visual Studio Code".into(), path, tx));
    settle(&mut rt);
    assert_eq!(
        rt.state.applications_visible_indices().len(),
        rt.state.catalog.data.apps.len(),
        "cached application indices stay aligned after uninstall"
    );
    assert!(
        rt.state
            .applications_visible_indices()
            .iter()
            .all(|&index| index < rt.state.catalog.data.apps.len())
    );
    assert!(
        !rt.state
            .catalog
            .data
            .apps
            .iter()
            .any(|app| app.id == app_id)
    );
    assert!(
        rt.state
            .applications_visible_indices()
            .iter()
            .all(|&index| rt.state.catalog.data.apps[index].id != app_id)
    );
}

#[test]
fn incomplete_app_scans_do_not_prune_saved_app_hotkeys() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.local
            .app_hotkeys
            .insert("app:visual-studio-code".into(), "ctrl+shift+v".into());
    });
    rt.update(|s, _| s.finish_app_scan(Vec::new(), vec!["scan failed".into()]));
    assert!(
        rt.state
            .local
            .app_hotkeys
            .contains_key("app:visual-studio-code")
    );
    rt.update(|s, _| {
        s.finish_app_scan(fixtures::demo_catalog().apps, vec!["partial".into()]);
    });
    assert!(
        rt.state
            .local
            .app_hotkeys
            .contains_key("app:visual-studio-code")
    );
}

#[test]
fn privileged_routes_still_unreadable_after_elevation_are_not_retried() {
    let (mut rt, _host) = runtime();
    let route = std::env::temp_dir().join("runecall-protected-route");
    rt.update(|s, _| {
        s.settings.file_search_index_drives = true;
        s.start_file_index();
    });
    rt.frame(1.0 / 60.0);
    let generation = rt.state.files.index.generation;
    rt.update(|s, _| {
        s.finish_file_index_for(generation, Vec::new(), Vec::new(), vec![route.clone()]);
    });
    rt.frame(1.0 / 60.0);
    rt.update(|s, _| s.start_privileged_file_scan());
    rt.frame(1.0 / 60.0);
    rt.update(|s, _| {
        s.finish_privileged_file_scan_for(generation, Vec::new(), Vec::new(), vec![route.clone()]);
    });
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.files.index.privileged_loading);
    assert!(
        rt.state.files.index.privileged_routes.is_empty(),
        "permanently unreadable routes should not loop UAC prompts"
    );
}

#[test]
fn privileged_scan_preserves_routes_outside_submitted_roots() {
    let root_dir = tempfile::tempdir().unwrap();
    let other_dir = tempfile::tempdir().unwrap();
    let submitted = root_dir.path().join("secret");
    let outside = other_dir.path().join("secret");
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.settings.file_search_specific_folders = true;
        s.settings.file_search_disabled_drives = crate::platform::system_index_roots()
            .into_iter()
            .map(|root| root.to_string_lossy().into_owned())
            .collect();
        s.settings.file_search_roots = vec![root_dir.path().to_string_lossy().into_owned()];
        s.start_file_index();
    });
    rt.frame(1.0 / 60.0);
    let generation = rt.state.files.index.generation;
    rt.update(|s, _| {
        s.finish_file_index_for(
            generation,
            Vec::new(),
            Vec::new(),
            vec![submitted.clone(), outside.clone()],
        );
    });
    rt.frame(1.0 / 60.0);
    rt.update(|s, _| s.start_privileged_file_scan());
    rt.frame(1.0 / 60.0);
    rt.update(|s, _| {
        s.finish_privileged_file_scan_for(
            generation,
            Vec::new(),
            Vec::new(),
            vec![submitted.clone()],
        );
    });
    rt.frame(1.0 / 60.0);
    assert!(
        !rt.state
            .files
            .index
            .privileged_routes
            .iter()
            .any(|route| crate::file_index::same_root(route, &submitted)),
        "submitted route that remained unreadable is dropped"
    );
    assert!(
        rt.state
            .files
            .index
            .privileged_routes
            .iter()
            .any(|route| crate::file_index::same_root(route, &outside)),
        "skipped route outside the submitted roots is preserved"
    );
}

#[test]
fn finish_app_scan_registers_persisted_app_hotkeys() {
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.local
            .app_hotkeys
            .insert("app:visual-studio-code".into(), "ctrl+shift+v".into());
        s.local
            .app_hotkeys
            .insert("app:removed-app".into(), "ctrl+shift+r".into());
        s.hotkeys.ready = true;
    });
    rt.update(|s, _| {
        s.finish_app_scan(fixtures::demo_catalog().apps, Vec::new());
    });
    assert!(host.hotkey_updates().iter().any(|(target, chord)| {
        *target == crate::model::HotkeyTarget::Entry("app:visual-studio-code".into())
            && chord == "ctrl+shift+v"
    }));
    assert!(
        rt.state.local.app_hotkeys.contains_key("app:removed-app"),
        "one temporarily missing app keeps its hotkey for a grace scan"
    );
    rt.update(|s, _| {
        s.finish_app_scan(fixtures::demo_catalog().apps, Vec::new());
    });
    assert!(
        !rt.state.local.app_hotkeys.contains_key("app:removed-app"),
        "app scans prune hotkeys after two consecutive missing scans"
    );
}

#[test]
fn settings_clear_clipboard_modal_survives_launcher_overlay() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::General), tx);
        s.open_clear_modal(tx);
    });
    settle(&mut rt);
    assert_eq!(rt.state.overlays.modal, Modal::ClearClipboard);
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.overlays.modal,
        Modal::ClearClipboard,
        "Settings-owned clear modal survives the launcher overlay"
    );
    rt.update(|s, tx| s.hide(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.overlays.modal, Modal::ClearClipboard);
}

#[test]
fn alt_s_is_not_a_settings_shortcut_and_ctrl_comma_still_works() {
    let (mut rt, _host) = runtime();
    send(&mut rt, with_mods(Key::Text("s".into()), Mods::ALT));
    assert!(!rt.state.settings_ui.window_open);
    send(&mut rt, with_mods(Key::Command('s'), Mods::ALT));
    assert!(!rt.state.settings_ui.window_open);

    rt.update(|s, _| s.overlays.subview = Some(SubView::HiddenPinned));
    send(&mut rt, with_mods(Key::Text("s".into()), Mods::ALT));
    assert!(!rt.state.settings_ui.window_open);
    // Ctrl+, still opens Settings while a subview is active.
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    assert!(rt.state.settings_ui.window_open);

    rt.update(|s, tx| {
        s.close_settings_window(tx);
        s.overlays.subview = None;
        s.show(tx);
        let _ = s.open_panel(tx);
    });
    assert!(rt.state.overlays.panel_open);
    send(&mut rt, with_mods(Key::Text("s".into()), Mods::ALT));
    assert!(!rt.state.settings_ui.window_open);
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    assert!(rt.state.settings_ui.window_open);
    // Opening Settings from the panel closes the panel and hides the launcher.
    assert!(!rt.state.overlays.panel_open);
    assert!(!rt.state.visible);

    rt.update(|s, tx| {
        s.close_settings_window(tx);
        s.show(tx);
        s.overlays.panel_open = false;
        s.overlays.subview = None;
        s.overlays.modal = Modal::None;
    });
    rt.update(|s, tx| {
        let handled =
            crate::app::handle_app_key(s, &with_mods(Key::Text("s".into()), Mods::ALT), tx);
        assert!(!handled);
        assert!(!s.settings_ui.window_open);
    });
    rt.update(|s, tx| {
        let handled = crate::app::handle_app_key(s, &with_mods(Key::Command(','), ctrl()), tx);
        assert!(handled);
        assert!(s.settings_ui.window_open);
    });
}
