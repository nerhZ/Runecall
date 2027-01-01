use super::AppState;
use super::LibAddMode;
use crate::model::LaunchTarget;
use crate::model::Notice;
use crate::platform::ClipboardCommand;
use rune::TextEdit;
use rune::Tx;
use std::path::Path;
use std::path::PathBuf;

impl AppState {
    pub fn toggle_startup(&mut self) {
        let next = !self.startup_enabled;
        match self.host.set_startup_enabled(next) {
            Ok(()) => {
                self.startup_enabled = next;
                self.settings_ui.notice = Some(Notice::success(if next {
                    if cfg!(target_os = "linux") {
                        "Runecall will start automatically on sign-in"
                    } else {
                        "Runecall will start with Windows"
                    }
                } else {
                    if cfg!(target_os = "linux") {
                        "Removed Runecall from autostart"
                    } else {
                        "Removed Runecall from Windows startup"
                    }
                }));
            }
            Err(err) => {
                if let Ok(enabled) = self.host.startup_enabled() {
                    self.startup_enabled = enabled;
                }
                self.settings_ui.notice = Some(Notice::error(err));
            }
        }
    }

    pub(super) fn refresh_startup_enabled_from_host(&mut self) {
        match self.host.startup_enabled() {
            Ok(enabled) => self.startup_enabled = enabled,
            Err(err) => {
                self.settings_ui.notice = Some(Notice::error(format!(
                    "Could not read startup setting: {err}"
                )));
            }
        }
    }

    pub fn set_lib_mode(&mut self, mode: LibAddMode, tx: &mut Tx) {
        self.settings_ui.library.mode = mode;
        self.settings_ui.library.name = TextEdit::new("");
        self.settings_ui.library.target = TextEdit::new("");
        self.settings_ui.library.extra = TextEdit::new("");
        self.settings_ui.notice = None;
        if mode != LibAddMode::None {
            tx.focus_when_shown(
                if matches!(mode, LibAddMode::FileRoot | LibAddMode::FileExclude) {
                    "lib-target"
                } else {
                    "lib-name"
                },
                tx.by_keys(),
            );
        } else if self.settings_ui.window_open {
            tx.focus_when_shown("lib-add-cmd", true);
        }
    }

    pub(super) fn persist_library_catalog(&mut self) -> Result<(), String> {
        let result = match self.paths.commands.clone() {
            Some(path) => {
                let saved = crate::config::save_commands_file(
                    &path,
                    &self.catalog.data.commands,
                    &self.catalog.data.snippets,
                );
                if saved.is_ok() {
                    self.catalog.commands_mtime =
                        std::fs::metadata(&path).and_then(|m| m.modified()).ok();
                    self.sync_entry_hotkeys();
                }
                saved
            }
            None => Err("commands.toml path unavailable".to_owned()),
        };
        // The in-memory catalog changed even if the save failed, so refresh search state too.
        self.invalidate_snapshot();
        self.recompute(false);
        result
    }

