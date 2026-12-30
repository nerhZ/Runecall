use super::*;

enum GridSlot {
    SectionHeader {
        section_index: usize,
        has_subtitle: bool,
    },
    Row {
        start: usize,
        len: usize,
        has_subtitle: bool,
    },
    LoadMore,
}

fn grid_slot_count(view: &GridView, entry: &PluginNavEntry, columns: usize) -> usize {
    let ranges = entry.grid_section_ranges();
    let mut count = 0usize;
    for &(section_index, _, item_count) in ranges.iter() {
        let Some(section) = view.sections.get(section_index) else {
            continue;
        };
        if section
            .title
            .as_deref()
            .is_some_and(|title| !title.trim().is_empty())
        {
            count += 1;
        }
        count += item_count.div_ceil(columns);
    }
    if view.has_more {
        count += 1;
    }
    count
}

fn grid_slot_at(
    view: &GridView,
    entry: &PluginNavEntry,
    columns: usize,
    target: usize,
) -> Option<GridSlot> {
    let indices = entry.grid_item_indices();
    let ranges = entry.grid_section_ranges();
    let mut cursor = 0usize;
    for &(section_index, start, item_count) in ranges.iter() {
        let Some(section) = view.sections.get(section_index) else {
            continue;
        };
        if section
            .title
            .as_deref()
            .is_some_and(|title| !title.trim().is_empty())
        {
            if cursor == target {
                let has_subtitle = section
                    .subtitle
                    .as_deref()
                    .is_some_and(|subtitle| !subtitle.trim().is_empty());
                return Some(GridSlot::SectionHeader {
                    section_index,
                    has_subtitle,
                });
            }
            cursor += 1;
        }
        let rows = item_count.div_ceil(columns);
        if target < cursor + rows {
            let row_offset = target - cursor;
            let row_start = start + row_offset * columns;
            let row_end = (row_start + columns).min(start + item_count);
            let len = row_end.saturating_sub(row_start);
            let has_subtitle = indices[row_start..row_end].iter().any(|&(s_idx, i_idx)| {
                view.sections
                    .get(s_idx)
                    .and_then(|s| s.items.get(i_idx))
                    .and_then(|item| item.subtitle.as_deref())
                    .is_some_and(|subtitle| !subtitle.trim().is_empty())
            });
            return Some(GridSlot::Row {
                start: row_start,
                len,
                has_subtitle,
            });
        }
        cursor += rows;
    }
    if view.has_more && cursor == target {
        return Some(GridSlot::LoadMore);
    }
    None
}

