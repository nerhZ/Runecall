use std::collections::VecDeque;
use std::fmt;
use std::io::{BufRead, Write};

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::proto::PROTOCOL_VERSION;
use crate::proto::rpc::{
    ActionInvokedParams, CacheDeleteParams, CacheGetParams, CacheSetParams, ClipboardCopyParams,
    ClipboardPasteParams, CommandIndexSyncParams, CommandNoViewParams, CommandOpenParams,
    CommandOutcome, ERR_INTERNAL, ERR_INVALID_PARAMS, ERR_METHOD_NOT_FOUND, ERR_PROTOCOL_MISMATCH,
    FormSubmittedParams, FramingError, FsDirEntry, FsListDirParams, FsListDirResult,
    FsReadTextParams, FsReadTextResult, HttpFetchParams, HttpFetchResult, HudShowParams,
    IndexEntry, IndexReplaceParams, IndexReplaceResult, IndexSyncResult, InitializeParams,
    InitializeResult, LoadMoreParams, NavPoppedParams, OAuthAuthorizeParams, OAuthDeleteParams,
    OAuthTokenParams, OAuthTokenResult, OkResult, OpenUriParams, OptionalValueResult,
    ReadFrameError, RegistryReadParams, ReopenedParams, RpcError, RpcId, RpcMessage, RpcRequest,
    RpcResponse, SearchChangedParams, SecretsDeleteParams, SecretsGetParams, SecretsSetParams,
    SelectionChangedParams, encode_line_into, encode_notification_into, methods,
    read_framed_line_into,
};
use crate::proto::ui::{NavDirective, RenderFrame};

#[derive(Debug)]
pub enum SdkError {
    Io(std::io::Error),
    Framing(FramingError),
    Json(serde_json::Error),
    Rpc(RpcError),
    UnexpectedMessage(String),
    ProtocolMismatch { expected: u32, got: u32 },
}

impl fmt::Display for SdkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "I/O error: {error}"),
            Self::Framing(error) => write!(f, "framing error: {error}"),
            Self::Json(error) => write!(f, "JSON error: {error}"),
            Self::Rpc(error) => write!(f, "RPC error: {error}"),
            Self::UnexpectedMessage(message) => write!(f, "unexpected message: {message}"),
            Self::ProtocolMismatch { expected, got } => {
                write!(
                    f,
                    "protocol version mismatch: expected {expected}, got {got}"
                )
            }
        }
    }
}

impl std::error::Error for SdkError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Framing(error) => Some(error),
            Self::Json(error) => Some(error),
            Self::Rpc(error) => Some(error),
            Self::UnexpectedMessage(_) | Self::ProtocolMismatch { .. } => None,
        }
    }
}

impl From<std::io::Error> for SdkError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<FramingError> for SdkError {
    fn from(error: FramingError) -> Self {
        Self::Framing(error)
    }
}

impl From<serde_json::Error> for SdkError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<RpcError> for SdkError {
    fn from(error: RpcError) -> Self {
        Self::Rpc(error)
    }
}

impl SdkError {
    fn into_rpc(self) -> RpcError {
        match self {
            Self::Rpc(error) => error,
            Self::ProtocolMismatch { expected, got } => RpcError::new(
                ERR_PROTOCOL_MISMATCH,
                format!("protocol version mismatch: expected {expected}, got {got}"),
            ),
            Self::Io(error) => RpcError::new(ERR_INTERNAL, format!("I/O error: {error}")),
            Self::Framing(error) => RpcError::new(ERR_INTERNAL, format!("framing error: {error}")),
            Self::Json(error) => RpcError::new(ERR_INTERNAL, format!("JSON error: {error}")),
            Self::UnexpectedMessage(message) => {
                RpcError::new(ERR_INTERNAL, format!("unexpected message: {message}"))
            }
        }
    }
}

pub struct HostClient<'a> {
    reader: &'a mut dyn BufRead,
    writer: &'a mut dyn Write,
    next_id: u64,
    deferred: VecDeque<RpcMessage>,
    read_buf: Vec<u8>,
    write_buf: Vec<u8>,
}

impl<'a> HostClient<'a> {
    fn new(reader: &'a mut dyn BufRead, writer: &'a mut dyn Write) -> Self {
        Self {
            reader,
            writer,
            next_id: 0,
            deferred: VecDeque::new(),
            read_buf: Vec::new(),
            write_buf: Vec::new(),
        }
    }

    fn write_message(&mut self, message: &RpcMessage) -> Result<(), SdkError> {
        encode_line_into(message, &mut self.write_buf)?;
        self.writer.write_all(&self.write_buf)?;
        self.writer.flush()?;
        Ok(())
    }

    fn read_wire_message(&mut self) -> Result<Option<RpcMessage>, SdkError> {
        match read_framed_line_into(&mut self.reader, &mut self.read_buf) {
            Ok(message) => Ok(message),
            Err(ReadFrameError::Io(error)) => Err(SdkError::Io(error)),
            Err(ReadFrameError::Framing(error)) => Err(SdkError::Framing(error)),
        }
    }

    fn next_incoming_message(&mut self) -> Result<Option<RpcMessage>, SdkError> {
        if let Some(message) = self.deferred.pop_front() {
            return Ok(Some(message));
        }
        self.read_wire_message()
    }

    fn next_request_id(&mut self) -> RpcId {
        self.next_id += 1;
        RpcId::Str(format!("p-{}", self.next_id))
    }

