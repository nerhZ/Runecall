//! Debounced, generation-cancelled async worker for keyless live evaluators
//! (Weather via Open-Meteo, Travel Time via Nominatim + OSRM, Public IP via ipify,
//! Sun via Open-Meteo, Air Quality/UV via Open-Meteo, Holidays via Nager.Date,
//! and DNS via Google Public DNS).

pub mod air_quality;
pub mod dns;
pub mod holidays;
pub mod http;
pub mod public_ip;
pub mod sun;
pub mod travel;
pub mod weather;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use rune::{AppHandle, Tx};

use crate::app::AppState;
use crate::eval::{EngineConfig, EvalModule, EvaluationResult, LocaleFormat, VisualMetadata};

const DEBOUNCE: Duration = Duration::from_millis(250);
const CACHE_TTL: Duration = Duration::from_secs(600);
const PUBLIC_IP_TTL: Duration = Duration::from_secs(60);
const GEO_TTL: Duration = Duration::from_secs(6 * 3600);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LiveIntent {
    Weather {
        city: String,
    },
    Travel {
        origin: String,
        destination: String,
    },
    PublicIp,
    Sun {
        city: String,
        kind: sun::SunKind,
    },
    Air {
        city: String,
        kind: air_quality::AirKind,
    },
    Holiday(holidays::HolidayScope),
    Dns {
        query: dns::DnsQuery,
    },
}

/// Detect whether a root-search query should trigger a debounced keyless live lookup.
pub fn detect_intent(query: &str, config: &EngineConfig) -> Option<LiveIntent> {
    let trimmed = query.trim();
    if trimmed.is_empty() || trimmed.starts_with('=') {
        return None;
    }
    if config.enable_public_ip && public_ip::parse_query(trimmed) {
        return Some(LiveIntent::PublicIp);
    }
    if config.enable_weather
        && let Some(city) = weather::parse_query(trimmed)
    {
        return Some(LiveIntent::Weather { city });
    }
    if config.enable_travel_time
        && let Some((origin, destination)) = travel::parse_query(trimmed)
    {
        return Some(LiveIntent::Travel {
            origin,
            destination,
        });
    }
    if config.enable_sun
        && let Some((kind, city)) = sun::parse_query(trimmed)
    {
        return Some(LiveIntent::Sun { city, kind });
    }
    if config.enable_air_quality
        && let Some((kind, city)) = air_quality::parse_query(trimmed)
    {
        return Some(LiveIntent::Air { city, kind });
    }
    if config.enable_holidays
        && let Some(scope) = holidays::parse_query(trimmed)
    {
        return Some(LiveIntent::Holiday(scope));
    }
    if config.enable_dns
        && let Some(query) = dns::parse_query(trimmed)
    {
        return Some(LiveIntent::Dns { query });
    }
    None
}

pub fn loading_placeholder(query: &str, intent: &LiveIntent) -> EvaluationResult {
    let (module, label) = match intent {
        LiveIntent::Weather { city } => {
            if city.is_empty() {
                (EvalModule::Weather, "Checking local weather…".to_owned())
            } else {
                (EvalModule::Weather, format!("Checking weather in {city}…"))
            }
        }
        LiveIntent::Travel {
            origin,
            destination,
        } => (
            EvalModule::Travel,
            format!("Calculating route {origin} → {destination}…"),
        ),
        LiveIntent::PublicIp => (EvalModule::PublicIp, "Checking your public IP…".to_owned()),
        LiveIntent::Sun { city, kind } => {
            let what = kind.as_str();
            let label = if city.is_empty() {
                format!("Checking {what}…")
            } else {
                format!("Checking {what} in {city}…")
            };
            (EvalModule::Sun, label)
        }
        LiveIntent::Air { city, kind } => {
            let module = match kind {
                air_quality::AirKind::Aqi => EvalModule::AirQuality,
                air_quality::AirKind::Uv => EvalModule::Uv,
            };
            let what = match kind {
                air_quality::AirKind::Aqi => "air quality",
                air_quality::AirKind::Uv => "UV index",
            };
            let label = if city.is_empty() {
                format!("Checking {what}…")
            } else {
                format!("Checking {what} in {city}…")
            };
            (module, label)
        }
        LiveIntent::Holiday(_) => (EvalModule::Holiday, "Checking public holidays…".to_owned()),
        LiveIntent::Dns { query } => (
            EvalModule::Dns,
            format!(
                "Looking up {} ({})…",
                query.host,
                query.record_type.as_str()
            ),
        ),
    };
    EvaluationResult::new(
        module,
        query,
        query,
        "Loading…",
        "",
        Some(VisualMetadata::Loading { label }),
        Vec::new(),
    )
}

