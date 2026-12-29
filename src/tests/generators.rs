use super::*;

// ---- Phase A: generators, timers, system extras ----------------------------------------------

#[test]
fn generator_results_regenerate_from_action_panel() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "uuid");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Calculator);
    let first = rt.state.search.results[0].title.clone();
    assert_eq!(first.len(), 36);
    assert!(
        rt.state.search.results[0]
            .eval
            .as_ref()
            .unwrap()
            .can_regenerate()
    );

    send(&mut rt, key(Key::Right));
    assert!(rt.state.overlays.panel_open);
    assert!(
        rt.state
            .overlays
            .panel_actions
            .contains(&PanelAction::Regenerate)
    );
    paste(&mut rt, "regen");
    assert_eq!(
        rt.state.overlays.panel_actions,
        vec![PanelAction::Regenerate]
    );
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.overlays.panel_open);
    let second = rt.state.search.results[0].title.clone();
    assert_ne!(first, second);
    assert_eq!(second.len(), 36);

    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(
        host.copied().last().map(String::as_str),
        Some(second.as_str())
    );
}

#[test]
fn timer_query_runs_live_rows_controls_and_notifications() {
    let dir = tempfile::tempdir().unwrap();
    let timers_path = dir.path().join("timers.json");
    let (mut rt, host) = runtime();
    rt.update(|s, _| s.paths.timers = Some(timers_path.clone()));

    paste(&mut rt, "timer 15m tea");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Timer);
    assert_eq!(rt.state.search.results[0].title, "Start timer - 15:00");
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(rt.state.timers.data.timers.len(), 1);
    assert_eq!(rt.state.timers.data.timers[0].remaining_secs, 900);
    assert_eq!(rt.state.timers.data.timers[0].label, "tea");
    let huds = host.huds();
    assert!(
        huds.iter()
            .any(|(title, body)| title == "Timer started" && body.contains("tea"))
    );
    let raw = std::fs::read(&timers_path).unwrap();
    assert!(crate::secure_store::is_encrypted(&raw));

    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].kind, RowKind::Timer);
    assert_eq!(rt.state.search.results[0].title, "15:00");
    assert!(rt.state.search.results[0].subtitle.contains("tea"));
    assert!(rt.state.search.results[0].subtitle.contains("running"));

    // Enter pauses, Enter again resumes.
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.timers.data.timers[0].running);
    assert_eq!(rt.state.search.results[0].enter_hint(), "Resume");
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.timers.data.timers[0].running);

    rt.update(|s, tx| s.advance_timers(10, tx));
    assert_eq!(rt.state.timers.data.timers[0].remaining_secs, 890);
    assert_eq!(rt.state.search.results[0].title, "14:50");

    // Panel controls reset and cancel.
    send(&mut rt, key(Key::Right));
    assert!(
        rt.state
            .overlays
            .panel_actions
            .contains(&PanelAction::TimerReset)
    );
    assert!(
        rt.state
            .overlays
            .panel_actions
            .contains(&PanelAction::TimerCancel)
    );
    assert!(
        rt.state
            .overlays
            .panel_actions
            .contains(&PanelAction::TimerCopyLabel)
    );
    paste(&mut rt, "reset");
    assert_eq!(
        rt.state.overlays.panel_actions,
        vec![PanelAction::TimerReset]
    );
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.timers.data.timers[0].remaining_secs, 900);
    assert!(!rt.state.timers.data.timers[0].running);

    // Resume and complete: notification fires and the timer leaves the list.
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.timers.data.timers[0].running);
    rt.update(|s, tx| s.advance_timers(900, tx));
    assert!(rt.state.timers.data.timers.is_empty());
    let notes = host.notifications();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].0, "Timer complete");
    assert!(notes[0].1.contains("tea"));

    // Pomodoro and stopwatch queries build start rows.
    rt.state.set_query_text("pomodoro 50/10");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Timer);
    assert!(rt.state.search.results[0].title.contains("50:00 / 10:00"));
    rt.state.set_query_text("stopwatch");
    assert_eq!(rt.state.search.results[0].title, "Start stopwatch");
}

