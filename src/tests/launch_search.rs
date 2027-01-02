use super::builders::*;
use super::harness::*;
use super::*;

// ---- Launch, search, scopes ------------------------------------------------------------------

#[test]
fn typing_filters_and_enter_launches_selected_app() {
    let (mut rt, host) = runtime();
    assert_eq!(rt.presented_focus_key(), Some("query"));
    paste(&mut rt, "code");
    assert_eq!(rt.state.search.query.text, "code");
    assert_eq!(rt.state.search.results[0].title, "Visual Studio Code");
    assert!(!rt.state.search.results[0].spans.is_empty());
    assert_eq!(
        rt.state.search.results[0].section,
        crate::model::Section::Applications
    );

    send(&mut rt, key(Key::Enter));
    assert_eq!(host.launches().len(), 1);
    assert_eq!(host.launch_restore_flags(), vec![true]);
    match &host.launches()[0] {
        LaunchTarget::Shortcut(path) => {
            assert!(path.to_string_lossy().ends_with("Visual Studio Code.lnk"))
        }
        other => panic!("unexpected launch target {other:?}"),
    }
    assert!(!rt.state.visible);
    assert!(!host.is_visible());
    assert!(rt.state.usage.count("app:visual-studio-code") >= 15);
}

#[test]
fn typing_keeps_brand_dot_node_stable() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "a");
    assert!(rt.find("brand-dot").is_some());
    assert!(rt.find("brand-dot-0").is_none());
    assert!(rt.find("brand-dot-1").is_none());
    paste(&mut rt, "b");
    assert!(rt.find("brand-dot").is_some());
    assert!(rt.find("brand-dot-0").is_none());
    assert!(rt.find("brand-dot-1").is_none());
    let dot_opacity = rt.presented("brand-dot").expect("brand dot").1;
    assert!(
        dot_opacity > 0.9,
        "brand dot should not restart its entry fade on every character, got opacity {dot_opacity}"
    );
}

#[test]
fn typing_reuses_search_snapshot_until_state_changes() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.freeze_clock = true;
        s.invalidate_snapshot();
    });
    paste(&mut rt, "co");
    assert_eq!(rt.state.search.query.text, "co");
    let builds_after_first = rt.state.search.snapshot_builds;
    assert_eq!(
        builds_after_first, 2,
        "first paste after invalidation must rebuild the snapshot exactly once"
    );
    paste(&mut rt, "de");
    assert_eq!(rt.state.search.query.text, "code");
    assert_eq!(
        rt.state.search.snapshot_builds, builds_after_first,
        "typing should reuse the cached search snapshot"
    );
    rt.update(|s, tx| s.toggle_clipboard(tx));
    assert!(
        rt.state.search.snapshot_builds > builds_after_first,
        "state mutations must invalidate the search snapshot"
    );
}

#[test]
fn list_scroll_rebuilds_only_for_geometry_or_fade_changes() {
    let (mut rt, _host) = runtime();
    assert!(rt.state.scroll.list.update(0.0, 200.0, 100.0));
    assert!(rt.state.scroll.list.update(5.0, 200.0, 100.0));
    assert!(!rt.state.scroll.list.update(10.0, 200.0, 100.0));
    assert_eq!(rt.state.scroll.list.offset(), 10.0);
    assert!(rt.state.scroll.list.update(198.0, 200.0, 100.0));
    assert!(rt.state.scroll.list.update(10.0, 200.0, 120.0));
    assert!(rt.state.scroll.list.update(10.0, 260.0, 120.0));
    assert!(!rt.state.scroll.list.update(20.0, 260.0, 120.0));
    assert!(rt.state.scroll.list.update(0.0, 200.0, 0.0));
    assert!(rt.state.scroll.list.update(0.0, 200.0, 200.1));
    assert!(!rt.state.scroll.list.update(0.0, 200.1, 200.1));
    assert!(rt.state.scroll.list.update(0.0, 200.3, 200.1));
    assert_eq!(crate::app::list_scrollbar_thumb(0.0, 0.0, 0.0).0, 8.0);
}

#[test]
fn hide_and_window_close_request_file_index_cache_flush() {
    let (mut rt, host) = runtime();
    rt.update(|s, tx| s.hide(tx));
    assert_eq!(host.file_index_flushes(), 1);
    rt.update(|s, _| s.handle_window_closed());
    assert_eq!(host.file_index_flushes(), 2);
    assert_eq!(host.blocking_file_index_flushes(), 0);
}

