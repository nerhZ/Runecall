use super::*;

#[test]
fn settings_records_and_clears_hotkeys_live() {
    let (mut rt, host) = runtime();
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    assert!(rt.state.settings_ui.window_open);

    rt.update(|s, tx| s.start_recording_hotkey(crate::model::HotkeyTarget::Clipboard, tx));
    assert_eq!(
        rt.state.hotkeys.recording,
        Some(crate::model::HotkeyTarget::Clipboard)
    );
    // Esc cancels recording without closing Settings.
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.hotkeys.recording, None);
    assert!(rt.state.settings_ui.window_open);

    // Record Ctrl+Shift+V for Clipboard History.
    rt.update(|s, tx| s.start_recording_hotkey(crate::model::HotkeyTarget::Clipboard, tx));
    send(
        &mut rt,
        with_mods(
            Key::Text("v".into()),
            Mods {
                ctrl: true,
                shift: true,
                ..Mods::default()
            },
        ),
    );
    assert_eq!(rt.state.hotkeys.recording, None);
    assert_eq!(rt.state.settings.clipboard_hotkey, "ctrl+shift+v");
    assert_eq!(
        host.hotkey_updates(),
        vec![(crate::model::HotkeyTarget::Clipboard, "ctrl+shift+v".into())]
    );

    rt.update(|s, tx| s.clear_clipboard_hotkey(tx));
    assert!(rt.state.settings.clipboard_hotkey.is_empty());
    assert_eq!(
        host.hotkey_updates().last(),
        Some(&(crate::model::HotkeyTarget::Clipboard, String::new()))
    );
}

#[test]
fn settings_records_super_and_does_not_confuse_ctrl_with_super() {
    let (mut rt, host) = runtime();
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    assert!(rt.state.settings_ui.window_open);

    // Super + Space (Mods::logo) records super+space.
    rt.update(|s, tx| s.start_recording_hotkey(crate::model::HotkeyTarget::Main, tx));
    send(
        &mut rt,
        with_mods(
            Key::Text(" ".into()),
            Mods {
                logo: true,
                ..Mods::default()
            },
        ),
    );
    assert_eq!(rt.state.settings.hotkey, "super+space");
    assert_eq!(
        host.hotkey_updates().last(),
        Some(&(crate::model::HotkeyTarget::Main, "super+space".into()))
    );

    // Shift + Super + Space delivered as Key::Command(' ') records shift+super+space.
    rt.update(|s, tx| s.start_recording_hotkey(crate::model::HotkeyTarget::Main, tx));
    send(
        &mut rt,
        with_mods(
            Key::Command(' '),
            Mods {
                shift: true,
                logo: true,
                ..Mods::default()
            },
        ),
    );
    assert_eq!(rt.state.settings.hotkey, "shift+super+space");

    // On Linux/Windows, Rune sets Mods::cmd alongside Mods::ctrl; it must record ctrl+shift+v, not super.
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    {
        rt.update(|s, tx| s.start_recording_hotkey(crate::model::HotkeyTarget::Clipboard, tx));
        send(
            &mut rt,
            with_mods(
                Key::Text("v".into()),
                Mods {
                    ctrl: true,
                    cmd: true,
                    shift: true,
                    ..Mods::default()
                },
            ),
        );
        assert_eq!(rt.state.settings.clipboard_hotkey, "ctrl+shift+v");
    }
}

