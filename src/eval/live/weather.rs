//! Keyless weather lookup using Open-Meteo geocoding + forecast and GeoJS auto-location.
//!
//! Snapshots are stored in canonical metric units. Display conversion (Celsius/Fahrenheit,
//! km/h/mph) happens at render time so opening the weather view, switching cities, and toggling
//! units never need a network request. Snapshots and the last auto-location are persisted so a
//! warm weather card can render in the first frame after launch.

use std::collections::VecDeque;
use std::fs;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use chrono::{NaiveDate, NaiveDateTime};
use rune::{AppHandle, Tx};
use serde::{Deserialize, Serialize};

use crate::app::AppState;
use crate::eval::concise::{command_text, normalize_phrase, split_keyword_arg};
use crate::eval::live::http;
use crate::eval::{EvalModule, EvaluationResult, LocaleFormat, VisualMetadata};

/// How long a forecast snapshot is considered fresh before a background refresh starts.
pub const CACHE_TTL_SECS: u64 = 600;
/// How long an auto-located place is trusted without asking GeoJS again.
pub const GEO_TTL_SECS: u64 = 6 * 3600;
/// Hourly columns shown in the weather view, including `Now`.
pub const HOURLY_COLUMNS: usize = 8;
/// Daily rows shown in the weather view, including today.
pub const DAILY_DAYS: usize = 5;
/// Maximum number of recent place snapshots kept in the on-disk cache.
pub const MAX_CACHED_SNAPSHOTS: usize = 8;
/// Maximum number of pinned locations shown in the weather view.
pub const MAX_PINNED_LOCATIONS: usize = 5;

const CACHE_VERSION: u32 = 1;

/// Unit override for weather display. `Auto` follows the active locale.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WeatherUnit {
    #[default]
    Auto,
    Celsius,
    Fahrenheit,
}

impl WeatherUnit {
    pub const fn for_imperial(self, locale_imperial: bool) -> bool {
        match self {
            WeatherUnit::Auto => locale_imperial,
            WeatherUnit::Celsius => false,
            WeatherUnit::Fahrenheit => true,
        }
    }

    pub const fn as_key(self) -> &'static str {
        match self {
            WeatherUnit::Auto => "auto",
            WeatherUnit::Celsius => "celsius",
            WeatherUnit::Fahrenheit => "fahrenheit",
        }
    }
}

/// A resolved forecast location.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherPlace {
    pub name: String,
    /// First-level administrative region, when geocoded (for example "England").
    pub admin1: Option<String>,
    /// Country name, when geocoded (for example "United Kingdom").
    pub country: Option<String>,
    /// ISO country code used in compact labels. Empty for IP auto-location.
    pub country_code: String,
    pub latitude: f64,
    pub longitude: f64,
}

impl Default for WeatherPlace {
    fn default() -> Self {
        Self {
            name: "Local".to_owned(),
            admin1: None,
            country: None,
            country_code: String::new(),
            latitude: 0.0,
            longitude: 0.0,
        }
    }
}

impl WeatherPlace {
    /// Stable cache key for this coordinate pair.
    pub fn key(&self) -> String {
        format!("{:.4},{:.4}", self.latitude, self.longitude)
    }

    /// Compact label used in the result card, e.g. `London, GB` or `Dunstable`.
    pub fn short_label(&self) -> String {
        if self.country_code.is_empty() {
            self.name.clone()
        } else {
            format!("{}, {}", self.name, self.country_code)
        }
    }

    /// Compact uppercase label for pinned-location chips, e.g. `LON, GB` or `NY, US`.
    pub fn pin_label(&self) -> String {
        let words: Vec<&str> = self
            .name
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .collect();
        let mut label = String::new();
        if words.len() <= 1 {
            for ch in self.name.chars().filter(|c| c.is_alphanumeric()).take(3) {
                label.extend(ch.to_uppercase());
            }
        } else {
            for word in words.iter().take(3) {
                if let Some(ch) = word.chars().next() {
                    label.extend(ch.to_uppercase());
                }
            }
        }
        if label.is_empty() {
            label.push('?');
        }
        let country = self.country_code.trim();
        if country.is_empty() {
            label
        } else {
            format!("{label}, {}", country.to_uppercase())
        }
    }

