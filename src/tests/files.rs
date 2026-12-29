use super::*;

#[test]
fn file_search_prefix_opens_files_and_offers_file_actions() {
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.files.index.entries = Arc::new(fixtures::demo_files());
        s.settings.file_search_roots = vec!["C:/dev".into(), "C:/Users/you/Documents".into()];
        s.set_query_text("f final-report");
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results.len(), 1);
    assert_eq!(rt.state.search.results[0].kind, RowKind::File);
    assert_eq!(rt.state.search.results[0].title, "final-report.pdf");
    assert!(rt.find("files").is_none());
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.opened_paths().len(), 1);
    assert!(host.opened_paths()[0].ends_with("final-report.pdf"));
    assert!(!rt.state.visible);

    // File action panel: Open in Terminal uses the containing folder.
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.files.index.entries = Arc::new(fixtures::demo_files());
        s.set_query_text("f final-report");
    });
    rt.frame(1.0 / 60.0);
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    let actions = rt.state.overlays.panel_actions.clone();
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
    assert_eq!(rt.state.search.query.text, query);
    assert_eq!(
        rt.state.search.results.len(),
        1,
        "forward-slash path should list its folder: {:?}",
        rt.state
            .search
            .results
            .iter()
            .map(|r| &r.title)
            .collect::<Vec<_>>()
    );
    assert_eq!(rt.state.search.results[0].title, "nested");
    // Enter and Ctrl+Tab drill into folders while keeping the forward-slash query style, and
    // Alt+Up walks back up without switching to backslashes.
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.search.query.text, format!("{forward}/nested/"));
    assert_eq!(rt.state.search.results.len(), 1);
    assert_eq!(rt.state.search.results[0].title, "file.txt");

    send(&mut rt, with_mods(Key::Up, Mods::ALT));
    assert_eq!(rt.state.search.query.text, query);
    assert_eq!(rt.state.search.results[0].title, "nested");

    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.search.query.text, format!("{forward}/nested/"));
    assert_eq!(rt.state.search.results[0].title, "file.txt");

    // Explicitly typing a nested forward-slash path (without a trailing slash) also works.
    let nested_forward = format!("{forward}/nested");
    rt.update(|s, _| s.set_query_text(&nested_forward));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results.len(), 1);
    assert_eq!(rt.state.search.results[0].title, "file.txt");
}