#[test]
fn settings_keyboard_navigation_toggles_and_tabs() {
    let (mut rt, host) = runtime();
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    assert!(rt.state.settings_ui.window_open);
    assert_eq!(rt.presented_focus_key(), Some("toggle-startup"));

    // Enter toggles the first Settings control and keeps focus on the row.
    let before = host.startup_enabled().unwrap();
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.startup_enabled().unwrap(), !before);
    assert_eq!(rt.presented_focus_key(), Some("toggle-startup"));
    send(&mut rt, key(Key::Text(" ".into())));
    assert_eq!(host.startup_enabled().unwrap(), before);
    assert_eq!(rt.presented_focus_key(), Some("toggle-startup"));

    // Arrow Down moves to the next toggle and Enter toggles it without leaving Settings.
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.presented_focus_key(), Some("toggle-clipboard"));
    let paused = rt.state.clipboard.paused;
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.clipboard.paused, !paused);
    assert_eq!(rt.presented_focus_key(), Some("toggle-clipboard"));
    assert!(rt.state.settings_ui.window_open);

    // Reload keeps focus on its button instead of jumping back to the query.
    rt.update(|_, tx| tx.focus("settings-reload", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.settings_ui.window_open);
    assert_eq!(rt.presented_focus_key(), Some("settings-reload"));

    // Ctrl+Tab cycles tabs and focuses the first control in the new tab.
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(
        rt.state.settings_ui.tab,
        crate::model::SettingsTab::Appearance
    );
    assert_eq!(rt.presented_focus_key(), Some("appearance-theme-warm"));
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.settings_ui.tab, crate::model::SettingsTab::Hotkeys);
    assert_eq!(rt.presented_focus_key(), Some("hotkey-main-record"));
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(
        rt.state.settings_ui.tab,
        crate::model::SettingsTab::Evaluation
    );
    assert_eq!(rt.presented_focus_key(), Some("eval-opt-highlight"));
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(
        rt.state.settings_ui.tab,
        crate::model::SettingsTab::Applications
    );
    assert_eq!(rt.presented_focus_key(), Some("applications-search"));
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.settings_ui.tab, crate::model::SettingsTab::Files);
    assert_eq!(rt.presented_focus_key(), Some("toggle-file-search"));
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(
        rt.state.settings_ui.tab,
        crate::model::SettingsTab::Commands
    );
    assert_eq!(rt.presented_focus_key(), Some("lib-add-cmd"));
    let shift_ctrl_reverse = Mods {
        ctrl: true,
        cmd: true,
        shift: true,
        ..Mods::NONE
    };
    send(&mut rt, with_mods(Key::Tab, shift_ctrl_reverse));
    assert_eq!(rt.state.settings_ui.tab, crate::model::SettingsTab::Files);
    assert_eq!(rt.presented_focus_key(), Some("toggle-file-search"));
    send(&mut rt, with_mods(Key::Tab, shift_ctrl_reverse));
    assert_eq!(
        rt.state.settings_ui.tab,
        crate::model::SettingsTab::Applications
    );
    assert_eq!(rt.presented_focus_key(), Some("applications-search"));

    // Sidebar Up/Down move between sections and keep focus in the sidebar; Right enters the
    // active section body.
    rt.update(|_, tx| tx.focus("settings-tab-eval", true));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("settings-tab-eval"));
    send(&mut rt, key(Key::Up));
    assert_eq!(rt.state.settings_ui.tab, crate::model::SettingsTab::Hotkeys);
    assert_eq!(rt.presented_focus_key(), Some("settings-tab-hotkeys"));
    rt.update(|_, tx| tx.focus("settings-tab-eval", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Down));
    assert_eq!(
        rt.state.settings_ui.tab,
        crate::model::SettingsTab::Applications
    );
    assert_eq!(rt.presented_focus_key(), Some("settings-tab-applications"));
    send(&mut rt, key(Key::Right));
    assert_eq!(rt.presented_focus_key(), Some("applications-search"));
}

#[test]
fn settings_arrows_stay_in_the_active_tab_body() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| s.open_guide(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.settings_ui.tab, crate::model::SettingsTab::Guide);
    assert_eq!(rt.presented_focus_key(), Some("guide-alias-cb"));
    assert!(rt.find("guide-keyboard-card").is_some());

    let assert_in_guide_body = |rt: &Runtime<AppState>| {
        let focus = rt.presented_focus_key();
        assert_eq!(rt.state.settings_ui.tab, crate::model::SettingsTab::Guide);
        assert!(
            focus.is_some_and(|key| {
                !key.starts_with("settings-tab-")
                    && !matches!(key, "settings-patch-notes" | "settings-back")
            }),
            "arrow navigation left the Guide body for {focus:?}"
        );
    };

    // Going down and back up through the guide must not reach the tab strip or header actions.
    for _ in 0..80 {
        send(&mut rt, key(Key::Down));
        assert_in_guide_body(&rt);
    }
    rt.update(|_, tx| tx.focus("guide-example-15", true));
    for _ in 0..80 {
        send(&mut rt, key(Key::Up));
        assert_in_guide_body(&rt);
    }
    rt.update(|_, tx| tx.focus("guide-alias-cb", true));
    rt.frame(1.0 / 60.0);
    for _ in 0..4 {
        send(&mut rt, key(Key::Up));
        assert_in_guide_body(&rt);
        assert!(matches!(
            rt.presented_focus_key(),
            Some("guide-alias-cb" | "guide-open-hotkeys" | "guide-replay-onboarding")
        ));
    }
}

#[test]
fn settings_eval_fields_and_library_forms_work_from_keyboard() {
    let dir = tempfile::tempdir().unwrap();
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.paths.commands = Some(dir.path().join("commands.toml"));
    });
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(
        rt.state.settings_ui.tab,
        crate::model::SettingsTab::Evaluation
    );
    assert_eq!(rt.presented_focus_key(), Some("eval-opt-highlight"));

    let mut reached_field = false;
    for _ in 0..12 {
        send(&mut rt, key(Key::Tab));
        if rt.presented_focus_key() == Some("eval-rem-base") {
            reached_field = true;
            break;
        }
    }
    assert!(
        reached_field,
        "Tab should reach eval-rem-base, got {:?}",
        rt.presented_focus_key()
    );
    rt.update(|s, _| {
        let focused = s.eval.rem_base_draft.focused;
        s.eval.rem_base_draft = rune::TextEdit::new("20");
        s.eval.rem_base_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.settings.evaluation.rem_base_px, 20.0);
    assert_eq!(rt.presented_focus_key(), Some("eval-rem-base"));

    // Library form: Enter on + Command opens the form and focuses Name, Tab moves fields, and
    // Enter in a field submits the form and returns focus to + Command.
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(
        rt.state.settings_ui.tab,
        crate::model::SettingsTab::Applications
    );
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.settings_ui.tab, crate::model::SettingsTab::Files);
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(
        rt.state.settings_ui.tab,
        crate::model::SettingsTab::Commands
    );
    assert_eq!(rt.presented_focus_key(), Some("lib-add-cmd"));
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        rt.state.settings_ui.library.mode,
        crate::app::LibAddMode::Command
    );
    assert_eq!(rt.presented_focus_key(), Some("lib-name"));
    paste(&mut rt, "Open GitHub");
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.presented_focus_key(), Some("lib-target"));
    paste(&mut rt, "https://github.com");
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.presented_focus_key(), Some("lib-extra"));
    paste(&mut rt, "GitHub");
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        rt.state.settings_ui.library.mode,
        crate::app::LibAddMode::None
    );
    assert_eq!(rt.presented_focus_key(), Some("lib-add-cmd"));
    assert!(
        rt.state
            .catalog
            .data
            .commands
            .iter()
            .any(|command| command.name == "Open GitHub")
    );
}

