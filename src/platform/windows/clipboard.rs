//! Native Windows clipboard copy, capture, exclusions, and the background history worker.
//!
//! Capture polls `GetClipboardSequenceNumber()` (cheap, lock-free) every ~400 ms; only when the
//! sequence changes does it open the clipboard and read `CF_UNICODETEXT`. Password managers can
//! opt out through the documented Windows exclusion formats, and the app ignores writes made by
//! its own process.

#![allow(unsafe_code)]

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rune::{AppHandle, Tx};
use windows_sys::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows_sys::Win32::System::DataExchange::{
    EmptyClipboard, GetClipboardData, GetClipboardOwner, GetClipboardSequenceNumber,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;

use crate::app::{AppState, now_unix};
use crate::clipboard::{ClipboardStore, MAX_CLIP_CHARS, UpsertOutcome, new_clip_id, save_file};
use crate::platform::ClipboardCommand;

const CF_UNICODETEXT_U32: u32 = CF_UNICODETEXT as u32;
const POLL_INTERVAL: Duration = Duration::from_millis(400);
const OPEN_RETRIES: u32 = 6;
const RETRY_DELAY: Duration = Duration::from_millis(18);
/// Upper bound on clipboard bytes we are willing to read: 16k UTF-16 code units (enough for
/// 16k BMP characters, with room for surrogate pairs handled by the store's character cap).
const MAX_CLIPBOARD_BYTES: usize = (MAX_CLIP_CHARS * 2 + 8) * 2;

fn wide(value: &str) -> Vec<u16> {
    OsStr::new(value)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Closes the clipboard when dropped, including on early returns and panics.
struct ClipboardGuard;

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        // SAFETY: paired with a successful OpenClipboard on the same thread.
        unsafe {
            windows_sys::Win32::System::DataExchange::CloseClipboard();
        }
    }
}

fn open_clipboard() -> Result<ClipboardGuard, String> {
    for attempt in 0..OPEN_RETRIES {
        // SAFETY: a null owner is valid; on success the guard closes the clipboard.
        if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
            return Ok(ClipboardGuard);
        }
        if attempt + 1 < OPEN_RETRIES {
            thread::sleep(RETRY_DELAY);
        }
    }
    Err("the clipboard is busy (another app is holding it open)".to_owned())
}

fn registered_format(name: &str) -> u32 {
    let wide = wide(name);
    // SAFETY: `wide` is a NUL-terminated UTF-16 string valid for the call.
    unsafe { RegisterClipboardFormatW(wide.as_ptr()) }
}

fn format_available(format: u32) -> bool {
    format != 0 &&
        // SAFETY: query only; reads no pointers.
        unsafe { IsClipboardFormatAvailable(format) } != 0
}

fn format_dword(format: u32) -> Option<u32> {
    // SAFETY: caller holds the clipboard open; handles returned by GetClipboardData are owned by
    // the clipboard and must not be freed.
    unsafe {
        let handle = GetClipboardData(format);
        if handle.is_null() {
            return None;
        }
        let size = GlobalSize(handle);
        if size < 4 {
            return None;
        }
        let ptr = GlobalLock(handle) as *const u32;
        if ptr.is_null() {
            return None;
        }
        let value = std::ptr::read_unaligned(ptr);
        let _ = GlobalUnlock(handle);
        Some(value)
    }
}

fn owned_by_this_process() -> bool {
    // SAFETY: both calls are simple queries with valid out-pointers.
    unsafe {
        let owner: HWND = GetClipboardOwner();
        if owner.is_null() {
            return false;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(owner, &mut pid);
        pid == GetCurrentProcessId()
    }
}

/// Whether Windows clipboard exclusion markers ask monitors not to record this content.
fn clipboard_excluded() -> bool {
    // Password managers and privacy tools set one of these documented formats.
    if format_available(registered_format(
        "ExcludeClipboardContentFromMonitorProcessing",
    )) {
        return true;
    }
    if format_available(registered_format("Clipboard Viewer Ignore")) {
        return true;
    }
    // Windows Cloud Clipboard convention: a DWORD 0 in CanIncludeInClipboardHistory excludes it
    // from local clipboard history as well.
    let include_format = registered_format("CanIncludeInClipboardHistory");
    format_available(include_format) && format_dword(include_format) == Some(0)
}

pub enum Capture {
    Text(String),
    /// No text, self-owned copy, excluded format, or oversized content.
    Ignore,
}

/// Read clipboard text if it is eligible for history capture. Callers open the clipboard first.
fn read_capture_open() -> Result<Capture, String> {
    if owned_by_this_process() || clipboard_excluded() {
        return Ok(Capture::Ignore);
    }
    // SAFETY: clipboard is open; query only.
    if unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT_U32) } == 0 {
        return Ok(Capture::Ignore);
    }
    // SAFETY: caller holds the clipboard open. The returned handle stays owned by the clipboard.
    unsafe {
        let handle: HANDLE = GetClipboardData(CF_UNICODETEXT_U32);
        if handle.is_null() {
            return Ok(Capture::Ignore);
        }
        let byte_len = GlobalSize(handle);
        if byte_len == 0 || byte_len > MAX_CLIPBOARD_BYTES {
            return Ok(Capture::Ignore);
        }
        let ptr = GlobalLock(handle) as *const u16;
        if ptr.is_null() {
            return Err("could not lock clipboard text".to_owned());
        }
        let units = byte_len / 2;
        let slice = std::slice::from_raw_parts(ptr, units);
        let mut text = String::from_utf16_lossy(slice);
        let _ = GlobalUnlock(handle);
        while text.ends_with('\0') {
            text.pop();
        }
        if text.is_empty() {
            Ok(Capture::Ignore)
        } else {
            Ok(Capture::Text(text))
        }
    }
}

