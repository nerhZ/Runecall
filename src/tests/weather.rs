use super::*;

fn install_london_weather(state: &mut AppState) {
    let mut snapshot =
        fixtures::demo_weather_snapshot(state.now, Some(("London", "GB", 51.5072, -0.1276)));
    snapshot.current.temp_c = 11.0;
    snapshot.current.feels_like_c = 6.0;
    snapshot.current.humidity_pct = 87;
    snapshot.current.wind_kmh = 21.0;
    snapshot.current.wind_dir_deg = 225;
    snapshot.daily[0].high_c = 11.0;
    snapshot.daily[0].low_c = 9.0;
    state.weather.cache.upsert(snapshot);
}

fn force_metric_locale(state: &mut AppState) {
    state.settings.evaluation.locale = "en-GB".to_owned();
    state.eval.locale = crate::eval::LocaleFormat::for_tag("en-GB");
}

#[test]
fn cached_weather_card_appears_from_first_w_and_enter_or_space_opens_view() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        force_metric_locale(s);
        fixtures::install_demo_weather(s);
        install_london_weather(s);
    });
    paste(&mut rt, "w");
    assert_eq!(rt.state.search.query.text, "w");
    let weather = rt.state.search.results[0]
        .eval
        .as_ref()
        .expect("weather card should be the top result");
    assert_eq!(weather.module, crate::eval::EvalModule::Weather);
    assert!(!weather.is_loading(), "cached weather must render at once");
    assert_eq!(weather.formatted_output, "9°C · Overcast");
    assert!(rt.state.weather.inflight.is_empty());

    paste(&mut rt, "o");
    assert_eq!(rt.state.search.query.text, "wo");
    assert!(
        rt.state.search.results.iter().all(|row| {
            row.eval
                .as_ref()
                .is_none_or(|eval| eval.module != crate::eval::EvalModule::Weather)
        }),
        "weather disappears once the query stops matching a weather prefix"
    );
    rt.update(|s, tx| s.clear_query(tx));

    paste(&mut rt, "w");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.subview, Some(SubView::Weather));
    assert_eq!(
        rt.state.search.query.text, "w",
        "root query stays intact behind the view"
    );
    assert!(rt.state.weather.city_query.text.is_empty());
    assert_eq!(
        rt.state.weather.hero_prev, None,
        "opening does not roll the temperature"
    );
    assert_eq!(rt.state.weather.hero_seen, Some(9));

    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.subview, None);
    assert_eq!(rt.state.search.query.text, "w");
    assert_eq!(
        rt.state.search.results[0]
            .eval
            .as_ref()
            .map(|eval| eval.module),
        Some(crate::eval::EvalModule::Weather)
    );

    send(&mut rt, key(Key::Text(" ".into())));
    assert_eq!(
        rt.state.overlays.subview,
        Some(SubView::Weather),
        "Space opens the selected local weather card instead of typing a space"
    );
    assert_eq!(rt.state.search.query.text, "w");
}

#[test]
fn exact_weather_query_keeps_space_for_city_arguments() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| fixtures::install_demo_weather(s));
    paste(&mut rt, "weather");
    send(&mut rt, key(Key::Text(" ".into())));
    assert_eq!(rt.state.overlays.subview, None);
    assert_eq!(rt.state.search.query.text, "weather ");
}

#[test]
fn weather_city_selection_rolls_temperature_and_unit_toggle_converts_instantly() {
    use crate::eval::live::weather::WeatherUnit;
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        force_metric_locale(s);
        fixtures::install_demo_weather(s);
        install_london_weather(s);
    });
    paste(&mut rt, "weather");
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.subview, Some(SubView::Weather));

    rt.update(|s, tx| {
        let place = s
            .weather
            .cache
            .snapshot_for_city("London")
            .expect("London snapshot")
            .place
            .clone();
        s.select_weather_place(place, tx);
    });
    assert_eq!(
        rt.state
            .weather
            .selected
            .as_ref()
            .map(|place| place.name.as_str()),
        Some("London")
    );
    assert_eq!(
        rt.state
            .selected_weather_snapshot()
            .map(|snapshot| snapshot.place.name),
        Some("London".to_owned())
    );
    assert_eq!(rt.state.weather.hero_prev, Some(9));
    assert_eq!(rt.state.weather.hero_seen, Some(11));
    assert_eq!(rt.state.weather.hero_token, 1);

    rt.update(|s, tx| s.set_weather_unit(WeatherUnit::Fahrenheit, tx));
    assert_eq!(
        rt.state.settings.evaluation.weather_unit,
        WeatherUnit::Fahrenheit
    );
    assert_eq!(rt.state.weather.hero_prev, Some(11));
    assert_eq!(rt.state.weather.hero_seen, Some(52));
    assert_eq!(rt.state.weather.hero_token, 2);
    assert!(
        rt.state
            .eval
            .live
            .as_ref()
            .is_some_and(|eval| eval.formatted_output == "52°F · Overcast")
    );

    // Esc clears an active city search first, leaving the weather view open.
    rt.update(|s, _| {
        s.weather.city_query = rune::TextEdit::new("London");
        s.weather.search_results = vec![
            s.weather
                .cache
                .snapshot_for_city("London")
                .expect("London snapshot")
                .place
                .clone(),
        ];
        s.weather.search_selected = 0;
    });
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.subview, Some(SubView::Weather));
    assert!(rt.state.weather.city_query.text.is_empty());
    assert!(rt.state.weather.search_results.is_empty());

    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.subview, None);
    assert_eq!(rt.state.search.query.text, "weather");
    assert!(
        rt.state
            .eval
            .live
            .as_ref()
            .is_some_and(|eval| eval.formatted_output == "52°F · Overcast"),
        "the compact card reflects the selected unit after closing"
    );
}

