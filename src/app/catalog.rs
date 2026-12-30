use super::AppState;
use crate::model::Action;
use crate::model::AppEntry;
use crate::model::LaunchTarget;
use crate::model::Notice;
use crate::model::Scope;
use crate::platform::ClipImageKind;
use crate::platform::ClipImageRequest;
use crate::platform::ClipboardCommand;
use crate::platform::IconRequest;
use crate::platform::OcrRequest;
use rune::Pixels;
use rune::Tx;
use std::collections::HashSet;

impl AppState {
    pub(super) fn reload_commands_if_changed(&mut self) {
        crate::config::reload_commands_if_changed(self);
    }

    pub fn reload_catalog(&mut self, tx: &mut Tx) {
        let result = crate::config::load_commands_from_paths(&self.paths);
        let keep_last_good = result.parse_failed
            && (!self.catalog.data.commands.is_empty() || !self.catalog.data.snippets.is_empty());
        if !keep_last_good {
            self.catalog.data.commands = result.commands;
            self.catalog.data.snippets = result.snippets;
        }
        self.catalog.data.issues = result.issues;
        self.catalog.commands_mtime = result.mtime;
        if self.hotkeys.ready {
            self.sync_entry_hotkeys();
        }
        self.catalog.apps_loading = true;
        self.invalidate_snapshot();
        self.host.refresh_apps();
        self.start_file_index();
        self.overlays.notice = Some(Notice::success(if keep_last_good {
            "commands.toml has syntax errors - kept last-good commands"
        } else {
            "Reloaded commands; rescanning apps…"
        }));
        self.recompute(false);
        if self.overlays.subview.is_none() {
            tx.focus("query", false);
        }
    }

    /// Called by the background watcher when `commands.toml` changed on disk.
    pub fn on_commands_file_changed(&mut self) {
        let result = crate::config::load_commands_from_paths(&self.paths);
        let changed = result.commands != self.catalog.data.commands
            || result.snippets != self.catalog.data.snippets
            || result.issues != self.catalog.data.issues;
        if !changed {
            self.catalog.commands_mtime = result.mtime;
            return;
        }
        self.catalog.commands_mtime = result.mtime;
        self.catalog.data.issues = result.issues.clone();
        // A syntax error / broken edit keeps the last-good commands and shows the parse issue;
        // a deliberately empty but valid file still clears the catalogue.
        let keep_last_good = result.parse_failed
            && !(self.catalog.data.commands.is_empty() && self.catalog.data.snippets.is_empty());
        if !keep_last_good {
            self.catalog.data.commands = result.commands;
            self.catalog.data.snippets = result.snippets;
        }
        if self.hotkeys.ready {
            self.sync_entry_hotkeys();
        }
        self.invalidate_snapshot();
        let prev_id = self.previous_row_id();
        if self.visible {
            self.recompute(false);
            self.select_preserving_id(prev_id);
        }
    }

    pub fn finish_app_scan(&mut self, apps: Vec<AppEntry>, issues: Vec<String>) {
        let complete_scan = issues.is_empty() && !apps.is_empty();
        self.catalog.data.apps = apps;
        self.catalog.data.scan_issues = issues;
        self.catalog.data.apps_loaded = true;
        self.catalog.apps_loading = false;
        self.refresh_applications_visible();
        if complete_scan {
            let before = self.local.app_hotkeys.len();
            let known_apps = &self.catalog.data.apps;
            let missing: Vec<String> = self
                .local
                .app_hotkeys
                .keys()
                .filter(|id| !known_apps.iter().any(|app| app.id.as_str() == id.as_str()))
                .cloned()
                .collect();
            // Keep a temporarily missing app's hotkey for one scan before pruning it.
            let mut prune: HashSet<String> = HashSet::new();
            for id in &missing {
                let count = self
                    .catalog
                    .app_hotkey_missing_scans
                    .entry(id.clone())
                    .or_insert(0);
                *count = count.saturating_add(1);
                if *count >= 2 {
                    prune.insert(id.clone());
                }
            }
            if !prune.is_empty() {
                self.local.app_hotkeys.retain(|id, _| !prune.contains(id));
            }
            self.catalog.app_hotkey_missing_scans.retain(|id, _| {
                !known_apps.iter().any(|app| &app.id == id)
                    && self.local.app_hotkeys.contains_key(id)
            });
            if self.local.app_hotkeys.len() != before {
                self.persist_local();
            }
        }
        if self.hotkeys.ready {
            self.sync_entry_hotkeys();
        }
        self.sync_applications_icons();
        self.invalidate_snapshot();
        self.recompute(false);
    }

