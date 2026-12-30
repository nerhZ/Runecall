use super::*;

pub(crate) const CONTEXT_MENU_WIDTH: f32 = 264.0;
pub(crate) const CONTEXT_MENU_MARGIN: f32 = 10.0;
pub(crate) const CONTEXT_MENU_PAD: f32 = 6.0;
pub(crate) const CONTEXT_MENU_ITEM_H: f32 = 30.0;
pub(crate) const CONTEXT_MENU_ITEM_GAP: f32 = 2.0;
pub(crate) const CONTEXT_MENU_SEP_H: f32 = 9.0;
pub(crate) const CONTEXT_MENU_SECTION_H: f32 = 20.0;
pub(crate) const CONTEXT_MENU_MAX_H: f32 = 460.0;

/// Compute the top-left window position for a floating context menu anchored at `anchor`,
/// flipping left/above when overflowing and clamping cleanly inside `window_size` with `margin`.
pub(crate) fn place_context_menu(
    anchor: (f32, f32),
    menu_size: (f32, f32),
    window_size: (f32, f32),
    margin: f32,
) -> (f32, f32) {
    let safe_margin = if margin.is_finite() {
        margin.max(0.0)
    } else {
        0.0
    };
    let win_w = if window_size.0.is_finite() {
        window_size.0.max(0.0)
    } else {
        0.0
    };
    let win_h = if window_size.1.is_finite() {
        window_size.1.max(0.0)
    } else {
        0.0
    };
    let menu_w = if menu_size.0.is_finite() {
        menu_size.0.max(0.0)
    } else {
        0.0
    };
    let menu_h = if menu_size.1.is_finite() {
        menu_size.1.max(0.0)
    } else {
        0.0
    };
    let ax = if anchor.0.is_finite() {
        anchor.0
    } else {
        safe_margin
    };
    let ay = if anchor.1.is_finite() {
        anchor.1
    } else {
        safe_margin
    };

    let max_x = (win_w - safe_margin - menu_w).max(safe_margin);
    let max_y = (win_h - safe_margin - menu_h).max(safe_margin);
    let mut x = ax;
    if x + menu_w > win_w - safe_margin && ax - menu_w >= safe_margin {
        x = ax - menu_w;
    }
    let mut y = ay;
    if y + menu_h > win_h - safe_margin && ay - menu_h >= safe_margin {
        y = ay - menu_h;
    }
    (
        x.clamp(safe_margin, max_x).round(),
        y.clamp(safe_margin, max_y).round(),
    )
}

pub(crate) fn has_destructive_separator(
    actions: &[crate::model::PanelAction],
    index: usize,
) -> bool {
    index > 0
        && actions.get(index).is_some_and(|a| a.destructive())
        && actions.get(index - 1).is_some_and(|a| !a.destructive())
}

pub(crate) fn estimate_panel_menu_height(actions: &[crate::model::PanelAction]) -> (f32, bool) {
    let mut content_h = 0.0;
    for index in 0..actions.len() {
        if index > 0 {
            content_h += CONTEXT_MENU_ITEM_GAP;
        }
        if has_destructive_separator(actions, index) {
            content_h += CONTEXT_MENU_SEP_H + CONTEXT_MENU_ITEM_GAP;
        }
        content_h += CONTEXT_MENU_ITEM_H;
    }
    let border_pad = CONTEXT_MENU_PAD * 2.0 + 2.0;
    let total = content_h + border_pad;
    let max_h = CONTEXT_MENU_MAX_H
        .min((WINDOW_SIZE.1 - 2.0 * CONTEXT_MENU_MARGIN).max(CONTEXT_MENU_ITEM_H));
    if total > max_h {
        (max_h, true)
    } else {
        (total, false)
    }
}

pub(crate) fn context_menu_divider(key: String) -> El {
    el().key(key)
        .w_full()
        .h(CONTEXT_MENU_SEP_H)
        .px(8.0)
        .center_y()
        .child(el().w_full().h(1.0).fill(theme::border_faint()))
}

pub(crate) struct ContextMenuShellSpec {
    pub(crate) scrim_key: &'static str,
    pub(crate) menu_key: &'static str,
    pub(crate) label: &'static str,
    pub(crate) active_descendant: Option<String>,
    pub(crate) anchor: (f32, f32),
    pub(crate) menu_h: f32,
}

