use super::*;

#[test]
fn emoji_scope_alt_six_searches_and_copies_selected_emoji() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "em ");
    assert_eq!(rt.state.search.scope, Scope::Emoji);
    paste(&mut rt, "rocket");
    assert!(!rt.state.search.results.is_empty());
    assert_eq!(rt.state.search.results[0].kind, RowKind::Emoji);
    let ch = match &rt.state.search.results[0].action {
        crate::model::Action::PasteEmoji { ch, .. } => ch.clone(),
        other => panic!("unexpected emoji action: {other:?}"),
    };
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(host.copied(), vec![ch]);
    assert!(
        host.pasted().is_empty(),
        "Enter copies the emoji to the clipboard instead of auto-pasting"
    );
    assert_eq!(host.paste_restore_flags(), Vec::<bool>::new());
}

#[test]
fn emoji_picker_renders_grid_pinned_tiles_without_sidebar() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.local.pinned = vec!["emoji:1f680".into(), "emoji:1f44d".into()];
        s.invalidate_snapshot();
        s.set_scope(Scope::Emoji, tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.find("emoji-picker").is_some());
    assert!(rt.find("emoji-grid-emoji-0").is_some());
    assert!(rt.find("emoji-cell-emoji-1f680").is_some());
    assert!(rt.find("emoji-category-button").is_some());
    assert!(rt.find("emoji-tone-button").is_some());
    assert!(rt.find("action-panel").is_none());
    assert!(rt.find("emoji-actions-menu").is_none());
    assert!(rt.find("file-preview").is_none());
    assert!(rt.find("footer-pos").is_none());
    assert_eq!(rt.state.emoji_pinned_count(), 2);
    let first = &rt.state.search.results[0];
    assert!(first.pinned);
    assert_eq!(first.id, "emoji:1f680");

    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.overlays.panel_open);
    assert!(rt.find("action-panel").is_some());
    assert_eq!(rt.state.search.scope, Scope::Emoji);
    assert!(
        !rt.state
            .overlays
            .panel_actions
            .contains(&crate::model::PanelAction::ToggleHidden)
    );
}

#[test]
fn emojis_keyword_routes_to_emoji_view() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "emojis ");
    assert_eq!(rt.state.search.scope, Scope::Emoji);
    assert!(!rt.state.search.results.is_empty());

    let (mut rt, _host) = runtime();
    paste(&mut rt, "emojis");
    assert_eq!(rt.state.search.scope, Scope::All);
    assert_eq!(rt.state.search.results[0].id, "view-prompt:emoji");
}

#[test]
fn emoji_grid_arrow_navigation_and_category_dropdown_keyboard_work() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "em ");
    assert_eq!(rt.state.search.scope, Scope::Emoji);
    assert_eq!(rt.state.search.selected, 0);
    send(&mut rt, key(Key::Right));
    assert_eq!(rt.state.search.selected, 1);
    send(&mut rt, key(Key::Down));
    assert_eq!(
        rt.state.search.selected,
        1 + crate::emoji::GRID_COLUMNS,
        "Down moves by one grid row"
    );
    send(&mut rt, key(Key::End));
    assert_eq!(rt.state.search.selected, rt.state.search.results.len() - 1);
    send(&mut rt, key(Key::Home));
    assert_eq!(rt.state.search.selected, 0);
    let grid_y = rt.find("emoji-grid-emoji-0").unwrap().1;

    send(&mut rt, with_mods(Key::Command('t'), ctrl()));
    assert_eq!(
        rt.state.search.emoji_menu,
        Some(crate::emoji::EmojiDropdown::Category)
    );
    assert!(rt.find("emoji-category-menu").is_some());
    assert!(rt.find("emoji-category-8").is_some());
    assert!(
        rt.find("emoji-grid-emoji-0").is_some(),
        "grid stays mounted"
    );
    assert_eq!(
        rt.find("emoji-grid-emoji-0").unwrap().1,
        grid_y,
        "dropdown overlays the grid without pushing it down"
    );
    assert_eq!(rt.state.search.emoji_menu_index, 0);
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.search.emoji_menu_index, 1);
    assert_eq!(
        rt.state.search.emoji_category,
        crate::emoji::EmojiCategory::All
    );
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.search.emoji_menu, None);
    assert_eq!(
        rt.state.search.scope,
        Scope::Emoji,
        "Esc closes the menu first"
    );
    assert_eq!(
        rt.state.search.emoji_category,
        crate::emoji::EmojiCategory::All
    );

    send(&mut rt, with_mods(Key::Command('t'), ctrl()));
    send(&mut rt, key(Key::Down));
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        rt.state.search.emoji_category,
        crate::emoji::EmojiCategory::SmileysPeople
    );
    assert_eq!(rt.state.search.emoji_menu, None);
    assert_eq!(
        rt.state.local.emoji_category,
        crate::emoji::EmojiCategory::SmileysPeople.index() as u8
    );

    tap_key(&mut rt, "emoji-category-button");
    assert!(rt.find("emoji-category-menu").is_some());
    tap_key(&mut rt, "emoji-category-2");
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.search.emoji_category,
        crate::emoji::EmojiCategory::AnimalsNature
    );
    assert_eq!(rt.state.search.emoji_menu, None);
    assert!(!rt.state.search.results.is_empty());
    assert!(rt.state.search.results.len() < crate::emoji::EMOJIS.len());

    tap_key(&mut rt, "emoji-category-button");
    send(&mut rt, key(Key::Down));
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        rt.state.search.emoji_category,
        crate::emoji::EmojiCategory::FoodDrink,
        "dropdown stays keyboard-navigable after opening it with the pointer"
    );
}