    /// Secondary line shown under a city search result, e.g. `England, United Kingdom`.
    pub fn search_subtitle(&self) -> String {
        let mut parts = Vec::new();
        if let Some(admin1) = self.admin1.as_deref().filter(|s| !s.is_empty()) {
            parts.push(admin1.to_owned());
        }
        if let Some(country) = self.country.as_deref().filter(|s| !s.is_empty()) {
            parts.push(country.to_owned());
        }
        if parts.is_empty() {
            self.country_code.clone()
        } else {
            parts.join(", ")
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CurrentWeather {
    pub temp_c: f64,
    pub feels_like_c: f64,
    pub humidity_pct: u8,
    pub wind_kmh: f64,
    pub wind_dir_deg: u16,
    pub code: u16,
    pub is_day: bool,
    pub pressure_hpa: Option<f64>,
    pub cloud_cover_pct: Option<u8>,
    pub wind_gusts_kmh: Option<f64>,
}

impl Default for CurrentWeather {
    fn default() -> Self {
        Self {
            temp_c: 0.0,
            feels_like_c: 0.0,
            humidity_pct: 0,
            wind_kmh: 0.0,
            wind_dir_deg: 0,
            code: 0,
            is_day: true,
            pressure_hpa: None,
            cloud_cover_pct: None,
            wind_gusts_kmh: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HourlyWeather {
    /// Local ISO time from Open-Meteo, e.g. `2026-12-29T17:00`.
    pub time: String,
    pub temp_c: f64,
    pub code: u16,
    pub precip_prob: Option<u8>,
    pub is_day: bool,
}

impl Default for HourlyWeather {
    fn default() -> Self {
        Self {
            time: String::new(),
            temp_c: 0.0,
            code: 0,
            precip_prob: None,
            is_day: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DailyWeather {
    /// Local calendar date, e.g. `2026-12-29`.
    pub date: String,
    pub code: u16,
    pub high_c: f64,
    pub low_c: f64,
    pub precip_prob: Option<u8>,
    pub uv_index_max: Option<f64>,
    pub sunrise: Option<String>,
    pub sunset: Option<String>,
}

impl Default for DailyWeather {
    fn default() -> Self {
        Self {
            date: String::new(),
            code: 0,
            high_c: 0.0,
            low_c: 0.0,
            precip_prob: None,
            uv_index_max: None,
            sunrise: None,
            sunset: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherSnapshot {
    pub place: WeatherPlace,
    pub fetched_at: u64,
    pub current: CurrentWeather,
    pub hourly: Vec<HourlyWeather>,
    pub daily: Vec<DailyWeather>,
}

impl WeatherSnapshot {
    pub fn is_stale(&self, now: u64) -> bool {
        now.saturating_sub(self.fetched_at) >= CACHE_TTL_SECS
    }
}

/// Outcome of toggling a location in the pinned-location list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinToggle {
    Pinned,
    Unpinned,
    Full,
}

/// Persisted weather cache: the last auto-location, pinned locations, and recent forecasts.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherCache {
    pub version: u32,
    pub auto_location: Option<WeatherPlace>,
    pub auto_location_at: u64,
    /// Configured `default_location` used for `auto_location`; `None` means IP geolocation.
    pub auto_source: Option<String>,
    /// User-chosen city. `None` follows the auto-located place.
    pub selected_location: Option<WeatherPlace>,
    /// Locations pinned in the weather view, in shortcut order.
    pub pinned_locations: Vec<WeatherPlace>,
    pub snapshots: Vec<WeatherSnapshot>,
}

impl WeatherCache {
    pub fn auto_snapshot(&self) -> Option<&WeatherSnapshot> {
        let place = self.auto_location.as_ref()?;
        let key = place.key();
        self.snapshots.iter().find(|s| s.place.key() == key)
    }

    pub fn snapshot_at(&self, place: &WeatherPlace) -> Option<&WeatherSnapshot> {
        let key = place.key();
        self.snapshots.iter().find(|s| s.place.key() == key)
    }

    pub fn is_pinned(&self, place: &WeatherPlace) -> bool {
        let key = place.key();
        self.pinned_locations
            .iter()
            .any(|pinned| pinned.key() == key)
    }

    /// Toggle a location in the pinned list, capped at [`MAX_PINNED_LOCATIONS`].
    pub fn toggle_pin(&mut self, place: WeatherPlace) -> PinToggle {
        let key = place.key();
        if let Some(index) = self
            .pinned_locations
            .iter()
            .position(|pinned| pinned.key() == key)
        {
            self.pinned_locations.remove(index);
            self.version = CACHE_VERSION;
            PinToggle::Unpinned
        } else if self.pinned_locations.len() >= MAX_PINNED_LOCATIONS {
            PinToggle::Full
        } else {
            self.pinned_locations.push(place);
            self.version = CACHE_VERSION;
            PinToggle::Pinned
        }
    }

    /// Find a cached city forecast by query, newest first, using Unicode-aware lowercase
    /// matching across the city name, region, country, and country code.
    pub fn snapshot_for_city(&self, city: &str) -> Option<&WeatherSnapshot> {
        let needle = city.trim().to_lowercase();
        if needle.is_empty() {
            return None;
        }
        let tokens: Vec<&str> = needle
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|token| !token.is_empty())
            .collect();
        if tokens.is_empty() {
            return None;
        }
        self.snapshots.iter().find(|snapshot| {
            let place = &snapshot.place;
            let name = place.name.to_lowercase();
            let short = place.short_label().to_lowercase();
            let subtitle = place.search_subtitle().to_lowercase();
            let code = place.country_code.to_lowercase();
            if needle == name
                || needle == short
                || needle == subtitle
                || (!code.is_empty() && needle == code)
            {
                return true;
            }
            let mut words = Vec::new();
            for text in [
                Some(place.name.as_str()),
                place.admin1.as_deref(),
                place.country.as_deref(),
            ]
            .into_iter()
            .flatten()
            {
                words.extend(
                    text.to_lowercase()
                        .split(|c: char| c.is_whitespace() || c == ',')
                        .filter(|word| !word.is_empty())
                        .map(str::to_owned),
                );
            }
            if !code.is_empty() {
                words.push(code.clone());
            }
            if code == "gb" {
                words.push("uk".to_owned());
            }
            if code == "us" {
                words.push("usa".to_owned());
            }
            tokens
                .iter()
                .all(|token| words.iter().any(|word| word == token))
        })
    }

    /// Insert or replace a snapshot, newest first, bounded to the most recent places.
    pub fn upsert(&mut self, snapshot: WeatherSnapshot) {
        let key = snapshot.place.key();
        self.snapshots
            .retain(|existing| existing.place.key() != key);
        self.snapshots.insert(0, snapshot);
        self.snapshots.truncate(MAX_CACHED_SNAPSHOTS);
        self.version = CACHE_VERSION;
    }
}

pub fn load_cache(path: &Path) -> Result<WeatherCache, String> {
    let raw = fs::read_to_string(path).map_err(|err| err.to_string())?;
    let mut cache: WeatherCache = serde_json::from_str(&raw).map_err(|err| err.to_string())?;
    if cache.version != CACHE_VERSION {
        return Ok(WeatherCache::default());
    }
    cache.snapshots.truncate(MAX_CACHED_SNAPSHOTS);
    let mut seen = Vec::new();
    cache.pinned_locations.retain(|place| {
        let key = place.key();
        if seen.contains(&key) {
            false
        } else {
            seen.push(key);
            true
        }
    });
    cache.pinned_locations.truncate(MAX_PINNED_LOCATIONS);
    Ok(cache)
}

pub fn save_cache(path: &Path, cache: &WeatherCache) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    let raw = serde_json::to_vec(cache).map_err(|err| err.to_string())?;
    fs::write(path, raw).map_err(|err| err.to_string())
}

/// Parse a weather query. Returns `Some(city_override)` where empty string means "user location".
///
/// Bare `w`, `we`, `wea` through `weather` (and `fore`..`forecast`) all load the local forecast so
/// the compact weather card can appear from the first letter. City forms accept `weather tokyo`,
/// `weather in tokyo`, `weather for tokyo`, and `forecast ...`.
pub fn parse_query(input: &str) -> Option<String> {
    let trimmed = command_text(input);
    if trimmed.is_empty() {
        return None;
    }
    let lower = normalize_phrase(trimmed).to_ascii_lowercase();
    if !lower.is_empty() && "weather".starts_with(&lower) {
        return Some(String::new());
    }
    if matches!(
        lower.as_str(),
        "fore" | "forec" | "foreca" | "forecas" | "forecast"
    ) {
        return Some(String::new());
    }
    let matched = split_keyword_arg(trimmed, &["forecast", "weather"], &["in", "for"])?;
    Some(normalize_phrase(matched.arg))
}

/// Geo-locate the user's approximate city/lat/lon via keyless GeoJS.
pub fn fetch_auto_location() -> Result<WeatherPlace, String> {
    let raw = http::get_text("https://get.geojs.io/v1/ip/geo.json")?;
    parse_geojs(&raw)
}

fn parse_geojs(raw: &str) -> Result<WeatherPlace, String> {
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
    Ok(WeatherPlace {
        name: city,
        admin1: None,
        country: None,
        country_code: String::new(),
        latitude: lat,
        longitude: lon,
    })
}

/// Search Open-Meteo geocoding for matching places (keyless).
pub fn search_places(query: &str) -> Result<Vec<WeatherPlace>, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let encoded: String = url::form_urlencoded::byte_serialize(trimmed.as_bytes()).collect();
    let url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={encoded}&count=6&language=en&format=json"
    );
    let raw = http::get_text(&url)?;
    parse_geocoding_results(&raw)
}

/// Geocode the first matching city for a city-specific query.
pub fn geocode_city(city: &str) -> Result<WeatherPlace, String> {
    search_places(city)?
        .into_iter()
        .next()
        .ok_or_else(|| "Location not found".to_owned())
}

fn parse_geocoding_results(raw: &str) -> Result<Vec<WeatherPlace>, String> {
    let v: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("Invalid geocoding JSON: {e}"))?;
    let Some(results) = v.get("results").and_then(|r| r.as_array()) else {
        return Ok(Vec::new());
    };
    let mut places = Vec::new();
    for item in results {
        let Some(lat) = item.get("latitude").and_then(|x| x.as_f64()) else {
            continue;
        };
        let Some(lon) = item.get("longitude").and_then(|x| x.as_f64()) else {
            continue;
        };
        let name = item
            .get("name")
            .and_then(|x| x.as_str())
            .unwrap_or("Location")
            .to_owned();
        let admin1 = item
            .get("admin1")
            .and_then(|x| x.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let country = item
            .get("country")
            .and_then(|x| x.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let country_code = item
            .get("country_code")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_owned();
        let place = WeatherPlace {
            name,
            admin1,
            country,
            country_code,
            latitude: lat,
            longitude: lon,
        };
        if !places.iter().any(|existing: &WeatherPlace| {
            existing.key() == place.key()
                && existing.name.eq_ignore_ascii_case(&place.name)
                && existing.admin1 == place.admin1
        }) {
            places.push(place);
        }
    }
    Ok(places)
}

/// Fetch a canonical metric snapshot for `place` from Open-Meteo (keyless).
pub fn fetch_snapshot(place: &WeatherPlace, now: u64) -> Result<WeatherSnapshot, String> {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}\
         &current=temperature_2m,relative_humidity_2m,apparent_temperature,is_day,weather_code,wind_speed_10m,wind_direction_10m,pressure_msl,cloud_cover,wind_gusts_10m\
         &hourly=temperature_2m,weather_code,precipitation_probability,is_day\
         &daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,uv_index_max,sunrise,sunset\
         &timezone=auto&forecast_days={DAILY_DAYS}&temperature_unit=celsius&wind_speed_unit=kmh",
        lat = place.latitude,
        lon = place.longitude,
        DAILY_DAYS = DAILY_DAYS
    );
    let raw = http::get_text(&url)?;
    parse_snapshot(place, &raw, now)
}

fn array_at<'a>(v: &'a serde_json::Value, key: &str) -> Option<&'a Vec<serde_json::Value>> {
    v.get(key).and_then(|x| x.as_array())
}

fn f64_at(arr: &[serde_json::Value], index: usize) -> Option<f64> {
    arr.get(index).and_then(|x| x.as_f64())
}

fn u16_at(arr: &[serde_json::Value], index: usize) -> Option<u16> {
    arr.get(index)
        .and_then(|x| x.as_u64())
        .map(|value| value.min(u16::MAX as u64) as u16)
}

fn u8_opt_at(arr: &[serde_json::Value], index: usize) -> Option<u8> {
    arr.get(index)
        .and_then(|x| x.as_f64())
        .map(|value| value.clamp(0.0, 100.0).round() as u8)
}

fn bool_at(arr: &[serde_json::Value], index: usize) -> bool {
    arr.get(index)
        .and_then(|x| x.as_u64())
        .is_some_and(|value| value != 0)
}

fn parse_snapshot(place: &WeatherPlace, raw: &str, now: u64) -> Result<WeatherSnapshot, String> {
    let v: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("Invalid weather JSON: {e}"))?;
    let cur = v.get("current").ok_or("Missing current weather")?;
    let temp_c = cur
        .get("temperature_2m")
        .and_then(|x| x.as_f64())
        .ok_or("Missing temperature")?;
    let code = cur
        .get("weather_code")
        .and_then(|x| x.as_u64())
        .unwrap_or(0) as u16;
    let wind_kmh = cur
        .get("wind_speed_10m")
        .and_then(|x| x.as_f64())
        .unwrap_or(0.0);
    let feels_like_c = cur
        .get("apparent_temperature")
        .and_then(|x| x.as_f64())
        .unwrap_or(temp_c);
    let humidity_pct = cur
        .get("relative_humidity_2m")
        .and_then(|x| x.as_f64())
        .unwrap_or(0.0)
        .clamp(0.0, 100.0)
        .round() as u8;
    let wind_dir_deg = cur
        .get("wind_direction_10m")
        .and_then(|x| x.as_f64())
        .unwrap_or(0.0)
        .rem_euclid(360.0)
        .round() as u16
        % 360;
    let is_day = cur
        .get("is_day")
        .and_then(|x| x.as_u64())
        .is_some_and(|value| value != 0);
    let pressure_hpa = cur.get("pressure_msl").and_then(|x| x.as_f64());
    let cloud_cover_pct = cur
        .get("cloud_cover")
        .and_then(|x| x.as_f64())
        .map(|value| value.clamp(0.0, 100.0).round() as u8);
    let wind_gusts_kmh = cur.get("wind_gusts_10m").and_then(|x| x.as_f64());
    let current = CurrentWeather {
        temp_c,
        feels_like_c,
        humidity_pct,
        wind_kmh,
        wind_dir_deg,
        code,
        is_day,
        pressure_hpa,
        cloud_cover_pct,
        wind_gusts_kmh,
    };

    let hourly_root = v.get("hourly");
    let mut hourly = Vec::new();
    if let Some(hourly_root) = hourly_root {
        let times = array_at(hourly_root, "time");
        let temps = array_at(hourly_root, "temperature_2m");
        let codes = array_at(hourly_root, "weather_code");
        let precip = array_at(hourly_root, "precipitation_probability");
        let days = array_at(hourly_root, "is_day");
        if let (Some(times), Some(temps)) = (times, temps) {
            let current_hour = cur
                .get("time")
                .and_then(|x| x.as_str())
                .map(|t| t.chars().take(13).collect::<String>());
            let start = current_hour
                .as_deref()
                .and_then(|needle| {
                    times.iter().position(|t| {
                        t.as_str()
                            .is_some_and(|s| s.starts_with(needle) || s.get(..13) == Some(needle))
                    })
                })
                .unwrap_or(0);
            for offset in 0..HOURLY_COLUMNS {
                let index = start.saturating_add(offset);
                let Some(time) = times.get(index).and_then(|x| x.as_str()) else {
                    break;
                };
                let Some(temp_c) = f64_at(temps, index) else {
                    break;
                };
                hourly.push(HourlyWeather {
                    time: time.to_owned(),
                    temp_c,
                    code: codes.and_then(|arr| u16_at(arr, index)).unwrap_or(0),
                    precip_prob: precip.and_then(|arr| u8_opt_at(arr, index)),
                    is_day: days.map(|arr| bool_at(arr, index)).unwrap_or(true),
                });
            }
        }
    }

    let daily_root = v.get("daily");
    let mut daily = Vec::new();
    if let Some(daily_root) = daily_root {
        let dates = array_at(daily_root, "time");
        let codes = array_at(daily_root, "weather_code");
        let highs = array_at(daily_root, "temperature_2m_max");
        let lows = array_at(daily_root, "temperature_2m_min");
        let precip = array_at(daily_root, "precipitation_probability_max");
        let uv_index = array_at(daily_root, "uv_index_max");
        let sunrise = array_at(daily_root, "sunrise");
        let sunset = array_at(daily_root, "sunset");
        if let (Some(dates), Some(highs), Some(lows)) = (dates, highs, lows) {
            for index in 0..DAILY_DAYS.min(dates.len()) {
                let Some(date) = dates.get(index).and_then(|x| x.as_str()) else {
                    break;
                };
                let (Some(high_c), Some(low_c)) = (f64_at(highs, index), f64_at(lows, index))
                else {
                    break;
                };
                daily.push(DailyWeather {
                    date: date.to_owned(),
                    code: codes.and_then(|arr| u16_at(arr, index)).unwrap_or(0),
                    high_c,
                    low_c,
                    precip_prob: precip.and_then(|arr| u8_opt_at(arr, index)),
                    uv_index_max: uv_index.and_then(|arr| f64_at(arr, index)),
                    sunrise: sunrise
                        .and_then(|arr| arr.get(index))
                        .and_then(|value| value.as_str())
                        .map(str::to_owned),
                    sunset: sunset
                        .and_then(|arr| arr.get(index))
                        .and_then(|value| value.as_str())
                        .map(str::to_owned),
                });
            }
        }
    }

    Ok(WeatherSnapshot {
        place: place.clone(),
        fetched_at: now,
        current,
        hourly,
        daily,
    })
}

pub fn wmo_label(code: u16) -> &'static str {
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

/// Icon key used by the compact card and forecast rows.
pub fn wmo_icon(code: u16, is_day: bool) -> &'static str {
    match code {
        0 => {
            if is_day {
                "weather-sun"
            } else {
                "weather-moon"
            }
        }
        1 | 2 => {
            if is_day {
                "weather-partly"
            } else {
                "weather-partly-night"
            }
        }
        3 => "weather-cloud",
        45 | 48 => "weather-fog",
        51 | 53 | 55 | 56 | 57 => "weather-drizzle",
        61 | 63 | 65 | 66 | 67 | 80..=82 => "weather-rain",
        71 | 73 | 75 | 77 | 85 | 86 => "weather-snow",
        95 | 96 | 99 => "weather-thunder",
        _ => "weather-cloud",
    }
}

/// Short local-hour label such as `5 am`, `12 pm`, or `9 am`.
pub fn hour_label(time: &str) -> String {
    let hour = time
        .split_once('T')
        .and_then(|(_, rest)| rest.get(..2))
        .and_then(|hour| hour.parse::<u32>().ok())
        .unwrap_or(0);
    let suffix = if hour < 12 { " am" } else { " pm" };
    let hour12 = match hour % 12 {
        0 => 12,
        other => other,
    };
    format!("{hour12}{suffix}")
}

/// Format an Open-Meteo local ISO timestamp as a compact 24-hour time.
pub fn local_time_label(time: &str) -> Option<String> {
    ["%Y-%m-%dT%H:%M", "%Y-%m-%dT%H:%M:%S"]
        .iter()
        .find_map(|format| NaiveDateTime::parse_from_str(time, format).ok())
        .map(|parsed| parsed.format("%H:%M").to_string())
}

/// Calendar label for a daily row. The first row is always `Today`.
pub fn day_label(date: &str, index: usize) -> String {
    if index == 0 {
        return "Today".to_owned();
    }
    NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map(|parsed| parsed.format("%a").to_string())
        .unwrap_or_else(|_| date.to_owned())
}

/// Compass point for a wind heading in degrees.
pub fn compass(degrees: u16) -> &'static str {
    const POINTS: [&str; 16] = [
        "N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W", "WNW",
        "NW", "NNW",
    ];
    let index = ((degrees as f32 / 22.5).round() as usize) % POINTS.len();
    POINTS[index]
}

