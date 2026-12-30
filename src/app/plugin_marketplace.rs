use super::AppState;
use crate::model::Notice;
use crate::model::SettingsTab;
use rune::Tx;
use std::path::PathBuf;

impl AppState {
    pub fn finish_marketplace_registry_fetch(
        &mut self,
        result: Result<String, String>,
        tx: &mut Tx,
    ) {
        let was_auto_check = std::mem::take(&mut self.plugins.updates.auto_update_check_active);
        let was_manual_check = std::mem::take(&mut self.plugins.updates.manual_update_check_active);
        let report_errors = was_manual_check || !was_auto_check;
        self.plugins.marketplace.loading = false;
        self.plugins.marketplace.confirm_install = None;
        match result {
            Ok(raw) => match crate::plugins::marketplace::parse_registry_index(&raw) {
                Ok(index) => {
                    self.plugins.marketplace.loaded = true;
                    self.plugins.marketplace.plugins = index.plugins;
                    self.plugins.marketplace.error = None;
                    let _ = self.host.write_plugin_registry_cache(&raw);
                    self.evaluate_plugin_updates(was_auto_check, was_manual_check, tx);
                    if was_manual_check {
                        if !self.plugins.updates.permission_updates.is_empty() {
                            self.host.show_hud_for(
                                "Plugin review required",
                                "Permission changes need review in Settings",
                                crate::hud::UPDATE_TOAST_DURATION,
                            );
                        } else if !self.manual_update_work_pending() {
                            let notice = Notice::success("No verified plugin updates to install");
                            self.plugins.marketplace.status = Some(notice.clone());
                            self.plugins.updates.manual_update_terminal_status = Some(notice);
                            self.host.show_hud_for(
                                "Plugin update check complete",
                                "No verified updates to install",
                                crate::hud::UPDATE_TOAST_DURATION,
                            );
                        }
                    }
                }
                Err(err) => {
                    if report_errors {
                        self.plugins.marketplace.loaded = true;
                        self.plugins.marketplace.error =
                            Some(format!("Could not parse plugin registry: {err}"));
                    }
                }
            },
            Err(fetch_err) => {
                if report_errors {
                    self.plugins.marketplace.loaded = true;
                }
                match self.host.read_plugin_registry_cache() {
                    Ok(Some(raw)) => {
                        match crate::plugins::marketplace::parse_registry_index(&raw) {
                            Ok(index) => {
                                self.plugins.marketplace.plugins = index.plugins;
                                // As with startup auto-checks, cached offline metadata can
                                // surface review banners but never authorizes an install.
                                self.evaluate_plugin_updates(false, false, tx);
                                if report_errors {
                                    self.plugins.marketplace.error = Some(format!(
                                        "Offline - showing cached catalog: {fetch_err}"
                                    ));
                                }
                            }
                            Err(cache_err) => {
                                if report_errors {
                                    self.plugins.marketplace.error = Some(format!(
                                        "Could not reach marketplace ({fetch_err}); cached catalog is invalid: {cache_err}"
                                    ));
                                }
                            }
                        }
                    }
                    Ok(None) => {
                        if report_errors {
                            self.plugins.marketplace.error =
                                Some(format!("Could not reach marketplace: {fetch_err}"));
                        }
                    }
                    Err(cache_err) => {
                        if report_errors {
                            self.plugins.marketplace.error = Some(format!(
                                "Could not reach marketplace ({fetch_err}); cache unavailable: {cache_err}"
                            ));
                        }
                    }
                }
            }
        }
        if was_manual_check && let Some(error) = self.plugins.marketplace.error.clone() {
            self.host.show_hud_for(
                "Could not check plugin updates",
                &error,
                crate::hud::UPDATE_TOAST_DURATION,
            );
        }
        self.clear_drained_manual_update_ids();
        if was_manual_check && self.plugins.marketplace.error.is_some() {
            // Registry errors already have a dedicated error banner and HUD. Do not leave the
            // manual in-progress notice behind as though the check were still running.
            self.clear_manual_update_status();
        } else {
            self.clear_manual_update_status_if_drained();
        }
        self.animate_if_enabled(tx);
    }

    pub fn request_marketplace_install_review(&mut self, plugin_id: &str) {
        if self.plugins.marketplace.busy_plugin.is_some() {
            self.plugins.marketplace.status =
                Some(Notice::info("Another plugin is currently installing"));
            return;
        }
        self.plugins.marketplace.confirm_install = Some(plugin_id.to_owned());
        self.plugins.marketplace.status = None;
    }

    pub fn cancel_marketplace_install(&mut self) {
        self.plugins.marketplace.confirm_install = None;
    }

