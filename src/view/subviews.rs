use super::*;

// ---- Sub-views -------------------------------------------------------------------------------

pub(super) fn subview_body(s: &AppState, subview: SubView, gpu_spinner: bool) -> El {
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

fn color_palette_view(s: &AppState) -> El {
    let colors = crate::eval::color::named_colors();
    let columns = crate::color_palette::COLUMNS;
    let selected = s
        .overlays
        .palette_selected
        .min(colors.len().saturating_sub(1));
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
                    if !s.scroll.palette.update(pos.offset[1], pos.max[1]) {
                        tx.live_only();
                    }
                })
                .child(grid),
            s.scroll.palette.fades(),
            0.05,
            0.06,
        ))
}

fn screen_ocr_view(s: &AppState) -> El {
    use crate::screen_ocr::ScreenOcrOutcome;

    let outcome = s
        .overlays
        .screen_ocr
        .clone()
        .unwrap_or(ScreenOcrOutcome::Empty);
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
    let query_focused = s.search.query.focused;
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
            if !s.scroll.screen_ocr.update(pos.offset[1], pos.max[1]) {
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
            s.scroll.screen_ocr.fades(),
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

fn eval_history_view(s: &AppState) -> El {
    let body = if s.eval.history.entries.is_empty() {
        col().w_full().py(28.0).center().child(
            text("No evaluation history yet. Try 52% of 900, 100 usd in gbp, or weather.")
                .font(theme::style(12.0, 460.0))
                .color(theme::muted()),
        )
    } else {
        const EVAL_HIST_ROW_H: f32 = 48.0;
        const EVAL_HIST_GAP: f32 = 4.0;
        let count = s.eval.history.entries.len();
        col()
            .key("eval-hist-list")
            .w_full()
            .pb(SCROLL_END_PAD)
            .growth(GrowthSpec::default())
            .virtual_rows(
                count,
                EVAL_HIST_ROW_H + EVAL_HIST_GAP,
                |_s: &AppState, idx| Cow::Owned(format!("eval-hist-slot-{idx}")),
                move |s: &AppState, idx| {
                    let Some(entry) = s.eval.history.entries.get(idx) else {
                        return el().w_full().h(EVAL_HIST_ROW_H);
                    };
                    let raw = entry.raw_input.clone();
                    let raw_del = entry.raw_input.clone();
                    let copy_val = entry.copy_value.clone();
                    let age =
                        crate::model::format_short_age(s.now.saturating_sub(entry.evaluated_at));
                    let item = row()
                        .key(format!("eval-hist-{idx}"))
                        .role("button")
                        .label(format!(
                            "Copy result for {}: {}",
                            entry.normalized_expression, entry.formatted_output
                        ))
                        .focusable(true)
                        .w_full()
                        .h(EVAL_HIST_ROW_H)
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
                        );
                    el().w_full()
                        .pb(if idx + 1 < count { EVAL_HIST_GAP } else { 0.0 })
                        .child(item)
                },
            )
            .virtual_row_heights(move |_s: &AppState, idx| {
                if idx + 1 < count {
                    EVAL_HIST_ROW_H + EVAL_HIST_GAP
                } else {
                    EVAL_HIST_ROW_H
                }
            })
    };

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
                    if !s.scroll.eval_history.update(pos.offset[1], pos.max[1]) {
                        tx.live_only();
                    }
                })
                .child(body),
            s.scroll.eval_history.fades(),
            0.05,
            0.06,
        ))
}

fn script_output_view(s: &AppState) -> El {
    use crate::app::{ScriptRunStatus, combined_script_output};

    let Some(run) = &s.overlays.script_view else {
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
            if !s.scroll.script.update(pos.offset[1], pos.max[1]) {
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
            s.scroll.script.fades(),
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
