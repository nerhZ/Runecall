//! Keyless sunrise, sunset, and golden hour lookups via Open-Meteo.

use chrono::{Duration as ChronoDuration, NaiveDateTime};

use crate::eval::concise::{command_text, normalize_phrase, split_keyword_arg};
use crate::eval::live::http;
use crate::eval::{EvalModule, EvaluationResult};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SunKind {
    Sunrise,
    Sunset,
    GoldenHour,
}

impl SunKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            SunKind::Sunrise => "sunrise",
            SunKind::Sunset => "sunset",
            SunKind::GoldenHour => "golden hour",
        }
    }
}

/// Parse a sunrise, sunset, or golden hour query.
///
/// Returns `Some((kind, city))` where an empty city means "user location". Accepts both
/// `sunrise tokyo` and `sunrise in tokyo` / `sunrise for tokyo` forms.
pub fn parse_query(input: &str) -> Option<(SunKind, String)> {
    let trimmed = command_text(input);
    if trimmed.is_empty() {
        return None;
    }
    let lower = normalize_phrase(trimmed).to_ascii_lowercase();
    match lower.as_str() {
        "sunrise" | "sun up" => return Some((SunKind::Sunrise, String::new())),
        "sunset" | "sun down" => return Some((SunKind::Sunset, String::new())),
        "golden hour" => return Some((SunKind::GoldenHour, String::new())),
        _ => {}
    }
    let matched = split_keyword_arg(
        trimmed,
        &["golden hour", "sunrise", "sunset", "sun up", "sun down"],
        &["in", "for"],
    )?;
    let kind = match matched.keyword {
        "golden hour" => SunKind::GoldenHour,
        "sunrise" | "sun up" => SunKind::Sunrise,
        "sunset" | "sun down" => SunKind::Sunset,
        _ => return None,
    };
    Some((kind, normalize_phrase(matched.arg)))
}

/// Fetch today's sunrise, sunset, and golden hour times from Open-Meteo (keyless).
pub fn fetch_sun(
    raw_query: &str,
    location_label: &str,
    lat: f64,
    lon: f64,
    kind: SunKind,
) -> Result<EvaluationResult, String> {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&daily=sunrise,sunset&timezone=auto&forecast_days=1"
    );
    let raw = http::get_text(&url)?;
    parse_sun(raw_query, location_label, &raw, kind)
}

pub fn parse_sun(
    raw_query: &str,
    location_label: &str,
    raw: &str,
    kind: SunKind,
) -> Result<EvaluationResult, String> {
    let value: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("Invalid sun JSON: {e}"))?;
    let sunrise_raw = daily_first_string(&value, "sunrise")?;
    let sunset_raw = daily_first_string(&value, "sunset")?;
    let sunrise = parse_local_time(sunrise_raw)?;
    let sunset = parse_local_time(sunset_raw)?;
    let sunrise_time = sunrise.format("%H:%M").to_string();
    let sunset_time = sunset.format("%H:%M").to_string();

    let (formatted_output, normalized_expression, copy_value) = match kind {
        SunKind::Sunrise => (
            sunrise_time.clone(),
            format!("{location_label} · sunrise · sunset {sunset_time}"),
            format!("{location_label}: sunrise {sunrise_time}"),
        ),
        SunKind::Sunset => (
            sunset_time.clone(),
            format!("{location_label} · sunset · sunrise {sunrise_time}"),
            format!("{location_label}: sunset {sunset_time}"),
        ),
        SunKind::GoldenHour => {
            let day_minutes = (sunset - sunrise).num_minutes();
            if day_minutes <= 0 {
                return Err("Sunrise and sunset data is unavailable for this location".to_owned());
            }
            // Golden hour is capped at one hour, or half the daylight at extreme latitudes.
            let window = (day_minutes / 2).clamp(1, 60);
            let morning_end = sunrise + ChronoDuration::minutes(window);
            let evening_start = sunset - ChronoDuration::minutes(window);
            let morning = format!(
                "{}-{}",
                sunrise.format("%H:%M"),
                morning_end.format("%H:%M")
            );
            let evening = format!(
                "{}-{}",
                evening_start.format("%H:%M"),
                sunset.format("%H:%M")
            );
            (
                format!("{morning} · {evening}"),
                format!(
                    "{location_label} · golden hour · sunrise {sunrise_time} · sunset {sunset_time}"
                ),
                format!("{location_label}: golden hour {morning}, {evening}"),
            )
        }
    };

    Ok(EvaluationResult::new(
        EvalModule::Sun,
        raw_query,
        normalized_expression,
        formatted_output,
        copy_value,
        None,
        Vec::new(),
    ))
}

fn daily_first_string<'a>(value: &'a serde_json::Value, key: &str) -> Result<&'a str, String> {
    value
        .get("daily")
        .and_then(|d| d.get(key))
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .and_then(|v| v.as_str())
        .ok_or_else(|| format!("Missing {key} data"))
}

