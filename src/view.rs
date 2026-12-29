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

// ---- Header & view chrome --------------------------------------------------------------------

/// Shared 16 pt outline icon size inside the 24 pt result tiles.
const TOOL_ICON_SIZE: f32 = 16.0;

fn scope_icon(scope: Scope, color: Color) -> El {
    match scope {
        Scope::All => crate::ui_icons::icon("runecall-rune", 18.0, color),
        Scope::Applications => crate::ui_icons::icon("grid", TOOL_ICON_SIZE, color),
        Scope::Windows => crate::ui_icons::icon("windows", TOOL_ICON_SIZE, color),
        Scope::Clipboard => crate::ui_icons::icon("clipboard", TOOL_ICON_SIZE, color),
        Scope::System => crate::ui_icons::icon("sliders", TOOL_ICON_SIZE, color),
        Scope::Commands => crate::ui_icons::icon("terminal", TOOL_ICON_SIZE, color),
        Scope::Emoji => crate::ui_icons::icon("smile", TOOL_ICON_SIZE, color),
        Scope::Files => crate::ui_icons::icon("folder", TOOL_ICON_SIZE, color),
    }
}

/// Search placeholder and accessible field label for the active scope/view.
pub fn placeholder_for(scope: Scope) -> &'static str {
    match scope {
        Scope::All => {
            if cfg!(target_os = "linux") {
                "Search apps, files, paths (/ or ~/), windows, clipboard, or calculate..."
            } else {
                "Search apps, files, paths (C:\\ or ~/), windows, clipboard, or calculate..."
            }
        }
        Scope::Applications => "Search installed applications...",
        Scope::Windows => "Search open windows...",
        Scope::Clipboard => "Search clipboard history...",
        Scope::System => "Search system commands & window snapping...",
        Scope::Commands => "Search custom commands, quicklinks & snippets...",
        Scope::Emoji => "Search Emoji & Symbols...",
        Scope::Files => "Search indexed files...",
    }
}

fn clamp_char_boundary(s: &str, mut byte_idx: usize) -> usize {
    byte_idx = byte_idx.min(s.len());
    while byte_idx > 0 && !s.is_char_boundary(byte_idx) {
        byte_idx -= 1;
    }
    byte_idx
}

/// Visual width estimate (logical points at 19 pt proportional sans) for gating horizontal edge
/// fades without conflating UTF-8 bytes or narrow/wide glyphs.
fn estimate_query_width_pt(s: &str) -> f32 {
    s.chars()
        .map(|c| match c {
            'i' | 'j' | 'l' | 't' | 'f' | 'r' | ' ' | '.' | ',' | ':' | ';' | '\'' | '!' | '|'
            | '(' | ')' => 5.5,
            'M' | 'W' | 'm' | 'w' | '@' | '%' => 14.0,
            'A'..='Z' | '0'..='9' => 10.8,
            c if !c.is_ascii() => 18.0,
            _ => 9.5,
        })
        .sum()
}

/// Wrap a scroll viewport in a non-scrolling container whose vertical edge mask tracks the
/// viewport's real measured scroll range.
pub(crate) fn scroll_fade_wrap(
    key: &'static str,
    scroll: El,
    fades: crate::app::ScrollFades,
    top_amt: f32,
    bottom_amt: f32,
) -> El {
    let top_fade = if fades.top { top_amt } else { 0.0 };
    let bottom_fade = if fades.bottom { bottom_amt } else { 0.0 };
    let mut wrap = col().key(key).w_full().grow(1.0).min_h(0.0).child(scroll);
    if top_fade > 0.0 || bottom_fade > 0.0 {
        wrap = wrap.mask_fade_y(top_fade, bottom_fade);
    }
    wrap
}

pub(crate) fn enter_anim(dx: f32, dy: f32) -> Transition {
    if reduced_motion() {
        return Transition::none();
    }
    Transition::asymmetric(
        Transition::offset(dx, dy).combined(Transition::opacity()),
        Transition::none(),
    )
    .springs(theme::ENTER_SPRINGS)
}

pub(crate) fn tab_enter_anim(dx: f32, dy: f32) -> Transition {
    if reduced_motion() {
        return Transition::none();
    }
    Transition::asymmetric(
        Transition::offset(dx, dy).combined(Transition::opacity()),
        Transition::none(),
    )
    .springs(theme::TAB_ENTER_SPRINGS)
}

fn row_enter_anim(s: &AppState, dy: f32) -> Transition {
    if s.tab_switch_anim {
        tab_enter_anim(0.0, dy.min(2.0))
    } else {
        enter_anim(0.0, dy)
    }
}

fn brand_mark(s: &AppState) -> El {
    let has_eval = s.results.first().is_some_and(|r| r.eval.is_some());
    let typing = !s.query.text.is_empty();
    let dot_color = match s.scope {
        Scope::All => {
            if has_eval {
                theme::accent_soft()
            } else {
                theme::accent()
            }
        }
        Scope::Windows | Scope::System => theme::green(),
        Scope::Clipboard | Scope::Emoji | Scope::Applications | Scope::Files => {
            theme::accent_soft()
        }
        Scope::Commands => theme::mint(),
    };
    let border_color = if has_eval {
        theme::alpha(theme::accent(), 0.52)
    } else if typing {
        theme::alpha(theme::prompt_green(), 0.36)
    } else {
        theme::tab_active_border()
    };
    el().key("brand")
        .size(32.0, 32.0)
        .radius(9.0)
        .fill(theme::surface_raised())
        .border(1.0, border_color)
        .motion(spring_or_none(theme::CARD_MOTION))
        .shadow(2.0, 10.0, theme::brand_shadow())
        .center()
        .child(if s.scope == Scope::All {
            el().pr(5.0)
                .child(crate::ui_icons::icon("runecall-rune", 24.0, theme::ink()))
        } else {
            scope_icon(s.scope, theme::ink())
        })
        .child(
            // Key flips on each character so the dot gives a crisp, tiny pulse as you type.
            el().key(format!("brand-dot-{}", s.query.text.len() % 2))
                .pin(
                    None,
                    if s.scope == Scope::All {
                        None
                    } else {
                        Some(5.0)
                    },
                    Some(if s.scope == Scope::All { 7.0 } else { 5.0 }),
                    if s.scope == Scope::All {
                        Some(11.0)
                    } else {
                        None
                    },
                )
                .size(5.0, 5.0)
                .radius(999.0)
                .fill(dot_color)
                .shadow(0.0, 4.0, theme::alpha(dot_color, 0.55))
                .scale(if typing { 1.25 } else { 1.0 })
                .scale_motion(spring_or_none(Spring::new(0.30, 0.22)))
                .transition(if reduced_motion() {
                    Transition::none()
                } else {
                    Transition::asymmetric(
                        Transition::scale(0.65)
                            .allow_small_scale()
                            .combined(Transition::opacity()),
                        Transition::none(),
                    )
                    .springs(theme::ENTER_SPRINGS)
                }),
        )
}

fn text_glow(el: El) -> El {
    let (radius, color) = theme::text_glow();
    el.text_shadow(0.0, 0.0, radius, color)
}

fn plugin_query_placeholder(s: &AppState) -> Option<String> {
    if s.subview != Some(SubView::Plugin) {
        return None;
    }
    let plugin = s.plugin_view.as_ref()?;
    let entry = plugin.top()?;
    let explicit = match &entry.view {
        runecall_plugin_proto::ui::View::List(view) => view.search_placeholder.clone(),
        runecall_plugin_proto::ui::View::Grid(view) => view.search_placeholder.clone(),
        runecall_plugin_proto::ui::View::Detail(_) | runecall_plugin_proto::ui::View::Form(_) => {
            None
        }
    };
    Some(
        explicit
            .filter(|placeholder| !placeholder.trim().is_empty())
            .unwrap_or_else(|| format!("Search {}...", plugin.plugin_name)),
    )
}

fn active_query_edit(s: &AppState) -> &TextEdit {
    if s.subview == Some(SubView::Weather) {
        &s.weather_city_query
    } else {
        &s.query
    }
}

fn header(s: &AppState) -> El {
    let placeholder = if s.subview == Some(SubView::Weather) {
        "Search for a city...".to_owned()
    } else {
        plugin_query_placeholder(s).unwrap_or_else(|| placeholder_for(s.scope).to_owned())
    };
    let active_key = if s.modal != Modal::None || s.subview.is_some() {
        None
    } else if s.panel_open && s.panel_selected < s.panel_actions.len() {
        Some(format!("panel-{}", s.panel_selected))
    } else if s.selected_row().is_some() {
        Some(s.anchor_key(s.selected))
    } else {
        None
    };
    let use_highlight_overlay = s.settings.evaluation.syntax_highlighting
        && s.subview.is_none()
        && !s.query.text.is_empty()
        && s.query.text.is_ascii()
        && s.query.text.len() <= 48
        && !s.query.text.contains('\n')
        && (s.results.first().is_some_and(|r| r.eval.is_some())
            || s.query.text.trim_start().starts_with('=')
            || s.live_intent_active);

    let mut input = text_input(active_query_edit(s), theme::style(19.0, 450.0))
        .key(QUERY_KEY)
        .label(placeholder.clone())
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(if use_highlight_overlay {
            Color::TRANSPARENT
        } else {
            theme::ink()
        })
        .placeholder(placeholder, theme::muted())
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(|s: &mut AppState| {
            if s.subview == Some(SubView::Weather) {
                &mut s.weather_city_query
            } else {
                &mut s.query
            }
        })
        .on_input_change(|s: &mut AppState, tx: &mut Tx| {
            if s.subview == Some(SubView::Weather) {
                s.on_weather_city_query_changed(tx);
            } else {
                s.on_query_changed(tx);
            }
        })
        .on_input_key(on_query_key)
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.submit(tx));
    if !use_highlight_overlay {
        input = text_glow(input);
    }
    if s.modal == Modal::None
        && let Some(key) = active_key
    {
        input = input.active_descendant(key);
    }

    // Approximate visual width in logical points inside the header input slot
    // (window 960 - 32 padding - 32 brand - 32 settings - 24 gaps).
    const QUERY_VIEWPORT_PT: f32 = 840.0;
    let active_edit = active_query_edit(s);
    let total_width = estimate_query_width_pt(&active_edit.text);
    let caret_byte = clamp_char_boundary(&active_edit.text, active_edit.focus);
    let caret_width = estimate_query_width_pt(&active_edit.text[..caret_byte]);
    let overflows_x = total_width > QUERY_VIEWPORT_PT;
    let fade_left = if overflows_x && caret_width > QUERY_VIEWPORT_PT * 0.85 {
        0.05
    } else {
        0.0
    };
    let fade_right = if overflows_x && (total_width - caret_width) > QUERY_VIEWPORT_PT * 0.15 {
        0.04
    } else {
        0.0
    };

    // Unconditional wrapper & tree path so toggling syntax highlighting or horizontal edge
    // fades never remounts the focused `text_input` or flickers its caret.
    let mut input_slot = el()
        .key("query-slot")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h(28.0)
        .child(
            row()
                .key("query-highlight-layer")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .center_y()
                .children(use_highlight_overlay.then(|| {
                    let tokens = crate::eval::tokenize(&s.query.text);
                    let spans = eval_token_spans(&s.query.text, &tokens);
                    text(s.query.text.clone())
                        .font(theme::style(19.0, 450.0))
                        .color(theme::ink())
                        .spans(spans)
                        .truncate_fade()
                })),
        )
        .child(
            row()
                .key("query-input-layer")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .center_y()
                .child(input),
        );
    if fade_left > 0.0 || fade_right > 0.0 {
        input_slot = input_slot.mask_fade_x(fade_left, fade_right);
    }
    // Overlay the status pill inside the query slot so showing or hiding it never resizes the
    // focused query input.
    if let Some(status) = header_status(s) {
        input_slot = input_slot.child(status.pin(None, Some(2.0), Some(0.0), None));
    }

    let settings_active = s.settings_window_open;
    let settings_btn = row()
        .key("settings-button")
        .role("button")
        .label("Settings and guide (Ctrl+,)")
        .size(32.0, 32.0)
        .radius(9.0)
        .center()
        .fill(if settings_active {
            theme::tab_active_fill()
        } else {
            theme::surface_raised()
        })
        .border(
            1.0,
            if settings_active {
                theme::alpha(theme::prompt_green(), 0.52)
            } else {
                theme::selection_border()
            },
        )
        .hover_fill(if settings_active {
            theme::tab_active_fill()
        } else {
            theme::veil(0.10)
        })
        .preserve_focus_on_press(true)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.toggle_settings(tx))
        .child(crate::ui_icons::icon(
            "settings",
            17.0,
            if settings_active {
                theme::green_soft()
            } else {
                theme::mix(theme::keycap_text(), theme::ink(), 0.45)
            },
        ));

    let leading = if s.scope != Scope::All && s.subview.is_none() {
        view_breadcrumb(s)
    } else if s.subview == Some(SubView::Weather) {
        weather_breadcrumb(s)
    } else if s.subview == Some(SubView::Plugin) && s.plugin_view.is_some() {
        plugin_breadcrumb(s)
    } else {
        brand_mark(s)
    };
    let trailing = if s.subview == Some(SubView::Weather) {
        row()
            .key("weather-header-trailing")
            .gap(8.0)
            .center_y()
            .child(weather_unit_bar(s, s.weather_display_imperial()))
            .child(settings_btn)
    } else {
        settings_btn
    };
    let weather_header = s.subview == Some(SubView::Weather);
    let mut leading_wing = row().key("header-leading-wing").h_full().center_y();
    let mut center_slot = row()
        .key("header-center")
        .h_full()
        .center()
        .clip_x()
        .min_w(0.0);
    let mut trailing_wing = row()
        .key("header-trailing-wing")
        .h_full()
        .justify_end()
        .center_y();
    if weather_header {
        // Equal flexible wings keep the city search centered between the launcher edges. The
        // explicit basis gives the center a real width instead of collapsing between grown wings.
        leading_wing = leading_wing.grow(1.0).shrink_by(0.0);
        center_slot = center_slot.flex_basis(690.0).shrink();
        trailing_wing = trailing_wing.grow(1.0).shrink_by(0.0);
    } else {
        center_slot = center_slot.grow(1.0).shrink();
    }
    row()
        .key("header")
        .motion(Spring::NONE)
        .w_full()
        .h(HEADER_HEIGHT)
        .px(16.0)
        .gap(12.0)
        .center_y()
        .child(leading_wing.child(leading))
        .child(center_slot.child(input_slot))
        .child(trailing_wing.child(trailing))
}

/// Header back pill shown inside a view; returns to the empty dashboard.
fn view_breadcrumb(s: &AppState) -> El {
    let scope = s.scope;
    let keyword = crate::model::view_keyword_for(scope, &s.local.view_keywords);
    row()
        .key("view-breadcrumb")
        .role("button")
        .label(format!("Back to All from {}", scope.label()))
        .h(32.0)
        .px(9.0)
        .gap(6.0)
        .radius(9.0)
        .center_y()
        .fill(theme::surface_raised())
        .border(1.0, theme::selection_border())
        .hover_fill(theme::tab_active_fill())
        .preserve_focus_on_press(true)
        .on_press(move |s: &mut AppState, tx: &mut Tx| s.back_to_all(tx))
        .child(
            text("←")
                .font(theme::style(13.0, 650.0))
                .color(theme::accent_soft()),
        )
        .child(scope_icon(scope, theme::ink()))
        .child(
            text(scope.label())
                .font(theme::style(12.0, 620.0))
                .color(theme::ink())
                .max_w(140.0)
                .truncate(),
        )
        .child(alias_badge(&keyword))
}

/// Header back pill shown inside the weather view.
fn weather_breadcrumb(_s: &AppState) -> El {
    row()
        .key("weather-breadcrumb")
        .role("button")
        .label("Back to search")
        .h(32.0)
        .px(9.0)
        .gap(6.0)
        .radius(9.0)
        .center_y()
        .fill(theme::surface_raised())
        .border(1.0, theme::selection_border())
        .hover_fill(theme::tab_active_fill())
        .preserve_focus_on_press(true)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.close_weather_view(tx))
        .child(
            text("←")
                .font(theme::style(13.0, 650.0))
                .color(theme::accent_soft()),
        )
        .child(crate::ui_icons::icon("weather-cloud", 15.0, theme::ink()))
        .child(
            text("Weather")
                .font(theme::style(12.0, 620.0))
                .color(theme::ink()),
        )
}

/// Header back pill shown inside a plugin view; pops one stack level or returns to All.
fn plugin_breadcrumb(s: &AppState) -> El {
    let Some(plugin) = s.plugin_view.as_ref() else {
        return brand_mark(s);
    };
    let command = s
        .plugins
        .iter()
        .find(|discovered| discovered.manifest.id == plugin.plugin_id)
        .and_then(|discovered| {
            discovered
                .manifest
                .commands
                .iter()
                .find(|command| command.id == plugin.command_id)
        });
    let title = command
        .map(|command| command.title.as_str())
        .unwrap_or(plugin.plugin_name.as_str());
    let label = if plugin.stack.len() > 1 {
        format!("Back in {title}")
    } else {
        format!("Back to All from {title}")
    };
    let icon = if let Some((pixels, monochrome)) =
        s.plugin_icon_for(&plugin.plugin_id, Some(&plugin.command_id))
    {
        let img = el()
            .size(TOOL_ICON_SIZE, TOOL_ICON_SIZE)
            .pixels_fit(pixels, SurfaceFit::Fit);
        if monochrome {
            img.pixels_tint(theme::ink())
        } else {
            img
        }
    } else {
        el().size(TOOL_ICON_SIZE, TOOL_ICON_SIZE)
            .radius(4.0)
            .fill(theme::alpha(theme::accent(), 0.16))
            .border(1.0, theme::alpha(theme::accent(), 0.36))
            .center()
            .child(
                text(theme::monogram(&plugin.plugin_name))
                    .font(theme::style(9.5, 720.0))
                    .color(theme::accent_soft()),
            )
    };
    let keyword = command.and_then(|command| {
        crate::plugins::effective_plugin_keyword(
            &plugin.plugin_id,
            command,
            &s.local.view_keywords,
            &s.local.plugin_keywords,
        )
    });
    let mut pill = row()
        .key("plugin-breadcrumb")
        .role("button")
        .label(label)
        .h(32.0)
        .px(9.0)
        .gap(6.0)
        .radius(9.0)
        .center_y()
        .fill(theme::surface_raised())
        .border(1.0, theme::selection_border())
        .hover_fill(theme::tab_active_fill())
        .preserve_focus_on_press(true)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.pop_plugin_level(tx))
        .child(
            text("←")
                .font(theme::style(13.0, 650.0))
                .color(theme::accent_soft()),
        )
        .child(icon)
        .child(
            text(title.to_owned())
                .font(theme::style(12.0, 620.0))
                .color(theme::ink())
                .max_w(140.0)
                .truncate(),
        );
    if let Some(keyword) = keyword {
        pill = pill.child(alias_badge(&keyword));
    }
    pill
}

fn launcher_status(s: &AppState) -> Option<(&'static str, &'static str, Color)> {
    let show_file_scan = s.files_loading
        && (s.scope == Scope::Files
            || (s.scope == Scope::All && file_index::has_file_prefix(&s.query.text)));
    let trimmed_query = s.query.text.trim();
    let bare_file_hint =
        s.scope == Scope::All && s.settings.file_search && trimmed_query.eq_ignore_ascii_case("f");
    let pending_file_query = s.scope == Scope::All
        && s.settings.file_search
        && file_index::has_file_prefix(&s.query.text)
        && !file_index::has_explicit_file_prefix(&s.query.text);
    let searching_files = s.settings.file_search
        && s.search_status_visible
        && !s.files_loading
        && ((s.scope == Scope::Files && !trimmed_query.is_empty())
            || (s.scope == Scope::All && file_index::has_explicit_file_prefix(&s.query.text)));
    let loading_index_label = if s.file_scan_dirs_scanned > 0 || s.file_scan_files_found > 0 {
        "Indexing files…"
    } else {
        "Loading file index…"
    };
    if bare_file_hint {
        Some((
            "file-search-hint",
            "Press Space to search files",
            theme::muted(),
        ))
    } else if pending_file_query {
        Some((
            "file-search-hint",
            "Keep typing to search files",
            theme::muted(),
        ))
    } else if show_file_scan {
        Some(("index-status", loading_index_label, theme::accent_soft()))
    } else if searching_files {
        Some((
            "file-search-status",
            "Searching files…",
            theme::accent_soft(),
        ))
    } else if s.apps_loading {
        Some(("index-status", "Indexing apps…", theme::iris_soft()))
    } else if s.scope == Scope::Clipboard && s.paused {
        Some(("index-status", "Paused · recording off", theme::amber()))
    } else {
        None
    }
}

fn header_status(s: &AppState) -> Option<El> {
    let (key, label, color) = launcher_status(s)?;
    Some(
        row()
            .key(key)
            .role("status")
            .label(label)
            .h(24.0)
            .px(8.0)
            .gap(6.0)
            .radius(6.0)
            .center_y()
            .shrink_by(0.0)
            .max_w(230.0)
            .fill(theme::alpha(color, 0.10))
            .border(1.0, theme::alpha(color, 0.30))
            .child(el().size(5.0, 5.0).radius(2.5).fill(color))
            .child(
                text(label)
                    .font(theme::style(10.5, 580.0))
                    .color(color)
                    .min_w(0.0)
                    .truncate(),
            ),
    )
}

/// Zero-height mount marker that schedules the debounced search-status wake without perturbing
/// header layout or remounting the query text field.
fn search_status_wake(s: &AppState) -> El {
    el().key(format!(
        "search-status-wake-{}-{}-{}",
        s.search_generation,
        u8::from(s.search_pending),
        u8::from(s.search_status_visible)
    ))
    .w_full()
    .h(0.0)
    .on_mount(|s: &mut AppState, tx: &mut Tx| s.schedule_search_status_wake(tx))
}

fn quicklink_arg_bar(s: &AppState) -> Option<El> {
    let context = s.invocation_context()?;
    let mut bar = row()
        .key("quicklink-args")
        .role("group")
        .label("Arguments")
        .w_full()
        .h(34.0)
        .px(16.0)
        .gap(6.0)
        .center_y()
        .fill(theme::veil(0.018))
        .child(
            row()
                .h(22.0)
                .px(7.0)
                .radius(6.0)
                .center()
                .fill(theme::alpha(theme::green(), 0.10))
                .border(1.0, theme::alpha(theme::green(), 0.28))
                .child(
                    text(context.pattern.keyword.clone())
                        .font(theme::style(10.5, 650.0))
                        .color(theme::green_soft()),
                ),
        );
    for (index, label) in context.pattern.placeholders.iter().enumerate() {
        let value = context.input.values.get(index).cloned().unwrap_or_default();
        let missing = value.is_empty();
        let active = context.active == Some(index);
        let fill = if active {
            theme::alpha(theme::accent(), 0.10)
        } else if missing {
            theme::veil(0.015)
        } else {
            theme::veil(0.04)
        };
        let border = if active {
            theme::alpha(theme::accent(), 0.62)
        } else if missing {
            theme::border_faint()
        } else {
            theme::selection_border()
        };
        let mut pill = row()
            .key(format!("quicklink-arg-{index}"))
            .role("button")
            .label(if missing {
                format!("Argument {label}, empty")
            } else {
                format!("Argument {label}: {value}")
            })
            .h(23.0)
            .px(8.0)
            .gap(6.0)
            .radius(6.0)
            .center_y()
            .grow(1.0)
            .min_w(0.0)
            .fill(fill)
            .border(1.0, border)
            .hover_fill(if active { fill } else { theme::veil(0.07) })
            .preserve_focus_on_press(true)
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                let _ = s.focus_invocation_arg(index, tx);
            })
            .child(
                text(format!("{{{label}}}"))
                    .font(theme::style(9.5, 650.0))
                    .color(if active {
                        theme::accent_soft()
                    } else if missing {
                        theme::faint()
                    } else {
                        theme::green_soft()
                    }),
            );
        if !missing {
            pill = pill.child(
                text(value)
                    .font(theme::style(11.5, 500.0))
                    .color(if active {
                        theme::selected_ink()
                    } else {
                        theme::alpha(theme::ink(), 0.9)
                    })
                    .truncate()
                    .min_w(0.0)
                    .grow(1.0),
            );
        }
        bar = bar.child(pill);
    }
    Some(bar)
}

// ---- Banners & notices -----------------------------------------------------------------------

fn issue_banners(s: &AppState) -> Vec<El> {
    let issues = s.persistent_issues();
    if issues.is_empty() {
        return Vec::new();
    }
    let first = &issues[0];
    let extra = issues.len().saturating_sub(1);
    let message = if extra > 0 {
        format!("{first}  (+{extra} more · Ctrl+, for diagnostics)")
    } else {
        format!("{first}  · Ctrl+, for diagnostics")
    };
    vec![
        row()
            .key("issues")
            .role("alert")
            .label(message.clone())
            .mx(10.0)
            .mt(6.0)
            .px(11.0)
            .py(6.0)
            .gap(8.0)
            .radius(8.0)
            .fill(theme::mix(theme::panel_solid(), theme::amber(), 0.20))
            .border(1.0, theme::alpha(theme::amber(), 0.55))
            .center_y()
            .child(el().size(6.0, 6.0).radius(3.0).fill(theme::amber()))
            .child(
                text(message)
                    .font(theme::style(11.5, 500.0))
                    .color(theme::warning_text())
                    .wrap()
                    .grow(1.0),
            ),
    ]
}

fn plugin_permission_update_banner(s: &AppState) -> Vec<El> {
    if s.subview.is_some()
        || s.plugin_permission_updates.is_empty()
        || s.plugin_permission_banner_dismissed
    {
        return Vec::new();
    }
    let first = &s.plugin_permission_updates[0];
    let first_id = first.plugin_id.clone();
    let count = s.plugin_permission_updates.len();
    let message = if count == 1 {
        format!(
            "{} v{} needs new permissions before updating",
            first.plugin_name, first.new_version
        )
    } else {
        format!("{count} plugin updates need new permissions before updating")
    };
    vec![
        row()
            .key("plugin-permission-update-banner")
            .role("alert")
            .label(message.clone())
            .mx(10.0)
            .mt(6.0)
            .px(11.0)
            .py(6.0)
            .gap(8.0)
            .radius(8.0)
            .fill(theme::mix(theme::panel_solid(), theme::amber(), 0.20))
            .border(1.0, theme::alpha(theme::amber(), 0.55))
            .center_y()
            .child(el().size(6.0, 6.0).radius(3.0).fill(theme::amber()))
            .child(
                text(message)
                    .font(theme::style(11.5, 500.0))
                    .color(theme::warning_text())
                    .wrap()
                    .grow(1.0),
            )
            .child(
                row()
                    .key("plugin-permission-banner-review")
                    .role("button")
                    .label("Review plugin update")
                    .focusable(true)
                    .px(8.0)
                    .py(3.0)
                    .radius(6.0)
                    .fill(theme::alpha(theme::amber(), 0.20))
                    .border(1.0, theme::alpha(theme::amber(), 0.55))
                    .hover_fill(theme::alpha(theme::amber(), 0.30))
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.review_plugin_permission_update(&first_id, tx);
                    })
                    .child(
                        text("Review")
                            .font(theme::style(11.0, 620.0))
                            .color(theme::warning_text()),
                    ),
            )
            .child(
                row()
                    .key("plugin-permission-banner-dismiss")
                    .role("button")
                    .label("Dismiss plugin update notice")
                    .focusable(true)
                    .px(7.0)
                    .py(3.0)
                    .radius(6.0)
                    .hover_fill(theme::veil(0.08))
                    .on_press(|s: &mut AppState, _tx: &mut Tx| {
                        s.dismiss_plugin_permission_banner();
                    })
                    .child(
                        text("Dismiss")
                            .font(theme::style(11.0, 520.0))
                            .color(theme::muted()),
                    ),
            ),
    ]
}

fn notice_strip(notice: Option<&crate::model::Notice>) -> Option<El> {
    let notice = notice?;
    let (fg, bg, border) = match notice.tone {
        NoticeTone::Info => (
            theme::iris_soft(),
            theme::alpha(theme::iris(), 0.13),
            theme::alpha(theme::iris(), 0.28),
        ),
        NoticeTone::Success => (
            theme::mint(),
            theme::alpha(theme::mint(), 0.10),
            theme::alpha(theme::mint(), 0.26),
        ),
        NoticeTone::Error => (
            theme::error_text(),
            theme::alpha(theme::rose(), 0.14),
            theme::alpha(theme::rose(), 0.32),
        ),
    };
    Some(
        row()
            .key("notice")
            .role("status")
            .label(notice.text.clone())
            .mx(10.0)
            .mb(6.0)
            .px(11.0)
            .py(6.0)
            .gap(8.0)
            .radius(8.0)
            .fill(bg)
            .border(1.0, border)
            .center_y()
            .child(el().size(6.0, 6.0).radius(3.0).fill(fg))
            .child(
                text(notice.text.clone())
                    .font(theme::style(11.5, 550.0))
                    .color(fg)
                    .wrap()
                    .grow(1.0),
            ),
    )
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
        .hover_fill(if highlighted {
            theme::alpha(theme::accent(), 0.20)
        } else {
            theme::veil(0.06)
        })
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
        crate::emoji::EmojiDropdown::Category => match s.emoji_tab {
            crate::emoji::EmojiTab::Emoji => {
                for (index, category) in crate::emoji::EmojiCategory::ALL_FILTERS
                    .into_iter()
                    .enumerate()
                {
                    panel = panel.child(emoji_menu_option(
                        format!("emoji-category-{}", category.index()),
                        None,
                        category.label().to_owned(),
                        s.emoji_category == category,
                        index == s.emoji_menu_index,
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
                        s.emoticon_category == category,
                        index == s.emoji_menu_index,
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
                    index == s.emoji_menu_index,
                    index,
                ));
            }
        }
    }
    panel
}

