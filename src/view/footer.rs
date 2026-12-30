use super::*;

// ---- Footer ----------------------------------------------------------------------------------

pub(super) fn footer_keycap(key: &str) -> El {
    row()
        .h(18.0)
        .px(5.0)
        .radius(4.0)
        .center()
        .fill(theme::surface_raised())
        .border(
            1.0,
            if theme::theme_is_light() {
                // selection_border alone measures ~1.8-2.0:1 on light panels; mix toward ink so
                // the keycap shape stays visible.
                theme::mix(theme::selection_border(), theme::ink(), 0.45)
            } else {
                theme::selection_border()
            },
        )
        .child(
            text(key.to_owned())
                .font(theme::style(9.5, 650.0))
                .color(theme::keycap_text()),
        )
}

pub(super) fn footer_hint_choices(keys: &[&str], label: &str) -> El {
    let mut keys_row = row().gap(3.0).center_y();
    for (index, key) in keys.iter().enumerate() {
        if index > 0 {
            keys_row = keys_row.child(
                text("/")
                    .font(theme::style(9.5, 600.0))
                    .color(theme::faint()),
            );
        }
        keys_row = keys_row.child(footer_keycap(key));
    }
    row().gap(4.0).center_y().child(keys_row).child(
        text(label.to_owned())
            .font(theme::style(10.5, 500.0))
            .color(theme::muted()),
    )
}

pub(super) fn footer_hint(key: &str, label: &str) -> El {
    footer_hint_choices(&[key], label)
}

pub(super) fn esc_label(s: &AppState) -> &'static str {
    match s.esc_layer() {
        crate::app::EscLayer::Modal => "Cancel",
        crate::app::EscLayer::ActionPanel => "Close panel",
        crate::app::EscLayer::ContextMenu => "Close menu",
        crate::app::EscLayer::PluginConfirm => "Cancel",
        crate::app::EscLayer::PluginActionPanel => "Close panel",
        crate::app::EscLayer::PluginContextMenu => "Close menu",
        crate::app::EscLayer::PluginSplitDetail => "Back",
        crate::app::EscLayer::PluginQuery => "Clear",
        crate::app::EscLayer::PluginPop => "Back",
        crate::app::EscLayer::PluginExit => "Back",
        crate::app::EscLayer::EmojiMenu => "Close menu",
        crate::app::EscLayer::SubView => "Back",
        crate::app::EscLayer::ClipFilter => "All types",
        crate::app::EscLayer::Scope => "Back",
        crate::app::EscLayer::Query => "Clear",
        crate::app::EscLayer::Hide => "Hide",
        crate::app::EscLayer::None => "",
    }
}

pub(super) fn contextual_footer_shortcuts(s: &AppState) -> Vec<(&'static str, &'static str)> {
    use crate::model::PanelAction;
    let mut out = Vec::new();
    let push_unique =
        |list: &mut Vec<(&'static str, &'static str)>, key: &'static str, label: &'static str| {
            if list.len() < 2 && !list.iter().any(|(existing, _)| *existing == key) {
                list.push((key, label));
            }
        };
    if s.selected_row()
        .is_some_and(|row| matches!(row.kind, RowKind::Clipboard | RowKind::Snippet))
    {
        push_unique(&mut out, "Ctrl+Enter", "Copy");
    }
    let priority = [
        PanelAction::OpenFileLocation,
        PanelAction::CopyPath,
        PanelAction::CopyOcrText,
        PanelAction::OpenInTerminal,
        PanelAction::TogglePin,
        PanelAction::DeleteClipboard,
    ];
    for action in priority {
        if out.len() >= 2 {
            break;
        }
        if !s.overlays.panel_actions.contains(&action) {
            continue;
        }
        let Some(shortcut) = action.shortcut_label() else {
            continue;
        };
        let label = match action {
            PanelAction::OpenFileLocation => "Location",
            PanelAction::CopyPath => "Copy Path",
            PanelAction::CopyOcrText => "Copy Text",
            PanelAction::OpenInTerminal => "Terminal",
            PanelAction::TogglePin => {
                if s.selected_row().is_some_and(|row| row.pinned) {
                    "Unpin"
                } else {
                    "Pin"
                }
            }
            PanelAction::DeleteClipboard => "Remove",
            _ => continue,
        };
        push_unique(&mut out, shortcut, label);
    }
    out
}