    fn call_value(&mut self, method: &str, params: Value) -> Result<Value, SdkError> {
        let id = self.next_request_id();
        let request = RpcMessage::request(id.clone(), method, params);
        self.write_message(&request)?;
        loop {
            match self.read_wire_message()? {
                Some(RpcMessage::Response(response)) if response.id == id => {
                    if let Some(error) = response.error {
                        return Err(SdkError::Rpc(error));
                    }
                    return Ok(response.result.unwrap_or(Value::Null));
                }
                Some(RpcMessage::Response(response)) => {
                    return Err(SdkError::UnexpectedMessage(format!(
                        "unexpected response id {} while waiting for {id}",
                        response.id
                    )));
                }
                Some(other) => {
                    self.deferred.push_back(other);
                }
                None => {
                    return Err(SdkError::UnexpectedMessage(format!(
                        "unexpected EOF while waiting for response to {method}"
                    )));
                }
            }
        }
    }

    pub fn call<R: DeserializeOwned>(
        &mut self,
        method: &str,
        params: Value,
    ) -> Result<R, SdkError> {
        let value = self.call_value(method, params)?;
        serde_json::from_value(value).map_err(SdkError::Json)
    }

    pub fn emit_render(&mut self, frame: &RenderFrame) -> Result<(), SdkError> {
        encode_notification_into(methods::UI_RENDER, frame, &mut self.write_buf)?;
        self.writer.write_all(&self.write_buf)?;
        self.writer.flush()?;
        Ok(())
    }

    pub fn http_fetch(&mut self, params: HttpFetchParams) -> Result<HttpFetchResult, SdkError> {
        self.call(methods::HOST_HTTP_FETCH, serde_json::to_value(params)?)
    }

    pub fn oauth_authorize(
        &mut self,
        params: OAuthAuthorizeParams,
    ) -> Result<OAuthTokenResult, SdkError> {
        self.call(methods::HOST_OAUTH_AUTHORIZE, serde_json::to_value(params)?)
    }

    pub fn oauth_token(
        &mut self,
        provider: impl Into<String>,
        force_refresh: bool,
    ) -> Result<Option<OAuthTokenResult>, SdkError> {
        let params = OAuthTokenParams {
            provider: provider.into(),
            force_refresh,
        };
        self.call(methods::HOST_OAUTH_TOKEN, serde_json::to_value(params)?)
    }

    pub fn oauth_delete(&mut self, provider: impl Into<String>) -> Result<bool, SdkError> {
        let params = OAuthDeleteParams {
            provider: provider.into(),
        };
        let result: OkResult =
            self.call(methods::HOST_OAUTH_DELETE, serde_json::to_value(params)?)?;
        Ok(result.ok)
    }

    pub fn secrets_get(&mut self, key: impl Into<String>) -> Result<Option<String>, SdkError> {
        let params = SecretsGetParams { key: key.into() };
        let result: OptionalValueResult =
            self.call(methods::HOST_SECRETS_GET, serde_json::to_value(params)?)?;
        Ok(result.value)
    }

    pub fn secrets_set(
        &mut self,
        key: impl Into<String>,
        value: impl Into<String>,
    ) -> Result<bool, SdkError> {
        let params = SecretsSetParams {
            key: key.into(),
            value: value.into(),
        };
        let result: OkResult =
            self.call(methods::HOST_SECRETS_SET, serde_json::to_value(params)?)?;
        Ok(result.ok)
    }

    pub fn secrets_delete(&mut self, key: impl Into<String>) -> Result<bool, SdkError> {
        let params = SecretsDeleteParams { key: key.into() };
        let result: OkResult =
            self.call(methods::HOST_SECRETS_DELETE, serde_json::to_value(params)?)?;
        Ok(result.ok)
    }

    pub fn cache_get(&mut self, key: impl Into<String>) -> Result<Option<String>, SdkError> {
        let params = CacheGetParams { key: key.into() };
        let result: OptionalValueResult =
            self.call(methods::HOST_CACHE_GET, serde_json::to_value(params)?)?;
        Ok(result.value)
    }

    pub fn cache_set(
        &mut self,
        key: impl Into<String>,
        value: impl Into<String>,
        ttl_secs: u64,
    ) -> Result<bool, SdkError> {
        let params = CacheSetParams {
            key: key.into(),
            value: value.into(),
            ttl_secs,
        };
        let result: OkResult = self.call(methods::HOST_CACHE_SET, serde_json::to_value(params)?)?;
        Ok(result.ok)
    }

    pub fn cache_delete(&mut self, key: impl Into<String>) -> Result<bool, SdkError> {
        let params = CacheDeleteParams { key: key.into() };
        let result: OkResult =
            self.call(methods::HOST_CACHE_DELETE, serde_json::to_value(params)?)?;
        Ok(result.ok)
    }

    pub fn open_uri(&mut self, uri: impl Into<String>) -> Result<bool, SdkError> {
        let params = OpenUriParams { uri: uri.into() };
        let result: OkResult = self.call(methods::HOST_OPEN_URI, serde_json::to_value(params)?)?;
        Ok(result.ok)
    }

    pub fn clipboard_copy(
        &mut self,
        text: impl Into<String>,
        conceal: bool,
    ) -> Result<bool, SdkError> {
        let params = ClipboardCopyParams {
            text: text.into(),
            conceal,
        };
        let result: OkResult =
            self.call(methods::HOST_CLIPBOARD_COPY, serde_json::to_value(params)?)?;
        Ok(result.ok)
    }

    pub fn clipboard_paste(&mut self, text: impl Into<String>) -> Result<bool, SdkError> {
        let params = ClipboardPasteParams { text: text.into() };
        let result: OkResult =
            self.call(methods::HOST_CLIPBOARD_PASTE, serde_json::to_value(params)?)?;
        Ok(result.ok)
    }