#[test]
fn emoji_pin_and_paste_keybinds_work() {
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.set_scope(Scope::Emoji, tx);
        s.set_query_text("rocket");
    });
    rt.frame(1.0 / 60.0);
    let pinned_id = rt.state.search.results[0].id.clone();
    let ctrl_shift = Mods {
        ctrl: true,
        cmd: true,
        shift: true,
        ..Mods::NONE
    };
    send(&mut rt, with_mods(Key::Command('p'), ctrl()));
    assert!(rt.state.local.is_pinned(&pinned_id));
    assert!(rt.state.search.results[0].pinned);
    assert!(rt.state.visible);
    send(&mut rt, with_mods(Key::Command('p'), ctrl()));
    assert!(!rt.state.local.is_pinned(&pinned_id));
    send(&mut rt, with_mods(Key::Command('p'), ctrl_shift));
    assert!(
        !rt.state.local.is_pinned(&pinned_id),
        "Ctrl+Shift+P must no longer pin emoji"
    );
    send(&mut rt, with_mods(Key::Command('p'), ctrl()));
    assert!(rt.state.local.is_pinned(&pinned_id));

    send(&mut rt, with_mods(Key::Command('v'), ctrl_shift));
    assert_eq!(host.pasted().len(), 1, "Ctrl+Shift+V auto-pastes emoji");
    assert!(!rt.state.visible);
}

#[test]
fn emoji_scroll_metrics_reserve_issue_and_notice_banners() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.set_scope(Scope::Emoji, tx);
        s.set_query_text("rocket");
        s.scroll.list.reset();
        s.startup_warning = None;
        s.overlays.notice = None;
    });
    let base_viewport = view::list_scroll_metrics(&rt.state).1;
    rt.update(|s, _| {
        s.startup_warning = Some("Test warning".into());
        s.overlays.notice = Some(crate::model::Notice::info("Test notice"));
    });
    let shrunk_viewport = view::list_scroll_metrics(&rt.state).1;
    assert_eq!(
        base_viewport - shrunk_viewport,
        72.0,
        "issue (38 px) and notice (34 px) banners shrink the emoji grid viewport"
    );
}

#[test]
fn emoji_variant_pin_state_matches_toggled_identity() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.set_scope(Scope::Emoji, tx);
        s.set_query_text("waving hand");
    });
    rt.frame(1.0 / 60.0);
    let base_id = rt.state.search.results[0].id.clone();
    assert_eq!(base_id, "emoji:1f44b");
    send(&mut rt, with_mods(Key::Command('p'), ctrl()));
    assert!(rt.state.local.is_pinned(&base_id));

    rt.update(|s, _| s.set_query_text("waving hand dark skin"));
    rt.frame(1.0 / 60.0);
    let variant_id = "emoji:1f44b-1f3ff";
    let variant_pos = rt
        .state
        .search
        .results
        .iter()
        .position(|row| row.id == variant_id)
        .expect("dark variant row");
    assert!(
        !rt.state.search.results[variant_pos].pinned,
        "pinning the base emoji must not mark a variant row pinned"
    );
    rt.update(|s, _| s.search.selected = variant_pos);
    send(&mut rt, with_mods(Key::Command('p'), ctrl()));
    assert!(rt.state.local.is_pinned(variant_id));
    assert!(
        rt.state
            .search
            .results
            .iter()
            .find(|row| row.id == variant_id)
            .is_some_and(|row| row.pinned)
    );
    send(&mut rt, with_mods(Key::Command('p'), ctrl()));
    assert!(!rt.state.local.is_pinned(variant_id));
    assert!(rt.state.local.is_pinned(&base_id));
}

