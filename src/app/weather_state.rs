use super::AppState;
use crate::eval::live::weather;
use crate::model::Notice;
use crate::model::Scope;
use crate::model::SubView;
use rune::TextEdit;
use rune::Tx;

impl AppState {
    pub(super) fn weather_result(
        &self,
        snapshot: &weather::WeatherSnapshot,
        raw_query: &str,
    ) -> crate::eval::EvaluationResult {
        weather::result_from_snapshot(
            raw_query,
            snapshot,
            &self.eval.locale,
            self.settings.evaluation.weather_unit,
        )
    }

    pub(crate) fn weather_display_imperial(&self) -> bool {
        self.settings
            .evaluation
            .weather_unit
            .for_imperial(self.eval.locale.uses_imperial)
    }

    pub(crate) fn selected_weather_snapshot(&self) -> Option<weather::WeatherSnapshot> {
        if let Some(place) = &self.weather.selected {
            self.weather.cache.snapshot_at(place).cloned()
        } else {
            self.weather.cache.auto_snapshot().cloned()
        }
    }

    pub(crate) fn displayed_weather_snapshot(&self) -> Option<weather::WeatherSnapshot> {
        self.selected_weather_snapshot()
            .or_else(|| self.weather.retained_snapshot.clone())
    }

    pub(crate) fn weather_inflight_key_selected(&self) -> String {
        if let Some(place) = &self.weather.selected {
            weather::place_inflight_key(place)
        } else {
            weather::AUTO_INFLIGHT_KEY.to_owned()
        }
    }

    pub(super) fn active_compact_city_key(&self) -> Option<String> {
        if self.search.scope != Scope::All {
            return None;
        }
        match crate::eval::live::detect_intent(&self.search.query.text, &self.settings.evaluation) {
            Some(crate::eval::live::LiveIntent::Weather { city }) if !city.is_empty() => {
                Some(weather::city_inflight_key(&city))
            }
            _ => None,
        }
    }

    pub fn retry_selected_weather(&mut self, tx: &mut Tx) {
        self.weather.error = None;
        self.weather.stationary = true;
        self.ensure_selected_weather(true);
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
        tx.focus("query", false);
    }

    /// Warm the weather cache for the auto-located place without blocking the UI.
    pub fn start_weather_prewarm(&mut self) {
        if !self.settings.evaluation.enable_weather {
            return;
        }
        self.ensure_local_weather(false);
    }

    pub(super) fn ensure_local_weather(&mut self, force: bool) {
        if let Some(place) = self.weather.selected.clone() {
            self.ensure_place_weather(&place, force);
        } else {
            self.ensure_auto_weather(force);
        }
    }

    pub(super) fn desired_auto_source(&self) -> Option<String> {
        let default_location = self.settings.evaluation.default_location.trim();
        (!default_location.is_empty()).then(|| default_location.to_lowercase())
    }

    pub(super) fn ensure_auto_weather(&mut self, force: bool) {
        if !self.settings.evaluation.enable_weather {
            return;
        }
        let key = weather::AUTO_INFLIGHT_KEY.to_owned();
        if self.weather.inflight.contains(&key) && !force {
            return;
        }
        let default_location = self.settings.evaluation.default_location.trim().to_owned();
        let desired_source = self.desired_auto_source();
        let fresh = self.weather.cache.auto_source == desired_source
            && self
                .weather
                .cache
                .auto_snapshot()
                .is_some_and(|snapshot| !snapshot.is_stale(self.now));
        if !force && fresh {
            return;
        }
        let Some(service) = self.weather.service.clone() else {
            return;
        };
        let now = self.now;
        let place_hint = if desired_source.is_none() && self.weather.cache.auto_source.is_none() {
            self.weather.cache.auto_location.clone().filter(|_| {
                now.saturating_sub(self.weather.cache.auto_location_at) < weather::GEO_TTL_SECS
            })
        } else {
            None
        };
        self.weather.inflight.insert(key);
        service.local(place_hint, default_location);
    }

    pub(super) fn ensure_place_weather(&mut self, place: &weather::WeatherPlace, force: bool) {
        if !self.settings.evaluation.enable_weather {
            return;
        }
        let key = weather::place_inflight_key(place);
        if self.weather.inflight.contains(&key) {
            return;
        }
        if !force
            && self
                .weather
                .cache
                .snapshot_at(place)
                .is_some_and(|snapshot| !snapshot.is_stale(self.now))
        {
            return;
        }
        let Some(service) = self.weather.service.clone() else {
            return;
        };
        self.weather.inflight.insert(key);
        service.place(place.clone());
    }

