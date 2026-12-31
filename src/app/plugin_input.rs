use super::AppState;
use super::ScrollFades;
use super::ctrl_char;
use super::is_text_edit_shortcut;
use super::plugin_shortcut_matches;
use crate::model::SubView;
use crate::plugins::PluginHostRequest;
use crate::plugins::ui_state::PluginViewState;
use rune::Key;
use rune::KeyEvent;
use rune::TextEdit;
use rune::Tx;
use runecall_plugin_proto::rpc::SearchChangedParams;

impl AppState {
    pub fn exit_plugin_view(&mut self, tx: &mut Tx) {
        if self.plugins.view.is_none() && self.overlays.subview != Some(SubView::Plugin) {
            return;
        }
        if let Some(view) = self.plugins.view.take() {
            self.plugins
                .retained_views
                .remove(&(view.plugin_id, view.command_id));
        }
        self.sync_plugin_status_ticker();
        self.search.query = TextEdit::new("");
        self.search.query.focused = true;
        self.invalidate_snapshot();
        if self.overlays.subview == Some(SubView::Plugin) {
            self.close_subview(tx);
        } else {
            tx.focus("query", false);
        }
    }

    // ---- Plugin UI helpers used by the native Rune view --------------------------------

    pub fn set_plugin_filter(&mut self, filter_id: String, tx: &mut Tx) {
        let query = self.search.query.text.clone();
        let request = {
            let Some(view) = self.plugins.view.as_mut() else {
                return;
            };
            let Some(entry) = view.top_mut() else {
                return;
            };
            if entry.filter_id.as_deref() == Some(filter_id.as_str()) {
                return;
            }
            entry.filter_id = Some(filter_id.clone());
            entry.selected_index = 0;
            entry.scroll.restart();
            let view_id = entry.view_id().to_owned();
            view.generation = view.generation.wrapping_add(1);
            view.loading = true;
            Some((
                view.plugin_id.clone(),
                view.command_id.clone(),
                view_id,
                view.session_id,
                view.generation,
            ))
        };
        if let Some((plugin_id, command_id, view_id, session_id, generation)) = request {
            tx.scroll_to_instant("plugin-scroll", 0.0, 0.0);
            tx.focus("query", false);
            self.host
                .plugin_request(PluginHostRequest::EventSearchChanged {
                    plugin_id,
                    session_id,
                    generation,
                    debounce: false,
                    params: SearchChangedParams {
                        command_id,
                        view_id,
                        query,
                        filter_id: Some(filter_id),
                    },
                });
            self.animate_if_enabled(tx);
        }
    }

    pub(super) fn cycle_plugin_filter(&mut self, delta: isize, tx: &mut Tx) -> bool {
        let next_id = {
            let Some(view) = self.plugins.view.as_ref() else {
                return false;
            };
            let Some(entry) = view.top() else {
                return false;
            };
            let filter = match &entry.view {
                runecall_plugin_proto::ui::View::List(list) => list.filter_dropdown.as_ref(),
                runecall_plugin_proto::ui::View::Grid(grid) => grid.filter_dropdown.as_ref(),
                runecall_plugin_proto::ui::View::Detail(_)
                | runecall_plugin_proto::ui::View::Form(_) => None,
            };
            let Some(filter) = filter else {
                return false;
            };
            if filter.options.len() <= 1 {
                return false;
            }
            let active = entry.filter_id.as_deref().or(filter.value.as_deref());
            let current = active
                .and_then(|id| filter.options.iter().position(|option| option.id == id))
                .unwrap_or(0);
            let next =
                (current as isize + delta).rem_euclid(filter.options.len() as isize) as usize;
            filter.options[next].id.clone()
        };
        self.set_plugin_filter(next_id, tx);
        true
    }

