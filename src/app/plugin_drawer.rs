use super::AppState;
use super::ContextMenuState;
use super::ScrollFades;
use super::preview_line;
use crate::plugins::PluginHostRequest;
use rune::Tx;
use runecall_plugin_proto::rpc::ActionInvokedParams;
use runecall_plugin_proto::ui::ActionKind as PluginActionKind;

impl AppState {
    /// Stable identity of the top plugin view, used to detect navigation during drawer actions.
    pub(super) fn plugin_top_view_identity(&self) -> Option<(usize, String)> {
        use runecall_plugin_proto::ui::View;
        let view = self.plugins.view.as_ref()?;
        let entry = view.top()?;
        let (variant, id) = match &entry.view {
            View::List(v) => ("list", v.id.as_str()),
            View::Grid(v) => ("grid", v.id.as_str()),
            View::Detail(v) => ("detail", v.id.as_str()),
            View::Form(v) => ("form", v.id.as_str()),
        };
        Some((view.stack.len(), format!("{variant}:{id}")))
    }

    /// True when the plugin declared the `grid` capability during its
    /// handshake. Grid plugins reserve Right arrow for navigation
    /// plugin-wide, so the action drawer stays on Ctrl+K for them.
    pub(super) fn plugin_declares_grid(&self, plugin_id: &str) -> bool {
        self.plugins
            .capabilities
            .get(plugin_id)
            .is_some_and(|capabilities| {
                capabilities
                    .iter()
                    .any(|capability| capability == runecall_plugin_proto::capabilities::GRID)
            })
    }

    pub fn toggle_plugin_action_panel(&mut self, tx: &mut Tx) {
        if self
            .plugins
            .view
            .as_ref()
            .is_some_and(|view| view.action_panel_open)
        {
            self.close_plugin_action_panel(tx);
            return;
        }
        let inherited_return_focus = self.plugins.view.as_mut().and_then(|view| {
            if view.context_menu.take().is_some() {
                view.context_menu_scroll_fades = ScrollFades::default();
                view.context_menu_return_focus.take()
            } else {
                None
            }
        });
        let Some(view) = self.plugins.view.as_mut() else {
            return;
        };
        if view.flattened_actions().is_empty() {
            if let Some(key) = inherited_return_focus {
                self.restore_plugin_focus_key(&key, tx);
            }
            self.animate_if_enabled(tx);
            return;
        }
        let return_focus =
            inherited_return_focus.or_else(|| self.plugin_drawer_return_focus_key(tx));
        // Record the exact field for hide/show restoration before focus moves to the drawer.
        if let Some(key) = return_focus.as_deref()
            && let Some(index) = self.plugin_form_field_index_for_key(key)
            && let Some(entry) = self.plugins.view.as_mut().and_then(|view| view.top_mut())
        {
            entry.form_focus_index = index;
        }
        // Clear model focus flags so the drawer can take keyboard focus from bound inputs.
        self.search.query.focused = false;
        let Some(view) = self.plugins.view.as_mut() else {
            return;
        };
        for edit in view.form_edits.values_mut() {
            edit.focused = false;
        }
        view.action_panel_open = true;
        view.action_panel_index = 0;
        view.action_panel_return_focus = return_focus;
        tx.focus("plugin-action-drawer", false);
        self.animate_if_enabled(tx);
    }

