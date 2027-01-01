use super::AppState;
use super::PluginPreferenceDraft;
use crate::model::Notice;
use crate::model::SettingsTab;
use crate::model::SubView;
use crate::plugins::DiscoveredPlugin;
use crate::plugins::PluginHostRequest;
use crate::plugins::PluginPaths;
use crate::plugins::store::PluginStore;
use rune::TextEdit;
use rune::Tx;
use runecall_plugin_proto::manifest::CommandMode;
use std::collections::BTreeMap;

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

    /// True when a plugin should stay loaded while idle (explicit user override, otherwise
    /// manifest default).
    pub fn plugin_keep_loaded(&self, plugin_id: &str) -> bool {
        let manifest_default = self
            .plugins
            .installed
            .iter()
            .find(|plugin| plugin.manifest.id == plugin_id)
            .is_some_and(|plugin| plugin.manifest.keep_loaded);
        crate::plugins::effective_plugin_keep_loaded(
            plugin_id,
            manifest_default,
            &self.local.plugin_keep_loaded,
        )
    }

    /// True when a plugin should launch and preload on Runecall startup (explicit user
    /// override, otherwise manifest default), gated by effective keep_loaded.
    pub fn plugin_launch_on_startup(&self, plugin_id: &str) -> bool {
        let manifest_default = self
            .plugins
            .installed
            .iter()
            .find(|plugin| plugin.manifest.id == plugin_id)
            .is_some_and(|plugin| plugin.manifest.launch_on_startup);
        crate::plugins::effective_plugin_launch_on_startup(
            plugin_id,
            manifest_default,
            self.plugin_keep_loaded(plugin_id),
            &self.local.plugin_launch_on_startup,
        )
    }

    /// Send one-time startup preload requests for enabled plugins opted into launch on
    /// Runecall startup. The primary view command is the first `view` command in manifest
    /// order; plugins without one are only started.
    pub fn start_plugin_startup_preload(&self) {
        for plugin in self.enabled_plugins() {
            let plugin_id = plugin.manifest.id.clone();
            if !self.plugin_launch_on_startup(&plugin_id) {
                continue;
            }
            let command_id = plugin
                .manifest
                .commands
                .iter()
                .find(|command| command.mode == CommandMode::View)
                .map(|command| command.id.clone());
            self.host.plugin_request(PluginHostRequest::PreloadPlugin {
                plugin_id,
                command_id,
            });
        }
    }

    /// Rediscover plugins only when installed, dev, or index directory mtimes/sizes changed.
    /// Avoids full canonicalize + TOML/JSON parsing + icon stats on every launcher summon.
    pub fn reload_plugins_if_changed(&mut self) {
        let sig = self.plugin_discovery_signature();
        if self.plugins.discovery_signature.as_ref() == Some(&sig) {
            return;
        }
        self.reload_plugins();
    }

    fn plugin_discovery_signature(
        &self,
    ) -> Vec<(std::path::PathBuf, Option<std::time::SystemTime>, u64)> {
        let mut sig = Vec::new();
        let push_stat =
            |out: &mut Vec<(std::path::PathBuf, Option<std::time::SystemTime>, u64)>,
             path: &std::path::Path| {
                let meta = std::fs::metadata(path).ok();
                let mtime = meta.as_ref().and_then(|m| m.modified().ok());
                let len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                out.push((path.to_path_buf(), mtime, len));
            };
        let push_dir = |out: &mut Vec<(std::path::PathBuf, Option<std::time::SystemTime>, u64)>,
                        dir: &std::path::Path,
                        check_manifest: bool| {
            if dir.as_os_str().is_empty() {
                return;
            }
            push_stat(out, dir);
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                push_stat(out, &path);
                if check_manifest {
                    let manifest = path.join("plugin.toml");
                    if manifest.is_file() {
                        push_stat(out, &manifest);
                    }
                }
            }
        };
        if let Some(plugins_dir) = &self.paths.plugins_dir {
            push_dir(&mut sig, plugins_dir, true);
        }
        for dev in &self.settings.plugin_dev_paths {
            let p = std::path::Path::new(dev);
            push_dir(&mut sig, p, true);
        }
        if let Some(index_dir) = &self.paths.plugin_index_dir {
            push_dir(&mut sig, index_dir, false);
        }
        for plugin in &self.plugins.installed {
            if let Some(rel) = &plugin.manifest.icon {
                let icon_path = crate::plugins::join_relative_normalized(&plugin.plugin_dir, rel);
                push_stat(&mut sig, &icon_path);
            }
            for command in &plugin.manifest.commands {
                if let Some(rel) = &command.icon {
                    let icon_path =
                        crate::plugins::join_relative_normalized(&plugin.plugin_dir, rel);
                    push_stat(&mut sig, &icon_path);
                }
            }
        }
        sig.sort_by(|a, b| a.0.cmp(&b.0));
        sig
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
                    plugin.manifest.keep_loaded,
                    plugin.manifest.launch_on_startup,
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
                    plugin.manifest.keep_loaded,
                    plugin.manifest.launch_on_startup,
                    crate::plugins::preferences_reload_signature_hash(&plugin.manifest.preferences),
                )
            })
            .collect();
        self.plugins.installed = plugins;
        self.plugins.issues = issues;
        if self.plugins.initialized && old_sigs != new_sigs {
            // PluginHostRequest::Reload restarts every active worker slot, so clear all
            // retained views to keep host stacks aligned with fresh plugin processes.
            self.plugins.retained_views.clear();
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
        self.plugins.discovery_signature = Some(self.plugin_discovery_signature());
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
            self.plugins.clear_retained_views_for_plugin(plugin_id);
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

    pub fn toggle_plugin_keep_loaded(&mut self, plugin_id: &str, _tx: &mut Tx) {
        let next = !self.plugin_keep_loaded(plugin_id);
        let previous_keep = self.local.plugin_keep_loaded.clone();
        let previous_launch = self.local.plugin_launch_on_startup.clone();
        self.local
            .plugin_keep_loaded
            .insert(plugin_id.to_owned(), next);
        if !next {
            // Launch on startup requires keep loaded. Persist an explicit false rather than
            // remembering the old value, so re-enabling keep loaded later does not silently
            // turn startup launch back on.
            self.local
                .plugin_launch_on_startup
                .insert(plugin_id.to_owned(), false);
        }
        if let Err(err) = self.persist_local_checked() {
            self.local.plugin_keep_loaded = previous_keep;
            self.local.plugin_launch_on_startup = previous_launch;
            self.settings_ui.notice = Some(Notice::error(err));
            return;
        }
        if !next {
            self.plugins.clear_retained_views_for_plugin(plugin_id);
        }
        self.host
            .plugin_request(PluginHostRequest::SetPluginKeepLoaded {
                plugin_id: plugin_id.to_owned(),
                keep_loaded: next,
            });
        self.settings_ui.notice = Some(Notice::info(if next {
            format!("{plugin_id} will stay loaded in memory")
        } else {
            format!("{plugin_id} will stop after idle timeout")
        }));
    }

    pub fn toggle_plugin_launch_on_startup(&mut self, plugin_id: &str, _tx: &mut Tx) {
        if !self.plugin_keep_loaded(plugin_id) {
            self.settings_ui.notice = Some(Notice::error(
                "Enable Keep loaded in memory before launching on Runecall startup",
            ));
            return;
        }
        let next = !self.plugin_launch_on_startup(plugin_id);
        let previous = self.local.plugin_launch_on_startup.clone();
        self.local
            .plugin_launch_on_startup
            .insert(plugin_id.to_owned(), next);
        if let Err(err) = self.persist_local_checked() {
            self.local.plugin_launch_on_startup = previous;
            self.settings_ui.notice = Some(Notice::error(err));
            return;
        }
        self.settings_ui.notice = Some(Notice::info(if next {
            format!("{plugin_id} will launch when Runecall starts")
        } else {
            format!("{plugin_id} will not launch automatically")
        }));
    }

    pub fn restart_plugin(&mut self, plugin_id: &str) {
        self.plugins.clear_retained_views_for_plugin(plugin_id);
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
                self.local.plugin_keep_loaded.remove(plugin_id);
                self.local.plugin_launch_on_startup.remove(plugin_id);
                self.plugins.clear_retained_views_for_plugin(plugin_id);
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
        self.plugins.clear_retained_views_for_plugin(plugin_id);
        self.plugins.artwork.clear();
        self.plugins.artwork_sizes.clear();
        self.plugins.artwork_bytes = 0;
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
}
