use super::*;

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

pub(super) fn weather_unit_bar(s: &AppState, imperial: bool) -> El {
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

fn weather_pin_toggle(s: &AppState, place: &weather::WeatherPlace) -> El {
    let pinned = s.weather.cache.is_pinned(place);
    let label = if pinned {
        format!("Unpin {} (Ctrl+P)", place.short_label())
    } else {
        format!("Pin {} (Ctrl+P)", place.short_label())
    };
    row()
        .key("weather-pin-toggle")
        .role("button")
        .label(label)
        .size(22.0, 22.0)
        .radius(6.0)
        .center()
        .fill(if pinned {
            theme::alpha(theme::accent(), 0.18)
        } else {
            Color::TRANSPARENT
        })
        .border(
            1.0,
            if pinned {
                theme::alpha(theme::accent(), 0.42)
            } else {
                Color::TRANSPARENT
            },
        )
        .hover_fill(if pinned {
            theme::alpha(theme::accent(), 0.24)
        } else {
            theme::veil(0.08)
        })
        .preserve_focus_on_press(true)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.toggle_weather_pin(tx))
        .child(crate::ui_icons::icon(
            "pin",
            12.0,
            if pinned {
                theme::accent_soft()
            } else {
                theme::muted()
            },
        ))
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
                                .child(weather_pin_toggle(s, &snapshot.place)),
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
        s.weather.hero_prev
    };
    let old_val = previous.unwrap_or(current_val);
    let animate = previous.is_some_and(|old| old != current_val);
    let new_places = current_val.abs().to_string().len().max(1);
    let font = theme::style(FONT_SIZE, 480.0).lh(LINE_H);
    let token = s.weather.hero_token;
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
    let result_rows = s.weather.search_results.len().min(6);
    let pending_rows = usize::from(s.weather.search_pending && result_rows > 0);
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
    if s.weather.search_results.is_empty() {
        let (message, color) = if s.weather.search_pending {
            ("Searching cities…", theme::muted())
        } else if let Some(err) = &s.weather.search_error {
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
            .weather
            .search_selected
            .min(s.weather.search_results.len().saturating_sub(1));
        for (index, place) in s.weather.search_results.iter().take(6).enumerate() {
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
        if s.weather.search_pending {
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

pub(super) fn weather_attribution(loading: bool) -> El {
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

pub(super) fn weather_data_attribution() -> El {
    text("Data by Open-Meteo")
        .key("weather-data-attribution")
        .font(theme::style(9.0, 500.0))
        .color(theme::faint())
}

pub(super) fn weather_view(s: &AppState) -> El {
    let snapshot = s.displayed_weather_snapshot();
    let imperial = s.weather_display_imperial();
    let loading = s
        .weather
        .inflight
        .contains(&s.weather_inflight_key_selected());
    let mut content = col().key("weather-content").w_full().gap(12.0);
    if let Some(error) = s.weather.error.as_deref() {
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
        .transition(if s.weather.stationary {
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
