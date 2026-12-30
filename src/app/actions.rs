use super::AppState;
use super::canonical_usage_id;
use super::preview_line;
use crate::model::Action;
use crate::model::BuiltinAction;
use crate::model::LaunchTarget;
use crate::model::Notice;
use crate::model::ResultRow;
use crate::model::Scope;
use crate::model::ScriptOutputMode;
use crate::plugins::PluginHostRequest;
use rune::Tx;
use runecall_plugin_proto::manifest::CommandMode;
use runecall_plugin_proto::rpc::CommandIndexSyncParams;
use std::path::PathBuf;

impl AppState {
    pub(super) fn context_path(&self, row: &ResultRow) -> Option<PathBuf> {
        match &row.action {
            Action::Launch { target, .. } => target.physical_path().cloned(),
            Action::OpenFile { path } | Action::BrowseFolder { path } => Some(path.clone()),
            Action::PasteClipboard { id, .. } => {
                let clip = self
                    .clipboard
                    .store
                    .read()
                    .entries
                    .iter()
                    .find(|c| &c.id == id)
                    .cloned();
                let clip = clip?;
                let file = clip.image_file?;
                if !crate::clipboard::is_safe_image_filename(&file) {
                    return None;
                }
                self.paths.clipboard_images.as_ref().map(|d| d.join(file))
            }
            _ => None,
        }
    }

    // ---- Activation / actions ----------------------------------------------------------------

    pub fn activate_index(&mut self, index: usize, tx: &mut Tx) {
        if self.overlays.modal.is_open()
            || self.overlays.subview.is_some()
            || index >= self.search.results.len()
        {
            return;
        }
        self.search.selected = index;
        self.overlays.panel_open = false;
        self.overlays.context_menu = None;
        self.activate_selected(tx);
    }

    pub fn activate_selected(&mut self, tx: &mut Tx) {
        if self.overlays.modal.is_open() || self.overlays.subview.is_some() {
            return;
        }
        if self.overlays.panel_open {
            self.activate_panel(tx);
            return;
        }
        if self.overlays.context_menu.is_some() {
            self.activate_context_menu(tx);
            return;
        }
        if self.handle_incomplete_invocation_submit(tx) {
            return;
        }
        let Some(row) = self.search.results.get(self.search.selected).cloned() else {
            return;
        };
        self.run_action(row.id, row.action, tx);
    }

    /// Called by the query field's submit handler (Enter).
    pub fn submit(&mut self, tx: &mut Tx) {
        if self.overlays.modal.is_open() {
            return;
        }
        if self.overlays.subview.is_some() {
            self.subview_submit(tx);
            return;
        }
        if self.overlays.panel_open {
            self.activate_panel(tx);
        } else if self.overlays.context_menu.is_some() {
            self.activate_context_menu(tx);
        } else if self.selected_weather_card() {
            self.open_weather_view(tx);
        } else {
            self.activate_selected(tx);
        }
    }

    /// `Ctrl+Enter`: copy-only for clipboard items (never paste), or open the detached
    /// file preview for files and folders.
    pub fn ctrl_enter_selected(&mut self, tx: &mut Tx) -> bool {
        if self.overlays.panel_open
            || self.overlays.context_menu.is_some()
            || self.overlays.subview.is_some()
            || self.overlays.modal.is_open()
        {
            return false;
        }
        let Some(row) = self.selected_row().cloned() else {
            return false;
        };
        match row.action {
            Action::PasteClipboard { id, text } => {
                self.copy_clipboard_item(&id, &text, "Copied", tx);
                true
            }
            Action::PasteSnippet { id, text, .. } => {
                if let Some(args) = self.snippet_args_complete(&id) {
                    let (expanded, _) = self.expand_snippet(&text, &args);
                    self.copy_with_hud(&expanded, "Copied snippet", tx);
                } else {
                    self.handle_incomplete_invocation_submit(tx);
                }
                true
            }
            Action::CopyCalculator {
                ref expression,
                ref value,
                ..
            } => {
                let value = value.clone();
                let _ = expression;
                self.record_eval_row(&row);
                match self.settings.evaluation.ctrl_enter_action {
                    crate::eval::EvalCtrlEnter::Paste => {
                        let restore_previous = self.visible;
                        self.hide(tx);
                        match self.host.paste_text(&value, 0, restore_previous) {
                            Ok(()) => self.host.show_hud("Pasted", &value),
                            Err(err) => {
                                let _ = self.host.copy_text(&value);
                                self.host.show_hud("Copied - couldn't paste here", &err);
                            }
                        }
                    }
                    crate::eval::EvalCtrlEnter::PutInSearchBar => {
                        self.apply_query_prefix(&value, tx);
                    }
                }
                true
            }
            Action::PasteEmoji { ch, .. } => {
                self.copy_with_hud(&ch, "Copied emoji", tx);
                true
            }
            Action::OpenFile { .. } | Action::BrowseFolder { .. } => {
                self.open_preview_window();
                true
            }
            _ => false,
        }
    }

