//! Runtime-driven UI tests plus state-level checks. These run headlessly against real Rune layout.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use rune::{Env, Key, KeyEvent, Mods, Runtime};

use crate::app::{AppState, StateInit, StatePaths};
use crate::clipboard::ClipboardStore;
use crate::fixtures;
use crate::model::{Catalog, LaunchTarget, NoticeTone, RowKind, Scope, WindowEntry};
use crate::platform::ClipboardCommand;
use crate::platform::fake::FakeHost;
use crate::theme;
use crate::usage::Usage;
use crate::view;

fn state_with(host: FakeHost, windows: Vec<WindowEntry>) -> (AppState, FakeHost) {
    let store = Arc::new(ClipboardStore::new(Vec::new()));
    let paused_signal = Arc::new(AtomicBool::new(false));
    let visible_signal = Arc::new(AtomicBool::new(false));
    let mut state = AppState::new(StateInit {
        host: Box::new(host.clone()),
        clipboard: store,
        paused_signal,
        visible_signal,
        catalog: Catalog::default(),
        usage: Usage::default(),
        paths: StatePaths::default(),
        paused: false,
        startup_warning: None,
        config_issues: Vec::new(),
    });
    fixtures::apply_demo(&mut state);
    state.windows = windows;
    state.recompute(true);
    (state, host)
}

fn runtime() -> (Runtime<AppState>, FakeHost) {
    let host = FakeHost::with_windows(fixtures::demo_windows());
    let (state, host) = state_with(host, fixtures::demo_windows());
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
    (rt, host)
}

fn key(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        mods: Mods::NONE,
    }
}

fn with_mods(key: Key, mods: Mods) -> KeyEvent {
    KeyEvent { key, mods }
}

fn send(rt: &mut Runtime<AppState>, ev: KeyEvent) {
    rt.key(ev);
    rt.frame(1.0 / 60.0);
}

fn paste(rt: &mut Runtime<AppState>, text: &str) {
    rt.paste(text);
    rt.frame(1.0 / 60.0);
}

fn tap_key(rt: &mut Runtime<AppState>, name: &str) {
    let (x, y) = rt
        .find(name)
        .unwrap_or_else(|| panic!("missing keyed element {name}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

#[test]
fn typing_filters_and_enter_launches_selected_app() {
    let (mut rt, host) = runtime();
    assert_eq!(rt.presented_focus_key(), Some("query"));
    paste(&mut rt, "code");
    assert_eq!(rt.state.query.text, "code");
    assert_eq!(rt.state.results[0].title, "Visual Studio Code");
    assert!(!rt.state.results[0].spans.is_empty());

    send(&mut rt, key(Key::Enter));
    assert_eq!(host.launches().len(), 1);
    match &host.launches()[0] {
        LaunchTarget::Shortcut(path) => {
            assert!(path.to_string_lossy().ends_with("Visual Studio Code.lnk"))
        }
        other => panic!("unexpected launch target {other:?}"),
    }
    assert!(!rt.state.visible);
    assert!(!host.is_visible());
    // Launching records usage in memory.
    assert!(rt.state.usage.count("app:visual-studio-code") >= 15);
}

#[test]
fn arrows_move_selection_and_enter_switches_window() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "code");
    assert_eq!(rt.state.selected, 0);
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.selected, 1);
    assert_eq!(rt.state.results[1].kind, RowKind::Window);
    send(&mut rt, key(Key::Up));
    assert_eq!(rt.state.selected, 0);
    send(&mut rt, key(Key::Up));
    assert_eq!(
        rt.state.selected,
        rt.state.results.len() - 1,
        "Up wraps to the end"
    );
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.selected, 0, "Down wraps back to the top");
    send(&mut rt, key(Key::Down));
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.focused_windows(), vec![0x10a4]);
    assert!(host.launches().is_empty());
    assert!(!rt.state.visible);
}