#[test]
fn weather_tab_toggles_units_even_during_city_search() {
    use crate::eval::live::weather::WeatherUnit;

    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        fixtures::scene_weather_city_search(s);
        s.set_weather_unit(WeatherUnit::Celsius, tx);
    });
    assert!(rt.state.weather_search_active());

    send(&mut rt, key(Key::Tab));
    assert_eq!(
        rt.state.settings.evaluation.weather_unit,
        WeatherUnit::Fahrenheit
    );
    assert!(rt.state.weather_display_imperial());
    assert!(
        rt.state.overlays.notice.is_none(),
        "Weather unit switches must not show a success banner"
    );
    assert!(rt.state.weather_search_active());
    assert_eq!(rt.state.weather.city_query.text, "London");

    send(&mut rt, key(Key::Tab));
    assert_eq!(
        rt.state.settings.evaluation.weather_unit,
        WeatherUnit::Celsius
    );
    assert!(!rt.state.weather_display_imperial());

    send(&mut rt, shift_tab());
    assert_eq!(
        rt.state.settings.evaluation.weather_unit,
        WeatherUnit::Celsius,
        "Shift+Tab must not toggle Weather units"
    );

    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.subview, Some(SubView::Weather));
    assert!(!rt.state.weather_search_active());
    send(&mut rt, key(Key::Tab));
    assert_eq!(
        rt.state.settings.evaluation.weather_unit,
        WeatherUnit::Fahrenheit
    );

    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.subview, None);
    let query = rt.state.search.query.text.clone();
    send(&mut rt, key(Key::Tab));
    assert_eq!(
        rt.state.settings.evaluation.weather_unit,
        WeatherUnit::Fahrenheit,
        "plain Tab outside Weather must not change the unit"
    );
    assert_eq!(rt.state.overlays.subview, None);
    assert_eq!(rt.state.search.query.text, query);
}

#[test]
fn weather_refresh_success_and_failure_update_cache_without_blanking() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        force_metric_locale(s);
        s.set_query_text("w");
        assert!(
            s.eval.live.as_ref().is_some_and(|eval| eval.is_loading()),
            "a cold weather lookup starts with a loading card"
        );
        let snapshot = fixtures::demo_weather_snapshot(s.now, None);
        let place = snapshot.place.clone();
        s.weather
            .inflight
            .insert(crate::eval::live::weather::AUTO_INFLIGHT_KEY.to_owned());
        s.finish_weather_refresh(
            crate::eval::live::weather::WeatherRefreshOutcome {
                inflight_key: crate::eval::live::weather::AUTO_INFLIGHT_KEY.to_owned(),
                place,
                snapshot,
                is_auto: true,
                auto_source: None,
            },
            tx,
        );
        assert!(s.weather.inflight.is_empty());
        assert!(s.weather.error.is_none());
        assert!(s.weather.cache.auto_snapshot().is_some());
        assert_eq!(
            s.eval
                .live
                .as_ref()
                .map(|eval| eval.formatted_output.as_str()),
            Some("9°C · Overcast")
        );

        // A later refresh failure keeps the cached card and records the error.
        s.weather
            .inflight
            .insert(crate::eval::live::weather::AUTO_INFLIGHT_KEY.to_owned());
        s.finish_weather_error(
            crate::eval::live::weather::AUTO_INFLIGHT_KEY.to_owned(),
            "offline".to_owned(),
            tx,
        );
        assert!(s.weather.inflight.is_empty());
        assert_eq!(s.weather.error.as_deref(), Some("offline"));
        assert_eq!(
            s.eval
                .live
                .as_ref()
                .map(|eval| eval.formatted_output.as_str()),
            Some("9°C · Overcast"),
            "a failed refresh must not blank the cached weather card"
        );
    });
}

