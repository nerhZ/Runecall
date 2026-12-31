use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use runecall_plugin_proto::PROTOCOL_VERSION;
use runecall_plugin_proto::rpc::{
    ActionInvokedParams, CacheDeleteParams, CacheGetParams, CacheSetParams, ClipboardCopyParams,
    ClipboardPasteParams, CommandIndexSyncParams, CommandNoViewParams, CommandOpenParams,
    CommandOutcome, ERR_HOST_SERVICE, ERR_INTERNAL, ERR_INVALID_PARAMS, ERR_METHOD_NOT_FOUND,
    ERR_PERMISSION_DENIED, FormSubmittedParams, FsDirEntry, FsListDirParams, FsListDirResult,
    FsReadTextParams, FsReadTextResult, HttpFetchParams, HttpFetchResult, HudShowParams,
    IndexEntry, IndexReplaceParams, IndexReplaceResult, IndexSyncResult, InitializeParams,
    InitializeResult, LoadMoreParams, NavPoppedParams, OAuthAuthorizeParams, OAuthDeleteParams,
    OAuthTokenParams, OAuthTokenResult, OkResult, OpenUriParams, OptionalValueResult,
    RegistryReadParams, ReopenedParams, RpcError, RpcId, RpcMessage, RpcRequest, RpcResponse,
    SearchChangedParams, SecretsDeleteParams, SecretsGetParams, SecretsSetParams,
    SelectionChangedParams, encode_line_into, methods, read_framed_line_into,
};
use runecall_plugin_proto::ui::RenderFrame;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::permissions::{
    PermissionError, check_clipboard, check_fs_read_path, check_network_url, check_oauth_provider,
    check_open_uri, check_registry_read,
};
use super::store::PluginStore;
use super::{DiscoveredPlugin, PluginIssue, PluginPaths, merge_preference_fs_vars};
use crate::platform::PluginProcessHandle;

const MAX_FS_READ_BYTES: usize = 4 * 1024 * 1024;
const MAX_FS_DIR_ENTRIES: usize = 4096;
const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(45);

pub trait PluginHostServices: Send + Sync {
    fn http_fetch(&self, params: &HttpFetchParams) -> Result<HttpFetchResult, String>;
    fn oauth_authorize(
        &self,
        plugin_id: &str,
        params: &OAuthAuthorizeParams,
    ) -> Result<OAuthTokenResult, String>;
    fn oauth_token(
        &self,
        plugin_id: &str,
        params: &OAuthTokenParams,
    ) -> Result<Option<OAuthTokenResult>, String>;
    fn oauth_delete(&self, plugin_id: &str, provider: &str) -> Result<(), String> {
        let _ = (plugin_id, provider);
        Ok(())
    }
    fn open_uri(&self, uri: &str) -> Result<(), String>;
    fn clipboard_copy(&self, text: &str, conceal: bool) -> Result<(), String>;
    fn clipboard_paste(&self, text: &str) -> Result<(), String>;
    fn clipboard_read(&self) -> Result<Option<String>, String>;
    fn hud_show(&self, title: &str, body: &str) -> Result<(), String>;
    fn registry_read(&self, key: &str, value_name: &str) -> Result<Option<String>, String>;
    fn on_ui_render(&self, plugin_id: &str, frame: RenderFrame);
    fn on_index_replaced(&self, plugin_id: &str, entries: Vec<IndexEntry>);
    /// Called once after the handshake with the capabilities the plugin
    /// declared. The default ignores them; only hosts that adapt behavior to
    /// declared capabilities (for example Right-arrow navigation reservation
    /// for `grid` plugins) override this.
    fn on_capabilities(&self, _plugin_id: &str, _capabilities: &[String]) {}
    fn fs_vars(&self) -> HashMap<String, PathBuf>;
    fn now_unix(&self) -> u64;
}

fn transport_error(message: impl Into<String>) -> RpcError {
    RpcError::new(ERR_INTERNAL, message.into())
}

