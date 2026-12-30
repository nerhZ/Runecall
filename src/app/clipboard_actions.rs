use super::AppState;
use super::preview_line;
use crate::model::Notice;
use crate::platform::ClipboardCommand;
use rune::Tx;
use std::path::PathBuf;
use std::sync::atomic::Ordering;

impl AppState {
    pub fn copy_with_hud(&mut self, text: &str, hud_title: &str, tx: &mut Tx) {
        match self.host.copy_text(text) {
            Ok(()) => {
                self.hide(tx);
                self.host
                    .show_hud(hud_title, preview_line(text, 60).as_str());
            }
            Err(err) => {
                if !self.open_dependency_for_error("Copy to clipboard", &err, tx) {
                    self.overlays.notice = Some(Notice::error(format!("Could not copy: {err}")));
                }
            }
        }
    }

    pub(super) fn copy_clipboard_item(
        &mut self,
        id: &str,
        text: &str,
        hud_title: &str,
        tx: &mut Tx,
    ) {
        if self.clipboard_is_image(id) {
            let _ = self.copy_clipboard_image(id, tx);
            return;
        }
        if let Some(files) = self.clipboard_files(id) {
            self.copy_clipboard_files(id, &files, hud_title, tx);
            return;
        }
        match self.host.copy_text(text) {
            Ok(()) => {
                self.clipboard.store.promote(id, self.now);
                self.host.clipboard_command(ClipboardCommand::Persist);
                self.invalidate_snapshot();
                self.hide(tx);
                self.host
                    .show_hud(hud_title, preview_line(text, 60).as_str());
            }
            Err(err) => {
                if !self.open_dependency_for_error("Clipboard", &err, tx) {
                    self.overlays.notice = Some(Notice::error(format!("Could not copy: {err}")));
                }
            }
        }
    }

    pub(super) fn paste_clipboard_item(
        &mut self,
        id: &str,
        text: &str,
        cursor_left: usize,
        tx: &mut Tx,
    ) {
        if self.clipboard_is_image(id) {
            self.paste_clipboard_image(id, tx);
            return;
        }
        if let Some(files) = self.clipboard_files(id) {
            self.paste_clipboard_files(id, &files, tx);
            return;
        }
        match self.host.copy_text(text) {
            Ok(()) => {
                self.clipboard.store.promote(id, self.now);
                self.host.clipboard_command(ClipboardCommand::Persist);
                self.invalidate_snapshot();
                let restore_previous = self.visible;
                self.hide(tx);
                match self.host.paste_text(text, cursor_left, restore_previous) {
                    Ok(()) => self
                        .host
                        .show_hud("Pasted", preview_line(text, 60).as_str()),
                    Err(err) => {
                        // The item is already on the clipboard; never type into the wrong window.
                        self.host.show_hud("Copied - couldn't paste here", &err);
                    }
                }
            }
            Err(err) => {
                if !self.open_dependency_for_error("Clipboard", &err, tx) {
                    self.overlays.notice = Some(Notice::error(format!("Could not copy: {err}")));
                }
            }
        }
    }

    pub(super) fn paste_next_stack(&mut self, tx: &mut Tx) {
        let Some(text) = crate::paste_stack::next(&self.local.paste_stack).map(str::to_owned)
        else {
            self.overlays.notice = Some(Notice::info("Paste stack is empty"));
            self.invalidate_snapshot();
            self.recompute(false);
            tx.focus("query", false);
            return;
        };
        self.paste_stack_text(text, tx);
    }