#[test]
fn weather_location_changes_keep_the_old_view_until_the_new_snapshot_arrives() {
    use crate::eval::live::weather::{WeatherPlace, WeatherRefreshOutcome, place_inflight_key};

    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        force_metric_locale(s);
        fixtures::scene_weather_view(s);
        install_london_weather(s);
        let place = s
            .weather
            .cache
            .snapshot_for_city("London")
            .expect("London snapshot")
            .place
            .clone();
        s.weather.selected = Some(place.clone());
        s.weather.cache.selected_location = Some(place);
        s.weather.hero_seen = Some(11);
        s.refresh_overlays();
    });
    rt.frame(1.0 / 60.0);
    settle(&mut rt);

    let london = rt
        .state
        .weather
        .cache
        .snapshot_for_city("London")
        .expect("London snapshot")
        .place
        .clone();
    let initial_hero = rt.presented("weather-hero").expect("hero laid out").0;
    let initial_hourly = rt.presented("weather-hourly").expect("hourly laid out").0;
    let initial_content_path = element_paths_for_key(&rt, "weather-content");
    let assert_rect = |rt: &Runtime<AppState>, key: &str, expected: [f32; 4]| {
        let actual = rt
            .presented(key)
            .unwrap_or_else(|| panic!("missing {key}"))
            .0;
        for index in 0..4 {
            assert!(
                (actual[index] - expected[index]).abs() < 0.05,
                "{key} moved during a stationary Weather update: {actual:?} vs {expected:?}"
            );
        }
    };

    let paris = WeatherPlace {
        name: "Paris".to_owned(),
        admin1: Some("Ile-de-France".to_owned()),
        country: Some("France".to_owned()),
        country_code: "FR".to_owned(),
        latitude: 48.8566,
        longitude: 2.3522,
    };
    rt.update(|s, tx| {
        s.select_weather_place(paris.clone(), tx);
        s.weather.inflight.insert(place_inflight_key(&paris));
        s.invalidate_snapshot();
    });
    rt.frame(1.0 / 60.0);

    assert_eq!(
        rt.state
            .weather
            .selected
            .as_ref()
            .map(|place| place.name.as_str()),
        Some("Paris")
    );
    assert_eq!(
        rt.state
            .displayed_weather_snapshot()
            .map(|snapshot| snapshot.place.name),
        Some("London".to_owned())
    );
    assert!(rt.state.weather.stationary);
    assert!(rt.find("weather-hero").is_some());
    assert!(rt.find("weather-placeholder").is_none());
    assert_eq!(
        element_paths_for_key(&rt, "weather-content"),
        initial_content_path
    );
    assert_rect(&rt, "weather-hero", initial_hero);
    assert_rect(&rt, "weather-hourly", initial_hourly);

    // A stale refresh for the old city must not disturb the retained view or the pending city.
    rt.update(|s, tx| {
        let mut snapshot =
            fixtures::demo_weather_snapshot(s.now, Some(("London", "GB", 51.5072, -0.1276)));
        snapshot.place = london.clone();
        snapshot.current.temp_c = 12.0;
        s.finish_weather_refresh(
            WeatherRefreshOutcome {
                inflight_key: place_inflight_key(&london),
                place: london.clone(),
                snapshot,
                is_auto: false,
                auto_source: None,
            },
            tx,
        );
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state
            .displayed_weather_snapshot()
            .map(|snapshot| snapshot.current.temp_c),
        Some(11.0)
    );
    assert_eq!(rt.state.weather.hero_seen, Some(11));
    assert_eq!(rt.state.weather.hero_token, 0);
    assert_rect(&rt, "weather-hero", initial_hero);
    assert_rect(&rt, "weather-hourly", initial_hourly);

    rt.update(|s, tx| {
        s.finish_weather_error(place_inflight_key(&paris), "offline".to_owned(), tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.weather.error.as_deref(), Some("offline"));
    assert_eq!(
        rt.state
            .displayed_weather_snapshot()
            .map(|snapshot| snapshot.place.name),
        Some("London".to_owned())
    );
    assert!(rt.find("weather-hero").is_some());
    assert!(rt.find("weather-placeholder").is_none());
    assert!(
        rt.state
            .eval
            .live
            .as_ref()
            .is_some_and(|eval| eval.formatted_output == "11°C · Overcast")
    );

    rt.update(|s, tx| {
        s.weather.inflight.insert(place_inflight_key(&paris));
        let mut snapshot =
            fixtures::demo_weather_snapshot(s.now, Some(("Paris", "FR", 48.8566, 2.3522)));
        snapshot.place = paris.clone();
        snapshot.current.temp_c = 18.0;
        snapshot.daily[0].high_c = 18.0;
        snapshot.daily[0].low_c = 11.0;
        s.finish_weather_refresh(
            WeatherRefreshOutcome {
                inflight_key: place_inflight_key(&paris),
                place: paris.clone(),
                snapshot,
                is_auto: false,
                auto_source: None,
            },
            tx,
        );
    });
    rt.frame(1.0 / 60.0);

    assert_eq!(rt.state.weather.error, None);
    assert!(rt.state.weather.retained_snapshot.is_none());
    assert_eq!(
        rt.state
            .displayed_weather_snapshot()
            .map(|snapshot| snapshot.place.name),
        Some("Paris".to_owned())
    );
    assert_eq!(rt.state.weather.hero_prev, Some(11));
    assert_eq!(rt.state.weather.hero_seen, Some(18));
    assert_eq!(rt.state.weather.hero_token, 1);
    assert!(rt.state.weather.stationary);
    assert!(rt.find("weather-placeholder").is_none());
    assert_eq!(
        element_paths_for_key(&rt, "weather-content"),
        initial_content_path
    );
    assert_rect(&rt, "weather-hero", initial_hero);
    assert_rect(&rt, "weather-hourly", initial_hourly);
    assert!(
        rt.state
            .eval
            .live
            .as_ref()
            .is_some_and(|eval| eval.formatted_output == "18°C · Overcast")
    );
}

#[test]
fn weather_unit_toggle_rolls_retained_temperature_while_city_loads() {
    use crate::eval::live::weather::{WeatherUnit, place_inflight_key};

    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        force_metric_locale(s);
        fixtures::scene_weather_view(s);
        install_london_weather(s);
        let place = s
            .weather
            .cache
            .snapshot_for_city("London")
            .expect("London snapshot")
            .place
            .clone();
        s.weather.selected = Some(place.clone());
        s.weather.cache.selected_location = Some(place);
        s.weather.hero_seen = Some(11);
        s.refresh_overlays();
    });
    rt.frame(1.0 / 60.0);

    rt.update(|s, tx| {
        let paris =
            fixtures::demo_weather_snapshot(s.now, Some(("Paris", "FR", 48.8566, 2.3522))).place;
        s.select_weather_place(paris.clone(), tx);
        s.weather.inflight.insert(place_inflight_key(&paris));
        s.invalidate_snapshot();
    });
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Tab));

    assert_eq!(
        rt.state.settings.evaluation.weather_unit,
        WeatherUnit::Fahrenheit
    );
    assert_eq!(
        rt.state
            .displayed_weather_snapshot()
            .map(|snapshot| snapshot.place.name),
        Some("London".to_owned())
    );
    assert_eq!(rt.state.weather.hero_prev, Some(11));
    assert_eq!(rt.state.weather.hero_seen, Some(52));
    assert_eq!(rt.state.weather.hero_token, 1);
    assert!(rt.state.overlays.notice.is_none());
    assert!(rt.find("weather-hero").is_some());
    assert!(rt.find("weather-placeholder").is_none());
}

