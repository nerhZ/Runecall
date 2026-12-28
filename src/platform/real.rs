//! Native host backed by the retained Rune window.
//!
//! Owns the Rune window, fixed-top placement, entrance scheduling, Start Menu/icon workers,
//! `commands.toml` watcher, shell launching, foreground restoration, window switching, and the
//! clipboard worker handle.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant};

use rune::{
    Align, AppHandle, DisplayTarget, OverlayHandle, OverlayPlacement, Pixels, ScreenEdge, Shortcut,
    ShortcutId, Tx,
};

use runecall_plugin_proto::rpc::{
    HttpFetchParams, HttpFetchResult, OAuthAuthorizeParams, OAuthTokenParams, OAuthTokenResult,
    RpcError,
};
use runecall_plugin_proto::ui::RenderFrame;

use crate::app::AppState;
use crate::catalog;
use crate::clipboard::ClipboardStore;
use crate::model::{FileEntry, HotkeyTarget, LaunchTarget, SystemAction, WindowEntry};
#[cfg(target_os = "linux")]
use crate::platform::hotkey_tracker::{AsyncHotkeyTracker, RegistrationOutcome};
#[cfg(target_os = "linux")]
use crate::platform::linux as native;
#[cfg(windows)]
use crate::platform::windows as native;
use crate::platform::{HotkeyError, HotkeyErrorKind};
use crate::plugins::artwork::{
    PluginArtworkRequest, PluginArtworkResult, artwork_generation_is_stale, load_artwork,
};
use crate::plugins::host::{PluginHostServices, PluginManager, PluginSession};
use crate::plugins::http::{CurlHttpFetcher, HttpFetcher};
use crate::plugins::oauth::{
    DEFAULT_TIMEOUT, OAuthTokenLookup, PkceAuthorizeInput, authorize_pkce, get_or_refresh_token,
};
use crate::plugins::store::PluginStore;
use crate::plugins::{
    DiscoveredPlugin, PluginHostEvent, PluginHostRequest, PluginIssue, PluginPaths,
};

use crate::platform::{
    AppUninstallRequest, CaptureCancel, ClipImageKind, ClipImageRequest, ClipboardCommand,
    FilePreviewRequest, FileScanRequest, FileWatchRequest, IconRequest, LauncherMonitor,
    OcrRequest, PrivilegedScanRequest, RegionCapture, ScriptRunRequest, ScriptRunResult, UiHost,
    UninstallOutcome,
};
use crate::theme;
use crate::tray::{self, TraySlot};
use crate::watcher::{self, CommandsWatcher, FileWatcher};
use native::clipboard::{self as win_clipboard, ClipboardWorker};
use native::{
    audio, brightness, icons, input, media as win_media, memory, shell, shortcut, system,
    uninstall, windows as win_windows,
};

struct ResetFlag(Arc<AtomicBool>);

#[derive(Clone, Copy)]
struct CaptureRequest {
    generation: u64,
    epoch: u64,
}

fn ocr_screen_capture(
    selection: Result<Option<RegionCapture>, String>,
) -> Result<Option<String>, String> {
    selection.and_then(|selection| match selection {
        Some(RegionCapture::Rgba {
            width,
            height,
            rgba,
        }) => native::ocr::recognize_rgba(width, height, &rgba).map(Some),
        Some(RegionCapture::Png(bytes)) => native::ocr::recognize_image_bytes(&bytes).map(Some),
        None => Ok(None),
    })
}

impl Drop for ResetFlag {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Clears the icon worker's in-flight flag under the pending-queue lock so a concurrent
/// `refresh_icons` call can never enqueue work after the worker has decided to exit.
struct IconWorkerReset {
    in_flight: Arc<AtomicBool>,
    pending: Arc<Mutex<Vec<IconRequest>>>,
    disarmed: bool,
}

impl Drop for IconWorkerReset {
    fn drop(&mut self) {
        if self.disarmed {
            return;
        }
        let _pending = self.pending.lock().unwrap_or_else(|err| err.into_inner());
        self.in_flight.store(false, Ordering::Release);
    }
}

const SCRIPT_OUTPUT_CAP: usize = 32 * 1024;

fn spawn_clip_image_worker(
    handle: AppHandle<AppState>,
    latest_generation: Arc<AtomicU64>,
    latest_preview: Arc<AtomicU64>,
) -> mpsc::Sender<ClipImageRequest> {
    let (tx, rx) = mpsc::channel::<ClipImageRequest>();
    let spawned = std::thread::Builder::new()
        .name("runecall-clipimage".to_owned())
        .spawn(move || {
            let is_current = |request: &ClipImageRequest| {
                request.generation >= latest_generation.load(Ordering::Acquire)
                    && (request.kind != ClipImageKind::Preview
                        || request.sequence >= latest_preview.load(Ordering::Acquire))
            };
            while let Ok(request) = rx.recv() {
                if !is_current(&request) {
                    continue;
                }
                let max_side = request.kind.max_side();
                let pixels = crate::secure_store::read_bytes_with_format(
                    &request.path,
                    crate::secure_store::LegacyFormat::Png,
                )
                .ok()
                .flatten()
                .and_then(|bytes| icons::decode_png_scaled(&bytes, max_side, max_side).ok())
                .map(|(width, height, rgba)| Pixels::from_rgba(width, height, rgba));
                if !is_current(&request) {
                    continue;
                }
                let generation = request.generation;
                let clip_id = request.clip_id;
                let kind = request.kind;
                handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                    s.finish_clip_image(generation, &clip_id, kind, pixels);
                });
            }
        });
    if let Err(err) = spawned {
        eprintln!("runecall: could not start clipboard image worker: {err}");
    }
    tx
}

fn spawn_preview_worker(handle: AppHandle<AppState>) -> mpsc::Sender<FilePreviewRequest> {
    let (tx, rx) = mpsc::channel::<FilePreviewRequest>();
    let spawned = std::thread::Builder::new()
        .name("runecall-preview".to_owned())
        .spawn(move || {
            while let Ok(mut request) = rx.recv() {
                // Hovering quickly across rows changes selection often; only the latest matters.
                while let Ok(next) = rx.try_recv() {
                    request = next;
                }
                let preview = crate::file_preview::build_preview(&request.path);
                let generation = request.generation;
                handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                    s.finish_file_preview(generation, preview);
                });
            }
        });
    if let Err(err) = spawned {
        eprintln!("runecall: could not start preview worker: {err}");
    }
    tx
}

fn spawn_color_picker_worker(
    handle: AppHandle<AppState>,
    capture_cancel: CaptureCancel,
) -> mpsc::Sender<CaptureRequest> {
    let (tx, rx) = mpsc::channel::<CaptureRequest>();
    let spawned = std::thread::Builder::new()
        .name("runecall-color-picker".to_owned())
        .spawn(move || {
            while let Ok(mut request) = rx.recv() {
                // Let the Rune window finish hiding before capturing the desktop.
                std::thread::sleep(Duration::from_millis(150));
                // Superseded picks queued while hiding must not each show a picker window.
                while let Ok(next) = rx.try_recv() {
                    request = next;
                }
                let generation = request.generation;
                if capture_cancel.epoch() != request.epoch {
                    handle.update(move |s: &mut AppState, tx: &mut Tx| {
                        s.finish_color_pick(generation, Ok(None), tx);
                    });
                    continue;
                }
                #[cfg(target_os = "linux")]
                let result = native::colors::pick_color(&capture_cancel, request.epoch);
                #[cfg(not(target_os = "linux"))]
                let result = native::colors::pick_color();
                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                    s.finish_color_pick(generation, result, tx);
                });
            }
        });
    if let Err(err) = spawned {
        eprintln!("runecall: could not start colour picker worker: {err}");
    }
    tx
}

fn spawn_screen_ocr_worker(
    handle: AppHandle<AppState>,
    capture_cancel: CaptureCancel,
) -> mpsc::Sender<CaptureRequest> {
    let (tx, rx) = mpsc::channel::<CaptureRequest>();
    let spawned = std::thread::Builder::new()
        .name("runecall-screen-ocr".to_owned())
        .spawn(move || {
            while let Ok(mut request) = rx.recv() {
                // Let the Rune window finish hiding before capturing the desktop.
                std::thread::sleep(Duration::from_millis(150));
                // Superseded captures queued while hiding must not run stale OCR passes.
                while let Ok(next) = rx.try_recv() {
                    request = next;
                }
                let generation = request.generation;
                if capture_cancel.epoch() != request.epoch {
                    handle.update(move |s: &mut AppState, tx: &mut Tx| {
                        s.finish_screen_ocr(generation, Ok(None), tx);
                    });
                    continue;
                }
                #[cfg(target_os = "linux")]
                let capture =
                    native::region_select::select_screen_region(&capture_cancel, request.epoch);
                #[cfg(not(target_os = "linux"))]
                let capture = native::region_select::select_screen_region();
                let result = ocr_screen_capture(capture);
                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                    s.finish_screen_ocr(generation, result, tx);
                });
            }
        });
    if let Err(err) = spawned {
        eprintln!("runecall: could not start screen OCR worker: {err}");
    }
    tx
}

fn spawn_ocr_worker(handle: AppHandle<AppState>) -> mpsc::Sender<OcrRequest> {
    let (tx, rx) = mpsc::channel::<OcrRequest>();
    let spawned = std::thread::Builder::new()
        .name("runecall-ocr".to_owned())
        .spawn(move || {
            while let Ok(request) = rx.recv() {
                let result = native::ocr::recognize_file(&request.path);
                let id = request.id;
                match result {
                    Ok(text) => handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                        s.finish_clipboard_ocr(&id, Some(text));
                    }),
                    Err(err) => {
                        eprintln!("runecall: OCR failed: {err}");
                        handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                            s.finish_clipboard_ocr(&id, None);
                        });
                    }
                }
            }
        });
    if let Err(err) = spawned {
        eprintln!("runecall: could not start OCR worker: {err}");
    }
    tx
}

#[derive(Clone)]
struct ScriptChildSlot {
    child: Arc<Mutex<Option<Child>>>,
    job: Arc<shell::ScriptJob>,
    cancelled: Arc<AtomicBool>,
}

