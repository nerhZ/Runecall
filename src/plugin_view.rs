//! Native Rune rendering for plugin list, grid, detail, and form views, plus the
//! plugin action drawer, confirm dialog overlay, and toast banner.

use std::borrow::Cow;

use rune::{
    Color, El, FocusGroupAxis, GrowthSpec, Key, KeyEvent, ScrollPos, ScrollSpec, Spring,
    SurfaceFit, Tx, col, el, row, text, text_input,
};
use runecall_plugin_proto::ui::{
    Accessory, Action, ActionKind, ConfirmDialog, DetailContent, EmptyState, FilterDropdown,
    FormField, FormFieldKind, GridAspect, GridItem, GridView, IconRef, IconSource, ImageFit,
    ListItem, ListView, MetadataItem, StatusActivity, StatusBar, Toast, ToastStyle, Tone, View,
};

use crate::app::AppState;
use crate::plugins::artwork::{artwork_cache_key, artwork_cache_key_for_bucket};
use crate::plugins::ui_state::{PluginListSlot, PluginNavEntry, PluginViewState};
use crate::theme;

const SCROLL_END_PAD: f32 = 18.0;
const ACTION_DRAWER_WIDTH: f32 = 276.0;
const SPLIT_DETAIL_WIDTH: f32 = 372.0;
const METADATA_PANEL_WIDTH: f32 = 248.0;
const STATUS_VIZ_SPRING: Spring = Spring::new(0.22, 0.12);
const PLUGIN_SECTION_HEADER_HEIGHT: f32 = 24.0;
const PLUGIN_SECTION_HEADER_SUBTITLE_HEIGHT: f32 = 38.0;
const PLUGIN_LIST_ROW_HEIGHT: f32 = 62.0;
const PLUGIN_LOAD_MORE_HEIGHT: f32 = 48.0;

fn selected_accent_text() -> Color {
    if theme::theme_is_light() {
        theme::accent()
    } else {
        theme::accent_soft()
    }
}

