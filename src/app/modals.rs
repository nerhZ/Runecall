use super::AppState;
use super::app_uninstall_request;
use super::ctrl_char;
use super::packaged_family_prefix;
use crate::model::Modal;
use crate::model::Notice;
use crate::model::SystemAction;
use crate::platform::ClipboardCommand;
use crate::platform::UninstallOutcome;
use rune::Key;
use rune::KeyEvent;
use rune::Tx;
use std::path::Path;
use std::path::PathBuf;

impl AppState {
    pub fn open_clear_modal(&mut self, tx: &mut Tx) {
        if self.clipboard.store.is_empty() {
            self.overlays.modal = Modal::None;
            self.settings_ui.modal_in_settings = false;
            self.set_notice_for_tx(Some(Notice::info("Clipboard history is already empty")), tx);
            return;
        }
        self.settings_ui.modal_in_settings = self.in_settings_window(tx);
        self.overlays.modal = Modal::ClearClipboard;
        self.overlays.panel_open = false;
        self.overlays.context_menu = None;
        self.set_notice_for_tx(None, tx);
        tx.focus_when_shown("modal-clear", true);
    }

    pub fn open_patch_notes(&mut self, tx: &mut Tx) {
        self.settings_ui.modal_in_settings = self.in_settings_window(tx);
        self.overlays.modal = Modal::PatchNotes;
        self.overlays.panel_open = false;
        self.overlays.context_menu = None;
        self.set_notice_for_tx(None, tx);
        self.scroll.patch_notes.reset();
        tx.focus_when_shown("patch-notes-dialog", true);
    }

    pub fn open_dependency_modal(&mut self, prompt: crate::model::DependencyPrompt, tx: &mut Tx) {
        let focus_key = if prompt.command.is_some() {
            "dependency-copy"
        } else {
            "dependency-close"
        };
        self.reopen_overlay_preserving(tx);
        self.overlays.modal = Modal::MissingDependencies(prompt);
        self.overlays.panel_open = false;
        self.overlays.context_menu = None;
        self.overlays.notice = None;
        tx.focus_when_shown(focus_key, true);
    }

    pub(super) fn missing_dependencies_prompt(
        &self,
        feature: &str,
        tools: &[String],
    ) -> crate::model::DependencyPrompt {
        let refs: Vec<&str> = tools.iter().map(String::as_str).collect();
        let command = self.host.dependency_install_command(&refs);
        crate::platform::dependency_prompt(feature, tools, command)
    }

    /// Open the missing-dependencies modal when `error` is a Linux missing-helper failure.
    pub(super) fn open_dependency_for_error(
        &mut self,
        feature: &str,
        error: &str,
        tx: &mut Tx,
    ) -> bool {
        let tools = self.host.missing_tools_for_error(error);
        if !tools.is_empty() {
            let prompt = self.missing_dependencies_prompt(feature, &tools);
            self.open_dependency_modal(prompt, tx);
            return true;
        }
        false
    }

    /// Convert the current error notice into the dependency modal when it reports a missing tool.
    pub(super) fn promote_notice_to_dependency_modal(
        &mut self,
        feature: &str,
        tx: &mut Tx,
    ) -> bool {
        let message = match self.overlays.notice.as_ref() {
            Some(notice) if notice.tone == crate::model::NoticeTone::Error => notice.text.clone(),
            _ => return false,
        };
        self.open_dependency_for_error(feature, &message, tx)
    }

    pub fn copy_dependency_command(&mut self, _tx: &mut Tx) {
        let command = match &self.overlays.modal {
            Modal::MissingDependencies(prompt) => match &prompt.command {
                Some(command) => command.clone(),
                None => return,
            },
            _ => return,
        };
        match self.host.copy_text(&command) {
            Ok(()) => {
                if let Modal::MissingDependencies(prompt) = &mut self.overlays.modal {
                    prompt.copied = true;
                    prompt.copy_error = None;
                }
            }
            Err(err) => {
                if let Modal::MissingDependencies(prompt) = &mut self.overlays.modal {
                    prompt.copied = false;
                    prompt.copy_error = Some(err);
                }
            }
        }
    }

