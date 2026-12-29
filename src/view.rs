//! Pure Rune view: compact command deck with dashboard, view breadcrumb, virtualised rows,
//! split clipboard preview, Action Panel, settings sub-views, modal, and footer.

use std::borrow::Cow;
use std::cell::Cell;
use std::num::NonZeroU8;
use std::sync::OnceLock;

use rune::{
    Align, Color, Cx, El, ElementShader, FocusGroupAxis, GrowthSpec, Key, KeyEvent, Link,
    RenderTier, ScrollPos, ScrollSpec, ShaderSpec, ShaderStatus, Span, SpanFamily, Spring,
    SpringPair, SurfaceFit, SystemMaterial, TextEdit, Transition, Tx, col, el, row, text,
    text_input,
};

use crate::app::{AppState, ListEntry};
use crate::eval::live::weather;
use crate::file_index;
use crate::file_preview::FilePreviewContent;
use crate::model::{
    Action, BuiltinAction, ClipEntry, ClipKind, LaunchTarget, Modal, NewEntryKind, NoticeTone,
    ResultRow, RowKind, Scope, SubView,
};
use crate::theme::{
    self, CALC_CARD_HEIGHT, CARD_RADIUS, ENTRANCE_FADE, ENTRANCE_LIFT, ENTRANCE_RISE,
    FOOTER_HEIGHT, HEADER_HEIGHT, ICON_SIZE, PANEL_INSET, PANEL_WIDTH, ROW_HEIGHT, SECTION_HEIGHT,
    SPLIT_LIST_WIDTH, WINDOW_SIZE,
};

mod action_drawer;
mod chrome;
mod emoji;
mod markdown;
mod settings;
mod subviews;
mod weather_view;

pub use action_drawer::action_glow_shader_spec;
pub(crate) use action_drawer::{ActionGlowEnv, action_glow_layer_with_key};
use action_drawer::{
    action_drawer_overlay, action_glow_env, footer_actions_button, plugin_footer_actions_button,
    row_action_cue,
};
pub use chrome::placeholder_for;
use chrome::{
    TOOL_ICON_SIZE, header, issue_banners, notice_strip, plugin_permission_update_banner,
    quicklink_arg_bar, row_enter_anim, scope_icon, search_status_wake, text_glow,
};
pub(crate) use chrome::{enter_anim, scroll_fade_wrap, tab_enter_anim};
use emoji::{emoji_dropdown_overlay, emoji_footer, emoji_picker_view};
pub(crate) use markdown::markdown_view;
pub(crate) use settings::file_drive_key;
pub use settings::settings_window_view;
use settings::{small_button, subview_title};
use subviews::subview_body;
use weather_view::{weather_attribution, weather_data_attribution, weather_unit_bar, weather_view};

pub const QUERY_KEY: &str = "query";
/// Extra breathing room at the end of scrollable surfaces so the bottom fade mask never sits on
/// the last interactive row or its label. Pair with `scroll_margin` on the same viewport.
const SCROLL_END_PAD: f32 = crate::app::SCROLL_END_PAD;

thread_local! {
    static REDUCED_MOTION: Cell<bool> = const { Cell::new(false) };
}

struct MotionGuard(bool);

impl MotionGuard {
    fn enter(reduced: bool) -> Self {
        let prev = REDUCED_MOTION.replace(reduced);
        Self(prev)
    }
}

impl Drop for MotionGuard {
    fn drop(&mut self) {
        REDUCED_MOTION.set(self.0);
    }
}

fn reduced_motion() -> bool {
    REDUCED_MOTION.get()
}

pub(crate) fn spring_or_none(s: Spring) -> Spring {
    if reduced_motion() { Spring::NONE } else { s }
}

/// Input handler installed on the search field.
pub fn on_query_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    s.handle_query_key(ev, tx)
}

/// Input handler installed on the Action Panel filter field.
pub fn on_panel_filter_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    s.handle_panel_filter_key(ev, tx)
}

/// Root view function passed to `AppSpec`.
pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let _motion_guard = MotionGuard::enter(s.settings.reduced_motion);
    // Keyboard-first menus: Return activates the focused control like a click, and every
    // focusable control uses the theme accent ring unless it draws its own highlight.
    cx.press_on_return();
    cx.focus_ring(2.0, 1.0, theme::accent());
    if !s.visible {
        if s.settings_window_open && (s.settings_window.is_none() || rune::is_headless()) {
            return settings_window_view(s, cx);
        }
        return el().key("root").w_full().h_full();
    }
    match s.aero_raw_scene {
        crate::aero::AeroRawScene::None => {}
        crate::aero::AeroRawScene::Base => {
            return row()
                .key("root")
                .w_full()
                .h_full()
                .child(crate::aero::backdrop_base_raw());
        }
        crate::aero::AeroRawScene::FirstFrame => {
            return row()
                .key("root")
                .w_full()
                .h_full()
                .child(crate::aero::backdrop_raw());
        }
    }

    let lift = if s.entered || s.settings.reduced_motion {
        0.0
    } else {
        ENTRANCE_LIFT
    };
    let opacity = if s.entered || s.settings.reduced_motion {
        1.0
    } else {
        0.0
    };
    let stationary_weather = s.subview == Some(SubView::Weather) && s.weather_stationary;
    let card_motion = if stationary_weather {
        Spring::NONE
    } else {
        spring_or_none(Spring::new(0.22, 0.0))
    };
    let entrance_motion = if stationary_weather {
        Spring::NONE
    } else {
        spring_or_none(ENTRANCE_RISE)
    };
    let fade_motion = if stationary_weather {
        Spring::NONE
    } else {
        spring_or_none(ENTRANCE_FADE)
    };

    let render_tier = cx.render_tier();
    let glow_env = action_glow_env(cx);
    let gpu_spinner = !reduced_motion()
        && !rune::is_headless()
        && render_tier != Some(RenderTier::SoftwareCpu)
        && cx.shader_status(&crate::ui_icons::spinner_shader_spec()) != ShaderStatus::Failed;

    let content = col()
        .key("content")
        .w_full()
        .h_full()
        .radius(CARD_RADIUS)
        .continuous_corners()
        .clip_rounded(CARD_RADIUS)
        .child(header(s))
        .children(quicklink_arg_bar(s))
        .child(search_status_wake(s))
        .child(el().h(1.0).w_full().fill(theme::border_faint()))
        .children(issue_banners(s))
        .children(plugin_permission_update_banner(s))
        .child(body(s, gpu_spinner))
        .children(notice_strip(s.notice.as_ref()))
        .child(el().h(1.0).w_full().fill(theme::border_faint()))
        .child(footer(s, glow_env));

    let animated_backdrop = theme::animated_backdrop_enabled();
    let mut card = col()
        .key("card")
        .w_full()
        .h_full()
        .radius(CARD_RADIUS)
        .continuous_corners();
    if theme::acrylic_enabled() {
        card = card.system_material(SystemMaterial::Popover);
    }
    let mut card = card
        .fill(if animated_backdrop {
            Color::TRANSPARENT
        } else {
            theme::panel_tint()
        })
        .border(1.0, theme::border_soft())
        .motion(card_motion)
        .offset(0.0, lift)
        .offset_motion(entrance_motion)
        .opacity(opacity)
        .opacity_motion(fade_motion);
    if animated_backdrop {
        let shader_status = cx.shader_status(&crate::aero::shader_spec());
        card = card.child(crate::aero::backdrop(
            &s.aero,
            s.settings.reduced_motion,
            shader_status,
            render_tier,
        ));
    }
    let card = card.child(content);

    let mut root = row()
        .key("root")
        .w_full()
        .h_full()
        .padding(PANEL_INSET)
        .child(card);
    if s.render_launcher_modal()
        && let Some(modal) = modal_overlay(s, glow_env)
    {
        root = root.child(modal);
    }
    if let Some(dropdown) = emoji_dropdown_overlay(s) {
        root = root.child(dropdown);
    }
    if let Some(modal) = crate::plugin_view::plugin_confirm_overlay(s) {
        root = root.child(modal);
    }
    root
}

// ---- Body & panes ----------------------------------------------------------------------------