    pub(super) fn ensure_city_weather(&mut self, city: &str, force: bool) {
        if !self.settings.evaluation.enable_weather {
            return;
        }
        let city = city.trim();
        if city.is_empty() {
            self.ensure_local_weather(force);
            return;
        }
        let key = weather::city_inflight_key(city);
        if self.weather.inflight.contains(&key) {
            return;
        }
        if !force
            && self
                .weather
                .cache
                .snapshot_for_city(city)
                .is_some_and(|snapshot| !snapshot.is_stale(self.now))
        {
            return;
        }
        let Some(service) = self.weather.service.clone() else {
            return;
        };
        self.weather
            .inflight
            .retain(|key| !key.starts_with("city:"));
        self.weather.inflight.insert(key);
        service.city(city.to_owned());
    }

    pub(super) fn ensure_selected_weather(&mut self, force: bool) {
        self.ensure_local_weather(force);
    }

    pub(super) fn schedule_weather_live_eval(&mut self, city: &str, force: bool) {
        let q = self.search.query.text.clone();
        let intent = crate::eval::live::LiveIntent::Weather {
            city: city.to_owned(),
        };
        if !force && self.eval.live_intent.as_ref() == Some(&intent) && self.eval.live.is_some() {
            if let Some(cur) = &mut self.eval.live {
                cur.raw_input = q;
            }
            self.invalidate_snapshot();
            return;
        }
        let cached = if city.is_empty() {
            self.displayed_weather_snapshot()
        } else {
            self.weather.cache.snapshot_for_city(city).cloned()
        };
        if let Some(snapshot) = cached {
            let result = self.weather_result(&snapshot, &q);
            self.eval.live_intent = Some(intent);
            self.eval.live = Some(result);
            self.weather.error = None;
            self.invalidate_snapshot();
            if city.is_empty() {
                self.ensure_local_weather(force);
            } else {
                self.ensure_place_weather(&snapshot.place, force);
            }
            return;
        }
        let generation = self.eval.live_generation.wrapping_add(1);
        self.eval.live_generation = generation;
        self.eval.live_intent = Some(intent.clone());
        self.eval.live = Some(crate::eval::live::loading_placeholder(&q, &intent));
        self.invalidate_snapshot();
        if city.is_empty() {
            self.ensure_local_weather(force);
        } else {
            self.ensure_city_weather(city, force);
        }
    }

    /// Recompute the compact live weather card from the in-memory snapshot cache.
    pub(super) fn refresh_live_eval_from_weather(&mut self) {
        if self.search.scope != Scope::All || !self.settings.evaluation.enable_weather {
            return;
        }
        let q = self.search.query.text.clone();
        let intent = if q.trim().is_empty() {
            Some(crate::eval::live::LiveIntent::Weather {
                city: String::new(),
            })
        } else {
            crate::eval::live::detect_intent(&q, &self.settings.evaluation)
        };
        let Some(crate::eval::live::LiveIntent::Weather { city }) = intent else {
            return;
        };
        let snapshot = if city.is_empty() {
            self.displayed_weather_snapshot()
        } else {
            self.weather.cache.snapshot_for_city(&city).cloned()
        };
        let Some(snapshot) = snapshot else {
            return;
        };
        let raw = if q.trim().is_empty() {
            "weather"
        } else {
            q.as_str()
        };
        let result = self.weather_result(&snapshot, raw);
        self.eval.live_intent = Some(crate::eval::live::LiveIntent::Weather { city });
        self.eval.live = Some(result);
    }

    pub(super) fn persist_weather_cache(&self) {
        if let Some(path) = self.paths.weather_cache.as_deref() {
            let _ = weather::save_cache(path, &self.weather.cache);
        }
    }

    /// Update the rolling hero temperature bookkeeping after a place, unit, or data change.
    pub(super) fn sync_weather_hero(&mut self) {
        if self.overlays.subview != Some(SubView::Weather) {
            return;
        }
        let Some(snapshot) = self.displayed_weather_snapshot() else {
            return;
        };
        let current =
            weather::display_temp_rounded(snapshot.current.temp_c, self.weather_display_imperial());
        match self.weather.hero_seen {
            None => self.weather.hero_seen = Some(current),
            Some(seen) if seen != current => {
                self.weather.hero_prev = Some(seen);
                self.weather.hero_seen = Some(current);
                self.weather.hero_token = self.weather.hero_token.wrapping_add(1);
            }
            Some(_) => {}
        }
    }

