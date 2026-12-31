use super::AppState;
use crate::model::LaunchTarget;
use crate::model::Notice;
use crate::model::SubView;
use crate::plugins::PluginHostRequest;
use crate::plugins::ui_state::PluginViewState;
use rune::TextEdit;
use rune::Tx;
use runecall_plugin_proto::manifest::CommandMode;
use runecall_plugin_proto::rpc::CommandIndexSyncParams;
use runecall_plugin_proto::rpc::CommandNoViewParams;
use runecall_plugin_proto::rpc::CommandOpenParams;
use runecall_plugin_proto::rpc::ReopenedParams;
use runecall_plugin_proto::ui::ActionKind as PluginActionKind;
use runecall_plugin_proto::ui::View as PluginView;

impl AppState {
    pub fn open_plugin_command(
        &mut self,
        plugin_id: String,
        command_id: String,
        _title: String,
        tx: &mut Tx,
    ) {
        self.open_plugin_command_with_query(plugin_id, command_id, _title, String::new(), tx);
    }

    pub fn open_plugin_command_with_query(
        &mut self,
        plugin_id: String,
        command_id: String,
        _title: String,
        query: String,
        tx: &mut Tx,
    ) {
        if self.try_reattach_retained_plugin_view(&plugin_id, &command_id, &query, Some(tx)) {
            return;
        }
        self.prepare_plugin_command_state(plugin_id.clone(), command_id.clone(), query.clone());
        tx.focus("query", false);
        self.send_plugin_command_open(plugin_id, command_id, query);
    }

    pub(super) fn open_plugin_command_without_tx(
        &mut self,
        plugin_id: String,
        command_id: String,
        query: String,
    ) {
        if self.try_reattach_retained_plugin_view(&plugin_id, &command_id, &query, None) {
            return;
        }
        self.prepare_plugin_command_state(plugin_id.clone(), command_id.clone(), query.clone());
        self.send_plugin_command_open(plugin_id, command_id, query);
    }

    pub(super) fn alloc_plugin_session_id(&mut self) -> u64 {
        let session_id = self.plugins.next_session_id;
        self.plugins.next_session_id = self.plugins.next_session_id.wrapping_add(1).max(1);
        session_id
    }

    fn clear_transient_plugin_overlays(view: &mut PluginViewState) {
        view.action_panel_open = false;
        view.action_panel_index = 0;
        view.action_panel_return_focus = None;
        view.context_menu = None;
        view.context_menu_scroll_fades = crate::app::ScrollFades::default();
        view.context_menu_return_focus = None;
        view.pending_confirm = None;
        view.toast = None;
        view.pending_status_action_id = None;
        view.pending_reopen_generation = None;
        view.retained_at = None;
        view.action_took_focus = false;
    }

    /// Take `self.plugins.view` and stash it in `retained_views` when the plugin is enabled,
    /// marked `keep_loaded`, has a mounted stack, and is not showing an error state.
    pub(super) fn retain_active_plugin_view(&mut self) {
        let Some(mut view) = self.plugins.view.take() else {
            return;
        };
        let should_retain = self.plugin_is_enabled(&view.plugin_id)
            && self.plugin_keep_loaded(&view.plugin_id)
            && !view.stack.is_empty()
            && view.error.is_none()
            && !view.loading
            && !view.retained_loading
            && !view
                .top()
                .is_some_and(|entry| crate::plugins::ui_state::view_is_loading(&entry.view));
        if !should_retain {
            return;
        }
        Self::clear_transient_plugin_overlays(&mut view);
        view.loading = false;
        view.retained_loading = false;
        view.retained_at = Some(std::time::Instant::now());
        if let Some(entry) = view.top_mut() {
            entry.auto_loading = false;
            entry.auto_loading_query = None;
        }
        let key = (view.plugin_id.clone(), view.command_id.clone());
        self.plugins.retained_views.insert(key, view);
    }

