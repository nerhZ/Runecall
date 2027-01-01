use crate::platform::UiHost;
use crate::tests::harness::*;

#[test]
fn deferred_boot_tasks_wait_for_shell_readiness() {
    let (mut rt, host) = runtime();
    host.set_shell_ready(false);
    rt.update(|s, _| {
        s.visible = false;
        s.boot_tasks_pending = true;
        s.catalog.data.apps_loaded = false;
    });
    let scans_before = host.file_scan_requests().len();
    let refresh_before = host.refresh_apps_calls();

    rt.update(|s, tx| {
        let _ = crate::app::poll_app(s, 0.0, tx);
    });
    assert!(rt.state.boot_tasks_pending);
    assert_eq!(host.file_scan_requests().len(), scans_before);
    assert_eq!(host.refresh_apps_calls(), refresh_before);

    host.set_shell_ready(true);
    rt.update(|s, tx| {
        let _ = crate::app::poll_app(s, 0.25, tx);
    });
    assert!(!rt.state.boot_tasks_pending);
    assert_eq!(host.refresh_apps_calls(), refresh_before + 1);
    assert!(host.file_scan_requests().len() > scans_before);

    let scans_after = host.file_scan_requests().len();
    let refresh_after = host.refresh_apps_calls();
    rt.update(|s, tx| {
        let _ = crate::app::poll_app(s, 0.5, tx);
    });
    assert_eq!(host.file_scan_requests().len(), scans_after);
    assert_eq!(host.refresh_apps_calls(), refresh_after);
}

#[test]
fn deferred_boot_tasks_start_on_first_summon_before_shell_is_ready() {
    let (mut rt, host) = runtime();
    host.set_shell_ready(false);
    rt.update(|s, _| {
        s.boot_tasks_pending = true;
        s.catalog.data.apps_loaded = false;
        s.visible = true;
    });
    let scans_before = host.file_scan_requests().len();
    let refresh_before = host.refresh_apps_calls();

    rt.update(|s, tx| {
        let _ = crate::app::poll_app(s, 0.0, tx);
    });
    assert!(!rt.state.boot_tasks_pending);
    assert_eq!(host.refresh_apps_calls(), refresh_before + 1);
    assert!(host.file_scan_requests().len() > scans_before);
}

#[test]
fn startup_toggle_resyncs_after_partial_failure() {
    let (mut rt, host) = runtime();
    host.set_startup_enabled(true).unwrap();
    rt.update(|s, _| {
        s.startup_enabled = true;
    });
    host.fail_next_startup_toggle("Could not open Task Scheduler", Some(false));

    rt.update(|s, _| s.toggle_startup());

    assert!(!rt.state.startup_enabled);
    let notice = rt
        .state
        .settings_ui
        .notice
        .clone()
        .expect("toggle failure shows error notice");
    assert_eq!(notice.tone, crate::model::NoticeTone::Error);
    assert!(notice.text.contains("Task Scheduler"));
}

#[test]
fn startup_toggle_keeps_previous_state_when_followup_query_fails() {
    let (mut rt, host) = runtime();
    host.set_startup_enabled(true).unwrap();
    rt.update(|s, _| {
        s.startup_enabled = true;
    });
    host.fail_next_startup_toggle("Could not remove startup task", None);
    host.fail_startup_query(Some("Could not open Task Scheduler"));

    rt.update(|s, _| s.toggle_startup());

    assert!(rt.state.startup_enabled);
    let notice = rt
        .state
        .settings_ui
        .notice
        .clone()
        .expect("toggle failure shows error notice");
    assert_eq!(notice.tone, crate::model::NoticeTone::Error);
    assert!(notice.text.contains("Could not remove startup task"));
}

#[test]
fn general_settings_query_error_keeps_startup_state_and_shows_notice() {
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.startup_enabled = true;
    });
    host.fail_startup_query(Some("Could not query the startup task"));

    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::General), tx);
    });

    assert!(rt.state.startup_enabled);
    let notice = rt
        .state
        .settings_ui
        .notice
        .clone()
        .expect("startup query failure shows error notice");
    assert_eq!(notice.tone, crate::model::NoticeTone::Error);
    assert!(notice.text.contains("Could not read startup setting"));
}
