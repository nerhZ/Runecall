use super::*;

pub(super) fn plugin_selected_title(plugin: &PluginViewState, entry: &PluginNavEntry) -> String {
    if let Some(item) = plugin.selected_list_item_ref() {
        return item.title.clone();
    }
    if let Some(item) = plugin.selected_grid_item_ref() {
        return item.title.clone();
    }
    entry_view_title(&entry.view).to_owned()
}

pub(super) fn action_drawer(s: &AppState, plugin: &PluginViewState, entry: &PluginNavEntry) -> El {
    let rows = plugin.flattened_actions();
    let selected_title = plugin_selected_title(plugin, entry);
    let mut list = col().w_full().gap(2.0).pb(SCROLL_END_PAD);
    let mut last_section: Option<&str> = None;
    for (index, row_data) in rows.iter().enumerate() {
        let section = row_data.section_title.as_deref();
        if section.is_some() && section != last_section {
            list = list.child(
                text(section.unwrap_or_default().to_uppercase())
                    .font(theme::style(9.5, 690.0))
                    .color(theme::muted())
                    .pt(6.0)
                    .pb(2.0)
                    .px(6.0),
            );
            last_section = section;
        }
        let selected = index == plugin.action_panel_index;
        let action = &row_data.action;
        let color = tone_color(action.tone);
        let mut action_row = row()
            .key(format!("plugin-action-{index}"))
            .role("menuitem")
            .label(action.title.clone())
            .a11y_selected(selected)
            .w_full()
            .min_h(34.0)
            .px(8.0)
            .py(5.0)
            .gap(8.0)
            .center_y()
            .radius(8.0)
            .fill(if selected {
                theme::selection_tint()
            } else {
                Color::TRANSPARENT
            })
            .border(
                1.0,
                if selected {
                    theme::selection_border()
                } else {
                    Color::TRANSPARENT
                },
            )
            .hover_fill(theme::veil(0.05))
            .preserve_focus_on_press(true)
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                s.activate_plugin_drawer_index(index, tx);
            })
            .child(plugin_icon_el(
                s,
                &plugin.plugin_id,
                action.icon.as_ref(),
                20.0,
                5.0,
                &action.title,
            ))
            .child(
                text(action.title.clone())
                    .font(theme::style(11.0, 570.0))
                    .color(if action.tone == Tone::Danger {
                        theme::error_text()
                    } else {
                        color
                    })
                    .min_w(0.0)
                    .truncate(),
            )
            .child(el().grow(1.0));
        if action.confirm.is_some() {
            action_row = action_row.child(
                text("!")
                    .font(theme::style(10.0, 720.0))
                    .color(theme::amber()),
            );
        }
        if let Some(shortcut) = &action.shortcut {
            action_row = action_row.child(
                row()
                    .h(19.0)
                    .px(5.0)
                    .radius(5.0)
                    .center()
                    .fill(theme::veil(0.04))
                    .border(1.0, theme::border_faint())
                    .child(
                        text(shortcut.clone())
                            .font(theme::style(9.5, 580.0))
                            .color(theme::muted()),
                    ),
            );
        }
        list = list.child(action_row);
    }
    if rows.is_empty() {
        list = list.child(
            text("No actions available")
                .font(theme::style(10.5, 480.0))
                .color(theme::muted())
                .padding(8.0),
        );
    }
    let scroll = col()
        .key("plugin-action-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .scroll_margin(SCROLL_END_PAD)
        .on_scroll_offset_state(|s: &mut AppState, pos: ScrollPos, tx: &mut Tx| {
            if !s.update_plugin_action_scroll(pos.offset[1], pos.max[1]) {
                tx.live_only();
            }
        })
        .child(list);
    col()
        .key("plugin-action-drawer")
        .focusable(true)
        .w(ACTION_DRAWER_WIDTH)
        .h_full()
        .min_h(0.0)
        .padding(11.0)
        .gap(6.0)
        .radius(14.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .child(
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .child(
                    text("PLUGIN ACTIONS")
                        .font(theme::style(9.5, 700.0))
                        .color(theme::muted()),
                )
                .child(el().grow(1.0))
                .child(
                    row()
                        .h(20.0)
                        .px(6.0)
                        .radius(5.0)
                        .center()
                        .fill(theme::veil(0.04))
                        .border(1.0, theme::border_faint())
                        .child(
                            text("Ctrl+K")
                                .font(theme::style(9.5, 560.0))
                                .color(theme::muted()),
                        ),
                ),
        )
        .child(
            text(selected_title)
                .font(theme::style(12.5, 640.0))
                .color(theme::ink())
                .truncate(),
        )
        .child(el().w_full().h(1.0).fill(theme::border_faint()))
        .child(crate::view::scroll_fade_wrap(
            "plugin-action-fade",
            scroll,
            plugin.action_panel_scroll_fades,
            0.05,
            0.06,
        ))
}

pub(crate) fn plugin_context_menu_overlay(s: &AppState) -> Option<El> {
    if s.overlays.modal.is_open() || s.overlays.subview != Some(crate::model::SubView::Plugin) {
        return None;
    }
    let plugin = s.plugins.view.as_ref()?;
    if plugin.pending_confirm.is_some() {
        return None;
    }
    let menu = plugin.context_menu?;
    let rows = plugin.flattened_actions();
    if rows.is_empty() {
        return None;
    }

    let mut content_h = 0.0;
    let mut last_section: Option<&str> = None;
    let mut first_entry = true;
    for row_data in &rows {
        let section = row_data.section_title.as_deref();
        if section.is_some() && section != last_section {
            if !first_entry {
                content_h += crate::view::CONTEXT_MENU_ITEM_GAP
                    + crate::view::CONTEXT_MENU_SEP_H
                    + crate::view::CONTEXT_MENU_ITEM_GAP;
            }
            content_h += crate::view::CONTEXT_MENU_SECTION_H + crate::view::CONTEXT_MENU_ITEM_GAP;
            last_section = section;
        } else if !first_entry {
            content_h += crate::view::CONTEXT_MENU_ITEM_GAP;
        }
        content_h += crate::view::CONTEXT_MENU_ITEM_H;
        first_entry = false;
    }
    let border_pad = crate::view::CONTEXT_MENU_PAD * 2.0 + 2.0;
    let total_h = content_h + border_pad;
    let max_h = crate::view::CONTEXT_MENU_MAX_H.min(
        (theme::WINDOW_SIZE.1 - 2.0 * crate::view::CONTEXT_MENU_MARGIN)
            .max(crate::view::CONTEXT_MENU_ITEM_H),
    );
    let overflows = total_h > max_h;
    let menu_h = total_h.min(max_h);

    let mut list = col()
        .key("plugin-ctx-items")
        .w_full()
        .gap(crate::view::CONTEXT_MENU_ITEM_GAP);
    if overflows {
        list = list.pb(SCROLL_END_PAD);
    }
    let mut last_section: Option<&str> = None;
    for (index, row_data) in rows.iter().enumerate() {
        let section = row_data.section_title.as_deref();
        if section.is_some() && section != last_section {
            if index > 0 {
                list = list.child(crate::view::context_menu_divider(format!(
                    "plugin-ctx-sep-{index}"
                )));
            }
            list = list.child(
                row()
                    .w_full()
                    .h(crate::view::CONTEXT_MENU_SECTION_H)
                    .px(9.0)
                    .center_y()
                    .child(
                        text(section.unwrap_or_default().to_uppercase())
                            .font(theme::style(9.0, 690.0))
                            .color(theme::muted())
                            .truncate(),
                    ),
            );
            last_section = section;
        }
        let selected = index == menu.selected;
        let action = &row_data.action;
        let danger = action.tone == Tone::Danger;
        let fg = if danger {
            theme::error_text()
        } else if selected {
            theme::selected_ink()
        } else {
            tone_color(action.tone)
        };
        let fill = if selected {
            if danger {
                theme::alpha(theme::rose(), 0.14)
            } else {
                theme::selection_tint()
            }
        } else {
            Color::TRANSPARENT
        };
        let border = if selected {
            if danger {
                theme::alpha(theme::rose(), 0.34)
            } else {
                theme::selection_border()
            }
        } else {
            Color::TRANSPARENT
        };
        let mut action_row = row()
            .key(format!("plugin-ctx-{index}"))
            .role("menuitem")
            .label(action.title.clone())
            .a11y_selected(selected)
            .w_full()
            .h(crate::view::CONTEXT_MENU_ITEM_H)
            .px(8.0)
            .gap(8.0)
            .center_y()
            .radius(6.5)
            .fill(fill)
            .border(1.0, border)
            .motion(crate::view::spring_or_none(theme::ROW_MOTION))
            .preserve_focus_on_press(true)
            .on_hover(move |s: &mut AppState| s.hover_plugin_context_menu(index))
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                s.activate_plugin_context_menu_index(index, tx);
            })
            .child(plugin_icon_el(
                s,
                &plugin.plugin_id,
                action.icon.as_ref(),
                18.0,
                4.5,
                &action.title,
            ))
            .child(
                text(action.title.clone())
                    .font(theme::style(12.0, 520.0))
                    .color(fg)
                    .min_w(0.0)
                    .grow(1.0)
                    .truncate(),
            );
        if action.confirm.is_some() {
            action_row = action_row.child(
                text("!")
                    .font(theme::style(10.0, 720.0))
                    .color(theme::amber())
                    .shrink_by(0.0),
            );
        }
        if let Some(shortcut) = &action.shortcut {
            action_row = action_row.child(
                text(shortcut.clone())
                    .font(theme::style(10.0, 560.0))
                    .color(if selected {
                        theme::keycap_text()
                    } else {
                        theme::muted()
                    })
                    .shrink_by(0.0),
            );
        }
        list = list.child(action_row);
    }

    let content = if overflows {
        let scroll = col()
            .key("plugin-ctx-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .scroll_margin(SCROLL_END_PAD)
            .on_scroll_offset_state(|s: &mut AppState, pos: ScrollPos, tx: &mut Tx| {
                if !s.update_plugin_context_menu_scroll(pos.offset[1], pos.max[1]) {
                    tx.live_only();
                }
            })
            .child(list);
        crate::view::scroll_fade_wrap(
            "plugin-ctx-fade",
            scroll,
            plugin.context_menu_scroll_fades,
            0.06,
            0.08,
        )
    } else {
        list
    };

    let active_descendant =
        (menu.selected < rows.len()).then(|| format!("plugin-ctx-{}", menu.selected));
    Some(crate::view::context_menu_shell(
        crate::view::ContextMenuShellSpec {
            scrim_key: "plugin-context-menu-scrim",
            menu_key: "plugin-context-menu",
            label: "Plugin Actions",
            active_descendant,
            anchor: (menu.x, menu.y),
            menu_h,
        },
        content,
        |s: &mut AppState, tx: &mut Tx| s.close_plugin_context_menu(tx),
        |s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| s.handle_plugin_key(ev, tx),
    ))
}