    pub fn clipboard_read(&mut self) -> Result<Option<String>, SdkError> {
        let result: OptionalValueResult =
            self.call(methods::HOST_CLIPBOARD_READ, serde_json::json!({}))?;
        Ok(result.value)
    }

    pub fn hud_show(
        &mut self,
        title: impl Into<String>,
        body: impl Into<String>,
    ) -> Result<bool, SdkError> {
        let params = HudShowParams {
            title: title.into(),
            body: body.into(),
        };
        let result: OkResult = self.call(methods::HOST_HUD_SHOW, serde_json::to_value(params)?)?;
        Ok(result.ok)
    }

    pub fn index_replace<I>(&mut self, entries: I) -> Result<usize, SdkError>
    where
        I: IntoIterator<Item = IndexEntry>,
    {
        let params = IndexReplaceParams {
            entries: entries.into_iter().collect(),
        };
        let result: IndexReplaceResult =
            self.call(methods::HOST_INDEX_REPLACE, serde_json::to_value(params)?)?;
        Ok(result.count)
    }

    pub fn fs_read_text(
        &mut self,
        path: impl Into<String>,
        max_bytes: usize,
    ) -> Result<String, SdkError> {
        let params = FsReadTextParams {
            path: path.into(),
            max_bytes,
        };
        let result: FsReadTextResult =
            self.call(methods::HOST_FS_READ_TEXT, serde_json::to_value(params)?)?;
        Ok(result.content)
    }

    pub fn fs_list_dir(&mut self, path: impl Into<String>) -> Result<Vec<FsDirEntry>, SdkError> {
        let params = FsListDirParams { path: path.into() };
        let result: FsListDirResult =
            self.call(methods::HOST_FS_LIST_DIR, serde_json::to_value(params)?)?;
        Ok(result.entries)
    }

    pub fn registry_read(
        &mut self,
        key: impl Into<String>,
        value_name: impl Into<String>,
    ) -> Result<Option<String>, SdkError> {
        let params = RegistryReadParams {
            key: key.into(),
            value_name: value_name.into(),
        };
        let result: OptionalValueResult =
            self.call(methods::HOST_REGISTRY_READ, serde_json::to_value(params)?)?;
        Ok(result.value)
    }
}

pub trait Plugin {
    fn initialize(
        &mut self,
        params: InitializeParams,
        _host: &mut HostClient<'_>,
    ) -> Result<InitializeResult, SdkError> {
        if params.protocol_version != PROTOCOL_VERSION {
            return Err(SdkError::ProtocolMismatch {
                expected: PROTOCOL_VERSION,
                got: params.protocol_version,
            });
        }
        Ok(InitializeResult {
            protocol_version: PROTOCOL_VERSION,
            capabilities: Vec::new(),
        })
    }

    fn open_command(
        &mut self,
        _params: CommandOpenParams,
        _host: &mut HostClient<'_>,
    ) -> Result<RenderFrame, SdkError> {
        Ok(noop_frame())
    }

    fn run_no_view(
        &mut self,
        _params: CommandNoViewParams,
        _host: &mut HostClient<'_>,
    ) -> Result<CommandOutcome, SdkError> {
        Ok(CommandOutcome::default())
    }

    fn sync_index(
        &mut self,
        _params: CommandIndexSyncParams,
        _host: &mut HostClient<'_>,
    ) -> Result<IndexSyncResult, SdkError> {
        Ok(IndexSyncResult::default())
    }

    fn search_changed(
        &mut self,
        _params: SearchChangedParams,
        _host: &mut HostClient<'_>,
    ) -> Result<RenderFrame, SdkError> {
        Ok(noop_frame())
    }

    fn selection_changed(
        &mut self,
        _params: SelectionChangedParams,
        _host: &mut HostClient<'_>,
    ) -> Result<Option<RenderFrame>, SdkError> {
        Ok(None)
    }

    fn action_invoked(
        &mut self,
        _params: ActionInvokedParams,
        _host: &mut HostClient<'_>,
    ) -> Result<RenderFrame, SdkError> {
        Ok(noop_frame())
    }

    fn form_submitted(
        &mut self,
        _params: FormSubmittedParams,
        _host: &mut HostClient<'_>,
    ) -> Result<RenderFrame, SdkError> {
        Ok(noop_frame())
    }

    fn nav_popped(
        &mut self,
        _params: NavPoppedParams,
        _host: &mut HostClient<'_>,
    ) -> Result<Option<RenderFrame>, SdkError> {
        Ok(None)
    }

    fn reopened(
        &mut self,
        _params: ReopenedParams,
        _host: &mut HostClient<'_>,
    ) -> Result<Option<RenderFrame>, SdkError> {
        Ok(None)
    }

    fn load_more(
        &mut self,
        _params: LoadMoreParams,
        _host: &mut HostClient<'_>,
    ) -> Result<RenderFrame, SdkError> {
        Ok(noop_frame())
    }

    fn shutdown(&mut self, _host: &mut HostClient<'_>) -> Result<(), SdkError> {
        Ok(())
    }
}

fn noop_frame() -> RenderFrame {
    RenderFrame {
        nav: NavDirective::Noop,
        view: None,
        toast: None,
        search_text: None,
        status_bar: None,
    }
}

