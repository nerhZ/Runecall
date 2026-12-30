use super::*;

// ---- Clipboard split preview -----------------------------------------------------------------

pub(super) fn clipboard_preview(s: &AppState) -> El {
    let Some(row_data) = s.selected_row() else {
        return el().grow(1.0);
    };
    with_row_clip(s, row_data, |clip| clipboard_preview_for(s, clip)).unwrap_or_else(|| {
        col()
            .key("clip-preview")
            .role("region")
            .label("Clipboard preview")
            .grow(1.0)
            .h_full()
            .min_w(0.0)
            .padding(18.0)
            .gap(8.0)
            .fill(theme::inset_tint())
            .child(
                text("No preview")
                    .font(theme::style(13.0, 600.0))
                    .color(theme::muted()),
            )
            .child(
                text("Select a clipboard entry to preview its full contents.")
                    .font(theme::style(11.5, 450.0))
                    .color(theme::faint())
                    .wrap(),
            )
    })
}

fn clipboard_preview_for(s: &AppState, clip: &ClipEntry) -> El {
    let age = clip.relative_time(s.now);
    let type_label = clip.preview_header(s.now);
    let mut pane = col()
        .key("clip-preview")
        .role("region")
        .label(format!("Clipboard preview: {}", clip.kind.label()))
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .padding(14.0)
        .gap(8.0)
        .fill(theme::inset_tint())
        .on_secondary_press(|s: &mut AppState, press: rune::PointerPress, tx: &mut Tx| {
            let _ = s.open_context_menu(press.x, press.y, tx);
        })
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    text(type_label)
                        .font(theme::style(9.5, 700.0))
                        .color(theme::green_soft())
                        .truncate()
                        .min_w(0.0)
                        .grow(1.0),
                )
                .child(
                    text(if s.local.is_pinned(&clip.id) {
                        "PINNED"
                    } else {
                        ""
                    })
                    .font(theme::style(9.0, 700.0))
                    .color(theme::iris_soft()),
                ),
        );

    match clip.kind {
        ClipKind::Text | ClipKind::Url => {
            let is_code = clip.kind == ClipKind::Text && crate::model::looks_like_code(&clip.text);
            let mut body = text(clip.text.clone()).color(theme::ink()).wrap();
            body = if is_code {
                body.font(theme::style(11.5, 450.0).lh(17.0))
                    .span_family(0..clip.text.len(), SpanFamily::Mono)
                    .mono_tab_columns(NonZeroU8::new(4).unwrap_or(NonZeroU8::MIN))
            } else {
                body.font(theme::style(12.5, 450.0).lh(19.0))
            };
            let scroll = col()
                .key("clip-preview-scroll")
                .w_full()
                .h_full()
                .scroll(ScrollSpec::default())
                .scroll_margin(6.0)
                .on_scroll_offset_state(|s: &mut AppState, pos: ScrollPos, tx: &mut Tx| {
                    if !s.scroll.preview.update(pos.offset[1], pos.max[1]) {
                        tx.live_only();
                    }
                })
                .child(col().w_full().padding(12.0).pb(16.0).pr(14.0).child(body));
            let preview_more = if s.scroll.preview.measured() {
                s.scroll.preview.more()
            } else {
                // Fallback for the very first frame / headless snapshots before the scroll
                // callback reports the real range.
                clip.lines as usize > 22 || clip.chars > 1500
            };
            let mut body_wrap = col()
                .key("clip-preview-body")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .radius(9.0)
                .clip_rounded(9.0)
                .fill(theme::preview_fill())
                .border(1.0, theme::border_faint())
                .child(scroll);
            let preview_top_fade = if s.scroll.preview.fades().top {
                0.07
            } else {
                0.0
            };
            let preview_bottom_fade = if preview_more { 0.10 } else { 0.0 };
            if preview_top_fade > 0.0 || preview_bottom_fade > 0.0 {
                body_wrap = body_wrap.mask_fade_y(preview_top_fade, preview_bottom_fade);
            }
            let line_word = if clip.lines == 1 { "line" } else { "lines" };
            let meta = format!(
                "{} {} · {} characters",
                clip.lines,
                line_word,
                crate::model::format_count(clip.chars)
            );
            pane = pane.child(body_wrap).child(
                text(meta)
                    .font(theme::style(10.5, 500.0))
                    .color(theme::faint()),
            );
        }
        ClipKind::Color => {
            let rgb = color_rgb(&clip.text).unwrap_or([0, 0, 0, 255]);
            let base = theme::from_srgb8([rgb[0], rgb[1], rgb[2]]);
            let alpha = f32::from(rgb[3]) / 255.0;
            let swatch = Color { a: alpha, ..base };
            let (hex, rgb_text) = if rgb[3] < 255 {
                (
                    format!("#{:02X}{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2], rgb[3]),
                    format!("rgba({}, {}, {}, {:.2})", rgb[0], rgb[1], rgb[2], alpha),
                )
            } else {
                (
                    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]),
                    format!("rgb({}, {}, {})", rgb[0], rgb[1], rgb[2]),
                )
            };
            pane = pane
                .child(
                    el().key("clip-color-swatch")
                        .w_full()
                        .h(112.0)
                        .radius(11.0)
                        .fill(swatch)
                        .border(1.0, theme::veil(0.24)),
                )
                .child(
                    text(hex)
                        .font(theme::style(19.0, 700.0))
                        .color(theme::ink()),
                )
                .child(
                    text(rgb_text)
                        .font(theme::style(12.0, 500.0))
                        .color(theme::muted()),
                );
        }
        ClipKind::Image => {
            let dims = match (clip.image_width, clip.image_height) {
                (Some(w), Some(h)) => format!("{w} × {h} px"),
                _ => "Image".to_owned(),
            };
            let preview_pixels = s
                .clipboard
                .preview
                .as_ref()
                .filter(|(id, _)| id == &clip.id)
                .map(|(_, pixels)| pixels);
            let thumb = if let Some(pixels) = preview_pixels {
                el().key("clip-image")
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
                    .key("clip-image-placeholder")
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
                        text("Image preview")
                            .font(theme::style(11.5, 500.0))
                            .color(theme::muted()),
                    )
            };
            pane = pane
                .child(thumb)
                .child(
                    text(dims)
                        .font(theme::style(16.0, 650.0))
                        .color(theme::ink()),
                )
                .child(
                    text(format!("PNG · stored {age}"))
                        .font(theme::style(10.5, 500.0))
                        .color(theme::faint()),
                );
            if let Some(ocr) = clip.ocr_text.as_deref() {
                if !ocr.trim().is_empty() {
                    pane = pane
                        .child(
                            text("TEXT FROM IMAGE")
                                .font(theme::style(9.0, 700.0))
                                .color(theme::green_soft()),
                        )
                        .child(
                            col()
                                .key("clip-ocr-text")
                                .w_full()
                                .max_h(150.0)
                                .min_h(0.0)
                                .radius(9.0)
                                .clip_rounded(9.0)
                                .fill(theme::preview_fill())
                                .border(1.0, theme::border_faint())
                                .scroll(ScrollSpec::default())
                                .child(
                                    col().w_full().padding(9.0).child(
                                        text(ocr.to_owned())
                                            .font(theme::style(11.0, 460.0).lh(16.0))
                                            .color(theme::ink())
                                            .wrap(),
                                    ),
                                ),
                        );
                } else {
                    pane = pane.child(
                        text("No text found in image")
                            .font(theme::style(10.5, 500.0))
                            .color(theme::faint()),
                    );
                }
            } else if s.settings.ocr_images {
                pane = pane.child(
                    text("Reading text...")
                        .font(theme::style(10.5, 500.0))
                        .color(theme::faint()),
                );
            }
        }
        ClipKind::Files => {
            let count = clip.files.len();
            let noun = if count == 1 { "file" } else { "files" };
            let mut list = col()
                .key("clip-files-preview")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .gap(4.0)
                .radius(9.0)
                .fill(theme::preview_fill())
                .border(1.0, theme::border_faint())
                .scroll(ScrollSpec::default())
                .padding(10.0);
            for (index, file) in clip.files.iter().enumerate() {
                list = list.child(
                    row()
                        .w_full()
                        .min_h(26.0)
                        .gap(8.0)
                        .center_y()
                        .child(
                            text(format!("{:02}", index + 1))
                                .font(theme::style(9.5, 650.0))
                                .color(theme::faint()),
                        )
                        .child(
                            text(file.clone())
                                .font(theme::style(11.0, 470.0))
                                .color(theme::ink())
                                .grow(1.0)
                                .min_w(0.0)
                                .truncate(),
                        ),
                );
            }
            pane = pane.child(list).child(
                text(format!("{count} {noun} · copied as CF_HDROP"))
                    .font(theme::style(10.5, 500.0))
                    .color(theme::faint()),
            );
        }
    }
    pane
}

pub(super) fn color_rgb(text: &str) -> Option<[u8; 4]> {
    crate::eval::color::parse_any_color(text)
}