    pub fn activate_plugin_list_index(&mut self, index: usize, tx: &mut Tx) {
        let total = self
            .plugins
            .view
            .as_ref()
            .map(PluginViewState::current_item_count)
            .unwrap_or(0);
        if total == 0 {
            return;
        }
        let Some(view) = self.plugins.view.as_mut() else {
            return;
        };
        let target = index.min(total - 1);
        if let Some(entry) = view.top_mut() {
            if entry.selected_index != target {
                entry.selected_index = target;
            }
            if view.selected_is_load_more() {
                self.request_plugin_load_more(tx);
                return;
            }
        }
        let Some(view) = self.plugins.view.as_ref() else {
            return;
        };
        let Some(action) = view.primary_action() else {
            self.animate_if_enabled(tx);
            return;
        };
        let item_id = view.selected_item_id();
        self.execute_plugin_action(action, &item_id, tx);
    }

    pub fn activate_plugin_grid_index(&mut self, index: usize, tx: &mut Tx) {
        self.activate_plugin_list_index(index, tx);
    }

    pub fn activate_plugin_load_more_ui(&mut self, tx: &mut Tx) {
        self.request_plugin_load_more(tx);
    }

    pub fn activate_plugin_drawer_index(&mut self, index: usize, tx: &mut Tx) {
        if let Some(view) = self.plugins.view.as_mut() {
            view.action_panel_index = index;
        }
        self.activate_plugin_drawer(tx);
    }

    pub fn toggle_plugin_form_checkbox(&mut self, field_id: &str, tx: &mut Tx) {
        if let Some(view) = self.plugins.view.as_mut() {
            view.toggle_form_checkbox(field_id);
        }
        self.animate_if_enabled(tx);
    }

    pub fn cycle_plugin_form_dropdown(&mut self, field_id: &str, delta: isize, tx: &mut Tx) {
        if let Some(view) = self.plugins.view.as_mut() {
            view.cycle_form_dropdown(field_id, delta);
        }
        self.animate_if_enabled(tx);
    }

    pub fn submit_plugin_form_ui(&mut self, tx: &mut Tx) {
        self.submit_plugin_form(tx);
    }

    pub fn open_plugin_uri(&mut self, plugin_id: &str, uri: &str, tx: &mut Tx) {
        self.open_plugin_uri_for(plugin_id, uri, tx);
    }

    /// Record the plugin viewport's scroll range on the active nav entry.
    pub fn update_plugin_scroll(&mut self, offset: f32, max: f32) -> bool {
        let Some(view) = self.plugins.view.as_mut() else {
            return false;
        };
        let Some(entry) = view.top_mut() else {
            return false;
        };
        let old_measured = entry.scroll.measured();
        let old_offset = entry.scroll.offset();
        let changed = entry.scroll.update_viewport(offset, max);
        let should_prefetch = !old_measured || (old_offset - entry.scroll.offset()).abs() >= 40.0;
        if should_prefetch {
            self.queue_plugin_view_artwork();
        }
        changed
    }

    /// Record the plugin action drawer viewport's scroll fades.
    pub fn update_plugin_action_scroll(&mut self, offset: f32, max: f32) -> bool {
        let max = max.max(0.0);
        let offset = offset.clamp(0.0, max);
        let Some(view) = self.plugins.view.as_mut() else {
            return false;
        };
        let next = ScrollFades {
            top: offset > 4.0,
            bottom: max - offset > 4.0,
        };
        if view.action_panel_scroll_fades == next {
            return false;
        }
        view.action_panel_scroll_fades = next;
        true
    }

    /// Record the split detail pane viewport's scroll range on the active nav entry.
    pub fn update_plugin_split_detail_scroll(&mut self, offset: f32, max: f32) -> bool {
        let Some(view) = self.plugins.view.as_mut() else {
            return false;
        };
        let Some(entry) = view.top_mut() else {
            return false;
        };
        entry.split_detail_scroll.update_viewport(offset, max)
    }

