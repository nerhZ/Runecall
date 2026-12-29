use super::*;

impl AppState {
    pub fn remove_alias(&mut self, id: &str) {
        if self.local.aliases.remove(id).is_some() {
            self.persist_local();
            self.invalidate_snapshot();
            self.refresh_applications_visible();
            self.recompute(false);
            self.settings_ui.notice = Some(Notice::info("Removed alias"));
        }
    }

    pub fn managed_aliases(&self) -> ManagedAliasList {
        if let Some(cached) = self
            .catalog
            .managed_lists_cache
            .read()
            .unwrap_or_else(|err| err.into_inner())
            .aliases
            .as_ref()
        {
            return Arc::clone(cached);
        }
        let mut labels: HashMap<&str, &str> = HashMap::new();
        for app in &self.catalog.data.apps {
            labels.insert(app.id.as_str(), app.name.as_str());
        }
        for command in &self.catalog.data.commands {
            labels.insert(command.id.as_str(), command.name.as_str());
        }
        for snippet in &self.catalog.data.snippets {
            labels.insert(snippet.id.as_str(), snippet.name.as_str());
        }
        let aliases = Arc::new(
            self.local
                .aliases
                .iter()
                .map(|(id, alias)| {
                    let label = labels
                        .get(id.as_str())
                        .map(|label| (*label).to_owned())
                        .unwrap_or_else(|| id.clone());
                    (id.clone(), alias.clone(), label)
                })
                .collect::<Vec<_>>(),
        );
        let mut cache = self
            .catalog
            .managed_lists_cache
            .write()
            .unwrap_or_else(|err| err.into_inner());
        if let Some(existing) = &cache.aliases {
            Arc::clone(existing)
        } else {
            cache.aliases = Some(Arc::clone(&aliases));
            aliases
        }
    }

    pub fn tray_open_settings(&mut self, tx: &mut Tx) {
        self.open_settings_window(Some(SettingsTab::General), tx);
    }

    pub fn open_subview(&mut self, view: SubView, tx: &mut Tx) {
        let previous = self.overlays.subview;
        if self.overlays.subview == Some(SubView::ScriptOutput) && view != SubView::ScriptOutput {
            self.abort_script_view();
        }
        self.reset_panel_state();
        self.overlays.subview = Some(view);
        self.overlays.notice = None;
        self.scroll.settings.reset();
        self.scroll.eval_history.reset();
        self.scroll.palette.reset();
        self.overlays.palette_selected = 0;
        if view == SubView::ScreenOcr || previous == Some(SubView::ScreenOcr) {
            self.scroll.screen_ocr.reset();
        }
        self.rebuild_entries();
        self.refresh_panel_actions();
        match view {
            SubView::HiddenPinned => {
                let key = self.hidden_pinned_initial_focus_key();
                tx.focus_when_shown(key, true);
            }
            SubView::EvalHistory => {
                let key = self.eval_history_initial_focus_key();
                tx.focus_when_shown(key, true);
            }
            SubView::ScriptOutput => {
                if let Some(key) = self.script_output_initial_focus_key() {
                    tx.focus_when_shown(key, true);
                } else {
                    tx.focus("query", false);
                }
            }
            // These keep the query focused so their existing Enter shortcuts stay unchanged.
            SubView::ScreenOcr | SubView::ColorPalette | SubView::Weather | SubView::Plugin => {
                tx.focus("query", false)
            }
        }
    }

    pub fn close_subview(&mut self, tx: &mut Tx) {
        if self.overlays.subview == Some(SubView::Weather) {
            self.close_weather_view(tx);
            return;
        }
        if self.overlays.subview == Some(SubView::Plugin) {
            self.plugins.view = None;
        }
        if self.overlays.subview == Some(SubView::ScriptOutput) {
            self.abort_script_view();
        }
        if self.overlays.subview.take().is_some() {
            self.scroll.list.reset();
            self.scroll.preview.reset();
            self.scroll.settings.reset();
            self.scroll.eval_history.reset();
            self.scroll.palette.reset();
            self.overlays.palette_selected = 0;
            self.scroll.script.reset();
            self.scroll.screen_ocr.reset();
            self.rebuild_entries();
            self.refresh_panel_actions();
            if self.search.snapshot_dirty {
                // Background ticks (for example a timer completing while a subview was open)
                // can invalidate the snapshot without recomputing while the subview is shown.
                // Entries/panel state are refreshed above so async recompute does not show a
                // stale headerless frame while the worker runs.
                self.recompute(false);
            }
            tx.focus("query", false);
        }
    }

    pub(super) fn subview_submit(&mut self, tx: &mut Tx) {
        if self.overlays.subview == Some(SubView::Weather) {
            if self.weather_search_active() {
                self.select_weather_search_result(tx);
            } else {
                tx.focus("query", false);
            }
            return;
        }
        if self.overlays.subview == Some(SubView::ColorPalette) {
            self.copy_palette_color(self.overlays.palette_selected, tx);
            return;
        }
        if self.overlays.subview == Some(SubView::ScreenOcr)
            && matches!(
                self.overlays.screen_ocr,
                Some(crate::screen_ocr::ScreenOcrOutcome::Text(_))
            )
        {
            self.copy_screen_ocr_text_and_close(tx);
            return;
        }
        // Settings rows are pointer-activated; Enter on the empty query simply keeps the view.
        tx.focus("query", false);
    }

    // ---- Timers, stopwatch, Pomodoro --------------------------------------------------------
}
