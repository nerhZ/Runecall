use std::collections::BTreeMap;
use std::fmt;
use std::io::BufRead;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::MAX_MESSAGE_BYTES;
use crate::ui::{ActionKind, IconRef, Toast};

pub const JSONRPC_VERSION: &str = "2.0";

pub const ERR_PARSE: i32 = -32700;
pub const ERR_INVALID_REQUEST: i32 = -32600;
pub const ERR_METHOD_NOT_FOUND: i32 = -32601;
pub const ERR_INVALID_PARAMS: i32 = -32602;
pub const ERR_INTERNAL: i32 = -32603;
pub const ERR_PERMISSION_DENIED: i32 = -32001;
pub const ERR_PROTOCOL_MISMATCH: i32 = -32002;
pub const ERR_CANCELLED: i32 = -32003;
pub const ERR_HOST_SERVICE: i32 = -32004;

pub mod methods {
    pub const INITIALIZE: &str = "initialize";
    pub const COMMAND_OPEN: &str = "command.open";
    pub const COMMAND_NO_VIEW: &str = "command.no_view";
    pub const COMMAND_INDEX_SYNC: &str = "command.index_sync";
    pub const EVENT_SEARCH_CHANGED: &str = "event.search_changed";
    pub const EVENT_LOAD_MORE: &str = "event.load_more";
    pub const EVENT_SELECTION_CHANGED: &str = "event.selection_changed";
    pub const EVENT_ACTION_INVOKED: &str = "event.action_invoked";
    pub const EVENT_FORM_SUBMITTED: &str = "event.form_submitted";
    pub const EVENT_NAV_POPPED: &str = "event.nav_popped";
    pub const EVENT_REOPENED: &str = "event.reopened";
    pub const SHUTDOWN: &str = "shutdown";

    pub const UI_RENDER: &str = "ui.render";

    pub const HOST_HTTP_FETCH: &str = "host.http_fetch";
    pub const HOST_OAUTH_AUTHORIZE: &str = "host.oauth_authorize";
    pub const HOST_OAUTH_TOKEN: &str = "host.oauth_token";
    pub const HOST_OAUTH_DELETE: &str = "host.oauth_delete";
    pub const HOST_SECRETS_GET: &str = "host.secrets_get";
    pub const HOST_SECRETS_SET: &str = "host.secrets_set";
    pub const HOST_SECRETS_DELETE: &str = "host.secrets_delete";
    pub const HOST_CACHE_GET: &str = "host.cache_get";
    pub const HOST_CACHE_SET: &str = "host.cache_set";
    pub const HOST_CACHE_DELETE: &str = "host.cache_delete";
    pub const HOST_OPEN_URI: &str = "host.open_uri";
    pub const HOST_CLIPBOARD_COPY: &str = "host.clipboard_copy";
    pub const HOST_CLIPBOARD_PASTE: &str = "host.clipboard_paste";
    pub const HOST_CLIPBOARD_READ: &str = "host.clipboard_read";
    pub const HOST_HUD_SHOW: &str = "host.hud_show";
    pub const HOST_INDEX_REPLACE: &str = "host.index_replace";
    pub const HOST_FS_READ_TEXT: &str = "host.fs_read_text";
    pub const HOST_FS_LIST_DIR: &str = "host.fs_list_dir";
    pub const HOST_REGISTRY_READ: &str = "host.registry_read";
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RpcId {
    Int(i64),
    Str(String),
}

impl fmt::Display for RpcId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Int(value) => write!(f, "{value}"),
            Self::Str(value) => write!(f, "{value}"),
        }
    }
}

impl From<i64> for RpcId {
    fn from(value: i64) -> Self {
        Self::Int(value)
    }
}

impl From<String> for RpcId {
    fn from(value: String) -> Self {
        Self::Str(value)
    }
}

