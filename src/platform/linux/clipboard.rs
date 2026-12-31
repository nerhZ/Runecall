//! Linux clipboard monitoring and writing (Wayland `wl-clipboard` with X11 `xclip`/`xsel` fallback).
//!
//! Password-manager hints (`x-kde-passwordManagerHint`) and configured denylist window classes
//! are skipped automatically. Writes via `wl-copy` always redirect stdout/stderr to `/dev/null`
//! so `wl-copy`'s background fork does not keep our pipes open.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rune::{AppHandle, Tx};
use sha2::{Digest, Sha256};

use crate::app::{AppState, now_unix};
use crate::clipboard::{
    ClipboardStore, UpsertOutcome, cleanup_orphan_images_with_status, images_dir_for, new_clip_id,
    save_file,
};
use crate::platform::ClipboardCommand;
use crate::platform::png_util::{decode_png, encode_png};

const MAX_CLIP_TEXT_BYTES: usize = 256 * 1024;
const MAX_IMAGE_PNG_BYTES: usize = 8 * 1024 * 1024;

const SELF_COPY_TTL: Duration = Duration::from_secs(3);
const VISIBLE_POLL: Duration = Duration::from_millis(500);
const HIDDEN_POLL: Duration = Duration::from_millis(900);
const WATCH_FAST_EXIT: Duration = Duration::from_secs(2);
const WATCH_RETRY_DELAY: Duration = Duration::from_secs(2);
const WATCH_HEALTHY_RESET: Duration = Duration::from_secs(60);
const MAX_WATCH_RETRIES: u32 = 3;
const WATCH_READER_JOIN_TIMEOUT: Duration = Duration::from_millis(200);
const PASSWORD_MANAGER_MIME: &str = "x-kde-passwordmanagerhint";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WatchEvent {
    Data,
    Sensitive,
    Cleared,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WatchRetry {
    Respawn(Duration),
    FallbackToPoll,
}

enum WorkerMsg {
    Command(ClipboardCommand),
    Watch(WatchEvent),
    WatchExited(Instant),
    Shutdown,
}

struct ShutdownGuard(Sender<WorkerMsg>);

impl Drop for ShutdownGuard {
    fn drop(&mut self) {
        let _ = self.0.send(WorkerMsg::Shutdown);
    }
}

fn parse_watch_event(line: &str) -> WatchEvent {
    match line.trim() {
        "nil" => WatchEvent::Cleared,
        "sensitive" => WatchEvent::Sensitive,
        _ => WatchEvent::Data,
    }
}

fn watch_retry_decision(ran_for: Duration, retries_used: u32) -> WatchRetry {
    if ran_for < WATCH_FAST_EXIT || retries_used >= MAX_WATCH_RETRIES {
        WatchRetry::FallbackToPoll
    } else {
        let shift = retries_used.min(4);
        WatchRetry::Respawn(WATCH_RETRY_DELAY.saturating_mul(1u32 << shift))
    }
}

struct WaylandWatcher {
    child: Child,
    started_at: Instant,
    reader_done: Option<Receiver<()>>,
    reader: Option<thread::JoinHandle<()>>,
}

impl WaylandWatcher {
    fn spawn(sender: Sender<WorkerMsg>) -> Option<Self> {
        let mut child = Command::new("wl-paste")
            .args([
                "--watch",
                "sh",
                "-c",
                "printf '%s\\n' \"${CLIPBOARD_STATE:-data}\"",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let stdout = child.stdout.take()?;
        let (done_tx, done_rx) = mpsc::channel();
        let reader = thread::Builder::new()
            .name("runecall-wl-watch".to_owned())
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                let mut line = String::new();
                loop {
                    line.clear();
                    match reader.read_line(&mut line) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            let event = parse_watch_event(&line);
                            if sender.send(WorkerMsg::Watch(event)).is_err() {
                                let _ = done_tx.send(());
                                return;
                            }
                        }
                    }
                }
                let _ = sender.send(WorkerMsg::WatchExited(Instant::now()));
                let _ = done_tx.send(());
            })
            .ok();
        if reader.is_none() {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        Some(Self {
            child,
            started_at: Instant::now(),
            reader_done: Some(done_rx),
            reader,
        })
    }

    fn ran_for_until(&self, exited_at: Instant) -> Duration {
        exited_at.saturating_duration_since(self.started_at)
    }
}

