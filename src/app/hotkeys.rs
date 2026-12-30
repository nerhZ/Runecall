use super::AppState;
use super::EntryHotkeyOwner;
use super::command_invocation_pattern;
use super::plugin_shortcut_matches_chord;
use super::shortcut_string_from_event;
use super::snippet_invocation_pattern;
use crate::model::Action;
use crate::model::HotkeyTarget;
use crate::model::LaunchTarget;
use crate::model::Notice;
use crate::model::ScriptOutputMode;
use crate::model::SubView;
use crate::plugins::PluginHostRequest;
use rune::Key;
use rune::KeyEvent;
use rune::Tx;
use runecall_plugin_proto::manifest::CommandMode;
use runecall_plugin_proto::rpc::CommandIndexSyncParams;
use std::collections::HashMap;
use std::path::PathBuf;

impl AppState {
    pub fn start_recording_hotkey(&mut self, target: HotkeyTarget, tx: &mut Tx) {
        self.hotkeys.recording = Some(target);
        self.settings_ui.notice = Some(Notice::info(
            "Press a key combination (e.g. Ctrl+Shift+V), or Esc to cancel",
        ));
        // In the standalone Settings window the record button keeps focus and the app-level
        // key handler captures the chord. In the overlay fallback, capture on the query field.
        if !self.settings_ui.window_open {
            tx.focus("query", false);
        }
    }

    pub fn cancel_recording_hotkey(&mut self, tx: &mut Tx) {
        let target = self.hotkeys.recording.take();
        self.settings_ui.notice = None;
        if let Some(target) = target {
            self.restore_hotkey_focus(&target, tx);
        }
    }

    #[cfg(test)]
    pub fn clear_clipboard_hotkey(&mut self, tx: &mut Tx) {
        self.clear_recorded_hotkey(HotkeyTarget::Clipboard, tx);
    }

    pub fn clear_recorded_hotkey(&mut self, target: HotkeyTarget, tx: &mut Tx) {
        self.hotkeys.recording = None;
        match &target {
            HotkeyTarget::Main => {
                self.settings_ui.notice = Some(Notice::error("Toggle Runecall needs a hotkey"));
                self.restore_hotkey_focus(&target, tx);
                return;
            }
            HotkeyTarget::Clipboard => {
                if let Err(err) = self.host.set_hotkey(HotkeyTarget::Clipboard, "") {
                    self.settings_ui.notice = Some(Notice::error(err.to_string()));
                    self.restore_hotkey_focus(&target, tx);
                    return;
                }
                self.settings.clipboard_hotkey.clear();
                if let Some(err) = self.persist_settings() {
                    self.settings_ui.notice = Some(Notice::error(err));
                } else {
                    self.settings_ui.notice = Some(Notice::info("Clipboard hotkey disabled"));
                }
            }
            HotkeyTarget::Entry(id) => {
                let id = id.clone();
                if let Err(err) = self.host.set_hotkey(target.clone(), "") {
                    self.settings_ui.notice = Some(Notice::error(err.to_string()));
                    self.restore_hotkey_focus(&target, tx);
                    return;
                }
                self.hotkeys.registered.remove(&id);
                let owner = self.entry_hotkey_owner(&id);
                let name = self.update_entry_hotkey_value(&id, "");
                let result = match owner {
                    Some(
                        EntryHotkeyOwner::App | EntryHotkeyOwner::Plugin | EntryHotkeyOwner::Tool,
                    ) => self.persist_local_checked(),
                    _ => self.persist_library_catalog(),
                };
                if matches!(
                    owner,
                    Some(EntryHotkeyOwner::Plugin | EntryHotkeyOwner::Tool)
                ) {
                    self.sync_entry_hotkeys();
                }
                match result {
                    Err(err) => self.settings_ui.notice = Some(Notice::error(err)),
                    Ok(()) => {
                        self.settings_ui.notice = Some(Notice::info(match name {
                            Some(name) => format!("Hotkey cleared for {name}"),
                            None => "Hotkey cleared".to_owned(),
                        }));
                    }
                }
            }
        }
        self.restore_hotkey_focus(&target, tx);
    }

