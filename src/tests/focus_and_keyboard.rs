use super::*;

#[test]
fn emoji_dropdown_arrow_keys_close_without_moving_grid_selection() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "em ");
    send(&mut rt, key(Key::Right));
    assert_eq!(rt.state.search.selected, 1);
    send(&mut rt, with_mods(Key::Command('t'), ctrl()));
    assert_eq!(
        rt.state.search.emoji_menu,
        Some(crate::emoji::EmojiDropdown::Category)
    );
    let selected_before = rt.state.search.selected;
    send(&mut rt, key(Key::Right));
    assert_eq!(
        rt.state.search.emoji_menu, None,
        "Right closes the open dropdown"
    );
    assert_eq!(
        rt.state.search.selected, selected_before,
        "closing the dropdown must not also move the grid selection"
    );
    send(&mut rt, with_mods(Key::Command('t'), ctrl()));
    assert!(rt.state.search.emoji_menu.is_some());
    send(&mut rt, key(Key::Left));
    assert_eq!(
        rt.state.search.emoji_menu, None,
        "Left closes the open dropdown"
    );
    assert_eq!(
        rt.state.search.selected, selected_before,
        "closing the dropdown must not also move the grid selection"
    );
    for page_key in [Key::PageDown, Key::PageUp] {
        send(&mut rt, with_mods(Key::Command('t'), ctrl()));
        assert!(rt.state.search.emoji_menu.is_some());
        send(&mut rt, key(page_key.clone()));
        assert_eq!(
            rt.state.search.emoji_menu, None,
            "{page_key:?} closes the open dropdown"
        );
        assert_eq!(
            rt.state.search.selected, selected_before,
            "closing the dropdown must not also move the grid selection"
        );
    }
}

#[test]
fn onboarding_tab_key_keeps_focus_inside_the_dialog() {
    let dir = tempfile::tempdir().unwrap();
    let state_path = dir.path().join("state.json");
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.paths.state = Some(state_path.clone());
        s.local_writable = true;
        s.local.onboarding_complete = Some(false);
        s.onboarding.show = true;
    });
    rt.update(|s, tx| s.hide(tx));
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.overlays.modal, Modal::Onboarding);
    assert_eq!(rt.presented_focus_key(), Some("onboarding-dialog"));
    send(&mut rt, key(Key::Tab));
    assert_eq!(
        rt.presented_focus_key(),
        Some("onboarding-dialog"),
        "Tab must not move focus behind the modal scrim"
    );
    assert_eq!(rt.state.overlays.modal, Modal::Onboarding);
    send(&mut rt, shift_tab());
    assert_eq!(
        rt.presented_focus_key(),
        Some("onboarding-dialog"),
        "Shift+Tab must not move focus behind the modal scrim"
    );
    assert_eq!(rt.state.overlays.modal, Modal::Onboarding);
}

#[test]
fn settings_plugin_subtab_strip_supports_keyboard_activation() {
    let (mut rt, _host) = runtime();
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    rt.update(|s, tx| s.open_settings_tab(crate::model::SettingsTab::Plugins, tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.presented_focus_key(),
        Some("settings-plugin-subtab-installed"),
        "Plugins tab initial focus is the Installed subtab"
    );
    // Right arrow moves focus along the tab strip.
    send(&mut rt, key(Key::Right));
    assert_eq!(
        rt.presented_focus_key(),
        Some("settings-plugin-subtab-marketplace"),
        "Right arrow should move focus to the Marketplace tab"
    );
    // Enter activates the focused tab.
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        rt.state.plugins.settings.subtab,
        crate::model::PluginSettingsSubTab::Marketplace,
        "Enter should activate the focused subtab"
    );
    // Left arrow returns focus, Enter re-activates Installed.
    send(&mut rt, key(Key::Left));
    assert_eq!(
        rt.presented_focus_key(),
        Some("settings-plugin-subtab-installed")
    );
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        rt.state.plugins.settings.subtab,
        crate::model::PluginSettingsSubTab::Installed,
        "Enter should reactivate the Installed subtab"
    );
}

