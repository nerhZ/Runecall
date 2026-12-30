use super::*;

const EMOJI_MENU_ITEM_HEIGHT: f32 = 28.0;
const EMOJI_MENU_GAP: f32 = 3.0;
const EMOJI_MENU_PADDING: f32 = 8.0;

fn emoji_menu_height(s: &AppState, menu: crate::emoji::EmojiDropdown) -> f32 {
    let count = s.emoji_menu_option_count(menu) as f32;
    let items = count * EMOJI_MENU_ITEM_HEIGHT + (count - 1.0).max(0.0) * EMOJI_MENU_GAP;
    items + EMOJI_MENU_PADDING * 2.0
}

fn emoji_tone_glyph(tone: u8) -> &'static str {
    crate::emoji::item_by_id("1f44b")
        .map(|item| crate::emoji::resolve_skin_tone(item, tone.min(5)).ch)
        .unwrap_or("\u{1f44b}")
}

fn emoji_menu_option(
    key: String,
    glyph: Option<&'static str>,
    label: String,
    active: bool,
    highlighted: bool,
    index: usize,
) -> El {
    let mut item = row()
        .key(key)
        .role("option")
        .label(label.clone())
        .a11y_selected(highlighted)
        .focusable(true)
        .w_full()
        .h(EMOJI_MENU_ITEM_HEIGHT)
        .px(10.0)
        .gap(8.0)
        .radius(7.0)
        .center_y()
        .fill(if highlighted {
            theme::alpha(theme::accent(), 0.16)
        } else if active {
            theme::veil(0.045)
        } else {
            Color::TRANSPARENT
        })
        .border(
            1.0,
            if highlighted {
                theme::selection_border()
            } else {
                Color::TRANSPARENT
            },
        )
        .preserve_focus_on_press(true)
        .on_hover(move |s: &mut AppState| s.hover_emoji_menu(index))
        .on_press(move |s: &mut AppState, tx: &mut Tx| s.select_emoji_menu_option(index, tx));
    if let Some(glyph) = glyph {
        item = item.child(
            text(glyph)
                .font(theme::style(15.0, 400.0))
                .color(theme::ink()),
        );
    }
    item.child(
        text(label)
            .font(theme::style(11.5, if active { 620.0 } else { 500.0 }))
            .color(if active {
                theme::accent_soft()
            } else {
                theme::ink()
            })
            .grow(1.0)
            .min_w(0.0)
            .truncate(),
    )
    .child(
        text(if active { "Current" } else { "" })
            .font(theme::style(9.5, 650.0))
            .color(theme::accent_soft()),
    )
}

fn emoji_dropdown_menu(s: &AppState, menu: crate::emoji::EmojiDropdown) -> El {
    let mut panel = col()
        .key(match menu {
            crate::emoji::EmojiDropdown::Category => "emoji-category-menu",
            crate::emoji::EmojiDropdown::Tone => "emoji-tone-menu",
        })
        .role("listbox")
        .label(match menu {
            crate::emoji::EmojiDropdown::Category => "Filter categories",
            crate::emoji::EmojiDropdown::Tone => "Skin tone",
        })
        .w(match menu {
            crate::emoji::EmojiDropdown::Category => 280.0,
            crate::emoji::EmojiDropdown::Tone => 230.0,
        })
        .h(emoji_menu_height(s, menu))
        .shrink_by(0.0)
        .padding(EMOJI_MENU_PADDING)
        .gap(EMOJI_MENU_GAP)
        .radius(10.0)
        .fill(theme::settings_card_fill())
        .border(1.0, theme::settings_card_border());
    match menu {
        crate::emoji::EmojiDropdown::Category => match s.search.emoji_tab {
            crate::emoji::EmojiTab::Emoji => {
                for (index, category) in crate::emoji::EmojiCategory::ALL_FILTERS
                    .into_iter()
                    .enumerate()
                {
                    panel = panel.child(emoji_menu_option(
                        format!("emoji-category-{}", category.index()),
                        None,
                        category.label().to_owned(),
                        s.search.emoji_category == category,
                        index == s.search.emoji_menu_index,
                        index,
                    ));
                }
            }
            crate::emoji::EmojiTab::Emoticons => {
                for (index, category) in crate::kaomoji::EmoticonCategory::ALL
                    .into_iter()
                    .enumerate()
                {
                    panel = panel.child(emoji_menu_option(
                        format!("emoticon-category-{}", category.index()),
                        None,
                        category.label().to_owned(),
                        s.search.emoticon_category == category,
                        index == s.search.emoji_menu_index,
                        index,
                    ));
                }
            }
        },
        crate::emoji::EmojiDropdown::Tone => {
            for (index, tone) in crate::emoji::TONE_OPTIONS.into_iter().enumerate() {
                panel = panel.child(emoji_menu_option(
                    format!("emoji-tone-{tone}"),
                    Some(emoji_tone_glyph(tone)),
                    crate::emoji::tone_label(tone).to_owned(),
                    s.local.emoji_skin_tone == tone,
                    index == s.search.emoji_menu_index,
                    index,
                ));
            }
        }
    }
    panel
}

