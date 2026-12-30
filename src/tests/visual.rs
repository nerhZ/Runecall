use super::*;

// ---- Visual geometry & accessibility ---------------------------------------------------------

#[test]
fn ten_rows_and_two_headers_fit_above_the_footer_without_clipping() {
    // Build a list with exactly two sections and 10+ rows.
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.search.scope = Scope::Clipboard;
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
        rt.state
            .search
            .results
            .iter()
            .any(|r| r.id == "view:clipboard"),
        "dashboard exposes Tools & Views rows"
    );
    assert!(
        rt.state
            .search
            .results
            .iter()
            .any(|r| r.id == "tool:settings")
            && rt.state.search.results.iter().any(|r| r.id == "tool:guide"),
        "dashboard exposes Settings and Guide in Tools & Views"
    );
    assert!(
        rt.find("list-scrollbar-thumb").is_some(),
        "overflowing dashboard shows the scrollbar cue"
    );

    // Pin enough items to exceed the viewport; the scrollbar cue must appear.
    rt.update(|s, _| {
        for app in &s.catalog.data.apps {
            s.local.toggle_pin(&app.id);
        }
        for command in s
            .catalog
            .data
            .commands
            .iter()
            .filter(|c| c.quicklink.is_none())
        {
            s.local.toggle_pin(&command.id);
        }
        for snippet in &s.catalog.data.snippets {
            s.local.toggle_pin(&snippet.id);
        }
        for window in &s.catalog.windows {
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
        rt.state.search.query.text,
        rt.state.search.results.len(),
        rt.state.scroll.list.max(),
        rt.state.scroll.list.viewport(),
        rt.state.scroll.list.measured()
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
        rt.state.overlays.modal,
        Modal::CreateEntry {
            kind: NewEntryKind::Folder,
            ..
        }
    ));
    assert!(rt.find("create-dialog").is_some());
    assert_eq!(rt.presented_focus_key(), Some("create-input"));

    // Invalid names stay inline; the host is not called.
    rt.update(|s, _| {
        let focused = s.overlays.create_draft.focused;
        s.overlays.create_draft = rune::TextEdit::new("bad/name");
        s.overlays.create_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert!(matches!(rt.state.overlays.modal, Modal::CreateEntry { .. }));
    assert!(
        rt.state
            .overlays
            .create_error
            .as_deref()
            .unwrap_or_default()
            .contains("cannot contain")
    );
    assert!(host.created_folders().is_empty());

    // A valid folder calls the host and closes the modal.
    rt.update(|s, _| {
        let focused = s.overlays.create_draft.focused;
        s.overlays.create_draft = rune::TextEdit::new("Project");
        s.overlays.create_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert_eq!(host.created_folders(), vec![dir.path().join("Project")]);
    assert_eq!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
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
        rt.state.overlays.modal,
        Modal::CreateEntry {
            kind: NewEntryKind::File,
            ..
        }
    ));
    rt.update(|s, _| {
        let focused = s.overlays.create_draft.focused;
        s.overlays.create_draft = rune::TextEdit::new("notes.txt");
        s.overlays.create_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert_eq!(host.created_files(), vec![dir.path().join("notes.txt")]);
    assert_eq!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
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
        let focused = s.overlays.create_draft.focused;
        s.overlays.create_draft = rune::TextEdit::new("Existing");
        s.overlays.create_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert!(matches!(rt.state.overlays.modal, Modal::CreateEntry { .. }));
    assert!(
        rt.state
            .overlays
            .create_error
            .as_deref()
            .unwrap_or_default()
            .contains("already exists")
    );
    assert_eq!(host.created_folders().len(), 1);
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.modal, Modal::None);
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
    assert_eq!(rt.state.search.results[0].title, "report.txt");
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "copy file");
    assert_eq!(
        rt.state.overlays.panel_actions.first(),
        Some(&PanelAction::CopyFile)
    );
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.copied_files(), vec![vec![file.clone()]]);
    assert!(
        rt.state
            .files
            .browser
            .clipboard
            .as_ref()
            .is_some_and(|clip| !clip.cut && clip.paths == vec![file.clone()])
    );
    assert!(!rt.state.visible);

    // Reopen, navigate to dst, and paste a copy.
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    paste(&mut rt, &crate::path_browse::dir_query(&dst));
    assert!(
        rt.state
            .overlays
            .panel_actions
            .contains(&PanelAction::PasteFiles)
    );
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "paste files");
    assert_eq!(
        rt.state.overlays.panel_actions,
        vec![PanelAction::PasteFiles]
    );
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
        rt.state
            .overlays
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Pasted \"report.txt\"")
    );
    assert!(rt.state.files.browser.clipboard.is_some());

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
    assert_eq!(rt.state.overlays.panel_actions, vec![PanelAction::CutFile]);
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.visible);
    assert!(
        rt.state
            .files
            .browser
            .clipboard
            .as_ref()
            .is_some_and(|clip| clip.cut && clip.paths == vec![file.clone()])
    );
    assert!(
        rt.state
            .overlays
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
    assert!(rt.state.files.browser.clipboard.is_none());
    assert_eq!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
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
    assert_eq!(rt.state.search.results.len(), 2);
    let first_id = rt.state.search.results[0].id.clone();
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
    let row_id = rt.state.search.results[0].id.clone();
    let row_key = result_row_layout_key(&rt, &row_id);
    let (x, y) = rt.find(&row_key).expect("app row laid out");
    rt.pointer_down(x, y);
    rt.pointer_move(x + 20.0, y);
    assert!(rt.take_drag_out().is_none());
    rt.pointer_up(x + 20.0, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].title, "Visual Studio Code");
}