fn emoji_dropdown_overlay(s: &AppState) -> Option<El> {
    if s.modal.is_open() || s.subview.is_some() || s.scope != Scope::Emoji {
        return None;
    }
    let menu = s.emoji_menu?;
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

fn emoji_picker_view(s: &AppState) -> El {
    let mut pane = col()
        .key("emoji-picker")
        .w_full()
        .h_full()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .gap(0.0);
    let count = s.results.len();
    let is_emoticons = s.emoji_tab == crate::emoji::EmojiTab::Emoticons;
    let tone_open = s.emoji_dropdown_open(crate::emoji::EmojiDropdown::Tone);
    let category_open = s.emoji_dropdown_open(crate::emoji::EmojiDropdown::Category);
    let tab_pill = |key: &'static str, label: &'static str, tab: crate::emoji::EmojiTab| {
        let active = s.emoji_tab == tab;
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
        s.emoticon_category.label()
    } else {
        s.emoji_category.label()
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

    if s.results.is_empty() {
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

    let total = s.results.len();
    let pinned = s.emoji_pinned_count();
    let cols = s.emoji_grid_columns();
    let tile_h = if is_emoticons {
        crate::emoji::EMOTICON_TILE_HEIGHT
    } else {
        crate::emoji::GRID_TILE_HEIGHT
    };
    let row_count = crate::emoji::grid_rows(total, pinned, cols).len();
    // Keyed per tab+category so a switch remounts the grid cleanly instead of reusing elements
    // across the 9-column emoji and 3-column emoticon geometries. The switch itself is landed
    // instantly by the tab/category handlers (tx.instant): the two layouts share no geometry,
    // so animating between them only superimposes two unrelated grids.
    let grid_page_key = format!(
        "emoji-grid-{}-{}",
        if is_emoticons { "emoticons" } else { "emoji" },
        if is_emoticons {
            s.emoticon_category.index()
        } else {
            s.emoji_category.index()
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
            let tile_h = if s.emoji_tab == crate::emoji::EmojiTab::Emoticons {
                crate::emoji::EMOTICON_TILE_HEIGHT
            } else {
                crate::emoji::GRID_TILE_HEIGHT
            };
            let rows = crate::emoji::grid_rows(s.results.len(), s.emoji_pinned_count(), cols);
            if rows.get(i).is_some_and(|row| row.header.is_some()) {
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
            if !s.update_list_scroll(pos.offset[1], pos.max[1], pos.viewport[1]) {
                tx.live_only();
            }
        })
        .child(list);
    let mut wrap = col().w_full().grow(1.0).min_w(0.0).min_h(0.0).child(scroll);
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
    let total = s.results.len();
    let pinned = s.emoji_pinned_count();
    let is_emoticons = s.emoji_tab == crate::emoji::EmojiTab::Emoticons;
    let cols = s.emoji_grid_columns();
    let tile_h = if is_emoticons {
        crate::emoji::EMOTICON_TILE_HEIGHT
    } else {
        crate::emoji::GRID_TILE_HEIGHT
    };
    let rows = crate::emoji::grid_rows(total, pinned, cols);
    let Some(layout_row) = rows.get(row_index).copied() else {
        return el().h(tile_h);
    };
    if let Some(header) = layout_row.header {
        let label = match header {
            crate::emoji::EmojiGridHeader::Pinned => "Pinned".to_owned(),
            crate::emoji::EmojiGridHeader::Results => {
                if s.query.text.trim().is_empty() {
                    if is_emoticons {
                        s.emoticon_category.label().to_owned()
                    } else {
                        s.emoji_category.label().to_owned()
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
        let Some(result) = s.results.get(index) else {
            continue;
        };
        let Some((ch, name)) = (match &result.action {
            Action::PasteEmoji { ch, name } => Some((ch.clone(), name.clone())),
            _ => None,
        }) else {
            continue;
        };
        let selected = index == s.selected;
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
            .hover_fill(if selected {
                theme::selection_tint()
            } else {
                theme::veil(0.065)
            })
            .preserve_focus_on_press(true)
            .on_hover(move |s: &mut AppState| s.hover_index(index))
            .on_press(move |s: &mut AppState, tx: &mut Tx| s.activate_index(index, tx));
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

fn emoji_footer(s: &AppState) -> El {
    let selected = s.results.get(s.selected).and_then(|row| match &row.action {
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
    if s.emoji_menu.is_some() {
        footer = footer
            .child(footer_hint("↑↓", "Select"))
            .child(footer_hint("Enter", "Apply"))
            .child(footer_hint("Esc", "Cancel"));
    } else {
        let is_emoticons = s.emoji_tab == crate::emoji::EmojiTab::Emoticons;
        let pin_label = if s.results.get(s.selected).is_some_and(|row| row.pinned) {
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
            .child(footer_hint("Ctrl+Shift+P", pin_label))
            .child(footer_hint("Ctrl+Shift+V", "Paste"))
            .child(footer_hint("Ctrl+T", "Category"));
        if !is_emoticons {
            footer = footer.child(footer_hint("Ctrl+Y", "Tone"));
        }
        footer = footer.child(footer_hint("Esc", esc_label(s)));
    }
    footer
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

// ---- Action Drawer ---------------------------------------------------------------------------

/// WGSL source for the rotating border glow on the footer Actions pill.
const ACTION_GLOW_SHADER: &str = include_str!("action_glow.wgsl");

/// Cached content-hashed [`ShaderSpec`] for the footer Actions pill glow shader.
pub fn action_glow_shader_spec() -> ShaderSpec {
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    SPEC.get_or_init(|| ShaderSpec::new(ACTION_GLOW_SHADER))
        .clone()
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ActionGlowEnv {
    pub(crate) ready: bool,
    pub(crate) failed: bool,
    pub(crate) software_cpu: bool,
}

fn action_glow_env(cx: &Cx<AppState>) -> ActionGlowEnv {
    let glow_status = cx.shader_status(&action_glow_shader_spec());
    let render_tier = cx.render_tier();
    ActionGlowEnv {
        ready: glow_status.is_ready(),
        failed: glow_status == ShaderStatus::Failed,
        software_cpu: render_tier == Some(RenderTier::SoftwareCpu),
    }
}

pub(crate) fn action_glow_layer_with_key(
    glow: ActionGlowEnv,
    key: &'static str,
    radius: f32,
) -> Option<El> {
    if reduced_motion() || glow.software_cpu || glow.failed {
        return None;
    }
    let accent = theme::accent();
    let glow_color = theme::actions_glow_color();
    let is_light = if theme::theme_is_light() { 1.0 } else { 0.0 };
    let shader = ElementShader::new(action_glow_shader_spec())
        .clock(!rune::is_headless() && glow.ready)
        .hide_while_compiling()
        .uniform_f32(accent.r)
        .uniform_f32(accent.g)
        .uniform_f32(accent.b)
        .uniform_f32(is_light)
        .uniform_f32(glow_color.r)
        .uniform_f32(glow_color.g)
        .uniform_f32(glow_color.b);
    Some(
        el().key(key)
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .radius(radius)
            .clip_rounded(radius)
            .fill(Color::TRANSPARENT)
            .shader(shader),
    )
}

fn action_glow_layer(glow: ActionGlowEnv) -> Option<El> {
    action_glow_layer_with_key(glow, "footer-actions-glow", 6.5)
}

fn row_action_cue(trigger: &'static str) -> El {
    let light = theme::theme_is_light();
    let fg = if light {
        theme::ink()
    } else {
        theme::selected_ink()
    };
    row()
        .key("row-action-cue")
        .role("button")
        .label(format!("Actions ({trigger})"))
        .h(18.0)
        .px(5.0)
        .radius(5.0)
        .center()
        .shrink_by(0.0)
        .fill(theme::alpha(
            theme::accent(),
            if light { 0.20 } else { 0.15 },
        ))
        .border(
            1.0,
            theme::alpha(theme::accent(), if light { 0.62 } else { 0.48 }),
        )
        .hover_fill(theme::alpha(
            theme::accent(),
            if light { 0.32 } else { 0.25 },
        ))
        .shadow(
            0.0,
            4.0,
            theme::alpha(theme::accent(), if light { 0.20 } else { 0.18 }),
        )
        .preserve_focus_on_press(true)
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            let _ = s.open_panel(tx);
        })
        .child(text(trigger).font(theme::style(9.5, 680.0)).color(fg))
}

fn footer_actions_button(s: &AppState, trigger: &'static str, glow: ActionGlowEnv) -> El {
    footer_actions_button_with_handler(
        trigger,
        s.panel_actions.len(),
        glow,
        |s: &mut AppState, tx: &mut Tx| {
            if s.panel_open {
                s.close_panel(tx);
            } else {
                let _ = s.open_panel(tx);
            }
        },
    )
}

fn plugin_footer_actions_button(action_count: usize, glow: ActionGlowEnv) -> El {
    footer_actions_button_with_handler(
        "Ctrl+K",
        action_count,
        glow,
        |s: &mut AppState, tx: &mut Tx| s.toggle_plugin_action_panel(tx),
    )
}

fn footer_actions_button_with_handler(
    trigger: &'static str,
    action_count: usize,
    glow: ActionGlowEnv,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let light = theme::theme_is_light();
    // Translucent accent fill on every theme. Light themes keep the same see-through style but
    // carry prominence through a thicker, brighter static border plus the boosted animated ring
    // in action_glow.wgsl, instead of a solid fill that washed out the panel.
    let label_fg = if light {
        theme::ink()
    } else {
        theme::selected_ink()
    };
    let count_fg = theme::actions_button_count_fg();
    let glow_layer = action_glow_layer(glow);
    let shader_active = glow_layer.is_some() && (rune::is_headless() || glow.ready);
    let border_w = if light {
        2.0
    } else if shader_active {
        1.0
    } else {
        1.25
    };
    let border_alpha = if light {
        if shader_active {
            theme::LIGHT_ACTIONS_BORDER_ALPHA
        } else {
            theme::LIGHT_ACTIONS_BORDER_ALPHA_FALLBACK
        }
    } else if shader_active {
        0.36
    } else {
        0.68
    };
    let fill_alpha = if light { 0.20 } else { 0.16 };
    let hover_alpha = if light { 0.32 } else { 0.26 };
    let mut btn = row()
        .key("footer-actions-button")
        .role("button")
        .label(format!("Actions ({trigger})"))
        .h(24.0)
        .px(9.0)
        .gap(5.5)
        .radius(6.5)
        .center_y()
        .shrink_by(0.0)
        .fill(theme::alpha(theme::accent(), fill_alpha))
        .border(border_w, theme::alpha(theme::accent(), border_alpha))
        .hover_fill(theme::alpha(theme::accent(), hover_alpha))
        .shadow(0.0, 8.0, theme::alpha(theme::accent(), 0.22))
        .preserve_focus_on_press(true)
        .on_press(on_press)
        .children(glow_layer)
        .child(
            text("Actions")
                .font(theme::style(10.5, 680.0))
                .color(label_fg),
        );
    if action_count > 0 {
        btn = btn.child(
            text(format!("· {action_count}"))
                .font(theme::style(10.0, 600.0))
                .color(count_fg),
        );
    }
    btn.child(
        row()
            .h(16.0)
            .px(5.0)
            .radius(4.0)
            .center()
            .fill(theme::alpha(
                theme::accent(),
                if light { 0.20 } else { 0.26 },
            ))
            .border(1.0, theme::alpha(theme::accent(), 0.56))
            .child(text(trigger).font(theme::style(9.5, 700.0)).color(label_fg)),
    )
}

fn action_drawer_overlay(s: &AppState) -> El {
    row()
        .key("action-panel-overlay")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .child(
            el().key("action-panel-scrim")
                .grow(1.0)
                .h_full()
                .fill(theme::scrim())
                .preserve_focus_on_press(true)
                .on_press(|s: &mut AppState, tx: &mut Tx| s.close_panel(tx)),
        )
        .child(el().w(1.0).h_full().fill(theme::border_soft()))
        .child(action_panel(s))
}

fn action_panel(s: &AppState) -> El {
    let selected_title = s
        .selected_row()
        .map(|r| r.title.clone())
        .unwrap_or_default();
    let mut filter = text_input(&s.panel_filter, theme::style(11.5, 460.0))
        .key("panel-filter")
        .label("Filter actions")
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(theme::ink())
        .placeholder("Filter actions...", theme::faint())
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(|s: &mut AppState| &mut s.panel_filter)
        .on_input_change(|s: &mut AppState, tx: &mut Tx| s.on_panel_filter_changed(tx))
        .on_input_key(on_panel_filter_key);
    if s.panel_selected < s.panel_actions.len() {
        filter = filter.active_descendant(format!("panel-{}", s.panel_selected));
    }
    let filter_control = row()
        .w_full()
        .h(28.0)
        .px(8.0)
        .radius(7.0)
        .center_y()
        .fill(theme::veil(0.035))
        .border(1.0, theme::border_soft())
        .child(filter);

    let header = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(
            text("$")
                .font(theme::style(10.0, 700.0))
                .color(theme::prompt_green()),
        )
        .child(
            text("ACTIONS")
                .font(theme::style(9.5, 700.0))
                .color(theme::faint()),
        )
        .child(el().grow(1.0))
        .child(
            row()
                .key("panel-close")
                .role("button")
                .label("Close actions")
                .h(18.0)
                .px(5.0)
                .radius(4.0)
                .center()
                .fill(theme::surface_raised())
                .border(1.0, theme::selection_border())
                .hover_fill(theme::veil(0.08))
                .preserve_focus_on_press(true)
                .on_press(|s: &mut AppState, tx: &mut Tx| s.close_panel(tx))
                .child(
                    text("← / Esc")
                        .font(theme::style(9.0, 650.0))
                        .color(theme::keycap_text()),
                ),
        );

    let mut actions = col()
        .key("panel-actions")
        .role("listbox")
        .label("Actions")
        .w_full()
        .pb(SCROLL_END_PAD)
        .gap(4.0);
    if s.panel_actions.is_empty() {
        actions = actions.child(
            col().w_full().py(16.0).center().child(
                text("No matching actions")
                    .font(theme::style(11.0, 480.0))
                    .color(theme::faint()),
            ),
        );
    }
    for (index, action) in s.panel_actions.iter().copied().enumerate() {
        let selected = index == s.panel_selected;
        let destructive = action.destructive();
        let accent = if destructive {
            theme::rose()
        } else {
            theme::accent()
        };
        let label = s.panel_label(action);
        let fill = if selected {
            if destructive {
                theme::alpha(theme::rose(), 0.14)
            } else {
                theme::selection_tint()
            }
        } else {
            Color::TRANSPARENT
        };
        let fg = if selected {
            theme::selected_ink()
        } else {
            theme::alpha(theme::ink(), 0.88)
        };
        let mut item = row()
            .key(format!("panel-{index}"))
            .role("option")
            .label(label.clone())
            .a11y_selected(selected)
            .w_full()
            .h(31.0)
            .px(9.0)
            .gap(8.0)
            .radius(7.0)
            .center_y()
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
            .hover_fill(if selected { fill } else { theme::veil(0.055) })
            .motion(spring_or_none(theme::ROW_MOTION))
            .preserve_focus_on_press(true)
            .on_hover(move |s: &mut AppState| s.hover_panel(index))
            .on_press(move |s: &mut AppState, tx: &mut Tx| s.activate_panel_index(index, tx))
            .child(el().w(2.0).h(14.0).radius(1.0).fill(if selected {
                accent
            } else {
                Color::TRANSPARENT
            }))
            .child(
                text(label)
                    .font(theme::style(12.0, 520.0))
                    .color(fg)
                    .truncate()
                    .min_w(0.0)
                    .grow(1.0),
            );
        if let Some(shortcut) = action.shortcut_label() {
            item = item.child(
                row()
                    .h(16.0)
                    .px(4.0)
                    .radius(4.0)
                    .center()
                    .fill(if selected {
                        theme::surface_raised()
                    } else {
                        Color::TRANSPARENT
                    })
                    .border(
                        1.0,
                        if selected {
                            theme::selection_border()
                        } else {
                            theme::border_faint()
                        },
                    )
                    .child(
                        text(shortcut)
                            .font(theme::style(9.0, 620.0))
                            .color(if selected {
                                theme::keycap_text()
                            } else {
                                theme::muted()
                            }),
                    ),
            );
        }
        actions = actions.child(item);
    }

    let scroll = col()
        .key("panel-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .scroll_margin(SCROLL_END_PAD)
        .on_scroll_offset_state(|s: &mut AppState, pos: ScrollPos, tx: &mut Tx| {
            if !s.update_panel_scroll(pos.offset[1], pos.max[1]) {
                tx.live_only();
            }
        })
        .child(actions);

    col()
        .key("action-panel")
        .w(PANEL_WIDTH)
        .h_full()
        .padding(12.0)
        .gap(6.0)
        .transition(enter_anim(16.0, 0.0))
        .fill(Color {
            a: 1.0,
            ..theme::dialog_fill()
        })
        .child(header)
        .child(
            text(selected_title)
                .font(theme::style(13.0, 620.0))
                .color(theme::ink())
                .truncate(),
        )
        .child(filter_control)
        .child(el().h(2.0))
        .child(scroll_fade_wrap(
            "panel-fade-wrap",
            scroll,
            s.panel_fades,
            0.06,
            0.08,
        ))
}

// ---- Sub-views -------------------------------------------------------------------------------

fn subview_body(s: &AppState, subview: SubView, gpu_spinner: bool) -> El {
    match subview {
        SubView::HiddenPinned => hidden_pinned_view(s),
        SubView::EvalHistory => eval_history_view(s),
        SubView::ScriptOutput => script_output_view(s),
        SubView::ScreenOcr => screen_ocr_view(s),
        SubView::ColorPalette => color_palette_view(s),
        SubView::Weather => weather_view(s),
        SubView::Plugin => crate::plugin_view::plugin_view(s, gpu_spinner),
    }
}

// ---- Weather view ----------------------------------------------------------------------------

fn weather_unit_button(
    s: &AppState,
    key: &'static str,
    label: &'static str,
    target: weather::WeatherUnit,
    active: bool,
) -> El {
    let _ = s;
    row()
        .key(key)
        .role("button")
        .label(format!("Use {label}"))
        .h(24.0)
        .px(9.0)
        .radius(6.0)
        .center()
        .fill(if active {
            theme::alpha(theme::accent(), 0.20)
        } else {
            Color::TRANSPARENT
        })
        .border(
            1.0,
            if active {
                theme::alpha(theme::accent(), 0.48)
            } else {
                Color::TRANSPARENT
            },
        )
        .hover_fill(if active {
            theme::alpha(theme::accent(), 0.24)
        } else {
            theme::veil(0.07)
        })
        .preserve_focus_on_press(true)
        .on_press(move |s: &mut AppState, tx: &mut Tx| s.set_weather_unit(target, tx))
        .child(
            text(label)
                .font(theme::style(10.5, 650.0))
                .color(if active {
                    theme::accent_soft()
                } else {
                    theme::muted()
                }),
        )
}

fn weather_unit_bar(s: &AppState, imperial: bool) -> El {
    row().key("weather-unit-bar").center_y().child(
        row()
            .key("weather-unit-toggle")
            .h(28.0)
            .padding(2.0)
            .gap(2.0)
            .radius(8.0)
            .fill(theme::inset_tint())
            .border(1.0, theme::border_faint())
            .child(weather_unit_button(
                s,
                "weather-unit-f",
                "°F",
                weather::WeatherUnit::Fahrenheit,
                imperial,
            ))
            .child(weather_unit_button(
                s,
                "weather-unit-c",
                "°C",
                weather::WeatherUnit::Celsius,
                !imperial,
            )),
    )
}

fn weather_retry_button(s: &AppState) -> El {
    let _ = s;
    row()
        .key("weather-retry")
        .role("button")
        .label("Retry weather request")
        .h(24.0)
        .px(9.0)
        .radius(6.0)
        .center()
        .fill(theme::alpha(theme::accent(), 0.14))
        .border(1.0, theme::alpha(theme::accent(), 0.34))
        .hover_fill(theme::alpha(theme::accent(), 0.22))
        .preserve_focus_on_press(true)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.retry_selected_weather(tx))
        .child(
            text("Retry")
                .font(theme::style(10.0, 650.0))
                .color(theme::accent_soft()),
        )
}

fn weather_error_banner(s: &AppState, err: &str, has_snapshot: bool) -> El {
    let message = if has_snapshot {
        format!("Couldn't refresh: {err}")
    } else {
        err.to_owned()
    };
    row()
        .key("weather-error-banner")
        .w_full()
        .gap(8.0)
        .padding(8.0)
        .radius(8.0)
        .center_y()
        .fill(theme::alpha(theme::rose(), 0.10))
        .border(1.0, theme::alpha(theme::rose(), 0.30))
        .child(
            text(message)
                .font(theme::style(10.5, 500.0))
                .color(theme::rose())
                .grow(1.0)
                .min_w(0.0)
                .wrap(),
        )
        .child(weather_retry_button(s))
}

fn weather_metric(label: &'static str, value: String) -> El {
    row()
        .w_full()
        .min_h(18.0)
        .gap(8.0)
        .center_y()
        .child(
            text(label)
                .font(theme::style(10.5, 500.0))
                .color(theme::muted())
                .grow(1.0)
                .min_w(0.0),
        )
        .child(
            text(value)
                .font(theme::style(10.5, 640.0))
                .color(theme::ink())
                .truncate(),
        )
}

fn weather_hero(s: &AppState, snapshot: &weather::WeatherSnapshot, imperial: bool) -> El {
    let current = &snapshot.current;
    let unit = weather::temp_unit_label(imperial);
    let wind_unit = weather::wind_unit_label(imperial);
    let condition = weather::wmo_label(current.code);
    let high = snapshot
        .daily
        .first()
        .map_or(current.temp_c, |day| day.high_c);
    let low = snapshot
        .daily
        .first()
        .map_or(current.temp_c, |day| day.low_c);
    let high_txt = weather::display_temp_rounded(high, imperial);
    let low_txt = weather::display_temp_rounded(low, imperial);
    let feels = weather::display_temp_rounded(current.feels_like_c, imperial);
    let wind = weather::display_wind(current.wind_kmh, imperial).round() as i64;
    row()
        .key("weather-hero")
        .w_full()
        .min_h(92.0)
        .gap(18.0)
        .center_y()
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(16.0)
                .center_y()
                .child(weather_temperature_el(s, snapshot, imperial))
                .child(
                    col()
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            row()
                                .gap(5.0)
                                .center_y()
                                .child(
                                    text(snapshot.place.name.clone())
                                        .font(theme::style(17.0, 650.0))
                                        .color(theme::ink())
                                        .truncate(),
                                )
                                .child(crate::ui_icons::icon("chevron-down", 12.0, theme::muted())),
                        )
                        .child(
                            text(condition)
                                .font(theme::style(11.5, 500.0))
                                .color(theme::muted()),
                        )
                        .child(
                            text(format!("H {high_txt}°  L {low_txt}°"))
                                .font(theme::style(10.5, 540.0))
                                .color(theme::faint()),
                        ),
                ),
        )
        .child(
            col()
                .key("weather-metrics")
                .w(190.0)
                .gap(4.0)
                .child(weather_metric("Feels like", format!("{feels}{unit}")))
                .child(weather_metric(
                    "Humidity",
                    format!("{}%", current.humidity_pct),
                ))
                .child(weather_metric(
                    "Wind",
                    format!(
                        "{wind} {wind_unit} {}",
                        weather::compass(current.wind_dir_deg)
                    ),
                )),
        )
}

fn weather_temp_digit(value: i64, place: usize) -> Option<u8> {
    let digits = value.abs().to_string();
    let len = digits.len();
    if place >= len {
        return None;
    }
    digits
        .as_bytes()
        .get(len - 1 - place)
        .map(|byte| byte - b'0')
}

fn weather_temperature_el(s: &AppState, snapshot: &weather::WeatherSnapshot, imperial: bool) -> El {
    const LINE_H: f32 = 68.0;
    const FONT_SIZE: f32 = 62.0;
    const DIGIT_W: f32 = 35.0;
    let current_val = weather::display_temp_rounded(snapshot.current.temp_c, imperial);
    let previous = if reduced_motion() {
        None
    } else {
        s.weather_hero_prev
    };
    let old_val = previous.unwrap_or(current_val);
    let animate = previous.is_some_and(|old| old != current_val);
    let new_places = current_val.abs().to_string().len().max(1);
    let font = theme::style(FONT_SIZE, 480.0).lh(LINE_H);
    let token = s.weather_hero_token;
    let up = current_val > old_val;
    let mut digits = row().key("weather-temperature-digits").gap(0.0).center_y();
    if current_val < 0 {
        digits = digits.child(
            text("-")
                .key("weather-temperature-sign")
                .font(font)
                .color(theme::ink())
                .w(22.0)
                .h(LINE_H),
        );
    }
    for place in (0..new_places).rev() {
        let Some(new_digit) = weather_temp_digit(current_val, place) else {
            continue;
        };
        let old_digit = if animate {
            weather_temp_digit(old_val, place)
        } else {
            Some(new_digit)
        };
        let slot_key = format!("weather-temp-slot-{place}");
        let slot = el().key(slot_key).w(DIGIT_W).h(LINE_H).clip_soft(0.0);
        match old_digit {
            Some(old) if old == new_digit => {
                digits = digits.child(
                    slot.child(
                        text(new_digit.to_string())
                            .key(format!("weather-temp-static-{place}-{new_digit}"))
                            .font(font)
                            .color(theme::ink())
                            .w(DIGIT_W)
                            .h(LINE_H)
                            .align(Align::Center),
                    ),
                );
            }
            None => {
                digits = digits.child(
                    slot.child(
                        text(new_digit.to_string())
                            .key(format!("weather-temp-enter-{token}-{place}"))
                            .font(font)
                            .color(theme::ink())
                            .w(DIGIT_W)
                            .h(LINE_H)
                            .align(Align::Center)
                            .transition(enter_anim(0.0, if up { 12.0 } else { -12.0 })),
                    ),
                );
            }
            Some(old) => {
                let steps = if up {
                    ((new_digit as i16 - old as i16).rem_euclid(10)) as usize
                } else {
                    ((old as i16 - new_digit as i16).rem_euclid(10)) as usize
                };
                let mut strip = el()
                    .key(format!("weather-temp-roll-{token}-{place}"))
                    .absolute(0.0, 0.0)
                    .w(DIGIT_W)
                    .h(LINE_H);
                for step in 0..=steps {
                    let face = if up {
                        ((new_digit as i16 - step as i16).rem_euclid(10)) as u8
                    } else {
                        ((new_digit as i16 + step as i16).rem_euclid(10)) as u8
                    };
                    let y = if up {
                        -(step as f32) * LINE_H
                    } else {
                        (step as f32) * LINE_H
                    };
                    strip = strip.child(
                        text(face.to_string())
                            .key(format!("weather-temp-face-{token}-{place}-{step}"))
                            .font(font)
                            .color(theme::ink())
                            .absolute(0.0, y)
                            .w(DIGIT_W)
                            .h(LINE_H)
                            .align(Align::Center),
                    );
                }
                let start = if up {
                    steps as f32 * LINE_H
                } else {
                    -(steps as f32 * LINE_H)
                };
                let roll = Spring::new(0.32, 0.0);
                let strip = strip.transition(
                    Transition::asymmetric(Transition::offset(0.0, start), Transition::identity())
                        .springs(SpringPair::new(roll, roll)),
                );
                digits = digits.child(slot.child(strip));
            }
        }
    }
    row()
        .key("weather-temperature")
        .role("text")
        .label(format!(
            "{}{}",
            current_val,
            weather::temp_unit_label(imperial)
        ))
        .h(LINE_H + 6.0)
        .center_y()
        .gap(1.0)
        .child(digits)
        .child(
            text("°")
                .key("weather-temperature-degree")
                .font(theme::style(34.0, 540.0))
                .color(theme::ink())
                .offset(0.0, -18.0),
        )
}

fn weather_hourly(snapshot: &weather::WeatherSnapshot, imperial: bool) -> El {
    let mut row_el = row().key("weather-hourly").w_full().gap(6.0).center_y();
    for index in 0..weather::HOURLY_COLUMNS {
        let Some(hour) = snapshot.hourly.get(index) else {
            row_el = row_el.child(el().grow(1.0).min_w(0.0).h(84.0));
            continue;
        };
        let selected = index == 0;
        let label = if selected {
            "Now".to_owned()
        } else {
            weather::hour_label(&hour.time)
        };
        let temp = weather::display_temp_rounded(hour.temp_c, imperial);
        row_el = row_el.child(
            col()
                .key(format!("weather-hour-{index}"))
                .grow(1.0)
                .min_w(0.0)
                .h(84.0)
                .radius(10.0)
                .center()
                .gap(5.0)
                .fill(if selected {
                    theme::surface_selected()
                } else {
                    Color::TRANSPARENT
                })
                .border(
                    1.0,
                    if selected {
                        theme::alpha(theme::accent(), 0.30)
                    } else {
                        Color::TRANSPARENT
                    },
                )
                .child(
                    text(label)
                        .font(theme::style(10.0, 640.0))
                        .color(if selected {
                            theme::ink()
                        } else {
                            theme::muted()
                        }),
                )
                .child(crate::ui_icons::icon(
                    weather::wmo_icon(hour.code, hour.is_day),
                    18.0,
                    weather_icon_color(hour.code, selected),
                ))
                .child(
                    text(format!("{temp}°"))
                        .font(theme::style(12.0, 650.0))
                        .color(theme::ink()),
                ),
        );
    }
    row_el
}

fn weather_daily(snapshot: &weather::WeatherSnapshot, imperial: bool) -> El {
    let days: Vec<&weather::DailyWeather> =
        snapshot.daily.iter().take(weather::DAILY_DAYS).collect();
    if days.is_empty() {
        return el().key("weather-daily-empty").h(0.0);
    }
    let week_min = days
        .iter()
        .map(|day| weather::display_temp(day.low_c, imperial))
        .fold(f64::INFINITY, f64::min);
    let week_max = days
        .iter()
        .map(|day| weather::display_temp(day.high_c, imperial))
        .fold(f64::NEG_INFINITY, f64::max);
    let span = (week_max - week_min).max(0.1);
    let mut list = col().key("weather-daily").w_full().gap(1.0);
    for (index, day) in days.iter().enumerate() {
        let low = weather::display_temp(day.low_c, imperial);
        let high = weather::display_temp(day.high_c, imperial);
        let low_frac = ((low - week_min) / span).clamp(0.0, 1.0) as f32;
        let high_frac = ((high - week_min) / span).clamp(0.0, 1.0) as f32;
        let width = (high_frac - low_frac).clamp(0.035, (1.0 - low_frac).max(0.035));
        let remaining = (1.0 - low_frac - width).max(0.0001);
        let track = row()
            .key(format!("weather-day-range-{index}"))
            .grow(1.0)
            .min_w(96.0)
            .h(6.0)
            .radius(3.0)
            .clip_rounded(3.0)
            .fill(theme::veil(0.10))
            .child(el().grow(low_frac.max(0.0001)).h(6.0))
            .child(
                el().grow(width.max(0.0001))
                    .h(6.0)
                    .fill(theme::accent_soft()),
            )
            .child(el().grow(remaining).h(6.0));
        let precip = day
            .precip_prob
            .map(|value| format!("{value}%"))
            .unwrap_or_else(|| "-".to_owned());
        let low_txt = format!("{:.0}°", low.round());
        let high_txt = format!("{:.0}°", high.round());
        list = list.child(
            row()
                .key(format!("weather-day-{index}"))
                .w_full()
                .min_h(27.0)
                .gap(8.0)
                .center_y()
                .child(
                    text(weather::day_label(&day.date, index))
                        .font(theme::style(11.5, if index == 0 { 650.0 } else { 520.0 }))
                        .color(if index == 0 {
                            theme::ink()
                        } else {
                            theme::muted()
                        })
                        .w(52.0),
                )
                .child(crate::ui_icons::icon(
                    weather::wmo_icon(day.code, true),
                    16.0,
                    weather_icon_color(day.code, false),
                ))
                .child(
                    text(weather::wmo_label(day.code))
                        .font(theme::style(11.0, 500.0))
                        .color(theme::ink())
                        .grow(0.18)
                        .min_w(72.0)
                        .truncate_fade(),
                )
                .child(
                    text(precip)
                        .font(theme::style(10.5, 600.0))
                        .color(theme::muted())
                        .w(42.0)
                        .align(Align::End),
                )
                .child(
                    text(low_txt)
                        .font(theme::style(11.0, 560.0))
                        .color(theme::muted())
                        .w(36.0)
                        .align(Align::End),
                )
                .child(track)
                .child(
                    text(high_txt)
                        .font(theme::style(11.0, 620.0))
                        .color(theme::ink())
                        .w(36.0)
                        .align(Align::End),
                ),
        );
    }
    list
}

fn weather_detail_card(key: &'static str, label: &'static str, value: String) -> El {
    col()
        .key(format!("weather-detail-{key}"))
        .grow(1.0)
        .min_w(0.0)
        .h(42.0)
        .px(10.0)
        .py(5.0)
        .radius(8.0)
        .fill(theme::inset_tint())
        .border(1.0, theme::border_faint())
        .gap(1.0)
        .child(
            text(label)
                .font(theme::style(9.5, 500.0))
                .color(theme::muted())
                .truncate(),
        )
        .child(
            text(value)
                .font(theme::style(12.0, 650.0))
                .color(theme::ink())
                .truncate(),
        )
}

fn weather_details(snapshot: &weather::WeatherSnapshot, imperial: bool) -> El {
    let current = &snapshot.current;
    let today = snapshot.daily.first();
    let pressure = current
        .pressure_hpa
        .map(|value| format!("{value:.0} hPa"))
        .unwrap_or_else(|| "-".to_owned());
    let cloud = current
        .cloud_cover_pct
        .map(|value| format!("{value}%"))
        .unwrap_or_else(|| "-".to_owned());
    let wind_unit = weather::wind_unit_label(imperial);
    let gusts = current
        .wind_gusts_kmh
        .map(|value| {
            format!(
                "{} {wind_unit}",
                weather::display_wind(value, imperial).round() as i64
            )
        })
        .unwrap_or_else(|| "-".to_owned());
    let uv = today
        .and_then(|day| day.uv_index_max)
        .map(|value| format!("{value:.1}"))
        .unwrap_or_else(|| "-".to_owned());
    let sunrise = today
        .and_then(|day| day.sunrise.as_deref())
        .and_then(weather::local_time_label)
        .unwrap_or_else(|| "-".to_owned());
    let sunset = today
        .and_then(|day| day.sunset.as_deref())
        .and_then(weather::local_time_label)
        .unwrap_or_else(|| "-".to_owned());

    col()
        .key("weather-details")
        .w_full()
        .gap(8.0)
        .child(
            row()
                .key("weather-details-row-1")
                .w_full()
                .gap(8.0)
                .child(weather_detail_card("pressure", "Pressure", pressure))
                .child(weather_detail_card("cloud", "Cloud cover", cloud))
                .child(weather_detail_card("gusts", "Wind gusts", gusts)),
        )
        .child(
            row()
                .key("weather-details-row-2")
                .w_full()
                .gap(8.0)
                .child(weather_detail_card("uv", "UV index max", uv))
                .child(weather_detail_card("sunrise", "Sunrise", sunrise))
                .child(weather_detail_card("sunset", "Sunset", sunset)),
        )
}

fn weather_search_overlay(s: &AppState) -> El {
    let result_rows = s.weather_search_results.len().min(6);
    let pending_rows = usize::from(s.weather_search_pending && result_rows > 0);
    let panel_height = if result_rows == 0 {
        52.0
    } else {
        12.0 + result_rows as f32 * 37.0 + pending_rows as f32 * 25.0
    };
    let mut panel = col()
        .key("weather-search-panel")
        .h(panel_height)
        .padding(6.0)
        .gap(1.0)
        .radius(12.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft());
    if s.weather_search_results.is_empty() {
        let (message, color) = if s.weather_search_pending {
            ("Searching cities…", theme::muted())
        } else if let Some(err) = &s.weather_search_error {
            (err.as_str(), theme::rose())
        } else {
            ("No cities found", theme::muted())
        };
        panel = panel.child(
            row()
                .key("weather-search-status")
                .w_full()
                .h(40.0)
                .px(10.0)
                .center_y()
                .child(
                    text(message.to_owned())
                        .font(theme::style(11.0, 520.0))
                        .color(color),
                ),
        );
    } else {
        let selected_index = s
            .weather_search_selected
            .min(s.weather_search_results.len().saturating_sub(1));
        for (index, place) in s.weather_search_results.iter().take(6).enumerate() {
            let selected = index == selected_index;
            let subtitle = place.search_subtitle();
            let place_on_press = place.clone();
            panel = panel.child(
                row()
                    .key(format!("weather-place-{index}-{}", place.key()))
                    .role("option")
                    .label(format!("{} {}", place.name, subtitle))
                    .a11y_selected(selected)
                    .w_full()
                    .h(36.0)
                    .px(10.0)
                    .gap(8.0)
                    .radius(8.0)
                    .center_y()
                    .fill(if selected {
                        theme::alpha(theme::accent(), 0.16)
                    } else {
                        Color::TRANSPARENT
                    })
                    .border(
                        1.0,
                        if selected {
                            theme::alpha(theme::accent(), 0.34)
                        } else {
                            Color::TRANSPARENT
                        },
                    )
                    .hover_fill(if selected {
                        theme::alpha(theme::accent(), 0.20)
                    } else {
                        theme::veil(0.06)
                    })
                    .preserve_focus_on_press(true)
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.select_weather_place(place_on_press.clone(), tx);
                    })
                    .child(crate::ui_icons::icon(
                        "map-pin",
                        14.0,
                        if selected {
                            theme::accent_soft()
                        } else {
                            theme::muted()
                        },
                    ))
                    .child(
                        text(place.name.clone())
                            .font(theme::style(11.5, 640.0))
                            .color(if selected {
                                theme::selected_ink()
                            } else {
                                theme::ink()
                            }),
                    )
                    .child(el().grow(1.0))
                    .child(
                        text(subtitle)
                            .font(theme::style(10.5, 500.0))
                            .color(if selected {
                                theme::selected_muted()
                            } else {
                                theme::muted()
                            })
                            .truncate(),
                    ),
            );
        }
        if s.weather_search_pending {
            panel = panel.child(
                row()
                    .key("weather-search-more")
                    .w_full()
                    .h(24.0)
                    .px(10.0)
                    .center_y()
                    .child(
                        text("Searching more cities…")
                            .font(theme::style(9.5, 500.0))
                            .color(theme::faint()),
                    ),
            );
        }
    }
    panel
}

fn weather_placeholder(s: &AppState, message: &'static str) -> El {
    col()
        .key("weather-placeholder")
        .w_full()
        .h(240.0)
        .center()
        .gap(10.0)
        .child(crate::ui_icons::icon("weather-cloud", 34.0, theme::faint()))
        .child(
            text(message)
                .font(theme::style(12.0, 560.0))
                .color(theme::muted()),
        )
        .child(weather_retry_button(s))
}

fn weather_attribution(loading: bool) -> El {
    let mut row_el = row()
        .key("weather-attribution")
        .gap(6.0)
        .center_y()
        .child(crate::ui_icons::icon("weather-cloud", 13.0, theme::faint()))
        .child(
            text("Weather")
                .font(theme::style(9.5, 600.0))
                .color(theme::faint()),
        );
    if loading {
        row_el = row_el.child(
            text("Updating…")
                .font(theme::style(9.5, 560.0))
                .color(theme::accent_soft()),
        );
    }
    row_el
}

fn weather_data_attribution() -> El {
    text("Data by Open-Meteo")
        .key("weather-data-attribution")
        .font(theme::style(9.0, 500.0))
        .color(theme::faint())
}

fn weather_view(s: &AppState) -> El {
    let snapshot = s.displayed_weather_snapshot();
    let imperial = s.weather_display_imperial();
    let loading = s
        .weather_inflight
        .contains(&s.weather_inflight_key_selected());
    let mut content = col().key("weather-content").w_full().gap(12.0);
    if let Some(error) = s.weather_error.as_deref() {
        content = content.child(weather_error_banner(s, error, snapshot.is_some()));
    }
    match snapshot.as_ref() {
        Some(snapshot) => {
            content = content
                .child(weather_hero(s, snapshot, imperial))
                .child(el().h(1.0).w_full().fill(theme::border_faint()))
                .child(weather_hourly(snapshot, imperial))
                .child(el().h(1.0).w_full().fill(theme::border_faint()))
                .child(weather_daily(snapshot, imperial))
                .child(el().h(1.0).w_full().fill(theme::border_faint()))
                .child(weather_details(snapshot, imperial));
        }
        None if loading => {
            content = content.child(weather_placeholder(s, "Loading forecast…"));
        }
        None => {
            content = content.child(weather_placeholder(s, "No forecast loaded yet"));
        }
    }
    let scroll = col()
        .key("weather-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .scroll_margin(SCROLL_END_PAD)
        .child(col().w_full().padding(14.0).child(content));
    let mut stack = el()
        .key("weather-view")
        .w_full()
        .h_full()
        .transition(if s.weather_stationary {
            Transition::none()
        } else {
            enter_anim(0.0, 8.0)
        })
        .child(scroll);
    if s.weather_search_active() {
        stack = stack.child(weather_search_overlay(s).pin(Some(16.0), Some(6.0), Some(16.0), None));
    }
    stack
}

fn color_palette_view(s: &AppState) -> El {
    let colors = crate::eval::color::named_colors();
    let columns = crate::color_palette::COLUMNS;
    let selected = s.palette_selected.min(colors.len().saturating_sub(1));
    let mut grid = col().w_full().pb(SCROLL_END_PAD).gap(5.0);
    let mut index = 0usize;
    for chunk in colors.chunks(columns) {
        let mut grid_row = row().w_full().gap(5.0);
        for &(name, rgba) in chunk {
            let cell_index = index;
            index += 1;
            let is_selected = cell_index == selected;
            let hex = crate::color_palette::hex_for(rgba);
            let label = format!("Copy {name} {hex}");
            grid_row = grid_row.child(
                row()
                    .key(format!("color-palette-{name}"))
                    .role("option")
                    .label(label)
                    .a11y_selected(is_selected)
                    .grow(1.0)
                    .min_w(0.0)
                    .h(34.0)
                    .px(8.0)
                    .gap(8.0)
                    .radius(8.0)
                    .center_y()
                    .fill(if is_selected {
                        theme::alpha(theme::accent(), 0.16)
                    } else {
                        theme::veil(0.025)
                    })
                    .border(
                        1.0,
                        if is_selected {
                            theme::alpha(theme::accent(), 0.58)
                        } else {
                            theme::border_faint()
                        },
                    )
                    .hover_fill(if is_selected {
                        theme::alpha(theme::accent(), 0.18)
                    } else {
                        theme::veil(0.06)
                    })
                    .preserve_focus_on_press(true)
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.copy_palette_color(cell_index, tx);
                    })
                    .child(
                        el().size(18.0, 18.0)
                            .radius(5.0)
                            .fill(srgba_to_color(rgba))
                            .border(1.0, theme::veil(0.26)),
                    )
                    .child(
                        text(name.to_owned())
                            .font(theme::style(11.0, 560.0))
                            .color(if is_selected {
                                theme::selected_ink()
                            } else {
                                theme::ink()
                            })
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate_fade(),
                    )
                    .child(
                        text(hex)
                            .font(theme::style(10.0, 600.0))
                            .color(if is_selected {
                                theme::ink()
                            } else {
                                theme::muted()
                            }),
                    ),
            );
        }
        for _ in chunk.len()..columns {
            grid_row = grid_row.child(el().grow(1.0).min_w(0.0));
        }
        grid = grid.child(grid_row);
    }

    let count_badge = row()
        .key("color-palette-count")
        .h(22.0)
        .px(8.0)
        .radius(6.0)
        .center()
        .fill(theme::alpha(theme::green_soft(), 0.12))
        .border(1.0, theme::alpha(theme::green_soft(), 0.36))
        .child(
            text(format!("{} colours", colors.len()))
                .font(theme::style(10.0, 650.0))
                .color(theme::green_soft()),
        );

    col()
        .key("color-palette-view")
        .w_full()
        .h_full()
        .padding(14.0)
        .gap(8.0)
        .transition(enter_anim(0.0, 8.0))
        .child(subview_title(
            SubView::ColorPalette.title(),
            "color-palette-back",
            Some(count_badge),
        ))
        .child(
            text(
                "Every CSS named colour. Use arrows to select, Enter or click to copy its hex code. Press Esc to go back.",
            )
            .font(theme::style(10.5, 460.0))
            .color(theme::faint()),
        )
        .child(scroll_fade_wrap(
            "color-palette-fade-wrap",
            col()
                .key("color-palette-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .scroll_margin(SCROLL_END_PAD)
                .on_scroll_offset_state(|s: &mut AppState, pos: ScrollPos, tx: &mut Tx| {
                    if !s.update_palette_scroll(pos.offset[1], pos.max[1]) {
                        tx.live_only();
                    }
                })
                .child(grid),
            s.palette_fades,
            0.05,
            0.06,
        ))
}

fn screen_ocr_view(s: &AppState) -> El {
    use crate::screen_ocr::ScreenOcrOutcome;

    let outcome = s.screen_ocr.clone().unwrap_or(ScreenOcrOutcome::Empty);
    let (status_label, status_color) = match &outcome {
        ScreenOcrOutcome::Running => ("Capturing...".to_owned(), theme::amber()),
        ScreenOcrOutcome::Text(text) => (
            format!("{} chars", text.chars().count()),
            theme::green_soft(),
        ),
        ScreenOcrOutcome::Empty => ("No text found".to_owned(), theme::amber()),
        ScreenOcrOutcome::Error(_) => ("Couldn't read text".to_owned(), theme::rose()),
    };
    let status_badge = row()
        .key("screen-ocr-status")
        .h(22.0)
        .px(8.0)
        .radius(6.0)
        .center()
        .fill(theme::alpha(status_color, 0.12))
        .border(1.0, theme::alpha(status_color, 0.36))
        .child(text_glow(
            text(status_label)
                .font(theme::style(10.0, 650.0))
                .color(status_color),
        ));

    let mut actions = row().w_full().gap(6.0).center_y();
    if matches!(&outcome, ScreenOcrOutcome::Text(_)) {
        actions = actions.child(
            small_button("screen-ocr-copy", "Copy Text", true)
                .on_press(|s: &mut AppState, tx: &mut Tx| s.copy_screen_ocr_text(tx)),
        );
    }
    if !outcome.is_running() {
        actions = actions.child(
            small_button("screen-ocr-retry", "Retry", false)
                .on_press(|s: &mut AppState, tx: &mut Tx| s.retry_screen_ocr(tx)),
        );
    }
    let query_focused = s.query.focused;
    if matches!(&outcome, ScreenOcrOutcome::Text(_)) {
        actions = actions.child(
            text(if query_focused {
                "Enter: copy & close   Ctrl+Enter: copy & keep open"
            } else {
                "Enter: activate focused button   Ctrl+Enter: copy & keep open"
            })
            .font(theme::style(10.0, 500.0))
            .color(theme::faint()),
        );
    }

    let (display_text, is_placeholder, text_key) = match &outcome {
        ScreenOcrOutcome::Running => (
            "Drag to select text on the screen, then release to capture.".to_owned(),
            true,
            "screen-ocr-running",
        ),
        ScreenOcrOutcome::Text(text) => (text.clone(), false, "screen-ocr-text"),
        ScreenOcrOutcome::Empty => (
            "No text was found in the selected region. Try Retry to select another area, or press Esc to go back."
                .to_owned(),
            true,
            "screen-ocr-empty",
        ),
        ScreenOcrOutcome::Error(error) => (
            format!(
                "Could not read text from the screen: {error}\n\nTry Retry to select another area, or press Esc to go back."
            ),
            false,
            "screen-ocr-error",
        ),
    };
    let output_el = if is_placeholder {
        text(display_text.clone())
            .key(text_key)
            .font(theme::style(12.0, 480.0))
            .color(theme::muted())
            .wrap()
    } else {
        text(display_text.clone())
            .key(text_key)
            .font(theme::style(11.5, 450.0).lh(17.0))
            .span_family(0..display_text.len(), SpanFamily::Mono)
            .color(theme::ink())
            .wrap()
    };

    let output_scroll = col()
        .key("screen-ocr-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .scroll_margin(SCROLL_END_PAD)
        .on_scroll_offset_state(|s: &mut AppState, pos: ScrollPos, tx: &mut Tx| {
            if !s.update_screen_ocr_scroll(pos.offset[1], pos.max[1]) {
                tx.live_only();
            }
        })
        .child(
            col()
                .w_full()
                .padding(12.0)
                .pb(SCROLL_END_PAD)
                .child(output_el),
        );
    let output_box = col()
        .key("screen-ocr-box")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .radius(10.0)
        .clip_rounded(10.0)
        .fill(theme::inset_tint())
        .border(1.0, theme::border_faint())
        .child(scroll_fade_wrap(
            "screen-ocr-fade-wrap",
            output_scroll,
            s.screen_ocr_fades,
            0.06,
            0.08,
        ));

    col()
        .key("screen-ocr-view")
        .w_full()
        .h_full()
        .padding(14.0)
        .gap(8.0)
        .transition(enter_anim(0.0, 8.0))
        .child(subview_title(
            SubView::ScreenOcr.title(),
            "screen-ocr-back",
            Some(status_badge),
        ))
        .child(
            text("Text from the selected region is read locally on your PC.")
                .font(theme::style(10.5, 460.0))
                .color(theme::faint()),
        )
        .child(
            col()
                .key("screen-ocr-body")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .gap(8.0)
                .directional_focus()
                .child(actions)
                .child(output_box),
        )
}

fn markdown_inline_el(
    inlines: &[crate::markdown::Inline],
    size: f32,
    weight: f32,
    line_height: f32,
    base_color: Color,
) -> El {
    let mut content = String::new();
    let mut spans: Vec<Span> = Vec::new();
    let mut links: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    let mut strikes: Vec<(usize, usize, Option<Color>)> = Vec::new();
    for inline in inlines {
        let start = content.len();
        content.push_str(&inline.text);
        let end = content.len();
        if start == end {
            continue;
        }
        let mut span = Span::new(start, end);
        let mut styled = false;
        if inline.bold {
            span.weight = Some((weight + 130.0).min(760.0));
            styled = true;
        }
        if inline.italic {
            span = span.italic();
            styled = true;
        }
        if inline.code {
            span = span.mono().bg(theme::veil(0.075), 2.5).color(theme::ink());
            styled = true;
        }
        if inline.muted {
            span = span.color(theme::faint());
            styled = true;
        }
        if let Some(url) = &inline.link {
            span = span
                .color(theme::accent_soft())
                .underline(theme::accent_soft());
            links.push((start..end, url.clone()));
            styled = true;
        }
        if inline.strikethrough {
            strikes.push((start, end, Some(theme::faint())));
        }
        if styled {
            spans.push(span);
        }
    }
    let mut el = text(content)
        .font(theme::style(size, weight).lh(line_height))
        .color(base_color)
        .wrap();
    if !spans.is_empty() {
        el = el.spans(spans);
    }
    if !strikes.is_empty() {
        el = el.strikes(strikes);
    }
    for (range, url) in links {
        el = el.link(Link::new(range, url));
    }
    el.on_link(|s: &mut AppState, url: &str, tx: &mut Tx| s.open_markdown_link(url, tx))
}

fn markdown_blocks_el(blocks: &[crate::markdown::Block], indent: f32, muted: bool) -> El {
    let mut body = col().w_full().gap(7.0).pl(indent);
    for block in blocks {
        body = body.child(markdown_block_el(block, muted));
    }
    body
}

fn markdown_block_el(block: &crate::markdown::Block, muted: bool) -> El {
    use crate::markdown::Block;
    let base_color = if muted { theme::muted() } else { theme::ink() };
    match block {
        Block::Heading { level, inlines } => {
            let (size, weight, lh) = match level {
                1 => (20.0, 720.0, 26.0),
                2 => (17.0, 680.0, 23.0),
                3 => (14.5, 650.0, 20.0),
                _ => (12.8, 640.0, 18.5),
            };
            markdown_inline_el(inlines, size, weight, lh, base_color)
        }
        Block::Paragraph { inlines } => markdown_inline_el(inlines, 12.5, 470.0, 19.0, base_color),
        Block::ListItem {
            marker,
            depth,
            checked,
            inlines,
        } => {
            let marker_text = match checked {
                Some(true) => "☑".to_owned(),
                Some(false) => "☐".to_owned(),
                None => marker.clone(),
            };
            let marker_color = if checked.is_some() {
                theme::green_soft()
            } else {
                theme::accent_soft()
            };
            row()
                .w_full()
                .gap(8.0)
                .pl(12.0 * *depth as f32)
                .child(
                    el().w(18.0).shrink_by(0.0).child(
                        text(marker_text)
                            .font(theme::style(11.0, 650.0))
                            .color(marker_color),
                    ),
                )
                .child(
                    markdown_inline_el(inlines, 12.5, 470.0, 19.0, base_color)
                        .grow(1.0)
                        .min_w(0.0),
                )
        }
        Block::Quote { blocks } => row()
            .w_full()
            .gap(8.0)
            .pl(6.0)
            .child(
                el().w(2.0)
                    .shrink_by(0.0)
                    .fill(theme::alpha(theme::accent(), 0.48)),
            )
            .child(markdown_blocks_el(blocks, 8.0, true).grow(1.0).min_w(0.0)),
        Block::Code { lang, text: code } => {
            let mut box_col = col()
                .w_full()
                .gap(4.0)
                .padding(10.0)
                .radius(8.0)
                .fill(theme::inset_tint())
                .border(1.0, theme::border_faint());
            if let Some(lang) = lang {
                box_col = box_col.child(
                    text(lang.clone())
                        .font(theme::style(9.0, 650.0))
                        .color(theme::green_soft()),
                );
            }
            if !code.is_empty() {
                box_col = box_col.child(
                    text(code.clone())
                        .font(theme::style(11.5, 450.0).lh(17.0))
                        .color(theme::ink())
                        .wrap()
                        .span_family(0..code.len(), SpanFamily::Mono)
                        .mono_tab_columns(NonZeroU8::new(4).unwrap_or(NonZeroU8::MIN)),
                );
            }
            box_col
        }
        Block::Rule => el().w_full().h(1.0).fill(theme::border_faint()),
        Block::Table { header, rows } => {
            let mut table = col().w_full().gap(4.0);
            if !header.is_empty() {
                table = table.child(markdown_table_row(header, true, muted));
            }
            for row in rows {
                table = table.child(markdown_table_row(row, false, muted));
            }
            table
        }
    }
}

fn markdown_table_row(cells: &[Vec<crate::markdown::Inline>], header: bool, muted: bool) -> El {
    let mut row_el = row().w_full().gap(10.0).items_start();
    for cell in cells {
        let weight = if header { 640.0 } else { 470.0 };
        row_el = row_el.child(
            markdown_inline_el(
                cell,
                if header { 11.5 } else { 12.0 },
                weight,
                18.0,
                if muted { theme::muted() } else { theme::ink() },
            )
            .grow(1.0)
            .min_w(0.0),
        );
    }
    row_el
}

pub(crate) fn markdown_view(body: &str) -> El {
    let doc = crate::markdown::parse(body);
    markdown_blocks_el(&doc.blocks, 0.0, false)
}

fn eval_history_view(s: &AppState) -> El {
    let mut list = col().w_full().gap(4.0);
    if s.eval_history.entries.is_empty() {
        list = list.child(
            el().w_full().py(28.0).center().child(
                text("No evaluation history yet. Try 52% of 900, 100 usd in gbp, or weather.")
                    .font(theme::style(12.0, 460.0))
                    .color(theme::muted()),
            ),
        );
    } else {
        for (idx, entry) in s.eval_history.entries.iter().enumerate() {
            let raw = entry.raw_input.clone();
            let raw_del = entry.raw_input.clone();
            let copy_val = entry.copy_value.clone();
            let age = crate::model::format_short_age(s.now.saturating_sub(entry.evaluated_at));
            list = list.child(
                row()
                    .key(format!("eval-hist-{idx}"))
                    .role("button")
                    .label(format!(
                        "Copy result for {}: {}",
                        entry.normalized_expression, entry.formatted_output
                    ))
                    .focusable(true)
                    .w_full()
                    .min_h(48.0)
                    .px(14.0)
                    .py(8.0)
                    .gap(10.0)
                    .radius(9.0)
                    .center_y()
                    .fill(theme::veil(0.025))
                    .border(1.0, theme::border_faint())
                    .hover_fill(theme::veil(0.06))
                    .focus_fill(theme::alpha(theme::accent(), 0.11))
                    .focus_border(theme::alpha(theme::accent(), 0.58))
                    .no_focus_ring()
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        s.copy_with_hud(&copy_val, "Copied result", tx);
                    })
                    .child(
                        el().size(22.0, 22.0)
                            .radius(6.0)
                            .fill(theme::alpha(theme::accent(), 0.12))
                            .center()
                            .child(
                                text(entry.module.badge())
                                    .font(theme::style(11.5, 700.0))
                                    .color(theme::accent_soft()),
                            ),
                    )
                    .child(
                        text(entry.normalized_expression.clone())
                            .font(theme::style(11.5, 480.0))
                            .color(theme::muted())
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate_fade(),
                    )
                    .child(
                        text(entry.formatted_output.clone())
                            .font(theme::style(12.0, 620.0))
                            .color(theme::ink()),
                    )
                    .child(
                        text(age)
                            .font(theme::style(10.0, 500.0))
                            .color(theme::faint()),
                    )
                    .child(
                        small_button(format!("eval-hist-use-{idx}"), "Use", false).on_press(
                            move |s: &mut AppState, tx: &mut Tx| {
                                s.apply_query_prefix(&raw, tx);
                            },
                        ),
                    )
                    .child(
                        small_button(format!("eval-hist-rm-{idx}"), "×", false).on_press(
                            move |s: &mut AppState, _tx: &mut Tx| {
                                s.remove_eval_history(&raw_del);
                            },
                        ),
                    ),
            );
        }
    }

    let clear_btn = small_button("eval-hist-clear", "Clear All", false)
        .on_press(|s: &mut AppState, _tx: &mut Tx| s.clear_eval_history());

    col()
        .key("eval-history-view")
        .w_full()
        .h_full()
        .padding(14.0)
        .gap(8.0)
        .transition(enter_anim(0.0, 8.0))
        .child(subview_title(
            SubView::EvalHistory.title(),
            "eval-hist-back",
            Some(clear_btn),
        ))
        .child(
            text("Stored locally for 90 days. Press Enter to copy a row, or Use to re-run.")
                .font(theme::style(10.5, 460.0))
                .color(theme::faint()),
        )
        .child(scroll_fade_wrap(
            "eval-hist-fade-wrap",
            col()
                .key("eval-hist-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .directional_focus()
                .scroll(ScrollSpec::default())
                .scroll_margin(SCROLL_END_PAD)
                .on_scroll_offset_state(|s: &mut AppState, pos: ScrollPos, tx: &mut Tx| {
                    if !s.update_eval_hist_scroll(pos.offset[1], pos.max[1]) {
                        tx.live_only();
                    }
                })
                .child(col().w_full().pb(SCROLL_END_PAD).child(list)),
            s.eval_hist_fades,
            0.05,
            0.06,
        ))
}

fn script_output_view(s: &AppState) -> El {
    use crate::app::{ScriptRunStatus, combined_script_output};

    let Some(run) = &s.script_view else {
        return col()
            .key("script-output-view")
            .w_full()
            .h_full()
            .padding(14.0)
            .child(
                text("No script output available")
                    .font(theme::style(12.0, 480.0))
                    .color(theme::muted()),
            );
    };
    let running = run.status.is_running();
    let (status_label, status_color) = match &run.status {
        ScriptRunStatus::Running if run.cancelling => ("Cancelling...".to_owned(), theme::amber()),
        ScriptRunStatus::Running => ("Running".to_owned(), theme::accent_soft()),
        ScriptRunStatus::Finished { success: true, .. } => {
            ("Success".to_owned(), theme::green_soft())
        }
        ScriptRunStatus::Finished {
            success: false,
            exit_code,
        } => (
            exit_code
                .map(|code| format!("Failed · exit {code}"))
                .unwrap_or_else(|| "Failed".to_owned()),
            theme::rose(),
        ),
        ScriptRunStatus::Cancelled => ("Cancelled".to_owned(), theme::amber()),
        ScriptRunStatus::Failed(_) => ("Failed".to_owned(), theme::rose()),
    };
    let status_badge = row()
        .key("script-status")
        .h(22.0)
        .px(8.0)
        .radius(6.0)
        .center()
        .fill(theme::alpha(status_color, 0.12))
        .border(1.0, theme::alpha(status_color, 0.36))
        .child(text_glow(
            text(status_label)
                .font(theme::style(10.0, 650.0))
                .color(status_color),
        ));

    let command_line = crate::model::format_command_line(&run.program, &run.args);
    let command_box = col()
        .key("script-command")
        .w_full()
        .px(10.0)
        .py(7.0)
        .gap(2.0)
        .radius(8.0)
        .fill(theme::inset_tint())
        .border(1.0, theme::border_faint())
        .child(
            text(command_line.clone())
                .font(theme::style(11.0, 480.0))
                .span_family(0..command_line.len(), SpanFamily::Mono)
                .color(theme::muted())
                .truncate(),
        )
        .children(run.cwd.as_ref().map(|cwd| {
            text(format!("cwd: {}", cwd.display()))
                .font(theme::style(10.0, 450.0))
                .color(theme::faint())
                .truncate()
        }));

    let combined = combined_script_output(&run.stdout, &run.stderr);
    let has_output = !combined.is_empty();
    let (display_text, empty_output) = if running && combined.is_empty() {
        ("Running...".to_owned(), true)
    } else if let ScriptRunStatus::Failed(error) = &run.status {
        if combined.is_empty() {
            (format!("Failed to start: {error}"), false)
        } else {
            (format!("Failed to start: {error}\n\n{combined}"), false)
        }
    } else if combined.is_empty() {
        ("(no output)".to_owned(), true)
    } else {
        (combined, false)
    };
    let display_text = if run.output_truncated {
        format!("{display_text}\n\n[output truncated]")
    } else {
        display_text
    };
    let output_el = text(display_text.clone())
        .font(theme::style(11.5, 450.0).lh(17.0))
        .span_family(0..display_text.len(), SpanFamily::Mono)
        .color(if empty_output {
            theme::faint()
        } else {
            theme::alpha(theme::ink(), 0.92)
        })
        .wrap();

    let output_scroll = col()
        .key("script-output-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .scroll_margin(SCROLL_END_PAD)
        .on_scroll_offset_state(|s: &mut AppState, pos: ScrollPos, tx: &mut Tx| {
            if !s.update_script_scroll(pos.offset[1], pos.max[1]) {
                tx.live_only();
            }
        })
        .child(
            col()
                .w_full()
                .padding(12.0)
                .pb(SCROLL_END_PAD)
                .child(output_el),
        );
    let output_box = col()
        .key("script-output-box")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .radius(10.0)
        .clip_rounded(10.0)
        .fill(theme::inset_tint())
        .border(1.0, theme::border_faint())
        .child(scroll_fade_wrap(
            "script-output-fade-wrap",
            output_scroll,
            s.script_fades,
            0.06,
            0.08,
        ));

    let mut actions = row().w_full().gap(6.0).center_y();
    if running {
        actions = actions.child(
            small_button(
                "script-cancel",
                if run.cancelling {
                    "Cancelling..."
                } else {
                    "Cancel"
                },
                false,
            )
            .on_press(|s: &mut AppState, _tx: &mut Tx| s.cancel_script_view()),
        );
    } else {
        actions = actions.child(
            small_button("script-rerun", "Rerun", true)
                .on_press(|s: &mut AppState, tx: &mut Tx| s.rerun_script_view(tx)),
        );
        if has_output {
            actions = actions.child(
                small_button("script-copy-output", "Copy Output", false)
                    .on_press(|s: &mut AppState, tx: &mut Tx| s.copy_script_output(tx)),
            );
        }
    }
    actions = actions.child(
        small_button("script-copy-command", "Copy Command", false)
            .on_press(|s: &mut AppState, tx: &mut Tx| s.copy_script_command(tx)),
    );

    col()
        .key("script-output-view")
        .w_full()
        .h_full()
        .padding(14.0)
        .gap(8.0)
        .transition(enter_anim(0.0, 8.0))
        .child(subview_title(
            &run.name,
            "script-output-back",
            Some(status_badge),
        ))
        .child(command_box)
        .child(
            col()
                .key("script-output-body")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .gap(8.0)
                .directional_focus()
                .child(actions)
                .child(output_box),
        )
}

/// Small Settings action button. Focus stays on the button after keyboard activation so arrows
/// and Tab keep working inside Settings.
fn settings_action_button(
    key: impl Into<String>,
    label: impl Into<String>,
    primary: bool,
    action: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let label = label.into();
    let fill = if primary {
        theme::alpha(theme::green(), 0.12)
    } else {
        theme::veil(0.045)
    };
    let border = if primary {
        theme::alpha(theme::green(), 0.38)
    } else {
        theme::border_soft()
    };
    row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .h(34.0)
        .px(14.0)
        .radius(9.0)
        .shrink_by(0.0)
        .center()
        .fill(fill)
        .border(1.0, border)
        .hover_fill(if primary {
            theme::alpha(theme::iris(), 0.3)
        } else {
            theme::veil(0.11)
        })
        .focus_border(theme::alpha(theme::accent(), 0.72))
        .motion(spring_or_none(theme::CARD_MOTION))
        .on_press(action)
        .child(text_glow(
            text(label)
                .font(theme::style(12.5, 600.0))
                .color(theme::ink()),
        ))
}

fn small_button(key: impl Into<String>, label: impl Into<String>, primary: bool) -> El {
    let key = key.into();
    let label = label.into();
    let fill = if primary {
        theme::alpha(theme::green(), 0.12)
    } else {
        theme::veil(0.045)
    };
    let border = if primary {
        theme::alpha(theme::green(), 0.38)
    } else {
        theme::border_soft()
    };
    row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .h(29.0)
        .px(11.0)
        .radius(7.0)
        .shrink_by(0.0)
        .center()
        .fill(fill)
        .border(1.0, border)
        .hover_fill(if primary {
            theme::alpha(theme::iris(), 0.3)
        } else {
            theme::veil(0.11)
        })
        .focus_border(theme::alpha(theme::accent(), 0.72))
        .motion(spring_or_none(theme::CARD_MOTION))
        .child(text_glow(
            text(label)
                .font(theme::style(11.5, 600.0))
                .color(theme::ink()),
        ))
}

fn subview_title(title: &str, back_key: &'static str, extra: Option<El>) -> El {
    let mut title_row = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(text_glow(
            text(title.to_owned())
                .font(theme::style(16.0, 680.0))
                .color(theme::ink()),
        ))
        .child(el().grow(1.0));
    if let Some(extra) = extra {
        title_row = title_row.child(extra);
    }
    title_row.child(small_button(back_key, "Back", false).on_press(
        |s: &mut AppState, tx: &mut Tx| {
            s.close_subview(tx);
        },
    ))
}

const SETTINGS_SIDEBAR_WIDTH: f32 = 248.0;
const SETTINGS_CONTENT_MAX_WIDTH: f32 = 920.0;
const SETTINGS_CONTENT_PAD_X: f32 = 34.0;
const SETTINGS_CONTENT_PAD_TOP: f32 = 6.0;
const SETTINGS_CONTENT_PAD_BOTTOM: f32 = 36.0;

fn stat_row(label: &str, value: String) -> El {
    row()
        .w_full()
        .gap(16.0)
        .min_h(48.0)
        .px(16.0)
        .py(10.0)
        .center_y()
        .child(
            text(label.to_owned())
                .font(theme::style(13.0, 500.0))
                .color(theme::muted()),
        )
        .child(el().grow(1.0))
        .child(
            text(value)
                .font(theme::style(13.0, 550.0))
                .color(theme::ink())
                .max_w(470.0)
                .truncate(),
        )
}

fn section_label(label: &str) -> El {
    text(label.to_owned())
        .font(theme::style(13.5, 650.0))
        .color(theme::ink())
        .pt(22.0)
        .pb(8.0)
        .px(2.0)
}

fn settings_separator() -> El {
    row()
        .w_full()
        .px(16.0)
        .child(el().w_full().h(1.0).fill(theme::border_faint()))
}

fn settings_separated_block(key: &'static str, row: El) -> El {
    col()
        .key(key)
        .w_full()
        .gap(0.0)
        .child(row)
        .child(settings_separator())
}

fn settings_row_blocks(prefix: &str, rows: Vec<El>) -> Vec<El> {
    let last = rows.len().saturating_sub(1);
    rows.into_iter()
        .enumerate()
        .map(|(index, row)| {
            let mut block = col()
                .key(format!("{prefix}-row-{index}"))
                .w_full()
                .gap(0.0)
                .child(row);
            if index < last {
                block = block.child(settings_separator());
            }
            block
        })
        .collect()
}

fn settings_card(key: &'static str, children: Vec<El>) -> El {
    let mut separated: Vec<El> = Vec::with_capacity(children.len() * 2);
    for (index, child) in children.into_iter().enumerate() {
        if index > 0 {
            separated.push(settings_separator());
        }
        separated.push(child);
    }
    col()
        .key(key)
        .w_full()
        .padding(8.0)
        .gap(0.0)
        .radius(15.0)
        .fill(theme::settings_card_fill())
        .border(1.0, theme::settings_card_border())
        .children(separated)
}

fn settings_toggle_row(
    key: impl Into<String>,
    label: impl Into<String>,
    subtitle: impl Into<String>,
    enabled: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let label = label.into();
    let subtitle = subtitle.into();
    row()
        .key(key)
        .role("switch")
        .label(format!("{label}, {}", if enabled { "on" } else { "off" }))
        .focusable(true)
        .w_full()
        .min_h(60.0)
        .px(16.0)
        .py(10.0)
        .gap(14.0)
        .radius(10.0)
        .center_y()
        .fill(Color::TRANSPARENT)
        .border(1.0, Color::TRANSPARENT)
        .hover_fill(theme::veil(0.045))
        .focus_fill(theme::alpha(theme::accent(), 0.10))
        .focus_border(theme::alpha(theme::accent(), 0.50))
        .no_focus_ring()
        .on_press(on_press)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    text(label)
                        .font(theme::style(13.5, 560.0))
                        .color(theme::ink()),
                )
                .child(
                    text(subtitle)
                        .font(theme::style(11.5, 450.0).lh(16.0))
                        .color(theme::muted())
                        .wrap(),
                ),
        )
        .child(
            row()
                .h(26.0)
                .px(10.0)
                .radius(7.0)
                .center()
                .fill(if enabled {
                    theme::alpha(theme::prompt_green(), 0.16)
                } else {
                    theme::surface_raised()
                })
                .border(
                    1.0,
                    if enabled {
                        theme::alpha(theme::prompt_green(), 0.42)
                    } else {
                        theme::border_soft()
                    },
                )
                .child(
                    text(if enabled { "On" } else { "Off" })
                        .font(theme::style(11.0, 660.0))
                        .color(if enabled {
                            theme::green_soft()
                        } else {
                            theme::muted()
                        }),
                ),
        )
}

fn guide_alias_row(prefix: String, display: &str, desc: &'static str) -> El {
    row()
        .key(format!("guide-alias-{display}"))
        .role("button")
        .label(format!("Try {display}: {desc}"))
        .focusable(true)
        .w_full()
        .min_h(48.0)
        .px(16.0)
        .py(10.0)
        .gap(10.0)
        .radius(9.0)
        .center_y()
        .fill(Color::TRANSPARENT)
        .border(1.0, Color::TRANSPARENT)
        .hover_fill(theme::veil(0.05))
        .focus_fill(theme::alpha(theme::accent(), 0.10))
        .focus_border(theme::alpha(theme::accent(), 0.50))
        .no_focus_ring()
        .on_press(move |s: &mut AppState, tx: &mut Tx| s.apply_query_prefix(&prefix, tx))
        .child(alias_badge(display))
        .child(
            text(desc)
                .font(theme::style(12.5, 480.0))
                .color(theme::ink())
                .grow(1.0)
                .truncate(),
        )
        .child(
            text("Try ↵")
                .font(theme::style(10.0, 560.0))
                .color(theme::faint()),
        )
}

fn guide_key_row(key: &str, desc: &'static str) -> El {
    row()
        .w_full()
        .min_h(48.0)
        .px(16.0)
        .py(10.0)
        .gap(14.0)
        .center_y()
        .child(
            row().w(196.0).shrink_by(0.0).center_y().child(
                row()
                    .min_h(22.0)
                    .px(7.0)
                    .py(3.0)
                    .radius(6.0)
                    .center()
                    .fill(theme::surface_raised())
                    .border(1.0, theme::selection_border())
                    .child(
                        text(key.to_owned())
                            .font(theme::style(10.5, 650.0))
                            .color(theme::keycap_text()),
                    ),
            ),
        )
        .child(
            text(desc)
                .font(theme::style(12.5, 480.0))
                .color(theme::muted())
                .grow(1.0)
                .min_w(0.0)
                .wrap(),
        )
}

fn settings_tab_description(tab: crate::model::SettingsTab) -> &'static str {
    use crate::model::SettingsTab;
    match tab {
        SettingsTab::General => {
            "Startup, search, clipboard capture, window behaviour, and maintenance actions."
        }
        SettingsTab::Appearance => {
            "Choose a complete theme and tune the launcher panel opacity and text scale."
        }
        SettingsTab::Hotkeys => "Record global shortcuts and edit section aliases.",
        SettingsTab::Evaluation => {
            "Control syntax highlighting, live lookups, and the defaults used by the evaluation engine."
        }
        SettingsTab::Applications => {
            "Search installed applications and manage their aliases, global shortcuts, and search visibility."
        }
        SettingsTab::Files => "Choose which files and folders Runecall indexes for f search.",
        SettingsTab::Commands => "Manage custom commands, quicklinks, and snippets.",
        SettingsTab::Plugins => {
            "Manage installed plugins, keywords, summon hotkeys, preferences, and marketplace."
        }
        SettingsTab::Guide => "Quick reference for views, shortcuts, keywords, and examples.",
        SettingsTab::Aliases => "Review custom aliases plus the items you pinned or hid.",
        SettingsTab::Diagnostics => {
            "Inspect indexes and locations, review issues, or open local files."
        }
    }
}

fn settings_tab_icon(tab: crate::model::SettingsTab, color: Color) -> El {
    use crate::model::SettingsTab;
    let key = match tab {
        SettingsTab::General => "sliders",
        SettingsTab::Appearance => "palette",
        SettingsTab::Hotkeys => "keyboard",
        SettingsTab::Evaluation => "calculator",
        SettingsTab::Applications => "grid",
        SettingsTab::Files => "folder",
        SettingsTab::Commands => "terminal",
        SettingsTab::Plugins => "plug",
        SettingsTab::Guide => "book-open",
        SettingsTab::Aliases => "tags",
        SettingsTab::Diagnostics => "activity",
    };
    crate::ui_icons::icon(key, 18.0, color)
}

fn settings_nav_item(s: &AppState, tab: crate::model::SettingsTab) -> El {
    let active = s.settings_tab == tab;
    let tab_key = format!("settings-tab-{}", tab.key());
    row()
        .key(tab_key)
        .role("tab")
        .label(format!("{} settings", tab.label()))
        .focusable(true)
        .focus_selected(active)
        .a11y_selected(active)
        .w_full()
        .h(38.0)
        .px(10.0)
        .gap(11.0)
        .center_y()
        .radius(10.0)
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
            theme::veil(0.06)
        })
        .focus_fill(theme::alpha(theme::accent(), 0.14))
        .focus_border(theme::alpha(theme::accent(), 0.62))
        .no_focus_ring()
        .no_window_drag()
        .motion(spring_or_none(theme::TAB_MOTION))
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            s.settings_pending_focus = None;
            s.set_settings_tab(tab);
            s.ensure_marketplace_loaded(tx);
            tx.scroll_to_instant("settings-scroll", 0.0, 0.0);
        })
        .child(
            row()
                .size(26.0, 26.0)
                .radius(8.0)
                .center()
                .fill(if active {
                    theme::alpha(theme::accent(), 0.18)
                } else {
                    theme::veil(0.05)
                })
                .border(
                    1.0,
                    if active {
                        theme::alpha(theme::accent(), 0.32)
                    } else {
                        theme::border_faint()
                    },
                )
                .child(settings_tab_icon(
                    tab,
                    if active {
                        theme::accent_soft()
                    } else {
                        theme::muted()
                    },
                )),
        )
        .child(
            text(tab.sidebar_label())
                .font(theme::style(13.5, if active { 620.0 } else { 520.0 }))
                .color(if active { theme::ink() } else { theme::muted() })
                .grow(1.0)
                .truncate(),
        )
}

fn settings_sidebar_group_label(label: &'static str) -> El {
    text(label)
        .font(theme::style(9.5, 720.0))
        .color(theme::faint())
        .pt(12.0)
        .pb(4.0)
        .px(10.0)
}

fn settings_sidebar(s: &AppState) -> El {
    use crate::model::SettingsTab;
    let logo = crate::tray::logo_pixels();
    let brand = row()
        .w_full()
        .gap(12.0)
        .center_y()
        .px(2.0)
        .pb(14.0)
        .child(el().key("settings-logo").size(44.0, 44.0).pixels(&logo))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text("Runecall")
                        .font(theme::style(15.5, 680.0))
                        .color(theme::ink()),
                )
                .child(
                    text(format!("Settings · v{}", crate::model::APP_VERSION))
                        .font(theme::style(10.0, 500.0))
                        .color(theme::faint()),
                ),
        );

    let mut nav = col()
        .role("tablist")
        .label("Settings sections")
        .w_full()
        .gap(2.0);
    nav = nav
        .child(settings_sidebar_group_label("CORE"))
        .child(settings_nav_item(s, SettingsTab::General))
        .child(settings_nav_item(s, SettingsTab::Appearance))
        .child(settings_nav_item(s, SettingsTab::Hotkeys))
        .child(settings_nav_item(s, SettingsTab::Evaluation))
        .child(settings_sidebar_group_label("WORKSPACE"))
        .child(settings_nav_item(s, SettingsTab::Applications))
        .child(settings_nav_item(s, SettingsTab::Files))
        .child(settings_nav_item(s, SettingsTab::Commands))
        .child(settings_nav_item(s, SettingsTab::Plugins))
        .child(settings_nav_item(s, SettingsTab::Guide))
        .child(settings_nav_item(s, SettingsTab::Aliases))
        .child(settings_sidebar_group_label("SYSTEM"))
        .child(settings_nav_item(s, SettingsTab::Diagnostics));

    let patch_notes = row()
        .key("settings-patch-notes")
        .role("button")
        .label("Open patch notes")
        .focusable(true)
        .w_full()
        .h(40.0)
        .px(12.0)
        .gap(10.0)
        .center_y()
        .radius(10.0)
        .fill(theme::veil(0.03))
        .border(1.0, theme::border_faint())
        .hover_fill(theme::veil(0.07))
        .focus_fill(theme::alpha(theme::accent(), 0.12))
        .focus_border(theme::alpha(theme::accent(), 0.58))
        .no_focus_ring()
        .no_window_drag()
        .on_press(|s: &mut AppState, tx: &mut Tx| s.open_patch_notes(tx))
        .child(
            text("What's new")
                .font(theme::style(12.5, 560.0))
                .color(theme::ink())
                .grow(1.0)
                .truncate(),
        );

    let nav_scroll = col()
        .key("settings-sidebar-nav-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(4.0)
        .no_window_drag()
        .scroll(ScrollSpec::default())
        .child(nav);

    col()
        .key("settings-sidebar")
        .w(SETTINGS_SIDEBAR_WIDTH)
        .h_full()
        .padding(20.0)
        .gap(4.0)
        .fill(theme::settings_sidebar_bg())
        .window_drag()
        .child(brand)
        .child(nav_scroll)
        .child(patch_notes)
        .child(
            text("Esc returns to Runecall · Ctrl+Tab switches sections")
                .font(theme::style(10.0, 480.0).lh(14.0))
                .color(theme::muted())
                .key("settings-sidebar-hint")
                .px(2.0)
                .pt(6.0)
                .wrap(),
        )
}

fn settings_window_button(
    key: &'static str,
    label: &'static str,
    icon_key: &'static str,
    action: fn(&mut AppState, &mut Tx),
) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .h(32.0)
        .w(36.0)
        .radius(9.0)
        .center()
        .fill(theme::veil(0.04))
        .border(1.0, theme::border_faint())
        .hover_fill(theme::alpha(theme::rose(), 0.18))
        .focus_fill(theme::alpha(theme::rose(), 0.20))
        .focus_border(theme::alpha(theme::rose(), 0.58))
        .no_focus_ring()
        .no_window_drag()
        .on_press(action)
        .child(crate::ui_icons::icon(
            icon_key,
            14.0,
            theme::mix(theme::muted(), theme::rose(), 0.25),
        ))
}

fn settings_window_controls() -> El {
    row()
        .key("settings-window-controls")
        .gap(2.0)
        .center_y()
        .no_window_drag()
        .child(settings_window_button(
            "settings-close",
            "Close",
            "x",
            |s, tx| s.close_settings_window(tx),
        ))
}
fn settings_tab_content(s: &AppState) -> El {
    use crate::model::SettingsTab;
    match s.settings_tab {
        SettingsTab::General => settings_general_tab(s),
        SettingsTab::Appearance => settings_appearance_tab(s),
        SettingsTab::Hotkeys => settings_hotkeys_tab(s),
        SettingsTab::Evaluation => settings_evaluation_tab(s),
        SettingsTab::Applications => settings_applications_tab(s),
        SettingsTab::Files => settings_files_tab(s),
        SettingsTab::Commands => settings_commands_tab(s),
        SettingsTab::Plugins => settings_plugins_tab(s),
        SettingsTab::Guide => settings_guide_tab(s),
        SettingsTab::Aliases => settings_aliases_tab(s),
        SettingsTab::Diagnostics => settings_diagnostics_tab(s),
    }
}

/// Standalone Settings window view. Shares `AppState` with the launcher but owns its own tree,
/// focus, and sidebar navigation.
pub fn settings_window_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let _motion_guard = MotionGuard::enter(s.settings.reduced_motion);
    cx.press_on_return();
    cx.focus_ring(2.0, 1.0, theme::accent());

    let content = settings_tab_content(s);
    let scroll = scroll_fade_wrap(
        "settings-fade-wrap",
        col()
            .key("settings-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .gap(4.0)
            .scroll(ScrollSpec::default())
            .scroll_margin(SCROLL_END_PAD)
            .on_scroll_offset_state(|s: &mut AppState, pos: ScrollPos, tx: &mut Tx| {
                if !s.update_settings_scroll(pos.offset[1], pos.max[1]) {
                    tx.live_only();
                }
            })
            .child(
                row()
                    .w_full()
                    .justify_center()
                    .px(SETTINGS_CONTENT_PAD_X)
                    .pt(SETTINGS_CONTENT_PAD_TOP)
                    .pb(SETTINGS_CONTENT_PAD_BOTTOM)
                    .child(
                        el().key(format!("settings-tab-body-{}", s.settings_tab.key()))
                            .w_full()
                            .max_w(SETTINGS_CONTENT_MAX_WIDTH)
                            .directional_focus()
                            .transition(tab_enter_anim(0.0, 3.0))
                            .on_mount(|s: &mut AppState, tx: &mut Tx| {
                                if tx
                                    .window_key()
                                    .is_none_or(|key| key == crate::settings_window::KEY)
                                    && let Some(key) = s.settings_pending_focus.take()
                                {
                                    tx.focus_when_shown(key, true);
                                }
                            })
                            .child(content),
                    ),
            ),
        s.settings_fades,
        0.06,
        0.06,
    );

    let maximized = cx.is_maximized() || cx.is_full_screen();
    let mut pane = col()
        .key("settings-pane")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .gap(0.0)
        .child(
            row()
                .w_full()
                .justify_center()
                .px(SETTINGS_CONTENT_PAD_X)
                .pt(24.0)
                .pb(18.0)
                .child(
                    row()
                        .w_full()
                        .max_w(SETTINGS_CONTENT_MAX_WIDTH)
                        .gap(16.0)
                        .center_y()
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(5.0)
                                .window_drag()
                                .child(
                                    text(s.settings_tab.label())
                                        .font(theme::style(26.0, 680.0))
                                        .color(theme::ink()),
                                )
                                .child(
                                    text(settings_tab_description(s.settings_tab))
                                        .font(theme::style(12.5, 450.0).lh(17.0))
                                        .color(theme::muted())
                                        .wrap(),
                                ),
                        )
                        .child(settings_window_controls()),
                ),
        );
    if s.settings_tab == crate::model::SettingsTab::Plugins {
        pane = pane.child(
            row()
                .w_full()
                .justify_center()
                .px(SETTINGS_CONTENT_PAD_X)
                .pb(10.0)
                .child(
                    row()
                        .w_full()
                        .max_w(SETTINGS_CONTENT_MAX_WIDTH)
                        .child(settings_plugin_subtabs(s)),
                ),
        );
    }
    pane = pane.child(
        col()
            .key("settings-content")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .gap(0.0)
            .child(scroll),
    );
    if let Some(notice) = notice_strip(s.settings_notice.as_ref()) {
        pane = pane.child(
            row()
                .w_full()
                .justify_center()
                .px(SETTINGS_CONTENT_PAD_X)
                .pb(10.0)
                .child(
                    col()
                        .w_full()
                        .max_w(SETTINGS_CONTENT_MAX_WIDTH)
                        .child(notice),
                ),
        );
    }

    let radius = if maximized { 0.0 } else { theme::CARD_RADIUS };
    let panel = row()
        .w_full()
        .h_full()
        .child(settings_sidebar(s))
        .child(
            el().key("settings-divider")
                .w(1.0)
                .h_full()
                .fill(theme::border_faint()),
        )
        .child(pane);
    let card = col()
        .key("settings-card")
        .w_full()
        .h_full()
        .radius(radius)
        .continuous_corners()
        .clip_rounded(radius)
        .fill(theme::settings_window_bg())
        .border(if maximized { 0.0 } else { 1.0 }, theme::border_soft())
        .child(panel);

    let mut root = el()
        .key("settings-window-root")
        .w_full()
        .h_full()
        .on_key(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| s.handle_settings_key(ev, tx))
        .on_mount(|s: &mut AppState, tx: &mut Tx| {
            if tx
                .window_key()
                .is_none_or(|key| key == crate::settings_window::KEY)
                && let Some(key) = s.settings_pending_focus.take()
            {
                tx.focus_when_shown(key, true);
            }
        })
        .child(card);
    let glow_env = action_glow_env(cx);
    if s.render_settings_modal()
        && let Some(modal) = modal_overlay(s, glow_env)
    {
        root = root.child(modal);
    }
    root
}