#[test]
fn scope_switching_copy_and_typed_urls() {
    let (mut rt, host) = runtime();
    // Tab → Windows, Tab → Clipboard, Shift+Tab back to Windows.
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.state.scope, Scope::Windows);
    assert!(
        rt.state
            .results
            .iter()
            .all(|row| row.kind == RowKind::Window)
    );
    assert!(rt.find("clip-preview").is_none());

    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.state.scope, Scope::Clipboard);
    assert_eq!(rt.state.results[0].id, "clip-demo-1");
    assert!(
        rt.find("clip-preview").is_some(),
        "selected clipboard row shows preview strip"
    );
    assert_eq!(
        rt.presented_focus_key(),
        Some("query"),
        "Tab keeps typing focus"
    );

    send(&mut rt, with_mods(Key::Tab, Mods::SHIFT));
    assert_eq!(rt.state.scope, Scope::Windows);
    // Ctrl+1 returns to All, and typing still goes to the query.
    send(&mut rt, with_mods(Key::Command('1'), Mods::CMD));
    assert_eq!(rt.state.scope, Scope::All);
    paste(&mut rt, "github.com/rust-lang");
    assert_eq!(rt.state.results[0].kind, RowKind::Url);
    assert_eq!(rt.state.results[0].title, "github.com/rust-lang");
    send(&mut rt, key(Key::Enter));
    match &host.launches()[0] {
        LaunchTarget::Url(url) => assert_eq!(url, "https://github.com/rust-lang"),
        other => panic!("unexpected launch target {other:?}"),
    }
    assert!(!rt.state.visible);
}

#[test]
fn clipboard_copy_promotes_entry_and_ctrl_delete_removes_selection() {
    let (mut rt, host) = runtime();
    send(&mut rt, with_mods(Key::Command('3'), Mods::CMD));
    assert_eq!(rt.state.scope, Scope::Clipboard);
    assert_eq!(rt.state.results[0].id, "clip-demo-1");
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        host.copied(),
        vec!["cargo test --workspace --all-targets".to_owned()]
    );
    assert_eq!(host.clipboard_commands(), vec![ClipboardCommand::Persist]);
    assert!(!rt.state.visible);
    assert!(rt.state.clipboard.promote("clip-demo-3", rt.state.now));

    // Fresh runtime for deletion behavior.
    let (mut rt, host) = runtime();
    send(&mut rt, with_mods(Key::Command('3'), Mods::CMD));
    paste(&mut rt, "cargo");
    assert_eq!(rt.state.results[0].id, "clip-demo-1");
    assert!(!rt.state.results.is_empty());
    send(&mut rt, key(Key::Left));
    send(&mut rt, key(Key::Delete));
    assert_eq!(
        rt.state.query.text, "carg",
        "plain Delete edits text instead of removing a row"
    );
    assert_eq!(rt.state.clipboard.len(), 5);
    send(&mut rt, with_mods(Key::Delete, Mods::CMD));
    assert_eq!(rt.state.clipboard.len(), 4);
    assert!(
        rt.state
            .clipboard
            .read()
            .entries
            .iter()
            .all(|c| c.id != "clip-demo-1")
    );
    assert_eq!(rt.state.query.text, "carg");
    assert_eq!(host.clipboard_commands(), vec![ClipboardCommand::Persist]);
    assert!(rt.state.visible, "deleting an entry keeps the deck open");
    assert_eq!(
        rt.state.notice.as_ref().map(|n| n.tone),
        Some(NoticeTone::Success)
    );
    assert!(rt.find("notice").is_some());
}

#[test]
fn calculator_runs_inline_and_copies_formatted_result() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "sqrt(144)+2^3");
    assert_eq!(rt.state.results[0].kind, RowKind::Calculator);
    assert_eq!(rt.state.results[0].title, "20");
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.copied(), vec!["20".to_owned()]);
    assert!(!rt.state.visible);

    // Explicit mode with an error shows an empty state instead of crashing or copying.
    let (mut rt, host) = runtime();
    paste(&mut rt, "=1/0");
    assert!(rt.state.results.is_empty());
    assert_eq!(rt.state.calc_error.as_deref(), Some("Division by zero"));
    assert!(rt.find("empty").is_some());
    send(&mut rt, key(Key::Enter));
    assert!(host.copied().is_empty());
    assert!(rt.state.visible, "Enter on an empty list does nothing");
}

#[test]
fn launch_failure_reopens_with_inline_error_and_keeps_query() {
    let (mut rt, host) = runtime();
    host.set_launch_error(Some("The system cannot find the file specified."));
    paste(&mut rt, "deploy");
    assert_eq!(rt.state.results[0].title, "Deploy blog");
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.visible, "failed launch keeps the deck open");
    assert!(host.is_visible());
    assert_eq!(rt.state.query.text, "deploy");
    let notice = rt.state.notice.as_ref().expect("error notice");
    assert_eq!(notice.tone, NoticeTone::Error);
    assert!(notice.text.contains("Could not launch"));
    assert!(notice.text.contains("cannot find the file"));
    assert!(rt.find("notice").is_some());
}

