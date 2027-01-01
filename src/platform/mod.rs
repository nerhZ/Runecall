//! Host boundary between UI state and the operating system.
//!
//! Everything side-effecting goes through [`UiHost`], so headless tests and Rune fixture scenes
//! can drive the exact same state transitions without touching the desktop.

pub mod fake;
#[cfg(target_os = "linux")]
pub mod hotkey_tracker;
pub mod png_util;
pub mod real;

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(windows)]
pub mod windows;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rune::Tx;

use crate::model::{FileEntry, HotkeyTarget, LaunchTarget, SystemAction, WindowEntry};

/// Maximum bytes copied by **Copy File Contents**.
pub const MAX_COPY_FILE_BYTES: usize = 256 * 1024;

/// Read a UTF-8 text file up to `max_bytes`, rejecting binary and non-UTF-8 content.
pub fn read_text_file_bounded(path: &Path, max_bytes: usize) -> Result<String, String> {
    use std::io::Read;
    let file = std::fs::File::open(path)
        .map_err(|err| format!("Could not open {}: {err}", path.display()))?;
    let mut bytes = Vec::new();
    file.take(max_bytes as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| format!("Could not read {}: {err}", path.display()))?;
    if bytes.len() > max_bytes {
        return Err(format!(
            "File is too large to copy (limit {} KB)",
            max_bytes / 1024
        ));
    }
    if bytes.contains(&0) {
        return Err("Binary files cannot be copied as text".to_owned());
    }
    let mut text =
        String::from_utf8(bytes).map_err(|_| "File is not valid UTF-8 text".to_owned())?;
    if text.starts_with('\u{feff}') {
        text.remove(0);
    }
    Ok(text)
}

/// Decrypt a stored clipboard image and write it to a new PNG file without overwriting.
pub fn save_clipboard_image_file(source: &Path, dest: &Path) -> Result<(), String> {
    use std::io::Write;
    let bytes =
        crate::secure_store::read_bytes_with_format(source, crate::secure_store::LegacyFormat::Png)
            .map_err(|err| format!("Could not read clipboard image: {err}"))?
            .ok_or_else(|| "Clipboard image file is unavailable".to_owned())?;
    if !bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Err("Clipboard image is not a valid PNG".to_owned());
    }
    if dest.exists() {
        return Err(format!("{} already exists", dest.display()));
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dest)
        .map_err(|err| format!("Could not create {}: {err}", dest.display()))?;
    if let Err(err) = file.write_all(&bytes).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = std::fs::remove_file(dest);
        return Err(format!("Could not write {}: {err}", dest.display()));
    }
    Ok(())
}

/// Read an existing capture and verify that it decodes to the expected pixels.
/// This is deliberately a full read, not the migration header fast path.
pub fn validate_png_capture_file(
    path: &Path,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<(), String> {
    let bytes =
        crate::secure_store::read_bytes_with_format(path, crate::secure_store::LegacyFormat::Png)?
            .ok_or_else(|| format!("Clipboard image file is unavailable: {}", path.display()))?;
    if !png_util::png_matches_rgba(&bytes, width, height, rgba)? {
        return Err("Clipboard image does not match the capture".to_owned());
    }
    Ok(())
}

/// Encrypt local data for the current Windows user with DPAPI.
#[cfg(windows)]
pub fn dpapi_protect(data: &[u8]) -> Result<Vec<u8>, String> {
    windows::dpapi::protect(data)
}

/// Decrypt local data previously protected for the current Windows user with DPAPI.
#[cfg(windows)]
pub fn dpapi_unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    windows::dpapi::unprotect(data)
}

/// Encrypt local data for the current Linux user (Secret Service key or 0600 keyfile).
#[cfg(target_os = "linux")]
pub fn dpapi_protect(data: &[u8]) -> Result<Vec<u8>, String> {
    linux::secret::protect(data)
}

/// Decrypt local data previously protected for the current Linux user.
#[cfg(target_os = "linux")]
pub fn dpapi_unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    linux::secret::unprotect(data)
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn dpapi_protect(data: &[u8]) -> Result<Vec<u8>, String> {
    Ok(data.to_vec())
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn dpapi_unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    Ok(data.to_vec())
}

/// Whether a payload has the platform's complete ciphertext-envelope shape.
/// This is deliberately separate from authentication so damaged tags remain
/// recognizable as ciphertext rather than falling back to legacy plaintext.
#[cfg(windows)]
pub fn dpapi_has_ciphertext_structure(data: &[u8]) -> bool {
    windows::dpapi::has_ciphertext_structure(data)
}

