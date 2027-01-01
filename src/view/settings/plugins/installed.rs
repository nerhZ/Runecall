use super::*;

pub(super) fn settings_plugin_keyword_row(
    s: &AppState,
    plugin_id: &str,
    command: &runecall_plugin_proto::manifest::CommandSpec,
) -> El {
    let map_key = format!("{plugin_id}:{}", command.id);
    let error = s.plugin_keyword_error(plugin_id, &command.id);
    let mut body = col()
        .key(format!("plugin-keyword-row-{plugin_id}-{}", command.id))
        .w_full()
        .gap(7.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    text("Keyword / Alias")
                        .font(theme::style(12.5, 560.0))
                        .color(theme::ink()),
                )
                .child(el().grow(1.0)),
        );
    if let Some(edit) = s.plugins.settings.keyword_edits.get(&map_key) {
        let edit_map_key = map_key.clone();
        let submit_id = plugin_id.to_owned();
        let submit_cmd = command.id.clone();
        let save_id = plugin_id.to_owned();
        let save_cmd = command.id.clone();
        let reset_id = plugin_id.to_owned();
        let reset_cmd = command.id.clone();
        let input_key = format!("plugin-keyword-input-{plugin_id}-{}", command.id);
        body = body.child(
            row()
                .key(format!(
                    "plugin-keyword-controls-{plugin_id}-{}",
                    command.id
                ))
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .h(32.0)
                        .px(10.0)
                        .radius(8.0)
                        .center_y()
                        .fill(theme::surface_raised())
                        .border(1.0, theme::selection_border())
                        .child(
                            text_input(edit, theme::style(12.5, 460.0))
                                .key(input_key)
                                .label("Keyword / Alias")
                                .single_line()
                                .grow(1.0)
                                .color(theme::ink())
                                .placeholder("e.g. sp", theme::faint())
                                .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
                                .on_edit_opt(move |s: &mut AppState| {
                                    s.plugins.settings.keyword_edits.get_mut(&edit_map_key)
                                })
                                .on_submit(move |s: &mut AppState, tx: &mut Tx| {
                                    s.save_plugin_keyword(&submit_id, &submit_cmd, tx);
                                }),
                        ),
                )
                .child(settings_action_button(
                    format!("plugin-keyword-save-{plugin_id}-{}", command.id),
                    "Save",
                    true,
                    move |s: &mut AppState, tx: &mut Tx| {
                        s.save_plugin_keyword(&save_id, &save_cmd, tx);
                    },
                ))
                .child(settings_action_button(
                    format!("plugin-keyword-reset-{plugin_id}-{}", command.id),
                    "Reset",
                    false,
                    move |s: &mut AppState, tx: &mut Tx| {
                        s.reset_plugin_keyword(&reset_id, &reset_cmd, tx);
                    },
                )),
        );
    }
    if let Some(message) = error {
        body = body.child(
            text(message)
                .font(theme::style(11.0, 500.0))
                .color(theme::error_text())
                .wrap(),
        );
    }
    body
}

