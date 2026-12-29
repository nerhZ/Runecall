use super::*;

pub(super) fn settings_hotkey_row(
    s: &AppState,
    key: impl Into<String>,
    target: crate::model::HotkeyTarget,
    label: &str,
    subtitle: &str,
    current_chord: &str,
) -> El {
    let key = key.into();
    let record_key = format!("{key}-record");
    let clear_key = format!("{key}-clear");
    let allow_clear = !matches!(target, crate::model::HotkeyTarget::Main);
    let recording = s.hotkeys.recording.as_ref() == Some(&target);
    let display = if recording {
        "Press shortcut…".to_owned()
    } else if current_chord.is_empty() {
        "Not set".to_owned()
    } else {
        crate::config::hotkey_label(current_chord)
    };
    let mut controls = row().gap(8.0).center_y();
    if allow_clear && !current_chord.is_empty() && !recording {
        let clear_target = target.clone();
        controls = controls.child(settings_action_button(
            clear_key,
            "Clear",
            false,
            move |s: &mut AppState, tx: &mut Tx| s.clear_recorded_hotkey(clear_target.clone(), tx),
        ));
    }
    let record_target = target.clone();
    controls = controls.child(
        row()
            .key(record_key)
            .role("button")
            .label(if recording {
                format!("Cancel recording {label} hotkey")
            } else {
                format!("Change {label} hotkey (currently {display})")
            })
            .focusable(true)
            .h(32.0)
            .px(12.0)
            .radius(9.0)
            .center()
            .fill(if recording {
                theme::alpha(theme::accent(), 0.16)
            } else {
                theme::surface_raised()
            })
            .border(
                1.0,
                if recording {
                    theme::alpha(theme::accent(), 0.55)
                } else {
                    theme::selection_border()
                },
            )
            .hover_fill(if recording {
                theme::alpha(theme::accent(), 0.24)
            } else {
                theme::veil(0.09)
            })
            .focus_border(theme::alpha(theme::accent(), 0.78))
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                if s.hotkeys.recording.as_ref() == Some(&record_target) {
                    s.cancel_recording_hotkey(tx);
                } else {
                    s.start_recording_hotkey(record_target.clone(), tx);
                }
            })
            .child(
                text(display)
                    .font(theme::style(12.0, 620.0))
                    .color(if recording {
                        theme::accent_soft()
                    } else if current_chord.is_empty() {
                        theme::faint()
                    } else {
                        theme::ink()
                    }),
            ),
    );

    row()
        .key(key)
        .w_full()
        .min_h(60.0)
        .px(16.0)
        .py(10.0)
        .gap(14.0)
        .radius(10.0)
        .center_y()
        .fill(Color::TRANSPARENT)
        .border(
            1.0,
            if recording {
                theme::alpha(theme::accent(), 0.36)
            } else {
                Color::TRANSPARENT
            },
        )
        .hover_fill(theme::veil(0.045))
        .focus_fill(theme::alpha(theme::accent(), 0.08))
        .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.52))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    text(label.to_owned())
                        .font(theme::style(13.5, 560.0))
                        .color(theme::ink())
                        .truncate(),
                )
                .child(
                    text(subtitle.to_owned())
                        .font(theme::style(11.5, 450.0).lh(16.0))
                        .color(theme::muted())
                        .wrap(),
                ),
        )
        .child(controls)
}