fn settings_hotkey_row(
    s: &AppState,
    key: impl Into<String>,
    target: crate::model::HotkeyTarget,
    label: &str,
    subtitle: &str,
    current_chord: &str,
) -> El {
    let key = key.into();
    let record_key = format!("{key}-record");
    let clear_key = format!("{key}-clear");
    let allow_clear = !matches!(target, crate::model::HotkeyTarget::Main);
    let recording = s.recording_hotkey.as_ref() == Some(&target);
    let display = if recording {
        "Press shortcut…".to_owned()
    } else if current_chord.is_empty() {
        "Not set".to_owned()
    } else {
        crate::config::hotkey_label(current_chord)
    };
    let mut controls = row().gap(8.0).center_y();
    if allow_clear && !current_chord.is_empty() && !recording {
        let clear_target = target.clone();
        controls = controls.child(settings_action_button(
            clear_key,
            "Clear",
            false,
            move |s: &mut AppState, tx: &mut Tx| s.clear_recorded_hotkey(clear_target.clone(), tx),
        ));
    }
    let record_target = target.clone();
    controls = controls.child(
        row()
            .key(record_key)
            .role("button")
            .label(if recording {
                format!("Cancel recording {label} hotkey")
            } else {
                format!("Change {label} hotkey (currently {display})")
            })
            .focusable(true)
            .h(32.0)
            .px(12.0)
            .radius(9.0)
            .center()
            .fill(if recording {
                theme::alpha(theme::accent(), 0.16)
            } else {
                theme::surface_raised()
            })
            .border(
                1.0,
                if recording {
                    theme::alpha(theme::accent(), 0.55)
                } else {
                    theme::selection_border()
                },
            )
            .hover_fill(if recording {
                theme::alpha(theme::accent(), 0.24)
            } else {
                theme::veil(0.09)
            })
            .focus_border(theme::alpha(theme::accent(), 0.78))
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                if s.recording_hotkey.as_ref() == Some(&record_target) {
                    s.cancel_recording_hotkey(tx);
                } else {
                    s.start_recording_hotkey(record_target.clone(), tx);
                }
            })
            .child(
                text(display)
                    .font(theme::style(12.0, 620.0))
                    .color(if recording {
                        theme::accent_soft()
                    } else if current_chord.is_empty() {
                        theme::faint()
                    } else {
                        theme::ink()
                    }),
            ),
    );

    row()
        .key(key)
        .w_full()
        .min_h(60.0)
        .px(16.0)
        .py(10.0)
        .gap(14.0)
        .radius(10.0)
        .center_y()
        .fill(Color::TRANSPARENT)
        .border(
            1.0,
            if recording {
                theme::alpha(theme::accent(), 0.36)
            } else {
                Color::TRANSPARENT
            },
        )
        .hover_fill(theme::veil(0.045))
        .focus_fill(theme::alpha(theme::accent(), 0.08))
        .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.52))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    text(label.to_owned())
                        .font(theme::style(13.5, 560.0))
                        .color(theme::ink())
                        .truncate(),
                )
                .child(
                    text(subtitle.to_owned())
                        .font(theme::style(11.5, 450.0).lh(16.0))
                        .color(theme::muted())
                        .wrap(),
                ),
        )
        .child(controls)
}

