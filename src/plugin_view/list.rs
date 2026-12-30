use super::*;

pub(super) fn list_view_body(
    s: &AppState,
    plugin: &PluginViewState,
    entry: &PluginNavEntry,
    view: &ListView,
    gpu_spinner: bool,
) -> El {
    let slots = entry.list_slots();
    let total = entry.list_item_indices().len();
    let pane = if total == 0 {
        if plugin.loading || entry.auto_loading {
            let label = if entry.auto_loading {
                "Loading tracks...".to_owned()
            } else {
                format!("Loading {}...", plugin.plugin_name)
            };
            loading_state_el(s, label, gpu_spinner)
        } else {
            empty_state_el(
                s,
                &plugin.plugin_id,
                view.empty_state.as_ref(),
                "No results",
            )
        }
    } else {
        let slot_count = slots.len();
        drop(slots);
        let list = col()
            .key("plugin-list")
            .w_full()
            .pb(SCROLL_END_PAD)
            .growth(GrowthSpec::default())
            .virtual_rows(
                slot_count,
                PLUGIN_LIST_ROW_HEIGHT,
                |s: &AppState, i| {
                    let Some(entry) = s.plugins.view.as_ref().and_then(PluginViewState::top) else {
                        return Cow::Owned(format!("plugin-list-empty-{i}"));
                    };
                    let slots = entry.list_slots();
                    match slots.get(i) {
                        Some(PluginListSlot::SectionHeader { section_index, .. }) => {
                            Cow::Owned(format!("plugin-list-section-{section_index}"))
                        }
                        Some(PluginListSlot::Item { global_index, .. }) => {
                            Cow::Owned(format!("plugin-list-item-{global_index}"))
                        }
                        Some(PluginListSlot::LoadMore) => Cow::Borrowed("plugin-load-more"),
                        None => Cow::Owned(format!("plugin-list-empty-{i}")),
                    }
                },
                |s: &AppState, i| {
                    let Some(plugin) = s.plugins.view.as_ref() else {
                        return el();
                    };
                    let Some(entry) = plugin.top() else {
                        return el();
                    };
                    let View::List(view) = &entry.view else {
                        return el();
                    };
                    let slots = entry.list_slots();
                    match slots.get(i) {
                        Some(PluginListSlot::SectionHeader {
                            section_index,
                            has_subtitle,
                        }) => {
                            let Some(section) = view.sections.get(*section_index) else {
                                return el();
                            };
                            let title = section.title.as_deref().unwrap_or_default();
                            let h = if *has_subtitle {
                                PLUGIN_SECTION_HEADER_SUBTITLE_HEIGHT
                            } else {
                                PLUGIN_SECTION_HEADER_HEIGHT
                            };
                            el().w_full().h(h).child(section_header(
                                format!("plugin-list-section-{section_index}"),
                                title,
                                section.subtitle.as_deref(),
                            ))
                        }
                        Some(PluginListSlot::Item {
                            section_index,
                            item_index,
                            global_index,
                        }) => {
                            let Some(item) = view
                                .sections
                                .get(*section_index)
                                .and_then(|section| section.items.get(*item_index))
                            else {
                                return el();
                            };
                            let selected = *global_index == entry.selected_index;
                            let idx = *global_index;
                            el().w_full()
                                .pb(4.0)
                                .on_secondary_press(
                                    move |s: &mut AppState,
                                          press: rune::PointerPress,
                                          tx: &mut Tx| {
                                        let _ = s.open_plugin_context_menu(
                                            Some(idx),
                                            press.x,
                                            press.y,
                                            tx,
                                        );
                                    },
                                )
                                .child(list_row(
                                    s,
                                    &plugin.plugin_id,
                                    item,
                                    *global_index,
                                    selected,
                                ))
                        }
                        Some(PluginListSlot::LoadMore) => {
                            el().w_full().pt(4.0).child(load_more_row(
                                selected_load_more(plugin),
                                "Load more",
                                view.next_cursor.as_deref(),
                            ))
                        }
                        None => el(),
                    }
                },
            )
            .virtual_row_heights(|s: &AppState, i| {
                let Some(entry) = s.plugins.view.as_ref().and_then(PluginViewState::top) else {
                    return PLUGIN_LIST_ROW_HEIGHT;
                };
                match entry.list_slots().get(i) {
                    Some(PluginListSlot::SectionHeader {
                        has_subtitle: true, ..
                    }) => PLUGIN_SECTION_HEADER_SUBTITLE_HEIGHT,
                    Some(PluginListSlot::SectionHeader {
                        has_subtitle: false,
                        ..
                    }) => PLUGIN_SECTION_HEADER_HEIGHT,
                    Some(PluginListSlot::LoadMore) => PLUGIN_LOAD_MORE_HEIGHT,
                    _ => PLUGIN_LIST_ROW_HEIGHT,
                }
            });
        main_scroll(entry, list)
    };
    let pane = if total > 0 && entry.auto_loading {
        col()
            .w_full()
            .grow(1.0)
            .min_w(0.0)
            .min_h(0.0)
            .child(inline_auto_loading_banner(s, gpu_spinner))
            .child(pane)
    } else {
        pane
    };

    if !entry.showing_detail {
        return col()
            .w_full()
            .h_full()
            .grow(1.0)
            .min_w(0.0)
            .min_h(0.0)
            .child(pane);
    }
    let selected_detail = if plugin.selected_is_load_more() {
        None
    } else {
        plugin
            .selected_list_item()
            .and_then(|item| item.detail)
            .or_else(|| {
                plugin
                    .selected_list_item()
                    .map(|_| DetailContent::default())
            })
    };
    let detail = split_detail_pane(s, plugin, entry, selected_detail.as_ref());
    row()
        .w_full()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .gap(11.0)
        .child(col().w(SPLIT_DETAIL_WIDTH).h_full().min_h(0.0).child(pane))
        .child(el().w(1.0).h_full().fill(theme::border_faint()))
        .child(col().grow(1.0).min_w(0.0).h_full().min_h(0.0).child(detail))
}