impl Drop for WaylandWatcher {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        // Pure safe Rust outside Windows: bound the join at 200 ms so a lingering descendant
        // holding stdout cannot deadlock shutdown (if it times out, the reader thread detaches
        // and exits once stdout closes; the fixed `printf` watch command exits immediately).
        if let Some(done_rx) = self.reader_done.take()
            && done_rx.recv_timeout(WATCH_READER_JOIN_TIMEOUT).is_ok()
            && let Some(reader) = self.reader.take()
        {
            let _ = reader.join();
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SelfCopy {
    Text(String),
    Image,
    Files(Vec<String>),
}

#[derive(Clone, Debug)]
struct PendingSelfCopy {
    kind: SelfCopy,
    at: Instant,
}

#[derive(Clone)]
pub struct ClipboardWorker {
    sender: Sender<WorkerMsg>,
    _shutdown: Arc<ShutdownGuard>,
    self_copies: Arc<Mutex<Vec<PendingSelfCopy>>>,
}

impl ClipboardWorker {
    pub fn send(&self, command: ClipboardCommand) {
        let _ = self.sender.send(WorkerMsg::Command(command));
    }

    pub fn expect_self_copy(&self, kind: SelfCopy) {
        let mut guard = self.self_copies.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        guard.retain(|entry| now.duration_since(entry.at) <= SELF_COPY_TTL);
        guard.push(PendingSelfCopy { kind, at: now });
        if guard.len() > 8 {
            let overflow = guard.len() - 8;
            guard.drain(..overflow);
        }
    }

    pub fn cancel_self_copy(&self, kind: &SelfCopy) {
        let mut guard = self.self_copies.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(index) = guard.iter().rposition(|pending| &pending.kind == kind) {
            guard.remove(index);
        }
    }
}

pub fn file_copy_token(paths: &[PathBuf]) -> Vec<String> {
    let mut out: Vec<String> = paths
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

fn consume_self_copy(self_copies: &Mutex<Vec<PendingSelfCopy>>, kind: &SelfCopy) -> bool {
    let mut guard = self_copies.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    guard.retain(|entry| now.duration_since(entry.at) <= SELF_COPY_TTL);
    if let Some(index) = guard.iter().position(|pending| &pending.kind == kind) {
        guard.remove(index);
        true
    } else {
        false
    }
}

fn prune_expired_self_copies(self_copies: &Mutex<Vec<PendingSelfCopy>>) {
    let mut guard = self_copies.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    guard.retain(|entry| now.duration_since(entry.at) <= SELF_COPY_TTL);
}

fn is_denylisted(source_app: &str, denylist: &[String]) -> bool {
    let lower = source_app.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    denylist.iter().any(|entry| {
        let pattern = entry.trim().to_ascii_lowercase();
        !pattern.is_empty() && lower.contains(&pattern)
    })
}

fn encode_uri_list(paths: &[PathBuf]) -> String {
    let mut out = String::new();
    for path in paths {
        if let Ok(url) = url::Url::from_file_path(path) {
            out.push_str(url.as_str());
            out.push_str("\r\n");
        }
    }
    out
}

fn parse_uri_list(raw: &str) -> Vec<String> {
    let mut files = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Ok(url) = url::Url::parse(trimmed)
            && url.scheme() == "file"
            && let Ok(path) = url.to_file_path()
        {
            files.push(path.to_string_lossy().into_owned());
        }
    }
    files
}

fn write_wl_copy(mime: Option<&str>, data: &[u8]) -> Result<(), String> {
    let mut cmd = Command::new("wl-copy");
    if let Some(mime) = mime {
        cmd.args(["--type", mime]);
    }
    // IMPORTANT: stdout/stderr must be null so wl-copy's forked daemon never blocks us.
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| format!("wl-copy failed to start: {err}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(data)
            .map_err(|err| format!("wl-copy write failed: {err}"))?;
    }
    let status = child
        .wait()
        .map_err(|err| format!("wl-copy wait failed: {err}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("wl-copy exited with {status}"))
    }
}

fn write_xclip(mime: &str, data: &[u8]) -> Result<(), String> {
    let mut child = Command::new("xclip")
        .args(["-selection", "clipboard", "-t", mime])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| format!("xclip failed to start: {err}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(data)
            .map_err(|err| format!("xclip write failed: {err}"))?;
    }
    let status = child
        .wait()
        .map_err(|err| format!("xclip wait failed: {err}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("xclip exited with {status}"))
    }
}

pub fn copy_text(text: &str) -> Result<(), String> {
    if super::is_wayland() && super::command_exists("wl-copy") {
        return write_wl_copy(Some("text/plain;charset=utf-8"), text.as_bytes());
    }
    if super::command_exists("xclip") {
        return write_xclip("UTF8_STRING", text.as_bytes());
    }
    if super::command_exists("xsel") {
        let mut child = Command::new("xsel")
            .args(["--clipboard", "--input"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| format!("xsel failed: {err}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(text.as_bytes())
                .map_err(|err| format!("xsel write failed: {err}"))?;
        }
        let status = child
            .wait()
            .map_err(|err| format!("xsel wait failed: {err}"))?;
        return if status.success() {
            Ok(())
        } else {
            Err(format!("xsel exited with {status}"))
        };
    }
    Err("No clipboard tool found (install wl-clipboard or xclip)".to_owned())
}

pub fn copy_image_file(path: &Path) -> Result<(), String> {
    let bytes =
        crate::secure_store::read_bytes_with_format(path, crate::secure_store::LegacyFormat::Png)?
            .ok_or_else(|| format!("Clipboard image missing: {}", path.display()))?;
    if super::is_wayland() && super::command_exists("wl-copy") {
        return write_wl_copy(Some("image/png"), &bytes);
    }
    if super::command_exists("xclip") {
        return write_xclip("image/png", &bytes);
    }
    Err("Copying images requires wl-clipboard or xclip".to_owned())
}

pub fn copy_files(paths: &[PathBuf]) -> Result<(), String> {
    let uri_list = encode_uri_list(paths);
    if uri_list.is_empty() {
        return Err("No valid file paths to copy".to_owned());
    }
    if super::is_wayland() && super::command_exists("wl-copy") {
        return write_wl_copy(Some("text/uri-list"), uri_list.as_bytes());
    }
    if super::command_exists("xclip") {
        return write_xclip("text/uri-list", uri_list.as_bytes());
    }
    Err("Copying files requires wl-clipboard or xclip".to_owned())
}

/// Read the current clipboard text. Returns `Ok(None)` when no text format is present.
pub fn read_text() -> Result<Option<String>, String> {
    let types = read_clipboard_types();
    let Some(mime) = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"]
        .into_iter()
        .find(|mime| types.iter().any(|kind| kind == mime))
    else {
        return Ok(None);
    };
    let Some(raw) = read_clipboard_mime_limited(mime, MAX_CLIP_TEXT_BYTES) else {
        return Ok(None);
    };
    if raw.is_empty() {
        return Ok(None);
    }
    Ok(Some(String::from_utf8_lossy(&raw).into_owned()))
}

fn read_clipboard_types() -> Vec<String> {
    if super::is_wayland() && super::command_exists("wl-paste") {
        if let Ok(out) = super::run_output("wl-paste", &["--list-types"])
            && out.status.success()
        {
            return String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(|l| l.trim().to_owned())
                .filter(|l| !l.is_empty())
                .collect();
        }
    } else if super::command_exists("xclip")
        && let Ok(out) =
            super::run_output("xclip", &["-selection", "clipboard", "-t", "TARGETS", "-o"])
        && out.status.success()
    {
        return String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(|l| l.trim().to_owned())
            .filter(|l| !l.is_empty())
            .collect();
    }
    Vec::new()
}

/// Pick the clipboard MIME type to capture in priority order: files, images, then text.
/// Returns `(hash tag, MIME type, size limit)`.
fn selected_mime(types: &[String], allow_images: bool) -> Option<(u8, &'static str, usize)> {
    if types.iter().any(|t| t == "text/uri-list") {
        return Some((b'f', "text/uri-list", MAX_CLIP_TEXT_BYTES));
    }
    if allow_images && types.iter().any(|t| t == "image/png") {
        return Some((b'i', "image/png", MAX_IMAGE_PNG_BYTES));
    }
    if types.iter().any(|t| t == "text/plain;charset=utf-8") {
        return Some((b't', "text/plain;charset=utf-8", MAX_CLIP_TEXT_BYTES));
    }
    if types.iter().any(|t| t == "UTF8_STRING") {
        return Some((b't', "UTF8_STRING", MAX_CLIP_TEXT_BYTES));
    }
    if types.iter().any(|t| t == "text/plain") {
        return Some((b't', "text/plain", MAX_CLIP_TEXT_BYTES));
    }
    None
}

/// Read a clipboard MIME payload without buffering more than `limit` bytes.
fn read_clipboard_mime_limited(mime: &str, limit: usize) -> Option<Vec<u8>> {
    let mut cmd = if super::is_wayland() && super::command_exists("wl-paste") {
        let mut c = Command::new("wl-paste");
        c.args(["--no-newline", "--type", mime]);
        c
    } else if super::command_exists("xclip") {
        let mut c = Command::new("xclip");
        c.args(["-selection", "clipboard", "-t", mime, "-o"]);
        c
    } else {
        return None;
    };
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let stdout = child.stdout.take()?;
    let mut buf = Vec::with_capacity(limit.min(64 * 1024).saturating_add(1));
    let read = stdout.take(limit as u64 + 1).read_to_end(&mut buf);
    if read.is_err() || buf.len() > limit {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    let status = child.wait().ok()?;
    status.success().then_some(buf)
}

fn hash_bytes(tag: u8, bytes: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update([tag]);
    hasher.update(bytes);
    hasher.finalize().into()
}

/// Hash the current clipboard contents without recording them, used to resync after a pause.
fn current_clipboard_hash(allow_images: bool) -> Option<[u8; 32]> {
    let types = read_clipboard_types();
    if types.is_empty()
        || types
            .iter()
            .any(|t| t.eq_ignore_ascii_case(PASSWORD_MANAGER_MIME))
    {
        return None;
    }
    let (tag, mime, limit) = selected_mime(&types, allow_images)?;
    let raw = read_clipboard_mime_limited(mime, limit)?;
    if raw.is_empty() {
        return None;
    }
    Some(hash_bytes(tag, &raw))
}

fn persist(
    store: &ClipboardStore,
    path: Option<&PathBuf>,
    known_images: &mut std::collections::HashSet<String>,
    cleanup_pending: &mut bool,
) {
    let Some(path) = path else {
        return;
    };
    if !store.is_persist_enabled() {
        return;
    }
    let entries = store.read().entries.clone();
    let current_images: std::collections::HashSet<String> = entries
        .iter()
        .filter_map(|e| e.image_file.clone())
        .collect();
    if let Err(err) = save_file(path, &entries) {
        eprintln!("runecall: clipboard: {err}");
        // Keep tracking newly added image files even when save failed, so a later delete still
        // triggers orphan cleanup on the next successful persist.
        known_images.extend(current_images);
        return;
    }
    let image_removed = known_images
        .iter()
        .any(|name| !current_images.contains(name));
    *known_images = current_images;
    if image_removed || *cleanup_pending {
        let images_dir = images_dir_for(path);
        match cleanup_orphan_images_with_status(&images_dir, &entries) {
            Ok((_, had_error)) => *cleanup_pending = had_error,
            Err(err) => {
                *cleanup_pending = true;
                eprintln!("runecall: clipboard images: {err}");
            }
        }
    }
}

/// One-time migration: encrypt legacy plaintext `clipboard.json` and referenced image files.
fn migrate_plaintext_storage(store: &ClipboardStore, path: Option<&PathBuf>) {
    let Some(path) = path else {
        return;
    };
    if !store.is_persist_enabled() {
        return;
    }
    if let Err(err) = crate::secure_store::migrate_file_if_plaintext_with_format(
        path,
        crate::secure_store::LegacyFormat::Json,
    ) {
        eprintln!("runecall: clipboard migration: {err}");
    }
    let images_dir = images_dir_for(path);
    let entries = store.read().entries.clone();
    for clip in entries {
        let Some(file) = clip.image_file.as_deref() else {
            continue;
        };
        if !crate::clipboard::is_safe_image_filename(file) {
            continue;
        }
        let image_path = images_dir.join(file);
        if let Err(err) = crate::secure_store::migrate_file_if_plaintext_with_format(
            &image_path,
            crate::secure_store::LegacyFormat::Png,
        ) {
            eprintln!("runecall: clipboard image migration: {err}");
        }
    }
}

fn store_image_capture(
    store: &ClipboardStore,
    images_dir: &Path,
    width: u32,
    height: u32,
    rgba: &[u8],
    source_app: Option<String>,
) -> Result<UpsertOutcome, String> {
    let png = encode_png(width, height, rgba)?;
    if png.len() > MAX_IMAGE_PNG_BYTES {
        return Err("image is too large to store".to_owned());
    }
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut mix = |bytes: &[u8]| {
        for &byte in bytes {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    mix(&width.to_le_bytes());
    mix(&height.to_le_bytes());
    mix(rgba);
    let file_name = format!("img-{hash:016x}.png");
    std::fs::create_dir_all(images_dir)
        .map_err(|err| format!("could not create {}: {err}", images_dir.display()))?;
    let target = images_dir.join(&file_name);
    if !target.exists() {
        crate::secure_store::write_encrypted(&target, &png)
            .map_err(|err| format!("could not store image: {err}"))?;
    } else {
        crate::platform::validate_png_capture_file(&target, width, height, rgba)
            .map_err(|err| format!("could not validate stored image: {err}"))?;
        if let Err(err) = crate::secure_store::migrate_file_if_plaintext_with_format(
            &target,
            crate::secure_store::LegacyFormat::Png,
        ) {
            return Err(format!("could not migrate stored image: {err}"));
        }
        crate::platform::validate_png_capture_file(&target, width, height, rgba)
            .map_err(|err| format!("could not validate stored image: {err}"))?;
    }
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    Ok(store.upsert_image_with_source(
        new_clip_id(millis),
        file_name,
        width,
        height,
        now_unix(),
        source_app,
    ))
}

fn notify_changed(handle: &AppHandle<AppState>) {
    handle.update(|s: &mut AppState, _tx: &mut Tx| s.on_clipboard_changed());
}

pub fn spawn_worker(
    handle: AppHandle<AppState>,
    store: Arc<ClipboardStore>,
    paused: Arc<AtomicBool>,
    overlay_visible: Arc<AtomicBool>,
    path: Option<PathBuf>,
    denylist: Vec<String>,
) -> ClipboardWorker {
    let (sender, receiver) = mpsc::channel();
    let watch_sender = sender.clone();
    let shutdown = Arc::new(ShutdownGuard(sender.clone()));
    let self_copies: Arc<Mutex<Vec<PendingSelfCopy>>> = Arc::new(Mutex::new(Vec::new()));
    let worker_self_copies = Arc::clone(&self_copies);
    let spawned = thread::Builder::new()
        .name("runecall-clipboard".to_owned())
        .spawn(move || {
            worker_loop(
                receiver,
                watch_sender,
                handle,
                worker_self_copies,
                store,
                paused,
                overlay_visible,
                path,
                denylist,
            );
        });
    if let Err(err) = spawned {
        eprintln!("runecall: could not start clipboard worker: {err}");
    }
    ClipboardWorker {
        sender,
        _shutdown: shutdown,
        self_copies,
    }
}

#[allow(clippy::too_many_arguments)]
fn capture_current_clipboard(
    handle: &AppHandle<AppState>,
    self_copies: &Mutex<Vec<PendingSelfCopy>>,
    store: &ClipboardStore,
    paused: &AtomicBool,
    overlay_visible: &AtomicBool,
    path: Option<&PathBuf>,
    images_dir: Option<&PathBuf>,
    denylist: &[String],
    known_images: &mut std::collections::HashSet<String>,
    cleanup_pending: &mut bool,
    last_hash: &mut Option<[u8; 32]>,
) {
    if paused.load(Ordering::Acquire) {
        return;
    }
    prune_expired_self_copies(self_copies);

    let types = read_clipboard_types();
    if types.is_empty()
        || types
            .iter()
            .any(|t| t.eq_ignore_ascii_case(PASSWORD_MANAGER_MIME))
    {
        return;
    }
    let Some((tag, mime, limit)) = selected_mime(&types, images_dir.is_some()) else {
        return;
    };
    let Some(raw) = read_clipboard_mime_limited(mime, limit) else {
        return;
    };
    if raw.is_empty() {
        return;
    }
    let hash = hash_bytes(tag, &raw);
    if *last_hash == Some(hash) {
        return;
    }
    *last_hash = Some(hash);

    // Only query the compositor once the clipboard content actually changed.
    let source_app = if !overlay_visible.load(Ordering::Acquire) {
        super::windows::active_window_class()
    } else {
        None
    };
    if let Some(app) = &source_app
        && is_denylisted(app, denylist)
    {
        // Do not advance last_hash for denied content: copying the same text later from an
        // allowed app must still be captured.
        *last_hash = None;
        return;
    }

    let now = now_unix();
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    match tag {
        b'f' => {
            let files = parse_uri_list(&String::from_utf8_lossy(&raw));
            if files.is_empty() {
                return;
            }
            let mut token = files.clone();
            token.sort();
            if consume_self_copy(self_copies, &SelfCopy::Files(token)) {
                return;
            }
            let outcome =
                store.upsert_files_with_source(new_clip_id(millis), files, now, source_app);
            if matches!(outcome, UpsertOutcome::Added(_) | UpsertOutcome::Deduped(_)) {
                persist(store, path, known_images, cleanup_pending);
                notify_changed(handle);
            }
        }
        b'i' => {
            let Some(dir) = images_dir else {
                return;
            };
            if consume_self_copy(self_copies, &SelfCopy::Image) {
                return;
            }
            if let Ok((w, h, rgba)) = decode_png(&raw)
                && matches!(
                    store_image_capture(store, dir, w, h, &rgba, source_app),
                    Ok(UpsertOutcome::Added(_) | UpsertOutcome::Deduped(_))
                )
            {
                persist(store, path, known_images, cleanup_pending);
                notify_changed(handle);
            }
        }
        b't' => {
            let text = String::from_utf8_lossy(&raw).into_owned();
            if text.trim().is_empty() {
                return;
            }
            if consume_self_copy(self_copies, &SelfCopy::Text(text.clone())) {
                return;
            }
            let outcome = store.upsert_with_source(new_clip_id(millis), text, now, source_app);
            if matches!(outcome, UpsertOutcome::Added(_) | UpsertOutcome::Deduped(_)) {
                persist(store, path, known_images, cleanup_pending);
                notify_changed(handle);
            }
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn worker_loop(
    rx: Receiver<WorkerMsg>,
    watch_sender: Sender<WorkerMsg>,
    handle: AppHandle<AppState>,
    self_copies: Arc<Mutex<Vec<PendingSelfCopy>>>,
    store: Arc<ClipboardStore>,
    paused: Arc<AtomicBool>,
    overlay_visible: Arc<AtomicBool>,
    path: Option<PathBuf>,
    denylist: Vec<String>,
) {
    migrate_plaintext_storage(&store, path.as_ref());
    let mut known_images: std::collections::HashSet<String> = store
        .read()
        .entries
        .iter()
        .filter_map(|e| e.image_file.clone())
        .collect();
    let mut cleanup_pending = false;
    if let Some(p) = path.as_ref()
        && store.is_persist_enabled()
    {
        let entries = store.read().entries.clone();
        match cleanup_orphan_images_with_status(&images_dir_for(p), &entries) {
            Ok((_, had_error)) => cleanup_pending = had_error,
            Err(_) => cleanup_pending = true,
        }
    }
    let images_dir = path.as_ref().map(|p| images_dir_for(p));
    let mut last_hash: Option<[u8; 32]> = None;

    let mut watcher = if super::is_wayland() && super::command_exists("wl-paste") {
        WaylandWatcher::spawn(watch_sender.clone())
    } else {
        None
    };
    let mut allow_watch_retry = watcher.is_some();
    let mut watch_retries_used: u32 = 0;
    let mut retry_at: Option<Instant> = None;

    loop {
        let mut need_persist = false;
        let mut saw_command = false;
        let mut saw_wake = false;
        let mut should_capture = false;
        let mut watch_exited_at: Option<Instant> = None;
        let mut should_shutdown = false;

        let handle_msg = |msg: WorkerMsg,
                          need_persist: &mut bool,
                          saw_command: &mut bool,
                          saw_wake: &mut bool,
                          should_capture: &mut bool,
                          watch_exited_at: &mut Option<Instant>,
                          should_shutdown: &mut bool,
                          last_hash: &mut Option<[u8; 32]>| {
            match msg {
                WorkerMsg::Command(ClipboardCommand::Persist) => {
                    *need_persist = true;
                    *saw_command = true;
                }
                WorkerMsg::Command(ClipboardCommand::Resume) => {
                    // Never backfill copies made while paused: resync to current clipboard first.
                    *last_hash = current_clipboard_hash(images_dir.is_some());
                    *need_persist = true;
                    *saw_command = true;
                }
                WorkerMsg::Command(ClipboardCommand::Wake) => {
                    *saw_wake = true;
                }
                WorkerMsg::Watch(WatchEvent::Data) => {
                    *should_capture = true;
                }
                WorkerMsg::Watch(WatchEvent::Cleared) => {
                    *last_hash = None;
                    *should_capture = false;
                }
                WorkerMsg::Watch(WatchEvent::Sensitive) => {
                    *should_capture = false;
                }
                WorkerMsg::WatchExited(at) => {
                    *watch_exited_at = Some(at);
                }
                WorkerMsg::Shutdown => {
                    *should_shutdown = true;
                }
            }
        };

        let timed_out = if watcher.is_some() {
            match rx.recv() {
                Ok(msg) => {
                    handle_msg(
                        msg,
                        &mut need_persist,
                        &mut saw_command,
                        &mut saw_wake,
                        &mut should_capture,
                        &mut watch_exited_at,
                        &mut should_shutdown,
                        &mut last_hash,
                    );
                    false
                }
                Err(_) => break,
            }
        } else if let Some(deadline) = retry_at {
            if Instant::now() >= deadline {
                retry_at = None;
                watcher = WaylandWatcher::spawn(watch_sender.clone());
                if watcher.is_none() {
                    allow_watch_retry = false;
                }
                continue;
            }
            let wait = deadline.saturating_duration_since(Instant::now());
            match rx.recv_timeout(wait) {
                Ok(msg) => {
                    handle_msg(
                        msg,
                        &mut need_persist,
                        &mut saw_command,
                        &mut saw_wake,
                        &mut should_capture,
                        &mut watch_exited_at,
                        &mut should_shutdown,
                        &mut last_hash,
                    );
                    if Instant::now() >= deadline && !should_shutdown && watch_exited_at.is_none() {
                        retry_at = None;
                        watcher = WaylandWatcher::spawn(watch_sender.clone());
                        if watcher.is_none() {
                            allow_watch_retry = false;
                        }
                    }
                    false
                }
                Err(RecvTimeoutError::Timeout) => {
                    retry_at = None;
                    watcher = WaylandWatcher::spawn(watch_sender.clone());
                    if watcher.is_none() {
                        allow_watch_retry = false;
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            let interval = if overlay_visible.load(Ordering::Acquire) {
                VISIBLE_POLL
            } else {
                HIDDEN_POLL
            };
            match rx.recv_timeout(interval) {
                Ok(msg) => {
                    handle_msg(
                        msg,
                        &mut need_persist,
                        &mut saw_command,
                        &mut saw_wake,
                        &mut should_capture,
                        &mut watch_exited_at,
                        &mut should_shutdown,
                        &mut last_hash,
                    );
                    false
                }
                Err(RecvTimeoutError::Timeout) => true,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        };

        while let Ok(msg) = rx.try_recv() {
            handle_msg(
                msg,
                &mut need_persist,
                &mut saw_command,
                &mut saw_wake,
                &mut should_capture,
                &mut watch_exited_at,
                &mut should_shutdown,
                &mut last_hash,
            );
        }
        if let Some(exited_at) = watch_exited_at
            && let Some(exited) = watcher.take()
        {
            let ran_for = exited.ran_for_until(exited_at);
            drop(exited);
            if ran_for >= WATCH_HEALTHY_RESET {
                watch_retries_used = 0;
            }
            if !should_shutdown && allow_watch_retry {
                match watch_retry_decision(ran_for, watch_retries_used) {
                    WatchRetry::Respawn(delay) => {
                        watch_retries_used = watch_retries_used.saturating_add(1);
                        retry_at = Some(Instant::now() + delay);
                    }
                    WatchRetry::FallbackToPoll => {
                        allow_watch_retry = false;
                        retry_at = None;
                    }
                }
            } else {
                allow_watch_retry = false;
                retry_at = None;
            }
        }
        if need_persist {
            persist(
                &store,
                path.as_ref(),
                &mut known_images,
                &mut cleanup_pending,
            );
        }
        if should_shutdown {
            break;
        }
        let poll_on_wake = saw_wake && watcher.is_none();
        if saw_command && !should_capture && !poll_on_wake {
            continue;
        }
        if timed_out || should_capture || poll_on_wake {
            capture_current_clipboard(
                &handle,
                &self_copies,
                &store,
                &paused,
                &overlay_visible,
                path.as_ref(),
                images_dir.as_ref(),
                &denylist,
                &mut known_images,
                &mut cleanup_pending,
                &mut last_hash,
            );
        }
    }
    drop(watcher);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri_list_roundtrip_handles_spaces() {
        let paths = vec![
            PathBuf::from("/tmp/hello world.txt"),
            PathBuf::from("/home/user/a.png"),
        ];
        let encoded = encode_uri_list(&paths);
        let decoded = parse_uri_list(&encoded);
        assert_eq!(
            decoded,
            vec![
                "/tmp/hello world.txt".to_owned(),
                "/home/user/a.png".to_owned()
            ]
        );
    }

    #[test]
    fn denylist_matches_case_insensitively() {
        let list = vec!["keepass".to_owned(), "1Password".to_owned()];
        assert!(is_denylisted("KeePassXC", &list));
        assert!(is_denylisted("1password", &list));
        assert!(!is_denylisted("kitty", &list));
    }

    #[test]
    fn selected_mime_prefers_files_then_images_then_utf8_text() {
        let files = vec![
            "text/plain;charset=utf-8".to_owned(),
            "text/uri-list".to_owned(),
        ];
        assert_eq!(
            selected_mime(&files, true).map(|m| m.1),
            Some("text/uri-list")
        );
        let image_and_text = vec!["text/plain".to_owned(), "image/png".to_owned()];
        assert_eq!(
            selected_mime(&image_and_text, true).map(|m| m.1),
            Some("image/png")
        );
        assert_eq!(
            selected_mime(&image_and_text, false).map(|m| m.1),
            Some("text/plain")
        );
        let text = vec!["text/plain".to_owned(), "UTF8_STRING".to_owned()];
        assert_eq!(selected_mime(&text, true).map(|m| m.1), Some("UTF8_STRING"));
        assert!(selected_mime(&[], true).is_none());
    }

    #[test]
    fn regression_image_capture_preserves_damaged_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let images = dir.path().join("clipboard-images");
        let store = ClipboardStore::new(Vec::new());
        let rgba = vec![255u8, 0, 0, 255, 0, 255, 0, 255];
        store_image_capture(&store, &images, 2, 1, &rgba, None).unwrap();
        let file = store.read().entries[0].image_file.clone().unwrap();
        let target = images.join(file);
        let assert_rejected = |bytes: &[u8]| {
            std::fs::write(&target, bytes).unwrap();
            let before = std::fs::read(&target).unwrap();
            assert!(store_image_capture(&store, &images, 2, 1, &rgba, None).is_err());
            assert_eq!(std::fs::read(&target).unwrap(), before);
            assert_eq!(store.len(), 1);
        };

        let mut damaged_header = crate::secure_store::encrypt_bytes(b"not a png").unwrap();
        damaged_header[0] ^= 0x01;
        assert_rejected(&damaged_header);

        let mut damaged_tag = crate::secure_store::encrypt_bytes(b"not a png").unwrap();
        let last = damaged_tag.len() - 1;
        damaged_tag[last] ^= 0x01;
        assert_rejected(&damaged_tag);
        assert_rejected(b"");

        let different = encode_png(2, 1, &[0, 0, 255, 255, 255, 255, 255, 255]).unwrap();
        assert_rejected(&different);

        let matching = encode_png(2, 1, &rgba).unwrap();
        std::fs::write(&target, &matching).unwrap();
        assert!(matches!(
            store_image_capture(&store, &images, 2, 1, &rgba, None).unwrap(),
            UpsertOutcome::Deduped(_)
        ));
        assert!(crate::secure_store::is_encrypted(
            &std::fs::read(&target).unwrap()
        ));
        assert_eq!(store.len(), 1);
    }

    #[test]
    fn wayland_watch_event_and_retry_helpers() {
        assert_eq!(parse_watch_event("data\n"), WatchEvent::Data);
        assert_eq!(parse_watch_event("sensitive\n"), WatchEvent::Sensitive);
        assert_eq!(parse_watch_event("nil\n"), WatchEvent::Cleared);
        assert_eq!(parse_watch_event(""), WatchEvent::Data);
        assert_eq!(
            watch_retry_decision(Duration::from_millis(200), 0),
            WatchRetry::FallbackToPoll
        );
        assert_eq!(
            watch_retry_decision(Duration::from_secs(10), 0),
            WatchRetry::Respawn(Duration::from_secs(2))
        );
        assert_eq!(
            watch_retry_decision(Duration::from_secs(10), 1),
            WatchRetry::Respawn(Duration::from_secs(4))
        );
        assert_eq!(
            watch_retry_decision(Duration::from_secs(10), 2),
            WatchRetry::Respawn(Duration::from_secs(8))
        );
        assert_eq!(
            watch_retry_decision(Duration::from_secs(10), MAX_WATCH_RETRIES),
            WatchRetry::FallbackToPoll
        );
    }
}