    pub(super) fn entry_hotkey_owner(&self, id: &str) -> Option<EntryHotkeyOwner> {
        if self.plugin_command_for_entry_id(id).is_some() {
            return Some(EntryHotkeyOwner::Plugin);
        }
        if id
            .strip_prefix("view:")
            .and_then(crate::model::tool_hotkey_scope)
            .is_some()
        {
            return Some(EntryHotkeyOwner::Tool);
        }
        if self.catalog.data.commands.iter().any(|c| c.id == id)
            || self.catalog.data.snippets.iter().any(|s| s.id == id)
        {
            return Some(EntryHotkeyOwner::Library);
        }
        if self.catalog.data.apps.iter().any(|app| app.id == id) {
            return Some(EntryHotkeyOwner::App);
        }
        None
    }

    /// Resolve `plugin:<plugin_id>:<command_id>` against discovered manifests.
    pub(super) fn plugin_command_for_entry_id(
        &self,
        id: &str,
    ) -> Option<(String, String, String, CommandMode)> {
        let rest = id.strip_prefix("plugin:")?;
        let (plugin_id, command_id) = rest.split_once(':')?;
        let plugin = self
            .plugins
            .installed
            .iter()
            .find(|plugin| plugin.manifest.id == plugin_id)?;
        let command = plugin
            .manifest
            .commands
            .iter()
            .find(|command| command.id == command_id)?;
        Some((
            plugin.manifest.id.clone(),
            command.id.clone(),
            command.title.clone(),
            command.mode,
        ))
    }

    pub(super) fn current_hotkey_for(&self, target: &HotkeyTarget) -> String {
        match target {
            HotkeyTarget::Main => self.settings.hotkey.clone(),
            HotkeyTarget::Clipboard => self.settings.clipboard_hotkey.clone(),
            HotkeyTarget::Entry(id) => {
                if let Some((plugin_id, command_id, _, _)) = self.plugin_command_for_entry_id(id)
                    && let Some(plugin) = self
                        .plugins
                        .installed
                        .iter()
                        .find(|plugin| plugin.manifest.id == plugin_id)
                    && let Some(command) = plugin
                        .manifest
                        .commands
                        .iter()
                        .find(|command| command.id == command_id)
                {
                    return crate::plugins::effective_plugin_hotkey(
                        &plugin_id,
                        command,
                        &self.local.plugin_hotkeys,
                    )
                    .unwrap_or_default();
                }
                if let Some(scope) = id
                    .strip_prefix("view:")
                    .and_then(crate::model::tool_hotkey_scope)
                {
                    return self
                        .local
                        .tool_hotkeys
                        .get(scope.key())
                        .cloned()
                        .unwrap_or_default();
                }
                self.catalog
                    .data
                    .commands
                    .iter()
                    .find(|c| &c.id == id)
                    .map(|c| c.hotkey.clone())
                    .or_else(|| {
                        self.catalog
                            .data
                            .snippets
                            .iter()
                            .find(|s| &s.id == id)
                            .map(|s| s.hotkey.clone())
                    })
                    .or_else(|| self.local.app_hotkeys.get(id).cloned())
                    .unwrap_or_default()
            }
        }
    }

    pub(super) fn update_entry_hotkey_value(&mut self, id: &str, hotkey: &str) -> Option<String> {
        if let Some((plugin_id, command_id, title, _)) = self.plugin_command_for_entry_id(id) {
            let key = format!("{plugin_id}:{command_id}");
            self.local
                .plugin_hotkeys
                .insert(key, hotkey.trim().to_owned());
            return Some(title);
        }
        if let Some(scope) = id
            .strip_prefix("view:")
            .and_then(crate::model::tool_hotkey_scope)
        {
            let name = scope.view_title().unwrap_or(scope.label()).to_owned();
            if hotkey.trim().is_empty() {
                self.local.tool_hotkeys.remove(scope.key());
            } else {
                self.local
                    .tool_hotkeys
                    .insert(scope.key().to_owned(), hotkey.trim().to_owned());
            }
            return Some(name);
        }
        if let Some(command) = self.catalog.data.commands.iter_mut().find(|c| c.id == id) {
            command.hotkey = hotkey.to_owned();
            return Some(command.name.clone());
        }
        if let Some(snippet) = self.catalog.data.snippets.iter_mut().find(|s| s.id == id) {
            snippet.hotkey = hotkey.to_owned();
            return Some(snippet.name.clone());
        }
        if let Some(app) = self.catalog.data.apps.iter().find(|app| app.id == id) {
            let name = app.name.clone();
            if hotkey.trim().is_empty() {
                self.local.app_hotkeys.remove(id);
            } else {
                self.local
                    .app_hotkeys
                    .insert(id.to_owned(), hotkey.trim().to_owned());
            }
            return Some(name);
        }
        None
    }

