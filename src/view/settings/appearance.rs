use super::*;

pub(super) fn settings_appearance_tab(s: &AppState) -> El {
    use crate::theme::ThemePreset;
    let current = ThemePreset::from_key(&s.settings.theme);
    let light_theme = theme::theme_is_light();
    let mut theme_grid = row().w_full().gap(10.0).flex_wrap();
    for preset in ThemePreset::ALL {
        let key = preset.key();
        theme_grid = theme_grid.child(
            theme_preset_card(preset, current == preset)
                .on_press(move |s: &mut AppState, tx: &mut Tx| s.set_theme_preset(key, tx)),
        );
    }
    col()
        .key("settings-appearance")
        .w_full()
        .gap(0.0)
        .growth(GrowthSpec::default())
        .virtualize(190.0)
        .child(section_label("Theme").key("appearance-label-theme"))
        .child(settings_card(
            "appearance-theme-card",
            vec![
                text("Themes change the full palette: surfaces, borders, text, and highlights. Paper, Blush, and Frutiger Aero are the light themes; Frutiger Aero adds animated water, bubbles, and greenery, while dark themes support Acrylic.")
                    .font(theme::style(12.0, 450.0).lh(17.0))
                    .color(theme::muted())
                    .wrap()
                    .px(16.0)
                    .py(12.0),
                theme_grid.px(16.0).py(12.0),
            ],
        ))
        .child(section_label("Panel").key("appearance-label-panel"))
        .child(settings_card(
            "appearance-panel-card",
            vec![
                settings_toggle_row(
                    "toggle-acrylic-material",
                    "Translucent material (Acrylic)",
                    if light_theme {
                        "Light themes always use a solid tint. Switch to a dark theme to use the Windows 11 popover material."
                    } else {
                        "Use the Windows 11 popover material behind the panel and HUD. Light themes always use a solid tint."
                    },
                    !light_theme && s.settings.acrylic_material,
                    |s, tx| s.toggle_acrylic_material(tx),
                ),
                row()
                    .w_full()
                    .gap(10.0)
                    .px(16.0)
                    .py(12.0)
                    .flex_wrap()
                    .child(appearance_number_field(
                        s,
                        crate::app::AppearanceField::PanelOpacity,
                        "appearance-panel-opacity",
                        "appearance-panel-opacity-input",
                        "Panel opacity",
                    ))
                    .child(appearance_number_field(
                        s,
                        crate::app::AppearanceField::FontScale,
                        "appearance-font-scale",
                        "appearance-font-scale-input",
                        "Font scale",
                    ))
                    .child(settings_action_button(
                        "appearance-defaults",
                        "Defaults",
                        false,
                        |s, tx| s.reset_appearance_sizes(tx),
                    )),
                text("Select a percentage to edit it: typing replaces the whole value, then Enter locks it in. Opacity clamps to 60 to 100% and font scale to 80 to 120%. Defaults restores 92% and 100%.")
                    .font(theme::style(12.0, 450.0).lh(17.0))
                    .color(theme::muted())
                    .wrap()
                    .px(16.0)
                    .py(12.0),
            ],
        ))
}