    pub fn finish_weather_refresh(&mut self, outcome: weather::WeatherRefreshOutcome, tx: &mut Tx) {
        if outcome.is_auto && outcome.auto_source != self.desired_auto_source() {
            return;
        }
        self.weather.inflight.remove(&outcome.inflight_key);
        if !self.settings.evaluation.enable_weather {
            self.invalidate_snapshot();
            return;
        }
        if outcome.inflight_key.starts_with("city:")
            && self.active_compact_city_key().as_deref() != Some(outcome.inflight_key.as_str())
        {
            return;
        }
        let now = self.now.max(outcome.snapshot.fetched_at);
        if outcome.is_auto {
            self.weather.cache.auto_location = Some(outcome.place.clone());
            self.weather.cache.auto_location_at = now;
            self.weather.cache.auto_source = outcome.auto_source.clone();
        }
        self.weather.cache.upsert(outcome.snapshot);
        self.persist_weather_cache();
        if self.selected_weather_snapshot().is_some() {
            self.weather.retained_snapshot = None;
        }
        self.weather.stationary = true;
        if self.weather.error.is_some() {
            let clears_selected_error = if outcome.is_auto {
                self.weather.selected.is_none()
            } else {
                self.weather
                    .selected
                    .as_ref()
                    .is_some_and(|selected| selected.key() == outcome.place.key())
            };
            if clears_selected_error {
                self.weather.error = None;
            }
        }
        self.refresh_live_eval_from_weather();
        self.sync_weather_hero();
        self.invalidate_snapshot();
        if self.visible {
            self.animate_if_enabled(tx);
            self.recompute(false);
        }
    }

    pub fn finish_weather_error(&mut self, inflight_key: String, err: String, tx: &mut Tx) {
        if inflight_key.is_empty() {
            self.weather.inflight.clear();
        } else {
            self.weather.inflight.remove(&inflight_key);
        }
        if !self.settings.evaluation.enable_weather {
            return;
        }
        if inflight_key.starts_with("city:")
            && self.active_compact_city_key().as_deref() != Some(inflight_key.as_str())
        {
            return;
        }
        let selected_key = self.weather_inflight_key_selected();
        if inflight_key.is_empty() || inflight_key == selected_key {
            self.weather.error = Some(err.clone());
        }
        let current_weather_intent =
            crate::eval::live::detect_intent(&self.search.query.text, &self.settings.evaluation)
                .or_else(|| {
                    (self.search.query.text.trim().is_empty()
                        && matches!(
                            self.eval.live_intent,
                            Some(crate::eval::live::LiveIntent::Weather { .. })
                        ))
                    .then_some(crate::eval::live::LiveIntent::Weather {
                        city: String::new(),
                    })
                });
        let current_weather_query = matches!(
            current_weather_intent,
            Some(crate::eval::live::LiveIntent::Weather { .. })
        );
        let has_snapshot = match current_weather_intent {
            Some(crate::eval::live::LiveIntent::Weather { city }) if !city.is_empty() => {
                self.weather.cache.snapshot_for_city(&city).is_some()
            }
            Some(crate::eval::live::LiveIntent::Weather { .. }) => {
                self.displayed_weather_snapshot().is_some()
            }
            _ => false,
        };
        if current_weather_query
            && !has_snapshot
            && matches!(
                self.eval.live_intent,
                Some(crate::eval::live::LiveIntent::Weather { .. })
            )
        {
            self.eval.live = None;
            self.eval.live_intent = None;
        }
        if current_weather_query && self.overlays.subview != Some(SubView::Weather) {
            self.overlays.notice = Some(Notice::error(err));
        }
        self.weather.stationary = true;
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
        let _ = tx;
    }

    pub fn finish_weather_search(
        &mut self,
        generation: u64,
        query: String,
        result: Result<Vec<weather::WeatherPlace>, String>,
        tx: &mut Tx,
    ) {
        if generation != self.weather.search_generation
            || self.overlays.subview != Some(SubView::Weather)
        {
            return;
        }
        self.weather.search_pending = false;
        match result {
            Ok(places) => {
                self.weather
                    .search_cache
                    .insert(query.trim().to_ascii_lowercase(), places.clone());
                self.weather.search_results = places;
                self.weather.search_selected = 0;
                self.weather.search_error = None;
            }
            Err(err) => {
                self.weather.search_results.clear();
                self.weather.search_error = Some(err);
            }
        }
        self.invalidate_snapshot();
        if self.visible {
            self.animate_if_enabled(tx);
            self.recompute(false);
        }
    }