    /// Open the floating right-click context menu for a plugin view or specific list/grid item.
    pub fn open_plugin_context_menu(
        &mut self,
        item_index: Option<usize>,
        x: f32,
        y: f32,
        tx: &mut Tx,
    ) -> bool {
        if self.overlays.modal.is_open()
            || self.overlays.subview != Some(crate::model::SubView::Plugin)
        {
            return false;
        }
        let selection_changed = {
            let Some(view) = self.plugins.view.as_mut() else {
                return false;
            };
            if view.pending_confirm.is_some() {
                return false;
            }
            if let Some(index) = item_index {
                let total = view.current_item_count();
                if index >= total {
                    return false;
                }
                let changed = if let Some(entry) = view.top_mut() {
                    let prev = entry.selected_index;
                    entry.selected_index = index;
                    if !entry.is_grid() {
                        entry.split_detail_focused = false;
                    }
                    if prev != index {
                        entry.split_detail_scroll.restart();
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if view.selected_is_load_more() {
                    view.context_menu = None;
                    view.context_menu_scroll_fades = ScrollFades::default();
                    view.context_menu_return_focus = None;
                    return false;
                }
                changed
            } else {
                false
            }
        };
        if selection_changed {
            tx.scroll_to_instant("plugin-split-detail-scroll", 0.0, 0.0);
            self.send_plugin_selection_changed();
            self.queue_plugin_view_artwork();
        }
        let Some(view) = self.plugins.view.as_mut() else {
            return false;
        };
        if view.flattened_actions().is_empty() {
            view.context_menu = None;
            view.context_menu_scroll_fades = ScrollFades::default();
            view.context_menu_return_focus = None;
            return false;
        }
        let inherited_return_focus = if view.action_panel_open {
            view.action_panel_open = false;
            view.action_panel_index = 0;
            view.action_panel_scroll_fades = ScrollFades::default();
            view.action_panel_return_focus.take()
        } else {
            view.context_menu_return_focus.take()
        };
        let return_focus =
            inherited_return_focus.or_else(|| self.plugin_drawer_return_focus_key(tx));
        if let Some(key) = return_focus.as_deref()
            && let Some(index) = self.plugin_form_field_index_for_key(key)
            && let Some(entry) = self.plugins.view.as_mut().and_then(|view| view.top_mut())
        {
            entry.form_focus_index = index;
        }
        self.search.query.focused = false;
        let Some(view) = self.plugins.view.as_mut() else {
            return false;
        };
        for edit in view.form_edits.values_mut() {
            edit.focused = false;
        }
        view.context_menu = Some(ContextMenuState { x, y, selected: 0 });
        view.context_menu_scroll_fades = ScrollFades::default();
        view.context_menu_return_focus = return_focus;
        tx.focus("plugin-context-menu", false);
        self.animate_if_enabled(tx);
        true
    }

    pub fn close_plugin_context_menu(&mut self, tx: &mut Tx) {
        let Some(view) = self.plugins.view.as_mut() else {
            return;
        };
        if view.context_menu.take().is_none() {
            return;
        }
        view.context_menu_scroll_fades = ScrollFades::default();
        let return_focus = view.context_menu_return_focus.take();
        if let Some(key) = return_focus {
            self.restore_plugin_focus_key(&key, tx);
        }
        self.animate_if_enabled(tx);
    }

    pub fn hover_plugin_context_menu(&mut self, index: usize) {
        let Some(view) = self.plugins.view.as_mut() else {
            return;
        };
        let count = view.flattened_actions().len();
        if let Some(menu) = view.context_menu.as_mut()
            && index < count
            && menu.selected != index
        {
            menu.selected = index;
        }
    }

    pub(super) fn move_plugin_context_menu(&mut self, delta: isize, tx: &mut Tx) {
        let Some(view) = self.plugins.view.as_mut() else {
            return;
        };
        let count = view.flattened_actions().len();
        if count == 0 {
            return;
        }
        let Some(menu) = view.context_menu.as_mut() else {
            return;
        };
        menu.selected = (menu.selected as isize + delta).rem_euclid(count as isize) as usize;
        tx.scroll_into_view(format!("plugin-ctx-{}", menu.selected));
    }

    pub(super) fn set_plugin_context_menu_selected(&mut self, index: usize, tx: &mut Tx) {
        let Some(view) = self.plugins.view.as_mut() else {
            return;
        };
        let count = view.flattened_actions().len();
        if count == 0 {
            return;
        }
        let Some(menu) = view.context_menu.as_mut() else {
            return;
        };
        menu.selected = index.min(count - 1);
        tx.scroll_into_view(format!("plugin-ctx-{}", menu.selected));
    }

    pub fn activate_plugin_context_menu_index(&mut self, index: usize, tx: &mut Tx) {
        if let Some(view) = self.plugins.view.as_mut()
            && let Some(menu) = view.context_menu.as_mut()
        {
            menu.selected = index;
        }
        self.activate_plugin_context_menu(tx);
    }

    pub(super) fn activate_plugin_context_menu(&mut self, tx: &mut Tx) {
        let (action, item_id, return_focus) = {
            let Some(view) = self.plugins.view.as_mut() else {
                return;
            };
            let Some(menu) = view.context_menu.take() else {
                return;
            };
            let rows = view.flattened_actions();
            let Some(row) = rows.get(menu.selected.min(rows.len().saturating_sub(1))) else {
                view.context_menu_scroll_fades = ScrollFades::default();
                view.context_menu_return_focus = None;
                return;
            };
            let action = row.action.clone();
            let item_id = view.selected_item_id();
            view.context_menu_scroll_fades = ScrollFades::default();
            let return_focus = view.context_menu_return_focus.take();
            (action, item_id, return_focus)
        };
        self.run_selected_plugin_action(action, item_id, return_focus, tx);
    }

    pub fn update_plugin_context_menu_scroll(&mut self, offset: f32, max: f32) -> bool {
        let max = max.max(0.0);
        let offset = offset.clamp(0.0, max);
        let Some(view) = self.plugins.view.as_mut() else {
            return false;
        };
        let next = ScrollFades {
            top: offset > 4.0,
            bottom: max - offset > 4.0,
        };
        if view.context_menu_scroll_fades == next {
            return false;
        }
        view.context_menu_scroll_fades = next;
        true
    }

    pub(super) fn close_plugin_action_panel(&mut self, tx: &mut Tx) {
        let return_focus = self.plugins.view.as_mut().and_then(|view| {
            view.action_panel_open = false;
            view.action_panel_index = 0;
            view.action_panel_return_focus.take()
        });
        if let Some(key) = return_focus {
            self.restore_plugin_focus_key(&key, tx);
        }
        self.animate_if_enabled(tx);
    }

    pub(super) fn move_plugin_action_panel(&mut self, delta: isize, tx: &mut Tx) {
        let Some(view) = self.plugins.view.as_mut() else {
            return;
        };
        let count = view.flattened_actions().len();
        if count == 0 {
            view.action_panel_index = 0;
            return;
        }
        let next = (view.action_panel_index as isize + delta).clamp(0, count as isize - 1);
        view.action_panel_index = next as usize;
        tx.scroll_into_view(format!("plugin-action-{}", view.action_panel_index));
    }

    pub(super) fn activate_plugin_drawer(&mut self, tx: &mut Tx) {
        let (action, item_id, return_focus) = {
            let Some(view) = self.plugins.view.as_mut() else {
                return;
            };
            let rows = view.flattened_actions();
            let Some(row) = rows.get(view.action_panel_index.min(rows.len().saturating_sub(1)))
            else {
                return;
            };
            let action = row.action.clone();
            let item_id = view.selected_item_id();
            view.action_panel_open = false;
            view.action_panel_index = 0;
            view.action_panel_scroll_fades = ScrollFades::default();
            let return_focus = view.action_panel_return_focus.take();
            (action, item_id, return_focus)
        };
        self.run_selected_plugin_action(action, item_id, return_focus, tx);
    }

    fn run_selected_plugin_action(
        &mut self,
        action: runecall_plugin_proto::ui::Action,
        item_id: String,
        return_focus: Option<String>,
        tx: &mut Tx,
    ) {
        let before_identity = self.plugin_top_view_identity();
        self.animate_if_enabled(tx);
        if let Some(view) = self.plugins.view.as_mut() {
            view.action_took_focus = false;
        }
        self.execute_plugin_action(action, &item_id, tx);
        // Restore the pre-drawer focus only when the action left the view unchanged and
        // did not run its own focus handling (for example form validation errors);
        // navigation actions run their own focus handling on the new view.
        let action_took_focus = self
            .plugins
            .view
            .as_mut()
            .is_some_and(|view| std::mem::take(&mut view.action_took_focus));
        if !action_took_focus
            && self.plugin_top_view_identity() == before_identity
            && let Some(key) = return_focus
        {
            self.restore_plugin_focus_key(&key, tx);
        }
    }

    pub(crate) fn cancel_plugin_confirm(&mut self, tx: &mut Tx) {
        if let Some(view) = self.plugins.view.as_mut() {
            view.pending_confirm = None;
        }
        self.animate_if_enabled(tx);
    }

    pub(crate) fn confirm_plugin_confirm(&mut self, tx: &mut Tx) {
        let Some(pending) = self
            .plugins
            .view
            .as_mut()
            .and_then(|view| view.pending_confirm.take())
        else {
            return;
        };
        self.perform_plugin_action(pending.action, &pending.item_id, tx);
    }

    pub(crate) fn execute_plugin_action(
        &mut self,
        action: runecall_plugin_proto::ui::Action,
        item_id: &str,
        tx: &mut Tx,
    ) {
        let gated = self
            .plugins
            .view
            .as_mut()
            .is_some_and(|view| view.gate_action(item_id, &action));
        if gated {
            return;
        }
        self.perform_plugin_action(action, item_id, tx);
    }

    pub(crate) fn execute_plugin_status_action(
        &mut self,
        action: runecall_plugin_proto::ui::Action,
        item_id: &str,
        tx: &mut Tx,
    ) {
        if matches!(action.kind, PluginActionKind::Callback { .. })
            && let Some(view) = self.plugins.view.as_mut()
        {
            view.pending_status_action_id = Some(action.id.clone());
        }
        self.execute_plugin_action(action, item_id, tx);
    }

    pub(super) fn perform_plugin_action(
        &mut self,
        action: runecall_plugin_proto::ui::Action,
        item_id: &str,
        tx: &mut Tx,
    ) {
        match action.kind {
            PluginActionKind::Callback { payload } => {
                let pending_status = self
                    .plugins
                    .view
                    .as_ref()
                    .and_then(|view| view.pending_status_action_id.clone());
                let Some((plugin_id, command_id, view_id, session_id, generation)) =
                    self.bump_plugin_generation()
                else {
                    return;
                };
                if let Some(view) = self.plugins.view.as_mut() {
                    view.loading = true;
                    view.pending_status_action_id = pending_status;
                }
                self.sync_plugin_status_ticker();
                self.animate_if_enabled(tx);
                self.host
                    .plugin_request(PluginHostRequest::EventActionInvoked {
                        plugin_id,
                        session_id,
                        generation,
                        params: ActionInvokedParams {
                            command_id,
                            view_id,
                            item_id: item_id.to_owned(),
                            action_id: action.id,
                            payload,
                        },
                    });
            }
            PluginActionKind::OpenUri { uri } => {
                let plugin_id = self
                    .plugins
                    .view
                    .as_ref()
                    .map(|view| view.plugin_id.clone())
                    .unwrap_or_default();
                self.open_plugin_uri_for(&plugin_id, &uri, tx);
            }
            PluginActionKind::CopyText { text, conceal } => {
                let plugin_id = self
                    .plugins
                    .view
                    .as_ref()
                    .map(|view| view.plugin_id.clone())
                    .unwrap_or_default();
                if !self.check_plugin_clipboard_allowed(&plugin_id) {
                    self.plugin_toast_error("Clipboard access is not allowed by this plugin.", tx);
                    return;
                }
                let result = if conceal {
                    self.host.copy_text_concealed(&text)
                } else {
                    self.host.copy_text(&text)
                };
                match result {
                    Ok(()) => {
                        if conceal {
                            self.plugin_toast_success("Copied privately", None, tx);
                        } else {
                            self.plugin_toast_success("Copied", Some(preview_line(&text, 48)), tx);
                        }
                    }
                    Err(error) => {
                        self.plugin_toast_error(format!("Could not copy: {error}"), tx);
                    }
                }
            }
            PluginActionKind::PasteText { text } => {
                let plugin_id = self
                    .plugins
                    .view
                    .as_ref()
                    .map(|view| view.plugin_id.clone())
                    .unwrap_or_default();
                if !self.check_plugin_clipboard_allowed(&plugin_id) {
                    self.plugin_toast_error("Clipboard access is not allowed by this plugin.", tx);
                    return;
                }
                self.paste_external_text(&text, tx);
            }
            PluginActionKind::Pop => self.pop_plugin_level(tx),
            PluginActionKind::PopToRoot => self.pop_plugin_to_root(tx),
            PluginActionKind::ToggleDetail => {
                if let Some(view) = self.plugins.view.as_mut()
                    && let Some(entry) = view.top_mut()
                {
                    entry.showing_detail = !entry.showing_detail;
                }
                self.animate_if_enabled(tx);
                self.queue_plugin_view_artwork();
            }
            PluginActionKind::SubmitForm => self.submit_plugin_form(tx),
        }
    }
}