pub(super) fn section_header(key: String, title: &str, subtitle: Option<&str>) -> El {
    let mut header = col()
        .key(key)
        .w_full()
        .pt(6.0)
        .pb(2.0)
        .px(3.0)
        .gap(1.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    text(title.to_uppercase())
                        .font(theme::style(9.5, 690.0))
                        .color(theme::muted()),
                )
                .child(el().grow(1.0).h(1.0).fill(theme::border_faint())),
        );
    if let Some(subtitle) = subtitle
        && !subtitle.trim().is_empty()
    {
        header = header.child(
            text(subtitle.to_owned())
                .font(theme::style(10.0, 460.0))
                .color(theme::faint()),
        );
    }
    header
}

pub(super) fn list_row(
    s: &AppState,
    plugin_id: &str,
    item: &ListItem,
    index: usize,
    selected: bool,
) -> El {
    // When the split detail pane holds keyboard focus, the list selection
    // dims so the focus location is obvious (mirroring the pushed
    // DetailView's focused-pane border pattern).
    let pane_focused = selected
        && s.plugins
            .view
            .as_ref()
            .and_then(|view| view.top())
            .is_some_and(|entry| entry.split_detail_focused);
    let subtitle = item
        .subtitle
        .as_deref()
        .filter(|text| !text.trim().is_empty());
    let label = match subtitle {
        Some(subtitle) => format!("{}, {subtitle}", item.title),
        None => item.title.clone(),
    };
    let mut text_col = col().grow(1.0).min_w(0.0).gap(2.0).child(
        text(item.title.clone())
            .font(theme::style(12.5, if selected { 680.0 } else { 610.0 }))
            .color(if selected {
                if pane_focused {
                    theme::mix(selected_accent_text(), theme::muted(), 0.55)
                } else {
                    selected_accent_text()
                }
            } else {
                theme::ink()
            })
            .min_w(0.0)
            .truncate(),
    );
    if let Some(subtitle) = subtitle {
        text_col = text_col.child(
            text(subtitle.to_owned())
                .font(theme::style(10.5, 460.0))
                .color(if selected {
                    theme::mix(theme::ink(), theme::muted(), 0.35)
                } else {
                    theme::muted()
                })
                .min_w(0.0)
                .truncate(),
        );
    }
    let mut content = row()
        .key(format!("plugin-list-item-{index}"))
        .role("option")
        .label(label)
        .a11y_selected(selected)
        .w_full()
        .h(58.0)
        .px(10.0)
        .py(7.0)
        .gap(11.0)
        .center_y()
        .radius(10.0)
        .fill(if selected {
            theme::alpha(theme::accent(), if pane_focused { 0.05 } else { 0.11 })
        } else {
            Color::TRANSPARENT
        })
        .border(
            1.0,
            if selected {
                theme::alpha(theme::accent(), if pane_focused { 0.18 } else { 0.42 })
            } else {
                Color::TRANSPARENT
            },
        )
        .hover_fill(if selected {
            theme::alpha(theme::accent(), if pane_focused { 0.08 } else { 0.16 })
        } else {
            theme::veil(0.05)
        })
        .preserve_focus_on_press(true)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            s.set_plugin_split_detail_focus(false, tx);
            s.activate_plugin_list_index(index, tx);
        })
        .child(el().w(3.0).h(24.0).radius(1.5).fill(if selected {
            if pane_focused {
                theme::alpha(theme::accent(), 0.35)
            } else {
                theme::accent()
            }
        } else {
            Color::TRANSPARENT
        }))
        .child(plugin_icon_el(
            s,
            plugin_id,
            item.icon.as_ref(),
            38.0,
            9.0,
            &item.title,
        ))
        .child(text_col);
    if !item.accessories.is_empty() {
        content = content.child(accessory_list(&item.accessories));
    }
    content.child(
        text("›")
            .font(theme::style(13.0, if selected { 680.0 } else { 500.0 }))
            .color(if selected {
                selected_accent_text()
            } else {
                theme::faint()
            }),
    )
}

pub(super) fn selected_load_more(plugin: &PluginViewState) -> bool {
    plugin.selected_is_load_more()
}

pub(super) fn load_more_row(selected: bool, label: &str, cursor: Option<&str>) -> El {
    let mut row_el = row()
        .key("plugin-load-more")
        .role("button")
        .label(label.to_owned())
        .w_full()
        .min_h(44.0)
        .px(12.0)
        .py(8.0)
        .gap(8.0)
        .center()
        .radius(10.0)
        .fill(if selected {
            theme::selection_tint()
        } else {
            theme::veil(0.025)
        })
        .border(
            1.0,
            if selected {
                theme::selection_border()
            } else {
                theme::border_faint()
            },
        )
        .hover_fill(theme::veil(0.06))
        .on_press(|s: &mut AppState, tx: &mut Tx| s.activate_plugin_load_more_ui(tx))
        .child(el().size(6.0, 6.0).radius(3.0).fill(theme::accent()))
        .child(
            text(label.to_owned())
                .font(theme::style(11.0, 600.0))
                .color(theme::ink()),
        );
    if let Some(cursor) = cursor {
        let short: String = cursor.chars().take(18).collect();
        row_el = row_el.child(
            text(format!("cursor {short}"))
                .font(theme::style(9.5, 480.0))
                .color(theme::muted())
                .max_w(180.0)
                .truncate(),
        );
    }
    row_el
}