#[test]
fn drop_requests_blocking_file_index_cache_flush_once() {
    let (rt, host) = runtime();
    drop(rt);
    assert_eq!(host.blocking_file_index_flushes(), 1);
}

#[test]
fn file_search_hidden_and_pinned_sets_normalize_windows_separators() {
    let (mut rt, _host) = runtime();
    let main_entry =
        crate::model::FileEntry::from_path(std::path::PathBuf::from("C:/dev/runecall/src/main.rs"));
    let other_entry = crate::model::FileEntry::from_path(std::path::PathBuf::from(
        "C:/dev/runecall/src/other.rs",
    ));
    let aaa_entry =
        crate::model::FileEntry::from_path(std::path::PathBuf::from("C:/dev/runecall/src/aaa.rs"));
    let main_id = main_entry.id();
    let other_id = other_entry.id();
    #[cfg(windows)]
    assert_eq!(main_id, "file:C:\\dev\\runecall\\src\\main.rs");
    rt.update(|s, tx| {
        s.files.index.entries = std::sync::Arc::new(vec![main_entry, other_entry, aaa_entry]);
        s.local.hidden = vec!["app:visual-studio-code".to_owned(), main_id];
        s.local.pinned = vec![other_id];
        s.invalidate_snapshot();
        s.set_scope(Scope::Files, tx);
    });
    paste(&mut rt, "src");
    assert_eq!(
        rt.state
            .search
            .results
            .iter()
            .map(|r| (r.title.as_str(), r.pinned))
            .collect::<Vec<_>>(),
        vec![("other.rs", true), ("aaa.rs", false)]
    );
}

#[test]
fn arrows_wrap_and_skip_headers() {
    let (mut rt, _host) = runtime();
    let len = rt.state.search.results.len();
    assert!(len > 3);
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.search.selected, 1);
    send(&mut rt, key(Key::Up));
    assert_eq!(rt.state.search.selected, 0);
    send(&mut rt, key(Key::Up));
    assert_eq!(
        rt.state.search.selected,
        len - 1,
        "Up wraps to the last selectable row"
    );
    send(&mut rt, key(Key::Down));
    assert_eq!(
        rt.state.search.selected, 0,
        "Down wraps to the first selectable row"
    );
    // Ctrl+N / Ctrl+P mirror arrows.
    send(&mut rt, with_mods(Key::Command('n'), ctrl()));
    assert_eq!(rt.state.search.selected, 1);
    send(&mut rt, with_mods(Key::Command('p'), ctrl()));
    assert_eq!(rt.state.search.selected, 0);
}

#[test]
fn alt_number_keys_open_numbered_results_and_show_badges() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "app ");
    assert_eq!(rt.state.search.scope, Scope::Applications);
    assert!(rt.state.search.results.len() > 5);
    for number in 1..=5 {
        assert!(
            rt.find(&format!("result-alt-{number}")).is_some(),
            "missing Alt+{number} badge on result row"
        );
    }
    assert!(rt.find("result-alt-10").is_none());

    let target = match &rt.state.search.results[4].action {
        crate::model::Action::Launch { target, .. } => target.clone(),
        other => panic!("unexpected applications result action: {other:?}"),
    };
    // Support Rune's Command key-event form.
    send(&mut rt, with_mods(Key::Command('5'), Mods::ALT));
    assert_eq!(host.launches(), vec![target]);
    assert_eq!(rt.state.search.scope, Scope::Applications);

    // Ignore out-of-range digits without dismissing the overlay.
    let (mut rt, host) = runtime();
    paste(&mut rt, "app zzzzz");
    assert!(rt.state.search.results.is_empty());
    send(&mut rt, with_mods(Key::Text("9".into()), Mods::ALT));
    assert!(host.launches().is_empty());
    assert!(rt.state.visible);

    // Support Rune's modified-text form too.
    let (mut rt, host) = runtime();
    paste(&mut rt, "app ");
    let target = match &rt.state.search.results[2].action {
        crate::model::Action::Launch { target, .. } => target.clone(),
        other => panic!("unexpected applications result action: {other:?}"),
    };
    send(&mut rt, with_mods(Key::Text("3".into()), Mods::ALT));
    assert_eq!(host.launches(), vec![target]);
}