    pub fn on_weather_city_query_changed(&mut self, tx: &mut Tx) {
        let query = self.weather.city_query.text.trim().to_owned();
        let generation = self.weather.search_generation.wrapping_add(1);
        self.weather.search_generation = generation;
        self.weather.search_selected = 0;
        self.weather.search_error = None;
        if query.is_empty() {
            self.weather.search_results.clear();
            self.weather.search_pending = false;
            self.invalidate_snapshot();
            if self.visible {
                self.animate_if_enabled(tx);
                self.recompute(false);
            }
            return;
        }
        let key = query.to_ascii_lowercase();
        if let Some(cached) = self.weather.search_cache.get(&key).cloned() {
            self.weather.search_results = cached;
            self.weather.search_pending = false;
            self.invalidate_snapshot();
            if self.visible {
                self.recompute(false);
            }
            return;
        }
        // Show matching recent places immediately while the network search runs.
        let mut local: Vec<weather::WeatherPlace> = Vec::new();
        if key.chars().count() >= 2 {
            for snapshot in &self.weather.cache.snapshots {
                if snapshot.place.name.to_ascii_lowercase().contains(&key)
                    && !local.iter().any(|p| p.key() == snapshot.place.key())
                {
                    local.push(snapshot.place.clone());
                }
            }
        }
        local.truncate(6);
        self.weather.search_results = local;
        self.weather.search_pending = query.chars().count() >= 2;
        if let Some(service) = &self.weather.service
            && self.weather.search_pending
        {
            service.search(generation, query);
        }
        self.invalidate_snapshot();
        if self.visible {
            self.animate_if_enabled(tx);
            self.recompute(false);
        }
    }

    pub fn move_weather_search(&mut self, delta: isize, tx: &mut Tx) {
        let len = self.weather.search_results.len();
        if len == 0 {
            return;
        }
        self.weather.search_selected =
            (self.weather.search_selected as isize + delta).clamp(0, len as isize - 1) as usize;
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
        let _ = tx;
    }

    pub fn clear_weather_city_search(&mut self, tx: &mut Tx) {
        self.weather.city_query = TextEdit::new("");
        self.weather.search_generation = self.weather.search_generation.wrapping_add(1);
        self.weather.search_results.clear();
        self.weather.search_selected = 0;
        self.weather.search_pending = false;
        self.weather.search_error = None;
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
        tx.focus("query", false);
    }

    pub fn select_weather_place(&mut self, place: weather::WeatherPlace, tx: &mut Tx) {
        let retained = self.displayed_weather_snapshot();
        self.weather.selected = Some(place.clone());
        self.weather.cache.selected_location = Some(place.clone());
        self.persist_weather_cache();
        self.weather.error = None;
        self.weather.city_query = TextEdit::new("");
        self.weather.search_results.clear();
        self.weather.search_selected = 0;
        self.weather.search_pending = false;
        self.weather.search_error = None;
        self.weather.search_generation = self.weather.search_generation.wrapping_add(1);
        self.weather.retained_snapshot = if self.selected_weather_snapshot().is_some() {
            None
        } else {
            retained
        };
        self.weather.stationary = true;
        self.ensure_place_weather(&place, false);
        self.refresh_live_eval_from_weather();
        self.sync_weather_hero();
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
        tx.focus("query", false);
    }

    pub fn select_weather_search_result(&mut self, tx: &mut Tx) {
        let Some(place) = self
            .weather
            .search_results
            .get(
                self.weather
                    .search_selected
                    .min(self.weather.search_results.len().saturating_sub(1)),
            )
            .cloned()
        else {
            return;
        };
        self.select_weather_place(place, tx);
    }

    pub fn toggle_weather_pin(&mut self, tx: &mut Tx) {
        let Some(place) = self
            .displayed_weather_snapshot()
            .map(|snapshot| snapshot.place)
        else {
            return;
        };
        match self.weather.cache.toggle_pin(place) {
            weather::PinToggle::Full => {
                self.overlays.notice = Some(Notice::info(format!(
                    "Up to {} pinned locations",
                    weather::MAX_PINNED_LOCATIONS
                )));
            }
            weather::PinToggle::Pinned | weather::PinToggle::Unpinned => {
                self.overlays.notice = None;
                self.persist_weather_cache();
            }
        }
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
        tx.focus("query", false);
    }

    pub fn select_weather_pin(&mut self, index: usize, tx: &mut Tx) -> bool {
        let Some(place) = self.weather.cache.pinned_locations.get(index).cloned() else {
            return false;
        };
        self.select_weather_place(place, tx);
        true
    }

