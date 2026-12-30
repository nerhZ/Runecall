use super::*;

/// Deterministic forecast matching the reference weather layout.
pub fn demo_weather_snapshot(
    fetched_at: u64,
    place: Option<(&str, &str, f64, f64)>,
) -> crate::eval::live::weather::WeatherSnapshot {
    use crate::eval::live::weather::{
        CurrentWeather, DailyWeather, HourlyWeather, WeatherPlace, WeatherSnapshot,
    };
    let (name, country_code, latitude, longitude) =
        place.unwrap_or(("Dunstable", "", 51.8876, -0.5221));
    let hourly_times = [
        "2026-12-29T17:00",
        "2026-12-29T18:00",
        "2026-12-29T19:00",
        "2026-12-29T20:00",
        "2026-12-29T21:00",
        "2026-12-29T22:00",
        "2026-12-29T23:00",
        "2026-12-30T00:00",
    ];
    let hourly_temps = [9.0, 9.0, 9.0, 9.0, 8.0, 8.0, 8.0, 9.0];
    let hourly_codes = [3u16, 3, 3, 3, 3, 3, 61, 61];
    let daily_dates = [
        "2026-12-29",
        "2026-12-30",
        "2026-12-31",
        "2027-01-01",
        "2027-01-02",
    ];
    let daily_codes = [3u16, 2, 3, 3, 2];
    let daily_highs = [9.0, 9.0, 5.0, 2.0, 1.0];
    let daily_lows = [8.0, 3.0, 2.0, 0.0, -1.0];
    let daily_precip = [38u8, 27, 59, 38, 22];
    WeatherSnapshot {
        place: WeatherPlace {
            name: name.to_owned(),
            admin1: None,
            country: None,
            country_code: country_code.to_owned(),
            latitude,
            longitude,
        },
        fetched_at,
        current: CurrentWeather {
            temp_c: 9.0,
            feels_like_c: 3.0,
            humidity_pct: 91,
            wind_kmh: 28.0,
            wind_dir_deg: 225,
            code: 3,
            is_day: true,
            pressure_hpa: Some(1012.4),
            cloud_cover_pct: Some(96),
            wind_gusts_kmh: Some(43.2),
        },
        hourly: hourly_times
            .iter()
            .enumerate()
            .map(|(index, time)| HourlyWeather {
                time: (*time).to_owned(),
                temp_c: hourly_temps[index],
                code: hourly_codes[index],
                precip_prob: Some(daily_precip[0]),
                is_day: index < 2,
            })
            .collect(),
        daily: daily_dates
            .iter()
            .enumerate()
            .map(|(index, date)| DailyWeather {
                date: (*date).to_owned(),
                code: daily_codes[index],
                high_c: daily_highs[index],
                low_c: daily_lows[index],
                precip_prob: Some(daily_precip[index]),
                uv_index_max: Some(0.4 + index as f64 * 0.2),
                sunrise: Some(format!("{date}T08:05")),
                sunset: Some(format!("{date}T16:01")),
            })
            .collect(),
    }
}

pub fn install_demo_weather(state: &mut AppState) {
    let snapshot = demo_weather_snapshot(state.now, None);
    state.weather.cache.auto_location = Some(snapshot.place.clone());
    state.weather.cache.auto_location_at = state.now;
    state.weather.cache.upsert(snapshot);
}

pub fn scene_weather_card(state: &mut AppState) {
    apply_demo(state);
    install_demo_weather(state);
    state.set_query_text("w");
    state.refresh_overlays();
}

pub fn scene_weather_view(state: &mut AppState) {
    apply_demo(state);
    let snapshot = demo_weather_snapshot(state.now, Some(("London", "GB", 51.5072, -0.1276)));
    state.weather.cache.auto_location = Some(snapshot.place.clone());
    state.weather.cache.auto_location_at = state.now;
    state.weather.cache.upsert(snapshot);
    state.set_query_text("weather");
    state.overlays.subview = Some(SubView::Weather);
    state.weather.return_query = "weather".to_owned();
    state.weather.hero_prev = None;
    state.weather.hero_seen = Some(9);
    state.weather.retained_snapshot = None;
    state.weather.stationary = false;
    state.weather.city_query = rune::TextEdit::new("");
    state.weather.search_results.clear();
    state.weather.search_pending = false;
    state.weather.error = None;
    state.refresh_overlays();
}

pub fn scene_weather_pins(state: &mut AppState) {
    scene_weather_view(state);
    for (name, code, latitude, longitude) in [
        ("London", "GB", 51.5072, -0.1276),
        ("New York", "US", 40.7128, -74.0060),
        ("Tokyo", "JP", 35.6762, 139.6503),
        ("Paris", "FR", 48.8566, 2.3522),
        ("Sydney", "AU", -33.8688, 151.2093),
    ] {
        let snapshot = demo_weather_snapshot(state.now, Some((name, code, latitude, longitude)));
        state.weather.cache.upsert(snapshot.clone());
        state.weather.cache.toggle_pin(snapshot.place);
    }
    state.refresh_overlays();
}

/// Exercises the rolling two-digit temperature transition (9 -> 11).
pub fn scene_weather_roll(state: &mut AppState) {
    scene_weather_view(state);
    if let Some(snapshot) = state.weather.cache.snapshots.first_mut() {
        snapshot.current.temp_c = 11.0;
        if let Some(day) = snapshot.daily.first_mut() {
            day.high_c = 11.0;
            day.low_c = 9.0;
        }
    }
    state.weather.hero_prev = Some(9);
    state.weather.hero_seen = Some(11);
    state.weather.hero_token = 1;
    state.refresh_overlays();
}

pub fn scene_weather_city_search(state: &mut AppState) {
    scene_weather_view(state);
    state.weather.city_query = rune::TextEdit::new("London");
    state.weather.search_results = vec![
        crate::eval::live::weather::WeatherPlace {
            name: "London".to_owned(),
            admin1: Some("England".to_owned()),
            country: Some("United Kingdom".to_owned()),
            country_code: "GB".to_owned(),
            latitude: 51.5072,
            longitude: -0.1276,
        },
        crate::eval::live::weather::WeatherPlace {
            name: "London".to_owned(),
            admin1: Some("Ontario".to_owned()),
            country: Some("Canada".to_owned()),
            country_code: "CA".to_owned(),
            latitude: 42.9834,
            longitude: -81.233,
        },
        crate::eval::live::weather::WeatherPlace {
            name: "London".to_owned(),
            admin1: Some("Ohio".to_owned()),
            country: Some("United States".to_owned()),
            country_code: "US".to_owned(),
            latitude: 39.8865,
            longitude: -83.4483,
        },
    ];
    state.weather.search_selected = 0;
    state.weather.search_pending = false;
    state.refresh_overlays();
}

pub fn scene_patch_notes(state: &mut AppState) {
    apply_demo(state);
    state.overlays.modal = Modal::PatchNotes;
    state.refresh_overlays();
}

pub fn scene_dependencies(state: &mut AppState) {
    apply_demo(state);
    state.overlays.modal = Modal::MissingDependencies(crate::model::DependencyPrompt {
        feature: "Text from Screen".into(),
        tools: vec!["grim".into(), "slurp".into(), "tesseract".into()],
        command: Some("sudo pacman -S --needed grim slurp tesseract tesseract-data-eng".into()),
        copied: false,
        copy_error: None,
    });
    state.refresh_overlays();
}
