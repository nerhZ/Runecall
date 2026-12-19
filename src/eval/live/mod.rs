//! Debounced, generation-cancelled async worker for keyless live evaluators
//! (Weather via Open-Meteo & Travel Time via Nominatim + OSRM).

pub mod http;
pub mod public_ip;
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
    Weather { city: String },
    Travel { origin: String, destination: String },
    PublicIp,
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

fn worker_loop(rx: Receiver<LiveRequest>, latest: Arc<AtomicU64>, handle: AppHandle<AppState>) {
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
        };
        let cache_ttl = if matches!(pending.intent, LiveIntent::PublicIp) {
            PUBLIC_IP_TTL
        } else {
            CACHE_TTL
        };
        if !pending.force
            && let Some((at, hit)) = cache.get(&cache_key)
            && at.elapsed() < cache_ttl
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
            LiveIntent::Weather { city } => {
                let target_city = if city.is_empty() {
                    pending.default_location.trim()
                } else {
                    city.as_str()
                };
                let coords = if target_city.is_empty() {
                    if let Some((at, cached_geo)) = &auto_geo
                        && at.elapsed() < GEO_TTL
                    {
                        Ok(cached_geo.clone())
                    } else {
                        weather::fetch_auto_location().inspect(|geo| {
                            auto_geo = Some((Instant::now(), geo.clone()));
                        })
                    }
                } else {
                    weather::geocode_city(target_city)
                };
                coords.and_then(|(label, lat, lon)| {
                    weather::fetch_weather(&pending.query, &label, lat, lon, &pending.locale)
                })
            }
            LiveIntent::Travel {
                origin,
                destination,
            } => travel::fetch_travel_time(&pending.query, origin, destination, &pending.locale),
            LiveIntent::PublicIp => public_ip::fetch_public_ip(&pending.query),
        };

        // Drop stale results if user typed while curl was in flight.
        if pending.generation < latest.load(Ordering::Acquire) {
            continue;
        }
        if let Ok(ref eval_res) = result {
            cache.insert(cache_key, (Instant::now(), eval_res.clone()));
        }
        let generation = pending.generation;
        let q = pending.query;
        handle.update(move |s: &mut AppState, tx: &mut Tx| {
            s.finish_live_eval(generation, q, result, tx);
        });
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
}