#[test]
fn weather_unit_persistence_failure_rolls_back_and_reports_error() {
    use crate::eval::live::weather::WeatherUnit;

    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("config.toml");
    std::fs::write(&path, "broken = [").unwrap();
    let (mut rt, _host) = runtime();
    rt.state.paths.settings = Some(path.clone());
    let before = rt.state.settings.evaluation.weather_unit;

    rt.update(|s, tx| s.set_weather_unit(WeatherUnit::Fahrenheit, tx));

    assert_eq!(rt.state.settings.evaluation.weather_unit, before);
    assert!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .is_some_and(|notice| notice.tone == NoticeTone::Error)
    );
    assert!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .is_some_and(|notice| notice.text.starts_with("Could not save Weather unit:"))
    );
    assert_eq!(std::fs::read_to_string(path).unwrap(), "broken = [");
}

#[test]
fn weather_default_location_reaches_local_requests() {
    use crate::eval::live::weather::{WeatherRequest, WeatherService};

    let (service, rx) = WeatherService::channel_for_test();
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.weather.service = Some(service);
        fixtures::install_demo_weather(s);
        s.settings.evaluation.default_location = "Paris".to_owned();
        s.start_weather_prewarm();
    });
    match rx.try_recv().expect("default-location local request") {
        WeatherRequest::Local {
            place_hint,
            default_location,
        } => {
            assert_eq!(default_location, "Paris");
            assert!(place_hint.is_none());
        }
        _ => panic!("expected Local request"),
    }

    let (service, rx) = WeatherService::channel_for_test();
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.weather.service = Some(service);
        let snapshot =
            fixtures::demo_weather_snapshot(s.now, Some(("Paris", "FR", 48.8566, 2.3522)));
        s.weather.cache.auto_location = Some(snapshot.place.clone());
        s.weather.cache.auto_location_at = s.now;
        s.weather.cache.auto_source = Some("paris".to_owned());
        s.weather.cache.upsert(snapshot);
        s.settings.evaluation.default_location = "Old".to_owned();
        s.eval.live_intent = Some(crate::eval::live::LiveIntent::Weather {
            city: String::new(),
        });
        s.eval.location_draft = rune::TextEdit::new("Paris");
        s.apply_eval_settings();
    });
    match rx.try_recv().expect("forced idle local request") {
        WeatherRequest::Local {
            place_hint,
            default_location,
        } => {
            assert_eq!(default_location, "Paris");
            assert!(place_hint.is_none());
        }
        _ => panic!("expected forced Local request"),
    }
}

#[test]
fn clearing_default_location_requests_ip_geolocation() {
    use crate::eval::live::weather::{WeatherRequest, WeatherService};

    let (service, rx) = WeatherService::channel_for_test();
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.weather.service = Some(service);
        let paris = fixtures::demo_weather_snapshot(s.now, Some(("Paris", "FR", 48.8566, 2.3522)));
        s.weather.cache.auto_location = Some(paris.place.clone());
        s.weather.cache.auto_location_at = s.now;
        s.weather.cache.auto_source = Some("paris".to_owned());
        s.weather.cache.upsert(paris);
        s.settings.evaluation.default_location = "Paris".to_owned();
        s.eval.location_draft = rune::TextEdit::new("");
        s.apply_eval_settings();
    });
    match rx
        .try_recv()
        .expect("cleared default-location local request")
    {
        WeatherRequest::Local {
            place_hint,
            default_location,
        } => {
            assert_eq!(default_location, "");
            assert!(
                place_hint.is_none(),
                "configured default place must not be reused as an IP hint"
            );
        }
        _ => panic!("expected Local request"),
    }
}

#[test]
fn default_location_prewarm_replaces_different_auto_place() {
    use crate::eval::live::weather::{WeatherRequest, WeatherService};

    let (service, rx) = WeatherService::channel_for_test();
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.weather.service = Some(service);
        let london =
            fixtures::demo_weather_snapshot(s.now, Some(("London", "GB", 51.5072, -0.1276)));
        let paris = fixtures::demo_weather_snapshot(s.now, Some(("Paris", "FR", 48.8566, 2.3522)));
        s.weather.cache.auto_location = Some(london.place.clone());
        s.weather.cache.auto_location_at = s.now;
        s.weather.cache.auto_source = None;
        s.weather.cache.upsert(london);
        s.weather.cache.upsert(paris);
        s.settings.evaluation.default_location = "Paris".to_owned();
        s.start_weather_prewarm();
    });
    match rx.try_recv().expect("default-location prewarm request") {
        WeatherRequest::Local {
            place_hint,
            default_location,
        } => {
            assert_eq!(default_location, "Paris");
            assert!(place_hint.is_none());
        }
        _ => panic!("expected Local request"),
    }
}

