use super::*;

#[test]
fn clock_reminders_create_list_cancel_and_fire_notifications() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "remind 17:00 standup");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Timer);
    assert_eq!(rt.state.search.results[0].title, "Set reminder - standup");
    assert!(
        rt.state.search.results[0]
            .subtitle
            .starts_with("17:00 - One-shot")
    );
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(rt.state.timers.data.reminders.len(), 1);
    let reminder = &rt.state.timers.data.reminders[0];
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
    assert_eq!(rt.state.search.results[0].title, "standup at 17:00");
    assert!(
        rt.state.search.results[0]
            .subtitle
            .starts_with("One-shot - ")
    );
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.timers.data.reminders.is_empty());

    // Singular `reminder` shows the same command hint and creates reminders too.
    rt.update(|s, _| s.set_query_text("reminder"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].id, "reminder:help");
    assert_eq!(rt.state.search.results[0].title, "Set a reminder");
    rt.update(|s, _| s.set_query_text("reminder 17:00 standup"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].title, "Set reminder - standup");

    // Repeating reminder row shows its schedule and persists when added.
    rt.update(|s, _| s.set_query_text("remind daily 09:00 meds"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].title, "Set reminder - meds");
    assert!(rt.state.search.results[0].subtitle.contains("Daily"));
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.timers.data.reminders.len(), 1);
    assert_eq!(
        rt.state.timers.data.reminders[0].repeat,
        crate::timers::ReminderRepeat::Daily
    );

    // Due one-shot reminders notify once and are removed.
    let now = rt.state.now;
    rt.update(|s, _| {
        s.timers.data.reminders.clear();
        s.timers
            .data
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
            .data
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
    assert_eq!(rt.state.timers.data.reminders.len(), 1);
    assert_eq!(rt.state.timers.data.reminders[0].label, "daily ping");
    assert!(rt.state.timers.data.reminders[0].due_unix > now + 60);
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
        s.hotkeys.ready = true;
    });

    rt.update(|s, tx| s.open_backup_modal(BackupMode::Export, tx));
    assert!(matches!(
        rt.state.overlays.modal,
        Modal::Backup {
            mode: BackupMode::Export
        }
    ));
    assert!(rt.state.overlays.backup_draft.text.ends_with(".json"));
    rt.update(|s, _| {
        s.overlays.backup_draft = rune::TextEdit::new(backup_path.display().to_string())
    });
    rt.update(|s, tx| s.confirm_backup(tx));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert!(backup_path.is_file());
    assert!(
        rt.state
            .settings_ui
            .notice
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
    rt.update(|s, _| {
        s.overlays.backup_draft = rune::TextEdit::new(backup_path.display().to_string())
    });
    rt.update(|s, tx| s.confirm_backup(tx));
    assert!(
        rt.state
            .overlays
            .backup_error
            .as_deref()
            .unwrap()
            .contains("already exists")
    );
    assert!(matches!(rt.state.overlays.modal, Modal::Backup { .. }));
    rt.update(|s, tx| s.cancel_modal(tx));

    // Mutate everything, then import the backup and confirm.
    rt.update(|s, _| {
        s.settings.evaluation.rem_base_px = 16.0;
        s.settings.reduced_motion = false;
        s.settings.hotkey = "ctrl+alt+space".into();
        s.catalog.data.commands.clear();
        s.local.aliases.clear();
        s.catalog.data.issues = vec!["old issue".into()];
    });
    rt.update(|s, tx| s.open_backup_modal(BackupMode::Import, tx));
    rt.update(|s, _| {
        s.overlays.backup_draft = rune::TextEdit::new(backup_path.display().to_string())
    });
    rt.update(|s, tx| s.confirm_backup(tx));
    assert!(matches!(
        rt.state.overlays.modal,
        Modal::ConfirmImportBackup { .. }
    ));
    assert!(
        rt.state.catalog.data.commands.is_empty(),
        "not applied before confirm"
    );
    rt.update(|s, tx| s.confirm_import_backup(tx));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert_eq!(rt.state.settings.evaluation.rem_base_px, 20.0);
    assert!(rt.state.settings.reduced_motion);
    assert_eq!(rt.state.catalog.data.commands.len(), 1);
    assert_eq!(rt.state.catalog.data.commands[0].name, "Docs");
    assert!(rt.state.catalog.data.issues.is_empty());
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
            .settings_ui
            .notice
            .as_ref()
            .unwrap()
            .text
            .contains("Imported settings, 1 commands, 0 snippets, and 1 aliases")
    );

    // Invalid backup files are rejected inline before any confirmation.
    let bad = dir.path().join("bad.json");
    std::fs::write(&bad, "not json").unwrap();
    rt.update(|s, tx| s.open_backup_modal(BackupMode::Import, tx));
    rt.update(|s, _| s.overlays.backup_draft = rune::TextEdit::new(bad.display().to_string()));
    rt.update(|s, tx| s.confirm_backup(tx));
    assert!(matches!(rt.state.overlays.modal, Modal::Backup { .. }));
    assert!(
        rt.state
            .overlays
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
    rt.update(|s, _| {
        s.overlays.backup_draft = rune::TextEdit::new(backup_path.display().to_string())
    });
    rt.update(|s, tx| s.confirm_backup(tx));
    assert!(matches!(rt.state.overlays.modal, Modal::Backup { .. }));
    assert!(
        rt.state
            .overlays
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
    rt.update(|s, _| {
        s.overlays.backup_draft = rune::TextEdit::new(backup_path.display().to_string())
    });
    rt.update(|s, tx| s.confirm_backup(tx));
    assert!(matches!(
        rt.state.overlays.modal,
        Modal::ConfirmImportBackup { .. }
    ));
    rt.update(|s, tx| s.confirm_import_backup(tx));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert!(
        rt.state
            .settings_ui
            .notice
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
    assert_eq!(rt.state.timers.data.reminders.len(), 1);
    assert!(rt.state.timers.data.reminders[0].due_unix > now);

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
    assert!(
        rt.state
            .timers
            .data
            .reminders
            .iter()
            .all(|r| r.label != "past")
    );
    assert!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .unwrap()
            .text
            .contains("past")
    );

    // An open `remind` compose row refreshes its due time as the clock advances.
    rt.update(|s, tx| {
        s.timers.data.reminders.clear();
        s.show(tx);
        s.now = now;
        s.set_query_text("remind 17:00 standup");
    });
    rt.frame(1.0 / 60.0);
    let due_before = match &rt.state.search.results[0].action {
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
    let due_after = match &rt.state.search.results[0].action {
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
        s.search.query = rune::TextEdit::new("weather");
        s.eval.live_intent = Some(crate::eval::live::LiveIntent::Weather {
            city: String::new(),
        });
        s.eval.live = Some(crate::eval::EvaluationResult::new(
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
    rt.update(|s, _| {
        s.overlays.backup_draft = rune::TextEdit::new(backup_path.display().to_string())
    });
    rt.update(|s, tx| s.confirm_backup(tx));
    rt.update(|s, tx| s.confirm_import_backup(tx));
    assert_eq!(rt.state.settings.evaluation.default_location, "NewPlace");
    let refreshed = rt
        .state
        .eval
        .live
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
    assert_eq!(
        rt.state.settings_ui.tab,
        crate::model::SettingsTab::Appearance
    );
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
        s.appearance.opacity_draft = rune::TextEdit::new("93");
        s.commit_appearance_field(crate::app::AppearanceField::PanelOpacity, tx);
    });
    assert_eq!(rt.state.settings.panel_opacity, 93);
    assert_eq!(theme::panel_opacity_percent(), 93);
    rt.update(|s, tx| {
        s.appearance.font_scale_draft = rune::TextEdit::new("101");
        s.commit_appearance_field(crate::app::AppearanceField::FontScale, tx);
    });
    assert_eq!(rt.state.settings.font_scale, 101);
    assert_eq!(theme::font_scale_percent(), 101);

    // Acrylic is a no-op on light themes and preserves the stored dark-theme preference.
    rt.update(|s, tx| s.toggle_acrylic_material(tx));
    assert!(rt.state.settings.acrylic_material);
    assert!(!theme::acrylic_enabled());
    assert!(rt.state.overlays.notice.is_none());

    // Back on a dark theme the toggle updates the setting again.
    rt.update(|s, tx| s.set_theme_preset("ocean", tx));
    rt.update(|s, tx| s.toggle_acrylic_material(tx));
    assert!(!rt.state.settings.acrylic_material);
    assert!(!theme::acrylic_enabled());
    rt.update(|s, tx| s.set_theme_preset("paper", tx));
    assert!(rt.state.overlays.notice.is_none());

    let saved = std::fs::read_to_string(&settings_path).unwrap();
    assert!(saved.contains("theme = \"paper\""), "{saved}");
    assert!(saved.contains("panel_opacity = 93"), "{saved}");
    assert!(saved.contains("font_scale = 101"), "{saved}");
    assert!(saved.contains("acrylic_material = false"), "{saved}");

    // Numeric commits clamp at the supported bounds and Defaults restores both values.
    rt.update(|s, tx| {
        s.appearance.opacity_draft = rune::TextEdit::new("0");
        s.commit_appearance_field(crate::app::AppearanceField::PanelOpacity, tx);
    });
    assert_eq!(rt.state.settings.panel_opacity, 60);
    rt.update(|s, tx| {
        s.appearance.opacity_draft = rune::TextEdit::new("999");
        s.commit_appearance_field(crate::app::AppearanceField::PanelOpacity, tx);
    });
    assert_eq!(rt.state.settings.panel_opacity, 100);
    rt.update(|s, tx| {
        s.appearance.font_scale_draft = rune::TextEdit::new("0");
        s.commit_appearance_field(crate::app::AppearanceField::FontScale, tx);
    });
    assert_eq!(rt.state.settings.font_scale, 80);
    rt.update(|s, tx| {
        s.appearance.font_scale_draft = rune::TextEdit::new("999");
        s.commit_appearance_field(crate::app::AppearanceField::FontScale, tx);
    });
    assert_eq!(rt.state.settings.font_scale, 120);
    // A font_scale loaded from config above the UI ceiling clamps when committed.
    rt.update(|s, _| {
        s.settings.font_scale = 140;
        s.sync_appearance_drafts();
    });
    assert_eq!(rt.state.appearance.font_scale_draft.text, "140");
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
    assert_eq!(
        rt.state.settings_ui.tab,
        crate::model::SettingsTab::Appearance
    );

    rt.update(|_, tx| tx.focus("appearance-panel-opacity-input", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Text("7".into())));
    assert_eq!(rt.state.appearance.opacity_draft.text, "7");
    assert_eq!(rt.state.settings.panel_opacity, 92);
    // Tab blurs the opacity field, which clamps and commits the draft, then focuses font scale.
    send(&mut rt, key(Key::Tab));
    assert_eq!(rt.state.settings.panel_opacity, 60);
    assert_eq!(rt.state.appearance.opacity_draft.text, "60");
    assert_eq!(
        rt.presented_focus_key(),
        Some("appearance-font-scale-input")
    );
    assert!(rt.state.appearance_field_active(AppearanceField::FontScale));
    assert_eq!(rt.state.settings.font_scale, 100);

    // Non-digits are rejected while editing; an emptied draft restores the previous value on Enter.
    send(&mut rt, key(Key::Text("x".into())));
    send(&mut rt, key(Key::Text("+".into())));
    assert_eq!(rt.state.appearance.font_scale_draft.text, "100");
    assert_eq!(rt.state.settings.font_scale, 100);
    send(&mut rt, key(Key::Backspace));
    assert_eq!(rt.state.appearance.font_scale_draft.text, "");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.appearance.font_scale_draft.text, "100");
    assert_eq!(rt.state.settings.font_scale, 100);

    theme::set_appearance("warm", 92, 100, true);
}

#[test]
fn appearance_number_fields_pointer_focus_types_to_replace() {
    let (mut rt, _host) = runtime();
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(
        rt.state.settings_ui.tab,
        crate::model::SettingsTab::Appearance
    );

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
            rt.state.appearance.opacity_draft.anchor,
            rt.state.appearance.opacity_draft.focus
        ),
        (0, 2),
        "clicking a percentage field keeps the whole value selected"
    );
    send(&mut rt, key(Key::Text("8".into())));
    assert_eq!(rt.state.appearance.opacity_draft.text, "8");
    send(&mut rt, key(Key::Text("0".into())));
    assert_eq!(rt.state.appearance.opacity_draft.text, "80");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.settings.panel_opacity, 80);

    theme::set_appearance("warm", 92, 100, true);
}

