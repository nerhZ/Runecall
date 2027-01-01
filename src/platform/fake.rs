//! In-memory host for deterministic state and Rune runtime tests.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use rune::Tx;

use crate::audio::{AudioDevice, AudioFlow, AudioInfo};
use crate::media::{MediaAction, MediaCommandAck, MediaInfo, MediaPlayback, MediaState};
use crate::model::{HotkeyTarget, LaunchTarget, SystemAction, WindowEntry};
use crate::platform::{
    AppUninstallRequest, ClipImageRequest, ClipboardCommand, FilePreviewRequest, FileScanRequest,
    HotkeyError, HotkeyErrorKind, LauncherMonitor, OcrRequest, PrivilegedScanRequest,
    ScriptRunRequest, UiHost, UninstallOutcome,
};

type PluginPreferenceWrite = (
    String,
    BTreeMap<String, serde_json::Value>,
    Vec<String>,
    BTreeMap<String, crate::plugins::store::DirectoryGrantInput>,
);

#[derive(Clone, Debug)]
struct FakeAudioState {
    outputs: Vec<AudioDevice>,
    inputs: Vec<AudioDevice>,
    volume: u8,
    muted: bool,
}

impl Default for FakeAudioState {
    fn default() -> Self {
        Self {
            outputs: vec![
                AudioDevice {
                    id: "out:speakers".into(),
                    name: "Speakers (Realtek Audio)".into(),
                    is_default: true,
                },
                AudioDevice {
                    id: "out:headphones".into(),
                    name: "Headphones".into(),
                    is_default: false,
                },
            ],
            inputs: vec![
                AudioDevice {
                    id: "in:microphone".into(),
                    name: "Microphone Array (Realtek Audio)".into(),
                    is_default: true,
                },
                AudioDevice {
                    id: "in:line".into(),
                    name: "Line In".into(),
                    is_default: false,
                },
            ],
            volume: 60,
            muted: false,
        }
    }
}

impl FakeAudioState {
    fn info(&self) -> AudioInfo {
        AudioInfo {
            outputs: self.outputs.clone(),
            inputs: self.inputs.clone(),
            volume: self.volume,
            muted: self.muted,
        }
    }
}

#[derive(Clone, Debug)]
struct FakeMediaState {
    current: Option<MediaInfo>,
    error: Option<String>,
    commands: Vec<MediaAction>,
    reads: u32,
}

impl Default for FakeMediaState {
    fn default() -> Self {
        Self {
            current: Some(MediaInfo {
                title: "Midnight City".into(),
                artist: "M83".into(),
                album: "Hurry Up, We're Dreaming".into(),
                app: "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".into(),
                playback: MediaPlayback::Playing,
            }),
            error: None,
            commands: Vec::new(),
            reads: 0,
        }
    }
}

#[derive(Default)]
struct FakeHostInner {
    visible: Cell<bool>,
    entrance_requests: Cell<u32>,
    quit_requested: Cell<bool>,
    launches: RefCell<Vec<LaunchTarget>>,
    launch_restore_flags: RefCell<Vec<bool>>,
    admin_launches: RefCell<Vec<LaunchTarget>>,
    uninstall_requests: RefCell<Vec<AppUninstallRequest>>,
    uninstall_error: RefCell<Option<String>>,
    uninstall_outcome: Cell<UninstallOutcome>,
    dead_shortcuts: RefCell<Vec<PathBuf>>,
    copied_files: RefCell<Vec<Vec<PathBuf>>>,
    renamed_paths: RefCell<Vec<(PathBuf, PathBuf)>>,
    created_folders: RefCell<Vec<PathBuf>>,
    created_files: RefCell<Vec<PathBuf>>,
    copied_paths: RefCell<Vec<(PathBuf, PathBuf)>>,
    moved_paths: RefCell<Vec<(PathBuf, PathBuf)>>,
    recycled_paths: RefCell<Vec<PathBuf>>,
    file_error: RefCell<Option<String>>,
    copied: RefCell<Vec<String>>,
    pasted: RefCell<Vec<(String, usize)>>,
    paste_restore_flags: RefCell<Vec<bool>>,
    focused_windows: RefCell<Vec<isize>>,
    killed_pids: RefCell<Vec<u32>>,
    revealed_paths: RefCell<Vec<String>>,
    opened_terminals: RefCell<Vec<String>>,
    opened_paths: RefCell<Vec<String>>,
    copied_images: RefCell<Vec<String>>,
    saved_clipboard_images: RefCell<Vec<(PathBuf, PathBuf)>>,
    compressed_zips: RefCell<Vec<(Vec<PathBuf>, PathBuf)>>,
    huds: RefCell<Vec<(String, String)>>,
    hud_durations: RefCell<Vec<std::time::Duration>>,
    notifications: RefCell<Vec<(String, String)>>,
    keep_awake: Cell<bool>,
    clipboard_commands: RefCell<Vec<ClipboardCommand>>,
    tray_syncs: RefCell<Vec<bool>>,
    opened_editors: RefCell<Vec<String>>,
    opened_folders: RefCell<Vec<String>>,
    windows: RefCell<Vec<WindowEntry>>,
    launch_error: RefCell<Option<String>>,
    admin_error: RefCell<Option<String>>,
    copy_error: RefCell<Option<String>>,
    paste_error: RefCell<Option<String>>,
    focus_error: RefCell<Option<String>>,
    kill_error: RefCell<Option<String>>,
    editor_error: RefCell<Option<String>>,
    folder_error: RefCell<Option<String>>,
    refresh_apps_calls: Cell<u32>,
    icon_requests: RefCell<Vec<crate::platform::IconRequest>>,
    clip_image_requests: RefCell<Vec<ClipImageRequest>>,
    clip_image_cancels: RefCell<Vec<u64>>,
    memory_trim_requests: Cell<u32>,
    file_scan_roots: RefCell<Vec<PathBuf>>,
    file_scan_requests: RefCell<Vec<FileScanRequest>>,
    privileged_scan_requests: RefCell<Vec<PrivilegedScanRequest>>,
    privileged_scan_error: RefCell<Option<String>>,
    file_index_flushes: Cell<u32>,
    blocking_file_index_flushes: Cell<u32>,
    ocr_requests: RefCell<Vec<OcrRequest>>,
    screen_ocr_requests: RefCell<Vec<u64>>,
    screen_ocr_error: RefCell<Option<String>>,
    color_pick_requests: RefCell<Vec<u64>>,
    color_pick_error: RefCell<Option<String>>,
    missing_screen_ocr_tools: RefCell<Vec<String>>,
    missing_color_picker_tools: RefCell<Vec<String>>,
    dependency_install_command: RefCell<Option<String>>,
    missing_tools_for_error: RefCell<Vec<String>>,
    file_preview_requests: RefCell<Vec<FilePreviewRequest>>,
    system_actions: RefCell<Vec<SystemAction>>,
    system_status: RefCell<Option<crate::system_status::SystemStatusInfo>>,
    brightness: RefCell<Option<crate::brightness::BrightnessInfo>>,
    brightness_error: RefCell<Option<String>>,
    brightness_sets: RefCell<Vec<u8>>,
    brightness_reads: Cell<u32>,
    audio: RefCell<Option<FakeAudioState>>,
    audio_error: RefCell<Option<String>>,
    audio_default_calls: RefCell<Vec<(AudioFlow, String)>>,
    audio_volume_sets: RefCell<Vec<u8>>,
    audio_mute_sets: RefCell<Vec<bool>>,
    audio_reads: Cell<u32>,
    media: RefCell<FakeMediaState>,
    script_runs: RefCell<Vec<ScriptRunRequest>>,
    cancelled_scripts: RefCell<Vec<u64>>,
    script_run_error: RefCell<Option<String>>,
    hotkeys: RefCell<Vec<(HotkeyTarget, String)>>,
    /// Injected registration failures keyed by normalized chord: an OS-level conflict is
    /// chord-global, so any target attempting that chord fails. Empty map by default.
    hotkey_errors: RefCell<HashMap<String, HotkeyErrorKind>>,
    /// Models rune's global shortcut-service condition: when down, every registration
    /// returns NotRunning regardless of target or chord.
    shortcut_service_down: Cell<bool>,
    startup: Cell<bool>,
    startup_failure: RefCell<Option<(String, Option<bool>)>>,
    startup_query_error: RefCell<Option<String>>,
    shell_not_ready: Cell<bool>,
    defer_entrance: Cell<bool>,
    launcher_monitor: RefCell<Option<LauncherMonitor>>,
    plugin_discovery: RefCell<(
        Vec<crate::plugins::DiscoveredPlugin>,
        Vec<crate::plugins::PluginIssue>,
    )>,
    plugin_requests: RefCell<Vec<crate::plugins::PluginHostRequest>>,
    plugin_shutdown_calls: Cell<u32>,
    plugin_preferences: RefCell<BTreeMap<String, BTreeMap<String, serde_json::Value>>>,
    plugin_preference_writes: RefCell<Vec<PluginPreferenceWrite>>,
    uninstalled_plugins: RefCell<Vec<String>>,
    plugin_dev_paths: RefCell<Vec<String>>,
    plugin_registry_json: RefCell<Option<String>>,
    plugin_registry_error: RefCell<Option<String>>,
    plugin_archive_bytes: RefCell<Option<Vec<u8>>>,
    plugin_archive_error: RefCell<Option<String>>,
    plugin_registry_cache: RefCell<Option<String>>,
    plugin_registry_fetches: RefCell<Vec<String>>,
    plugin_archive_fetches: RefCell<Vec<String>>,
    marketplace_registry_requests: RefCell<Vec<String>>,
    marketplace_install_requests:
        RefCell<Vec<crate::plugins::marketplace::MarketplaceInstallRequest>>,
    clipboard_text: RefCell<Option<String>>,
    plugin_artwork_requests: RefCell<Vec<crate::plugins::artwork::PluginArtworkRequest>>,
    plugin_artwork_cancels: RefCell<Vec<u64>>,
    plugin_dir_grants: RefCell<BTreeMap<String, BTreeMap<String, String>>>,
    plugin_fs_root_statuses: RefCell<BTreeMap<String, Vec<crate::plugins::PluginFsRootStatus>>>,
}

