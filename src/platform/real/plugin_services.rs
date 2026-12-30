use super::*;

pub(super) enum PluginWorkerMessage {
    #[allow(dead_code)]
    Request(PluginHostRequest),
    StopPluginSync {
        plugin_id: String,
        reply: mpsc::Sender<()>,
    },
    UninstallPlugin {
        plugin_id: String,
        reply: mpsc::Sender<Result<(), String>>,
    },
    Shutdown,
}

pub(super) fn marketplace_curl_program() -> PathBuf {
    #[cfg(windows)]
    {
        crate::platform::windows::shell::system_binary(r"System32\curl.exe")
    }
    #[cfg(not(windows))]
    {
        PathBuf::from("curl")
    }
}

pub(super) fn fetch_marketplace_bytes(
    url: &str,
    timeout_secs: u64,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    let parsed = crate::plugins::marketplace::validate_marketplace_url(url)?;
    let is_https = parsed.scheme() == "https";
    let mut command = Command::new(marketplace_curl_program());
    command
        .arg("--silent")
        .arg("--show-error")
        .arg("--fail")
        .arg("--globoff");
    if is_https {
        command
            .arg("--location")
            .arg("--max-redirs")
            .arg("5")
            .arg("--proto")
            .arg("=https")
            .arg("--proto-redir")
            .arg("=https");
    } else {
        // Loopback HTTP only: disallow redirects so a local server cannot bounce to a remote HTTP host.
        command.arg("--proto").arg("=http");
    }
    command
        .arg("--max-time")
        .arg(timeout_secs.to_string())
        .arg("--max-filesize")
        .arg(max_bytes.to_string())
        .arg("--")
        .arg(parsed.as_str())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command
        .spawn()
        .map_err(|err| format!("could not start curl for marketplace request: {err}"))?;
    let stderr_thread = child.stderr.take().map(|stderr| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let mut limited = stderr.take(64 * 1024);
            let _ = limited.read_to_end(&mut bytes);
            String::from_utf8_lossy(&bytes).into_owned()
        })
    });
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| "curl stdout was not piped".to_owned())?;
    let mut bytes = Vec::new();
    let read_result = stdout
        .by_ref()
        .take(max_bytes.saturating_add(1) as u64)
        .read_to_end(&mut bytes);
    if read_result.is_err() || bytes.len() > max_bytes {
        let _ = child.kill();
        let _ = child.wait();
        if let Some(thread) = stderr_thread {
            let _ = thread.join();
        }
        return Err(if read_result.is_err() {
            "could not read marketplace response".to_owned()
        } else {
            format!(
                "marketplace response exceeds the {} limit",
                if max_bytes >= 1024 * 1024 {
                    format!("{} MiB", max_bytes / (1024 * 1024))
                } else {
                    format!("{max_bytes} byte")
                }
            )
        });
    }
    drop(stdout);
    let status = child
        .wait()
        .map_err(|err| format!("could not wait for curl: {err}"))?;
    let stderr_text = stderr_thread
        .and_then(|thread| thread.join().ok())
        .unwrap_or_default();
    if !status.success() {
        let detail = stderr_text.trim();
        return Err(if detail.is_empty() {
            format!("marketplace request failed ({status})")
        } else {
            format!("marketplace request failed: {detail}")
        });
    }
    Ok(bytes)
}

pub(super) fn fetch_plugin_registry_blocking(url: &str) -> Result<String, String> {
    let bytes = fetch_marketplace_bytes(
        url,
        crate::plugins::marketplace::REGISTRY_TIMEOUT_SECS,
        crate::plugins::marketplace::MAX_REGISTRY_BYTES,
    )?;
    if crate::plugins::marketplace::requires_registry_signature(url) {
        let sig_url = crate::plugins::marketplace::registry_signature_url(url)?;
        let sig_bytes = fetch_marketplace_bytes(
            &sig_url,
            crate::plugins::marketplace::REGISTRY_TIMEOUT_SECS,
            crate::plugins::marketplace::MAX_SIGNATURE_BYTES,
        )
        .map_err(|err| format!("could not fetch plugin registry signature: {err}"))?;
        let sig_text = std::str::from_utf8(&sig_bytes)
            .map_err(|_| "plugin registry signature is not valid UTF-8".to_owned())?;
        crate::plugins::marketplace::verify_registry_signature(&bytes, sig_text)?;
    }
    String::from_utf8(bytes).map_err(|_| "plugin registry is not valid UTF-8".to_owned())
}