#[cfg(target_os = "linux")]
pub fn dpapi_has_ciphertext_structure(data: &[u8]) -> bool {
    linux::secret::has_ciphertext_structure(data)
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn dpapi_has_ciphertext_structure(_data: &[u8]) -> bool {
    false
}

/// Fill `buf` with cryptographically secure random bytes from the OS.
#[cfg(windows)]
pub fn secure_random(buf: &mut [u8]) -> Result<(), String> {
    windows::random::fill(buf)
}

/// Non-Windows fallback used by Linux and cross-platform builds.
/// Reads from the OS entropy device instead of a wall-clock-derived hash.
#[cfg(not(windows))]
pub fn secure_random(buf: &mut [u8]) -> Result<(), String> {
    use std::io::Read;
    let mut source = std::fs::File::open("/dev/urandom")
        .map_err(|err| format!("secure random source is unavailable: {err}"))?;
    source
        .read_exact(buf)
        .map_err(|err| format!("could not read secure random bytes: {err}"))
}

/// Build a missing-dependencies modal prompt from host-provided tools and install command.
pub fn dependency_prompt(
    feature: &str,
    tools: &[String],
    command: Option<String>,
) -> crate::model::DependencyPrompt {
    crate::model::DependencyPrompt {
        feature: feature.to_owned(),
        tools: tools.to_vec(),
        command,
        copied: false,
        copy_error: None,
    }
}

/// Load a bounded thumbnail (decoded RGBA pixels) for a previewed image file.
#[cfg(windows)]
pub fn load_image_thumbnail(path: &Path, width: u32, height: u32) -> Option<(u32, u32, Vec<u8>)> {
    windows::icons::extract_thumbnail(path, width, height).ok()
}

#[cfg(target_os = "linux")]
pub fn load_image_thumbnail(path: &Path, width: u32, height: u32) -> Option<(u32, u32, Vec<u8>)> {
    linux::icons::extract_thumbnail(path, width, height).ok()
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn load_image_thumbnail(
    _path: &Path,
    _width: u32,
    _height: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    None
}

/// Pure classification of OneDrive cloud reparse tags (`IO_REPARSE_TAG_CLOUD` through `_F`).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn is_cloud_reparse_tag(tag: u32) -> bool {
    (tag & 0xFFFF_0FFF) == 0x9000_001A
}

/// True when `path` is a OneDrive Files-On-Demand cloud reparse point rather than a symlink,
/// junction, or device reparse. Indexing and browsing may list these without hydrating them.
#[cfg(windows)]
pub fn is_cloud_reparse_point(path: &Path) -> bool {
    windows::reparse::reparse_tag(path).is_some_and(is_cloud_reparse_tag)
}

#[cfg(not(windows))]
#[allow(dead_code)]
pub fn is_cloud_reparse_point(_path: &Path) -> bool {
    false
}

/// Background file-index scan request. `generation` lets the app discard stale results.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileScanRequest {
    pub generation: u64,
    pub roots: Vec<PathBuf>,
    pub options: crate::file_index::FileScanOptions,
    /// Encrypted cache target saved by the background worker (never on the UI thread).
    pub cache_path: Option<PathBuf>,
    /// Current elevated-only file list so the worker merges it off the UI thread.
    pub privileged_files: Arc<Vec<FileEntry>>,
    /// Decode the encrypted disk cache on the worker before scanning.
    pub load_cache: bool,
}

/// Elevated scan request for folders that the normal file-index scan could not read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivilegedScanRequest {
    pub generation: u64,
    /// Effective file-search roots used for cache validation and filtering.
    pub roots: Vec<PathBuf>,
    /// Protected folders skipped by the normal scan.
    pub routes: Vec<PathBuf>,
    /// Optional cache target for the privileged results (never on the UI thread).
    pub cache_path: Option<PathBuf>,
    /// Snapshot of the current full index so merge/sort runs on the worker thread.
    pub existing_files: Arc<Vec<FileEntry>>,
    /// Snapshot of current elevated-only files so stale entries can be replaced off-thread.
    pub existing_privileged: Arc<Vec<FileEntry>>,
}

/// Run the current executable as an elevated helper (`runas` on Windows, `pkexec` on Linux).
pub fn run_privileged_scan_helper(
    program: &Path,
    args: &[std::ffi::OsString],
    cancel: &std::sync::atomic::AtomicBool,
    cancel_path: &Path,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        windows::shell::run_elevated_helper(program, args, cancel, cancel_path)
    }
    #[cfg(target_os = "linux")]
    {
        linux::shell::run_elevated_helper(program, args, cancel, cancel_path)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = (program, args, cancel, cancel_path);
        Err("Privileged file scanning is not supported on this platform".to_owned())
    }
}

/// Background incremental file-index update request for watcher/mutation batches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileWatchRequest {
    pub generation: u64,
    pub roots: Vec<PathBuf>,
    pub options: crate::file_index::FileScanOptions,
    pub changed: Vec<PathBuf>,
    pub cache_path: PathBuf,
}

/// Background OCR request for one stored clipboard image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OcrRequest {
    pub id: String,
    pub path: PathBuf,
}

/// A captured screen region for Text from Screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegionCapture {
    /// Decoded RGBA pixels from a native selection overlay.
    Rgba {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    /// Original PNG bytes from the XDG Desktop Portal.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Png(Vec<u8>),
}

/// Generation-based cancellation signal shared with background capture workers.
#[derive(Clone, Debug, Default)]
pub struct CaptureCancel {
    epoch: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

impl CaptureCancel {
    /// Invalidate the current capture generation.
    pub fn cancel(&self) {
        self.epoch.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    /// Read the current capture generation.
    pub fn epoch(&self) -> u64 {
        self.epoch.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// Background file-preview request. `generation` lets the app discard stale previews.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilePreviewRequest {
    pub generation: u64,
    pub path: PathBuf,
}

/// Request to uninstall a selected Start Menu application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppUninstallRequest {
    pub name: String,
    /// Shortcut or executable path for classic Win32/MSI applications.
    pub shortcut_path: Option<PathBuf>,
    /// Application User Model ID (`PackageFamilyName!AppId`) for packaged apps.
    pub packaged_id: Option<String>,
}

/// How an uninstall request was started.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UninstallOutcome {
    /// An interactive classic uninstaller was launched.
    #[default]
    Launched,
    /// Packaged app removal started on a background worker; completion arrives via
    /// `AppState::finish_uninstall_app`.
    Started,
}

/// One captured script invocation handled by the native host worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptRunRequest {
    pub run_id: u64,
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
}

/// Completion payload for a captured script run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScriptRunResult {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
    pub cancelled: bool,
    pub error: Option<String>,
}

/// One icon to resolve on the native icon worker. `shell_parse` asks the host to parse the
/// source as a shell parsing name (for `shell:AppsFolder\<AUMID>`) instead of a file path.
/// An empty `source` asks the host to resolve the key against the current window list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconRequest {
    pub key: String,
    pub source: String,
    pub shell_parse: bool,
}

/// Maximum side length for clipboard list thumbnails.
pub const CLIP_THUMB_MAX_SIDE: u32 = 64;
/// Maximum side length for the selected clipboard image preview.
pub const CLIP_PREVIEW_MAX_SIDE: u32 = 768;

/// Which bounded clipboard image asset to decode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipImageKind {
    Thumbnail,
    Preview,
}

impl ClipImageKind {
    pub const fn max_side(self) -> u32 {
        match self {
            Self::Thumbnail => CLIP_THUMB_MAX_SIDE,
            Self::Preview => CLIP_PREVIEW_MAX_SIDE,
        }
    }
}

/// One bounded clipboard image decode request. `generation` invalidates stale work after hide;
/// `sequence` lets the worker skip superseded preview decodes while thumbnails keep loading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipImageRequest {
    pub generation: u64,
    pub sequence: u64,
    pub clip_id: String,
    pub path: PathBuf,
    pub kind: ClipImageKind,
}