fn parse_local_time(raw: &str) -> Result<NaiveDateTime, String> {
    for format in ["%Y-%m-%dT%H:%M", "%Y-%m-%dT%H:%M:%S"] {
        if let Ok(time) = NaiveDateTime::parse_from_str(raw, format) {
            return Ok(time);
        }
    }
    Err(format!("Invalid sun time: {raw}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKYO_SUN: &str = r#"{"daily":{"time":["2026-12-21"],"sunrise":["2026-12-21T06:47"],"sunset":["2026-12-21T16:31"]}}"#;

    #[test]
    fn parses_sun_queries_and_rejects_unrelated_text() {
        assert_eq!(
            parse_query("sunrise"),
            Some((SunKind::Sunrise, String::new()))
        );
        assert_eq!(
            parse_query("  SUNSET  "),
            Some((SunKind::Sunset, String::new()))
        );
        assert_eq!(
            parse_query("golden hour"),
            Some((SunKind::GoldenHour, String::new()))
        );
        assert_eq!(
            parse_query("sunset in Tokyo"),
            Some((SunKind::Sunset, "Tokyo".to_owned()))
        );
        assert_eq!(
            parse_query("sunrise for São Paulo"),
            Some((SunKind::Sunrise, "São Paulo".to_owned()))
        );
        assert_eq!(
            parse_query("golden   hour   in   New   York"),
            Some((SunKind::GoldenHour, "New York".to_owned()))
        );
        assert_eq!(
            parse_query("sunset Tokyo"),
            Some((SunKind::Sunset, "Tokyo".to_owned()))
        );
        assert_eq!(
            parse_query("sunrise São Paulo?"),
            Some((SunKind::Sunrise, "São Paulo".to_owned()))
        );
        assert_eq!(
            parse_query("golden hour Lisbon"),
            Some((SunKind::GoldenHour, "Lisbon".to_owned()))
        );
        assert_eq!(
            parse_query("sunrise whatever"),
            Some((SunKind::Sunrise, "whatever".to_owned()))
        );
        assert_eq!(parse_query("sunrise in"), None);
        assert_eq!(parse_query("sunrise in "), None);
        assert_eq!(parse_query("sunset for"), None);
        assert_eq!(parse_query("sunny"), None);
        assert_eq!(parse_query("mr sunset"), None);
    }

    #[test]
    fn parses_sunrise_sunset_and_golden_hour_cards() {
        let sunrise =
            parse_sun("sunrise in Tokyo", "Tokyo, JP", TOKYO_SUN, SunKind::Sunrise).unwrap();
        assert_eq!(sunrise.module, EvalModule::Sun);
        assert_eq!(sunrise.formatted_output, "06:47");
        assert_eq!(
            sunrise.normalized_expression,
            "Tokyo, JP · sunrise · sunset 16:31"
        );
        assert_eq!(sunrise.copy_value, "Tokyo, JP: sunrise 06:47");

        let sunset = parse_sun("sunset in Tokyo", "Tokyo, JP", TOKYO_SUN, SunKind::Sunset).unwrap();
        assert_eq!(sunset.formatted_output, "16:31");
        assert_eq!(sunset.copy_value, "Tokyo, JP: sunset 16:31");

        let golden = parse_sun(
            "golden hour in Tokyo",
            "Tokyo, JP",
            TOKYO_SUN,
            SunKind::GoldenHour,
        )
        .unwrap();
        assert_eq!(golden.formatted_output, "06:47-07:47 · 15:31-16:31");
        assert_eq!(
            golden.normalized_expression,
            "Tokyo, JP · golden hour · sunrise 06:47 · sunset 16:31"
        );
        assert_eq!(
            golden.copy_value,
            "Tokyo, JP: golden hour 06:47-07:47, 15:31-16:31"
        );
    }

    #[test]
    fn golden_hour_handles_short_polar_days_and_bad_payloads() {
        let short_day =
            r#"{"daily":{"sunrise":["2026-12-21T11:00"],"sunset":["2026-12-21T12:20"]}}"#;
        let golden =
            parse_sun("golden hour", "Tromsø, NO", short_day, SunKind::GoldenHour).unwrap();
        assert_eq!(golden.formatted_output, "11:00-11:40 · 11:40-12:20");

        let missing = parse_sun("sunrise", "Nowhere", r#"{"daily":{}}"#, SunKind::Sunrise);
        assert!(missing.is_err());
        let bad_time = parse_sun(
            "sunrise",
            "Nowhere",
            r#"{"daily":{"sunrise":["soon"],"sunset":["later"]}}"#,
            SunKind::Sunrise,
        );
        assert!(bad_time.is_err());
    }
}