#[test]
fn system_extras_confirm_and_execute_through_fake_host() {
    // Hibernate asks for confirmation before calling the host.
    let (mut rt, host) = runtime();
    paste(&mut rt, "hibernate");
    assert_eq!(rt.state.search.results[0].title, "Hibernate");
    send(&mut rt, key(Key::Enter));
    assert!(matches!(
        rt.state.overlays.modal,
        Modal::ConfirmSystem(crate::model::SystemAction::Hibernate)
    ));
    assert_eq!(rt.presented_focus_key(), Some("modal-system-confirm"));
    send(&mut rt, key(Key::Enter));
    assert!(
        host.system_actions()
            .contains(&crate::model::SystemAction::Hibernate)
    );

    // Sign Out also requires confirmation; Escape cancels.
    let (mut rt, host) = runtime();
    paste(&mut rt, "sign out");
    assert_eq!(rt.state.search.results[0].title, "Sign Out");
    send(&mut rt, key(Key::Enter));
    assert!(matches!(
        rt.state.overlays.modal,
        Modal::ConfirmSystem(crate::model::SystemAction::SignOut)
    ));
    send(&mut rt, key(Key::Escape));
    assert!(host.system_actions().is_empty());

    // Keep Awake toggles immediately without a confirmation dialogue.
    let (mut rt, host) = runtime();
    paste(&mut rt, "caffeine");
    assert!(rt.state.search.results[0].title.contains("Keep Awake"));
    send(&mut rt, key(Key::Enter));
    assert!(host.keep_awake());
    assert_eq!(
        host.system_actions(),
        vec![crate::model::SystemAction::ToggleKeepAwake]
    );
    assert!(
        host.huds()
            .iter()
            .any(|(title, _)| title.contains("Keep Awake on"))
    );
    assert!(!rt.state.visible);
}

#[test]
fn markdown_links_only_launch_safe_urls() {
    let (mut rt, host) = runtime();
    rt.update(|s, tx| s.open_markdown_link("javascript:alert(1)", tx));
    assert!(rt.state.visible);
    assert!(host.launches().is_empty());
    rt.update(|s, tx| s.open_markdown_link("https://example.com/docs", tx));
    assert!(!rt.state.visible);
    assert!(matches!(
        host.launches().last(),
        Some(crate::model::LaunchTarget::Url(url)) if url == "https://example.com/docs"
    ));
}

#[test]
fn generator_search_handles_cidr_and_hash_cards() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "192.168.1.10/24");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Calculator);
    assert!(rt.state.search.results[0].title.contains("192.168.1.0/24"));
    assert!(rt.state.search.results[0].title.contains("254"));

    rt.state.set_query_text("hash sha256 hello");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Calculator);
    assert_eq!(
        rt.state.search.results[0].title,
        "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
    );

    rt.update(|s, tx| s.apply_query_prefix("public ip", tx));
    // Live loading placeholder appears until the worker resolves.
    assert!(
        rt.state.search.results[0]
            .eval
            .as_ref()
            .unwrap()
            .is_loading()
    );
    rt.update(|s, _| {
        let result =
            crate::eval::live::public_ip::parse_response("public ip", r#"{"ip":"203.0.113.7"}"#)
                .unwrap();
        s.eval.live = Some(result);
        s.eval.live_intent = Some(crate::eval::live::LiveIntent::PublicIp);
        s.invalidate_snapshot();
        s.set_query_text("public ip");
    });
    assert_eq!(rt.state.search.results[0].title, "203.0.113.7");
}