/// Work area and DPI scale of the monitor hosting the Runecall launcher. Used to place the
/// standalone Settings window on the same display as the launcher.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LauncherMonitor {
    /// Usable work area coordinates: `(origin, size)`.
    pub work_area: ((i32, i32), (u32, u32)),
    /// Pixels per logical point for the monitor when coordinates are physical.
    pub scale: f64,
    /// True when `work_area` is already in logical window units (Linux/X11 fallback).
    pub logical_coordinates: bool,
}

/// Local filesystem roots for "index the entire system": fixed drives on Windows and `/` on Linux.
pub fn system_index_roots() -> Vec<std::path::PathBuf> {
    #[cfg(windows)]
    {
        windows::windows::system_index_roots()
    }
    #[cfg(target_os = "linux")]
    {
        vec![std::path::PathBuf::from("/")]
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        Vec::new()
    }
}

/// The monitor currently under the pointer, matching `DisplayTarget::UnderPointer` placement used
/// by the launcher. Returns `None` when the platform cannot report monitor geometry.
pub fn active_monitor() -> Option<LauncherMonitor> {
    #[cfg(windows)]
    {
        windows::windows::active_monitor()
    }
    #[cfg(target_os = "linux")]
    {
        Some(linux::windows::active_monitor())
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        None
    }
}

/// Commands sent to the clipboard worker owned by the real host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardCommand {
    /// The UI changed the shared history (delete, clear, pause): write it to disk.
    Persist,
    /// Monitoring resumed: reset the clipboard sequence baseline before persisting.
    Resume,
    /// Wake the poll loop (for example when the overlay becomes visible) without changing state.
    Wake,
}

/// Owned child process handle for a spawned plugin executable.
pub struct PluginProcessHandle {
    pub child: std::process::Child,
    #[cfg(windows)]
    job: windows::shell::ScriptJob,
    #[cfg(target_os = "linux")]
    job: linux::shell::ScriptJob,
    #[cfg(not(any(windows, target_os = "linux")))]
    _private: (),
}

impl PluginProcessHandle {
    pub fn terminate(&self) {
        #[cfg(windows)]
        {
            self.job.terminate();
        }
        #[cfg(target_os = "linux")]
        {
            self.job.terminate();
        }
    }
}

impl Drop for PluginProcessHandle {
    fn drop(&mut self) {
        self.terminate();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Spawn a plugin executable with piped stdin/stdout/stderr and automatic cleanup.
pub fn spawn_plugin_process(program: &Path, cwd: &Path) -> Result<PluginProcessHandle, String> {
    #[cfg(windows)]
    {
        let captured = windows::shell::spawn_plugin_process(program, cwd)?;
        Ok(PluginProcessHandle {
            child: captured.child,
            job: captured.job,
        })
    }
    #[cfg(target_os = "linux")]
    {
        let captured = linux::shell::spawn_plugin_process(program, cwd)?;
        Ok(PluginProcessHandle {
            child: captured.child,
            job: captured.job,
        })
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = (program, cwd);
        Err("Plugins are not supported on this platform".to_owned())
    }
}

/// Read a string or DWORD registry value. Non-Windows platforms return `Ok(None)`.
pub fn read_registry_value(key: &str, value_name: &str) -> Result<Option<String>, String> {
    #[cfg(windows)]
    {
        windows::registry::read_value(key, value_name)
    }
    #[cfg(not(windows))]
    {
        let _ = (key, value_name);
        Ok(None)
    }
}

/// Read current clipboard text, returning `Ok(None)` when no text format is available.
pub fn read_clipboard_text() -> Result<Option<String>, String> {
    #[cfg(windows)]
    {
        windows::clipboard::read_text()
    }
    #[cfg(target_os = "linux")]
    {
        linux::clipboard::read_text()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        Ok(None)
    }
}

/// Open a plugin-provided URI with the native shell handler.
pub fn open_plugin_uri(uri: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        windows::shell::open_url(uri)
    }
    #[cfg(target_os = "linux")]
    {
        linux::shell::open_url(uri)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = uri;
        Err("Opening URIs is not supported on this platform".to_owned())
    }
}

/// Kind of a global-hotkey registration failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HotkeyErrorKind {
    /// The chord is already registered by another application; choosing a different chord can
    /// succeed.
    Conflict,
    /// The chord text did not parse or is missing a required modifier (display-ready detail
    /// that already names the chord).
    InvalidShortcut(String),
    /// Registration needs the running event loop; startup retries briefly before giving up.
    NotRunning,
    /// The desktop's shortcut portal declined the binding.
    PermissionDenied,
    /// Global shortcuts are unsupported in this desktop session.
    Unsupported,
    /// Any other backend failure (display-ready detail without chord context; the message
    /// adds it).
    Backend(String),
}

/// Typed failure from a global-hotkey registration attempt.
///
/// Carries the attempted chord so every variant names it in user-facing messages instead of
/// flattened debug output (a Windows `RegisterHotKey` conflict used to surface as the bare
/// string `Conflict`). Propagated across the [`UiHost`] boundary so startup and live rebind
/// paths can present distinct, actionable, variant-appropriate guidance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotkeyError {
    /// Raw chord that was attempted (trimmed); empty for chord-less validation failures.
    pub chord: String,
    pub kind: HotkeyErrorKind,
}

impl HotkeyError {
    pub fn new(chord: &str, kind: HotkeyErrorKind) -> Self {
        Self {
            chord: chord.to_owned(),
            kind,
        }
    }

    /// Map a Rune shortcut registration failure into the typed boundary error.
    pub fn from_shortcut_error(err: &rune::ShortcutError, chord: &str) -> Self {
        let kind = match err {
            rune::ShortcutError::Conflict => HotkeyErrorKind::Conflict,
            rune::ShortcutError::NotRunning => HotkeyErrorKind::NotRunning,
            rune::ShortcutError::PermissionDenied => HotkeyErrorKind::PermissionDenied,
            rune::ShortcutError::Unsupported => HotkeyErrorKind::Unsupported,
            rune::ShortcutError::InvalidAccelerator(_) => {
                HotkeyErrorKind::InvalidShortcut(invalid_shortcut_detail(err, chord))
            }
            rune::ShortcutError::UnknownId => {
                HotkeyErrorKind::Backend("unknown shortcut registration".to_owned())
            }
            rune::ShortcutError::Backend(detail) => HotkeyErrorKind::Backend(detail.clone()),
        };
        Self::new(chord, kind)
    }