fn body(s: &AppState, gpu_spinner: bool) -> El {
    let mut row_el = row().key("body").w_full().grow(1.0).min_h(0.0);
    if let Some(subview) = s.subview {
        return row_el
            .child(subview_body(s, subview, gpu_spinner))
            .key("body");
    }
    let show_drawer = s.panel_open && s.selected_row().is_some();
    if s.scope == Scope::Emoji {
        return row_el.child(emoji_picker_view(s));
    }
    if s.scope == Scope::Clipboard {
        let list_pane = col()
            .w(SPLIT_LIST_WIDTH)
            .h_full()
            .child(clip_filter_bar(s))
            .child(col().w_full().grow(1.0).min_h(0.0).child(results_area(s)));
        if s.results.is_empty() {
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
    if s.results.is_empty() {
        return row_el.child(main_pane(s));
    }
    let file_preview_visible = s.subview.is_none()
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
        .file_preview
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
    if s.results.is_empty() {
        empty_state(s)
    } else {
        results_area(s)
    }
}

fn results_area(s: &AppState) -> El {
    if s.results.is_empty() {
        return empty_state(s);
    }
    let count = s.entries.len();
    let list = col()
        .key("results-list")
        .w_full()
        .role("listbox")
        .label(format!("{} results", s.results.len()))
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            ROW_HEIGHT,
            |_s: &AppState, i| Cow::Owned(format!("list-{i}")),
            |s: &AppState, i| list_entry_el(s, i),
        )
        .virtual_row_heights(|s: &AppState, i| match s.entries.get(i) {
            Some(ListEntry::Header { .. }) => SECTION_HEIGHT,
            Some(ListEntry::Row(row_index))
                if s.results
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
            if !s.update_list_scroll(pos.offset[1], pos.max[1], pos.viewport[1]) {
                tx.live_only();
            }
        })
        .child(list);
    let mut list_wrap = col().grow(1.0).min_w(0.0).h_full().min_h(0.0).child(scroll);
    let top_fade = if overflow && s.list_fade_top {
        0.05
    } else {
        0.0
    };
    let bottom_fade = if overflow && (!s.list_scroll_measured || s.list_fade_bottom) {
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
    if s.list_scroll_measured {
        return (s.list_scroll_max, s.list_scroll_viewport);
    }
    if s.scope == Scope::Emoji && s.subview.is_none() {
        // Match the picker geometry for the active tab: emoticons use 3 columns and shorter
        // tiles, so estimating with the emoji grid constants misreports overflow and scroll range.
        let tile_h = if s.emoji_tab == crate::emoji::EmojiTab::Emoticons {
            crate::emoji::EMOTICON_TILE_HEIGHT
        } else {
            crate::emoji::GRID_TILE_HEIGHT
        };
        let rows = crate::emoji::grid_rows(
            s.results.len(),
            s.emoji_pinned_count(),
            s.emoji_grid_columns(),
        );
        let content: f32 = rows
            .iter()
            .map(|row| {
                if row.header.is_some() {
                    crate::emoji::GRID_HEADER_HEIGHT
                } else {
                    tile_h
                }
            })
            .sum::<f32>()
            + 12.0;
        let card_h = WINDOW_SIZE.1 - 2.0 * PANEL_INSET;
        let mut reserved = HEADER_HEIGHT + FOOTER_HEIGHT + 2.0 + 44.0 + 12.0;
        if s.has_persistent_issues() {
            reserved += 38.0;
        }
        if s.notice.is_some() {
            reserved += 34.0;
        }
        let viewport = (card_h - reserved).max(1.0);
        return ((content - viewport).max(0.0), viewport);
    }
    // Headless snapshots may capture before scroll callbacks run: estimate the same viewport.
    let content: f32 = s
        .entries
        .iter()
        .map(|entry| match entry {
            ListEntry::Header { .. } => SECTION_HEIGHT,
            ListEntry::Row(index) => {
                if s.results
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
    if s.scope == Scope::Clipboard {
        reserved += 30.0;
    }
    if s.has_persistent_issues() {
        reserved += 38.0;
    }
    if s.notice.is_some() {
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

fn list_scrollbar(s: &AppState) -> El {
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
                .live_offset(&s.list_scroll_thumb_offset)
                .w(3.0)
                .h(thumb_h)
                .radius(1.5)
                .fill(theme::veil(0.30)),
        )
}

fn list_entry_el(s: &AppState, entry_index: usize) -> El {
    match s.entries.get(entry_index) {
        Some(ListEntry::Header { section }) => section_header(s, *section),
        Some(ListEntry::Row(row_index)) => match s.results.get(*row_index) {
            Some(result) if result.kind == RowKind::Calculator => calc_card(s, *row_index, result),
            Some(result) if s.scope == Scope::Clipboard && result.kind == RowKind::Clipboard => {
                if let Some(clip) = row_clip(s, result) {
                    clipboard_row(s, *row_index, result, &clip)
                } else {
                    result_row(s, *row_index, result)
                }
            }
            Some(result) => result_row(s, *row_index, result),
            None => el().h(ROW_HEIGHT),
        },
        None => el().h(0.0),
    }
}

fn clip_filter_bar(s: &AppState) -> El {
    let mut bar = row()
        .key("clip-filter-bar")
        .w_full()
        .h(30.0)
        .px(8.0)
        .gap(3.0)
        .center_y();
    for filter in crate::model::ClipFilter::ALL {
        let active = s.clip_filter == filter;
        bar = bar.child(
            row()
                .key(format!("clip-filter-{}", filter.label().to_lowercase()))
                .role("button")
                .label(format!("Filter clipboard by {}", filter.label()))
                .h(20.0)
                .px(7.0)
                .radius(5.0)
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
                .hover_fill(if active {
                    theme::tab_active_fill()
                } else {
                    theme::veil(0.05)
                })
                .motion(spring_or_none(theme::TAB_MOTION))
                .preserve_focus_on_press(true)
                .on_press(move |s: &mut AppState, tx: &mut Tx| s.set_clip_filter(filter, tx))
                .child(
                    text(filter.label())
                        .font(theme::style(10.0, 600.0))
                        .color(if active { theme::ink() } else { theme::muted() }),
                ),
        );
    }
    bar = bar.child(el().grow(1.0)).child(
        text("Ctrl+T")
            .font(theme::style(9.0, 600.0))
            .color(theme::faint()),
    );
    col()
        .w_full()
        .child(bar)
        .child(el().w_full().h(1.0).fill(theme::border_faint()))
}

fn section_header(s: &AppState, section: crate::model::Section) -> El {
    let mut header = row()
        .key(format!("section-{}", section.label()))
        .w_full()
        .h(SECTION_HEIGHT)
        .px(11.0)
        .gap(5.0)
        .center_y()
        .role("heading")
        .label(section.label())
        .transition(row_enter_anim(s, 4.0))
        .child(text_glow(
            text("$")
                .font(theme::style(10.0, 700.0))
                .color(theme::prompt_green()),
        ))
        .child(text_glow(
            text(section.label().to_uppercase())
                .font(theme::style(9.5, 700.0))
                .color(theme::faint()),
        ));
    let alias = match section {
        crate::model::Section::OpenWindows => Some(crate::model::view_keyword_for(
            Scope::Windows,
            &s.local.view_keywords,
        )),
        crate::model::Section::Clipboard => Some(crate::model::view_keyword_for(
            Scope::Clipboard,
            &s.local.view_keywords,
        )),
        crate::model::Section::Commands => Some(crate::model::view_keyword_for(
            Scope::Commands,
            &s.local.view_keywords,
        )),
        crate::model::Section::Applications => Some(crate::model::view_keyword_for(
            Scope::Applications,
            &s.local.view_keywords,
        )),
        crate::model::Section::Actions => Some(crate::model::view_keyword_for(
            Scope::System,
            &s.local.view_keywords,
        )),
        _ => section.alias().map(str::to_owned),
    };
    if let Some(alias) = alias {
        let prefix = format!("{alias} ");
        header = header.child(
            alias_badge(&alias)
                .role("button")
                .label(format!("Filter to {} ({prefix})", section.label()))
                .hover_fill(theme::alpha(theme::prompt_green(), 0.24))
                .preserve_focus_on_press(true)
                .on_press(move |s: &mut AppState, tx: &mut Tx| s.apply_query_prefix(&prefix, tx)),
        );
    }
    header
}

fn alias_badge(alias: &str) -> El {
    row()
        .key("alias-badge")
        .h(14.0)
        .px(4.5)
        .radius(3.5)
        .center()
        .fill(theme::alpha(theme::prompt_green(), 0.14))
        .border(1.0, theme::alpha(theme::prompt_green(), 0.30))
        .child(
            text(alias.to_owned())
                .font(theme::style(8.5, 680.0))
                .color(theme::green_soft()),
        )
}

fn almost_badge(index: usize) -> El {
    row()
        .key(format!("almost-badge-{index}"))
        .h(14.0)
        .px(4.5)
        .radius(3.5)
        .center()
        .fill(theme::alpha(theme::accent(), 0.16))
        .border(1.0, theme::alpha(theme::accent(), 0.42))
        .child(
            text("ALMOST")
                .font(theme::style(8.5, 720.0))
                .color(theme::accent_soft()),
        )
}

fn eval_token_color(kind: crate::eval::TokenKind) -> Color {
    match kind {
        crate::eval::TokenKind::Number => theme::ink(),
        crate::eval::TokenKind::Operator => theme::accent_soft(),
        crate::eval::TokenKind::Unit => theme::green_soft(),
        crate::eval::TokenKind::Currency => theme::green(),
        crate::eval::TokenKind::Date => theme::accent_soft(),
        crate::eval::TokenKind::Color => theme::green_soft(),
        crate::eval::TokenKind::Function => theme::accent(),
        crate::eval::TokenKind::Keyword => theme::keycap_text(),
        crate::eval::TokenKind::Punctuation => theme::muted(),
        crate::eval::TokenKind::Text => theme::ink(),
    }
}

fn eval_token_spans(content: &str, tokens: &[crate::eval::EvalToken]) -> Vec<Span> {
    tokens
        .iter()
        .filter(|t| {
            t.start < t.end
                && t.end <= content.len()
                && content.is_char_boundary(t.start)
                && content.is_char_boundary(t.end)
        })
        .map(|t| Span::new(t.start, t.end).color(eval_token_color(t.kind)))
        .collect()
}

fn srgba_to_color(rgba: [u8; 4]) -> Color {
    Color::srgba_u8(rgba[0], rgba[1], rgba[2], rgba[3])
}

fn calc_card(s: &AppState, index: usize, row_data: &ResultRow) -> El {
    let selected = index == s.selected;
    let eval = row_data.eval.as_deref();
    if let Some(eval) = eval
        && eval.module == crate::eval::EvalModule::Weather
        && !eval.is_loading()
        && matches!(
            eval.visual,
            Some(crate::eval::VisualMetadata::Weather { .. })
        )
    {
        return weather_calc_card(s, index, row_data, selected, eval);
    }
    let expression = row_data.subtitle.clone();
    let result = row_data.title.clone();
    let module_label = eval
        .map(|e| e.module.label().to_uppercase())
        .unwrap_or_else(|| "EXPRESSION".to_owned());
    let badge_el = match eval.and_then(|e| e.visual.as_ref()) {
        Some(crate::eval::VisualMetadata::ColorSwatch { rgba, .. }) => el()
            .size(28.0, 28.0)
            .radius(8.0)
            .fill(srgba_to_color(*rgba))
            .border(1.0, theme::veil(0.24)),
        Some(crate::eval::VisualMetadata::Contrast { fg, bg, .. }) => el()
            .size(28.0, 28.0)
            .radius(8.0)
            .fill(srgba_to_color(*bg))
            .border(1.0, theme::veil(0.22))
            .center()
            .child(
                text("Aa")
                    .font(theme::style(12.5, 720.0))
                    .color(srgba_to_color(*fg)),
            ),
        _ => {
            let glyph = eval.map(|e| e.module.badge()).unwrap_or("=");
            el().size(28.0, 28.0)
                .radius(8.0)
                .fill(theme::alpha(theme::accent(), 0.12))
                .border(1.0, theme::alpha(theme::accent(), 0.34))
                .center()
                .child(
                    text(glyph)
                        .font(theme::style(15.0, 760.0))
                        .color(theme::accent_soft()),
                )
        }
    };

    let expr_spans = eval
        .filter(|_| s.settings.evaluation.syntax_highlighting)
        .map(|e| eval_token_spans(&expression, &e.tokens))
        .unwrap_or_default();
    let mut expr_text = text(expression.clone())
        .font(theme::style(12.5, 520.0))
        .color(if selected {
            theme::ink()
        } else {
            theme::muted()
        })
        .truncate_fade();
    if !expr_spans.is_empty() {
        expr_text = expr_text.spans(expr_spans);
    }

    let status_pill: Option<(&'static str, Color)> = match eval.and_then(|e| e.visual.as_ref()) {
        Some(crate::eval::VisualMetadata::Contrast { grade, .. }) => match grade {
            crate::eval::WcagGrade::AAA => Some(("AAA", theme::green_soft())),
            crate::eval::WcagGrade::AA => Some(("AA", theme::green())),
            crate::eval::WcagGrade::AALarge => Some(("AA LARGE", theme::accent_soft())),
            crate::eval::WcagGrade::Fail => Some(("FAIL", theme::rose())),
        },
        Some(crate::eval::VisualMetadata::CurrencyStatus { live, .. }) => {
            if *live {
                Some(("LIVE", theme::green_soft()))
            } else {
                Some(("EST.", theme::accent_soft()))
            }
        }
        Some(crate::eval::VisualMetadata::Loading { .. }) => Some(("LOADING", theme::muted())),
        _ => None,
    };

    let mut result_header = row().gap(6.0).center_y().child(
        text("RESULT")
            .font(theme::style(9.0, 700.0))
            .color(theme::faint()),
    );
    if let Some((badge, col_tint)) = status_pill {
        result_header = result_header.child(
            row()
                .h(14.0)
                .px(4.5)
                .radius(3.5)
                .center()
                .fill(theme::alpha(col_tint, 0.14))
                .border(1.0, theme::alpha(col_tint, 0.34))
                .child(text(badge).font(theme::style(8.0, 700.0)).color(col_tint)),
        );
    }

    let mut card_row = row()
        .key(format!("eval-card-{module_label}"))
        .w_full()
        .h(CALC_CARD_HEIGHT)
        .px(11.0)
        .gap(11.0)
        .radius(11.0)
        .center_y()
        .role("option")
        .label(format!("{result} equals {expression}"))
        .a11y_selected(selected)
        .fill(if selected {
            theme::surface_selected()
        } else {
            theme::surface_soft()
        })
        .border(
            1.0,
            theme::alpha(theme::accent(), if selected { 0.36 } else { 0.18 }),
        )
        .hover_fill(theme::surface_hover())
        .motion(spring_or_none(theme::CARD_MOTION))
        .transition(if reduced_motion() {
            Transition::none()
        } else if s.tab_switch_anim {
            tab_enter_anim(0.0, 2.0)
        } else {
            Transition::asymmetric(
                Transition::offset(0.0, 8.0)
                    .combined(Transition::scale(0.985))
                    .combined(Transition::opacity()),
                Transition::none(),
            )
            .springs(theme::ENTER_SPRINGS)
        })
        .preserve_focus_on_press(true)
        .on_hover(move |s: &mut AppState| s.hover_index(index))
        .on_press(move |s: &mut AppState, tx: &mut Tx| s.activate_index(index, tx))
        .child(el().w(2.5).h(26.0).radius(1.25).fill(if selected {
            theme::accent()
        } else {
            Color::TRANSPARENT
        }))
        .child(badge_el)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .justify_center()
                .child(
                    text(module_label)
                        .font(theme::style(9.0, 700.0))
                        .color(theme::faint()),
                )
                .child(expr_text),
        )
        .child(el().w(1.0).h(28.0).fill(theme::border_faint()))
        .child(
            col()
                .max_w(330.0)
                .gap(1.0)
                .justify_center()
                .child(result_header)
                .child(
                    text(result.clone())
                        .key(format!("eval-val-{result}"))
                        .font(theme::style(19.0, 680.0))
                        .color(if selected {
                            theme::selected_ink()
                        } else {
                            theme::ink()
                        })
                        .truncate_fade()
                        .transition(enter_anim(0.0, 6.0)),
                ),
        );
    if let Some(badge) = alt_result_badge(s, index, selected) {
        card_row = card_row.child(badge);
    }
    if selected && !s.panel_open && !s.panel_actions.is_empty() {
        card_row = card_row.child(row_action_cue("→"));
    }
    card_row
}

fn weather_calc_card(
    s: &AppState,
    index: usize,
    row_data: &ResultRow,
    selected: bool,
    eval: &crate::eval::EvaluationResult,
) -> El {
    let Some(crate::eval::VisualMetadata::Weather {
        code,
        temp,
        unit,
        condition,
        location,
        high,
        low,
        is_day,
        ..
    }) = eval.visual.as_ref()
    else {
        return el().key("eval-card-weather-missing").h(CALC_CARD_HEIGHT);
    };
    let summary =
        format!("{temp:.0}{unit} {condition} · H:{high:.0}{unit} L:{low:.0}{unit} · {location}",);
    let mut card = row()
        .key("eval-card-WEATHER")
        .w_full()
        .h(CALC_CARD_HEIGHT)
        .px(11.0)
        .gap(11.0)
        .radius(11.0)
        .center_y()
        .role("option")
        .label(format!("Weather: {summary}"))
        .a11y_selected(selected)
        .fill(if selected {
            theme::surface_selected()
        } else {
            theme::surface_soft()
        })
        .border(
            1.0,
            theme::alpha(theme::accent(), if selected { 0.36 } else { 0.18 }),
        )
        .hover_fill(theme::surface_hover())
        .motion(spring_or_none(theme::CARD_MOTION))
        .transition(if reduced_motion() {
            Transition::none()
        } else if s.tab_switch_anim {
            tab_enter_anim(0.0, 2.0)
        } else {
            Transition::asymmetric(
                Transition::offset(0.0, 8.0)
                    .combined(Transition::scale(0.985))
                    .combined(Transition::opacity()),
                Transition::none(),
            )
            .springs(theme::ENTER_SPRINGS)
        })
        .preserve_focus_on_press(true)
        .on_hover(move |s: &mut AppState| s.hover_index(index))
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            s.selected = index;
            s.open_weather_view(tx);
        })
        .child(el().w(2.5).h(26.0).radius(1.25).fill(if selected {
            theme::accent()
        } else {
            Color::TRANSPARENT
        }))
        .child(
            el().size(28.0, 28.0)
                .radius(8.0)
                .fill(theme::alpha(theme::accent(), 0.12))
                .border(1.0, theme::alpha(theme::accent(), 0.34))
                .center()
                .child(crate::ui_icons::icon(
                    crate::eval::live::weather::wmo_icon(*code, *is_day),
                    18.0,
                    weather_icon_color(*code, selected),
                )),
        )
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(8.0)
                .center_y()
                .child(
                    text("Weather")
                        .font(theme::style(13.0, 650.0))
                        .color(if selected {
                            theme::selected_ink()
                        } else {
                            theme::ink()
                        }),
                )
                .child(
                    text(summary)
                        .font(theme::style(11.5, 520.0))
                        .color(if selected {
                            theme::selected_muted()
                        } else {
                            theme::muted()
                        })
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate_fade(),
                ),
        );
    if let Some(badge) = alt_result_badge(s, index, selected) {
        card = card.child(badge);
    }
    if selected && !s.panel_open && !s.panel_actions.is_empty() {
        card = card.child(row_action_cue("→"));
    }
    let _ = row_data;
    card
}

fn weather_icon_color(code: u16, _selected: bool) -> Color {
    match code {
        0..=2 => theme::accent_soft(),
        45 | 48 | 3 => theme::muted(),
        51..=67 | 80..=82 => theme::cyan(),
        71..=77 | 85 | 86 => theme::ink(),
        95..=99 => theme::rose(),
        _ => theme::muted(),
    }
}

fn alt_result_badge(s: &AppState, index: usize, selected: bool) -> Option<El> {
    if index >= crate::app::RESULT_SHORTCUT_LIMIT || s.panel_open || s.modal.is_open() {
        return None;
    }
    let number = index + 1;
    let light = theme::theme_is_light();
    Some(
        row()
            .key(format!("result-alt-{number}"))
            .h(16.0)
            .px(5.0)
            .radius(4.0)
            .center()
            .shrink_by(0.0)
            .fill(if selected {
                theme::alpha(theme::accent(), 0.16)
            } else {
                theme::veil(0.055)
            })
            .border(
                1.0,
                if selected {
                    theme::alpha(theme::accent(), if light { 0.55 } else { 0.38 })
                } else if light {
                    // border_faint is ink at 0.10 alpha, nearly invisible on light panels.
                    theme::alpha(theme::ink(), 0.32)
                } else {
                    theme::border_faint()
                },
            )
            .child(
                text(format!("Alt+{number}"))
                    .font(theme::style(8.5, 680.0))
                    .color(if selected {
                        theme::accent_soft()
                    } else {
                        theme::muted()
                    }),
            ),
    )
}

fn result_row(s: &AppState, index: usize, row_data: &ResultRow) -> El {
    let selected = index == s.selected;
    let multi_checked = s.multi_selected.iter().any(|id| id == &row_data.id);
    let destructive = row_data.action.destructive();
    let accent = if destructive {
        theme::rose()
    } else {
        theme::accent()
    };
    let fill = if selected {
        if destructive {
            theme::alpha(theme::rose(), 0.14)
        } else {
            theme::selection_tint()
        }
    } else {
        Color::TRANSPARENT
    };
    let title_color = if selected {
        theme::selected_ink()
    } else {
        theme::ink()
    };
    let subtitle_color = if selected {
        theme::selected_muted()
    } else {
        theme::muted()
    };
    let highlight = if selected {
        theme::accent_soft()
    } else if destructive {
        theme::mix(theme::rose(), theme::ink(), 0.25)
    } else {
        theme::accent()
    };

    let spans: Vec<Span> = row_data
        .spans
        .iter()
        .filter(|&&(start, end)| {
            start < end
                && end <= row_data.title.len()
                && row_data.title.is_char_boundary(start)
                && row_data.title.is_char_boundary(end)
        })
        .map(|&(start, end)| Span::new(start, end).color(highlight))
        .collect();

    let mut title = text(row_data.title.clone())
        .font(theme::style(13.5, if selected { 560.0 } else { 500.0 }))
        .color(title_color)
        .truncate_fade()
        .min_w(0.0);
    if !spans.is_empty() {
        title = title.spans(spans);
    }
    if !selected {
        title = text_glow(title);
    }

    let mut label_row = row().grow(1.0).min_w(0.0).gap(8.0).center_y().child(title);
    if !row_data.subtitle.is_empty() {
        let subtitle = text(row_data.subtitle.clone())
            .font(theme::style(11.0, 450.0))
            .color(subtitle_color)
            .truncate_fade()
            .min_w(0.0);
        label_row = label_row.child(if selected {
            subtitle
        } else {
            text_glow(subtitle)
        });
    }

    let category_color = if selected {
        if destructive {
            theme::mix(theme::rose(), theme::ink(), 0.35)
        } else {
            theme::keycap_text()
        }
    } else {
        theme::faint()
    };

    let mut row_el = row()
        .key(format!("row-enter-{}", row_data.id))
        .w_full()
        .h(ROW_HEIGHT)
        .px(9.0)
        .gap(9.0)
        .radius(8.0)
        .center_y()
        .role("option")
        .label(format!(
            "{}{}{}{}",
            if row_data.almost {
                "Almost command: "
            } else {
                ""
            },
            row_data.title,
            if row_data.subtitle.is_empty() {
                String::new()
            } else {
                format!(", {}", row_data.subtitle)
            },
            if s.scope == Scope::Clipboard {
                String::new()
            } else {
                format!(", {}", row_data.category())
            }
        ))
        .a11y_selected(selected)
        .fill(fill)
        .border(
            1.0,
            if selected {
                if destructive {
                    theme::alpha(theme::rose(), 0.34)
                } else {
                    theme::selection_border()
                }
            } else {
                Color::TRANSPARENT
            },
        )
        .hover_fill(if selected { fill } else { theme::veil(0.05) })
        .motion(spring_or_none(theme::ROW_MOTION))
        .transition(row_enter_anim(s, 5.0))
        .preserve_focus_on_press(true)
        .on_hover(move |s: &mut AppState| s.hover_index(index))
        .on_press(move |s: &mut AppState, tx: &mut Tx| s.activate_index(index, tx));
    if matches!(
        row_data.action,
        Action::OpenFile { .. } | Action::BrowseFolder { .. }
    ) {
        row_el = row_el.drag_out(move |s: &AppState| {
            s.results
                .get(index)
                .and_then(|result| s.file_drag_item(result))
        });
    }
    row_el = row_el
        .child(el().w(2.5).h(18.0).radius(1.25).fill(if selected {
            accent
        } else {
            Color::TRANSPARENT
        }))
        .child(row_icon(s, row_data, selected))
        .child(label_row);
    // In Clipboard scope every row shares the same category and the left pane is narrow, so
    // the category label is omitted there to give titles and inline metadata more room.
    if s.scope != Scope::Clipboard {
        if multi_checked {
            row_el = row_el.child(
                row()
                    .key(format!("multi-check-{}", row_data.id))
                    .h(14.0)
                    .px(4.5)
                    .radius(3.5)
                    .center()
                    .fill(theme::alpha(theme::accent(), 0.18))
                    .border(1.0, theme::alpha(theme::accent(), 0.42))
                    .child(
                        text("✓")
                            .font(theme::style(8.5, 720.0))
                            .color(theme::accent_soft()),
                    ),
            );
        }
        if row_data.almost {
            row_el = row_el.child(almost_badge(index));
        }
        if !matches!(row_data.action, Action::CompleteQuery { .. })
            && let Some(alias) = &row_data.alias
        {
            row_el = row_el.child(alias_badge(alias));
        }
        let cat = text(row_data.category())
            .font(theme::style(10.0, 560.0))
            .color(category_color);
        row_el = row_el.child(if selected { cat } else { text_glow(cat) });
    }
    if let Some(badge) = alt_result_badge(s, index, selected) {
        row_el = row_el.child(badge);
    }
    if selected && !s.panel_open && !s.panel_actions.is_empty() {
        row_el = row_el.child(row_action_cue("→"));
    }
    row_el
}

fn find_clip(s: &AppState, id: &str) -> Option<ClipEntry> {
    s.clipboard
        .read()
        .entries
        .iter()
        .find(|clip| clip.id == id)
        .cloned()
}

fn row_clip(s: &AppState, row_data: &ResultRow) -> Option<ClipEntry> {
    match &row_data.action {
        Action::PasteClipboard { id, .. } => find_clip(s, id),
        _ => None,
    }
}

fn row_pixels<'a>(s: &'a AppState, row_data: &ResultRow) -> Option<(&'a rune::Pixels, bool)> {
    match &row_data.action {
        Action::PluginCommand {
            plugin_id,
            command_id,
            ..
        } => {
            if let Some(found) = s.plugin_icon_for(plugin_id, Some(command_id)) {
                return Some(found);
            }
        }
        Action::PluginIndexEntry { plugin_id, .. } => {
            if let Some(found) = s.plugin_icon_for(plugin_id, None) {
                return Some(found);
            }
        }
        _ => {}
    }
    if let Some(key) = &row_data.icon_key
        && let Some(pixels) = s.icons.get(key)
    {
        return Some((pixels, false));
    }
    s.icons.get(&row_data.id).map(|pixels| (pixels, false))
}

/// Simplified Clipboard-scope row: full-width truncated title and a short, non-shrinking age.
fn clipboard_row(s: &AppState, index: usize, row_data: &ResultRow, clip: &ClipEntry) -> El {
    let selected = index == s.selected;
    let title = clip.row_title(240);
    let age = clip.short_age(s.now);
    let fill = if selected {
        theme::selection_tint()
    } else {
        Color::TRANSPARENT
    };
    let mut row_el = row()
        .key(format!("clip-enter-{}", row_data.id))
        .w_full()
        .h(ROW_HEIGHT)
        .px(9.0)
        .gap(9.0)
        .radius(8.0)
        .center_y()
        .role("option")
        .label(format!("{title}, {age}"))
        .a11y_selected(selected)
        .fill(fill)
        .border(
            1.0,
            if selected {
                theme::selection_border()
            } else {
                Color::TRANSPARENT
            },
        )
        .hover_fill(if selected { fill } else { theme::veil(0.05) })
        .motion(spring_or_none(theme::ROW_MOTION))
        .transition(row_enter_anim(s, 5.0))
        .preserve_focus_on_press(true)
        .on_hover(move |s: &mut AppState| s.hover_index(index))
        .on_press(move |s: &mut AppState, tx: &mut Tx| s.activate_index(index, tx))
        .child(el().w(2.5).h(18.0).radius(1.25).fill(if selected {
            theme::accent()
        } else {
            Color::TRANSPARENT
        }))
        .child(clipboard_row_icon(s, row_data, clip, selected))
        .child(
            text(title)
                .font(theme::style(13.5, if selected { 560.0 } else { 500.0 }))
                .color(if selected {
                    theme::selected_ink()
                } else {
                    theme::ink()
                })
                .truncate_fade()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(
            text(age)
                .font(theme::style(10.0, 620.0))
                .color(if selected {
                    theme::selected_muted()
                } else {
                    theme::faint()
                })
                .shrink_by(0.0),
        );
    if let Some(badge) = alt_result_badge(s, index, selected) {
        row_el = row_el.child(badge);
    }
    if selected && !s.panel_open && !s.panel_actions.is_empty() {
        row_el = row_el.child(row_action_cue("→"));
    }
    row_el
}

fn clipboard_row_icon(s: &AppState, row_data: &ResultRow, clip: &ClipEntry, selected: bool) -> El {
    if clip.kind == ClipKind::Image {
        clipboard_thumbnail(s, clip)
    } else {
        row_icon_with_clip(s, row_data, selected, Some(clip))
    }
}

/// Rounded dark 24×24 thumbnail with cover-fit image pixels, or a neutral glyph placeholder.
fn clipboard_thumbnail(s: &AppState, clip: &ClipEntry) -> El {
    let mut frame = el()
        .key(format!("clip-thumb-{}", clip.id))
        .size(ICON_SIZE, ICON_SIZE)
        .radius(6.0)
        .clip_rounded(6.0)
        .fill(theme::thumbnail_fill())
        .border(1.0, theme::border_soft())
        .padding(1.0)
        .center();
    if let Some(pixels) = s.clip_thumbs.get(&clip.id) {
        frame = frame.child(
            el().size(ICON_SIZE - 2.0, ICON_SIZE - 2.0)
                .radius(5.0)
                .clip_rounded(5.0)
                .pixels_fit(pixels, SurfaceFit::Fill),
        );
    } else {
        frame = frame.child(
            text("▧")
                .font(theme::style(10.5, 700.0))
                .color(theme::muted()),
        );
    }
    frame
}

fn row_icon(s: &AppState, row_data: &ResultRow, selected: bool) -> El {
    if row_data.kind == RowKind::Clipboard {
        let clip = row_clip(s, row_data);
        return row_icon_with_clip(s, row_data, selected, clip.as_ref());
    }
    row_icon_with_clip(s, row_data, selected, None)
}

fn row_icon_with_clip(
    s: &AppState,
    row_data: &ResultRow,
    selected: bool,
    clip: Option<&ClipEntry>,
) -> El {
    if let Some(clip) = clip {
        if clip.kind == ClipKind::Image {
            return clipboard_thumbnail(s, clip);
        }
        if clip.is_files() {
            return el()
                .size(ICON_SIZE, ICON_SIZE)
                .radius(6.0)
                .fill(theme::veil(if selected { 0.085 } else { 0.045 }))
                .border(1.0, theme::border_faint())
                .center()
                .child(
                    text("▤")
                        .font(theme::style(11.5, 700.0))
                        .color(theme::cyan()),
                );
        }
        if clip.kind == ClipKind::Color
            && let Some(rgb) = color_rgb(&clip.text)
        {
            let base = theme::from_srgb8([rgb[0], rgb[1], rgb[2]]);
            let fill = Color {
                a: f32::from(rgb[3]) / 255.0,
                ..base
            };
            return el()
                .size(ICON_SIZE, ICON_SIZE)
                .radius(6.0)
                .fill(fill)
                .border(1.0, theme::veil(0.28));
        }
    }
    if let Some((pixels, monochrome)) = row_pixels(s, row_data) {
        // Real icons carry their own alpha and shape; never wrap them in a rounded-square clip
        // or backdrop, which would turn transparent icon corners into a visible box.
        let img = el()
            .size(ICON_SIZE, ICON_SIZE)
            .pixels_fit(pixels, SurfaceFit::Fit);
        return if monochrome {
            img.pixels_tint(theme::ink())
        } else {
            img
        };
    }
    let (glyph, color) = icon_glyph(row_data);
    // Destructive rows stay neutral until selected; only the focused row gets a red accent.
    let fg = if row_data.action.destructive() && !selected {
        theme::muted()
    } else if selected {
        theme::mix(color, theme::selected_ink(), 0.35)
    } else {
        theme::mix(color, theme::muted(), 0.35)
    };
    let icon_child = match (row_data.kind, row_data.action.builtin()) {
        (RowKind::Clipboard, _) => {
            if matches!(
                &row_data.action,
                Action::PasteClipboard { text, .. } if text.starts_with("Image · ")
            ) {
                text(glyph).font(theme::style(11.5, 700.0)).color(fg)
            } else {
                crate::ui_icons::icon("clipboard", TOOL_ICON_SIZE, fg)
            }
        }
        (RowKind::Action, Some(BuiltinAction::SwitchScope(scope))) => scope_icon(scope, fg),
        (RowKind::Action, Some(BuiltinAction::OpenSettings)) => {
            crate::ui_icons::icon("settings", TOOL_ICON_SIZE, fg)
        }
        (RowKind::Action, Some(BuiltinAction::OpenGuide)) => {
            crate::ui_icons::icon("book-open", TOOL_ICON_SIZE, fg)
        }
        _ => text(glyph).font(theme::style(11.5, 700.0)).color(fg),
    };
    el().size(ICON_SIZE, ICON_SIZE)
        .radius(6.0)
        .fill(theme::veil(if selected { 0.085 } else { 0.045 }))
        .border(1.0, theme::border_faint())
        .center()
        .child(icon_child)
}

fn icon_glyph(row_data: &ResultRow) -> (String, Color) {
    match row_data.kind {
        RowKind::Calculator => ("=".into(), theme::iris_soft()),
        RowKind::App => (
            theme::monogram(&row_data.title),
            theme::tile_color(&row_data.id),
        ),
        RowKind::Quicklink => ("↗".into(), theme::cyan()),
        RowKind::Snippet => ("{ }".into(), theme::mint()),
        RowKind::Command => match &row_data.action {
            Action::Launch {
                target: LaunchTarget::Script { .. },
                ..
            } => (">_".into(), theme::mint()),
            Action::Launch {
                target: LaunchTarget::Url(_),
                ..
            } => ("↗".into(), theme::cyan()),
            Action::Launch {
                target: LaunchTarget::Workflow(_),
                ..
            } => ("WF".into(), theme::violet()),
            _ => (
                theme::monogram(&row_data.title),
                theme::tile_color(&row_data.id),
            ),
        },
        RowKind::Url => ("↗".into(), theme::cyan()),
        RowKind::Window => (
            theme::monogram(row_data.app.as_deref().unwrap_or(&row_data.title)),
            theme::tile_color(row_data.app.as_deref().unwrap_or(&row_data.title)),
        ),
        RowKind::Clipboard => {
            let clip_kind = match &row_data.action {
                Action::PasteClipboard { text, .. } => {
                    if text.starts_with("Image · ") {
                        ClipKind::Image
                    } else {
                        ClipKind::Text
                    }
                }
                _ => ClipKind::Text,
            };
            match clip_kind {
                ClipKind::Image => ("▧".into(), theme::cyan()),
                _ => ("≡".into(), theme::amber()),
            }
        }
        RowKind::Emoji => match &row_data.action {
            Action::PasteEmoji { ch, .. } => (ch.clone(), theme::ink()),
            _ => ("☺".into(), theme::ink()),
        },
        RowKind::Plugin => (theme::monogram(&row_data.title), theme::accent()),
        RowKind::File => ("▤".into(), theme::cyan()),
        RowKind::Timer => ("T".into(), theme::amber()),
        RowKind::Brightness => ("BR".into(), theme::amber()),
        RowKind::Audio => match &row_data.action {
            Action::Audio(crate::audio::AudioAction::SwitchDevice {
                flow: crate::audio::AudioFlow::Output,
                ..
            }) => ("O".into(), theme::cyan()),
            Action::Audio(crate::audio::AudioAction::SwitchDevice {
                flow: crate::audio::AudioFlow::Input,
                ..
            }) => ("I".into(), theme::violet()),
            _ => ("V".into(), theme::amber()),
        },
        RowKind::Media => ("M".into(), theme::accent_soft()),
        RowKind::Generator => ("G".into(), theme::accent_soft()),
        RowKind::Action => match row_data.action.builtin() {
            Some(BuiltinAction::ToggleClipboard) => {
                if row_data.title.starts_with("Resume") {
                    (">".into(), theme::mint())
                } else {
                    ("II".into(), theme::amber())
                }
            }
            Some(BuiltinAction::ClearClipboard) => ("-".into(), theme::rose()),
            Some(BuiltinAction::PasteStackNext) => ("ST".into(), theme::green_soft()),
            Some(BuiltinAction::OpenCommands) => ("{ }".into(), theme::iris_soft()),
            Some(BuiltinAction::OpenConfigFolder) => ("[ ]".into(), theme::cyan()),
            Some(BuiltinAction::OpenSettings) => ("⚙".into(), theme::iris_soft()),
            Some(BuiltinAction::OpenAppearance) => ("TH".into(), theme::amber()),
            Some(BuiltinAction::OpenHotkeys) => ("HK".into(), theme::amber()),
            Some(BuiltinAction::OpenPlugins) => ("PL".into(), theme::green_soft()),
            Some(BuiltinAction::OpenGuide) => ("?".into(), theme::green_soft()),
            Some(BuiltinAction::OpenPatchNotes) => ("PN".into(), theme::iris_soft()),
            Some(BuiltinAction::CheckForUpdates) => ("UP".into(), theme::accent_soft()),
            Some(BuiltinAction::ReloadCatalog) => ("R".into(), theme::violet()),
            Some(BuiltinAction::SwitchScope(Scope::Clipboard)) => ("≡".into(), theme::green_soft()),
            Some(BuiltinAction::SwitchScope(Scope::Files)) => ("F".into(), theme::green_soft()),
            Some(BuiltinAction::SwitchScope(Scope::Windows)) => ("▣".into(), theme::green_soft()),
            Some(BuiltinAction::SwitchScope(Scope::Emoji)) => ("☺".into(), theme::green_soft()),
            Some(BuiltinAction::SwitchScope(Scope::System)) => ("⚙".into(), theme::green_soft()),
            Some(BuiltinAction::SwitchScope(Scope::Commands)) => (">_".into(), theme::green_soft()),
            Some(BuiltinAction::SwitchScope(_)) => (">".into(), theme::green_soft()),
            Some(BuiltinAction::System(sys)) => {
                let glyph = match sys {
                    crate::model::SystemAction::LockScreen => "L",
                    crate::model::SystemAction::Sleep => "Z",
                    crate::model::SystemAction::Restart => "R",
                    crate::model::SystemAction::ShutDown => "P",
                    crate::model::SystemAction::EmptyRecycleBin => "-",
                    crate::model::SystemAction::ToggleDarkMode => "◐",
                    crate::model::SystemAction::ToggleMute => "M",
                    crate::model::SystemAction::ToggleKeepAwake => "K",
                    crate::model::SystemAction::Hibernate => "H",
                    crate::model::SystemAction::SignOut => "O",
                    crate::model::SystemAction::FlushDns => "D",
                    crate::model::SystemAction::CopyLocalIp => "IP",
                    crate::model::SystemAction::SnapLeft => "◧",
                    crate::model::SystemAction::SnapRight => "◨",
                    crate::model::SystemAction::SnapTop => "⬒",
                    crate::model::SystemAction::SnapBottom => "⬓",
                    crate::model::SystemAction::SnapTopLeft => "◰",
                    crate::model::SystemAction::SnapTopRight => "◳",
                    crate::model::SystemAction::SnapBottomLeft => "◱",
                    crate::model::SystemAction::SnapBottomRight => "◲",
                    crate::model::SystemAction::SnapLeftThird => "◧",
                    crate::model::SystemAction::SnapCenterThird => "▣",
                    crate::model::SystemAction::SnapRightThird => "◨",
                    crate::model::SystemAction::MaximizeWindow => "□",
                    crate::model::SystemAction::CenterWindow => "▣",
                    crate::model::SystemAction::ToggleAlwaysOnTop => "⇧",
                    crate::model::SystemAction::NextDisplay => "⇥",
                    crate::model::SystemAction::PreviousDisplay => "⇤",
                    _ => "⚙",
                };
                (
                    glyph.into(),
                    if sys.destructive() {
                        theme::rose()
                    } else {
                        theme::accent_soft()
                    },
                )
            }
            Some(BuiltinAction::PublicIp) => ("IP".into(), theme::cyan()),
            Some(BuiltinAction::Timer) => ("T".into(), theme::amber()),
            Some(BuiltinAction::Stopwatch) => ("S".into(), theme::green_soft()),
            Some(BuiltinAction::Pomodoro) => ("P".into(), theme::accent_soft()),
            Some(BuiltinAction::Brightness) => ("BR".into(), theme::amber()),
            Some(BuiltinAction::AudioOutputs) => ("O".into(), theme::cyan()),
            Some(BuiltinAction::AudioInputs) => ("I".into(), theme::violet()),
            Some(BuiltinAction::Volume) => ("V".into(), theme::amber()),
            Some(BuiltinAction::NowPlaying) => ("NP".into(), theme::cyan()),
            Some(BuiltinAction::MediaPlayPause) => ("P".into(), theme::mint()),
            Some(BuiltinAction::MediaNext) => (">".into(), theme::mint()),
            Some(BuiltinAction::MediaPrevious) => ("<".into(), theme::mint()),
            Some(BuiltinAction::ScreenOcr) => ("TXT".into(), theme::cyan()),
            Some(BuiltinAction::ColorPicker) => ("●".into(), theme::amber()),
            Some(BuiltinAction::ColorPalette) => ("▦".into(), theme::amber()),
            Some(BuiltinAction::Quit) => ("x".into(), theme::rose()),
            None => match &row_data.action {
                Action::CompleteQuery { .. } => {
                    let glyph = row_data.alias.clone().unwrap_or_else(|| "=".into());
                    (glyph, theme::accent_soft())
                }
                Action::PasteStackNext => ("ST".into(), theme::green_soft()),
                _ => ("?".into(), theme::iris_soft()),
            },
        },
        RowKind::Fallback => match &row_data.action {
            Action::SearchWeb { .. } => ("↗".into(), theme::green_soft()),
            _ => (">_".into(), theme::accent_soft()),
        },
    }
}

// ---- Clipboard split preview -----------------------------------------------------------------

fn clipboard_preview(s: &AppState) -> El {
    let Some(row_data) = s.selected_row() else {
        return el().grow(1.0);
    };
    let Some(clip) = row_clip(s, row_data) else {
        return col()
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
            );
    };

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
                    if !s.update_preview_scroll(pos.offset[1], pos.max[1]) {
                        tx.live_only();
                    }
                })
                .child(col().w_full().padding(12.0).pb(16.0).pr(14.0).child(body));
            let preview_more = if s.preview_scroll_measured {
                s.preview_more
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
            let preview_top_fade = if s.preview_fade_top { 0.07 } else { 0.0 };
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
                .clip_preview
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

fn color_rgb(text: &str) -> Option<[u8; 4]> {
    crate::eval::color::parse_any_color(text)
}

fn hidden_pinned_view(s: &AppState) -> El {
    let items = s.managed_items();
    let mut list = col().role("list").w_full().gap(4.0).directional_focus();
    if items.is_empty() {
        list = list
            .child(
                text("Nothing pinned or hidden yet")
                    .font(theme::style(13.0, 600.0))
                    .color(theme::ink())
                    .pt(12.0),
            )
            .child(
                text("Press Ctrl+K on any result to Pin or Hide it from results. Pinned clipboard entries stay exempt from retention limits.")
                    .font(theme::style(11.5, 450.0))
                    .color(theme::muted())
                    .wrap()
                    .max_w(520.0),
            );
    }
    for (index, (id, label, pinned, hidden)) in items.iter().enumerate() {
        let id_clone = id.clone();
        let mut actions = row().gap(6.0).center_y();
        if *pinned {
            actions = actions.child(
                small_button(format!("manage-unpin-{index}"), "Unpin", false)
                    .on_press(move |s: &mut AppState, tx: &mut Tx| s.unpin_item(&id_clone, tx)),
            );
        }
        if *hidden {
            let id_clone = id.clone();
            actions = actions.child(
                small_button(format!("manage-unhide-{index}"), "Unhide", true)
                    .on_press(move |s: &mut AppState, tx: &mut Tx| s.unhide_item(&id_clone, tx)),
            );
        }
        list = list.child(
            row()
                .key(format!("managed-{index}"))
                .role("listitem")
                .w_full()
                .min_h(38.0)
                .px(10.0)
                .py(5.0)
                .gap(8.0)
                .radius(8.0)
                .fill(theme::veil(0.035))
                .border(1.0, theme::border_faint())
                .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.42))
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(1.0)
                        .child(
                            text(label.clone())
                                .font(theme::style(12.5, 520.0))
                                .color(theme::ink())
                                .truncate(),
                        )
                        .child(
                            text(format!(
                                "{}{}{}",
                                if *pinned { "Pinned" } else { "" },
                                if *pinned && *hidden { " · " } else { "" },
                                if *hidden { "Hidden" } else { "" }
                            ))
                            .font(theme::style(10.0, 550.0))
                            .color(theme::faint()),
                        ),
                )
                .child(actions),
        );
    }

    col()
        .key("hidden-pinned-view")
        .w_full()
        .h_full()
        .padding(14.0)
        .pb(SCROLL_END_PAD)
        .gap(6.0)
        .scroll(ScrollSpec::default())
        .scroll_margin(SCROLL_END_PAD)
        .child(subview_title(
            SubView::HiddenPinned.title(),
            "hidden-pinned-back",
            None,
        ))
        .child(
            text("Hidden items are excluded from results; pinned items sort first. Restore anything here.")
                .font(theme::style(11.5, 450.0))
                .color(theme::muted())
                .wrap(),
        )
        .child(list)
}