#[test]
fn forced_default_location_change_replaces_inflight_and_rejects_stale_outcome() {
    use crate::eval::live::weather::{WeatherRefreshOutcome, WeatherRequest, WeatherService};

    let (service, rx) = WeatherService::channel_for_test();
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.weather.service = Some(service);
        s.settings.evaluation.default_location = "Paris".to_owned();
        s.start_weather_prewarm();
    });
    match rx.try_recv().expect("initial Local request") {
        WeatherRequest::Local {
            default_location, ..
        } => assert_eq!(default_location, "Paris"),
        _ => panic!("expected Local request"),
    }
    rt.update(|s, _| {
        s.eval.location_draft = rune::TextEdit::new("London");
        s.apply_eval_settings();
    });
    match rx.try_recv().expect("forced London Local request") {
        WeatherRequest::Local {
            default_location, ..
        } => assert_eq!(default_location, "London"),
        _ => panic!("expected Local request"),
    }
    assert!(rt.state.weather.inflight.contains("auto"));
    rt.update(|s, tx| {
        let paris = fixtures::demo_weather_snapshot(s.now, Some(("Paris", "FR", 48.8566, 2.3522)));
        let place = paris.place.clone();
        s.finish_weather_refresh(
            WeatherRefreshOutcome {
                inflight_key: "auto".to_owned(),
                place,
                snapshot: paris,
                is_auto: true,
                auto_source: Some("paris".to_owned()),
            },
            tx,
        );
        assert!(s.displayed_weather_snapshot().is_none());
        assert!(
            s.weather.inflight.contains("auto"),
            "stale Paris outcome must not clear the London in-flight marker"
        );

        let london =
            fixtures::demo_weather_snapshot(s.now, Some(("London", "GB", 51.5072, -0.1276)));
        let place = london.place.clone();
        s.finish_weather_refresh(
            WeatherRefreshOutcome {
                inflight_key: "auto".to_owned(),
                place,
                snapshot: london,
                is_auto: true,
                auto_source: Some("london".to_owned()),
            },
            tx,
        );
        assert_eq!(
            s.displayed_weather_snapshot()
                .map(|snapshot| snapshot.place.name),
            Some("London".to_owned())
        );
        assert!(!s.weather.inflight.contains("auto"));
    });
}

#[test]
fn stale_compact_city_weather_results_are_discarded() {
    use crate::eval::live::weather::{WeatherRefreshOutcome, city_inflight_key};

    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        force_metric_locale(s);
        fixtures::install_demo_weather(s);
        s.set_query_text("weather london");
    });
    assert!(
        rt.state
            .eval
            .live
            .as_ref()
            .is_some_and(|eval| eval.is_loading())
    );
    rt.update(|s, tx| {
        let snapshot =
            fixtures::demo_weather_snapshot(s.now, Some(("Tokyo", "JP", 35.6762, 139.6503)));
        let place = snapshot.place.clone();
        s.finish_weather_refresh(
            WeatherRefreshOutcome {
                inflight_key: city_inflight_key("tokyo"),
                place,
                snapshot,
                is_auto: false,
                auto_source: None,
            },
            tx,
        );
        assert!(s.weather.cache.snapshot_for_city("tokyo").is_none());
        assert!(s.eval.live.as_ref().is_some_and(|eval| eval.is_loading()));
        s.finish_weather_error(
            city_inflight_key("tokyo"),
            "Location not found".to_owned(),
            tx,
        );
        assert!(s.overlays.notice.is_none());
        assert!(s.eval.live.as_ref().is_some_and(|eval| eval.is_loading()));

        let snapshot =
            fixtures::demo_weather_snapshot(s.now, Some(("London", "GB", 51.5072, -0.1276)));
        let place = snapshot.place.clone();
        s.finish_weather_refresh(
            WeatherRefreshOutcome {
                inflight_key: city_inflight_key("london"),
                place,
                snapshot,
                is_auto: false,
                auto_source: None,
            },
            tx,
        );
        assert!(s.weather.cache.snapshot_for_city("london").is_some());
        assert!(s.eval.live.as_ref().is_some_and(|eval| !eval.is_loading()));
    });
}

#[test]
fn compact_city_error_clears_loading_with_cached_local() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        force_metric_locale(s);
        fixtures::install_demo_weather(s);
        s.set_query_text("weather nowhere");
        assert!(s.eval.live.as_ref().is_some_and(|eval| eval.is_loading()));
        s.finish_weather_error("city:nowhere".into(), "Location not found".into(), tx);
    });
    assert!(
        !rt.state
            .eval
            .live
            .as_ref()
            .is_some_and(|eval| eval.is_loading())
    );
}

#[test]
fn weather_pins_toggle_with_ctrl_p_and_persist() {
    let temp = tempfile::tempdir().unwrap();
    let cache_path = temp.path().join("weather_cache.json");
    let (mut rt, _host) = runtime();
    rt.state.paths.weather_cache = Some(cache_path.clone());
    rt.update(|s, _| fixtures::scene_weather_view(s));
    rt.frame(1.0 / 60.0);

    assert!(rt.find("weather-pin-toggle").is_some());
    assert!(rt.find("weather-footer-pins").is_none());
    let ctrl_p = with_mods(
        Key::Text("p".into()),
        Mods {
            ctrl: true,
            cmd: true,
            ..Mods::NONE
        },
    );

    send(&mut rt, ctrl_p.clone());
    assert_eq!(
        rt.state
            .weather
            .cache
            .pinned_locations
            .iter()
            .map(|place| place.name.as_str())
            .collect::<Vec<_>>(),
        vec!["London"]
    );
    assert!(rt.find("weather-pin-1").is_some());
    assert!(rt.find("weather-footer-pins").is_some());
    let persisted = crate::eval::live::weather::load_cache(&cache_path).unwrap();
    assert_eq!(persisted.pinned_locations.len(), 1);
    assert_eq!(persisted.pinned_locations[0].name, "London");

    send(&mut rt, ctrl_p);
    assert!(rt.state.weather.cache.pinned_locations.is_empty());
    assert!(rt.find("weather-footer-pins").is_none());
    let persisted = crate::eval::live::weather::load_cache(&cache_path).unwrap();
    assert!(persisted.pinned_locations.is_empty());

    // The pin button next to the location toggles the same state.
    tap_key(&mut rt, "weather-pin-toggle");
    assert_eq!(rt.state.weather.cache.pinned_locations.len(), 1);
    tap_key(&mut rt, "weather-pin-toggle");
    assert!(rt.state.weather.cache.pinned_locations.is_empty());
}

