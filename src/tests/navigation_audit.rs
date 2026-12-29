use super::*;

// === Item 10 navigation audit: regression tests for probed arrow behavior ===

#[test]
fn emoji_mode_tabs_arrow_keys_switch_tabs() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "em ");
    // Roving arrow movement on the mode tab strip auto-activates the focused tab
    // (framework default for role="tab" items) and set_emoji_tab returns focus to the query.
    rt.update(|_, tx| tx.focus("emoji-tab-emoji", false));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("emoji-tab-emoji"));
    send(&mut rt, key(Key::Right));
    assert_eq!(rt.state.search.emoji_tab, crate::emoji::EmojiTab::Emoticons);
    assert_eq!(rt.presented_focus_key(), Some("query"));
    rt.update(|_, tx| tx.focus("emoji-tab-emoticons", false));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Left));
    assert_eq!(rt.state.search.emoji_tab, crate::emoji::EmojiTab::Emoji);
    assert_eq!(rt.presented_focus_key(), Some("query"));
    // Manual activation: Enter on a focused inactive pill switches the tab.
    rt.update(|_, tx| tx.focus("emoji-tab-emoticons", false));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.emoji_tab, crate::emoji::EmojiTab::Emoji);
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.search.emoji_tab, crate::emoji::EmojiTab::Emoticons);
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn eval_history_arrow_keys_move_between_entries() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        for (i, q) in ["2+2", "3*3", "4*4"].iter().enumerate() {
            s.eval.history.record_raw(
                crate::eval::EvalModule::Math,
                q,
                q,
                "4",
                "4",
                s.now + i as u64,
            );
        }
    });
    rt.update(|s, tx| s.open_subview(SubView::EvalHistory, tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("eval-hist-0"));
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.presented_focus_key(), Some("eval-hist-1"));
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.presented_focus_key(), Some("eval-hist-2"));
    send(&mut rt, key(Key::Up));
    assert_eq!(rt.presented_focus_key(), Some("eval-hist-1"));
}

#[test]
fn emoticon_grid_arrow_keys_move_by_row() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "em ");
    rt.update(|s, _| s.search.emoji_tab = crate::emoji::EmojiTab::Emoticons);
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.search.results.is_empty());
    assert_eq!(rt.state.search.selected, 0);
    send(&mut rt, key(Key::Right));
    assert_eq!(rt.state.search.selected, 1);
    // Emoticon grids render 3 columns, so Down moves by one row of three.
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.search.selected, 4);
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.search.selected, 7);
    send(&mut rt, key(Key::Up));
    assert_eq!(rt.state.search.selected, 4);
}

#[test]
fn action_panel_arrow_keys_move_selection() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "visual code");
    rt.update(|s, _| {
        let end = s.search.query.text.len();
        s.search.query.anchor = end;
        s.search.query.focus = end;
    });
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Right));
    assert!(rt.state.overlays.panel_open);
    assert_eq!(rt.presented_focus_key(), Some("panel-filter"));
    // The panel is a combobox: the filter keeps focus while arrows move the selection.
    let start = rt.state.overlays.panel_selected;
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.overlays.panel_selected, start + 1);
    assert_eq!(rt.presented_focus_key(), Some("panel-filter"));
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.overlays.panel_selected, start + 2);
    send(&mut rt, key(Key::Up));
    assert_eq!(rt.state.overlays.panel_selected, start + 1);
}

#[test]
fn settings_overlay_arrow_keys_move_through_controls() {
    let (mut rt, _host) = runtime();
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("toggle-startup"));
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.presented_focus_key(), Some("toggle-clipboard"));
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.presented_focus_key(), Some("toggle-ocr-images"));
    send(&mut rt, key(Key::Up));
    assert_eq!(rt.presented_focus_key(), Some("toggle-clipboard"));
}

#[test]
fn clipboard_scope_arrow_keys_move_selection() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "cargo");
    rt.update(|s, tx| s.set_scope(Scope::Clipboard, tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.search.results.is_empty());
    let start = rt.state.search.selected;
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.search.selected, start + 1);
    send(&mut rt, key(Key::Up));
    assert_eq!(rt.state.search.selected, start);
}