/// Shared handle around recorded host calls. Cloning keeps pointing at the same log.
#[derive(Clone, Default)]
pub struct FakeHost {
    inner: Rc<FakeHostInner>,
}

#[allow(dead_code)]
impl FakeHost {
    pub fn new() -> Self {
        Self::default()
    }

    /// Mimic the real host's deferred entrance so tests can inspect the transparent first frame.
    pub fn set_defer_entrance(&self, deferred: bool) {
        self.inner.defer_entrance.set(deferred);
    }

    /// Model the desktop shell (Explorer taskbar) not being ready yet during early logon startup.
    pub fn set_shell_ready(&self, ready: bool) {
        self.inner.shell_not_ready.set(!ready);
    }

    /// Fail the next startup toggle, optionally applying the new state before returning the error
    /// to model a partial update such as removing a legacy Run entry after COM task deletion fails.
    pub fn fail_next_startup_toggle(&self, message: &str, applied: Option<bool>) {
        *self.inner.startup_failure.borrow_mut() = Some((message.to_owned(), applied));
    }

    /// Make startup-state queries fail to model an unavailable Task Scheduler service.
    pub fn fail_startup_query(&self, message: Option<&str>) {
        *self.inner.startup_query_error.borrow_mut() = message.map(str::to_owned);
    }

    /// Configure the monitor the launcher is considered to be on for Settings placement tests.
    pub fn set_launcher_monitor(&self, monitor: Option<LauncherMonitor>) {
        *self.inner.launcher_monitor.borrow_mut() = monitor;
    }

    pub fn with_windows(windows: Vec<WindowEntry>) -> Self {
        let host = Self::new();
        host.set_windows(windows);
        host
    }

    pub fn set_windows(&self, windows: Vec<WindowEntry>) {
        *self.inner.windows.borrow_mut() = windows;
    }

    pub fn set_launch_error(&self, message: Option<&str>) {
        *self.inner.launch_error.borrow_mut() = message.map(str::to_owned);
    }

    pub fn set_admin_error(&self, message: Option<&str>) {
        *self.inner.admin_error.borrow_mut() = message.map(str::to_owned);
    }

    pub fn uninstall_requests(&self) -> Vec<AppUninstallRequest> {
        self.inner.uninstall_requests.borrow().clone()
    }

    pub fn set_uninstall_error(&self, message: Option<&str>) {
        *self.inner.uninstall_error.borrow_mut() = message.map(str::to_owned);
    }

    pub fn set_uninstall_outcome(&self, outcome: UninstallOutcome) {
        self.inner.uninstall_outcome.set(outcome);
    }

    /// Simulate an existing shortcut whose resolved target is missing.
    pub fn set_shortcut_dead(&self, path: &Path, dead: bool) {
        let mut dead_paths = self.inner.dead_shortcuts.borrow_mut();
        let existing = dead_paths
            .iter()
            .position(|dead_path| crate::path_browse::same_path(dead_path, path));
        match (dead, existing) {
            (true, None) => dead_paths.push(path.to_path_buf()),
            (false, Some(index)) => {
                dead_paths.remove(index);
            }
            _ => {}
        }
    }

    pub fn set_copy_error(&self, message: Option<&str>) {
        *self.inner.copy_error.borrow_mut() = message.map(str::to_owned);
    }

    pub fn set_paste_error(&self, message: Option<&str>) {
        *self.inner.paste_error.borrow_mut() = message.map(str::to_owned);
    }

    pub fn set_focus_error(&self, message: Option<&str>) {
        *self.inner.focus_error.borrow_mut() = message.map(str::to_owned);
    }

    pub fn set_kill_error(&self, message: Option<&str>) {
        *self.inner.kill_error.borrow_mut() = message.map(str::to_owned);
    }