pub(super) fn settings_plugin_command_row(
    s: &AppState,
    plugin_id: &str,
    command: &runecall_plugin_proto::manifest::CommandSpec,
) -> El {
    let mode_label = match command.mode {
        runecall_plugin_proto::manifest::CommandMode::View => "View",
        runecall_plugin_proto::manifest::CommandMode::NoView => "Action",
        runecall_plugin_proto::manifest::CommandMode::Index => "Index",
    };
    let entry_id = crate::plugins::plugin_entry_id(plugin_id, &command.id);
    let chord =
        crate::plugins::effective_plugin_hotkey(plugin_id, command, &s.local.plugin_hotkeys)
            .unwrap_or_default();
    let hotkey_subtitle = format!("Summon {} globally.", command.title);
    let mut body = col()
        .key(format!("plugin-command-{plugin_id}-{}", command.id))
        .w_full()
        .gap(8.0)
        .pb(2.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .px(16.0)
                .pt(12.0)
                .center_y()
                .child(
                    text(command.title.clone())
                        .font(theme::style(13.0, 580.0))
                        .color(theme::ink())
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(settings_plugin_pill(
                    mode_label,
                    theme::muted(),
                    theme::veil(0.05),
                    theme::border_soft(),
                )),
        );
    if command.mode == runecall_plugin_proto::manifest::CommandMode::View {
        body = body.child(
            el().w_full()
                .px(16.0)
                .child(settings_plugin_keyword_row(s, plugin_id, command)),
        );
    }
    body.child(settings_hotkey_row(
        s,
        format!("plugin-hotkey-{plugin_id}-{}", command.id),
        crate::model::HotkeyTarget::Entry(entry_id),
        "Summon Hotkey",
        &hotkey_subtitle,
        &chord,
    ))
}

pub(super) fn settings_plugin_preference_row(
    s: &AppState,
    plugin_id: &str,
    preference: &runecall_plugin_proto::manifest::PreferenceSpec,
) -> El {
    use runecall_plugin_proto::manifest::PreferenceKind;
    let checked = s
        .plugins
        .settings
        .pref_edits
        .get(plugin_id)
        .and_then(|draft| draft.checked.get(&preference.key))
        .copied()
        .or_else(|| {
            preference
                .default
                .as_ref()
                .and_then(serde_json::Value::as_bool)
        })
        .unwrap_or(false);
    if preference.kind == PreferenceKind::Checkbox {
        let toggle_id = plugin_id.to_owned();
        let toggle_key = preference.key.clone();
        return settings_toggle_row(
            format!("plugin-pref-check-{plugin_id}-{}", preference.key),
            preference.title.clone(),
            preference.description.clone().unwrap_or_default(),
            checked,
            move |s: &mut AppState, _tx: &mut Tx| {
                s.toggle_plugin_pref_checkbox(&toggle_id, &toggle_key);
            },
        );
    }
    let text_value = s
        .plugins
        .settings
        .pref_edits
        .get(plugin_id)
        .and_then(|draft| draft.text.get(&preference.key))
        .map(|edit| edit.text.clone())
        .unwrap_or_default();
    let mut col = col()
        .key(format!("plugin-pref-{plugin_id}-{}", preference.key))
        .w_full()
        .gap(5.0)
        .px(16.0)
        .py(10.0)
        .child(
            text(preference.title.clone())
                .font(theme::style(12.5, 560.0))
                .color(theme::ink()),
        );
    if let Some(description) = &preference.description {
        col = col.child(
            text(description.clone())
                .font(theme::style(11.5, 450.0).lh(16.0))
                .color(theme::muted())
                .wrap(),
        );
    }
    match preference.kind {
        PreferenceKind::Checkbox => unreachable!("handled above"),
        PreferenceKind::Dropdown => {
            let mut options = row().gap(6.0).flex_wrap();
            for option in &preference.options {
                let selected = text_value == option.value;
                let set_id = plugin_id.to_owned();
                let set_key = preference.key.clone();
                let set_value = option.value.clone();
                options = options.child(
                    row()
                        .key(format!(
                            "plugin-pref-option-{plugin_id}-{}-{}",
                            preference.key, option.value
                        ))
                        .role("button")
                        .label(option.label.clone())
                        .focusable(true)
                        .a11y_selected(selected)
                        .h(28.0)
                        .px(10.0)
                        .radius(8.0)
                        .center()
                        .fill(if selected {
                            theme::tab_active_fill()
                        } else {
                            theme::veil(0.035)
                        })
                        .border(
                            1.0,
                            if selected {
                                theme::tab_active_border()
                            } else {
                                theme::border_soft()
                            },
                        )
                        .hover_fill(theme::veil(0.09))
                        .focus_border(theme::alpha(theme::accent(), 0.72))
                        .preserve_focus_on_press(true)
                        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                            s.set_plugin_pref_text(&set_id, &set_key, &set_value);
                        })
                        .child(
                            text(option.label.clone())
                                .font(theme::style(11.0, 560.0))
                                .color(if selected {
                                    theme::ink()
                                } else {
                                    theme::muted()
                                }),
                        ),
                );
            }
            col = col.child(options);
        }
        PreferenceKind::Text
        | PreferenceKind::Password
        | PreferenceKind::File
        | PreferenceKind::Directory => {
            if let Some(edit) = s
                .plugins
                .settings
                .pref_edits
                .get(plugin_id)
                .and_then(|draft| draft.text.get(&preference.key))
            {
                let edit_id = plugin_id.to_owned();
                let edit_key = preference.key.clone();
                let secure =
                    preference.kind == PreferenceKind::Password || preference.is_effective_secret();
                let placeholder = if preference.is_effective_secret() {
                    "Leave unchanged, enter a new value, or clear to remove"
                } else {
                    "Enter value"
                };
                let mut input = text_input(edit, theme::style(12.5, 460.0))
                    .key(format!("plugin-pref-input-{plugin_id}-{}", preference.key))
                    .label(preference.title.clone())
                    .single_line()
                    .grow(1.0)
                    .min_w(0.0)
                    .color(theme::ink())
                    .placeholder(placeholder, theme::faint())
                    .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
                    .on_edit_opt(move |s: &mut AppState| {
                        s.plugins
                            .settings
                            .pref_edits
                            .get_mut(&edit_id)
                            .and_then(|draft| draft.text.get_mut(&edit_key))
                    });
                if secure {
                    input = input.secure();
                }
                col = col.child(
                    row()
                        .w_full()
                        .h(32.0)
                        .px(10.0)
                        .radius(8.0)
                        .center_y()
                        .fill(theme::surface_raised())
                        .border(1.0, theme::selection_border())
                        .child(input),
                );
                // Explicit consent action for directory roots awaiting confirmation
                // (stored value present, grant missing or stale after a schema change).
                // Offered only in that state, so the button can never grant an author
                // default: it confirms a value the user already has stored.
                if preference.kind == PreferenceKind::Directory {
                    let awaiting_confirmation = s
                        .plugins.settings.fs_root_statuses
                        .get(plugin_id)
                        .is_some_and(|statuses| {
                            statuses.iter().any(|status| {
                                status.preference_key.as_deref() == Some(preference.key.as_str())
                                    && status.status
                                        == crate::plugins::PluginFsRootStatusKind::AwaitingConfirmation
                            })
                        });
                    if awaiting_confirmation {
                        let confirm_plugin = plugin_id.to_owned();
                        let confirm_key = preference.key.clone();
                        col =
                            col.child(row().w_full().justify_end().child(settings_action_button(
                                format!("plugin-pref-confirm-{plugin_id}-{}", preference.key),
                                "Confirm access",
                                true,
                                move |s: &mut AppState, _tx: &mut Tx| {
                                    s.confirm_plugin_directory_preference(
                                        &confirm_plugin,
                                        &confirm_key,
                                    );
                                },
                            )));
                    }
                }
            }
        }
    }
    col
}

