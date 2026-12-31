use super::AppState;
use super::LibAddMode;
use crate::model::ClipFilter;
use crate::model::Modal;
use crate::model::Notice;
use crate::model::Scope;
use crate::platform::ClipboardCommand;
use crate::plugins::PluginHostRequest;
use rune::TextEdit;
use rune::Tx;
use std::sync::atomic::Ordering;

impl AppState {
    pub fn show(&mut self, tx: &mut Tx) {
        if self.visible {
            return;
        }
        self.prepare_for_open(tx);
        self.host.set_visible(true, tx);
        if !self.host.queue_entrance() {
            self.entered = true;
        }
    }

    pub fn hide(&mut self, tx: &mut Tx) {
        self.dismiss_preview_window();
        if self.timers.data.active_count() > 0 {
            self.persist_timers();
        }
        self.host.flush_file_index_cache();
        self.reset_transient_state();
        self.visible = false;
        self.entered = false;
        self.focused_once = false;
        self.visible_signal.store(false, Ordering::Release);
        self.sync_timer_worker();
        self.sync_plugin_status_ticker();
        self.search.generation = self.search.generation.wrapping_add(1);
        self.search.pending = false;
        self.reset_search_status();
        if !self.modal_preserved_across_hide() {
            self.overlays.modal = Modal::None;
            self.settings_ui.modal_in_settings = false;
        }
        self.overlays.notice = None;
        if !self.settings_ui.window_open {
            self.hotkeys.recording = None;
        }
        self.overlays.panel_open = false;
        self.overlays.panel_filter = TextEdit::new("");
        self.overlays.context_menu = None;
        self.scroll.panel.reset();
        self.scroll.context_menu.reset();
        let preserve_form = self.plugin_form_preserved_across_hide();
        self.abort_script_view();
        if preserve_form {
            // Track the exact edited field so re-show restores it, not just the first field.
            if let Some(index) = self.focused_plugin_form_field_index()
                && let Some(entry) = self.plugins.view.as_mut().and_then(|view| view.top_mut())
            {
                entry.form_focus_index = index;
            }
            if let Some(view) = self.plugins.view.as_mut() {
                view.action_panel_open = false;
                view.action_panel_index = 0;
                view.action_panel_return_focus = None;
                view.context_menu = None;
                view.context_menu_scroll_fades = crate::app::ScrollFades::default();
                view.context_menu_return_focus = None;
                view.pending_confirm = None;
            }
        } else {
            self.retain_active_plugin_view();
            self.overlays.subview = None;
            self.plugins.artwork.clear();
            self.plugins.artwork_sizes.clear();
            self.plugins.artwork_bytes = 0;
            self.plugins.artwork_order.clear();
            self.plugins.artwork_pending.clear();
            self.plugins.artwork_failed.clear();
            self.plugins.artwork_generation = self.plugins.artwork_generation.wrapping_add(1);
            self.host
                .cancel_plugin_artwork(self.plugins.artwork_generation);
            self.host.plugin_request(PluginHostRequest::ReapIdle);
        }
        self.search.tab_switch_anim = false;
        self.files.browser.multi_selected.clear();
        self.files.browser.back.clear();
        self.files.browser.forward.clear();
        self.overlays.create_error = None;
        self.scroll.list.reset();
        self.scroll.preview.reset();
        self.overlays.panel_actions.clear();
        self.catalog.windows.clear();
        self.appearance.aero.reset();
        self.host.set_visible(false, tx);
    }

    pub fn toggle(&mut self, tx: &mut Tx) {
        if self.visible {
            if matches!(self.overlays.modal, Modal::Onboarding) {
                self.onboarding.hotkey_ok = true;
                self.invalidate_snapshot();
                return;
            }
            self.hide(tx);
        } else {
            self.show(tx);
        }
    }