    pub fn set_editor_error(&self, message: Option<&str>) {
        *self.inner.editor_error.borrow_mut() = message.map(str::to_owned);
    }

    pub fn set_folder_error(&self, message: Option<&str>) {
        *self.inner.folder_error.borrow_mut() = message.map(str::to_owned);
    }

    pub fn is_visible(&self) -> bool {
        self.inner.visible.get()
    }

    pub fn entrance_requests(&self) -> u32 {
        self.inner.entrance_requests.get()
    }

    pub fn quit_requested(&self) -> bool {
        self.inner.quit_requested.get()
    }

    pub fn launches(&self) -> Vec<LaunchTarget> {
        self.inner.launches.borrow().clone()
    }

    pub fn launch_restore_flags(&self) -> Vec<bool> {
        self.inner.launch_restore_flags.borrow().clone()
    }

    pub fn admin_launches(&self) -> Vec<LaunchTarget> {
        self.inner.admin_launches.borrow().clone()
    }

    pub fn copied(&self) -> Vec<String> {
        self.inner.copied.borrow().clone()
    }

    pub fn copied_files(&self) -> Vec<Vec<PathBuf>> {
        self.inner.copied_files.borrow().clone()
    }

    pub fn renamed_paths(&self) -> Vec<(PathBuf, PathBuf)> {
        self.inner.renamed_paths.borrow().clone()
    }

    pub fn created_folders(&self) -> Vec<PathBuf> {
        self.inner.created_folders.borrow().clone()
    }

    pub fn created_files(&self) -> Vec<PathBuf> {
        self.inner.created_files.borrow().clone()
    }

    pub fn copied_paths(&self) -> Vec<(PathBuf, PathBuf)> {
        self.inner.copied_paths.borrow().clone()
    }

    pub fn moved_paths(&self) -> Vec<(PathBuf, PathBuf)> {
        self.inner.moved_paths.borrow().clone()
    }

    pub fn recycled_paths(&self) -> Vec<PathBuf> {
        self.inner.recycled_paths.borrow().clone()
    }

    pub fn set_file_error(&self, message: Option<&str>) {
        *self.inner.file_error.borrow_mut() = message.map(str::to_owned);
    }

    pub fn pasted(&self) -> Vec<(String, usize)> {
        self.inner.pasted.borrow().clone()
    }

    pub fn paste_restore_flags(&self) -> Vec<bool> {
        self.inner.paste_restore_flags.borrow().clone()
    }

    pub fn focused_windows(&self) -> Vec<isize> {
        self.inner.focused_windows.borrow().clone()
    }

    pub fn killed_pids(&self) -> Vec<u32> {
        self.inner.killed_pids.borrow().clone()
    }

    pub fn revealed_paths(&self) -> Vec<String> {
        self.inner.revealed_paths.borrow().clone()
    }

    pub fn opened_terminals(&self) -> Vec<String> {
        self.inner.opened_terminals.borrow().clone()
    }

    pub fn opened_paths(&self) -> Vec<String> {
        self.inner.opened_paths.borrow().clone()
    }

    pub fn copied_images(&self) -> Vec<String> {
        self.inner.copied_images.borrow().clone()
    }

    pub fn saved_clipboard_images(&self) -> Vec<(PathBuf, PathBuf)> {
        self.inner.saved_clipboard_images.borrow().clone()
    }

    pub fn compressed_zips(&self) -> Vec<(Vec<PathBuf>, PathBuf)> {
        self.inner.compressed_zips.borrow().clone()
    }

    pub fn plugin_requests(&self) -> Vec<crate::plugins::PluginHostRequest> {
        self.inner.plugin_requests.borrow().clone()
    }

    pub fn plugin_shutdown_calls(&self) -> u32 {
        self.inner.plugin_shutdown_calls.get()
    }

    pub fn set_plugin_preferences(
        &self,
        plugin_id: &str,
        values: BTreeMap<String, serde_json::Value>,
    ) {
        self.inner
            .plugin_preferences
            .borrow_mut()
            .insert(plugin_id.to_owned(), values);
    }

    pub fn plugin_preference_writes(&self) -> Vec<PluginPreferenceWrite> {
        self.inner.plugin_preference_writes.borrow().clone()
    }

    pub fn plugin_dir_grants(&self, plugin_id: &str) -> BTreeMap<String, String> {
        self.inner
            .plugin_dir_grants
            .borrow()
            .get(plugin_id)
            .cloned()
            .unwrap_or_default()
    }

    pub fn set_plugin_fs_root_statuses(
        &self,
        plugin_id: &str,
        statuses: Vec<crate::plugins::PluginFsRootStatus>,
    ) {
        self.inner
            .plugin_fs_root_statuses
            .borrow_mut()
            .insert(plugin_id.to_owned(), statuses);
    }

    pub fn plugin_artwork_cancels(&self) -> Vec<u64> {
        self.inner.plugin_artwork_cancels.borrow().clone()
    }

    pub fn uninstalled_plugins(&self) -> Vec<String> {
        self.inner.uninstalled_plugins.borrow().clone()
    }

    pub fn plugin_dev_paths(&self) -> Vec<String> {
        self.inner.plugin_dev_paths.borrow().clone()
    }

    pub fn set_plugin_registry_json(&self, json: &str) {
        *self.inner.plugin_registry_json.borrow_mut() = Some(json.to_owned());
        *self.inner.plugin_registry_error.borrow_mut() = None;
    }

    pub fn set_plugin_registry_error(&self, message: Option<&str>) {
        *self.inner.plugin_registry_error.borrow_mut() = message.map(str::to_owned);
    }

    pub fn set_plugin_archive_bytes(&self, bytes: &[u8]) {
        *self.inner.plugin_archive_bytes.borrow_mut() = Some(bytes.to_vec());
        *self.inner.plugin_archive_error.borrow_mut() = None;
    }

    pub fn set_plugin_archive_error(&self, message: Option<&str>) {
        *self.inner.plugin_archive_error.borrow_mut() = message.map(str::to_owned);
    }

    pub fn plugin_registry_fetches(&self) -> Vec<String> {
        self.inner.plugin_registry_fetches.borrow().clone()
    }

    pub fn plugin_archive_fetches(&self) -> Vec<String> {
        self.inner.plugin_archive_fetches.borrow().clone()
    }

    pub fn marketplace_registry_requests(&self) -> Vec<String> {
        self.inner.marketplace_registry_requests.borrow().clone()
    }

    pub fn marketplace_install_requests(
        &self,
    ) -> Vec<crate::plugins::marketplace::MarketplaceInstallRequest> {
        self.inner.marketplace_install_requests.borrow().clone()
    }

    pub fn set_plugin_registry_cache(&self, json: Option<&str>) {
        *self.inner.plugin_registry_cache.borrow_mut() = json.map(str::to_owned);
    }

    pub fn plugin_artwork_requests(&self) -> Vec<crate::plugins::artwork::PluginArtworkRequest> {
        self.inner.plugin_artwork_requests.borrow().clone()
    }

