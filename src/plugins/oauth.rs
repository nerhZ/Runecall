use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use runecall_plugin_proto::rpc::{HttpFetchParams, OAuthTokenResult};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use url::Url;

use super::http::HttpFetcher;
use super::store::{PluginStore, StoredOAuthToken};

pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(120);

pub struct PkceAuthorizeInput<'a> {
    pub store: &'a PluginStore,
    pub plugin_id: &'a str,
    pub provider: &'a str,
    pub auth_url: &'a str,
    pub token_url: &'a str,
    pub client_id: &'a str,
    pub scopes: &'a [String],
    pub extra_params: &'a BTreeMap<String, String>,
    pub redirect_ports: &'a [u16],
    pub callback_path: Option<&'a str>,
    pub now_unix: i64,
}

pub struct OAuthTokenLookup<'a> {
    pub store: &'a PluginStore,
    pub plugin_id: &'a str,
    pub provider: &'a str,
    pub force_refresh: bool,
    pub now_unix: i64,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    #[serde(default)]
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<i64>,
    #[serde(default)]
    scope: Option<String>,
    #[serde(default)]
    token_type: Option<String>,
}

pub fn base64url_no_pad(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        out.push(ALPHABET[(b0 >> 2) as usize] as char);
        out.push(ALPHABET[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[(b2 & 0x3f) as usize] as char);
        }
    }
    out
}

pub fn pkce_challenge_s256(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    base64url_no_pad(&digest)
}

fn random_token(bytes: usize) -> Result<String, String> {
    let mut buf = vec![0_u8; bytes];
    crate::platform::secure_random(&mut buf)?;
    Ok(base64url_no_pad(&buf))
}

fn token_result(token: &StoredOAuthToken) -> OAuthTokenResult {
    OAuthTokenResult {
        access_token: token.access_token.clone(),
        expires_at_unix: token.expires_at_unix,
        scope: token.scope.clone(),
        token_type: token.token_type.clone(),
    }
}

fn non_empty(value: Option<String>) -> Option<String> {
    value.filter(|value| !value.is_empty())
}

fn form_encode(pairs: &[(&str, &str)]) -> String {
    let mut serializer = url::form_urlencoded::Serializer::new(String::new());
    for (key, value) in pairs {
        serializer.append_pair(key, value);
    }
    serializer.finish()
}

fn fetch_token(
    fetcher: &dyn HttpFetcher,
    token_url: &str,
    form: String,
) -> Result<TokenResponse, String> {
    let headers = BTreeMap::from([
        (
            "Content-Type".to_owned(),
            "application/x-www-form-urlencoded".to_owned(),
        ),
        ("Accept".to_owned(), "application/json".to_owned()),
    ]);
    let result = fetcher.fetch(&HttpFetchParams {
        method: "POST".to_owned(),
        url: token_url.to_owned(),
        headers,
        body: Some(form),
        timeout_ms: Some(10_000),
    })?;
    if !(200..300).contains(&result.status) {
        let detail = result.body.chars().take(300).collect::<String>();
        return Err(format!(
            "OAuth token endpoint returned HTTP {}: {detail}",
            result.status
        ));
    }
    serde_json::from_str(&result.body)
        .map_err(|err| format!("could not parse OAuth token response: {err}"))
}

fn read_request_target(stream: &mut TcpStream) -> Result<String, String> {
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .map_err(|err| format!("could not set callback read timeout: {err}"))?;
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0_u8; 1024];
    loop {
        let read = stream
            .read(&mut chunk)
            .map_err(|err| format!("could not read OAuth callback request: {err}"))?;
        if read == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..read]);
        if buf.windows(4).any(|window| window == b"\r\n\r\n") || buf.len() >= 16 * 1024 {
            break;
        }
    }
    let text = String::from_utf8_lossy(&buf);
    let line = text
        .lines()
        .next()
        .ok_or_else(|| "empty OAuth callback request".to_owned())?;
    let target = line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| "malformed OAuth callback request".to_owned())?;
    Ok(target.to_owned())
}