#[test]
fn eval_history_down_arrow_traverses_rows() {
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
        s.eval.history.record_raw(
            crate::eval::EvalModule::Math,
            "4*4",
            "4*4",
            "16",
            "16",
            s.now + 2,
        );
    });
    rt.update(|s, tx| s.open_subview(SubView::EvalHistory, tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("eval-hist-0"));
    send(&mut rt, key(Key::Down));
    assert_eq!(
        rt.presented_focus_key(),
        Some("eval-hist-1"),
        "Down should move focus to the next history row"
    );
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.presented_focus_key(), Some("eval-hist-2"));
    send(&mut rt, key(Key::Up));
    assert_eq!(rt.presented_focus_key(), Some("eval-hist-1"));
}

#[test]
fn dynamic_badges_and_status_bars_produce_no_unkeyed_sibling_warnings() {
    use runecall_plugin_proto::ui::{
        Accessory, Action, ActionKind, IconRef, IconSource, ListItem, ListSection, ListView,
        NavDirective, RenderFrame, StatusActivity, StatusBar, StatusBarUpdate, Tone, View,
    };

    let (mut rt, _host) = runtime();
    rt.enable_key_warnings();

    // Result rows gain and lose alias badges as the query and selection change.
    // Type character by character so each keystroke commits an intermediate result set,
    // mirroring real typing (an atomic paste commits only the final state).
    for ch in ['s', 'p', 'o', 't'] {
        send(&mut rt, key(Key::Text(ch.to_string())));
    }
    send(&mut rt, key(Key::Down));
    send(&mut rt, key(Key::Up));
    send(&mut rt, key(Key::Escape));
    for ch in ['s', 'p'] {
        send(&mut rt, key(Key::Text(ch.to_string())));
    }
    send(&mut rt, key(Key::Down));

    // Plugin status bar toggles activity, badge, subtitle, and progress across frames.
    open_demo_plugin(&mut rt);
    let frame_with =
        |activity: Option<StatusActivity>, badge: bool, interactive: bool| RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "warn-list".into(),
                title: "Warn".into(),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "w1".into(),
                        title: "One".into(),
                        ..ListItem::default()
                    }],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: Some(StatusBarUpdate::Set(StatusBar {
                title: "Playing".into(),
                subtitle: Some("Track".into()),
                badge: badge.then(|| Accessory {
                    text: Some("LIVE".into()),
                    tone: Tone::Success,
                    ..Accessory::default()
                }),
                progress: Some(0.4),
                activity,
                icon: interactive.then(|| IconRef {
                    source: IconSource::Emoji("OK".into()),
                    ..IconRef::default()
                }),
                // The actions tray always stays mounted so the toggling icon ahead of it
                // shifts an input-taking reused sibling (the warning trigger condition).
                actions: vec![Action {
                    id: "play".into(),
                    title: "Play".into(),
                    kind: ActionKind::CopyText {
                        text: "d1".into(),
                        conceal: false,
                    },
                    shortcut: Some("Alt+1".into()),
                    ..Action::default()
                }],
                ..StatusBar::default()
            })),
        };
    send_demo_frame(
        &mut rt,
        0,
        frame_with(Some(StatusActivity::Equalizer { active: true }), true, true),
    );
    send_demo_frame(
        &mut rt,
        0,
        frame_with(
            Some(StatusActivity::Dot { tone: Tone::Accent }),
            false,
            false,
        ),
    );
    send_demo_frame(&mut rt, 0, frame_with(None, true, true));
    send_demo_frame(
        &mut rt,
        0,
        frame_with(
            Some(StatusActivity::Equalizer { active: false }),
            false,
            false,
        ),
    );
    send_demo_frame(&mut rt, 0, frame_with(None, true, true));
    rt.frame(1.0 / 60.0);

    let warnings = rt.key_warnings().unwrap_or(&[]);
    assert!(
        warnings.is_empty(),
        "dynamic siblings must be keyed; warnings: {warnings:?}"
    );
}
