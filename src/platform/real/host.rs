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
        plugin_keep_loaded: BTreeMap<String, bool>,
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
            context: Arc::new(Mutex::new(None)),
        };
        let artwork_dispatcher = PluginArtworkDispatcher::spawn(handle.clone());
        let shared_dev_paths = Arc::new(std::sync::RwLock::new(plugin_dev_paths.clone()));
        let worker_paths = plugin_paths.clone();
        let worker_dev_paths = Arc::clone(&shared_dev_paths);
        let worker_platform = plugin_platform.clone();
        let plugin_worker = std::thread::Builder::new()
            .name("runecall-plugins".to_owned())
            .spawn(move || {
                for issue in &initial_issues {
                    eprintln!(
                        "runecall: plugin issue at {}: {}",
                        issue.path.display(),
                        issue.message
                    );
                }
                let discovered_map: HashMap<String, DiscoveredPlugin> = initial_plugins
                    .into_iter()
                    .map(|plugin| (plugin.manifest.id.clone(), plugin))
                    .collect();
                #[derive(Default)]
                struct DiscoveryState {
                    map: HashMap<String, DiscoveredPlugin>,
                    uninstalling: std::collections::HashSet<String>,
                }
                let shared_discovered = Arc::new(Mutex::new(DiscoveryState {
                    map: discovered_map,
                    uninstalling: std::collections::HashSet::new(),
                }));
                let scan_lock = Arc::new(Mutex::new(()));
                let mut workers: HashMap<String, PluginSlot> = HashMap::new();
                let mut stopping: HashMap<String, Vec<PluginSlot>> = HashMap::new();
                let keep_loaded_overrides: Arc<Mutex<BTreeMap<String, bool>>> =
                    Arc::new(Mutex::new(plugin_keep_loaded));
                let mut unknown_search: HashMap<(String, u64), (Instant, PluginHostRequest)> =
                    HashMap::new();
                let mut unknown_selection: HashMap<(String, u64), PluginHostRequest> =
                    HashMap::new();
                const UNKNOWN_SEARCH_DEBOUNCE: Duration = Duration::from_millis(160);

                let flush_due_unknown = |services: &RealPluginServices,
                                         pending_search: &mut HashMap<
                    (String, u64),
                    (Instant, PluginHostRequest),
                >| {
                    let now = Instant::now();
                    let due_keys: Vec<(String, u64)> = pending_search
                        .iter()
                        .filter(|(_, (at, _))| *at <= now)
                        .map(|(k, _)| k.clone())
                        .collect();
                    for key in due_keys {
                        if let Some((_, req)) = pending_search.remove(&key) {
                            emit_unknown_plugin_error(services, req);
                        }
                    }
                };

                let rediscover = |paths: &PluginPaths,
                                  dev_paths: &std::sync::RwLock<Vec<String>>,
                                  platform: &str,
                                  scan_lock: &Mutex<()>,
                                  target: &Mutex<DiscoveryState>| {
                    let _scan_guard = scan_lock.lock().unwrap_or_else(|err| err.into_inner());
                    let dev: Vec<PathBuf> = dev_paths
                        .read()
                        .unwrap_or_else(|err| err.into_inner())
                        .iter()
                        .map(PathBuf::from)
                        .collect();
                    let (plugins, issues) = crate::plugins::discovery::discover_plugins(
                        &paths.plugins_dir,
                        &dev,
                        platform,
                    );
                    for issue in &issues {
                        eprintln!(
                            "runecall: plugin issue at {}: {}",
                            issue.path.display(),
                            issue.message
                        );
                    }
                    let mut state = target.lock().unwrap_or_else(|err| err.into_inner());
                    state.map = plugins
                        .into_iter()
                        .filter(|plugin| !state.uninstalling.contains(&plugin.manifest.id))
                        .map(|plugin| (plugin.manifest.id.clone(), plugin))
                        .collect();
                };

                loop {
                    flush_due_unknown(&worker_services, &mut unknown_search);
                    let next_unknown_deadline = unknown_search.values().map(|(at, _)| *at).min();
                    let message = if !unknown_selection.is_empty() {
                        match plugin_rx.try_recv() {
                            Ok(message) => message,
                            Err(mpsc::TryRecvError::Empty) => {
                                let drained: Vec<PluginHostRequest> =
                                    unknown_selection.drain().map(|(_, req)| req).collect();
                                for req in drained {
                                    emit_unknown_plugin_error(&worker_services, req);
                                }
                                continue;
                            }
                            Err(mpsc::TryRecvError::Disconnected) => break,
                        }
                    } else {
                        match next_unknown_deadline {
                            None => match plugin_rx.recv() {
                                Ok(message) => message,
                                Err(_) => break,
                            },
                            Some(deadline) => {
                                let wait = deadline.saturating_duration_since(Instant::now());
                                match plugin_rx.recv_timeout(wait) {
                                    Ok(message) => message,
                                    Err(mpsc::RecvTimeoutError::Timeout) => {
                                        flush_due_unknown(&worker_services, &mut unknown_search);
                                        continue;
                                    }
                                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                                }
                            }
                        }
                    };
                    flush_due_unknown(&worker_services, &mut unknown_search);

                    workers.retain(|_, slot| !slot.is_exited());
                    stopping.retain(|_, slots| {
                        slots.retain(|slot| !slot.is_exited());
                        !slots.is_empty()
                    });
                    match message {
                        PluginWorkerMessage::Shutdown => {
                            let mut drained: Vec<PluginSlot> =
                                workers.drain().map(|(_, slot)| slot).collect();
                            for (_, slots) in stopping.drain() {
                                drained.extend(slots);
                            }
                            for slot in &drained {
                                let _ = slot.mark_stopping(PluginSlotMessage::Shutdown);
                            }
                            for slot in drained {
                                slot.join();
                            }
                            break;
                        }
                        PluginWorkerMessage::Request(PluginHostRequest::Reload) => {
                            rediscover(
                                &worker_paths,
                                &worker_dev_paths,
                                &worker_platform,
                                &scan_lock,
                                &shared_discovered,
                            );
                            let mut retired = Vec::new();
                            for (plugin_id, slot) in &workers {
                                let plugin = shared_discovered
                                    .lock()
                                    .unwrap_or_else(|err| err.into_inner())
                                    .map
                                    .get(plugin_id)
                                    .cloned()
                                    .map(Box::new);
                                match plugin {
                                    Some(plugin) => {
                                        let keep_loaded = {
                                            let overrides = keep_loaded_overrides
                                                .lock()
                                                .unwrap_or_else(|err| err.into_inner());
                                            crate::plugins::effective_plugin_keep_loaded(
                                                plugin_id,
                                                plugin.manifest.keep_loaded,
                                                &overrides,
                                            )
                                        };
                                        if slot
                                            .try_push(PluginSlotMessage::Reload {
                                                plugin,
                                                keep_loaded,
                                            })
                                            .is_err()
                                        {
                                            retired.push((plugin_id.clone(), false));
                                        }
                                    }
                                    None => {
                                        let _ = slot.mark_stopping(PluginSlotMessage::Shutdown);
                                        retired.push((plugin_id.clone(), true));
                                    }
                                }
                            }
                            for (plugin_id, _) in retired {
                                if let Some(slot) = workers.remove(&plugin_id)
                                    && !slot.is_exited()
                                {
                                    stopping.entry(plugin_id).or_default().push(slot);
                                }
                            }
                        }
                        PluginWorkerMessage::StopPluginSync { plugin_id, reply } => {
                            let mut waiting_slots = Vec::new();
                            if let Some(slot) = workers.remove(&plugin_id) {
                                waiting_slots.push(slot);
                            }
                            if let Some(existing) = stopping.remove(&plugin_id) {
                                waiting_slots.extend(existing);
                            }
                            let mut pending_rxs = Vec::new();
                            let mut still_stopping = Vec::new();
                            for slot in waiting_slots {
                                let (tx, rx) = mpsc::channel();
                                if slot
                                    .mark_stopping(PluginSlotMessage::StopAndReply { reply: tx })
                                    .is_ok()
                                {
                                    pending_rxs.push(rx);
                                    still_stopping.push(slot);
                                }
                            }
                            if !still_stopping.is_empty() {
                                stopping.insert(plugin_id, still_stopping);
                            }
                            if pending_rxs.is_empty() {
                                let _ = reply.send(Ok(()));
                            } else {
                                let err_reply = reply.clone();
                                let spawned = std::thread::Builder::new()
                                    .name("runecall-plugin-stop-wait".to_owned())
                                    .spawn(move || {
                                        let deadline = Instant::now() + Duration::from_secs(10);
                                        for rx in pending_rxs {
                                            let wait =
                                                deadline.saturating_duration_since(Instant::now());
                                            match rx.recv_timeout(wait) {
                                                Ok(()) => {}
                                                Err(mpsc::RecvTimeoutError::Timeout) => {
                                                    let _ = reply.send(Err(
                                                        "Timed out while stopping the plugin"
                                                            .to_owned(),
                                                    ));
                                                    return;
                                                }
                                                Err(mpsc::RecvTimeoutError::Disconnected) => {
                                                    let _ = reply.send(Err(
                                                        "Plugin worker stopped unexpectedly"
                                                            .to_owned(),
                                                    ));
                                                    return;
                                                }
                                            }
                                        }
                                        let _ = reply.send(Ok(()));
                                    });
                                if let Err(err) = spawned {
                                    let _ = err_reply.send(Err(format!(
                                        "could not start plugin stop waiter: {err}"
                                    )));
                                }
                            }
                        }
                        PluginWorkerMessage::UninstallPlugin { plugin_id, reply } => {
                            if !crate::plugins::valid_plugin_id(&plugin_id) {
                                let _ = reply.send(Err("invalid plugin id".to_owned()));
                                continue;
                            }
                            let previous_entry = {
                                let mut state = shared_discovered
                                    .lock()
                                    .unwrap_or_else(|err| err.into_inner());
                                state.uninstalling.insert(plugin_id.clone());
                                state.map.remove(&plugin_id)
                            };
                            let mut waiting_slots = Vec::new();
                            if let Some(slot) = workers.remove(&plugin_id) {
                                waiting_slots.push(slot);
                            }
                            if let Some(existing) = stopping.remove(&plugin_id) {
                                waiting_slots.extend(existing);
                            }
                            let mut stop_rxs = Vec::new();
                            let mut still_stopping = Vec::new();
                            for slot in waiting_slots {
                                let (stop_tx, stop_rx) = mpsc::channel();
                                if slot
                                    .mark_stopping(PluginSlotMessage::StopAndReply {
                                        reply: stop_tx,
                                    })
                                    .is_ok()
                                {
                                    stop_rxs.push(stop_rx);
                                    still_stopping.push(slot);
                                }
                            }
                            if !still_stopping.is_empty() {
                                stopping.insert(plugin_id.clone(), still_stopping);
                            }
                            let helper_paths = worker_paths.clone();
                            let helper_dev_paths = Arc::clone(&worker_dev_paths);
                            let helper_platform = worker_platform.clone();
                            let helper_discovered = Arc::clone(&shared_discovered);
                            let helper_scan_lock = Arc::clone(&scan_lock);
                            let helper_keep_loaded = Arc::clone(&keep_loaded_overrides);
                            let err_reply = reply.clone();
                            let err_discovered = Arc::clone(&shared_discovered);
                            let err_plugin_id = plugin_id.clone();
                            let err_previous = previous_entry.clone();
                            let spawned = std::thread::Builder::new()
                                .name("runecall-plugin-uninstall".to_owned())
                                .spawn(move || {
                                    struct UninstallGuard {
                                        plugin_id: String,
                                        state: Arc<Mutex<DiscoveryState>>,
                                        previous_entry: Option<DiscoveredPlugin>,
                                        completed: bool,
                                    }
                                    impl Drop for UninstallGuard {
                                        fn drop(&mut self) {
                                            let mut state = self
                                                .state
                                                .lock()
                                                .unwrap_or_else(|err| err.into_inner());
                                            state.uninstalling.remove(&self.plugin_id);
                                            if !self.completed
                                                && let Some(entry) = self.previous_entry.take()
                                            {
                                                state
                                                    .map
                                                    .entry(self.plugin_id.clone())
                                                    .or_insert(entry);
                                            }
                                        }
                                    }
                                    let mut guard = UninstallGuard {
                                        plugin_id: plugin_id.clone(),
                                        state: Arc::clone(&helper_discovered),
                                        previous_entry,
                                        completed: false,
                                    };
                                    let deadline = Instant::now() + Duration::from_secs(8);
                                    for rx in stop_rxs {
                                        let wait =
                                            deadline.saturating_duration_since(Instant::now());
                                        match rx.recv_timeout(wait) {
                                            Ok(()) => {}
                                            Err(mpsc::RecvTimeoutError::Timeout) => {
                                                let _ = reply.send(Err(
                                                    "Timed out while stopping the plugin"
                                                        .to_owned(),
                                                ));
                                                return;
                                            }
                                            Err(mpsc::RecvTimeoutError::Disconnected) => {
                                                let _ = reply.send(Err(
                                                    "Plugin worker stopped unexpectedly".to_owned(),
                                                ));
                                                return;
                                            }
                                        }
                                    }
                                    let plugin_dir = helper_paths.plugins_dir.join(&plugin_id);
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
                                    let result = remove_result.and_then(|()| {
                                        PluginStore::new(helper_paths.clone())
                                            .clear_plugin_data(&plugin_id)
                                    });
                                    if result.is_ok() {
                                        guard.completed = true;
                                        helper_keep_loaded
                                            .lock()
                                            .unwrap_or_else(|err| err.into_inner())
                                            .remove(&plugin_id);
                                        rediscover(
                                            &helper_paths,
                                            &helper_dev_paths,
                                            &helper_platform,
                                            &helper_scan_lock,
                                            &helper_discovered,
                                        );
                                    }
                                    let _ = reply.send(result);
                                });
                            if let Err(err) = spawned {
                                let mut state =
                                    err_discovered.lock().unwrap_or_else(|err| err.into_inner());
                                state.uninstalling.remove(&err_plugin_id);
                                if let Some(entry) = err_previous {
                                    state.map.entry(err_plugin_id).or_insert(entry);
                                }
                                let _ = err_reply.send(Err(format!(
                                    "could not start plugin uninstall worker: {err}"
                                )));
                            }
                        }
                        PluginWorkerMessage::Request(
                            req @ (PluginHostRequest::RestartPlugin { .. }
                            | PluginHostRequest::StopPlugin { .. }),
                        ) => {
                            let Some(plugin_id) = request_plugin_id(&req).map(str::to_owned) else {
                                continue;
                            };
                            if let Some(slot) = workers.get(&plugin_id)
                                && slot
                                    .try_push(PluginSlotMessage::Request(Box::new(req)))
                                    .is_err()
                                && let Some(slot) = workers.remove(&plugin_id)
                                && !slot.is_exited()
                            {
                                stopping.entry(plugin_id).or_default().push(slot);
                            }
                        }
                        PluginWorkerMessage::Request(PluginHostRequest::SetPluginKeepLoaded {
                            plugin_id,
                            keep_loaded,
                        }) => {
                            keep_loaded_overrides
                                .lock()
                                .unwrap_or_else(|err| err.into_inner())
                                .insert(plugin_id.clone(), keep_loaded);
                            if let Some(slot) = workers.get(&plugin_id)
                                && slot
                                    .try_push(PluginSlotMessage::SetKeepLoaded(keep_loaded))
                                    .is_err()
                                && let Some(slot) = workers.remove(&plugin_id)
                                && !slot.is_exited()
                            {
                                stopping.entry(plugin_id).or_default().push(slot);
                            }
                        }
                        PluginWorkerMessage::Request(PluginHostRequest::ReapIdle) => {
                            for slot in workers.values() {
                                let _ = slot.try_push(PluginSlotMessage::ReapIdle);
                            }
                        }
                        PluginWorkerMessage::Request(PluginHostRequest::ShutdownAll) => {
                            let mut retired = Vec::new();
                            for (plugin_id, slot) in &workers {
                                if slot.try_push(PluginSlotMessage::ShutdownSession).is_err() {
                                    retired.push(plugin_id.clone());
                                }
                            }
                            for plugin_id in retired {
                                if let Some(slot) = workers.remove(&plugin_id)
                                    && !slot.is_exited()
                                {
                                    stopping.entry(plugin_id).or_default().push(slot);
                                }
                            }
                        }
                        PluginWorkerMessage::Request(request) => {
                            let Some(plugin_id) = request_plugin_id(&request).map(str::to_owned)
                            else {
                                continue;
                            };
                            let mut pending = Some(request);
                            if let Some(slot) = workers.get(&plugin_id) {
                                match slot.try_push(PluginSlotMessage::Request(Box::new(
                                    pending.take().expect("pending request"),
                                ))) {
                                    Ok(()) => {}
                                    Err(PluginSlotMessage::Request(req)) => {
                                        pending = Some(*req);
                                        if let Some(slot) = workers.remove(&plugin_id)
                                            && !slot.is_exited()
                                        {
                                            stopping
                                                .entry(plugin_id.clone())
                                                .or_default()
                                                .push(slot);
                                        }
                                    }
                                    Err(_) => {}
                                }
                            }
                            if let Some(req) = pending {
                                let is_stopping = stopping.contains_key(&plugin_id);
                                let (is_uninstalling, plugin) = {
                                    let state = shared_discovered
                                        .lock()
                                        .unwrap_or_else(|err| err.into_inner());
                                    (
                                        state.uninstalling.contains(&plugin_id),
                                        state.map.get(&plugin_id).cloned(),
                                    )
                                };
                                if is_uninstalling {
                                    emit_plugin_request_error(
                                        &worker_services,
                                        &req,
                                        format!("plugin '{plugin_id}' is being uninstalled"),
                                    );
                                    continue;
                                }
                                if is_stopping {
                                    emit_plugin_request_error(
                                        &worker_services,
                                        &req,
                                        format!("plugin '{plugin_id}' is stopping; try again"),
                                    );
                                    continue;
                                }
                                let Some(plugin) = plugin else {
                                    match &req {
                                        PluginHostRequest::EventSearchChanged {
                                            session_id,
                                            debounce: true,
                                            ..
                                        } => {
                                            unknown_search.insert(
                                                (plugin_id, *session_id),
                                                (Instant::now() + UNKNOWN_SEARCH_DEBOUNCE, req),
                                            );
                                        }
                                        PluginHostRequest::EventSearchChanged {
                                            session_id,
                                            debounce: false,
                                            ..
                                        } => {
                                            unknown_search.remove(&(plugin_id, *session_id));
                                            emit_unknown_plugin_error(&worker_services, req);
                                        }
                                        PluginHostRequest::EventSelectionChanged {
                                            session_id,
                                            ..
                                        } => {
                                            unknown_selection.insert((plugin_id, *session_id), req);
                                        }
                                        _ => emit_unknown_plugin_error(&worker_services, req),
                                    }
                                    continue;
                                };
                                let keep_loaded = {
                                    let overrides = keep_loaded_overrides
                                        .lock()
                                        .unwrap_or_else(|err| err.into_inner());
                                    crate::plugins::effective_plugin_keep_loaded(
                                        &plugin_id,
                                        plugin.manifest.keep_loaded,
                                        &overrides,
                                    )
                                };
                                match PluginSlot::spawn(
                                    plugin,
                                    worker_paths.clone(),
                                    worker_services.fresh_for_slot(),
                                    keep_loaded,
                                ) {
                                    Ok(slot) => {
                                        let _ = slot
                                            .try_push(PluginSlotMessage::Request(Box::new(req)));
                                        workers.insert(plugin_id, slot);
                                    }
                                    Err(message) => {
                                        emit_plugin_request_error(&worker_services, &req, message);
                                    }
                                }
                            }
                        }
                    }
                }
                let mut drained: Vec<PluginSlot> = workers.drain().map(|(_, slot)| slot).collect();
                for (_, slots) in stopping.drain() {
                    drained.extend(slots);
                }
                for slot in &drained {
                    let _ = slot.mark_stopping(PluginSlotMessage::Shutdown);
                }
                for slot in drained {
                    slot.join();
                }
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