fn settings_eval_field(
    key: &'static str,
    label: &'static str,
    placeholder: impl Into<String>,
    edit: &rune::TextEdit,
    on_edit: impl Fn(&mut AppState) -> &mut rune::TextEdit + 'static,
) -> El {
    row()
        .w_full()
        .min_h(58.0)
        .px(16.0)
        .py(10.0)
        .gap(14.0)
        .radius(10.0)
        .center_y()
        .fill(Color::TRANSPARENT)
        .border(1.0, Color::TRANSPARENT)
        .hover_fill(theme::veil(0.045))
        .focus_fill(theme::alpha(theme::accent(), 0.08))
        .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.52))
        .child(
            text(label)
                .font(theme::style(13.0, 560.0))
                .color(theme::ink())
                .w(190.0),
        )
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .h(32.0)
                .px(10.0)
                .radius(8.0)
                .center_y()
                .fill(theme::surface_raised())
                .border(1.0, theme::selection_border())
                .child(
                    text_input(edit, theme::style(12.5, 460.0))
                        .key(key)
                        .label(label)
                        .single_line()
                        .grow(1.0)
                        .color(theme::ink())
                        .placeholder(placeholder, theme::faint())
                        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
                        .on_edit(on_edit)
                        .on_input_key(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
                            if ev.key == Key::Escape {
                                s.handle_settings_escape(tx);
                                true
                            } else {
                                false
                            }
                        })
                        .on_submit(|s: &mut AppState, _tx: &mut Tx| s.apply_eval_settings()),
                ),
        )
}

fn settings_evaluation_tab(s: &AppState) -> El {
    let e = &s.settings.evaluation;
    let ctrl_label = match e.ctrl_enter_action {
        crate::eval::EvalCtrlEnter::Paste => "Paste into app",
        crate::eval::EvalCtrlEnter::PutInSearchBar => "Put in search bar",
    };
    let rows = vec![
        settings_toggle_row(
            "eval-opt-highlight",
            "Syntax highlighting",
            "Colour tokens in the search bar and evaluation card",
            e.syntax_highlighting,
            |s, _| s.toggle_eval_flag("highlight"),
        ),
        settings_toggle_row(
            "eval-opt-color",
            "Colours & WCAG contrast",
            "Parse hex, rgb, hsl, hwb, lab, lch, oklch, named colours and contrast queries",
            e.enable_color_conversion,
            |s, _| s.toggle_eval_flag("color"),
        ),
        settings_toggle_row(
            "eval-opt-weather",
            "Weather (Open-Meteo)",
            "Keyless live weather; bare weather uses your location",
            e.enable_weather,
            |s, _| s.toggle_eval_flag("weather"),
        ),
        settings_toggle_row(
            "eval-opt-travel",
            "Travel time (OSRM)",
            "Keyless driving ETA with Maps action",
            e.enable_travel_time,
            |s, _| s.toggle_eval_flag("travel"),
        ),
        settings_toggle_row(
            "eval-opt-public-ip",
            "Public IP (ipify)",
            "Keyless public IP lookup with Refresh action",
            e.enable_public_ip,
            |s, _| s.toggle_eval_flag("public_ip"),
        ),
        settings_toggle_row(
            "eval-opt-sun",
            "Sunrise, sunset & golden hour (Open-Meteo)",
            "Keyless daylight times; bare sunrise, sunset and golden hour use your location",
            e.enable_sun,
            |s, _| s.toggle_eval_flag("sun"),
        ),
        settings_toggle_row(
            "eval-opt-air",
            "Air quality & UV (Open-Meteo)",
            "Keyless AQI and UV index; bare aqi and uv use your location",
            e.enable_air_quality,
            |s, _| s.toggle_eval_flag("air_quality"),
        ),
        settings_toggle_row(
            "eval-opt-holidays",
            "Public holidays (Nager.Date)",
            "Keyless next bank holiday and holidays <country> lookups",
            e.enable_holidays,
            |s, _| s.toggle_eval_flag("holidays"),
        ),
        settings_toggle_row(
            "eval-opt-dns",
            "DNS lookup (Google DoH)",
            "Keyless dns <domain> and mx <domain> record lookups",
            e.enable_dns,
            |s, _| s.toggle_eval_flag("dns"),
        ),
        row()
            .key("eval-opt-ctrl-enter-row")
            .w_full()
            .min_h(60.0)
            .px(16.0)
            .py(10.0)
            .gap(14.0)
            .radius(10.0)
            .center_y()
            .fill(Color::TRANSPARENT)
            .border(1.0, Color::TRANSPARENT)
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(3.0)
                    .child(
                        text("Ctrl+Enter action")
                            .font(theme::style(13.5, 560.0))
                            .color(theme::ink()),
                    )
                    .child(
                        text("Default secondary action on evaluation results")
                            .font(theme::style(11.5, 450.0).lh(16.0))
                            .color(theme::muted()),
                    ),
            )
            .child(settings_action_button(
                "eval-opt-ctrl-enter",
                ctrl_label,
                false,
                |s: &mut AppState, _tx: &mut Tx| s.toggle_eval_flag("ctrl_enter"),
            )),
        settings_eval_field(
            "eval-rem-base",
            "CSS rem base (px)",
            "16",
            &s.rem_base_draft,
            |s| &mut s.rem_base_draft,
        ),
        settings_eval_field(
            "eval-currency",
            "Default currency",
            format!("Auto ({})", s.locale.currency_code),
            &s.eval_currency_draft,
            |s| &mut s.eval_currency_draft,
        ),
        settings_eval_field(
            "eval-locale",
            "Locale override",
            format!("Auto ({})", s.locale.tag),
            &s.eval_locale_draft,
            |s| &mut s.eval_locale_draft,
        ),
        settings_eval_field(
            "eval-tz",
            "Default time zone",
            "Auto (system time zone)",
            &s.eval_tz_draft,
            |s| &mut s.eval_tz_draft,
        ),
        settings_eval_field(
            "eval-location",
            "Default location",
            "Auto (IP geolocation)",
            &s.eval_location_draft,
            |s| &mut s.eval_location_draft,
        ),
        row()
            .key("eval-actions")
            .w_full()
            .gap(8.0)
            .px(16.0)
            .py(12.0)
            .flex_wrap()
            .child(settings_action_button(
                "eval-save",
                "Save Settings",
                true,
                |s: &mut AppState, _tx: &mut Tx| s.apply_eval_settings(),
            ))
            .child(settings_action_button(
                "eval-refresh-fx",
                "Refresh Rates Now",
                false,
                |s: &mut AppState, tx: &mut Tx| s.force_refresh_currencies(tx),
            ))
            .child(settings_action_button(
                "eval-open-history",
                "View History (90d)",
                false,
                |s: &mut AppState, tx: &mut Tx| {
                    s.open_subview(SubView::EvalHistory, tx);
                },
            )),
    ];
    let inner = col()
        .w_full()
        .gap(0.0)
        .growth(GrowthSpec::default())
        .virtualize(66.0)
        .children(settings_row_blocks("eval", rows));
    col()
        .key("settings-evaluation")
        .w_full()
        .gap(0.0)
        .child(section_label("Features & defaults"))
        .child(settings_card("eval-card", vec![inner]))
}
fn settings_appearance_tab(s: &AppState) -> El {
    use crate::theme::ThemePreset;
    let current = ThemePreset::from_key(&s.settings.theme);
    let light_theme = theme::theme_is_light();
    let mut theme_grid = row().w_full().gap(10.0).flex_wrap();
    for preset in ThemePreset::ALL {
        let key = preset.key();
        theme_grid = theme_grid.child(
            theme_preset_card(preset, current == preset)
                .on_press(move |s: &mut AppState, tx: &mut Tx| s.set_theme_preset(key, tx)),
        );
    }
    col()
        .key("settings-appearance")
        .w_full()
        .gap(0.0)
        .growth(GrowthSpec::default())
        .virtualize(190.0)
        .child(section_label("Theme").key("appearance-label-theme"))
        .child(settings_card(
            "appearance-theme-card",
            vec![
                text("Themes change the full palette: surfaces, borders, text, and highlights. Paper, Blush, and Frutiger Aero are the light themes; Frutiger Aero adds animated water, bubbles, and greenery, while dark themes support Acrylic.")
                    .font(theme::style(12.0, 450.0).lh(17.0))
                    .color(theme::muted())
                    .wrap()
                    .px(16.0)
                    .py(12.0),
                theme_grid.px(16.0).py(12.0),
            ],
        ))
        .child(section_label("Panel").key("appearance-label-panel"))
        .child(settings_card(
            "appearance-panel-card",
            vec![
                settings_toggle_row(
                    "toggle-acrylic-material",
                    "Translucent material (Acrylic)",
                    if light_theme {
                        "Light themes always use a solid tint. Switch to a dark theme to use the Windows 11 popover material."
                    } else {
                        "Use the Windows 11 popover material behind the panel and HUD. Light themes always use a solid tint."
                    },
                    !light_theme && s.settings.acrylic_material,
                    |s, tx| s.toggle_acrylic_material(tx),
                ),
                row()
                    .w_full()
                    .gap(10.0)
                    .px(16.0)
                    .py(12.0)
                    .flex_wrap()
                    .child(appearance_number_field(
                        s,
                        crate::app::AppearanceField::PanelOpacity,
                        "appearance-panel-opacity",
                        "appearance-panel-opacity-input",
                        "Panel opacity",
                    ))
                    .child(appearance_number_field(
                        s,
                        crate::app::AppearanceField::FontScale,
                        "appearance-font-scale",
                        "appearance-font-scale-input",
                        "Font scale",
                    ))
                    .child(settings_action_button(
                        "appearance-defaults",
                        "Defaults",
                        false,
                        |s, tx| s.reset_appearance_sizes(tx),
                    )),
                text("Select a percentage to edit it: typing replaces the whole value, then Enter locks it in. Opacity clamps to 60 to 100% and font scale to 80 to 120%. Defaults restores 92% and 100%.")
                    .font(theme::style(12.0, 450.0).lh(17.0))
                    .color(theme::muted())
                    .wrap()
                    .px(16.0)
                    .py(12.0),
            ],
        ))
}