#[test]
fn alt_result_badges_render_on_calc_cards_and_clipboard_rows() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "sqrt(144) + 2^3");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Calculator);
    assert!(rt.find("result-alt-1").is_some());

    let (mut rt, _host) = runtime();
    paste(&mut rt, "cb ");
    paste(&mut rt, "fox");
    assert_eq!(rt.state.search.scope, Scope::Clipboard);
    assert!(
        rt.state
            .search
            .results
            .iter()
            .any(|row| row.kind == RowKind::Clipboard)
    );
    assert!(rt.find("result-alt-1").is_some());
}

#[test]
fn window_switch_hides_first_then_focuses() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "win ");
    assert_eq!(rt.state.search.scope, Scope::Windows);
    paste(&mut rt, "rust");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Window);
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.focused_windows(), vec![0x20b8]);
    assert!(!rt.state.visible);
    assert!(!host.is_visible());
}

#[test]
fn view_prefixes_route_from_root_and_tab_does_not_switch_views() {
    let (mut rt, _host) = runtime();

    // Plain Tab no longer switches views.
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.state.search.scope, Scope::All);
    assert!(rt.find("scope-all").is_none());
    assert!(rt.find("scope-windows").is_none());

    // Keyword + space consumes the keyword and opens the complete view.
    paste(&mut rt, "sys ");
    assert_eq!(rt.state.search.scope, Scope::System);
    assert_eq!(rt.state.search.query.text, "");
    assert!(!rt.state.search.results.is_empty());
    assert!(
        rt.state
            .search
            .results
            .iter()
            .all(|r| r.kind == RowKind::Action)
    );
    assert!(rt.find("view-breadcrumb").is_some());
    paste(&mut rt, "lock");
    assert_eq!(rt.state.search.query.text, "lock");
    assert!(rt.state.search.results.iter().any(|r| matches!(
        r.action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::System(
            crate::model::SystemAction::LockScreen
        ))
    )));

    // Esc backs out to the empty dashboard; a second Esc hides.
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.search.scope, Scope::All);
    assert_eq!(rt.state.search.query.text, "");
    assert!(
        rt.state
            .search
            .results
            .iter()
            .any(|r| r.id == "view:system")
    );

    // Bare keyword puts the open-view prompt first; Enter opens the full view.
    paste(&mut rt, "sys");
    assert_eq!(rt.state.search.results[0].id, "view-prompt:system");
    rt.update(|s, _| s.search.selected = 0);
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.search.scope, Scope::System);
    assert_eq!(rt.state.search.query.text, "");

    // Pasting keyword and filter together routes and keeps the filter.
    send(&mut rt, key(Key::Escape));
    paste(&mut rt, "win rust");
    assert_eq!(rt.state.search.scope, Scope::Windows);
    assert_eq!(rt.state.search.query.text, "rust");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Window);

    // A bare keyword never hijacks a longer word.
    send(&mut rt, key(Key::Escape));
    paste(&mut rt, "winrar");
    assert_eq!(rt.state.search.scope, Scope::All);
    assert_eq!(rt.state.search.query.text, "winrar");

    // Clicking a breadcrumb returns to the empty dashboard.
    rt.update(|s, tx| s.enter_view(Scope::Clipboard, "cargo", tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.scope, Scope::Clipboard);
    assert_eq!(rt.state.search.query.text, "cargo");
    assert!(rt.find("clip-preview").is_some());
    tap_key(&mut rt, "view-breadcrumb");
    assert_eq!(rt.state.search.scope, Scope::All);
    assert_eq!(rt.state.search.query.text, "");
    assert_eq!(rt.presented_focus_key(), Some("query"));

    // The remaining view keywords route into Applications and Commands & Snippets.
    paste(&mut rt, "cmd ");
    assert_eq!(rt.state.search.scope, Scope::Commands);
    assert_eq!(rt.state.search.query.text, "");

    send(&mut rt, key(Key::Escape));
    paste(&mut rt, "app code");
    assert_eq!(rt.state.search.scope, Scope::Applications);
    assert_eq!(rt.state.search.query.text, "code");
    assert!(rt.find("view-breadcrumb").is_some());
    assert!(!rt.state.search.results.is_empty());
    assert!(
        rt.state
            .search
            .results
            .iter()
            .all(|r| r.kind == RowKind::App)
    );

    // Bare `app` puts the Open Applications prompt first; Enter opens the complete view.
    send(&mut rt, key(Key::Escape));
    paste(&mut rt, "app");
    assert_eq!(rt.state.search.scope, Scope::All);
    assert_eq!(rt.state.search.results[0].id, "view-prompt:applications");
    rt.update(|s, _| s.search.selected = 0);
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.search.scope, Scope::Applications);
    assert_eq!(rt.state.search.query.text, "");
    assert!(rt.find("view-breadcrumb").is_some());
    assert!(!rt.state.search.results.is_empty());
    assert!(
        rt.state
            .search
            .results
            .iter()
            .all(|r| r.kind == RowKind::App)
    );

    // Root-only collection filters still narrow All without opening a view.
    send(&mut rt, key(Key::Escape));
    paste(&mut rt, "snip ");
    assert_eq!(rt.state.search.scope, Scope::All);
    assert!(!rt.state.search.results.is_empty());
    assert!(
        rt.state
            .search
            .results
            .iter()
            .all(|r| r.kind == RowKind::Snippet)
    );
}