#[test]
fn emoji_hide_keybind_is_gone_and_enter_still_copies() {
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.set_scope(Scope::Emoji, tx);
        s.set_query_text("rocket");
    });
    rt.frame(1.0 / 60.0);
    let ch = match &rt.state.search.results[0].action {
        crate::model::Action::PasteEmoji { ch, .. } => ch.clone(),
        other => panic!("unexpected emoji action: {other:?}"),
    };
    let id = rt.state.search.results[0].id.clone();
    let ctrl_shift = Mods {
        ctrl: true,
        cmd: true,
        shift: true,
        ..Mods::NONE
    };
    send(&mut rt, with_mods(Key::Command('h'), ctrl_shift));
    assert!(!rt.state.local.is_hidden(&id));
    assert!(rt.state.visible);
    assert_eq!(rt.state.search.scope, Scope::Emoji);

    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(host.copied(), vec![ch]);
}

#[test]
fn emoji_skin_tone_preference_resolves_variants() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.set_scope(Scope::Emoji, tx);
        s.set_query_text("waving hand");
    });
    rt.frame(1.0 / 60.0);
    let default = rt.state.search.results[0].title.clone();
    assert!(default.contains("Waving Hand"));
    assert!(!default.contains("Skin Tone"));
    rt.update(|s, tx| s.set_emoji_skin_tone(5, tx));
    rt.frame(1.0 / 60.0);
    let dark = rt.state.search.results[0].title.clone();
    assert!(dark.contains("Dark Skin Tone"), "got {dark:?}");
    assert_eq!(rt.state.search.results[0].id, "emoji:1f44b");

    rt.update(|s, _| s.set_query_text("waving hand dark skin"));
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .search
            .results
            .iter()
            .any(|row| row.id == "emoji:1f44b-1f3ff"),
        "explicit tone search exposes the variant sequence"
    );
}

#[test]
fn emoji_skin_tone_dropdown_changes_tone_and_persists_when_picker_closes() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.set_scope(Scope::Emoji, tx);
        s.set_query_text("waving hand");
    });
    rt.frame(1.0 / 60.0);
    send(&mut rt, with_mods(Key::Command('y'), ctrl()));
    assert_eq!(
        rt.state.search.emoji_menu,
        Some(crate::emoji::EmojiDropdown::Tone)
    );
    assert!(rt.find("emoji-tone-menu").is_some());
    assert!(rt.find("emoji-tone-5").is_some());
    assert_eq!(rt.state.search.emoji_menu_index, 0);
    for _ in 0..5 {
        send(&mut rt, key(Key::Down));
    }
    assert_eq!(rt.state.search.emoji_menu_index, 5);
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.search.emoji_menu, None);
    assert_eq!(rt.state.local.emoji_skin_tone, 5);
    assert!(rt.state.search.results[0].title.contains("Dark Skin Tone"));

    tap_key(&mut rt, "emoji-tone-button");
    assert!(rt.find("emoji-tone-menu").is_some());
    tap_key(&mut rt, "emoji-tone-0");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.local.emoji_skin_tone, 0);
    assert_eq!(rt.state.search.emoji_menu, None);

    rt.update(|s, tx| {
        s.local.emoji_skin_tone = 5;
        s.local.emoji_category = crate::emoji::EmojiCategory::AnimalsNature.index() as u8;
        s.local.patch_notes_seen_version = crate::model::APP_VERSION.to_owned();
        s.prepare_for_open(tx);
    });
    assert_eq!(
        rt.state.search.emoji_category,
        crate::emoji::EmojiCategory::AnimalsNature
    );
    assert_eq!(rt.state.local.emoji_skin_tone, 5);
}