    fn label(&self) -> String {
        crate::config::hotkey_label(&self.chord)
    }

    /// User-facing one-line description of the failure. Every kind carries the attempted
    /// chord's context: Conflict embeds the label, the prefix kinds add "Could not register
    /// <label>:", and InvalidShortcut details come from rune's error display, which names
    /// the canonical chord; aliased attempted spellings are prefixed alongside it (see the
    /// construction tests).
    pub fn message(&self) -> String {
        match &self.kind {
            HotkeyErrorKind::Conflict => {
                format!("{} is already registered by another app", self.label())
            }
            HotkeyErrorKind::InvalidShortcut(detail) => detail.clone(),
            HotkeyErrorKind::NotRunning => format!(
                "Could not register {}: the shortcut service is not running yet",
                self.label()
            ),
            HotkeyErrorKind::PermissionDenied => format!(
                "Could not register {}: shortcut permission was declined",
                self.label()
            ),
            HotkeyErrorKind::Unsupported => format!(
                "Could not register {}: global shortcuts are unsupported in this desktop session",
                self.label()
            ),
            HotkeyErrorKind::Backend(detail) => {
                format!("Could not register {}: {detail}", self.label())
            }
        }
    }

    /// Guidance appended to startup warnings. Rebinding only helps for chord-level failures;
    /// service, permission, and session failures need different next steps.
    pub fn startup_hint(&self) -> &'static str {
        match self.kind {
            HotkeyErrorKind::NotRunning => {
                "The shortcut service is unavailable; Runecall retries automatically on the next launch."
            }
            HotkeyErrorKind::PermissionDenied => {
                "Allow the global-shortcut permission prompt in your desktop settings."
            }
            HotkeyErrorKind::Unsupported => "Use the tray icon to open Runecall instead.",
            _ => "Open Settings to choose another hotkey.",
        }
    }

    /// Guidance appended to live-rebind failures while the recorder stays open.
    pub fn rebind_hint(&self) -> &'static str {
        match self.kind {
            HotkeyErrorKind::NotRunning => "the shortcut service is unavailable; try again shortly",
            HotkeyErrorKind::PermissionDenied => {
                "allow the shortcut permission prompt, then record the chord again"
            }
            HotkeyErrorKind::Unsupported => "global shortcuts are unavailable in this session",
            _ => "try another combination",
        }
    }

    /// Warning text delivered by the async Wayland portal worker, keeping the pre-existing
    /// desktop-settings fallback hint. Pure so every variant is testable without a portal.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn portal_warning(&self, subcmd: &str) -> String {
        format!("{self} - bind `runecall {subcmd}` in your desktop settings")
    }
}

impl std::fmt::Display for HotkeyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

/// Detail for an InvalidAccelerator failure. Rune's display names the canonical chord, so
/// when the attempted spelling matches it (case-insensitively) the display alone names the
/// chord exactly once; when the attempted spelling is an alias (for example `shift+esc`
/// versus canonical `shift+escape`), the attempted spelling is prefixed in the pre-typed-
/// error format so it is preserved alongside the canonical display. Parse failures name the
/// raw input, which is the attempted chord, so they need no prefix.
fn invalid_shortcut_detail(err: &rune::ShortcutError, chord: &str) -> String {
    let display = err.to_string();
    let aliased = chord
        .parse::<rune::Shortcut>()
        .ok()
        .is_some_and(|shortcut| !shortcut.to_string().eq_ignore_ascii_case(chord));
    if aliased {
        format!("Invalid shortcut `{chord}`: {display}")
    } else {
        let mut detail = display;
        if let Some(first) = detail.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        detail
    }
}

