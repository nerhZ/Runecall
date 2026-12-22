//! Keyless weather lookup using Open-Meteo geocoding + forecast and GeoJS auto-location.

use crate::eval::concise::{command_text, normalize_phrase, split_keyword_arg};
use crate::eval::live::http;
use crate::eval::{EvalModule, EvaluationResult, LocaleFormat, VisualMetadata};

/// Parse a weather query. Returns `Some(city_override)` where empty string means "user location".
///
/// Accepts `weather tokyo`, `weather in tokyo`, `weather for tokyo`, and `forecast ...` forms,
/// plus unambiguous shortened keywords (`wea`..`weather`, `fore`..`forecast`) so the local
/// default forecast loads pre-emptively without needing to finish the word or hit Enter.
pub fn parse_query(input: &str) -> Option<String> {
    let trimmed = command_text(input);
    if trimmed.is_empty() {
        return None;
    }
    let lower = normalize_phrase(trimmed).to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "wea"
            | "weat"
            | "weath"
            | "weathe"
            | "weather"
            | "fore"
            | "forec"
            | "foreca"
            | "forecas"
            | "forecast"
    ) {
        return Some(String::new());
    }
    let matched = split_keyword_arg(trimmed, &["forecast", "weather"], &["in", "for"])?;
    Some(normalize_phrase(matched.arg))
}

/// Geo-locate the user's approximate city/lat/lon via keyless GeoJS.
pub fn fetch_auto_location() -> Result<(String, f64, f64), String> {
    let raw = http::get_text("https://get.geojs.io/v1/ip/geo.json")?;
    parse_geojs(&raw)
}

fn parse_geojs(raw: &str) -> Result<(String, f64, f64), String> {
    let v: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("Invalid geo JSON: {e}"))?;
    let lat: f64 = v
        .get("latitude")
        .and_then(|x| x.as_str())
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| "Missing latitude".to_owned())?;
    let lon: f64 = v
        .get("longitude")
        .and_then(|x| x.as_str())
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| "Missing longitude".to_owned())?;
    let city = v
        .get("city")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .or_else(|| v.get("region").and_then(|x| x.as_str()))
        .or_else(|| v.get("country").and_then(|x| x.as_str()))
        .unwrap_or("Local")
        .to_owned();
    Ok((city, lat, lon))
}

/// Geocode a city name via Open-Meteo (keyless).
pub fn geocode_city(city: &str) -> Result<(String, f64, f64), String> {
    let encoded: String = url::form_urlencoded::byte_serialize(city.as_bytes()).collect();
    let url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={encoded}&count=1&language=en&format=json"
    );
    let raw = http::get_text(&url)?;
    parse_geocoding(&raw)
}

fn parse_geocoding(raw: &str) -> Result<(String, f64, f64), String> {
    let v: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("Invalid geocoding JSON: {e}"))?;
    let first = v
        .get("results")
        .and_then(|r| r.as_array())
        .and_then(|a| a.first())
        .ok_or_else(|| "Location not found".to_owned())?;
    let lat = first
        .get("latitude")
        .and_then(|x| x.as_f64())
        .ok_or("Missing lat")?;
    let lon = first
        .get("longitude")
        .and_then(|x| x.as_f64())
        .ok_or("Missing lon")?;
    let name = first
        .get("name")
        .and_then(|x| x.as_str())
        .unwrap_or("Location");
    let country = first
        .get("country_code")
        .and_then(|x| x.as_str())
        .unwrap_or("");
    let label = if country.is_empty() {
        name.to_owned()
    } else {
        format!("{name}, {country}")
    };
    Ok((label, lat, lon))
}

/// Fetch current conditions + today's high/low from Open-Meteo (keyless).
pub fn fetch_weather(
    raw_query: &str,
    location_label: &str,
    lat: f64,
    lon: f64,
    locale: &LocaleFormat,
) -> Result<EvaluationResult, String> {
    let temp_unit = if locale.uses_imperial {
        "fahrenheit"
    } else {
        "celsius"
    };
    let wind_unit_param = if locale.uses_imperial { "mph" } else { "kmh" };
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,weather_code,wind_speed_10m&daily=temperature_2m_max,temperature_2m_min&temperature_unit={temp_unit}&wind_speed_unit={wind_unit_param}&timezone=auto&forecast_days=1"
    );
    let raw = http::get_text(&url)?;
    parse_forecast(raw_query, location_label, &raw, locale)
}

