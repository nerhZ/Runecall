//! Pure Rune view: search header, scope rail, result rows, clipboard preview, footer, and modal.

use rune::{
    Color, Cx, El, Key, KeyEvent, ScrollSpec, Span, Spring, SystemMaterial, Tx, col, el, row, text,
    text_input,
};

use crate::app::AppState;
use crate::model::{
    Action, BuiltinAction, LaunchTarget, Modal, NoticeTone, ResultRow, RowKind, Scope,
};
use crate::theme::{
    self, AMBER, BORDER_FAINT, BORDER_SOFT, CARD_RADIUS, CARD_TINT, CYAN, ENTRANCE_FADE,
    ENTRANCE_LIFT, ENTRANCE_RISE, FAINT, FOOTER_HEIGHT, HEADER_HEIGHT, INK, INSET_TINT, IRIS,
    IRIS_SOFT, MINT, MUTED, PANEL_INSET, ROSE, ROW_GAP, ROW_HEIGHT, TABS_HEIGHT, VIOLET,
};

pub const QUERY_KEY: &str = "query";

/// Input handler installed on the search field.
pub fn on_query_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if let Some(scope) = scope_shortcut(ev) {
        s.set_scope(scope, tx);
        return true;
    }
    match &ev.key {
        Key::Up => {
            s.move_selection(-1, tx);
            true
        }
        Key::Down => {
            s.move_selection(1, tx);
            true
        }
        Key::PageUp => {
            s.move_selection(-6, tx);
            true
        }
        Key::PageDown => {
            s.move_selection(6, tx);
            true
        }
        Key::Tab => {
            s.cycle_scope(ev.mods.shift, tx);
            true
        }
        Key::Delete if ev.mods.cmd || ev.mods.ctrl => s.delete_selected_clip(tx),
        Key::Escape => {
            s.hide(tx);
            true
        }
        _ => false,
    }
}

fn scope_shortcut(ev: &KeyEvent) -> Option<Scope> {
    let ch = match &ev.key {
        Key::Command(c) => *c,
        Key::Text(t) if ev.mods.cmd || ev.mods.ctrl => t.chars().next()?,
        _ => return None,
    };
    match ch {
        '1' => Some(Scope::All),
        '2' => Some(Scope::Windows),
        '3' => Some(Scope::Clipboard),
        _ => None,
    }
}

/// Root view function passed to `AppSpec`.
pub fn view(s: &AppState, _cx: &mut Cx<AppState>) -> El {
    if !s.visible {
        return el().key("root").w_full().h_full();
    }

    let lift = if s.entered { 0.0 } else { ENTRANCE_LIFT };
    let opacity = if s.entered { 1.0 } else { 0.0 };

    let content = col()
        .key("content")
        .w_full()
        .h_full()
        .radius(CARD_RADIUS)
        .clip_rounded(CARD_RADIUS)
        .child(header(s))
        .child(tabs(s))
        .child(el().h(1.0).w_full().fill(BORDER_FAINT))
        .children(issue_banners(s))
        .child(results_area(s))
        .children(notice_strip(s))
        .child(el().h(1.0).w_full().fill(BORDER_FAINT))
        .child(footer(s));

    let card = col()
        .key("card")
        .w_full()
        .h_full()
        .radius(CARD_RADIUS)
        .shadow(
            12.0,
            34.0,
            Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.46,
            },
        )
        .system_material(SystemMaterial::Popover)
        .fill(CARD_TINT)
        .border(1.0, BORDER_SOFT)
        .motion(Spring::new(0.22, 0.0))
        .offset(0.0, lift)
        .offset_motion(ENTRANCE_RISE)
        .opacity(opacity)
        .opacity_motion(ENTRANCE_FADE)
        .child(content);

    let mut root = row()
        .key("root")
        .w_full()
        .h_full()
        .padding(PANEL_INSET)
        .child(card);
    if s.modal == Modal::ClearClipboard {
        root = root.child(clear_modal(s));
    }
    root
}

fn brand_mark() -> El {
    el().key("brand")
        .size(32.0, 32.0)
        .radius(10.0)
        .linear_gradient(2.2, [(0.0, IRIS), (1.0, VIOLET)])
        .shadow(
            2.0,
            10.0,
            Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.28,
            },
        )
        .center()
        .child(
            text(">")
                .font(theme::style(17.0, 800.0))
                .color(Color::WHITE),
        )
}