#[test]
fn emoji_dropdown_keybinds_work() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.set_scope(Scope::Emoji, tx);
    });
    rt.frame(1.0 / 60.0);
    send(&mut rt, with_mods(Key::Command('t'), ctrl()));
    assert_eq!(
        rt.state.search.emoji_menu,
        Some(crate::emoji::EmojiDropdown::Category)
    );
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.search.emoji_menu, None);
    assert_eq!(rt.state.search.scope, Scope::Emoji);

    send(&mut rt, with_mods(Key::Command('y'), ctrl()));
    assert_eq!(
        rt.state.search.emoji_menu,
        Some(crate::emoji::EmojiDropdown::Tone)
    );
    assert!(rt.find("emoji-tone-menu").is_some());
    send(&mut rt, key(Key::Escape));

    tap_key(&mut rt, "emoji-tone-button");
    assert_eq!(
        rt.state.search.emoji_menu,
        Some(crate::emoji::EmojiDropdown::Tone)
    );
    send(&mut rt, key(Key::Down));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.local.emoji_skin_tone, 1);
}

#[test]
fn quicklink_argument_pills_select_argument_ranges_on_click() {
    let (mut rt, _host) = runtime();
    add_repo_search_quicklink(&mut rt);
    paste(&mut rt, "ghrepo rust-lang");
    send(&mut rt, key(Key::Enter));
    paste(&mut rt, "runecall");
    send(&mut rt, key(Key::Tab));
    paste(&mut rt, "find docs");
    tap_key(&mut rt, "quicklink-arg-1");
    let context = rt.state.quicklink_context().unwrap();
    assert_eq!(context.active, Some(1));
    let range = context.input.ranges[1].clone();
    assert_eq!(rt.state.search.query.anchor, range.start);
    assert_eq!(rt.state.search.query.focus, range.end);
    assert_eq!(&rt.state.search.query.text[range], "runecall");
}

#[test]
fn ctrl_shift_v_pastes_into_empty_folder_and_rejects_folder_into_itself() {
    let dir = tempfile::tempdir().unwrap();
    let source_dir = tempfile::tempdir().unwrap();
    let source = source_dir.path().join("source.txt");
    std::fs::write(&source, "x").unwrap();
    let dest_dir = tempfile::tempdir().unwrap();
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.set_query_text(&crate::path_browse::dir_query(dest_dir.path()));
        s.files.browser.clipboard = Some(crate::app::FileClipboard {
            paths: vec![source.clone()],
            cut: false,
        });
    });
    rt.frame(1.0 / 60.0);
    send(
        &mut rt,
        with_mods(
            Key::Command('v'),
            Mods {
                ctrl: true,
                cmd: true,
                shift: true,
                ..Mods::NONE
            },
        ),
    );
    assert_eq!(
        host.copied_paths(),
        vec![(source.clone(), dest_dir.path().join("source.txt"))]
    );

    // Copying a folder into itself is rejected before reaching the host.
    let sub = dir.path().join("self-folder");
    std::fs::create_dir(&sub).unwrap();
    rt.update(|s, _| {
        s.set_query_text(&crate::path_browse::dir_query(&sub));
        s.files.browser.clipboard = Some(crate::app::FileClipboard {
            paths: vec![sub.clone()],
            cut: false,
        });
    });
    rt.frame(1.0 / 60.0);
    send(
        &mut rt,
        with_mods(
            Key::Command('v'),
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
            .overlays
            .notice
            .as_ref()
            .is_some_and(|notice| notice.text.contains("into itself"))
    );
    assert_eq!(host.copied_paths().len(), 1);
}

#[test]
fn ctrl_comma_keeps_the_focused_settings_control_open() {
    let (mut rt, _host) = runtime();
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    assert!(rt.state.settings_ui.window_open);
    assert_eq!(rt.presented_focus_key(), Some("toggle-startup"));
    tap_key(&mut rt, "settings-tab-eval");
    assert_eq!(rt.presented_focus_key(), Some("settings-tab-eval"));
    for _ in 0..12 {
        rt.wheel(480.0, 320.0, -300.0);
        rt.frame(1.0 / 60.0);
    }
    tap_key(&mut rt, "eval-save");
    assert_eq!(
        rt.presented_focus_key(),
        Some("eval-save"),
        "Settings button clicks keep focus on the button for keyboard navigation"
    );
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    assert!(rt.state.settings_ui.window_open);
    assert_eq!(rt.state.overlays.subview, None);
    assert_eq!(rt.presented_focus_key(), Some("eval-save"));
    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.settings_ui.window_open);
}