    pub(super) fn paste_stack_text(&mut self, text: String, tx: &mut Tx) {
        match self.host.copy_text(&text) {
            Ok(()) => {
                crate::paste_stack::remove(&mut self.local.paste_stack, &text);
                self.persist_local();
                self.invalidate_snapshot();
                let restore_previous = self.visible;
                self.hide(tx);
                match self.host.paste_text(&text, 0, restore_previous) {
                    Ok(()) => self
                        .host
                        .show_hud("Pasted from stack", &crate::paste_stack::preview(&text, 60)),
                    Err(err) => {
                        self.host.show_hud("Copied - couldn't paste here", &err);
                    }
                }
            }
            Err(err) => {
                if !self.open_dependency_for_error("Clipboard", &err, tx) {
                    self.overlays.notice = Some(Notice::error(format!("Could not copy: {err}")));
                }
            }
        }
    }

    pub(super) fn clipboard_is_image(&self, id: &str) -> bool {
        self.clipboard
            .store
            .read()
            .entries
            .iter()
            .any(|clip| clip.id == id && clip.kind == crate::model::ClipKind::Image)
    }

    pub(super) fn clipboard_files(&self, id: &str) -> Option<Vec<PathBuf>> {
        let data = self.clipboard.store.read();
        let clip = data
            .entries
            .iter()
            .find(|clip| clip.id == id && clip.is_files())?;
        if clip.files.is_empty() {
            return None;
        }
        Some(clip.files.iter().map(PathBuf::from).collect())
    }

    pub(super) fn files_hud_label(files: &[PathBuf], copied: bool) -> String {
        let noun = if files.len() == 1 { "file" } else { "files" };
        if copied {
            format!("Copied {noun}")
        } else {
            format!("Pasted {noun}")
        }
    }

    pub(super) fn files_hud_body(files: &[PathBuf]) -> String {
        let first = files
            .first()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        if files.len() > 1 {
            format!("{first} +{} more", files.len() - 1)
        } else {
            first
        }
    }

    pub(super) fn copy_clipboard_files(
        &mut self,
        id: &str,
        files: &[PathBuf],
        hud_title: &str,
        tx: &mut Tx,
    ) {
        match self.host.copy_files(files) {
            Ok(()) => {
                self.clipboard.store.promote(id, self.now);
                self.host.clipboard_command(ClipboardCommand::Persist);
                self.invalidate_snapshot();
                self.hide(tx);
                let title = if hud_title == "Copied" {
                    Self::files_hud_label(files, true)
                } else {
                    hud_title.to_owned()
                };
                self.host.show_hud(&title, &Self::files_hud_body(files));
            }
            Err(err) => {
                if !self.open_dependency_for_error("Clipboard", &err, tx) {
                    self.overlays.notice =
                        Some(Notice::error(format!("Could not copy files: {err}")));
                }
            }
        }
    }

    pub(super) fn paste_clipboard_files(&mut self, id: &str, files: &[PathBuf], tx: &mut Tx) {
        match self.host.copy_files(files) {
            Ok(()) => {
                self.clipboard.store.promote(id, self.now);
                self.host.clipboard_command(ClipboardCommand::Persist);
                self.invalidate_snapshot();
                let restore_previous = self.visible;
                self.hide(tx);
                match self.host.paste_text("", 0, restore_previous) {
                    Ok(()) => {
                        self.host.show_hud(
                            &Self::files_hud_label(files, false),
                            &Self::files_hud_body(files),
                        );
                    }
                    Err(err) => self
                        .host
                        .show_hud("Copied files - couldn't paste here", &err),
                }
            }
            Err(err) => {
                if !self.open_dependency_for_error("Clipboard", &err, tx) {
                    self.overlays.notice =
                        Some(Notice::error(format!("Could not copy files: {err}")));
                }
            }
        }
    }

    pub(super) fn clipboard_image_path(&self, id: &str) -> Option<PathBuf> {
        let file = self
            .clipboard
            .store
            .read()
            .entries
            .iter()
            .find(|clip| clip.id == id)
            .and_then(|clip| clip.image_file.clone())?;
        if !crate::clipboard::is_safe_image_filename(&file) {
            return None;
        }
        self.paths
            .clipboard_images
            .as_ref()
            .map(|dir| dir.join(file))
    }

