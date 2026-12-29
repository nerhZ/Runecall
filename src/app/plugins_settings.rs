use super::*;

impl AppState {
    /// Discovered plugins that are not disabled in local state.
    pub fn enabled_plugins(&self) -> Vec<DiscoveredPlugin> {
        self.plugins
            .installed
            .iter()
            .filter(|plugin| {
                crate::plugins::plugin_enabled(&plugin.manifest.id, &self.local.disabled_plugins)
            })
            .cloned()
            .collect()
    }

    /// True when a discovered plugin is enabled in local state.
    pub fn plugin_is_enabled(&self, plugin_id: &str) -> bool {
        crate::plugins::plugin_enabled(plugin_id, &self.local.disabled_plugins)
    }

    /// Rediscover installed/dev plugins and reload their cached root-search indices.
    pub fn reload_plugins(&mut self) {
        // The signature decides whether running workers receive PluginHostRequest::Reload
        // and replace their session manifest. It must cover every manifest field the
        // worker relies on, including preferences: a preference-only edit (default,
        // kind, secret flag) changes the schema hash that grant enforcement checks
        // against, so a worker keeping the old manifest would deny freshly
        // re-consented grants while Settings shows them as confirmed.
        let old_sigs: Vec<_> = self
            .plugins
            .installed
            .iter()
            .map(|plugin| {
                (
                    plugin.manifest.id.clone(),
                    plugin.manifest.version.clone(),
                    plugin.plugin_dir.clone(),
                    plugin.executable_path.clone(),
                    plugin.manifest.permissions.clone(),
                    plugin.manifest.commands.len(),
                    crate::plugins::preferences_reload_signature_hash(&plugin.manifest.preferences),
                )
            })
            .collect();
        let (plugins, issues) = self.host.discover_plugins();
        let new_sigs: Vec<_> = plugins
            .iter()
            .map(|plugin| {
                (
                    plugin.manifest.id.clone(),
                    plugin.manifest.version.clone(),
                    plugin.plugin_dir.clone(),
                    plugin.executable_path.clone(),
                    plugin.manifest.permissions.clone(),
                    plugin.manifest.commands.len(),
                    crate::plugins::preferences_reload_signature_hash(&plugin.manifest.preferences),
                )
            })
            .collect();
        self.plugins.installed = plugins;
        self.plugins.issues = issues;
        if self.plugins.initialized && old_sigs != new_sigs {
            self.host.plugin_request(PluginHostRequest::Reload);
        }
        self.plugins.initialized = true;
        let ids: Vec<String> = self
            .plugins
            .installed
            .iter()
            .map(|plugin| plugin.manifest.id.clone())
            .collect();
        let store = PluginStore::new(PluginPaths::from_state_paths(&self.paths));
        // Revoke directory-preference grants that no longer match the discovered
        // manifest schema. This runs at startup and after every install/update
        // (finish_marketplace_install reloads), so kind/secret/default changes -
        // including directory -> text -> directory round trips - revoke the prior
        // grant even when no permission check ran under the intermediate schema.
        // This is the only persistent revocation path driven by manifest schema:
        // permission checks fail closed in memory but never delete grants, because
        // their manifest slice may be a stale snapshot (see merge_preference_fs_vars).
        // Errors here are not surfaced; a missed revocation still fails closed at
        // check time (schema-hash mismatch means no injection).
        for plugin in &self.plugins.installed {
            let _ =
                store.revoke_stale_dir_grants(&plugin.manifest.id, &plugin.manifest.preferences);
        }
        self.plugins.indices = store.load_all_indices(&ids).into_iter().collect();
        self.reload_plugin_icons();
        if self.hotkeys.ready {
            self.sync_entry_hotkeys();
        }
        self.invalidate_snapshot();
        if self.settings_ui.tab == SettingsTab::Plugins {
            self.refresh_plugin_settings_drafts();
        }
    }

    pub(super) fn preference_value_text(value: Option<&serde_json::Value>) -> String {
        match value {
            Some(serde_json::Value::String(text)) => text.clone(),
            Some(serde_json::Value::Bool(flag)) => flag.to_string(),
            Some(serde_json::Value::Number(number)) => number.to_string(),
            Some(other) => other.to_string(),
            None => String::new(),
        }
    }