    pub fn set_discovered_plugins(
        &self,
        plugins: Vec<crate::plugins::DiscoveredPlugin>,
        issues: Vec<crate::plugins::PluginIssue>,
    ) {
        *self.inner.plugin_discovery.borrow_mut() = (plugins, issues);
    }

    pub fn set_clipboard_text(&self, text: Option<&str>) {
        *self.inner.clipboard_text.borrow_mut() = text.map(str::to_owned);
    }

    pub fn huds(&self) -> Vec<(String, String)> {
        self.inner.huds.borrow().clone()
    }

    pub fn hud_durations(&self) -> Vec<std::time::Duration> {
        self.inner.hud_durations.borrow().clone()
    }

    pub fn notifications(&self) -> Vec<(String, String)> {
        self.inner.notifications.borrow().clone()
    }

    pub fn keep_awake(&self) -> bool {
        self.inner.keep_awake.get()
    }

    pub fn clipboard_commands(&self) -> Vec<ClipboardCommand> {
        self.inner.clipboard_commands.borrow().clone()
    }

    pub fn tray_syncs(&self) -> Vec<bool> {
        self.inner.tray_syncs.borrow().clone()
    }

    pub fn opened_editors(&self) -> Vec<String> {
        self.inner.opened_editors.borrow().clone()
    }

    pub fn opened_folders(&self) -> Vec<String> {
        self.inner.opened_folders.borrow().clone()
    }

    pub fn refresh_apps_calls(&self) -> u32 {
        self.inner.refresh_apps_calls.get()
    }

    pub fn icon_requests(&self) -> Vec<crate::platform::IconRequest> {
        self.inner.icon_requests.borrow().clone()
    }

    pub fn clip_image_requests(&self) -> Vec<ClipImageRequest> {
        self.inner.clip_image_requests.borrow().clone()
    }

    pub fn clip_image_cancels(&self) -> Vec<u64> {
        self.inner.clip_image_cancels.borrow().clone()
    }

    pub fn memory_trim_requests(&self) -> u32 {
        self.inner.memory_trim_requests.get()
    }

    pub fn file_scan_roots(&self) -> Vec<PathBuf> {
        self.inner.file_scan_roots.borrow().clone()
    }

    pub fn file_scan_requests(&self) -> Vec<FileScanRequest> {
        self.inner.file_scan_requests.borrow().clone()
    }

    pub fn file_index_flushes(&self) -> u32 {
        self.inner.file_index_flushes.get()
    }

    pub fn blocking_file_index_flushes(&self) -> u32 {
        self.inner.blocking_file_index_flushes.get()
    }

    pub fn last_file_scan_request(&self) -> Option<FileScanRequest> {
        self.inner.file_scan_requests.borrow().last().cloned()
    }

    pub fn privileged_scan_requests(&self) -> Vec<PrivilegedScanRequest> {
        self.inner.privileged_scan_requests.borrow().clone()
    }

    pub fn last_privileged_scan_request(&self) -> Option<PrivilegedScanRequest> {
        self.inner.privileged_scan_requests.borrow().last().cloned()
    }

    pub fn set_privileged_scan_error(&self, message: Option<&str>) {
        *self.inner.privileged_scan_error.borrow_mut() = message.map(str::to_owned);
    }

    pub fn ocr_requests(&self) -> Vec<OcrRequest> {
        self.inner.ocr_requests.borrow().clone()
    }

    pub fn screen_ocr_requests(&self) -> Vec<u64> {
        self.inner.screen_ocr_requests.borrow().clone()
    }

    pub fn set_screen_ocr_error(&self, message: Option<&str>) {
        *self.inner.screen_ocr_error.borrow_mut() = message.map(str::to_owned);
    }

    pub fn color_pick_requests(&self) -> Vec<u64> {
        self.inner.color_pick_requests.borrow().clone()
    }

    pub fn set_color_pick_error(&self, message: Option<&str>) {
        *self.inner.color_pick_error.borrow_mut() = message.map(str::to_owned);
    }

    pub fn set_missing_screen_ocr_tools(&self, tools: &[&str]) {
        *self.inner.missing_screen_ocr_tools.borrow_mut() =
            tools.iter().map(|tool| (*tool).to_owned()).collect();
    }

    pub fn set_missing_color_picker_tools(&self, tools: &[&str]) {
        *self.inner.missing_color_picker_tools.borrow_mut() =
            tools.iter().map(|tool| (*tool).to_owned()).collect();
    }

    pub fn set_dependency_install_command(&self, command: Option<&str>) {
        *self.inner.dependency_install_command.borrow_mut() = command.map(str::to_owned);
    }

    pub fn set_missing_tools_for_error(&self, tools: &[&str]) {
        *self.inner.missing_tools_for_error.borrow_mut() =
            tools.iter().map(|tool| (*tool).to_owned()).collect();
    }

    pub fn file_preview_requests(&self) -> Vec<FilePreviewRequest> {
        self.inner.file_preview_requests.borrow().clone()
    }

    pub fn last_file_preview_request(&self) -> Option<FilePreviewRequest> {
        self.inner.file_preview_requests.borrow().last().cloned()
    }

    pub fn system_actions(&self) -> Vec<SystemAction> {
        self.inner.system_actions.borrow().clone()
    }

    /// Set the fake display's reported brightness (defaults to 60% on a 0 to 100 range).
    pub fn set_brightness_info(&self, percent: u8, min: u32, max: u32) {
        *self.inner.brightness.borrow_mut() =
            Some(crate::brightness::BrightnessInfo { percent, min, max });
    }

    pub fn brightness_info(&self) -> crate::brightness::BrightnessInfo {
        (*self.inner.brightness.borrow()).unwrap_or(crate::brightness::BrightnessInfo {
            percent: 60,
            min: 0,
            max: 100,
        })
    }

    /// Simulate an unsupported display or adapter failure for both read and set.
    pub fn set_brightness_error(&self, message: Option<&str>) {
        *self.inner.brightness_error.borrow_mut() = message.map(str::to_owned);
    }

    pub fn brightness_sets(&self) -> Vec<u8> {
        self.inner.brightness_sets.borrow().clone()
    }

    pub fn brightness_reads(&self) -> u32 {
        self.inner.brightness_reads.get()
    }

    fn fake_audio(&self) -> FakeAudioState {
        self.inner.audio.borrow().clone().unwrap_or_default()
    }

    pub fn audio_info(&self) -> AudioInfo {
        self.fake_audio().info()
    }

    /// Replace the fake audio devices and volume state.
    pub fn set_audio_state(
        &self,
        outputs: Vec<AudioDevice>,
        inputs: Vec<AudioDevice>,
        volume: u8,
        muted: bool,
    ) {
        *self.inner.audio.borrow_mut() = Some(FakeAudioState {
            outputs,
            inputs,
            volume: volume.min(100),
            muted,
        });
    }

    /// Simulate a missing Core Audio stack or access failure for read and write calls.
    pub fn set_audio_error(&self, message: Option<&str>) {
        *self.inner.audio_error.borrow_mut() = message.map(str::to_owned);
    }

