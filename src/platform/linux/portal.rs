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

fn portal_owner(connection: &Connection) -> Result<Option<String>, String> {
    let proxy = connection.with_proxy(DBUS_DEST, DBUS_PATH, Duration::from_secs(1));
    let call: Result<(String,), dbus::Error> =
        proxy.method_call(DBUS_DEST, "GetNameOwner", (PORTAL_DEST,));
    match call {
        Ok((owner,)) => Ok(Some(owner)),
        Err(err) if err.name() == Some("org.freedesktop.DBus.Error.NameHasNoOwner") => Ok(None),
        Err(err) => Err(format!("Could not query the desktop portal owner: {err}")),
    }
}

fn response_outcome(response: u32, results: PropMap) -> Result<Option<PropMap>, String> {
    match response {
        0 => Ok(Some(results)),
        1 => Ok(None),
        other => Err(format!("Desktop portal request failed (response {other})")),
    }
}

fn poll_response(rx: &mpsc::Receiver<(u32, PropMap)>) -> Option<Result<Option<PropMap>, String>> {
    match rx.try_recv() {
        Ok((response, results)) => Some(response_outcome(response, results)),
        Err(mpsc::TryRecvError::Disconnected) => {
            Some(Err("Desktop portal response channel closed".to_owned()))
        }
        Err(mpsc::TryRecvError::Empty) => None,
    }
}

fn drain_before_error(
    connection: &Connection,
    rx: &mpsc::Receiver<(u32, PropMap)>,
) -> Option<Result<Option<PropMap>, String>> {
    for _ in 0..64 {
        if let Some(outcome) = poll_response(rx) {
            return Some(outcome);
        }
        match connection.process(Duration::ZERO) {
            Ok(true) => {}
            _ => break,
        }
    }
    poll_response(rx)
}