/// Read a child pipe to EOF while keeping at most `SCRIPT_OUTPUT_CAP` bytes.
fn read_capped(mut reader: impl Read) -> (String, bool) {
    let mut kept = Vec::new();
    let mut truncated = false;
    let mut buf = [0u8; 8192];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let room = SCRIPT_OUTPUT_CAP.saturating_sub(kept.len());
                if room > 0 {
                    let take = n.min(room);
                    kept.extend_from_slice(&buf[..take]);
                    if take < n {
                        truncated = true;
                    }
                } else {
                    truncated = true;
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    (String::from_utf8_lossy(&kept).into_owned(), truncated)
}

const FILE_INDEX_SAVE_DEBOUNCE: Duration = Duration::from_secs(15);

struct CachedFileIndex {
    generation: u64,
    roots: Vec<PathBuf>,
    options: crate::file_index::FileScanOptions,
    cache_path: PathBuf,
    files: Arc<Vec<FileEntry>>,
    /// Built lazily on the first watcher mutation so cache startup does not allocate a
    /// normalized path tree for millions of indexed files.
    keys: Option<BTreeSet<Box<str>>>,
    dirty: bool,
    last_change: Instant,
    revision: u64,
}

#[derive(Default)]
struct FileIndexCache {
    slot: Mutex<Option<CachedFileIndex>>,
    /// Bumped when the cache is cleared (for example when file search is disabled) so in-flight
    /// worker state cannot be written back over the cleared slot.
    epoch: AtomicU64,
    /// Generation floor after a clear: watch requests from older generations are stale.
    cleared_generation: AtomicU64,
    /// Monotonic state revision for rejecting stale debounced flushes.
    revision: AtomicU64,
}

fn next_cache_revision(cache: &FileIndexCache) -> u64 {
    cache.revision.fetch_add(1, Ordering::AcqRel) + 1
}

type FileIndexCacheSlot = Arc<FileIndexCache>;
/// Generation-tagged snapshot of elevated-only file entries shared with worker threads.
type PrivilegedFilesSlot = Arc<Mutex<(u64, Arc<Vec<FileEntry>>)>>;

fn privileged_files_for_generation(
    slot: &PrivilegedFilesSlot,
    generation: u64,
) -> Arc<Vec<FileEntry>> {
    let guard = slot.lock().unwrap_or_else(|err| err.into_inner());
    if guard.0 == generation {
        Arc::clone(&guard.1)
    } else {
        Arc::new(Vec::new())
    }
}

enum FileWatchMessage {
    Apply(FileWatchRequest),
    Flush(Option<mpsc::SyncSender<()>>),
    Nudge,
}

fn file_index_flush_delay(cache: &FileIndexCacheSlot) -> Option<Duration> {
    let slot = cache.slot.lock().unwrap_or_else(|err| err.into_inner());
    let state = slot.as_ref()?;
    if !state.dirty {
        return None;
    }
    Some(FILE_INDEX_SAVE_DEBOUNCE.saturating_sub(state.last_change.elapsed()))
}

#[cfg(test)]
fn restore_flushed_state(cache: &FileIndexCacheSlot, epoch: u64, state: CachedFileIndex) {
    let mut slot = cache.slot.lock().unwrap_or_else(|err| err.into_inner());
    if cache.epoch.load(Ordering::Acquire) == epoch && slot.is_none() {
        *slot = Some(state);
    }
}

fn flush_file_index_cache(cache: &FileIndexCacheSlot, index_lock: &Mutex<()>) {
    let snapshot = {
        let slot = cache.slot.lock().unwrap_or_else(|err| err.into_inner());
        let Some(state) = slot.as_ref() else {
            return;
        };
        if !state.dirty {
            return;
        }
        (
            cache.epoch.load(Ordering::Acquire),
            state.revision,
            state.cache_path.clone(),
            state.roots.clone(),
            state.options.clone(),
            Arc::clone(&state.files),
        )
    };
    let (epoch, revision, cache_path, roots, options, files) = snapshot;
    // JSON serialization, DPAPI encryption, and the temporary-file write/fsync are potentially
    // expensive on a multi-million-file index; perform them without holding either cache lock.
    let prepared = match crate::file_index::encode_cache(&roots, &options, &files)
        .and_then(|bytes| crate::config::prepare_atomic_bytes(&cache_path, &bytes))
    {
        Ok(tmp) => tmp,
        Err(err) => {
            let mut slot = cache.slot.lock().unwrap_or_else(|err| err.into_inner());
            if cache.epoch.load(Ordering::Acquire) == epoch
                && let Some(state) = slot.as_mut()
                && state.revision == revision
                && state.cache_path == cache_path
            {
                // Retry after another debounce window instead of spinning on every loop.
                state.last_change = Instant::now();
            }
            eprintln!("runecall: file index cache: {err}");
            return;
        }
    };
    let _index_guard = index_lock.lock().unwrap_or_else(|err| err.into_inner());
    let still_current = {
        let slot = cache.slot.lock().unwrap_or_else(|err| err.into_inner());
        cache.epoch.load(Ordering::Acquire) == epoch
            && slot
                .as_ref()
                .is_some_and(|state| state.revision == revision && state.cache_path == cache_path)
    };
    if !still_current {
        let _ = std::fs::remove_file(&prepared);
        return;
    }
    // Drop the state lock across the short atomic rename so readers are not blocked by disk I/O.
    // Recheck the destination immediately before commit: this flush path does not call
    // save_cache, and a damaged existing cache must never be replaced.
    let result = match crate::file_index::ensure_cache_replaceable(&cache_path) {
        Ok(()) => crate::config::commit_atomic_bytes(&prepared, &cache_path),
        Err(err) => {
            let _ = std::fs::remove_file(&prepared);
            Err(err)
        }
    };
    let mut slot = cache.slot.lock().unwrap_or_else(|err| err.into_inner());
    if cache.epoch.load(Ordering::Acquire) != epoch {
        return;
    }
    let Some(state) = slot.as_mut() else {
        return;
    };
    if state.revision != revision || state.cache_path != cache_path {
        return;
    }
    match result {
        Ok(()) => state.dirty = false,
        Err(err) => {
            // Retry after another debounce window instead of spinning on every loop.
            state.last_change = Instant::now();
            eprintln!("runecall: file index cache: {err}");
        }
    }
}

fn spawn_file_watch_worker(
    handle: AppHandle<AppState>,
    index_lock: Arc<Mutex<()>>,
    cache: FileIndexCacheSlot,
    privileged_files: PrivilegedFilesSlot,
) -> mpsc::Sender<FileWatchMessage> {
    let (tx, rx) = mpsc::channel::<FileWatchMessage>();
    let spawned = std::thread::Builder::new()
        .name("runecall-files-watch".to_owned())
        .spawn(move || {
            loop {
                let message = match file_index_flush_delay(&cache) {
                    Some(delay) if delay.is_zero() => {
                        flush_file_index_cache(&cache, &index_lock);
                        continue;
                    }
                    Some(delay) => match rx.recv_timeout(delay) {
                        Ok(message) => message,
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            flush_file_index_cache(&cache, &index_lock);
                            continue;
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => {
                            flush_file_index_cache(&cache, &index_lock);
                            break;
                        }
                    },
                    None => match rx.recv() {
                        Ok(message) => message,
                        Err(_) => {
                            flush_file_index_cache(&cache, &index_lock);
                            break;
                        }
                    },
                };
                match message {
                    FileWatchMessage::Nudge => {}
                    FileWatchMessage::Flush(ack) => {
                        flush_file_index_cache(&cache, &index_lock);
                        if let Some(ack) = ack {
                            let _ = ack.send(());
                        }
                    }
                    FileWatchMessage::Apply(mut request) => {
                        // Coalesce queued mutation batches for the same index generation/roots.
                        let mut flush_requested = false;
                        let mut flush_acks = Vec::new();
                        while let Ok(next) = rx.try_recv() {
                            match next {
                                FileWatchMessage::Flush(ack) => {
                                    flush_requested = true;
                                    if let Some(ack) = ack {
                                        flush_acks.push(ack);
                                    }
                                }
                                FileWatchMessage::Nudge => {}
                                FileWatchMessage::Apply(next) => {
                                    if next.generation == request.generation
                                        && next.cache_path == request.cache_path
                                        && next.roots == request.roots
                                    {
                                        for path in next.changed {
                                            if !request.changed.contains(&path) {
                                                request.changed.push(path);
                                            }
                                        }
                                    } else {
                                        request = next;
                                    }
                                }
                            }
                        }
                        apply_file_watch_request(
                            &handle,
                            &index_lock,
                            &cache,
                            &privileged_files,
                            request,
                        );
                        if flush_requested {
                            flush_file_index_cache(&cache, &index_lock);
                            for ack in flush_acks {
                                let _ = ack.send(());
                            }
                        }
                    }
                }
            }
        });
    if let Err(err) = spawned {
        eprintln!("runecall: could not start file watch worker: {err}");
    }
    tx
}

enum FileWatchOutcome {
    Updated(Arc<Vec<FileEntry>>),
    Unchanged,
    MissingCache,
    Stale,
}

fn apply_file_watch_to_cache_locked(
    cache: &FileIndexCacheSlot,
    generation: u64,
    roots: &[PathBuf],
    options: &crate::file_index::FileScanOptions,
    changed: &[PathBuf],
    cache_path: &Path,
) -> FileWatchOutcome {
    let (epoch, existing) = {
        let mut slot = cache.slot.lock().unwrap_or_else(|err| err.into_inner());
        if generation < cache.cleared_generation.load(Ordering::Acquire)
            || slot
                .as_ref()
                .is_some_and(|state| generation < state.generation)
        {
            return FileWatchOutcome::Stale;
        }
        let epoch = cache.epoch.load(Ordering::Acquire);
        let existing = if slot.as_ref().is_some_and(|state| {
            state.generation == generation
                && state.roots == roots
                && state.options == *options
                && state.cache_path == cache_path
        }) {
            slot.take()
        } else {
            None
        };
        (epoch, existing)
    };
    let mut state = match existing {
        Some(existing) => existing,
        None => {
            let Some(files) = crate::file_index::load_cache(cache_path, roots, options) else {
                return FileWatchOutcome::MissingCache;
            };
            CachedFileIndex {
                generation,
                roots: roots.to_vec(),
                options: options.clone(),
                cache_path: cache_path.to_path_buf(),
                files: Arc::new(files),
                keys: None,
                dirty: false,
                last_change: Instant::now(),
                revision: next_cache_revision(cache),
            }
        }
    };
    let CachedFileIndex { files, keys, .. } = &mut state;
    let keys = keys.get_or_insert_with(|| crate::file_index::file_index_keys(files));
    let modified =
        crate::file_index::apply_path_changes_to_arc(files, keys, roots, options, changed);
    if modified {
        state.dirty = true;
        state.last_change = Instant::now();
        state.revision = next_cache_revision(cache);
    }
    let files = modified.then(|| Arc::clone(&state.files));
    let mut slot = cache.slot.lock().unwrap_or_else(|err| err.into_inner());
    if cache.epoch.load(Ordering::Acquire) != epoch {
        return FileWatchOutcome::Stale;
    }
    *slot = Some(state);
    match files {
        Some(files) => FileWatchOutcome::Updated(files),
        None => FileWatchOutcome::Unchanged,
    }
}

#[cfg(test)]
fn apply_file_watch_to_cache(
    cache: &FileIndexCacheSlot,
    index_lock: &Mutex<()>,
    generation: u64,
    roots: &[PathBuf],
    changed: &[PathBuf],
    cache_path: &Path,
) -> FileWatchOutcome {
    let _index_guard = index_lock.lock().unwrap_or_else(|err| err.into_inner());
    let options = crate::file_index::FileScanOptions::default();
    apply_file_watch_to_cache_locked(cache, generation, roots, &options, changed, cache_path)
}

fn apply_file_watch_request(
    handle: &AppHandle<AppState>,
    index_lock: &Mutex<()>,
    cache: &FileIndexCacheSlot,
    privileged_files: &PrivilegedFilesSlot,
    request: FileWatchRequest,
) {
    let FileWatchRequest {
        generation,
        roots,
        options,
        changed,
        cache_path,
    } = request;
    let _index_guard = index_lock.lock().unwrap_or_else(|err| err.into_inner());
    match apply_file_watch_to_cache_locked(
        cache,
        generation,
        &roots,
        &options,
        &changed,
        &cache_path,
    ) {
        FileWatchOutcome::Updated(files) => {
            let privileged = privileged_files_for_generation(privileged_files, generation);
            let merged = if privileged.is_empty() {
                files
            } else {
                Arc::new(crate::file_index::merge_file_lists(
                    (*files).clone(),
                    &privileged,
                ))
            };
            handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                s.finish_file_watch_computed_for(generation, merged);
            });
        }
        FileWatchOutcome::MissingCache => {
            // The initial cache write may not have landed yet (or the cache is unreadable);
            // ask the UI thread for a fresh scan instead of dropping the update.
            handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                if generation == s.file_index_generation {
                    s.on_file_watch_rescan();
                }
            });
        }
        FileWatchOutcome::Unchanged | FileWatchOutcome::Stale => {}
    }
}

#[derive(Default)]
struct FileScanSchedule {
    in_flight: bool,
    pending: Option<(FileScanRequest, Arc<AtomicBool>)>,
    cancel: Option<Arc<AtomicBool>>,
}

struct FileScanGuard {
    schedule: Arc<Mutex<FileScanSchedule>>,
    armed: bool,
}

impl Drop for FileScanGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let mut guard = self.schedule.lock().unwrap_or_else(|err| err.into_inner());
        guard.in_flight = false;
        guard.cancel = None;
    }
}

enum PluginWorkerMessage {
    #[allow(dead_code)]
    Request(PluginHostRequest),
    StopPluginSync {
        plugin_id: String,
        reply: mpsc::Sender<()>,
    },
    UninstallPlugin {
        plugin_id: String,
        reply: mpsc::Sender<Result<(), String>>,
    },
    Shutdown,
}

fn marketplace_curl_program() -> PathBuf {
    #[cfg(windows)]
    {
        crate::platform::windows::shell::system_binary(r"System32\curl.exe")
    }
    #[cfg(not(windows))]
    {
        PathBuf::from("curl")
    }
}

