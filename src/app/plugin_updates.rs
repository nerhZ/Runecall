use super::AppState;
use super::MANUAL_UPDATE_CHECKING_STATUS;
use crate::model::Notice;
use crate::model::SettingsTab;
use rune::Tx;
use std::collections::VecDeque;

impl AppState {
    pub fn toggle_auto_update_plugins(&mut self, tx: &mut Tx) {
        self.settings.auto_update_plugins = !self.settings.auto_update_plugins;
        if let Some(err) = self.persist_settings() {
            self.settings_ui.notice = Some(Notice::error(err));
        }
        if self.settings.auto_update_plugins {
            self.pump_plugin_auto_update_queue(tx);
        } else {
            // Disabling automatic updates must not cancel an explicit manual check that is
            // already draining its authorized IDs.
            self.plugins
                .updates
                .auto_update_queue
                .retain(|id| self.plugins.updates.manual_update_ids.contains(id));
        }
    }

    pub fn start_plugin_auto_update_check(&mut self) {
        if !self.settings.auto_update_plugins
            || self.plugins.marketplace.loading
            || self.plugins.updates.manual_update_check_active
        {
            return;
        }
        if !self.plugins.installed.iter().any(|plugin| !plugin.is_dev) {
            return;
        }
        self.plugins.updates.auto_update_check_active = true;
        self.plugins.marketplace.loading = true;
        let url = self.settings.plugin_registry_url.clone();
        self.host.spawn_plugin_registry_fetch(&url);
    }

    /// Include verified Marketplace plugins in an explicit app-update check. If a registry
    /// fetch is already running, attach the manual intent to it instead of issuing a duplicate
    /// request; its completion will then use the manual authorization path. Registry and install
    /// workers are independent, so an install in flight does not drop the check: authorized
    /// installs remain queued until the existing busy-plugin guard clears.
    pub fn start_manual_plugin_update_check(&mut self, tx: &mut Tx) {
        if !self.plugins.installed.iter().any(|plugin| !plugin.is_dev)
            || self.plugins.updates.manual_update_check_active
            || !self.plugins.updates.manual_update_ids.is_empty()
        {
            return;
        }
        // Retire manual-owned notices from an earlier drained check before starting a new one.
        // The ownership comparison leaves newer unrelated Marketplace notices intact. Repeated
        // checks while work is pending returned above and keep their notice.
        self.clear_manual_update_status();
        self.plugins.updates.manual_update_check_active = true;
        if self.plugins.marketplace.busy_plugin.is_some() {
            // Make the otherwise easy-to-miss concurrent check visible in Settings immediately.
            self.plugins.updates.manual_update_status_active = true;
            self.plugins.marketplace.status = Some(Notice::info(MANUAL_UPDATE_CHECKING_STATUS));
        }
        if self.plugins.marketplace.loading {
            return;
        }
        self.plugins.marketplace.loading = true;
        let url = self.settings.plugin_registry_url.clone();
        self.host.spawn_plugin_registry_fetch(&url);
        self.animate_if_enabled(tx);
    }

    pub fn review_plugin_permission_update(&mut self, plugin_id: &str, tx: &mut Tx) {
        self.open_settings_window(Some(SettingsTab::Plugins), tx);
        self.set_plugin_settings_subtab(crate::model::PluginSettingsSubTab::Marketplace, tx);
        self.request_marketplace_install_review(plugin_id);
        self.animate_if_enabled(tx);
    }

    pub fn dismiss_plugin_permission_banner(&mut self) {
        self.plugins.updates.permission_banner_dismissed = true;
    }

