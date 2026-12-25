use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

use runecall_plugin_proto::rpc::{HttpFetchParams, HttpFetchResult};

pub const MAX_HTTP_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
const MAX_STDOUT_BYTES: usize = MAX_HTTP_RESPONSE_BYTES + 65536;
const MAX_STDERR_BYTES: usize = 64 * 1024;
const ALLOWED_METHODS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD"];

pub trait HttpFetcher: Send + Sync {
    fn fetch(&self, params: &HttpFetchParams) -> Result<HttpFetchResult, String>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CurlHttpFetcher;

fn validate_method(method: &str) -> Result<(), String> {
    if ALLOWED_METHODS.contains(&method) {
        Ok(())
    } else {
        Err(format!("unsupported HTTP method '{method}'"))
    }
}

fn validate_headers(headers: &BTreeMap<String, String>) -> Result<(), String> {
    for (name, value) in headers {
        if name.is_empty() {
            return Err("HTTP header name must not be empty".to_owned());
        }
        if name.contains(['\r', '\n', '\0']) || value.contains(['\r', '\n', '\0']) {
            return Err(format!(
                "HTTP header '{name}' contains forbidden characters"
            ));
        }
    }
    Ok(())
}

fn validate_fetch_url(raw_url: &str) -> Result<url::Url, String> {
    let url = url::Url::parse(raw_url).map_err(|err| format!("invalid URL: {err}"))?;
    if url.scheme() != "https" {
        return Err("only https:// URLs are allowed".to_owned());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("URLs with embedded userinfo are not allowed".to_owned());
    }
    if url.host_str().is_none() {
        return Err("URL has no host".to_owned());
    }
    Ok(url)
}

fn curl_program() -> PathBuf {
    #[cfg(windows)]
    {
        crate::platform::windows::shell::system_binary(r"System32\curl.exe")
    }
    #[cfg(not(windows))]
    {
        PathBuf::from("curl")
    }
}

fn build_curl_args(params: &HttpFetchParams) -> Result<Vec<String>, String> {
    validate_method(&params.method)?;
    validate_headers(&params.headers)?;
    let parsed = validate_fetch_url(&params.url)?;
    let timeout_ms = params.timeout_ms.unwrap_or(10_000).clamp(1_000, 30_000);
    let max_time_secs = timeout_ms.div_ceil(1000);
    let mut args = vec![
        "--silent".to_owned(),
        "--show-error".to_owned(),
        "--include".to_owned(),
        "--globoff".to_owned(),
        "--proto".to_owned(),
        "=https".to_owned(),
        "--max-time".to_owned(),
        max_time_secs.to_string(),
        "--max-filesize".to_owned(),
        MAX_HTTP_RESPONSE_BYTES.to_string(),
    ];
    if params.method == "HEAD" {
        args.push("--head".to_owned());
    } else {
        args.push("--request".to_owned());
        args.push(params.method.clone());
    }
    for (name, value) in &params.headers {
        args.push("--header".to_owned());
        args.push(format!("{name}: {value}"));
    }
    if params.body.is_some() {
        args.push("--data-binary".to_owned());
        args.push("@-".to_owned());
    } else if matches!(params.method.as_str(), "POST" | "PUT" | "PATCH")
        && !params
            .headers
            .keys()
            .any(|name| name.eq_ignore_ascii_case("content-length"))
    {
        args.push("--header".to_owned());
        args.push("Content-Length: 0".to_owned());
    }
    args.push("--".to_owned());
    args.push(parsed.as_str().to_owned());
    Ok(args)
}

fn find_header_end(raw: &[u8]) -> Option<(usize, usize)> {
    let find = |needle: &[u8]| {
        raw.windows(needle.len())
            .position(|window| window == needle)
    };
    let crlf = find(b"\r\n\r\n").map(|index| (index, 4));
    let lf = find(b"\n\n").map(|index| (index, 2));
    match (crlf, lf) {
        (Some(a), Some(b)) => {
            if a.0 <= b.0 {
                Some((a.0, a.0 + a.1))
            } else {
                Some((b.0, b.0 + b.1))
            }
        }
        (Some((index, sep)), None) => Some((index, index + sep)),
        (None, Some((index, sep))) => Some((index, index + sep)),
        (None, None) => None,
    }
}

fn parse_status_line(line: &str) -> Result<u16, String> {
    if !line.starts_with("HTTP/") {
        return Err(format!("invalid HTTP status line: {line}"));
    }
    let status = line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| format!("HTTP status line has no status code: {line}"))?
        .parse::<u16>()
        .map_err(|_| format!("invalid HTTP status code in: {line}"))?;
    Ok(status)
}