pub trait UiHost {
    /// Show (capture foreground, place, activate, focus query) or hide the retained Rune window.
    fn set_visible(&self, visible: bool, tx: &mut Tx);
    /// Monitor hosting the launcher, used to keep Settings on the same display. `None` keeps the
    /// existing saved/centered placement.
    fn launcher_monitor(&self) -> Option<LauncherMonitor> {
        None
    }
    /// Schedule idle heap/working-set cleanup after the window has been hidden or closed.
    fn schedule_memory_trim(&self) {}
    /// Keep host-owned overlay surfaces such as the HUD aligned with reduced-motion settings.
    fn set_reduced_motion(&self, _reduced: bool) {}
    /// Enable or pause the background status-bar ticker while a plugin view animates or advances progress.
    fn set_plugin_status_ticker(&self, _active: bool) {}
    /// Schedule clearing a plugin toast banner after `delay` if `seq` is still current.
    fn schedule_plugin_toast_clear(&self, _seq: u64, _delay: std::time::Duration) {}
    /// Schedule the spring entrance once the first shown frame has committed.
    ///
    /// Returns `true` when the host will set `entered` asynchronously; `false` lets the state
    /// snap straight to entered (used by the headless in-memory host).
    fn queue_entrance(&self) -> bool;
    fn quit(&self);
    /// Launch a target. `restore_previous` is true for actions started from the visible overlay;
    /// false for hidden custom-hotkey triggers, which should keep the current foreground app.
    fn launch(&self, target: &LaunchTarget, restore_previous: bool) -> Result<(), String>;
    /// Search the web using the default browser's own search engine when possible.
    fn search_web(&self, query: &str) -> Result<(), String>;
    /// Launch elevated through the shell (`runas`).
    fn launch_admin(&self, target: &LaunchTarget) -> Result<(), String>;
    /// Start uninstalling an application (classic uninstaller or packaged app removal).
    fn uninstall_app(&self, request: AppUninstallRequest) -> Result<UninstallOutcome, String>;
    /// Open a file or document through the Windows shell association.
    fn open_path(&self, path: &Path) -> Result<(), String>;
    /// Read-only filesystem probes routed through the host so headless tests stay deterministic.
    fn path_exists(&self, path: &Path) -> bool;
    fn path_is_dir(&self, path: &Path) -> bool;
    /// True when a classic shortcut is missing or its resolved target is definitely gone.
    fn shortcut_target_missing(&self, path: &Path) -> bool;
    fn focus_window(&self, hwnd: isize) -> Result<(), String>;
    /// Put one or more real files/folders on the clipboard as `CF_HDROP`.
    fn copy_files(&self, paths: &[PathBuf]) -> Result<(), String>;
    /// Rename a file or folder on disk.
    fn rename_path(&self, from: &Path, to: &Path) -> Result<(), String>;
    /// Create a new directory at `path` (fails if it already exists).
    fn create_folder(&self, path: &Path) -> Result<(), String>;
    /// Create a new empty file at `path` (fails if it already exists).
    fn create_file(&self, path: &Path) -> Result<(), String>;
    /// Copy a file or folder to a new path without overwriting existing items.
    fn copy_path(&self, from: &Path, to: &Path) -> Result<(), String>;
    /// Move a file or folder to a new path without overwriting existing items.
    fn move_path(&self, from: &Path, to: &Path) -> Result<(), String>;
    /// Move a file or folder to the Windows Recycle Bin.
    fn recycle_path(&self, path: &Path) -> Result<(), String>;
    fn copy_text(&self, text: &str) -> Result<(), String>;
    /// Write text to the clipboard while marking it excluded from clipboard history/cloud sync.
    fn copy_text_concealed(&self, text: &str) -> Result<(), String> {
        self.copy_text(text)
    }
    /// Synthesize Ctrl+V and optionally move the caret left by `cursor_left` scalars. When
    /// `restore_previous` is true (action from the visible overlay), restore and verify the
    /// foreground window captured before the overlay appeared; otherwise paste into the current
    /// foreground window (hidden custom-hotkey trigger).
    fn paste_text(
        &self,
        text: &str,
        cursor_left: usize,
        restore_previous: bool,
    ) -> Result<(), String>;
    /// Show a file in Explorer (selecting it when possible).
    fn reveal_path(&self, path: &Path) -> Result<(), String>;
    /// Open a terminal rooted at `dir`.
    fn open_terminal(&self, dir: &Path) -> Result<(), String>;
    /// Terminate a process started by the selected window.
    fn kill_process(&self, pid: u32) -> Result<(), String>;
    /// Copy a PNG clipboard image back to the Windows clipboard.
    fn copy_image(&self, path: &Path) -> Result<(), String>;
    /// Decrypt a stored clipboard image and write it to a new file without overwriting.
    fn save_clipboard_image(&self, source: &Path, dest: &Path) -> Result<(), String>;
    /// Read bounded UTF-8 text from a file, rejecting binary and non-UTF-8 content.
    fn read_text_file(&self, path: &Path, max_bytes: usize) -> Result<String, String>;
    /// Compress selected files/folders into a new ZIP archive at `dest`.
    fn compress_paths(&self, paths: &[PathBuf], dest: &Path) -> Result<(), String>;
    /// Small non-activating feedback toast after the overlay hides.
    fn show_hud(&self, title: &str, body: &str);
    /// Show a HUD toast with a custom display duration.
    fn show_hud_for(&self, title: &str, body: &str, _duration: std::time::Duration) {
        self.show_hud(title, body);
    }
    /// Background completion notification (timer done, Pomodoro phase change, etc.).
    fn notify(&self, title: &str, body: &str);
    fn open_in_editor(&self, path: &Path) -> Result<(), String>;
    fn open_folder(&self, path: &Path) -> Result<(), String>;
    fn clipboard_command(&self, command: ClipboardCommand);
    /// Reflect the clipboard recording state in the tray menu.
    fn sync_tray(&self, paused: bool);
    fn list_windows(&self) -> Vec<WindowEntry>;
    /// Start a background Start Menu rescan; completion calls `AppState::finish_app_scan`.
    fn refresh_apps(&self);
    /// Resolve extracted icons off-thread; batches arrive via `AppState::finish_icon_batch`.
    fn refresh_icons(&self, requests: Vec<IconRequest>);
    /// Decode a bounded clipboard thumbnail or preview off-thread; completion calls
    /// `AppState::finish_clip_image`.
    fn load_clipboard_image(&self, request: ClipImageRequest);
    /// Invalidate queued clipboard image work at or below `generation` (used on hide/reopen).
    fn cancel_clipboard_images(&self, _generation: u64) {}
    /// Whether `refresh_files` loads the encrypted disk cache on its worker thread.
    fn loads_file_index_cache_async(&self) -> bool {
        false
    }
    /// Sync the live file watcher and scan roots off-thread; completion calls
    /// `AppState::finish_file_index_for`. An empty root list disables the watcher.
    fn refresh_files(&self, request: FileScanRequest);
    /// Ask for administrator/root approval and scan skipped protected folders off-thread.
    /// Completion calls `AppState::finish_privileged_file_scan_for` or the matching error hook.
    fn scan_privileged_routes(&self, request: PrivilegedScanRequest) -> Result<(), String>;
    /// Apply an incremental watcher/mutation batch off-thread against the encrypted cache and
    /// deliver the updated file list via `AppState::finish_file_watch_for`. Returns `true` when
    /// the host accepted the async work; `false` lets headless/test hosts apply synchronously.
    fn apply_file_watch(&self, request: FileWatchRequest) -> bool;
    /// Flush any debounced file-index cache writes (best effort).
    fn flush_file_index_cache(&self) {}
    /// Flush debounced file-index cache writes and wait briefly for completion (best effort).
    fn flush_file_index_cache_blocking(&self, _timeout: std::time::Duration) {
        self.flush_file_index_cache();
    }
    /// Extract text from a stored clipboard image off-thread; completion calls
    /// `AppState::finish_clipboard_ocr`.
    fn run_ocr(&self, request: OcrRequest);
    /// Capture the virtual desktop for region selection and run OCR on the chosen crop
    /// off-thread; completion calls `AppState::finish_screen_ocr` with the same generation:
    /// `Ok(Some(text))`, `Ok(None)` when selection is cancelled, or an error.
    fn run_screen_ocr(&self, generation: u64) -> Result<(), String>;
    /// Open the fullscreen eyedropper off-thread; completion calls
    /// `AppState::finish_color_pick` with the picked hex, cancellation, or an error.
    fn pick_screen_color(&self, generation: u64) -> Result<(), String>;
    /// Missing Linux helper tools required before Text from Screen can run.
    fn missing_screen_ocr_tools(&self) -> Vec<String> {
        Vec::new()
    }
    /// Missing Linux helper tools required before Pick Colour can run.
    fn missing_color_picker_tools(&self) -> Vec<String> {
        Vec::new()
    }
    /// Copyable install command for missing Linux helper tools, when a supported package
    /// manager is available.
    fn dependency_install_command(&self, _tools: &[&str]) -> Option<String> {
        None
    }
    /// Linux helper tools implied by a missing-dependency platform error message.
    fn missing_tools_for_error(&self, _error: &str) -> Vec<String> {
        Vec::new()
    }
    /// Build a bounded file/folder preview off-thread; completion calls
    /// `AppState::finish_file_preview`.
    fn load_file_preview(&self, request: FilePreviewRequest);
    /// Start a captured script run on a background worker. Completion is delivered via
    /// `AppState::finish_script_run`.
    fn run_script(&self, request: ScriptRunRequest) -> Result<(), String>;
    /// Cancel a still-running captured script by its run id (best effort).
    fn cancel_script(&self, run_id: u64);
    /// Execute a built-in Windows system action. Returns a short HUD confirmation string.
    fn run_system_action(&self, action: SystemAction) -> Result<String, String>;
    /// Read battery, local drives, uptime, and local IP for system status cards.
    fn read_system_status(&self) -> crate::system_status::SystemStatusInfo;
    /// Read the brightness (0 to 100 percent) of the display under the pointer.
    fn read_brightness(&self) -> Result<crate::brightness::BrightnessInfo, String>;
    /// Set the brightness (0 to 100 percent) of the display under the pointer.
    fn set_brightness(&self, percent: u8) -> Result<crate::brightness::BrightnessInfo, String>;
    /// Read active audio endpoints plus the default output's master volume and mute state.
    fn read_audio(&self) -> Result<crate::audio::AudioInfo, String>;
    /// Switch the default endpoint for the given flow and return the refreshed audio snapshot.
    fn set_default_audio_device(
        &self,
        flow: crate::audio::AudioFlow,
        id: &str,
    ) -> Result<crate::audio::AudioInfo, String>;
    /// Set the default output's master volume (0 to 100 percent) and return the snapshot.
    fn set_audio_volume(&self, percent: u8) -> Result<crate::audio::AudioInfo, String>;
    /// Set the default output's mute state and return the refreshed snapshot.
    fn set_audio_mute(&self, muted: bool) -> Result<crate::audio::AudioInfo, String>;
    /// Trigger an off-thread media refresh and return the latest cached SMTC state. Callers never
    /// block on cross-process WinRT calls; new snapshots arrive via `finish_media_snapshot`.
    fn read_media(&self) -> crate::media::MediaState;
    /// Send a play/pause/next/previous command to the active media session.
    fn media_command(
        &self,
        action: crate::media::MediaAction,
    ) -> Result<crate::media::MediaCommandAck, String>;
    /// Live-update or clear a global shortcut (`""` disables `Clipboard`).
    fn set_hotkey(&self, target: HotkeyTarget, chord: &str) -> Result<(), HotkeyError>;
    /// Whether Runecall is configured to start automatically at sign-in.
    fn startup_enabled(&self) -> Result<bool, String>;
    /// Enable or disable auto-start at sign-in.
    fn set_startup_enabled(&self, enabled: bool) -> Result<(), String>;
    /// Whether the desktop shell is ready for deferred background startup work.
    fn shell_ready(&self) -> bool {
        true
    }
    /// Refresh cached FX/crypto currency rates in the background (`force` ignores TTL).
    fn refresh_currency(&self, cache_path: std::path::PathBuf, now_unix: u64, force: bool);
    /// Check GitHub Releases for a newer version (`manual` reports up-to-date/errors to the UI).
    fn check_for_updates(&self, manual: bool);
    /// Discover plugin manifests and executable paths for the current platform.
    #[allow(dead_code)]
    fn discover_plugins(
        &self,
    ) -> (
        Vec<crate::plugins::DiscoveredPlugin>,
        Vec<crate::plugins::PluginIssue>,
    ) {
        (Vec::new(), Vec::new())
    }
    /// Queue one plugin host request for the background plugin manager worker.
    #[allow(dead_code)]
    fn plugin_request(&self, _request: crate::plugins::PluginHostRequest) {}
    /// Shut down all active plugin sessions.
    fn plugin_shutdown_all(&self) {}
    /// Replace the developer plugin folders used by future discovery. Callers re-run discovery
    /// and request a plugin reload afterward.
    fn set_plugin_dev_paths(&self, _paths: &[String]) {}
    /// Read stored non-secret and masked secret preferences for Settings.
    fn read_plugin_preferences(
        &self,
        _plugin_id: &str,
    ) -> Result<BTreeMap<String, serde_json::Value>, String> {
        Ok(BTreeMap::new())
    }
    /// Persist Settings preference edits and restart a running plugin session.
    /// `dir_grants` lists directory-preference keys the user explicitly edited or
    /// confirmed in this save (key -> value + schema hash); the host records a
    /// user-selection grant for each non-empty value and revokes the grant for empty
    /// ones. Untouched fields must not appear here, so manifest defaults can never
    /// launder into read roots.
    fn write_plugin_preferences(
        &self,
        _plugin_id: &str,
        _values: &BTreeMap<String, serde_json::Value>,
        _secret_keys: &[String],
        _dir_grants: &BTreeMap<String, crate::plugins::store::DirectoryGrantInput>,
    ) -> Result<(), String> {
        Ok(())
    }
    /// Resolve the current status of a plugin's `$PREF_...` filesystem roots for
    /// Settings display (configured canonical directory, unset, awaiting user
    /// confirmation, or invalid).
    fn read_plugin_fs_root_statuses(
        &self,
        _plugin_id: &str,
        _preferences: &[runecall_plugin_proto::manifest::PreferenceSpec],
        _fs_read: &[String],
    ) -> Result<Vec<crate::plugins::PluginFsRootStatus>, String> {
        Ok(Vec::new())
    }
    /// Stop and remove an installed plugin plus its cache, index, preferences, and secrets.
    fn uninstall_plugin(&self, _plugin_id: &str) -> Result<(), String> {
        Ok(())
    }
    /// Stop one plugin worker session so its executable can be replaced safely.
    #[allow(dead_code)]
    fn stop_plugin_worker(&self, _plugin_id: &str) {}
    /// Fetch the Marketplace registry JSON (HTTPS or loopback HTTP, 15s, max 2 MiB).
    #[allow(dead_code)]
    fn fetch_plugin_registry(&self, _url: &str) -> Result<String, String> {
        Err("Plugin Marketplace fetching is unavailable".to_owned())
    }
    /// Download a Marketplace plugin archive (HTTPS or loopback HTTP, 60s, max 64 MiB).
    #[allow(dead_code)]
    fn download_plugin_archive(&self, _url: &str) -> Result<Vec<u8>, String> {
        Err("Plugin Marketplace downloads are unavailable".to_owned())
    }
    /// Load the last successfully fetched Marketplace registry JSON.
    fn read_plugin_registry_cache(&self) -> Result<Option<String>, String> {
        Ok(None)
    }
    /// Persist the last successfully fetched Marketplace registry JSON.
    fn write_plugin_registry_cache(&self, _json: &str) -> Result<(), String> {
        Ok(())
    }
    /// Fetch the Marketplace registry on a background worker and deliver the result.
    fn spawn_plugin_registry_fetch(&self, _url: &str) {}
    /// Stop any matching plugin worker, download, verify, extract, and deliver the result.
    fn spawn_plugin_install(
        &self,
        _request: crate::plugins::marketplace::MarketplaceInstallRequest,
    ) {
    }
    /// Read current clipboard text through the host boundary.
    #[allow(dead_code)]
    fn read_clipboard_text(&self) -> Result<Option<String>, String> {
        Ok(None)
    }
    /// Load and decode one bounded plugin artwork image off-thread.
    #[allow(dead_code)]
    fn load_plugin_artwork(&self, _request: crate::plugins::artwork::PluginArtworkRequest) {}
    /// Cancel any queued plugin artwork requests older than `generation`.
    fn cancel_plugin_artwork(&self, _generation: u64) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_reparse_tags_are_recognised_without_allowing_other_reparse_types() {
        assert!(is_cloud_reparse_tag(0x9000_001A));
        assert!(is_cloud_reparse_tag(0x9000_F01A));
        assert!(!is_cloud_reparse_tag(0xA000_000C)); // symlink
        assert!(!is_cloud_reparse_tag(0xA000_0003)); // mount point / junction
    }

