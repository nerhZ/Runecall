use super::*;

impl AppState {
    pub fn refresh_clock(&mut self) {
        if !self.freeze_clock {
            let now = now_unix();
            if now != self.now {
                self.now = now;
                self.invalidate_snapshot();
            }
        }
    }

    /// Advance running timers to the current wall clock, unless the clock is frozen for tests.
    pub(super) fn tick_timers(&mut self, tx: &mut Tx) {
        if self.freeze_clock {
            return;
        }
        let now = now_unix();
        if now != self.now {
            self.now = now;
            self.invalidate_snapshot();
        }
        let elapsed = now.saturating_sub(self.timers.last_tick);
        self.timers.last_tick = now;
        self.advance_timers(elapsed, tx);
    }

    /// Called once per second by the real host (or manually in tests). Advances running
    /// timers/stopwatch and emits completion notifications.
    pub fn on_background_tick(&mut self, tx: &mut Tx) {
        self.tick_timers(tx);
        self.sync_timer_worker();
    }

    /// Known items for the Hidden & Pinned manager: (id, label, pinned, hidden).
    pub fn managed_items(&self) -> ManagedItemList {
        if let Some(cached) = self
            .catalog
            .managed_lists_cache
            .read()
            .unwrap_or_else(|err| err.into_inner())
            .items
            .as_ref()
        {
            return Arc::clone(cached);
        }
        let mut out: Vec<(String, String, bool, bool)> = Vec::new();
        let mut emitted: HashSet<String> = HashSet::new();
        let mut push = |id: String, label: String| {
            if emitted.insert(id.clone()) {
                let pinned = self.local.is_pinned(&id);
                let hidden = self.local.is_hidden(&id);
                out.push((id, label, pinned, hidden));
            }
        };
        for app in &self.catalog.data.apps {
            if self.local.is_pinned(&app.id) || self.local.is_hidden(&app.id) {
                push(app.id.clone(), app.name.clone());
            }
        }
        for command in &self.catalog.data.commands {
            if self.local.is_pinned(&command.id) || self.local.is_hidden(&command.id) {
                push(command.id.clone(), command.name.clone());
            }
        }
        for snippet in &self.catalog.data.snippets {
            if self.local.is_pinned(&snippet.id) || self.local.is_hidden(&snippet.id) {
                push(snippet.id.clone(), snippet.name.clone());
            }
        }
        for clip in &self.clipboard.store.read().entries {
            if self.local.is_pinned(&clip.id) || self.local.is_hidden(&clip.id) {
                push(clip.id.clone(), clip.collapsed(48));
            }
        }
        for window in &self.catalog.windows {
            let id = window.id();
            if self.local.is_pinned(&id) || self.local.is_hidden(&id) {
                push(id, window.title.clone());
            }
        }
        // Pinned/hidden indexed files are few; derive their labels from their IDs instead of
        // scanning every entry in the 20k-file index on each render.
        for id in self.local.pinned.iter().chain(self.local.hidden.iter()) {
            if let Some(path) = id.strip_prefix("file:") {
                let label = Path::new(path)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(path)
                    .to_owned();
                push(id.clone(), label);
            } else if let Some(item) = id.strip_prefix("emoji:").and_then(crate::emoji::item_by_id)
            {
                push(id.clone(), format!("{} {}", item.ch, item.name));
            }
        }
        drop(push);
        // Include any orphaned IDs (e.g., deleted/renamed items or closed windows) so users can
        // always unhide/unpin them.
        for id in self.local.pinned.iter().chain(self.local.hidden.iter()) {
            if !emitted.contains(id) {
                let pinned = self.local.is_pinned(id);
                let hidden = self.local.is_hidden(id);
                emitted.insert(id.clone());
                out.push((id.clone(), id.clone(), pinned, hidden));
            }
        }
        let items = Arc::new(out);
        let mut cache = self
            .catalog
            .managed_lists_cache
            .write()
            .unwrap_or_else(|err| err.into_inner());
        if let Some(existing) = &cache.items {
            Arc::clone(existing)
        } else {
            cache.items = Some(Arc::clone(&items));
            items
        }
    }

    /// Unhide/unpin an item from the Hidden & Pinned manager.
    pub fn unhide_item(&mut self, id: &str, tx: &mut Tx) {
        if self.local.hidden.iter().any(|h| h == id) {
            self.local.toggle_hidden(id);
            self.persist_local();
            self.invalidate_snapshot();
            self.recompute(false);
            self.set_notice_for_tx(Some(Notice::success("Visible in results again")), tx);
        }
    }