fn scope_color(scope: Scope) -> Color {
    match scope {
        Scope::All => IRIS,
        Scope::Windows => MINT,
        Scope::Clipboard => AMBER,
    }
}

fn scope_chip(s: &AppState) -> El {
    let dot = el().size(6.0, 6.0).radius(3.0).fill(scope_color(s.scope));
    row()
        .key("scope-chip")
        .h(26.0)
        .px(9.0)
        .gap(6.0)
        .radius(8.0)
        .center_y()
        .fill(INSET_TINT)
        .border(1.0, BORDER_FAINT)
        .child(dot)
        .child(
            text(s.scope.label())
                .font(theme::style(11.5, 600.0))
                .color(MUTED),
        )
}

fn header(s: &AppState) -> El {
    let active_key = s
        .results
        .get(s.selected)
        .map(|_| format!("row-{}", s.selected));
    let mut input = text_input(&s.query, theme::style(20.0, 450.0))
        .key(QUERY_KEY)
        .label("Search apps, commands, windows, clipboard history, and calculations")
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(INK)
        .placeholder("Search apps, windows, clipboard, or type 2+2…", MUTED)
        .caret(IRIS_SOFT, theme::alpha(IRIS, 0.28))
        .on_edit(|s: &mut AppState| &mut s.query)
        .on_input_change(|s: &mut AppState, tx: &mut Tx| s.on_query_changed(tx))
        .on_input_key(on_query_key)
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.activate_selected(tx));
    if s.modal == Modal::None
        && let Some(key) = active_key
    {
        input = input.active_descendant(key);
    }

    row()
        .key("header")
        .w_full()
        .h(HEADER_HEIGHT)
        .px(16.0)
        .gap(12.0)
        .center_y()
        .child(brand_mark())
        .child(input)
        .child(scope_chip(s))
}

fn tabs(s: &AppState) -> El {
    let rail = row()
        .key("scope-rail")
        .padding(3.0)
        .gap(2.0)
        .radius(12.0)
        .fill(Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.22,
        })
        .border(1.0, BORDER_FAINT)
        .children(Scope::ALL.into_iter().map(|scope| scope_tab(s, scope)));

    row()
        .key("tabs")
        .w_full()
        .h(TABS_HEIGHT)
        .px(14.0)
        .gap(8.0)
        .center_y()
        .child(rail)
        .child(el().grow(1.0))
        .child(
            text(scope_summary(s))
                .font(theme::style(11.5, 500.0))
                .color(FAINT),
        )
}

fn scope_tab(s: &AppState, scope: Scope) -> El {
    let active = s.scope == scope;
    let count = match scope {
        Scope::All => s.results.len(),
        Scope::Windows => s.window_count,
        Scope::Clipboard => s.clipboard_count,
    };
    let show_count = scope != Scope::All && count > 0;
    let fill = if active {
        theme::alpha(IRIS, 0.26)
    } else {
        Color::TRANSPARENT
    };
    let border = if active {
        theme::alpha(IRIS, 0.5)
    } else {
        Color::TRANSPARENT
    };
    let label_color = if active { Color::WHITE } else { MUTED };
    let tab = row()
        .key(format!("scope-{}", scope.key()))
        .role("tab")
        .label(format!("{} scope", scope.label()))
        .a11y_selected(active)
        .h(28.0)
        .px(11.0)
        .gap(6.0)
        .radius(9.0)
        .center_y()
        .fill(fill)
        .border(1.0, border)
        .hover_fill(if active {
            theme::alpha(IRIS, 0.32)
        } else {
            Color::WHITE.alpha(0.06)
        })
        .motion(Spring::new(0.2, 0.0))
        .preserve_focus_on_press(true)
        .on_press(move |s: &mut AppState, tx: &mut Tx| s.set_scope(scope, tx))
        .child(
            text(scope.label())
                .font(theme::style(12.5, if active { 650.0 } else { 500.0 }))
                .color(label_color),
        );
    if show_count {
        tab.child(
            text(count.to_string())
                .font(theme::style(11.0, 600.0))
                .color(if active { IRIS_SOFT } else { FAINT }),
        )
    } else {
        tab
    }
}

