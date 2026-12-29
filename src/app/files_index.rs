use super::*;

impl AppState {
    pub fn refresh_system_drives(&mut self) {
        self.files.index.drives = crate::platform::system_index_roots();
    }

    /// Effective roots for background file search: defaults plus custom folders.
    pub fn effective_file_roots(&self) -> Vec<PathBuf> {
        crate::file_index::configured_roots_with_drives(&self.settings, &self.files.index.drives)
    }

    /// Effective scan/exclusion options for background file search.
    pub fn effective_file_scan_options(&self) -> crate::file_index::FileScanOptions {
        crate::file_index::FileScanOptions::from_settings(&self.settings)
    }

    pub(super) fn save_file_index_cache(&self) {
        let Some(path) = self.paths.file_index.as_deref() else {
            return;
        };
        if !self.settings.file_search {
            return;
        }
        let roots = self.effective_file_roots();
        if roots.is_empty() {
            return;
        }
        let options = self.effective_file_scan_options();
        if let Err(err) =
            crate::file_index::save_cache(path, &roots, &options, &self.files.index.entries)
        {
            eprintln!("runecall: file index cache: {err}");
        }
    }

    /// Start (or clear) the background file index for the effective roots. The native host
    /// loads a matching disk cache on its worker and is ready immediately on a cache hit; a
    /// missing/mismatched cache triggers a scan. Explicit refreshes force a full scan.
    pub fn start_file_index(&mut self) {
        self.start_file_index_with_scan(false);
    }

    /// Rescan the enabled roots even when a valid cache is present.
    pub fn refresh_file_index(&mut self) {
        if !self.settings.file_search {
            self.settings_ui.notice = Some(Notice::error(
                "Turn on File search before refreshing the index",
            ));
            return;
        }
        if self.files.index.loading {
            return;
        }
        self.start_file_index_with_scan(true);
    }

    pub(super) fn start_file_index_with_scan(&mut self, force_scan: bool) {
        self.refresh_system_drives();
        self.files.index.generation = self.files.index.generation.wrapping_add(1);
        let generation = self.files.index.generation;
        self.files.index.issues.clear();
        self.files.index.dirs_scanned = 0;
        self.files.index.files_found = 0;
        self.files.index.scan_progress.set(0.15);
        self.files.index.privileged_routes.clear();
        self.files.index.privileged_loading = false;
        self.files.index.privileged_scanned_routes.clear();
        let roots = self.effective_file_roots();
        let options = self.effective_file_scan_options();
        if !self.settings.file_search || roots.is_empty() {
            self.files.index.entries = Arc::new(Vec::new());
            self.files.index.privileged_files = Arc::new(Vec::new());
            self.files.index.roots.clear();
            self.files.index.options = crate::file_index::FileScanOptions::default();
            self.files.index.loading = false;
            self.host.refresh_files(FileScanRequest {
                generation,
                roots: Vec::new(),
                options,
                cache_path: self.paths.file_index.clone(),
                privileged_files: Arc::clone(&self.files.index.privileged_files),
                load_cache: false,
            });
            self.invalidate_snapshot();
            if self.visible {
                self.recompute(false);
            }
            return;
        }
        let roots_changed = roots.len() != self.files.index.roots.len()
            || roots.iter().any(|root| {
                !self
                    .files
                    .index
                    .roots
                    .iter()
                    .any(|old| crate::file_index::same_root(root, old))
            });
        let options_changed = options != self.files.index.options;
        if roots_changed && !self.files.index.privileged_files.is_empty() {
            crate::file_index::retain_files_under_roots(
                Arc::make_mut(&mut self.files.index.privileged_files),
                &roots,
            );
        }
        if options_changed && !self.files.index.entries.is_empty() {
            let matches_options = crate::file_index::file_options_predicate(&roots, &options);
            Arc::make_mut(&mut self.files.index.entries).retain(|file| matches_options(&file.path));
        }
        let async_cache = self.host.loads_file_index_cache_async();
        let needs_cache_load = !force_scan
            && self.paths.file_index.is_some()
            && (self.files.index.entries.is_empty() || roots_changed || options_changed);
        if async_cache {
            if roots_changed && !self.files.index.entries.is_empty() {
                crate::file_index::retain_files_under_roots(
                    Arc::make_mut(&mut self.files.index.entries),
                    &roots,
                );
            }
        } else {
            let mut cache_loaded = false;
            let mut privileged_loaded = false;
            if needs_cache_load && let Some(path) = self.paths.file_index.as_deref() {
                if let Some(cached) = crate::file_index::load_cache(path, &roots, &options) {
                    self.files.index.entries = Arc::new(cached);
                    cache_loaded = true;
                }
                let privileged_path = crate::file_index::privileged_cache_path(path);
                if let Some(cached) = crate::file_index::load_cache(
                    &privileged_path,
                    &roots,
                    &crate::file_index::FileScanOptions::privileged(),
                ) {
                    self.files.index.privileged_files = Arc::new(cached);
                    privileged_loaded = true;
                }
            }
            if !cache_loaded && !self.files.index.entries.is_empty() {
                crate::file_index::retain_files_under_roots(
                    Arc::make_mut(&mut self.files.index.entries),
                    &roots,
                );
            }
            if (cache_loaded || privileged_loaded) && !self.files.index.privileged_files.is_empty()
            {
                let base = Arc::unwrap_or_clone(std::mem::take(&mut self.files.index.entries));
                self.files.index.entries = Arc::new(crate::file_index::merge_file_lists(
                    base,
                    &self.files.index.privileged_files,
                ));
            }
        }
        self.files.index.loading = true;
        self.files.index.roots = roots.clone();
        self.files.index.options = options.clone();
        self.host.refresh_files(FileScanRequest {
            generation,
            roots,
            options,
            cache_path: self.paths.file_index.clone(),
            privileged_files: Arc::clone(&self.files.index.privileged_files),
            load_cache: async_cache && needs_cache_load,
        });
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
    }