pub(super) fn grid_view_body(
    s: &AppState,
    plugin: &PluginViewState,
    entry: &PluginNavEntry,
    view: &GridView,
    gpu_spinner: bool,
) -> El {
    let total = entry.grid_item_indices().len();
    let pane = if total == 0 {
        if plugin.loading || entry.auto_loading {
            loading_state_el(s, format!("Loading {}...", plugin.plugin_name), gpu_spinner)
        } else {
            empty_state_el(
                s,
                &plugin.plugin_id,
                view.empty_state.as_ref(),
                "No results",
            )
        }
    } else {
        let columns = crate::plugins::ui_state::effective_grid_columns(view.columns);
        let gap = if columns >= 6 { 8.0 } else { 10.0 };
        let mut pane_width = if entry.showing_detail {
            960.0 - 28.0 - 11.0 - 1.0 - SPLIT_DETAIL_WIDTH * 0.82
        } else {
            960.0 - 28.0
        };
        if plugin.action_panel_open {
            pane_width = (pane_width - (ACTION_DRAWER_WIDTH + 10.0)).max(200.0);
        }
        let tile_width =
            ((pane_width - gap * (columns.saturating_sub(1) as f32)) / columns as f32).max(84.0);
        let image_width = (tile_width - 10.0).max(68.0);
        let image_height = match view.aspect {
            GridAspect::Square => image_width,
            GridAspect::Portrait2x3 => image_width * 1.5,
            GridAspect::Landscape16x9 => image_width * 9.0 / 16.0,
        }
        .clamp(76.0, 240.0);
        let scale = f32::from(theme::font_scale_percent()) / 100.0;
        let header_h = (8.0 + 9.5 * scale * 1.25).ceil();
        let header_sub_h = (8.0 + 9.5 * scale * 1.25 + 1.0 + 10.0 * scale * 1.25).ceil();
        let title_h = (11.5 * scale * 1.25).ceil();
        let subtitle_extra_h = (1.0 + 10.0 * scale * 1.25).ceil();
        let base_tile_row_h = image_height + 10.0 + 4.0 + 7.0 + title_h + 2.0;
        let load_more_row_h = image_height + 10.0 + 4.0 + 7.0 + (10.0 * scale * 1.25).ceil() + 2.0;
        let slot_count = grid_slot_count(view, entry, columns);
        let grid = col()
            .key("plugin-grid")
            .w_full()
            .pb(SCROLL_END_PAD)
            .growth(GrowthSpec::default())
            .virtual_rows(
                slot_count,
                base_tile_row_h + subtitle_extra_h + gap,
                move |s: &AppState, i| {
                    let Some(entry) = s.plugins.view.as_ref().and_then(PluginViewState::top) else {
                        return Cow::Owned(format!("plugin-grid-empty-{i}"));
                    };
                    let View::Grid(view) = &entry.view else {
                        return Cow::Owned(format!("plugin-grid-empty-{i}"));
                    };
                    match grid_slot_at(view, entry, columns, i) {
                        Some(GridSlot::SectionHeader { section_index, .. }) => {
                            Cow::Owned(format!("plugin-grid-section-{section_index}"))
                        }
                        Some(GridSlot::Row { start, .. }) => {
                            Cow::Owned(format!("plugin-grid-row-{start}"))
                        }
                        Some(GridSlot::LoadMore) => Cow::Borrowed("plugin-grid-load-more"),
                        None => Cow::Owned(format!("plugin-grid-missing-{i}")),
                    }
                },
                move |s: &AppState, i| {
                    let Some(plugin) = s.plugins.view.as_ref() else {
                        return el();
                    };
                    let Some(entry) = plugin.top() else {
                        return el();
                    };
                    let View::Grid(view) = &entry.view else {
                        return el();
                    };
                    let is_last = i + 1 >= slot_count;
                    let pad_b = if is_last { 0.0 } else { gap };
                    match grid_slot_at(view, entry, columns, i) {
                        Some(GridSlot::SectionHeader {
                            section_index,
                            has_subtitle,
                        }) => {
                            let Some(section) = view.sections.get(section_index) else {
                                return el();
                            };
                            let title = section.title.as_deref().unwrap_or_default();
                            let h = if has_subtitle { header_sub_h } else { header_h };
                            el().w_full().h(h + pad_b).pb(pad_b).child(section_header(
                                format!("plugin-grid-section-inner-{section_index}"),
                                title,
                                section.subtitle.as_deref(),
                            ))
                        }
                        Some(GridSlot::Row { start, len, .. }) => {
                            let indices = entry.grid_item_indices();
                            let mut grid_row = row().w_full().gap(gap).pb(pad_b);
                            for offset in 0..len {
                                let global_index = start + offset;
                                let Some(&(s_idx, i_idx)) = indices.get(global_index) else {
                                    continue;
                                };
                                let Some(item) = view
                                    .sections
                                    .get(s_idx)
                                    .and_then(|section| section.items.get(i_idx))
                                else {
                                    continue;
                                };
                                let selected = global_index == entry.selected_index;
                                grid_row = grid_row.child(grid_tile(
                                    s,
                                    &plugin.plugin_id,
                                    item,
                                    global_index,
                                    selected,
                                    image_height,
                                    view.fit,
                                ));
                            }
                            for _ in len..columns {
                                grid_row = grid_row.child(el().grow(1.0).min_w(0.0));
                            }
                            grid_row
                        }
                        Some(GridSlot::LoadMore) => {
                            let mut grid_row = row().w_full().gap(gap).pb(pad_b);
                            grid_row = grid_row.child(grid_load_more_tile(
                                selected_load_more(plugin),
                                image_height,
                            ));
                            for _ in 1..columns {
                                grid_row = grid_row.child(el().grow(1.0).min_w(0.0));
                            }
                            grid_row
                        }
                        None => el(),
                    }
                },
            )
            .virtual_row_heights(move |s: &AppState, i| {
                let Some(entry) = s.plugins.view.as_ref().and_then(PluginViewState::top) else {
                    return base_tile_row_h;
                };
                let View::Grid(view) = &entry.view else {
                    return base_tile_row_h;
                };
                let is_last = i + 1 >= slot_count;
                let pad_b = if is_last { 0.0 } else { gap };
                match grid_slot_at(view, entry, columns, i) {
                    Some(GridSlot::SectionHeader {
                        has_subtitle: true, ..
                    }) => header_sub_h + pad_b,
                    Some(GridSlot::SectionHeader {
                        has_subtitle: false,
                        ..
                    }) => header_h + pad_b,
                    Some(GridSlot::Row { has_subtitle, .. }) => {
                        base_tile_row_h + if has_subtitle { subtitle_extra_h } else { 0.0 } + pad_b
                    }
                    Some(GridSlot::LoadMore) => load_more_row_h + pad_b,
                    None => base_tile_row_h,
                }
            });
        main_scroll(entry, grid)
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
    let default_detail = DetailContent::default();
    let selected_detail = if plugin.selected_is_load_more() {
        None
    } else {
        plugin
            .selected_grid_item_ref()
            .map(|item| item.detail.as_ref().unwrap_or(&default_detail))
    };
    let detail = split_detail_pane(s, plugin, entry, selected_detail);
    row()
        .w_full()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .gap(11.0)
        .child(col().grow(1.0).min_w(0.0).h_full().min_h(0.0).child(pane))
        .child(el().w(1.0).h_full().fill(theme::border_faint()))
        .child(
            col()
                .w(SPLIT_DETAIL_WIDTH * 0.82)
                .h_full()
                .min_h(0.0)
                .child(detail),
        )
}

pub(super) fn grid_surface_fit(fit: ImageFit) -> SurfaceFit {
    // Rune names object-fit: cover as `Fill` and object-fit: contain as `Fit`.
    match fit {
        ImageFit::Cover => SurfaceFit::Fill,
        ImageFit::Contain => SurfaceFit::Fit,
    }
}

pub(super) fn grid_tile(
    s: &AppState,
    plugin_id: &str,
    item: &GridItem,
    index: usize,
    selected: bool,
    image_height: f32,
    fit: ImageFit,
) -> El {
    let radius = 10.0;
    let mut image = el()
        .w_full()
        .h(image_height)
        .radius(radius)
        .clip_rounded(radius)
        .fill(theme::mix(
            theme::tile_color(&format!("{plugin_id}:{}", item.id)),
            theme::surface_raised(),
            0.52,
        ))
        .border(
            1.0,
            if selected {
                theme::alpha(theme::accent(), 0.45)
            } else {
                theme::border_faint()
            },
        );
    if let Some((key, pixels)) = artwork_pixels(s, plugin_id, &item.image.source, 240, 360) {
        let art_key = format!("plugin-art-{plugin_id}-{key}");
        image = image.child(
            el().key(art_key)
                .w_full()
                .h_full()
                .transition(crate::view::enter_anim(0.0, 0.0))
                .pixels_fit(pixels, grid_surface_fit(fit)),
        );
    } else if let IconSource::Emoji(emoji) = &item.image.source {
        image = image.child(
            col().w_full().h_full().center().child(
                text(emoji.clone())
                    .font(theme::style((image_height * 0.3).clamp(26.0, 48.0), 500.0))
                    .color(theme::ink()),
            ),
        );
    } else {
        let glyph = match &item.image.source {
            IconSource::Named(name) => named_glyph(name, &item.title),
            _ => theme::monogram(&item.title),
        };
        image = image.child(
            col()
                .w_full()
                .h_full()
                .center()
                .gap(4.0)
                .child(
                    text(glyph)
                        .font(theme::style((image_height * 0.24).clamp(20.0, 40.0), 720.0))
                        .color(theme::ink()),
                )
                .child(
                    text(item.title.clone())
                        .font(theme::style(9.5, 560.0))
                        .color(theme::muted())
                        .max_w(120.0)
                        .truncate(),
                ),
        );
    }
    if let Some(badge) = &item.badge {
        let color = tone_color(badge.tone);
        let badge_label = badge
            .text
            .clone()
            .or_else(|| badge.tag.clone())
            .unwrap_or_default();
        if !badge_label.is_empty() {
            image = image.child(
                row()
                    .key("item-badge")
                    .pin(None, Some(8.0), Some(8.0), None)
                    .h(20.0)
                    .px(7.0)
                    .radius(6.0)
                    .center()
                    .fill(theme::alpha(theme::dialog_fill(), 0.86))
                    .border(1.0, theme::alpha(color, 0.42))
                    .child(
                        text(badge_label)
                            .font(theme::style(9.5, 660.0))
                            .color(color),
                    ),
            );
        }
    }
    // Build the caption column with an optional subtitle line.
    let caption = col().w_full().gap(1.0).px(2.0).pb(2.0).child(
        text(item.title.clone())
            .font(theme::style(11.5, if selected { 690.0 } else { 610.0 }))
            .color(if selected {
                selected_accent_text()
            } else {
                theme::ink()
            })
            .truncate(),
    );
    let caption = if let Some(subtitle) = &item.subtitle
        && !subtitle.trim().is_empty()
    {
        caption.child(
            text(subtitle.clone())
                .font(theme::style(10.0, 460.0))
                .color(if selected {
                    theme::mix(theme::ink(), theme::muted(), 0.35)
                } else {
                    theme::muted()
                })
                .truncate(),
        )
    } else {
        caption
    };
    col()
        .key(format!("plugin-grid-item-{index}"))
        .role("option")
        .label(match &item.subtitle {
            Some(subtitle) => format!("{}, {subtitle}", item.title),
            None => item.title.clone(),
        })
        .a11y_selected(selected)
        .grow(1.0)
        .min_w(0.0)
        .gap(7.0)
        .padding(5.0)
        .radius(12.0)
        .fill(if selected {
            theme::alpha(theme::accent(), 0.15)
        } else {
            Color::TRANSPARENT
        })
        .border(
            2.0,
            if selected {
                theme::accent()
            } else {
                Color::TRANSPARENT
            },
        )
        .hover_fill(if selected {
            theme::alpha(theme::accent(), 0.20)
        } else {
            theme::veil(0.05)
        })
        .preserve_focus_on_press(true)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            s.activate_plugin_grid_index(index, tx);
        })
        .on_secondary_press(
            move |s: &mut AppState, press: rune::PointerPress, tx: &mut Tx| {
                let _ = s.open_plugin_context_menu(Some(index), press.x, press.y, tx);
            },
        )
        .child(image)
        .child(caption)
}