fn fetch_marketplace_bytes(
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

fn fetch_plugin_registry_blocking(url: &str) -> Result<String, String> {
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

fn download_plugin_archive_blocking(url: &str) -> Result<Vec<u8>, String> {
    fetch_marketplace_bytes(
        url,
        crate::plugins::marketplace::ARCHIVE_TIMEOUT_SECS,
        crate::plugins::marketplace::MAX_ARCHIVE_BYTES,
    )
}

fn stop_plugin_worker_sync(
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
        .map_err(|_| "Timed out while stopping the plugin".to_owned())
}

struct RealPluginServices {
    handle: AppHandle<AppState>,
    store: PluginStore,
    fetcher: Arc<dyn HttpFetcher>,
    context: Mutex<Option<(String, Option<u64>, u64)>>,
}

struct OAuthFlightGuard {
    handle: AppHandle<AppState>,
}

impl OAuthFlightGuard {
    fn new(handle: AppHandle<AppState>) -> Self {
        handle.update(|state, tx| state.set_plugin_oauth_in_flight(true, tx));
        Self { handle }
    }
}

impl Drop for OAuthFlightGuard {
    fn drop(&mut self) {
        self.handle
            .update(|state, tx| state.set_plugin_oauth_in_flight(false, tx));
    }
}

impl RealPluginServices {
    fn post_event(&self, event: PluginHostEvent) {
        let handle = self.handle.clone();
        handle.update(move |state, tx| {
            state.finish_plugin_event(event, tx);
        });
    }

    fn set_context(&self, command_id: Option<String>, session_id: Option<u64>, generation: u64) {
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

fn post_plugin_frame_result(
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
fn run_plugin_frame_request<T>(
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

fn dispatch_plugin_request(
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
        PluginHostRequest::Reload
        | PluginHostRequest::RestartPlugin { .. }
        | PluginHostRequest::StopPlugin { .. }
        | PluginHostRequest::ReapIdle
        | PluginHostRequest::ShutdownAll => {}
    }
}

#[derive(Default)]
struct ArtworkQueue {
    high: VecDeque<PluginArtworkRequest>,
    normal: VecDeque<PluginArtworkRequest>,
    closed: bool,
}

#[derive(Clone)]
struct PluginArtworkDispatcher {
    shared: Arc<(Mutex<ArtworkQueue>, Condvar)>,
    latest_generation: Arc<AtomicU64>,
}

impl PluginArtworkDispatcher {
    fn spawn(handle: AppHandle<AppState>) -> Self {
        const ARTWORK_WORKERS: usize = 4;
        let shared = Arc::new((Mutex::new(ArtworkQueue::default()), Condvar::new()));
        let latest_generation = Arc::new(AtomicU64::new(0));
        for index in 0..ARTWORK_WORKERS {
            let worker_shared = Arc::clone(&shared);
            let worker_gen = Arc::clone(&latest_generation);
            let worker_handle = handle.clone();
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
            if let Err(err) = spawned {
                eprintln!("runecall: could not start plugin artwork worker {index}: {err}");
            }
        }
        Self {
            shared,
            latest_generation,
        }
    }

    fn cancel_before(&self, generation: u64) {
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

    fn enqueue(&self, request: PluginArtworkRequest) {
        if artwork_generation_is_stale(
            request.lifecycle,
            request.generation,
            self.latest_generation.load(Ordering::Acquire),
        ) {
            return;
        }
        let (lock, condvar) = &*self.shared;
        if let Ok(mut queue) = lock.lock() {
            if queue.closed {
                return;
            }
            if request.priority {
                queue.high.push_front(request);
            } else {
                queue.normal.push_back(request);
            }
            condvar.notify_one();
        }
    }
}

impl Drop for PluginArtworkDispatcher {
    fn drop(&mut self) {
        if Arc::strong_count(&self.shared) == 1 {
            let (lock, condvar) = &*self.shared;
            if let Ok(mut queue) = lock.lock() {
                queue.closed = true;
                condvar.notify_all();
            }
        }
    }
}

pub struct RealHost {
    handle: AppHandle<AppState>,
    scan_in_flight: Arc<AtomicBool>,
    icon_scan_in_flight: Arc<AtomicBool>,
    icon_pending: Arc<Mutex<Vec<IconRequest>>>,
    clip_image_generation: Arc<AtomicU64>,
    clip_image_preview_sequence: Arc<AtomicU64>,
    clip_image_sender: mpsc::Sender<ClipImageRequest>,
    file_scan_schedule: Arc<Mutex<FileScanSchedule>>,
    privileged_scan_cancel: Mutex<Option<Arc<AtomicBool>>>,
    file_index_lock: Arc<Mutex<()>>,
    file_index_cache: FileIndexCacheSlot,
    privileged_files: PrivilegedFilesSlot,
    file_index_shutdown_flushed: AtomicBool,
    file_watch_sender: mpsc::Sender<FileWatchMessage>,
    script_children: Arc<Mutex<HashMap<u64, ScriptChildSlot>>>,
    icon_cache_dir: PathBuf,
    clipboard_worker: ClipboardWorker,
    tray_slot: TraySlot,
    file_watcher: Mutex<Option<FileWatcher>>,
    ocr_sender: mpsc::Sender<OcrRequest>,
    screen_ocr_sender: mpsc::Sender<CaptureRequest>,
    color_picker_sender: mpsc::Sender<CaptureRequest>,
    capture_cancel: CaptureCancel,
    preview_sender: mpsc::Sender<FilePreviewRequest>,
    _commands_watcher: Option<CommandsWatcher>,
    hud: Option<OverlayHandle<crate::hud::HudState>>,
    hud_seq: Arc<std::sync::atomic::AtomicU64>,
    /// Sequence number of the currently visible HUD toast, or 0 when hidden.
    hud_visible: Arc<AtomicU64>,
    trim_seq: Arc<AtomicU64>,
    ui_visible: Arc<AtomicBool>,
    /// Foreground HWND captured immediately before the overlay is shown.
    previous_foreground: AtomicIsize,
    main_shortcut_id: Mutex<Option<ShortcutId>>,
    clipboard_shortcut_id: Mutex<Option<ShortcutId>>,
    entry_shortcut_ids: Mutex<HashMap<String, ShortcutId>>,
    #[cfg(target_os = "linux")]
    linux_hotkeys: native::hotkeys::HotkeyManager,
    #[cfg(target_os = "linux")]
    async_hotkeys: Arc<AsyncHotkeyTracker>,
    keep_awake: Mutex<Option<system::KeepAwakeGuard>>,
    media_worker: Option<win_media::MediaWorker>,
    reduced_motion: Arc<AtomicBool>,
    /// Monitor last used to place the launcher, reused when Settings opens while the launcher is
    /// hidden.
    launcher_monitor: Mutex<Option<LauncherMonitor>>,
    #[allow(dead_code)]
    plugin_paths: PluginPaths,
    plugin_dev_paths: Arc<std::sync::RwLock<Vec<String>>>,
    #[allow(dead_code)]
    plugin_platform: String,
    plugin_sender: mpsc::Sender<PluginWorkerMessage>,
    artwork_dispatcher: PluginArtworkDispatcher,
    _plugin_worker: Option<std::thread::JoinHandle<()>>,
    plugin_status_ticker: Arc<(Mutex<bool>, Condvar)>,
    plugin_status_ticker_started: AtomicBool,
}

impl RealHost {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        handle: AppHandle<AppState>,
        store: Arc<ClipboardStore>,
        paused: Arc<AtomicBool>,
        overlay_visible: Arc<AtomicBool>,
        clipboard_path: Option<PathBuf>,
        commands_path: Option<PathBuf>,
        clipboard_denylist: Vec<String>,
        hud: Option<OverlayHandle<crate::hud::HudState>>,
        tray_slot: TraySlot,
        plugin_paths: PluginPaths,
        plugin_dev_paths: Vec<String>,
    ) -> Self {
        let plugin_platform = if cfg!(windows) {
            "windows"
        } else if cfg!(target_os = "linux") {
            "linux"
        } else {
            std::env::consts::OS
        }
        .to_owned();
        let dev_paths: Vec<PathBuf> = plugin_dev_paths.iter().map(PathBuf::from).collect();
        let (initial_plugins, initial_issues) = crate::plugins::discovery::discover_plugins(
            &plugin_paths.plugins_dir,
            &dev_paths,
            &plugin_platform,
        );
        let (plugin_sender, plugin_rx) = mpsc::channel::<PluginWorkerMessage>();
        let worker_services = RealPluginServices {
            handle: handle.clone(),
            store: PluginStore::new(plugin_paths.clone()),
            fetcher: Arc::new(CurlHttpFetcher),
            context: Mutex::new(None),
        };
        let artwork_dispatcher = PluginArtworkDispatcher::spawn(handle.clone());
        let shared_dev_paths = Arc::new(std::sync::RwLock::new(plugin_dev_paths.clone()));
        let worker_paths = plugin_paths.clone();
        let worker_dev_paths = Arc::clone(&shared_dev_paths);
        let worker_platform = plugin_platform.clone();
        let plugin_worker = std::thread::Builder::new()
            .name("runecall-plugins".to_owned())
            .spawn(move || {
                let mut manager =
                    PluginManager::new(initial_plugins, initial_issues, worker_paths.clone());
                for issue in manager.issues() {
                    eprintln!(
                        "runecall: plugin issue at {}: {}",
                        issue.path.display(),
                        issue.message
                    );
                }
                const SEARCH_DEBOUNCE: Duration = Duration::from_millis(160);
                let mut pending: VecDeque<PluginWorkerMessage> = VecDeque::new();
                loop {
                    let message = if let Some(msg) = pending.pop_front() {
                        msg
                    } else {
                        match manager.next_idle_deadline() {
                            None => match plugin_rx.recv() {
                                Ok(message) => message,
                                Err(_) => break,
                            },
                            Some(wait) => match plugin_rx.recv_timeout(wait) {
                                Ok(message) => message,
                                Err(mpsc::RecvTimeoutError::Timeout) => {
                                    manager.reap_idle_gracefully(&worker_services);
                                    continue;
                                }
                                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                            },
                        }
                    };
                    match message {
                        PluginWorkerMessage::Shutdown => {
                            manager.shutdown_all_gracefully(&worker_services);
                            break;
                        }
                        PluginWorkerMessage::Request(PluginHostRequest::Reload) => {
                            let dev: Vec<PathBuf> = worker_dev_paths
                                .read()
                                .unwrap_or_else(|err| err.into_inner())
                                .iter()
                                .map(PathBuf::from)
                                .collect();
                            let (plugins, issues) = crate::plugins::discovery::discover_plugins(
                                &worker_paths.plugins_dir,
                                &dev,
                                &worker_platform,
                            );
                            manager.shutdown_all_gracefully(&worker_services);
                            manager = PluginManager::new(plugins, issues, worker_paths.clone());
                            for issue in manager.issues() {
                                eprintln!(
                                    "runecall: plugin issue at {}: {}",
                                    issue.path.display(),
                                    issue.message
                                );
                            }
                        }
                        PluginWorkerMessage::StopPluginSync { plugin_id, reply } => {
                            manager.remove_session(&plugin_id);
                            let _ = reply.send(());
                        }
                        PluginWorkerMessage::UninstallPlugin { plugin_id, reply } => {
                            let result = if !crate::plugins::valid_plugin_id(&plugin_id) {
                                Err("invalid plugin id".to_owned())
                            } else {
                                manager.remove_session(&plugin_id);
                                let plugin_dir = worker_paths.plugins_dir.join(&plugin_id);
                                let remove_result = match std::fs::remove_dir_all(&plugin_dir) {
                                    Ok(()) => Ok(()),
                                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                                        Ok(())
                                    }
                                    Err(err) => Err(format!(
                                        "could not remove {}: {err}",
                                        plugin_dir.display()
                                    )),
                                };
                                remove_result.and_then(|()| {
                                    PluginStore::new(worker_paths.clone())
                                        .clear_plugin_data(&plugin_id)
                                })
                            };
                            if result.is_ok() {
                                manager.shutdown_all_gracefully(&worker_services);
                                let dev: Vec<PathBuf> = worker_dev_paths
                                    .read()
                                    .unwrap_or_else(|err| err.into_inner())
                                    .iter()
                                    .map(PathBuf::from)
                                    .collect();
                                let (plugins, issues) = crate::plugins::discovery::discover_plugins(
                                    &worker_paths.plugins_dir,
                                    &dev,
                                    &worker_platform,
                                );
                                manager = PluginManager::new(plugins, issues, worker_paths.clone());
                                for issue in manager.issues() {
                                    eprintln!(
                                        "runecall: plugin issue at {}: {}",
                                        issue.path.display(),
                                        issue.message
                                    );
                                }
                            }
                            let _ = reply.send(result);
                        }
                        PluginWorkerMessage::Request(
                            PluginHostRequest::RestartPlugin { plugin_id }
                            | PluginHostRequest::StopPlugin { plugin_id },
                        ) => {
                            manager.remove_session(&plugin_id);
                        }
                        PluginWorkerMessage::Request(PluginHostRequest::ReapIdle) => {
                            let _ = manager.reap_idle_gracefully(&worker_services);
                        }
                        PluginWorkerMessage::Request(PluginHostRequest::ShutdownAll) => {
                            manager.shutdown_all_gracefully(&worker_services);
                        }
                        PluginWorkerMessage::Request(
                            mut req @ PluginHostRequest::EventSearchChanged { .. },
                        ) => {
                            let (mut pid, mut sid, mut debounce) = match &req {
                                PluginHostRequest::EventSearchChanged {
                                    plugin_id,
                                    session_id,
                                    debounce,
                                    ..
                                } => (plugin_id.clone(), *session_id, *debounce),
                                _ => unreachable!(),
                            };
                            while debounce {
                                match plugin_rx.recv_timeout(SEARCH_DEBOUNCE) {
                                    Ok(PluginWorkerMessage::Request(
                                        next @ PluginHostRequest::EventSearchChanged { .. },
                                    )) => {
                                        let matches = matches!(
                                            &next,
                                            PluginHostRequest::EventSearchChanged {
                                                plugin_id: npid,
                                                session_id: nsid,
                                                ..
                                            } if npid == &pid && *nsid == sid
                                        );
                                        if matches {
                                            if let PluginHostRequest::EventSearchChanged {
                                                plugin_id: npid,
                                                session_id: nsid,
                                                debounce: ndebounce,
                                                ..
                                            } = &next
                                            {
                                                pid = npid.clone();
                                                sid = *nsid;
                                                debounce = *ndebounce;
                                            }
                                            req = next;
                                        } else {
                                            pending.push_back(PluginWorkerMessage::Request(next));
                                            break;
                                        }
                                    }
                                    Ok(other) => {
                                        pending.push_back(other);
                                        break;
                                    }
                                    Err(mpsc::RecvTimeoutError::Timeout)
                                    | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                                }
                            }
                            dispatch_plugin_request(&mut manager, req, &worker_services);
                        }
                        PluginWorkerMessage::Request(
                            mut req @ PluginHostRequest::EventSelectionChanged { .. },
                        ) => {
                            while let Ok(next) = plugin_rx.try_recv() {
                                let superseded = match (&req, &next) {
                                    (
                                        PluginHostRequest::EventSelectionChanged {
                                            plugin_id: pid,
                                            session_id: sid,
                                            ..
                                        },
                                        PluginWorkerMessage::Request(
                                            PluginHostRequest::EventSelectionChanged {
                                                plugin_id: npid,
                                                session_id: nsid,
                                                ..
                                            },
                                        ),
                                    ) => pid == npid && sid == nsid,
                                    _ => false,
                                };
                                if superseded {
                                    if let PluginWorkerMessage::Request(next_req) = next {
                                        req = next_req;
                                    }
                                } else {
                                    pending.push_back(next);
                                }
                            }
                            dispatch_plugin_request(&mut manager, req, &worker_services);
                        }
                        PluginWorkerMessage::Request(request) => {
                            dispatch_plugin_request(&mut manager, request, &worker_services);
                        }
                    }
                }
                manager.shutdown_all_gracefully(&worker_services);
            })
            .ok();
        let icon_cache_dir = clipboard_path
            .as_ref()
            .and_then(|p| p.parent().map(|dir| dir.join("icon-cache")))
            .unwrap_or_else(|| std::env::temp_dir().join("runecall-icon-cache"));
        let commands_watcher =
            commands_path.and_then(|path| {
                match watcher::spawn_commands_watcher(handle.clone(), path) {
                    Ok(watcher) => Some(watcher),
                    Err(err) => {
                        eprintln!("runecall: commands watcher: {err}");
                        None
                    }
                }
            });
        let clipboard_worker = win_clipboard::spawn_worker(
            handle.clone(),
            store,
            paused,
            Arc::clone(&overlay_visible),
            clipboard_path,
            clipboard_denylist,
        );
        let media_worker =
            match win_media::MediaWorker::spawn(handle.clone(), Arc::clone(&overlay_visible)) {
                Ok(worker) => Some(worker),
                Err(err) => {
                    eprintln!("runecall: {err}");
                    None
                }
            };
        let clip_image_generation = Arc::new(AtomicU64::new(0));
        let clip_image_preview_sequence = Arc::new(AtomicU64::new(0));
        let clip_image_sender = spawn_clip_image_worker(
            handle.clone(),
            Arc::clone(&clip_image_generation),
            Arc::clone(&clip_image_preview_sequence),
        );
        let ocr_sender = spawn_ocr_worker(handle.clone());
        let capture_cancel = CaptureCancel::default();
        let screen_ocr_sender = spawn_screen_ocr_worker(handle.clone(), capture_cancel.clone());
        let color_picker_sender = spawn_color_picker_worker(handle.clone(), capture_cancel.clone());
        let preview_sender = spawn_preview_worker(handle.clone());
        let file_index_lock = Arc::new(Mutex::new(()));
        let file_index_cache: FileIndexCacheSlot = Arc::new(FileIndexCache::default());
        let privileged_files: PrivilegedFilesSlot = Arc::new(Mutex::new((0, Arc::new(Vec::new()))));
        let file_watch_sender = spawn_file_watch_worker(
            handle.clone(),
            Arc::clone(&file_index_lock),
            Arc::clone(&file_index_cache),
            Arc::clone(&privileged_files),
        );
        Self {
            handle,
            scan_in_flight: Arc::new(AtomicBool::new(false)),
            icon_scan_in_flight: Arc::new(AtomicBool::new(false)),
            icon_pending: Arc::new(Mutex::new(Vec::new())),
            clip_image_generation,
            clip_image_preview_sequence,
            clip_image_sender,
            file_scan_schedule: Arc::new(Mutex::new(FileScanSchedule::default())),
            privileged_scan_cancel: Mutex::new(None),
            file_index_lock,
            file_index_cache,
            privileged_files,
            file_index_shutdown_flushed: AtomicBool::new(false),
            file_watch_sender,
            script_children: Arc::new(Mutex::new(HashMap::new())),
            icon_cache_dir,
            clipboard_worker,
            tray_slot,
            file_watcher: Mutex::new(None),
            ocr_sender,
            screen_ocr_sender,
            color_picker_sender,
            capture_cancel,
            preview_sender,
            _commands_watcher: commands_watcher,
            hud,
            hud_seq: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            hud_visible: Arc::new(AtomicU64::new(0)),
            trim_seq: Arc::new(AtomicU64::new(0)),
            ui_visible: overlay_visible,
            previous_foreground: AtomicIsize::new(0),
            main_shortcut_id: Mutex::new(None),
            clipboard_shortcut_id: Mutex::new(None),
            entry_shortcut_ids: Mutex::new(HashMap::new()),
            #[cfg(target_os = "linux")]
            linux_hotkeys: native::hotkeys::HotkeyManager::default(),
            #[cfg(target_os = "linux")]
            async_hotkeys: Arc::new(AsyncHotkeyTracker::default()),
            keep_awake: Mutex::new(None),
            media_worker,
            reduced_motion: Arc::new(AtomicBool::new(false)),
            launcher_monitor: Mutex::new(None),
            plugin_paths,
            plugin_dev_paths: shared_dev_paths,
            plugin_platform,
            plugin_sender,
            artwork_dispatcher,
            _plugin_worker: plugin_worker,
            plugin_status_ticker: Arc::new((Mutex::new(false), Condvar::new())),
            plugin_status_ticker_started: AtomicBool::new(false),
        }
    }

    fn show_hud_for_duration(&self, title: &str, body: &str, duration: std::time::Duration) {
        let Some(hud) = &self.hud else {
            return;
        };
        let seq = self
            .hud_seq
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1;
        let title = title.to_owned();
        let body = body.to_owned();
        let reduced_motion = self.reduced_motion.load(Ordering::Acquire);
        hud.update(move |s: &mut crate::hud::HudState, _tx: &mut Tx| {
            s.title = title;
            s.body = body;
            s.seq = seq;
            s.reduced_motion = reduced_motion;
        });
        self.hud_visible.store(seq, Ordering::Release);
        hud.show();
        let hud_for_thread = hud.clone();
        let seqs = Arc::clone(&self.hud_seq);
        let hud_visible = Arc::clone(&self.hud_visible);
        let ui_visible = Arc::clone(&self.ui_visible);
        let spawned = std::thread::Builder::new()
            .name("runecall-hud".to_owned())
            .spawn(move || {
                std::thread::sleep(duration);
                if seqs.load(std::sync::atomic::Ordering::SeqCst) == seq {
                    let _ =
                        hud_visible.compare_exchange(seq, 0, Ordering::AcqRel, Ordering::Acquire);
                    let hud_for_hide = hud_for_thread.clone();
                    hud_for_thread.update(move |s: &mut crate::hud::HudState, _tx: &mut Tx| {
                        if s.seq == seq {
                            hud_for_hide.hide();
                        }
                    });
                    if cfg!(windows) {
                        std::thread::sleep(Duration::from_millis(400));
                        if seqs.load(std::sync::atomic::Ordering::SeqCst) == seq
                            && !ui_visible.load(Ordering::Acquire)
                        {
                            memory::trim_after_hide();
                        }
                    }
                }
            });
        if spawned.is_err() {
            let _ = self
                .hud_visible
                .compare_exchange(seq, 0, Ordering::AcqRel, Ordering::Acquire);
            hud.hide();
        }
    }

    fn previous_foreground(&self) -> isize {
        self.previous_foreground.load(Ordering::Acquire)
    }

    /// Restore the window that was foreground before the overlay appeared. Used before launches
    /// so shell dialogues and newly opened apps follow the user's previous context.
    fn restore_for_launch(&self) {
        let previous = self.previous_foreground();
        if previous != 0 {
            let _ = win_windows::focus_window(previous);
        }
    }

    fn sync_file_watcher(&self, roots: &[PathBuf]) {
        let mut slot = self
            .file_watcher
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        if roots.is_empty() {
            *slot = None;
            return;
        }
        match watcher::spawn_file_watcher(self.handle.clone(), roots.to_vec()) {
            Ok(watcher) => *slot = Some(watcher),
            Err(err) => {
                eprintln!("runecall: file watcher: {err}");
                *slot = None;
            }
        }
    }

    fn spawn_file_scan(&self) {
        let handle = self.handle.clone();
        let schedule = Arc::clone(&self.file_scan_schedule);
        let index_lock = Arc::clone(&self.file_index_lock);
        let cache_slot = Arc::clone(&self.file_index_cache);
        let privileged_slot = Arc::clone(&self.privileged_files);
        let watch_sender = self.file_watch_sender.clone();
        let spawned = std::thread::Builder::new()
            .name("runecall-files".to_owned())
            .spawn(move || {
                let mut scan_guard = FileScanGuard {
                    schedule: Arc::clone(&schedule),
                    armed: true,
                };
                loop {
                    let (request, cancel) = {
                        let mut guard = schedule.lock().unwrap_or_else(|err| err.into_inner());
                        let Some((request, cancel)) = guard.pending.take() else {
                            guard.in_flight = false;
                            guard.cancel = None;
                            scan_guard.armed = false;
                            break;
                        };
                        guard.cancel = Some(Arc::clone(&cancel));
                        (request, cancel)
                    };
                    let generation = request.generation;
                    let mut cancelled = false;
                    let mut nudge = false;
                    let mut cache_hit = false;
                    let mut rewrite_cache = false;
                    {
                        let _index_guard = index_lock.lock().unwrap_or_else(|err| err.into_inner());
                        let epoch = cache_slot.epoch.load(Ordering::Acquire);
                        if request.load_cache
                            && let Some(cache_path) = request.cache_path.as_deref()
                        {
                            let privileged_path =
                                crate::file_index::privileged_cache_path(cache_path);
                            let mut loaded_privileged: Option<Arc<Vec<FileEntry>>> = None;
                            let privileged_options =
                                crate::file_index::FileScanOptions::privileged();
                            if let Some(cached) = crate::file_index::load_cache(
                                &privileged_path,
                                &request.roots,
                                &privileged_options,
                            ) {
                                let loaded = Arc::new(cached);
                                let mut slot = privileged_slot
                                    .lock()
                                    .unwrap_or_else(|err| err.into_inner());
                                if slot.0 == generation {
                                    *slot = (generation, Arc::clone(&loaded));
                                    loaded_privileged = Some(loaded);
                                }
                            }
                            let privileged =
                                privileged_files_for_generation(&privileged_slot, generation);
                            if !cancel.load(Ordering::Acquire)
                                && cache_slot.epoch.load(Ordering::Acquire) == epoch
                                && let Some((cached, legacy)) =
                                    crate::file_index::load_cache_with_legacy(
                                        cache_path,
                                        &request.roots,
                                        &request.options,
                                    )
                            {
                                let cached = Arc::new(cached);
                                let merged = if privileged.is_empty() {
                                    Arc::clone(&cached)
                                } else {
                                    Arc::new(crate::file_index::merge_file_lists(
                                        (*cached).clone(),
                                        &privileged,
                                    ))
                                };
                                let mut slot = cache_slot
                                    .slot
                                    .lock()
                                    .unwrap_or_else(|err| err.into_inner());
                                if cache_slot.epoch.load(Ordering::Acquire) == epoch
                                    && !cancel.load(Ordering::Acquire)
                                {
                                    *slot = Some(CachedFileIndex {
                                        generation,
                                        roots: request.roots.clone(),
                                        options: request.options.clone(),
                                        cache_path: cache_path.to_path_buf(),
                                        files: cached,
                                        keys: None,
                                        dirty: legacy,
                                        last_change: Instant::now(),
                                        revision: next_cache_revision(&cache_slot),
                                    });
                                    drop(slot);
                                    cache_hit = true;
                                    rewrite_cache = legacy;
                                    let privileged = loaded_privileged.unwrap_or(privileged);
                                    // A matching cache is ready immediately; do not rescan every
                                    // drive on startup. Explicit refreshes bypass cache loading.
                                    handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                                        s.finish_file_index_cache_ready_for(
                                            generation, merged, privileged,
                                        );
                                    });
                                }
                            }
                        }
                        if cache_hit {
                            // Leave the index guard before the loop tail sends a flush request.
                        } else {
                            let mut last_progress = Instant::now();
                            let progress_handle = handle.clone();
                            let scan = crate::file_index::scan_file_roots_with_progress(
                                &request.roots,
                                &request.options,
                                Some(&cancel),
                                &mut |progress| {
                                    if last_progress.elapsed() >= Duration::from_millis(120) {
                                        last_progress = Instant::now();
                                        progress_handle.update(
                                            move |s: &mut AppState, _tx: &mut Tx| {
                                                s.update_file_scan_progress(
                                                    generation,
                                                    progress.dirs_scanned,
                                                    progress.files_found,
                                                );
                                            },
                                        );
                                    }
                                },
                            );
                            let scan_files = Arc::new(scan.files);
                            if cancel.load(Ordering::Acquire)
                                || cache_slot.epoch.load(Ordering::Acquire) != epoch
                            {
                                cancelled = true;
                            } else {
                                let mut stored = request.cache_path.is_none();
                                if let Some(cache_path) = &request.cache_path {
                                    let save_result = crate::file_index::save_cache(
                                        cache_path,
                                        &request.roots,
                                        &request.options,
                                        &scan_files,
                                    );
                                    let dirty = match save_result {
                                        Ok(()) => false,
                                        Err(err) => {
                                            eprintln!("runecall: file index cache: {err}");
                                            true
                                        }
                                    };
                                    let mut slot = cache_slot
                                        .slot
                                        .lock()
                                        .unwrap_or_else(|err| err.into_inner());
                                    if cache_slot.epoch.load(Ordering::Acquire) == epoch
                                        && !cancel.load(Ordering::Acquire)
                                    {
                                        *slot = Some(CachedFileIndex {
                                            generation,
                                            roots: request.roots.clone(),
                                            options: request.options.clone(),
                                            cache_path: cache_path.clone(),
                                            files: Arc::clone(&scan_files),
                                            keys: Some(crate::file_index::file_index_keys(
                                                &scan_files,
                                            )),
                                            dirty,
                                            last_change: Instant::now(),
                                            revision: next_cache_revision(&cache_slot),
                                        });
                                        nudge = dirty;
                                        stored = true;
                                    }
                                } else if cancel.load(Ordering::Acquire)
                                    || cache_slot.epoch.load(Ordering::Acquire) != epoch
                                {
                                    cancelled = true;
                                    stored = false;
                                }
                                if stored && !cancelled {
                                    let privileged = privileged_files_for_generation(
                                        &privileged_slot,
                                        generation,
                                    );
                                    let merged = if privileged.is_empty() {
                                        Arc::clone(&scan_files)
                                    } else {
                                        Arc::new(crate::file_index::merge_file_lists(
                                            (*scan_files).clone(),
                                            &privileged,
                                        ))
                                    };
                                    // Queue the UI update while still holding the index lock so any
                                    // watcher batch computed on top of this scan is delivered after it.
                                    handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                                        s.finish_file_index_computed_for(
                                            generation,
                                            merged,
                                            privileged,
                                            scan.issues,
                                            scan.privileged_routes,
                                        );
                                    });
                                } else {
                                    cancelled = true;
                                }
                            }
                        }
                    }
                    if cache_hit {
                        if rewrite_cache {
                            let _ = watch_sender.send(FileWatchMessage::Flush(None));
                        }
                        continue;
                    }
                    if cancelled {
                        continue;
                    }
                    if nudge {
                        let _ = watch_sender.send(FileWatchMessage::Nudge);
                    }
                }
            });
        if let Err(err) = spawned {
            let mut schedule = self
                .file_scan_schedule
                .lock()
                .unwrap_or_else(|err| err.into_inner());
            if let Some((_, cancel)) = schedule.pending.take() {
                cancel.store(true, Ordering::Release);
            }
            if let Some(cancel) = schedule.cancel.take() {
                cancel.store(true, Ordering::Release);
            }
            schedule.in_flight = false;
            eprintln!("runecall: could not start file indexer: {err}");
        }
    }

    fn schedule_hidden_trim(&self) {
        // Working-set trimming is Windows-only; Linux's trim_after_hide is a no-op.
        if !cfg!(windows) {
            return;
        }
        let seq = self.trim_seq.fetch_add(1, Ordering::AcqRel) + 1;
        let seqs = Arc::clone(&self.trim_seq);
        let hud_visible = Arc::clone(&self.hud_visible);
        let _ = std::thread::Builder::new()
            .name("runecall-trim".to_owned())
            .stack_size(64 * 1024)
            .spawn(move || {
                std::thread::sleep(Duration::from_millis(1200));
                if seqs.load(Ordering::Acquire) == seq && hud_visible.load(Ordering::Acquire) == 0 {
                    memory::trim_after_hide();
                }
            });
    }
}

