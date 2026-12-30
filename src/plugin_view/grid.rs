use super::*;

pub(super) fn grid_view_body(
    s: &AppState,
    plugin: &PluginViewState,
    entry: &PluginNavEntry,
    view: &GridView,
    gpu_spinner: bool,
) -> El {
    let sections = plugin.filtered_grid_items();
    let total: usize = sections.iter().map(|section| section.items.len()).sum();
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
        let mut grid = col()
            .key("plugin-grid")
            .w_full()
            .gap(gap)
            .pb(SCROLL_END_PAD);
        let mut global_index = 0usize;
        for (section_index, section) in sections.iter().enumerate() {
            if let Some(title) = &section.title
                && !title.trim().is_empty()
            {
                grid = grid.child(section_header(
                    format!("plugin-grid-section-{section_index}"),
                    title,
                    section.subtitle.as_deref(),
                ));
            }
            for chunk in section.items.chunks(columns) {
                let mut grid_row = row().w_full().gap(gap);
                for item in chunk {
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
                    global_index += 1;
                }
                for _ in chunk.len()..columns {
                    grid_row = grid_row.child(el().grow(1.0).min_w(0.0));
                }
                grid = grid.child(grid_row);
            }
        }
        if view.has_more {
            let mut grid_row = row().w_full().gap(gap);
            grid_row = grid_row.child(grid_load_more_tile(
                selected_load_more(plugin),
                image_height,
            ));
            for _ in 1..columns {
                grid_row = grid_row.child(el().grow(1.0).min_w(0.0));
            }
            grid = grid.child(grid_row);
        }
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
    let selected_detail = if plugin.selected_is_load_more() {
        None
    } else {
        plugin
            .selected_grid_item()
            .and_then(|item| item.detail)
            .or_else(|| {
                plugin
                    .selected_grid_item()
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
    if let Some(pixels) = artwork_pixels(s, plugin_id, &item.image.source, 240, 360) {
        let art_key = format!(
            "plugin-art-{plugin_id}-{}",
            artwork_cache_key(plugin_id, &item.image.source, 240, 360)
        );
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
