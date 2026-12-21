//! XDG Desktop Portal capture helpers for GNOME/KDE Wayland.
//!
//! Uses `org.freedesktop.portal.Screenshot` for interactive screenshots and single-pixel colour
//! picking. The portal shows the desktop's own capture or colour-picker dialog, so no
//! compositor-specific capture tools are required. Interactive dialogs vary by desktop: GNOME
//! offers area selection, while KDE offers full screen, current screen, or active window.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant, SystemTime};

use dbus::arg::{PropMap, RefArg, Variant, prop_cast};
use dbus::blocking::Connection;
use dbus::message::MatchRule;
use dbus::{Path as DbusPath, channel::Token};

use crate::platform::CaptureCancel;

const PORTAL_DEST: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const SCREENSHOT_INTERFACE: &str = "org.freedesktop.portal.Screenshot";
const REQUEST_INTERFACE: &str = "org.freedesktop.portal.Request";
const DBUS_DEST: &str = "org.freedesktop.DBus";
const DBUS_PATH: &str = "/org/freedesktop/DBus";
const PORTAL_METHOD_TIMEOUT: Duration = Duration::from_secs(10);
const PORTAL_RESPONSE_TIMEOUT: Duration = Duration::from_secs(300);
const PORTAL_OWNER_CHECK_INTERVAL: Duration = Duration::from_millis(500);
const MAX_SCREENSHOT_BYTES: u64 = 64 * 1024 * 1024;
const RECENT_SCREENSHOT_AGE: Duration = Duration::from_secs(30);

static NEXT_TOKEN: AtomicU64 = AtomicU64::new(1);

fn next_token() -> String {
    let seq = NEXT_TOKEN.fetch_add(1, Ordering::Relaxed);
    format!("runecall_{}_{}", std::process::id(), seq)
}

fn sender_component(unique_name: &str) -> String {
    unique_name.trim_start_matches(':').replace('.', "_")
}

fn request_path(unique_name: &str, token: &str) -> String {
    format!(
        "/org/freedesktop/portal/desktop/request/{}/{}",
        sender_component(unique_name),
        token
    )
}

fn add_response_match(
    connection: &Connection,
    target_path: Arc<Mutex<String>>,
    tx: mpsc::Sender<(u32, PropMap)>,
) -> Result<Token, String> {
    let rule = MatchRule::new_signal(REQUEST_INTERFACE, "Response").with_sender(PORTAL_DEST);
    connection
        .add_match::<(u32, PropMap), _>(rule, move |response, _, message| {
            let expected = match target_path.lock() {
                Ok(guard) => guard.clone(),
                Err(err) => err.into_inner().clone(),
            };
            let matches = message
                .path()
                .is_some_and(|path| path.to_string() == expected);
            if matches {
                let _ = tx.send(response);
                false
            } else {
                true
            }
        })
        .map_err(|err| format!("Could not listen for the desktop portal response: {err}"))
}

fn close_request(connection: &Connection, handle_path: &str) {
    let proxy = connection.with_proxy(PORTAL_DEST, handle_path.to_owned(), Duration::from_secs(1));
    let _: Result<(), _> = proxy.method_call(REQUEST_INTERFACE, "Close", ());
}

fn portal_owner_exists(connection: &Connection) -> bool {
    let proxy = connection.with_proxy(DBUS_DEST, DBUS_PATH, Duration::from_secs(1));
    match proxy.method_call(DBUS_DEST, "NameHasOwner", (PORTAL_DEST,)) {
        Ok((has_owner,)) => has_owner,
        Err(_) => false,
    }
}