pub fn display_temp(celsius: f64, imperial: bool) -> f64 {
    if imperial {
        celsius * 9.0 / 5.0 + 32.0
    } else {
        celsius
    }
}

pub fn display_wind(kmh: f64, imperial: bool) -> f64 {
    if imperial { kmh * 0.621_371 } else { kmh }
}

pub fn display_temp_rounded(celsius: f64, imperial: bool) -> i64 {
    display_temp(celsius, imperial).round() as i64
}

pub fn temp_unit_label(imperial: bool) -> &'static str {
    if imperial { "°F" } else { "°C" }
}

pub fn wind_unit_label(imperial: bool) -> &'static str {
    if imperial { "mph" } else { "km/h" }
}

/// Build the compact evaluation result shown in the root search card.
pub fn result_from_snapshot(
    raw_query: &str,
    snapshot: &WeatherSnapshot,
    locale: &LocaleFormat,
    unit: WeatherUnit,
) -> EvaluationResult {
    let imperial = unit.for_imperial(locale.uses_imperial);
    let unit_label = temp_unit_label(imperial);
    let wind_unit = wind_unit_label(imperial);
    let condition = wmo_label(snapshot.current.code).to_owned();
    let temp = display_temp_rounded(snapshot.current.temp_c, imperial);
    let high = display_temp_rounded(
        snapshot
            .daily
            .first()
            .map_or(snapshot.current.temp_c, |d| d.high_c),
        imperial,
    );
    let low = display_temp_rounded(
        snapshot
            .daily
            .first()
            .map_or(snapshot.current.temp_c, |d| d.low_c),
        imperial,
    );
    let wind = display_wind(snapshot.current.wind_kmh, imperial).round() as i64;
    let output = format!("{temp}{unit_label} · {condition}");
    let expr = match snapshot.daily.first() {
        Some(_) => format!(
            "{} · H:{high}° L:{low}° · {wind} {wind_unit}",
            snapshot.place.short_label()
        ),
        None => format!("{} · {wind} {wind_unit}", snapshot.place.short_label()),
    };
    EvaluationResult::new(
        EvalModule::Weather,
        raw_query,
        expr,
        output.clone(),
        format!("{}: {output}", snapshot.place.name),
        Some(VisualMetadata::Weather {
            code: snapshot.current.code,
            temp: temp as f64,
            unit: unit_label,
            condition,
            location: snapshot.place.name.clone(),
            high: high as f64,
            low: low as f64,
            wind: wind as f64,
            wind_unit,
            is_day: snapshot.current.is_day,
        }),
        Vec::new(),
    )
}

