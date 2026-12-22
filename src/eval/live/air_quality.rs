//! Keyless air quality (US/EU AQI) and UV index lookups via Open-Meteo.

use crate::eval::concise::{command_text, normalize_phrase, split_keyword_arg};
use crate::eval::live::http;
use crate::eval::{EvalModule, EvaluationResult};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AirKind {
    Aqi,
    Uv,
}

impl AirKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            AirKind::Aqi => "aqi",
            AirKind::Uv => "uv",
        }
    }
}

/// Parse an AQI or UV query. Returns `Some((kind, city))` where an empty city means
/// "user location". Accepts `aqi london` as well as `aqi in london` / `aqi for london`.
pub fn parse_query(input: &str) -> Option<(AirKind, String)> {
    let trimmed = command_text(input);
    if trimmed.is_empty() {
        return None;
    }
    let lower = normalize_phrase(trimmed).to_ascii_lowercase();
    match lower.as_str() {
        "aqi" | "air quality" => return Some((AirKind::Aqi, String::new())),
        "uv" | "uv index" => return Some((AirKind::Uv, String::new())),
        _ => {}
    }
    let matched = split_keyword_arg(
        trimmed,
        &["air quality", "uv index", "aqi", "uv"],
        &["in", "for"],
    )?;
    let kind = match matched.keyword {
        "air quality" | "aqi" => AirKind::Aqi,
        "uv index" | "uv" => AirKind::Uv,
        _ => return None,
    };
    Some((kind, normalize_phrase(matched.arg)))
}

/// Fetch current air quality and UV data from Open-Meteo (keyless).
pub fn fetch_air_quality(
    raw_query: &str,
    location_label: &str,
    lat: f64,
    lon: f64,
    kind: AirKind,
) -> Result<EvaluationResult, String> {
    let url = format!(
        "https://air-quality-api.open-meteo.com/v1/air-quality?latitude={lat:.4}&longitude={lon:.4}&current=us_aqi,european_aqi,uv_index,pm2_5,pm10&timezone=auto"
    );
    let raw = http::get_text(&url)?;
    parse_air_quality(raw_query, location_label, &raw, kind)
}

pub fn parse_air_quality(
    raw_query: &str,
    location_label: &str,
    raw: &str,
    kind: AirKind,
) -> Result<EvaluationResult, String> {
    let value: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("Invalid air quality JSON: {e}"))?;
    let current = value
        .get("current")
        .ok_or_else(|| "Missing current air quality data".to_owned())?;

    match kind {
        AirKind::Aqi => {
            let us_aqi = current
                .get("us_aqi")
                .and_then(|v| v.as_f64())
                .filter(|v| v.is_finite())
                .ok_or_else(|| "Missing US AQI value".to_owned())?;
            let index = us_aqi.max(0.0).round() as i64;
            let category = aqi_category(index);
            let mut detail = location_label.to_owned();
            if let Some(pm25) = current
                .get("pm2_5")
                .and_then(|v| v.as_f64())
                .filter(|v| v.is_finite())
            {
                detail.push_str(&format!(" · PM2.5 {} µg/m³", trim_decimal(pm25)));
            } else if let Some(pm10) = current
                .get("pm10")
                .and_then(|v| v.as_f64())
                .filter(|v| v.is_finite())
            {
                detail.push_str(&format!(" · PM10 {} µg/m³", trim_decimal(pm10)));
            }
            if let Some(eu) = current
                .get("european_aqi")
                .and_then(|v| v.as_f64())
                .filter(|v| v.is_finite())
            {
                detail.push_str(&format!(" · EU AQI {}", eu.max(0.0).round() as i64));
            }
            let output = format!("{index} · {category}");
            let copy = format!("{location_label}: US AQI {index} ({category})");
            Ok(EvaluationResult::new(
                EvalModule::AirQuality,
                raw_query,
                detail,
                output,
                copy,
                None,
                Vec::new(),
            ))
        }
        AirKind::Uv => {
            let uv = current
                .get("uv_index")
                .and_then(|v| v.as_f64())
                .filter(|v| v.is_finite())
                .ok_or_else(|| "Missing UV index value".to_owned())?;
            let index = uv.max(0.0).round() as i64;
            let category = uv_category(index);
            let output = format!("{index} · {category}");
            let copy = format!("{location_label}: UV {index} ({category})");
            Ok(EvaluationResult::new(
                EvalModule::Uv,
                raw_query,
                format!("{location_label} · UV index"),
                output,
                copy,
                None,
                Vec::new(),
            ))
        }
    }
}

fn trim_decimal(value: f64) -> String {
    let rounded = (value * 10.0).round() / 10.0;
    if (rounded - rounded.round()).abs() < 1e-9 {
        format!("{:.0}", rounded.round())
    } else {
        format!("{rounded:.1}")
    }
}

fn aqi_category(index: i64) -> &'static str {
    match index {
        ..=50 => "Good",
        51..=100 => "Moderate",
        101..=150 => "Unhealthy for sensitive groups",
        151..=200 => "Unhealthy",
        201..=300 => "Very unhealthy",
        _ => "Hazardous",
    }
}

