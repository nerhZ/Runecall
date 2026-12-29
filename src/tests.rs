//! Runtime-driven UI tests plus state-level checks against real Rune layout.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use rune::{Env, Key, KeyEvent, Mods, Runtime};

use crate::app::ScriptRunStatus;
use crate::app::{AppState, EscLayer, StateInit, StatePaths};
use crate::clipboard::ClipboardStore;
use crate::fixtures;
use crate::model::{
    Catalog, ClipKind, CommandEntry, LaunchTarget, LocalPrefs, Modal, NewEntryKind, NoticeTone,
    PanelAction, Quicklink, RowKind, Scope, ScriptOutputMode, Settings, SubView, WindowEntry,
};
use crate::platform::ScriptRunResult;
use crate::platform::UiHost;
use crate::platform::fake::FakeHost;
use crate::theme;
use crate::usage::Usage;
use crate::view;

fn state_with(host: FakeHost, windows: Vec<WindowEntry>) -> (AppState, FakeHost) {
    state_with_paths(host, windows, StatePaths::default())
}

fn state_with_paths(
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
    state.windows = windows;
    state.recompute(true);
    state.refresh_overlays();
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
    rt.on_key = Some(crate::app::handle_app_key);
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

fn ctrl() -> Mods {
    Mods {
        ctrl: true,
        cmd: true,
        ..Mods::NONE
    }
}

fn shift_tab() -> KeyEvent {
    with_mods(
        Key::Tab,
        Mods {
            shift: true,
            ..Mods::NONE
        },
    )
}

fn ctrl_shift_tab() -> KeyEvent {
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

fn send(rt: &mut Runtime<AppState>, ev: KeyEvent) {
    rt.key(ev);
    rt.frame(1.0 / 60.0);
}

fn paste(rt: &mut Runtime<AppState>, text: &str) {
    rt.paste(text);
    rt.frame(1.0 / 60.0);
}

fn settle(rt: &mut Runtime<AppState>) {
    for _ in 0..30 {
        if !rt.frame(1.0 / 60.0) {
            break;
        }
    }
}

fn tap_key(rt: &mut Runtime<AppState>, name: &str) {
    let (x, y) = rt
        .find(name)
        .unwrap_or_else(|| panic!("missing keyed element {name}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

fn element_paths_for_key(rt: &Runtime<AppState>, key: &str) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|element| !element.exiting && element.key.as_deref() == Some(key))
        .map(|element| element.path)
        .collect()
}

fn result_row_layout_key(rt: &Runtime<AppState>, row_id: &str) -> String {
    let index = rt
        .state
        .entries
        .iter()
        .position(|entry| {
            matches!(
                entry,
                crate::app::ListEntry::Row(row_index)
                    if rt.state.results.get(*row_index).is_some_and(|row| row.id == row_id)
            )
        })
        .unwrap_or_else(|| panic!("missing result row {row_id}"));
    format!("list-{index}")
}

// ---- Launch, search, scopes ------------------------------------------------------------------

#[test]
fn typing_filters_and_enter_launches_selected_app() {
    let (mut rt, host) = runtime();
    assert_eq!(rt.presented_focus_key(), Some("query"));
    paste(&mut rt, "code");
    assert_eq!(rt.state.query.text, "code");
    assert_eq!(rt.state.results[0].title, "Visual Studio Code");
    assert!(!rt.state.results[0].spans.is_empty());
    assert_eq!(
        rt.state.results[0].section,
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
fn typing_reuses_search_snapshot_until_state_changes() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.freeze_clock = true;
        s.invalidate_snapshot();
    });
    paste(&mut rt, "co");
    assert_eq!(rt.state.query.text, "co");
    let builds_after_first = rt.state.snapshot_builds;
    assert_eq!(
        builds_after_first, 2,
        "first paste after invalidation must rebuild the snapshot exactly once"
    );
    paste(&mut rt, "de");
    assert_eq!(rt.state.query.text, "code");
    assert_eq!(
        rt.state.snapshot_builds, builds_after_first,
        "typing should reuse the cached search snapshot"
    );
    rt.update(|s, tx| s.toggle_clipboard(tx));
    assert!(
        rt.state.snapshot_builds > builds_after_first,
        "state mutations must invalidate the search snapshot"
    );
}

#[test]
fn list_scroll_rebuilds_only_for_geometry_or_fade_changes() {
    let (mut rt, _host) = runtime();
    assert!(rt.state.update_list_scroll(0.0, 200.0, 100.0));
    assert!(rt.state.update_list_scroll(5.0, 200.0, 100.0));
    assert!(!rt.state.update_list_scroll(10.0, 200.0, 100.0));
    assert_eq!(rt.state.list_scroll_offset, 10.0);
    assert!(rt.state.update_list_scroll(198.0, 200.0, 100.0));
    assert!(rt.state.update_list_scroll(10.0, 200.0, 120.0));
    assert!(rt.state.update_list_scroll(10.0, 260.0, 120.0));
    assert!(!rt.state.update_list_scroll(20.0, 260.0, 120.0));
    assert!(rt.state.update_list_scroll(0.0, 200.0, 0.0));
    assert!(rt.state.update_list_scroll(0.0, 200.0, 200.1));
    assert!(!rt.state.update_list_scroll(0.0, 200.1, 200.1));
    assert!(rt.state.update_list_scroll(0.0, 200.3, 200.1));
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
fn file_entry_id_matches_normalizes_windows_separators_without_allocating() {
    let entry =
        crate::model::FileEntry::from_path(std::path::PathBuf::from("C:/dev/runecall/src/main.rs"));
    let id = entry.id();
    assert!(entry.id_matches(&id));
    assert!(!entry.id_matches("file:C:\\dev\\other.rs"));
    assert!(!entry.id_matches("app:visual-studio-code"));
    #[cfg(windows)]
    assert!(entry.id_matches("file:C:\\dev\\runecall\\src\\main.rs"));
}

#[test]
fn arrows_wrap_and_skip_headers() {
    let (mut rt, _host) = runtime();
    let len = rt.state.results.len();
    assert!(len > 3);
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.selected, 1);
    send(&mut rt, key(Key::Up));
    assert_eq!(rt.state.selected, 0);
    send(&mut rt, key(Key::Up));
    assert_eq!(
        rt.state.selected,
        len - 1,
        "Up wraps to the last selectable row"
    );
    send(&mut rt, key(Key::Down));
    assert_eq!(
        rt.state.selected, 0,
        "Down wraps to the first selectable row"
    );
    // Ctrl+N / Ctrl+P mirror arrows.
    send(&mut rt, with_mods(Key::Command('n'), ctrl()));
    assert_eq!(rt.state.selected, 1);
    send(&mut rt, with_mods(Key::Command('p'), ctrl()));
    assert_eq!(rt.state.selected, 0);
}

#[test]
fn alt_number_keys_open_numbered_results_and_show_badges() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "app ");
    assert_eq!(rt.state.scope, Scope::Applications);
    assert!(rt.state.results.len() > 5);
    for number in 1..=5 {
        assert!(
            rt.find(&format!("result-alt-{number}")).is_some(),
            "missing Alt+{number} badge on result row"
        );
    }
    assert!(rt.find("result-alt-10").is_none());

    let target = match &rt.state.results[4].action {
        crate::model::Action::Launch { target, .. } => target.clone(),
        other => panic!("unexpected applications result action: {other:?}"),
    };
    // Support Rune's Command key-event form.
    send(&mut rt, with_mods(Key::Command('5'), Mods::ALT));
    assert_eq!(host.launches(), vec![target]);
    assert_eq!(rt.state.scope, Scope::Applications);

    // Ignore out-of-range digits without dismissing the overlay.
    let (mut rt, host) = runtime();
    paste(&mut rt, "app zzzzz");
    assert!(rt.state.results.is_empty());
    send(&mut rt, with_mods(Key::Text("9".into()), Mods::ALT));
    assert!(host.launches().is_empty());
    assert!(rt.state.visible);

    // Support Rune's modified-text form too.
    let (mut rt, host) = runtime();
    paste(&mut rt, "app ");
    let target = match &rt.state.results[2].action {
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
    assert_eq!(rt.state.results[0].kind, RowKind::Calculator);
    assert!(rt.find("result-alt-1").is_some());

    let (mut rt, _host) = runtime();
    paste(&mut rt, "cb ");
    paste(&mut rt, "fox");
    assert_eq!(rt.state.scope, Scope::Clipboard);
    assert!(
        rt.state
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
    assert_eq!(rt.state.scope, Scope::Windows);
    paste(&mut rt, "rust");
    assert_eq!(rt.state.results[0].kind, RowKind::Window);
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
    assert_eq!(rt.state.scope, Scope::All);
    assert!(rt.find("scope-all").is_none());
    assert!(rt.find("scope-windows").is_none());

    // Keyword + space consumes the keyword and opens the complete view.
    paste(&mut rt, "sys ");
    assert_eq!(rt.state.scope, Scope::System);
    assert_eq!(rt.state.query.text, "");
    assert!(!rt.state.results.is_empty());
    assert!(rt.state.results.iter().all(|r| r.kind == RowKind::Action));
    assert!(rt.find("view-breadcrumb").is_some());
    paste(&mut rt, "lock");
    assert_eq!(rt.state.query.text, "lock");
    assert!(rt.state.results.iter().any(|r| matches!(
        r.action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::System(
            crate::model::SystemAction::LockScreen
        ))
    )));

    // Esc backs out to the empty dashboard; a second Esc hides.
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.scope, Scope::All);
    assert_eq!(rt.state.query.text, "");
    assert!(rt.state.results.iter().any(|r| r.id == "view:system"));

    // Bare keyword puts the open-view prompt first; Enter opens the full view.
    paste(&mut rt, "sys");
    assert_eq!(rt.state.results[0].id, "view-prompt:system");
    rt.update(|s, _| s.selected = 0);
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.scope, Scope::System);
    assert_eq!(rt.state.query.text, "");

    // Pasting keyword and filter together routes and keeps the filter.
    send(&mut rt, key(Key::Escape));
    paste(&mut rt, "win rust");
    assert_eq!(rt.state.scope, Scope::Windows);
    assert_eq!(rt.state.query.text, "rust");
    assert_eq!(rt.state.results[0].kind, RowKind::Window);

    // A bare keyword never hijacks a longer word.
    send(&mut rt, key(Key::Escape));
    paste(&mut rt, "winrar");
    assert_eq!(rt.state.scope, Scope::All);
    assert_eq!(rt.state.query.text, "winrar");

    // Clicking a breadcrumb returns to the empty dashboard.
    rt.update(|s, tx| s.enter_view(Scope::Clipboard, "cargo", tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.scope, Scope::Clipboard);
    assert_eq!(rt.state.query.text, "cargo");
    assert!(rt.find("clip-preview").is_some());
    tap_key(&mut rt, "view-breadcrumb");
    assert_eq!(rt.state.scope, Scope::All);
    assert_eq!(rt.state.query.text, "");
    assert_eq!(rt.presented_focus_key(), Some("query"));

    // The remaining view keywords route into Applications and Commands & Snippets.
    paste(&mut rt, "cmd ");
    assert_eq!(rt.state.scope, Scope::Commands);
    assert_eq!(rt.state.query.text, "");

    send(&mut rt, key(Key::Escape));
    paste(&mut rt, "app code");
    assert_eq!(rt.state.scope, Scope::Applications);
    assert_eq!(rt.state.query.text, "code");
    assert!(rt.find("view-breadcrumb").is_some());
    assert!(!rt.state.results.is_empty());
    assert!(rt.state.results.iter().all(|r| r.kind == RowKind::App));

    // Bare `app` puts the Open Applications prompt first; Enter opens the complete view.
    send(&mut rt, key(Key::Escape));
    paste(&mut rt, "app");
    assert_eq!(rt.state.scope, Scope::All);
    assert_eq!(rt.state.results[0].id, "view-prompt:applications");
    rt.update(|s, _| s.selected = 0);
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.scope, Scope::Applications);
    assert_eq!(rt.state.query.text, "");
    assert!(rt.find("view-breadcrumb").is_some());
    assert!(!rt.state.results.is_empty());
    assert!(rt.state.results.iter().all(|r| r.kind == RowKind::App));

    // Root-only collection filters still narrow All without opening a view.
    send(&mut rt, key(Key::Escape));
    paste(&mut rt, "snip ");
    assert_eq!(rt.state.scope, Scope::All);
    assert!(!rt.state.results.is_empty());
    assert!(rt.state.results.iter().all(|r| r.kind == RowKind::Snippet));
}

#[test]
fn typed_urls_and_quicklinks_launch_correct_urls() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "github.com/rust-lang");
    assert_eq!(rt.state.results[0].kind, RowKind::Url);
    assert_eq!(rt.state.results[0].title, "github.com/rust-lang");
    send(&mut rt, key(Key::Enter));
    match &host.launches()[0] {
        LaunchTarget::Url(url) => assert_eq!(url, "https://github.com/rust-lang"),
        other => panic!("unexpected launch target {other:?}"),
    }
    assert!(!rt.state.visible);

    let (mut rt, host) = runtime();
    paste(&mut rt, "gh rust lang");
    assert_eq!(rt.state.results[0].kind, RowKind::Quicklink);
    assert_eq!(rt.state.results[0].title, "GitHub Search");
    send(&mut rt, key(Key::Enter));
    match &host.launches()[0] {
        LaunchTarget::Url(url) => {
            assert_eq!(url, "https://github.com/search?q=rust%20lang")
        }
        other => panic!("unexpected launch target {other:?}"),
    }
    assert!(!rt.state.visible);
}

fn add_repo_search_quicklink(rt: &mut Runtime<AppState>) {
    rt.update(|s, _| {
        s.catalog.commands.push(CommandEntry {
            id: "cmd:repo-search".into(),
            name: "Repo Search".into(),
            subtitle: "Search inside a GitHub repository".into(),
            keywords: vec!["ghrepo".into()],
            target: LaunchTarget::Url("https://github.com/".into()),
            quicklink: Some(Quicklink {
                pattern: "ghrepo {owner} {repo} {query}".into(),
                url_template: "https://github.com/{owner}/{repo}/search?q={query}".into(),
            }),
            hotkey: String::new(),
        });
        s.invalidate_snapshot();
    });
    rt.frame(1.0 / 60.0);
}

#[test]
fn multi_argument_quicklinks_show_inline_bar_and_cycle_with_tab() {
    let (mut rt, host) = runtime();
    add_repo_search_quicklink(&mut rt);

    paste(&mut rt, "ghrepo rust-lang");
    assert_eq!(rt.state.results[0].title, "Repo Search");
    assert!(rt.find("quicklink-args").is_some());
    assert!(rt.find("quicklink-arg-0").is_some());
    assert!(rt.find("quicklink-arg-1").is_some());
    assert!(rt.find("quicklink-arg-2").is_some());
    assert_eq!(rt.state.quicklink_context().unwrap().active, Some(0));

    // Enter on an incomplete quicklink does not launch; it opens the next argument.
    send(&mut rt, key(Key::Enter));
    assert!(host.launches().is_empty());
    assert!(rt.state.visible);
    assert_eq!(rt.state.query.text, "ghrepo rust-lang ");
    assert_eq!(rt.state.quicklink_context().unwrap().active, Some(1));

    paste(&mut rt, "runecall");
    assert_eq!(
        rt.state.quicklink_context().unwrap().input.values,
        vec!["rust-lang", "runecall", ""]
    );
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.state.query.text, "ghrepo rust-lang runecall ");
    assert_eq!(rt.state.quicklink_context().unwrap().active, Some(2));

    paste(&mut rt, "find docs");
    assert_eq!(rt.state.query.text, "ghrepo rust-lang runecall find docs");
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
    assert_eq!(rt.state.query.anchor, repo_range.start);
    assert_eq!(rt.state.query.focus, repo_range.end);
    assert_eq!(&rt.state.query.text[repo_range], "runecall");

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
        if let Some(index) = s.results.iter().position(|r| r.title == "Repo Search") {
            s.selected = index;
            s.refresh_overlays();
        }
    });
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert!(host.launches().is_empty());
    assert_eq!(rt.state.query.text, "ghrepo ");
    assert!(rt.state.visible);
    assert_eq!(rt.state.quicklink_context().unwrap().active, Some(0));
    assert_eq!(rt.state.quicklink_context().unwrap().input.values[0], "");
}

fn push_script_command(
    rt: &mut Runtime<AppState>,
    name: &str,
    pattern: Option<&str>,
    args: &[&str],
    output: ScriptOutputMode,
) {
    let name = name.to_owned();
    let pattern = pattern.map(str::to_owned);
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    rt.update(move |s, _| {
        s.catalog.commands.push(CommandEntry {
            id: format!("cmd:{}", name.to_lowercase().replace(' ', "-")),
            name,
            subtitle: "Run test script".into(),
            keywords: vec![],
            target: LaunchTarget::Script {
                program: "pwsh".into(),
                args,
                cwd: None,
                output,
                pattern,
            },
            quicklink: None,
            hotkey: String::new(),
        });
        s.invalidate_snapshot();
    });
    rt.frame(1.0 / 60.0);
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
    assert_eq!(rt.state.results[0].title, "Deploy service");
    assert_eq!(rt.state.results[0].subtitle, "prod rollback now");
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
    assert!(rt.state.script_view.is_none());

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
    assert_eq!(rt.state.query.text, "hello ");

    paste(&mut rt, "world");
    assert_eq!(rt.state.invocation_context().unwrap().active, Some(0));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.subview, Some(SubView::ScriptOutput));
    assert!(rt.state.visible);
    let runs = host.script_runs();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].args, ["-c", "echo world"]);
    let first_id = runs[0].run_id;
    assert!(rt.find("script-output-view").is_some());
    assert!(rt.find("script-cancel").is_some());
    assert!(rt.find("script-rerun").is_none());
    assert_eq!(
        rt.state.script_view.as_ref().unwrap().status,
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
        rt.state.script_view.as_ref().unwrap().status,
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
        rt.state.notice.as_ref().map(|notice| notice.text.as_str()),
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
    assert!(rt.state.script_view.as_ref().unwrap().status.is_running());
    assert_eq!(rt.state.script_view.as_ref().unwrap().stdout, "");
    assert!(rt.find("script-cancel").is_some());

    tap_key(&mut rt, "script-cancel");
    assert_eq!(host.cancelled_scripts(), vec![runs[1].run_id]);
    assert!(rt.state.script_view.as_ref().unwrap().cancelling);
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
        rt.state.script_view.as_ref().unwrap().status,
        ScriptRunStatus::Cancelled
    );
    assert!(rt.find("script-rerun").is_some());

    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.subview, None);
    assert!(rt.state.script_view.is_none());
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
    assert_eq!(rt.state.subview, None);
    assert!(rt.state.script_view.is_none());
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
    assert_eq!(rt.state.subview, None);
    assert!(rt.state.visible);
    assert!(rt.state.script_view.is_none());
    assert!(host.script_runs().is_empty());
    let notice = rt.state.notice.as_ref().expect("error notice");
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
    assert_eq!(rt.state.results[0].title, "Deploy blog");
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
    assert_eq!(rt.state.results[0].kind, RowKind::Calculator);
    assert_eq!(rt.state.results[0].title, "20");
    assert_eq!(rt.state.results[0].section, crate::model::Section::Top);
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.copied(), vec!["20".to_owned()]);
    assert!(!rt.state.visible);
    assert_eq!(host.huds()[0].0, "Copied result");

    let (mut rt, host) = runtime();
    paste(&mut rt, "=1/0");
    assert!(rt.state.results.is_empty());
    assert_eq!(rt.state.calc_error.as_deref(), Some("Division by zero"));
    assert!(rt.find("empty").is_some());
    send(&mut rt, key(Key::Enter));
    assert!(host.copied().is_empty());
}

// ---- Tab scope switching & Esc unwind ---------------------------------------------------------

#[test]
fn tab_cycles_arguments_only_and_never_switches_scopes() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "vis");
    assert_eq!(rt.state.results[0].title, "Visual Studio Code");
    assert!(
        rt.find("completion-hint").is_none(),
        "ghost completion is gone"
    );

    // Without an invocation context, plain Tab and Shift+Tab are inert.
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.state.scope, Scope::All);
    assert_eq!(rt.state.query.text, "vis", "Tab keeps the query intact");
    assert_eq!(rt.state.selected, 0);
    assert_eq!(rt.state.results[0].title, "Visual Studio Code");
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
    assert_eq!(rt.state.scope, Scope::All);
    assert_eq!(rt.state.query.text, "vis");

    // Quicklinks with argument placeholders use Tab to enter their argument flow instead.
    let (mut rt, _host) = runtime();
    paste(&mut rt, "gh");
    assert_eq!(rt.state.results[0].kind, RowKind::Quicklink);
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.state.scope, Scope::All);
    assert_eq!(rt.state.query.text, "gh ");
    assert_eq!(rt.presented_focus_key(), Some("query"));
    send(&mut rt, key(Key::Tab));
    assert_eq!(
        rt.state.query.text, "gh ",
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
    rt.update(|s, _| s.query = rune::TextEdit::new("cargo"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.esc_layer(), EscLayer::Modal);
    rt.update(|s, tx| {
        let layer = s.handle_escape(tx);
        assert_eq!(layer, EscLayer::Modal);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, Modal::None);
    assert!(rt.state.visible);

    // Action Panel layer.
    rt.update(|s, tx| {
        s.selected = 0;
        s.refresh_overlays();
        assert!(s.open_panel(tx));
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.esc_layer(), EscLayer::ActionPanel);
    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.panel_open);
    assert_eq!(
        rt.state.scope,
        Scope::Clipboard,
        "scope kept after closing panel"
    );

    // Closing the standalone Settings window summons a fresh launcher.
    rt.update(|s, tx| s.open_settings_window(None, tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.settings_window_open);
    assert!(!rt.state.visible);
    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.settings_window_open);
    assert_eq!(rt.state.subview, None);
    assert!(rt.state.visible, "closing Settings summons Runecall");
    assert_eq!(rt.state.scope, Scope::All);
    rt.update(|s, tx| {
        s.set_scope(Scope::Clipboard, tx);
        s.set_query_text("cargo");
    });
    rt.frame(1.0 / 60.0);

    // Leaving a view clears its filter and returns to the empty dashboard.
    assert_eq!(rt.state.esc_layer(), EscLayer::Scope);
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.scope, Scope::All);
    assert_eq!(rt.state.query.text, "");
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
    assert_eq!(rt.state.query.text, "");
    assert_eq!(rt.state.esc_layer(), EscLayer::Hide);
    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.visible);
}

// ---- Action Panel ----------------------------------------------------------------------------

#[test]
fn action_panel_drawer_is_hidden_by_default_and_opens_from_triggers() {
    let (mut rt, _host) = runtime();
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.panel_open);
    assert!(rt.find("action-panel").is_none(), "drawer starts hidden");
    assert!(rt.find("footer-actions-button").is_some());
    assert!(rt.find("row-action-cue").is_some());
    assert!(rt.find("panel-filter").is_none());
    assert_eq!(rt.state.panel_actions[0], PanelAction::Primary);

    // Right arrow at the end of the query opens the overlay action drawer.
    send(&mut rt, key(Key::Right));
    assert!(rt.state.panel_open);
    assert_eq!(rt.presented_focus_key(), Some("panel-filter"));
    assert!(rt.find("action-panel").is_some());
    assert!(rt.find("action-panel-scrim").is_some());
    assert!(rt.find("panel-0").is_some());
    assert!(rt.find("panel-filter").is_some());

    // Left with an empty filter closes the drawer and returns to results.
    send(&mut rt, key(Key::Left));
    assert!(!rt.state.panel_open);
    assert_eq!(rt.presented_focus_key(), Some("query"));
    assert_eq!(rt.state.query.text, "");
    assert!(rt.state.visible);
    assert!(rt.find("action-panel").is_none());

    // Ctrl+K still toggles the drawer open/closed and filters actions.
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(rt.state.panel_open);
    paste(&mut rt, "copy");
    assert!(
        rt.state
            .panel_actions
            .iter()
            .all(|action| *action != PanelAction::Primary)
    );
    send(&mut rt, key(Key::Left));
    assert!(
        rt.state.panel_open,
        "Left edits the filter while it contains text"
    );
    assert_eq!(rt.state.panel_filter.text, "copy");
    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.panel_open);
    assert_eq!(rt.presented_focus_key(), Some("query"));
    assert!(rt.find("action-panel").is_none());

    // Clicking the prominent footer Actions button opens the drawer, and clicking the scrim closes it.
    settle(&mut rt);
    tap_key(&mut rt, "footer-actions-button");
    assert!(rt.state.panel_open);
    assert_eq!(rt.presented_focus_key(), Some("panel-filter"));
    tap_key(&mut rt, "action-panel-scrim");
    assert!(!rt.state.panel_open);
    assert_eq!(rt.presented_focus_key(), Some("query"));

    // Clicking the selected-row cue also opens the drawer.
    tap_key(&mut rt, "row-action-cue");
    assert!(rt.state.panel_open);
    assert_eq!(rt.presented_focus_key(), Some("panel-filter"));
}

#[test]
fn footer_actions_glow_respects_reduced_motion() {
    let (mut rt, _host) = runtime();
    rt.frame(1.0 / 60.0);
    assert!(
        rt.find("footer-actions-glow").is_some(),
        "rotating glow layer mounts when animations are enabled"
    );

    rt.update(|s, _| s.settings.reduced_motion = true);
    rt.frame(1.0 / 60.0);
    assert!(
        rt.find("footer-actions-glow").is_none(),
        "rotating glow layer is omitted under reduced motion"
    );
}

#[test]
fn right_arrow_only_enters_action_panel_at_query_end() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "visual code");
    rt.update(|s, _| {
        s.query.anchor = 2;
        s.query.focus = 2;
    });
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Right));
    assert!(!rt.state.panel_open, "Right inside query moves the caret");
    assert_eq!(rt.state.query.focus, 3);
    assert_eq!(rt.state.query.text, "visual code");

    // A selection also keeps normal text editing behaviour.
    rt.update(|s, _| {
        s.query.anchor = 0;
        s.query.focus = 6;
    });
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Right));
    assert!(!rt.state.panel_open);

    rt.update(|s, _| {
        let end = s.query.text.len();
        s.query.anchor = end;
        s.query.focus = end;
    });
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Right));
    assert!(rt.state.panel_open);
    assert_eq!(rt.presented_focus_key(), Some("panel-filter"));
}

#[test]
fn clipboard_view_keeps_preview_and_action_panel_side_by_side() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "cb ");
    assert!(rt.find("clip-preview").is_some());
    assert!(rt.find("action-panel").is_none());
    assert!(rt.find("footer-actions-button").is_some());
    assert!(!rt.state.panel_open);

    send(&mut rt, key(Key::Right));
    assert!(rt.state.panel_open);
    assert_eq!(rt.presented_focus_key(), Some("panel-filter"));
    assert!(rt.find("clip-preview").is_some());
    assert!(rt.find("action-panel").is_some());

    send(&mut rt, key(Key::Left));
    assert!(!rt.state.panel_open);
    assert!(rt.find("action-panel").is_none());
    assert_eq!(rt.presented_focus_key(), Some("query"));
    assert_eq!(rt.state.scope, Scope::Clipboard);
}

#[test]
fn ctrl_k_opens_contextual_action_panel_and_executes_copy_path() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "visual");
    assert_eq!(rt.state.results[0].title, "Visual Studio Code");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(rt.state.panel_open);
    assert!(rt.find("action-panel").is_some());
    let actions = rt.state.panel_actions.clone();
    assert_eq!(actions[0], PanelAction::Primary);
    assert!(actions.contains(&PanelAction::RunAsAdmin));
    assert!(actions.contains(&PanelAction::OpenFileLocation));
    assert!(actions.contains(&PanelAction::CopyPath));
    assert!(actions.contains(&PanelAction::TogglePin));
    assert!(actions.contains(&PanelAction::ToggleHidden));
    assert!(actions.contains(&PanelAction::Uninstall));
    assert_eq!(actions.last(), Some(&PanelAction::Uninstall));
    assert_eq!(rt.state.panel_label(PanelAction::Primary), "Open");

    // Navigate to Copy Path and activate it.
    let index = actions
        .iter()
        .position(|a| *a == PanelAction::CopyPath)
        .unwrap();
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    assert_eq!(rt.state.panel_selected, index);
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.panel_open);
    assert_eq!(host.copied().len(), 1);
    assert!(host.copied()[0].ends_with("Visual Studio Code.lnk"));
    assert!(!rt.state.visible);
    assert_eq!(host.huds()[0].0, "Copied path");
}

#[test]
fn action_panel_uninstall_flow_confirms_and_reports_errors() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "visual");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    let actions = rt.state.panel_actions.clone();
    assert!(actions.contains(&PanelAction::Uninstall));
    assert_eq!(actions.last(), Some(&PanelAction::Uninstall));
    assert!(PanelAction::Uninstall.destructive());
    assert_eq!(rt.state.panel_label(PanelAction::Uninstall), "Uninstall…");

    // Filter to Uninstall, verify the confirmation modal, and cancel first.
    paste(&mut rt, "uninstall");
    assert_eq!(rt.state.panel_actions, vec![PanelAction::Uninstall]);
    send(&mut rt, key(Key::Enter));
    assert!(matches!(rt.state.modal, Modal::ConfirmUninstall { .. }));
    assert_eq!(rt.presented_focus_key(), Some("modal-uninstall"));
    assert!(rt.state.visible);
    assert!(host.uninstall_requests().is_empty());
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(rt.presented_focus_key(), Some("query"));

    // Confirming a classic app launches the matched uninstaller request.
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    paste(&mut rt, "uninstall");
    send(&mut rt, key(Key::Enter));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.modal, Modal::None);
    let requests = host.uninstall_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].name, "Visual Studio Code");
    assert!(
        requests[0]
            .shortcut_path
            .as_ref()
            .is_some_and(|path| path.ends_with("Visual Studio Code.lnk"))
    );
    assert_eq!(requests[0].packaged_id, None);
    assert!(!rt.state.visible);
    assert!(
        host.huds()
            .iter()
            .any(|(title, body)| title == "Opened uninstaller" && body == "Visual Studio Code")
    );

    // Host failures surface as an error notice and keep the deck open, even if a queued blur
    // event from restore_for_launch arrives on the next event-loop turn.
    let (mut rt, host) = runtime();
    host.set_uninstall_error(Some(
        "No unique uninstaller was found for Visual Studio Code",
    ));
    paste(&mut rt, "visual");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    paste(&mut rt, "uninstall");
    rt.update(|s, _| s.focused_once = true);
    send(&mut rt, key(Key::Enter));
    send(&mut rt, key(Key::Enter));
    rt.update(|s, tx| s.on_window_focus(false, tx));
    assert!(rt.state.visible);
    let notice = rt.state.notice.as_ref().expect("uninstall error notice");
    assert_eq!(notice.tone, NoticeTone::Error);
    assert!(
        notice
            .text
            .contains("Could not uninstall Visual Studio Code")
    );

    // Non-app rows do not offer Uninstall.
    let (mut rt, _host) = runtime();
    paste(&mut rt, "cb ");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(!rt.state.panel_actions.contains(&PanelAction::Uninstall));

    // Noise/documentation rows do not offer Uninstall even when revealed by a noise search.
    let (mut rt, _host) = runtime();
    paste(&mut rt, "uninstall");
    let index = rt
        .state
        .results
        .iter()
        .position(|row| row.title == "Uninstall Helper" && row.kind == RowKind::App)
        .expect("noise app row should be revealed by searching uninstall");
    rt.update(|s, _| s.selected = index);
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(rt.state.panel_open);
    assert!(
        !rt.state.panel_actions.contains(&PanelAction::Uninstall),
        "noise app rows must not expose Uninstall"
    );
}

#[test]
fn packaged_app_uninstall_starts_background_removal_and_completes() {
    let (mut rt, host) = runtime();
    let before_refresh = host.refresh_apps_calls();
    rt.update(|s, _| {
        s.catalog.apps = vec![
            crate::model::AppEntry {
                id: "uwp-zeta".into(),
                name: "Zeta Calc".into(),
                path: std::path::PathBuf::from(
                    r"shell:AppsFolder\Microsoft.ZetaCalc_8wekyb3d8bbwe!App",
                ),
                keywords: vec!["zcalc".into()],
                tier: crate::model::AppTier::App,
                packaged_id: Some("Microsoft.ZetaCalc_8wekyb3d8bbwe!App".into()),
                icon_key: None,
            },
            crate::model::AppEntry {
                id: "uwp-zeta-mail".into(),
                name: "Zeta Mail".into(),
                path: std::path::PathBuf::from(
                    r"shell:AppsFolder\Microsoft.ZetaCalc_8wekyb3d8bbwe!Mail",
                ),
                keywords: vec!["zmail".into()],
                tier: crate::model::AppTier::App,
                packaged_id: Some("Microsoft.ZetaCalc_8wekyb3d8bbwe!Mail".into()),
                icon_key: None,
            },
            crate::model::AppEntry {
                id: "uwp-other".into(),
                name: "Unrelated App".into(),
                path: std::path::PathBuf::from(r"shell:AppsFolder\Other.Vendor_1234567890!App"),
                keywords: vec!["zother".into()],
                tier: crate::model::AppTier::App,
                packaged_id: Some("Other.Vendor_1234567890!App".into()),
                icon_key: None,
            },
        ];
        s.catalog.apps_loaded = true;
        s.invalidate_snapshot();
        s.recompute(true);
    });
    host.set_uninstall_outcome(crate::platform::UninstallOutcome::Started);
    paste(&mut rt, "zcalc");
    assert_eq!(rt.state.results[0].id, "uwp-zeta");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    paste(&mut rt, "uninstall");
    send(&mut rt, key(Key::Enter));
    send(&mut rt, key(Key::Enter));
    let requests = host.uninstall_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(
        requests[0].packaged_id.as_deref(),
        Some("Microsoft.ZetaCalc_8wekyb3d8bbwe!App")
    );
    assert_eq!(requests[0].shortcut_path, None);
    assert!(!rt.state.visible);
    assert!(
        host.huds()
            .iter()
            .any(|(title, body)| title == "Uninstalling" && body == "Zeta Calc")
    );

    rt.update(|s, tx| {
        s.finish_packaged_uninstall(
            "Zeta Calc".into(),
            "Microsoft.ZetaCalc_8wekyb3d8bbwe!App".into(),
            Ok(()),
            tx,
        )
    });
    assert_eq!(host.refresh_apps_calls(), before_refresh + 1);
    assert!(
        rt.state
            .catalog
            .apps
            .iter()
            .all(|app| app.id != "uwp-zeta" && app.id != "uwp-zeta-mail"),
        "all sibling entries sharing the package family are pruned immediately"
    );
    assert!(
        rt.state
            .catalog
            .apps
            .iter()
            .any(|app| app.id == "uwp-other"),
        "unrelated packaged apps are retained"
    );
    assert!(rt.state.notice.as_ref().is_some_and(|notice| {
        notice.tone == NoticeTone::Success && notice.text == "Uninstalled Zeta Calc"
    }));
    assert!(
        host.huds()
            .iter()
            .any(|(title, body)| title == "Uninstalled" && body == "Zeta Calc")
    );

    rt.update(|s, tx| {
        s.finish_packaged_uninstall(
            "Zeta Calc".into(),
            "Microsoft.ZetaCalc_8wekyb3d8bbwe!App".into(),
            Err("Access denied".into()),
            tx,
        )
    });
    assert!(rt.state.notice.as_ref().is_some_and(|notice| {
        notice.tone == NoticeTone::Error
            && notice
                .text
                .contains("Could not uninstall Zeta Calc: Access denied")
    }));
    assert!(
        host.huds()
            .iter()
            .any(|(title, body)| title == "Uninstall failed" && body.contains("Access denied"))
    );
}

#[test]
fn classic_uninstall_completion_prunes_cached_app_immediately() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "visual");
    assert_eq!(rt.state.results[0].title, "Visual Studio Code");
    let shortcut = rt
        .state
        .catalog
        .apps
        .iter()
        .find(|app| app.name == "Visual Studio Code")
        .unwrap()
        .path
        .clone();
    let before_refresh = host.refresh_apps_calls();
    rt.update(|s, tx| s.finish_classic_uninstall("Visual Studio Code".into(), shortcut, tx));
    assert!(
        rt.state
            .catalog
            .apps
            .iter()
            .all(|app| app.name != "Visual Studio Code")
    );
    assert!(
        rt.state
            .results
            .iter()
            .all(|row| row.title != "Visual Studio Code"),
        "stale app row is removed from the visible results"
    );
    assert_eq!(host.refresh_apps_calls(), before_refresh + 1);
    assert!(rt.state.notice.as_ref().is_some_and(|notice| {
        notice.tone == NoticeTone::Success && notice.text == "Uninstalled Visual Studio Code"
    }));
    assert!(
        host.huds()
            .iter()
            .any(|(title, body)| title == "Uninstalled" && body == "Visual Studio Code")
    );
}

#[test]
fn uninstall_completion_does_not_steal_focus_from_open_panel() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "visual");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(rt.state.panel_open);
    assert_eq!(rt.presented_focus_key(), Some("panel-filter"));
    rt.update(|s, tx| {
        s.finish_packaged_uninstall(
            "Other App".into(),
            "Other.Publisher_1234567890!App".into(),
            Ok(()),
            tx,
        )
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.panel_open);
    assert_eq!(
        rt.presented_focus_key(),
        Some("panel-filter"),
        "background uninstall completion must not pull focus back to the query"
    );
}

#[test]
fn launching_dead_shortcut_with_existing_lnk_prunes_catalog_entry() {
    let dir = tempfile::tempdir().unwrap();
    let shortcut = dir.path().join("Visual Studio Code.lnk");
    std::fs::write(&shortcut, "not a real link").unwrap();
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        let app = s
            .catalog
            .apps
            .iter_mut()
            .find(|app| app.name == "Visual Studio Code")
            .expect("fixture app");
        app.path = shortcut.clone();
        s.invalidate_snapshot();
    });
    host.set_shortcut_dead(&shortcut, true);
    host.set_launch_error(Some("file not found (error 2)"));
    paste(&mut rt, "visual");
    assert_eq!(rt.state.results[0].title, "Visual Studio Code");
    let before_refresh = host.refresh_apps_calls();
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.visible);
    assert!(
        rt.state
            .catalog
            .apps
            .iter()
            .all(|app| app.name != "Visual Studio Code"),
        "dead shortcut with an existing .lnk should be pruned"
    );
    assert!(
        rt.state
            .results
            .iter()
            .all(|row| row.title != "Visual Studio Code")
    );
    assert!(rt.state.notice.as_ref().is_some_and(|notice| {
        notice.tone == NoticeTone::Info
            && notice
                .text
                .contains("Visual Studio Code is no longer installed")
    }));
    assert_eq!(host.refresh_apps_calls(), before_refresh + 1);
}

#[test]
fn launching_missing_app_shortcut_prunes_stale_catalog_entry() {
    let (mut rt, host) = runtime();
    host.set_launch_error(Some("file not found (error 2)"));
    paste(&mut rt, "visual");
    assert_eq!(rt.state.results[0].title, "Visual Studio Code");
    let before_refresh = host.refresh_apps_calls();
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.visible);
    assert!(
        rt.state
            .catalog
            .apps
            .iter()
            .all(|app| app.name != "Visual Studio Code")
    );
    assert!(
        rt.state
            .results
            .iter()
            .all(|row| row.title != "Visual Studio Code")
    );
    assert!(rt.state.notice.as_ref().is_some_and(|notice| {
        notice.tone == NoticeTone::Info
            && notice
                .text
                .contains("Visual Studio Code is no longer installed")
    }));
    assert_eq!(host.refresh_apps_calls(), before_refresh + 1);
}

#[test]
fn action_panel_filters_actions_by_typing_and_clears_on_close() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "win ");
    paste(&mut rt, "terminal");
    assert_eq!(rt.state.results[0].title, "Windows Terminal");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(rt.state.panel_open);
    assert_eq!(rt.presented_focus_key(), Some("panel-filter"));
    let all_count = rt.state.panel_actions.len();

    // Typing filters while the panel stays open; no-results keeps the panel visible.
    paste(&mut rt, "path");
    assert!(rt.state.panel_open);
    assert_eq!(rt.state.panel_actions, vec![PanelAction::CopyPath]);
    assert_eq!(rt.state.panel_selected, 0);
    assert!(rt.find("panel-actions").is_some());

    paste(&mut rt, "zzzz");
    assert!(rt.state.panel_open);
    assert!(rt.state.panel_actions.is_empty());
    assert!(rt.find("panel-filter").is_some());

    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.panel_open);
    assert_eq!(rt.presented_focus_key(), Some("query"));
    assert!(rt.state.panel_filter.text.is_empty());

    // Reopening starts with the full unfiltered list again.
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert_eq!(rt.state.panel_actions.len(), all_count);
    assert!(!rt.state.panel_actions.is_empty());

    // Filtering to Copy Path and pressing Enter runs it.
    paste(&mut rt, "path");
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.panel_open);
    assert_eq!(host.copied(), vec!["Windows Terminal".to_owned()]);
}

#[test]
fn action_panel_direct_shortcuts_run_available_actions() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "visual");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    let ctrl_shift = Mods {
        shift: true,
        ..ctrl()
    };

    // Ctrl+Shift+C copies the path without hunting through the list.
    send(&mut rt, with_mods(Key::Command('c'), ctrl_shift));
    assert!(!rt.state.panel_open);
    assert_eq!(host.copied().len(), 1);
    assert!(host.copied()[0].ends_with("Visual Studio Code.lnk"));

    // Ctrl+Shift+Enter runs as administrator.
    let (mut rt, host) = runtime();
    paste(&mut rt, "visual");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    send(&mut rt, with_mods(Key::Enter, ctrl_shift));
    assert_eq!(host.admin_launches().len(), 1);
    assert!(!rt.state.visible);

    // Adding Alt must not trigger RunAsAdmin.
    let (mut rt, host) = runtime();
    paste(&mut rt, "visual");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    let ctrl_alt_shift = Mods {
        alt: true,
        shift: true,
        ..ctrl()
    };
    send(&mut rt, with_mods(Key::Enter, ctrl_alt_shift));
    assert!(host.admin_launches().is_empty());
    assert!(rt.state.panel_open);
    assert!(rt.state.visible);

    // Ctrl+Enter in the panel copies a clipboard item without pasting.
    let (mut rt, host) = runtime();
    paste(&mut rt, "cb ");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    send(&mut rt, with_mods(Key::Enter, ctrl()));
    assert_eq!(host.copied().len(), 1);
    assert!(host.pasted().is_empty());
    assert!(!rt.state.visible);

    // Ctrl+Del deletes the selected clipboard item from inside the panel.
    let (mut rt, host) = runtime();
    paste(&mut rt, "cb ");
    let before = rt.state.clipboard.len();
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    send(&mut rt, with_mods(Key::Delete, ctrl()));
    assert_eq!(rt.state.clipboard.len(), before - 1);
    assert!(!rt.state.panel_open);
    assert!(rt.state.visible);
    assert_eq!(
        host.clipboard_commands().last(),
        Some(&crate::platform::ClipboardCommand::Persist)
    );
}

#[test]
fn action_panel_filters_and_runs_clipboard_transform() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "cb ");
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.results[1].id, "clip-demo-2");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(
        rt.state.panel_actions.len() > 10,
        "clipboard row exposes many transforms"
    );
    paste(&mut rt, "snake");
    assert_eq!(
        rt.state.panel_actions,
        vec![PanelAction::Transform(
            crate::transforms::TextTransform::SnakeCase
        )]
    );
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.copied().len(), 1);
    assert!(
        host.copied()[0].starts_with("the_quick_brown_fox_jumps_over_the_lazy_dog"),
        "copied: {}",
        host.copied()[0]
    );
    assert!(!rt.state.visible);
}

#[test]
fn action_panel_runs_as_administrator_and_handles_cancellation() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "visual");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    let index = rt
        .state
        .panel_actions
        .iter()
        .position(|a| *a == PanelAction::RunAsAdmin)
        .unwrap();
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.panel_selected, index);
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.admin_launches().len(), 1);
    assert!(matches!(
        host.admin_launches()[0],
        LaunchTarget::Shortcut(_)
    ));
    assert!(!rt.state.visible);

    // UAC cancellation (host error) reopens with an error notice and keeps state usable.
    let (mut rt, host) = runtime();
    host.set_admin_error(Some("The operation was cancelled by the user (error 1223)"));
    paste(&mut rt, "visual");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    send(&mut rt, key(Key::Down));
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.visible, "cancelled elevation reopens the deck");
    assert_eq!(
        rt.state.notice.as_ref().map(|n| n.tone),
        Some(NoticeTone::Error)
    );
    assert!(
        rt.state
            .notice
            .as_ref()
            .unwrap()
            .text
            .contains("administrator")
    );
}

#[test]
fn action_panel_pins_hides_and_restores_items() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "calculator");
    assert_eq!(rt.state.results[0].title, "Calculator");
    let app_id = rt.state.results[0].id.clone();
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    let index = rt
        .state
        .panel_actions
        .iter()
        .position(|a| *a == PanelAction::TogglePin)
        .unwrap();
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.local.is_pinned(&app_id));
    assert_eq!(rt.state.query.text, "calculator", "pin keeps query");
    assert!(!rt.state.panel_open);

    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    let index = rt
        .state
        .panel_actions
        .iter()
        .position(|a| *a == PanelAction::ToggleHidden)
        .unwrap();
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.local.is_hidden(&app_id));
    assert!(!rt.state.local.is_pinned(&app_id), "hiding unpins");
    assert!(rt.state.results.iter().all(|r| r.id != app_id));

    // Restore from Settings → Hidden & Pinned.
    rt.update(|s, tx| s.open_subview(SubView::HiddenPinned, tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("managed-0").is_some());
    rt.update(|s, tx| s.unhide_item(&app_id.clone(), tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.local.is_hidden(&app_id));
    assert!(rt.state.managed_items().is_empty());
}

#[test]
fn kill_process_requires_confirmation_and_then_terminates() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "win ");
    paste(&mut rt, "terminal");
    assert_eq!(rt.state.results[0].title, "Windows Terminal");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    let index = rt
        .state
        .panel_actions
        .iter()
        .position(|a| *a == PanelAction::KillProcess)
        .unwrap();
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert!(matches!(
        rt.state.modal,
        Modal::KillProcess { pid: 4424, .. }
    ));
    assert!(rt.find("kill-dialog").is_some());
    assert_eq!(rt.presented_focus_key(), Some("modal-kill"));
    assert!(
        host.killed_pids().is_empty(),
        "nothing is killed before confirming"
    );

    // Esc cancels without killing.
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.modal, Modal::None);
    assert!(host.killed_pids().is_empty());

    // Reopen and confirm.
    rt.update(|s, _| {
        s.modal = Modal::KillProcess {
            pid: 4424,
            name: "Windows Terminal".into(),
        }
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("modal-kill"));
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.killed_pids(), vec![4424]);
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(
        rt.state.notice.as_ref().map(|n| n.tone),
        Some(NoticeTone::Success)
    );
}

// ---- Clipboard & snippets --------------------------------------------------------------------

#[test]
fn clipboard_enter_pastes_and_ctrl_enter_copies_only() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "cb ");
    assert_eq!(rt.state.scope, Scope::Clipboard);
    assert_eq!(rt.state.results[0].id, "clip-demo-1");
    assert!(rt.find("clip-preview").is_some());

    // Enter: copy -> hide -> paste into the restored previous window.
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        host.copied(),
        vec!["cargo test --workspace --all-targets".to_owned()]
    );
    assert_eq!(
        host.pasted(),
        vec![("cargo test --workspace --all-targets".to_owned(), 0)]
    );
    assert!(!rt.state.visible);
    assert_eq!(host.huds()[0].0, "Pasted");
    assert!(rt.state.clipboard.read().entries[0].id == "clip-demo-1");

    // Ctrl+Enter copies only, never pastes.
    let (mut rt, host) = runtime();
    paste(&mut rt, "cb ");
    send(&mut rt, key(Key::Down));
    let text = match &rt.state.results[1].action {
        crate::model::Action::PasteClipboard { text, .. } => text.clone(),
        other => panic!("unexpected action {other:?}"),
    };
    send(&mut rt, with_mods(Key::Enter, ctrl()));
    assert_eq!(host.copied(), vec![text]);
    assert!(host.pasted().is_empty(), "Ctrl+Enter must not paste");
    assert!(!rt.state.visible);
    assert_eq!(host.huds()[0].0, "Copied");
}

#[test]
fn failed_paste_stays_copied_and_reports_through_hud() {
    let (mut rt, host) = runtime();
    host.set_paste_error(Some("the previous window did not regain focus"));
    paste(&mut rt, "cb ");
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.copied().len(), 1, "the item is still copied");
    assert!(host.pasted().is_empty());
    assert!(!rt.state.visible, "failures do not reopen and steal focus");
    let hud = &host.huds()[0];
    assert_eq!(hud.0, "Copied - couldn't paste here");
    assert!(hud.1.contains("focus"));
}

#[test]
fn clipboard_delete_and_clear_confirmation_keep_deck_open() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "cb ");
    send(&mut rt, key(Key::Down));
    let second_id = rt.state.results[1].id.clone();
    let before = rt.state.clipboard.len();
    send(&mut rt, with_mods(Key::Delete, ctrl()));
    assert_eq!(rt.state.clipboard.len(), before - 1);
    assert!(
        rt.state
            .clipboard
            .read()
            .entries
            .iter()
            .all(|c| c.id != second_id)
    );
    assert_eq!(
        host.clipboard_commands().last(),
        Some(&crate::platform::ClipboardCommand::Persist)
    );
    assert!(rt.state.visible);
    assert_eq!(
        rt.state.notice.as_ref().map(|n| n.tone),
        Some(NoticeTone::Success)
    );

    // Clear asks first; Cancel keeps everything.
    rt.update(|s, tx| s.open_clear_modal(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, Modal::ClearClipboard);
    assert_eq!(rt.presented_focus_key(), Some("modal-clear"));
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.modal, Modal::None);
    assert!(!rt.state.clipboard.is_empty());

    rt.update(|s, tx| s.open_clear_modal(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("modal-clear"));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.clipboard.len(), 0);
    assert_eq!(rt.state.modal, Modal::None);
    assert!(rt.state.visible);
    assert!(rt.state.notice.as_ref().unwrap().text.contains("Cleared"));
}

#[test]
fn clipboard_split_preview_renders_text_color_and_image_entries() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "cb ");
    // Multi-line text.
    rt.update(|s, _| s.selected = 1);
    rt.frame(1.0 / 60.0);
    assert!(rt.find("clip-preview").is_some());
    assert!(rt.find("clip-preview-body").is_some());
    assert_eq!(rt.state.selected_row().unwrap().id, "clip-demo-2");
    // Colour swatch.
    let color_index = rt
        .state
        .results
        .iter()
        .position(|r| r.id == "clip-demo-4")
        .unwrap();
    rt.update(|s, _| s.selected = color_index);
    rt.frame(1.0 / 60.0);
    assert!(rt.find("clip-color-swatch").is_some());
    let clip = rt.state.clipboard.read().entries.clone();
    let color = clip.iter().find(|c| c.id == "clip-demo-4").unwrap();
    assert_eq!(color.kind, ClipKind::Color);
    // Image preview uses cached pixels.
    let image_index = rt
        .state
        .results
        .iter()
        .position(|r| r.id == "clip-demo-image")
        .unwrap();
    rt.update(|s, _| {
        s.selected = image_index;
        s.clip_preview = Some((
            "clip-demo-image".into(),
            crate::fixtures::demo_image_pixels(),
        ));
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.find("clip-image").is_some());
}

#[test]
fn clipboard_image_entries_request_bounded_assets_only_while_visible() {
    use crate::model::ClipEntry;
    use crate::platform::ClipImageKind;
    let (mut rt, host) = runtime();
    rt.update(|s, tx| s.hide(tx));
    rt.update(|s, tx| {
        s.paths.clipboard_images = Some(std::path::PathBuf::from("C:/data/clipboard-images"));
        let now = s.now;
        s.clipboard.replace_all(vec![ClipEntry::from_image(
            "clip-new-image".into(),
            "img-abc.png".into(),
            32,
            24,
            now,
        )]);
        s.set_query_text("");
        s.show(tx);
        s.set_scope(Scope::Clipboard, tx);
    });
    rt.frame(1.0 / 60.0);
    let requests: Vec<_> = host
        .clip_image_requests()
        .into_iter()
        .filter(|request| request.clip_id == "clip-new-image")
        .collect();
    assert_eq!(requests.len(), 2, "one thumbnail and one preview");
    let thumb = requests
        .iter()
        .find(|request| request.kind == ClipImageKind::Thumbnail)
        .unwrap();
    let preview = requests
        .iter()
        .find(|request| request.kind == ClipImageKind::Preview)
        .unwrap();
    assert!(thumb.path.ends_with("img-abc.png"));
    assert!(preview.path.ends_with("img-abc.png"));
    assert_eq!(thumb.generation, preview.generation);
    let generation = thumb.generation;
    let pixels = rune::Pixels::from_rgba(1, 1, vec![255, 0, 0, 255]);
    rt.update(|s, _| {
        s.finish_clip_image(
            generation,
            "clip-new-image",
            ClipImageKind::Thumbnail,
            Some(pixels.clone()),
        );
    });
    rt.update(|s, _| {
        s.finish_clip_image(
            generation,
            "clip-new-image",
            ClipImageKind::Preview,
            Some(pixels),
        );
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.clip_thumbs.contains_key("clip-new-image"));
    assert_eq!(
        rt.state.clip_preview.as_ref().map(|(id, _)| id.as_str()),
        Some("clip-new-image")
    );
    // Hiding releases both asset caches and invalidates in-flight completions.
    rt.update(|s, tx| s.hide(tx));
    assert!(rt.state.clip_thumbs.is_empty());
    assert!(rt.state.clip_preview.is_none());
    rt.update(|s, _| {
        s.finish_clip_image(
            generation,
            "clip-new-image",
            ClipImageKind::Preview,
            Some(rune::Pixels::from_rgba(1, 1, vec![0, 255, 0, 255])),
        );
    });
    assert!(rt.state.clip_preview.is_none());
}

#[test]
fn hidden_state_skips_image_decodes_and_icon_cache_stays_bounded() {
    use crate::model::ClipEntry;
    let (mut rt, host) = runtime();
    rt.update(|s, tx| s.hide(tx));
    assert!(host.clip_image_requests().is_empty());
    assert!(
        !host.clip_image_cancels().is_empty(),
        "hiding must invalidate queued clipboard image work"
    );
    rt.update(|s, _| {
        s.paths.clipboard_images = Some(std::path::PathBuf::from("C:/data/clipboard-images"));
        let now = s.now;
        s.clipboard.replace_all(vec![ClipEntry::from_image(
            "clip-hidden-image".into(),
            "img-hidden.png".into(),
            64,
            48,
            now,
        )]);
        s.on_clipboard_changed();
    });
    assert!(
        host.clip_image_requests().is_empty(),
        "hidden clipboard changes must not decode image pixels"
    );

    rt.update(|s, tx| s.show(tx));
    let icon_count = host.icon_requests().len();
    assert!(icon_count > 0, "visible rows request icons lazily");
    rt.update(|s, _| {
        let batch = (0..260)
            .map(|i| {
                (
                    format!("test-icon-{i}"),
                    rune::Pixels::from_rgba(1, 1, vec![255, 0, 0, 255]),
                )
            })
            .collect();
        s.finish_icon_batch(batch);
    });
    assert!(rt.state.icons.len() <= 192, "icon pixel cache is bounded");
    rt.update(|s, tx| s.hide(tx));
    assert!(rt.state.icons.is_empty(), "hiding clears decoded icons");
    assert!(rt.state.clip_thumbs.is_empty());
    assert!(rt.state.clip_preview.is_none());
}

#[test]
fn poll_app_registers_both_hotkeys_independently_with_raw_chords() {
    use crate::model::HotkeyTarget;
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.shortcuts_ready = false;
        s.shortcut_attempts = 0;
        s.startup_warning = None;
        s.settings.hotkey = "alt+space".into();
        s.hotkey = "Alt+Space".into();
        s.settings.clipboard_hotkey = "ctrl+alt+j".into();
    });
    rt.update(|s, tx| {
        let _ = crate::app::poll_app(s, 0.0, tx);
        assert!(s.shortcuts_ready);
    });
    let updates = host.hotkey_updates();
    assert!(updates.contains(&(HotkeyTarget::Main, "alt+space".into())));
    assert!(updates.contains(&(HotkeyTarget::Clipboard, "ctrl+alt+j".into())));

    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.shortcuts_ready = false;
        s.shortcut_attempts = 0;
        s.startup_warning = None;
        s.settings.hotkey = "not a chord".into();
        s.settings.clipboard_hotkey = "ctrl+alt+j".into();
    });
    rt.update(|s, tx| {
        assert!(crate::app::poll_app(s, 0.0, tx));
    });
    assert!(
        host.hotkey_updates()
            .iter()
            .any(|(target, chord)| *target == HotkeyTarget::Clipboard && chord == "ctrl+alt+j"),
        "clipboard hotkey still registers when the main hotkey conflicts"
    );
    assert!(
        rt.state
            .startup_warning
            .as_deref()
            .is_some_and(|warning| warning.contains("not a chord"))
    );
}

#[test]
fn startup_hotkey_conflict_warns_with_rebind_hint_and_keeps_other_bindings() {
    use crate::model::HotkeyTarget;
    use crate::platform::HotkeyErrorKind;

    // Main hotkey conflicts with another app: distinct message + rebind CTA, clipboard
    // unaffected. Injection is chord-keyed like a real OS conflict: only attempts at that
    // chord fail, whatever the target.
    let (mut rt, host) = runtime();
    host.set_hotkey_error("alt+space", Some(HotkeyErrorKind::Conflict));
    rt.update(|s, _| {
        s.shortcuts_ready = false;
        s.shortcut_attempts = 0;
        s.startup_warning = None;
        s.settings.hotkey = "alt+space".into();
        s.settings.clipboard_hotkey = "ctrl+alt+j".into();
    });
    rt.update(|s, tx| {
        let _ = crate::app::poll_app(s, 0.0, tx);
        assert!(s.shortcuts_ready, "a conflict must not retry forever");
    });
    let warning = rt.state.startup_warning.clone().unwrap_or_default();
    assert!(
        warning.contains("Alt+Space is already registered by another app"),
        "distinct conflict message, got: {warning}"
    );
    assert!(
        warning.contains("Open Settings to choose another hotkey"),
        "rebind call-to-action, got: {warning}"
    );
    let updates = host.hotkey_updates();
    assert!(
        !updates
            .iter()
            .any(|(target, _)| *target == HotkeyTarget::Main),
        "conflicting main hotkey must not register"
    );
    assert!(
        updates
            .iter()
            .any(|(target, chord)| { *target == HotkeyTarget::Clipboard && chord == "ctrl+alt+j" }),
        "clipboard hotkey still registers independently"
    );

    // Clipboard hotkey conflicts: distinct message + rebind CTA, main unaffected.
    let (mut rt, host) = runtime();
    host.set_hotkey_error("ctrl+alt+j", Some(HotkeyErrorKind::Conflict));
    rt.update(|s, _| {
        s.shortcuts_ready = false;
        s.shortcut_attempts = 0;
        s.startup_warning = None;
        s.settings.hotkey = "alt+space".into();
        s.settings.clipboard_hotkey = "ctrl+alt+j".into();
    });
    rt.update(|s, tx| {
        let _ = crate::app::poll_app(s, 0.0, tx);
        assert!(s.shortcuts_ready);
    });
    let warning = rt.state.startup_warning.clone().unwrap_or_default();
    assert!(
        warning.contains("Clipboard hotkey: Ctrl+Alt+J is already registered by another app"),
        "distinct clipboard conflict message, got: {warning}"
    );
    assert!(
        warning.contains("Open Settings to choose another hotkey"),
        "rebind call-to-action, got: {warning}"
    );
    let updates = host.hotkey_updates();
    assert!(
        updates
            .iter()
            .any(|(target, chord)| { *target == HotkeyTarget::Main && chord == "alt+space" }),
        "main hotkey still registers independently"
    );
    assert!(
        !updates
            .iter()
            .any(|(target, _)| *target == HotkeyTarget::Clipboard),
        "conflicting clipboard hotkey must not register"
    );
}

#[test]
fn startup_hotkey_not_running_retries_on_typed_error_before_warning() {
    use crate::model::HotkeyTarget;

    // The shortcut-service condition is global (rune-wide), so while it is down nothing
    // registers and no warning fires yet; the retry loop keeps polling.
    let (mut rt, host) = runtime();
    host.set_shortcut_service_down(true);
    rt.update(|s, _| {
        s.shortcuts_ready = false;
        s.shortcut_attempts = 0;
        s.startup_warning = None;
        s.settings.hotkey = "alt+space".into();
        s.settings.clipboard_hotkey = "ctrl+alt+j".into();
    });
    rt.update(|s, tx| {
        let _ = crate::app::poll_app(s, 0.0, tx);
        assert!(!s.shortcuts_ready, "NotRunning keeps the retry loop alive");
        assert_eq!(s.shortcut_attempts, 1);
        assert!(
            s.startup_warning.is_none(),
            "no warning while the retry loop is still running"
        );
    });
    assert!(
        host.hotkey_updates().is_empty(),
        "nothing registers while the shortcut service is down"
    );

    // Once the service is back, the same poll registers both hotkeys without any warning.
    host.set_shortcut_service_down(false);
    rt.update(|s, tx| {
        let _ = crate::app::poll_app(s, 0.0, tx);
        assert!(s.shortcuts_ready);
        assert!(s.startup_warning.is_none());
    });
    let updates = host.hotkey_updates();
    assert!(
        updates
            .iter()
            .any(|(target, chord)| { *target == HotkeyTarget::Main && chord == "alt+space" }),
        "main hotkey registers once the service is back"
    );
    assert!(
        updates
            .iter()
            .any(|(target, chord)| { *target == HotkeyTarget::Clipboard && chord == "ctrl+alt+j" }),
        "clipboard hotkey registers once the service is back"
    );
}

#[test]
fn startup_hotkey_persistent_not_running_warns_with_service_guidance() {
    // Retry exhaustion: the service never came up, so both hotkeys warn with chord context
    // and service guidance instead of a rebind hint that could not fix anything.
    let (mut rt, host) = runtime();
    host.set_shortcut_service_down(true);
    rt.update(|s, _| {
        s.shortcuts_ready = false;
        s.shortcut_attempts = u8::MAX; // retry budget already exhausted
        s.startup_warning = None;
        s.settings.hotkey = "alt+space".into();
        s.settings.clipboard_hotkey = "ctrl+alt+j".into();
    });
    rt.update(|s, tx| {
        let _ = crate::app::poll_app(s, 0.0, tx);
        assert!(s.shortcuts_ready, "exhausted retries stop retrying");
    });
    let warning = rt.state.startup_warning.clone().unwrap_or_default();
    assert!(
        warning.contains("Could not register Alt+Space: the shortcut service is not running yet"),
        "main warning names its chord, got: {warning}"
    );
    assert!(
        warning.contains(
            "Clipboard hotkey: Could not register Ctrl+Alt+J: the shortcut service is not running yet"
        ),
        "clipboard warning names its chord, got: {warning}"
    );
    assert!(
        warning.contains("retries automatically on the next launch"),
        "service guidance, got: {warning}"
    );
    assert!(
        !warning.contains("Open Settings"),
        "rebinding cannot fix a stopped service, got: {warning}"
    );
}

#[test]
fn startup_hotkey_non_chord_failures_use_variant_guidance() {
    use crate::platform::HotkeyErrorKind;

    // Permission denied: chord context plus permission guidance, not a rebind hint.
    let (mut rt, host) = runtime();
    host.set_hotkey_error("alt+space", Some(HotkeyErrorKind::PermissionDenied));
    rt.update(|s, _| {
        s.shortcuts_ready = false;
        s.shortcut_attempts = 0;
        s.startup_warning = None;
        s.settings.hotkey = "alt+space".into();
        s.settings.clipboard_hotkey = String::new();
    });
    rt.update(|s, tx| {
        let _ = crate::app::poll_app(s, 0.0, tx);
    });
    let warning = rt.state.startup_warning.clone().unwrap_or_default();
    assert!(
        warning.contains("Could not register Alt+Space: shortcut permission was declined"),
        "chord context, got: {warning}"
    );
    assert!(warning.contains("permission prompt"), "got: {warning}");
    assert!(!warning.contains("Open Settings"), "got: {warning}");

    // Unsupported session: chord context plus tray guidance, not a rebind hint.
    let (mut rt, host) = runtime();
    host.set_hotkey_error("alt+space", Some(HotkeyErrorKind::Unsupported));
    rt.update(|s, _| {
        s.shortcuts_ready = false;
        s.shortcut_attempts = 0;
        s.startup_warning = None;
        s.settings.hotkey = "alt+space".into();
        s.settings.clipboard_hotkey = String::new();
    });
    rt.update(|s, tx| {
        let _ = crate::app::poll_app(s, 0.0, tx);
    });
    let warning = rt.state.startup_warning.clone().unwrap_or_default();
    assert!(
        warning.contains(
            "Could not register Alt+Space: global shortcuts are unsupported in this desktop session"
        ),
        "chord context, got: {warning}"
    );
    assert!(warning.contains("tray icon"), "got: {warning}");
    assert!(!warning.contains("Open Settings"), "got: {warning}");
}

#[test]
fn startup_hotkey_backend_failure_names_chord_with_rebind_hint() {
    use crate::platform::HotkeyErrorKind;

    // Raw backend details gain chord context on both main and clipboard and keep the rebind
    // hint, because a backend refusal is often chord-specific (for example a Windows
    // RegisterHotKey access-denied when another app holds the chord).
    let (mut rt, host) = runtime();
    host.set_hotkey_error(
        "alt+space",
        Some(HotkeyErrorKind::Backend("native status 5".into())),
    );
    host.set_hotkey_error(
        "ctrl+alt+j",
        Some(HotkeyErrorKind::Backend("native status 5".into())),
    );
    rt.update(|s, _| {
        s.shortcuts_ready = false;
        s.shortcut_attempts = 0;
        s.startup_warning = None;
        s.settings.hotkey = "alt+space".into();
        s.settings.clipboard_hotkey = "ctrl+alt+j".into();
    });
    rt.update(|s, tx| {
        let _ = crate::app::poll_app(s, 0.0, tx);
    });
    let warning = rt.state.startup_warning.clone().unwrap_or_default();
    assert!(
        warning.contains("Could not register Alt+Space: native status 5"),
        "main chord context, got: {warning}"
    );
    assert!(
        warning.contains("Clipboard hotkey: Could not register Ctrl+Alt+J: native status 5"),
        "clipboard chord context, got: {warning}"
    );
    assert!(
        warning.contains("Open Settings to choose another hotkey"),
        "rebind hint, got: {warning}"
    );
}

#[test]
fn live_rebind_conflict_shows_distinct_error_and_recovers() {
    use crate::model::HotkeyTarget;
    use crate::platform::HotkeyErrorKind;

    let (mut rt, host) = runtime();
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    assert!(rt.state.settings_window_open);

    host.set_hotkey_error("ctrl+shift+v", Some(HotkeyErrorKind::Conflict));
    rt.update(|s, tx| s.start_recording_hotkey(HotkeyTarget::Clipboard, tx));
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

    // The conflict is distinct from an invalid chord and keeps the recorder open for a retry.
    let notice = rt.state.settings_notice.clone().unwrap_or_else(|| {
        panic!("expected a settings notice after the conflicting rebind");
    });
    assert_eq!(notice.tone, NoticeTone::Error);
    assert!(
        notice
            .text
            .contains("Ctrl+Shift+V is already registered by another app"),
        "distinct conflict message, got: {}",
        notice.text
    );
    assert!(
        notice.text.contains("try another combination"),
        "rebind call-to-action, got: {}",
        notice.text
    );
    assert_eq!(
        rt.state.recording_hotkey,
        Some(HotkeyTarget::Clipboard),
        "recording stays open so another chord can be pressed immediately"
    );
    assert!(
        rt.state.settings.clipboard_hotkey.is_empty(),
        "a conflicting rebind must not persist"
    );
    assert!(
        !host.hotkey_updates().iter().any(|(target, chord)| {
            *target == HotkeyTarget::Clipboard && chord == "ctrl+shift+v"
        }),
        "the conflicting chord must not reach the host log as registered"
    );

    // Clearing the conflict lets the very next recorded chord succeed.
    host.set_hotkey_error("ctrl+shift+v", None);
    send(
        &mut rt,
        with_mods(
            Key::Text("b".into()),
            Mods {
                ctrl: true,
                shift: true,
                ..Mods::default()
            },
        ),
    );
    assert_eq!(rt.state.recording_hotkey, None);
    assert_eq!(rt.state.settings.clipboard_hotkey, "ctrl+shift+b");
    assert!(
        host.hotkey_updates().iter().any(|(target, chord)| {
            *target == HotkeyTarget::Clipboard && chord == "ctrl+shift+b"
        }),
        "the follow-up chord registers after the conflict clears"
    );
}

#[test]
fn live_rebind_service_down_uses_service_guidance() {
    use crate::model::HotkeyTarget;

    let (mut rt, host) = runtime();
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    assert!(rt.state.settings_window_open);

    host.set_shortcut_service_down(true);
    rt.update(|s, tx| s.start_recording_hotkey(HotkeyTarget::Clipboard, tx));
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

    let notice = rt.state.settings_notice.clone().unwrap_or_else(|| {
        panic!("expected a settings notice after the failed rebind");
    });
    assert_eq!(notice.tone, NoticeTone::Error);
    assert!(
        notice
            .text
            .contains("Could not register Ctrl+Shift+V: the shortcut service is not running yet"),
        "chord context, got: {}",
        notice.text
    );
    assert!(
        notice.text.contains("try again shortly"),
        "service guidance, got: {}",
        notice.text
    );
    assert!(
        !notice.text.contains("try another combination"),
        "rebinding cannot fix a stopped service, got: {}",
        notice.text
    );
    assert_eq!(
        rt.state.recording_hotkey,
        Some(HotkeyTarget::Clipboard),
        "recording stays open so the chord can be retried"
    );

    // Service recovery lets the very next recorded chord succeed.
    host.set_shortcut_service_down(false);
    send(
        &mut rt,
        with_mods(
            Key::Text("b".into()),
            Mods {
                ctrl: true,
                shift: true,
                ..Mods::default()
            },
        ),
    );
    assert_eq!(rt.state.recording_hotkey, None);
    assert_eq!(rt.state.settings.clipboard_hotkey, "ctrl+shift+b");
}

#[test]
fn entry_hotkey_conflict_reports_issue_and_keeps_other_entries() {
    use crate::model::HotkeyTarget;
    use crate::platform::HotkeyErrorKind;

    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.local
            .app_hotkeys
            .insert("app:visual-studio-code".into(), "ctrl+alt+v".into());
        s.local
            .app_hotkeys
            .insert("app:microsoft-edge".into(), "ctrl+alt+m".into());
    });
    // Chord-keyed like a real OS conflict: only the entry attempting ctrl+alt+v fails.
    host.set_hotkey_error("ctrl+alt+v", Some(HotkeyErrorKind::Conflict));
    rt.update(|s, _| s.sync_entry_hotkeys());

    assert!(
        rt.state.entry_hotkey_issues.iter().any(|issue| {
            issue.contains("app:visual-studio-code")
                && issue.contains("Ctrl+Alt+V is already registered by another app")
        }),
        "distinct conflict issue for the failing entry, got: {:?}",
        rt.state.entry_hotkey_issues
    );
    let updates = host.hotkey_updates();
    assert!(
        !updates.iter().any(|(target, _)| matches!(
            target,
            HotkeyTarget::Entry(id) if id == "app:visual-studio-code"
        )),
        "the conflicting entry must not register"
    );
    assert!(
        updates.iter().any(|(target, chord)| {
            matches!(target, HotkeyTarget::Entry(id) if id == "app:microsoft-edge")
                && chord == "ctrl+alt+m"
        }),
        "other entry hotkeys still register independently"
    );
}

#[test]
fn closing_a_subview_reloads_cleared_clipboard_preview_and_icons() {
    use crate::platform::ClipImageKind;
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.clipboard_images = Some(std::path::PathBuf::from("C:/data/clipboard-images"));
        s.set_scope(Scope::Clipboard, tx);
        s.set_query_text("");
        if let Some(index) = s.results.iter().position(|row| row.id == "clip-demo-image") {
            s.selected = index;
        }
        s.refresh_panel_actions();
    });
    rt.update(|s, tx| s.open_subview(SubView::HiddenPinned, tx));
    assert!(rt.state.clip_preview.is_none());
    let requests = host.clip_image_requests();
    let superseded = requests
        .iter()
        .rev()
        .find(|request| {
            request.kind == ClipImageKind::Preview && request.clip_id == "clip-demo-image"
        })
        .unwrap()
        .clone();
    // A failure for the now-superseded preview must not poison the clip while Settings is open.
    rt.update(|s, _| {
        s.finish_clip_image(
            superseded.generation,
            &superseded.clip_id,
            ClipImageKind::Preview,
            None,
        );
    });
    let before = host.clip_image_requests().len();
    rt.update(|s, tx| s.close_subview(tx));
    rt.frame(1.0 / 60.0);
    let requests = host.clip_image_requests();
    assert!(
        requests[before..].iter().any(|request| {
            request.kind == ClipImageKind::Preview && request.clip_id == "clip-demo-image"
        }),
        "closing a subview must re-request the selected image preview after a superseded failure"
    );
}

#[test]
fn clipboard_image_scene_keeps_the_demo_preview_pixels() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| crate::fixtures::scene_clipboard_image(s));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.clip_preview.as_ref().map(|(id, _)| id.as_str()),
        Some("clip-demo-image")
    );
    assert!(rt.find("clip-image").is_some());
}

#[cfg(windows)]
#[test]
fn clipboard_files_entries_paste_copy_filter_and_panel() {
    let (mut rt, host) = runtime();
    let files = vec![r"C:\Temp\one.txt".to_owned(), r"C:\Temp\two.txt".to_owned()];
    rt.update(|s, tx| {
        s.clipboard.replace_all(vec![
            crate::model::ClipEntry::from_files("clip-files".into(), files.clone(), s.now),
            crate::model::ClipEntry::from_text("clip-text".into(), "ordinary text".into(), s.now),
        ]);
        s.set_scope(Scope::Clipboard, tx);
        s.set_query_text("");
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results.len(), 2);
    let files_row = rt
        .state
        .results
        .iter()
        .find(|row| row.id == "clip-files")
        .unwrap();
    assert_eq!(files_row.title, "one.txt +1 more");
    assert!(files_row.subtitle.contains("2 files"));
    rt.update(|s, tx| s.set_clip_filter(crate::model::ClipFilter::Files, tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results.len(), 1);
    assert_eq!(rt.state.results[0].id, "clip-files");
    assert!(rt.find("clip-files-preview").is_some());

    // Action panel offers Copy Files.
    rt.update(|s, tx| {
        assert!(s.open_panel(tx));
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.panel_actions.contains(&PanelAction::CopyOnly));
    assert_eq!(rt.state.panel_label(PanelAction::CopyOnly), "Copy Files");
    rt.update(|s, tx| s.close_panel(tx));
    rt.frame(1.0 / 60.0);

    // Enter copies CF_HDROP and pastes into the previous window.
    send(&mut rt, key(Key::Enter));
    let expected: Vec<std::path::PathBuf> = files.iter().map(std::path::PathBuf::from).collect();
    assert_eq!(host.copied_files(), vec![expected.clone()]);
    assert_eq!(host.pasted(), vec![(String::new(), 0)]);
    assert_eq!(host.huds().last().unwrap().0, "Pasted files");
    assert!(!rt.state.visible);

    // Ctrl+Enter copies only.
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.clipboard
            .replace_all(vec![crate::model::ClipEntry::from_files(
                "clip-files".into(),
                files.clone(),
                s.now,
            )]);
        s.set_scope(Scope::Clipboard, tx);
        s.set_query_text("");
    });
    rt.frame(1.0 / 60.0);
    send(&mut rt, with_mods(Key::Enter, ctrl()));
    assert_eq!(host.copied_files(), vec![expected]);
    assert!(host.pasted().is_empty());
    assert_eq!(host.huds().last().unwrap().0, "Copied files");
}

#[cfg(windows)]
#[test]
fn clipboard_ocr_requests_search_preview_and_toggle() {
    let (mut rt, host) = runtime();
    let image_path = std::path::PathBuf::from(r"C:\data\clipboard-images\img-ocr.png");
    rt.update(|s, tx| {
        s.paths.clipboard_images = Some(std::path::PathBuf::from(r"C:\data\clipboard-images"));
        s.clipboard
            .replace_all(vec![crate::model::ClipEntry::from_image(
                "clip-ocr".into(),
                "img-ocr.png".into(),
                320,
                200,
                s.now,
            )]);
        s.set_scope(Scope::Clipboard, tx);
        s.set_query_text("");
        s.on_clipboard_changed();
    });
    rt.frame(1.0 / 60.0);
    let requests = host.ocr_requests();
    assert!(
        requests
            .iter()
            .any(|request| request.id == "clip-ocr" && request.path == image_path)
    );
    assert!(
        !rt.state
            .panel_actions
            .contains(&crate::model::PanelAction::CopyOcrText),
        "Copy Text from Image should wait for extracted image text"
    );
    // Pending requests are not duplicated when the clipboard updates again.
    rt.update(|s, _| s.on_clipboard_changed());
    assert_eq!(host.ocr_requests().len(), requests.len());

    rt.update(|s, _| {
        s.finish_clipboard_ocr("clip-ocr", Some("Quarterly roadmap".into()));
    });
    rt.frame(1.0 / 60.0);
    let entry = rt.state.clipboard.read().entries[0].clone();
    assert_eq!(entry.ocr_text.as_deref(), Some("Quarterly roadmap"));
    assert_eq!(entry.ocr_version, crate::model::OCR_PIPELINE_VERSION);
    assert!(
        rt.state
            .panel_actions
            .contains(&crate::model::PanelAction::CopyOcrText)
    );
    assert!(
        host.clipboard_commands()
            .contains(&crate::platform::ClipboardCommand::Persist)
    );
    assert!(rt.find("clip-ocr-text").is_some());

    paste(&mut rt, "roadmap");
    assert_eq!(rt.state.results.len(), 1);
    assert_eq!(rt.state.results[0].id, "clip-ocr");

    // Turning OCR off clears stored text and search matches; turning it on re-requests OCR.
    rt.update(|s, _| s.toggle_ocr_images());
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.settings.ocr_images);
    assert!(rt.state.clipboard.read().entries[0].ocr_text.is_none());
    assert!(rt.state.results.is_empty());
    let before = host.ocr_requests().len();
    rt.update(|s, _| s.toggle_ocr_images());
    rt.frame(1.0 / 60.0);
    assert!(rt.state.settings.ocr_images);
    assert_eq!(host.ocr_requests().len(), before + 1);
}

#[test]
fn clipboard_reocrs_images_from_older_pipeline_versions() {
    let (mut rt, host) = runtime();
    let mut old =
        crate::model::ClipEntry::from_image("clip-old".into(), "img-old.png".into(), 535, 149, 100)
            .with_ocr_text(Some("Navman 2026/10/26 0 km/h".into()));
    old.ocr_version = 0;
    let current = crate::model::ClipEntry::from_image(
        "clip-current".into(),
        "img-current.png".into(),
        320,
        200,
        101,
    )
    .with_ocr_text(Some("Already current".into()));
    rt.update(|s, tx| {
        s.paths.clipboard_images = Some(std::path::PathBuf::from(r"C:\data\clipboard-images"));
        s.clipboard.replace_all(vec![old, current]);
        s.set_scope(Scope::Clipboard, tx);
        s.set_query_text("");
        s.on_clipboard_changed();
    });
    rt.frame(1.0 / 60.0);
    let requests = host.ocr_requests();
    assert_eq!(requests.len(), 1, "only the old OCR entry should re-run");
    assert_eq!(requests[0].id, "clip-old");

    rt.update(|s, _| {
        s.finish_clipboard_ocr(
            "clip-old",
            Some("Navman\n2026/10/26 09:49:46 0 km/h\nS 42°52'40.9\" E 147°19'38.9\"".into()),
        );
    });
    rt.frame(1.0 / 60.0);
    let entries = rt.state.clipboard.read().entries.clone();
    let refreshed = entries.iter().find(|entry| entry.id == "clip-old").unwrap();
    assert!(refreshed.ocr_text.as_deref().unwrap().contains("09:49:46"));
    assert_eq!(refreshed.ocr_version, crate::model::OCR_PIPELINE_VERSION);

    let before = host.ocr_requests().len();
    rt.update(|s, _| s.on_clipboard_changed());
    rt.frame(1.0 / 60.0);
    assert_eq!(
        host.ocr_requests().len(),
        before,
        "refreshed entries stay current"
    );
}

#[test]
fn clipboard_image_copy_text_action_and_shortcut() {
    let ctrl_shift = Mods {
        shift: true,
        ..ctrl()
    };
    let ocr_text = "Navman\n2026/10/26 09:49:46 0 km/h";

    // Copy Text from Image in the Action Panel copies the extracted text only.
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.clipboard_images = Some(std::path::PathBuf::from(r"C:\data\clipboard-images"));
        s.clipboard.replace_all(vec![
            crate::model::ClipEntry::from_image(
                "clip-ocr".into(),
                "img-ocr.png".into(),
                535,
                149,
                s.now,
            )
            .with_ocr_text(Some(ocr_text.into())),
        ]);
        s.set_scope(Scope::Clipboard, tx);
        s.set_query_text("");
    });
    rt.frame(1.0 / 60.0);
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    let copy_image = rt
        .state
        .panel_actions
        .iter()
        .position(|action| *action == crate::model::PanelAction::CopyImage)
        .expect("Copy Image action");
    let copy_text = rt
        .state
        .panel_actions
        .iter()
        .position(|action| *action == crate::model::PanelAction::CopyOcrText)
        .expect("Copy Text from Image action");
    assert!(
        copy_text > copy_image,
        "Copy Text from Image follows Copy Image"
    );
    assert_eq!(
        crate::model::PanelAction::CopyOcrText.label(),
        "Copy Text from Image"
    );
    assert_eq!(
        crate::model::PanelAction::CopyOcrText.shortcut_label(),
        Some("Ctrl+Shift+Enter")
    );
    assert!(rt.find("panel-actions").is_some());
    rt.update(|s, tx| s.activate_panel_index(copy_text, tx));
    assert_eq!(host.copied(), vec![ocr_text.to_owned()]);
    assert!(host.copied_images().is_empty());
    assert!(host.pasted().is_empty());
    assert_eq!(host.huds().last().unwrap().0, "Copied image text");
    assert!(!rt.state.visible);
    assert!(!rt.state.panel_open);

    // The shortcut works from query focus and from Action Panel focus.
    for panel_focused in [false, true] {
        let (mut rt, host) = runtime();
        rt.update(|s, tx| {
            s.paths.clipboard_images = Some(std::path::PathBuf::from(r"C:\data\clipboard-images"));
            s.clipboard.replace_all(vec![
                crate::model::ClipEntry::from_image(
                    "clip-ocr".into(),
                    "img-ocr.png".into(),
                    535,
                    149,
                    s.now,
                )
                .with_ocr_text(Some(ocr_text.into())),
            ]);
            s.set_scope(Scope::Clipboard, tx);
            s.set_query_text("");
        });
        rt.frame(1.0 / 60.0);
        if panel_focused {
            send(&mut rt, with_mods(Key::Command('k'), ctrl()));
        }
        send(&mut rt, with_mods(Key::Enter, ctrl_shift));
        assert_eq!(host.copied(), vec![ocr_text.to_owned()]);
        assert!(host.copied_images().is_empty());
        assert!(host.pasted().is_empty());
        assert_eq!(host.huds().last().unwrap().0, "Copied image text");
        assert!(!rt.state.visible);
    }

    // Natural-language Action Panel filters resolve to Copy Text from Image.
    for filter in [
        "copy text from image",
        "copy text in image",
        "text from image",
        "text in image",
        "screenshot text",
    ] {
        let (mut rt, _host) = runtime();
        rt.update(|s, tx| {
            s.paths.clipboard_images = Some(std::path::PathBuf::from(r"C:\data\clipboard-images"));
            s.clipboard.replace_all(vec![
                crate::model::ClipEntry::from_image(
                    "clip-ocr".into(),
                    "img-ocr.png".into(),
                    535,
                    149,
                    s.now,
                )
                .with_ocr_text(Some(ocr_text.into())),
            ]);
            s.set_scope(Scope::Clipboard, tx);
            s.set_query_text("");
        });
        rt.frame(1.0 / 60.0);
        rt.update(|s, tx| {
            s.open_panel(tx);
            s.panel_filter = rune::TextEdit::new(filter);
            s.on_panel_filter_changed(tx);
        });
        assert!(
            rt.state
                .panel_actions
                .contains(&crate::model::PanelAction::CopyOcrText),
            "filter {filter:?} should surface Copy Text from Image"
        );
    }

    // Images without usable OCR text do not expose Copy Text from Image.
    for ocr in [None, Some("  \n ".to_owned())] {
        let (mut rt, host) = runtime();
        rt.update(|s, tx| {
            s.paths.clipboard_images = Some(std::path::PathBuf::from(r"C:\data\clipboard-images"));
            s.clipboard.replace_all(vec![
                crate::model::ClipEntry::from_image(
                    "clip-ocr".into(),
                    "img-ocr.png".into(),
                    535,
                    149,
                    s.now,
                )
                .with_ocr_text(ocr),
            ]);
            s.set_scope(Scope::Clipboard, tx);
            s.set_query_text("");
        });
        rt.frame(1.0 / 60.0);
        assert!(
            !rt.state
                .panel_actions
                .contains(&crate::model::PanelAction::CopyOcrText)
        );
        send(&mut rt, with_mods(Key::Enter, ctrl_shift));
        assert!(host.copied().is_empty());
        assert!(host.copied_images().is_empty());
        assert!(rt.state.visible);
    }
}

#[test]
fn file_preview_requests_and_renders_bounded_preview() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("notes.txt");
    std::fs::write(&file, "alpha\nbeta\n").unwrap();
    let (mut rt, host) = runtime();
    paste(&mut rt, &crate::path_browse::dir_query(dir.path()));
    assert_eq!(rt.state.results.len(), 1);
    let request = host.last_file_preview_request().expect("preview request");
    assert_eq!(request.path, file);
    assert!(rt.find("file-preview").is_some());
    assert!(rt.find("file-preview-scroll").is_none());

    // Stale generations are discarded and the latest preview renders.
    let stale = request.generation;
    rt.update(|s, _| s.reset_file_preview());
    rt.update(|s, _| {
        s.finish_file_preview(stale, crate::file_preview::build_preview(&file));
    });
    assert!(rt.state.file_preview.is_none());
    rt.update(|s, _| s.refresh_overlays());
    rt.frame(1.0 / 60.0);
    let current = host
        .last_file_preview_request()
        .expect("new preview request");
    assert_ne!(current.generation, stale);
    rt.update(|s, _| {
        s.finish_file_preview(
            current.generation,
            crate::file_preview::build_preview(&file),
        );
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.file_preview.is_some());
    assert!(rt.find("file-preview-scroll").is_some());
}

#[test]
fn move_modal_validates_and_moves_folders_and_files() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("folder");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("inside.txt"), "x").unwrap();
    let dest = dir.path().join("dest");
    std::fs::create_dir(&dest).unwrap();
    let (mut rt, host) = runtime();
    paste(&mut rt, &crate::path_browse::dir_query(dir.path()));
    let folder_index = rt
        .state
        .results
        .iter()
        .position(|row| row.title == "folder")
        .expect("folder row");
    rt.update(|s, _| {
        s.selected = folder_index;
        s.refresh_overlays();
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.panel_actions.contains(&PanelAction::MoveFile));
    assert_eq!(rt.state.panel_label(PanelAction::MoveFile), "Move Folder…");
    rt.update(|s, tx| {
        assert!(s.open_panel(tx));
    });
    rt.frame(1.0 / 60.0);
    paste(&mut rt, "move folder");
    assert_eq!(rt.state.panel_actions, vec![PanelAction::MoveFile]);
    send(&mut rt, key(Key::Enter));
    assert!(matches!(rt.state.modal, Modal::MoveFile { .. }));
    assert!(rt.find("move-dialog").is_some());
    assert_eq!(rt.presented_focus_key(), Some("move-input"));

    // Missing destination stays inline.
    rt.update(|s, _| {
        let focused = s.move_draft.focused;
        s.move_draft = rune::TextEdit::new(dir.path().join("missing").display().to_string());
        s.move_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert!(
        rt.state
            .move_error
            .as_deref()
            .unwrap_or_default()
            .contains("does not exist")
    );

    // Moving a folder into itself is rejected.
    rt.update(|s, _| {
        let focused = s.move_draft.focused;
        s.move_draft = rune::TextEdit::new(crate::path_browse::dir_query(&folder));
        s.move_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert!(
        rt.state
            .move_error
            .as_deref()
            .unwrap_or_default()
            .contains("into itself")
    );

    // Valid destination calls the host and closes the modal.
    rt.update(|s, _| {
        let focused = s.move_draft.focused;
        s.move_draft = rune::TextEdit::new(dest.display().to_string());
        s.move_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(
        host.moved_paths(),
        vec![(folder.clone(), dest.join("folder"))]
    );
    assert!(
        rt.state
            .notice
            .as_ref()
            .is_some_and(|notice| notice.text.starts_with("Moved \"folder\""))
    );
    assert_eq!(rt.presented_focus_key(), Some("query"));

    // File move and collision validation.
    let file = dir.path().join("note.txt");
    std::fs::write(&file, "hello").unwrap();
    let existing = dest.join("note.txt");
    std::fs::write(&existing, "existing").unwrap();
    let (mut rt, host) = runtime();
    paste(&mut rt, &crate::path_browse::dir_query(dir.path()));
    let file_index = rt
        .state
        .results
        .iter()
        .position(|row| row.title == "note.txt")
        .expect("file row");
    rt.update(|s, _| {
        s.selected = file_index;
        s.refresh_overlays();
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.panel_label(PanelAction::MoveFile), "Move File…");
    rt.update(|s, tx| {
        assert!(s.open_panel(tx));
    });
    rt.frame(1.0 / 60.0);
    paste(&mut rt, "move file");
    send(&mut rt, key(Key::Enter));
    assert!(matches!(rt.state.modal, Modal::MoveFile { .. }));
    rt.update(|s, _| {
        let focused = s.move_draft.focused;
        s.move_draft = rune::TextEdit::new(dest.display().to_string());
        s.move_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert!(
        rt.state
            .move_error
            .as_deref()
            .unwrap_or_default()
            .contains("already exists")
    );
    assert!(host.moved_paths().is_empty());
    assert!(rt.state.modal != Modal::None);
}

#[test]
fn clipboard_split_rows_use_simplified_titles_short_ages_and_scope_placeholders() {
    use rune::a11y::Role;
    assert_eq!(
        view::placeholder_for(Scope::All),
        if cfg!(target_os = "linux") {
            "Search apps, files, paths (/ or ~/), windows, clipboard, or calculate..."
        } else {
            "Search apps, files, paths (C:\\ or ~/), windows, clipboard, or calculate..."
        }
    );
    assert_eq!(
        view::placeholder_for(Scope::Windows),
        "Search open windows..."
    );
    assert_eq!(
        view::placeholder_for(Scope::Clipboard),
        "Search clipboard history..."
    );

    let (mut rt, _host) = runtime();
    paste(&mut rt, "cb ");
    rt.frame(1.0 / 30.0);
    let tree = rt.accessibility_tree();
    let labels: Vec<String> = tree
        .nodes
        .iter()
        .map(|(_, node)| node)
        .filter(|node| node.role() == Role::ListBoxOption)
        .filter_map(|node| node.label().map(str::to_owned))
        .collect();
    assert!(
        labels.iter().any(|l| l.ends_with(", 9m")),
        "text row shows a compact right-side age: {labels:?}"
    );
    assert!(
        labels.iter().any(|l| l == "Image 96×64, 8h"),
        "image row title uses dimensions and short age: {labels:?}"
    );
    assert!(
        labels.iter().all(|l| !l.contains("lines ·")),
        "split rows do not repeat inline line/age metadata: {labels:?}"
    );
}

#[test]
fn snippet_paste_expands_placeholders_and_moves_cursor() {
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.catalog.snippets.push(crate::model::SnippetEntry {
            id: "snippet:greeting".into(),
            name: "Greeting".into(),
            keyword: Some(";hi".into()),
            pattern: None,
            text: "Hello {cursor}world on {date}".into(),
            hotkey: String::new(),
        });
        s.invalidate_snapshot();
        s.set_query_text(";hi");
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].kind, RowKind::Snippet);
    send(&mut rt, key(Key::Enter));
    let copied = &host.copied()[0];
    assert!(copied.starts_with("Hello world on 20"), "copied: {copied}");
    assert!(!copied.contains("{cursor}"));
    assert_eq!(host.pasted().len(), 1);
    assert_eq!(host.pasted()[0].0, *copied);
    assert_eq!(host.pasted()[0].1, copied.len() - "Hello ".len());
}

#[test]
fn parameterised_snippets_cycle_arguments_and_expand_placeholders() {
    let (mut rt, host) = runtime();
    let snippet = crate::config::build_snippet_entry(
        "Intro",
        None,
        Some(";intro {name} {role}"),
        "Hi {name} ({role}) {uuid}",
        "",
    )
    .unwrap();
    rt.update(|s, _| {
        s.catalog.snippets.push(snippet);
        s.invalidate_snapshot();
        s.set_query_text(";intro");
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].kind, RowKind::Snippet);
    assert!(rt.find("quicklink-args").is_some());
    assert_eq!(rt.state.invocation_context().unwrap().active, Some(0));

    send(&mut rt, key(Key::Enter));
    assert!(host.pasted().is_empty());
    assert_eq!(rt.state.query.text, ";intro ");
    assert_eq!(rt.state.invocation_context().unwrap().active, Some(0));

    paste(&mut rt, "Alex");
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.state.query.text, ";intro Alex ");
    paste(&mut rt, "Engineer");
    assert_eq!(
        rt.state.invocation_context().unwrap().input.values,
        vec!["Alex", "Engineer"]
    );
    send(&mut rt, key(Key::Enter));
    let copied = &host.copied()[0];
    assert!(
        copied.starts_with("Hi Alex (Engineer) "),
        "copied: {copied}"
    );
    assert_eq!(copied.len(), "Hi Alex (Engineer) ".len() + 36);
    assert!(!copied.contains("{uuid}"));
    assert_eq!(host.pasted()[0].0, *copied);
}

#[test]
fn parameterised_snippets_block_fuzzy_and_copy_activation_without_arguments() {
    let (mut rt, host) = runtime();
    let snippet = crate::config::build_snippet_entry(
        "Formal intro",
        None,
        Some(";intro {name} {role}"),
        "Hi {name} ({role})",
        "",
    )
    .unwrap();
    rt.update(|s, _| {
        s.catalog.snippets.push(snippet);
        s.invalidate_snapshot();
        s.set_query_text("formal intro");
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].kind, RowKind::Snippet);
    send(&mut rt, key(Key::Enter));
    assert!(host.pasted().is_empty());
    assert_eq!(rt.state.query.text, ";intro ");
    assert_eq!(rt.state.invocation_context().unwrap().active, Some(0));

    // Ctrl+Enter copy-only also routes into the argument flow while arguments are missing.
    rt.update(|s, _| s.set_query_text("formal intro"));
    rt.frame(1.0 / 60.0);
    send(&mut rt, with_mods(Key::Enter, ctrl()));
    assert!(host.copied().is_empty());
    assert_eq!(rt.state.query.text, ";intro ");

    // A keyword-only snippet must not claim arbitrary trailing text.
    rt.update(|s, _| {
        s.catalog.snippets.push(crate::model::SnippetEntry {
            id: "snippet:plain-hi".into(),
            name: "Plain greeting".into(),
            keyword: Some(";hi".into()),
            pattern: None,
            text: "Hello".into(),
            hotkey: String::new(),
        });
        s.invalidate_snapshot();
        s.set_query_text(";hi there");
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .results
            .iter()
            .all(|row| row.id != "snippet:plain-hi"),
        "keyword-only snippet should not match arbitrary trailing text"
    );
}

#[test]
fn workflows_run_steps_in_order() {
    let (mut rt, host) = runtime();
    let workflow = crate::model::Workflow {
        on_error: crate::model::WorkflowOnError::Stop,
        steps: vec![
            crate::model::WorkflowStep::Url("https://example.com/".into()),
            crate::model::WorkflowStep::Wait { ms: 1 },
            crate::model::WorkflowStep::Snap(crate::model::SystemAction::SnapLeft),
            crate::model::WorkflowStep::Timer {
                duration_secs: 900,
                label: "tea".into(),
            },
        ],
    };
    rt.update(|s, _| {
        s.catalog.commands.push(CommandEntry {
            id: "cmd:morning".into(),
            name: "Morning setup".into(),
            subtitle: String::new(),
            keywords: vec!["morning".into()],
            target: LaunchTarget::Workflow(workflow),
            quicklink: None,
            hotkey: String::new(),
        });
        s.invalidate_snapshot();
        s.set_query_text("morning");
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "Morning setup");
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    let launches = host.launches();
    assert_eq!(launches.len(), 1);
    assert!(matches!(
        &launches[0],
        LaunchTarget::Url(url) if url == "https://example.com/"
    ));
    assert_eq!(
        host.system_actions(),
        vec![crate::model::SystemAction::SnapLeft]
    );
    assert_eq!(rt.state.timers.timers.len(), 1);
    assert_eq!(rt.state.timers.timers[0].label, "tea");
    assert_eq!(rt.state.timers.timers[0].remaining_secs, 900);
}

#[test]
fn workflow_fail_fast_and_continue_modes() {
    let (mut rt, host) = runtime();
    host.set_launch_error(Some("boom"));
    let stop = crate::model::Workflow {
        on_error: crate::model::WorkflowOnError::Stop,
        steps: vec![
            crate::model::WorkflowStep::Url("https://example.com/".into()),
            crate::model::WorkflowStep::Timer {
                duration_secs: 60,
                label: "never".into(),
            },
        ],
    };
    let cont = crate::model::Workflow {
        on_error: crate::model::WorkflowOnError::Continue,
        steps: vec![
            crate::model::WorkflowStep::Url("https://example.com/".into()),
            crate::model::WorkflowStep::Timer {
                duration_secs: 60,
                label: "started".into(),
            },
        ],
    };
    rt.update(|s, _| {
        s.catalog.commands.push(CommandEntry {
            id: "cmd:stopflow".into(),
            name: "Stop flow".into(),
            subtitle: String::new(),
            keywords: vec!["stopflow".into()],
            target: LaunchTarget::Workflow(stop),
            quicklink: None,
            hotkey: String::new(),
        });
        s.catalog.commands.push(CommandEntry {
            id: "cmd:contflow".into(),
            name: "Continue flow".into(),
            subtitle: String::new(),
            keywords: vec!["contflow".into()],
            target: LaunchTarget::Workflow(cont),
            quicklink: None,
            hotkey: String::new(),
        });
        s.invalidate_snapshot();
        s.set_query_text("stopflow");
    });
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.visible);
    let notice = rt.state.notice.as_ref().expect("failure notice");
    assert!(notice.text.contains("stopped at step 1"), "{}", notice.text);
    assert!(notice.text.contains("boom"), "{}", notice.text);
    assert!(rt.state.timers.timers.is_empty());

    rt.update(|s, _| s.set_query_text("contflow"));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.visible);
    let notice = rt.state.notice.as_ref().expect("failure summary");
    assert!(
        notice.text.contains("finished with errors"),
        "{}",
        notice.text
    );
    assert!(notice.text.contains("boom"), "{}", notice.text);
    assert_eq!(rt.state.timers.timers.len(), 1);
    assert_eq!(rt.state.timers.timers[0].label, "started");
}

#[test]
fn web_fallback_searches_duckduckgo_and_run_fallback_is_opt_in() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "zzzqqq nonexistent thing");
    let index = rt
        .state
        .results
        .iter()
        .position(|r| matches!(r.action, crate::model::Action::SearchWeb { .. }))
        .expect("weak query offers a web fallback");
    assert!(
        rt.state
            .results
            .iter()
            .all(|r| !matches!(r.action, crate::model::Action::RunCommand { .. })),
        "run command fallback is off by default"
    );
    rt.update(|s, _| s.selected = index);
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    match &host.launches()[0] {
        LaunchTarget::Url(url) => {
            assert!(url.starts_with("https://duckduckgo.com/?q="));
            assert!(url.contains("nonexistent%20thing"));
        }
        other => panic!("unexpected launch target {other:?}"),
    }
}

#[test]
fn near_command_hints_show_almost_and_fill_before_web_fallback() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "time in");
    assert_eq!(rt.state.results[0].id, "eval-predict:time ");
    assert!(rt.state.results[0].almost);
    assert_eq!(rt.state.results[0].section, crate::model::Section::Top);
    assert!(
        rt.find("almost-badge-0").is_some(),
        "near command row should render its ALMOST badge"
    );
    let fallback_index = rt
        .state
        .results
        .iter()
        .position(|r| matches!(r.action, crate::model::Action::SearchWeb { .. }))
        .expect("web fallback should stay visible below the near command");
    assert!(fallback_index > 0);

    // Enter accepts the near command and lets the user finish typing its argument.
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.query.text, "time in ");
    paste(&mut rt, "tokyo");
    assert_eq!(rt.state.query.text, "time in tokyo");
    assert_eq!(rt.state.results[0].kind, RowKind::Calculator);
    assert!(!rt.state.results[0].almost);

    // Typing an argument directly keeps the hint visible until the evaluator recognizes it.
    let (mut rt, _host) = runtime();
    paste(&mut rt, "time in");
    paste(&mut rt, " mi");
    assert_eq!(rt.state.query.text, "time in mi");
    assert_eq!(rt.state.results[0].id, "eval-predict:time ");
    assert!(rt.state.results[0].almost);
    assert!(matches!(
        &rt.state.results[0].action,
        crate::model::Action::CompleteQuery { query } if query == "time in mi"
    ));
    assert!(
        rt.state
            .results
            .iter()
            .any(|r| matches!(r.action, crate::model::Action::SearchWeb { .. }))
    );
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.query.text, "time in mi");
    assert_eq!(rt.state.results[0].id, "eval-predict:time ");
    paste(&mut rt, "nnesota");
    assert_eq!(rt.state.query.text, "time in minnesota");
    assert_eq!(rt.state.results[0].kind, RowKind::Calculator);
    assert!(!rt.state.results[0].almost);

    // Typo hints use the same ALMOST path; the web fallback still works with Down + Enter.
    let (mut rt, host) = runtime();
    paste(&mut rt, "tiem in");
    assert_eq!(rt.state.results[0].id, "eval-predict:time ");
    assert!(rt.state.results[0].almost);
    let fallback_index = rt
        .state
        .results
        .iter()
        .position(|r| matches!(r.action, crate::model::Action::SearchWeb { .. }))
        .unwrap();
    rt.update(|s, _| s.selected = fallback_index);
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    match &host.launches()[0] {
        LaunchTarget::Url(url) => assert!(url.starts_with("https://duckduckgo.com/?q=")),
        other => panic!("unexpected launch target {other:?}"),
    }

    // Incomplete live/dev forms show their ALMOST hints instead of starting bad lookups/errors.
    let (mut rt, _host) = runtime();
    paste(&mut rt, "weather in");
    assert!(rt.state.live_eval.is_none());
    assert_eq!(rt.state.results[0].id, "eval-predict:weather ");
    assert!(rt.state.results[0].almost);
    assert!(
        rt.state
            .results
            .iter()
            .any(|r| matches!(r.action, crate::model::Action::SearchWeb { .. }))
    );
    let (mut rt, _host) = runtime();
    paste(&mut rt, "json minify");
    assert_eq!(rt.state.results[0].id, "eval-predict:json minify ");
    assert!(rt.state.results[0].almost);
    assert!(
        rt.state
            .results
            .iter()
            .any(|r| matches!(r.action, crate::model::Action::SearchWeb { .. }))
    );
    let (mut rt, _host) = runtime();
    paste(&mut rt, "url encode");
    assert_eq!(rt.state.results[0].id, "eval-predict:url encode ");
    assert!(rt.state.results[0].almost);
    assert!(rt.state.results[0].kind != RowKind::Calculator);
    let (mut rt, _host) = runtime();
    paste(&mut rt, "url decode hello%20world");
    assert_eq!(rt.state.results[0].kind, RowKind::Calculator);
    assert_eq!(rt.state.results[0].title, "hello world");

    // Enter on a partial-argument hint preserves trailing whitespace and the typed prefix.
    let (mut rt, _host) = runtime();
    paste(&mut rt, "time in zzz ");
    assert_eq!(rt.state.query.text, "time in zzz ");
    assert_eq!(rt.state.results[0].id, "eval-predict:time ");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.query.text, "time in zzz ");
    paste(&mut rt, "abc");
    assert_eq!(rt.state.query.text, "time in zzz abc");
}

#[test]
fn mid_command_hints_persist_and_transition_to_eval_cards() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "45 yen in");
    assert_eq!(rt.state.results[0].id, "eval-hint:currency");
    assert!(rt.state.results[0].almost);
    assert_eq!(rt.state.results[0].title, "45 yen in <currency>");
    assert!(rt.find("almost-badge-0").is_some());
    assert!(
        rt.state
            .results
            .iter()
            .any(|r| matches!(r.action, crate::model::Action::SearchWeb { .. }))
    );
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.query.text, "45 yen in ");
    paste(&mut rt, "gbp");
    assert_eq!(rt.state.query.text, "45 yen in gbp");
    assert_eq!(rt.state.results[0].kind, RowKind::Calculator);
    assert!(!rt.state.results[0].almost);

    let (mut rt, _host) = runtime();
    paste(&mut rt, "45 yen in gb");
    assert_eq!(rt.state.results[0].id, "eval-hint:currency");
    assert!(matches!(
        &rt.state.results[0].action,
        crate::model::Action::CompleteQuery { query } if query == "45 yen in gb"
    ));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.query.text, "45 yen in gb");
    paste(&mut rt, "p");
    assert_eq!(rt.state.query.text, "45 yen in gbp");
    assert_eq!(rt.state.results[0].kind, RowKind::Calculator);

    let (mut rt, _host) = runtime();
    paste(&mut rt, "45 yen in gb ");
    assert_eq!(rt.state.query.text, "45 yen in gb ");
    assert_eq!(rt.state.results[0].id, "eval-hint:currency");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.query.text, "45 yen in gb ");
    paste(&mut rt, "p");
    assert_eq!(rt.state.query.text, "45 yen in gb p");
    assert!(rt.state.results.iter().all(|r| !r.almost));

    let (mut rt, _host) = runtime();
    paste(&mut rt, "forecast for london");
    assert!(
        rt.state
            .live_eval
            .as_ref()
            .is_some_and(|result| result.is_loading())
    );
    assert!(matches!(
        rt.state.live_eval_intent,
        Some(crate::eval::live::LiveIntent::Weather { ref city }) if city == "london"
    ));

    let (mut rt, _host) = runtime();
    paste(&mut rt, "time  at mi");
    assert_eq!(rt.state.results[0].id, "eval-hint:datetime-location");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.query.text, "time  at mi");
    paste(&mut rt, "x");
    assert_eq!(rt.state.query.text, "time  at mix");

    for query in [
        "10 km to",
        "10 km to mil",
        "10 km to nautical mi",
        "10 mm to poi at 72 ppi",
        "2rem in px at 18p",
        "#ff6363 to",
        "3pm to",
        "3pm to Europe/Lo",
        "45 yen in te",
        "255 to",
        "3.14159 to nearest",
        "2 power",
        "52% of",
    ] {
        let (mut rt, _host) = runtime();
        paste(&mut rt, query);
        assert!(
            rt.state.results[0].almost,
            "{query} should keep an ALMOST hint"
        );
        assert!(
            rt.state
                .results
                .iter()
                .any(|r| matches!(r.action, crate::model::Action::SearchWeb { .. })),
            "{query} should keep web fallback below"
        );
    }
}

// ---- Settings & own window lifecycle ---------------------------------------------------------

#[test]
fn image_clipboard_enter_pastes_image_and_ctrl_enter_copies_image() {
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.paths.clipboard_images = Some(std::path::PathBuf::from("C:/data/clipboard-images"));
        s.scope = Scope::Clipboard;
        s.set_query_text("");
    });
    rt.frame(1.0 / 60.0);
    let image_index = rt
        .state
        .results
        .iter()
        .position(|r| r.id == "clip-demo-image")
        .expect("demo image clip present");
    rt.update(|s, _| s.selected = image_index);
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.copied_images().len(), 1);
    assert!(
        host.copied_images()[0]
            .replace('\\', "/")
            .ends_with("img-demo.png")
    );
    assert!(
        host.copied().is_empty(),
        "image caption text is never copied"
    );
    assert_eq!(host.pasted(), vec![(String::new(), 0)]);
    assert_eq!(host.huds()[0].0, "Pasted");
    assert!(!rt.state.visible);
    assert_eq!(rt.state.clipboard.read().entries[0].id, "clip-demo-image");

    // Ctrl+Enter on an image copies the image only and never pastes.
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.paths.clipboard_images = Some(std::path::PathBuf::from("C:/data/clipboard-images"));
        s.scope = Scope::Clipboard;
        s.set_query_text("");
    });
    rt.frame(1.0 / 60.0);
    let image_index = rt
        .state
        .results
        .iter()
        .position(|r| r.id == "clip-demo-image")
        .unwrap();
    rt.update(|s, _| s.selected = image_index);
    rt.frame(1.0 / 60.0);
    send(&mut rt, with_mods(Key::Enter, ctrl()));
    assert_eq!(host.copied_images().len(), 1);
    assert!(host.pasted().is_empty());
    assert_eq!(host.huds()[0].0, "Copied image");
    assert!(!rt.state.visible);

    // Failed paste keeps the image copied and reports through the HUD.
    let (mut rt, host) = runtime();
    host.set_paste_error(Some("the previous window did not regain focus"));
    rt.update(|s, _| {
        s.paths.clipboard_images = Some(std::path::PathBuf::from("C:/data/clipboard-images"));
        s.scope = Scope::Clipboard;
        s.set_query_text("");
    });
    rt.frame(1.0 / 60.0);
    let image_index = rt
        .state
        .results
        .iter()
        .position(|r| r.id == "clip-demo-image")
        .unwrap();
    rt.update(|s, _| s.selected = image_index);
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.copied_images().len(), 1);
    assert!(host.pasted().is_empty());
    assert_eq!(host.huds()[0].0, "Copied image - couldn't paste here");
}

#[test]
fn commands_file_changes_hot_reload_and_keep_last_good_on_error() {
    let (mut rt, _host) = runtime();
    let dir = tempfile::tempdir().unwrap();
    let commands = dir.path().join("commands.toml");
    std::fs::write(
        &commands,
        "[[commands]]\nname = \"Fresh command\"\naction = { type = \"url\", url = \"https://example.com/fresh\" }\n",
    )
    .unwrap();
    rt.update(|s, _| {
        s.paths.commands = Some(commands.clone());
        s.on_commands_file_changed();
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .catalog
            .commands
            .iter()
            .any(|c| c.name == "Fresh command")
    );
    // Searchable without a manual reload.
    rt.update(|s, _| s.set_query_text("fresh"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "Fresh command");

    // Broken edit: last-good catalogue survives and the parse issue is surfaced.
    std::fs::write(&commands, "commands = 7\n").unwrap();
    rt.update(|s, _| s.on_commands_file_changed());
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .catalog
            .commands
            .iter()
            .any(|c| c.name == "Fresh command")
    );
    assert!(!rt.state.catalog.issues.is_empty());
    assert!(rt.find("issues").is_some());

    // Fixed file: issue clears and catalogue updates.
    std::fs::write(&commands, "# intentionally empty\n").unwrap();
    rt.update(|s, _| s.on_commands_file_changed());
    rt.frame(1.0 / 60.0);
    assert!(rt.state.catalog.commands.is_empty());
    assert!(rt.state.catalog.issues.is_empty());
    assert!(rt.find("issues").is_none());
}

#[test]
fn converter_cards_copy_results_and_render_prominently() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "10 km to mi");
    assert_eq!(rt.state.results[0].kind, RowKind::Calculator);
    assert_eq!(rt.state.results[0].title, "6.2137 mi");
    assert_eq!(rt.state.results[0].subtitle, "10 km to mi");
    rt.frame(1.0 / 60.0);
    let card = rt.presented("list-0").expect("calculator card laid out").0;
    assert!(
        (card[3] - theme::CALC_CARD_HEIGHT).abs() < 0.8,
        "calculator card is taller than a normal row: {}",
        card[3]
    );
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.copied(), vec!["6.2137 mi".to_owned()]);
    assert_eq!(host.huds()[0].0, "Copied result");
    assert!(!rt.state.visible);

    let (mut rt, _host) = runtime();
    paste(&mut rt, "#7c88ff to rgb");
    assert_eq!(rt.state.results[0].title, "rgb(124, 136, 255)");

    for (query, hex, rgba) in [
        ("purple", "#800080", [128, 0, 128, 255]),
        ("yellowgreen", "#9ACD32", [154, 205, 50, 255]),
        ("yellow green", "#9ACD32", [154, 205, 50, 255]),
    ] {
        let (mut rt, _host) = runtime();
        paste(&mut rt, query);
        assert_eq!(rt.state.results[0].kind, RowKind::Calculator, "{query}");
        assert_eq!(rt.state.results[0].title, hex, "{query}");
        let eval = rt.state.results[0]
            .eval
            .as_ref()
            .expect("named colour should produce an evaluation card");
        assert_eq!(eval.module, crate::eval::EvalModule::Color, "{query}");
        assert!(
            matches!(
                &eval.visual,
                Some(crate::eval::VisualMetadata::ColorSwatch { rgba: got, hex: got_hex, .. })
                    if *got == rgba && got_hex.eq_ignore_ascii_case(hex)
            ),
            "{query} should render a matching colour swatch"
        );
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("list-0").is_some(), "{query}");
    }

    let (mut rt, host) = runtime();
    paste(&mut rt, "yellow green");
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.copied(), vec!["#9ACD32".to_owned()]);
    let (mut rt, _host) = runtime();
    paste(&mut rt, "1700000000 to utc");
    assert_eq!(rt.state.results[0].title, "2023-11-14 22:13:20 UTC");
    let (mut rt, _host) = runtime();
    paste(&mut rt, "14:30 utc to jst");
    assert!(rt.state.results[0].title.contains("23:30"));
}

#[test]
fn file_search_prefix_opens_files_and_offers_file_actions() {
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.files = Arc::new(fixtures::demo_files());
        s.settings.file_search_roots = vec!["C:/dev".into(), "C:/Users/you/Documents".into()];
        s.set_query_text("f final-report");
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results.len(), 1);
    assert_eq!(rt.state.results[0].kind, RowKind::File);
    assert_eq!(rt.state.results[0].title, "final-report.pdf");
    assert!(rt.find("files").is_none());
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.opened_paths().len(), 1);
    assert!(host.opened_paths()[0].ends_with("final-report.pdf"));
    assert!(!rt.state.visible);

    // File action panel: Open in Terminal uses the containing folder.
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.files = Arc::new(fixtures::demo_files());
        s.set_query_text("f final-report");
    });
    rt.frame(1.0 / 60.0);
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    let actions = rt.state.panel_actions.clone();
    assert!(actions.contains(&PanelAction::OpenFileLocation));
    assert!(actions.contains(&PanelAction::OpenFolder));
    assert!(actions.contains(&PanelAction::OpenInTerminal));
    assert!(actions.contains(&PanelAction::CopyPath));
    let index = actions
        .iter()
        .position(|a| *a == PanelAction::OpenInTerminal)
        .unwrap();
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.opened_terminals().len(), 1);
    assert!(
        host.opened_terminals()[0]
            .replace('\\', "/")
            .ends_with("C:/dev/blog/2026")
    );
    assert!(!rt.state.visible);
}

#[test]
fn path_browsing_navigates_forward_slash_windows_paths() {
    let dir = tempfile::tempdir().unwrap();
    let nested = dir.path().join("nested");
    std::fs::create_dir(&nested).unwrap();
    std::fs::write(nested.join("file.txt"), "x").unwrap();
    let forward = dir.path().to_string_lossy().replace('\\', "/");
    let query = format!("{forward}/");
    let (mut rt, _host) = runtime();
    // Simulate typing the path character-by-character, including forward slashes, with Shift
    // held for uppercase letters and the colon exactly as Windows reports them.
    for ch in query.chars() {
        let mods = if ch.is_ascii_uppercase() || ch == ':' {
            Mods::SHIFT
        } else {
            Mods::NONE
        };
        send(
            &mut rt,
            KeyEvent {
                key: Key::Text(ch.to_string()),
                mods,
            },
        );
    }
    assert_eq!(rt.state.query.text, query);
    assert_eq!(
        rt.state.results.len(),
        1,
        "forward-slash path should list its folder: {:?}",
        rt.state
            .results
            .iter()
            .map(|r| &r.title)
            .collect::<Vec<_>>()
    );
    assert_eq!(rt.state.results[0].title, "nested");
    // Enter and Ctrl+Tab drill into folders while keeping the forward-slash query style, and
    // Alt+Up walks back up without switching to backslashes.
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.query.text, format!("{forward}/nested/"));
    assert_eq!(rt.state.results.len(), 1);
    assert_eq!(rt.state.results[0].title, "file.txt");

    send(&mut rt, with_mods(Key::Up, Mods::ALT));
    assert_eq!(rt.state.query.text, query);
    assert_eq!(rt.state.results[0].title, "nested");

    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.query.text, format!("{forward}/nested/"));
    assert_eq!(rt.state.results[0].title, "file.txt");

    // Explicitly typing a nested forward-slash path (without a trailing slash) also works.
    let nested_forward = format!("{forward}/nested");
    rt.update(|s, _| s.set_query_text(&nested_forward));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results.len(), 1);
    assert_eq!(rt.state.results[0].title, "file.txt");
}

#[test]
fn path_browsing_forward_slash_file_opens_directly() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("note.txt");
    std::fs::write(&file, "hi").unwrap();
    let forward_file = file.to_string_lossy().replace('\\', "/");
    let (mut rt, host) = runtime();
    paste(&mut rt, &forward_file);
    assert_eq!(rt.state.results.len(), 1);
    assert_eq!(rt.state.results[0].title, "note.txt");
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.opened_paths(), vec![forward_file]);
    assert!(!rt.state.visible);
}

#[test]
fn path_browsing_supports_enter_tab_and_alt_up_navigation() {
    let dir = tempfile::tempdir().unwrap();
    let nested = dir.path().join("nested");
    std::fs::create_dir(&nested).unwrap();
    std::fs::write(nested.join("hello.txt"), "hello").unwrap();
    std::fs::write(dir.path().join("root.txt"), "root").unwrap();
    let (mut rt, _host) = runtime();

    // Direct path works in All scope without configured file_search_roots.
    paste(&mut rt, &crate::path_browse::dir_query(dir.path()));
    assert_eq!(rt.state.results.len(), 2);
    assert_eq!(rt.state.results[0].title, "nested");
    assert_eq!(rt.state.results[1].title, "root.txt");
    assert!(rt.find("action-panel").is_none());
    assert!(rt.find("footer-actions-button").is_some());

    // Enter on a folder drills into it inside Runecall instead of opening Explorer.
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.scope, Scope::All);
    assert_eq!(rt.state.results.len(), 1);
    assert_eq!(rt.state.results[0].title, "hello.txt");
    assert_eq!(
        rt.state.query.text,
        crate::path_browse::dir_query(&nested),
        "query points at the drilled folder"
    );
    assert_eq!(rt.presented_focus_key(), Some("query"));

    // Ctrl+Tab on a folder drills in.
    rt.update(|s, tx| s.browse_folder(dir.path(), tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "nested");
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.results[0].title, "hello.txt");
    assert_eq!(rt.state.query.text, crate::path_browse::dir_query(&nested));

    // Alt+Up goes to the parent folder; repeated Alt+Up reaches the parent of the original dir.
    send(&mut rt, with_mods(Key::Up, Mods::ALT));
    assert_eq!(rt.state.results[0].title, "nested");
    assert_eq!(
        rt.state.query.text,
        crate::path_browse::dir_query(dir.path())
    );
    send(&mut rt, with_mods(Key::Up, Mods::ALT));
    assert_eq!(
        rt.state.query.text,
        crate::path_browse::dir_query(&crate::path_browse::parent_dir(dir.path()).unwrap())
    );

    // Plain Tab no longer switches views while a file is selected in path browsing.
    rt.update(|s, tx| s.browse_folder(dir.path(), tx));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.results[rt.state.selected].title, "root.txt");
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.state.scope, Scope::All);
    assert_eq!(
        rt.state.query.text,
        crate::path_browse::dir_query(dir.path())
    );
}

#[test]
fn path_browsing_file_actions_copy_rename_and_recycle() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("report.txt");
    std::fs::write(&file, "hello").unwrap();
    let (mut rt, host) = runtime();
    paste(&mut rt, &crate::path_browse::dir_query(dir.path()));
    assert_eq!(rt.state.results.len(), 1);
    assert_eq!(rt.state.results[0].title, "report.txt");

    // The always-visible panel offers path and file actions.
    for action in [
        PanelAction::CopyPath,
        PanelAction::CopyFile,
        PanelAction::RenameFile,
        PanelAction::RecycleFile,
        PanelAction::ParentFolder,
    ] {
        assert!(
            rt.state.panel_actions.contains(&action),
            "missing {action:?} in {:?}",
            rt.state.panel_actions
        );
    }

    // Copy File sends the actual path via UiHost::copy_files and shows a HUD.
    rt.update(|s, tx| {
        assert!(s.open_panel(tx));
    });
    rt.frame(1.0 / 60.0);
    paste(&mut rt, "copy file");
    assert!(rt.find("panel-filter").is_some());
    assert_eq!(rt.state.panel_actions.first(), Some(&PanelAction::CopyFile));
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.copied_files(), vec![vec![file.clone()]]);
    assert_eq!(host.huds().last().unwrap().0, "Copied file");
    assert!(!rt.state.visible);

    // Copy Folder uses the folder label and copies the directory path.
    let folder = dir.path().join("sub");
    std::fs::create_dir(&folder).unwrap();
    let (mut rt, host) = runtime();
    paste(&mut rt, &crate::path_browse::dir_query(dir.path()));
    rt.update(|s, tx| {
        assert!(s.open_panel(tx));
    });
    rt.frame(1.0 / 60.0);
    paste(&mut rt, "copy folder");
    assert_eq!(rt.state.panel_actions.first(), Some(&PanelAction::CopyFile));
    assert_eq!(rt.state.panel_label(PanelAction::CopyFile), "Copy Folder");
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.copied_files(), vec![vec![folder]]);
    assert_eq!(host.huds().last().unwrap().0, "Copied folder");
}

#[test]
fn rename_modal_validates_names_and_calls_host() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("report.txt");
    std::fs::write(&file, "hello").unwrap();
    let (mut rt, host) = runtime();
    paste(&mut rt, &crate::path_browse::dir_query(dir.path()));
    send(&mut rt, key(Key::Right));
    assert!(rt.state.panel_open);
    paste(&mut rt, "rename");
    assert_eq!(rt.state.panel_actions, vec![PanelAction::RenameFile]);
    send(&mut rt, key(Key::Enter));
    assert!(matches!(rt.state.modal, Modal::RenameFile { .. }));
    assert_eq!(rt.presented_focus_key(), Some("rename-input"));
    assert!(rt.find("rename-dialog").is_some());

    // Invalid name stays in the modal with an inline error.
    rt.update(|s, _| {
        let focused = s.rename_draft.focused;
        s.rename_draft = rune::TextEdit::new("bad/name.txt");
        s.rename_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert!(matches!(rt.state.modal, Modal::RenameFile { .. }));
    let error = rt.state.rename_error.as_deref().unwrap_or_default();
    assert!(error.contains("cannot contain"), "{error}");
    assert!(host.renamed_paths().is_empty());

    // Valid name calls the host and closes the modal with a success notice.
    rt.update(|s, _| {
        let focused = s.rename_draft.focused;
        s.rename_draft = rune::TextEdit::new("renamed.txt");
        s.rename_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(
        host.renamed_paths(),
        vec![(file.clone(), dir.path().join("renamed.txt"))]
    );
    assert_eq!(
        rt.state.notice.as_ref().map(|notice| notice.text.as_str()),
        Some("Renamed to \"renamed.txt\"")
    );
    assert_eq!(rt.presented_focus_key(), Some("query"));

    // Host failure keeps the modal open and shows the error inline.
    let (mut rt, host) = runtime();
    host.set_file_error(Some("access denied"));
    paste(&mut rt, &crate::path_browse::dir_query(dir.path()));
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "rename");
    send(&mut rt, key(Key::Enter));
    assert!(matches!(rt.state.modal, Modal::RenameFile { .. }));
    rt.update(|s, _| {
        let focused = s.rename_draft.focused;
        s.rename_draft = rune::TextEdit::new("other.txt");
        s.rename_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert!(matches!(rt.state.modal, Modal::RenameFile { .. }));
    assert!(
        rt.state
            .rename_error
            .as_deref()
            .unwrap_or_default()
            .contains("access denied")
    );
}

#[test]
fn recycle_modal_confirms_then_calls_host() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("trash.txt");
    std::fs::write(&file, "bye").unwrap();
    let (mut rt, host) = runtime();
    paste(&mut rt, &crate::path_browse::dir_query(dir.path()));
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "recycle");
    assert_eq!(rt.state.panel_actions, vec![PanelAction::RecycleFile]);
    assert!(PanelAction::RecycleFile.destructive());
    send(&mut rt, key(Key::Enter));
    assert!(matches!(rt.state.modal, Modal::ConfirmRecycle { .. }));
    assert!(rt.find("recycle-dialog").is_some());
    assert_eq!(rt.presented_focus_key(), Some("modal-recycle"));
    assert!(host.recycled_paths().is_empty());

    // Cancel leaves the file alone.
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.modal, Modal::None);
    assert!(host.recycled_paths().is_empty());

    // Reopen and confirm with Enter.
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "recycle");
    assert_eq!(rt.state.panel_actions, vec![PanelAction::RecycleFile]);
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.presented_focus_key(), Some("modal-recycle"));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(host.recycled_paths(), vec![file]);
    let bin = if cfg!(target_os = "linux") {
        "Bin"
    } else {
        "Recycle Bin"
    };
    let expected_notice = format!("Moved \"trash.txt\" to the {bin}");
    assert_eq!(
        rt.state.notice.as_ref().map(|notice| notice.text.as_str()),
        Some(expected_notice.as_str())
    );
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn file_search_shows_indexing_and_offline_states_without_blocking() {
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.settings.file_search_specific_folders = true;
        s.settings.file_search_roots = vec!["C:/dev/projects".into()];
        s.start_file_index();
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.files_loading);
    let request = host.last_file_scan_request().expect("scan request");
    assert!(
        request
            .roots
            .iter()
            .any(|root| root == &std::path::PathBuf::from("C:/dev/projects")),
        "custom root missing from {:?}",
        request.roots
    );
    for default in crate::file_index::default_root_entries() {
        assert!(
            request
                .roots
                .iter()
                .any(|root| crate::file_index::same_root(root, &default.path)),
            "default root missing: {}",
            default.path.display()
        );
    }
    paste(&mut rt, "f report");
    assert!(rt.state.results.is_empty());
    assert!(rt.find("empty").is_some());
    assert!(rt.find("index-status").is_some());
    rt.update(|s, _| s.finish_file_index(Vec::new(), Vec::new()));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.files_loading);
    assert!(rt.state.results.is_empty());
    rt.update(|s, _| {
        s.files = Arc::new(fixtures::demo_files());
        s.invalidate_snapshot();
        s.recompute(true);
    });
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.results.is_empty());
    assert!(rt.state.results.iter().all(|r| r.kind == RowKind::File));

    // With file search disabled, the prefix explains how to turn it back on.
    let (mut rt, _host) = runtime();
    rt.update(|s, _| s.settings.file_search = false);
    paste(&mut rt, "f report");
    assert!(rt.state.results.is_empty());
    assert!(rt.find("empty").is_some());
}

#[test]
fn typing_f_space_enters_files_view_with_header_pill() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.settings.file_search = true;
        s.files = Arc::new(fixtures::demo_files());
        s.show(tx);
    });
    paste(&mut rt, "f ");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.scope, Scope::Files);
    assert!(rt.find("view-breadcrumb").is_some());
    assert!(rt.state.results.is_empty());
    assert!(rt.find("empty").is_some());

    paste(&mut rt, "report");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.scope, Scope::Files);
    assert!(!rt.state.results.is_empty());
    assert!(rt.state.results.iter().all(|r| r.kind == RowKind::File));
}

#[test]
fn file_search_defaults_on_hints_bare_f_and_toggles_cleanly() {
    let (mut rt, host) = runtime();
    assert!(rt.state.settings.file_search);
    assert_eq!(rt.state.available_scopes(), Scope::ALL.to_vec());
    assert!(rt.find("scope-files").is_none());

    // Bare f shows a subtle hint without hijacking normal search.
    paste(&mut rt, "f");
    assert!(rt.find("file-search-hint").is_some());
    assert!(rt.state.results.iter().all(|r| r.kind != RowKind::File));
    // Pressing Space enters the prefix but waits for a follow-up query instead of
    // enumerating the whole file index immediately.
    rt.update(|s, _| s.set_query_text("f "));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("file-search-hint").is_some());
    assert!(rt.state.results.is_empty());
    assert!(rt.find("empty").is_some());
    rt.update(|s, _| s.set_query_text("f report"));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("file-search-hint").is_none());

    // Starting the index requests default + custom roots and carries a generation.
    let dir = tempfile::tempdir().unwrap();
    let custom = dir.path().to_string_lossy().into_owned();
    rt.update(|s, _| {
        s.settings.file_search_specific_folders = true;
        s.settings.file_search_roots = vec![custom.clone()];
        s.start_file_index();
    });
    rt.frame(1.0 / 60.0);
    let request = host.last_file_scan_request().expect("scan request");
    assert!(request.generation > 0);
    assert!(
        request
            .roots
            .iter()
            .any(|root| crate::file_index::same_root(root, std::path::Path::new(&custom)))
    );

    // Stale scan generations are ignored, and file issues survive only current results.
    let stale_generation = request.generation;
    rt.update(|s, _| {
        s.start_file_index();
        s.finish_file_index_for(
            stale_generation,
            Vec::new(),
            vec!["stale".into()],
            Vec::new(),
        );
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.files_loading);
    assert!(rt.state.file_issues.is_empty());
    rt.update(|s, _| {
        let generation = s.file_index_generation;
        s.finish_file_index_for(generation, fixtures::demo_files(), Vec::new(), Vec::new());
    });
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.files_loading);
    assert_eq!(rt.state.files.len(), fixtures::demo_files().len());

    // Toggling off clears the index and drops the watcher.
    rt.update(|s, _| s.toggle_file_search());
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.settings.file_search);
    assert!(rt.state.files.is_empty());
    assert!(!rt.state.files_loading);
    let last = host.last_file_scan_request().expect("disable request");
    assert!(last.roots.is_empty());
    paste(&mut rt, "f");
    assert!(rt.find("file-search-hint").is_none());

    // Toggling back on restarts indexing for the effective roots.
    rt.update(|s, _| s.toggle_file_search());
    rt.frame(1.0 / 60.0);
    assert!(rt.state.settings.file_search);
    assert!(rt.state.files_loading);
    assert_eq!(rt.state.available_scopes(), Scope::ALL.to_vec());
    let last = host.last_file_scan_request().expect("re-enable request");
    assert!(!last.roots.is_empty());
}

#[test]
fn files_settings_toggle_individual_drives_specific_folders_and_show_progress() {
    let (mut rt, host) = runtime();
    assert!(rt.state.settings.file_search);
    assert!(!rt.state.settings.file_search_index_drives);
    assert!(rt.state.settings.file_search_disabled_drives.is_empty());
    assert!(rt.state.settings.file_search_specific_folders);

    rt.update(|s, tx| s.open_settings_window(Some(crate::model::SettingsTab::Files), tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("settings-files").is_some());
    assert!(rt.find("toggle-file-search").is_some());
    assert!(rt.find("toggle-file-search-index-drives").is_some());
    assert!(rt.find("toggle-file-search-entire-system").is_none());
    assert!(rt.find("toggle-file-search-specific-folders").is_some());
    assert!(rt.find("lib-add-root").is_some());
    assert!(rt.find("lib-add-cmd").is_none());
    let all_drives = crate::platform::system_index_roots();
    for root in &all_drives {
        assert!(
            rt.find(&crate::view::file_drive_key(root)).is_some(),
            "missing drive row {}",
            root.display()
        );
    }
    let drives: Vec<std::path::PathBuf> = all_drives
        .into_iter()
        .filter(|root| root.is_dir())
        .collect();

    // User folders are indexed by default; whole drives stay off until enabled.
    rt.update(|s, _| s.start_file_index());
    rt.frame(1.0 / 60.0);
    assert!(rt.state.files_loading);
    assert!(rt.find("files-index-progress").is_some());
    assert!(rt.find("files-index-progress-bar").is_some());
    let generation = rt.state.file_index_generation;
    rt.update(|s, _| s.update_file_scan_progress(generation, 42, 1234));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.file_scan_dirs_scanned, 42);
    assert_eq!(rt.state.file_scan_files_found, 1234);
    let default_request = host.last_file_scan_request().expect("default user scan");
    for root in &drives {
        assert!(
            !default_request
                .roots
                .iter()
                .any(|candidate| crate::file_index::same_root(candidate, root)),
            "drive {} should be off by default",
            root.display()
        );
    }

    // Enabling whole-drive indexing includes every available drive.
    rt.update(|s, _| s.toggle_file_search_index_drives());
    rt.frame(1.0 / 60.0);
    assert!(rt.state.settings.file_search_index_drives);
    let request = host.last_file_scan_request().expect("all-drives scan");
    for root in &drives {
        assert!(
            request
                .roots
                .iter()
                .any(|candidate| crate::file_index::same_root(candidate, root)),
            "missing system root {} in {:?}",
            root.display(),
            request.roots
        );
    }

    // Toggling one drive off removes only that drive; the others stay indexed.
    if let Some(first) = drives.first() {
        rt.update(|s, _| s.toggle_file_search_drive(first));
        rt.frame(1.0 / 60.0);
        assert!(
            !crate::file_index::drive_enabled(&rt.state.settings, first),
            "{} should be off",
            first.display()
        );
        let request = host.last_file_scan_request().expect("drive-off scan");
        assert!(
            !request
                .roots
                .iter()
                .any(|root| crate::file_index::same_root(root, first)),
            "disabled drive {} should be excluded",
            first.display()
        );
        for other in drives.iter().skip(1) {
            assert!(
                request
                    .roots
                    .iter()
                    .any(|root| crate::file_index::same_root(root, other)),
                "other drive {} should remain",
                other.display()
            );
        }
        rt.update(|s, _| s.toggle_file_search_drive(first));
        rt.frame(1.0 / 60.0);
        assert!(crate::file_index::drive_enabled(&rt.state.settings, first));
    }

    // Adding a folder from the Files section enables specific folders so it takes effect.
    let dir = tempfile::tempdir().unwrap();
    let custom = dir.path().to_string_lossy().into_owned();
    rt.update(|s, tx| {
        s.set_lib_mode(crate::app::LibAddMode::FileRoot, tx);
        let focused = s.lib_target.focused;
        s.lib_target = rune::TextEdit::new(custom.clone());
        s.lib_target.focused = focused;
        s.submit_library_form(tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.settings.file_search_specific_folders);
    assert!(
        rt.state
            .settings
            .file_search_roots
            .iter()
            .any(|root| crate::path_browse::same_path(std::path::Path::new(root), dir.path()))
    );
    let request = host.last_file_scan_request().expect("specific-folder scan");
    assert!(
        request
            .roots
            .iter()
            .any(|root| crate::file_index::same_root(root, dir.path()))
    );

    // Turning every drive off leaves only the standard and specific folders.
    for root in &drives {
        rt.update(|s, _| s.toggle_file_search_drive(root));
    }
    rt.frame(1.0 / 60.0);
    let request = host.last_file_scan_request().expect("specific-only scan");
    for system in &drives {
        assert!(
            !request
                .roots
                .iter()
                .any(|root| crate::file_index::same_root(root, system)),
            "disabled drive {} should be off",
            system.display()
        );
    }
    assert!(
        request
            .roots
            .iter()
            .any(|root| crate::file_index::same_root(root, dir.path()))
    );

    // Turning specific folders off as well leaves nothing to index.
    rt.update(|s, _| s.toggle_file_search_specific_folders());
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.settings.file_search_specific_folders);
    assert!(
        host.last_file_scan_request()
            .expect("empty scan")
            .roots
            .is_empty()
    );
}

#[test]
fn action_panel_excludes_file_parent_folder_immediately() {
    let dir = tempfile::tempdir().unwrap();
    let noisy = dir.path().join("flutter-cache");
    std::fs::create_dir_all(&noisy).unwrap();
    let noisy_file = noisy.join("text.png");
    std::fs::write(&noisy_file, "x").unwrap();
    let keep_file = dir.path().join("notes.txt");
    std::fs::write(&keep_file, "y").unwrap();

    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.settings.file_search = true;
        s.settings.file_search_roots = vec![dir.path().to_string_lossy().into_owned()];
        s.files = std::sync::Arc::new(vec![
            crate::model::FileEntry::from_path(noisy_file.clone()),
            crate::model::FileEntry::from_path(keep_file.clone()),
        ]);
        s.show(tx);
        s.set_query_text("f text");
    });
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.results.is_empty());
    assert_eq!(rt.state.results[0].title, "text.png");
    rt.update(|s, tx| {
        assert!(s.open_panel(tx));
    });
    let idx = rt
        .state
        .panel_actions
        .iter()
        .position(|action| *action == crate::model::PanelAction::ExcludeFolderFromSearch)
        .expect("ExcludeFolderFromSearch should appear in action panel");

    rt.update(|s, tx| {
        s.activate_panel_index(idx, tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .settings
            .file_search_excludes
            .iter()
            .any(|p| crate::file_index::same_root(std::path::Path::new(p), &noisy))
    );
    assert!(!rt.state.files.iter().any(|f| f.path == noisy_file));
    assert!(rt.state.files.iter().any(|f| f.path == keep_file));
}

#[test]
fn settings_file_option_changes_prune_stale_files_immediately() {
    let dir = tempfile::tempdir().unwrap();
    let noisy = dir.path().join("flutter-cache");
    std::fs::create_dir_all(&noisy).unwrap();
    let noisy_file = noisy.join("text.png");
    std::fs::write(&noisy_file, "x").unwrap();
    let keep_file = dir.path().join("notes.txt");
    std::fs::write(&keep_file, "y").unwrap();

    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.settings.file_search = true;
        s.settings.file_search_roots = vec![dir.path().to_string_lossy().into_owned()];
        s.files = std::sync::Arc::new(vec![
            crate::model::FileEntry::from_path(noisy_file.clone()),
            crate::model::FileEntry::from_path(keep_file.clone()),
        ]);
        s.set_lib_mode(crate::app::LibAddMode::FileExclude, tx);
        let focused = s.lib_target.focused;
        s.lib_target = rune::TextEdit::new(noisy.to_string_lossy().into_owned());
        s.lib_target.focused = focused;
        s.submit_library_form(tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .settings
            .file_search_excludes
            .iter()
            .any(|p| crate::file_index::same_root(std::path::Path::new(p), &noisy))
    );
    assert!(!rt.state.files.iter().any(|f| f.path == noisy_file));
    assert!(rt.state.files.iter().any(|f| f.path == keep_file));

    let system_file = dir.path().join("project/node_modules/pkg/index.js");
    rt.update(|s, _| {
        s.settings.file_search_include_system = true;
        s.settings.file_search_excludes.clear();
        s.files = std::sync::Arc::new(vec![
            crate::model::FileEntry::from_path(system_file.clone()),
            crate::model::FileEntry::from_path(keep_file.clone()),
        ]);
        s.start_file_index();
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.files.iter().any(|f| f.path == system_file));

    rt.update(|s, _| s.toggle_file_search_include_system());
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.settings.file_search_include_system);
    assert!(!rt.state.files.iter().any(|f| f.path == system_file));
    assert!(rt.state.files.iter().any(|f| f.path == keep_file));
}

#[test]
fn privileged_routes_require_elevation_then_merge_preserve_and_clear() {
    let dir = tempfile::tempdir().unwrap();
    let normal_file = dir.path().join("normal.txt");
    std::fs::write(&normal_file, "normal").unwrap();
    let protected_dir = dir.path().join("protected");
    std::fs::create_dir_all(&protected_dir).unwrap();
    let protected_file = protected_dir.join("secret.txt");
    std::fs::write(&protected_file, "secret").unwrap();
    let cache_path = dir.path().join("file-index.json");
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.paths.file_index = Some(cache_path.clone());
        s.settings.file_search_specific_folders = true;
        s.settings.file_search_roots = vec![dir.path().to_string_lossy().into_owned()];
        s.start_file_index();
    });
    rt.frame(1.0 / 60.0);
    let generation = rt.state.file_index_generation;
    rt.update(|s, _| {
        s.finish_file_index_for(
            generation,
            vec![crate::model::FileEntry::from_path(normal_file.clone())],
            Vec::new(),
            vec![protected_dir.clone()],
        );
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.file_privileged_routes, vec![protected_dir.clone()]);
    assert!(rt.state.files.iter().any(|file| file.path == normal_file));

    rt.update(|s, tx| s.open_settings_window(Some(crate::model::SettingsTab::Files), tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("files-privileged-card").is_some());
    assert!(rt.find("files-add-privileged").is_some());
    assert!(rt.find("files-privileged-status").is_some());

    rt.update(|s, _| s.start_privileged_file_scan());
    rt.frame(1.0 / 60.0);
    assert!(rt.state.file_privileged_loading);
    assert!(rt.find("files-index-progress").is_some());
    let request = host
        .last_privileged_scan_request()
        .expect("privileged request");
    assert_eq!(request.generation, generation);
    assert_eq!(request.routes, vec![protected_dir.clone()]);
    assert!(
        request
            .roots
            .iter()
            .any(|root| crate::file_index::same_root(root, dir.path()))
    );
    assert_eq!(
        request.cache_path.as_deref(),
        Some(crate::file_index::privileged_cache_path(&cache_path).as_path())
    );

    rt.update(|s, _| {
        s.finish_privileged_file_scan_for(
            generation,
            vec![crate::model::FileEntry::from_path(protected_file.clone())],
            Vec::new(),
            Vec::new(),
        );
    });
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.file_privileged_loading);
    assert!(rt.state.file_privileged_routes.is_empty());
    assert!(
        rt.state
            .files
            .iter()
            .any(|file| file.path == protected_file)
    );
    assert!(
        rt.state
            .settings_notice
            .as_ref()
            .is_some_and(|notice| notice.text.contains("privileged folder"))
    );
    let roots = rt.state.effective_file_roots();
    let privileged_cache = crate::file_index::privileged_cache_path(&cache_path);
    let cached = crate::file_index::load_cache(
        &privileged_cache,
        &roots,
        &crate::file_index::FileScanOptions::privileged(),
    )
    .expect("privileged cache");
    assert_eq!(
        cached,
        vec![crate::model::FileEntry::from_path(protected_file.clone())]
    );

    // Normal rescans and watcher batches keep elevated results.
    rt.update(|s, _| s.start_file_index());
    rt.frame(1.0 / 60.0);
    let generation = rt.state.file_index_generation;
    rt.update(|s, _| {
        s.finish_file_index_for(
            generation,
            vec![crate::model::FileEntry::from_path(normal_file.clone())],
            Vec::new(),
            Vec::new(),
        );
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .files
            .iter()
            .any(|file| file.path == protected_file),
        "privileged files survive a normal rescan"
    );
    rt.update(|s, _| {
        s.finish_file_watch_for(
            generation,
            vec![crate::model::FileEntry::from_path(normal_file.clone())],
        );
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .files
            .iter()
            .any(|file| file.path == protected_file),
        "privileged files survive watcher updates"
    );

    // Turning file search off clears the privileged entries and skipped routes.
    rt.update(|s, _| s.toggle_file_search());
    rt.frame(1.0 / 60.0);
    assert!(rt.state.files.is_empty());
    assert!(rt.state.file_privileged_routes.is_empty());
}

#[test]
fn privileged_route_scan_reports_cancellation_and_ignores_missing_routes() {
    let dir = tempfile::tempdir().unwrap();
    let protected = dir.path().join("protected");
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.settings.file_search_specific_folders = true;
        s.settings.file_search_roots = vec![dir.path().to_string_lossy().into_owned()];
        s.start_file_index();
    });
    rt.frame(1.0 / 60.0);
    let generation = rt.state.file_index_generation;
    rt.update(|s, _| {
        s.finish_file_index_for(generation, Vec::new(), Vec::new(), vec![protected.clone()]);
    });
    rt.frame(1.0 / 60.0);
    host.set_privileged_scan_error(Some("Administrator approval was cancelled"));
    rt.update(|s, _| s.start_privileged_file_scan());
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.file_privileged_loading);
    assert!(rt.state.settings_notice.as_ref().is_some_and(|notice| {
        notice.tone == NoticeTone::Error && notice.text.contains("cancelled")
    }));

    let (mut rt, host) = runtime();
    rt.update(|s, _| s.start_privileged_file_scan());
    rt.frame(1.0 / 60.0);
    assert!(host.last_privileged_scan_request().is_none());
    assert!(
        rt.state
            .settings_notice
            .as_ref()
            .is_some_and(|notice| notice.text.contains("No administrator"))
    );
}

#[test]
fn file_search_loads_matching_cache_synchronously_and_persists_refreshes() {
    let dir = tempfile::tempdir().unwrap();
    let cached_file = dir.path().join("cached.txt");
    std::fs::write(&cached_file, "hello").unwrap();
    let cache_path = dir.path().join("file-index.json");
    let (mut rt, host) = runtime();
    let cached_files = vec![crate::model::FileEntry::from_path(cached_file.clone())];

    rt.update(|s, _| {
        s.paths.file_index = Some(cache_path.clone());
        s.settings.file_search_specific_folders = true;
        s.settings.file_search_roots = vec![dir.path().to_string_lossy().into_owned()];
        let roots = s.effective_file_roots();
        crate::file_index::save_cache(
            &cache_path,
            &roots,
            &crate::file_index::FileScanOptions::default(),
            &cached_files,
        )
        .unwrap();
        s.files = Arc::new(Vec::new());
        s.start_file_index();
        assert_eq!(
            s.files.as_ref(),
            &cached_files,
            "cache loaded before scan completes"
        );
        assert!(s.files_loading, "background refresh still starts");
    });
    rt.frame(1.0 / 60.0);
    let request = host.last_file_scan_request().expect("scan request");
    assert!(
        request
            .roots
            .iter()
            .any(|root| crate::file_index::same_root(root, dir.path()))
    );

    // Finishing the scan replaces the cached contents and rewrites the cache.
    let refreshed_file = dir.path().join("refreshed.txt");
    std::fs::write(&refreshed_file, "new").unwrap();
    let refreshed = vec![crate::model::FileEntry::from_path(refreshed_file)];
    rt.update(|s, _| {
        let generation = s.file_index_generation;
        s.finish_file_index_for(generation, refreshed.clone(), Vec::new(), Vec::new());
    });
    rt.frame(1.0 / 60.0);
    rt.update(|s, _| {
        let roots = s.effective_file_roots();
        let loaded = crate::file_index::load_cache(
            &cache_path,
            &roots,
            &crate::file_index::FileScanOptions::default(),
        )
        .expect("cache written");
        assert_eq!(loaded, refreshed);
    });
}

#[test]
fn file_index_cached_worker_result_marks_ready_and_refresh_forces_scan() {
    let (mut rt, host) = runtime();
    let cached = Arc::new(vec![crate::model::FileEntry::from_path(
        std::path::PathBuf::from("C:/dev/cached.txt"),
    )]);
    let privileged = Arc::new(Vec::new());
    let final_files = Arc::new(fixtures::demo_files());
    rt.update(|s, _| {
        s.settings.file_search = true;
        s.settings.file_search_specific_folders = true;
        s.settings.file_search_roots = vec!["C:/dev".into()];
        s.start_file_index();
        let generation = s.file_index_generation;
        s.finish_file_index_cache_ready_for(
            generation,
            Arc::clone(&cached),
            Arc::clone(&privileged),
        );
        assert_eq!(s.files.as_ref(), cached.as_ref());
        assert!(
            !s.files_loading,
            "a matching cache is ready without waiting for a full scan"
        );
        s.finish_file_index_cache_ready_for(
            generation.wrapping_sub(1),
            Arc::new(Vec::new()),
            Arc::clone(&privileged),
        );
        assert_eq!(s.files.as_ref(), cached.as_ref(), "stale cache ignored");

        s.refresh_file_index();
        assert!(s.files_loading);
        let request = host.last_file_scan_request().expect("refresh scan");
        assert!(
            !request.load_cache,
            "explicit refresh scans instead of silently reloading the cache"
        );

        let generation = s.file_index_generation;
        s.finish_file_index_computed_for(
            generation,
            Arc::clone(&final_files),
            Arc::clone(&privileged),
            Vec::new(),
            Vec::new(),
        );
        assert!(!s.files_loading);
        assert_eq!(s.files.as_ref(), final_files.as_ref());
    });
    rt.frame(1.0 / 60.0);
}

#[test]
fn file_search_shows_searching_and_loading_indicators() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.settings.file_search = true;
        s.settings.file_search_specific_folders = true;
        s.settings.file_search_roots = vec!["C:/dev".into()];
        s.files = Arc::new(fixtures::demo_files());
        s.files_loading = false;
        s.set_query_text("f no-such-report");
        s.search_pending = true;
        s.search_pending_since =
            Some(std::time::Instant::now() - std::time::Duration::from_millis(200));
        assert!(s.poll_search_status(tx));
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.find("file-search-status").is_some(),
        "pending file search shows a visible searching indicator"
    );

    rt.update(|s, _| {
        s.search_pending = false;
        s.search_status_visible = false;
        s.search_pending_since = None;
        s.search_status_shown_at = None;
        s.search_status_hide_at = None;
        s.files_loading = true;
        s.file_scan_dirs_scanned = 0;
        s.file_scan_files_found = 0;
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.find("index-status").is_some());
    assert!(rt.find("file-search-status").is_none());

    rt.update(|s, _| {
        s.file_scan_dirs_scanned = 42;
        s.file_scan_files_found = 1200;
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.find("index-status").is_some());
}

#[test]
fn file_search_status_debounces_and_does_not_shift_layout() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.settings.file_search = true;
        s.settings.file_search_specific_folders = true;
        s.settings.file_search_roots = vec!["C:/dev".into()];
        s.files = Arc::new(fixtures::demo_files());
        s.files_loading = false;
        s.set_query_text("f report");
    });
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.results.is_empty());
    let body_y = rt.find("body").unwrap().1;
    let slot_before = rt.presented("query-slot").expect("query slot laid out").0;
    assert!(rt.find("file-search-status").is_none());

    // Fast searches finish before the debounce window and never show the pill.
    rt.update(|s, tx| {
        s.search_pending = true;
        s.search_pending_since = Some(std::time::Instant::now());
        assert!(!s.poll_search_status(tx));
        s.search_pending = false;
        assert!(!s.poll_search_status(tx));
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.find("file-search-status").is_none());

    // Slow searches show the pill after the delay.
    rt.update(|s, tx| {
        s.search_pending = true;
        s.search_pending_since =
            Some(std::time::Instant::now() - std::time::Duration::from_millis(200));
        assert!(s.poll_search_status(tx));
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.find("file-search-status").is_some(),
        "slow pending search shows the header status pill"
    );
    assert_eq!(
        rt.find("body").unwrap().1,
        body_y,
        "showing the header status pill must not move the body"
    );
    let slot_after = rt.presented("query-slot").expect("query slot laid out").0;
    assert_eq!(
        slot_after[2], slot_before[2],
        "showing the header status pill must not resize the query input"
    );
    let status_rect = rt
        .presented("file-search-status")
        .expect("status pill laid out")
        .0;
    let settings_rect = rt
        .presented("settings-button")
        .expect("settings button laid out")
        .0;
    assert!(
        status_rect[0] >= slot_after[0]
            && status_rect[0] + status_rect[2] <= slot_after[0] + slot_after[2] + 1.0,
        "status pill overlays inside the query slot"
    );
    assert!(
        status_rect[0] + status_rect[2] <= settings_rect[0],
        "status pill stays clear of the settings button"
    );

    // The pill holds for a minimum visible window after results arrive.
    rt.update(|s, tx| {
        s.search_pending = false;
        assert!(!s.poll_search_status(tx));
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.find("file-search-status").is_some());
    rt.update(|s, tx| {
        s.search_status_shown_at =
            Some(std::time::Instant::now() - std::time::Duration::from_millis(300));
        assert!(s.poll_search_status(tx));
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.find("file-search-status").is_none());
}

#[test]
fn files_settings_refresh_button_forces_a_scan() {
    let (mut rt, host) = runtime();
    rt.update(|s, tx| s.open_settings_window(Some(crate::model::SettingsTab::Files), tx));
    settle(&mut rt);
    assert!(rt.find("files-refresh-index").is_some());
    let before = host.file_scan_requests().len();
    tap_key(&mut rt, "files-refresh-index");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.files_loading);
    let requests = host.file_scan_requests();
    assert!(requests.len() > before);
    let request = requests.last().expect("refresh scan request");
    assert!(
        !request.load_cache,
        "refresh scans instead of touching the disk cache path"
    );
    assert!(!request.roots.is_empty());
}

#[test]
fn file_search_triggers_from_f_keyword_only_without_files_scope_tab() {
    let (mut rt, _host) = runtime();
    assert!(
        rt.find("scope-files").is_none(),
        "the launcher has no Files scope tab"
    );
    assert!(
        rt.find("scope-all").is_none(),
        "the launcher has no permanent scope rail"
    );
    rt.update(|s, _| {
        s.settings.file_search = true;
        s.files = Arc::new(fixtures::demo_files());
        s.set_query_text("f report");
    });
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.results.is_empty());
    assert!(rt.state.results.iter().all(|row| row.kind == RowKind::File));
    assert_eq!(rt.state.scope, Scope::All);
    assert!(rt.find("scope-files").is_none());

    rt.update(|s, _| s.set_query_text("f "));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.results.is_empty());
    rt.update(|s, _| s.set_query_text("file report"));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.results.iter().all(|row| row.kind != RowKind::File));
}

#[test]
fn file_watcher_paths_update_the_index_results_and_cache_incrementally() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    std::fs::create_dir_all(&root).unwrap();
    let cache_path = dir.path().join("file-index.json");
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.paths.file_index = Some(cache_path.clone());
        s.settings.file_search_specific_folders = true;
        s.settings.file_search_roots = vec![root.to_string_lossy().into_owned()];
        s.files = Arc::new(Vec::new());
        s.start_file_index();
        let generation = s.file_index_generation;
        s.finish_file_index_for(generation, Vec::new(), Vec::new(), Vec::new());
    });
    rt.frame(1.0 / 60.0);

    let file = root.join("live-report.txt");
    std::fs::write(&file, "hello").unwrap();
    rt.update(|s, _| s.on_file_paths_changed(vec![file.clone()]));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.files.iter().any(|entry| entry.path == file));
    paste(&mut rt, "f live-report");
    assert_eq!(rt.state.results.len(), 1);
    assert_eq!(rt.state.results[0].title, "live-report.txt");

    std::fs::remove_file(&file).unwrap();
    rt.update(|s, _| s.on_file_paths_changed(vec![file.clone()]));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.files.is_empty());
    assert!(rt.state.results.is_empty());
    rt.update(|s, _| {
        let roots = s.effective_file_roots();
        let loaded = crate::file_index::load_cache(
            &cache_path,
            &roots,
            &crate::file_index::FileScanOptions::default(),
        )
        .expect("cache saved");
        assert!(loaded.is_empty());
    });
}

#[test]
fn settings_view_shows_totals_and_hidden_pinned_manager() {
    let (mut rt, _host) = runtime();
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    assert!(rt.state.settings_window_open);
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
    assert!(rt.state.settings_window_open);
    assert!(rt.state.query.text.is_empty());
    assert_eq!(rt.state.subview, None);

    // Closing Settings returns to the tray; the launcher can be summoned and searched normally.
    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.settings_window_open);
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("settings-button").is_some());
    assert!(rt.find("scope-chip").is_none());
    for ch in ["c", "o", "d", "e"] {
        send(&mut rt, key(Key::Text(ch.into())));
    }
    assert_eq!(rt.state.results[0].title, "Visual Studio Code");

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
    assert!(rt.state.settings_window_open);
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::General);
    assert_eq!(rt.presented_focus_key(), Some("toggle-startup"));

    rt.update(|s, tx| s.open_settings_window(Some(crate::model::SettingsTab::Hotkeys), tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.settings_window_open);
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Hotkeys);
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
        s.settings_window_open = true;
    });
    rt.update(|s, tx| s.settings_window_open_failed("no display", tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.settings_window_open);
    assert!(rt.state.visible);
    assert!(
        rt.state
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
        if let Some(index) = s.results.iter().position(|row| row.id == "clip-demo-1") {
            s.selected = index;
        }
        s.refresh_panel_actions();
    });
    rt.frame(1.0 / 60.0);
    let save_index = rt
        .state
        .panel_actions
        .iter()
        .position(|action| *action == PanelAction::SaveAsSnippet)
        .expect("text clip exposes Save as Snippet");
    rt.update(|s, tx| s.activate_panel_index(save_index, tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.settings_window_open);
    assert!(!rt.state.visible);
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Commands);
    assert_eq!(rt.state.lib_mode, crate::app::LibAddMode::Snippet);
    assert_eq!(
        rt.state.lib_target.text,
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
        if let Some(index) = s.results.iter().position(|row| row.id == "clip-demo-1") {
            s.selected = index;
        }
        s.refresh_panel_actions();
    });
    rt.frame(1.0 / 60.0);
    let save_index = rt
        .state
        .panel_actions
        .iter()
        .position(|action| *action == PanelAction::SaveAsSnippet)
        .expect("text clip exposes Save as Snippet");
    rt.update(|s, tx| s.activate_panel_index(save_index, tx));
    settle(&mut rt);
    assert!(rt.state.settings_window_open);
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Commands);
    assert_eq!(rt.state.lib_mode, crate::app::LibAddMode::Snippet);
    assert!(
        rt.state.settings_focus_request.is_none(),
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
    assert!(matches!(rt.state.modal, Modal::SetAlias { .. }));
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert!(
        matches!(rt.state.modal, Modal::SetAlias { .. }),
        "Settings-owned modal survives the launcher overlay"
    );
    rt.update(|s, _| {
        s.modal = Modal::KillProcess {
            pid: 1,
            name: "launcher process".into(),
        };
        s.save_draft = rune::TextEdit::new("C:/tmp/image.png");
        s.save_error = Some("launcher save error".into());
    });
    rt.update(|s, tx| s.hide(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.modal,
        Modal::None,
        "launcher-owned modal is cleared instead of rendering in Settings"
    );
    assert!(rt.state.save_draft.text.is_empty());
    assert!(rt.state.save_error.is_none());
    assert!(rt.state.settings_window_open);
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
        rt.state.settings_tab,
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
        rt.state.icons.contains_key(&icon_key),
        "icon batches are cached while the Settings window is open even with the launcher hidden"
    );

    paste(&mut rt, "vsc");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.applications_filter.text, "vsc");
    assert!(rt.find("applications-row-app-visual-studio-code").is_some());
    assert!(rt.find("applications-row-app-microsoft-edge").is_none());

    rt.update(|s, _| {
        s.applications_filter = rune::TextEdit::new("");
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
            s.catalog.commands.push(CommandEntry {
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
        let max = rt.state.settings_scroll_max;
        if max <= 0.0 {
            assert_eq!(rt.state.settings_scroll_offset, 0.0);
            continue;
        }
        let before = rt.state.settings_scroll_offset;
        for _ in 0..8 {
            rt.wheel(480.0, 320.0, -240.0);
            rt.frame(1.0 / 60.0);
        }
        settle(&mut rt);
        assert!(
            rt.state.settings_scroll_offset > before,
            "{tab:?} should move when scrolled with the wheel (max {max})"
        );
    }
    // Guide rows are virtualized too, so scrolling remounts the window rather than carrying
    // the entire reference sheet through every frame.
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Guide), tx);
    });
    settle(&mut rt);
    let guide_before = rt.state.settings_scroll_offset;
    for _ in 0..10 {
        rt.wheel(780.0, 300.0, -240.0);
        rt.frame(1.0 / 60.0);
    }
    settle(&mut rt);
    assert!(rt.state.settings_scroll_offset > guide_before);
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
    let row_id = rt.state.results[0].id.clone();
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
    assert!(rt.state.icons.contains_key(&row_id));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].id, row_id);
}

#[test]
fn settings_applications_virtualizes_long_install_lists() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        let base = s.catalog.apps[0].clone();
        s.catalog.apps = (0..300)
            .map(|i| {
                let mut app = base.clone();
                app.id = format!("app:virtual-{i:03}");
                app.name = format!("Virtual App {i:03}");
                app.path = std::path::PathBuf::from(format!("C:/Apps/Virtual App {i:03}.lnk"));
                app.icon_key = Some(app.path.to_string_lossy().into_owned());
                app
            })
            .collect();
        s.catalog.apps_loaded = true;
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
        rt.state.settings_scroll_max > 0.0,
        "Applications scroll content is taller than its viewport"
    );
    let before_offset = rt.state.settings_scroll_offset;
    for _ in 0..20 {
        rt.wheel(600.0, 360.0, -300.0);
        rt.frame(1.0 / 60.0);
    }
    settle(&mut rt);
    assert!(
        rt.state.settings_scroll_offset > before_offset,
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
    assert!(rt.state.icons.contains_key(&icon_key));

    let before_open = host.icon_requests().len();
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Applications), tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state.icons.contains_key(&icon_key),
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
    assert!(matches!(rt.state.modal, Modal::SetAlias { .. }));
    paste(&mut rt, "vsc");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.modal, Modal::None);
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
    assert!(matches!(rt.state.modal, Modal::SetAlias { .. }));
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.modal, Modal::None);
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
        rt.state.recording_hotkey,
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
        s.shortcuts_ready = true;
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
            .settings_notice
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
    assert!(!rt.state.settings_window_open);
    assert!(rt.state.visible);
    assert_eq!(rt.presented_focus_key(), Some("query"));

    // Native window close while hidden also summons the launcher.
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| s.open_settings_window(None, tx));
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| s.settings_window_closed_callback(tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.settings_window_open);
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
    assert!(!rt.state.settings_window_open);
    assert!(rt.state.visible);
    assert_eq!(rt.state.query.text, "cargo");

    // Quitting/relaunching suppresses the return-to-launcher behavior.
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.open_settings_window(None, tx);
        s.settings_suppress_launcher_return = true;
    });
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| s.settings_window_closed_callback(tx));
    assert!(!rt.state.settings_window_open);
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
        s.lib_name = rune::TextEdit::new("My command");
        s.lib_target = rune::TextEdit::new("https://example.com");
        s.open_alias_modal("app:visual-studio-code".into(), "VS Code".into(), tx);
        s.start_recording_hotkey(crate::model::HotkeyTarget::Clipboard, tx);
        s.settings_notice = Some(crate::model::Notice::info("Settings notice"));
    });
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.lib_name.text, "My command");
    assert!(
        matches!(rt.state.modal, Modal::SetAlias { .. }),
        "settings modal survives summoning the launcher"
    );
    assert_eq!(
        rt.state.recording_hotkey,
        Some(crate::model::HotkeyTarget::Clipboard)
    );
    assert!(
        rt.state
            .settings_notice
            .as_ref()
            .is_some_and(|notice| notice.text == "Settings notice")
    );

    rt.update(|s, tx| s.hide(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.lib_name.text, "My command");
    assert!(rt.state.settings_window_open);

    rt.update(|s, tx| s.settings_window_closed_callback(tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.settings_window_open);
    assert!(rt.state.lib_mode == crate::app::LibAddMode::None);
    assert!(rt.state.recording_hotkey.is_none());
    assert!(rt.state.modal == Modal::None);
}

#[test]
fn launcher_notice_does_not_leak_into_open_settings() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Applications), tx);
        s.settings_notice = Some(crate::model::Notice::success("Settings saved"));
    });
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state.notice.is_none(),
        "preserved Settings notice is not shown in the launcher"
    );
    rt.update(|s, _| s.notice = Some(crate::model::Notice::info("Launcher copied")));
    assert_eq!(
        rt.state.notice.as_ref().map(|notice| notice.text.as_str()),
        Some("Launcher copied")
    );
    assert_eq!(
        rt.state
            .settings_notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Settings saved"),
        "launcher notice does not overwrite the Settings notice"
    );
    rt.update(|s, _tx| {
        s.settings_notice = Some(crate::model::Notice::error("Settings write failed"));
    });
    assert_eq!(
        rt.state.notice.as_ref().map(|notice| notice.text.as_str()),
        Some("Launcher copied"),
        "Settings notice does not overwrite the launcher notice"
    );
    rt.update(|s, tx| s.hide(tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.notice.is_none());
    assert_eq!(
        rt.state
            .settings_notice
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
    let path = rt.state.catalog.apps[0].path.clone();
    let app_id = rt.state.catalog.apps[0].id.clone();
    rt.update(|s, tx| s.finish_classic_uninstall("Visual Studio Code".into(), path, tx));
    settle(&mut rt);
    assert_eq!(
        rt.state.applications_visible_indices().len(),
        rt.state.catalog.apps.len(),
        "cached application indices stay aligned after uninstall"
    );
    assert!(
        rt.state
            .applications_visible_indices()
            .iter()
            .all(|&index| index < rt.state.catalog.apps.len())
    );
    assert!(!rt.state.catalog.apps.iter().any(|app| app.id == app_id));
    assert!(
        rt.state
            .applications_visible_indices()
            .iter()
            .all(|&index| rt.state.catalog.apps[index].id != app_id)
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
    let generation = rt.state.file_index_generation;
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
    assert!(!rt.state.file_privileged_loading);
    assert!(
        rt.state.file_privileged_routes.is_empty(),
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
    let generation = rt.state.file_index_generation;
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
            .file_privileged_routes
            .iter()
            .any(|route| crate::file_index::same_root(route, &submitted)),
        "submitted route that remained unreadable is dropped"
    );
    assert!(
        rt.state
            .file_privileged_routes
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
        s.shortcuts_ready = true;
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
    assert_eq!(rt.state.modal, Modal::ClearClipboard);
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.modal,
        Modal::ClearClipboard,
        "Settings-owned clear modal survives the launcher overlay"
    );
    rt.update(|s, tx| s.hide(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, Modal::ClearClipboard);
}

#[test]
fn alt_s_is_not_a_settings_shortcut_and_ctrl_comma_still_works() {
    let (mut rt, _host) = runtime();
    send(&mut rt, with_mods(Key::Text("s".into()), Mods::ALT));
    assert!(!rt.state.settings_window_open);
    send(&mut rt, with_mods(Key::Command('s'), Mods::ALT));
    assert!(!rt.state.settings_window_open);

    rt.update(|s, _| s.subview = Some(SubView::HiddenPinned));
    send(&mut rt, with_mods(Key::Text("s".into()), Mods::ALT));
    assert!(!rt.state.settings_window_open);
    // Ctrl+, still opens Settings while a subview is active.
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    assert!(rt.state.settings_window_open);

    rt.update(|s, tx| {
        s.close_settings_window(tx);
        s.subview = None;
        s.show(tx);
        let _ = s.open_panel(tx);
    });
    assert!(rt.state.panel_open);
    send(&mut rt, with_mods(Key::Text("s".into()), Mods::ALT));
    assert!(!rt.state.settings_window_open);
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    assert!(rt.state.settings_window_open);
    // Opening Settings from the panel closes the panel and hides the launcher.
    assert!(!rt.state.panel_open);
    assert!(!rt.state.visible);

    rt.update(|s, tx| {
        s.close_settings_window(tx);
        s.show(tx);
        s.panel_open = false;
        s.subview = None;
        s.modal = Modal::None;
    });
    rt.update(|s, tx| {
        let handled =
            crate::app::handle_app_key(s, &with_mods(Key::Text("s".into()), Mods::ALT), tx);
        assert!(!handled);
        assert!(!s.settings_window_open);
    });
    rt.update(|s, tx| {
        let handled = crate::app::handle_app_key(s, &with_mods(Key::Command(','), ctrl()), tx);
        assert!(handled);
        assert!(s.settings_window_open);
    });
}

#[test]
fn settings_records_and_clears_hotkeys_live() {
    let (mut rt, host) = runtime();
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    assert!(rt.state.settings_window_open);

    rt.update(|s, tx| s.start_recording_hotkey(crate::model::HotkeyTarget::Clipboard, tx));
    assert_eq!(
        rt.state.recording_hotkey,
        Some(crate::model::HotkeyTarget::Clipboard)
    );
    // Esc cancels recording without closing Settings.
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.recording_hotkey, None);
    assert!(rt.state.settings_window_open);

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
    assert_eq!(rt.state.recording_hotkey, None);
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
    assert!(rt.state.settings_window_open);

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
    assert!(rt.state.settings_window_open);
    assert_eq!(rt.presented_focus_key(), Some("toggle-startup"));

    // Enter toggles the first Settings control and keeps focus on the row.
    let before = host.startup_enabled();
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.startup_enabled(), !before);
    assert_eq!(rt.presented_focus_key(), Some("toggle-startup"));
    send(&mut rt, key(Key::Text(" ".into())));
    assert_eq!(host.startup_enabled(), before);
    assert_eq!(rt.presented_focus_key(), Some("toggle-startup"));

    // Arrow Down moves to the next toggle and Enter toggles it without leaving Settings.
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.presented_focus_key(), Some("toggle-clipboard"));
    let paused = rt.state.paused;
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.paused, !paused);
    assert_eq!(rt.presented_focus_key(), Some("toggle-clipboard"));
    assert!(rt.state.settings_window_open);

    // Reload keeps focus on its button instead of jumping back to the query.
    rt.update(|_, tx| tx.focus("settings-reload", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.settings_window_open);
    assert_eq!(rt.presented_focus_key(), Some("settings-reload"));

    // Ctrl+Tab cycles tabs and focuses the first control in the new tab.
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Appearance);
    assert_eq!(rt.presented_focus_key(), Some("appearance-theme-warm"));
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Hotkeys);
    assert_eq!(rt.presented_focus_key(), Some("hotkey-main-record"));
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Evaluation);
    assert_eq!(rt.presented_focus_key(), Some("eval-opt-highlight"));
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(
        rt.state.settings_tab,
        crate::model::SettingsTab::Applications
    );
    assert_eq!(rt.presented_focus_key(), Some("applications-search"));
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Files);
    assert_eq!(rt.presented_focus_key(), Some("toggle-file-search"));
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Commands);
    assert_eq!(rt.presented_focus_key(), Some("lib-add-cmd"));
    let shift_ctrl_reverse = Mods {
        ctrl: true,
        cmd: true,
        shift: true,
        ..Mods::NONE
    };
    send(&mut rt, with_mods(Key::Tab, shift_ctrl_reverse));
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Files);
    assert_eq!(rt.presented_focus_key(), Some("toggle-file-search"));
    send(&mut rt, with_mods(Key::Tab, shift_ctrl_reverse));
    assert_eq!(
        rt.state.settings_tab,
        crate::model::SettingsTab::Applications
    );
    assert_eq!(rt.presented_focus_key(), Some("applications-search"));

    // Sidebar Up/Down move between sections and keep focus in the sidebar; Right enters the
    // active section body.
    rt.update(|_, tx| tx.focus("settings-tab-eval", true));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("settings-tab-eval"));
    send(&mut rt, key(Key::Up));
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Hotkeys);
    assert_eq!(rt.presented_focus_key(), Some("settings-tab-hotkeys"));
    rt.update(|_, tx| tx.focus("settings-tab-eval", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Down));
    assert_eq!(
        rt.state.settings_tab,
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
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Guide);
    assert_eq!(rt.presented_focus_key(), Some("guide-alias-cb"));
    assert!(rt.find("guide-keyboard-card").is_some());

    let assert_in_guide_body = |rt: &Runtime<AppState>| {
        let focus = rt.presented_focus_key();
        assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Guide);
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
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Evaluation);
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
        let focused = s.rem_base_draft.focused;
        s.rem_base_draft = rune::TextEdit::new("20");
        s.rem_base_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.settings.evaluation.rem_base_px, 20.0);
    assert_eq!(rt.presented_focus_key(), Some("eval-rem-base"));

    // Library form: Enter on + Command opens the form and focuses Name, Tab moves fields, and
    // Enter in a field submits the form and returns focus to + Command.
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(
        rt.state.settings_tab,
        crate::model::SettingsTab::Applications
    );
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Files);
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Commands);
    assert_eq!(rt.presented_focus_key(), Some("lib-add-cmd"));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.lib_mode, crate::app::LibAddMode::Command);
    assert_eq!(rt.presented_focus_key(), Some("lib-name"));
    paste(&mut rt, "Open GitHub");
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.presented_focus_key(), Some("lib-target"));
    paste(&mut rt, "https://github.com");
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.presented_focus_key(), Some("lib-extra"));
    paste(&mut rt, "GitHub");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.lib_mode, crate::app::LibAddMode::None);
    assert_eq!(rt.presented_focus_key(), Some("lib-add-cmd"));
    assert!(
        rt.state
            .catalog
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
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Appearance);
    assert_eq!(rt.presented_focus_key(), Some("appearance-theme-warm"));
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Hotkeys);
    assert_eq!(rt.presented_focus_key(), Some("hotkey-main-record"));

    // Enter starts recording while the record button keeps focus; Esc cancels and stays put.
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        rt.state.recording_hotkey,
        Some(crate::model::HotkeyTarget::Main)
    );
    assert_eq!(rt.presented_focus_key(), Some("hotkey-main-record"));
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.recording_hotkey, None);
    assert!(rt.state.settings_window_open);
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
    assert_eq!(rt.state.recording_hotkey, None);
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
    assert_eq!(rt.state.modal, Modal::PatchNotes);
    assert_eq!(rt.presented_focus_key(), Some("patch-notes-dialog"));
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.modal, Modal::None);
    assert!(rt.state.settings_window_open);
    assert_eq!(rt.presented_focus_key(), Some("settings-patch-notes"));
}

#[test]
fn settings_clear_clipboard_modal_keeps_focus_in_settings() {
    let (mut rt, _host) = runtime();
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    rt.update(|_, tx| tx.focus("settings-clear-clipboard", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.modal, Modal::ClearClipboard);
    assert_eq!(rt.presented_focus_key(), Some("modal-clear"));
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.modal, Modal::None);
    assert!(rt.state.settings_window_open);
    assert_eq!(rt.presented_focus_key(), Some("settings-clear-clipboard"));

    // Confirming clears history; the opener disappears, but focus stays inside Settings.
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.modal, Modal::ClearClipboard);
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.modal, Modal::None);
    assert!(rt.state.clipboard.is_empty());
    assert!(rt.state.settings_window_open);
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
        rt.state.settings_tab,
        crate::model::SettingsTab::Applications
    );
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Files);
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Commands);
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.lib_mode, crate::app::LibAddMode::Command);
    assert_eq!(rt.presented_focus_key(), Some("lib-name"));

    // Esc cancels the Library form and returns focus to + Command.
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.lib_mode, crate::app::LibAddMode::None);
    assert!(rt.state.settings_window_open);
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
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Files);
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
        rt.state.settings_tab,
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
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Evaluation);
    rt.update(|_, tx| tx.focus("eval-rem-base", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.settings_window_open);
    assert_eq!(rt.state.subview, None);
    assert!(rt.state.visible);

    // Backspace on a non-text Settings control never leaks into the hidden launcher query.
    let (mut rt, _host) = runtime();
    paste(&mut rt, "cod");
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    assert!(rt.state.settings_window_open);
    assert_eq!(rt.presented_focus_key(), Some("toggle-startup"));
    send(&mut rt, key(Key::Backspace));
    assert!(rt.state.settings_window_open);
    assert_eq!(rt.state.query.text, "cod");
}

#[test]
fn settings_guide_alias_enter_opens_view_and_closes() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| s.open_guide(tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.settings_window_open);
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Guide);
    assert_eq!(rt.presented_focus_key(), Some("guide-alias-cb"));
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.settings_window_open);
    assert!(rt.state.visible);
    assert_eq!(rt.state.subview, None);
    assert_eq!(rt.state.scope, Scope::Clipboard);
    assert_eq!(rt.state.query.text, "");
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
    assert!(matches!(rt.state.modal, Modal::SetAlias { .. }));
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.modal, Modal::None);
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
    assert!(rt.state.settings_window_open);
    assert!(rt.state.settings_tab == crate::model::SettingsTab::Aliases);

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
    assert!(matches!(rt.state.modal, Modal::SetAlias { .. }));
    rt.update(|s, _| {
        let focused = s.alias_draft.focused;
        s.alias_draft = rune::TextEdit::new("");
        s.alias_draft.focused = focused;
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
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Plugins);
    assert_eq!(
        rt.state.plugin_settings_subtab,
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
        rt.state.settings_tab,
        crate::model::SettingsTab::Applications
    );

    rt.update(|s, tx| s.open_guide(tx));
    rt.frame(1.0 / 60.0);
    tap_key(&mut rt, "guide-open-hotkeys");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Hotkeys);

    // Section aliases are editable from Hotkeys, reject conflicts, and update the Guide.
    rt.update(|_, tx| tx.focus("hotkeys-keyword-edit-system", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert!(matches!(
        rt.state.modal,
        Modal::SetViewKeyword {
            scope: Scope::System
        }
    ));
    rt.update(|s, _| {
        let focused = s.view_keyword_draft.focused;
        s.view_keyword_draft = rune::TextEdit::new("s");
        s.view_keyword_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.modal, Modal::None);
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
        let focused = s.view_keyword_draft.focused;
        s.view_keyword_draft = rune::TextEdit::new("s");
        s.view_keyword_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert!(matches!(
        rt.state.modal,
        Modal::SetViewKeyword {
            scope: Scope::Commands
        }
    ));
    assert!(
        rt.state
            .view_keyword_error
            .as_deref()
            .is_some_and(|error| error.contains("System & Controls"))
    );
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.modal, Modal::None);

    rt.update(|s, tx| s.open_guide(tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("guide-alias-s").is_some());
    tap_key(&mut rt, "guide-alias-s");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.scope, Scope::System);
    assert_eq!(rt.state.query.text, "");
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
    assert_eq!(rt.state.subview, Some(SubView::HiddenPinned));
    let focus = rt.presented_focus_key();
    assert_eq!(
        focus,
        Some("hidden-pinned-back"),
        "removing the focused action falls back to Back inside Hidden & Pinned"
    );
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.subview, None);
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn eval_history_keyboard_uses_and_removes_entries() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.eval_history
            .record_raw(crate::eval::EvalModule::Math, "2+2", "2+2", "4", "4", s.now);
        s.eval_history.record_raw(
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
    assert_eq!(rt.state.subview, None);
    assert_eq!(rt.state.query.text, "3*3");
    assert_eq!(rt.presented_focus_key(), Some("query"));

    // Remove deletes the entry and stays in the view with focus somewhere useful.
    rt.update(|s, tx| s.open_subview(SubView::EvalHistory, tx));
    rt.frame(1.0 / 60.0);
    let before = rt.state.eval_history.entries.len();
    rt.update(|_, tx| tx.focus("eval-hist-rm-0", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.eval_history.entries.len(), before - 1);
    assert_eq!(rt.state.subview, Some(SubView::EvalHistory));
    let focus = rt.presented_focus_key();
    assert_eq!(
        focus,
        Some("eval-hist-rm-0"),
        "removing the first row leaves focus on the next row's remove button"
    );

    // Enter on a row copies the result and closes with the HUD.
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.eval_history
            .record_raw(crate::eval::EvalModule::Math, "2+2", "2+2", "4", "4", s.now);
    });
    rt.update(|s, tx| s.open_subview(SubView::EvalHistory, tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("eval-hist-0"));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.subview, None);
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
    assert_eq!(rt.state.subview, Some(SubView::ScriptOutput));
    assert_eq!(rt.presented_focus_key(), Some("script-cancel"));

    // Enter cancels the running script; finishing returns focus to Rerun.
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.script_view.as_ref().unwrap().cancelling);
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
    assert_eq!(rt.state.subview, Some(SubView::ScriptOutput));
    assert_eq!(rt.presented_focus_key(), Some("script-copy-output"));
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.subview, None);
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn screen_ocr_buttons_are_keyboard_reachable() {
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.finish_screen_ocr(0, Ok(Some("Captured text".into())), tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.subview, Some(SubView::ScreenOcr));
    assert_eq!(rt.presented_focus_key(), Some("query"));
    assert!(rt.state.query.focused);

    // Tab reaches Back and the action group; Enter on Copy Text copies and keeps the view open.
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.presented_focus_key(), Some("screen-ocr-back"));
    assert!(!rt.state.query.focused);
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.presented_focus_key(), Some("screen-ocr-copy"));
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        host.copied().last().map(String::as_str),
        Some("Captured text")
    );
    assert_eq!(rt.state.subview, Some(SubView::ScreenOcr));
    assert_eq!(rt.presented_focus_key(), Some("screen-ocr-copy"));

    // Ctrl+Enter works while focus is on a button too.
    send(&mut rt, with_mods(Key::Enter, ctrl()));
    assert_eq!(host.copied().len(), 2);
    assert_eq!(rt.state.subview, Some(SubView::ScreenOcr));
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
        s.eval_history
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
    assert_eq!(rt.state.subview, Some(SubView::ScriptOutput));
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
    assert_eq!(rt.state.results[0].title, "Clear clipboard history…");
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("clear-dialog").is_some());
    assert_eq!(rt.state.modal, Modal::ClearClipboard);
    // A point inside the card but outside the centred dialogue dismisses it.
    rt.pointer_down(80.0, 90.0);
    rt.pointer_up(80.0, 90.0);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, Modal::None);
    assert!(rt.state.visible);
    assert_eq!(rt.state.clipboard.len(), 7);

    host.set_defer_entrance(true);
    rt.update(|s, tx| {
        s.on_window_focus(true, tx);
        crate::app::on_window_closed(s, tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.visible);
    assert!(!rt.state.panel_open);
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
    state.hotkey = "ctrl+alt+space".into();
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
    assert!(rt.state.paused);
    assert_eq!(host.tray_syncs(), vec![true]);
    let raw = std::fs::read_to_string(&settings_path).unwrap();
    assert!(raw.contains("clipboard_history = false"), "raw: {raw}");
    assert!(raw.contains("hotkey = \"ctrl+alt+space\""), "raw: {raw}");

    // Searching "resume" now surfaces the toggle; Enter resumes.
    rt.state.set_query_text("resume");
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.paused);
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
    assert!(rt.state.paused);
    assert!(!rt.state.visible);
    assert!(!host.is_visible());

    rt.update(|s, tx| s.tray_clear_clipboard(tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.scope, Scope::Clipboard);
    assert_eq!(rt.state.modal, Modal::ClearClipboard);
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
    assert!(matches!(rt.state.modal, Modal::ConfirmRecycle { .. }));
    assert_eq!(rt.presented_focus_key(), Some("modal-recycle"));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(host.recycled_paths(), vec![file.clone()]);

    open_recycle(&mut rt);
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.presented_focus_key(), Some("modal-cancel"));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(host.recycled_paths(), vec![file.clone()]);

    open_recycle(&mut rt);
    send(&mut rt, key(Key::Left));
    assert_eq!(rt.presented_focus_key(), Some("modal-cancel"));
    send(&mut rt, key(Key::Right));
    assert_eq!(rt.presented_focus_key(), Some("modal-recycle"));
    send(&mut rt, key(Key::Left));
    send(&mut rt, key(Key::Text(" ".into())));
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(host.recycled_paths(), vec![file]);

    open_recycle(&mut rt);
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.modal, Modal::None);

    // Destructive system confirmation also confirms with Enter.
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.modal = Modal::ConfirmSystem(crate::model::SystemAction::EmptyRecycleBin);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("modal-system-confirm"));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.modal, Modal::None);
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
    assert_eq!(rt.state.panel_actions, vec![PanelAction::RenameFile]);
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.presented_focus_key(), Some("rename-input"));
    rt.update(|s, _| {
        let focused = s.rename_draft.focused;
        s.rename_draft = rune::TextEdit::new("renamed.txt");
        s.rename_draft.focused = focused;
    });
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.presented_focus_key(), Some("modal-cancel"));
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.presented_focus_key(), Some("rename-save"));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(
        host.renamed_paths(),
        vec![(file.clone(), dir.path().join("renamed.txt"))]
    );

    // Alias modal: Tab reaches Clear/Cancel/Save and Enter activates the focused button.
    let (mut rt, host) = runtime();
    paste(&mut rt, "code");
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "alias");
    assert_eq!(rt.state.panel_actions, vec![PanelAction::SetAlias]);
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("alias-input"));
    rt.update(|s, _| {
        let focused = s.alias_draft.focused;
        s.alias_draft = rune::TextEdit::new("vsc");
        s.alias_draft.focused = focused;
    });
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.presented_focus_key(), Some("alias-clear"));
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.presented_focus_key(), Some("modal-cancel"));
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.presented_focus_key(), Some("alias-save"));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.modal, Modal::None);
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
    assert_eq!(rt.state.clipboard_count, 7);
    rt.update(|s, _tx| {
        s.clipboard.upsert(
            "clip-live".into(),
            "fresh from the clipboard worker".into(),
            s.now,
        );
        s.on_clipboard_changed();
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.clipboard_count, 8);
    assert_eq!(rt.state.results[0].id, "clip-live");
}

// ---- Visual geometry & accessibility ---------------------------------------------------------

#[test]
fn ten_rows_and_two_headers_fit_above_the_footer_without_clipping() {
    // Build a list with exactly two sections and 10+ rows.
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.scope = Scope::Clipboard;
        // 8 clipboard entries fill the left pane; add more from fixtures to verify scrolling.
        s.set_query_text("");
    });
    rt.frame(1.0 / 60.0);
    let footer = rt.presented("footer").expect("footer laid out").0;
    let scroll = rt.presented("results-scroll").expect("list laid out").0;
    assert!(
        scroll[1] + scroll[3] <= footer[1] + 0.6,
        "list viewport {} overlaps footer {}",
        scroll[1] + scroll[3],
        footer[1]
    );

    // In All scope idle, multiple sections are present; rows are compact 38 pt cards.
    let (mut rt, _host) = runtime();
    rt.frame(1.0 / 30.0);
    let card = rt.presented("card").expect("card laid out").0;
    let footer = rt.presented("footer").expect("footer laid out").0;
    assert!(footer[1] + footer[3] <= card[1] + card[3] + 0.5);
    assert!(rt.find("list-0").is_some());
    let row = rt.presented("list-1").expect("first data row laid out").0;
    assert!(
        (row[3] - theme::ROW_HEIGHT).abs() < 0.6,
        "row height {} should be compact {}",
        row[3],
        theme::ROW_HEIGHT
    );
    // Enough rows fit in the viewport: 9-10 compact rows.
    let header = rt.presented("header").unwrap().0;
    assert!(header[3] > 0.0);
    let visible_rows = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.rect[3] > 30.0 && e.rect[3] < 40.0)
        .count();
    assert!(
        visible_rows >= 9,
        "expected at least 9 compact rows laid out, saw {visible_rows}"
    );
}

#[test]
fn overflow_cue_appears_only_when_content_exceeds_viewport() {
    let (mut rt, _host) = runtime();
    settle(&mut rt);
    assert!(
        view::content_overflows(&rt.state),
        "the dashboard with Settings and Guide needs scrolling"
    );
    assert!(
        rt.state.results.iter().any(|r| r.id == "view:clipboard"),
        "dashboard exposes Tools & Views rows"
    );
    assert!(
        rt.state.results.iter().any(|r| r.id == "tool:settings")
            && rt.state.results.iter().any(|r| r.id == "tool:guide"),
        "dashboard exposes Settings and Guide in Tools & Views"
    );
    assert!(
        rt.find("list-scrollbar-thumb").is_some(),
        "overflowing dashboard shows the scrollbar cue"
    );

    // Pin enough items to exceed the viewport; the scrollbar cue must appear.
    rt.update(|s, _| {
        for app in &s.catalog.apps {
            s.local.toggle_pin(&app.id);
        }
        for command in s.catalog.commands.iter().filter(|c| c.quicklink.is_none()) {
            s.local.toggle_pin(&command.id);
        }
        for snippet in &s.catalog.snippets {
            s.local.toggle_pin(&snippet.id);
        }
        for window in &s.windows {
            s.local.toggle_pin(&window.id());
        }
        s.set_query_text("");
    });
    settle(&mut rt);
    assert!(
        view::content_overflows(&rt.state),
        "pinned overflow exceeds the viewport"
    );
    assert!(
        rt.find("list-scrollbar-thumb").is_some(),
        "overflowing list shows the scrollbar cue"
    );

    paste(&mut rt, "visual");
    settle(&mut rt);
    assert!(
        !view::content_overflows(&rt.state),
        "short result list fits without overflow (query {:?}, {} results, max {} viewport {} measured {})",
        rt.state.query.text,
        rt.state.results.len(),
        rt.state.list_scroll_max,
        rt.state.list_scroll_viewport,
        rt.state.list_scroll_measured
    );
    assert!(
        rt.find("list-scrollbar-thumb").is_none(),
        "scrollbar disappears when results fit"
    );
    assert!(rt.find("index-status").is_none());
}

#[test]
fn accessibility_tree_exposes_options_headings_panel_and_dialog() {
    use rune::a11y::Role;

    let (mut rt, _host) = runtime();
    rt.frame(1.0 / 30.0);
    let tree = rt.accessibility_tree();
    let roles: Vec<Role> = tree.nodes.iter().map(|(_, node)| node.role()).collect();
    assert!(roles.contains(&Role::ListBox), "results expose a listbox");
    assert!(
        roles.contains(&Role::Heading),
        "section headers are headings"
    );
    let options: Vec<_> = tree
        .nodes
        .iter()
        .map(|(_, node)| node)
        .filter(|node| node.role() == Role::ListBoxOption)
        .collect();
    assert!(options.len() >= 5, "rows are exposed as listbox options");
    let selected: Vec<_> = options
        .iter()
        .filter(|node| node.is_selected() == Some(true))
        .collect();
    assert_eq!(selected.len(), 1, "exactly one option is selected");
    assert!(tree.nodes.iter().any(|(_, node)| {
        node.role() == Role::TextInput && node.label().is_some_and(|l| l.contains("Search apps"))
    }));

    // Action panel adds options and close-panel accessible state.
    rt.update(|s, tx| {
        s.set_query_text("terminal");
        s.open_panel(tx);
    });
    rt.frame(1.0 / 30.0);
    let tree = rt.accessibility_tree();
    assert!(tree.nodes.iter().any(|(_, node)| {
        node.role() == Role::ListBox && node.label().is_some_and(|l| l == "Actions")
    }));

    // Clear-history modal exposes dialogue and buttons.
    rt.update(|s, tx| {
        s.set_scope(Scope::Clipboard, tx);
        s.open_clear_modal(tx);
    });
    rt.frame(1.0 / 30.0);
    let tree = rt.accessibility_tree();
    assert!(tree.nodes.iter().any(|(_, node)| {
        node.role() == Role::Dialog
            && node
                .label()
                .is_some_and(|l| l.contains("Clear clipboard history"))
    }));
    assert!(tree.nodes.iter().any(|(_, node)| {
        node.role() == Role::Button && node.label().is_some_and(|l| l == "Cancel")
    }));
}

#[test]
fn entrance_spring_and_theme_tokens_remain_intact() {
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
    assert!((before - after - theme::ENTRANCE_LIFT).abs() < 0.6);
    assert!(
        positions
            .iter()
            .filter(|&&y| y > after + 0.5 && y < before - 0.5)
            .count()
            >= 3,
        "spring traverses intermediate positions"
    );
    // Fixed window size means the header top never moves as results change.
    let top_before = rt.presented("header").unwrap().0[1];
    rt.update(|s, _| s.set_query_text("code"));
    settle(&mut rt);
    let top_after = rt.presented("header").unwrap().0[1];
    assert!(
        (top_before - top_after).abs() < 0.1,
        "top anchor stays fixed"
    );
}

#[test]
fn path_browsing_creates_new_folders_and_files() {
    let dir = tempfile::tempdir().unwrap();
    let (mut rt, host) = runtime();
    paste(&mut rt, &crate::path_browse::dir_query(dir.path()));

    // Ctrl+Shift+N opens the folder creation modal.
    send(
        &mut rt,
        with_mods(
            Key::Command('n'),
            Mods {
                shift: true,
                ..ctrl()
            },
        ),
    );
    assert!(matches!(
        rt.state.modal,
        Modal::CreateEntry {
            kind: NewEntryKind::Folder,
            ..
        }
    ));
    assert!(rt.find("create-dialog").is_some());
    assert_eq!(rt.presented_focus_key(), Some("create-input"));

    // Invalid names stay inline; the host is not called.
    rt.update(|s, _| {
        let focused = s.create_draft.focused;
        s.create_draft = rune::TextEdit::new("bad/name");
        s.create_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert!(matches!(rt.state.modal, Modal::CreateEntry { .. }));
    assert!(
        rt.state
            .create_error
            .as_deref()
            .unwrap_or_default()
            .contains("cannot contain")
    );
    assert!(host.created_folders().is_empty());

    // A valid folder calls the host and closes the modal.
    rt.update(|s, _| {
        let focused = s.create_draft.focused;
        s.create_draft = rune::TextEdit::new("Project");
        s.create_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(host.created_folders(), vec![dir.path().join("Project")]);
    assert_eq!(
        rt.state.notice.as_ref().map(|notice| notice.text.as_str()),
        Some("Created folder \"Project\"")
    );

    // Ctrl+Alt+N creates a new file.
    send(
        &mut rt,
        with_mods(
            Key::Command('n'),
            Mods {
                alt: true,
                ..ctrl()
            },
        ),
    );
    assert!(matches!(
        rt.state.modal,
        Modal::CreateEntry {
            kind: NewEntryKind::File,
            ..
        }
    ));
    rt.update(|s, _| {
        let focused = s.create_draft.focused;
        s.create_draft = rune::TextEdit::new("notes.txt");
        s.create_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(host.created_files(), vec![dir.path().join("notes.txt")]);
    assert_eq!(
        rt.state.notice.as_ref().map(|notice| notice.text.as_str()),
        Some("Created file \"notes.txt\"")
    );

    // Existing names are rejected before calling the host.
    std::fs::create_dir(dir.path().join("Existing")).unwrap();
    send(
        &mut rt,
        with_mods(
            Key::Command('n'),
            Mods {
                shift: true,
                ..ctrl()
            },
        ),
    );
    rt.update(|s, _| {
        let focused = s.create_draft.focused;
        s.create_draft = rune::TextEdit::new("Existing");
        s.create_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert!(matches!(rt.state.modal, Modal::CreateEntry { .. }));
    assert!(
        rt.state
            .create_error
            .as_deref()
            .unwrap_or_default()
            .contains("already exists")
    );
    assert_eq!(host.created_folders().len(), 1);
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.modal, Modal::None);
}

#[test]
fn path_browsing_copy_cut_and_paste_files() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    let dest_cut = dir.path().join("dest-cut");
    std::fs::create_dir(&src).unwrap();
    std::fs::create_dir(&dst).unwrap();
    std::fs::create_dir(&dest_cut).unwrap();
    let file = src.join("report.txt");
    std::fs::write(&file, "hello").unwrap();
    std::fs::write(dst.join("keep.txt"), "keep").unwrap();
    let (mut rt, host) = runtime();

    paste(&mut rt, &crate::path_browse::dir_query(&src));
    assert_eq!(rt.state.results[0].title, "report.txt");
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "copy file");
    assert_eq!(rt.state.panel_actions.first(), Some(&PanelAction::CopyFile));
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.copied_files(), vec![vec![file.clone()]]);
    assert!(
        rt.state
            .file_clipboard
            .as_ref()
            .is_some_and(|clip| !clip.cut && clip.paths == vec![file.clone()])
    );
    assert!(!rt.state.visible);

    // Reopen, navigate to dst, and paste a copy.
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    paste(&mut rt, &crate::path_browse::dir_query(&dst));
    assert!(rt.state.panel_actions.contains(&PanelAction::PasteFiles));
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "paste files");
    assert_eq!(rt.state.panel_actions, vec![PanelAction::PasteFiles]);
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.copied_paths().len(), 1);
    assert!(crate::path_browse::same_path(
        &host.copied_paths()[0].0,
        &file
    ));
    assert!(
        crate::path_browse::same_path(&host.copied_paths()[0].1, &dst.join("report.txt")),
        "unexpected paste target: {:?}",
        host.copied_paths()[0].1
    );
    assert_eq!(
        rt.state.notice.as_ref().map(|notice| notice.text.as_str()),
        Some("Pasted \"report.txt\"")
    );
    assert!(rt.state.file_clipboard.is_some());

    // Copying again into the same folder automatically picks a unique name.
    std::fs::write(dst.join("report.txt"), "existing").unwrap();
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "paste files");
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.copied_paths().len(), 2);
    assert_eq!(
        host.copied_paths()[1]
            .1
            .file_name()
            .map(|name| name.to_string_lossy().into_owned()),
        Some("report - Copy.txt".to_owned())
    );

    // Cut File stores a move clipboard without hiding; Ctrl+Shift+V moves it into the folder.
    rt.update(|s, tx| s.browse_folder(&src, tx));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "cut file");
    assert_eq!(rt.state.panel_actions, vec![PanelAction::CutFile]);
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.visible);
    assert!(
        rt.state
            .file_clipboard
            .as_ref()
            .is_some_and(|clip| clip.cut && clip.paths == vec![file.clone()])
    );
    assert!(
        rt.state
            .notice
            .as_ref()
            .is_some_and(|notice| notice.text.starts_with("Cut \"report.txt\""))
    );

    rt.update(|s, tx| s.browse_folder(&dest_cut, tx));
    rt.frame(1.0 / 60.0);
    send(
        &mut rt,
        with_mods(
            Key::Command('v'),
            Mods {
                shift: true,
                ..ctrl()
            },
        ),
    );
    assert_eq!(
        host.moved_paths(),
        vec![(file.clone(), dest_cut.join("report.txt"))]
    );
    assert!(rt.state.file_clipboard.is_none());
    assert_eq!(
        rt.state.notice.as_ref().map(|notice| notice.text.as_str()),
        Some("Moved \"report.txt\" here")
    );
}

#[test]
fn file_rows_and_preview_offer_copy_only_os_drag_items() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.txt");
    let b = dir.path().join("b.txt");
    std::fs::write(&a, "alpha").unwrap();
    std::fs::write(&b, "beta").unwrap();
    let (mut rt, _host) = runtime();
    paste(&mut rt, &crate::path_browse::dir_query(dir.path()));
    assert_eq!(rt.state.results.len(), 2);
    let first_id = rt.state.results[0].id.clone();
    let row_key = result_row_layout_key(&rt, &first_id);
    let (rx, ry) = rt.find(&row_key).expect("first file row laid out");
    rt.pointer_down(rx, ry);
    rt.pointer_move(rx + 20.0, ry);
    let start = rt.take_drag_out().expect("file row starts an OS drag");
    assert_eq!(start.item.paths(), std::slice::from_ref(&a));
    assert!(!start.item.allows_move(), "file drags are copy-only");
    assert!(
        !start.item.drops_within_app(),
        "dropping back on Runecall should not accept the file drag"
    );
    rt.pointer_up(rx + 20.0, ry);
    rt.frame(1.0 / 60.0);

    // Dragging a checked multi-selection carries every selected file.
    let (mut rt, _host) = runtime();
    paste(&mut rt, &crate::path_browse::dir_query(dir.path()));
    let row_key = result_row_layout_key(&rt, &first_id);
    send(&mut rt, with_mods(Key::Text(" ".into()), ctrl()));
    send(&mut rt, key(Key::Down));
    send(&mut rt, with_mods(Key::Text(" ".into()), ctrl()));
    let (rx, ry) = rt.find(&row_key).expect("first file row still laid out");
    rt.pointer_down(rx, ry);
    rt.pointer_move(rx + 20.0, ry);
    let batch = rt
        .take_drag_out()
        .expect("multi-selection starts an OS drag");
    let mut paths = batch.item.paths().to_vec();
    paths.sort();
    assert_eq!(paths, vec![a.clone(), b.clone()]);
    assert!(!batch.item.allows_move());
    rt.pointer_up(rx + 20.0, ry);
    rt.frame(1.0 / 60.0);

    // The preview pane drags the highlighted file too.
    let (mut rt, _host) = runtime();
    paste(&mut rt, &crate::path_browse::dir_query(dir.path()));
    let (px, py) = rt.find("file-preview").expect("preview pane laid out");
    rt.pointer_down(px, py);
    rt.pointer_move(px + 20.0, py);
    let preview = rt.take_drag_out().expect("preview starts an OS drag");
    assert_eq!(preview.item.paths(), std::slice::from_ref(&a));
    assert!(!preview.item.allows_move());
    rt.pointer_up(px + 20.0, py);
    rt.frame(1.0 / 60.0);

    // A stale indexed path no longer exists and must not offer a broken CF_HDROP payload.
    std::fs::remove_file(&a).unwrap();
    assert!(rt.state.selected_file_drag_item().is_none());
}

#[test]
fn non_file_rows_do_not_start_file_drags() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "code");
    let row_id = rt.state.results[0].id.clone();
    let row_key = result_row_layout_key(&rt, &row_id);
    let (x, y) = rt.find(&row_key).expect("app row laid out");
    rt.pointer_down(x, y);
    rt.pointer_move(x + 20.0, y);
    assert!(rt.take_drag_out().is_none());
    rt.pointer_up(x + 20.0, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "Visual Studio Code");
}

#[test]
fn path_browsing_multi_select_batches_copy_move_and_recycle() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["a.txt", "b.txt", "c.txt"] {
        std::fs::write(dir.path().join(name), name).unwrap();
    }
    let (mut rt, host) = runtime();
    paste(&mut rt, &crate::path_browse::dir_query(dir.path()));
    assert_eq!(rt.state.results.len(), 3);

    // Ctrl+Space toggles the current row; moving keeps the selection set.
    send(&mut rt, with_mods(Key::Text(" ".into()), ctrl()));
    assert_eq!(rt.state.multi_selected.len(), 1);
    send(&mut rt, key(Key::Down));
    send(&mut rt, with_mods(Key::Text(" ".into()), ctrl()));
    assert_eq!(rt.state.multi_selected.len(), 2);
    assert_eq!(rt.state.panel_label(PanelAction::CopyFile), "Copy 2 Items");
    assert_eq!(rt.state.panel_label(PanelAction::CutFile), "Cut 2 Items");
    assert_eq!(rt.state.panel_label(PanelAction::MoveFile), "Move 2 Items…");
    let bin = if cfg!(target_os = "linux") {
        "Bin"
    } else {
        "Recycle Bin"
    };
    assert_eq!(
        rt.state.panel_label(PanelAction::RecycleFile),
        format!("Move 2 Items to {bin}")
    );
    assert!(!rt.state.panel_actions.contains(&PanelAction::RenameFile));

    send(&mut rt, key(Key::Right));
    paste(&mut rt, "copy 2 items");
    assert_eq!(rt.state.panel_actions.first(), Some(&PanelAction::CopyFile));
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.copied_files().len(), 1);
    assert_eq!(host.copied_files()[0].len(), 2);
    assert!(rt.state.multi_selected.is_empty());

    // Batch move calls the host for every selected path.
    let (mut rt, host) = runtime();
    paste(&mut rt, &crate::path_browse::dir_query(dir.path()));
    send(&mut rt, with_mods(Key::Text(" ".into()), ctrl()));
    send(&mut rt, key(Key::Down));
    send(&mut rt, with_mods(Key::Text(" ".into()), ctrl()));
    let dest = dir.path().join("dest");
    std::fs::create_dir(&dest).unwrap();
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "relocate");
    assert_eq!(rt.state.panel_actions, vec![PanelAction::MoveFile]);
    send(&mut rt, key(Key::Enter));
    assert!(matches!(rt.state.modal, Modal::MoveFile { .. }));
    rt.update(|s, _| {
        let focused = s.move_draft.focused;
        s.move_draft = rune::TextEdit::new(dest.display().to_string());
        s.move_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(host.moved_paths().len(), 2);
    assert!(
        rt.state
            .notice
            .as_ref()
            .is_some_and(|notice| notice.text.starts_with("Moved 2 items"))
    );

    // Batch recycle confirms once and recycles every selected path.
    let (mut rt, host) = runtime();
    paste(&mut rt, &crate::path_browse::dir_query(dir.path()));
    send(&mut rt, with_mods(Key::Text(" ".into()), ctrl()));
    send(&mut rt, key(Key::Down));
    send(&mut rt, with_mods(Key::Text(" ".into()), ctrl()));
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "recycle");
    assert_eq!(rt.state.panel_actions, vec![PanelAction::RecycleFile]);
    send(&mut rt, key(Key::Enter));
    assert!(matches!(rt.state.modal, Modal::ConfirmRecycle { .. }));
    tap_key(&mut rt, "modal-recycle");
    assert_eq!(host.recycled_paths().len(), 2);
    let expected_notice = format!("Moved 2 items to the {bin}");
    assert_eq!(
        rt.state.notice.as_ref().map(|notice| notice.text.as_str()),
        Some(expected_notice.as_str())
    );
}

#[test]
fn path_browsing_history_supports_back_forward_and_panel_actions() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a");
    let b = a.join("b");
    std::fs::create_dir_all(&b).unwrap();
    std::fs::write(b.join("deep.txt"), "x").unwrap();
    let (mut rt, _host) = runtime();
    let root_query = crate::path_browse::dir_query(dir.path());
    paste(&mut rt, &root_query);
    assert_eq!(rt.state.results[0].title, "a");

    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.query.text, crate::path_browse::dir_query(&a));
    assert!(rt.state.panel_actions.contains(&PanelAction::PathBack));
    assert!(!rt.state.panel_actions.contains(&PanelAction::PathForward));

    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.query.text, crate::path_browse::dir_query(&b));
    assert_eq!(rt.state.results[0].title, "deep.txt");

    // Back goes to a/, forward returns to b/.
    send(&mut rt, with_mods(Key::Left, Mods::ALT));
    assert_eq!(rt.state.query.text, crate::path_browse::dir_query(&a));
    assert!(rt.state.panel_actions.contains(&PanelAction::PathForward));
    send(&mut rt, with_mods(Key::Right, Mods::ALT));
    assert_eq!(rt.state.query.text, crate::path_browse::dir_query(&b));

    // Alt+Up also participates in history and supports walking back again.
    send(&mut rt, with_mods(Key::Up, Mods::ALT));
    assert_eq!(rt.state.query.text, crate::path_browse::dir_query(&a));
    send(&mut rt, with_mods(Key::Left, Mods::ALT));
    assert_eq!(rt.state.query.text, crate::path_browse::dir_query(&b));

    // Panel Back/Forward actions mirror the keyboard shortcuts.
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "back");
    assert_eq!(rt.state.panel_actions, vec![PanelAction::PathBack]);
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.query.text, crate::path_browse::dir_query(&a));
    assert!(rt.state.panel_actions.contains(&PanelAction::PathForward));
}

#[test]
fn hidden_window_renders_transparent_root_and_show_resets_query() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "terminal");
    assert_eq!(rt.state.esc_layer(), EscLayer::Query);
    send(&mut rt, key(Key::Escape));
    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.visible);
    assert!(rt.find("card").is_none());
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.query.text, "");
    assert_eq!(rt.state.scope, Scope::All);
    assert_eq!(rt.state.selected, 0);
    assert!(host.is_visible());
    assert_eq!(rt.state.esc_layer(), EscLayer::Hide);
}

#[test]
fn show_refreshes_window_list_and_connects_focus_restore() {
    let (mut rt, host) = runtime();
    rt.update(|s, tx| s.hide(tx));
    rt.frame(1.0 / 60.0);
    host.set_windows(vec![WindowEntry {
        hwnd: 0x77,
        title: "Live Window - Editor".into(),
        app: "Editor".into(),
        pid: 77,
        minimized: false,
        icon_key: None,
    }]);
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.window_count, 1);
    rt.update(|s, _| s.scope = Scope::Windows);
    rt.state.recompute(true);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "Live Window - Editor");
    assert_eq!(rt.state.clipboard_count, 7);
}

// ---- Phase A: generators, timers, system extras ----------------------------------------------

#[test]
fn generator_results_regenerate_from_action_panel() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "uuid");
    assert_eq!(rt.state.results[0].kind, RowKind::Calculator);
    let first = rt.state.results[0].title.clone();
    assert_eq!(first.len(), 36);
    assert!(rt.state.results[0].eval.as_ref().unwrap().can_regenerate());

    send(&mut rt, key(Key::Right));
    assert!(rt.state.panel_open);
    assert!(rt.state.panel_actions.contains(&PanelAction::Regenerate));
    paste(&mut rt, "regen");
    assert_eq!(rt.state.panel_actions, vec![PanelAction::Regenerate]);
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.panel_open);
    let second = rt.state.results[0].title.clone();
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
    assert_eq!(rt.state.results[0].kind, RowKind::Timer);
    assert_eq!(rt.state.results[0].title, "Start timer - 15:00");
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(rt.state.timers.timers.len(), 1);
    assert_eq!(rt.state.timers.timers[0].remaining_secs, 900);
    assert_eq!(rt.state.timers.timers[0].label, "tea");
    let huds = host.huds();
    assert!(
        huds.iter()
            .any(|(title, body)| title == "Timer started" && body.contains("tea"))
    );
    let raw = std::fs::read(&timers_path).unwrap();
    assert!(crate::secure_store::is_encrypted(&raw));

    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].kind, RowKind::Timer);
    assert_eq!(rt.state.results[0].title, "15:00");
    assert!(rt.state.results[0].subtitle.contains("tea"));
    assert!(rt.state.results[0].subtitle.contains("running"));

    // Enter pauses, Enter again resumes.
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.timers.timers[0].running);
    assert_eq!(rt.state.results[0].enter_hint(), "Resume");
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.timers.timers[0].running);

    rt.update(|s, tx| s.advance_timers(10, tx));
    assert_eq!(rt.state.timers.timers[0].remaining_secs, 890);
    assert_eq!(rt.state.results[0].title, "14:50");

    // Panel controls reset and cancel.
    send(&mut rt, key(Key::Right));
    assert!(rt.state.panel_actions.contains(&PanelAction::TimerReset));
    assert!(rt.state.panel_actions.contains(&PanelAction::TimerCancel));
    assert!(
        rt.state
            .panel_actions
            .contains(&PanelAction::TimerCopyLabel)
    );
    paste(&mut rt, "reset");
    assert_eq!(rt.state.panel_actions, vec![PanelAction::TimerReset]);
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.timers.timers[0].remaining_secs, 900);
    assert!(!rt.state.timers.timers[0].running);

    // Resume and complete: notification fires and the timer leaves the list.
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.timers.timers[0].running);
    rt.update(|s, tx| s.advance_timers(900, tx));
    assert!(rt.state.timers.timers.is_empty());
    let notes = host.notifications();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].0, "Timer complete");
    assert!(notes[0].1.contains("tea"));

    // Pomodoro and stopwatch queries build start rows.
    rt.state.set_query_text("pomodoro 50/10");
    assert_eq!(rt.state.results[0].kind, RowKind::Timer);
    assert!(rt.state.results[0].title.contains("50:00 / 10:00"));
    rt.state.set_query_text("stopwatch");
    assert_eq!(rt.state.results[0].title, "Start stopwatch");
}

#[test]
fn system_extras_confirm_and_execute_through_fake_host() {
    // Hibernate asks for confirmation before calling the host.
    let (mut rt, host) = runtime();
    paste(&mut rt, "hibernate");
    assert_eq!(rt.state.results[0].title, "Hibernate");
    send(&mut rt, key(Key::Enter));
    assert!(matches!(
        rt.state.modal,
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
    assert_eq!(rt.state.results[0].title, "Sign Out");
    send(&mut rt, key(Key::Enter));
    assert!(matches!(
        rt.state.modal,
        Modal::ConfirmSystem(crate::model::SystemAction::SignOut)
    ));
    send(&mut rt, key(Key::Escape));
    assert!(host.system_actions().is_empty());

    // Keep Awake toggles immediately without a confirmation dialogue.
    let (mut rt, host) = runtime();
    paste(&mut rt, "caffeine");
    assert!(rt.state.results[0].title.contains("Keep Awake"));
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
    assert_eq!(rt.state.results[0].kind, RowKind::Calculator);
    assert!(rt.state.results[0].title.contains("192.168.1.0/24"));
    assert!(rt.state.results[0].title.contains("254"));

    rt.state.set_query_text("hash sha256 hello");
    assert_eq!(rt.state.results[0].kind, RowKind::Calculator);
    assert_eq!(
        rt.state.results[0].title,
        "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
    );

    rt.update(|s, tx| s.apply_query_prefix("public ip", tx));
    // Live loading placeholder appears until the worker resolves.
    assert!(rt.state.results[0].eval.as_ref().unwrap().is_loading());
    rt.update(|s, _| {
        let result =
            crate::eval::live::public_ip::parse_response("public ip", r#"{"ip":"203.0.113.7"}"#)
                .unwrap();
        s.live_eval = Some(result);
        s.live_eval_intent = Some(crate::eval::live::LiveIntent::PublicIp);
        s.invalidate_snapshot();
        s.set_query_text("public ip");
    });
    assert_eq!(rt.state.results[0].title, "203.0.113.7");
}

#[test]
fn gen_catalog_lists_all_generators_and_fills_queries() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "gen");
    assert_eq!(rt.state.results.len(), 13);
    assert!(
        rt.state
            .results
            .iter()
            .all(|r| r.kind == RowKind::Generator)
    );
    assert!(
        rt.state
            .results
            .iter()
            .all(|r| r.section == crate::model::Section::Generators)
    );
    let titles: Vec<&str> = rt.state.results.iter().map(|r| r.title.as_str()).collect();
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
    assert_eq!(rt.state.results[rt.state.selected].title, "Password");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.query.text, "password ");
    paste(&mut rt, "24");
    assert_eq!(rt.state.query.text, "password 24");
    assert_eq!(rt.state.results[0].kind, RowKind::Calculator);
    assert_eq!(rt.state.results[0].title.chars().count(), 24);

    // Filtering after `gen` narrows the catalogue.
    rt.state.set_query_text("gen cron");
    assert_eq!(rt.state.results.len(), 1);
    assert_eq!(rt.state.results[0].title, "Cron preview");
    assert_eq!(
        rt.state.results[0].action,
        crate::model::Action::CompleteQuery {
            query: "cron ".to_owned()
        }
    );
}

#[test]
fn randomness_generators_and_url_inspector_work_through_search() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "dice 2d6");
    assert_eq!(rt.state.results[0].kind, RowKind::Calculator);
    let total: usize = rt.state.results[0].title.parse().unwrap();
    assert!((2..=12).contains(&total));

    rt.state.set_query_text("coin flip");
    assert_eq!(rt.state.results[0].kind, RowKind::Calculator);
    assert!(matches!(
        rt.state.results[0].title.as_str(),
        "Heads" | "Tails"
    ));

    rt.state.set_query_text("passphrase 5");
    assert_eq!(rt.state.results[0].kind, RowKind::Calculator);
    assert_eq!(rt.state.results[0].title.split('-').count(), 5);

    rt.state.set_query_text("random 1-1");
    assert_eq!(rt.state.results[0].title, "1");

    rt.state.set_query_text("pick tea coffee water");
    assert!(["tea", "coffee", "water"].contains(&rt.state.results[0].title.as_str()));

    rt.state
        .set_query_text("inspect https://example.com/path?q=hello+world");
    assert_eq!(rt.state.results[0].kind, RowKind::Calculator);
    assert_eq!(rt.state.results[0].title, "q = hello world");
    assert_eq!(
        rt.state.results[0].subtitle,
        "URL · https · example.com/path"
    );
}

#[test]
fn url_action_panel_inspects_typed_urls_and_date_extras_evaluate() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "https://example.com/path?q=hello+world");
    assert_eq!(rt.state.results[0].kind, RowKind::Url);
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    let actions = rt.state.panel_actions.clone();
    assert!(actions.contains(&PanelAction::InspectUrl));
    let index = actions
        .iter()
        .position(|action| *action == PanelAction::InspectUrl)
        .unwrap();
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.panel_open);
    assert_eq!(
        rt.state.query.text,
        "inspect https://example.com/path?q=hello+world"
    );
    assert_eq!(rt.state.results[0].kind, RowKind::Calculator);
    assert_eq!(rt.state.results[0].title, "q = hello world");

    rt.state.set_query_text("age 1990-05-01");
    assert_eq!(rt.state.results[0].kind, RowKind::Calculator);
    assert!(rt.state.results[0].title.contains("years"));

    rt.state.set_query_text("days since 2020-01-01");
    assert_eq!(rt.state.results[0].kind, RowKind::Calculator);
    assert!(rt.state.results[0].title.ends_with("days"));

    rt.state
        .set_query_text("workdays between 2026-01-01 and 2026-01-31");
    assert_eq!(rt.state.results[0].kind, RowKind::Calculator);
    assert_eq!(rt.state.results[0].title, "22 workdays");
}

#[test]
fn commands_are_discoverable_and_rank_above_clipboard() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.local.pinned = vec!["clip-demo-2".into()];
        s.clipboard.set_pinned(&s.local.pinned);
        s.invalidate_snapshot();
    });
    paste(&mut rt, "my");
    let ip_index = rt
        .state
        .results
        .iter()
        .position(|r| r.id == "builtin:public-ip")
        .expect("typing my should surface the My IP command");
    assert_eq!(rt.state.results[ip_index].title, "My IP");
    assert_eq!(
        rt.state.results[ip_index].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::PublicIp)
    );
    let clip_index = rt
        .state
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
    assert_eq!(rt.state.query.text, "my ip");
    assert!(
        rt.state.results[0]
            .eval
            .as_ref()
            .is_some_and(|e| e.is_loading())
    );
    rt.update(|s, _| {
        s.live_eval = Some(
            crate::eval::live::public_ip::parse_response("my ip", r#"{"ip":"203.0.113.7"}"#)
                .unwrap(),
        );
        s.invalidate_snapshot();
        s.set_query_text("my ip");
    });
    assert_eq!(rt.state.results[0].title, "203.0.113.7");
    assert!(
        rt.state.results.iter().all(|r| r.id != "builtin:public-ip"),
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
            rt.state.results.iter().any(|r| r.title == title),
            "missing command {title} for query {query}: {:?}",
            rt.state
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
        .results
        .iter()
        .position(|r| r.title == "Stopwatch")
        .unwrap();
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.timers.stopwatch.running);
    assert!(!rt.state.visible);
}

#[test]
fn alt_up_and_alt_down_flip_between_result_sections() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "my");
    assert_eq!(rt.state.results[rt.state.selected].title, "My IP");
    assert_eq!(
        rt.state.results[rt.state.selected].section,
        crate::model::Section::Actions
    );
    assert!(
        rt.find("footer-alt-section").is_some(),
        "footer should advertise Alt+Up/Down section navigation"
    );

    // Alt+Down moves Runecall Commands -> Search & Run -> Clipboard and wraps.
    send(&mut rt, with_mods(Key::Down, Mods::ALT));
    let row = &rt.state.results[rt.state.selected];
    assert_eq!(row.section, crate::model::Section::Fallbacks);
    assert!(matches!(row.action, crate::model::Action::SearchWeb { .. }));
    send(&mut rt, with_mods(Key::Down, Mods::ALT));
    assert_eq!(
        rt.state.results[rt.state.selected].section,
        crate::model::Section::Clipboard
    );
    send(&mut rt, with_mods(Key::Down, Mods::ALT));
    assert_eq!(rt.state.results[rt.state.selected].title, "My IP");
    assert_eq!(
        rt.state.results[rt.state.selected].section,
        crate::model::Section::Actions
    );

    // Alt+Up walks back and wraps from the first section to the last.
    send(&mut rt, with_mods(Key::Up, Mods::ALT));
    assert_eq!(
        rt.state.results[rt.state.selected].section,
        crate::model::Section::Clipboard
    );
    send(&mut rt, with_mods(Key::Up, Mods::ALT));
    assert_eq!(
        rt.state.results[rt.state.selected].section,
        crate::model::Section::Fallbacks
    );

    // From inside a section, the jump still targets the next section's first row.
    rt.state.set_query_text("my");
    let actions_end = rt
        .state
        .results
        .iter()
        .take_while(|r| r.section == crate::model::Section::Actions)
        .count();
    assert!(actions_end >= 2);
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.selected, 1);
    send(&mut rt, with_mods(Key::Down, Mods::ALT));
    assert_eq!(
        rt.state.results[rt.state.selected].section,
        crate::model::Section::Fallbacks
    );
    assert_eq!(rt.state.selected, actions_end);
}

// ---- Phase B: display brightness -------------------------------------------------------------

#[test]
fn brightness_queries_set_adjust_refresh_and_use_panel_controls() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "brightness");
    assert_eq!(rt.state.results[0].kind, RowKind::Brightness);
    assert_eq!(rt.state.results[0].title, "Brightness 60%");
    assert_eq!(host.brightness_reads(), 1);
    assert!(rt.state.panel_actions.contains(&PanelAction::BrightnessUp));
    assert!(
        rt.state
            .panel_actions
            .contains(&PanelAction::BrightnessDown)
    );
    assert!(rt.state.panel_actions.contains(&PanelAction::BrightnessMax));
    assert!(
        rt.state
            .panel_actions
            .contains(&PanelAction::BrightnessHalf)
    );

    // Action Panel: increase by 10%.
    send(&mut rt, key(Key::Right));
    assert!(rt.state.panel_open);
    paste(&mut rt, "up");
    assert_eq!(rt.state.panel_actions, vec![PanelAction::BrightnessUp]);
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.panel_open);
    assert_eq!(host.brightness_sets(), vec![70]);
    assert_eq!(rt.state.results[0].title, "Brightness 70%");
    assert_eq!(
        rt.state.notice.as_ref().map(|notice| notice.text.as_str()),
        Some("Brightness set to 70%")
    );

    // Explicit set query applies on Enter and updates the row in place.
    rt.update(|s, _| s.set_query_text("brightness 42"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "Set brightness to 42%");
    assert_eq!(rt.state.results[0].subtitle, "Current 70%");
    assert_eq!(rt.state.results[0].enter_hint(), "Set");
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.brightness_sets(), vec![70, 42]);
    assert_eq!(rt.state.results[0].subtitle, "Already at 42%");
    // Initial query read + re-read before the relative Action Panel adjustment.
    assert_eq!(host.brightness_reads(), 2);

    // Relative query previews the target and applies the step.
    rt.update(|s, _| s.set_query_text("brightness down 10%"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "Brightness down 10%");
    assert_eq!(rt.state.results[0].subtitle, "Current 42% -> 32%");
    assert_eq!(rt.state.results[0].enter_hint(), "Apply");
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.brightness_sets(), vec![70, 42, 32]);
    assert_eq!(rt.state.results[0].subtitle, "Current 32% -> 22%");

    // Enter on the status row refreshes the cached level from the host.
    rt.update(|s, _| s.set_query_text("brightness"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "Brightness 32%");
    send(&mut rt, key(Key::Enter));
    // Initial, panel adjust, relative adjust, and explicit status refresh.
    assert_eq!(host.brightness_reads(), 4);
    assert_eq!(rt.state.results[0].title, "Brightness 32%");

    // Max panel action sets 100% and clamps relative previews.
    rt.update(|s, _| s.set_query_text("brightness up"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].subtitle, "Current 32% -> 42%");
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "100");
    assert_eq!(rt.state.panel_actions, vec![PanelAction::BrightnessMax]);
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.brightness_sets().last().copied(), Some(100));
    assert_eq!(rt.state.results[0].subtitle, "Current 100% -> 100%");

    // Invalid queries show a helpful hint row.
    rt.update(|s, _| s.set_query_text("brightness high"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].kind, RowKind::Brightness);
    assert_eq!(rt.state.results[0].title, "Brightness");
    assert_eq!(rt.state.results[0].enter_hint(), "Fill");
}

#[test]
fn brightness_partial_query_ranks_above_clipboard_and_completes() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.local.pinned = vec!["clip-demo-2".into()];
        s.clipboard.set_pinned(&s.local.pinned);
        s.invalidate_snapshot();
    });
    paste(&mut rt, "bright");
    let index = rt
        .state
        .results
        .iter()
        .position(|r| r.title == "Brightness")
        .expect("typing bright should surface the Brightness command");
    assert_eq!(
        rt.state.results[index].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::Brightness)
    );
    let clip_index = rt
        .state
        .results
        .iter()
        .position(|r| r.kind == RowKind::Clipboard)
        .expect("clipboard matches should still be present");
    assert!(
        index < clip_index,
        "closest command must appear above clipboard results, including pinned clips"
    );

    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.query.text, "brightness");
    assert_eq!(rt.state.results[0].title, "Brightness 60%");
}

#[test]
fn brightness_unsupported_display_shows_message_and_opens_display_settings() {
    let host = FakeHost::with_windows(fixtures::demo_windows());
    host.set_brightness_error(Some("Brightness control is not supported on this display."));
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
    rt.update(|s, _| s.set_query_text("brightness 50"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].kind, RowKind::Brightness);
    assert_eq!(rt.state.results[0].title, "Brightness unavailable");
    assert!(
        rt.state.results[0]
            .subtitle
            .contains("Not supported on this display")
    );
    assert_eq!(rt.state.results[0].enter_hint(), "Open");
    assert!(
        !rt.state.panel_actions.contains(&PanelAction::BrightnessUp),
        "brightness controls should not be offered on unsupported displays"
    );
    assert_eq!(rt.state.panel_actions, vec![PanelAction::Primary]);
    assert!(host.brightness_sets().is_empty());

    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(
        host.system_actions(),
        vec![crate::model::SystemAction::DisplaySettings]
    );
}

// ---- Phase B: audio devices and volume -------------------------------------------------------

#[test]
fn audio_queries_switch_devices_control_volume_and_mute() {
    use crate::audio::{AudioAction, AudioFlow};
    let (mut rt, host) = runtime();
    paste(&mut rt, "volume");
    assert_eq!(rt.state.results[0].kind, RowKind::Audio);
    assert_eq!(rt.state.results[0].title, "Volume 60%");
    assert!(
        rt.state.results[0]
            .subtitle
            .contains("Speakers (Realtek Audio)")
    );
    assert_eq!(host.audio_reads(), 1);
    for action in [
        PanelAction::VolumeUp,
        PanelAction::VolumeDown,
        PanelAction::VolumeMute,
        PanelAction::VolumeMax,
        PanelAction::VolumeHalf,
        PanelAction::AudioOutputs,
        PanelAction::AudioInputs,
    ] {
        assert!(
            rt.state.panel_actions.contains(&action),
            "missing panel action {action:?}"
        );
    }

    // Action Panel: increase volume by 10%.
    send(&mut rt, key(Key::Right));
    assert!(rt.state.panel_open);
    paste(&mut rt, "up");
    assert_eq!(rt.state.panel_actions, vec![PanelAction::VolumeUp]);
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.panel_open);
    assert_eq!(host.audio_volume_sets(), vec![70]);
    assert_eq!(rt.state.results[0].title, "Volume 70%");
    assert_eq!(
        rt.state.notice.as_ref().map(|notice| notice.text.as_str()),
        Some("Volume set to 70%")
    );

    // Explicit set query applies on Enter and updates the row in place.
    rt.update(|s, _| s.set_query_text("volume 35"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "Set volume to 35%");
    assert_eq!(rt.state.results[0].subtitle, "Current 70%");
    assert_eq!(rt.state.results[0].enter_hint(), "Set");
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.audio_volume_sets(), vec![70, 35]);
    assert_eq!(rt.state.results[0].subtitle, "Already at 35%");
    // Initial query read + re-read before the relative Action Panel adjustment.
    assert_eq!(host.audio_reads(), 2);

    // Relative query previews the target and applies the step.
    rt.update(|s, _| s.set_query_text("volume down 10%"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "Volume down 10%");
    assert_eq!(rt.state.results[0].subtitle, "Current 35% -> 25%");
    assert_eq!(rt.state.results[0].enter_hint(), "Apply");
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.audio_volume_sets(), vec![70, 35, 25]);
    assert_eq!(rt.state.results[0].subtitle, "Current 25% -> 15%");

    // Mute from the Action Panel; the label flips to Unmute.
    rt.update(|s, _| s.set_query_text("volume"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "Volume 25%");
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "mute");
    assert_eq!(rt.state.panel_actions, vec![PanelAction::VolumeMute]);
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.audio_mute_sets(), vec![true]);
    assert_eq!(rt.state.results[0].title, "Volume 25% - Muted");
    assert_eq!(
        rt.state.notice.as_ref().map(|notice| notice.text.as_str()),
        Some("Volume muted")
    );
    assert_eq!(rt.state.panel_label(PanelAction::VolumeMute), "Unmute");

    // Explicit unmute query applies and updates its target preview.
    rt.update(|s, _| s.set_query_text("volume unmute"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "Unmute volume");
    assert_eq!(rt.state.results[0].subtitle, "Currently muted at 25%");
    assert_eq!(rt.state.results[0].enter_hint(), "Unmute");
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.audio_mute_sets(), vec![true, false]);
    assert_eq!(rt.state.results[0].subtitle, "Already on at 25%");
    assert_eq!(
        rt.state.notice.as_ref().map(|notice| notice.text.as_str()),
        Some("Volume unmuted")
    );

    // Output devices list marks the default and switches on Enter.
    rt.update(|s, _| s.set_query_text("output devices"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results.len(), 2);
    assert_eq!(rt.state.results[0].title, "Speakers (Realtek Audio)");
    assert_eq!(rt.state.results[0].subtitle, "Current default output");
    assert_eq!(rt.state.results[1].title, "Headphones");
    assert_eq!(rt.state.results[1].subtitle, "Output device");
    assert_eq!(rt.state.results[1].enter_hint(), "Set as Default");
    assert!(matches!(
        rt.state.results[1].action,
        crate::model::Action::Audio(AudioAction::SwitchDevice {
            flow: AudioFlow::Output,
            ..
        })
    ));
    let headphones = rt
        .state
        .results
        .iter()
        .position(|row| row.title == "Headphones")
        .unwrap();
    for _ in 0..headphones {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        host.audio_default_calls(),
        vec![(AudioFlow::Output, "out:headphones".to_owned())]
    );
    assert_eq!(
        rt.state.notice.as_ref().map(|notice| notice.text.as_str()),
        Some("Output set to Headphones")
    );
    let state = match &rt.state.audio {
        crate::audio::AudioState::Ready(info) => info.clone(),
        other => panic!("expected ready audio state, got {other:?}"),
    };
    assert!(
        state
            .outputs
            .iter()
            .find(|device| device.id == "out:headphones")
            .unwrap()
            .is_default
    );
    assert!(
        !state
            .outputs
            .iter()
            .find(|device| device.id == "out:speakers")
            .unwrap()
            .is_default
    );

    // Input devices switch the default capture endpoint too.
    rt.update(|s, _| s.set_query_text("input devices"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results.len(), 2);
    assert_eq!(
        rt.state.results[0].title,
        "Microphone Array (Realtek Audio)"
    );
    assert_eq!(rt.state.results[0].subtitle, "Current default input");
    let line_in = rt
        .state
        .results
        .iter()
        .position(|row| row.title == "Line In")
        .unwrap();
    for _ in 0..line_in {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        host.audio_default_calls(),
        vec![
            (AudioFlow::Output, "out:headphones".to_owned()),
            (AudioFlow::Input, "in:line".to_owned()),
        ]
    );
    assert_eq!(
        rt.state.notice.as_ref().map(|notice| notice.text.as_str()),
        Some("Input set to Line In")
    );

    // Action Panel jumps from volume controls to the endpoint lists.
    rt.update(|s, _| s.set_query_text("volume"));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "output");
    assert_eq!(rt.state.panel_actions, vec![PanelAction::AudioOutputs]);
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.query.text, "output devices");
    assert_eq!(rt.state.results.len(), 2);
    assert_eq!(rt.state.results[0].title, "Speakers (Realtek Audio)");
}

#[test]
fn audio_partial_queries_discover_commands_above_clipboard() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.local.pinned = vec!["clip-demo-2".into()];
        s.clipboard.set_pinned(&s.local.pinned);
        s.invalidate_snapshot();
    });
    paste(&mut rt, "volu");
    let index = rt
        .state
        .results
        .iter()
        .position(|row| row.title == "Volume")
        .expect("typing volu should surface the Volume command");
    assert_eq!(
        rt.state.results[index].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::Volume)
    );
    let clip_index = rt
        .state
        .results
        .iter()
        .position(|row| row.kind == RowKind::Clipboard)
        .expect("clipboard matches should still be present");
    assert!(
        index < clip_index,
        "closest command must appear above clipboard results, including pinned clips"
    );
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.query.text, "volume");
    assert_eq!(rt.state.results[0].title, "Volume 60%");

    rt.update(|s, _| s.set_query_text("outp"));
    rt.frame(1.0 / 60.0);
    let index = rt
        .state
        .results
        .iter()
        .position(|row| row.title == "Output Devices")
        .expect("typing outp should surface Output Devices");
    assert_eq!(
        rt.state.results[index].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::AudioOutputs)
    );
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.query.text, "output devices");
    assert_eq!(rt.state.results[0].title, "Speakers (Realtek Audio)");

    rt.update(|s, _| s.set_query_text("inpu"));
    rt.frame(1.0 / 60.0);
    let index = rt
        .state
        .results
        .iter()
        .position(|row| row.title == "Input Devices")
        .expect("typing inpu should surface Input Devices");
    assert_eq!(
        rt.state.results[index].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::AudioInputs)
    );
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.query.text, "input devices");
    assert_eq!(
        rt.state.results[0].title,
        "Microphone Array (Realtek Audio)"
    );
}

#[test]
fn audio_unavailable_shows_message_and_opens_sound_settings() {
    let host = FakeHost::with_windows(fixtures::demo_windows());
    host.set_audio_error(Some("Could not access Windows audio devices: COM error"));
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
    rt.update(|s, _| s.set_query_text("volume"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].kind, RowKind::Audio);
    assert_eq!(rt.state.results[0].title, "Volume unavailable");
    assert_eq!(rt.state.results[0].enter_hint(), "Open");
    assert_eq!(rt.state.panel_actions, vec![PanelAction::Primary]);
    assert!(host.audio_volume_sets().is_empty());
    assert!(host.audio_mute_sets().is_empty());

    rt.update(|s, _| s.set_query_text("output devices"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].kind, RowKind::Audio);
    assert_eq!(rt.state.results[0].title, "Audio devices unavailable");
    assert!(
        rt.state.results[0]
            .subtitle
            .contains("Could not access Windows audio devices")
    );
    assert!(
        rt.state.results[0]
            .subtitle
            .contains("Enter opens Sound Settings")
    );
    assert_eq!(host.audio_reads(), 1);

    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(
        host.system_actions(),
        vec![crate::model::SystemAction::SoundSettings]
    );
}

// ---- Phase B: SMTC media controls ------------------------------------------------------------

#[test]
fn media_now_playing_and_transport_controls_update_live() {
    use crate::media::{MediaAction, MediaInfo, MediaPlayback, MediaState};
    let (mut rt, host) = runtime();
    paste(&mut rt, "now playing");
    assert_eq!(rt.state.results[0].kind, RowKind::Media);
    assert_eq!(rt.state.results[0].title, "Midnight City");
    assert_eq!(
        rt.state.results[0].subtitle,
        "Playing - M83 - Hurry Up, We're Dreaming - Spotify"
    );
    assert!(matches!(
        rt.state.results[0].action,
        crate::model::Action::Media(MediaAction::TogglePlayPause)
    ));
    assert_eq!(rt.state.results[0].enter_hint(), "Play/Pause");
    assert_eq!(host.media_reads(), 1);
    for action in [
        PanelAction::MediaNext,
        PanelAction::MediaPrevious,
        PanelAction::MediaCopyInfo,
    ] {
        assert!(
            rt.state.panel_actions.contains(&action),
            "missing panel action {action:?}"
        );
    }
    assert_eq!(rt.state.panel_actions[0], PanelAction::Primary);
    assert_eq!(rt.state.panel_label(PanelAction::Primary), "Play/Pause");
    assert_eq!(rt.state.panel_label(PanelAction::MediaToggle), "Pause");

    // Action Panel Play/Pause (the primary media action) updates state and row live.
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "pause");
    assert_eq!(rt.state.panel_actions, vec![PanelAction::Primary]);
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.panel_open);
    assert_eq!(host.media_commands(), vec![MediaAction::TogglePlayPause]);
    assert!(rt.state.results[0].subtitle.starts_with("Paused - M83"));
    assert_eq!(
        rt.state.notice.as_ref().map(|notice| notice.text.as_str()),
        Some("Paused")
    );
    assert_eq!(rt.state.panel_label(PanelAction::MediaToggle), "Play");

    // Next Track from the Action Panel records the command and notice.
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "next");
    assert_eq!(rt.state.panel_actions, vec![PanelAction::MediaNext]);
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        host.media_commands(),
        vec![MediaAction::TogglePlayPause, MediaAction::Next]
    );
    assert_eq!(
        rt.state.notice.as_ref().map(|notice| notice.text.as_str()),
        Some("Next track")
    );

    // Exact transport queries update state in place.
    rt.update(|s, _| s.set_query_text("media play"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "Play");
    assert_eq!(rt.state.results[0].subtitle, "Midnight City - M83 (Paused)");
    assert_eq!(rt.state.results[0].enter_hint(), "Play");
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        host.media_commands().last().copied(),
        Some(MediaAction::Play)
    );
    assert!(rt.state.results[0].subtitle.ends_with("(Playing)"));
    assert_eq!(
        rt.state.notice.as_ref().map(|notice| notice.text.as_str()),
        Some("Playing")
    );

    rt.update(|s, _| s.set_query_text("media pause"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "Pause");
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        host.media_commands().last().copied(),
        Some(MediaAction::Pause)
    );
    assert_eq!(
        rt.state.notice.as_ref().map(|notice| notice.text.as_str()),
        Some("Paused")
    );

    rt.update(|s, _| s.set_query_text("media previous"));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        host.media_commands().last().copied(),
        Some(MediaAction::Previous)
    );
    assert_eq!(
        rt.state.notice.as_ref().map(|notice| notice.text.as_str()),
        Some("Previous track")
    );

    // Worker-pushed snapshots and command completions update the row live.
    rt.update(|s, _| s.set_query_text("now playing"));
    rt.frame(1.0 / 60.0);
    let next = MediaState::Ready(MediaInfo {
        title: "Outro".into(),
        artist: "M83".into(),
        album: "Hurry Up, We're Dreaming".into(),
        app: "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".into(),
        playback: MediaPlayback::Playing,
    });
    rt.update(|s, tx| s.finish_media_snapshot(next.clone(), tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "Outro");
    assert_eq!(
        rt.state.results[0].subtitle,
        "Playing - M83 - Hurry Up, We're Dreaming - Spotify"
    );
    rt.update(|s, tx| s.finish_media_command(MediaAction::Next, Ok(()), next.clone(), tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.notice.as_ref().map(|notice| notice.text.as_str()),
        Some("Next track")
    );
    rt.update(|s, tx| {
        s.finish_media_command(
            MediaAction::Next,
            Err("Next track is not supported by the active media app".into()),
            next.clone(),
            tx,
        )
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.notice.as_ref().map(|notice| notice.text.as_str()),
        Some("Next track is not supported by the active media app")
    );

    // Copy Track Info copies "Title - Artist" and shows the HUD toast.
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "copy");
    assert_eq!(rt.state.panel_actions, vec![PanelAction::MediaCopyInfo]);
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(
        host.copied().last().map(String::as_str),
        Some("Outro - M83")
    );
    assert!(
        host.huds()
            .iter()
            .any(|(title, _)| title == "Copied track info")
    );
}

#[test]
fn media_partial_queries_discover_commands_above_clipboard() {
    use crate::media::MediaAction;
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.local.pinned = vec!["clip-demo-2".into()];
        s.clipboard.set_pinned(&s.local.pinned);
        s.invalidate_snapshot();
    });
    paste(&mut rt, "now p");
    let index = rt
        .state
        .results
        .iter()
        .position(|row| row.title == "Now Playing")
        .expect("typing now p should surface Now Playing");
    assert_eq!(
        rt.state.results[index].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::NowPlaying)
    );
    let clip_index = rt
        .state
        .results
        .iter()
        .position(|row| row.kind == RowKind::Clipboard)
        .expect("clipboard matches should still be present");
    assert!(
        index < clip_index,
        "closest command must appear above clipboard results, including pinned clips"
    );
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.query.text, "now playing");
    assert_eq!(rt.state.results[0].title, "Midnight City");

    rt.update(|s, _| s.set_query_text("nex"));
    rt.frame(1.0 / 60.0);
    let index = rt
        .state
        .results
        .iter()
        .position(|row| row.title == "Next Track")
        .expect("typing nex should surface Next Track");
    assert_eq!(
        rt.state.results[index].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::MediaNext)
    );
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        host.media_commands().last().copied(),
        Some(MediaAction::Next)
    );

    rt.update(|s, _| s.set_query_text("previ"));
    rt.frame(1.0 / 60.0);
    let index = rt
        .state
        .results
        .iter()
        .position(|row| row.title == "Previous Track")
        .expect("typing previ should surface Previous Track");
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        host.media_commands().last().copied(),
        Some(MediaAction::Previous)
    );

    rt.update(|s, _| s.set_query_text("play/p"));
    rt.frame(1.0 / 60.0);
    let index = rt
        .state
        .results
        .iter()
        .position(|row| row.title == "Play/Pause")
        .expect("typing play/p should surface Play/Pause");
    assert_eq!(
        rt.state.results[index].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::MediaPlayPause)
    );
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        host.media_commands().last().copied(),
        Some(MediaAction::TogglePlayPause)
    );
    assert_eq!(
        rt.state.notice.as_ref().map(|notice| notice.text.as_str()),
        Some("Paused")
    );
}

#[test]
fn media_no_session_and_unavailable_states() {
    // No active session.
    let (mut rt, host) = runtime();
    host.set_media_info(None);
    rt.update(|s, _| s.set_query_text("now playing"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].kind, RowKind::Media);
    assert_eq!(rt.state.results[0].title, "Nothing playing");
    assert!(rt.state.results[0].subtitle.contains("Start playback"));
    assert_eq!(rt.state.results[0].enter_hint(), "Refresh");
    assert_eq!(rt.state.panel_actions, vec![PanelAction::Primary]);
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.visible);
    assert!(rt.state.notice.is_none());

    // SMTC unavailable.
    let (mut rt, host) = runtime();
    host.set_media_error(Some("Media controls are unavailable: access denied"));
    rt.update(|s, _| s.set_query_text("now playing"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].kind, RowKind::Media);
    assert_eq!(rt.state.results[0].title, "Media controls unavailable");
    assert!(
        rt.state.results[0]
            .subtitle
            .contains("Media controls are unavailable: access denied")
    );
    assert!(rt.state.results[0].subtitle.contains("Enter retries"));
    assert_eq!(rt.state.results[0].enter_hint(), "Refresh");
    assert_eq!(rt.state.panel_actions, vec![PanelAction::Primary]);
    let reads_before = host.media_reads();
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.visible);
    assert_eq!(host.media_reads(), reads_before + 1);
    assert!(
        rt.state
            .notice
            .as_ref()
            .is_some_and(|notice| notice.text.contains("access denied"))
    );
}

// ---- Phase B: full-screen OCR -----------------------------------------------------------------

#[test]
fn screen_ocr_queries_capture_and_show_copyable_text() {
    use crate::screen_ocr::ScreenOcrOutcome;
    let (mut rt, host) = runtime();
    paste(&mut rt, "ocr");
    assert_eq!(rt.state.results[0].title, "Text from Screen");
    assert_eq!(
        rt.state.results[0].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::ScreenOcr)
    );
    assert_eq!(rt.state.results[0].alias.as_deref(), Some("TXT"));
    assert_eq!(rt.state.results[0].enter_hint(), "Select");

    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(rt.state.screen_ocr, Some(ScreenOcrOutcome::Running));
    let generation = *host
        .screen_ocr_requests()
        .last()
        .expect("screen OCR request should be recorded");

    let text = "Quarterly report\nRevenue grew 18%";
    rt.update(|s, tx| {
        s.finish_screen_ocr(generation, Ok(Some(text.to_owned())), tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.subview, Some(SubView::ScreenOcr));
    assert_eq!(
        rt.state.screen_ocr,
        Some(ScreenOcrOutcome::Text(text.to_owned()))
    );
    assert!(rt.find("screen-ocr-view").is_some());
    assert!(rt.find("screen-ocr-text").is_some());
    assert!(rt.find("screen-ocr-copy").is_some());
    assert!(rt.find("screen-ocr-retry").is_some());
    assert_eq!(rt.state.esc_layer(), EscLayer::SubView);

    // Ctrl+Enter and the Copy Text button copy while keeping the view open.
    send(&mut rt, with_mods(Key::Enter, ctrl()));
    assert_eq!(host.copied().last().map(String::as_str), Some(text));
    assert!(rt.state.visible);
    assert_eq!(rt.state.subview, Some(SubView::ScreenOcr));
    assert_eq!(
        rt.state.notice.as_ref().map(|notice| notice.text.as_str()),
        Some("Copied screen text")
    );
    tap_key(&mut rt, "screen-ocr-copy");
    assert_eq!(host.copied().len(), 2);
    assert!(rt.state.visible);
    assert_eq!(rt.state.subview, Some(SubView::ScreenOcr));

    // Esc returns to the original query.
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.subview, None);
    assert!(rt.state.visible);
    assert_eq!(rt.state.query.text, "ocr");

    // Enter copies, closes Runecall, and shows the HUD confirmation.
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    let second_generation = *host
        .screen_ocr_requests()
        .last()
        .expect("second capture request should be recorded");
    rt.update(|s, tx| {
        s.finish_screen_ocr(second_generation, Ok(Some(text.to_owned())), tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.subview, Some(SubView::ScreenOcr));
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(rt.state.subview, None);
    assert_eq!(host.copied().len(), 3);
    assert_eq!(host.copied().last().map(String::as_str), Some(text));
    assert!(
        host.huds()
            .iter()
            .any(|(title, body)| title == "Copied screen text" && body.contains("Quarterly"))
    );
}

#[test]
fn screen_ocr_keywords_and_partial_discovery() {
    let (mut rt, host) = runtime();
    for query in [
        "ocr",
        "screen ocr",
        "capture screen text",
        "text from screen",
        "text in screen",
        "text on screen",
        "text in screenshot",
        "text from the screenshot",
        "copy text in screen",
        "copy the text in a screenshot",
        "grab text from screenshot",
        "extract text in screen",
        "read text on screen",
        "select text from screenshot",
        "screenshot text",
        "screenshot to text",
    ] {
        rt.update(|s, _| s.set_query_text(query));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.results[0].action,
            crate::model::Action::Builtin(crate::model::BuiltinAction::ScreenOcr),
            "query {query:?} should map to Text from Screen"
        );
        assert_eq!(rt.state.results[0].title, "Text from Screen");
    }

    // Natural-language partial queries also surface the command without exact pre-emption.
    for partial in ["screenshot", "text in scr", "copy text in scr", "grab text"] {
        rt.update(|s, _| s.set_query_text(partial));
        rt.frame(1.0 / 60.0);
        assert!(
            rt.state
                .results
                .iter()
                .any(|row| row.title == "Text from Screen"
                    && row.action
                        == crate::model::Action::Builtin(crate::model::BuiltinAction::ScreenOcr)),
            "partial query {partial:?} should surface Text from Screen"
        );
    }

    // Generic words stay fuzzy suggestions instead of taking over the result list.
    for broad in ["text", "extract text", "image to text"] {
        rt.update(|s, _| s.set_query_text(broad));
        rt.frame(1.0 / 60.0);
        assert!(
            !rt.state.results.iter().any(|row| {
                row.title == "Text from Screen" && row.section == crate::model::Section::Top
            }),
            "broad query {broad:?} should not be an exact Text from Screen trigger"
        );
    }

    rt.update(|s, _| {
        s.clipboard
            .replace_all(vec![crate::model::ClipEntry::from_text(
                "clip-screen".into(),
                "screen ocr helper".into(),
                1,
            )]);
        s.local.pinned = vec!["clip-screen".into()];
        s.clipboard.set_pinned(&s.local.pinned);
        s.invalidate_snapshot();
        s.set_query_text("screen o");
    });
    rt.frame(1.0 / 60.0);
    let index = rt
        .state
        .results
        .iter()
        .position(|row| row.title == "Text from Screen")
        .expect("partial query should surface Text from Screen");
    assert_eq!(
        rt.state.results[index].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::ScreenOcr)
    );
    let clip_index = rt
        .state
        .results
        .iter()
        .position(|row| row.kind == RowKind::Clipboard)
        .expect("clipboard matches should still be present");
    assert!(
        index < clip_index,
        "closest command must appear above clipboard results, including pinned clips"
    );
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(host.screen_ocr_requests().len(), 1);
}

#[test]
fn screen_ocr_handles_empty_error_retry_and_stale_generations() {
    use crate::screen_ocr::ScreenOcrOutcome;
    let (mut rt, host) = runtime();
    rt.update(|s, _| s.set_query_text("screen ocr"));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    let first_generation = host.screen_ocr_requests()[0];

    // Empty OCR result reopens with an empty state and no Copy button.
    rt.update(|s, tx| {
        s.finish_screen_ocr(first_generation, Ok(Some("  \n ".into())), tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.subview, Some(SubView::ScreenOcr));
    assert_eq!(rt.state.screen_ocr, Some(ScreenOcrOutcome::Empty));
    assert!(rt.find("screen-ocr-empty").is_some());
    assert!(rt.find("screen-ocr-copy").is_none());
    assert!(rt.find("screen-ocr-retry").is_some());

    // Retry hides the overlay and starts a fresh generation; stale results are ignored.
    tap_key(&mut rt, "screen-ocr-retry");
    assert!(!rt.state.visible);
    assert_eq!(rt.state.screen_ocr, Some(ScreenOcrOutcome::Running));
    assert_eq!(host.screen_ocr_requests().len(), 2);
    let second_generation = host.screen_ocr_requests()[1];
    assert!(second_generation > first_generation);
    rt.update(|s, tx| {
        s.finish_screen_ocr(first_generation, Ok(Some("Stale text".into())), tx);
    });
    assert!(!rt.state.visible);
    assert_eq!(rt.state.screen_ocr, Some(ScreenOcrOutcome::Running));

    // Errors reopen in the sub-view with the reason and a Retry button.
    rt.update(|s, tx| {
        s.finish_screen_ocr(
            second_generation,
            Err("Text recognition is unavailable: no language pack".into()),
            tx,
        );
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.subview, Some(SubView::ScreenOcr));
    assert!(matches!(
        &rt.state.screen_ocr,
        Some(ScreenOcrOutcome::Error(message)) if message.contains("no language pack")
    ));
    assert!(rt.find("screen-ocr-error").is_some());
    assert!(rt.find("screen-ocr-copy").is_none());
    assert!(rt.find("screen-ocr-retry").is_some());
    send(&mut rt, key(Key::Enter));
    assert!(host.copied().is_empty());

    // Immediate host startup failure reopens with the error state too.
    host.set_screen_ocr_error(Some("Text from Screen worker is unavailable"));
    tap_key(&mut rt, "screen-ocr-retry");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.subview, Some(SubView::ScreenOcr));
    assert!(matches!(
        &rt.state.screen_ocr,
        Some(ScreenOcrOutcome::Error(message)) if message.contains("worker is unavailable")
    ));
}

#[test]
fn screen_ocr_cancel_reopens_the_query_without_a_result_view() {
    use crate::app::ListEntry;
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.clipboard
            .replace_all(vec![crate::model::ClipEntry::from_text(
                "clip-screen".into(),
                "screen ocr helper".into(),
                1,
            )]);
        s.invalidate_snapshot();
        s.set_query_text("screen o");
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .entries
            .iter()
            .any(|entry| matches!(entry, ListEntry::Header { .. }))
    );
    let index = rt
        .state
        .results
        .iter()
        .position(|row| row.title == "Text from Screen")
        .expect("partial Text from Screen query should surface the command");
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(
        rt.state.screen_ocr,
        Some(crate::screen_ocr::ScreenOcrOutcome::Running)
    );
    let generation = host.screen_ocr_requests()[0];
    rt.update(|s, tx| s.finish_screen_ocr(generation, Ok(None), tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.subview, None);
    assert_eq!(rt.state.screen_ocr, None);
    assert_eq!(rt.state.query.text, "screen o");
    assert_eq!(rt.presented_focus_key(), Some("query"));
    assert!(
        rt.state
            .entries
            .iter()
            .any(|entry| matches!(entry, ListEntry::Header { .. }))
    );
    assert!(host.copied().is_empty());
    assert!(host.screen_ocr_requests().len() == 1);

    // Cancelling after Retry must also rebuild section headers for the restored query view.
    send(&mut rt, key(Key::Enter));
    let retry_generation = host.screen_ocr_requests()[1];
    rt.update(|s, tx| {
        s.finish_screen_ocr(retry_generation, Ok(Some("Captured text".into())), tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.subview, Some(SubView::ScreenOcr));
    tap_key(&mut rt, "screen-ocr-retry");
    assert!(!rt.state.visible);
    let cancel_generation = host.screen_ocr_requests()[2];
    rt.update(|s, tx| s.finish_screen_ocr(cancel_generation, Ok(None), tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.subview, None);
    assert_eq!(rt.state.query.text, "screen o");
    assert!(
        rt.state
            .entries
            .iter()
            .any(|entry| matches!(entry, ListEntry::Header { .. })),
        "Retry cancellation should rebuild grouped entries"
    );
}

// ---- Phase B: colour picker / eyedropper ------------------------------------------------------

#[test]
fn colour_picker_queries_pick_hex_and_open_colour_card() {
    let (mut rt, host) = runtime();
    for query in [
        "eyedropper",
        "pick a color",
        "pick a colour",
        "pick color",
        "pick colour",
        "color picker",
        "colour picker",
        "color pick",
        "colour pick",
    ] {
        rt.update(|s, _| s.set_query_text(query));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.results.len(),
            1,
            "query {query:?} should show one colour picker row"
        );
        assert_eq!(
            rt.state.results[0].title, "Pick Colour",
            "query {query:?} should map to Pick Colour"
        );
        assert!(
            rt.state.results[0].subtitle.contains("colour card"),
            "query {query:?} should use British spelling in the subtitle"
        );
        assert_eq!(
            rt.state.results[0].action,
            crate::model::Action::Builtin(crate::model::BuiltinAction::ColorPicker)
        );
        assert_eq!(rt.state.results[0].alias.as_deref(), Some("PICK"));
        assert_eq!(rt.state.results[0].enter_hint(), "Pick");
    }

    rt.update(|s, _| s.set_query_text("pick a color"));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(host.color_pick_requests().len(), 1);
    let generation = host.color_pick_requests()[0];
    rt.update(|s, tx| {
        s.finish_color_pick(generation, Ok(Some("#3a86ff".into())), tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.query.text, "#3a86ff");
    assert_eq!(rt.state.results[0].kind, RowKind::Calculator);
    let eval = rt.state.results[0]
        .eval
        .as_ref()
        .expect("picked colour should open the colour evaluation card");
    assert_eq!(eval.module, crate::eval::EvalModule::Color);
    assert!(matches!(
        &eval.visual,
        Some(crate::eval::VisualMetadata::ColorSwatch { hex, .. })
            if hex.eq_ignore_ascii_case("#3a86ff")
    ));
    assert!(rt.presented("list-0").is_some());
    assert_eq!(
        rt.state.notice.as_ref().map(|notice| notice.text.as_str()),
        Some("Picked #3a86ff")
    );

    // Partial query discovery ranks above a matching pinned clipboard entry.
    rt.update(|s, _| {
        s.clipboard
            .replace_all(vec![crate::model::ClipEntry::from_text(
                "clip-pick".into(),
                "eyedropper helper".into(),
                1,
            )]);
        s.local.pinned = vec!["clip-pick".into()];
        s.clipboard.set_pinned(&s.local.pinned);
        s.invalidate_snapshot();
        s.set_query_text("eyed");
    });
    rt.frame(1.0 / 60.0);
    let index = rt
        .state
        .results
        .iter()
        .position(|row| row.title == "Pick Colour")
        .expect("typing eyed should surface Pick Colour");
    assert_eq!(
        rt.state.results[index].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::ColorPicker)
    );
    let clip_index = rt
        .state
        .results
        .iter()
        .position(|row| row.kind == RowKind::Clipboard)
        .expect("clipboard matches should still be present");
    assert!(
        index < clip_index,
        "closest command must appear above clipboard results, including pinned clips"
    );
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(host.color_pick_requests().len(), 2);
}

#[test]
fn capture_cancel_reopen_restores_window_list() {
    let (mut rt, host) = runtime();
    let initial_windows = fixtures::demo_windows();
    assert_eq!(rt.state.window_count, initial_windows.len());
    rt.update(|s, _| s.set_query_text("eyedropper"));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert!(rt.state.windows.is_empty());
    let replacement = vec![initial_windows[0].clone()];
    host.set_windows(replacement.clone());
    let generation = host.color_pick_requests()[0];
    rt.update(|s, tx| {
        s.finish_color_pick(generation, Ok(None), tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.windows, replacement);
    assert_eq!(rt.state.window_count, replacement.len());
}

#[test]
fn failed_live_card_reopen_reschedules_live_eval() {
    use crate::eval::{EvalModule, EvaluationResult, ResultAction};
    let (mut rt, host) = runtime();
    host.set_launch_error(Some("no browser opener"));
    rt.update(|s, _| s.set_query_text("drive from paris to lyon"));
    rt.frame(1.0 / 60.0);
    rt.update(|s, _| {
        s.live_eval = Some(EvaluationResult::new(
            EvalModule::Travel,
            "drive from paris to lyon",
            "paris to lyon",
            "4h",
            "4h",
            None,
            vec![ResultAction::OpenExternal {
                url: "https://maps.example/dir".into(),
                label: "Open Route in Maps".into(),
            }],
        ));
        s.live_eval_intent = Some(crate::eval::live::LiveIntent::Travel {
            origin: "paris".into(),
            destination: "lyon".into(),
        });
        s.invalidate_snapshot();
        s.recompute(false);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.results[0].eval.is_some());
    rt.update(|s, tx| {
        s.open_panel(tx);
    });
    rt.frame(1.0 / 60.0);
    let index = rt
        .state
        .panel_actions
        .iter()
        .position(|action| *action == PanelAction::OpenExternal)
        .expect("OpenExternal action");
    rt.update(|s, _| s.panel_selected = index);
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.visible);
    assert!(
        rt.state
            .notice
            .as_ref()
            .is_some_and(|notice| notice.tone == NoticeTone::Error)
    );
    assert!(
        rt.state
            .live_eval
            .as_ref()
            .is_some_and(|result| result.is_loading()),
        "live eval should be re-armed after a failed reopen"
    );
    assert!(
        rt.state.results[0]
            .eval
            .as_ref()
            .is_some_and(|result| result.is_loading()),
        "results must be rebuilt from the re-armed live eval"
    );
}

#[test]
fn colour_picker_cancel_error_and_stale_generations() {
    let (mut rt, host) = runtime();
    rt.update(|s, _| s.set_query_text("eyedropper"));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    let first_generation = host.color_pick_requests()[0];
    assert!(!rt.state.visible);

    // Cancel reopens with the original query and no notice.
    rt.update(|s, tx| {
        s.finish_color_pick(first_generation, Ok(None), tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.query.text, "eyedropper");
    assert_eq!(rt.state.results[0].title, "Pick Colour");
    assert!(rt.state.notice.is_none());

    // A stale completion from an earlier pick is ignored.
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    let second_generation = host.color_pick_requests()[1];
    assert!(second_generation > first_generation);
    rt.update(|s, tx| {
        s.finish_color_pick(first_generation, Ok(Some("#000000".into())), tx);
    });
    assert!(!rt.state.visible);
    assert_eq!(rt.state.query.text, "eyedropper");
    rt.update(|s, tx| {
        s.finish_color_pick(
            second_generation,
            Err("Could not capture the desktop".into()),
            tx,
        );
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.query.text, "eyedropper");
    assert!(
        rt.state
            .notice
            .as_ref()
            .is_some_and(|notice| notice.text.contains("Could not capture the desktop"))
    );

    // Immediate worker startup failure reopens with an error notice.
    host.set_color_pick_error(Some("Colour picker worker is unavailable"));
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.query.text, "eyedropper");
    assert!(
        rt.state
            .notice
            .as_ref()
            .is_some_and(|notice| { notice.text.contains("Colour picker worker is unavailable") })
    );
}

#[test]
fn colour_palette_command_opens_grid_and_copies_hex() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "show colours");
    assert_eq!(rt.state.results.len(), 1);
    assert_eq!(rt.state.results[0].title, "All Colours");
    assert_eq!(
        rt.state.results[0].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::ColorPalette)
    );
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.subview, Some(SubView::ColorPalette));
    assert_eq!(rt.state.esc_layer(), EscLayer::SubView);
    for key in [
        "color-palette-view",
        "color-palette-count",
        "color-palette-aliceblue",
        "color-palette-purple",
        "color-palette-yellowgreen",
        "color-palette-rebeccapurple",
    ] {
        assert!(rt.find(key).is_some(), "missing palette element {key}");
    }
    assert_eq!(
        rt.state.results[0].title, "All Colours",
        "opening the palette keeps the previous query results underneath"
    );

    // Keyboard navigation: grid steps, paging, clamping, and scroll-to-selection.
    assert_eq!(rt.state.palette_selected, 0);
    send(&mut rt, key(Key::Right));
    assert_eq!(rt.state.palette_selected, 1);
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.palette_selected, 4);
    send(&mut rt, key(Key::Left));
    assert_eq!(rt.state.palette_selected, 3);
    send(&mut rt, key(Key::Up));
    assert_eq!(rt.state.palette_selected, 0);
    send(&mut rt, key(Key::PageDown));
    assert_eq!(rt.state.palette_selected, 18);
    send(&mut rt, key(Key::End));
    assert_eq!(rt.state.palette_selected, 147);
    settle(&mut rt);
    assert!(
        rt.state.palette_scroll_offset > 0.0,
        "End should scroll the last row into view"
    );
    send(&mut rt, key(Key::Home));
    assert_eq!(rt.state.palette_selected, 0);
    settle(&mut rt);
    send(&mut rt, key(Key::Left));
    assert_eq!(rt.state.palette_selected, 0);
    send(&mut rt, key(Key::Up));
    assert_eq!(rt.state.palette_selected, 0);

    // Static list: Escape returns to the command row with the query intact.
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.subview, None);
    assert_eq!(rt.state.query.text, "show colours");
    assert_eq!(rt.state.results[0].title, "All Colours");

    // Reopen and Enter on a selected swatch: copies hex, hides overlay, shows HUD.
    send(&mut rt, key(Key::Enter));
    send(&mut rt, key(Key::Right));
    send(&mut rt, key(Key::Right));
    assert_eq!(rt.state.palette_selected, 2);
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(host.copied(), vec!["#00FFFF".to_owned()]);
    assert!(
        host.huds()
            .iter()
            .any(|(title, body)| title == "Copied colour" && body.contains("#00FFFF"))
    );

    // Space copies the selected colour as well.
    let (mut rt, host) = runtime();
    paste(&mut rt, "all colours");
    send(&mut rt, key(Key::Enter));
    send(&mut rt, key(Key::Text(" ".into())));
    assert!(!rt.state.visible);
    assert_eq!(host.copied(), vec!["#F0F8FF".to_owned()]);

    // Clicking a visible swatch still copies hex, hides overlay, and shows HUD.
    let (mut rt, host) = runtime();
    paste(&mut rt, "show colours");
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    tap_key(&mut rt, "color-palette-aliceblue");
    assert!(!rt.state.visible);
    assert_eq!(host.copied(), vec!["#F0F8FF".to_owned()]);
    assert!(
        host.huds()
            .iter()
            .any(|(title, body)| title == "Copied colour" && body.contains("#F0F8FF"))
    );
}

#[test]
fn patch_notes_modal_appears_after_update_and_dismiss_persists() {
    let dir = tempfile::tempdir().unwrap();
    let state_path = dir.path().join("state.json");
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.paths.state = Some(state_path.clone());
        s.local.patch_notes_seen_version = "0.0.1".into();
        s.local_writable = true;
    });
    rt.update(|s, tx| s.hide(tx));
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, Modal::PatchNotes);
    assert!(rt.find("patch-notes-dialog").is_some());
    assert!(rt.find("patch-notes-scroll").is_some());
    assert!(rt.find("patch-notes-footer").is_some());
    assert_eq!(rt.presented_focus_key(), Some("patch-notes-dialog"));
    assert!(
        rt.find(&format!(
            "patch-notes-version-{}",
            crate::patch_notes::normalize_version(crate::model::APP_VERSION).to_lowercase()
        ))
        .is_some(),
        "current version notes should be rendered"
    );
    assert!(
        rt.find("patch-notes-version-unreleased").is_some()
            || rt.find("patch-notes-version-0.4.0").is_some(),
        "past or upcoming notes should be included in the scroll list"
    );
    assert!(
        rt.state.patch_notes_scroll_max > 0.0,
        "patch notes content should be scrollable"
    );
    send(&mut rt, key(Key::Down));
    send(&mut rt, key(Key::Down));
    settle(&mut rt);
    assert!(
        (rt.state.patch_notes_scroll_offset - 144.0).abs() < 2.0,
        "two rapid Down presses should accumulate two 72 pt steps, got {}",
        rt.state.patch_notes_scroll_offset
    );
    send(&mut rt, key(Key::Up));
    send(&mut rt, key(Key::Up));
    settle(&mut rt);
    assert!(
        rt.state.patch_notes_scroll_offset < 0.5,
        "Up should scroll the patch notes back to the top"
    );

    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(
        rt.state.local.patch_notes_seen_version,
        crate::model::APP_VERSION
    );
    assert_eq!(
        crate::prefs::load_file(&state_path)
            .unwrap()
            .patch_notes_seen_version,
        crate::model::APP_VERSION
    );

    // A later summon does not show the notes again.
    rt.update(|s, tx| s.hide(tx));
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, Modal::None);
}

#[test]
fn patch_notes_reduced_motion_scrolls_instantly() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.local.patch_notes_seen_version = "0.0.1".into();
        s.settings.reduced_motion = true;
    });
    rt.update(|s, tx| s.hide(tx));
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, Modal::PatchNotes);
    send(&mut rt, key(Key::Down));
    assert!(
        (rt.state.patch_notes_scroll_offset - 72.0).abs() < 2.0,
        "reduced motion should jump a full step in one frame, got {}",
        rt.state.patch_notes_scroll_offset
    );
    send(&mut rt, key(Key::Up));
    assert!(
        rt.state.patch_notes_scroll_offset < 0.5,
        "reduced motion Up should jump back to the top"
    );
}

#[test]
fn patch_notes_modal_survives_hide_and_settings_button_reopens_it() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| s.local.patch_notes_seen_version = "0.0.1".into());
    rt.update(|s, tx| s.hide(tx));
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, Modal::PatchNotes);

    // Hiding without dismissing leaves the notes pending for the next summon.
    rt.update(|s, tx| s.hide(tx));
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(rt.state.local.patch_notes_seen_version, "0.0.1");
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, Modal::PatchNotes);
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(
        rt.state.local.patch_notes_seen_version,
        crate::model::APP_VERSION
    );

    // Already-seen state does not auto-open on the next summon.
    rt.update(|s, tx| {
        s.hide(tx);
        s.show(tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, Modal::None);

    // Settings -> Patch notes reopens the notes and closing returns to Settings.
    rt.update(|s, tx| s.open_settings_window(None, tx));
    rt.frame(1.0 / 60.0);
    tap_key(&mut rt, "settings-patch-notes");
    assert_eq!(rt.state.modal, Modal::PatchNotes);
    assert!(rt.find("patch-notes-dialog").is_some());
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.modal, Modal::None);
    assert!(rt.state.settings_window_open);
}

fn sample_dependency_prompt(command: Option<&str>) -> crate::model::DependencyPrompt {
    crate::model::DependencyPrompt {
        feature: "Text from Screen".into(),
        tools: vec!["grim".into(), "slurp".into(), "tesseract".into()],
        command: command.map(str::to_owned),
        copied: false,
        copy_error: None,
    }
}

#[test]
fn dependency_modal_supports_keyboard_copy_navigation_and_close() {
    use rune::a11y::Role;

    let (mut rt, host) = runtime();
    let command = "sudo apt install grim slurp tesseract-ocr tesseract-ocr-eng";
    rt.update(|s, tx| {
        s.open_dependency_modal(sample_dependency_prompt(Some(command)), tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(matches!(rt.state.modal, Modal::MissingDependencies(_)));
    assert!(rt.find("dependency-dialog").is_some());
    assert!(rt.find("dependency-command-box").is_some());
    assert!(rt.find("dependency-footer").is_some());
    assert_eq!(rt.presented_focus_key(), Some("dependency-copy"));

    let tree = rt.accessibility_tree();
    assert!(tree.nodes.iter().any(|(_, node)| {
        node.role() == Role::Dialog
            && node
                .label()
                .is_some_and(|label| label.contains("Install missing dependencies"))
    }));
    assert!(tree.nodes.iter().any(|(_, node)| {
        matches!(node.role(), Role::Button | Role::DefaultButton)
            && node.label().is_some_and(|label| label == "Copy command")
    }));
    assert!(tree.nodes.iter().any(|(_, node)| {
        node.role() == Role::Button && node.label().is_some_and(|label| label == "Close")
    }));

    // Enter on the focused Copy command button copies the command and keeps the modal open.
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.copied(), vec![command.to_owned()]);
    assert!(matches!(
        &rt.state.modal,
        Modal::MissingDependencies(prompt) if prompt.copied && prompt.copy_error.is_none()
    ));

    // Copy failures surface inline without closing the modal, and a later copy can succeed.
    host.set_copy_error(Some("clipboard unavailable"));
    send(&mut rt, with_mods(Key::Command('c'), ctrl()));
    assert_eq!(host.copied().len(), 1);
    assert!(matches!(
        &rt.state.modal,
        Modal::MissingDependencies(prompt)
            if !prompt.copied && prompt.copy_error.as_deref() == Some("clipboard unavailable")
    ));
    host.set_copy_error(None);
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.copied().len(), 2);
    assert!(matches!(
        &rt.state.modal,
        Modal::MissingDependencies(prompt) if prompt.copied && prompt.copy_error.is_none()
    ));

    // Tab moves focus to Close, Shift+Tab reverses, Left/Right switch buttons, and Enter closes.
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.presented_focus_key(), Some("dependency-close"));
    send(&mut rt, shift_tab());
    assert_eq!(rt.presented_focus_key(), Some("dependency-copy"));
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.presented_focus_key(), Some("dependency-close"));
    send(&mut rt, key(Key::Left));
    assert_eq!(rt.presented_focus_key(), Some("dependency-copy"));
    send(&mut rt, key(Key::Right));
    assert_eq!(rt.presented_focus_key(), Some("dependency-close"));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(rt.presented_focus_key(), Some("query"));

    // Escape closes the modal from the copy button.
    rt.update(|s, tx| {
        s.open_dependency_modal(sample_dependency_prompt(Some(command)), tx);
    });
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn dependency_modal_without_install_command_focuses_close() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.open_dependency_modal(sample_dependency_prompt(None), tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.find("dependency-dialog").is_some());
    assert!(rt.find("dependency-command-box").is_none());
    assert!(rt.find("dependency-footer").is_some());
    assert_eq!(rt.presented_focus_key(), Some("dependency-close"));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn clipboard_image_ocr_failure_stays_silent() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.settings.ocr_images = true;
        s.ocr_pending.insert("clip-ocr".into());
        s.finish_clipboard_ocr("clip-ocr", None);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, Modal::None);
    assert!(rt.state.ocr_failed.contains("clip-ocr"));
    assert!(rt.state.notice.is_none());
}

#[test]
fn missing_dependency_preflight_blocks_screen_ocr_and_color_pick() {
    let (mut rt, host) = runtime();
    host.set_missing_screen_ocr_tools(&["grim", "slurp", "tesseract"]);
    host.set_dependency_install_command(Some(
        "sudo apt install grim slurp tesseract-ocr tesseract-ocr-eng",
    ));
    rt.update(|s, tx| s.start_screen_ocr(tx));
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state.visible,
        "the preflight dialog should keep the overlay visible"
    );
    assert!(host.screen_ocr_requests().is_empty());
    match &rt.state.modal {
        Modal::MissingDependencies(prompt) => {
            assert_eq!(prompt.feature, "Text from Screen");
            assert_eq!(prompt.tools, vec!["grim", "slurp", "tesseract"]);
            assert_eq!(
                prompt.command.as_deref(),
                Some("sudo apt install grim slurp tesseract-ocr tesseract-ocr-eng")
            );
        }
        other => panic!("expected dependency modal, got {other:?}"),
    }
    assert!(rt.find("dependency-dialog").is_some());
    assert_eq!(rt.presented_focus_key(), Some("dependency-copy"));
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.modal, Modal::None);

    host.set_missing_screen_ocr_tools(&[]);
    rt.update(|s, tx| s.start_screen_ocr(tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.visible);
    assert_eq!(host.screen_ocr_requests().len(), 1);

    let (mut rt, host) = runtime();
    host.set_missing_color_picker_tools(&["xcolor", "grabc"]);
    host.set_dependency_install_command(Some("sudo dnf install xcolor grabc"));
    rt.update(|s, tx| s.start_color_pick(tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert!(host.color_pick_requests().is_empty());
    match &rt.state.modal {
        Modal::MissingDependencies(prompt) => {
            assert_eq!(prompt.feature, "Pick Colour");
            assert_eq!(prompt.tools, vec!["xcolor", "grabc"]);
            assert_eq!(
                prompt.command.as_deref(),
                Some("sudo dnf install xcolor grabc")
            );
        }
        other => panic!("expected dependency modal, got {other:?}"),
    }
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.modal, Modal::None);

    host.set_missing_color_picker_tools(&[]);
    rt.update(|s, tx| s.start_color_pick(tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.visible);
    assert_eq!(host.color_pick_requests().len(), 1);
}

#[test]
fn missing_helper_error_opens_dependency_modal_with_install_command() {
    let (mut rt, host) = runtime();
    host.set_missing_tools_for_error(&["wl-copy"]);
    host.set_dependency_install_command(Some("sudo apt install wl-clipboard"));
    host.set_copy_error(Some(
        "No clipboard tool found (install wl-clipboard or xclip)",
    ));
    rt.update(|s, tx| s.copy_with_hud("hello", "Copied", tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert!(rt.state.notice.is_none());
    match &rt.state.modal {
        Modal::MissingDependencies(prompt) => {
            assert_eq!(prompt.feature, "Copy to clipboard");
            assert_eq!(prompt.tools, vec!["wl-copy"]);
            assert_eq!(
                prompt.command.as_deref(),
                Some("sudo apt install wl-clipboard")
            );
        }
        other => panic!("expected dependency modal, got {other:?}"),
    }
    send(&mut rt, key(Key::Escape));

    host.set_missing_tools_for_error(&[]);
    host.set_dependency_install_command(None);
    rt.update(|s, tx| s.copy_with_hud("hello", "Copied", tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, Modal::None);
    assert!(rt.state.notice.as_ref().is_some_and(|notice| {
        notice.tone == crate::model::NoticeTone::Error
            && notice.text.contains("No clipboard tool found")
    }));
}

#[test]
fn update_hud_progression_and_updated_launch_toast() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("pending-update.txt");
    let (mut rt, host) = runtime();
    rt.update(|s, _| s.paths.pending_update = Some(marker.clone()));

    // Manual check: checking HUD then up-to-date result HUD.
    rt.update(|s, tx| s.check_for_updates(tx));
    assert!(rt.state.update_checking);
    assert!(rt.state.update_manual);
    rt.update(|s, tx| {
        s.on_update_event(crate::updater::UpdateCheckEvent::Checking, tx);
    });
    let huds = host.huds();
    assert_eq!(
        huds.last()
            .map(|(title, body)| (title.as_str(), body.as_str())),
        Some(("Checking for updates...", "GitHub Releases"))
    );
    assert_eq!(
        host.hud_durations().last(),
        Some(&crate::hud::UPDATE_TOAST_DURATION)
    );
    rt.update(|s, tx| {
        s.on_update_event(
            crate::updater::UpdateCheckEvent::Finished(
                crate::updater::UpdateCheckResult::UpToDate(crate::model::APP_VERSION.to_owned()),
            ),
            tx,
        );
    });
    assert!(!rt.state.update_checking);
    assert!(!rt.state.update_manual);
    let huds = host.huds();
    assert_eq!(huds.last().unwrap().0, "Up to date");
    assert_eq!(
        huds.last().unwrap().1,
        format!("Runecall v{}", crate::model::APP_VERSION)
    );

    // Manual failure and skipped outcomes also surface HUD toasts.
    rt.update(|s, tx| s.check_for_updates(tx));
    rt.update(|s, tx| {
        s.on_update_event(
            crate::updater::UpdateCheckEvent::Finished(crate::updater::UpdateCheckResult::Failed(
                "network down".into(),
            )),
            tx,
        );
    });
    let huds = host.huds();
    assert_eq!(huds.last().unwrap().0, "Could not check for updates");
    assert!(huds.last().unwrap().1.contains("network down"));
    rt.update(|s, tx| s.check_for_updates(tx));
    rt.update(|s, tx| {
        s.on_update_event(
            crate::updater::UpdateCheckEvent::Finished(
                crate::updater::UpdateCheckResult::SkippedLocalBuild,
            ),
            tx,
        );
    });
    assert_eq!(host.huds().last().unwrap().0, "Update check skipped");

    // Installing writes the marker, shows the HUD, and leaves the update flow to relaunch.
    rt.update(|s, tx| {
        s.on_update_event(
            crate::updater::UpdateCheckEvent::Installing("0.9.0".into()),
            tx,
        );
    });
    assert!(marker.is_file());
    assert!(rt.state.update_installing);
    assert_eq!(
        rt.state.update_status.as_deref(),
        Some("Installing v0.9.0...")
    );
    let huds = host.huds();
    assert_eq!(
        huds.last()
            .map(|(title, body)| (title.as_str(), body.as_str())),
        Some(("Installing v0.9.0...", "Restarting automatically"))
    );
    assert_eq!(
        host.hud_durations().last(),
        Some(&crate::hud::UPDATE_TOAST_DURATION)
    );
    assert!(!host.quit_requested());

    // A failed installer launch clears the marker and shows an install error toast.
    rt.update(|s, tx| {
        s.on_update_event(
            crate::updater::UpdateCheckEvent::Finished(crate::updater::UpdateCheckResult::Failed(
                "launch failed".into(),
            )),
            tx,
        );
    });
    assert!(!marker.exists());
    assert!(!rt.state.update_installing);
    assert_eq!(host.huds().last().unwrap().0, "Could not install update");

    // A pending marker matching the updated version shows the Updated toast.
    crate::updater::write_pending_update(&marker, crate::model::APP_VERSION).unwrap();
    rt.update(|s, _| s.report_updated_on_launch());
    let huds = host.huds();
    let expected_title = format!("Updated to version {}", crate::model::APP_VERSION);
    assert_eq!(
        huds.last()
            .map(|(title, body)| (title.as_str(), body.as_str())),
        Some((expected_title.as_str(), "Runecall restarted"))
    );
    assert_eq!(
        host.hud_durations().last(),
        Some(&crate::hud::UPDATE_TOAST_DURATION)
    );
    assert!(!marker.exists());

    // Stale or mismatched markers are removed silently.
    crate::updater::write_pending_update(&marker, "9.9.9").unwrap();
    let before = host.huds().len();
    rt.update(|s, _| s.report_updated_on_launch());
    assert_eq!(host.huds().len(), before);
    assert!(!marker.exists());
}

#[test]
fn manual_check_during_install_delay_preserves_launch_failure_cleanup() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("pending-update.txt");
    let (mut rt, host) = runtime();
    rt.update(|s, _| s.paths.pending_update = Some(marker.clone()));

    rt.update(|s, tx| {
        s.on_update_event(
            crate::updater::UpdateCheckEvent::Installing("0.9.0".into()),
            tx,
        );
    });
    assert!(rt.state.update_installing);
    assert!(marker.is_file());

    // A manual click during the install delay returns AlreadyChecking but must not erase
    // the in-flight install state.
    rt.update(|s, tx| s.check_for_updates(tx));
    rt.update(|s, tx| {
        s.on_update_event(
            crate::updater::UpdateCheckEvent::Finished(
                crate::updater::UpdateCheckResult::AlreadyChecking,
            ),
            tx,
        );
    });
    assert!(rt.state.update_installing);
    assert_eq!(
        rt.state.update_status.as_deref(),
        Some("Installing v0.9.0...")
    );
    let huds = host.huds();
    assert_eq!(
        huds.last().map(|(title, _)| title.as_str()),
        Some("Installing v0.9.0...")
    );
    assert!(
        !huds
            .iter()
            .any(|(title, _)| title == "Already checking for updates"),
        "a click during the install delay must not replace the Installing HUD"
    );

    rt.update(|s, tx| {
        s.on_update_event(
            crate::updater::UpdateCheckEvent::Finished(crate::updater::UpdateCheckResult::Failed(
                "launch failed".into(),
            )),
            tx,
        );
    });
    assert!(!rt.state.update_installing);
    assert!(!marker.exists());
    assert_eq!(
        host.huds().last().map(|(title, _)| title.as_str()),
        Some("Could not install update")
    );
}

#[test]
fn manual_check_during_auto_check_reports_in_flight_result() {
    let (mut rt, host) = runtime();
    rt.update(|s, _| s.start_auto_update_check());
    rt.update(|s, tx| s.check_for_updates(tx));
    rt.update(|s, tx| {
        s.on_update_event(
            crate::updater::UpdateCheckEvent::Finished(
                crate::updater::UpdateCheckResult::AlreadyChecking,
            ),
            tx,
        );
    });
    assert_eq!(
        host.huds().last().map(|(title, _)| title.as_str()),
        Some("Already checking for updates")
    );
    assert!(
        rt.state.update_manual,
        "manual intent must survive for the in-flight auto check result"
    );

    rt.update(|s, tx| {
        s.on_update_event(crate::updater::UpdateCheckEvent::Checking, tx);
        s.on_update_event(
            crate::updater::UpdateCheckEvent::Finished(
                crate::updater::UpdateCheckResult::UpToDate(crate::model::APP_VERSION.to_owned()),
            ),
            tx,
        );
    });
    assert!(!rt.state.update_manual);
    assert_eq!(
        rt.state.update_status.as_deref(),
        Some(format!("Up to date (v{})", crate::model::APP_VERSION).as_str())
    );
    assert_eq!(
        host.huds().last().map(|(title, _)| title.as_str()),
        Some("Up to date")
    );
}

#[test]
fn manual_click_during_active_auto_check_reports_result() {
    let (mut rt, host) = runtime();
    rt.update(|s, _| s.start_auto_update_check());
    rt.update(|s, tx| {
        s.on_update_event(crate::updater::UpdateCheckEvent::Checking, tx);
    });
    assert!(rt.state.update_checking);
    assert!(!rt.state.update_manual);

    rt.update(|s, tx| s.check_for_updates(tx));
    assert!(rt.state.update_manual);
    assert_eq!(
        host.huds().last().map(|(title, _)| title.as_str()),
        Some("Already checking for updates")
    );
    assert_eq!(
        rt.state.update_status.as_deref(),
        Some("Update check already running...")
    );

    rt.update(|s, tx| {
        s.on_update_event(
            crate::updater::UpdateCheckEvent::Finished(
                crate::updater::UpdateCheckResult::UpToDate(crate::model::APP_VERSION.to_owned()),
            ),
            tx,
        );
    });
    assert!(!rt.state.update_manual);
    assert_eq!(
        host.huds().last().map(|(title, _)| title.as_str()),
        Some("Up to date")
    );
    assert_eq!(
        rt.state.update_status.as_deref(),
        Some(format!("Up to date (v{})", crate::model::APP_VERSION).as_str())
    );
}

#[test]
fn launched_update_event_quits_when_installer_leaves_app_alive() {
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.on_update_event(crate::updater::UpdateCheckEvent::Launched, tx);
    });
    assert!(host.quit_requested());
}

#[test]
fn unsupported_install_update_skip_is_silent_auto_and_reported_manual() {
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.update_manual = false;
        s.update_installing = true;
        s.on_update_event(
            crate::updater::UpdateCheckEvent::Finished(
                crate::updater::UpdateCheckResult::SkippedUnsupportedInstall(
                    "installed outside home".into(),
                ),
            ),
            tx,
        );
    });
    assert!(!rt.state.update_installing);
    assert!(rt.state.update_status.is_none());
    assert!(host.huds().is_empty());

    rt.update(|s, tx| {
        s.update_manual = true;
        s.on_update_event(
            crate::updater::UpdateCheckEvent::Finished(
                crate::updater::UpdateCheckResult::SkippedUnsupportedInstall(
                    "installed outside home".into(),
                ),
            ),
            tx,
        );
    });
    assert!(
        rt.state
            .update_status
            .as_deref()
            .is_some_and(|status| status.contains("installed outside home"))
    );
    assert_eq!(
        host.huds().last().map(|(title, _)| title.as_str()),
        Some("Update check skipped")
    );
}

#[test]
fn hud_durations_use_centralized_defaults() {
    assert_eq!(
        crate::hud::DEFAULT_TOAST_DURATION,
        std::time::Duration::from_millis(2500)
    );
    assert_eq!(
        crate::hud::UPDATE_TOAST_DURATION,
        std::time::Duration::from_millis(3500)
    );
    let (mut rt, host) = runtime();
    rt.update(|s, tx| s.copy_with_hud("test-value", "Copied test", tx));
    assert_eq!(
        host.hud_durations(),
        vec![crate::hud::DEFAULT_TOAST_DURATION]
    );
}

#[test]
fn auto_update_checking_hud_and_silent_terminal_results() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("pending-update.txt");
    let (mut rt, host) = runtime();
    rt.update(|s, _| s.paths.pending_update = Some(marker.clone()));
    rt.update(|s, _| s.start_auto_update_check());
    assert!(!rt.state.update_manual);

    rt.update(|s, tx| {
        s.on_update_event(crate::updater::UpdateCheckEvent::Checking, tx);
    });
    assert!(rt.state.update_checking);
    assert_eq!(host.huds().len(), 1);
    assert_eq!(host.huds()[0].0, "Checking for updates...");

    rt.update(|s, tx| {
        s.on_update_event(
            crate::updater::UpdateCheckEvent::Finished(
                crate::updater::UpdateCheckResult::UpToDate(crate::model::APP_VERSION.to_owned()),
            ),
            tx,
        );
    });
    assert!(!rt.state.update_checking);
    assert!(rt.state.update_status.is_none());
    assert_eq!(
        host.huds().len(),
        1,
        "auto up-to-date stays silent after the checking toast"
    );

    rt.update(|s, tx| {
        s.on_update_event(crate::updater::UpdateCheckEvent::Checking, tx);
        s.on_update_event(
            crate::updater::UpdateCheckEvent::Installing("0.5.0".into()),
            tx,
        );
    });
    assert!(marker.is_file());
    assert_eq!(host.huds().last().unwrap().0, "Installing v0.5.0...");
}

#[test]
fn evaluation_settings_persist_when_config_exists_and_validation_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    crate::config::save_settings(&config_path, &Settings::default()).unwrap();
    let (mut rt, _host) = runtime();
    rt.update(|s, _| s.paths.settings = Some(config_path.clone()));

    rt.update(|s, _| s.toggle_eval_flag("highlight"));
    assert!(!rt.state.settings.evaluation.syntax_highlighting);
    let mut issues = Vec::new();
    let persisted = crate::config::load_settings(&config_path, &mut issues);
    assert!(issues.is_empty(), "{issues:?}");
    assert!(!persisted.evaluation.syntax_highlighting);

    rt.update(|s, _| {
        s.rem_base_draft = rune::TextEdit::new("NaN");
        s.apply_eval_settings();
    });
    assert!(
        rt.state
            .settings_notice
            .as_ref()
            .is_some_and(|notice| notice.tone == NoticeTone::Error)
    );
    assert_eq!(rt.state.settings.evaluation.rem_base_px, 16.0);

    rt.update(|s, _| {
        s.rem_base_draft = rune::TextEdit::new("20");
        s.apply_eval_settings();
    });
    assert_eq!(rt.state.settings.evaluation.rem_base_px, 20.0);
    let persisted = crate::config::load_settings(&config_path, &mut issues);
    assert_eq!(persisted.evaluation.rem_base_px, 20.0);
    assert!(!persisted.evaluation.syntax_highlighting);
}

#[test]
fn action_panel_filter_never_auto_closes_and_actions_reset_panel_state() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "code");
    send(&mut rt, key(Key::Right));
    assert!(rt.state.panel_open);

    paste(&mut rt, "zzzz-no-action");
    assert!(
        rt.state.panel_open,
        "empty filter match must keep panel open"
    );
    assert!(rt.state.panel_actions.is_empty());
    rt.update(|s, _| s.recompute(false));
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state.panel_open,
        "background recompute must not dismiss panel"
    );

    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.panel_open);
    assert!(rt.state.panel_filter.text.is_empty());
    assert_eq!(rt.presented_focus_key(), Some("query"));

    send(&mut rt, key(Key::Right));
    paste(&mut rt, "pin");
    assert!(!rt.state.panel_actions.is_empty());
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.panel_open);
    assert!(rt.state.panel_filter.text.is_empty());
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn query_shift_ctrl_shortcuts_do_not_trigger_plain_ctrl_actions() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "code");
    let selected_id = rt.state.results[rt.state.selected].id.clone();
    send(
        &mut rt,
        with_mods(
            Key::Command('p'),
            Mods {
                ctrl: true,
                cmd: true,
                shift: true,
                ..Mods::NONE
            },
        ),
    );
    assert_eq!(
        rt.state.selected, 0,
        "Ctrl+Shift+P must not move selection up"
    );
    assert!(
        rt.state.local.pinned.iter().any(|id| id == &selected_id),
        "Ctrl+Shift+P should pin the selected row"
    );
}

#[test]
fn settings_subview_blocks_file_and_scope_keybindings() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.txt");
    std::fs::write(&source, "x").unwrap();
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.set_query_text(&crate::path_browse::dir_query(dir.path()));
        s.file_clipboard = Some(crate::app::FileClipboard {
            paths: vec![source.clone()],
            cut: false,
        });
        s.selected = 0;
        s.refresh_overlays();
    });
    rt.frame(1.0 / 60.0);
    let query_before = rt.state.query.text.clone();
    rt.update(|s, tx| s.open_settings_window(None, tx));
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
    send(&mut rt, key(Key::Tab));
    send(&mut rt, with_mods(Key::Command('t'), ctrl()));
    assert!(rt.state.settings_window_open);
    assert_eq!(rt.state.scope, Scope::All);
    assert_eq!(rt.state.query.text, query_before);
    assert!(host.copied_paths().is_empty());
    assert!(host.moved_paths().is_empty());
    assert!(
        !rt.state.visible,
        "the launcher stays hidden behind Settings"
    );
}

#[test]
fn stale_live_eval_results_are_ignored_after_hide_and_clear() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.set_query_text("weather");
        let stale_generation = s.live_eval_generation;
        s.hide(tx);
        let fake = crate::eval::EvaluationResult::new(
            crate::eval::EvalModule::Weather,
            "weather",
            "weather",
            "Should not appear",
            "Should not appear",
            None,
            Vec::new(),
        );
        s.finish_live_eval(stale_generation, "weather".into(), Ok(fake), tx);
        assert!(!s.visible);
        assert!(s.live_eval.is_none());
    });
    rt.update(|s, tx| {
        s.visible = true;
        s.live_eval = Some(crate::eval::EvaluationResult::new(
            crate::eval::EvalModule::Weather,
            "weather",
            "weather",
            "Loading",
            "",
            None,
            Vec::new(),
        ));
        s.clear_query(tx);
        assert!(s.live_eval.is_none());
    });
}

fn install_london_weather(state: &mut AppState) {
    let mut snapshot =
        fixtures::demo_weather_snapshot(state.now, Some(("London", "GB", 51.5072, -0.1276)));
    snapshot.current.temp_c = 11.0;
    snapshot.current.feels_like_c = 6.0;
    snapshot.current.humidity_pct = 87;
    snapshot.current.wind_kmh = 21.0;
    snapshot.current.wind_dir_deg = 225;
    snapshot.daily[0].high_c = 11.0;
    snapshot.daily[0].low_c = 9.0;
    state.weather_cache.upsert(snapshot);
}

fn force_metric_locale(state: &mut AppState) {
    state.settings.evaluation.locale = "en-GB".to_owned();
    state.locale = crate::eval::LocaleFormat::for_tag("en-GB");
}

#[test]
fn cached_weather_card_appears_from_first_w_and_enter_or_space_opens_view() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        force_metric_locale(s);
        fixtures::install_demo_weather(s);
        install_london_weather(s);
    });
    paste(&mut rt, "w");
    assert_eq!(rt.state.query.text, "w");
    let weather = rt.state.results[0]
        .eval
        .as_ref()
        .expect("weather card should be the top result");
    assert_eq!(weather.module, crate::eval::EvalModule::Weather);
    assert!(!weather.is_loading(), "cached weather must render at once");
    assert_eq!(weather.formatted_output, "9°C · Overcast");
    assert!(rt.state.weather_inflight.is_empty());

    paste(&mut rt, "o");
    assert_eq!(rt.state.query.text, "wo");
    assert!(
        rt.state.results.iter().all(|row| {
            row.eval
                .as_ref()
                .is_none_or(|eval| eval.module != crate::eval::EvalModule::Weather)
        }),
        "weather disappears once the query stops matching a weather prefix"
    );
    rt.update(|s, tx| s.clear_query(tx));

    paste(&mut rt, "w");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.subview, Some(SubView::Weather));
    assert_eq!(
        rt.state.query.text, "w",
        "root query stays intact behind the view"
    );
    assert!(rt.state.weather_city_query.text.is_empty());
    assert_eq!(
        rt.state.weather_hero_prev, None,
        "opening does not roll the temperature"
    );
    assert_eq!(rt.state.weather_hero_seen, Some(9));

    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.subview, None);
    assert_eq!(rt.state.query.text, "w");
    assert_eq!(
        rt.state.results[0].eval.as_ref().map(|eval| eval.module),
        Some(crate::eval::EvalModule::Weather)
    );

    send(&mut rt, key(Key::Text(" ".into())));
    assert_eq!(
        rt.state.subview,
        Some(SubView::Weather),
        "Space opens the selected local weather card instead of typing a space"
    );
    assert_eq!(rt.state.query.text, "w");
}

#[test]
fn exact_weather_query_keeps_space_for_city_arguments() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| fixtures::install_demo_weather(s));
    paste(&mut rt, "weather");
    send(&mut rt, key(Key::Text(" ".into())));
    assert_eq!(rt.state.subview, None);
    assert_eq!(rt.state.query.text, "weather ");
}

#[test]
fn weather_city_selection_rolls_temperature_and_unit_toggle_converts_instantly() {
    use crate::eval::live::weather::WeatherUnit;
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        force_metric_locale(s);
        fixtures::install_demo_weather(s);
        install_london_weather(s);
    });
    paste(&mut rt, "weather");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.subview, Some(SubView::Weather));

    rt.update(|s, tx| {
        let place = s
            .weather_cache
            .snapshot_for_city("London")
            .expect("London snapshot")
            .place
            .clone();
        s.select_weather_place(place, tx);
    });
    assert_eq!(
        rt.state
            .weather_selected
            .as_ref()
            .map(|place| place.name.as_str()),
        Some("London")
    );
    assert_eq!(
        rt.state
            .selected_weather_snapshot()
            .map(|snapshot| snapshot.place.name),
        Some("London".to_owned())
    );
    assert_eq!(rt.state.weather_hero_prev, Some(9));
    assert_eq!(rt.state.weather_hero_seen, Some(11));
    assert_eq!(rt.state.weather_hero_token, 1);

    rt.update(|s, tx| s.set_weather_unit(WeatherUnit::Fahrenheit, tx));
    assert_eq!(
        rt.state.settings.evaluation.weather_unit,
        WeatherUnit::Fahrenheit
    );
    assert_eq!(rt.state.weather_hero_prev, Some(11));
    assert_eq!(rt.state.weather_hero_seen, Some(52));
    assert_eq!(rt.state.weather_hero_token, 2);
    assert!(
        rt.state
            .live_eval
            .as_ref()
            .is_some_and(|eval| eval.formatted_output == "52°F · Overcast")
    );

    // Esc clears an active city search first, leaving the weather view open.
    rt.update(|s, _| {
        s.weather_city_query = rune::TextEdit::new("London");
        s.weather_search_results = vec![
            s.weather_cache
                .snapshot_for_city("London")
                .expect("London snapshot")
                .place
                .clone(),
        ];
        s.weather_search_selected = 0;
    });
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.subview, Some(SubView::Weather));
    assert!(rt.state.weather_city_query.text.is_empty());
    assert!(rt.state.weather_search_results.is_empty());

    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.subview, None);
    assert_eq!(rt.state.query.text, "weather");
    assert!(
        rt.state
            .live_eval
            .as_ref()
            .is_some_and(|eval| eval.formatted_output == "52°F · Overcast"),
        "the compact card reflects the selected unit after closing"
    );
}

#[test]
fn weather_tab_toggles_units_even_during_city_search() {
    use crate::eval::live::weather::WeatherUnit;

    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        fixtures::scene_weather_city_search(s);
        s.set_weather_unit(WeatherUnit::Celsius, tx);
    });
    assert!(rt.state.weather_search_active());

    send(&mut rt, key(Key::Tab));
    assert_eq!(
        rt.state.settings.evaluation.weather_unit,
        WeatherUnit::Fahrenheit
    );
    assert!(rt.state.weather_display_imperial());
    assert!(
        rt.state.notice.is_none(),
        "Weather unit switches must not show a success banner"
    );
    assert!(rt.state.weather_search_active());
    assert_eq!(rt.state.weather_city_query.text, "London");

    send(&mut rt, key(Key::Tab));
    assert_eq!(
        rt.state.settings.evaluation.weather_unit,
        WeatherUnit::Celsius
    );
    assert!(!rt.state.weather_display_imperial());

    send(&mut rt, shift_tab());
    assert_eq!(
        rt.state.settings.evaluation.weather_unit,
        WeatherUnit::Celsius,
        "Shift+Tab must not toggle Weather units"
    );

    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.subview, Some(SubView::Weather));
    assert!(!rt.state.weather_search_active());
    send(&mut rt, key(Key::Tab));
    assert_eq!(
        rt.state.settings.evaluation.weather_unit,
        WeatherUnit::Fahrenheit
    );

    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.subview, None);
    let query = rt.state.query.text.clone();
    send(&mut rt, key(Key::Tab));
    assert_eq!(
        rt.state.settings.evaluation.weather_unit,
        WeatherUnit::Fahrenheit,
        "plain Tab outside Weather must not change the unit"
    );
    assert_eq!(rt.state.subview, None);
    assert_eq!(rt.state.query.text, query);
}

#[test]
fn weather_refresh_success_and_failure_update_cache_without_blanking() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        force_metric_locale(s);
        s.set_query_text("w");
        assert!(
            s.live_eval.as_ref().is_some_and(|eval| eval.is_loading()),
            "a cold weather lookup starts with a loading card"
        );
        let snapshot = fixtures::demo_weather_snapshot(s.now, None);
        let place = snapshot.place.clone();
        s.weather_inflight
            .insert(crate::eval::live::weather::AUTO_INFLIGHT_KEY.to_owned());
        s.finish_weather_refresh(
            crate::eval::live::weather::WeatherRefreshOutcome {
                inflight_key: crate::eval::live::weather::AUTO_INFLIGHT_KEY.to_owned(),
                place,
                snapshot,
                is_auto: true,
                auto_source: None,
            },
            tx,
        );
        assert!(s.weather_inflight.is_empty());
        assert!(s.weather_error.is_none());
        assert!(s.weather_cache.auto_snapshot().is_some());
        assert_eq!(
            s.live_eval
                .as_ref()
                .map(|eval| eval.formatted_output.as_str()),
            Some("9°C · Overcast")
        );

        // A later refresh failure keeps the cached card and records the error.
        s.weather_inflight
            .insert(crate::eval::live::weather::AUTO_INFLIGHT_KEY.to_owned());
        s.finish_weather_error(
            crate::eval::live::weather::AUTO_INFLIGHT_KEY.to_owned(),
            "offline".to_owned(),
            tx,
        );
        assert!(s.weather_inflight.is_empty());
        assert_eq!(s.weather_error.as_deref(), Some("offline"));
        assert_eq!(
            s.live_eval
                .as_ref()
                .map(|eval| eval.formatted_output.as_str()),
            Some("9°C · Overcast"),
            "a failed refresh must not blank the cached weather card"
        );
    });
}

#[test]
fn weather_location_changes_keep_the_old_view_until_the_new_snapshot_arrives() {
    use crate::eval::live::weather::{WeatherPlace, WeatherRefreshOutcome, place_inflight_key};

    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        force_metric_locale(s);
        fixtures::scene_weather_view(s);
        install_london_weather(s);
        let place = s
            .weather_cache
            .snapshot_for_city("London")
            .expect("London snapshot")
            .place
            .clone();
        s.weather_selected = Some(place.clone());
        s.weather_cache.selected_location = Some(place);
        s.weather_hero_seen = Some(11);
        s.refresh_overlays();
    });
    rt.frame(1.0 / 60.0);
    settle(&mut rt);

    let london = rt
        .state
        .weather_cache
        .snapshot_for_city("London")
        .expect("London snapshot")
        .place
        .clone();
    let initial_hero = rt.presented("weather-hero").expect("hero laid out").0;
    let initial_hourly = rt.presented("weather-hourly").expect("hourly laid out").0;
    let initial_content_path = element_paths_for_key(&rt, "weather-content");
    let assert_rect = |rt: &Runtime<AppState>, key: &str, expected: [f32; 4]| {
        let actual = rt
            .presented(key)
            .unwrap_or_else(|| panic!("missing {key}"))
            .0;
        for index in 0..4 {
            assert!(
                (actual[index] - expected[index]).abs() < 0.05,
                "{key} moved during a stationary Weather update: {actual:?} vs {expected:?}"
            );
        }
    };

    let paris = WeatherPlace {
        name: "Paris".to_owned(),
        admin1: Some("Ile-de-France".to_owned()),
        country: Some("France".to_owned()),
        country_code: "FR".to_owned(),
        latitude: 48.8566,
        longitude: 2.3522,
    };
    rt.update(|s, tx| {
        s.select_weather_place(paris.clone(), tx);
        s.weather_inflight.insert(place_inflight_key(&paris));
        s.invalidate_snapshot();
    });
    rt.frame(1.0 / 60.0);

    assert_eq!(
        rt.state
            .weather_selected
            .as_ref()
            .map(|place| place.name.as_str()),
        Some("Paris")
    );
    assert_eq!(
        rt.state
            .displayed_weather_snapshot()
            .map(|snapshot| snapshot.place.name),
        Some("London".to_owned())
    );
    assert!(rt.state.weather_stationary);
    assert!(rt.find("weather-hero").is_some());
    assert!(rt.find("weather-placeholder").is_none());
    assert_eq!(
        element_paths_for_key(&rt, "weather-content"),
        initial_content_path
    );
    assert_rect(&rt, "weather-hero", initial_hero);
    assert_rect(&rt, "weather-hourly", initial_hourly);

    // A stale refresh for the old city must not disturb the retained view or the pending city.
    rt.update(|s, tx| {
        let mut snapshot =
            fixtures::demo_weather_snapshot(s.now, Some(("London", "GB", 51.5072, -0.1276)));
        snapshot.place = london.clone();
        snapshot.current.temp_c = 12.0;
        s.finish_weather_refresh(
            WeatherRefreshOutcome {
                inflight_key: place_inflight_key(&london),
                place: london.clone(),
                snapshot,
                is_auto: false,
                auto_source: None,
            },
            tx,
        );
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state
            .displayed_weather_snapshot()
            .map(|snapshot| snapshot.current.temp_c),
        Some(11.0)
    );
    assert_eq!(rt.state.weather_hero_seen, Some(11));
    assert_eq!(rt.state.weather_hero_token, 0);
    assert_rect(&rt, "weather-hero", initial_hero);
    assert_rect(&rt, "weather-hourly", initial_hourly);

    rt.update(|s, tx| {
        s.finish_weather_error(place_inflight_key(&paris), "offline".to_owned(), tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.weather_error.as_deref(), Some("offline"));
    assert_eq!(
        rt.state
            .displayed_weather_snapshot()
            .map(|snapshot| snapshot.place.name),
        Some("London".to_owned())
    );
    assert!(rt.find("weather-hero").is_some());
    assert!(rt.find("weather-placeholder").is_none());
    assert!(
        rt.state
            .live_eval
            .as_ref()
            .is_some_and(|eval| eval.formatted_output == "11°C · Overcast")
    );

    rt.update(|s, tx| {
        s.weather_inflight.insert(place_inflight_key(&paris));
        let mut snapshot =
            fixtures::demo_weather_snapshot(s.now, Some(("Paris", "FR", 48.8566, 2.3522)));
        snapshot.place = paris.clone();
        snapshot.current.temp_c = 18.0;
        snapshot.daily[0].high_c = 18.0;
        snapshot.daily[0].low_c = 11.0;
        s.finish_weather_refresh(
            WeatherRefreshOutcome {
                inflight_key: place_inflight_key(&paris),
                place: paris.clone(),
                snapshot,
                is_auto: false,
                auto_source: None,
            },
            tx,
        );
    });
    rt.frame(1.0 / 60.0);

    assert_eq!(rt.state.weather_error, None);
    assert!(rt.state.weather_retained_snapshot.is_none());
    assert_eq!(
        rt.state
            .displayed_weather_snapshot()
            .map(|snapshot| snapshot.place.name),
        Some("Paris".to_owned())
    );
    assert_eq!(rt.state.weather_hero_prev, Some(11));
    assert_eq!(rt.state.weather_hero_seen, Some(18));
    assert_eq!(rt.state.weather_hero_token, 1);
    assert!(rt.state.weather_stationary);
    assert!(rt.find("weather-placeholder").is_none());
    assert_eq!(
        element_paths_for_key(&rt, "weather-content"),
        initial_content_path
    );
    assert_rect(&rt, "weather-hero", initial_hero);
    assert_rect(&rt, "weather-hourly", initial_hourly);
    assert!(
        rt.state
            .live_eval
            .as_ref()
            .is_some_and(|eval| eval.formatted_output == "18°C · Overcast")
    );
}

#[test]
fn weather_unit_toggle_rolls_retained_temperature_while_city_loads() {
    use crate::eval::live::weather::{WeatherUnit, place_inflight_key};

    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        force_metric_locale(s);
        fixtures::scene_weather_view(s);
        install_london_weather(s);
        let place = s
            .weather_cache
            .snapshot_for_city("London")
            .expect("London snapshot")
            .place
            .clone();
        s.weather_selected = Some(place.clone());
        s.weather_cache.selected_location = Some(place);
        s.weather_hero_seen = Some(11);
        s.refresh_overlays();
    });
    rt.frame(1.0 / 60.0);

    rt.update(|s, tx| {
        let paris =
            fixtures::demo_weather_snapshot(s.now, Some(("Paris", "FR", 48.8566, 2.3522))).place;
        s.select_weather_place(paris.clone(), tx);
        s.weather_inflight.insert(place_inflight_key(&paris));
        s.invalidate_snapshot();
    });
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Tab));

    assert_eq!(
        rt.state.settings.evaluation.weather_unit,
        WeatherUnit::Fahrenheit
    );
    assert_eq!(
        rt.state
            .displayed_weather_snapshot()
            .map(|snapshot| snapshot.place.name),
        Some("London".to_owned())
    );
    assert_eq!(rt.state.weather_hero_prev, Some(11));
    assert_eq!(rt.state.weather_hero_seen, Some(52));
    assert_eq!(rt.state.weather_hero_token, 1);
    assert!(rt.state.notice.is_none());
    assert!(rt.find("weather-hero").is_some());
    assert!(rt.find("weather-placeholder").is_none());
}

#[test]
fn weather_unit_persistence_failure_rolls_back_and_reports_error() {
    use crate::eval::live::weather::WeatherUnit;

    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("config.toml");
    std::fs::write(&path, "broken = [").unwrap();
    let (mut rt, _host) = runtime();
    rt.state.paths.settings = Some(path.clone());
    let before = rt.state.settings.evaluation.weather_unit;

    rt.update(|s, tx| s.set_weather_unit(WeatherUnit::Fahrenheit, tx));

    assert_eq!(rt.state.settings.evaluation.weather_unit, before);
    assert!(
        rt.state
            .notice
            .as_ref()
            .is_some_and(|notice| notice.tone == NoticeTone::Error)
    );
    assert!(
        rt.state
            .notice
            .as_ref()
            .is_some_and(|notice| notice.text.starts_with("Could not save Weather unit:"))
    );
    assert_eq!(std::fs::read_to_string(path).unwrap(), "broken = [");
}

#[test]
fn weather_default_location_reaches_local_requests() {
    use crate::eval::live::weather::{WeatherRequest, WeatherService};

    let (service, rx) = WeatherService::channel_for_test();
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.weather_service = Some(service);
        fixtures::install_demo_weather(s);
        s.settings.evaluation.default_location = "Paris".to_owned();
        s.start_weather_prewarm();
    });
    match rx.try_recv().expect("default-location local request") {
        WeatherRequest::Local {
            place_hint,
            default_location,
        } => {
            assert_eq!(default_location, "Paris");
            assert!(place_hint.is_none());
        }
        _ => panic!("expected Local request"),
    }

    let (service, rx) = WeatherService::channel_for_test();
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.weather_service = Some(service);
        let snapshot =
            fixtures::demo_weather_snapshot(s.now, Some(("Paris", "FR", 48.8566, 2.3522)));
        s.weather_cache.auto_location = Some(snapshot.place.clone());
        s.weather_cache.auto_location_at = s.now;
        s.weather_cache.auto_source = Some("paris".to_owned());
        s.weather_cache.upsert(snapshot);
        s.settings.evaluation.default_location = "Old".to_owned();
        s.live_eval_intent = Some(crate::eval::live::LiveIntent::Weather {
            city: String::new(),
        });
        s.eval_location_draft = rune::TextEdit::new("Paris");
        s.apply_eval_settings();
    });
    match rx.try_recv().expect("forced idle local request") {
        WeatherRequest::Local {
            place_hint,
            default_location,
        } => {
            assert_eq!(default_location, "Paris");
            assert!(place_hint.is_none());
        }
        _ => panic!("expected forced Local request"),
    }
}

#[test]
fn clearing_default_location_requests_ip_geolocation() {
    use crate::eval::live::weather::{WeatherRequest, WeatherService};

    let (service, rx) = WeatherService::channel_for_test();
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.weather_service = Some(service);
        let paris = fixtures::demo_weather_snapshot(s.now, Some(("Paris", "FR", 48.8566, 2.3522)));
        s.weather_cache.auto_location = Some(paris.place.clone());
        s.weather_cache.auto_location_at = s.now;
        s.weather_cache.auto_source = Some("paris".to_owned());
        s.weather_cache.upsert(paris);
        s.settings.evaluation.default_location = "Paris".to_owned();
        s.eval_location_draft = rune::TextEdit::new("");
        s.apply_eval_settings();
    });
    match rx
        .try_recv()
        .expect("cleared default-location local request")
    {
        WeatherRequest::Local {
            place_hint,
            default_location,
        } => {
            assert_eq!(default_location, "");
            assert!(
                place_hint.is_none(),
                "configured default place must not be reused as an IP hint"
            );
        }
        _ => panic!("expected Local request"),
    }
}

#[test]
fn default_location_prewarm_replaces_different_auto_place() {
    use crate::eval::live::weather::{WeatherRequest, WeatherService};

    let (service, rx) = WeatherService::channel_for_test();
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.weather_service = Some(service);
        let london =
            fixtures::demo_weather_snapshot(s.now, Some(("London", "GB", 51.5072, -0.1276)));
        let paris = fixtures::demo_weather_snapshot(s.now, Some(("Paris", "FR", 48.8566, 2.3522)));
        s.weather_cache.auto_location = Some(london.place.clone());
        s.weather_cache.auto_location_at = s.now;
        s.weather_cache.auto_source = None;
        s.weather_cache.upsert(london);
        s.weather_cache.upsert(paris);
        s.settings.evaluation.default_location = "Paris".to_owned();
        s.start_weather_prewarm();
    });
    match rx.try_recv().expect("default-location prewarm request") {
        WeatherRequest::Local {
            place_hint,
            default_location,
        } => {
            assert_eq!(default_location, "Paris");
            assert!(place_hint.is_none());
        }
        _ => panic!("expected Local request"),
    }
}

#[test]
fn forced_default_location_change_replaces_inflight_and_rejects_stale_outcome() {
    use crate::eval::live::weather::{WeatherRefreshOutcome, WeatherRequest, WeatherService};

    let (service, rx) = WeatherService::channel_for_test();
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.weather_service = Some(service);
        s.settings.evaluation.default_location = "Paris".to_owned();
        s.start_weather_prewarm();
    });
    match rx.try_recv().expect("initial Local request") {
        WeatherRequest::Local {
            default_location, ..
        } => assert_eq!(default_location, "Paris"),
        _ => panic!("expected Local request"),
    }
    rt.update(|s, _| {
        s.eval_location_draft = rune::TextEdit::new("London");
        s.apply_eval_settings();
    });
    match rx.try_recv().expect("forced London Local request") {
        WeatherRequest::Local {
            default_location, ..
        } => assert_eq!(default_location, "London"),
        _ => panic!("expected Local request"),
    }
    assert!(rt.state.weather_inflight.contains("auto"));
    rt.update(|s, tx| {
        let paris = fixtures::demo_weather_snapshot(s.now, Some(("Paris", "FR", 48.8566, 2.3522)));
        let place = paris.place.clone();
        s.finish_weather_refresh(
            WeatherRefreshOutcome {
                inflight_key: "auto".to_owned(),
                place,
                snapshot: paris,
                is_auto: true,
                auto_source: Some("paris".to_owned()),
            },
            tx,
        );
        assert!(s.displayed_weather_snapshot().is_none());
        assert!(
            s.weather_inflight.contains("auto"),
            "stale Paris outcome must not clear the London in-flight marker"
        );

        let london =
            fixtures::demo_weather_snapshot(s.now, Some(("London", "GB", 51.5072, -0.1276)));
        let place = london.place.clone();
        s.finish_weather_refresh(
            WeatherRefreshOutcome {
                inflight_key: "auto".to_owned(),
                place,
                snapshot: london,
                is_auto: true,
                auto_source: Some("london".to_owned()),
            },
            tx,
        );
        assert_eq!(
            s.displayed_weather_snapshot()
                .map(|snapshot| snapshot.place.name),
            Some("London".to_owned())
        );
        assert!(!s.weather_inflight.contains("auto"));
    });
}

#[test]
fn stale_compact_city_weather_results_are_discarded() {
    use crate::eval::live::weather::{WeatherRefreshOutcome, city_inflight_key};

    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        force_metric_locale(s);
        fixtures::install_demo_weather(s);
        s.set_query_text("weather london");
    });
    assert!(
        rt.state
            .live_eval
            .as_ref()
            .is_some_and(|eval| eval.is_loading())
    );
    rt.update(|s, tx| {
        let snapshot =
            fixtures::demo_weather_snapshot(s.now, Some(("Tokyo", "JP", 35.6762, 139.6503)));
        let place = snapshot.place.clone();
        s.finish_weather_refresh(
            WeatherRefreshOutcome {
                inflight_key: city_inflight_key("tokyo"),
                place,
                snapshot,
                is_auto: false,
                auto_source: None,
            },
            tx,
        );
        assert!(s.weather_cache.snapshot_for_city("tokyo").is_none());
        assert!(s.live_eval.as_ref().is_some_and(|eval| eval.is_loading()));
        s.finish_weather_error(
            city_inflight_key("tokyo"),
            "Location not found".to_owned(),
            tx,
        );
        assert!(s.notice.is_none());
        assert!(s.live_eval.as_ref().is_some_and(|eval| eval.is_loading()));

        let snapshot =
            fixtures::demo_weather_snapshot(s.now, Some(("London", "GB", 51.5072, -0.1276)));
        let place = snapshot.place.clone();
        s.finish_weather_refresh(
            WeatherRefreshOutcome {
                inflight_key: city_inflight_key("london"),
                place,
                snapshot,
                is_auto: false,
                auto_source: None,
            },
            tx,
        );
        assert!(s.weather_cache.snapshot_for_city("london").is_some());
        assert!(s.live_eval.as_ref().is_some_and(|eval| !eval.is_loading()));
    });
}

#[test]
fn compact_city_error_clears_loading_with_cached_local() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        force_metric_locale(s);
        fixtures::install_demo_weather(s);
        s.set_query_text("weather nowhere");
        assert!(s.live_eval.as_ref().is_some_and(|eval| eval.is_loading()));
        s.finish_weather_error("city:nowhere".into(), "Location not found".into(), tx);
    });
    assert!(
        !rt.state
            .live_eval
            .as_ref()
            .is_some_and(|eval| eval.is_loading())
    );
}

#[test]
fn weather_view_preserves_height_and_renders_details_in_the_existing_chrome() {
    let (mut rt, _host) = runtime();
    let assert_header = |rt: &Runtime<AppState>, symmetric: bool| {
        let header = rt.presented("header").expect("header laid out").0;
        let leading = rt
            .presented("header-leading-wing")
            .expect("leading wing laid out")
            .0;
        let query = rt.presented("query-slot").expect("query slot laid out").0;
        let input = rt.presented("query").expect("query input laid out").0;
        let trailing = rt
            .presented("header-trailing-wing")
            .expect("trailing wing laid out")
            .0;
        assert!(query[2] > 0.0, "query slot collapsed: {query:?}");
        assert!(input[2] > 0.0, "query input collapsed: {input:?}");
        assert!(
            query[0] >= header[0] && query[0] + query[2] <= header[0] + header[2] + 0.05,
            "query slot escaped the launcher: {query:?}"
        );
        assert!(
            input[0] >= header[0] && input[0] + input[2] <= header[0] + header[2] + 0.05,
            "query input escaped the launcher: {input:?}"
        );
        assert!(
            query[0] >= leading[0] + leading[2] + 12.0 - 0.05,
            "query slot overlaps the leading controls: {query:?} {leading:?}"
        );
        assert!(
            query[0] + query[2] <= trailing[0] - 12.0 + 0.05,
            "query slot overlaps the trailing controls: {query:?} {trailing:?}"
        );
        if symmetric {
            let left = query[0] - header[0];
            let right = header[0] + header[2] - query[0] - query[2];
            assert!(
                (left - right).abs() < 0.05,
                "weather query margins differ: left {left}, right {right}"
            );
        }
    };

    rt.update(|s, _| fixtures::scene_weather_view(s));
    rt.frame(1.0 / 60.0);
    assert_header(&rt, true);

    let header = rt.presented("header").expect("header laid out").0;
    let units = rt
        .presented("weather-unit-toggle")
        .expect("units laid out")
        .0;
    assert!(
        units[1] >= header[1] && units[1] + units[3] <= header[1] + header[3] + 1.0,
        "weather units should stay in the existing header"
    );

    let track = rt
        .presented("weather-day-range-0")
        .expect("daily range laid out")
        .0;
    assert!(
        track[2] > 270.0,
        "the daily range should use spare horizontal space, got {}",
        track[2]
    );

    let details = rt.presented("weather-details").expect("details laid out").0;
    let footer = rt.presented("footer").expect("footer laid out").0;
    assert!(
        details[1] + details[3] <= footer[1] + 1.0,
        "details should fit above the footer at the preserved window height"
    );
    let attribution = rt
        .presented("weather-attribution")
        .expect("attribution laid out")
        .0;
    assert!(
        attribution[1] >= footer[1] - 1.0
            && attribution[1] + attribution[3] <= footer[1] + footer[3] + 1.0,
        "weather attribution should be consolidated into the footer"
    );
    assert!(rt.presented("weather-data-attribution").is_some());
    assert!(rt.presented("weather-detail-pressure").is_some());
    assert!(rt.presented("weather-detail-sunrise").is_some());
    assert!(footer[1] + footer[3] <= theme::WINDOW_SIZE.1 + 1.0);

    rt.update(|s, _| fixtures::scene_weather_city_search(s));
    rt.frame(1.0 / 60.0);
    assert_header(&rt, true);
    let weather = rt
        .presented("weather-view")
        .expect("weather view laid out")
        .0;
    let panel = rt
        .presented("weather-search-panel")
        .expect("city results laid out")
        .0;
    let left = panel[0] - weather[0];
    let right = weather[0] + weather[2] - panel[0] - panel[2];
    assert!(
        (left - 16.0).abs() < 0.05,
        "city results should have a 16 pt left inset, got {left}: {panel:?}"
    );
    assert!(
        (right - 16.0).abs() < 0.05,
        "city results should have a 16 pt right inset, got {right}: {panel:?}"
    );
    let hints = rt
        .presented("footer-hints")
        .expect("search hints laid out")
        .0;
    let right = rt
        .presented("footer-right")
        .expect("footer right laid out")
        .0;
    assert!(
        hints[0] + hints[2] <= right[0] + 1.0,
        "city-search hints and attribution should not overlap"
    );

    rt.update(|s, tx| s.close_weather_view(tx));
    rt.frame(1.0 / 60.0);
    assert_header(&rt, false);
}

#[test]
fn detached_preview_window_renders_log_wrap_toggle_and_closes_on_space() {
    let host = FakeHost::with_windows(fixtures::demo_windows());
    let (mut state, _host) = state_with(host, fixtures::demo_windows());
    fixtures::install_preview_window_demo(&mut state);
    let mut rt = Runtime::new(
        state,
        view::file_preview_window_view,
        crate::file_preview_window::SIZE,
        rune::Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.frame(0.0);
    assert!(rt.find("preview-window-card").is_some());
    assert!(rt.find("preview-window-scroll").is_some());
    assert!(rt.find("preview-window-footer").is_some());
    assert!(rt.state.preview_window_wrap);

    rt.update(|s, _| s.update_preview_window_scroll(0.0, 20_000.0, 400.0));
    let page_down = key(Key::PageDown);
    rt.update(|s, tx| {
        assert!(s.handle_preview_window_key(&page_down, tx));
    });
    assert_eq!(
        rt.state.preview_window_scroll_offset, 320.0,
        "PageDown should move by roughly one viewport, not 80% of the document"
    );
    let page_up = key(Key::PageUp);
    rt.update(|s, tx| {
        assert!(s.handle_preview_window_key(&page_up, tx));
    });
    assert_eq!(rt.state.preview_window_scroll_offset, 0.0);

    let ctrl_y = with_mods(Key::Text("y".into()), ctrl());
    rt.update(|s, tx| {
        assert!(s.handle_preview_window_key(&ctrl_y, tx));
    });
    assert!(!rt.state.preview_window_wrap);
    rt.frame(1.0 / 60.0);
    assert!(
        rt.find("preview-window-scroll").is_some(),
        "unwrapped preview still renders its scroll viewport"
    );

    let space = key(Key::Text(" ".into()));
    rt.update(|s, tx| {
        assert!(s.handle_preview_window_key(&space, tx));
    });
    assert!(!rt.state.preview_window_open);
}

#[test]
fn ctrl_enter_opens_detached_preview_next_to_open_in_footer() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| fixtures::scene_files(s));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        crate::model::PanelAction::PreviewFile.shortcut_label(),
        Some("Ctrl+Enter")
    );
    let preview = rt
        .presented("footer-preview")
        .expect("preview hint laid out")
        .0;
    let location = rt
        .presented("footer-ctx-Ctrl+Shift+E")
        .expect("location hint laid out")
        .0;
    let copy_path = rt
        .presented("footer-ctx-Ctrl+Shift+C")
        .expect("copy path hint laid out")
        .0;
    assert!(
        preview[0] < location[0] && location[0] < copy_path[0],
        "preview hint should follow Open and precede Location and Copy Path"
    );

    let ctrl_shift_o = with_mods(
        Key::Text("o".into()),
        Mods {
            ctrl: true,
            cmd: true,
            shift: true,
            ..Mods::NONE
        },
    );
    send(&mut rt, ctrl_shift_o);
    assert!(
        !rt.state.preview_window_open,
        "the old Ctrl+Shift+O shortcut must not open preview"
    );

    send(&mut rt, with_mods(Key::Enter, ctrl()));
    assert!(rt.state.preview_window_open);
    assert!(rt.state.preview_window_scroll_pending_reset);
    assert!(!rt.state.can_open_preview_window());
    rt.update(|s, tx| {
        s.poll_preview_window(tx);
        assert!(!s.preview_window_scroll_pending_reset);
    });

    let space = key(Key::Text(" ".into()));
    rt.update(|s, tx| {
        assert!(s.handle_preview_window_key(&space, tx));
    });
    assert!(!rt.state.preview_window_open);

    // Ctrl+Enter also opens preview while the Action Panel is focused.
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(rt.state.panel_open);
    send(&mut rt, with_mods(Key::Enter, ctrl()));
    assert!(rt.state.preview_window_open);
    assert!(!rt.state.panel_open);
    rt.update(|s, tx| {
        s.close_preview_window(tx);
        s.preview_window = None;
        s.open_preview_window();
        assert!(
            !s.preview_window_open,
            "preview must not open without a window handle"
        );
    });
}

#[test]
fn window_close_dismisses_detached_preview() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| fixtures::scene_preview_window(s));
    assert!(rt.state.preview_window_open);
    rt.update(|s, _| s.handle_window_closed());
    assert!(!rt.state.preview_window_open);
    assert_eq!(rt.state.preview_window_scroll_offset, 0.0);
    assert_eq!(rt.state.preview_window_scroll_max, 0.0);
    assert_eq!(rt.state.preview_window_scroll_viewport, 0.0);
    assert!(!rt.state.preview_window_scroll_pending_reset);
}

#[test]
fn emoji_scope_alt_six_searches_and_copies_selected_emoji() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "em ");
    assert_eq!(rt.state.scope, Scope::Emoji);
    paste(&mut rt, "rocket");
    assert!(!rt.state.results.is_empty());
    assert_eq!(rt.state.results[0].kind, RowKind::Emoji);
    let ch = match &rt.state.results[0].action {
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
    let first = &rt.state.results[0];
    assert!(first.pinned);
    assert_eq!(first.id, "emoji:1f680");

    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(!rt.state.panel_open);
    assert!(rt.find("action-panel").is_none());
    assert_eq!(rt.state.scope, Scope::Emoji);
    assert!(
        !rt.state
            .panel_actions
            .contains(&crate::model::PanelAction::ToggleHidden)
    );
}

#[test]
fn emojis_keyword_routes_to_emoji_view() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "emojis ");
    assert_eq!(rt.state.scope, Scope::Emoji);
    assert!(!rt.state.results.is_empty());

    let (mut rt, _host) = runtime();
    paste(&mut rt, "emojis");
    assert_eq!(rt.state.scope, Scope::All);
    assert_eq!(rt.state.results[0].id, "view-prompt:emoji");
}

#[test]
fn emoji_grid_arrow_navigation_and_category_dropdown_keyboard_work() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "em ");
    assert_eq!(rt.state.scope, Scope::Emoji);
    assert_eq!(rt.state.selected, 0);
    send(&mut rt, key(Key::Right));
    assert_eq!(rt.state.selected, 1);
    send(&mut rt, key(Key::Down));
    assert_eq!(
        rt.state.selected,
        1 + crate::emoji::GRID_COLUMNS,
        "Down moves by one grid row"
    );
    send(&mut rt, key(Key::End));
    assert_eq!(rt.state.selected, rt.state.results.len() - 1);
    send(&mut rt, key(Key::Home));
    assert_eq!(rt.state.selected, 0);
    let grid_y = rt.find("emoji-grid-emoji-0").unwrap().1;

    send(&mut rt, with_mods(Key::Command('t'), ctrl()));
    assert_eq!(
        rt.state.emoji_menu,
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
    assert_eq!(rt.state.emoji_menu_index, 0);
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.emoji_menu_index, 1);
    assert_eq!(rt.state.emoji_category, crate::emoji::EmojiCategory::All);
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.emoji_menu, None);
    assert_eq!(rt.state.scope, Scope::Emoji, "Esc closes the menu first");
    assert_eq!(rt.state.emoji_category, crate::emoji::EmojiCategory::All);

    send(&mut rt, with_mods(Key::Command('t'), ctrl()));
    send(&mut rt, key(Key::Down));
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        rt.state.emoji_category,
        crate::emoji::EmojiCategory::SmileysPeople
    );
    assert_eq!(rt.state.emoji_menu, None);
    assert_eq!(
        rt.state.local.emoji_category,
        crate::emoji::EmojiCategory::SmileysPeople.index() as u8
    );

    tap_key(&mut rt, "emoji-category-button");
    assert!(rt.find("emoji-category-menu").is_some());
    tap_key(&mut rt, "emoji-category-2");
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.emoji_category,
        crate::emoji::EmojiCategory::AnimalsNature
    );
    assert_eq!(rt.state.emoji_menu, None);
    assert!(!rt.state.results.is_empty());
    assert!(rt.state.results.len() < crate::emoji::EMOJIS.len());

    tap_key(&mut rt, "emoji-category-button");
    send(&mut rt, key(Key::Down));
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        rt.state.emoji_category,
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
    let pinned_id = rt.state.results[0].id.clone();
    let ctrl_shift = Mods {
        ctrl: true,
        cmd: true,
        shift: true,
        ..Mods::NONE
    };
    send(&mut rt, with_mods(Key::Command('p'), ctrl_shift));
    assert!(rt.state.local.is_pinned(&pinned_id));
    assert!(rt.state.results[0].pinned);
    assert!(rt.state.visible);
    send(&mut rt, with_mods(Key::Command('p'), ctrl_shift));
    assert!(!rt.state.local.is_pinned(&pinned_id));
    send(&mut rt, with_mods(Key::Command('p'), ctrl_shift));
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
        s.list_scroll_measured = false;
        s.startup_warning = None;
        s.notice = None;
    });
    let base_viewport = view::list_scroll_metrics(&rt.state).1;
    rt.update(|s, _| {
        s.startup_warning = Some("Test warning".into());
        s.notice = Some(crate::model::Notice::info("Test notice"));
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
    let ctrl_shift = Mods {
        ctrl: true,
        cmd: true,
        shift: true,
        ..Mods::NONE
    };
    let base_id = rt.state.results[0].id.clone();
    assert_eq!(base_id, "emoji:1f44b");
    send(&mut rt, with_mods(Key::Command('p'), ctrl_shift));
    assert!(rt.state.local.is_pinned(&base_id));

    rt.update(|s, _| s.set_query_text("waving hand dark skin"));
    rt.frame(1.0 / 60.0);
    let variant_id = "emoji:1f44b-1f3ff";
    let variant_pos = rt
        .state
        .results
        .iter()
        .position(|row| row.id == variant_id)
        .expect("dark variant row");
    assert!(
        !rt.state.results[variant_pos].pinned,
        "pinning the base emoji must not mark a variant row pinned"
    );
    rt.update(|s, _| s.selected = variant_pos);
    send(&mut rt, with_mods(Key::Command('p'), ctrl_shift));
    assert!(rt.state.local.is_pinned(variant_id));
    assert!(
        rt.state
            .results
            .iter()
            .find(|row| row.id == variant_id)
            .is_some_and(|row| row.pinned)
    );
    send(&mut rt, with_mods(Key::Command('p'), ctrl_shift));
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
    let ch = match &rt.state.results[0].action {
        crate::model::Action::PasteEmoji { ch, .. } => ch.clone(),
        other => panic!("unexpected emoji action: {other:?}"),
    };
    let id = rt.state.results[0].id.clone();
    let ctrl_shift = Mods {
        ctrl: true,
        cmd: true,
        shift: true,
        ..Mods::NONE
    };
    send(&mut rt, with_mods(Key::Command('h'), ctrl_shift));
    assert!(!rt.state.local.is_hidden(&id));
    assert!(rt.state.visible);
    assert_eq!(rt.state.scope, Scope::Emoji);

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
    let default = rt.state.results[0].title.clone();
    assert!(default.contains("Waving Hand"));
    assert!(!default.contains("Skin Tone"));
    rt.update(|s, tx| s.set_emoji_skin_tone(5, tx));
    rt.frame(1.0 / 60.0);
    let dark = rt.state.results[0].title.clone();
    assert!(dark.contains("Dark Skin Tone"), "got {dark:?}");
    assert_eq!(rt.state.results[0].id, "emoji:1f44b");

    rt.update(|s, _| s.set_query_text("waving hand dark skin"));
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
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
    assert_eq!(rt.state.emoji_menu, Some(crate::emoji::EmojiDropdown::Tone));
    assert!(rt.find("emoji-tone-menu").is_some());
    assert!(rt.find("emoji-tone-5").is_some());
    assert_eq!(rt.state.emoji_menu_index, 0);
    for _ in 0..5 {
        send(&mut rt, key(Key::Down));
    }
    assert_eq!(rt.state.emoji_menu_index, 5);
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.emoji_menu, None);
    assert_eq!(rt.state.local.emoji_skin_tone, 5);
    assert!(rt.state.results[0].title.contains("Dark Skin Tone"));

    tap_key(&mut rt, "emoji-tone-button");
    assert!(rt.find("emoji-tone-menu").is_some());
    tap_key(&mut rt, "emoji-tone-0");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.local.emoji_skin_tone, 0);
    assert_eq!(rt.state.emoji_menu, None);

    rt.update(|s, tx| {
        s.local.emoji_skin_tone = 5;
        s.local.emoji_category = crate::emoji::EmojiCategory::AnimalsNature.index() as u8;
        s.local.patch_notes_seen_version = crate::model::APP_VERSION.to_owned();
        s.prepare_for_open(tx);
    });
    assert_eq!(
        rt.state.emoji_category,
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
        rt.state.emoji_menu,
        Some(crate::emoji::EmojiDropdown::Category)
    );
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.emoji_menu, None);
    assert_eq!(rt.state.scope, Scope::Emoji);

    send(&mut rt, with_mods(Key::Command('y'), ctrl()));
    assert_eq!(rt.state.emoji_menu, Some(crate::emoji::EmojiDropdown::Tone));
    assert!(rt.find("emoji-tone-menu").is_some());
    send(&mut rt, key(Key::Escape));

    tap_key(&mut rt, "emoji-tone-button");
    assert_eq!(rt.state.emoji_menu, Some(crate::emoji::EmojiDropdown::Tone));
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
    assert_eq!(rt.state.query.anchor, range.start);
    assert_eq!(rt.state.query.focus, range.end);
    assert_eq!(&rt.state.query.text[range], "runecall");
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
        s.file_clipboard = Some(crate::app::FileClipboard {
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
        s.file_clipboard = Some(crate::app::FileClipboard {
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
    assert!(rt.state.settings_window_open);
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
    assert!(rt.state.settings_window_open);
    assert_eq!(rt.state.subview, None);
    assert_eq!(rt.presented_focus_key(), Some("eval-save"));
    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.settings_window_open);
}

#[test]
fn stopwatch_and_pomodoro_ui_flows_start_and_hide() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "stopwatch");
    assert!(
        rt.state.results[0]
            .title
            .to_ascii_lowercase()
            .contains("stopwatch")
    );
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert!(rt.state.timers.stopwatch.running);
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
        s.clipboard.clear();
        s.set_scope(Scope::Clipboard, tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.results.is_empty());
    assert!(rt.find("clip-filter-bar").is_some());
    tap_key(&mut rt, "clip-filter-image");
    assert_eq!(rt.state.clip_filter, crate::model::ClipFilter::Image);
    assert!(rt.state.results.is_empty());
    assert!(
        rt.find("clip-filter-bar").is_some(),
        "empty filtered clipboard must keep the filter bar reachable"
    );
    tap_key(&mut rt, "clip-filter-all");
    assert_eq!(rt.state.clip_filter, crate::model::ClipFilter::All);
}

#[test]
fn subview_and_same_scope_switch_reset_action_panel_filter() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "visual");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(rt.state.panel_open);
    paste(&mut rt, "path");
    assert_eq!(rt.state.panel_filter.text, "path");
    assert_eq!(rt.state.panel_actions, vec![PanelAction::CopyPath]);

    rt.update(|s, tx| s.open_settings_window(None, tx));
    assert!(!rt.state.panel_open);
    assert!(rt.state.panel_filter.text.is_empty());
    assert_eq!(rt.state.panel_selected, 0);

    rt.update(|s, tx| {
        s.close_subview(tx);
        s.open_panel(tx);
        s.panel_filter = rune::TextEdit::new("path");
        s.on_panel_filter_changed(tx);
    });
    assert!(rt.state.panel_open);
    let scope = rt.state.scope;
    rt.update(|s, tx| s.set_scope(scope, tx));
    assert!(!rt.state.panel_open);
    assert!(rt.state.panel_filter.text.is_empty());
    assert_eq!(rt.state.panel_selected, 0);
    assert!(
        rt.state.panel_actions.len() > 1,
        "panel actions refresh after closing the filtered panel"
    );
}

#[test]
fn timer_action_ticks_other_timers_and_respects_frozen_clock() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.freeze_clock = false;
        s.timers = crate::timers::TimerState::default();
        let now = crate::app::now_unix();
        s.now = now;
        s.timer_last_tick = now.saturating_sub(10);
        let _active = s.timers.start_countdown("Active", 100, now);
        let paused = s.timers.start_countdown("Paused", 100, now).unwrap();
        assert!(s.timers.pause(&paused.id));
        s.run_timer_action(crate::timers::TimerAction::Resume { id: paused.id }, tx);
        let active = s
            .timers
            .timers
            .iter()
            .find(|timer| timer.label == "Active")
            .unwrap();
        assert!(
            active.remaining_secs <= 91,
            "elapsed seconds on other timers must not be dropped, got {}",
            active.remaining_secs
        );
        assert!(s.timer_last_tick >= now);

        s.freeze_clock = true;
        s.timer_last_tick = 123;
        let paused_id = s
            .timers
            .timers
            .iter()
            .find(|timer| timer.label == "Paused")
            .unwrap()
            .id
            .clone();
        s.run_timer_action(crate::timers::TimerAction::Pause { id: paused_id }, tx);
        assert_eq!(s.timer_last_tick, 123);
    });
}

#[test]
fn background_search_auto_close_restores_query_focus() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "visual");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(rt.state.panel_open);
    assert!(!rt.state.query.focused);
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
    assert!(!rt.state.panel_open);
    assert!(rt.state.query.focused);
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn clip_filter_closes_action_panel_and_restores_query_focus() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "cb ");
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(rt.state.panel_open);
    assert!(!rt.state.query.focused);
    rt.update(|s, tx| s.set_clip_filter(crate::model::ClipFilter::Files, tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.panel_open);
    assert!(rt.state.panel_filter.text.is_empty());
    assert!(rt.state.query.focused);
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn forced_live_eval_refresh_rejects_older_generation_responses() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.set_query_text("public ip");
        s.maybe_schedule_live_eval();
        let first_generation = s.live_eval_generation;
        assert!(s.live_eval.is_some());
        // Same-intent typing refresh keeps the generation so an in-flight request stays valid.
        s.maybe_schedule_live_eval();
        assert_eq!(s.live_eval_generation, first_generation);

        s.refresh_public_ip(tx);
        let refresh_generation = s.live_eval_generation;
        assert!(refresh_generation > first_generation);

        let stale = crate::eval::EvaluationResult::new(
            crate::eval::EvalModule::PublicIp,
            "public ip",
            "public ip",
            "198.51.100.1",
            "198.51.100.1",
            None,
            Vec::new(),
        );
        s.finish_live_eval(first_generation, "public ip".into(), Ok(stale), tx);
        assert!(
            s.live_eval
                .as_ref()
                .is_some_and(|result| result.is_loading()),
            "stale response must not overwrite the forced refresh placeholder"
        );
        let fresh =
            crate::eval::live::public_ip::parse_response("public ip", r#"{"ip":"203.0.113.7"}"#)
                .unwrap();
        s.finish_live_eval(refresh_generation, "public ip".into(), Ok(fresh), tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "203.0.113.7");
}

#[test]
fn live_sun_air_holiday_and_dns_cards_render_and_toggles_disable() {
    let (mut rt, _host) = runtime();

    rt.update(|s, tx| {
        s.set_query_text("sunrise in Tokyo");
        s.maybe_schedule_live_eval();
        assert!(
            s.live_eval
                .as_ref()
                .is_some_and(|e| { e.is_loading() && e.module == crate::eval::EvalModule::Sun })
        );
        let generation = s.live_eval_generation;
        let result = crate::eval::live::sun::parse_sun(
            "sunrise in Tokyo",
            "Tokyo, JP",
            r#"{"daily":{"sunrise":["2026-12-21T06:47"],"sunset":["2026-12-21T16:31"]}}"#,
            crate::eval::live::sun::SunKind::Sunrise,
        )
        .unwrap();
        s.finish_live_eval(generation, "sunrise in Tokyo".into(), Ok(result), tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "06:47");
    assert_eq!(
        rt.state.results[0].subtitle,
        "Tokyo, JP · sunrise · sunset 16:31"
    );

    rt.update(|s, tx| {
        s.set_query_text("aqi in London");
        s.maybe_schedule_live_eval();
        assert!(s.live_eval.as_ref().is_some_and(|e| {
            e.is_loading() && e.module == crate::eval::EvalModule::AirQuality
        }));
        let generation = s.live_eval_generation;
        let result = crate::eval::live::air_quality::parse_air_quality(
            "aqi in London",
            "London, GB",
            r#"{"current":{"us_aqi":33,"european_aqi":36,"pm2_5":8.3}}"#,
            crate::eval::live::air_quality::AirKind::Aqi,
        )
        .unwrap();
        s.finish_live_eval(generation, "aqi in London".into(), Ok(result), tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "33 · Good");

    rt.update(|s, tx| {
        s.set_query_text("uv in Lisbon");
        s.maybe_schedule_live_eval();
        assert!(
            s.live_eval
                .as_ref()
                .is_some_and(|e| { e.is_loading() && e.module == crate::eval::EvalModule::Uv })
        );
        let generation = s.live_eval_generation;
        let result = crate::eval::live::air_quality::parse_air_quality(
            "uv in Lisbon",
            "Lisbon, PT",
            r#"{"current":{"uv_index":6.6,"us_aqi":40}}"#,
            crate::eval::live::air_quality::AirKind::Uv,
        )
        .unwrap();
        s.finish_live_eval(generation, "uv in Lisbon".into(), Ok(result), tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "7 · High");

    rt.update(|s, tx| {
        s.set_query_text("holidays in Japan");
        s.maybe_schedule_live_eval();
        assert!(
            s.live_eval.as_ref().is_some_and(|e| {
                e.is_loading() && e.module == crate::eval::EvalModule::Holiday
            })
        );
        let generation = s.live_eval_generation;
        let country = crate::eval::live::holidays::country_for_code("JP").unwrap();
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        let result = crate::eval::live::holidays::parse_next_holiday(
            "holidays in Japan",
            country,
            r#"[{"date":"2027-01-01","name":"New Year's Day"}]"#,
            today,
        )
        .unwrap();
        s.finish_live_eval(generation, "holidays in Japan".into(), Ok(result), tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "1 Jan 2027 · New Year's Day");

    rt.update(|s, tx| {
        s.set_query_text("dns github.com");
        s.maybe_schedule_live_eval();
        assert!(
            s.live_eval
                .as_ref()
                .is_some_and(|e| { e.is_loading() && e.module == crate::eval::EvalModule::Dns })
        );
        let generation = s.live_eval_generation;
        let query = crate::eval::live::dns::parse_query("dns github.com").unwrap();
        let result = crate::eval::live::dns::parse_response(
            "dns github.com",
            &query,
            r#"{"Status":0,"Answer":[{"type":1,"data":"20.26.156.215"}]}"#,
        )
        .unwrap();
        s.finish_live_eval(generation, "dns github.com".into(), Ok(result), tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "20.26.156.215");

    rt.update(|s, _| {
        s.toggle_eval_flag("sun");
        s.toggle_eval_flag("air_quality");
        s.toggle_eval_flag("holidays");
        s.toggle_eval_flag("dns");
        assert!(!s.settings.evaluation.enable_sun);
        assert!(!s.settings.evaluation.enable_air_quality);
        assert!(!s.settings.evaluation.enable_holidays);
        assert!(!s.settings.evaluation.enable_dns);
    });
    rt.update(|s, _| {
        for query in ["sunrise", "aqi", "next bank holiday", "dns github.com"] {
            s.set_query_text(query);
            s.maybe_schedule_live_eval();
            assert!(
                s.live_eval.is_none(),
                "{query} must not schedule a live lookup when disabled"
            );
        }
    });
}

#[test]
fn appearance_and_theme_queries_open_the_appearance_tab() {
    for query in ["appearance", "theme", "themes"] {
        let (mut rt, _host) = runtime();
        paste(&mut rt, query);
        assert_eq!(rt.state.results[0].id, "builtin:appearance");
        assert_eq!(
            rt.state.results[0].action,
            crate::model::Action::Builtin(crate::model::BuiltinAction::OpenAppearance)
        );
        send(&mut rt, key(Key::Enter));
        rt.frame(1.0 / 60.0);
        assert!(rt.state.settings_window_open);
        assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Appearance);
        assert_eq!(rt.presented_focus_key(), Some("appearance-theme-warm"));
        for key in [
            "warm", "paper", "blush", "aero", "ocean", "violet", "rose", "forest", "oled",
        ] {
            assert!(
                rt.find(&format!("appearance-theme-{key}")).is_some(),
                "missing {key} theme card for query {query}"
            );
        }
    }
}

#[test]
fn guide_and_hotkey_queries_open_their_settings_tabs() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "help");
    assert_eq!(
        rt.state.results[0].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::OpenGuide)
    );
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.settings_window_open);
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Guide);
    assert_eq!(rt.presented_focus_key(), Some("guide-alias-cb"));

    let (mut rt, _host) = runtime();
    paste(&mut rt, "?");
    assert_eq!(rt.state.results[0].id, "builtin:guide");
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Guide);

    let (mut rt, _host) = runtime();
    paste(&mut rt, "hotkeys");
    assert_eq!(
        rt.state.results[0].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::OpenHotkeys)
    );
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.settings_window_open);
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Hotkeys);
    assert_eq!(rt.presented_focus_key(), Some("hotkey-main-record"));
    assert!(rt.find("hotkey-main").is_some());
    assert!(rt.find("hotkey-clipboard").is_some());
}

#[test]
fn hotkeys_tab_records_and_clears_entry_hotkeys() {
    let dir = tempfile::tempdir().unwrap();
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.paths.commands = Some(dir.path().join("commands.toml"));
        s.catalog.commands.push(CommandEntry {
            id: "cmd:deploy".into(),
            name: "Deploy".into(),
            subtitle: "Ship it".into(),
            keywords: vec!["deploy".into()],
            target: LaunchTarget::Url("https://example.com".into()),
            quicklink: None,
            hotkey: String::new(),
        });
        s.invalidate_snapshot();
    });
    rt.update(|s, tx| s.open_hotkeys(tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("hotkey-entry-cmd-deploy-record").is_some());

    rt.update(|_, tx| tx.focus("hotkey-entry-cmd-deploy-record", true));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.presented_focus_key(),
        Some("hotkey-entry-cmd-deploy-record")
    );
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        rt.state.recording_hotkey,
        Some(crate::model::HotkeyTarget::Entry("cmd:deploy".into()))
    );
    assert_eq!(
        rt.presented_focus_key(),
        Some("hotkey-entry-cmd-deploy-record")
    );
    send(
        &mut rt,
        with_mods(
            Key::Text("d".into()),
            Mods {
                ctrl: true,
                alt: true,
                ..Mods::NONE
            },
        ),
    );
    assert_eq!(
        rt.state.recording_hotkey, None,
        "notice={:?}",
        rt.state.notice
    );
    let deploy_hotkey = |rt: &Runtime<AppState>| {
        rt.state
            .catalog
            .commands
            .iter()
            .find(|command| command.id == "cmd:deploy")
            .unwrap()
            .hotkey
            .clone()
    };
    assert_eq!(deploy_hotkey(&rt), "ctrl+alt+d");
    assert_eq!(
        rt.presented_focus_key(),
        Some("hotkey-entry-cmd-deploy-record")
    );
    assert!(host.hotkey_updates().iter().any(|(target, chord)| {
        *target == crate::model::HotkeyTarget::Entry("cmd:deploy".into()) && chord == "ctrl+alt+d"
    }));
    let saved = std::fs::read_to_string(dir.path().join("commands.toml")).unwrap();
    assert!(saved.contains("hotkey = \"ctrl+alt+d\""), "{saved}");

    // Reject a chord already bound to the main hotkey.
    send(&mut rt, key(Key::Enter));
    send(
        &mut rt,
        with_mods(
            Key::Text(" ".into()),
            Mods {
                alt: true,
                ..Mods::NONE
            },
        ),
    );
    assert_eq!(deploy_hotkey(&rt), "ctrl+alt+d");
    assert!(
        rt.state
            .settings_notice
            .as_ref()
            .is_some_and(|notice| notice.tone == NoticeTone::Error)
    );
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.recording_hotkey, None);

    // Clear restores an unbound entry and persists the empty hotkey.
    rt.update(|_, tx| tx.focus("hotkey-entry-cmd-deploy-clear", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert!(deploy_hotkey(&rt).is_empty());
    assert_eq!(
        rt.presented_focus_key(),
        Some("hotkey-entry-cmd-deploy-record")
    );
    let saved = std::fs::read_to_string(dir.path().join("commands.toml")).unwrap();
    assert!(!saved.contains("hotkey ="), "{saved}");
}

#[test]
fn custom_hotkeys_sync_and_trigger_commands_snippets_and_quicklinks() {
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.catalog.commands.push(CommandEntry {
            id: "cmd:open".into(),
            name: "Open Example".into(),
            subtitle: String::new(),
            keywords: vec![],
            target: LaunchTarget::Url("https://example.com".into()),
            quicklink: None,
            hotkey: "ctrl+alt+o".into(),
        });
        s.catalog.commands.push(CommandEntry {
            id: "cmd:conflict".into(),
            name: "Conflict".into(),
            subtitle: String::new(),
            keywords: vec![],
            target: LaunchTarget::Url("https://example.org".into()),
            quicklink: None,
            hotkey: "ctrl+alt+o".into(),
        });
        s.catalog.commands.push(CommandEntry {
            id: "cmd:gh".into(),
            name: "GitHub Search".into(),
            subtitle: String::new(),
            keywords: vec!["gh".into()],
            target: LaunchTarget::Url("https://github.com/search?q={query}".into()),
            quicklink: Some(Quicklink {
                pattern: "gh {query}".into(),
                url_template: "https://github.com/search?q={query}".into(),
            }),
            hotkey: "ctrl+alt+g".into(),
        });
        s.catalog.snippets.push(crate::model::SnippetEntry {
            id: "snippet:sig".into(),
            name: "Sign off".into(),
            keyword: None,
            pattern: None,
            text: "Best,{cursor}".into(),
            hotkey: "ctrl+alt+s".into(),
        });
        s.sync_entry_hotkeys();
    });
    let updates = host.hotkey_updates();
    assert!(updates.iter().any(|(target, chord)| {
        *target == crate::model::HotkeyTarget::Entry("cmd:open".into()) && chord == "ctrl+alt+o"
    }));
    assert!(updates.iter().any(|(target, chord)| {
        *target == crate::model::HotkeyTarget::Entry("cmd:gh".into()) && chord == "ctrl+alt+g"
    }));
    assert!(updates.iter().any(|(target, chord)| {
        *target == crate::model::HotkeyTarget::Entry("snippet:sig".into()) && chord == "ctrl+alt+s"
    }));
    assert!(!updates.iter().any(|(target, _)| {
        *target == crate::model::HotkeyTarget::Entry("cmd:conflict".into())
    }));
    assert!(
        rt.state
            .entry_hotkey_issues
            .iter()
            .any(|issue| issue.contains("Conflict") && issue.contains("already bound"))
    );

    // Triggering a command launches it while hidden.
    rt.update(|s, tx| {
        if s.visible {
            s.hide(tx);
        }
        s.run_entry_hotkey("cmd:open", tx);
    });
    assert_eq!(
        host.launches().last().cloned(),
        Some(LaunchTarget::Url("https://example.com".into()))
    );
    assert_eq!(host.launch_restore_flags().last().copied(), Some(false));

    // Triggering a snippet pastes expanded text.
    rt.update(|s, tx| s.run_entry_hotkey("snippet:sig", tx));
    assert_eq!(host.copied().last().cloned().as_deref(), Some("Best,"));
    let pasted = host.pasted();
    assert!(
        pasted
            .last()
            .is_some_and(|(text, left)| text == "Best," && *left == 0)
    );
    assert_eq!(host.paste_restore_flags().last().copied(), Some(false));

    // Triggering a parameterised quicklink opens the overlay prefilled for its argument.
    rt.update(|s, tx| s.run_entry_hotkey("cmd:gh", tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.query.text, "gh ");
}

#[test]
fn hidden_hotkey_launch_refreshes_usage_timestamp() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.catalog.commands.push(CommandEntry {
            id: "cmd:clock".into(),
            name: "Clock Check".into(),
            subtitle: String::new(),
            keywords: vec![],
            target: LaunchTarget::Url("https://example.com".into()),
            quicklink: None,
            hotkey: String::new(),
        });
        s.invalidate_snapshot();
    });
    let before = crate::app::now_unix();
    rt.update(|s, tx| {
        if s.visible {
            s.hide(tx);
        }
        s.freeze_clock = false;
        s.now = before.saturating_sub(3600);
        s.run_entry_hotkey("cmd:clock", tx);
    });
    let entry = rt
        .state
        .usage
        .entries
        .get("cmd:clock")
        .expect("usage recorded");
    assert!(
        entry.last_used >= before,
        "stale last_used {} (expected >= {before})",
        entry.last_used
    );
}

#[test]
fn system_status_queries_render_and_refresh_from_the_host() {
    let (mut rt, host) = runtime();
    for (query, expected) in [
        ("battery", "82% · Charging"),
        ("disk", "C: · 211 GB free of 500 GB"),
        ("uptime", "3d 4h 12m"),
        ("local ip", "192.168.1.42"),
    ] {
        rt.update(|s, _| s.set_query_text(query));
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.results[0].title, expected, "query {query}");
    }
    rt.update(|s, _| s.set_query_text("disk"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results.len(), 2);
    assert_eq!(rt.state.results[1].title, "D: · 400 GB free of 1000 GB");

    let mut status = crate::system_status::sample();
    status.battery = crate::system_status::Field::Ready(None);
    status.local_ip = crate::system_status::Field::Unavailable("No network adapter".into());
    host.set_system_status(status);
    rt.update(|s, _| s.refresh_system_status());
    rt.update(|s, _| s.set_query_text("not a status query"));
    rt.update(|s, _| s.set_query_text("battery"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "No battery detected");
    rt.update(|s, _| s.set_query_text("not a status query"));
    rt.update(|s, _| s.set_query_text("local ip"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "Local IP unavailable");
}

#[test]
fn settings_ctrl_tab_cycles_sections_and_patch_notes_opens_from_sidebar() {
    let (mut rt, _host) = runtime();
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    assert!(rt.state.settings_window_open);
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::General);

    for expected in [
        crate::model::SettingsTab::Appearance,
        crate::model::SettingsTab::Hotkeys,
        crate::model::SettingsTab::Evaluation,
        crate::model::SettingsTab::Applications,
        crate::model::SettingsTab::Files,
        crate::model::SettingsTab::Commands,
        crate::model::SettingsTab::Plugins,
        crate::model::SettingsTab::Guide,
        crate::model::SettingsTab::Aliases,
        crate::model::SettingsTab::Diagnostics,
    ] {
        send(&mut rt, with_mods(Key::Tab, ctrl()));
        assert_eq!(rt.state.settings_tab, expected);
    }
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::General);
    assert_eq!(rt.presented_focus_key(), Some("toggle-startup"));

    // Reverse cycling wraps from General back to Diagnostics.
    let shift_ctrl = Mods {
        ctrl: true,
        cmd: true,
        shift: true,
        ..Mods::NONE
    };
    send(&mut rt, with_mods(Key::Tab, shift_ctrl));
    assert_eq!(
        rt.state.settings_tab,
        crate::model::SettingsTab::Diagnostics
    );
    assert_eq!(rt.presented_focus_key(), Some("settings-open-folder"));

    // Enter on the sidebar What's new action opens the modal and Esc returns focus to it.
    rt.update(|_, tx| tx.focus("settings-patch-notes", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.modal, Modal::PatchNotes);
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.modal, Modal::None);
    assert!(rt.state.settings_window_open);
    assert_eq!(rt.presented_focus_key(), Some("settings-patch-notes"));

    // Esc with no modal or form open closes the standalone window and summons the launcher.
    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.settings_window_open);
    assert!(rt.state.visible);
}

#[test]
fn patch_notes_search_builtin_opens_and_closes_from_query() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "patch notes");
    assert_eq!(rt.state.results[0].id, "builtin:patch-notes");
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, Modal::PatchNotes);
    assert_eq!(rt.presented_focus_key(), Some("patch-notes-dialog"));
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn folder_ctrl_tab_and_ctrl_shift_tab_drill_in_and_go_to_parent() {
    let dir = tempfile::tempdir().unwrap();
    let sub = dir.path().join("sub");
    std::fs::create_dir(&sub).unwrap();
    std::fs::write(sub.join("file.txt"), "hello").unwrap();
    let (mut rt, _host) = runtime();
    let before = crate::path_browse::dir_query(dir.path());
    let inside = crate::path_browse::dir_query(&sub);
    rt.update(|s, _| s.set_query_text(&before));
    rt.frame(1.0 / 60.0);
    assert!(matches!(
        rt.state.results.first().map(|row| &row.action),
        Some(crate::model::Action::BrowseFolder { .. })
    ));
    // Plain Tab is inert on a highlighted folder; Ctrl+Tab drills in.
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.state.scope, Scope::All);
    assert_eq!(rt.state.query.text, before);

    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.query.text, inside);
    assert!(
        rt.state
            .selected_row()
            .is_some_and(|row| matches!(row.action, crate::model::Action::OpenFile { .. })),
        "drilling in selects a file row, yet Ctrl+Shift+Tab should still go to the parent"
    );
    send(&mut rt, ctrl_shift_tab());
    assert_eq!(rt.state.query.text, before);
    let empty = dir.path().join("empty");
    std::fs::create_dir(&empty).unwrap();
    let empty_query = crate::path_browse::dir_query(&empty);
    rt.update(|s, _| s.set_query_text(&empty_query));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.is_path_browsing());
    send(&mut rt, ctrl_shift_tab());
    assert_eq!(rt.state.query.text, before);
}

#[test]
fn eval_setting_changes_reconcile_live_cards() {
    let (mut rt, _host) = runtime();
    let parsed_sun = || {
        crate::eval::live::sun::parse_sun(
            "sunrise",
            "Tokyo, JP",
            r#"{"daily":{"sunrise":["2026-12-21T06:47"],"sunset":["2026-12-21T16:31"]}}"#,
            crate::eval::live::sun::SunKind::Sunrise,
        )
        .unwrap()
    };
    rt.update(|s, tx| {
        s.set_query_text("sunrise");
        s.maybe_schedule_live_eval();
        assert!(
            s.live_eval
                .as_ref()
                .is_some_and(|e| e.is_loading() && e.module == crate::eval::EvalModule::Sun)
        );
        let generation = s.live_eval_generation;
        s.finish_live_eval(generation, "sunrise".into(), Ok(parsed_sun()), tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "06:47");

    // Disabling sun reconciles immediately, cancels in-flight generations, and drops the card.
    rt.update(|s, tx| {
        let stale_generation = s.live_eval_generation;
        s.toggle_eval_flag("sun");
        assert!(!s.settings.evaluation.enable_sun);
        assert!(s.live_eval.is_none());
        assert!(s.live_eval_intent.is_none());
        s.finish_live_eval(stale_generation, "sunrise".into(), Ok(parsed_sun()), tx);
        assert!(s.live_eval.is_none());
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.results.iter().all(|row| row.title != "06:47"));

    // Search rendering also gates a stale live card when its source is disabled.
    rt.update(|s, _| {
        s.live_eval = Some(parsed_sun());
        s.live_eval_intent = None;
        s.invalidate_snapshot();
        s.recompute(false);
    });
    assert!(rt.state.results.iter().all(|row| row.title != "06:47"));

    // Re-enabling schedules a fresh lookup; changing default_location forces another one.
    rt.update(|s, tx| {
        s.toggle_eval_flag("sun");
        assert!(s.settings.evaluation.enable_sun);
        assert!(s.live_eval.as_ref().is_some_and(|e| e.is_loading()));
        let generation = s.live_eval_generation;
        s.finish_live_eval(generation, "sunrise".into(), Ok(parsed_sun()), tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "06:47");
    let before_location_generation = rt.state.live_eval_generation;
    rt.update(|s, _| {
        s.eval_location_draft = rune::TextEdit::new("London");
        s.apply_eval_settings();
        assert_eq!(s.settings.evaluation.default_location, "London");
        assert!(s.live_eval_generation > before_location_generation);
        assert!(s.live_eval.as_ref().is_some_and(|e| e.is_loading()));
    });
}

#[test]
fn saving_library_entries_preserves_existing_hotkeys() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("commands.toml");
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.paths.commands = Some(path.clone());
        s.catalog
            .commands
            .retain(|c| c.id != "cmd:deploy" && c.id != "cmd:search");
        s.catalog.commands.push(CommandEntry {
            id: "cmd:deploy".into(),
            name: "Deploy".into(),
            subtitle: "Old".into(),
            keywords: vec!["deploy".into()],
            target: LaunchTarget::Url("https://example.com".into()),
            quicklink: None,
            hotkey: "ctrl+alt+d".into(),
        });
        s.catalog.commands.push(CommandEntry {
            id: "cmd:search".into(),
            name: "Search".into(),
            subtitle: "Old".into(),
            keywords: vec!["search".into()],
            target: LaunchTarget::Url("https://example.com".into()),
            quicklink: None,
            hotkey: "ctrl+alt+f".into(),
        });
        s.catalog.snippets.retain(|sn| sn.id != "snippet:signoff");
        s.catalog.snippets.push(crate::model::SnippetEntry {
            id: "snippet:signoff".into(),
            name: "Signoff".into(),
            keyword: None,
            pattern: None,
            text: "Old".into(),
            hotkey: "ctrl+alt+s".into(),
        });
        s.sync_entry_hotkeys();
    });

    rt.update(|s, tx| {
        s.lib_mode = crate::app::LibAddMode::Command;
        s.lib_name = rune::TextEdit::new("Deploy");
        s.lib_target = rune::TextEdit::new("https://example.org");
        s.lib_extra = rune::TextEdit::new("New subtitle");
        s.submit_library_form(tx);
        let command = s
            .catalog
            .commands
            .iter()
            .find(|c| c.id == "cmd:deploy")
            .unwrap();
        assert_eq!(command.subtitle, "New subtitle");
        assert_eq!(command.hotkey, "ctrl+alt+d");

        s.lib_mode = crate::app::LibAddMode::Quicklink;
        s.lib_name = rune::TextEdit::new("Search");
        s.lib_target = rune::TextEdit::new("https://example.org/?q={query}");
        s.lib_extra = rune::TextEdit::new("sr {query}");
        s.submit_library_form(tx);
        let command = s
            .catalog
            .commands
            .iter()
            .find(|c| c.id == "cmd:search")
            .unwrap();
        assert!(command.quicklink.is_some());
        assert_eq!(command.hotkey, "ctrl+alt+f");

        s.lib_mode = crate::app::LibAddMode::Snippet;
        s.lib_name = rune::TextEdit::new("Signoff");
        s.lib_target = rune::TextEdit::new("New text{cursor}");
        s.lib_extra = rune::TextEdit::new("sig");
        s.submit_library_form(tx);
        let snippet = s
            .catalog
            .snippets
            .iter()
            .find(|sn| sn.id == "snippet:signoff")
            .unwrap();
        assert_eq!(snippet.text, "New text{cursor}");
        assert_eq!(snippet.hotkey, "ctrl+alt+s");
    });

    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.contains("hotkey = \"ctrl+alt+d\""), "{saved}");
    assert!(saved.contains("hotkey = \"ctrl+alt+f\""), "{saved}");
    assert!(saved.contains("hotkey = \"ctrl+alt+s\""), "{saved}");
}

#[test]
fn clipboard_image_save_modal_validates_and_records_destination() {
    let dir = tempfile::tempdir().unwrap();
    let images = dir.path().join("images");
    std::fs::create_dir_all(&images).unwrap();
    let existing = dir.path().join("existing.png");
    std::fs::write(&existing, b"keep").unwrap();
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.clipboard_images = Some(images.clone());
        s.clipboard
            .replace_all(vec![crate::model::ClipEntry::from_image(
                "clip-img".into(),
                "img-test.png".into(),
                10,
                10,
                s.now,
            )]);
        s.set_scope(Scope::Clipboard, tx);
        s.set_query_text("");
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].id, "clip-img");
    rt.update(|s, tx| {
        assert!(s.open_panel(tx));
    });
    rt.frame(1.0 / 60.0);
    let save = rt
        .state
        .panel_actions
        .iter()
        .position(|action| *action == PanelAction::SaveImage)
        .expect("Save Image action");
    rt.update(|s, tx| s.activate_panel_index(save, tx));
    rt.frame(1.0 / 60.0);
    assert!(matches!(rt.state.modal, Modal::SaveImage { .. }));
    assert!(rt.find("save-input").is_some());
    assert!(rt.state.save_draft.text.ends_with(".png"));

    // Existing destinations, missing parents, and empty paths are rejected inline.
    rt.update(|s, _| s.save_draft = rune::TextEdit::new(existing.display().to_string()));
    rt.update(|s, tx| s.confirm_save_image(tx));
    assert!(
        rt.state
            .save_error
            .as_deref()
            .unwrap()
            .contains("already exists")
    );
    assert!(matches!(rt.state.modal, Modal::SaveImage { .. }));
    rt.update(|s, _| {
        s.save_draft = rune::TextEdit::new(
            dir.path()
                .join("missing")
                .join("shot.png")
                .display()
                .to_string(),
        );
    });
    rt.update(|s, tx| s.confirm_save_image(tx));
    assert!(
        rt.state
            .save_error
            .as_deref()
            .unwrap()
            .contains("does not exist")
    );
    rt.update(|s, _| s.save_draft = rune::TextEdit::new("   "));
    rt.update(|s, tx| s.confirm_save_image(tx));
    assert!(
        rt.state
            .save_error
            .as_deref()
            .unwrap()
            .contains("destination file path")
    );

    let dest = dir.path().join("shot.png");
    rt.update(|s, _| s.save_draft = rune::TextEdit::new(dest.display().to_string()));
    rt.update(|s, tx| s.confirm_save_image(tx));
    assert_eq!(rt.state.modal, Modal::None);
    assert!(rt.state.save_error.is_none());
    assert_eq!(
        host.saved_clipboard_images(),
        vec![(images.join("img-test.png"), dest)]
    );
    assert!(
        rt.state
            .notice
            .as_ref()
            .unwrap()
            .text
            .contains("Saved image to")
    );
}

#[test]
fn paste_stack_toggles_and_pastes_next_item_sequentially() {
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.clipboard.replace_all(vec![
            crate::model::ClipEntry::from_text("clip-a".into(), "first clip".into(), s.now),
            crate::model::ClipEntry::from_text("clip-b".into(), "second clip".into(), s.now - 10),
        ]);
        s.set_scope(Scope::Clipboard, tx);
        s.set_query_text("");
    });
    rt.frame(1.0 / 60.0);
    let toggle = |rt: &mut Runtime<AppState>| {
        rt.update(|s, tx| {
            assert!(s.open_panel(tx));
        });
        rt.frame(1.0 / 60.0);
        let index = rt
            .state
            .panel_actions
            .iter()
            .position(|action| *action == PanelAction::PasteStackToggle)
            .expect("paste stack toggle");
        rt.update(|s, tx| s.activate_panel_index(index, tx));
        rt.frame(1.0 / 60.0);
    };

    assert_eq!(rt.state.results[0].id, "clip-a");
    toggle(&mut rt);
    assert_eq!(rt.state.local.paste_stack, vec!["first clip"]);
    assert!(
        rt.state
            .notice
            .as_ref()
            .unwrap()
            .text
            .contains("Added to paste stack (1)")
    );

    // Same clip shows the remove label and removes it.
    rt.update(|s, _| {
        s.selected = s.results.iter().position(|row| row.id == "clip-a").unwrap();
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.panel_label(PanelAction::PasteStackToggle),
        "Remove from Paste Stack"
    );
    toggle(&mut rt);
    assert!(rt.state.local.paste_stack.is_empty());
    assert!(
        rt.state
            .notice
            .as_ref()
            .unwrap()
            .text
            .contains("Removed from paste stack")
    );

    // Re-add the first clip, then add the second clip.
    rt.update(|s, _| {
        s.selected = s.results.iter().position(|row| row.id == "clip-a").unwrap();
    });
    rt.frame(1.0 / 60.0);
    toggle(&mut rt);
    assert_eq!(rt.state.local.paste_stack, vec!["first clip"]);
    rt.update(|s, _| {
        s.selected = s.results.iter().position(|row| row.id == "clip-b").unwrap();
    });
    rt.frame(1.0 / 60.0);
    toggle(&mut rt);
    assert_eq!(
        rt.state.local.paste_stack,
        vec!["first clip", "second clip"]
    );

    // Clipboard scope now leads with the stack row.
    assert_eq!(rt.state.results[0].id, "paste-stack-next");
    assert_eq!(rt.state.results[0].title, "Paste Stack · 2 left");
    rt.update(|s, _| s.selected = 0);
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.copied(), vec!["first clip".to_owned()]);
    assert_eq!(host.pasted()[0].0, "first clip");
    assert_eq!(rt.state.local.paste_stack, vec!["second clip"]);
    assert!(!rt.state.visible);

    rt.update(|s, tx| {
        s.show(tx);
        s.set_scope(Scope::Clipboard, tx);
        s.set_query_text("");
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "Paste Stack · 1 left");
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.pasted()[1].0, "second clip");
    assert!(rt.state.local.paste_stack.is_empty());

    // The built-in command is discoverable and reports an empty stack.
    rt.update(|s, tx| {
        s.show(tx);
        s.set_scope(Scope::All, tx);
        s.set_query_text("paste stack");
    });
    rt.frame(1.0 / 60.0);
    let builtin = rt
        .state
        .results
        .iter()
        .position(|row| row.id == "builtin:paste-stack-next")
        .expect("paste stack builtin row");
    rt.update(|s, _| s.selected = builtin);
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.visible);
    assert!(
        rt.state
            .notice
            .as_ref()
            .unwrap()
            .text
            .contains("Paste stack is empty")
    );
}

#[test]
fn file_actions_duplicate_copy_contents_and_compress_zip() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.txt");
    let binary = dir.path().join("binary.bin");
    std::fs::write(&file, "hello file").unwrap();
    std::fs::write(&binary, [0u8, 1, 2, 3]).unwrap();
    let (mut rt, host) = runtime();

    let open_panel_on = |rt: &mut Runtime<AppState>, title: &str| {
        rt.update(|s, tx| {
            s.show(tx);
            s.set_query_text(&crate::path_browse::dir_query(dir.path()));
        });
        rt.frame(1.0 / 60.0);
        let index = rt
            .state
            .results
            .iter()
            .position(|row| row.title == title)
            .unwrap_or_else(|| panic!("row {title} not found"));
        rt.update(|s, _| s.selected = index);
        rt.frame(1.0 / 60.0);
        rt.update(|s, tx| {
            assert!(s.open_panel(tx));
        });
        rt.frame(1.0 / 60.0);
    };
    let activate = |rt: &mut Runtime<AppState>, action: PanelAction| {
        let index = rt
            .state
            .panel_actions
            .iter()
            .position(|candidate| *candidate == action)
            .unwrap_or_else(|| panic!("missing {action:?} in {:?}", rt.state.panel_actions));
        rt.update(|s, tx| s.activate_panel_index(index, tx));
        rt.frame(1.0 / 60.0);
    };

    // Copy File Contents copies UTF-8 text and rejects binary files.
    open_panel_on(&mut rt, "a.txt");
    assert!(rt.state.panel_actions.contains(&PanelAction::DuplicateFile));
    assert!(rt.state.panel_actions.contains(&PanelAction::CompressZip));
    activate(&mut rt, PanelAction::CopyFileContents);
    assert_eq!(host.copied(), vec!["hello file".to_owned()]);
    assert_eq!(host.huds().last().unwrap().0, "Copied file contents");
    assert!(!rt.state.visible);

    open_panel_on(&mut rt, "binary.bin");
    activate(&mut rt, PanelAction::CopyFileContents);
    assert!(rt.state.visible);
    assert!(
        rt.state
            .notice
            .as_ref()
            .unwrap()
            .text
            .contains("Binary files cannot be copied as text")
    );

    // Duplicate in place uses - Copy collision naming.
    open_panel_on(&mut rt, "a.txt");
    activate(&mut rt, PanelAction::DuplicateFile);
    assert_eq!(
        host.copied_paths(),
        vec![(file.clone(), dir.path().join("a - Copy.txt"))]
    );
    assert!(
        rt.state
            .notice
            .as_ref()
            .unwrap()
            .text
            .contains("Duplicated as \"a - Copy.txt\"")
    );

    // Compress to ZIP creates a real archive and avoids overwriting existing zips.
    open_panel_on(&mut rt, "a.txt");
    activate(&mut rt, PanelAction::CompressZip);
    let first_zip = dir.path().join("a.zip");
    assert_eq!(
        host.compressed_zips(),
        vec![(vec![file.clone()], first_zip.clone())]
    );
    assert!(first_zip.is_file());
    assert!(
        rt.state
            .notice
            .as_ref()
            .unwrap()
            .text
            .contains("Created \"a.zip\"")
    );

    open_panel_on(&mut rt, "a.txt");
    activate(&mut rt, PanelAction::CompressZip);
    let second_zip = dir.path().join("a (2).zip");
    assert_eq!(host.compressed_zips().last().unwrap().1, second_zip);
    assert!(second_zip.is_file());
}

#[test]
fn clock_reminders_create_list_cancel_and_fire_notifications() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "remind 17:00 standup");
    assert_eq!(rt.state.results[0].kind, RowKind::Timer);
    assert_eq!(rt.state.results[0].title, "Set reminder - standup");
    assert!(rt.state.results[0].subtitle.starts_with("17:00 - One-shot"));
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(rt.state.timers.reminders.len(), 1);
    let reminder = &rt.state.timers.reminders[0];
    assert_eq!(reminder.label, "standup");
    assert_eq!((reminder.hour, reminder.minute), (17, 0));
    assert_eq!(host.huds().last().unwrap().0, "Reminder set");
    assert!(host.huds().last().unwrap().1.contains("standup"));

    // Bare `remind` lists active reminders and Enter cancels the selected row.
    rt.update(|s, tx| {
        s.show(tx);
        s.set_query_text("remind");
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "standup at 17:00");
    assert!(rt.state.results[0].subtitle.starts_with("One-shot - "));
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.timers.reminders.is_empty());

    // Singular `reminder` shows the same command hint and creates reminders too.
    rt.update(|s, _| s.set_query_text("reminder"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].id, "reminder:help");
    assert_eq!(rt.state.results[0].title, "Set a reminder");
    rt.update(|s, _| s.set_query_text("reminder 17:00 standup"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "Set reminder - standup");

    // Repeating reminder row shows its schedule and persists when added.
    rt.update(|s, _| s.set_query_text("remind daily 09:00 meds"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.results[0].title, "Set reminder - meds");
    assert!(rt.state.results[0].subtitle.contains("Daily"));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.timers.reminders.len(), 1);
    assert_eq!(
        rt.state.timers.reminders[0].repeat,
        crate::timers::ReminderRepeat::Daily
    );

    // Due one-shot reminders notify once and are removed.
    let now = rt.state.now;
    rt.update(|s, _| {
        s.timers.reminders.clear();
        s.timers
            .add_reminder(
                crate::timers::ReminderSpec {
                    label: "ping".into(),
                    hour: 12,
                    minute: 0,
                    repeat: crate::timers::ReminderRepeat::Once,
                    due_unix: now + 60,
                    explicit_date: false,
                },
                now,
            )
            .unwrap();
        s.timers
            .add_reminder(
                crate::timers::ReminderSpec {
                    label: "daily ping".into(),
                    hour: 12,
                    minute: 0,
                    repeat: crate::timers::ReminderRepeat::Daily,
                    due_unix: now + 60,
                    explicit_date: false,
                },
                now,
            )
            .unwrap();
    });
    rt.update(|s, tx| {
        s.now = now + 60;
        s.advance_timers(0, tx);
    });
    let notifications = host.notifications();
    assert_eq!(notifications.len(), 2);
    assert_eq!(notifications[0].0, "Reminder");
    assert!(notifications[0].1.contains("ping"));
    assert_eq!(rt.state.timers.reminders.len(), 1);
    assert_eq!(rt.state.timers.reminders[0].label, "daily ping");
    assert!(rt.state.timers.reminders[0].due_unix > now + 60);
}

#[test]
fn backup_export_and_import_roundtrip_settings_commands_and_aliases() {
    use crate::model::BackupMode;
    let dir = tempfile::tempdir().unwrap();
    let settings_path = dir.path().join("config.toml");
    let commands_path = dir.path().join("commands.toml");
    let backup_path = dir.path().join("backup.json");
    let commands_toml = "[[commands]]\nname = \"Docs\"\naction = { type = \"url\", url = \"https://example.com\" }\n";
    std::fs::write(&commands_path, commands_toml).unwrap();
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.paths.settings = Some(settings_path.clone());
        s.paths.commands = Some(commands_path.clone());
        s.paths.state = Some(dir.path().join("state.json"));
        s.settings.evaluation.rem_base_px = 20.0;
        s.settings.reduced_motion = true;
        s.local.set_alias("app:visual-studio-code", "v");
        s.local.paste_stack = vec!["keep stack".into()];
        s.shortcuts_ready = true;
    });

    rt.update(|s, tx| s.open_backup_modal(BackupMode::Export, tx));
    assert!(matches!(
        rt.state.modal,
        Modal::Backup {
            mode: BackupMode::Export
        }
    ));
    assert!(rt.state.backup_draft.text.ends_with(".json"));
    rt.update(|s, _| s.backup_draft = rune::TextEdit::new(backup_path.display().to_string()));
    rt.update(|s, tx| s.confirm_backup(tx));
    assert_eq!(rt.state.modal, Modal::None);
    assert!(backup_path.is_file());
    assert!(
        rt.state
            .settings_notice
            .as_ref()
            .unwrap()
            .text
            .contains("Exported backup")
    );
    let exported = std::fs::read_to_string(&backup_path).unwrap();
    let bundle: serde_json::Value = serde_json::from_str(&exported).unwrap();
    assert_eq!(bundle["version"], 1);
    assert_eq!(bundle["commands_toml"], commands_toml);
    assert_eq!(bundle["aliases"]["app:visual-studio-code"], "v");

    // Exporting over an existing file is rejected inline.
    rt.update(|s, tx| s.open_backup_modal(BackupMode::Export, tx));
    rt.update(|s, _| s.backup_draft = rune::TextEdit::new(backup_path.display().to_string()));
    rt.update(|s, tx| s.confirm_backup(tx));
    assert!(
        rt.state
            .backup_error
            .as_deref()
            .unwrap()
            .contains("already exists")
    );
    assert!(matches!(rt.state.modal, Modal::Backup { .. }));
    rt.update(|s, tx| s.cancel_modal(tx));

    // Mutate everything, then import the backup and confirm.
    rt.update(|s, _| {
        s.settings.evaluation.rem_base_px = 16.0;
        s.settings.reduced_motion = false;
        s.settings.hotkey = "ctrl+alt+space".into();
        s.catalog.commands.clear();
        s.local.aliases.clear();
        s.catalog.issues = vec!["old issue".into()];
    });
    rt.update(|s, tx| s.open_backup_modal(BackupMode::Import, tx));
    rt.update(|s, _| s.backup_draft = rune::TextEdit::new(backup_path.display().to_string()));
    rt.update(|s, tx| s.confirm_backup(tx));
    assert!(matches!(rt.state.modal, Modal::ConfirmImportBackup { .. }));
    assert!(
        rt.state.catalog.commands.is_empty(),
        "not applied before confirm"
    );
    rt.update(|s, tx| s.confirm_import_backup(tx));
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(rt.state.settings.evaluation.rem_base_px, 20.0);
    assert!(rt.state.settings.reduced_motion);
    assert_eq!(rt.state.catalog.commands.len(), 1);
    assert_eq!(rt.state.catalog.commands[0].name, "Docs");
    assert!(rt.state.catalog.issues.is_empty());
    assert_eq!(
        rt.state
            .local
            .aliases
            .get("app:visual-studio-code")
            .map(String::as_str),
        Some("v")
    );
    assert_eq!(rt.state.local.paste_stack, vec!["keep stack"]);
    assert!(
        std::fs::read_to_string(&settings_path)
            .unwrap()
            .contains("rem_base_px = 20")
    );
    assert_eq!(
        std::fs::read_to_string(&commands_path).unwrap(),
        commands_toml
    );
    assert!(host.hotkey_updates().iter().any(|(target, chord)| {
        *target == crate::model::HotkeyTarget::Main && chord == "alt+space"
    }));
    assert_eq!(rt.state.settings.hotkey, "alt+space");
    assert!(
        rt.state
            .settings_notice
            .as_ref()
            .unwrap()
            .text
            .contains("Imported settings, 1 commands, 0 snippets, and 1 aliases")
    );

    // Invalid backup files are rejected inline before any confirmation.
    let bad = dir.path().join("bad.json");
    std::fs::write(&bad, "not json").unwrap();
    rt.update(|s, tx| s.open_backup_modal(BackupMode::Import, tx));
    rt.update(|s, _| s.backup_draft = rune::TextEdit::new(bad.display().to_string()));
    rt.update(|s, tx| s.confirm_backup(tx));
    assert!(matches!(rt.state.modal, Modal::Backup { .. }));
    assert!(
        rt.state
            .backup_error
            .as_deref()
            .unwrap()
            .contains("Invalid backup")
    );
    rt.update(|s, tx| s.cancel_modal(tx));
}

#[test]
fn backup_export_validates_commands_and_import_rolls_back_config_failure() {
    use crate::model::{BackupMode, Settings};
    let dir = tempfile::tempdir().unwrap();
    let settings_path = dir.path().join("config.toml");
    let commands_path = dir.path().join("commands.toml");
    let backup_path = dir.path().join("backup.json");
    std::fs::write(
        &commands_path,
        "[[commands]]\nname = \"Bad\"\naction = { type = \"url\", url = \"ftp://example.com\" }\n",
    )
    .unwrap();
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.paths.settings = Some(settings_path.clone());
        s.paths.commands = Some(commands_path.clone());
    });

    // Export refuses to create a bundle that import would reject.
    rt.update(|s, tx| s.open_backup_modal(BackupMode::Export, tx));
    rt.update(|s, _| s.backup_draft = rune::TextEdit::new(backup_path.display().to_string()));
    rt.update(|s, tx| s.confirm_backup(tx));
    assert!(matches!(rt.state.modal, Modal::Backup { .. }));
    assert!(
        rt.state
            .backup_error
            .as_deref()
            .unwrap()
            .contains("commands.toml has errors")
    );
    assert!(!backup_path.exists());
    rt.update(|s, tx| s.cancel_modal(tx));

    // A commands.toml write failure rolls back the just-written config.toml.
    let valid_commands = "[[commands]]\nname = \"Docs\"\naction = { type = \"url\", url = \"https://example.com\" }\n";
    let bundle = crate::backup::build_bundle(
        &Settings {
            hotkey: "ctrl+alt+space".into(),
            ..Settings::default()
        },
        valid_commands,
        &std::collections::BTreeMap::new(),
    );
    std::fs::write(
        &backup_path,
        crate::backup::serialize_bundle(&bundle).unwrap(),
    )
    .unwrap();
    let old_config = "hotkey = \"alt+space\"\n";
    std::fs::write(&settings_path, old_config).unwrap();
    let blocked_commands = dir.path().join("commands-blocked");
    std::fs::create_dir_all(&blocked_commands).unwrap();
    rt.update(|s, _| s.paths.commands = Some(blocked_commands));
    rt.update(|s, tx| s.open_backup_modal(BackupMode::Import, tx));
    rt.update(|s, _| s.backup_draft = rune::TextEdit::new(backup_path.display().to_string()));
    rt.update(|s, tx| s.confirm_backup(tx));
    assert!(matches!(rt.state.modal, Modal::ConfirmImportBackup { .. }));
    rt.update(|s, tx| s.confirm_import_backup(tx));
    assert_eq!(rt.state.modal, Modal::None);
    assert!(
        rt.state
            .settings_notice
            .as_ref()
            .unwrap()
            .text
            .contains("Could not write commands.toml")
    );
    assert_eq!(
        std::fs::read_to_string(&settings_path).unwrap(),
        old_config,
        "config.toml must be restored when commands.toml cannot be written"
    );
    assert_eq!(rt.state.settings.hotkey, "alt+space");
}

#[test]
fn reminders_refresh_preview_and_reschedule_stale_implicit_specs() {
    let (mut rt, _host) = runtime();
    let now = crate::fixtures::NOW;
    rt.update(|s, tx| {
        s.now = now;
        s.run_timer_action(
            crate::timers::TimerAction::AddReminder {
                spec: crate::timers::ReminderSpec {
                    label: "late".into(),
                    hour: 9,
                    minute: 0,
                    repeat: crate::timers::ReminderRepeat::Once,
                    due_unix: now - 5,
                    explicit_date: false,
                },
            },
            tx,
        );
    });
    assert_eq!(rt.state.timers.reminders.len(), 1);
    assert!(rt.state.timers.reminders[0].due_unix > now);

    rt.update(|s, tx| {
        s.show(tx);
        s.now = now;
        s.run_timer_action(
            crate::timers::TimerAction::AddReminder {
                spec: crate::timers::ReminderSpec {
                    label: "past".into(),
                    hour: 9,
                    minute: 0,
                    repeat: crate::timers::ReminderRepeat::Once,
                    due_unix: now - 5,
                    explicit_date: true,
                },
            },
            tx,
        );
    });
    assert!(rt.state.timers.reminders.iter().all(|r| r.label != "past"));
    assert!(rt.state.notice.as_ref().unwrap().text.contains("past"));

    // An open `remind` compose row refreshes its due time as the clock advances.
    rt.update(|s, tx| {
        s.timers.reminders.clear();
        s.show(tx);
        s.now = now;
        s.set_query_text("remind 17:00 standup");
    });
    rt.frame(1.0 / 60.0);
    let due_before = match &rt.state.results[0].action {
        crate::model::Action::Timer(crate::timers::TimerAction::AddReminder { spec }) => {
            spec.due_unix
        }
        other => panic!("unexpected action {other:?}"),
    };
    rt.update(|s, tx| {
        s.now = due_before + 1;
        s.advance_timers(0, tx);
    });
    rt.frame(1.0 / 60.0);
    let due_after = match &rt.state.results[0].action {
        crate::model::Action::Timer(crate::timers::TimerAction::AddReminder { spec }) => {
            spec.due_unix
        }
        other => panic!("unexpected action {other:?}"),
    };
    assert!(due_after > due_before + 1);
}

#[test]
fn backup_import_refreshes_changed_live_eval_cards() {
    use crate::model::{BackupMode, Settings};
    let dir = tempfile::tempdir().unwrap();
    let settings_path = dir.path().join("config.toml");
    let commands_path = dir.path().join("commands.toml");
    let backup_path = dir.path().join("backup.json");
    std::fs::write(&commands_path, "").unwrap();
    let bundle = crate::backup::build_bundle(
        &Settings {
            evaluation: crate::eval::EngineConfig {
                default_location: "NewPlace".into(),
                ..Default::default()
            },
            ..Settings::default()
        },
        "",
        &std::collections::BTreeMap::new(),
    );
    std::fs::write(
        &backup_path,
        crate::backup::serialize_bundle(&bundle).unwrap(),
    )
    .unwrap();
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.paths.settings = Some(settings_path.clone());
        s.paths.commands = Some(commands_path.clone());
        s.settings.evaluation.default_location = "OldPlace".into();
        s.query = rune::TextEdit::new("weather");
        s.live_eval_intent = Some(crate::eval::live::LiveIntent::Weather {
            city: String::new(),
        });
        s.live_eval = Some(crate::eval::EvaluationResult::new(
            crate::eval::EvalModule::Weather,
            "weather",
            "OldPlace",
            "Old weather",
            "Old weather",
            None,
            Vec::new(),
        ));
    });
    rt.update(|s, tx| s.open_backup_modal(BackupMode::Import, tx));
    rt.update(|s, _| s.backup_draft = rune::TextEdit::new(backup_path.display().to_string()));
    rt.update(|s, tx| s.confirm_backup(tx));
    rt.update(|s, tx| s.confirm_import_backup(tx));
    assert_eq!(rt.state.settings.evaluation.default_location, "NewPlace");
    let refreshed = rt
        .state
        .live_eval
        .as_ref()
        .expect("live eval should be rescheduled");
    assert_ne!(refreshed.formatted_output, "Old weather");
    assert!(refreshed.is_loading());
}

#[test]
fn appearance_tab_updates_theme_and_persists_settings() {
    let dir = tempfile::tempdir().unwrap();
    let settings_path = dir.path().join("config.toml");
    let (mut rt, _host) = runtime();
    rt.update(|s, _| s.paths.settings = Some(settings_path.clone()));
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Appearance);
    assert_eq!(rt.presented_focus_key(), Some("appearance-theme-warm"));
    assert_eq!(theme::accent(), theme::ORANGE);
    assert_eq!(theme::panel_opacity_percent(), 92);
    assert_eq!(theme::font_scale_percent(), 100);
    assert!(theme::acrylic_enabled());

    rt.update(|s, tx| s.set_theme_preset("ocean", tx));
    assert_eq!(rt.state.settings.theme, "ocean");
    assert_eq!(theme::accent(), theme::ThemePreset::Ocean.palette().accent);
    rt.update(|s, tx| s.set_theme_preset("green", tx));
    assert_eq!(rt.state.settings.theme, "forest");
    assert_eq!(theme::accent(), theme::ThemePreset::Forest.palette().accent);
    rt.update(|s, tx| s.set_theme_preset("paper", tx));
    assert_eq!(rt.state.settings.theme, "paper");
    assert!(theme::theme_is_light());
    assert!(!theme::acrylic_enabled());
    assert!(theme::ink().r < 0.1, "Paper should use dark ink");
    assert!(
        theme::panel_tint().r > 0.7,
        "Paper should use a light panel"
    );
    rt.update(|s, tx| s.set_theme_preset("petal", tx));
    assert_eq!(rt.state.settings.theme, "blush");
    assert!(theme::theme_is_light());
    assert!(!theme::acrylic_enabled());
    assert!(theme::ink().r < 0.1, "Blush should use dark ink");
    assert!(
        theme::panel_tint().r > 0.7,
        "Blush should use a light pink panel"
    );
    rt.update(|s, tx| s.set_theme_preset("frutiger aero", tx));
    assert_eq!(rt.state.settings.theme, "aero");
    assert!(theme::theme_is_light());
    assert!(!theme::acrylic_enabled());
    assert!(theme::animated_backdrop_enabled());
    assert!(theme::ink().r < 0.1, "Frutiger Aero should use dark ink");
    assert!(
        theme::panel_tint().b > 0.7,
        "Frutiger Aero should use a light aqua panel"
    );
    rt.update(|s, tx| s.set_theme_preset("paper", tx));
    rt.update(|s, tx| {
        s.panel_opacity_draft = rune::TextEdit::new("93");
        s.commit_appearance_field(crate::app::AppearanceField::PanelOpacity, tx);
    });
    assert_eq!(rt.state.settings.panel_opacity, 93);
    assert_eq!(theme::panel_opacity_percent(), 93);
    rt.update(|s, tx| {
        s.font_scale_draft = rune::TextEdit::new("101");
        s.commit_appearance_field(crate::app::AppearanceField::FontScale, tx);
    });
    assert_eq!(rt.state.settings.font_scale, 101);
    assert_eq!(theme::font_scale_percent(), 101);

    // Acrylic is a no-op on light themes and preserves the stored dark-theme preference.
    rt.update(|s, tx| s.toggle_acrylic_material(tx));
    assert!(rt.state.settings.acrylic_material);
    assert!(!theme::acrylic_enabled());
    assert!(rt.state.notice.is_none());

    // Back on a dark theme the toggle updates the setting again.
    rt.update(|s, tx| s.set_theme_preset("ocean", tx));
    rt.update(|s, tx| s.toggle_acrylic_material(tx));
    assert!(!rt.state.settings.acrylic_material);
    assert!(!theme::acrylic_enabled());
    rt.update(|s, tx| s.set_theme_preset("paper", tx));
    assert!(rt.state.notice.is_none());

    let saved = std::fs::read_to_string(&settings_path).unwrap();
    assert!(saved.contains("theme = \"paper\""), "{saved}");
    assert!(saved.contains("panel_opacity = 93"), "{saved}");
    assert!(saved.contains("font_scale = 101"), "{saved}");
    assert!(saved.contains("acrylic_material = false"), "{saved}");

    // Numeric commits clamp at the supported bounds and Defaults restores both values.
    rt.update(|s, tx| {
        s.panel_opacity_draft = rune::TextEdit::new("0");
        s.commit_appearance_field(crate::app::AppearanceField::PanelOpacity, tx);
    });
    assert_eq!(rt.state.settings.panel_opacity, 60);
    rt.update(|s, tx| {
        s.panel_opacity_draft = rune::TextEdit::new("999");
        s.commit_appearance_field(crate::app::AppearanceField::PanelOpacity, tx);
    });
    assert_eq!(rt.state.settings.panel_opacity, 100);
    rt.update(|s, tx| {
        s.font_scale_draft = rune::TextEdit::new("0");
        s.commit_appearance_field(crate::app::AppearanceField::FontScale, tx);
    });
    assert_eq!(rt.state.settings.font_scale, 80);
    rt.update(|s, tx| {
        s.font_scale_draft = rune::TextEdit::new("999");
        s.commit_appearance_field(crate::app::AppearanceField::FontScale, tx);
    });
    assert_eq!(rt.state.settings.font_scale, 120);
    // A font_scale loaded from config above the UI ceiling clamps when committed.
    rt.update(|s, _| {
        s.settings.font_scale = 140;
        s.sync_appearance_drafts();
    });
    assert_eq!(rt.state.font_scale_draft.text, "140");
    rt.update(|s, tx| s.commit_appearance_field(crate::app::AppearanceField::FontScale, tx));
    assert_eq!(rt.state.settings.font_scale, 120);
    rt.update(|s, tx| s.reset_appearance_sizes(tx));
    assert_eq!(rt.state.settings.panel_opacity, 92);
    assert_eq!(rt.state.settings.font_scale, 100);
    assert_eq!(theme::panel_opacity_percent(), 92);
    assert_eq!(theme::font_scale_percent(), 100);
    let saved = std::fs::read_to_string(&settings_path).unwrap();
    assert!(saved.contains("panel_opacity = 92"), "{saved}");
    assert!(saved.contains("font_scale = 100"), "{saved}");

    theme::set_appearance("warm", 92, 100, true);
}

#[test]
fn appearance_number_fields_commit_on_tab_and_ignore_invalid_input() {
    use crate::app::AppearanceField;
    let dir = tempfile::tempdir().unwrap();
    let settings_path = dir.path().join("config.toml");
    let (mut rt, _host) = runtime();
    rt.update(|s, _| s.paths.settings = Some(settings_path));
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Appearance);

    rt.update(|_, tx| tx.focus("appearance-panel-opacity-input", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Text("7".into())));
    assert_eq!(rt.state.panel_opacity_draft.text, "7");
    assert_eq!(rt.state.settings.panel_opacity, 92);
    // Tab blurs the opacity field, which clamps and commits the draft, then focuses font scale.
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.state.settings.panel_opacity, 60);
    assert_eq!(rt.state.panel_opacity_draft.text, "60");
    assert_eq!(
        rt.presented_focus_key(),
        Some("appearance-font-scale-input")
    );
    assert!(rt.state.appearance_field_active(AppearanceField::FontScale));
    assert_eq!(rt.state.settings.font_scale, 100);

    // Non-digits are rejected while editing; an emptied draft restores the previous value on Enter.
    send(&mut rt, key(Key::Text("x".into())));
    send(&mut rt, key(Key::Text("+".into())));
    assert_eq!(rt.state.font_scale_draft.text, "100");
    assert_eq!(rt.state.settings.font_scale, 100);
    send(&mut rt, key(Key::Backspace));
    assert_eq!(rt.state.font_scale_draft.text, "");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.font_scale_draft.text, "100");
    assert_eq!(rt.state.settings.font_scale, 100);

    theme::set_appearance("warm", 92, 100, true);
}

#[test]
fn appearance_number_fields_pointer_focus_types_to_replace() {
    let (mut rt, _host) = runtime();
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Appearance);

    for _ in 0..4 {
        rt.wheel(600.0, 300.0, -240.0);
        rt.frame(1.0 / 60.0);
    }
    for _ in 0..30 {
        if !rt.frame(1.0 / 60.0) {
            break;
        }
    }
    let rect = rt
        .presented("appearance-panel-opacity-input")
        .expect("opacity input laid out")
        .0;
    let (cx, cy) = (rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5);
    rt.pointer_move(cx, cy);
    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    rt.frame(1.0 / 60.0);
    assert_eq!(
        (
            rt.state.panel_opacity_draft.anchor,
            rt.state.panel_opacity_draft.focus
        ),
        (0, 2),
        "clicking a percentage field keeps the whole value selected"
    );
    send(&mut rt, key(Key::Text("8".into())));
    assert_eq!(rt.state.panel_opacity_draft.text, "8");
    send(&mut rt, key(Key::Text("0".into())));
    assert_eq!(rt.state.panel_opacity_draft.text, "80");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.settings.panel_opacity, 80);

    theme::set_appearance("warm", 92, 100, true);
}

#[test]
fn appearance_number_fields_edit_at_caret_after_selection_change() {
    let (mut rt, _host) = runtime();
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Appearance);

    rt.update(|_, tx| tx.focus("appearance-panel-opacity-input", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Text("8".into())));
    send(&mut rt, key(Key::Text("0".into())));
    assert_eq!(rt.state.panel_opacity_draft.text, "80");
    send(&mut rt, key(Key::Left));
    send(&mut rt, key(Key::Text("1".into())));
    assert_eq!(
        rt.state.panel_opacity_draft.text, "810",
        "after moving the caret, digits insert at the caret instead of appending"
    );
    assert_eq!(
        (
            rt.state.panel_opacity_draft.anchor,
            rt.state.panel_opacity_draft.focus
        ),
        (2, 2)
    );

    theme::set_appearance("warm", 92, 100, true);
}

#[test]
fn settings_focus_reveal_keeps_bottom_actions_clear_of_the_fade() {
    let (mut rt, _host) = runtime();
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    settle(&mut rt);
    assert!(rt.state.settings_window_open);
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::General);

    let mut reached_import = false;
    for _ in 0..40 {
        if rt.presented_focus_key() == Some("settings-import") {
            reached_import = true;
            break;
        }
        send(&mut rt, key(Key::Tab));
    }
    assert!(reached_import, "Tab should reach the Import action");
    for _ in 0..90 {
        if !rt.frame(1.0 / 60.0) {
            break;
        }
    }
    assert_eq!(rt.presented_focus_key(), Some("settings-import"));
    let button = rt
        .presented("settings-import")
        .expect("import button laid out")
        .0;
    let scroll = rt
        .presented("settings-scroll")
        .expect("settings scroll laid out")
        .0;
    let visible_bottom = scroll[1] + scroll[3];
    assert!(
        button[1] + button[3] <= visible_bottom - 12.0,
        "focused bottom action {}..{} must stay clear of the bottom fade ending at {visible_bottom}",
        button[1],
        button[1] + button[3]
    );
    rt.update(|_, tx| tx.scroll_to_instant("settings-scroll", 0.0, 9999.0));
    settle(&mut rt);
    assert!(
        !rt.state.settings_fades.bottom,
        "bottom fade should turn off at the end of the pane (offset={}, max={})",
        rt.state.settings_scroll_offset, rt.state.settings_scroll_max
    );
}

#[test]
fn appearance_number_fields_type_to_replace_and_commit() {
    use crate::app::AppearanceField;
    let dir = tempfile::tempdir().unwrap();
    let settings_path = dir.path().join("config.toml");
    let (mut rt, _host) = runtime();
    rt.update(|s, _| s.paths.settings = Some(settings_path.clone()));
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Appearance);
    assert!(rt.find("appearance-panel-opacity-dec").is_none());
    assert!(rt.find("appearance-panel-opacity-inc").is_none());
    assert!(rt.find("appearance-font-scale-dec").is_none());
    assert!(rt.find("appearance-font-scale-inc").is_none());

    // Focusing selects the whole value; the next digit replaces it, further digits append.
    rt.update(|_, tx| tx.focus("appearance-panel-opacity-input", true));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.panel_opacity_draft.text, "92");
    assert_eq!(
        (
            rt.state.panel_opacity_draft.anchor,
            rt.state.panel_opacity_draft.focus
        ),
        (0, 2)
    );
    assert!(
        rt.state
            .appearance_field_active(AppearanceField::PanelOpacity)
    );
    send(&mut rt, key(Key::Text("8".into())));
    assert_eq!(rt.state.panel_opacity_draft.text, "8");
    assert_eq!(
        rt.state.settings.panel_opacity, 92,
        "typing does not apply until Enter"
    );
    send(&mut rt, key(Key::Text("0".into())));
    assert_eq!(rt.state.panel_opacity_draft.text, "80");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.settings.panel_opacity, 80);
    assert_eq!(rt.state.panel_opacity_draft.text, "80");
    assert!(
        !rt.state
            .appearance_field_active(AppearanceField::PanelOpacity)
    );
    assert_eq!(
        crate::config::load_settings(&settings_path, &mut Vec::new()).panel_opacity,
        80
    );

    // Editing again replaces the entire locked value again.
    send(&mut rt, key(Key::Text("9".into())));
    assert_eq!(rt.state.panel_opacity_draft.text, "9");
    send(&mut rt, key(Key::Text("5".into())));
    assert_eq!(rt.state.panel_opacity_draft.text, "95");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.settings.panel_opacity, 95);

    // Font scale uses the same type-to-replace flow and clamps to 80..120 on Enter.
    rt.update(|_, tx| tx.focus("appearance-font-scale-input", true));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.font_scale_draft.text, "100");
    assert_eq!(
        (
            rt.state.font_scale_draft.anchor,
            rt.state.font_scale_draft.focus
        ),
        (0, 3)
    );
    send(&mut rt, key(Key::Text("8".into())));
    assert_eq!(rt.state.font_scale_draft.text, "8");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.settings.font_scale, 80);
    assert_eq!(theme::font_scale_percent(), 80);
    assert_eq!(rt.state.font_scale_draft.text, "80");

    send(&mut rt, key(Key::Text("9".into())));
    send(&mut rt, key(Key::Text("9".into())));
    send(&mut rt, key(Key::Text("9".into())));
    assert_eq!(rt.state.font_scale_draft.text, "999");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.settings.font_scale, 120);
    assert_eq!(rt.state.font_scale_draft.text, "120");

    // Clearing the draft and committing restores the previous value; Escape cancels edits.
    send(&mut rt, key(Key::Backspace));
    assert_eq!(rt.state.font_scale_draft.text, "");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.settings.font_scale, 120);
    assert_eq!(rt.state.font_scale_draft.text, "120");
    send(&mut rt, key(Key::Text("1".into())));
    assert_eq!(rt.state.font_scale_draft.text, "1");
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.font_scale_draft.text, "120");
    assert_eq!(rt.state.settings.font_scale, 120);

    tap_key(&mut rt, "appearance-defaults");
    assert_eq!(rt.state.settings.panel_opacity, 92);
    assert_eq!(rt.state.settings.font_scale, 100);
    assert_eq!(rt.state.panel_opacity_draft.text, "92");
    assert_eq!(rt.state.font_scale_draft.text, "100");
    assert_eq!(rt.presented_focus_key(), Some("appearance-defaults"));
    assert!(rt.state.settings_window_open);

    theme::set_appearance("warm", 92, 100, true);
}

#[test]
fn onboarding_walkthrough_navigates_and_finishes() {
    let dir = tempfile::tempdir().unwrap();
    let state_path = dir.path().join("state.json");
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.paths.state = Some(state_path.clone());
        s.local_writable = true;
        s.local.onboarding_complete = Some(false);
        s.show_onboarding = true;
    });
    rt.update(|s, tx| s.hide(tx));
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, Modal::Onboarding);
    assert_eq!(rt.state.onboarding_slide, 0);
    assert!(rt.find("onboarding-dialog").is_some());
    assert!(rt.find("modal-onboarding").is_none());
    assert_eq!(rt.presented_focus_key(), Some("onboarding-dialog"));
    for index in 0..crate::onboarding::SLIDE_COUNT {
        assert!(rt.find(&format!("onboarding-dot-{index}")).is_some());
    }
    assert!(rt.find("onboarding-next").is_some());
    assert!(rt.find("onboarding-back").is_some());
    assert!(rt.find("onboarding-skip").is_some());
    assert!(rt.find("onboarding-hotkey-test").is_some());

    // The registered main hotkey keeps the walkthrough open and marks the test passed.
    rt.update(|s, tx| s.toggle(tx));
    assert!(rt.state.visible);
    assert_eq!(rt.state.modal, Modal::Onboarding);
    assert!(rt.state.onboarding_hotkey_ok);
    rt.frame(1.0 / 60.0);

    // Key events for the configured chord are detected as well (for example in tests or
    // desktops where the hotkey is delivered to the focused window).
    rt.update(|s, _| s.onboarding_hotkey_ok = false);
    send(
        &mut rt,
        with_mods(
            Key::Text(" ".into()),
            Mods {
                alt: true,
                ..Mods::NONE
            },
        ),
    );
    assert!(rt.state.onboarding_hotkey_ok);

    // Keyboard arrows move between slides and clamp at the ends.
    send(&mut rt, key(Key::Left));
    assert_eq!(rt.state.onboarding_slide, 0);
    send(&mut rt, key(Key::Right));
    assert_eq!(rt.state.onboarding_slide, 1);
    send(&mut rt, key(Key::Left));
    assert_eq!(rt.state.onboarding_slide, 0);

    // Progress dots jump to a slide; Back and Next buttons also work with the pointer.
    tap_key(&mut rt, "onboarding-dot-3");
    assert_eq!(rt.state.onboarding_slide, 3);
    tap_key(&mut rt, "onboarding-next");
    assert_eq!(rt.state.onboarding_slide, 4);
    tap_key(&mut rt, "onboarding-back");
    assert_eq!(rt.state.onboarding_slide, 3);
    tap_key(&mut rt, "onboarding-dot-7");
    assert_eq!(rt.state.onboarding_slide, 7);
    assert!(
        rt.state.onboarding_slide + 1 == crate::onboarding::SLIDE_COUNT,
        "last slide reached"
    );

    // Right arrow clamps on the last slide instead of completing the tour.
    rt.update(|_, tx| tx.focus("onboarding-dialog", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Right));
    assert_eq!(rt.state.modal, Modal::Onboarding);
    assert_eq!(rt.state.onboarding_slide, 7);
    assert_eq!(rt.state.local.onboarding_complete, Some(false));

    // Enter on the dialog advances; on the last slide it finishes and persists completion.
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(rt.state.local.onboarding_complete, Some(true));
    assert_eq!(
        crate::prefs::load_file(&state_path)
            .unwrap()
            .onboarding_complete,
        Some(true)
    );

    // Reopen to verify Esc also skips without any mouse button.
    rt.update(|s, tx| {
        s.local.onboarding_complete = Some(false);
        s.show_onboarding = true;
        s.open_onboarding(tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, Modal::Onboarding);
    assert_eq!(rt.state.onboarding_slide, 0);
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(rt.state.local.onboarding_complete, Some(true));
    assert_eq!(
        crate::prefs::load_file(&state_path)
            .unwrap()
            .onboarding_complete,
        Some(true)
    );

    rt.update(|s, tx| s.hide(tx));
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, Modal::None);
}

#[test]
fn fresh_install_onboarding_reappears_after_restart_before_dismissal() {
    let host = FakeHost::with_windows(fixtures::demo_windows());
    let store = Arc::new(ClipboardStore::new(Vec::new()));
    let paused_signal = Arc::new(AtomicBool::new(false));
    let visible_signal = Arc::new(AtomicBool::new(false));
    let state = AppState::new(StateInit {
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
        settings: Settings::default(),
        local: LocalPrefs {
            onboarding_complete: Some(false),
            patch_notes_seen_version: crate::model::APP_VERSION.to_owned(),
            ..LocalPrefs::default()
        },
        search_service: None,
        live_eval_service: None,
        weather_service: None,
        icons: HashMap::new(),
        timers: crate::timers::TimerState::default(),
        timer_service: None,
        settings_window: None,
        preview_window: None,
    });
    assert!(state.show_onboarding);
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
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, Modal::Onboarding);
    assert!(rt.find("onboarding-dialog").is_some());
    for _ in 0..crate::onboarding::SLIDE_COUNT {
        send(&mut rt, key(Key::Enter));
    }
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(rt.state.local.onboarding_complete, Some(true));
}

#[test]
fn onboarding_dismiss_opens_pending_patch_notes_immediately() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.local.onboarding_complete = Some(false);
        s.local.patch_notes_seen_version = "0.12.0".to_owned();
        s.show_onboarding = true;
        s.hide(tx);
        s.show(tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, Modal::Onboarding);

    rt.update(|s, tx| s.dismiss_onboarding(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.local.onboarding_complete, Some(true));
    assert_eq!(rt.state.modal, Modal::PatchNotes);

    rt.update(|s, tx| s.cancel_modal(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(
        rt.state.local.patch_notes_seen_version,
        crate::model::APP_VERSION
    );

    // Also verify Escape / cancel_modal on onboarding chains into pending patch notes.
    rt.update(|s, tx| {
        s.local.onboarding_complete = Some(false);
        s.local.patch_notes_seen_version = "0.12.0".to_owned();
        s.show_onboarding = true;
        s.open_onboarding(tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, Modal::Onboarding);

    rt.update(|s, tx| s.cancel_modal(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.local.onboarding_complete, Some(true));
    assert_eq!(rt.state.modal, Modal::PatchNotes);

    rt.update(|s, tx| s.cancel_modal(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(
        rt.state.local.patch_notes_seen_version,
        crate::model::APP_VERSION
    );
}

#[test]
fn onboarding_can_be_replayed_from_guide() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.local.onboarding_complete = Some(true);
        s.show_onboarding = false;
    });
    rt.update(|s, tx| s.open_guide(tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("guide-replay-onboarding").is_some());
    tap_key(&mut rt, "guide-replay-onboarding");
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.settings_window_open);
    assert!(rt.state.visible);
    assert_eq!(rt.state.modal, Modal::Onboarding);
    assert_eq!(rt.state.onboarding_slide, 0);
    assert!(rt.find("onboarding-dialog").is_some());

    // The hotkey test works during a replay even though onboarding was already completed.
    rt.update(|s, tx| s.toggle(tx));
    assert!(rt.state.visible);
    assert_eq!(rt.state.modal, Modal::Onboarding);
    assert!(rt.state.onboarding_hotkey_ok);
    rt.frame(1.0 / 60.0);

    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(rt.state.local.onboarding_complete, Some(true));
}

#[test]
fn onboarding_animation_respects_visibility_and_reduced_motion() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| s.open_onboarding(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.onboarding_pulse.get(), 1.0);
    assert_eq!(rt.state.onboarding_caret.get(), 1.0);

    // Frozen clocks keep snapshots deterministic.
    rt.update(|s, tx| s.poll_onboarding_animation(10.0, tx));
    assert_eq!(rt.state.onboarding_motion_started, None);
    rt.update(|s, _| s.freeze_clock = false);
    rt.update(|s, tx| s.poll_onboarding_animation(10.0, tx));
    assert_eq!(rt.state.onboarding_motion_started, Some(10.0));
    rt.update(|s, tx| s.poll_onboarding_animation(10.8, tx));
    assert_ne!(rt.state.onboarding_pulse.get(), 1.0);
    assert_ne!(rt.state.onboarding_caret.get(), 1.0);

    // Freezing or reduced motion resets live values and never schedules more ticks.
    rt.update(|s, _| s.freeze_clock = true);
    rt.update(|s, tx| s.poll_onboarding_animation(11.0, tx));
    assert_eq!(rt.state.onboarding_pulse.get(), 1.0);
    assert_eq!(rt.state.onboarding_caret.get(), 1.0);
    assert_eq!(rt.state.onboarding_motion_started, None);

    rt.update(|s, _| s.freeze_clock = false);
    rt.update(|s, tx| s.poll_onboarding_animation(11.5, tx));
    assert_eq!(rt.state.onboarding_motion_started, Some(11.5));
    rt.update(|s, tx| s.poll_onboarding_animation(12.3, tx));
    assert_ne!(rt.state.onboarding_pulse.get(), 1.0);
    rt.update(|s, tx| s.toggle_reduced_motion(tx));
    rt.update(|s, tx| s.poll_onboarding_animation(13.0, tx));
    assert_eq!(rt.state.onboarding_pulse.get(), 1.0);
    assert_eq!(rt.state.onboarding_caret.get(), 1.0);
    assert_eq!(rt.state.onboarding_motion_started, None);

    // Hidden or closed modals do not advance the loop either.
    rt.update(|s, tx| {
        s.toggle_reduced_motion(tx);
        s.dismiss_onboarding(tx);
    });
    rt.update(|s, tx| s.poll_onboarding_animation(14.0, tx));
    assert_eq!(rt.state.onboarding_pulse.get(), 1.0);
}

#[test]
fn onboarding_resumes_same_slide_after_hide_or_focus_loss() {
    let dir = tempfile::tempdir().unwrap();
    let state_path = dir.path().join("state.json");
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.paths.state = Some(state_path.clone());
        s.local_writable = true;
        s.local.onboarding_complete = Some(false);
        s.show_onboarding = true;
        s.settings.close_on_focus_loss = true;
    });
    rt.update(|s, tx| s.hide(tx));
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, Modal::Onboarding);
    send(&mut rt, key(Key::Right));
    send(&mut rt, key(Key::Right));
    assert_eq!(rt.state.onboarding_slide, 2);
    rt.update(|s, _| s.onboarding_hotkey_ok = true);

    // Clicking away hides the overlay without completing or resetting the tour.
    rt.update(|s, tx| {
        s.on_window_focus(true, tx);
        s.on_window_focus(false, tx);
    });
    assert!(!rt.state.visible);
    assert_eq!(rt.state.modal, Modal::Onboarding);
    assert_eq!(rt.state.onboarding_slide, 2);
    assert_eq!(rt.state.local.onboarding_complete, Some(false));
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, Modal::Onboarding);
    assert_eq!(rt.state.onboarding_slide, 2);
    assert!(rt.state.onboarding_hotkey_ok);
    assert!(rt.find("onboarding-dialog").is_some());

    // Closing the native window follows the same resume path.
    rt.update(|s, _| s.handle_window_closed());
    assert_eq!(rt.state.modal, Modal::Onboarding);
    assert_eq!(rt.state.onboarding_slide, 2);
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, Modal::Onboarding);
    assert_eq!(rt.state.onboarding_slide, 2);

    // Only an explicit dismissal completes and persists the tour.
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(rt.state.local.onboarding_complete, Some(true));
    assert_eq!(
        crate::prefs::load_file(&state_path)
            .unwrap()
            .onboarding_complete,
        Some(true)
    );
}

#[test]
fn onboarding_replay_resumes_after_hide_until_dismissed() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.local.onboarding_complete = Some(true);
        s.show_onboarding = false;
    });
    rt.update(|s, tx| s.open_guide(tx));
    rt.frame(1.0 / 60.0);
    tap_key(&mut rt, "guide-replay-onboarding");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, Modal::Onboarding);
    send(&mut rt, key(Key::Right));
    send(&mut rt, key(Key::Right));
    send(&mut rt, key(Key::Right));
    assert_eq!(rt.state.onboarding_slide, 3);

    rt.update(|s, tx| s.hide(tx));
    assert!(!rt.state.visible);
    assert_eq!(rt.state.modal, Modal::Onboarding);
    assert_eq!(rt.state.onboarding_slide, 3);
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, Modal::Onboarding);
    assert_eq!(rt.state.onboarding_slide, 3);
    assert!(rt.find("onboarding-dialog").is_some());

    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.modal, Modal::None);
    assert_eq!(rt.state.local.onboarding_complete, Some(true));
}

// ---- Concise command audit -------------------------------------------------------------------

#[test]
fn concise_command_audit_covers_eval_and_live_families() {
    use crate::eval::live::LiveIntent;
    use crate::eval::live::air_quality::AirKind;
    use crate::eval::live::dns::RecordType;
    use crate::eval::live::sun::SunKind;
    use crate::eval::{EngineConfig, EngineContext, EvalModule, LocaleFormat};

    let config = EngineConfig::default();
    let rates = crate::eval::CurrencyRates::default();
    let locale = LocaleFormat::for_tag("en-GB");
    let ctx = EngineContext {
        config: &config,
        now_unix: 1_767_268_800,
        currency: &rates,
        locale: &locale,
    };
    let eval_cases: &[(&str, EvalModule)] = &[
        // Maths, units, currency and colour.
        ("2+2", EvalModule::Math),
        ("52% of 900", EvalModule::Math),
        ("square root of 625", EvalModule::Math),
        ("2 power 10", EvalModule::Math),
        ("3.14159 to nearest hundredth", EvalModule::Math),
        ("20% off 80", EvalModule::Math),
        ("percentage difference between 40 and 50", EvalModule::Math),
        ("255 to hex", EvalModule::Math),
        ("255 to base 7", EvalModule::Math),
        ("0xff", EvalModule::Math),
        ("10 km to mi", EvalModule::Unit),
        ("23C to F", EvalModule::Unit),
        ("2rem in px", EvalModule::Unit),
        ("2 inches in px at 72 ppi", EvalModule::Unit),
        ("145 mins to timespan", EvalModule::DateTime),
        ("55h in workdays", EvalModule::DateTime),
        ("100 usd in gbp", EvalModule::Currency),
        ("USD1K in gbp", EvalModule::Currency),
        ("8 dollars/hour in gbp", EvalModule::Currency),
        ("5 btc in gbp", EvalModule::Currency),
        ("40 usd", EvalModule::Currency),
        ("$100", EvalModule::Currency),
        ("#ff6363", EvalModule::Color),
        ("rgb(255 0 0)", EvalModule::Color),
        ("purple", EvalModule::Color),
        ("contrast #fff on #000", EvalModule::Color),
        // Dates, times, work schedules and date extras.
        ("time japan", EvalModule::DateTime),
        ("time in japan", EvalModule::DateTime),
        ("current time japan", EvalModule::DateTime),
        ("local time japan", EvalModule::DateTime),
        ("time at japan", EvalModule::DateTime),
        ("time diff japan", EvalModule::DateTime),
        ("diff japan", EvalModule::DateTime),
        ("time brisbane + 4 hours", EvalModule::DateTime),
        ("3pm to minnesota", EvalModule::DateTime),
        ("5pm ldn in sf", EvalModule::DateTime),
        ("now", EvalModule::DateTime),
        ("today", EvalModule::DateTime),
        ("tomorrow", EvalModule::DateTime),
        ("yesterday", EvalModule::DateTime),
        ("now to unix", EvalModule::DateTime),
        ("1700000000 to utc", EvalModule::DateTime),
        ("workhours 2026", EvalModule::DateTime),
        ("workdays 2026", EvalModule::DateTime),
        ("age 1990-05-01", EvalModule::DateTime),
        ("days since 2020-01-01", EvalModule::DateTime),
        ("days until 2026-12-31", EvalModule::DateTime),
        (
            "workdays between 2026-01-01 and 2026-01-31",
            EvalModule::DateTime,
        ),
        // Randomness and utilities.
        ("uuid", EvalModule::Generator),
        ("uuid v7", EvalModule::Generator),
        ("password 20", EvalModule::Generator),
        ("passphrase 4", EvalModule::Generator),
        ("dice 2d6", EvalModule::Generator),
        ("coin flip", EvalModule::Generator),
        ("random 1-100", EvalModule::Generator),
        ("pick tea coffee water", EvalModule::Generator),
        ("lorem 1", EvalModule::Generator),
        ("hash sha256 hello", EvalModule::Generator),
        ("cron \"0 * * * *\"", EvalModule::Generator),
        ("192.168.1.10/24", EvalModule::Generator),
        // Developer one-liners and URL inspector.
        ("base64 hello", EvalModule::Dev),
        ("base64 encode hello", EvalModule::Dev),
        ("base64 decode aGVsbG8=", EvalModule::Dev),
        ("urlencode a b", EvalModule::Dev),
        ("url encode a b", EvalModule::Dev),
        ("urldecode a%20b", EvalModule::Dev),
        ("url decode a%20b", EvalModule::Dev),
        (
            "jwt eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJ4In0.c2ln",
            EvalModule::Dev,
        ),
        ("json {\"a\":1}", EvalModule::Dev),
        ("json minify {\"a\": 1}", EvalModule::Dev),
        ("unicode U+1F600", EvalModule::Dev),
        ("unicode 0x1f600", EvalModule::Dev),
        ("unicode 128512", EvalModule::Dev),
        ("unicode snowman", EvalModule::Dev),
        ("1994 to roman", EvalModule::Dev),
        ("roman 1994", EvalModule::Dev),
        ("roman MCMXCIV", EvalModule::Dev),
        ("MCMXCIV to number", EvalModule::Dev),
        ("inspect https://example.com", EvalModule::Dev),
        ("url https://example.com", EvalModule::Dev),
    ];
    for (query, module) in eval_cases {
        let result = crate::eval::evaluate(query, &ctx)
            .unwrap_or_else(|| panic!("expected eval card for {query:?}"));
        assert_eq!(result.module, *module, "eval module for {query:?}");
    }
    for query in [
        "time management",
        "time is",
        "time atlantis",
        "time in",
        "time at",
        "10 km to",
    ] {
        assert!(
            crate::eval::evaluate(query, &ctx).is_none(),
            "{query:?} must not be an eval card"
        );
    }
    let (time_in, _) = crate::eval::predict::suggest("time in", &ctx);
    assert!(time_in.iter().any(|p| p.fill == "time "));
    assert!(crate::eval::predict::suggest("time is", &ctx).0.is_empty());
    assert!(
        crate::eval::predict::suggest("time management", &ctx)
            .0
            .is_empty()
    );
    assert!(
        crate::eval::predict::suggest("time jap", &ctx)
            .0
            .iter()
            .any(|p| p.fill == "time ")
    );

    let intent = |query: &str| crate::eval::live::detect_intent(query, &config);
    assert_eq!(intent("my ip"), Some(LiveIntent::PublicIp));
    assert_eq!(
        intent("weather"),
        Some(LiveIntent::Weather {
            city: String::new()
        })
    );
    for query in ["weather tokyo", "weather in tokyo", "forecast tokyo"] {
        assert_eq!(
            intent(query),
            Some(LiveIntent::Weather {
                city: "tokyo".to_owned()
            }),
            "{query}"
        );
    }
    for query in [
        "drive bristol to bath",
        "drive from bristol to bath",
        "bristol to bath travel time",
    ] {
        assert_eq!(
            intent(query),
            Some(LiveIntent::Travel {
                origin: "bristol".to_owned(),
                destination: "bath".to_owned(),
            }),
            "{query}"
        );
    }
    assert_eq!(
        intent("sunrise"),
        Some(LiveIntent::Sun {
            city: String::new(),
            kind: SunKind::Sunrise,
        })
    );
    for (query, kind) in [
        ("sunrise tokyo", SunKind::Sunrise),
        ("sunrise in tokyo", SunKind::Sunrise),
        ("sunset tokyo", SunKind::Sunset),
        ("golden hour tokyo", SunKind::GoldenHour),
    ] {
        assert_eq!(
            intent(query),
            Some(LiveIntent::Sun {
                city: "tokyo".to_owned(),
                kind,
            }),
            "{query}"
        );
    }
    assert_eq!(
        intent("aqi"),
        Some(LiveIntent::Air {
            city: String::new(),
            kind: AirKind::Aqi,
        })
    );
    for (query, kind) in [
        ("aqi london", AirKind::Aqi),
        ("air quality london", AirKind::Aqi),
        ("uv lisbon", AirKind::Uv),
        ("uv index lisbon", AirKind::Uv),
    ] {
        let city = if query.contains("london") {
            "london"
        } else {
            "lisbon"
        };
        assert_eq!(
            intent(query),
            Some(LiveIntent::Air {
                city: city.to_owned(),
                kind,
            }),
            "{query}"
        );
    }
    assert_eq!(
        intent("next bank holiday"),
        Some(LiveIntent::Holiday(
            crate::eval::live::holidays::HolidayScope::Local
        ))
    );
    for query in [
        "holidays japan",
        "holidays in japan",
        "next bank holiday japan",
    ] {
        assert_eq!(
            intent(query),
            Some(LiveIntent::Holiday(
                crate::eval::live::holidays::HolidayScope::Country("japan".to_owned())
            )),
            "{query}"
        );
    }
    assert!(matches!(
        intent("dns github.com"),
        Some(LiveIntent::Dns { ref query })
            if query.host == "github.com" && query.record_type == RecordType::A
    ));
    assert!(matches!(
        intent("mx example.com"),
        Some(LiveIntent::Dns { ref query })
            if query.host == "example.com" && query.record_type == RecordType::Mx
    ));
    // Keyword + text is still a valid remote lookup, even when the place is unknown.
    assert_eq!(
        intent("sunrise whatever"),
        Some(LiveIntent::Sun {
            city: "whatever".to_owned(),
            kind: SunKind::Sunrise,
        })
    );
    assert_eq!(
        intent("uv please"),
        Some(LiveIntent::Air {
            city: "please".to_owned(),
            kind: AirKind::Uv,
        })
    );
    for incomplete in [
        "weather in",
        "sunrise in",
        "aqi in",
        "holidays in",
        "drive from",
        "dns",
    ] {
        assert_eq!(intent(incomplete), None, "{incomplete}");
    }
}

#[test]
fn concise_command_audit_covers_builtins_and_system_commands() {
    use crate::model::{Action, BuiltinAction, RowKind, SystemAction};

    let (mut rt, _host) = runtime();
    let check = |rt: &mut Runtime<AppState>, query: &str, expected: Action| {
        rt.update(|s, _| s.set_query_text(query));
        rt.frame(1.0 / 60.0);
        assert!(
            rt.state.results.iter().any(|row| row.action == expected),
            "missing result {expected:?} for {query:?}; got {:?}",
            rt.state
                .results
                .iter()
                .map(|row| row.title.as_str())
                .collect::<Vec<_>>()
        );
    };

    check(
        &mut rt,
        "settings",
        Action::Builtin(BuiltinAction::OpenSettings),
    );
    check(
        &mut rt,
        "appearance",
        Action::Builtin(BuiltinAction::OpenAppearance),
    );
    check(
        &mut rt,
        "hotkeys",
        Action::Builtin(BuiltinAction::OpenHotkeys),
    );
    check(&mut rt, "help", Action::Builtin(BuiltinAction::OpenGuide));
    check(
        &mut rt,
        "patch notes",
        Action::Builtin(BuiltinAction::OpenPatchNotes),
    );
    check(
        &mut rt,
        "update",
        Action::Builtin(BuiltinAction::CheckForUpdates),
    );
    for (query, action) in [
        ("snap left", SystemAction::SnapLeft),
        ("snap right", SystemAction::SnapRight),
        ("snap top", SystemAction::SnapTop),
        ("snap bottom", SystemAction::SnapBottom),
        ("snap top left", SystemAction::SnapTopLeft),
        ("snap top right", SystemAction::SnapTopRight),
        ("snap bottom left", SystemAction::SnapBottomLeft),
        ("snap bottom right", SystemAction::SnapBottomRight),
        ("snap left third", SystemAction::SnapLeftThird),
        ("snap center third", SystemAction::SnapCenterThird),
        ("snap right third", SystemAction::SnapRightThird),
        ("maximize", SystemAction::MaximizeWindow),
        ("center", SystemAction::CenterWindow),
        ("always on top", SystemAction::ToggleAlwaysOnTop),
        ("next display", SystemAction::NextDisplay),
        ("previous display", SystemAction::PreviousDisplay),
        ("keep awake", SystemAction::ToggleKeepAwake),
        ("caffeine", SystemAction::ToggleKeepAwake),
        ("hibernate", SystemAction::Hibernate),
        ("sign out", SystemAction::SignOut),
        ("lock", SystemAction::LockScreen),
        ("sleep", SystemAction::Sleep),
        ("restart", SystemAction::Restart),
        ("shutdown", SystemAction::ShutDown),
        ("empty recycle bin", SystemAction::EmptyRecycleBin),
        ("empty bin", SystemAction::EmptyRecycleBin),
        ("dark mode", SystemAction::ToggleDarkMode),
        ("mute", SystemAction::ToggleMute),
        ("flush dns", SystemAction::FlushDns),
        ("copy local ip", SystemAction::CopyLocalIp),
        ("display settings", SystemAction::DisplaySettings),
        ("sound settings", SystemAction::SoundSettings),
        ("network settings", SystemAction::NetworkSettings),
        ("bluetooth settings", SystemAction::BluetoothSettings),
        ("windows update", SystemAction::WindowsUpdate),
        ("system updates", SystemAction::WindowsUpdate),
    ] {
        check(
            &mut rt,
            query,
            Action::Builtin(BuiltinAction::System(action)),
        );
    }
    check(
        &mut rt,
        "text from screen",
        Action::Builtin(BuiltinAction::ScreenOcr),
    );
    check(
        &mut rt,
        "eyedropper",
        Action::Builtin(BuiltinAction::ColorPicker),
    );
    check(
        &mut rt,
        "show colours",
        Action::Builtin(BuiltinAction::ColorPalette),
    );
    check(
        &mut rt,
        "paste next from stack",
        Action::Builtin(BuiltinAction::PasteStackNext),
    );

    // Status cards, timers, audio, media and emoji use dedicated rows rather than static actions.
    for (query, kind, title) in [
        ("battery", RowKind::Calculator, "82%"),
        ("disk", RowKind::Calculator, "GB free of"),
        ("memory", RowKind::Calculator, "GB free of"),
        ("uptime", RowKind::Calculator, "3d 4h 12m"),
        ("local ip", RowKind::Calculator, "192.168.1.42"),
        ("timer 15m tea", RowKind::Timer, "Start timer"),
        ("stopwatch", RowKind::Timer, "Start stopwatch"),
        ("pomodoro", RowKind::Timer, "Start Pomodoro"),
        ("remind 17:00 standup", RowKind::Timer, "Set reminder"),
        ("brightness", RowKind::Brightness, "Brightness 60%"),
        (
            "brightness 50",
            RowKind::Brightness,
            "Set brightness to 50%",
        ),
        ("brightness up", RowKind::Brightness, "Brightness up 10%"),
        ("volume", RowKind::Audio, "Volume 60%"),
        ("volume 30", RowKind::Audio, "Set volume to 30%"),
        ("volume up", RowKind::Audio, "Volume up 10%"),
        ("output devices", RowKind::Audio, "Speakers"),
        ("input devices", RowKind::Audio, "Microphone"),
        ("now playing", RowKind::Media, "Midnight City"),
        ("media next", RowKind::Media, "Next track"),
    ] {
        rt.update(|s, _| s.set_query_text(query));
        rt.frame(1.0 / 60.0);
        let row = rt
            .state
            .results
            .first()
            .unwrap_or_else(|| panic!("missing result for {query:?}"));
        assert_eq!(row.kind, kind, "row kind for {query:?}");
        assert!(
            row.title.contains(title),
            "{query:?} title {:?} should contain {title:?}",
            row.title
        );
    }
    rt.update(|s, tx| s.enter_view(Scope::Emoji, "rocket", tx));
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .results
            .iter()
            .any(|row| row.kind == RowKind::Emoji),
        "emoji query should list emoji rows"
    );
}

#[test]
fn aero_theme_starts_from_first_frame_and_resets_on_hide_and_pause() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| s.set_theme_preset("aero", tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("aero-backdrop").is_some());
    assert!(rt.find("aero-water").is_some());

    // While the shader is still compiling, anim_time stays at 0.0 matching aero_backdrop.png.
    assert_eq!(rt.state.aero.start_clock(), None);
    assert!(!rt.state.aero.is_ready());
    assert_eq!(rt.state.aero.anim_time.get(), 0.0);
    rt.update(|s, tx| {
        s.poll_aero_animation(12.5, tx);
    });
    assert_eq!(rt.state.aero.start_clock(), None);
    assert_eq!(rt.state.aero.anim_time.get(), 0.0);

    // Once the shader reports Ready, polling starts at 0.0 and advances with wall-clock elapsed
    // time from `AppSpec::poll`.
    rt.set_shader_status(&crate::aero::shader_spec(), rune::ShaderStatus::Ready);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.aero.is_ready());
    rt.update(|s, tx| {
        s.poll_aero_animation(12.5, tx);
    });
    assert_eq!(rt.state.aero.start_clock(), Some(12.5));
    assert_eq!(rt.state.aero.anim_time.get(), 0.0);
    rt.update(|s, tx| {
        s.poll_aero_animation(15.0, tx);
    });
    assert_eq!(rt.state.aero.anim_time.get(), 2.5);

    // Hiding resets elapsed time so the next open starts cleanly from frame 0.
    rt.update(|s, tx| s.hide(tx));
    assert_eq!(rt.state.aero.start_clock(), None);
    assert_eq!(rt.state.aero.anim_time.get(), 0.0);

    // Repeated dismiss/reshow cycles with large wall-clock gaps must always resume immediately
    // from 0.0 and never stall.
    rt.update(|s, tx| s.show(tx));
    rt.set_shader_status(&crate::aero::shader_spec(), rune::ShaderStatus::Ready);
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| {
        s.poll_aero_animation(135.0, tx);
        assert_eq!(s.aero.anim_time.get(), 0.0);
        s.poll_aero_animation(135.5, tx);
    });
    assert_eq!(rt.state.aero.start_clock(), Some(135.0));
    assert_eq!(rt.state.aero.anim_time.get(), 0.5);

    rt.update(|s, tx| s.hide(tx));
    assert_eq!(rt.state.aero.start_clock(), None);
    assert_eq!(rt.state.aero.anim_time.get(), 0.0);

    rt.update(|s, tx| s.show(tx));
    rt.set_shader_status(&crate::aero::shader_spec(), rune::ShaderStatus::Ready);
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| {
        s.poll_aero_animation(500.0, tx);
        assert_eq!(s.aero.anim_time.get(), 0.0);
        s.poll_aero_animation(501.25, tx);
    });
    assert_eq!(rt.state.aero.start_clock(), Some(500.0));
    assert_eq!(rt.state.aero.anim_time.get(), 1.25);

    // Toggling reduced motion resets cleanly to frame 0.
    rt.update(|s, tx| s.toggle_reduced_motion(tx));
    assert!(rt.state.settings.reduced_motion);
    assert_eq!(rt.state.aero.start_clock(), None);
    assert_eq!(rt.state.aero.anim_time.get(), 0.0);

    // If the shader fails to compile, polling does not advance and stays on the static PNG.
    rt.update(|s, tx| s.toggle_reduced_motion(tx));
    rt.set_shader_status(&crate::aero::shader_spec(), rune::ShaderStatus::Failed);
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.aero.is_ready());
    rt.update(|s, tx| {
        s.poll_aero_animation(525.0, tx);
    });
    assert_eq!(rt.state.aero.start_clock(), None);
    assert_eq!(rt.state.aero.anim_time.get(), 0.0);

    // `poll_app` while reduced_motion is true (even when Ready) or while hidden must not advance.
    rt.set_shader_status(&crate::aero::shader_spec(), rune::ShaderStatus::Ready);
    rt.update(|s, tx| {
        s.shortcuts_ready = true;
        s.toggle_reduced_motion(tx);
    });
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| {
        crate::app::poll_app(s, 600.0, tx);
    });
    assert_eq!(rt.state.aero.start_clock(), None);
    assert_eq!(rt.state.aero.anim_time.get(), 0.0);

    rt.update(|s, tx| {
        s.toggle_reduced_motion(tx);
        s.hide(tx);
        crate::app::poll_app(s, 610.0, tx);
    });
    assert_eq!(rt.state.aero.start_clock(), None);
    assert_eq!(rt.state.aero.anim_time.get(), 0.0);

    // `toggle_clipboard_scope` opening from hidden and closing resets aero cleanly.
    rt.update(|s, tx| s.toggle_clipboard_scope(tx));
    rt.set_shader_status(&crate::aero::shader_spec(), rune::ShaderStatus::Ready);
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| {
        s.poll_aero_animation(620.0, tx);
        s.poll_aero_animation(621.0, tx);
    });
    assert_eq!(rt.state.aero.anim_time.get(), 1.0);
    rt.update(|s, tx| s.toggle_clipboard_scope(tx));
    assert!(!rt.state.visible);
    assert_eq!(rt.state.aero.start_clock(), None);
    assert_eq!(rt.state.aero.anim_time.get(), 0.0);

    // `handle_window_closed` (Alt+F4) resets aero and next show resumes cleanly from 0.0.
    rt.update(|s, tx| s.show(tx));
    rt.set_shader_status(&crate::aero::shader_spec(), rune::ShaderStatus::Ready);
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| {
        s.poll_aero_animation(700.0, tx);
        s.poll_aero_animation(702.0, tx);
    });
    assert_eq!(rt.state.aero.anim_time.get(), 2.0);
    rt.update(|s, _tx| s.handle_window_closed());
    assert_eq!(rt.state.aero.start_clock(), None);
    assert_eq!(rt.state.aero.anim_time.get(), 0.0);

    // GPU loss while visible (Ready -> Pending -> Ready) resets start_clock so recovery does not jump.
    rt.update(|s, tx| s.show(tx));
    rt.set_shader_status(&crate::aero::shader_spec(), rune::ShaderStatus::Ready);
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| {
        s.poll_aero_animation(800.0, tx);
        s.poll_aero_animation(803.0, tx);
    });
    assert_eq!(rt.state.aero.anim_time.get(), 3.0);
    rt.set_shader_status(&crate::aero::shader_spec(), rune::ShaderStatus::Pending);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.aero.start_clock(), None);
    assert_eq!(rt.state.aero.anim_time.get(), 0.0);
    rt.set_shader_status(&crate::aero::shader_spec(), rune::ShaderStatus::Ready);
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| {
        s.poll_aero_animation(810.0, tx);
        assert_eq!(s.aero.anim_time.get(), 0.0);
        s.poll_aero_animation(810.5, tx);
    });
    assert_eq!(rt.state.aero.anim_time.get(), 0.5);

    // Permanent SoftwareCpu render tier marks software_cpu and keeps anim_time at 0.0.
    rt.set_render_tier(Some(rune::RenderTier::SoftwareCpu));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.aero.software_cpu.get());
    assert_eq!(rt.state.aero.start_clock(), None);
    assert_eq!(rt.state.aero.anim_time.get(), 0.0);
    rt.update(|s, tx| s.poll_aero_animation(820.0, tx));
    assert_eq!(rt.state.aero.start_clock(), None);
    assert_eq!(rt.state.aero.anim_time.get(), 0.0);

    // Switching back to Warm Carbon resets aero, unmounts aero-backdrop, and keeps thread-local
    // theme state clean for single-threaded test runs.
    rt.update(|s, tx| s.set_theme_preset("warm", tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("aero-backdrop").is_none());
    assert_eq!(rt.state.aero.start_clock(), None);
    assert_eq!(rt.state.aero.anim_time.get(), 0.0);
    assert_eq!(theme::theme_key(), "warm");
}

// ---- Plugin views ----------------------------------------------------------------------------

fn demo_plugin_discovered(
    permissions: runecall_plugin_proto::manifest::PermissionsSpec,
) -> crate::plugins::DiscoveredPlugin {
    use runecall_plugin_proto::manifest::{
        CommandMode, CommandSpec, ExecutableSpec, PluginManifest,
    };

    crate::plugins::DiscoveredPlugin {
        manifest: PluginManifest {
            id: "demo".into(),
            name: "Demo".into(),
            version: "0.1.0".into(),
            protocol: runecall_plugin_proto::PROTOCOL_VERSION,
            description: "Demo plugin".into(),
            author: "Runecall".into(),
            homepage: None,
            icon: None,
            executable: ExecutableSpec::Single("demo.exe".into()),
            commands: vec![
                CommandSpec {
                    id: "open".into(),
                    title: "Open Demo".into(),
                    subtitle: Some("Open the demo view".into()),
                    mode: CommandMode::View,
                    keyword: Some("demo".into()),
                    keywords: vec!["dashboard".into()],
                    placeholder: None,
                    icon: None,
                    default_hotkey: None,
                },
                CommandSpec {
                    id: "refresh".into(),
                    title: "Refresh Demo".into(),
                    subtitle: Some("Refresh without opening a view".into()),
                    mode: CommandMode::NoView,
                    keyword: Some("refresh".into()),
                    keywords: vec!["sync".into()],
                    placeholder: None,
                    icon: None,
                    default_hotkey: None,
                },
            ],
            preferences: Vec::new(),
            permissions,
        },
        plugin_dir: std::path::PathBuf::from("C:/plugins/demo"),
        executable_path: std::path::PathBuf::from("C:/plugins/demo/demo.exe"),
        is_dev: false,
    }
}

fn plugin_list_frame(
    id: &str,
    title: &str,
    client_filtering: bool,
    items: &[(&str, &str)],
) -> runecall_plugin_proto::ui::RenderFrame {
    use runecall_plugin_proto::ui::{
        IconRef, IconSource, ListItem, ListSection, ListView, NavDirective, RenderFrame, View,
    };
    RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::List(ListView {
            id: id.into(),
            title: title.into(),
            client_filtering,
            sections: vec![ListSection {
                title: Some("Items".into()),
                subtitle: None,
                items: items
                    .iter()
                    .map(|(id, title)| ListItem {
                        id: (*id).into(),
                        title: (*title).into(),
                        subtitle: Some("Demo item".into()),
                        icon: Some(IconRef {
                            source: IconSource::Named("music".into()),
                            tint: None,
                            rounded: true,
                        }),
                        ..ListItem::default()
                    })
                    .collect(),
            }],
            ..ListView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    }
}

fn open_demo_plugin(rt: &mut Runtime<AppState>) {
    rt.update(|s, tx| {
        s.open_plugin_command("demo".into(), "open".into(), "Open Demo".into(), tx);
    });
    rt.frame(1.0 / 60.0);
}

fn send_demo_frame(
    rt: &mut Runtime<AppState>,
    generation: u64,
    frame: runecall_plugin_proto::ui::RenderFrame,
) {
    rt.update(|s, tx| {
        let (session_id, effective_gen) = s
            .plugin_view
            .as_ref()
            .map(|view| {
                let effective = if generation == 0 {
                    view.generation
                } else {
                    generation
                };
                (Some(view.session_id), effective)
            })
            .unwrap_or((None, generation));
        s.finish_plugin_event(
            crate::plugins::PluginHostEvent::Frame {
                plugin_id: "demo".into(),
                command_id: "open".into(),
                session_id,
                generation: effective_gen,
                frame: Box::new(frame),
            },
            tx,
        );
    });
    rt.frame(1.0 / 60.0);
}

#[test]
fn plugin_view_renders_list_grid_detail_and_form_with_stable_query_slot() {
    use runecall_plugin_proto::ui::{
        DetailContent, DetailView, FormField, FormFieldKind, FormView, GridAspect, GridItem,
        GridSection, GridView, IconRef, IconSource, NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    assert!(rt.find("query-slot").is_some());
    open_demo_plugin(&mut rt);
    assert_eq!(rt.state.subview, Some(SubView::Plugin));
    assert!(rt.state.plugin_view.as_ref().unwrap().loading);
    assert!(rt.find("query-slot").is_some());

    send_demo_frame(
        &mut rt,
        0,
        plugin_list_frame("root", "Root", true, &[("a", "Alpha"), ("b", "Beta")]),
    );
    assert!(rt.find("plugin-list").is_some());
    assert!(rt.find("plugin-list-item-0").is_some());
    assert!(rt.find("query-slot").is_some());

    let grid = RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::Grid(GridView {
            id: "grid".into(),
            title: "Grid".into(),
            columns: 4,
            aspect: GridAspect::Portrait2x3,
            sections: vec![GridSection {
                title: Some("Games".into()),
                subtitle: None,
                items: vec![GridItem {
                    id: "game-1".into(),
                    title: "Game One".into(),
                    image: IconRef {
                        source: IconSource::Emoji("🎮".into()),
                        tint: None,
                        rounded: true,
                    },
                    ..GridItem::default()
                }],
            }],
            ..GridView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    };
    send_demo_frame(&mut rt, 0, grid);
    assert!(rt.find("plugin-grid").is_some());
    assert!(rt.find("plugin-grid-item-0").is_some());
    assert!(rt.find("query-slot").is_some());

    let detail = RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::Detail(DetailView {
            id: "detail".into(),
            title: "Detail".into(),
            content: DetailContent {
                markdown: Some("# Heading\n\nBody copy".into()),
                image: Some(IconRef {
                    source: IconSource::Named("book".into()),
                    tint: None,
                    rounded: true,
                }),
                metadata: vec![runecall_plugin_proto::ui::MetadataItem::Label {
                    title: "Label".into(),
                    value: "Value".into(),
                    tone: runecall_plugin_proto::ui::Tone::Accent,
                }],
                markdown_first: false,
                separate_boxes: false,
            },
            actions: None,
            ..DetailView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    };
    send_demo_frame(&mut rt, 0, detail);
    assert!(rt.find("plugin-detail").is_some());
    assert!(rt.find("plugin-detail-meta").is_some());
    assert!(rt.find("query-slot").is_some());

    let form = RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::Form(FormView {
            id: "form".into(),
            title: "Form".into(),
            submit_label: "Save".into(),
            fields: vec![
                FormField {
                    id: "name".into(),
                    label: "Name".into(),
                    required: true,
                    kind: FormFieldKind::Text {
                        value: "Alex".into(),
                        placeholder: None,
                    },
                    ..FormField::default()
                },
                FormField {
                    id: "agree".into(),
                    label: "Agree".into(),
                    kind: FormFieldKind::Checkbox {
                        value: true,
                        checkbox_label: Some("I agree".into()),
                    },
                    ..FormField::default()
                },
            ],
            ..FormView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    };
    send_demo_frame(&mut rt, 0, form);
    assert!(rt.find("plugin-form").is_some());
    assert!(rt.find("plugin-form-submit").is_some());
    assert!(rt.find("query-slot").is_some());

    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.subview, None);
    assert!(rt.state.plugin_view.is_none());
    assert!(rt.find("query-slot").is_some());
    assert!(rt.find("plugin-view").is_none());
}

#[test]
fn plugin_retain_loading_preserves_mounted_list_and_final_swap() {
    use runecall_plugin_proto::ui::{NavDirective, RenderFrame, View};

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        plugin_list_frame("root", "Root", true, &[("a", "Alpha"), ("b", "Beta")]),
    );
    settle(&mut rt);

    let initial_list = rt.presented("plugin-list").expect("list laid out").0;
    let initial_path = element_paths_for_key(&rt, "plugin-list");
    let assert_list_rect = |rt: &Runtime<AppState>| {
        let actual = rt.presented("plugin-list").expect("list laid out").0;
        for index in 0..4 {
            assert!(
                (actual[index] - initial_list[index]).abs() < 0.05,
                "retained plugin list moved: {actual:?} vs {initial_list:?}"
            );
        }
    };
    rt.update(|s, _| {
        let entry = s.plugin_view.as_mut().unwrap().top_mut().unwrap();
        entry.selected_index = 1;
        entry.scroll_offset = 42.0;
        entry.scroll_max = 100.0;
        entry.scroll_measured = true;
    });

    let mut loading = plugin_list_frame("root", "Loading", true, &[]);
    loading.nav = NavDirective::Retain;
    let Some(View::List(view)) = loading.view.as_mut() else {
        panic!("list loading frame");
    };
    view.is_loading = true;
    send_demo_frame(&mut rt, 0, loading);

    assert!(rt.state.plugin_view.as_ref().unwrap().loading);
    assert!(rt.state.plugin_view.as_ref().unwrap().retained_loading);
    assert!(rt.find("plugin-list").is_some());
    assert!(rt.find("plugin-list-item-0").is_some());
    assert!(rt.find("plugin-loading").is_some());
    assert!(rt.find("plugin-loading-state").is_none());
    assert!(rt.find("query-slot").is_some());
    assert_eq!(rt.presented_focus_key(), Some("query"));
    assert_eq!(element_paths_for_key(&rt, "plugin-list"), initial_path);
    assert_list_rect(&rt);
    {
        let entry = rt.state.plugin_view.as_ref().unwrap().top().unwrap();
        assert_eq!(entry.selected_index, 1);
        assert_eq!(entry.scroll_offset, 42.0);
        let View::List(view) = &entry.view else {
            panic!("retained list");
        };
        assert_eq!(view.title, "Root");
        assert_eq!(view.sections[0].items.len(), 2);
    }

    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Noop,
            ..RenderFrame::default()
        },
    );
    assert!(rt.state.plugin_view.as_ref().unwrap().loading);
    assert!(rt.state.plugin_view.as_ref().unwrap().retained_loading);
    assert!(rt.find("plugin-list-item-0").is_some());
    assert_list_rect(&rt);

    let mut done = plugin_list_frame("root", "Root", true, &[("c", "Gamma"), ("d", "Delta")]);
    done.nav = NavDirective::Retain;
    send_demo_frame(&mut rt, 0, done);

    assert!(!rt.state.plugin_view.as_ref().unwrap().loading);
    assert!(!rt.state.plugin_view.as_ref().unwrap().retained_loading);
    assert!(rt.find("plugin-list").is_some());
    assert!(rt.find("query-slot").is_some());
    assert_eq!(rt.presented_focus_key(), Some("query"));
    assert_eq!(element_paths_for_key(&rt, "plugin-list"), initial_path);
    assert_list_rect(&rt);
    {
        let entry = rt.state.plugin_view.as_ref().unwrap().top().unwrap();
        assert_eq!(entry.selected_index, 1);
        assert_eq!(entry.scroll_offset, 42.0);
        let View::List(view) = &entry.view else {
            panic!("final list");
        };
        assert_eq!(view.sections[0].items[0].title, "Gamma");
        assert_eq!(view.sections[0].items[1].title, "Delta");
    }
}

#[test]
fn plugin_host_pop_clears_retained_loading() {
    use runecall_plugin_proto::ui::{Action, ActionKind, NavDirective, RenderFrame, View};

    for pop_to_root in [false, true] {
        let (mut rt, _host) = runtime();
        open_demo_plugin(&mut rt);
        send_demo_frame(
            &mut rt,
            0,
            plugin_list_frame("root", "Root", true, &[("a", "Alpha")]),
        );
        let mut push = plugin_list_frame("child", "Child", true, &[("b", "Beta")]);
        push.nav = NavDirective::Push;
        send_demo_frame(&mut rt, 0, push);
        assert_eq!(rt.state.plugin_view.as_ref().unwrap().stack.len(), 2);

        let mut loading = plugin_list_frame("child", "Loading", true, &[]);
        loading.nav = NavDirective::Retain;
        let Some(View::List(view)) = loading.view.as_mut() else {
            panic!("list loading frame");
        };
        view.is_loading = true;
        send_demo_frame(&mut rt, 0, loading);
        assert!(rt.state.plugin_view.as_ref().unwrap().retained_loading);

        if pop_to_root {
            rt.update(|s, tx| {
                s.execute_plugin_action(
                    Action {
                        id: "root".into(),
                        kind: ActionKind::PopToRoot,
                        ..Action::default()
                    },
                    "",
                    tx,
                );
            });
            rt.frame(1.0 / 60.0);
        } else {
            send(&mut rt, key(Key::Escape));
        }

        {
            let view = rt.state.plugin_view.as_ref().unwrap();
            assert_eq!(view.stack.len(), 1);
            assert_eq!(view.active_view_id(), Some("root"));
            assert!(
                !view.loading,
                "loading stayed set after pop_to_root={pop_to_root}"
            );
            assert!(
                !view.retained_loading,
                "retained loading stayed set after pop_to_root={pop_to_root}"
            );
        }
        assert!(rt.find("plugin-loading").is_none());

        send_demo_frame(
            &mut rt,
            0,
            RenderFrame {
                nav: NavDirective::Noop,
                ..RenderFrame::default()
            },
        );
        let view = rt.state.plugin_view.as_ref().unwrap();
        assert!(!view.loading);
        assert!(!view.retained_loading);
        assert!(rt.find("plugin-loading").is_none());
    }
}

#[test]
fn plugin_escape_unwinds_confirm_panel_query_pop_exit_in_order() {
    use runecall_plugin_proto::ui::{Action, ActionKind, ConfirmDialog, NavDirective};

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        plugin_list_frame("root", "Root", true, &[("item-1", "Item One")]),
    );
    let mut push = plugin_list_frame("child", "Child", true, &[("item-2", "Item Two")]);
    push.nav = NavDirective::Push;
    send_demo_frame(&mut rt, 0, push);
    assert_eq!(rt.state.plugin_view.as_ref().unwrap().stack.len(), 2);

    rt.update(|s, _tx| {
        let plugin = s.plugin_view.as_mut().unwrap();
        plugin.action_panel_open = true;
        plugin.action_panel_index = 0;
        plugin.top_mut().unwrap().query = "night".into();
        s.query = rune::TextEdit::new("night");
        let action = Action {
            id: "delete".into(),
            title: "Delete".into(),
            confirm: Some(ConfirmDialog {
                title: "Delete item?".into(),
                ..ConfirmDialog::default()
            }),
            kind: ActionKind::Callback {
                payload: serde_json::Value::Null,
            },
            ..Action::default()
        };
        assert!(plugin.gate_action("item-1", &action));
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.find("plugin-confirm-dialog").is_some());
    assert!(rt.find("plugin-action-drawer").is_some());

    let expected = [
        EscLayer::PluginConfirm,
        EscLayer::PluginActionPanel,
        EscLayer::PluginQuery,
        EscLayer::PluginPop,
        EscLayer::PluginExit,
    ];
    for (index, layer) in expected.into_iter().enumerate() {
        assert_eq!(rt.state.esc_layer(), layer, "step {index}");
        send(&mut rt, key(Key::Escape));
        let plugin = rt.state.plugin_view.as_ref();
        match layer {
            EscLayer::PluginConfirm => {
                assert!(plugin.unwrap().pending_confirm.is_none());
                assert!(plugin.unwrap().action_panel_open);
            }
            EscLayer::PluginActionPanel => {
                assert!(!plugin.unwrap().action_panel_open);
            }
            EscLayer::PluginQuery => {
                assert_eq!(plugin.unwrap().top().unwrap().query, "");
                assert_eq!(rt.state.query.text, "");
                assert_eq!(plugin.unwrap().stack.len(), 2);
            }
            EscLayer::PluginPop => {
                assert_eq!(plugin.unwrap().stack.len(), 1);
                assert_eq!(plugin.unwrap().active_view_id(), Some("root"));
            }
            EscLayer::PluginExit => {
                assert!(plugin.is_none());
                assert_eq!(rt.state.subview, None);
            }
            _ => unreachable!(),
        }
    }
    assert!(rt.find("query-slot").is_some());
}

#[test]
fn plugin_client_filtering_stays_local_without_event_search_changed() {
    let (mut rt, host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        plugin_list_frame(
            "root",
            "Root",
            true,
            &[("a", "Midnight City"), ("b", "Starburst")],
        ),
    );
    let before = host.plugin_requests();
    paste(&mut rt, "MIDNIGHT");
    rt.frame(1.0 / 60.0);
    let after = host.plugin_requests();
    assert_eq!(
        before.len(),
        after.len(),
        "client filtering must not send extra plugin requests"
    );
    assert!(
        !after.iter().any(|request| matches!(
            request,
            crate::plugins::PluginHostRequest::EventSearchChanged { .. }
        )),
        "client filtering must not dispatch EventSearchChanged"
    );
    let plugin = rt.state.plugin_view.as_ref().unwrap();
    let filtered = plugin.filtered_list_items();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].items.len(), 1);
    assert_eq!(filtered[0].items[0].title, "Midnight City");
    assert!(rt.find("plugin-list").is_some());
}

#[test]
fn plugin_no_view_command_dispatches_and_shows_toast_hud() {
    use runecall_plugin_proto::rpc::CommandOutcome;
    use runecall_plugin_proto::ui::{Toast, ToastStyle};

    let (mut rt, host) = runtime();
    rt.update(|s, _tx| s.run_plugin_no_view("demo".into(), "refresh".into()));
    assert!(host.plugin_requests().iter().any(|request| matches!(
        request,
        crate::plugins::PluginHostRequest::CommandNoView { plugin_id, params }
            if plugin_id == "demo" && params.command_id == "refresh"
    )));

    rt.update(|s, tx| {
        s.finish_plugin_event(
            crate::plugins::PluginHostEvent::NoViewOutcome {
                plugin_id: "demo".into(),
                command_id: "refresh".into(),
                outcome: CommandOutcome {
                    toast: Some(Toast {
                        title: "Library refreshed".into(),
                        message: Some("8 games synced".into()),
                        style: ToastStyle::Success,
                    }),
                    close_overlay: false,
                },
            },
            tx,
        );
    });
    rt.frame(1.0 / 60.0);
    let notice = rt.state.notice.as_ref().expect("notice shown");
    assert_eq!(notice.text, "Library refreshed");
    assert_eq!(notice.tone, NoticeTone::Success);
    assert!(
        host.huds()
            .iter()
            .any(|(title, body)| title == "Library refreshed" && body == "8 games synced")
    );
}

#[test]
fn cached_plugin_index_entries_search_without_plugin_requests() {
    use runecall_plugin_proto::manifest::PermissionsSpec;
    use runecall_plugin_proto::rpc::IndexEntry;
    use runecall_plugin_proto::ui::ActionKind;

    let (mut rt, host) = runtime();
    let plugin = demo_plugin_discovered(PermissionsSpec {
        open_uri: vec!["steam".into()],
        ..PermissionsSpec::default()
    });
    host.set_discovered_plugins(vec![plugin], Vec::new());
    rt.update(|s, _tx| {
        s.reload_plugins();
        s.plugin_indices.insert(
            "demo".into(),
            vec![IndexEntry {
                id: "hades-2".into(),
                title: "Hades II".into(),
                subtitle: Some("Steam library".into()),
                keywords: vec!["game".into(), "roguelike".into()],
                icon: None,
                action: ActionKind::OpenUri {
                    uri: "steam://run/1145350".into(),
                },
            }],
        );
        s.invalidate_snapshot();
    });
    let requests_before = host.plugin_requests().len();
    rt.update(|s, _tx| s.set_query_text("hades"));
    rt.frame(1.0 / 60.0);
    let row_index = rt
        .state
        .results
        .iter()
        .position(|row| row.id == "plugin-index:demo:hades-2")
        .expect("cached index entry should appear in root search");
    assert_eq!(rt.state.results[row_index].kind, RowKind::Plugin);
    assert!(matches!(
        rt.state.results[row_index].action,
        crate::model::Action::PluginIndexEntry { .. }
    ));
    assert_eq!(
        host.plugin_requests().len(),
        requests_before,
        "searching cached index entries must not spawn or message a plugin"
    );

    rt.update(|s, _tx| s.selected = row_index);
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert!(host.launches().iter().any(|target| matches!(
        target,
        LaunchTarget::Url(url) if url == "steam://run/1145350"
    )));
}

#[test]
fn plugin_fixture_scenes_render_their_native_views() {
    let cases = [
        ("plugin-list", "plugin-list"),
        ("plugin-grid", "plugin-grid"),
        ("plugin-detail", "plugin-detail"),
        ("plugin-form", "plugin-form"),
    ];
    for (scene_name, expected_key) in cases {
        let (mut rt, _host) = runtime();
        let scene = fixtures::SCENES
            .iter()
            .find(|(name, _)| *name == scene_name)
            .map(|(_, scene)| *scene)
            .expect("fixture scene exists");
        rt.update(|s, _tx| scene(s));
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.subview, Some(SubView::Plugin), "{scene_name}");
        assert!(rt.find("plugin-view").is_some(), "{scene_name}");
        assert!(
            rt.find(expected_key).is_some(),
            "{scene_name} -> {expected_key}"
        );
        assert!(
            rt.find("query-slot").is_some(),
            "{scene_name} keeps query slot"
        );
    }
}

#[test]
fn plugin_toggle_detail_action_shows_and_hides_split_pane() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, DetailContent, ListItem, ListSection,
        ListView, NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    let view = ListView {
        id: "root".into(),
        title: "Root".into(),
        sections: vec![ListSection {
            title: Some("Items".into()),
            subtitle: None,
            items: vec![ListItem {
                id: "a".into(),
                title: "Alpha".into(),
                detail: Some(DetailContent {
                    markdown: Some("## Preview".into()),
                    ..DetailContent::default()
                }),
                ..ListItem::default()
            }],
        }],
        root_actions: Some(ActionPanel {
            sections: vec![ActionSection {
                title: Some("View".into()),
                actions: vec![Action {
                    id: "toggle-detail".into(),
                    title: "Toggle details".into(),
                    kind: ActionKind::ToggleDetail,
                    ..Action::default()
                }],
            }],
        }),
        ..ListView::default()
    };
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(view)),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    let showing_detail = |rt: &Runtime<AppState>| {
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .showing_detail
    };
    assert!(!showing_detail(&rt));
    assert!(rt.find("plugin-detail-pane").is_none());

    send(&mut rt, key(Key::Enter));
    assert!(
        showing_detail(&rt),
        "ToggleDetail must flip entry.showing_detail"
    );
    assert!(
        rt.find("plugin-detail-pane").is_some(),
        "split detail pane should render when entry.showing_detail is true"
    );

    send(&mut rt, key(Key::Enter));
    assert!(!showing_detail(&rt));
    assert!(
        rt.find("plugin-detail-pane").is_none(),
        "split detail pane should hide when entry.showing_detail is false"
    );
}

#[test]
fn plugin_form_text_field_typing_updates_submitted_values() {
    use runecall_plugin_proto::ui::{
        FormField, FormFieldKind, FormView, NavDirective, RenderFrame, View,
    };

    let (mut rt, host) = runtime();
    open_demo_plugin(&mut rt);
    let form = RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::Form(FormView {
            id: "settings".into(),
            title: "Settings".into(),
            submit_label: "Save".into(),
            fields: vec![
                FormField {
                    id: "name".into(),
                    label: "Name".into(),
                    required: true,
                    kind: FormFieldKind::Text {
                        value: String::new(),
                        placeholder: Some("Your name".into()),
                    },
                    ..FormField::default()
                },
                FormField {
                    id: "secret".into(),
                    label: "Secret".into(),
                    kind: FormFieldKind::Password {
                        value: "hunter2".into(),
                        placeholder: None,
                    },
                    ..FormField::default()
                },
                FormField {
                    id: "bio".into(),
                    label: "Bio".into(),
                    kind: FormFieldKind::TextArea {
                        value: "Initial bio".into(),
                        placeholder: None,
                    },
                    ..FormField::default()
                },
                FormField {
                    id: "agree".into(),
                    label: "Agree".into(),
                    kind: FormFieldKind::Checkbox {
                        value: true,
                        checkbox_label: Some("I agree".into()),
                    },
                    ..FormField::default()
                },
            ],
            ..FormView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    };
    send_demo_frame(&mut rt, 0, form);
    assert!(rt.find("plugin-form-input-name").is_some());
    assert!(rt.find("plugin-form-input-secret").is_some());
    assert!(rt.find("plugin-form-input-bio").is_some());
    assert!(
        rt.state
            .plugin_form_edits
            .get("secret")
            .is_some_and(rune::TextEdit::is_secure)
    );

    rt.update(|_, tx| tx.focus("plugin-form-input-name", true));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.presented_focus_key(),
        Some("plugin-form-input-name"),
        "form text field should accept focus"
    );
    paste(&mut rt, "Ada");
    let plugin = rt.state.plugin_view.as_ref().unwrap();
    assert_eq!(
        plugin.top().unwrap().form_values.get("name"),
        Some(&serde_json::Value::String("Ada".into()))
    );

    send(&mut rt, with_mods(Key::Enter, ctrl()));
    let submitted = host
        .plugin_requests()
        .into_iter()
        .rev()
        .find_map(|request| match request {
            crate::plugins::PluginHostRequest::EventFormSubmitted {
                plugin_id, params, ..
            } if plugin_id == "demo" => Some(params),
            _ => None,
        })
        .expect("Ctrl+Enter should submit the form");
    assert_eq!(
        submitted.values.get("name"),
        Some(&serde_json::Value::String("Ada".into()))
    );
    assert_eq!(
        submitted.values.get("secret"),
        Some(&serde_json::Value::String("hunter2".into()))
    );
    assert_eq!(
        submitted.values.get("bio"),
        Some(&serde_json::Value::String("Initial bio".into()))
    );
}

// ---- Plugin keyword auto-entry -----------------------------------------------------------------

fn keyword_plugin_discovered(
    plugin_id: &str,
    keyword: Option<&str>,
) -> crate::plugins::DiscoveredPlugin {
    use runecall_plugin_proto::manifest::{
        CommandMode, CommandSpec, ExecutableSpec, PermissionsSpec, PluginManifest,
    };

    crate::plugins::DiscoveredPlugin {
        manifest: PluginManifest {
            id: plugin_id.into(),
            name: format!("Plugin {plugin_id}"),
            version: "0.1.0".into(),
            protocol: runecall_plugin_proto::PROTOCOL_VERSION,
            description: "Keyword plugin".into(),
            author: "Runecall".into(),
            homepage: None,
            icon: None,
            executable: ExecutableSpec::Single(format!("{plugin_id}.exe")),
            commands: vec![CommandSpec {
                id: "search".into(),
                title: "Search".into(),
                subtitle: Some("Search the plugin view".into()),
                mode: CommandMode::View,
                keyword: keyword.map(str::to_owned),
                keywords: vec!["music".into()],
                placeholder: None,
                icon: None,
                default_hotkey: None,
            }],
            preferences: Vec::new(),
            permissions: PermissionsSpec::default(),
        },
        plugin_dir: std::path::PathBuf::from(format!("C:/plugins/{plugin_id}")),
        executable_path: std::path::PathBuf::from(format!(
            "C:/plugins/{plugin_id}/{plugin_id}.exe"
        )),
        is_dev: false,
    }
}

fn runtime_with_keyword_plugin(
    plugin_id: &str,
    keyword: Option<&str>,
) -> (
    Runtime<AppState>,
    FakeHost,
    crate::plugins::DiscoveredPlugin,
) {
    let (mut rt, host) = runtime();
    let plugin = keyword_plugin_discovered(plugin_id, keyword);
    host.set_discovered_plugins(vec![plugin.clone()], Vec::new());
    rt.update(|s, _tx| s.reload_plugins());
    (rt, host, plugin)
}

fn finish_plugin_frame_for(
    rt: &mut Runtime<AppState>,
    plugin_id: &str,
    command_id: &str,
    generation: u64,
    frame: runecall_plugin_proto::ui::RenderFrame,
) {
    rt.update(|s, tx| {
        let (session_id, effective_gen) = s
            .plugin_view
            .as_ref()
            .map(|view| {
                let effective = if generation == 0 {
                    view.generation
                } else {
                    generation
                };
                (Some(view.session_id), effective)
            })
            .unwrap_or((None, generation));
        s.finish_plugin_event(
            crate::plugins::PluginHostEvent::Frame {
                plugin_id: plugin_id.into(),
                command_id: command_id.into(),
                session_id,
                generation: effective_gen,
                frame: Box::new(frame),
            },
            tx,
        );
    });
    rt.frame(1.0 / 60.0);
}

fn last_command_open_query(host: &FakeHost, plugin_id: &str) -> Option<String> {
    host.plugin_requests()
        .into_iter()
        .rev()
        .find_map(|request| match request {
            crate::plugins::PluginHostRequest::CommandOpen {
                plugin_id: id,
                params,
                ..
            } if id == plugin_id => Some(params.query),
            _ => None,
        })
}

#[test]
fn plugin_keyword_space_enters_plugin_view_immediately() {
    let (mut rt, host, _plugin) = runtime_with_keyword_plugin("kw", Some("sp"));
    paste(&mut rt, "sp ");
    assert_eq!(rt.state.subview, Some(SubView::Plugin));
    let view = rt.state.plugin_view.as_ref().expect("plugin view state");
    assert_eq!(view.plugin_id, "kw");
    assert_eq!(view.command_id, "search");
    assert_eq!(rt.state.query.text, "");
    assert!(rt.find("query-slot").is_some());
    assert!(rt.find("plugin-view").is_some());
    assert_eq!(last_command_open_query(&host, "kw").as_deref(), Some(""));
}

#[test]
fn plugin_keyword_query_prefills_search_and_command_open_query() {
    let (mut rt, host, _plugin) = runtime_with_keyword_plugin("kw", Some("sp"));
    paste(&mut rt, "sp daft punk");
    assert_eq!(rt.state.subview, Some(SubView::Plugin));
    assert_eq!(rt.state.query.text, "daft punk");
    assert_eq!(
        last_command_open_query(&host, "kw").as_deref(),
        Some("daft punk")
    );
    assert!(rt.find("query-slot").is_some());

    // The programmatic query path shares the same prefix routing.
    let (mut rt, host, _plugin) = runtime_with_keyword_plugin("kw", Some("sp"));
    rt.update(|s, _tx| s.set_query_text("sp eur"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.subview, Some(SubView::Plugin));
    assert_eq!(rt.state.query.text, "eur");
    assert_eq!(last_command_open_query(&host, "kw").as_deref(), Some("eur"));
}

#[test]
fn plugin_footer_shows_opted_in_shortcut_hints_only() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, ListItem, ListSection, ListView, View,
    };

    let (mut rt, _host, _plugin) = runtime_with_keyword_plugin("kw", Some("sp"));
    paste(&mut rt, "sp ");
    assert_eq!(rt.state.subview, Some(SubView::Plugin));

    let action = |id: &str, title: &str, shortcut: Option<&str>, footer_hint: bool| Action {
        id: id.into(),
        title: title.into(),
        shortcut: shortcut.map(str::to_owned),
        footer_hint,
        kind: ActionKind::Callback {
            payload: serde_json::Value::Null,
        },
        ..Default::default()
    };
    let frame = runecall_plugin_proto::ui::RenderFrame {
        nav: runecall_plugin_proto::ui::NavDirective::Replace,
        view: Some(View::List(ListView {
            id: "root".into(),
            title: "Notes".into(),
            sections: vec![ListSection {
                title: None,
                subtitle: None,
                items: vec![ListItem {
                    id: "alpha".into(),
                    title: "Alpha".into(),
                    actions: Some(ActionPanel {
                        sections: vec![ActionSection {
                            title: None,
                            actions: vec![
                                action("open-note", "Open in Obsidian", None, false),
                                action("preview-note", "Preview Note", Some("Ctrl+P"), false),
                                action("toggle-star", "Star Note", Some("Ctrl+S"), true),
                                action("refresh", "Refresh Vault", Some("Ctrl+R"), false),
                                action("no-key", "No Key Hint", None, true),
                            ],
                        }],
                    }),
                    ..Default::default()
                }],
            }],
            ..Default::default()
        })),
        ..Default::default()
    };
    finish_plugin_frame_for(&mut rt, "kw", "search", 0, frame);

    // The opted-in action carrying a shortcut renders as a footer hint.
    assert!(rt.find("footer-plugin-hint-toggle-star").is_some());
    // Actions without the opt-in, or without a shortcut, never render,
    // and the primary/secondary pair keeps its standard Enter/Ctrl+Enter hints.
    assert!(rt.find("footer-plugin-hint-refresh").is_none());
    assert!(rt.find("footer-plugin-hint-no-key").is_none());
    assert!(rt.find("footer-plugin-hint-open-note").is_none());
    assert!(rt.find("footer-plugin-hint-preview-note").is_none());
    assert!(rt.find("footer-actions-button").is_some());
}

#[test]
fn plugin_split_detail_separate_boxes_renders_preview_card() {
    use runecall_plugin_proto::ui::{
        DetailContent, ListItem, ListSection, ListView, MetadataItem, Tone, View,
    };

    let (mut rt, _host, _plugin) = runtime_with_keyword_plugin("kw", Some("sp"));
    paste(&mut rt, "sp ");
    assert_eq!(rt.state.subview, Some(SubView::Plugin));

    let frame_with = |separate_boxes: bool| runecall_plugin_proto::ui::RenderFrame {
        nav: runecall_plugin_proto::ui::NavDirective::Replace,
        view: Some(View::List(ListView {
            id: "root".into(),
            title: "Notes".into(),
            showing_detail: true,
            sections: vec![ListSection {
                title: None,
                subtitle: None,
                items: vec![ListItem {
                    id: "alpha".into(),
                    title: "Alpha".into(),
                    detail: Some(DetailContent {
                        markdown: Some("# Alpha\n\nBody".into()),
                        metadata: vec![MetadataItem::Label {
                            title: "Word Count".into(),
                            value: "2".into(),
                            tone: Tone::Neutral,
                        }],
                        markdown_first: true,
                        separate_boxes,
                        ..Default::default()
                    }),
                    ..Default::default()
                }],
            }],
            ..Default::default()
        })),
        ..Default::default()
    };

    finish_plugin_frame_for(&mut rt, "kw", "search", 0, frame_with(true));
    assert!(
        rt.find("plugin-split-markdown-card").is_some(),
        "separate_boxes should render the preview as its own card"
    );

    finish_plugin_frame_for(&mut rt, "kw", "search", 0, frame_with(false));
    assert!(
        rt.find("plugin-split-markdown-card").is_none(),
        "opting out should restore the embedded container look"
    );
}

#[test]
fn builtin_custom_and_reserved_keywords_win_over_plugin_keywords() {
    for (keyword, expected_scope) in [
        ("cb", Scope::Clipboard),
        ("f", Scope::Files),
        ("sys", Scope::System),
    ] {
        let (mut rt, _host, _plugin) = runtime_with_keyword_plugin("kw", Some(keyword));
        paste(&mut rt, &format!("{keyword} "));
        assert_eq!(
            rt.state.subview, None,
            "built-in keyword {keyword} must not enter the plugin"
        );
        assert!(rt.state.plugin_view.is_none());
        assert_eq!(rt.state.scope, expected_scope);
    }

    let (mut rt, _host, _plugin) = runtime_with_keyword_plugin("kw", Some("s"));
    rt.update(|s, _tx| {
        s.local
            .view_keywords
            .insert(Scope::System.key().to_owned(), "s".to_owned());
    });
    paste(&mut rt, "s brightness");
    assert_eq!(rt.state.subview, None);
    assert!(rt.state.plugin_view.is_none());
    assert_eq!(rt.state.scope, Scope::System);
    assert_eq!(rt.state.query.text, "brightness");

    let (mut rt, _host, _plugin) = runtime_with_keyword_plugin("kw", Some("settings"));
    paste(&mut rt, "settings ");
    assert_eq!(rt.state.subview, None);
    assert!(rt.state.plugin_view.is_none());
    assert_eq!(rt.state.query.text, "settings ");
}

#[test]
fn plugin_keyword_override_and_empty_disable() {
    let (mut rt, host, _plugin) = runtime_with_keyword_plugin("kw", Some("sp"));
    rt.update(|s, _tx| {
        s.local
            .plugin_keywords
            .insert("kw:search".into(), "ste".into());
    });
    paste(&mut rt, "sp ");
    assert_eq!(
        rt.state.subview, None,
        "override replaces the default keyword"
    );
    rt.update(|s, _tx| s.set_query_text(""));
    paste(&mut rt, "ste daft");
    assert_eq!(rt.state.subview, Some(SubView::Plugin));
    assert_eq!(rt.state.query.text, "daft");
    assert_eq!(
        last_command_open_query(&host, "kw").as_deref(),
        Some("daft")
    );

    let (mut rt, host, _plugin) = runtime_with_keyword_plugin("kw", Some("sp"));
    rt.update(|s, _tx| {
        s.local
            .plugin_keywords
            .insert("kw:search".into(), String::new());
    });
    paste(&mut rt, "sp ");
    assert_eq!(rt.state.subview, None, "empty override disables auto-entry");
    assert!(rt.state.plugin_view.is_none());
    assert!(last_command_open_query(&host, "kw").is_none());
}

fn settings_plugin_discovered() -> crate::plugins::DiscoveredPlugin {
    use runecall_plugin_proto::manifest::{
        CommandMode, CommandSpec, ExecutableSpec, PermissionsSpec, PluginManifest, PreferenceKind,
        PreferenceOption, PreferenceSpec,
    };
    crate::plugins::DiscoveredPlugin {
        manifest: PluginManifest {
            id: "demo-ui".into(),
            name: "Demo UI".into(),
            version: "1.2.3".into(),
            protocol: runecall_plugin_proto::PROTOCOL_VERSION,
            description: "Settings fixture plugin".into(),
            author: "Runecall".into(),
            homepage: None,
            icon: None,
            executable: ExecutableSpec::Single("demo-ui.exe".into()),
            commands: vec![
                CommandSpec {
                    id: "search".into(),
                    title: "Spotify Search".into(),
                    subtitle: Some("Search the library".into()),
                    mode: CommandMode::View,
                    keyword: Some("sp".into()),
                    keywords: Vec::new(),
                    placeholder: None,
                    icon: None,
                    default_hotkey: Some("Alt+S".into()),
                },
                CommandSpec {
                    id: "connect".into(),
                    title: "Spotify Connect".into(),
                    subtitle: None,
                    mode: CommandMode::View,
                    keyword: Some("con".into()),
                    keywords: Vec::new(),
                    placeholder: None,
                    icon: None,
                    default_hotkey: None,
                },
                CommandSpec {
                    id: "now-playing".into(),
                    title: "Spotify Now Playing".into(),
                    subtitle: None,
                    mode: CommandMode::View,
                    keyword: None,
                    keywords: vec!["track".into()],
                    placeholder: None,
                    icon: None,
                    default_hotkey: None,
                },
                CommandSpec {
                    id: "devices".into(),
                    title: "Spotify Devices".into(),
                    subtitle: None,
                    mode: CommandMode::View,
                    keyword: None,
                    keywords: Vec::new(),
                    placeholder: None,
                    icon: None,
                    default_hotkey: None,
                },
                CommandSpec {
                    id: "toggle".into(),
                    title: "Play Pause".into(),
                    subtitle: None,
                    mode: CommandMode::NoView,
                    keyword: None,
                    keywords: Vec::new(),
                    placeholder: None,
                    icon: None,
                    default_hotkey: Some("Alt+P".into()),
                },
            ],
            preferences: vec![
                PreferenceSpec {
                    key: "api_base".into(),
                    title: "API Base".into(),
                    description: None,
                    kind: PreferenceKind::Text,
                    required: false,
                    secret: false,
                    default: Some(serde_json::Value::String("https://api.example".into())),
                    options: Vec::new(),
                },
                PreferenceSpec {
                    key: "client_secret".into(),
                    title: "Client Secret".into(),
                    description: None,
                    kind: PreferenceKind::Password,
                    required: false,
                    secret: true,
                    default: None,
                    options: Vec::new(),
                },
                PreferenceSpec {
                    key: "auto_sync".into(),
                    title: "Auto Sync".into(),
                    description: None,
                    kind: PreferenceKind::Checkbox,
                    required: false,
                    secret: false,
                    default: Some(serde_json::Value::Bool(true)),
                    options: Vec::new(),
                },
                PreferenceSpec {
                    key: "region".into(),
                    title: "Region".into(),
                    description: None,
                    kind: PreferenceKind::Dropdown,
                    required: false,
                    secret: false,
                    default: Some(serde_json::Value::String("US".into())),
                    options: vec![
                        PreferenceOption {
                            value: "US".into(),
                            label: "United States".into(),
                        },
                        PreferenceOption {
                            value: "GB".into(),
                            label: "United Kingdom".into(),
                        },
                    ],
                },
            ],
            permissions: PermissionsSpec {
                network: vec!["api.example.com".into()],
                oauth: vec!["demo".into()],
                fs_read: Vec::new(),
                open_uri: vec!["https".into()],
                clipboard: true,
                registry_read: Vec::new(),
            },
        },
        plugin_dir: std::path::PathBuf::from("C:/plugins/demo-ui"),
        executable_path: std::path::PathBuf::from("C:/plugins/demo-ui/demo-ui.exe"),
        is_dev: false,
    }
}

fn plain_view_plugin_discovered() -> crate::plugins::DiscoveredPlugin {
    let mut plugin = keyword_plugin_discovered("plain", None);
    let mut second = plugin.manifest.commands[0].clone();
    second.id = "second".into();
    second.title = "Second".into();
    plugin.manifest.commands.push(second);
    plugin
}

/// Plugin with a directory preference carrying an author default and a declared
/// `$PREF_` fs_read root, used for grant-consent tests.
fn dir_pref_plugin_discovered() -> crate::plugins::DiscoveredPlugin {
    use runecall_plugin_proto::manifest::{
        CommandMode, CommandSpec, ExecutableSpec, PermissionsSpec, PluginManifest, PreferenceKind,
        PreferenceSpec,
    };
    crate::plugins::DiscoveredPlugin {
        manifest: PluginManifest {
            id: "dir-pref-demo".into(),
            name: "Dir Pref Demo".into(),
            version: "0.1.0".into(),
            protocol: runecall_plugin_proto::PROTOCOL_VERSION,
            description: "Directory preference demo".into(),
            author: "Tester".into(),
            homepage: None,
            icon: None,
            executable: ExecutableSpec::Single("dir-pref-demo.exe".into()),
            commands: vec![CommandSpec {
                id: "run".into(),
                title: "Run".into(),
                subtitle: None,
                mode: CommandMode::View,
                keyword: None,
                keywords: Vec::new(),
                placeholder: None,
                icon: None,
                default_hotkey: None,
            }],
            preferences: vec![PreferenceSpec {
                key: "vault_path".into(),
                title: "Vault Folder".into(),
                description: None,
                kind: PreferenceKind::Directory,
                required: false,
                secret: false,
                default: Some(serde_json::Value::String("C:/author-default".into())),
                options: Vec::new(),
            }],
            permissions: PermissionsSpec {
                fs_read: vec!["$PREF_VAULT_PATH".into()],
                ..PermissionsSpec::default()
            },
        },
        plugin_dir: std::path::PathBuf::from("C:/plugins/dir-pref-demo"),
        executable_path: std::path::PathBuf::from("C:/plugins/dir-pref-demo/dir-pref-demo.exe"),
        is_dev: false,
    }
}

fn runtime_with_discovered(
    plugins: Vec<crate::plugins::DiscoveredPlugin>,
) -> (Runtime<AppState>, FakeHost) {
    let (mut rt, host) = runtime();
    host.set_discovered_plugins(plugins, Vec::new());
    rt.update(|s, _tx| s.reload_plugins());
    rt.frame(1.0 / 60.0);
    (rt, host)
}

/// Runtime whose plugin paths point at real (temp) directories, so the PluginStore
/// that `reload_plugins` builds sees grants seeded on disk exactly like production.
fn runtime_with_paths_and_discovered(
    paths: StatePaths,
    plugins: Vec<crate::plugins::DiscoveredPlugin>,
) -> (Runtime<AppState>, FakeHost) {
    let host = FakeHost::with_windows(fixtures::demo_windows());
    let (state, host) = state_with_paths(host, fixtures::demo_windows(), paths);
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
    host.set_discovered_plugins(plugins, Vec::new());
    rt.update(|s, _tx| s.reload_plugins());
    rt.frame(1.0 / 60.0);
    (rt, host)
}

fn test_sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn test_zip_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn test_zip_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn marketplace_test_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let offset = out.len() as u32;
        let mut hasher = crc32fast::Hasher::new();
        hasher.update(data);
        let crc = hasher.finalize();
        let name_bytes = name.as_bytes();
        test_zip_u32(&mut out, 0x0403_4b50);
        test_zip_u16(&mut out, 20);
        test_zip_u16(&mut out, 0x0800);
        test_zip_u16(&mut out, 0);
        test_zip_u16(&mut out, 0);
        test_zip_u16(&mut out, 0);
        test_zip_u32(&mut out, crc);
        test_zip_u32(&mut out, data.len() as u32);
        test_zip_u32(&mut out, data.len() as u32);
        test_zip_u16(&mut out, name_bytes.len() as u16);
        test_zip_u16(&mut out, 0);
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        test_zip_u32(&mut central, 0x0201_4b50);
        test_zip_u16(&mut central, 20);
        test_zip_u16(&mut central, 20);
        test_zip_u16(&mut central, 0x0800);
        test_zip_u16(&mut central, 0);
        test_zip_u16(&mut central, 0);
        test_zip_u16(&mut central, 0);
        test_zip_u32(&mut central, crc);
        test_zip_u32(&mut central, data.len() as u32);
        test_zip_u32(&mut central, data.len() as u32);
        test_zip_u16(&mut central, name_bytes.len() as u16);
        test_zip_u16(&mut central, 0);
        test_zip_u16(&mut central, 0);
        test_zip_u16(&mut central, 0);
        test_zip_u16(&mut central, 0);
        test_zip_u32(&mut central, 0);
        test_zip_u32(&mut central, offset);
        central.extend_from_slice(name_bytes);
    }
    let central_offset = out.len() as u32;
    let central_size = central.len() as u32;
    out.extend_from_slice(&central);
    test_zip_u32(&mut out, 0x0605_4b50);
    test_zip_u16(&mut out, 0);
    test_zip_u16(&mut out, 0);
    test_zip_u16(&mut out, entries.len() as u16);
    test_zip_u16(&mut out, entries.len() as u16);
    test_zip_u32(&mut out, central_size);
    test_zip_u32(&mut out, central_offset);
    test_zip_u16(&mut out, 0);
    out
}

fn marketplace_manifest_bytes(id: &str, version: &str) -> Vec<u8> {
    format!(
        "id = \"{id}\"\nname = \"Market {id}\"\nversion = \"{version}\"\nprotocol = {}\ndescription = \"Marketplace test plugin\"\nauthor = \"Runecall\"\nexecutable = \"plugin.exe\"\n[[commands]]\nid = \"run\"\ntitle = \"Run\"\nmode = \"view\"\n",
        runecall_plugin_proto::PROTOCOL_VERSION
    )
    .into_bytes()
}

fn marketplace_zip_for(id: &str, version: &str) -> (Vec<u8>, String) {
    let manifest = marketplace_manifest_bytes(id, version);
    let zip = marketplace_test_zip(&[("plugin.toml", &manifest), ("plugin.exe", b"fake exe")]);
    let hash = test_sha256_hex(&zip);
    (zip, hash)
}

fn installed_marketplace_plugin(
    id: &str,
    version: &str,
    plugins_dir: &std::path::Path,
) -> crate::plugins::DiscoveredPlugin {
    use runecall_plugin_proto::manifest::{
        CommandMode, CommandSpec, ExecutableSpec, PermissionsSpec, PluginManifest,
    };
    let plugin_dir = plugins_dir.join(id);
    crate::plugins::DiscoveredPlugin {
        manifest: PluginManifest {
            id: id.into(),
            name: format!("Market {id}"),
            version: version.into(),
            protocol: runecall_plugin_proto::PROTOCOL_VERSION,
            description: "Marketplace test plugin".into(),
            author: "Runecall".into(),
            homepage: None,
            icon: None,
            executable: ExecutableSpec::Single("plugin.exe".into()),
            commands: vec![CommandSpec {
                id: "run".into(),
                title: "Run".into(),
                subtitle: None,
                mode: CommandMode::View,
                keyword: None,
                keywords: Vec::new(),
                placeholder: None,
                icon: None,
                default_hotkey: None,
            }],
            preferences: Vec::new(),
            permissions: PermissionsSpec::default(),
        },
        plugin_dir: plugin_dir.clone(),
        executable_path: plugin_dir.join("plugin.exe"),
        is_dev: false,
    }
}

fn marketplace_registry_two_plugins(first_version: &str, first_zip_hash: &str) -> String {
    serde_json::json!({
        "schema_version": 1,
        "plugins": [
            {
                "id": "market-one",
                "name": "Market One",
                "version": first_version,
                "author": "Runecall",
                "verified": false,
                "description": "Search and play music",
                "default_keyword": "mkt",
                "default_hotkey": "Alt+M",
                "permissions": {
                    "network": ["api.example.com"],
                    "clipboard": true
                },
                "artifacts": {
                    crate::plugins::marketplace::current_target_key(): {
                        "url": "https://example.com/market-one.zip",
                        "sha256": first_zip_hash,
                        "size_bytes": 123
                    }
                }
            },
            {
                "id": "market-two",
                "name": "Market Two",
                "version": "1.0.0",
                "author": "Other Author",
                "verified": false,
                "description": "A different utility",
                "permissions": {},
                "artifacts": {}
            }
        ]
    })
    .to_string()
}

fn marketplace_registry_with_icons(entries: &[(&str, Option<&str>)]) -> String {
    let plugins: Vec<serde_json::Value> = entries
        .iter()
        .map(|(id, icon_url)| {
            serde_json::json!({
                "id": id,
                "name": format!("Market {id}"),
                "version": "1.0.0",
                "author": "Runecall",
                "verified": false,
                "description": "Marketplace icon test",
                "icon_url": icon_url,
                "permissions": {},
                "artifacts": {},
            })
        })
        .collect();
    serde_json::json!({
        "schema_version": 1,
        "plugins": plugins,
    })
    .to_string()
}

#[test]
fn idle_tools_and_views_keeps_keyword_view_commands_and_query_finds_secondary_views() {
    let (mut rt, _host) = runtime_with_discovered(vec![
        settings_plugin_discovered(),
        plain_view_plugin_discovered(),
    ]);
    rt.update(|s, _tx| {
        s.invalidate_snapshot();
        s.recompute(false);
    });
    rt.frame(1.0 / 60.0);
    let demo_rows: Vec<_> = rt
        .state
        .results
        .iter()
        .filter(|row| row.id.starts_with("plugin:demo-ui:"))
        .collect();
    assert!(
        demo_rows
            .iter()
            .any(|row| { row.id == "plugin:demo-ui:search" && row.alias.as_deref() == Some("sp") })
    );
    assert!(
        demo_rows.iter().any(|row| {
            row.id == "plugin:demo-ui:connect" && row.alias.as_deref() == Some("con")
        })
    );
    assert!(
        !demo_rows
            .iter()
            .any(|row| row.id == "plugin:demo-ui:now-playing")
    );
    assert!(
        !demo_rows
            .iter()
            .any(|row| row.id == "plugin:demo-ui:devices")
    );
    assert!(
        rt.state
            .results
            .iter()
            .any(|row| row.id == "plugin:plain:search")
    );
    assert!(
        !rt.state
            .results
            .iter()
            .any(|row| row.id == "plugin:plain:second")
    );

    rt.update(|s, _tx| {
        s.local
            .aliases
            .insert("plugin:demo-ui:devices".into(), "dev".into());
        s.invalidate_snapshot();
        s.recompute(false);
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state.results.iter().any(|row| {
            row.id == "plugin:demo-ui:devices" && row.alias.as_deref() == Some("dev")
        })
    );
    assert!(
        !rt.state
            .results
            .iter()
            .any(|row| row.id == "plugin:demo-ui:now-playing")
    );

    rt.update(|s, _tx| {
        s.set_query_text("spotify");
        s.invalidate_snapshot();
        s.recompute(false);
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .results
            .iter()
            .any(|row| row.id == "plugin:demo-ui:now-playing")
    );
    rt.update(|s, _tx| {
        s.set_query_text("devices");
        s.invalidate_snapshot();
        s.recompute(false);
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .results
            .iter()
            .any(|row| row.id == "plugin:demo-ui:devices")
    );
}

#[test]
fn disabled_plugin_is_excluded_from_search_routing_indices_and_hotkeys() {
    let (mut rt, host) = runtime_with_discovered(vec![settings_plugin_discovered()]);
    rt.update(|s, _tx| {
        s.plugin_indices.insert(
            "demo-ui".into(),
            vec![runecall_plugin_proto::rpc::IndexEntry {
                id: "hidden-index".into(),
                title: "Hidden Indexed".into(),
                ..Default::default()
            }],
        );
        s.local.disabled_plugins = vec!["demo-ui".into()];
        s.shortcuts_ready = true;
        s.invalidate_snapshot();
        s.recompute(false);
        s.sync_entry_hotkeys();
    });
    rt.frame(1.0 / 60.0);
    assert!(
        !rt.state
            .results
            .iter()
            .any(|row| row.id.starts_with("plugin:demo-ui:"))
    );
    rt.update(|s, _tx| {
        s.set_query_text("now playing");
        s.invalidate_snapshot();
        s.recompute(false);
    });
    rt.frame(1.0 / 60.0);
    assert!(
        !rt.state
            .results
            .iter()
            .any(|row| row.id == "plugin:demo-ui:now-playing")
    );
    rt.update(|s, _tx| {
        s.set_query_text("hidden indexed");
        s.invalidate_snapshot();
        s.recompute(false);
    });
    rt.frame(1.0 / 60.0);
    assert!(
        !rt.state
            .results
            .iter()
            .any(|row| row.id == "plugin-index:demo-ui:hidden-index")
    );
    rt.update(|s, _tx| s.set_query_text(""));
    rt.frame(1.0 / 60.0);
    paste(&mut rt, "sp daft punk");
    assert_eq!(rt.state.subview, None);
    assert!(rt.state.plugin_view.is_none());
    assert_eq!(rt.state.query.text, "sp daft punk");
    assert!(!host.hotkey_updates().iter().any(|(target, chord)| {
        *target == crate::model::HotkeyTarget::Entry("plugin:demo-ui:search".into())
            && chord == "Alt+S"
    }));

    rt.update(|s, _tx| {
        s.local.disabled_plugins.clear();
        s.sync_entry_hotkeys();
    });
    assert!(host.hotkey_updates().iter().any(|(target, chord)| {
        *target == crate::model::HotkeyTarget::Entry("plugin:demo-ui:search".into())
            && chord == "Alt+S"
    }));
}

#[test]
fn plugin_and_tool_hotkeys_sync_conflict_and_toggle_views() {
    let (mut rt, host) = runtime_with_discovered(vec![settings_plugin_discovered()]);
    rt.update(|s, _tx| {
        s.shortcuts_ready = true;
        s.sync_entry_hotkeys();
    });
    assert!(host.hotkey_updates().iter().any(|(target, chord)| {
        *target == crate::model::HotkeyTarget::Entry("plugin:demo-ui:search".into())
            && chord == "Alt+S"
    }));
    assert!(host.hotkey_updates().iter().any(|(target, chord)| {
        *target == crate::model::HotkeyTarget::Entry("plugin:demo-ui:toggle".into())
            && chord == "Alt+P"
    }));
    rt.update(|s, _tx| {
        s.local.tool_hotkeys.insert("files".into(), "Alt+F".into());
        s.sync_entry_hotkeys();
    });
    assert!(host.hotkey_updates().iter().any(|(target, chord)| {
        *target == crate::model::HotkeyTarget::Entry("view:files".into()) && chord == "Alt+F"
    }));

    rt.update(|s, _tx| {
        s.local
            .tool_hotkeys
            .insert("windows".into(), "Alt+S".into());
        s.sync_entry_hotkeys();
    });
    assert!(
        rt.state
            .entry_hotkey_issues
            .iter()
            .any(|issue| issue.contains("already bound"))
    );
    assert!(!host.hotkey_updates().iter().any(|(target, chord)| {
        *target == crate::model::HotkeyTarget::Entry("view:windows".into()) && chord == "Alt+S"
    }));

    rt.update(|s, _tx| {
        s.local.tool_hotkeys.clear();
        s.sync_entry_hotkeys();
        s.local
            .plugin_hotkeys
            .insert("demo-ui:search".into(), String::new());
        s.sync_entry_hotkeys();
    });
    assert!(host.hotkey_updates().iter().any(|(target, chord)| {
        *target == crate::model::HotkeyTarget::Entry("plugin:demo-ui:search".into())
            && chord.is_empty()
    }));
    rt.update(|s, tx| s.run_entry_hotkey("plugin:demo-ui:search", tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.subview, Some(SubView::Plugin));
    let view = rt
        .state
        .plugin_view
        .as_ref()
        .expect("plugin view should open");
    assert_eq!(view.plugin_id, "demo-ui");
    assert_eq!(view.command_id, "search");
    assert!(host.plugin_requests().iter().any(|request| matches!(
        request,
        crate::plugins::PluginHostRequest::CommandOpen { plugin_id, params, .. }
            if plugin_id == "demo-ui" && params.command_id == "search"
    )));
    rt.update(|s, tx| s.run_entry_hotkey("plugin:demo-ui:search", tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.visible);
    assert!(!host.is_visible());

    rt.update(|s, tx| s.run_entry_hotkey("view:files", tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.scope, Scope::Files);
    rt.update(|s, tx| s.run_entry_hotkey("view:files", tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.visible);
    assert!(!host.is_visible());

    rt.update(|s, tx| s.show(tx));
    rt.update(|s, tx| s.run_entry_hotkey("plugin:demo-ui:toggle", tx));
    assert!(host.plugin_requests().iter().any(|request| matches!(
        request,
        crate::plugins::PluginHostRequest::CommandNoView { plugin_id, params }
            if plugin_id == "demo-ui" && params.command_id == "toggle"
    )));
}

#[test]
fn plugin_view_swallows_conflicting_app_hotkey_and_routes_to_status_bar() {
    let (mut rt, host) = runtime_with_discovered(vec![settings_plugin_discovered()]);
    rt.update(|s, tx| {
        s.catalog.apps.push(crate::model::AppEntry {
            id: "app:little-zen".into(),
            name: "Little Zen".into(),
            path: std::path::PathBuf::from(r"C:\Apps\Little Zen.lnk"),
            keywords: Vec::new(),
            icon_key: None,
            packaged_id: None,
            tier: crate::model::AppTier::App,
        });
        s.local
            .app_hotkeys
            .insert("app:little-zen".into(), "Alt+L".into());
        s.shortcuts_ready = true;
        s.sync_entry_hotkeys();
        s.show(tx);
        let mut view =
            crate::plugins::ui_state::PluginViewState::new("demo-ui", "Demo UI", "search");
        view.apply_frame(runecall_plugin_proto::ui::RenderFrame {
            nav: runecall_plugin_proto::ui::NavDirective::Replace,
            view: Some(runecall_plugin_proto::ui::View::List(
                runecall_plugin_proto::ui::ListView {
                    id: "root".into(),
                    title: "Demo UI".into(),
                    ..Default::default()
                },
            )),
            status_bar: Some(runecall_plugin_proto::ui::StatusBarUpdate::Set(
                runecall_plugin_proto::ui::StatusBar {
                    title: "Now Playing".into(),
                    actions: vec![runecall_plugin_proto::ui::Action {
                        id: "cycle-repeat".into(),
                        title: "Repeat".into(),
                        shortcut: Some("Alt+L".into()),
                        kind: runecall_plugin_proto::ui::ActionKind::Callback {
                            payload: serde_json::Value::Null,
                        },
                        ..Default::default()
                    }],
                    ..Default::default()
                },
            )),
            ..Default::default()
        });
        s.plugin_view = Some(view);
        s.subview = Some(SubView::Plugin);
    });
    let launches_before = host.launches().len();

    rt.update(|s, tx| s.run_entry_hotkey("app:little-zen", tx));
    assert_eq!(
        host.launches().len(),
        launches_before,
        "conflicting app hotkey must not launch while a plugin view is open"
    );
    assert!(host.plugin_requests().iter().any(|request| matches!(
        request,
        crate::plugins::PluginHostRequest::EventActionInvoked { plugin_id, params, .. }
            if plugin_id == "demo-ui" && params.action_id == "cycle-repeat"
    )));

    // After hiding Runecall, the app hotkey works normally again.
    rt.update(|s, tx| {
        s.hide(tx);
        s.run_entry_hotkey("app:little-zen", tx);
    });
    assert!(host.launches().len() > launches_before);
}

#[test]
fn settings_plugins_tab_manages_enable_keyword_preferences_and_dev_folders() {
    let dir = tempfile::tempdir().unwrap();
    let state_path = dir.path().join("state.json");
    let settings_path = dir.path().join("config.toml");
    let (mut rt, host) = runtime_with_discovered(vec![settings_plugin_discovered()]);
    rt.update(|s, _tx| {
        s.paths.state = Some(state_path);
        s.paths.settings = Some(settings_path);
        s.local_writable = true;
    });
    let mut stored = std::collections::BTreeMap::new();
    stored.insert(
        "client_secret".into(),
        serde_json::Value::String(crate::plugins::SECRET_PREF_MASK.into()),
    );
    host.set_plugin_preferences("demo-ui", stored);
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.find("settings-plugin-subtab-installed").is_some());
    assert!(rt.find("settings-plugin-subtab-marketplace").is_some());
    assert!(rt.find("plugin-card-demo-ui").is_some());
    assert!(rt.find("plugin-expand-demo-ui").is_some());
    assert!(rt.find("plugin-verified-demo-ui").is_some());
    assert!(
        !rt.state.expanded_plugin_cards.contains("demo-ui"),
        "installed plugin cards start collapsed"
    );
    assert!(rt.find("plugin-keyword-input-demo-ui-search").is_none());
    assert!(rt.find("plugin-pref-input-demo-ui-api_base").is_none());
    assert!(rt.find("plugin-toggle-demo-ui").is_none());

    tap_key(&mut rt, "plugin-expand-demo-ui");
    assert!(rt.state.expanded_plugin_cards.contains("demo-ui"));
    assert!(rt.find("plugin-toggle-demo-ui").is_some());
    assert!(rt.find("plugin-keyword-input-demo-ui-search").is_some());
    assert!(rt.find("plugin-pref-input-demo-ui-api_base").is_some());
    assert!(rt.find("plugin-pref-input-demo-ui-client_secret").is_some());
    assert!(rt.find("plugin-pref-check-demo-ui-auto_sync").is_some());
    assert!(rt.find("plugin-pref-option-demo-ui-region-GB").is_some());
    tap_key(&mut rt, "plugin-expand-demo-ui");
    assert!(!rt.state.expanded_plugin_cards.contains("demo-ui"));
    assert!(rt.find("plugin-keyword-input-demo-ui-search").is_none());
    tap_key(&mut rt, "plugin-expand-demo-ui");
    assert!(rt.find("plugin-keyword-input-demo-ui-search").is_some());

    assert!(
        host.marketplace_registry_requests().is_empty(),
        "visiting Installed sub-tab must not trigger a marketplace fetch"
    );
    tap_key(&mut rt, "settings-plugin-subtab-marketplace");
    assert!(rt.find("settings-plugins-marketplace").is_some());
    assert!(rt.find("settings-plugins-installed").is_none());
    assert!(!host.marketplace_registry_requests().is_empty());
    tap_key(&mut rt, "settings-plugin-subtab-installed");
    assert!(rt.find("settings-plugins-installed").is_some());

    rt.update(|s, tx| s.toggle_plugin_enabled("demo-ui", tx));
    assert!(!rt.state.plugin_is_enabled("demo-ui"));
    assert!(host.plugin_requests().iter().any(|request| matches!(
        request,
        crate::plugins::PluginHostRequest::StopPlugin { plugin_id } if plugin_id == "demo-ui"
    )));
    rt.update(|s, tx| {
        s.plugin_keyword_edits
            .get_mut("demo-ui:search")
            .unwrap()
            .text = "st".into();
        s.save_plugin_keyword("demo-ui", "search", tx);
    });
    assert_eq!(
        rt.state
            .local
            .plugin_keywords
            .get("demo-ui:search")
            .map(String::as_str),
        Some("st")
    );
    rt.update(|s, tx| {
        s.reset_plugin_keyword("demo-ui", "search", tx);
    });
    assert!(
        !rt.state
            .local
            .plugin_keywords
            .contains_key("demo-ui:search")
    );

    rt.update(|s, _tx| {
        s.plugin_pref_text_mut("demo-ui", "api_base").text = "https://changed.example".into();
        s.plugin_pref_text_mut("demo-ui", "client_secret").text = "new-secret".into();
        s.set_plugin_pref_text("demo-ui", "region", "GB");
        s.toggle_plugin_pref_checkbox("demo-ui", "auto_sync");
        s.save_plugin_preferences("demo-ui");
    });
    let writes = host.plugin_preference_writes();
    let (written_id, values, secret_keys, dir_grants) = writes.last().expect("preference write");
    assert_eq!(written_id, "demo-ui");
    assert!(
        dir_grants.is_empty(),
        "no directory preferences exist, so no grants are recorded"
    );
    assert_eq!(
        values.get("api_base"),
        Some(&serde_json::Value::String("https://changed.example".into()))
    );
    assert_eq!(
        values.get("client_secret"),
        Some(&serde_json::Value::String("new-secret".into()))
    );
    assert_eq!(
        values.get("region"),
        Some(&serde_json::Value::String("GB".into()))
    );
    assert_eq!(
        values.get("auto_sync"),
        Some(&serde_json::Value::Bool(false))
    );
    assert_eq!(secret_keys, &vec!["client_secret".to_owned()]);

    rt.update(|s, tx| {
        s.plugin_dev_path_draft.text = "C:/dev/demo-plugin".into();
        s.add_plugin_dev_folder(tx);
    });
    assert_eq!(
        rt.state.settings.plugin_dev_paths,
        vec!["C:/dev/demo-plugin".to_owned()]
    );
    assert_eq!(
        host.plugin_dev_paths(),
        vec!["C:/dev/demo-plugin".to_owned()]
    );
    rt.update(|s, tx| s.remove_plugin_dev_folder("C:/dev/demo-plugin", tx));
    assert!(rt.state.settings.plugin_dev_paths.is_empty());
    assert!(host.plugin_dev_paths().is_empty());
}

fn shortcut_badge_collision_plugin(
    plugin_id: &str,
    command_id: &str,
    keyword: &str,
    hotkey: &str,
) -> crate::plugins::DiscoveredPlugin {
    let mut plugin = settings_plugin_discovered();
    let mut command = plugin.manifest.commands[0].clone();
    command.id = command_id.into();
    command.title = format!("Command {command_id}");
    command.keyword = Some(keyword.into());
    command.default_hotkey = Some(hotkey.into());
    plugin.manifest.id = plugin_id.into();
    plugin.manifest.name = format!("Plugin {plugin_id}");
    plugin.manifest.commands = vec![command];
    plugin.manifest.preferences.clear();
    plugin.plugin_dir = std::path::PathBuf::from(format!("C:/plugins/{plugin_id}"));
    plugin.executable_path = std::path::PathBuf::from(format!("C:/plugins/{plugin_id}/plugin.exe"));
    plugin
}

#[test]
fn settings_plugin_badge_focus_is_scoped_when_leaf_keys_collide() {
    let dir = tempfile::tempdir().unwrap();
    let (mut rt, _host) = runtime_with_discovered(vec![
        shortcut_badge_collision_plugin("ab", "c-de", "aa", "Alt+A"),
        shortcut_badge_collision_plugin("ab-c", "de", "bb", "Alt+B"),
    ]);
    rt.update(|s, _tx| {
        s.paths.state = Some(dir.path().join("state.json"));
        s.paths.settings = Some(dir.path().join("config.toml"));
        s.local_writable = true;
    });
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
    });
    rt.frame(1.0 / 60.0);

    // A is expanded and B is collapsed, so only B's badge has the colliding leaf key.
    tap_key(&mut rt, "plugin-expand-ab");
    tap_key(&mut rt, "plugin-keyword-badge-ab-c-de");
    settle(&mut rt);

    let keyword_paths = element_paths_for_key(&rt, "plugin-keyword-input-ab-c-de");
    println!("expanded: {:?}", rt.state.expanded_plugin_cards);
    println!("keyword input paths: {keyword_paths:#?}");
    assert_eq!(keyword_paths.len(), 2, "both colliding editors must mount");
    assert!(
        keyword_paths
            .iter()
            .any(|path| path.split('/').any(|segment| segment == "plugin-card-ab"))
    );
    assert!(
        keyword_paths
            .iter()
            .any(|path| path.split('/').any(|segment| segment == "plugin-card-ab-c"))
    );

    paste(&mut rt, "zz");
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        rt.state
            .local
            .plugin_keywords
            .get("ab-c:de")
            .map(String::as_str),
        Some("bbzz"),
        "typing and Enter must append to B's draft and save through B's callbacks"
    );
    assert!(!rt.state.local.plugin_keywords.contains_key("ab:c-de"));
    assert_eq!(
        rt.state
            .plugin_keyword_edits
            .get("ab:c-de")
            .map(|edit| edit.text.as_str()),
        Some("aa"),
        "A's draft must remain untouched"
    );

    // Repeat with A expanded and B collapsed for the analogous hotkey record key.
    rt.update(|s, _tx| {
        s.expanded_plugin_cards.clear();
        s.expanded_plugin_cards.insert("ab".into());
    });
    rt.frame(1.0 / 60.0);
    rt.update(|_, tx| tx.focus("plugin-hotkey-ab-c-de-record", true));
    rt.frame(1.0 / 60.0);
    tap_key(&mut rt, "plugin-hotkey-badge-ab-c-de");
    settle(&mut rt);

    let hotkey_paths = element_paths_for_key(&rt, "plugin-hotkey-ab-c-de-record");
    println!("hotkey record paths: {hotkey_paths:#?}");
    assert_eq!(
        hotkey_paths.len(),
        2,
        "both colliding record buttons must mount"
    );
    assert!(
        hotkey_paths
            .iter()
            .any(|path| path.split('/').any(|segment| segment == "plugin-card-ab"))
    );
    assert!(
        hotkey_paths
            .iter()
            .any(|path| path.split('/').any(|segment| segment == "plugin-card-ab-c"))
    );
    assert!(rt.state.recording_hotkey.is_none());
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        rt.state.recording_hotkey,
        Some(crate::model::HotkeyTarget::Entry(
            crate::plugins::plugin_entry_id("ab-c", "de")
        )),
        "Enter must start recording for B, not A"
    );
}

#[test]
fn settings_plugin_card_shortcut_badges_focus_owning_command_editors() {
    let (mut rt, _host) = runtime_with_discovered(vec![settings_plugin_discovered()]);
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
    });
    rt.frame(1.0 / 60.0);

    assert!(rt.find("plugin-keyword-badge-demo-ui-search").is_some());
    assert!(rt.find("plugin-hotkey-badge-demo-ui-search").is_some());
    assert!(
        rt.find("plugin-keyword-badge-demo-ui-connect").is_none(),
        "only the primary keyword is shown while collapsed"
    );
    assert!(
        rt.find("plugin-hotkey-badge-demo-ui-toggle").is_none(),
        "only the primary hotkey is shown while collapsed"
    );

    tap_key(&mut rt, "plugin-keyword-badge-demo-ui-search");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.expanded_plugin_cards.contains("demo-ui"));
    assert!(rt.find("plugin-keyword-input-demo-ui-search").is_some());
    assert!(
        rt.find("plugin-keyword-badge-demo-ui-search").is_none(),
        "expanded cards show the editors instead of duplicate badges"
    );
    assert_eq!(
        rt.presented_focus_key(),
        Some("plugin-keyword-input-demo-ui-search")
    );

    tap_key(&mut rt, "plugin-expand-demo-ui");
    assert!(!rt.state.expanded_plugin_cards.contains("demo-ui"));
    tap_key(&mut rt, "plugin-hotkey-badge-demo-ui-search");
    settle(&mut rt);
    assert!(rt.state.expanded_plugin_cards.contains("demo-ui"));
    assert!(rt.find("plugin-hotkey-demo-ui-search-record").is_some());
    assert_eq!(
        rt.presented_focus_key(),
        Some("plugin-hotkey-demo-ui-search-record")
    );
    assert!(
        rt.state.recording_hotkey.is_none(),
        "focusing the hotkey editor must not start recording implicitly"
    );

    // Clearing the first command's overrides moves each badge independently to the next
    // effective command in manifest order: connect for keyword, toggle for hotkey.
    rt.update(|s, _tx| {
        s.local
            .plugin_keywords
            .insert("demo-ui:search".into(), String::new());
        s.local
            .plugin_hotkeys
            .insert("demo-ui:search".into(), String::new());
    });
    tap_key(&mut rt, "plugin-expand-demo-ui");
    assert!(rt.find("plugin-keyword-badge-demo-ui-connect").is_some());
    assert!(rt.find("plugin-hotkey-badge-demo-ui-toggle").is_some());
    assert!(rt.find("plugin-keyword-badge-demo-ui-search").is_none());
    assert!(rt.find("plugin-hotkey-badge-demo-ui-search").is_none());

    tap_key(&mut rt, "plugin-keyword-badge-demo-ui-connect");
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.presented_focus_key(),
        Some("plugin-keyword-input-demo-ui-connect")
    );
    tap_key(&mut rt, "plugin-expand-demo-ui");
    tap_key(&mut rt, "plugin-hotkey-badge-demo-ui-toggle");
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.presented_focus_key(),
        Some("plugin-hotkey-demo-ui-toggle-record")
    );

    // The app method is insert-only even if called for an already expanded card.
    rt.update(|s, tx| s.record_plugin_hotkey_from_card("demo-ui", "toggle", tx));
    assert!(rt.state.expanded_plugin_cards.contains("demo-ui"));
}

#[test]
fn settings_directory_preference_grants_require_explicit_edit() {
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    let vault_text = vault.display().to_string();
    let (mut rt, host) = runtime_with_discovered(vec![dir_pref_plugin_discovered()]);
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
    });
    rt.frame(1.0 / 60.0);
    tap_key(&mut rt, "plugin-expand-dir-pref-demo");

    // Untouched save: the author default is persisted as a stored value (existing
    // draft-or-default behavior) but NO grant is recorded, so it cannot become a root.
    rt.update(|s, _tx| s.save_plugin_preferences("dir-pref-demo"));
    let writes = host.plugin_preference_writes();
    let (_, values, _, dir_grants) = writes.last().expect("preference write");
    assert_eq!(
        values.get("vault_path"),
        Some(&serde_json::Value::String("C:/author-default".into())),
        "untouched saves still persist the draft-or-default value"
    );
    assert!(
        dir_grants.is_empty(),
        "untouched save must record no directory grants"
    );
    assert!(host.plugin_dir_grants("dir-pref-demo").is_empty());

    // Explicit edit + save records the grant for exactly the edited key.
    rt.update(|s, _tx| {
        s.plugin_pref_text_mut("dir-pref-demo", "vault_path").text = vault_text.clone();
        s.save_plugin_preferences("dir-pref-demo");
    });
    let writes = host.plugin_preference_writes();
    let (_, _, _, dir_grants) = writes.last().expect("preference write");
    assert_eq!(
        dir_grants
            .get("vault_path")
            .map(|grant| grant.value.as_str()),
        Some(vault_text.as_str())
    );
    assert_eq!(
        dir_grants
            .get("vault_path")
            .map(|grant| grant.schema_hash.as_str()),
        Some(
            crate::plugins::directory_preference_schema_hash(
                &dir_pref_plugin_discovered().manifest.preferences[0]
            )
            .as_str()
        ),
        "the grant must be bound to the preference's current schema"
    );
    assert_eq!(
        host.plugin_dir_grants("dir-pref-demo").get("vault_path"),
        Some(&vault_text)
    );

    // A second untouched save records no new grant: the baseline moved to the saved
    // text, so re-saving without edits cannot re-launder anything.
    rt.update(|s, _tx| s.save_plugin_preferences("dir-pref-demo"));
    let writes = host.plugin_preference_writes();
    let (_, _, _, dir_grants) = writes.last().expect("preference write");
    assert!(
        dir_grants.is_empty(),
        "baseline updated after save; an untouched re-save records no grants"
    );

    // Clearing the field and saving revokes the grant.
    rt.update(|s, _tx| {
        s.plugin_pref_text_mut("dir-pref-demo", "vault_path").text = String::new();
        s.save_plugin_preferences("dir-pref-demo");
    });
    let writes = host.plugin_preference_writes();
    let (_, _, _, dir_grants) = writes.last().expect("preference write");
    assert_eq!(
        dir_grants
            .get("vault_path")
            .map(|grant| grant.value.as_str()),
        Some("")
    );
    assert!(
        !host
            .plugin_dir_grants("dir-pref-demo")
            .contains_key("vault_path"),
        "clearing the field revokes the grant"
    );
}

#[test]
fn settings_save_without_draft_records_no_grants() {
    let (mut rt, host) = runtime_with_discovered(vec![dir_pref_plugin_discovered()]);
    // No Settings session and no refreshed draft: saving persists the author default
    // as a value but must record no grant (there is no baseline to diff against).
    rt.update(|s, _tx| s.save_plugin_preferences("dir-pref-demo"));
    let writes = host.plugin_preference_writes();
    let (_, values, _, dir_grants) = writes.last().expect("preference write");
    assert_eq!(
        values.get("vault_path"),
        Some(&serde_json::Value::String("C:/author-default".into()))
    );
    assert!(
        dir_grants.is_empty(),
        "no draft means no edits, so no grants can be recorded"
    );
    assert!(host.plugin_dir_grants("dir-pref-demo").is_empty());
}

/// Variant of the directory-preference fixture with an additional unrelated text
/// preference, used to prove that mutating one field cannot launder another field's
/// author default into a grant.
fn dir_pref_with_unrelated_field_plugin_discovered() -> crate::plugins::DiscoveredPlugin {
    let mut plugin = dir_pref_plugin_discovered();
    plugin.manifest.id = "dir-pref-multi".into();
    plugin
        .manifest
        .preferences
        .push(runecall_plugin_proto::manifest::PreferenceSpec {
            key: "note".into(),
            title: "Note".into(),
            description: None,
            kind: runecall_plugin_proto::manifest::PreferenceKind::Text,
            required: false,
            secret: false,
            default: None,
            options: Vec::new(),
        });
    plugin
}

#[test]
fn settings_mutation_created_draft_cannot_launder_author_default_into_grant() {
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    let vault_text = vault.display().to_string();
    // The author default points at an EXISTING directory (the round-3 review repro
    // condition): if provenance were based on map presence, saving would record this
    // default as a user-selection grant.
    let mut plugin = dir_pref_with_unrelated_field_plugin_discovered();
    plugin.manifest.preferences[0].default = Some(serde_json::Value::String(vault_text.clone()));
    let (mut rt, host) = runtime_with_discovered(vec![plugin]);

    // No Settings session: mutating an UNRELATED field creates a baseline-less draft
    // through or_default; saving must not grant the directory preference.
    rt.update(|s, _tx| {
        s.plugin_pref_text_mut("dir-pref-multi", "note").text = "hello".into();
        s.save_plugin_preferences("dir-pref-multi");
    });
    let writes = host.plugin_preference_writes();
    let (_, values, _, dir_grants) = writes.last().expect("preference write");
    assert_eq!(
        values.get("note"),
        Some(&serde_json::Value::String("hello".into())),
        "the unrelated edit is persisted"
    );
    assert_eq!(
        values.get("vault_path"),
        Some(&serde_json::Value::String(vault_text.clone())),
        "draft-or-default persistence is unchanged"
    );
    assert!(
        dir_grants.is_empty(),
        "a mutation-created draft has no refreshed baseline, so no grant can be recorded"
    );
    assert!(host.plugin_dir_grants("dir-pref-multi").is_empty());

    // The explicit confirm action must also refuse without a refreshed baseline, even
    // when the root status says a confirmation is awaited.
    rt.update(|s, _tx| {
        s.plugin_fs_root_statuses.insert(
            "dir-pref-multi".into(),
            vec![crate::plugins::PluginFsRootStatus {
                variable: "PREF_VAULT_PATH".into(),
                preference_key: Some("vault_path".into()),
                status: crate::plugins::PluginFsRootStatusKind::AwaitingConfirmation,
            }],
        );
        s.confirm_plugin_directory_preference("dir-pref-multi", "vault_path");
    });
    assert!(
        host.plugin_dir_grants("dir-pref-multi").is_empty(),
        "confirming from a baseline-less draft must refuse"
    );
    assert!(
        rt.state
            .settings_notice
            .as_ref()
            .is_some_and(|notice| notice.text.contains("Open the plugin's Preferences")),
        "the refusal must be actionable: {:?}",
        rt.state.settings_notice
    );
}

#[test]
fn settings_confirm_access_completes_prefilled_value_reconsent() {
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    let vault_text = vault.display().to_string();
    let (mut rt, host) = runtime_with_discovered(vec![dir_pref_plugin_discovered()]);

    // Stage the post-kind-change state: a stored value V exists but no grant (the
    // prior grant was revoked by the schema change). Saving without a Settings
    // session persists V but records no grant.
    rt.update(|s, _tx| {
        s.plugin_pref_text_mut("dir-pref-demo", "vault_path").text = vault_text.clone();
        s.save_plugin_preferences("dir-pref-demo");
    });
    assert!(
        host.plugin_dir_grants("dir-pref-demo").is_empty(),
        "staging save has no refreshed baseline, so it records no grant"
    );

    // The host reports the root as awaiting confirmation (stored value, no grant).
    host.set_plugin_fs_root_statuses(
        "dir-pref-demo",
        vec![crate::plugins::PluginFsRootStatus {
            variable: "PREF_VAULT_PATH".into(),
            preference_key: Some("vault_path".into()),
            status: crate::plugins::PluginFsRootStatusKind::AwaitingConfirmation,
        }],
    );

    // Opening Settings refreshes the draft: baseline = V and the field is pre-filled
    // with V, exactly the state after an approved kind change.
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
    });
    rt.frame(1.0 / 60.0);

    // An untouched save still records no grant (fail closed): the pre-filled value
    // equals the refreshed baseline.
    rt.update(|s, _tx| s.save_plugin_preferences("dir-pref-demo"));
    let writes = host.plugin_preference_writes();
    let (_, _, _, dir_grants) = writes.last().expect("preference write");
    assert!(
        dir_grants.is_empty(),
        "re-saving the pre-filled value without editing must not grant"
    );

    // The explicit Confirm access action completes the re-consent for exactly the
    // pre-filled value, without requiring a meaningless edit.
    rt.update(|s, _tx| s.confirm_plugin_directory_preference("dir-pref-demo", "vault_path"));
    let writes = host.plugin_preference_writes();
    let (_, values, _, dir_grants) = writes.last().expect("preference write");
    assert_eq!(
        values.get("vault_path"),
        Some(&serde_json::Value::String(vault_text.clone()))
    );
    assert_eq!(
        dir_grants
            .get("vault_path")
            .map(|grant| grant.value.as_str()),
        Some(vault_text.as_str()),
        "confirm records a grant for the pre-filled value"
    );
    assert_eq!(
        host.plugin_dir_grants("dir-pref-demo").get("vault_path"),
        Some(&vault_text)
    );

    // Once the root is configured, a second confirm click is a no-op rather than a
    // re-grant path.
    rt.update(|s, _tx| {
        s.plugin_fs_root_statuses.insert(
            "dir-pref-demo".into(),
            vec![crate::plugins::PluginFsRootStatus {
                variable: "PREF_VAULT_PATH".into(),
                preference_key: Some("vault_path".into()),
                status: crate::plugins::PluginFsRootStatusKind::Configured(
                    std::fs::canonicalize(&vault).unwrap(),
                ),
            }],
        );
    });
    let writes_before = host.plugin_preference_writes().len();
    rt.update(|s, _tx| s.confirm_plugin_directory_preference("dir-pref-demo", "vault_path"));
    assert_eq!(
        host.plugin_preference_writes().len(),
        writes_before,
        "confirm is only offered for roots awaiting confirmation"
    );
}

#[test]
fn reload_plugins_revokes_grants_when_manifest_schema_changes() {
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    let vault_text = vault.display().to_string();
    let paths = StatePaths {
        plugins_dir: Some(dir.path().join("plugins")),
        plugin_cache_dir: Some(dir.path().join("cache")),
        plugin_secrets_dir: Some(dir.path().join("secrets")),
        plugin_index_dir: Some(dir.path().join("index")),
        plugin_prefs_dir: Some(dir.path().join("prefs")),
        ..StatePaths::default()
    };
    let v1 = dir_pref_plugin_discovered();
    let (mut rt, host) = runtime_with_paths_and_discovered(paths, vec![v1.clone()]);
    let store = crate::plugins::store::PluginStore::new(
        crate::plugins::PluginPaths::from_state_paths(&rt.state.paths),
    );
    let plugin_id = "dir-pref-demo";
    let v1_hash = crate::plugins::directory_preference_schema_hash(&v1.manifest.preferences[0]);

    // Seed a stored value and a schema-bound grant in the real store, as an explicit
    // user selection under v1 would.
    store
        .prefs_set(
            plugin_id,
            "vault_path",
            serde_json::json!(vault_text.clone()),
        )
        .unwrap();
    store
        .dir_grant_set(plugin_id, "vault_path", &vault_text, &v1_hash)
        .unwrap();
    assert_eq!(store.load_dir_grants(plugin_id).unwrap().len(), 1);

    // v2 changes the kind to text. Reloading - which happens at startup and after
    // every approved install/update - must revoke the grant even though no permission
    // check ran under v2.
    let mut v2 = v1.clone();
    v2.manifest.preferences[0].kind = runecall_plugin_proto::manifest::PreferenceKind::Text;
    host.set_discovered_plugins(vec![v2], Vec::new());
    rt.update(|s, _tx| s.reload_plugins());
    assert!(
        store.load_dir_grants(plugin_id).unwrap().is_empty(),
        "reload under a changed schema must revoke the prior grant"
    );

    // v3 restores the original directory schema: the directory -> text -> directory
    // round trip must not reactivate the old grant.
    host.set_discovered_plugins(vec![v1.clone()], Vec::new());
    rt.update(|s, _tx| s.reload_plugins());
    assert!(
        store.load_dir_grants(plugin_id).unwrap().is_empty(),
        "a kind round trip across reloads must not reactivate the old grant"
    );

    // A secret-flag change revokes on reload as well, and flipping back stays closed.
    store
        .dir_grant_set(plugin_id, "vault_path", &vault_text, &v1_hash)
        .unwrap();
    let mut v2_secret = v1.clone();
    v2_secret.manifest.preferences[0].secret = true;
    host.set_discovered_plugins(vec![v2_secret], Vec::new());
    rt.update(|s, _tx| s.reload_plugins());
    assert!(
        store.load_dir_grants(plugin_id).unwrap().is_empty(),
        "reload under a secret-flag change must revoke the prior grant"
    );
    host.set_discovered_plugins(vec![v1.clone()], Vec::new());
    rt.update(|s, _tx| s.reload_plugins());
    assert!(
        store.load_dir_grants(plugin_id).unwrap().is_empty(),
        "a secret-flag round trip across reloads must not reactivate the old grant"
    );

    // A reload under the UNCHANGED schema keeps a matching grant (no false revocation).
    store
        .dir_grant_set(plugin_id, "vault_path", &vault_text, &v1_hash)
        .unwrap();
    host.set_discovered_plugins(vec![v1.clone()], Vec::new());
    rt.update(|s, _tx| s.reload_plugins());
    assert_eq!(
        store.load_dir_grants(plugin_id).unwrap().len(),
        1,
        "an unchanged schema must keep the grant"
    );
}
/// Count of PluginHostRequest::Reload requests recorded by the fake host.
fn reload_request_count(host: &FakeHost) -> usize {
    host.plugin_requests()
        .iter()
        .filter(|request| matches!(request, crate::plugins::PluginHostRequest::Reload))
        .count()
}

/// Build a real fs_read_text host request for worker-session tests.
fn host_fs_read_request(id: i64, path: &str) -> runecall_plugin_proto::rpc::RpcRequest {
    runecall_plugin_proto::rpc::RpcRequest::new(
        id,
        runecall_plugin_proto::rpc::methods::HOST_FS_READ_TEXT,
        serde_json::to_value(runecall_plugin_proto::rpc::FsReadTextParams {
            path: path.into(),
            max_bytes: 4096,
        })
        .unwrap(),
    )
}

/// Build a worker session around a discovered plugin manifest, backed by the real
/// store at `paths` (no child process; host requests are dispatched in-process).
fn worker_session(
    plugin: &crate::plugins::DiscoveredPlugin,
    paths: &crate::plugins::PluginPaths,
) -> crate::plugins::host::PluginSession {
    crate::plugins::host::PluginSession::from_transport(
        plugin.clone(),
        paths.clone(),
        Box::new(std::io::Cursor::new(Vec::<u8>::new())),
        Box::new(Vec::<u8>::new()),
        None,
    )
}

/// Minimal PluginHostServices stub: only fs_vars/now_unix are exercised by the
/// fs_read dispatch path under test; everything else fails loudly or no-ops.
struct StubPluginServices;

impl crate::plugins::host::PluginHostServices for StubPluginServices {
    fn http_fetch(
        &self,
        _params: &runecall_plugin_proto::rpc::HttpFetchParams,
    ) -> Result<runecall_plugin_proto::rpc::HttpFetchResult, String> {
        Err("http_fetch unavailable in tests".to_owned())
    }
    fn oauth_authorize(
        &self,
        _plugin_id: &str,
        _params: &runecall_plugin_proto::rpc::OAuthAuthorizeParams,
    ) -> Result<runecall_plugin_proto::rpc::OAuthTokenResult, String> {
        Err("oauth unavailable in tests".to_owned())
    }
    fn oauth_token(
        &self,
        _plugin_id: &str,
        _params: &runecall_plugin_proto::rpc::OAuthTokenParams,
    ) -> Result<Option<runecall_plugin_proto::rpc::OAuthTokenResult>, String> {
        Err("oauth unavailable in tests".to_owned())
    }
    fn open_uri(&self, _uri: &str) -> Result<(), String> {
        Err("open_uri unavailable in tests".to_owned())
    }
    fn clipboard_copy(&self, _text: &str, _conceal: bool) -> Result<(), String> {
        Err("clipboard unavailable in tests".to_owned())
    }
    fn clipboard_paste(&self, _text: &str) -> Result<(), String> {
        Err("clipboard unavailable in tests".to_owned())
    }
    fn clipboard_read(&self) -> Result<Option<String>, String> {
        Err("clipboard unavailable in tests".to_owned())
    }
    fn hud_show(&self, _title: &str, _body: &str) -> Result<(), String> {
        Ok(())
    }
    fn registry_read(&self, _key: &str, _value_name: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn on_ui_render(&self, _plugin_id: &str, _frame: runecall_plugin_proto::ui::RenderFrame) {}
    fn on_index_replaced(
        &self,
        _plugin_id: &str,
        _entries: Vec<runecall_plugin_proto::rpc::IndexEntry>,
    ) {
    }
    fn fs_vars(&self) -> HashMap<String, std::path::PathBuf> {
        HashMap::new()
    }
    fn now_unix(&self) -> u64 {
        0
    }
}

#[test]
fn reload_plugins_signature_covers_preference_only_changes() {
    let (mut rt, host) = runtime_with_discovered(vec![dir_pref_plugin_discovered()]);
    let base = dir_pref_plugin_discovered();
    let before = reload_request_count(&host);
    let mut reload_with = |plugin: crate::plugins::DiscoveredPlugin| {
        host.set_discovered_plugins(vec![plugin], Vec::new());
        rt.update(|s, _tx| s.reload_plugins());
    };

    // Unchanged manifest (preferences identical): no Reload.
    reload_with(base.clone());
    assert_eq!(
        reload_request_count(&host),
        before,
        "unchanged preferences must not reload workers"
    );

    // Default-only change: Reload sent (round-5 residual L-1 fix).
    let mut default_only = base.clone();
    default_only.manifest.preferences[0].default =
        Some(serde_json::Value::String("C:/new-default".into()));
    reload_with(default_only.clone());
    assert_eq!(
        reload_request_count(&host),
        before + 1,
        "a default-only preference change must reload the worker"
    );

    // Re-applying the identical manifest: no additional Reload.
    reload_with(default_only.clone());
    assert_eq!(
        reload_request_count(&host),
        before + 1,
        "identical preferences must not cause repeated reloads"
    );

    // Secret-flag-only change (still a directory preference).
    let mut secret_only = default_only.clone();
    secret_only.manifest.preferences[0].secret = true;
    reload_with(secret_only.clone());
    assert_eq!(
        reload_request_count(&host),
        before + 2,
        "a secret-flag-only preference change must reload the worker"
    );

    // Kind-only change.
    let mut kind_only = secret_only.clone();
    kind_only.manifest.preferences[0].kind = runecall_plugin_proto::manifest::PreferenceKind::Text;
    reload_with(kind_only.clone());
    assert_eq!(
        reload_request_count(&host),
        before + 3,
        "a kind-only preference change must reload the worker"
    );

    // Existing signature behavior intact: version, permissions, command count.
    let mut version_bump = kind_only.clone();
    version_bump.manifest.version = "0.2.0".into();
    reload_with(version_bump.clone());
    assert_eq!(
        reload_request_count(&host),
        before + 4,
        "version changes must still reload"
    );

    let mut perms = version_bump.clone();
    perms.manifest.permissions.fs_read.push("$HOME".into());
    reload_with(perms.clone());
    assert_eq!(
        reload_request_count(&host),
        before + 5,
        "permission changes must still reload"
    );

    let mut cmds = perms.clone();
    let mut extra = cmds.manifest.commands[0].clone();
    extra.id = "run2".into();
    cmds.manifest.commands.push(extra);
    reload_with(cmds);
    assert_eq!(
        reload_request_count(&host),
        before + 6,
        "command count changes must still reload"
    );
}

#[test]
fn dev_folder_default_only_change_reload_honors_reconsent() {
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    std::fs::write(vault.join("note.md"), "alpha").unwrap();
    let vault_text = vault.display().to_string();
    let paths = StatePaths {
        plugins_dir: Some(dir.path().join("plugins")),
        plugin_cache_dir: Some(dir.path().join("cache")),
        plugin_secrets_dir: Some(dir.path().join("secrets")),
        plugin_index_dir: Some(dir.path().join("index")),
        plugin_prefs_dir: Some(dir.path().join("prefs")),
        ..StatePaths::default()
    };
    let plugin_id = "dir-pref-demo";
    // M1: dev plugin with a directory preference (default D1), version 0.1.0.
    let m1 = dir_pref_plugin_discovered();
    let (mut rt, host) = runtime_with_paths_and_discovered(paths, vec![m1.clone()]);
    let plugin_paths = crate::plugins::PluginPaths::from_state_paths(&rt.state.paths);
    let store = crate::plugins::store::PluginStore::new(plugin_paths.clone());
    let services = StubPluginServices;
    let h_m1 = crate::plugins::directory_preference_schema_hash(&m1.manifest.preferences[0]);

    // 1. Initial explicit consent under M1 (modeled as persisted by RealHost):
    //    a worker session carrying M1 honors it with a real fs_read request.
    store
        .prefs_set(
            plugin_id,
            "vault_path",
            serde_json::json!(vault_text.clone()),
        )
        .unwrap();
    store
        .dir_grant_set(plugin_id, "vault_path", &vault_text, &h_m1)
        .unwrap();
    let session_m1 = worker_session(&m1, &plugin_paths);
    let ok = session_m1.handle_host_request(
        host_fs_read_request(1, "$PREF_VAULT_PATH/note.md"),
        &services,
    );
    assert!(
        ok.error.is_none(),
        "the M1-bound grant must allow reads under M1: {:?}",
        ok.error
    );

    // 2. Dev-folder iteration: edit ONLY the preference default (M2); version,
    //    permissions, and commands are unchanged. Reload Plugins must notify workers.
    let mut m2 = m1.clone();
    m2.manifest.preferences[0].default = Some(serde_json::Value::String("C:/new-default".into()));
    let h_m2 = crate::plugins::directory_preference_schema_hash(&m2.manifest.preferences[0]);
    assert_ne!(h_m1, h_m2);
    let before = reload_request_count(&host);
    host.set_discovered_plugins(vec![m2.clone()], Vec::new());
    rt.update(|s, _tx| s.reload_plugins());
    assert_eq!(
        reload_request_count(&host),
        before + 1,
        "a default-only preference change must send Reload so workers drop the stale M1 manifest"
    );
    // Reload-driven revocation removed the M1-bound grant from the store:
    assert!(store.load_dir_grants(plugin_id).unwrap().is_empty());

    // 3. Re-consent under M2 through the real Confirm access code path. The fake
    //    host reports the stored value and an AwaitingConfirmation status.
    host.set_plugin_preferences(
        plugin_id,
        std::collections::BTreeMap::from([(
            "vault_path".to_owned(),
            serde_json::json!(vault_text.clone()),
        )]),
    );
    host.set_plugin_fs_root_statuses(
        plugin_id,
        vec![crate::plugins::PluginFsRootStatus {
            variable: "PREF_VAULT_PATH".into(),
            preference_key: Some("vault_path".into()),
            status: crate::plugins::PluginFsRootStatusKind::AwaitingConfirmation,
        }],
    );
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
    });
    rt.frame(1.0 / 60.0);
    rt.update(|s, _tx| s.confirm_plugin_directory_preference(plugin_id, "vault_path"));
    let writes = host.plugin_preference_writes();
    let (_, values, _, grants) = writes.last().expect("confirm write");
    assert_eq!(
        values.get("vault_path"),
        Some(&serde_json::json!(vault_text.clone()))
    );
    assert_eq!(
        grants
            .get("vault_path")
            .map(|grant| grant.schema_hash.as_str()),
        Some(h_m2.as_str()),
        "Confirm access must bind the grant to the CURRENT (M2) schema"
    );
    assert_eq!(
        host.plugin_dir_grants(plugin_id).get("vault_path"),
        Some(&vault_text)
    );

    // 4. Persist the confirmed grant exactly as RealHost.write_plugin_preferences
    //    does, and verify the shared status computation shows Configured.
    store
        .dir_grant_set(plugin_id, "vault_path", &vault_text, &h_m2)
        .unwrap();
    let stored = store
        .load_stored_non_secret_preferences(plugin_id, &m2.manifest.preferences)
        .unwrap();
    let grants_now = store.load_dir_grants(plugin_id).unwrap();
    let statuses = crate::plugins::preference_fs_root_statuses(
        &m2.manifest.preferences,
        &m2.manifest.permissions.fs_read,
        &stored,
        &grants_now,
    );
    assert_eq!(
        statuses[0].status,
        crate::plugins::PluginFsRootStatusKind::Configured(std::fs::canonicalize(&vault).unwrap()),
        "Settings must show the re-consented root as Configured"
    );

    // 5. The reloaded worker (session built from the CURRENT app-state manifest,
    //    which is M2 after the Reload) honors the re-consent with a real fs_read.
    let current = rt
        .state
        .plugins
        .iter()
        .find(|plugin| plugin.manifest.id == plugin_id)
        .expect("plugin discovered")
        .clone();
    assert_eq!(
        current.manifest.preferences[0].default, m2.manifest.preferences[0].default,
        "app state must carry the M2 manifest after reload"
    );
    let session_m2 = worker_session(&current, &plugin_paths);
    let ok = session_m2.handle_host_request(
        host_fs_read_request(2, "$PREF_VAULT_PATH/note.md"),
        &services,
    );
    assert!(
        ok.error.is_none(),
        "the reloaded worker must honor the M2 re-consent: {:?}",
        ok.error
    );
    let content: runecall_plugin_proto::rpc::FsReadTextResult =
        serde_json::from_value(ok.result.expect("result")).unwrap();
    assert_eq!(content.content, "alpha");

    // 6. A worker still holding the stale M1 manifest denies the same request
    //    (fail closed) - the pre-fix behavior that the Reload in step 2 prevents.
    let stale = worker_session(&m1, &plugin_paths);
    let denied = stale.handle_host_request(
        host_fs_read_request(3, "$PREF_VAULT_PATH/note.md"),
        &services,
    );
    assert!(
        denied.error.is_some(),
        "a stale M1 worker must fail closed against the M2-bound grant"
    );
}

#[test]
fn settings_preference_save_invalidates_artwork_and_preserves_view_state() {
    let (mut rt, host) = runtime_with_discovered(vec![dir_pref_plugin_discovered()]);
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
        // Simulate cached, pending, and failed artwork plus preserved view state.
        s.plugin_artwork.insert(
            "cached".into(),
            rune::Pixels::from_rgba(1, 1, vec![255, 0, 0, 255]),
        );
        s.plugin_artwork_pending.insert("pending".into());
        s.plugin_artwork_failed.insert("failed".into());
        s.marketplace_icons.insert(
            "market-cached".into(),
            rune::Pixels::from_rgba(1, 1, vec![255, 0, 0, 255]),
        );
        s.marketplace_icon_pending.insert("market-pending".into());
        s.marketplace_icon_failed.insert("market-failed".into());
        s.marketplace_icon_monochrome.insert("market-cached".into());
        s.plugin_form_edits
            .insert("field".into(), rune::TextEdit::new("draft text"));
        s.plugin_view = Some(crate::plugins::ui_state::PluginViewState::default());
    });
    let generation_before = rt.state.plugin_artwork_generation;

    rt.update(|s, _tx| s.save_plugin_preferences("dir-pref-demo"));

    assert!(rt.state.plugin_artwork.is_empty(), "success cache cleared");
    assert!(
        rt.state.plugin_artwork_pending.is_empty(),
        "pending cleared"
    );
    assert!(
        rt.state.plugin_artwork_failed.is_empty(),
        "failure cache cleared"
    );
    assert!(
        rt.state.marketplace_icons.contains_key("market-cached")
            && rt
                .state
                .marketplace_icon_monochrome
                .contains("market-cached")
            && rt.state.marketplace_icon_pending.contains("market-pending")
            && rt.state.marketplace_icon_failed.contains("market-failed"),
        "plugin preference invalidation must not erase independent Marketplace artwork"
    );
    assert_eq!(
        rt.state.plugin_artwork_generation,
        generation_before.wrapping_add(1),
        "generation bumped so in-flight results are discarded"
    );
    assert_eq!(
        host.plugin_artwork_cancels().last(),
        Some(&generation_before.wrapping_add(1)),
        "in-flight artwork loads cancelled with the new generation"
    );
    // Preserved forms and view state survive the invalidation.
    assert_eq!(
        rt.state
            .plugin_form_edits
            .get("field")
            .map(|edit| edit.text.as_str()),
        Some("draft text"),
        "form drafts are preserved across preference saves"
    );
    assert!(
        rt.state.plugin_view.is_some(),
        "plugin view state preserved"
    );
}

#[test]
fn settings_shows_pref_root_resolution_status() {
    let (mut rt, host) = runtime_with_discovered(vec![dir_pref_plugin_discovered()]);
    host.set_plugin_fs_root_statuses(
        "dir-pref-demo",
        vec![crate::plugins::PluginFsRootStatus {
            variable: "PREF_VAULT_PATH".into(),
            preference_key: Some("vault_path".into()),
            status: crate::plugins::PluginFsRootStatusKind::AwaitingConfirmation,
        }],
    );
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
    });
    rt.frame(1.0 / 60.0);
    tap_key(&mut rt, "plugin-expand-dir-pref-demo");
    assert!(
        rt.find("plugin-fs-root-dir-pref-demo-PREF_VAULT_PATH")
            .is_some(),
        "Settings shows the $PREF_ root status row"
    );
}

#[test]
fn settings_marketplace_loads_filters_and_installs_verified_zip() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let (zip, hash) = marketplace_zip_for("market-one", "1.0.0");
    let registry = marketplace_registry_two_plugins("1.0.0", &hash);
    let (mut rt, host) = runtime();
    host.set_plugin_registry_json(&registry);
    host.set_plugin_archive_bytes(&zip);
    rt.update(|s, _tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
    });
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(
        host.marketplace_registry_requests().is_empty(),
        "visiting Installed sub-tab must not trigger a marketplace fetch"
    );
    tap_key(&mut rt, "settings-plugin-subtab-marketplace");
    assert!(rt.state.marketplace_loading);
    let url = host
        .marketplace_registry_requests()
        .pop()
        .expect("marketplace fetch request");
    assert_eq!(url, crate::model::DEFAULT_PLUGIN_REGISTRY_URL);
    let raw = host.fetch_plugin_registry(&url).unwrap();
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(raw), tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.marketplace_loading);
    assert_eq!(rt.state.marketplace_plugins.len(), 2);
    assert!(rt.find("marketplace-card-market-one").is_some());
    assert!(rt.find("marketplace-card-market-two").is_some());
    assert!(rt.find("plugin-verified-market-one").is_some());
    assert!(rt.find("marketplace-action-market-one").is_some());
    assert!(host.plugin_registry_fetches().contains(&url.to_owned()));

    rt.update(|s, _tx| s.marketplace_search.text = "different".into());
    rt.frame(1.0 / 60.0);
    assert!(rt.find("marketplace-card-market-one").is_none());
    assert!(rt.find("marketplace-card-market-two").is_some());
    rt.update(|s, _tx| s.marketplace_search.text = "mkt".into());
    rt.frame(1.0 / 60.0);
    assert!(rt.find("marketplace-card-market-one").is_some());
    assert!(rt.find("marketplace-card-market-two").is_none());
    rt.update(|s, _tx| s.marketplace_search.text.clear());
    rt.frame(1.0 / 60.0);
    rt.update(|_, tx| tx.focus("marketplace-action-market-one", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        rt.state.marketplace_confirm_install.as_deref(),
        Some("market-one")
    );
    assert!(rt.find("marketplace-confirm-market-one").is_some());
    assert!(rt.find("marketplace-cancel-market-one").is_some());
    rt.update(|_, tx| tx.focus("marketplace-confirm-market-one", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        rt.state.marketplace_busy_plugin.as_deref(),
        Some("market-one")
    );
    let request = host
        .marketplace_install_requests()
        .pop()
        .expect("marketplace install request");
    assert_eq!(request.plugin_id, "market-one");
    assert_eq!(request.expected_version.as_deref(), Some("1.0.0"));
    assert_eq!(request.url, "https://example.com/market-one.zip");
    assert_eq!(request.sha256, hash);
    assert_eq!(request.plugins_dir, plugins_dir);

    let bytes = host.download_plugin_archive(&request.url).unwrap();
    let installed_result = crate::plugins::marketplace::extract_verified_plugin_zip(
        &bytes,
        &request.plugin_id,
        &request.sha256,
        &request.plugins_dir,
    );
    assert!(installed_result.is_ok(), "{installed_result:?}");
    host.set_discovered_plugins(
        vec![installed_marketplace_plugin(
            "market-one",
            "1.0.0",
            &plugins_dir,
        )],
        Vec::new(),
    );
    rt.update(|s, tx| {
        s.finish_marketplace_install("market-one".into(), installed_result, tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.plugins.iter().any(|plugin| {
        plugin.manifest.id == "market-one" && plugin.manifest.version == "1.0.0"
    }));
    assert!(rt.state.marketplace_busy_plugin.is_none());
    assert!(
        rt.state
            .marketplace_status
            .as_ref()
            .is_some_and(|notice| notice.text.contains("Installed market-one"))
    );
    assert!(rt.find("marketplace-action-market-one").is_none());
    assert!(rt.find("marketplace-installed-market-one").is_some());
    assert!(rt.find("marketplace-card-market-one").is_some());
}

#[test]
fn settings_marketplace_update_replaces_existing_plugin_folder() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let existing = plugins_dir.join("market-one");
    std::fs::create_dir_all(&existing).unwrap();
    std::fs::write(existing.join("old.txt"), b"old").unwrap();
    let installed = installed_marketplace_plugin("market-one", "1.0.0", &plugins_dir);
    let (mut rt, host) = runtime_with_discovered(vec![installed]);
    let (zip, hash) = marketplace_zip_for("market-one", "2.0.0");
    let registry = marketplace_registry_two_plugins("2.0.0", &hash);
    host.set_plugin_registry_json(&registry);
    host.set_plugin_archive_bytes(&zip);
    rt.update(|s, _tx| s.paths.plugins_dir = Some(plugins_dir.clone()));
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(
        host.marketplace_registry_requests().is_empty(),
        "visiting Installed sub-tab must not trigger a marketplace fetch"
    );
    tap_key(&mut rt, "settings-plugin-subtab-marketplace");
    let raw = host
        .fetch_plugin_registry(crate::model::DEFAULT_PLUGIN_REGISTRY_URL)
        .unwrap();
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(raw), tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("marketplace-action-market-one").is_some());
    rt.update(|_, tx| tx.focus("marketplace-action-market-one", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    rt.update(|_, tx| tx.focus("marketplace-confirm-market-one", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    let request = host
        .marketplace_install_requests()
        .pop()
        .expect("update install request");
    assert_eq!(request.sha256, hash);
    let bytes = host.download_plugin_archive(&request.url).unwrap();
    let result = crate::plugins::marketplace::extract_verified_plugin_zip(
        &bytes,
        &request.plugin_id,
        &request.sha256,
        &request.plugins_dir,
    );
    assert!(result.is_ok(), "{result:?}");
    let manifest =
        std::fs::read_to_string(plugins_dir.join("market-one").join("plugin.toml")).unwrap();
    assert!(manifest.contains("version = \"2.0.0\""));
    assert!(!plugins_dir.join("market-one").join("old.txt").exists());
    host.set_discovered_plugins(
        vec![installed_marketplace_plugin(
            "market-one",
            "2.0.0",
            &plugins_dir,
        )],
        Vec::new(),
    );
    rt.update(|s, tx| s.finish_marketplace_install("market-one".into(), result, tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.plugins.iter().any(|plugin| {
        plugin.manifest.id == "market-one" && plugin.manifest.version == "2.0.0"
    }));
    assert!(rt.find("marketplace-action-market-one").is_none());
    assert!(rt.find("marketplace-installed-market-one").is_some());
}

#[test]
fn settings_marketplace_offline_fetch_uses_cached_catalog() {
    let (zip, hash) = marketplace_zip_for("market-one", "1.0.0");
    let _ = zip;
    let registry = marketplace_registry_two_plugins("1.0.0", &hash);
    let (mut rt, host) = runtime();
    host.set_plugin_registry_cache(Some(&registry));
    host.set_plugin_registry_error(Some("network down"));
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(
        host.marketplace_registry_requests().is_empty(),
        "visiting Installed sub-tab must not trigger a marketplace fetch"
    );
    tap_key(&mut rt, "settings-plugin-subtab-marketplace");
    let url = host
        .marketplace_registry_requests()
        .pop()
        .expect("marketplace fetch request");
    let err = host.fetch_plugin_registry(&url).unwrap_err();
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Err(err), tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.marketplace_plugins.len(), 2);
    assert!(
        rt.state
            .marketplace_error
            .as_deref()
            .is_some_and(|error| error.contains("Offline"))
    );
    assert!(rt.find("marketplace-error").is_some());
    assert!(rt.find("marketplace-card-market-one").is_some());
}

#[test]
fn marketplace_icons_load_only_for_mounted_cards_and_deduplicate() {
    use crate::plugins::artwork::{
        ArtworkLifecycle, MARKETPLACE_ARTWORK_GENERATION, MARKETPLACE_ICON_SIZE,
        marketplace_icon_cache_key,
    };
    use runecall_plugin_proto::ui::IconSource;

    let dir = tempfile::tempdir().unwrap();
    let first_url = "https://raw.githubusercontent.com/nerhZ/Runecall-Steam/main/assets/steam.svg";
    let second_url = "https://cdn.example.com/spotify.png";
    let registry = marketplace_registry_with_icons(&[
        ("market-one", Some(first_url)),
        ("market-two", Some(second_url)),
    ]);
    let (mut rt, host) = runtime();
    rt.update(|s, _tx| {
        s.paths.plugin_cache_dir = Some(dir.path().join("plugin-cache"));
    });
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
    });
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    rt.update(|s, _tx| s.marketplace_search.text = "one".into());
    tap_key(&mut rt, "settings-plugin-subtab-marketplace");
    rt.frame(1.0 / 60.0);

    assert!(rt.find("marketplace-card-market-one").is_some());
    assert!(rt.find("marketplace-card-market-two").is_none());
    let requests = host.plugin_artwork_requests();
    assert_eq!(
        requests.len(),
        1,
        "only the mounted, filtered card may request artwork"
    );
    let first = &requests[0];
    assert_eq!(first.lifecycle, ArtworkLifecycle::Marketplace);
    assert_eq!(first.generation, MARKETPLACE_ARTWORK_GENERATION);
    assert_eq!(first.plugin_id, "market-one");
    assert_eq!(
        first.key,
        marketplace_icon_cache_key("market-one", first_url)
    );
    assert_eq!(first.source, IconSource::Url(first_url.to_owned()));
    assert_eq!(first.max_width, MARKETPLACE_ICON_SIZE);
    assert_eq!(first.max_height, MARKETPLACE_ICON_SIZE);
    assert_eq!(
        first.permissions.network,
        vec!["raw.githubusercontent.com".to_owned()]
    );
    assert!(first.permissions.fs_read.is_empty());
    assert!(first.fs_vars.is_empty());
    assert!(first.preferences.is_empty());
    assert_eq!(
        first.cache_dir,
        dir.path().join("plugin-cache").join("marketplace-icons")
    );

    rt.update(|s, _tx| s.queue_marketplace_icon("market-one"));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        host.plugin_artwork_requests().len(),
        1,
        "pending cards must not enqueue duplicates"
    );

    rt.update(|s, _tx| s.marketplace_search.text.clear());
    rt.frame(1.0 / 60.0);
    assert!(rt.find("marketplace-card-market-two").is_some());
    let requests = host.plugin_artwork_requests();
    assert_eq!(
        requests.len(),
        2,
        "the newly mounted second card loads once"
    );
    let second = requests
        .iter()
        .find(|request| request.plugin_id == "market-two")
        .expect("second icon request");
    assert_eq!(second.source, IconSource::Url(second_url.to_owned()));
    assert_eq!(
        second.permissions.network,
        vec!["cdn.example.com".to_owned()]
    );

    tap_key(&mut rt, "settings-plugin-subtab-installed");
    tap_key(&mut rt, "settings-plugin-subtab-marketplace");
    rt.frame(1.0 / 60.0);
    assert_eq!(
        host.plugin_artwork_requests().len(),
        2,
        "remounting cards deduplicates requests that are still pending"
    );
}

#[test]
fn marketplace_icons_mount_in_shared_settings_window() {
    let host = FakeHost::with_windows(fixtures::demo_windows());
    let (state, host) = state_with(host, fixtures::demo_windows());
    let mut rt = Runtime::new(
        state,
        view::settings_window_view,
        crate::settings_window::SIZE,
        Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.update(|s, _tx| {
        s.settings_window_open = true;
        s.settings_tab = crate::model::SettingsTab::Plugins;
        s.plugin_settings_subtab = crate::model::PluginSettingsSubTab::Marketplace;
        s.marketplace_plugins = vec![crate::plugins::marketplace::MarketplacePlugin {
            id: "market-one".into(),
            name: "Market One".into(),
            icon_url: Some("https://cdn.example.com/market-one.svg".into()),
            ..crate::plugins::marketplace::MarketplacePlugin::default()
        }];
    });
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);

    assert!(rt.find("marketplace-card-market-one").is_some());
    let requests = host.plugin_artwork_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].plugin_id, "market-one");
    assert_eq!(
        requests[0].permissions.network,
        vec!["cdn.example.com".to_owned()]
    );
}

#[test]
fn marketplace_icons_are_limited_to_the_mounted_scroll_window() {
    let host = FakeHost::with_windows(fixtures::demo_windows());
    let (state, host) = state_with(host, fixtures::demo_windows());
    let mut rt = Runtime::new(
        state,
        view::settings_window_view,
        crate::settings_window::SIZE,
        Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.update(|s, _tx| {
        s.settings_window_open = true;
        s.settings_tab = crate::model::SettingsTab::Plugins;
        s.plugin_settings_subtab = crate::model::PluginSettingsSubTab::Marketplace;
        s.marketplace_plugins = (0..24)
            .map(|index| {
                let id = format!("market-{index:02}");
                crate::plugins::marketplace::MarketplacePlugin {
                    name: format!("Market {index:02}"),
                    icon_url: Some(format!("https://cdn.example.com/{id}.svg")),
                    id,
                    ..crate::plugins::marketplace::MarketplacePlugin::default()
                }
            })
            .collect();
    });
    for _ in 0..3 {
        rt.frame(1.0 / 60.0);
    }

    let initial = host.plugin_artwork_requests();
    assert!(!initial.is_empty(), "visible cards should request icons");
    assert!(
        initial.len() < 24,
        "offscreen cards must not all mount and fetch: {} requests",
        initial.len()
    );
    assert!(
        !initial
            .iter()
            .any(|request| request.plugin_id == "market-23"),
        "the last offscreen card must not fetch initially"
    );
    assert!(rt.find("marketplace-card-market-23").is_none());

    rt.update(|_, tx| tx.scroll_to_instant("settings-scroll", 0.0, 9999.0));
    for _ in 0..5 {
        rt.frame(1.0 / 60.0);
    }
    let scrolled = host.plugin_artwork_requests();
    assert!(
        scrolled
            .iter()
            .any(|request| request.plugin_id == "market-23"),
        "scrolling to the bottom should mount and fetch the last card"
    );
    assert!(rt.find("marketplace-card-market-23").is_some());
    assert!(scrolled.len() <= 24);

    rt.update(|_, tx| tx.scroll_to_instant("settings-scroll", 0.0, 0.0));
    for _ in 0..5 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(
        host.plugin_artwork_requests().len(),
        scrolled.len(),
        "scrolling back must not duplicate pending icon requests"
    );
}

#[test]
fn marketplace_icon_invalid_urls_fail_closed_without_host_requests() {
    let invalid = "https://user@example.com/icon.png";
    let registry =
        marketplace_registry_with_icons(&[("market-bad", Some(invalid)), ("market-plain", None)]);
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
    });
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    tap_key(&mut rt, "settings-plugin-subtab-marketplace");
    rt.frame(1.0 / 60.0);

    assert!(host.plugin_artwork_requests().is_empty());
    let key = crate::plugins::artwork::marketplace_icon_cache_key("market-bad", invalid);
    assert!(rt.state.marketplace_icon_failed.contains(&key));
    assert!(!rt.state.marketplace_icon_pending.contains(&key));
    assert_eq!(rt.state.marketplace_icon_failed.len(), 1);
    rt.update(|s, _tx| s.queue_marketplace_icon("market-bad"));
    assert!(host.plugin_artwork_requests().is_empty());
    assert_eq!(
        rt.state.marketplace_icon_failed.len(),
        1,
        "invalid URLs are negatively cached instead of retried on every mount"
    );
}

#[test]
fn marketplace_icon_fallback_cache_and_launcher_hide_are_independent() {
    use crate::plugins::artwork::{
        ArtworkLifecycle, MARKETPLACE_ARTWORK_GENERATION, PluginArtworkResult,
        marketplace_icon_cache_key,
    };

    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let plugin_dir = plugins_dir.join("market-one");
    std::fs::create_dir_all(&plugin_dir).unwrap();
    let png = crate::platform::png_util::encode_png(1, 1, &[0, 255, 0, 255]).unwrap();
    std::fs::write(plugin_dir.join("icon.png"), png).unwrap();
    let mut installed = installed_marketplace_plugin("market-one", "1.0.0", &plugins_dir);
    installed.manifest.icon = Some("icon.png".into());
    let (mut rt, _host) = runtime_with_discovered(vec![installed]);
    let icon_url = "https://cdn.example.com/market-one.png";
    let key = marketplace_icon_cache_key("market-one", icon_url);

    assert!(
        rt.state
            .marketplace_icon_for("market-one", Some(icon_url), false)
            .is_none(),
        "no registry or installed artwork means the monogram fallback"
    );
    assert!(
        std::ptr::eq(
            rt.state
                .marketplace_icon_for("market-one", Some(icon_url), true)
                .expect("installed fallback")
                .0,
            rt.state
                .plugin_icon_for("market-one", None)
                .expect("installed icon")
                .0,
        ),
        "installed artwork is used while the registry icon is absent"
    );

    rt.update(|s, tx| {
        s.marketplace_icon_pending.insert(key.clone());
        s.marketplace_icon_failed.insert(key.clone());
        s.finish_plugin_artwork(
            PluginArtworkResult {
                generation: MARKETPLACE_ARTWORK_GENERATION,
                lifecycle: ArtworkLifecycle::Marketplace,
                key: key.clone(),
                pixels: Some((1, 1, vec![255, 0, 0, 255])),
            },
            tx,
        );
    });
    assert!(rt.state.marketplace_icons.contains_key(&key));
    assert!(!rt.state.marketplace_icon_pending.contains(&key));
    assert!(!rt.state.marketplace_icon_failed.contains(&key));
    assert!(!rt.state.plugin_artwork.contains_key(&key));
    assert!(
        std::ptr::eq(
            rt.state
                .marketplace_icon_for("market-one", Some(icon_url), true)
                .expect("registry icon")
                .0,
            rt.state.marketplace_icons.get(&key).unwrap(),
        ),
        "loaded registry artwork wins over the installed fallback"
    );

    rt.update(|s, _tx| {
        s.plugin_artwork.insert(
            "plugin-view-art".into(),
            rune::Pixels::from_rgba(1, 1, vec![0, 0, 255, 255]),
        );
    });
    rt.update(|s, tx| s.hide(tx));
    assert!(
        rt.state.plugin_artwork.is_empty(),
        "launcher hide still clears plugin-view artwork"
    );
    assert!(
        rt.state.marketplace_icons.contains_key(&key),
        "launcher hide must not erase Marketplace icons while Settings remains open"
    );

    let later_key = marketplace_icon_cache_key("market-one", "https://cdn.example.com/later.png");
    rt.update(|s, tx| {
        s.finish_plugin_artwork(
            PluginArtworkResult {
                generation: MARKETPLACE_ARTWORK_GENERATION,
                lifecycle: ArtworkLifecycle::Marketplace,
                key: later_key.clone(),
                pixels: Some((1, 1, vec![255, 0, 0, 255])),
            },
            tx,
        );
    });
    assert!(
        rt.state.marketplace_icons.contains_key(&later_key),
        "Marketplace completion remains valid after a plugin-view generation bump"
    );
}

#[test]
fn settings_hotkeys_tab_renders_tools_and_views_rows() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Hotkeys), tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.find("hotkeys-tools-card").is_some());
    for scope in crate::model::TOOL_HOTKEY_SCOPES {
        let entry_id = crate::plugins::view_entry_id(scope);
        let key = crate::model::entry_hotkey_key(&entry_id);
        assert!(
            rt.find(&key).is_some(),
            "missing Tools & Views hotkey row {key}"
        );
    }
}

#[test]
fn backspace_on_empty_plugin_query_at_root_exits_to_search() {
    use runecall_plugin_proto::ui::{ListView, NavDirective, RenderFrame, View};

    let (mut rt, _host, _plugin) = runtime_with_keyword_plugin("kw", Some("sp"));
    paste(&mut rt, "sp ");
    assert_eq!(rt.state.subview, Some(SubView::Plugin));
    finish_plugin_frame_for(
        &mut rt,
        "kw",
        "search",
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "root".into(),
                title: "Root".into(),
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    finish_plugin_frame_for(
        &mut rt,
        "kw",
        "search",
        0,
        RenderFrame {
            nav: NavDirective::Push,
            view: Some(View::List(ListView {
                id: "child".into(),
                title: "Child".into(),
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    assert_eq!(rt.state.plugin_view.as_ref().unwrap().stack.len(), 2);
    send(&mut rt, key(Key::Backspace));
    assert_eq!(
        rt.state.subview,
        Some(SubView::Plugin),
        "deeper plugin stacks do not exit on Backspace"
    );
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.plugin_view.as_ref().unwrap().stack.len(), 1);
    assert_eq!(rt.state.query.text, "");
    send(&mut rt, key(Key::Backspace));
    assert_eq!(rt.state.subview, None);
    assert!(rt.state.plugin_view.is_none());
    assert_eq!(rt.state.query.text, "");
    assert!(rt.find("query-slot").is_some());
}

#[test]
fn plugin_breadcrumb_shows_title_and_keyword_and_pops_or_exits() {
    use runecall_plugin_proto::ui::{ListView, NavDirective, RenderFrame, View};

    let (mut rt, _host, _plugin) = runtime_with_keyword_plugin("kw", Some("sp"));
    paste(&mut rt, "sp ");
    rt.frame(1.0 / 60.0);

    assert!(rt.find("plugin-breadcrumb").is_some());
    assert!(rt.find("brand-mark").is_none());
    assert!(rt.find("query-slot").is_some());

    finish_plugin_frame_for(
        &mut rt,
        "kw",
        "search",
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "root".into(),
                title: "Root".into(),
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    assert_eq!(rt.state.plugin_view.as_ref().unwrap().stack.len(), 1);

    finish_plugin_frame_for(
        &mut rt,
        "kw",
        "search",
        0,
        RenderFrame {
            nav: NavDirective::Push,
            view: Some(View::List(ListView {
                id: "child".into(),
                title: "Child".into(),
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    assert_eq!(rt.state.plugin_view.as_ref().unwrap().stack.len(), 2);

    tap_key(&mut rt, "plugin-breadcrumb");
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.subview,
        Some(SubView::Plugin),
        "breadcrumb click pops one level when stack depth > 1"
    );
    assert_eq!(rt.state.plugin_view.as_ref().unwrap().stack.len(), 1);

    tap_key(&mut rt, "plugin-breadcrumb");
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.subview, None,
        "breadcrumb click exits to All at stack depth 1"
    );
    assert!(rt.state.plugin_view.is_none());
    assert!(rt.find("plugin-breadcrumb").is_none());
    assert!(rt.find("query-slot").is_some());
}

#[test]
fn reload_plugins_loads_manifest_svg_and_command_png_icons() {
    use runecall_plugin_proto::manifest::{
        CommandMode, CommandSpec, ExecutableSpec, PermissionsSpec, PluginManifest,
    };

    let dir = tempfile::tempdir().unwrap();
    let plugin_dir = dir.path().join("plugin");
    std::fs::create_dir_all(plugin_dir.join("assets")).unwrap();
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="10" fill="#fff"/></svg>"##;
    std::fs::write(plugin_dir.join("assets").join("logo.svg"), svg).unwrap();
    let png = crate::platform::png_util::encode_png(
        2,
        2,
        &[
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ],
    )
    .unwrap();
    std::fs::write(plugin_dir.join("assets").join("cmd.png"), &png).unwrap();

    let discovered = crate::plugins::DiscoveredPlugin {
        manifest: PluginManifest {
            id: "icon-demo".into(),
            name: "Icon Demo".into(),
            version: "0.1.0".into(),
            protocol: runecall_plugin_proto::PROTOCOL_VERSION,
            description: "Icon test".into(),
            author: "Runecall".into(),
            homepage: None,
            icon: Some("assets/logo.svg".into()),
            executable: ExecutableSpec::Single("icon-demo.exe".into()),
            commands: vec![
                CommandSpec {
                    id: "override-cmd".into(),
                    title: "Override".into(),
                    subtitle: None,
                    mode: CommandMode::View,
                    keyword: Some("ov".into()),
                    keywords: Vec::new(),
                    placeholder: None,
                    icon: Some("assets/cmd.png".into()),
                    default_hotkey: None,
                },
                CommandSpec {
                    id: "inherit-cmd".into(),
                    title: "Inherit".into(),
                    subtitle: None,
                    mode: CommandMode::View,
                    keyword: None,
                    keywords: Vec::new(),
                    placeholder: None,
                    icon: None,
                    default_hotkey: None,
                },
            ],
            preferences: Vec::new(),
            permissions: PermissionsSpec::default(),
        },
        executable_path: plugin_dir.join("icon-demo.exe"),
        plugin_dir,
        is_dev: true,
    };

    let (mut rt, host) = runtime();
    host.set_discovered_plugins(vec![discovered], Vec::new());
    rt.update(|s, _tx| s.reload_plugins());

    let manifest_icon = rt
        .state
        .plugin_icon("icon-demo", None)
        .expect("manifest SVG icon loaded");
    let inherited_icon = rt
        .state
        .plugin_icon("icon-demo", Some("inherit-cmd"))
        .expect("inherited manifest icon");
    let override_icon = rt
        .state
        .plugin_icon("icon-demo", Some("override-cmd"))
        .expect("command PNG icon override loaded");

    assert!(std::ptr::eq(manifest_icon, inherited_icon));
    assert!(!std::ptr::eq(manifest_icon, override_icon));
}

#[test]
fn plugin_tab_and_shift_tab_cycle_filter_tabs_without_stealing_query_focus() {
    use runecall_plugin_proto::ui::{
        FilterDropdown, FilterOption, GridItem, GridSection, GridView, NavDirective, RenderFrame,
        View,
    };

    let (mut rt, host) = runtime();
    open_demo_plugin(&mut rt);
    let frame = RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::Grid(GridView {
            id: "steam-grid".into(),
            title: "Steam Library".into(),
            columns: 4,
            filter_dropdown: Some(FilterDropdown {
                id: "steam-filter".into(),
                value: Some("all".into()),
                placeholder: Some("Filter".into()),
                options: vec![
                    FilterOption {
                        id: "all".into(),
                        label: "All Games".into(),
                    },
                    FilterOption {
                        id: "recent".into(),
                        label: "Recently Played".into(),
                    },
                    FilterOption {
                        id: "largest".into(),
                        label: "Largest First".into(),
                    },
                    FilterOption {
                        id: "tools".into(),
                        label: "Tools & Extras".into(),
                    },
                ],
            }),
            sections: vec![GridSection {
                items: vec![GridItem {
                    id: "game-1".into(),
                    title: "Half-Life 2".into(),
                    ..GridItem::default()
                }],
                ..GridSection::default()
            }],
            ..GridView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    };
    send_demo_frame(&mut rt, 0, frame);

    let last_filter = |host: &FakeHost| -> Option<String> {
        host.plugin_requests()
            .into_iter()
            .rev()
            .find_map(|request| match request {
                crate::plugins::PluginHostRequest::EventSearchChanged { params, .. } => {
                    params.filter_id
                }
                _ => None,
            })
    };

    send(&mut rt, key(Key::Tab));
    assert_eq!(
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .filter_id
            .as_deref(),
        Some("recent")
    );
    assert_eq!(last_filter(&host).as_deref(), Some("recent"));
    assert_eq!(rt.presented_focus_key(), Some("query"));

    send(&mut rt, key(Key::Tab));
    send(&mut rt, key(Key::Tab));
    send(&mut rt, key(Key::Tab));
    assert_eq!(
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .filter_id
            .as_deref(),
        Some("all")
    );
    assert_eq!(last_filter(&host).as_deref(), Some("all"));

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
    assert_eq!(
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .filter_id
            .as_deref(),
        Some("tools")
    );
    assert_eq!(last_filter(&host).as_deref(), Some("tools"));
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn plugin_grid_down_arrow_scrolls_viewport_to_keep_selection_visible() {
    use runecall_plugin_proto::ui::{
        GridItem, GridSection, GridView, NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    let items: Vec<GridItem> = (0..24)
        .map(|index| GridItem {
            id: format!("game-{index}"),
            title: format!("Game {index}"),
            ..GridItem::default()
        })
        .collect();
    let frame = RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::Grid(GridView {
            id: "scroll-grid".into(),
            title: "Scrollable Library".into(),
            columns: 4,
            sections: vec![GridSection {
                items,
                ..GridSection::default()
            }],
            ..GridView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    };
    send_demo_frame(&mut rt, 0, frame);
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .scroll_offset,
        0.0
    );

    for _ in 0..5 {
        send(&mut rt, key(Key::Down));
        rt.frame(1.0 / 60.0);
    }
    let entry_after_down = rt.state.plugin_view.as_ref().unwrap().top().unwrap();
    assert_eq!(entry_after_down.selected_index, 20);
    let bottom_offset = entry_after_down.scroll_offset;
    assert!(
        bottom_offset > 0.0,
        "Down arrow should scroll plugin grid viewport, got {bottom_offset}"
    );

    for _ in 0..5 {
        send(&mut rt, key(Key::Up));
        rt.frame(1.0 / 60.0);
    }
    let entry_after_up = rt.state.plugin_view.as_ref().unwrap().top().unwrap();
    assert_eq!(entry_after_up.selected_index, 0);
    assert!(
        entry_after_up.scroll_offset < bottom_offset,
        "Up arrow should scroll viewport back up ({} vs {})",
        entry_after_up.scroll_offset,
        bottom_offset
    );
}

#[test]
fn plugin_footer_actions_button_toggles_action_drawer() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, ListItem, ListSection, ListView,
        NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    let frame = RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::List(ListView {
            id: "actions-list".into(),
            title: "Actions List".into(),
            sections: vec![ListSection {
                items: vec![ListItem {
                    id: "item-1".into(),
                    title: "Half-Life 2".into(),
                    actions: Some(ActionPanel {
                        sections: vec![ActionSection {
                            title: None,
                            actions: vec![
                                Action {
                                    id: "launch".into(),
                                    title: "Launch".into(),
                                    kind: ActionKind::OpenUri {
                                        uri: "steam://rungameid/220".into(),
                                    },
                                    ..Action::default()
                                },
                                Action {
                                    id: "details".into(),
                                    title: "Details".into(),
                                    kind: ActionKind::Callback {
                                        payload: serde_json::json!({}),
                                    },
                                    ..Action::default()
                                },
                            ],
                        }],
                    }),
                    ..ListItem::default()
                }],
                ..ListSection::default()
            }],
            ..ListView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    };
    send_demo_frame(&mut rt, 0, frame);
    rt.frame(1.0 / 60.0);

    assert!(rt.find("footer-actions-button").is_some());
    assert!(rt.find("footer-plugin-enter-Launch").is_some());
    assert!(rt.find("footer-plugin-secondary-Details").is_some());

    tap_key(&mut rt, "footer-actions-button");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.plugin_view.as_ref().unwrap().action_panel_open);
    assert!(rt.find("plugin-action-drawer").is_some());

    tap_key(&mut rt, "footer-actions-button");
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.plugin_view.as_ref().unwrap().action_panel_open);
}

#[test]
fn plugin_grid_artwork_prefetches_beyond_first_24_items_on_navigation_and_scroll() {
    use runecall_plugin_proto::ui::{
        GridItem, GridSection, GridView, IconRef, IconSource, NavDirective, RenderFrame, View,
    };

    let (mut rt, host) = runtime();
    host.set_discovered_plugins(
        vec![keyword_plugin_discovered("demo", Some("dm"))],
        Vec::new(),
    );
    rt.update(|s, _tx| s.reload_plugins());
    open_demo_plugin(&mut rt);
    let items: Vec<GridItem> = (0..120)
        .map(|index| GridItem {
            id: format!("game-{index}"),
            title: format!("Game {index}"),
            image: IconRef {
                source: IconSource::File(format!("cover-{index}.jpg")),
                tint: None,
                rounded: true,
            },
            ..GridItem::default()
        })
        .collect();
    let frame = RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::Grid(GridView {
            id: "large-grid".into(),
            title: "Large Library".into(),
            columns: 8,
            sections: vec![GridSection {
                items,
                ..GridSection::default()
            }],
            ..GridView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    };
    send_demo_frame(&mut rt, 0, frame);

    let requested_files = |host: &FakeHost| -> std::collections::HashSet<String> {
        host.plugin_artwork_requests()
            .into_iter()
            .filter_map(|request| match request.source {
                IconSource::File(path) => Some(path),
                _ => None,
            })
            .collect()
    };

    let initial = requested_files(&host);
    assert!(initial.contains("cover-0.jpg"));
    assert!(
        initial.contains("cover-31.jpg"),
        "initial window should prefetch past the old 24-item cap"
    );
    assert!(
        initial.contains("cover-63.jpg"),
        "initial window should cover 64 items"
    );
    assert!(
        !initial.contains("cover-119.jpg"),
        "should not eagerly queue the entire 120-item library"
    );

    // Navigating past the initial window queues artwork around the new selection.
    for _ in 0..9 {
        send(&mut rt, key(Key::Down));
    }
    let after_nav = requested_files(&host);
    assert_eq!(
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .selected_index,
        72
    );
    assert!(
        after_nav.contains("cover-72.jpg"),
        "navigating to row 9 should prefetch cover-72.jpg"
    );

    // Scrolling deep into the grid queues artwork around the scroll viewport.
    rt.update(|s, _tx| {
        s.update_plugin_scroll(1920.0, 2200.0);
    });
    let after_scroll = requested_files(&host);
    assert!(
        after_scroll.contains("cover-112.jpg"),
        "scrolling to bottom should prefetch cover-112.jpg"
    );
}

#[test]
fn plugin_detail_view_scrolls_both_panes_with_arrow_keys() {
    use runecall_plugin_proto::ui::{
        DetailContent, DetailView, MetadataItem, NavDirective, RenderFrame, Tone, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);

    let mut markdown = String::from("# Long Game\n\n");
    for line in 0..40 {
        markdown.push_str(&format!(
            "Paragraph line {line} describing gameplay, highlights, and installation details.\n\n"
        ));
    }
    let metadata: Vec<MetadataItem> = (0..18)
        .map(|index| MetadataItem::Label {
            title: format!("Field {index}"),
            value: format!("Metadata value {index} with extra wrapped text"),
            tone: Tone::Neutral,
        })
        .collect();
    let frame = RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::Detail(DetailView {
            id: "detail-scroll".into(),
            title: "Long Game".into(),
            content: DetailContent {
                markdown: Some(markdown),
                metadata,
                ..DetailContent::default()
            },
            ..DetailView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    };
    send_demo_frame(&mut rt, 0, frame);
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);

    {
        let entry = rt.state.plugin_view.as_ref().unwrap().top().unwrap();
        assert!(!entry.detail_meta_focused);
        assert!(entry.scroll_max > 0.0, "left detail pane should overflow");
        assert!(
            entry.detail_meta_scroll_max > 0.0,
            "right DETAILS pane should overflow"
        );
    }

    send(&mut rt, key(Key::Down));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Down));
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
    let left_offset = rt
        .state
        .plugin_view
        .as_ref()
        .unwrap()
        .top()
        .unwrap()
        .scroll_offset;
    assert!(
        left_offset > 0.0,
        "Down arrow should scroll left detail pane, got {left_offset}"
    );
    assert_eq!(
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .detail_meta_scroll_offset,
        0.0
    );

    send(&mut rt, key(Key::Right));
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .detail_meta_focused
    );

    send(&mut rt, key(Key::Down));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Down));
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
    let meta_offset = rt
        .state
        .plugin_view
        .as_ref()
        .unwrap()
        .top()
        .unwrap()
        .detail_meta_scroll_offset;
    assert!(
        meta_offset > 0.0,
        "Down arrow should scroll right DETAILS pane, got {meta_offset}"
    );

    send(&mut rt, key(Key::Left));
    rt.frame(1.0 / 60.0);
    assert!(
        !rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .detail_meta_focused
    );

    send(&mut rt, key(Key::Home));
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    let home_offset = rt
        .state
        .plugin_view
        .as_ref()
        .unwrap()
        .top()
        .unwrap()
        .scroll_offset;
    assert!(
        home_offset < left_offset,
        "Home should scroll left detail pane back toward top ({home_offset} vs {left_offset})"
    );
}

#[test]
fn plugin_detail_hero_artwork_is_queued_with_high_priority() {
    use runecall_plugin_proto::ui::{
        DetailContent, DetailView, GridItem, GridSection, GridView, IconRef, IconSource,
        NavDirective, RenderFrame, View,
    };

    let (mut rt, host) = runtime();
    host.set_discovered_plugins(
        vec![keyword_plugin_discovered("demo", Some("dm"))],
        Vec::new(),
    );
    rt.update(|s, _tx| s.reload_plugins());
    open_demo_plugin(&mut rt);

    let detail_frame = RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::Detail(DetailView {
            id: "detail-hero".into(),
            title: "Hero Game".into(),
            content: DetailContent {
                image: Some(IconRef {
                    source: IconSource::File("hero.jpg".into()),
                    tint: None,
                    rounded: true,
                }),
                ..DetailContent::default()
            },
            ..DetailView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    };
    send_demo_frame(&mut rt, 0, detail_frame);

    let grid_frame = RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::Grid(GridView {
            id: "priority-grid".into(),
            title: "Grid".into(),
            sections: vec![GridSection {
                items: vec![GridItem {
                    id: "tile-0".into(),
                    title: "Tile 0".into(),
                    image: IconRef {
                        source: IconSource::File("tile-0.jpg".into()),
                        tint: None,
                        rounded: true,
                    },
                    ..GridItem::default()
                }],
                ..GridSection::default()
            }],
            ..GridView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    };
    send_demo_frame(&mut rt, 0, grid_frame);

    let requests = host.plugin_artwork_requests();
    let hero = requests
        .iter()
        .find(|req| req.source == IconSource::File("hero.jpg".into()))
        .expect("detail hero artwork requested");
    assert!(hero.priority, "detail hero artwork must be high priority");

    let tile = requests
        .iter()
        .find(|req| req.source == IconSource::File("tile-0.jpg".into()))
        .expect("grid tile artwork requested");
    assert!(!tile.priority, "grid tile artwork must be normal priority");
}

#[test]
fn plugin_selection_move_does_not_drop_inflight_frame_and_noview_error_is_isolated() {
    use runecall_plugin_proto::ui::{
        ListItem, ListSection, ListView, NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    let initial_session = rt.state.plugin_view.as_ref().unwrap().session_id;
    let initial_gen = rt.state.plugin_view.as_ref().unwrap().generation;
    assert!(initial_session >= 1 && initial_gen >= 1);

    // Seed a list, trigger LoadMore, then press Down before the response arrives.
    send_demo_frame(
        &mut rt,
        initial_gen,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "list".into(),
                title: "List".into(),
                has_more: true,
                sections: vec![ListSection {
                    items: vec![
                        ListItem {
                            id: "a".into(),
                            title: "Alpha".into(),
                            ..ListItem::default()
                        },
                        ListItem {
                            id: "b".into(),
                            title: "Beta".into(),
                            ..ListItem::default()
                        },
                    ],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    let load_more_gen = rt.state.plugin_view.as_ref().unwrap().generation;
    send(&mut rt, key(Key::Down));
    assert_eq!(
        rt.state.plugin_view.as_ref().unwrap().generation,
        load_more_gen,
        "arrow movement must not bump the navigation/action generation"
    );

    // A NoView/IndexSync error (session_id: None) must not clobber the open plugin view.
    rt.update(|s, tx| {
        s.plugin_view.as_mut().unwrap().loading = true;
        s.finish_plugin_event(
            crate::plugins::PluginHostEvent::Error {
                plugin_id: "demo".into(),
                session_id: None,
                generation: 0,
                message: "background sync failed".into(),
            },
            tx,
        );
    });
    assert!(rt.state.plugin_view.as_ref().unwrap().loading);
    assert!(rt.state.plugin_view.as_ref().unwrap().error.is_none());

    // Duplicate NavDirective::Push with the same view_id must not create 2 deep.
    send_demo_frame(
        &mut rt,
        load_more_gen,
        RenderFrame {
            nav: NavDirective::Push,
            view: Some(View::List(ListView {
                id: "list".into(),
                title: "List".into(),
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    assert_eq!(rt.state.plugin_view.as_ref().unwrap().stack.len(), 1);
}

#[test]
fn plugin_oauth_in_flight_prevents_focus_loss_teardown() {
    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    rt.state.settings.close_on_focus_loss = true;
    rt.state.focused_once = true;
    rt.state.visible = true;

    rt.update(|s, tx| {
        s.set_plugin_oauth_in_flight(true, tx);
        s.on_window_focus(false, tx);
    });
    assert!(rt.state.visible);
    assert!(rt.state.plugin_view.is_some());

    rt.update(|s, tx| {
        s.set_plugin_oauth_in_flight(false, tx);
    });
    assert!(rt.state.visible);
}

#[test]
fn plugin_concealed_copy_omits_secret_from_toast_message() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, ListItem, ListSection, ListView,
        NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "secret-list".into(),
                title: "Secrets".into(),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "s1".into(),
                        title: "API Key".into(),
                        actions: Some(ActionPanel {
                            sections: vec![ActionSection {
                                title: None,
                                actions: vec![Action {
                                    id: "copy-secret".into(),
                                    title: "Copy Secret".into(),
                                    kind: ActionKind::CopyText {
                                        text: "super-secret-value-123".into(),
                                        conceal: true,
                                    },
                                    ..Action::default()
                                }],
                            }],
                        }),
                        ..ListItem::default()
                    }],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    rt.update(|s, _| {
        let mut p = settings_plugin_discovered();
        p.manifest.id = "demo".into();
        p.manifest.permissions.clipboard = true;
        s.plugins.push(p);
    });
    send(&mut rt, key(Key::Enter));
    let toast = rt
        .state
        .plugin_view
        .as_ref()
        .unwrap()
        .toast
        .as_ref()
        .expect("toast after concealed copy");
    assert_eq!(toast.title, "Copied privately");
    assert!(
        toast.message.is_none(),
        "concealed copy toast must not leak the secret value"
    );
}

#[test]
fn plugin_query_syncs_across_push_pop_and_prefix_open() {
    use runecall_plugin_proto::ui::{
        ListItem, ListSection, ListView, NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.open_plugin_command_with_query(
            "demo".into(),
            "open".into(),
            "Open Demo".into(),
            "portal".into(),
            tx,
        );
    });
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "root".into(),
                title: "Root".into(),
                client_filtering: true,
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "p1".into(),
                        title: "Portal 2".into(),
                        ..ListItem::default()
                    }],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    assert_eq!(rt.state.query.text, "portal");
    assert_eq!(
        rt.state.plugin_view.as_ref().unwrap().top().unwrap().query,
        "portal"
    );

    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Push,
            view: Some(View::List(ListView {
                id: "child".into(),
                title: "Child".into(),
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    assert_eq!(rt.state.query.text, "");
    assert_eq!(rt.state.esc_layer(), EscLayer::PluginPop);

    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.plugin_view.as_ref().unwrap().stack.len(), 1);
    assert_eq!(rt.state.query.text, "portal");
}

#[test]
fn plugin_form_keys_and_validation_focus() {
    use runecall_plugin_proto::ui::{
        FilterOption, FormField, FormFieldKind, FormView, NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    rt.update(|s, _| {
        let mut p = settings_plugin_discovered();
        p.manifest.id = "demo".into();
        p.manifest.permissions.clipboard = true;
        s.plugins.push(p);
    });
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::Form(FormView {
                id: "settings-form".into(),
                title: "Settings".into(),
                fields: vec![
                    FormField {
                        id: "token".into(),
                        label: "Token".into(),
                        required: true,
                        kind: FormFieldKind::Text {
                            value: String::new(),
                            placeholder: None,
                        },
                        ..FormField::default()
                    },
                    FormField {
                        id: "region".into(),
                        label: "Region".into(),
                        required: false,
                        kind: FormFieldKind::Dropdown {
                            value: Some("us".into()),
                            options: vec![
                                FilterOption {
                                    id: "us".into(),
                                    label: "US".into(),
                                },
                                FilterOption {
                                    id: "eu".into(),
                                    label: "EU".into(),
                                },
                            ],
                        },
                        ..FormField::default()
                    },
                    FormField {
                        id: "enabled".into(),
                        label: "Enabled".into(),
                        required: true,
                        kind: FormFieldKind::Checkbox {
                            value: false,
                            checkbox_label: Some("Enable".into()),
                        },
                        ..FormField::default()
                    },
                ],
                ..FormView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.query.focused);

    // Invalid submit keeps user in form and focuses first invalid field.
    rt.update(|s, tx| s.submit_plugin_form_ui(tx));
    assert_eq!(
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .form_focus_index,
        0
    );

    // Plain Enter / letters must not be hijacked into plugin query.
    send(&mut rt, key(Key::Text("a".into())));
    assert_eq!(rt.state.query.text, "");

    // Keyboard toggle/cycle helpers mutate form values.
    rt.update(|s, tx| {
        s.toggle_plugin_form_checkbox("enabled", tx);
        s.cycle_plugin_form_dropdown("region", 1, tx);
    });
    let values = &rt
        .state
        .plugin_view
        .as_ref()
        .unwrap()
        .top()
        .unwrap()
        .form_values;
    assert_eq!(values["enabled"], serde_json::json!(true));
    assert_eq!(values["region"], serde_json::json!("eu"));
}

#[test]
fn plugin_custom_action_shortcut_dispatches_and_respects_confirm() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, ConfirmDialog, ListItem, ListSection,
        ListView, NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "shortcuts".into(),
                title: "Shortcuts".into(),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "item-1".into(),
                        title: "Track".into(),
                        actions: Some(ActionPanel {
                            sections: vec![ActionSection {
                                title: None,
                                actions: vec![Action {
                                    id: "uninstall".into(),
                                    title: "Uninstall".into(),
                                    shortcut: Some("Ctrl+Shift+U".into()),
                                    confirm: Some(ConfirmDialog {
                                        title: "Uninstall?".into(),
                                        destructive: true,
                                        ..ConfirmDialog::default()
                                    }),
                                    kind: ActionKind::Pop,
                                    ..Action::default()
                                }],
                            }],
                        }),
                        ..ListItem::default()
                    }],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    let ev = with_mods(
        Key::Command('u'),
        Mods {
            ctrl: true,
            shift: true,
            ..Mods::NONE
        },
    );
    send(&mut rt, ev);
    let pending = rt
        .state
        .plugin_view
        .as_ref()
        .unwrap()
        .pending_confirm
        .as_ref()
        .expect("shortcut should trigger confirm dialog");
    assert_eq!(pending.action.id, "uninstall");
    assert!(!pending.focus_cancel);
}

#[test]
fn plugin_confirm_modal_tab_switches_to_cancel() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, ConfirmDialog, ListItem, ListSection,
        ListView, NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "confirm-list".into(),
                title: "Confirm".into(),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "c1".into(),
                        title: "Danger".into(),
                        actions: Some(ActionPanel {
                            sections: vec![ActionSection {
                                title: None,
                                actions: vec![Action {
                                    id: "delete".into(),
                                    title: "Delete".into(),
                                    confirm: Some(ConfirmDialog {
                                        title: "Delete item?".into(),
                                        destructive: true,
                                        ..ConfirmDialog::default()
                                    }),
                                    kind: ActionKind::Pop,
                                    ..Action::default()
                                }],
                            }],
                        }),
                        ..ListItem::default()
                    }],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    send(&mut rt, key(Key::Enter));
    assert!(
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .pending_confirm
            .is_some()
    );

    send(&mut rt, key(Key::Tab));
    assert!(
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .pending_confirm
            .as_ref()
            .unwrap()
            .focus_cancel
    );

    send(&mut rt, key(Key::Enter));
    assert!(
        rt.state.plugin_view.is_some(),
        "cancel must not execute pop"
    );
    assert!(
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .pending_confirm
            .is_none()
    );
}

#[test]
fn plugin_action_drawer_locks_keys_and_closes_on_local_action() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, ListItem, ListSection, ListView,
        NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "drawer-list".into(),
                title: "Drawer".into(),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "d1".into(),
                        title: "One".into(),
                        actions: Some(ActionPanel {
                            sections: vec![ActionSection {
                                title: None,
                                actions: vec![Action {
                                    id: "copy".into(),
                                    title: "Copy ID".into(),
                                    kind: ActionKind::CopyText {
                                        text: "d1".into(),
                                        conceal: false,
                                    },
                                    ..Action::default()
                                }],
                            }],
                        }),
                        ..ListItem::default()
                    }],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    rt.update(|s, tx| s.toggle_plugin_action_panel(tx));
    assert!(rt.state.plugin_view.as_ref().unwrap().action_panel_open);

    // Unhandled typing must stay locked while the action drawer is open.
    send(&mut rt, key(Key::Text("x".into())));
    assert_eq!(rt.state.query.text, "");
    assert!(rt.state.plugin_view.as_ref().unwrap().action_panel_open);

    // Local CopyText activation closes the drawer.
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.plugin_view.as_ref().unwrap().action_panel_open);
}

#[test]
fn plugin_list_right_arrow_opens_action_drawer_without_grid_capability() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, ListItem, ListSection, ListView,
        NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "right-list".into(),
                title: "Right".into(),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "d1".into(),
                        title: "One".into(),
                        actions: Some(ActionPanel {
                            sections: vec![ActionSection {
                                title: None,
                                actions: vec![Action {
                                    id: "copy".into(),
                                    title: "Copy ID".into(),
                                    kind: ActionKind::CopyText {
                                        text: "d1".into(),
                                        conceal: false,
                                    },
                                    ..Action::default()
                                }],
                            }],
                        }),
                        ..ListItem::default()
                    }],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );

    // Empty query, no grid capability declared: Right opens the drawer,
    // mirroring built-in rows.
    send(&mut rt, key(Key::Right));
    assert!(rt.state.plugin_view.as_ref().unwrap().action_panel_open);

    // While the drawer is open it keeps key routing: Right must not toggle
    // it closed behind the filter input.
    send(&mut rt, key(Key::Right));
    assert!(rt.state.plugin_view.as_ref().unwrap().action_panel_open);

    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.plugin_view.as_ref().unwrap().action_panel_open);
}

#[test]
fn plugin_list_right_arrow_preserves_caret_movement_mid_query() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, ListItem, ListSection, ListView,
        NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "caret-list".into(),
                title: "Caret".into(),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "d1".into(),
                        title: "One".into(),
                        actions: Some(ActionPanel {
                            sections: vec![ActionSection {
                                title: None,
                                actions: vec![Action {
                                    id: "copy".into(),
                                    title: "Copy ID".into(),
                                    kind: ActionKind::CopyText {
                                        text: "d1".into(),
                                        conceal: false,
                                    },
                                    ..Action::default()
                                }],
                            }],
                        }),
                        ..ListItem::default()
                    }],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );

    // Type a query, then move the caret into the middle of the text.
    send(&mut rt, key(Key::Text("ab".into())));
    assert_eq!(rt.state.query.text, "ab");
    send(&mut rt, key(Key::Left));
    assert_eq!(rt.state.query.focus, 1);

    // Right with the caret mid-text must move the caret, not open the drawer.
    send(&mut rt, key(Key::Right));
    assert!(!rt.state.plugin_view.as_ref().unwrap().action_panel_open);
    assert_eq!(rt.state.query.focus, 2);

    // Caret back at the end: Right now opens the drawer.
    send(&mut rt, key(Key::Right));
    assert!(rt.state.plugin_view.as_ref().unwrap().action_panel_open);
}

#[test]
fn plugin_grid_capability_reserves_right_arrow_plugin_wide() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, ListItem, ListSection, ListView,
        NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    // The plugin declared the grid capability at handshake: Right stays
    // reserved for navigation plugin-wide, even on list screens.
    rt.update(|s, tx| {
        s.finish_plugin_event(
            crate::plugins::PluginHostEvent::Capabilities {
                plugin_id: "demo".into(),
                capabilities: vec!["list".into(), "grid".into()],
            },
            tx,
        );
    });
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "grid-list".into(),
                title: "Grid plugin list".into(),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "d1".into(),
                        title: "One".into(),
                        actions: Some(ActionPanel {
                            sections: vec![ActionSection {
                                title: None,
                                actions: vec![Action {
                                    id: "copy".into(),
                                    title: "Copy ID".into(),
                                    kind: ActionKind::CopyText {
                                        text: "d1".into(),
                                        conceal: false,
                                    },
                                    ..Action::default()
                                }],
                            }],
                        }),
                        ..ListItem::default()
                    }],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );

    send(&mut rt, key(Key::Right));
    assert!(!rt.state.plugin_view.as_ref().unwrap().action_panel_open);

    // Ctrl+K remains the drawer shortcut for grid-capable plugins.
    send(&mut rt, with_mods(Key::Text("k".into()), ctrl()));
    assert!(rt.state.plugin_view.as_ref().unwrap().action_panel_open);
}

#[test]
fn plugin_split_detail_pane_right_arrow_focus_scroll_and_left_return() {
    use runecall_plugin_proto::ui::{
        DetailContent, ListItem, ListSection, ListView, MetadataItem, NavDirective, RenderFrame,
        Tone, View,
    };

    let (mut rt, _host) = runtime();
    // Instant scrolls so the measured offset reflects each key immediately.
    rt.update(|s, _| s.settings.reduced_motion = true);
    open_demo_plugin(&mut rt);
    let long_markdown = (0..80)
        .map(|i| format!("Line {i} of the note body."))
        .collect::<Vec<_>>()
        .join("\n\n");
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "pane-list".into(),
                title: "Pane".into(),
                showing_detail: true,
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "d1".into(),
                        title: "One".into(),
                        detail: Some(DetailContent {
                            markdown: Some(long_markdown),
                            metadata: vec![MetadataItem::Label {
                                title: "Words".into(),
                                value: "640".into(),
                                tone: Tone::Neutral,
                            }],
                            ..DetailContent::default()
                        }),
                        ..ListItem::default()
                    }],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);

    let focused = |rt: &Runtime<AppState>| {
        rt.state
            .plugin_view
            .as_ref()
            .and_then(|view| view.top())
            .is_some_and(|entry| entry.split_detail_focused)
    };
    let scroll_offset = |rt: &Runtime<AppState>| {
        rt.state
            .plugin_view
            .as_ref()
            .and_then(|view| view.top())
            .map(|entry| entry.split_detail_scroll_offset)
            .unwrap_or(0.0)
    };

    // The pane measured its scroll range during the renders above.
    assert!(
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .split_detail_scroll_max
            > 0.0,
        "split detail pane should overflow"
    );

    // Right arrow moves keyboard focus into the split detail pane.
    assert!(!focused(&rt));
    send(&mut rt, key(Key::Right));
    assert!(focused(&rt), "Right should focus the split detail pane");
    assert_eq!(rt.state.esc_layer(), EscLayer::PluginSplitDetail);

    // Home/End scroll the pane while it holds focus.
    send(&mut rt, key(Key::End));
    assert!(
        scroll_offset(&rt) > 0.0,
        "End should scroll the pane to its bottom"
    );
    send(&mut rt, key(Key::Home));
    assert_eq!(scroll_offset(&rt), 0.0);

    // Left arrow returns focus to the list.
    send(&mut rt, key(Key::Left));
    assert!(!focused(&rt), "Left should return focus to the list");

    // Right focuses again; Escape unwinds the pane focus before the query.
    send(&mut rt, key(Key::Right));
    assert!(focused(&rt));
    send(&mut rt, key(Key::Escape));
    assert!(
        !focused(&rt),
        "Escape should return focus to the list before clearing the query"
    );
}

#[test]
fn plugin_action_drawer_draws_focus_and_restores_query_on_close() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, ListItem, ListSection, ListView,
        NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "drawer-focus-list".into(),
                title: "Drawer".into(),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "d1".into(),
                        title: "One".into(),
                        actions: Some(ActionPanel {
                            sections: vec![ActionSection {
                                title: None,
                                actions: vec![Action {
                                    id: "copy".into(),
                                    title: "Copy ID".into(),
                                    kind: ActionKind::CopyText {
                                        text: "d1".into(),
                                        conceal: false,
                                    },
                                    ..Action::default()
                                }],
                            }],
                        }),
                        ..ListItem::default()
                    }],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    assert_eq!(rt.presented_focus_key(), Some("query"));

    // Ctrl+K from the query draws focus into the drawer.
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(rt.state.plugin_view.as_ref().unwrap().action_panel_open);
    assert_eq!(
        rt.presented_focus_key(),
        Some("plugin-action-drawer"),
        "drawer should take keyboard focus when it opens"
    );

    // Escape closes the drawer and returns focus to the query.
    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.plugin_view.as_ref().unwrap().action_panel_open);
    assert_eq!(rt.presented_focus_key(), Some("query"));

    // Footer button opens the drawer; Ctrl+K closes it and restores query focus.
    tap_key(&mut rt, "footer-actions-button");
    assert!(rt.state.plugin_view.as_ref().unwrap().action_panel_open);
    assert_eq!(rt.presented_focus_key(), Some("plugin-action-drawer"));
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(!rt.state.plugin_view.as_ref().unwrap().action_panel_open);
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn plugin_action_drawer_restores_exact_form_field_and_blocks_typing() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, FormField, FormFieldKind, FormView,
        NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    rt.update(|s, _| {
        let mut p = settings_plugin_discovered();
        p.manifest.id = "demo".into();
        p.manifest.permissions.clipboard = true;
        s.plugins.push(p);
    });
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::Form(FormView {
                id: "drawer-form".into(),
                title: "Setup".into(),
                fields: vec![
                    FormField {
                        id: "token".into(),
                        label: "Token".into(),
                        kind: FormFieldKind::Text {
                            value: String::new(),
                            placeholder: None,
                        },
                        ..FormField::default()
                    },
                    FormField {
                        id: "note".into(),
                        label: "Note".into(),
                        kind: FormFieldKind::Text {
                            value: String::new(),
                            placeholder: None,
                        },
                        ..FormField::default()
                    },
                ],
                actions: Some(ActionPanel {
                    sections: vec![ActionSection {
                        title: None,
                        actions: vec![Action {
                            id: "copy".into(),
                            title: "Copy".into(),
                            kind: ActionKind::CopyText {
                                text: "d1".into(),
                                conceal: false,
                            },
                            ..Action::default()
                        }],
                    }],
                }),
                ..FormView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );

    // Focus the second text field and type into it.
    rt.update(|_, tx| tx.focus("plugin-form-input-note", true));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("plugin-form-input-note"));
    paste(&mut rt, "hi");
    let value = |rt: &Runtime<AppState>| {
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .form_values["note"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    };
    assert_eq!(value(&rt), "hi");

    // Ctrl+K from the focused field opens the drawer and moves focus into it.
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(rt.state.plugin_view.as_ref().unwrap().action_panel_open);
    assert_eq!(
        rt.presented_focus_key(),
        Some("plugin-action-drawer"),
        "drawer should take focus from the form field"
    );

    // Typing while the drawer is open must not reach the form field.
    send(&mut rt, key(Key::Text("x".into())));
    assert_eq!(value(&rt), "hi", "drawer must block form field typing");

    // Escape restores focus to the exact field that held it, not the first field.
    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.plugin_view.as_ref().unwrap().action_panel_open);
    assert_eq!(rt.presented_focus_key(), Some("plugin-form-input-note"));
    assert_eq!(
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .form_focus_index,
        1,
        "the exact edited field should be tracked for hide/show restoration"
    );

    // Hide and re-show: the preserved form restores the same exact field.
    // Frames run between hide and show, mirroring the real app where the launcher
    // keeps committing frames while hidden.
    rt.update(|s, tx| s.hide(tx));
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.presented_focus_key(),
        Some("plugin-form-input-note"),
        "re-show should restore the exact edited field"
    );
    assert_eq!(value(&rt), "hi", "form values survive hide/show");
}

#[test]
fn plugin_action_drawer_preserves_oauth_in_flight() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, FormField, FormFieldKind, FormView,
        NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::Form(FormView {
                id: "oauth-form".into(),
                title: "Connect".into(),
                fields: vec![FormField {
                    id: "token".into(),
                    label: "Token".into(),
                    kind: FormFieldKind::Text {
                        value: String::new(),
                        placeholder: None,
                    },
                    ..FormField::default()
                }],
                actions: Some(ActionPanel {
                    sections: vec![ActionSection {
                        title: None,
                        actions: vec![Action {
                            id: "copy".into(),
                            title: "Copy".into(),
                            kind: ActionKind::CopyText {
                                text: "d1".into(),
                                conceal: false,
                            },
                            ..Action::default()
                        }],
                    }],
                }),
                ..FormView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    rt.update(|_, tx| tx.focus("plugin-form-input-token", true));
    rt.frame(1.0 / 60.0);
    paste(&mut rt, "abc");

    // An OAuth flow starts while the user has the form open.
    rt.update(|s, tx| s.set_plugin_oauth_in_flight(true, tx));

    // Opening the drawer mid-flow must not disturb the flow or the form.
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(rt.state.plugin_view.as_ref().unwrap().action_panel_open);
    assert_eq!(rt.presented_focus_key(), Some("plugin-action-drawer"));

    // Focus loss mid-flow (browser window) must not tear the app down.
    rt.update(|s, tx| s.on_window_focus(false, tx));
    assert!(
        rt.state.visible,
        "OAuth in flight suppresses focus-loss hide"
    );
    assert!(rt.state.plugin_view.is_some());
    assert!(rt.state.plugin_view.as_ref().unwrap().action_panel_open);

    // Closing the drawer mid-flow restores the exact field and keeps the flow alive.
    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.plugin_view.as_ref().unwrap().action_panel_open);
    assert_eq!(rt.presented_focus_key(), Some("plugin-form-input-token"));
    let values = &rt
        .state
        .plugin_view
        .as_ref()
        .unwrap()
        .top()
        .unwrap()
        .form_values;
    assert_eq!(values["token"], serde_json::json!("abc"));

    // Flow completion re-shows only when the app was hidden mid-flow.
    rt.update(|s, tx| s.set_plugin_oauth_in_flight(false, tx));
    assert!(rt.state.visible);
    assert_eq!(rt.presented_focus_key(), Some("plugin-form-input-token"));
}

#[test]
fn plugin_action_drawer_activation_restores_focus_only_when_view_unchanged() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, ListItem, ListSection, ListView,
        NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "drawer-activate-list".into(),
                title: "Drawer".into(),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "d1".into(),
                        title: "One".into(),
                        actions: Some(ActionPanel {
                            sections: vec![ActionSection {
                                title: None,
                                actions: vec![
                                    Action {
                                        id: "copy".into(),
                                        title: "Copy ID".into(),
                                        kind: ActionKind::CopyText {
                                            text: "d1".into(),
                                            conceal: false,
                                        },
                                        ..Action::default()
                                    },
                                    Action {
                                        id: "pop".into(),
                                        title: "Back".into(),
                                        kind: ActionKind::Pop,
                                        ..Action::default()
                                    },
                                ],
                            }],
                        }),
                        ..ListItem::default()
                    }],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );

    // Activating a local action leaves the view unchanged: focus returns to the query.
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert_eq!(rt.presented_focus_key(), Some("plugin-action-drawer"));
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.plugin_view.as_ref().unwrap().action_panel_open);
    assert_eq!(
        rt.presented_focus_key(),
        Some("query"),
        "local action should restore the pre-drawer focus"
    );

    // Push a second level so the Pop action navigates instead of exiting the plugin.
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Push,
            view: Some(View::List(ListView {
                id: "drawer-activate-level2".into(),
                title: "Level 2".into(),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "d2".into(),
                        title: "Two".into(),
                        actions: Some(ActionPanel {
                            sections: vec![ActionSection {
                                title: None,
                                actions: vec![Action {
                                    id: "pop".into(),
                                    title: "Back".into(),
                                    kind: ActionKind::Pop,
                                    ..Action::default()
                                }],
                            }],
                        }),
                        ..ListItem::default()
                    }],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    assert_eq!(
        rt.state.plugin_view.as_ref().unwrap().stack.len(),
        2,
        "push should stack a second level"
    );

    // Activating a navigation action moves to a new view: no stale focus restore.
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert_eq!(rt.presented_focus_key(), Some("plugin-action-drawer"));
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.plugin_view.as_ref().unwrap().action_panel_open);
    assert_eq!(
        rt.state.plugin_view.as_ref().unwrap().stack.len(),
        1,
        "Pop should return to the first level"
    );
    assert_eq!(
        rt.presented_focus_key(),
        Some("query"),
        "navigation action should land on the pop path focus, not a stale restore"
    );
}

#[test]
fn plugin_grid_left_right_navigates_with_non_empty_query() {
    use runecall_plugin_proto::ui::{
        GridItem, GridSection, GridView, NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::Grid(GridView {
                id: "grid".into(),
                title: "Grid".into(),
                columns: 4,
                client_filtering: true,
                sections: vec![GridSection {
                    items: (0..4)
                        .map(|index| GridItem {
                            id: format!("g{index}"),
                            title: format!("Item {index}"),
                            ..GridItem::default()
                        })
                        .collect(),
                    ..GridSection::default()
                }],
                ..GridView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    rt.update(|s, _tx| {
        s.query = rune::TextEdit::new("Item");
        s.query.focused = true;
    });
    send(&mut rt, key(Key::Right));
    assert_eq!(
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .selected_index,
        1
    );

    send(&mut rt, key(Key::Left));
    assert_eq!(
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .selected_index,
        0
    );

    send(
        &mut rt,
        with_mods(
            Key::Right,
            Mods {
                shift: true,
                ..Mods::NONE
            },
        ),
    );
    assert_eq!(
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .selected_index,
        0
    );
}

#[test]
fn plugin_view_is_loading_preserved_on_noop_and_respected_on_replace() {
    use runecall_plugin_proto::ui::{ListView, NavDirective, RenderFrame, Toast, View};

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "loading-list".into(),
                title: "Loading".into(),
                is_loading: true,
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    assert!(rt.state.plugin_view.as_ref().unwrap().loading);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Noop,
            view: None,
            toast: Some(Toast {
                title: "Working".into(),
                ..Toast::default()
            }),
            search_text: None,
            status_bar: None,
        },
    );
    assert!(rt.state.plugin_view.as_ref().unwrap().loading);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "loading-list".into(),
                title: "Done".into(),
                is_loading: false,
                ..ListView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    assert!(!rt.state.plugin_view.as_ref().unwrap().loading);
}

#[test]
fn plugin_artwork_negative_cache_and_lru_eviction() {
    use crate::plugins::artwork::PluginArtworkResult;

    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.finish_plugin_artwork(
            PluginArtworkResult {
                generation: s.plugin_artwork_generation,
                lifecycle: crate::plugins::artwork::ArtworkLifecycle::Plugin,
                key: "missing-art".into(),
                pixels: None,
            },
            tx,
        );
    });
    rt.update(|s, tx| {
        for i in 0..260 {
            s.finish_plugin_artwork(
                PluginArtworkResult {
                    generation: s.plugin_artwork_generation,
                    lifecycle: crate::plugins::artwork::ArtworkLifecycle::Plugin,
                    key: format!("art-{i}"),
                    pixels: Some((1, 1, vec![255, 0, 0, 255])),
                },
                tx,
            );
        }
    });
    assert_eq!(rt.state.plugin_artwork.len(), 256);
    assert!(!rt.state.plugin_artwork.contains_key("art-0"));
    assert!(!rt.state.plugin_artwork.contains_key("art-3"));
    assert!(rt.state.plugin_artwork.contains_key("art-4"));
    assert!(rt.state.plugin_artwork.contains_key("art-259"));
}

#[test]
fn plugin_root_search_usage_boost_pinned_and_commands_scope() {
    use crate::plugins::DiscoveredPlugin;
    use runecall_plugin_proto::manifest::{
        CommandMode, CommandSpec, ExecutableSpec, PermissionsSpec, PluginManifest,
    };

    let plugin = DiscoveredPlugin {
        manifest: PluginManifest {
            id: "spotify".into(),
            name: "Spotify".into(),
            version: "0.1.0".into(),
            protocol: runecall_plugin_proto::PROTOCOL_VERSION,
            description: "Music control".into(),
            author: "Tester".into(),
            homepage: None,
            icon: None,
            executable: ExecutableSpec::Single("spotify.exe".into()),
            commands: vec![
                CommandSpec {
                    id: "library".into(),
                    title: "Spotify Library".into(),
                    subtitle: None,
                    mode: CommandMode::View,
                    keyword: Some("sp".into()),
                    keywords: Vec::new(),
                    placeholder: None,
                    icon: None,
                    default_hotkey: None,
                },
                CommandSpec {
                    id: "toggle-play".into(),
                    title: "Play Pause Spotify".into(),
                    subtitle: None,
                    mode: CommandMode::NoView,
                    keyword: None,
                    keywords: Vec::new(),
                    placeholder: None,
                    icon: None,
                    default_hotkey: None,
                },
            ],
            preferences: Vec::new(),
            permissions: PermissionsSpec::default(),
        },
        plugin_dir: std::path::PathBuf::from("."),
        executable_path: std::path::PathBuf::from("spotify.exe"),
        is_dev: false,
    };

    let (mut rt, _host) = runtime();
    rt.state.usage = Usage::default();
    rt.state.plugins = vec![plugin];
    rt.state.local.pinned.push("plugin:spotify:library".into());
    rt.state
        .usage
        .record("plugin:spotify:toggle-play", rt.state.now);
    rt.state.invalidate_snapshot();

    // Idle suggestions include pinned plugin command and recent NoView plugin command.
    rt.update(|s, _tx| s.recompute(true));
    assert!(rt.state.results.iter().any(|row| {
        row.id == "plugin:spotify:library" && row.section == crate::model::Section::Pinned
    }));
    assert!(rt.state.results.iter().any(|row| {
        row.id == "plugin:spotify:toggle-play" && row.section == crate::model::Section::Recent
    }));

    // Commands scope surfaces NoView plugin commands.
    rt.update(|s, tx| s.set_scope(Scope::Commands, tx));
    rt.update(|s, _tx| s.recompute(true));
    assert!(
        rt.state
            .results
            .iter()
            .any(|row| row.id == "plugin:spotify:toggle-play")
    );
    assert!(
        !rt.state
            .results
            .iter()
            .any(|row| row.id == "plugin:spotify:library")
    );
}

#[test]
fn keyword_auto_entry_and_prompt_rows_record_canonical_usage_for_recents() {
    use crate::plugins::DiscoveredPlugin;
    use runecall_plugin_proto::manifest::{
        CommandMode, CommandSpec, ExecutableSpec, PermissionsSpec, PluginManifest,
    };

    let steam = DiscoveredPlugin {
        manifest: PluginManifest {
            id: "steam".into(),
            name: "Steam".into(),
            version: "0.1.0".into(),
            protocol: runecall_plugin_proto::PROTOCOL_VERSION,
            description: "Steam library".into(),
            author: "Tester".into(),
            homepage: None,
            icon: None,
            executable: ExecutableSpec::Single("steam.exe".into()),
            commands: vec![CommandSpec {
                id: "library".into(),
                title: "Steam Library".into(),
                subtitle: None,
                mode: CommandMode::View,
                keyword: Some("ste".into()),
                keywords: Vec::new(),
                placeholder: None,
                icon: None,
                default_hotkey: None,
            }],
            preferences: Vec::new(),
            permissions: PermissionsSpec::default(),
        },
        plugin_dir: std::path::PathBuf::from("."),
        executable_path: std::path::PathBuf::from("steam.exe"),
        is_dev: false,
    };

    let (mut rt, _host) = runtime();
    rt.state.usage = Usage::default();
    rt.state.plugins = vec![steam];
    rt.state.invalidate_snapshot();

    // Auto-entering a plugin via keyword prefix records canonical plugin usage.
    rt.update(|s, tx| {
        s.query = rune::TextEdit::new("ste ");
        s.on_query_changed(tx);
    });
    assert_eq!(rt.state.subview, Some(SubView::Plugin));
    rt.update(|s, tx| {
        s.exit_plugin_view(tx);
        s.recompute(true);
    });
    assert_eq!(rt.state.results[0].id, "plugin:steam:library");
    assert_eq!(rt.state.results[0].section, crate::model::Section::Recent);

    // Advance clock by 1s and auto-enter Files view via `f `.
    rt.state.now += 1;
    rt.update(|s, tx| {
        s.query = rune::TextEdit::new("f ");
        s.on_query_changed(tx);
    });
    assert_eq!(rt.state.scope, Scope::Files);
    rt.update(|s, tx| {
        s.back_to_all(tx);
        s.recompute(true);
    });
    assert_eq!(rt.state.results[0].id, "view:files");
    assert_eq!(rt.state.results[0].section, crate::model::Section::Recent);
    assert_eq!(rt.state.results[1].id, "plugin:steam:library");
    assert!(
        rt.state
            .results
            .iter()
            .filter(|row| row.id == "view:files")
            .count()
            == 1,
        "view:files must not be duplicated in Tools & Views"
    );
}

#[test]
fn plugin_form_survives_hide_and_reopen_while_escape_still_exits() {
    use runecall_plugin_proto::ui::{
        FormField, FormFieldKind, FormView, NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    rt.update(|s, _| {
        let mut p = settings_plugin_discovered();
        p.manifest.id = "demo".into();
        p.manifest.permissions.clipboard = true;
        s.plugins.push(p);
    });
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::Form(FormView {
                id: "setup-form".into(),
                title: "Setup".into(),
                fields: vec![FormField {
                    id: "client_id".into(),
                    label: "Client ID".into(),
                    required: true,
                    kind: FormFieldKind::Text {
                        value: String::new(),
                        placeholder: None,
                    },
                    ..FormField::default()
                }],
                ..FormView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    rt.update(|s, tx| {
        if let Some(edit) = s.plugin_form_edits.get_mut("client_id") {
            edit.text = "my-client-id".into();
        }
        s.on_plugin_form_field_changed("client_id", tx);
    });
    rt.update(|s, tx| s.hide(tx));
    assert!(!rt.state.visible);
    assert_eq!(rt.state.subview, Some(SubView::Plugin));
    assert_eq!(rt.state.plugin_form_edits["client_id"].text, "my-client-id");

    rt.update(|s, tx| s.show(tx));
    assert!(rt.state.visible);
    assert_eq!(rt.state.subview, Some(SubView::Plugin));
    assert!(!rt.state.query.focused);
    assert_eq!(rt.state.plugin_form_edits["client_id"].text, "my-client-id");

    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.subview, None);
    assert!(rt.state.plugin_view.is_none());
}

#[test]
fn plugin_form_renders_inline_non_destructive_actions_and_hides_destructive_ones() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, ConfirmDialog, FormView, NavDirective,
        RenderFrame, Tone, View,
    };

    let copy_action = Action {
        id: "copy-redirect".into(),
        title: "Copy Redirect URI".into(),
        tone: Tone::Neutral,
        kind: ActionKind::CopyText {
            text: "http://127.0.0.1:43821/callback".into(),
            conceal: false,
        },
        ..Action::default()
    };
    let open_dash = Action {
        id: "open-dash".into(),
        title: "Open Spotify Dashboard".into(),
        tone: Tone::Accent,
        kind: ActionKind::OpenUri {
            uri: "https://developer.spotify.com/dashboard".into(),
        },
        ..Action::default()
    };
    let disconnect = Action {
        id: "disconnect".into(),
        title: "Disconnect Spotify".into(),
        tone: Tone::Danger,
        confirm: Some(ConfirmDialog {
            title: "Disconnect?".into(),
            destructive: true,
            ..ConfirmDialog::default()
        }),
        kind: ActionKind::Callback {
            payload: serde_json::Value::Null,
        },
        ..Action::default()
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    rt.update(|s, _| {
        let mut p = settings_plugin_discovered();
        p.manifest.id = "demo".into();
        p.manifest.permissions.clipboard = true;
        s.plugins.push(p);
    });
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::Form(FormView {
                id: "setup-form".into(),
                title: "Setup".into(),
                actions: Some(ActionPanel {
                    sections: vec![ActionSection {
                        title: None,
                        actions: vec![copy_action.clone(), open_dash, disconnect],
                    }],
                }),
                ..FormView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    rt.frame(1.0 / 60.0);

    assert!(rt.find("plugin-form-action-copy-redirect").is_some());
    assert!(rt.find("plugin-form-action-open-dash").is_some());
    assert!(rt.find("plugin-form-action-disconnect").is_none());

    rt.update(|s, tx| s.invoke_plugin_form_action(copy_action, tx));
    let toast = rt
        .state
        .plugin_view
        .as_ref()
        .unwrap()
        .toast
        .as_ref()
        .expect("toast after copy action");
    assert_eq!(toast.title, "Copied");
}

#[test]
fn plugin_status_bar_renders_and_handles_alt_shortcuts() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, IconRef, IconSource, ListItem, ListSection, ListView, NavDirective,
        RenderFrame, StatusActivity, StatusBar, StatusBarUpdate, View,
    };

    let (mut rt, host) = runtime();
    open_demo_plugin(&mut rt);
    let bar = StatusBar {
        icon: Some(IconRef {
            source: IconSource::Named("music".into()),
            tint: None,
            rounded: true,
        }),
        title: "Now Track".into(),
        subtitle: Some("Artist".into()),
        badge: None,
        progress: Some(0.5),
        progress_per_sec: Some(0.01),
        elapsed_secs: Some(60),
        total_secs: Some(180),
        activity: Some(StatusActivity::Equalizer { active: true }),
        actions: vec![
            Action {
                id: "toggle".into(),
                title: "Pause".into(),
                icon: Some(IconRef {
                    source: IconSource::Named("pause".into()),
                    tint: None,
                    rounded: false,
                }),
                shortcut: Some("Alt+1".into()),
                kind: ActionKind::Callback {
                    payload: serde_json::json!({"op": "toggle"}),
                },
                ..Action::default()
            },
            Action {
                id: "prev".into(),
                title: "Previous".into(),
                icon: Some(IconRef {
                    source: IconSource::Named("skip-back".into()),
                    tint: None,
                    rounded: false,
                }),
                shortcut: Some("Alt+2".into()),
                kind: ActionKind::Callback {
                    payload: serde_json::json!({"op": "prev"}),
                },
                ..Action::default()
            },
            Action {
                id: "next".into(),
                title: "Next".into(),
                icon: Some(IconRef {
                    source: IconSource::Named("skip-forward".into()),
                    tint: None,
                    rounded: false,
                }),
                shortcut: Some("Alt+3".into()),
                kind: ActionKind::Callback {
                    payload: serde_json::json!({"op": "next"}),
                },
                ..Action::default()
            },
        ],
    };
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "home".into(),
                title: "Home".into(),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "item-1".into(),
                        title: "Alpha".into(),
                        ..ListItem::default()
                    }],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            status_bar: Some(StatusBarUpdate::Set(bar)),
            ..RenderFrame::default()
        },
    );
    rt.frame(1.0 / 60.0);

    assert!(rt.find("plugin-status-bar").is_some());
    assert!(rt.find("plugin-status-action-0").is_some());
    assert!(rt.find("plugin-status-action-1").is_some());
    assert!(rt.find("plugin-status-action-2").is_some());

    // Ticker advances equalizer phase and smooth progress offset.
    let phase_before = rt.state.plugin_viz_phase;
    let offset_before = rt
        .state
        .plugin_view
        .as_ref()
        .unwrap()
        .status_bar_progress_offset;
    rt.update(|s, tx| s.tick_plugin_status_viz(tx));
    assert_eq!(rt.state.plugin_viz_phase, phase_before.wrapping_add(1));
    assert!(
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .status_bar_progress_offset
            > offset_before
    );
    for _ in 0..33 {
        rt.update(|s, tx| s.tick_plugin_status_viz(tx));
    }
    assert_eq!(
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .effective_status_time_label()
            .as_deref(),
        Some("01:01 / 03:00")
    );

    // Alt+1 / Alt+2 / Alt+3 dispatch status bar actions even with a non-empty query.
    rt.update(|s, _tx| {
        s.query = rune::TextEdit::new("Alpha");
        s.query.focused = true;
    });
    let before = host.plugin_requests().len();
    send(
        &mut rt,
        with_mods(
            Key::Text("1".into()),
            Mods {
                alt: true,
                ..Mods::NONE
            },
        ),
    );
    send(
        &mut rt,
        with_mods(
            Key::Text("2".into()),
            Mods {
                alt: true,
                ..Mods::NONE
            },
        ),
    );
    send(
        &mut rt,
        with_mods(
            Key::Text("3".into()),
            Mods {
                alt: true,
                ..Mods::NONE
            },
        ),
    );
    let dispatched: Vec<String> = host.plugin_requests()[before..]
        .iter()
        .filter_map(|req| match req {
            crate::plugins::PluginHostRequest::EventActionInvoked { params, .. } => {
                Some(params.action_id.clone())
            }
            _ => None,
        })
        .collect();
    assert_eq!(dispatched, vec!["toggle", "prev", "next"]);

    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Noop,
            status_bar: Some(StatusBarUpdate::Clear),
            ..RenderFrame::default()
        },
    );
    rt.frame(1.0 / 60.0);
    assert!(rt.find("plugin-status-bar").is_none());
}

#[test]
fn plugin_client_filtering_with_has_more_dispatches_search_changed() {
    use runecall_plugin_proto::ui::{
        ListItem, ListSection, ListView, NavDirective, RenderFrame, View,
    };

    let (mut rt, host) = runtime();
    open_demo_plugin(&mut rt);

    // client_filtering: true + has_more: true -> filters locally AND notifies plugin.
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "playlist".into(),
                title: "Playlist".into(),
                client_filtering: true,
                has_more: true,
                next_cursor: Some("50".into()),
                sections: vec![ListSection {
                    items: vec![
                        ListItem {
                            id: "t1".into(),
                            title: "Alpha Song".into(),
                            ..ListItem::default()
                        },
                        ListItem {
                            id: "t2".into(),
                            title: "Beta Song".into(),
                            ..ListItem::default()
                        },
                    ],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );
    let before = host.plugin_requests().len();
    rt.update(|s, tx| {
        s.query = rune::TextEdit::new("Alpha");
        s.on_plugin_query_changed(tx);
    });
    let view = rt.state.plugin_view.as_ref().unwrap();
    let matched_items: usize = view
        .filtered_list_items()
        .iter()
        .map(|section| section.items.len())
        .sum();
    assert_eq!(matched_items, 1);
    assert_eq!(view.current_item_count(), 2);
    let sent_with_more = host.plugin_requests()[before..].iter().any(|req| {
        matches!(
            req,
            crate::plugins::PluginHostRequest::EventSearchChanged { params, debounce: false, .. }
                if params.query == "Alpha" && params.view_id == "playlist"
        )
    });
    assert!(sent_with_more);

    // client_filtering: true + has_more: false -> filters locally with zero RPCs.
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "playlist-done".into(),
                title: "Playlist Done".into(),
                client_filtering: true,
                has_more: false,
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "t1".into(),
                        title: "Alpha Song".into(),
                        ..ListItem::default()
                    }],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );
    let before_done = host.plugin_requests().len();
    rt.update(|s, tx| {
        s.query = rune::TextEdit::new("Alp");
        s.on_plugin_query_changed(tx);
    });
    let sent_without_more = host.plugin_requests()[before_done..].iter().any(|req| {
        matches!(
            req,
            crate::plugins::PluginHostRequest::EventSearchChanged { .. }
        )
    });
    assert!(!sent_without_more);
}

#[test]
fn plugin_client_filter_auto_load_preserves_inflight_generation_across_keystrokes() {
    use runecall_plugin_proto::ui::{
        ListItem, ListSection, ListView, NavDirective, RenderFrame, View,
    };

    let (mut rt, host) = runtime();
    open_demo_plugin(&mut rt);

    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "playlist".into(),
                title: "Vibes".into(),
                client_filtering: true,
                has_more: true,
                next_cursor: Some("50".into()),
                sections: vec![ListSection {
                    items: (0..50)
                        .map(|i| ListItem {
                            id: format!("t{i}"),
                            title: format!("Track {i}"),
                            ..ListItem::default()
                        })
                        .collect(),
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );

    let before = host.plugin_requests().len();
    for partial in ["B", "Bi", "Bix", "Bixb", "Bixby"] {
        rt.update(|s, tx| {
            s.query = rune::TextEdit::new(partial);
            s.on_plugin_query_changed(tx);
        });
    }

    let search_requests: Vec<_> = host.plugin_requests()[before..]
        .iter()
        .filter_map(|req| match req {
            crate::plugins::PluginHostRequest::EventSearchChanged {
                generation,
                debounce,
                params,
                ..
            } => Some((*generation, *debounce, params.query.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(search_requests.len(), 1);
    let (inflight_gen, debounce, sent_query) = &search_requests[0];
    assert!(!debounce);
    assert_eq!(sent_query, "B");

    // Deliver the full 500-item playlist frame using the original in-flight generation.
    let mut all_items: Vec<ListItem> = (0..500)
        .map(|i| ListItem {
            id: format!("t{i}"),
            title: if i == 377 {
                "Bixby".into()
            } else {
                format!("Track {i}")
            },
            subtitle: if i == 377 {
                Some("Jackson 5 - Vibes".into())
            } else {
                None
            },
            ..ListItem::default()
        })
        .collect();
    all_items.push(ListItem {
        id: "t500".into(),
        title: "Outro".into(),
        ..ListItem::default()
    });
    send_demo_frame(
        &mut rt,
        *inflight_gen,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "playlist".into(),
                title: "Vibes".into(),
                client_filtering: true,
                has_more: false,
                sections: vec![ListSection {
                    items: all_items,
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );
    rt.frame(1.0 / 60.0);

    let view = rt.state.plugin_view.as_ref().unwrap();
    assert!(!view.top().unwrap().auto_loading);
    assert_eq!(view.current_item_count(), 1);
    let matched = view.selected_list_item().expect("matched Bixby item");
    assert_eq!(matched.id, "t377");
    assert_eq!(matched.title, "Bixby");
}

#[test]
fn plugin_loading_spinner_replaces_no_results_and_status_bar_action() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ListView, NavDirective, RenderFrame, StatusBar, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);

    let toggle_action = Action {
        id: "status-toggle".into(),
        title: "Play".into(),
        shortcut: Some("Alt+1".into()),
        kind: ActionKind::Callback {
            payload: serde_json::json!({}),
        },
        ..Action::default()
    };

    // Empty list while loading shows the loading state spinner, not "No results".
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "pl".into(),
                title: "Playlist".into(),
                client_filtering: true,
                is_loading: true,
                ..ListView::default()
            })),
            status_bar: Some(runecall_plugin_proto::ui::StatusBarUpdate::Set(StatusBar {
                title: "Song".into(),
                subtitle: Some("Artist".into()),
                actions: vec![toggle_action.clone()],
                ..StatusBar::default()
            })),
            ..RenderFrame::default()
        },
    );
    rt.frame(1.0 / 60.0);
    assert!(rt.find("plugin-loading-state").is_some());
    assert!(rt.find("plugin-empty-state").is_none());

    // Triggering a StatusBar callback marks that button pending and suppresses header loading pill.
    let generation = rt.state.plugin_view.as_ref().unwrap().generation;
    rt.update(|s, tx| {
        s.execute_plugin_status_action(toggle_action.clone(), "", tx);
    });
    rt.frame(1.0 / 60.0);
    let view = rt.state.plugin_view.as_ref().unwrap();
    assert_eq!(
        view.pending_status_action_id.as_deref(),
        Some("status-toggle")
    );
    assert!(rt.find("plugin-loading").is_none());

    // Delivering a frame clears pending_status_action_id.
    send_demo_frame(
        &mut rt,
        generation + 1,
        RenderFrame {
            nav: NavDirective::Noop,
            ..RenderFrame::default()
        },
    );
    assert!(
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .pending_status_action_id
            .is_none()
    );
}

#[test]
fn emoji_picker_tab_switches_to_emoticons_with_search_and_categories() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| s.set_scope(Scope::Emoji, tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.emoji_tab, crate::emoji::EmojiTab::Emoji);
    assert!(rt.find("emoji-tab-emoji").is_some());
    assert!(rt.find("emoji-tab-emoticons").is_some());
    assert!(rt.find("emoji-tone-button").is_some());

    // Pressing Tab toggles to Emoticons and hides skin tone dropdown button.
    send(&mut rt, key(Key::Tab));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.emoji_tab, crate::emoji::EmojiTab::Emoticons);
    assert!(rt.find("emoji-tone-button").is_none());
    assert_eq!(rt.state.emoji_grid_columns(), 3);
    assert_eq!(rt.state.results.len(), crate::kaomoji::EMOTICONS.len());

    // Category filter narrows results.
    rt.update(|s, tx| s.set_emoticon_category(crate::kaomoji::EmoticonCategory::Angry, tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.results.is_empty());
    assert!(rt.state.results.len() < crate::kaomoji::EMOTICONS.len());

    // Search matches signature kaomoji.
    rt.update(|s, tx| {
        s.set_emoticon_category(crate::kaomoji::EmoticonCategory::All, tx);
        s.query = rune::TextEdit::new("shrug");
        s.recompute(true);
    });
    assert!(rt.state.results.iter().any(|row| row.title.contains("ツ")));

    // Pressing Tab again returns to Emoji mode.
    send(&mut rt, key(Key::Tab));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.emoji_tab, crate::emoji::EmojiTab::Emoji);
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
    assert_eq!(rt.state.emoji_tab, crate::emoji::EmojiTab::Emoji);

    // Switch to Emoticons with plain Tab.
    send(&mut rt, key(Key::Tab));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.emoji_tab, crate::emoji::EmojiTab::Emoticons);

    // Open category dropdown, press End, and confirm the last valid category (index 7),
    // which is now Classic ASCII Emoticons (demoted to least significant).
    rt.update(|s, tx| s.toggle_emoji_dropdown(crate::emoji::EmojiDropdown::Category, tx));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::End));
    assert_eq!(rt.state.emoji_menu_index, 7);
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.emoticon_category,
        crate::kaomoji::EmoticonCategory::ClassicAscii
    );
    assert_eq!(rt.state.emoji_menu, None);
}

#[test]
fn emoticon_category_dropdown_order_puts_classic_ascii_last() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| s.set_scope(Scope::Emoji, tx));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Tab));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.emoji_tab, crate::emoji::EmojiTab::Emoticons);

    // Position 1 in the dropdown is now Happy (Classic ASCII moved to the end).
    rt.update(|s, tx| s.toggle_emoji_dropdown(crate::emoji::EmojiDropdown::Category, tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.emoji_menu_index, 0, "dropdown opens on All");
    send(&mut rt, key(Key::Down));
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.emoticon_category,
        crate::kaomoji::EmoticonCategory::Happy
    );

    // Reopening places the highlight at the current category's display position (Happy = 1),
    // and End lands on the last entry, Classic ASCII Emoticons.
    rt.update(|s, tx| s.toggle_emoji_dropdown(crate::emoji::EmojiDropdown::Category, tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.emoji_menu_index, 1);
    send(&mut rt, key(Key::End));
    assert_eq!(rt.state.emoji_menu_index, 7);
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.emoticon_category,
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
    assert_eq!(rt.state.emoji_tab, crate::emoji::EmojiTab::Emoticons);
    assert_eq!(
        rt.state.emoticon_category,
        crate::kaomoji::EmoticonCategory::All
    );

    let classic: std::collections::HashSet<&str> = crate::kaomoji::EMOTICONS
        .iter()
        .filter(|e| e.category == crate::kaomoji::EmoticonCategory::ClassicAscii)
        .map(|e| e.id)
        .collect();
    assert!(!classic.is_empty());
    let results = &rt.state.results;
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
    assert_eq!(rt.state.emoji_tab, crate::emoji::EmojiTab::Emoji);
    let emoji_len = rt.state.results.len();
    assert!(emoji_len > 100, "emoji catalogue loaded");

    // Attach a search service that never delivers: any async recompute would leave the results
    // stale, so this proves the switches compute inline (the real app has a live worker).
    rt.update(|s, _| {
        s.search_service = Some(crate::search::worker::SearchService::detached());
    });

    // Simulate an in-flight async recompute(false) (the pin / skin-tone path): request_async
    // records the current row id as pending_selection and marks the search pending. A reset
    // recompute must drop that bookkeeping so a later non-reset recompute cannot resurrect a
    // stale row id.
    rt.update(|s, _| s.recompute(false));
    assert!(rt.state.search_pending, "async recompute is in flight");
    assert!(
        rt.state.pending_selection.is_some(),
        "pending selection recorded by the in-flight async recompute"
    );

    rt.update(|s, tx| s.set_emoji_tab(crate::emoji::EmojiTab::Emoticons, tx));
    assert_eq!(rt.state.emoji_tab, crate::emoji::EmojiTab::Emoticons);
    assert!(
        rt.state.pending_selection.is_none(),
        "reset recompute clears the interrupted async search's pending selection"
    );
    assert!(
        !rt.state.search_pending,
        "sync recompute clears the pending flag"
    );
    assert_eq!(
        rt.state.results.len(),
        crate::kaomoji::EMOTICONS.len(),
        "tab switch applies emoticon results in the same update"
    );
    assert!(
        rt.state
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
    assert!(!rt.state.results.is_empty());
    assert!(
        rt.state.results.len() < crate::kaomoji::EMOTICONS.len(),
        "category filter narrows results inline"
    );
    assert!(
        rt.state.results.iter().all(|r| r
            .id
            .strip_prefix("emoticon:")
            .is_some_and(|id| happy.contains(id))),
        "every result belongs to the newly selected category"
    );

    rt.update(|s, tx| s.set_emoji_tab(crate::emoji::EmojiTab::Emoji, tx));
    assert_eq!(
        rt.state.results.len(),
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
    rt.update(|s, _| s.list_scroll_measured = false);
    let (emoji_max, emoji_viewport) = view::list_scroll_metrics(&rt.state);
    let emoji_rows = crate::emoji::grid_rows(
        rt.state.results.len(),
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
    assert_eq!(rt.state.emoji_tab, crate::emoji::EmojiTab::Emoticons);
    rt.update(|s, _| s.list_scroll_measured = false);
    let (emoticon_max, emoticon_viewport) = view::list_scroll_metrics(&rt.state);
    let emoticon_rows = crate::emoji::grid_rows(
        rt.state.results.len(),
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
fn plugin_auto_loading_preserves_newer_query_and_redispatches_when_has_more() {
    use runecall_plugin_proto::ui::{
        ListItem, ListSection, ListView, NavDirective, RenderFrame, View,
    };

    let (mut rt, host) = runtime();
    open_demo_plugin(&mut rt);

    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "playlist".into(),
                title: "Playlist".into(),
                client_filtering: true,
                has_more: true,
                next_cursor: Some("50".into()),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "t1".into(),
                        title: "Alpha Song".into(),
                        ..ListItem::default()
                    }],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );

    // First query starts auto_loading.
    let before = host.plugin_requests().len();
    rt.update(|s, tx| {
        s.query = rune::TextEdit::new("a");
        s.on_plugin_query_changed(tx);
    });
    let gen1 = rt.state.plugin_view.as_ref().unwrap().generation;
    assert!(
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .auto_loading
    );
    assert_eq!(
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .auto_loading_query
            .as_deref(),
        Some("a")
    );

    // Second keystroke while in-flight coalesces locally without bumping generation.
    rt.update(|s, tx| {
        s.query = rune::TextEdit::new("ab");
        s.on_plugin_query_changed(tx);
    });
    assert_eq!(rt.state.plugin_view.as_ref().unwrap().generation, gen1);
    assert_eq!(host.plugin_requests()[before..].len(), 1);

    // Stale search_text in the returning frame must not overwrite "ab", and has_more: true
    // must trigger a single non-debounced re-dispatch for "ab".
    send_demo_frame(
        &mut rt,
        gen1,
        RenderFrame {
            nav: NavDirective::Replace,
            search_text: Some("a".into()),
            view: Some(View::List(ListView {
                id: "playlist".into(),
                title: "Playlist".into(),
                client_filtering: true,
                has_more: true,
                next_cursor: Some("100".into()),
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "t1".into(),
                        title: "Alpha Song".into(),
                        ..ListItem::default()
                    }],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );
    assert_eq!(rt.state.query.text, "ab");
    assert_eq!(
        rt.state.plugin_view.as_ref().unwrap().top().unwrap().query,
        "ab"
    );
    let gen2 = rt.state.plugin_view.as_ref().unwrap().generation;
    assert_eq!(gen2, gen1 + 1);
    let reqs = host.plugin_requests();
    assert_eq!(reqs[before..].len(), 2);
    assert!(matches!(
        &reqs[before + 1],
        crate::plugins::PluginHostRequest::EventSearchChanged { params, debounce: false, .. }
            if params.query == "ab" && params.view_id == "playlist"
    ));

    // Type "abc" while gen2 is in-flight, then finish with has_more: false:
    // query must still be preserved, and no extra RPC should be dispatched.
    rt.update(|s, tx| {
        s.query = rune::TextEdit::new("abc");
        s.on_plugin_query_changed(tx);
    });
    send_demo_frame(
        &mut rt,
        gen2,
        RenderFrame {
            nav: NavDirective::Replace,
            search_text: Some("ab".into()),
            view: Some(View::List(ListView {
                id: "playlist".into(),
                title: "Playlist".into(),
                client_filtering: true,
                has_more: false,
                sections: vec![ListSection {
                    items: vec![ListItem {
                        id: "t1".into(),
                        title: "Alpha Song".into(),
                        ..ListItem::default()
                    }],
                    ..ListSection::default()
                }],
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );
    assert_eq!(rt.state.query.text, "abc");
    assert_eq!(
        rt.state.plugin_view.as_ref().unwrap().top().unwrap().query,
        "abc"
    );
    assert_eq!(host.plugin_requests()[before..].len(), 2);
    assert!(
        !rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .auto_loading
    );
    assert_eq!(
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .auto_loading_query,
        None
    );
}

#[test]
fn plugin_ctrl_up_down_jumps_between_sections() {
    use runecall_plugin_proto::ui::{
        ListItem, ListSection, ListView, NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                id: "search".into(),
                title: "Search".into(),
                sections: vec![
                    ListSection {
                        title: Some("Tracks".into()),
                        items: (0..2)
                            .map(|i| ListItem {
                                id: format!("t{i}"),
                                title: format!("Track {i}"),
                                ..ListItem::default()
                            })
                            .collect(),
                        ..ListSection::default()
                    },
                    ListSection {
                        title: Some("Albums".into()),
                        items: (0..3)
                            .map(|i| ListItem {
                                id: format!("a{i}"),
                                title: format!("Album {i}"),
                                ..ListItem::default()
                            })
                            .collect(),
                        ..ListSection::default()
                    },
                    ListSection {
                        title: Some("Artists".into()),
                        items: (0..2)
                            .map(|i| ListItem {
                                id: format!("ar{i}"),
                                title: format!("Artist {i}"),
                                ..ListItem::default()
                            })
                            .collect(),
                        ..ListSection::default()
                    },
                ],
                ..ListView::default()
            })),
            ..RenderFrame::default()
        },
    );
    let selected = |rt: &Runtime<AppState>| {
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .selected_index
    };
    assert_eq!(selected(&rt), 0);

    send(&mut rt, with_mods(Key::Down, ctrl()));
    assert_eq!(selected(&rt), 2);

    send(&mut rt, with_mods(Key::Down, ctrl()));
    assert_eq!(selected(&rt), 5);

    // From the second item of the last section, Ctrl+Down does not jump backward.
    rt.update(|s, _tx| {
        s.plugin_view
            .as_mut()
            .unwrap()
            .top_mut()
            .unwrap()
            .selected_index = 6;
    });
    send(&mut rt, with_mods(Key::Down, ctrl()));
    assert_eq!(selected(&rt), 6);

    send(&mut rt, with_mods(Key::Up, ctrl()));
    assert_eq!(selected(&rt), 2);

    send(&mut rt, with_mods(Key::Up, ctrl()));
    assert_eq!(selected(&rt), 0);
}

#[test]
fn plugin_toast_auto_dismiss_clears_matching_seq_only() {
    use runecall_plugin_proto::ui::{NavDirective, RenderFrame, Toast, ToastStyle};

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);

    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Noop,
            toast: Some(Toast {
                title: "First".into(),
                message: None,
                style: ToastStyle::Success,
            }),
            ..RenderFrame::default()
        },
    );
    assert!(rt.state.plugin_view.as_ref().unwrap().toast.is_some());

    // Simulate a second toast replacing the first; stale sequence clears nothing.
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Noop,
            toast: Some(Toast {
                title: "Second".into(),
                message: None,
                style: ToastStyle::Error,
            }),
            ..RenderFrame::default()
        },
    );
    rt.update(|s, tx| s.clear_plugin_toast_if_seq(1, tx));
    assert_eq!(
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .toast
            .as_ref()
            .map(|t| t.title.as_str()),
        Some("Second")
    );

    // Clearing with seq 2 removes the second toast.
    rt.update(|s, tx| s.clear_plugin_toast_if_seq(2, tx));
    assert!(rt.state.plugin_view.as_ref().unwrap().toast.is_none());
}

fn test_installed_plugin(
    id: &str,
    name: &str,
    version: &str,
    is_dev: bool,
    permissions: runecall_plugin_proto::manifest::PermissionsSpec,
) -> crate::plugins::DiscoveredPlugin {
    crate::plugins::DiscoveredPlugin {
        manifest: runecall_plugin_proto::manifest::PluginManifest {
            id: id.into(),
            name: name.into(),
            version: version.into(),
            protocol: runecall_plugin_proto::PROTOCOL_VERSION,
            description: format!("{name} plugin"),
            author: "Runecall / Nerhz".into(),
            homepage: None,
            icon: None,
            executable: runecall_plugin_proto::manifest::ExecutableSpec::Platform {
                windows: Some("app.exe".into()),
                linux: Some("app".into()),
            },
            permissions,
            commands: Vec::new(),
            preferences: Vec::new(),
        },
        plugin_dir: std::path::PathBuf::from(format!("/plugins/{id}")),
        executable_path: std::path::PathBuf::from(format!("/plugins/{id}/app.exe")),
        is_dev,
    }
}

#[test]
fn plugin_auto_update_installs_same_permission_update_and_skips_dev() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    std::fs::create_dir_all(&plugins_dir).unwrap();
    let target = crate::plugins::marketplace::current_target_key();
    let registry = serde_json::json!({
        "schema_version": 1,
        "plugins": [
            {
                "id": "demo-auto",
                "name": "Demo Auto",
                "version": "1.1.0",
                "author": "Runecall / Nerhz",
                "verified": true,
                "permissions": {
                    "network": ["api.example.com"],
                    "clipboard": true
                },
                "artifacts": {
                    target: {
                        "url": "https://example.com/demo-auto-1.1.0.zip",
                        "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
                    }
                }
            },
            {
                "id": "demo-dev",
                "name": "Demo Dev",
                "version": "2.0.0",
                "author": "Runecall / Nerhz",
                "verified": true,
                "permissions": {},
                "artifacts": {
                    target: {
                        "url": "https://example.com/demo-dev-2.0.0.zip",
                        "sha256": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
                    }
                }
            }
        ]
    })
    .to_string();

    let (mut rt, host) = runtime();
    rt.update(|s, _tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = true;
        s.plugins = vec![
            test_installed_plugin(
                "demo-auto",
                "Demo Auto",
                "1.0.0",
                false,
                runecall_plugin_proto::manifest::PermissionsSpec {
                    network: vec!["api.example.com".into()],
                    clipboard: true,
                    ..Default::default()
                },
            ),
            test_installed_plugin("demo-dev", "Demo Dev", "1.0.0", true, Default::default()),
        ];
        s.start_plugin_auto_update_check();
    });
    assert!(rt.state.plugin_auto_update_check_active);
    assert_eq!(host.marketplace_registry_requests().len(), 1);

    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    let install_reqs = host.marketplace_install_requests();
    assert_eq!(install_reqs.len(), 1);
    assert_eq!(install_reqs[0].plugin_id, "demo-auto");
    assert_eq!(install_reqs[0].expected_version.as_deref(), Some("1.1.0"));
    assert_eq!(
        rt.state.plugin_auto_update_active.as_deref(),
        Some("demo-auto")
    );
    assert!(rt.state.plugin_permission_updates.is_empty());

    rt.update(|s, tx| {
        s.finish_marketplace_install("demo-auto".into(), Ok(plugins_dir.join("demo-auto")), tx);
    });
    assert!(rt.state.plugin_auto_update_active.is_none());
    assert!(rt.state.marketplace_busy_plugin.is_none());
}

#[test]
fn plugin_auto_update_blocks_new_permissions_and_shows_review_banner() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let target = crate::plugins::marketplace::current_target_key();
    let registry = serde_json::json!({
        "schema_version": 1,
        "plugins": [
            {
                "id": "demo-perm",
                "name": "Demo Perm",
                "version": "1.2.0",
                "author": "Runecall / Nerhz",
                "verified": true,
                "permissions": {
                    "network": ["api.example.com"],
                    "fs_read": ["~/Documents"]
                },
                "artifacts": {
                    target: {
                        "url": "https://example.com/demo-perm-1.2.0.zip",
                        "sha256": "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc"
                    }
                }
            }
        ]
    })
    .to_string();

    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = true;
        s.plugins = vec![test_installed_plugin(
            "demo-perm",
            "Demo Perm",
            "1.0.0",
            false,
            runecall_plugin_proto::manifest::PermissionsSpec {
                network: vec!["api.example.com".into()],
                ..Default::default()
            },
        )];
        s.show(tx);
        s.start_plugin_auto_update_check();
    });
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    rt.frame(1.0 / 60.0);

    // Must not auto-install when a new permission is requested.
    assert!(host.marketplace_install_requests().is_empty());
    assert_eq!(rt.state.plugin_permission_updates.len(), 1);
    assert_eq!(
        rt.state.plugin_permission_updates[0].added_permissions,
        vec!["Files read (~/Documents)"]
    );
    assert!(rt.find("plugin-permission-update-banner").is_some());
    assert!(rt.find("plugin-permission-banner-review").is_some());
    assert!(rt.find("plugin-permission-banner-dismiss").is_some());

    // Clicking Review opens Settings -> Plugins -> Marketplace with confirm review open.
    tap_key(&mut rt, "plugin-permission-banner-review");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.settings_tab, crate::model::SettingsTab::Plugins);
    assert_eq!(
        rt.state.plugin_settings_subtab,
        crate::model::PluginSettingsSubTab::Marketplace
    );
    assert_eq!(
        rt.state.marketplace_confirm_install.as_deref(),
        Some("demo-perm")
    );
}

#[test]
fn plugin_auto_update_blocks_directory_preference_kind_change() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let target = crate::plugins::marketplace::current_target_key();
    // Registry candidate: same version bump, but vault_path flips from text to
    // directory and a $PREF_ fs_read root appears.
    let registry = serde_json::json!({
        "schema_version": 1,
        "plugins": [
            {
                "id": "dir-pref-demo",
                "name": "Dir Pref Demo",
                "version": "1.2.0",
                "author": "Runecall / Nerhz",
                "verified": true,
                "permissions": { "fs_read": ["$PREF_VAULT_PATH"] },
                "preferences": [
                    { "key": "vault_path", "title": "Vault", "kind": "directory" }
                ],
                "artifacts": {
                    target: {
                        "url": "https://example.com/dir-pref-demo-1.2.0.zip",
                        "sha256": "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc"
                    }
                }
            }
        ]
    })
    .to_string();

    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = true;
        // Installed v1.0.0: vault_path was a plain text preference, no fs_read root.
        let mut installed = dir_pref_plugin_discovered();
        installed.manifest.version = "1.0.0".into();
        installed.manifest.permissions.fs_read = Vec::new();
        installed.manifest.preferences[0].kind =
            runecall_plugin_proto::manifest::PreferenceKind::Text;
        installed.manifest.preferences[0].default = None;
        s.plugins = vec![installed];
        s.show(tx);
        s.start_plugin_auto_update_check();
    });
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    rt.frame(1.0 / 60.0);

    // The kind change plus new root must hold back the auto-update and show a banner.
    assert!(
        host.marketplace_install_requests().is_empty(),
        "directory-preference kind change must not auto-install"
    );
    assert_eq!(rt.state.plugin_permission_updates.len(), 1);
    let labels = &rt.state.plugin_permission_updates[0].added_permissions;
    assert!(
        labels.iter().any(|label| label.contains("Files read")),
        "{labels:?}"
    );
    assert!(
        labels.iter().any(|label| label.contains("kind changed")),
        "{labels:?}"
    );
    assert!(rt.find("plugin-permission-update-banner").is_some());
}

#[test]
fn plugin_auto_update_respects_disabled_setting() {
    let (mut rt, host) = runtime();
    rt.update(|s, _tx| {
        s.settings.auto_update_plugins = false;
        s.plugins = vec![test_installed_plugin(
            "demo-off",
            "Demo Off",
            "1.0.0",
            false,
            Default::default(),
        )];
        s.start_plugin_auto_update_check();
    });
    assert!(!rt.state.plugin_auto_update_check_active);
    assert!(host.marketplace_registry_requests().is_empty());
}

#[test]
fn plugin_auto_update_skips_unverified_and_custom_registry() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let target = crate::plugins::marketplace::current_target_key();
    let registry = serde_json::json!({
        "schema_version": 1,
        "plugins": [
            {
                "id": "demo-unverified",
                "name": "Demo Unverified",
                "version": "1.1.0",
                "author": "Unknown Author",
                "verified": false,
                "permissions": {},
                "artifacts": {
                    target: {
                        "url": "https://example.com/demo-unverified-1.1.0.zip",
                        "sha256": "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd"
                    }
                }
            }
        ]
    })
    .to_string();

    // Unverified plugin on official registry must NOT auto-update.
    let (mut rt, host) = runtime();
    rt.update(|s, _tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = true;
        s.plugins = vec![test_installed_plugin(
            "demo-unverified",
            "Demo Unverified",
            "1.0.0",
            false,
            Default::default(),
        )];
        s.start_plugin_auto_update_check();
    });
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    assert!(host.marketplace_install_requests().is_empty());

    // Even a verified plugin on a custom unsigned registry must NOT auto-update.
    let custom_registry = serde_json::json!({
        "schema_version": 1,
        "plugins": [
            {
                "id": "demo-custom",
                "name": "Demo Custom",
                "version": "1.1.0",
                "author": "Runecall / Nerhz",
                "verified": true,
                "permissions": {},
                "artifacts": {
                    target: {
                        "url": "https://example.com/demo-custom-1.1.0.zip",
                        "sha256": "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee"
                    }
                }
            }
        ]
    })
    .to_string();
    let (mut rt, host) = runtime();
    rt.update(|s, _tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = true;
        s.settings.plugin_registry_url = "https://example.com/custom-index.json".into();
        s.plugins = vec![test_installed_plugin(
            "demo-custom",
            "Demo Custom",
            "1.0.0",
            false,
            Default::default(),
        )];
        s.start_plugin_auto_update_check();
    });
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(custom_registry), tx));
    assert!(host.marketplace_install_requests().is_empty());
}

#[test]
fn plugin_auto_update_revalidates_before_pumping_queued_install() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let target = crate::plugins::marketplace::current_target_key();
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = true;
        s.plugins = vec![test_installed_plugin(
            "demo-recheck",
            "Demo Recheck",
            "1.0.0",
            false,
            Default::default(),
        )];
        // Simulate an already-queued ID whose registry metadata now adds a new permission.
        s.plugin_auto_update_queue.push_back("demo-recheck".into());
        s.marketplace_plugins = vec![crate::plugins::marketplace::MarketplacePlugin {
            id: "demo-recheck".into(),
            name: "Demo Recheck".into(),
            version: "1.1.0".into(),
            author: "Runecall / Nerhz".into(),
            verified: true,
            permissions: runecall_plugin_proto::manifest::PermissionsSpec {
                clipboard: true,
                ..Default::default()
            },
            artifacts: std::collections::BTreeMap::from([(
                target.to_owned(),
                crate::plugins::marketplace::MarketplaceArtifact {
                    url: "https://example.com/demo-recheck-1.1.0.zip".into(),
                    sha256: "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff"
                        .into(),
                    size_bytes: None,
                },
            )]),
            ..Default::default()
        }];
        s.marketplace_busy_plugin = Some("other".into());
        s.finish_marketplace_install("other".into(), Ok(plugins_dir.join("other")), tx);
    });
    assert!(rt.state.plugin_auto_update_queue.is_empty());
    assert!(host.marketplace_install_requests().is_empty());
    assert!(rt.state.plugin_auto_update_active.is_none());
}

#[test]
fn plugin_auto_update_offline_startup_uses_cache_and_retries_marketplace() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let target = crate::plugins::marketplace::current_target_key();
    let cached = serde_json::json!({
        "schema_version": 1,
        "plugins": [
            {
                "id": "demo-cached",
                "name": "Demo Cached",
                "version": "1.2.0",
                "author": "Runecall / Nerhz",
                "verified": true,
                "permissions": {
                    "clipboard": true
                },
                "artifacts": {
                    target: {
                        "url": "https://example.com/demo-cached-1.2.0.zip",
                        "sha256": "1111111111111111111111111111111111111111111111111111111111111111"
                    }
                }
            }
        ]
    })
    .to_string();

    let (mut rt, host) = runtime();
    host.write_plugin_registry_cache(&cached).unwrap();
    rt.update(|s, _tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = true;
        s.plugins = vec![test_installed_plugin(
            "demo-cached",
            "Demo Cached",
            "1.0.0",
            false,
            Default::default(),
        )];
        s.start_plugin_auto_update_check();
    });
    assert_eq!(host.marketplace_registry_requests().len(), 1);
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Err("offline".into()), tx));

    // Permission update from cache surfaces, nothing auto-installs, and Marketplace stays unloaded so it retries.
    assert!(host.marketplace_install_requests().is_empty());
    assert_eq!(rt.state.plugin_permission_updates.len(), 1);
    assert_eq!(
        rt.state.plugin_permission_updates[0].plugin_id,
        "demo-cached"
    );
    assert!(rt.state.marketplace_error.is_none());

    // Opening Settings -> Plugins -> Marketplace triggers a fresh fetch.
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
        s.set_plugin_settings_subtab(crate::model::PluginSettingsSubTab::Marketplace, tx);
    });
    assert_eq!(host.marketplace_registry_requests().len(), 2);
}

fn manual_update_registry(
    id: &str,
    version: &str,
    verified: bool,
    permissions: runecall_plugin_proto::manifest::PermissionsSpec,
) -> String {
    let target = crate::plugins::marketplace::current_target_key();
    serde_json::json!({
        "schema_version": 1,
        "plugins": [{
            "id": id,
            "name": id,
            "version": version,
            "author": if verified { "Runecall / Nerhz" } else { "Unknown Author" },
            "verified": verified,
            "permissions": permissions,
            "artifacts": {
                target: {
                    "url": format!("https://example.com/{id}-{version}.zip"),
                    "sha256": "a".repeat(64)
                }
            }
        }]
    })
    .to_string()
}

fn manual_update_registry_pair(first_id: &str, second_id: &str, version: &str) -> String {
    let target = crate::plugins::marketplace::current_target_key();
    let entry = |id: &str| {
        serde_json::json!({
            "id": id,
            "name": id,
            "version": version,
            "author": "Runecall / Nerhz",
            "verified": true,
            "permissions": {},
            "artifacts": {
                target: {
                    "url": format!("https://example.com/{id}-{version}.zip"),
                    "sha256": "a".repeat(64)
                }
            }
        })
    };
    serde_json::json!({
        "schema_version": 1,
        "plugins": [entry(first_id), entry(second_id)]
    })
    .to_string()
}

#[test]
fn manual_update_check_overrides_disabled_auto_update_for_verified_plugins() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let permissions = runecall_plugin_proto::manifest::PermissionsSpec {
        network: vec!["api.example.com".into()],
        clipboard: true,
        ..Default::default()
    };
    let registry = manual_update_registry("demo-manual", "1.1.0", true, permissions.clone());
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = false;
        s.plugins = vec![test_installed_plugin(
            "demo-manual",
            "Demo Manual",
            "1.0.0",
            false,
            permissions.clone(),
        )];
        s.check_for_updates(tx);
        // Repeating the explicit action must not issue another registry request.
        s.check_for_updates(tx);
    });
    assert!(rt.state.plugin_manual_update_check_active);
    assert_eq!(host.marketplace_registry_requests().len(), 1);

    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    let requests = host.marketplace_install_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].plugin_id, "demo-manual");
    let allowed = requests[0].max_allowed_surface.as_ref().unwrap();
    assert_eq!(allowed.permissions, permissions);
    assert_eq!(allowed.preferences, Some(Default::default()));
    assert_eq!(
        rt.state.plugin_auto_update_active.as_deref(),
        Some("demo-manual")
    );
    assert!(rt.state.plugin_permission_updates.is_empty());

    rt.update(|s, tx| {
        s.finish_marketplace_install(
            "demo-manual".into(),
            Ok(plugins_dir.join("demo-manual")),
            tx,
        );
    });
    assert!(rt.state.plugin_auto_update_active.is_none());
    assert!(rt.state.plugin_manual_update_ids.is_empty());
    assert!(rt.state.plugin_auto_update_queue.is_empty());
}

#[test]
fn manual_update_check_never_installs_permission_increases_or_unverified_plugins() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let installed_permissions = runecall_plugin_proto::manifest::PermissionsSpec {
        network: vec!["api.example.com".into()],
        ..Default::default()
    };
    let mut candidate_permissions = installed_permissions.clone();
    candidate_permissions.fs_read.push("~/Documents".into());
    let registry = manual_update_registry("demo-permission", "1.2.0", true, candidate_permissions);
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = false;
        s.plugins = vec![test_installed_plugin(
            "demo-permission",
            "Demo Permission",
            "1.0.0",
            false,
            installed_permissions,
        )];
        s.check_for_updates(tx);
    });
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    assert!(host.marketplace_install_requests().is_empty());
    assert_eq!(rt.state.plugin_permission_updates.len(), 1);
    assert_eq!(
        rt.state.plugin_permission_updates[0].added_permissions,
        vec!["Files read (~/Documents)"]
    );
    assert!(rt.state.plugin_manual_update_ids.is_empty());
    assert_eq!(
        host.huds().last().map(|(title, _)| title.as_str()),
        Some("Plugin review required")
    );

    let registry = manual_update_registry("demo-unverified", "1.1.0", false, Default::default());
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = false;
        s.plugins = vec![test_installed_plugin(
            "demo-unverified",
            "Demo Unverified",
            "1.0.0",
            false,
            Default::default(),
        )];
        s.check_for_updates(tx);
    });
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    assert!(host.marketplace_install_requests().is_empty());
    assert!(rt.state.plugin_manual_update_ids.is_empty());
    assert_eq!(
        host.huds().last().map(|(title, _)| title.as_str()),
        Some("Plugin update check complete")
    );
    assert_eq!(
        rt.state
            .marketplace_status
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("No verified plugin updates to install")
    );
}

#[test]
fn manual_update_check_attaches_to_an_in_flight_auto_fetch() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let registry = manual_update_registry("demo-attached", "1.1.0", true, Default::default());
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = true;
        s.plugins = vec![test_installed_plugin(
            "demo-attached",
            "Demo Attached",
            "1.0.0",
            false,
            Default::default(),
        )];
        s.start_plugin_auto_update_check();
        s.settings.auto_update_plugins = false;
        s.check_for_updates(tx);
    });
    assert_eq!(host.marketplace_registry_requests().len(), 1);
    assert!(rt.state.plugin_manual_update_check_active);

    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    assert_eq!(host.marketplace_install_requests().len(), 1);
    assert_eq!(
        host.marketplace_install_requests()[0].plugin_id,
        "demo-attached"
    );
}

#[test]
fn manual_update_check_during_install_fetches_and_queues_until_completion() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let registry = manual_update_registry("demo-manual", "1.1.0", true, Default::default());
    let installed = test_installed_plugin(
        "demo-manual",
        "Demo Manual",
        "1.0.0",
        false,
        Default::default(),
    );
    let other = test_installed_plugin("other", "Other", "1.0.0", false, Default::default());
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = false;
        s.plugins = vec![installed.clone(), other.clone()];
        s.marketplace_busy_plugin = Some("other".into());
        s.check_for_updates(tx);
        // A repeated explicit action coalesces with the same in-flight manual check.
        s.check_for_updates(tx);
    });

    assert!(rt.state.plugin_manual_update_check_active);
    assert_eq!(host.marketplace_registry_requests().len(), 1);
    assert!(rt.state.marketplace_status.is_some());
    assert_eq!(
        rt.state
            .marketplace_status
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Checking verified plugin updates...")
    );

    // The registry can finish while the unrelated install is still running. Authorization is
    // retained, but the existing queue must not start a second install concurrently.
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    assert!(host.marketplace_install_requests().is_empty());
    assert!(rt.state.plugin_manual_update_ids.contains("demo-manual"));
    assert_eq!(rt.state.plugin_auto_update_queue.len(), 1);

    host.set_discovered_plugins(vec![installed.clone(), other.clone()], Vec::new());
    rt.update(|s, tx| {
        s.finish_marketplace_install("other".into(), Ok(plugins_dir.join("other")), tx);
    });
    assert_eq!(
        rt.state
            .marketplace_status
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Checking verified plugin updates...")
    );
    let requests = host.marketplace_install_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].plugin_id, "demo-manual");
    assert_eq!(
        rt.state.marketplace_busy_plugin.as_deref(),
        Some("demo-manual")
    );

    let updated = test_installed_plugin(
        "demo-manual",
        "Demo Manual",
        "1.1.0",
        false,
        Default::default(),
    );
    host.set_discovered_plugins(vec![updated, other.clone()], Vec::new());
    rt.update(|s, tx| {
        s.finish_marketplace_install(
            "demo-manual".into(),
            Ok(plugins_dir.join("demo-manual")),
            tx,
        );
    });
    assert!(rt.state.plugin_auto_update_active.is_none());
    assert!(rt.state.marketplace_busy_plugin.is_none());
    assert!(rt.state.plugin_manual_update_ids.is_empty());
    assert!(rt.state.plugin_auto_update_queue.is_empty());
    assert!(rt.state.plugins.iter().any(|plugin| {
        plugin.manifest.id == "demo-manual" && plugin.manifest.version == "1.1.0"
    }));
    assert!(rt.state.marketplace_status.is_none());
}

#[test]
fn manual_update_check_completes_when_install_finishes_before_registry() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let registry = manual_update_registry("demo-manual", "1.1.0", true, Default::default());
    let installed = test_installed_plugin(
        "demo-manual",
        "Demo Manual",
        "1.0.0",
        false,
        Default::default(),
    );
    let other = test_installed_plugin("other", "Other", "1.0.0", false, Default::default());
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = false;
        s.plugins = vec![installed.clone(), other.clone()];
        s.marketplace_busy_plugin = Some("other".into());
        s.check_for_updates(tx);
    });

    assert!(rt.state.plugin_manual_update_check_active);
    assert_eq!(host.marketplace_registry_requests().len(), 1);
    assert!(rt.state.marketplace_status.is_some());
    assert_eq!(
        rt.state
            .marketplace_status
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Checking verified plugin updates...")
    );

    // Finishing the install first must not cancel or consume the pending registry intent.
    host.set_discovered_plugins(vec![installed.clone(), other.clone()], Vec::new());
    rt.update(|s, tx| {
        s.finish_marketplace_install("other".into(), Ok(plugins_dir.join("other")), tx);
    });
    assert_eq!(
        rt.state
            .marketplace_status
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Checking verified plugin updates...")
    );
    assert!(host.marketplace_install_requests().is_empty());
    assert!(rt.state.plugin_manual_update_check_active);
    assert!(rt.state.marketplace_busy_plugin.is_none());

    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    let requests = host.marketplace_install_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].plugin_id, "demo-manual");
    assert_eq!(
        rt.state.marketplace_busy_plugin.as_deref(),
        Some("demo-manual")
    );

    let updated = test_installed_plugin(
        "demo-manual",
        "Demo Manual",
        "1.1.0",
        false,
        Default::default(),
    );
    host.set_discovered_plugins(vec![updated, other.clone()], Vec::new());
    rt.update(|s, tx| {
        s.finish_marketplace_install(
            "demo-manual".into(),
            Ok(plugins_dir.join("demo-manual")),
            tx,
        );
    });
    assert!(rt.state.plugin_auto_update_active.is_none());
    assert!(rt.state.marketplace_busy_plugin.is_none());
    assert!(rt.state.plugin_manual_update_ids.is_empty());
    assert!(rt.state.plugin_auto_update_queue.is_empty());
    assert!(rt.state.marketplace_status.is_none());
}

#[test]
fn manual_update_status_drains_after_auto_queue_completion() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let registry = manual_update_registry_pair("demo-a", "demo-b", "1.1.0");
    let first = test_installed_plugin("demo-a", "Demo A", "1.0.0", false, Default::default());
    let second = test_installed_plugin("demo-b", "Demo B", "1.0.0", false, Default::default());
    let (mut rt, host) = runtime();

    // Start the ordinary automatic queue: A is active and B is waiting.
    rt.update(|s, _tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = true;
        s.plugins = vec![first.clone(), second.clone()];
        s.start_plugin_auto_update_check();
    });
    assert_eq!(host.marketplace_registry_requests().len(), 1);
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry.clone()), tx));
    assert_eq!(rt.state.marketplace_busy_plugin.as_deref(), Some("demo-a"));
    assert_eq!(rt.state.plugin_auto_update_queue.len(), 1);
    assert_eq!(host.marketplace_install_requests().len(), 1);

    // The explicit check overlaps A and attaches a second registry fetch.
    rt.update(|s, tx| s.check_for_updates(tx));
    assert!(rt.state.plugin_manual_update_check_active);
    assert_eq!(host.marketplace_registry_requests().len(), 2);
    assert_eq!(
        rt.state
            .marketplace_status
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Checking verified plugin updates...")
    );
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    assert_eq!(host.marketplace_install_requests().len(), 1);
    assert!(rt.state.plugin_manual_update_ids.contains("demo-a"));
    assert!(rt.state.plugin_manual_update_ids.contains("demo-b"));
    assert_eq!(
        rt.state
            .marketplace_status
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Checking verified plugin updates...")
    );

    // A completes as an automatic/manual-authorized install; B must remain pending and the
    // in-progress notice must remain until B drains.
    let first_updated =
        test_installed_plugin("demo-a", "Demo A", "1.1.0", false, Default::default());
    host.set_discovered_plugins(vec![first_updated.clone(), second.clone()], Vec::new());
    rt.update(|s, tx| {
        s.finish_marketplace_install("demo-a".into(), Ok(plugins_dir.join("demo-a")), tx);
    });
    assert_eq!(host.marketplace_install_requests().len(), 2);
    assert_eq!(rt.state.marketplace_busy_plugin.as_deref(), Some("demo-b"));
    assert_eq!(
        rt.state
            .marketplace_status
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Checking verified plugin updates...")
    );

    let second_updated =
        test_installed_plugin("demo-b", "Demo B", "1.1.0", false, Default::default());
    host.set_discovered_plugins(vec![first_updated, second_updated], Vec::new());
    rt.update(|s, tx| {
        s.finish_marketplace_install("demo-b".into(), Ok(plugins_dir.join("demo-b")), tx);
    });
    assert!(rt.state.plugin_auto_update_active.is_none());
    assert!(rt.state.marketplace_busy_plugin.is_none());
    assert!(rt.state.plugin_manual_update_ids.is_empty());
    assert!(rt.state.plugin_auto_update_queue.is_empty());
    assert!(rt.state.marketplace_status.is_none());
}

#[test]
fn manual_update_check_error_clears_busy_status() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let installed = test_installed_plugin(
        "demo-manual",
        "Demo Manual",
        "1.0.0",
        false,
        Default::default(),
    );
    let other = test_installed_plugin("other", "Other", "1.0.0", false, Default::default());
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = false;
        s.plugins = vec![installed, other];
        s.marketplace_busy_plugin = Some("other".into());
        s.check_for_updates(tx);
    });
    assert_eq!(
        rt.state
            .marketplace_status
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Checking verified plugin updates...")
    );

    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Err("offline".into()), tx));
    assert!(rt.state.marketplace_error.is_some());
    assert!(rt.state.marketplace_status.is_none());
    assert!(host.marketplace_install_requests().is_empty());
}

#[test]
fn manual_update_check_no_updates_replaces_busy_status() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let registry = manual_update_registry("demo-manual", "1.0.0", true, Default::default());
    let installed = test_installed_plugin(
        "demo-manual",
        "Demo Manual",
        "1.0.0",
        false,
        Default::default(),
    );
    let other = test_installed_plugin("other", "Other", "1.0.0", false, Default::default());
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = false;
        s.plugins = vec![installed, other];
        s.marketplace_busy_plugin = Some("other".into());
        s.check_for_updates(tx);
    });
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    assert_eq!(
        rt.state
            .marketplace_status
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("No verified plugin updates to install")
    );
    assert!(host.marketplace_install_requests().is_empty());
}

#[test]
fn no_update_notice_does_not_survive_into_a_later_check_that_installs() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let no_updates = manual_update_registry("demo-manual", "1.0.0", true, Default::default());
    let found_update = manual_update_registry("demo-manual", "1.1.0", true, Default::default());
    let installed = test_installed_plugin(
        "demo-manual",
        "Demo Manual",
        "1.0.0",
        false,
        Default::default(),
    );
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = false;
        s.plugins = vec![installed];
        s.check_for_updates(tx);
    });
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(no_updates), tx));
    assert_eq!(
        rt.state
            .marketplace_status
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("No verified plugin updates to install")
    );

    // Start a later check and capture each status before asserting the whole sequence. This
    // keeps the before-fix evidence for the start, registry, and final install states together.
    rt.update(|s, tx| s.check_for_updates(tx));
    let after_start = rt.state.marketplace_status.clone();
    assert!(rt.state.plugin_manual_update_check_active);
    assert_eq!(host.marketplace_registry_requests().len(), 2);
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(found_update), tx));
    let after_registry = rt.state.marketplace_status.clone();
    assert_eq!(host.marketplace_install_requests().len(), 1);
    assert_eq!(
        host.marketplace_install_requests()[0].plugin_id,
        "demo-manual"
    );

    let updated = test_installed_plugin(
        "demo-manual",
        "Demo Manual",
        "1.1.0",
        false,
        Default::default(),
    );
    host.set_discovered_plugins(vec![updated], Vec::new());
    rt.update(|s, tx| {
        s.finish_marketplace_install(
            "demo-manual".into(),
            Ok(plugins_dir.join("demo-manual")),
            tx,
        );
    });
    let after_install = rt.state.marketplace_status.clone();
    assert!(rt.state.plugin_auto_update_active.is_none());
    assert!(rt.state.marketplace_busy_plugin.is_none());
    assert!(rt.state.plugin_manual_update_ids.is_empty());
    assert!(rt.state.plugin_auto_update_queue.is_empty());
    assert_eq!(
        (after_start, after_registry, after_install),
        (None, None, None),
        "a prior no-update notice must be retired when a later check finds and installs an update"
    );
}

#[test]
fn manual_terminal_error_is_retired_by_a_later_check() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let found_update = manual_update_registry("demo-manual", "1.1.0", true, Default::default());
    let no_updates = manual_update_registry("demo-manual", "1.0.0", true, Default::default());
    let installed = test_installed_plugin(
        "demo-manual",
        "Demo Manual",
        "1.0.0",
        false,
        Default::default(),
    );
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = false;
        s.plugins = vec![installed];
        s.check_for_updates(tx);
    });
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(found_update), tx));
    assert_eq!(host.marketplace_install_requests().len(), 1);
    rt.update(|s, tx| {
        s.finish_marketplace_install("demo-manual".into(), Err("boom".into()), tx);
    });
    assert_eq!(
        rt.state
            .marketplace_status
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Could not install demo-manual: boom")
    );

    rt.update(|s, tx| s.check_for_updates(tx));
    let after_start = rt.state.marketplace_status.clone();
    assert!(rt.state.plugin_manual_update_check_active);
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(no_updates), tx));
    let after_no_update = rt.state.marketplace_status.clone();
    assert_eq!(host.marketplace_install_requests().len(), 1);
    assert_eq!(after_start, None, "the prior manual error must be retired");
    assert_eq!(
        after_no_update.as_ref().map(|notice| notice.text.as_str()),
        Some("No verified plugin updates to install"),
        "the current check must keep its own no-update success notice"
    );
}

#[test]
fn new_manual_check_preserves_newer_unrelated_notice() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let no_updates = manual_update_registry("demo-manual", "1.0.0", true, Default::default());
    let installed = test_installed_plugin(
        "demo-manual",
        "Demo Manual",
        "1.0.0",
        false,
        Default::default(),
    );
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
        s.settings.auto_update_plugins = false;
        s.plugins = vec![installed];
        s.check_for_updates(tx);
    });
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(no_updates), tx));
    assert_eq!(
        rt.state
            .marketplace_status
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("No verified plugin updates to install")
    );

    let unrelated = crate::model::Notice::info("Unrelated Marketplace notice");
    rt.update(|s, _tx| s.marketplace_status = Some(unrelated.clone()));
    rt.update(|s, tx| s.check_for_updates(tx));
    assert_eq!(
        rt.state.marketplace_status,
        Some(unrelated),
        "retiring an older manual notice must not erase a newer unrelated notice"
    );
}

#[test]
fn emoji_dropdown_arrow_keys_close_without_moving_grid_selection() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "em ");
    send(&mut rt, key(Key::Right));
    assert_eq!(rt.state.selected, 1);
    send(&mut rt, with_mods(Key::Command('t'), ctrl()));
    assert_eq!(
        rt.state.emoji_menu,
        Some(crate::emoji::EmojiDropdown::Category)
    );
    let selected_before = rt.state.selected;
    send(&mut rt, key(Key::Right));
    assert_eq!(rt.state.emoji_menu, None, "Right closes the open dropdown");
    assert_eq!(
        rt.state.selected, selected_before,
        "closing the dropdown must not also move the grid selection"
    );
    send(&mut rt, with_mods(Key::Command('t'), ctrl()));
    assert!(rt.state.emoji_menu.is_some());
    send(&mut rt, key(Key::Left));
    assert_eq!(rt.state.emoji_menu, None, "Left closes the open dropdown");
    assert_eq!(
        rt.state.selected, selected_before,
        "closing the dropdown must not also move the grid selection"
    );
    for page_key in [Key::PageDown, Key::PageUp] {
        send(&mut rt, with_mods(Key::Command('t'), ctrl()));
        assert!(rt.state.emoji_menu.is_some());
        send(&mut rt, key(page_key.clone()));
        assert_eq!(
            rt.state.emoji_menu, None,
            "{page_key:?} closes the open dropdown"
        );
        assert_eq!(
            rt.state.selected, selected_before,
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
        s.show_onboarding = true;
    });
    rt.update(|s, tx| s.hide(tx));
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.modal, Modal::Onboarding);
    assert_eq!(rt.presented_focus_key(), Some("onboarding-dialog"));
    send(&mut rt, key(Key::Tab));
    assert_eq!(
        rt.presented_focus_key(),
        Some("onboarding-dialog"),
        "Tab must not move focus behind the modal scrim"
    );
    assert_eq!(rt.state.modal, Modal::Onboarding);
    send(&mut rt, shift_tab());
    assert_eq!(
        rt.presented_focus_key(),
        Some("onboarding-dialog"),
        "Shift+Tab must not move focus behind the modal scrim"
    );
    assert_eq!(rt.state.modal, Modal::Onboarding);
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
        rt.state.plugin_settings_subtab,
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
        rt.state.plugin_settings_subtab,
        crate::model::PluginSettingsSubTab::Installed,
        "Enter should reactivate the Installed subtab"
    );
}

#[test]
fn eval_history_down_arrow_traverses_rows() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.eval_history
            .record_raw(crate::eval::EvalModule::Math, "2+2", "2+2", "4", "4", s.now);
        s.eval_history.record_raw(
            crate::eval::EvalModule::Math,
            "3*3",
            "3*3",
            "9",
            "9",
            s.now + 1,
        );
        s.eval_history.record_raw(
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

#[test]
fn plugin_frame_arriving_while_drawer_open_restores_focus() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, FormField, FormFieldKind, FormView,
        NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    let form_frame = |value: &str| RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::Form(FormView {
            id: "async-form".into(),
            title: "Setup".into(),
            fields: vec![FormField {
                id: "token".into(),
                label: "Token".into(),
                kind: FormFieldKind::Text {
                    value: value.into(),
                    placeholder: None,
                },
                ..FormField::default()
            }],
            actions: Some(ActionPanel {
                sections: vec![ActionSection {
                    title: None,
                    actions: vec![Action {
                        id: "copy".into(),
                        title: "Copy".into(),
                        kind: ActionKind::CopyText {
                            text: "d1".into(),
                            conceal: false,
                        },
                        ..Action::default()
                    }],
                }],
            }),
            ..FormView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    };
    send_demo_frame(&mut rt, 0, form_frame(""));

    // Focus the field and open the drawer.
    rt.update(|_, tx| tx.focus("plugin-form-input-token", true));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("plugin-form-input-token"));
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert_eq!(rt.presented_focus_key(), Some("plugin-action-drawer"));

    // An async frame arrives while the drawer is open (same form id, server refresh).
    send_demo_frame(&mut rt, 0, form_frame("server-value"));
    assert!(
        !rt.state.plugin_view.as_ref().unwrap().action_panel_open,
        "the frame closes the drawer"
    );
    assert_eq!(
        rt.presented_focus_key(),
        Some("plugin-form-input-token"),
        "focus must return to the pre-drawer field, not be orphaned"
    );

    // The next keystroke must edit the field, not tear down the plugin session.
    send(&mut rt, key(Key::Text("x".into())));
    assert!(
        rt.state.plugin_view.is_some(),
        "typing after an async frame must not close the plugin"
    );
    assert_eq!(rt.state.query.text, "");
    let values = &rt
        .state
        .plugin_view
        .as_ref()
        .unwrap()
        .top()
        .unwrap()
        .form_values;
    assert_eq!(
        values["token"],
        serde_json::json!("x"),
        "the keystroke lands in the restored field (same-form refresh preserves user values)"
    );
}

#[test]
fn plugin_drawer_submit_action_keeps_validation_error_focus() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, FormField, FormFieldKind, FormView,
        NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::Form(FormView {
                id: "submit-form".into(),
                title: "Setup".into(),
                fields: vec![
                    FormField {
                        id: "token".into(),
                        label: "Token".into(),
                        required: true,
                        kind: FormFieldKind::Text {
                            value: String::new(),
                            placeholder: None,
                        },
                        ..FormField::default()
                    },
                    FormField {
                        id: "note".into(),
                        label: "Note".into(),
                        kind: FormFieldKind::Text {
                            value: String::new(),
                            placeholder: None,
                        },
                        ..FormField::default()
                    },
                ],
                actions: Some(ActionPanel {
                    sections: vec![ActionSection {
                        title: None,
                        actions: vec![Action {
                            id: "submit".into(),
                            title: "Submit".into(),
                            kind: ActionKind::SubmitForm,
                            ..Action::default()
                        }],
                    }],
                }),
                ..FormView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );

    // Focus the second field, open the drawer, and activate the Submit action.
    rt.update(|_, tx| tx.focus("plugin-form-input-note", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert_eq!(rt.presented_focus_key(), Some("plugin-action-drawer"));
    send(&mut rt, key(Key::Enter));

    // Validation fails on the required empty token field: focus must stay on the
    // error field, not jump back to the pre-drawer control.
    assert_eq!(
        rt.presented_focus_key(),
        Some("plugin-form-input-token"),
        "validation error focus must not be overridden by the drawer restore"
    );
    assert_eq!(
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .form_focus_index,
        0
    );
}

#[test]
fn plugin_list_nav_frame_while_drawer_open_restores_query_focus() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, ListItem, ListSection, ListView,
        NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    let list_frame = |nav: NavDirective, id: &str| RenderFrame {
        nav,
        view: Some(View::List(ListView {
            id: id.into(),
            title: "List".into(),
            sections: vec![ListSection {
                items: vec![ListItem {
                    id: "i1".into(),
                    title: "One".into(),
                    actions: Some(ActionPanel {
                        sections: vec![ActionSection {
                            title: None,
                            actions: vec![Action {
                                id: "copy".into(),
                                title: "Copy".into(),
                                kind: ActionKind::CopyText {
                                    text: "d1".into(),
                                    conceal: false,
                                },
                                ..Action::default()
                            }],
                        }],
                    }),
                    ..ListItem::default()
                }],
                ..ListSection::default()
            }],
            ..ListView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    };
    send_demo_frame(&mut rt, 0, list_frame(NavDirective::Replace, "level-1"));
    assert_eq!(rt.presented_focus_key(), Some("query"));

    // Open the drawer from the query, then an async navigation frame arrives.
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert_eq!(rt.presented_focus_key(), Some("plugin-action-drawer"));
    send_demo_frame(&mut rt, 0, list_frame(NavDirective::Push, "level-2"));
    assert!(
        !rt.state.plugin_view.as_ref().unwrap().action_panel_open,
        "the navigation frame closes the drawer"
    );
    assert_eq!(rt.state.plugin_view.as_ref().unwrap().stack.len(), 2);
    assert_eq!(
        rt.presented_focus_key(),
        Some("query"),
        "list-to-list navigation must restore the pre-drawer query focus, not orphan it"
    );

    // Typing reaches the query, matching pre-drawer behavior.
    send(&mut rt, key(Key::Text("a".into())));
    assert_eq!(rt.state.query.text, "a");
    assert!(rt.state.plugin_view.is_some());
}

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
    assert_eq!(rt.state.emoji_tab, crate::emoji::EmojiTab::Emoticons);
    assert_eq!(rt.presented_focus_key(), Some("query"));
    rt.update(|_, tx| tx.focus("emoji-tab-emoticons", false));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Left));
    assert_eq!(rt.state.emoji_tab, crate::emoji::EmojiTab::Emoji);
    assert_eq!(rt.presented_focus_key(), Some("query"));
    // Manual activation: Enter on a focused inactive pill switches the tab.
    rt.update(|_, tx| tx.focus("emoji-tab-emoticons", false));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.emoji_tab, crate::emoji::EmojiTab::Emoji);
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.emoji_tab, crate::emoji::EmojiTab::Emoticons);
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn eval_history_arrow_keys_move_between_entries() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        for (i, q) in ["2+2", "3*3", "4*4"].iter().enumerate() {
            s.eval_history.record_raw(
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
    rt.update(|s, _| s.emoji_tab = crate::emoji::EmojiTab::Emoticons);
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.results.is_empty());
    assert_eq!(rt.state.selected, 0);
    send(&mut rt, key(Key::Right));
    assert_eq!(rt.state.selected, 1);
    // Emoticon grids render 3 columns, so Down moves by one row of three.
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.selected, 4);
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.selected, 7);
    send(&mut rt, key(Key::Up));
    assert_eq!(rt.state.selected, 4);
}

#[test]
fn action_panel_arrow_keys_move_selection() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "visual code");
    rt.update(|s, _| {
        let end = s.query.text.len();
        s.query.anchor = end;
        s.query.focus = end;
    });
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Right));
    assert!(rt.state.panel_open);
    assert_eq!(rt.presented_focus_key(), Some("panel-filter"));
    // The panel is a combobox: the filter keeps focus while arrows move the selection.
    let start = rt.state.panel_selected;
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.panel_selected, start + 1);
    assert_eq!(rt.presented_focus_key(), Some("panel-filter"));
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.panel_selected, start + 2);
    send(&mut rt, key(Key::Up));
    assert_eq!(rt.state.panel_selected, start + 1);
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
    assert!(!rt.state.results.is_empty());
    let start = rt.state.selected;
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.selected, start + 1);
    send(&mut rt, key(Key::Up));
    assert_eq!(rt.state.selected, start);
}
