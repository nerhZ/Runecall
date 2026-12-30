use super::AppState;
use crate::model::HotkeyTarget;
use crate::model::Modal;
use crate::model::Notice;
use crate::platform::ClipboardCommand;
use rune::Key;
use rune::KeyEvent;
use rune::TextEdit;
use rune::Tx;
use std::path::Path;
use std::path::PathBuf;
use std::sync::atomic::Ordering;

impl AppState {
    pub(super) fn default_image_save_path(&self) -> String {
        let stamp = chrono::DateTime::from_timestamp(self.now as i64, 0)
            .map(|dt| {
                dt.with_timezone(&chrono::Local)
                    .format("%Y%m%d-%H%M%S")
                    .to_string()
            })
            .unwrap_or_else(|| "image".to_owned());
        let dir = directories::UserDirs::new()
            .and_then(|dirs| dirs.picture_dir().map(Path::to_path_buf))
            .filter(|dir| dir.is_dir())
            .or_else(|| {
                std::env::var_os("USERPROFILE")
                    .or_else(|| std::env::var_os("HOME"))
                    .filter(|value| !value.is_empty())
                    .map(PathBuf::from)
            })
            .unwrap_or_else(|| PathBuf::from("."));
        dir.join(format!("runecall-{stamp}.png"))
            .to_string_lossy()
            .into_owned()
    }