#[test]
fn settings_hotkey_keyboard_and_modal_focus_return() {
    let (mut rt, _host) = runtime();
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    assert_eq!(rt.presented_focus_key(), Some("toggle-startup"));
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(
        rt.state.settings_ui.tab,
        crate::model::SettingsTab::Appearance
    );
    assert_eq!(rt.presented_focus_key(), Some("appearance-theme-warm"));
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.settings_ui.tab, crate::model::SettingsTab::Hotkeys);
    assert_eq!(rt.presented_focus_key(), Some("hotkey-main-record"));

    // Enter starts recording while the record button keeps focus; Esc cancels and stays put.
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        rt.state.hotkeys.recording,
        Some(crate::model::HotkeyTarget::Main)
    );
    assert_eq!(rt.presented_focus_key(), Some("hotkey-main-record"));
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.hotkeys.recording, None);
    assert!(rt.state.settings_ui.window_open);
    assert_eq!(rt.presented_focus_key(), Some("hotkey-main-record"));

    // A recorded chord saves and returns focus to the record button.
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
    assert_eq!(rt.state.hotkeys.recording, None);
    assert_eq!(rt.state.settings.hotkey, "ctrl+shift+v");
    assert_eq!(rt.presented_focus_key(), Some("hotkey-main-record"));

    // Clipboard hotkey: record, then activate Clear and return focus to the record button.
    rt.update(|_, tx| tx.focus("hotkey-clipboard-record", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    send(
        &mut rt,
        with_mods(
            Key::Text("c".into()),
            Mods {
                ctrl: true,
                cmd: true,
                shift: true,
                ..Mods::NONE
            },
        ),
    );
    assert_eq!(rt.state.settings.clipboard_hotkey, "ctrl+shift+c");
    assert_eq!(rt.presented_focus_key(), Some("hotkey-clipboard-record"));
    rt.update(|_, tx| tx.focus("hotkey-clipboard-clear", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.settings.clipboard_hotkey.is_empty());
    assert_eq!(rt.presented_focus_key(), Some("hotkey-clipboard-record"));

    // Patch notes opens from the keyboard and returns focus to its opener on Esc.
    rt.update(|_, tx| tx.focus("settings-patch-notes", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.modal, Modal::PatchNotes);
    assert_eq!(rt.presented_focus_key(), Some("patch-notes-dialog"));
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert!(rt.state.settings_ui.window_open);
    assert_eq!(rt.presented_focus_key(), Some("settings-patch-notes"));
}

#[test]
fn settings_clear_clipboard_modal_keeps_focus_in_settings() {
    let (mut rt, _host) = runtime();
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    rt.update(|_, tx| tx.focus("settings-clear-clipboard", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.modal, Modal::ClearClipboard);
    assert_eq!(rt.presented_focus_key(), Some("modal-clear"));
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert!(rt.state.settings_ui.window_open);
    assert_eq!(rt.presented_focus_key(), Some("settings-clear-clipboard"));

    // Confirming clears history; the opener disappears, but focus stays inside Settings.
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.modal, Modal::ClearClipboard);
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert!(rt.state.clipboard.store.is_empty());
    assert!(rt.state.settings_ui.window_open);
    let focus = rt.presented_focus_key();
    assert_eq!(
        focus,
        Some("settings-check-updates"),
        "focus should move to the nearest Settings action after Clear clipboard disappears"
    );
}

#[test]
fn settings_text_field_escape_and_backspace_resume_search() {
    let dir = tempfile::tempdir().unwrap();
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.paths.commands = Some(dir.path().join("commands.toml"));
    });
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(
        rt.state.settings_ui.tab,
        crate::model::SettingsTab::Applications
    );
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.settings_ui.tab, crate::model::SettingsTab::Files);
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(
        rt.state.settings_ui.tab,
        crate::model::SettingsTab::Commands
    );
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        rt.state.settings_ui.library.mode,
        crate::app::LibAddMode::Command
    );
    assert_eq!(rt.presented_focus_key(), Some("lib-name"));

    // Esc cancels the Library form and returns focus to + Command.
    send(&mut rt, key(Key::Escape));
    assert_eq!(
        rt.state.settings_ui.library.mode,
        crate::app::LibAddMode::None
    );
    assert!(rt.state.settings_ui.window_open);
    assert_eq!(rt.presented_focus_key(), Some("lib-add-cmd"));

    // Escape in an Eval field closes the Settings window and summons the launcher.
    send(
        &mut rt,
        with_mods(
            Key::Tab,
            Mods {
                ctrl: true,
                cmd: true,
                shift: true,
                ..Mods::NONE
            },
        ),
    );
    assert_eq!(rt.state.settings_ui.tab, crate::model::SettingsTab::Files);
    send(
        &mut rt,
        with_mods(
            Key::Tab,
            Mods {
                ctrl: true,
                cmd: true,
                shift: true,
                ..Mods::NONE
            },
        ),
    );
    assert_eq!(
        rt.state.settings_ui.tab,
        crate::model::SettingsTab::Applications
    );
    send(
        &mut rt,
        with_mods(
            Key::Tab,
            Mods {
                ctrl: true,
                cmd: true,
                shift: true,
                ..Mods::NONE
            },
        ),
    );
    assert_eq!(
        rt.state.settings_ui.tab,
        crate::model::SettingsTab::Evaluation
    );
    rt.update(|_, tx| tx.focus("eval-rem-base", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.settings_ui.window_open);
    assert_eq!(rt.state.overlays.subview, None);
    assert!(rt.state.visible);

    // Backspace on a non-text Settings control never leaks into the hidden launcher query.
    let (mut rt, _host) = runtime();
    paste(&mut rt, "cod");
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    assert!(rt.state.settings_ui.window_open);
    assert_eq!(rt.presented_focus_key(), Some("toggle-startup"));
    send(&mut rt, key(Key::Backspace));
    assert!(rt.state.settings_ui.window_open);
    assert_eq!(rt.state.search.query.text, "cod");
}