pub fn run_io<P: Plugin, R: BufRead, W: Write>(
    plugin: &mut P,
    mut reader: R,
    mut writer: W,
) -> Result<(), SdkError> {
    let mut host = HostClient::new(&mut reader, &mut writer);
    while let Some(message) = host.next_incoming_message()? {
        match message {
            RpcMessage::Request(request) => {
                let is_shutdown = request.method == methods::SHUTDOWN;
                let id = request.id.clone();
                let response = match dispatch_request(plugin, &mut host, request) {
                    Ok(result) => RpcResponse::result(id, result),
                    Err(error) => RpcResponse::error(id, error),
                };
                host.write_message(&RpcMessage::Response(response))?;
                if is_shutdown {
                    break;
                }
            }
            RpcMessage::Notification(_) | RpcMessage::Response(_) => {}
        }
    }
    Ok(())
}

fn dispatch_request<P: Plugin>(
    plugin: &mut P,
    host: &mut HostClient<'_>,
    request: RpcRequest,
) -> Result<Value, RpcError> {
    let RpcRequest { method, params, .. } = request;
    match method.as_str() {
        methods::INITIALIZE => {
            let params = parse_params(params)?;
            let result = plugin
                .initialize(params, host)
                .map_err(SdkError::into_rpc)?;
            to_value(result)
        }
        methods::COMMAND_OPEN => {
            let params = parse_params(params)?;
            let result = plugin
                .open_command(params, host)
                .map_err(SdkError::into_rpc)?;
            to_value(result)
        }
        methods::COMMAND_NO_VIEW => {
            let params = parse_params(params)?;
            let result = plugin
                .run_no_view(params, host)
                .map_err(SdkError::into_rpc)?;
            to_value(result)
        }
        methods::COMMAND_INDEX_SYNC => {
            let params = parse_params(params)?;
            let result = plugin
                .sync_index(params, host)
                .map_err(SdkError::into_rpc)?;
            to_value(result)
        }
        methods::EVENT_SEARCH_CHANGED => {
            let params = parse_params(params)?;
            let result = plugin
                .search_changed(params, host)
                .map_err(SdkError::into_rpc)?;
            to_value(result)
        }
        methods::EVENT_LOAD_MORE => {
            let params = parse_params(params)?;
            let result = plugin.load_more(params, host).map_err(SdkError::into_rpc)?;
            to_value(result)
        }
        methods::EVENT_SELECTION_CHANGED => {
            let params = parse_params(params)?;
            let result = plugin
                .selection_changed(params, host)
                .map_err(SdkError::into_rpc)?;
            to_value(result)
        }
        methods::EVENT_ACTION_INVOKED => {
            let params = parse_params(params)?;
            let result = plugin
                .action_invoked(params, host)
                .map_err(SdkError::into_rpc)?;
            to_value(result)
        }
        methods::EVENT_FORM_SUBMITTED => {
            let params = parse_params(params)?;
            let result = plugin
                .form_submitted(params, host)
                .map_err(SdkError::into_rpc)?;
            to_value(result)
        }
        methods::EVENT_NAV_POPPED => {
            let params = parse_params(params)?;
            let result = plugin
                .nav_popped(params, host)
                .map_err(SdkError::into_rpc)?;
            to_value(result)
        }
        methods::EVENT_REOPENED => {
            let params = parse_params(params)?;
            let result = plugin.reopened(params, host).map_err(SdkError::into_rpc)?;
            to_value(result)
        }
        methods::SHUTDOWN => {
            plugin.shutdown(host).map_err(SdkError::into_rpc)?;
            Ok(Value::Null)
        }
        _ => Err(RpcError::new(
            ERR_METHOD_NOT_FOUND,
            format!("unknown method: {method}"),
        )),
    }
}

fn parse_params<T: DeserializeOwned>(params: Value) -> Result<T, RpcError> {
    serde_json::from_value(params)
        .map_err(|error| RpcError::new(ERR_INVALID_PARAMS, format!("invalid params: {error}")))
}

fn to_value<T: Serialize>(value: T) -> Result<Value, RpcError> {
    serde_json::to_value(value).map_err(|error| {
        RpcError::new(ERR_INTERNAL, format!("failed to serialize result: {error}"))
    })
}

