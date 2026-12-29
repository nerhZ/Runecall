use super::*;

pub(super) fn form_view_body(
    s: &AppState,
    _plugin: &PluginViewState,
    entry: &PluginNavEntry,
    view: &runecall_plugin_proto::ui::FormView,
) -> El {
    let mut form = col()
        .key("plugin-form")
        .w_full()
        .gap(10.0)
        .pb(SCROLL_END_PAD);
    if view.fields.is_empty() {
        form = form.child(
            col().w_full().padding(18.0).center().child(
                text("This form has no fields.")
                    .font(theme::style(12.0, 520.0))
                    .color(theme::muted()),
            ),
        );
    }
    for (index, field) in view.fields.iter().enumerate() {
        form = form.child(form_field_el(s, field, index, entry));
    }
    let submit_label = if view.submit_label.trim().is_empty() {
        "Submit"
    } else {
        &view.submit_label
    };
    let submit = row()
        .key("plugin-form-submit")
        .role("button")
        .label(submit_label.to_owned())
        .focusable(true)
        .h(40.0)
        .px(18.0)
        .gap(8.0)
        .center_y()
        .radius(10.0)
        .fill(theme::alpha(theme::green(), 0.14))
        .border(1.0, theme::alpha(theme::green(), 0.4))
        .hover_fill(theme::alpha(theme::green(), 0.2))
        .preserve_focus_on_press(true)
        .on_key(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            if matches!(ev.key, Key::Enter) || matches!(&ev.key, Key::Text(t) if t == " ") {
                s.submit_plugin_form_ui(tx);
                return true;
            }
            false
        })
        .on_press(|s: &mut AppState, tx: &mut Tx| s.submit_plugin_form_ui(tx))
        .child(
            text(submit_label.to_owned())
                .font(theme::style(12.5, 650.0))
                .color(theme::green_soft()),
        )
        .child(
            row()
                .h(20.0)
                .px(6.0)
                .radius(5.0)
                .center()
                .fill(theme::veil(0.05))
                .border(1.0, theme::border_faint())
                .child(
                    text("Ctrl+Enter")
                        .font(theme::style(9.0, 560.0))
                        .color(theme::muted()),
                ),
        );
    let quick_actions: Vec<Action> = view
        .actions
        .as_ref()
        .into_iter()
        .flat_map(|panel| panel.sections.iter())
        .flat_map(|section| section.actions.iter())
        .filter(|action| {
            action.confirm.is_none()
                && action.tone != Tone::Danger
                && !matches!(action.kind, ActionKind::SubmitForm)
        })
        .take(3)
        .cloned()
        .collect();
    let mut action_row = row().w_full().gap(8.0).center_y().flex_wrap().child(submit);
    for action in &quick_actions {
        action_row = action_row.child(form_quick_action_button(action));
    }
    if quick_actions.is_empty() {
        action_row = action_row.child(
            text("Fields marked * are required")
                .font(theme::style(10.0, 460.0))
                .color(theme::faint()),
        );
        form = form.child(action_row);
    } else {
        form = form.child(action_row).child(
            text("Fields marked * are required")
                .font(theme::style(10.0, 460.0))
                .color(theme::faint()),
        );
    }
    col()
        .key("plugin-form-view")
        .directional_focus()
        .w_full()
        .h_full()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .child(main_scroll(entry, form))
}

pub(super) fn form_quick_action_button(action: &Action) -> El {
    let is_accent = action.tone == Tone::Accent;
    let is_link = matches!(action.kind, ActionKind::OpenUri { .. });
    let fill = if is_accent {
        theme::alpha(theme::accent(), 0.12)
    } else {
        theme::veil(0.04)
    };
    let border = if is_accent {
        theme::alpha(theme::accent(), 0.36)
    } else {
        theme::border_soft()
    };
    let text_color = if is_accent {
        theme::accent_soft()
    } else {
        theme::ink()
    };
    let key_action = action.clone();
    let press_action = action.clone();
    let mut button = row()
        .key(format!("plugin-form-action-{}", action.id))
        .role("button")
        .label(action.title.clone())
        .focusable(true)
        .h(40.0)
        .px(13.0)
        .gap(6.0)
        .center_y()
        .radius(10.0)
        .fill(fill)
        .border(1.0, border)
        .hover_fill(theme::veil(0.08))
        .preserve_focus_on_press(true)
        .on_key(move |s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            if matches!(ev.key, Key::Enter) || matches!(&ev.key, Key::Text(t) if t == " ") {
                s.invoke_plugin_form_action(key_action.clone(), tx);
                return true;
            }
            false
        })
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            s.invoke_plugin_form_action(press_action.clone(), tx);
        })
        .child(
            text(action.title.clone())
                .font(theme::style(12.0, 580.0))
                .color(text_color),
        );
    if is_link {
        button = button.child(
            text("↗")
                .font(theme::style(11.0, 620.0))
                .color(if is_accent {
                    theme::accent()
                } else {
                    theme::muted()
                }),
        );
    }
    button
}