#[test]
fn settings_guide_alias_enter_opens_view_and_closes() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| s.open_guide(tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.settings_ui.window_open);
    assert_eq!(rt.state.settings_ui.tab, crate::model::SettingsTab::Guide);
    assert_eq!(rt.presented_focus_key(), Some("guide-alias-cb"));
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.settings_ui.window_open);
    assert!(rt.state.visible);
    assert_eq!(rt.state.overlays.subview, None);
    assert_eq!(rt.state.search.scope, Scope::Clipboard);
    assert_eq!(rt.state.search.query.text, "");
    assert_eq!(rt.presented_focus_key(), Some("query"));
    assert!(rt.find("view-breadcrumb").is_some());
}

#[test]
fn settings_aliases_and_diagnostics_are_keyboard_operable() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.local.set_alias("app:visual-studio-code", "vsc");
    });
    rt.update(|s, tx| {
        s.set_settings_tab(crate::model::SettingsTab::Aliases);
        s.open_settings_window(None, tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("alias-edit-0"));
    send(&mut rt, key(Key::Enter));
    assert!(matches!(rt.state.overlays.modal, Modal::SetAlias { .. }));
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert_eq!(rt.presented_focus_key(), Some("alias-edit-0"));
    rt.update(|_, tx| tx.focus("alias-remove-0", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert!(
        !rt.state
            .local
            .aliases
            .contains_key("app:visual-studio-code")
    );
    assert!(rt.state.settings_ui.window_open);
    assert!(rt.state.settings_ui.tab == crate::model::SettingsTab::Aliases);

    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Diagnostics), tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("settings-open-folder"));
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.presented_focus_key(), Some("settings-edit-commands"));
}

#[test]
fn clearing_one_alias_keeps_focus_on_a_remaining_alias_row() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.local.set_alias("app:visual-studio-code", "vsc");
        s.local.set_alias("app:spotify", "spot");
    });
    rt.update(|s, tx| {
        s.set_settings_tab(crate::model::SettingsTab::Aliases);
        s.open_settings_window(None, tx);
    });
    rt.frame(1.0 / 60.0);
    rt.update(|_, tx| tx.focus("alias-edit-1", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert!(matches!(rt.state.overlays.modal, Modal::SetAlias { .. }));
    rt.update(|s, _| {
        let focused = s.overlays.alias_draft.focused;
        s.overlays.alias_draft = rune::TextEdit::new("");
        s.overlays.alias_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.local.aliases.len(), 1);
    assert_eq!(
        rt.presented_focus_key(),
        Some("alias-edit-0"),
        "clearing a trailing alias focuses the remaining alias row instead of a missing key"
    );
}

#[test]
fn guide_initial_focus_follows_custom_clipboard_keyword() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.local.view_keywords.insert("clipboard".into(), "c".into());
    });
    rt.update(|s, tx| s.open_guide(tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("guide-alias-c").is_some());
    assert_eq!(rt.presented_focus_key(), Some("guide-alias-c"));
    send(&mut rt, key(Key::Left));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("settings-tab-guide"));
}

#[test]
fn settings_hotkeys_plugins_link_opens_installed_subtab() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
        s.set_plugin_settings_subtab(crate::model::PluginSettingsSubTab::Marketplace, tx);
        s.open_settings_tab(crate::model::SettingsTab::Hotkeys, tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.find("hotkeys-plugins-card").is_some());
    assert!(rt.find("hotkeys-plugins-open").is_some());
    rt.update(|_, tx| tx.focus("hotkeys-plugins-open", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.settings_ui.tab, crate::model::SettingsTab::Plugins);
    assert_eq!(
        rt.state.plugins.settings.subtab,
        crate::model::PluginSettingsSubTab::Installed
    );
}