#[test]
fn path_browsing_forward_slash_file_opens_directly() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("note.txt");
    std::fs::write(&file, "hi").unwrap();
    let forward_file = file.to_string_lossy().replace('\\', "/");
    let (mut rt, host) = runtime();
    paste(&mut rt, &forward_file);
    assert_eq!(rt.state.search.results.len(), 1);
    assert_eq!(rt.state.search.results[0].title, "note.txt");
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
    assert_eq!(rt.state.search.results.len(), 2);
    assert_eq!(rt.state.search.results[0].title, "nested");
    assert_eq!(rt.state.search.results[1].title, "root.txt");
    assert!(rt.find("action-panel").is_none());
    assert!(rt.find("footer-actions-button").is_some());

    // Enter on a folder drills into it inside Runecall instead of opening Explorer.
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.search.scope, Scope::All);
    assert_eq!(rt.state.search.results.len(), 1);
    assert_eq!(rt.state.search.results[0].title, "hello.txt");
    assert_eq!(
        rt.state.search.query.text,
        crate::path_browse::dir_query(&nested),
        "query points at the drilled folder"
    );
    assert_eq!(rt.presented_focus_key(), Some("query"));

    // Ctrl+Tab on a folder drills in.
    rt.update(|s, tx| s.browse_folder(dir.path(), tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].title, "nested");
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(rt.state.search.results[0].title, "hello.txt");
    assert_eq!(
        rt.state.search.query.text,
        crate::path_browse::dir_query(&nested)
    );

    // Alt+Up goes to the parent folder; repeated Alt+Up reaches the parent of the original dir.
    send(&mut rt, with_mods(Key::Up, Mods::ALT));
    assert_eq!(rt.state.search.results[0].title, "nested");
    assert_eq!(
        rt.state.search.query.text,
        crate::path_browse::dir_query(dir.path())
    );
    send(&mut rt, with_mods(Key::Up, Mods::ALT));
    assert_eq!(
        rt.state.search.query.text,
        crate::path_browse::dir_query(&crate::path_browse::parent_dir(dir.path()).unwrap())
    );

    // Plain Tab no longer switches views while a file is selected in path browsing.
    rt.update(|s, tx| s.browse_folder(dir.path(), tx));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Down));
    assert_eq!(
        rt.state.search.results[rt.state.search.selected].title,
        "root.txt"
    );
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.state.search.scope, Scope::All);
    assert_eq!(
        rt.state.search.query.text,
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
    assert_eq!(rt.state.search.results.len(), 1);
    assert_eq!(rt.state.search.results[0].title, "report.txt");

    // The always-visible panel offers path and file actions.
    for action in [
        PanelAction::CopyPath,
        PanelAction::CopyFile,
        PanelAction::RenameFile,
        PanelAction::RecycleFile,
        PanelAction::ParentFolder,
    ] {
        assert!(
            rt.state.overlays.panel_actions.contains(&action),
            "missing {action:?} in {:?}",
            rt.state.overlays.panel_actions
        );
    }

    // Copy File sends the actual path via UiHost::copy_files and shows a HUD.
    rt.update(|s, tx| {
        assert!(s.open_panel(tx));
    });
    rt.frame(1.0 / 60.0);
    paste(&mut rt, "copy file");
    assert!(rt.find("panel-filter").is_some());
    assert_eq!(
        rt.state.overlays.panel_actions.first(),
        Some(&PanelAction::CopyFile)
    );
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
    assert_eq!(
        rt.state.overlays.panel_actions.first(),
        Some(&PanelAction::CopyFile)
    );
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
    assert!(rt.state.overlays.panel_open);
    paste(&mut rt, "rename");
    assert_eq!(
        rt.state.overlays.panel_actions,
        vec![PanelAction::RenameFile]
    );
    send(&mut rt, key(Key::Enter));
    assert!(matches!(rt.state.overlays.modal, Modal::RenameFile { .. }));
    assert_eq!(rt.presented_focus_key(), Some("rename-input"));
    assert!(rt.find("rename-dialog").is_some());

    // Invalid name stays in the modal with an inline error.
    rt.update(|s, _| {
        let focused = s.overlays.rename_draft.focused;
        s.overlays.rename_draft = rune::TextEdit::new("bad/name.txt");
        s.overlays.rename_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert!(matches!(rt.state.overlays.modal, Modal::RenameFile { .. }));
    let error = rt
        .state
        .overlays
        .rename_error
        .as_deref()
        .unwrap_or_default();
    assert!(error.contains("cannot contain"), "{error}");
    assert!(host.renamed_paths().is_empty());

    // Valid name calls the host and closes the modal with a success notice.
    rt.update(|s, _| {
        let focused = s.overlays.rename_draft.focused;
        s.overlays.rename_draft = rune::TextEdit::new("renamed.txt");
        s.overlays.rename_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert_eq!(
        host.renamed_paths(),
        vec![(file.clone(), dir.path().join("renamed.txt"))]
    );
    assert_eq!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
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
    assert!(matches!(rt.state.overlays.modal, Modal::RenameFile { .. }));
    rt.update(|s, _| {
        let focused = s.overlays.rename_draft.focused;
        s.overlays.rename_draft = rune::TextEdit::new("other.txt");
        s.overlays.rename_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert!(matches!(rt.state.overlays.modal, Modal::RenameFile { .. }));
    assert!(
        rt.state
            .overlays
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
    assert_eq!(
        rt.state.overlays.panel_actions,
        vec![PanelAction::RecycleFile]
    );
    assert!(PanelAction::RecycleFile.destructive());
    send(&mut rt, key(Key::Enter));
    assert!(matches!(
        rt.state.overlays.modal,
        Modal::ConfirmRecycle { .. }
    ));
    assert!(rt.find("recycle-dialog").is_some());
    assert_eq!(rt.presented_focus_key(), Some("modal-recycle"));
    assert!(host.recycled_paths().is_empty());

    // Cancel leaves the file alone.
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert!(host.recycled_paths().is_empty());

    // Reopen and confirm with Enter.
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "recycle");
    assert_eq!(
        rt.state.overlays.panel_actions,
        vec![PanelAction::RecycleFile]
    );
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.presented_focus_key(), Some("modal-recycle"));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert_eq!(host.recycled_paths(), vec![file]);
    let bin = if cfg!(target_os = "linux") {
        "Bin"
    } else {
        "Recycle Bin"
    };
    let expected_notice = format!("Moved \"trash.txt\" to the {bin}");
    assert_eq!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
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
    assert!(rt.state.files.index.loading);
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
    assert!(rt.state.search.results.is_empty());
    assert!(rt.find("empty").is_some());
    assert!(rt.find("index-status").is_some());
    rt.update(|s, _| s.finish_file_index(Vec::new(), Vec::new()));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.files.index.loading);
    assert!(rt.state.search.results.is_empty());
    rt.update(|s, _| {
        s.files.index.entries = Arc::new(fixtures::demo_files());
        s.invalidate_snapshot();
        s.recompute(true);
    });
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.search.results.is_empty());
    assert!(
        rt.state
            .search
            .results
            .iter()
            .all(|r| r.kind == RowKind::File)
    );

    // With file search disabled, the prefix explains how to turn it back on.
    let (mut rt, _host) = runtime();
    rt.update(|s, _| s.settings.file_search = false);
    paste(&mut rt, "f report");
    assert!(rt.state.search.results.is_empty());
    assert!(rt.find("empty").is_some());
}

#[test]
fn typing_f_space_enters_files_view_with_header_pill() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.settings.file_search = true;
        s.files.index.entries = Arc::new(fixtures::demo_files());
        s.show(tx);
    });
    paste(&mut rt, "f ");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.scope, Scope::Files);
    assert!(rt.find("view-breadcrumb").is_some());
    assert!(rt.state.search.results.is_empty());
    assert!(rt.find("empty").is_some());

    paste(&mut rt, "report");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.scope, Scope::Files);
    assert!(!rt.state.search.results.is_empty());
    assert!(
        rt.state
            .search
            .results
            .iter()
            .all(|r| r.kind == RowKind::File)
    );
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
    assert!(
        rt.state
            .search
            .results
            .iter()
            .all(|r| r.kind != RowKind::File)
    );
    // Pressing Space enters the prefix but waits for a follow-up query instead of
    // enumerating the whole file index immediately.
    rt.update(|s, _| s.set_query_text("f "));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("file-search-hint").is_some());
    assert!(rt.state.search.results.is_empty());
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
    assert!(rt.state.files.index.loading);
    assert!(rt.state.files.index.issues.is_empty());
    rt.update(|s, _| {
        let generation = s.files.index.generation;
        s.finish_file_index_for(generation, fixtures::demo_files(), Vec::new(), Vec::new());
    });
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.files.index.loading);
    assert_eq!(
        rt.state.files.index.entries.len(),
        fixtures::demo_files().len()
    );

    // Toggling off clears the index and drops the watcher.
    rt.update(|s, _| s.toggle_file_search());
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.settings.file_search);
    assert!(rt.state.files.index.entries.is_empty());
    assert!(!rt.state.files.index.loading);
    let last = host.last_file_scan_request().expect("disable request");
    assert!(last.roots.is_empty());
    paste(&mut rt, "f");
    assert!(rt.find("file-search-hint").is_none());

    // Toggling back on restarts indexing for the effective roots.
    rt.update(|s, _| s.toggle_file_search());
    rt.frame(1.0 / 60.0);
    assert!(rt.state.settings.file_search);
    assert!(rt.state.files.index.loading);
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
    assert!(rt.state.files.index.loading);
    assert!(rt.find("files-index-progress").is_some());
    assert!(rt.find("files-index-progress-bar").is_some());
    let generation = rt.state.files.index.generation;
    rt.update(|s, _| s.update_file_scan_progress(generation, 42, 1234));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.files.index.dirs_scanned, 42);
    assert_eq!(rt.state.files.index.files_found, 1234);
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
        let focused = s.settings_ui.library.target.focused;
        s.settings_ui.library.target = rune::TextEdit::new(custom.clone());
        s.settings_ui.library.target.focused = focused;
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
        s.files.index.entries = std::sync::Arc::new(vec![
            crate::model::FileEntry::from_path(noisy_file.clone()),
            crate::model::FileEntry::from_path(keep_file.clone()),
        ]);
        s.show(tx);
        s.set_query_text("f text");
    });
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.search.results.is_empty());
    assert_eq!(rt.state.search.results[0].title, "text.png");
    rt.update(|s, tx| {
        assert!(s.open_panel(tx));
    });
    let idx = rt
        .state
        .overlays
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
    assert!(
        !rt.state
            .files
            .index
            .entries
            .iter()
            .any(|f| f.path == noisy_file)
    );
    assert!(
        rt.state
            .files
            .index
            .entries
            .iter()
            .any(|f| f.path == keep_file)
    );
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
        s.files.index.entries = std::sync::Arc::new(vec![
            crate::model::FileEntry::from_path(noisy_file.clone()),
            crate::model::FileEntry::from_path(keep_file.clone()),
        ]);
        s.set_lib_mode(crate::app::LibAddMode::FileExclude, tx);
        let focused = s.settings_ui.library.target.focused;
        s.settings_ui.library.target = rune::TextEdit::new(noisy.to_string_lossy().into_owned());
        s.settings_ui.library.target.focused = focused;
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
    assert!(
        !rt.state
            .files
            .index
            .entries
            .iter()
            .any(|f| f.path == noisy_file)
    );
    assert!(
        rt.state
            .files
            .index
            .entries
            .iter()
            .any(|f| f.path == keep_file)
    );

    let system_file = dir.path().join("project/node_modules/pkg/index.js");
    rt.update(|s, _| {
        s.settings.file_search_include_system = true;
        s.settings.file_search_excludes.clear();
        s.files.index.entries = std::sync::Arc::new(vec![
            crate::model::FileEntry::from_path(system_file.clone()),
            crate::model::FileEntry::from_path(keep_file.clone()),
        ]);
        s.start_file_index();
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .files
            .index
            .entries
            .iter()
            .any(|f| f.path == system_file)
    );

    rt.update(|s, _| s.toggle_file_search_include_system());
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.settings.file_search_include_system);
    assert!(
        !rt.state
            .files
            .index
            .entries
            .iter()
            .any(|f| f.path == system_file)
    );
    assert!(
        rt.state
            .files
            .index
            .entries
            .iter()
            .any(|f| f.path == keep_file)
    );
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
    let generation = rt.state.files.index.generation;
    rt.update(|s, _| {
        s.finish_file_index_for(
            generation,
            vec![crate::model::FileEntry::from_path(normal_file.clone())],
            Vec::new(),
            vec![protected_dir.clone()],
        );
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.files.index.privileged_routes,
        vec![protected_dir.clone()]
    );
    assert!(
        rt.state
            .files
            .index
            .entries
            .iter()
            .any(|file| file.path == normal_file)
    );

    rt.update(|s, tx| s.open_settings_window(Some(crate::model::SettingsTab::Files), tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("files-privileged-card").is_some());
    assert!(rt.find("files-add-privileged").is_some());
    assert!(rt.find("files-privileged-status").is_some());

    rt.update(|s, _| s.start_privileged_file_scan());
    rt.frame(1.0 / 60.0);
    assert!(rt.state.files.index.privileged_loading);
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
    assert!(!rt.state.files.index.privileged_loading);
    assert!(rt.state.files.index.privileged_routes.is_empty());
    assert!(
        rt.state
            .files
            .index
            .entries
            .iter()
            .any(|file| file.path == protected_file)
    );
    assert!(
        rt.state
            .settings_ui
            .notice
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
    let generation = rt.state.files.index.generation;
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
            .index
            .entries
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
            .index
            .entries
            .iter()
            .any(|file| file.path == protected_file),
        "privileged files survive watcher updates"
    );

    // Turning file search off clears the privileged entries and skipped routes.
    rt.update(|s, _| s.toggle_file_search());
    rt.frame(1.0 / 60.0);
    assert!(rt.state.files.index.entries.is_empty());
    assert!(rt.state.files.index.privileged_routes.is_empty());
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
    let generation = rt.state.files.index.generation;
    rt.update(|s, _| {
        s.finish_file_index_for(generation, Vec::new(), Vec::new(), vec![protected.clone()]);
    });
    rt.frame(1.0 / 60.0);
    host.set_privileged_scan_error(Some("Administrator approval was cancelled"));
    rt.update(|s, _| s.start_privileged_file_scan());
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.files.index.privileged_loading);
    assert!(rt.state.settings_ui.notice.as_ref().is_some_and(|notice| {
        notice.tone == NoticeTone::Error && notice.text.contains("cancelled")
    }));

    let (mut rt, host) = runtime();
    rt.update(|s, _| s.start_privileged_file_scan());
    rt.frame(1.0 / 60.0);
    assert!(host.last_privileged_scan_request().is_none());
    assert!(
        rt.state
            .settings_ui
            .notice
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
        s.files.index.entries = Arc::new(Vec::new());
        s.start_file_index();
        assert_eq!(
            s.files.index.entries.as_ref(),
            &cached_files,
            "cache loaded before scan completes"
        );
        assert!(s.files.index.loading, "background refresh still starts");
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
        let generation = s.files.index.generation;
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
        let generation = s.files.index.generation;
        s.finish_file_index_cache_ready_for(
            generation,
            Arc::clone(&cached),
            Arc::clone(&privileged),
        );
        assert_eq!(s.files.index.entries.as_ref(), cached.as_ref());
        assert!(
            !s.files.index.loading,
            "a matching cache is ready without waiting for a full scan"
        );
        s.finish_file_index_cache_ready_for(
            generation.wrapping_sub(1),
            Arc::new(Vec::new()),
            Arc::clone(&privileged),
        );
        assert_eq!(
            s.files.index.entries.as_ref(),
            cached.as_ref(),
            "stale cache ignored"
        );

        s.refresh_file_index();
        assert!(s.files.index.loading);
        let request = host.last_file_scan_request().expect("refresh scan");
        assert!(
            !request.load_cache,
            "explicit refresh scans instead of silently reloading the cache"
        );

        let generation = s.files.index.generation;
        s.finish_file_index_computed_for(
            generation,
            Arc::clone(&final_files),
            Arc::clone(&privileged),
            Vec::new(),
            Vec::new(),
        );
        assert!(!s.files.index.loading);
        assert_eq!(s.files.index.entries.as_ref(), final_files.as_ref());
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
        s.files.index.entries = Arc::new(fixtures::demo_files());
        s.files.index.loading = false;
        s.set_query_text("f no-such-report");
        s.search.pending = true;
        s.search.pending_since =
            Some(std::time::Instant::now() - std::time::Duration::from_millis(200));
        assert!(s.poll_search_status(tx));
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.find("file-search-status").is_some(),
        "pending file search shows a visible searching indicator"
    );

    rt.update(|s, _| {
        s.search.pending = false;
        s.search.status_visible = false;
        s.search.pending_since = None;
        s.search.status_shown_at = None;
        s.search.status_hide_at = None;
        s.files.index.loading = true;
        s.files.index.dirs_scanned = 0;
        s.files.index.files_found = 0;
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.find("index-status").is_some());
    assert!(rt.find("file-search-status").is_none());

    rt.update(|s, _| {
        s.files.index.dirs_scanned = 42;
        s.files.index.files_found = 1200;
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
        s.files.index.entries = Arc::new(fixtures::demo_files());
        s.files.index.loading = false;
        s.set_query_text("f report");
    });
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.search.results.is_empty());
    let body_y = rt.find("body").unwrap().1;
    let slot_before = rt.presented("query-slot").expect("query slot laid out").0;
    assert!(rt.find("file-search-status").is_none());

    // Fast searches finish before the debounce window and never show the pill.
    rt.update(|s, tx| {
        s.search.pending = true;
        s.search.pending_since = Some(std::time::Instant::now());
        assert!(!s.poll_search_status(tx));
        s.search.pending = false;
        assert!(!s.poll_search_status(tx));
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.find("file-search-status").is_none());

    // Slow searches show the pill after the delay.
    rt.update(|s, tx| {
        s.search.pending = true;
        s.search.pending_since =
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
        s.search.pending = false;
        assert!(!s.poll_search_status(tx));
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.find("file-search-status").is_some());
    rt.update(|s, tx| {
        s.search.status_shown_at =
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
    assert!(rt.state.files.index.loading);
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
        s.files.index.entries = Arc::new(fixtures::demo_files());
        s.set_query_text("f report");
    });
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.search.results.is_empty());
    assert!(
        rt.state
            .search
            .results
            .iter()
            .all(|row| row.kind == RowKind::File)
    );
    assert_eq!(rt.state.search.scope, Scope::All);
    assert!(rt.find("scope-files").is_none());

    rt.update(|s, _| s.set_query_text("f "));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.search.results.is_empty());
    rt.update(|s, _| s.set_query_text("file report"));
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .search
            .results
            .iter()
            .all(|row| row.kind != RowKind::File)
    );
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
        s.files.index.entries = Arc::new(Vec::new());
        s.start_file_index();
        let generation = s.files.index.generation;
        s.finish_file_index_for(generation, Vec::new(), Vec::new(), Vec::new());
    });
    rt.frame(1.0 / 60.0);

    let file = root.join("live-report.txt");
    std::fs::write(&file, "hello").unwrap();
    rt.update(|s, _| s.on_file_paths_changed(vec![file.clone()]));
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .files
            .index
            .entries
            .iter()
            .any(|entry| entry.path == file)
    );
    paste(&mut rt, "f live-report");
    assert_eq!(rt.state.search.results.len(), 1);
    assert_eq!(rt.state.search.results[0].title, "live-report.txt");

    std::fs::remove_file(&file).unwrap();
    rt.update(|s, _| s.on_file_paths_changed(vec![file.clone()]));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.files.index.entries.is_empty());
    assert!(rt.state.search.results.is_empty());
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
