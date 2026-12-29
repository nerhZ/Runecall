use super::*;

impl AppState {
    pub fn refresh_runtime_counts(&mut self) {
        self.catalog.window_count = self.catalog.windows.len();
        self.clipboard.count = self.clipboard.store.len();
    }

    // ---- Search -----------------------------------------------------------------------------

    /// Recompute results. Uses the background worker when one is attached; otherwise immediate.
    pub fn recompute(&mut self, reset_selection: bool) {
        if self.search_service.is_some() && !self.visible {
            // Hidden state does not need result rows until the next summon, which computes sync.
            self.pending_reset = reset_selection;
            return;
        }
        self.refresh_clock();
        self.refresh_brightness_for_query();
        self.refresh_system_status_for_query();
        self.refresh_audio_for_query();
        self.refresh_media_for_query();
        self.files.browser.active = self.path_browse_dir().is_some();
        if self.search_service.is_none() {
            self.recompute_sync(reset_selection);
            return;
        }
        self.request_async(reset_selection);
    }

    /// Synchronous recompute for picker tab/category switches: the offline emoji/emoticon
    /// catalogues are cheap to filter, and computing inline lets the switch land as one instant
    /// commit (tab, geometry, and results together) instead of an async worker commit that would
    /// crossfade the wholesale result replacement.
    pub(crate) fn recompute_sync(&mut self, reset_selection: bool) {
        self.refresh_clock();
        self.refresh_brightness_for_query();
        self.refresh_system_status_for_query();
        self.refresh_audio_for_query();
        self.refresh_media_for_query();
        self.files.browser.active = self.path_browse_dir().is_some();
        self.search_generation = self.search_generation.wrapping_add(1);
        self.search_pending = false;
        if reset_selection {
            // Mirror request_async's reset bookkeeping: a reset recompute drops any pending
            // selection/restore state left behind by an interrupted async search, so a later
            // non-reset recompute cannot resurrect a stale row id.
            self.pending_selection = None;
            self.pending_reset = false;
        }
        self.reset_search_status();
        let snapshot = self.build_snapshot();
        let output = search_snapshot(&snapshot, &self.query.text, self.scope);
        self.apply_search_output(output, reset_selection, true, &snapshot);
    }

    pub(super) fn request_async(&mut self, reset_selection: bool) {
        let snapshot = self.build_snapshot();
        let preserve_reset = reset_selection || (self.search_pending && self.pending_reset);
        let previous_id = if preserve_reset {
            None
        } else {
            self.pending_selection
                .clone()
                .or_else(|| self.results.get(self.selected).map(|row| row.id.clone()))
        };
        self.search_generation = self.search_generation.wrapping_add(1);
        let generation = self.search_generation;
        self.pending_reset = preserve_reset;
        self.pending_selection = previous_id;
        if preserve_reset {
            self.selected = 0;
        }
        self.search_pending = true;
        self.begin_search_status();
        if let Some(service) = &self.search_service {
            service.request(SearchRequest {
                generation,
                snapshot,
                query: self.query.text.clone(),
                scope: self.scope,
            });
        }
    }

    pub(super) fn file_search_status_applicable(&self) -> bool {
        self.visible
            && self.settings.file_search
            && ((self.scope == Scope::Files && !self.query.text.trim().is_empty())
                || (self.scope == Scope::All
                    && crate::file_index::has_explicit_file_prefix(&self.query.text)))
    }

    pub(super) fn reset_search_status(&mut self) {
        self.search_status_visible = false;
        self.search_pending_since = None;
        self.search_status_shown_at = None;
        self.search_status_hide_at = None;
    }

    pub(super) fn begin_search_status(&mut self) {
        if !self.file_search_status_applicable() {
            self.reset_search_status();
            return;
        }
        let now = Instant::now();
        self.search_status_hide_at = None;
        if self.search_status_visible {
            // Keep the pill continuously visible across rapid consecutive searches and renew the
            // minimum visible window from the latest keystroke.
            self.search_pending_since = None;
            self.search_status_shown_at = Some(now);
        } else {
            self.search_pending_since = Some(now);
        }
    }

    /// Called from the header's wake marker when pending/visible search status needs a timer.
    pub fn schedule_search_status_wake(&mut self, tx: &mut Tx) {
        if !self.file_search_status_applicable() {
            return;
        }
        let now = Instant::now();
        if self.search_pending && !self.search_status_visible {
            if let Some(since) = self.search_pending_since {
                let deadline = since + SEARCH_STATUS_DELAY;
                let wait = deadline.saturating_duration_since(now);
                tx.wake_after(if wait.is_zero() {
                    Duration::from_millis(1)
                } else {
                    wait
                });
            }
        } else if !self.search_pending
            && self.search_status_visible
            && let Some(deadline) = self.search_status_hide_at
        {
            let wait = deadline.saturating_duration_since(now);
            if !wait.is_zero() {
                tx.wake_after(wait);
            }
        }
    }