    /// Copy an image entry back to the clipboard, promote it and show the HUD.
    pub(super) fn copy_clipboard_image(&mut self, id: &str, tx: &mut Tx) -> bool {
        let Some(path) = self.clipboard_image_path(id) else {
            self.overlays.notice = Some(Notice::error("Clipboard image file is unavailable"));
            return false;
        };
        match self.host.copy_image(&path) {
            Ok(()) => {
                self.clipboard.store.promote(id, self.now);
                self.host.clipboard_command(ClipboardCommand::Persist);
                self.invalidate_snapshot();
                self.hide(tx);
                self.host.show_hud("Copied image", "");
                true
            }
            Err(err) => {
                if !self.open_dependency_for_error("Clipboard", &err, tx) {
                    self.overlays.notice =
                        Some(Notice::error(format!("Could not copy image: {err}")));
                }
                false
            }
        }
    }

    /// Primary action for an image clip: copy the image, hide, then paste it into the previous
    /// window. A failed paste leaves the image copied and reports via HUD.
    pub(super) fn paste_clipboard_image(&mut self, id: &str, tx: &mut Tx) {
        let Some(path) = self.clipboard_image_path(id) else {
            self.overlays.notice = Some(Notice::error("Clipboard image file is unavailable"));
            return;
        };
        match self.host.copy_image(&path) {
            Ok(()) => {
                self.clipboard.store.promote(id, self.now);
                self.host.clipboard_command(ClipboardCommand::Persist);
                self.invalidate_snapshot();
                let restore_previous = self.visible;
                self.hide(tx);
                match self.host.paste_text("", 0, restore_previous) {
                    Ok(()) => self.host.show_hud("Pasted", "Image"),
                    Err(err) => self
                        .host
                        .show_hud("Copied image - couldn't paste here", &err),
                }
            }
            Err(err) => {
                if !self.open_dependency_for_error("Clipboard", &err, tx) {
                    self.overlays.notice =
                        Some(Notice::error(format!("Could not copy image: {err}")));
                }
            }
        }
    }
    /// Tray "Clear clipboard history…" (kept for tests).
    #[cfg(test)]
    pub fn tray_clear_clipboard(&mut self, tx: &mut Tx) {
        if !self.visible {
            self.show(tx);
        }
        self.set_scope(crate::model::Scope::Clipboard, tx);
        self.open_clear_modal(tx);
    }
    // ---- Clipboard controls ------------------------------------------------------------------

    pub fn toggle_clipboard(&mut self, tx: &mut Tx) {
        let next = !self.clipboard.paused;
        let save_error = self.apply_clipboard_pause(next);
        self.overlays.notice = Some(match save_error {
            Some(err) => Notice::error(format!(
                "Clipboard state changed, but saving config.toml failed: {err}"
            )),
            None => Notice::success(if next {
                "Clipboard history paused"
            } else {
                "Clipboard history resumed"
            }),
        });
        self.recompute(false);
        if self.overlays.subview.is_none() {
            tx.focus("query", false);
        }
    }

    /// Tray toggle (kept for tests): update the menu and state without opening the panel.
    #[cfg(test)]
    pub fn tray_toggle_clipboard(&mut self, tx: &mut Tx) {
        if self.visible {
            self.toggle_clipboard(tx);
            return;
        }
        let _ = self.apply_clipboard_pause(!self.clipboard.paused);
    }

    pub(super) fn apply_clipboard_pause(&mut self, paused: bool) -> Option<String> {
        self.clipboard.paused = paused;
        self.settings.clipboard_history = !paused;
        self.paused_signal.store(paused, Ordering::SeqCst);
        self.host.clipboard_command(if paused {
            ClipboardCommand::Persist
        } else {
            ClipboardCommand::Resume
        });
        let error = self.persist_settings();
        self.host.sync_tray(paused);
        self.invalidate_snapshot();
        error
    }
}