pub(super) fn settings_hotkeys_tab(s: &AppState) -> El {
    let global = settings_card(
        "hotkeys-global-card",
        vec![
            settings_hotkey_row(
                s,
                "hotkey-main",
                crate::model::HotkeyTarget::Main,
                "Toggle Runecall",
                "Global shortcut to summon or hide the launcher.",
                &s.settings.hotkey,
            ),
            settings_hotkey_row(
                s,
                "hotkey-clipboard",
                crate::model::HotkeyTarget::Clipboard,
                "Clipboard History",
                "Optional shortcut that opens straight into clipboard history.",
                &s.settings.clipboard_hotkey,
            ),
        ],
    );

    let tool_rows: Vec<El> = [
        (Scope::Files, "Files", "Summon or hide the Files view."),
        (
            Scope::Windows,
            "Switch Windows",
            "Summon or hide the open windows switcher.",
        ),
        (
            Scope::Emoji,
            "Emoji & Symbols",
            "Summon or hide emoji and symbols.",
        ),
        (
            Scope::System,
            "System & Controls",
            "Summon or hide system controls.",
        ),
        (
            Scope::Commands,
            "Commands & Snippets",
            "Summon or hide commands and snippets.",
        ),
    ]
    .into_iter()
    .map(|(scope, label, subtitle)| {
        let entry_id = crate::plugins::view_entry_id(scope);
        let chord = s
            .local
            .tool_hotkeys
            .get(scope.key())
            .map(String::as_str)
            .unwrap_or("");
        settings_hotkey_row(
            s,
            crate::model::entry_hotkey_key(&entry_id),
            crate::model::HotkeyTarget::Entry(entry_id),
            label,
            subtitle,
            chord,
        )
    })
    .collect();

    let mut entries = Vec::new();
    for command in &s.catalog.data.commands {
        let kind = if command.quicklink.is_some() {
            "Quicklink"
        } else {
            "Command"
        };
        let target = crate::model::HotkeyTarget::Entry(command.id.clone());
        entries.push(settings_hotkey_row(
            s,
            crate::model::entry_hotkey_key(&command.id),
            target,
            &command.name,
            &format!("{kind} · managed in Commands & Snippets"),
            &command.hotkey,
        ));
    }
    for snippet in &s.catalog.data.snippets {
        let target = crate::model::HotkeyTarget::Entry(snippet.id.clone());
        entries.push(settings_hotkey_row(
            s,
            crate::model::entry_hotkey_key(&snippet.id),
            target,
            &snippet.name,
            "Snippet · managed in Commands & Snippets",
            &snippet.hotkey,
        ));
    }
    let entries = if entries.is_empty() {
        vec![
            text("No commands, quicklinks, or snippets yet. Add one in Commands & Snippets to assign a hotkey.")
                .font(theme::style(12.5, 480.0).lh(17.0))
                .color(theme::muted())
                .wrap()
                .px(16.0)
                .py(12.0),
        ]
    } else {
        entries
    };

    let mut app_entries = Vec::new();
    for app in &s.catalog.data.apps {
        let Some(chord) = s.local.app_hotkeys.get(&app.id) else {
            continue;
        };
        if chord.trim().is_empty() {
            continue;
        }
        let target = crate::model::HotkeyTarget::Entry(app.id.clone());
        app_entries.push(settings_hotkey_row(
            s,
            crate::model::entry_hotkey_key(&app.id),
            target,
            &app.name,
            "Application · managed in Applications",
            chord,
        ));
    }
    let mut out = col()
        .key("settings-hotkeys")
        .w_full()
        .gap(0.0)
        .growth(GrowthSpec::default())
        .child(section_label("Global hotkeys").key("hotkeys-label-global"))
        .child(global)
        .child(section_label("Tools & Views").key("hotkeys-label-tools"))
        .child(settings_card("hotkeys-tools-card", tool_rows))
        .child(section_label("Section aliases").key("hotkeys-label-keywords"))
        .child(settings_card(
            "hotkeys-keywords-card",
            settings_keyword_rows(s),
        ))
        .child(section_label("App aliases").key("hotkeys-label-aliases"))
        .child(settings_card(
            "hotkeys-aliases-card",
            vec![
                row()
                    .key("hotkeys-app-aliases-open")
                    .role("button")
                    .label("Open Applications to change app aliases")
                    .focusable(true)
                    .w_full()
                    .min_h(58.0)
                    .px(16.0)
                    .py(10.0)
                    .gap(12.0)
                    .radius(9.0)
                    .center_y()
                    .hover_fill(theme::veil(0.045))
                    .focus_fill(theme::alpha(theme::accent(), 0.10))
                    .focus_border(theme::alpha(theme::accent(), 0.50))
                    .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.42))
                    .on_press(|s: &mut AppState, tx: &mut Tx| {
                        s.open_settings_tab(crate::model::SettingsTab::Applications, tx)
                    })
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text("Change app aliases in Applications")
                                    .font(theme::style(13.5, 540.0))
                                    .color(theme::ink())
                                    .truncate(),
                            )
                            .child(
                                text("Edit shortcuts and search names for installed apps.")
                                    .font(theme::style(11.5, 450.0).lh(16.0))
                                    .color(theme::muted())
                                    .wrap(),
                            ),
                    )
                    .child(
                        text("Open Applications →")
                            .font(theme::style(11.5, 600.0))
                            .color(theme::accent_soft()),
                    ),
            ],
        ))
        .child(section_label("Plugin hotkeys & keywords").key("hotkeys-label-plugins"))
        .child(settings_card(
            "hotkeys-plugins-card",
            vec![
                row()
                    .key("hotkeys-plugins-open")
                    .role("button")
                    .label("Open Plugins to change plugin hotkeys and keywords")
                    .focusable(true)
                    .w_full()
                    .min_h(58.0)
                    .px(16.0)
                    .py(10.0)
                    .gap(12.0)
                    .radius(9.0)
                    .center_y()
                    .hover_fill(theme::veil(0.045))
                    .focus_fill(theme::alpha(theme::accent(), 0.10))
                    .focus_border(theme::alpha(theme::accent(), 0.50))
                    .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.42))
                    .on_press(|s: &mut AppState, tx: &mut Tx| {
                        s.open_installed_plugins(tx)
                    })
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text("Change plugin hotkeys in Plugins")
                                    .font(theme::style(13.5, 540.0))
                                    .color(theme::ink())
                                    .truncate(),
                            )
                            .child(
                                text("Edit summon shortcuts and search keywords for installed plugins.")
                                    .font(theme::style(11.5, 450.0).lh(16.0))
                                    .color(theme::muted())
                                    .wrap(),
                            ),
                    )
                    .child(
                        text("Open Plugins →")
                            .font(theme::style(11.5, 600.0))
                            .color(theme::accent_soft()),
                    ),
            ],
        ))
        .child(section_label("Commands, quicklinks & snippets").key("hotkeys-label-entries"))
        .child(settings_card("hotkeys-entries-card", entries));
    if !app_entries.is_empty() {
        out = out
            .child(section_label("Applications").key("hotkeys-label-apps"))
            .child(settings_card("hotkeys-apps-card", app_entries));
    }
    out
}