/// Read eligible clipboard text. Opens and closes the clipboard around the check.
pub fn read_clipboard_capture() -> Result<Capture, String> {
    let _guard = open_clipboard()?;
    read_capture_open()
}

/// Write plain text to the Windows clipboard as `CF_UNICODETEXT`.
pub fn copy_text(text: &str) -> Result<(), String> {
    let _guard = open_clipboard()?;
    // SAFETY: clipboard is open on this thread; EmptyClipboard only succeeds with an open clipboard.
    unsafe {
        if EmptyClipboard() == 0 {
            return Err("Windows refused to clear the clipboard".to_owned());
        }
    }
    let units: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = units.len() * std::mem::size_of::<u16>();
    // SAFETY: GlobalAlloc returns an owned movable memory block or null.
    let hglobal: HGLOBAL = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes) };
    if hglobal.is_null() {
        return Err("out of memory while copying".to_owned());
    }
    // SAFETY: `hglobal` is an owned block; GlobalLock returns a writable pointer for `bytes`.
    unsafe {
        let ptr = GlobalLock(hglobal) as *mut u16;
        if ptr.is_null() {
            let _ = GlobalFree(hglobal);
            return Err("could not lock clipboard memory".to_owned());
        }
        std::ptr::copy_nonoverlapping(units.as_ptr(), ptr, units.len());
        let _ = GlobalUnlock(hglobal);
        let result = SetClipboardData(CF_UNICODETEXT_U32, hglobal);
        if result.is_null() {
            let _ = GlobalFree(hglobal);
            return Err("Windows rejected the clipboard text".to_owned());
        }
    }
    Ok(())
}

/// Write a PNG image back to the clipboard as a DIB. Implemented with the typed clipboard stage.
pub fn copy_image_file(path: &std::path::Path) -> Result<(), String> {
    Err(format!(
        "image clipboard copy is not available for {} yet",
        path.display()
    ))
}

pub fn sequence_number() -> u32 {
    // SAFETY: pure query.
    unsafe { GetClipboardSequenceNumber() }
}

/// Handle to the background clipboard worker.
#[derive(Clone)]
pub struct ClipboardWorker {
    sender: Sender<ClipboardCommand>,
    /// Texts this app is about to put on the clipboard itself. The worker consumes this list on
    /// the next clipboard change so our own copies (including calculator results) are not
    /// re-recorded. Needed because `OpenClipboard(null)` leaves the clipboard owner unset.
    self_copies: Arc<std::sync::Mutex<Vec<String>>>,
}

impl ClipboardWorker {
    pub fn send(&self, command: ClipboardCommand) {
        let _ = self.sender.send(command);
    }

    pub fn expect_self_copy(&self, text: &str) {
        let mut guard = self.self_copies.lock().unwrap_or_else(|e| e.into_inner());
        guard.push(text.to_owned());
        if guard.len() > 8 {
            let overflow = guard.len() - 8;
            guard.drain(..overflow);
        }
    }

    pub fn cancel_self_copy(&self, text: &str) {
        let mut guard = self.self_copies.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(index) = guard.iter().rposition(|pending| pending == text) {
            guard.remove(index);
        }
    }
}

type SharedSelfCopies = Arc<std::sync::Mutex<Vec<String>>>;

fn take_self_copies(self_copies: &std::sync::Mutex<Vec<String>>) -> Vec<String> {
    let mut guard = self_copies.lock().unwrap_or_else(|e| e.into_inner());
    std::mem::take(&mut *guard)
}