fn appearance_number_field(
    s: &AppState,
    field: crate::app::AppearanceField,
    key: &'static str,
    input_key: &'static str,
    label: &'static str,
) -> El {
    let draft = match field {
        crate::app::AppearanceField::PanelOpacity => &s.panel_opacity_draft,
        crate::app::AppearanceField::FontScale => &s.font_scale_draft,
    };
    let focused = draft.focused || s.appearance_field_active(field);
    let accent = theme::accent_soft();
    let input = text_input(draft, theme::style(13.0, 660.0))
        .key(input_key)
        .label(format!("{label} percentage"))
        .single_line()
        .w(38.0)
        .h(24.0)
        .align(Align::Center)
        .align_y(Align::Center)
        .color(theme::ink())
        .placeholder("0", theme::faint())
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .select_all_on_focus(true)
        .on_edit(move |s: &mut AppState| match field {
            crate::app::AppearanceField::PanelOpacity => &mut s.panel_opacity_draft,
            crate::app::AppearanceField::FontScale => &mut s.font_scale_draft,
        })
        .on_focus_change(move |s: &mut AppState, focused, tx: &mut Tx| {
            s.appearance_focus_changed(field, focused, tx)
        })
        .on_input_change(move |s: &mut AppState, _tx: &mut Tx| s.appearance_draft_changed(field))
        .on_input_selection(move |s: &mut AppState, _tx: &mut Tx| {
            s.appearance_selection_changed(field)
        })
        .on_input_key(move |s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            s.handle_appearance_number_key(field, ev, tx)
        })
        .on_submit(move |s: &mut AppState, tx: &mut Tx| s.commit_appearance_field(field, tx));
    // Keep the hint slot a fixed width so entering edit mode never shifts the row.
    row()
        .key(key)
        .h(38.0)
        .px(10.0)
        .gap(8.0)
        .center_y()
        .radius(9.0)
        .fill(if focused {
            theme::alpha(theme::accent(), 0.11)
        } else {
            theme::veil(0.045)
        })
        .border(
            if focused { 1.5 } else { 1.0 },
            if focused {
                theme::alpha(theme::accent(), 0.62)
            } else {
                theme::border_soft()
            },
        )
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(crate::ui_icons::icon(
                    "keyboard",
                    14.0,
                    if focused { accent } else { theme::faint() },
                ))
                .child(
                    text(label.to_owned())
                        .font(theme::style(12.5, if focused { 640.0 } else { 560.0 }))
                        .color(theme::ink()),
                ),
        )
        .child(
            row()
                .h(28.0)
                .px(6.0)
                .gap(2.0)
                .center_y()
                .radius(7.0)
                .fill(theme::surface_raised())
                .border(
                    1.0,
                    if focused {
                        theme::alpha(theme::accent(), 0.72)
                    } else {
                        theme::selection_border()
                    },
                )
                .child(input)
                .child(
                    text("%".to_owned())
                        .font(theme::style(11.5, 620.0))
                        .color(if focused { accent } else { theme::muted() }),
                ),
        )
        .child(
            row()
                .w(98.0)
                .h(21.0)
                .px(6.0)
                .gap(4.0)
                .center_y()
                .radius(5.0)
                .fill(if focused {
                    theme::alpha(theme::accent(), 0.14)
                } else {
                    Color::TRANSPARENT
                })
                .border(
                    1.0,
                    if focused {
                        theme::alpha(theme::accent(), 0.32)
                    } else {
                        Color::TRANSPARENT
                    },
                )
                .child(el().w(1.5).h(10.0).radius(0.75).fill(if focused {
                    accent
                } else {
                    theme::faint()
                }))
                .child(
                    text(if focused {
                        "Type to replace"
                    } else {
                        "Click to edit"
                    })
                    .font(theme::style(10.0, 600.0))
                    .color(if focused { accent } else { theme::muted() }),
                ),
        )
}

fn theme_preset_card(preset: crate::theme::ThemePreset, selected: bool) -> El {
    let palette = preset.palette();
    let accent = palette.accent;
    let fill = if selected {
        theme::alpha(accent, 0.12)
    } else {
        theme::veil(0.035)
    };
    let border = if selected {
        theme::alpha(accent, 0.62)
    } else {
        theme::border_soft()
    };
    let hover = if selected {
        theme::alpha(accent, 0.20)
    } else {
        theme::veil(0.08)
    };
    let panel_preview = Color {
        r: palette.panel.r,
        g: palette.panel.g,
        b: palette.panel.b,
        a: 1.0,
    };
    col()
        .key(format!("appearance-theme-{}", preset.key()))
        .role("button")
        .label(format!(
            "{} theme{}",
            preset.label(),
            if preset.is_light() { " (light)" } else { "" }
        ))
        .a11y_selected(selected)
        .focusable(true)
        .w(115.0)
        .padding(10.0)
        .gap(6.0)
        .radius(11.0)
        .fill(fill)
        .border(1.0, border)
        .hover_fill(hover)
        .focus_border(theme::alpha(theme::accent(), 0.72))
        .motion(spring_or_none(theme::CARD_MOTION))
        .child(
            row()
                .w_full()
                .h(34.0)
                .padding(6.0)
                .gap(6.0)
                .center_y()
                .radius(8.0)
                .fill(panel_preview)
                .border(1.0, palette.border_soft)
                .child(el().size(10.0, 10.0).radius(5.0).fill(accent))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(3.0)
                        .child(
                            el().w_full()
                                .h(3.0)
                                .radius(1.5)
                                .fill(theme::alpha(palette.ink, 0.85)),
                        )
                        .child(
                            el().w_full()
                                .h(3.0)
                                .radius(1.5)
                                .fill(theme::alpha(palette.muted, 0.75)),
                        ),
                ),
        )
        .child(
            text(preset.label())
                .font(theme::style(12.5, 650.0))
                .color(if selected {
                    theme::accent_soft()
                } else {
                    theme::ink()
                }),
        )
        .child(
            text(preset.description())
                .font(theme::style(10.0, 450.0).lh(13.0))
                .color(theme::muted())
                .wrap(),
        )
}

const APPLICATIONS_ROW_HEIGHT: f32 = 64.0;
const APPLICATIONS_SEPARATOR_HEIGHT: f32 = 1.0;

fn applications_separator() -> El {
    row().w_full().px(16.0).child(
        el().w_full()
            .h(APPLICATIONS_SEPARATOR_HEIGHT)
            .fill(theme::border_faint()),
    )
}

fn application_control_button(key: String, label: String, width: f32, active: bool) -> El {
    row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .h(34.0)
        .w(width)
        .px(12.0)
        .radius(9.0)
        .shrink_by(0.0)
        .center()
        .fill(if active {
            theme::alpha(theme::accent(), 0.12)
        } else {
            theme::veil(0.035)
        })
        .border(
            1.0,
            if active {
                theme::alpha(theme::accent(), 0.38)
            } else {
                theme::selection_border()
            },
        )
        .hover_fill(if active {
            theme::alpha(theme::accent(), 0.20)
        } else {
            theme::veil(0.10)
        })
        .focus_fill(theme::alpha(theme::accent(), 0.16))
        .focus_border(theme::alpha(theme::accent(), 0.72))
        .no_focus_ring()
        .motion(spring_or_none(theme::CARD_MOTION))
        .child(
            text(label)
                .font(theme::style(12.5, 600.0))
                .color(if active {
                    theme::accent_soft()
                } else {
                    theme::ink()
                })
                .truncate(),
        )
}

fn application_icon(s: &AppState, app: &crate::model::AppEntry) -> El {
    let pixels = s
        .icons
        .get(&app.id)
        .or_else(|| app.icon_key.as_deref().and_then(|key| s.icons.get(key)));
    if let Some(pixels) = pixels {
        el().key(crate::model::application_control_key("icon", &app.id))
            .size(36.0, 36.0)
            .radius(9.0)
            .pixels(pixels)
    } else {
        row()
            .key(crate::model::application_control_key("icon", &app.id))
            .size(36.0, 36.0)
            .radius(9.0)
            .center()
            .fill(theme::tile_color(&app.id))
            .child(
                text(theme::monogram(&app.name))
                    .font(theme::style(12.5, 720.0))
                    .color(theme::ink()),
            )
    }
}

fn applications_row(s: &AppState, app: &crate::model::AppEntry) -> El {
    let enabled = !s.local.is_hidden(&app.id);
    let alias = s.local.alias_for(&app.id).map(str::to_owned);
    let alias_label = alias.clone().unwrap_or_else(|| "Add Alias".to_owned());
    let alias_active = alias.is_some();
    let alias_id = app.id.clone();
    let alias_name = app.name.clone();
    let alias_key = crate::model::application_control_key("alias", &app.id);

    let chord = s
        .local
        .app_hotkeys
        .get(&app.id)
        .map(String::as_str)
        .unwrap_or("");
    let target = crate::model::HotkeyTarget::Entry(app.id.clone());
    let recording = s.recording_hotkey.as_ref() == Some(&target);
    let hotkey_label = if recording {
        "Press keys...".to_owned()
    } else if chord.is_empty() {
        "Record Hotkey".to_owned()
    } else {
        crate::config::hotkey_label(chord)
    };
    let record_key = format!("{}-record", crate::model::entry_hotkey_key(&app.id));
    let clear_key = format!("{}-clear", crate::model::entry_hotkey_key(&app.id));
    let record_target = target.clone();
    let mut hotkey_controls = row().gap(6.0).center_y().child(
        application_control_button(
            record_key,
            hotkey_label,
            132.0,
            !chord.is_empty() || recording,
        )
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if s.recording_hotkey.as_ref() == Some(&record_target) {
                s.cancel_recording_hotkey(tx);
            } else {
                s.start_recording_hotkey(record_target.clone(), tx);
            }
        }),
    );
    if !chord.is_empty() && !recording {
        let clear_target = target.clone();
        hotkey_controls = hotkey_controls.child(
            row()
                .key(clear_key)
                .role("button")
                .label(format!("Clear hotkey for {}", app.name))
                .focusable(true)
                .size(28.0, 30.0)
                .radius(8.0)
                .center()
                .fill(Color::TRANSPARENT)
                .border(1.0, Color::TRANSPARENT)
                .hover_fill(theme::alpha(theme::rose(), 0.16))
                .focus_fill(theme::alpha(theme::rose(), 0.18))
                .focus_border(theme::alpha(theme::rose(), 0.58))
                .no_focus_ring()
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.clear_recorded_hotkey(clear_target.clone(), tx);
                })
                .child(
                    text("×")
                        .font(theme::style(13.0, 650.0))
                        .color(theme::muted()),
                ),
        );
    }

    let enable_key = crate::model::application_control_key("enable", &app.id);
    let enable_id = app.id.clone();
    let checkbox = row()
        .key(enable_key)
        .role("checkbox")
        .label(format!("Show {} in Runecall search", app.name))
        .checked(enabled)
        .focusable(true)
        .size(26.0, 26.0)
        .radius(7.0)
        .center()
        .fill(if enabled {
            theme::green()
        } else {
            Color::TRANSPARENT
        })
        .border(
            1.0,
            if enabled {
                theme::green()
            } else {
                theme::selection_border()
            },
        )
        .hover_fill(if enabled {
            theme::alpha(theme::green(), 0.85)
        } else {
            theme::veil(0.08)
        })
        .focus_border(theme::alpha(theme::accent(), 0.74))
        .no_focus_ring()
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            let next = s.local.is_hidden(&enable_id);
            s.set_app_enabled(&enable_id, next, tx);
        });
    let checkbox = if enabled {
        checkbox.child(text("✓").font(theme::style(12.0, 760.0)).color(
            if theme::theme_is_light() {
                Color::WHITE
            } else {
                theme::surface_raised()
            },
        ))
    } else {
        checkbox
    };

    row()
        .key(crate::model::application_control_key("row", &app.id))
        .role("listitem")
        .w_full()
        .h(APPLICATIONS_ROW_HEIGHT)
        .px(14.0)
        .py(10.0)
        .gap(10.0)
        .center_y()
        .opacity(if enabled { 1.0 } else { 0.58 })
        .child(application_icon(s, app))
        .child(
            text(app.name.clone())
                .font(theme::style(13.5, 600.0))
                .color(if enabled {
                    theme::ink()
                } else {
                    theme::muted()
                })
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(
            application_control_button(alias_key, alias_label, 112.0, alias_active).on_press(
                move |s: &mut AppState, tx: &mut Tx| {
                    s.open_alias_modal(alias_id.clone(), alias_name.clone(), tx);
                },
            ),
        )
        .child(hotkey_controls)
        .child(checkbox)
}

fn settings_applications_tab(s: &AppState) -> El {
    #[cfg(debug_assertions)]
    s.debug_assert_applications_cache_current();
    let search_input = text_input(&s.applications_filter, theme::style(13.5, 480.0))
        .key("applications-search")
        .label("Search applications")
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(theme::ink())
        .placeholder("Search applications...", theme::muted())
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(|s: &mut AppState| &mut s.applications_filter)
        .on_input_change(|s: &mut AppState, tx: &mut Tx| {
            s.applications_filter_changed();
            s.reset_settings_scroll();
            tx.scroll_to_instant("settings-scroll", 0.0, 0.0);
        });
    let search_row = row()
        .key("applications-search-row")
        .w_full()
        .h(56.0)
        .px(14.0)
        .gap(10.0)
        .center_y()
        .child(crate::ui_icons::icon("search", 15.0, theme::muted()))
        .child(search_input);

    let indices = s.applications_visible_indices();
    let mut card = col()
        .key("applications-card")
        .w_full()
        .padding(8.0)
        .gap(0.0)
        .radius(15.0)
        .fill(theme::settings_card_fill())
        .border(1.0, theme::settings_card_border())
        .child(search_row);
    if s.catalog.apps.is_empty() && s.apps_loading {
        card = card.child(applications_separator()).child(
            text("Loading installed applications...")
                .font(theme::style(12.5, 480.0))
                .color(theme::muted())
                .padding(16.0),
        );
    } else if indices.is_empty() {
        let message = if s.catalog.apps.is_empty() {
            "No installed applications found.".to_owned()
        } else {
            format!(
                "No applications match \"{}\".",
                s.applications_filter.text.trim()
            )
        };
        card = card.child(applications_separator()).child(
            text(message)
                .font(theme::style(12.5, 480.0))
                .color(theme::muted())
                .padding(16.0),
        );
    } else {
        let count = indices.len();
        let list = col()
            .key("applications-list")
            .w_full()
            .gap(0.0)
            .growth(GrowthSpec::default())
            .virtual_rows(
                count,
                APPLICATIONS_ROW_HEIGHT + APPLICATIONS_SEPARATOR_HEIGHT,
                |s: &AppState, i| {
                    let key = s
                        .applications_visible
                        .get(i)
                        .and_then(|&app_index| s.catalog.apps.get(app_index))
                        .map(|app| crate::model::application_control_key("row", &app.id))
                        .unwrap_or_else(|| format!("applications-row-missing-{i}"));
                    Cow::Owned(key)
                },
                move |s: &AppState, i| {
                    let Some(&app_index) = s.applications_visible.get(i) else {
                        return el().w_full().h(APPLICATIONS_ROW_HEIGHT);
                    };
                    let Some(app) = s.catalog.apps.get(app_index) else {
                        return el().w_full().h(APPLICATIONS_ROW_HEIGHT);
                    };
                    let mut cell = col().w_full().gap(0.0).child(applications_row(s, app));
                    if i + 1 < count {
                        cell = cell.child(applications_separator());
                    }
                    cell
                },
            )
            .virtual_row_heights(move |_s: &AppState, i| {
                if i + 1 < count {
                    APPLICATIONS_ROW_HEIGHT + APPLICATIONS_SEPARATOR_HEIGHT
                } else {
                    APPLICATIONS_ROW_HEIGHT
                }
            });
        card = card.child(applications_separator()).child(list);
    }

    let mut page = col()
        .key("settings-applications")
        .w_full()
        .gap(0.0)
        .child(card);
    for issue in &s.entry_hotkey_issues {
        page = page.child(
            text(issue.clone())
                .font(theme::style(11.5, 480.0))
                .color(theme::warning_text())
                .px(16.0)
                .pt(8.0)
                .wrap(),
        );
    }
    page
}

fn settings_hotkeys_tab(s: &AppState) -> El {
    let global = settings_card(
        "hotkeys-global-card",
        vec![
            settings_hotkey_row(
                s,
                "hotkey-main",
                crate::model::HotkeyTarget::Main,
                "Toggle Runecall",
                "Global shortcut to summon or hide the launcher.",
                &s.settings.hotkey,
            ),
            settings_hotkey_row(
                s,
                "hotkey-clipboard",
                crate::model::HotkeyTarget::Clipboard,
                "Clipboard History",
                "Optional shortcut that opens straight into clipboard history.",
                &s.settings.clipboard_hotkey,
            ),
        ],
    );

    let tool_rows: Vec<El> = [
        (Scope::Files, "Files", "Summon or hide the Files view."),
        (
            Scope::Windows,
            "Switch Windows",
            "Summon or hide the open windows switcher.",
        ),
        (
            Scope::Emoji,
            "Emoji & Symbols",
            "Summon or hide emoji and symbols.",
        ),
        (
            Scope::System,
            "System & Controls",
            "Summon or hide system controls.",
        ),
        (
            Scope::Commands,
            "Commands & Snippets",
            "Summon or hide commands and snippets.",
        ),
    ]
    .into_iter()
    .map(|(scope, label, subtitle)| {
        let entry_id = crate::plugins::view_entry_id(scope);
        let chord = s
            .local
            .tool_hotkeys
            .get(scope.key())
            .map(String::as_str)
            .unwrap_or("");
        settings_hotkey_row(
            s,
            crate::model::entry_hotkey_key(&entry_id),
            crate::model::HotkeyTarget::Entry(entry_id),
            label,
            subtitle,
            chord,
        )
    })
    .collect();

    let mut entries = Vec::new();
    for command in &s.catalog.commands {
        let kind = if command.quicklink.is_some() {
            "Quicklink"
        } else {
            "Command"
        };
        let target = crate::model::HotkeyTarget::Entry(command.id.clone());
        entries.push(settings_hotkey_row(
            s,
            crate::model::entry_hotkey_key(&command.id),
            target,
            &command.name,
            &format!("{kind} · managed in Commands & Snippets"),
            &command.hotkey,
        ));
    }
    for snippet in &s.catalog.snippets {
        let target = crate::model::HotkeyTarget::Entry(snippet.id.clone());
        entries.push(settings_hotkey_row(
            s,
            crate::model::entry_hotkey_key(&snippet.id),
            target,
            &snippet.name,
            "Snippet · managed in Commands & Snippets",
            &snippet.hotkey,
        ));
    }
    let entries = if entries.is_empty() {
        vec![
            text("No commands, quicklinks, or snippets yet. Add one in Commands & Snippets to assign a hotkey.")
                .font(theme::style(12.5, 480.0).lh(17.0))
                .color(theme::muted())
                .wrap()
                .px(16.0)
                .py(12.0),
        ]
    } else {
        entries
    };

    let mut app_entries = Vec::new();
    for app in &s.catalog.apps {
        let Some(chord) = s.local.app_hotkeys.get(&app.id) else {
            continue;
        };
        if chord.trim().is_empty() {
            continue;
        }
        let target = crate::model::HotkeyTarget::Entry(app.id.clone());
        app_entries.push(settings_hotkey_row(
            s,
            crate::model::entry_hotkey_key(&app.id),
            target,
            &app.name,
            "Application · managed in Applications",
            chord,
        ));
    }
    let mut out = col()
        .key("settings-hotkeys")
        .w_full()
        .gap(0.0)
        .growth(GrowthSpec::default())
        .child(section_label("Global hotkeys").key("hotkeys-label-global"))
        .child(global)
        .child(section_label("Tools & Views").key("hotkeys-label-tools"))
        .child(settings_card("hotkeys-tools-card", tool_rows))
        .child(section_label("Section aliases").key("hotkeys-label-keywords"))
        .child(settings_card(
            "hotkeys-keywords-card",
            settings_keyword_rows(s),
        ))
        .child(section_label("App aliases").key("hotkeys-label-aliases"))
        .child(settings_card(
            "hotkeys-aliases-card",
            vec![
                row()
                    .key("hotkeys-app-aliases-open")
                    .role("button")
                    .label("Open Applications to change app aliases")
                    .focusable(true)
                    .w_full()
                    .min_h(58.0)
                    .px(16.0)
                    .py(10.0)
                    .gap(12.0)
                    .radius(9.0)
                    .center_y()
                    .hover_fill(theme::veil(0.045))
                    .focus_fill(theme::alpha(theme::accent(), 0.10))
                    .focus_border(theme::alpha(theme::accent(), 0.50))
                    .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.42))
                    .on_press(|s: &mut AppState, tx: &mut Tx| {
                        s.open_settings_tab(crate::model::SettingsTab::Applications, tx)
                    })
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text("Change app aliases in Applications")
                                    .font(theme::style(13.5, 540.0))
                                    .color(theme::ink())
                                    .truncate(),
                            )
                            .child(
                                text("Edit shortcuts and search names for installed apps.")
                                    .font(theme::style(11.5, 450.0).lh(16.0))
                                    .color(theme::muted())
                                    .wrap(),
                            ),
                    )
                    .child(
                        text("Open Applications →")
                            .font(theme::style(11.5, 600.0))
                            .color(theme::accent_soft()),
                    ),
            ],
        ))
        .child(section_label("Plugin hotkeys & keywords").key("hotkeys-label-plugins"))
        .child(settings_card(
            "hotkeys-plugins-card",
            vec![
                row()
                    .key("hotkeys-plugins-open")
                    .role("button")
                    .label("Open Plugins to change plugin hotkeys and keywords")
                    .focusable(true)
                    .w_full()
                    .min_h(58.0)
                    .px(16.0)
                    .py(10.0)
                    .gap(12.0)
                    .radius(9.0)
                    .center_y()
                    .hover_fill(theme::veil(0.045))
                    .focus_fill(theme::alpha(theme::accent(), 0.10))
                    .focus_border(theme::alpha(theme::accent(), 0.50))
                    .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.42))
                    .on_press(|s: &mut AppState, tx: &mut Tx| {
                        s.open_installed_plugins(tx)
                    })
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text("Change plugin hotkeys in Plugins")
                                    .font(theme::style(13.5, 540.0))
                                    .color(theme::ink())
                                    .truncate(),
                            )
                            .child(
                                text("Edit summon shortcuts and search keywords for installed plugins.")
                                    .font(theme::style(11.5, 450.0).lh(16.0))
                                    .color(theme::muted())
                                    .wrap(),
                            ),
                    )
                    .child(
                        text("Open Plugins →")
                            .font(theme::style(11.5, 600.0))
                            .color(theme::accent_soft()),
                    ),
            ],
        ))
        .child(section_label("Commands, quicklinks & snippets").key("hotkeys-label-entries"))
        .child(settings_card("hotkeys-entries-card", entries));
    if !app_entries.is_empty() {
        out = out
            .child(section_label("Applications").key("hotkeys-label-apps"))
            .child(settings_card("hotkeys-apps-card", app_entries));
    }
    out
}

fn settings_general_tab(s: &AppState) -> El {
    let reload_button = settings_action_button(
        "settings-reload",
        "Reload apps & commands",
        false,
        |s: &mut AppState, tx: &mut Tx| s.reload_catalog(tx),
    );
    let update_label = if s.update_installing {
        "Installing..."
    } else if s.update_checking {
        "Checking..."
    } else {
        "Check for updates"
    };
    let update_button = settings_action_button(
        "settings-check-updates",
        update_label,
        false,
        |s: &mut AppState, tx: &mut Tx| s.check_for_updates(tx),
    );

    let mut actions = row()
        .w_full()
        .gap(10.0)
        .px(16.0)
        .py(12.0)
        .flex_wrap()
        .child(reload_button)
        .child(update_button)
        .child(settings_action_button(
            "settings-export",
            "Export…",
            false,
            |s: &mut AppState, tx: &mut Tx| {
                s.open_backup_modal(crate::model::BackupMode::Export, tx)
            },
        ))
        .child(settings_action_button(
            "settings-import",
            "Import…",
            false,
            |s: &mut AppState, tx: &mut Tx| {
                s.open_backup_modal(crate::model::BackupMode::Import, tx)
            },
        ));
    if !s.clipboard.is_empty() {
        actions = actions.child(settings_action_button(
            "settings-clear-clipboard",
            "Clear clipboard…",
            false,
            |s: &mut AppState, tx: &mut Tx| s.open_clear_modal(tx),
        ));
    }

    col()
        .key("settings-general")
        .w_full()
        .gap(0.0)
        .growth(GrowthSpec::default())
        .virtualize(140.0)
        .child(section_label("Startup & clipboard").key("general-label-startup"))
        .child(settings_card(
            "general-startup-card",
            vec![
                settings_toggle_row(
                    "toggle-startup",
                    if cfg!(target_os = "linux") {
                        "Start on sign-in"
                    } else {
                        "Start with Windows"
                    },
                    "Launch Runecall automatically in the tray when you sign in.",
                    s.startup_enabled,
                    |s, _tx| s.toggle_startup(),
                ),
                settings_toggle_row(
                    "toggle-clipboard",
                    "Record clipboard history",
                    "Capture copied text, links, colours, and images locally.",
                    !s.paused,
                    |s, tx| s.toggle_clipboard(tx),
                ),
            ],
        ))
        .child(section_label("Search & capture").key("general-label-search"))
        .child(settings_card(
            "general-search-card",
            vec![
                settings_toggle_row(
                    "toggle-ocr-images",
                    "Text from copied images",
                    "Read text in copied screenshots and images locally so you can search it and copy it from the image preview.",
                    s.settings.ocr_images,
                    |s, _tx| s.toggle_ocr_images(),
                ),
                settings_toggle_row(
                    "toggle-noise",
                    if cfg!(target_os = "linux") {
                        "Include launcher tools & noise"
                    } else {
                        "Include Start Menu tools & noise"
                    },
                    "Show VS prompts, admin tools, docs, and URL shortcuts by default.",
                    s.settings.include_start_menu_noise,
                    |s, _tx| s.toggle_include_noise(),
                ),
                settings_toggle_row(
                    "toggle-web-fallback",
                    "Web search in results",
                    "Show a web search row using your browser's default engine (also via \"web \").",
                    s.settings.web_fallback,
                    |s, _tx| s.toggle_web_fallback(),
                ),
                settings_toggle_row(
                    "toggle-run-fallback",
                    "Run command fallback",
                    "Offer a Run “…” row (executes only when explicitly selected).",
                    s.settings.run_command_fallback,
                    |s, _tx| s.toggle_run_command_fallback(),
                ),
            ],
        ))
        .child(section_label("Window & updates").key("general-label-window"))
        .child(settings_card(
            "general-window-card",
            vec![
                settings_toggle_row(
                    "toggle-close-on-focus-loss",
                    "Close on focus loss",
                    "Hide Runecall automatically when another window takes focus.",
                    s.settings.close_on_focus_loss,
                    |s, _tx| s.toggle_close_on_focus_loss(),
                ),
                settings_toggle_row(
                    "toggle-reduced-motion",
                    "Reduced motion",
                    "Remove typing, list, and panel animations.",
                    s.settings.reduced_motion,
                    |s, tx| s.toggle_reduced_motion(tx),
                ),
                settings_toggle_row(
                    "toggle-auto-update",
                    "Auto-update on startup",
                    "Check GitHub Releases on boot and install newer versions automatically.",
                    s.settings.auto_update,
                    |s, _tx| s.toggle_auto_update(),
                ),
            ],
        ))
        .child(section_label("Maintenance").key("general-label-maintenance"))
        .child(settings_card(
            "general-actions-card",
            vec![
                actions,
                text(
                    s.update_status
                        .clone()
                        .unwrap_or_else(|| format!("Runecall v{}", crate::model::APP_VERSION)),
                )
                .font(theme::style(12.0, 480.0))
                .color(theme::muted())
                .px(16.0)
                .py(12.0),
            ],
        ))
}

fn guide_example_tile(index: usize, example: &'static str, desc: &'static str) -> El {
    col()
        .key(format!("guide-example-{index}"))
        .role("button")
        .label(format!("Try {example} ({desc})"))
        .focusable(true)
        .grow(1.0)
        .min_w(0.0)
        .min_h(58.0)
        .px(16.0)
        .py(10.0)
        .gap(2.0)
        .justify_center()
        .fill(Color::TRANSPARENT)
        .border(1.0, Color::TRANSPARENT)
        .hover_fill(theme::veil(0.05))
        .focus_fill(theme::alpha(theme::accent(), 0.10))
        .focus_border(theme::alpha(theme::accent(), 0.50))
        .no_focus_ring()
        .on_press(move |s: &mut AppState, tx: &mut Tx| s.apply_query_prefix(example, tx))
        .child(
            text(example)
                .font(theme::style(11.5, 620.0))
                .color(theme::accent_soft()),
        )
        .child(
            text(desc)
                .font(theme::style(10.5, 480.0))
                .color(theme::faint())
                .wrap(),
        )
}

fn guide_example_grid(
    key: &'static str,
    start_index: usize,
    examples: &[(&'static str, &'static str)],
) -> El {
    let rows = examples
        .chunks(2)
        .enumerate()
        .map(|(row_index, chunk)| {
            let first = guide_example_tile(start_index + row_index * 2, chunk[0].0, chunk[0].1);
            let mut row_el = row().w_full().gap(0.0).center_y().child(first);
            if let Some(&(example, desc)) = chunk.get(1) {
                row_el = row_el
                    .child(el().w(1.0).h(36.0).fill(theme::border_faint()))
                    .child(guide_example_tile(
                        start_index + row_index * 2 + 1,
                        example,
                        desc,
                    ));
            } else {
                row_el = row_el.child(el().grow(1.0).min_w(0.0));
            }
            row_el
        })
        .collect();
    settings_card(key, rows)
}