fn scope_summary(s: &AppState) -> String {
    match s.scope {
        Scope::All => {
            if s.apps_loading {
                "Indexing apps…".to_owned()
            } else if !s.catalog.apps.is_empty() {
                format!("{} apps indexed", s.catalog.apps.len())
            } else {
                String::new()
            }
        }
        Scope::Windows => {
            if s.window_count == 0 {
                String::new()
            } else {
                format!("{} open", s.window_count)
            }
        }
        Scope::Clipboard => {
            if s.paused {
                if s.clipboard_count > 0 {
                    format!("Paused · {} saved", s.clipboard_count)
                } else {
                    "Paused".to_owned()
                }
            } else if s.clipboard_count > 0 {
                format!("{} saved", s.clipboard_count)
            } else {
                String::new()
            }
        }
    }
}

fn issue_banners(s: &AppState) -> Vec<El> {
    let issues = s.persistent_issues();
    if issues.is_empty() {
        return Vec::new();
    }
    let first = &issues[0];
    let extra = issues.len().saturating_sub(1);
    let message = if extra > 0 {
        format!("{first}  (+{extra} more)")
    } else {
        first.clone()
    };
    vec![
        row()
            .key("issues")
            .role("alert")
            .label(message.clone())
            .mx(10.0)
            .mt(8.0)
            .px(12.0)
            .py(8.0)
            .gap(8.0)
            .radius(10.0)
            .fill(theme::alpha(AMBER, 0.13))
            .border(1.0, theme::alpha(AMBER, 0.3))
            .child(el().size(6.0, 6.0).radius(3.0).fill(AMBER))
            .child(
                text(message)
                    .font(theme::style(12.0, 500.0))
                    .color(Color {
                        r: 1.0,
                        g: 0.79,
                        b: 0.54,
                        a: 1.0,
                    })
                    .wrap()
                    .grow(1.0),
            ),
    ]
}

fn notice_strip(s: &AppState) -> Option<El> {
    let notice = s.notice.as_ref()?;
    let (fg, bg, border) = match notice.tone {
        NoticeTone::Info => (
            IRIS_SOFT,
            theme::alpha(IRIS, 0.14),
            theme::alpha(IRIS, 0.32),
        ),
        NoticeTone::Success => (MINT, theme::alpha(MINT, 0.11), theme::alpha(MINT, 0.28)),
        NoticeTone::Error => (
            Color {
                r: 1.0,
                g: 0.64,
                b: 0.67,
                a: 1.0,
            },
            theme::alpha(ROSE, 0.15),
            theme::alpha(ROSE, 0.34),
        ),
    };
    Some(
        row()
            .key("notice")
            .role("status")
            .label(notice.text.clone())
            .mx(10.0)
            .mb(6.0)
            .px(12.0)
            .py(7.0)
            .gap(8.0)
            .radius(9.0)
            .fill(bg)
            .border(1.0, border)
            .child(el().size(6.0, 6.0).radius(3.0).fill(fg))
            .child(
                text(notice.text.clone())
                    .font(theme::style(12.0, 550.0))
                    .color(fg)
                    .wrap()
                    .grow(1.0),
            ),
    )
}