    pub fn unpin_item(&mut self, id: &str, tx: &mut Tx) {
        if self.local.pinned.iter().any(|p| p == id) {
            self.local.toggle_pin(id);
            self.clipboard.store.set_pinned(&self.local.pinned);
            self.persist_local();
            self.invalidate_snapshot();
            self.recompute(false);
            self.set_notice_for_tx(Some(Notice::info("Unpinned")), tx);
        }
    }

    // ---- Clipboard controls ------------------------------------------------------------------

    pub fn toggle_clipboard(&mut self, tx: &mut Tx) {
        let next = !self.clipboard.paused;
        let save_error = self.apply_clipboard_pause(next);
        self.overlays.notice = Some(match save_error {
            Some(err) => Notice::error(format!(
                "Clipboard state changed, but saving config.toml failed: {err}"
            )),
            None => Notice::success(if next {
                "Clipboard history paused"
            } else {
                "Clipboard history resumed"
            }),
        });
        self.recompute(false);
        if self.overlays.subview.is_none() {
            tx.focus("query", false);
        }
    }

    /// Tray toggle (kept for tests): update the menu and state without opening the panel.
    #[cfg(test)]
    pub fn tray_toggle_clipboard(&mut self, tx: &mut Tx) {
        if self.visible {
            self.toggle_clipboard(tx);
            return;
        }
        let _ = self.apply_clipboard_pause(!self.clipboard.paused);
    }

    pub(super) fn apply_clipboard_pause(&mut self, paused: bool) -> Option<String> {
        self.clipboard.paused = paused;
        self.settings.clipboard_history = !paused;
        self.paused_signal.store(paused, Ordering::SeqCst);
        self.host.clipboard_command(if paused {
            ClipboardCommand::Persist
        } else {
            ClipboardCommand::Resume
        });
        let error = self.persist_settings();
        self.host.sync_tray(paused);
        self.invalidate_snapshot();
        error
    }

    pub(super) fn persist_settings(&mut self) -> Option<String> {
        let path = self.paths.settings.clone()?;
        // Re-read config.toml when it exists so toggling clipboard pause never overwrites an
        // invalid file or clobbers edits made since startup (e.g., hotkey / file_search_roots).
        let mut to_save = if path.exists() {
            let mut parse_issues = Vec::new();
            let loaded = crate::config::load_settings(&path, &mut parse_issues);
            if !parse_issues.is_empty() {
                return Some(format!(
                    "config.toml has errors and was left untouched ({})",
                    parse_issues[0]
                ));
            }
            loaded
        } else {
            let mut copy = self.settings.clone();
            copy.hotkey = self.hotkeys.label.clone();
            copy
        };
        to_save.hotkey = self.settings.hotkey.clone();
        to_save.clipboard_hotkey = self.settings.clipboard_hotkey.clone();
        to_save.clipboard_history = !self.clipboard.paused;
        to_save.include_start_menu_noise = self.settings.include_start_menu_noise;
        to_save.web_fallback = self.settings.web_fallback;
        to_save.run_command_fallback = self.settings.run_command_fallback;
        to_save.close_on_focus_loss = self.settings.close_on_focus_loss;
        to_save.reduced_motion = self.settings.reduced_motion;
        to_save.auto_update = self.settings.auto_update;
        to_save.auto_update_plugins = self.settings.auto_update_plugins;
        to_save.theme = self.settings.theme.clone();
        to_save.panel_opacity = self.settings.panel_opacity;
        to_save.font_scale = self.settings.font_scale;
        to_save.acrylic_material = self.settings.acrylic_material;
        to_save.file_search = self.settings.file_search;
        to_save.file_search_index_drives = self.settings.file_search_index_drives;
        to_save.file_search_disabled_drives = self.settings.file_search_disabled_drives.clone();
        to_save.file_search_specific_folders = self.settings.file_search_specific_folders;
        to_save.file_search_roots = self.settings.file_search_roots.clone();
        to_save.file_search_include_system = self.settings.file_search_include_system;
        to_save.file_search_excludes = self.settings.file_search_excludes.clone();
        to_save.ocr_images = self.settings.ocr_images;
        to_save.evaluation = self.settings.evaluation.clone();
        crate::config::save_settings(&path, &to_save).err()
    }

    /// Tray "Clear clipboard history…" (kept for tests).
    #[cfg(test)]
    pub fn tray_clear_clipboard(&mut self, tx: &mut Tx) {
        if !self.visible {
            self.show(tx);
        }
        self.set_scope(Scope::Clipboard, tx);
        self.open_clear_modal(tx);
    }
}