pub(super) fn settings_plugin_permissions(
    s: &AppState,
    plugin: &crate::plugins::DiscoveredPlugin,
) -> El {
    let plugin_id = plugin.manifest.id.as_str();
    let mut col = col()
        .w_full()
        .gap(7.0)
        .px(16.0)
        .py(10.0)
        .child(
            text("Permissions")
                .font(theme::style(12.0, 580.0))
                .color(theme::ink()),
        )
        .child(settings_permission_pills(&plugin.manifest.permissions));
    // Show each declared $PREF_... root with its current resolution status so the
    // user-selected directory grant is transparent (configured path, unset, awaiting
    // confirmation, or invalid).
    if let Some(statuses) = s.plugins.settings.fs_root_statuses.get(plugin_id) {
        for status in statuses {
            let (detail, color) = match &status.status {
                crate::plugins::PluginFsRootStatusKind::Configured(path) => (
                    format!("→ {} (confirmed user selection)", path.display()),
                    theme::muted(),
                ),
                crate::plugins::PluginFsRootStatusKind::Unset => (
                    "→ unset (choose a folder in Preferences and save)".to_owned(),
                    theme::warning_text(),
                ),
                crate::plugins::PluginFsRootStatusKind::AwaitingConfirmation => (
                    "→ not confirmed (press Confirm access in Preferences, or edit the path and save)".to_owned(),
                    theme::warning_text(),
                ),
                crate::plugins::PluginFsRootStatusKind::Invalid(reason) => {
                    (format!("→ invalid: {reason}"), theme::error_text())
                }
                crate::plugins::PluginFsRootStatusKind::NotDirectoryPreference => (
                    "→ backing preference is not a directory kind".to_owned(),
                    theme::error_text(),
                ),
                crate::plugins::PluginFsRootStatusKind::UnknownVariable => (
                    "→ no matching directory preference in the manifest".to_owned(),
                    theme::error_text(),
                ),
                crate::plugins::PluginFsRootStatusKind::Ambiguous => (
                    "→ ambiguous preference keys; none is used".to_owned(),
                    theme::error_text(),
                ),
            };
            col = col.child(
                row()
                    .key(format!("plugin-fs-root-{plugin_id}-{}", status.variable))
                    .w_full()
                    .gap(6.0)
                    .child(
                        text(format!("${}", status.variable))
                            .font(theme::style(11.5, 560.0))
                            .color(theme::ink()),
                    )
                    .child(
                        text(detail)
                            .font(theme::style(11.0, 460.0))
                            .color(color)
                            .wrap(),
                    ),
            );
        }
    }
    col
}