    pub fn audio_default_calls(&self) -> Vec<(AudioFlow, String)> {
        self.inner.audio_default_calls.borrow().clone()
    }

    pub fn audio_volume_sets(&self) -> Vec<u8> {
        self.inner.audio_volume_sets.borrow().clone()
    }

    pub fn audio_mute_sets(&self) -> Vec<bool> {
        self.inner.audio_mute_sets.borrow().clone()
    }

    pub fn audio_reads(&self) -> u32 {
        self.inner.audio_reads.get()
    }

    pub fn media_info(&self) -> Option<MediaInfo> {
        self.inner.media.borrow().current.clone()
    }

    /// Replace or clear the fake active media session.
    pub fn set_media_info(&self, info: Option<MediaInfo>) {
        self.inner.media.borrow_mut().current = info;
    }

    /// Simulate an unavailable SMTC stack for reads and commands.
    pub fn set_media_error(&self, message: Option<&str>) {
        self.inner.media.borrow_mut().error = message.map(str::to_owned);
    }

    pub fn media_commands(&self) -> Vec<MediaAction> {
        self.inner.media.borrow().commands.clone()
    }

    pub fn media_reads(&self) -> u32 {
        self.inner.media.borrow().reads
    }

    pub fn script_runs(&self) -> Vec<ScriptRunRequest> {
        self.inner.script_runs.borrow().clone()
    }

    pub fn cancelled_scripts(&self) -> Vec<u64> {
        self.inner.cancelled_scripts.borrow().clone()
    }

    pub fn set_script_run_error(&self, message: Option<&str>) {
        *self.inner.script_run_error.borrow_mut() = message.map(str::to_owned);
    }

    pub fn hotkey_updates(&self) -> Vec<(HotkeyTarget, String)> {
        self.inner.hotkeys.borrow().clone()
    }

    /// Inject a registration failure for one chord (any target attempting it fails);
    /// `None` clears it. Models an OS-level conflict, which is chord-global rather than
    /// per-target, and the reported chord is always the chord actually attempted.
    /// Clears (empty chords) always succeed, mirroring the real host.
    pub fn set_hotkey_error(&self, chord: &str, kind: Option<HotkeyErrorKind>) {
        let mut errors = self.inner.hotkey_errors.borrow_mut();
        let key = chord.trim().to_ascii_lowercase();
        match kind {
            Some(kind) => {
                errors.insert(key, kind);
            }
            None => {
                errors.remove(&key);
            }
        }
    }

    /// Model the global shortcut service being down: every non-empty registration returns
    /// NotRunning, whatever the target or chord.
    pub fn set_shortcut_service_down(&self, down: bool) {
        self.inner.shortcut_service_down.set(down);
    }

    pub fn set_system_status(&self, status: crate::system_status::SystemStatusInfo) {
        *self.inner.system_status.borrow_mut() = Some(status);
    }
}

impl UiHost for FakeHost {
    fn launcher_monitor(&self) -> Option<LauncherMonitor> {
        *self.inner.launcher_monitor.borrow()
    }

    fn set_visible(&self, visible: bool, tx: &mut Tx) {
        self.inner.visible.set(visible);
        if visible {
            tx.focus_when_shown("query", false);
        }
    }

    fn queue_entrance(&self) -> bool {
        self.inner
            .entrance_requests
            .set(self.inner.entrance_requests.get() + 1);
        self.inner.defer_entrance.get()
    }

    fn quit(&self) {
        self.inner.quit_requested.set(true);
    }

    fn discover_plugins(
        &self,
    ) -> (
        Vec<crate::plugins::DiscoveredPlugin>,
        Vec<crate::plugins::PluginIssue>,
    ) {
        self.inner.plugin_discovery.borrow().clone()
    }

    fn plugin_request(&self, request: crate::plugins::PluginHostRequest) {
        self.inner.plugin_requests.borrow_mut().push(request);
    }

    fn plugin_shutdown_all(&self) {
        self.inner
            .plugin_shutdown_calls
            .set(self.inner.plugin_shutdown_calls.get() + 1);
    }

    fn set_plugin_dev_paths(&self, paths: &[String]) {
        *self.inner.plugin_dev_paths.borrow_mut() = paths.to_vec();
    }

    fn read_plugin_preferences(
        &self,
        plugin_id: &str,
    ) -> Result<BTreeMap<String, serde_json::Value>, String> {
        Ok(self
            .inner
            .plugin_preferences
            .borrow()
            .get(plugin_id)
            .cloned()
            .unwrap_or_default())
    }

    fn write_plugin_preferences(
        &self,
        plugin_id: &str,
        values: &BTreeMap<String, serde_json::Value>,
        secret_keys: &[String],
        dir_grants: &BTreeMap<String, crate::plugins::store::DirectoryGrantInput>,
    ) -> Result<(), String> {
        self.inner.plugin_preference_writes.borrow_mut().push((
            plugin_id.to_owned(),
            values.clone(),
            secret_keys.to_vec(),
            dir_grants.clone(),
        ));
        let mut stored = self.inner.plugin_preferences.borrow_mut();
        let entry = stored.entry(plugin_id.to_owned()).or_default();
        for (key, value) in values {
            let is_secret = secret_keys.iter().any(|secret| secret == key);
            if is_secret
                && value
                    .as_str()
                    .is_some_and(|text| text == crate::plugins::SECRET_PREF_MASK)
            {
                continue;
            }
            if is_secret && value.as_str().is_some_and(str::is_empty) {
                entry.remove(key);
            } else {
                entry.insert(key.clone(), value.clone());
            }
        }
        drop(stored);
        let mut grants = self.inner.plugin_dir_grants.borrow_mut();
        let entry = grants.entry(plugin_id.to_owned()).or_default();
        for (key, grant) in dir_grants {
            if grant.value.trim().is_empty() {
                entry.remove(key);
            } else {
                entry.insert(key.clone(), grant.value.clone());
            }
        }
        Ok(())
    }

    fn read_plugin_fs_root_statuses(
        &self,
        plugin_id: &str,
        _preferences: &[runecall_plugin_proto::manifest::PreferenceSpec],
        _fs_read: &[String],
    ) -> Result<Vec<crate::plugins::PluginFsRootStatus>, String> {
        Ok(self
            .inner
            .plugin_fs_root_statuses
            .borrow()
            .get(plugin_id)
            .cloned()
            .unwrap_or_default())
    }

    fn uninstall_plugin(&self, plugin_id: &str) -> Result<(), String> {
        if !crate::plugins::valid_plugin_id(plugin_id) {
            return Err("Invalid plugin ID".to_owned());
        }
        self.inner
            .uninstalled_plugins
            .borrow_mut()
            .push(plugin_id.to_owned());
        self.inner.plugin_preferences.borrow_mut().remove(plugin_id);
        self.inner
            .plugin_discovery
            .borrow_mut()
            .0
            .retain(|plugin| plugin.manifest.id != plugin_id);
        Ok(())
    }