pub(super) fn form_field_el(
    s: &AppState,
    field: &FormField,
    index: usize,
    entry: &PluginNavEntry,
) -> El {
    let mut block = col()
        .key(format!("plugin-form-field-{}", field.id))
        .w_full()
        .gap(5.0)
        .padding(11.0)
        .radius(11.0)
        .fill(
            if entry.form_focus_index == index && field.error.is_some() {
                theme::alpha(theme::rose(), 0.06)
            } else {
                theme::veil(0.018)
            },
        )
        .border(
            1.0,
            if field.error.is_some() {
                theme::alpha(theme::rose(), 0.4)
            } else {
                theme::border_faint()
            },
        );
    let mut label_row = row().w_full().gap(4.0).center_y().child(
        text(field.label.clone())
            .font(theme::style(12.0, 620.0))
            .color(theme::ink()),
    );
    if field.required {
        label_row = label_row.child(
            text("*")
                .font(theme::style(12.0, 700.0))
                .color(theme::rose()),
        );
    }
    block = block.child(label_row);
    if let Some(description) = &field.description
        && !description.trim().is_empty()
    {
        block = block.child(
            text(description.clone())
                .font(theme::style(10.5, 460.0))
                .color(theme::muted())
                .wrap(),
        );
    }
    block = block.child(form_control_el(s, field));
    if let Some(error) = &field.error {
        block = block.child(
            row()
                .key(format!("plugin-form-error-{}", field.id))
                .w_full()
                .min_h(28.0)
                .px(9.0)
                .py(6.0)
                .gap(7.0)
                .center_y()
                .radius(8.0)
                .fill(theme::alpha(theme::rose(), 0.12))
                .border(1.0, theme::alpha(theme::rose(), 0.32))
                .child(
                    text("!")
                        .font(theme::style(10.5, 760.0))
                        .color(theme::error_text()),
                )
                .child(
                    text(error.clone())
                        .font(theme::style(10.5, 560.0))
                        .color(theme::error_text())
                        .wrap(),
                ),
        );
    }
    block
}

pub(super) fn input_box(height: f32, error: bool) -> El {
    row()
        .w_full()
        .min_h(height)
        .px(11.0)
        .py(9.0)
        .center_y()
        .radius(9.0)
        .fill(theme::inset_tint())
        .border(
            1.0,
            if error {
                theme::alpha(theme::rose(), 0.45)
            } else {
                theme::border_soft()
            },
        )
}

pub(super) fn input_text(value: &str, placeholder: Option<&str>, masked: bool, error: bool) -> El {
    if masked {
        if value.is_empty() {
            return text(placeholder.unwrap_or("Enter a value...").to_owned())
                .font(theme::style(12.0, 480.0))
                .color(theme::faint());
        }
        let count = value.chars().count().min(28);
        return text("•".repeat(count))
            .font(theme::style(13.0, 640.0))
            .color(theme::ink());
    }
    if value.is_empty() {
        let _ = error;
        return text(placeholder.unwrap_or("Start typing...").to_owned())
            .font(theme::style(12.0, 460.0))
            .color(theme::faint());
    }
    text(value.to_owned())
        .font(theme::style(12.0, 500.0))
        .color(theme::ink())
        .wrap()
}

pub(super) fn on_plugin_form_input_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let ctrl = ev.mods.ctrl || ev.mods.cmd;
    if ev.key == Key::Escape {
        s.handle_escape(tx);
        return true;
    }
    if ctrl && !ev.mods.shift && matches!(&ev.key, Key::Command('k')) {
        s.toggle_plugin_action_panel(tx);
        return true;
    }
    if ctrl && !ev.mods.shift && matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("k")) {
        s.toggle_plugin_action_panel(tx);
        return true;
    }
    if ctrl && !ev.mods.shift && ev.key == Key::Enter {
        s.submit_plugin_form_ui(tx);
        return true;
    }
    false
}

pub(super) fn plugin_form_text_input(
    s: &AppState,
    field: &FormField,
    placeholder: Option<&str>,
    error: bool,
    multiline: bool,
    secure: bool,
) -> El {
    let Some(edit) = s
        .plugins
        .view
        .as_ref()
        .and_then(|view| view.form_edits.get(&field.id))
    else {
        let value = match &field.kind {
            FormFieldKind::Text { value, .. }
            | FormFieldKind::Password { value, .. }
            | FormFieldKind::TextArea { value, .. } => value.as_str(),
            _ => "",
        };
        let fallback = input_text(value, placeholder, secure, error);
        return if multiline {
            input_box(88.0, error).items_start().child(fallback)
        } else {
            input_box(38.0, error).child(fallback)
        };
    };
    let edit_id = field.id.clone();
    let change_id = field.id.clone();
    let placeholder = placeholder
        .filter(|text| !text.trim().is_empty())
        .unwrap_or("")
        .to_owned();
    let mut input = text_input(edit, theme::style(12.0, 500.0))
        .key(format!("plugin-form-input-{}", field.id))
        .label(field.label.clone())
        .grow(1.0)
        .min_w(0.0)
        .color(theme::ink())
        .placeholder(placeholder, theme::faint())
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit_opt(move |s: &mut AppState| {
            s.plugins
                .view
                .as_mut()
                .and_then(|view| view.form_edits.get_mut(&edit_id))
        })
        .on_input_change(move |s: &mut AppState, tx: &mut Tx| {
            s.on_plugin_form_field_changed(&change_id, tx);
        })
        .on_input_key(on_plugin_form_input_key);
    if secure {
        input = input.secure();
    }
    if !multiline {
        input = input.single_line();
    }
    if multiline {
        let input = input.min_h(64.0).w_full();
        return input_box(88.0, error).items_start().child(input);
    }
    input_box(38.0, error).child(input)
}

