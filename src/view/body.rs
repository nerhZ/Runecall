use super::*;

// ---- Body & panes ----------------------------------------------------------------------------

pub(super) fn body(s: &AppState, gpu_spinner: bool) -> El {
    let mut row_el = row().key("body").w_full().grow(1.0).min_h(0.0);
    if let Some(subview) = s.overlays.subview {
        return row_el
            .child(subview_body(s, subview, gpu_spinner))
            .key("body");
    }
    let show_drawer = s.overlays.panel_open && s.selected_row().is_some();
    if s.search.scope == Scope::Emoji {
        row_el = row_el.child(emoji_picker_view(s));
        if show_drawer {
            row_el = row_el.child(action_drawer_overlay(s));
        }
        return row_el;
    }
    if s.search.scope == Scope::Clipboard {
        let list_pane = col()
            .w(SPLIT_LIST_WIDTH)
            .h_full()
            .child(clip_filter_bar(s))
            .child(col().w_full().grow(1.0).min_h(0.0).child(results_area(s)));
        if s.search.results.is_empty() {
            // Empty clipboard state uses the full deck width rather than the narrow split list,
            // while keeping the filter bar reachable so pointer users can switch filters back.
            return row_el.child(
                col()
                    .w_full()
                    .h_full()
                    .min_h(0.0)
                    .child(clip_filter_bar(s))
                    .child(col().w_full().grow(1.0).min_h(0.0).child(empty_state(s))),
            );
        }
        row_el = row_el
            .child(list_pane)
            .child(el().w(1.0).h_full().fill(theme::border_faint()))
            .child(clipboard_preview(s));
        if show_drawer {
            row_el = row_el.child(action_drawer_overlay(s));
        }
        return row_el;
    }
    if s.search.results.is_empty() {
        return row_el.child(main_pane(s));
    }
    let file_preview_visible = s.overlays.subview.is_none()
        && s.selected_row().is_some_and(|row| {
            matches!(
                row.action,
                Action::OpenFile { .. } | Action::BrowseFolder { .. }
            )
        });
    if file_preview_visible {
        let list_pane = col()
            .w(SPLIT_LIST_WIDTH)
            .min_w(0.0)
            .h_full()
            .child(results_area(s));
        row_el = row_el
            .child(list_pane)
            .child(el().w(1.0).h_full().fill(theme::border_faint()))
            .child(file_preview_pane(s));
    } else {
        let main = col().grow(1.0).min_w(0.0).h_full().child(main_pane(s));
        row_el = row_el.child(main);
    }
    if show_drawer {
        row_el = row_el.child(action_drawer_overlay(s));
    }
    row_el
}