#[test]
fn gen_catalog_lists_all_generators_and_fills_queries() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "gen");
    assert_eq!(rt.state.search.results.len(), 13);
    assert!(
        rt.state
            .search
            .results
            .iter()
            .all(|r| r.kind == RowKind::Generator)
    );
    assert!(
        rt.state
            .search
            .results
            .iter()
            .all(|r| r.section == crate::model::Section::Generators)
    );
    let titles: Vec<&str> = rt
        .state
        .search
        .results
        .iter()
        .map(|r| r.title.as_str())
        .collect();
    assert_eq!(
        titles,
        vec![
            "UUID v4",
            "UUID v7",
            "Password",
            "Passphrase",
            "Dice roll",
            "Coin flip",
            "Random number",
            "Pick one",
            "Lorem ipsum",
            "Hash SHA-256",
            "Hash MD5",
            "Cron preview",
            "IPv4 CIDR",
        ]
    );
    // Select Password, accept the template, and finish typing a length.
    send(&mut rt, key(Key::Down));
    send(&mut rt, key(Key::Down));
    assert_eq!(
        rt.state.search.results[rt.state.search.selected].title,
        "Password"
    );
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.search.query.text, "password ");
    paste(&mut rt, "24");
    assert_eq!(rt.state.search.query.text, "password 24");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Calculator);
    assert_eq!(rt.state.search.results[0].title.chars().count(), 24);

    // Filtering after `gen` narrows the catalogue.
    rt.state.set_query_text("gen cron");
    assert_eq!(rt.state.search.results.len(), 1);
    assert_eq!(rt.state.search.results[0].title, "Cron preview");
    assert_eq!(
        rt.state.search.results[0].action,
        crate::model::Action::CompleteQuery {
            query: "cron ".to_owned()
        }
    );
}

#[test]
fn randomness_generators_and_url_inspector_work_through_search() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "dice 2d6");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Calculator);
    let total: usize = rt.state.search.results[0].title.parse().unwrap();
    assert!((2..=12).contains(&total));

    rt.state.set_query_text("coin flip");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Calculator);
    assert!(matches!(
        rt.state.search.results[0].title.as_str(),
        "Heads" | "Tails"
    ));

    rt.state.set_query_text("passphrase 5");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Calculator);
    assert_eq!(rt.state.search.results[0].title.split('-').count(), 5);

    rt.state.set_query_text("random 1-1");
    assert_eq!(rt.state.search.results[0].title, "1");

    rt.state.set_query_text("pick tea coffee water");
    assert!(["tea", "coffee", "water"].contains(&rt.state.search.results[0].title.as_str()));

    rt.state
        .set_query_text("inspect https://example.com/path?q=hello+world");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Calculator);
    assert_eq!(rt.state.search.results[0].title, "q = hello world");
    assert_eq!(
        rt.state.search.results[0].subtitle,
        "URL · https · example.com/path"
    );
}

#[test]
fn url_action_panel_inspects_typed_urls_and_date_extras_evaluate() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "https://example.com/path?q=hello+world");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Url);
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    let actions = rt.state.overlays.panel_actions.clone();
    assert!(actions.contains(&PanelAction::InspectUrl));
    let index = actions
        .iter()
        .position(|action| *action == PanelAction::InspectUrl)
        .unwrap();
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.overlays.panel_open);
    assert_eq!(
        rt.state.search.query.text,
        "inspect https://example.com/path?q=hello+world"
    );
    assert_eq!(rt.state.search.results[0].kind, RowKind::Calculator);
    assert_eq!(rt.state.search.results[0].title, "q = hello world");

    rt.state.set_query_text("age 1990-05-01");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Calculator);
    assert!(rt.state.search.results[0].title.contains("years"));

    rt.state.set_query_text("days since 2020-01-01");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Calculator);
    assert!(rt.state.search.results[0].title.ends_with("days"));

    rt.state
        .set_query_text("workdays between 2026-01-01 and 2026-01-31");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Calculator);
    assert_eq!(rt.state.search.results[0].title, "22 workdays");
}

