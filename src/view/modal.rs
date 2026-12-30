use super::*;

mod content;
mod files;
mod settings;
mod shared;

use content::*;
use files::*;
use settings::*;
use shared::*;

pub(super) fn modal_overlay(s: &AppState, glow: ActionGlowEnv) -> Option<El> {
    match &s.overlays.modal {
        Modal::None => None,
        Modal::ClearClipboard => {
            let count = s.clipboard.count;
            let noun = if count == 1 { "entry" } else { "entries" };
            Some(confirm_dialog(
                "clear-dialog",
                "Clear clipboard history?",
                &format!("Remove all {count} saved clipboard {noun}? This cannot be undone."),
                "modal-clear",
                "Clear history",
                |s, tx| s.confirm_clear_clipboard(tx),
            ))
        }
        Modal::KillProcess { pid, name } => Some(confirm_dialog(
            "kill-dialog",
            "Kill process?",
            &format!(
                "Terminate {name} (PID {pid})? Unsaved work in that window may be lost. Protected or elevated processes cannot be terminated."
            ),
            "modal-kill",
            "Kill process",
            |s, tx| s.confirm_kill_process(tx),
        )),
        Modal::ConfirmUninstall { name, target } => {
            let body = if matches!(target, crate::model::LaunchTarget::PackagedApp { .. }) {
                if cfg!(target_os = "linux") {
                    format!(
                        "Uninstall \"{name}\"? Flatpak will remove this packaged app for your account. Save your work and close the app first."
                    )
                } else {
                    format!(
                        "Uninstall \"{name}\"? Windows will remove the packaged app for your account. Save your work and close the app first."
                    )
                }
            } else {
                format!(
                    "Uninstall \"{name}\"? This launches the app's own uninstaller. Save your work and close the app first."
                )
            };
            Some(confirm_dialog(
                "uninstall-dialog",
                "Uninstall app?",
                &body,
                "modal-uninstall",
                "Uninstall",
                |s, tx| s.confirm_uninstall_app(tx),
            ))
        }
        Modal::ConfirmSystem(action) => Some(confirm_dialog(
            "system-dialog",
            action.title(),
            action.confirm_body(),
            "modal-system-confirm",
            action.confirm_label(),
            |s, tx| s.confirm_system_action(tx),
        )),
        Modal::SetAlias { label, .. } => Some(alias_dialog(s, label)),
        Modal::SetViewKeyword { scope } => Some(view_keyword_dialog(s, *scope)),
        Modal::RenameFile { name, .. } => Some(rename_dialog(s, name)),
        Modal::CreateEntry { parent, kind } => Some(create_entry_dialog(s, parent, *kind)),
        Modal::MoveFile { paths, name } => Some(move_dialog(s, paths.len(), name)),
        Modal::SaveImage { .. } => Some(save_image_dialog(s)),
        Modal::Backup { mode } => Some(backup_dialog(s, *mode)),
        Modal::ConfirmImportBackup { source } => Some(confirm_dialog(
            "import-dialog",
            "Import backup?",
            &format!(
                "Replace settings, commands, and aliases from {}? Clipboard history and timers are not changed.",
                source.display()
            ),
            "modal-import",
            "Import",
            |s, tx| s.confirm_import_backup(tx),
        )),
        Modal::ConfirmRecycle { paths, name } => {
            let body = if cfg!(target_os = "linux") {
                if paths.len() == 1 {
                    format!("Move \"{name}\" to the Bin? You can restore it later from the Bin.")
                } else {
                    format!(
                        "Move {} items to the Bin? You can restore them later from the Bin.",
                        paths.len()
                    )
                }
            } else if paths.len() == 1 {
                format!(
                    "Move \"{name}\" to the Recycle Bin? You can restore it later from the Recycle Bin."
                )
            } else {
                format!(
                    "Move {} items to the Recycle Bin? You can restore them later from the Recycle Bin.",
                    paths.len()
                )
            };
            let title = if cfg!(target_os = "linux") {
                "Move to Bin?"
            } else {
                "Move to Recycle Bin?"
            };
            let btn = if cfg!(target_os = "linux") {
                "Move to Bin"
            } else {
                "Move to Recycle Bin"
            };
            Some(confirm_dialog(
                "recycle-dialog",
                title,
                &body,
                "modal-recycle",
                btn,
                |s, tx| s.confirm_recycle_path(tx),
            ))
        }
        Modal::Onboarding => Some(crate::onboarding::dialog(s, glow)),
        Modal::PatchNotes => Some(patch_notes_dialog()),
        Modal::MissingDependencies(prompt) => Some(dependency_dialog(prompt)),
    }
}
