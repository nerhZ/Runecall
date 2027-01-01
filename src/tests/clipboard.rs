use super::*;

// ---- Clipboard & snippets --------------------------------------------------------------------

#[test]
fn clipboard_enter_pastes_and_ctrl_enter_copies_only() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "cb ");
    assert_eq!(rt.state.search.scope, Scope::Clipboard);
    assert_eq!(rt.state.search.results[0].id, "clip-demo-1");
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
    assert!(rt.state.clipboard.store.read().entries[0].id == "clip-demo-1");

    // Ctrl+Enter copies only, never pastes.
    let (mut rt, host) = runtime();
    paste(&mut rt, "cb ");
    send(&mut rt, key(Key::Down));
    let text = match &rt.state.search.results[1].action {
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
    let second_id = rt.state.search.results[1].id.clone();
    let before = rt.state.clipboard.store.len();
    send(&mut rt, with_mods(Key::Delete, ctrl()));
    assert_eq!(rt.state.clipboard.store.len(), before - 1);
    assert!(
        rt.state
            .clipboard
            .store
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
        rt.state.overlays.notice.as_ref().map(|n| n.tone),
        Some(NoticeTone::Success)
    );

    // Clear asks first; Cancel keeps everything.
    rt.update(|s, tx| s.open_clear_modal(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.overlays.modal, Modal::ClearClipboard);
    assert_eq!(rt.presented_focus_key(), Some("modal-clear"));
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert!(!rt.state.clipboard.store.is_empty());

    rt.update(|s, tx| s.open_clear_modal(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("modal-clear"));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.clipboard.store.len(), 0);
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert!(rt.state.visible);
    assert!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .unwrap()
            .text
            .contains("Cleared")
    );
}