    pub(super) fn icon_request_for_row(
        &self,
        row: &crate::model::ResultRow,
    ) -> Option<IconRequest> {
        use crate::model::RowKind;
        match row.kind {
            RowKind::Window => {
                return row.icon_key.clone().map(|key| IconRequest {
                    key,
                    source: String::new(),
                    shell_parse: false,
                });
            }
            RowKind::App => {
                let app = self.catalog.data.apps.iter().find(|app| app.id == row.id)?;
                return self.app_icon_request(app);
            }
            RowKind::Command | RowKind::Quicklink => {
                let command = self
                    .catalog
                    .data
                    .commands
                    .iter()
                    .find(|cmd| cmd.id == row.id)?;
                let source = match &command.target {
                    LaunchTarget::Shortcut(path) | LaunchTarget::App { path, .. } => {
                        Some(path.to_string_lossy().into_owned())
                    }
                    _ => None,
                }?;
                return Some(IconRequest {
                    key: row.icon_key.clone().unwrap_or_else(|| command.id.clone()),
                    source,
                    shell_parse: false,
                });
            }
            _ => {}
        }
        row.icon_key.clone().map(|key| IconRequest {
            key,
            source: String::new(),
            shell_parse: false,
        })
    }

    pub(super) fn app_icon_request(&self, app: &AppEntry) -> Option<IconRequest> {
        // Result rows look up app icons by their stable row/app id, while Applications rows can
        // fall back from `icon_key` to the same id. Keying requests by `app.id` lets both views
        // share one cached entry.
        let key = app.id.clone();
        // `shell:AppsFolder` AUMIDs are Windows-only; Linux Flatpak entries use the
        // desktop `Icon=` key stored in `app.icon_key`.
        #[cfg(windows)]
        if let Some(app_id) = &app.packaged_id {
            return Some(IconRequest {
                key,
                source: format!("shell:AppsFolder\\{app_id}"),
                shell_parse: true,
            });
        }
        app.icon_key.clone().map(|source| IconRequest {
            key,
            source,
            shell_parse: false,
        })
    }

    /// Request icons only for rows in the current results list, with a bounded pixel cache.
    pub fn sync_visible_icons(&mut self) {
        if !self.visible || self.overlays.subview.is_some() {
            return;
        }
        let candidates: Vec<IconRequest> = self
            .search
            .results
            .iter()
            .filter_map(|row| self.icon_request_for_row(row))
            .collect();
        let mut requests = Vec::new();
        for request in candidates {
            if self.catalog.icons.contains_key(&request.key)
                || self.catalog.icon_pending.contains(&request.key)
                || self.catalog.icon_failed.contains(&request.key)
            {
                continue;
            }
            self.catalog.icon_pending.insert(request.key.clone());
            requests.push(request);
        }
        if !requests.is_empty() {
            self.host.refresh_icons(requests);
        }
    }

    pub(super) fn selected_clipboard_image_id(&self) -> Option<String> {
        if self.overlays.subview.is_some() || self.search.scope != Scope::Clipboard {
            return None;
        }
        let row = self.search.results.get(self.search.selected)?;
        let Action::PasteClipboard { id, .. } = &row.action else {
            return None;
        };
        let is_image = self
            .clipboard
            .store
            .read()
            .entries
            .iter()
            .any(|clip| clip.id == *id && clip.kind == crate::model::ClipKind::Image);
        is_image.then(|| id.clone())
    }