    fn transition_to_plugin_subview(&mut self) {
        let previous = self.overlays.subview;
        if previous == Some(SubView::ScriptOutput) {
            self.abort_script_view();
        }
        self.reset_panel_state();
        self.overlays.subview = Some(SubView::Plugin);
        self.overlays.notice = None;
        self.scroll.settings.reset();
        self.scroll.eval_history.reset();
        self.scroll.palette.reset();
        self.overlays.palette_selected = 0;
        if previous == Some(SubView::ScreenOcr) {
            self.scroll.screen_ocr.reset();
        }
        self.rebuild_entries();
        self.refresh_panel_actions();
    }

    fn try_reattach_retained_plugin_view(
        &mut self,
        plugin_id: &str,
        command_id: &str,
        query: &str,
        tx: Option<&mut Tx>,
    ) -> bool {
        let key = (plugin_id.to_owned(), command_id.to_owned());
        if !query.is_empty()
            || !self.plugin_is_enabled(plugin_id)
            || !self.plugin_keep_loaded(plugin_id)
        {
            self.plugins.retained_views.remove(&key);
            return false;
        }
        let Some(mut view) = self.plugins.retained_views.remove(&key) else {
            return false;
        };
        if view.stack.is_empty() || view.error.is_some() {
            return false;
        }
        self.retain_active_plugin_view();
        self.record_usage(&format!("plugin:{plugin_id}:{command_id}"));
        let retained_at = view.retained_at.take();
        Self::clear_transient_plugin_overlays(&mut view);
        if let Some(hidden_since) = retained_at
            && let Some(bar) = &view.status_bar
            && let Some(rate) = bar.progress_per_sec
            && rate > 0.0
        {
            let hidden_secs = hidden_since.elapsed().as_secs_f32();
            if let Some(base) = bar.progress {
                let max_offset = (1.0 - base).max(0.0);
                view.status_bar_progress_offset =
                    (view.status_bar_progress_offset + rate * hidden_secs).min(max_offset);
            }
            if bar.elapsed_secs.is_some() {
                view.status_bar_elapsed_offset_secs += hidden_secs;
            }
        }
        view.loading = false;
        view.retained_loading = false;
        view.generation = view.generation.wrapping_add(1);
        view.pending_reopen_generation = Some(view.generation);
        if let Some(entry) = view.top_mut() {
            entry.auto_loading = false;
            entry.auto_loading_query = None;
        }
        let session_id = view.session_id;
        let generation = view.generation;
        let active_view_id = view.active_view_id().unwrap_or_default().to_owned();
        let (
            top_query,
            is_form,
            form_focus_index,
            scroll_offset,
            showing_detail,
            split_detail_scroll_offset,
            is_detail,
            detail_meta_scroll_offset,
        ) = view
            .top()
            .map(|entry| {
                (
                    entry.query.clone(),
                    matches!(entry.view, PluginView::Form(_)),
                    entry.form_focus_index,
                    entry.scroll.offset(),
                    entry.showing_detail,
                    entry.split_detail_scroll.offset(),
                    matches!(entry.view, PluginView::Detail(_)),
                    entry.detail_meta_scroll.offset(),
                )
            })
            .unwrap_or_default();
        self.plugins.view = Some(view);
        let len = top_query.len();
        self.search.query = TextEdit::new(&top_query);
        self.search.query.anchor = len;
        self.search.query.focus = len;
        self.search.query.focused = !is_form;
        self.transition_to_plugin_subview();
        self.sync_plugin_form_edits();
        self.sync_plugin_status_ticker();
        self.queue_plugin_view_artwork();
        if let Some(tx) = tx {
            if is_form {
                self.focus_plugin_form_field_when_shown(form_focus_index, tx);
            } else {
                tx.focus("query", false);
            }
            if scroll_offset > 0.0 {
                tx.scroll_to_instant("plugin-scroll", 0.0, scroll_offset);
            }
            if showing_detail && split_detail_scroll_offset > 0.0 {
                tx.scroll_to_instant(
                    "plugin-split-detail-scroll",
                    0.0,
                    split_detail_scroll_offset,
                );
            }
            if is_detail && detail_meta_scroll_offset > 0.0 {
                tx.scroll_to_instant("plugin-detail-meta-scroll", 0.0, detail_meta_scroll_offset);
            }
        }
        self.host.plugin_request(PluginHostRequest::EventReopened {
            plugin_id: plugin_id.to_owned(),
            session_id,
            generation,
            params: ReopenedParams {
                command_id: command_id.to_owned(),
                active_view_id,
            },
        });
        true
    }

