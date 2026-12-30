use super::*;

// ---- Header & view chrome --------------------------------------------------------------------

/// Shared 16 pt outline icon size inside the 24 pt result tiles.
pub(super) const TOOL_ICON_SIZE: f32 = 16.0;

pub(super) fn scope_icon(scope: Scope, color: Color) -> El {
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

pub(super) fn row_enter_anim(s: &AppState, dy: f32) -> Transition {
    if s.search.tab_switch_anim {
        tab_enter_anim(0.0, dy.min(2.0))
    } else {
        enter_anim(0.0, dy)
    }
}

fn brand_mark(s: &AppState) -> El {
    let has_eval = s.search.results.first().is_some_and(|r| r.eval.is_some());
    let typing = !s.search.query.text.is_empty();
    let dot_color = match s.search.scope {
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
        .child(if s.search.scope == Scope::All {
            el().pr(5.0)
                .child(crate::ui_icons::icon("runecall-rune", 24.0, theme::ink()))
        } else {
            scope_icon(s.search.scope, theme::ink())
        })
        .child(
            // Key flips on each character so the dot gives a crisp, tiny pulse as you type.
            el().key(format!("brand-dot-{}", s.search.query.text.len() % 2))
                .pin(
                    None,
                    if s.search.scope == Scope::All {
                        None
                    } else {
                        Some(5.0)
                    },
                    Some(if s.search.scope == Scope::All {
                        7.0
                    } else {
                        5.0
                    }),
                    if s.search.scope == Scope::All {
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

pub(super) fn text_glow(el: El) -> El {
    let (radius, color) = theme::text_glow();
    el.text_shadow(0.0, 0.0, radius, color)
}

fn plugin_query_placeholder(s: &AppState) -> Option<String> {
    if s.overlays.subview != Some(SubView::Plugin) {
        return None;
    }
    let plugin = s.plugins.view.as_ref()?;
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
    if s.overlays.subview == Some(SubView::Weather) {
        &s.weather.city_query
    } else {
        &s.search.query
    }
}

pub(super) fn header(s: &AppState) -> El {
    let placeholder = if s.overlays.subview == Some(SubView::Weather) {
        "Search for a city...".to_owned()
    } else {
        plugin_query_placeholder(s).unwrap_or_else(|| placeholder_for(s.search.scope).to_owned())
    };
    let active_key = if s.overlays.modal != Modal::None {
        None
    } else if s.overlays.subview == Some(SubView::Plugin) {
        s.plugins.view.as_ref().and_then(|view| {
            if view.pending_confirm.is_some()
                || view.action_panel_open
                || view.context_menu.is_some()
                || view.selected_is_load_more()
            {
                return None;
            }
            let entry = view.top()?;
            if entry.selected_index >= view.current_item_count() {
                return None;
            }
            match entry.view {
                runecall_plugin_proto::ui::View::List(_) => {
                    Some(format!("plugin-list-item-{}", entry.selected_index))
                }
                runecall_plugin_proto::ui::View::Grid(_) => {
                    Some(format!("plugin-grid-item-{}", entry.selected_index))
                }
                _ => None,
            }
        })
    } else if s.overlays.subview.is_some() {
        None
    } else if s.overlays.panel_open && s.overlays.panel_selected < s.overlays.panel_actions.len() {
        Some(format!("panel-{}", s.overlays.panel_selected))
    } else if s.search.scope == Scope::Emoji {
        s.selected_row()
            .map(|row| format!("emoji-cell-{}", row.id.replace(':', "-")))
    } else if s.selected_row().is_some() {
        Some(s.anchor_key(s.search.selected))
    } else {
        None
    };
    let use_highlight_overlay = s.settings.evaluation.syntax_highlighting
        && s.overlays.subview.is_none()
        && !s.search.query.text.is_empty()
        && s.search.query.text.is_ascii()
        && s.search.query.text.len() <= 48
        && !s.search.query.text.contains('\n')
        && (s.search.results.first().is_some_and(|r| r.eval.is_some())
            || s.search.query.text.trim_start().starts_with('=')
            || s.eval.live_intent_active);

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
            if s.overlays.subview == Some(SubView::Weather) {
                &mut s.weather.city_query
            } else {
                &mut s.search.query
            }
        })
        .on_input_change(|s: &mut AppState, tx: &mut Tx| {
            if s.overlays.subview == Some(SubView::Weather) {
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
    if s.overlays.modal == Modal::None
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
                    let tokens = crate::eval::tokenize(&s.search.query.text);
                    let spans = eval_token_spans(&s.search.query.text, &tokens);
                    text(s.search.query.text.clone())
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

    let settings_active = s.settings_ui.window_open;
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

    let leading = if s.search.scope != Scope::All && s.overlays.subview.is_none() {
        view_breadcrumb(s)
    } else if s.overlays.subview == Some(SubView::Weather) {
        weather_breadcrumb(s)
    } else if s.overlays.subview == Some(SubView::Plugin) && s.plugins.view.is_some() {
        plugin_breadcrumb(s)
    } else {
        brand_mark(s)
    };
    let trailing = if s.overlays.subview == Some(SubView::Weather) {
        row()
            .key("weather-header-trailing")
            .gap(8.0)
            .center_y()
            .child(weather_unit_bar(s, s.weather_display_imperial()))
            .child(settings_btn)
    } else {
        settings_btn
    };
    let weather_header = s.overlays.subview == Some(SubView::Weather);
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
    let scope = s.search.scope;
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
    let Some(plugin) = s.plugins.view.as_ref() else {
        return brand_mark(s);
    };
    let command = s
        .plugins
        .installed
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
    let show_file_scan = s.files.index.loading
        && (s.search.scope == Scope::Files
            || (s.search.scope == Scope::All && file_index::has_file_prefix(&s.search.query.text)));
    let trimmed_query = s.search.query.text.trim();
    let bare_file_hint = s.search.scope == Scope::All
        && s.settings.file_search
        && trimmed_query.eq_ignore_ascii_case("f");
    let pending_file_query = s.search.scope == Scope::All
        && s.settings.file_search
        && file_index::has_file_prefix(&s.search.query.text)
        && !file_index::has_explicit_file_prefix(&s.search.query.text);
    let searching_files = s.settings.file_search
        && s.search.status_visible
        && !s.files.index.loading
        && ((s.search.scope == Scope::Files && !trimmed_query.is_empty())
            || (s.search.scope == Scope::All
                && file_index::has_explicit_file_prefix(&s.search.query.text)));
    let loading_index_label = if s.files.index.dirs_scanned > 0 || s.files.index.files_found > 0 {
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
    } else if s.catalog.apps_loading {
        Some(("index-status", "Indexing apps…", theme::iris_soft()))
    } else if s.search.scope == Scope::Clipboard && s.clipboard.paused {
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
pub(super) fn search_status_wake(s: &AppState) -> El {
    el().key(format!(
        "search-status-wake-{}-{}-{}",
        s.search.generation,
        u8::from(s.search.pending),
        u8::from(s.search.status_visible)
    ))
    .w_full()
    .h(0.0)
    .on_mount(|s: &mut AppState, tx: &mut Tx| s.schedule_search_status_wake(tx))
}

pub(super) fn quicklink_arg_bar(s: &AppState) -> Option<El> {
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

pub(super) fn issue_banners(s: &AppState) -> Vec<El> {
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

pub(super) fn plugin_permission_update_banner(s: &AppState) -> Vec<El> {
    if s.overlays.subview.is_some()
        || s.plugins.updates.permission_updates.is_empty()
        || s.plugins.updates.permission_banner_dismissed
    {
        return Vec::new();
    }
    let first = &s.plugins.updates.permission_updates[0];
    let first_id = first.plugin_id.clone();
    let count = s.plugins.updates.permission_updates.len();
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

pub(super) fn notice_strip(notice: Option<&crate::model::Notice>) -> Option<El> {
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