    /// Start an elevated scan for protected folders discovered by the normal file scan.
    pub fn start_privileged_file_scan(&mut self) {
        if !self.settings.file_search {
            self.settings_ui.notice = Some(Notice::error(
                "Turn on File search before indexing protected folders",
            ));
            return;
        }
        if self.files.index.privileged_loading {
            return;
        }
        let roots = self.effective_file_roots();
        if roots.is_empty() {
            self.settings_ui.notice = Some(Notice::error("No folders are enabled for file search"));
            return;
        }
        let routes: Vec<PathBuf> = self
            .files
            .index
            .privileged_routes
            .iter()
            .filter(|route| crate::file_index::path_within_roots(route, &roots))
            .cloned()
            .collect();
        if routes.is_empty() {
            self.settings_ui.notice = Some(Notice::info(
                "No administrator or sudo folders were skipped by the last scan",
            ));
            return;
        }
        self.files.index.privileged_loading = true;
        self.files.index.privileged_scanned_routes = routes.clone();
        self.files.index.scan_progress.set(0.15);
        let request = PrivilegedScanRequest {
            generation: self.files.index.generation,
            roots,
            routes,
            cache_path: self
                .paths
                .file_index
                .as_deref()
                .map(crate::file_index::privileged_cache_path),
            existing_files: Arc::clone(&self.files.index.entries),
            existing_privileged: Arc::clone(&self.files.index.privileged_files),
        };
        if let Err(err) = self.host.scan_privileged_routes(request) {
            self.files.index.privileged_loading = false;
            self.files.index.privileged_scanned_routes.clear();
            self.settings_ui.notice = Some(Notice::error(err));
        }
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
    }

    /// Called by the native worker when the background file scan completes.
    #[cfg(test)]
    pub fn finish_file_index(&mut self, files: Vec<FileEntry>, issues: Vec<String>) {
        let generation = self.files.index.generation;
        self.finish_file_index_for(generation, files, issues, Vec::new());
    }

    /// Live counters from the background scan worker while `files_loading` is true.
    pub fn update_file_scan_progress(
        &mut self,
        generation: u64,
        dirs_scanned: usize,
        files_found: usize,
    ) {
        if generation != self.files.index.generation
            || !self.settings.file_search
            || !self.files.index.loading
        {
            return;
        }
        self.files.index.dirs_scanned = dirs_scanned;
        self.files.index.files_found = files_found;
    }

    /// Pulses the indeterminate indexing bar while the Files section is open.
    pub fn poll_file_scan_progress(&mut self, now: f64, tx: &mut Tx) {
        if !(self.files.index.loading || self.files.index.privileged_loading)
            || !self.settings_ui.window_open
        {
            return;
        }
        if self.settings_ui.tab != SettingsTab::Files {
            return;
        }
        if self.settings.reduced_motion {
            self.files.index.scan_progress.set(0.35);
            return;
        }
        let wave = ((now * 4.2).sin() * 0.5 + 0.5) as f32;
        self.files.index.scan_progress.set(0.10 + 0.80 * wave);
        tx.wake_after(std::time::Duration::from_millis(16));
    }

    /// Completion hook carrying raw scan results (used by tests and headless hosts).
    #[cfg(test)]
    pub fn finish_file_index_for(
        &mut self,
        generation: u64,
        files: Vec<FileEntry>,
        issues: Vec<String>,
        privileged_routes: Vec<PathBuf>,
    ) {
        if generation != self.files.index.generation || !self.settings.file_search {
            return;
        }
        let merged = crate::file_index::merge_file_lists(files, &self.files.index.privileged_files);
        self.finish_file_index_computed_for(
            generation,
            Arc::new(merged),
            Arc::clone(&self.files.index.privileged_files),
            issues,
            privileged_routes,
        );
    }