    pub(super) fn scroll_plugin_split_detail(&mut self, delta: f32, tx: &mut Tx) {
        let (next, fades_changed) = {
            let Some(view) = self.plugins.view.as_mut() else {
                return;
            };
            let Some(entry) = view.top_mut() else {
                return;
            };
            let next = entry.split_detail_scroll.offset() + delta;
            let fades_changed = entry.split_detail_scroll.set_offset(next);
            (entry.split_detail_scroll.offset(), fades_changed)
        };
        if self.settings.reduced_motion {
            tx.scroll_to_instant("plugin-split-detail-scroll", 0.0, next);
        } else {
            tx.scroll_to("plugin-split-detail-scroll", 0.0, next);
        }
        if !fades_changed {
            tx.live_only();
        }
    }

    /// Move keyboard focus between the plugin list and its split detail pane.
    /// Right arrow from the list focuses the pane; Left arrow (or Escape)
    /// returns to the list.
    pub fn set_plugin_split_detail_focus(&mut self, focused: bool, tx: &mut Tx) {
        let changed = {
            let Some(view) = self.plugins.view.as_mut() else {
                return;
            };
            let Some(entry) = view.top_mut() else {
                return;
            };
            let has_pane = entry.showing_detail
                && matches!(
                    entry.view,
                    runecall_plugin_proto::ui::View::List(_)
                        | runecall_plugin_proto::ui::View::Grid(_)
                );
            if !has_pane || entry.split_detail_focused == focused {
                false
            } else {
                entry.split_detail_focused = focused;
                true
            }
        };
        if changed {
            self.animate_if_enabled(tx);
        }
    }

    pub(super) fn scroll_plugin_split_detail_edge(&mut self, to_end: bool, tx: &mut Tx) {
        let (next, fades_changed) = {
            let Some(view) = self.plugins.view.as_mut() else {
                return;
            };
            let Some(entry) = view.top_mut() else {
                return;
            };
            let next = if to_end {
                entry.split_detail_scroll.max()
            } else {
                0.0
            };
            let fades_changed = entry.split_detail_scroll.set_offset(next);
            (entry.split_detail_scroll.offset(), fades_changed)
        };
        if self.settings.reduced_motion {
            tx.scroll_to_instant("plugin-split-detail-scroll", 0.0, next);
        } else {
            tx.scroll_to("plugin-split-detail-scroll", 0.0, next);
        }
        if !fades_changed {
            tx.live_only();
        }
    }

    /// Record the plugin detail metadata viewport's scroll range on the active nav entry.
    pub fn update_plugin_detail_meta_scroll(&mut self, offset: f32, max: f32) -> bool {
        let Some(view) = self.plugins.view.as_mut() else {
            return false;
        };
        let Some(entry) = view.top_mut() else {
            return false;
        };
        entry.detail_meta_scroll.update_viewport(offset, max)
    }

    /// Switch keyboard scrolling focus between the DetailView main pane and metadata rail.
    pub fn set_plugin_detail_pane(&mut self, meta_focused: bool, tx: &mut Tx) {
        let changed = {
            let Some(view) = self.plugins.view.as_mut() else {
                return;
            };
            let Some(entry) = view.top_mut() else {
                return;
            };
            let has_meta = matches!(
                &entry.view,
                runecall_plugin_proto::ui::View::Detail(detail) if !detail.content.metadata.is_empty()
            );
            if !has_meta || entry.detail_meta_focused == meta_focused {
                false
            } else {
                entry.detail_meta_focused = meta_focused;
                true
            }
        };
        if changed {
            self.animate_if_enabled(tx);
        }
    }