pub(super) fn download_plugin_archive_blocking(url: &str) -> Result<Vec<u8>, String> {
    fetch_marketplace_bytes(
        url,
        crate::plugins::marketplace::ARCHIVE_TIMEOUT_SECS,
        crate::plugins::marketplace::MAX_ARCHIVE_BYTES,
    )
}

pub(super) fn stop_plugin_worker_sync(
    sender: &mpsc::Sender<PluginWorkerMessage>,
    plugin_id: &str,
) -> Result<(), String> {
    let (reply, response) = mpsc::channel();
    sender
        .send(PluginWorkerMessage::StopPluginSync {
            plugin_id: plugin_id.to_owned(),
            reply,
        })
        .map_err(|_| "Plugin host is not available".to_owned())?;
    response
        .recv_timeout(Duration::from_secs(10))
        .map_err(|_| "Timed out while stopping the plugin".to_owned())
}

pub(super) struct RealPluginServices {
    pub(super) handle: AppHandle<AppState>,
    pub(super) store: PluginStore,
    pub(super) fetcher: Arc<dyn HttpFetcher>,
    pub(super) context: Mutex<Option<(String, Option<u64>, u64)>>,
}

pub(super) struct OAuthFlightGuard {
    pub(super) handle: AppHandle<AppState>,
}

impl OAuthFlightGuard {
    pub(super) fn new(handle: AppHandle<AppState>) -> Self {
        handle.update(|state, tx| state.set_plugin_oauth_in_flight(true, tx));
        Self { handle }
    }
}

impl Drop for OAuthFlightGuard {
    fn drop(&mut self) {
        self.handle
            .update(|state, tx| state.set_plugin_oauth_in_flight(false, tx));
    }
}

impl RealPluginServices {
    pub(super) fn post_event(&self, event: PluginHostEvent) {
        let handle = self.handle.clone();
        handle.update(move |state, tx| {
            state.finish_plugin_event(event, tx);
        });
    }

    pub(super) fn set_context(
        &self,
        command_id: Option<String>,
        session_id: Option<u64>,
        generation: u64,
    ) {
        *self.context.lock().unwrap_or_else(|err| err.into_inner()) =
            command_id.map(|command_id| (command_id, session_id, generation));
    }

    fn on_ui_result<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut AppState) -> T + Send + 'static,
    ) -> Result<T, String> {
        let (sender, receiver) = mpsc::channel();
        self.handle.update(move |state, _tx| {
            let _ = sender.send(work(state));
        });
        receiver
            .recv_timeout(Duration::from_secs(3))
            .map_err(|_| "UI host operation timed out".to_owned())
    }
}

impl PluginHostServices for RealPluginServices {
    fn http_fetch(&self, params: &HttpFetchParams) -> Result<HttpFetchResult, String> {
        self.fetcher.fetch(params)
    }

    fn oauth_authorize(
        &self,
        plugin_id: &str,
        params: &OAuthAuthorizeParams,
    ) -> Result<OAuthTokenResult, String> {
        let _flight = OAuthFlightGuard::new(self.handle.clone());
        let input = PkceAuthorizeInput {
            store: &self.store,
            plugin_id,
            provider: &params.provider,
            auth_url: &params.auth_url,
            token_url: &params.token_url,
            client_id: &params.client_id,
            scopes: &params.scopes,
            extra_params: &params.extra_params,
            redirect_ports: &params.redirect_ports,
            callback_path: params.callback_path.as_deref(),
            now_unix: self.now_unix() as i64,
        };
        authorize_pkce(
            &input,
            self.fetcher.as_ref(),
            &|url| crate::platform::open_plugin_uri(url),
            DEFAULT_TIMEOUT,
        )
    }

    fn oauth_token(
        &self,
        plugin_id: &str,
        params: &OAuthTokenParams,
    ) -> Result<Option<OAuthTokenResult>, String> {
        get_or_refresh_token(
            &OAuthTokenLookup {
                store: &self.store,
                plugin_id,
                provider: &params.provider,
                force_refresh: params.force_refresh,
                now_unix: self.now_unix() as i64,
            },
            self.fetcher.as_ref(),
        )
    }

    fn oauth_delete(&self, plugin_id: &str, provider: &str) -> Result<(), String> {
        self.store.oauth_delete_token(plugin_id, provider)
    }