    fn count_chord_occurrences(message: &str, chord: &str) -> usize {
        message
            .to_ascii_lowercase()
            .matches(&chord.to_ascii_lowercase())
            .count()
    }

    #[test]
    fn shortcut_error_mapping_covers_every_rune_variant() {
        let chord = "alt+space";
        let cases: Vec<(rune::ShortcutError, HotkeyErrorKind)> = vec![
            (rune::ShortcutError::Conflict, HotkeyErrorKind::Conflict),
            (rune::ShortcutError::NotRunning, HotkeyErrorKind::NotRunning),
            (
                rune::ShortcutError::PermissionDenied,
                HotkeyErrorKind::PermissionDenied,
            ),
            (
                rune::ShortcutError::Unsupported,
                HotkeyErrorKind::Unsupported,
            ),
            (
                rune::ShortcutError::InvalidAccelerator("bad key".to_owned()),
                HotkeyErrorKind::InvalidShortcut("Invalid accelerator: bad key".to_owned()),
            ),
            (
                rune::ShortcutError::UnknownId,
                HotkeyErrorKind::Backend("unknown shortcut registration".to_owned()),
            ),
            (
                rune::ShortcutError::Backend("native status 5".to_owned()),
                HotkeyErrorKind::Backend("native status 5".to_owned()),
            ),
        ];
        for (rune_err, expected_kind) in cases {
            let err = HotkeyError::from_shortcut_error(&rune_err, chord);
            assert_eq!(err.chord, chord, "chord preserved for {rune_err:?}");
            assert_eq!(err.kind, expected_kind, "kind mapped for {rune_err:?}");
        }
    }