#[test]
fn stopwatch_and_pomodoro_ui_flows_start_and_hide() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "stopwatch");
    assert!(
        rt.state.search.results[0]
            .title
            .to_ascii_lowercase()
            .contains("stopwatch")
    );
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert!(rt.state.timers.data.stopwatch.running);
    assert!(
        host.huds()
            .iter()
            .any(|(title, _)| title.contains("Timer started"))
    );

    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    paste(&mut rt, "pomodoro");
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert!(
        rt.state
            .timers
            .data
            .timers
            .iter()
            .any(|timer| matches!(timer.kind, crate::timers::TimerKind::Pomodoro { .. }))
    );
    assert!(
        host.huds()
            .iter()
            .filter(|(title, _)| title.contains("Timer started"))
            .count()
            >= 2
    );
}

#[test]
fn emoji_picker_tab_switches_to_emoticons_with_search_and_categories() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| s.set_scope(Scope::Emoji, tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.emoji_tab, crate::emoji::EmojiTab::Emoji);
    assert!(rt.find("emoji-tab-emoji").is_some());
    assert!(rt.find("emoji-tab-emoticons").is_some());
    assert!(rt.find("emoji-tone-button").is_some());

    // Pressing Tab toggles to Emoticons and hides skin tone dropdown button.
    send(&mut rt, key(Key::Tab));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.emoji_tab, crate::emoji::EmojiTab::Emoticons);
    assert!(rt.find("emoji-tone-button").is_none());
    assert_eq!(rt.state.emoji_grid_columns(), 3);
    assert_eq!(
        rt.state.search.results.len(),
        crate::kaomoji::EMOTICONS.len()
    );

    // Category filter narrows results.
    rt.update(|s, tx| s.set_emoticon_category(crate::kaomoji::EmoticonCategory::Angry, tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.search.results.is_empty());
    assert!(rt.state.search.results.len() < crate::kaomoji::EMOTICONS.len());

    // Search matches signature kaomoji.
    rt.update(|s, tx| {
        s.set_emoticon_category(crate::kaomoji::EmoticonCategory::All, tx);
        s.search.query = rune::TextEdit::new("shrug");
        s.recompute(true);
    });
    assert!(
        rt.state
            .search
            .results
            .iter()
            .any(|row| row.title.contains("ツ"))
    );

    // Pressing Tab again returns to Emoji mode.
    send(&mut rt, key(Key::Tab));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.emoji_tab, crate::emoji::EmojiTab::Emoji);
    assert!(rt.find("emoji-tone-button").is_some());
}

#[test]
fn emoticon_category_end_key_and_shift_tab_behavior() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| s.set_scope(Scope::Emoji, tx));
    rt.frame(1.0 / 60.0);

    // Shift+Tab must not toggle to Emoticons.
    send(
        &mut rt,
        with_mods(
            Key::Tab,
            Mods {
                shift: true,
                ..Mods::NONE
            },
        ),
    );
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.emoji_tab, crate::emoji::EmojiTab::Emoji);

    // Switch to Emoticons with plain Tab.
    send(&mut rt, key(Key::Tab));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.emoji_tab, crate::emoji::EmojiTab::Emoticons);

    // Open category dropdown, press End, and confirm the last valid category (index 7),
    // which is now Classic ASCII Emoticons (demoted to least significant).
    rt.update(|s, tx| s.toggle_emoji_dropdown(crate::emoji::EmojiDropdown::Category, tx));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::End));
    assert_eq!(rt.state.search.emoji_menu_index, 7);
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.search.emoticon_category,
        crate::kaomoji::EmoticonCategory::ClassicAscii
    );
    assert_eq!(rt.state.search.emoji_menu, None);
}