    pub(super) fn sync_clip_thumbs(&mut self) {
        if !self.visible || self.overlays.subview.is_some() {
            return;
        }
        let Some(dir) = self.paths.clipboard_images.clone() else {
            return;
        };
        let mut thumb_targets: Vec<(String, String)> = Vec::new();
        {
            let data = self.clipboard.store.read();
            for row in &self.search.results {
                let Action::PasteClipboard { id, .. } = &row.action else {
                    continue;
                };
                let Some(clip) = data
                    .entries
                    .iter()
                    .find(|clip| clip.id == *id && clip.kind == crate::model::ClipKind::Image)
                else {
                    continue;
                };
                let Some(file) = clip.image_file.as_deref() else {
                    continue;
                };
                if !crate::clipboard::is_safe_image_filename(file) {
                    continue;
                }
                thumb_targets.push((id.clone(), file.to_owned()));
            }
        }
        let generation = self.clipboard.asset_generation;
        let mut requests = Vec::new();
        for (id, file) in thumb_targets {
            let pending_key = format!("thumb:{id}");
            if self.clipboard.thumbs.contains_key(&id)
                || self.clipboard.image_pending.contains(&pending_key)
                || self.clipboard.image_failed.contains(&pending_key)
            {
                continue;
            }
            self.clipboard.image_pending.insert(pending_key);
            requests.push(ClipImageRequest {
                generation,
                sequence: 0,
                clip_id: id,
                path: dir.join(file),
                kind: ClipImageKind::Thumbnail,
            });
        }
        for request in requests {
            self.host.load_clipboard_image(request);
        }
    }

    pub(super) fn sync_clip_preview(&mut self) {
        if !self.visible || self.overlays.subview.is_some() {
            self.clipboard.preview = None;
            self.clipboard
                .image_pending
                .retain(|key| !key.starts_with("preview:"));
            return;
        }
        let Some(dir) = self.paths.clipboard_images.clone() else {
            self.clipboard.preview = None;
            return;
        };
        let target_preview = self.selected_clipboard_image_id();
        if self
            .clipboard
            .preview
            .as_ref()
            .is_some_and(|(current, _)| Some(current) != target_preview.as_ref())
        {
            self.clipboard.preview = None;
        }
        let target_pending_key = target_preview.as_deref().map(|id| format!("preview:{id}"));
        self.clipboard.image_pending.retain(|key| {
            !key.starts_with("preview:")
                || target_pending_key
                    .as_deref()
                    .is_some_and(|target| key == target)
        });
        let Some(id) = target_preview else {
            return;
        };
        let pending_key = target_pending_key.expect("present when target_preview is Some");
        if self
            .clipboard
            .preview
            .as_ref()
            .is_some_and(|(current, _)| current == &id)
            || self.clipboard.image_pending.contains(&pending_key)
            || self.clipboard.image_failed.contains(&pending_key)
        {
            return;
        }
        let file = {
            let data = self.clipboard.store.read();
            data.entries
                .iter()
                .find(|clip| clip.id == id && clip.kind == crate::model::ClipKind::Image)
                .and_then(|clip| clip.image_file.as_deref())
                .filter(|file| crate::clipboard::is_safe_image_filename(file))
                .map(str::to_owned)
        };
        let Some(file) = file else {
            return;
        };
        self.clipboard.image_pending.insert(pending_key);
        self.clipboard.preview_sequence = self.clipboard.preview_sequence.wrapping_add(1);
        self.host.load_clipboard_image(ClipImageRequest {
            generation: self.clipboard.asset_generation,
            sequence: self.clipboard.preview_sequence.max(1),
            clip_id: id,
            path: dir.join(file),
            kind: ClipImageKind::Preview,
        });
    }

    pub(super) fn clipboard_has_image(&self, id: &str) -> bool {
        self.clipboard
            .store
            .read()
            .entries
            .iter()
            .any(|clip| clip.id == id && clip.kind == crate::model::ClipKind::Image)
    }

    /// Completion hook for a bounded clipboard thumbnail or preview decode.
    pub fn finish_clip_image(
        &mut self,
        generation: u64,
        clip_id: &str,
        kind: ClipImageKind,
        pixels: Option<Pixels>,
    ) {
        if generation != self.clipboard.asset_generation {
            return;
        }
        let pending_key = match kind {
            ClipImageKind::Thumbnail => format!("thumb:{clip_id}"),
            ClipImageKind::Preview => format!("preview:{clip_id}"),
        };
        self.clipboard.image_pending.remove(&pending_key);
        if !self.visible {
            return;
        }
        let wanted = match kind {
            ClipImageKind::Thumbnail => self.clipboard_has_image(clip_id),
            ClipImageKind::Preview => {
                self.selected_clipboard_image_id().as_deref() == Some(clip_id)
            }
        };
        if !wanted {
            return;
        }
        let Some(pixels) = pixels else {
            self.clipboard.image_failed.insert(pending_key);
            return;
        };
        match kind {
            ClipImageKind::Thumbnail => {
                const MAX_CACHED_CLIP_THUMBS: usize = 96;
                if self.clipboard.thumbs.contains_key(clip_id) {
                    self.clipboard
                        .thumb_order
                        .retain(|existing| existing != clip_id);
                }
                self.clipboard.thumbs.insert(clip_id.to_owned(), pixels);
                self.clipboard.thumb_order.push_back(clip_id.to_owned());
                while self.clipboard.thumbs.len() > MAX_CACHED_CLIP_THUMBS {
                    let Some(oldest) = self.clipboard.thumb_order.pop_front() else {
                        break;
                    };
                    self.clipboard.thumbs.remove(&oldest);
                }
            }
            ClipImageKind::Preview => {
                self.clipboard.preview = Some((clip_id.to_owned(), pixels));
            }
        }
    }