pub struct LiveRequest {
    pub generation: u64,
    pub query: String,
    pub intent: LiveIntent,
    pub default_location: String,
    pub locale: LocaleFormat,
    /// Bypass the in-memory TTL cache (manual refresh action).
    pub force: bool,
}

#[derive(Clone)]
pub struct LiveEvalService {
    tx: Sender<LiveRequest>,
    latest: Arc<AtomicU64>,
}

impl LiveEvalService {
    pub fn spawn(handle: AppHandle<AppState>) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel::<LiveRequest>();
        let latest = Arc::new(AtomicU64::new(0));
        let worker_latest = Arc::clone(&latest);
        std::thread::Builder::new()
            .name("runecall-live-eval".to_owned())
            .spawn(move || worker_loop(rx, worker_latest, handle))
            .map_err(|err| format!("could not start live eval worker: {err}"))?;
        Ok(Self { tx, latest })
    }

    pub fn request(&self, req: LiveRequest) {
        self.latest.fetch_max(req.generation, Ordering::AcqRel);
        let _ = self.tx.send(req);
    }

    pub fn cancel(&self, generation: u64) {
        self.latest.fetch_max(generation, Ordering::AcqRel);
    }
}

/// Merge a newer request into the pending debounce slot. A forced refresh for the same intent
/// keeps its cache bypass even if a non-forced request arrives during the debounce window.
fn coalesce_live_request(pending: &mut LiveRequest, mut newer: LiveRequest) {
    if pending.intent == newer.intent {
        newer.force |= pending.force;
    }
    *pending = newer;
}

const MAX_LIVE_CACHE_ENTRIES: usize = 256;