#[test]
fn settings_hotkeys_section_aliases_and_app_aliases_link_work() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Hotkeys), tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.find("hotkeys-keywords-card").is_some());
    assert!(rt.find("hotkeys-aliases-card").is_some());
    rt.update(|_, tx| tx.focus("hotkeys-app-aliases-open", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.settings_ui.tab,
        crate::model::SettingsTab::Applications
    );

    rt.update(|s, tx| s.open_guide(tx));
    rt.frame(1.0 / 60.0);
    tap_key(&mut rt, "guide-open-hotkeys");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.settings_ui.tab, crate::model::SettingsTab::Hotkeys);

    // Section aliases are editable from Hotkeys, reject conflicts, and update the Guide.
    rt.update(|_, tx| tx.focus("hotkeys-keyword-edit-system", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert!(matches!(
        rt.state.overlays.modal,
        Modal::SetViewKeyword {
            scope: Scope::System
        }
    ));
    rt.update(|s, _| {
        let focused = s.overlays.view_keyword_draft.focused;
        s.overlays.view_keyword_draft = rune::TextEdit::new("s");
        s.overlays.view_keyword_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert_eq!(
        rt.state
            .local
            .view_keywords
            .get("system")
            .map(String::as_str),
        Some("s")
    );
    assert_eq!(
        rt.presented_focus_key(),
        Some("hotkeys-keyword-edit-system")
    );
    rt.update(|s, _| {
        assert_eq!(
            crate::model::route_view_prefix("s brightness", &s.local.view_keywords),
            Some((Scope::System, "brightness"))
        );
        assert_eq!(
            crate::model::route_view_prefix("sys brightness", &s.local.view_keywords),
            None
        );
    });

    rt.update(|_, tx| tx.focus("hotkeys-keyword-edit-commands", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    rt.update(|s, _| {
        let focused = s.overlays.view_keyword_draft.focused;
        s.overlays.view_keyword_draft = rune::TextEdit::new("s");
        s.overlays.view_keyword_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert!(matches!(
        rt.state.overlays.modal,
        Modal::SetViewKeyword {
            scope: Scope::Commands
        }
    ));
    assert!(
        rt.state
            .overlays
            .view_keyword_error
            .as_deref()
            .is_some_and(|error| error.contains("System & Controls"))
    );
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.modal, Modal::None);

    rt.update(|s, tx| s.open_guide(tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("guide-alias-s").is_some());
    tap_key(&mut rt, "guide-alias-s");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.scope, Scope::System);
    assert_eq!(rt.state.search.query.text, "");
}

#[test]
fn hidden_pinned_keyboard_unpins_and_keeps_focus_in_view() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.local.pinned = vec!["app:visual-studio-code".into()];
        s.local.hidden = vec!["app:spotify".into()];
        s.refresh_overlays();
    });
    rt.update(|s, tx| s.open_subview(SubView::HiddenPinned, tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("manage-unpin-0"));
    let before = rt.state.managed_items().len();
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.managed_items().len(), before - 1);
    assert_eq!(rt.state.overlays.subview, Some(SubView::HiddenPinned));
    let focus = rt.presented_focus_key();
    assert_eq!(
        focus,
        Some("hidden-pinned-back"),
        "removing the focused action falls back to Back inside Hidden & Pinned"
    );
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.subview, None);
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn eval_history_keyboard_uses_and_removes_entries() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.eval
            .history
            .record_raw(crate::eval::EvalModule::Math, "2+2", "2+2", "4", "4", s.now);
        s.eval.history.record_raw(
            crate::eval::EvalModule::Math,
            "3*3",
            "3*3",
            "9",
            "9",
            s.now + 1,
        );
    });
    rt.update(|s, tx| s.open_subview(SubView::EvalHistory, tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("eval-hist-0"));

    // Use re-runs the query and closes the history view.
    rt.update(|_, tx| tx.focus("eval-hist-use-0", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.subview, None);
    assert_eq!(rt.state.search.query.text, "3*3");
    assert_eq!(rt.presented_focus_key(), Some("query"));

    // Remove deletes the entry and stays in the view with focus somewhere useful.
    rt.update(|s, tx| s.open_subview(SubView::EvalHistory, tx));
    rt.frame(1.0 / 60.0);
    let before = rt.state.eval.history.entries.len();
    rt.update(|_, tx| tx.focus("eval-hist-rm-0", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.eval.history.entries.len(), before - 1);
    assert_eq!(rt.state.overlays.subview, Some(SubView::EvalHistory));
    let focus = rt.presented_focus_key();
    assert_eq!(
        focus,
        Some("eval-hist-rm-0"),
        "removing the first row leaves focus on the next row's remove button"
    );

    // Enter on a row copies the result and closes with the HUD.
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.eval
            .history
            .record_raw(crate::eval::EvalModule::Math, "2+2", "2+2", "4", "4", s.now);
    });
    rt.update(|s, tx| s.open_subview(SubView::EvalHistory, tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("eval-hist-0"));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.subview, None);
    assert!(!rt.state.visible);
    assert_eq!(host.copied().last().map(String::as_str), Some("4"));
    assert!(
        host.huds()
            .iter()
            .any(|(title, _)| title == "Copied result")
    );
}

#[test]
fn script_output_keyboard_cancels_reruns_and_copies() {
    let (mut rt, host) = runtime();
    push_script_command(
        &mut rt,
        "Hello script",
        Some("hello {name}"),
        &["-c", "echo {name}"],
        ScriptOutputMode::Panel,
    );
    paste(&mut rt, "hello");
    send(&mut rt, key(Key::Enter));
    paste(&mut rt, "world");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.subview, Some(SubView::ScriptOutput));
    assert_eq!(rt.presented_focus_key(), Some("script-cancel"));

    // Enter cancels the running script; finishing returns focus to Rerun.
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.overlays.script_view.as_ref().unwrap().cancelling);
    assert_eq!(host.cancelled_scripts().len(), 1);
    let first_id = host.script_runs()[0].run_id;
    rt.update(|s, tx| {
        s.finish_script_run(
            first_id,
            ScriptRunResult {
                cancelled: true,
                ..ScriptRunResult::default()
            },
            tx,
        );
    });
    rt.frame(1.0 / 60.0);
    settle(&mut rt);
    assert_eq!(rt.presented_focus_key(), Some("script-rerun"));

    // Enter reruns and focuses Cancel; finishing a successful run returns focus to Rerun.
    send(&mut rt, key(Key::Enter));
    settle(&mut rt);
    assert_eq!(host.script_runs().len(), 2);
    assert_eq!(rt.presented_focus_key(), Some("script-cancel"));
    let second_id = host.script_runs()[1].run_id;
    rt.update(|s, tx| {
        s.finish_script_run(
            second_id,
            ScriptRunResult {
                exit_code: Some(0),
                stdout: "hello world\n".into(),
                ..ScriptRunResult::default()
            },
            tx,
        );
    });
    rt.frame(1.0 / 60.0);
    settle(&mut rt);
    assert_eq!(rt.presented_focus_key(), Some("script-rerun"));

    // Tab reaches Copy Output; Shift+Tab returns to Rerun; Enter copies and keeps the view open.
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.presented_focus_key(), Some("script-copy-output"));
    send(&mut rt, shift_tab());
    assert_eq!(rt.presented_focus_key(), Some("script-rerun"));
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.presented_focus_key(), Some("script-copy-output"));
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        host.copied().last().map(String::as_str),
        Some("hello world\n")
    );
    assert_eq!(rt.state.overlays.subview, Some(SubView::ScriptOutput));
    assert_eq!(rt.presented_focus_key(), Some("script-copy-output"));
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.subview, None);
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn screen_ocr_buttons_are_keyboard_reachable() {
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.finish_screen_ocr(0, Ok(Some("Captured text".into())), tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.overlays.subview, Some(SubView::ScreenOcr));
    assert_eq!(rt.presented_focus_key(), Some("query"));
    assert!(rt.state.search.query.focused);

    // Tab reaches Back and the action group; Enter on Copy Text copies and keeps the view open.
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.presented_focus_key(), Some("screen-ocr-back"));
    assert!(!rt.state.search.query.focused);
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.presented_focus_key(), Some("screen-ocr-copy"));
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        host.copied().last().map(String::as_str),
        Some("Captured text")
    );
    assert_eq!(rt.state.overlays.subview, Some(SubView::ScreenOcr));
    assert_eq!(rt.presented_focus_key(), Some("screen-ocr-copy"));

    // Ctrl+Enter works while focus is on a button too.
    send(&mut rt, with_mods(Key::Enter, ctrl()));
    assert_eq!(host.copied().len(), 2);
    assert_eq!(rt.state.overlays.subview, Some(SubView::ScreenOcr));
    send(&mut rt, shift_tab());
    assert_eq!(rt.presented_focus_key(), Some("screen-ocr-back"));
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.presented_focus_key(), Some("screen-ocr-copy"));

    // Right moves within the action group to Retry; Enter starts a fresh capture.
    send(&mut rt, key(Key::Right));
    assert_eq!(rt.presented_focus_key(), Some("screen-ocr-retry"));
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(host.screen_ocr_requests().len(), 1);
}