#[test]
fn typed_urls_and_quicklinks_launch_correct_urls() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "github.com/rust-lang");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Url);
    assert_eq!(rt.state.search.results[0].title, "github.com/rust-lang");
    send(&mut rt, key(Key::Enter));
    match &host.launches()[0] {
        LaunchTarget::Url(url) => assert_eq!(url, "https://github.com/rust-lang"),
        other => panic!("unexpected launch target {other:?}"),
    }
    assert!(!rt.state.visible);

    let (mut rt, host) = runtime();
    paste(&mut rt, "gh rust lang");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Quicklink);
    assert_eq!(rt.state.search.results[0].title, "GitHub Search");
    send(&mut rt, key(Key::Enter));
    match &host.launches()[0] {
        LaunchTarget::Url(url) => {
            assert_eq!(url, "https://github.com/search?q=rust%20lang")
        }
        other => panic!("unexpected launch target {other:?}"),
    }
    assert!(!rt.state.visible);
}

#[test]
fn multi_argument_quicklinks_show_inline_bar_and_cycle_with_tab() {
    let (mut rt, host) = runtime();
    add_repo_search_quicklink(&mut rt);

    paste(&mut rt, "ghrepo rust-lang");
    assert_eq!(rt.state.search.results[0].title, "Repo Search");
    assert!(rt.find("quicklink-args").is_some());
    assert!(rt.find("quicklink-arg-0").is_some());
    assert!(rt.find("quicklink-arg-1").is_some());
    assert!(rt.find("quicklink-arg-2").is_some());
    assert_eq!(rt.state.quicklink_context().unwrap().active, Some(0));

    // Enter on an incomplete quicklink does not launch; it opens the next argument.
    send(&mut rt, key(Key::Enter));
    assert!(host.launches().is_empty());
    assert!(rt.state.visible);
    assert_eq!(rt.state.search.query.text, "ghrepo rust-lang ");
    assert_eq!(rt.state.quicklink_context().unwrap().active, Some(1));

    paste(&mut rt, "runecall");
    assert_eq!(
        rt.state.quicklink_context().unwrap().input.values,
        vec!["rust-lang", "runecall", ""]
    );
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.state.search.query.text, "ghrepo rust-lang runecall ");
    assert_eq!(rt.state.quicklink_context().unwrap().active, Some(2));

    paste(&mut rt, "find docs");
    assert_eq!(
        rt.state.search.query.text,
        "ghrepo rust-lang runecall find docs"
    );
    assert_eq!(rt.state.quicklink_context().unwrap().active, Some(2));
    assert_eq!(
        rt.state.quicklink_context().unwrap().input.values[2],
        "find docs"
    );

    // Shift+Tab selects the previous argument range in the query.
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
    let context = rt.state.quicklink_context().unwrap();
    assert_eq!(context.active, Some(1));
    let repo_range = context.input.ranges[1].clone();
    assert_eq!(rt.state.search.query.anchor, repo_range.start);
    assert_eq!(rt.state.search.query.focus, repo_range.end);
    assert_eq!(&rt.state.search.query.text[repo_range], "runecall");

    send(&mut rt, key(Key::Enter));
    match host.launches().last() {
        Some(LaunchTarget::Url(url)) => assert_eq!(
            url,
            "https://github.com/rust-lang/runecall/search?q=find%20docs"
        ),
        other => panic!("unexpected launch target {other:?}"),
    }
    assert!(!rt.state.visible);
}

