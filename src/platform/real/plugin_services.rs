use super::*;

pub(super) enum PluginWorkerMessage {
    #[allow(dead_code)]
    Request(PluginHostRequest),
    StopPluginSync {
        plugin_id: String,
        reply: mpsc::Sender<Result<(), String>>,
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
        .map_err(|err| match err {
            mpsc::RecvTimeoutError::Timeout => "Timed out while stopping the plugin".to_owned(),
            mpsc::RecvTimeoutError::Disconnected => {
                "Plugin host disconnected while stopping the plugin".to_owned()
            }
        })?
}

pub(super) enum PluginSlotMessage {
    Request(Box<PluginHostRequest>),
    Reload {
        plugin: Box<DiscoveredPlugin>,
        keep_loaded: bool,
    },
    SetKeepLoaded(bool),
    ShutdownSession,
    ReapIdle,
    Shutdown,
    StopAndReply {
        reply: mpsc::Sender<()>,
    },
}

#[derive(Default)]
struct SlotQueue {
    items: VecDeque<PluginSlotMessage>,
    stopping: bool,
    exited: bool,
}

pub(super) struct PluginSlot {
    shared: Arc<(Mutex<SlotQueue>, Condvar)>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl PluginSlot {
    pub(super) fn spawn(
        plugin: DiscoveredPlugin,
        paths: PluginPaths,
        services: RealPluginServices,
        keep_loaded: bool,
    ) -> Result<Self, String> {
        let plugin_id = plugin.manifest.id.clone();
        let shared = Arc::new((Mutex::new(SlotQueue::default()), Condvar::new()));
        let worker_shared = Arc::clone(&shared);
        let thread_name = format!("runecall-plugin-{plugin_id}");
        let handle = std::thread::Builder::new()
            .name(thread_name)
            .spawn(move || run_plugin_slot(worker_shared, plugin, paths, services, keep_loaded))
            .map_err(|err| format!("could not start plugin worker for '{plugin_id}': {err}"))?;
        Ok(Self {
            shared,
            handle: Some(handle),
        })
    }

    pub(super) fn try_push(&self, msg: PluginSlotMessage) -> Result<(), PluginSlotMessage> {
        let (lock, condvar) = &*self.shared;
        let mut queue = lock.lock().unwrap_or_else(|err| err.into_inner());
        if queue.exited || queue.stopping {
            return Err(msg);
        }
        queue.items.push_back(msg);
        condvar.notify_one();
        Ok(())
    }

    pub(super) fn is_exited(&self) -> bool {
        let (lock, _) = &*self.shared;
        lock.lock().unwrap_or_else(|err| err.into_inner()).exited
    }

    pub(super) fn mark_stopping(&self, msg: PluginSlotMessage) -> Result<(), PluginSlotMessage> {
        let (lock, condvar) = &*self.shared;
        let mut queue = lock.lock().unwrap_or_else(|err| err.into_inner());
        if queue.exited {
            return Err(msg);
        }
        queue.stopping = true;
        queue.items.push_front(msg);
        condvar.notify_one();
        Ok(())
    }

    pub(super) fn join(mut self) {
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

pub(super) fn request_plugin_id(request: &PluginHostRequest) -> Option<&str> {
    match request {
        PluginHostRequest::RestartPlugin { plugin_id }
        | PluginHostRequest::StopPlugin { plugin_id }
        | PluginHostRequest::CommandOpen { plugin_id, .. }
        | PluginHostRequest::CommandNoView { plugin_id, .. }
        | PluginHostRequest::CommandIndexSync { plugin_id, .. }
        | PluginHostRequest::EventSearchChanged { plugin_id, .. }
        | PluginHostRequest::EventLoadMore { plugin_id, .. }
        | PluginHostRequest::EventSelectionChanged { plugin_id, .. }
        | PluginHostRequest::EventActionInvoked { plugin_id, .. }
        | PluginHostRequest::EventFormSubmitted { plugin_id, .. }
        | PluginHostRequest::EventNavPopped { plugin_id, .. }
        | PluginHostRequest::EventReopened { plugin_id, .. }
        | PluginHostRequest::PreloadPlugin { plugin_id, .. } => Some(plugin_id.as_str()),
        PluginHostRequest::Reload
        | PluginHostRequest::SetPluginKeepLoaded { .. }
        | PluginHostRequest::ReapIdle
        | PluginHostRequest::ShutdownAll => None,
    }
}

pub(super) fn request_error_meta(
    request: &PluginHostRequest,
) -> Option<(String, Option<u64>, u64)> {
    match request {
        PluginHostRequest::CommandOpen {
            plugin_id,
            session_id,
            generation,
            ..
        }
        | PluginHostRequest::EventSearchChanged {
            plugin_id,
            session_id,
            generation,
            ..
        }
        | PluginHostRequest::EventLoadMore {
            plugin_id,
            session_id,
            generation,
            ..
        }
        | PluginHostRequest::EventSelectionChanged {
            plugin_id,
            session_id,
            generation,
            ..
        }
        | PluginHostRequest::EventActionInvoked {
            plugin_id,
            session_id,
            generation,
            ..
        }
        | PluginHostRequest::EventFormSubmitted {
            plugin_id,
            session_id,
            generation,
            ..
        }
        | PluginHostRequest::EventNavPopped {
            plugin_id,
            session_id,
            generation,
            ..
        }
        | PluginHostRequest::EventReopened {
            plugin_id,
            session_id,
            generation,
            ..
        } => Some((plugin_id.clone(), Some(*session_id), *generation)),
        PluginHostRequest::CommandNoView { plugin_id, .. }
        | PluginHostRequest::CommandIndexSync { plugin_id, .. } => {
            Some((plugin_id.clone(), None, 0))
        }
        PluginHostRequest::Reload
        | PluginHostRequest::RestartPlugin { .. }
        | PluginHostRequest::StopPlugin { .. }
        | PluginHostRequest::SetPluginKeepLoaded { .. }
        | PluginHostRequest::PreloadPlugin { .. }
        | PluginHostRequest::ReapIdle
        | PluginHostRequest::ShutdownAll => None,
    }
}

pub(super) fn emit_plugin_request_error(
    services: &RealPluginServices,
    request: &PluginHostRequest,
    message: String,
) {
    let Some((plugin_id, session_id, generation)) = request_error_meta(request) else {
        return;
    };
    eprintln!("runecall: plugin '{plugin_id}' request failed: {message}");
    services.post_event(PluginHostEvent::Error {
        plugin_id,
        session_id,
        generation,
        message,
    });
}

pub(super) fn emit_unknown_plugin_error(services: &RealPluginServices, request: PluginHostRequest) {
    let Some(plugin_id) = request_plugin_id(&request) else {
        return;
    };
    let message = format!("unknown plugin '{plugin_id}'");
    emit_plugin_request_error(services, &request, message);
}

fn drain_on_stop(
    items: &mut VecDeque<PluginSlotMessage>,
    services: &RealPluginServices,
    reason: &str,
) -> Vec<mpsc::Sender<()>> {
    let mut replies = Vec::new();
    for msg in items.drain(..) {
        match msg {
            PluginSlotMessage::StopAndReply { reply } => replies.push(reply),
            PluginSlotMessage::Request(req) => {
                emit_plugin_request_error(services, &req, reason.to_owned());
            }
            PluginSlotMessage::Reload { .. }
            | PluginSlotMessage::SetKeepLoaded(_)
            | PluginSlotMessage::ShutdownSession
            | PluginSlotMessage::ReapIdle
            | PluginSlotMessage::Shutdown => {}
        }
    }
    replies
}

fn run_plugin_slot(
    shared: Arc<(Mutex<SlotQueue>, Condvar)>,
    plugin: DiscoveredPlugin,
    paths: PluginPaths,
    services: RealPluginServices,
    keep_loaded: bool,
) {
    const SEARCH_DEBOUNCE: Duration = Duration::from_millis(160);
    let slot_plugin_id = plugin.manifest.id.clone();
    let mut manager = PluginManager::new(vec![plugin], Vec::new(), paths.clone());
    manager.set_keep_loaded(&slot_plugin_id, keep_loaded);
    let (lock, condvar) = &*shared;
    let mut extra_replies: Vec<mpsc::Sender<()>> = Vec::new();

    loop {
        let message = {
            let mut queue = lock.lock().unwrap_or_else(|err| err.into_inner());
            loop {
                if let Some(msg) = queue.items.pop_front() {
                    break Some(msg);
                }
                if queue.stopping {
                    break None;
                }
                let idle = manager.next_idle_deadline();
                match idle {
                    None => {
                        queue = condvar.wait(queue).unwrap_or_else(|err| err.into_inner());
                    }
                    Some(wait) => {
                        let (next_queue, timeout) = condvar
                            .wait_timeout(queue, wait)
                            .unwrap_or_else(|err| err.into_inner());
                        queue = next_queue;
                        if timeout.timed_out() && queue.items.is_empty() && !queue.stopping {
                            drop(queue);
                            manager.reap_idle_gracefully(&services);
                            queue = lock.lock().unwrap_or_else(|err| err.into_inner());
                            if queue.items.is_empty() && !queue.stopping && !manager.has_sessions()
                            {
                                queue.exited = true;
                                return;
                            }
                        }
                    }
                }
            }
        };

        let Some(message) = message else {
            break;
        };
        match message {
            PluginSlotMessage::Shutdown => {
                let mut queue = lock.lock().unwrap_or_else(|err| err.into_inner());
                queue.stopping = true;
                extra_replies.extend(drain_on_stop(
                    &mut queue.items,
                    &services,
                    "plugin stopped before handling request",
                ));
                break;
            }
            PluginSlotMessage::StopAndReply { reply } => {
                let mut queue = lock.lock().unwrap_or_else(|err| err.into_inner());
                queue.stopping = true;
                extra_replies.push(reply);
                extra_replies.extend(drain_on_stop(
                    &mut queue.items,
                    &services,
                    "plugin stopped before handling request",
                ));
                break;
            }
            PluginSlotMessage::Reload {
                plugin,
                keep_loaded,
            } => {
                manager.shutdown_all_gracefully(&services);
                manager = PluginManager::new(vec![*plugin], Vec::new(), paths.clone());
                manager.set_keep_loaded(&slot_plugin_id, keep_loaded);
            }
            PluginSlotMessage::SetKeepLoaded(keep_loaded) => {
                manager.set_keep_loaded(&slot_plugin_id, keep_loaded);
            }
            PluginSlotMessage::ShutdownSession => {
                manager.shutdown_all_gracefully(&services);
                let mut queue = lock.lock().unwrap_or_else(|err| err.into_inner());
                if queue.items.is_empty() && !queue.stopping && !manager.has_sessions() {
                    queue.exited = true;
                    return;
                }
            }
            PluginSlotMessage::ReapIdle => {
                manager.reap_idle_gracefully(&services);
                let mut queue = lock.lock().unwrap_or_else(|err| err.into_inner());
                if queue.items.is_empty() && !queue.stopping && !manager.has_sessions() {
                    queue.exited = true;
                    return;
                }
            }
            PluginSlotMessage::Request(req) => match *req {
                PluginHostRequest::RestartPlugin { plugin_id } => {
                    manager.remove_session(&plugin_id);
                }
                PluginHostRequest::StopPlugin { plugin_id } => {
                    manager.remove_session(&plugin_id);
                    let mut queue = lock.lock().unwrap_or_else(|err| err.into_inner());
                    if queue.items.is_empty() && !queue.stopping && !manager.has_sessions() {
                        queue.exited = true;
                        return;
                    }
                }
                mut req @ PluginHostRequest::EventSearchChanged { .. } => {
                    let (mut pid, mut sid, mut debounce) = match &req {
                        PluginHostRequest::EventSearchChanged {
                            plugin_id,
                            session_id,
                            debounce,
                            ..
                        } => (plugin_id.clone(), *session_id, *debounce),
                        _ => unreachable!(),
                    };
                    let mut aborted_for_stop = false;
                    let mut deadline = Instant::now() + SEARCH_DEBOUNCE;
                    if debounce {
                        let mut queue = lock.lock().unwrap_or_else(|err| err.into_inner());
                        while debounce {
                            if queue.stopping {
                                aborted_for_stop = true;
                                break;
                            }
                            if let Some(front) = queue.items.front() {
                                let matches = matches!(
                                    front,
                                    PluginSlotMessage::Request(next)
                                        if matches!(
                                            next.as_ref(),
                                            PluginHostRequest::EventSearchChanged {
                                                plugin_id: npid,
                                                session_id: nsid,
                                                ..
                                            } if npid == &pid && *nsid == sid
                                        )
                                );
                                if matches {
                                    if let Some(PluginSlotMessage::Request(next)) =
                                        queue.items.pop_front()
                                    {
                                        if let PluginHostRequest::EventSearchChanged {
                                            plugin_id: npid,
                                            session_id: nsid,
                                            debounce: ndebounce,
                                            ..
                                        } = next.as_ref()
                                        {
                                            pid = npid.clone();
                                            sid = *nsid;
                                            debounce = *ndebounce;
                                        }
                                        req = *next;
                                        deadline = Instant::now() + SEARCH_DEBOUNCE;
                                        continue;
                                    }
                                } else {
                                    break;
                                }
                            }
                            let wait = deadline.saturating_duration_since(Instant::now());
                            if wait.is_zero() {
                                break;
                            }
                            let (next_queue, timeout) = condvar
                                .wait_timeout(queue, wait)
                                .unwrap_or_else(|err| err.into_inner());
                            queue = next_queue;
                            if timeout.timed_out() && queue.items.is_empty() {
                                break;
                            }
                        }
                    }
                    if !aborted_for_stop {
                        dispatch_plugin_request(&mut manager, req, &services);
                    }
                }
                mut req @ PluginHostRequest::EventSelectionChanged { .. } => {
                    let aborted_for_stop = {
                        let mut queue = lock.lock().unwrap_or_else(|err| err.into_inner());
                        if queue.stopping {
                            true
                        } else {
                            let mut kept = VecDeque::with_capacity(queue.items.len());
                            while let Some(next) = queue.items.pop_front() {
                                let superseded = match (&req, &next) {
                                    (
                                        PluginHostRequest::EventSelectionChanged {
                                            plugin_id: pid,
                                            session_id: sid,
                                            ..
                                        },
                                        PluginSlotMessage::Request(next_req),
                                    ) => matches!(
                                        next_req.as_ref(),
                                        PluginHostRequest::EventSelectionChanged {
                                            plugin_id: npid,
                                            session_id: nsid,
                                            ..
                                        } if pid == npid && sid == nsid
                                    ),
                                    _ => false,
                                };
                                if superseded {
                                    if let PluginSlotMessage::Request(next_req) = next {
                                        req = *next_req;
                                    }
                                } else {
                                    kept.push_back(next);
                                }
                            }
                            queue.items = kept;
                            false
                        }
                    };
                    if !aborted_for_stop {
                        dispatch_plugin_request(&mut manager, req, &services);
                    }
                }
                request => {
                    dispatch_plugin_request(&mut manager, request, &services);
                }
            },
        }
    }

    manager.shutdown_all_gracefully(&services);
    let final_replies = {
        let mut queue = lock.lock().unwrap_or_else(|err| err.into_inner());
        queue.exited = true;
        drain_on_stop(
            &mut queue.items,
            &services,
            "plugin stopped before handling request",
        )
    };
    extra_replies.extend(final_replies);
    for reply in extra_replies {
        let _ = reply.send(());
    }
}

pub(super) type PluginRenderContext = Option<(String, Option<u64>, u64)>;

#[derive(Clone)]
pub(super) struct RealPluginServices {
    pub(super) handle: AppHandle<AppState>,
    pub(super) store: PluginStore,
    pub(super) fetcher: Arc<dyn HttpFetcher>,
    pub(super) context: Arc<Mutex<PluginRenderContext>>,
}

impl RealPluginServices {
    pub(super) fn fresh_for_slot(&self) -> Self {
        Self {
            handle: self.handle.clone(),
            store: self.store.clone(),
            fetcher: Arc::clone(&self.fetcher),
            context: Arc::new(Mutex::new(None)),
        }
    }
}

static OAUTH_FLIGHT_COUNT: Mutex<usize> = Mutex::new(0);

pub(super) struct OAuthFlightGuard {
    pub(super) handle: AppHandle<AppState>,
}

impl OAuthFlightGuard {
    pub(super) fn new(handle: AppHandle<AppState>) -> Self {
        let mut count = OAUTH_FLIGHT_COUNT
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        *count = count.saturating_add(1);
        if *count == 1 {
            handle.update(|state, tx| state.set_plugin_oauth_in_flight(true, tx));
        }
        Self { handle }
    }
}

impl Drop for OAuthFlightGuard {
    fn drop(&mut self) {
        let mut count = OAUTH_FLIGHT_COUNT
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        *count = count.saturating_sub(1);
        if *count == 0 {
            self.handle
                .update(|state, tx| state.set_plugin_oauth_in_flight(false, tx));
        }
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
        PluginHostRequest::EventReopened {
            plugin_id,
            session_id,
            generation,
            params,
        } => {
            let command_id = params.command_id.clone();
            let fallback_command_id = command_id.clone();
            let has_live = manager.has_live_session(&plugin_id);
            run_plugin_frame_request(
                manager,
                services,
                plugin_id,
                command_id,
                session_id,
                generation,
                |session, services| {
                    if has_live {
                        session.reopened(params, services)
                    } else {
                        session
                            .open_command(
                                runecall_plugin_proto::rpc::CommandOpenParams {
                                    command_id: fallback_command_id,
                                    query: String::new(),
                                    arguments: serde_json::Value::Null,
                                },
                                services,
                            )
                            .map(Some)
                    }
                },
                |frame| {
                    Some(frame.unwrap_or_else(|| RenderFrame {
                        nav: runecall_plugin_proto::ui::NavDirective::Noop,
                        ..RenderFrame::default()
                    }))
                },
            );
        }
        PluginHostRequest::PreloadPlugin {
            plugin_id,
            command_id,
        } => {
            // Startup preload warms the process and optionally opens the plugin's primary
            // view command so in-memory plugin caches are ready before the first real open.
            // Discard the result and any frames emitted during the call; no app view is active.
            services.set_context(None, None, 0);
            let result = match command_id {
                Some(command_id) => {
                    let params = runecall_plugin_proto::rpc::CommandOpenParams {
                        command_id,
                        query: String::new(),
                        arguments: serde_json::Value::Null,
                    };
                    manager
                        .call_session(&plugin_id, services, |session, services| {
                            session.open_command(params, services)
                        })
                        .map(|_| ())
                }
                None => manager
                    .session_mut(&plugin_id, services)
                    .map(|_| ())
                    .map_err(|err| err.to_string()),
            };
            services.set_context(None, None, 0);
            if let Err(message) = result {
                eprintln!("runecall: plugin '{plugin_id}' startup preload failed: {message}");
            }
        }
        PluginHostRequest::Reload
        | PluginHostRequest::RestartPlugin { .. }
        | PluginHostRequest::StopPlugin { .. }
        | PluginHostRequest::SetPluginKeepLoaded { .. }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preload_request_routes_to_plugin_without_error_event_meta() {
        let request = PluginHostRequest::PreloadPlugin {
            plugin_id: "demo".into(),
            command_id: Some("search".into()),
        };
        assert_eq!(request_plugin_id(&request), Some("demo"));
        assert_eq!(request_error_meta(&request), None);
    }
}