fn weather_footer_pins(s: &AppState, active_key: Option<&str>) -> Option<El> {
    if s.weather.cache.pinned_locations.is_empty() {
        return None;
    }
    let mut pins = row()
        .key("weather-footer-pins")
        .gap(6.0)
        .center_y()
        .child(footer_keycap("Alt"));
    for (index, place) in s.weather.cache.pinned_locations.iter().enumerate() {
        let active = active_key.is_some_and(|key| key == place.key());
        let place_on_press = place.clone();
        pins = pins.child(
            row()
                .key(format!("weather-pin-{}", index + 1))
                .role("button")
                .label(format!(
                    "Go to pinned location {}: {}",
                    index + 1,
                    place.short_label()
                ))
                .h(24.0)
                .px(4.0)
                .gap(4.0)
                .radius(5.0)
                .center_y()
                .fill(if active {
                    theme::alpha(theme::accent(), 0.14)
                } else {
                    Color::TRANSPARENT
                })
                .hover_fill(if active {
                    theme::alpha(theme::accent(), 0.20)
                } else {
                    theme::veil(0.07)
                })
                .preserve_focus_on_press(true)
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.select_weather_place(place_on_press.clone(), tx);
                })
                .child(footer_keycap(&(index + 1).to_string()))
                .child(
                    text(place.pin_label())
                        .font(theme::style(10.0, 620.0))
                        .color(if active {
                            theme::accent_soft()
                        } else {
                            theme::muted()
                        }),
                ),
        );
    }
    Some(pins)
}