#[test]
fn incomplete_quicklink_selected_by_title_prompts_for_keyword_arguments() {
    let (mut rt, host) = runtime();
    add_repo_search_quicklink(&mut rt);
    paste(&mut rt, "repo search");
    rt.update(|s, _| {
        if let Some(index) = s
            .search
            .results
            .iter()
            .position(|r| r.title == "Repo Search")
        {
            s.search.selected = index;
            s.refresh_overlays();
        }
    });
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert!(host.launches().is_empty());
    assert_eq!(rt.state.search.query.text, "ghrepo ");
    assert!(rt.state.visible);
    assert_eq!(rt.state.quicklink_context().unwrap().active, Some(0));
    assert_eq!(rt.state.quicklink_context().unwrap().input.values[0], "");
}

#[test]
fn toast_script_runs_in_background_and_shows_hud_result() {
    let (mut rt, host) = runtime();
    push_script_command(
        &mut rt,
        "Deploy service",
        Some("deploy {env} {query}"),
        &["-File", "deploy.ps1", "{env}", "{query}"],
        ScriptOutputMode::Toast,
    );
    paste(&mut rt, "deploy prod rollback now");
    assert_eq!(rt.state.search.results[0].title, "Deploy service");
    assert_eq!(rt.state.search.results[0].subtitle, "prod rollback now");
    send(&mut rt, key(Key::Enter));
    assert!(host.launches().is_empty());
    let runs = host.script_runs();
    assert_eq!(runs.len(), 1);
    assert_eq!(
        runs[0].args,
        ["-File", "deploy.ps1", "prod", "rollback now"]
    );
    assert!(
        !rt.state.visible,
        "toast scripts hide the overlay while running"
    );
    assert!(rt.state.overlays.script_view.is_none());

    let run_id = runs[0].run_id;
    rt.update(|s, tx| {
        s.finish_script_run(
            run_id,
            ScriptRunResult {
                exit_code: Some(0),
                stdout: "deployed!\n".into(),
                ..ScriptRunResult::default()
            },
            tx,
        );
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(
        host.huds().last(),
        Some(&("Deploy service finished".to_owned(), "deployed!".to_owned()))
    );

    let (mut rt, host) = runtime();
    push_script_command(
        &mut rt,
        "Deploy service",
        Some("deploy {env}"),
        &["-File", "deploy.ps1", "{env}"],
        ScriptOutputMode::Toast,
    );
    paste(&mut rt, "deploy prod");
    send(&mut rt, key(Key::Enter));
    let run_id = host.script_runs()[0].run_id;
    rt.update(|s, tx| {
        s.finish_script_run(
            run_id,
            ScriptRunResult {
                exit_code: Some(2),
                stderr: "deploy failed\n".into(),
                ..ScriptRunResult::default()
            },
            tx,
        );
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(
        host.huds().last(),
        Some(&(
            "Deploy service failed (exit 2)".to_owned(),
            "deploy failed".to_owned()
        ))
    );
}

#[test]
fn panel_script_shows_output_actions_cancel_and_rerun() {
    let (mut rt, host) = runtime();
    push_script_command(
        &mut rt,
        "Hello script",
        Some("hello {name}"),
        &["-c", "echo {name}"],
        ScriptOutputMode::Panel,
    );

    // Incomplete pattern prompts for the missing argument instead of running.
    paste(&mut rt, "hello");
    assert!(rt.find("quicklink-args").is_some());
    send(&mut rt, key(Key::Enter));
    assert!(host.script_runs().is_empty());
    assert!(rt.state.visible);
    assert_eq!(rt.state.search.query.text, "hello ");

    paste(&mut rt, "world");
    assert_eq!(rt.state.invocation_context().unwrap().active, Some(0));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.subview, Some(SubView::ScriptOutput));
    assert!(rt.state.visible);
    let runs = host.script_runs();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].args, ["-c", "echo world"]);
    let first_id = runs[0].run_id;
    assert!(rt.find("script-output-view").is_some());
    assert!(rt.find("script-cancel").is_some());
    assert!(rt.find("script-rerun").is_none());
    assert_eq!(
        rt.state.overlays.script_view.as_ref().unwrap().status,
        ScriptRunStatus::Running
    );

    rt.update(|s, tx| {
        s.finish_script_run(
            first_id,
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
    assert_eq!(
        rt.state.overlays.script_view.as_ref().unwrap().status,
        ScriptRunStatus::Finished {
            success: true,
            exit_code: Some(0),
        }
    );
    assert!(rt.find("script-rerun").is_some());
    assert!(rt.find("script-copy-output").is_some());
    assert!(rt.find("script-cancel").is_none());

    tap_key(&mut rt, "script-copy-output");
    assert_eq!(host.copied().last().unwrap(), "hello world\n");
    assert!(
        rt.state.visible,
        "copying script output keeps the detail view open"
    );
    assert_eq!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Copied script output")
    );
    settle(&mut rt);
    tap_key(&mut rt, "script-copy-command");
    assert_eq!(host.copied().last().unwrap(), "pwsh -c \"echo world\"");

    settle(&mut rt);
    tap_key(&mut rt, "script-rerun");
    settle(&mut rt);
    let runs = host.script_runs();
    assert_eq!(runs.len(), 2);
    assert_ne!(runs[1].run_id, first_id);
    assert!(
        rt.state
            .overlays
            .script_view
            .as_ref()
            .unwrap()
            .status
            .is_running()
    );
    assert_eq!(rt.state.overlays.script_view.as_ref().unwrap().stdout, "");
    assert!(rt.find("script-cancel").is_some());

    tap_key(&mut rt, "script-cancel");
    assert_eq!(host.cancelled_scripts(), vec![runs[1].run_id]);
    assert!(rt.state.overlays.script_view.as_ref().unwrap().cancelling);
    let second_id = runs[1].run_id;
    rt.update(|s, tx| {
        s.finish_script_run(
            second_id,
            ScriptRunResult {
                cancelled: true,
                ..ScriptRunResult::default()
            },
            tx,
        );
    });
    rt.frame(1.0 / 60.0);
    settle(&mut rt);
    assert_eq!(
        rt.state.overlays.script_view.as_ref().unwrap().status,
        ScriptRunStatus::Cancelled
    );
    assert!(rt.find("script-rerun").is_some());

    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.subview, None);
    assert!(rt.state.overlays.script_view.is_none());
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn panel_script_escape_cancels_and_host_start_errors_stay_in_overlay() {
    let (mut rt, host) = runtime();
    push_script_command(
        &mut rt,
        "Long script",
        Some("long {arg}"),
        &["-c", "{arg}"],
        ScriptOutputMode::Panel,
    );
    paste(&mut rt, "long task");
    send(&mut rt, key(Key::Enter));
    let run_id = host.script_runs()[0].run_id;
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.subview, None);
    assert!(rt.state.overlays.script_view.is_none());
    assert_eq!(host.cancelled_scripts(), vec![run_id]);

    // Host run_script startup error keeps the overlay open with an error notice.
    let (mut rt, host) = runtime();
    host.set_script_run_error(Some("cannot start worker"));
    push_script_command(
        &mut rt,
        "Broken script",
        Some("broken {arg}"),
        &["-c", "{arg}"],
        ScriptOutputMode::Panel,
    );
    paste(&mut rt, "broken thing");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.subview, None);
    assert!(rt.state.visible);
    assert!(rt.state.overlays.script_view.is_none());
    assert!(host.script_runs().is_empty());
    let notice = rt.state.overlays.notice.as_ref().expect("error notice");
    assert_eq!(notice.tone, NoticeTone::Error);
    assert!(
        notice.text.contains("cannot start worker"),
        "{}",
        notice.text
    );
}

#[test]
fn silent_script_mode_keeps_detached_launch_path() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "deploy blog");
    assert_eq!(rt.state.search.results[0].title, "Deploy blog");
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.launches().len(), 1);
    assert!(
        host.script_runs().is_empty(),
        "silent scripts stay detached"
    );
    assert!(matches!(
        host.launches()[0],
        LaunchTarget::Script {
            output: ScriptOutputMode::Silent,
            ..
        }
    ));
    assert!(!rt.state.visible);
}