    /// Request off-thread OCR for clipboard images that have not been processed yet.
    pub fn ensure_clipboard_ocr(&mut self) {
        if !self.settings.ocr_images {
            return;
        }
        let Some(dir) = self.paths.clipboard_images.clone() else {
            return;
        };
        let pending: Vec<(String, String)> = {
            let data = self.clipboard.store.read();
            data.entries
                .iter()
                .filter_map(|clip| {
                    let current_ocr = clip.ocr_text.is_some()
                        && clip.ocr_version >= crate::model::OCR_PIPELINE_VERSION;
                    if !clip.is_image()
                        || current_ocr
                        || self.clipboard.ocr_pending.contains(&clip.id)
                        || self.clipboard.ocr_failed.contains(&clip.id)
                    {
                        return None;
                    }
                    let file = clip.image_file.clone()?;
                    if !crate::clipboard::is_safe_image_filename(&file) {
                        return None;
                    }
                    Some((clip.id.clone(), file))
                })
                .collect()
        };
        for (id, file) in pending {
            self.clipboard.ocr_pending.insert(id.clone());
            self.host.run_ocr(OcrRequest {
                id,
                path: dir.join(file),
            });
        }
    }

    /// Completion hook from the OCR worker. `None` means extraction failed.
    pub fn finish_clipboard_ocr(&mut self, id: &str, text: Option<String>) {
        self.clipboard.ocr_pending.remove(id);
        if !self.settings.ocr_images {
            return;
        }
        let Some(text) = text else {
            self.clipboard.ocr_failed.insert(id.to_owned());
            return;
        };
        self.clipboard.ocr_failed.remove(id);
        if self.clipboard.store.set_ocr_text(id, text) {
            self.host.clipboard_command(ClipboardCommand::Persist);
            self.invalidate_snapshot_volatile();
            if self.visible {
                self.recompute(false);
            }
        }
    }

    /// Receive a batch of extracted icons from the native host worker.
    pub fn finish_icon_batch(&mut self, batch: Vec<(String, Pixels)>) {
        const MAX_CACHED_ICONS: usize = 192;
        if !self.visible && !self.settings_ui.window_open {
            return;
        }
        // Applications can request an icon for every installed app, so allow enough room for
        // one icon per app while the Settings window is open to avoid evicting rows mid-list.
        let max_cached = if self.settings_ui.window_open {
            MAX_CACHED_ICONS.max(self.catalog.data.apps.len())
        } else {
            MAX_CACHED_ICONS
        };
        for (key, pixels) in batch {
            self.catalog.icon_pending.remove(&key);
            self.catalog.icon_failed.remove(&key);
            if self.catalog.icons.contains_key(&key) {
                self.catalog.icon_order.retain(|existing| existing != &key);
            }
            self.catalog.icons.insert(key.clone(), pixels);
            self.catalog.icon_order.push_back(key);
        }
        while self.catalog.icons.len() > max_cached {
            let Some(oldest) = self.catalog.icon_order.pop_front() else {
                break;
            };
            self.catalog.icons.remove(&oldest);
        }
    }

    /// Receive icon requests the host could not resolve so they leave the pending set and can
    /// be retried later instead of leaving their rows on the letter fallback forever.
    pub fn finish_icon_misses(&mut self, keys: Vec<String>) {
        if !self.visible && !self.settings_ui.window_open {
            return;
        }
        for key in keys {
            if self.catalog.icon_pending.remove(&key) {
                self.catalog.icon_failed.insert(key);
            }
        }
    }
}