fn settings_guide_tab(s: &AppState) -> El {
    let hotkey = crate::config::hotkey_label(&s.settings.hotkey);
    let hotkey = if hotkey.is_empty() {
        "Alt+Space".to_owned()
    } else {
        hotkey
    };
    let shortcut_rows = vec![
        guide_key_row(&hotkey, "Toggle Runecall"),
        guide_key_row("↑↓ / Ctrl+N/P", "Move selection"),
        guide_key_row("Enter", "Open, switch, or paste the selected item"),
        guide_key_row("Alt+1..9", "Open the 1st to 9th result directly"),
        guide_key_row("Ctrl+Enter", "Copy only (no paste)"),
        guide_key_row("Ctrl+Space", "Select multiple files"),
        guide_key_row("Enter / Esc", "Confirm or cancel a dialogue"),
        guide_key_row("→ / Ctrl+K", "Open Actions and type to filter"),
        guide_key_row(
            "Keywords",
            "Type app, cb, win, em, sys, or cmd then Space to open a view",
        ),
        guide_key_row("Tab / Shift+Tab", "Switch controls and dialogue buttons"),
        guide_key_row("↑↓ / ←→", "Move between controls"),
        guide_key_row("Enter / Space", "Toggle or activate"),
        guide_key_row(
            "Ctrl+Tab / Ctrl+Shift+Tab",
            "Next / previous Settings section; open folder / parent folder",
        ),
        guide_key_row(
            "Alt+Up / Alt+Left / Alt+Right",
            "Path parent / Back / Forward",
        ),
        guide_key_row("Alt+Up / Alt+Down", "Previous / next section in results"),
        guide_key_row("Ctrl+T", "Filter clipboard type or emoji category"),
        guide_key_row("Ctrl+Y", "Filter emoji skin tone"),
        guide_key_row("Ctrl+Del", "Delete clipboard item"),
        guide_key_row("Ctrl+Shift+N", "New folder"),
        guide_key_row("Ctrl+Alt+N", "New file"),
        guide_key_row("Ctrl+,", "Open Settings"),
        guide_key_row("Ctrl+/", "Open the Settings Guide"),
        guide_key_row("Esc", "Back, close a panel, or hide Runecall"),
    ];

    let scope_row = |scope: Scope, desc: &'static str| {
        let keyword = crate::model::view_keyword_for(scope, &s.local.view_keywords);
        guide_alias_row(format!("{keyword} "), &keyword, desc)
    };
    let alias_rows = vec![
        scope_row(Scope::Clipboard, "Open Clipboard History"),
        scope_row(Scope::Files, "Open Files"),
        scope_row(Scope::Windows, "Open Switch Windows"),
        scope_row(
            Scope::Emoji,
            "Open Emoji & Symbols (Enter copies to clipboard)",
        ),
        scope_row(
            Scope::System,
            "Open System & Controls (all system commands & window snapping)",
        ),
        scope_row(Scope::Commands, "Open Commands & Snippets"),
        scope_row(Scope::Applications, "Open Applications"),
        guide_alias_row("snip ".to_owned(), "snip", "Filter to snippets only"),
        guide_alias_row(
            "calc ".to_owned(),
            "calc",
            "Browse recent calculator & converter history",
        ),
        guide_alias_row(
            "web ".to_owned(),
            "web",
            "Search the web in your default browser (also g / search)",
        ),
    ];
    let calculator_examples = [
        ("=2+2", "Explicit calc"),
        ("10 km to mi", "Unit convert"),
        ("100 usd to gbp", "Currency"),
        ("#7c88ff to rgb", "Colour convert"),
        ("14:30 utc to jst", "Time zone"),
        ("now to unix", "Timestamp"),
    ];
    let tool_examples = [
        ("timer 15m tea", "Timer"),
        ("brightness", "Brightness"),
        ("volume 30", "Volume"),
        ("output devices", "Audio devices"),
        ("now playing", "Media"),
        ("screenshot text", "Text from Screen"),
        ("pick colour", "Eyedropper"),
        ("all colours", "Colour palette"),
        ("gen", "Generators"),
    ];
    let replay_row = row()
        .key("guide-replay-onboarding")
        .role("button")
        .label("Replay the welcome tour")
        .focusable(true)
        .w_full()
        .min_h(58.0)
        .px(16.0)
        .py(10.0)
        .gap(12.0)
        .radius(9.0)
        .center_y()
        .hover_fill(theme::veil(0.045))
        .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.42))
        .on_press(|s: &mut AppState, tx: &mut Tx| s.replay_onboarding(tx))
        .child(crate::ui_icons::icon(
            "book-open",
            18.0,
            theme::accent_soft(),
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text("Replay welcome tour")
                        .font(theme::style(13.5, 540.0))
                        .color(theme::ink())
                        .truncate(),
                )
                .child(
                    text("Walk through the eight-slide Runecall tour again.")
                        .font(theme::style(11.5, 450.0).lh(16.0))
                        .color(theme::muted())
                        .wrap(),
                ),
        )
        .child(
            text("Open tour →")
                .font(theme::style(11.5, 600.0))
                .color(theme::accent_soft()),
        );
    let aliases_heading = row()
        .key("guide-label-aliases")
        .w_full()
        .gap(8.0)
        .pt(22.0)
        .pb(8.0)
        .px(2.0)
        .center_y()
        .child(
            text("View & section aliases (Enter to try)")
                .font(theme::style(13.5, 650.0))
                .color(theme::ink())
                .grow(1.0),
        )
        .child(settings_action_button(
            "guide-open-hotkeys",
            "Edit aliases & hotkeys",
            false,
            |s: &mut AppState, tx: &mut Tx| {
                s.open_settings_tab(crate::model::SettingsTab::Hotkeys, tx)
            },
        ));
    let inner = col()
        .w_full()
        .gap(1.0)
        .growth(GrowthSpec::default())
        .virtualize(80.0)
        .child(section_label("Getting started").key("guide-label-getting-started"))
        .child(settings_card("guide-replay-card", vec![replay_row]))
        .child(aliases_heading)
        .child(settings_card("guide-aliases-card", alias_rows))
        .child(section_label("Keyboard shortcuts").key("guide-label-shortcuts"))
        .child(settings_card("guide-keyboard-card", shortcut_rows))
        .child(
            section_label("Calculator & converters (Enter to try)").key("guide-label-calculators"),
        )
        .child(guide_example_grid(
            "guide-examples-calculators-card",
            0,
            &calculator_examples,
        ))
        .child(section_label("Quick commands & tools (Enter to try)").key("guide-label-tools"))
        .child(guide_example_grid(
            "guide-examples-tools-card",
            6,
            &tool_examples,
        ));
    col().key("settings-guide").w_full().child(inner)
}

fn lib_input_box(
    key: &'static str,
    label: &'static str,
    placeholder: &'static str,
    edit: &rune::TextEdit,
    accessor: fn(&mut AppState) -> &mut rune::TextEdit,
) -> El {
    let input = text_input(edit, theme::style(13.5, 480.0))
        .key(key)
        .label(label)
        .single_line()
        .w_full()
        .color(theme::ink())
        .placeholder(placeholder, theme::muted())
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(accessor)
        .on_input_key(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            if ev.key == Key::Escape {
                s.set_lib_mode(crate::app::LibAddMode::None, tx);
                true
            } else {
                false
            }
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.submit_library_form(tx));
    col()
        .w_full()
        .gap(4.0)
        .child(
            text(label)
                .font(theme::style(10.5, 620.0))
                .color(theme::faint()),
        )
        .child(
            row()
                .w_full()
                .h(36.0)
                .px(11.0)
                .radius(9.0)
                .center_y()
                .fill(theme::inset_tint())
                .border(1.0, theme::border_soft())
                .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.52))
                .child(input),
        )
}

pub(crate) fn file_drive_key(root: &std::path::Path) -> String {
    let raw = root.to_string_lossy();
    let mut label: String = raw
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase())
        .collect();
    if label.is_empty() {
        label.push_str("root");
    }
    format!("files-drive-{label}")
}

fn file_drive_row(s: &AppState, root: &std::path::Path) -> El {
    let enabled = crate::file_index::drive_enabled(&s.settings, root);
    let title = root.display().to_string();
    let subtitle = if root == std::path::Path::new("/") {
        "Root filesystem"
    } else {
        "Local drive"
    };
    let root_for_press = root.to_path_buf();
    row()
        .key(file_drive_key(root))
        .role("switch")
        .label(format!(
            "{title} drive, {}",
            if enabled { "on" } else { "off" }
        ))
        .focusable(true)
        .w_full()
        .min_h(60.0)
        .px(16.0)
        .py(10.0)
        .gap(14.0)
        .radius(10.0)
        .center_y()
        .fill(Color::TRANSPARENT)
        .border(1.0, Color::TRANSPARENT)
        .hover_fill(theme::veil(0.045))
        .focus_fill(theme::alpha(theme::accent(), 0.10))
        .focus_border(theme::alpha(theme::accent(), 0.50))
        .no_focus_ring()
        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
            s.toggle_file_search_drive(&root_for_press);
        })
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    text(title)
                        .font(theme::style(13.5, 560.0))
                        .color(theme::ink()),
                )
                .child(
                    text(subtitle)
                        .font(theme::style(11.5, 450.0))
                        .color(theme::muted()),
                ),
        )
        .child(
            row()
                .h(26.0)
                .px(10.0)
                .radius(7.0)
                .center()
                .fill(if enabled {
                    theme::alpha(theme::prompt_green(), 0.16)
                } else {
                    theme::surface_raised()
                })
                .border(
                    1.0,
                    if enabled {
                        theme::alpha(theme::prompt_green(), 0.42)
                    } else {
                        theme::border_soft()
                    },
                )
                .child(
                    text(if enabled { "On" } else { "Off" })
                        .font(theme::style(11.0, 660.0))
                        .color(if enabled {
                            theme::green_soft()
                        } else {
                            theme::muted()
                        }),
                ),
        )
}

fn files_index_progress_card(s: &AppState) -> El {
    let title = if s.file_privileged_loading && !s.files_loading {
        "Indexing privileged routes..."
    } else if s.files.is_empty() {
        "Indexing files..."
    } else {
        "Refreshing file index..."
    };
    let count = if s.file_privileged_loading && !s.files_loading {
        format!(
            "Waiting for administrator approval · {} files indexed so far",
            crate::model::format_count(s.files.len())
        )
    } else {
        // Keep the regular progress counters for background indexing.
        format!(
            "{} files · {} folders scanned",
            crate::model::format_count(s.file_scan_files_found),
            crate::model::format_count(s.file_scan_dirs_scanned)
        )
    };
    settings_card(
        "files-progress-card",
        vec![
            col()
                .w_full()
                .gap(10.0)
                .px(16.0)
                .py(8.0)
                .child(
                    row()
                        .w_full()
                        .gap(10.0)
                        .center_y()
                        .child(
                            text(title)
                                .font(theme::style(13.5, 560.0))
                                .color(theme::ink())
                                .grow(1.0)
                                .min_w(0.0)
                                .truncate(),
                        )
                        .child(
                            text(count)
                                .font(theme::style(11.5, 460.0))
                                .color(theme::muted()),
                        ),
                )
                .child(
                    row()
                        .key("files-index-progress")
                        .role("progressbar")
                        .label("File indexing progress")
                        .w_full()
                        .h(6.0)
                        .radius(3.0)
                        .clip_rounded(3.0)
                        .fill(theme::veil(0.08))
                        .child(
                            el().key("files-index-progress-bar")
                                .w_full()
                                .h_full()
                                .radius(3.0)
                                .fill(theme::accent())
                                .live_w_frac(&s.file_scan_progress),
                        ),
                ),
        ],
    )
}

fn files_privileged_card(s: &AppState) -> El {
    let routes = &s.file_privileged_routes;
    let status = if s.file_privileged_loading {
        "Waiting for administrator approval and scanning protected folders...".to_owned()
    } else if routes.is_empty() {
        "No administrator or sudo folders were skipped in the last scan.".to_owned()
    } else {
        let preview: Vec<String> = routes
            .iter()
            .take(3)
            .map(|r| r.display().to_string())
            .collect();
        let extra = routes.len().saturating_sub(preview.len());
        let suffix = if extra > 0 {
            format!(" (+{extra} more)")
        } else {
            String::new()
        };
        format!(
            "{} protected folder(s) skipped by default: {}{suffix}",
            routes.len(),
            preview.join(", ")
        )
    };
    let button_label = if s.file_privileged_loading {
        "Requesting..."
    } else {
        "Add privileged routes"
    };
    let can_scan_privileged =
        !s.file_privileged_loading && s.settings.file_search && !routes.is_empty();
    settings_card(
        "files-privileged-card",
        vec![
            col()
                .key("files-privileged-info")
                .w_full()
                .gap(4.0)
                .px(16.0)
                .py(10.0)
                .child(
                    text("Protected folders")
                        .font(theme::style(13.5, 560.0))
                        .color(theme::ink()),
                )
                .child(
                    text("Folders that need administrator or sudo access are skipped by default. Add privileged routes asks for approval once, then indexes them too.")
                        .font(theme::style(11.5, 450.0).lh(16.0))
                        .color(theme::muted())
                        .wrap(),
                ),
            row()
                .key("files-privileged-actions")
                .w_full()
                .px(16.0)
                .py(10.0)
                .gap(12.0)
                .center_y()
                .flex_wrap()
                .child(
                    settings_action_button(
                        "files-add-privileged",
                        button_label,
                        can_scan_privileged,
                        |s: &mut AppState, _tx: &mut Tx| s.start_privileged_file_scan(),
                    )
                    .disabled(!can_scan_privileged),
                )
                .child(
                    text(status)
                        .key("files-privileged-status")
                        .font(theme::style(11.5, 460.0).lh(16.0))
                        .color(theme::muted())
                        .grow(1.0)
                        .min_w(140.0)
                        .wrap(),
                ),
        ],
    )
}

fn settings_files_tab(s: &AppState) -> El {
    use crate::app::LibAddMode;

    let mut file_search_rows = vec![
        settings_toggle_row(
            "toggle-file-search",
            "File search",
            "Index every file for f search. Turn off to disable file search completely.",
            s.settings.file_search,
            |s, _tx| s.toggle_file_search(),
        ),
        settings_toggle_row(
            "toggle-file-search-include-system",
            "Include system and app folders",
            "Index Windows, Program Files, Steam libraries, SDK caches, and dependency folders. Off by default to keep results focused on your files.",
            s.settings.file_search_include_system,
            |s, _tx| s.toggle_file_search_include_system(),
        ),
    ];
    file_search_rows.push(
        row()
            .key("files-refresh-row")
            .w_full()
            .gap(12.0)
            .px(16.0)
            .py(10.0)
            .center_y()
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text("Refresh file index")
                            .font(theme::style(13.5, 560.0))
                            .color(theme::ink()),
                    )
                    .child(
                        text("Rescan every enabled drive and folder now, ignoring any matching cached index.")
                            .font(theme::style(11.5, 450.0).lh(16.0))
                            .color(theme::muted())
                            .wrap(),
                    ),
            )
            .child(
                settings_action_button(
                    "files-refresh-index",
                    if s.files_loading {
                        "Working..."
                    } else {
                        "Refresh index"
                    },
                    false,
                    |s: &mut AppState, _tx: &mut Tx| s.refresh_file_index(),
                )
                .disabled(s.files_loading || !s.settings.file_search),
            ),
    );
    let master = settings_card("files-search-card", file_search_rows);

    let drive_roots = &s.system_drives;
    let mut drive_rows: Vec<El> = vec![settings_toggle_row(
        "toggle-file-search-index-drives",
        "Index entire drives",
        "Scan every enabled local drive instead of only your user and custom folders.",
        s.settings.file_search_index_drives,
        |s, _tx| s.toggle_file_search_index_drives(),
    )];
    if drive_roots.is_empty() {
        drive_rows.push(
            text("No local drives were found.")
                .font(theme::style(12.5, 450.0).lh(17.0))
                .color(theme::muted())
                .px(16.0)
                .py(12.0),
        );
    } else {
        drive_rows.extend(drive_roots.iter().map(|root| file_drive_row(s, root)));
    }
    let drives_card = settings_card("files-drives-card", drive_rows);
    let any_drive_enabled = drive_roots
        .iter()
        .any(|root| crate::file_index::drive_enabled(&s.settings, root));

    let add_rows = vec![
        row()
            .key("files-add-folder-row")
            .w_full()
            .gap(12.0)
            .px(16.0)
            .py(10.0)
            .center_y()
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text("Custom folders")
                            .font(theme::style(13.5, 560.0))
                            .color(theme::ink()),
                    )
                    .child(
                        text(if !s.settings.file_search {
                            "File search is off. Turn it on above to index folders."
                        } else if s.settings.file_search_specific_folders {
                            "Add folders here. They are indexed alongside your built-in user folders (Desktop, Documents, Downloads, Pictures, Videos, Music, OneDrive)."
                        } else {
                            "Add folders here, then turn on Specific folders to index them."
                        })
                        .key("files-roots-hint")
                        .font(theme::style(11.5, 450.0).lh(16.0))
                        .color(if !s.settings.file_search {
                            theme::amber()
                        } else {
                            theme::muted()
                        })
                        .wrap(),
                    ),
            )
            .child(settings_action_button(
                "lib-add-root",
                "+ Add Folder",
                s.lib_mode == LibAddMode::FileRoot,
                |s: &mut AppState, tx: &mut Tx| s.set_lib_mode(LibAddMode::FileRoot, tx),
            )),
    ];

    let default_roots = file_index::default_root_entries();
    let mut root_rows = Vec::new();
    if !any_drive_enabled && !s.settings.file_search_specific_folders {
        root_rows.push(
            text("Nothing is being indexed. Turn on a drive above, or turn on Specific folders to use this list.")
                .key("files-roots-empty-hint")
                .font(theme::style(12.0, 480.0).lh(17.0))
                .color(theme::amber())
                .wrap()
                .px(16.0)
                .py(12.0),
        );
    }
    if !s.settings.file_search_specific_folders {
        root_rows.push(
            text("Specific folders are off. Turn on the toggle above to index these folders.")
                .key("files-specific-off-hint")
                .font(theme::style(12.0, 460.0).lh(17.0))
                .color(theme::muted())
                .wrap()
                .px(16.0)
                .py(12.0),
        );
    }
    for (i, root) in default_roots.iter().enumerate() {
        root_rows.push(
            row()
                .key(format!("lib-default-root-{i}"))
                .w_full()
                .min_h(58.0)
                .px(16.0)
                .py(10.0)
                .gap(12.0)
                .radius(9.0)
                .center_y()
                .hover_fill(theme::veil(0.045))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(root.label.to_owned())
                                .font(theme::style(13.5, 560.0))
                                .color(if s.settings.file_search_specific_folders {
                                    theme::ink()
                                } else {
                                    theme::muted()
                                }),
                        )
                        .child(
                            text(root.path.display().to_string())
                                .font(theme::style(11.0, 450.0))
                                .color(theme::muted())
                                .truncate(),
                        ),
                )
                .child(
                    row()
                        .h(22.0)
                        .px(8.0)
                        .radius(6.0)
                        .center()
                        .fill(theme::surface_raised())
                        .border(1.0, theme::border_soft())
                        .child(
                            text("Default")
                                .font(theme::style(10.0, 600.0))
                                .color(theme::faint()),
                        ),
                ),
        );
    }
    if default_roots.is_empty() {
        root_rows.push(
            text("No standard Desktop, Documents, or Downloads folders were found.")
                .font(theme::style(12.0, 450.0).lh(17.0))
                .color(theme::muted())
                .wrap()
                .px(16.0)
                .py(12.0),
        );
    }
    if s.settings.file_search_roots.is_empty() {
        root_rows.push(
            text("No extra folders added yet.")
                .key("files-no-extra-roots")
                .font(theme::style(12.0, 450.0))
                .color(theme::muted())
                .px(16.0)
                .py(12.0),
        );
    } else {
        for (i, root) in s.settings.file_search_roots.iter().enumerate() {
            root_rows.push(
                row()
                    .key(format!("lib-root-{i}"))
                    .w_full()
                    .min_h(58.0)
                    .px(16.0)
                    .py(10.0)
                    .gap(12.0)
                    .radius(9.0)
                    .center_y()
                    .hover_fill(theme::veil(0.045))
                    .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.42))
                    .child(
                        text(root.clone())
                            .font(theme::style(13.0, 480.0))
                            .color(if s.settings.file_search_specific_folders {
                                theme::ink()
                            } else {
                                theme::muted()
                            })
                            .grow(1.0)
                            .truncate(),
                    )
                    .child(settings_action_button(
                        format!("lib-root-rm-{i}"),
                        "Remove",
                        false,
                        move |s: &mut AppState, _tx: &mut Tx| s.remove_file_root(i),
                    )),
            );
        }
    }

    let mut body = col()
        .key("settings-files")
        .w_full()
        .gap(0.0)
        .growth(GrowthSpec::default())
        .virtualize(110.0)
        .child(section_label("File search").key("files-label-search"))
        .child(master);
    if s.files_loading || s.file_privileged_loading {
        body = body.child(files_index_progress_card(s).mt(10.0));
    }
    body = body
        .child(section_label("Specific folders").key("files-label-folders"))
        .child(
            settings_card(
                "files-add-card",
                std::iter::once(settings_toggle_row(
                    "toggle-file-search-specific-folders",
                    "Specific folders",
                    "Index Desktop, Documents, Downloads, Pictures, Videos, Music, OneDrive, and the folders you add below.",
                    s.settings.file_search_specific_folders,
                    |s, _tx| s.toggle_file_search_specific_folders(),
                ))
                .chain(add_rows)
                .collect(),
            )
            .mb(12.0),
        );
    if s.lib_mode == LibAddMode::FileRoot {
        let form = settings_card(
            "lib-form",
            vec![
                col()
                    .w_full()
                    .px(16.0)
                    .py(12.0)
                    .gap(12.0)
                    .child(lib_input_box(
                        "lib-target",
                        "Folder path to index for f search",
                        "C:/Users/you/Documents",
                        &s.lib_target,
                        |s| &mut s.lib_target,
                    ))
                    .child(
                        row()
                            .w_full()
                            .gap(8.0)
                            .child(el().grow(1.0))
                            .child(settings_action_button(
                                "lib-cancel",
                                "Cancel",
                                false,
                                |s: &mut AppState, tx: &mut Tx| {
                                    s.set_lib_mode(LibAddMode::None, tx)
                                },
                            ))
                            .child(settings_action_button(
                                "lib-save",
                                "Save",
                                true,
                                |s: &mut AppState, tx: &mut Tx| s.submit_library_form(tx),
                            )),
                    ),
            ],
        );
        body = body.child(form.mb(12.0));
    }
    let exclude_add_rows = vec![
        row()
            .key("files-add-exclude-row")
            .w_full()
            .gap(12.0)
            .px(16.0)
            .py(10.0)
            .center_y()
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text("Exclude a folder")
                            .font(theme::style(13.5, 560.0))
                            .color(theme::ink()),
                    )
                    .child(
                        text("Skip specific folders during scanning and watching, even when their drive is enabled.")
                            .key("files-excludes-hint")
                            .font(theme::style(11.5, 450.0).lh(16.0))
                            .color(theme::muted())
                            .wrap(),
                    ),
            )
            .child(settings_action_button(
                "lib-add-exclude",
                "+ Exclude Folder",
                s.lib_mode == LibAddMode::FileExclude,
                |s: &mut AppState, tx: &mut Tx| s.set_lib_mode(LibAddMode::FileExclude, tx),
            )),
    ];
    let mut exclude_rows = Vec::new();
    if s.settings.file_search_excludes.is_empty() {
        exclude_rows.push(
            text("No excluded folders added yet.")
                .key("files-no-excludes")
                .font(theme::style(12.0, 450.0).lh(17.0))
                .color(theme::muted())
                .px(16.0)
                .py(12.0),
        );
    } else {
        for (i, excluded) in s.settings.file_search_excludes.iter().enumerate() {
            exclude_rows.push(
                row()
                    .key(format!("lib-exclude-{i}"))
                    .w_full()
                    .min_h(58.0)
                    .px(16.0)
                    .py(10.0)
                    .gap(12.0)
                    .radius(9.0)
                    .center_y()
                    .hover_fill(theme::veil(0.045))
                    .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.42))
                    .child(
                        text(excluded.clone())
                            .font(theme::style(13.0, 480.0))
                            .color(theme::ink())
                            .grow(1.0)
                            .truncate(),
                    )
                    .child(settings_action_button(
                        format!("lib-exclude-rm-{i}"),
                        "Remove",
                        false,
                        move |s: &mut AppState, _tx: &mut Tx| s.remove_file_exclude(i),
                    )),
            );
        }
    }

    body = body
        .child(settings_card("files-roots-card", root_rows))
        .child(section_label("Excluded folders").key("files-label-excludes"))
        .child(settings_card("files-excludes-add-card", exclude_add_rows).mb(12.0));
    if s.lib_mode == LibAddMode::FileExclude {
        let form = settings_card(
            "lib-exclude-form",
            vec![
                col()
                    .w_full()
                    .px(16.0)
                    .py(12.0)
                    .gap(12.0)
                    .child(lib_input_box(
                        "lib-target",
                        "Folder path to exclude from f search",
                        "C:/flutter",
                        &s.lib_target,
                        |s| &mut s.lib_target,
                    ))
                    .child(
                        row()
                            .w_full()
                            .gap(8.0)
                            .child(el().grow(1.0))
                            .child(settings_action_button(
                                "lib-exclude-cancel",
                                "Cancel",
                                false,
                                |s: &mut AppState, tx: &mut Tx| {
                                    s.set_lib_mode(LibAddMode::None, tx)
                                },
                            ))
                            .child(settings_action_button(
                                "lib-exclude-save",
                                "Save",
                                true,
                                |s: &mut AppState, tx: &mut Tx| s.submit_library_form(tx),
                            )),
                    ),
            ],
        );
        body = body.child(form.mb(12.0));
    }
    body.child(settings_card("files-excludes-card", exclude_rows))
        .child(section_label("Drives").key("files-label-drives"))
        .child(drives_card)
        .child(section_label("Privileged routes").key("files-label-privileged"))
        .child(files_privileged_card(s))
}

fn settings_commands_tab(s: &AppState) -> El {
    use crate::app::LibAddMode;

    let add_bar = row().w_full().gap(8.0).flex_wrap().children([
        settings_action_button(
            "lib-add-cmd",
            "+ Command",
            s.lib_mode == LibAddMode::Command,
            |s: &mut AppState, tx: &mut Tx| s.set_lib_mode(LibAddMode::Command, tx),
        ),
        settings_action_button(
            "lib-add-quicklink",
            "+ Quicklink",
            s.lib_mode == LibAddMode::Quicklink,
            |s: &mut AppState, tx: &mut Tx| s.set_lib_mode(LibAddMode::Quicklink, tx),
        ),
        settings_action_button(
            "lib-add-snippet",
            "+ Snippet",
            s.lib_mode == LibAddMode::Snippet,
            |s: &mut AppState, tx: &mut Tx| s.set_lib_mode(LibAddMode::Snippet, tx),
        ),
    ]);
    let mut body = col()
        .key("settings-commands")
        .w_full()
        .gap(0.0)
        .growth(GrowthSpec::default())
        .virtualize(90.0)
        .child(settings_card(
            "lib-add-card",
            vec![add_bar.px(16.0).py(10.0)],
        ));

    if matches!(
        s.lib_mode,
        LibAddMode::Command | LibAddMode::Quicklink | LibAddMode::Snippet
    ) {
        let mut form = col()
            .key("lib-form")
            .w_full()
            .px(16.0)
            .py(12.0)
            .gap(10.0)
            .on_mount(|s: &mut AppState, tx: &mut Tx| {
                if let Some(key) = s.settings_focus_request.take() {
                    tx.focus_when_shown(key, true);
                }
            });
        match s.lib_mode {
            LibAddMode::Command => {
                form = form
                    .child(lib_input_box(
                        "lib-name",
                        "Name",
                        "e.g. Open GitHub",
                        &s.lib_name,
                        |s| &mut s.lib_name,
                    ))
                    .child(lib_input_box(
                        "lib-target",
                        "URL or Local Path",
                        "https://github.com or C:/Tools/app.exe",
                        &s.lib_target,
                        |s| &mut s.lib_target,
                    ))
                    .child(lib_input_box(
                        "lib-extra",
                        "Subtitle (optional)",
                        "Short description",
                        &s.lib_extra,
                        |s| &mut s.lib_extra,
                    ));
            }
            LibAddMode::Quicklink => {
                form = form
                    .child(lib_input_box(
                        "lib-name",
                        "Name",
                        "e.g. GitHub Search",
                        &s.lib_name,
                        |s| &mut s.lib_name,
                    ))
                    .child(lib_input_box(
                        "lib-extra",
                        "Keyword pattern",
                        "gh {query}",
                        &s.lib_extra,
                        |s| &mut s.lib_extra,
                    ))
                    .child(lib_input_box(
                        "lib-target",
                        "URL or Path template ({query}, {clipboard})",
                        "https://github.com/search?q={query}",
                        &s.lib_target,
                        |s| &mut s.lib_target,
                    ));
            }
            LibAddMode::Snippet => {
                form = form
                    .child(lib_input_box(
                        "lib-name",
                        "Name",
                        "e.g. Email sign-off",
                        &s.lib_name,
                        |s| &mut s.lib_name,
                    ))
                    .child(lib_input_box(
                        "lib-extra",
                        "Keyword or pattern (optional)",
                        ";sig or ;sig {name} {role}",
                        &s.lib_extra,
                        |s| &mut s.lib_extra,
                    ))
                    .child(lib_input_box(
                        "lib-target",
                        "Text ({date}, {time}, {clipboard}, {uuid}, {random:8}, {datetime:iso}, {cursor})",
                        "Best, {name}{cursor}",
                        &s.lib_target,
                        |s| &mut s.lib_target,
                    ));
            }
            LibAddMode::FileRoot | LibAddMode::FileExclude | LibAddMode::None => {}
        }
        form = form.child(
            row()
                .w_full()
                .gap(8.0)
                .pt(2.0)
                .child(el().grow(1.0))
                .child(settings_action_button(
                    "lib-cancel",
                    "Cancel",
                    false,
                    |s: &mut AppState, tx: &mut Tx| s.set_lib_mode(LibAddMode::None, tx),
                ))
                .child(settings_action_button(
                    "lib-save",
                    "Save",
                    true,
                    |s: &mut AppState, tx: &mut Tx| s.submit_library_form(tx),
                )),
        );
        body = body.child(settings_card("lib-form-card", vec![form]).mt(12.0));
    }

    let mut command_rows = Vec::new();
    if s.catalog.commands.is_empty() {
        command_rows.push(
            text("No custom commands or quicklinks yet.")
                .font(theme::style(12.5, 450.0).lh(17.0))
                .color(theme::muted())
                .px(16.0)
                .py(12.0),
        );
    } else {
        for (i, cmd) in s.catalog.commands.iter().enumerate() {
            let id = cmd.id.clone();
            let detail = if let Some(q) = &cmd.quicklink {
                format!("{}  {}", q.pattern, q.url_template)
            } else if let crate::model::LaunchTarget::Workflow(workflow) = &cmd.target {
                format!(
                    "Workflow · {} step{} · {}",
                    workflow.steps.len(),
                    if workflow.steps.len() == 1 { "" } else { "s" },
                    workflow
                        .steps
                        .iter()
                        .map(crate::model::WorkflowStep::summary)
                        .collect::<Vec<_>>()
                        .join("  ")
                )
            } else {
                cmd.subtitle.clone()
            };
            command_rows.push(
                row()
                    .key(format!("lib-cmd-{i}"))
                    .w_full()
                    .min_h(58.0)
                    .px(16.0)
                    .py(10.0)
                    .gap(12.0)
                    .radius(9.0)
                    .center_y()
                    .hover_fill(theme::veil(0.045))
                    .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.42))
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text(cmd.name.clone())
                                    .font(theme::style(13.5, 560.0))
                                    .color(theme::ink())
                                    .truncate(),
                            )
                            .child(
                                text(detail)
                                    .font(theme::style(11.0, 460.0))
                                    .color(theme::faint())
                                    .truncate(),
                            ),
                    )
                    .child(settings_action_button(
                        format!("lib-cmd-rm-{i}"),
                        "Remove",
                        false,
                        move |s: &mut AppState, _tx: &mut Tx| s.remove_library_command(&id),
                    )),
            );
        }
    }

    let mut snippet_rows = Vec::new();
    if s.catalog.snippets.is_empty() {
        snippet_rows.push(
            text("No snippets yet. Add one above or press Ctrl+K and choose Save as Snippet on any clipboard entry.")
                .font(theme::style(12.5, 450.0).lh(17.0))
                .color(theme::muted())
                .wrap()
                .px(16.0)
                .py(12.0),
        );
    } else {
        for (i, sn) in s.catalog.snippets.iter().enumerate() {
            let id = sn.id.clone();
            let mut title_row = row().gap(8.0).center_y().child(
                text(sn.name.clone())
                    .font(theme::style(13.5, 560.0))
                    .color(theme::ink())
                    .truncate(),
            );
            if let Some(kw) = &sn.keyword {
                title_row = title_row.child(alias_badge(kw));
            }
            snippet_rows.push(
                row()
                    .key(format!("lib-snip-{i}"))
                    .w_full()
                    .min_h(58.0)
                    .px(16.0)
                    .py(10.0)
                    .gap(12.0)
                    .radius(9.0)
                    .center_y()
                    .hover_fill(theme::veil(0.045))
                    .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.42))
                    .child(
                        col().grow(1.0).min_w(0.0).gap(2.0).child(title_row).child(
                            text(sn.text.replace('\n', " "))
                                .font(theme::style(11.0, 460.0))
                                .color(theme::faint())
                                .truncate(),
                        ),
                    )
                    .child(settings_action_button(
                        format!("lib-snip-rm-{i}"),
                        "Remove",
                        false,
                        move |s: &mut AppState, _tx: &mut Tx| s.remove_library_snippet(&id),
                    )),
            );
        }
    }

    body = body
        .child(section_label("Commands & quicklinks").key("commands-label-commands"))
        .child(settings_card("lib-commands-card", command_rows))
        .child(section_label("Snippets").key("commands-label-snippets"))
        .child(settings_card("lib-snippets-card", snippet_rows));
    body
}