    pub(super) fn evaluate_plugin_updates(
        &mut self,
        trigger_auto_install: bool,
        manual_update: bool,
        tx: &mut Tx,
    ) {
        let mut permission_updates = Vec::new();
        let mut auto_queue = Vec::new();
        for installed in &self.plugins.installed {
            if installed.is_dev {
                continue;
            }
            let Some(candidate) = self
                .plugins
                .marketplace
                .plugins
                .iter()
                .find(|plugin| plugin.id == installed.manifest.id)
            else {
                continue;
            };
            if !crate::plugins::marketplace::version_is_newer(
                &installed.manifest.version,
                &candidate.version,
            ) {
                continue;
            }
            let Some(artifact) = candidate.artifact_for_current_platform() else {
                continue;
            };
            if crate::plugins::marketplace::validate_marketplace_url(&artifact.url).is_err() {
                continue;
            }
            let installed_surface =
                crate::plugins::marketplace::ApprovedPluginSurface::from_manifest(
                    &installed.manifest,
                );
            let added = crate::plugins::marketplace::newly_added_permission_surface(
                &installed_surface,
                &candidate.permissions,
                candidate.preferences.as_deref(),
            );
            let verified = crate::plugins::marketplace::is_verified_marketplace_plugin(
                &self.settings.plugin_registry_url,
                candidate,
            );
            if !added.is_empty() {
                // A permission increase always leaves the manual/automatic install path and
                // uses the existing review banner, even if this ID was previously authorized.
                self.plugins.updates.manual_update_ids.remove(&candidate.id);
                permission_updates.push(
                    crate::plugins::marketplace::PendingPluginPermissionUpdate {
                        plugin_id: candidate.id.clone(),
                        plugin_name: if candidate.name.trim().is_empty() {
                            installed.manifest.name.clone()
                        } else {
                            candidate.name.clone()
                        },
                        current_version: installed.manifest.version.clone(),
                        new_version: candidate.version.clone(),
                        added_permissions: added,
                    },
                );
            } else if verified
                && (manual_update || (trigger_auto_install && self.settings.auto_update_plugins))
            {
                if manual_update {
                    self.plugins
                        .updates
                        .manual_update_ids
                        .insert(candidate.id.clone());
                }
                auto_queue.push(candidate.id.clone());
            }
        }
        if permission_updates != self.plugins.updates.permission_updates
            && !permission_updates.is_empty()
        {
            self.plugins.updates.permission_banner_dismissed = false;
        }
        self.plugins.updates.permission_updates = permission_updates;
        for id in auto_queue {
            if !self.plugins.updates.auto_update_queue.contains(&id)
                && self.plugins.updates.auto_update_active.as_deref() != Some(id.as_str())
            {
                self.plugins.updates.auto_update_queue.push_back(id);
            }
        }
        self.pump_plugin_auto_update_queue(tx);
    }

