use super::*;

/// Install deterministic detached-preview data for interaction tests.
pub fn install_preview_window_demo(state: &mut AppState) {
    apply_demo(state);
    state.files.index.entries = std::sync::Arc::new(demo_files());
    state.settings.file_search_roots = vec!["C:/dev".into(), "C:/Users/you/Documents".into()];
    state.set_query_text("f report");
    let path = state
        .selected_row()
        .and_then(|row| match &row.action {
            crate::model::Action::OpenFile { path } => Some(path.clone()),
            _ => None,
        })
        .unwrap_or_else(|| std::path::PathBuf::from("C:/dev/runecall.log"));
    let mut text = String::new();
    for index in 0..40 {
        text.push_str(&format!(
            "2026-04-09 14:{:02}:{:02} :: Function Check_StepInstalled : step {index:02} completed with processor verification and a fairly long trailing detail for wrapping.\n",
            index,
            (index * 7) % 60
        ));
    }
    state.files.preview.current = Some(FilePreview {
        name: "runecall.log".into(),
        size: 25_900,
        modified: Some("2026-04-09 14:29".into()),
        content: FilePreviewContent::Text {
            text,
            truncated: false,
        },
        path,
    });
    state.files.preview_window.open = true;
    state.files.preview_window.wrap = true;
    state.files.preview_window.scroll_offset = 0.0;
    state.files.preview_window.scroll_max = 0.0;
}

pub fn scene_preview_window(state: &mut AppState) {
    install_preview_window_demo(state);
    state.refresh_overlays();
}

pub fn scene_paused(state: &mut AppState) {
    apply_demo(state);
    state.clipboard.store.clear();
    state.clipboard.paused = true;
    state.paused_signal.store(true, Ordering::SeqCst);
    state.search.scope = Scope::Clipboard;
    state.set_query_text("");
    state.overlays.notice = Some(crate::model::Notice::success("Clipboard history paused"));
}

pub fn scene_empty(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("zzzz");
}

pub fn scene_calc_error(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("=1/0");
}

pub fn scene_issues(state: &mut AppState) {
    apply_demo(state);
    state.catalog.data.issues = vec![
        "commands.toml: command #2 (\"Deploy blog\"): script.cwd is not a directory: C:/dev/blog"
            .into(),
        "commands.toml: command #4 (\"Old link\"): url must start with http:// or https://".into(),
    ];
    state.startup_warning = Some(
        "Could not register Alt+Space: Conflict. Use the tray icon or edit config.toml.".into(),
    );
    state.set_query_text("deploy");
}

pub fn scene_confirm(state: &mut AppState) {
    apply_demo(state);
    state.search.scope = Scope::Clipboard;
    state.set_query_text("");
    state.overlays.modal = Modal::ClearClipboard;
}

pub fn scene_kill_confirm(state: &mut AppState) {
    apply_demo(state);
    state.search.scope = Scope::Windows;
    state.set_query_text("");
    state.search.selected = 2;
    state.refresh_overlays();
    state.overlays.modal = Modal::KillProcess {
        pid: 4424,
        name: "Windows Terminal".into(),
    };
}

pub fn scene_error_notice(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("deploy");
    state.overlays.notice = Some(crate::model::Notice::error(
        "Could not launch: The system cannot find the file specified. (os error 2)",
    ));
}

pub fn scene_gen(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("gen");
}

pub fn scene_commands(state: &mut AppState) {
    apply_demo(state);
    state.local.pinned = vec!["clip-demo-2".into()];
    state.clipboard.store.set_pinned(&state.local.pinned);
    state.set_query_text("my");
}

pub fn scene_update(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("update");
}

pub fn scene_alias(state: &mut AppState) {
    apply_demo(state);
    state
        .local
        .aliases
        .insert("app:spotify".into(), "sp".into());
    state.set_query_text("sptoif");
}

pub fn scene_applications(state: &mut AppState) {
    apply_demo(state);
    state.search.scope = Scope::Applications;
    state.set_query_text("");
}