    fn open_uri(&self, uri: &str) -> Result<(), String> {
        crate::platform::open_plugin_uri(uri)
    }

    fn clipboard_copy(&self, text: &str, conceal: bool) -> Result<(), String> {
        let text = text.to_owned();
        self.on_ui_result(move |state| {
            if conceal {
                state.host.copy_text_concealed(&text)
            } else {
                state.host.copy_text(&text)
            }
        })?
    }

    fn clipboard_paste(&self, text: &str) -> Result<(), String> {
        let text = text.to_owned();
        self.handle.update(move |state, tx| {
            state.paste_external_text(&text, tx);
        });
        Ok(())
    }

    fn clipboard_read(&self) -> Result<Option<String>, String> {
        crate::platform::read_clipboard_text()
    }

    fn hud_show(&self, title: &str, body: &str) -> Result<(), String> {
        let title = title.to_owned();
        let body = body.to_owned();
        self.handle.update(move |state, _tx| {
            state.host.show_hud(&title, &body);
        });
        Ok(())
    }

    fn registry_read(&self, key: &str, value_name: &str) -> Result<Option<String>, String> {
        crate::platform::read_registry_value(key, value_name)
    }

    fn on_ui_render(&self, plugin_id: &str, frame: RenderFrame) {
        let context = self
            .context
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .clone();
        let (command_id, session_id, generation) = context.unwrap_or_default();
        self.post_event(PluginHostEvent::Frame {
            plugin_id: plugin_id.to_owned(),
            command_id,
            session_id,
            generation,
            frame: Box::new(frame),
        });
    }

    fn on_index_replaced(
        &self,
        plugin_id: &str,
        entries: Vec<runecall_plugin_proto::rpc::IndexEntry>,
    ) {
        self.post_event(PluginHostEvent::IndexReplaced {
            plugin_id: plugin_id.to_owned(),
            entries,
        });
    }

    fn on_capabilities(&self, plugin_id: &str, capabilities: &[String]) {
        self.post_event(PluginHostEvent::Capabilities {
            plugin_id: plugin_id.to_owned(),
            capabilities: capabilities.to_vec(),
        });
    }

    fn fs_vars(&self) -> HashMap<String, PathBuf> {
        crate::plugins::default_fs_vars(None)
    }

    fn now_unix(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0)
    }
}

