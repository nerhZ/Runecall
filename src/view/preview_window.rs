use super::*;

/// Root view for the detached log/text preview window.
pub fn file_preview_window_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let _motion_guard = MotionGuard::enter(s.settings.reduced_motion);
    cx.press_on_return();
    cx.focus_ring(2.0, 1.0, theme::accent());
    let preview = s.files.preview.current.as_ref();
    let fallback_name = s
        .selected_preview_path()
        .and_then(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "Preview".to_owned());
    let (title, kind, meta) = match preview {
        Some(preview) => {
            let kind = match &preview.content {
                FilePreviewContent::Text { .. } => preview_text_kind(&preview.name),
                FilePreviewContent::Image { .. } => "Image",
                FilePreviewContent::Folder { .. } => "Folder",
                FilePreviewContent::Binary => "File",
                FilePreviewContent::Unavailable(_) => "Unavailable",
            };
            let modified = preview.modified.as_deref().unwrap_or("unknown time");
            (
                preview.name.clone(),
                kind,
                format!(
                    "{kind} · {} · {modified}",
                    crate::path_browse::format_size(preview.size)
                ),
            )
        }
        None => (fallback_name, "Text", "Loading preview…".to_owned()),
    };
    let header = col()
        .key("preview-window-header")
        .w_full()
        .padding(20.0)
        .pb(14.0)
        .gap(3.0)
        .window_drag()
        .child(
            text(title)
                .font(theme::style(21.0, 650.0))
                .color(theme::ink())
                .truncate(),
        )
        .child(
            text(meta)
                .font(theme::style(10.5, 500.0))
                .color(theme::muted()),
        );
    let body = match preview {
        Some(preview) => match &preview.content {
            FilePreviewContent::Text {
                text: preview_text,
                truncated,
            } => preview_window_text(s, kind, preview_text, *truncated),
            FilePreviewContent::Image {
                width,
                height,
                pixels,
            } => preview_window_image(*width, *height, pixels.as_ref()),
            FilePreviewContent::Folder { entries, truncated } => preview_window_placeholder(
                "weather-folder",
                "▤",
                &match entries {
                    Some(entries) => format!(
                        "Folder · {entries}{} visible {}",
                        if *truncated { "+" } else { "" },
                        if *entries == 1 { "item" } else { "items" }
                    ),
                    None => "Folder".to_owned(),
                },
            ),
            FilePreviewContent::Binary => preview_window_placeholder(
                "preview-binary",
                "▤",
                "No text preview available for this file",
            ),
            FilePreviewContent::Unavailable(err) => {
                preview_window_placeholder("preview-unavailable", "?", err)
            }
        },
        None => preview_window_placeholder("preview-loading", "▤", "Loading preview…"),
    };
    let footer = row()
        .key("preview-window-footer")
        .w_full()
        .h(38.0)
        .px(20.0)
        .gap(10.0)
        .center_y()
        .child(
            text(kind)
                .font(theme::style(9.5, 600.0))
                .color(theme::faint()),
        )
        .child(el().grow(1.0))
        .child(footer_hint("Space / Esc", "Close"))
        .child(footer_hint(
            "Ctrl+Y",
            if s.files.preview_window.wrap {
                "No wrap"
            } else {
                "Wrap"
            },
        ))
        .child(footer_hint("↑↓ PgUp PgDn", "Scroll"));
    col()
        .key("preview-window-card")
        .w_full()
        .h_full()
        .radius(16.0)
        .clip_rounded(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .child(header)
        .child(el().h(1.0).w_full().fill(theme::border_faint()))
        .child(body)
        .child(el().h(1.0).w_full().fill(theme::border_faint()))
        .child(footer)
}