fn results_area(s: &AppState) -> El {
    if s.results.is_empty() {
        return empty_state(s);
    }

    let list = col()
        .key("results")
        .role("listbox")
        .label(format!("{} results", s.results.len()))
        .w_full()
        .gap(ROW_GAP)
        .children(
            s.results
                .iter()
                .enumerate()
                .map(|(index, row)| result_row(s, index, row)),
        );

    let scroll = col()
        .key("results-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(6.0)
        .scroll(ScrollSpec::default())
        .scroll_margin(4.0)
        .child(list);

    let mut area = col()
        .key("results-area")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(scroll);

    let selected_is_clip = s
        .selected_row()
        .is_some_and(|row| row.kind == RowKind::Clipboard);
    if selected_is_clip && let Some(detail) = s.selected_row().and_then(|row| row.detail.as_deref())
    {
        area = area.child(clipboard_preview(detail));
    }
    area
}

fn empty_state(s: &AppState) -> El {
    let query = s.query.text.trim();
    let (icon, title, subtitle) = if let Some(error) = &s.calc_error {
        ("=", "Keep typing an expression".to_owned(), error.clone())
    } else if !query.is_empty() {
        (
            "?",
            "No matches".to_owned(),
            format!(
                "Nothing matched “{query}” in {}. Try fewer letters or another scope.",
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
                        "Built-ins are ready while Start Menu shortcuts are scanned.".to_owned(),
                    )
                } else if s.catalog.apps.is_empty() {
                    (
                        "R",
                        "No apps indexed yet".to_owned(),
                        "Add apps in commands.toml or rescan from the tray icon.".to_owned(),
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
                        "Copy text in any app and it will appear here.".to_owned(),
                    )
                }
            }
        }
    };

    col()
        .key("empty")
        .w_full()
        .grow(1.0)
        .px(34.0)
        .gap(8.0)
        .center()
        .child(
            el().size(46.0, 46.0)
                .radius(14.0)
                .fill(INSET_TINT)
                .border(1.0, BORDER_SOFT)
                .center()
                .child(text(icon).font(theme::style(18.0, 700.0)).color(IRIS_SOFT)),
        )
        .child(text(title).font(theme::style(17.0, 650.0)).color(INK))
        .child(
            text(subtitle)
                .font(theme::style(12.5, 450.0))
                .color(MUTED)
                .wrap()
                .max_w(430.0)
                .align(rune::Align::Center),
        )
}

fn result_row(s: &AppState, index: usize, row_data: &ResultRow) -> El {
    let selected = index == s.selected;
    let fill = if selected {
        theme::alpha(IRIS, 0.18)
    } else {
        Color::TRANSPARENT
    };
    let border = if selected {
        theme::alpha(IRIS, 0.4)
    } else {
        Color::TRANSPARENT
    };
    let title_color = if selected { Color::WHITE } else { INK };
    let subtitle_color = if selected {
        Color {
            r: 0.68,
            g: 0.72,
            b: 0.9,
            a: 1.0,
        }
    } else {
        MUTED
    };
    let highlight = if selected { Color::WHITE } else { IRIS_SOFT };
    let meta_fill = if selected {
        theme::alpha(IRIS, 0.24)
    } else {
        Color::WHITE.alpha(0.06)
    };
    let meta_border = if selected {
        theme::alpha(IRIS, 0.45)
    } else {
        BORDER_FAINT
    };
    let meta_color = if selected { Color::WHITE } else { MUTED };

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
        .font(theme::style(14.5, 500.0))
        .color(title_color)
        .truncate();
    if !spans.is_empty() {
        title = title.spans(spans);
    }

    row()
        .key(format!("row-{index}"))
        .role("option")
        .a11y_selected(selected)
        .w_full()
        .h(ROW_HEIGHT)
        .px(10.0)
        .gap(10.0)
        .radius(10.0)
        .center_y()
        .fill(fill)
        .border(1.0, border)
        .hover_fill(if selected {
            fill
        } else {
            Color::WHITE.alpha(0.045)
        })
        .motion(Spring::new(0.16, 0.0))
        .preserve_focus_on_press(true)
        .on_hover(move |s: &mut AppState| s.hover_index(index))
        .on_press(move |s: &mut AppState, tx: &mut Tx| s.activate_index(index, tx))
        .child(icon_tile(row_data))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .justify_center()
                .child(title)
                .child(
                    text(row_data.subtitle.clone())
                        .font(theme::style(12.0, 450.0))
                        .color(subtitle_color)
                        .truncate(),
                ),
        )
        .child(
            row()
                .h(22.0)
                .px(8.0)
                .radius(6.0)
                .center()
                .fill(meta_fill)
                .border(1.0, meta_border)
                .child(
                    text(row_data.meta.clone())
                        .font(theme::style(10.5, 600.0))
                        .color(meta_color),
                ),
        )
}

struct IconSpec {
    glyph: String,
    base: Color,
    size: f32,
    weight: f32,
}

fn window_app_label(row: &ResultRow) -> &str {
    row.subtitle
        .strip_prefix("Window · ")
        .unwrap_or(&row.title)
        .split(" · ")
        .next()
        .unwrap_or(&row.title)
}