#[test]
fn calculator_runs_inline_and_copies_formatted_result() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "sqrt(144)+2^3");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Calculator);
    assert_eq!(rt.state.search.results[0].title, "20");
    assert_eq!(
        rt.state.search.results[0].section,
        crate::model::Section::Top
    );
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.copied(), vec!["20".to_owned()]);
    assert!(!rt.state.visible);
    assert_eq!(host.huds()[0].0, "Copied result");

    let (mut rt, host) = runtime();
    paste(&mut rt, "=1/0");
    assert!(rt.state.search.results.is_empty());
    assert_eq!(
        rt.state.eval.calc_error.as_deref(),
        Some("Division by zero")
    );
    assert!(rt.find("empty").is_some());
    send(&mut rt, key(Key::Enter));
    assert!(host.copied().is_empty());
}

// ---- Tab scope switching & Esc unwind ---------------------------------------------------------

#[test]
fn tab_cycles_arguments_only_and_never_switches_scopes() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "vis");
    assert_eq!(rt.state.search.results[0].title, "Visual Studio Code");
    assert!(
        rt.find("completion-hint").is_none(),
        "ghost completion is gone"
    );

    // Without an invocation context, plain Tab and Shift+Tab are inert.
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.state.search.scope, Scope::All);
    assert_eq!(
        rt.state.search.query.text, "vis",
        "Tab keeps the query intact"
    );
    assert_eq!(rt.state.search.selected, 0);
    assert_eq!(rt.state.search.results[0].title, "Visual Studio Code");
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
    assert_eq!(rt.state.search.scope, Scope::All);
    assert_eq!(rt.state.search.query.text, "vis");

    // Quicklinks with argument placeholders use Tab to enter their argument flow instead.
    let (mut rt, _host) = runtime();
    paste(&mut rt, "gh");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Quicklink);
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.state.search.scope, Scope::All);
    assert_eq!(rt.state.search.query.text, "gh ");
    assert_eq!(rt.presented_focus_key(), Some("query"));
    send(&mut rt, key(Key::Tab));
    assert_eq!(
        rt.state.search.query.text, "gh ",
        "Tab does not add extra whitespace"
    );
}