#[test]
fn weather_alt_number_and_chips_navigate_pinned_locations() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        fixtures::scene_weather_view(s);
        for (name, code, latitude, longitude) in [
            ("New York", "US", 40.7128, -74.0060),
            ("Tokyo", "JP", 35.6762, 139.6503),
        ] {
            let snapshot =
                fixtures::demo_weather_snapshot(s.now, Some((name, code, latitude, longitude)));
            s.weather.cache.upsert(snapshot.clone());
            s.weather.cache.toggle_pin(snapshot.place);
        }
        let london = s.weather.cache.auto_location.clone().unwrap();
        s.weather.cache.pinned_locations.insert(0, london);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.find("weather-pin-1").is_some());
    assert!(rt.find("weather-pin-2").is_some());
    assert!(rt.find("weather-pin-3").is_some());

    let alt_2 = with_mods(
        Key::Text("2".into()),
        Mods {
            alt: true,
            ..Mods::NONE
        },
    );
    send(&mut rt, alt_2);
    assert_eq!(
        rt.state
            .weather
            .selected
            .as_ref()
            .map(|place| place.name.as_str()),
        Some("New York")
    );
    assert_eq!(
        rt.state
            .weather
            .cache
            .selected_location
            .as_ref()
            .map(|place| place.name.as_str()),
        Some("New York")
    );

    tap_key(&mut rt, "weather-pin-1");
    assert_eq!(
        rt.state
            .weather
            .selected
            .as_ref()
            .map(|place| place.name.as_str()),
        Some("London")
    );

    let alt_9 = with_mods(
        Key::Text("9".into()),
        Mods {
            alt: true,
            ..Mods::NONE
        },
    );
    send(&mut rt, alt_9);
    assert_eq!(
        rt.state
            .weather
            .selected
            .as_ref()
            .map(|place| place.name.as_str()),
        Some("London"),
        "an unbound Alt+number must not change the selected location"
    );
}

#[test]
fn weather_limits_pins_to_five_and_fits_the_bottom_bar() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        fixtures::scene_weather_view(s);
        let london = s.weather.cache.auto_location.clone().unwrap();
        s.weather.cache.toggle_pin(london);
        for (index, (name, code, latitude, longitude)) in [
            ("New York", "US", 40.7128, -74.0060),
            ("Tokyo", "JP", 35.6762, 139.6503),
            ("Paris", "FR", 48.8566, 2.3522),
            ("Sydney", "AU", -33.8688, 151.2093),
        ]
        .into_iter()
        .enumerate()
        {
            let snapshot =
                fixtures::demo_weather_snapshot(s.now, Some((name, code, latitude, longitude)));
            s.weather.cache.upsert(snapshot.clone());
            s.weather.cache.toggle_pin(snapshot.place);
            assert_eq!(s.weather.cache.pinned_locations.len(), index + 2);
        }
    });
    settle(&mut rt);
    assert_eq!(rt.state.weather.cache.pinned_locations.len(), 5);
    let footer = rt.presented("footer").expect("footer laid out").0;
    let right = rt
        .presented("footer-right")
        .expect("footer right laid out")
        .0;
    assert!(rt.find("weather-footer-pins").is_some());
    let pins_group = rt
        .presented("weather-footer-pins")
        .expect("pins group laid out")
        .0;
    let first = rt.presented("weather-pin-1").expect("pin 1 laid out").0;
    let fifth = rt.presented("weather-pin-5").expect("pin 5 laid out").0;
    assert!(
        (pins_group[0] - (footer[0] + 14.0)).abs() < 0.5,
        "pins should be stuck to the left edge: footer={footer:?} pins={pins_group:?}"
    );
    assert!(
        first[0] >= footer[0] && fifth[0] + fifth[2] <= right[0] - 1.0,
        "five pins should fit in the footer before the right-side controls: footer={footer:?} right={right:?} first={first:?} fifth={fifth:?}"
    );
    assert!(
        first[0] >= footer[0] + 13.5
            && right[0] >= footer[0] + footer[2] / 2.0
            && right[0] + right[2] <= footer[0] + footer[2] - 13.5,
        "standard controls should stay right-aligned: footer={footer:?} right={right:?}"
    );
    assert!(
        fifth[0] >= first[0] + first[2] + 3.0,
        "pin items should not overlap: first={first:?} fifth={fifth:?}"
    );

    rt.update(|s, _| {
        let place = s
            .weather
            .cache
            .snapshot_for_city("London")
            .expect("London snapshot")
            .place
            .clone();
        s.weather.city_query = rune::TextEdit::new("London");
        s.weather.search_results = vec![place];
        s.weather.search_selected = 0;
        s.invalidate_snapshot();
        s.recompute(false);
    });
    settle(&mut rt);
    assert!(rt.state.weather_search_active());
    let right = rt
        .presented("footer-right")
        .expect("footer right laid out")
        .0;
    let fifth = rt.presented("weather-pin-5").expect("pin 5 laid out").0;
    assert!(
        fifth[0] + fifth[2] <= right[0] - 1.0,
        "pins should remain clear of the search controls on the right: right={right:?} fifth={fifth:?}"
    );
    assert!(
        right[0] >= footer[0] + footer[2] / 2.0
            && right[0] + right[2] <= footer[0] + footer[2] - 13.5,
        "search controls should stay right-aligned: footer={footer:?} right={right:?}"
    );
    rt.update(|s, tx| s.clear_weather_city_search(tx));
    rt.frame(1.0 / 60.0);

    rt.update(|s, tx| {
        let extra = fixtures::demo_weather_snapshot(s.now, Some(("Berlin", "DE", 52.52, 13.405)));
        let place = extra.place.clone();
        s.weather.cache.upsert(extra);
        s.select_weather_place(place, tx);
    });
    rt.frame(1.0 / 60.0);
    send(
        &mut rt,
        with_mods(
            Key::Text("p".into()),
            Mods {
                ctrl: true,
                cmd: true,
                ..Mods::NONE
            },
        ),
    );
    assert_eq!(rt.state.weather.cache.pinned_locations.len(), 5);
    assert!(
        !rt.state
            .weather
            .cache
            .is_pinned(rt.state.weather.selected.as_ref().unwrap())
    );
    assert!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .is_some_and(|notice| notice.text.contains("5 pinned locations"))
    );
}