fn icon_spec(row: &ResultRow) -> IconSpec {
    match row.kind {
        RowKind::Calculator => IconSpec {
            glyph: "=".into(),
            base: IRIS,
            size: 15.0,
            weight: 750.0,
        },
        RowKind::App => IconSpec {
            glyph: theme::monogram(&row.title),
            base: theme::tile_color(&row.id),
            size: 12.5,
            weight: 720.0,
        },
        RowKind::Command => {
            let (glyph, base, size) = match row.action {
                Action::Launch {
                    target: LaunchTarget::Script { .. },
                    ..
                } => (">_".to_owned(), MINT, 11.5),
                Action::Launch {
                    target: LaunchTarget::Url(_),
                    ..
                } => ("↗".to_owned(), CYAN, 14.0),
                _ => (
                    theme::monogram(&row.title),
                    theme::tile_color(&row.id),
                    12.5,
                ),
            };
            IconSpec {
                glyph,
                base,
                size,
                weight: 720.0,
            }
        }
        RowKind::Url => IconSpec {
            glyph: "↗".into(),
            base: CYAN,
            size: 14.0,
            weight: 720.0,
        },
        RowKind::Window => {
            let app = window_app_label(row);
            IconSpec {
                glyph: theme::monogram(app),
                base: theme::tile_color(app),
                size: 12.5,
                weight: 720.0,
            }
        }
        RowKind::Clipboard => IconSpec {
            glyph: "≡".into(),
            base: theme::tile_color(&row.id),
            size: 15.0,
            weight: 650.0,
        },
        RowKind::Action => match row.action.builtin() {
            Some(BuiltinAction::ToggleClipboard) => {
                let paused = row.title.starts_with("Resume");
                IconSpec {
                    glyph: if paused { ">".into() } else { "II".into() },
                    base: if paused { MINT } else { AMBER },
                    size: if paused { 13.0 } else { 10.0 },
                    weight: 760.0,
                }
            }
            Some(BuiltinAction::ClearClipboard) => IconSpec {
                glyph: "-".into(),
                base: ROSE,
                size: 16.0,
                weight: 760.0,
            },
            Some(BuiltinAction::OpenCommands) => IconSpec {
                glyph: "{ }".into(),
                base: IRIS,
                size: 10.5,
                weight: 720.0,
            },
            Some(BuiltinAction::OpenConfigFolder) => IconSpec {
                glyph: "[ ]".into(),
                base: CYAN,
                size: 10.5,
                weight: 700.0,
            },
            Some(BuiltinAction::ReloadCatalog) => IconSpec {
                glyph: "R".into(),
                base: VIOLET,
                size: 12.5,
                weight: 740.0,
            },
            Some(BuiltinAction::Quit) => IconSpec {
                glyph: "x".into(),
                base: ROSE,
                size: 13.5,
                weight: 720.0,
            },
            None => IconSpec {
                glyph: "?".into(),
                base: IRIS,
                size: 13.0,
                weight: 720.0,
            },
        },
    }
}

fn icon_tile(row: &ResultRow) -> El {
    let spec = icon_spec(row);
    let fg = theme::mix(spec.base, Color::WHITE, 0.42);
    let bg = theme::alpha(spec.base, 0.2);
    let border = theme::alpha(spec.base, 0.38);
    el().size(28.0, 28.0)
        .radius(8.0)
        .fill(bg)
        .border(1.0, border)
        .center()
        .child(
            text(spec.glyph)
                .font(theme::style(spec.size, spec.weight))
                .color(fg),
        )
}

fn clipboard_preview(detail: &str) -> El {
    col()
        .key("clip-preview")
        .mx(10.0)
        .mb(8.0)
        .px(13.0)
        .py(9.0)
        .gap(5.0)
        .radius(11.0)
        .fill(INSET_TINT)
        .border(1.0, BORDER_SOFT)
        .child(
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .child(text("PREVIEW").font(theme::style(9.5, 700.0)).color(FAINT))
                .child(el().grow(1.0))
                .child(
                    text("Clipboard text")
                        .font(theme::style(10.5, 500.0))
                        .color(FAINT),
                ),
        )
        .child(
            text(detail.to_owned())
                .font(theme::style(12.5, 450.0))
                .color(theme::alpha(INK, 0.9))
                .wrap(),
        )
}