    /// Completion hook when a matching disk cache was loaded and no scan is needed.
    pub fn finish_file_index_cache_ready_for(
        &mut self,
        generation: u64,
        files: Arc<Vec<FileEntry>>,
        privileged_files: Arc<Vec<FileEntry>>,
    ) {
        if generation != self.files.index.generation
            || !self.settings.file_search
            || !self.files.index.loading
        {
            return;
        }
        self.files.index.entries = files;
        self.files.index.privileged_files = privileged_files;
        self.files.index.loading = false;
        self.files.index.dirs_scanned = 0;
        self.files.index.files_found = 0;
        self.files.index.scan_progress.set(0.0);
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
    }

    /// Completion hook for a background scan whose merge/sort already ran on the worker.
    pub fn finish_file_index_computed_for(
        &mut self,
        generation: u64,
        files: Arc<Vec<FileEntry>>,
        privileged_files: Arc<Vec<FileEntry>>,
        issues: Vec<String>,
        privileged_routes: Vec<PathBuf>,
    ) {
        if generation != self.files.index.generation || !self.settings.file_search {
            return;
        }
        self.files.index.entries = files;
        self.files.index.privileged_files = privileged_files;
        self.files.index.issues = issues;
        self.files.index.privileged_routes = privileged_routes;
        self.files.index.loading = false;
        self.files.index.dirs_scanned = 0;
        self.files.index.files_found = 0;
        #[cfg(test)]
        self.save_file_index_cache();
        self.reset_list_scroll();
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
    }

    /// Completion hook for the elevated scan of protected folders (raw scan results).
    #[cfg(test)]
    pub fn finish_privileged_file_scan_for(
        &mut self,
        generation: u64,
        files: Vec<FileEntry>,
        issues: Vec<String>,
        privileged_routes: Vec<PathBuf>,
    ) {
        if generation != self.files.index.generation
            || !self.settings.file_search
            || !self.files.index.privileged_loading
        {
            return;
        }
        let roots = self.effective_file_roots();
        let scanned_routes = if self.files.index.privileged_scanned_routes.is_empty() {
            self.files.index.privileged_routes.clone()
        } else {
            self.files.index.privileged_scanned_routes.clone()
        };
        let (merged, merged_privileged, added) = crate::file_index::merge_privileged_scan(
            &self.files.index.entries,
            &self.files.index.privileged_files,
            &scanned_routes,
            &roots,
            files,
        );
        let privileged_files = Arc::new(merged_privileged);
        if let Some(path) = self.paths.file_index.as_deref() {
            let privileged_path = crate::file_index::privileged_cache_path(path);
            if let Err(err) = crate::file_index::save_cache(
                &privileged_path,
                &roots,
                &crate::file_index::FileScanOptions::privileged(),
                &privileged_files,
            ) {
                eprintln!("runecall: privileged file index cache: {err}");
            }
        }
        self.finish_privileged_file_scan_computed_for(
            generation,
            Arc::new(merged),
            privileged_files,
            added,
            scanned_routes.len(),
            issues,
            privileged_routes,
        );
    }

    /// Completion hook for an elevated scan whose merge/sort already ran on the worker thread.
    #[allow(clippy::too_many_arguments)]
    pub fn finish_privileged_file_scan_computed_for(
        &mut self,
        generation: u64,
        files: Arc<Vec<FileEntry>>,
        privileged_files: Arc<Vec<FileEntry>>,
        added: usize,
        routes_scanned: usize,
        issues: Vec<String>,
        privileged_routes: Vec<PathBuf>,
    ) {
        if generation != self.files.index.generation
            || !self.settings.file_search
            || !self.files.index.privileged_loading
        {
            return;
        }
        self.files.index.entries = files;
        self.files.index.privileged_files = privileged_files;
        self.files.index.issues.extend(issues);
        // Routes that remained unreadable even after elevation would only cause an endless UAC
        // prompt loop, so drop anything under the routes that were just submitted, while
        // preserving skipped routes outside this submission.
        let scanned_routes = std::mem::take(&mut self.files.index.privileged_scanned_routes);
        let prior_routes = std::mem::take(&mut self.files.index.privileged_routes);
        let mut remaining: Vec<PathBuf> = prior_routes
            .into_iter()
            .filter(|route| {
                !scanned_routes.iter().any(|scanned| {
                    crate::file_index::path_within_roots(route, std::slice::from_ref(scanned))
                })
            })
            .collect();
        for route in privileged_routes {
            if scanned_routes.iter().any(|scanned| {
                crate::file_index::path_within_roots(&route, std::slice::from_ref(scanned))
            }) {
                continue;
            }
            if !remaining
                .iter()
                .any(|existing| crate::file_index::same_root(existing, &route))
            {
                remaining.push(route);
            }
        }
        self.files.index.privileged_routes = remaining;
        self.files.index.privileged_loading = false;
        self.files.index.scan_progress.set(0.0);
        self.settings_ui.notice = Some(if added == 0 {
            Notice::info("Privileged routes scanned - no extra files found")
        } else {
            Notice::success(format!(
                "Indexed {} file(s) from {routes_scanned} privileged folder(s)",
                crate::model::format_count(added)
            ))
        });
        self.reset_list_scroll();
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
    }