fn tone_color(tone: Tone) -> Color {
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

fn text_glow(el: El) -> El {
    let (radius, color) = theme::text_glow();
    el.text_shadow(0.0, 0.0, radius, color)
}

fn named_icon_key(name: &str) -> Option<&'static str> {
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

fn named_glyph(name: &str, fallback: &str) -> String {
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

fn placeholder_frame(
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

fn artwork_pixels<'a>(
    s: &'a AppState,
    plugin_id: &str,
    source: &IconSource,
    max_width: u32,
    max_height: u32,
) -> Option<&'a rune::Pixels> {
    if !matches!(source, IconSource::Url(_) | IconSource::File(_)) {
        return None;
    }
    let key = artwork_cache_key(plugin_id, source, max_width, max_height);
    if let Some(pixels) = s.plugin_artwork.get(&key) {
        return Some(pixels);
    }
    for bucket in ["lg", "md", "sm"] {
        let fallback_key = artwork_cache_key_for_bucket(plugin_id, source, bucket);
        if let Some(pixels) = s.plugin_artwork.get(&fallback_key) {
            return Some(pixels);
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

fn plugin_icon_el(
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
            if let Some(pixels) = artwork_pixels(s, plugin_id, &icon.source, 64, 64) {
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

fn accessory_el(accessory: &Accessory) -> El {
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

fn accessory_list(accessories: &[Accessory]) -> El {
    let mut chips = row().gap(5.0).center_y().shrink_by(0.0);
    for (index, accessory) in accessories.iter().enumerate() {
        chips = chips.child(accessory_el(accessory).key(format!("status-chip-{index}")));
    }
    chips
}

pub fn plugin_view(s: &AppState, gpu_spinner: bool) -> El {
    let Some(plugin) = &s.plugin_view else {
        return col().key("plugin-view").w_full().h_full().center().child(
            text("No plugin view is active")
                .font(theme::style(12.0, 520.0))
                .color(theme::muted()),
        );
    };
    let entry = plugin.top();
    let mut view = col()
        .key("plugin-view")
        .w_full()
        .h_full()
        .min_h(0.0)
        .padding(14.0)
        .gap(9.0)
        .child(plugin_header(s, plugin, entry, gpu_spinner));
    if let Some(toast) = &plugin.toast {
        view = view.child(plugin_toast_banner(toast));
    }
    if let Some(entry) = entry
        && let Some(filter) = entry_filter(entry)
    {
        view = view.child(filter_strip(s, plugin, entry, filter));
    }
    if let Some(error) = &plugin.error {
        view = view.child(error_banner(error));
    }
    let body_key = format!(
        "plugin-body-{}-{}",
        plugin.stack.len(),
        entry.map(|entry| entry.view_id()).unwrap_or("loading")
    );
    view.child(
        col()
            .key(body_key)
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .transition(crate::view::tab_enter_anim(0.0, 6.0))
            .child(plugin_body(s, plugin, entry, gpu_spinner)),
    )
}

fn plugin_header(
    s: &AppState,
    plugin: &PluginViewState,
    entry: Option<&PluginNavEntry>,
    gpu_spinner: bool,
) -> El {
    let view_title = entry
        .map(|entry| entry_view_title(&entry.view))
        .unwrap_or("Loading");
    let (kind_label, item_count) = entry
        .map(|entry| match &entry.view {
            View::List(_) => ("List", plugin.current_item_count()),
            View::Grid(_) => ("Grid", plugin.current_item_count()),
            View::Detail(_) => ("Detail", 0),
            View::Form(_) => ("Form", 0),
        })
        .unwrap_or(("View", 0));
    let subtitle = if item_count > 0 {
        format!(
            "{kind_label} view · {} {}",
            item_count,
            if item_count == 1 { "item" } else { "items" }
        )
    } else {
        format!("{kind_label} view")
    };
    let monogram = theme::monogram(&plugin.plugin_name);
    let icon_tile = if let Some((pixels, monochrome)) =
        s.plugin_icon_for(&plugin.plugin_id, Some(&plugin.command_id))
    {
        let img = el().size(24.0, 24.0).pixels_fit(pixels, SurfaceFit::Fit);
        let img = if monochrome {
            img.pixels_tint(theme::ink())
        } else {
            img
        };
        row()
            .size(36.0, 36.0)
            .radius(10.0)
            .fill(if theme::theme_is_light() {
                theme::settings_card_fill()
            } else {
                theme::surface_raised()
            })
            .border(1.0, theme::selection_border())
            .center()
            .child(img)
    } else {
        row()
            .size(36.0, 36.0)
            .radius(10.0)
            .fill(theme::alpha(theme::accent(), 0.13))
            .border(1.0, theme::alpha(theme::accent(), 0.34))
            .center()
            .child(
                text(monogram)
                    .font(theme::style(14.5, 720.0))
                    .color(selected_accent_text()),
            )
    };
    let has_status_bar = plugin.status_bar.is_some();
    let show_plugin_prefix = !plugin.plugin_name.trim().is_empty()
        && !plugin.plugin_name.eq_ignore_ascii_case(view_title);
    let mut title_col = col().min_w(0.0).gap(1.0);
    if has_status_bar {
        title_col = title_col.min_w(92.0).shrink_by(1.0);
    } else {
        title_col = title_col.grow(1.0);
    }
    let mut title_row = row().min_w(0.0).gap(6.0).center_y();
    if show_plugin_prefix {
        title_row = title_row
            .child(
                text(plugin.plugin_name.clone())
                    .font(theme::style(11.0, 640.0))
                    .color(theme::muted())
                    .min_w(0.0)
                    .truncate(),
            )
            .child(
                text("/")
                    .font(theme::style(11.0, 500.0))
                    .color(theme::faint())
                    .shrink_by(0.0),
            );
    }
    title_row = title_row.child(text_glow(
        text(view_title.to_owned())
            .font(theme::style(16.0, 680.0))
            .color(theme::ink())
            .min_w(0.0)
            .truncate(),
    ));
    let mut header = row()
        .key("plugin-header")
        .w_full()
        .min_h(46.0)
        .gap(11.0)
        .center_y()
        .child(icon_tile)
        .child(
            title_col.child(title_row).child(
                text(subtitle)
                    .font(theme::style(10.0, 480.0))
                    .color(theme::muted()),
            ),
        );
    let show_header_loading = (plugin.loading || entry.is_some_and(|e| e.auto_loading))
        && plugin.pending_status_action_id.is_none();
    if show_header_loading && plugin.status_bar.is_some() {
        header = header.child(loading_pill(s, "Loading", gpu_spinner));
    }
    if let Some(bar) = &plugin.status_bar {
        header = header.child(plugin_status_bar_widget(s, plugin, bar, gpu_spinner));
    }
    if show_header_loading && plugin.status_bar.is_none() {
        header = header.child(loading_pill(s, "Loading", gpu_spinner));
    }
    let entry_count = plugin.stack.len();
    if entry_count > 1 {
        let stack_pill = row()
            .h(24.0)
            .px(9.0)
            .gap(5.0)
            .center_y()
            .radius(8.0)
            .fill(theme::veil(0.035))
            .border(1.0, theme::border_faint())
            .child(
                text(format!("{entry_count} deep"))
                    .font(theme::style(10.0, 580.0))
                    .color(theme::muted()),
            );
        header = header.child(stack_pill);
    }
    header
}

fn equalizer_bars(s: &AppState, active: bool) -> El {
    const WAVE: [[f32; 5]; 8] = [
        [4.0, 9.0, 6.0, 12.0, 5.0],
        [7.0, 12.0, 9.0, 6.0, 10.0],
        [11.0, 6.0, 13.0, 8.0, 5.0],
        [6.0, 10.0, 5.0, 11.0, 9.0],
        [10.0, 5.0, 11.0, 7.0, 12.0],
        [5.0, 11.0, 8.0, 13.0, 6.0],
        [12.0, 7.0, 10.0, 5.0, 11.0],
        [6.0, 8.0, 12.0, 9.0, 4.0],
    ];
    let heights = if active {
        if s.settings.reduced_motion {
            [5.0, 10.0, 7.0, 12.0, 6.0]
        } else {
            WAVE[usize::from(s.plugin_viz_phase / 7) % WAVE.len()]
        }
    } else {
        [3.0, 4.0, 3.0, 4.0, 3.0]
    };
    let bar_color = if active {
        theme::mint()
    } else {
        theme::faint()
    };
    let mut eq = row().gap(2.0).h(13.0).shrink_by(0.0);
    for height in heights {
        eq = eq.child(
            col().w(2.5).h(13.0).child(el().grow(1.0)).child(
                el().w(2.5)
                    .h(height)
                    .radius(1.5)
                    .fill(bar_color)
                    .motion(crate::view::spring_or_none(STATUS_VIZ_SPRING)),
            ),
        );
    }
    eq
}

fn status_bar_shortcut_label(shortcut: &str, strip_alt: bool) -> String {
    let trimmed = shortcut.trim();
    if strip_alt && let Some(rest) = trimmed.strip_prefix("Alt+") {
        return match rest {
            "Left" => "←".to_owned(),
            "Right" => "→".to_owned(),
            "Up" => "↑".to_owned(),
            "Down" => "↓".to_owned(),
            "=" => "+".to_owned(),
            other => other.to_owned(),
        };
    }
    trimmed
        .replace("Alt+Left", "Alt+←")
        .replace("Alt+Right", "Alt+→")
}

fn status_bar_action_group(action: &Action) -> u8 {
    let name = action.icon.as_ref().and_then(|icon| match &icon.source {
        IconSource::Named(name) => Some(name.as_str()),
        _ => None,
    });
    match name.map(str::to_ascii_lowercase).as_deref() {
        Some(
            "play" | "resume" | "pause" | "stop" | "skip-back" | "skip-forward" | "previous"
            | "next",
        ) => 0,
        Some("rewind-15" | "forward-15" | "rewind" | "fast-forward") => 1,
        Some("volume-down" | "volume-up" | "volume-mute" | "volume" | "mute" | "muted") => 2,
        Some(
            "repeat" | "repeat-one" | "repeat-1" | "repeat-off" | "loop" | "loop-one" | "loop-off"
            | "shuffle" | "random",
        ) => 3,
        _ => 4,
    }
}

fn plugin_status_bar_widget(
    s: &AppState,
    plugin: &PluginViewState,
    bar: &StatusBar,
    gpu_spinner: bool,
) -> El {
    let mut container = row()
        .key("plugin-status-bar")
        .h(46.0)
        .px(10.0)
        .gap(9.0)
        .center_y()
        .radius(10.0)
        .fill(if theme::theme_is_light() {
            theme::settings_card_fill()
        } else {
            theme::surface_raised()
        })
        .border(
            1.0,
            if theme::theme_is_light() {
                theme::border_soft()
            } else {
                theme::border_faint()
            },
        )
        .grow(1.0)
        .min_w(0.0);
    if bar.icon.is_some() {
        container = container.child(
            plugin_icon_el(
                s,
                &plugin.plugin_id,
                bar.icon.as_ref(),
                32.0,
                7.0,
                &bar.title,
            )
            .key("status-icon"),
        );
    }
    let mut top_row = row().gap(6.0).center_y().min_w(0.0);
    match bar.activity {
        Some(StatusActivity::Equalizer { active }) => {
            top_row = top_row.child(equalizer_bars(s, active).key("status-activity"));
        }
        Some(StatusActivity::Dot { tone }) => {
            top_row = top_row.child(
                el().size(6.0, 6.0)
                    .key("status-activity")
                    .radius(3.0)
                    .fill(tone_color(tone))
                    .shrink_by(0.0),
            );
        }
        None => {}
    }
    top_row = top_row.child(
        text_glow(
            text(bar.title.clone())
                .font(theme::style(11.5, 620.0))
                .color(theme::ink())
                .min_w(0.0)
                .truncate(),
        )
        .key("status-title"),
    );
    if let Some(badge) = &bar.badge {
        top_row = top_row.child(accessory_el(badge).key("status-badge"));
    }
    let mut info = col()
        .key("status-info")
        .grow(1.0)
        .min_w(0.0)
        .gap(3.0)
        .child(top_row);
    let effective_progress = plugin.effective_status_progress();
    let effective_time = plugin.effective_status_time_label();
    if bar.subtitle.is_some() || effective_progress.is_some() || effective_time.is_some() {
        let mut bottom_row = row().gap(7.0).center_y().min_w(0.0);
        if let Some(subtitle) = &bar.subtitle
            && !subtitle.trim().is_empty()
        {
            bottom_row = bottom_row.child(
                text(subtitle.clone())
                    .key("status-subtitle")
                    .font(theme::style(10.0, 500.0))
                    .color(theme::muted())
                    .min_w(0.0)
                    .truncate(),
            );
        }
        if let Some(time_label) = effective_time {
            bottom_row = bottom_row.child(
                text(time_label)
                    .key("status-time")
                    .font(theme::style(10.0, 540.0))
                    .color(theme::muted())
                    .shrink_by(0.0),
            );
        }
        if let Some(progress) = effective_progress {
            let playing = matches!(
                bar.activity,
                Some(StatusActivity::Equalizer { active: true })
            );
            let fill_color = if playing {
                theme::mint()
            } else {
                theme::accent()
            };
            bottom_row = bottom_row.child(
                row()
                    .key("status-progress")
                    .w(68.0)
                    .h(3.0)
                    .radius(1.5)
                    .fill(theme::veil(0.09))
                    .shrink_by(0.0)
                    .child(
                        el().w(68.0 * progress)
                            .h(3.0)
                            .radius(1.5)
                            .fill(fill_color)
                            .motion(crate::view::spring_or_none(STATUS_VIZ_SPRING)),
                    ),
            );
        }
        info = info.child(bottom_row);
    }
    container = container.child(info);
    if !bar.actions.is_empty() {
        let actions: Vec<&Action> = bar.actions.iter().take(8).collect();
        let shared_alt_prefix = actions.len() >= 2
            && actions.iter().all(|a| {
                a.shortcut
                    .as_deref()
                    .is_some_and(|sc| sc.trim().starts_with("Alt+"))
            });
        if shared_alt_prefix {
            let mut tray = row()
                .key("status-actions")
                .h(32.0)
                .px(4.0)
                .gap(3.0)
                .center_y()
                .radius(8.0)
                .fill(if theme::theme_is_light() {
                    theme::inset_tint()
                } else {
                    theme::veil(0.03)
                })
                .border(1.0, theme::border_faint())
                .shrink_by(0.0)
                .child(
                    row().px(5.0).center_y().child(
                        text("Alt")
                            .font(theme::style(10.5, 660.0))
                            .color(theme::muted()),
                    ),
                )
                .child(el().w(1.0).h(18.0).fill(theme::border_faint()));
            let mut prev_group: Option<u8> = None;
            for (index, action) in actions.iter().enumerate() {
                let group = status_bar_action_group(action);
                if let Some(prev) = prev_group
                    && actions.len() >= 4
                    && prev < 4
                    && group < 4
                    && prev != group
                {
                    tray = tray.child(el().w(1.0).h(18.0).fill(theme::border_faint()));
                }
                prev_group = Some(group);
                let action_clone = (*action).clone();
                let is_pending =
                    plugin.pending_status_action_id.as_deref() == Some(action.id.as_str());
                let icon_key = action.icon.as_ref().and_then(|icon| match &icon.source {
                    IconSource::Named(name) => named_icon_key(name),
                    _ => None,
                });
                let icon_tint = action
                    .icon
                    .as_ref()
                    .and_then(|icon| icon.tint)
                    .map(tone_color)
                    .unwrap_or_else(|| match action.tone {
                        Tone::Success => {
                            if theme::theme_is_light() {
                                theme::green()
                            } else {
                                theme::mint()
                            }
                        }
                        Tone::Muted => theme::faint(),
                        Tone::Warning => theme::amber(),
                        Tone::Danger => theme::rose(),
                        _ => theme::ink(),
                    });
                let mut button = row()
                    .key(format!("plugin-status-action-{index}"))
                    .h(26.0)
                    .px(6.0)
                    .gap(4.0)
                    .center_y()
                    .radius(6.0)
                    .hover_fill(theme::veil(0.10))
                    .preserve_focus_on_press(true)
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        let item_id = s
                            .plugin_view
                            .as_ref()
                            .map(PluginViewState::selected_item_id)
                            .unwrap_or_default();
                        s.execute_plugin_status_action(action_clone.clone(), &item_id, tx);
                    });
                if is_pending {
                    button = button.child(crate::ui_icons::spinner(
                        s.plugin_viz_phase,
                        s.settings.reduced_motion,
                        gpu_spinner,
                        16.0,
                        selected_accent_text(),
                    ));
                } else if let Some(key) = icon_key {
                    button = button.child(crate::ui_icons::icon(key, 16.0, icon_tint));
                } else {
                    button = button.child(
                        text(action.title.clone())
                            .font(theme::style(10.5, 600.0))
                            .color(theme::ink())
                            .min_w(0.0)
                            .truncate(),
                    );
                }
                if let Some(shortcut) = &action.shortcut
                    && !shortcut.trim().is_empty()
                {
                    let label = status_bar_shortcut_label(shortcut, true);
                    button = button.child(
                        text(label)
                            .font(theme::style(10.5, 620.0))
                            .color(theme::muted()),
                    );
                }
                tray = tray.child(button);
            }
            container = container.child(tray);
        } else {
            let mut actions_row = row()
                .key("status-actions")
                .gap(3.0)
                .center_y()
                .shrink_by(0.0);
            for (index, action) in actions.iter().enumerate() {
                let action_clone = (*action).clone();
                let is_pending =
                    plugin.pending_status_action_id.as_deref() == Some(action.id.as_str());
                let icon_key = action.icon.as_ref().and_then(|icon| match &icon.source {
                    IconSource::Named(name) => named_icon_key(name),
                    _ => None,
                });
                let icon_tint = action
                    .icon
                    .as_ref()
                    .and_then(|icon| icon.tint)
                    .map(tone_color)
                    .unwrap_or_else(|| match action.tone {
                        Tone::Success => {
                            if theme::theme_is_light() {
                                theme::green()
                            } else {
                                theme::mint()
                            }
                        }
                        Tone::Muted => theme::faint(),
                        Tone::Warning => theme::amber(),
                        Tone::Danger => theme::rose(),
                        _ => theme::ink(),
                    });
                let mut button = row()
                    .key(format!("plugin-status-action-{index}"))
                    .h(32.0)
                    .px(6.0)
                    .gap(4.0)
                    .center_y()
                    .radius(7.0)
                    .fill(if theme::theme_is_light() {
                        theme::inset_tint()
                    } else {
                        theme::veil(0.04)
                    })
                    .border(1.0, theme::border_faint())
                    .hover_fill(theme::veil(0.09))
                    .preserve_focus_on_press(true)
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        let item_id = s
                            .plugin_view
                            .as_ref()
                            .map(PluginViewState::selected_item_id)
                            .unwrap_or_default();
                        s.execute_plugin_status_action(action_clone.clone(), &item_id, tx);
                    });
                if is_pending {
                    button = button.child(crate::ui_icons::spinner(
                        s.plugin_viz_phase,
                        s.settings.reduced_motion,
                        gpu_spinner,
                        16.0,
                        selected_accent_text(),
                    ));
                } else if let Some(key) = icon_key {
                    button = button.child(crate::ui_icons::icon(key, 16.0, icon_tint));
                } else {
                    button = button.child(
                        text(action.title.clone())
                            .font(theme::style(10.5, 600.0))
                            .color(theme::ink())
                            .min_w(0.0)
                            .truncate(),
                    );
                }
                if let Some(shortcut) = &action.shortcut
                    && !shortcut.trim().is_empty()
                {
                    let label = status_bar_shortcut_label(shortcut, false);
                    button = button.child(
                        text(label)
                            .font(theme::style(10.5, 620.0))
                            .color(theme::muted()),
                    );
                }
                actions_row = actions_row.child(button);
            }
            container = container.child(actions_row);
        }
    }
    container
}

fn loading_pill(s: &AppState, label: &str, gpu_spinner: bool) -> El {
    row()
        .key("plugin-loading")
        .h(24.0)
        .px(9.0)
        .gap(6.0)
        .center_y()
        .shrink_by(0.0)
        .radius(12.0)
        .fill(theme::alpha(theme::accent(), 0.12))
        .border(1.0, theme::alpha(theme::accent(), 0.32))
        .child(crate::ui_icons::spinner(
            s.plugin_viz_phase,
            s.settings.reduced_motion,
            gpu_spinner,
            12.0,
            selected_accent_text(),
        ))
        .child(
            text(label.to_owned())
                .font(theme::style(10.0, 620.0))
                .color(selected_accent_text()),
        )
}

fn loading_state_el(s: &AppState, label: String, gpu_spinner: bool) -> El {
    col()
        .key("plugin-loading-state")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .gap(10.0)
        .child(crate::ui_icons::spinner(
            s.plugin_viz_phase,
            s.settings.reduced_motion,
            gpu_spinner,
            24.0,
            selected_accent_text(),
        ))
        .child(
            text(label)
                .font(theme::style(13.0, 560.0))
                .color(theme::muted()),
        )
}

fn inline_auto_loading_banner(s: &AppState, gpu_spinner: bool) -> El {
    row()
        .key("plugin-inline-loading")
        .w_full()
        .px(10.0)
        .py(5.0)
        .gap(7.0)
        .center_y()
        .child(crate::ui_icons::spinner(
            s.plugin_viz_phase,
            s.settings.reduced_motion,
            gpu_spinner,
            13.0,
            selected_accent_text(),
        ))
        .child(
            text("Loading remaining items...")
                .font(theme::style(10.5, 520.0))
                .color(theme::muted()),
        )
}

fn plugin_toast_banner(toast: &Toast) -> El {
    let (color, symbol) = match toast.style {
        ToastStyle::Info => (theme::iris_soft(), "i"),
        ToastStyle::Success => (theme::mint(), "✓"),
        ToastStyle::Error => (theme::error_text(), "!"),
        ToastStyle::Loading => (theme::amber(), "…"),
    };
    let mut banner = row()
        .key("plugin-toast")
        .w_full()
        .min_h(36.0)
        .px(12.0)
        .py(7.0)
        .gap(9.0)
        .center_y()
        .radius(10.0)
        .fill(theme::alpha(color, 0.12))
        .border(1.0, theme::alpha(color, 0.32))
        .child(
            row()
                .size(20.0, 20.0)
                .radius(10.0)
                .fill(theme::alpha(color, 0.2))
                .center()
                .child(text(symbol).font(theme::style(10.5, 720.0)).color(color)),
        )
        .child(
            text(toast.title.clone())
                .font(theme::style(11.5, 620.0))
                .color(theme::ink())
                .truncate(),
        );
    if let Some(message) = &toast.message
        && !message.trim().is_empty()
    {
        banner = banner.child(
            text(message.clone())
                .font(theme::style(10.5, 480.0))
                .color(theme::muted())
                .min_w(0.0)
                .truncate(),
        );
    }
    banner
}

fn error_banner(message: &str) -> El {
    row()
        .key("plugin-error")
        .w_full()
        .min_h(36.0)
        .px(12.0)
        .py(8.0)
        .gap(9.0)
        .center_y()
        .radius(10.0)
        .fill(theme::alpha(theme::rose(), 0.12))
        .border(1.0, theme::alpha(theme::rose(), 0.32))
        .child(
            text("!")
                .font(theme::style(12.0, 760.0))
                .color(theme::error_text()),
        )
        .child(
            text(message.to_owned())
                .font(theme::style(11.0, 520.0))
                .color(theme::error_text())
                .wrap(),
        )
}

fn entry_filter(entry: &PluginNavEntry) -> Option<&FilterDropdown> {
    match &entry.view {
        View::List(view) => view.filter_dropdown.as_ref(),
        View::Grid(view) => view.filter_dropdown.as_ref(),
        View::Detail(_) | View::Form(_) => None,
    }
}

fn entry_view_title(view: &View) -> &str {
    match view {
        View::List(view) => &view.title,
        View::Grid(view) => &view.title,
        View::Detail(view) => &view.title,
        View::Form(view) => &view.title,
    }
}

fn filter_strip(
    _s: &AppState,
    _plugin: &PluginViewState,
    entry: &PluginNavEntry,
    filter: &FilterDropdown,
) -> El {
    let active = entry.filter_id.clone().or_else(|| filter.value.clone());
    let mut strip = row()
        .key("plugin-filter-bar")
        .w_full()
        .min_h(28.0)
        .gap(6.0)
        .center_y()
        .flex_wrap()
        .role("tablist")
        .label(
            filter
                .placeholder
                .clone()
                .unwrap_or_else(|| "Filter results".to_owned()),
        )
        .focus_group()
        .focus_group_axis(FocusGroupAxis::Horizontal)
        .focus_group_wrap(false);
    for option in &filter.options {
        let selected = active.as_deref() == Some(option.id.as_str());
        let option_id = option.id.clone();
        strip = strip.child(
            row()
                .key(format!("plugin-filter-{}", option.id))
                .role("tab")
                .label(option.label.clone())
                .focusable(true)
                .a11y_selected(selected)
                .h(26.0)
                .px(11.0)
                .radius(13.0)
                .center()
                .fill(if selected {
                    theme::tab_active_fill()
                } else {
                    theme::veil(0.025)
                })
                .border(
                    1.0,
                    if selected {
                        theme::tab_active_border()
                    } else {
                        theme::border_faint()
                    },
                )
                .hover_fill(if selected {
                    theme::alpha(theme::accent(), 0.16)
                } else {
                    theme::veil(0.06)
                })
                .preserve_focus_on_press(true)
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.set_plugin_filter(option_id.clone(), tx);
                })
                .child(
                    text(option.label.clone())
                        .font(theme::style(10.5, 610.0))
                        .color(if selected {
                            theme::selected_ink()
                        } else {
                            theme::muted()
                        }),
                ),
        );
    }
    strip
}

fn plugin_body(
    s: &AppState,
    plugin: &PluginViewState,
    entry: Option<&PluginNavEntry>,
    gpu_spinner: bool,
) -> El {
    let Some(entry) = entry else {
        let message = if plugin.loading {
            format!("Loading {}...", plugin.plugin_name)
        } else if plugin.error.is_some() {
            "The plugin could not render this view".to_owned()
        } else {
            "This plugin returned an empty view".to_owned()
        };
        let mut empty = col()
            .key("plugin-empty-view")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .center()
            .gap(10.0);
        if plugin.loading {
            empty = empty.child(crate::ui_icons::spinner(
                s.plugin_viz_phase,
                s.settings.reduced_motion,
                gpu_spinner,
                24.0,
                selected_accent_text(),
            ));
        }
        return empty
            .child(
                text(message)
                    .font(theme::style(13.0, 600.0))
                    .color(theme::ink()),
            )
            .child(
                text("Press Esc to return to search.")
                    .font(theme::style(10.5, 460.0))
                    .color(theme::muted()),
            );
    };
    let main = match &entry.view {
        View::List(view) => list_view_body(s, plugin, entry, view, gpu_spinner),
        View::Grid(view) => grid_view_body(s, plugin, entry, view, gpu_spinner),
        View::Detail(view) => detail_view_body(s, plugin, entry, view),
        View::Form(view) => form_view_body(s, plugin, entry, view),
    };
    let mut body = row()
        .key("plugin-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(10.0)
        .child(main);
    if plugin.action_panel_open {
        body = body.child(action_drawer(s, plugin, entry));
    }
    body
}

fn empty_state_el(
    s: &AppState,
    plugin_id: &str,
    empty: Option<&EmptyState>,
    default_title: &str,
) -> El {
    let title = empty
        .map(|empty| empty.title.clone())
        .filter(|title| !title.trim().is_empty())
        .unwrap_or_else(|| default_title.to_owned());
    let description = empty
        .and_then(|empty| empty.description.clone())
        .unwrap_or_else(|| "Try a different search or clear the query.".to_owned());
    col()
        .key("plugin-empty-state")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .gap(8.0)
        .child(
            plugin_icon_el(
                s,
                plugin_id,
                empty.and_then(|empty| empty.icon.as_ref()),
                42.0,
                12.0,
                &title,
            )
            .opacity(0.95),
        )
        .child(
            text(title)
                .font(theme::style(14.0, 640.0))
                .color(theme::ink()),
        )
        .child(
            text(description)
                .font(theme::style(11.0, 460.0))
                .color(theme::muted())
                .max_w(360.0)
                .align(rune::Align::Center)
                .wrap(),
        )
}

fn main_scroll(entry: &PluginNavEntry, content: El) -> El {
    let scroll = col()
        .key("plugin-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .scroll_margin(SCROLL_END_PAD)
        .on_scroll_offset_state(|s: &mut AppState, pos: ScrollPos, tx: &mut Tx| {
            if !s.update_plugin_scroll(pos.offset[1], pos.max[1]) {
                tx.live_only();
            }
        })
        .child(content);
    crate::view::scroll_fade_wrap("plugin-scroll-wrap", scroll, entry.scroll_fades, 0.05, 0.07)
}

fn list_view_body(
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
                    let Some(entry) = s.plugin_view.as_ref().and_then(PluginViewState::top) else {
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
                    let Some(plugin) = s.plugin_view.as_ref() else {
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
                            el().w_full().pb(4.0).child(list_row(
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
                let Some(entry) = s.plugin_view.as_ref().and_then(PluginViewState::top) else {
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

fn section_header(key: String, title: &str, subtitle: Option<&str>) -> El {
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

fn list_row(s: &AppState, plugin_id: &str, item: &ListItem, index: usize, selected: bool) -> El {
    // When the split detail pane holds keyboard focus, the list selection
    // dims so the focus location is obvious (mirroring the pushed
    // DetailView's focused-pane border pattern).
    let pane_focused = selected
        && s.plugin_view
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

fn selected_load_more(plugin: &PluginViewState) -> bool {
    plugin.selected_is_load_more()
}

fn load_more_row(selected: bool, label: &str, cursor: Option<&str>) -> El {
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

fn grid_view_body(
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

fn grid_surface_fit(fit: ImageFit) -> SurfaceFit {
    // Rune names object-fit: cover as `Fill` and object-fit: contain as `Fit`.
    match fit {
        ImageFit::Cover => SurfaceFit::Fill,
        ImageFit::Contain => SurfaceFit::Fit,
    }
}

fn grid_tile(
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
        .child(image)
        .child(caption)
}

fn grid_load_more_tile(selected: bool, image_height: f32) -> El {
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

fn split_detail_pane(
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
        .on_press(|s: &mut AppState, tx: &mut Tx| s.set_plugin_split_detail_focus(true, tx));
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
            entry.split_detail_scroll_fades,
            0.05,
            0.06,
        )
    })
}

fn detail_hero(s: &AppState, plugin_id: &str, icon: &IconRef, height: f32, label: &str) -> El {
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

fn metadata_item_el(plugin_id: &str, item: &MetadataItem, key: String) -> El {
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

fn detail_view_body(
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
        entry.detail_meta_scroll_fades,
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
        .child(main_pane)
        .child(metadata_panel)
}

fn form_view_body(
    s: &AppState,
    _plugin: &PluginViewState,
    entry: &PluginNavEntry,
    view: &runecall_plugin_proto::ui::FormView,
) -> El {
    let mut form = col()
        .key("plugin-form")
        .w_full()
        .gap(10.0)
        .pb(SCROLL_END_PAD);
    if view.fields.is_empty() {
        form = form.child(
            col().w_full().padding(18.0).center().child(
                text("This form has no fields.")
                    .font(theme::style(12.0, 520.0))
                    .color(theme::muted()),
            ),
        );
    }
    for (index, field) in view.fields.iter().enumerate() {
        form = form.child(form_field_el(s, field, index, entry));
    }
    let submit_label = if view.submit_label.trim().is_empty() {
        "Submit"
    } else {
        &view.submit_label
    };
    let submit = row()
        .key("plugin-form-submit")
        .role("button")
        .label(submit_label.to_owned())
        .focusable(true)
        .h(40.0)
        .px(18.0)
        .gap(8.0)
        .center_y()
        .radius(10.0)
        .fill(theme::alpha(theme::green(), 0.14))
        .border(1.0, theme::alpha(theme::green(), 0.4))
        .hover_fill(theme::alpha(theme::green(), 0.2))
        .preserve_focus_on_press(true)
        .on_key(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            if matches!(ev.key, Key::Enter) || matches!(&ev.key, Key::Text(t) if t == " ") {
                s.submit_plugin_form_ui(tx);
                return true;
            }
            false
        })
        .on_press(|s: &mut AppState, tx: &mut Tx| s.submit_plugin_form_ui(tx))
        .child(
            text(submit_label.to_owned())
                .font(theme::style(12.5, 650.0))
                .color(theme::green_soft()),
        )
        .child(
            row()
                .h(20.0)
                .px(6.0)
                .radius(5.0)
                .center()
                .fill(theme::veil(0.05))
                .border(1.0, theme::border_faint())
                .child(
                    text("Ctrl+Enter")
                        .font(theme::style(9.0, 560.0))
                        .color(theme::muted()),
                ),
        );
    let quick_actions: Vec<Action> = view
        .actions
        .as_ref()
        .into_iter()
        .flat_map(|panel| panel.sections.iter())
        .flat_map(|section| section.actions.iter())
        .filter(|action| {
            action.confirm.is_none()
                && action.tone != Tone::Danger
                && !matches!(action.kind, ActionKind::SubmitForm)
        })
        .take(3)
        .cloned()
        .collect();
    let mut action_row = row().w_full().gap(8.0).center_y().flex_wrap().child(submit);
    for action in &quick_actions {
        action_row = action_row.child(form_quick_action_button(action));
    }
    if quick_actions.is_empty() {
        action_row = action_row.child(
            text("Fields marked * are required")
                .font(theme::style(10.0, 460.0))
                .color(theme::faint()),
        );
        form = form.child(action_row);
    } else {
        form = form.child(action_row).child(
            text("Fields marked * are required")
                .font(theme::style(10.0, 460.0))
                .color(theme::faint()),
        );
    }
    col()
        .key("plugin-form-view")
        .directional_focus()
        .w_full()
        .h_full()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .child(main_scroll(entry, form))
}

fn form_quick_action_button(action: &Action) -> El {
    let is_accent = action.tone == Tone::Accent;
    let is_link = matches!(action.kind, ActionKind::OpenUri { .. });
    let fill = if is_accent {
        theme::alpha(theme::accent(), 0.12)
    } else {
        theme::veil(0.04)
    };
    let border = if is_accent {
        theme::alpha(theme::accent(), 0.36)
    } else {
        theme::border_soft()
    };
    let text_color = if is_accent {
        theme::accent_soft()
    } else {
        theme::ink()
    };
    let key_action = action.clone();
    let press_action = action.clone();
    let mut button = row()
        .key(format!("plugin-form-action-{}", action.id))
        .role("button")
        .label(action.title.clone())
        .focusable(true)
        .h(40.0)
        .px(13.0)
        .gap(6.0)
        .center_y()
        .radius(10.0)
        .fill(fill)
        .border(1.0, border)
        .hover_fill(theme::veil(0.08))
        .preserve_focus_on_press(true)
        .on_key(move |s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            if matches!(ev.key, Key::Enter) || matches!(&ev.key, Key::Text(t) if t == " ") {
                s.invoke_plugin_form_action(key_action.clone(), tx);
                return true;
            }
            false
        })
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            s.invoke_plugin_form_action(press_action.clone(), tx);
        })
        .child(
            text(action.title.clone())
                .font(theme::style(12.0, 580.0))
                .color(text_color),
        );
    if is_link {
        button = button.child(
            text("↗")
                .font(theme::style(11.0, 620.0))
                .color(if is_accent {
                    theme::accent()
                } else {
                    theme::muted()
                }),
        );
    }
    button
}

fn form_field_el(s: &AppState, field: &FormField, index: usize, entry: &PluginNavEntry) -> El {
    let mut block = col()
        .key(format!("plugin-form-field-{}", field.id))
        .w_full()
        .gap(5.0)
        .padding(11.0)
        .radius(11.0)
        .fill(
            if entry.form_focus_index == index && field.error.is_some() {
                theme::alpha(theme::rose(), 0.06)
            } else {
                theme::veil(0.018)
            },
        )
        .border(
            1.0,
            if field.error.is_some() {
                theme::alpha(theme::rose(), 0.4)
            } else {
                theme::border_faint()
            },
        );
    let mut label_row = row().w_full().gap(4.0).center_y().child(
        text(field.label.clone())
            .font(theme::style(12.0, 620.0))
            .color(theme::ink()),
    );
    if field.required {
        label_row = label_row.child(
            text("*")
                .font(theme::style(12.0, 700.0))
                .color(theme::rose()),
        );
    }
    block = block.child(label_row);
    if let Some(description) = &field.description
        && !description.trim().is_empty()
    {
        block = block.child(
            text(description.clone())
                .font(theme::style(10.5, 460.0))
                .color(theme::muted())
                .wrap(),
        );
    }
    block = block.child(form_control_el(s, field));
    if let Some(error) = &field.error {
        block = block.child(
            row()
                .key(format!("plugin-form-error-{}", field.id))
                .w_full()
                .min_h(28.0)
                .px(9.0)
                .py(6.0)
                .gap(7.0)
                .center_y()
                .radius(8.0)
                .fill(theme::alpha(theme::rose(), 0.12))
                .border(1.0, theme::alpha(theme::rose(), 0.32))
                .child(
                    text("!")
                        .font(theme::style(10.5, 760.0))
                        .color(theme::error_text()),
                )
                .child(
                    text(error.clone())
                        .font(theme::style(10.5, 560.0))
                        .color(theme::error_text())
                        .wrap(),
                ),
        );
    }
    block
}

fn input_box(height: f32, error: bool) -> El {
    row()
        .w_full()
        .min_h(height)
        .px(11.0)
        .py(9.0)
        .center_y()
        .radius(9.0)
        .fill(theme::inset_tint())
        .border(
            1.0,
            if error {
                theme::alpha(theme::rose(), 0.45)
            } else {
                theme::border_soft()
            },
        )
}

fn input_text(value: &str, placeholder: Option<&str>, masked: bool, error: bool) -> El {
    if masked {
        if value.is_empty() {
            return text(placeholder.unwrap_or("Enter a value...").to_owned())
                .font(theme::style(12.0, 480.0))
                .color(theme::faint());
        }
        let count = value.chars().count().min(28);
        return text("•".repeat(count))
            .font(theme::style(13.0, 640.0))
            .color(theme::ink());
    }
    if value.is_empty() {
        let _ = error;
        return text(placeholder.unwrap_or("Start typing...").to_owned())
            .font(theme::style(12.0, 460.0))
            .color(theme::faint());
    }
    text(value.to_owned())
        .font(theme::style(12.0, 500.0))
        .color(theme::ink())
        .wrap()
}

fn on_plugin_form_input_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let ctrl = ev.mods.ctrl || ev.mods.cmd;
    if ev.key == Key::Escape {
        s.handle_escape(tx);
        return true;
    }
    if ctrl && !ev.mods.shift && matches!(&ev.key, Key::Command('k')) {
        s.toggle_plugin_action_panel(tx);
        return true;
    }
    if ctrl && !ev.mods.shift && matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("k")) {
        s.toggle_plugin_action_panel(tx);
        return true;
    }
    if ctrl && !ev.mods.shift && ev.key == Key::Enter {
        s.submit_plugin_form_ui(tx);
        return true;
    }
    false
}

fn plugin_form_text_input(
    s: &AppState,
    field: &FormField,
    placeholder: Option<&str>,
    error: bool,
    multiline: bool,
    secure: bool,
) -> El {
    let Some(edit) = s.plugin_form_edits.get(&field.id) else {
        let value = match &field.kind {
            FormFieldKind::Text { value, .. }
            | FormFieldKind::Password { value, .. }
            | FormFieldKind::TextArea { value, .. } => value.as_str(),
            _ => "",
        };
        let fallback = input_text(value, placeholder, secure, error);
        return if multiline {
            input_box(88.0, error).items_start().child(fallback)
        } else {
            input_box(38.0, error).child(fallback)
        };
    };
    let edit_id = field.id.clone();
    let change_id = field.id.clone();
    let placeholder = placeholder
        .filter(|text| !text.trim().is_empty())
        .unwrap_or("")
        .to_owned();
    let mut input = text_input(edit, theme::style(12.0, 500.0))
        .key(format!("plugin-form-input-{}", field.id))
        .label(field.label.clone())
        .grow(1.0)
        .min_w(0.0)
        .color(theme::ink())
        .placeholder(placeholder, theme::faint())
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit_opt(move |s: &mut AppState| s.plugin_form_edits.get_mut(&edit_id))
        .on_input_change(move |s: &mut AppState, tx: &mut Tx| {
            s.on_plugin_form_field_changed(&change_id, tx);
        })
        .on_input_key(on_plugin_form_input_key);
    if secure {
        input = input.secure();
    }
    if !multiline {
        input = input.single_line();
    }
    if multiline {
        let input = input.min_h(64.0).w_full();
        return input_box(88.0, error).items_start().child(input);
    }
    input_box(38.0, error).child(input)
}

fn form_control_el(s: &AppState, field: &FormField) -> El {
    let error = field.error.is_some();
    match &field.kind {
        FormFieldKind::Text { placeholder, .. } => {
            plugin_form_text_input(s, field, placeholder.as_deref(), error, false, false)
        }
        FormFieldKind::Password { placeholder, .. } => {
            plugin_form_text_input(s, field, placeholder.as_deref(), error, false, true)
        }
        FormFieldKind::TextArea { placeholder, .. } => {
            plugin_form_text_input(s, field, placeholder.as_deref(), error, true, false)
        }
        FormFieldKind::Checkbox {
            value,
            checkbox_label,
        } => {
            let field_id = field.id.clone();
            let key_field_id = field.id.clone();
            let label_text = checkbox_label
                .clone()
                .filter(|label| !label.trim().is_empty())
                .unwrap_or_else(|| field.label.clone());
            row()
                .key(format!("plugin-form-check-{}", field.id))
                .role("checkbox")
                .label(label_text.clone())
                .focusable(true)
                .a11y_selected(*value)
                .w_full()
                .min_h(34.0)
                .px(4.0)
                .gap(9.0)
                .center_y()
                .radius(8.0)
                .preserve_focus_on_press(true)
                .on_key(move |s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
                    if matches!(ev.key, Key::Enter) || matches!(&ev.key, Key::Text(t) if t == " ") {
                        s.toggle_plugin_form_checkbox(&key_field_id, tx);
                        return true;
                    }
                    false
                })
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.toggle_plugin_form_checkbox(&field_id, tx);
                })
                .child(
                    row()
                        .size(19.0, 19.0)
                        .radius(5.0)
                        .center()
                        .fill(if *value {
                            theme::accent()
                        } else {
                            theme::veil(0.04)
                        })
                        .border(
                            1.0,
                            if *value {
                                theme::accent()
                            } else if error {
                                theme::alpha(theme::rose(), 0.55)
                            } else {
                                theme::border_soft()
                            },
                        )
                        .child(
                            text(if *value { "✓" } else { "" })
                                .font(theme::style(11.0, 760.0))
                                .color(theme::panel_solid()),
                        ),
                )
                .child(
                    text(label_text)
                        .font(theme::style(11.5, 500.0))
                        .color(theme::ink()),
                )
        }
        FormFieldKind::Dropdown { value, options } => {
            let selected_label = value
                .as_deref()
                .and_then(|current| {
                    options
                        .iter()
                        .find(|option| option.id == current)
                        .map(|option| option.label.clone())
                })
                .or_else(|| options.first().map(|option| option.label.clone()))
                .unwrap_or_else(|| "Select an option".to_owned());
            let field_id = field.id.clone();
            let key_field_id = field.id.clone();
            input_box(38.0, error)
                .key(format!("plugin-form-drop-{}", field.id))
                .role("combobox")
                .label(field.label.clone())
                .focusable(true)
                .justify_between()
                .preserve_focus_on_press(true)
                .on_key(
                    move |s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| match &ev.key {
                        Key::Enter | Key::Right | Key::Down => {
                            s.cycle_plugin_form_dropdown(&key_field_id, 1, tx);
                            true
                        }
                        Key::Text(t) if t == " " => {
                            s.cycle_plugin_form_dropdown(&key_field_id, 1, tx);
                            true
                        }
                        Key::Left | Key::Up => {
                            s.cycle_plugin_form_dropdown(&key_field_id, -1, tx);
                            true
                        }
                        _ => false,
                    },
                )
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.cycle_plugin_form_dropdown(&field_id, 1, tx);
                })
                .child(
                    text(selected_label)
                        .font(theme::style(12.0, 520.0))
                        .color(if options.is_empty() {
                            theme::faint()
                        } else {
                            theme::ink()
                        })
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(
                    text("▾")
                        .font(theme::style(11.0, 600.0))
                        .color(theme::muted())
                        .shrink_by(0.0),
                )
        }
    }
}

fn plugin_selected_title(plugin: &PluginViewState, entry: &PluginNavEntry) -> String {
    if let Some(item) = plugin.selected_list_item() {
        return item.title;
    }
    if let Some(item) = plugin.selected_grid_item() {
        return item.title;
    }
    entry_view_title(&entry.view).to_owned()
}

fn action_drawer(s: &AppState, plugin: &PluginViewState, entry: &PluginNavEntry) -> El {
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

pub(crate) fn plugin_confirm_overlay(s: &AppState) -> Option<El> {
    let plugin = s.plugin_view.as_ref()?;
    let pending = plugin.pending_confirm.as_ref()?;
    let dialog = &pending.dialog;
    Some(confirm_modal(dialog, pending.focus_cancel))
}

fn confirm_modal(dialog: &ConfirmDialog, focus_cancel: bool) -> El {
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

fn dialog_button(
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

#[cfg(test)]
mod tests {
    use super::*;

    fn action_with_icon(name: &str) -> Action {
        Action {
            id: name.to_owned(),
            title: name.to_owned(),
            icon: Some(IconRef {
                source: IconSource::Named(name.to_owned()),
                tint: None,
                rounded: false,
            }),
            shortcut: None,
            footer_hint: false,
            tone: Tone::default(),
            confirm: None,
            kind: ActionKind::Callback {
                payload: serde_json::Value::Null,
            },
        }
    }

    #[test]
    fn status_bar_shortcut_label_strips_alt_when_requested() {
        assert_eq!(status_bar_shortcut_label("Alt+1", true), "1");
        assert_eq!(status_bar_shortcut_label("Alt+2", true), "2");
        assert_eq!(status_bar_shortcut_label("Alt+Left", true), "←");
        assert_eq!(status_bar_shortcut_label("Alt+Right", true), "→");
        assert_eq!(status_bar_shortcut_label("Alt+Up", true), "↑");
        assert_eq!(status_bar_shortcut_label("Alt+Down", true), "↓");
        assert_eq!(status_bar_shortcut_label("Alt+=", true), "+");
        assert_eq!(status_bar_shortcut_label("Alt+-", true), "-");
        assert_eq!(status_bar_shortcut_label(" Ctrl+P ", true), "Ctrl+P");
    }

    #[test]
    fn status_bar_shortcut_label_keeps_alt_when_not_stripped() {
        assert_eq!(status_bar_shortcut_label("Alt+1", false), "Alt+1");
        assert_eq!(status_bar_shortcut_label("Alt+Left", false), "Alt+←");
        assert_eq!(status_bar_shortcut_label("Alt+Right", false), "Alt+→");
        assert_eq!(status_bar_shortcut_label("Alt+=", false), "Alt+=");
    }

    #[test]
    fn status_bar_action_group_classifies_icons() {
        assert_eq!(status_bar_action_group(&action_with_icon("play")), 0);
        assert_eq!(status_bar_action_group(&action_with_icon("PAUSE")), 0);
        assert_eq!(status_bar_action_group(&action_with_icon("skip-back")), 0);
        assert_eq!(
            status_bar_action_group(&action_with_icon("skip-forward")),
            0
        );
        assert_eq!(status_bar_action_group(&action_with_icon("rewind-15")), 1);
        assert_eq!(status_bar_action_group(&action_with_icon("forward-15")), 1);
        assert_eq!(status_bar_action_group(&action_with_icon("volume-down")), 2);
        assert_eq!(status_bar_action_group(&action_with_icon("volume-up")), 2);
        assert_eq!(status_bar_action_group(&action_with_icon("repeat")), 3);
        assert_eq!(status_bar_action_group(&action_with_icon("repeat-one")), 3);
        assert_eq!(status_bar_action_group(&action_with_icon("repeat-off")), 3);
        assert_eq!(status_bar_action_group(&action_with_icon("shuffle")), 3);
        assert_eq!(status_bar_action_group(&action_with_icon("volume-mute")), 2);
        assert_eq!(status_bar_action_group(&action_with_icon("star")), 4);
    }

    #[test]
    fn common_plugin_named_icons_resolve() {
        for name in [
            "plug",
            "search",
            "refresh",
            "plus",
            "trash",
            "check",
            "x",
            "external-link",
            "heart",
            "star",
            "download",
            "upload",
            "globe",
            "lock",
            "shuffle",
            "volume-mute",
            "music",
            "repeat",
            "repeat-one",
            "repeat-off",
        ] {
            let key = named_icon_key(name).unwrap_or_else(|| panic!("missing icon key for {name}"));
            let _ = crate::ui_icons::icon(key, 16.0, theme::ink());
        }
    }
}