#[test]
fn subview_content_arrows_stay_out_of_headers() {
    // Evaluation History: Up from the first row must not focus Clear All or Back.
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.eval
            .history
            .record_raw(crate::eval::EvalModule::Math, "2+2", "2+2", "4", "4", s.now);
    });
    rt.update(|s, tx| s.open_subview(SubView::EvalHistory, tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("eval-hist-0"));
    for _ in 0..4 {
        send(&mut rt, key(Key::Up));
        assert_eq!(rt.presented_focus_key(), Some("eval-hist-0"));
    }

    // Hidden & Pinned: Up from the first row action must not focus Back.
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.local.pinned = vec!["app:visual-studio-code".into()];
        s.refresh_overlays();
    });
    rt.update(|s, tx| s.open_subview(SubView::HiddenPinned, tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("manage-unpin-0"));
    for _ in 0..4 {
        send(&mut rt, key(Key::Up));
        assert_eq!(rt.presented_focus_key(), Some("manage-unpin-0"));
    }

    // Text from Screen: Up from the action row must not focus Back.
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.finish_screen_ocr(0, Ok(Some("Captured text".into())), tx);
    });
    rt.frame(1.0 / 60.0);
    rt.update(|_, tx| tx.focus("screen-ocr-copy", true));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("screen-ocr-copy"));
    for _ in 0..4 {
        send(&mut rt, key(Key::Up));
        assert_eq!(rt.presented_focus_key(), Some("screen-ocr-copy"));
    }

    // Script Output: Up from the action row must not focus Back.
    let (mut rt, _host) = runtime();
    push_script_command(
        &mut rt,
        "Header isolation",
        Some("header-test {name}"),
        &["-c", "echo {name}"],
        ScriptOutputMode::Panel,
    );
    paste(&mut rt, "header-test");
    send(&mut rt, key(Key::Enter));
    paste(&mut rt, "world");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.subview, Some(SubView::ScriptOutput));
    assert_eq!(rt.presented_focus_key(), Some("script-cancel"));
    for _ in 0..4 {
        send(&mut rt, key(Key::Up));
        assert_eq!(rt.presented_focus_key(), Some("script-cancel"));
    }
}

