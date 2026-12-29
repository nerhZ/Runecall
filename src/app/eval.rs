use super::*;

impl AppState {
    pub fn toggle_settings(&mut self, tx: &mut Tx) {
        self.open_settings_window(None, tx);
    }

    pub fn open_guide(&mut self, tx: &mut Tx) {
        self.open_settings_tab(SettingsTab::Guide, tx);
    }

    pub fn open_hotkeys(&mut self, tx: &mut Tx) {
        self.open_settings_tab(SettingsTab::Hotkeys, tx);
    }

    pub fn open_plugins(&mut self, tx: &mut Tx) {
        self.open_settings_tab(SettingsTab::Plugins, tx);
    }

    pub fn open_installed_plugins(&mut self, tx: &mut Tx) {
        self.set_plugin_settings_subtab(crate::model::PluginSettingsSubTab::Installed, tx);
        self.open_settings_tab(SettingsTab::Plugins, tx);
    }

    pub fn open_appearance(&mut self, tx: &mut Tx) {
        self.open_settings_tab(SettingsTab::Appearance, tx);
    }

    /// Fill a root filter or converter example into the search box (routes view keywords).
    pub fn apply_query_prefix(&mut self, text: &str, tx: &mut Tx) {
        let from_settings = self.in_settings_window(tx);
        if from_settings {
            self.close_settings_window(tx);
            if !self.visible {
                self.show(tx);
            }
        }
        self.animate_if_enabled(tx);
        self.search.tab_switch_anim = false;
        self.abort_script_view();
        self.overlays.subview = None;
        self.overlays.panel_open = false;
        self.overlays.modal = Modal::None;
        if let Some((scope, rest)) =
            crate::model::route_view_prefix(text, &self.local.view_keywords)
        {
            let rest = rest.to_owned();
            self.enter_view(scope, &rest, tx);
            return;
        }
        if let Some((plugin_id, command_id, title, query)) = self.plugin_command_for_prefix(text) {
            self.open_plugin_command_with_query(plugin_id, command_id, title, query, tx);
            return;
        }
        self.search.scope = Scope::All;
        self.search.query = TextEdit::new(text);
        self.search.query.focused = true;
        self.search.selected = 0;
        self.overlays.notice = None;
        self.files.browser.multi_selected.clear();
        self.files.browser.back.clear();
        self.files.browser.forward.clear();
        self.reset_list_scroll();
        self.reset_preview_scroll();
        self.maybe_schedule_live_eval();
        self.recompute(true);
        tx.scroll_to_instant("results-scroll", 0.0, 0.0);
        tx.focus("query", false);
    }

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