#[test]
fn emoticon_category_dropdown_order_puts_classic_ascii_last() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| s.set_scope(Scope::Emoji, tx));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Tab));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.emoji_tab, crate::emoji::EmojiTab::Emoticons);

    // Position 1 in the dropdown is now Happy (Classic ASCII moved to the end).
    rt.update(|s, tx| s.toggle_emoji_dropdown(crate::emoji::EmojiDropdown::Category, tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.emoji_menu_index, 0, "dropdown opens on All");
    send(&mut rt, key(Key::Down));
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.search.emoticon_category,
        crate::kaomoji::EmoticonCategory::Happy
    );

    // Reopening places the highlight at the current category's display position (Happy = 1),
    // and End lands on the last entry, Classic ASCII Emoticons.
    rt.update(|s, tx| s.toggle_emoji_dropdown(crate::emoji::EmojiDropdown::Category, tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.emoji_menu_index, 1);
    send(&mut rt, key(Key::End));
    assert_eq!(rt.state.search.emoji_menu_index, 7);
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.search.emoticon_category,
        crate::kaomoji::EmoticonCategory::ClassicAscii
    );
}

#[test]
fn emoticon_all_results_demote_classic_ascii_to_the_end() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| s.set_scope(Scope::Emoji, tx));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Tab));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.emoji_tab, crate::emoji::EmojiTab::Emoticons);
    assert_eq!(
        rt.state.search.emoticon_category,
        crate::kaomoji::EmoticonCategory::All
    );

    let classic: std::collections::HashSet<&str> = crate::kaomoji::EMOTICONS
        .iter()
        .filter(|e| e.category == crate::kaomoji::EmoticonCategory::ClassicAscii)
        .map(|e| e.id)
        .collect();
    assert!(!classic.is_empty());
    let results = &rt.state.search.results;
    assert_eq!(results.len(), crate::kaomoji::EMOTICONS.len());
    let is_classic = |row: &crate::model::ResultRow| {
        row.id
            .strip_prefix("emoticon:")
            .is_some_and(|id| classic.contains(id))
    };
    assert!(
        !is_classic(&results[0]),
        "first result is not classic ASCII"
    );
    assert!(
        is_classic(results.last().expect("nonempty results")),
        "last result is classic ASCII"
    );
    let first_classic = results.iter().position(&is_classic).unwrap();
    assert!(
        results[..first_classic].iter().all(|row| !is_classic(row)),
        "no classic entry before the classic block"
    );
    assert!(
        results[first_classic..].iter().all(&is_classic),
        "classic entries form one trailing block"
    );
}

#[test]
fn emoji_tab_and_category_switches_apply_results_synchronously() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.visible = true;
        s.set_scope(Scope::Emoji, tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.emoji_tab, crate::emoji::EmojiTab::Emoji);
    let emoji_len = rt.state.search.results.len();
    assert!(emoji_len > 100, "emoji catalogue loaded");

    // Attach a search service that never delivers: any async recompute would leave the results
    // stale, so this proves the switches compute inline (the real app has a live worker).
    rt.update(|s, _| {
        s.search.service = Some(crate::search::worker::SearchService::detached());
    });

    // Simulate an in-flight async recompute(false) (the pin / skin-tone path): request_async
    // records the current row id as pending_selection and marks the search pending. A reset
    // recompute must drop that bookkeeping so a later non-reset recompute cannot resurrect a
    // stale row id.
    rt.update(|s, _| s.recompute(false));
    assert!(rt.state.search.pending, "async recompute is in flight");
    assert!(
        rt.state.search.pending_selection.is_some(),
        "pending selection recorded by the in-flight async recompute"
    );

    rt.update(|s, tx| s.set_emoji_tab(crate::emoji::EmojiTab::Emoticons, tx));
    assert_eq!(rt.state.search.emoji_tab, crate::emoji::EmojiTab::Emoticons);
    assert!(
        rt.state.search.pending_selection.is_none(),
        "reset recompute clears the interrupted async search's pending selection"
    );
    assert!(
        !rt.state.search.pending,
        "sync recompute clears the pending flag"
    );
    assert_eq!(
        rt.state.search.results.len(),
        crate::kaomoji::EMOTICONS.len(),
        "tab switch applies emoticon results in the same update"
    );
    assert!(
        rt.state
            .search
            .results
            .iter()
            .all(|r| r.id.starts_with("emoticon:")),
        "no stale emoji rows after the switch"
    );

    rt.update(|s, tx| s.set_emoticon_category(crate::kaomoji::EmoticonCategory::Happy, tx));
    let happy: std::collections::HashSet<&str> = crate::kaomoji::EMOTICONS
        .iter()
        .filter(|e| e.category == crate::kaomoji::EmoticonCategory::Happy)
        .map(|e| e.id)
        .collect();
    assert!(!rt.state.search.results.is_empty());
    assert!(
        rt.state.search.results.len() < crate::kaomoji::EMOTICONS.len(),
        "category filter narrows results inline"
    );
    assert!(
        rt.state.search.results.iter().all(|r| r
            .id
            .strip_prefix("emoticon:")
            .is_some_and(|id| happy.contains(id))),
        "every result belongs to the newly selected category"
    );

    rt.update(|s, tx| s.set_emoji_tab(crate::emoji::EmojiTab::Emoji, tx));
    assert_eq!(
        rt.state.search.results.len(),
        emoji_len,
        "switching back restores the emoji catalogue inline"
    );
}

