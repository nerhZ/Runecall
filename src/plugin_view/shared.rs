use super::*;

pub(super) const SCROLL_END_PAD: f32 = 18.0;
pub(super) const ACTION_DRAWER_WIDTH: f32 = 276.0;
pub(super) const SPLIT_DETAIL_WIDTH: f32 = 372.0;
pub(super) const METADATA_PANEL_WIDTH: f32 = 248.0;
pub(super) const STATUS_VIZ_SPRING: Spring = Spring::new(0.22, 0.12);
pub(super) const PLUGIN_SECTION_HEADER_HEIGHT: f32 = 24.0;
pub(super) const PLUGIN_SECTION_HEADER_SUBTITLE_HEIGHT: f32 = 38.0;
pub(super) const PLUGIN_LIST_ROW_HEIGHT: f32 = 62.0;
pub(super) const PLUGIN_LOAD_MORE_HEIGHT: f32 = 48.0;

pub(super) fn selected_accent_text() -> Color {
    if theme::theme_is_light() {
        theme::accent()
    } else {
        theme::accent_soft()
    }
}

pub(super) fn tone_color(tone: Tone) -> Color {
    match tone {
        Tone::Neutral => theme::ink(),
        Tone::Muted => theme::muted(),
        Tone::Accent => theme::accent(),
        Tone::Success => {
            if theme::theme_is_light() {
                theme::green()
            } else {
                theme::green_soft()
            }
        }
        Tone::Warning => theme::amber(),
        Tone::Danger => theme::rose(),
    }
}

pub(super) fn text_glow(el: El) -> El {
    let (radius, color) = theme::text_glow();
    el.text_shadow(0.0, 0.0, radius, color)
}

pub(super) fn named_icon_key(name: &str) -> Option<&'static str> {
    match name.to_ascii_lowercase().as_str() {
        "settings" | "gear" | "configure" => Some("settings"),
        "folder" | "directory" | "library" => Some("folder"),
        "terminal" | "console" | "shell" | "command" => Some("terminal"),
        "grid" | "collection" | "marketplace" | "store" => Some("grid"),
        "palette" | "theme" | "color" | "colour" => Some("palette"),
        "sliders" | "filter" | "options" | "controls" => Some("sliders"),
        "keyboard" | "hotkey" | "shortcut" => Some("keyboard"),
        "calculator" | "calc" => Some("calculator"),
        "book" | "docs" | "guide" | "wiki" => Some("book-open"),
        "tags" | "tag" | "label" => Some("tags"),
        "activity" | "stats" | "chart" | "equalizer" => Some("activity"),
        "smile" | "emoji" => Some("smile"),
        "clipboard" | "copy" | "paste" => Some("clipboard"),
        "windows" | "window" | "desktop" => Some("windows"),
        "notes" | "note" | "document" => Some("notes"),
        "play" | "resume" => Some("play"),
        "pause" => Some("pause"),
        "skip-back" | "previous" | "prev" | "rewind" => Some("skip-back"),
        "skip-forward" | "next" => Some("skip-forward"),
        "rewind-15" | "seek-back" => Some("rewind-15"),
        "forward-15" | "seek-forward" => Some("forward-15"),
        "volume-down" | "vol-down" => Some("volume-down"),
        "volume-up" | "vol-up" => Some("volume-up"),
        "repeat" | "loop" => Some("repeat"),
        "repeat-one" | "repeat-1" | "loop-one" => Some("repeat-one"),
        "repeat-off" | "loop-off" => Some("repeat-off"),
        "plug" | "plugin" | "plugins" | "extension" => Some("plug"),
        "search" | "find" | "magnify" => Some("search"),
        "refresh" | "reload" | "sync" => Some("refresh"),
        "plus" | "add" | "new" | "create" => Some("plus"),
        "trash" | "delete" | "remove" => Some("trash"),
        "check" | "done" | "success" | "ok" => Some("check"),
        "x" | "close" | "cancel" | "dismiss" => Some("x"),
        "external-link" | "link" | "open" | "external" => Some("external-link"),
        "heart" | "like" | "love" => Some("heart"),
        "star" | "favorite" | "favourite" | "rated" => Some("star"),
        "download" | "install" | "save" => Some("download"),
        "upload" | "share" | "send" => Some("upload"),
        "globe" | "web" | "browser" | "network" | "internet" => Some("globe"),
        "lock" | "secure" | "password" | "key" | "auth" => Some("lock"),
        "shuffle" | "random" => Some("shuffle"),
        "volume-mute" | "mute" | "muted" => Some("volume-mute"),
        "music" | "track" | "song" | "album" | "artist" | "playlist" | "spotify" => Some("music"),
        _ => None,
    }
}

pub(super) fn named_glyph(name: &str, fallback: &str) -> String {
    match name.to_ascii_lowercase().as_str() {
        "play" | "resume" => "▶".to_owned(),
        "pause" => "II".to_owned(),
        "stop" => "■".to_owned(),
        "music" | "track" | "song" | "album" | "artist" | "playlist" | "spotify" => "♪".to_owned(),
        "star" | "favorite" | "favourite" | "rated" => "★".to_owned(),
        "heart" | "like" => "♥".to_owned(),
        "game" | "steam" | "library" => "◆".to_owned(),
        "link" | "open" | "external" => "↗".to_owned(),
        "download" | "install" | "save" => "↓".to_owned(),
        "upload" | "share" | "send" => "↑".to_owned(),
        "check" | "done" | "success" => "✓".to_owned(),
        "warning" | "alert" | "error" => "!".to_owned(),
        _ => {
            if name.trim().is_empty() {
                theme::monogram(fallback)
            } else {
                theme::monogram(name)
            }
        }
    }
}

