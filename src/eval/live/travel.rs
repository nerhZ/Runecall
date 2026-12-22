//! Keyless travel-time routing via Nominatim + OSRM public demo + Google Maps link.

use crate::eval::concise::{command_text, split_route};
use crate::eval::live::http;
use crate::eval::{EvalModule, EvaluationResult, LocaleFormat, ResultAction, VisualMetadata};

/// Parse travel/routing queries like:
/// - `"London to Manchester travel time"`
/// - `"travel time from London to Manchester"` / `"travel time London to Manchester"`
/// - `"drive from Bristol to Bath"` / `"drive Bristol to Bath"`
/// - `"distance from Oxford to Cambridge"` / `"distance Oxford to Cambridge"`
pub fn parse_query(input: &str) -> Option<(String, String)> {
    let trimmed = command_text(input);

    for suffix in [" travel time", " drive time", " eta", " driving time"] {
        let suffix_start = trimmed.len().checked_sub(suffix.len());
        if let Some(start) = suffix_start
            && trimmed.is_char_boundary(start)
            && trimmed[start..].eq_ignore_ascii_case(suffix)
        {
            let body = trimmed[..start].trim();
            if let Some((origin, destination)) = crate::eval::concise::split_route_body(body) {
                return Some((origin.to_owned(), destination.to_owned()));
            }
        }
    }

    let (origin, destination) = split_route(
        trimmed,
        &[
            "travel time",
            "drive time",
            "travel",
            "drive",
            "route",
            "distance",
            "directions",
        ],
    )?;
    Some((origin.to_owned(), destination.to_owned()))
}

fn geocode_nominatim(place: &str) -> Result<(f64, f64), String> {
    let encoded: String = url::form_urlencoded::byte_serialize(place.as_bytes()).collect();
    let url = format!("https://nominatim.openstreetmap.org/search?q={encoded}&format=json&limit=1");
    let raw = http::get_text(&url)?;
    let arr: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid geocoder JSON: {e}"))?;
    let first = arr
        .as_array()
        .and_then(|a| a.first())
        .ok_or_else(|| format!("Place not found: {place}"))?;
    let lat: f64 = first
        .get("lat")
        .and_then(|x| x.as_str())
        .and_then(|s| s.parse().ok())
        .ok_or("Missing lat")?;
    let lon: f64 = first
        .get("lon")
        .and_then(|x| x.as_str())
        .and_then(|s| s.parse().ok())
        .ok_or("Missing lon")?;
    Ok((lat, lon))
}

pub fn fetch_travel_time(
    raw_query: &str,
    origin: &str,
    destination: &str,
    locale: &LocaleFormat,
) -> Result<EvaluationResult, String> {
    let (lat1, lon1) = geocode_nominatim(origin)?;
    let (lat2, lon2) = geocode_nominatim(destination)?;
    let url = format!(
        "https://router.project-osrm.org/route/v1/driving/{lon1:.5},{lat1:.5};{lon2:.5},{lat2:.5}?overview=false"
    );
    let raw = http::get_text(&url)?;
    parse_osrm(raw_query, origin, destination, &raw, locale)
}

fn parse_osrm(
    raw_query: &str,
    origin: &str,
    destination: &str,
    raw: &str,
    locale: &LocaleFormat,
) -> Result<EvaluationResult, String> {
    let v: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("Invalid route JSON: {e}"))?;
    let route = v
        .get("routes")
        .and_then(|r| r.as_array())
        .and_then(|a| a.first())
        .ok_or_else(|| "No driving route found".to_owned())?;
    let duration_secs = route
        .get("duration")
        .and_then(|x| x.as_f64())
        .ok_or("Missing duration")?;
    let distance_m = route
        .get("distance")
        .and_then(|x| x.as_f64())
        .ok_or("Missing distance")?;
    let duration_mins = duration_secs / 60.0;
    let distance_km = distance_m / 1000.0;

    let eta = format_eta(duration_mins);
    let dist_str = if locale.uses_imperial {
        format!("{} mi", locale.format_number(distance_km * 0.621_371, 1))
    } else {
        format!("{} km", locale.format_number(distance_km, 1))
    };

    let enc_o: String = url::form_urlencoded::byte_serialize(origin.as_bytes()).collect();
    let enc_d: String = url::form_urlencoded::byte_serialize(destination.as_bytes()).collect();
    let maps_url =
        format!("https://www.google.com/maps/dir/?api=1&origin={enc_o}&destination={enc_d}");
    Ok(EvaluationResult::new(
        EvalModule::Travel,
        raw_query,
        format!("{origin} → {destination} ({dist_str})"),
        eta.clone(),
        format!("{eta} ({dist_str})"),
        Some(VisualMetadata::Travel {
            origin: origin.to_owned(),
            destination: destination.to_owned(),
            duration_mins,
            distance_km,
        }),
        vec![ResultAction::OpenExternal {
            url: maps_url,
            label: "Open Route in Maps".to_owned(),
        }],
    ))
}

fn format_eta(mins: f64) -> String {
    let total = mins.round().max(1.0) as u64;
    let h = total / 60;
    let m = total % 60;
    if h == 0 {
        format!("{m} min")
    } else if m == 0 {
        format!("{h}h")
    } else {
        format!("{h}h {m}m")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_travel_queries_and_osrm() {
        assert_eq!(
            parse_query("drive from Bristol to Bath"),
            Some(("Bristol".to_owned(), "Bath".to_owned()))
        );
        assert_eq!(
            parse_query("drive Bristol to Bath"),
            Some(("Bristol".to_owned(), "Bath".to_owned()))
        );
        assert_eq!(
            parse_query("route from Oxford to Cambridge"),
            Some(("Oxford".to_owned(), "Cambridge".to_owned()))
        );
        assert_eq!(
            parse_query("distance Oxford to Cambridge?"),
            Some(("Oxford".to_owned(), "Cambridge".to_owned()))
        );
        assert_eq!(
            parse_query("directions London to Brighton"),
            Some(("London".to_owned(), "Brighton".to_owned()))
        );
        assert_eq!(
            parse_query("travel time New York to Boston"),
            Some(("New York".to_owned(), "Boston".to_owned()))
        );
        assert_eq!(
            parse_query("travel from Paris to Lyon"),
            Some(("Paris".to_owned(), "Lyon".to_owned()))
        );
        assert_eq!(
            parse_query("drive time Bristol to Bath"),
            Some(("Bristol".to_owned(), "Bath".to_owned()))
        );
        assert_eq!(
            parse_query("London to Manchester travel time"),
            Some(("London".to_owned(), "Manchester".to_owned()))
        );
        assert_eq!(parse_query("drive from Bristol"), None);
        assert_eq!(parse_query("drive to Bath"), None);
        assert_eq!(parse_query("driveway Bristol to Bath"), None);
        assert_eq!(parse_query("10 km to mi"), None);

        let loc = LocaleFormat::for_tag("en-GB");
        let raw = r#"{"routes":[{"duration":5400.0,"distance":125400.0}]}"#;
        let res = parse_osrm(
            "Bristol to London travel time",
            "Bristol",
            "London",
            raw,
            &loc,
        )
        .unwrap();
        assert_eq!(res.formatted_output, "1h 30m");
        assert!(res.normalized_expression.contains("125.4 km"));
        assert!(
            res.external_url()
                .unwrap()
                .0
                .contains("google.com/maps/dir")
        );
    }
}