/// Spawn the clipboard capture thread. The caller owns the returned handle for the app lifetime;
/// dropping it closes the command channel and lets the worker exit.
pub fn spawn_worker(
    handle: AppHandle<AppState>,
    store: Arc<ClipboardStore>,
    paused: Arc<AtomicBool>,
    overlay_visible: Arc<AtomicBool>,
    path: Option<PathBuf>,
) -> ClipboardWorker {
    let (sender, receiver) = mpsc::channel();
    let self_copies: SharedSelfCopies = Arc::new(std::sync::Mutex::new(Vec::new()));
    let thread_self_copies = Arc::clone(&self_copies);
    let spawned = thread::Builder::new()
        .name("rune-command-clipboard".to_owned())
        .spawn(move || {
            worker_loop(
                receiver,
                handle,
                thread_self_copies,
                store,
                paused,
                overlay_visible,
                path,
            );
        });
    if let Err(err) = spawned {
        eprintln!("rune-command: could not start clipboard worker: {err}");
    }
    ClipboardWorker {
        sender,
        self_copies,
    }
}

fn persist(store: &ClipboardStore, path: Option<&PathBuf>) {
    let Some(path) = path else {
        return;
    };
    let entries = store.read().entries.clone();
    if let Err(err) = save_file(path, &entries) {
        eprintln!("rune-command: clipboard: {err}");
    }
}

#[allow(clippy::too_many_arguments)]
fn worker_loop(
    receiver: Receiver<ClipboardCommand>,
    handle: AppHandle<AppState>,
    self_copies: SharedSelfCopies,
    store: Arc<ClipboardStore>,
    paused: Arc<AtomicBool>,
    overlay_visible: Arc<AtomicBool>,
    path: Option<PathBuf>,
) {
    let mut last_seq = sequence_number();
    let mut last_poll = Instant::now();

    loop {
        let wait = POLL_INTERVAL.saturating_sub(last_poll.elapsed());
        match receiver.recv_timeout(wait) {
            Ok(command) => handle_command(command, &store, &mut last_seq, &path),
            Err(RecvTimeoutError::Timeout) => {
                last_poll = Instant::now();
                poll_clipboard(
                    &store,
                    &paused,
                    &overlay_visible,
                    &handle,
                    &self_copies,
                    &path,
                    &mut last_seq,
                );
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
        loop {
            match receiver.try_recv() {
                Ok(command) => handle_command(command, &store, &mut last_seq, &path),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return,
            }
        }
        if last_poll.elapsed() >= POLL_INTERVAL {
            last_poll = Instant::now();
            poll_clipboard(
                &store,
                &paused,
                &overlay_visible,
                &handle,
                &self_copies,
                &path,
                &mut last_seq,
            );
        }
    }
}

fn handle_command(
    command: ClipboardCommand,
    store: &ClipboardStore,
    last_seq: &mut u32,
    path: &Option<PathBuf>,
) {
    match command {
        ClipboardCommand::Persist => persist(store, path.as_ref()),
        ClipboardCommand::Resume => {
            // Never backfill copies made while paused: resync to the current sequence first.
            *last_seq = sequence_number();
            persist(store, path.as_ref());
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn poll_clipboard(
    store: &ClipboardStore,
    paused: &AtomicBool,
    overlay_visible: &AtomicBool,
    handle: &AppHandle<AppState>,
    self_copies: &SharedSelfCopies,
    path: &Option<PathBuf>,
    last_seq: &mut u32,
) {
    let seq = sequence_number();
    if paused.load(Ordering::Acquire) {
        // Follow the clipboard while paused so resuming never backfills old copies.
        *last_seq = seq;
        let _ = take_self_copies(self_copies);
        return;
    }
    if seq == 0 || seq == *last_seq {
        return;
    }
    match read_clipboard_capture() {
        Ok(Capture::Text(text)) => {
            *last_seq = seq;
            // Our own write may not carry an owner HWND (OpenClipboard(NULL)), so match it against
            // the texts this app just placed on the clipboard and skip recording them.
            let expected = take_self_copies(self_copies);
            if expected.iter().any(|pending| pending == &text) {
                return;
            }
            let now = now_unix();
            let millis = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0);
            let outcome = store.upsert(new_clip_id(millis), text, now);
            if matches!(outcome, UpsertOutcome::Added(_) | UpsertOutcome::Deduped(_)) {
                persist(store, path.as_ref());
                if overlay_visible.load(Ordering::Acquire) {
                    handle.update(|s: &mut AppState, _tx: &mut Tx| s.on_clipboard_changed());
                }
            }
        }
        Ok(Capture::Ignore) => {
            // Self-owned copies, excluded formats, non-text and oversized clips still advance the
            // sequence so we don't reread the same clipboard forever.
            *last_seq = seq;
            let _ = take_self_copies(self_copies);
        }
        Err(_) => {
            // Clipboard was busy even after retries; keep `last_seq` so the next poll retries.
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_names_are_nul_terminated() {
        let encoded = wide("CF_UNICODETEXT");
        assert_eq!(encoded.last(), Some(&0));
        assert_eq!(encoded.len(), "CF_UNICODETEXT".len() + 1);
    }

    #[test]
    fn sequence_query_is_safe() {
        let _ = sequence_number();
    }
}