fn wait_for_response(
    connection: &Connection,
    handle_path: &str,
    rx: &mpsc::Receiver<(u32, PropMap)>,
    cancel: &CaptureCancel,
    epoch: u64,
) -> Result<Option<PropMap>, String> {
    let deadline = Instant::now() + PORTAL_RESPONSE_TIMEOUT;
    let mut next_owner_check = Instant::now() + PORTAL_OWNER_CHECK_INTERVAL;
    loop {
        if cancel.epoch() != epoch {
            close_request(connection, handle_path);
            return Ok(None);
        }
        match rx.try_recv() {
            Ok((response, results)) => {
                return match response {
                    0 => Ok(Some(results)),
                    1 => Ok(None),
                    other => Err(format!("Desktop portal request failed (response {other})")),
                };
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                return Err("Desktop portal response channel closed".to_owned());
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
        let now = Instant::now();
        if now >= deadline {
            close_request(connection, handle_path);
            return Err("Timed out waiting for the desktop portal".to_owned());
        }
        if now >= next_owner_check {
            if !portal_owner_exists(connection) {
                return Err("The desktop portal closed while waiting for a response".to_owned());
            }
            next_owner_check = Instant::now() + PORTAL_OWNER_CHECK_INTERVAL;
        }
        let wait = (deadline - now).min(Duration::from_millis(50));
        connection
            .process(wait)
            .map_err(|err| format!("Desktop portal connection failed: {err}"))?;
    }
}

fn portal_request(
    method: &str,
    mut options: PropMap,
    cancel: &CaptureCancel,
    epoch: u64,
) -> Result<Option<PropMap>, String> {
    if cancel.epoch() != epoch {
        return Ok(None);
    }
    let connection = Connection::new_session()
        .map_err(|err| format!("Desktop portal session bus unavailable: {err}"))?;
    let token = next_token();
    options.insert(
        "handle_token".to_owned(),
        Variant(Box::new(token.clone()) as Box<dyn RefArg>),
    );
    let unique_name = connection.unique_name().to_string();
    let expected_path = request_path(&unique_name, &token);
    let target_path = Arc::new(Mutex::new(expected_path.clone()));

    let (tx, rx) = mpsc::channel::<(u32, PropMap)>();
    let match_token = add_response_match(&connection, Arc::clone(&target_path), tx)?;

    let portal = connection.with_proxy(PORTAL_DEST, PORTAL_PATH, PORTAL_METHOD_TIMEOUT);
    let (handle,): (DbusPath<'static>,) =
        match portal.method_call(SCREENSHOT_INTERFACE, method, ("", options)) {
            Ok(value) => value,
            Err(err) => {
                let _ = connection.remove_match(match_token);
                return Err(format!("Desktop portal {method} request failed: {err}"));
            }
        };

    let handle_path = handle.to_string();
    if handle_path != expected_path {
        match target_path.lock() {
            Ok(mut target) => *target = handle_path.clone(),
            Err(err) => *err.into_inner() = handle_path.clone(),
        }
    }

    let response = wait_for_response(&connection, &handle_path, &rx, cancel, epoch);
    let _ = connection.remove_match(match_token);
    response
}

fn uri_to_path(uri: &str) -> Result<PathBuf, String> {
    let url = url::Url::parse(uri).map_err(|err| format!("Invalid portal file URI: {err}"))?;
    if url.scheme() != "file" {
        return Err(format!("Desktop portal returned a non-file URI: {uri}"));
    }
    url.to_file_path()
        .map_err(|_| format!("Desktop portal returned a non-file URI: {uri}"))
}

fn read_file_limited(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let file =
        File::open(path).map_err(|err| format!("Could not open the portal screenshot: {err}"))?;
    let mut limited = file.take(limit.saturating_add(1));
    let mut bytes = Vec::new();
    limited
        .read_to_end(&mut bytes)
        .map_err(|err| format!("Could not read the portal screenshot: {err}"))?;
    if bytes.len() as u64 > limit {
        return Err("The portal screenshot is too large to read".to_owned());
    }
    Ok(bytes)
}

fn parse_user_dirs_pictures(content: &str, home: &str) -> Option<String> {
    for line in content.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        let Some(rest) = line.strip_prefix("XDG_PICTURES_DIR=") else {
            continue;
        };
        let value = rest.trim().trim_matches('"');
        if value.is_empty() {
            continue;
        }
        let expanded = value.replace("$HOME", home);
        return Some(expanded);
    }
    None
}

fn pictures_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    let home_text = home.to_string_lossy();
    let config_home = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    if let Ok(content) = std::fs::read_to_string(config_home.join("user-dirs.dirs"))
        && let Some(dir) = parse_user_dirs_pictures(&content, &home_text)
    {
        return Some(PathBuf::from(dir));
    }
    Some(home.join("Pictures"))
}

fn is_temp_or_runtime_path(path: &Path, temp: &Path, runtime: Option<&Path>) -> bool {
    if path.starts_with(temp) {
        return true;
    }
    runtime.is_some_and(|dir| {
        // Keep files exposed through the Documents portal (`$XDG_RUNTIME_DIR/doc`).
        path.starts_with(dir) && !path.starts_with(dir.join("doc"))
    })
}

fn is_recent_regular_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .ok()
        .filter(|meta| meta.file_type().is_file())
        .and_then(|meta| meta.modified().ok())
        .and_then(|modified| SystemTime::now().duration_since(modified).ok())
        .is_some_and(|age| age <= RECENT_SCREENSHOT_AGE)
}

fn cleanup_portal_screenshot(path: &Path) {
    let temp = std::env::temp_dir();
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    let in_pictures = pictures_dir().is_some_and(|dir| path.starts_with(dir));
    if is_temp_or_runtime_path(path, &temp, runtime.as_deref())
        || (in_pictures && is_recent_regular_file(path))
    {
        let _ = std::fs::remove_file(path);
    }
}

