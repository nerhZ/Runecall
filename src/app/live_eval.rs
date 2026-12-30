use super::AppState;
use crate::model::Notice;
use crate::model::Scope;
use rune::Tx;

impl AppState {
    pub(super) fn schedule_live_eval(&mut self, force: bool) {
        let q = self.search.query.text.clone();
        if self.search.scope != Scope::All {
            self.eval.live_intent_active = false;
            let generation = self.eval.live_generation.wrapping_add(1);
            self.eval.live_generation = generation;
            if self.eval.live.is_some() || self.eval.live_intent.is_some() {
                self.invalidate_snapshot_volatile();
            }
            self.eval.live = None;
            self.eval.live_intent = None;
            if let Some(svc) = &self.eval.live_service {
                svc.cancel(generation);
            }
            return;
        }
        if q.trim().is_empty() {
            self.eval.live_intent_active = false;
            let generation = self.eval.live_generation.wrapping_add(1);
            self.eval.live_generation = generation;
            if let Some(svc) = &self.eval.live_service {
                svc.cancel(generation);
            }
            let cached = if self.settings.evaluation.enable_weather {
                self.displayed_weather_snapshot()
            } else {
                None
            };
            if let Some(snapshot) = cached {
                let result = self.weather_result(&snapshot, "weather");
                self.eval.live_intent = Some(crate::eval::live::LiveIntent::Weather {
                    city: String::new(),
                });
                self.eval.live = Some(result);
            } else {
                self.eval.live = None;
                self.eval.live_intent = None;
            }
            if self.settings.evaluation.enable_weather {
                self.ensure_local_weather(force);
            }
            self.invalidate_snapshot_volatile();
            return;
        }
        let intent = crate::eval::live::detect_intent(&q, &self.settings.evaluation);
        self.eval.live_intent_active = intent.is_some();
        if let Some(crate::eval::live::LiveIntent::Weather { city }) = &intent {
            let city = city.clone();
            self.schedule_weather_live_eval(&city, force);
            return;
        }
        if let Some(intent) = intent {
            // If typing more letters of the same intent (e.g. `wea` -> `weat` -> `weather`), keep
            // the existing loaded/loading card intact with zero flicker and no extra HTTP fetch.
            // Do not advance the generation here: an in-flight request for the same intent stays
            // valid, while forced refreshes and reopen flows advance it below.
            if !force && self.eval.live_intent.as_ref() == Some(&intent) && self.eval.live.is_some()
            {
                if let Some(cur) = &mut self.eval.live {
                    cur.raw_input = q;
                }
                self.invalidate_snapshot_volatile();
                return;
            }
            let generation = self.eval.live_generation.wrapping_add(1);
            self.eval.live_generation = generation;
            self.eval.live_intent = Some(intent.clone());
            self.eval.live = Some(crate::eval::live::loading_placeholder(&q, &intent));
            self.invalidate_snapshot_volatile();
            if let Some(svc) = &self.eval.live_service {
                svc.request(crate::eval::live::LiveRequest {
                    generation,
                    query: q,
                    intent,
                    default_location: self.settings.evaluation.default_location.clone(),
                    locale: self.eval.locale.clone(),
                    force,
                });
            }
        } else {
            let generation = self.eval.live_generation.wrapping_add(1);
            self.eval.live_generation = generation;
            if self.eval.live.is_some() || self.eval.live_intent.is_some() {
                self.eval.live = None;
                self.eval.live_intent = None;
                self.invalidate_snapshot_volatile();
            }
            if let Some(svc) = &self.eval.live_service {
                svc.cancel(generation);
            }
        }
    }

    pub fn refresh_public_ip(&mut self, tx: &mut Tx) {
        let query = self.search.query.text.clone();
        let is_public_ip = crate::eval::live::detect_intent(&query, &self.settings.evaluation)
            .is_some_and(|intent| matches!(intent, crate::eval::live::LiveIntent::PublicIp));
        if self.search.scope != Scope::All || !is_public_ip {
            return;
        }
        self.schedule_live_eval(true);
        if self.visible {
            self.recompute(false);
        }
        tx.focus("query", false);
    }

    pub fn finish_live_eval(
        &mut self,
        generation: u64,
        _query: String,
        result: Result<crate::eval::EvaluationResult, String>,
        tx: &mut Tx,
    ) {
        if generation != self.eval.live_generation {
            return;
        }
        if !self.visible || self.search.scope != Scope::All {
            return;
        }
        self.animate_if_enabled(tx);
        match result {
            Ok(mut eval_res) => {
                eval_res.raw_input = self.search.query.text.clone();
                self.eval.live = Some(eval_res);
            }
            Err(err) => {
                self.eval.live = None;
                self.eval.live_intent = None;
                self.overlays.notice = Some(Notice::error(err));
            }
        }
        self.invalidate_snapshot_volatile();
        if self.visible {
            self.recompute(false);
        }
    }