    fn stop_plugin_worker(&self, plugin_id: &str) {
        self.inner.plugin_requests.borrow_mut().push(
            crate::plugins::PluginHostRequest::StopPlugin {
                plugin_id: plugin_id.to_owned(),
            },
        );
    }

    fn fetch_plugin_registry(&self, url: &str) -> Result<String, String> {
        crate::plugins::marketplace::validate_marketplace_url(url)?;
        self.inner
            .plugin_registry_fetches
            .borrow_mut()
            .push(url.to_owned());
        if let Some(message) = self.inner.plugin_registry_error.borrow().as_ref() {
            return Err(message.clone());
        }
        let Some(json) = self.inner.plugin_registry_json.borrow().clone() else {
            return Err("No mock plugin registry configured".to_owned());
        };
        if json.len() > crate::plugins::marketplace::MAX_REGISTRY_BYTES {
            return Err("Plugin registry response exceeds the 2 MiB limit".to_owned());
        }
        Ok(json)
    }

    fn download_plugin_archive(&self, url: &str) -> Result<Vec<u8>, String> {
        crate::plugins::marketplace::validate_marketplace_url(url)?;
        self.inner
            .plugin_archive_fetches
            .borrow_mut()
            .push(url.to_owned());
        if let Some(message) = self.inner.plugin_archive_error.borrow().as_ref() {
            return Err(message.clone());
        }
        let Some(bytes) = self.inner.plugin_archive_bytes.borrow().clone() else {
            return Err("No mock plugin archive configured".to_owned());
        };
        if bytes.len() > crate::plugins::marketplace::MAX_ARCHIVE_BYTES {
            return Err("Plugin archive exceeds the 64 MiB limit".to_owned());
        }
        Ok(bytes)
    }

    fn read_plugin_registry_cache(&self) -> Result<Option<String>, String> {
        Ok(self.inner.plugin_registry_cache.borrow().clone())
    }

    fn write_plugin_registry_cache(&self, json: &str) -> Result<(), String> {
        *self.inner.plugin_registry_cache.borrow_mut() = Some(json.to_owned());
        Ok(())
    }

    fn spawn_plugin_registry_fetch(&self, url: &str) {
        self.inner
            .marketplace_registry_requests
            .borrow_mut()
            .push(url.to_owned());
    }

    fn spawn_plugin_install(
        &self,
        request: crate::plugins::marketplace::MarketplaceInstallRequest,
    ) {
        self.inner
            .marketplace_install_requests
            .borrow_mut()
            .push(request);
    }

    fn read_clipboard_text(&self) -> Result<Option<String>, String> {
        Ok(self.inner.clipboard_text.borrow().clone())
    }

    fn load_plugin_artwork(&self, request: crate::plugins::artwork::PluginArtworkRequest) {
        self.inner
            .plugin_artwork_requests
            .borrow_mut()
            .push(request);
    }

    fn cancel_plugin_artwork(&self, generation: u64) {
        self.inner
            .plugin_artwork_cancels
            .borrow_mut()
            .push(generation);
    }

    fn launch(&self, target: &LaunchTarget, restore_previous: bool) -> Result<(), String> {
        if let Some(message) = self.inner.launch_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner.launches.borrow_mut().push(target.clone());
        self.inner
            .launch_restore_flags
            .borrow_mut()
            .push(restore_previous);
        Ok(())
    }

    fn search_web(&self, query: &str) -> Result<(), String> {
        let url = format!(
            "https://duckduckgo.com/?q={}",
            crate::search::url::encode_component(query)
        );
        self.launch(&LaunchTarget::Url(url), true)
    }

    fn launch_admin(&self, target: &LaunchTarget) -> Result<(), String> {
        if let Some(message) = self.inner.admin_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner.admin_launches.borrow_mut().push(target.clone());
        Ok(())
    }

    fn uninstall_app(&self, request: AppUninstallRequest) -> Result<UninstallOutcome, String> {
        if let Some(message) = self.inner.uninstall_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner.uninstall_requests.borrow_mut().push(request);
        Ok(self.inner.uninstall_outcome.get())
    }

    fn open_path(&self, path: &Path) -> Result<(), String> {
        if let Some(message) = self.inner.launch_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner
            .opened_paths
            .borrow_mut()
            .push(path.display().to_string());
        Ok(())
    }

    fn path_exists(&self, path: &Path) -> bool {
        path.exists()
    }

    fn path_is_dir(&self, path: &Path) -> bool {
        path.is_dir()
    }

    fn shortcut_target_missing(&self, path: &Path) -> bool {
        !self.path_exists(path)
            || self
                .inner
                .dead_shortcuts
                .borrow()
                .iter()
                .any(|dead| crate::path_browse::same_path(dead, path))
    }

    fn focus_window(&self, hwnd: isize) -> Result<(), String> {
        if let Some(message) = self.inner.focus_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner.focused_windows.borrow_mut().push(hwnd);
        Ok(())
    }

    fn copy_files(&self, paths: &[PathBuf]) -> Result<(), String> {
        if let Some(message) = self.inner.file_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner.copied_files.borrow_mut().push(paths.to_vec());
        Ok(())
    }

    fn rename_path(&self, from: &Path, to: &Path) -> Result<(), String> {
        if let Some(message) = self.inner.file_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner
            .renamed_paths
            .borrow_mut()
            .push((from.to_path_buf(), to.to_path_buf()));
        Ok(())
    }

    fn create_folder(&self, path: &Path) -> Result<(), String> {
        if let Some(message) = self.inner.file_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner
            .created_folders
            .borrow_mut()
            .push(path.to_path_buf());
        Ok(())
    }

    fn create_file(&self, path: &Path) -> Result<(), String> {
        if let Some(message) = self.inner.file_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner
            .created_files
            .borrow_mut()
            .push(path.to_path_buf());
        Ok(())
    }

    fn copy_path(&self, from: &Path, to: &Path) -> Result<(), String> {
        if let Some(message) = self.inner.file_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner
            .copied_paths
            .borrow_mut()
            .push((from.to_path_buf(), to.to_path_buf()));
        Ok(())
    }

    fn move_path(&self, from: &Path, to: &Path) -> Result<(), String> {
        if let Some(message) = self.inner.file_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner
            .moved_paths
            .borrow_mut()
            .push((from.to_path_buf(), to.to_path_buf()));
        Ok(())
    }

    fn recycle_path(&self, path: &Path) -> Result<(), String> {
        if let Some(message) = self.inner.file_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner
            .recycled_paths
            .borrow_mut()
            .push(path.to_path_buf());
        Ok(())
    }

    fn copy_text(&self, text: &str) -> Result<(), String> {
        if let Some(message) = self.inner.copy_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner.copied.borrow_mut().push(text.to_owned());
        Ok(())
    }