    /// Global shortcut dedicated to Clipboard History: open straight into Clipboard scope, or
    /// hide if already showing Clipboard History.
    pub fn toggle_clipboard_scope(&mut self, tx: &mut Tx) {
        if self.visible && self.search.scope == Scope::Clipboard {
            self.hide(tx);
        } else if self.visible {
            self.set_scope(Scope::Clipboard, tx);
        } else {
            self.prepare_for_open(tx);
            self.search.scope = Scope::Clipboard;
            self.recompute_sync(true);
            self.host.set_visible(true, tx);
            if !self.host.queue_entrance() {
                self.entered = true;
            }
        }
    }

    /// Window focus callback: auto-dismiss once the panel has actually held focus and then loses
    /// it. The `focused_once` latch avoids racing the initial show.
    pub fn on_window_focus(&mut self, focused: bool, tx: &mut Tx) {
        if focused {
            if self.visible {
                self.focused_once = true;
                self.ensure_auto_weather(false);
            }
        } else if self.visible
            && self.focused_once
            && self.settings.close_on_focus_loss
            && !self.plugins.oauth_in_flight
            && !self.files.preview_window.open
        {
            self.hide(tx);
        }
    }

    /// Called by the host when the panel has committed its first shown frame.
    #[cfg(test)]
    pub fn begin_entrance(&mut self) {
        self.entered = true;
    }

    /// The OS closed our window (for example Alt+F4). The app keeps running in the tray, so
    /// clear in-window state and let the next summon recreate the retained window.
    pub fn handle_window_closed(&mut self) {
        self.dismiss_preview_window();
        if self.timers.data.active_count() > 0 {
            self.persist_timers();
        }
        self.host.flush_file_index_cache();
        self.reset_transient_state();
        self.visible = false;
        self.entered = false;
        self.focused_once = false;
        if !self.modal_preserved_across_hide() {
            self.overlays.modal = Modal::None;
            self.settings_ui.modal_in_settings = false;
        }
        self.overlays.notice = None;
        if !self.settings_ui.window_open {
            self.hotkeys.recording = None;
        }
        self.overlays.panel_open = false;
        self.overlays.panel_filter = TextEdit::new("");
        self.overlays.context_menu = None;
        self.scroll.panel.reset();
        self.scroll.context_menu.reset();
        self.abort_script_view();
        self.retain_active_plugin_view();
        self.overlays.subview = None;
        self.plugins.artwork.clear();
        self.plugins.artwork_sizes.clear();
        self.plugins.artwork_bytes = 0;
        self.plugins.artwork_order.clear();
        self.plugins.artwork_pending.clear();
        self.plugins.artwork_failed.clear();
        self.plugins.artwork_generation = self.plugins.artwork_generation.wrapping_add(1);
        self.host
            .cancel_plugin_artwork(self.plugins.artwork_generation);
        self.search.tab_switch_anim = false;
        self.files.browser.multi_selected.clear();
        self.files.browser.back.clear();
        self.files.browser.forward.clear();
        self.overlays.create_error = None;
        self.scroll.list.reset();
        self.scroll.preview.reset();
        self.overlays.panel_actions.clear();
        self.catalog.windows.clear();
        self.search.generation = self.search.generation.wrapping_add(1);
        self.search.pending = false;
        self.visible_signal.store(false, Ordering::Release);
        self.appearance.aero.reset();
        self.sync_timer_worker();
    }
    pub fn quit_application(&mut self) {
        self.flush_timer_persist();
        self.flush_settings_window_placement();
        self.settings_ui.suppress_launcher_return = true;
        self.host.quit();
    }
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
            crate::view::clear_markdown_cache();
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
        self.overlays.context_menu = None;
        self.scroll.panel.reset();
        self.scroll.context_menu.reset();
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
        self.scroll.list.reset();
        self.scroll.preview.reset();
        self.reload_commands_if_changed();
        self.reload_plugins_if_changed();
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
        self.invalidate_snapshot_volatile();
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
        crate::view::clear_markdown_cache();
    }
}