#[test]
fn clipboard_split_preview_renders_text_color_and_image_entries() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "cb ");
    // Multi-line text.
    rt.update(|s, _| s.search.selected = 1);
    rt.frame(1.0 / 60.0);
    assert!(rt.find("clip-preview").is_some());
    assert!(rt.find("clip-preview-body").is_some());
    assert_eq!(rt.state.selected_row().unwrap().id, "clip-demo-2");
    // Colour swatch.
    let color_index = rt
        .state
        .search
        .results
        .iter()
        .position(|r| r.id == "clip-demo-4")
        .unwrap();
    rt.update(|s, _| s.search.selected = color_index);
    rt.frame(1.0 / 60.0);
    assert!(rt.find("clip-color-swatch").is_some());
    let clip = rt.state.clipboard.store.read().entries.clone();
    let color = clip.iter().find(|c| c.id == "clip-demo-4").unwrap();
    assert_eq!(color.kind, ClipKind::Color);
    // Image preview uses cached pixels.
    let image_index = rt
        .state
        .search
        .results
        .iter()
        .position(|r| r.id == "clip-demo-image")
        .unwrap();
    rt.update(|s, _| {
        s.search.selected = image_index;
        s.clipboard.preview = Some((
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
        s.clipboard.store.replace_all(vec![ClipEntry::from_image(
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
    assert!(rt.state.clipboard.thumbs.contains_key("clip-new-image"));
    assert_eq!(
        rt.state
            .clipboard
            .preview
            .as_ref()
            .map(|(id, _)| id.as_str()),
        Some("clip-new-image")
    );
    // Hiding releases both asset caches and invalidates in-flight completions.
    rt.update(|s, tx| s.hide(tx));
    assert!(rt.state.clipboard.thumbs.is_empty());
    assert!(rt.state.clipboard.preview.is_none());
    rt.update(|s, _| {
        s.finish_clip_image(
            generation,
            "clip-new-image",
            ClipImageKind::Preview,
            Some(rune::Pixels::from_rgba(1, 1, vec![0, 255, 0, 255])),
        );
    });
    assert!(rt.state.clipboard.preview.is_none());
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
        s.clipboard.store.replace_all(vec![ClipEntry::from_image(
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
    assert!(
        rt.state.catalog.icons.len() <= 192,
        "icon pixel cache is bounded"
    );
    rt.update(|s, tx| s.hide(tx));
    assert!(
        rt.state.catalog.icons.is_empty(),
        "hiding clears decoded icons"
    );
    assert!(rt.state.clipboard.thumbs.is_empty());
    assert!(rt.state.clipboard.preview.is_none());
}

#[test]
fn poll_app_registers_both_hotkeys_independently_with_raw_chords() {
    use crate::model::HotkeyTarget;
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.hotkeys.ready = false;
        s.hotkeys.attempts = 0;
        s.startup_warning = None;
        s.settings.hotkey = "alt+space".into();
        s.hotkeys.label = "Alt+Space".into();
        s.settings.clipboard_hotkey = "ctrl+alt+j".into();
    });
    rt.update(|s, tx| {
        let _ = crate::app::poll_app(s, 0.0, tx);
        assert!(s.hotkeys.ready);
    });
    let updates = host.hotkey_updates();
    assert!(updates.contains(&(HotkeyTarget::Main, "alt+space".into())));
    assert!(updates.contains(&(HotkeyTarget::Clipboard, "ctrl+alt+j".into())));

    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.hotkeys.ready = false;
        s.hotkeys.attempts = 0;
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
        s.hotkeys.ready = false;
        s.hotkeys.attempts = 0;
        s.startup_warning = None;
        s.settings.hotkey = "alt+space".into();
        s.settings.clipboard_hotkey = "ctrl+alt+j".into();
    });
    rt.update(|s, tx| {
        let _ = crate::app::poll_app(s, 0.0, tx);
        assert!(s.hotkeys.ready, "a conflict must not retry forever");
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
        s.hotkeys.ready = false;
        s.hotkeys.attempts = 0;
        s.startup_warning = None;
        s.settings.hotkey = "alt+space".into();
        s.settings.clipboard_hotkey = "ctrl+alt+j".into();
    });
    rt.update(|s, tx| {
        let _ = crate::app::poll_app(s, 0.0, tx);
        assert!(s.hotkeys.ready);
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
        s.hotkeys.ready = false;
        s.hotkeys.attempts = 0;
        s.startup_warning = None;
        s.settings.hotkey = "alt+space".into();
        s.settings.clipboard_hotkey = "ctrl+alt+j".into();
    });
    rt.update(|s, tx| {
        let _ = crate::app::poll_app(s, 0.0, tx);
        assert!(!s.hotkeys.ready, "NotRunning keeps the retry loop alive");
        assert_eq!(s.hotkeys.attempts, 1);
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
        assert!(s.hotkeys.ready);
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
        s.hotkeys.ready = false;
        s.hotkeys.attempts = u16::MAX; // retry budget already exhausted
        s.startup_warning = None;
        s.settings.hotkey = "alt+space".into();
        s.settings.clipboard_hotkey = "ctrl+alt+j".into();
    });
    rt.update(|s, tx| {
        let _ = crate::app::poll_app(s, 0.0, tx);
        assert!(s.hotkeys.ready, "exhausted retries stop retrying");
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
        s.hotkeys.ready = false;
        s.hotkeys.attempts = 0;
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
        s.hotkeys.ready = false;
        s.hotkeys.attempts = 0;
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
        s.hotkeys.ready = false;
        s.hotkeys.attempts = 0;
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
    assert!(rt.state.settings_ui.window_open);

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
    let notice = rt.state.settings_ui.notice.clone().unwrap_or_else(|| {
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
        rt.state.hotkeys.recording,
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
    assert_eq!(rt.state.hotkeys.recording, None);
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
    assert!(rt.state.settings_ui.window_open);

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

    let notice = rt.state.settings_ui.notice.clone().unwrap_or_else(|| {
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
        rt.state.hotkeys.recording,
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
    assert_eq!(rt.state.hotkeys.recording, None);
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
        rt.state.hotkeys.issues.iter().any(|issue| {
            issue.contains("app:visual-studio-code")
                && issue.contains("Ctrl+Alt+V is already registered by another app")
        }),
        "distinct conflict issue for the failing entry, got: {:?}",
        rt.state.hotkeys.issues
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
        if let Some(index) = s
            .search
            .results
            .iter()
            .position(|row| row.id == "clip-demo-image")
        {
            s.search.selected = index;
        }
        s.refresh_panel_actions();
    });
    rt.update(|s, tx| s.open_subview(SubView::HiddenPinned, tx));
    assert!(rt.state.clipboard.preview.is_none());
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
        rt.state
            .clipboard
            .preview
            .as_ref()
            .map(|(id, _)| id.as_str()),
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
        s.clipboard.store.replace_all(vec![
            crate::model::ClipEntry::from_files("clip-files".into(), files.clone(), s.now),
            crate::model::ClipEntry::from_text("clip-text".into(), "ordinary text".into(), s.now),
        ]);
        s.set_scope(Scope::Clipboard, tx);
        s.set_query_text("");
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results.len(), 2);
    let files_row = rt
        .state
        .search
        .results
        .iter()
        .find(|row| row.id == "clip-files")
        .unwrap();
    assert_eq!(files_row.title, "one.txt +1 more");
    assert!(files_row.subtitle.contains("2 files"));
    rt.update(|s, tx| s.set_clip_filter(crate::model::ClipFilter::Files, tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results.len(), 1);
    assert_eq!(rt.state.search.results[0].id, "clip-files");
    assert!(rt.find("clip-files-preview").is_some());

    // Action panel offers Copy Files.
    rt.update(|s, tx| {
        assert!(s.open_panel(tx));
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .overlays
            .panel_actions
            .contains(&PanelAction::CopyOnly)
    );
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
            .store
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
            .store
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
            .overlays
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
    let entry = rt.state.clipboard.store.read().entries[0].clone();
    assert_eq!(entry.ocr_text.as_deref(), Some("Quarterly roadmap"));
    assert_eq!(entry.ocr_version, crate::model::OCR_PIPELINE_VERSION);
    assert!(
        rt.state
            .overlays
            .panel_actions
            .contains(&crate::model::PanelAction::CopyOcrText)
    );
    assert!(
        host.clipboard_commands()
            .contains(&crate::platform::ClipboardCommand::Persist)
    );
    assert!(rt.find("clip-ocr-text").is_some());

    paste(&mut rt, "roadmap");
    assert_eq!(rt.state.search.results.len(), 1);
    assert_eq!(rt.state.search.results[0].id, "clip-ocr");

    // Turning OCR off clears stored text and search matches; turning it on re-requests OCR.
    rt.update(|s, _| s.toggle_ocr_images());
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.settings.ocr_images);
    assert!(
        rt.state.clipboard.store.read().entries[0]
            .ocr_text
            .is_none()
    );
    assert!(rt.state.search.results.is_empty());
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
        s.clipboard.store.replace_all(vec![old, current]);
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
    let entries = rt.state.clipboard.store.read().entries.clone();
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
        s.clipboard.store.replace_all(vec![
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
        .overlays
        .panel_actions
        .iter()
        .position(|action| *action == crate::model::PanelAction::CopyImage)
        .expect("Copy Image action");
    let copy_text = rt
        .state
        .overlays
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
    assert!(!rt.state.overlays.panel_open);

    // The shortcut works from query focus and from Action Panel focus.
    for panel_focused in [false, true] {
        let (mut rt, host) = runtime();
        rt.update(|s, tx| {
            s.paths.clipboard_images = Some(std::path::PathBuf::from(r"C:\data\clipboard-images"));
            s.clipboard.store.replace_all(vec![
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
            s.clipboard.store.replace_all(vec![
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
            s.overlays.panel_filter = rune::TextEdit::new(filter);
            s.on_panel_filter_changed(tx);
        });
        assert!(
            rt.state
                .overlays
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
            s.clipboard.store.replace_all(vec![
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
                .overlays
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
    assert_eq!(rt.state.search.results.len(), 1);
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
    assert!(rt.state.files.preview.current.is_none());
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
    assert!(rt.state.files.preview.current.is_some());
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
        .search
        .results
        .iter()
        .position(|row| row.title == "folder")
        .expect("folder row");
    rt.update(|s, _| {
        s.search.selected = folder_index;
        s.refresh_overlays();
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .overlays
            .panel_actions
            .contains(&PanelAction::MoveFile)
    );
    assert_eq!(rt.state.panel_label(PanelAction::MoveFile), "Move Folder…");
    rt.update(|s, tx| {
        assert!(s.open_panel(tx));
    });
    rt.frame(1.0 / 60.0);
    paste(&mut rt, "move folder");
    assert_eq!(rt.state.overlays.panel_actions, vec![PanelAction::MoveFile]);
    send(&mut rt, key(Key::Enter));
    assert!(matches!(rt.state.overlays.modal, Modal::MoveFile { .. }));
    assert!(rt.find("move-dialog").is_some());
    assert_eq!(rt.presented_focus_key(), Some("move-input"));

    // Missing destination stays inline.
    rt.update(|s, _| {
        let focused = s.overlays.move_draft.focused;
        s.overlays.move_draft =
            rune::TextEdit::new(dir.path().join("missing").display().to_string());
        s.overlays.move_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert!(
        rt.state
            .overlays
            .move_error
            .as_deref()
            .unwrap_or_default()
            .contains("does not exist")
    );

    // Moving a folder into itself is rejected.
    rt.update(|s, _| {
        let focused = s.overlays.move_draft.focused;
        s.overlays.move_draft = rune::TextEdit::new(crate::path_browse::dir_query(&folder));
        s.overlays.move_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert!(
        rt.state
            .overlays
            .move_error
            .as_deref()
            .unwrap_or_default()
            .contains("into itself")
    );

    // Valid destination calls the host and closes the modal.
    rt.update(|s, _| {
        let focused = s.overlays.move_draft.focused;
        s.overlays.move_draft = rune::TextEdit::new(dest.display().to_string());
        s.overlays.move_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert_eq!(
        host.moved_paths(),
        vec![(folder.clone(), dest.join("folder"))]
    );
    assert!(
        rt.state
            .overlays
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
        .search
        .results
        .iter()
        .position(|row| row.title == "note.txt")
        .expect("file row");
    rt.update(|s, _| {
        s.search.selected = file_index;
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
    assert!(matches!(rt.state.overlays.modal, Modal::MoveFile { .. }));
    rt.update(|s, _| {
        let focused = s.overlays.move_draft.focused;
        s.overlays.move_draft = rune::TextEdit::new(dest.display().to_string());
        s.overlays.move_draft.focused = focused;
    });
    send(&mut rt, key(Key::Enter));
    assert!(
        rt.state
            .overlays
            .move_error
            .as_deref()
            .unwrap_or_default()
            .contains("already exists")
    );
    assert!(host.moved_paths().is_empty());
    assert!(rt.state.overlays.modal != Modal::None);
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
        s.catalog.data.snippets.push(crate::model::SnippetEntry {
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
    assert_eq!(rt.state.search.results[0].kind, RowKind::Snippet);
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
        s.catalog.data.snippets.push(snippet);
        s.invalidate_snapshot();
        s.set_query_text(";intro");
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].kind, RowKind::Snippet);
    assert!(rt.find("quicklink-args").is_some());
    assert_eq!(rt.state.invocation_context().unwrap().active, Some(0));

    send(&mut rt, key(Key::Enter));
    assert!(host.pasted().is_empty());
    assert_eq!(rt.state.search.query.text, ";intro ");
    assert_eq!(rt.state.invocation_context().unwrap().active, Some(0));

    paste(&mut rt, "Alex");
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.state.search.query.text, ";intro Alex ");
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
        s.catalog.data.snippets.push(snippet);
        s.invalidate_snapshot();
        s.set_query_text("formal intro");
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].kind, RowKind::Snippet);
    send(&mut rt, key(Key::Enter));
    assert!(host.pasted().is_empty());
    assert_eq!(rt.state.search.query.text, ";intro ");
    assert_eq!(rt.state.invocation_context().unwrap().active, Some(0));

    // Ctrl+Enter copy-only also routes into the argument flow while arguments are missing.
    rt.update(|s, _| s.set_query_text("formal intro"));
    rt.frame(1.0 / 60.0);
    send(&mut rt, with_mods(Key::Enter, ctrl()));
    assert!(host.copied().is_empty());
    assert_eq!(rt.state.search.query.text, ";intro ");

    // A keyword-only snippet must not claim arbitrary trailing text.
    rt.update(|s, _| {
        s.catalog.data.snippets.push(crate::model::SnippetEntry {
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
            .search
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
        s.catalog.data.commands.push(CommandEntry {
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
    assert_eq!(rt.state.search.results[0].title, "Morning setup");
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
    assert_eq!(rt.state.timers.data.timers.len(), 1);
    assert_eq!(rt.state.timers.data.timers[0].label, "tea");
    assert_eq!(rt.state.timers.data.timers[0].remaining_secs, 900);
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
        s.catalog.data.commands.push(CommandEntry {
            id: "cmd:stopflow".into(),
            name: "Stop flow".into(),
            subtitle: String::new(),
            keywords: vec!["stopflow".into()],
            target: LaunchTarget::Workflow(stop),
            quicklink: None,
            hotkey: String::new(),
        });
        s.catalog.data.commands.push(CommandEntry {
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
    let notice = rt.state.overlays.notice.as_ref().expect("failure notice");
    assert!(notice.text.contains("stopped at step 1"), "{}", notice.text);
    assert!(notice.text.contains("boom"), "{}", notice.text);
    assert!(rt.state.timers.data.timers.is_empty());

    rt.update(|s, _| s.set_query_text("contflow"));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.visible);
    let notice = rt.state.overlays.notice.as_ref().expect("failure summary");
    assert!(
        notice.text.contains("finished with errors"),
        "{}",
        notice.text
    );
    assert!(notice.text.contains("boom"), "{}", notice.text);
    assert_eq!(rt.state.timers.data.timers.len(), 1);
    assert_eq!(rt.state.timers.data.timers[0].label, "started");
}

#[test]
fn web_fallback_searches_duckduckgo_and_run_fallback_is_opt_in() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "zzzqqq nonexistent thing");
    let index = rt
        .state
        .search
        .results
        .iter()
        .position(|r| matches!(r.action, crate::model::Action::SearchWeb { .. }))
        .expect("weak query offers a web fallback");
    assert!(
        rt.state
            .search
            .results
            .iter()
            .all(|r| !matches!(r.action, crate::model::Action::RunCommand { .. })),
        "run command fallback is off by default"
    );
    rt.update(|s, _| s.search.selected = index);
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
    assert_eq!(rt.state.search.results[0].id, "eval-predict:time ");
    assert!(rt.state.search.results[0].almost);
    assert_eq!(
        rt.state.search.results[0].section,
        crate::model::Section::Top
    );
    assert!(
        rt.find("almost-badge-0").is_some(),
        "near command row should render its ALMOST badge"
    );
    let fallback_index = rt
        .state
        .search
        .results
        .iter()
        .position(|r| matches!(r.action, crate::model::Action::SearchWeb { .. }))
        .expect("web fallback should stay visible below the near command");
    assert!(fallback_index > 0);

    // Enter accepts the near command and lets the user finish typing its argument.
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.search.query.text, "time in ");
    paste(&mut rt, "tokyo");
    assert_eq!(rt.state.search.query.text, "time in tokyo");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Calculator);
    assert!(!rt.state.search.results[0].almost);

    // Typing an argument directly keeps the hint visible until the evaluator recognizes it.
    let (mut rt, _host) = runtime();
    paste(&mut rt, "time in");
    paste(&mut rt, " mi");
    assert_eq!(rt.state.search.query.text, "time in mi");
    assert_eq!(rt.state.search.results[0].id, "eval-predict:time ");
    assert!(rt.state.search.results[0].almost);
    assert!(matches!(
        &rt.state.search.results[0].action,
        crate::model::Action::CompleteQuery { query } if query == "time in mi"
    ));
    assert!(
        rt.state
            .search
            .results
            .iter()
            .any(|r| matches!(r.action, crate::model::Action::SearchWeb { .. }))
    );
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.search.query.text, "time in mi");
    assert_eq!(rt.state.search.results[0].id, "eval-predict:time ");
    paste(&mut rt, "nnesota");
    assert_eq!(rt.state.search.query.text, "time in minnesota");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Calculator);
    assert!(!rt.state.search.results[0].almost);

    // Typo hints use the same ALMOST path; the web fallback still works with Down + Enter.
    let (mut rt, host) = runtime();
    paste(&mut rt, "tiem in");
    assert_eq!(rt.state.search.results[0].id, "eval-predict:time ");
    assert!(rt.state.search.results[0].almost);
    let fallback_index = rt
        .state
        .search
        .results
        .iter()
        .position(|r| matches!(r.action, crate::model::Action::SearchWeb { .. }))
        .unwrap();
    rt.update(|s, _| s.search.selected = fallback_index);
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    match &host.launches()[0] {
        LaunchTarget::Url(url) => assert!(url.starts_with("https://duckduckgo.com/?q=")),
        other => panic!("unexpected launch target {other:?}"),
    }

    // Incomplete live/dev forms show their ALMOST hints instead of starting bad lookups/errors.
    let (mut rt, _host) = runtime();
    paste(&mut rt, "weather in");
    assert!(rt.state.eval.live.is_none());
    assert_eq!(rt.state.search.results[0].id, "eval-predict:weather ");
    assert!(rt.state.search.results[0].almost);
    assert!(
        rt.state
            .search
            .results
            .iter()
            .any(|r| matches!(r.action, crate::model::Action::SearchWeb { .. }))
    );
    let (mut rt, _host) = runtime();
    paste(&mut rt, "json minify");
    assert_eq!(rt.state.search.results[0].id, "eval-predict:json minify ");
    assert!(rt.state.search.results[0].almost);
    assert!(
        rt.state
            .search
            .results
            .iter()
            .any(|r| matches!(r.action, crate::model::Action::SearchWeb { .. }))
    );
    let (mut rt, _host) = runtime();
    paste(&mut rt, "url encode");
    assert_eq!(rt.state.search.results[0].id, "eval-predict:url encode ");
    assert!(rt.state.search.results[0].almost);
    assert!(rt.state.search.results[0].kind != RowKind::Calculator);
    let (mut rt, _host) = runtime();
    paste(&mut rt, "url decode hello%20world");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Calculator);
    assert_eq!(rt.state.search.results[0].title, "hello world");

    // Enter on a partial-argument hint preserves trailing whitespace and the typed prefix.
    let (mut rt, _host) = runtime();
    paste(&mut rt, "time in zzz ");
    assert_eq!(rt.state.search.query.text, "time in zzz ");
    assert_eq!(rt.state.search.results[0].id, "eval-predict:time ");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.search.query.text, "time in zzz ");
    paste(&mut rt, "abc");
    assert_eq!(rt.state.search.query.text, "time in zzz abc");
}

#[test]
fn mid_command_hints_persist_and_transition_to_eval_cards() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "45 yen in");
    assert_eq!(rt.state.search.results[0].id, "eval-hint:currency");
    assert!(rt.state.search.results[0].almost);
    assert_eq!(rt.state.search.results[0].title, "45 yen in <currency>");
    assert!(rt.find("almost-badge-0").is_some());
    assert!(
        rt.state
            .search
            .results
            .iter()
            .any(|r| matches!(r.action, crate::model::Action::SearchWeb { .. }))
    );
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.search.query.text, "45 yen in ");
    paste(&mut rt, "gbp");
    assert_eq!(rt.state.search.query.text, "45 yen in gbp");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Calculator);
    assert!(!rt.state.search.results[0].almost);

    let (mut rt, _host) = runtime();
    paste(&mut rt, "45 yen in gb");
    assert_eq!(rt.state.search.results[0].id, "eval-hint:currency");
    assert!(matches!(
        &rt.state.search.results[0].action,
        crate::model::Action::CompleteQuery { query } if query == "45 yen in gb"
    ));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.search.query.text, "45 yen in gb");
    paste(&mut rt, "p");
    assert_eq!(rt.state.search.query.text, "45 yen in gbp");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Calculator);

    let (mut rt, _host) = runtime();
    paste(&mut rt, "45 yen in gb ");
    assert_eq!(rt.state.search.query.text, "45 yen in gb ");
    assert_eq!(rt.state.search.results[0].id, "eval-hint:currency");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.search.query.text, "45 yen in gb ");
    paste(&mut rt, "p");
    assert_eq!(rt.state.search.query.text, "45 yen in gb p");
    assert!(rt.state.search.results.iter().all(|r| !r.almost));

    let (mut rt, _host) = runtime();
    paste(&mut rt, "forecast for london");
    assert!(
        rt.state
            .eval
            .live
            .as_ref()
            .is_some_and(|result| result.is_loading())
    );
    assert!(matches!(
        rt.state.eval.live_intent,
        Some(crate::eval::live::LiveIntent::Weather { ref city }) if city == "london"
    ));

    let (mut rt, _host) = runtime();
    paste(&mut rt, "time  at mi");
    assert_eq!(rt.state.search.results[0].id, "eval-hint:datetime-location");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.search.query.text, "time  at mi");
    paste(&mut rt, "x");
    assert_eq!(rt.state.search.query.text, "time  at mix");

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
            rt.state.search.results[0].almost,
            "{query} should keep an ALMOST hint"
        );
        assert!(
            rt.state
                .search
                .results
                .iter()
                .any(|r| matches!(r.action, crate::model::Action::SearchWeb { .. })),
            "{query} should keep web fallback below"
        );
    }
}

#[test]
fn image_clipboard_enter_pastes_image_and_ctrl_enter_copies_image() {
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.paths.clipboard_images = Some(std::path::PathBuf::from("C:/data/clipboard-images"));
        s.search.scope = Scope::Clipboard;
        s.set_query_text("");
    });
    rt.frame(1.0 / 60.0);
    let image_index = rt
        .state
        .search
        .results
        .iter()
        .position(|r| r.id == "clip-demo-image")
        .expect("demo image clip present");
    rt.update(|s, _| s.search.selected = image_index);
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
    assert_eq!(
        rt.state.clipboard.store.read().entries[0].id,
        "clip-demo-image"
    );

    // Ctrl+Enter on an image copies the image only and never pastes.
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.paths.clipboard_images = Some(std::path::PathBuf::from("C:/data/clipboard-images"));
        s.search.scope = Scope::Clipboard;
        s.set_query_text("");
    });
    rt.frame(1.0 / 60.0);
    let image_index = rt
        .state
        .search
        .results
        .iter()
        .position(|r| r.id == "clip-demo-image")
        .unwrap();
    rt.update(|s, _| s.search.selected = image_index);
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
        s.search.scope = Scope::Clipboard;
        s.set_query_text("");
    });
    rt.frame(1.0 / 60.0);
    let image_index = rt
        .state
        .search
        .results
        .iter()
        .position(|r| r.id == "clip-demo-image")
        .unwrap();
    rt.update(|s, _| s.search.selected = image_index);
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.copied_images().len(), 1);
    assert!(host.pasted().is_empty());
    assert_eq!(host.huds()[0].0, "Copied image - couldn't paste here");
}