#[test]
fn weather_view_preserves_height_and_renders_details_in_the_existing_chrome() {
    let (mut rt, _host) = runtime();
    let assert_header = |rt: &Runtime<AppState>, symmetric: bool| {
        let header = rt.presented("header").expect("header laid out").0;
        let leading = rt
            .presented("header-leading-wing")
            .expect("leading wing laid out")
            .0;
        let query = rt.presented("query-slot").expect("query slot laid out").0;
        let input = rt.presented("query").expect("query input laid out").0;
        let trailing = rt
            .presented("header-trailing-wing")
            .expect("trailing wing laid out")
            .0;
        assert!(query[2] > 0.0, "query slot collapsed: {query:?}");
        assert!(input[2] > 0.0, "query input collapsed: {input:?}");
        assert!(
            query[0] >= header[0] && query[0] + query[2] <= header[0] + header[2] + 0.05,
            "query slot escaped the launcher: {query:?}"
        );
        assert!(
            input[0] >= header[0] && input[0] + input[2] <= header[0] + header[2] + 0.05,
            "query input escaped the launcher: {input:?}"
        );
        assert!(
            query[0] >= leading[0] + leading[2] + 12.0 - 0.05,
            "query slot overlaps the leading controls: {query:?} {leading:?}"
        );
        assert!(
            query[0] + query[2] <= trailing[0] - 12.0 + 0.05,
            "query slot overlaps the trailing controls: {query:?} {trailing:?}"
        );
        if symmetric {
            let left = query[0] - header[0];
            let right = header[0] + header[2] - query[0] - query[2];
            assert!(
                (left - right).abs() < 0.05,
                "weather query margins differ: left {left}, right {right}"
            );
        }
    };

    rt.update(|s, _| fixtures::scene_weather_view(s));
    rt.frame(1.0 / 60.0);
    assert_header(&rt, true);

    let header = rt.presented("header").expect("header laid out").0;
    let units = rt
        .presented("weather-unit-toggle")
        .expect("units laid out")
        .0;
    assert!(
        units[1] >= header[1] && units[1] + units[3] <= header[1] + header[3] + 1.0,
        "weather units should stay in the existing header"
    );

    let track = rt
        .presented("weather-day-range-0")
        .expect("daily range laid out")
        .0;
    assert!(
        track[2] > 270.0,
        "the daily range should use spare horizontal space, got {}",
        track[2]
    );

    let details = rt.presented("weather-details").expect("details laid out").0;
    let footer = rt.presented("footer").expect("footer laid out").0;
    assert!(
        details[1] + details[3] <= footer[1] + 1.0,
        "details should fit above the footer at the preserved window height"
    );
    let attribution = rt
        .presented("weather-attribution")
        .expect("attribution laid out")
        .0;
    assert!(
        attribution[1] >= footer[1] - 1.0
            && attribution[1] + attribution[3] <= footer[1] + footer[3] + 1.0,
        "weather attribution should be consolidated into the footer"
    );
    assert!(rt.presented("weather-data-attribution").is_some());
    assert!(rt.presented("weather-detail-pressure").is_some());
    assert!(rt.presented("weather-detail-sunrise").is_some());
    assert!(footer[1] + footer[3] <= theme::WINDOW_SIZE.1 + 1.0);

    rt.update(|s, _| fixtures::scene_weather_city_search(s));
    rt.frame(1.0 / 60.0);
    assert_header(&rt, true);
    let weather = rt
        .presented("weather-view")
        .expect("weather view laid out")
        .0;
    let panel = rt
        .presented("weather-search-panel")
        .expect("city results laid out")
        .0;
    let left = panel[0] - weather[0];
    let right = weather[0] + weather[2] - panel[0] - panel[2];
    assert!(
        (left - 16.0).abs() < 0.05,
        "city results should have a 16 pt left inset, got {left}: {panel:?}"
    );
    assert!(
        (right - 16.0).abs() < 0.05,
        "city results should have a 16 pt right inset, got {right}: {panel:?}"
    );
    let hints = rt
        .presented("footer-hints")
        .expect("search hints laid out")
        .0;
    let right = rt
        .presented("footer-right")
        .expect("footer right laid out")
        .0;
    assert!(
        hints[0] + hints[2] <= right[0] + 1.0,
        "city-search hints and attribution should not overlap"
    );

    rt.update(|s, tx| s.close_weather_view(tx));
    rt.frame(1.0 / 60.0);
    assert_header(&rt, false);
}