fn appearance_number_field(
    s: &AppState,
    field: crate::app::AppearanceField,
    key: &'static str,
    input_key: &'static str,
    label: &'static str,
) -> El {
    let draft = match field {
        crate::app::AppearanceField::PanelOpacity => &s.appearance.opacity_draft,
        crate::app::AppearanceField::FontScale => &s.appearance.font_scale_draft,
    };
    let focused = draft.focused || s.appearance_field_active(field);
    let accent = theme::accent_soft();
    let input = text_input(draft, theme::style(13.0, 660.0))
        .key(input_key)
        .label(format!("{label} percentage"))
        .single_line()
        .w(38.0)
        .h(24.0)
        .align(Align::Center)
        .align_y(Align::Center)
        .color(theme::ink())
        .placeholder("0", theme::faint())
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .select_all_on_focus(true)
        .on_edit(move |s: &mut AppState| match field {
            crate::app::AppearanceField::PanelOpacity => &mut s.appearance.opacity_draft,
            crate::app::AppearanceField::FontScale => &mut s.appearance.font_scale_draft,
        })
        .on_focus_change(move |s: &mut AppState, focused, tx: &mut Tx| {
            s.appearance_focus_changed(field, focused, tx)
        })
        .on_input_change(move |s: &mut AppState, _tx: &mut Tx| s.appearance_draft_changed(field))
        .on_input_selection(move |s: &mut AppState, _tx: &mut Tx| {
            s.appearance_selection_changed(field)
        })
        .on_input_key(move |s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            s.handle_appearance_number_key(field, ev, tx)
        })
        .on_submit(move |s: &mut AppState, tx: &mut Tx| s.commit_appearance_field(field, tx));
    // Keep the hint slot a fixed width so entering edit mode never shifts the row.
    row()
        .key(key)
        .h(38.0)
        .px(10.0)
        .gap(8.0)
        .center_y()
        .radius(9.0)
        .fill(if focused {
            theme::alpha(theme::accent(), 0.11)
        } else {
            theme::veil(0.045)
        })
        .border(
            if focused { 1.5 } else { 1.0 },
            if focused {
                theme::alpha(theme::accent(), 0.62)
            } else {
                theme::border_soft()
            },
        )
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(crate::ui_icons::icon(
                    "keyboard",
                    14.0,
                    if focused { accent } else { theme::faint() },
                ))
                .child(
                    text(label.to_owned())
                        .font(theme::style(12.5, if focused { 640.0 } else { 560.0 }))
                        .color(theme::ink()),
                ),
        )
        .child(
            row()
                .h(28.0)
                .px(6.0)
                .gap(2.0)
                .center_y()
                .radius(7.0)
                .fill(theme::surface_raised())
                .border(
                    1.0,
                    if focused {
                        theme::alpha(theme::accent(), 0.72)
                    } else {
                        theme::selection_border()
                    },
                )
                .child(input)
                .child(
                    text("%".to_owned())
                        .font(theme::style(11.5, 620.0))
                        .color(if focused { accent } else { theme::muted() }),
                ),
        )
        .child(
            row()
                .w(98.0)
                .h(21.0)
                .px(6.0)
                .gap(4.0)
                .center_y()
                .radius(5.0)
                .fill(if focused {
                    theme::alpha(theme::accent(), 0.14)
                } else {
                    Color::TRANSPARENT
                })
                .border(
                    1.0,
                    if focused {
                        theme::alpha(theme::accent(), 0.32)
                    } else {
                        Color::TRANSPARENT
                    },
                )
                .child(el().w(1.5).h(10.0).radius(0.75).fill(if focused {
                    accent
                } else {
                    theme::faint()
                }))
                .child(
                    text(if focused {
                        "Type to replace"
                    } else {
                        "Click to edit"
                    })
                    .font(theme::style(10.0, 600.0))
                    .color(if focused { accent } else { theme::muted() }),
                ),
        )
}

fn theme_preset_card(preset: crate::theme::ThemePreset, selected: bool) -> El {
    let palette = preset.palette();
    let accent = palette.accent;
    let fill = if selected {
        theme::alpha(accent, 0.12)
    } else {
        theme::veil(0.035)
    };
    let border = if selected {
        theme::alpha(accent, 0.62)
    } else {
        theme::border_soft()
    };
    let hover = if selected {
        theme::alpha(accent, 0.20)
    } else {
        theme::veil(0.08)
    };
    let panel_preview = Color {
        r: palette.panel.r,
        g: palette.panel.g,
        b: palette.panel.b,
        a: 1.0,
    };
    col()
        .key(format!("appearance-theme-{}", preset.key()))
        .role("button")
        .label(format!(
            "{} theme{}",
            preset.label(),
            if preset.is_light() { " (light)" } else { "" }
        ))
        .a11y_selected(selected)
        .focusable(true)
        .w(115.0)
        .padding(10.0)
        .gap(6.0)
        .radius(11.0)
        .fill(fill)
        .border(1.0, border)
        .hover_fill(hover)
        .focus_border(theme::alpha(theme::accent(), 0.72))
        .motion(spring_or_none(theme::CARD_MOTION))
        .child(
            row()
                .w_full()
                .h(34.0)
                .padding(6.0)
                .gap(6.0)
                .center_y()
                .radius(8.0)
                .fill(panel_preview)
                .border(1.0, palette.border_soft)
                .child(el().size(10.0, 10.0).radius(5.0).fill(accent))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(3.0)
                        .child(
                            el().w_full()
                                .h(3.0)
                                .radius(1.5)
                                .fill(theme::alpha(palette.ink, 0.85)),
                        )
                        .child(
                            el().w_full()
                                .h(3.0)
                                .radius(1.5)
                                .fill(theme::alpha(palette.muted, 0.75)),
                        ),
                ),
        )
        .child(
            text(preset.label())
                .font(theme::style(12.5, 650.0))
                .color(if selected {
                    theme::accent_soft()
                } else {
                    theme::ink()
                }),
        )
        .child(
            text(preset.description())
                .font(theme::style(10.0, 450.0).lh(13.0))
                .color(theme::muted())
                .wrap(),
        )
}
