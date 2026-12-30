use super::*;

pub(super) fn split_detail_pane(
    s: &AppState,
    plugin: &PluginViewState,
    entry: &PluginNavEntry,
    detail: Option<&DetailContent>,
) -> El {
    let Some(detail) = detail else {
        return col()
            .key("plugin-detail-pane")
            .w_full()
            .h_full()
            .radius(12.0)
            .fill(theme::veil(0.02))
            .border(1.0, theme::border_faint())
            .center()
            .gap(6.0)
            .child(
                text("No details")
                    .font(theme::style(12.0, 600.0))
                    .color(theme::muted()),
            )
            .child(
                text("Select an item to preview its details.")
                    .font(theme::style(10.5, 460.0))
                    .color(theme::faint()),
            );
    };
    let separate = detail.separate_boxes;
    // Focus cue, mirroring the pushed DetailView panes: the focused pane's
    // cards get a thicker accent border while the list selection dims.
    let (card_border_w, card_border) = if entry.split_detail_focused {
        (1.5, theme::alpha(theme::accent(), 0.72))
    } else {
        (1.0, theme::border_faint())
    };
    let mut content = col()
        .key("plugin-split-detail-content")
        .w_full()
        .gap(10.0)
        .pb(SCROLL_END_PAD);
    let mut has_content = false;
    if let Some(image) = &detail.image {
        let hero_label = plugin_selected_title(plugin, entry);
        content = content.child(detail_hero(s, &plugin.plugin_id, image, 152.0, &hero_label));
        has_content = true;
    }
    if !detail.metadata.is_empty() || detail.markdown.is_some() {
        // Build both blocks up front so markdown_first can order them without
        // duplicating the construction. The default keeps the historical
        // metadata-then-markdown order for existing plugins (Spotify).
        let metadata_block = if detail.metadata.is_empty() {
            None
        } else {
            let mut meta = col().w_full().gap(8.0);
            for (index, item) in detail.metadata.iter().enumerate() {
                meta = meta.child(metadata_item_el(
                    &plugin.plugin_id,
                    item,
                    format!("plugin-split-meta-{index}"),
                ));
            }
            Some(
                col()
                    .w_full()
                    .padding(11.0)
                    .gap(8.0)
                    .radius(11.0)
                    .fill(theme::veil(0.025))
                    .border(card_border_w, card_border)
                    .child(meta),
            )
        };
        let markdown_block = detail
            .markdown
            .as_ref()
            .filter(|markdown| !markdown.trim().is_empty())
            .map(|markdown| {
                let body = col()
                    .key("plugin-split-detail-markdown")
                    .w_full()
                    .child(crate::view::markdown_view(markdown));
                if separate {
                    // Its own card, so the preview and the metadata read as
                    // two separate stacked boxes rather than one embedded
                    // container.
                    col()
                        .key("plugin-split-markdown-card")
                        .w_full()
                        .padding(11.0)
                        .radius(11.0)
                        .fill(theme::veil(0.025))
                        .border(card_border_w, card_border)
                        .child(body)
                } else {
                    body
                }
            });
        let (first_block, second_block) = if detail.markdown_first {
            (markdown_block, metadata_block)
        } else {
            (metadata_block, markdown_block)
        };
        for block in [first_block, second_block].into_iter().flatten() {
            content = content.child(block);
            has_content = true;
        }
    }
    if !has_content {
        content = content.child(
            text("No details were provided for this item.")
                .font(theme::style(11.5, 480.0))
                .color(theme::muted())
                .wrap(),
        );
    }
    let mut pane = col()
        .key("plugin-detail-pane")
        .w_full()
        .h_full()
        .min_h(0.0)
        .padding(6.0);
    if !separate {
        // Legacy look: one bordered container with the blocks embedded inside.
        pane = pane
            .radius(12.0)
            .fill(theme::veil(0.018))
            .border(card_border_w, card_border);
    }
    pane = pane
        .preserve_focus_on_press(true)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.set_plugin_split_detail_focus(true, tx))
        .on_secondary_press(|s: &mut AppState, press: rune::PointerPress, tx: &mut Tx| {
            let _ = s.open_plugin_context_menu(None, press.x, press.y, tx);
        });
    pane.child({
        let scroll = col()
            .key("plugin-split-detail-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .scroll_margin(SCROLL_END_PAD)
            .on_scroll_offset_state(|s: &mut AppState, pos: ScrollPos, tx: &mut Tx| {
                if !s.update_plugin_split_detail_scroll(pos.offset[1], pos.max[1]) {
                    tx.live_only();
                }
            })
            .child(content);
        crate::view::scroll_fade_wrap(
            "plugin-split-detail-fade",
            scroll,
            entry.split_detail_scroll.fades(),
            0.05,
            0.06,
        )
    })
}

