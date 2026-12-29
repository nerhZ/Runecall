use super::*;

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
        self.scroll.panel.reset();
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
                view.pending_confirm = None;
            }
        } else {
            self.plugins.view = None;
            self.overlays.subview = None;
            self.plugins.artwork.clear();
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
        self.scroll.panel.reset();
        self.abort_script_view();
        self.plugins.view = None;
        self.overlays.subview = None;
        self.plugins.artwork.clear();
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
}