pub fn run_stdio<P: Plugin>(plugin: &mut P) -> Result<(), SdkError> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    run_io(plugin, stdin.lock(), stdout.lock())
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::io::{BufRead, BufReader, Cursor, Read, Write};
    use std::sync::{Arc, Condvar, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    use serde_json::{Value, json};

    use super::{HostClient, Plugin, SdkError, run_io};
    use crate::builders::*;
    use crate::proto::PROTOCOL_VERSION;
    use crate::proto::rpc::{
        ActionInvokedParams, CommandOpenParams, ERR_INVALID_PARAMS, ERR_METHOD_NOT_FOUND,
        InitializeParams, InitializeResult, LoadMoreParams, RpcId, RpcMessage, RpcResponse,
        SearchChangedParams, SelectionChangedParams, decode_line, encode_line, methods,
    };

    #[derive(Default)]
    struct ChannelState {
        data: VecDeque<u8>,
        closed: bool,
    }

    #[derive(Clone)]
    struct Channel {
        state: Arc<Mutex<ChannelState>>,
        ready: Arc<Condvar>,
    }

    impl Channel {
        fn new() -> Self {
            Self {
                state: Arc::new(Mutex::new(ChannelState::default())),
                ready: Arc::new(Condvar::new()),
            }
        }

        fn push(&self, bytes: &[u8]) {
            let mut state = self.state.lock().unwrap();
            state.data.extend(bytes);
            self.ready.notify_all();
        }

        fn close(&self) {
            let mut state = self.state.lock().unwrap();
            state.closed = true;
            self.ready.notify_all();
        }

        fn reader(&self) -> ChannelReader {
            ChannelReader {
                channel: self.clone(),
            }
        }

        fn writer(&self) -> ChannelWriter {
            ChannelWriter {
                channel: self.clone(),
            }
        }
    }

    struct ChannelReader {
        channel: Channel,
    }

    impl Read for ChannelReader {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if buf.is_empty() {
                return Ok(0);
            }
            let mut state = self.channel.state.lock().unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                if !state.data.is_empty() {
                    break;
                }
                if state.closed {
                    return Ok(0);
                }
                let now = Instant::now();
                if now >= deadline {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        "channel read timed out",
                    ));
                }
                let (guard, _) = self
                    .channel
                    .ready
                    .wait_timeout(state, deadline - now)
                    .unwrap();
                state = guard;
            }
            let count = state.data.len().min(buf.len());
            for slot in buf.iter_mut().take(count) {
                *slot = state.data.pop_front().expect("queue is non-empty");
            }
            Ok(count)
        }
    }

    struct ChannelWriter {
        channel: Channel,
    }

    impl Write for ChannelWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.channel.push(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    type PluginThread<P> = thread::JoinHandle<(P, Result<(), SdkError>)>;
    type SpawnedPlugin<P> = (ChannelWriter, BufReader<ChannelReader>, PluginThread<P>);

    fn spawn_plugin<P: Plugin + Send + 'static>(mut plugin: P) -> SpawnedPlugin<P> {
        let to_plugin = Channel::new();
        let from_plugin = Channel::new();
        let plugin_reader = BufReader::new(to_plugin.reader());
        let plugin_writer = from_plugin.writer();
        let handle = thread::spawn(move || {
            let result = run_io(&mut plugin, plugin_reader, plugin_writer);
            (plugin, result)
        });
        let host_writer = to_plugin.writer();
        let host_reader = BufReader::new(from_plugin.reader());
        (host_writer, host_reader, handle)
    }

    fn send_message(writer: &mut dyn Write, message: &RpcMessage) {
        let line = encode_line(message).unwrap();
        writer.write_all(line.as_bytes()).unwrap();
        writer.flush().unwrap();
    }

    fn send_request(writer: &mut dyn Write, id: impl Into<RpcId>, method: &str, params: Value) {
        send_message(writer, &RpcMessage::request(id, method, params));
    }

    fn read_message(reader: &mut dyn BufRead) -> RpcMessage {
        let mut line = String::new();
        let count = reader.read_line(&mut line).unwrap();
        assert!(count > 0, "unexpected EOF from plugin");
        decode_line(&line).unwrap()
    }

    fn read_response(reader: &mut dyn BufRead, expected_id: RpcId) -> RpcResponse {
        match read_message(reader) {
            RpcMessage::Response(response) => {
                assert_eq!(response.id, expected_id);
                response
            }
            other => panic!("expected response, got {other:?}"),
        }
    }

    fn read_request(reader: &mut dyn BufRead) -> crate::proto::rpc::RpcRequest {
        match read_message(reader) {
            RpcMessage::Request(request) => request,
            other => panic!("expected request, got {other:?}"),
        }
    }

    fn read_notification(reader: &mut dyn BufRead) -> crate::proto::rpc::RpcNotification {
        match read_message(reader) {
            RpcMessage::Notification(notification) => notification,
            other => panic!("expected notification, got {other:?}"),
        }
    }

    #[derive(Default)]
    struct MockPlugin {
        open_calls: usize,
        search_calls: usize,
        action_calls: usize,
        selection_calls: usize,
        load_more_calls: usize,
        shutdown_called: bool,
    }

    impl Plugin for MockPlugin {
        fn initialize(
            &mut self,
            params: InitializeParams,
            _host: &mut HostClient<'_>,
        ) -> Result<InitializeResult, SdkError> {
            assert_eq!(params.protocol_version, PROTOCOL_VERSION);
            Ok(InitializeResult {
                protocol_version: PROTOCOL_VERSION,
                capabilities: vec!["list".into(), "detail".into()],
            })
        }

        fn open_command(
            &mut self,
            params: CommandOpenParams,
            host: &mut HostClient<'_>,
        ) -> Result<RenderFrame, SdkError> {
            self.open_calls += 1;
            assert_eq!(params.command_id, "search");
            let cached = host.cache_get("greeting")?;
            let loading = RenderFrame::replace(ListView::new("search", "Loading").loading(true));
            host.emit_render(&loading)?;
            let frame = RenderFrame::replace(
                ListView::new("search", format!("Mock {}", cached.unwrap_or_default()))
                    .item(ListItem::new("item-1", "First").subtitle("From cache")),
            );
            Ok(frame)
        }

        fn search_changed(
            &mut self,
            params: SearchChangedParams,
            _host: &mut HostClient<'_>,
        ) -> Result<RenderFrame, SdkError> {
            self.search_calls += 1;
            assert_eq!(params.query, "second");
            Ok(RenderFrame::replace(
                ListView::new("search", "Search Results").item(ListItem::new("item-2", "Second")),
            ))
        }

        fn selection_changed(
            &mut self,
            params: SelectionChangedParams,
            _host: &mut HostClient<'_>,
        ) -> Result<Option<RenderFrame>, SdkError> {
            self.selection_calls += 1;
            assert_eq!(params.item_id, "item-1");
            Ok(Some(RenderFrame::replace(
                ListView::new("search", "Selected").showing_detail(true),
            )))
        }

        fn action_invoked(
            &mut self,
            params: ActionInvokedParams,
            _host: &mut HostClient<'_>,
        ) -> Result<RenderFrame, SdkError> {
            self.action_calls += 1;
            assert_eq!(params.action_id, "open-detail");
            assert_eq!(params.payload, json!({"id": 1}));
            Ok(RenderFrame::push(
                DetailView::new("detail-1", "Details")
                    .markdown("# Details")
                    .metadata(MetadataItem::Separator),
            ))
        }

        fn load_more(
            &mut self,
            params: LoadMoreParams,
            _host: &mut HostClient<'_>,
        ) -> Result<RenderFrame, SdkError> {
            self.load_more_calls += 1;
            assert_eq!(params.command_id, "search");
            assert_eq!(params.view_id, "search");
            assert_eq!(params.cursor.as_deref(), Some("cursor-1"));
            Ok(RenderFrame::replace(
                ListView::new("search", "Loaded More")
                    .client_filtering(true)
                    .pagination(true, Some("cursor-2".into()))
                    .item(ListItem::new("item-3", "Third")),
            ))
        }

        fn shutdown(&mut self, _host: &mut HostClient<'_>) -> Result<(), SdkError> {
            self.shutdown_called = true;
            Ok(())
        }
    }

    struct HostProbePlugin;

    impl Plugin for HostProbePlugin {
        fn open_command(
            &mut self,
            params: CommandOpenParams,
            host: &mut HostClient<'_>,
        ) -> Result<RenderFrame, SdkError> {
            match params.command_id.as_str() {
                "clipboard" => {
                    let value = host.clipboard_read()?;
                    Ok(RenderFrame::replace(ListView::new(
                        "clipboard",
                        value.unwrap_or_else(|| "empty".into()),
                    )))
                }
                "registry" => {
                    let value = host.registry_read("HKCU\\Software\\Valve\\Steam", "SteamPath")?;
                    Ok(RenderFrame::replace(ListView::new(
                        "registry",
                        value.unwrap_or_else(|| "missing".into()),
                    )))
                }
                _ => Ok(RenderFrame::replace(ListView::new(
                    params.command_id,
                    "Unknown",
                ))),
            }
        }
    }

    #[test]
    fn mock_plugin_full_lifecycle_over_bidirectional_pipe() {
        let (mut writer, mut reader, handle) = spawn_plugin(MockPlugin::default());

        send_request(
            &mut writer,
            1_i64,
            methods::INITIALIZE,
            json!({
                "protocol_version": PROTOCOL_VERSION,
                "host_version": "0.12.0",
                "platform": "windows",
                "capabilities": ["list", "cache"],
                "preferences": {},
                "plugin_dir": "C:/plugins/mock",
                "cache_dir": "C:/cache/mock"
            }),
        );
        let response = read_response(&mut reader, RpcId::Int(1));
        assert!(response.error.is_none());
        let init: InitializeResult = serde_json::from_value(response.result.unwrap()).unwrap();
        assert_eq!(init.protocol_version, PROTOCOL_VERSION);
        assert_eq!(
            init.capabilities,
            vec!["list".to_string(), "detail".to_string()]
        );

        send_request(
            &mut writer,
            2_i64,
            methods::COMMAND_OPEN,
            json!({"command_id": "search", "query": "", "arguments": null}),
        );
        let cache_request = read_request(&mut reader);
        assert_eq!(cache_request.method, methods::HOST_CACHE_GET);
        assert_eq!(cache_request.id, RpcId::Str("p-1".into()));
        let cache_params: crate::proto::rpc::CacheGetParams =
            serde_json::from_value(cache_request.params).unwrap();
        assert_eq!(cache_params.key, "greeting");
        send_message(
            &mut writer,
            &RpcMessage::result(cache_request.id.clone(), json!({"value": "cached-value"})),
        );

        let loading_notification = read_notification(&mut reader);
        assert_eq!(loading_notification.method, methods::UI_RENDER);
        let loading_frame: RenderFrame =
            serde_json::from_value(loading_notification.params).unwrap();
        assert_eq!(loading_frame.nav, NavDirective::Replace);
        let Some(View::List(loading_list)) = loading_frame.view else {
            panic!("expected list view");
        };
        assert!(loading_list.is_loading);

        let response = read_response(&mut reader, RpcId::Int(2));
        assert!(response.error.is_none());
        let frame: RenderFrame = serde_json::from_value(response.result.unwrap()).unwrap();
        let Some(View::List(list)) = frame.view else {
            panic!("expected list view");
        };
        assert_eq!(list.title, "Mock cached-value");
        assert_eq!(list.sections[0].items[0].id, "item-1");

        send_request(
            &mut writer,
            3_i64,
            methods::EVENT_SEARCH_CHANGED,
            json!({
                "command_id": "search",
                "view_id": "search",
                "query": "second",
                "filter_id": null
            }),
        );
        let response = read_response(&mut reader, RpcId::Int(3));
        assert!(response.error.is_none());
        let frame: RenderFrame = serde_json::from_value(response.result.unwrap()).unwrap();
        let Some(View::List(list)) = frame.view else {
            panic!("expected list view");
        };
        assert_eq!(list.title, "Search Results");
        assert_eq!(list.sections[0].items[0].id, "item-2");

        send_request(
            &mut writer,
            4_i64,
            methods::EVENT_ACTION_INVOKED,
            json!({
                "command_id": "search",
                "view_id": "search",
                "item_id": "item-1",
                "action_id": "open-detail",
                "payload": {"id": 1}
            }),
        );
        let response = read_response(&mut reader, RpcId::Int(4));
        assert!(response.error.is_none());
        let frame: RenderFrame = serde_json::from_value(response.result.unwrap()).unwrap();
        assert_eq!(frame.nav, NavDirective::Push);
        let Some(View::Detail(detail)) = frame.view else {
            panic!("expected detail view");
        };
        assert_eq!(detail.id, "detail-1");
        assert_eq!(detail.title, "Details");
        assert_eq!(detail.content.markdown.as_deref(), Some("# Details"));

        send_request(&mut writer, 5_i64, methods::SHUTDOWN, Value::Null);
        let response = read_response(&mut reader, RpcId::Int(5));
        assert!(response.error.is_none());
        assert_eq!(response.result, Some(Value::Null));

        let (plugin, result) = handle.join().unwrap();
        assert!(result.is_ok(), "run_io failed: {result:?}");
        assert_eq!(plugin.open_calls, 1);
        assert_eq!(plugin.search_calls, 1);
        assert_eq!(plugin.action_calls, 1);
        assert!(plugin.shutdown_called);
    }

    #[test]
    fn interleaved_host_messages_are_deferred_and_processed() {
        let (mut writer, mut reader, handle) = spawn_plugin(MockPlugin::default());

        send_request(
            &mut writer,
            10_i64,
            methods::COMMAND_OPEN,
            json!({"command_id": "search", "query": "", "arguments": null}),
        );
        let cache_request = read_request(&mut reader);
        assert_eq!(cache_request.id, RpcId::Str("p-1".into()));

        send_message(
            &mut writer,
            &RpcMessage::notification("future.host_notification", json!({"n": 1})),
        );
        send_request(
            &mut writer,
            11_i64,
            methods::EVENT_SELECTION_CHANGED,
            json!({"command_id": "search", "view_id": "search", "item_id": "item-1"}),
        );
        send_message(
            &mut writer,
            &RpcMessage::result(cache_request.id.clone(), json!({"value": "interleaved"})),
        );

        let loading_notification = read_notification(&mut reader);
        assert_eq!(loading_notification.method, methods::UI_RENDER);

        let open_response = read_response(&mut reader, RpcId::Int(10));
        assert!(open_response.error.is_none());
        let open_frame: RenderFrame =
            serde_json::from_value(open_response.result.unwrap()).unwrap();
        let Some(View::List(list)) = open_frame.view else {
            panic!("expected list view");
        };
        assert_eq!(list.title, "Mock interleaved");

        let selection_response = read_response(&mut reader, RpcId::Int(11));
        assert!(selection_response.error.is_none());
        let selection_frame: RenderFrame =
            serde_json::from_value(selection_response.result.unwrap()).unwrap();
        let Some(View::List(list)) = selection_frame.view else {
            panic!("expected list view");
        };
        assert!(list.showing_detail);

        send_request(&mut writer, 12_i64, methods::SHUTDOWN, Value::Null);
        let response = read_response(&mut reader, RpcId::Int(12));
        assert!(response.error.is_none());

        let (plugin, result) = handle.join().unwrap();
        assert!(result.is_ok(), "run_io failed: {result:?}");
        assert_eq!(plugin.open_calls, 1);
        assert_eq!(plugin.selection_calls, 1);
        assert!(plugin.shutdown_called);
    }

    #[test]
    fn load_more_dispatch_returns_paginated_frame() {
        let (mut writer, mut reader, handle) = spawn_plugin(MockPlugin::default());
        send_request(
            &mut writer,
            1_i64,
            methods::EVENT_LOAD_MORE,
            json!({"command_id": "search", "view_id": "search", "cursor": "cursor-1"}),
        );
        let response = read_response(&mut reader, RpcId::Int(1));
        assert!(response.error.is_none());
        let frame: RenderFrame = serde_json::from_value(response.result.unwrap()).unwrap();
        let Some(View::List(list)) = frame.view else {
            panic!("expected list view");
        };
        assert_eq!(list.title, "Loaded More");
        assert!(list.client_filtering);
        assert!(list.has_more);
        assert_eq!(list.next_cursor.as_deref(), Some("cursor-2"));
        assert_eq!(list.sections[0].items[0].id, "item-3");

        send_request(&mut writer, 2_i64, methods::SHUTDOWN, Value::Null);
        let response = read_response(&mut reader, RpcId::Int(2));
        assert!(response.error.is_none());

        let (plugin, result) = handle.join().unwrap();
        assert!(result.is_ok(), "run_io failed: {result:?}");
        assert_eq!(plugin.load_more_calls, 1);
        assert!(plugin.shutdown_called);
    }

    #[test]
    fn clipboard_and_registry_reads_over_bidirectional_pipe() {
        let (mut writer, mut reader, handle) = spawn_plugin(HostProbePlugin);

        send_request(
            &mut writer,
            1_i64,
            methods::COMMAND_OPEN,
            json!({"command_id": "clipboard", "query": "", "arguments": null}),
        );
        let request = read_request(&mut reader);
        assert_eq!(request.method, methods::HOST_CLIPBOARD_READ);
        assert_eq!(request.id, RpcId::Str("p-1".into()));
        assert_eq!(request.params, json!({}));
        send_message(
            &mut writer,
            &RpcMessage::result(request.id.clone(), json!({"value": "copied text"})),
        );
        let response = read_response(&mut reader, RpcId::Int(1));
        assert!(response.error.is_none());
        let frame: RenderFrame = serde_json::from_value(response.result.unwrap()).unwrap();
        let Some(View::List(list)) = frame.view else {
            panic!("expected list view");
        };
        assert_eq!(list.title, "copied text");

        send_request(
            &mut writer,
            2_i64,
            methods::COMMAND_OPEN,
            json!({"command_id": "clipboard", "query": "", "arguments": null}),
        );
        let request = read_request(&mut reader);
        assert_eq!(request.method, methods::HOST_CLIPBOARD_READ);
        assert_eq!(request.id, RpcId::Str("p-2".into()));
        assert_eq!(request.params, json!({}));
        send_message(
            &mut writer,
            &RpcMessage::result(request.id.clone(), json!({"value": null})),
        );
        let response = read_response(&mut reader, RpcId::Int(2));
        assert!(response.error.is_none());
        let frame: RenderFrame = serde_json::from_value(response.result.unwrap()).unwrap();
        let Some(View::List(list)) = frame.view else {
            panic!("expected list view");
        };
        assert_eq!(list.title, "empty");

        send_request(
            &mut writer,
            3_i64,
            methods::COMMAND_OPEN,
            json!({"command_id": "registry", "query": "", "arguments": null}),
        );
        let request = read_request(&mut reader);
        assert_eq!(request.method, methods::HOST_REGISTRY_READ);
        assert_eq!(request.id, RpcId::Str("p-3".into()));
        assert_eq!(
            request.params,
            json!({"key": "HKCU\\Software\\Valve\\Steam", "value_name": "SteamPath"})
        );
        send_message(
            &mut writer,
            &RpcMessage::result(request.id.clone(), json!({"value": "C:\\Steam"})),
        );
        let response = read_response(&mut reader, RpcId::Int(3));
        assert!(response.error.is_none());
        let frame: RenderFrame = serde_json::from_value(response.result.unwrap()).unwrap();
        let Some(View::List(list)) = frame.view else {
            panic!("expected list view");
        };
        assert_eq!(list.title, "C:\\Steam");

        send_request(&mut writer, 4_i64, methods::SHUTDOWN, Value::Null);
        let response = read_response(&mut reader, RpcId::Int(4));
        assert!(response.error.is_none());
        let (_, result) = handle.join().unwrap();
        assert!(result.is_ok(), "run_io failed: {result:?}");
    }

    #[test]
    fn unknown_method_and_malformed_params_do_not_stop_the_loop() {
        let (mut writer, mut reader, handle) = spawn_plugin(MockPlugin::default());

        send_request(&mut writer, 1_i64, "does.not.exist", json!({}));
        let response = read_response(&mut reader, RpcId::Int(1));
        let error = response.error.expect("unknown method should error");
        assert_eq!(error.code, ERR_METHOD_NOT_FOUND);
        assert!(response.result.is_none());

        send_request(
            &mut writer,
            2_i64,
            methods::COMMAND_OPEN,
            json!({"command_id": 123}),
        );
        let response = read_response(&mut reader, RpcId::Int(2));
        let error = response.error.expect("malformed params should error");
        assert_eq!(error.code, ERR_INVALID_PARAMS);

        send_request(
            &mut writer,
            3_i64,
            methods::EVENT_SEARCH_CHANGED,
            json!("not-an-object"),
        );
        let response = read_response(&mut reader, RpcId::Int(3));
        let error = response.error.expect("non-object params should error");
        assert_eq!(error.code, ERR_INVALID_PARAMS);

        send_request(
            &mut writer,
            4_i64,
            methods::INITIALIZE,
            json!({
                "protocol_version": PROTOCOL_VERSION,
                "host_version": "0.12.0",
                "platform": "windows",
                "capabilities": [],
                "preferences": {},
                "plugin_dir": "C:/plugins/mock",
                "cache_dir": "C:/cache/mock"
            }),
        );
        let response = read_response(&mut reader, RpcId::Int(4));
        assert!(response.error.is_none());

        send_request(&mut writer, 5_i64, methods::SHUTDOWN, Value::Null);
        let response = read_response(&mut reader, RpcId::Int(5));
        assert!(response.error.is_none());

        let (plugin, result) = handle.join().unwrap();
        assert!(result.is_ok(), "run_io failed: {result:?}");
        assert_eq!(plugin.open_calls, 0);
        assert!(plugin.shutdown_called);
    }

    #[test]
    fn run_io_exits_cleanly_on_eof() {
        let mut plugin = MockPlugin::default();
        let mut output = Vec::new();
        let result = run_io(&mut plugin, Cursor::new(Vec::new()), &mut output);
        assert!(result.is_ok());
        assert!(output.is_empty());
    }

    #[test]
    fn channel_close_unblocks_reader() {
        let channel = Channel::new();
        channel.close();
        let mut reader = channel.reader();
        let mut buf = [0_u8; 4];
        assert_eq!(reader.read(&mut buf).unwrap(), 0);
    }

    #[test]
    fn event_reopened_defaults_to_null() {
        let host_to_plugin = Channel::new();
        let plugin_to_host = Channel::new();
        let mut writer = host_to_plugin.writer();
        let mut reader = std::io::BufReader::new(plugin_to_host.reader());
        let mut plugin = MockPlugin::default();

        let handle = std::thread::spawn(move || {
            let result = run_io(
                &mut plugin,
                std::io::BufReader::new(host_to_plugin.reader()),
                plugin_to_host.writer(),
            );
            (plugin, result)
        });

        send_request(
            &mut writer,
            1_i64,
            methods::EVENT_REOPENED,
            json!({
                "command_id": "library",
                "active_view_id": "playlist-1"
            }),
        );
        let response = read_response(&mut reader, RpcId::Int(1));
        assert!(response.error.is_none());
        assert_eq!(response.result, Some(Value::Null));

        send_request(&mut writer, 2_i64, methods::SHUTDOWN, Value::Null);
        let response = read_response(&mut reader, RpcId::Int(2));
        assert!(response.error.is_none());

        let (_, result) = handle.join().unwrap();
        assert!(result.is_ok(), "run_io failed: {result:?}");
    }
}