fn footer_hint(key: &str, label: &str) -> El {
    row()
        .gap(4.0)
        .center_y()
        .child(
            row()
                .h(19.0)
                .px(5.0)
                .radius(5.0)
                .center()
                .fill(Color::WHITE.alpha(0.07))
                .border(1.0, BORDER_FAINT)
                .child(
                    text(key.to_owned())
                        .font(theme::style(10.0, 650.0))
                        .color(MUTED),
                ),
        )
        .child(
            text(label.to_owned())
                .font(theme::style(11.0, 500.0))
                .color(MUTED),
        )
}

fn footer(s: &AppState) -> El {
    let enter_label = s.selected_row().map_or("Open", ResultRow::enter_hint);
    let show_delete = s.scope == Scope::Clipboard
        && s.selected_row()
            .is_some_and(|row| row.kind == RowKind::Clipboard);

    let mut hints = row().gap(12.0).center_y();
    hints = hints
        .child(footer_hint("↑↓", "Navigate"))
        .child(footer_hint("Enter", enter_label));
    if show_delete {
        hints = hints.child(footer_hint("Ctrl+Del", "Remove"));
    }
    hints = hints
        .child(footer_hint("Tab", "Scope"))
        .child(footer_hint("Esc", "Close"));

    let position = if s.results.is_empty() {
        String::new()
    } else {
        format!("{} / {}", s.selected + 1, s.results.len())
    };

    row()
        .key("footer")
        .w_full()
        .h(FOOTER_HEIGHT)
        .px(14.0)
        .gap(8.0)
        .center_y()
        .fill(Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.16,
        })
        .child(hints)
        .child(el().grow(1.0))
        .child(text(position).font(theme::style(11.0, 600.0)).color(FAINT))
}

fn dialog_button(key: &'static str, label: &'static str, primary: bool) -> El {
    let fill = if primary {
        theme::alpha(ROSE, 0.26)
    } else {
        Color::WHITE.alpha(0.06)
    };
    let border = if primary {
        theme::alpha(ROSE, 0.52)
    } else {
        BORDER_SOFT
    };
    let hover = if primary {
        theme::alpha(ROSE, 0.34)
    } else {
        Color::WHITE.alpha(0.11)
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
        .motion(Spring::new(0.18, 0.0))
        .child(
            text(label)
                .font(theme::style(12.5, 600.0))
                .color(Color::WHITE),
        )
}

fn clear_modal(s: &AppState) -> El {
    let count = s.clipboard_count;
    let noun = if count == 1 { "entry" } else { "entries" };
    let body = format!("Remove all {count} saved clipboard {noun}? This cannot be undone.");
    let cancel = dialog_button("modal-cancel", "Cancel", false)
        .autofocus()
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx));
    let confirm = dialog_button("modal-clear", "Clear history", true)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.confirm_clear_clipboard(tx));

    let dialog = col()
        .key("clear-dialog")
        .role("dialog")
        .label("Clear clipboard history")
        .modal(true, |s: &mut AppState| s.dismiss_modal())
        .w(372.0)
        .padding(20.0)
        .gap(12.0)
        .radius(16.0)
        .fill(Color {
            r: 0.008,
            g: 0.010,
            b: 0.017,
            a: 0.985,
        })
        .border(1.0, BORDER_SOFT)
        .shadow(
            18.0,
            54.0,
            Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.56,
            },
        )
        .child(
            row()
                .gap(10.0)
                .center_y()
                .child(
                    el().size(30.0, 30.0)
                        .radius(9.0)
                        .fill(theme::alpha(ROSE, 0.2))
                        .border(1.0, theme::alpha(ROSE, 0.4))
                        .center()
                        .child(text("!").font(theme::style(15.0, 760.0)).color(theme::mix(
                            ROSE,
                            Color::WHITE,
                            0.35,
                        ))),
                )
                .child(
                    text("Clear clipboard history?")
                        .font(theme::style(17.0, 650.0))
                        .color(INK),
                ),
        )
        .child(
            text(body)
                .font(theme::style(13.0, 450.0))
                .color(MUTED)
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
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(CARD_RADIUS)
        .backdrop_blur(8.0)
        .fill(Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.46,
        })
        .center()
        .child(dialog)
}