fn file_preview_pane(s: &AppState) -> El {
    let Some(selected_row) = s.selected_row() else {
        return el().grow(1.0);
    };
    let path = match &selected_row.action {
        Action::OpenFile { path } | Action::BrowseFolder { path } => path.clone(),
        _ => return el().grow(1.0),
    };
    let preview = s
        .files
        .preview
        .current
        .as_ref()
        .filter(|preview| crate::path_browse::same_path(&preview.path, &path));
    let header = preview
        .map(|preview| match &preview.content {
            FilePreviewContent::Text { .. } => "TEXT PREVIEW",
            FilePreviewContent::Image { .. } => "IMAGE PREVIEW",
            FilePreviewContent::Folder { .. } => "FOLDER",
            FilePreviewContent::Binary => "FILE",
            FilePreviewContent::Unavailable(_) => "UNAVAILABLE",
        })
        .unwrap_or("FILE PREVIEW");
    let file_name = preview
        .map(|preview| preview.name.clone())
        .unwrap_or_else(|| {
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string())
        });
    let mut pane = col()
        .key("file-preview")
        .role("region")
        .label(format!("File preview: {file_name}"))
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .padding(14.0)
        .gap(8.0)
        .fill(theme::inset_tint())
        .drag_out(|s: &AppState| s.selected_file_drag_item())
        .on_secondary_press(|s: &mut AppState, press: rune::PointerPress, tx: &mut Tx| {
            let _ = s.open_context_menu(press.x, press.y, tx);
        })
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    text(header)
                        .font(theme::style(9.5, 700.0))
                        .color(theme::green_soft())
                        .truncate()
                        .min_w(0.0)
                        .grow(1.0),
                )
                .child(
                    text("Drag to copy")
                        .font(theme::style(9.5, 520.0))
                        .color(theme::faint()),
                ),
        )
        .child(
            text(file_name)
                .font(theme::style(15.0, 650.0))
                .color(theme::ink())
                .truncate(),
        )
        .child(
            text(path.display().to_string())
                .font(theme::style(10.5, 450.0))
                .color(theme::faint())
                .truncate(),
        );
    let Some(preview) = preview else {
        return pane.child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .center()
                .gap(6.0)
                .child(
                    text("▤")
                        .font(theme::style(22.0, 600.0))
                        .color(theme::cyan()),
                )
                .child(
                    text("Loading preview…")
                        .font(theme::style(11.5, 500.0))
                        .color(theme::muted()),
                ),
        );
    };
    let meta = match preview.modified.as_deref() {
        Some(modified) => format!(
            "{} · modified {modified}",
            crate::path_browse::format_size(preview.size)
        ),
        None => crate::path_browse::format_size(preview.size),
    };
    pane = pane.child(
        text(meta)
            .font(theme::style(10.5, 500.0))
            .color(theme::faint()),
    );
    match &preview.content {
        FilePreviewContent::Text {
            text: preview_text,
            truncated,
        } => {
            let is_code = crate::model::looks_like_code(preview_text);
            let mut body = text(preview_text.clone()).color(theme::ink()).wrap();
            body = if is_code {
                body.font(theme::style(11.5, 450.0).lh(17.0))
                    .span_family(0..preview_text.len(), SpanFamily::Mono)
                    .mono_tab_columns(NonZeroU8::new(4).unwrap_or(NonZeroU8::MIN))
            } else {
                body.font(theme::style(12.0, 450.0).lh(18.0))
            };
            let scroll = col()
                .key("file-preview-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .radius(9.0)
                .clip_rounded(9.0)
                .fill(theme::preview_fill())
                .border(1.0, theme::border_faint())
                .scroll(ScrollSpec::default())
                .scroll_margin(6.0)
                .child(col().w_full().padding(12.0).pb(16.0).pr(14.0).child(body));
            pane = pane.child(scroll);
            if *truncated {
                pane = pane.child(
                    text("Preview truncated - open the file to see the rest.")
                        .font(theme::style(10.0, 500.0))
                        .color(theme::faint()),
                );
            }
        }
        FilePreviewContent::Image {
            width,
            height,
            pixels,
        } => {
            let area = if let Some(pixels) = pixels {
                el().key("file-preview-image")
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .radius(10.0)
                    .clip_rounded(10.0)
                    .fill(theme::media_fill())
                    .border(1.0, theme::border_faint())
                    .padding(10.0)
                    .child(
                        el().w_full()
                            .h_full()
                            .radius(6.0)
                            .clip_rounded(6.0)
                            .pixels_fit(pixels, SurfaceFit::Fit),
                    )
            } else {
                col()
                    .key("file-preview-image-placeholder")
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .radius(10.0)
                    .fill(theme::media_fill())
                    .border(1.0, theme::border_faint())
                    .center()
                    .gap(6.0)
                    .child(
                        text("▧")
                            .font(theme::style(24.0, 600.0))
                            .color(theme::cyan()),
                    )
                    .child(
                        text("Image preview unavailable")
                            .font(theme::style(11.5, 500.0))
                            .color(theme::muted()),
                    )
            };
            pane = pane.child(area);
            if *width > 0 && *height > 0 {
                pane = pane.child(
                    text(format!("{width} × {height} px"))
                        .font(theme::style(10.5, 600.0))
                        .color(theme::muted()),
                );
            }
        }
        FilePreviewContent::Folder { entries, truncated } => {
            let detail = match entries {
                Some(entries) => {
                    let noun = if *entries == 1 { "item" } else { "items" };
                    let suffix = if *truncated { "+" } else { "" };
                    format!("{entries}{suffix} visible {noun}")
                }
                None => "Folder".to_owned(),
            };
            pane = pane.child(
                col()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .center()
                    .gap(8.0)
                    .child(
                        el().size(48.0, 48.0)
                            .radius(12.0)
                            .fill(theme::alpha(theme::green(), 0.10))
                            .border(1.0, theme::alpha(theme::green(), 0.28))
                            .center()
                            .child(
                                text("▤")
                                    .font(theme::style(20.0, 700.0))
                                    .color(theme::green_soft()),
                            ),
                    )
                    .child(
                        text(detail)
                            .font(theme::style(12.0, 560.0))
                            .color(theme::muted()),
                    ),
            );
        }
        FilePreviewContent::Binary => {
            pane = pane.child(
                col()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .center()
                    .gap(6.0)
                    .child(
                        text("▤")
                            .font(theme::style(24.0, 600.0))
                            .color(theme::cyan()),
                    )
                    .child(
                        text("No text preview available")
                            .font(theme::style(11.5, 500.0))
                            .color(theme::muted()),
                    ),
            );
        }
        FilePreviewContent::Unavailable(err) => {
            pane = pane.child(
                col()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .center()
                    .gap(6.0)
                    .child(
                        text("?")
                            .font(theme::style(24.0, 600.0))
                            .color(theme::rose()),
                    )
                    .child(
                        text(err.clone())
                            .font(theme::style(11.0, 480.0))
                            .color(theme::muted())
                            .wrap()
                            .align(rune::Align::Center),
                    ),
            );
        }
    }
    pane
}

fn main_pane(s: &AppState) -> El {
    if s.search.results.is_empty() {
        empty_state(s)
    } else {
        results_area(s)
    }
}