#[test]
fn path_browsing_multi_select_batches_copy_move_and_recycle() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["a.txt", "b.txt", "c.txt"] {
        std::fs::write(dir.path().join(name), name).unwrap();
    }
    let (mut rt, host) = runtime();
    paste(&mut rt, &crate::path_browse::dir_query(dir.path()));
    assert_eq!(rt.state.search.results.len(), 3);

    // Ctrl+Space toggles the current row; moving keeps the selection set.
    send(&mut rt, with_mods(Key::Text(" ".into()), ctrl()));
    assert_eq!(rt.state.files.browser.multi_selected.len(), 1);
    send(&mut rt, key(Key::Down));
    send(&mut rt, with_mods(Key::Text(" ".into()), ctrl()));
    assert_eq!(rt.state.files.browser.multi_selected.len(), 2);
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
    assert!(
        !rt.state
            .overlays
            .panel_actions
            .contains(&PanelAction::RenameFile)
    );

    send(&mut rt, key(Key::Right));
    paste(&mut rt, "copy 2 items");
    assert_eq!(
        rt.state.overlays.panel_actions.first(),
        Some(&PanelAction::CopyFile)
    );
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.copied_files().len(), 1);
    assert_eq!(host.copied_files()[0].len(), 2);
    assert!(rt.state.files.browser.multi_selected.is_empty());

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
    assert_eq!(rt.state.overlays.panel_actions, vec![PanelAction::MoveFile]);
    send(&mut rt, key(Key::Enter));
    assert!(matches!(rt.state.overlays.modal, Modal::MoveFile { .. }));
    rt.update(|s, _| {
        let focused = s.overlays.move_draft.focused;
        s.overlays.move_draft = rune::TextEdit::new(dest.display().to_string());
        s.overlays.move_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert_eq!(host.moved_paths().len(), 2);
    assert!(
        rt.state
            .overlays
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
    assert_eq!(
        rt.state.overlays.panel_actions,
        vec![PanelAction::RecycleFile]
    );
    send(&mut rt, key(Key::Enter));
    assert!(matches!(
        rt.state.overlays.modal,
        Modal::ConfirmRecycle { .. }
    ));
    tap_key(&mut rt, "modal-recycle");
    assert_eq!(host.recycled_paths().len(), 2);
    let expected_notice = format!("Moved 2 items to the {bin}");
    assert_eq!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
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
    assert_eq!(rt.state.search.results[0].title, "a");

    send(&mut rt, key(Key::Enter));
    assert_eq!(
        rt.state.search.query.text,
        crate::path_browse::dir_query(&a)
    );
    assert!(
        rt.state
            .overlays
            .panel_actions
            .contains(&PanelAction::PathBack)
    );
    assert!(
        !rt.state
            .overlays
            .panel_actions
            .contains(&PanelAction::PathForward)
    );

    send(&mut rt, key(Key::Enter));
    assert_eq!(
        rt.state.search.query.text,
        crate::path_browse::dir_query(&b)
    );
    assert_eq!(rt.state.search.results[0].title, "deep.txt");

    // Back goes to a/, forward returns to b/.
    send(&mut rt, with_mods(Key::Left, Mods::ALT));
    assert_eq!(
        rt.state.search.query.text,
        crate::path_browse::dir_query(&a)
    );
    assert!(
        rt.state
            .overlays
            .panel_actions
            .contains(&PanelAction::PathForward)
    );
    send(&mut rt, with_mods(Key::Right, Mods::ALT));
    assert_eq!(
        rt.state.search.query.text,
        crate::path_browse::dir_query(&b)
    );

    // Alt+Up also participates in history and supports walking back again.
    send(&mut rt, with_mods(Key::Up, Mods::ALT));
    assert_eq!(
        rt.state.search.query.text,
        crate::path_browse::dir_query(&a)
    );
    send(&mut rt, with_mods(Key::Left, Mods::ALT));
    assert_eq!(
        rt.state.search.query.text,
        crate::path_browse::dir_query(&b)
    );

    // Panel Back/Forward actions mirror the keyboard shortcuts.
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "back");
    assert_eq!(rt.state.overlays.panel_actions, vec![PanelAction::PathBack]);
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        rt.state.search.query.text,
        crate::path_browse::dir_query(&a)
    );
    assert!(
        rt.state
            .overlays
            .panel_actions
            .contains(&PanelAction::PathForward)
    );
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
    assert_eq!(rt.state.search.query.text, "");
    assert_eq!(rt.state.search.scope, Scope::All);
    assert_eq!(rt.state.search.selected, 0);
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
    assert_eq!(rt.state.catalog.window_count, 1);
    rt.update(|s, _| s.search.scope = Scope::Windows);
    rt.state.recompute(true);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].title, "Live Window - Editor");
    assert_eq!(rt.state.clipboard.count, 7);
}