#[test]
fn clear_history_modal_cancels_with_escape_and_confirms_with_button() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "clear");
    assert_eq!(rt.state.results[0].title, "Clear clipboard history…");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.modal, crate::model::Modal::ClearClipboard);
    assert!(rt.find("clear-dialog").is_some());
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.presented_focus_key(),
        Some("modal-cancel"),
        "Cancel is focused when the modal opens"
    );

    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.modal, crate::model::Modal::None);
    assert!(rt.find("clear-dialog").is_none());
    assert!(rt.state.visible, "Escape closes only the modal");
    assert_eq!(
        rt.presented_focus_key(),
        Some("query"),
        "focus returns to search after modal dismissal"
    );

    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, crate::model::Modal::ClearClipboard);
    tap_key(&mut rt, "modal-clear");
    assert_eq!(rt.state.modal, crate::model::Modal::None);
    assert!(rt.state.clipboard.is_empty());
    assert_eq!(host.clipboard_commands(), vec![ClipboardCommand::Persist]);
    let notice = rt.state.notice.as_ref().expect("success notice");
    assert!(
        notice.text.contains("Cleared 5 clipboard entries"),
        "notice: {}",
        notice.text
    );
    assert!(rt.state.visible);
    assert_eq!(rt.presented_focus_key(), Some("query"));
    assert!(rt.find("empty").is_some() || rt.state.results.iter().all(|r| r.id != "clear"));
}

#[test]
fn modal_cancel_button_restores_search_focus() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "clear");
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    tap_key(&mut rt, "modal-cancel");
    assert_eq!(rt.state.modal, crate::model::Modal::None);
    assert!(rt.state.clipboard.len() == 5);
    assert!(rt.state.visible);
    assert_eq!(rt.presented_focus_key(), Some("query"));
    // Typing continues in the same query.
    send(&mut rt, key(Key::Backspace));
    assert_eq!(rt.state.query.text, "clea");
}

#[test]
fn clicking_the_scrim_outside_the_modal_dismisses_it() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "clear");
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("clear-dialog").is_some());
    // A point inside the card but well outside the centred dialog.
    rt.pointer_down(90.0, 110.0);
    rt.pointer_up(90.0, 110.0);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, crate::model::Modal::None);
    assert!(rt.find("clear-dialog").is_none());
    assert!(rt.state.visible, "dismissing the modal keeps the deck open");
    assert_eq!(
        rt.state.clipboard.len(),
        5,
        "outside click cancels instead of confirming"
    );
}

#[test]
fn os_window_close_resets_state_so_the_next_summon_reopens() {
    let (mut rt, host) = runtime();
    host.set_defer_entrance(true);
    rt.update(|s, tx| {
        s.on_window_focus(true, tx);
        crate::app::on_window_closed(s, tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(
        !rt.state.visible,
        "the next hotkey press must open, not toggle a stale visible flag"
    );
    assert_eq!(rt.state.modal, crate::model::Modal::None);

    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(host.entrance_requests(), 1);
    rt.update(|s, _tx| s.begin_entrance());
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("query"));
    paste(&mut rt, "edge");
    assert_eq!(rt.state.query.text, "edge");
}

#[test]
fn pause_toggle_is_instant_and_updates_action_label() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "pause");
    assert_eq!(rt.state.results[0].title, "Pause clipboard history");
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.visible, "management actions keep the deck open");
    assert!(rt.state.paused);
    assert!(
        rt.state
            .paused_signal
            .load(std::sync::atomic::Ordering::SeqCst)
    );
    assert_eq!(rt.state.results[0].title, "Resume clipboard history");
    assert_eq!(rt.state.selected, 0);
    assert_eq!(host.clipboard_commands(), vec![ClipboardCommand::Persist]);
    assert!(rt.state.notice.as_ref().unwrap().text.contains("paused"));

    // The same selected slot activates Resume without moving the selection.
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.paused);
    assert!(
        !rt.state
            .paused_signal
            .load(std::sync::atomic::Ordering::SeqCst)
    );
    assert_eq!(rt.state.results[0].title, "Pause clipboard history");
    assert_eq!(
        host.clipboard_commands(),
        vec![ClipboardCommand::Persist, ClipboardCommand::Resume]
    );
}

