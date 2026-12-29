use super::*;

#[test]
fn all_fixture_scenes_render_without_panicking() {
    for (name, scene) in fixtures::SCENES {
        let host = FakeHost::with_windows(fixtures::demo_windows());
        let (mut state, _host) = state_with(host, fixtures::demo_windows());
        scene(&mut state);
        state.visible = true;
        let mut rt = Runtime::new(
            state,
            view::view,
            theme::WINDOW_SIZE,
            Env {
                system_dark: true,
                scale: 2.0,
            },
        );
        let _ = rt.frame(0.0);
        let _ = rt.frame(1.0 / 60.0);
        assert!(
            rt.find("root").is_some(),
            "scene {name} did not render a root"
        );
        if *name == "aero-base" {
            assert!(
                rt.find("aero-base").is_some(),
                "aero-base scene should mount aero-base"
            );
            assert!(
                rt.find("card").is_none(),
                "aero-base scene should omit card chrome"
            );
        } else if *name == "aero-backdrop" {
            assert!(
                rt.find("aero-water").is_some(),
                "aero-backdrop scene should mount aero-water"
            );
            assert!(
                rt.find("card").is_none(),
                "aero-backdrop scene should omit card chrome"
            );
        }
    }
}

#[test]
fn empty_clipboard_keeps_filter_bar_and_returns_to_all() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.clipboard.store.clear();
        s.set_scope(Scope::Clipboard, tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.search.results.is_empty());
    assert!(rt.find("clip-filter-bar").is_some());
    tap_key(&mut rt, "clip-filter-image");
    assert_eq!(rt.state.search.clip_filter, crate::model::ClipFilter::Image);
    assert!(rt.state.search.results.is_empty());
    assert!(
        rt.find("clip-filter-bar").is_some(),
        "empty filtered clipboard must keep the filter bar reachable"
    );
    tap_key(&mut rt, "clip-filter-all");
    assert_eq!(rt.state.search.clip_filter, crate::model::ClipFilter::All);
}

#[test]
fn subview_and_same_scope_switch_reset_action_panel_filter() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "visual");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(rt.state.overlays.panel_open);
    paste(&mut rt, "path");
    assert_eq!(rt.state.overlays.panel_filter.text, "path");
    assert_eq!(rt.state.overlays.panel_actions, vec![PanelAction::CopyPath]);

    rt.update(|s, tx| s.open_settings_window(None, tx));
    assert!(!rt.state.overlays.panel_open);
    assert!(rt.state.overlays.panel_filter.text.is_empty());
    assert_eq!(rt.state.overlays.panel_selected, 0);

    rt.update(|s, tx| {
        s.close_subview(tx);
        s.open_panel(tx);
        s.overlays.panel_filter = rune::TextEdit::new("path");
        s.on_panel_filter_changed(tx);
    });
    assert!(rt.state.overlays.panel_open);
    let scope = rt.state.search.scope;
    rt.update(|s, tx| s.set_scope(scope, tx));
    assert!(!rt.state.overlays.panel_open);
    assert!(rt.state.overlays.panel_filter.text.is_empty());
    assert_eq!(rt.state.overlays.panel_selected, 0);
    assert!(
        rt.state.overlays.panel_actions.len() > 1,
        "panel actions refresh after closing the filtered panel"
    );
}

#[test]
fn timer_action_ticks_other_timers_and_respects_frozen_clock() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.freeze_clock = false;
        s.timers.data = crate::timers::TimerState::default();
        let now = crate::app::now_unix();
        s.now = now;
        s.timers.last_tick = now.saturating_sub(10);
        let _active = s.timers.data.start_countdown("Active", 100, now);
        let paused = s.timers.data.start_countdown("Paused", 100, now).unwrap();
        assert!(s.timers.data.pause(&paused.id));
        s.run_timer_action(crate::timers::TimerAction::Resume { id: paused.id }, tx);
        let active = s
            .timers
            .data
            .timers
            .iter()
            .find(|timer| timer.label == "Active")
            .unwrap();
        assert!(
            active.remaining_secs <= 91,
            "elapsed seconds on other timers must not be dropped, got {}",
            active.remaining_secs
        );
        assert!(s.timers.last_tick >= now);

        s.freeze_clock = true;
        s.timers.last_tick = 123;
        let paused_id = s
            .timers
            .data
            .timers
            .iter()
            .find(|timer| timer.label == "Paused")
            .unwrap()
            .id
            .clone();
        s.run_timer_action(crate::timers::TimerAction::Pause { id: paused_id }, tx);
        assert_eq!(s.timers.last_tick, 123);
    });
}

#[test]
fn background_search_auto_close_restores_query_focus() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "visual");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(rt.state.overlays.panel_open);
    assert!(!rt.state.search.query.focused);
    let generation = rt.state.search_generation_for_test();
    rt.update(|s, tx| {
        s.finish_search(
            generation,
            crate::search::SearchOutput::default(),
            Arc::new(crate::search::SearchSnapshot::default()),
            tx,
        );
    });
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.overlays.panel_open);
    assert!(rt.state.search.query.focused);
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn clip_filter_closes_action_panel_and_restores_query_focus() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "cb ");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(rt.state.overlays.panel_open);
    assert!(!rt.state.search.query.focused);
    rt.update(|s, tx| s.set_clip_filter(crate::model::ClipFilter::Files, tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.overlays.panel_open);
    assert!(rt.state.overlays.panel_filter.text.is_empty());
    assert!(rt.state.search.query.focused);
    assert_eq!(rt.presented_focus_key(), Some("query"));
}