pub(crate) fn plugin_confirm_overlay(s: &AppState) -> Option<El> {
    let plugin = s.plugins.view.as_ref()?;
    let pending = plugin.pending_confirm.as_ref()?;
    let dialog = &pending.dialog;
    Some(confirm_modal(dialog, pending.focus_cancel))
}

pub(super) fn confirm_modal(dialog: &ConfirmDialog, focus_cancel: bool) -> El {
    let accent = if dialog.destructive {
        theme::rose()
    } else {
        theme::accent()
    };
    let cancel = dialog_button(
        "plugin-confirm-cancel",
        &dialog.cancel_label,
        false,
        false,
        focus_cancel,
    )
    .on_key(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| s.handle_plugin_key(ev, tx))
    .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_plugin_confirm(tx));
    let confirm = dialog_button(
        "plugin-confirm-ok",
        &dialog.confirm_label,
        true,
        dialog.destructive,
        !focus_cancel,
    )
    .autofocus()
    .on_key(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| s.handle_plugin_key(ev, tx))
    .on_press(|s: &mut AppState, tx: &mut Tx| s.confirm_plugin_confirm(tx));
    let body = dialog
        .message
        .clone()
        .filter(|message| !message.trim().is_empty())
        .unwrap_or_else(|| "Run this plugin action?".to_owned());
    let dialog_el = col()
        .key("plugin-confirm-dialog")
        .role("dialog")
        .label(dialog.title.clone())
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| {
            s.cancel_plugin_confirm(tx)
        })
        .on_key(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| s.handle_plugin_key(ev, tx))
        .directional_focus()
        .w(384.0)
        .padding(20.0)
        .gap(12.0)
        .radius(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(18.0, 54.0, theme::shadow())
        .child(
            row()
                .gap(10.0)
                .center_y()
                .child(
                    row()
                        .size(30.0, 30.0)
                        .radius(9.0)
                        .fill(theme::alpha(accent, 0.18))
                        .border(1.0, theme::alpha(accent, 0.38))
                        .center()
                        .child(
                            text(if dialog.destructive { "!" } else { "?" })
                                .font(theme::style(14.0, 740.0))
                                .color(accent),
                        ),
                )
                .child(
                    text(dialog.title.clone())
                        .font(theme::style(16.0, 660.0))
                        .color(theme::ink())
                        .min_w(0.0)
                        .truncate(),
                ),
        )
        .child(
            text(body)
                .font(theme::style(12.0, 460.0))
                .color(theme::muted())
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(el().grow(1.0))
                .child(cancel)
                .child(confirm),
        );
    el().key("plugin-confirm-scrim")
        .pin(
            Some(theme::PANEL_INSET),
            Some(theme::PANEL_INSET),
            Some(theme::PANEL_INSET),
            Some(theme::PANEL_INSET),
        )
        .radius(theme::CARD_RADIUS)
        .continuous_corners()
        .backdrop_blur(8.0)
        .fill(theme::scrim())
        .center()
        .child(dialog_el)
}

pub(super) fn dialog_button(
    key: &'static str,
    label: &str,
    primary: bool,
    destructive: bool,
    focused: bool,
) -> El {
    let (fill, border, text_color) = if primary && destructive {
        (
            theme::alpha(theme::rose(), 0.16),
            if focused {
                theme::rose()
            } else {
                theme::alpha(theme::rose(), 0.45)
            },
            theme::error_text(),
        )
    } else if primary {
        (
            theme::alpha(theme::green(), 0.14),
            if focused {
                theme::green_soft()
            } else {
                theme::alpha(theme::green(), 0.4)
            },
            theme::green_soft(),
        )
    } else {
        (
            if focused {
                theme::veil(0.08)
            } else {
                theme::veil(0.045)
            },
            if focused {
                theme::accent()
            } else {
                theme::border_soft()
            },
            theme::ink(),
        )
    };
    row()
        .key(key)
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .h(34.0)
        .px(13.0)
        .center()
        .radius(9.0)
        .fill(fill)
        .border(if focused { 2.0 } else { 1.0 }, border)
        .preserve_focus_on_press(true)
        .child(
            text(label.to_owned())
                .font(theme::style(11.5, 620.0))
                .color(text_color),
        )
}