fn results_area(s: &AppState) -> El {
    if s.search.results.is_empty() {
        return empty_state(s);
    }
    let count = s.search.entries.len();
    let list = col()
        .key("results-list")
        .w_full()
        .role("listbox")
        .label(format!("{} results", s.search.results.len()))
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            ROW_HEIGHT,
            |_s: &AppState, i| Cow::Owned(format!("list-{i}")),
            |s: &AppState, i| list_entry_el(s, i),
        )
        .virtual_row_heights(|s: &AppState, i| match s.search.entries.get(i) {
            Some(ListEntry::Header { .. }) => SECTION_HEIGHT,
            Some(ListEntry::Row(row_index))
                if s.search
                    .results
                    .get(*row_index)
                    .is_some_and(|row| row.kind == RowKind::Calculator) =>
            {
                CALC_CARD_HEIGHT
            }
            _ => ROW_HEIGHT,
        });
    let overflow = content_overflows(s);
    let scroll = col()
        .key("results-scroll")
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
    let mut list_wrap = col().grow(1.0).min_w(0.0).h_full().min_h(0.0).child(scroll);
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
        list_wrap = list_wrap.mask_fade_y(top_fade, bottom_fade);
    }
    let mut area = row()
        .key("results-area")
        .w_full()
        .h_full()
        .grow(1.0)
        .min_h(0.0)
        .child(list_wrap);
    if overflow {
        area = area.child(list_scrollbar(s));
    }
    area
}

pub(crate) fn list_scroll_metrics(s: &AppState) -> (f32, f32) {
    if s.scroll.list.measured() {
        return (s.scroll.list.max(), s.scroll.list.viewport());
    }
    if s.search.scope == Scope::Emoji && s.overlays.subview.is_none() {
        // Match the picker geometry for the active tab: emoticons use 3 columns and shorter
        // tiles, so estimating with the emoji grid constants misreports overflow and scroll range.
        let tile_h = if s.search.emoji_tab == crate::emoji::EmojiTab::Emoticons {
            crate::emoji::EMOTICON_TILE_HEIGHT
        } else {
            crate::emoji::GRID_TILE_HEIGHT
        };
        let total = s.search.results.len();
        let pinned = s.emoji_pinned_count().min(total);
        let cols = s.emoji_grid_columns();
        let headers = usize::from(pinned > 0) + usize::from(total > pinned);
        let data_rows = crate::emoji::grid_row_count(total, pinned, cols) - headers;
        let content =
            headers as f32 * crate::emoji::GRID_HEADER_HEIGHT + data_rows as f32 * tile_h + 12.0;
        let card_h = WINDOW_SIZE.1 - 2.0 * PANEL_INSET;
        let mut reserved = HEADER_HEIGHT + FOOTER_HEIGHT + 2.0 + 44.0 + 12.0;
        if s.has_persistent_issues() {
            reserved += 38.0;
        }
        if s.overlays.notice.is_some() {
            reserved += 34.0;
        }
        let viewport = (card_h - reserved).max(1.0);
        return ((content - viewport).max(0.0), viewport);
    }
    // Headless snapshots may capture before scroll callbacks run: estimate the same viewport.
    let content: f32 = s
        .search
        .entries
        .iter()
        .map(|entry| match entry {
            ListEntry::Header { .. } => SECTION_HEIGHT,
            ListEntry::Row(index) => {
                if s.search
                    .results
                    .get(*index)
                    .is_some_and(|row| row.kind == RowKind::Calculator)
                {
                    CALC_CARD_HEIGHT
                } else {
                    ROW_HEIGHT
                }
            }
        })
        .sum();
    let card_h = WINDOW_SIZE.1 - 2.0 * PANEL_INSET;
    let mut reserved = HEADER_HEIGHT + FOOTER_HEIGHT + 2.0;
    if s.search.scope == Scope::Clipboard {
        reserved += 30.0;
    }
    if s.has_persistent_issues() {
        reserved += 38.0;
    }
    if s.overlays.notice.is_some() {
        reserved += 34.0;
    }
    let viewport = (card_h - reserved - 12.0).max(0.0);
    ((content - viewport).max(0.0), viewport)
}

/// A real overflow cue from the measured scroll range, with a deterministic fallback before the
/// first scroll report arrives (headless snapshots).
pub fn content_overflows(s: &AppState) -> bool {
    list_scroll_metrics(s).0 > 0.5
}

pub(super) fn list_scrollbar(s: &AppState) -> El {
    const PAD: f32 = 6.0;
    let (max, viewport) = list_scroll_metrics(s);
    let viewport = viewport.max(1.0);
    let track_h = (viewport - PAD * 2.0).max(8.0);
    let (thumb_h, _) = crate::app::list_scrollbar_thumb(0.0, max, viewport);
    col()
        .key("list-scrollbar")
        .w(7.0)
        .h_full()
        .child(
            el().key("list-scrollbar-track")
                .absolute(2.0, PAD)
                .w(3.0)
                .h(track_h)
                .radius(1.5)
                .fill(theme::veil(0.065)),
        )
        .child(
            el().key("list-scrollbar-thumb")
                .absolute(2.0, 0.0)
                .live_offset(s.scroll.list.thumb_offset())
                .w(3.0)
                .h(thumb_h)
                .radius(1.5)
                .fill(theme::veil(0.30)),
        )
}