    pub(super) fn run_action(&mut self, row_id: String, action: Action, tx: &mut Tx) {
        match action {
            Action::Launch { name, target } => {
                let id = canonical_usage_id(&row_id).into_owned();
                self.record_usage(&id);
                if let LaunchTarget::Workflow(workflow) = target {
                    self.run_workflow(name, workflow, tx);
                } else if matches!(
                    target,
                    LaunchTarget::Script { output, .. } if output.captures_output()
                ) {
                    self.start_script_command(name, target, tx);
                } else {
                    let restore_previous = self.visible;
                    self.hide(tx);
                    if let Err(err) = self.host.launch(&target, restore_previous) {
                        let missing_shortcut = match &target {
                            LaunchTarget::Shortcut(path)
                                if self.host.shortcut_target_missing(path) =>
                            {
                                Some(path.clone())
                            }
                            _ => None,
                        };
                        if let Some(path) = missing_shortcut
                            && self.remove_catalog_app_for_shortcut(&path)
                        {
                            self.host.refresh_apps();
                            self.reopen_with_notice(
                                Notice::info(format!(
                                    "{name} is no longer installed - removed from results"
                                )),
                                tx,
                            );
                            self.invalidate_snapshot();
                            self.recompute(false);
                            tx.focus("query", false);
                        } else {
                            self.reopen_with_error(format!("Could not launch: {err}"), tx);
                        }
                    }
                }
            }
            Action::PluginCommand {
                plugin_id,
                command_id,
                mode,
                title,
            } => match mode {
                CommandMode::View => {
                    self.open_plugin_command(plugin_id, command_id, title, tx);
                }
                CommandMode::NoView => {
                    self.record_usage(&format!("plugin:{plugin_id}:{command_id}"));
                    self.run_plugin_no_view(plugin_id, command_id);
                }
                CommandMode::Index => {
                    self.record_usage(&format!("plugin:{plugin_id}:{command_id}"));
                    self.host
                        .plugin_request(PluginHostRequest::CommandIndexSync {
                            plugin_id,
                            params: CommandIndexSyncParams { command_id },
                        });
                }
            },
            Action::PluginIndexEntry { plugin_id, entry } => {
                self.record_usage(&format!("plugin-index:{plugin_id}:{}", entry.id));
                self.execute_plugin_index_entry(plugin_id, entry, tx);
            }
            Action::OpenFile { path } => {
                self.record_usage(&row_id);
                self.hide(tx);
                if let Err(err) = self.host.open_path(&path) {
                    self.reopen_with_error(format!("Could not open file: {err}"), tx);
                }
            }
            Action::BrowseFolder { path } => {
                self.record_usage(&row_id);
                self.browse_folder(&path, tx);
            }
            Action::FocusWindow { hwnd, .. } => {
                self.hide(tx);
                if let Err(err) = self.host.focus_window(hwnd) {
                    self.reopen_with_error(format!("Could not switch window: {err}"), tx);
                }
            }
            Action::PasteClipboard { id, text } => {
                self.paste_clipboard_item(&id, &text, 0, tx);
            }
            Action::CopyCalculator {
                expression, value, ..
            } => {
                if let Some(eval) = self
                    .search
                    .results
                    .iter()
                    .find(|r| r.id == row_id)
                    .and_then(|r| r.eval.as_ref())
                    && !eval.is_loading()
                {
                    if let Some((url, _)) = eval.external_url()
                        && value.trim().is_empty()
                    {
                        let url = url.to_owned();
                        let restore_previous = self.visible;
                        self.hide(tx);
                        if let Err(err) =
                            self.host.launch(&LaunchTarget::Url(url), restore_previous)
                        {
                            self.reopen_with_error(format!("Could not open link: {err}"), tx);
                        }
                        return;
                    }
                    self.eval.history.record(eval, self.now);
                    self.persist_eval_history();
                    self.invalidate_snapshot();
                } else if !value.trim().is_empty() {
                    self.eval.history.record_raw(
                        crate::eval::EvalModule::Math,
                        &expression,
                        &expression,
                        &value,
                        &value,
                        self.now,
                    );
                    self.persist_eval_history();
                    self.invalidate_snapshot();
                }
                if !value.trim().is_empty() {
                    self.copy_with_hud(&value, "Copied result", tx);
                }
            }
            Action::PasteEmoji { ch, name } => {
                self.record_usage(&row_id);
                match self.host.copy_text(&ch) {
                    Ok(()) => {
                        self.hide(tx);
                        self.host.show_hud("Copied Emoji", &format!("{ch} {name}"));
                    }
                    Err(err) => {
                        if !self.open_dependency_for_error("Copy to clipboard", &err, tx) {
                            self.overlays.notice =
                                Some(Notice::error(format!("Could not copy emoji: {err}")));
                        }
                    }
                }
            }
            Action::PasteSnippet { id, text, .. } => {
                let Some(args) = self.snippet_args_complete(&id) else {
                    self.handle_incomplete_invocation_submit(tx);
                    return;
                };
                self.record_usage(&id);
                let (expanded, cursor_left) = self.expand_snippet(&text, &args);
                match self.host.copy_text(&expanded) {
                    Ok(()) => {
                        let restore_previous = self.visible;
                        self.hide(tx);
                        match self
                            .host
                            .paste_text(&expanded, cursor_left, restore_previous)
                        {
                            Ok(()) => self
                                .host
                                .show_hud("Pasted snippet", preview_line(&expanded, 60).as_str()),
                            Err(err) => {
                                self.host.show_hud("Copied - couldn't paste here", &err);
                            }
                        }
                    }
                    Err(err) => {
                        if !self.open_dependency_for_error("Copy to clipboard", &err, tx) {
                            self.overlays.notice =
                                Some(Notice::error(format!("Could not copy: {err}")));
                        }
                    }
                }
            }
            Action::PasteStackNext => {
                self.paste_next_stack(tx);
            }
            Action::SearchWeb { query } => {
                self.hide(tx);
                if let Err(err) = self.host.search_web(&query) {
                    self.reopen_with_error(format!("Could not open browser: {err}"), tx);
                }
            }
            Action::CompleteQuery { query } => {
                self.apply_query_prefix(&query, tx);
            }
            Action::Timer(timer_action) => {
                self.run_timer_action(timer_action, tx);
            }
            Action::Brightness(action) => {
                self.run_brightness_action(action, tx);
            }
            Action::Audio(action) => {
                self.run_audio_action(action, tx);
            }
            Action::Media(action) => {
                self.run_media_action(action, tx);
            }
            Action::RunCommand { command } => {
                self.record_usage(&row_id);
                let restore_previous = self.visible;
                self.hide(tx);
                let target = LaunchTarget::Script {
                    program: "cmd.exe".into(),
                    args: vec!["/C".into(), command],
                    cwd: None,
                    output: ScriptOutputMode::Silent,
                    pattern: None,
                };
                if let Err(err) = self.host.launch(&target, restore_previous) {
                    self.reopen_with_error(format!("Could not run command: {err}"), tx);
                }
            }
            Action::Builtin(action) => {
                match action {
                    BuiltinAction::SwitchScope(scope) if scope != Scope::All => {
                        self.record_usage(&format!("view:{}", scope.key()));
                    }
                    BuiltinAction::SwitchScope(_)
                    | BuiltinAction::Quit
                    | BuiltinAction::ClearClipboard
                    | BuiltinAction::ReloadCatalog => {}
                    BuiltinAction::System(sys) if sys.destructive() => {}
                    _ => {
                        let id = canonical_usage_id(&row_id).into_owned();
                        self.record_usage(&id);
                    }
                }
                self.run_builtin(action, tx);
            }
        }
    }

    // ---- Path browsing & file actions ------------------------------------------------------
}