// ---- Empty state -----------------------------------------------------------------------------

fn empty_state(s: &AppState) -> El {
    let query = s.query.text.trim();
    let file_mode_title = |s: &AppState| -> Option<(String, String)> {
        if !file_index::has_file_prefix(&s.query.text) {
            return None;
        }
        let needle = file_index::file_query_needle(&s.query.text)?;
        if s.files_loading {
            let scanning = s.file_scan_dirs_scanned > 0 || s.file_scan_files_found > 0;
            return Some((
                if scanning {
                    "Indexing files…".to_owned()
                } else {
                    "Loading file index…".to_owned()
                },
                if scanning {
                    format!(
                        "Scanned {} folders and found {} files so far. Matches appear as soon as the index is ready.",
                        crate::model::format_count(s.file_scan_dirs_scanned),
                        crate::model::format_count(s.file_scan_files_found)
                    )
                } else {
                    "Loading the cached file index in the background. Matches appear as soon as it is ready."
                        .to_owned()
                },
            ));
        }
        if !s.settings.file_search {
            return Some((
                "File search is off".to_owned(),
                "Turn it on in Settings -> Files to index enabled drives or specific folders."
                    .to_owned(),
            ));
        }
        if s.effective_file_roots().is_empty() {
            return Some((
                "No folders to index".to_owned(),
                "Enable a drive or add a folder in Settings -> Files to search files with f."
                    .to_owned(),
            ));
        }
        if s.search_status_visible && !s.files.is_empty() {
            return Some((
                "Searching files…".to_owned(),
                format!("Checking indexed files for \"{needle}\"…"),
            ));
        }
        if s.files.is_empty() {
            return Some((
                "No files indexed".to_owned(),
                "The indexed folders produced no indexable files. Hidden folders, system folders, and links are skipped."
                    .to_owned(),
            ));
        }
        if needle.is_empty() {
            return Some((
                "Search files".to_owned(),
                "Keep typing after f to search your indexed files.".to_owned(),
            ));
        }
        Some((
            "No file matches".to_owned(),
            format!("No indexed file matched “{needle}”. Try fewer characters after f."),
        ))
    };
    let (glyph, title, subtitle) = if let Some(error) = &s.calc_error {
        ("=", "Keep typing an expression".to_owned(), error.clone())
    } else if s.subview.is_none() && crate::path_browse::parse_path_query(query).is_some() {
        (
            "▤",
            "No visible path entries".to_owned(),
            format!(
                "No files or folders are shown for this path. Check \"{query}\", or press Alt+Up for the parent folder. Ctrl+Shift+N creates a folder, Ctrl+Alt+N creates a file.{}",
                if s.file_clipboard.is_some() {
                    " Ctrl+Shift+V pastes files here."
                } else {
                    ""
                }
            ),
        )
    } else if s.subview.is_none()
        && s.scope == Scope::All
        && let Some((title, subtitle)) = file_mode_title(s)
    {
        ("▤", title, subtitle)
    } else if !query.is_empty() {
        (
            "?",
            "No matches".to_owned(),
            format!(
                "Nothing matched “{query}” in {}. Try fewer letters or another view.",
                s.scope.label()
            ),
        )
    } else {
        match s.scope {
            Scope::All => {
                if s.apps_loading {
                    (
                        "R",
                        "Indexing apps…".to_owned(),
                        if cfg!(target_os = "linux") {
                            "Built-ins are ready while installed apps are scanned."
                        } else {
                            "Built-ins are ready while Start Menu shortcuts are scanned."
                        }.to_owned(),
                    )
                } else if s.catalog.apps.is_empty() {
                    (
                        "R",
                        "No apps indexed yet".to_owned(),
                        "Add apps in Settings -> Library or rescan from the tray icon.".to_owned(),
                    )
                } else {
                    (
                        "R",
                        "Start typing".to_owned(),
                        "Search apps, commands, windows, clipboard history, or calculations."
                            .to_owned(),
                    )
                }
            }
            Scope::Applications => {
                if s.apps_loading {
                    (
                        "R",
                        "Indexing apps…".to_owned(),
                        if cfg!(target_os = "linux") {
                            "Built-ins are ready while installed apps are scanned."
                        } else {
                            "Built-ins are ready while Start Menu shortcuts are scanned."
                        }
                        .to_owned(),
                    )
                } else {
                    (
                        "A",
                        "No apps indexed yet".to_owned(),
                        "Add apps in Settings -> Library or rescan from the tray icon.".to_owned(),
                    )
                }
            }
            Scope::Windows => (
                "W",
                "No open windows".to_owned(),
                "Open an application and try again.".to_owned(),
            ),
            Scope::Clipboard => {
                if s.paused {
                    (
                        "C",
                        "Clipboard history is paused".to_owned(),
                        "Resume from All (search “resume”) or from the tray icon.".to_owned(),
                    )
                } else {
                    (
                        "C",
                        "Nothing copied yet".to_owned(),
                        "Copy text, a colour, a link, or an image in any app and it will appear here."
                            .to_owned(),
                    )
                }
            }
            Scope::System => (
                "S",
                "No matching system command".to_owned(),
                "Try lock, sleep, hibernate, sign out, keep awake, dark mode, mute, snap, or flush dns."
                    .to_owned(),
            ),
            Scope::Commands => (
                "C",
                "No custom commands yet".to_owned(),
                "Add commands, quicklinks, or snippets in Settings -> Library.".to_owned(),
            ),
            Scope::Emoji => (
                "E",
                "No matching emoji".to_owned(),
                "Try rocket, check, arrow, heart, or currency names.".to_owned(),
            ),
            Scope::Files => {
                if !s.settings.file_search {
                    (
                        "F",
                        "File search is off".to_owned(),
                        "Turn on File search in Settings -> Files to index your folders."
                            .to_owned(),
                    )
                } else if s.files_loading {
                    (
                        "F",
                        "Indexing files…".to_owned(),
                        "Scanning your configured folders in the background.".to_owned(),
                    )
                } else if s.files.is_empty() {
                    (
                        "F",
                        "No files indexed yet".to_owned(),
                        "Add folders in Settings -> Files or click Refresh index.".to_owned(),
                    )
                } else if s.query.text.trim().is_empty() {
                    (
                        "F",
                        "Start typing to search files".to_owned(),
                        "Type a filename or folder path to search your indexed files.".to_owned(),
                    )
                } else {
                    (
                        "F",
                        "No matching files".to_owned(),
                        "Try a different filename, or add more folders in Settings -> Files."
                            .to_owned(),
                    )
                }
            }
        }
    };

    col()
        .key("empty")
        .w_full()
        .h_full()
        .grow(1.0)
        .px(34.0)
        .gap(8.0)
        .center()
        .child(
            el().size(42.0, 42.0)
                .radius(12.0)
                .fill(theme::inset_tint())
                .border(1.0, theme::border_soft())
                .center()
                .child(
                    text(glyph)
                        .font(theme::style(17.0, 700.0))
                        .color(theme::iris_soft()),
                ),
        )
        .child(
            text(title)
                .font(theme::style(16.0, 650.0))
                .color(theme::ink()),
        )
        .child(
            text(subtitle)
                .font(theme::style(12.0, 450.0))
                .color(theme::muted())
                .wrap()
                .max_w(420.0)
                .align(rune::Align::Center),
        )
}