pub(super) fn emoji_dropdown_overlay(s: &AppState) -> Option<El> {
    if s.overlays.modal.is_open() || s.overlays.subview.is_some() || s.search.scope != Scope::Emoji
    {
        return None;
    }
    let menu = s.search.emoji_menu?;
    let anchor = match menu {
        crate::emoji::EmojiDropdown::Category => "emoji-category-button",
        crate::emoji::EmojiDropdown::Tone => "emoji-tone-button",
    };
    Some(
        emoji_dropdown_menu(s, menu)
            .anchored(anchor, rune::Side::Bottom, rune::Align::End, 6.0)
            .anchored_margin(4.0)
            .anchored_round(),
    )
}

pub(super) fn emoji_picker_view(s: &AppState) -> El {
    let mut pane = col()
        .key("emoji-picker")
        .w_full()
        .h_full()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .gap(0.0);
    let count = s.search.results.len();
    let is_emoticons = s.search.emoji_tab == crate::emoji::EmojiTab::Emoticons;
    let tone_open = s.emoji_dropdown_open(crate::emoji::EmojiDropdown::Tone);
    let category_open = s.emoji_dropdown_open(crate::emoji::EmojiDropdown::Category);
    let tab_pill = |key: &'static str, label: &'static str, tab: crate::emoji::EmojiTab| {
        let active = s.search.emoji_tab == tab;
        row()
            .key(key)
            .role("tab")
            .label(label)
            .a11y_selected(active)
            .focusable(true)
            .h(28.0)
            .px(10.0)
            .radius(7.0)
            .center()
            .fill(if active {
                theme::tab_active_fill()
            } else {
                Color::TRANSPARENT
            })
            .border(
                1.0,
                if active {
                    theme::tab_active_border()
                } else {
                    Color::TRANSPARENT
                },
            )
            .hover_fill(theme::veil(0.07))
            .preserve_focus_on_press(true)
            .on_press(move |s: &mut AppState, tx: &mut Tx| s.set_emoji_tab(tab, tx))
            .child(
                text(label)
                    .font(theme::style(11.5, if active { 620.0 } else { 520.0 }))
                    .color(if active { theme::ink() } else { theme::muted() }),
            )
    };
    let tabs = row()
        .key("emoji-mode-tabs")
        .role("tablist")
        .label("Picker mode")
        .gap(2.0)
        .padding(2.0)
        .radius(9.0)
        .fill(theme::veil(0.04))
        .border(1.0, theme::border_faint())
        // Roving arrow-key group so Left/Right move between the mode pills once one is
        // focused (same pattern as the Settings plugin subtabs); perpendicular arrows stay
        // unconsumed for outer handlers.
        .focus_group()
        .focus_group_axis(FocusGroupAxis::Horizontal)
        .focus_group_wrap(false)
        .child(tab_pill(
            "emoji-tab-emoji",
            "Emoji",
            crate::emoji::EmojiTab::Emoji,
        ))
        .child(tab_pill(
            "emoji-tab-emoticons",
            "Emoticons",
            crate::emoji::EmojiTab::Emoticons,
        ));
    let mut toolbar = row()
        .key("emoji-toolbar")
        .w_full()
        .h(44.0)
        .shrink_by(0.0)
        .px(14.0)
        .gap(8.0)
        .center_y()
        .child(tabs)
        .child(
            text(format!(
                "{} {}",
                crate::model::format_count(count),
                if is_emoticons { "emoticons" } else { "emoji" }
            ))
            .font(theme::style(11.0, 500.0))
            .color(theme::faint())
            .grow(1.0)
            .min_w(0.0)
            .truncate(),
        );
    if !is_emoticons {
        toolbar = toolbar.child(
            row()
                .key("emoji-tone-button")
                .role("button")
                .label(format!(
                    "Filter skin tone: {}",
                    crate::emoji::tone_label(s.local.emoji_skin_tone)
                ))
                .focusable(true)
                .h(32.0)
                .px(10.0)
                .gap(8.0)
                .radius(8.0)
                .center_y()
                .fill(if tone_open {
                    theme::alpha(theme::accent(), 0.12)
                } else {
                    theme::veil(0.045)
                })
                .border(
                    1.0,
                    if tone_open {
                        theme::selection_border()
                    } else {
                        theme::border_soft()
                    },
                )
                .hover_fill(if tone_open {
                    theme::alpha(theme::accent(), 0.14)
                } else {
                    theme::veil(0.08)
                })
                .focus_border(theme::alpha(theme::accent(), 0.66))
                .no_focus_ring()
                .preserve_focus_on_press(true)
                .on_press(|s: &mut AppState, tx: &mut Tx| {
                    s.toggle_emoji_dropdown(crate::emoji::EmojiDropdown::Tone, tx)
                })
                .child(
                    text(emoji_tone_glyph(s.local.emoji_skin_tone))
                        .font(theme::style(15.0, 400.0))
                        .color(theme::ink()),
                )
                .child(
                    text(crate::emoji::tone_label(s.local.emoji_skin_tone))
                        .font(theme::style(11.5, 560.0))
                        .color(theme::ink()),
                )
                .child(
                    text("v")
                        .font(theme::style(9.0, 650.0))
                        .color(theme::faint()),
                ),
        );
    }
    let category_label = if is_emoticons {
        s.search.emoticon_category.label()
    } else {
        s.search.emoji_category.label()
    };
    toolbar = toolbar.child(
        row()
            .key("emoji-category-button")
            .role("button")
            .label(format!("Filter category: {category_label}"))
            .focusable(true)
            .h(32.0)
            .px(10.0)
            .gap(8.0)
            .radius(8.0)
            .center_y()
            .fill(if category_open {
                theme::alpha(theme::accent(), 0.12)
            } else {
                theme::veil(0.045)
            })
            .border(
                1.0,
                if category_open {
                    theme::selection_border()
                } else {
                    theme::border_soft()
                },
            )
            .hover_fill(if category_open {
                theme::alpha(theme::accent(), 0.14)
            } else {
                theme::veil(0.08)
            })
            .focus_border(theme::alpha(theme::accent(), 0.66))
            .no_focus_ring()
            .preserve_focus_on_press(true)
            .on_press(|s: &mut AppState, tx: &mut Tx| {
                s.toggle_emoji_dropdown(crate::emoji::EmojiDropdown::Category, tx)
            })
            .child(crate::ui_icons::icon("grid", 14.0, theme::muted()))
            .child(
                text(category_label)
                    .font(theme::style(11.5, 560.0))
                    .color(theme::ink()),
            )
            .child(
                text("v")
                    .font(theme::style(9.0, 650.0))
                    .color(theme::faint()),
            ),
    );
    pane = pane.child(toolbar);

    if s.search.results.is_empty() {
        pane = pane.child(
            col()
                .key("emoji-empty")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .center()
                .gap(8.0)
                .child(
                    el().size(42.0, 42.0)
                        .radius(12.0)
                        .fill(theme::inset_tint())
                        .border(1.0, theme::border_soft())
                        .center()
                        .child(
                            text("?")
                                .font(theme::style(17.0, 700.0))
                                .color(theme::iris_soft()),
                        ),
                )
                .child(
                    text(if is_emoticons {
                        "No matching emoticons"
                    } else {
                        "No matching emoji"
                    })
                    .font(theme::style(16.0, 650.0))
                    .color(theme::ink()),
                )
                .child(
                    text("Try a different search or category.")
                        .font(theme::style(12.0, 450.0))
                        .color(theme::muted()),
                ),
        );
        return pane;
    }

    let total = s.search.results.len();
    let pinned = s.emoji_pinned_count();
    let cols = s.emoji_grid_columns();
    let tile_h = if is_emoticons {
        crate::emoji::EMOTICON_TILE_HEIGHT
    } else {
        crate::emoji::GRID_TILE_HEIGHT
    };
    let row_count = crate::emoji::grid_row_count(total, pinned, cols);
    // Keyed per tab+category so a switch remounts the grid cleanly instead of reusing elements
    // across the 9-column emoji and 3-column emoticon geometries. The switch itself is landed
    // instantly by the tab/category handlers (tx.instant): the two layouts share no geometry,
    // so animating between them only superimposes two unrelated grids.
    let grid_page_key = format!(
        "emoji-grid-{}-{}",
        if is_emoticons { "emoticons" } else { "emoji" },
        if is_emoticons {
            s.search.emoticon_category.index()
        } else {
            s.search.emoji_category.index()
        },
    );
    let list = col()
        .key(grid_page_key)
        .w_full()
        .role("listbox")
        .label(if is_emoticons { "Emoticons" } else { "Emoji" })
        .growth(GrowthSpec::default())
        .virtual_rows(
            row_count,
            tile_h,
            |_s: &AppState, i| Cow::Owned(format!("emoji-grid-row-{i}")),
            |s: &AppState, i| emoji_grid_row_view(s, i),
        )
        .virtual_row_heights(|s: &AppState, i| {
            let cols = s.emoji_grid_columns();
            let tile_h = if s.search.emoji_tab == crate::emoji::EmojiTab::Emoticons {
                crate::emoji::EMOTICON_TILE_HEIGHT
            } else {
                crate::emoji::GRID_TILE_HEIGHT
            };
            if crate::emoji::grid_row_at(s.search.results.len(), s.emoji_pinned_count(), cols, i)
                .is_some_and(|row| row.header.is_some())
            {
                crate::emoji::GRID_HEADER_HEIGHT
            } else {
                tile_h
            }
        });
    let overflow = content_overflows(s);
    let scroll = col()
        .key("emoji-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(6.0)
        .scroll(ScrollSpec::default())
        .scroll_margin(SCROLL_END_PAD)
        .on_scroll_offset_state(|s: &mut AppState, pos: ScrollPos, tx: &mut Tx| {
            if !s
                .scroll
                .list
                .update(pos.offset[1], pos.max[1], pos.viewport[1])
            {
                tx.live_only();
            }
        })
        .child(list);
    let mut wrap = col().w_full().grow(1.0).min_w(0.0).min_h(0.0).child(scroll);
    let top_fade = if overflow && s.scroll.list.fades().top {
        0.05
    } else {
        0.0
    };
    let bottom_fade = if overflow && (!s.scroll.list.measured() || s.scroll.list.fades().bottom) {
        0.07
    } else {
        0.0
    };
    if top_fade > 0.0 || bottom_fade > 0.0 {
        wrap = wrap.mask_fade_y(top_fade, bottom_fade);
    }
    let mut area = row()
        .key("emoji-grid-area")
        .w_full()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .child(wrap);
    if overflow {
        area = area.child(list_scrollbar(s));
    }
    pane = pane.child(area);
    pane
}

fn emoji_grid_row_view(s: &AppState, row_index: usize) -> El {
    let total = s.search.results.len();
    let pinned = s.emoji_pinned_count();
    let is_emoticons = s.search.emoji_tab == crate::emoji::EmojiTab::Emoticons;
    let cols = s.emoji_grid_columns();
    let tile_h = if is_emoticons {
        crate::emoji::EMOTICON_TILE_HEIGHT
    } else {
        crate::emoji::GRID_TILE_HEIGHT
    };
    let Some(layout_row) = crate::emoji::grid_row_at(total, pinned, cols, row_index) else {
        return el().h(tile_h);
    };
    if let Some(header) = layout_row.header {
        let label = match header {
            crate::emoji::EmojiGridHeader::Pinned => "Pinned".to_owned(),
            crate::emoji::EmojiGridHeader::Results => {
                if s.search.query.text.trim().is_empty() {
                    if is_emoticons {
                        s.search.emoticon_category.label().to_owned()
                    } else {
                        s.search.emoji_category.label().to_owned()
                    }
                } else {
                    "Results".to_owned()
                }
            }
        };
        return row()
            .key(format!("emoji-grid-header-{row_index}"))
            .w_full()
            .h(crate::emoji::GRID_HEADER_HEIGHT)
            .px(10.0)
            .center_y()
            .role("heading")
            .label(label.clone())
            .child(
                text(label)
                    .font(theme::style(10.5, 620.0))
                    .color(theme::faint()),
            );
    }
    let mut grid_row = row()
        .key(format!("emoji-grid-cells-{row_index}"))
        .w_full()
        .h(tile_h)
        .px(6.0)
        .gap(6.0)
        .center_y();
    for offset in 0..layout_row.count {
        let index = layout_row.start + offset;
        let Some(result) = s.search.results.get(index) else {
            continue;
        };
        let Some((ch, name)) = (match &result.action {
            Action::PasteEmoji { ch, name } => Some((ch.clone(), name.clone())),
            _ => None,
        }) else {
            continue;
        };
        let selected = index == s.search.selected;
        let content = if is_emoticons {
            text(ch)
                .font(theme::style(14.0, 480.0))
                .color(theme::ink())
                .truncate()
        } else {
            text(ch).font(theme::style(30.0, 400.0)).color(theme::ink())
        };
        // Identity key (stable result id, not list position) so content changes never reuse a
        // tile element for a different emoticon; no geometry motion, so nothing can morph.
        let mut tile = row()
            .key(format!("emoji-cell-{}", result.id.replace(':', "-")))
            .role("option")
            .label(format!(
                "{name}{}",
                if result.pinned { " (pinned)" } else { "" }
            ))
            .a11y_selected(selected)
            .grow(1.0)
            .min_w(0.0)
            .h(tile_h - 6.0)
            .radius(10.0)
            .center()
            .fill(if selected {
                theme::selection_tint()
            } else {
                theme::veil(0.028)
            })
            .border(
                1.5,
                if selected {
                    theme::accent_soft()
                } else {
                    theme::border_faint()
                },
            )
            .preserve_focus_on_press(true)
            .on_hover(move |s: &mut AppState| s.hover_index(index))
            .on_press(move |s: &mut AppState, tx: &mut Tx| s.activate_index(index, tx))
            .on_secondary_press(
                move |s: &mut AppState, press: rune::PointerPress, tx: &mut Tx| {
                    let _ = s.open_context_menu_for_index(index, press.x, press.y, tx);
                },
            );
        if is_emoticons {
            tile = tile.px(8.0);
        }
        grid_row = grid_row.child(tile.child(content));
    }
    for _ in layout_row.count..cols {
        grid_row = grid_row.child(el().grow(1.0).min_w(0.0));
    }
    grid_row
}

pub(super) fn emoji_footer(s: &AppState) -> El {
    let selected = s
        .search
        .results
        .get(s.search.selected)
        .and_then(|row| match &row.action {
            Action::PasteEmoji { ch, name } => Some(format!("{ch}  {name}")),
            _ => None,
        });
    let mut footer = row()
        .key("footer")
        .w_full()
        .h(FOOTER_HEIGHT)
        .px(14.0)
        .gap(8.0)
        .center_y()
        .fill(theme::footer_fill())
        .child(
            text(selected.unwrap_or_else(|| "Emoji Picker".to_owned()))
                .font(theme::style(11.5, 560.0))
                .color(theme::ink())
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        );
    if s.overlays.context_menu.is_some() {
        footer = footer
            .child(footer_hint("↑↓", "Select"))
            .child(footer_hint("Enter", "Run"))
            .child(footer_hint("Ctrl+K", "Actions"))
            .child(footer_hint("Esc", "Close menu"));
    } else if s.search.emoji_menu.is_some() {
        footer = footer
            .child(footer_hint("↑↓", "Select"))
            .child(footer_hint("Enter", "Apply"))
            .child(footer_hint("Esc", "Cancel"));
    } else {
        let is_emoticons = s.search.emoji_tab == crate::emoji::EmojiTab::Emoticons;
        let pin_label = if s
            .search
            .results
            .get(s.search.selected)
            .is_some_and(|row| row.pinned)
        {
            "Unpin"
        } else {
            "Pin"
        };
        footer = footer
            .child(footer_hint("Enter", "Copy"))
            .child(footer_hint(
                "Tab",
                if is_emoticons { "Emoji" } else { "Emoticons" },
            ))
            .child(footer_hint("Ctrl+P", pin_label))
            .child(footer_hint("Ctrl+Shift+V", "Paste"))
            .child(footer_hint("Ctrl+T", "Category"));
        if !is_emoticons {
            footer = footer.child(footer_hint("Ctrl+Y", "Tone"));
        }
        footer = footer.child(footer_hint("Esc", esc_label(s)));
    }
    footer
}