fn settings_plugin_pill(label: impl Into<String>, color: Color, fill: Color, border: Color) -> El {
    let label = label.into();
    row()
        .h(18.0)
        .px(6.0)
        .radius(5.0)
        .center()
        .fill(fill)
        .border(1.0, border)
        .child(text(label).font(theme::style(9.5, 660.0)).color(color))
}

fn settings_meta_pill(label: impl Into<String>, color: Color, fill: Color, border: Color) -> El {
    let label = label.into();
    row()
        .h(22.0)
        .px(8.0)
        .radius(6.0)
        .center()
        .fill(fill)
        .border(1.0, border)
        .child(text(label).font(theme::style(11.0, 540.0)).color(color))
}

fn settings_plugin_shortcut_badge(
    key: String,
    label: String,
    accessible_label: String,
    action: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(accessible_label)
        .focusable(true)
        .min_h(24.0)
        .center_y()
        .radius(6.0)
        .shrink_by(0.0)
        .hover_fill(theme::alpha(theme::accent(), 0.08))
        .focus_border(theme::alpha(theme::accent(), 0.72))
        .on_press(action)
        .child(settings_meta_pill(
            label,
            theme::accent_soft(),
            theme::alpha(theme::accent(), 0.14),
            theme::alpha(theme::accent(), 0.36),
        ))
}

fn settings_plugin_verified_pill() -> El {
    settings_plugin_pill(
        "VERIFIED",
        theme::green_soft(),
        theme::alpha(theme::prompt_green(), 0.14),
        theme::alpha(theme::prompt_green(), 0.36),
    )
}

fn settings_plugin_author_row(plugin_id: &str, author: &str, verified: bool) -> El {
    let mut row = row().gap(6.0).center_y().child(
        text(format!(
            "by {}",
            crate::plugins::marketplace::display_plugin_author(author)
        ))
        .font(theme::style(11.5, 500.0))
        .color(theme::muted())
        .truncate(),
    );
    if verified {
        row =
            row.child(settings_plugin_verified_pill().key(format!("plugin-verified-{plugin_id}")));
    }
    row
}

fn settings_permission_labels(
    permissions: &runecall_plugin_proto::manifest::PermissionsSpec,
) -> Vec<&'static str> {
    let mut labels = Vec::new();
    if !permissions.network.is_empty() {
        labels.push("Network");
    }
    if !permissions.fs_read.is_empty() {
        labels.push("Files read");
    }
    if !permissions.registry_read.is_empty() {
        labels.push("Registry read");
    }
    if !permissions.oauth.is_empty() {
        labels.push("OAuth");
    }
    if permissions.clipboard {
        labels.push("Clipboard");
    }
    if !permissions.open_uri.is_empty() {
        labels.push("Open URI");
    }
    labels
}

fn settings_permission_pills(permissions: &runecall_plugin_proto::manifest::PermissionsSpec) -> El {
    let labels = settings_permission_labels(permissions);
    if labels.is_empty() {
        text("No special permissions")
            .font(theme::style(11.5, 460.0))
            .color(theme::muted())
    } else {
        let mut row = row().gap(6.0).flex_wrap();
        for label in labels {
            row = row.child(settings_meta_pill(
                label,
                theme::ink(),
                theme::veil(0.06),
                theme::border_soft(),
            ));
        }
        row
    }
}

fn settings_permission_summary(
    permissions: &runecall_plugin_proto::manifest::PermissionsSpec,
) -> String {
    let labels = settings_permission_labels(permissions);
    if labels.is_empty() {
        "No special permissions".to_owned()
    } else {
        labels.join(", ")
    }
}

/// Summary of the directory preferences a registry entry advertises, shown on the
/// marketplace confirm card so folder-access grants are visible before install.
fn directory_preference_note(
    plugin: &crate::plugins::marketplace::MarketplacePlugin,
) -> Option<String> {
    let preferences = plugin.preferences.as_deref()?;
    let keys: Vec<&str> = preferences
        .iter()
        .filter(|preference| {
            preference.kind == runecall_plugin_proto::manifest::PreferenceKind::Directory
                && !preference.is_effective_secret()
        })
        .map(|preference| preference.key.as_str())
        .collect();
    if keys.is_empty() {
        return None;
    }
    Some(format!(
        "Directory preferences: {} (read access activates only after you select a folder in Settings -> Plugins)",
        keys.join(", ")
    ))
}

fn settings_plugin_subtabs(s: &AppState) -> El {
    use crate::model::PluginSettingsSubTab;
    let mut strip = row()
        .key("settings-plugin-subtabs")
        .role("tablist")
        .label("Plugin sections")
        .gap(6.0)
        .center_y()
        .focus_group()
        .focus_group_axis(FocusGroupAxis::Horizontal)
        .focus_group_wrap(false);
    for tab in [
        PluginSettingsSubTab::Installed,
        PluginSettingsSubTab::Marketplace,
    ] {
        let selected = s.plugin_settings_subtab == tab;
        strip = strip.child(
            row()
                .key(format!("settings-plugin-subtab-{}", tab.key()))
                .role("tab")
                .label(tab.label())
                .focusable(true)
                .a11y_selected(selected)
                .h(32.0)
                .px(14.0)
                .radius(9.0)
                .center()
                .fill(if selected {
                    theme::tab_active_fill()
                } else {
                    theme::veil(0.035)
                })
                .border(
                    1.0,
                    if selected {
                        theme::tab_active_border()
                    } else {
                        theme::border_soft()
                    },
                )
                .hover_fill(if selected {
                    theme::tab_active_fill()
                } else {
                    theme::veil(0.08)
                })
                .focus_border(theme::alpha(theme::accent(), 0.72))
                .preserve_focus_on_press(true)
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.set_plugin_settings_subtab(tab, tx);
                })
                .child(
                    text(tab.label())
                        .font(theme::style(12.5, 620.0))
                        .color(if selected {
                            theme::ink()
                        } else {
                            theme::muted()
                        }),
                ),
        );
    }
    strip
}

fn settings_plugin_icon(s: &AppState, plugin: &crate::plugins::DiscoveredPlugin) -> El {
    if let Some((pixels, monochrome)) = s.plugin_icon_for(&plugin.manifest.id, None) {
        let img = el().size(26.0, 26.0).pixels_fit(pixels, SurfaceFit::Fit);
        let img = if monochrome {
            img.pixels_tint(theme::ink())
        } else {
            img
        };
        row()
            .size(40.0, 40.0)
            .radius(11.0)
            .fill(theme::surface_raised())
            .border(1.0, theme::selection_border())
            .center()
            .child(img)
    } else {
        row()
            .size(40.0, 40.0)
            .radius(11.0)
            .fill(theme::alpha(theme::accent(), 0.13))
            .border(1.0, theme::alpha(theme::accent(), 0.34))
            .center()
            .child(
                text(theme::monogram(&plugin.manifest.name))
                    .font(theme::style(15.0, 720.0))
                    .color(theme::accent_soft()),
            )
    }
}

fn settings_plugin_keyword_row(
    s: &AppState,
    plugin_id: &str,
    command: &runecall_plugin_proto::manifest::CommandSpec,
) -> El {
    let map_key = format!("{plugin_id}:{}", command.id);
    let error = s.plugin_keyword_error(plugin_id, &command.id);
    let mut body = col()
        .key(format!("plugin-keyword-row-{plugin_id}-{}", command.id))
        .w_full()
        .gap(7.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    text("Keyword / Alias")
                        .font(theme::style(12.5, 560.0))
                        .color(theme::ink()),
                )
                .child(el().grow(1.0)),
        );
    if let Some(edit) = s.plugin_keyword_edits.get(&map_key) {
        let edit_map_key = map_key.clone();
        let submit_id = plugin_id.to_owned();
        let submit_cmd = command.id.clone();
        let save_id = plugin_id.to_owned();
        let save_cmd = command.id.clone();
        let reset_id = plugin_id.to_owned();
        let reset_cmd = command.id.clone();
        let input_key = format!("plugin-keyword-input-{plugin_id}-{}", command.id);
        body = body.child(
            row()
                .key(format!(
                    "plugin-keyword-controls-{plugin_id}-{}",
                    command.id
                ))
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .h(32.0)
                        .px(10.0)
                        .radius(8.0)
                        .center_y()
                        .fill(theme::surface_raised())
                        .border(1.0, theme::selection_border())
                        .child(
                            text_input(edit, theme::style(12.5, 460.0))
                                .key(input_key)
                                .label("Keyword / Alias")
                                .single_line()
                                .grow(1.0)
                                .color(theme::ink())
                                .placeholder("e.g. sp", theme::faint())
                                .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
                                .on_edit_opt(move |s: &mut AppState| {
                                    s.plugin_keyword_edits.get_mut(&edit_map_key)
                                })
                                .on_submit(move |s: &mut AppState, tx: &mut Tx| {
                                    s.save_plugin_keyword(&submit_id, &submit_cmd, tx);
                                }),
                        ),
                )
                .child(settings_action_button(
                    format!("plugin-keyword-save-{plugin_id}-{}", command.id),
                    "Save",
                    true,
                    move |s: &mut AppState, tx: &mut Tx| {
                        s.save_plugin_keyword(&save_id, &save_cmd, tx);
                    },
                ))
                .child(settings_action_button(
                    format!("plugin-keyword-reset-{plugin_id}-{}", command.id),
                    "Reset",
                    false,
                    move |s: &mut AppState, tx: &mut Tx| {
                        s.reset_plugin_keyword(&reset_id, &reset_cmd, tx);
                    },
                )),
        );
    }
    if let Some(message) = error {
        body = body.child(
            text(message)
                .font(theme::style(11.0, 500.0))
                .color(theme::error_text())
                .wrap(),
        );
    }
    body
}

fn settings_plugin_command_row(
    s: &AppState,
    plugin_id: &str,
    command: &runecall_plugin_proto::manifest::CommandSpec,
) -> El {
    let mode_label = match command.mode {
        runecall_plugin_proto::manifest::CommandMode::View => "View",
        runecall_plugin_proto::manifest::CommandMode::NoView => "Action",
        runecall_plugin_proto::manifest::CommandMode::Index => "Index",
    };
    let entry_id = crate::plugins::plugin_entry_id(plugin_id, &command.id);
    let chord =
        crate::plugins::effective_plugin_hotkey(plugin_id, command, &s.local.plugin_hotkeys)
            .unwrap_or_default();
    let hotkey_subtitle = format!("Summon {} globally.", command.title);
    let mut body = col()
        .key(format!("plugin-command-{plugin_id}-{}", command.id))
        .w_full()
        .gap(8.0)
        .pb(2.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .px(16.0)
                .pt(12.0)
                .center_y()
                .child(
                    text(command.title.clone())
                        .font(theme::style(13.0, 580.0))
                        .color(theme::ink())
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(settings_plugin_pill(
                    mode_label,
                    theme::muted(),
                    theme::veil(0.05),
                    theme::border_soft(),
                )),
        );
    if command.mode == runecall_plugin_proto::manifest::CommandMode::View {
        body = body.child(
            el().w_full()
                .px(16.0)
                .child(settings_plugin_keyword_row(s, plugin_id, command)),
        );
    }
    body.child(settings_hotkey_row(
        s,
        format!("plugin-hotkey-{plugin_id}-{}", command.id),
        crate::model::HotkeyTarget::Entry(entry_id),
        "Summon Hotkey",
        &hotkey_subtitle,
        &chord,
    ))
}

fn settings_plugin_preference_row(
    s: &AppState,
    plugin_id: &str,
    preference: &runecall_plugin_proto::manifest::PreferenceSpec,
) -> El {
    use runecall_plugin_proto::manifest::PreferenceKind;
    let checked = s
        .plugin_pref_edits
        .get(plugin_id)
        .and_then(|draft| draft.checked.get(&preference.key))
        .copied()
        .or_else(|| {
            preference
                .default
                .as_ref()
                .and_then(serde_json::Value::as_bool)
        })
        .unwrap_or(false);
    if preference.kind == PreferenceKind::Checkbox {
        let toggle_id = plugin_id.to_owned();
        let toggle_key = preference.key.clone();
        return settings_toggle_row(
            format!("plugin-pref-check-{plugin_id}-{}", preference.key),
            preference.title.clone(),
            preference.description.clone().unwrap_or_default(),
            checked,
            move |s: &mut AppState, _tx: &mut Tx| {
                s.toggle_plugin_pref_checkbox(&toggle_id, &toggle_key);
            },
        );
    }
    let text_value = s
        .plugin_pref_edits
        .get(plugin_id)
        .and_then(|draft| draft.text.get(&preference.key))
        .map(|edit| edit.text.clone())
        .unwrap_or_default();
    let mut col = col()
        .key(format!("plugin-pref-{plugin_id}-{}", preference.key))
        .w_full()
        .gap(5.0)
        .px(16.0)
        .py(10.0)
        .child(
            text(preference.title.clone())
                .font(theme::style(12.5, 560.0))
                .color(theme::ink()),
        );
    if let Some(description) = &preference.description {
        col = col.child(
            text(description.clone())
                .font(theme::style(11.5, 450.0).lh(16.0))
                .color(theme::muted())
                .wrap(),
        );
    }
    match preference.kind {
        PreferenceKind::Checkbox => unreachable!("handled above"),
        PreferenceKind::Dropdown => {
            let mut options = row().gap(6.0).flex_wrap();
            for option in &preference.options {
                let selected = text_value == option.value;
                let set_id = plugin_id.to_owned();
                let set_key = preference.key.clone();
                let set_value = option.value.clone();
                options = options.child(
                    row()
                        .key(format!(
                            "plugin-pref-option-{plugin_id}-{}-{}",
                            preference.key, option.value
                        ))
                        .role("button")
                        .label(option.label.clone())
                        .focusable(true)
                        .a11y_selected(selected)
                        .h(28.0)
                        .px(10.0)
                        .radius(8.0)
                        .center()
                        .fill(if selected {
                            theme::tab_active_fill()
                        } else {
                            theme::veil(0.035)
                        })
                        .border(
                            1.0,
                            if selected {
                                theme::tab_active_border()
                            } else {
                                theme::border_soft()
                            },
                        )
                        .hover_fill(theme::veil(0.09))
                        .focus_border(theme::alpha(theme::accent(), 0.72))
                        .preserve_focus_on_press(true)
                        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                            s.set_plugin_pref_text(&set_id, &set_key, &set_value);
                        })
                        .child(
                            text(option.label.clone())
                                .font(theme::style(11.0, 560.0))
                                .color(if selected {
                                    theme::ink()
                                } else {
                                    theme::muted()
                                }),
                        ),
                );
            }
            col = col.child(options);
        }
        PreferenceKind::Text
        | PreferenceKind::Password
        | PreferenceKind::File
        | PreferenceKind::Directory => {
            if let Some(edit) = s
                .plugin_pref_edits
                .get(plugin_id)
                .and_then(|draft| draft.text.get(&preference.key))
            {
                let edit_id = plugin_id.to_owned();
                let edit_key = preference.key.clone();
                let secure =
                    preference.kind == PreferenceKind::Password || preference.is_effective_secret();
                let placeholder = if preference.is_effective_secret() {
                    "Leave unchanged, enter a new value, or clear to remove"
                } else {
                    "Enter value"
                };
                let mut input = text_input(edit, theme::style(12.5, 460.0))
                    .key(format!("plugin-pref-input-{plugin_id}-{}", preference.key))
                    .label(preference.title.clone())
                    .single_line()
                    .grow(1.0)
                    .min_w(0.0)
                    .color(theme::ink())
                    .placeholder(placeholder, theme::faint())
                    .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
                    .on_edit_opt(move |s: &mut AppState| {
                        s.plugin_pref_edits
                            .get_mut(&edit_id)
                            .and_then(|draft| draft.text.get_mut(&edit_key))
                    });
                if secure {
                    input = input.secure();
                }
                col = col.child(
                    row()
                        .w_full()
                        .h(32.0)
                        .px(10.0)
                        .radius(8.0)
                        .center_y()
                        .fill(theme::surface_raised())
                        .border(1.0, theme::selection_border())
                        .child(input),
                );
                // Explicit consent action for directory roots awaiting confirmation
                // (stored value present, grant missing or stale after a schema change).
                // Offered only in that state, so the button can never grant an author
                // default: it confirms a value the user already has stored.
                if preference.kind == PreferenceKind::Directory {
                    let awaiting_confirmation = s
                        .plugin_fs_root_statuses
                        .get(plugin_id)
                        .is_some_and(|statuses| {
                            statuses.iter().any(|status| {
                                status.preference_key.as_deref() == Some(preference.key.as_str())
                                    && status.status
                                        == crate::plugins::PluginFsRootStatusKind::AwaitingConfirmation
                            })
                        });
                    if awaiting_confirmation {
                        let confirm_plugin = plugin_id.to_owned();
                        let confirm_key = preference.key.clone();
                        col =
                            col.child(row().w_full().justify_end().child(settings_action_button(
                                format!("plugin-pref-confirm-{plugin_id}-{}", preference.key),
                                "Confirm access",
                                true,
                                move |s: &mut AppState, _tx: &mut Tx| {
                                    s.confirm_plugin_directory_preference(
                                        &confirm_plugin,
                                        &confirm_key,
                                    );
                                },
                            )));
                    }
                }
            }
        }
    }
    col
}

fn settings_plugin_permissions(s: &AppState, plugin: &crate::plugins::DiscoveredPlugin) -> El {
    let plugin_id = plugin.manifest.id.as_str();
    let mut col = col()
        .w_full()
        .gap(7.0)
        .px(16.0)
        .py(10.0)
        .child(
            text("Permissions")
                .font(theme::style(12.0, 580.0))
                .color(theme::ink()),
        )
        .child(settings_permission_pills(&plugin.manifest.permissions));
    // Show each declared $PREF_... root with its current resolution status so the
    // user-selected directory grant is transparent (configured path, unset, awaiting
    // confirmation, or invalid).
    if let Some(statuses) = s.plugin_fs_root_statuses.get(plugin_id) {
        for status in statuses {
            let (detail, color) = match &status.status {
                crate::plugins::PluginFsRootStatusKind::Configured(path) => (
                    format!("→ {} (confirmed user selection)", path.display()),
                    theme::muted(),
                ),
                crate::plugins::PluginFsRootStatusKind::Unset => (
                    "→ unset (choose a folder in Preferences and save)".to_owned(),
                    theme::warning_text(),
                ),
                crate::plugins::PluginFsRootStatusKind::AwaitingConfirmation => (
                    "→ not confirmed (press Confirm access in Preferences, or edit the path and save)".to_owned(),
                    theme::warning_text(),
                ),
                crate::plugins::PluginFsRootStatusKind::Invalid(reason) => {
                    (format!("→ invalid: {reason}"), theme::error_text())
                }
                crate::plugins::PluginFsRootStatusKind::NotDirectoryPreference => (
                    "→ backing preference is not a directory kind".to_owned(),
                    theme::error_text(),
                ),
                crate::plugins::PluginFsRootStatusKind::UnknownVariable => (
                    "→ no matching directory preference in the manifest".to_owned(),
                    theme::error_text(),
                ),
                crate::plugins::PluginFsRootStatusKind::Ambiguous => (
                    "→ ambiguous preference keys; none is used".to_owned(),
                    theme::error_text(),
                ),
            };
            col = col.child(
                row()
                    .key(format!("plugin-fs-root-{plugin_id}-{}", status.variable))
                    .w_full()
                    .gap(6.0)
                    .child(
                        text(format!("${}", status.variable))
                            .font(theme::style(11.5, 560.0))
                            .color(theme::ink()),
                    )
                    .child(
                        text(detail)
                            .font(theme::style(11.0, 460.0))
                            .color(color)
                            .wrap(),
                    ),
            );
        }
    }
    col
}

fn settings_plugin_card(s: &AppState, plugin: &crate::plugins::DiscoveredPlugin) -> El {
    let plugin_id = plugin.manifest.id.clone();
    let enabled = s.plugin_is_enabled(&plugin_id);
    let expanded = s.expanded_plugin_cards.contains(&plugin_id);
    let verified = crate::plugins::marketplace::is_verified_plugin_author(&plugin.manifest.author);
    let source_label = if plugin.is_dev { "DEV" } else { "INSTALLED" };
    let source_pill = if plugin.is_dev {
        settings_plugin_pill(
            source_label,
            theme::accent_soft(),
            theme::alpha(theme::accent(), 0.12),
            theme::alpha(theme::accent(), 0.34),
        )
    } else {
        settings_plugin_pill(
            source_label,
            theme::green_soft(),
            theme::alpha(theme::prompt_green(), 0.14),
            theme::alpha(theme::prompt_green(), 0.36),
        )
    };
    let restart_id = plugin_id.clone();
    let mut top_actions = row().gap(6.0).center_y().child(settings_action_button(
        format!("plugin-restart-{plugin_id}"),
        "Restart",
        false,
        move |s: &mut AppState, _tx: &mut Tx| s.restart_plugin(&restart_id),
    ));
    if !plugin.is_dev {
        let uninstall_id = plugin_id.clone();
        let confirming = s.plugin_uninstall_confirm.as_deref() == Some(plugin_id.as_str());
        top_actions = top_actions.child(settings_action_button(
            format!("plugin-uninstall-{plugin_id}"),
            if confirming {
                "Confirm Uninstall"
            } else {
                "Uninstall"
            },
            confirming,
            move |s: &mut AppState, tx: &mut Tx| {
                s.request_uninstall_plugin(&uninstall_id, tx);
            },
        ));
    }
    let expand_id = plugin_id.clone();
    let hover_id = plugin_id.clone();
    let is_expand_hovered = s.hovered_plugin_expand.as_deref() == Some(plugin_id.as_str());
    let expand_strip = row()
        .key(format!("plugin-expand-{plugin_id}"))
        .role("button")
        .label(if expanded {
            "Collapse plugin details"
        } else {
            "Expand plugin details"
        })
        .focusable(true)
        .w_full()
        .h(24.0)
        .center()
        .focus_border(theme::alpha(theme::accent(), 0.55))
        .preserve_focus_on_press(true)
        .on_hover_change(move |s: &mut AppState, hovered: bool, tx: &mut Tx| {
            if hovered {
                s.hovered_plugin_expand = Some(hover_id.clone());
            } else if s.hovered_plugin_expand.as_deref() == Some(hover_id.as_str()) {
                s.hovered_plugin_expand = None;
            }
            s.animate_if_enabled(tx);
        })
        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
            s.toggle_plugin_card_expanded(&expand_id);
        })
        .child(
            el().center()
                .scale(if is_expand_hovered { 1.38 } else { 1.0 })
                .scale_motion(spring_or_none(theme::CARD_MOTION))
                .child(crate::ui_icons::icon(
                    if expanded {
                        "chevron-up"
                    } else {
                        "chevron-down"
                    },
                    12.0,
                    if is_expand_hovered {
                        theme::ink()
                    } else {
                        theme::muted()
                    },
                )),
        );
    let mut actions = col().items_end().gap(5.0).shrink_by(0.0).child(top_actions);
    if plugin.is_dev {
        actions = actions.child(
            text("Managed via Dev Folders")
                .font(theme::style(10.5, 500.0))
                .color(theme::faint()),
        );
    }
    let mut shortcut_badges = row()
        .key(format!("plugin-shortcut-badges-{plugin_id}"))
        .gap(6.0)
        .flex_wrap();
    let mut has_shortcut_badges = false;
    if !expanded {
        let shortcuts = crate::plugins::primary_plugin_shortcuts(
            plugin,
            &s.local.view_keywords,
            &s.local.plugin_keywords,
            &s.local.plugin_hotkeys,
        );
        if let Some((command_id, keyword)) = shortcuts.keyword {
            let command_title = plugin
                .manifest
                .commands
                .iter()
                .find(|command| command.id == command_id)
                .map(|command| command.title.clone())
                .unwrap_or_else(|| command_id.clone());
            let badge_plugin_id = plugin_id.clone();
            let badge_command_id = command_id.clone();
            shortcut_badges = shortcut_badges.child(settings_plugin_shortcut_badge(
                format!("plugin-keyword-badge-{plugin_id}-{command_id}"),
                format!("keyword: {keyword}"),
                format!("Edit keyword for {command_title} (currently {keyword})"),
                move |s: &mut AppState, tx: &mut Tx| {
                    s.edit_plugin_keyword_from_card(&badge_plugin_id, &badge_command_id, tx);
                },
            ));
            has_shortcut_badges = true;
        }
        if let Some((command_id, hotkey)) = shortcuts.hotkey {
            let command_title = plugin
                .manifest
                .commands
                .iter()
                .find(|command| command.id == command_id)
                .map(|command| command.title.clone())
                .unwrap_or_else(|| command_id.clone());
            let badge_plugin_id = plugin_id.clone();
            let badge_command_id = command_id.clone();
            shortcut_badges = shortcut_badges.child(settings_plugin_shortcut_badge(
                format!("plugin-hotkey-badge-{plugin_id}-{command_id}"),
                format!("hotkey: {hotkey}"),
                format!("Edit hotkey for {command_title} (currently {hotkey})"),
                move |s: &mut AppState, tx: &mut Tx| {
                    s.record_plugin_hotkey_from_card(&badge_plugin_id, &badge_command_id, tx);
                },
            ));
            has_shortcut_badges = true;
        }
    }
    let toggle_id = plugin_id.clone();
    let mut header_info = col()
        .key(format!("plugin-header-info-{plugin_id}"))
        .grow(1.0)
        .min_w(0.0)
        .gap(3.0)
        .child(
            row()
                .key(format!("plugin-title-row-{plugin_id}"))
                .gap(7.0)
                .center_y()
                .child(
                    text(plugin.manifest.name.clone())
                        .font(theme::style(14.0, 640.0))
                        .color(theme::ink())
                        .truncate(),
                )
                .child(
                    text(format!("v{}", plugin.manifest.version))
                        .font(theme::style(11.0, 540.0))
                        .color(theme::muted()),
                )
                .child(source_pill),
        )
        .child(
            settings_plugin_author_row(&plugin_id, &plugin.manifest.author, verified)
                .key(format!("plugin-author-row-{plugin_id}")),
        );
    if has_shortcut_badges {
        header_info = header_info.child(shortcut_badges);
    }
    header_info = header_info.child(
        text(plugin.manifest.description.clone())
            .key(format!("plugin-description-{plugin_id}"))
            .font(theme::style(11.5, 450.0).lh(16.0))
            .color(theme::muted())
            .wrap(),
    );
    let header = row()
        .key(format!("plugin-header-{plugin_id}"))
        .w_full()
        .gap(12.0)
        .center_y()
        .px(16.0)
        .py(12.0)
        .child(settings_plugin_icon(s, plugin))
        .child(header_info)
        .child(actions);
    let mut blocks = vec![header, settings_separator(), expand_strip];
    if expanded {
        blocks.push(settings_separator());
        blocks.push(settings_toggle_row(
            format!("plugin-toggle-{plugin_id}"),
            format!("{} enabled", plugin.manifest.name),
            "Show this plugin in search, Tools & Views, and global hotkeys.",
            enabled,
            move |s: &mut AppState, tx: &mut Tx| {
                s.toggle_plugin_enabled(&toggle_id, tx);
            },
        ));
        if !plugin.manifest.commands.is_empty() {
            blocks.push(settings_separator());
            blocks.push(
                text("Commands")
                    .font(theme::style(12.0, 620.0))
                    .color(theme::muted())
                    .px(16.0)
                    .pt(10.0)
                    .pb(2.0),
            );
            for command in &plugin.manifest.commands {
                blocks.push(settings_separator());
                blocks.push(settings_plugin_command_row(s, &plugin_id, command));
            }
        }
        if !plugin.manifest.preferences.is_empty() {
            blocks.push(settings_separator());
            blocks.push(
                text("Preferences")
                    .font(theme::style(12.0, 620.0))
                    .color(theme::muted())
                    .px(16.0)
                    .pt(10.0)
                    .pb(2.0),
            );
            if let Some(error) = s.plugin_pref_errors.get(&plugin_id) {
                blocks.push(
                    text(format!("Could not load saved preferences: {error}"))
                        .font(theme::style(11.0, 500.0))
                        .color(theme::error_text())
                        .px(16.0)
                        .pb(4.0)
                        .wrap(),
                );
            }
            for preference in &plugin.manifest.preferences {
                blocks.push(settings_separator());
                blocks.push(settings_plugin_preference_row(s, &plugin_id, preference));
            }
            let save_id = plugin_id.clone();
            blocks.push(settings_separator());
            blocks.push(
                row()
                    .w_full()
                    .px(16.0)
                    .pt(10.0)
                    .pb(12.0)
                    .child(settings_action_button(
                        format!("plugin-pref-save-{plugin_id}"),
                        "Save Preferences",
                        true,
                        move |s: &mut AppState, _tx: &mut Tx| {
                            s.save_plugin_preferences(&save_id);
                        },
                    )),
            );
        }
        blocks.push(settings_separator());
        blocks.push(settings_plugin_permissions(s, plugin));
    }
    col()
        .key(format!("plugin-card-{plugin_id}"))
        .w_full()
        .gap(0.0)
        .radius(15.0)
        .fill(theme::settings_card_fill())
        .border(1.0, theme::settings_card_border())
        .clip_rounded(15.0)
        .children(blocks)
}

