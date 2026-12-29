use super::*;

impl AppState {
    pub fn invalidate_snapshot(&mut self) {
        self.search.snapshot_dirty = true;
        let mut cache = self
            .catalog
            .managed_lists_cache
            .write()
            .unwrap_or_else(|err| err.into_inner());
        cache.aliases = None;
        cache.items = None;
    }

    pub(super) fn search_options(&self) -> SearchOptions {
        SearchOptions {
            include_noise: self.settings.include_start_menu_noise,
            web_fallback: self.settings.web_fallback,
            run_command_fallback: self.settings.run_command_fallback,
        }
    }

    pub(super) fn build_snapshot(&mut self) -> Arc<SearchSnapshot> {
        if !self.search.snapshot_dirty
            && let Some(snapshot) = &self.search.snapshot
        {
            return Arc::clone(snapshot);
        }
        let clips = self.clipboard.store.read().entries.clone();
        #[cfg(test)]
        {
            self.search.snapshot_builds += 1;
        }
        let enabled_plugins: Vec<DiscoveredPlugin> = self.enabled_plugins();
        let plugin_indices: HashMap<_, _> = self
            .plugins
            .indices
            .iter()
            .filter(|(plugin_id, _)| {
                crate::plugins::plugin_enabled(plugin_id, &self.local.disabled_plugins)
            })
            .map(|(plugin_id, entries)| (plugin_id.clone(), entries.clone()))
            .collect();
        let snapshot = Arc::new(SearchSnapshot {
            catalog: self.catalog.data.clone(),
            windows: self.catalog.windows.clone(),
            clipboard: clips,
            usage: self.usage.clone(),
            paused: self.clipboard.paused,
            now: self.now,
            max_rows: MAX_ROWS,
            pinned: self.local.pinned.clone(),
            hidden: self.local.hidden.clone(),
            aliases: self.local.aliases.clone(),
            clip_filter: self.search.clip_filter,
            eval_history: self.eval.history.entries.clone(),
            currency: self.eval.currency.clone(),
            eval_config: self.settings.evaluation.clone(),
            locale: self.eval.locale.clone(),
            live_eval: self.eval.live.clone(),
            options: self.search_options(),
            files: Arc::clone(&self.files.index.entries),
            timers: self.timers.data.clone(),
            brightness: self.system.brightness.clone(),
            system_status: self.system.status.clone(),
            audio: self.system.audio.clone(),
            media: self.system.media.clone(),
            paste_stack: self.local.paste_stack.clone(),
            emoji_tab: self.search.emoji_tab,
            emoji_category: self.search.emoji_category,
            emoticon_category: self.search.emoticon_category,
            emoji_skin_tone: self.local.emoji_skin_tone,
            view_keywords: self.local.view_keywords.clone(),
            plugin_keywords: self.local.plugin_keywords.clone(),
            plugins: enabled_plugins,
            plugin_indices,
        });
        self.search.snapshot = Some(Arc::clone(&snapshot));
        self.search.snapshot_dirty = false;
        snapshot
    }

    pub(super) fn cancel_inflight_live_eval(&mut self) {
        self.eval.live_generation = self.eval.live_generation.wrapping_add(1);
        if let Some(service) = &self.eval.live_service {
            service.cancel(self.eval.live_generation);
        }
        if self.eval.live.is_some() || self.eval.live_intent.is_some() {
            self.invalidate_snapshot();
        }
        self.eval.live_intent_active =
            crate::eval::live::detect_intent(&self.search.query.text, &self.settings.evaluation)
                .is_some();
        self.eval.live = None;
        self.eval.live_intent = None;
    }

    pub(super) fn cancel_capture_operations(&mut self) {
        self.overlays.screen_ocr_generation = self.overlays.screen_ocr_generation.wrapping_add(1);
        self.overlays.color_pick_generation = self.overlays.color_pick_generation.wrapping_add(1);
        self.overlays.screen_ocr = None;
    }

    pub(super) fn release_render_caches(&mut self) {
        self.catalog.icons.clear();
        self.catalog.icon_order.clear();
        self.catalog.icon_pending.clear();
        self.catalog.icon_failed.clear();
        self.clipboard.thumbs.clear();
        self.clipboard.preview = None;
        self.clipboard.image_pending.clear();
        self.clipboard.image_failed.clear();
        self.clipboard.thumb_order.clear();
        self.clipboard.asset_generation = self.clipboard.asset_generation.wrapping_add(1);
        self.host
            .cancel_clipboard_images(self.clipboard.asset_generation);
        self.search.snapshot = None;
        self.search.snapshot_dirty = true;
    }