    pub fn submit_library_form(&mut self, tx: &mut Tx) {
        let name = self.settings_ui.library.name.text.trim().to_owned();
        let target = self.settings_ui.library.target.text.trim().to_owned();
        let extra = self.settings_ui.library.extra.text.trim().to_owned();
        match self.settings_ui.library.mode {
            LibAddMode::None => {}
            LibAddMode::Command => {
                if name.is_empty() || target.is_empty() {
                    self.settings_ui.notice = Some(Notice::error("Name and URL/path are required"));
                    return;
                }
                let is_url = target.starts_with("http://") || target.starts_with("https://");
                let launch = if is_url {
                    LaunchTarget::Url(target)
                } else {
                    LaunchTarget::App {
                        path: PathBuf::from(target),
                        args: Vec::new(),
                    }
                };
                let id = format!("cmd:{}", crate::catalog::slugify(&name));
                let hotkey = self
                    .catalog
                    .data
                    .commands
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| c.hotkey.clone())
                    .unwrap_or_default();
                self.catalog.data.commands.retain(|c| c.id != id);
                self.catalog.data.commands.push(crate::model::CommandEntry {
                    id,
                    name: name.clone(),
                    subtitle: extra,
                    keywords: vec![name.to_ascii_lowercase()],
                    target: launch,
                    quicklink: None,
                    hotkey,
                });
                match self.persist_library_catalog() {
                    Ok(()) => {
                        self.set_lib_mode(LibAddMode::None, tx);
                        self.settings_ui.notice =
                            Some(Notice::success(format!("Added command “{name}”")));
                    }
                    Err(err) => self.settings_ui.notice = Some(Notice::error(err)),
                }
            }
            LibAddMode::Quicklink => {
                if name.is_empty() || target.is_empty() || extra.is_empty() {
                    self.settings_ui.notice = Some(Notice::error(
                        "Name, keyword pattern, and URL/path are required",
                    ));
                    return;
                }
                let quicklink = match crate::config::build_quicklink(&extra, &target) {
                    Ok(quicklink) => quicklink,
                    Err(err) => {
                        self.settings_ui.notice = Some(Notice::error(err));
                        return;
                    }
                };
                let launch = if quicklink.url_template.contains("://") {
                    LaunchTarget::Url(quicklink.url_template.clone())
                } else {
                    LaunchTarget::App {
                        path: PathBuf::from(&quicklink.url_template),
                        args: Vec::new(),
                    }
                };
                let id = format!("cmd:{}", crate::catalog::slugify(&name));
                let hotkey = self
                    .catalog
                    .data
                    .commands
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| c.hotkey.clone())
                    .unwrap_or_default();
                self.catalog.data.commands.retain(|c| c.id != id);
                self.catalog.data.commands.push(crate::model::CommandEntry {
                    id,
                    name: name.clone(),
                    subtitle: extra.clone(),
                    keywords: vec![
                        extra
                            .split_whitespace()
                            .next()
                            .unwrap_or("")
                            .to_ascii_lowercase(),
                    ],
                    target: launch,
                    quicklink: Some(quicklink),
                    hotkey,
                });
                match self.persist_library_catalog() {
                    Ok(()) => {
                        self.set_lib_mode(LibAddMode::None, tx);
                        self.settings_ui.notice =
                            Some(Notice::success(format!("Added quicklink “{name}”")));
                    }
                    Err(err) => self.settings_ui.notice = Some(Notice::error(err)),
                }
            }
            LibAddMode::Snippet => {
                if name.is_empty() || target.is_empty() {
                    self.settings_ui.notice =
                        Some(Notice::error("Name and snippet text are required"));
                    return;
                }
                let id = format!("snippet:{}", crate::catalog::slugify(&name));
                let hotkey = self
                    .catalog
                    .data
                    .snippets
                    .iter()
                    .find(|s| s.id == id)
                    .map(|s| s.hotkey.clone())
                    .unwrap_or_default();
                let is_pattern = extra.contains(char::is_whitespace) || extra.contains(['{', '}']);
                let snippet = match crate::config::build_snippet_entry(
                    &name,
                    (!is_pattern && !extra.is_empty()).then_some(extra.as_str()),
                    is_pattern.then_some(extra.as_str()),
                    &target,
                    &hotkey,
                ) {
                    Ok(snippet) => snippet,
                    Err(err) => {
                        self.settings_ui.notice = Some(Notice::error(err));
                        return;
                    }
                };
                self.catalog.data.snippets.retain(|s| s.id != id);
                self.catalog.data.snippets.push(snippet);
                match self.persist_library_catalog() {
                    Ok(()) => {
                        self.set_lib_mode(LibAddMode::None, tx);
                        self.settings_ui.notice =
                            Some(Notice::success(format!("Saved snippet “{name}”")));
                    }
                    Err(err) => self.settings_ui.notice = Some(Notice::error(err)),
                }
            }
            LibAddMode::FileRoot => {
                if target.is_empty() {
                    self.settings_ui.notice = Some(Notice::error("Folder path is required"));
                    return;
                }
                let Some(path) = crate::path_browse::expand_user_path(&target) else {
                    self.settings_ui.notice = Some(Notice::error(
                        "Enter an absolute folder path (for example C:\\ or ~\\Documents)",
                    ));
                    return;
                };
                if !self.host.path_is_dir(&path) {
                    self.settings_ui.notice =
                        Some(Notice::error(format!("Folder does not exist: {target}")));
                    return;
                }
                let display_path = path.to_string_lossy().into_owned();
                let already_indexed = self
                    .settings
                    .file_search_roots
                    .iter()
                    .any(|root| crate::file_index::same_root(Path::new(root), &path))
                    || crate::file_index::default_root_entries()
                        .iter()
                        .any(|root| crate::file_index::same_root(&root.path, &path));
                let pushed = !already_indexed;
                let previous_specific = self.settings.file_search_specific_folders;
                if pushed {
                    self.settings.file_search_roots.push(display_path.clone());
                }
                // A configured folder only takes effect with specific-folder indexing on;
                // enable it so the add action has an immediate result.
                self.settings.file_search_specific_folders = true;
                if let Some(err) = self.persist_settings() {
                    if pushed
                        && self.settings.file_search_roots.last().map(String::as_str)
                            == Some(display_path.as_str())
                    {
                        self.settings.file_search_roots.pop();
                    }
                    self.settings.file_search_specific_folders = previous_specific;
                    self.settings_ui.notice = Some(Notice::error(err));
                    return;
                }
                self.start_file_index();
                self.set_lib_mode(LibAddMode::None, tx);
                self.settings_ui.notice = Some(Notice::success(if already_indexed {
                    format!("Folder already indexed: {display_path}")
                } else {
                    format!("Added folder {display_path}")
                }));
            }
            LibAddMode::FileExclude => {
                if target.is_empty() {
                    self.settings_ui.notice = Some(Notice::error("Folder path is required"));
                    return;
                }
                let Some(path) = crate::path_browse::expand_user_path(&target) else {
                    self.settings_ui.notice = Some(Notice::error(
                        "Enter an absolute folder path (for example C:\\flutter or ~\\Downloads)",
                    ));
                    return;
                };
                if !self.host.path_is_dir(&path) {
                    self.settings_ui.notice =
                        Some(Notice::error(format!("Folder does not exist: {target}")));
                    return;
                }
                let display_path = path.to_string_lossy().into_owned();
                let already_excluded = self
                    .settings
                    .file_search_excludes
                    .iter()
                    .any(|root| crate::file_index::same_root(Path::new(root), &path));
                if !already_excluded {
                    self.settings
                        .file_search_excludes
                        .push(display_path.clone());
                }
                if let Some(err) = self.persist_settings() {
                    if !already_excluded
                        && self
                            .settings
                            .file_search_excludes
                            .last()
                            .map(String::as_str)
                            == Some(display_path.as_str())
                    {
                        self.settings.file_search_excludes.pop();
                    }
                    self.settings_ui.notice = Some(Notice::error(err));
                    return;
                }
                self.start_file_index();
                self.set_lib_mode(LibAddMode::None, tx);
                self.settings_ui.notice = Some(Notice::success(if already_excluded {
                    format!("Folder already excluded: {display_path}")
                } else {
                    format!("Excluded folder {display_path}")
                }));
            }
        }
    }

    pub fn remove_library_command(&mut self, id: &str) {
        self.catalog.data.commands.retain(|c| c.id != id);
        if let Err(err) = self.persist_library_catalog() {
            self.settings_ui.notice = Some(Notice::error(err));
        } else {
            self.settings_ui.notice = Some(Notice::info("Removed command"));
        }
    }

    pub fn remove_library_snippet(&mut self, id: &str) {
        self.catalog.data.snippets.retain(|s| s.id != id);
        if let Err(err) = self.persist_library_catalog() {
            self.settings_ui.notice = Some(Notice::error(err));
        } else {
            self.settings_ui.notice = Some(Notice::info("Removed snippet"));
        }
    }

    pub fn remove_file_root(&mut self, index: usize) {
        if index >= self.settings.file_search_roots.len() {
            return;
        }
        self.settings.file_search_roots.remove(index);
        if let Some(err) = self.persist_settings() {
            self.settings_ui.notice = Some(Notice::error(err));
            return;
        }
        self.start_file_index();
        self.settings_ui.notice = Some(Notice::info("Removed file search folder"));
    }

    pub fn remove_file_exclude(&mut self, index: usize) {
        if index >= self.settings.file_search_excludes.len() {
            return;
        }
        self.settings.file_search_excludes.remove(index);
        if let Some(err) = self.persist_settings() {
            self.settings_ui.notice = Some(Notice::error(err));
            return;
        }
        self.start_file_index();
        self.settings_ui.notice = Some(Notice::info("Removed excluded folder"));
    }

    pub fn toggle_file_search_include_system(&mut self) {
        self.settings.file_search_include_system = !self.settings.file_search_include_system;
        if let Some(err) = self.persist_settings() {
            self.settings_ui.notice = Some(Notice::error(err));
        }
        self.start_file_index();
    }

    pub fn toggle_file_search(&mut self) {
        self.settings.file_search = !self.settings.file_search;
        if let Some(err) = self.persist_settings() {
            self.settings_ui.notice = Some(Notice::error(err));
        }
        self.start_file_index();
    }

    pub fn toggle_file_search_index_drives(&mut self) {
        self.settings.file_search_index_drives = !self.settings.file_search_index_drives;
        if let Some(err) = self.persist_settings() {
            self.settings_ui.notice = Some(Notice::error(err));
        }
        self.start_file_index();
    }

    pub fn toggle_file_search_drive(&mut self, root: &Path) {
        if !self.settings.file_search_index_drives {
            self.settings.file_search_index_drives = true;
            self.settings.file_search_disabled_drives = self
                .files
                .index
                .drives
                .iter()
                .filter(|drive| !crate::file_index::same_root(drive, root))
                .map(|drive| drive.to_string_lossy().into_owned())
                .collect();
        } else {
            let enabled = crate::file_index::drive_enabled(&self.settings, root);
            if enabled {
                if !self
                    .settings
                    .file_search_disabled_drives
                    .iter()
                    .any(|disabled| crate::file_index::same_root(Path::new(disabled.trim()), root))
                {
                    self.settings
                        .file_search_disabled_drives
                        .push(root.to_string_lossy().into_owned());
                }
            } else {
                self.settings
                    .file_search_disabled_drives
                    .retain(|disabled| {
                        !disabled.trim().is_empty()
                            && !crate::file_index::same_root(Path::new(disabled.trim()), root)
                    });
            }
        }
        if let Some(err) = self.persist_settings() {
            self.settings_ui.notice = Some(Notice::error(err));
        }
        self.start_file_index();
    }

    pub fn toggle_file_search_specific_folders(&mut self) {
        self.settings.file_search_specific_folders = !self.settings.file_search_specific_folders;
        if let Some(err) = self.persist_settings() {
            self.settings_ui.notice = Some(Notice::error(err));
        }
        self.start_file_index();
    }

    pub fn toggle_ocr_images(&mut self) {
        self.settings.ocr_images = !self.settings.ocr_images;
        if let Some(err) = self.persist_settings() {
            self.settings_ui.notice = Some(Notice::error(err));
        }
        if self.settings.ocr_images {
            self.ensure_clipboard_ocr();
        } else {
            self.clipboard.ocr_pending.clear();
            self.clipboard.ocr_failed.clear();
            if self.clipboard.store.clear_ocr_text() {
                self.host.clipboard_command(ClipboardCommand::Persist);
            }
        }
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
    }

    pub fn toggle_include_noise(&mut self) {
        self.settings.include_start_menu_noise = !self.settings.include_start_menu_noise;
        if let Some(err) = self.persist_settings() {
            self.settings_ui.notice = Some(Notice::error(err));
        }
        self.invalidate_snapshot();
        self.recompute(false);
    }

    pub fn toggle_web_fallback(&mut self) {
        self.settings.web_fallback = !self.settings.web_fallback;
        if let Some(err) = self.persist_settings() {
            self.settings_ui.notice = Some(Notice::error(err));
        }
        self.invalidate_snapshot();
        self.recompute(false);
    }

    pub fn toggle_run_command_fallback(&mut self) {
        self.settings.run_command_fallback = !self.settings.run_command_fallback;
        if let Some(err) = self.persist_settings() {
            self.settings_ui.notice = Some(Notice::error(err));
        }
        self.invalidate_snapshot();
        self.recompute(false);
    }

    pub fn toggle_close_on_focus_loss(&mut self) {
        self.settings.close_on_focus_loss = !self.settings.close_on_focus_loss;
        if let Some(err) = self.persist_settings() {
            self.settings_ui.notice = Some(Notice::error(err));
        } else {
            self.settings_ui.notice = Some(Notice::info(if self.settings.close_on_focus_loss {
                "Close on focus loss enabled"
            } else {
                "Close on focus loss disabled"
            }));
        }
    }
}