fn settings_plugins_installed_tab(s: &AppState) -> El {
    let count = s.plugins.len();
    let enabled = s
        .plugins
        .iter()
        .filter(|plugin| s.plugin_is_enabled(&plugin.manifest.id))
        .count();
    let summary = col()
        .key("plugins-summary")
        .w_full()
        .gap(10.0)
        .padding(8.0)
        .radius(15.0)
        .fill(theme::settings_card_fill())
        .border(1.0, theme::settings_card_border())
        .child(
            row()
                .w_full()
                .px(16.0)
                .py(10.0)
                .gap(12.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(format!(
                                "{count} installed {} · {enabled} enabled",
                                if count == 1 { "plugin" } else { "plugins" }
                            ))
                            .font(theme::style(14.0, 620.0))
                            .color(theme::ink()),
                        )
                        .child(
                            text("Reload to rediscover installed builds and dev folders.")
                                .font(theme::style(11.5, 450.0).lh(16.0))
                                .color(theme::muted())
                                .wrap(),
                        ),
                )
                .child(settings_action_button(
                    "plugins-reload",
                    "Reload Plugins",
                    false,
                    |s: &mut AppState, _tx: &mut Tx| s.reload_plugins_from_settings(),
                )),
        )
        .child(settings_separator())
        .child(settings_toggle_row(
            "plugins-auto-update",
            "Auto-update plugins",
            "Automatically update verified plugins on launch unless new permissions are requested.",
            s.settings.auto_update_plugins,
            |s: &mut AppState, tx: &mut Tx| s.toggle_auto_update_plugins(tx),
        ));
    let mut body = col()
        .key("settings-plugins-installed")
        .w_full()
        .gap(0.0)
        .growth(GrowthSpec::default())
        .child(section_label("Installed plugins").key("plugins-label-installed"))
        .child(summary);
    if !s.plugin_permission_updates.is_empty() {
        let mut rows = Vec::new();
        for update in &s.plugin_permission_updates {
            let review_id = update.plugin_id.clone();
            let added = update.added_permissions.join(", ");
            rows.push(
                row()
                    .w_full()
                    .px(16.0)
                    .py(10.0)
                    .gap(12.0)
                    .center_y()
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text(format!(
                                    "{} v{} -> v{}",
                                    update.plugin_name, update.current_version, update.new_version
                                ))
                                .font(theme::style(13.0, 600.0))
                                .color(theme::warning_text()),
                            )
                            .child(
                                text(format!("New permissions: {added}"))
                                    .font(theme::style(11.5, 460.0).lh(16.0))
                                    .color(theme::muted())
                                    .wrap(),
                            ),
                    )
                    .child(settings_action_button(
                        format!("plugin-review-perm-{}", update.plugin_id),
                        "Review Update",
                        true,
                        move |s: &mut AppState, tx: &mut Tx| {
                            s.review_plugin_permission_update(&review_id, tx);
                        },
                    )),
            );
        }
        body = body.child(
            col()
                .key("plugins-permission-updates-card")
                .w_full()
                .mt(10.0)
                .gap(0.0)
                .radius(15.0)
                .fill(theme::mix(
                    theme::settings_card_fill(),
                    theme::amber(),
                    0.12,
                ))
                .border(1.0, theme::alpha(theme::amber(), 0.50))
                .children(rows),
        );
    }
    if !s.plugin_issues.is_empty() {
        let mut issues = col().w_full().gap(4.0).px(16.0).py(10.0);
        for issue in &s.plugin_issues {
            issues = issues.child(
                text(format!("{}: {}", issue.path.display(), issue.message))
                    .font(theme::style(11.5, 470.0).lh(16.0))
                    .color(theme::warning_text())
                    .wrap(),
            );
        }
        body = body.child(
            col()
                .key("plugins-issues")
                .w_full()
                .mt(10.0)
                .radius(13.0)
                .fill(theme::alpha(theme::warning_text(), 0.08))
                .border(1.0, theme::alpha(theme::warning_text(), 0.28))
                .child(issues),
        );
    }
    if s.plugins.is_empty() {
        body = body.child(el().h(14.0)).child(settings_card(
            "plugins-empty-card",
            vec![
                col()
                    .w_full()
                    .gap(4.0)
                    .px(16.0)
                    .py(12.0)
                    .child(
                        text("No plugins installed yet.")
                            .font(theme::style(13.0, 560.0))
                            .color(theme::ink()),
                    )
                    .child(
                        text("Browse the Marketplace tab to install plugins, or add a dev folder below.")
                            .font(theme::style(12.0, 450.0).lh(17.0))
                            .color(theme::muted())
                            .wrap(),
                    ),
            ],
        ));
    } else {
        for plugin in &s.plugins {
            body = body
                .child(el().h(14.0))
                .child(settings_plugin_card(s, plugin));
        }
    }
    body = body.child(section_label("Dev folders").key("plugins-label-dev-folders"));
    let mut dev_rows = Vec::new();
    if s.settings.plugin_dev_paths.is_empty() {
        dev_rows.push(
            text("No dev folders configured.")
                .font(theme::style(12.0, 450.0))
                .color(theme::muted())
                .px(16.0)
                .py(10.0),
        );
    } else {
        for (index, path) in s.settings.plugin_dev_paths.iter().enumerate() {
            let remove_path = path.clone();
            dev_rows.push(
                row()
                    .key(format!("plugin-dev-path-{index}"))
                    .w_full()
                    .min_h(46.0)
                    .px(16.0)
                    .py(8.0)
                    .gap(10.0)
                    .center_y()
                    .child(
                        text(path.clone())
                            .font(theme::style(12.0, 500.0))
                            .color(theme::ink())
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate(),
                    )
                    .child(settings_action_button(
                        format!("plugin-dev-remove-{index}"),
                        "Remove",
                        false,
                        move |s: &mut AppState, tx: &mut Tx| {
                            s.remove_plugin_dev_folder(&remove_path, tx);
                        },
                    )),
            );
        }
    }
    let add_row = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .px(16.0)
        .py(10.0)
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .h(32.0)
                .px(10.0)
                .radius(8.0)
                .center_y()
                .fill(theme::surface_raised())
                .border(1.0, theme::selection_border())
                .child(
                    text_input(&s.plugin_dev_path_draft, theme::style(12.5, 460.0))
                        .key("plugin-dev-path-input")
                        .label("Add dev folder path")
                        .single_line()
                        .grow(1.0)
                        .color(theme::ink())
                        .placeholder("C:\\dev\\my-plugin", theme::faint())
                        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
                        .on_edit(|s: &mut AppState| &mut s.plugin_dev_path_draft)
                        .on_submit(|s: &mut AppState, tx: &mut Tx| {
                            s.add_plugin_dev_folder(tx);
                        }),
                ),
        )
        .child(settings_action_button(
            "plugin-dev-add",
            "Add Folder",
            false,
            |s: &mut AppState, tx: &mut Tx| s.add_plugin_dev_folder(tx),
        ));
    dev_rows.push(add_row);
    body.child(settings_card("plugins-dev-card", dev_rows))
}

fn marketplace_status_banner(s: &AppState) -> Option<El> {
    let notice = s.marketplace_status.as_ref()?;
    let (fg, bg, border) = match notice.tone {
        NoticeTone::Info => (
            theme::iris_soft(),
            theme::alpha(theme::iris(), 0.13),
            theme::alpha(theme::iris(), 0.28),
        ),
        NoticeTone::Success => (
            theme::mint(),
            theme::alpha(theme::mint(), 0.10),
            theme::alpha(theme::mint(), 0.26),
        ),
        NoticeTone::Error => (
            theme::error_text(),
            theme::alpha(theme::rose(), 0.14),
            theme::alpha(theme::rose(), 0.32),
        ),
    };
    Some(
        row()
            .key("marketplace-status")
            .role("status")
            .label(notice.text.clone())
            .w_full()
            .mt(10.0)
            .px(12.0)
            .py(8.0)
            .gap(8.0)
            .radius(10.0)
            .fill(bg)
            .border(1.0, border)
            .center_y()
            .child(el().size(6.0, 6.0).radius(3.0).fill(fg))
            .child(
                text(notice.text.clone())
                    .font(theme::style(11.5, 550.0))
                    .color(fg)
                    .wrap()
                    .grow(1.0),
            ),
    )
}

fn settings_marketplace_icon(
    s: &AppState,
    plugin: &crate::plugins::marketplace::MarketplacePlugin,
    installed: Option<&crate::plugins::DiscoveredPlugin>,
) -> El {
    let icon_key = plugin
        .icon_url
        .as_deref()
        .map(|icon_url| crate::plugins::artwork::marketplace_icon_cache_key(&plugin.id, icon_url));
    let artwork =
        s.marketplace_icon_for(&plugin.id, plugin.icon_url.as_deref(), installed.is_some());
    let has_artwork = artwork.is_some();
    let content = if let Some((pixels, monochrome)) = artwork {
        let image = el().size(24.0, 24.0).pixels_fit(pixels, SurfaceFit::Fit);
        if monochrome {
            image.pixels_tint(theme::ink())
        } else {
            image
        }
    } else {
        text(theme::monogram(&plugin.name))
            .font(theme::style(13.5, 720.0))
            .color(theme::accent_soft())
    };
    let mount_id = plugin.id.clone();
    row()
        .key(format!(
            "marketplace-icon-{}-{}",
            plugin.id,
            icon_key.as_deref().unwrap_or("none")
        ))
        .size(34.0, 34.0)
        .radius(10.0)
        .shrink_by(0.0)
        .center()
        .fill(if has_artwork {
            theme::surface_raised()
        } else {
            theme::alpha(theme::accent(), 0.13)
        })
        .border(
            1.0,
            if has_artwork {
                theme::selection_border()
            } else {
                theme::alpha(theme::accent(), 0.34)
            },
        )
        .on_mount(move |s: &mut AppState, _tx: &mut Tx| {
            s.queue_marketplace_icon(&mount_id);
        })
        .child(content)
}

fn settings_marketplace_card(
    s: &AppState,
    plugin: &crate::plugins::marketplace::MarketplacePlugin,
) -> El {
    use crate::plugins::marketplace::{is_verified_marketplace_plugin, version_is_newer};
    let installed = s
        .plugins
        .iter()
        .find(|installed| installed.manifest.id == plugin.id);
    let is_dev = installed.is_some_and(|installed| installed.is_dev);
    let is_busy = s.marketplace_busy_plugin.as_deref() == Some(plugin.id.as_str());
    let verified = is_verified_marketplace_plugin(&s.settings.plugin_registry_url, plugin);
    let has_tags = plugin.default_keyword.is_some() || plugin.default_hotkey.is_some();
    let installed_pill = |plugin_id: &str| {
        settings_plugin_pill(
            "INSTALLED",
            theme::green_soft(),
            theme::alpha(theme::prompt_green(), 0.14),
            theme::alpha(theme::prompt_green(), 0.36),
        )
        .key(format!("marketplace-installed-{plugin_id}"))
    };
    let mut tags = row().gap(6.0).flex_wrap();
    if let Some(keyword) = &plugin.default_keyword {
        tags = tags.child(settings_meta_pill(
            format!("keyword: {keyword}"),
            theme::accent_soft(),
            theme::alpha(theme::accent(), 0.14),
            theme::alpha(theme::accent(), 0.36),
        ));
    }
    if let Some(hotkey) = &plugin.default_hotkey {
        tags = tags.child(settings_meta_pill(
            format!("hotkey: {hotkey}"),
            theme::accent_soft(),
            theme::alpha(theme::accent(), 0.14),
            theme::alpha(theme::accent(), 0.36),
        ));
    }
    let mut info = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .child(
            row()
                .gap(7.0)
                .center_y()
                .child(settings_marketplace_icon(s, plugin, installed))
                .child(
                    row()
                        .gap(7.0)
                        .center_y()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(
                            text(plugin.name.clone())
                                .font(theme::style(14.0, 640.0))
                                .color(theme::ink())
                                .truncate(),
                        )
                        .child(
                            text(format!("v{}", plugin.version))
                                .font(theme::style(11.0, 540.0))
                                .color(theme::muted()),
                        ),
                ),
        )
        .child(settings_plugin_author_row(
            &plugin.id,
            &plugin.author,
            verified,
        ))
        .child(
            text(plugin.description.clone())
                .font(theme::style(12.0, 450.0).lh(17.0))
                .color(theme::muted())
                .wrap(),
        );
    if has_tags {
        info = info.child(tags);
    }
    info = info.child(
        row()
            .gap(6.0)
            .center_y()
            .flex_wrap()
            .child(
                text("Permissions")
                    .font(theme::style(11.5, 580.0))
                    .color(theme::muted()),
            )
            .child(settings_permission_pills(&plugin.permissions)),
    );
    let mut action_col = col().items_end().gap(6.0).shrink_by(0.0);
    if is_busy {
        action_col = action_col.child(settings_plugin_pill(
            "Installing...",
            theme::accent_soft(),
            theme::alpha(theme::accent(), 0.12),
            theme::alpha(theme::accent(), 0.34),
        ));
    } else if is_dev {
        action_col = action_col.child(settings_plugin_pill(
            "DEV BUILD",
            theme::muted(),
            theme::veil(0.05),
            theme::border_soft(),
        ));
    } else if let Some(installed) = installed {
        if version_is_newer(&installed.manifest.version, &plugin.version) {
            let install_id = plugin.id.clone();
            action_col = action_col.child(settings_action_button(
                format!("marketplace-action-{}", plugin.id),
                format!("Update to v{}", plugin.version),
                true,
                move |s: &mut AppState, _tx: &mut Tx| {
                    s.request_marketplace_install_review(&install_id);
                },
            ));
        } else {
            action_col = action_col.child(installed_pill(&plugin.id));
        }
    } else if plugin.artifact_for_current_platform().is_none() {
        action_col = action_col.child(settings_plugin_pill(
            "Unavailable",
            theme::muted(),
            theme::veil(0.05),
            theme::border_soft(),
        ));
    } else {
        let install_id = plugin.id.clone();
        action_col = action_col.child(settings_action_button(
            format!("marketplace-action-{}", plugin.id),
            "Install",
            true,
            move |s: &mut AppState, _tx: &mut Tx| {
                s.request_marketplace_install_review(&install_id);
            },
        ));
    }
    let header = row()
        .w_full()
        .gap(12.0)
        .center_y()
        .px(16.0)
        .py(12.0)
        .child(info)
        .child(action_col);
    let mut blocks = vec![header];
    if s.marketplace_confirm_install.as_deref() == Some(plugin.id.as_str()) {
        let artifact = plugin.artifact_for_current_platform();
        let permission_summary = settings_permission_summary(&plugin.permissions);
        let sha_summary = artifact
            .map(|artifact| {
                let short: String = artifact.sha256.chars().take(8).collect();
                format!("sha256: {short}...")
            })
            .unwrap_or_else(|| "No build for this platform".to_owned());
        let confirm_id = plugin.id.clone();
        blocks.push(settings_separator());
        blocks.push(
            col()
                .w_full()
                .gap(8.0)
                .px(16.0)
                .py(12.0)
                .child(
                    text("Confirm install")
                        .font(theme::style(12.5, 620.0))
                        .color(theme::ink()),
                )
                .child(
                    text(format!("Requested permissions: {permission_summary}"))
                        .font(theme::style(11.5, 460.0).lh(16.0))
                        .color(theme::muted())
                        .wrap(),
                )
                .children(directory_preference_note(plugin).map(|note| {
                    text(note)
                        .font(theme::style(11.5, 460.0).lh(16.0))
                        .color(theme::muted())
                        .wrap()
                }))
                .children(
                    s.plugin_permission_updates
                        .iter()
                        .find(|update| update.plugin_id == plugin.id)
                        .map(|update| {
                            text(format!(
                                "New permissions requested: {}",
                                update.added_permissions.join(", ")
                            ))
                            .font(theme::style(11.5, 560.0).lh(16.0))
                            .color(theme::warning_text())
                            .wrap()
                        }),
                )
                .child(
                    text(sha_summary)
                        .font(theme::style(11.0, 500.0))
                        .color(theme::faint()),
                )
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(settings_action_button(
                            format!("marketplace-confirm-{}", plugin.id),
                            "Confirm Install",
                            true,
                            move |s: &mut AppState, tx: &mut Tx| {
                                s.confirm_marketplace_install(&confirm_id, tx);
                            },
                        ))
                        .child(settings_action_button(
                            format!("marketplace-cancel-{}", plugin.id),
                            "Cancel",
                            false,
                            |s: &mut AppState, _tx: &mut Tx| s.cancel_marketplace_install(),
                        )),
                ),
        );
    }
    col()
        .key(format!("marketplace-card-{}", plugin.id))
        .w_full()
        .gap(0.0)
        .radius(15.0)
        .fill(theme::settings_card_fill())
        .border(1.0, theme::settings_card_border())
        .clip_rounded(15.0)
        .children(blocks)
}

fn settings_plugins_marketplace_tab(s: &AppState) -> El {
    let query = s.marketplace_search.text.trim().to_ascii_lowercase();
    let filtered: Vec<_> = s
        .marketplace_plugins
        .iter()
        .filter(|plugin| {
            query.is_empty()
                || plugin.name.to_ascii_lowercase().contains(&query)
                || plugin.description.to_ascii_lowercase().contains(&query)
                || plugin.author.to_ascii_lowercase().contains(&query)
                || plugin
                    .default_keyword
                    .as_deref()
                    .is_some_and(|keyword| keyword.to_ascii_lowercase().contains(&query))
        })
        .collect();
    let count_label = if s.marketplace_loading {
        "Loading marketplace...".to_owned()
    } else if query.is_empty() {
        format!(
            "{} available {}",
            s.marketplace_plugins.len(),
            if s.marketplace_plugins.len() == 1 {
                "plugin"
            } else {
                "plugins"
            }
        )
    } else {
        format!(
            "{} of {} plugins match",
            filtered.len(),
            s.marketplace_plugins.len()
        )
    };
    let topbar = col()
        .key("marketplace-topbar")
        .w_full()
        .gap(10.0)
        .padding(8.0)
        .radius(15.0)
        .fill(theme::settings_card_fill())
        .border(1.0, theme::settings_card_border())
        .child(
            row()
                .w_full()
                .gap(10.0)
                .center_y()
                .px(8.0)
                .py(4.0)
                .child(
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .h(34.0)
                        .px(10.0)
                        .radius(9.0)
                        .center_y()
                        .fill(theme::surface_raised())
                        .border(1.0, theme::selection_border())
                        .child(
                            text_input(&s.marketplace_search, theme::style(12.5, 460.0))
                                .key("marketplace-search-input")
                                .label("Search marketplace")
                                .single_line()
                                .grow(1.0)
                                .color(theme::ink())
                                .placeholder(
                                    "Search plugins, authors, or keywords...",
                                    theme::faint(),
                                )
                                .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
                                .on_edit(|s: &mut AppState| &mut s.marketplace_search),
                        ),
                )
                .child(settings_action_button(
                    "marketplace-refresh",
                    if s.marketplace_loading {
                        "Refreshing..."
                    } else {
                        "Refresh"
                    },
                    false,
                    |s: &mut AppState, tx: &mut Tx| s.refresh_marketplace(tx),
                )),
        )
        .child(
            row().w_full().px(8.0).pb(2.0).gap(8.0).center_y().child(
                text(count_label)
                    .font(theme::style(11.5, 500.0))
                    .color(theme::muted()),
            ),
        );
    let mut body = col()
        .key("settings-plugins-marketplace")
        .w_full()
        .gap(0.0)
        .growth(GrowthSpec::default())
        .virtualize(180.0)
        .child(section_label("Plugin Marketplace").key("plugins-label-marketplace"))
        .child(topbar);
    if let Some(error) = &s.marketplace_error {
        body = body.child(
            col()
                .key("marketplace-error")
                .w_full()
                .mt(10.0)
                .px(12.0)
                .py(9.0)
                .radius(10.0)
                .fill(theme::alpha(theme::warning_text(), 0.08))
                .border(1.0, theme::alpha(theme::warning_text(), 0.28))
                .child(
                    text(error.clone())
                        .font(theme::style(11.5, 500.0).lh(16.0))
                        .color(theme::warning_text())
                        .wrap(),
                ),
        );
    }
    if let Some(banner) = marketplace_status_banner(s) {
        body = body.child(banner);
    }
    if s.marketplace_loading && s.marketplace_plugins.is_empty() {
        body = body
            .child(el().key("marketplace-loading-spacer").h(14.0))
            .child(settings_card(
                "marketplace-loading-card",
                vec![
                    row()
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .px(16.0)
                        .py(14.0)
                        .child(el().size(8.0, 8.0).radius(4.0).fill(theme::accent()))
                        .child(
                            text("Loading plugin catalog...")
                                .font(theme::style(12.5, 500.0))
                                .color(theme::muted()),
                        ),
                ],
            ));
    } else if filtered.is_empty() {
        body = body
            .child(el().key("marketplace-empty-spacer").h(14.0))
            .child(settings_card(
                "marketplace-empty-card",
                vec![
                    text(if query.is_empty() {
                        "No plugins are available in the registry yet."
                    } else {
                        "No plugins match your search."
                    })
                    .font(theme::style(12.5, 500.0).lh(17.0))
                    .color(theme::muted())
                    .px(16.0)
                    .py(14.0)
                    .wrap(),
                ],
            ));
    } else {
        for plugin in filtered {
            body = body
                .child(
                    el().key(format!("marketplace-spacer-{}", plugin.id))
                        .h(14.0),
                )
                .child(settings_marketplace_card(s, plugin));
        }
    }
    body
}

fn settings_plugins_tab(s: &AppState) -> El {
    match s.plugin_settings_subtab {
        crate::model::PluginSettingsSubTab::Installed => settings_plugins_installed_tab(s),
        crate::model::PluginSettingsSubTab::Marketplace => settings_plugins_marketplace_tab(s),
    }
}

fn settings_keyword_rows(s: &AppState) -> Vec<El> {
    crate::model::VIEW_SCOPES
        .iter()
        .map(|&scope| {
            let keyword = crate::model::view_keyword_for(scope, &s.local.view_keywords);
            let edit_key = format!("hotkeys-keyword-edit-{}", scope.key());
            let opener = edit_key.clone();
            let secondary: Vec<&str> = crate::model::VIEW_KEYWORDS
                .iter()
                .filter(|&&(k, owner)| {
                    owner == scope && k != scope.view_keyword() && !k.eq_ignore_ascii_case(&keyword)
                })
                .map(|&(k, _)| k)
                .collect();
            let subtitle = if secondary.is_empty() {
                "Root keyword that opens this view.".to_owned()
            } else {
                format!("Root keyword; also accepts {}.", secondary.join(", "))
            };
            row()
                .key(format!("hotkeys-keyword-{}", scope.key()))
                .w_full()
                .min_h(58.0)
                .px(16.0)
                .py(10.0)
                .gap(12.0)
                .radius(9.0)
                .center_y()
                .hover_fill(theme::veil(0.045))
                .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.42))
                .child(alias_badge(&keyword))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(scope.view_title().unwrap_or(scope.label()))
                                .font(theme::style(13.5, 540.0))
                                .color(theme::ink())
                                .truncate(),
                        )
                        .child(
                            text(subtitle)
                                .font(theme::style(11.5, 450.0).lh(16.0))
                                .color(theme::muted())
                                .wrap(),
                        ),
                )
                .child(settings_action_button(
                    edit_key,
                    "Edit Keyword",
                    false,
                    move |s: &mut AppState, tx: &mut Tx| {
                        s.open_view_keyword_modal(scope, Some(opener.clone()), tx);
                    },
                ))
        })
        .collect()
}

fn settings_alias_list_rows(
    s: &AppState,
    row_prefix: &'static str,
    edit_prefix: &'static str,
    removable: bool,
) -> Vec<El> {
    let aliases = s.managed_aliases();
    if aliases.is_empty() {
        return vec![
            text("No custom aliases yet. Highlight any app, command, snippet, or built-in and press Ctrl+K → Set Alias…")
                .font(theme::style(12.5, 450.0).lh(17.0))
                .color(theme::muted())
                .wrap()
                .px(16.0)
                .py(12.0),
        ];
    }
    let mut rows = Vec::new();
    for (index, (id, alias, label)) in aliases.iter().enumerate() {
        let edit_key = format!("{edit_prefix}{index}");
        let edit_id = id.clone();
        let edit_label = label.clone();
        let opener = edit_key.clone();
        let mut actions = row().gap(8.0).center_y().child(settings_action_button(
            edit_key,
            "Edit Alias",
            false,
            move |s: &mut AppState, tx: &mut Tx| {
                s.open_alias_modal_with_opener(
                    edit_id.clone(),
                    edit_label.clone(),
                    Some(opener.clone()),
                    tx,
                );
            },
        ));
        if removable {
            let remove_id = id.clone();
            actions = actions.child(settings_action_button(
                format!("alias-remove-{index}"),
                "Remove",
                false,
                move |s: &mut AppState, _tx: &mut Tx| s.remove_alias(&remove_id),
            ));
        }
        rows.push(
            row()
                .key(format!("{row_prefix}{index}"))
                .w_full()
                .min_h(58.0)
                .px(16.0)
                .py(10.0)
                .gap(12.0)
                .radius(9.0)
                .center_y()
                .hover_fill(theme::veil(0.045))
                .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.42))
                .child(alias_badge(alias))
                .child(
                    text(label.clone())
                        .font(theme::style(13.5, 540.0))
                        .color(theme::ink())
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(actions),
        );
    }
    rows
}

fn settings_aliases_tab(s: &AppState) -> El {
    let alias_rows = settings_alias_list_rows(s, "alias-row-", "alias-edit-", true);

    let items = s.managed_items();
    let mut managed_rows = Vec::new();
    if items.is_empty() {
        managed_rows.push(
            text("Nothing pinned or hidden yet. Press Ctrl+K on any row to Pin or Hide it.")
                .font(theme::style(12.5, 450.0).lh(17.0))
                .color(theme::muted())
                .wrap()
                .px(16.0)
                .py(12.0),
        );
    } else {
        for (index, (id, label, pinned, hidden)) in items.iter().enumerate() {
            let id_clone = id.clone();
            let mut actions = row().gap(8.0).center_y();
            if *pinned {
                actions = actions.child(settings_action_button(
                    format!("manage-unpin-{index}"),
                    "Unpin",
                    false,
                    move |s: &mut AppState, tx: &mut Tx| s.unpin_item(&id_clone, tx),
                ));
            }
            if *hidden {
                let id_clone = id.clone();
                actions = actions.child(settings_action_button(
                    format!("manage-unhide-{index}"),
                    "Unhide",
                    true,
                    move |s: &mut AppState, tx: &mut Tx| s.unhide_item(&id_clone, tx),
                ));
            }
            managed_rows.push(
                row()
                    .key(format!("managed-{index}"))
                    .role("listitem")
                    .w_full()
                    .min_h(58.0)
                    .px(16.0)
                    .py(10.0)
                    .gap(12.0)
                    .radius(9.0)
                    .hover_fill(theme::veil(0.045))
                    .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.42))
                    .center_y()
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text(label.clone())
                                    .font(theme::style(13.5, 540.0))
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
                                .font(theme::style(11.0, 550.0))
                                .color(theme::faint()),
                            ),
                    )
                    .child(actions),
            );
        }
    }

    col()
        .key("settings-aliases")
        .w_full()
        .gap(0.0)
        .growth(GrowthSpec::default())
        .virtualize(160.0)
        .child(section_label("Custom aliases").key("aliases-label-custom"))
        .child(settings_card("aliases-custom-card", alias_rows))
        .child(section_label("Pinned & hidden").key("aliases-label-managed"))
        .child(settings_card("aliases-managed-card", managed_rows))
}

fn settings_diagnostics_tab(s: &AppState) -> El {
    let app_count = s.catalog.apps.len();
    let maintenance = s
        .catalog
        .apps
        .iter()
        .filter(|a| a.tier == crate::model::AppTier::Noise)
        .count();
    let tools = s
        .catalog
        .apps
        .iter()
        .filter(|a| a.tier == crate::model::AppTier::Tool)
        .count();
    let command_count = s.catalog.commands.len();
    let snippet_count = s.catalog.snippets.len();
    let images = s
        .clipboard
        .read()
        .entries
        .iter()
        .filter(|c| c.kind == ClipKind::Image)
        .count();
    let image_noun = if images == 1 { "image" } else { "images" };
    let clipboard_count = s.clipboard.len();
    let config_path = s
        .paths
        .settings
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "Unavailable in headless mode".to_owned());
    let commands_path = s
        .paths
        .commands
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "Unavailable in headless mode".to_owned());
    let data_path = s
        .paths
        .clipboard
        .as_deref()
        .or(s.paths.state.as_deref())
        .or(s.paths.usage.as_deref())
        .and_then(|p| p.parent())
        .or(s.paths.config_dir.as_deref())
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "Unavailable in headless mode".to_owned());
    let file_roots = s.effective_file_roots();
    let file_search = if !s.settings.file_search {
        "Off".to_owned()
    } else if file_roots.is_empty() {
        "On (no folders found)".to_owned()
    } else if s.file_privileged_loading {
        "Indexing privileged routes (waiting for administrator approval)".to_owned()
    } else if s.files_loading {
        format!(
            "Indexing {} folder(s)… {} files found",
            file_roots.len(),
            crate::model::format_count(s.file_scan_files_found)
        )
    } else if !s.file_privileged_routes.is_empty() {
        format!(
            "{} files · {} folder(s) · {} privileged skipped",
            crate::model::format_count(s.files.len()),
            file_roots.len(),
            s.file_privileged_routes.len()
        )
    } else {
        format!(
            "{} files · {} folder(s)",
            crate::model::format_count(s.files.len()),
            file_roots.len()
        )
    };

    let issues = s.persistent_issues();
    let mut view = col()
        .w_full()
        .gap(1.0)
        .growth(GrowthSpec::default())
        .virtualize(52.0)
        .child(
            section_label("Index & runtime")
                .key("diag-label-index")
                .px(16.0),
        )
        .child(settings_separated_block(
            "diag-block-apps",
            stat_row(
                "Applications indexed",
                format!("{app_count} ({tools} tools - {maintenance} noise filtered)"),
            )
            .key("diag-stat-apps"),
        ))
        .child(settings_separated_block(
            "diag-block-commands",
            stat_row(
                "Custom commands & quicklinks",
                format!("{command_count} commands - {snippet_count} snippets"),
            )
            .key("diag-stat-commands"),
        ))
        .child(settings_separated_block(
            "diag-block-windows",
            stat_row("Open windows", s.window_count.to_string()).key("diag-stat-windows"),
        ))
        .child(settings_separated_block(
            "diag-block-clipboard",
            stat_row(
                "Clipboard history",
                format!("{clipboard_count} entries - {images} {image_noun}"),
            )
            .key("diag-stat-clipboard"),
        ))
        .child(settings_separated_block(
            "diag-block-files",
            stat_row("File search", file_search).key("diag-stat-files"),
        ))
        .child(
            section_label("Locations")
                .key("diag-label-locations")
                .px(16.0),
        )
        .child(settings_separated_block(
            "diag-block-config",
            stat_row("config.toml", config_path).key("diag-stat-config"),
        ))
        .child(settings_separated_block(
            "diag-block-commands-path",
            stat_row("commands.toml", commands_path).key("diag-stat-commands-path"),
        ))
        .child(settings_separated_block(
            "diag-block-data",
            stat_row("Data folder", data_path).key("diag-stat-data"),
        ));
    let edit_commands = small_button("settings-edit-commands", "Edit commands.toml", false)
        .on_press(|s: &mut AppState, _tx: &mut Tx| {
            if let Some(path) = s.paths.commands.clone()
                && let Err(err) = s.host.open_in_editor(&path)
            {
                s.settings_notice = Some(crate::model::Notice::error(format!(
                    "Could not open commands.toml: {err}"
                )));
            }
        });
    let edit_config = small_button("settings-edit-config", "Edit config.toml", false).on_press(
        |s: &mut AppState, _tx: &mut Tx| {
            if let Some(path) = s.paths.settings.clone()
                && let Err(err) = s.host.open_in_editor(&path)
            {
                s.settings_notice = Some(crate::model::Notice::error(format!(
                    "Could not open config.toml: {err}"
                )));
            }
        },
    );
    let open_folder = small_button("settings-open-folder", "Open folder", false).on_press(
        |s: &mut AppState, _tx: &mut Tx| {
            if let Some(path) = s.paths.config_dir.clone()
                && let Err(err) = s.host.open_folder(&path)
            {
                s.settings_notice = Some(crate::model::Notice::error(format!(
                    "Could not open config folder: {err}"
                )));
            }
        },
    );

    if !issues.is_empty() {
        view = view.child(section_label("Issues").key("diag-label-issues").px(16.0));
        for (index, issue) in issues.into_iter().enumerate() {
            view = view.child(
                text(issue)
                    .key(format!("diag-issue-{index}"))
                    .font(theme::style(12.0, 480.0).lh(17.0))
                    .color(theme::amber())
                    .px(16.0)
                    .py(6.0)
                    .wrap(),
            );
        }
    }
    let inner = view
        .child(
            section_label("Advanced (local files)")
                .key("diag-label-advanced")
                .px(16.0),
        )
        .child(
            row()
                .key("diag-actions")
                .w_full()
                .gap(10.0)
                .px(16.0)
                .py(12.0)
                .flex_wrap()
                .children([open_folder, edit_commands, edit_config]),
        );
    col()
        .key("settings-diagnostics")
        .w_full()
        .child(settings_card("diagnostics-card", vec![inner]))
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
