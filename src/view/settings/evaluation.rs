use super::*;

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

pub(super) fn settings_evaluation_tab(s: &AppState) -> El {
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
            &s.eval.rem_base_draft,
            |s| &mut s.eval.rem_base_draft,
        ),
        settings_eval_field(
            "eval-currency",
            "Default currency",
            format!("Auto ({})", s.eval.locale.currency_code),
            &s.eval.currency_draft,
            |s| &mut s.eval.currency_draft,
        ),
        settings_eval_field(
            "eval-locale",
            "Locale override",
            format!("Auto ({})", s.eval.locale.tag),
            &s.eval.locale_draft,
            |s| &mut s.eval.locale_draft,
        ),
        settings_eval_field(
            "eval-tz",
            "Default time zone",
            "Auto (system time zone)",
            &s.eval.tz_draft,
            |s| &mut s.eval.tz_draft,
        ),
        settings_eval_field(
            "eval-location",
            "Default location",
            "Auto (IP geolocation)",
            &s.eval.location_draft,
            |s| &mut s.eval.location_draft,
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