// ---- Background weather worker -----------------------------------------------------------------

/// Inflight key for an auto-located local forecast.
pub const AUTO_INFLIGHT_KEY: &str = "auto";

pub fn place_inflight_key(place: &WeatherPlace) -> String {
    format!("place:{}", place.key())
}

pub fn city_inflight_key(city: &str) -> String {
    format!("city:{}", city.trim().to_ascii_lowercase())
}

pub enum WeatherRequest {
    /// Resolve the configured default location, a fresh auto-location hint, or IP geolocation,
    /// then fetch its forecast.
    Local {
        place_hint: Option<WeatherPlace>,
        default_location: String,
    },
    /// Fetch a specific place chosen from city search.
    Place { place: WeatherPlace },
    /// Geocode a city query and fetch the first match (used by compact `weather <city>`).
    City { query: String },
    /// Debounced city search for the weather view.
    Search { generation: u64, query: String },
}

/// Completion delivered to `AppState::finish_weather_refresh`.
pub struct WeatherRefreshOutcome {
    pub inflight_key: String,
    pub place: WeatherPlace,
    pub snapshot: WeatherSnapshot,
    pub is_auto: bool,
    /// Configured `default_location` source for a Local refresh; `None` means IP geolocation.
    pub auto_source: Option<String>,
}