fn permission_error(error: PermissionError) -> RpcError {
    RpcError::new(ERR_PERMISSION_DENIED, error.to_string())
}

fn host_service_error(message: String) -> RpcError {
    RpcError::new(ERR_HOST_SERVICE, message)
}

/// Converts an optional SystemTime to unix seconds, returning 0 when the
/// time is missing or predates the epoch (platforms without birth time
/// support report creation as unavailable this way).
fn unix_secs(time: Option<std::time::SystemTime>) -> u64 {
    time.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn parse_params<T: DeserializeOwned>(params: Value) -> Result<T, RpcError> {
    serde_json::from_value(params)
        .map_err(|error| RpcError::new(ERR_INVALID_PARAMS, format!("invalid params: {error}")))
}

fn to_value<T: Serialize>(value: T) -> Result<Value, RpcError> {
    serde_json::to_value(value)
        .map_err(|error| transport_error(format!("could not serialize result: {error}")))
}

fn ok_result() -> Result<Value, RpcError> {
    to_value(OkResult { ok: true })
}

fn platform_name() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        std::env::consts::OS
    }
}

fn plugin_capabilities() -> Vec<String> {
    use runecall_plugin_proto::capabilities as caps;
    [
        caps::LIST,
        caps::GRID,
        caps::DETAIL,
        caps::FORM,
        caps::ACTION_PANEL,
        caps::HTTP_FETCH,
        caps::OAUTH_PKCE,
        caps::SECRETS,
        caps::CACHE,
        caps::INDEX_SYNC,
        caps::HUD,
        caps::CLIPBOARD,
        caps::OPEN_URI,
        caps::FS_READ,
        caps::CLIENT_FILTERING,
        caps::LOAD_MORE,
        caps::CONFIRM_ACTION,
        caps::CLIPBOARD_READ,
        caps::REGISTRY_READ,
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}

pub struct PluginSession {
    plugin: DiscoveredPlugin,
    paths: PluginPaths,
    reader: Box<dyn BufRead + Send>,
    writer: Box<dyn Write + Send>,
    process: Option<PluginProcessHandle>,
    next_request_id: i64,
    broken: bool,
    read_buf: Vec<u8>,
    write_buf: Vec<u8>,
}

impl PluginSession {
    pub fn from_transport(
        plugin: DiscoveredPlugin,
        paths: PluginPaths,
        reader: Box<dyn BufRead + Send>,
        writer: Box<dyn Write + Send>,
        process: Option<PluginProcessHandle>,
    ) -> Self {
        Self {
            plugin,
            paths,
            reader,
            writer,
            process,
            next_request_id: 0,
            broken: false,
            read_buf: Vec::new(),
            write_buf: Vec::new(),
        }
    }

    pub fn is_broken(&self) -> bool {
        self.broken
    }

    pub fn check_alive(&mut self) -> bool {
        if self.broken {
            return false;
        }
        if let Some(process) = self.process.as_mut()
            && !matches!(process.child.try_wait(), Ok(None))
        {
            self.broken = true;
            return false;
        }
        true
    }

    pub fn spawn(
        plugin: DiscoveredPlugin,
        paths: PluginPaths,
        services: &dyn PluginHostServices,
    ) -> Result<Self, String> {
        let plugin_id = plugin.manifest.id.clone();
        let mut process =
            crate::platform::spawn_plugin_process(&plugin.executable_path, &plugin.plugin_dir)?;
        let stdin = process
            .child
            .stdin
            .take()
            .ok_or_else(|| "plugin stdin was not piped".to_owned())?;
        let stdout = process
            .child
            .stdout
            .take()
            .ok_or_else(|| "plugin stdout was not piped".to_owned())?;
        if let Some(stderr) = process.child.stderr.take() {
            let _ = std::thread::Builder::new()
                .name("runecall-plugin-stderr".to_owned())
                .spawn(move || {
                    let mut limited = stderr.take(64 * 1024);
                    let mut sink = std::io::sink();
                    let _ = std::io::copy(&mut limited, &mut sink);
                });
        }
        let mut session = Self::from_transport(
            plugin,
            paths,
            Box::new(BufReader::new(stdout)),
            Box::new(stdin),
            Some(process),
        );
        let init = session.handshake(services)?;
        services.on_capabilities(&plugin_id, &init.capabilities);
        Ok(session)
    }

    pub fn handshake(
        &mut self,
        services: &dyn PluginHostServices,
    ) -> Result<InitializeResult, String> {
        let plugin_id = self.plugin.manifest.id.clone();
        let preferences = PluginStore::new(self.paths.clone())
            .load_effective_preferences(&plugin_id, &self.plugin.manifest)
            .map_err(|err| format!("could not load plugin preferences: {err}"))?;
        let params = InitializeParams {
            protocol_version: PROTOCOL_VERSION,
            host_version: env!("CARGO_PKG_VERSION").to_owned(),
            platform: platform_name().to_owned(),
            capabilities: plugin_capabilities(),
            preferences,
            plugin_dir: self.plugin.plugin_dir.to_string_lossy().into_owned(),
            cache_dir: self
                .paths
                .cache_dir
                .join(&self.plugin.manifest.id)
                .to_string_lossy()
                .into_owned(),
        };
        let result = self
            .call_host_to_plugin::<InitializeResult>(
                methods::INITIALIZE,
                to_value(params).map_err(|err| err.to_string())?,
                services,
            )
            .map_err(|err| err.to_string())?;
        if result.protocol_version != PROTOCOL_VERSION {
            return Err(format!(
                "plugin protocol version mismatch: expected {PROTOCOL_VERSION}, got {}",
                result.protocol_version
            ));
        }
        Ok(result)
    }

    fn write_message(&mut self, message: &RpcMessage) -> Result<(), RpcError> {
        if let Err(err) = encode_line_into(message, &mut self.write_buf) {
            self.broken = true;
            return Err(transport_error(format!("could not encode message: {err}")));
        }
        if let Err(err) = self.writer.write_all(&self.write_buf) {
            self.broken = true;
            return Err(transport_error(format!("could not write to plugin: {err}")));
        }
        if let Err(err) = self.writer.flush() {
            self.broken = true;
            return Err(transport_error(format!(
                "could not flush plugin output: {err}"
            )));
        }
        Ok(())
    }

    fn next_request_id(&mut self) -> RpcId {
        self.next_request_id += 1;
        RpcId::Int(self.next_request_id)
    }

    pub fn call_host_to_plugin<R: DeserializeOwned>(
        &mut self,
        method: &str,
        params: Value,
        services: &dyn PluginHostServices,
    ) -> Result<R, RpcError> {
        let id = self.next_request_id();
        let request = RpcMessage::request(id.clone(), method, params);
        self.write_message(&request)?;
        loop {
            let mut reader: &mut dyn BufRead = &mut *self.reader;
            let message = match read_framed_line_into(&mut reader, &mut self.read_buf) {
                Ok(Some(message)) => message,
                Ok(None) => {
                    self.broken = true;
                    return Err(transport_error(format!(
                        "plugin exited before responding to {method}"
                    )));
                }
                Err(err) => {
                    self.broken = true;
                    return Err(transport_error(format!(
                        "could not read plugin message: {err}"
                    )));
                }
            };
            match message {
                RpcMessage::Response(response) => {
                    if response.id != id {
                        self.broken = true;
                        return Err(transport_error(format!(
                            "unexpected plugin response id {} (expected {id})",
                            response.id
                        )));
                    }
                    if let Some(error) = response.error {
                        return Err(error);
                    }
                    let value = response.result.unwrap_or(Value::Null);
                    return serde_json::from_value(value).map_err(|err| {
                        transport_error(format!("invalid result for {method}: {err}"))
                    });
                }
                RpcMessage::Notification(notification) => {
                    if notification.method == methods::UI_RENDER {
                        let frame: RenderFrame = serde_json::from_value(notification.params)
                            .map_err(|err| {
                                self.broken = true;
                                transport_error(format!("invalid ui.render notification: {err}"))
                            })?;
                        services.on_ui_render(&self.plugin.manifest.id, frame);
                    }
                }
                RpcMessage::Request(request) => {
                    let response = self.handle_host_request(request, services);
                    self.write_message(&RpcMessage::Response(response))?;
                }
            }
        }
    }

    pub(crate) fn handle_host_request(
        &self,
        request: RpcRequest,
        services: &dyn PluginHostServices,
    ) -> RpcResponse {
        let id = request.id.clone();
        match self.dispatch_host_request(request, services) {
            Ok(result) => RpcResponse::result(id, result),
            Err(error) => RpcResponse::error(id, error),
        }
    }

    fn dispatch_host_request(
        &self,
        request: RpcRequest,
        services: &dyn PluginHostServices,
    ) -> Result<Value, RpcError> {
        let plugin_id = self.plugin.manifest.id.as_str();
        let perms = &self.plugin.manifest.permissions;
        let store = PluginStore::new(self.paths.clone());
        let method = request.method;
        let params = request.params;
        match method.as_str() {
            methods::HOST_HTTP_FETCH => {
                let params: HttpFetchParams = parse_params(params)?;
                check_network_url(perms, &params.url).map_err(permission_error)?;
                let result = services.http_fetch(&params).map_err(host_service_error)?;
                to_value(result)
            }
            methods::HOST_OAUTH_AUTHORIZE => {
                let params: OAuthAuthorizeParams = parse_params(params)?;
                check_oauth_provider(perms, &params.provider).map_err(permission_error)?;
                check_network_url(perms, &params.auth_url).map_err(permission_error)?;
                check_network_url(perms, &params.token_url).map_err(permission_error)?;
                let result = services
                    .oauth_authorize(plugin_id, &params)
                    .map_err(host_service_error)?;
                to_value(result)
            }
            methods::HOST_OAUTH_TOKEN => {
                let params: OAuthTokenParams = parse_params(params)?;
                check_oauth_provider(perms, &params.provider).map_err(permission_error)?;
                if let Some(stored) = store
                    .oauth_get_token(plugin_id, &params.provider)
                    .map_err(host_service_error)?
                {
                    check_network_url(perms, &stored.token_url).map_err(permission_error)?;
                }
                let result = services
                    .oauth_token(plugin_id, &params)
                    .map_err(host_service_error)?;
                to_value(result)
            }
            methods::HOST_OAUTH_DELETE => {
                let params: OAuthDeleteParams = parse_params(params)?;
                check_oauth_provider(perms, &params.provider).map_err(permission_error)?;
                services
                    .oauth_delete(plugin_id, &params.provider)
                    .map_err(host_service_error)?;
                ok_result()
            }
            methods::HOST_SECRETS_GET => {
                let params: SecretsGetParams = parse_params(params)?;
                let value = store
                    .secrets_get(plugin_id, &params.key)
                    .map_err(host_service_error)?;
                to_value(OptionalValueResult { value })
            }
            methods::HOST_SECRETS_SET => {
                let params: SecretsSetParams = parse_params(params)?;
                store
                    .secrets_set(plugin_id, &params.key, &params.value)
                    .map_err(host_service_error)?;
                ok_result()
            }
            methods::HOST_SECRETS_DELETE => {
                let params: SecretsDeleteParams = parse_params(params)?;
                store
                    .secrets_delete(plugin_id, &params.key)
                    .map_err(host_service_error)?;
                ok_result()
            }
            methods::HOST_CACHE_GET => {
                let params: CacheGetParams = parse_params(params)?;
                let value = store
                    .cache_get(plugin_id, &params.key, services.now_unix())
                    .map_err(host_service_error)?;
                to_value(OptionalValueResult { value })
            }
            methods::HOST_CACHE_SET => {
                let params: CacheSetParams = parse_params(params)?;
                store
                    .cache_set(
                        plugin_id,
                        &params.key,
                        &params.value,
                        params.ttl_secs,
                        services.now_unix(),
                    )
                    .map_err(host_service_error)?;
                ok_result()
            }
            methods::HOST_CACHE_DELETE => {
                let params: CacheDeleteParams = parse_params(params)?;
                store
                    .cache_delete(plugin_id, &params.key)
                    .map_err(host_service_error)?;
                ok_result()
            }
            methods::HOST_OPEN_URI => {
                let params: OpenUriParams = parse_params(params)?;
                check_open_uri(perms, &params.uri).map_err(permission_error)?;
                services.open_uri(&params.uri).map_err(host_service_error)?;
                ok_result()
            }
            methods::HOST_CLIPBOARD_COPY => {
                let params: ClipboardCopyParams = parse_params(params)?;
                check_clipboard(perms).map_err(permission_error)?;
                services
                    .clipboard_copy(&params.text, params.conceal)
                    .map_err(host_service_error)?;
                ok_result()
            }
            methods::HOST_CLIPBOARD_PASTE => {
                let params: ClipboardPasteParams = parse_params(params)?;
                check_clipboard(perms).map_err(permission_error)?;
                services
                    .clipboard_paste(&params.text)
                    .map_err(host_service_error)?;
                ok_result()
            }
            methods::HOST_CLIPBOARD_READ => {
                check_clipboard(perms).map_err(permission_error)?;
                let value = services.clipboard_read().map_err(host_service_error)?;
                to_value(OptionalValueResult { value })
            }
            methods::HOST_HUD_SHOW => {
                let params: HudShowParams = parse_params(params)?;
                services
                    .hud_show(&params.title, &params.body)
                    .map_err(host_service_error)?;
                ok_result()
            }
            methods::HOST_INDEX_REPLACE => {
                let params: IndexReplaceParams = parse_params(params)?;
                let entries = params.entries;
                let count = store
                    .replace_index(plugin_id, &entries)
                    .map_err(host_service_error)?;
                services.on_index_replaced(plugin_id, entries);
                to_value(IndexReplaceResult { count })
            }
            methods::HOST_FS_READ_TEXT => {
                let params: FsReadTextParams = parse_params(params)?;
                let mut vars = services.fs_vars();
                vars.entry("PLUGIN_DIR".to_owned())
                    .or_insert_with(|| self.plugin.plugin_dir.clone());
                merge_preference_fs_vars(
                    &mut vars,
                    &store,
                    plugin_id,
                    &self.plugin.manifest.preferences,
                );
                let canonical = check_fs_read_path(perms, Path::new(&params.path), &vars)
                    .map_err(permission_error)?;
                let max_bytes = params.max_bytes.min(MAX_FS_READ_BYTES);
                let content = crate::platform::read_text_file_bounded(&canonical, max_bytes)
                    .map_err(host_service_error)?;
                to_value(FsReadTextResult { content })
            }
            methods::HOST_FS_LIST_DIR => {
                let params: FsListDirParams = parse_params(params)?;
                let mut vars = services.fs_vars();
                vars.entry("PLUGIN_DIR".to_owned())
                    .or_insert_with(|| self.plugin.plugin_dir.clone());
                merge_preference_fs_vars(
                    &mut vars,
                    &store,
                    plugin_id,
                    &self.plugin.manifest.preferences,
                );
                let canonical = check_fs_read_path(perms, Path::new(&params.path), &vars)
                    .map_err(permission_error)?;
                let read_dir = std::fs::read_dir(&canonical)
                    .map_err(|err| host_service_error(format!("could not read dir: {err}")))?;
                let mut entries = Vec::new();
                for entry in read_dir.take(MAX_FS_DIR_ENTRIES) {
                    let entry = entry.map_err(|err| {
                        host_service_error(format!("could not read dir entry: {err}"))
                    })?;
                    // file_type does not follow symlinks (keep the existing
                    // is_dir semantics); metadata is only used for size and
                    // timestamps and may fail, in which case they stay 0.
                    let file_type = entry.file_type().map_err(|err| {
                        host_service_error(format!("could not stat dir entry: {err}"))
                    })?;
                    let meta = entry.metadata().ok();
                    entries.push(FsDirEntry {
                        name: entry.file_name().to_string_lossy().into_owned(),
                        path: entry.path().to_string_lossy().into_owned(),
                        is_dir: file_type.is_dir(),
                        len: meta.as_ref().map(|m| m.len()).unwrap_or(0),
                        created_unix: meta
                            .as_ref()
                            .map(|m| unix_secs(m.created().ok()))
                            .unwrap_or(0),
                        modified_unix: meta
                            .as_ref()
                            .map(|m| unix_secs(m.modified().ok()))
                            .unwrap_or(0),
                    });
                }
                entries.sort_by(|a, b| a.name.cmp(&b.name));
                to_value(FsListDirResult { entries })
            }
            methods::HOST_REGISTRY_READ => {
                let params: RegistryReadParams = parse_params(params)?;
                let normalized =
                    check_registry_read(perms, &params.key).map_err(permission_error)?;
                let value = services
                    .registry_read(&normalized, &params.value_name)
                    .map_err(host_service_error)?;
                to_value(OptionalValueResult { value })
            }
            _ => Err(RpcError::new(
                ERR_METHOD_NOT_FOUND,
                format!("unknown host method: {method}"),
            )),
        }
    }

    fn call_typed<P: Serialize, R: DeserializeOwned>(
        &mut self,
        method: &str,
        params: &P,
        services: &dyn PluginHostServices,
    ) -> Result<R, RpcError> {
        let value = to_value(params)?;
        self.call_host_to_plugin(method, value, services)
    }

    pub fn open_command(
        &mut self,
        params: CommandOpenParams,
        services: &dyn PluginHostServices,
    ) -> Result<RenderFrame, RpcError> {
        self.call_typed(methods::COMMAND_OPEN, &params, services)
    }

    pub fn run_no_view(
        &mut self,
        params: CommandNoViewParams,
        services: &dyn PluginHostServices,
    ) -> Result<CommandOutcome, RpcError> {
        self.call_typed(methods::COMMAND_NO_VIEW, &params, services)
    }

    pub fn sync_index(
        &mut self,
        params: CommandIndexSyncParams,
        services: &dyn PluginHostServices,
    ) -> Result<IndexSyncResult, RpcError> {
        self.call_typed(methods::COMMAND_INDEX_SYNC, &params, services)
    }

    pub fn search_changed(
        &mut self,
        params: SearchChangedParams,
        services: &dyn PluginHostServices,
    ) -> Result<RenderFrame, RpcError> {
        self.call_typed(methods::EVENT_SEARCH_CHANGED, &params, services)
    }

    pub fn selection_changed(
        &mut self,
        params: SelectionChangedParams,
        services: &dyn PluginHostServices,
    ) -> Result<Option<RenderFrame>, RpcError> {
        self.call_typed(methods::EVENT_SELECTION_CHANGED, &params, services)
    }

    pub fn action_invoked(
        &mut self,
        params: ActionInvokedParams,
        services: &dyn PluginHostServices,
    ) -> Result<RenderFrame, RpcError> {
        self.call_typed(methods::EVENT_ACTION_INVOKED, &params, services)
    }

    pub fn form_submitted(
        &mut self,
        params: FormSubmittedParams,
        services: &dyn PluginHostServices,
    ) -> Result<RenderFrame, RpcError> {
        self.call_typed(methods::EVENT_FORM_SUBMITTED, &params, services)
    }

    pub fn nav_popped(
        &mut self,
        params: NavPoppedParams,
        services: &dyn PluginHostServices,
    ) -> Result<Option<RenderFrame>, RpcError> {
        self.call_typed(methods::EVENT_NAV_POPPED, &params, services)
    }

    pub fn reopened(
        &mut self,
        params: ReopenedParams,
        services: &dyn PluginHostServices,
    ) -> Result<Option<RenderFrame>, RpcError> {
        match self.call_typed(methods::EVENT_REOPENED, &params, services) {
            Ok(frame) => Ok(frame),
            Err(error) if error.code == ERR_METHOD_NOT_FOUND => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub fn load_more(
        &mut self,
        params: LoadMoreParams,
        services: &dyn PluginHostServices,
    ) -> Result<RenderFrame, RpcError> {
        self.call_typed(methods::EVENT_LOAD_MORE, &params, services)
    }

    pub fn shutdown(&mut self, services: &dyn PluginHostServices) -> Result<(), RpcError> {
        let result = self
            .call_host_to_plugin::<Value>(methods::SHUTDOWN, Value::Null, services)
            .map(|_| ());
        if let Some(handle) = self.process.take() {
            handle.terminate();
            drop(handle);
        }
        result
    }
}

impl Drop for PluginSession {
    fn drop(&mut self) {
        if let Some(handle) = self.process.take() {
            handle.terminate();
        }
    }
}

struct ManagedSession {
    session: PluginSession,
    last_used: Instant,
}

pub struct PluginManager {
    discovered: Vec<DiscoveredPlugin>,
    #[allow(dead_code)]
    issues: Vec<PluginIssue>,
    sessions: HashMap<String, ManagedSession>,
    keep_loaded: HashSet<String>,
    idle_timeout: Duration,
    paths: PluginPaths,
}

impl PluginManager {
    pub fn new(
        discovered: Vec<DiscoveredPlugin>,
        issues: Vec<PluginIssue>,
        paths: PluginPaths,
    ) -> Self {
        Self {
            discovered,
            issues,
            sessions: HashMap::new(),
            keep_loaded: HashSet::new(),
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
            paths,
        }
    }

    pub fn set_keep_loaded(&mut self, plugin_id: &str, keep_loaded: bool) {
        if keep_loaded {
            self.keep_loaded.insert(plugin_id.to_owned());
        } else {
            self.keep_loaded.remove(plugin_id);
        }
    }

    #[allow(dead_code)]
    pub fn is_keep_loaded(&self, plugin_id: &str) -> bool {
        self.keep_loaded.contains(plugin_id)
    }

    pub fn has_sessions(&self) -> bool {
        !self.sessions.is_empty()
    }

    #[allow(dead_code)]
    pub fn session_count(&self) -> usize {
        self.sessions.len()
    }

    /// True when a session exists and its child process is still alive.
    /// Dead sessions are pruned so callers can fall back to a fresh `command.open`.
    pub fn has_live_session(&mut self, plugin_id: &str) -> bool {
        let alive = self
            .sessions
            .get_mut(plugin_id)
            .is_some_and(|managed| managed.session.check_alive());
        if !alive {
            self.sessions.remove(plugin_id);
        }
        alive
    }

    #[allow(dead_code)]
    pub fn issues(&self) -> &[PluginIssue] {
        &self.issues
    }

    pub fn session_mut(
        &mut self,
        plugin_id: &str,
        services: &dyn PluginHostServices,
    ) -> Result<&mut PluginSession, String> {
        if self.sessions.contains_key(plugin_id) {
            let managed = self
                .sessions
                .get_mut(plugin_id)
                .ok_or_else(|| format!("unknown plugin '{plugin_id}'"))?;
            managed.last_used = Instant::now();
            return Ok(&mut managed.session);
        }
        let plugin = self
            .discovered
            .iter()
            .find(|plugin| plugin.manifest.id == plugin_id)
            .cloned()
            .ok_or_else(|| format!("unknown plugin '{plugin_id}'"))?;
        let session = PluginSession::spawn(plugin, self.paths.clone(), services)?;
        self.sessions.insert(
            plugin_id.to_owned(),
            ManagedSession {
                session,
                last_used: Instant::now(),
            },
        );
        Ok(&mut self
            .sessions
            .get_mut(plugin_id)
            .expect("session was just inserted")
            .session)
    }

    pub fn remove_session(&mut self, plugin_id: &str) {
        self.sessions.remove(plugin_id);
    }

    pub fn call_session<T>(
        &mut self,
        plugin_id: &str,
        services: &dyn PluginHostServices,
        call: impl FnOnce(&mut PluginSession, &dyn PluginHostServices) -> Result<T, RpcError>,
    ) -> Result<T, String> {
        let (result, broken) = match self.session_mut(plugin_id, services) {
            Ok(session) => {
                let result = call(session, services).map_err(|err| err.to_string());
                let broken = session.is_broken();
                (result, broken)
            }
            Err(err) => (Err(err), false),
        };
        if broken {
            self.remove_session(plugin_id);
        }
        result
    }

    #[allow(dead_code)]
    pub fn reap_idle(&mut self) -> usize {
        let expired: Vec<String> = self
            .sessions
            .iter_mut()
            .filter_map(|(plugin_id, managed)| {
                if !managed.session.check_alive()
                    || (!self.keep_loaded.contains(plugin_id.as_str())
                        && managed.last_used.elapsed() >= self.idle_timeout)
                {
                    Some(plugin_id.clone())
                } else {
                    None
                }
            })
            .collect();
        for plugin_id in &expired {
            self.sessions.remove(plugin_id);
        }
        expired.len()
    }

    pub fn next_idle_deadline(&self) -> Option<Duration> {
        self.sessions
            .iter()
            .filter(|(plugin_id, _)| !self.keep_loaded.contains(plugin_id.as_str()))
            .map(|(_, managed)| {
                self.idle_timeout
                    .saturating_sub(managed.last_used.elapsed())
            })
            .min()
    }

    pub fn reap_idle_gracefully(&mut self, services: &dyn PluginHostServices) -> usize {
        let to_remove: Vec<(String, bool)> = self
            .sessions
            .iter_mut()
            .filter_map(|(plugin_id, managed)| {
                if !managed.session.check_alive() {
                    Some((plugin_id.clone(), false))
                } else if !self.keep_loaded.contains(plugin_id.as_str())
                    && managed.last_used.elapsed() >= self.idle_timeout
                {
                    Some((plugin_id.clone(), true))
                } else {
                    None
                }
            })
            .collect();
        for (plugin_id, graceful) in &to_remove {
            if *graceful && let Some(managed) = self.sessions.get_mut(plugin_id) {
                let _ = managed.session.shutdown(services);
            }
            self.sessions.remove(plugin_id);
        }
        to_remove.len()
    }

    pub fn shutdown_all(&mut self) {
        self.sessions.clear();
    }

    pub fn shutdown_all_gracefully(&mut self, services: &dyn PluginHostServices) {
        let plugin_ids: Vec<String> = self.sessions.keys().cloned().collect();
        for plugin_id in plugin_ids {
            if let Some(managed) = self.sessions.get_mut(&plugin_id) {
                let _ = managed.session.shutdown(services);
            }
        }
        self.shutdown_all();
    }
}

#[cfg(test)]
fn render_frame_title(frame: &RenderFrame) -> Option<&str> {
    match frame.view.as_ref()? {
        runecall_plugin_proto::ui::View::List(view) => Some(view.title.as_str()),
        runecall_plugin_proto::ui::View::Grid(view) => Some(view.title.as_str()),
        runecall_plugin_proto::ui::View::Detail(view) => Some(view.title.as_str()),
        runecall_plugin_proto::ui::View::Form(view) => Some(view.title.as_str()),
    }
}

#[cfg(test)]
mod tests;
