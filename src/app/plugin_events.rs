use super::*;

impl AppState {
    /// Apply an async result delivered by the plugin worker.
    pub fn finish_plugin_event(&mut self, event: PluginHostEvent, tx: &mut Tx) {
        match event {
            PluginHostEvent::Capabilities {
                plugin_id,
                capabilities,
            } => {
                self.plugins.capabilities.insert(plugin_id, capabilities);
            }
            PluginHostEvent::Frame {
                plugin_id,
                command_id,
                session_id,
                generation,
                frame,
            } => {
                let matches = self.plugins.view.as_ref().is_some_and(|view| {
                    view.plugin_id == plugin_id
                        && view.command_id == command_id
                        && session_id == Some(view.session_id)
                        && view.generation == generation
                });
                if !matches {
                    return;
                }
                let (prev_top_is_form, prev_top_id, prev_auto_loading_query) = self
                    .plugins
                    .view
                    .as_ref()
                    .and_then(|view| view.top())
                    .map(|entry| {
                        (
                            matches!(entry.view, runecall_plugin_proto::ui::View::Form(_)),
                            entry.view_id().to_owned(),
                            entry.auto_loading_query.clone(),
                        )
                    })
                    .unwrap_or((false, String::new(), None));
                // A frame that arrives while the action drawer is open closes it via
                // reset_transient_overlays; capture the pre-drawer focus so it can be
                // restored instead of orphaning keyboard focus.
                let drawer_return_focus = self.plugins.view.as_ref().and_then(|view| {
                    if view.action_panel_open {
                        view.action_panel_return_focus.clone()
                    } else {
                        None
                    }
                });
                let drawer_before_identity = self.plugin_top_view_identity();
                let effect = self
                    .plugins
                    .view
                    .as_mut()
                    .expect("checked above")
                    .apply_frame(*frame);
                self.schedule_active_plugin_toast_dismiss();
                self.sync_plugin_status_ticker();
                if effect.stationary {
                    tx.instant();
                } else {
                    self.animate_if_enabled(tx);
                }
                if effect.exit_plugin_view {
                    self.exit_plugin_view(tx);
                    return;
                }
                if effect.close_overlay {
                    self.plugins.view = None;
                    self.overlays.subview = None;
                    self.hide(tx);
                    return;
                }
                let desired_query = self
                    .plugins
                    .view
                    .as_ref()
                    .and_then(|view| view.top())
                    .map(|entry| entry.query.clone())
                    .unwrap_or_default();
                if self.search.query.text != desired_query {
                    self.set_plugin_query_text(&desired_query);
                }
                self.sync_plugin_form_edits();
                let (new_top_is_form, new_top_id) = self
                    .plugins
                    .view
                    .as_ref()
                    .and_then(|view| view.top())
                    .map(|entry| {
                        (
                            matches!(entry.view, runecall_plugin_proto::ui::View::Form(_)),
                            entry.view_id().to_owned(),
                        )
                    })
                    .unwrap_or((false, String::new()));
                if new_top_is_form && (!prev_top_is_form || prev_top_id != new_top_id) {
                    self.focus_plugin_form_field(0, tx);
                } else if prev_top_is_form && !new_top_is_form {
                    self.search.query.focused = true;
                    tx.focus("query", false);
                }
                // Restore the pre-drawer focus when the frame closed the drawer. Form-ness
                // transitions run their own focus handling above; same-view frames and
                // navigation between non-form views (where HEAD kept focus on the query
                // throughout) restore the recorded key instead of orphaning focus.
                let view_changed = self.plugin_top_view_identity() != drawer_before_identity;
                let nav_between_non_forms = view_changed && !prev_top_is_form && !new_top_is_form;
                if let Some(key) = drawer_return_focus
                    && (!view_changed || nav_between_non_forms)
                    && self
                        .plugins
                        .view
                        .as_ref()
                        .is_some_and(|view| !view.action_panel_open)
                {
                    self.restore_plugin_focus_key(&key, tx);
                }
                if let Some(sent_query) = prev_auto_loading_query {
                    let redispatch = self.plugins.view.as_mut().and_then(|view| {
                        let entry = view.top_mut()?;
                        if entry.view_id() == prev_top_id
                            && entry.client_filtering()
                            && entry.has_more()
                            && !entry.query.trim().is_empty()
                            && entry.query != sent_query
                        {
                            let query = entry.query.clone();
                            let view_id = entry.view_id().to_owned();
                            let filter_id = entry.filter_id();
                            entry.auto_loading = true;
                            entry.auto_loading_query = Some(query.clone());
                            view.generation = view.generation.wrapping_add(1);
                            view.loading = true;
                            Some((
                                view.plugin_id.clone(),
                                view.command_id.clone(),
                                view_id,
                                query,
                                filter_id,
                                view.session_id,
                                view.generation,
                            ))
                        } else {
                            None
                        }
                    });
                    if let Some((
                        plugin_id,
                        command_id,
                        view_id,
                        query,
                        filter_id,
                        session_id,
                        generation,
                    )) = redispatch
                    {
                        self.sync_plugin_status_ticker();
                        if effect.stationary {
                            tx.instant();
                        } else {
                            self.animate_if_enabled(tx);
                        }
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
                                    filter_id,
                                },
                            });
                    }
                }
                self.queue_plugin_view_artwork();
            }
            PluginHostEvent::NoViewOutcome {
                plugin_id,
                command_id,
                outcome,
            } => {
                let mut shown_in_view = false;
                if let Some(view) = self.plugins.view.as_mut()
                    && view.plugin_id == plugin_id
                    && view.command_id == command_id
                    && let Some(toast) = &outcome.toast
                {
                    view.toast = Some(toast.clone());
                    shown_in_view = true;
                }
                if shown_in_view {
                    self.schedule_active_plugin_toast_dismiss();
                }
                if let Some(toast) = &outcome.toast
                    && !shown_in_view
                {
                    self.overlays.notice = Some(plugin_notice_from_toast(toast));
                    self.host
                        .show_hud(&toast.title, toast.message.as_deref().unwrap_or(""));
                }
                self.animate_if_enabled(tx);
                if outcome.close_overlay {
                    if self.overlays.subview == Some(SubView::Plugin) {
                        self.exit_plugin_view(tx);
                    }
                    if self.visible {
                        self.hide(tx);
                    }
                }
            }
            PluginHostEvent::IndexReplaced { plugin_id, entries } => {
                self.plugins.indices.insert(plugin_id, entries);
                self.invalidate_snapshot();
                if self.visible && self.overlays.subview.is_none() {
                    self.recompute(false);
                }
            }
            PluginHostEvent::Error {
                plugin_id,
                session_id,
                generation,
                message,
            } => {
                if let Some(sid) = session_id {
                    if let Some(view) = self.plugins.view.as_mut()
                        && view.plugin_id == plugin_id
                        && view.session_id == sid
                        && view.generation == generation
                    {
                        view.loading = false;
                        view.pending_status_action_id = None;
                        view.error = Some(message);
                        if let Some(entry) = view.top_mut() {
                            entry.auto_loading = false;
                            entry.auto_loading_query = None;
                        }
                        self.sync_plugin_status_ticker();
                        self.animate_if_enabled(tx);
                    }
                } else if self.visible {
                    self.overlays.notice = Some(Notice::error(message));
                    self.animate_if_enabled(tx);
                } else {
                    self.host.show_hud("Plugin error", &message);
                }
            }
        }
    }

    pub(crate) fn on_plugin_query_changed(&mut self, tx: &mut Tx) {
        let query = self.search.query.text.clone();
        let mut client_filtered = false;
        let mut debounce = true;
        let request = {
            let Some(view) = self.plugins.view.as_mut() else {
                return;
            };
            let Some(entry) = view.top_mut() else {
                return;
            };
            entry.query = query.clone();
            entry.selected_index = 0;
            entry.scroll_offset = 0.0;
            entry.scroll_measured = false;
            entry.refresh_list_cache();
            if entry.client_filtering() {
                client_filtered = true;
                if entry.has_more() && !query.trim().is_empty() && !entry.auto_loading {
                    entry.auto_loading = true;
                    entry.auto_loading_query = Some(query.clone());
                    debounce = false;
                    let view_id = entry.view_id().to_owned();
                    let filter_id = entry.filter_id();
                    view.generation = view.generation.wrapping_add(1);
                    view.loading = true;
                    Some((
                        view.plugin_id.clone(),
                        view.command_id.clone(),
                        view_id,
                        filter_id,
                        view.session_id,
                        view.generation,
                    ))
                } else {
                    None
                }
            } else {
                let view_id = entry.view_id().to_owned();
                let filter_id = entry.filter_id();
                view.generation = view.generation.wrapping_add(1);
                view.loading = true;
                Some((
                    view.plugin_id.clone(),
                    view.command_id.clone(),
                    view_id,
                    filter_id,
                    view.session_id,
                    view.generation,
                ))
            }
        };
        tx.scroll_to_instant("plugin-scroll", 0.0, 0.0);
        if client_filtered {
            self.queue_plugin_view_artwork();
        }
        if let Some((plugin_id, command_id, view_id, filter_id, session_id, generation)) = request {
            self.sync_plugin_status_ticker();
            self.animate_if_enabled(tx);
            self.host
                .plugin_request(PluginHostRequest::EventSearchChanged {
                    plugin_id,
                    session_id,
                    generation,
                    debounce,
                    params: SearchChangedParams {
                        command_id,
                        view_id,
                        query,
                        filter_id,
                    },
                });
        }
    }

    pub(super) fn bump_plugin_generation(&mut self) -> Option<(String, String, String, u64, u64)> {
        let view = self.plugins.view.as_mut()?;
        view.pending_status_action_id = None;
        if let Some(entry) = view.top_mut() {
            entry.auto_loading = false;
        }
        let view_id = view.active_view_id().unwrap_or_default().to_owned();
        view.generation = view.generation.wrapping_add(1);
        Some((
            view.plugin_id.clone(),
            view.command_id.clone(),
            view_id,
            view.session_id,
            view.generation,
        ))
    }

    pub(super) fn send_plugin_selection_changed(&mut self) {
        let Some(view) = self.plugins.view.as_ref() else {
            return;
        };
        let item_id = view.selected_item_id();
        let Some(view_id) = view.active_view_id().map(str::to_owned) else {
            return;
        };
        if item_id.is_empty() {
            return;
        }
        let session_id = view.session_id;
        let generation = view.generation;
        let plugin_id = view.plugin_id.clone();
        let command_id = view.command_id.clone();
        self.host
            .plugin_request(PluginHostRequest::EventSelectionChanged {
                plugin_id,
                session_id,
                generation,
                params: SelectionChangedParams {
                    command_id,
                    view_id,
                    item_id,
                },
            });
    }

    pub(super) fn plugin_selected_anchor_key(&self) -> Option<String> {
        let view = self.plugins.view.as_ref()?;
        let entry = view.top()?;
        if view.selected_is_load_more() {
            return Some("plugin-load-more".to_owned());
        }
        match &entry.view {
            runecall_plugin_proto::ui::View::List(_) => {
                Some(format!("plugin-list-item-{}", entry.selected_index))
            }
            runecall_plugin_proto::ui::View::Grid(_) => {
                Some(format!("plugin-grid-item-{}", entry.selected_index))
            }
            runecall_plugin_proto::ui::View::Detail(_)
            | runecall_plugin_proto::ui::View::Form(_) => None,
        }
    }

    pub(super) fn move_plugin_selection(
        &mut self,
        delta_row: isize,
        delta_col: isize,
        tx: &mut Tx,
    ) {
        let Some(view) = self.plugins.view.as_mut() else {
            return;
        };
        let before = view.top().map(|entry| entry.selected_index);
        let grid = view.top().is_some_and(|entry| entry.is_grid());
        if grid {
            view.move_grid_selection(delta_row, delta_col);
        } else {
            view.move_vertical_selection(delta_row);
        }
        let after = view.top().map(|entry| entry.selected_index);
        if before != after {
            if let Some(entry) = view.top_mut() {
                entry.split_detail_scroll_offset = 0.0;
                entry.split_detail_scroll_measured = false;
                entry.split_detail_scroll_fades = ScrollFades::default();
            }
            tx.scroll_to_instant("plugin-split-detail-scroll", 0.0, 0.0);
            if let Some(key) = self.plugin_selected_anchor_key() {
                tx.scroll_into_view(key);
            }
            self.send_plugin_selection_changed();
            self.queue_plugin_view_artwork();
            self.animate_if_enabled(tx);
        }
    }

    pub(super) fn jump_plugin_section(&mut self, delta: isize, tx: &mut Tx) {
        let Some(view) = self.plugins.view.as_mut() else {
            return;
        };
        let before = view.top().map(|entry| entry.selected_index);
        view.jump_section_selection(delta);
        let after = view.top().map(|entry| entry.selected_index);
        if before != after {
            if let Some(entry) = view.top_mut() {
                entry.split_detail_scroll_offset = 0.0;
                entry.split_detail_scroll_measured = false;
                entry.split_detail_scroll_fades = ScrollFades::default();
            }
            tx.scroll_to_instant("plugin-split-detail-scroll", 0.0, 0.0);
            if let Some(key) = self.plugin_selected_anchor_key() {
                tx.scroll_into_view(key);
            }
            self.send_plugin_selection_changed();
            self.queue_plugin_view_artwork();
            self.animate_if_enabled(tx);
        }
    }

    pub(super) fn request_plugin_load_more(&mut self, tx: &mut Tx) {
        let Some(view) = self.plugins.view.as_mut() else {
            return;
        };
        let Some(entry) = view.top() else {
            return;
        };
        if !entry.has_more() {
            return;
        }
        let cursor = entry.next_cursor();
        let view_id = entry.view_id().to_owned();
        view.generation = view.generation.wrapping_add(1);
        view.loading = true;
        let session_id = view.session_id;
        let generation = view.generation;
        let plugin_id = view.plugin_id.clone();
        let command_id = view.command_id.clone();
        self.animate_if_enabled(tx);
        self.host.plugin_request(PluginHostRequest::EventLoadMore {
            plugin_id,
            session_id,
            generation,
            params: LoadMoreParams {
                command_id,
                view_id,
                cursor,
            },
        });
    }

    pub(super) fn activate_plugin_primary(&mut self, tx: &mut Tx) {
        let Some(view) = self.plugins.view.as_ref() else {
            return;
        };
        if view.selected_is_load_more() {
            self.request_plugin_load_more(tx);
            return;
        }
        let Some(action) = view.primary_action() else {
            return;
        };
        let item_id = view.selected_item_id();
        self.execute_plugin_action(action, &item_id, tx);
    }

    pub(super) fn plugin_view_is_form(&self) -> bool {
        self.plugins
            .view
            .as_ref()
            .and_then(|view| view.top())
            .is_some_and(|entry| matches!(entry.view, runecall_plugin_proto::ui::View::Form(_)))
    }

    /// Active plugin forms (such as API key or OAuth setup flows) survive hide/reopen so the
    /// user can switch to a browser to copy a token or open a dashboard link without losing progress.
    pub(super) fn plugin_form_preserved_across_hide(&self) -> bool {
        self.overlays.subview == Some(SubView::Plugin) && self.plugin_view_is_form()
    }

    pub fn invoke_plugin_form_action(
        &mut self,
        action: runecall_plugin_proto::ui::Action,
        tx: &mut Tx,
    ) {
        self.execute_plugin_action(action, "", tx);
    }

    pub(super) fn plugin_form_field_target(
        &self,
        index: usize,
    ) -> Option<(String, Option<String>)> {
        self.plugins
            .view
            .as_ref()
            .and_then(|view| view.top())
            .and_then(|entry| match &entry.view {
                runecall_plugin_proto::ui::View::Form(form) => form
                    .fields
                    .get(index)
                    .map(|field| {
                        (
                            crate::plugin_view::plugin_form_control_key(field),
                            Some(format!("plugin-form-field-{}", field.id)),
                        )
                    })
                    .or_else(|| Some(("plugin-form-submit".to_owned(), None))),
                _ => None,
            })
    }

    /// Re-assert model focus flags so the requested control wins over any stale flag.
    pub(super) fn apply_plugin_form_control_focus(&mut self, control_key: &str) {
        self.search.query.focused = false;
        let Some(view) = self.plugins.view.as_mut() else {
            return;
        };
        for edit in view.form_edits.values_mut() {
            edit.focused = false;
        }
        if let Some(field_id) = control_key.strip_prefix("plugin-form-input-")
            && let Some(edit) = view.form_edits.get_mut(field_id)
        {
            edit.focused = true;
        }
    }

    pub(super) fn focus_plugin_form_field(&mut self, index: usize, tx: &mut Tx) {
        let Some((control_key, block_key)) = self.plugin_form_field_target(index) else {
            return;
        };
        if let Some(view) = self.plugins.view.as_mut() {
            view.action_took_focus = true;
        }
        self.apply_plugin_form_control_focus(&control_key);
        if let Some(block_key) = block_key {
            tx.scroll_into_view(block_key);
        }
        tx.focus(&control_key, false);
    }

    /// Deferred variant for re-show paths where the form controls remount on a later commit:
    /// a plain tx.focus ask is dropped when the element is not yet presented.
    pub(super) fn focus_plugin_form_field_when_shown(&mut self, index: usize, tx: &mut Tx) {
        let Some((control_key, block_key)) = self.plugin_form_field_target(index) else {
            return;
        };
        self.apply_plugin_form_control_focus(&control_key);
        if let Some(block_key) = block_key {
            tx.scroll_into_view(block_key);
        }
        tx.focus_when_shown(&control_key, false);
    }

    pub(super) fn submit_plugin_form(&mut self, tx: &mut Tx) {
        let values = {
            let Some(view) = self.plugins.view.as_mut() else {
                return;
            };
            match view.validate_form() {
                Ok(values) => values,
                Err(index) => {
                    self.focus_plugin_form_field(index, tx);
                    self.animate_if_enabled(tx);
                    return;
                }
            }
        };
        let Some(view) = self.plugins.view.as_mut() else {
            return;
        };
        let view_id = view.active_view_id().unwrap_or_default().to_owned();
        view.generation = view.generation.wrapping_add(1);
        view.loading = true;
        let session_id = view.session_id;
        let generation = view.generation;
        let plugin_id = view.plugin_id.clone();
        let command_id = view.command_id.clone();
        self.animate_if_enabled(tx);
        self.host
            .plugin_request(PluginHostRequest::EventFormSubmitted {
                plugin_id,
                session_id,
                generation,
                params: FormSubmittedParams {
                    command_id,
                    view_id,
                    values,
                },
            });
    }

    pub(super) fn activate_plugin_secondary(&mut self, tx: &mut Tx) {
        let Some(view) = self.plugins.view.as_ref() else {
            return;
        };
        let is_form = matches!(
            view.top().map(|entry| &entry.view),
            Some(runecall_plugin_proto::ui::View::Form(_))
        );
        if is_form {
            self.submit_plugin_form(tx);
            return;
        }
        let Some(action) = view.secondary_action() else {
            return;
        };
        let item_id = view.selected_item_id();
        self.execute_plugin_action(action, &item_id, tx);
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

    /// Focus key to restore when the plugin action drawer closes: the control that held
    /// keyboard focus before the drawer opened. Model focus flags are authoritative for
    /// bound text inputs (query and form fields); tx.focused() covers element-only controls.
    pub(super) fn plugin_drawer_return_focus_key(&self, tx: &Tx) -> Option<String> {
        if self.search.query.focused {
            return Some("query".to_owned());
        }
        if let Some(view) = self.plugins.view.as_ref()
            && let Some(entry) = view.top()
            && let runecall_plugin_proto::ui::View::Form(form) = &entry.view
        {
            for field in &form.fields {
                if view
                    .form_edits
                    .get(&field.id)
                    .is_some_and(|edit| edit.focused)
                {
                    return Some(crate::plugin_view::plugin_form_control_key(field));
                }
            }
        }
        // Element-only controls fall back to the framework's focused key; unkeyed
        // elements report fragile "#n" sibling-index pseudo-keys, which must not be
        // recorded as a restore target.
        tx.focused()
            .filter(|key| !key.starts_with('#'))
            .map(str::to_owned)
    }

    /// Index of the form field whose control key matches, for exact-field restoration.
    pub(super) fn plugin_form_field_index_for_key(&self, key: &str) -> Option<usize> {
        let entry = self.plugins.view.as_ref()?.top()?;
        let runecall_plugin_proto::ui::View::Form(form) = &entry.view else {
            return None;
        };
        form.fields
            .iter()
            .position(|field| crate::plugin_view::plugin_form_control_key(field) == key)
    }

    /// Return keyboard focus to a control key, re-asserting the model focus flags that
    /// Rune text inputs bind to so the requested control wins deterministically.
    pub(super) fn restore_plugin_focus_key(&mut self, key: &str, tx: &mut Tx) {
        self.search.query.focused = key == "query";
        if let Some(view) = self.plugins.view.as_mut() {
            for edit in view.form_edits.values_mut() {
                edit.focused = false;
            }
            if let Some(field_id) = key.strip_prefix("plugin-form-input-")
                && let Some(edit) = view.form_edits.get_mut(field_id)
            {
                edit.focused = true;
            }
        }
        if let Some(index) = self.plugin_form_field_index_for_key(key)
            && let Some(entry) = self.plugins.view.as_mut().and_then(|view| view.top_mut())
        {
            entry.form_focus_index = index;
        }
        tx.focus(key, false);
    }

    /// Index of the form field currently holding model focus, for exact-field restoration.
    pub(super) fn focused_plugin_form_field_index(&self) -> Option<usize> {
        let view = self.plugins.view.as_ref()?;
        let entry = view.top()?;
        let runecall_plugin_proto::ui::View::Form(form) = &entry.view else {
            return None;
        };
        form.fields.iter().position(|field| {
            view.form_edits
                .get(&field.id)
                .is_some_and(|edit| edit.focused)
        })
    }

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
        let Some(view) = self.plugins.view.as_mut() else {
            return;
        };
        if view.flattened_actions().is_empty() {
            self.animate_if_enabled(tx);
            return;
        }
        let return_focus = self.plugin_drawer_return_focus_key(tx);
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
        let before_identity = self.plugin_top_view_identity();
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

    pub(super) fn clear_plugin_query(&mut self, tx: &mut Tx) {
        let query = String::new();
        let request = {
            let Some(view) = self.plugins.view.as_mut() else {
                return;
            };
            let Some(entry) = view.top_mut() else {
                return;
            };
            entry.query.clear();
            entry.selected_index = 0;
            entry.scroll_offset = 0.0;
            entry.scroll_measured = false;
            if entry.client_filtering() {
                None
            } else {
                let view_id = entry.view_id().to_owned();
                let filter_id = entry.filter_id();
                view.generation = view.generation.wrapping_add(1);
                view.loading = true;
                Some((
                    view.plugin_id.clone(),
                    view.command_id.clone(),
                    view_id,
                    filter_id,
                    view.session_id,
                    view.generation,
                ))
            }
        };
        let focused = self.search.query.focused;
        let mut edit = TextEdit::new("");
        edit.focused = focused;
        self.search.query = edit;
        if let Some((plugin_id, command_id, view_id, filter_id, session_id, generation)) = request {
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
                        filter_id,
                    },
                });
        } else {
            self.queue_plugin_view_artwork();
        }
        self.animate_if_enabled(tx);
    }

    pub fn pop_plugin_level(&mut self, tx: &mut Tx) {
        let Some(view) = self.plugins.view.as_mut() else {
            return;
        };
        if view.stack.len() <= 1 {
            self.exit_plugin_view(tx);
            return;
        }
        let popped_view_id = view.active_view_id().unwrap_or_default().to_owned();
        view.stack.pop();
        view.refresh_loading_from_top();
        let active_view_id = view.active_view_id().unwrap_or_default().to_owned();
        let query = view
            .top()
            .map(|entry| entry.query.clone())
            .unwrap_or_default();
        view.action_panel_open = false;
        view.action_panel_index = 0;
        view.action_panel_return_focus = None;
        view.pending_confirm = None;
        view.generation = view.generation.wrapping_add(1);
        let session_id = view.session_id;
        let generation = view.generation;
        let plugin_id = view.plugin_id.clone();
        let command_id = view.command_id.clone();
        self.set_plugin_query_text(&query);
        self.sync_plugin_form_edits();
        if self.plugin_view_is_form() {
            self.focus_plugin_form_field(0, tx);
        } else {
            self.search.query.focused = true;
            tx.focus("query", false);
        }
        self.host.plugin_request(PluginHostRequest::EventNavPopped {
            plugin_id,
            session_id,
            generation,
            params: runecall_plugin_proto::rpc::NavPoppedParams {
                command_id,
                popped_view_id,
                active_view_id,
            },
        });
        self.animate_if_enabled(tx);
        self.queue_plugin_view_artwork();
    }

    pub(super) fn pop_plugin_to_root(&mut self, tx: &mut Tx) {
        let Some(view) = self.plugins.view.as_mut() else {
            return;
        };
        if view.stack.len() <= 1 {
            self.exit_plugin_view(tx);
            return;
        }
        let popped_view_id = view.active_view_id().unwrap_or_default().to_owned();
        view.stack.truncate(1);
        view.refresh_loading_from_top();
        let active_view_id = view.active_view_id().unwrap_or_default().to_owned();
        let query = view
            .top()
            .map(|entry| entry.query.clone())
            .unwrap_or_default();
        view.action_panel_open = false;
        view.action_panel_index = 0;
        view.action_panel_return_focus = None;
        view.pending_confirm = None;
        view.generation = view.generation.wrapping_add(1);
        let session_id = view.session_id;
        let generation = view.generation;
        let plugin_id = view.plugin_id.clone();
        let command_id = view.command_id.clone();
        self.set_plugin_query_text(&query);
        self.sync_plugin_form_edits();
        if self.plugin_view_is_form() {
            self.focus_plugin_form_field(0, tx);
        } else {
            self.search.query.focused = true;
            tx.focus("query", false);
        }
        self.host.plugin_request(PluginHostRequest::EventNavPopped {
            plugin_id,
            session_id,
            generation,
            params: runecall_plugin_proto::rpc::NavPoppedParams {
                command_id,
                popped_view_id,
                active_view_id,
            },
        });
        self.animate_if_enabled(tx);
        self.queue_plugin_view_artwork();
    }

    pub(super) fn sync_plugin_status_ticker(&self) {
        let active = self.visible
            && self.overlays.subview == Some(SubView::Plugin)
            && self
                .plugins
                .view
                .as_ref()
                .is_some_and(|view| view.status_bar_needs_ticker(self.settings.reduced_motion));
        self.host.set_plugin_status_ticker(active);
    }

    pub fn tick_plugin_status_viz(&mut self, tx: &mut Tx) {
        if !self.visible || self.overlays.subview != Some(SubView::Plugin) {
            self.host.set_plugin_status_ticker(false);
            return;
        }
        let reduced_motion = self.settings.reduced_motion;
        let Some(view) = self.plugins.view.as_mut() else {
            self.host.set_plugin_status_ticker(false);
            return;
        };
        if !view.status_bar_needs_ticker(reduced_motion) {
            self.host.set_plugin_status_ticker(false);
            return;
        }
        if !reduced_motion {
            self.plugins.viz_phase = self.plugins.viz_phase.wrapping_add(1);
        }
        let mut end_event = None;
        if let Some(bar) = &view.status_bar
            && let Some(rate) = bar.progress_per_sec
            && rate > 0.0
        {
            if bar.progress.is_some() {
                view.status_bar_progress_offset =
                    (view.status_bar_progress_offset + rate * 0.033).min(1.0);
            }
            if bar.elapsed_secs.is_some() {
                view.status_bar_elapsed_offset_secs += 0.033;
            }
            if view.status_bar_elapsed_past_end() {
                view.status_bar_end_notified = true;
                end_event = Some((
                    view.plugin_id.clone(),
                    view.session_id,
                    view.generation,
                    view.command_id.clone(),
                    view.active_view_id().unwrap_or_default().to_owned(),
                    view.selected_item_id(),
                ));
            }
        }
        if let Some((plugin_id, session_id, generation, command_id, view_id, item_id)) = end_event {
            self.host
                .plugin_request(PluginHostRequest::EventActionInvoked {
                    plugin_id,
                    session_id,
                    generation,
                    params: ActionInvokedParams {
                        command_id,
                        view_id,
                        item_id,
                        action_id: "__status_bar_elapsed_end".to_owned(),
                        payload: serde_json::Value::Null,
                    },
                });
        }
        self.animate_if_enabled(tx);
    }
}