// ---- Footer ----------------------------------------------------------------------------------

fn footer_keycap(key: &str) -> El {
    row()
        .h(18.0)
        .px(5.0)
        .radius(4.0)
        .center()
        .fill(theme::surface_raised())
        .border(
            1.0,
            if theme::theme_is_light() {
                // selection_border alone measures ~1.8-2.0:1 on light panels; mix toward ink so
                // the keycap shape stays visible.
                theme::mix(theme::selection_border(), theme::ink(), 0.45)
            } else {
                theme::selection_border()
            },
        )
        .child(
            text(key.to_owned())
                .font(theme::style(9.5, 650.0))
                .color(theme::keycap_text()),
        )
}

fn footer_hint_choices(keys: &[&str], label: &str) -> El {
    let mut keys_row = row().gap(3.0).center_y();
    for (index, key) in keys.iter().enumerate() {
        if index > 0 {
            keys_row = keys_row.child(
                text("/")
                    .font(theme::style(9.5, 600.0))
                    .color(theme::faint()),
            );
        }
        keys_row = keys_row.child(footer_keycap(key));
    }
    row().gap(4.0).center_y().child(keys_row).child(
        text(label.to_owned())
            .font(theme::style(10.5, 500.0))
            .color(theme::muted()),
    )
}

fn footer_hint(key: &str, label: &str) -> El {
    footer_hint_choices(&[key], label)
}