#[derive(Clone)]
pub struct WeatherService {
    tx: Sender<WeatherRequest>,
}

impl WeatherService {
    pub fn spawn(handle: AppHandle<AppState>) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel::<WeatherRequest>();
        std::thread::Builder::new()
            .name("runecall-weather".to_owned())
            .spawn(move || weather_worker_loop(rx, handle))
            .map_err(|err| format!("could not start weather worker: {err}"))?;
        Ok(Self { tx })
    }

    pub fn local(&self, place_hint: Option<WeatherPlace>, default_location: String) {
        let _ = self.tx.send(WeatherRequest::Local {
            place_hint,
            default_location,
        });
    }

    pub fn place(&self, place: WeatherPlace) {
        let _ = self.tx.send(WeatherRequest::Place { place });
    }

    pub fn city(&self, query: String) {
        let _ = self.tx.send(WeatherRequest::City { query });
    }

    pub fn search(&self, generation: u64, query: String) {
        let _ = self.tx.send(WeatherRequest::Search { generation, query });
    }

    #[cfg(test)]
    pub(crate) fn channel_for_test() -> (Self, Receiver<WeatherRequest>) {
        let (tx, rx) = mpsc::channel();
        (Self { tx }, rx)
    }
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn weather_worker_loop(rx: Receiver<WeatherRequest>, handle: AppHandle<AppState>) {
    let mut queued: VecDeque<WeatherRequest> = VecDeque::new();

    loop {
        let request = if let Some(request) = queued.pop_front() {
            request
        } else {
            match rx.recv() {
                Ok(request) => request,
                Err(_) => return,
            }
        };

        match request {
            WeatherRequest::Search { generation, query } => {
                // Coalesce rapid keystrokes into the newest search, waiting briefly after the
                // last change. Other request kinds encountered meanwhile are queued for later.
                let mut latest_generation = generation;
                let mut latest_query = query;
                let mut deadline = Instant::now() + Duration::from_millis(160);
                loop {
                    let now = Instant::now();
                    let Some(remaining) = deadline.checked_duration_since(now) else {
                        break;
                    };
                    match rx.recv_timeout(remaining) {
                        Ok(WeatherRequest::Search { generation, query }) => {
                            latest_generation = generation;
                            latest_query = query;
                            deadline = Instant::now() + Duration::from_millis(160);
                        }
                        Ok(other) => {
                            queued.push_back(other);
                        }
                        Err(RecvTimeoutError::Timeout) => break,
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
                let result = search_places(&latest_query);
                let query_done = latest_query.clone();
                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                    s.finish_weather_search(latest_generation, query_done, result, tx);
                });
            }
            WeatherRequest::Local {
                place_hint,
                default_location,
            } => {
                let place = match resolve_local_place(
                    &default_location,
                    place_hint,
                    geocode_city,
                    fetch_auto_location,
                ) {
                    Ok(place) => place,
                    Err(err) => {
                        let key = AUTO_INFLIGHT_KEY.to_owned();
                        handle.update(move |s: &mut AppState, tx: &mut Tx| {
                            s.finish_weather_error(key, err, tx);
                        });
                        continue;
                    }
                };
                let key = AUTO_INFLIGHT_KEY.to_owned();
                let auto_source = if default_location.trim().is_empty() {
                    None
                } else {
                    Some(default_location.trim().to_lowercase())
                };
                let outcome =
                    fetch_snapshot(&place, now_unix()).map(|snapshot| WeatherRefreshOutcome {
                        inflight_key: key.clone(),
                        place: place.clone(),
                        snapshot,
                        is_auto: true,
                        auto_source,
                    });
                deliver_refresh(handle.clone(), key, outcome);
            }
            WeatherRequest::Place { place } => {
                let key = place_inflight_key(&place);
                let outcome =
                    fetch_snapshot(&place, now_unix()).map(|snapshot| WeatherRefreshOutcome {
                        inflight_key: key.clone(),
                        place: place.clone(),
                        snapshot,
                        is_auto: false,
                        auto_source: None,
                    });
                deliver_refresh(handle.clone(), key, outcome);
            }
            WeatherRequest::City { query } => {
                let mut latest_query = query;
                let mut deadline = Instant::now() + Duration::from_millis(160);
                loop {
                    let now = Instant::now();
                    let Some(remaining) = deadline.checked_duration_since(now) else {
                        break;
                    };
                    match rx.recv_timeout(remaining) {
                        Ok(WeatherRequest::City { query }) => {
                            latest_query = query;
                            deadline = Instant::now() + Duration::from_millis(160);
                        }
                        Ok(other) => {
                            queued.push_back(other);
                        }
                        Err(RecvTimeoutError::Timeout) => break,
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
                let key = city_inflight_key(&latest_query);
                let outcome = geocode_city(&latest_query).and_then(|place| {
                    fetch_snapshot(&place, now_unix()).map(|snapshot| WeatherRefreshOutcome {
                        inflight_key: key.clone(),
                        place,
                        snapshot,
                        is_auto: false,
                        auto_source: None,
                    })
                });
                deliver_refresh(handle.clone(), key, outcome);
            }
        }
    }
}

fn resolve_local_place(
    default_location: &str,
    place_hint: Option<WeatherPlace>,
    geocode: impl FnOnce(&str) -> Result<WeatherPlace, String>,
    auto: impl FnOnce() -> Result<WeatherPlace, String>,
) -> Result<WeatherPlace, String> {
    let default_location = default_location.trim();
    if !default_location.is_empty() {
        return geocode(default_location);
    }
    match place_hint {
        Some(place) => Ok(place),
        None => auto(),
    }
}

fn deliver_refresh(
    handle: AppHandle<AppState>,
    error_key: String,
    outcome: Result<WeatherRefreshOutcome, String>,
) {
    match outcome {
        Ok(outcome) => {
            handle.update(move |s: &mut AppState, tx: &mut Tx| {
                s.finish_weather_refresh(outcome, tx);
            });
        }
        Err(err) => {
            handle.update(move |s: &mut AppState, tx: &mut Tx| {
                s.finish_weather_error(error_key, err, tx);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_raw() -> &'static str {
        r#"{
          "current": {
            "time": "2026-12-29T17:15",
            "temperature_2m": 14.2,
            "relative_humidity_2m": 81,
            "apparent_temperature": 12.8,
            "is_day": 0,
            "weather_code": 2,
            "wind_speed_10m": 18.5,
            "wind_direction_10m": 225,
            "pressure_msl": 1008.2,
            "cloud_cover": 74,
            "wind_gusts_10m": 31.6
          },
          "hourly": {
            "time": ["2026-12-29T15:00","2026-12-29T16:00","2026-12-29T17:00","2026-12-29T18:00","2026-12-29T19:00","2026-12-29T20:00","2026-12-29T21:00","2026-12-29T22:00","2026-12-29T23:00","2026-12-30T00:00"],
            "temperature_2m": [15.0,14.8,14.2,13.9,13.4,13.0,12.8,12.5,12.1,11.8],
            "weather_code": [3,3,2,2,3,3,3,3,3,3],
            "precipitation_probability": [10,15,20,25,30,35,40,45,50,55],
            "is_day": [1,0,0,0,0,0,0,0,0,0]
          },
          "daily": {
            "time": ["2026-12-29","2026-12-30","2026-12-31","2027-01-01","2027-01-02","2027-01-03"],
            "weather_code": [2,3,61,3,3,61],
            "temperature_2m_max": [16.1,15.0,13.0,11.0,10.0,9.0],
            "temperature_2m_min": [9.4,8.0,7.5,6.0,5.0,4.0],
            "precipitation_probability_max": [20,30,80,40,45,70],
            "uv_index_max": [0.4,0.8,1.2,1.6,2.0,2.4],
            "sunrise": ["2026-12-29T08:05","2026-12-30T08:06","2026-12-31T08:07","2027-01-01T08:08","2027-01-02T08:09","2027-01-03T08:10"],
            "sunset": ["2026-12-29T16:01","2026-12-30T16:02","2026-12-31T16:03","2027-01-01T16:04","2027-01-02T16:05","2027-01-03T16:06"]
          }
        }"#
    }

    fn place() -> WeatherPlace {
        WeatherPlace {
            name: "London".to_owned(),
            admin1: Some("England".to_owned()),
            country: Some("United Kingdom".to_owned()),
            country_code: "GB".to_owned(),
            latitude: 51.5072,
            longitude: -0.1276,
        }
    }

    #[test]
    fn parses_weather_query_prefixes_and_city_forms() {
        for prefix in ["w", "we", "wea", "weat", "weath", "weathe", "weather"] {
            assert_eq!(parse_query(prefix), Some(String::new()), "{prefix}");
        }
        assert_eq!(parse_query("wo"), None);
        assert_eq!(parse_query("word"), None);
        assert_eq!(parse_query("fore"), Some(String::new()));
        assert_eq!(parse_query("forecast"), Some(String::new()));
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
    }

    #[test]
    fn parses_snapshot_hourly_daily_and_result_formatting() {
        let snapshot = parse_snapshot(&place(), sample_raw(), 1_000).unwrap();
        assert_eq!(snapshot.current.temp_c, 14.2);
        assert_eq!(snapshot.current.feels_like_c, 12.8);
        assert_eq!(snapshot.current.humidity_pct, 81);
        assert_eq!(snapshot.current.wind_dir_deg, 225);
        assert_eq!(snapshot.current.pressure_hpa, Some(1008.2));
        assert_eq!(snapshot.current.cloud_cover_pct, Some(74));
        assert_eq!(snapshot.current.wind_gusts_kmh, Some(31.6));
        assert!(!snapshot.current.is_day);
        assert_eq!(snapshot.hourly.len(), HOURLY_COLUMNS);
        assert_eq!(snapshot.hourly.first().unwrap().time, "2026-12-29T17:00");
        assert_eq!(snapshot.hourly.first().unwrap().precip_prob, Some(20));
        assert_eq!(snapshot.daily.len(), DAILY_DAYS);
        assert_eq!(snapshot.daily[0].high_c, 16.1);
        assert_eq!(snapshot.daily[0].precip_prob, Some(20));
        assert_eq!(snapshot.daily[0].uv_index_max, Some(0.4));
        assert_eq!(
            snapshot.daily[0].sunrise.as_deref(),
            Some("2026-12-29T08:05")
        );
        assert_eq!(
            snapshot.daily[0].sunset.as_deref(),
            Some("2026-12-29T16:01")
        );
        assert_eq!(
            local_time_label("2026-12-29T08:05"),
            Some("08:05".to_owned())
        );
        assert_eq!(local_time_label("not-a-time"), None);
        assert_eq!(hour_label("2026-12-29T17:00"), "5 pm");
        assert_eq!(hour_label("2026-12-29T00:00"), "12 am");
        assert_eq!(hour_label("2026-12-29T12:00"), "12 pm");
        assert_eq!(hour_label("2026-12-29T22:00"), "10 pm");
        assert_eq!(day_label("2026-12-29", 0), "Today");
        assert_eq!(day_label("2026-12-30", 1), "Wed");
        assert_eq!(compass(225), "SW");
        assert_eq!(wmo_icon(0, true), "weather-sun");
        assert_eq!(wmo_icon(0, false), "weather-moon");
        assert_eq!(wmo_icon(61, true), "weather-rain");

        let loc = LocaleFormat::for_tag("en-GB");
        let res = result_from_snapshot("weather in London", &snapshot, &loc, WeatherUnit::Auto);
        assert_eq!(res.formatted_output, "14°C · Partly cloudy");
        assert!(res.normalized_expression.contains("London, GB"));
        assert!(res.normalized_expression.contains("H:16° L:9°"));
        assert!(res.normalized_expression.contains("19 km/h"));

        let us = LocaleFormat::for_tag("en-US");
        let res = result_from_snapshot("weather in London", &snapshot, &us, WeatherUnit::Auto);
        assert_eq!(res.formatted_output, "58°F · Partly cloudy");
        assert!(res.normalized_expression.contains("H:61°"));
        assert!(res.normalized_expression.contains("11 mph"));

        let forced = result_from_snapshot(
            "weather in London",
            &snapshot,
            &loc,
            WeatherUnit::Fahrenheit,
        );
        assert_eq!(forced.formatted_output, "58°F · Partly cloudy");
    }

    #[test]
    fn local_weather_prefers_default_location_then_hint_then_auto() {
        let place = |name: &str| WeatherPlace {
            name: name.to_owned(),
            ..WeatherPlace::default()
        };
        let resolved = resolve_local_place(
            " Paris ",
            Some(place("Hint")),
            |query| {
                assert_eq!(query, "Paris");
                Ok(place("Paris"))
            },
            || panic!("auto location should not run when default_location is set"),
        )
        .unwrap();
        assert_eq!(resolved.name, "Paris");

        let resolved = resolve_local_place(
            "  ",
            Some(place("Hint")),
            |_| panic!("geocoding should not run with a fresh hint"),
            || panic!("auto location should not run with a hint"),
        )
        .unwrap();
        assert_eq!(resolved.name, "Hint");

        let resolved = resolve_local_place(
            "",
            None,
            |_| panic!("geocoding should not run without default_location"),
            || Ok(place("Auto")),
        )
        .unwrap();
        assert_eq!(resolved.name, "Auto");
    }

    #[test]
    fn older_cached_snapshots_default_optional_details() {
        let snapshot: WeatherSnapshot =
            serde_json::from_str(r#"{"current":{},"daily":[{}]}"#).unwrap();
        assert_eq!(snapshot.current.pressure_hpa, None);
        assert_eq!(snapshot.current.cloud_cover_pct, None);
        assert_eq!(snapshot.current.wind_gusts_kmh, None);
        assert_eq!(snapshot.daily[0].uv_index_max, None);
        assert_eq!(snapshot.daily[0].sunrise, None);
        assert_eq!(snapshot.daily[0].sunset, None);
    }

    #[test]
    fn geocoding_returns_multiple_places_and_parses_geojs() {
        let raw = r#"{"results":[
          {"name":"London","admin1":"England","country":"United Kingdom","country_code":"GB","latitude":51.5072,"longitude":-0.1276},
          {"name":"London","admin1":"Ontario","country":"Canada","country_code":"CA","latitude":42.9834,"longitude":-81.233},
          {"name":"London","admin1":"Ohio","country":"United States","country_code":"US","latitude":39.8865,"longitude":-83.4483}
        ]}"#;
        let places = parse_geocoding_results(raw).unwrap();
        assert_eq!(places.len(), 3);
        assert_eq!(places[0].search_subtitle(), "England, United Kingdom");
        assert_eq!(places[1].country_code, "CA");

        let geo = parse_geojs(
            r#"{"city":"Dunstable","latitude":"51.8876","longitude":"-0.5221","country_code":"GB"}"#,
        )
        .unwrap();
        assert_eq!(geo.name, "Dunstable");
        assert_eq!(geo.short_label(), "Dunstable");
        assert_eq!(geo.key(), "51.8876,-0.5221");
    }

    #[test]
    fn cache_round_trips_bounded_snapshots_and_finds_cities() {
        let snapshot = parse_snapshot(&place(), sample_raw(), 1_000).unwrap();
        let mut cache = WeatherCache::default();
        for index in 0..(MAX_CACHED_SNAPSHOTS + 2) {
            let mut next = snapshot.clone();
            next.place.latitude += index as f64;
            next.place.name = format!("Place {index}");
            cache.upsert(next);
        }
        assert_eq!(cache.snapshots.len(), MAX_CACHED_SNAPSHOTS);
        assert_eq!(cache.snapshots[0].place.name, "Place 9");

        cache.upsert(snapshot.clone());
        cache.auto_location = Some(place());
        assert_eq!(cache.auto_snapshot().unwrap().place.name, "London");
        assert_eq!(
            cache.snapshot_for_city("london").unwrap().place.name,
            "London"
        );
        assert_eq!(
            cache.snapshot_for_city("London UK").unwrap().place.name,
            "London"
        );
        assert_eq!(
            cache.snapshot_for_city("london, gb").unwrap().place.name,
            "London"
        );
        assert!(cache.snapshot_for_city("paris").is_none());
        assert!(cache.snapshot_for_city("london ontario").is_none());
        assert_eq!(
            cache.snapshot_for_city("london uk").unwrap().place.name,
            "London"
        );

        let mut parisot = snapshot.clone();
        parisot.place = WeatherPlace {
            name: "Parisot".to_owned(),
            admin1: Some("Occitanie".to_owned()),
            country: Some("France".to_owned()),
            country_code: "FR".to_owned(),
            latitude: 43.9667,
            longitude: 1.85,
        };
        cache.upsert(parisot);
        assert!(cache.snapshot_for_city("paris").is_none());

        let mut munich = snapshot.clone();
        munich.place = WeatherPlace {
            name: "München".to_owned(),
            admin1: Some("Bavaria".to_owned()),
            country: Some("Germany".to_owned()),
            country_code: "DE".to_owned(),
            latitude: 48.1372,
            longitude: 11.5756,
        };
        cache.upsert(munich);
        assert_eq!(
            cache.snapshot_for_city("MÜNCHEN").unwrap().place.name,
            "München"
        );
        assert_eq!(
            cache
                .snapshot_for_city("münchen bavaria")
                .unwrap()
                .place
                .name,
            "München"
        );

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("weather_cache.json");
        save_cache(&path, &cache).unwrap();
        let loaded = load_cache(&path).unwrap();
        assert_eq!(loaded.auto_location, cache.auto_location);
        assert_eq!(loaded.snapshots.len(), cache.snapshots.len());
        let mut updated = loaded;
        updated.upsert(snapshot.clone());
        assert_eq!(updated.snapshots[0].place.name, "London");
    }

    #[test]
    fn pin_label_uses_three_letters_or_word_initials_with_country() {
        assert_eq!(place().pin_label(), "LON, GB");
        let new_york = WeatherPlace {
            name: "New York".to_owned(),
            admin1: Some("New York".to_owned()),
            country: Some("United States".to_owned()),
            country_code: "us".to_owned(),
            latitude: 40.7128,
            longitude: -74.0060,
        };
        assert_eq!(new_york.pin_label(), "NY, US");
        let san_francisco = WeatherPlace {
            name: "San Francisco".to_owned(),
            country_code: "US".to_owned(),
            ..new_york.clone()
        };
        assert_eq!(san_francisco.pin_label(), "SF, US");
        let local = WeatherPlace {
            name: "Dunstable".to_owned(),
            country_code: String::new(),
            ..place()
        };
        assert_eq!(local.pin_label(), "DUN");
    }

    #[test]
    fn pinned_locations_toggle_cap_persist_and_load_cleanly() {
        let mut cache = WeatherCache::default();
        let places: Vec<WeatherPlace> = (0..6)
            .map(|index| WeatherPlace {
                name: format!("City {index}"),
                country_code: "GB".to_owned(),
                latitude: 51.0 + index as f64,
                longitude: -0.1,
                ..WeatherPlace::default()
            })
            .collect();
        for place in &places[..MAX_PINNED_LOCATIONS] {
            assert_eq!(cache.toggle_pin(place.clone()), PinToggle::Pinned);
        }
        assert_eq!(cache.pinned_locations.len(), MAX_PINNED_LOCATIONS);
        assert_eq!(
            cache.toggle_pin(places[MAX_PINNED_LOCATIONS].clone()),
            PinToggle::Full
        );
        assert_eq!(cache.toggle_pin(places[0].clone()), PinToggle::Unpinned);
        assert!(!cache.is_pinned(&places[0]));
        assert_eq!(cache.toggle_pin(places[0].clone()), PinToggle::Pinned);
        assert!(cache.is_pinned(&places[0]));

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("weather_cache.json");
        // Oversized or duplicated pin lists are normalized when loaded.
        let mut oversized = cache.clone();
        oversized.pinned_locations.push(places[5].clone());
        oversized.pinned_locations.push(places[0].clone());
        save_cache(&path, &oversized).unwrap();
        let loaded = load_cache(&path).unwrap();
        assert_eq!(loaded.pinned_locations.len(), MAX_PINNED_LOCATIONS);
        assert_eq!(
            loaded
                .pinned_locations
                .iter()
                .filter(|place| place.key() == places[0].key())
                .count(),
            1
        );

        // Duplicates before the cap must not displace later unique pins when loading.
        let mut duplicate_first = cache.clone();
        duplicate_first.pinned_locations = vec![
            places[0].clone(),
            places[0].clone(),
            places[1].clone(),
            places[2].clone(),
            places[3].clone(),
            places[4].clone(),
        ];
        save_cache(&path, &duplicate_first).unwrap();
        let loaded = load_cache(&path).unwrap();
        assert_eq!(
            loaded
                .pinned_locations
                .iter()
                .map(|place| place.key())
                .collect::<Vec<_>>(),
            places[..MAX_PINNED_LOCATIONS]
                .iter()
                .map(|place| place.key())
                .collect::<Vec<_>>()
        );

        let legacy_value = serde_json::json!({
            "version": CACHE_VERSION,
            "auto_location": place(),
            "snapshots": [],
        });
        let legacy_path = dir.path().join("legacy_weather_cache.json");
        std::fs::write(&legacy_path, serde_json::to_vec(&legacy_value).unwrap()).unwrap();
        let legacy = load_cache(&legacy_path).unwrap();
        assert!(legacy.pinned_locations.is_empty());
    }
}
