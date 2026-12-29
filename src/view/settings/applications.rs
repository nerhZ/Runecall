use super::*;

const APPLICATIONS_ROW_HEIGHT: f32 = 64.0;
const APPLICATIONS_SEPARATOR_HEIGHT: f32 = 1.0;

fn applications_separator() -> El {
    row().w_full().px(16.0).child(
        el().w_full()
            .h(APPLICATIONS_SEPARATOR_HEIGHT)
            .fill(theme::border_faint()),
    )
}

fn application_control_button(key: String, label: String, width: f32, active: bool) -> El {
    row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .h(34.0)
        .w(width)
        .px(12.0)
        .radius(9.0)
        .shrink_by(0.0)
        .center()
        .fill(if active {
            theme::alpha(theme::accent(), 0.12)
        } else {
            theme::veil(0.035)
        })
        .border(
            1.0,
            if active {
                theme::alpha(theme::accent(), 0.38)
            } else {
                theme::selection_border()
            },
        )
        .hover_fill(if active {
            theme::alpha(theme::accent(), 0.20)
        } else {
            theme::veil(0.10)
        })
        .focus_fill(theme::alpha(theme::accent(), 0.16))
        .focus_border(theme::alpha(theme::accent(), 0.72))
        .no_focus_ring()
        .motion(spring_or_none(theme::CARD_MOTION))
        .child(
            text(label)
                .font(theme::style(12.5, 600.0))
                .color(if active {
                    theme::accent_soft()
                } else {
                    theme::ink()
                })
                .truncate(),
        )
}

fn application_icon(s: &AppState, app: &crate::model::AppEntry) -> El {
    let pixels = s.catalog.icons.get(&app.id).or_else(|| {
        app.icon_key
            .as_deref()
            .and_then(|key| s.catalog.icons.get(key))
    });
    if let Some(pixels) = pixels {
        el().key(crate::model::application_control_key("icon", &app.id))
            .size(36.0, 36.0)
            .radius(9.0)
            .pixels(pixels)
    } else {
        row()
            .key(crate::model::application_control_key("icon", &app.id))
            .size(36.0, 36.0)
            .radius(9.0)
            .center()
            .fill(theme::tile_color(&app.id))
            .child(
                text(theme::monogram(&app.name))
                    .font(theme::style(12.5, 720.0))
                    .color(theme::ink()),
            )
    }
}

fn applications_row(s: &AppState, app: &crate::model::AppEntry) -> El {
    let enabled = !s.local.is_hidden(&app.id);
    let alias = s.local.alias_for(&app.id).map(str::to_owned);
    let alias_label = alias.clone().unwrap_or_else(|| "Add Alias".to_owned());
    let alias_active = alias.is_some();
    let alias_id = app.id.clone();
    let alias_name = app.name.clone();
    let alias_key = crate::model::application_control_key("alias", &app.id);

    let chord = s
        .local
        .app_hotkeys
        .get(&app.id)
        .map(String::as_str)
        .unwrap_or("");
    let target = crate::model::HotkeyTarget::Entry(app.id.clone());
    let recording = s.hotkeys.recording.as_ref() == Some(&target);
    let hotkey_label = if recording {
        "Press keys...".to_owned()
    } else if chord.is_empty() {
        "Record Hotkey".to_owned()
    } else {
        crate::config::hotkey_label(chord)
    };
    let record_key = format!("{}-record", crate::model::entry_hotkey_key(&app.id));
    let clear_key = format!("{}-clear", crate::model::entry_hotkey_key(&app.id));
    let record_target = target.clone();
    let mut hotkey_controls = row().gap(6.0).center_y().child(
        application_control_button(
            record_key,
            hotkey_label,
            132.0,
            !chord.is_empty() || recording,
        )
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if s.hotkeys.recording.as_ref() == Some(&record_target) {
                s.cancel_recording_hotkey(tx);
            } else {
                s.start_recording_hotkey(record_target.clone(), tx);
            }
        }),
    );
    if !chord.is_empty() && !recording {
        let clear_target = target.clone();
        hotkey_controls = hotkey_controls.child(
            row()
                .key(clear_key)
                .role("button")
                .label(format!("Clear hotkey for {}", app.name))
                .focusable(true)
                .size(28.0, 30.0)
                .radius(8.0)
                .center()
                .fill(Color::TRANSPARENT)
                .border(1.0, Color::TRANSPARENT)
                .hover_fill(theme::alpha(theme::rose(), 0.16))
                .focus_fill(theme::alpha(theme::rose(), 0.18))
                .focus_border(theme::alpha(theme::rose(), 0.58))
                .no_focus_ring()
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.clear_recorded_hotkey(clear_target.clone(), tx);
                })
                .child(
                    text("×")
                        .font(theme::style(13.0, 650.0))
                        .color(theme::muted()),
                ),
        );
    }

    let enable_key = crate::model::application_control_key("enable", &app.id);
    let enable_id = app.id.clone();
    let checkbox = row()
        .key(enable_key)
        .role("checkbox")
        .label(format!("Show {} in Runecall search", app.name))
        .checked(enabled)
        .focusable(true)
        .size(26.0, 26.0)
        .radius(7.0)
        .center()
        .fill(if enabled {
            theme::green()
        } else {
            Color::TRANSPARENT
        })
        .border(
            1.0,
            if enabled {
                theme::green()
            } else {
                theme::selection_border()
            },
        )
        .hover_fill(if enabled {
            theme::alpha(theme::green(), 0.85)
        } else {
            theme::veil(0.08)
        })
        .focus_border(theme::alpha(theme::accent(), 0.74))
        .no_focus_ring()
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            let next = s.local.is_hidden(&enable_id);
            s.set_app_enabled(&enable_id, next, tx);
        });
    let checkbox = if enabled {
        checkbox.child(text("✓").font(theme::style(12.0, 760.0)).color(
            if theme::theme_is_light() {
                Color::WHITE
            } else {
                theme::surface_raised()
            },
        ))
    } else {
        checkbox
    };

    row()
        .key(crate::model::application_control_key("row", &app.id))
        .role("listitem")
        .w_full()
        .h(APPLICATIONS_ROW_HEIGHT)
        .px(14.0)
        .py(10.0)
        .gap(10.0)
        .center_y()
        .opacity(if enabled { 1.0 } else { 0.58 })
        .child(application_icon(s, app))
        .child(
            text(app.name.clone())
                .font(theme::style(13.5, 600.0))
                .color(if enabled {
                    theme::ink()
                } else {
                    theme::muted()
                })
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(
            application_control_button(alias_key, alias_label, 112.0, alias_active).on_press(
                move |s: &mut AppState, tx: &mut Tx| {
                    s.open_alias_modal(alias_id.clone(), alias_name.clone(), tx);
                },
            ),
        )
        .child(hotkey_controls)
        .child(checkbox)
}