    pub(super) fn hotkey_conflict(&self, target: &HotkeyTarget, chord: &str) -> Option<String> {
        let matches = |existing: &str| {
            !existing.trim().is_empty() && existing.trim().eq_ignore_ascii_case(chord.trim())
        };
        if *target != HotkeyTarget::Main && matches(&self.settings.hotkey) {
            return Some("Already bound to Toggle Runecall".to_owned());
        }
        if *target != HotkeyTarget::Clipboard && matches(&self.settings.clipboard_hotkey) {
            return Some("Already bound to Clipboard History".to_owned());
        }
        for command in &self.catalog.data.commands {
            let same_target = matches!(target, HotkeyTarget::Entry(id) if id == &command.id);
            if !same_target && matches(&command.hotkey) {
                return Some(format!("Already bound to {}", command.name));
            }
        }
        for snippet in &self.catalog.data.snippets {
            let same_target = matches!(target, HotkeyTarget::Entry(id) if id == &snippet.id);
            if !same_target && matches(&snippet.hotkey) {
                return Some(format!("Already bound to {}", snippet.name));
            }
        }
        for (id, chord) in &self.local.app_hotkeys {
            let same_target = matches!(target, HotkeyTarget::Entry(target_id) if target_id == id);
            if !same_target && matches(chord) {
                let name = self
                    .catalog
                    .data
                    .apps
                    .iter()
                    .find(|app| &app.id == id)
                    .map(|app| app.name.clone())
                    .unwrap_or_else(|| id.clone());
                return Some(format!("Already bound to {name}"));
            }
        }
        for plugin in self.plugins.installed.iter().filter(|plugin| {
            crate::plugins::plugin_enabled(&plugin.manifest.id, &self.local.disabled_plugins)
        }) {
            for command in &plugin.manifest.commands {
                let Some(existing) = crate::plugins::effective_plugin_hotkey(
                    &plugin.manifest.id,
                    command,
                    &self.local.plugin_hotkeys,
                ) else {
                    continue;
                };
                let entry_id = crate::plugins::plugin_entry_id(&plugin.manifest.id, &command.id);
                let same_target =
                    matches!(target, HotkeyTarget::Entry(target_id) if target_id == &entry_id);
                if !same_target && matches(&existing) {
                    return Some(format!("Already bound to {}", command.title));
                }
            }
        }
        for (key, chord) in &self.local.tool_hotkeys {
            let Some(scope) = crate::model::tool_hotkey_scope(key) else {
                continue;
            };
            let entry_id = crate::plugins::view_entry_id(scope);
            let same_target =
                matches!(target, HotkeyTarget::Entry(target_id) if target_id == &entry_id);
            if !same_target && matches(chord) {
                let name = scope.view_title().unwrap_or(scope.label());
                return Some(format!("Already bound to {name}"));
            }
        }
        None
    }

    pub(super) fn apply_recorded_hotkey(&mut self, target: HotkeyTarget, chord: &str, tx: &mut Tx) {
        let current = self.current_hotkey_for(&target);
        if current.eq_ignore_ascii_case(chord) {
            self.hotkeys.recording = None;
            self.settings_ui.notice = None;
            self.restore_hotkey_focus(&target, tx);
            return;
        }
        if let Some(conflict) = self.hotkey_conflict(&target, chord) {
            self.settings_ui.notice = Some(Notice::error(format!(
                "{conflict} - try another combination"
            )));
            return;
        }
        if let Err(err) = self.host.set_hotkey(target.clone(), chord) {
            self.settings_ui.notice = Some(Notice::error(format!("{err} - {}", err.rebind_hint())));
            return;
        }
        self.hotkeys.recording = None;
        let label = crate::config::hotkey_label(chord);
        match &target {
            HotkeyTarget::Main => {
                self.settings.hotkey = chord.to_owned();
                self.hotkeys.label = label.clone();
                if let Some(err) = self.persist_settings() {
                    self.settings_ui.notice = Some(Notice::error(err));
                } else {
                    self.settings_ui.notice = Some(Notice::success(format!(
                        "Runecall hotkey updated to {label} (active now)"
                    )));
                }
            }
            HotkeyTarget::Clipboard => {
                self.settings.clipboard_hotkey = chord.to_owned();
                if let Some(err) = self.persist_settings() {
                    self.settings_ui.notice = Some(Notice::error(err));
                } else {
                    self.settings_ui.notice = Some(Notice::success(format!(
                        "Clipboard History hotkey updated to {label} (active now)"
                    )));
                }
            }
            HotkeyTarget::Entry(id) => {
                let id = id.clone();
                self.hotkeys.registered.insert(id.clone(), chord.to_owned());
                let owner = self.entry_hotkey_owner(&id);
                let name = self.update_entry_hotkey_value(&id, chord);
                let result = match owner {
                    Some(
                        EntryHotkeyOwner::App | EntryHotkeyOwner::Plugin | EntryHotkeyOwner::Tool,
                    ) => self.persist_local_checked(),
                    _ => self.persist_library_catalog(),
                };
                if matches!(
                    owner,
                    Some(EntryHotkeyOwner::Plugin | EntryHotkeyOwner::Tool)
                ) {
                    self.sync_entry_hotkeys();
                }
                match result {
                    Err(err) => self.settings_ui.notice = Some(Notice::error(err)),
                    Ok(()) => {
                        self.settings_ui.notice = Some(Notice::success(match name {
                            Some(name) => format!("{name} hotkey updated to {label} (active now)"),
                            None => format!("Hotkey updated to {label} (active now)"),
                        }));
                    }
                }
            }
        }
        self.restore_hotkey_focus(&target, tx);
    }