fn esc_label(s: &AppState) -> &'static str {
    match s.esc_layer() {
        crate::app::EscLayer::Modal => "Cancel",
        crate::app::EscLayer::ActionPanel => "Close panel",
        crate::app::EscLayer::PluginConfirm => "Cancel",
        crate::app::EscLayer::PluginActionPanel => "Close panel",
        crate::app::EscLayer::PluginSplitDetail => "Back",
        crate::app::EscLayer::PluginQuery => "Clear",
        crate::app::EscLayer::PluginPop => "Back",
        crate::app::EscLayer::PluginExit => "Back",
        crate::app::EscLayer::EmojiMenu => "Close menu",
        crate::app::EscLayer::SubView => "Back",
        crate::app::EscLayer::ClipFilter => "All types",
        crate::app::EscLayer::Scope => "Back",
        crate::app::EscLayer::Query => "Clear",
        crate::app::EscLayer::Hide => "Hide",
        crate::app::EscLayer::None => "",
    }
}

fn contextual_footer_shortcuts(s: &AppState) -> Vec<(&'static str, &'static str)> {
    use crate::model::PanelAction;
    let mut out = Vec::new();
    let push_unique =
        |list: &mut Vec<(&'static str, &'static str)>, key: &'static str, label: &'static str| {
            if list.len() < 2 && !list.iter().any(|(existing, _)| *existing == key) {
                list.push((key, label));
            }
        };
    if s.selected_row()
        .is_some_and(|row| matches!(row.kind, RowKind::Clipboard | RowKind::Snippet))
    {
        push_unique(&mut out, "Ctrl+Enter", "Copy");
    }
    let priority = [
        PanelAction::OpenFileLocation,
        PanelAction::CopyPath,
        PanelAction::CopyOcrText,
        PanelAction::OpenInTerminal,
        PanelAction::TogglePin,
        PanelAction::DeleteClipboard,
    ];
    for action in priority {
        if out.len() >= 2 {
            break;
        }
        if !s.panel_actions.contains(&action) {
            continue;
        }
        let Some(shortcut) = action.shortcut_label() else {
            continue;
        };
        let label = match action {
            PanelAction::OpenFileLocation => "Location",
            PanelAction::CopyPath => "Copy Path",
            PanelAction::CopyOcrText => "Copy Text",
            PanelAction::OpenInTerminal => "Terminal",
            PanelAction::TogglePin => {
                if s.selected_row().is_some_and(|row| row.pinned) {
                    "Unpin"
                } else {
                    "Pin"
                }
            }
            PanelAction::DeleteClipboard => "Remove",
            _ => continue,
        };
        push_unique(&mut out, shortcut, label);
    }
    out
}

