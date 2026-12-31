use super::AppState;
use super::plugin_notice_from_toast;
use crate::model::Notice;
use crate::model::SubView;
use crate::plugins::PluginHostEvent;
use crate::plugins::PluginHostRequest;
use rune::TextEdit;
use rune::Tx;
use runecall_plugin_proto::rpc::SearchChangedParams;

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
                    } else if view.context_menu.is_some() {
                        view.context_menu_return_focus.clone()
                    } else {
                        None
                    }
                });
                let drawer_before_identity = self.plugin_top_view_identity();
                let mut frame = *frame;
                let reset_stack_for_reopen = self.plugins.view.as_mut().is_some_and(|view| {
                    let is_reopen = view.pending_reopen_generation == Some(generation);
                    if is_reopen {
                        view.pending_reopen_generation = None;
                    }
                    is_reopen
                        && frame.view.is_some()
                        && matches!(
                            frame.nav,
                            runecall_plugin_proto::ui::NavDirective::Replace
                                | runecall_plugin_proto::ui::NavDirective::PopToRoot
                        )
                });
                let effect = {
                    let view = self.plugins.view.as_mut().expect("checked above");
                    if reset_stack_for_reopen {
                        view.stack.clear();
                        if frame.nav == runecall_plugin_proto::ui::NavDirective::PopToRoot {
                            frame.nav = runecall_plugin_proto::ui::NavDirective::Replace;
                        }
                    }
                    view.apply_frame(frame)
                };
                if reset_stack_for_reopen {
                    tx.scroll_to_instant("plugin-scroll", 0.0, 0.0);
                }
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
                    self.retain_active_plugin_view();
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
                if new_top_is_form
                    && (reset_stack_for_reopen || !prev_top_is_form || prev_top_id != new_top_id)
                {
                    self.focus_plugin_form_field(0, tx);
                } else if prev_top_is_form && !new_top_is_form {
                    self.search.query.focused = true;
                    tx.focus("query", false);
                }
                // Restore the pre-drawer focus when the frame closed the drawer. Form-ness
                // transitions run their own focus handling above; same-view frames and
                // navigation between non-form views (where HEAD kept focus on the query
                // throughout) restore the recorded key instead of orphaning focus. A reopen
                // stack reset replaces the entire history, so never restore an old view's key.
                let view_changed = self.plugin_top_view_identity() != drawer_before_identity;
                let nav_between_non_forms = view_changed && !prev_top_is_form && !new_top_is_form;
                if let Some(key) = drawer_return_focus
                    && self
                        .plugins
                        .view
                        .as_ref()
                        .is_some_and(|view| !view.action_panel_open && view.context_menu.is_none())
                {
                    if reset_stack_for_reopen {
                        if !new_top_is_form {
                            self.search.query.focused = true;
                            tx.focus("query", false);
                        }
                    } else if !view_changed || nav_between_non_forms {
                        self.restore_plugin_focus_key(&key, tx);
                    }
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
                        if view.pending_reopen_generation == Some(generation) {
                            view.pending_reopen_generation = None;
                        }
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
            entry.scroll.restart();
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

    pub(super) fn set_plugin_query_text(&mut self, text: &str) {
        let focused = self.search.query.focused;
        let mut edit = TextEdit::new(text);
        edit.focused = focused;
        self.search.query = edit;
    }
}