pub(super) fn post_plugin_frame_result(
    services: &RealPluginServices,
    plugin_id: String,
    command_id: String,
    session_id: u64,
    generation: u64,
    result: Result<Option<RenderFrame>, String>,
) {
    match result {
        Ok(Some(frame)) => {
            services.post_event(PluginHostEvent::Frame {
                plugin_id,
                command_id,
                session_id: Some(session_id),
                generation,
                frame: Box::new(frame),
            });
        }
        Ok(None) => {}
        Err(message) => {
            eprintln!("runecall: plugin '{plugin_id}' request failed: {message}");
            services.post_event(PluginHostEvent::Error {
                plugin_id,
                session_id: Some(session_id),
                generation,
                message,
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run_plugin_frame_request<T>(
    manager: &mut PluginManager,
    services: &RealPluginServices,
    plugin_id: String,
    command_id: String,
    session_id: u64,
    generation: u64,
    call: impl FnOnce(&mut PluginSession, &dyn PluginHostServices) -> Result<T, RpcError>,
    to_frame: impl FnOnce(T) -> Option<RenderFrame>,
) {
    services.set_context(Some(command_id.clone()), Some(session_id), generation);
    let result = manager
        .call_session(&plugin_id, services, call)
        .map(to_frame);
    services.set_context(None, None, generation);
    post_plugin_frame_result(
        services, plugin_id, command_id, session_id, generation, result,
    );
}

pub(super) fn dispatch_plugin_request(
    manager: &mut PluginManager,
    request: PluginHostRequest,
    services: &RealPluginServices,
) {
    match request {
        PluginHostRequest::CommandOpen {
            plugin_id,
            session_id,
            generation,
            params,
        } => {
            let command_id = params.command_id.clone();
            run_plugin_frame_request(
                manager,
                services,
                plugin_id,
                command_id,
                session_id,
                generation,
                |session, services| session.open_command(params, services),
                Some,
            );
        }
        PluginHostRequest::CommandNoView { plugin_id, params } => {
            let command_id = params.command_id.clone();
            let result = manager.call_session(&plugin_id, services, |session, services| {
                session.run_no_view(params, services)
            });
            match result {
                Ok(outcome) => services.post_event(PluginHostEvent::NoViewOutcome {
                    plugin_id,
                    command_id,
                    outcome,
                }),
                Err(message) => {
                    eprintln!("runecall: plugin '{plugin_id}' request failed: {message}");
                    services.post_event(PluginHostEvent::Error {
                        plugin_id,
                        session_id: None,
                        generation: 0,
                        message,
                    });
                }
            }
        }
        PluginHostRequest::CommandIndexSync { plugin_id, params } => {
            let result = manager.call_session(&plugin_id, services, |session, services| {
                session.sync_index(params, services)
            });
            if let Err(message) = result {
                eprintln!("runecall: plugin '{plugin_id}' request failed: {message}");
                services.post_event(PluginHostEvent::Error {
                    plugin_id,
                    session_id: None,
                    generation: 0,
                    message,
                });
            }
        }
        PluginHostRequest::EventSearchChanged {
            plugin_id,
            session_id,
            generation,
            params,
            ..
        } => {
            let command_id = params.command_id.clone();
            run_plugin_frame_request(
                manager,
                services,
                plugin_id,
                command_id,
                session_id,
                generation,
                |session, services| session.search_changed(params, services),
                Some,
            );
        }
        PluginHostRequest::EventLoadMore {
            plugin_id,
            session_id,
            generation,
            params,
        } => {
            let command_id = params.command_id.clone();
            run_plugin_frame_request(
                manager,
                services,
                plugin_id,
                command_id,
                session_id,
                generation,
                |session, services| session.load_more(params, services),
                Some,
            );
        }
        PluginHostRequest::EventSelectionChanged {
            plugin_id,
            session_id,
            generation,
            params,
        } => {
            let command_id = params.command_id.clone();
            run_plugin_frame_request(
                manager,
                services,
                plugin_id,
                command_id,
                session_id,
                generation,
                |session, services| session.selection_changed(params, services),
                |frame| frame,
            );
        }
        PluginHostRequest::EventActionInvoked {
            plugin_id,
            session_id,
            generation,
            params,
        } => {
            let command_id = params.command_id.clone();
            run_plugin_frame_request(
                manager,
                services,
                plugin_id,
                command_id,
                session_id,
                generation,
                |session, services| session.action_invoked(params, services),
                Some,
            );
        }
        PluginHostRequest::EventFormSubmitted {
            plugin_id,
            session_id,
            generation,
            params,
        } => {
            let command_id = params.command_id.clone();
            run_plugin_frame_request(
                manager,
                services,
                plugin_id,
                command_id,
                session_id,
                generation,
                |session, services| session.form_submitted(params, services),
                Some,
            );
        }
        PluginHostRequest::EventNavPopped {
            plugin_id,
            session_id,
            generation,
            params,
        } => {
            let command_id = params.command_id.clone();
            run_plugin_frame_request(
                manager,
                services,
                plugin_id,
                command_id,
                session_id,
                generation,
                |session, services| session.nav_popped(params, services),
                |frame| frame,
            );
        }
        PluginHostRequest::Reload
        | PluginHostRequest::RestartPlugin { .. }
        | PluginHostRequest::StopPlugin { .. }
        | PluginHostRequest::ReapIdle
        | PluginHostRequest::ShutdownAll => {}
    }
}

#[derive(Default)]
pub(super) struct ArtworkQueue {
    high: VecDeque<PluginArtworkRequest>,
    normal: VecDeque<PluginArtworkRequest>,
    closed: bool,
    live_dispatchers: usize,
    workers_started: bool,
}

pub(super) struct PluginArtworkDispatcher {
    shared: Arc<(Mutex<ArtworkQueue>, Condvar)>,
    latest_generation: Arc<AtomicU64>,
    handle: AppHandle<AppState>,
}

impl Clone for PluginArtworkDispatcher {
    fn clone(&self) -> Self {
        let (lock, _) = &*self.shared;
        let mut queue = lock.lock().unwrap_or_else(|err| err.into_inner());
        queue.live_dispatchers = queue.live_dispatchers.saturating_add(1);
        drop(queue);
        Self {
            shared: Arc::clone(&self.shared),
            latest_generation: Arc::clone(&self.latest_generation),
            handle: self.handle.clone(),
        }
    }
}

impl PluginArtworkDispatcher {
    pub(super) fn spawn(handle: AppHandle<AppState>) -> Self {
        Self {
            shared: Arc::new((
                Mutex::new(ArtworkQueue {
                    live_dispatchers: 1,
                    ..ArtworkQueue::default()
                }),
                Condvar::new(),
            )),
            latest_generation: Arc::new(AtomicU64::new(0)),
            handle,
        }
    }

    fn spawn_workers(&self) {
        const ARTWORK_WORKERS: usize = 4;
        let mut started = 0usize;
        for index in 0..ARTWORK_WORKERS {
            let worker_shared = Arc::clone(&self.shared);
            let worker_gen = Arc::clone(&self.latest_generation);
            let worker_handle = self.handle.clone();
            let spawned = std::thread::Builder::new()
                .name(format!("runecall-plugin-art-{index}"))
                .spawn(move || {
                    loop {
                        let request = {
                            let (lock, condvar) = &*worker_shared;
                            let Ok(mut queue) = lock.lock() else {
                                break;
                            };
                            while queue.high.is_empty() && queue.normal.is_empty() && !queue.closed
                            {
                                let Ok(next) = condvar.wait(queue) else {
                                    return;
                                };
                                queue = next;
                            }
                            if let Some(req) = queue.high.pop_front() {
                                req
                            } else if let Some(req) = queue.normal.pop_front() {
                                req
                            } else if queue.closed {
                                break;
                            } else {
                                continue;
                            }
                        };
                        if artwork_generation_is_stale(
                            request.lifecycle,
                            request.generation,
                            worker_gen.load(Ordering::Acquire),
                        ) {
                            continue;
                        }
                        let pixels = load_artwork(&request);
                        if artwork_generation_is_stale(
                            request.lifecycle,
                            request.generation,
                            worker_gen.load(Ordering::Acquire),
                        ) {
                            continue;
                        }
                        let result = PluginArtworkResult {
                            generation: request.generation,
                            lifecycle: request.lifecycle,
                            key: request.key.clone(),
                            pixels,
                        };
                        worker_handle
                            .update(move |state, tx| state.finish_plugin_artwork(result, tx));
                    }
                });
            match spawned {
                Ok(_) => started += 1,
                Err(err) => {
                    eprintln!("runecall: could not start plugin artwork worker {index}: {err}");
                }
            }
        }
        if started == 0 {
            // Reset so a later enqueue() retries instead of wedging the queue permanently.
            let (lock, _) = &*self.shared;
            if let Ok(mut queue) = lock.lock() {
                queue.workers_started = false;
            }
        }
    }

    pub(super) fn cancel_before(&self, generation: u64) {
        self.latest_generation.store(generation, Ordering::Release);
        let (lock, _) = &*self.shared;
        if let Ok(mut queue) = lock.lock() {
            queue.high.retain(|req| {
                !artwork_generation_is_stale(req.lifecycle, req.generation, generation)
            });
            queue.normal.retain(|req| {
                !artwork_generation_is_stale(req.lifecycle, req.generation, generation)
            });
        }
    }

    pub(super) fn enqueue(&self, request: PluginArtworkRequest) {
        if artwork_generation_is_stale(
            request.lifecycle,
            request.generation,
            self.latest_generation.load(Ordering::Acquire),
        ) {
            return;
        }
        let should_spawn = {
            let (lock, condvar) = &*self.shared;
            let Ok(mut queue) = lock.lock() else {
                return;
            };
            if queue.closed {
                return;
            }
            if request.priority {
                queue.high.push_front(request);
            } else {
                queue.normal.push_back(request);
            }
            let spawn = !queue.workers_started;
            if spawn {
                queue.workers_started = true;
            }
            condvar.notify_one();
            spawn
        };
        if should_spawn {
            self.spawn_workers();
        }
    }
}

impl Drop for PluginArtworkDispatcher {
    fn drop(&mut self) {
        let (lock, condvar) = &*self.shared;
        let mut queue = lock.lock().unwrap_or_else(|err| err.into_inner());
        queue.live_dispatchers = queue.live_dispatchers.saturating_sub(1);
        if queue.live_dispatchers == 0 {
            queue.closed = true;
            condvar.notify_all();
        }
    }
}