/// Root view for the detached log/text preview window.
pub fn file_preview_window_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let _motion_guard = MotionGuard::enter(s.settings.reduced_motion);
    cx.press_on_return();
    cx.focus_ring(2.0, 1.0, theme::accent());
    let preview = s.file_preview.as_ref();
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
            if s.preview_window_wrap {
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
    if s.preview_window_wrap {
        body = body.wrap();
    }
    let inner = if s.preview_window_wrap {
        col().w_full().padding(16.0).child(body)
    } else {
        col().padding(16.0).child(body)
    };
    let scroll = if s.preview_window_wrap {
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

fn footer(s: &AppState, glow: ActionGlowEnv) -> El {
    if s.scope == Scope::Emoji && s.subview.is_none() && !s.panel_open {
        return emoji_footer(s);
    }
    let mut hints = row().key("footer-hints").gap(8.0).center_y();
    let mut right = row().key("footer-right").gap(8.0).center_y().shrink_by(0.0);
    if s.panel_open {
        hints = hints
            .child(footer_hint("Type", "Filter"))
            .child(footer_hint("↑↓", "Select"))
            .child(footer_hint("Enter", "Run"))
            .child(footer_hint("← / Esc", "Back"));
    } else if s.subview.is_some() {
        if s.subview == Some(SubView::ScriptOutput) {
            let running = s
                .script_view
                .as_ref()
                .is_some_and(|view| view.status.is_running());
            hints = hints
                .child(footer_hint(
                    "Esc",
                    if running { "Cancel & close" } else { "Back" },
                ))
                .child(footer_hint_choices(&["Tab", "Shift+Tab"], "Select"))
                .child(footer_hint("Enter", "Activate"));
        } else if s.subview == Some(SubView::ScreenOcr) {
            hints = hints.child(footer_hint("Esc", "Back"));
            if matches!(
                s.screen_ocr,
                Some(crate::screen_ocr::ScreenOcrOutcome::Text(_))
            ) {
                if s.query.focused {
                    hints = hints
                        .child(footer_hint("Enter", "Copy & close"))
                        .child(footer_hint("Ctrl+Enter", "Copy & keep open"))
                        .child(footer_hint_choices(&["Tab", "Shift+Tab"], "Actions"));
                } else {
                    hints = hints
                        .child(footer_hint_choices(&["Tab", "Shift+Tab"], "Select"))
                        .child(footer_hint("Enter", "Activate"))
                        .child(footer_hint("Ctrl+Enter", "Copy & keep open"));
                }
            } else {
                hints = hints
                    .child(footer_hint_choices(&["Tab", "Shift+Tab"], "Actions"))
                    .child(footer_hint("Enter", "Activate"));
            }
        } else if s.subview == Some(SubView::ColorPalette) {
            hints = hints
                .child(footer_hint("Esc", "Back"))
                .child(footer_hint("↑↓←→", "Select"))
                .child(footer_hint_choices(&["Enter", "Space"], "Copy hex"));
        } else if s.subview == Some(SubView::Weather) {
            let loading = s
                .weather_inflight
                .contains(&s.weather_inflight_key_selected());
            hints = hints
                .child(weather_attribution(loading))
                .child(footer_hint("Tab", "Units"));
            if s.weather_search_active() {
                hints = hints
                    .child(footer_hint("Esc", "Clear"))
                    .child(footer_hint("↑↓", "Select"))
                    .child(footer_hint("Enter", "Select city"));
            } else {
                hints = hints.child(footer_hint("Esc", "Back"));
            }
            right = right.child(weather_data_attribution());
        } else if s.subview == Some(SubView::Plugin) {
            let plugin = s.plugin_view.as_ref();
            let top = plugin.and_then(|view| view.top());
            let is_grid = top.is_some_and(|entry| {
                matches!(entry.view, runecall_plugin_proto::ui::View::Grid(_))
            });
            let is_list = top.is_some_and(|entry| {
                matches!(entry.view, runecall_plugin_proto::ui::View::List(_))
            });
            let is_form = top.is_some_and(|entry| {
                matches!(entry.view, runecall_plugin_proto::ui::View::Form(_))
            });
            let is_detail = top.is_some_and(|entry| {
                matches!(entry.view, runecall_plugin_proto::ui::View::Detail(_))
            });
            let detail_has_meta = top.is_some_and(|entry| {
                matches!(
                    &entry.view,
                    runecall_plugin_proto::ui::View::Detail(detail)
                        if !detail.content.metadata.is_empty()
                )
            });
            let has_filter_tabs = top.is_some_and(|entry| match &entry.view {
                runecall_plugin_proto::ui::View::List(list) => list
                    .filter_dropdown
                    .as_ref()
                    .is_some_and(|filter| filter.options.len() > 1),
                runecall_plugin_proto::ui::View::Grid(grid) => grid
                    .filter_dropdown
                    .as_ref()
                    .is_some_and(|filter| filter.options.len() > 1),
                runecall_plugin_proto::ui::View::Detail(_)
                | runecall_plugin_proto::ui::View::Form(_) => false,
            });
            // Left: default framework navigation hints.
            let split_focused = top.is_some_and(|entry| entry.split_detail_focused);
            hints = hints.child(footer_hint("Esc", "Back"));
            if is_grid {
                hints = hints.child(footer_hint("Arrows", "Select"));
            } else if is_list && split_focused {
                hints = hints
                    .child(footer_hint("Up/Down", "Scroll"))
                    .child(footer_hint("Left", "List"));
            } else if is_list {
                hints = hints.child(footer_hint("Up/Down", "Select"));
                if top.is_some_and(|entry| entry.showing_detail) {
                    hints = hints.child(footer_hint("Right", "Pane"));
                }
            } else if is_form {
                hints = hints.child(footer_hint("Tab", "Next field"));
            } else if is_detail {
                hints = hints.child(footer_hint("↑↓", "Scroll"));
                if detail_has_meta {
                    hints = hints.child(footer_hint("←→", "Pane"));
                }
            }
            if has_filter_tabs {
                hints = hints.child(footer_hint_choices(&["Tab", "Shift+Tab"], "Tabs"));
            }
            // Right: plugin-defined actions and the animated Actions button.
            if !is_form {
                let primary_label = plugin
                    .and_then(|view| view.primary_action())
                    .map(|action| action.title)
                    .map(|title| title.trim().to_owned())
                    .filter(|title| !title.is_empty() && title.chars().count() <= 22)
                    .unwrap_or_else(|| "Open".to_owned());
                right = right.child(
                    el().key(format!("footer-plugin-enter-{primary_label}"))
                        .transition(enter_anim(0.0, 4.0))
                        .child(footer_hint("Enter", &primary_label)),
                );
            }
            if let Some(secondary_label) = plugin
                .and_then(|view| view.secondary_action())
                .map(|action| action.title)
                .map(|title| title.trim().to_owned())
                .filter(|title| !title.is_empty())
                .map(|title| {
                    if title.chars().count() <= 22 {
                        title
                    } else {
                        "Action".to_owned()
                    }
                })
            {
                right = right.child(
                    el().key(format!("footer-plugin-secondary-{secondary_label}"))
                        .transition(enter_anim(0.0, 4.0))
                        .child(footer_hint("Ctrl+Enter", &secondary_label)),
                );
            }
            // Opt-in footer hints (Action::footer_hint): actions beyond the
            // primary/secondary pair that carry a shortcut can ask to be
            // shown here, capped so the bar never overflows.
            if !is_form {
                let mut shown = 0;
                for row in plugin
                    .map_or_else(Vec::new, |view| view.flattened_actions())
                    .into_iter()
                    .skip(2)
                {
                    if shown >= 2 {
                        break;
                    }
                    let action = row.action;
                    if !action.footer_hint {
                        continue;
                    }
                    let Some(shortcut) = action
                        .shortcut
                        .as_deref()
                        .map(str::trim)
                        .filter(|shortcut| !shortcut.is_empty())
                    else {
                        continue;
                    };
                    let title = action.title.trim();
                    if title.is_empty() || title.chars().count() > 22 {
                        continue;
                    }
                    right = right.child(
                        el().key(format!("footer-plugin-hint-{}", action.id))
                            .transition(enter_anim(0.0, 4.0))
                            .child(footer_hint(shortcut, title)),
                    );
                    shown += 1;
                }
            }
            let action_count = plugin.map_or(0, |view| view.flattened_actions().len());
            if action_count > 0 {
                right = right.child(plugin_footer_actions_button(action_count, glow));
            }
        } else {
            hints = hints
                .child(footer_hint("Esc", "Back"))
                .child(footer_hint("↑↓", "Select"))
                .child(footer_hint("Enter", "Activate"));
        }
    } else {
        let weather_card = s.selected_weather_card()
            && !s
                .selected_row()
                .is_some_and(|row| row.eval.as_ref().is_some_and(|eval| eval.is_loading()));
        let enter_label = if weather_card {
            "View Weather"
        } else {
            s.selected_row().map_or("Open", ResultRow::enter_hint)
        };
        let has_sections = s
            .entries
            .iter()
            .filter(|entry| matches!(entry, ListEntry::Header { .. }))
            .count()
            >= 2;
        hints = hints.child(
            el().key(format!("footer-enter-{enter_label}"))
                .transition(enter_anim(0.0, 4.0))
                .child(footer_hint("Enter", enter_label)),
        );
        if s.selected_preview_path().is_some() && !s.preview_window_open {
            hints = hints.child(
                el().key("footer-preview")
                    .child(footer_hint("Ctrl+Enter", "Preview")),
            );
        }
        for (shortcut, label) in contextual_footer_shortcuts(s) {
            hints = hints.child(
                el().key(format!("footer-ctx-{shortcut}"))
                    .child(footer_hint(shortcut, label)),
            );
        }
        if weather_card {
            hints = hints.child(footer_hint("Space", "Open weather"));
        }
        if has_sections {
            hints = hints.child(
                el().key("footer-alt-section")
                    .child(footer_hint("Alt+↑↓", "Section")),
            );
        }
        if s.scope == Scope::Clipboard {
            hints = hints.child(footer_hint("Ctrl+T", "Filter"));
        }
        if s.selected_row().is_some_and(|row| {
            matches!(
                row.action,
                Action::OpenFile { .. } | Action::BrowseFolder { .. }
            )
        }) && crate::path_browse::parse_path_query(&s.query.text).is_some()
        {
            hints = hints.child(footer_hint("Ctrl+Space", "Select"));
        }
        if s.path_browsing {
            let folder_selected = s
                .selected_row()
                .is_some_and(|row| matches!(row.action, Action::BrowseFolder { .. }));
            if folder_selected {
                hints = hints.child(footer_hint_choices(
                    &["Ctrl+Tab", "Ctrl+Shift+Tab"],
                    "Open / Parent",
                ));
            } else {
                hints = hints.child(footer_hint("Ctrl+Shift+Tab", "Parent"));
            }
        } else if s.invocation_context().is_some() {
            hints = hints.child(footer_hint_choices(&["Tab", "Shift+Tab"], "Args"));
        }
        let esc = esc_label(s);
        right = right.child(
            el().key(format!("footer-esc-{esc}"))
                .child(footer_hint("Esc", esc)),
        );
        if s.selected_row().is_some() && !s.panel_actions.is_empty() {
            right = right.child(footer_actions_button(s, "→", glow));
        }
    }

    let position = if s.results.is_empty() || s.subview.is_some() {
        String::new()
    } else if s.multi_selected.is_empty() {
        format!("{} / {}", s.selected + 1, s.results.len())
    } else {
        format!(
            "{} selected · {} / {}",
            s.multi_selected.len(),
            s.selected + 1,
            s.results.len()
        )
    };
    if !position.is_empty() {
        right = right.child(
            text(position)
                .key("footer-pos")
                .font(theme::style(10.5, 600.0))
                .color(theme::faint()),
        );
    }

    row()
        .key("footer")
        .w_full()
        .h(FOOTER_HEIGHT)
        .px(14.0)
        .gap(8.0)
        .center_y()
        .fill(theme::footer_fill())
        .child(hints)
        .child(el().grow(1.0))
        .child(right)
}

// ---- Modal -----------------------------------------------------------------------------------

fn dialog_button(key: &'static str, label: &'static str, primary: bool) -> El {
    let fill = if primary {
        theme::alpha(theme::rose(), 0.26)
    } else {
        theme::veil(0.06)
    };
    let border = if primary {
        theme::alpha(theme::rose(), 0.52)
    } else {
        theme::border_soft()
    };
    let hover = if primary {
        theme::alpha(theme::rose(), 0.34)
    } else {
        theme::veil(0.11)
    };
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(fill)
        .border(1.0, border)
        .hover_fill(hover)
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return()
        .child(
            text(label)
                .font(theme::style(12.5, 600.0))
                .color(if primary {
                    theme::dialog_primary_text()
                } else {
                    theme::ink()
                }),
        )
}

fn confirm_dialog(
    key: &'static str,
    title: &str,
    body: &str,
    confirm_key: &'static str,
    confirm_label: &'static str,
    on_confirm: fn(&mut AppState, &mut Tx),
) -> El {
    let cancel = dialog_button("modal-cancel", "Cancel", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx));
    let confirm = dialog_button(confirm_key, confirm_label, true)
        .autofocus()
        .default_button()
        .on_press(on_confirm);
    let dialog = col()
        .key(key)
        .role("dialog")
        .label(title.to_owned())
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .directional_focus()
        .w(376.0)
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
                    el().size(30.0, 30.0)
                        .radius(9.0)
                        .fill(theme::alpha(theme::rose(), 0.2))
                        .border(1.0, theme::alpha(theme::rose(), 0.4))
                        .center()
                        .child(text("!").font(theme::style(15.0, 760.0)).color(theme::mix(
                            theme::rose(),
                            theme::ink(),
                            0.35,
                        ))),
                )
                .child(
                    text(title.to_owned())
                        .font(theme::style(17.0, 650.0))
                        .color(theme::ink()),
                ),
        )
        .child(
            text(body.to_owned())
                .font(theme::style(13.0, 450.0))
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

    el().key("modal-scrim")
        .pin(
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
        )
        .radius(CARD_RADIUS)
        .continuous_corners()
        .backdrop_blur(8.0)
        .fill(theme::scrim())
        .center()
        .child(dialog)
}

fn modal_overlay(s: &AppState, glow: ActionGlowEnv) -> Option<El> {
    match &s.modal {
        Modal::None => None,
        Modal::ClearClipboard => {
            let count = s.clipboard_count;
            let noun = if count == 1 { "entry" } else { "entries" };
            Some(confirm_dialog(
                "clear-dialog",
                "Clear clipboard history?",
                &format!("Remove all {count} saved clipboard {noun}? This cannot be undone."),
                "modal-clear",
                "Clear history",
                |s, tx| s.confirm_clear_clipboard(tx),
            ))
        }
        Modal::KillProcess { pid, name } => Some(confirm_dialog(
            "kill-dialog",
            "Kill process?",
            &format!(
                "Terminate {name} (PID {pid})? Unsaved work in that window may be lost. Protected or elevated processes cannot be terminated."
            ),
            "modal-kill",
            "Kill process",
            |s, tx| s.confirm_kill_process(tx),
        )),
        Modal::ConfirmUninstall { name, target } => {
            let body = if matches!(target, crate::model::LaunchTarget::PackagedApp { .. }) {
                if cfg!(target_os = "linux") {
                    format!(
                        "Uninstall \"{name}\"? Flatpak will remove this packaged app for your account. Save your work and close the app first."
                    )
                } else {
                    format!(
                        "Uninstall \"{name}\"? Windows will remove the packaged app for your account. Save your work and close the app first."
                    )
                }
            } else {
                format!(
                    "Uninstall \"{name}\"? This launches the app's own uninstaller. Save your work and close the app first."
                )
            };
            Some(confirm_dialog(
                "uninstall-dialog",
                "Uninstall app?",
                &body,
                "modal-uninstall",
                "Uninstall",
                |s, tx| s.confirm_uninstall_app(tx),
            ))
        }
        Modal::ConfirmSystem(action) => Some(confirm_dialog(
            "system-dialog",
            action.title(),
            action.confirm_body(),
            "modal-system-confirm",
            action.confirm_label(),
            |s, tx| s.confirm_system_action(tx),
        )),
        Modal::SetAlias { label, .. } => Some(alias_dialog(s, label)),
        Modal::SetViewKeyword { scope } => Some(view_keyword_dialog(s, *scope)),
        Modal::RenameFile { name, .. } => Some(rename_dialog(s, name)),
        Modal::CreateEntry { parent, kind } => Some(create_entry_dialog(s, parent, *kind)),
        Modal::MoveFile { paths, name } => Some(move_dialog(s, paths.len(), name)),
        Modal::SaveImage { .. } => Some(save_image_dialog(s)),
        Modal::Backup { mode } => Some(backup_dialog(s, *mode)),
        Modal::ConfirmImportBackup { source } => Some(confirm_dialog(
            "import-dialog",
            "Import backup?",
            &format!(
                "Replace settings, commands, and aliases from {}? Clipboard history and timers are not changed.",
                source.display()
            ),
            "modal-import",
            "Import",
            |s, tx| s.confirm_import_backup(tx),
        )),
        Modal::ConfirmRecycle { paths, name } => {
            let body = if cfg!(target_os = "linux") {
                if paths.len() == 1 {
                    format!("Move \"{name}\" to the Bin? You can restore it later from the Bin.")
                } else {
                    format!(
                        "Move {} items to the Bin? You can restore them later from the Bin.",
                        paths.len()
                    )
                }
            } else if paths.len() == 1 {
                format!(
                    "Move \"{name}\" to the Recycle Bin? You can restore it later from the Recycle Bin."
                )
            } else {
                format!(
                    "Move {} items to the Recycle Bin? You can restore them later from the Recycle Bin.",
                    paths.len()
                )
            };
            let title = if cfg!(target_os = "linux") {
                "Move to Bin?"
            } else {
                "Move to Recycle Bin?"
            };
            let btn = if cfg!(target_os = "linux") {
                "Move to Bin"
            } else {
                "Move to Recycle Bin"
            };
            Some(confirm_dialog(
                "recycle-dialog",
                title,
                &body,
                "modal-recycle",
                btn,
                |s, tx| s.confirm_recycle_path(tx),
            ))
        }
        Modal::Onboarding => Some(crate::onboarding::dialog(s, glow)),
        Modal::PatchNotes => Some(patch_notes_dialog()),
        Modal::MissingDependencies(prompt) => Some(dependency_dialog(prompt)),
    }
}