impl UiHost for RealHost {
    fn launcher_monitor(&self) -> Option<LauncherMonitor> {
        crate::platform::active_monitor().or_else(|| {
            *self
                .launcher_monitor
                .lock()
                .unwrap_or_else(|err| err.into_inner())
        })
    }

    fn set_visible(&self, visible: bool, tx: &mut Tx) {
        self.capture_cancel.cancel();
        if visible {
            self.trim_seq.fetch_add(1, Ordering::AcqRel);
            if let Some(hud) = &self.hud {
                hud.hide();
                self.hud_visible.store(0, Ordering::Release);
            }
            let previous = win_windows::foreground_window();
            let own_pid = std::process::id();
            if previous == 0 {
                self.previous_foreground.store(0, Ordering::Release);
            } else if win_windows::window_pid(previous) != own_pid
                && !win_windows::is_shell_window(previous)
            {
                self.previous_foreground.store(previous, Ordering::Release);
            }
            let monitor = crate::platform::active_monitor();
            if let Some(monitor) = monitor {
                *self
                    .launcher_monitor
                    .lock()
                    .unwrap_or_else(|err| err.into_inner()) = Some(monitor);
            }
            let margin = win_windows::top_anchor_margin(theme::WINDOW_SIZE.1, monitor);
            self.handle.place(
                DisplayTarget::UnderPointer,
                OverlayPlacement::Edge {
                    edge: ScreenEdge::Top,
                    margin,
                    align: Align::Center,
                    inset: 0.0,
                },
            );
            if let Some(token) = tx.activation_token() {
                self.handle.activate(token);
            } else {
                self.handle.open();
            }
            // Focus the primary launcher window explicitly: Settings actions may call
            // show() from the shared Settings window's transaction.
            let primary = self.handle.clone();
            primary.update(|_, tx| tx.focus_when_shown("query", false));
            self.clipboard_worker.send(ClipboardCommand::Wake);
            if let Some(worker) = &self.media_worker {
                worker.refresh();
            }
        } else {
            self.handle.hide();
            self.schedule_hidden_trim();
        }
    }