    #[test]
    fn messages_carry_chord_context() {
        let chord = "alt+space";
        // Conflict embeds the label exactly once by construction.
        let conflict = HotkeyError::new(chord, HotkeyErrorKind::Conflict);
        assert_eq!(count_chord_occurrences(&conflict.message(), chord), 1);
        assert_eq!(
            conflict.message(),
            "Alt+Space is already registered by another app"
        );
        // Prefix kinds add "Could not register <label>:"; with chord-free details the chord
        // appears exactly once, and the structured field always carries it.
        for kind in [
            HotkeyErrorKind::NotRunning,
            HotkeyErrorKind::PermissionDenied,
            HotkeyErrorKind::Unsupported,
            HotkeyErrorKind::Backend("native status 5".to_owned()),
        ] {
            let err = HotkeyError::new(chord, kind.clone());
            assert_eq!(err.chord, chord);
            assert_eq!(
                count_chord_occurrences(&err.message(), chord),
                1,
                "got: {}",
                err.message()
            );
        }
        assert_eq!(
            HotkeyError::new(chord, HotkeyErrorKind::NotRunning).message(),
            "Could not register Alt+Space: the shortcut service is not running yet"
        );
        assert_eq!(
            HotkeyError::new(chord, HotkeyErrorKind::PermissionDenied).message(),
            "Could not register Alt+Space: shortcut permission was declined"
        );
        assert_eq!(
            HotkeyError::new(chord, HotkeyErrorKind::Unsupported).message(),
            "Could not register Alt+Space: global shortcuts are unsupported in this desktop session"
        );
        assert_eq!(
            HotkeyError::new(chord, HotkeyErrorKind::Backend("native status 5".into())).message(),
            "Could not register Alt+Space: native status 5"
        );
        // InvalidShortcut details come from rune's error display via real construction
        // paths; the structured chord field always carries the attempted chord.
        let parse_err = match "not a chord".parse::<rune::Shortcut>() {
            Ok(_) => panic!("invalid chord must not parse"),
            Err(err) => err,
        };
        let err = HotkeyError::from_shortcut_error(&parse_err, "not a chord");
        assert_eq!(err.chord, "not a chord");
        assert!(
            count_chord_occurrences(&err.message(), "not a chord") >= 1,
            "got: {}",
            err.message()
        );
    }