fn preview_text_kind(name: &str) -> &'static str {
    let ext = std::path::Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "log" => "Log",
        "md" | "markdown" => "Markdown",
        "json" | "jsonc" => "JSON",
        "xml" | "xaml" | "svg" => "XML",
        "csv" | "tsv" => "CSV",
        "toml" | "yaml" | "yml" | "ini" | "cfg" | "conf" => "Config",
        "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "go" | "java" | "c" | "h" | "cpp" | "hpp"
        | "cs" | "rb" | "php" | "sh" | "ps1" | "bat" | "cmd" | "sql" => "Code",
        _ => "Text",
    }
}

fn preview_window_text(
    s: &AppState,
    kind: &'static str,
    preview_text: &str,
    truncated: bool,
) -> El {
    let is_code = crate::model::looks_like_code(preview_text)
        || matches!(kind, "Log" | "Code" | "JSON" | "XML" | "CSV" | "Config");
    let mut body = text(preview_text.to_owned()).color(theme::ink());
    body = if is_code {
        body.font(theme::style(12.0, 450.0).lh(18.5))
            .span_family(0..preview_text.len(), SpanFamily::Mono)
            .mono_tab_columns(NonZeroU8::new(4).unwrap_or(NonZeroU8::MIN))
    } else {
        body.font(theme::style(12.0, 450.0).lh(19.0))
    };
    if s.files.preview_window.wrap {
        body = body.wrap();
    }
    let inner = if s.files.preview_window.wrap {
        col().w_full().padding(16.0).child(body)
    } else {
        col().padding(16.0).child(body)
    };
    let scroll = if s.files.preview_window.wrap {
        col()
            .key("preview-window-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .scroll_margin(8.0)
    } else {
        col()
            .key("preview-window-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll_xy()
            .scroll_x_wheel(true)
    };
    let scroll = scroll
        .on_scroll_offset_state(|s: &mut AppState, pos: ScrollPos, tx: &mut Tx| {
            s.update_preview_window_scroll(pos.offset[1], pos.max[1], pos.viewport[1]);
            tx.live_only();
        })
        .child(inner);
    let mut wrap = col()
        .key("preview-window-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(14.0)
        .pt(12.0)
        .pb(12.0)
        .child(
            col()
                .w_full()
                .h_full()
                .radius(10.0)
                .clip_rounded(10.0)
                .fill(theme::preview_fill())
                .border(1.0, theme::border_faint())
                .child(scroll),
        );
    if truncated {
        wrap = wrap.child(
            text("Preview truncated - open the file to see the rest.")
                .font(theme::style(10.0, 500.0))
                .color(theme::faint())
                .pt(6.0),
        );
    }
    wrap
}

fn preview_window_image(width: u32, height: u32, pixels: Option<&rune::Pixels>) -> El {
    let area = if let Some(pixels) = pixels {
        el().key("preview-window-image")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .radius(10.0)
            .clip_rounded(10.0)
            .fill(theme::media_fill())
            .border(1.0, theme::border_faint())
            .padding(12.0)
            .child(
                el().w_full()
                    .h_full()
                    .radius(6.0)
                    .clip_rounded(6.0)
                    .pixels_fit(pixels, SurfaceFit::Fit),
            )
    } else {
        preview_window_placeholder(
            "preview-window-image-placeholder",
            "▧",
            "Image preview unavailable",
        )
    };
    col()
        .key("preview-window-image-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(14.0)
        .gap(6.0)
        .child(area)
        .children((width > 0 && height > 0).then(|| {
            text(format!("{width} × {height} px"))
                .font(theme::style(10.5, 600.0))
                .color(theme::muted())
        }))
}

fn preview_window_placeholder(key: &'static str, glyph: &'static str, message: &str) -> El {
    col()
        .key(key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .gap(8.0)
        .child(
            text(glyph)
                .font(theme::style(28.0, 600.0))
                .color(theme::cyan()),
        )
        .child(
            text(message.to_owned())
                .font(theme::style(11.5, 500.0))
                .color(theme::muted())
                .wrap()
                .align(Align::Center),
        )
}
