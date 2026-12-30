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
mod body;
mod chrome;
mod clipboard_preview;
mod context_menu;
mod emoji;
mod empty_state;
mod footer;
mod hidden_pinned;
mod markdown;
mod modal;
mod preview_window;
mod results;
mod settings;
mod subviews;
mod weather_view;

pub use action_drawer::action_glow_shader_spec;
pub(crate) use action_drawer::{ActionGlowEnv, action_glow_layer_with_key};
use action_drawer::{
    action_drawer_overlay, action_glow_env, footer_actions_button, plugin_footer_actions_button,
    row_action_cue,
};
pub use body::content_overflows;
#[cfg(test)]
pub(crate) use body::list_scroll_metrics;
use body::{body, list_scrollbar};
#[cfg(test)]
pub use chrome::placeholder_for;
use chrome::{
    TOOL_ICON_SIZE, header, issue_banners, notice_strip, plugin_permission_update_banner,
    quicklink_arg_bar, row_enter_anim, scope_icon, search_status_wake, text_glow,
};
pub(crate) use chrome::{enter_anim, scroll_fade_wrap, tab_enter_anim};
use clipboard_preview::{clipboard_preview, color_rgb};
use context_menu::context_menu_overlay;
#[cfg(test)]
pub(crate) use context_menu::place_context_menu;
pub(crate) use context_menu::{
    CONTEXT_MENU_ITEM_GAP, CONTEXT_MENU_ITEM_H, CONTEXT_MENU_MARGIN, CONTEXT_MENU_MAX_H,
    CONTEXT_MENU_PAD, CONTEXT_MENU_SECTION_H, CONTEXT_MENU_SEP_H, ContextMenuShellSpec,
    context_menu_divider, context_menu_shell,
};
use emoji::{emoji_dropdown_overlay, emoji_footer, emoji_picker_view};
use empty_state::empty_state;
use footer::{esc_label, footer, footer_hint, footer_hint_choices};
use hidden_pinned::hidden_pinned_view;
pub(crate) use markdown::{clear_markdown_cache, markdown_view};
use modal::modal_overlay;
pub use preview_window::file_preview_window_view;
use results::{
    alias_badge, clip_filter_bar, eval_token_spans, list_entry_el, srgba_to_color,
    weather_icon_color, with_row_clip,
};
#[cfg(test)]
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
        if s.settings_ui.window_open && (s.settings_ui.window.is_none() || rune::is_headless()) {
            return settings_window_view(s, cx);
        }
        return el().key("root").w_full().h_full();
    }
    match s.appearance.raw_scene {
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
    let stationary_weather = s.overlays.subview == Some(SubView::Weather) && s.weather.stationary;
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
        .children(notice_strip(s.overlays.notice.as_ref()))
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
            &s.appearance.aero,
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
    if let Some(menu) = context_menu_overlay(s) {
        root = root.child(menu);
    }
    if let Some(menu) = crate::plugin_view::plugin_context_menu_overlay(s) {
        root = root.child(menu);
    }
    if let Some(modal) = crate::plugin_view::plugin_confirm_overlay(s) {
        root = root.child(modal);
    }
    root
}
