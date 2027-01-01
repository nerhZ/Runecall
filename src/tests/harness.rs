use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use rune::{Env, Key, KeyEvent, Mods, Runtime};

use crate::app::{AppState, StateInit, StatePaths};
use crate::clipboard::ClipboardStore;
use crate::fixtures;
use crate::model::{Catalog, LocalPrefs, Settings, WindowEntry};
use crate::platform::fake::FakeHost;
use crate::theme;
use crate::usage::Usage;
use crate::view;

pub(super) fn state_with(host: FakeHost, windows: Vec<WindowEntry>) -> (AppState, FakeHost) {
    state_with_paths(host, windows, StatePaths::default())
}

pub(super) fn state_with_paths(
    host: FakeHost,
    windows: Vec<WindowEntry>,
    paths: StatePaths,
) -> (AppState, FakeHost) {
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
        paths,
        paused: false,
        startup_warning: None,
        boot_tasks_pending: false,
        config_issues: Vec::new(),
        settings: Settings::default(),
        local: LocalPrefs::default(),
        search_service: None,
        live_eval_service: None,
        weather_service: None,
        icons: HashMap::new(),
        timers: crate::timers::TimerState::default(),
        timer_service: None,
        settings_window: None,
        preview_window: Some(rune::WindowHandle::new(crate::file_preview_window::KEY)),
    });
    fixtures::apply_demo(&mut state);
    state.catalog.windows = windows;
    state.recompute(true);
    state.refresh_overlays();
    (state, host)
}

pub(super) fn runtime() -> (Runtime<AppState>, FakeHost) {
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
    rt.on_key = Some(crate::app::handle_app_key);
    rt.frame(0.0);
    (rt, host)
}

pub(super) fn key(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        mods: Mods::NONE,
    }
}

pub(super) fn with_mods(key: Key, mods: Mods) -> KeyEvent {
    KeyEvent { key, mods }
}

pub(super) fn ctrl() -> Mods {
    Mods {
        ctrl: true,
        cmd: true,
        ..Mods::NONE
    }
}

pub(super) fn shift_tab() -> KeyEvent {
    with_mods(
        Key::Tab,
        Mods {
            shift: true,
            ..Mods::NONE
        },
    )
}

pub(super) fn ctrl_shift_tab() -> KeyEvent {
    with_mods(
        Key::Tab,
        Mods {
            ctrl: true,
            cmd: true,
            shift: true,
            ..Mods::NONE
        },
    )
}

pub(super) fn send(rt: &mut Runtime<AppState>, ev: KeyEvent) {
    rt.key(ev);
    rt.frame(1.0 / 60.0);
}

pub(super) fn paste(rt: &mut Runtime<AppState>, text: &str) {
    rt.paste(text);
    rt.frame(1.0 / 60.0);
}

pub(super) fn settle(rt: &mut Runtime<AppState>) {
    for _ in 0..30 {
        if !rt.frame(1.0 / 60.0) {
            break;
        }
    }
}

pub(super) fn tap_key(rt: &mut Runtime<AppState>, name: &str) {
    let (x, y) = rt
        .find(name)
        .unwrap_or_else(|| panic!("missing keyed element {name}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

pub(super) fn right_click_key(rt: &mut Runtime<AppState>, name: &str) -> (f32, f32) {
    let (x, y) = rt
        .find(name)
        .unwrap_or_else(|| panic!("missing keyed element {name}"));
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1.0 / 60.0);
    (x, y)
}

pub(super) fn element_paths_for_key(rt: &Runtime<AppState>, key: &str) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|element| !element.exiting && element.key.as_deref() == Some(key))
        .map(|element| element.path)
        .collect()
}

pub(super) fn result_row_layout_key(rt: &Runtime<AppState>, row_id: &str) -> String {
    let index = rt
        .state
        .search
        .entries
        .iter()
        .position(|entry| {
            matches!(
                entry,
                crate::app::ListEntry::Row(row_index)
                    if rt.state.search.results.get(*row_index).is_some_and(|row| row.id == row_id)
            )
        })
        .unwrap_or_else(|| panic!("missing result row {row_id}"));
    format!("list-{index}")
}