fn uv_category(index: i64) -> &'static str {
    match index {
        ..=2 => "Low",
        3..=5 => "Moderate",
        6..=7 => "High",
        8..=10 => "Very high",
        _ => "Extreme",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONDON_AIR: &str =
        r#"{"current":{"us_aqi":33,"european_aqi":36,"uv_index":0.4,"pm2_5":8.3,"pm10":10.5}}"#;
    const LISBON_AIR: &str =
        r#"{"current":{"us_aqi":62,"european_aqi":48,"uv_index":6.6,"pm2_5":14.0,"pm10":19.2}}"#;

    #[test]
    fn parses_aqi_and_uv_queries() {
        assert_eq!(parse_query("aqi"), Some((AirKind::Aqi, String::new())));
        assert_eq!(
            parse_query("  Air   Quality  "),
            Some((AirKind::Aqi, String::new()))
        );
        assert_eq!(parse_query("uv"), Some((AirKind::Uv, String::new())));
        assert_eq!(parse_query("UV index"), Some((AirKind::Uv, String::new())));
        assert_eq!(
            parse_query("aqi in London"),
            Some((AirKind::Aqi, "London".to_owned()))
        );
        assert_eq!(
            parse_query("air quality for São Paulo"),
            Some((AirKind::Aqi, "São Paulo".to_owned()))
        );
        assert_eq!(
            parse_query("uv in Lisbon"),
            Some((AirKind::Uv, "Lisbon".to_owned()))
        );
        assert_eq!(
            parse_query("uv index for New York"),
            Some((AirKind::Uv, "New York".to_owned()))
        );
        assert_eq!(
            parse_query("aqi London"),
            Some((AirKind::Aqi, "London".to_owned()))
        );
        assert_eq!(
            parse_query("air quality São Paulo?"),
            Some((AirKind::Aqi, "São Paulo".to_owned()))
        );
        assert_eq!(
            parse_query("uv Lisbon"),
            Some((AirKind::Uv, "Lisbon".to_owned()))
        );
        assert_eq!(
            parse_query("uv index New York"),
            Some((AirKind::Uv, "New York".to_owned()))
        );
        assert_eq!(parse_query("aqi in"), None);
        assert_eq!(
            parse_query("uv please"),
            Some((AirKind::Uv, "please".to_owned()))
        );
        assert_eq!(parse_query("uva"), None);
        assert_eq!(parse_query("air"), None);
    }

    #[test]
    fn parses_aqi_and_uv_cards_and_categories() {
        let aqi = parse_air_quality("aqi", "London, GB", LONDON_AIR, AirKind::Aqi).unwrap();
        assert_eq!(aqi.module, EvalModule::AirQuality);
        assert_eq!(aqi.formatted_output, "33 · Good");
        assert_eq!(
            aqi.normalized_expression,
            "London, GB · PM2.5 8.3 µg/m³ · EU AQI 36"
        );
        assert_eq!(aqi.copy_value, "London, GB: US AQI 33 (Good)");

        let uv = parse_air_quality("uv in Lisbon", "Lisbon, PT", LISBON_AIR, AirKind::Uv).unwrap();
        assert_eq!(uv.module, EvalModule::Uv);
        assert_eq!(uv.formatted_output, "7 · High");
        assert_eq!(uv.normalized_expression, "Lisbon, PT · UV index");
        assert_eq!(uv.copy_value, "Lisbon, PT: UV 7 (High)");

        assert_eq!(aqi_category(0), "Good");
        assert_eq!(aqi_category(50), "Good");
        assert_eq!(aqi_category(51), "Moderate");
        assert_eq!(aqi_category(150), "Unhealthy for sensitive groups");
        assert_eq!(aqi_category(151), "Unhealthy");
        assert_eq!(aqi_category(250), "Very unhealthy");
        assert_eq!(aqi_category(500), "Hazardous");
        assert_eq!(uv_category(2), "Low");
        assert_eq!(uv_category(3), "Moderate");
        assert_eq!(uv_category(5), "Moderate");
        assert_eq!(uv_category(7), "High");
        assert_eq!(uv_category(10), "Very high");
        assert_eq!(uv_category(11), "Extreme");
    }

    #[test]
    fn handles_missing_air_quality_fields_and_fallbacks() {
        let no_pm25 = parse_air_quality(
            "aqi",
            "Nowhere",
            r#"{"current":{"us_aqi":120.4,"pm10":21.0}}"#,
            AirKind::Aqi,
        )
        .unwrap();
        assert_eq!(
            no_pm25.formatted_output,
            "120 · Unhealthy for sensitive groups"
        );
        assert_eq!(no_pm25.normalized_expression, "Nowhere · PM10 21 µg/m³");

        assert!(parse_air_quality("aqi", "Nowhere", r#"{"current":{}}"#, AirKind::Aqi).is_err());
        assert!(parse_air_quality("uv", "Nowhere", r#"{"current":{}}"#, AirKind::Uv).is_err());
        assert!(
            parse_air_quality(
                "uv",
                "Nowhere",
                r#"{"current":{"uv_index":null}}"#,
                AirKind::Uv
            )
            .is_err()
        );
    }
}