pub(super) fn footer(s: &AppState, glow: ActionGlowEnv) -> El {
    if s.search.scope == Scope::Emoji && s.overlays.subview.is_none() && !s.overlays.panel_open {
        return emoji_footer(s);
    }
    let mut hints = row().key("footer-hints").gap(8.0).center_y();
    let mut right = row().key("footer-right").gap(8.0).center_y().shrink_by(0.0);
    if s.overlays.panel_open {
        hints = hints
            .child(footer_hint("Type", "Filter"))
            .child(footer_hint("↑↓", "Select"))
            .child(footer_hint("Enter", "Run"))
            .child(footer_hint("← / Esc", "Back"));
    } else if s.overlays.subview.is_some() {
        if s.overlays.subview == Some(SubView::ScriptOutput) {
            let running = s
                .overlays
                .script_view
                .as_ref()
                .is_some_and(|view| view.status.is_running());
            hints = hints
                .child(footer_hint(
                    "Esc",
                    if running { "Cancel & close" } else { "Back" },
                ))
                .child(footer_hint_choices(&["Tab", "Shift+Tab"], "Select"))
                .child(footer_hint("Enter", "Activate"));
        } else if s.overlays.subview == Some(SubView::ScreenOcr) {
            hints = hints.child(footer_hint("Esc", "Back"));
            if matches!(
                s.overlays.screen_ocr,
                Some(crate::screen_ocr::ScreenOcrOutcome::Text(_))
            ) {
                if s.search.query.focused {
                    hints = hints
                        .child(footer_hint("Enter", "Copy & close"))
                        .child(footer_hint("Ctrl+Enter", "Copy & keep open"))
                        .child(footer_hint_choices(&["Tab", "Shift+Tab"], "Actions"));
                } else {
                    hints = hints
                        .child(footer_hint_choices(&["Tab", "Shift+Tab"], "Select"))
                        .child(footer_hint("Enter", "Activate"))
                        .child(footer_hint("Ctrl+Enter", "Copy & keep open"));
                }
            } else {
                hints = hints
                    .child(footer_hint_choices(&["Tab", "Shift+Tab"], "Actions"))
                    .child(footer_hint("Enter", "Activate"));
            }
        } else if s.overlays.subview == Some(SubView::ColorPalette) {
            hints = hints
                .child(footer_hint("Esc", "Back"))
                .child(footer_hint("↑↓←→", "Select"))
                .child(footer_hint_choices(&["Enter", "Space"], "Copy hex"));
        } else if s.overlays.subview == Some(SubView::Weather) {
            let loading = s
                .weather
                .inflight
                .contains(&s.weather_inflight_key_selected());
            let active_place = s
                .displayed_weather_snapshot()
                .map(|snapshot| snapshot.place);
            let active_key = active_place.as_ref().map(|place| place.key());
            if let Some(pins) = weather_footer_pins(s, active_key.as_deref()) {
                hints = hints.child(pins);
            }
            right = right
                .child(weather_attribution(loading))
                .child(footer_hint("Tab", "Units"));
            if s.weather_search_active() {
                right = right
                    .child(footer_hint("Esc", "Clear"))
                    .child(footer_hint("↑↓", "Select"))
                    .child(footer_hint("Enter", "Select city"));
            } else {
                right = right.child(footer_hint("Esc", "Back"));
                if let Some(place) = active_place.as_ref() {
                    right = right.child(footer_hint(
                        "Ctrl+P",
                        if s.weather.cache.is_pinned(place) {
                            "Unpin"
                        } else {
                            "Pin"
                        },
                    ));
                }
            }
            right = right.child(weather_data_attribution());
        } else if s.overlays.subview == Some(SubView::Plugin) {
            let plugin = s.plugins.view.as_ref();
            let top = plugin.and_then(|view| view.top());
            let is_grid = top.is_some_and(|entry| {
                matches!(entry.view, runecall_plugin_proto::ui::View::Grid(_))
            });
            let is_list = top.is_some_and(|entry| {
                matches!(entry.view, runecall_plugin_proto::ui::View::List(_))
            });
            let is_form = top.is_some_and(|entry| {
                matches!(entry.view, runecall_plugin_proto::ui::View::Form(_))
            });
            let is_detail = top.is_some_and(|entry| {
                matches!(entry.view, runecall_plugin_proto::ui::View::Detail(_))
            });
            let detail_has_meta = top.is_some_and(|entry| {
                matches!(
                    &entry.view,
                    runecall_plugin_proto::ui::View::Detail(detail)
                        if !detail.content.metadata.is_empty()
                )
            });
            let has_filter_tabs = top.is_some_and(|entry| match &entry.view {
                runecall_plugin_proto::ui::View::List(list) => list
                    .filter_dropdown
                    .as_ref()
                    .is_some_and(|filter| filter.options.len() > 1),
                runecall_plugin_proto::ui::View::Grid(grid) => grid
                    .filter_dropdown
                    .as_ref()
                    .is_some_and(|filter| filter.options.len() > 1),
                runecall_plugin_proto::ui::View::Detail(_)
                | runecall_plugin_proto::ui::View::Form(_) => false,
            });
            // Left: default framework navigation hints.
            let split_focused = top.is_some_and(|entry| entry.split_detail_focused);
            let context_menu_open = plugin.is_some_and(|view| view.context_menu.is_some());
            hints = hints.child(footer_hint(
                "Esc",
                if context_menu_open {
                    "Close menu"
                } else {
                    "Back"
                },
            ));
            if is_grid {
                hints = hints.child(footer_hint("Arrows", "Select"));
            } else if is_list && split_focused {
                hints = hints
                    .child(footer_hint("Up/Down", "Scroll"))
                    .child(footer_hint("Left", "List"));
            } else if is_list {
                hints = hints.child(footer_hint("Up/Down", "Select"));
                if top.is_some_and(|entry| entry.showing_detail) {
                    hints = hints.child(footer_hint("Right", "Pane"));
                }
            } else if is_form {
                hints = hints.child(footer_hint("Tab", "Next field"));
            } else if is_detail {
                hints = hints.child(footer_hint("↑↓", "Scroll"));
                if detail_has_meta {
                    hints = hints.child(footer_hint("←→", "Pane"));
                }
            }
            if has_filter_tabs {
                hints = hints.child(footer_hint_choices(&["Tab", "Shift+Tab"], "Tabs"));
            }
            // Right: plugin-defined actions and the animated Actions button.
            // Resolve the active action panel once per frame to avoid repeated lookups/clones.
            let panel = plugin.and_then(|view| view.active_action_panel_ref());
            let mut action_count = 0usize;
            let mut primary_title: Option<&str> = None;
            let mut secondary_title: Option<&str> = None;
            let mut extra_hints: Vec<(&str, &str, &str)> = Vec::new();
            if let Some(panel) = panel {
                for action in panel
                    .sections
                    .iter()
                    .flat_map(|section| section.actions.iter())
                {
                    if action_count == 0 {
                        primary_title = Some(action.title.as_str());
                    } else if action_count == 1 {
                        secondary_title = Some(action.title.as_str());
                    } else if !is_form
                        && extra_hints.len() < 2
                        && action.footer_hint
                        && let Some(shortcut) = action
                            .shortcut
                            .as_deref()
                            .map(str::trim)
                            .filter(|shortcut| !shortcut.is_empty())
                    {
                        let title = action.title.trim();
                        if !title.is_empty() && title.chars().count() <= 22 {
                            extra_hints.push((action.id.as_str(), shortcut, title));
                        }
                    }
                    action_count += 1;
                }
            }
            if is_form
                && let Some(entry) = plugin.and_then(|view| view.top())
                && let runecall_plugin_proto::ui::View::Form(form) = &entry.view
            {
                secondary_title = Some(form.submit_label.as_str());
            }
            if !is_form {
                let primary_label = primary_title
                    .map(str::trim)
                    .filter(|title| !title.is_empty() && title.chars().count() <= 22)
                    .unwrap_or("Open");
                right = right.child(
                    el().key(format!("footer-plugin-enter-{primary_label}"))
                        .transition(enter_anim(0.0, 4.0))
                        .child(footer_hint("Enter", primary_label)),
                );
            }
            if let Some(secondary_label) = secondary_title
                .map(str::trim)
                .filter(|title| !title.is_empty())
                .map(|title| {
                    if title.chars().count() <= 22 {
                        title
                    } else {
                        "Action"
                    }
                })
            {
                right = right.child(
                    el().key(format!("footer-plugin-secondary-{secondary_label}"))
                        .transition(enter_anim(0.0, 4.0))
                        .child(footer_hint("Ctrl+Enter", secondary_label)),
                );
            }
            // Opt-in footer hints (Action::footer_hint): actions beyond the
            // primary/secondary pair that carry a shortcut can ask to be
            // shown here, capped so the bar never overflows.
            for (action_id, shortcut, title) in extra_hints {
                right = right.child(
                    el().key(format!("footer-plugin-hint-{action_id}"))
                        .transition(enter_anim(0.0, 4.0))
                        .child(footer_hint(shortcut, title)),
                );
            }
            if action_count > 0 {
                right = right.child(plugin_footer_actions_button(action_count, glow));
            }
        } else {
            hints = hints
                .child(footer_hint("Esc", "Back"))
                .child(footer_hint("↑↓", "Select"))
                .child(footer_hint("Enter", "Activate"));
        }
    } else {
        let weather_card = s.selected_weather_card()
            && !s
                .selected_row()
                .is_some_and(|row| row.eval.as_ref().is_some_and(|eval| eval.is_loading()));
        let enter_label = if weather_card {
            "View Weather"
        } else {
            s.selected_row().map_or("Open", ResultRow::enter_hint)
        };
        let has_sections = s
            .search
            .entries
            .iter()
            .filter(|entry| matches!(entry, ListEntry::Header { .. }))
            .count()
            >= 2;
        hints = hints.child(
            el().key(format!("footer-enter-{enter_label}"))
                .transition(enter_anim(0.0, 4.0))
                .child(footer_hint("Enter", enter_label)),
        );
        if s.selected_preview_path().is_some() && !s.files.preview_window.open {
            hints = hints.child(
                el().key("footer-preview")
                    .child(footer_hint("Ctrl+Enter", "Preview")),
            );
        }
        for (shortcut, label) in contextual_footer_shortcuts(s) {
            hints = hints.child(
                el().key(format!("footer-ctx-{shortcut}"))
                    .child(footer_hint(shortcut, label)),
            );
        }
        if weather_card {
            hints = hints.child(footer_hint("Space", "Open weather"));
        }
        if has_sections {
            hints = hints.child(
                el().key("footer-alt-section")
                    .child(footer_hint("Alt+↑↓", "Section")),
            );
        }
        if s.search.scope == Scope::Clipboard {
            hints = hints.child(footer_hint("Ctrl+T", "Filter"));
        }
        if s.selected_row().is_some_and(|row| {
            matches!(
                row.action,
                Action::OpenFile { .. } | Action::BrowseFolder { .. }
            )
        }) && crate::path_browse::parse_path_query(&s.search.query.text).is_some()
        {
            hints = hints.child(footer_hint("Ctrl+Space", "Select"));
        }
        if s.files.browser.active {
            let folder_selected = s
                .selected_row()
                .is_some_and(|row| matches!(row.action, Action::BrowseFolder { .. }));
            if folder_selected {
                hints = hints.child(footer_hint_choices(
                    &["Ctrl+Tab", "Ctrl+Shift+Tab"],
                    "Open / Parent",
                ));
            } else {
                hints = hints.child(footer_hint("Ctrl+Shift+Tab", "Parent"));
            }
        } else if s.invocation_context().is_some() {
            hints = hints.child(footer_hint_choices(&["Tab", "Shift+Tab"], "Args"));
        }
        let esc = esc_label(s);
        right = right.child(
            el().key(format!("footer-esc-{esc}"))
                .child(footer_hint("Esc", esc)),
        );
        if s.selected_row().is_some() && !s.overlays.panel_actions.is_empty() {
            right = right.child(footer_actions_button(s, "→", glow));
        }
    }

    let position = if s.search.results.is_empty() || s.overlays.subview.is_some() {
        String::new()
    } else if s.files.browser.multi_selected.is_empty() {
        format!("{} / {}", s.search.selected + 1, s.search.results.len())
    } else {
        format!(
            "{} selected · {} / {}",
            s.files.browser.multi_selected.len(),
            s.search.selected + 1,
            s.search.results.len()
        )
    };
    if !position.is_empty() {
        right = right.child(
            text(position)
                .key("footer-pos")
                .font(theme::style(10.5, 600.0))
                .color(theme::faint()),
        );
    }

    row()
        .key("footer")
        .w_full()
        .h(FOOTER_HEIGHT)
        .px(14.0)
        .gap(8.0)
        .center_y()
        .fill(theme::footer_fill())
        .child(hints)
        .child(el().grow(1.0))
        .child(right)
}