pub(super) fn form_control_el(s: &AppState, field: &FormField) -> El {
    let error = field.error.is_some();
    match &field.kind {
        FormFieldKind::Text { placeholder, .. } => {
            plugin_form_text_input(s, field, placeholder.as_deref(), error, false, false)
        }
        FormFieldKind::Password { placeholder, .. } => {
            plugin_form_text_input(s, field, placeholder.as_deref(), error, false, true)
        }
        FormFieldKind::TextArea { placeholder, .. } => {
            plugin_form_text_input(s, field, placeholder.as_deref(), error, true, false)
        }
        FormFieldKind::Checkbox {
            value,
            checkbox_label,
        } => {
            let field_id = field.id.clone();
            let key_field_id = field.id.clone();
            let label_text = checkbox_label
                .clone()
                .filter(|label| !label.trim().is_empty())
                .unwrap_or_else(|| field.label.clone());
            row()
                .key(format!("plugin-form-check-{}", field.id))
                .role("checkbox")
                .label(label_text.clone())
                .focusable(true)
                .a11y_selected(*value)
                .w_full()
                .min_h(34.0)
                .px(4.0)
                .gap(9.0)
                .center_y()
                .radius(8.0)
                .preserve_focus_on_press(true)
                .on_key(move |s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
                    if matches!(ev.key, Key::Enter) || matches!(&ev.key, Key::Text(t) if t == " ") {
                        s.toggle_plugin_form_checkbox(&key_field_id, tx);
                        return true;
                    }
                    false
                })
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.toggle_plugin_form_checkbox(&field_id, tx);
                })
                .child(
                    row()
                        .size(19.0, 19.0)
                        .radius(5.0)
                        .center()
                        .fill(if *value {
                            theme::accent()
                        } else {
                            theme::veil(0.04)
                        })
                        .border(
                            1.0,
                            if *value {
                                theme::accent()
                            } else if error {
                                theme::alpha(theme::rose(), 0.55)
                            } else {
                                theme::border_soft()
                            },
                        )
                        .child(
                            text(if *value { "✓" } else { "" })
                                .font(theme::style(11.0, 760.0))
                                .color(theme::panel_solid()),
                        ),
                )
                .child(
                    text(label_text)
                        .font(theme::style(11.5, 500.0))
                        .color(theme::ink()),
                )
        }
        FormFieldKind::Dropdown { value, options } => {
            let selected_label = value
                .as_deref()
                .and_then(|current| {
                    options
                        .iter()
                        .find(|option| option.id == current)
                        .map(|option| option.label.clone())
                })
                .or_else(|| options.first().map(|option| option.label.clone()))
                .unwrap_or_else(|| "Select an option".to_owned());
            let field_id = field.id.clone();
            let key_field_id = field.id.clone();
            input_box(38.0, error)
                .key(format!("plugin-form-drop-{}", field.id))
                .role("combobox")
                .label(field.label.clone())
                .focusable(true)
                .justify_between()
                .preserve_focus_on_press(true)
                .on_key(
                    move |s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| match &ev.key {
                        Key::Enter | Key::Right | Key::Down => {
                            s.cycle_plugin_form_dropdown(&key_field_id, 1, tx);
                            true
                        }
                        Key::Text(t) if t == " " => {
                            s.cycle_plugin_form_dropdown(&key_field_id, 1, tx);
                            true
                        }
                        Key::Left | Key::Up => {
                            s.cycle_plugin_form_dropdown(&key_field_id, -1, tx);
                            true
                        }
                        _ => false,
                    },
                )
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.cycle_plugin_form_dropdown(&field_id, 1, tx);
                })
                .child(
                    text(selected_label)
                        .font(theme::style(12.0, 520.0))
                        .color(if options.is_empty() {
                            theme::faint()
                        } else {
                            theme::ink()
                        })
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(
                    text("▾")
                        .font(theme::style(11.0, 600.0))
                        .color(theme::muted())
                        .shrink_by(0.0),
                )
        }
    }
}