fn parse_curl_response(raw: &[u8]) -> Result<HttpFetchResult, String> {
    let mut rest = raw;
    loop {
        let (header_end, body_start) = find_header_end(rest)
            .ok_or_else(|| "HTTP response is missing its header terminator".to_owned())?;
        let head = String::from_utf8_lossy(&rest[..header_end]);
        let mut lines = head.lines();
        let status_line = lines
            .next()
            .ok_or_else(|| "HTTP response has no status line".to_owned())?;
        let status = parse_status_line(status_line)?;
        let mut headers = BTreeMap::new();
        for line in lines {
            if line.trim().is_empty() {
                continue;
            }
            let Some((name, value)) = line.split_once(':') else {
                return Err(format!("malformed HTTP header line: {line}"));
            };
            let name = name.trim().to_ascii_lowercase();
            if name.is_empty() {
                return Err("HTTP response contained an empty header name".to_owned());
            }
            headers.insert(name, value.trim().to_owned());
        }
        if (100..200).contains(&status) {
            rest = &rest[body_start..];
            if rest.is_empty() {
                return Err(format!("interim {status} response had no final response"));
            }
            continue;
        }
        let body = String::from_utf8_lossy(&rest[body_start..]).into_owned();
        if body.len() > MAX_HTTP_RESPONSE_BYTES {
            return Err("HTTP response body exceeds the 4 MiB limit".to_owned());
        }
        return Ok(HttpFetchResult {
            status,
            headers,
            body,
        });
    }
}

fn read_bounded<R: Read>(reader: &mut R, limit: usize) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut chunk = [0_u8; 8192];
    loop {
        let read = reader.read(&mut chunk)?;
        if read == 0 {
            break;
        }
        out.extend_from_slice(&chunk[..read]);
        if out.len() > limit {
            break;
        }
    }
    Ok(out)
}

