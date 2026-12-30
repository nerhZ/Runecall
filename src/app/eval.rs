use super::AppState;
use crate::model::Action;
use crate::model::Notice;
use crate::model::ResultRow;
use rune::Tx;

impl AppState {
    pub fn set_currency_rates(&mut self, rates: crate::eval::CurrencyRates, notify: bool) {
        self.eval.currency = rates;
        if notify {
            self.set_context_notice(Notice::success(if self.eval.currency.crypto_live {
                "Updated fiat & crypto rates"
            } else {
                "Updated fiat currency rates"
            }));
        }
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
    }

    pub fn force_refresh_currencies(&mut self, tx: &mut Tx) {
        if let Some(dir) = self.paths.clipboard.as_deref().and_then(|p| p.parent()) {
            let cache = dir.join("currency.json");
            self.host.refresh_currency(cache, self.now, true);
            self.set_notice_for_tx(
                Some(Notice::info("Refreshing currency & crypto rates…")),
                tx,
            );
        } else {
            self.set_notice_for_tx(Some(Notice::info("Currency cache path unavailable")), tx);
        }
    }

    pub fn record_eval_row(&mut self, row: &ResultRow) {
        if let Some(eval) = &row.eval {
            if !eval.is_loading() {
                self.eval.history.record(eval, self.now);
                self.persist_eval_history();
                self.invalidate_snapshot();
            }
        } else if let Action::CopyCalculator { expression, value } = &row.action {
            self.eval.history.record_raw(
                crate::eval::EvalModule::Math,
                expression,
                expression,
                value,
                value,
                self.now,
            );
            self.persist_eval_history();
            self.invalidate_snapshot();
        }
    }

    pub fn persist_eval_history(&self) {
        if let Some(path) = &self.paths.eval_history {
            let _ = crate::eval::history::save_file(path, &self.eval.history, self.now);
        }
    }

    pub fn clear_eval_history(&mut self) {
        self.eval.history.clear();
        self.persist_eval_history();
        self.invalidate_snapshot();
        self.recompute(false);
        self.overlays.notice = Some(Notice::success("Cleared evaluation history"));
    }

    pub fn remove_eval_history(&mut self, raw_input: &str) {
        self.eval.history.remove(raw_input);
        self.persist_eval_history();
        self.invalidate_snapshot();
        self.recompute(false);
    }

    pub fn maybe_schedule_live_eval(&mut self) {
        self.schedule_live_eval(false);
    }
}