pub(super) fn settings_applications_tab(s: &AppState) -> El {
    #[cfg(debug_assertions)]
    s.debug_assert_applications_cache_current();
    let search_input = text_input(
        &s.settings_ui.applications_filter,
        theme::style(13.5, 480.0),
    )
    .key("applications-search")
    .label("Search applications")
    .single_line()
    .grow(1.0)
    .min_w(0.0)
    .color(theme::ink())
    .placeholder("Search applications...", theme::muted())
    .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
    .on_edit(|s: &mut AppState| &mut s.settings_ui.applications_filter)
    .on_input_change(|s: &mut AppState, tx: &mut Tx| {
        s.applications_filter_changed();
        s.scroll.settings.reset();
        tx.scroll_to_instant("settings-scroll", 0.0, 0.0);
    });
    let search_row = row()
        .key("applications-search-row")
        .w_full()
        .h(56.0)
        .px(14.0)
        .gap(10.0)
        .center_y()
        .child(crate::ui_icons::icon("search", 15.0, theme::muted()))
        .child(search_input);

    let indices = s.applications_visible_indices();
    let mut card = col()
        .key("applications-card")
        .w_full()
        .padding(8.0)
        .gap(0.0)
        .radius(15.0)
        .fill(theme::settings_card_fill())
        .border(1.0, theme::settings_card_border())
        .child(search_row);
    if s.catalog.data.apps.is_empty() && s.catalog.apps_loading {
        card = card.child(applications_separator()).child(
            text("Loading installed applications...")
                .font(theme::style(12.5, 480.0))
                .color(theme::muted())
                .padding(16.0),
        );
    } else if indices.is_empty() {
        let message = if s.catalog.data.apps.is_empty() {
            "No installed applications found.".to_owned()
        } else {
            format!(
                "No applications match \"{}\".",
                s.settings_ui.applications_filter.text.trim()
            )
        };
        card = card.child(applications_separator()).child(
            text(message)
                .font(theme::style(12.5, 480.0))
                .color(theme::muted())
                .padding(16.0),
        );
    } else {
        let count = indices.len();
        let list = col()
            .key("applications-list")
            .w_full()
            .gap(0.0)
            .growth(GrowthSpec::default())
            .virtual_rows(
                count,
                APPLICATIONS_ROW_HEIGHT + APPLICATIONS_SEPARATOR_HEIGHT,
                |s: &AppState, i| {
                    let key = s
                        .settings_ui
                        .applications_visible
                        .get(i)
                        .and_then(|&app_index| s.catalog.data.apps.get(app_index))
                        .map(|app| crate::model::application_control_key("row", &app.id))
                        .unwrap_or_else(|| format!("applications-row-missing-{i}"));
                    Cow::Owned(key)
                },
                move |s: &AppState, i| {
                    let Some(&app_index) = s.settings_ui.applications_visible.get(i) else {
                        return el().w_full().h(APPLICATIONS_ROW_HEIGHT);
                    };
                    let Some(app) = s.catalog.data.apps.get(app_index) else {
                        return el().w_full().h(APPLICATIONS_ROW_HEIGHT);
                    };
                    let mut cell = col().w_full().gap(0.0).child(applications_row(s, app));
                    if i + 1 < count {
                        cell = cell.child(applications_separator());
                    }
                    cell
                },
            )
            .virtual_row_heights(move |_s: &AppState, i| {
                if i + 1 < count {
                    APPLICATIONS_ROW_HEIGHT + APPLICATIONS_SEPARATOR_HEIGHT
                } else {
                    APPLICATIONS_ROW_HEIGHT
                }
            });
        card = card.child(applications_separator()).child(list);
    }

    let mut page = col()
        .key("settings-applications")
        .w_full()
        .gap(0.0)
        .child(card);
    for issue in &s.hotkeys.issues {
        page = page.child(
            text(issue.clone())
                .font(theme::style(11.5, 480.0))
                .color(theme::warning_text())
                .px(16.0)
                .pt(8.0)
                .wrap(),
        );
    }
    page
}