    /// Completion hook when privileged elevation was cancelled or failed.
    pub fn finish_privileged_file_scan_error_for(&mut self, generation: u64, error: String) {
        if generation != self.files.index.generation || !self.files.index.privileged_loading {
            return;
        }
        self.files.index.privileged_loading = false;
        self.files.index.privileged_scanned_routes.clear();
        self.files.index.scan_progress.set(0.0);
        self.settings_ui.notice = Some(Notice::error(error));
    }

    /// Completion hook for a raw incremental file-index update (used by tests).
    #[cfg(test)]
    pub fn finish_file_watch_for(&mut self, generation: u64, files: Vec<FileEntry>) {
        if generation != self.files.index.generation || !self.settings.file_search {
            return;
        }
        let merged = crate::file_index::merge_file_lists(files, &self.files.index.privileged_files);
        self.finish_file_watch_computed_for(generation, Arc::new(merged));
    }

    /// Completion hook for a watcher batch already merged with privileged files off-thread.
    pub fn finish_file_watch_computed_for(&mut self, generation: u64, files: Arc<Vec<FileEntry>>) {
        if generation != self.files.index.generation || !self.settings.file_search {
            return;
        }
        let prev_id = self.previous_row_id();
        self.files.index.entries = files;
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
            self.select_preserving_id(prev_id);
        }
    }

    /// Apply debounced create/remove/rename paths from the file watcher incrementally.
    pub fn on_file_paths_changed(&mut self, paths: Vec<PathBuf>) {
        if !self.settings.file_search || paths.is_empty() {
            return;
        }
        let roots = self.effective_file_roots();
        if roots.is_empty() {
            return;
        }
        let options = self.effective_file_scan_options();
        if let Some(cache_path) = self.paths.file_index.clone()
            && self.host.apply_file_watch(FileWatchRequest {
                generation: self.files.index.generation,
                roots: roots.clone(),
                options: options.clone(),
                changed: paths.clone(),
                cache_path,
            })
        {
            self.invalidate_snapshot();
            if self.visible {
                self.recompute(false);
            }
            return;
        }
        // Headless/test hosts apply synchronously so state transitions stay deterministic.
        if crate::file_index::apply_path_changes(
            Arc::make_mut(&mut self.files.index.entries),
            &roots,
            &options,
            &paths,
        ) {
            self.save_file_index_cache();
            let prev_id = self.previous_row_id();
            self.invalidate_snapshot();
            if self.visible {
                self.recompute(false);
                self.select_preserving_id(prev_id);
            }
        }
    }

    /// Watcher error or buffer-overflow notification: schedule a fresh background full scan.
    pub fn on_file_watch_rescan(&mut self) {
        if self.settings.file_search {
            self.start_file_index_with_scan(true);
        }
    }

    /// Start the background Start Menu index if it has not been loaded yet.
    pub fn start_initial_index(&mut self) {
        if !self.catalog.data.apps_loaded {
            self.catalog.apps_loading = true;
            self.host.refresh_apps();
        }
    }

    /// Append an issue to the persistent startup warning banner.
    pub fn add_startup_warning(&mut self, message: String) {
        self.startup_warning = Some(match self.startup_warning.take() {
            Some(existing) => format!("{existing} - {message}"),
            None => message,
        });
    }

    /// Whether any persistent warning banner would be shown, without cloning issue strings.
    pub fn has_persistent_issues(&self) -> bool {
        self.startup_warning.is_some()
            || !self.config_issues.is_empty()
            || !self.hotkeys.issues.is_empty()
            || !self.files.index.issues.is_empty()
            || self.catalog.data.all_issues().next().is_some()
    }

    /// Issues shown in the persistent warning banner(s).
    pub fn persistent_issues(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(warning) = &self.startup_warning {
            out.push(warning.clone());
        }
        out.extend(self.config_issues.iter().cloned());
        out.extend(self.hotkeys.issues.iter().cloned());
        out.extend(self.files.index.issues.iter().cloned());
        out.extend(self.catalog.data.all_issues().cloned());
        out
    }
}
