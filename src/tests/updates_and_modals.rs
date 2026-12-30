use super::*;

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
    assert_eq!(rt.state.overlays.modal, Modal::PatchNotes);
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
        rt.state.scroll.patch_notes.max() > 0.0,
        "patch notes content should be scrollable"
    );
    send(&mut rt, key(Key::Down));
    send(&mut rt, key(Key::Down));
    settle(&mut rt);
    assert!(
        (rt.state.scroll.patch_notes.offset() - 144.0).abs() < 2.0,
        "two rapid Down presses should accumulate two 72 pt steps, got {}",
        rt.state.scroll.patch_notes.offset()
    );
    send(&mut rt, key(Key::Up));
    send(&mut rt, key(Key::Up));
    settle(&mut rt);
    assert!(
        rt.state.scroll.patch_notes.offset() < 0.5,
        "Up should scroll the patch notes back to the top"
    );

    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.modal, Modal::None);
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
    assert_eq!(rt.state.overlays.modal, Modal::None);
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
    assert_eq!(rt.state.overlays.modal, Modal::PatchNotes);
    send(&mut rt, key(Key::Down));
    assert!(
        (rt.state.scroll.patch_notes.offset() - 72.0).abs() < 2.0,
        "reduced motion should jump a full step in one frame, got {}",
        rt.state.scroll.patch_notes.offset()
    );
    send(&mut rt, key(Key::Up));
    assert!(
        rt.state.scroll.patch_notes.offset() < 0.5,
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
    assert_eq!(rt.state.overlays.modal, Modal::PatchNotes);

    // Hiding without dismissing leaves the notes pending for the next summon.
    rt.update(|s, tx| s.hide(tx));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert_eq!(rt.state.local.patch_notes_seen_version, "0.0.1");
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.overlays.modal, Modal::PatchNotes);
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.modal, Modal::None);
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
    assert_eq!(rt.state.overlays.modal, Modal::None);

    // Settings -> Patch notes reopens the notes and closing returns to Settings.
    rt.update(|s, tx| s.open_settings_window(None, tx));
    rt.frame(1.0 / 60.0);
    tap_key(&mut rt, "settings-patch-notes");
    assert_eq!(rt.state.overlays.modal, Modal::PatchNotes);
    assert!(rt.find("patch-notes-dialog").is_some());
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert!(rt.state.settings_ui.window_open);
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
    assert!(matches!(
        rt.state.overlays.modal,
        Modal::MissingDependencies(_)
    ));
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
        &rt.state.overlays.modal,
        Modal::MissingDependencies(prompt) if prompt.copied && prompt.copy_error.is_none()
    ));

    // Copy failures surface inline without closing the modal, and a later copy can succeed.
    host.set_copy_error(Some("clipboard unavailable"));
    send(&mut rt, with_mods(Key::Command('c'), ctrl()));
    assert_eq!(host.copied().len(), 1);
    assert!(matches!(
        &rt.state.overlays.modal,
        Modal::MissingDependencies(prompt)
            if !prompt.copied && prompt.copy_error.as_deref() == Some("clipboard unavailable")
    ));
    host.set_copy_error(None);
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.copied().len(), 2);
    assert!(matches!(
        &rt.state.overlays.modal,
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
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert_eq!(rt.presented_focus_key(), Some("query"));

    // Escape closes the modal from the copy button.
    rt.update(|s, tx| {
        s.open_dependency_modal(sample_dependency_prompt(Some(command)), tx);
    });
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.modal, Modal::None);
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
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn clipboard_image_ocr_failure_stays_silent() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.settings.ocr_images = true;
        s.clipboard.ocr_pending.insert("clip-ocr".into());
        s.finish_clipboard_ocr("clip-ocr", None);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert!(rt.state.clipboard.ocr_failed.contains("clip-ocr"));
    assert!(rt.state.overlays.notice.is_none());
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
    match &rt.state.overlays.modal {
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
    assert_eq!(rt.state.overlays.modal, Modal::None);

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
    match &rt.state.overlays.modal {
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
    assert_eq!(rt.state.overlays.modal, Modal::None);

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
    assert!(rt.state.overlays.notice.is_none());
    match &rt.state.overlays.modal {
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
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert!(rt.state.overlays.notice.as_ref().is_some_and(|notice| {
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
    assert!(rt.state.updates.checking);
    assert!(rt.state.updates.manual);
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
    assert!(!rt.state.updates.checking);
    assert!(!rt.state.updates.manual);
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
    assert!(rt.state.updates.installing);
    assert_eq!(
        rt.state.updates.status.as_deref(),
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
    assert!(!rt.state.updates.installing);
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
    assert!(rt.state.updates.installing);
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
    assert!(rt.state.updates.installing);
    assert_eq!(
        rt.state.updates.status.as_deref(),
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
    assert!(!rt.state.updates.installing);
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
        rt.state.updates.manual,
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
    assert!(!rt.state.updates.manual);
    assert_eq!(
        rt.state.updates.status.as_deref(),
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
    assert!(rt.state.updates.checking);
    assert!(!rt.state.updates.manual);

    rt.update(|s, tx| s.check_for_updates(tx));
    assert!(rt.state.updates.manual);
    assert_eq!(
        host.huds().last().map(|(title, _)| title.as_str()),
        Some("Already checking for updates")
    );
    assert_eq!(
        rt.state.updates.status.as_deref(),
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
    assert!(!rt.state.updates.manual);
    assert_eq!(
        host.huds().last().map(|(title, _)| title.as_str()),
        Some("Up to date")
    );
    assert_eq!(
        rt.state.updates.status.as_deref(),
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
        s.updates.manual = false;
        s.updates.installing = true;
        s.on_update_event(
            crate::updater::UpdateCheckEvent::Finished(
                crate::updater::UpdateCheckResult::SkippedUnsupportedInstall(
                    "installed outside home".into(),
                ),
            ),
            tx,
        );
    });
    assert!(!rt.state.updates.installing);
    assert!(rt.state.updates.status.is_none());
    assert!(host.huds().is_empty());

    rt.update(|s, tx| {
        s.updates.manual = true;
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
            .updates
            .status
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
    assert!(!rt.state.updates.manual);

    rt.update(|s, tx| {
        s.on_update_event(crate::updater::UpdateCheckEvent::Checking, tx);
    });
    assert!(rt.state.updates.checking);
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
    assert!(!rt.state.updates.checking);
    assert!(rt.state.updates.status.is_none());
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
        s.eval.rem_base_draft = rune::TextEdit::new("NaN");
        s.apply_eval_settings();
    });
    assert!(
        rt.state
            .settings_ui
            .notice
            .as_ref()
            .is_some_and(|notice| notice.tone == NoticeTone::Error)
    );
    assert_eq!(rt.state.settings.evaluation.rem_base_px, 16.0);

    rt.update(|s, _| {
        s.eval.rem_base_draft = rune::TextEdit::new("20");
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
    assert!(rt.state.overlays.panel_open);

    paste(&mut rt, "zzzz-no-action");
    assert!(
        rt.state.overlays.panel_open,
        "empty filter match must keep panel open"
    );
    assert!(rt.state.overlays.panel_actions.is_empty());
    rt.update(|s, _| s.recompute(false));
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state.overlays.panel_open,
        "background recompute must not dismiss panel"
    );

    send(&mut rt, key(Key::Escape));
    assert!(!rt.state.overlays.panel_open);
    assert!(rt.state.overlays.panel_filter.text.is_empty());
    assert_eq!(rt.presented_focus_key(), Some("query"));

    send(&mut rt, key(Key::Right));
    paste(&mut rt, "pin");
    assert!(!rt.state.overlays.panel_actions.is_empty());
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.overlays.panel_open);
    assert!(rt.state.overlays.panel_filter.text.is_empty());
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn query_shift_ctrl_shortcuts_do_not_trigger_plain_ctrl_actions() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "code");
    let selected_id = rt.state.search.results[rt.state.search.selected].id.clone();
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
        rt.state.search.selected, 0,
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
        s.files.browser.clipboard = Some(crate::app::FileClipboard {
            paths: vec![source.clone()],
            cut: false,
        });
        s.search.selected = 0;
        s.refresh_overlays();
    });
    rt.frame(1.0 / 60.0);
    let query_before = rt.state.search.query.text.clone();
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
    assert!(rt.state.settings_ui.window_open);
    assert_eq!(rt.state.search.scope, Scope::All);
    assert_eq!(rt.state.search.query.text, query_before);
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
        let stale_generation = s.eval.live_generation;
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
        assert!(s.eval.live.is_none());
    });
    rt.update(|s, tx| {
        s.visible = true;
        s.eval.live = Some(crate::eval::EvaluationResult::new(
            crate::eval::EvalModule::Weather,
            "weather",
            "weather",
            "Loading",
            "",
            None,
            Vec::new(),
        ));
        s.clear_query(tx);
        assert!(s.eval.live.is_none());
    });
}
