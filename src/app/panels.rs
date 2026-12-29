use super::*;

impl AppState {
    pub fn open_panel(&mut self, tx: &mut Tx) -> bool {
        if self.search.scope == Scope::Emoji
            || self.overlays.modal.is_open()
            || self.overlays.subview.is_some()
            || self.selected_row().is_none()
        {
            return false;
        }
        self.search.emoji_menu = None;
        self.search.emoji_menu_index = 0;
        self.overlays.panel_filter = TextEdit::new("");
        self.overlays.panel_filter.focused = true;
        self.scroll.panel.reset();
        self.refresh_panel_actions();
        if self.overlays.panel_actions.is_empty() {
            return false;
        }
        self.overlays.panel_open = true;
        self.overlays.panel_selected = 0;
        self.overlays.notice = None;
        self.search.query.focused = false;
        tx.focus("panel-filter", false);
        true
    }

    pub(super) fn reset_panel_state(&mut self) {
        self.overlays.panel_open = false;
        self.overlays.panel_selected = 0;
        self.overlays.panel_filter = TextEdit::new("");
        self.search.emoji_menu = None;
        self.scroll.panel.reset();
        self.refresh_panel_actions();
    }

    pub(super) fn auto_close_panel_if_empty(&mut self) -> bool {
        if self.overlays.panel_open && self.selected_row().is_none() {
            self.reset_panel_state();
            self.search.query.focused = true;
            true
        } else {
            false
        }
    }

    pub(super) fn reset_panel_for_action(&mut self, tx: &mut Tx) {
        self.reset_panel_state();
        self.search.query.focused = true;
        tx.focus("query", false);
    }

    pub fn close_panel(&mut self, tx: &mut Tx) {
        self.reset_panel_for_action(tx);
        self.recompute(false);
    }

    pub fn on_panel_filter_changed(&mut self, tx: &mut Tx) {
        if !self.overlays.panel_open {
            return;
        }
        self.animate_if_enabled(tx);
        self.refresh_panel_actions();
        self.scroll.panel.reset();
        tx.scroll_to_instant("panel-scroll", 0.0, 0.0);
    }

    pub(super) fn panel_action_matches(&self, action: PanelAction, filter: &str) -> bool {
        let haystack = format!(
            "{} {}",
            self.panel_label(action).to_lowercase(),
            action.keywords()
        );
        filter
            .split_whitespace()
            .all(|token| haystack.contains(token))
    }

    pub(super) fn build_panel_actions(&self) -> Vec<PanelAction> {
        let actions = self
            .selected_row()
            .map(|row| self.panel_actions_for(row))
            .unwrap_or_default();
        if !self.overlays.panel_open {
            return actions;
        }
        let filter = self.overlays.panel_filter.text.trim().to_lowercase();
        if filter.is_empty() {
            return actions;
        }
        actions
            .into_iter()
            .filter(|action| self.panel_action_matches(*action, &filter))
            .collect()
    }

    pub(crate) fn refresh_panel_actions(&mut self) {
        let previous = if self.overlays.panel_open {
            self.overlays
                .panel_actions
                .get(self.overlays.panel_selected)
                .copied()
        } else {
            None
        };
        self.overlays.panel_actions = self.build_panel_actions();
        if self.overlays.panel_open {
            self.overlays.panel_selected = previous
                .and_then(|action| {
                    self.overlays
                        .panel_actions
                        .iter()
                        .position(|a| *a == action)
                })
                .unwrap_or(0);
        } else {
            self.overlays.panel_selected = 0;
        }
        self.sync_file_preview();
        self.sync_visible_icons();
        self.sync_clip_assets();
    }

    pub(super) fn sync_file_preview(&mut self) {
        let path = if self.overlays.subview.is_some() {
            None
        } else {
            self.selected_row().and_then(|row| match &row.action {
                Action::OpenFile { path } | Action::BrowseFolder { path } => Some(path.clone()),
                _ => None,
            })
        };
        if path == self.files.preview.path {
            return;
        }
        self.files.preview.path = path.clone();
        self.files.preview.generation = self.files.preview.generation.wrapping_add(1);
        self.files.preview.current = None;
        if let Some(path) = path {
            let generation = self.files.preview.generation;
            self.host
                .load_file_preview(FilePreviewRequest { generation, path });
        }
    }

    pub fn reset_file_preview(&mut self) {
        self.files.preview.generation = self.files.preview.generation.wrapping_add(1);
        self.files.preview.path = None;
        self.files.preview.current = None;
    }

    /// Completion hook from the preview worker; stale generations are discarded.
    pub fn finish_file_preview(
        &mut self,
        generation: u64,
        preview: crate::file_preview::FilePreview,
    ) {
        if generation != self.files.preview.generation {
            return;
        }
        if self
            .files
            .preview
            .path
            .as_deref()
            .is_some_and(|path| crate::path_browse::same_path(path, &preview.path))
        {
            self.files.preview.current = Some(preview);
        }
    }

    pub(crate) fn selected_preview_path(&self) -> Option<PathBuf> {
        self.selected_row().and_then(|row| match &row.action {
            Action::OpenFile { path } | Action::BrowseFolder { path } => Some(path.clone()),
            _ => None,
        })
    }

    pub fn can_open_preview_window(&self) -> bool {
        self.overlays.modal == Modal::None
            && self.overlays.subview.is_none()
            && !self.files.preview_window.open
            && self.selected_preview_path().is_some()
    }