    pub(super) fn prepare_plugin_command_state(
        &mut self,
        plugin_id: String,
        command_id: String,
        query: String,
    ) {
        let same_command = self
            .plugins
            .view
            .as_ref()
            .is_some_and(|view| view.plugin_id == plugin_id && view.command_id == command_id);
        if same_command {
            self.plugins.view = None;
        } else {
            self.retain_active_plugin_view();
        }
        self.plugins
            .retained_views
            .remove(&(plugin_id.clone(), command_id.clone()));
        self.record_usage(&format!("plugin:{plugin_id}:{command_id}"));
        let plugin_name = self
            .plugins
            .installed
            .iter()
            .find(|plugin| plugin.manifest.id == plugin_id)
            .map(|plugin| plugin.manifest.name.clone())
            .unwrap_or_else(|| plugin_id.clone());
        let mut view = PluginViewState::new(plugin_id, plugin_name, command_id);
        view.session_id = self.alloc_plugin_session_id();
        view.generation = 1;
        view.loading = true;
        view.initial_query = (!query.is_empty()).then_some(query.clone());
        self.plugins.view = Some(view);
        self.sync_plugin_status_ticker();
        self.search.query = TextEdit::new(&query);
        self.search.query.focused = true;
        self.transition_to_plugin_subview();
    }

    pub(super) fn send_plugin_command_open(
        &mut self,
        plugin_id: String,
        command_id: String,
        query: String,
    ) {
        let (session_id, generation) = self
            .plugins
            .view
            .as_ref()
            .map(|view| (view.session_id, view.generation))
            .unwrap_or((0, 1));
        self.host.plugin_request(PluginHostRequest::CommandOpen {
            plugin_id,
            session_id,
            generation,
            params: CommandOpenParams {
                command_id,
                query,
                arguments: serde_json::Value::Null,
            },
        });
    }

    pub(super) fn plugin_command_for_prefix(
        &self,
        text: &str,
    ) -> Option<(String, String, String, String)> {
        let plugins = self.enabled_plugins();
        let (plugin, command, rest) = crate::plugins::route_plugin_prefix(
            text,
            &plugins,
            &self.local.view_keywords,
            &self.local.plugin_keywords,
        )?;
        Some((
            plugin.manifest.id.clone(),
            command.id.clone(),
            command.title.clone(),
            rest.to_owned(),
        ))
    }

    pub fn run_plugin_no_view(&mut self, plugin_id: String, command_id: String) {
        self.host.plugin_request(PluginHostRequest::CommandNoView {
            plugin_id,
            params: CommandNoViewParams {
                command_id,
                arguments: serde_json::Value::Null,
            },
        });
    }

    pub(super) fn open_plugin_uri_for(&mut self, plugin_id: &str, uri: &str, tx: &mut Tx) {
        let Some(permissions) = self.plugin_permissions(plugin_id) else {
            self.plugin_toast_error("Plugin is no longer available", tx);
            return;
        };
        if let Err(error) = crate::plugins::permissions::check_open_uri(&permissions, uri) {
            self.plugin_toast_error(format!("Could not open link: {error}"), tx);
            return;
        }
        let restore_previous = self.visible;
        self.hide(tx);
        if let Err(error) = self
            .host
            .launch(&LaunchTarget::Url(uri.to_owned()), restore_previous)
        {
            self.reopen_with_error(format!("Could not open link: {error}"), tx);
        }
    }

    pub(crate) fn paste_external_text(&mut self, text: &str, tx: &mut Tx) {
        match self.host.copy_text(text) {
            Ok(()) => {
                let restore_previous = self.visible;
                self.hide(tx);
                if let Err(error) = self.host.paste_text(text, 0, restore_previous) {
                    self.host.show_hud("Copied - couldn't paste here", &error);
                }
            }
            Err(error) => self.plugin_toast_error(format!("Could not copy: {error}"), tx),
        }
    }