    pub(super) fn scroll_plugin_detail(&mut self, delta: f32, tx: &mut Tx) {
        let (target, fades_changed) = {
            let Some(view) = self.plugins.view.as_mut() else {
                return;
            };
            let Some(entry) = view.top_mut() else {
                return;
            };
            if entry.detail_meta_focused {
                let next = entry.detail_meta_scroll.offset() + delta;
                let fades_changed = entry.detail_meta_scroll.set_offset(next);
                (
                    (
                        "plugin-detail-meta-scroll",
                        entry.detail_meta_scroll.offset(),
                    ),
                    fades_changed,
                )
            } else {
                let next = entry.scroll.offset() + delta;
                let fades_changed = entry.scroll.set_offset(next);
                (("plugin-scroll", entry.scroll.offset()), fades_changed)
            }
        };
        if self.settings.reduced_motion {
            tx.scroll_to_instant(target.0, 0.0, target.1);
        } else {
            tx.scroll_to(target.0, 0.0, target.1);
        }
        if !fades_changed {
            tx.live_only();
        }
    }

    pub(super) fn scroll_plugin_detail_edge(&mut self, to_end: bool, tx: &mut Tx) {
        let (target, fades_changed) = {
            let Some(view) = self.plugins.view.as_mut() else {
                return;
            };
            let Some(entry) = view.top_mut() else {
                return;
            };
            if entry.detail_meta_focused {
                let next = if to_end {
                    entry.detail_meta_scroll.max()
                } else {
                    0.0
                };
                let fades_changed = entry.detail_meta_scroll.set_offset(next);
                (
                    (
                        "plugin-detail-meta-scroll",
                        entry.detail_meta_scroll.offset(),
                    ),
                    fades_changed,
                )
            } else {
                let next = if to_end { entry.scroll.max() } else { 0.0 };
                let fades_changed = entry.scroll.set_offset(next);
                (("plugin-scroll", entry.scroll.offset()), fades_changed)
            }
        };
        if self.settings.reduced_motion {
            tx.scroll_to_instant(target.0, 0.0, target.1);
        } else {
            tx.scroll_to(target.0, 0.0, target.1);
        }
        if !fades_changed {
            tx.live_only();
        }
    }