fn wait_for_response(
    connection: &Connection,
    handle_path: &str,
    rx: &mpsc::Receiver<(u32, PropMap)>,
    expected_owner: &str,
    cancel: &CaptureCancel,
    epoch: u64,
) -> Result<Option<PropMap>, String> {
    let deadline = Instant::now() + PORTAL_RESPONSE_TIMEOUT;
    let mut next_owner_check = Instant::now() + PORTAL_OWNER_CHECK_INTERVAL;
    let mut owner_errors = 0u32;
    loop {
        if cancel.epoch() != epoch {
            close_request(connection, handle_path);
            return Ok(None);
        }
        if let Some(outcome) = poll_response(rx) {
            return outcome;
        }
        let now = Instant::now();
        if now >= deadline {
            if let Some(outcome) = drain_before_error(connection, rx) {
                return outcome;
            }
            close_request(connection, handle_path);
            return Err("Timed out waiting for the desktop portal".to_owned());
        }
        if now >= next_owner_check {
            match portal_owner(connection) {
                Ok(Some(owner)) if owner == expected_owner => {
                    owner_errors = 0;
                }
                Ok(Some(_)) => {
                    if let Some(outcome) = drain_before_error(connection, rx) {
                        return outcome;
                    }
                    return Err(
                        "The desktop portal restarted while waiting for a response".to_owned()
                    );
                }
                Ok(None) => {
                    if let Some(outcome) = drain_before_error(connection, rx) {
                        return outcome;
                    }
                    return Err("The desktop portal closed while waiting for a response".to_owned());
                }
                Err(err) => {
                    owner_errors += 1;
                    if owner_errors >= 2 {
                        if let Some(outcome) = drain_before_error(connection, rx) {
                            return outcome;
                        }
                        return Err(err);
                    }
                }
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

    let owner_before = portal_owner(&connection).ok().flatten();
    let portal = connection.with_proxy(PORTAL_DEST, PORTAL_PATH, PORTAL_METHOD_TIMEOUT);
    let (handle,): (DbusPath<'static>,) =
        match portal.method_call(SCREENSHOT_INTERFACE, method, ("", options)) {
            Ok(value) => value,
            Err(err) => {
                let _ = connection.remove_match(match_token);
                return Err(format!("Desktop portal {method} request failed: {err}"));
            }
        };

    let expected_owner = match portal_owner(&connection) {
        Ok(Some(after)) => {
            if owner_before
                .as_deref()
                .is_some_and(|before| before != after)
            {
                let _ = connection.remove_match(match_token);
                return Err("The desktop portal restarted while starting the request".to_owned());
            }
            after
        }
        Ok(None) => {
            let _ = connection.remove_match(match_token);
            return Err("The desktop portal closed while starting the request".to_owned());
        }
        Err(err) => {
            let _ = connection.remove_match(match_token);
            return Err(err);
        }
    };

    let handle_path = handle.to_string();
    if handle_path != expected_path {
        match target_path.lock() {
            Ok(mut target) => *target = handle_path.clone(),
            Err(err) => *err.into_inner() = handle_path.clone(),
        }
    }

    let response = wait_for_response(
        &connection,
        &handle_path,
        &rx,
        &expected_owner,
        cancel,
        epoch,
    );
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
        return Err("The portal screenshot file exceeds the 64 MiB limit".to_owned());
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

fn pictures_dir_from(home: &Path, config_home: &Path) -> PathBuf {
    let home_text = home.to_string_lossy();
    if let Ok(content) = std::fs::read_to_string(config_home.join("user-dirs.dirs"))
        && let Some(dir) = parse_user_dirs_pictures(&content, &home_text)
    {
        return PathBuf::from(dir);
    }
    home.join("Pictures")
}

fn configured_pictures_dir(home: &Path) -> PathBuf {
    let config_home = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    pictures_dir_from(home, &config_home)
}

fn screenshot_cleanup_eligible(path: &Path, home: &Path, pictures: &Path) -> bool {
    if pictures.is_dir() && path.starts_with(pictures) {
        return true;
    }
    if path.starts_with(home.join("Screenshots")) {
        return true;
    }
    !pictures.is_dir() && path.parent() == Some(home)
}

fn canonical_existing(path: &Path) -> Option<PathBuf> {
    if path.as_os_str().is_empty() {
        return None;
    }
    std::fs::canonicalize(path).ok()
}

fn is_temp_or_runtime_path(path: &Path, temp: &Path, runtime: Option<&Path>) -> bool {
    if !temp.as_os_str().is_empty() && path.starts_with(temp) {
        return true;
    }
    runtime.is_some_and(|dir| {
        // Keep files exposed through the Documents portal (`$XDG_RUNTIME_DIR/doc`).
        // The cleanup caller supplies canonical paths; resolve `doc` as well when
        // it exists so a symlinked Documents directory cannot bypass the exclusion.
        let doc = canonical_existing(&dir.join("doc")).unwrap_or_else(|| dir.join("doc"));
        !dir.as_os_str().is_empty() && path.starts_with(dir) && !path.starts_with(doc)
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
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    let home = std::env::var_os("HOME").map(PathBuf::from);
    cleanup_portal_screenshot_with_context(path, &temp, runtime.as_deref(), home.as_deref());
}

fn cleanup_portal_screenshot_with_context(
    path: &Path,
    temp: &Path,
    runtime: Option<&Path>,
    home: Option<&Path>,
) {
    // Resolve both the candidate and every containment root before comparing
    // them. In particular, lexical `root/../outside` must never make an
    // outside file eligible for deletion. Failure to resolve is fail-closed.
    let Some(path) = canonical_existing(path) else {
        return;
    };
    let temp = canonical_existing(temp);
    let runtime = runtime.and_then(canonical_existing);
    let in_desktop_pictures = home.and_then(|home| {
        let canonical_home = canonical_existing(home)?;
        let pictures = configured_pictures_dir(home);
        let canonical_pictures = canonical_existing(&pictures).unwrap_or(pictures);
        Some(screenshot_cleanup_eligible(
            &path,
            &canonical_home,
            &canonical_pictures,
        ))
    });
    if is_temp_or_runtime_path(
        &path,
        temp.as_deref().unwrap_or_else(|| Path::new("")),
        runtime.as_deref(),
    ) || (in_desktop_pictures.unwrap_or(false) && is_recent_regular_file(&path))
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
    fn regression_linux_empty_runtime_dir_does_not_match_every_path() {
        assert!(!is_temp_or_runtime_path(
            Path::new("/home/alice/important.png"),
            Path::new("/tmp"),
            Some(Path::new(""))
        ));
    }

    #[test]
    fn regression_linux_empty_temp_dir_does_not_match_every_path() {
        assert!(!is_temp_or_runtime_path(
            Path::new("/home/alice/important.png"),
            Path::new(""),
            None,
        ));
    }

    #[test]
    fn regression_linux_empty_temp_dir_preserves_unrelated_file() {
        let dir = tempfile::tempdir().unwrap();
        let important = dir.path().join("important.png");
        std::fs::write(&important, b"important").unwrap();
        cleanup_portal_screenshot_with_context(&important, Path::new(""), None, None);
        assert!(important.exists());

        let cleaned = dir.path().join("cleaned.png");
        std::fs::write(&cleaned, b"screenshot").unwrap();
        cleanup_portal_screenshot_with_context(&cleaned, dir.path(), None, None);
        assert!(!cleaned.exists());
    }

    #[test]
    fn regression_linux_temp_parent_alias_preserves_sibling() {
        let dir = tempfile::tempdir().unwrap();
        let temp = dir.path().join("tmp");
        std::fs::create_dir(&temp).unwrap();
        let important = dir.path().join("important.png");
        std::fs::write(&important, b"important").unwrap();
        let alias = temp.join("..").join("important.png");

        cleanup_portal_screenshot_with_context(&alias, &temp, None, None);
        assert!(important.exists());
    }

    #[test]
    fn regression_linux_runtime_parent_alias_and_doc_exclusion() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = dir.path().join("runtime");
        std::fs::create_dir(&runtime).unwrap();
        let important = dir.path().join("important.png");
        std::fs::write(&important, b"important").unwrap();
        let alias = runtime.join("..").join("important.png");
        cleanup_portal_screenshot_with_context(&alias, Path::new(""), Some(&runtime), None);
        assert!(important.exists());

        let doc = runtime.join("doc");
        std::fs::create_dir(&doc).unwrap();
        let document = doc.join("photo.png");
        std::fs::write(&document, b"document").unwrap();
        let doc_alias = runtime.join("doc").join("..").join("doc").join("photo.png");
        cleanup_portal_screenshot_with_context(&doc_alias, Path::new(""), Some(&runtime), None);
        assert!(document.exists());

        let cleaned = runtime.join("cleaned.png");
        std::fs::write(&cleaned, b"screenshot").unwrap();
        cleanup_portal_screenshot_with_context(&cleaned, Path::new(""), Some(&runtime), None);
        assert!(!cleaned.exists());
    }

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
    fn detects_fallback_screenshot_locations() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let pictures = home.join("Pictures");
        assert!(screenshot_cleanup_eligible(
            &home.join("shot.png"),
            home,
            &pictures
        ));
        assert!(!screenshot_cleanup_eligible(
            &home.join("Documents/shot.png"),
            home,
            &pictures
        ));
        assert!(screenshot_cleanup_eligible(
            &home.join("Screenshots/shot.png"),
            home,
            &pictures
        ));
        std::fs::create_dir_all(&pictures).unwrap();
        assert!(!screenshot_cleanup_eligible(
            &home.join("shot.png"),
            home,
            &pictures
        ));
        assert!(screenshot_cleanup_eligible(
            &home.join("Pictures/shot.png"),
            home,
            &pictures
        ));
        assert!(screenshot_cleanup_eligible(
            &home.join("Pictures/Screenshots/shot.png"),
            home,
            &pictures
        ));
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