impl From<&str> for RpcId {
    fn from(value: &str) -> Self {
        Self::Str(value.to_string())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RpcRequest {
    pub jsonrpc: String,
    pub id: RpcId,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

impl RpcRequest {
    pub fn new(id: impl Into<RpcId>, method: impl Into<String>, params: Value) -> Self {
        Self {
            jsonrpc: JSONRPC_VERSION.to_string(),
            id: id.into(),
            method: method.into(),
            params,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RpcNotification {
    pub jsonrpc: String,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

impl RpcNotification {
    pub fn new(method: impl Into<String>, params: Value) -> Self {
        Self {
            jsonrpc: JSONRPC_VERSION.to_string(),
            method: method.into(),
            params,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RpcResponse {
    pub jsonrpc: String,
    pub id: RpcId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

#[derive(Deserialize)]
struct RawRpcResponse {
    jsonrpc: String,
    id: RpcId,
    #[serde(default, deserialize_with = "deserialize_some_value")]
    result: Option<Value>,
    #[serde(default, deserialize_with = "deserialize_some_value")]
    error: Option<Value>,
}

fn deserialize_some_value<'de, D>(deserializer: D) -> Result<Option<Value>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Value::deserialize(deserializer).map(Some)
}

impl<'de> Deserialize<'de> for RpcResponse {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = RawRpcResponse::deserialize(deserializer)?;
        if raw.result.is_some() == raw.error.is_some() {
            return Err(serde::de::Error::custom(
                "JSON-RPC response must contain exactly one of result or error",
            ));
        }
        let error = match raw.error {
            Some(value) => {
                Some(serde_json::from_value::<RpcError>(value).map_err(serde::de::Error::custom)?)
            }
            None => None,
        };
        Ok(Self {
            jsonrpc: raw.jsonrpc,
            id: raw.id,
            result: raw.result,
            error,
        })
    }
}

impl RpcResponse {
    pub fn result(id: impl Into<RpcId>, result: Value) -> Self {
        Self {
            jsonrpc: JSONRPC_VERSION.to_string(),
            id: id.into(),
            result: Some(result),
            error: None,
        }
    }

    pub fn error(id: impl Into<RpcId>, error: RpcError) -> Self {
        Self {
            jsonrpc: JSONRPC_VERSION.to_string(),
            id: id.into(),
            result: None,
            error: Some(error),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RpcError {
    pub code: i32,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl RpcError {
    pub fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }

    pub fn with_data(mut self, data: Value) -> Self {
        self.data = Some(data);
        self
    }
}

impl fmt::Display for RpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "JSON-RPC error {}: {}", self.code, self.message)
    }
}

impl std::error::Error for RpcError {}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum RpcMessage {
    Request(RpcRequest),
    Response(RpcResponse),
    Notification(RpcNotification),
}

impl<'de> Deserialize<'de> for RpcMessage {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let mut map = serde_json::Map::<String, Value>::deserialize(deserializer)?;
        let jsonrpc = match map.remove("jsonrpc") {
            Some(Value::String(s)) => s,
            Some(_) => {
                return Err(serde::de::Error::custom(
                    "JSON-RPC field `jsonrpc` must be a string",
                ));
            }
            None => return Err(serde::de::Error::missing_field("jsonrpc")),
        };
        // Follow the previous untagged fallback order (Request -> Response -> Notification) so
        // extra null or malformed `id`/`method` fields remain ignored when another variant matches.
        let valid_id = map.get("id").and_then(|v| RpcId::deserialize(v).ok());
        let valid_method = map.get("method").and_then(Value::as_str).map(str::to_owned);
        if let (Some(id), Some(method)) = (valid_id.clone(), valid_method.clone()) {
            let params = map.remove("params").unwrap_or(Value::Null);
            return Ok(Self::Request(RpcRequest {
                jsonrpc,
                id,
                method,
                params,
            }));
        }
        if let Some(id) = valid_id
            && map.contains_key("result") != map.contains_key("error")
        {
            if let Some(error_val) = map.get("error") {
                if let Ok(error) = serde_json::from_value::<RpcError>(error_val.clone()) {
                    return Ok(Self::Response(RpcResponse {
                        jsonrpc,
                        id,
                        result: None,
                        error: Some(error),
                    }));
                }
            } else {
                let result = map.remove("result");
                return Ok(Self::Response(RpcResponse {
                    jsonrpc,
                    id,
                    result,
                    error: None,
                }));
            }
        }
        if let Some(method) = valid_method {
            let params = map.remove("params").unwrap_or(Value::Null);
            return Ok(Self::Notification(RpcNotification {
                jsonrpc,
                method,
                params,
            }));
        }
        Err(serde::de::Error::custom(
            "JSON-RPC message did not match request, response, or notification",
        ))
    }
}

impl RpcMessage {
    pub fn request(id: impl Into<RpcId>, method: impl Into<String>, params: Value) -> Self {
        Self::Request(RpcRequest::new(id, method, params))
    }

    pub fn notification(method: impl Into<String>, params: Value) -> Self {
        Self::Notification(RpcNotification::new(method, params))
    }

    pub fn result(id: impl Into<RpcId>, result: Value) -> Self {
        Self::Response(RpcResponse::result(id, result))
    }

    pub fn error(id: impl Into<RpcId>, error: RpcError) -> Self {
        Self::Response(RpcResponse::error(id, error))
    }

    pub fn jsonrpc(&self) -> &str {
        match self {
            Self::Request(request) => &request.jsonrpc,
            Self::Response(response) => &response.jsonrpc,
            Self::Notification(notification) => &notification.jsonrpc,
        }
    }

    pub fn id(&self) -> Option<&RpcId> {
        match self {
            Self::Request(request) => Some(&request.id),
            Self::Response(response) => Some(&response.id),
            Self::Notification(_) => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HttpFetchParams {
    pub method: String,
    pub url: String,
    pub headers: BTreeMap<String, String>,
    pub body: Option<String>,
    pub timeout_ms: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HttpFetchResult {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub body: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OAuthAuthorizeParams {
    pub provider: String,
    pub auth_url: String,
    pub token_url: String,
    pub client_id: String,
    pub scopes: Vec<String>,
    pub extra_params: BTreeMap<String, String>,
    pub redirect_ports: Vec<u16>,
    pub callback_path: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OAuthTokenParams {
    pub provider: String,
    pub force_refresh: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OAuthDeleteParams {
    pub provider: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OAuthTokenResult {
    pub access_token: String,
    pub expires_at_unix: i64,
    pub scope: String,
    pub token_type: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SecretsGetParams {
    pub key: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SecretsSetParams {
    pub key: String,
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SecretsDeleteParams {
    pub key: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OptionalValueResult {
    pub value: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CacheGetParams {
    pub key: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CacheSetParams {
    pub key: String,
    pub value: String,
    pub ttl_secs: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CacheDeleteParams {
    pub key: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OpenUriParams {
    pub uri: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipboardCopyParams {
    pub text: String,
    pub conceal: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipboardPasteParams {
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HudShowParams {
    pub title: String,
    pub body: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct IndexEntry {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub keywords: Vec<String>,
    pub icon: Option<IconRef>,
    pub action: ActionKind,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct IndexReplaceParams {
    pub entries: Vec<IndexEntry>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct IndexReplaceResult {
    pub count: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FsReadTextParams {
    pub path: String,
    pub max_bytes: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FsReadTextResult {
    pub content: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FsListDirParams {
    pub path: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FsDirEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    /// Entry size in bytes as reported by the filesystem (meaningless for
    /// directories; 0 when unavailable).
    pub len: u64,
    /// Creation time as unix seconds (0 when the platform cannot provide it,
    /// for example most Linux filesystems).
    pub created_unix: u64,
    /// Modification time as unix seconds (0 when unavailable).
    pub modified_unix: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FsListDirResult {
    pub entries: Vec<FsDirEntry>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OkResult {
    pub ok: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InitializeParams {
    pub protocol_version: u32,
    pub host_version: String,
    pub platform: String,
    pub capabilities: Vec<String>,
    pub preferences: BTreeMap<String, Value>,
    pub plugin_dir: String,
    pub cache_dir: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct InitializeResult {
    pub protocol_version: u32,
    pub capabilities: Vec<String>,
}

impl Default for InitializeResult {
    fn default() -> Self {
        Self {
            protocol_version: crate::PROTOCOL_VERSION,
            capabilities: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CommandOpenParams {
    pub command_id: String,
    pub query: String,
    pub arguments: Value,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CommandNoViewParams {
    pub command_id: String,
    pub arguments: Value,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CommandOutcome {
    pub toast: Option<Toast>,
    pub close_overlay: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CommandIndexSyncParams {
    pub command_id: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct IndexSyncResult {
    pub count: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LoadMoreParams {
    pub command_id: String,
    pub view_id: String,
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RegistryReadParams {
    pub key: String,
    pub value_name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchChangedParams {
    pub command_id: String,
    pub view_id: String,
    pub query: String,
    pub filter_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SelectionChangedParams {
    pub command_id: String,
    pub view_id: String,
    pub item_id: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ActionInvokedParams {
    pub command_id: String,
    pub view_id: String,
    pub item_id: String,
    pub action_id: String,
    pub payload: Value,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FormSubmittedParams {
    pub command_id: String,
    pub view_id: String,
    pub values: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NavPoppedParams {
    pub command_id: String,
    pub popped_view_id: String,
    pub active_view_id: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReopenedParams {
    pub command_id: String,
    pub active_view_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FramingError {
    Serialize(String),
    Deserialize(String),
    TooLarge { len: usize, max: usize },
    EmbeddedNewline,
    EmptyLine,
    InvalidJsonRpc,
}

impl fmt::Display for FramingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Serialize(message) => {
                write!(f, "failed to serialize JSON-RPC message: {message}")
            }
            Self::Deserialize(message) => {
                write!(f, "failed to deserialize JSON-RPC message: {message}")
            }
            Self::TooLarge { len, max } => {
                write!(f, "message size {len} bytes exceeds maximum {max} bytes")
            }
            Self::EmbeddedNewline => write!(f, "message contains an embedded newline"),
            Self::EmptyLine => write!(f, "message line is empty"),
            Self::InvalidJsonRpc => {
                write!(f, "invalid or missing JSON-RPC version; expected \"2.0\"")
            }
        }
    }
}

impl std::error::Error for FramingError {}

fn finish_encoded_line(buf: &mut Vec<u8>) -> Result<(), FramingError> {
    if buf.contains(&b'\n') || buf.contains(&b'\r') {
        return Err(FramingError::EmbeddedNewline);
    }
    if buf.len() > MAX_MESSAGE_BYTES {
        return Err(FramingError::TooLarge {
            len: buf.len(),
            max: MAX_MESSAGE_BYTES,
        });
    }
    buf.push(b'\n');
    Ok(())
}

/// Serialize `message` directly into a reusable byte buffer with trailing `\n`.
pub fn encode_line_into(message: &RpcMessage, buf: &mut Vec<u8>) -> Result<(), FramingError> {
    buf.clear();
    serde_json::to_writer(&mut *buf, message)
        .map_err(|error| FramingError::Serialize(error.to_string()))?;
    finish_encoded_line(buf)
}

/// Serialize a notification directly from a typed payload without building a `Value` DOM.
pub fn encode_notification_into<T: Serialize>(
    method: &str,
    params: &T,
    buf: &mut Vec<u8>,
) -> Result<(), FramingError> {
    #[derive(Serialize)]
    struct BorrowedNotification<'a, P> {
        jsonrpc: &'static str,
        method: &'a str,
        params: &'a P,
    }
    buf.clear();
    serde_json::to_writer(
        &mut *buf,
        &BorrowedNotification {
            jsonrpc: JSONRPC_VERSION,
            method,
            params,
        },
    )
    .map_err(|error| FramingError::Serialize(error.to_string()))?;
    finish_encoded_line(buf)
}

pub fn encode_line(message: &RpcMessage) -> Result<String, FramingError> {
    let mut buf = Vec::new();
    encode_line_into(message, &mut buf)?;
    String::from_utf8(buf).map_err(|error| FramingError::Serialize(error.to_string()))
}

pub fn decode_line(line: &str) -> Result<RpcMessage, FramingError> {
    let mut content = line;
    if let Some(stripped) = content.strip_suffix('\n') {
        content = stripped;
    }
    if let Some(stripped) = content.strip_suffix('\r') {
        content = stripped;
    }
    if content.is_empty() {
        return Err(FramingError::EmptyLine);
    }
    if content.contains('\n') || content.contains('\r') {
        return Err(FramingError::EmbeddedNewline);
    }
    if content.len() > MAX_MESSAGE_BYTES {
        return Err(FramingError::TooLarge {
            len: content.len(),
            max: MAX_MESSAGE_BYTES,
        });
    }
    let message: RpcMessage = serde_json::from_str(content)
        .map_err(|error| FramingError::Deserialize(error.to_string()))?;
    if message.jsonrpc() != JSONRPC_VERSION {
        return Err(FramingError::InvalidJsonRpc);
    }
    Ok(message)
}

#[derive(Debug)]
pub enum ReadFrameError {
    Io(std::io::Error),
    Framing(FramingError),
}

impl fmt::Display for ReadFrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "I/O error while reading frame: {error}"),
            Self::Framing(error) => write!(f, "framing error: {error}"),
        }
    }
}

impl std::error::Error for ReadFrameError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Framing(error) => Some(error),
        }
    }
}

impl From<std::io::Error> for ReadFrameError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<FramingError> for ReadFrameError {
    fn from(error: FramingError) -> Self {
        Self::Framing(error)
    }
}

/// Read one framed JSON-RPC message using a reusable byte buffer.
pub fn read_framed_line_into<R: BufRead>(
    reader: &mut R,
    buf: &mut Vec<u8>,
) -> Result<Option<RpcMessage>, ReadFrameError> {
    buf.clear();
    let n = std::io::Read::take(reader, (MAX_MESSAGE_BYTES + 2) as u64).read_until(b'\n', buf)?;
    if n == 0 {
        return Ok(None);
    }
    if !buf.ends_with(b"\n") && buf.len() > MAX_MESSAGE_BYTES {
        return Err(ReadFrameError::Framing(FramingError::TooLarge {
            len: buf.len(),
            max: MAX_MESSAGE_BYTES,
        }));
    }
    let text = std::str::from_utf8(buf)
        .map_err(|error| ReadFrameError::Framing(FramingError::Deserialize(error.to_string())))?;
    decode_line(text).map(Some).map_err(ReadFrameError::Framing)
}

pub fn read_framed_line<R: BufRead>(reader: &mut R) -> Result<Option<RpcMessage>, ReadFrameError> {
    let mut buf = Vec::new();
    read_framed_line_into(reader, &mut buf)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use serde_json::json;

    use super::*;

    fn round_trip_message(message: &RpcMessage) {
        let encoded = encode_line(message).unwrap();
        assert!(encoded.ends_with('\n'));
        assert_eq!(encoded.matches('\n').count(), 1);
        let decoded = decode_line(&encoded).unwrap();
        assert_eq!(&decoded, message);
    }

    #[test]
    fn round_trips_request_response_and_notification() {
        let request = RpcMessage::request(
            1,
            methods::COMMAND_OPEN,
            json!({"command_id": "search", "query": "hello", "arguments": null}),
        );
        round_trip_message(&request);
        let value = serde_json::to_value(&request).unwrap();
        assert_eq!(value["jsonrpc"], "2.0");
        assert_eq!(value["id"], 1);
        assert_eq!(value["method"], "command.open");
        let decoded: RpcMessage = serde_json::from_value(value).unwrap();
        assert_eq!(decoded, request);

        let result_response = RpcMessage::Response(RpcResponse::result(
            "p-1",
            json!({"status": 200, "body": "ok"}),
        ));
        round_trip_message(&result_response);
        let value = serde_json::to_value(&result_response).unwrap();
        assert_eq!(value["id"], "p-1");
        assert!(value.get("result").is_some());
        assert!(value.get("error").is_none());
        let decoded: RpcMessage = serde_json::from_value(value).unwrap();
        assert_eq!(decoded, result_response);

        let error_response = RpcMessage::Response(RpcResponse::error(
            2,
            RpcError::new(ERR_INVALID_PARAMS, "bad params").with_data(json!({"field": "query"})),
        ));
        round_trip_message(&error_response);
        let value = serde_json::to_value(&error_response).unwrap();
        assert_eq!(value["error"]["code"], ERR_INVALID_PARAMS);
        assert_eq!(value["error"]["data"]["field"], "query");
        assert!(value.get("result").is_none());
        let decoded: RpcMessage = serde_json::from_value(value).unwrap();
        assert_eq!(decoded, error_response);

        let notification = RpcMessage::notification(
            methods::UI_RENDER,
            json!({"nav": "replace", "view": null, "toast": null}),
        );
        round_trip_message(&notification);
        let value = serde_json::to_value(&notification).unwrap();
        assert_eq!(value["jsonrpc"], "2.0");
        assert!(value.get("id").is_none());
        assert_eq!(value["method"], "ui.render");
        let decoded: RpcMessage = serde_json::from_value(value).unwrap();
        assert_eq!(decoded, notification);
    }

    #[test]
    fn distinguishes_integer_and_string_rpc_ids() {
        assert_eq!(serde_json::to_string(&RpcId::Int(42)).unwrap(), "42");
        assert_eq!(
            serde_json::to_string(&RpcId::Str("p-1".into())).unwrap(),
            "\"p-1\""
        );
        let int_id: RpcId = serde_json::from_str("42").unwrap();
        let str_id: RpcId = serde_json::from_str("\"p-1\"").unwrap();
        assert_eq!(int_id, RpcId::Int(42));
        assert_eq!(str_id, RpcId::Str("p-1".into()));

        let int_request: RpcMessage =
            serde_json::from_str(r#"{"jsonrpc":"2.0","id":1,"method":"shutdown"}"#).unwrap();
        assert!(matches!(
            int_request,
            RpcMessage::Request(RpcRequest {
                id: RpcId::Int(1),
                ..
            })
        ));

        let str_response: RpcMessage =
            serde_json::from_str(r#"{"jsonrpc":"2.0","id":"p-1","result":{}}"#).unwrap();
        assert!(matches!(
            str_response,
            RpcMessage::Response(RpcResponse {
                id: RpcId::Str(_),
                ..
            })
        ));
    }

    #[test]
    fn tolerates_unknown_fields_and_missing_optional_params() {
        let request_json = r#"{
            "jsonrpc": "2.0",
            "id": 7,
            "method": "event.search_changed",
            "params": {"command_id": "search", "extra_param": true},
            "future_envelope_field": {"nested": 1}
        }"#;
        let message: RpcMessage = serde_json::from_str(request_json).unwrap();
        let RpcMessage::Request(request) = message else {
            panic!("expected request");
        };
        assert_eq!(request.id, RpcId::Int(7));
        assert_eq!(request.method, methods::EVENT_SEARCH_CHANGED);
        let params: SearchChangedParams = serde_json::from_value(request.params).unwrap();
        assert_eq!(params.command_id, "search");
        assert_eq!(params.query, "");

        let notification_json = r#"{
            "jsonrpc": "2.0",
            "method": "ui.render",
            "future_field": 1
        }"#;
        let message: RpcMessage = serde_json::from_str(notification_json).unwrap();
        assert!(matches!(message, RpcMessage::Notification(_)));

        let response_json = r#"{
            "jsonrpc": "2.0",
            "id": 3,
            "result": {"status": 200},
            "future_response_field": "ok"
        }"#;
        let message: RpcMessage = serde_json::from_str(response_json).unwrap();
        assert!(matches!(message, RpcMessage::Response(_)));
    }

    #[test]
    fn framing_round_trip_tolerates_crlf() {
        let message = RpcMessage::request(
            1,
            methods::INITIALIZE,
            json!({"protocol_version": 1, "platform": "windows"}),
        );
        let encoded = encode_line(&message).unwrap();
        let payload = encoded.strip_suffix('\n').unwrap();
        let decoded = decode_line(&format!("{payload}\r\n")).unwrap();
        assert_eq!(decoded, message);
    }

    #[test]
    fn framing_rejects_empty_lines() {
        assert_eq!(decode_line(""), Err(FramingError::EmptyLine));
        assert_eq!(decode_line("\n"), Err(FramingError::EmptyLine));
        assert_eq!(decode_line("\r\n"), Err(FramingError::EmptyLine));
    }

    #[test]
    fn framing_rejects_embedded_newlines() {
        assert_eq!(
            decode_line("{\"jsonrpc\":\"2.0\",\n\"id\":1}"),
            Err(FramingError::EmbeddedNewline)
        );
        assert_eq!(
            decode_line("{\"jsonrpc\":\"2.0\",\"id\":1}\n\n"),
            Err(FramingError::EmbeddedNewline)
        );
        assert_eq!(
            decode_line("{\"jsonrpc\":\"2.0\",\"id\":1}\r{}"),
            Err(FramingError::EmbeddedNewline)
        );
    }

    #[test]
    fn escaped_newlines_inside_json_strings_round_trip() {
        let message = RpcMessage::notification(
            methods::UI_RENDER,
            json!({"title": "line one\nline two\r\nline three"}),
        );
        let encoded = encode_line(&message).unwrap();
        assert_eq!(encoded.matches('\n').count(), 1);
        assert!(!encoded.contains('\r'));
        assert_eq!(decode_line(&encoded).unwrap(), message);
    }

    #[test]
    fn framing_enforces_max_message_size() {
        let huge = "a".repeat(MAX_MESSAGE_BYTES + 1);
        let message = RpcMessage::request(1, methods::COMMAND_OPEN, json!({"query": huge}));
        let encode_error = encode_line(&message).unwrap_err();
        match encode_error {
            FramingError::TooLarge { len, max } => {
                assert!(len > MAX_MESSAGE_BYTES);
                assert_eq!(max, MAX_MESSAGE_BYTES);
            }
            other => panic!("expected TooLarge, got {other:?}"),
        }

        let huge_line = "a".repeat(MAX_MESSAGE_BYTES + 1);
        let decode_error = decode_line(&huge_line).unwrap_err();
        match decode_error {
            FramingError::TooLarge { len, max } => {
                assert_eq!(len, MAX_MESSAGE_BYTES + 1);
                assert_eq!(max, MAX_MESSAGE_BYTES);
            }
            other => panic!("expected TooLarge, got {other:?}"),
        }
    }

    #[test]
    fn read_framed_line_reads_normal_stream_until_eof() {
        let first = RpcMessage::request(
            1,
            methods::COMMAND_OPEN,
            json!({"command_id": "search", "query": "hello"}),
        );
        let second =
            RpcMessage::notification(methods::UI_RENDER, json!({"nav": "replace", "view": null}));
        let mut input = encode_line(&first).unwrap().into_bytes();
        input.extend_from_slice(encode_line(&second).unwrap().as_bytes());
        let mut reader = Cursor::new(input);
        assert_eq!(read_framed_line(&mut reader).unwrap(), Some(first));
        assert_eq!(read_framed_line(&mut reader).unwrap(), Some(second));
        assert_eq!(read_framed_line(&mut reader).unwrap(), None);
    }

    #[test]
    fn read_framed_line_empty_stream_returns_none() {
        let mut reader = Cursor::new(Vec::new());
        assert_eq!(read_framed_line(&mut reader).unwrap(), None);
    }

    #[test]
    fn read_framed_line_accepts_exact_max_payload_with_crlf() {
        let prefix = r#"{"jsonrpc":"2.0","id":1,"method":"ping","params":{"pad":""}}"#;
        let pad_len = MAX_MESSAGE_BYTES - prefix.len();
        let payload = format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"ping","params":{{"pad":"{}"}}}}"#,
            "a".repeat(pad_len)
        );
        assert_eq!(payload.len(), MAX_MESSAGE_BYTES);
        let mut line = payload.into_bytes();
        line.extend_from_slice(b"\r\n");
        assert_eq!(line.len(), MAX_MESSAGE_BYTES + 2);

        let mut reader = Cursor::new(line);
        let message = read_framed_line(&mut reader)
            .unwrap()
            .expect("message at exact size limit");
        let RpcMessage::Request(request) = message else {
            panic!("expected request");
        };
        assert_eq!(request.id, RpcId::Int(1));
        assert_eq!(request.method, "ping");
        let pad = request.params["pad"].as_str().unwrap();
        assert_eq!(pad.len(), pad_len);
        assert_eq!(read_framed_line(&mut reader).unwrap(), None);
    }

    #[test]
    fn read_framed_line_caps_oversized_unterminated_stream() {
        let input_len = MAX_MESSAGE_BYTES + 100;
        let mut reader = Cursor::new(vec![b'a'; input_len]);
        let error = read_framed_line(&mut reader).unwrap_err();
        match error {
            ReadFrameError::Framing(FramingError::TooLarge { len, max }) => {
                assert_eq!(len, MAX_MESSAGE_BYTES + 2);
                assert_eq!(max, MAX_MESSAGE_BYTES);
            }
            other => panic!("expected TooLarge framing error, got {other}"),
        }
        assert_eq!(reader.position(), (MAX_MESSAGE_BYTES + 2) as u64);
        let remaining = reader.get_ref().len() - reader.position() as usize;
        assert_eq!(remaining, input_len - (MAX_MESSAGE_BYTES + 2));
    }

    #[test]
    fn read_framed_line_rejects_invalid_utf8() {
        let mut reader = Cursor::new(vec![0xff, b'\n']);
        let error = read_framed_line(&mut reader).unwrap_err();
        assert!(matches!(
            error,
            ReadFrameError::Framing(FramingError::Deserialize(_))
        ));
    }

    #[test]
    fn framing_rejects_invalid_jsonrpc_version() {
        let error = decode_line(r#"{"jsonrpc":"1.0","id":1,"method":"shutdown"}"#).unwrap_err();
        assert_eq!(error, FramingError::InvalidJsonRpc);

        let error =
            decode_line(r#"{"jsonrpc":"2.1","method":"ui.render","params":{}}"#).unwrap_err();
        assert_eq!(error, FramingError::InvalidJsonRpc);
    }

    #[test]
    fn oauth_authorize_and_delete_params_are_backwards_compatible() {
        let legacy: OAuthAuthorizeParams = serde_json::from_str(
            r#"{"provider":"spotify","auth_url":"https://accounts.spotify.com/authorize","token_url":"https://accounts.spotify.com/api/token","client_id":"cid"}"#,
        )
        .unwrap();
        assert!(legacy.redirect_ports.is_empty());
        assert_eq!(legacy.callback_path, None);

        let full = OAuthAuthorizeParams {
            provider: "spotify".into(),
            redirect_ports: vec![43821, 43822],
            callback_path: Some("/spotify/callback".into()),
            ..legacy
        };
        let encoded = serde_json::to_string(&full).unwrap();
        let decoded: OAuthAuthorizeParams = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, full);

        let del = OAuthDeleteParams {
            provider: "spotify".into(),
        };
        let del_decoded: OAuthDeleteParams =
            serde_json::from_str(&serde_json::to_string(&del).unwrap()).unwrap();
        assert_eq!(del_decoded, del);
    }

    #[test]
    fn regression_responses_require_exactly_one_result_or_error() {
        assert!(serde_json::from_str::<RpcResponse>(r#"{"jsonrpc":"2.0","id":1}"#).is_err());
        assert!(
            serde_json::from_str::<RpcResponse>(
                r#"{"jsonrpc":"2.0","id":1,"result":null,"error":{"code":-1,"message":"x"}}"#
            )
            .is_err()
        );
        let null_result: RpcResponse =
            serde_json::from_str(r#"{"jsonrpc":"2.0","id":1,"result":null}"#).unwrap();
        assert_eq!(null_result.result, Some(Value::Null));

        // Matches previous untagged fallback behavior when extra malformed fields exist.
        assert!(matches!(
            decode_line(r#"{"jsonrpc":"2.0","method":"event.search_changed","id":null}"#).unwrap(),
            RpcMessage::Notification(n) if n.method == "event.search_changed"
        ));
        assert!(matches!(
            decode_line(r#"{"jsonrpc":"2.0","id":1,"result":{},"method":null}"#).unwrap(),
            RpcMessage::Response(r) if r.id == RpcId::Int(1)
        ));
    }

    #[test]
    fn reopened_params_round_trip_and_default() {
        assert_eq!(methods::EVENT_REOPENED, "event.reopened");
        let params = ReopenedParams {
            command_id: "library".into(),
            active_view_id: "playlist-42".into(),
        };
        let encoded = serde_json::to_string(&params).unwrap();
        let decoded: ReopenedParams = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, params);

        let defaulted: ReopenedParams = serde_json::from_str(r#"{"extra":true}"#).unwrap();
        assert_eq!(defaulted, ReopenedParams::default());
    }
}