    pub fn handle_save_image_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !matches!(self.overlays.modal, Modal::SaveImage { .. }) {
            return false;
        }
        match ev.key {
            Key::Escape => {
                self.cancel_modal(tx);
                true
            }
            Key::Enter => {
                self.confirm_save_image(tx);
                true
            }
            _ => false,
        }
    }

    pub fn confirm_save_image(&mut self, tx: &mut Tx) {
        let Modal::SaveImage { source } = self.overlays.modal.clone() else {
            return;
        };
        let raw = self.overlays.save_draft.text.trim().to_owned();
        if raw.is_empty() {
            self.overlays.save_error = Some("Enter a destination file path".to_owned());
            return;
        }
        let Some(parsed) = crate::path_browse::parse_path_query(&raw) else {
            self.overlays.save_error = Some(
                "Enter an absolute file path (for example C:\\Users\\you\\Pictures\\runecall.png)"
                    .to_owned(),
            );
            return;
        };
        let dest = parsed.path;
        if dest.file_name().is_none() {
            self.overlays.save_error = Some("Enter a file name".to_owned());
            return;
        }
        if self.host.path_is_dir(&dest) {
            self.overlays.save_error =
                Some("Destination is a folder; enter a file path".to_owned());
            return;
        }
        let Some(parent) = dest
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        else {
            self.overlays.save_error = Some("Cannot save to this location".to_owned());
            return;
        };
        if !self.host.path_exists(parent) {
            self.overlays.save_error = Some(format!("Folder does not exist: {}", parent.display()));
            return;
        }
        if !self.host.path_is_dir(parent) {
            self.overlays.save_error = Some(format!("Not a folder: {}", parent.display()));
            return;
        }
        if self.host.path_exists(&dest) {
            let name = dest
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            self.overlays.save_error = Some(format!("A file named \"{name}\" already exists"));
            return;
        }
        match self.host.save_clipboard_image(&source, &dest) {
            Ok(()) => {
                self.overlays.modal = Modal::None;
                self.overlays.save_error = None;
                self.overlays.notice = Some(Notice::success(format!(
                    "Saved image to {}",
                    dest.display()
                )));
                tx.focus("query", false);
            }
            Err(err) => self.overlays.save_error = Some(format!("Could not save image: {err}")),
        }
    }

    pub fn open_backup_modal(&mut self, mode: crate::model::BackupMode, tx: &mut Tx) {
        use crate::model::BackupMode;
        self.overlays.panel_open = false;
        self.overlays.context_menu = None;
        self.settings_ui.notice = None;
        self.overlays.backup_error = None;
        let draft = match mode {
            BackupMode::Export => self.default_backup_export_path(),
            BackupMode::Import => String::new(),
        };
        self.overlays.backup_draft = TextEdit::new(draft);
        self.overlays.backup_draft.anchor = 0;
        self.overlays.backup_draft.focus = self.overlays.backup_draft.text.len();
        self.overlays.backup_draft.focused = true;
        self.settings_ui.modal_in_settings = self.in_settings_window(tx);
        self.overlays.modal = Modal::Backup { mode };
        tx.focus_when_shown("backup-input", false);
    }

    pub(super) fn default_backup_export_path(&self) -> String {
        let stamp = chrono::DateTime::from_timestamp(self.now as i64, 0)
            .map(|dt| {
                dt.with_timezone(&chrono::Local)
                    .format("%Y%m%d-%H%M%S")
                    .to_string()
            })
            .unwrap_or_else(|| "backup".to_owned());
        let dir = directories::UserDirs::new()
            .and_then(|dirs| dirs.document_dir().map(Path::to_path_buf))
            .filter(|dir| dir.is_dir())
            .or_else(|| {
                std::env::var_os("USERPROFILE")
                    .or_else(|| std::env::var_os("HOME"))
                    .filter(|value| !value.is_empty())
                    .map(PathBuf::from)
            })
            .unwrap_or_else(|| PathBuf::from("."));
        let mut candidate = dir.join(format!("runecall-backup-{stamp}.json"));
        for n in 2..=999u32 {
            if !self.host.path_exists(&candidate) {
                break;
            }
            candidate = dir.join(format!("runecall-backup-{stamp}-{n}.json"));
        }
        candidate.to_string_lossy().into_owned()
    }

    pub fn handle_backup_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !matches!(self.overlays.modal, Modal::Backup { .. }) {
            return false;
        }
        match ev.key {
            Key::Escape => {
                self.cancel_modal(tx);
                true
            }
            Key::Enter => {
                self.confirm_backup(tx);
                true
            }
            _ => false,
        }
    }

    pub fn confirm_backup(&mut self, tx: &mut Tx) {
        use crate::model::BackupMode;
        let Modal::Backup { mode } = self.overlays.modal.clone() else {
            return;
        };
        let raw = self.overlays.backup_draft.text.trim().to_owned();
        if raw.is_empty() {
            self.overlays.backup_error = Some(
                match mode {
                    BackupMode::Export => "Enter a destination file path",
                    BackupMode::Import => "Enter a backup file path",
                }
                .to_owned(),
            );
            return;
        }
        let Some(parsed) = crate::path_browse::parse_path_query(&raw) else {
            self.overlays.backup_error = Some(
                "Enter an absolute file path (for example C:\\Users\\you\\Documents\\runecall-backup.json)"
                    .to_owned(),
            );
            return;
        };
        let path = parsed.path;
        match mode {
            BackupMode::Export => self.export_backup_to(path, tx),
            BackupMode::Import => self.start_import_backup(path, tx),
        }
    }

    pub(super) fn export_backup_to(&mut self, dest: PathBuf, tx: &mut Tx) {
        if dest.file_name().is_none() {
            self.overlays.backup_error = Some("Enter a file name".to_owned());
            return;
        }
        if self.host.path_is_dir(&dest) {
            self.overlays.backup_error =
                Some("Destination is a folder; enter a file path".to_owned());
            return;
        }
        let Some(parent) = dest
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        else {
            self.overlays.backup_error = Some("Cannot save to this location".to_owned());
            return;
        };
        if !self.host.path_exists(parent) || !self.host.path_is_dir(parent) {
            self.overlays.backup_error =
                Some(format!("Folder does not exist: {}", parent.display()));
            return;
        }
        if self.host.path_exists(&dest) {
            let name = dest
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            self.overlays.backup_error = Some(format!("A file named \"{name}\" already exists"));
            return;
        }
        let commands_toml = match self.paths.commands.clone() {
            Some(path) if self.host.path_exists(&path) => {
                match self
                    .host
                    .read_text_file(&path, crate::backup::MAX_BACKUP_BYTES)
                {
                    Ok(raw) => raw,
                    Err(err) => {
                        self.overlays.backup_error =
                            Some(format!("Could not read commands.toml: {err}"));
                        return;
                    }
                }
            }
            _ => String::new(),
        };
        let bundle =
            crate::backup::build_bundle(&self.settings, &commands_toml, &self.local.aliases);
        let json = match crate::backup::serialize_bundle(&bundle) {
            Ok(json) => json,
            Err(err) => {
                self.overlays.backup_error = Some(err);
                return;
            }
        };
        if let Err(err) = crate::backup::validate_bundle_json(&json) {
            self.overlays.backup_error = Some(format!("Cannot export backup: {err}"));
            return;
        }
        match crate::config::write_atomic_bytes(&dest, json.as_bytes()) {
            Ok(()) => {
                self.overlays.modal = Modal::None;
                self.overlays.backup_error = None;
                self.settings_ui.notice = Some(Notice::success(format!(
                    "Exported backup to {}",
                    dest.display()
                )));
                if self.in_settings_window(tx) {
                    let key = self.settings_initial_focus_key();
                    tx.focus_when_shown(key, true);
                } else {
                    tx.focus("query", false);
                }
            }
            Err(err) => {
                self.overlays.backup_error = Some(format!("Could not export backup: {err}"))
            }
        }
    }

    pub(super) fn start_import_backup(&mut self, source: PathBuf, tx: &mut Tx) {
        if !self.host.path_exists(&source) {
            self.overlays.backup_error =
                Some(format!("Backup file does not exist: {}", source.display()));
            return;
        }
        if self.host.path_is_dir(&source) {
            self.overlays.backup_error = Some("Enter a backup file path, not a folder".to_owned());
            return;
        }
        let result = self
            .host
            .read_text_file(&source, crate::backup::MAX_BACKUP_BYTES)
            .and_then(|raw| crate::backup::validate_bundle_json(&raw));
        match result {
            Ok(_) => {
                self.overlays.backup_error = None;
                self.settings_ui.modal_in_settings = self.in_settings_window(tx);
                self.overlays.modal = Modal::ConfirmImportBackup { source };
                tx.focus_when_shown("modal-import", true);
            }
            Err(err) => self.overlays.backup_error = Some(err),
        }
    }

    pub fn confirm_import_backup(&mut self, tx: &mut Tx) {
        let Modal::ConfirmImportBackup { source } = self.overlays.modal.clone() else {
            return;
        };
        let result = self
            .host
            .read_text_file(&source, crate::backup::MAX_BACKUP_BYTES)
            .and_then(|raw| crate::backup::validate_bundle_json(&raw));
        match result {
            Ok(backup) => self.apply_backup(backup, tx),
            Err(err) => {
                self.overlays.modal = Modal::None;
                self.settings_ui.notice = Some(Notice::error(err));
                if self.in_settings_window(tx) {
                    let key = self.settings_initial_focus_key();
                    tx.focus_when_shown(key, true);
                } else {
                    tx.focus("query", false);
                }
            }
        }
    }

    pub(super) fn apply_backup(&mut self, backup: crate::backup::ValidatedBackup, tx: &mut Tx) {
        let (Some(settings_path), Some(commands_path)) =
            (self.paths.settings.clone(), self.paths.commands.clone())
        else {
            self.overlays.modal = Modal::None;
            self.settings_ui.notice = Some(Notice::error("Config paths are unavailable"));
            return;
        };
        let previous_config = std::fs::read(&settings_path).ok();
        if let Err(err) = crate::config::save_settings(&settings_path, &backup.settings) {
            self.overlays.modal = Modal::None;
            self.settings_ui.notice =
                Some(Notice::error(format!("Could not write config.toml: {err}")));
            return;
        }
        if let Err(err) =
            crate::config::write_atomic_bytes(&commands_path, backup.commands_toml.as_bytes())
        {
            let rollback_error = match &previous_config {
                Some(previous) => crate::config::write_atomic_bytes(&settings_path, previous).err(),
                None => std::fs::remove_file(&settings_path)
                    .err()
                    .filter(|error| error.kind() != std::io::ErrorKind::NotFound)
                    .map(|error| error.to_string()),
            };
            let mut message = format!("Could not write commands.toml: {err}");
            if let Some(rollback) = rollback_error {
                message.push_str(&format!("; config rollback also failed: {rollback}"));
            }
            self.overlays.modal = Modal::None;
            self.settings_ui.notice = Some(Notice::error(message));
            return;
        }
        let parsed = crate::config::parse_commands(&backup.commands_toml);
        let command_count = parsed.commands.len();
        let snippet_count = parsed.snippets.len();
        let alias_count = backup.aliases.len();
        let previous_eval = self.settings.evaluation.clone();
        self.settings = backup.settings;
        self.hotkeys.label = self.settings.hotkey.clone();
        self.host.set_reduced_motion(self.settings.reduced_motion);
        self.apply_appearance();
        self.activate_aero_backdrop(tx);
        let paused = !self.settings.clipboard_history;
        self.clipboard.paused = paused;
        self.paused_signal.store(paused, Ordering::SeqCst);
        self.host.clipboard_command(if paused {
            ClipboardCommand::Persist
        } else {
            ClipboardCommand::Resume
        });
        self.host.sync_tray(paused);
        self.eval.locale = crate::eval::LocaleFormat::resolve(
            &self.settings.evaluation.locale,
            &self.settings.evaluation.default_currency,
        );
        self.eval.rem_base_draft =
            TextEdit::new(format!("{}", self.settings.evaluation.rem_base_px));
        self.eval.currency_draft = TextEdit::new(self.settings.evaluation.default_currency.clone());
        self.eval.locale_draft = TextEdit::new(self.settings.evaluation.locale.clone());
        self.eval.tz_draft = TextEdit::new(self.settings.evaluation.default_time_zone.clone());
        self.eval.location_draft = TextEdit::new(self.settings.evaluation.default_location.clone());
        self.sync_appearance_drafts();
        self.catalog.data.commands = parsed.commands;
        self.catalog.data.snippets = parsed.snippets;
        self.catalog.data.issues = parsed.issues;
        self.catalog.commands_mtime = std::fs::metadata(&commands_path)
            .ok()
            .and_then(|meta| meta.modified().ok());
        let mut hotkey_error = None;
        if self.hotkeys.ready {
            if let Err(err) = self
                .host
                .set_hotkey(HotkeyTarget::Main, &self.settings.hotkey)
            {
                hotkey_error = Some(err);
            }
            if self.settings.clipboard_hotkey.trim().is_empty() {
                let _ = self.host.set_hotkey(HotkeyTarget::Clipboard, "");
            } else if let Err(err) = self
                .host
                .set_hotkey(HotkeyTarget::Clipboard, &self.settings.clipboard_hotkey)
            {
                hotkey_error.get_or_insert(err);
            }
            self.sync_entry_hotkeys();
        }
        self.local.aliases = backup.aliases;
        self.persist_local();
        self.refresh_applications_visible();
        self.start_file_index();
        if self.settings.evaluation != previous_eval {
            self.cancel_inflight_live_eval();
            self.schedule_live_eval(true);
        }
        self.overlays.modal = Modal::None;
        self.overlays.backup_error = None;
        self.invalidate_snapshot();
        self.recompute(false);
        self.settings_ui.notice = Some(match hotkey_error {
            Some(err) => Notice::error(format!(
                "Imported backup, but hotkey registration failed: {err}"
            )),
            None => Notice::success(format!(
                "Imported settings, {command_count} commands, {snippet_count} snippets, and {alias_count} aliases"
            )),
        });
        if self.in_settings_window(tx) {
            let key = self.settings_initial_focus_key();
            tx.focus_when_shown(key, true);
        } else {
            tx.focus("query", false);
        }
    }
}
