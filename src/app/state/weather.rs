//! weather substate for AppState.

use rune::TextEdit;
use std::collections::{HashMap, HashSet};

/// Weather cache, search state, selected place, and worker handle.
pub struct WeatherState {
    pub cache: crate::eval::live::weather::WeatherCache,
    pub inflight: HashSet<String>,
    pub search_cache: HashMap<String, Vec<crate::eval::live::weather::WeatherPlace>>,
    pub search_results: Vec<crate::eval::live::weather::WeatherPlace>,
    pub search_selected: usize,
    pub search_generation: u64,
    pub search_pending: bool,
    pub search_error: Option<String>,
    pub city_query: TextEdit,
    /// `None` follows the auto-located place; `Some` is a city chosen in the weather view.
    pub selected: Option<crate::eval::live::weather::WeatherPlace>,
    /// Previous rendered snapshot while the newly selected place has no cache entry.
    pub retained_snapshot: Option<crate::eval::live::weather::WeatherSnapshot>,
    pub return_query: String,
    pub error: Option<String>,
    pub hero_prev: Option<i64>,
    pub hero_seen: Option<i64>,
    pub hero_token: u64,
    /// Keep Weather data updates stationary except for the temperature roll.
    pub stationary: bool,
    pub(crate) service: Option<crate::eval::live::weather::WeatherService>,
}