/// Ask the desktop portal for an interactive screenshot and return the PNG bytes.
/// `Ok(None)` means the user cancelled or the request was superseded.
pub fn take_screenshot(
    interactive: bool,
    cancel: &CaptureCancel,
    epoch: u64,
) -> Result<Option<Vec<u8>>, String> {
    let mut options = PropMap::new();
    if interactive {
        options.insert(
            "interactive".to_owned(),
            Variant(Box::new(true) as Box<dyn RefArg>),
        );
    }
    let Some(results) = portal_request("Screenshot", options, cancel, epoch)? else {
        return Ok(None);
    };
    let uri = prop_cast::<String>(&results, "uri").ok_or_else(|| {
        "The desktop portal screenshot response was missing a file URI".to_owned()
    })?;
    let path = uri_to_path(uri)?;
    let read = read_file_limited(&path, MAX_SCREENSHOT_BYTES);
    cleanup_portal_screenshot(&path);
    let bytes = read?;
    Ok(Some(bytes))
}

fn unit_to_byte(value: f64) -> u8 {
    if !value.is_finite() {
        return 0;
    }
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn parse_color_results(results: &PropMap) -> Option<(u8, u8, u8)> {
    let value = results.get("color")?;
    let mut channels = value.0.as_iter()?;
    let red = unit_to_byte(channels.next()?.as_f64()?);
    let green = unit_to_byte(channels.next()?.as_f64()?);
    let blue = unit_to_byte(channels.next()?.as_f64()?);
    Some((red, green, blue))
}

/// Ask the desktop portal for its interactive single-pixel colour picker.
/// `Ok(None)` means the user cancelled or the request was superseded.
pub fn pick_color(cancel: &CaptureCancel, epoch: u64) -> Result<Option<(u8, u8, u8)>, String> {
    let Some(results) = portal_request("PickColor", PropMap::new(), cancel, epoch)? else {
        return Ok(None);
    };
    parse_color_results(&results)
        .map(Some)
        .ok_or_else(|| "The desktop portal colour response was missing RGB values".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_unique_names_to_request_paths() {
        assert_eq!(sender_component(":1.42"), "1_42");
        assert_eq!(
            request_path(":1.42", "runecall_7_1"),
            "/org/freedesktop/portal/desktop/request/1_42/runecall_7_1"
        );
    }

    #[test]
    fn parses_file_uris_with_percent_escapes() {
        assert_eq!(
            uri_to_path("file:///tmp/a%20b.png").unwrap(),
            PathBuf::from("/tmp/a b.png")
        );
        assert!(uri_to_path("https://example.com/x.png").is_err());
        assert!(uri_to_path("foo:///tmp/x.png").is_err());
    }

    #[test]
    fn parses_portal_color_triples() {
        let mut results = PropMap::new();
        results.insert(
            "color".to_owned(),
            Variant(Box::new((0.5_f64, 0.0_f64, 1.0_f64)) as Box<dyn RefArg>),
        );
        assert_eq!(parse_color_results(&results), Some((128, 0, 255)));
        assert_eq!(unit_to_byte(-1.0), 0);
        assert_eq!(unit_to_byte(f64::NAN), 0);
    }

    #[test]
    fn parses_xdg_pictures_directory() {
        let content = "# comment\nXDG_DESKTOP_DIR=\"$HOME/Desktop\"\nXDG_PICTURES_DIR=\"$HOME/My Pictures\"\n";
        assert_eq!(
            parse_user_dirs_pictures(content, "/home/me").as_deref(),
            Some("/home/me/My Pictures")
        );
        assert_eq!(
            parse_user_dirs_pictures("XDG_DESKTOP_DIR=\"$HOME/Desktop\"", "/home/me"),
            None
        );
    }

    #[test]
    fn keeps_documents_portal_paths_out_of_temp_cleanup() {
        let runtime = Path::new("/run/user/1000");
        assert!(is_temp_or_runtime_path(
            Path::new("/run/user/1000/runecall.png"),
            Path::new("/tmp"),
            Some(runtime)
        ));
        assert!(!is_temp_or_runtime_path(
            Path::new("/run/user/1000/doc/abc/photo.png"),
            Path::new("/tmp"),
            Some(runtime)
        ));
        assert!(!is_temp_or_runtime_path(
            Path::new("/home/me/Pictures/Screenshot.png"),
            Path::new("/tmp"),
            Some(runtime)
        ));
    }

    #[test]
    fn detects_recent_regular_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shot.png");
        std::fs::write(&path, b"png").unwrap();
        assert!(is_recent_regular_file(&path));
        assert!(!is_recent_regular_file(&dir.path().join("missing.png")));
        assert!(!is_recent_regular_file(dir.path()));
    }
}