    fn paste_text(
        &self,
        text: &str,
        cursor_left: usize,
        restore_previous: bool,
    ) -> Result<(), String> {
        if let Some(message) = self.inner.paste_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner
            .pasted
            .borrow_mut()
            .push((text.to_owned(), cursor_left));
        self.inner
            .paste_restore_flags
            .borrow_mut()
            .push(restore_previous);
        Ok(())
    }

    fn reveal_path(&self, path: &Path) -> Result<(), String> {
        if let Some(message) = self.inner.folder_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner
            .revealed_paths
            .borrow_mut()
            .push(path.display().to_string());
        Ok(())
    }

    fn open_terminal(&self, dir: &Path) -> Result<(), String> {
        if let Some(message) = self.inner.folder_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner
            .opened_terminals
            .borrow_mut()
            .push(dir.display().to_string());
        Ok(())
    }

    fn kill_process(&self, pid: u32) -> Result<(), String> {
        if let Some(message) = self.inner.kill_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner.killed_pids.borrow_mut().push(pid);
        Ok(())
    }

    fn copy_image(&self, path: &Path) -> Result<(), String> {
        if let Some(message) = self.inner.copy_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner
            .copied_images
            .borrow_mut()
            .push(path.display().to_string());
        Ok(())
    }

    fn save_clipboard_image(&self, source: &Path, dest: &Path) -> Result<(), String> {
        if let Some(message) = self.inner.file_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner
            .saved_clipboard_images
            .borrow_mut()
            .push((source.to_path_buf(), dest.to_path_buf()));
        Ok(())
    }

    fn read_text_file(&self, path: &Path, max_bytes: usize) -> Result<String, String> {
        if let Some(message) = self.inner.file_error.borrow().as_ref() {
            return Err(message.clone());
        }
        crate::platform::read_text_file_bounded(path, max_bytes)
    }

    fn compress_paths(&self, paths: &[PathBuf], dest: &Path) -> Result<(), String> {
        if let Some(message) = self.inner.file_error.borrow().as_ref() {
            return Err(message.clone());
        }
        crate::zip_writer::compress_paths(paths, dest)?;
        self.inner
            .compressed_zips
            .borrow_mut()
            .push((paths.to_vec(), dest.to_path_buf()));
        Ok(())
    }

    fn show_hud(&self, title: &str, body: &str) {
        self.inner
            .huds
            .borrow_mut()
            .push((title.to_owned(), body.to_owned()));
        self.inner
            .hud_durations
            .borrow_mut()
            .push(crate::hud::DEFAULT_TOAST_DURATION);
    }

    fn show_hud_for(&self, title: &str, body: &str, duration: std::time::Duration) {
        self.inner
            .huds
            .borrow_mut()
            .push((title.to_owned(), body.to_owned()));
        self.inner.hud_durations.borrow_mut().push(duration);
    }

    fn notify(&self, title: &str, body: &str) {
        self.inner
            .notifications
            .borrow_mut()
            .push((title.to_owned(), body.to_owned()));
        self.show_hud(title, body);
    }

    fn open_in_editor(&self, path: &Path) -> Result<(), String> {
        if let Some(message) = self.inner.editor_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner
            .opened_editors
            .borrow_mut()
            .push(path.display().to_string());
        Ok(())
    }

    fn open_folder(&self, path: &Path) -> Result<(), String> {
        if let Some(message) = self.inner.folder_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner
            .opened_folders
            .borrow_mut()
            .push(path.display().to_string());
        Ok(())
    }

    fn clipboard_command(&self, command: ClipboardCommand) {
        self.inner.clipboard_commands.borrow_mut().push(command);
    }

    fn sync_tray(&self, paused: bool) {
        self.inner.tray_syncs.borrow_mut().push(paused);
    }

    fn list_windows(&self) -> Vec<WindowEntry> {
        self.inner.windows.borrow().clone()
    }

    fn refresh_apps(&self) {
        self.inner
            .refresh_apps_calls
            .set(self.inner.refresh_apps_calls.get() + 1);
    }

    fn refresh_icons(&self, requests: Vec<crate::platform::IconRequest>) {
        self.inner.icon_requests.borrow_mut().extend(requests);
    }

    fn load_clipboard_image(&self, request: ClipImageRequest) {
        self.inner.clip_image_requests.borrow_mut().push(request);
    }

    fn cancel_clipboard_images(&self, generation: u64) {
        self.inner.clip_image_cancels.borrow_mut().push(generation);
    }

    fn schedule_memory_trim(&self) {
        self.inner
            .memory_trim_requests
            .set(self.inner.memory_trim_requests.get() + 1);
    }

    fn refresh_files(&self, request: FileScanRequest) {
        self.inner
            .file_scan_roots
            .borrow_mut()
            .extend(request.roots.iter().cloned());
        self.inner.file_scan_requests.borrow_mut().push(request);
    }

    fn scan_privileged_routes(&self, request: PrivilegedScanRequest) -> Result<(), String> {
        if let Some(message) = self.inner.privileged_scan_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner
            .privileged_scan_requests
            .borrow_mut()
            .push(request);
        Ok(())
    }

    fn apply_file_watch(&self, _request: crate::platform::FileWatchRequest) -> bool {
        // Headless tests apply watcher/mutation batches synchronously in AppState.
        false
    }

    fn flush_file_index_cache(&self) {
        self.inner
            .file_index_flushes
            .set(self.inner.file_index_flushes.get() + 1);
    }

    fn flush_file_index_cache_blocking(&self, _timeout: std::time::Duration) {
        self.inner
            .blocking_file_index_flushes
            .set(self.inner.blocking_file_index_flushes.get() + 1);
    }

    fn run_ocr(&self, request: OcrRequest) {
        self.inner.ocr_requests.borrow_mut().push(request);
    }

    fn run_screen_ocr(&self, generation: u64) -> Result<(), String> {
        if let Some(message) = self.inner.screen_ocr_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner.screen_ocr_requests.borrow_mut().push(generation);
        Ok(())
    }

    fn pick_screen_color(&self, generation: u64) -> Result<(), String> {
        if let Some(message) = self.inner.color_pick_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner.color_pick_requests.borrow_mut().push(generation);
        Ok(())
    }

    fn missing_screen_ocr_tools(&self) -> Vec<String> {
        self.inner.missing_screen_ocr_tools.borrow().clone()
    }

    fn missing_color_picker_tools(&self) -> Vec<String> {
        self.inner.missing_color_picker_tools.borrow().clone()
    }

    fn dependency_install_command(&self, _tools: &[&str]) -> Option<String> {
        self.inner.dependency_install_command.borrow().clone()
    }

    fn missing_tools_for_error(&self, _error: &str) -> Vec<String> {
        self.inner.missing_tools_for_error.borrow().clone()
    }

    fn load_file_preview(&self, request: FilePreviewRequest) {
        self.inner.file_preview_requests.borrow_mut().push(request);
    }

    fn run_script(&self, request: ScriptRunRequest) -> Result<(), String> {
        if let Some(message) = self.inner.script_run_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner.script_runs.borrow_mut().push(request);
        Ok(())
    }