    fn schedule_memory_trim(&self) {
        self.schedule_hidden_trim();
    }

    fn set_reduced_motion(&self, reduced: bool) {
        self.reduced_motion.store(reduced, Ordering::Release);
    }

    fn schedule_plugin_toast_clear(&self, seq: u64, delay: Duration) {
        let handle = self.handle.clone();
        let spawned = std::thread::Builder::new()
            .name("runecall-plugin-toast".to_owned())
            .spawn(move || {
                std::thread::sleep(delay);
                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                    s.clear_plugin_toast_if_seq(seq, tx);
                });
            });
        if let Err(err) = spawned {
            eprintln!("runecall: could not schedule plugin toast clear: {err}");
        }
    }

    fn set_plugin_status_ticker(&self, active: bool) {
        let (lock, cvar) = &*self.plugin_status_ticker;
        {
            let mut guard = lock.lock().unwrap_or_else(|err| err.into_inner());
            *guard = active;
            cvar.notify_all();
        }
        if active
            && !self
                .plugin_status_ticker_started
                .swap(true, Ordering::AcqRel)
        {
            let state = Arc::clone(&self.plugin_status_ticker);
            let handle = self.handle.clone();
            let spawned = std::thread::Builder::new()
                .name("runecall-plugin-viz".to_owned())
                .spawn(move || {
                    let (lock, cvar) = &*state;
                    loop {
                        let mut guard = lock.lock().unwrap_or_else(|err| err.into_inner());
                        while !*guard {
                            guard = cvar.wait(guard).unwrap_or_else(|err| err.into_inner());
                        }
                        let (next_guard, _) = cvar
                            .wait_timeout(guard, Duration::from_millis(33))
                            .unwrap_or_else(|err| err.into_inner());
                        let still_active = *next_guard;
                        drop(next_guard);
                        if still_active {
                            handle.update(|s: &mut AppState, tx: &mut Tx| {
                                s.tick_plugin_status_viz(tx);
                            });
                        }
                    }
                });
            if let Err(err) = spawned {
                self.plugin_status_ticker_started
                    .store(false, Ordering::Release);
                eprintln!("runecall: could not start plugin status ticker: {err}");
            }
        }
    }

    fn queue_entrance(&self) -> bool {
        let handle = self.handle.clone();
        handle.update(|s: &mut AppState, tx: &mut Tx| {
            if s.visible && !s.entered {
                s.entered = true;
                tx.animated();
            }
        });
        true
    }

    fn quit(&self) {
        self.set_plugin_status_ticker(false);
        self.plugin_shutdown_all();
        self.flush_file_index_cache_blocking(Duration::from_millis(750));
        self.handle.quit();
    }

    fn discover_plugins(&self) -> (Vec<DiscoveredPlugin>, Vec<PluginIssue>) {
        let dev_paths: Vec<PathBuf> = self
            .plugin_dev_paths
            .read()
            .unwrap_or_else(|err| err.into_inner())
            .iter()
            .map(PathBuf::from)
            .collect();
        crate::plugins::discovery::discover_plugins(
            &self.plugin_paths.plugins_dir,
            &dev_paths,
            &self.plugin_platform,
        )
    }

    fn plugin_request(&self, request: PluginHostRequest) {
        let _ = self
            .plugin_sender
            .send(PluginWorkerMessage::Request(request));
    }

    fn plugin_shutdown_all(&self) {
        let _ = self.plugin_sender.send(PluginWorkerMessage::Shutdown);
    }

    fn set_plugin_dev_paths(&self, paths: &[String]) {
        *self
            .plugin_dev_paths
            .write()
            .unwrap_or_else(|err| err.into_inner()) = paths.to_vec();
    }

    fn read_plugin_preferences(
        &self,
        plugin_id: &str,
    ) -> Result<std::collections::BTreeMap<String, serde_json::Value>, String> {
        if !crate::plugins::valid_plugin_id(plugin_id) {
            return Err("Invalid plugin ID".to_owned());
        }
        let store = PluginStore::new(self.plugin_paths.clone());
        let (mut values, secrets) = store.prefs_snapshot(plugin_id)?;
        for key in secrets.keys() {
            values.insert(
                key.clone(),
                serde_json::Value::String(crate::plugins::SECRET_PREF_MASK.to_owned()),
            );
        }
        Ok(values)
    }

    fn write_plugin_preferences(
        &self,
        plugin_id: &str,
        values: &std::collections::BTreeMap<String, serde_json::Value>,
        secret_keys: &[String],
        dir_grants: &std::collections::BTreeMap<String, crate::plugins::store::DirectoryGrantInput>,
    ) -> Result<(), String> {
        if !crate::plugins::valid_plugin_id(plugin_id) {
            return Err("Invalid plugin ID".to_owned());
        }
        let store = PluginStore::new(self.plugin_paths.clone());
        for (key, value) in values {
            if secret_keys.iter().any(|secret| secret == key) {
                let value = value
                    .as_str()
                    .ok_or_else(|| format!("Secret preference `{key}` must be text"))?;
                if value == crate::plugins::SECRET_PREF_MASK {
                    continue;
                }
                if value.is_empty() {
                    store.secret_pref_delete(plugin_id, key)?;
                } else {
                    store.secret_pref_set(plugin_id, key, value)?;
                }
            } else {
                store.prefs_set(plugin_id, key, value.clone())?;
            }
        }
        // Record or revoke explicit user-selection grants for directory preferences.
        // Only fields the user actually edited or confirmed appear here.
        for (key, grant) in dir_grants {
            if grant.value.trim().is_empty() {
                store.dir_grant_delete(plugin_id, key)?;
            } else {
                store.dir_grant_set(plugin_id, key, &grant.value, &grant.schema_hash)?;
            }
        }
        self.plugin_request(PluginHostRequest::RestartPlugin {
            plugin_id: plugin_id.to_owned(),
        });
        Ok(())
    }

    fn read_plugin_fs_root_statuses(
        &self,
        plugin_id: &str,
        preferences: &[runecall_plugin_proto::manifest::PreferenceSpec],
        fs_read: &[String],
    ) -> Result<Vec<crate::plugins::PluginFsRootStatus>, String> {
        if !crate::plugins::valid_plugin_id(plugin_id) {
            return Err("Invalid plugin ID".to_owned());
        }
        if !fs_read.iter().any(|root| root.starts_with("$PREF_")) {
            return Ok(Vec::new());
        }
        let store = PluginStore::new(self.plugin_paths.clone());
        let stored = store.load_stored_non_secret_preferences(plugin_id, preferences)?;
        let grants = store.load_dir_grants(plugin_id)?;
        Ok(crate::plugins::preference_fs_root_statuses(
            preferences,
            fs_read,
            &stored,
            &grants,
        ))
    }

    fn uninstall_plugin(&self, plugin_id: &str) -> Result<(), String> {
        if !crate::plugins::valid_plugin_id(plugin_id) {
            return Err("Invalid plugin ID".to_owned());
        }
        let (reply, response) = mpsc::channel();
        self.plugin_sender
            .send(PluginWorkerMessage::UninstallPlugin {
                plugin_id: plugin_id.to_owned(),
                reply,
            })
            .map_err(|_| "Plugin host is not available".to_owned())?;
        response
            .recv_timeout(Duration::from_secs(10))
            .map_err(|_| "Timed out while removing the plugin".to_owned())?
    }

    fn stop_plugin_worker(&self, plugin_id: &str) {
        self.plugin_request(PluginHostRequest::StopPlugin {
            plugin_id: plugin_id.to_owned(),
        });
    }

    fn fetch_plugin_registry(&self, url: &str) -> Result<String, String> {
        fetch_plugin_registry_blocking(url)
    }

    fn download_plugin_archive(&self, url: &str) -> Result<Vec<u8>, String> {
        download_plugin_archive_blocking(url)
    }

    fn read_plugin_registry_cache(&self) -> Result<Option<String>, String> {
        let path = self.plugin_paths.cache_dir.join("marketplace-index.json");
        match std::fs::read_to_string(&path) {
            Ok(raw) => Ok(Some(raw)),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(format!("could not read {}: {err}", path.display())),
        }
    }

    fn write_plugin_registry_cache(&self, json: &str) -> Result<(), String> {
        let cache_dir = &self.plugin_paths.cache_dir;
        std::fs::create_dir_all(cache_dir)
            .map_err(|err| format!("could not create {}: {err}", cache_dir.display()))?;
        let path = cache_dir.join("marketplace-index.json");
        crate::config::write_atomic_bytes(&path, json.as_bytes())
    }

    fn spawn_plugin_registry_fetch(&self, url: &str) {
        let handle = self.handle.clone();
        let url = url.to_owned();
        let spawned = std::thread::Builder::new()
            .name("runecall-marketplace-fetch".to_owned())
            .spawn(move || {
                let result = fetch_plugin_registry_blocking(&url);
                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                    s.finish_marketplace_registry_fetch(result, tx);
                });
            });
        if let Err(err) = spawned {
            let handle = self.handle.clone();
            handle.update(move |s: &mut AppState, tx: &mut Tx| {
                s.finish_marketplace_registry_fetch(
                    Err(format!("could not start marketplace worker: {err}")),
                    tx,
                );
            });
        }
    }

    fn spawn_plugin_install(
        &self,
        request: crate::plugins::marketplace::MarketplaceInstallRequest,
    ) {
        let handle = self.handle.clone();
        let sender = self.plugin_sender.clone();
        let error_plugin_id = request.plugin_id.clone();
        let spawned = std::thread::Builder::new()
            .name("runecall-marketplace-install".to_owned())
            .spawn(move || {
                let plugin_id = request.plugin_id.clone();
                let result = download_plugin_archive_blocking(&request.url)
                    .and_then(|bytes| {
                        crate::plugins::marketplace::verify_sha256(&bytes, &request.sha256)?;
                        Ok(bytes)
                    })
                    .and_then(|bytes| {
                        stop_plugin_worker_sync(&sender, &request.plugin_id)?;
                        crate::plugins::marketplace::extract_verified_plugin_zip_with_constraints(
                            &bytes,
                            &request.plugin_id,
                            request.expected_version.as_deref(),
                            request.max_allowed_surface.as_ref(),
                            &request.sha256,
                            &request.plugins_dir,
                        )
                    });
                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                    s.finish_marketplace_install(plugin_id, result, tx);
                });
            });
        if let Err(err) = spawned {
            let plugin_id = error_plugin_id;
            let handle = self.handle.clone();
            handle.update(move |s: &mut AppState, tx: &mut Tx| {
                s.finish_marketplace_install(
                    plugin_id,
                    Err(format!("could not start marketplace install worker: {err}")),
                    tx,
                );
            });
        }
    }

    fn read_clipboard_text(&self) -> Result<Option<String>, String> {
        crate::platform::read_clipboard_text()
    }

    fn load_plugin_artwork(&self, request: PluginArtworkRequest) {
        self.artwork_dispatcher.enqueue(request);
    }

    fn cancel_plugin_artwork(&self, generation: u64) {
        self.artwork_dispatcher.cancel_before(generation);
    }

    fn launch(&self, target: &LaunchTarget, restore_previous: bool) -> Result<(), String> {
        if restore_previous && !matches!(target, LaunchTarget::Script { .. }) {
            self.restore_for_launch();
        }
        shell::launch_target(target)
    }

    fn search_web(&self, query: &str) -> Result<(), String> {
        self.restore_for_launch();
        shell::search_web(query)
    }

    fn launch_admin(&self, target: &LaunchTarget) -> Result<(), String> {
        self.restore_for_launch();
        shell::launch_admin(target)
    }

    fn uninstall_app(&self, request: AppUninstallRequest) -> Result<UninstallOutcome, String> {
        if let Some(packaged_id) = request.packaged_id {
            uninstall::package_family_name(&packaged_id)?;
            let handle = self.handle.clone();
            let name = request.name;
            let spawned = std::thread::Builder::new()
                .name("runecall-uninstall".to_owned())
                .spawn(move || {
                    let update_package = packaged_id.clone();
                    let result = uninstall::remove_packaged_app(&packaged_id);
                    handle.update(move |s: &mut AppState, tx: &mut Tx| {
                        s.finish_packaged_uninstall(name, update_package, result, tx);
                    });
                });
            if let Err(err) = spawned {
                return Err(format!("could not start uninstall worker: {err}"));
            }
            return Ok(UninstallOutcome::Started);
        }
        let path = request
            .shortcut_path
            .ok_or_else(|| "No uninstaller target is available for this application".to_owned())?;
        let prepared = uninstall::prepare_uninstall_for_app(&request.name, &path)?;
        self.restore_for_launch();
        uninstall::launch_prepared_uninstaller(&request.name, &prepared)?;
        let target = prepared.target;
        let handle = self.handle.clone();
        let name = request.name;
        let watched_shortcut = path.clone();
        let spawned = std::thread::Builder::new()
            .name("runecall-uninstall-watch".to_owned())
            .spawn(move || {
                // Interactive uninstallers can take a while; watch for the Start Menu shortcut or
                // target executable disappearing, then prune the cached app row and rescan.
                for _ in 0..600 {
                    std::thread::sleep(Duration::from_millis(500));
                    if !watched_shortcut.exists() || shortcut::target_path_missing(&target) {
                        let name = name.clone();
                        let shortcut = watched_shortcut.clone();
                        handle.update(move |s: &mut AppState, tx: &mut Tx| {
                            s.finish_classic_uninstall(name, shortcut, tx);
                        });
                        return;
                    }
                }
            });
        if let Err(err) = spawned {
            eprintln!("runecall: could not start uninstall watcher: {err}");
        }
        Ok(UninstallOutcome::Launched)
    }

    fn open_path(&self, path: &Path) -> Result<(), String> {
        self.restore_for_launch();
        shell::open_path(path)
    }

    fn path_exists(&self, path: &Path) -> bool {
        path.exists()
    }

    fn path_is_dir(&self, path: &Path) -> bool {
        path.is_dir()
    }

    fn shortcut_target_missing(&self, path: &Path) -> bool {
        shortcut::shortcut_target_missing(path)
    }

    fn focus_window(&self, hwnd: isize) -> Result<(), String> {
        win_windows::focus_window(hwnd)
    }

    fn copy_files(&self, paths: &[PathBuf]) -> Result<(), String> {
        let token = win_clipboard::SelfCopy::Files(win_clipboard::file_copy_token(paths));
        self.clipboard_worker.expect_self_copy(token.clone());
        match win_clipboard::copy_files(paths) {
            Ok(()) => Ok(()),
            Err(err) => {
                self.clipboard_worker.cancel_self_copy(&token);
                Err(err)
            }
        }
    }

    fn rename_path(&self, from: &Path, to: &Path) -> Result<(), String> {
        shell::rename_path(from, to)
    }

    fn create_folder(&self, path: &Path) -> Result<(), String> {
        shell::create_folder(path)
    }

    fn create_file(&self, path: &Path) -> Result<(), String> {
        shell::create_file(path)
    }

    fn copy_path(&self, from: &Path, to: &Path) -> Result<(), String> {
        shell::copy_path(from, to)
    }

    fn move_path(&self, from: &Path, to: &Path) -> Result<(), String> {
        shell::move_path(from, to)
    }

    fn recycle_path(&self, path: &Path) -> Result<(), String> {
        shell::recycle_path(path)
    }

    fn copy_text(&self, text: &str) -> Result<(), String> {
        let token = win_clipboard::SelfCopy::Text(text.to_owned());
        self.clipboard_worker.expect_self_copy(token.clone());
        match win_clipboard::copy_text(text) {
            Ok(()) => Ok(()),
            Err(err) => {
                self.clipboard_worker.cancel_self_copy(&token);
                Err(err)
            }
        }
    }

    fn copy_text_concealed(&self, text: &str) -> Result<(), String> {
        let token = win_clipboard::SelfCopy::Text(text.to_owned());
        self.clipboard_worker.expect_self_copy(token.clone());
        #[cfg(windows)]
        let result = win_clipboard::copy_text_concealed(text);
        #[cfg(not(windows))]
        let result = win_clipboard::copy_text(text);
        match result {
            Ok(()) => Ok(()),
            Err(err) => {
                self.clipboard_worker.cancel_self_copy(&token);
                Err(err)
            }
        }
    }

    fn paste_text(
        &self,
        _text: &str,
        cursor_left: usize,
        restore_previous: bool,
    ) -> Result<(), String> {
        // The UI copies the text first through `copy_text` (with self-copy suppression), hides
        // the overlay, then calls here. Actions from the visible overlay restore and verify the
        // captured foreground window before synthesizing Ctrl+V; hidden custom-hotkey actions
        // paste into whatever window is currently foreground. Do not infer this from the shared
        // visible flag, which the preceding hide has already cleared.
        let target = if restore_previous {
            self.previous_foreground()
        } else {
            win_windows::foreground_window()
        };
        input::paste_after_restore(target, cursor_left)
    }

    fn reveal_path(&self, path: &Path) -> Result<(), String> {
        self.restore_for_launch();
        shell::reveal_path(path)
    }

    fn open_terminal(&self, dir: &Path) -> Result<(), String> {
        self.restore_for_launch();
        shell::open_terminal(dir)
    }

    fn kill_process(&self, pid: u32) -> Result<(), String> {
        win_windows::kill_process(pid)
    }

    fn copy_image(&self, path: &Path) -> Result<(), String> {
        let token = win_clipboard::SelfCopy::Image;
        self.clipboard_worker.expect_self_copy(token.clone());
        match win_clipboard::copy_image_file(path) {
            Ok(()) => Ok(()),
            Err(err) => {
                self.clipboard_worker.cancel_self_copy(&token);
                Err(err)
            }
        }
    }

    fn save_clipboard_image(&self, source: &Path, dest: &Path) -> Result<(), String> {
        crate::platform::save_clipboard_image_file(source, dest)
    }

    fn read_text_file(&self, path: &Path, max_bytes: usize) -> Result<String, String> {
        crate::platform::read_text_file_bounded(path, max_bytes)
    }

    fn compress_paths(&self, paths: &[PathBuf], dest: &Path) -> Result<(), String> {
        crate::zip_writer::compress_paths(paths, dest)
    }

    fn show_hud(&self, title: &str, body: &str) {
        self.show_hud_for_duration(title, body, crate::hud::DEFAULT_TOAST_DURATION);
    }

    fn show_hud_for(&self, title: &str, body: &str, duration: std::time::Duration) {
        self.show_hud_for_duration(title, body, duration);
    }

    fn notify(&self, title: &str, body: &str) {
        system::notification_beep();
        self.show_hud(title, body);
    }

    fn open_in_editor(&self, path: &Path) -> Result<(), String> {
        shell::open_in_editor(path)
    }

    fn open_folder(&self, path: &Path) -> Result<(), String> {
        shell::open_folder(path)
    }

    fn clipboard_command(&self, command: ClipboardCommand) {
        self.clipboard_worker.send(command);
    }

    fn sync_tray(&self, paused: bool) {
        tray::sync_menu(&self.tray_slot, paused);
    }

    fn list_windows(&self) -> Vec<WindowEntry> {
        win_windows::list_windows(std::process::id())
    }

    fn refresh_apps(&self) {
        if self.scan_in_flight.swap(true, Ordering::AcqRel) {
            return;
        }
        #[cfg(windows)]
        crate::platform::windows::version::clear_file_description_cache();
        let handle = self.handle.clone();
        let in_flight = Arc::clone(&self.scan_in_flight);
        let spawned = std::thread::Builder::new()
            .name("runecall-scan".to_owned())
            .spawn(move || {
                let _reset = ResetFlag(in_flight);
                let scan = catalog::scan_start_menu();
                handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                    s.finish_app_scan(scan.apps, scan.issues);
                });
            });
        if let Err(err) = spawned {
            self.scan_in_flight.store(false, Ordering::Release);
            eprintln!("runecall: could not start Start Menu scan: {err}");
        }
    }

    fn refresh_icons(&self, requests: Vec<IconRequest>) {
        if requests.is_empty() {
            return;
        }
        {
            let mut pending = self.icon_pending.lock().unwrap_or_else(|e| e.into_inner());
            pending.extend(requests);
            if self.icon_scan_in_flight.swap(true, Ordering::AcqRel) {
                // Queue the latest batch so reloads/scans never silently drop icons.
                return;
            }
        }
        let handle = self.handle.clone();
        let in_flight = Arc::clone(&self.icon_scan_in_flight);
        let pending_queue = Arc::clone(&self.icon_pending);
        let cache_dir = self.icon_cache_dir.clone();
        let worker_in_flight = Arc::clone(&in_flight);
        let worker_pending = Arc::clone(&pending_queue);
        let spawned = std::thread::Builder::new()
            .name("runecall-icons".to_owned())
            .spawn(move || {
                let mut reset = IconWorkerReset {
                    in_flight: worker_in_flight,
                    pending: worker_pending,
                    disarmed: false,
                };
                #[allow(clippy::let_unit_value)]
                let _com = icons::init_com_guard();
                let own_pid = std::process::id();
                loop {
                    let current = {
                        let mut pending = pending_queue.lock().unwrap_or_else(|e| e.into_inner());
                        let current = std::mem::take(&mut *pending);
                        if current.is_empty() {
                            reset.in_flight.store(false, Ordering::Release);
                            reset.disarmed = true;
                            break;
                        }
                        current
                    };
                    let mut window_sources: HashMap<String, String> = HashMap::new();
                    if current.iter().any(|request| request.source.is_empty()) {
                        for window in win_windows::list_windows(own_pid) {
                            let Some(key) = window.icon_key.clone() else {
                                continue;
                            };
                            if window_sources.contains_key(&key) {
                                continue;
                            }
                            if let Some(source) = icons::window_icon_source(&window) {
                                window_sources.insert(key, source);
                            }
                        }
                    }
                    let mut batch: Vec<(String, Pixels)> = Vec::new();
                    let mut missed: Vec<String> = Vec::new();
                    for request in current {
                        let source = if request.source.is_empty() {
                            match window_sources.get(&request.key) {
                                Some(source) => source.as_str(),
                                None => {
                                    missed.push(request.key);
                                    continue;
                                }
                            }
                        } else {
                            request.source.as_str()
                        };
                        let (width, height, rgba) = match icons::cached_icon_rgba(
                            &cache_dir,
                            source,
                            request.shell_parse,
                        ) {
                            Ok(icon) => icon,
                            Err(_) => {
                                missed.push(request.key);
                                continue;
                            }
                        };
                        batch.push((request.key, Pixels::from_rgba(width, height, rgba)));
                        // Publish in small batches so cold caches fill rows progressively.
                        if batch.len() >= 12 {
                            let done = std::mem::take(&mut batch);
                            handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                                s.finish_icon_batch(done);
                            });
                        }
                    }
                    if !batch.is_empty() {
                        handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                            s.finish_icon_batch(batch);
                        });
                    }
                    if !missed.is_empty() {
                        handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                            s.finish_icon_misses(missed);
                        });
                    }
                }
            });
        if let Err(err) = spawned {
            let missed: Vec<String> = {
                let mut pending = self.icon_pending.lock().unwrap_or_else(|e| e.into_inner());
                self.icon_scan_in_flight.store(false, Ordering::Release);
                std::mem::take(&mut *pending)
                    .into_iter()
                    .map(|request| request.key)
                    .collect()
            };
            if !missed.is_empty() {
                self.handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                    s.finish_icon_misses(missed);
                });
            }
            eprintln!("runecall: could not start icon worker: {err}");
        }
    }

    fn load_clipboard_image(&self, request: ClipImageRequest) {
        self.clip_image_generation
            .fetch_max(request.generation, Ordering::AcqRel);
        if request.kind == ClipImageKind::Preview {
            self.clip_image_preview_sequence
                .fetch_max(request.sequence, Ordering::AcqRel);
        }
        if let Err(err) = self.clip_image_sender.send(request) {
            eprintln!("runecall: clipboard image worker unavailable: {err}");
        }
    }

    fn cancel_clipboard_images(&self, generation: u64) {
        self.clip_image_generation
            .fetch_max(generation, Ordering::AcqRel);
    }

    fn run_ocr(&self, request: OcrRequest) {
        if let Err(err) = self.ocr_sender.send(request) {
            eprintln!("runecall: OCR worker unavailable: {err}");
        }
    }

    fn run_screen_ocr(&self, generation: u64) -> Result<(), String> {
        self.capture_cancel.cancel();
        let request = CaptureRequest {
            generation,
            epoch: self.capture_cancel.epoch(),
        };
        self.screen_ocr_sender
            .send(request)
            .map_err(|_| "Text from Screen worker is unavailable".to_owned())
    }

    fn pick_screen_color(&self, generation: u64) -> Result<(), String> {
        self.capture_cancel.cancel();
        let request = CaptureRequest {
            generation,
            epoch: self.capture_cancel.epoch(),
        };
        self.color_picker_sender
            .send(request)
            .map_err(|_| "Colour picker worker is unavailable".to_owned())
    }

    #[cfg(target_os = "linux")]
    fn missing_screen_ocr_tools(&self) -> Vec<String> {
        native::deps::missing_screen_ocr_tools()
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    #[cfg(target_os = "linux")]
    fn missing_color_picker_tools(&self) -> Vec<String> {
        native::deps::missing_color_picker_tools()
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    #[cfg(target_os = "linux")]
    fn dependency_install_command(&self, tools: &[&str]) -> Option<String> {
        native::deps::install_command(tools)
    }

    #[cfg(target_os = "linux")]
    fn missing_tools_for_error(&self, error: &str) -> Vec<String> {
        let mut tools = native::deps::tools_for_error(error);
        if tools.is_empty()
            && error.contains("No controllable backlight or DDC/CI display found")
            && !native::command_exists("brightnessctl")
            && !native::command_exists("ddcutil")
        {
            tools = vec!["brightnessctl", "ddcutil"];
        }
        tools.into_iter().map(str::to_owned).collect()
    }

    fn load_file_preview(&self, request: FilePreviewRequest) {
        if let Err(err) = self.preview_sender.send(request) {
            eprintln!("runecall: preview worker unavailable: {err}");
        }
    }

    fn loads_file_index_cache_async(&self) -> bool {
        true
    }

    fn refresh_files(&self, request: FileScanRequest) {
        if let Some(cancel) = self
            .privileged_scan_cancel
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .take()
        {
            cancel.store(true, Ordering::Release);
        }
        {
            let mut slot = self
                .privileged_files
                .lock()
                .unwrap_or_else(|err| err.into_inner());
            *slot = (request.generation, Arc::clone(&request.privileged_files));
        }
        self.sync_file_watcher(&request.roots);
        if request.roots.is_empty() {
            // A generation bump in the app already discards any in-flight result.
            {
                let mut slot = self
                    .file_index_cache
                    .slot
                    .lock()
                    .unwrap_or_else(|err| err.into_inner());
                *slot = None;
                self.file_index_cache.epoch.fetch_add(1, Ordering::AcqRel);
                let cleared = &self.file_index_cache.cleared_generation;
                let mut current = cleared.load(Ordering::Acquire);
                while request.generation > current {
                    match cleared.compare_exchange_weak(
                        current,
                        request.generation,
                        Ordering::AcqRel,
                        Ordering::Acquire,
                    ) {
                        Ok(_) => break,
                        Err(actual) => current = actual,
                    }
                }
            }
            let mut schedule = self
                .file_scan_schedule
                .lock()
                .unwrap_or_else(|err| err.into_inner());
            if let Some(cancel) = &schedule.cancel {
                cancel.store(true, Ordering::Release);
            }
            if let Some((_, cancel)) = schedule.pending.take() {
                cancel.store(true, Ordering::Release);
            }
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut schedule = self
                .file_scan_schedule
                .lock()
                .unwrap_or_else(|err| err.into_inner());
            if schedule.in_flight {
                if let Some(current) = &schedule.cancel {
                    current.store(true, Ordering::Release);
                }
                if let Some((_, old_cancel)) = schedule.pending.replace((request, cancel)) {
                    old_cancel.store(true, Ordering::Release);
                }
                return;
            }
            schedule.in_flight = true;
            schedule.cancel = Some(Arc::clone(&cancel));
            schedule.pending = Some((request, cancel));
        }
        self.spawn_file_scan();
    }

    fn scan_privileged_routes(&self, request: PrivilegedScanRequest) -> Result<(), String> {
        let cancel = Arc::new(AtomicBool::new(false));
        if let Some(previous) = self
            .privileged_scan_cancel
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .replace(Arc::clone(&cancel))
        {
            previous.store(true, Ordering::Release);
        }
        let handle = self.handle.clone();
        let index_lock = Arc::clone(&self.file_index_lock);
        let cache_slot = Arc::clone(&self.file_index_cache);
        let privileged_slot = Arc::clone(&self.privileged_files);
        let spawned = std::thread::Builder::new()
            .name("runecall-files-privileged".to_owned())
            .spawn(move || {
                let PrivilegedScanRequest {
                    generation,
                    roots,
                    routes,
                    cache_path,
                    existing_files,
                    existing_privileged: _,
                } = request;
                let routes_scanned = routes.len();
                match crate::privileged_scan::run_elevated_scan(&routes, &cancel) {
                    Ok(outcome) => {
                        let _index_guard = index_lock.lock().unwrap_or_else(|err| err.into_inner());
                        if cancel.load(Ordering::Acquire) {
                            return;
                        }
                        let up_to_date = {
                            let slot = privileged_slot
                                .lock()
                                .unwrap_or_else(|err| err.into_inner());
                            slot.0 == generation
                        };
                        if !up_to_date {
                            return;
                        }
                        let existing_privileged =
                            privileged_files_for_generation(&privileged_slot, generation);
                        // Rebase onto the latest normal cache so watcher updates made while the
                        // elevated helper was running are preserved.
                        let current_normal = {
                            let slot = cache_slot
                                .slot
                                .lock()
                                .unwrap_or_else(|err| err.into_inner());
                            slot.as_ref()
                                .filter(|state| {
                                    state.generation == generation && state.roots == roots
                                })
                                .map(|state| Arc::clone(&state.files))
                        };
                        let (merged, merged_privileged, added) = match current_normal {
                            Some(normal) => {
                                let (_, merged_privileged, added) =
                                    crate::file_index::merge_privileged_scan(
                                        &[],
                                        &existing_privileged,
                                        &routes,
                                        &roots,
                                        outcome.files,
                                    );
                                let merged = if merged_privileged.is_empty() {
                                    normal
                                } else {
                                    Arc::new(crate::file_index::merge_file_lists(
                                        (*normal).clone(),
                                        &merged_privileged,
                                    ))
                                };
                                (merged, merged_privileged, added)
                            }
                            None => {
                                let (merged, privileged, added) =
                                    crate::file_index::merge_privileged_scan(
                                        &existing_files,
                                        &existing_privileged,
                                        &routes,
                                        &roots,
                                        outcome.files,
                                    );
                                (Arc::new(merged), privileged, added)
                            }
                        };
                        if let Some(cache_path) = &cache_path
                            && let Err(err) = crate::file_index::save_cache(
                                cache_path,
                                &roots,
                                &crate::file_index::FileScanOptions::privileged(),
                                &merged_privileged,
                            )
                        {
                            eprintln!("runecall: privileged file index cache: {err}");
                        }
                        let merged_privileged = Arc::new(merged_privileged);
                        {
                            let mut slot = privileged_slot
                                .lock()
                                .unwrap_or_else(|err| err.into_inner());
                            if slot.0 != generation {
                                return;
                            }
                            *slot = (generation, Arc::clone(&merged_privileged));
                        }
                        // Queue the UI update while holding the index lock so watcher batches
                        // either appear before this result or merge against the new privileged set.
                        handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                            s.finish_privileged_file_scan_computed_for(
                                generation,
                                merged,
                                merged_privileged,
                                added,
                                routes_scanned,
                                outcome.issues,
                                outcome.privileged_routes,
                            );
                        });
                    }
                    Err(err) => {
                        if cancel.load(Ordering::Acquire) {
                            return;
                        }
                        handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                            s.finish_privileged_file_scan_error_for(generation, err);
                        });
                    }
                }
            });
        if let Err(err) = spawned {
            return Err(format!("Could not start privileged scan worker: {err}"));
        }
        Ok(())
    }

    fn apply_file_watch(&self, request: FileWatchRequest) -> bool {
        self.file_watch_sender
            .send(FileWatchMessage::Apply(request))
            .is_ok()
    }

    fn flush_file_index_cache(&self) {
        let _ = self.file_watch_sender.send(FileWatchMessage::Flush(None));
    }

    fn flush_file_index_cache_blocking(&self, timeout: Duration) {
        if self.file_index_shutdown_flushed.load(Ordering::Acquire) {
            return;
        }
        let deadline = Instant::now() + timeout;
        // Cancel any in-flight scan before waiting so the worker can acquire the index lock.
        {
            let mut schedule = self
                .file_scan_schedule
                .lock()
                .unwrap_or_else(|err| err.into_inner());
            if let Some(cancel) = schedule.cancel.take() {
                cancel.store(true, Ordering::Release);
            }
            if let Some((_, cancel)) = schedule.pending.take() {
                cancel.store(true, Ordering::Release);
            }
        }
        let (ack_tx, ack_rx) = mpsc::sync_channel(1);
        if self
            .file_watch_sender
            .send(FileWatchMessage::Flush(Some(ack_tx)))
            .is_err()
        {
            self.file_index_shutdown_flushed
                .store(true, Ordering::Release);
            return;
        }
        let acked = match deadline.checked_duration_since(Instant::now()) {
            Some(remaining) if !remaining.is_zero() => ack_rx.recv_timeout(remaining).is_ok(),
            _ => ack_rx.try_recv().is_ok(),
        };
        if acked {
            self.file_index_shutdown_flushed
                .store(true, Ordering::Release);
        }
    }

    fn run_script(&self, request: ScriptRunRequest) -> Result<(), String> {
        let captured =
            shell::spawn_script_captured(&request.program, &request.args, request.cwd.as_deref())?;
        let mut child = captured.child;
        let job = Arc::new(captured.job);
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "could not capture script stdout".to_owned())?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| "could not capture script stderr".to_owned())?;
        let slot = ScriptChildSlot {
            child: Arc::new(Mutex::new(Some(child))),
            job,
            cancelled: Arc::new(AtomicBool::new(false)),
        };
        self.script_children
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .insert(request.run_id, slot.clone());
        let handle = self.handle.clone();
        let children = Arc::clone(&self.script_children);
        let worker_slot = slot.clone();
        let run_id = request.run_id;
        let spawned = std::thread::Builder::new()
            .name("runecall-script".to_owned())
            .spawn(move || {
                let mut wait_error: Option<String> = None;
                let stdout_reader = match std::thread::Builder::new()
                    .name("runecall-script-out".to_owned())
                    .spawn(move || read_capped(stdout))
                {
                    Ok(handle) => Some(handle),
                    Err(err) => {
                        wait_error = Some(format!("could not start script stdout reader: {err}"));
                        None
                    }
                };
                let stderr_reader = match std::thread::Builder::new()
                    .name("runecall-script-err".to_owned())
                    .spawn(move || read_capped(stderr))
                {
                    Ok(handle) => Some(handle),
                    Err(err) => {
                        wait_error.get_or_insert_with(|| {
                            format!("could not start script stderr reader: {err}")
                        });
                        None
                    }
                };
                let mut exit_code: Option<i32> = None;
                if wait_error.is_none() {
                    loop {
                        let mut guard = worker_slot
                            .child
                            .lock()
                            .unwrap_or_else(|err| err.into_inner());
                        let Some(child) = guard.as_mut() else {
                            break;
                        };
                        match child.try_wait() {
                            Ok(Some(status)) => {
                                exit_code = status.code();
                                guard.take();
                                break;
                            }
                            Ok(None) => {}
                            Err(err) => {
                                wait_error = Some(format!("could not wait for script: {err}"));
                                let _ = child.kill();
                                guard.take();
                                break;
                            }
                        }
                        drop(guard);
                        std::thread::sleep(Duration::from_millis(20));
                    }
                }
                // Terminate any descendants still holding inherited stdout/stderr pipes before
                // joining the readers, so completion/cancellation can never hang on a grandchild.
                worker_slot.job.terminate();
                let (stdout_text, stdout_truncated) = stdout_reader
                    .map(|reader| reader.join().unwrap_or_else(|_| (String::new(), false)))
                    .unwrap_or_else(|| (String::new(), false));
                let (stderr_text, stderr_truncated) = stderr_reader
                    .map(|reader| reader.join().unwrap_or_else(|_| (String::new(), false)))
                    .unwrap_or_else(|| (String::new(), false));
                let result = ScriptRunResult {
                    exit_code,
                    stdout: stdout_text,
                    stderr: stderr_text,
                    truncated: stdout_truncated || stderr_truncated,
                    cancelled: worker_slot.cancelled.load(Ordering::Acquire),
                    error: wait_error,
                };
                children
                    .lock()
                    .unwrap_or_else(|err| err.into_inner())
                    .remove(&run_id);
                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                    s.finish_script_run(run_id, result, tx);
                });
            });
        if let Err(err) = spawned {
            if let Some(slot) = self
                .script_children
                .lock()
                .unwrap_or_else(|err| err.into_inner())
                .remove(&request.run_id)
            {
                slot.job.terminate();
                if let Some(mut child) = slot
                    .child
                    .lock()
                    .unwrap_or_else(|err| err.into_inner())
                    .take()
                {
                    let _ = child.kill();
                }
            }
            return Err(format!("could not start script worker: {err}"));
        }
        Ok(())
    }

    fn cancel_script(&self, run_id: u64) {
        let slot = self
            .script_children
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .get(&run_id)
            .cloned();
        let Some(slot) = slot else {
            return;
        };
        let mut guard = slot.child.lock().unwrap_or_else(|err| err.into_inner());
        if let Some(child) = guard.as_mut() {
            slot.job.terminate();
            let _ = child.kill();
            slot.cancelled.store(true, Ordering::Release);
        } else {
            slot.job.terminate();
        }
    }

    fn run_system_action(&self, action: SystemAction) -> Result<String, String> {
        if action == SystemAction::ToggleKeepAwake {
            let mut guard = self
                .keep_awake
                .lock()
                .unwrap_or_else(|err| err.into_inner());
            if guard.is_some() {
                *guard = None;
                return Ok("Keep Awake off".to_owned());
            }
            *guard = Some(system::start_keep_awake()?);
            return Ok("Keep Awake on".to_owned());
        }
        if action.is_window_snap() {
            let hwnd = self.previous_foreground.load(Ordering::Acquire);
            return win_windows::snap_window(hwnd, action);
        }
        let result = system::run(action)?;
        if action == SystemAction::CopyLocalIp {
            self.copy_text(&result)?;
            return Ok(format!("Copied {result}"));
        }
        Ok(result)
    }

    fn read_system_status(&self) -> crate::system_status::SystemStatusInfo {
        system::read_system_status()
    }

    fn read_brightness(&self) -> Result<crate::brightness::BrightnessInfo, String> {
        brightness::read()
    }

    fn set_brightness(&self, percent: u8) -> Result<crate::brightness::BrightnessInfo, String> {
        brightness::set(percent)
    }

    fn read_audio(&self) -> Result<crate::audio::AudioInfo, String> {
        audio::snapshot()
    }

    fn set_default_audio_device(
        &self,
        flow: crate::audio::AudioFlow,
        id: &str,
    ) -> Result<crate::audio::AudioInfo, String> {
        audio::set_default_device(flow, id)
    }

    fn set_audio_volume(&self, percent: u8) -> Result<crate::audio::AudioInfo, String> {
        audio::set_volume(percent)
    }

    fn set_audio_mute(&self, muted: bool) -> Result<crate::audio::AudioInfo, String> {
        audio::set_mute(muted)
    }

    fn read_media(&self) -> crate::media::MediaState {
        if let Some(worker) = &self.media_worker {
            worker.refresh();
            if let Some(state) = worker.cached() {
                return state;
            }
        }
        crate::media::MediaState::Unknown
    }

    fn media_command(
        &self,
        action: crate::media::MediaAction,
    ) -> Result<crate::media::MediaCommandAck, String> {
        let worker = self
            .media_worker
            .as_ref()
            .ok_or_else(|| "Media worker is unavailable".to_owned())?;
        worker.command(action)?;
        Ok(crate::media::MediaCommandAck::Pending)
    }

    fn startup_enabled(&self) -> bool {
        system::startup_enabled()
    }

    fn set_startup_enabled(&self, enabled: bool) -> Result<(), String> {
        system::set_startup_enabled(enabled)
    }

    fn refresh_currency(&self, cache_path: PathBuf, now_unix: u64, force: bool) {
        let existing = crate::eval::CurrencyRates::load_cache(&cache_path);
        if !force && !existing.is_stale(now_unix) {
            return;
        }
        let handle = self.handle.clone();
        let _ = std::thread::Builder::new()
            .name("runecall-currency".to_owned())
            .spawn(move || match crate::eval::currency::fetch_live(now_unix) {
                Ok(rates) => {
                    let _ = rates.save_cache(&cache_path);
                    handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                        s.set_currency_rates(rates, force);
                    });
                }
                Err(err) if force => {
                    handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                        s.notice = Some(crate::model::Notice::error(format!(
                            "Could not refresh rates: {err}"
                        )));
                    });
                }
                Err(_) => {}
            });
    }

    fn check_for_updates(&self, manual: bool) {
        let handle = self.handle.clone();
        crate::updater::spawn_update_check(manual, move |event| {
            let handle = handle.clone();
            handle.update(move |s: &mut AppState, tx: &mut Tx| {
                s.on_update_event(event, tx);
            });
        });
    }

    fn set_hotkey(&self, target: HotkeyTarget, chord: &str) -> Result<(), HotkeyError> {
        let trimmed = chord.trim();
        if trimmed.is_empty() {
            if target == HotkeyTarget::Main {
                return Err(HotkeyError::new(
                    trimmed,
                    HotkeyErrorKind::InvalidShortcut("Main hotkey cannot be empty".to_owned()),
                ));
            }
            #[cfg(target_os = "linux")]
            self.linux_hotkeys.clear(target.clone());
            self.clear_stored_hotkeys(&target);
            return Ok(());
        }
        let shortcut = trimmed
            .parse::<Shortcut>()
            .map_err(|err| HotkeyError::from_shortcut_error(&err, trimmed))?;
        shortcut
            .require_modifier()
            .map_err(|err| HotkeyError::from_shortcut_error(&err, trimmed))?;
        // On Hyprland and Sway, use instant local compositor IPC binds instead of Rune's
        // Wayland GlobalShortcuts portal (which can block up to 2 minutes waiting for consent).
        #[cfg(target_os = "linux")]
        if native::is_hyprland() || native::is_sway() {
            self.linux_hotkeys.bind(target.clone(), trimmed)?;
            self.clear_stored_hotkeys(&target);
            return Ok(());
        }
        // On other Wayland desktops (GNOME/KDE), register via portal on a background thread so
        // consent dialogues never freeze the UI event loop. Track the returned id so rebinds and
        // clears unregister the real registration instead of leaking it.
        #[cfg(target_os = "linux")]
        if native::is_wayland() {
            let generation = self.async_hotkeys.begin(target.clone());
            let tracker = Arc::clone(&self.async_hotkeys);
            let handle = self.handle.clone();
            let chord_owned = trimmed.to_owned();
            let target_owned = target.clone();
            let spawned = std::thread::Builder::new()
                .name("runecall-hotkey".to_owned())
                .spawn(move || {
                    let registered = match &target_owned {
                        HotkeyTarget::Main => handle
                            .register_shortcut(shortcut, |s: &mut AppState, tx: &mut Tx| {
                                s.toggle(tx)
                            }),
                        HotkeyTarget::Clipboard => handle
                            .register_shortcut(shortcut, |s: &mut AppState, tx: &mut Tx| {
                                s.toggle_clipboard_scope(tx)
                            }),
                        HotkeyTarget::Entry(id) => {
                            let id = id.clone();
                            handle.register_shortcut(
                                shortcut,
                                move |s: &mut AppState, tx: &mut Tx| s.run_entry_hotkey(&id, tx),
                            )
                        }
                    };
                    match registered {
                        Ok(new_id) => {
                            match tracker.finish_success(target_owned, generation, new_id) {
                                RegistrationOutcome::Applied { old_id } => {
                                    if let Some(old_id) = old_id {
                                        let _ = handle.unregister_shortcut(old_id);
                                    }
                                }
                                RegistrationOutcome::Stale { discard_id } => {
                                    let _ = handle.unregister_shortcut(discard_id);
                                }
                            }
                        }
                        Err(err) => {
                            if tracker.finish_failure(target_owned.clone(), generation) {
                                let subcmd = match &target_owned {
                                    HotkeyTarget::Main => "toggle".to_owned(),
                                    HotkeyTarget::Clipboard => "clipboard".to_owned(),
                                    HotkeyTarget::Entry(id) => format!("trigger '{id}'"),
                                };
                                let hotkey_err =
                                    HotkeyError::from_shortcut_error(&err, &chord_owned);
                                let message = hotkey_err.portal_warning(&subcmd);
                                eprintln!("runecall: {message}");
                                handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                                    s.add_startup_warning(message);
                                });
                            }
                        }
                    }
                });
            if let Err(err) = spawned {
                return Err(HotkeyError::new(
                    trimmed,
                    HotkeyErrorKind::Backend(format!("Could not start hotkey worker: {err}")),
                ));
            }
            return Ok(());
        }
        let registered = match &target {
            HotkeyTarget::Main => self
                .handle
                .register_shortcut(shortcut, |s: &mut AppState, tx: &mut Tx| s.toggle(tx)),
            HotkeyTarget::Clipboard => self
                .handle
                .register_shortcut(shortcut, |s: &mut AppState, tx: &mut Tx| {
                    s.toggle_clipboard_scope(tx)
                }),
            HotkeyTarget::Entry(id) => {
                let id = id.clone();
                self.handle
                    .register_shortcut(shortcut, move |s: &mut AppState, tx: &mut Tx| {
                        s.run_entry_hotkey(&id, tx)
                    })
            }
        };
        let new_id = match registered {
            Ok(id) => {
                #[cfg(target_os = "linux")]
                {
                    self.linux_hotkeys.clear(target.clone());
                    if let Some(old_id) = self.async_hotkeys.cancel(target.clone()) {
                        let _ = self.handle.unregister_shortcut(old_id);
                    }
                }
                id
            }
            #[cfg(target_os = "linux")]
            Err(rune::ShortcutError::PermissionDenied | rune::ShortcutError::Unsupported) => {
                self.linux_hotkeys.bind(target.clone(), trimmed)?;
                self.clear_stored_hotkeys(&target);
                return Ok(());
            }
            Err(err) => return Err(HotkeyError::from_shortcut_error(&err, trimmed)),
        };
        let old_id = match &target {
            HotkeyTarget::Main => self
                .main_shortcut_id
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .replace(new_id),
            HotkeyTarget::Clipboard => self
                .clipboard_shortcut_id
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .replace(new_id),
            HotkeyTarget::Entry(id) => self
                .entry_shortcut_ids
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(id.clone(), new_id),
        };
        if let Some(old_id) = old_id {
            let _ = self.handle.unregister_shortcut(old_id);
        }
        Ok(())
    }
}