#[test]
fn detached_preview_window_renders_log_wrap_toggle_and_closes_on_space() {
    let host = FakeHost::with_windows(fixtures::demo_windows());
    let (mut state, _host) = state_with(host, fixtures::demo_windows());
    fixtures::install_preview_window_demo(&mut state);
    let mut rt = Runtime::new(
        state,
        view::file_preview_window_view,
        crate::file_preview_window::SIZE,
        rune::Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.frame(0.0);
    assert!(rt.find("preview-window-card").is_some());
    assert!(rt.find("preview-window-scroll").is_some());
    assert!(rt.find("preview-window-footer").is_some());
    assert!(rt.state.files.preview_window.wrap);

    rt.update(|s, _| s.update_preview_window_scroll(0.0, 20_000.0, 400.0));
    let page_down = key(Key::PageDown);
    rt.update(|s, tx| {
        assert!(s.handle_preview_window_key(&page_down, tx));
    });
    assert_eq!(
        rt.state.files.preview_window.scroll.offset(),
        320.0,
        "PageDown should move by roughly one viewport, not 80% of the document"
    );
    let page_up = key(Key::PageUp);
    rt.update(|s, tx| {
        assert!(s.handle_preview_window_key(&page_up, tx));
    });
    assert_eq!(rt.state.files.preview_window.scroll.offset(), 0.0);

    let ctrl_y = with_mods(Key::Text("y".into()), ctrl());
    rt.update(|s, tx| {
        assert!(s.handle_preview_window_key(&ctrl_y, tx));
    });
    assert!(!rt.state.files.preview_window.wrap);
    rt.frame(1.0 / 60.0);
    assert!(
        rt.find("preview-window-scroll").is_some(),
        "unwrapped preview still renders its scroll viewport"
    );

    let space = key(Key::Text(" ".into()));
    rt.update(|s, tx| {
        assert!(s.handle_preview_window_key(&space, tx));
    });
    assert!(!rt.state.files.preview_window.open);
}

#[test]
fn ctrl_enter_opens_detached_preview_next_to_open_in_footer() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| fixtures::scene_files(s));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        crate::model::PanelAction::PreviewFile.shortcut_label(),
        Some("Ctrl+Enter")
    );
    let preview = rt
        .presented("footer-preview")
        .expect("preview hint laid out")
        .0;
    let location = rt
        .presented("footer-ctx-Ctrl+Shift+E")
        .expect("location hint laid out")
        .0;
    let copy_path = rt
        .presented("footer-ctx-Ctrl+Shift+C")
        .expect("copy path hint laid out")
        .0;
    assert!(
        preview[0] < location[0] && location[0] < copy_path[0],
        "preview hint should follow Open and precede Location and Copy Path"
    );

    let ctrl_shift_o = with_mods(
        Key::Text("o".into()),
        Mods {
            ctrl: true,
            cmd: true,
            shift: true,
            ..Mods::NONE
        },
    );
    send(&mut rt, ctrl_shift_o);
    assert!(
        !rt.state.files.preview_window.open,
        "the old Ctrl+Shift+O shortcut must not open preview"
    );

    send(&mut rt, with_mods(Key::Enter, ctrl()));
    assert!(rt.state.files.preview_window.open);
    assert!(rt.state.files.preview_window.scroll.pending_reset());
    assert!(!rt.state.can_open_preview_window());
    rt.update(|s, tx| {
        s.poll_preview_window(tx);
        assert!(!s.files.preview_window.scroll.pending_reset());
    });

    let space = key(Key::Text(" ".into()));
    rt.update(|s, tx| {
        assert!(s.handle_preview_window_key(&space, tx));
    });
    assert!(!rt.state.files.preview_window.open);

    // Ctrl+Enter also opens preview while the Action Panel is focused.
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert!(rt.state.overlays.panel_open);
    send(&mut rt, with_mods(Key::Enter, ctrl()));
    assert!(rt.state.files.preview_window.open);
    assert!(!rt.state.overlays.panel_open);
    rt.update(|s, tx| {
        s.close_preview_window(tx);
        s.files.preview_window.handle = None;
        s.open_preview_window();
        assert!(
            !s.files.preview_window.open,
            "preview must not open without a window handle"
        );
    });
}

#[test]
fn window_close_dismisses_detached_preview() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| fixtures::scene_preview_window(s));
    assert!(rt.state.files.preview_window.open);
    rt.update(|s, _| s.handle_window_closed());
    assert!(!rt.state.files.preview_window.open);
    assert_eq!(rt.state.files.preview_window.scroll.offset(), 0.0);
    assert_eq!(rt.state.files.preview_window.scroll.max(), 0.0);
    assert_eq!(rt.state.files.preview_window.scroll.viewport(), 0.0);
    assert!(!rt.state.files.preview_window.scroll.pending_reset());
}
