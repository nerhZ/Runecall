use super::*;

#[test]
fn saving_library_entries_preserves_existing_hotkeys() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("commands.toml");
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.paths.commands = Some(path.clone());
        s.catalog
            .data
            .commands
            .retain(|c| c.id != "cmd:deploy" && c.id != "cmd:search");
        s.catalog.data.commands.push(CommandEntry {
            id: "cmd:deploy".into(),
            name: "Deploy".into(),
            subtitle: "Old".into(),
            keywords: vec!["deploy".into()],
            target: LaunchTarget::Url("https://example.com".into()),
            quicklink: None,
            hotkey: "ctrl+alt+d".into(),
        });
        s.catalog.data.commands.push(CommandEntry {
            id: "cmd:search".into(),
            name: "Search".into(),
            subtitle: "Old".into(),
            keywords: vec!["search".into()],
            target: LaunchTarget::Url("https://example.com".into()),
            quicklink: None,
            hotkey: "ctrl+alt+f".into(),
        });
        s.catalog
            .data
            .snippets
            .retain(|sn| sn.id != "snippet:signoff");
        s.catalog.data.snippets.push(crate::model::SnippetEntry {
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
        s.settings_ui.library.mode = crate::app::LibAddMode::Command;
        s.settings_ui.library.name = rune::TextEdit::new("Deploy");
        s.settings_ui.library.target = rune::TextEdit::new("https://example.org");
        s.settings_ui.library.extra = rune::TextEdit::new("New subtitle");
        s.submit_library_form(tx);
        let command = s
            .catalog
            .data
            .commands
            .iter()
            .find(|c| c.id == "cmd:deploy")
            .unwrap();
        assert_eq!(command.subtitle, "New subtitle");
        assert_eq!(command.hotkey, "ctrl+alt+d");

        s.settings_ui.library.mode = crate::app::LibAddMode::Quicklink;
        s.settings_ui.library.name = rune::TextEdit::new("Search");
        s.settings_ui.library.target = rune::TextEdit::new("https://example.org/?q={query}");
        s.settings_ui.library.extra = rune::TextEdit::new("sr {query}");
        s.submit_library_form(tx);
        let command = s
            .catalog
            .data
            .commands
            .iter()
            .find(|c| c.id == "cmd:search")
            .unwrap();
        assert!(command.quicklink.is_some());
        assert_eq!(command.hotkey, "ctrl+alt+f");

        s.settings_ui.library.mode = crate::app::LibAddMode::Snippet;
        s.settings_ui.library.name = rune::TextEdit::new("Signoff");
        s.settings_ui.library.target = rune::TextEdit::new("New text{cursor}");
        s.settings_ui.library.extra = rune::TextEdit::new("sig");
        s.submit_library_form(tx);
        let snippet = s
            .catalog
            .data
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
            .store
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
    assert_eq!(rt.state.search.results[0].id, "clip-img");
    rt.update(|s, tx| {
        assert!(s.open_panel(tx));
    });
    rt.frame(1.0 / 60.0);
    let save = rt
        .state
        .overlays
        .panel_actions
        .iter()
        .position(|action| *action == PanelAction::SaveImage)
        .expect("Save Image action");
    rt.update(|s, tx| s.activate_panel_index(save, tx));
    rt.frame(1.0 / 60.0);
    assert!(matches!(rt.state.overlays.modal, Modal::SaveImage { .. }));
    assert!(rt.find("save-input").is_some());
    assert!(rt.state.overlays.save_draft.text.ends_with(".png"));

    // Existing destinations, missing parents, and empty paths are rejected inline.
    rt.update(|s, _| s.overlays.save_draft = rune::TextEdit::new(existing.display().to_string()));
    rt.update(|s, tx| s.confirm_save_image(tx));
    assert!(
        rt.state
            .overlays
            .save_error
            .as_deref()
            .unwrap()
            .contains("already exists")
    );
    assert!(matches!(rt.state.overlays.modal, Modal::SaveImage { .. }));
    rt.update(|s, _| {
        s.overlays.save_draft = rune::TextEdit::new(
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
            .overlays
            .save_error
            .as_deref()
            .unwrap()
            .contains("does not exist")
    );
    rt.update(|s, _| s.overlays.save_draft = rune::TextEdit::new("   "));
    rt.update(|s, tx| s.confirm_save_image(tx));
    assert!(
        rt.state
            .overlays
            .save_error
            .as_deref()
            .unwrap()
            .contains("destination file path")
    );

    let dest = dir.path().join("shot.png");
    rt.update(|s, _| s.overlays.save_draft = rune::TextEdit::new(dest.display().to_string()));
    rt.update(|s, tx| s.confirm_save_image(tx));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert!(rt.state.overlays.save_error.is_none());
    assert_eq!(
        host.saved_clipboard_images(),
        vec![(images.join("img-test.png"), dest)]
    );
    assert!(
        rt.state
            .overlays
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
        s.clipboard.store.replace_all(vec![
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
            .overlays
            .panel_actions
            .iter()
            .position(|action| *action == PanelAction::PasteStackToggle)
            .expect("paste stack toggle");
        rt.update(|s, tx| s.activate_panel_index(index, tx));
        rt.frame(1.0 / 60.0);
    };

    assert_eq!(rt.state.search.results[0].id, "clip-a");
    toggle(&mut rt);
    assert_eq!(rt.state.local.paste_stack, vec!["first clip"]);
    assert!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .unwrap()
            .text
            .contains("Added to paste stack (1)")
    );

    // Same clip shows the remove label and removes it.
    rt.update(|s, _| {
        s.search.selected = s
            .search
            .results
            .iter()
            .position(|row| row.id == "clip-a")
            .unwrap();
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
            .overlays
            .notice
            .as_ref()
            .unwrap()
            .text
            .contains("Removed from paste stack")
    );

    // Re-add the first clip, then add the second clip.
    rt.update(|s, _| {
        s.search.selected = s
            .search
            .results
            .iter()
            .position(|row| row.id == "clip-a")
            .unwrap();
    });
    rt.frame(1.0 / 60.0);
    toggle(&mut rt);
    assert_eq!(rt.state.local.paste_stack, vec!["first clip"]);
    rt.update(|s, _| {
        s.search.selected = s
            .search
            .results
            .iter()
            .position(|row| row.id == "clip-b")
            .unwrap();
    });
    rt.frame(1.0 / 60.0);
    toggle(&mut rt);
    assert_eq!(
        rt.state.local.paste_stack,
        vec!["first clip", "second clip"]
    );

    // Clipboard scope now leads with the stack row.
    assert_eq!(rt.state.search.results[0].id, "paste-stack-next");
    assert_eq!(rt.state.search.results[0].title, "Paste Stack · 2 left");
    rt.update(|s, _| s.search.selected = 0);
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
    assert_eq!(rt.state.search.results[0].title, "Paste Stack · 1 left");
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
        .search
        .results
        .iter()
        .position(|row| row.id == "builtin:paste-stack-next")
        .expect("paste stack builtin row");
    rt.update(|s, _| s.search.selected = builtin);
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.visible);
    assert!(
        rt.state
            .overlays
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
            .search
            .results
            .iter()
            .position(|row| row.title == title)
            .unwrap_or_else(|| panic!("row {title} not found"));
        rt.update(|s, _| s.search.selected = index);
        rt.frame(1.0 / 60.0);
        rt.update(|s, tx| {
            assert!(s.open_panel(tx));
        });
        rt.frame(1.0 / 60.0);
    };
    let activate = |rt: &mut Runtime<AppState>, action: PanelAction| {
        let index = rt
            .state
            .overlays
            .panel_actions
            .iter()
            .position(|candidate| *candidate == action)
            .unwrap_or_else(|| {
                panic!(
                    "missing {action:?} in {:?}",
                    rt.state.overlays.panel_actions
                )
            });
        rt.update(|s, tx| s.activate_panel_index(index, tx));
        rt.frame(1.0 / 60.0);
    };

    // Copy File Contents copies UTF-8 text and rejects binary files.
    open_panel_on(&mut rt, "a.txt");
    assert!(
        rt.state
            .overlays
            .panel_actions
            .contains(&PanelAction::DuplicateFile)
    );
    assert!(
        rt.state
            .overlays
            .panel_actions
            .contains(&PanelAction::CompressZip)
    );
    activate(&mut rt, PanelAction::CopyFileContents);
    assert_eq!(host.copied(), vec!["hello file".to_owned()]);
    assert_eq!(host.huds().last().unwrap().0, "Copied file contents");
    assert!(!rt.state.visible);

    open_panel_on(&mut rt, "binary.bin");
    activate(&mut rt, PanelAction::CopyFileContents);
    assert!(rt.state.visible);
    assert!(
        rt.state
            .overlays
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
            .overlays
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
            .overlays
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