fn parse_forecast(
    raw_query: &str,
    location_label: &str,
    raw: &str,
    locale: &LocaleFormat,
) -> Result<EvaluationResult, String> {
    let v: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("Invalid weather JSON: {e}"))?;
    let cur = v.get("current").ok_or("Missing current weather")?;
    let temp = cur
        .get("temperature_2m")
        .and_then(|x| x.as_f64())
        .ok_or("Missing temperature")?;
    let code = cur
        .get("weather_code")
        .and_then(|x| x.as_u64())
        .unwrap_or(0) as u16;
    let wind = cur
        .get("wind_speed_10m")
        .and_then(|x| x.as_f64())
        .unwrap_or(0.0);
    let daily = v.get("daily");
    let high = daily
        .and_then(|d| d.get("temperature_2m_max"))
        .and_then(|a| a.as_array())
        .and_then(|a| a.first())
        .and_then(|x| x.as_f64())
        .unwrap_or(temp);
    let low = daily
        .and_then(|d| d.get("temperature_2m_min"))
        .and_then(|a| a.as_array())
        .and_then(|a| a.first())
        .and_then(|x| x.as_f64())
        .unwrap_or(temp);

    let unit: &'static str = if locale.uses_imperial { "°F" } else { "°C" };
    let wind_unit: &'static str = if locale.uses_imperial { "mph" } else { "km/h" };
    let condition = wmo_label(code).to_owned();
    let temp_fmt = format!("{:.0}{unit}", temp.round());
    let output = format!("{temp_fmt} · {condition}");
    let expr = format!(
        "{location_label} · H:{:.0}° L:{:.0}° · {wind:.0} {wind_unit}",
        high.round(),
        low.round()
    );
    Ok(EvaluationResult::new(
        EvalModule::Weather,
        raw_query,
        expr,
        output.clone(),
        format!("{location_label}: {output}"),
        Some(VisualMetadata::Weather {
            code,
            temp,
            unit,
            condition,
            location: location_label.to_owned(),
            high,
            low,
            wind,
            wind_unit,
        }),
        Vec::new(),
    ))
}

fn wmo_label(code: u16) -> &'static str {
    match code {
        0 => "Clear",
        1 => "Mainly clear",
        2 => "Partly cloudy",
        3 => "Overcast",
        45 | 48 => "Foggy",
        51 | 53 | 55 => "Drizzle",
        56 | 57 => "Freezing drizzle",
        61 | 63 | 65 => "Rain",
        66 | 67 => "Freezing rain",
        71 | 73 | 75 | 77 => "Snow",
        80..=82 => "Rain showers",
        85 | 86 => "Snow showers",
        95 => "Thunderstorm",
        96 | 99 => "Thunderstorm & hail",
        _ => "Conditions",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_weather_query_and_open_meteo_payload() {
        assert_eq!(parse_query("weather"), Some(String::new()));
        assert_eq!(parse_query("wea"), Some(String::new()));
        assert_eq!(parse_query("fore"), Some(String::new()));
        assert_eq!(parse_query("for"), None);
        assert_eq!(parse_query("weather in London"), Some("London".to_owned()));
        assert_eq!(parse_query("weather Tokyo"), Some("Tokyo".to_owned()));
        assert_eq!(
            parse_query("forecast New   York?"),
            Some("New York".to_owned())
        );
        assert_eq!(
            parse_query("forecast for London"),
            Some("London".to_owned())
        );
        assert_eq!(parse_query("weather in"), None);
        assert_eq!(parse_query("weather for"), None);
        assert_eq!(parse_query("forecast in"), None);
        assert_eq!(parse_query("forecast for"), None);
        assert_eq!(parse_query("notepad"), None);

        let loc = LocaleFormat::for_tag("en-GB");
        let raw = r#"{"current":{"temperature_2m":14.2,"weather_code":2,"wind_speed_10m":18.5},"daily":{"temperature_2m_max":[16.1],"temperature_2m_min":[9.4]}}"#;
        let res = parse_forecast("weather in London", "London, GB", raw, &loc).unwrap();
        assert_eq!(res.formatted_output, "14°C · Partly cloudy");
        assert!(res.normalized_expression.contains("London, GB"));
    }
}