#[test]
fn modal_outside_click_and_os_close_reset_state() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "clear");
    assert_eq!(rt.state.search.results[0].title, "Clear clipboard history…");
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("clear-dialog").is_some());
    assert_eq!(rt.state.overlays.modal, Modal::ClearClipboard);
    // A point inside the card but outside the centred dialogue dismisses it.
    rt.pointer_down(80.0, 90.0);
    rt.pointer_up(80.0, 90.0);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert!(rt.state.visible);
    assert_eq!(rt.state.clipboard.store.len(), 7);

    host.set_defer_entrance(true);
    rt.update(|s, tx| {
        s.on_window_focus(true, tx);
        crate::app::on_window_closed(s, tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.visible);
    assert!(!rt.state.overlays.panel_open);
    assert!(
        host.memory_trim_requests() > 0,
        "OS-initiated close schedules hidden memory cleanup"
    );
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    rt.update(|s, _tx| s.begin_entrance());
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn close_on_focus_loss_respects_setting() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.settings.close_on_focus_loss = false;
        s.on_window_focus(true, tx);
        s.on_window_focus(false, tx);
    });
    assert!(
        rt.state.visible,
        "must stay open on blur when close_on_focus_loss is false"
    );

    rt.update(|s, tx| {
        s.settings.close_on_focus_loss = true;
        s.on_window_focus(true, tx);
        s.on_window_focus(false, tx);
    });
    assert!(
        !rt.state.visible,
        "must hide on blur when close_on_focus_loss is true"
    );
}

#[test]
fn close_on_focus_loss_persists_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let settings_path = dir.path().join("config.toml");
    let host = FakeHost::with_windows(fixtures::demo_windows());
    let (mut state, _host) = state_with(host, fixtures::demo_windows());
    state.settings.close_on_focus_loss = false;
    state.paths = StatePaths {
        settings: Some(settings_path.clone()),
        ..StatePaths::default()
    };
    let mut rt = Runtime::new(
        state,
        view::view,
        theme::WINDOW_SIZE,
        Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.update(|s, _| s.toggle_close_on_focus_loss());
    assert!(rt.state.settings.close_on_focus_loss);

    let mut issues = Vec::new();
    let reloaded = crate::config::load_settings(&settings_path, &mut issues);
    assert!(issues.is_empty(), "{issues:?}");
    assert!(reloaded.close_on_focus_loss);

    // A later unrelated settings write must not clobber the persisted toggle.
    rt.update(|s, _| s.toggle_close_on_focus_loss());
    let reloaded = crate::config::load_settings(&settings_path, &mut issues);
    assert!(issues.is_empty(), "{issues:?}");
    assert!(!reloaded.close_on_focus_loss);
}

#[test]
fn clipboard_pause_persists_settings_and_syncs_tray_menu() {
    let dir = tempfile::tempdir().unwrap();
    let settings_path = dir.path().join("config.toml");
    let host = FakeHost::with_windows(fixtures::demo_windows());
    let (mut state, host) = state_with(host, fixtures::demo_windows());
    state.hotkeys.label = "ctrl+alt+space".into();
    state.settings.hotkey = "ctrl+alt+space".into();
    state.paths = StatePaths {
        settings: Some(settings_path.clone()),
        ..StatePaths::default()
    };
    let mut rt = Runtime::new(
        state,
        view::view,
        theme::WINDOW_SIZE,
        Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.frame(0.0);
    paste(&mut rt, "pause");
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.clipboard.paused);
    assert_eq!(host.tray_syncs(), vec![true]);
    let raw = std::fs::read_to_string(&settings_path).unwrap();
    assert!(raw.contains("clipboard_history = false"), "raw: {raw}");
    assert!(raw.contains("hotkey = \"ctrl+alt+space\""), "raw: {raw}");

    // Searching "resume" now surfaces the toggle; Enter resumes.
    rt.state.set_query_text("resume");
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.clipboard.paused);
    assert_eq!(host.tray_syncs(), vec![true, false]);
}