pub(super) fn detail_hero(
    s: &AppState,
    plugin_id: &str,
    icon: &IconRef,
    height: f32,
    label: &str,
) -> El {
    let radius = 12.0;
    let mut frame = el()
        .w_full()
        .h(height)
        .radius(radius)
        .clip_rounded(radius)
        .fill(theme::mix(
            theme::tile_color(&format!("{plugin_id}:{label}")),
            theme::surface_raised(),
            0.55,
        ))
        .border(1.0, theme::border_faint());
    if let Some(pixels) = artwork_pixels(s, plugin_id, &icon.source, 480, 360) {
        let art_key = format!(
            "plugin-hero-{plugin_id}-{}",
            artwork_cache_key(plugin_id, &icon.source, 480, 360)
        );
        frame = frame.child(
            el().key(art_key)
                .w_full()
                .h_full()
                .transition(crate::view::enter_anim(0.0, 0.0))
                .pixels_fit(pixels, SurfaceFit::Fill),
        );
    } else {
        let glyph = match &icon.source {
            IconSource::Emoji(emoji) => emoji.clone(),
            IconSource::Named(name) => named_glyph(name, label),
            _ => theme::monogram(label),
        };
        frame = frame.child(
            col().w_full().h_full().center().child(
                text(glyph)
                    .font(theme::style((height * 0.34).clamp(24.0, 52.0), 700.0))
                    .color(theme::ink()),
            ),
        );
    }
    frame
}

pub(super) fn metadata_item_el(plugin_id: &str, item: &MetadataItem, key: String) -> El {
    match item {
        MetadataItem::Label { title, value, tone } => col()
            .key(key)
            .w_full()
            .gap(2.0)
            .child(
                text(title.to_uppercase())
                    .font(theme::style(10.0, 640.0))
                    .color(theme::muted()),
            )
            .child(
                text(value.clone())
                    .font(theme::style(12.0, 590.0))
                    .color(tone_color(*tone))
                    .wrap(),
            ),
        MetadataItem::TagList { title, tags } => {
            let mut block = col().key(key).w_full().gap(5.0);
            if !title.trim().is_empty() {
                block = block.child(
                    text(title.to_uppercase())
                        .font(theme::style(10.0, 640.0))
                        .color(theme::muted()),
                );
            }
            let mut pills = row().w_full().gap(5.0).flex_wrap();
            for tag in tags {
                let color = tone_color(tag.tone);
                let label = tag
                    .tag
                    .clone()
                    .or_else(|| tag.text.clone())
                    .unwrap_or_default();
                if label.trim().is_empty() {
                    continue;
                }
                pills = pills.child(
                    row()
                        .h(23.0)
                        .px(8.0)
                        .radius(11.5)
                        .center()
                        .gap(4.0)
                        .fill(theme::alpha(color, 0.11))
                        .border(1.0, theme::alpha(color, 0.28))
                        .child(text(label).font(theme::style(10.0, 610.0)).color(color)),
                );
            }
            block.child(pills)
        }
        MetadataItem::Link {
            title,
            text: link_text,
            url,
        } => {
            let url_string = url.clone();
            let plugin_id_string = plugin_id.to_owned();
            let mut link = col().key(key).w_full().gap(3.0);
            if !title.trim().is_empty() {
                link = link.child(
                    text(title.to_uppercase())
                        .font(theme::style(10.0, 640.0))
                        .color(theme::muted()),
                );
            }
            link = link.child(
                row()
                    .w_full()
                    .min_h(28.0)
                    .px(8.0)
                    .gap(6.0)
                    .center_y()
                    .radius(8.0)
                    .fill(theme::alpha(theme::accent(), 0.08))
                    .border(1.0, theme::alpha(theme::accent(), 0.24))
                    .hover_fill(theme::alpha(theme::accent(), 0.14))
                    .preserve_focus_on_press(true)
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.open_plugin_uri(&plugin_id_string, &url_string, tx);
                    })
                    .child(
                        text(if link_text.trim().is_empty() {
                            url.clone()
                        } else {
                            link_text.clone()
                        })
                        .font(theme::style(10.5, 600.0))
                        .color(theme::accent_soft())
                        .min_w(0.0)
                        .truncate(),
                    )
                    .child(
                        text("↗")
                            .font(theme::style(11.0, 620.0))
                            .color(theme::accent()),
                    ),
            );
            link
        }
        MetadataItem::Separator => el().key(key).w_full().h(1.0).fill(theme::border_faint()),
    }
}