    /// Ctrl+C in the missing-dependencies modal copies the install command.
    pub fn handle_dependency_modal_shortcut(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !matches!(self.overlays.modal, Modal::MissingDependencies(_)) {
            return false;
        }
        if ctrl_char(ev) == Some('c') {
            self.copy_dependency_command(tx);
            return true;
        }
        false
    }

    /// Keyboard controls for the patch notes modal: Enter closes, Up/Down scroll the notes.
    pub fn handle_patch_notes_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.overlays.modal != Modal::PatchNotes || ev.mods.ctrl || ev.mods.cmd || ev.mods.alt {
            return false;
        }
        match ev.key {
            Key::Enter => {
                self.cancel_modal(tx);
                true
            }
            Key::Up => {
                self.scroll_patch_notes(-72.0, tx);
                true
            }
            Key::Down => {
                self.scroll_patch_notes(72.0, tx);
                true
            }
            _ => false,
        }
    }

    pub(super) fn scroll_patch_notes(&mut self, delta: f32, tx: &mut Tx) {
        let target = self.scroll.patch_notes.scroll_target_by(delta);
        if self.settings.reduced_motion {
            tx.scroll_to_instant("patch-notes-scroll", 0.0, target);
        } else {
            tx.scroll_to("patch-notes-scroll", 0.0, target);
        }
        tx.live_only();
    }

    pub(super) fn mark_patch_notes_seen(&mut self) {
        let version = crate::model::APP_VERSION.to_owned();
        if crate::patch_notes::normalize_version(&self.local.patch_notes_seen_version) != version {
            self.local.patch_notes_seen_version = version;
            self.persist_local();
        }
    }

    pub fn cancel_modal(&mut self, tx: &mut Tx) {
        if matches!(self.overlays.modal, Modal::PatchNotes) {
            self.mark_patch_notes_seen();
            self.scroll.patch_notes.reset();
        }
        let was_onboarding = matches!(self.overlays.modal, Modal::Onboarding);
        if was_onboarding {
            self.complete_onboarding();
        }
        let was_view_keyword = matches!(self.overlays.modal, Modal::SetViewKeyword { .. });
        let alias_id = match &self.overlays.modal {
            Modal::SetAlias { id, .. } => Some(id.clone()),
            _ => None,
        };
        self.overlays.modal = Modal::None;
        self.overlays.view_keyword_error = None;
        self.overlays.rename_error = None;
        self.overlays.create_error = None;
        self.overlays.move_error = None;
        self.overlays.save_error = None;
        self.overlays.backup_error = None;
        if was_onboarding {
            self.maybe_show_patch_notes(tx);
        }
        if let Some(id) = alias_id {
            if self.in_settings_window(tx) {
                self.focus_after_alias_close(Some(&id), tx);
            } else if self.overlays.subview.is_none() {
                tx.focus("query", false);
            }
        } else if was_view_keyword {
            if let Some(key) = self.overlays.alias_opener_key.take() {
                tx.focus_when_shown(key, true);
            } else if self.overlays.subview.is_none() && !self.in_settings_window(tx) {
                tx.focus("query", false);
            }
        } else if self.overlays.subview.is_none()
            && !self.in_settings_window(tx)
            && !matches!(self.overlays.modal, Modal::PatchNotes)
        {
            tx.focus("query", false);
        }
    }

    pub fn confirm_clear_clipboard(&mut self, tx: &mut Tx) {
        let removed = self.clipboard.store.clear();
        self.evict_all_clip_icons();
        self.scroll.list.reset();
        self.overlays.modal = Modal::None;
        if removed > 0 {
            self.host.clipboard_command(ClipboardCommand::Persist);
            let noun = if removed == 1 { "entry" } else { "entries" };
            self.set_notice_for_tx(
                Some(Notice::success(format!(
                    "Cleared {removed} clipboard {noun}"
                ))),
                tx,
            );
            self.invalidate_snapshot();
        }
        self.recompute(false);
        if self.in_settings_window(tx) {
            tx.focus_when_shown("settings-check-updates", true);
        } else {
            tx.focus("query", false);
        }
    }

    pub fn confirm_uninstall_app(&mut self, tx: &mut Tx) {
        let Modal::ConfirmUninstall { name, target } = self.overlays.modal.clone() else {
            return;
        };
        self.overlays.modal = Modal::None;
        let Some(request) = app_uninstall_request(&name, &target) else {
            self.reopen_with_error(format!("{name} cannot be uninstalled"), tx);
            return;
        };
        match self.host.uninstall_app(request) {
            Ok(UninstallOutcome::Launched) => {
                self.hide(tx);
                self.host.show_hud("Opened uninstaller", &name);
            }
            Ok(UninstallOutcome::Started) => {
                self.hide(tx);
                self.host.show_hud("Uninstalling", &name);
            }
            Err(err) => {
                // A late launch failure can happen after restore_for_launch queued a blur event;
                // hiding first clears focused_once so that stale blur cannot dismiss the error.
                self.hide(tx);
                self.reopen_with_error(format!("Could not uninstall {name}: {err}"), tx);
            }
        }
    }

    pub fn finish_uninstall_app(&mut self, name: String, result: Result<(), String>, _tx: &mut Tx) {
        match result {
            Ok(()) => {
                self.overlays.notice = Some(Notice::success(format!("Uninstalled {name}")));
                self.host.show_hud("Uninstalled", &name);
                self.host.refresh_apps();
                self.invalidate_snapshot();
                if self.visible {
                    self.recompute(false);
                }
            }
            Err(err) => {
                self.overlays.notice =
                    Some(Notice::error(format!("Could not uninstall {name}: {err}")));
                self.host
                    .show_hud("Uninstall failed", &format!("{name}: {err}"));
            }
        }
    }

    pub(super) fn remove_catalog_app_for_shortcut(&mut self, path: &Path) -> bool {
        let before = self.catalog.data.apps.len();
        self.catalog.data.apps.retain(|app| {
            app.packaged_id.is_some() || !crate::path_browse::same_path(&app.path, path)
        });
        let changed = self.catalog.data.apps.len() != before;
        if changed {
            self.refresh_applications_visible();
            self.invalidate_snapshot();
        }
        changed
    }

    /// Called by the host once a classic uninstaller removes the app shortcut or target.
    pub fn finish_classic_uninstall(&mut self, name: String, shortcut_path: PathBuf, tx: &mut Tx) {
        self.remove_catalog_app_for_shortcut(&shortcut_path);
        self.finish_uninstall_app(name, Ok(()), tx);
    }

    /// Called by the host after a packaged app removal finishes.
    pub fn finish_packaged_uninstall(
        &mut self,
        name: String,
        packaged_id: String,
        result: Result<(), String>,
        tx: &mut Tx,
    ) {
        if result.is_ok() {
            let family = packaged_family_prefix(&packaged_id);
            let before = self.catalog.data.apps.len();
            self.catalog.data.apps.retain(|app| {
                app.packaged_id
                    .as_deref()
                    .is_none_or(|id| !packaged_family_prefix(id).eq_ignore_ascii_case(family))
            });
            if self.catalog.data.apps.len() != before {
                self.refresh_applications_visible();
            }
        }
        self.finish_uninstall_app(name, result, tx);
    }

    pub fn confirm_system_action(&mut self, tx: &mut Tx) {
        let Modal::ConfirmSystem(action) = self.overlays.modal.clone() else {
            return;
        };
        self.overlays.modal = Modal::None;
        self.execute_system_action(action, tx);
    }

    pub(super) fn execute_system_action(&mut self, action: SystemAction, tx: &mut Tx) {
        match self.host.run_system_action(action) {
            Ok(msg) => {
                self.hide(tx);
                self.host.show_hud(&msg, "");
            }
            Err(err) => {
                let feature = action.title().trim_end_matches('.');
                if !self.open_dependency_for_error(feature, &err, tx) {
                    self.overlays.notice = Some(Notice::error(err));
                    tx.focus("query", false);
                }
            }
        }
    }
}