    pub(super) fn reset_transient_state(&mut self) {
        self.cancel_inflight_live_eval();
        self.cancel_capture_operations();
        self.reset_file_preview();
        // Save Image belongs to the launcher even while Settings stays open underneath.
        self.overlays.save_draft = TextEdit::new("");
        self.overlays.save_error = None;
        if self.settings_ui.window_open {
            // Keep Applications icons and Settings-owned drafts/modals alive while the launcher
            // briefly appears over the open Settings window.
            self.clipboard.thumbs.clear();
            self.clipboard.preview = None;
            self.clipboard.image_pending.clear();
            self.clipboard.image_failed.clear();
            self.clipboard.thumb_order.clear();
            self.clipboard.asset_generation = self.clipboard.asset_generation.wrapping_add(1);
            self.host
                .cancel_clipboard_images(self.clipboard.asset_generation);
            self.search.snapshot = None;
            self.search.snapshot_dirty = true;
            return;
        }
        self.release_render_caches();
        self.settings_ui.library.mode = LibAddMode::None;
        self.settings_ui.library.name = TextEdit::new("");
        self.settings_ui.library.target = TextEdit::new("");
        self.settings_ui.library.extra = TextEdit::new("");
        self.overlays.backup_draft = TextEdit::new("");
        self.overlays.backup_error = None;
    }

    /// Prepare state for a fresh summon: clear the query, reset overlays, reload runtime
    /// snapshots, and focus the search field when shown.
    pub fn prepare_for_open(&mut self, tx: &mut Tx) {
        self.refresh_clock();
        self.dismiss_preview_window();
        self.reset_transient_state();
        self.visible = true;
        self.entered = false;
        self.focused_once = false;
        self.visible_signal.store(true, Ordering::Release);
        self.activate_aero_backdrop(tx);
        let preserve_form = self.plugin_form_preserved_across_hide();
        self.search.query = TextEdit::new("");
        self.eval.live_intent_active = false;
        self.search.query.focused = !preserve_form;
        self.search.scope = Scope::All;
        self.search.emoji_tab = crate::emoji::EmojiTab::Emoji;
        self.search.emoji_category =
            crate::emoji::EmojiCategory::from_index(usize::from(self.local.emoji_category));
        self.search.emoticon_category = crate::kaomoji::EmoticonCategory::All;
        self.search.emoji_menu = None;
        self.search.emoji_menu_index = 0;
        self.search.clip_filter = ClipFilter::All;
        self.search.selected = 0;
        if !self.modal_preserved_across_hide() {
            self.overlays.modal = Modal::None;
            self.settings_ui.modal_in_settings = false;
        }
        self.overlays.notice = None;
        self.overlays.panel_open = false;
        self.overlays.panel_selected = 0;
        self.overlays.panel_filter = TextEdit::new("");
        self.reset_panel_scroll();
        self.abort_script_view();
        if !preserve_form {
            self.overlays.subview = None;
        }
        self.eval.calc_error = None;
        self.eval.live = None;
        self.eval.live_intent = None;
        self.weather.search_generation = self.weather.search_generation.wrapping_add(1);
        self.weather.city_query = TextEdit::new("");
        self.weather.search_results.clear();
        self.weather.search_selected = 0;
        self.weather.search_pending = false;
        self.weather.search_error = None;
        self.weather.return_query.clear();
        self.weather.error = None;
        self.weather.hero_prev = None;
        self.weather.hero_seen = None;
        self.files.browser.multi_selected.clear();
        self.files.browser.back.clear();
        self.files.browser.forward.clear();
        self.overlays.create_error = None;
        self.reset_list_scroll();
        self.reset_preview_scroll();
        self.reload_commands_if_changed();
        self.reload_plugins();
        if let Some(dir) = self.paths.clipboard.as_deref().and_then(|p| p.parent()) {
            let cache = dir.join("currency.json");
            if self.eval.currency.is_stale(self.now) {
                self.host.refresh_currency(cache, self.now, false);
            }
        }
        self.catalog.windows = self.host.list_windows();
        // Enforce retention on each summon; pinned entries are exempt.
        self.clipboard.store.set_pinned(&self.local.pinned);
        let before_prune = self.clipboard.store.len();
        self.clipboard
            .store
            .prune_with_pins(self.now, &self.local.pinned);
        if self.clipboard.store.len() != before_prune {
            self.host.clipboard_command(ClipboardCommand::Persist);
        }
        self.ensure_clipboard_ocr();
        self.invalidate_snapshot();
        self.refresh_runtime_counts();
        self.sync_timer_worker();
        self.sync_plugin_status_ticker();
        self.schedule_live_eval(false);
        // Summon is latency-sensitive: compute the initial state synchronously, then switch to
        // the background worker for typing. Bump generation so any in-flight worker result from
        // before hide/reopen is discarded.
        self.recompute_sync(true);
        self.maybe_show_onboarding(tx);
        if !matches!(self.overlays.modal, Modal::Onboarding) {
            if preserve_form {
                let focus_idx = self
                    .plugins
                    .view
                    .as_ref()
                    .and_then(|view| view.top())
                    .map(|entry| entry.form_focus_index)
                    .unwrap_or(0);
                self.focus_plugin_form_field_when_shown(focus_idx, tx);
            } else {
                self.maybe_show_patch_notes(tx);
            }
        }
    }
}