impl RealHost {
    /// Remove stored shortcut ids for `target` without touching compositor-native bindings.
    fn clear_stored_hotkeys(&self, target: &HotkeyTarget) {
        let old_id = match target {
            HotkeyTarget::Main => self
                .main_shortcut_id
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take(),
            HotkeyTarget::Clipboard => self
                .clipboard_shortcut_id
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take(),
            HotkeyTarget::Entry(id) => self
                .entry_shortcut_ids
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(id),
        };
        if let Some(old_id) = old_id {
            let _ = self.handle.unregister_shortcut(old_id);
        }
        #[cfg(target_os = "linux")]
        if let Some(old_id) = self.async_hotkeys.cancel(target.clone()) {
            let _ = self.handle.unregister_shortcut(old_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn read_capped_keeps_prefix_and_flags_truncation() {
        assert_eq!(
            read_capped(Cursor::new(b"hello".to_vec())),
            ("hello".to_owned(), false)
        );
        let (text, truncated) = read_capped(Cursor::new(vec![b'a'; SCRIPT_OUTPUT_CAP + 10]));
        assert_eq!(text.len(), SCRIPT_OUTPUT_CAP);
        assert!(truncated);
    }

    #[test]
    fn disarmed_file_scan_guard_leaves_new_scan_state_untouched() {
        let schedule = Arc::new(Mutex::new(FileScanSchedule {
            in_flight: true,
            pending: None,
            cancel: None,
        }));
        let mut guard = FileScanGuard {
            schedule: Arc::clone(&schedule),
            armed: true,
        };
        guard.armed = false;
        drop(guard);
        assert!(
            schedule
                .lock()
                .unwrap_or_else(|err| err.into_inner())
                .in_flight,
            "disarmed guard must not clear a successor scan"
        );
        drop(FileScanGuard {
            schedule: Arc::clone(&schedule),
            armed: true,
        });
        assert!(
            !schedule
                .lock()
                .unwrap_or_else(|err| err.into_inner())
                .in_flight
        );
    }

    #[test]
    fn noop_watch_events_do_not_clone_shared_file_index() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        std::fs::create_dir_all(root.join(".git")).unwrap();
        let keep = root.join("keep.txt");
        std::fs::write(&keep, "x").unwrap();
        let ignored = root.join(".git").join("index");
        std::fs::write(&ignored, "y").unwrap();
        let roots = vec![root.clone()];
        let files = vec![FileEntry::from_path(keep.clone())];
        let shared = Arc::new(files.clone());
        let cache: FileIndexCacheSlot = Arc::new(FileIndexCache::default());
        let lock = Mutex::new(());
        let cache_path = dir.path().join("file-index.json");
        *cache.slot.lock().unwrap_or_else(|err| err.into_inner()) = Some(CachedFileIndex {
            generation: 1,
            roots: roots.clone(),
            options: crate::file_index::FileScanOptions::default(),
            cache_path: cache_path.clone(),
            files: Arc::clone(&shared),
            keys: Some(crate::file_index::file_index_keys(&files)),
            dirty: false,
            last_change: Instant::now(),
            revision: 1,
        });
        let outcome = apply_file_watch_to_cache(
            &cache,
            &lock,
            1,
            &roots,
            std::slice::from_ref(&ignored),
            &cache_path,
        );
        assert!(matches!(outcome, FileWatchOutcome::Unchanged));
        let slot = cache.slot.lock().unwrap_or_else(|err| err.into_inner());
        let state = slot.as_ref().expect("state restored");
        assert!(
            Arc::ptr_eq(&state.files, &shared),
            "ignored watcher event must not deep-clone the shared index"
        );
        drop(slot);

        let empty_dir = root.join("empty");
        std::fs::create_dir(&empty_dir).unwrap();
        let outcome = apply_file_watch_to_cache(
            &cache,
            &lock,
            1,
            &roots,
            std::slice::from_ref(&empty_dir),
            &cache_path,
        );
        assert!(matches!(outcome, FileWatchOutcome::Unchanged));
        let slot = cache.slot.lock().unwrap_or_else(|err| err.into_inner());
        let state = slot.as_ref().expect("state restored");
        assert!(
            Arc::ptr_eq(&state.files, &shared),
            "empty new directory must not deep-clone the shared index"
        );
    }

    #[test]
    fn file_watch_cache_reuses_memory_and_debounces_disk_writes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        std::fs::create_dir_all(&root).unwrap();
        let keep = root.join("keep.txt");
        std::fs::write(&keep, "x").unwrap();
        let roots = vec![root.clone()];
        let files = vec![FileEntry::from_path(keep.clone())];
        let cache_path = dir.path().join("file-index.json");
        let options = crate::file_index::FileScanOptions::default();
        crate::file_index::save_cache(&cache_path, &roots, &options, &files).unwrap();
        let cache: FileIndexCacheSlot = Arc::new(FileIndexCache::default());
        let lock = Mutex::new(());

        let created = root.join("new.txt");
        std::fs::write(&created, "y").unwrap();
        let outcome = apply_file_watch_to_cache(
            &cache,
            &lock,
            1,
            &roots,
            std::slice::from_ref(&created),
            &cache_path,
        );
        assert!(matches!(outcome, FileWatchOutcome::Updated(ref files) if files.len() == 2));
        assert!(
            cache
                .slot
                .lock()
                .unwrap_or_else(|err| err.into_inner())
                .as_ref()
                .unwrap()
                .dirty
        );

        // A valid dirty cache still flushes normally.
        flush_file_index_cache(&cache, &lock);
        assert!(
            !cache
                .slot
                .lock()
                .unwrap_or_else(|err| err.into_inner())
                .as_ref()
                .unwrap()
                .dirty
        );
        let saved = crate::file_index::load_cache(&cache_path, &roots, &options).unwrap();
        assert_eq!(saved.len(), 2);

        // Corrupt the disk cache: a same-generation update must reuse memory, not reload disk,
        // and the flush must preserve the damaged destination instead of replacing it.
        std::fs::write(&cache_path, b"corrupt").unwrap();
        let damaged = std::fs::read(&cache_path).unwrap();
        std::fs::remove_file(&keep).unwrap();
        let outcome = apply_file_watch_to_cache(
            &cache,
            &lock,
            1,
            &roots,
            std::slice::from_ref(&keep),
            &cache_path,
        );
        assert!(matches!(outcome, FileWatchOutcome::Updated(ref files) if files.len() == 1));
        assert!(file_index_flush_delay(&cache).is_some());
        flush_file_index_cache(&cache, &lock);
        assert!(
            cache
                .slot
                .lock()
                .unwrap_or_else(|err| err.into_inner())
                .as_ref()
                .unwrap()
                .dirty
        );
        assert_eq!(std::fs::read(&cache_path).unwrap(), damaged);
        assert!(crate::file_index::load_cache(&cache_path, &roots, &options).is_none());

        let stale = apply_file_watch_to_cache(
            &cache,
            &lock,
            0,
            &roots,
            std::slice::from_ref(&created),
            &cache_path,
        );
        assert!(matches!(stale, FileWatchOutcome::Stale));

        // Clearing the cache raises the cleared-generation floor; older watch requests are stale.
        cache
            .slot
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .take();
        cache.epoch.fetch_add(1, Ordering::AcqRel);
        cache.cleared_generation.store(5, Ordering::Release);
        let stale_after_clear = apply_file_watch_to_cache(
            &cache,
            &lock,
            4,
            &roots,
            std::slice::from_ref(&created),
            &cache_path,
        );
        assert!(matches!(stale_after_clear, FileWatchOutcome::Stale));

        // Post-save restore only resurrects state when the epoch is unchanged.
        let make_state = || CachedFileIndex {
            generation: 5,
            roots: roots.clone(),
            options: options.clone(),
            cache_path: cache_path.clone(),
            files: Arc::new(files.clone()),
            keys: Some(crate::file_index::file_index_keys(&files)),
            dirty: false,
            last_change: Instant::now(),
            revision: 1,
        };
        let epoch = cache.epoch.load(Ordering::Acquire);
        restore_flushed_state(&cache, epoch, make_state());
        assert!(
            cache
                .slot
                .lock()
                .unwrap_or_else(|err| err.into_inner())
                .is_some()
        );
        cache
            .slot
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .take();
        cache.epoch.fetch_add(1, Ordering::AcqRel);
        restore_flushed_state(&cache, epoch, make_state());
        assert!(
            cache
                .slot
                .lock()
                .unwrap_or_else(|err| err.into_inner())
                .is_none()
        );
    }
}