    pub(super) fn handle_hotkey_record_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(target) = self.hotkeys.recording.clone() else {
            return false;
        };
        if ev.key == Key::Escape {
            self.cancel_recording_hotkey(tx);
            return true;
        }
        let Some(chord) = shortcut_string_from_event(ev) else {
            self.settings_ui.notice = Some(Notice::info(if cfg!(target_os = "linux") {
                "Hold a modifier (Super, Alt, Ctrl, or Shift) with another key, or Esc to cancel"
            } else {
                "Hold a modifier (Win, Alt, Ctrl, or Shift) with another key, or Esc to cancel"
            }));
            return true;
        };
        self.apply_recorded_hotkey(target, &chord, tx);
        true
    }

    /// Reconcile custom command/snippet hotkeys from `commands.toml` and installed app hotkeys
    /// from local state with the host.
    pub fn sync_entry_hotkeys(&mut self) {
        let mut desired: Vec<(String, String, String)> = Vec::new();
        for command in &self.catalog.data.commands {
            if !command.hotkey.trim().is_empty() {
                desired.push((
                    command.id.clone(),
                    command.hotkey.trim().to_owned(),
                    command.name.clone(),
                ));
            }
        }
        for snippet in &self.catalog.data.snippets {
            if !snippet.hotkey.trim().is_empty() {
                desired.push((
                    snippet.id.clone(),
                    snippet.hotkey.trim().to_owned(),
                    snippet.name.clone(),
                ));
            }
        }
        for (id, chord) in &self.local.app_hotkeys {
            if chord.trim().is_empty() {
                continue;
            }
            if let Some(app) = self.catalog.data.apps.iter().find(|app| &app.id == id) {
                desired.push((app.id.clone(), chord.trim().to_owned(), app.name.clone()));
            }
        }
        for plugin in self.plugins.installed.iter().filter(|plugin| {
            crate::plugins::plugin_enabled(&plugin.manifest.id, &self.local.disabled_plugins)
        }) {
            for command in &plugin.manifest.commands {
                if let Some(chord) = crate::plugins::effective_plugin_hotkey(
                    &plugin.manifest.id,
                    command,
                    &self.local.plugin_hotkeys,
                ) {
                    desired.push((
                        crate::plugins::plugin_entry_id(&plugin.manifest.id, &command.id),
                        chord,
                        command.title.clone(),
                    ));
                }
            }
        }
        for (key, chord) in &self.local.tool_hotkeys {
            let Some(scope) = crate::model::tool_hotkey_scope(key) else {
                continue;
            };
            let chord = chord.trim();
            if chord.is_empty() {
                continue;
            }
            desired.push((
                crate::plugins::view_entry_id(scope),
                chord.to_owned(),
                scope.view_title().unwrap_or(scope.label()).to_owned(),
            ));
        }
        let norm = |chord: &str| chord.trim().to_ascii_lowercase();
        let mut owners: HashMap<String, String> = HashMap::new();
        if !self.settings.hotkey.trim().is_empty() {
            owners.insert(norm(&self.settings.hotkey), "Toggle Runecall".to_owned());
        }
        if !self.settings.clipboard_hotkey.trim().is_empty() {
            owners.insert(
                norm(&self.settings.clipboard_hotkey),
                "Clipboard History".to_owned(),
            );
        }
        let mut issues = Vec::new();
        let mut valid: HashMap<String, String> = HashMap::new();
        for (id, chord, name) in desired {
            if !crate::config::valid_hotkey_chord(&chord) {
                issues.push(format!("Hotkey for {name}: invalid shortcut `{chord}`"));
                continue;
            }
            let key = norm(&chord);
            if let Some(owner) = owners.get(&key) {
                issues.push(format!(
                    "Hotkey {} for {name} is already bound to {owner}",
                    crate::config::hotkey_label(&chord)
                ));
                continue;
            }
            owners.insert(key, name);
            valid.insert(id, chord);
        }
        let stale: Vec<String> = self
            .hotkeys
            .registered
            .keys()
            .filter(|id| !valid.contains_key(*id))
            .cloned()
            .collect();
        for id in stale {
            let _ = self.host.set_hotkey(HotkeyTarget::Entry(id.clone()), "");
            self.hotkeys.registered.remove(&id);
        }
        for (id, chord) in valid {
            if self
                .hotkeys
                .registered
                .get(&id)
                .is_some_and(|old| old.eq_ignore_ascii_case(&chord))
            {
                continue;
            }
            match self
                .host
                .set_hotkey(HotkeyTarget::Entry(id.clone()), &chord)
            {
                Ok(()) => {
                    self.hotkeys.registered.insert(id, chord);
                }
                Err(err) => issues.push(format!("Hotkey for {id}: {err}")),
            }
        }
        self.hotkeys.issues = issues;
    }

    pub(super) fn trigger_plugin_entry_hotkey(
        &mut self,
        plugin_id: &str,
        command_id: &str,
        tx: &mut Tx,
    ) {
        if !self.plugin_is_enabled(plugin_id) {
            return;
        }
        let Some(command) = self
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
            .cloned()
        else {
            return;
        };
        let same_view =
            self.overlays.subview == Some(SubView::Plugin)
                && self.plugins.view.as_ref().is_some_and(|view| {
                    view.plugin_id == plugin_id && view.command_id == command_id
                });
        if self.visible && same_view {
            self.hide(tx);
            return;
        }
        if !self.visible {
            self.show(tx);
        }
        match command.mode {
            CommandMode::View => {
                self.open_plugin_command(
                    plugin_id.to_owned(),
                    command_id.to_owned(),
                    command.title,
                    tx,
                );
            }
            CommandMode::NoView => {
                self.run_plugin_no_view(plugin_id.to_owned(), command_id.to_owned());
            }
            CommandMode::Index => {
                self.host
                    .plugin_request(PluginHostRequest::CommandIndexSync {
                        plugin_id: plugin_id.to_owned(),
                        params: CommandIndexSyncParams {
                            command_id: command_id.to_owned(),
                        },
                    });
            }
        }
    }

    pub(super) fn latest_clipboard_text(&self) -> String {
        self.clipboard
            .store
            .read()
            .entries
            .iter()
            .find(|clip| !clip.text.trim().is_empty() && clip.kind != crate::model::ClipKind::Image)
            .map(|clip| clip.text.clone())
            .unwrap_or_default()
    }

    pub(super) fn try_dispatch_plugin_chord(
        &mut self,
        chord: &str,
        status_bar_only: bool,
        tx: &mut Tx,
    ) -> bool {
        if !self.visible || self.overlays.subview != Some(SubView::Plugin) {
            return false;
        }
        let matched = self.plugins.view.as_ref().and_then(|view| {
            let status_action =
                view.status_bar
                    .as_ref()
                    .and_then(|bar| {
                        bar.actions.iter().find(|action| {
                            action.shortcut.as_deref().is_some_and(|shortcut| {
                                plugin_shortcut_matches_chord(shortcut, chord)
                            })
                        })
                    })
                    .map(|action| (action.clone(), view.selected_item_id()));
            if status_action.is_some() || status_bar_only {
                return status_action;
            }
            view.flattened_actions()
                .into_iter()
                .find(|row| {
                    row.action
                        .shortcut
                        .as_deref()
                        .is_some_and(|shortcut| plugin_shortcut_matches_chord(shortcut, chord))
                })
                .map(|row| (row.action, view.selected_item_id()))
        });
        if let Some((action, item_id)) = matched {
            self.execute_plugin_status_action(action, &item_id, tx);
            return true;
        }
        false
    }

    /// Run a command, quicklink, snippet, or installed app bound to a global hotkey.
    pub fn run_entry_hotkey(&mut self, entry_id: &str, tx: &mut Tx) {
        self.refresh_clock();
        if self.visible && self.overlays.subview == Some(SubView::Plugin) {
            let is_active_plugin_cmd = entry_id
                .strip_prefix("plugin:")
                .and_then(|rest| rest.split_once(':'))
                .is_some_and(|(plugin_id, command_id)| {
                    self.plugins.view.as_ref().is_some_and(|view| {
                        view.plugin_id == plugin_id && view.command_id == command_id
                    })
                });
            let chord = self.hotkeys.registered.get(entry_id).cloned();
            let is_summon_hotkey = entry_id.starts_with("plugin:") || entry_id.starts_with("view:");
            if !is_active_plugin_cmd {
                if let Some(chord) = chord.as_deref()
                    && self.try_dispatch_plugin_chord(chord, is_summon_hotkey, tx)
                {
                    return;
                }
                if !is_summon_hotkey {
                    // Swallow conflicting app/command/snippet hotkeys while inside a plugin view
                    // so they cannot launch external apps while the user is using plugin shortcuts.
                    return;
                }
            }
        }
        if let Some(rest) = entry_id.strip_prefix("plugin:")
            && let Some((plugin_id, command_id)) = rest.split_once(':')
        {
            self.trigger_plugin_entry_hotkey(plugin_id, command_id, tx);
            return;
        }
        if let Some(scope) = entry_id
            .strip_prefix("view:")
            .and_then(crate::model::tool_hotkey_scope)
        {
            if self.visible && self.search.scope == scope && self.overlays.subview.is_none() {
                self.hide(tx);
                return;
            }
            if !self.visible {
                self.show(tx);
            }
            self.enter_view(scope, "", tx);
            return;
        }
        if let Some(command) = self
            .catalog
            .data
            .commands
            .iter()
            .find(|command| command.id == entry_id)
            .cloned()
        {
            if let Some(pattern_str) = command_invocation_pattern(&command)
                && let Ok(pattern) = crate::quicklink::parse_pattern(pattern_str)
                && pattern.has_arguments()
            {
                if !self.visible {
                    self.show(tx);
                }
                let starter = format!("{} ", pattern.keyword);
                self.apply_query_prefix(&starter, tx);
                return;
            }
            let target = if let Some(link) = &command.quicklink {
                let pattern = crate::quicklink::parse_pattern(&link.pattern).ok();
                let clipboard = self.latest_clipboard_text();
                let expanded = crate::quicklink::expand_template(&link.url_template, |name| {
                    if name == "clipboard" {
                        Some(clipboard.clone())
                    } else {
                        pattern
                            .as_ref()
                            .and_then(|pattern| {
                                pattern
                                    .placeholders
                                    .iter()
                                    .position(|placeholder| placeholder == name)
                            })
                            .map(|_| String::new())
                    }
                })
                .unwrap_or_else(|_| link.url_template.clone());
                if matches!(command.target, LaunchTarget::App { .. }) {
                    LaunchTarget::App {
                        path: PathBuf::from(expanded),
                        args: Vec::new(),
                    }
                } else {
                    LaunchTarget::Url(expanded)
                }
            } else {
                command.target.clone()
            };
            if !self.visible
                && matches!(
                    target,
                    LaunchTarget::Script {
                        output: ScriptOutputMode::Panel,
                        ..
                    }
                )
            {
                self.show(tx);
            }
            self.run_action(
                command.id.clone(),
                Action::Launch {
                    name: command.name.clone(),
                    target,
                },
                tx,
            );
            return;
        }
        if let Some(snippet) = self
            .catalog
            .data
            .snippets
            .iter()
            .find(|snippet| snippet.id == entry_id)
            .cloned()
        {
            if let Some(pattern_str) = snippet_invocation_pattern(&snippet)
                && let Ok(pattern) = crate::quicklink::parse_pattern(pattern_str)
                && pattern.has_arguments()
            {
                if !self.visible {
                    self.show(tx);
                }
                let starter = format!("{} ", pattern.keyword);
                self.apply_query_prefix(&starter, tx);
                return;
            }
            self.run_action(
                snippet.id.clone(),
                Action::PasteSnippet {
                    id: snippet.id,
                    name: snippet.name,
                    text: snippet.text,
                },
                tx,
            );
            return;
        }
        if let Some(app) = self
            .catalog
            .data
            .apps
            .iter()
            .find(|app| app.id == entry_id)
            .cloned()
        {
            self.run_action(
                app.id.clone(),
                Action::Launch {
                    name: app.name.clone(),
                    target: app.launch_target(),
                },
                tx,
            );
        }
    }
}