#[test]
fn pointer_hover_and_tab_click_work_without_breaking_typing() {
    let (mut rt, _host) = runtime();
    let (x, y) = rt.find("row-1").unwrap();
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.selected, 1);

    tap_key(&mut rt, "scope-clipboard");
    assert_eq!(rt.state.scope, Scope::Clipboard);
    assert_eq!(rt.presented_focus_key(), Some("query"));
    paste(&mut rt, "cargo");
    assert_eq!(rt.state.query.text, "cargo");
    assert!(!rt.state.results.is_empty());
    assert_eq!(
        rt.state.results[0].title,
        "cargo test --workspace --all-targets"
    );
    assert_eq!(rt.state.selected, 0, "query edits reset selection");
}

#[test]
fn focus_loss_hides_only_after_the_panel_was_focused() {
    let (mut rt, host) = runtime();
    rt.update(|s, tx| s.on_window_focus(true, tx));
    assert!(rt.state.visible);
    rt.update(|s, tx| s.on_window_focus(false, tx));
    assert!(!rt.state.visible);
    assert!(!host.is_visible());

    // A blur arriving before the panel has ever been focused must not hide it.
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| s.on_window_focus(false, tx));
    assert!(rt.state.visible);
}

#[test]
fn escape_hides_and_show_resets_state_focus_and_entrance() {
    let (mut rt, host) = runtime();
    host.set_defer_entrance(true);
    paste(&mut rt, "terminal");
    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.visible);
    assert!(!host.is_visible());
    rt.frame(1.0 / 60.0);
    assert!(
        rt.find("card").is_none(),
        "hidden deck renders a transparent root only"
    );

    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert!(host.is_visible());
    assert_eq!(host.entrance_requests(), 1);
    assert_eq!(rt.state.query.text, "");
    assert_eq!(rt.state.scope, Scope::All);
    assert!(
        !rt.state.entered,
        "first frame is transparent, entrance is queued by the host"
    );
    assert!(rt.find("card").is_some());
    // The real host schedules this update once the first shown frame commits.
    rt.update(|s, _tx| s.begin_entrance());
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("query"));
    paste(&mut rt, "edge");
    assert_eq!(rt.state.query.text, "edge");
}

#[test]
fn entrance_spring_traverses_intermediate_positions() {
    let host = FakeHost::with_windows(fixtures::demo_windows());
    let (mut state, _) = state_with(host, fixtures::demo_windows());
    state.entered = false;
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
    let before = rt.presented("card").expect("card laid out").0[1];
    rt.update(|s, _tx| s.begin_entrance());
    let mut positions = Vec::new();
    for _ in 0..90 {
        rt.frame(1.0 / 120.0);
        positions.push(rt.presented("card").expect("card laid out").0[1]);
    }
    let after = *positions.last().unwrap();
    assert!(
        (before - after - theme::ENTRANCE_LIFT).abs() < 0.6,
        "card rises by the entrance lift: before={before}, after={after}"
    );
    let intermediate = positions
        .iter()
        .filter(|&&y| y > after + 0.5 && y < before - 0.5)
        .count();
    assert!(
        intermediate >= 3,
        "spring passes through intermediate positions: {positions:?}"
    );
}

#[test]
fn show_refreshes_window_list_from_host_snapshot() {
    let host = FakeHost::with_windows(Vec::new());
    let (state, host) = state_with(host, Vec::new());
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
    rt.update(|s, tx| s.hide(tx));
    rt.frame(1.0 / 60.0);
    // The host's window list changed after the fixture state was built; the next open must see it.
    host.set_windows(vec![
        WindowEntry {
            hwnd: 0x77,
            title: "Live Window — Editor".into(),
            app: "Editor".into(),
            minimized: false,
        },
        WindowEntry {
            hwnd: 0x78,
            title: "Minimized Docs".into(),
            app: "Browser".into(),
            minimized: true,
        },
    ]);
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.window_count, 2);
    rt.update(|s, _tx| s.begin_entrance());
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.state.scope, Scope::Windows);
    assert_eq!(rt.state.results.len(), 2);
    assert_eq!(rt.state.results[0].title, "Live Window — Editor");
    assert!(rt.state.results[1].subtitle.contains("Minimized"));
}