fn worker_loop(rx: Receiver<LiveRequest>, latest: Arc<AtomicU64>, handle: AppHandle<AppState>) {
    // Key -> (expires_at, result)
    let mut cache: HashMap<String, (Instant, EvaluationResult)> = HashMap::new();
    let mut auto_geo: Option<(Instant, (String, f64, f64))> = None;

    while let Ok(mut pending) = rx.recv() {
        // Debounce: wait 250ms and keep only the newest request.
        loop {
            match rx.recv_timeout(DEBOUNCE) {
                Ok(newer) => coalesce_live_request(&mut pending, newer),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        if pending.generation < latest.load(Ordering::Acquire) {
            continue;
        }

        let cache_key = match &pending.intent {
            LiveIntent::Weather { city } => format!(
                "weather|{}|{}|{}",
                city.trim().to_ascii_lowercase(),
                pending.default_location.trim().to_ascii_lowercase(),
                pending.locale.tag
            ),
            LiveIntent::Travel {
                origin,
                destination,
            } => format!(
                "travel|{}|{}|{}",
                origin.trim().to_ascii_lowercase(),
                destination.trim().to_ascii_lowercase(),
                pending.locale.tag
            ),
            LiveIntent::PublicIp => "public-ip".to_owned(),
            LiveIntent::Sun { city, kind } => format!(
                "sun|{}|{}|{}|{}",
                kind.as_str(),
                city.trim().to_ascii_lowercase(),
                pending.default_location.trim().to_ascii_lowercase(),
                pending.locale.tag
            ),
            LiveIntent::Air { city, kind } => format!(
                "air|{}|{}|{}|{}",
                kind.as_str(),
                city.trim().to_ascii_lowercase(),
                pending.default_location.trim().to_ascii_lowercase(),
                pending.locale.tag
            ),
            LiveIntent::Holiday(scope) => match scope {
                holidays::HolidayScope::Local => {
                    format!("holiday|local|{}", pending.locale.country_code)
                }
                holidays::HolidayScope::Country(country) => {
                    format!("holiday|country|{}", country.trim().to_ascii_lowercase())
                }
            },
            LiveIntent::Dns { query } => {
                format!("dns|{}|{}", query.host, query.record_type.as_str())
            }
        };
        let cache_ttl = if matches!(pending.intent, LiveIntent::PublicIp) {
            PUBLIC_IP_TTL
        } else {
            CACHE_TTL
        };
        if !pending.force
            && let Some((expires_at, hit)) = cache.get(&cache_key)
            && Instant::now() < *expires_at
        {
            let generation = pending.generation;
            let q = pending.query.clone();
            let res = hit.clone();
            handle.update(move |s: &mut AppState, tx: &mut Tx| {
                s.finish_live_eval(generation, q, Ok(res), tx);
            });
            continue;
        }

        let result = match &pending.intent {
            // Weather uses the dedicated prewarmed weather store/worker so it can render from a
            // persisted snapshot without waiting for debounce or a network round trip.
            LiveIntent::Weather { .. } => {
                Err("Weather is handled by the weather service".to_owned())
            }
            LiveIntent::Travel {
                origin,
                destination,
            } => travel::fetch_travel_time(&pending.query, origin, destination, &pending.locale),
            LiveIntent::PublicIp => public_ip::fetch_public_ip(&pending.query),
            LiveIntent::Sun { city, kind } => {
                let target_city = if city.is_empty() {
                    pending.default_location.trim()
                } else {
                    city.as_str()
                };
                resolve_coords(target_city, &mut auto_geo).and_then(|(label, lat, lon)| {
                    sun::fetch_sun(&pending.query, &label, lat, lon, *kind)
                })
            }
            LiveIntent::Air { city, kind } => {
                let target_city = if city.is_empty() {
                    pending.default_location.trim()
                } else {
                    city.as_str()
                };
                resolve_coords(target_city, &mut auto_geo).and_then(|(label, lat, lon)| {
                    air_quality::fetch_air_quality(&pending.query, &label, lat, lon, *kind)
                })
            }
            LiveIntent::Holiday(scope) => {
                let country = match scope {
                    holidays::HolidayScope::Local => {
                        let code = pending.locale.country_code.trim();
                        if code.is_empty() {
                            Err("Could not determine your country; try holidays <country>"
                                .to_owned())
                        } else {
                            holidays::country_for_code(code)
                                .ok_or_else(|| format!("No public holiday data for {code}"))
                        }
                    }
                    holidays::HolidayScope::Country(name) => holidays::resolve_country(name)
                        .ok_or_else(|| format!("Unknown country `{name}`; try holidays Japan")),
                };
                country.and_then(|country| {
                    holidays::fetch_next_holiday(&pending.query, country, holidays::today_local())
                })
            }
            LiveIntent::Dns { query } => dns::fetch_dns(&pending.query, query),
        };

        // Drop stale results if user typed while curl was in flight.
        if pending.generation < latest.load(Ordering::Acquire) {
            continue;
        }
        if let Ok(ref eval_res) = result {
            let now = Instant::now();
            cache.retain(|_, (expires_at, _)| now < *expires_at);
            if !cache.contains_key(&cache_key)
                && cache.len() >= MAX_LIVE_CACHE_ENTRIES
                && let Some(oldest_key) = cache
                    .iter()
                    .min_by_key(|(_, (expires_at, _))| *expires_at)
                    .map(|(k, _)| k.clone())
            {
                cache.remove(&oldest_key);
            }
            cache.insert(cache_key, (now + cache_ttl, eval_res.clone()));
        }
        let generation = pending.generation;
        let q = pending.query;
        handle.update(move |s: &mut AppState, tx: &mut Tx| {
            s.finish_live_eval(generation, q, result, tx);
        });
    }
}

/// Resolve coordinates for a named city or the auto-located user position, caching GeoJS
/// lookups for six hours.
fn resolve_coords(
    city: &str,
    auto_geo: &mut Option<(Instant, (String, f64, f64))>,
) -> Result<(String, f64, f64), String> {
    let target = city.trim();
    if target.is_empty() {
        if let Some((at, cached_geo)) = auto_geo.as_ref()
            && at.elapsed() < GEO_TTL
        {
            return Ok(cached_geo.clone());
        }
        let place = weather::fetch_auto_location()?;
        let geo = (place.short_label(), place.latitude, place.longitude);
        *auto_geo = Some((Instant::now(), geo.clone()));
        Ok(geo)
    } else {
        let place = weather::geocode_city(target)?;
        Ok((place.short_label(), place.latitude, place.longitude))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(generation: u64, intent: LiveIntent, force: bool) -> LiveRequest {
        LiveRequest {
            generation,
            query: "q".to_owned(),
            intent,
            default_location: String::new(),
            locale: LocaleFormat::default(),
            force,
        }
    }

    #[test]
    fn debounce_coalescing_preserves_force_for_same_intent() {
        let mut pending = request(1, LiveIntent::PublicIp, true);
        coalesce_live_request(&mut pending, request(2, LiveIntent::PublicIp, false));
        assert_eq!(pending.generation, 2);
        assert!(
            pending.force,
            "forced refresh survives a non-forced follow-up"
        );

        let mut pending = request(3, LiveIntent::PublicIp, true);
        coalesce_live_request(
            &mut pending,
            request(
                4,
                LiveIntent::Weather {
                    city: "London".to_owned(),
                },
                false,
            ),
        );
        assert_eq!(pending.generation, 4);
        assert!(!pending.force, "force for a different intent is dropped");
    }

    #[test]
    fn detects_new_live_intents_toggles_and_loading_placeholders() {
        let config = crate::eval::EngineConfig::default();
        assert_eq!(
            detect_intent("sunrise in Tokyo", &config),
            Some(LiveIntent::Sun {
                city: "Tokyo".to_owned(),
                kind: sun::SunKind::Sunrise,
            })
        );
        assert_eq!(
            detect_intent("uv in Lisbon", &config),
            Some(LiveIntent::Air {
                city: "Lisbon".to_owned(),
                kind: air_quality::AirKind::Uv,
            })
        );
        assert_eq!(
            detect_intent("next bank holiday", &config),
            Some(LiveIntent::Holiday(holidays::HolidayScope::Local))
        );
        assert_eq!(
            detect_intent("holidays in Japan", &config),
            Some(LiveIntent::Holiday(holidays::HolidayScope::Country(
                "Japan".to_owned()
            )))
        );
        let query = dns::parse_query("mx example.com").unwrap();
        assert_eq!(
            detect_intent("mx example.com", &config),
            Some(LiveIntent::Dns { query })
        );

        let mut disabled = config.clone();
        disabled.enable_sun = false;
        disabled.enable_air_quality = false;
        disabled.enable_holidays = false;
        disabled.enable_dns = false;
        assert_eq!(detect_intent("sunrise", &disabled), None);
        assert_eq!(detect_intent("aqi", &disabled), None);
        assert_eq!(detect_intent("next bank holiday", &disabled), None);
        assert_eq!(detect_intent("dns github.com", &disabled), None);

        let sun_loading = loading_placeholder(
            "sunrise in Tokyo",
            &LiveIntent::Sun {
                city: "Tokyo".to_owned(),
                kind: sun::SunKind::Sunrise,
            },
        );
        assert!(sun_loading.is_loading());
        assert_eq!(sun_loading.module, crate::eval::EvalModule::Sun);
        assert!(sun_loading.normalized_expression.contains("Tokyo"));

        let aqi_loading = loading_placeholder(
            "aqi",
            &LiveIntent::Air {
                city: String::new(),
                kind: air_quality::AirKind::Aqi,
            },
        );
        assert_eq!(aqi_loading.module, crate::eval::EvalModule::AirQuality);
        assert!(aqi_loading.is_loading());

        let uv_loading = loading_placeholder(
            "uv in Lisbon",
            &LiveIntent::Air {
                city: "Lisbon".to_owned(),
                kind: air_quality::AirKind::Uv,
            },
        );
        assert_eq!(uv_loading.module, crate::eval::EvalModule::Uv);
        assert!(uv_loading.normalized_expression.contains("Lisbon"));

        let holiday_loading = loading_placeholder(
            "holidays in Japan",
            &LiveIntent::Holiday(holidays::HolidayScope::Country("Japan".to_owned())),
        );
        assert_eq!(holiday_loading.module, crate::eval::EvalModule::Holiday);
        assert!(holiday_loading.is_loading());

        let dns_loading = loading_placeholder(
            "dns github.com",
            &LiveIntent::Dns {
                query: dns::parse_query("dns github.com").unwrap(),
            },
        );
        assert_eq!(dns_loading.module, crate::eval::EvalModule::Dns);
        assert!(dns_loading.normalized_expression.contains("github.com"));
    }
}
