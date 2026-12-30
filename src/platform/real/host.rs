use super::*;

impl RealHost {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        handle: AppHandle<AppState>,
        store: Arc<ClipboardStore>,
        paused: Arc<AtomicBool>,
        overlay_visible: Arc<AtomicBool>,
        clipboard_path: Option<PathBuf>,
        commands_path: Option<PathBuf>,
        clipboard_denylist: Vec<String>,
        hud: Option<OverlayHandle<crate::hud::HudState>>,
        tray_slot: TraySlot,
        plugin_paths: PluginPaths,
        plugin_dev_paths: Vec<String>,
    ) -> Self {
        let plugin_platform = if cfg!(windows) {
            "windows"
        } else if cfg!(target_os = "linux") {
            "linux"
        } else {
            std::env::consts::OS
        }
        .to_owned();
        let dev_paths: Vec<PathBuf> = plugin_dev_paths.iter().map(PathBuf::from).collect();
        let (initial_plugins, initial_issues) = crate::plugins::discovery::discover_plugins(
            &plugin_paths.plugins_dir,
            &dev_paths,
            &plugin_platform,
        );
        let initial_plugin_discovery =
            Mutex::new(Some((initial_plugins.clone(), initial_issues.clone())));
        let (plugin_sender, plugin_rx) = mpsc::channel::<PluginWorkerMessage>();
        let worker_services = RealPluginServices {
            handle: handle.clone(),
            store: PluginStore::new(plugin_paths.clone()),
            fetcher: Arc::new(CurlHttpFetcher),
            context: Mutex::new(None),
        };
        let artwork_dispatcher = PluginArtworkDispatcher::spawn(handle.clone());
        let shared_dev_paths = Arc::new(std::sync::RwLock::new(plugin_dev_paths.clone()));
        let worker_paths = plugin_paths.clone();
        let worker_dev_paths = Arc::clone(&shared_dev_paths);
        let worker_platform = plugin_platform.clone();
        let plugin_worker = std::thread::Builder::new()
            .name("runecall-plugins".to_owned())
            .spawn(move || {
                let mut manager =
                    PluginManager::new(initial_plugins, initial_issues, worker_paths.clone());
                for issue in manager.issues() {
                    eprintln!(
                        "runecall: plugin issue at {}: {}",
                        issue.path.display(),
                        issue.message
                    );
                }
                const SEARCH_DEBOUNCE: Duration = Duration::from_millis(160);
                let mut pending: VecDeque<PluginWorkerMessage> = VecDeque::new();
                loop {
                    let message = if let Some(msg) = pending.pop_front() {
                        msg
                    } else {
                        match manager.next_idle_deadline() {
                            None => match plugin_rx.recv() {
                                Ok(message) => message,
                                Err(_) => break,
                            },
                            Some(wait) => match plugin_rx.recv_timeout(wait) {
                                Ok(message) => message,
                                Err(mpsc::RecvTimeoutError::Timeout) => {
                                    manager.reap_idle_gracefully(&worker_services);
                                    continue;
                                }
                                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                            },
                        }
                    };
                    match message {
                        PluginWorkerMessage::Shutdown => {
                            manager.shutdown_all_gracefully(&worker_services);
                            break;
                        }
                        PluginWorkerMessage::Request(PluginHostRequest::Reload) => {
                            let dev: Vec<PathBuf> = worker_dev_paths
                                .read()
                                .unwrap_or_else(|err| err.into_inner())
                                .iter()
                                .map(PathBuf::from)
                                .collect();
                            let (plugins, issues) = crate::plugins::discovery::discover_plugins(
                                &worker_paths.plugins_dir,
                                &dev,
                                &worker_platform,
                            );
                            manager.shutdown_all_gracefully(&worker_services);
                            manager = PluginManager::new(plugins, issues, worker_paths.clone());
                            for issue in manager.issues() {
                                eprintln!(
                                    "runecall: plugin issue at {}: {}",
                                    issue.path.display(),
                                    issue.message
                                );
                            }
                        }
                        PluginWorkerMessage::StopPluginSync { plugin_id, reply } => {
                            manager.remove_session(&plugin_id);
                            let _ = reply.send(());
                        }
                        PluginWorkerMessage::UninstallPlugin { plugin_id, reply } => {
                            let result = if !crate::plugins::valid_plugin_id(&plugin_id) {
                                Err("invalid plugin id".to_owned())
                            } else {
                                manager.remove_session(&plugin_id);
                                let plugin_dir = worker_paths.plugins_dir.join(&plugin_id);
                                let remove_result = match std::fs::remove_dir_all(&plugin_dir) {
                                    Ok(()) => Ok(()),
                                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                                        Ok(())
                                    }
                                    Err(err) => Err(format!(
                                        "could not remove {}: {err}",
                                        plugin_dir.display()
                                    )),
                                };
                                remove_result.and_then(|()| {
                                    PluginStore::new(worker_paths.clone())
                                        .clear_plugin_data(&plugin_id)
                                })
                            };
                            if result.is_ok() {
                                manager.shutdown_all_gracefully(&worker_services);
                                let dev: Vec<PathBuf> = worker_dev_paths
                                    .read()
                                    .unwrap_or_else(|err| err.into_inner())
                                    .iter()
                                    .map(PathBuf::from)
                                    .collect();
                                let (plugins, issues) = crate::plugins::discovery::discover_plugins(
                                    &worker_paths.plugins_dir,
                                    &dev,
                                    &worker_platform,
                                );
                                manager = PluginManager::new(plugins, issues, worker_paths.clone());
                                for issue in manager.issues() {
                                    eprintln!(
                                        "runecall: plugin issue at {}: {}",
                                        issue.path.display(),
                                        issue.message
                                    );
                                }
                            }
                            let _ = reply.send(result);
                        }
                        PluginWorkerMessage::Request(
                            PluginHostRequest::RestartPlugin { plugin_id }
                            | PluginHostRequest::StopPlugin { plugin_id },
                        ) => {
                            manager.remove_session(&plugin_id);
                        }
                        PluginWorkerMessage::Request(PluginHostRequest::ReapIdle) => {
                            let _ = manager.reap_idle_gracefully(&worker_services);
                        }
                        PluginWorkerMessage::Request(PluginHostRequest::ShutdownAll) => {
                            manager.shutdown_all_gracefully(&worker_services);
                        }
                        PluginWorkerMessage::Request(
                            mut req @ PluginHostRequest::EventSearchChanged { .. },
                        ) => {
                            let (mut pid, mut sid, mut debounce) = match &req {
                                PluginHostRequest::EventSearchChanged {
                                    plugin_id,
                                    session_id,
                                    debounce,
                                    ..
                                } => (plugin_id.clone(), *session_id, *debounce),
                                _ => unreachable!(),
                            };
                            while debounce {
                                match plugin_rx.recv_timeout(SEARCH_DEBOUNCE) {
                                    Ok(PluginWorkerMessage::Request(
                                        next @ PluginHostRequest::EventSearchChanged { .. },
                                    )) => {
                                        let matches = matches!(
                                            &next,
                                            PluginHostRequest::EventSearchChanged {
                                                plugin_id: npid,
                                                session_id: nsid,
                                                ..
                                            } if npid == &pid && *nsid == sid
                                        );
                                        if matches {
                                            if let PluginHostRequest::EventSearchChanged {
                                                plugin_id: npid,
                                                session_id: nsid,
                                                debounce: ndebounce,
                                                ..
                                            } = &next
                                            {
                                                pid = npid.clone();
                                                sid = *nsid;
                                                debounce = *ndebounce;
                                            }
                                            req = next;
                                        } else {
                                            pending.push_back(PluginWorkerMessage::Request(next));
                                            break;
                                        }
                                    }
                                    Ok(other) => {
                                        pending.push_back(other);
                                        break;
                                    }
                                    Err(mpsc::RecvTimeoutError::Timeout)
                                    | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                                }
                            }
                            dispatch_plugin_request(&mut manager, req, &worker_services);
                        }
                        PluginWorkerMessage::Request(
                            mut req @ PluginHostRequest::EventSelectionChanged { .. },
                        ) => {
                            while let Ok(next) = plugin_rx.try_recv() {
                                let superseded = match (&req, &next) {
                                    (
                                        PluginHostRequest::EventSelectionChanged {
                                            plugin_id: pid,
                                            session_id: sid,
                                            ..
                                        },
                                        PluginWorkerMessage::Request(
                                            PluginHostRequest::EventSelectionChanged {
                                                plugin_id: npid,
                                                session_id: nsid,
                                                ..
                                            },
                                        ),
                                    ) => pid == npid && sid == nsid,
                                    _ => false,
                                };
                                if superseded {
                                    if let PluginWorkerMessage::Request(next_req) = next {
                                        req = next_req;
                                    }
                                } else {
                                    pending.push_back(next);
                                }
                            }
                            dispatch_plugin_request(&mut manager, req, &worker_services);
                        }
                        PluginWorkerMessage::Request(request) => {
                            dispatch_plugin_request(&mut manager, request, &worker_services);
                        }
                    }
                }
                manager.shutdown_all_gracefully(&worker_services);
            })
            .ok();
        let icon_cache_dir = clipboard_path
            .as_ref()
            .and_then(|p| p.parent().map(|dir| dir.join("icon-cache")))
            .unwrap_or_else(|| std::env::temp_dir().join("runecall-icon-cache"));
        let commands_watcher =
            commands_path.and_then(|path| {
                match watcher::spawn_commands_watcher(handle.clone(), path) {
                    Ok(watcher) => Some(watcher),
                    Err(err) => {
                        eprintln!("runecall: commands watcher: {err}");
                        None
                    }
                }
            });
        let clipboard_worker = win_clipboard::spawn_worker(
            handle.clone(),
            store,
            paused,
            Arc::clone(&overlay_visible),
            clipboard_path,
            clipboard_denylist,
        );
        let media_worker =
            match win_media::MediaWorker::spawn(handle.clone(), Arc::clone(&overlay_visible)) {
                Ok(worker) => Some(worker),
                Err(err) => {
                    eprintln!("runecall: {err}");
                    None
                }
            };
        let clip_image_generation = Arc::new(AtomicU64::new(0));
        let clip_image_preview_sequence = Arc::new(AtomicU64::new(0));
        let clip_image_sender = spawn_clip_image_worker(
            handle.clone(),
            Arc::clone(&clip_image_generation),
            Arc::clone(&clip_image_preview_sequence),
        );
        let ocr_sender = spawn_ocr_worker(handle.clone());
        let capture_cancel = CaptureCancel::default();
        let screen_ocr_sender = spawn_screen_ocr_worker(handle.clone(), capture_cancel.clone());
        let color_picker_sender = spawn_color_picker_worker(handle.clone(), capture_cancel.clone());
        let preview_sender = spawn_preview_worker(handle.clone());
        let file_index_lock = Arc::new(Mutex::new(()));
        let file_index_cache: FileIndexCacheSlot = Arc::new(FileIndexCache::default());
        let privileged_files: PrivilegedFilesSlot = Arc::new(Mutex::new((0, Arc::new(Vec::new()))));
        let file_watch_sender = spawn_file_watch_worker(
            handle.clone(),
            Arc::clone(&file_index_lock),
            Arc::clone(&file_index_cache),
            Arc::clone(&privileged_files),
        );
        Self {
            handle,
            scan_in_flight: Arc::new(AtomicBool::new(false)),
            icon_scan_in_flight: Arc::new(AtomicBool::new(false)),
            icon_pending: Arc::new(Mutex::new(Vec::new())),
            clip_image_generation,
            clip_image_preview_sequence,
            clip_image_sender,
            file_scan_schedule: Arc::new(Mutex::new(FileScanSchedule::default())),
            privileged_scan_cancel: Mutex::new(None),
            file_index_lock,
            file_index_cache,
            privileged_files,
            file_index_shutdown_flushed: AtomicBool::new(false),
            file_watch_sender,
            script_children: Arc::new(Mutex::new(HashMap::new())),
            icon_cache_dir,
            clipboard_worker,
            tray_slot,
            file_watcher: Mutex::new(None),
            ocr_sender,
            screen_ocr_sender,
            color_picker_sender,
            capture_cancel,
            preview_sender,
            _commands_watcher: commands_watcher,
            hud,
            hud_seq: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            hud_visible: Arc::new(AtomicU64::new(0)),
            trim_seq: Arc::new(AtomicU64::new(0)),
            ui_visible: overlay_visible,
            previous_foreground: AtomicIsize::new(0),
            main_shortcut_id: Mutex::new(None),
            clipboard_shortcut_id: Mutex::new(None),
            entry_shortcut_ids: Mutex::new(HashMap::new()),
            #[cfg(target_os = "linux")]
            linux_hotkeys: native::hotkeys::HotkeyManager::default(),
            #[cfg(target_os = "linux")]
            async_hotkeys: Arc::new(AsyncHotkeyTracker::default()),
            keep_awake: Mutex::new(None),
            media_worker,
            reduced_motion: Arc::new(AtomicBool::new(false)),
            launcher_monitor: Mutex::new(None),
            plugin_paths,
            plugin_dev_paths: shared_dev_paths,
            plugin_platform,
            initial_plugin_discovery,
            plugin_sender,
            artwork_dispatcher,
            _plugin_worker: plugin_worker,
            plugin_status_ticker: Arc::new((Mutex::new(false), Condvar::new())),
            plugin_status_ticker_started: AtomicBool::new(false),
        }
    }

    pub(super) fn show_hud_for_duration(
        &self,
        title: &str,
        body: &str,
        duration: std::time::Duration,
    ) {
        let Some(hud) = &self.hud else {
            return;
        };
        let seq = self
            .hud_seq
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1;
        let title = title.to_owned();
        let body = body.to_owned();
        let reduced_motion = self.reduced_motion.load(Ordering::Acquire);
        hud.update(move |s: &mut crate::hud::HudState, _tx: &mut Tx| {
            s.title = title;
            s.body = body;
            s.seq = seq;
            s.reduced_motion = reduced_motion;
        });
        self.hud_visible.store(seq, Ordering::Release);
        hud.show();
        let hud_for_thread = hud.clone();
        let seqs = Arc::clone(&self.hud_seq);
        let hud_visible = Arc::clone(&self.hud_visible);
        let ui_visible = Arc::clone(&self.ui_visible);
        let spawned = std::thread::Builder::new()
            .name("runecall-hud".to_owned())
            .spawn(move || {
                std::thread::sleep(duration);
                if seqs.load(std::sync::atomic::Ordering::SeqCst) == seq {
                    let _ =
                        hud_visible.compare_exchange(seq, 0, Ordering::AcqRel, Ordering::Acquire);
                    let hud_for_hide = hud_for_thread.clone();
                    hud_for_thread.update(move |s: &mut crate::hud::HudState, _tx: &mut Tx| {
                        if s.seq == seq {
                            hud_for_hide.hide();
                        }
                    });
                    if cfg!(windows) {
                        std::thread::sleep(Duration::from_millis(400));
                        if seqs.load(std::sync::atomic::Ordering::SeqCst) == seq
                            && !ui_visible.load(Ordering::Acquire)
                        {
                            memory::trim_after_hide();
                        }
                    }
                }
            });
        if spawned.is_err() {
            let _ = self
                .hud_visible
                .compare_exchange(seq, 0, Ordering::AcqRel, Ordering::Acquire);
            hud.hide();
        }
    }

    pub(super) fn previous_foreground(&self) -> isize {
        self.previous_foreground.load(Ordering::Acquire)
    }

    /// Restore the window that was foreground before the overlay appeared. Used before launches
    /// so shell dialogues and newly opened apps follow the user's previous context.
    pub(super) fn restore_for_launch(&self) {
        let previous = self.previous_foreground();
        if previous != 0 {
            let _ = win_windows::focus_window(previous);
        }
    }

    pub(super) fn sync_file_watcher(&self, roots: &[PathBuf]) {
        let mut slot = self
            .file_watcher
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        if roots.is_empty() {
            *slot = None;
            return;
        }
        match watcher::spawn_file_watcher(self.handle.clone(), roots.to_vec()) {
            Ok(watcher) => *slot = Some(watcher),
            Err(err) => {
                eprintln!("runecall: file watcher: {err}");
                *slot = None;
            }
        }
    }

    pub(super) fn spawn_file_scan(&self) {
        let handle = self.handle.clone();
        let schedule = Arc::clone(&self.file_scan_schedule);
        let index_lock = Arc::clone(&self.file_index_lock);
        let cache_slot = Arc::clone(&self.file_index_cache);
        let privileged_slot = Arc::clone(&self.privileged_files);
        let watch_sender = self.file_watch_sender.clone();
        let spawned = std::thread::Builder::new()
            .name("runecall-files".to_owned())
            .spawn(move || {
                let mut scan_guard = FileScanGuard {
                    schedule: Arc::clone(&schedule),
                    armed: true,
                };
                loop {
                    let (request, cancel) = {
                        let mut guard = schedule.lock().unwrap_or_else(|err| err.into_inner());
                        let Some((request, cancel)) = guard.pending.take() else {
                            guard.in_flight = false;
                            guard.cancel = None;
                            scan_guard.armed = false;
                            break;
                        };
                        guard.cancel = Some(Arc::clone(&cancel));
                        (request, cancel)
                    };
                    let generation = request.generation;
                    let mut cancelled = false;
                    let mut nudge = false;
                    let mut cache_hit = false;
                    let mut rewrite_cache = false;
                    {
                        let _index_guard = index_lock.lock().unwrap_or_else(|err| err.into_inner());
                        let epoch = cache_slot.epoch.load(Ordering::Acquire);
                        if request.load_cache
                            && let Some(cache_path) = request.cache_path.as_deref()
                        {
                            let privileged_path =
                                crate::file_index::privileged_cache_path(cache_path);
                            let mut loaded_privileged: Option<Arc<Vec<FileEntry>>> = None;
                            let privileged_options =
                                crate::file_index::FileScanOptions::privileged();
                            if let Some(cached) = crate::file_index::load_cache(
                                &privileged_path,
                                &request.roots,
                                &privileged_options,
                            ) {
                                let loaded = Arc::new(cached);
                                let mut slot = privileged_slot
                                    .lock()
                                    .unwrap_or_else(|err| err.into_inner());
                                if slot.0 == generation {
                                    *slot = (generation, Arc::clone(&loaded));
                                    loaded_privileged = Some(loaded);
                                }
                            }
                            let privileged =
                                privileged_files_for_generation(&privileged_slot, generation);
                            if !cancel.load(Ordering::Acquire)
                                && cache_slot.epoch.load(Ordering::Acquire) == epoch
                                && let Some((cached, legacy)) =
                                    crate::file_index::load_cache_with_legacy(
                                        cache_path,
                                        &request.roots,
                                        &request.options,
                                    )
                            {
                                let cached = Arc::new(cached);
                                let merged = if privileged.is_empty() {
                                    Arc::clone(&cached)
                                } else {
                                    Arc::new(crate::file_index::merge_file_lists(
                                        (*cached).clone(),
                                        &privileged,
                                    ))
                                };
                                let mut slot = cache_slot
                                    .slot
                                    .lock()
                                    .unwrap_or_else(|err| err.into_inner());
                                if cache_slot.epoch.load(Ordering::Acquire) == epoch
                                    && !cancel.load(Ordering::Acquire)
                                {
                                    *slot = Some(CachedFileIndex {
                                        generation,
                                        roots: request.roots.clone(),
                                        options: request.options.clone(),
                                        cache_path: cache_path.to_path_buf(),
                                        files: cached,
                                        keys: None,
                                        dirty: legacy,
                                        last_change: Instant::now(),
                                        revision: next_cache_revision(&cache_slot),
                                    });
                                    drop(slot);
                                    cache_hit = true;
                                    rewrite_cache = legacy;
                                    let privileged = loaded_privileged.unwrap_or(privileged);
                                    // A matching cache is ready immediately; do not rescan every
                                    // drive on startup. Explicit refreshes bypass cache loading.
                                    handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                                        s.finish_file_index_cache_ready_for(
                                            generation, merged, privileged,
                                        );
                                    });
                                }
                            }
                        }
                        if cache_hit {
                            // Leave the index guard before the loop tail sends a flush request.
                        } else {
                            let mut last_progress = Instant::now();
                            let progress_handle = handle.clone();
                            let scan = crate::file_index::scan_file_roots_with_progress(
                                &request.roots,
                                &request.options,
                                Some(&cancel),
                                &mut |progress| {
                                    if last_progress.elapsed() >= Duration::from_millis(120) {
                                        last_progress = Instant::now();
                                        progress_handle.update(
                                            move |s: &mut AppState, _tx: &mut Tx| {
                                                s.update_file_scan_progress(
                                                    generation,
                                                    progress.dirs_scanned,
                                                    progress.files_found,
                                                );
                                            },
                                        );
                                    }
                                },
                            );
                            let scan_files = Arc::new(scan.files);
                            if cancel.load(Ordering::Acquire)
                                || cache_slot.epoch.load(Ordering::Acquire) != epoch
                            {
                                cancelled = true;
                            } else {
                                let mut stored = request.cache_path.is_none();
                                if let Some(cache_path) = &request.cache_path {
                                    let save_result = crate::file_index::save_cache(
                                        cache_path,
                                        &request.roots,
                                        &request.options,
                                        &scan_files,
                                    );
                                    let dirty = match save_result {
                                        Ok(()) => false,
                                        Err(err) => {
                                            eprintln!("runecall: file index cache: {err}");
                                            true
                                        }
                                    };
                                    let mut slot = cache_slot
                                        .slot
                                        .lock()
                                        .unwrap_or_else(|err| err.into_inner());
                                    if cache_slot.epoch.load(Ordering::Acquire) == epoch
                                        && !cancel.load(Ordering::Acquire)
                                    {
                                        *slot = Some(CachedFileIndex {
                                            generation,
                                            roots: request.roots.clone(),
                                            options: request.options.clone(),
                                            cache_path: cache_path.clone(),
                                            files: Arc::clone(&scan_files),
                                            keys: Some(crate::file_index::file_index_keys(
                                                &scan_files,
                                            )),
                                            dirty,
                                            last_change: Instant::now(),
                                            revision: next_cache_revision(&cache_slot),
                                        });
                                        nudge = dirty;
                                        stored = true;
                                    }
                                } else if cancel.load(Ordering::Acquire)
                                    || cache_slot.epoch.load(Ordering::Acquire) != epoch
                                {
                                    cancelled = true;
                                    stored = false;
                                }
                                if stored && !cancelled {
                                    let privileged = privileged_files_for_generation(
                                        &privileged_slot,
                                        generation,
                                    );
                                    let merged = if privileged.is_empty() {
                                        Arc::clone(&scan_files)
                                    } else {
                                        Arc::new(crate::file_index::merge_file_lists(
                                            (*scan_files).clone(),
                                            &privileged,
                                        ))
                                    };
                                    // Queue the UI update while still holding the index lock so any
                                    // watcher batch computed on top of this scan is delivered after it.
                                    handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                                        s.finish_file_index_computed_for(
                                            generation,
                                            merged,
                                            privileged,
                                            scan.issues,
                                            scan.privileged_routes,
                                        );
                                    });
                                } else {
                                    cancelled = true;
                                }
                            }
                        }
                    }
                    if cache_hit {
                        if rewrite_cache {
                            let _ = watch_sender.send(FileWatchMessage::Flush(None));
                        }
                        continue;
                    }
                    if cancelled {
                        continue;
                    }
                    if nudge {
                        let _ = watch_sender.send(FileWatchMessage::Nudge);
                    }
                }
            });
        if let Err(err) = spawned {
            let mut schedule = self
                .file_scan_schedule
                .lock()
                .unwrap_or_else(|err| err.into_inner());
            if let Some((_, cancel)) = schedule.pending.take() {
                cancel.store(true, Ordering::Release);
            }
            if let Some(cancel) = schedule.cancel.take() {
                cancel.store(true, Ordering::Release);
            }
            schedule.in_flight = false;
            eprintln!("runecall: could not start file indexer: {err}");
        }
    }

    pub(super) fn schedule_hidden_trim(&self) {
        // Working-set trimming is Windows-only; Linux's trim_after_hide is a no-op.
        if !cfg!(windows) {
            return;
        }
        let seq = self.trim_seq.fetch_add(1, Ordering::AcqRel) + 1;
        let seqs = Arc::clone(&self.trim_seq);
        let hud_visible = Arc::clone(&self.hud_visible);
        let _ = std::thread::Builder::new()
            .name("runecall-trim".to_owned())
            .stack_size(64 * 1024)
            .spawn(move || {
                std::thread::sleep(Duration::from_millis(1200));
                if seqs.load(Ordering::Acquire) == seq && hud_visible.load(Ordering::Acquire) == 0 {
                    memory::trim_after_hide();
                }
            });
    }
}

impl RealHost {
    /// Remove stored shortcut ids for `target` without touching compositor-native bindings.
    pub(super) fn clear_stored_hotkeys(&self, target: &HotkeyTarget) {
        let old_id = match target {
            HotkeyTarget::Main => self
                .main_shortcut_id
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take(),
            HotkeyTarget::Clipboard => self
                .clipboard_shortcut_id
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take(),
            HotkeyTarget::Entry(id) => self
                .entry_shortcut_ids
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(id),
        };
        if let Some(old_id) = old_id {
            let _ = self.handle.unregister_shortcut(old_id);
        }
        #[cfg(target_os = "linux")]
        if let Some(old_id) = self.async_hotkeys.cancel(target.clone()) {
            let _ = self.handle.unregister_shortcut(old_id);
        }
    }
}