    pub(super) fn check_plugin_clipboard_allowed(&self, plugin_id: &str) -> bool {
        let Some(plugin) = self
            .plugins
            .installed
            .iter()
            .find(|plugin| plugin.manifest.id == plugin_id)
        else {
            return false;
        };
        crate::plugins::permissions::check_clipboard(&plugin.manifest.permissions).is_ok()
    }

    pub fn execute_plugin_index_entry(
        &mut self,
        plugin_id: String,
        entry: runecall_plugin_proto::rpc::IndexEntry,
        tx: &mut Tx,
    ) {
        match entry.action {
            PluginActionKind::OpenUri { uri } => {
                self.open_plugin_uri_for(&plugin_id, &uri, tx);
            }
            PluginActionKind::CopyText { text, conceal } => {
                if !self.check_plugin_clipboard_allowed(&plugin_id) {
                    self.overlays.notice = Some(Notice::error(
                        "Plugin is not permitted to access the clipboard",
                    ));
                    return;
                }
                let title = if conceal {
                    "Copied privately"
                } else {
                    "Copied"
                };
                self.copy_with_hud(&text, title, tx);
            }
            PluginActionKind::PasteText { text } => {
                if !self.check_plugin_clipboard_allowed(&plugin_id) {
                    self.overlays.notice = Some(Notice::error(
                        "Plugin is not permitted to access the clipboard",
                    ));
                    return;
                }
                self.paste_external_text(&text, tx);
            }
            PluginActionKind::Callback { payload } => {
                let Some(command_id) = payload
                    .get("command_id")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned)
                else {
                    return;
                };
                let Some(plugin) = self
                    .plugins
                    .installed
                    .iter()
                    .find(|plugin| plugin.manifest.id == plugin_id)
                    .cloned()
                else {
                    return;
                };
                let Some(command) = plugin
                    .manifest
                    .commands
                    .iter()
                    .find(|command| command.id == command_id)
                    .cloned()
                else {
                    return;
                };
                let arguments = payload
                    .get("arguments")
                    .cloned()
                    .unwrap_or(serde_json::Value::Null);
                match command.mode {
                    CommandMode::View => {
                        let query = payload
                            .get("query")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        let mut view = PluginViewState::new(
                            plugin_id.clone(),
                            plugin.manifest.name.clone(),
                            command_id.clone(),
                        );
                        view.session_id = self.alloc_plugin_session_id();
                        view.generation = 1;
                        view.loading = true;
                        view.initial_query = (!query.is_empty()).then_some(query.clone());
                        let session_id = view.session_id;
                        let generation = view.generation;
                        let same_command = self.plugins.view.as_ref().is_some_and(|active| {
                            active.plugin_id == plugin_id && active.command_id == command_id
                        });
                        if same_command {
                            self.plugins.view = None;
                        } else {
                            self.retain_active_plugin_view();
                        }
                        self.plugins
                            .retained_views
                            .remove(&(plugin_id.clone(), command_id.clone()));
                        self.plugins.view = Some(view);
                        self.search.query = TextEdit::new(query.clone());
                        self.search.query.focused = true;
                        self.open_subview(SubView::Plugin, tx);
                        self.host.plugin_request(PluginHostRequest::CommandOpen {
                            plugin_id,
                            session_id,
                            generation,
                            params: CommandOpenParams {
                                command_id,
                                query,
                                arguments,
                            },
                        });
                    }
                    CommandMode::NoView => {
                        self.host.plugin_request(PluginHostRequest::CommandNoView {
                            plugin_id,
                            params: CommandNoViewParams {
                                command_id,
                                arguments,
                            },
                        });
                    }
                    CommandMode::Index => {
                        self.host
                            .plugin_request(PluginHostRequest::CommandIndexSync {
                                plugin_id,
                                params: CommandIndexSyncParams { command_id },
                            });
                    }
                }
            }
            PluginActionKind::Pop
            | PluginActionKind::PopToRoot
            | PluginActionKind::ToggleDetail
            | PluginActionKind::SubmitForm => {}
        }
    }
}