impl HttpFetcher for CurlHttpFetcher {
    fn fetch(&self, params: &HttpFetchParams) -> Result<HttpFetchResult, String> {
        let args = build_curl_args(params)?;
        let mut command = Command::new(curl_program());
        command
            .args(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if params.body.is_some() {
            command.stdin(Stdio::piped());
        } else {
            command.stdin(Stdio::null());
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        let mut child = command
            .spawn()
            .map_err(|err| format!("could not start curl: {err}"))?;
        let stderr_thread = child.stderr.take().map(|stderr| {
            std::thread::spawn(move || -> String {
                let mut limited = stderr.take(MAX_STDERR_BYTES as u64);
                let mut bytes = Vec::new();
                let _ = limited.read_to_end(&mut bytes);
                String::from_utf8_lossy(&bytes).into_owned()
            })
        });
        let stdin_thread = if let Some(body) = params.body.clone() {
            let mut stdin = child
                .stdin
                .take()
                .ok_or_else(|| "curl stdin was not piped".to_owned())?;
            Some(std::thread::spawn(move || -> std::io::Result<()> {
                stdin.write_all(body.as_bytes())?;
                stdin.flush()
            }))
        } else {
            None
        };
        let mut stdout = child
            .stdout
            .take()
            .ok_or_else(|| "curl stdout was not piped".to_owned())?;
        let raw = match read_bounded(&mut stdout, MAX_STDOUT_BYTES) {
            Ok(raw) => raw,
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                if let Some(thread) = stdin_thread {
                    let _ = thread.join();
                }
                if let Some(thread) = stderr_thread {
                    let _ = thread.join();
                }
                return Err(format!("could not read curl stdout: {err}"));
            }
        };
        if raw.len() > MAX_STDOUT_BYTES {
            drop(stdout);
            let _ = child.kill();
            let _ = child.wait();
            if let Some(thread) = stdin_thread {
                let _ = thread.join();
            }
            if let Some(thread) = stderr_thread {
                let _ = thread.join();
            }
            return Err("HTTP response exceeded the bounded read limit".to_owned());
        }
        let stdin_result = stdin_thread.map(|thread| thread.join());
        let status = child
            .wait()
            .map_err(|err| format!("could not wait for curl: {err}"))?;
        let stderr_text = stderr_thread
            .and_then(|thread| thread.join().ok())
            .unwrap_or_default();
        if let Some(join_result) = stdin_result {
            match join_result {
                Ok(Ok(())) => {}
                Ok(Err(err)) if status.success() => {
                    return Err(format!("could not send HTTP request body: {err}"));
                }
                Err(_) if status.success() => {
                    return Err("HTTP request body writer panicked".to_owned());
                }
                _ => {}
            }
        }
        if !status.success() {
            let detail = stderr_text.trim();
            return Err(if detail.is_empty() {
                format!("curl failed ({status})")
            } else {
                format!("curl failed ({status}): {detail}")
            });
        }
        parse_curl_response(&raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use runecall_plugin_proto::manifest::PermissionsSpec;

    #[test]
    fn parses_status_headers_and_body() {
        let raw = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nX-Test: yes\r\n\r\n{\"ok\":true}";
        let parsed = parse_curl_response(raw).unwrap();
        assert_eq!(parsed.status, 200);
        assert_eq!(
            parsed.headers.get("content-type").map(String::as_str),
            Some("application/json")
        );
        assert_eq!(
            parsed.headers.get("x-test").map(String::as_str),
            Some("yes")
        );
        assert_eq!(parsed.body, "{\"ok\":true}");

        let lf = b"HTTP/1.0 201 Created\nContent-Length: 2\n\nok";
        let parsed = parse_curl_response(lf).unwrap();
        assert_eq!(parsed.status, 201);
        assert_eq!(
            parsed.headers.get("content-length").map(String::as_str),
            Some("2")
        );
        assert_eq!(parsed.body, "ok");
    }

    #[test]
    fn skips_interim_100_continue_headers() {
        let raw = b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nContent-Type: text/plain\r\n\r\nhello";
        let parsed = parse_curl_response(raw).unwrap();
        assert_eq!(parsed.status, 200);
        assert_eq!(
            parsed.headers.get("content-type").map(String::as_str),
            Some("text/plain")
        );
        assert_eq!(parsed.body, "hello");
    }

    #[test]
    fn method_and_header_validation() {
        assert!(validate_method("GET").is_ok());
        assert!(validate_method("POST").is_ok());
        assert!(validate_method("get").is_err());
        assert!(validate_method("TRACE").is_err());

        let mut headers = BTreeMap::new();
        headers.insert("X-Test".into(), "value".into());
        assert!(validate_headers(&headers).is_ok());
        headers.insert("X-Test".into(), "bad\r\nInjected: yes".into());
        assert!(validate_headers(&headers).is_err());
        headers.clear();
        headers.insert("Bad\nName".into(), "value".into());
        assert!(validate_headers(&headers).is_err());
        headers.clear();
        headers.insert("X-Test".into(), "bad\0value".into());
        assert!(validate_headers(&headers).is_err());
    }

    #[test]
    fn curl_arguments_exclude_location_and_clamp_timeout() {
        let params = HttpFetchParams {
            method: "POST".into(),
            url: "https://api.spotify.com/v1/me".into(),
            headers: BTreeMap::from([("Authorization".into(), "Bearer token".into())]),
            body: Some("abc".into()),
            timeout_ms: Some(50),
        };
        let args = build_curl_args(&params).unwrap();
        assert!(args.contains(&"--max-time".to_string()));
        let time_index = args.iter().position(|arg| arg == "--max-time").unwrap();
        assert_eq!(args[time_index + 1], "1");
        assert!(args.contains(&"--data-binary".to_string()));
        assert!(!args.iter().any(|arg| arg == "--location" || arg == "-L"));
        assert_eq!(args.last().unwrap(), "https://api.spotify.com/v1/me");
    }

    #[test]
    fn allowlist_and_fetch_validation_reject_disallowed_urls() {
        let perms = PermissionsSpec {
            network: vec!["api.spotify.com".into()],
            ..PermissionsSpec::default()
        };
        let allowed =
            crate::plugins::permissions::check_network_url(&perms, "https://api.spotify.com/v1/me");
        assert!(allowed.is_ok());
        let denied = crate::plugins::permissions::check_network_url(
            &perms,
            "https://evil.example.com/v1/me",
        );
        assert!(denied.is_err());
        assert!(validate_fetch_url("http://api.spotify.com/v1/me").is_err());
        assert!(validate_fetch_url("https://user:pass@api.spotify.com/").is_err());
        assert!(validate_fetch_url("not a url").is_err());
    }

    #[test]
    fn bodyless_write_methods_add_content_length_zero_and_skip_1xx_hints() {
        let put_params = HttpFetchParams {
            method: "PUT".into(),
            url: "https://api.spotify.com/v1/me/player/pause".into(),
            headers: BTreeMap::new(),
            body: None,
            timeout_ms: None,
        };
        let put_args = build_curl_args(&put_params).unwrap();
        assert!(put_args.contains(&"Content-Length: 0".to_string()));

        let explicit = HttpFetchParams {
            headers: BTreeMap::from([("content-length".into(), "0".into())]),
            ..put_params
        };
        let explicit_args = build_curl_args(&explicit).unwrap();
        assert!(
            !explicit_args.contains(&"Content-Length: 0".to_string()),
            "do not duplicate explicit Content-Length header"
        );

        let raw = b"HTTP/1.1 103 Early Hints\r\nLink: </a.css>; rel=preload\r\n\r\nHTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{\"ok\":true}";
        let parsed = parse_curl_response(raw).unwrap();
        assert_eq!(parsed.status, 200);
        assert_eq!(parsed.body, "{\"ok\":true}");
    }
}
