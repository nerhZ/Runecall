use super::*;

impl AppState {
    /// Refresh state that `hide()` cleared when an in-session flow (capture cancel/error, launch
    /// error, etc.) reopens the overlay without going through `prepare_for_open`.
    pub(super) fn restore_windows_after_reopen(&mut self) {
        self.catalog.windows = self.host.list_windows();
        self.refresh_runtime_counts();
        self.invalidate_snapshot();
        self.sync_timer_worker();
        self.maybe_schedule_live_eval();
        self.recompute(false);
    }

    pub(super) fn reopen_with_notice(&mut self, notice: Notice, tx: &mut Tx) {
        let was_visible = self.visible;
        self.visible = true;
        self.entered = true;
        self.visible_signal.store(true, Ordering::Release);
        if !was_visible {
            self.activate_aero_backdrop(tx);
        }
        self.overlays.notice = Some(notice);
        self.host.set_visible(true, tx);
        self.restore_windows_after_reopen();
        self.refresh_panel_actions();
    }

    pub(super) fn reopen_with_error(&mut self, message: String, tx: &mut Tx) {
        self.reopen_with_notice(Notice::error(message), tx);
    }

    pub(super) fn record_usage(&mut self, id: &str) {
        self.refresh_clock();
        self.usage.record(id, self.now);
        self.usage.prune(self.now);
        self.persist_usage();
        self.invalidate_snapshot();
    }

    pub(super) fn persist_usage(&self) {
        if !self.usage_writable {
            return;
        }
        let Some(path) = &self.paths.usage else {
            return;
        };
        if let Err(err) = self.usage.save_file(path, self.now) {
            eprintln!("runecall: usage: {err}");
        }
    }

    pub(super) fn persist_local(&self) {
        if let Err(err) = self.persist_local_checked() {
            eprintln!("runecall: local state: {err}");
        }
    }

    pub(super) fn persist_local_checked(&self) -> Result<(), String> {
        if !self.local_writable {
            return Ok(());
        }
        let Some(path) = &self.paths.state else {
            return Err("Local state path is unavailable".to_owned());
        };
        crate::prefs::save_file(path, &self.local)
    }

    pub fn quit_application(&mut self) {
        self.flush_settings_window_placement();
        self.settings_ui.suppress_launcher_return = true;
        self.host.quit();
    }

    // ---- Sub-views ---------------------------------------------------------------------------
}