#[test]
fn clipboard_pause_persists_settings_and_syncs_tray_menu() {
    use crate::app::StatePaths;

    let dir = tempfile::tempdir().unwrap();
    let settings_path = dir.path().join("config.toml");
    let host = FakeHost::with_windows(fixtures::demo_windows());
    let (mut state, host) = state_with(host, fixtures::demo_windows());
    state.hotkey = "ctrl+alt+space".into();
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
    assert!(rt.state.paused);
    assert_eq!(host.tray_syncs(), vec![true]);
    let raw = std::fs::read_to_string(&settings_path).unwrap();
    assert!(raw.contains("clipboard_history = false"), "raw: {raw}");
    assert!(
        raw.contains("hotkey = \"ctrl+alt+space\""),
        "custom hotkey is preserved: {raw}"
    );

    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.paused);
    assert_eq!(host.tray_syncs(), vec![true, false]);
    let raw = std::fs::read_to_string(&settings_path).unwrap();
    assert!(raw.contains("clipboard_history = true"));
    assert!(raw.contains("hotkey = \"ctrl+alt+space\""));
}

#[test]
fn tray_toggle_stays_hidden_and_tray_clear_opens_confirmation() {
    let (mut rt, host) = runtime();
    rt.update(|s, tx| s.hide(tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.visible);

    rt.update(|s, tx| s.tray_toggle_clipboard(tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.paused);
    assert!(
        !rt.state.visible,
        "tray pause toggle does not pop the overlay open"
    );
    assert!(!host.is_visible());
    assert_eq!(host.tray_syncs(), vec![true]);

    rt.update(|s, tx| s.tray_clear_clipboard(tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert!(host.is_visible());
    assert_eq!(rt.state.scope, Scope::Clipboard);
    assert_eq!(rt.state.modal, crate::model::Modal::ClearClipboard);
    assert!(rt.find("clear-dialog").is_some());
    assert_eq!(rt.presented_focus_key(), Some("modal-cancel"));
}

#[test]
fn clipboard_capture_updates_an_open_overlay() {
    use crate::model::ClipEntry;

    let (mut rt, _host) = runtime();
    send(&mut rt, with_mods(Key::Command('3'), Mods::CMD));
    assert_eq!(rt.state.clipboard_count, 5);
    rt.update(|s, _tx| {
        s.clipboard.upsert(
            "clip-live".into(),
            "fresh from the clipboard worker".into(),
            s.now,
        );
        s.on_clipboard_changed();
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.clipboard_count, 6);
    assert_eq!(rt.state.results[0].id, "clip-live");
    assert_eq!(rt.state.results.len(), 6);
    let _ = ClipEntry::from_text("x".into(), "y".into(), 1);
}

#[test]
fn accessibility_tree_exposes_search_listbox_options_and_dialog() {
    use rune::a11y::{Node, Role};

    let (mut rt, _host) = runtime();
    rt.frame(1.0 / 30.0);
    let tree = rt.accessibility_tree();
    let roles: Vec<Role> = tree.nodes.iter().map(|(_, node)| node.role()).collect();
    assert!(
        roles.contains(&Role::ListBox),
        "results expose a listbox role"
    );
    let options: Vec<&Node> = tree
        .nodes
        .iter()
        .map(|(_, node)| node)
        .filter(|node| node.role() == Role::ListBoxOption)
        .collect();
    assert!(options.len() >= 5, "rows are exposed as listbox options");
    let selected: Vec<&Node> = options
        .iter()
        .copied()
        .filter(|node| node.is_selected() == Some(true))
        .collect();
    assert_eq!(selected.len(), 1, "exactly one option is reported selected");
    assert!(
        tree.nodes
            .iter()
            .any(|(_, node)| node.role() == Role::TextInput
                && node.label().is_some_and(|l| l.contains("Search apps"))),
        "search field has an accessible label"
    );

    paste(&mut rt, "clear");
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 30.0);
    let tree = rt.accessibility_tree();
    assert!(tree.nodes.iter().any(|(_, node)| {
        node.role() == Role::Dialog
            && node
                .label()
                .is_some_and(|l| l.contains("Clear clipboard history"))
    }));
    assert!(tree.nodes.iter().any(
        |(_, node)| node.role() == Role::Button && node.label().is_some_and(|l| l == "Cancel")
    ));
    assert!(
        tree.nodes
            .iter()
            .any(|(_, node)| node.role() == Role::Button
                && node.label().is_some_and(|l| l == "Clear history"))
    );
}
