use super::AppState;
use crate::model::Notice;
use rune::Tx;

impl AppState {
    pub fn toggle_auto_update(&mut self) {
        self.settings.auto_update = !self.settings.auto_update;
        if let Some(err) = self.persist_settings() {
            self.settings_ui.notice = Some(Notice::error(err));
        }
    }

    /// Start the launch auto-check (its HUD only appears once the delayed check begins).
    pub fn start_auto_update_check(&mut self) {
        if !self.settings.auto_update {
            return;
        }
        self.updates.manual = false;
        self.updates.installing = false;
        self.host.check_for_updates(false);
    }

    pub fn check_for_updates(&mut self, tx: &mut Tx) {
        if self.updates.installing {
            return;
        }
        // An explicit check covers both the app and verified Marketplace plugins. The plugin
        // starter attaches to an in-flight registry request rather than fetching twice.
        self.start_manual_plugin_update_check(tx);
        if self.updates.checking {
            if !self.updates.manual {
                self.updates.manual = true;
                self.updates.status = Some("Update check already running...".to_owned());
                self.host.show_hud_for(
                    "Already checking for updates",
                    "",
                    crate::hud::UPDATE_TOAST_DURATION,
                );
            }
            return;
        }
        self.updates.checking = true;
        self.updates.manual = true;
        self.updates.status = Some("Checking GitHub Releases...".to_owned());
        self.host.check_for_updates(true);
    }

    pub fn on_update_event(&mut self, event: crate::updater::UpdateCheckEvent, tx: &mut Tx) {
        use crate::updater::UpdateCheckEvent;
        match event {
            UpdateCheckEvent::Checking => {
                self.updates.checking = true;
                self.updates.installing = false;
                self.updates.status = Some("Checking GitHub Releases...".to_owned());
                self.host.show_hud_for(
                    "Checking for updates...",
                    "GitHub Releases",
                    crate::hud::UPDATE_TOAST_DURATION,
                );
            }
            UpdateCheckEvent::Installing(ver) => {
                let ver = ver.trim().trim_start_matches('v').to_owned();
                self.updates.checking = false;
                self.updates.installing = true;
                self.updates.status = Some(format!("Installing v{ver}..."));
                if let Some(path) = &self.paths.pending_update
                    && let Err(err) = crate::updater::write_pending_update(path, &ver)
                {
                    eprintln!("runecall: could not write pending update marker: {err}");
                }
                self.host.show_hud_for(
                    &format!("Installing v{ver}..."),
                    "Restarting automatically",
                    crate::hud::UPDATE_TOAST_DURATION,
                );
                let _ = tx;
            }
            UpdateCheckEvent::Launched => {
                if self.timers.data.active_count() > 0 {
                    self.persist_timers();
                }
                self.quit_application();
            }
            UpdateCheckEvent::Finished(result) => self.finish_update_check(result, tx),
        }
    }

    pub fn finish_update_check(&mut self, result: crate::updater::UpdateCheckResult, _tx: &mut Tx) {
        use crate::updater::UpdateCheckResult;
        self.updates.checking = false;
        let manual = self.updates.manual;
        let installing = self.updates.installing;
        let already_checking = matches!(&result, UpdateCheckResult::AlreadyChecking);
        // A manual click that collides with an in-flight auto check should still report that
        // check's terminal result as a manual outcome. An in-flight install keeps its own
        // Installing status/HUD and its launch-failure handling instead.
        let preserve_manual = already_checking && manual && !installing;
        match result {
            UpdateCheckResult::UpToDate(ver) => {
                self.updates.installing = false;
                let ver = ver.trim().trim_start_matches('v');
                if manual {
                    self.updates.status = Some(format!("Up to date (v{ver})"));
                    self.host.show_hud_for(
                        "Up to date",
                        &format!("Runecall v{ver}"),
                        crate::hud::UPDATE_TOAST_DURATION,
                    );
                } else {
                    self.updates.status = None;
                }
            }
            UpdateCheckResult::SkippedLocalBuild => {
                self.updates.installing = false;
                if manual {
                    self.updates.status = Some("Skipped on local Cargo build".to_owned());
                    self.host.show_hud_for(
                        "Update check skipped",
                        "Local Cargo build",
                        crate::hud::UPDATE_TOAST_DURATION,
                    );
                } else {
                    self.updates.status = None;
                }
            }
            UpdateCheckResult::SkippedUnsupportedInstall(reason) => {
                self.updates.installing = false;
                if manual {
                    self.updates.status = Some(format!("Update skipped: {reason}"));
                    self.host.show_hud_for(
                        "Update check skipped",
                        &reason,
                        crate::hud::UPDATE_TOAST_DURATION,
                    );
                } else {
                    self.updates.status = None;
                }
            }
            UpdateCheckResult::AlreadyChecking => {
                if !installing {
                    if manual {
                        self.updates.status = Some("Update check already running...".to_owned());
                        self.host.show_hud_for(
                            "Already checking for updates",
                            "",
                            crate::hud::UPDATE_TOAST_DURATION,
                        );
                    } else {
                        self.updates.status = None;
                    }
                }
            }
            UpdateCheckResult::Failed(err) => {
                self.updates.installing = false;
                if let Some(path) = &self.paths.pending_update
                    && installing
                {
                    crate::updater::clear_pending_update(path);
                }
                if manual || installing {
                    self.updates.status = Some(format!("Update failed: {err}"));
                    let title = if installing {
                        "Could not install update"
                    } else {
                        "Could not check for updates"
                    };
                    self.host
                        .show_hud_for(title, &err, crate::hud::UPDATE_TOAST_DURATION);
                } else {
                    self.updates.status = None;
                }
            }
        }
        if !preserve_manual {
            self.updates.manual = false;
        }
    }

    /// Show the post-update HUD when the pending marker matches the running version.
    pub fn report_updated_on_launch(&mut self) {
        let Some(path) = self.paths.pending_update.clone() else {
            return;
        };
        if let Some(version) = crate::updater::take_pending_update(&path, crate::model::APP_VERSION)
        {
            self.host.show_hud_for(
                &format!("Updated to version {version}"),
                "Runecall restarted",
                crate::hud::UPDATE_TOAST_DURATION,
            );
        }
    }
}
