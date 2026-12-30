use super::*;

pub(super) fn list_entry_el(s: &AppState, entry_index: usize) -> El {
    match s.search.entries.get(entry_index) {
        Some(ListEntry::Header { section }) => section_header(s, *section),
        Some(ListEntry::Row(row_index)) => match s.search.results.get(*row_index) {
            Some(result) if result.kind == RowKind::Calculator => calc_card(s, *row_index, result),
            Some(result)
                if s.search.scope == Scope::Clipboard && result.kind == RowKind::Clipboard =>
            {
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

pub(super) fn clip_filter_bar(s: &AppState) -> El {
    let mut bar = row()
        .key("clip-filter-bar")
        .w_full()
        .h(30.0)
        .px(8.0)
        .gap(3.0)
        .center_y();
    for filter in crate::model::ClipFilter::ALL {
        let active = s.search.clip_filter == filter;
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

pub(super) fn alias_badge(alias: &str) -> El {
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

pub(super) fn eval_token_spans(content: &str, tokens: &[crate::eval::EvalToken]) -> Vec<Span> {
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

pub(super) fn srgba_to_color(rgba: [u8; 4]) -> Color {
    Color::srgba_u8(rgba[0], rgba[1], rgba[2], rgba[3])
}

fn calc_card(s: &AppState, index: usize, row_data: &ResultRow) -> El {
    let selected = index == s.search.selected;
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
        .motion(spring_or_none(theme::CARD_MOTION))
        .transition(if reduced_motion() {
            Transition::none()
        } else if s.search.tab_switch_anim {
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
        .on_secondary_press(
            move |s: &mut AppState, press: rune::PointerPress, tx: &mut Tx| {
                let _ = s.open_context_menu_for_index(index, press.x, press.y, tx);
            },
        )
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
    if selected && !s.overlays.panel_open && !s.overlays.panel_actions.is_empty() {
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
        .motion(spring_or_none(theme::CARD_MOTION))
        .transition(if reduced_motion() {
            Transition::none()
        } else if s.search.tab_switch_anim {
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
            s.search.selected = index;
            s.open_weather_view(tx);
        })
        .on_secondary_press(
            move |s: &mut AppState, press: rune::PointerPress, tx: &mut Tx| {
                let _ = s.open_context_menu_for_index(index, press.x, press.y, tx);
            },
        )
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
    if selected && !s.overlays.panel_open && !s.overlays.panel_actions.is_empty() {
        card = card.child(row_action_cue("→"));
    }
    let _ = row_data;
    card
}

pub(super) fn weather_icon_color(code: u16, _selected: bool) -> Color {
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
    if index >= crate::app::RESULT_SHORTCUT_LIMIT
        || s.overlays.panel_open
        || s.overlays.modal.is_open()
    {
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
    let selected = index == s.search.selected;
    let multi_checked = s
        .files
        .browser
        .multi_selected
        .iter()
        .any(|id| id == &row_data.id);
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
            if s.search.scope == Scope::Clipboard {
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
        .motion(spring_or_none(theme::ROW_MOTION))
        .transition(row_enter_anim(s, 5.0))
        .preserve_focus_on_press(true)
        .on_hover(move |s: &mut AppState| s.hover_index(index))
        .on_press(move |s: &mut AppState, tx: &mut Tx| s.activate_index(index, tx))
        .on_secondary_press(
            move |s: &mut AppState, press: rune::PointerPress, tx: &mut Tx| {
                let _ = s.open_context_menu_for_index(index, press.x, press.y, tx);
            },
        );
    if matches!(
        row_data.action,
        Action::OpenFile { .. } | Action::BrowseFolder { .. }
    ) {
        row_el = row_el.drag_out(move |s: &AppState| {
            s.search
                .results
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
    if s.search.scope != Scope::Clipboard {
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
    if selected && !s.overlays.panel_open && !s.overlays.panel_actions.is_empty() {
        row_el = row_el.child(row_action_cue("→"));
    }
    row_el
}

fn find_clip(s: &AppState, id: &str) -> Option<ClipEntry> {
    s.clipboard
        .store
        .read()
        .entries
        .iter()
        .find(|clip| clip.id == id)
        .cloned()
}

pub(super) fn row_clip(s: &AppState, row_data: &ResultRow) -> Option<ClipEntry> {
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
        && let Some(pixels) = s.catalog.icons.get(key)
    {
        return Some((pixels, false));
    }
    s.catalog
        .icons
        .get(&row_data.id)
        .map(|pixels| (pixels, false))
}

/// Simplified Clipboard-scope row: full-width truncated title and a short, non-shrinking age.
fn clipboard_row(s: &AppState, index: usize, row_data: &ResultRow, clip: &ClipEntry) -> El {
    let selected = index == s.search.selected;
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
        .motion(spring_or_none(theme::ROW_MOTION))
        .transition(row_enter_anim(s, 5.0))
        .preserve_focus_on_press(true)
        .on_hover(move |s: &mut AppState| s.hover_index(index))
        .on_press(move |s: &mut AppState, tx: &mut Tx| s.activate_index(index, tx))
        .on_secondary_press(
            move |s: &mut AppState, press: rune::PointerPress, tx: &mut Tx| {
                let _ = s.open_context_menu_for_index(index, press.x, press.y, tx);
            },
        )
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
    if selected && !s.overlays.panel_open && !s.overlays.panel_actions.is_empty() {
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
    if let Some(pixels) = s.clipboard.thumbs.get(&clip.id) {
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