    pub(super) fn finish_search_status(&mut self, tx: &mut Tx) {
        self.search_pending_since = None;
        if !self.search_status_visible {
            return;
        }
        let now = Instant::now();
        let shown = self.search_status_shown_at.unwrap_or(now);
        let deadline = shown + SEARCH_STATUS_MIN_VISIBLE;
        if now >= deadline {
            self.reset_search_status();
        } else {
            self.search_status_hide_at = Some(deadline);
            tx.wake_after(deadline - now);
        }
    }

    /// Debounce the file-search pill so fast searches never flash; once shown, keep it visible
    /// for a minimum window. Returns true when visibility changed and the view must rebuild.
    pub fn poll_search_status(&mut self, tx: &mut Tx) -> bool {
        let now = Instant::now();
        if !self.file_search_status_applicable() {
            let changed = self.search_status_visible;
            self.reset_search_status();
            return changed;
        }
        if self.search_pending {
            self.search_status_hide_at = None;
            if !self.search_status_visible {
                let since = *self.search_pending_since.get_or_insert(now);
                let deadline = since + SEARCH_STATUS_DELAY;
                if now >= deadline {
                    self.search_status_visible = true;
                    self.search_status_shown_at = Some(now);
                    self.search_pending_since = None;
                    return true;
                }
                tx.wake_after(deadline - now);
            }
        } else if self.search_status_visible {
            let shown = self.search_status_shown_at.unwrap_or(now);
            let deadline = shown + SEARCH_STATUS_MIN_VISIBLE;
            if now >= deadline {
                self.reset_search_status();
                return true;
            }
            self.search_status_hide_at = Some(deadline);
            tx.wake_after(deadline - now);
        } else {
            self.search_pending_since = None;
        }
        false
    }

    pub(crate) fn animate_if_enabled(&self, tx: &mut Tx) {
        if self.settings.reduced_motion {
            tx.instant();
        } else {
            tx.animated();
        }
    }

    /// Called on the UI thread when the search worker finishes a generation.
    pub fn finish_search(
        &mut self,
        generation: u64,
        output: SearchOutput,
        snapshot: Arc<SearchSnapshot>,
        tx: &mut Tx,
    ) {
        if generation != self.search_generation {
            return; // stale result
        }
        self.animate_if_enabled(tx);
        let reset = self.pending_reset;
        let panel_was_open = self.panel_open;
        self.apply_search_output(output, reset, true, &snapshot);
        self.finish_search_status(tx);
        if panel_was_open && !self.panel_open {
            tx.focus("query", false);
        }
    }

    pub(super) fn apply_search_output(
        &mut self,
        output: SearchOutput,
        reset_selection: bool,
        from_snapshot: bool,
        snapshot: &Arc<SearchSnapshot>,
    ) {
        let keep_id = if reset_selection {
            None
        } else {
            self.pending_selection.take()
        };
        if from_snapshot {
            // The output matches this snapshot; if the cache is still marked dirty, keep it for
            // the next request only when nothing changed in between.
            if self.snapshot_dirty && self.search_snapshot.is_some() {
                // Leave dirty flag untouched: a newer state change requires a fresh snapshot.
            } else {
                self.search_snapshot = Some(Arc::clone(snapshot));
            }
        }
        self.search_pending = false;
        self.results = output.rows;
        self.eval.calc_error = output.calc_error;
        self.rebuild_entries();
        self.clipboard.count = self.clipboard.store.len();
        self.catalog.window_count = self.catalog.windows.len();
        self.selected = if reset_selection {
            0
        } else {
            keep_id
                .and_then(|id| self.results.iter().position(|row| row.id == id))
                .unwrap_or(self.selected)
        };
        if self.selected >= self.results.len() {
            self.selected = self.results.len().saturating_sub(1);
        }
        self.refresh_panel_actions();
        self.auto_close_panel_if_empty();
    }

    pub(super) fn rebuild_entries(&mut self) {
        self.entries.clear();
        self.show_sections = self.scope == Scope::All
            && !self.results.is_empty()
            && !(self.results.len() == 1 && self.results[0].section == Section::Top)
            && self.subview.is_none();
        let mut last: Option<Section> = None;
        for (row_index, row) in self.results.iter().enumerate() {
            if self.show_sections && last != Some(row.section) {
                self.entries.push(ListEntry::Header {
                    section: row.section,
                });
                last = Some(row.section);
            }
            self.entries.push(ListEntry::Row(row_index));
        }
    }

    /// Key for the virtualised row element that holds `row_index`, used with `scroll_into_view`.
    pub fn anchor_key(&self, row_index: usize) -> String {
        self.entries
            .iter()
            .position(|entry| *entry == ListEntry::Row(row_index))
            .map(|i| format!("list-{i}"))
            .unwrap_or_else(|| format!("list-{row_index}"))
    }