pub(super) fn settings_plugin_card(s: &AppState, plugin: &crate::plugins::DiscoveredPlugin) -> El {
    let plugin_id = plugin.manifest.id.clone();
    let enabled = s.plugin_is_enabled(&plugin_id);
    let expanded = s.plugins.settings.expanded_cards.contains(&plugin_id);
    let verified = crate::plugins::marketplace::is_verified_plugin_author(&plugin.manifest.author);
    let source_label = if plugin.is_dev { "DEV" } else { "INSTALLED" };
    let source_pill = if plugin.is_dev {
        settings_plugin_pill(
            source_label,
            theme::accent_soft(),
            theme::alpha(theme::accent(), 0.12),
            theme::alpha(theme::accent(), 0.34),
        )
    } else {
        settings_plugin_pill(
            source_label,
            theme::green_soft(),
            theme::alpha(theme::prompt_green(), 0.14),
            theme::alpha(theme::prompt_green(), 0.36),
        )
    };
    let restart_id = plugin_id.clone();
    let mut top_actions = row().gap(6.0).center_y().child(settings_action_button(
        format!("plugin-restart-{plugin_id}"),
        "Restart",
        false,
        move |s: &mut AppState, _tx: &mut Tx| s.restart_plugin(&restart_id),
    ));
    if !plugin.is_dev {
        let uninstall_id = plugin_id.clone();
        let confirming =
            s.plugins.settings.uninstall_confirm.as_deref() == Some(plugin_id.as_str());
        top_actions = top_actions.child(settings_action_button(
            format!("plugin-uninstall-{plugin_id}"),
            if confirming {
                "Confirm Uninstall"
            } else {
                "Uninstall"
            },
            confirming,
            move |s: &mut AppState, tx: &mut Tx| {
                s.request_uninstall_plugin(&uninstall_id, tx);
            },
        ));
    }
    let expand_id = plugin_id.clone();
    let hover_id = plugin_id.clone();
    let is_expand_hovered =
        s.plugins.settings.hovered_expand.as_deref() == Some(plugin_id.as_str());
    let expand_strip = row()
        .key(format!("plugin-expand-{plugin_id}"))
        .role("button")
        .label(if expanded {
            "Collapse plugin details"
        } else {
            "Expand plugin details"
        })
        .focusable(true)
        .w_full()
        .h(24.0)
        .center()
        .focus_border(theme::alpha(theme::accent(), 0.55))
        .preserve_focus_on_press(true)
        .on_hover_change(move |s: &mut AppState, hovered: bool, tx: &mut Tx| {
            if hovered {
                s.plugins.settings.hovered_expand = Some(hover_id.clone());
            } else if s.plugins.settings.hovered_expand.as_deref() == Some(hover_id.as_str()) {
                s.plugins.settings.hovered_expand = None;
            }
            s.animate_if_enabled(tx);
        })
        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
            s.toggle_plugin_card_expanded(&expand_id);
        })
        .child(
            el().center()
                .scale(if is_expand_hovered { 1.38 } else { 1.0 })
                .scale_motion(spring_or_none(theme::CARD_MOTION))
                .child(crate::ui_icons::icon(
                    if expanded {
                        "chevron-up"
                    } else {
                        "chevron-down"
                    },
                    12.0,
                    if is_expand_hovered {
                        theme::ink()
                    } else {
                        theme::muted()
                    },
                )),
        );
    let mut actions = col().items_end().gap(5.0).shrink_by(0.0).child(top_actions);
    if plugin.is_dev {
        actions = actions.child(
            text("Managed via Dev Folders")
                .font(theme::style(10.5, 500.0))
                .color(theme::faint()),
        );
    }
    let mut shortcut_badges = row()
        .key(format!("plugin-shortcut-badges-{plugin_id}"))
        .gap(6.0)
        .flex_wrap();
    let mut has_shortcut_badges = false;
    if !expanded {
        let shortcuts = crate::plugins::primary_plugin_shortcuts(
            plugin,
            &s.local.view_keywords,
            &s.local.plugin_keywords,
            &s.local.plugin_hotkeys,
        );
        if let Some((command_id, keyword)) = shortcuts.keyword {
            let command_title = plugin
                .manifest
                .commands
                .iter()
                .find(|command| command.id == command_id)
                .map(|command| command.title.clone())
                .unwrap_or_else(|| command_id.clone());
            let badge_plugin_id = plugin_id.clone();
            let badge_command_id = command_id.clone();
            shortcut_badges = shortcut_badges.child(settings_plugin_shortcut_badge(
                format!("plugin-keyword-badge-{plugin_id}-{command_id}"),
                format!("keyword: {keyword}"),
                format!("Edit keyword for {command_title} (currently {keyword})"),
                move |s: &mut AppState, tx: &mut Tx| {
                    s.edit_plugin_keyword_from_card(&badge_plugin_id, &badge_command_id, tx);
                },
            ));
            has_shortcut_badges = true;
        }
        if let Some((command_id, hotkey)) = shortcuts.hotkey {
            let command_title = plugin
                .manifest
                .commands
                .iter()
                .find(|command| command.id == command_id)
                .map(|command| command.title.clone())
                .unwrap_or_else(|| command_id.clone());
            let badge_plugin_id = plugin_id.clone();
            let badge_command_id = command_id.clone();
            shortcut_badges = shortcut_badges.child(settings_plugin_shortcut_badge(
                format!("plugin-hotkey-badge-{plugin_id}-{command_id}"),
                format!("hotkey: {hotkey}"),
                format!("Edit hotkey for {command_title} (currently {hotkey})"),
                move |s: &mut AppState, tx: &mut Tx| {
                    s.record_plugin_hotkey_from_card(&badge_plugin_id, &badge_command_id, tx);
                },
            ));
            has_shortcut_badges = true;
        }
    }
    let toggle_id = plugin_id.clone();
    let keep_loaded = s.plugin_keep_loaded(&plugin_id);
    let keep_loaded_id = plugin_id.clone();
    let launch_on_startup = s.plugin_launch_on_startup(&plugin_id);
    let launch_on_startup_id = plugin_id.clone();
    let mut header_info = col()
        .key(format!("plugin-header-info-{plugin_id}"))
        .grow(1.0)
        .min_w(0.0)
        .gap(3.0)
        .child(
            row()
                .key(format!("plugin-title-row-{plugin_id}"))
                .gap(7.0)
                .center_y()
                .child(
                    text(plugin.manifest.name.clone())
                        .font(theme::style(14.0, 640.0))
                        .color(theme::ink())
                        .truncate(),
                )
                .child(
                    text(format!("v{}", plugin.manifest.version))
                        .font(theme::style(11.0, 540.0))
                        .color(theme::muted()),
                )
                .child(source_pill),
        )
        .child(
            settings_plugin_author_row(&plugin_id, &plugin.manifest.author, verified)
                .key(format!("plugin-author-row-{plugin_id}")),
        );
    if has_shortcut_badges {
        header_info = header_info.child(shortcut_badges);
    }
    header_info = header_info.child(
        text(plugin.manifest.description.clone())
            .key(format!("plugin-description-{plugin_id}"))
            .font(theme::style(11.5, 450.0).lh(16.0))
            .color(theme::muted())
            .wrap(),
    );
    let header = row()
        .key(format!("plugin-header-{plugin_id}"))
        .w_full()
        .gap(12.0)
        .center_y()
        .px(16.0)
        .py(12.0)
        .child(settings_plugin_icon(s, plugin))
        .child(header_info)
        .child(actions);
    let mut blocks = vec![header, settings_separator(), expand_strip];
    if expanded {
        blocks.push(settings_separator());
        blocks.push(settings_toggle_row(
            format!("plugin-toggle-{plugin_id}"),
            format!("{} enabled", plugin.manifest.name),
            "Show this plugin in search, Tools & Views, and global hotkeys.",
            enabled,
            move |s: &mut AppState, tx: &mut Tx| {
                s.toggle_plugin_enabled(&toggle_id, tx);
            },
        ));
        blocks.push(settings_separator());
        blocks.push(settings_toggle_row(
            format!("plugin-keep-loaded-{plugin_id}"),
            "Keep loaded in memory",
            "Keep this plugin warm between openings for faster reopens instead of stopping after 45s idle.",
            keep_loaded,
            move |s: &mut AppState, tx: &mut Tx| {
                s.toggle_plugin_keep_loaded(&keep_loaded_id, tx);
            },
        ));
        blocks.push(settings_separator());
        if keep_loaded {
            blocks.push(settings_toggle_row(
                format!("plugin-launch-on-startup-{plugin_id}"),
                "Launch when Runecall starts",
                "Start this plugin and preload its first view when Runecall starts so it is ready immediately. Takes effect on the next launch.",
                launch_on_startup,
                move |s: &mut AppState, tx: &mut Tx| {
                    s.toggle_plugin_launch_on_startup(&launch_on_startup_id, tx);
                },
            ));
        } else {
            blocks.push(settings_toggle_row_disabled(
                format!("plugin-launch-on-startup-{plugin_id}"),
                "Launch when Runecall starts",
                "Requires Keep loaded in memory. Start this plugin and preload its first view when Runecall starts so it is ready immediately.",
            ));
        }
        if !plugin.manifest.commands.is_empty() {
            blocks.push(settings_separator());
            blocks.push(
                text("Commands")
                    .font(theme::style(12.0, 620.0))
                    .color(theme::muted())
                    .px(16.0)
                    .pt(10.0)
                    .pb(2.0),
            );
            for command in &plugin.manifest.commands {
                blocks.push(settings_separator());
                blocks.push(settings_plugin_command_row(s, &plugin_id, command));
            }
        }
        if !plugin.manifest.preferences.is_empty() {
            blocks.push(settings_separator());
            blocks.push(
                text("Preferences")
                    .font(theme::style(12.0, 620.0))
                    .color(theme::muted())
                    .px(16.0)
                    .pt(10.0)
                    .pb(2.0),
            );
            if let Some(error) = s.plugins.settings.pref_errors.get(&plugin_id) {
                blocks.push(
                    text(format!("Could not load saved preferences: {error}"))
                        .font(theme::style(11.0, 500.0))
                        .color(theme::error_text())
                        .px(16.0)
                        .pb(4.0)
                        .wrap(),
                );
            }
            for preference in &plugin.manifest.preferences {
                blocks.push(settings_separator());
                blocks.push(settings_plugin_preference_row(s, &plugin_id, preference));
            }
            let save_id = plugin_id.clone();
            blocks.push(settings_separator());
            blocks.push(
                row()
                    .w_full()
                    .px(16.0)
                    .pt(10.0)
                    .pb(12.0)
                    .child(settings_action_button(
                        format!("plugin-pref-save-{plugin_id}"),
                        "Save Preferences",
                        true,
                        move |s: &mut AppState, _tx: &mut Tx| {
                            s.save_plugin_preferences(&save_id);
                        },
                    )),
            );
        }
        blocks.push(settings_separator());
        blocks.push(settings_plugin_permissions(s, plugin));
    }
    col()
        .key(format!("plugin-card-{plugin_id}"))
        .w_full()
        .gap(0.0)
        .radius(15.0)
        .fill(theme::settings_card_fill())
        .border(1.0, theme::settings_card_border())
        .clip_rounded(15.0)
        .children(blocks)
}