    pub fn confirm_marketplace_install(&mut self, plugin_id: &str, tx: &mut Tx) {
        if self.plugins.marketplace.busy_plugin.is_some() {
            self.plugins.marketplace.status =
                Some(Notice::info("Another plugin is currently installing"));
            return;
        }
        let Some(plugin) = self
            .plugins
            .marketplace
            .plugins
            .iter()
            .find(|plugin| plugin.id == plugin_id)
            .cloned()
        else {
            return;
        };
        if self
            .plugins
            .installed
            .iter()
            .any(|installed| installed.manifest.id == plugin_id && installed.is_dev)
        {
            self.plugins.marketplace.confirm_install = None;
            self.plugins.marketplace.status = Some(Notice::info(
                "This plugin is loaded from a Dev Folder and cannot be overwritten",
            ));
            return;
        }
        if !crate::plugins::valid_plugin_id(&plugin.id) {
            self.plugins.marketplace.confirm_install = None;
            self.plugins.marketplace.status =
                Some(Notice::error("Marketplace plugin ID is invalid"));
            return;
        }
        let Some(artifact) = plugin.artifact_for_current_platform().cloned() else {
            self.plugins.marketplace.confirm_install = None;
            self.plugins.marketplace.status = Some(Notice::error(format!(
                "No Marketplace build is available for {}",
                crate::plugins::marketplace::current_target_key()
            )));
            return;
        };
        if let Err(err) = crate::plugins::marketplace::validate_marketplace_url(&artifact.url) {
            self.plugins.marketplace.confirm_install = None;
            self.plugins.marketplace.status = Some(Notice::error(format!(
                "Marketplace artifact URL is invalid: {err}"
            )));
            return;
        }
        let Some(plugins_dir) = self.paths.plugins_dir.clone() else {
            self.plugins.marketplace.confirm_install = None;
            self.plugins.marketplace.status =
                Some(Notice::error("Plugins directory is unavailable"));
            return;
        };
        self.plugins.marketplace.confirm_install = None;
        self.plugins.marketplace.status = None;
        self.plugins.marketplace.busy_plugin = Some(plugin.id.clone());
        let approved_surface =
            crate::plugins::marketplace::ApprovedPluginSurface::from_registry(&plugin);
        self.host
            .spawn_plugin_install(crate::plugins::marketplace::MarketplaceInstallRequest {
                plugin_id: plugin.id,
                expected_version: Some(plugin.version),
                // The user approved exactly what the registry advertised on the review
                // card; extraction verifies the archive matches that surface, including
                // any declared preference schema.
                max_allowed_surface: Some(approved_surface),
                url: artifact.url,
                sha256: artifact.sha256,
                plugins_dir,
            });
        self.animate_if_enabled(tx);
    }

    pub fn finish_marketplace_install(
        &mut self,
        plugin_id: String,
        result: Result<PathBuf, String>,
        tx: &mut Tx,
    ) {
        let was_auto =
            self.plugins.updates.auto_update_active.take().as_deref() == Some(plugin_id.as_str());
        let was_manual = self.plugins.updates.manual_update_ids.remove(&plugin_id);
        // Once this completion removes its ID, any remaining fetch/IDs mean manual work is still
        // pending. Do not let a non-pump success replace that notice; the final drain can publish
        // its own terminal outcome.
        let preserve_manual_status = self.manual_update_status_pending();
        self.plugins.marketplace.busy_plugin = None;
        self.plugins.marketplace.confirm_install = None;
        match result {
            Err(err) => {
                // Surface failures for auto-updates too: a held-back update (for example
                // one whose archive adds permissions or changes the directory-preference
                // schema) must be visible instead of failing silently. Manual updates keep
                // their existing error wording and status lifecycle.
                let prefix = if was_auto && !was_manual {
                    "Auto-update held back"
                } else {
                    "Could not install"
                };
                let notice = Notice::error(format!("{prefix} {plugin_id}: {err}"));
                if !was_auto || was_manual {
                    // An error is a terminal outcome and takes precedence over the transient
                    // manual notice; a later successful drain must not erase it.
                    self.plugins.updates.manual_update_status_active = false;
                    self.plugins.updates.manual_update_terminal_status = if was_manual {
                        Some(notice.clone())
                    } else {
                        None
                    };
                    if was_manual {
                        self.host.show_hud_for(
                            "Could not update plugin",
                            &err,
                            crate::hud::UPDATE_TOAST_DURATION,
                        );
                    }
                }
                self.plugins.marketplace.status = Some(notice);
            }
            Ok(_path) => {
                self.reload_plugins();
                self.plugins
                    .updates
                    .permission_updates
                    .retain(|update| update.plugin_id != plugin_id);
                let installed_info = self
                    .plugins
                    .installed
                    .iter()
                    .find(|plugin| plugin.manifest.id == plugin_id)
                    .map(|plugin| {
                        (
                            plugin.manifest.name.clone(),
                            plugin.manifest.version.clone(),
                        )
                    });
                if was_auto {
                    if let Some((name, version)) = installed_info {
                        self.host
                            .show_hud("Plugin updated", &format!("Updated {name} to v{version}"));
                    }
                } else if !preserve_manual_status {
                    self.plugins.updates.manual_update_status_active = false;
                    let version = installed_info.map(|(_, version)| version);
                    let notice = Notice::success(match version {
                        Some(version) => format!("Installed {plugin_id} v{version}"),
                        None => format!("Installed {plugin_id}"),
                    });
                    self.plugins.updates.manual_update_terminal_status = if was_manual {
                        Some(notice.clone())
                    } else {
                        None
                    };
                    self.plugins.marketplace.status = Some(notice);
                }
                if self.visible {
                    self.recompute(false);
                }
            }
        }
        self.pump_plugin_auto_update_queue(tx);
        self.clear_manual_update_status_if_drained();
        self.animate_if_enabled(tx);
    }

    pub fn ensure_marketplace_loaded(&mut self, tx: &mut Tx) {
        if self.settings_ui.tab != SettingsTab::Plugins
            || self.plugins.settings.subtab != crate::model::PluginSettingsSubTab::Marketplace
        {
            return;
        }
        if !self.plugins.marketplace.loaded && !self.plugins.marketplace.loading {
            self.refresh_marketplace(tx);
        }
    }

    pub fn refresh_marketplace(&mut self, tx: &mut Tx) {
        if self.plugins.marketplace.loading {
            return;
        }
        self.plugins.marketplace.loading = true;
        self.plugins.marketplace.error = None;
        self.plugins.marketplace.confirm_install = None;
        self.plugins.marketplace.status = None;
        let url = self.settings.plugin_registry_url.clone();
        self.host.spawn_plugin_registry_fetch(&url);
        self.animate_if_enabled(tx);
    }
}