#[test]
fn emoji_scroll_metrics_use_active_tab_geometry() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| s.set_scope(Scope::Emoji, tx));
    rt.frame(1.0 / 60.0);

    // Emoji tab: estimate must use 9 columns of 64 px tiles.
    rt.update(|s, _| s.scroll.list.reset());
    let (emoji_max, emoji_viewport) = view::list_scroll_metrics(&rt.state);
    let emoji_rows = crate::emoji::grid_rows(
        rt.state.search.results.len(),
        rt.state.emoji_pinned_count(),
        crate::emoji::GRID_COLUMNS,
    );
    let emoji_content: f32 = emoji_rows
        .iter()
        .map(|row| {
            if row.header.is_some() {
                crate::emoji::GRID_HEADER_HEIGHT
            } else {
                crate::emoji::GRID_TILE_HEIGHT
            }
        })
        .sum::<f32>()
        + 12.0;
    assert!(
        (emoji_max - (emoji_content - emoji_viewport).max(0.0)).abs() < 0.01,
        "emoji tab estimate uses emoji grid geometry"
    );

    // Emoticons tab: same estimate path must use 3 columns of 48 px tiles.
    send(&mut rt, key(Key::Tab));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.emoji_tab, crate::emoji::EmojiTab::Emoticons);
    rt.update(|s, _| s.scroll.list.reset());
    let (emoticon_max, emoticon_viewport) = view::list_scroll_metrics(&rt.state);
    let emoticon_rows = crate::emoji::grid_rows(
        rt.state.search.results.len(),
        rt.state.emoji_pinned_count(),
        crate::emoji::EMOTICON_GRID_COLUMNS,
    );
    let emoticon_content: f32 = emoticon_rows
        .iter()
        .map(|row| {
            if row.header.is_some() {
                crate::emoji::GRID_HEADER_HEIGHT
            } else {
                crate::emoji::EMOTICON_TILE_HEIGHT
            }
        })
        .sum::<f32>()
        + 12.0;
    assert!(
        (emoticon_max - (emoticon_content - emoticon_viewport).max(0.0)).abs() < 0.01,
        "emoticon tab estimate uses emoticon grid geometry, not the emoji constants"
    );
}

#[test]
fn emoji_grid_and_dropdown_hover_switches_do_not_flash() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "em ");
    settle(&mut rt);

    // Emoji grid tiles (rest fill is veil(0.028), selected fill is selection_tint()).
    let e0 = format!(
        "emoji-cell-{}",
        rt.state.search.results[0].id.replace(':', "-")
    );
    let e1 = format!(
        "emoji-cell-{}",
        rt.state.search.results[1].id.replace(':', "-")
    );
    let (x0, y0) = rt.find(&e0).unwrap();
    let (x1, y1) = rt.find(&e1).unwrap();
    rt.pointer_move(x0, y0);
    settle(&mut rt);
    rt.pointer_move(x1, y1);
    let mut saw_tile = false;
    for frame in 0..20 {
        rt.frame(1.0 / 60.0);
        if let Some(el) = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(e0.as_str()))
        {
            saw_tile = true;
            assert_eq!(
                el.effective_fill,
                Some(el.fill),
                "frame {frame} deselected emoji tile must not blend hover_fill over fill"
            );
        }
    }
    assert!(saw_tile, "never inspected painted emoji tile {e0}");

    // Emoji category dropdown options.
    tap_key(&mut rt, "emoji-category-button");
    settle(&mut rt);
    let (dx0, dy0) = rt.find("emoji-category-0").unwrap();
    let (dx1, dy1) = rt.find("emoji-category-1").unwrap();
    rt.pointer_move(dx0, dy0);
    settle(&mut rt);
    rt.pointer_move(dx1, dy1);
    let mut saw_opt = false;
    for frame in 0..20 {
        rt.frame(1.0 / 60.0);
        for key in ["emoji-category-0", "emoji-category-1"] {
            if let Some(el) = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key))
                && el.fill.a > 0.0
            {
                saw_opt = true;
                assert_eq!(
                    el.effective_fill,
                    Some(el.fill),
                    "frame {frame} {key} must not blend hover_fill over fill"
                );
            }
        }
    }
    assert!(saw_opt, "never inspected painted emoji dropdown option");
}

