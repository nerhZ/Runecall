use super::*;

// ---- Action Drawer ---------------------------------------------------------------------------

/// WGSL source for the rotating border glow on the footer Actions pill.
const ACTION_GLOW_SHADER: &str = include_str!("../action_glow.wgsl");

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

pub(super) fn action_glow_env(cx: &Cx<AppState>) -> ActionGlowEnv {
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

pub(super) fn row_action_cue(trigger: &'static str) -> El {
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

pub(super) fn footer_actions_button(
    s: &AppState,
    trigger: &'static str,
    glow: ActionGlowEnv,
) -> El {
    footer_actions_button_with_handler(
        trigger,
        s.overlays.panel_actions.len(),
        glow,
        |s: &mut AppState, tx: &mut Tx| {
            if s.overlays.panel_open {
                s.close_panel(tx);
            } else {
                let _ = s.open_panel(tx);
            }
        },
    )
}

pub(super) fn plugin_footer_actions_button(action_count: usize, glow: ActionGlowEnv) -> El {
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

pub(super) fn action_drawer_overlay(s: &AppState) -> El {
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
    let mut filter = text_input(&s.overlays.panel_filter, theme::style(11.5, 460.0))
        .key("panel-filter")
        .label("Filter actions")
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(theme::ink())
        .placeholder("Filter actions...", theme::faint())
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(|s: &mut AppState| &mut s.overlays.panel_filter)
        .on_input_change(|s: &mut AppState, tx: &mut Tx| s.on_panel_filter_changed(tx))
        .on_input_key(on_panel_filter_key);
    if s.overlays.panel_selected < s.overlays.panel_actions.len() {
        filter = filter.active_descendant(format!("panel-{}", s.overlays.panel_selected));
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
    if s.overlays.panel_actions.is_empty() {
        actions = actions.child(
            col().w_full().py(16.0).center().child(
                text("No matching actions")
                    .font(theme::style(11.0, 480.0))
                    .color(theme::faint()),
            ),
        );
    }
    for (index, action) in s.overlays.panel_actions.iter().copied().enumerate() {
        let selected = index == s.overlays.panel_selected;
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
            if !s.scroll.panel.update(pos.offset[1], pos.max[1]) {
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
            s.scroll.panel.fades(),
            0.06,
            0.08,
        ))
}