    /// Enter a first-class view from the root dashboard, consuming the prefix keyword and
    /// starting the view with `filter` as its query.
    pub fn enter_view(&mut self, scope: Scope, filter: &str, tx: &mut Tx) {
        if scope != Scope::All {
            self.record_usage(&format!("view:{}", scope.key()));
        }
        let len = filter.len();
        self.query = TextEdit::new(filter);
        self.query.focused = true;
        self.query.anchor = len;
        self.query.focus = len;
        if self.scope != scope {
            self.set_scope(scope, tx);
            return;
        }
        self.reset_panel_state();
        self.abort_script_view();
        if self.plugins.view.is_some() {
            self.plugins.view = None;
        }
        self.subview = None;
        self.tab_switch_anim = true;
        self.selected = 0;
        self.notice = None;
        self.files.browser.multi_selected.clear();
        self.files.browser.back.clear();
        self.files.browser.forward.clear();
        self.settings_ui.library.mode = LibAddMode::None;
        self.cancel_capture_operations();
        self.reset_file_preview();
        self.reset_list_scroll();
        self.reset_preview_scroll();
        self.invalidate_snapshot();
        self.maybe_schedule_live_eval();
        self.recompute(true);
        tx.scroll_to_instant("results-scroll", 0.0, 0.0);
        if scope == Scope::Emoji {
            tx.scroll_to_instant("emoji-scroll", 0.0, 0.0);
        }
        tx.focus("query", false);
    }

    /// Leave a view for the empty root dashboard (Esc or the header breadcrumb).
    pub fn back_to_all(&mut self, tx: &mut Tx) {
        self.query = TextEdit::new("");
        self.query.focused = true;
        self.set_scope(Scope::All, tx);
    }

    pub fn on_query_changed(&mut self, tx: &mut Tx) {
        self.animate_if_enabled(tx);
        if self.subview == Some(SubView::Plugin) && !self.modal.is_open() {
            self.on_plugin_query_changed(tx);
            return;
        }
        if self.scope == Scope::All
            && self.subview.is_none()
            && !self.modal.is_open()
            && let Some((scope, rest)) =
                crate::model::route_view_prefix(&self.query.text, &self.local.view_keywords)
        {
            let rest = rest.to_owned();
            self.enter_view(scope, &rest, tx);
            return;
        }
        if self.scope == Scope::All
            && self.subview.is_none()
            && !self.modal.is_open()
            && let Some((plugin_id, command_id, title, query)) =
                self.plugin_command_for_prefix(&self.query.text)
        {
            self.open_plugin_command_with_query(plugin_id, command_id, title, query, tx);
            return;
        }
        self.notice = None;
        self.panel_open = false;
        self.panel_selected = 0;
        self.panel_filter = TextEdit::new("");
        self.emoji_menu = None;
        self.reset_panel_scroll();
        self.abort_script_view();
        self.subview = None;
        self.tab_switch_anim = false;
        self.hotkeys.recording = None;
        self.files.browser.multi_selected.clear();
        self.files.browser.back.clear();
        self.files.browser.forward.clear();
        self.reset_list_scroll();
        self.reset_preview_scroll();
        self.maybe_schedule_live_eval();
        self.recompute(true);
        tx.scroll_to_instant("results-scroll", 0.0, 0.0);
        if self.scope == Scope::Emoji {
            tx.scroll_to_instant("emoji-scroll", 0.0, 0.0);
        }
    }

    /// Typing while focus sits on a non-text subview control closes the subview and resumes
    /// searching, preserving the launcher's type-to-search behaviour.
    pub(super) fn close_subview_for_query_edit(&mut self, tx: &mut Tx) -> bool {
        if self.subview.is_none()
            || self.modal.is_open()
            || self.panel_open
            || self.hotkeys.recording.is_some()
        {
            return false;
        }
        self.close_subview(tx);
        self.query.focused = true;
        let len = self.query.text.len();
        self.query.anchor = self.query.anchor.min(len);
        self.query.focus = self.query.focus.min(len);
        true
    }

    pub fn type_to_search_from_subview(&mut self, text: &str, tx: &mut Tx) -> bool {
        if !self.close_subview_for_query_edit(tx) {
            return false;
        }
        self.query.insert(text);
        self.on_query_changed(tx);
        tx.focus("query", false);
        true
    }

    /// Backspace/Delete on a non-text subview control closes the subview and edits the query.
    pub fn edit_query_from_subview(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !self.close_subview_for_query_edit(tx) {
            return false;
        }
        let _ = self.query.key(ev, None);
        self.on_query_changed(tx);
        tx.focus("query", false);
        true
    }

    pub fn selected_row(&self) -> Option<&ResultRow> {
        self.results.get(self.selected)
    }
}