    pub fn set_weather_unit(&mut self, unit: weather::WeatherUnit, tx: &mut Tx) {
        if self.settings.evaluation.weather_unit == unit {
            return;
        }
        let previous = self.settings.evaluation.weather_unit;
        self.settings.evaluation.weather_unit = unit;
        if let Some(err) = self.persist_settings() {
            self.settings.evaluation.weather_unit = previous;
            self.overlays.notice =
                Some(Notice::error(format!("Could not save Weather unit: {err}")));
        } else {
            self.weather.stationary = true;
            self.refresh_live_eval_from_weather();
            self.sync_weather_hero();
        }
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
        tx.focus("query", false);
    }

    pub fn open_weather_view(&mut self, tx: &mut Tx) {
        if !self.settings.evaluation.enable_weather
            || self.overlays.subview.is_some()
            || self.overlays.modal.is_open()
        {
            return;
        }
        let query = self.search.query.text.clone();
        let city = match crate::eval::live::detect_intent(&query, &self.settings.evaluation) {
            Some(crate::eval::live::LiveIntent::Weather { city }) => Some(city),
            _ if query.trim().is_empty() && self.selected_weather_card() => Some(String::new()),
            _ => None,
        };
        let Some(city) = city else {
            return;
        };
        if !city.is_empty() {
            let Some(place) = self
                .weather
                .cache
                .snapshot_for_city(&city)
                .map(|snapshot| snapshot.place.clone())
            else {
                return;
            };
            self.weather.selected = Some(place.clone());
            self.weather.cache.selected_location = Some(place);
            self.persist_weather_cache();
        }
        self.weather.return_query = query;
        self.weather.city_query = TextEdit::new("");
        self.weather.search_results.clear();
        self.weather.search_selected = 0;
        self.weather.search_pending = false;
        self.weather.search_error = None;
        self.weather.search_generation = self.weather.search_generation.wrapping_add(1);
        self.weather.error = None;
        self.weather.hero_prev = None;
        self.weather.hero_seen = self.displayed_weather_snapshot().map(|snapshot| {
            weather::display_temp_rounded(snapshot.current.temp_c, self.weather_display_imperial())
        });
        self.weather.stationary = false;
        self.open_subview(SubView::Weather, tx);
        self.ensure_selected_weather(false);
        self.invalidate_snapshot();
    }

    pub fn close_weather_view(&mut self, tx: &mut Tx) {
        if self.overlays.subview != Some(SubView::Weather) {
            return;
        }
        self.overlays.subview = None;
        self.weather.stationary = false;
        self.search.query = TextEdit::new(self.weather.return_query.clone());
        self.search.query.focused = true;
        let len = self.search.query.text.len();
        self.search.query.anchor = len;
        self.search.query.focus = len;
        self.weather.return_query.clear();
        self.weather.city_query = TextEdit::new("");
        self.weather.search_results.clear();
        self.weather.search_selected = 0;
        self.weather.search_pending = false;
        self.weather.search_error = None;
        self.weather.search_generation = self.weather.search_generation.wrapping_add(1);
        self.weather.error = None;
        self.weather.hero_prev = None;
        self.weather.hero_seen = None;
        self.scroll.list.reset();
        self.scroll.preview.reset();
        self.reset_panel_state();
        self.invalidate_snapshot();
        self.maybe_schedule_live_eval();
        self.recompute(true);
        tx.focus("query", false);
    }

    pub fn weather_search_active(&self) -> bool {
        self.overlays.subview == Some(SubView::Weather)
            && !self.weather.city_query.text.trim().is_empty()
    }

    pub(crate) fn selected_weather_card(&self) -> bool {
        self.selected_row()
            .and_then(|row| row.eval.as_ref())
            .is_some_and(|eval| {
                eval.module == crate::eval::EvalModule::Weather && !eval.is_loading()
            })
    }

    pub(super) fn weather_space_opens_view(&self) -> bool {
        if !self.selected_weather_card() {
            return false;
        }
        let trimmed = self.search.query.text.trim();
        if trimmed.is_empty() {
            return true;
        }
        // Keep exact `weather`/`forecast` editable so `weather london` still types a separator.
        // Space opens the view while typing an incomplete weather prefix (`w`..`weathe`).
        let lower = trimmed.to_ascii_lowercase();
        if !"weather".starts_with(&lower) || lower.len() >= "weather".len() {
            return false;
        }
        matches!(
            crate::eval::live::detect_intent(&self.search.query.text, &self.settings.evaluation),
            Some(crate::eval::live::LiveIntent::Weather { city }) if city.is_empty()
        )
    }
}