    pub fn toggle_eval_flag(&mut self, which: &str) {
        let before = self.settings.evaluation.clone();
        let eval = &mut self.settings.evaluation;
        match which {
            "highlight" => eval.syntax_highlighting = !eval.syntax_highlighting,
            "color" => eval.enable_color_conversion = !eval.enable_color_conversion,
            "weather" => eval.enable_weather = !eval.enable_weather,
            "travel" => eval.enable_travel_time = !eval.enable_travel_time,
            "public_ip" => eval.enable_public_ip = !eval.enable_public_ip,
            "sun" => eval.enable_sun = !eval.enable_sun,
            "air_quality" => eval.enable_air_quality = !eval.enable_air_quality,
            "holidays" => eval.enable_holidays = !eval.enable_holidays,
            "dns" => eval.enable_dns = !eval.enable_dns,
            "ctrl_enter" => {
                eval.ctrl_enter_action = match eval.ctrl_enter_action {
                    crate::eval::EvalCtrlEnter::Paste => crate::eval::EvalCtrlEnter::PutInSearchBar,
                    crate::eval::EvalCtrlEnter::PutInSearchBar => crate::eval::EvalCtrlEnter::Paste,
                };
            }
            _ => return,
        }
        if let Some(err) = self.persist_settings() {
            self.settings.evaluation = before;
            self.settings_ui.notice = Some(Notice::error(format!(
                "Could not save evaluation settings: {err}"
            )));
        }
        // Reconcile any loaded or in-flight live card immediately: disabling a source clears it
        // and cancels its generation; enabling one starts a fresh lookup for the current query.
        self.maybe_schedule_live_eval();
        self.invalidate_snapshot_volatile();
        self.recompute(false);
    }

    pub fn apply_eval_settings(&mut self) {
        let rem_str = self.eval.rem_base_draft.text.trim();
        let Some(rem_px) = rem_str
            .parse::<f64>()
            .ok()
            .filter(|px| px.is_finite() && (4.0..=128.0).contains(px))
        else {
            self.settings_ui.notice = Some(Notice::error(
                "CSS rem base must be a number between 4 and 128 px",
            ));
            return;
        };
        let before_eval = self.settings.evaluation.clone();
        let before_locale = self.eval.locale.clone();
        self.settings.evaluation.rem_base_px = rem_px;
        self.settings.evaluation.default_currency =
            self.eval.currency_draft.text.trim().to_ascii_uppercase();
        self.settings.evaluation.locale = self.eval.locale_draft.text.trim().to_owned();
        self.settings.evaluation.default_time_zone = self.eval.tz_draft.text.trim().to_owned();
        self.settings.evaluation.default_location = self.eval.location_draft.text.trim().to_owned();
        let live_inputs_changed = before_eval.default_location
            != self.settings.evaluation.default_location
            || before_eval.locale != self.settings.evaluation.locale;
        self.eval.locale = crate::eval::LocaleFormat::resolve(
            &self.settings.evaluation.locale,
            &self.settings.evaluation.default_currency,
        );
        if let Some(err) = self.persist_settings() {
            self.settings.evaluation = before_eval;
            self.eval.locale = before_locale;
            self.settings_ui.notice = Some(Notice::error(format!(
                "Could not save evaluation settings: {err}"
            )));
            return;
        }
        if live_inputs_changed {
            // Force a fresh lookup so cards that depend on default_location or locale update.
            self.schedule_live_eval(true);
        } else {
            self.maybe_schedule_live_eval();
        }
        self.invalidate_snapshot_volatile();
        self.recompute(false);
        self.settings_ui.notice = Some(Notice::success("Saved evaluation settings"));
    }
    pub(super) fn cancel_inflight_live_eval(&mut self) {
        self.eval.live_generation = self.eval.live_generation.wrapping_add(1);
        if let Some(service) = &self.eval.live_service {
            service.cancel(self.eval.live_generation);
        }
        if self.eval.live.is_some() || self.eval.live_intent.is_some() {
            self.invalidate_snapshot_volatile();
        }
        self.eval.live_intent_active =
            crate::eval::live::detect_intent(&self.search.query.text, &self.settings.evaluation)
                .is_some();
        self.eval.live = None;
        self.eval.live_intent = None;
    }
}