#[test]
fn emoji_scope_enter_and_exit_avoid_stale_rows_with_detached_worker() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.visible = true;
        s.search.service = Some(crate::search::worker::SearchService::detached());
    });

    // Entering Scope::Emoji computes inline so dashboard rows are never left stale.
    rt.update(|s, tx| s.set_scope(Scope::Emoji, tx));
    assert_eq!(rt.state.search.scope, Scope::Emoji);
    assert!(!rt.state.search.pending);
    assert!(rt.state.search.results.len() > 100);
    assert!(
        rt.state
            .search
            .results
            .iter()
            .all(|r| r.kind == crate::model::RowKind::Emoji)
    );

    // Exiting via back_to_all computes the empty root dashboard inline instead of handing
    // ~2k emoji rows to results-list while waiting on an async search.
    rt.update(|s, tx| s.back_to_all(tx));
    assert_eq!(rt.state.search.scope, Scope::All);
    assert!(!rt.state.search.pending);
    assert!(
        rt.state
            .search
            .results
            .iter()
            .all(|r| r.kind != crate::model::RowKind::Emoji)
    );
    assert!(!rt.state.search.results.is_empty());

    // Leaving Scope::Emoji for an async scope clears stale emoji rows immediately.
    rt.update(|s, tx| s.set_scope(Scope::Emoji, tx));
    assert!(rt.state.search.results.len() > 100);
    rt.update(|s, tx| s.set_scope(Scope::Clipboard, tx));
    assert_eq!(rt.state.search.scope, Scope::Clipboard);
    assert!(rt.state.search.pending);
    assert!(rt.state.search.results.is_empty());
    assert!(rt.state.search.entries.is_empty());
}

#[test]
fn emoji_context_menu_ctrl_k_opens_drawer_menu_key_opens_and_footer_matches() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "em ");
    settle(&mut rt);

    // Menu key and Shift+F10 both open the context menu via active_descendant on the tile.
    send(&mut rt, key(Key::ContextMenu));
    assert!(rt.state.overlays.context_menu.is_some());
    assert!(rt.find("context-menu").is_some());

    // Footer reflects context-menu navigation hints instead of normal emoji shortcuts.
    let footer_text: String = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.contains("footer"))
        .filter_map(|e| e.text)
        .collect::<Vec<_>>()
        .join(" | ");
    assert!(
        footer_text.contains("Close menu"),
        "expected Close menu hint in footer, got: {footer_text}"
    );
    assert!(
        footer_text.contains("Ctrl+K") && footer_text.contains("Actions"),
        "expected Ctrl+K Actions hint in footer, got: {footer_text}"
    );
    assert!(
        !footer_text.contains("Emoticons"),
        "emoji tab hint must not appear while context menu is open: {footer_text}"
    );
    assert!(
        !footer_text.contains("Category"),
        "category hint must not appear while context menu is open: {footer_text}"
    );
    assert!(
        !footer_text.contains("Tone"),
        "tone hint must not appear while context menu is open: {footer_text}"
    );

    // Escape closes and Shift+F10 reopens.
    send(&mut rt, key(Key::Escape));
    assert!(rt.state.overlays.context_menu.is_none());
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
    assert!(rt.state.overlays.context_menu.is_some());

    // Ctrl+K switches cleanly from the emoji context menu to the mounted Action Drawer.
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.overlays.context_menu.is_none());
    assert!(rt.state.overlays.panel_open);
    assert!(rt.find("action-panel").is_some());
    assert_eq!(rt.presented_focus_key(), Some("panel-filter"));
}
