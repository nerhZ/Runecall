use super::AppState;

impl AppState {
    pub(super) fn record_usage(&mut self, id: &str) {
        self.refresh_clock();
        self.usage.record(id, self.now);
        self.usage.prune(self.now);
        self.persist_usage();
        self.invalidate_snapshot();
    }

    pub(super) fn persist_usage(&self) {
        if !self.usage_writable {
            return;
        }
        let Some(path) = &self.paths.usage else {
            return;
        };
        if let Err(err) = self.usage.save_file(path, self.now) {
            eprintln!("runecall: usage: {err}");
        }
    }

    pub(super) fn persist_local(&self) {
        if let Err(err) = self.persist_local_checked() {
            eprintln!("runecall: local state: {err}");
        }
    }

    pub(super) fn persist_local_checked(&self) -> Result<(), String> {
        if !self.local_writable {
            return Ok(());
        }
        let Some(path) = &self.paths.state else {
            return Err("Local state path is unavailable".to_owned());
        };
        crate::prefs::save_file(path, &self.local)
    }

    // ---- Sub-views ---------------------------------------------------------------------------
    pub(super) fn persist_settings(&mut self) -> Option<String> {
        let path = self.paths.settings.clone()?;
        // Re-read config.toml when it exists so toggling clipboard pause never overwrites an
        // invalid file or clobbers edits made since startup (e.g., hotkey / file_search_roots).
        let mut to_save = if path.exists() {
            let mut parse_issues = Vec::new();
            let loaded = crate::config::load_settings(&path, &mut parse_issues);
            if !parse_issues.is_empty() {
                return Some(format!(
                    "config.toml has errors and was left untouched ({})",
                    parse_issues[0]
                ));
            }
            loaded
        } else {
            let mut copy = self.settings.clone();
            copy.hotkey = self.hotkeys.label.clone();
            copy
        };
        to_save.hotkey = self.settings.hotkey.clone();
        to_save.clipboard_hotkey = self.settings.clipboard_hotkey.clone();
        to_save.clipboard_history = !self.clipboard.paused;
        to_save.include_start_menu_noise = self.settings.include_start_menu_noise;
        to_save.web_fallback = self.settings.web_fallback;
        to_save.run_command_fallback = self.settings.run_command_fallback;
        to_save.close_on_focus_loss = self.settings.close_on_focus_loss;
        to_save.reduced_motion = self.settings.reduced_motion;
        to_save.auto_update = self.settings.auto_update;
        to_save.auto_update_plugins = self.settings.auto_update_plugins;
        to_save.theme = self.settings.theme.clone();
        to_save.panel_opacity = self.settings.panel_opacity;
        to_save.font_scale = self.settings.font_scale;
        to_save.acrylic_material = self.settings.acrylic_material;
        to_save.file_search = self.settings.file_search;
        to_save.file_search_index_drives = self.settings.file_search_index_drives;
        to_save.file_search_disabled_drives = self.settings.file_search_disabled_drives.clone();
        to_save.file_search_specific_folders = self.settings.file_search_specific_folders;
        to_save.file_search_roots = self.settings.file_search_roots.clone();
        to_save.file_search_include_system = self.settings.file_search_include_system;
        to_save.file_search_excludes = self.settings.file_search_excludes.clone();
        to_save.ocr_images = self.settings.ocr_images;
        to_save.evaluation = self.settings.evaluation.clone();
        crate::config::save_settings(&path, &to_save).err()
    }
}