#[test]
fn commands_are_discoverable_and_rank_above_clipboard() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.local.pinned = vec!["clip-demo-2".into()];
        s.clipboard.store.set_pinned(&s.local.pinned);
        s.invalidate_snapshot();
    });
    paste(&mut rt, "my");
    let ip_index = rt
        .state
        .search
        .results
        .iter()
        .position(|r| r.id == "builtin:public-ip")
        .expect("typing my should surface the My IP command");
    assert_eq!(rt.state.search.results[ip_index].title, "My IP");
    assert_eq!(
        rt.state.search.results[ip_index].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::PublicIp)
    );
    let clip_index = rt
        .state
        .search
        .results
        .iter()
        .position(|r| r.kind == RowKind::Clipboard)
        .expect("clipboard matches should still be present");
    assert!(
        ip_index < clip_index,
        "closest command must appear above clipboard results, including pinned clips"
    );

    for _ in 0..ip_index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.search.query.text, "my ip");
    assert!(
        rt.state.search.results[0]
            .eval
            .as_ref()
            .is_some_and(|e| e.is_loading())
    );
    rt.update(|s, _| {
        s.eval.live = Some(
            crate::eval::live::public_ip::parse_response("my ip", r#"{"ip":"203.0.113.7"}"#)
                .unwrap(),
        );
        s.invalidate_snapshot();
        s.set_query_text("my ip");
    });
    assert_eq!(rt.state.search.results[0].title, "203.0.113.7");
    assert!(
        rt.state
            .search
            .results
            .iter()
            .all(|r| r.id != "builtin:public-ip"),
        "exact lookup owns the result once the live card is active"
    );

    for (query, title) in [
        ("tim", "Timer"),
        ("stopw", "Stopwatch"),
        ("pomo", "Pomodoro"),
        ("hib", "Hibernate"),
        ("sign", "Sign Out"),
        ("caffeine", "Keep Awake (Caffeine)"),
    ] {
        let (mut rt, _) = runtime();
        paste(&mut rt, query);
        assert!(
            rt.state.search.results.iter().any(|r| r.title == title),
            "missing command {title} for query {query}: {:?}",
            rt.state
                .search
                .results
                .iter()
                .map(|r| r.title.as_str())
                .collect::<Vec<_>>()
        );
    }

    // Activating the Stopwatch command starts it immediately.
    let (mut rt, _host) = runtime();
    paste(&mut rt, "stopw");
    let index = rt
        .state
        .search
        .results
        .iter()
        .position(|r| r.title == "Stopwatch")
        .unwrap();
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.timers.data.stopwatch.running);
    assert!(!rt.state.visible);
}

#[test]
fn alt_up_and_alt_down_flip_between_result_sections() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "my");
    assert_eq!(
        rt.state.search.results[rt.state.search.selected].title,
        "My IP"
    );
    assert_eq!(
        rt.state.search.results[rt.state.search.selected].section,
        crate::model::Section::Actions
    );
    assert!(
        rt.find("footer-alt-section").is_some(),
        "footer should advertise Alt+Up/Down section navigation"
    );

    // Alt+Down moves Runecall Commands -> Search & Run -> Clipboard and wraps.
    send(&mut rt, with_mods(Key::Down, Mods::ALT));
    let row = &rt.state.search.results[rt.state.search.selected];
    assert_eq!(row.section, crate::model::Section::Fallbacks);
    assert!(matches!(row.action, crate::model::Action::SearchWeb { .. }));
    send(&mut rt, with_mods(Key::Down, Mods::ALT));
    assert_eq!(
        rt.state.search.results[rt.state.search.selected].section,
        crate::model::Section::Clipboard
    );
    send(&mut rt, with_mods(Key::Down, Mods::ALT));
    assert_eq!(
        rt.state.search.results[rt.state.search.selected].title,
        "My IP"
    );
    assert_eq!(
        rt.state.search.results[rt.state.search.selected].section,
        crate::model::Section::Actions
    );

    // Alt+Up walks back and wraps from the first section to the last.
    send(&mut rt, with_mods(Key::Up, Mods::ALT));
    assert_eq!(
        rt.state.search.results[rt.state.search.selected].section,
        crate::model::Section::Clipboard
    );
    send(&mut rt, with_mods(Key::Up, Mods::ALT));
    assert_eq!(
        rt.state.search.results[rt.state.search.selected].section,
        crate::model::Section::Fallbacks
    );

    // From inside a section, the jump still targets the next section's first row.
    rt.state.set_query_text("my");
    let actions_end = rt
        .state
        .search
        .results
        .iter()
        .take_while(|r| r.section == crate::model::Section::Actions)
        .count();
    assert!(actions_end >= 2);
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.search.selected, 1);
    send(&mut rt, with_mods(Key::Down, Mods::ALT));
    assert_eq!(
        rt.state.search.results[rt.state.search.selected].section,
        crate::model::Section::Fallbacks
    );
    assert_eq!(rt.state.search.selected, actions_end);
}