pub(crate) fn context_menu_shell(
    spec: ContextMenuShellSpec,
    content: El,
    on_dismiss: impl Fn(&mut AppState, &mut Tx) + 'static,
    on_key: impl Fn(&mut AppState, &KeyEvent, &mut Tx) -> bool + 'static,
) -> El {
    let ContextMenuShellSpec {
        scrim_key,
        menu_key,
        label,
        active_descendant,
        anchor,
        menu_h,
    } = spec;
    let (x, y) = place_context_menu(
        anchor,
        (CONTEXT_MENU_WIDTH, menu_h),
        WINDOW_SIZE,
        CONTEXT_MENU_MARGIN,
    );
    let on_dismiss = std::rc::Rc::new(on_dismiss);
    let on_dismiss_secondary = std::rc::Rc::clone(&on_dismiss);
    let scrim = el()
        .key(scrim_key)
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(Color::TRANSPARENT)
        .preserve_focus_on_press(true)
        .on_background_press(move |s: &mut AppState, tx: &mut Tx| on_dismiss(s, tx))
        .on_secondary_press(move |s: &mut AppState, _, tx: &mut Tx| {
            on_dismiss_secondary(s, tx);
        });

    let mut card = col()
        .key(menu_key)
        .role("menu")
        .label(label)
        .focusable(true)
        .no_focus_ring()
        .on_key(on_key)
        .on_secondary_press(|_: &mut AppState, _, _| {})
        .absolute(x, y)
        .w(CONTEXT_MENU_WIDTH)
        .h(menu_h)
        .padding(CONTEXT_MENU_PAD)
        .radius(10.0)
        .fill(Color {
            a: 1.0,
            ..theme::dialog_fill()
        })
        .border(1.0, theme::border_soft())
        .shadow(6.0, 20.0, theme::shadow())
        .transition(tab_enter_anim(0.0, 4.0));
    if let Some(active) = active_descendant {
        card = card.active_descendant(active);
    }

    el().key("context-menu-layer")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .child(scrim)
        .child(card.child(content))
}

pub(super) fn context_menu_overlay(s: &AppState) -> Option<El> {
    if s.overlays.modal.is_open()
        || s.overlays.subview.is_some()
        || s.overlays.panel_open
        || s.overlays.panel_actions.is_empty()
    {
        return None;
    }
    let menu = s.overlays.context_menu?;
    let (menu_h, overflows) = estimate_panel_menu_height(&s.overlays.panel_actions);
    let active_descendant = (menu.selected < s.overlays.panel_actions.len())
        .then(|| format!("context-menu-{}", menu.selected));

    let mut list = col()
        .key("context-menu-items")
        .w_full()
        .gap(CONTEXT_MENU_ITEM_GAP);
    if overflows {
        list = list.pb(SCROLL_END_PAD);
    }
    for (index, action) in s.overlays.panel_actions.iter().copied().enumerate() {
        if has_destructive_separator(&s.overlays.panel_actions, index) {
            list = list.child(context_menu_divider(format!("context-menu-sep-{index}")));
        }
        let selected = index == menu.selected;
        let destructive = action.destructive();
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
        let border = if selected {
            if destructive {
                theme::alpha(theme::rose(), 0.34)
            } else {
                theme::selection_border()
            }
        } else {
            Color::TRANSPARENT
        };
        let fg = if destructive {
            theme::error_text()
        } else if selected {
            theme::selected_ink()
        } else {
            theme::alpha(theme::ink(), 0.90)
        };
        let mut item = row()
            .key(format!("context-menu-{index}"))
            .role("menuitem")
            .label(label.clone())
            .a11y_selected(selected)
            .w_full()
            .h(CONTEXT_MENU_ITEM_H)
            .px(9.0)
            .gap(10.0)
            .radius(6.5)
            .center_y()
            .fill(fill)
            .border(1.0, border)
            .motion(spring_or_none(theme::ROW_MOTION))
            .preserve_focus_on_press(true)
            .on_hover(move |s: &mut AppState| s.hover_context_menu(index))
            .on_press(move |s: &mut AppState, tx: &mut Tx| s.activate_context_menu_index(index, tx))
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
                text(shortcut)
                    .font(theme::style(10.0, 560.0))
                    .color(if selected {
                        theme::keycap_text()
                    } else {
                        theme::muted()
                    })
                    .shrink_by(0.0),
            );
        }
        list = list.child(item);
    }

    let content = if overflows {
        let scroll = col()
            .key("context-menu-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .scroll_margin(SCROLL_END_PAD)
            .on_scroll_offset_state(|s: &mut AppState, pos: ScrollPos, tx: &mut Tx| {
                if !s.update_context_menu_scroll(pos.offset[1], pos.max[1]) {
                    tx.live_only();
                }
            })
            .child(list);
        scroll_fade_wrap(
            "context-menu-fade-wrap",
            scroll,
            s.scroll.context_menu.fades(),
            0.06,
            0.08,
        )
    } else {
        list
    };

    Some(context_menu_shell(
        ContextMenuShellSpec {
            scrim_key: "context-menu-scrim",
            menu_key: "context-menu",
            label: "Actions",
            active_descendant,
            anchor: (menu.x, menu.y),
            menu_h,
        },
        content,
        |s: &mut AppState, tx: &mut Tx| s.close_context_menu(tx),
        |s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| s.handle_context_menu_key(ev, tx),
    ))
}