    /// Open the detached preview window for the selected file or folder.
    pub fn open_preview_window(&mut self) {
        if self.files.preview_window.open {
            if let Some(handle) = &self.files.preview_window.handle {
                handle.focus();
            }
            return;
        }
        if !self.can_open_preview_window() {
            return;
        }
        let Some(handle) = self.files.preview_window.handle.clone() else {
            return;
        };
        self.sync_file_preview();
        self.files.preview_window.open = true;
        self.files.preview_window.wrap = true;
        self.files.preview_window.scroll_offset = 0.0;
        self.files.preview_window.scroll_max = 0.0;
        self.files.preview_window.scroll_pending_reset = true;
        self.place_preview_on_launcher_monitor(&handle);
        handle.open();
        handle.focus();
    }

    /// Reset the preview scroll from the preview window's own transaction once it becomes visible.
    pub fn poll_preview_window(&mut self, tx: &mut Tx) {
        if self.files.preview_window.open && self.files.preview_window.scroll_pending_reset {
            self.files.preview_window.scroll_pending_reset = false;
            tx.scroll_to_instant("preview-window-scroll", 0.0, 0.0);
        }
    }

    pub fn close_preview_window(&mut self, tx: &mut Tx) {
        let was_open = self.files.preview_window.open;
        self.files.preview_window.open = false;
        if was_open {
            self.focused_once = true;
            tx.focus_window(crate::file_preview_window::MAIN_WINDOW_KEY);
        }
        if tx.window_key() == Some(crate::file_preview_window::KEY) {
            tx.close_window();
        } else if let Some(handle) = &self.files.preview_window.handle {
            handle.close();
        }
    }

    pub fn preview_window_closed(&mut self, tx: &mut Tx) {
        let was_open = self.files.preview_window.open;
        self.files.preview_window.open = false;
        if was_open {
            self.focused_once = true;
            tx.focus_window(crate::file_preview_window::MAIN_WINDOW_KEY);
        }
    }

    pub(super) fn dismiss_preview_window(&mut self) {
        if self.files.preview_window.open {
            self.files.preview_window.open = false;
            if let Some(handle) = &self.files.preview_window.handle {
                handle.close();
            }
        }
        self.files.preview_window.scroll_offset = 0.0;
        self.files.preview_window.scroll_max = 0.0;
        self.files.preview_window.scroll_viewport = 0.0;
        self.files.preview_window.scroll_pending_reset = false;
    }

    pub(super) fn place_preview_on_launcher_monitor(&mut self, handle: &rune::WindowHandle) {
        let Some(monitor) = self.host.launcher_monitor() else {
            return;
        };
        let monitor_scale = if monitor.scale.is_finite() && monitor.scale > 0.0 {
            monitor.scale
        } else {
            1.0
        };
        let frame = crate::file_preview_window::frame_on_monitor(monitor);
        let has_native_window = handle.outer_size().is_some();
        let logical_scale = if monitor.logical_coordinates {
            monitor_scale
        } else if has_native_window {
            handle
                .placement()
                .map(|placement| placement.scale)
                .filter(|scale| scale.is_finite() && *scale > 0.0)
                .unwrap_or(monitor_scale)
        } else {
            monitor_scale
        };
        let target_size = if has_native_window {
            frame.size
        } else {
            frame.content_size
        };
        handle.set_outer_frame(
            (
                frame.position.0 as f64 / logical_scale,
                frame.position.1 as f64 / logical_scale,
            ),
            (
                target_size.0 as f32 / logical_scale as f32,
                target_size.1 as f32 / logical_scale as f32,
            ),
        );
    }

    pub fn handle_preview_window_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !self.files.preview_window.open {
            return false;
        }
        if ev.key == Key::Escape
            || (!(ev.mods.ctrl || ev.mods.cmd || ev.mods.alt || ev.mods.shift)
                && matches!(&ev.key, Key::Text(text) if text == " "))
        {
            self.close_preview_window(tx);
            return true;
        }
        if (ev.mods.ctrl || ev.mods.cmd)
            && !ev.mods.shift
            && !ev.mods.alt
            && ctrl_char(ev).is_some_and(|ch| ch.eq_ignore_ascii_case(&'y'))
        {
            self.files.preview_window.wrap = !self.files.preview_window.wrap;
            self.files.preview_window.scroll_offset = 0.0;
            tx.scroll_to_instant("preview-window-scroll", 0.0, 0.0);
            return true;
        }
        if ev.mods.ctrl || ev.mods.cmd || ev.mods.alt || ev.mods.shift {
            return false;
        }
        let page = (self.files.preview_window.scroll_viewport * 0.8).max(120.0);
        let delta = match ev.key {
            Key::Down => Some(56.0),
            Key::Up => Some(-56.0),
            Key::PageDown => Some(page),
            Key::PageUp => Some(-page),
            Key::Home => Some(-self.files.preview_window.scroll_max),
            Key::End => Some(self.files.preview_window.scroll_max),
            _ => None,
        };
        let Some(delta) = delta else {
            return false;
        };
        let target = (self.files.preview_window.scroll_offset + delta)
            .clamp(0.0, self.files.preview_window.scroll_max.max(0.0));
        self.files.preview_window.scroll_offset = target;
        tx.scroll_to("preview-window-scroll", 0.0, target);
        true
    }

    pub fn update_preview_window_scroll(&mut self, offset: f32, max: f32, viewport: f32) {
        self.files.preview_window.scroll_offset = offset.max(0.0);
        self.files.preview_window.scroll_max = max.max(0.0);
        self.files.preview_window.scroll_viewport = viewport.max(0.0);
    }

    pub(super) fn app_row_is_uninstallable(&self, id: &str) -> bool {
        self.catalog
            .data
            .apps
            .iter()
            .find(|app| app.id == id)
            .is_some_and(|app| app.tier != crate::model::AppTier::Noise)
    }
}