#[test]
fn appearance_number_fields_edit_at_caret_after_selection_change() {
    let (mut rt, _host) = runtime();
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    send(&mut rt, with_mods(Key::Tab, ctrl()));
    assert_eq!(
        rt.state.settings_ui.tab,
        crate::model::SettingsTab::Appearance
    );

    rt.update(|_, tx| tx.focus("appearance-panel-opacity-input", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Text("8".into())));
    send(&mut rt, key(Key::Text("0".into())));
    assert_eq!(rt.state.appearance.opacity_draft.text, "80");
    send(&mut rt, key(Key::Left));
    send(&mut rt, key(Key::Text("1".into())));
    assert_eq!(
        rt.state.appearance.opacity_draft.text, "810",
        "after moving the caret, digits insert at the caret instead of appending"
    );
    assert_eq!(
        (
            rt.state.appearance.opacity_draft.anchor,
            rt.state.appearance.opacity_draft.focus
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
    assert!(rt.state.settings_ui.window_open);
    assert_eq!(rt.state.settings_ui.tab, crate::model::SettingsTab::General);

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
        !rt.state.scroll.settings.fades().bottom,
        "bottom fade should turn off at the end of the pane (offset={}, max={})",
        rt.state.scroll.settings.offset(),
        rt.state.scroll.settings.max()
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
    assert_eq!(
        rt.state.settings_ui.tab,
        crate::model::SettingsTab::Appearance
    );
    assert!(rt.find("appearance-panel-opacity-dec").is_none());
    assert!(rt.find("appearance-panel-opacity-inc").is_none());
    assert!(rt.find("appearance-font-scale-dec").is_none());
    assert!(rt.find("appearance-font-scale-inc").is_none());

    // Focusing selects the whole value; the next digit replaces it, further digits append.
    rt.update(|_, tx| tx.focus("appearance-panel-opacity-input", true));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.appearance.opacity_draft.text, "92");
    assert_eq!(
        (
            rt.state.appearance.opacity_draft.anchor,
            rt.state.appearance.opacity_draft.focus
        ),
        (0, 2)
    );
    assert!(
        rt.state
            .appearance_field_active(AppearanceField::PanelOpacity)
    );
    send(&mut rt, key(Key::Text("8".into())));
    assert_eq!(rt.state.appearance.opacity_draft.text, "8");
    assert_eq!(
        rt.state.settings.panel_opacity, 92,
        "typing does not apply until Enter"
    );
    send(&mut rt, key(Key::Text("0".into())));
    assert_eq!(rt.state.appearance.opacity_draft.text, "80");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.settings.panel_opacity, 80);
    assert_eq!(rt.state.appearance.opacity_draft.text, "80");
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
    assert_eq!(rt.state.appearance.opacity_draft.text, "9");
    send(&mut rt, key(Key::Text("5".into())));
    assert_eq!(rt.state.appearance.opacity_draft.text, "95");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.settings.panel_opacity, 95);

    // Font scale uses the same type-to-replace flow and clamps to 80..120 on Enter.
    rt.update(|_, tx| tx.focus("appearance-font-scale-input", true));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.appearance.font_scale_draft.text, "100");
    assert_eq!(
        (
            rt.state.appearance.font_scale_draft.anchor,
            rt.state.appearance.font_scale_draft.focus
        ),
        (0, 3)
    );
    send(&mut rt, key(Key::Text("8".into())));
    assert_eq!(rt.state.appearance.font_scale_draft.text, "8");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.settings.font_scale, 80);
    assert_eq!(theme::font_scale_percent(), 80);
    assert_eq!(rt.state.appearance.font_scale_draft.text, "80");

    send(&mut rt, key(Key::Text("9".into())));
    send(&mut rt, key(Key::Text("9".into())));
    send(&mut rt, key(Key::Text("9".into())));
    assert_eq!(rt.state.appearance.font_scale_draft.text, "999");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.settings.font_scale, 120);
    assert_eq!(rt.state.appearance.font_scale_draft.text, "120");

    // Clearing the draft and committing restores the previous value; Escape cancels edits.
    send(&mut rt, key(Key::Backspace));
    assert_eq!(rt.state.appearance.font_scale_draft.text, "");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.settings.font_scale, 120);
    assert_eq!(rt.state.appearance.font_scale_draft.text, "120");
    send(&mut rt, key(Key::Text("1".into())));
    assert_eq!(rt.state.appearance.font_scale_draft.text, "1");
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.appearance.font_scale_draft.text, "120");
    assert_eq!(rt.state.settings.font_scale, 120);

    tap_key(&mut rt, "appearance-defaults");
    assert_eq!(rt.state.settings.panel_opacity, 92);
    assert_eq!(rt.state.settings.font_scale, 100);
    assert_eq!(rt.state.appearance.opacity_draft.text, "92");
    assert_eq!(rt.state.appearance.font_scale_draft.text, "100");
    assert_eq!(rt.presented_focus_key(), Some("appearance-defaults"));
    assert!(rt.state.settings_ui.window_open);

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
        s.onboarding.show = true;
    });
    rt.update(|s, tx| s.hide(tx));
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.overlays.modal, Modal::Onboarding);
    assert_eq!(rt.state.onboarding.slide, 0);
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
    assert_eq!(rt.state.overlays.modal, Modal::Onboarding);
    assert!(rt.state.onboarding.hotkey_ok);
    rt.frame(1.0 / 60.0);

    // Key events for the configured chord are detected as well (for example in tests or
    // desktops where the hotkey is delivered to the focused window).
    rt.update(|s, _| s.onboarding.hotkey_ok = false);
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
    assert!(rt.state.onboarding.hotkey_ok);

    // Keyboard arrows move between slides and clamp at the ends.
    send(&mut rt, key(Key::Left));
    assert_eq!(rt.state.onboarding.slide, 0);
    send(&mut rt, key(Key::Right));
    assert_eq!(rt.state.onboarding.slide, 1);
    send(&mut rt, key(Key::Left));
    assert_eq!(rt.state.onboarding.slide, 0);

    // Progress dots jump to a slide; Back and Next buttons also work with the pointer.
    tap_key(&mut rt, "onboarding-dot-3");
    assert_eq!(rt.state.onboarding.slide, 3);
    tap_key(&mut rt, "onboarding-next");
    assert_eq!(rt.state.onboarding.slide, 4);
    tap_key(&mut rt, "onboarding-back");
    assert_eq!(rt.state.onboarding.slide, 3);
    tap_key(&mut rt, "onboarding-dot-7");
    assert_eq!(rt.state.onboarding.slide, 7);
    assert!(
        rt.state.onboarding.slide + 1 == crate::onboarding::SLIDE_COUNT,
        "last slide reached"
    );

    // Right arrow clamps on the last slide instead of completing the tour.
    rt.update(|_, tx| tx.focus("onboarding-dialog", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Right));
    assert_eq!(rt.state.overlays.modal, Modal::Onboarding);
    assert_eq!(rt.state.onboarding.slide, 7);
    assert_eq!(rt.state.local.onboarding_complete, Some(false));

    // Enter on the dialog advances; on the last slide it finishes and persists completion.
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.modal, Modal::None);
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
        s.onboarding.show = true;
        s.open_onboarding(tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.overlays.modal, Modal::Onboarding);
    assert_eq!(rt.state.onboarding.slide, 0);
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.modal, Modal::None);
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
    assert_eq!(rt.state.overlays.modal, Modal::None);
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
        boot_tasks_pending: false,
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
    assert!(state.onboarding.show);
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
    assert_eq!(rt.state.overlays.modal, Modal::Onboarding);
    assert!(rt.find("onboarding-dialog").is_some());
    for _ in 0..crate::onboarding::SLIDE_COUNT {
        send(&mut rt, key(Key::Enter));
    }
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert_eq!(rt.state.local.onboarding_complete, Some(true));
}