#[test]
fn tray_controls_still_work_hidden() {
    let (mut rt, host) = runtime();
    rt.update(|s, tx| s.hide(tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.visible);

    rt.update(|s, tx| s.tray_toggle_clipboard(tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.clipboard.paused);
    assert!(!rt.state.visible);
    assert!(!host.is_visible());

    rt.update(|s, tx| s.tray_clear_clipboard(tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.search.scope, Scope::Clipboard);
    assert_eq!(rt.state.overlays.modal, Modal::ClearClipboard);
    assert!(rt.find("clear-dialog").is_some());
    assert_eq!(rt.presented_focus_key(), Some("modal-clear"));
}

#[test]
fn modal_keyboard_controls_confirm_navigate_and_cancel() {
    // Confirm dialogues open with the primary button focused: Enter confirms, Tab moves to Cancel,
    // Left/Right switch buttons, Space activates the focused button, and Escape cancels.
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("trash.txt");
    std::fs::write(&file, "bye").unwrap();
    let (mut rt, host) = runtime();
    let open_recycle = |rt: &mut Runtime<AppState>| {
        rt.update(|s, tx| s.browse_folder(dir.path(), tx));
        rt.frame(1.0 / 60.0);
        send(rt, key(Key::Right));
        paste(rt, "recycle");
        send(rt, key(Key::Enter));
    };

    open_recycle(&mut rt);
    assert!(matches!(
        rt.state.overlays.modal,
        Modal::ConfirmRecycle { .. }
    ));
    assert_eq!(rt.presented_focus_key(), Some("modal-recycle"));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert_eq!(host.recycled_paths(), vec![file.clone()]);

    open_recycle(&mut rt);
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.presented_focus_key(), Some("modal-cancel"));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert_eq!(host.recycled_paths(), vec![file.clone()]);

    open_recycle(&mut rt);
    send(&mut rt, key(Key::Left));
    assert_eq!(rt.presented_focus_key(), Some("modal-cancel"));
    send(&mut rt, key(Key::Right));
    assert_eq!(rt.presented_focus_key(), Some("modal-recycle"));
    send(&mut rt, key(Key::Left));
    send(&mut rt, key(Key::Text(" ".into())));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert_eq!(host.recycled_paths(), vec![file]);

    open_recycle(&mut rt);
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.modal, Modal::None);

    // Destructive system confirmation also confirms with Enter.
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.overlays.modal = Modal::ConfirmSystem(crate::model::SystemAction::EmptyRecycleBin);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("modal-system-confirm"));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert_eq!(
        host.system_actions(),
        vec![crate::model::SystemAction::EmptyRecycleBin]
    );
}

#[test]
fn text_modals_support_keyboard_button_navigation() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("report.txt");
    std::fs::write(&file, "hello").unwrap();
    let (mut rt, host) = runtime();
    paste(&mut rt, &crate::path_browse::dir_query(dir.path()));
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "rename");
    assert_eq!(
        rt.state.overlays.panel_actions,
        vec![PanelAction::RenameFile]
    );
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.presented_focus_key(), Some("rename-input"));
    rt.update(|s, _| {
        let focused = s.overlays.rename_draft.focused;
        s.overlays.rename_draft = rune::TextEdit::new("renamed.txt");
        s.overlays.rename_draft.focused = focused;
    });
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.presented_focus_key(), Some("modal-cancel"));
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.presented_focus_key(), Some("rename-save"));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert_eq!(
        host.renamed_paths(),
        vec![(file.clone(), dir.path().join("renamed.txt"))]
    );

    // Alias modal: Tab reaches Clear/Cancel/Save and Enter activates the focused button.
    let (mut rt, host) = runtime();
    paste(&mut rt, "code");
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "alias");
    assert_eq!(rt.state.overlays.panel_actions, vec![PanelAction::SetAlias]);
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("alias-input"));
    rt.update(|s, _| {
        let focused = s.overlays.alias_draft.focused;
        s.overlays.alias_draft = rune::TextEdit::new("vsc");
        s.overlays.alias_draft.focused = focused;
    });
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.presented_focus_key(), Some("alias-clear"));
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.presented_focus_key(), Some("modal-cancel"));
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.presented_focus_key(), Some("alias-save"));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert_eq!(
        rt.state.local.alias_for("app:visual-studio-code"),
        Some("vsc")
    );
    assert!(host.launches().is_empty());
}

#[test]
fn clipboard_capture_updates_open_split_view() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "cb ");
    assert_eq!(rt.state.clipboard.count, 7);
    rt.update(|s, _tx| {
        s.clipboard.store.upsert(
            "clip-live".into(),
            "fresh from the clipboard worker".into(),
            s.now,
        );
        s.on_clipboard_changed();
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.clipboard.count, 8);
    assert_eq!(rt.state.search.results[0].id, "clip-live");
}