    pub(crate) fn handle_plugin_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.overlays.subview != Some(SubView::Plugin) {
            return false;
        }
        let Some(view) = self.plugins.view.as_ref() else {
            return false;
        };
        if view.pending_confirm.is_some() {
            match ev.key {
                Key::Escape => self.cancel_plugin_confirm(tx),
                Key::Tab | Key::Left | Key::Right => {
                    let focus_cancel = {
                        let Some(pending) = self
                            .plugins
                            .view
                            .as_mut()
                            .and_then(|view| view.pending_confirm.as_mut())
                        else {
                            return true;
                        };
                        pending.focus_cancel = !pending.focus_cancel;
                        pending.focus_cancel
                    };
                    tx.focus(
                        if focus_cancel {
                            "plugin-confirm-cancel"
                        } else {
                            "plugin-confirm-ok"
                        },
                        false,
                    );
                    self.animate_if_enabled(tx);
                }
                Key::Enter if !ev.mods.shift => {
                    let focus_cancel = self
                        .plugins
                        .view
                        .as_ref()
                        .and_then(|view| view.pending_confirm.as_ref())
                        .is_some_and(|pending| pending.focus_cancel);
                    if focus_cancel {
                        self.cancel_plugin_confirm(tx);
                    } else {
                        self.confirm_plugin_confirm(tx);
                    }
                }
                _ => {}
            }
            return true;
        }
        let ctrl = ev.mods.ctrl || ev.mods.cmd;
        if ctrl && !ev.mods.shift && ctrl_char(ev) == Some('k') {
            self.toggle_plugin_action_panel(tx);
            return true;
        }
        if view.context_menu.is_some() {
            if ev.key == Key::Escape {
                self.close_plugin_context_menu(tx);
                return true;
            }
            if !ev.mods.alt {
                match ev.key {
                    Key::Up => self.move_plugin_context_menu(-1, tx),
                    Key::Down => self.move_plugin_context_menu(1, tx),
                    Key::PageUp => self.move_plugin_context_menu(-4, tx),
                    Key::PageDown => self.move_plugin_context_menu(4, tx),
                    Key::Home => self.set_plugin_context_menu_selected(0, tx),
                    Key::End => {
                        let last = view.flattened_actions().len().saturating_sub(1);
                        self.set_plugin_context_menu_selected(last, tx);
                    }
                    Key::Enter if !ev.mods.shift => self.activate_plugin_context_menu(tx),
                    _ if ctrl && !ev.mods.shift => match ctrl_char(ev) {
                        Some('n') => self.move_plugin_context_menu(1, tx),
                        Some('p') => self.move_plugin_context_menu(-1, tx),
                        _ => {}
                    },
                    _ => {}
                }
            }
            return true;
        }
        if view.action_panel_open {
            if ev.key == Key::Escape {
                self.close_plugin_action_panel(tx);
                return true;
            }
            if !ev.mods.alt {
                match ev.key {
                    Key::Up => self.move_plugin_action_panel(-1, tx),
                    Key::Down => self.move_plugin_action_panel(1, tx),
                    Key::PageUp => self.move_plugin_action_panel(-4, tx),
                    Key::PageDown => self.move_plugin_action_panel(4, tx),
                    Key::Enter if !ev.mods.shift => self.activate_plugin_drawer(tx),
                    _ if ctrl && !ev.mods.shift => match ctrl_char(ev) {
                        Some('n') => self.move_plugin_action_panel(1, tx),
                        Some('p') => self.move_plugin_action_panel(-1, tx),
                        _ => {}
                    },
                    _ => {}
                }
            }
            return true;
        }
        if ev.key == Key::Escape {
            self.handle_escape(tx);
            return true;
        }
        if ctrl && !ev.mods.shift && ev.key == Key::Enter {
            self.activate_plugin_secondary(tx);
            return true;
        }
        if ctrl && ev.key == Key::Enter {
            return true;
        }
        let text_input_active = (self.search.query.focused && !self.search.query.text.is_empty())
            || self
                .plugins
                .view
                .as_ref()
                .is_some_and(|view| view.form_edits.values().any(|edit| edit.focused));
        if !(is_text_edit_shortcut(ev) && text_input_active) {
            let status_action = view
                .status_bar
                .as_ref()
                .and_then(|bar| {
                    bar.actions.iter().find(|action| {
                        action
                            .shortcut
                            .as_deref()
                            .is_some_and(|shortcut| plugin_shortcut_matches(shortcut, ev))
                    })
                })
                .map(|action| (action.clone(), view.selected_item_id()));
            if let Some((action, item_id)) = status_action {
                self.execute_plugin_status_action(action, &item_id, tx);
                return true;
            }
            let matched_action = view
                .flattened_actions()
                .into_iter()
                .find(|row| {
                    row.action
                        .shortcut
                        .as_deref()
                        .is_some_and(|shortcut| plugin_shortcut_matches(shortcut, ev))
                })
                .map(|row| (row.action, view.selected_item_id()));
            if let Some((action, item_id)) = matched_action {
                self.execute_plugin_action(action, &item_id, tx);
                return true;
            }
        }
        if self.plugin_view_is_form() {
            return false;
        }
        let is_detail = view
            .top()
            .is_some_and(|entry| matches!(entry.view, runecall_plugin_proto::ui::View::Detail(_)));
        let menu_key = !ctrl
            && !ev.mods.alt
            && match ev.key {
                Key::ContextMenu => !ev.mods.shift,
                Key::Function(10) => ev.mods.shift,
                _ => false,
            };
        if menu_key && is_detail {
            self.open_plugin_context_menu(None, 260.0, 140.0, tx);
            return true;
        }
        if ev.key == Key::Backspace
            && !ctrl
            && !ev.mods.alt
            && self.search.query.text.is_empty()
            && view.stack.len() <= 1
        {
            self.exit_plugin_view(tx);
            return true;
        }
        let query_can_move_caret = self.search.query.focused && !self.search.query.text.is_empty();
        let detail_info = view.top().and_then(|entry| match &entry.view {
            runecall_plugin_proto::ui::View::Detail(detail) => Some((
                !detail.content.metadata.is_empty(),
                entry.detail_meta_focused,
            )),
            _ => None,
        });
        if ev.key == Key::Tab && !ctrl && !ev.mods.alt {
            if let Some((has_meta, meta_focused)) = detail_info {
                if has_meta {
                    self.set_plugin_detail_pane(!meta_focused, tx);
                }
                return true;
            }
            let delta = if ev.mods.shift { -1 } else { 1 };
            let _ = self.cycle_plugin_filter(delta, tx);
            return true;
        }
        if let Some((has_meta, _meta_focused)) = detail_info {
            if ctrl && !ev.mods.shift && !ev.mods.alt {
                match ctrl_char(ev) {
                    Some('n') => {
                        self.scroll_plugin_detail(64.0, tx);
                        return true;
                    }
                    Some('p') => {
                        self.scroll_plugin_detail(-64.0, tx);
                        return true;
                    }
                    _ => {}
                }
            }
            if !ctrl && !ev.mods.alt {
                match ev.key {
                    Key::Up => {
                        self.scroll_plugin_detail(-64.0, tx);
                        return true;
                    }
                    Key::Down => {
                        self.scroll_plugin_detail(64.0, tx);
                        return true;
                    }
                    Key::PageUp => {
                        self.scroll_plugin_detail(-220.0, tx);
                        return true;
                    }
                    Key::PageDown => {
                        self.scroll_plugin_detail(220.0, tx);
                        return true;
                    }
                    Key::Home if !ev.mods.shift && !query_can_move_caret => {
                        self.scroll_plugin_detail_edge(false, tx);
                        return true;
                    }
                    Key::End if !ev.mods.shift && !query_can_move_caret => {
                        self.scroll_plugin_detail_edge(true, tx);
                        return true;
                    }
                    Key::Right if !ev.mods.shift && has_meta && !query_can_move_caret => {
                        self.set_plugin_detail_pane(true, tx);
                        return true;
                    }
                    Key::Left if !ev.mods.shift && has_meta && !query_can_move_caret => {
                        self.set_plugin_detail_pane(false, tx);
                        return true;
                    }
                    Key::Enter if !ev.mods.shift => {
                        self.activate_plugin_primary(tx);
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }
        if ev.mods.alt
            && !ctrl
            && !ev.mods.shift
            && view.top().is_some_and(|entry| entry.showing_detail)
        {
            match ev.key {
                Key::Up => {
                    self.scroll_plugin_split_detail(-64.0, tx);
                    return true;
                }
                Key::Down => {
                    self.scroll_plugin_split_detail(64.0, tx);
                    return true;
                }
                Key::PageUp => {
                    self.scroll_plugin_split_detail(-200.0, tx);
                    return true;
                }
                Key::PageDown => {
                    self.scroll_plugin_split_detail(200.0, tx);
                    return true;
                }
                _ => {}
            }
        }
        if ctrl
            && !ev.mods.shift
            && !ev.mods.alt
            && view.top().is_some_and(|entry| {
                matches!(
                    entry.view,
                    runecall_plugin_proto::ui::View::List(_)
                        | runecall_plugin_proto::ui::View::Grid(_)
                )
            })
        {
            match ev.key {
                Key::Down => {
                    self.jump_plugin_section(1, tx);
                    return true;
                }
                Key::Up => {
                    self.jump_plugin_section(-1, tx);
                    return true;
                }
                _ => {}
            }
            match ctrl_char(ev) {
                Some('n') => {
                    self.move_plugin_selection(1, 0, tx);
                    return true;
                }
                Some('p') => {
                    self.move_plugin_selection(-1, 0, tx);
                    return true;
                }
                _ => {}
            }
        }
        if !(ev.mods.ctrl || ev.mods.cmd) && !ev.mods.alt {
            // While the split detail pane holds keyboard focus, the arrows
            // scroll it and Left returns to the list, so every plugin can
            // navigate list -> pane -> list with the same keys.
            if view.top().is_some_and(|entry| entry.split_detail_focused) {
                match ev.key {
                    Key::Up => {
                        self.scroll_plugin_split_detail(-64.0, tx);
                        return true;
                    }
                    Key::Down => {
                        self.scroll_plugin_split_detail(64.0, tx);
                        return true;
                    }
                    Key::PageUp => {
                        self.scroll_plugin_split_detail(-200.0, tx);
                        return true;
                    }
                    Key::PageDown => {
                        self.scroll_plugin_split_detail(200.0, tx);
                        return true;
                    }
                    Key::Home if !ev.mods.shift => {
                        self.scroll_plugin_split_detail_edge(false, tx);
                        return true;
                    }
                    Key::End if !ev.mods.shift => {
                        self.scroll_plugin_split_detail_edge(true, tx);
                        return true;
                    }
                    Key::Left if !ev.mods.shift => {
                        self.set_plugin_split_detail_focus(false, tx);
                        return true;
                    }
                    // Right keeps moving rightward: plugins without the
                    // `grid` capability open the action drawer from the pane
                    // (list -> pane -> drawer); grid plugins use Ctrl+K.
                    Key::Right
                        if !ev.mods.shift
                            && !view.top().is_some_and(|entry| entry.is_grid())
                            && !self.plugin_declares_grid(&view.plugin_id) =>
                    {
                        self.toggle_plugin_action_panel(tx);
                        return true;
                    }
                    Key::Enter if !ev.mods.shift => {
                        self.activate_plugin_primary(tx);
                        return true;
                    }
                    _ => return false,
                }
            }
            match ev.key {
                Key::Up => {
                    self.move_plugin_selection(-1, 0, tx);
                    return true;
                }
                Key::Down => {
                    self.move_plugin_selection(1, 0, tx);
                    return true;
                }
                Key::PageUp => {
                    self.move_plugin_selection(-4, 0, tx);
                    return true;
                }
                Key::PageDown => {
                    self.move_plugin_selection(4, 0, tx);
                    return true;
                }
                Key::Left if !ev.mods.shift && view.top().is_some_and(|entry| entry.is_grid()) => {
                    self.move_plugin_selection(0, -1, tx);
                    return true;
                }
                Key::Right if !ev.mods.shift && view.top().is_some_and(|entry| entry.is_grid()) => {
                    self.move_plugin_selection(0, 1, tx);
                    return true;
                }
                // Right arrow moves keyboard focus into the split detail pane
                // when one is showing, so the pane is reachable with the same
                // key in every plugin. Grid views keep Right for column
                // navigation.
                Key::Right
                    if !ev.mods.shift
                        && view
                            .top()
                            .is_some_and(|entry| !entry.is_grid() && entry.showing_detail)
                        && self.search.query.anchor == self.search.query.focus
                        && (self.search.query.text.is_empty()
                            || self.search.query.focus == self.search.query.text.len()) =>
                {
                    self.set_plugin_split_detail_focus(true, tx);
                    return true;
                }
                // Right arrow opens the action drawer on list views, mirroring
                // built-in rows - but only for plugins that did not declare the
                // `grid` capability and only when no split detail pane is
                // showing (the pane takes Right first): grid plugins keep
                // Right for navigation plugin-wide and use Ctrl+K for the
                // drawer instead, so one plugin never splits the key between
                // screens.
                Key::Right
                    if !ev.mods.shift
                        && view.top().is_some_and(|entry| !entry.is_grid())
                        && !self.plugin_declares_grid(&view.plugin_id)
                        && self.search.query.anchor == self.search.query.focus
                        && (self.search.query.text.is_empty()
                            || self.search.query.focus == self.search.query.text.len()) =>
                {
                    self.toggle_plugin_action_panel(tx);
                    return true;
                }
                Key::Enter if !ev.mods.shift => {
                    self.activate_plugin_primary(tx);
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    // ---- Escape unwind chain -----------------------------------------------------------------
}