pub(super) fn detail_view_body(
    s: &AppState,
    plugin: &PluginViewState,
    entry: &PluginNavEntry,
    view: &runecall_plugin_proto::ui::DetailView,
) -> El {
    let content = &view.content;
    let mut main = col()
        .key("plugin-detail-content")
        .w_full()
        .gap(12.0)
        .pb(SCROLL_END_PAD);
    if let Some(image) = &content.image {
        main = main.child(detail_hero(s, &plugin.plugin_id, image, 166.0, &view.title));
    }
    if let Some(markdown) = &content.markdown
        && !markdown.trim().is_empty()
    {
        main = main.child(
            col()
                .key("plugin-detail-markdown")
                .w_full()
                .child(crate::view::markdown_view(markdown)),
        );
    } else {
        main = main.child(
            text("This item has no description.")
                .font(theme::style(12.0, 480.0))
                .color(theme::muted())
                .wrap(),
        );
    }
    let has_meta = !content.metadata.is_empty();
    let main_pane = col()
        .w_full()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .child(main_scroll(entry, main));
    if !has_meta {
        return col()
            .key("plugin-detail")
            .w_full()
            .h_full()
            .grow(1.0)
            .min_w(0.0)
            .min_h(0.0)
            .on_secondary_press(|s: &mut AppState, press: rune::PointerPress, tx: &mut Tx| {
                let _ = s.open_plugin_context_menu(None, press.x, press.y, tx);
            })
            .child(main_pane);
    }
    let main_focused = !entry.detail_meta_focused;
    let main_pane = main_pane
        .radius(13.0)
        .padding(4.0)
        .border(
            1.5,
            if main_focused {
                theme::alpha(theme::accent(), 0.45)
            } else {
                Color::TRANSPARENT
            },
        )
        .preserve_focus_on_press(true)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.set_plugin_detail_pane(false, tx));
    let mut meta_col = col().w_full().gap(9.0).pb(SCROLL_END_PAD);
    for (index, item) in content.metadata.iter().enumerate() {
        meta_col = meta_col.child(metadata_item_el(
            &plugin.plugin_id,
            item,
            format!("plugin-detail-meta-{index}"),
        ));
    }
    let metadata_viewport = col()
        .key("plugin-detail-meta-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .scroll_margin(SCROLL_END_PAD)
        .on_scroll_offset_state(|s: &mut AppState, pos: ScrollPos, tx: &mut Tx| {
            if !s.update_plugin_detail_meta_scroll(pos.offset[1], pos.max[1]) {
                tx.live_only();
            }
        })
        .child(meta_col);
    let metadata_scroll = crate::view::scroll_fade_wrap(
        "plugin-detail-meta-fade",
        metadata_viewport,
        entry.detail_meta_scroll.fades(),
        0.05,
        0.06,
    );
    let metadata_panel =
        col()
            .key("plugin-detail-meta")
            .w(METADATA_PANEL_WIDTH)
            .h_full()
            .min_h(0.0)
            .padding(12.0)
            .gap(8.0)
            .radius(13.0)
            .fill(theme::veil(0.03))
            .border(
                1.5,
                if entry.detail_meta_focused {
                    theme::alpha(theme::accent(), 0.72)
                } else {
                    theme::border_faint()
                },
            )
            .preserve_focus_on_press(true)
            .on_press(|s: &mut AppState, tx: &mut Tx| s.set_plugin_detail_pane(true, tx))
            .child(text("DETAILS").font(theme::style(9.5, 700.0)).color(
                if entry.detail_meta_focused {
                    selected_accent_text()
                } else {
                    theme::muted()
                },
            ))
            .child(metadata_scroll);
    row()
        .key("plugin-detail")
        .w_full()
        .h_full()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .gap(12.0)
        .on_secondary_press(|s: &mut AppState, press: rune::PointerPress, tx: &mut Tx| {
            let _ = s.open_plugin_context_menu(None, press.x, press.y, tx);
        })
        .child(main_pane)
        .child(metadata_panel)
}