fn write_callback_response(stream: &mut TcpStream, status: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

fn normalize_callback_path(raw: Option<&str>) -> Result<String, String> {
    let Some(raw) = raw else {
        return Ok("/callback".to_owned());
    };
    let path = raw.trim();
    if path.is_empty()
        || !path.starts_with('/')
        || path.chars().any(char::is_whitespace)
        || path.contains(['?', '#'])
    {
        return Err(format!("invalid OAuth callback path: {raw:?}"));
    }
    Ok(path.to_owned())
}

fn bind_loopback_listener(ports: &[u16]) -> Result<(TcpListener, u16), String> {
    let candidates: Vec<u16> = ports.iter().copied().filter(|&port| port != 0).collect();
    if candidates.is_empty() {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .map_err(|err| format!("could not bind OAuth loopback listener: {err}"))?;
        let port = listener
            .local_addr()
            .map_err(|err| format!("could not read OAuth loopback address: {err}"))?
            .port();
        return Ok((listener, port));
    }
    let mut last_err = None;
    for port in &candidates {
        match TcpListener::bind(("127.0.0.1", *port)) {
            Ok(listener) => return Ok((listener, *port)),
            Err(err) => last_err = Some(err),
        }
    }
    let list = candidates
        .iter()
        .map(u16::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    let detail = last_err.map(|err| format!(": {err}")).unwrap_or_default();
    Err(format!(
        "could not bind any OAuth loopback port ({list}){detail}"
    ))
}

fn wait_for_callback(
    listener: &TcpListener,
    expected_state: &str,
    callback_path: &str,
    timeout: Duration,
) -> Result<String, String> {
    let deadline = Instant::now() + timeout;
    loop {
        match listener.accept() {
            Ok((mut stream, _)) => {
                let Ok(target) = read_request_target(&mut stream) else {
                    write_callback_response(&mut stream, "400 Bad Request", "Bad request");
                    continue;
                };
                if !target.starts_with('/') {
                    write_callback_response(&mut stream, "400 Bad Request", "Bad request");
                    continue;
                }
                let Ok(url) = Url::parse(&format!("http://127.0.0.1{target}")) else {
                    write_callback_response(&mut stream, "400 Bad Request", "Bad request");
                    continue;
                };
                if url.path() != callback_path {
                    write_callback_response(&mut stream, "404 Not Found", "Not found");
                    continue;
                }
                let params: BTreeMap<String, String> = url.query_pairs().into_owned().collect();
                if let Some(error) = params.get("error") {
                    write_callback_response(
                        &mut stream,
                        "400 Bad Request",
                        "OAuth authorization failed. You can close this tab.",
                    );
                    return Err(format!("OAuth authorization failed: {error}"));
                }
                if params.get("state").map(String::as_str) != Some(expected_state) {
                    write_callback_response(
                        &mut stream,
                        "400 Bad Request",
                        "Ignored unexpected OAuth callback state.",
                    );
                    continue;
                }
                let Some(code) = params.get("code").filter(|code| !code.is_empty()) else {
                    write_callback_response(
                        &mut stream,
                        "400 Bad Request",
                        "OAuth callback missing code.",
                    );
                    return Err("OAuth callback is missing the authorization code".to_owned());
                };
                write_callback_response(
                    &mut stream,
                    "200 OK",
                    "<!doctype html><html><body>Connected to Runecall. You can close this tab.</body></html>",
                );
                return Ok(code.clone());
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    return Err("OAuth callback timed out".to_owned());
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(format!("OAuth callback listener failed: {err}")),
        }
    }
}

pub fn authorize_pkce(
    input: &PkceAuthorizeInput<'_>,
    fetcher: &dyn HttpFetcher,
    open_browser: &dyn Fn(&str) -> Result<(), String>,
    timeout: Duration,
) -> Result<OAuthTokenResult, String> {
    let verifier = random_token(32)?;
    let state = random_token(16)?;
    let callback_path = normalize_callback_path(input.callback_path)?;
    let (listener, port) = bind_loopback_listener(input.redirect_ports)?;
    listener
        .set_nonblocking(true)
        .map_err(|err| format!("could not configure OAuth loopback listener: {err}"))?;
    let redirect_uri = format!("http://127.0.0.1:{port}{callback_path}");
    let challenge = pkce_challenge_s256(&verifier);
    let scope = input.scopes.join(" ");

    let mut auth_url =
        Url::parse(input.auth_url).map_err(|err| format!("invalid OAuth auth URL: {err}"))?;
    {
        let mut pairs = auth_url.query_pairs_mut();
        pairs.append_pair("response_type", "code");
        pairs.append_pair("client_id", input.client_id);
        pairs.append_pair("redirect_uri", &redirect_uri);
        pairs.append_pair("scope", &scope);
        pairs.append_pair("state", &state);
        pairs.append_pair("code_challenge", &challenge);
        pairs.append_pair("code_challenge_method", "S256");
        for (key, value) in input.extra_params {
            pairs.append_pair(key, value);
        }
    }
    open_browser(auth_url.as_str())?;
    let code = wait_for_callback(&listener, &state, &callback_path, timeout)?;

    let form = form_encode(&[
        ("grant_type", "authorization_code"),
        ("code", &code),
        ("redirect_uri", &redirect_uri),
        ("client_id", input.client_id),
        ("code_verifier", &verifier),
    ]);
    let response = fetch_token(fetcher, input.token_url, form)?;
    if response.access_token.is_empty() {
        return Err("OAuth token response did not include an access_token".to_owned());
    }
    let expires_in = response.expires_in.unwrap_or(3600).max(0);
    let stored = StoredOAuthToken {
        access_token: response.access_token,
        refresh_token: non_empty(response.refresh_token),
        expires_at_unix: input.now_unix.saturating_add(expires_in),
        scope: response.scope.unwrap_or(scope),
        token_type: response.token_type.unwrap_or_else(|| "Bearer".to_owned()),
        token_url: input.token_url.to_owned(),
        client_id: input.client_id.to_owned(),
    };
    input
        .store
        .oauth_store_token(input.plugin_id, input.provider, &stored)?;
    Ok(token_result(&stored))
}

pub fn get_or_refresh_token(
    input: &OAuthTokenLookup<'_>,
    fetcher: &dyn HttpFetcher,
) -> Result<Option<OAuthTokenResult>, String> {
    let Some(stored) = input
        .store
        .oauth_get_token(input.plugin_id, input.provider)?
    else {
        return Ok(None);
    };
    if !input.force_refresh && stored.expires_at_unix > input.now_unix + 60 {
        return Ok(Some(token_result(&stored)));
    }
    let Some(refresh_token) = non_empty(stored.refresh_token.clone()) else {
        return if input.force_refresh {
            Err("OAuth force refresh requested but no refresh token is stored".to_owned())
        } else {
            Ok(Some(token_result(&stored)))
        };
    };
    let form = form_encode(&[
        ("grant_type", "refresh_token"),
        ("refresh_token", &refresh_token),
        ("client_id", &stored.client_id),
    ]);
    let response = fetch_token(fetcher, &stored.token_url, form)?;
    if response.access_token.is_empty() {
        return Err("OAuth refresh response did not include an access_token".to_owned());
    }
    let expires_in = response.expires_in.unwrap_or(3600).max(0);
    let updated = StoredOAuthToken {
        access_token: response.access_token,
        refresh_token: non_empty(response.refresh_token).or(Some(refresh_token)),
        expires_at_unix: input.now_unix.saturating_add(expires_in),
        scope: response.scope.unwrap_or(stored.scope),
        token_type: response.token_type.unwrap_or(stored.token_type),
        token_url: stored.token_url,
        client_id: stored.client_id,
    };
    input
        .store
        .oauth_store_token(input.plugin_id, input.provider, &updated)?;
    Ok(Some(token_result(&updated)))
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use runecall_plugin_proto::rpc::HttpFetchResult;

    use super::*;
    use crate::plugins::PluginPaths;

    struct MockFetcher {
        requests: Mutex<Vec<HttpFetchParams>>,
        body: String,
        status: u16,
    }

    impl MockFetcher {
        fn new(body: &str) -> Arc<Self> {
            Arc::new(Self {
                requests: Mutex::new(Vec::new()),
                body: body.to_owned(),
                status: 200,
            })
        }

        fn requests(&self) -> Vec<HttpFetchParams> {
            self.requests.lock().unwrap().clone()
        }
    }

    impl HttpFetcher for MockFetcher {
        fn fetch(&self, params: &HttpFetchParams) -> Result<HttpFetchResult, String> {
            self.requests.lock().unwrap().push(params.clone());
            Ok(HttpFetchResult {
                status: self.status,
                headers: BTreeMap::new(),
                body: self.body.clone(),
            })
        }
    }

    fn store(dir: &tempfile::TempDir) -> PluginStore {
        PluginStore::new(PluginPaths {
            plugins_dir: dir.path().join("plugins"),
            cache_dir: dir.path().join("cache"),
            secrets_dir: dir.path().join("secrets"),
            index_dir: dir.path().join("index"),
            prefs_dir: dir.path().join("prefs"),
        })
    }

    fn send_callback(auth_url: &str, code: &str, state_override: Option<&str>) {
        let url = Url::parse(auth_url).unwrap();
        let params: BTreeMap<String, String> = url.query_pairs().into_owned().collect();
        let redirect = Url::parse(params.get("redirect_uri").unwrap()).unwrap();
        let state = state_override.unwrap_or_else(|| params.get("state").unwrap());
        let mut stream = TcpStream::connect(("127.0.0.1", redirect.port().unwrap())).unwrap();
        let request = format!(
            "GET /callback?code={code}&state={state} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(request.as_bytes()).unwrap();
    }

    #[test]
    fn pkce_s256_matches_rfc7636_appendix_b() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            pkce_challenge_s256(verifier),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(base64url_no_pad(b""), "");
        assert_eq!(base64url_no_pad(b"f"), "Zg");
        assert_eq!(base64url_no_pad(b"fo"), "Zm8");
        assert_eq!(base64url_no_pad(b"foo"), "Zm9v");
        assert!(!base64url_no_pad(b"\xfb\xff\xfe").contains(['=', '+', '/']));
    }

    #[test]
    fn authorize_pkce_loopback_exchanges_and_persists_encrypted_token() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        let plugin = "oauth-plugin";
        let fetcher = MockFetcher::new(
            r#"{"access_token":"access-1","refresh_token":"refresh-1","expires_in":3600,"scope":"user-read","token_type":"Bearer"}"#,
        );
        let extra = BTreeMap::from([("show_dialog".to_owned(), "true".to_owned())]);
        let scopes = vec!["user-read".to_owned(), "playlist-read".to_owned()];
        let input = PkceAuthorizeInput {
            store: &store,
            plugin_id: plugin,
            provider: "test-provider",
            auth_url: "https://accounts.example.invalid/authorize",
            token_url: "https://accounts.example.invalid/token",
            client_id: "client-1",
            scopes: &scopes,
            extra_params: &extra,
            redirect_ports: &[],
            callback_path: None,
            now_unix: 1000,
        };
        let result = authorize_pkce(
            &input,
            fetcher.as_ref(),
            &|auth_url| {
                send_callback(auth_url, "test-code", None);
                Ok(())
            },
            Duration::from_secs(2),
        )
        .unwrap();
        assert_eq!(result.access_token, "access-1");
        assert_eq!(result.expires_at_unix, 4600);
        assert_eq!(result.scope, "user-read");
        assert_eq!(result.token_type, "Bearer");

        let requests = fetcher.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].method, "POST");
        assert_eq!(requests[0].url, "https://accounts.example.invalid/token");
        let body = requests[0].body.clone().unwrap();
        assert!(body.contains("grant_type=authorization_code"));
        assert!(body.contains("code=test-code"));
        assert!(body.contains("code_verifier="));
        assert!(body.contains("client_id=client-1"));

        let stored = store
            .oauth_get_token(plugin, "test-provider")
            .unwrap()
            .expect("stored token");
        assert_eq!(stored.access_token, "access-1");
        assert_eq!(stored.refresh_token.as_deref(), Some("refresh-1"));
        assert_eq!(stored.token_url, "https://accounts.example.invalid/token");
        assert_eq!(stored.client_id, "client-1");
        let raw = std::fs::read(dir.path().join("secrets/oauth-plugin.json")).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("access-1"));
    }

    #[test]
    fn authorize_pkce_rejects_state_mismatch_and_timeout() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        let fetcher = MockFetcher::new(r#"{"access_token":"should-not-be-used"}"#);
        let extra = BTreeMap::new();
        let scopes = Vec::new();
        let input = PkceAuthorizeInput {
            store: &store,
            plugin_id: "oauth-plugin",
            provider: "provider",
            auth_url: "https://accounts.example.invalid/authorize",
            token_url: "https://accounts.example.invalid/token",
            client_id: "client",
            scopes: &scopes,
            extra_params: &extra,
            redirect_ports: &[],
            callback_path: None,
            now_unix: 1000,
        };
        let mismatch = authorize_pkce(
            &input,
            fetcher.as_ref(),
            &|auth_url| {
                send_callback(auth_url, "code", Some("wrong-state"));
                Ok(())
            },
            Duration::from_millis(80),
        )
        .unwrap_err();
        assert!(mismatch.contains("timed out"), "{mismatch}");
        assert!(
            store
                .oauth_get_token("oauth-plugin", "provider")
                .unwrap()
                .is_none()
        );

        let ok_fetcher = MockFetcher::new(r#"{"access_token":"after-stray","expires_in":3600}"#);
        let recovered = authorize_pkce(
            &input,
            ok_fetcher.as_ref(),
            &|auth_url| {
                send_callback(auth_url, "bad", Some("wrong-state"));
                send_callback(auth_url, "good-code", None);
                Ok(())
            },
            Duration::from_secs(2),
        )
        .unwrap();
        assert_eq!(recovered.access_token, "after-stray");

        // Verify fixed loopback port selection and custom callback path.
        let occupied = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let occupied_port = occupied.local_addr().unwrap().port();
        let free_listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let free_port = free_listener.local_addr().unwrap().port();
        drop(free_listener);
        let ports = [occupied_port, free_port];
        let fixed_input = PkceAuthorizeInput {
            redirect_ports: &ports,
            callback_path: Some("/spotify/cb"),
            ..input
        };
        let fixed_fetcher = MockFetcher::new(r#"{"access_token":"fixed-ok","expires_in":3600}"#);
        let seen_redirect = std::sync::Mutex::new(String::new());
        let fixed = authorize_pkce(
            &fixed_input,
            fixed_fetcher.as_ref(),
            &|auth_url| {
                let parsed = Url::parse(auth_url).unwrap();
                let redirect = parsed
                    .query_pairs()
                    .find(|(k, _)| k == "redirect_uri")
                    .unwrap()
                    .1
                    .into_owned();
                *seen_redirect.lock().unwrap() = redirect.clone();
                let redirect_url = Url::parse(&redirect).unwrap();
                let state = parsed
                    .query_pairs()
                    .find(|(k, _)| k == "state")
                    .unwrap()
                    .1
                    .into_owned();
                let mut stream =
                    TcpStream::connect(("127.0.0.1", redirect_url.port().unwrap())).unwrap();
                let req = format!(
                    "GET {}?code=fixed-code&state={state} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
                    redirect_url.path()
                );
                stream.write_all(req.as_bytes()).unwrap();
                Ok(())
            },
            Duration::from_secs(2),
        )
        .unwrap();
        assert_eq!(fixed.access_token, "fixed-ok");
        assert_eq!(
            *seen_redirect.lock().unwrap(),
            format!("http://127.0.0.1:{free_port}/spotify/cb")
        );
        drop(occupied);
    }

    #[test]
    fn token_refresh_uses_cached_token_or_refreshes_and_preserves_refresh_token() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        let plugin = "oauth-plugin";
        let initial = StoredOAuthToken {
            access_token: "old-access".into(),
            refresh_token: Some("old-refresh".into()),
            expires_at_unix: 5000,
            scope: "read".into(),
            token_type: "Bearer".into(),
            token_url: "https://accounts.example.invalid/token".into(),
            client_id: "client".into(),
        };
        store
            .oauth_store_token(plugin, "provider", &initial)
            .unwrap();
        let cached_fetcher = MockFetcher::new(r#"{"access_token":"unused"}"#);
        let cached = get_or_refresh_token(
            &OAuthTokenLookup {
                store: &store,
                plugin_id: plugin,
                provider: "provider",
                force_refresh: false,
                now_unix: 4000,
            },
            cached_fetcher.as_ref(),
        )
        .unwrap()
        .unwrap();
        assert_eq!(cached.access_token, "old-access");
        assert!(cached_fetcher.requests().is_empty());

        let refresh_fetcher =
            MockFetcher::new(r#"{"access_token":"new-access","expires_in":7200}"#);
        let refreshed = get_or_refresh_token(
            &OAuthTokenLookup {
                store: &store,
                plugin_id: plugin,
                provider: "provider",
                force_refresh: false,
                now_unix: 6000,
            },
            refresh_fetcher.as_ref(),
        )
        .unwrap()
        .unwrap();
        assert_eq!(refreshed.access_token, "new-access");
        assert_eq!(refreshed.expires_at_unix, 13_200);
        let requests = refresh_fetcher.requests();
        assert_eq!(requests.len(), 1);
        let body = requests[0].body.clone().unwrap();
        assert!(body.contains("grant_type=refresh_token"));
        assert!(body.contains("refresh_token=old-refresh"));
        let stored = store.oauth_get_token(plugin, "provider").unwrap().unwrap();
        assert_eq!(stored.access_token, "new-access");
        assert_eq!(stored.refresh_token.as_deref(), Some("old-refresh"));
    }
}