    pub(super) fn pump_plugin_auto_update_queue(&mut self, tx: &mut Tx) {
        if self.plugins.marketplace.busy_plugin.is_some()
            || (!self.settings.auto_update_plugins
                && self.plugins.updates.manual_update_ids.is_empty())
        {
            return;
        }
        let Some(plugins_dir) = self.paths.plugins_dir.clone() else {
            return;
        };
        let manual_only = !self.settings.auto_update_plugins;
        let mut deferred = VecDeque::new();
        while let Some(plugin_id) = self.plugins.updates.auto_update_queue.pop_front() {
            let manual = self.plugins.updates.manual_update_ids.contains(&plugin_id);
            if manual_only && !manual {
                // Keep automatic entries queued for a future re-enable, but never let a manual
                // check authorize them while the setting is off.
                deferred.push_back(plugin_id);
                continue;
            }
            let request = (|| {
                let plugin = self
                    .plugins
                    .marketplace
                    .plugins
                    .iter()
                    .find(|plugin| plugin.id == plugin_id)
                    .cloned()?;
                let installed =
                    self.plugins.installed.iter().find(|installed| {
                        installed.manifest.id == plugin.id && !installed.is_dev
                    })?;
                let installed_surface =
                    crate::plugins::marketplace::ApprovedPluginSurface::from_manifest(
                        &installed.manifest,
                    );
                if !crate::plugins::marketplace::is_verified_marketplace_plugin(
                    &self.settings.plugin_registry_url,
                    &plugin,
                ) || !crate::plugins::marketplace::version_is_newer(
                    &installed.manifest.version,
                    &plugin.version,
                ) || !crate::plugins::marketplace::newly_added_permission_surface(
                    &installed_surface,
                    &plugin.permissions,
                    plugin.preferences.as_deref(),
                )
                .is_empty()
                    || !crate::plugins::valid_plugin_id(&plugin.id)
                {
                    return None;
                }
                let artifact = plugin.artifact_for_current_platform().cloned()?;
                crate::plugins::marketplace::validate_marketplace_url(&artifact.url).ok()?;
                Some(crate::plugins::marketplace::MarketplaceInstallRequest {
                    plugin_id: plugin.id,
                    expected_version: Some(plugin.version),
                    max_allowed_surface: Some(installed_surface),
                    url: artifact.url,
                    sha256: artifact.sha256,
                    plugins_dir: plugins_dir.clone(),
                })
            })();
            let Some(request) = request else {
                // Metadata may have changed since the queue was filled. Revalidation fails
                // closed, including for an ID authorized by a manual check.
                self.plugins.updates.manual_update_ids.remove(&plugin_id);
                continue;
            };
            self.plugins.marketplace.busy_plugin = Some(request.plugin_id.clone());
            self.plugins.updates.auto_update_active = Some(request.plugin_id.clone());
            self.host.spawn_plugin_install(request);
            self.animate_if_enabled(tx);
            break;
        }
        self.plugins.updates.auto_update_queue.extend(deferred);
        self.clear_drained_manual_update_ids();
        self.clear_manual_update_status_if_drained();
    }

    /// The registry intent and its authorized IDs form one manual status lifecycle. IDs remain
    /// present while their installs are active or queued, and are removed as each install ends.
    pub(super) fn manual_update_work_pending(&self) -> bool {
        self.plugins.updates.manual_update_check_active
            || !self.plugins.updates.manual_update_ids.is_empty()
    }

    pub(super) fn manual_update_status_pending(&self) -> bool {
        self.plugins.updates.manual_update_status_active
            && self.manual_update_work_pending()
            && self
                .plugins
                .marketplace
                .status
                .as_ref()
                .is_some_and(|notice| notice.text.as_str() == MANUAL_UPDATE_CHECKING_STATUS)
    }

    pub(super) fn clear_manual_update_checking_status(&mut self) {
        self.plugins.updates.manual_update_status_active = false;
        if self
            .plugins
            .marketplace
            .status
            .as_ref()
            .is_some_and(|notice| notice.text.as_str() == MANUAL_UPDATE_CHECKING_STATUS)
        {
            self.plugins.marketplace.status = None;
        }
    }

    /// Release manual-owned current or terminal notices without erasing a newer unrelated one.
    pub(super) fn clear_manual_update_status(&mut self) {
        self.clear_manual_update_checking_status();
        if let Some(terminal) = self.plugins.updates.manual_update_terminal_status.take()
            && self.plugins.marketplace.status.as_ref() == Some(&terminal)
        {
            self.plugins.marketplace.status = None;
        }
    }

    pub(super) fn clear_manual_update_status_if_drained(&mut self) {
        if self.plugins.updates.manual_update_status_active && !self.manual_update_work_pending() {
            // Terminal notices remain visible until a later explicit check retires them.
            self.clear_manual_update_checking_status();
        }
    }

    pub(super) fn clear_drained_manual_update_ids(&mut self) {
        if !self.plugins.updates.manual_update_check_active
            && !self.plugins.marketplace.loading
            && self.plugins.updates.auto_update_active.is_none()
            && self.plugins.updates.auto_update_queue.is_empty()
        {
            self.plugins.updates.manual_update_ids.clear();
        }
    }
}