    fn cancel_script(&self, run_id: u64) {
        self.inner.cancelled_scripts.borrow_mut().push(run_id);
    }

    fn run_system_action(&self, action: SystemAction) -> Result<String, String> {
        self.inner.system_actions.borrow_mut().push(action);
        if action == SystemAction::CopyLocalIp {
            Ok("192.168.1.42".to_owned())
        } else if action == SystemAction::ToggleKeepAwake {
            let next = !self.inner.keep_awake.get();
            self.inner.keep_awake.set(next);
            Ok(if next {
                "Keep Awake on".to_owned()
            } else {
                "Keep Awake off".to_owned()
            })
        } else {
            Ok(format!("Ran {}", action.title()))
        }
    }

    fn read_system_status(&self) -> crate::system_status::SystemStatusInfo {
        self.inner
            .system_status
            .borrow()
            .clone()
            .unwrap_or_else(crate::system_status::sample)
    }

    fn read_brightness(&self) -> Result<crate::brightness::BrightnessInfo, String> {
        self.inner
            .brightness_reads
            .set(self.inner.brightness_reads.get() + 1);
        if let Some(message) = self.inner.brightness_error.borrow().as_ref() {
            return Err(message.clone());
        }
        Ok(self.brightness_info())
    }

    fn set_brightness(&self, percent: u8) -> Result<crate::brightness::BrightnessInfo, String> {
        if let Some(message) = self.inner.brightness_error.borrow().as_ref() {
            return Err(message.clone());
        }
        let percent = percent.min(100);
        self.inner.brightness_sets.borrow_mut().push(percent);
        let mut info = self.brightness_info();
        info.percent = percent;
        *self.inner.brightness.borrow_mut() = Some(info);
        Ok(info)
    }

    fn read_audio(&self) -> Result<AudioInfo, String> {
        self.inner.audio_reads.set(self.inner.audio_reads.get() + 1);
        if let Some(message) = self.inner.audio_error.borrow().as_ref() {
            return Err(message.clone());
        }
        Ok(self.audio_info())
    }

    fn set_default_audio_device(&self, flow: AudioFlow, id: &str) -> Result<AudioInfo, String> {
        if let Some(message) = self.inner.audio_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner
            .audio_default_calls
            .borrow_mut()
            .push((flow, id.to_owned()));
        let mut state = self.fake_audio();
        let devices = match flow {
            AudioFlow::Output => &mut state.outputs,
            AudioFlow::Input => &mut state.inputs,
        };
        let mut found = false;
        for device in devices.iter_mut() {
            let matched = device.id == id;
            found |= matched;
            device.is_default = matched;
        }
        if !found {
            return Err(format!(
                "That {} device is no longer available",
                flow.label()
            ));
        }
        let info = state.info();
        *self.inner.audio.borrow_mut() = Some(state);
        Ok(info)
    }

    fn set_audio_volume(&self, percent: u8) -> Result<AudioInfo, String> {
        if let Some(message) = self.inner.audio_error.borrow().as_ref() {
            return Err(message.clone());
        }
        let percent = percent.min(100);
        self.inner.audio_volume_sets.borrow_mut().push(percent);
        let mut state = self.fake_audio();
        state.volume = percent;
        let info = state.info();
        *self.inner.audio.borrow_mut() = Some(state);
        Ok(info)
    }

    fn set_audio_mute(&self, muted: bool) -> Result<AudioInfo, String> {
        if let Some(message) = self.inner.audio_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner.audio_mute_sets.borrow_mut().push(muted);
        let mut state = self.fake_audio();
        state.muted = muted;
        let info = state.info();
        *self.inner.audio.borrow_mut() = Some(state);
        Ok(info)
    }

    fn read_media(&self) -> MediaState {
        let mut media = self.inner.media.borrow_mut();
        media.reads = media.reads.wrapping_add(1);
        if let Some(message) = media.error.clone() {
            return MediaState::Unavailable(message);
        }
        match media.current.as_ref() {
            Some(info) => MediaState::Ready(info.clone()),
            None => MediaState::NoSession,
        }
    }

    fn media_command(&self, action: MediaAction) -> Result<MediaCommandAck, String> {
        let mut media = self.inner.media.borrow_mut();
        if let Some(message) = media.error.clone() {
            return Err(message);
        }
        if media.current.is_none() {
            return Err("No active media session".to_owned());
        }
        media.commands.push(action);
        if let Some(current) = media.current.as_mut() {
            match action {
                MediaAction::Play => current.playback = MediaPlayback::Playing,
                MediaAction::Pause => current.playback = MediaPlayback::Paused,
                MediaAction::TogglePlayPause => {
                    current.playback = match current.playback {
                        MediaPlayback::Playing => MediaPlayback::Paused,
                        _ => MediaPlayback::Playing,
                    };
                }
                MediaAction::Next | MediaAction::Previous | MediaAction::Refresh => {}
            }
        }
        let state = match media.current.as_ref() {
            Some(info) => MediaState::Ready(info.clone()),
            None => MediaState::NoSession,
        };
        Ok(MediaCommandAck::State(state))
    }

    fn set_hotkey(&self, target: HotkeyTarget, chord: &str) -> Result<(), HotkeyError> {
        if !chord.is_empty() {
            chord
                .parse::<rune::Shortcut>()
                .map_err(|err| HotkeyError::from_shortcut_error(&err, chord))?
                .require_modifier()
                .map_err(|err| HotkeyError::from_shortcut_error(&err, chord))?;
            if self.inner.shortcut_service_down.get() {
                return Err(HotkeyError::new(chord, HotkeyErrorKind::NotRunning));
            }
            let key = chord.trim().to_ascii_lowercase();
            if let Some(kind) = self.inner.hotkey_errors.borrow().get(&key) {
                return Err(HotkeyError::new(chord, kind.clone()));
            }
        } else if target == HotkeyTarget::Main {
            return Err(HotkeyError::new(
                chord,
                HotkeyErrorKind::InvalidShortcut("Main hotkey cannot be empty".to_owned()),
            ));
        }
        self.inner
            .hotkeys
            .borrow_mut()
            .push((target, chord.to_owned()));
        Ok(())
    }

    fn startup_enabled(&self) -> Result<bool, String> {
        if let Some(message) = self.inner.startup_query_error.borrow().as_ref() {
            return Err(message.clone());
        }
        Ok(self.inner.startup.get())
    }

    fn set_startup_enabled(&self, enabled: bool) -> Result<(), String> {
        if let Some((message, applied)) = self.inner.startup_failure.borrow_mut().take() {
            if let Some(applied) = applied {
                self.inner.startup.set(applied);
            }
            return Err(message);
        }
        self.inner.startup.set(enabled);
        Ok(())
    }

    fn shell_ready(&self) -> bool {
        !self.inner.shell_not_ready.get()
    }

    fn refresh_currency(&self, _cache_path: PathBuf, _now_unix: u64, _force: bool) {}

    fn check_for_updates(&self, _manual: bool) {}
}