    /// Rebuild Settings -> Plugins keyword and preference edit buffers from host state.
    pub fn refresh_plugin_settings_drafts(&mut self) {
        let plugins = self.plugins.installed.clone();
        if self
            .plugins
            .settings
            .selected
            .as_ref()
            .is_none_or(|selected| !plugins.iter().any(|plugin| &plugin.manifest.id == selected))
        {
            self.plugins.settings.selected =
                plugins.first().map(|plugin| plugin.manifest.id.clone());
        }
        let mut keyword_edits = BTreeMap::new();
        let mut fs_root_statuses = BTreeMap::new();
        let mut pref_edits = BTreeMap::new();
        let mut pref_errors = BTreeMap::new();
        for plugin in &plugins {
            let plugin_id = plugin.manifest.id.as_str();
            for command in &plugin.manifest.commands {
                if command.mode != CommandMode::View {
                    continue;
                }
                let key = format!("{plugin_id}:{}", command.id);
                let value = crate::plugins::effective_plugin_keyword(
                    plugin_id,
                    command,
                    &self.local.view_keywords,
                    &self.local.plugin_keywords,
                )
                .unwrap_or_default();
                keyword_edits.insert(key, TextEdit::new(value));
            }
            let stored = match self.host.read_plugin_preferences(plugin_id) {
                Ok(stored) => stored,
                Err(err) => {
                    pref_errors.insert(plugin_id.to_owned(), err);
                    BTreeMap::new()
                }
            };
            let mut draft = PluginPreferenceDraft::default();
            for preference in &plugin.manifest.preferences {
                if preference.kind == runecall_plugin_proto::manifest::PreferenceKind::Checkbox {
                    let checked = stored
                        .get(&preference.key)
                        .or(preference.default.as_ref())
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false);
                    draft.checked.insert(preference.key.clone(), checked);
                } else {
                    let text = Self::preference_value_text(
                        stored.get(&preference.key).or(preference.default.as_ref()),
                    );
                    draft
                        .baseline_text
                        .insert(preference.key.clone(), text.clone());
                    draft
                        .text
                        .insert(preference.key.clone(), TextEdit::new(text));
                }
            }
            pref_edits.insert(plugin_id.to_owned(), draft);
            let statuses = self
                .host
                .read_plugin_fs_root_statuses(
                    plugin_id,
                    &plugin.manifest.preferences,
                    &plugin.manifest.permissions.fs_read,
                )
                .unwrap_or_default();
            if !statuses.is_empty() {
                fs_root_statuses.insert(plugin_id.to_owned(), statuses);
            }
        }
        self.plugins.settings.keyword_edits = keyword_edits;
        self.plugins.settings.pref_edits = pref_edits;
        self.plugins.settings.pref_errors = pref_errors;
        self.plugins.settings.fs_root_statuses = fs_root_statuses;
    }

    pub fn plugin_pref_text_mut(&mut self, plugin_id: &str, key: &str) -> &mut TextEdit {
        self.plugins
            .settings
            .pref_edits
            .entry(plugin_id.to_owned())
            .or_default()
            .text
            .entry(key.to_owned())
            .or_insert_with(|| TextEdit::new(""))
    }

    pub fn plugin_pref_checked_mut(&mut self, plugin_id: &str, key: &str) -> &mut bool {
        self.plugins
            .settings
            .pref_edits
            .entry(plugin_id.to_owned())
            .or_default()
            .checked
            .entry(key.to_owned())
            .or_insert(false)
    }

    pub fn reload_plugins_from_settings(&mut self) {
        self.reload_plugins();
        self.refresh_plugin_settings_drafts();
        self.settings_ui.notice = Some(Notice::info("Reloaded plugins"));
    }

    pub fn set_plugin_settings_subtab(
        &mut self,
        tab: crate::model::PluginSettingsSubTab,
        tx: &mut Tx,
    ) {
        self.plugins.settings.subtab = tab;
        self.plugins.settings.uninstall_confirm = None;
        self.plugins.marketplace.confirm_install = None;
        self.settings_ui.notice = None;
        if tab == crate::model::PluginSettingsSubTab::Marketplace {
            // A deliberate return to Marketplace retries failed artwork; pending and successful
            // requests remain deduplicated, and invalid URLs are still bounded by the failure set.
            self.plugins.marketplace.icon_failed.clear();
            self.ensure_marketplace_loaded(tx);
        }
    }

    pub fn toggle_plugin_card_expanded(&mut self, plugin_id: &str) {
        if !self.plugins.settings.expanded_cards.remove(plugin_id) {
            self.plugins
                .settings
                .expanded_cards
                .insert(plugin_id.to_owned());
        }
    }

    pub(super) fn focus_plugin_card_editor(
        &mut self,
        plugin_id: &str,
        focus_key: String,
        tx: &mut Tx,
    ) {
        // Badge activation always opens the card; it must never toggle an already expanded card
        // shut. The owning editor mounts in the next frame, so defer focus until its key exists.
        // A previously mounted editor can retain `TextEdit::focused` while its card is collapsed.
        // Clear this plugin's text models so a remounted keyword or preference field cannot
        // outrank the explicitly requested command editor when all rows mount together.
        let keyword_prefix = format!("{plugin_id}:");
        for (key, edit) in &mut self.plugins.settings.keyword_edits {
            if key.starts_with(&keyword_prefix) {
                edit.focused = false;
            }
        }
        if let Some(draft) = self.plugins.settings.pref_edits.get_mut(plugin_id) {
            for edit in draft.text.values_mut() {
                edit.focused = false;
            }
        }
        self.plugins
            .settings
            .expanded_cards
            .insert(plugin_id.to_owned());
        tx.focus_when_shown_in(format!("plugin-card-{plugin_id}"), focus_key, true);
        self.animate_if_enabled(tx);
    }

    pub fn edit_plugin_keyword_from_card(
        &mut self,
        plugin_id: &str,
        command_id: &str,
        tx: &mut Tx,
    ) {
        let focus_key = format!("plugin-keyword-input-{plugin_id}-{command_id}");
        self.focus_plugin_card_editor(plugin_id, focus_key, tx);
    }

    pub fn record_plugin_hotkey_from_card(
        &mut self,
        plugin_id: &str,
        command_id: &str,
        tx: &mut Tx,
    ) {
        let focus_key = format!("plugin-hotkey-{plugin_id}-{command_id}-record");
        self.focus_plugin_card_editor(plugin_id, focus_key, tx);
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

    pub fn toggle_plugin_pref_checkbox(&mut self, plugin_id: &str, key: &str) {
        let checked = self.plugin_pref_checked_mut(plugin_id, key);
        *checked = !*checked;
    }

    pub fn set_plugin_pref_text(&mut self, plugin_id: &str, key: &str, value: &str) {
        self.plugin_pref_text_mut(plugin_id, key).text = value.to_owned();
    }

    pub fn plugin_keyword_error(&self, plugin_id: &str, command_id: &str) -> Option<String> {
        let key = format!("{plugin_id}:{command_id}");
        let raw = self
            .plugins
            .settings
            .keyword_edits
            .get(&key)
            .map(|edit| edit.text.as_str())
            .unwrap_or("");
        match crate::plugins::validate_plugin_keyword_edit(
            plugin_id,
            command_id,
            raw,
            &self.plugins.installed,
            &self.local.view_keywords,
            &self.local.plugin_keywords,
        ) {
            Err(err) => Some(err),
            Ok(Some(keyword))
                if self
                    .local
                    .aliases
                    .values()
                    .any(|alias| alias.eq_ignore_ascii_case(&keyword)) =>
            {
                Some(format!("`{keyword}` is already used as a custom alias"))
            }
            _ => None,
        }
    }

    pub fn save_plugin_keyword(&mut self, plugin_id: &str, command_id: &str, tx: &mut Tx) {
        if let Some(error) = self.plugin_keyword_error(plugin_id, command_id) {
            self.settings_ui.notice = Some(Notice::error(error));
            return;
        }
        let key = format!("{plugin_id}:{command_id}");
        let raw = self
            .plugins
            .settings
            .keyword_edits
            .get(&key)
            .map(|edit| edit.text.trim().to_ascii_lowercase())
            .unwrap_or_default();
        let default = self
            .plugins
            .installed
            .iter()
            .find(|plugin| plugin.manifest.id == plugin_id)
            .and_then(|plugin| {
                plugin
                    .manifest
                    .commands
                    .iter()
                    .find(|command| command.id == command_id)
            })
            .and_then(|command| command.keyword.clone());
        if !raw.is_empty() && default.as_deref() == Some(raw.as_str()) {
            self.local.plugin_keywords.remove(&key);
        } else {
            self.local.plugin_keywords.insert(key.clone(), raw.clone());
        }
        if let Some(edit) = self.plugins.settings.keyword_edits.get_mut(&key) {
            edit.text = raw;
        }
        match self.persist_local_checked() {
            Err(err) => self.settings_ui.notice = Some(Notice::error(err)),
            Ok(()) => {
                self.invalidate_snapshot();
                if self.visible {
                    self.recompute(false);
                }
                self.settings_ui.notice =
                    Some(Notice::success(format!("Keyword updated for {command_id}")));
            }
        }
        let _ = tx;
    }

    pub fn reset_plugin_keyword(&mut self, plugin_id: &str, command_id: &str, tx: &mut Tx) {
        let key = format!("{plugin_id}:{command_id}");
        self.local.plugin_keywords.remove(&key);
        let default = self
            .plugins
            .installed
            .iter()
            .find(|plugin| plugin.manifest.id == plugin_id)
            .and_then(|plugin| {
                plugin
                    .manifest
                    .commands
                    .iter()
                    .find(|command| command.id == command_id)
            })
            .and_then(|command| {
                crate::plugins::effective_plugin_keyword(
                    plugin_id,
                    command,
                    &self.local.view_keywords,
                    &self.local.plugin_keywords,
                )
            })
            .unwrap_or_default();
        if let Some(edit) = self.plugins.settings.keyword_edits.get_mut(&key) {
            edit.text = default;
        }
        match self.persist_local_checked() {
            Err(err) => self.settings_ui.notice = Some(Notice::error(err)),
            Ok(()) => {
                self.invalidate_snapshot();
                if self.visible {
                    self.recompute(false);
                }
                self.settings_ui.notice =
                    Some(Notice::success(format!("Keyword reset for {command_id}")));
            }
        }
        let _ = tx;
    }

    pub fn toggle_plugin_enabled(&mut self, plugin_id: &str, tx: &mut Tx) {
        let was_enabled = self.plugin_is_enabled(plugin_id);
        let previous = self.local.disabled_plugins.clone();
        if was_enabled {
            if !self.local.disabled_plugins.iter().any(|id| id == plugin_id) {
                self.local.disabled_plugins.push(plugin_id.to_owned());
            }
            self.local.disabled_plugins.sort();
            self.local.disabled_plugins.dedup();
        } else {
            self.local.disabled_plugins.retain(|id| id != plugin_id);
        }
        if let Err(err) = self.persist_local_checked() {
            self.local.disabled_plugins = previous;
            self.settings_ui.notice = Some(Notice::error(err));
            return;
        }
        if was_enabled {
            self.host.plugin_request(PluginHostRequest::StopPlugin {
                plugin_id: plugin_id.to_owned(),
            });
            if self.overlays.subview == Some(SubView::Plugin)
                && self
                    .plugins
                    .view
                    .as_ref()
                    .is_some_and(|view| view.plugin_id == plugin_id)
            {
                self.close_subview(tx);
            }
        }
        self.sync_entry_hotkeys();
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
        self.settings_ui.notice = Some(Notice::info(if was_enabled {
            format!("{plugin_id} disabled")
        } else {
            format!("{plugin_id} enabled")
        }));
    }

    pub fn restart_plugin(&mut self, plugin_id: &str) {
        self.host.plugin_request(PluginHostRequest::RestartPlugin {
            plugin_id: plugin_id.to_owned(),
        });
        self.settings_ui.notice = Some(Notice::info(format!("Restarting {plugin_id}")));
    }

    pub fn request_uninstall_plugin(&mut self, plugin_id: &str, tx: &mut Tx) {
        if self.plugins.settings.uninstall_confirm.as_deref() != Some(plugin_id) {
            self.plugins.settings.uninstall_confirm = Some(plugin_id.to_owned());
            self.settings_ui.notice = Some(Notice::info(
                "Click Uninstall again to confirm removing this plugin and its local data",
            ));
            return;
        }
        self.plugins.settings.uninstall_confirm = None;
        match self.host.uninstall_plugin(plugin_id) {
            Err(err) => {
                self.settings_ui.notice =
                    Some(Notice::error(format!("Could not uninstall plugin: {err}")));
            }
            Ok(()) => {
                self.local.disabled_plugins.retain(|id| id != plugin_id);
                let prefix = format!("{plugin_id}:");
                self.local
                    .plugin_keywords
                    .retain(|key, _| !key.starts_with(&prefix));
                self.local
                    .plugin_hotkeys
                    .retain(|key, _| !key.starts_with(&prefix));
                self.plugins
                    .settings
                    .keyword_edits
                    .retain(|key, _| !key.starts_with(&prefix));
                self.plugins.settings.pref_edits.remove(plugin_id);
                self.plugins.settings.pref_errors.remove(plugin_id);
                self.plugins.settings.expanded_cards.remove(plugin_id);
                if self.plugins.settings.hovered_expand.as_deref() == Some(plugin_id) {
                    self.plugins.settings.hovered_expand = None;
                }
                if self.overlays.subview == Some(SubView::Plugin)
                    && self
                        .plugins
                        .view
                        .as_ref()
                        .is_some_and(|view| view.plugin_id == plugin_id)
                {
                    self.close_subview(tx);
                }
                if let Err(err) = self.persist_local_checked() {
                    self.settings_ui.notice = Some(Notice::error(err));
                } else {
                    self.settings_ui.notice =
                        Some(Notice::success(format!("Uninstalled {plugin_id}")));
                }
                self.reload_plugins();
                self.sync_entry_hotkeys();
                self.refresh_plugin_settings_drafts();
                if self.visible {
                    self.recompute(false);
                }
            }
        }
    }

    pub fn save_plugin_preferences(&mut self, plugin_id: &str) {
        if let Some(err) = self.plugins.settings.pref_errors.get(plugin_id) {
            self.settings_ui.notice = Some(Notice::error(format!(
                "Preferences could not be loaded: {err}"
            )));
            return;
        }
        let Some(plugin) = self
            .plugins
            .installed
            .iter()
            .find(|plugin| plugin.manifest.id == plugin_id)
            .cloned()
        else {
            return;
        };
        let draft = self
            .plugins
            .settings
            .pref_edits
            .get(plugin_id)
            .cloned()
            .unwrap_or_default();
        let mut values = BTreeMap::new();
        let mut secret_keys = Vec::new();
        // Directory preferences only earn a user-selection grant when the field has a
        // refreshed baseline (proving an actual Settings session loaded it) AND the
        // user changed the text from that baseline. Mutation-created drafts have no
        // baselines, so they can never launder author defaults into grants. Untouched
        // saves persist values but record no grants.
        let mut dir_grants = BTreeMap::new();
        for preference in &plugin.manifest.preferences {
            if preference.kind == runecall_plugin_proto::manifest::PreferenceKind::Checkbox {
                let value = draft
                    .checked
                    .get(&preference.key)
                    .copied()
                    .or_else(|| {
                        preference
                            .default
                            .as_ref()
                            .and_then(serde_json::Value::as_bool)
                    })
                    .unwrap_or(false);
                values.insert(preference.key.clone(), serde_json::Value::Bool(value));
            } else {
                let value = draft
                    .text
                    .get(&preference.key)
                    .map(|edit| edit.text.clone())
                    .unwrap_or_else(|| Self::preference_value_text(preference.default.as_ref()));
                if preference.is_effective_secret() {
                    secret_keys.push(preference.key.clone());
                } else if preference.kind
                    == runecall_plugin_proto::manifest::PreferenceKind::Directory
                    && let Some(baseline) = draft.baseline_text.get(&preference.key)
                    && value != *baseline
                {
                    dir_grants.insert(
                        preference.key.clone(),
                        crate::plugins::store::DirectoryGrantInput {
                            value: value.clone(),
                            schema_hash: crate::plugins::directory_preference_schema_hash(
                                preference,
                            ),
                        },
                    );
                }
                values.insert(preference.key.clone(), serde_json::Value::String(value));
            }
        }
        match self
            .host
            .write_plugin_preferences(plugin_id, &values, &secret_keys, &dir_grants)
        {
            Err(err) => {
                self.settings_ui.notice =
                    Some(Notice::error(format!("Could not save preferences: {err}")));
            }
            Ok(()) => {
                self.settings_ui.notice = Some(Notice::success(format!(
                    "Saved preferences for {plugin_id}"
                )));
                self.finish_plugin_preference_change(
                    plugin_id,
                    &plugin.manifest.preferences,
                    &plugin.manifest.permissions.fs_read,
                );
            }
        }
    }

    /// Shared post-change handling for preference saves and explicit directory-grant
    /// confirmations: move baselines forward (only for keys that already had a
    /// refreshed baseline, preserving grant provenance), invalidate all plugin artwork
    /// so folder changes cannot show stale images or stale failures, and refresh the
    /// resolved root statuses shown in Settings.
    pub(super) fn finish_plugin_preference_change(
        &mut self,
        plugin_id: &str,
        preferences: &[runecall_plugin_proto::manifest::PreferenceSpec],
        fs_read: &[String],
    ) {
        if let Some(draft) = self.plugins.settings.pref_edits.get_mut(plugin_id) {
            let baselined_keys: Vec<String> = draft.baseline_text.keys().cloned().collect();
            for key in baselined_keys {
                if let Some(edit) = draft.text.get(&key) {
                    draft.baseline_text.insert(key, edit.text.clone());
                }
            }
        }
        self.plugins.artwork.clear();
        self.plugins.artwork_order.clear();
        self.plugins.artwork_pending.clear();
        self.plugins.artwork_failed.clear();
        self.plugins.artwork_generation = self.plugins.artwork_generation.wrapping_add(1);
        self.host
            .cancel_plugin_artwork(self.plugins.artwork_generation);
        let statuses = self
            .host
            .read_plugin_fs_root_statuses(plugin_id, preferences, fs_read)
            .unwrap_or_default();
        if statuses.is_empty() {
            self.plugins.settings.fs_root_statuses.remove(plugin_id);
        } else {
            self.plugins
                .settings
                .fs_root_statuses
                .insert(plugin_id.to_owned(), statuses);
        }
    }

    /// Explicitly confirm the current value of a directory preference as a read-root
    /// grant. Offered in Settings only when the root status is AwaitingConfirmation
    /// (a stored value exists but no matching grant), so the button can never grant an
    /// author default: it confirms a value the user already has stored. The click is
    /// the explicit consent action; untouched and programmatic saves still record
    /// nothing. This is the consent-safe way to complete re-selection after an
    /// approved kind/schema change without making a meaningless edit.
    pub fn confirm_plugin_directory_preference(&mut self, plugin_id: &str, key: &str) {
        let Some(plugin) = self
            .plugins
            .installed
            .iter()
            .find(|plugin| plugin.manifest.id == plugin_id)
            .cloned()
        else {
            return;
        };
        let Some(preference) = plugin
            .manifest
            .preferences
            .iter()
            .find(|preference| preference.key == key)
            .cloned()
        else {
            return;
        };
        if preference.kind != runecall_plugin_proto::manifest::PreferenceKind::Directory
            || preference.is_effective_secret()
        {
            return;
        }
        // Only confirm roots that are actually awaiting confirmation (stored value
        // present, grant missing or stale). Unset roots have no stored value and must
        // be entered by the user first.
        let awaiting = self
            .plugins
            .settings
            .fs_root_statuses
            .get(plugin_id)
            .is_some_and(|statuses| {
                statuses.iter().any(|status| {
                    status.preference_key.as_deref() == Some(key)
                        && status.status
                            == crate::plugins::PluginFsRootStatusKind::AwaitingConfirmation
                })
            });
        if !awaiting {
            return;
        }
        // Provenance: confirming requires a refreshed Settings session for this key
        // (the draft carries a baseline and a text entry for it). Mutation-created
        // drafts have no baselines, so they cannot launder author defaults into
        // grants through this action either; untouched saves never call it at all.
        let draft = self
            .plugins
            .settings
            .pref_edits
            .get(plugin_id)
            .cloned()
            .unwrap_or_default();
        let Some(edit) = draft.text.get(key) else {
            self.settings_ui.notice = Some(Notice::error(
                "Open the plugin's Preferences and confirm access there".to_owned(),
            ));
            return;
        };
        if !draft.baseline_text.contains_key(key) {
            self.settings_ui.notice = Some(Notice::error(
                "Open the plugin's Preferences and confirm access there".to_owned(),
            ));
            return;
        }
        let value = edit.text.clone();
        if value.trim().is_empty() {
            self.settings_ui.notice = Some(Notice::error(
                "Enter a folder path before confirming access".to_owned(),
            ));
            return;
        }
        let mut values = BTreeMap::new();
        values.insert(key.to_owned(), serde_json::Value::String(value.clone()));
        let mut dir_grants = BTreeMap::new();
        dir_grants.insert(
            key.to_owned(),
            crate::plugins::store::DirectoryGrantInput {
                value,
                schema_hash: crate::plugins::directory_preference_schema_hash(&preference),
            },
        );
        match self
            .host
            .write_plugin_preferences(plugin_id, &values, &[], &dir_grants)
        {
            Err(err) => {
                self.settings_ui.notice =
                    Some(Notice::error(format!("Could not confirm access: {err}")));
            }
            Ok(()) => {
                self.settings_ui.notice = Some(Notice::success(format!(
                    "Confirmed read access for `{key}`"
                )));
                self.finish_plugin_preference_change(
                    plugin_id,
                    &plugin.manifest.preferences,
                    &plugin.manifest.permissions.fs_read,
                );
            }
        }
    }

    pub fn add_plugin_dev_folder(&mut self, tx: &mut Tx) {
        let raw = self.plugins.settings.dev_path_draft.text.trim().to_owned();
        if raw.is_empty() {
            self.settings_ui.notice = Some(Notice::info("Enter a plugin folder path first"));
            return;
        }
        if self.settings.plugin_dev_paths.iter().any(|path| {
            if cfg!(windows) {
                path.eq_ignore_ascii_case(&raw)
            } else {
                path == &raw
            }
        }) {
            self.settings_ui.notice = Some(Notice::info("That dev folder is already listed"));
            return;
        }
        self.settings.plugin_dev_paths.push(raw);
        self.plugins.settings.dev_path_draft = TextEdit::new("");
        if let Some(err) = self.persist_settings() {
            self.settings.plugin_dev_paths.pop();
            self.settings_ui.notice = Some(Notice::error(err));
            return;
        }
        self.host
            .set_plugin_dev_paths(&self.settings.plugin_dev_paths);
        self.reload_plugins();
        self.refresh_plugin_settings_drafts();
        self.settings_ui.notice = Some(Notice::success("Added plugin dev folder"));
        if self.visible {
            self.recompute(false);
        }
        let _ = tx;
    }

    pub fn remove_plugin_dev_folder(&mut self, path: &str, tx: &mut Tx) {
        let Some(index) = self
            .settings
            .plugin_dev_paths
            .iter()
            .position(|existing| existing == path)
        else {
            return;
        };
        let removed = self.settings.plugin_dev_paths.remove(index);
        if let Some(err) = self.persist_settings() {
            self.settings.plugin_dev_paths.insert(index, removed);
            self.settings_ui.notice = Some(Notice::error(err));
            return;
        }
        self.host
            .set_plugin_dev_paths(&self.settings.plugin_dev_paths);
        self.reload_plugins();
        self.refresh_plugin_settings_drafts();
        self.settings_ui.notice = Some(Notice::success("Removed plugin dev folder"));
        if self.visible {
            self.recompute(false);
        }
        let _ = tx;
    }

    pub fn set_plugin_oauth_in_flight(&mut self, active: bool, tx: &mut Tx) {
        let was_active = self.plugins.oauth_in_flight;
        self.plugins.oauth_in_flight = active;
        if was_active && !active && self.overlays.subview == Some(SubView::Plugin) && !self.visible
        {
            self.show(tx);
        }
    }

    /// Look up a decoded plugin icon, preferring a per-command override over the manifest icon.
    #[cfg(test)]
    pub fn plugin_icon(&self, plugin_id: &str, command_id: Option<&str>) -> Option<&Pixels> {
        self.plugin_icon_for(plugin_id, command_id)
            .map(|(pixels, _)| pixels)
    }

    pub fn plugin_icon_for(
        &self,
        plugin_id: &str,
        command_id: Option<&str>,
    ) -> Option<(&Pixels, bool)> {
        if let Some(command_id) = command_id {
            let key = format!("plugin:{plugin_id}:{command_id}");
            if let Some(pixels) = self.plugins.icons.get(&key) {
                return Some((pixels, self.plugins.icons_monochrome.contains(&key)));
            }
        }
        let key = format!("plugin:{plugin_id}");
        self.plugins
            .icons
            .get(&key)
            .map(|pixels| (pixels, self.plugins.icons_monochrome.contains(&key)))
    }

    pub(super) fn reload_plugin_icons(&mut self) {
        let mut desired: Vec<(String, PathBuf, String)> = Vec::new();
        let mut active_keys: HashSet<String> = HashSet::new();
        for plugin in &self.plugins.installed {
            let plugin_id = &plugin.manifest.id;
            if let Some(rel) = &plugin.manifest.icon {
                let key = format!("plugin:{plugin_id}");
                active_keys.insert(key.clone());
                desired.push((key, plugin.plugin_dir.clone(), rel.clone()));
            }
            for command in &plugin.manifest.commands {
                if let Some(rel) = &command.icon {
                    let key = format!("plugin:{plugin_id}:{}", command.id);
                    active_keys.insert(key.clone());
                    desired.push((key, plugin.plugin_dir.clone(), rel.clone()));
                }
            }
        }
        self.plugins
            .icons
            .retain(|key, _| active_keys.contains(key));
        self.plugins
            .icons_monochrome
            .retain(|key| active_keys.contains(key));
        self.plugins
            .icon_mtimes
            .retain(|key, _| active_keys.contains(key));

        for (key, plugin_dir, rel) in desired {
            let path = crate::plugins::join_relative_normalized(&plugin_dir, &rel);
            let mtime = std::fs::metadata(&path)
                .ok()
                .and_then(|m| m.modified().ok());
            if self.plugins.icon_mtimes.get(&key) == Some(&(path.clone(), mtime))
                && self.plugins.icons.contains_key(&key)
            {
                continue;
            }
            if let Some((width, height, rgba, is_monochrome)) =
                crate::plugins::artwork::load_plugin_icon_themed(&plugin_dir, &rel, 64)
            {
                self.plugins
                    .icons
                    .insert(key.clone(), Pixels::from_rgba(width, height, rgba));
                if is_monochrome {
                    self.plugins.icons_monochrome.insert(key.clone());
                } else {
                    self.plugins.icons_monochrome.remove(&key);
                }
                self.plugins.icon_mtimes.insert(key, (path, mtime));
            } else {
                self.plugins.icons.remove(&key);
                self.plugins.icons_monochrome.remove(&key);
                self.plugins.icon_mtimes.remove(&key);
            }
        }
    }

    pub(super) fn plugin_permissions(
        &self,
        plugin_id: &str,
    ) -> Option<runecall_plugin_proto::manifest::PermissionsSpec> {
        self.plugins
            .installed
            .iter()
            .find(|plugin| plugin.manifest.id == plugin_id)
            .map(|plugin| plugin.manifest.permissions.clone())
    }

    /// Keep the text-field edit models in sync with the active FormView entry.
    pub(crate) fn sync_plugin_form_edits(&mut self) {
        use runecall_plugin_proto::ui::{FormFieldKind, View};

        let mut next = BTreeMap::new();
        if let Some(view) = self.plugins.view.as_ref()
            && let Some(entry) = view.top()
            && let View::Form(form) = &entry.view
        {
            for field in &form.fields {
                let value = match &field.kind {
                    FormFieldKind::Text { value, .. }
                    | FormFieldKind::Password { value, .. }
                    | FormFieldKind::TextArea { value, .. } => entry
                        .form_values
                        .get(&field.id)
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned)
                        .unwrap_or_else(|| value.clone()),
                    FormFieldKind::Checkbox { .. } | FormFieldKind::Dropdown { .. } => continue,
                };
                let mut edit = TextEdit::new(value);
                if let Some(old) = view.form_edits.get(&field.id)
                    && old.text == edit.text
                {
                    edit.focused = old.focused;
                    edit.anchor = old.anchor.min(edit.text.len());
                    edit.focus = old.focus.min(edit.text.len());
                }
                if matches!(&field.kind, FormFieldKind::Password { .. }) {
                    edit = edit.secure();
                }
                next.insert(field.id.clone(), edit);
            }
        }
        if let Some(view) = self.plugins.view.as_mut() {
            view.form_edits = next;
        }
    }

    pub fn on_plugin_form_field_changed(&mut self, field_id: &str, tx: &mut Tx) {
        let Some(text) = self
            .plugins
            .view
            .as_ref()
            .and_then(|view| view.form_edits.get(field_id))
            .map(|edit| edit.text.clone())
        else {
            return;
        };
        if let Some(view) = self.plugins.view.as_mut() {
            view.set_form_value(field_id, serde_json::Value::String(text));
        }
        self.animate_if_enabled(tx);
    }
}