pub(super) fn grid_load_more_tile(selected: bool, image_height: f32) -> El {
    col()
        .key("plugin-load-more")
        .role("button")
        .label("Load more")
        .grow(1.0)
        .min_w(0.0)
        .gap(7.0)
        .padding(5.0)
        .radius(12.0)
        .fill(if selected {
            theme::alpha(theme::accent(), 0.15)
        } else {
            Color::TRANSPARENT
        })
        .border(
            2.0,
            if selected {
                theme::accent()
            } else {
                Color::TRANSPARENT
            },
        )
        .hover_fill(if selected {
            theme::alpha(theme::accent(), 0.20)
        } else {
            theme::veil(0.05)
        })
        .on_press(|s: &mut AppState, tx: &mut Tx| s.activate_plugin_load_more_ui(tx))
        .child(
            col()
                .w_full()
                .h(image_height)
                .radius(10.0)
                .fill(theme::veil(0.025))
                .border(1.0, theme::border_soft())
                .center()
                .gap(6.0)
                .child(
                    row()
                        .size(32.0, 32.0)
                        .radius(16.0)
                        .fill(theme::alpha(theme::accent(), 0.12))
                        .border(1.0, theme::alpha(theme::accent(), 0.32))
                        .center()
                        .child(
                            text("+")
                                .font(theme::style(16.0, 540.0))
                                .color(theme::accent_soft()),
                        ),
                )
                .child(
                    text("Load more")
                        .font(theme::style(11.5, 610.0))
                        .color(theme::ink()),
                ),
        )
        .child(
            text("More results")
                .font(theme::style(10.0, 480.0))
                .color(theme::muted())
                .px(2.0)
                .pb(2.0),
        )
}
