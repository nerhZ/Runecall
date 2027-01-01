use std::collections::VecDeque;
use std::fs;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

use runecall_plugin_proto::manifest::{
    CommandMode, CommandSpec, ExecutableSpec, PermissionsSpec, PluginManifest, PreferenceKind,
    PreferenceSpec,
};
use runecall_plugin_proto::rpc::IndexEntry;
use runecall_plugin_proto::ui::{ActionKind, ListView, View};
use runecall_plugin_sdk::builders::{ListItemBuilder, ListViewBuilder, RenderFrameBuilder};
use runecall_plugin_sdk::{HostClient, Plugin as SdkPlugin, SdkError, run_io};
use serde_json::json;

use super::*;
use crate::plugins::PluginPaths;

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

impl std::io::Read for ChannelReader {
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
            *slot = state.data.pop_front().expect("non-empty queue");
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

struct TestServices {
    ui_renders: Mutex<Vec<(String, RenderFrame)>>,
    index_counts: Mutex<Vec<(String, usize)>>,
    open_uri_calls: Mutex<Vec<String>>,
    oauth_authorize_calls: Mutex<usize>,
    oauth_token_calls: Mutex<usize>,
    now: u64,
}

impl TestServices {
    fn new(now: u64) -> Self {
        Self {
            ui_renders: Mutex::new(Vec::new()),
            index_counts: Mutex::new(Vec::new()),
            open_uri_calls: Mutex::new(Vec::new()),
            oauth_authorize_calls: Mutex::new(0),
            oauth_token_calls: Mutex::new(0),
            now,
        }
    }
}

impl PluginHostServices for TestServices {
    fn http_fetch(&self, _params: &HttpFetchParams) -> Result<HttpFetchResult, String> {
        Err("network fetch should not have been called".to_owned())
    }

    fn oauth_authorize(
        &self,
        _plugin_id: &str,
        _params: &OAuthAuthorizeParams,
    ) -> Result<OAuthTokenResult, String> {
        *self.oauth_authorize_calls.lock().unwrap() += 1;
        Err("oauth should not have been called".to_owned())
    }

    fn oauth_token(
        &self,
        _plugin_id: &str,
        _params: &OAuthTokenParams,
    ) -> Result<Option<OAuthTokenResult>, String> {
        *self.oauth_token_calls.lock().unwrap() += 1;
        Err("oauth should not have been called".to_owned())
    }

    fn open_uri(&self, uri: &str) -> Result<(), String> {
        self.open_uri_calls.lock().unwrap().push(uri.to_owned());
        Ok(())
    }

    fn clipboard_copy(&self, _text: &str, _conceal: bool) -> Result<(), String> {
        Ok(())
    }

    fn clipboard_paste(&self, _text: &str) -> Result<(), String> {
        Ok(())
    }

    fn clipboard_read(&self) -> Result<Option<String>, String> {
        Ok(None)
    }

    fn hud_show(&self, _title: &str, _body: &str) -> Result<(), String> {
        Ok(())
    }

    fn registry_read(&self, _key: &str, _value_name: &str) -> Result<Option<String>, String> {
        Ok(None)
    }

    fn on_ui_render(&self, plugin_id: &str, frame: RenderFrame) {
        self.ui_renders
            .lock()
            .unwrap()
            .push((plugin_id.to_owned(), frame));
    }

    fn on_index_replaced(&self, plugin_id: &str, entries: Vec<IndexEntry>) {
        self.index_counts
            .lock()
            .unwrap()
            .push((plugin_id.to_owned(), entries.len()));
    }

    fn fs_vars(&self) -> HashMap<String, PathBuf> {
        HashMap::new()
    }

    fn now_unix(&self) -> u64 {
        self.now
    }
}

#[derive(Default)]
struct PluginState {
    shutdown: bool,
    cache_value: Option<String>,
    secret_value: Option<String>,
    denied_http_code: Option<i32>,
    denied_uri_code: Option<i32>,
}

struct IntegrationPlugin {
    state: Arc<Mutex<PluginState>>,
}

impl SdkPlugin for IntegrationPlugin {
    fn initialize(
        &mut self,
        params: InitializeParams,
        _host: &mut HostClient<'_>,
    ) -> Result<InitializeResult, SdkError> {
        assert_eq!(params.protocol_version, PROTOCOL_VERSION);
        assert!(
            params
                .capabilities
                .iter()
                .any(|cap| cap == "client_filtering")
        );
        Ok(InitializeResult {
            protocol_version: PROTOCOL_VERSION,
            capabilities: vec!["list".into(), "grid".into()],
        })
    }

    fn open_command(
        &mut self,
        params: CommandOpenParams,
        host: &mut HostClient<'_>,
    ) -> Result<RenderFrame, SdkError> {
        host.cache_set("cache-key", "cache-value", 60)?;
        let cache_value = host.cache_get("cache-key")?;
        host.secrets_set("secret-key", "secret-value")?;
        let secret_value = host.secrets_get("secret-key")?;
        let loading = RenderFrame::replace(ListView::new("list", "Loading").loading(true));
        host.emit_render(&loading)?;
        let denied_http_code = match host.http_fetch(HttpFetchParams {
            method: "GET".into(),
            url: "https://evil.example.com/data".into(),
            ..HttpFetchParams::default()
        }) {
            Ok(_) => None,
            Err(SdkError::Rpc(error)) => Some(error.code),
            Err(_) => Some(i32::MIN),
        };
        let denied_uri_code = match host.open_uri("evil://scheme") {
            Ok(_) => None,
            Err(SdkError::Rpc(error)) => Some(error.code),
            Err(_) => Some(i32::MIN),
        };
        let mut state = self.state.lock().unwrap();
        state.cache_value = cache_value;
        state.secret_value = secret_value;
        state.denied_http_code = denied_http_code;
        state.denied_uri_code = denied_uri_code;
        Ok(RenderFrame::replace(
            ListView::new("list", format!("Opened {}", params.command_id)).item(
                runecall_plugin_sdk::builders::ListItem::new("item-1", "Item"),
            ),
        ))
    }