pub(super) fn settings_plugins_installed_tab(s: &AppState) -> El {
    let count = s.plugins.installed.len();
    let enabled = s
        .plugins
        .installed
        .iter()
        .filter(|plugin| s.plugin_is_enabled(&plugin.manifest.id))
        .count();
    let summary = col()
        .key("plugins-summary")
        .w_full()
        .gap(10.0)
        .padding(8.0)
        .radius(15.0)
        .fill(theme::settings_card_fill())
        .border(1.0, theme::settings_card_border())
        .child(
            row()
                .w_full()
                .px(16.0)
                .py(10.0)
                .gap(12.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(format!(
                                "{count} installed {} · {enabled} enabled",
                                if count == 1 { "plugin" } else { "plugins" }
                            ))
                            .font(theme::style(14.0, 620.0))
                            .color(theme::ink()),
                        )
                        .child(
                            text("Reload to rediscover installed builds and dev folders.")
                                .font(theme::style(11.5, 450.0).lh(16.0))
                                .color(theme::muted())
                                .wrap(),
                        ),
                )
                .child(settings_action_button(
                    "plugins-reload",
                    "Reload Plugins",
                    false,
                    |s: &mut AppState, _tx: &mut Tx| s.reload_plugins_from_settings(),
                )),
        )
        .child(settings_separator())
        .child(settings_toggle_row(
            "plugins-auto-update",
            "Auto-update plugins",
            "Automatically update verified plugins on launch unless new permissions are requested.",
            s.settings.auto_update_plugins,
            |s: &mut AppState, tx: &mut Tx| s.toggle_auto_update_plugins(tx),
        ));
    let mut body = col()
        .key("settings-plugins-installed")
        .w_full()
        .gap(0.0)
        .growth(GrowthSpec::default())
        .child(section_label("Installed plugins").key("plugins-label-installed"))
        .child(summary);
    if !s.plugins.updates.permission_updates.is_empty() {
        let mut rows = Vec::new();
        for update in &s.plugins.updates.permission_updates {
            let review_id = update.plugin_id.clone();
            let added = update.added_permissions.join(", ");
            rows.push(
                row()
                    .w_full()
                    .px(16.0)
                    .py(10.0)
                    .gap(12.0)
                    .center_y()
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text(format!(
                                    "{} v{} -> v{}",
                                    update.plugin_name, update.current_version, update.new_version
                                ))
                                .font(theme::style(13.0, 600.0))
                                .color(theme::warning_text()),
                            )
                            .child(
                                text(format!("New permissions: {added}"))
                                    .font(theme::style(11.5, 460.0).lh(16.0))
                                    .color(theme::muted())
                                    .wrap(),
                            ),
                    )
                    .child(settings_action_button(
                        format!("plugin-review-perm-{}", update.plugin_id),
                        "Review Update",
                        true,
                        move |s: &mut AppState, tx: &mut Tx| {
                            s.review_plugin_permission_update(&review_id, tx);
                        },
                    )),
            );
        }
        body = body.child(
            col()
                .key("plugins-permission-updates-card")
                .w_full()
                .mt(10.0)
                .gap(0.0)
                .radius(15.0)
                .fill(theme::mix(
                    theme::settings_card_fill(),
                    theme::amber(),
                    0.12,
                ))
                .border(1.0, theme::alpha(theme::amber(), 0.50))
                .children(rows),
        );
    }
    if !s.plugins.issues.is_empty() {
        let mut issues = col().w_full().gap(4.0).px(16.0).py(10.0);
        for issue in &s.plugins.issues {
            issues = issues.child(
                text(format!("{}: {}", issue.path.display(), issue.message))
                    .font(theme::style(11.5, 470.0).lh(16.0))
                    .color(theme::warning_text())
                    .wrap(),
            );
        }
        body = body.child(
            col()
                .key("plugins-issues")
                .w_full()
                .mt(10.0)
                .radius(13.0)
                .fill(theme::alpha(theme::warning_text(), 0.08))
                .border(1.0, theme::alpha(theme::warning_text(), 0.28))
                .child(issues),
        );
    }
    if s.plugins.installed.is_empty() {
        body = body.child(el().h(14.0)).child(settings_card(
            "plugins-empty-card",
            vec![
                col()
                    .w_full()
                    .gap(4.0)
                    .px(16.0)
                    .py(12.0)
                    .child(
                        text("No plugins installed yet.")
                            .font(theme::style(13.0, 560.0))
                            .color(theme::ink()),
                    )
                    .child(
                        text("Browse the Marketplace tab to install plugins, or add a dev folder below.")
                            .font(theme::style(12.0, 450.0).lh(17.0))
                            .color(theme::muted())
                            .wrap(),
                    ),
            ],
        ));
    } else {
        for plugin in &s.plugins.installed {
            body = body
                .child(el().h(14.0))
                .child(settings_plugin_card(s, plugin));
        }
    }
    body = body.child(section_label("Dev folders").key("plugins-label-dev-folders"));
    let mut dev_rows = Vec::new();
    if s.settings.plugin_dev_paths.is_empty() {
        dev_rows.push(
            text("No dev folders configured.")
                .font(theme::style(12.0, 450.0))
                .color(theme::muted())
                .px(16.0)
                .py(10.0),
        );
    } else {
        for (index, path) in s.settings.plugin_dev_paths.iter().enumerate() {
            let remove_path = path.clone();
            dev_rows.push(
                row()
                    .key(format!("plugin-dev-path-{index}"))
                    .w_full()
                    .min_h(46.0)
                    .px(16.0)
                    .py(8.0)
                    .gap(10.0)
                    .center_y()
                    .child(
                        text(path.clone())
                            .font(theme::style(12.0, 500.0))
                            .color(theme::ink())
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate(),
                    )
                    .child(settings_action_button(
                        format!("plugin-dev-remove-{index}"),
                        "Remove",
                        false,
                        move |s: &mut AppState, tx: &mut Tx| {
                            s.remove_plugin_dev_folder(&remove_path, tx);
                        },
                    )),
            );
        }
    }
    let add_row = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .px(16.0)
        .py(10.0)
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .h(32.0)
                .px(10.0)
                .radius(8.0)
                .center_y()
                .fill(theme::surface_raised())
                .border(1.0, theme::selection_border())
                .child(
                    text_input(
                        &s.plugins.settings.dev_path_draft,
                        theme::style(12.5, 460.0),
                    )
                    .key("plugin-dev-path-input")
                    .label("Add dev folder path")
                    .single_line()
                    .grow(1.0)
                    .color(theme::ink())
                    .placeholder("C:\\dev\\my-plugin", theme::faint())
                    .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
                    .on_edit(|s: &mut AppState| &mut s.plugins.settings.dev_path_draft)
                    .on_submit(|s: &mut AppState, tx: &mut Tx| {
                        s.add_plugin_dev_folder(tx);
                    }),
                ),
        )
        .child(settings_action_button(
            "plugin-dev-add",
            "Add Folder",
            false,
            |s: &mut AppState, tx: &mut Tx| s.add_plugin_dev_folder(tx),
        ));
    dev_rows.push(add_row);
    body.child(settings_card("plugins-dev-card", dev_rows))
}