fn dependency_dialog(prompt: &crate::model::DependencyPrompt) -> El {
    let has_command = prompt.command.is_some();
    let mut tools_row = row().w_full().gap(6.0).flex_wrap();
    for tool in &prompt.tools {
        tools_row = tools_row.child(
            row()
                .h(23.0)
                .px(8.0)
                .radius(6.0)
                .center()
                .fill(theme::inset_tint())
                .border(1.0, theme::border_faint())
                .child(
                    text(tool.clone())
                        .font(theme::style(10.5, 600.0))
                        .color(theme::ink()),
                ),
        );
    }

    let intro = if has_command {
        format!(
            "{} can't run on Linux until these tools are installed. Install them, then try again.",
            prompt.feature
        )
    } else {
        format!(
            "{} can't run on Linux until these tools are installed. Install them with your package manager, then try again.",
            prompt.feature
        )
    };

    let mut body = col()
        .w_full()
        .gap(12.0)
        .px(20.0)
        .pt(20.0)
        .pb(16.0)
        .child(
            row()
                .gap(10.0)
                .center_y()
                .child(
                    el().size(30.0, 30.0)
                        .radius(9.0)
                        .fill(theme::alpha(theme::accent(), 0.18))
                        .border(1.0, theme::alpha(theme::accent(), 0.44))
                        .center()
                        .child(
                            text("!")
                                .font(theme::style(15.0, 760.0))
                                .color(theme::accent_soft()),
                        ),
                )
                .child(
                    col()
                        .gap(1.0)
                        .child(
                            text("Install missing dependencies")
                                .font(theme::style(17.0, 650.0))
                                .color(theme::ink()),
                        )
                        .child(
                            text(prompt.feature.clone())
                                .font(theme::style(10.5, 450.0))
                                .color(theme::faint()),
                        ),
                ),
        )
        .child(
            text(intro)
                .font(theme::style(12.5, 450.0))
                .color(theme::muted())
                .wrap(),
        )
        .child(
            text("MISSING TOOLS")
                .font(theme::style(9.0, 700.0))
                .color(theme::faint()),
        )
        .child(tools_row);

    if let Some(command) = &prompt.command {
        let cmd_len = command.len();
        body = body
            .child(
                text("INSTALL COMMAND")
                    .font(theme::style(9.0, 700.0))
                    .color(theme::faint()),
            )
            .child(
                col()
                    .key("dependency-command-box")
                    .w_full()
                    .padding(12.0)
                    .radius(10.0)
                    .fill(theme::inset_tint())
                    .border(1.0, theme::border_faint())
                    .child(
                        text(command.clone())
                            .font(theme::style(11.5, 480.0).lh(17.0))
                            .span_family(0..cmd_len, SpanFamily::Mono)
                            .color(theme::ink())
                            .wrap(),
                    ),
            );
    }

    let copy_label = if prompt.copied {
        "Copied"
    } else {
        "Copy command"
    };
    let copy_button = row()
        .key("dependency-copy")
        .role("button")
        .label(copy_label)
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(if prompt.copied {
            theme::alpha(theme::green(), 0.22)
        } else {
            theme::alpha(theme::prompt_green(), 0.18)
        })
        .border(1.0, theme::alpha(theme::prompt_green(), 0.48))
        .hover_fill(theme::alpha(theme::prompt_green(), 0.28))
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return()
        .default_button()
        .autofocus()
        .on_press(|s: &mut AppState, tx: &mut Tx| s.copy_dependency_command(tx))
        .child(
            text(copy_label)
                .font(theme::style(12.5, 600.0))
                .color(if prompt.copied {
                    theme::green_soft()
                } else {
                    theme::ink()
                }),
        );

    let mut close_button = row()
        .key("dependency-close")
        .role("button")
        .label("Close")
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(theme::veil(0.06))
        .border(1.0, theme::border_soft())
        .hover_fill(theme::veil(0.11))
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return();
    if !has_command {
        // Without a detected package manager the only action is closing the modal.
        close_button = close_button.autofocus().default_button();
    }
    let close_button = close_button
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .child(
            text("Close")
                .font(theme::style(12.5, 600.0))
                .color(theme::ink()),
        );

    let mut actions = row().w_full().gap(8.0).center_y();
    if let Some(error) = &prompt.copy_error {
        actions = actions.child(
            text(format!("Could not copy: {error}"))
                .font(theme::style(10.5, 520.0))
                .color(theme::rose())
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        );
    } else if prompt.copied {
        actions = actions.child(
            text("Copied to clipboard")
                .font(theme::style(10.5, 540.0))
                .color(theme::green_soft())
                .grow(1.0),
        );
    } else {
        actions = actions.child(el().grow(1.0));
    }
    if has_command {
        actions = actions.child(copy_button);
    }
    actions = actions.child(close_button);
    body = body.child(actions);

    let mut footer_bar = row()
        .key("dependency-footer")
        .w_full()
        .h(FOOTER_HEIGHT)
        .px(14.0)
        .gap(8.0)
        .center_y()
        .fill(theme::footer_fill());
    if has_command {
        footer_bar = footer_bar
            .child(footer_hint_choices(&["Enter", "Ctrl+C"], "Copy command"))
            .child(footer_hint_choices(&["Tab", "Shift+Tab"], "Move"))
            .child(footer_hint("Esc", "Close"));
    } else {
        footer_bar = footer_bar.child(footer_hint_choices(&["Enter", "Esc"], "Close"));
    }

    let dialog = col()
        .key("dependency-dialog")
        .role("dialog")
        .label("Install missing dependencies")
        .directional_focus()
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .on_key(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            s.handle_dependency_modal_shortcut(ev, tx)
        })
        .w(500.0)
        .radius(16.0)
        .clip_rounded(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(18.0, 54.0, theme::shadow())
        .child(body)
        .child(el().w_full().h(1.0).fill(theme::border_faint()))
        .child(footer_bar);

    el().key("modal-scrim")
        .pin(
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
        )
        .radius(CARD_RADIUS)
        .continuous_corners()
        .backdrop_blur(8.0)
        .fill(theme::scrim())
        .center()
        .child(dialog)
}

