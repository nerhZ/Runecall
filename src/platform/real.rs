//! Native host backed by the retained Rune window.
//!
//! Owns the Rune window, fixed-top placement, entrance scheduling, Start Menu/icon workers,
//! `commands.toml` watcher, shell launching, foreground restoration, window switching, and the
//! clipboard worker handle.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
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

mod file_cache;
mod host;
mod plugin_services;
mod workers;

use file_cache::*;
use plugin_services::*;
use workers::*;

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
    initial_plugin_discovery: Mutex<Option<(Vec<DiscoveredPlugin>, Vec<PluginIssue>)>>,
    plugin_sender: mpsc::Sender<PluginWorkerMessage>,
    artwork_dispatcher: PluginArtworkDispatcher,
    _plugin_worker: Option<std::thread::JoinHandle<()>>,
    plugin_status_ticker: Arc<(Mutex<bool>, Condvar)>,
    plugin_status_ticker_started: AtomicBool,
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
        if let Some(initial) = self
            .initial_plugin_discovery
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .take()
        {
            return initial;
        }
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
        *self
            .initial_plugin_discovery
            .lock()
            .unwrap_or_else(|err| err.into_inner()) = None;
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
            .recv_timeout(Duration::from_secs(12))
            .map_err(|err| match err {
                mpsc::RecvTimeoutError::Timeout => "Timed out while removing the plugin".to_owned(),
                mpsc::RecvTimeoutError::Disconnected => {
                    "Plugin host disconnected while removing the plugin".to_owned()
                }
            })?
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
                        crate::plugins::marketplace::extract_preverified_plugin_zip_with_constraints(
                            &bytes,
                            &request.plugin_id,
                            request.expected_version.as_deref(),
                            request.max_allowed_surface.as_ref(),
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

    fn startup_enabled(&self) -> Result<bool, String> {
        system::startup_enabled()
    }

    fn set_startup_enabled(&self, enabled: bool) -> Result<(), String> {
        system::set_startup_enabled(enabled)
    }

    #[cfg(target_os = "windows")]
    fn shell_ready(&self) -> bool {
        win_windows::shell_ready()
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
                        s.overlays.notice = Some(crate::model::Notice::error(format!(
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

#[cfg(test)]
mod tests;