    fn search_changed(
        &mut self,
        params: SearchChangedParams,
        _host: &mut HostClient<'_>,
    ) -> Result<RenderFrame, SdkError> {
        Ok(RenderFrame::replace(ListView::new(
            params.view_id,
            format!("Search: {}", params.query),
        )))
    }

    fn load_more(
        &mut self,
        params: LoadMoreParams,
        _host: &mut HostClient<'_>,
    ) -> Result<RenderFrame, SdkError> {
        Ok(RenderFrame::replace(
            ListView::new(params.view_id, "More").pagination(true, Some("next-cursor".into())),
        ))
    }

    fn sync_index(
        &mut self,
        _params: CommandIndexSyncParams,
        host: &mut HostClient<'_>,
    ) -> Result<IndexSyncResult, SdkError> {
        let count = host.index_replace([IndexEntry {
            id: "indexed".into(),
            title: "Indexed".into(),
            subtitle: None,
            keywords: vec!["plugin".into()],
            icon: None,
            action: ActionKind::Pop,
        }])?;
        Ok(IndexSyncResult { count })
    }

    fn shutdown(&mut self, _host: &mut HostClient<'_>) -> Result<(), SdkError> {
        self.state.lock().unwrap().shutdown = true;
        Ok(())
    }
}

fn discovered_plugin(dir: &Path) -> DiscoveredPlugin {
    DiscoveredPlugin {
        manifest: PluginManifest {
            id: "integration-plugin".into(),
            name: "Integration".into(),
            version: "0.1.0".into(),
            protocol: PROTOCOL_VERSION,
            description: "Integration test plugin".into(),
            author: "Tester".into(),
            homepage: None,
            icon: None,
            executable: ExecutableSpec::Single("plugin.exe".into()),
            commands: vec![CommandSpec {
                id: "run".into(),
                title: "Run".into(),
                subtitle: None,
                mode: CommandMode::View,
                keyword: None,
                keywords: Vec::new(),
                placeholder: None,
                icon: None,
                default_hotkey: None,
            }],
            preferences: Vec::new(),
            permissions: PermissionsSpec {
                network: vec!["api.example.com".into()],
                oauth: vec!["provider".into()],
                open_uri: vec!["steam".into()],
                clipboard: true,
                ..PermissionsSpec::default()
            },
            keep_loaded: false,
            launch_on_startup: false,
        },
        plugin_dir: dir.to_path_buf(),
        executable_path: dir.join("plugin.exe"),
        is_dev: false,
    }
}

fn test_paths(dir: &Path) -> PluginPaths {
    PluginPaths {
        plugins_dir: dir.join("plugins"),
        cache_dir: dir.join("plugin-cache"),
        secrets_dir: dir.join("plugin-secrets"),
        index_dir: dir.join("plugin-index"),
        prefs_dir: dir.join("plugin-prefs"),
    }
}

fn empty_session(dir: &Path, paths: PluginPaths) -> PluginSession {
    PluginSession::from_transport(
        discovered_plugin(dir),
        paths,
        Box::new(std::io::Cursor::new(Vec::<u8>::new())),
        Box::new(Vec::<u8>::new()),
        None,
    )
}

fn oauth_authorize_request(id: i64, auth_url: &str, token_url: &str) -> RpcRequest {
    let params = OAuthAuthorizeParams {
        provider: "provider".into(),
        auth_url: auth_url.into(),
        token_url: token_url.into(),
        client_id: "client".into(),
        scopes: Vec::new(),
        extra_params: std::collections::BTreeMap::new(),
        redirect_ports: Vec::new(),
        callback_path: None,
    };
    RpcRequest::new(
        id,
        methods::HOST_OAUTH_AUTHORIZE,
        serde_json::to_value(params).unwrap(),
    )
}

#[test]
fn oauth_urls_are_enforced_against_network_allowlist() {
    let dir = tempfile::tempdir().unwrap();
    let paths = test_paths(dir.path());
    let services = TestServices::new(100);
    let session = empty_session(dir.path(), paths.clone());

    let bad_auth = session.handle_host_request(
        oauth_authorize_request(
            1,
            "https://evil.example.com/authorize",
            "https://api.example.com/token",
        ),
        &services,
    );
    assert_eq!(
        bad_auth.error.expect("auth_url should be denied").code,
        ERR_PERMISSION_DENIED
    );

    let bad_token = session.handle_host_request(
        oauth_authorize_request(
            2,
            "https://api.example.com/authorize",
            "https://evil.example.com/token",
        ),
        &services,
    );
    assert_eq!(
        bad_token.error.expect("token_url should be denied").code,
        ERR_PERMISSION_DENIED
    );
    assert_eq!(*services.oauth_authorize_calls.lock().unwrap(), 0);

    let store = PluginStore::new(paths);
    store
        .oauth_store_token(
            "integration-plugin",
            "provider",
            &crate::plugins::store::StoredOAuthToken {
                access_token: "stored".into(),
                refresh_token: Some("refresh".into()),
                expires_at_unix: 9999,
                scope: String::new(),
                token_type: "Bearer".into(),
                token_url: "https://evil.example.com/token".into(),
                client_id: "client".into(),
            },
        )
        .unwrap();
    let token_request = RpcRequest::new(
        3,
        methods::HOST_OAUTH_TOKEN,
        serde_json::to_value(OAuthTokenParams {
            provider: "provider".into(),
            force_refresh: false,
        })
        .unwrap(),
    );
    let denied_token = session.handle_host_request(token_request, &services);
    assert_eq!(
        denied_token
            .error
            .expect("stored token_url should be denied")
            .code,
        ERR_PERMISSION_DENIED
    );
    assert_eq!(*services.oauth_token_calls.lock().unwrap(), 0);
}

#[test]
fn oauth_delete_checks_permission_and_removes_stored_token() {
    struct DeletingServices {
        inner: TestServices,
        store: PluginStore,
    }

    impl PluginHostServices for DeletingServices {
        fn http_fetch(&self, params: &HttpFetchParams) -> Result<HttpFetchResult, String> {
            self.inner.http_fetch(params)
        }
        fn oauth_authorize(
            &self,
            plugin_id: &str,
            params: &OAuthAuthorizeParams,
        ) -> Result<OAuthTokenResult, String> {
            self.inner.oauth_authorize(plugin_id, params)
        }
        fn oauth_token(
            &self,
            plugin_id: &str,
            params: &OAuthTokenParams,
        ) -> Result<Option<OAuthTokenResult>, String> {
            self.inner.oauth_token(plugin_id, params)
        }
        fn oauth_delete(&self, plugin_id: &str, provider: &str) -> Result<(), String> {
            self.store.oauth_delete_token(plugin_id, provider)
        }
        fn open_uri(&self, uri: &str) -> Result<(), String> {
            self.inner.open_uri(uri)
        }
        fn clipboard_copy(&self, text: &str, conceal: bool) -> Result<(), String> {
            self.inner.clipboard_copy(text, conceal)
        }
        fn clipboard_paste(&self, text: &str) -> Result<(), String> {
            self.inner.clipboard_paste(text)
        }
        fn clipboard_read(&self) -> Result<Option<String>, String> {
            self.inner.clipboard_read()
        }
        fn hud_show(&self, title: &str, body: &str) -> Result<(), String> {
            self.inner.hud_show(title, body)
        }
        fn registry_read(&self, key: &str, value_name: &str) -> Result<Option<String>, String> {
            self.inner.registry_read(key, value_name)
        }
        fn on_ui_render(&self, plugin_id: &str, frame: RenderFrame) {
            self.inner.on_ui_render(plugin_id, frame)
        }
        fn on_index_replaced(&self, plugin_id: &str, entries: Vec<IndexEntry>) {
            self.inner.on_index_replaced(plugin_id, entries)
        }
        fn fs_vars(&self) -> HashMap<String, PathBuf> {
            self.inner.fs_vars()
        }
        fn now_unix(&self) -> u64 {
            self.inner.now_unix()
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let paths = test_paths(dir.path());
    let store = PluginStore::new(paths.clone());
    store
        .oauth_store_token(
            "integration-plugin",
            "provider",
            &crate::plugins::store::StoredOAuthToken {
                access_token: "tok".into(),
                refresh_token: Some("ref".into()),
                expires_at_unix: 9999,
                scope: String::new(),
                token_type: "Bearer".into(),
                token_url: "https://api.example.com/token".into(),
                client_id: "client".into(),
            },
        )
        .unwrap();
    let services = DeletingServices {
        inner: TestServices::new(100),
        store: store.clone(),
    };
    let session = empty_session(dir.path(), paths);

    let denied = session.handle_host_request(
        RpcRequest::new(
            1,
            methods::HOST_OAUTH_DELETE,
            serde_json::to_value(OAuthDeleteParams {
                provider: "github".into(),
            })
            .unwrap(),
        ),
        &services,
    );
    assert_eq!(
        denied
            .error
            .expect("undeclared provider should be denied")
            .code,
        ERR_PERMISSION_DENIED
    );
    assert!(
        store
            .oauth_get_token("integration-plugin", "provider")
            .unwrap()
            .is_some()
    );

    let allowed = session.handle_host_request(
        RpcRequest::new(
            2,
            methods::HOST_OAUTH_DELETE,
            serde_json::to_value(OAuthDeleteParams {
                provider: "provider".into(),
            })
            .unwrap(),
        ),
        &services,
    );
    assert!(allowed.error.is_none());
    assert!(
        store
            .oauth_get_token("integration-plugin", "provider")
            .unwrap()
            .is_none()
    );
}

#[test]
fn malformed_ui_render_notification_marks_session_broken() {
    let dir = tempfile::tempdir().unwrap();
    let paths = test_paths(dir.path());
    let services = TestServices::new(100);
    let input = b"{\"jsonrpc\":\"2.0\",\"method\":\"ui.render\",\"params\":{\"nav\":\"not-a-valid-directive\"}}\n";
    let mut session = PluginSession::from_transport(
        discovered_plugin(dir.path()),
        paths,
        Box::new(std::io::Cursor::new(input.to_vec())),
        Box::new(Vec::<u8>::new()),
        None,
    );
    let result = session.open_command(CommandOpenParams::default(), &services);
    assert!(result.is_err());
    assert!(session.is_broken());
}

#[test]
fn broken_session_is_detected_and_evicted() {
    let dir = tempfile::tempdir().unwrap();
    let paths = test_paths(dir.path());
    let services = TestServices::new(100);
    let session = empty_session(dir.path(), paths.clone());
    let mut manager = PluginManager::new(vec![discovered_plugin(dir.path())], Vec::new(), paths);
    manager.sessions.insert(
        "integration-plugin".into(),
        ManagedSession {
            session,
            last_used: Instant::now(),
        },
    );
    let result = manager.call_session("integration-plugin", &services, |session, services| {
        session.open_command(CommandOpenParams::default(), services)
    });
    assert!(result.is_err());
    assert!(manager.sessions.is_empty());
}

#[test]
fn integration_with_sdk_plugin_over_in_memory_channels() {
    let dir = tempfile::tempdir().unwrap();
    let paths = test_paths(dir.path());
    let services = TestServices::new(100);
    let state = Arc::new(Mutex::new(PluginState::default()));
    let plugin = IntegrationPlugin {
        state: Arc::clone(&state),
    };
    let to_plugin = Channel::new();
    let from_plugin = Channel::new();
    let server_to_plugin = to_plugin.clone();
    let server_from_plugin = from_plugin.clone();
    let handle = thread::spawn(move || {
        let mut plugin = plugin;
        let reader = BufReader::new(server_to_plugin.reader());
        let writer = server_from_plugin.writer();
        let result = run_io(&mut plugin, reader, writer);
        (plugin, result)
    });
    let session_reader: Box<dyn BufRead + Send> = Box::new(BufReader::new(from_plugin.reader()));
    let session_writer: Box<dyn Write + Send> = Box::new(to_plugin.writer());
    let mut session = PluginSession::from_transport(
        discovered_plugin(dir.path()),
        paths.clone(),
        session_reader,
        session_writer,
        None,
    );

    let init = session.handshake(&services).unwrap();
    assert_eq!(init.protocol_version, PROTOCOL_VERSION);
    assert_eq!(
        init.capabilities,
        vec!["list".to_string(), "grid".to_string()]
    );

    let frame = session
        .open_command(
            CommandOpenParams {
                command_id: "run".into(),
                query: String::new(),
                arguments: Value::Null,
            },
            &services,
        )
        .unwrap();
    assert_eq!(render_frame_title(&frame), Some("Opened run"));
    assert_eq!(
        services.ui_renders.lock().unwrap()[0].1.nav,
        runecall_plugin_proto::ui::NavDirective::Replace
    );
    {
        let state = state.lock().unwrap();
        assert_eq!(state.cache_value.as_deref(), Some("cache-value"));
        assert_eq!(state.secret_value.as_deref(), Some("secret-value"));
        assert_eq!(state.denied_http_code, Some(ERR_PERMISSION_DENIED));
        assert_eq!(state.denied_uri_code, Some(ERR_PERMISSION_DENIED));
    }
    assert!(services.open_uri_calls.lock().unwrap().is_empty());
    let store = PluginStore::new(paths.clone());
    assert_eq!(
        store
            .secrets_get("integration-plugin", "secret-key")
            .unwrap()
            .as_deref(),
        Some("secret-value")
    );
    assert_eq!(
        store
            .secrets_get("integration-plugin", "cache-key")
            .unwrap(),
        None
    );

    let search = session
        .search_changed(
            SearchChangedParams {
                command_id: "run".into(),
                view_id: "list".into(),
                query: "hello".into(),
                filter_id: None,
            },
            &services,
        )
        .unwrap();
    assert_eq!(render_frame_title(&search), Some("Search: hello"));

    let more = session
        .load_more(
            LoadMoreParams {
                command_id: "run".into(),
                view_id: "list".into(),
                cursor: Some("cursor".into()),
            },
            &services,
        )
        .unwrap();
    let Some(View::List(list)) = more.view else {
        panic!("expected list view");
    };
    assert!(list.has_more);
    assert_eq!(list.next_cursor.as_deref(), Some("next-cursor"));

    let sync = session
        .sync_index(
            CommandIndexSyncParams {
                command_id: "run".into(),
            },
            &services,
        )
        .unwrap();
    assert_eq!(sync.count, 1);
    assert_eq!(
        services.index_counts.lock().unwrap().as_slice(),
        &[("integration-plugin".to_string(), 1)]
    );
    assert_eq!(store.load_index("integration-plugin").unwrap().len(), 1);

    session.shutdown(&services).unwrap();
    let (plugin, result) = handle.join().unwrap();
    assert!(result.is_ok(), "plugin run_io failed: {result:?}");
    assert!(state.lock().unwrap().shutdown);
    assert_eq!(
        plugin.state.lock().unwrap().secret_value.as_deref(),
        Some("secret-value")
    );
    from_plugin.close();
    to_plugin.close();
}

#[test]
fn idle_deadline_and_graceful_reap_remove_expired_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let paths = test_paths(dir.path());
    let services = TestServices::new(100);
    let mut manager = PluginManager::new(Vec::new(), Vec::new(), paths.clone());
    assert_eq!(manager.next_idle_deadline(), None);

    manager.idle_timeout = Duration::from_secs(10);
    manager.sessions.insert(
        "expired-plugin".into(),
        ManagedSession {
            session: empty_session(dir.path(), paths.clone()),
            last_used: Instant::now().checked_sub(Duration::from_secs(20)).unwrap(),
        },
    );
    manager.sessions.insert(
        "fresh-plugin".into(),
        ManagedSession {
            session: empty_session(dir.path(), paths),
            last_used: Instant::now().checked_sub(Duration::from_secs(3)).unwrap(),
        },
    );
    assert_eq!(manager.next_idle_deadline(), Some(Duration::ZERO));

    assert_eq!(manager.reap_idle_gracefully(&services), 1);
    assert!(!manager.sessions.contains_key("expired-plugin"));
    assert!(manager.sessions.contains_key("fresh-plugin"));
    let remaining = manager.next_idle_deadline().unwrap();
    assert!(remaining > Duration::from_secs(5));
    assert!(remaining <= Duration::from_secs(7));
}

#[test]
fn keep_loaded_session_skips_idle_reap_and_deadline_until_unpinned() {
    let dir = tempfile::tempdir().unwrap();
    let paths = test_paths(dir.path());
    let services = TestServices::new(100);
    let mut manager = PluginManager::new(Vec::new(), Vec::new(), paths.clone());
    manager.idle_timeout = Duration::from_secs(10);
    manager.set_keep_loaded("pinned-plugin", true);
    manager.sessions.insert(
        "pinned-plugin".into(),
        ManagedSession {
            session: empty_session(dir.path(), paths.clone()),
            last_used: Instant::now().checked_sub(Duration::from_secs(20)).unwrap(),
        },
    );
    manager.sessions.insert(
        "normal-plugin".into(),
        ManagedSession {
            session: empty_session(dir.path(), paths),
            last_used: Instant::now().checked_sub(Duration::from_secs(20)).unwrap(),
        },
    );

    assert_eq!(manager.next_idle_deadline(), Some(Duration::ZERO));
    assert_eq!(manager.reap_idle_gracefully(&services), 1);
    assert!(!manager.sessions.contains_key("normal-plugin"));
    assert!(manager.sessions.contains_key("pinned-plugin"));
    assert!(manager.has_sessions());
    assert_eq!(manager.session_count(), 1);
    assert_eq!(manager.next_idle_deadline(), None);
    assert_eq!(manager.reap_idle(), 0);
    assert_eq!(manager.reap_idle_gracefully(&services), 0);
    assert!(manager.has_sessions());

    // Unpinning recomputes deadline from `last_used` so an already-expired session reaps now.
    manager.set_keep_loaded("pinned-plugin", false);
    assert_eq!(manager.next_idle_deadline(), Some(Duration::ZERO));
    assert_eq!(manager.reap_idle_gracefully(&services), 1);
    assert!(!manager.has_sessions());
    assert_eq!(manager.session_count(), 0);
}

#[test]
fn broken_keep_loaded_session_is_reaped_on_idle_check() {
    let dir = tempfile::tempdir().unwrap();
    let paths = test_paths(dir.path());
    let services = TestServices::new(100);
    let mut manager = PluginManager::new(Vec::new(), Vec::new(), paths.clone());
    manager.idle_timeout = Duration::from_secs(60);
    manager.set_keep_loaded("pinned-broken", true);
    let mut session = empty_session(dir.path(), paths);
    session.broken = true;
    manager.sessions.insert(
        "pinned-broken".into(),
        ManagedSession {
            session,
            last_used: Instant::now(),
        },
    );
    assert_eq!(manager.reap_idle_gracefully(&services), 1);
    assert!(!manager.has_sessions());
}

#[test]
fn manager_reap_idle_and_shutdown_all_are_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let paths = test_paths(dir.path());
    let mut manager = PluginManager::new(Vec::new(), Vec::new(), paths);
    manager.idle_timeout = Duration::ZERO;
    assert_eq!(manager.reap_idle(), 0);
    manager.shutdown_all();
    assert!(manager.sessions.is_empty());
}

fn pref_spec(key: &str, kind: PreferenceKind, secret: bool) -> PreferenceSpec {
    PreferenceSpec {
        key: key.into(),
        title: format!("Title {key}"),
        description: None,
        kind,
        required: false,
        secret,
        default: None,
        options: Vec::new(),
    }
}

/// Schema hash binding a grant to the given preference's current manifest schema.
fn schema_hash_for(preferences: &[PreferenceSpec], key: &str) -> String {
    crate::plugins::directory_preference_schema_hash(
        preferences
            .iter()
            .find(|preference| preference.key == key)
            .expect("preference must exist"),
    )
}

fn fs_pref_session(
    dir: &Path,
    paths: PluginPaths,
    preferences: Vec<PreferenceSpec>,
    fs_read: Vec<String>,
) -> PluginSession {
    let mut plugin = discovered_plugin(dir);
    plugin.manifest.preferences = preferences;
    plugin.manifest.permissions.fs_read = fs_read;
    PluginSession::from_transport(
        plugin,
        paths,
        Box::new(std::io::Cursor::new(Vec::<u8>::new())),
        Box::new(Vec::<u8>::new()),
        None,
    )
}

fn fs_read_request(id: i64, path: &str) -> RpcRequest {
    RpcRequest::new(
        id,
        methods::HOST_FS_READ_TEXT,
        serde_json::to_value(FsReadTextParams {
            path: path.into(),
            max_bytes: 4096,
        })
        .unwrap(),
    )
}

fn fs_list_request(id: i64, path: &str) -> RpcRequest {
    RpcRequest::new(
        id,
        methods::HOST_FS_LIST_DIR,
        serde_json::to_value(FsListDirParams { path: path.into() }).unwrap(),
    )
}

fn expect_fs_denied(response: RpcResponse, context: &str) {
    assert_eq!(
        response
            .error
            .unwrap_or_else(|| panic!("{context}: expected a permission denial"))
            .code,
        ERR_PERMISSION_DENIED,
        "{context}"
    );
}

#[test]
fn fs_read_rpc_enforces_directory_preference_roots() {
    let dir = tempfile::tempdir().unwrap();
    let paths = test_paths(dir.path());
    let vault_a = dir.path().join("vault-a");
    let vault_b = dir.path().join("vault-b");
    let sibling = dir.path().join("vault-a-sibling");
    let outside = dir.path().join("outside");
    for directory in [&vault_a, &vault_b, &sibling, &outside] {
        fs::create_dir_all(directory).unwrap();
    }
    fs::write(vault_a.join("note.md"), "alpha").unwrap();
    fs::write(vault_b.join("note.md"), "beta").unwrap();
    fs::write(sibling.join("note.md"), "sibling").unwrap();
    fs::write(outside.join("secret.txt"), "no").unwrap();

    let preferences = vec![
        pref_spec("vault_path", PreferenceKind::Directory, false),
        pref_spec("vault_name", PreferenceKind::Text, false),
        pref_spec("secret_vault", PreferenceKind::Directory, true),
    ];
    let session = fs_pref_session(
        dir.path(),
        paths.clone(),
        preferences.clone(),
        vec![
            "$PREF_VAULT_PATH".to_owned(),
            "$PREF_VAULT_NAME".to_owned(),
            "$PREF_SECRET_VAULT".to_owned(),
        ],
    );
    let services = TestServices::new(100);
    let store = PluginStore::new(paths.clone());
    let plugin_id = "integration-plugin";
    let a_text = vault_a.display().to_string();
    let b_text = vault_b.display().to_string();

    // Unset preference: the variable is undefined, so the check fails closed.
    expect_fs_denied(
        session.handle_host_request(fs_read_request(1, "$PREF_VAULT_PATH/note.md"), &services),
        "unset preference",
    );

    // A stored value WITHOUT an explicit user-selection grant fails closed
    // (legacy records and defaults laundered by untouched Settings saves).
    store
        .prefs_set(plugin_id, "vault_path", json!(a_text.clone()))
        .unwrap();
    expect_fs_denied(
        session.handle_host_request(fs_read_request(2, "$PREF_VAULT_PATH/note.md"), &services),
        "stored value without grant",
    );

    // Explicit user selection (stored value + matching grant) allows reads inside.
    store
        .dir_grant_set(
            plugin_id,
            "vault_path",
            &a_text,
            &schema_hash_for(&preferences, "vault_path"),
        )
        .unwrap();
    let ok = session.handle_host_request(fs_read_request(3, "$PREF_VAULT_PATH/note.md"), &services);
    assert!(
        ok.error.is_none(),
        "read inside the selected vault failed: {:?}",
        ok.error
    );
    let content: FsReadTextResult = serde_json::from_value(ok.result.unwrap()).unwrap();
    assert_eq!(content.content, "alpha");
    let absolute = session.handle_host_request(
        fs_read_request(4, &vault_a.join("note.md").display().to_string()),
        &services,
    );
    assert!(
        absolute.error.is_none(),
        "absolute path inside vault denied"
    );

    // Outside and sibling paths are denied.
    expect_fs_denied(
        session.handle_host_request(
            fs_read_request(5, &outside.join("secret.txt").display().to_string()),
            &services,
        ),
        "outside path",
    );
    expect_fs_denied(
        session.handle_host_request(
            fs_read_request(6, &sibling.join("note.md").display().to_string()),
            &services,
        ),
        "sibling path",
    );

    // A text preference never becomes a root, even with a stored value and a grant.
    store
        .prefs_set(plugin_id, "vault_name", json!(a_text.clone()))
        .unwrap();
    store
        .dir_grant_set(
            plugin_id,
            "vault_name",
            &a_text,
            &schema_hash_for(&preferences, "vault_name"),
        )
        .unwrap();
    expect_fs_denied(
        session.handle_host_request(fs_read_request(7, "$PREF_VAULT_NAME/note.md"), &services),
        "text preference root",
    );

    // A secret directory preference never becomes a root, even with a grant.
    store
        .secret_pref_set(plugin_id, "secret_vault", &a_text)
        .unwrap();
    store
        .dir_grant_set(
            plugin_id,
            "secret_vault",
            &a_text,
            &schema_hash_for(&preferences, "secret_vault"),
        )
        .unwrap();
    expect_fs_denied(
        session.handle_host_request(fs_read_request(8, "$PREF_SECRET_VAULT/note.md"), &services),
        "secret preference root",
    );

    // Changing the stored value without updating the grant fails closed
    // (the value changed outside an explicit Settings save).
    store
        .prefs_set(plugin_id, "vault_path", json!(b_text.clone()))
        .unwrap();
    expect_fs_denied(
        session.handle_host_request(fs_read_request(9, "$PREF_VAULT_PATH/note.md"), &services),
        "grant mismatch after out-of-band value change",
    );

    // An explicit re-selection (new stored value + new grant) moves the root
    // without a restart.
    store
        .dir_grant_set(
            plugin_id,
            "vault_path",
            &b_text,
            &schema_hash_for(&preferences, "vault_path"),
        )
        .unwrap();
    let moved =
        session.handle_host_request(fs_read_request(10, "$PREF_VAULT_PATH/note.md"), &services);
    assert!(
        moved.error.is_none(),
        "read inside the new vault failed: {:?}",
        moved.error
    );
    let content: FsReadTextResult = serde_json::from_value(moved.result.unwrap()).unwrap();
    assert_eq!(content.content, "beta");
    expect_fs_denied(
        session.handle_host_request(
            fs_read_request(11, &vault_a.join("note.md").display().to_string()),
            &services,
        ),
        "old vault after preference change",
    );

    // Clearing the preference (empty value + revoked grant) fails closed again.
    store.prefs_set(plugin_id, "vault_path", json!("")).unwrap();
    store.dir_grant_delete(plugin_id, "vault_path").unwrap();
    expect_fs_denied(
        session.handle_host_request(fs_read_request(12, "$PREF_VAULT_PATH/note.md"), &services),
        "cleared preference",
    );
}

#[test]
fn fs_read_rpc_denies_undeclared_roots_and_lists_selected_directory() {
    let dir = tempfile::tempdir().unwrap();
    let paths = test_paths(dir.path());
    let vault = dir.path().join("vault");
    let outside = dir.path().join("outside");
    fs::create_dir_all(&vault).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(vault.join("note.md"), "alpha").unwrap();
    fs::write(outside.join("secret.txt"), "no").unwrap();

    let preferences = vec![pref_spec("vault_path", PreferenceKind::Directory, false)];
    let store = PluginStore::new(paths.clone());
    let vault_text = vault.display().to_string();
    store
        .prefs_set(
            "integration-plugin",
            "vault_path",
            json!(vault_text.clone()),
        )
        .unwrap();
    store
        .dir_grant_set(
            "integration-plugin",
            "vault_path",
            &vault_text,
            &schema_hash_for(&preferences, "vault_path"),
        )
        .unwrap();
    let services = TestServices::new(100);

    // No implicit grant: the variable resolves, but fs_read declares nothing.
    let session = fs_pref_session(dir.path(), paths.clone(), preferences.clone(), vec![]);
    expect_fs_denied(
        session.handle_host_request(fs_read_request(1, "$PREF_VAULT_PATH/note.md"), &services),
        "undeclared root",
    );

    // With the root declared, directory listing works inside and fails outside.
    let session = fs_pref_session(
        dir.path(),
        paths.clone(),
        preferences,
        vec!["$PREF_VAULT_PATH".to_owned()],
    );
    let listed = session.handle_host_request(fs_list_request(2, "$PREF_VAULT_PATH"), &services);
    assert!(
        listed.error.is_none(),
        "list inside the selected vault failed: {:?}",
        listed.error
    );
    let result: FsListDirResult = serde_json::from_value(listed.result.unwrap()).unwrap();
    assert!(result.entries.iter().any(|entry| entry.name == "note.md"));
    expect_fs_denied(
        session.handle_host_request(
            fs_list_request(3, &outside.display().to_string()),
            &services,
        ),
        "list outside the selected vault",
    );
}

#[test]
fn fs_list_rpc_reports_entry_size_and_timestamps() {
    let dir = tempfile::tempdir().unwrap();
    let paths = test_paths(dir.path());
    let vault = dir.path().join("vault");
    fs::create_dir_all(&vault).unwrap();
    let note = vault.join("note.md");
    fs::write(&note, "# Hello world").unwrap();
    let expected_len = fs::metadata(&note).unwrap().len();
    let expected_modified = fs::metadata(&note)
        .unwrap()
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let services = TestServices::new(100);
    let session = fs_pref_session(
        dir.path(),
        paths,
        Vec::new(),
        vec![vault.display().to_string()],
    );
    let listed =
        session.handle_host_request(fs_list_request(1, &vault.display().to_string()), &services);
    assert!(listed.error.is_none(), "list failed: {:?}", listed.error);
    let result: FsListDirResult = serde_json::from_value(listed.result.unwrap()).unwrap();
    let entry = result
        .entries
        .iter()
        .find(|entry| entry.name == "note.md")
        .expect("note.md listed");
    assert_eq!(
        entry.len, expected_len,
        "size must come from the filesystem"
    );
    assert!(!entry.is_dir);
    if expected_modified > 0 {
        assert_eq!(entry.modified_unix, expected_modified);
    }
    // created_unix is platform dependent (0 where birth time is
    // unavailable); it must never panic or fabricate a value.
    let _ = entry.created_unix;
}

#[test]
fn fs_read_rpc_schema_changes_fail_closed_without_destroying_grants() {
    let dir = tempfile::tempdir().unwrap();
    let paths = test_paths(dir.path());
    let vault = dir.path().join("vault");
    fs::create_dir_all(&vault).unwrap();
    fs::write(vault.join("note.md"), "alpha").unwrap();
    let vault_text = vault.display().to_string();
    let store = PluginStore::new(paths.clone());
    let services = TestServices::new(100);
    let plugin_id = "integration-plugin";

    let v1 = vec![pref_spec("vault_path", PreferenceKind::Directory, false)];
    store
        .prefs_set(plugin_id, "vault_path", json!(vault_text.clone()))
        .unwrap();
    store
        .dir_grant_set(
            plugin_id,
            "vault_path",
            &vault_text,
            &schema_hash_for(&v1, "vault_path"),
        )
        .unwrap();

    let read = |session: &PluginSession, id: i64| {
        session.handle_host_request(fs_read_request(id, "$PREF_VAULT_PATH/note.md"), &services)
    };
    // Models AppState::reload_plugins revoking against the on-disk manifest of an
    // approved update (the only persistent revocation path besides explicit user
    // revocation and uninstall).
    let model_reload =
        |prefs: &[PreferenceSpec]| store.revoke_stale_dir_grants(plugin_id, prefs).unwrap();

    // v1 (directory): the granted root allows reads.
    let session_v1 = fs_pref_session(
        dir.path(),
        paths.clone(),
        v1.clone(),
        vec!["$PREF_VAULT_PATH".to_owned()],
    );
    assert!(
        read(&session_v1, 1).error.is_none(),
        "v1 grant must allow reads"
    );

    // v2 (kind changed to text): the check fails closed in memory, but the grant
    // is NOT destroyed: permission checks never write to the store because the
    // session's manifest slice may be a stale snapshot.
    let v2_text = vec![pref_spec("vault_path", PreferenceKind::Text, false)];
    let session_v2 = fs_pref_session(
        dir.path(),
        paths.clone(),
        v2_text.clone(),
        vec!["$PREF_VAULT_PATH".to_owned()],
    );
    expect_fs_denied(read(&session_v2, 2), "kind changed to text");
    assert_eq!(
        store.load_dir_grants(plugin_id).unwrap().len(),
        1,
        "a permission check under a changed schema must not delete the grant"
    );

    // The approved v2 update installs and reloads: reload revokes the stale grant.
    assert!(model_reload(&v2_text));
    assert!(store.load_dir_grants(plugin_id).unwrap().is_empty());

    // v3 (back to the original directory schema): the round trip must NOT
    // reactivate the old grant; a fresh explicit selection is required.
    let session_v3 = fs_pref_session(
        dir.path(),
        paths.clone(),
        v1.clone(),
        vec!["$PREF_VAULT_PATH".to_owned()],
    );
    expect_fs_denied(
        read(&session_v3, 3),
        "directory -> text -> directory round trip across a reload",
    );

    // A fresh explicit selection under v3 grants again.
    store
        .dir_grant_set(
            plugin_id,
            "vault_path",
            &vault_text,
            &schema_hash_for(&v1, "vault_path"),
        )
        .unwrap();
    assert!(
        read(&session_v3, 4).error.is_none(),
        "fresh explicit selection must re-grant"
    );

    // Secret-flag round trip: the check denies and preserves the grant; the
    // reload under the secret schema revokes it; flipping back stays closed.
    let v2_secret = vec![pref_spec("vault_path", PreferenceKind::Directory, true)];
    let session_secret = fs_pref_session(
        dir.path(),
        paths.clone(),
        v2_secret.clone(),
        vec!["$PREF_VAULT_PATH".to_owned()],
    );
    expect_fs_denied(read(&session_secret, 5), "secret-flag change");
    assert_eq!(store.load_dir_grants(plugin_id).unwrap().len(), 1);
    assert!(model_reload(&v2_secret));
    expect_fs_denied(
        read(&session_v3, 6),
        "secret-flag round trip across a reload must not reactivate the old grant",
    );

    // A grant bound to a stale schema hash (for example recorded before a
    // default change) is denied even when the value still matches; the check
    // preserves it and the reload path revokes it.
    store
        .dir_grant_set(plugin_id, "vault_path", &vault_text, "stale-schema-hash")
        .unwrap();
    expect_fs_denied(read(&session_v3, 7), "stale schema hash");
    assert_eq!(
        store.load_dir_grants(plugin_id).unwrap().len(),
        1,
        "a check must not delete a stale-hash grant"
    );
    assert!(model_reload(&v1));
    assert!(store.load_dir_grants(plugin_id).unwrap().is_empty());

    // Round-4 L-1 regression at RPC level: a fresh grant bound to a NEWER schema
    // (M2, changed default) must survive a request carrying the OLD M1 snapshot
    // (an old queued artwork request or an old plugin session), and must still
    // authorize reads under M2.
    let m1 = vec![pref_spec("vault_path", PreferenceKind::Directory, false)];
    let mut m2_pref = pref_spec("vault_path", PreferenceKind::Directory, false);
    m2_pref.default = Some(json!("C:/new-author-default"));
    let m2 = vec![m2_pref];
    let m2_hash = schema_hash_for(&m2, "vault_path");
    store
        .dir_grant_set(plugin_id, "vault_path", &vault_text, &m2_hash)
        .unwrap();
    let session_m1 = fs_pref_session(
        dir.path(),
        paths.clone(),
        m1,
        vec!["$PREF_VAULT_PATH".to_owned()],
    );
    let session_m2 = fs_pref_session(
        dir.path(),
        paths.clone(),
        m2,
        vec!["$PREF_VAULT_PATH".to_owned()],
    );
    expect_fs_denied(read(&session_m1, 8), "stale M1 snapshot must not inject");
    assert_eq!(
        store
            .load_dir_grants(plugin_id)
            .unwrap()
            .get("vault_path")
            .map(|grant| grant.schema_hash.as_str()),
        Some(m2_hash.as_str()),
        "the fresh M2-bound grant must survive the stale M1 request"
    );
    assert!(
        read(&session_m2, 9).error.is_none(),
        "the M2-bound grant must still authorize reads under M2"
    );
}

#[test]
fn reopened_treats_method_not_found_as_none() {
    let dir = tempfile::tempdir().unwrap();
    let paths = test_paths(dir.path());
    let services = TestServices::new(100);
    let host_to_plugin = Channel::new();
    let plugin_to_host = Channel::new();
    let mut session = empty_session(dir.path(), paths);
    session.reader = Box::new(BufReader::new(Box::new(plugin_to_host.reader())));
    session.writer = Box::new(host_to_plugin.writer());

    let responder = thread::spawn(move || {
        let mut reader = BufReader::new(host_to_plugin.reader());
        let mut writer = plugin_to_host.writer();
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let req: RpcRequest = serde_json::from_str(&line).unwrap();
        assert_eq!(req.method, methods::EVENT_REOPENED);
        let resp = RpcMessage::Response(RpcResponse::error(
            req.id,
            RpcError::new(ERR_METHOD_NOT_FOUND, "unknown method: event.reopened"),
        ));
        let mut buf = Vec::new();
        encode_line_into(&resp, &mut buf).unwrap();
        writer.write_all(&buf).unwrap();
    });

    let result = session.reopened(
        ReopenedParams {
            command_id: "library".into(),
            active_view_id: "playlist-1".into(),
        },
        &services,
    );
    responder.join().unwrap();
    assert_eq!(result, Ok(None));
}