#[test]
fn onboarding_dismiss_opens_pending_patch_notes_immediately() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.local.onboarding_complete = Some(false);
        s.local.patch_notes_seen_version = "0.12.0".to_owned();
        s.onboarding.show = true;
        s.hide(tx);
        s.show(tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.overlays.modal, Modal::Onboarding);

    rt.update(|s, tx| s.dismiss_onboarding(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.local.onboarding_complete, Some(true));
    assert_eq!(rt.state.overlays.modal, Modal::PatchNotes);

    rt.update(|s, tx| s.cancel_modal(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert_eq!(
        rt.state.local.patch_notes_seen_version,
        crate::model::APP_VERSION
    );

    // Also verify Escape / cancel_modal on onboarding chains into pending patch notes.
    rt.update(|s, tx| {
        s.local.onboarding_complete = Some(false);
        s.local.patch_notes_seen_version = "0.12.0".to_owned();
        s.onboarding.show = true;
        s.open_onboarding(tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.overlays.modal, Modal::Onboarding);

    rt.update(|s, tx| s.cancel_modal(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.local.onboarding_complete, Some(true));
    assert_eq!(rt.state.overlays.modal, Modal::PatchNotes);

    rt.update(|s, tx| s.cancel_modal(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.overlays.modal, Modal::None);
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
        s.onboarding.show = false;
    });
    rt.update(|s, tx| s.open_guide(tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("guide-replay-onboarding").is_some());
    tap_key(&mut rt, "guide-replay-onboarding");
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.settings_ui.window_open);
    assert!(rt.state.visible);
    assert_eq!(rt.state.overlays.modal, Modal::Onboarding);
    assert_eq!(rt.state.onboarding.slide, 0);
    assert!(rt.find("onboarding-dialog").is_some());

    // The hotkey test works during a replay even though onboarding was already completed.
    rt.update(|s, tx| s.toggle(tx));
    assert!(rt.state.visible);
    assert_eq!(rt.state.overlays.modal, Modal::Onboarding);
    assert!(rt.state.onboarding.hotkey_ok);
    rt.frame(1.0 / 60.0);

    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert_eq!(rt.state.local.onboarding_complete, Some(true));
}

#[test]
fn onboarding_animation_respects_visibility_and_reduced_motion() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| s.open_onboarding(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.onboarding.pulse.get(), 1.0);
    assert_eq!(rt.state.onboarding.caret.get(), 1.0);

    // Frozen clocks keep snapshots deterministic.
    rt.update(|s, tx| s.poll_onboarding_animation(10.0, tx));
    assert_eq!(rt.state.onboarding.motion_started, None);
    rt.update(|s, _| s.freeze_clock = false);
    rt.update(|s, tx| s.poll_onboarding_animation(10.0, tx));
    assert_eq!(rt.state.onboarding.motion_started, Some(10.0));
    rt.update(|s, tx| s.poll_onboarding_animation(10.8, tx));
    assert_ne!(rt.state.onboarding.pulse.get(), 1.0);
    assert_ne!(rt.state.onboarding.caret.get(), 1.0);

    // Freezing or reduced motion resets live values and never schedules more ticks.
    rt.update(|s, _| s.freeze_clock = true);
    rt.update(|s, tx| s.poll_onboarding_animation(11.0, tx));
    assert_eq!(rt.state.onboarding.pulse.get(), 1.0);
    assert_eq!(rt.state.onboarding.caret.get(), 1.0);
    assert_eq!(rt.state.onboarding.motion_started, None);

    rt.update(|s, _| s.freeze_clock = false);
    rt.update(|s, tx| s.poll_onboarding_animation(11.5, tx));
    assert_eq!(rt.state.onboarding.motion_started, Some(11.5));
    rt.update(|s, tx| s.poll_onboarding_animation(12.3, tx));
    assert_ne!(rt.state.onboarding.pulse.get(), 1.0);
    rt.update(|s, tx| s.toggle_reduced_motion(tx));
    rt.update(|s, tx| s.poll_onboarding_animation(13.0, tx));
    assert_eq!(rt.state.onboarding.pulse.get(), 1.0);
    assert_eq!(rt.state.onboarding.caret.get(), 1.0);
    assert_eq!(rt.state.onboarding.motion_started, None);

    // Hidden or closed modals do not advance the loop either.
    rt.update(|s, tx| {
        s.toggle_reduced_motion(tx);
        s.dismiss_onboarding(tx);
    });
    rt.update(|s, tx| s.poll_onboarding_animation(14.0, tx));
    assert_eq!(rt.state.onboarding.pulse.get(), 1.0);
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
        s.onboarding.show = true;
        s.settings.close_on_focus_loss = true;
    });
    rt.update(|s, tx| s.hide(tx));
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.overlays.modal, Modal::Onboarding);
    send(&mut rt, key(Key::Right));
    send(&mut rt, key(Key::Right));
    assert_eq!(rt.state.onboarding.slide, 2);
    rt.update(|s, _| s.onboarding.hotkey_ok = true);

    // Clicking away hides the overlay without completing or resetting the tour.
    rt.update(|s, tx| {
        s.on_window_focus(true, tx);
        s.on_window_focus(false, tx);
    });
    assert!(!rt.state.visible);
    assert_eq!(rt.state.overlays.modal, Modal::Onboarding);
    assert_eq!(rt.state.onboarding.slide, 2);
    assert_eq!(rt.state.local.onboarding_complete, Some(false));
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.overlays.modal, Modal::Onboarding);
    assert_eq!(rt.state.onboarding.slide, 2);
    assert!(rt.state.onboarding.hotkey_ok);
    assert!(rt.find("onboarding-dialog").is_some());

    // Closing the native window follows the same resume path.
    rt.update(|s, _| s.handle_window_closed());
    assert_eq!(rt.state.overlays.modal, Modal::Onboarding);
    assert_eq!(rt.state.onboarding.slide, 2);
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.overlays.modal, Modal::Onboarding);
    assert_eq!(rt.state.onboarding.slide, 2);

    // Only an explicit dismissal completes and persists the tour.
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.modal, Modal::None);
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
        s.onboarding.show = false;
    });
    rt.update(|s, tx| s.open_guide(tx));
    rt.frame(1.0 / 60.0);
    tap_key(&mut rt, "guide-replay-onboarding");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.overlays.modal, Modal::Onboarding);
    send(&mut rt, key(Key::Right));
    send(&mut rt, key(Key::Right));
    send(&mut rt, key(Key::Right));
    assert_eq!(rt.state.onboarding.slide, 3);

    rt.update(|s, tx| s.hide(tx));
    assert!(!rt.state.visible);
    assert_eq!(rt.state.overlays.modal, Modal::Onboarding);
    assert_eq!(rt.state.onboarding.slide, 3);
    rt.update(|s, tx| s.show(tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.overlays.modal, Modal::Onboarding);
    assert_eq!(rt.state.onboarding.slide, 3);
    assert!(rt.find("onboarding-dialog").is_some());

    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.modal, Modal::None);
    assert_eq!(rt.state.local.onboarding_complete, Some(true));
}