pub(super) fn placeholder_frame(
    plugin_id: &str,
    label: &str,
    size: f32,
    radius: f32,
    glyph: String,
    glyph_size: f32,
) -> El {
    let base = theme::tile_color(&format!("{plugin_id}:{label}"));
    el().size(size, size)
        .radius(radius)
        .clip_rounded(radius)
        .fill(theme::mix(base, theme::surface_raised(), 0.55))
        .border(1.0, theme::border_faint())
        .center()
        .child(
            text(glyph)
                .font(theme::style(glyph_size, 680.0))
                .color(theme::ink()),
        )
}

pub(super) fn artwork_pixels<'a>(
    s: &'a AppState,
    plugin_id: &str,
    source: &IconSource,
    max_width: u32,
    max_height: u32,
) -> Option<(String, &'a rune::Pixels)> {
    if !matches!(source, IconSource::Url(_) | IconSource::File(_)) {
        return None;
    }
    let key = artwork_cache_key(plugin_id, source, max_width, max_height);
    if let Some(pixels) = s.plugins.artwork.get(&key) {
        return Some((key, pixels));
    }
    for bucket in ["lg", "md", "sm"] {
        let fallback_key = artwork_cache_key_for_bucket(plugin_id, source, bucket);
        if let Some(pixels) = s.plugins.artwork.get(&fallback_key) {
            return Some((key, pixels));
        }
    }
    None
}

pub(crate) fn plugin_form_control_key(field: &FormField) -> String {
    match &field.kind {
        FormFieldKind::Text { .. }
        | FormFieldKind::Password { .. }
        | FormFieldKind::TextArea { .. } => format!("plugin-form-input-{}", field.id),
        FormFieldKind::Checkbox { .. } => format!("plugin-form-check-{}", field.id),
        FormFieldKind::Dropdown { .. } => format!("plugin-form-drop-{}", field.id),
    }
}

pub(super) fn plugin_icon_el(
    s: &AppState,
    plugin_id: &str,
    icon: Option<&IconRef>,
    size: f32,
    radius: f32,
    label: &str,
) -> El {
    let Some(icon) = icon else {
        return placeholder_frame(
            plugin_id,
            label,
            size,
            radius,
            theme::monogram(label),
            size * 0.36,
        );
    };
    match &icon.source {
        IconSource::Url(_) | IconSource::File(_) => {
            if let Some((_, pixels)) = artwork_pixels(s, plugin_id, &icon.source, 64, 64) {
                return el()
                    .size(size, size)
                    .radius(radius)
                    .clip_rounded(radius)
                    .fill(theme::thumbnail_fill())
                    .border(1.0, theme::border_faint())
                    .child(el().w_full().h_full().pixels_fit(pixels, SurfaceFit::Fill));
            }
            placeholder_frame(
                plugin_id,
                label,
                size,
                radius,
                theme::monogram(label),
                size * 0.36,
            )
        }
        IconSource::Named(name) => {
            let tint = icon.tint.map(tone_color).unwrap_or_else(theme::accent);
            if let Some(key) = named_icon_key(name) {
                return el()
                    .size(size, size)
                    .radius(radius)
                    .fill(theme::veil(0.04))
                    .border(1.0, theme::border_faint())
                    .center()
                    .child(crate::ui_icons::icon(key, size * 0.58, tint));
            }
            el().size(size, size)
                .radius(radius)
                .fill(theme::veil(0.04))
                .border(1.0, theme::border_faint())
                .center()
                .child(
                    text(named_glyph(name, label))
                        .font(theme::style(size * 0.44, 660.0))
                        .color(tint),
                )
        }
        IconSource::Emoji(emoji) => el()
            .size(size, size)
            .radius(radius)
            .fill(theme::veil(0.04))
            .border(1.0, theme::border_faint())
            .center()
            .child(
                text(emoji.clone())
                    .font(theme::style(size * 0.56, 500.0))
                    .color(theme::ink()),
            ),
    }
}

pub(super) fn accessory_el(accessory: &Accessory) -> El {
    let color = tone_color(accessory.tone);
    let mut chip = row().gap(4.0).center_y();
    if let Some(icon) = &accessory.icon {
        let icon_el = match &icon.source {
            IconSource::Emoji(emoji) => text(emoji.clone())
                .font(theme::style(10.0, 560.0))
                .color(color),
            IconSource::Named(name) => {
                if let Some(key) = named_icon_key(name) {
                    crate::ui_icons::icon(key, 12.0, color)
                } else {
                    text(named_glyph(name, "icon"))
                        .font(theme::style(10.0, 560.0))
                        .color(color)
                }
            }
            _ => text("•").font(theme::style(10.0, 560.0)).color(color),
        };
        chip = chip.child(icon_el);
    }
    if let Some(tag) = &accessory.tag
        && !tag.trim().is_empty()
    {
        chip = chip.child(
            row()
                .h(20.0)
                .px(7.0)
                .radius(10.0)
                .center()
                .fill(theme::alpha(color, 0.12))
                .border(1.0, theme::alpha(color, 0.28))
                .child(
                    text(tag.clone())
                        .font(theme::style(9.5, 620.0))
                        .color(color),
                ),
        );
    }
    if let Some(text_value) = &accessory.text
        && !text_value.trim().is_empty()
    {
        chip = chip.child(
            text(text_value.clone())
                .font(theme::style(10.0, 560.0))
                .color(color),
        );
    }
    chip
}

pub(super) fn accessory_list(accessories: &[Accessory]) -> El {
    let mut chips = row().gap(5.0).center_y().shrink_by(0.0);
    for (index, accessory) in accessories.iter().enumerate() {
        chips = chips.child(accessory_el(accessory).key(format!("status-chip-{index}")));
    }
    chips
}