#[test]
fn escape_unwinds_one_layer_at_a_time() {
    let (mut rt, _host) = runtime();
    // Modal layer.
    rt.update(|s, tx| {
        s.set_scope(Scope::Clipboard, tx);
        s.open_clear_modal(tx);
    });
    rt.frame(1.0 / 60.0);
    rt.update(|s, _| s.search.query = rune::TextEdit::new("cargo"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.esc_layer(), EscLayer::Modal);
    rt.update(|s, tx| {
        let layer = s.handle_escape(tx);
        assert_eq!(layer, EscLayer::Modal);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert!(rt.state.visible);

    // Action Panel layer.
    rt.update(|s, tx| {
        s.search.selected = 0;
        s.refresh_overlays();
        assert!(s.open_panel(tx));
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.esc_layer(), EscLayer::ActionPanel);
    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.overlays.panel_open);
    assert_eq!(
        rt.state.search.scope,
        Scope::Clipboard,
        "scope kept after closing panel"
    );

    // Closing the standalone Settings window summons a fresh launcher.
    rt.update(|s, tx| s.open_settings_window(None, tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.settings_ui.window_open);
    assert!(!rt.state.visible);
    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.settings_ui.window_open);
    assert_eq!(rt.state.overlays.subview, None);
    assert!(rt.state.visible, "closing Settings summons Runecall");
    assert_eq!(rt.state.search.scope, Scope::All);
    rt.update(|s, tx| {
        s.set_scope(Scope::Clipboard, tx);
        s.set_query_text("cargo");
    });
    rt.frame(1.0 / 60.0);

    // Leaving a view clears its filter and returns to the empty dashboard.
    assert_eq!(rt.state.esc_layer(), EscLayer::Scope);
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.search.scope, Scope::All);
    assert_eq!(rt.state.search.query.text, "");
    assert_eq!(rt.state.esc_layer(), EscLayer::Hide);
    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.visible);
}

#[test]
fn esc_clears_query_before_hiding_in_all_scope() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "terminal");
    assert_eq!(rt.state.esc_layer(), EscLayer::Query);
    send(&mut rt, key(Key::Escape));
    assert!(rt.state.visible);
    assert_eq!(rt.state.search.query.text, "");
    assert_eq!(rt.state.esc_layer(), EscLayer::Hide);
    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.visible);
}