fn patch_notes_dialog() -> El {
    use crate::patch_notes::PatchNotesBlock;

    let entries = crate::patch_notes::all();
    let current_version = crate::patch_notes::normalize_version(crate::model::APP_VERSION);
    let mut list = col().w_full().gap(10.0);
    if entries.is_empty() {
        list = list.child(
            text("No patch notes yet.")
                .font(theme::style(12.0, 480.0))
                .color(theme::muted()),
        );
    } else {
        for (index, entry) in entries.iter().enumerate() {
            let normalized = crate::patch_notes::normalize_version(&entry.version);
            let is_current = normalized == current_version;
            let version_label = if entry.is_unreleased() {
                "Unreleased".to_owned()
            } else {
                format!("v{normalized}")
            };
            let mut header = row().w_full().gap(8.0).center_y().child(
                text(version_label)
                    .font(theme::style(13.0, 680.0))
                    .color(theme::ink()),
            );
            if is_current {
                header = header.child(alias_badge("CURRENT"));
            } else if index == 0 {
                header = header.child(alias_badge("LATEST"));
            }
            let mut section = col()
                .key(format!("patch-notes-version-{}", normalized.to_lowercase()))
                .w_full()
                .gap(4.0)
                .child(header);
            for block in &entry.blocks {
                match block {
                    PatchNotesBlock::Heading(heading) => {
                        section = section.child(
                            text(heading.to_uppercase())
                                .font(theme::style(9.0, 700.0))
                                .color(theme::faint())
                                .pt(2.0),
                        );
                    }
                    PatchNotesBlock::Bullet(line) => {
                        section = section.child(
                            row()
                                .w_full()
                                .gap(7.0)
                                .child(
                                    text("•")
                                        .font(theme::style(11.0, 700.0))
                                        .color(theme::accent_soft()),
                                )
                                .child(
                                    text(line.clone())
                                        .font(theme::style(11.5, 470.0))
                                        .color(theme::ink())
                                        .wrap()
                                        .grow(1.0)
                                        .min_w(0.0),
                                ),
                        );
                    }
                    PatchNotesBlock::Paragraph(paragraph) => {
                        section = section.child(
                            text(paragraph.clone())
                                .font(theme::style(11.5, 450.0))
                                .color(theme::muted())
                                .wrap(),
                        );
                    }
                }
            }
            if index + 1 < entries.len() {
                section = section.child(el().w_full().h(1.0).fill(theme::border_faint()).mt(4.0));
            }
            list = list.child(section);
        }
    }

    let notes_box = col()
        .key("patch-notes-box")
        .w_full()
        .h(300.0)
        .padding(12.0)
        .radius(10.0)
        .clip_rounded(10.0)
        .fill(theme::inset_tint())
        .border(1.0, theme::border_faint())
        .child(
            col()
                .key("patch-notes-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .scroll_margin(SCROLL_END_PAD)
                .on_scroll_offset_state(|s: &mut AppState, pos: ScrollPos, tx: &mut Tx| {
                    let resync_target = !matches!(pos.source, rune::ScrollSource::Programmatic);
                    s.update_patch_notes_scroll(pos.offset[1], pos.max[1], resync_target);
                    tx.live_only();
                })
                .child(col().w_full().pb(SCROLL_END_PAD).child(list)),
        );

    let dialog_body = col()
        .w_full()
        .gap(12.0)
        .px(20.0)
        .pt(20.0)
        .pb(16.0)
        .child(
            row()
                .gap(10.0)
                .center_y()
                .child(
                    el().size(30.0, 30.0)
                        .radius(9.0)
                        .fill(theme::alpha(theme::green(), 0.16))
                        .border(1.0, theme::alpha(theme::green(), 0.42))
                        .center()
                        .child(
                            text("NEW")
                                .font(theme::style(9.5, 720.0))
                                .color(theme::green_soft()),
                        ),
                )
                .child(
                    col()
                        .gap(1.0)
                        .child(
                            text("Patch notes")
                                .font(theme::style(17.0, 650.0))
                                .color(theme::ink()),
                        )
                        .child(
                            text(format!("Runecall v{}", crate::model::APP_VERSION))
                                .font(theme::style(10.5, 450.0))
                                .color(theme::faint()),
                        ),
                ),
        )
        .child(notes_box);

    let footer_bar = row()
        .key("patch-notes-footer")
        .w_full()
        .h(FOOTER_HEIGHT)
        .px(14.0)
        .gap(8.0)
        .center_y()
        .fill(theme::footer_fill())
        .child(footer_hint_choices(&["Enter", "Esc"], "Close"))
        .child(footer_hint("↑↓", "Scroll"));

    let dialog = col()
        .key("patch-notes-dialog")
        .role("dialog")
        .label("Patch notes")
        .focusable(true)
        .autofocus()
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .on_key(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| s.handle_patch_notes_key(ev, tx))
        .w(500.0)
        .radius(16.0)
        .clip_rounded(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(18.0, 54.0, theme::shadow())
        .child(dialog_body)
        .child(el().w_full().h(1.0).fill(theme::border_faint()))
        .child(footer_bar);

    el().key("modal-scrim")
        .pin(
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
        )
        .radius(CARD_RADIUS)
        .continuous_corners()
        .backdrop_blur(8.0)
        .fill(theme::scrim())
        .center()
        .child(dialog)
}

fn rename_dialog(s: &AppState, old_name: &str) -> El {
    let input = text_input(&s.rename_draft, theme::style(15.0, 500.0))
        .key("rename-input")
        .label(format!("Rename {old_name}"))
        .single_line()
        .w_full()
        .color(theme::ink())
        .placeholder("New name", theme::muted())
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(|s: &mut AppState| &mut s.rename_draft)
        .on_input_change(|s: &mut AppState, _tx: &mut Tx| s.rename_error = None)
        .on_input_key(|s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx| {
            s.handle_rename_key(ev, tx)
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.confirm_rename_file(tx));
    let cancel = dialog_button("modal-cancel", "Cancel", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx));
    let save = row()
        .key("rename-save")
        .role("button")
        .label("Rename")
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(theme::alpha(theme::prompt_green(), 0.18))
        .border(1.0, theme::alpha(theme::prompt_green(), 0.48))
        .hover_fill(theme::alpha(theme::prompt_green(), 0.26))
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return()
        .default_button()
        .on_press(|s: &mut AppState, tx: &mut Tx| s.confirm_rename_file(tx))
        .child(
            text("Rename")
                .font(theme::style(12.5, 600.0))
                .color(theme::green_soft()),
        );
    let dialog = col()
        .key("rename-dialog")
        .role("dialog")
        .label(format!("Rename {old_name}"))
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .directional_focus()
        .w(400.0)
        .padding(20.0)
        .gap(12.0)
        .radius(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(
            18.0,
            54.0,
            theme::shadow(),
        )
        .child(
            row().gap(8.0).center_y().child(alias_badge("file")).child(
                text(format!("Rename \"{old_name}\""))
                    .font(theme::style(15.0, 640.0))
                    .color(theme::ink())
                    .truncate(),
            ),
        )
        .child(
            row()
                .w_full()
                .h(38.0)
                .px(10.0)
                .radius(8.0)
                .center_y()
                .fill(theme::inset_tint())
                .border(1.0, theme::border_soft())
                .child(input),
        )
        .children(s.rename_error.as_ref().map(|error| {
            text(error.clone())
                .font(theme::style(11.5, 520.0))
                .color(theme::rose())
                .wrap()
        }))
        .child(
            text(if cfg!(target_os = "linux") {
                "Include the extension if needed. Invalid filename characters and existing names are rejected."
            } else {
                "Include the extension if needed. Invalid Windows characters and existing names are rejected."
            })
                .font(theme::style(11.5, 450.0))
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
                .child(save),
        );

    el().key("modal-scrim")
        .pin(
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
        )
        .radius(CARD_RADIUS)
        .continuous_corners()
        .backdrop_blur(8.0)
        .fill(theme::scrim())
        .center()
        .child(dialog)
}

fn create_entry_dialog(s: &AppState, parent: &std::path::Path, kind: NewEntryKind) -> El {
    let title = format!("New {}", kind.noun());
    let input = text_input(&s.create_draft, theme::style(15.0, 500.0))
        .key("create-input")
        .label(title.clone())
        .single_line()
        .w_full()
        .color(theme::ink())
        .placeholder(kind.default_name(), theme::muted())
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(|s: &mut AppState| &mut s.create_draft)
        .on_input_change(|s: &mut AppState, _tx: &mut Tx| s.create_error = None)
        .on_input_key(|s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx| {
            s.handle_create_key(ev, tx)
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.confirm_create_entry(tx));
    let cancel = dialog_button("modal-cancel", "Cancel", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx));
    let save = row()
        .key("create-save")
        .role("button")
        .label(format!("Create {}", kind.noun()))
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(theme::alpha(theme::prompt_green(), 0.18))
        .border(1.0, theme::alpha(theme::prompt_green(), 0.48))
        .hover_fill(theme::alpha(theme::prompt_green(), 0.26))
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return()
        .default_button()
        .on_press(|s: &mut AppState, tx: &mut Tx| s.confirm_create_entry(tx))
        .child(
            text("Create")
                .font(theme::style(12.5, 600.0))
                .color(theme::green_soft()),
        );
    let dialog = col()
        .key("create-dialog")
        .role("dialog")
        .label(format!("{title} in {}", parent.display()))
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .directional_focus()
        .w(440.0)
        .padding(20.0)
        .gap(12.0)
        .radius(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(18.0, 54.0, theme::shadow())
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(alias_badge(kind.noun()))
                .child(
                    text(title)
                        .font(theme::style(15.0, 640.0))
                        .color(theme::ink())
                        .truncate(),
                ),
        )
        .child(
            text(parent.display().to_string())
                .font(theme::style(10.5, 450.0))
                .color(theme::faint())
                .truncate(),
        )
        .child(
            row()
                .w_full()
                .h(38.0)
                .px(10.0)
                .radius(8.0)
                .center_y()
                .fill(theme::inset_tint())
                .border(1.0, theme::border_soft())
                .child(input),
        )
        .children(s.create_error.as_ref().map(|error| {
            text(error.clone())
                .font(theme::style(11.5, 520.0))
                .color(theme::rose())
                .wrap()
        }))
        .child(
            text(if cfg!(target_os = "linux") {
                "Invalid filename characters and existing names are rejected."
            } else {
                "Invalid Windows characters and existing names are rejected."
            })
            .font(theme::style(11.5, 450.0))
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
                .child(save),
        );

    el().key("modal-scrim")
        .pin(
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
        )
        .radius(CARD_RADIUS)
        .continuous_corners()
        .backdrop_blur(8.0)
        .fill(theme::scrim())
        .center()
        .child(dialog)
}

fn move_dialog(s: &AppState, count: usize, old_name: &str) -> El {
    let heading = if count == 1 {
        format!("Move \"{old_name}\"")
    } else {
        format!("Move {count} items")
    };
    let input = text_input(&s.move_draft, theme::style(14.0, 500.0))
        .key("move-input")
        .label(if count == 1 {
            format!("Move {old_name} to folder")
        } else {
            format!("Move {count} items to folder")
        })
        .single_line()
        .w_full()
        .color(theme::ink())
        .placeholder(
            "Destination folder (e.g. C:\\Users\\you\\Documents)",
            theme::muted(),
        )
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(|s: &mut AppState| &mut s.move_draft)
        .on_input_change(|s: &mut AppState, _tx: &mut Tx| s.move_error = None)
        .on_input_key(|s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx| {
            s.handle_move_key(ev, tx)
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.confirm_move_path(tx));
    let cancel = dialog_button("modal-cancel", "Cancel", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx));
    let save = row()
        .key("move-save")
        .role("button")
        .label("Move")
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(theme::alpha(theme::prompt_green(), 0.18))
        .border(1.0, theme::alpha(theme::prompt_green(), 0.48))
        .hover_fill(theme::alpha(theme::prompt_green(), 0.26))
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return()
        .default_button()
        .on_press(|s: &mut AppState, tx: &mut Tx| s.confirm_move_path(tx))
        .child(
            text("Move")
                .font(theme::style(12.5, 600.0))
                .color(theme::green_soft()),
        );
    let dialog = col()
        .key("move-dialog")
        .role("dialog")
        .label(heading.clone())
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .directional_focus()
        .w(440.0)
        .padding(20.0)
        .gap(12.0)
        .radius(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(
            18.0,
            54.0,
            theme::shadow(),
        )
        .child(
            row().gap(8.0).center_y().child(alias_badge("move")).child(
                text(heading)
                    .font(theme::style(15.0, 640.0))
                    .color(theme::ink())
                    .truncate(),
            ),
        )
        .child(
            row()
                .w_full()
                .h(38.0)
                .px(10.0)
                .radius(8.0)
                .center_y()
                .fill(theme::inset_tint())
                .border(1.0, theme::border_soft())
                .child(input),
        )
        .children(s.move_error.as_ref().map(|error| {
            text(error.clone())
                .font(theme::style(11.5, 520.0))
                .color(theme::rose())
                .wrap()
        }))
        .child(
            text(if count == 1 {
                "Enter an absolute destination folder. The item keeps its name and existing items are never overwritten."
            } else {
                "Enter an absolute destination folder. Items keep their names and existing items are never overwritten."
            })
                .font(theme::style(11.5, 450.0))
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
                .child(save),
        );

    el().key("modal-scrim")
        .pin(
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
        )
        .radius(CARD_RADIUS)
        .continuous_corners()
        .backdrop_blur(8.0)
        .fill(theme::scrim())
        .center()
        .child(dialog)
}

fn save_image_dialog(s: &AppState) -> El {
    let input = text_input(&s.save_draft, theme::style(14.0, 500.0))
        .key("save-input")
        .label("Save image to file")
        .single_line()
        .w_full()
        .color(theme::ink())
        .placeholder(
            "Destination file (e.g. C:\\Users\\you\\Pictures\\runecall.png)",
            theme::muted(),
        )
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(|s: &mut AppState| &mut s.save_draft)
        .on_input_change(|s: &mut AppState, _tx: &mut Tx| s.save_error = None)
        .on_input_key(|s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx| {
            s.handle_save_image_key(ev, tx)
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.confirm_save_image(tx));
    let cancel = dialog_button("modal-cancel", "Cancel", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx));
    let save = row()
        .key("save-save")
        .role("button")
        .label("Save image")
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(theme::alpha(theme::prompt_green(), 0.18))
        .border(1.0, theme::alpha(theme::prompt_green(), 0.48))
        .hover_fill(theme::alpha(theme::prompt_green(), 0.26))
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return()
        .default_button()
        .on_press(|s: &mut AppState, tx: &mut Tx| s.confirm_save_image(tx))
        .child(
            text("Save")
                .font(theme::style(12.5, 600.0))
                .color(theme::green_soft()),
        );
    let dialog = col()
        .key("save-dialog")
        .role("dialog")
        .label("Save image")
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .directional_focus()
        .w(460.0)
        .padding(20.0)
        .gap(12.0)
        .radius(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(18.0, 54.0, theme::shadow())
        .child(
            row().gap(8.0).center_y().child(alias_badge("img")).child(
                text("Save image")
                    .font(theme::style(15.0, 640.0))
                    .color(theme::ink())
                    .truncate(),
            ),
        )
        .child(
            row()
                .w_full()
                .h(38.0)
                .px(10.0)
                .radius(8.0)
                .center_y()
                .fill(theme::inset_tint())
                .border(1.0, theme::border_soft())
                .child(input),
        )
        .children(s.save_error.as_ref().map(|error| {
            text(error.clone())
                .font(theme::style(11.5, 520.0))
                .color(theme::rose())
                .wrap()
        }))
        .child(
            text("Enter an absolute file path. Existing files are never overwritten.")
                .font(theme::style(11.5, 450.0))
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
                .child(save),
        );

    el().key("modal-scrim")
        .pin(
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
        )
        .radius(CARD_RADIUS)
        .continuous_corners()
        .backdrop_blur(8.0)
        .fill(theme::scrim())
        .center()
        .child(dialog)
}

fn backup_dialog(s: &AppState, mode: crate::model::BackupMode) -> El {
    use crate::model::BackupMode;
    let exporting = mode == BackupMode::Export;
    let heading = if exporting {
        "Export backup"
    } else {
        "Import backup"
    };
    let input = text_input(&s.backup_draft, theme::style(14.0, 500.0))
        .key("backup-input")
        .label(if exporting {
            "Export backup to file"
        } else {
            "Import backup from file"
        })
        .single_line()
        .w_full()
        .color(theme::ink())
        .placeholder(
            if exporting {
                "Destination file (e.g. C:\\Users\\you\\Documents\\runecall-backup.json)"
            } else {
                "Backup file path (e.g. C:\\Users\\you\\Documents\\runecall-backup.json)"
            },
            theme::muted(),
        )
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(|s: &mut AppState| &mut s.backup_draft)
        .on_input_change(|s: &mut AppState, _tx: &mut Tx| s.backup_error = None)
        .on_input_key(|s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx| {
            s.handle_backup_key(ev, tx)
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.confirm_backup(tx));
    let cancel = dialog_button("modal-cancel", "Cancel", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx));
    let submit_label = if exporting { "Export" } else { "Import" };
    let save = row()
        .key("backup-save")
        .role("button")
        .label(submit_label)
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(theme::alpha(theme::prompt_green(), 0.18))
        .border(1.0, theme::alpha(theme::prompt_green(), 0.48))
        .hover_fill(theme::alpha(theme::prompt_green(), 0.26))
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return()
        .default_button()
        .on_press(|s: &mut AppState, tx: &mut Tx| s.confirm_backup(tx))
        .child(
            text(submit_label)
                .font(theme::style(12.5, 600.0))
                .color(theme::green_soft()),
        );
    let dialog = col()
        .key("backup-dialog")
        .role("dialog")
        .label(heading)
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .directional_focus()
        .w(470.0)
        .padding(20.0)
        .gap(12.0)
        .radius(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(
            18.0,
            54.0,
            theme::shadow(),
        )
        .child(
            row().gap(8.0).center_y().child(alias_badge("cfg")).child(
                text(heading)
                    .font(theme::style(15.0, 640.0))
                    .color(theme::ink())
                    .truncate(),
            ),
        )
        .child(
            row()
                .w_full()
                .h(38.0)
                .px(10.0)
                .radius(8.0)
                .center_y()
                .fill(theme::inset_tint())
                .border(1.0, theme::border_soft())
                .child(input),
        )
        .children(s.backup_error.as_ref().map(|error| {
            text(error.clone())
                .font(theme::style(11.5, 520.0))
                .color(theme::rose())
                .wrap()
        }))
        .child(
            text(if exporting {
                "Exports settings, commands, snippets, and aliases as JSON. Existing files are never overwritten."
            } else {
                "Imports settings, commands, snippets, and aliases from a Runecall backup JSON file. You will be asked to confirm before anything changes."
            })
            .font(theme::style(11.5, 450.0))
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
                .child(save),
        );

    el().key("modal-scrim")
        .pin(
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
        )
        .radius(CARD_RADIUS)
        .continuous_corners()
        .backdrop_blur(8.0)
        .fill(theme::scrim())
        .center()
        .child(dialog)
}

fn view_keyword_dialog(s: &AppState, scope: Scope) -> El {
    let item_label = scope.view_title().unwrap_or(scope.label());
    let default_keyword = scope.view_keyword();
    let input = text_input(&s.view_keyword_draft, theme::style(15.0, 500.0))
        .key("view-keyword-input")
        .label(format!("Section keyword for {item_label}"))
        .single_line()
        .w_full()
        .color(theme::ink())
        .placeholder("Short keyword (e.g. sys)", theme::muted())
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(|s: &mut AppState| &mut s.view_keyword_draft)
        .on_input_key(|s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx| {
            s.handle_view_keyword_key(ev, tx)
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.confirm_set_view_keyword(tx));
    let cancel = dialog_button("modal-cancel", "Cancel", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx));
    let reset = dialog_button("view-keyword-clear", "Reset", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.clear_view_keyword(tx));
    let save = row()
        .key("view-keyword-save")
        .role("button")
        .label("Save section keyword")
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(theme::alpha(theme::prompt_green(), 0.18))
        .border(1.0, theme::alpha(theme::prompt_green(), 0.48))
        .hover_fill(theme::alpha(theme::prompt_green(), 0.26))
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return()
        .default_button()
        .on_press(|s: &mut AppState, tx: &mut Tx| s.confirm_set_view_keyword(tx))
        .child(
            text("Save")
                .font(theme::style(12.5, 600.0))
                .color(theme::green_soft()),
        );
    let help = if let Some(error) = &s.view_keyword_error {
        text(error.clone())
            .font(theme::style(11.5, 500.0))
            .color(theme::error_text())
            .wrap()
    } else {
        text(format!(
            "Used at the start of a query, for example `{} brightness`. Leave empty to reset to \"{default_keyword}\".",
            crate::model::view_keyword_for(scope, &s.local.view_keywords)
        ))
        .font(theme::style(11.5, 450.0))
        .color(theme::muted())
        .wrap()
    };
    let dialog = col()
        .key("view-keyword-dialog")
        .role("dialog")
        .label(format!("Change section keyword for {item_label}"))
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .directional_focus()
        .w(396.0)
        .padding(20.0)
        .gap(12.0)
        .radius(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(18.0, 54.0, theme::shadow())
        .child(
            row().gap(8.0).center_y().child(alias_badge("key")).child(
                text(format!("Section keyword: {item_label}"))
                    .font(theme::style(15.0, 640.0))
                    .color(theme::ink())
                    .truncate(),
            ),
        )
        .child(
            row()
                .w_full()
                .h(38.0)
                .px(10.0)
                .radius(8.0)
                .center_y()
                .fill(theme::inset_tint())
                .border(1.0, theme::border_soft())
                .child(input),
        )
        .child(help)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(reset)
                .child(el().grow(1.0))
                .child(cancel)
                .child(save),
        );

    el().key("modal-scrim")
        .pin(
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
        )
        .radius(CARD_RADIUS)
        .continuous_corners()
        .backdrop_blur(8.0)
        .fill(theme::scrim())
        .center()
        .child(dialog)
}

fn alias_dialog(s: &AppState, item_label: &str) -> El {
    let input = text_input(&s.alias_draft, theme::style(15.0, 500.0))
        .key("alias-input")
        .label(format!("Alias for {item_label}"))
        .single_line()
        .w_full()
        .color(theme::ink())
        .placeholder("Short alias (e.g. v, term, cb)", theme::muted())
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(|s: &mut AppState| &mut s.alias_draft)
        .on_input_key(|s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx| {
            s.handle_alias_key(ev, tx)
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.confirm_set_alias(tx));
    let cancel = dialog_button("modal-cancel", "Cancel", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx));
    let clear = dialog_button("alias-clear", "Clear", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.clear_alias(tx));
    let save = row()
        .key("alias-save")
        .role("button")
        .label("Save alias")
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(theme::alpha(theme::prompt_green(), 0.18))
        .border(1.0, theme::alpha(theme::prompt_green(), 0.48))
        .hover_fill(theme::alpha(theme::prompt_green(), 0.26))
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return()
        .default_button()
        .on_press(|s: &mut AppState, tx: &mut Tx| s.confirm_set_alias(tx))
        .child(
            text("Save")
                .font(theme::style(12.5, 600.0))
                .color(theme::green_soft()),
        );
    let dialog = col()
        .key("alias-dialog")
        .role("dialog")
        .label(format!("Set alias for {item_label}"))
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .directional_focus()
        .w(376.0)
        .padding(20.0)
        .gap(12.0)
        .radius(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(18.0, 54.0, theme::shadow())
        .child(
            row().gap(8.0).center_y().child(alias_badge("alias")).child(
                text(format!("Alias for {item_label}"))
                    .font(theme::style(15.0, 640.0))
                    .color(theme::ink())
                    .truncate(),
            ),
        )
        .child(
            row()
                .w_full()
                .h(38.0)
                .px(10.0)
                .radius(8.0)
                .center_y()
                .fill(theme::inset_tint())
                .border(1.0, theme::border_soft())
                .child(input),
        )
        .child(
            text("Leave empty to remove the alias. Typing it in All jumps this item to the top.")
                .font(theme::style(11.5, 450.0))
                .color(theme::muted())
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(clear)
                .child(el().grow(1.0))
                .child(cancel)
                .child(save),
        );

    el().key("modal-scrim")
        .pin(
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
        )
        .radius(CARD_RADIUS)
        .continuous_corners()
        .backdrop_blur(8.0)
        .fill(theme::scrim())
        .center()
        .child(dialog)
}