    #[test]
    fn startup_and_rebind_hints_match_the_failure_kind() {
        let chord = "alt+space";
        let not_running = HotkeyError::new(chord, HotkeyErrorKind::NotRunning);
        assert!(not_running.startup_hint().contains("next launch"));
        assert!(not_running.rebind_hint().contains("service is unavailable"));

        let denied = HotkeyError::new(chord, HotkeyErrorKind::PermissionDenied);
        assert!(denied.startup_hint().contains("permission prompt"));
        assert!(denied.rebind_hint().contains("permission prompt"));

        let unsupported = HotkeyError::new(chord, HotkeyErrorKind::Unsupported);
        assert!(unsupported.startup_hint().contains("tray icon"));
        assert!(
            unsupported
                .rebind_hint()
                .contains("unavailable in this session")
        );

        for kind in [
            HotkeyErrorKind::Conflict,
            HotkeyErrorKind::Backend("native status 5".to_owned()),
            HotkeyErrorKind::InvalidShortcut("Invalid accelerator: alt+space".to_owned()),
        ] {
            let err = HotkeyError::new(chord, kind);
            assert!(err.startup_hint().contains("Open Settings"));
            assert_eq!(err.rebind_hint(), "try another combination");
        }
    }

    #[test]
    fn real_construction_paths_name_the_chord_once() {
        // Reviewer reproduction: rune's InvalidAccelerator display already names the input.
        let err = HotkeyError::from_shortcut_error(
            &rune::ShortcutError::InvalidAccelerator("alt+space".to_owned()),
            "alt+space",
        );
        assert_eq!(
            count_chord_occurrences(&err.message(), "alt+space"),
            1,
            "got: {}",
            err.message()
        );

        // Real parse path: rune's parse error names the raw input chord.
        let parse_err = match "not a chord".parse::<rune::Shortcut>() {
            Ok(_) => panic!("invalid chord must not parse"),
            Err(err) => err,
        };
        let err = HotkeyError::from_shortcut_error(&parse_err, "not a chord");
        assert_eq!(err.chord, "not a chord");
        assert_eq!(
            count_chord_occurrences(&err.message(), "not a chord"),
            1,
            "got: {}",
            err.message()
        );

        // Real require_modifier path: rune's error names the canonical chord.
        let shortcut = match "shift+space".parse::<rune::Shortcut>() {
            Ok(shortcut) => shortcut,
            Err(err) => panic!("shift+space must parse: {err}"),
        };
        let mod_err = match shortcut.require_modifier() {
            Ok(()) => panic!("shift alone lacks a required modifier"),
            Err(err) => err,
        };
        let err = HotkeyError::from_shortcut_error(&mod_err, "shift+space");
        assert_eq!(err.chord, "shift+space");
        assert_eq!(
            count_chord_occurrences(&err.message(), "shift+space"),
            1,
            "got: {}",
            err.message()
        );
    }

    #[test]
    fn alias_chords_preserve_attempted_spelling() {
        // Aliases verified against this rune rev: esc->escape, spacebar->space,
        // numpadenter/return->enter, keyx->x.
        for chord in [
            "shift+esc",
            "shift+spacebar",
            "shift+numpadenter",
            "shift+return",
            "shift+keyx",
        ] {
            let shortcut = match chord.parse::<rune::Shortcut>() {
                Ok(shortcut) => shortcut,
                Err(err) => panic!("alias {chord:?} must parse in this rune rev: {err}"),
            };
            let canonical = shortcut.to_string();
            assert_ne!(
                canonical.to_ascii_lowercase(),
                chord.to_ascii_lowercase(),
                "probe chord {chord:?} must be an alias"
            );
            let mod_err = match shortcut.require_modifier() {
                Ok(()) => panic!("shift alone lacks a required modifier"),
                Err(err) => err,
            };
            let err = HotkeyError::from_shortcut_error(&mod_err, chord);
            let message = err.message();
            assert_eq!(err.chord, chord);
            assert!(
                message.contains(&format!("`{chord}`")),
                "attempted spelling {chord:?} preserved as quoted token, got: {message}"
            );
            assert!(
                message.contains(&format!("{canonical} needs")),
                "backend detail preserved for {chord:?}, got: {message}"
            );
        }
        // Canonical spellings still name the chord exactly once (L6 retained).
        for chord in ["shift+space", "shift+escape"] {
            let shortcut = match chord.parse::<rune::Shortcut>() {
                Ok(shortcut) => shortcut,
                Err(err) => panic!("{chord:?} must parse: {err}"),
            };
            let mod_err = match shortcut.require_modifier() {
                Ok(()) => panic!("shift alone lacks a required modifier"),
                Err(err) => err,
            };
            let err = HotkeyError::from_shortcut_error(&mod_err, chord);
            assert_eq!(
                count_chord_occurrences(&err.message(), chord),
                1,
                "got: {}",
                err.message()
            );
        }
    }

    #[test]
    fn portal_warning_names_the_chord_once_for_every_kind() {
        let chord = "alt+space";
        for kind in [
            HotkeyErrorKind::Conflict,
            HotkeyErrorKind::NotRunning,
            HotkeyErrorKind::PermissionDenied,
            HotkeyErrorKind::Unsupported,
            HotkeyErrorKind::Backend("native status 5".to_owned()),
            HotkeyErrorKind::InvalidShortcut("Invalid accelerator: alt+space".to_owned()),
        ] {
            let err = HotkeyError::new(chord, kind.clone());
            let warning = err.portal_warning("toggle");
            assert_eq!(
                count_chord_occurrences(&warning, chord),
                1,
                "portal warning names the chord once for {kind:?}, got: {warning}"
            );
            assert!(
                warning.contains("bind `runecall toggle` in your desktop settings"),
                "portal fallback hint kept for {kind:?}, got: {warning}"
            );
        }
    }
}
