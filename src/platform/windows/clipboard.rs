//! Native Windows clipboard copy, capture, exclusions, image conversion, and the background
//! history worker.
//!
//! Capture listens for `WM_CLIPBOARDUPDATE` via a hidden `HWND_MESSAGE` window registered with
//! `AddClipboardFormatListener` (falling back to polling `GetClipboardSequenceNumber()` if
//! listener setup fails). Text (`CF_UNICODETEXT`), files (`CF_HDROP`), and images
//! (`CF_DIBV5`/`CF_DIB`, stored as content-addressed PNGs) are supported. Privacy exclusion
//! formats and a configurable process denylist are honoured, and the app ignores writes from its
//! own process / self-copy intents.

#![allow(unsafe_code)]
#![allow(clippy::chunks_exact_to_as_chunks)]

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rune::{AppHandle, Tx};
use windows_sys::Win32::Foundation::{
    ERROR_CLASS_ALREADY_EXISTS, GetLastError, GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT,
    WPARAM,
};
use windows_sys::Win32::Globalization::{CP_ACP, MultiByteToWideChar};
use windows_sys::Win32::System::DataExchange::{
    AddClipboardFormatListener, EmptyClipboard, GetClipboardData, GetClipboardOwner,
    GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, RemoveClipboardFormatListener, SetClipboardData,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    GetWindowThreadProcessId, HWND_MESSAGE, KillTimer, MSG, PostMessageW, RegisterClassW, SetTimer,
    TranslateMessage, WM_APP, WM_CLIPBOARDUPDATE, WM_TIMER, WNDCLASSW,
};

use crate::app::{AppState, now_unix};
use crate::clipboard::{
    ClipboardStore, MAX_CLIP_CHARS, MAX_FILES_CAPTURED, UpsertOutcome,
    cleanup_orphan_images_with_status, images_dir_for, new_clip_id, save_file,
};
use crate::platform::ClipboardCommand;
use crate::platform::windows::icons;

const CF_UNICODETEXT_U32: u32 = CF_UNICODETEXT as u32;
const CF_HDROP_U32: u32 = 15;
const CF_DIB: u32 = 8;
const CF_DIBV5: u32 = 17;
const BI_RGB: u32 = 0;
const BI_BITFIELDS: u32 = 3;
const POLL_INTERVAL: Duration = Duration::from_millis(400);
const HIDDEN_POLL_INTERVAL: Duration = Duration::from_millis(800);
const WM_CLIPBOARD_COMMAND: u32 = WM_APP + 1;
const WM_CLIPBOARD_SHUTDOWN: u32 = WM_APP + 2;
const RETRY_TIMER_ID: usize = 1;
const RETRY_TIMER_MS: u32 = 50;
const RETRY_TIMER_SLOW_MS: u32 = 200;
const RETRY_TIMER_MAX_MS: u32 = 500;
const OPEN_RETRIES: u32 = 6;

fn event_retry_delay_ms(attempt: u32) -> u32 {
    if attempt < 5 {
        RETRY_TIMER_MS
    } else if attempt < 10 {
        RETRY_TIMER_SLOW_MS
    } else {
        RETRY_TIMER_MAX_MS
    }
}
const RETRY_DELAY: Duration = Duration::from_millis(18);
/// Upper bound on clipboard bytes we are willing to read for text.
const MAX_CLIPBOARD_BYTES: usize = (MAX_CLIP_CHARS * 2 + 8) * 2;
/// Image capture bounds: dimension, pixel count, raw DIB bytes, encoded PNG bytes.
const MAX_IMAGE_DIMENSION: u32 = 8_192;
const MAX_IMAGE_PIXELS: u64 = 16_000_000;
const MAX_DIB_BYTES: usize = 64 * 1024 * 1024;
const MAX_IMAGE_PNG_BYTES: usize = 12 * 1024 * 1024;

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

fn format_exclude_monitor() -> u32 {
    static ID: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *ID.get_or_init(|| registered_format("ExcludeClipboardContentFromMonitorProcessing"))
}

fn format_viewer_ignore() -> u32 {
    static ID: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *ID.get_or_init(|| registered_format("Clipboard Viewer Ignore"))
}

fn format_include_history() -> u32 {
    static ID: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *ID.get_or_init(|| registered_format("CanIncludeInClipboardHistory"))
}

fn format_upload_cloud() -> u32 {
    static ID: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *ID.get_or_init(|| registered_format("CanUploadToCloudClipboard"))
}

fn format_png() -> u32 {
    static ID: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *ID.get_or_init(|| registered_format("PNG"))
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

/// Process name (file stem, lowercase) of the clipboard owner, when one is set and queryable.
fn owner_image_path() -> Option<PathBuf> {
    let pid = owner_process_id()?;
    super::windows::process_image_path(pid)
}

/// Pure privacy-marker decision, kept separate from Win32 reads for unit tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct PrivacyMarkers {
    exclude_monitor: bool,
    viewer_ignore: bool,
    include_history: Option<u32>,
    upload_cloud: Option<u32>,
}

fn excluded_by_markers(markers: &PrivacyMarkers) -> bool {
    markers.exclude_monitor
        || markers.viewer_ignore
        || markers.include_history == Some(0)
        || markers.upload_cloud == Some(0)
}

/// Whether Windows clipboard exclusion markers ask monitors not to record this content.
fn clipboard_excluded() -> bool {
    let include_format = format_include_history();
    let cloud_format = format_upload_cloud();
    let markers = PrivacyMarkers {
        // Password managers and privacy tools set one of these documented formats.
        exclude_monitor: format_available(format_exclude_monitor()),
        viewer_ignore: format_available(format_viewer_ignore()),
        include_history: format_available(include_format)
            .then(|| format_dword(include_format))
            .flatten(),
        upload_cloud: format_available(cloud_format)
            .then(|| format_dword(cloud_format))
            .flatten(),
    };
    excluded_by_markers(&markers)
}

fn normalize_process(name: &str) -> String {
    let trimmed = name.trim().trim_matches('"');
    let lower = trimmed.to_ascii_lowercase();
    lower.strip_suffix(".exe").unwrap_or(&lower).to_owned()
}

/// Pure process-denylist check. Names are compared case-insensitively with or without `.exe`.
fn denylisted(process: Option<&str>, denylist: &[String]) -> bool {
    let Some(process) = process else {
        return false;
    };
    let process = normalize_process(process);
    if process.is_empty() {
        return false;
    }
    denylist
        .iter()
        .map(|entry| normalize_process(entry))
        .any(|entry| !entry.is_empty() && entry == process)
}

pub enum Capture {
    Text {
        text: String,
        source_app: Option<String>,
    },
    Image {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
        source_app: Option<String>,
    },
    Files {
        files: Vec<String>,
        source_app: Option<String>,
    },
    /// No supported content, self-owned copy, excluded format, denylisted app, or oversized content.
    Ignore,
}

fn owner_process_id() -> Option<u32> {
    // SAFETY: queries only; the owner HWND and pid are treated as opaque values.
    unsafe {
        let owner: HWND = GetClipboardOwner();
        if owner.is_null() {
            return None;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(owner, &mut pid);
        (pid != 0).then_some(pid)
    }
}

/// Human-friendly label for the app that owned the clipboard, resolved outside the clipboard lock
/// because version lookups can touch disk.
fn owner_app_display_for_path(path: &Path) -> Option<String> {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    if stem.eq_ignore_ascii_case("ApplicationFrameHost") {
        return None;
    }
    let label = super::version::file_description(path)
        .unwrap_or_else(|| super::windows::friendly_process_name(stem));
    (!label.trim().is_empty()).then_some(label)
}

/// Read the current clipboard Unicode text. Returns `Ok(None)` when no text format is present.
pub fn read_text() -> Result<Option<String>, String> {
    let _guard = open_clipboard()?;
    read_unicode_text_open()
}

fn read_unicode_text_open() -> Result<Option<String>, String> {
    // SAFETY: clipboard is open; query only.
    if unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT_U32) } == 0 {
        return Ok(None);
    }
    // SAFETY: caller holds the clipboard open. The returned handle stays owned by the clipboard.
    unsafe {
        let handle: HANDLE = GetClipboardData(CF_UNICODETEXT_U32);
        if handle.is_null() {
            return Ok(None);
        }
        let byte_len = GlobalSize(handle);
        if byte_len == 0 {
            return Ok(None);
        }
        let ptr = GlobalLock(handle) as *const u16;
        if ptr.is_null() {
            return Err("could not lock clipboard text".to_owned());
        }
        // Scan up to the first NUL terminator without creating a slice over uninitialised bytes
        // past the string end, and allow short strings inside oversized HGLOBAL blocks.
        let max_units = (byte_len / 2).min(crate::clipboard::MAX_CLIP_CHARS * 2 + 1);
        let mut units = Vec::with_capacity(max_units.min(1024));
        let mut hit_nul = false;
        for i in 0..max_units {
            let unit = std::ptr::read_unaligned(ptr.add(i));
            if unit == 0 {
                hit_nul = true;
                break;
            }
            units.push(unit);
        }
        let _ = GlobalUnlock(handle);
        if !hit_nul && (byte_len / 2) > max_units && byte_len > MAX_CLIPBOARD_BYTES {
            return Ok(None);
        }
        let text = String::from_utf16_lossy(&units);
        if text.is_empty() {
            Ok(None)
        } else {
            Ok(Some(text))
        }
    }
}

fn read_handle_bytes(handle: HGLOBAL, max: usize) -> Option<Vec<u8>> {
    if handle.is_null() {
        return None;
    }
    // SAFETY: the handle is owned by the open clipboard for this call.
    unsafe {
        let size = GlobalSize(handle);
        if size == 0 || size > max {
            return None;
        }
        let ptr = GlobalLock(handle) as *const u8;
        if ptr.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(ptr, size).to_vec();
        let _ = GlobalUnlock(handle);
        Some(bytes)
    }
}

/// Copy raw DIB payloads while the clipboard is open. Decoding happens after the lock is
/// released so a large image cannot keep the clipboard blocked.
fn read_image_candidates_open() -> Vec<Vec<u8>> {
    let mut candidates = Vec::new();
    // Prefer CF_DIBV5 (alpha-aware); only fall back to CF_DIB when V5 is unavailable or its
    // read fails, so delayed rendering never synthesises a second full bitmap under the lock.
    for format in [CF_DIBV5, CF_DIB] {
        // SAFETY: clipboard is open; query/read only.
        unsafe {
            if IsClipboardFormatAvailable(format) == 0 {
                continue;
            }
            let handle: HGLOBAL = GetClipboardData(format);
            if let Some(bytes) = read_handle_bytes(handle, MAX_DIB_BYTES) {
                candidates.push(bytes);
                break;
            }
        }
    }
    candidates
}

/// Convert a packed DIB (`BITMAPINFOHEADER` or newer, no BITMAPFILEHEADER) to RGBA8.
fn dib_to_rgba(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    if bytes.len() < 40 {
        return Err("DIB is shorter than BITMAPINFOHEADER".to_owned());
    }
    let u16_at = |o: usize| -> Option<u16> {
        bytes
            .get(o..o + 2)
            .map(|s| u16::from_le_bytes([s[0], s[1]]))
    };
    let u32_at = |o: usize| -> Option<u32> {
        bytes
            .get(o..o + 4)
            .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    };
    let header_size = u32_at(0).ok_or("missing DIB header size")? as usize;
    if header_size < 40 || header_size > bytes.len() {
        return Err("unsupported DIB header".to_owned());
    }
    let width_i = u32_at(4).ok_or("missing DIB width")? as i32;
    let height_i = u32_at(8).ok_or("missing DIB height")? as i32;
    let planes = u16_at(12).ok_or("missing DIB planes")?;
    let bpp = u16_at(14).ok_or("missing DIB bit depth")?;
    let compression = u32_at(16).ok_or("missing DIB compression")?;
    let clr_used = u32_at(32).ok_or("missing DIB palette count")?;
    if planes != 1 {
        return Err("unsupported DIB plane count".to_owned());
    }
    if bpp != 24 && bpp != 32 {
        return Err(format!("unsupported DIB bit depth {bpp}"));
    }
    let top_down = height_i < 0;
    if width_i <= 0 {
        return Err("invalid DIB width".to_owned());
    }
    let width = width_i as u32;
    let height = height_i.unsigned_abs();
    if width == 0 || height == 0 {
        return Err("empty DIB".to_owned());
    }
    if width > MAX_IMAGE_DIMENSION || height > MAX_IMAGE_DIMENSION {
        return Err("DIB exceeds maximum dimensions".to_owned());
    }
    if u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS {
        return Err("DIB exceeds maximum pixel count".to_owned());
    }

    if compression != BI_RGB && compression != BI_BITFIELDS {
        return Err(format!("unsupported DIB compression {compression}"));
    }

    let mut rmask = 0x00FF_0000u32;
    let mut gmask = 0x0000_FF00u32;
    let mut bmask = 0x0000_00FFu32;
    let mut amask = 0u32;
    let mut extra_masks = 0usize;
    if compression == BI_BITFIELDS {
        if header_size >= 52 {
            // BITMAPV2/V3/V4/V5 headers carry masks inside the header starting at offset 40.
            rmask = u32_at(40).ok_or("missing red mask")?;
            gmask = u32_at(44).ok_or("missing green mask")?;
            bmask = u32_at(48).ok_or("missing blue mask")?;
            if header_size >= 56 {
                amask = u32_at(52).unwrap_or(0);
            }
        } else {
            // BITMAPINFOHEADER (40 bytes) + BI_BITFIELDS always has exactly 3 DWORD masks (12 bytes).
            extra_masks = 12;
            let base = header_size;
            rmask = u32_at(base).ok_or("missing red mask")?;
            gmask = u32_at(base + 4).ok_or("missing green mask")?;
            bmask = u32_at(base + 8).ok_or("missing blue mask")?;
        }
        if rmask == 0 || gmask == 0 || bmask == 0 {
            return Err("invalid DIB channel masks".to_owned());
        }
    }

    let palette_bytes = (clr_used as usize)
        .checked_mul(4)
        .ok_or("DIB palette overflow")?;
    let offset = header_size
        .checked_add(extra_masks)
        .and_then(|value| value.checked_add(palette_bytes))
        .ok_or("DIB header overflow")?;
    let bytes_per_pixel = usize::from(bpp / 8);
    let stride = (width as usize)
        .checked_mul(bytes_per_pixel)
        .and_then(|value| value.checked_add(3))
        .map(|value| value & !3usize)
        .ok_or("DIB stride overflow")?;
    let pixel_bytes = stride
        .checked_mul(height as usize)
        .ok_or("DIB size overflow")?;
    let end = offset
        .checked_add(pixel_bytes)
        .ok_or("DIB offset overflow")?;
    if end > bytes.len() {
        return Err("truncated DIB pixel data".to_owned());
    }

    let mask_channel = |value: u32, mask: u32| -> u8 {
        if mask == 0 {
            return 255;
        }
        let shift = mask.trailing_zeros();
        let max = (mask >> shift) as u64;
        if max == 0 {
            return 0;
        }
        let raw = u64::from((value & mask) >> shift);
        ((raw * 255 + max / 2) / max) as u8
    };

    let mut out = vec![255u8; width as usize * height as usize * 4];
    let mut any_alpha = false;
    for y in 0..height as usize {
        let src_y = if top_down { y } else { height as usize - 1 - y };
        let row = &bytes
            [offset + src_y * stride..offset + src_y * stride + width as usize * bytes_per_pixel];
        for x in 0..width as usize {
            let (r, g, b, a) = if bpp == 32 {
                let px = &row[x * 4..x * 4 + 4];
                let value = u32::from_le_bytes([px[0], px[1], px[2], px[3]]);
                (
                    mask_channel(value, rmask),
                    mask_channel(value, gmask),
                    mask_channel(value, bmask),
                    if amask != 0 {
                        mask_channel(value, amask)
                    } else {
                        255
                    },
                )
            } else {
                (row[x * 3 + 2], row[x * 3 + 1], row[x * 3], 255)
            };
            if a != 0 {
                any_alpha = true;
            }
            let i = (y * width as usize + x) * 4;
            out[i] = r;
            out[i + 1] = g;
            out[i + 2] = b;
            out[i + 3] = a;
        }
    }
    // Many BI_RGB/V5 producers leave the alpha byte at zero; treat that as opaque.
    if amask != 0 && !any_alpha {
        for pixel in out.chunks_exact_mut(4) {
            pixel[3] = 255;
        }
    }
    Ok((width, height, out))
}

fn normalize_file_token_str(raw: &str) -> String {
    let mut path = raw.trim().replace('/', "\\");
    while path.len() > 3 && path.ends_with('\\') {
        path.pop();
    }
    if cfg!(windows) {
        path.to_ascii_lowercase()
    } else {
        path
    }
}

pub fn file_copy_token(paths: &[PathBuf]) -> Vec<String> {
    paths
        .iter()
        .map(|path| {
            let clean = super::shortcut::strip_extended_prefix(path);
            normalize_file_token_str(&clean.to_string_lossy())
        })
        .collect()
}

fn decode_ansi_path(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    // SAFETY: `bytes` is a live slice and the first call queries the required UTF-16 length.
    let Ok(len) = i32::try_from(bytes.len()) else {
        return String::new();
    };
    unsafe {
        let units = MultiByteToWideChar(CP_ACP, 0, bytes.as_ptr(), len, std::ptr::null_mut(), 0);
        if units <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; units as usize];
        let written = MultiByteToWideChar(CP_ACP, 0, bytes.as_ptr(), len, buf.as_mut_ptr(), units);
        if written <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..written as usize])
    }
}

/// Parse a raw `DROPFILES`/`CF_HDROP` payload (wide or ANSI path list) into paths.
fn parse_dropfiles(bytes: &[u8]) -> Vec<String> {
    if bytes.len() < 20 {
        return Vec::new();
    }
    let p_files = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let wide = i32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]) != 0;
    if p_files >= bytes.len() {
        return Vec::new();
    }
    let data = &bytes[p_files..];
    let mut paths = Vec::new();
    let mut offset = 0usize;
    if wide {
        loop {
            let mut units = Vec::new();
            let mut terminated = false;
            while offset + 2 <= data.len() {
                let unit = u16::from_le_bytes([data[offset], data[offset + 1]]);
                offset += 2;
                if unit == 0 {
                    terminated = true;
                    break;
                }
                units.push(unit);
            }
            if units.is_empty() {
                break;
            }
            paths.push(String::from_utf16_lossy(&units));
            if !terminated || offset >= data.len() {
                break;
            }
        }
    } else {
        loop {
            let start = offset;
            while offset < data.len() && data[offset] != 0 {
                offset += 1;
            }
            if offset == start {
                break;
            }
            let decoded = decode_ansi_path(&data[start..offset]);
            if !decoded.is_empty() {
                paths.push(decoded);
            }
            if offset >= data.len() {
                break;
            }
            offset += 1;
        }
    }
    paths
}

fn read_hdrop_open() -> Option<Vec<String>> {
    // SAFETY: clipboard is open; query only.
    if unsafe { IsClipboardFormatAvailable(CF_HDROP_U32) } == 0 {
        return None;
    }
    // SAFETY: caller holds the clipboard open; the returned handle is owned by the clipboard.
    let handle: HANDLE = unsafe { GetClipboardData(CF_HDROP_U32) };
    if handle.is_null() {
        return None;
    }
    let bytes = read_handle_bytes(handle as HGLOBAL, 512 * 1024)?;
    let raw_paths = parse_dropfiles(&bytes);
    let mut files = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for raw in raw_paths {
        if raw.trim().is_empty() {
            continue;
        }
        let clean = super::shortcut::strip_extended_prefix(Path::new(&raw));
        let display = clean.to_string_lossy().into_owned();
        let key = normalize_file_token_str(&display);
        if seen.insert(key) {
            files.push(display);
        }
        if files.len() >= MAX_FILES_CAPTURED {
            break;
        }
    }
    (!files.is_empty()).then_some(files)
}

enum RawCapture {
    Text(String),
    ImageCandidates(Vec<Vec<u8>>),
    Files(Vec<String>),
    Ignore,
}

/// Read an eligible capture. The clipboard is held open only while copying raw handles/data;
/// DIB conversion and owner-app version lookups happen after the lock is released.
pub fn read_clipboard_capture(denylist: &[String]) -> Result<Capture, String> {
    let (raw, owner_path) = {
        let _guard = open_clipboard()?;
        if owned_by_this_process() || clipboard_excluded() {
            (RawCapture::Ignore, None)
        } else {
            let owner_path = owner_image_path();
            let owner_stem = owner_path
                .as_ref()
                .and_then(|p| p.file_stem())
                .and_then(|s| s.to_str());
            if denylisted(owner_stem, denylist) {
                (RawCapture::Ignore, None)
            } else {
                let raw = if let Some(files) = read_hdrop_open() {
                    RawCapture::Files(files)
                } else if let Some(text) = read_unicode_text_open()? {
                    RawCapture::Text(text)
                } else {
                    let candidates = read_image_candidates_open();
                    if candidates.is_empty() {
                        RawCapture::Ignore
                    } else {
                        RawCapture::ImageCandidates(candidates)
                    }
                };
                (raw, owner_path)
            }
        }
    };
    let source_app = owner_path.as_deref().and_then(owner_app_display_for_path);
    match raw {
        RawCapture::Files(files) => Ok(Capture::Files { files, source_app }),
        RawCapture::Text(text) => Ok(Capture::Text { text, source_app }),
        RawCapture::ImageCandidates(candidates) => {
            for bytes in candidates {
                if let Ok((width, height, rgba)) = dib_to_rgba(&bytes) {
                    return Ok(Capture::Image {
                        width,
                        height,
                        rgba,
                        source_app,
                    });
                }
            }
            Ok(Capture::Ignore)
        }
        RawCapture::Ignore => Ok(Capture::Ignore),
    }
}

fn alloc_global(bytes: &[u8]) -> Option<HGLOBAL> {
    // SAFETY: GlobalAlloc returns an owned movable memory block or null.
    let hglobal: HGLOBAL = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)) };
    if hglobal.is_null() {
        return None;
    }
    // SAFETY: `hglobal` is an owned block large enough for `bytes`.
    unsafe {
        let ptr = GlobalLock(hglobal) as *mut u8;
        if ptr.is_null() {
            let _ = GlobalFree(hglobal);
            return None;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        let _ = GlobalUnlock(hglobal);
    }
    Some(hglobal)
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

/// Write plain text to the Windows clipboard with OS history/cloud exclusion formats set so
/// sensitive secrets (tokens, passwords) are not recorded by clipboard managers.
pub fn copy_text_concealed(text: &str) -> Result<(), String> {
    let units: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let mut text_bytes = Vec::with_capacity(units.len() * std::mem::size_of::<u16>());
    for unit in units {
        text_bytes.extend_from_slice(&unit.to_le_bytes());
    }
    let mut formats = vec![(CF_UNICODETEXT_U32, text_bytes)];
    let exclude_monitor = format_exclude_monitor();
    if exclude_monitor != 0 {
        formats.push((exclude_monitor, 0u32.to_le_bytes().to_vec()));
    }
    let include_history = format_include_history();
    if include_history != 0 {
        formats.push((include_history, 0u32.to_le_bytes().to_vec()));
    }
    let upload_cloud = format_upload_cloud();
    if upload_cloud != 0 {
        formats.push((upload_cloud, 0u32.to_le_bytes().to_vec()));
    }
    set_clipboard_formats(&formats)
}

/// Open the clipboard, empty it, and publish each `(format, bytes)` allocation.
fn set_clipboard_formats(formats: &[(u32, Vec<u8>)]) -> Result<(), String> {
    let _guard = open_clipboard()?;
    // SAFETY: clipboard is open on this thread.
    unsafe {
        if EmptyClipboard() == 0 {
            return Err("Windows refused to clear the clipboard".to_owned());
        }
    }
    let mut published = 0usize;
    let mut last_err = String::new();
    for (format, bytes) in formats {
        let Some(hglobal) = alloc_global(bytes) else {
            last_err = "out of memory while copying".to_owned();
            continue;
        };
        // SAFETY: hglobal is an owned block; on success the clipboard takes ownership.
        let ok = unsafe { !SetClipboardData(*format, hglobal).is_null() };
        if ok {
            published += 1;
        } else {
            last_err = "Windows rejected the clipboard data".to_owned();
            // SAFETY: ownership stayed with us on failure.
            unsafe {
                let _ = GlobalFree(hglobal);
            }
        }
    }
    if published > 0 {
        Ok(())
    } else {
        Err(if last_err.is_empty() {
            "the clipboard is busy".to_owned()
        } else {
            last_err
        })
    }
}

fn build_dibv5(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    const HEADER: usize = 124;
    let pixels = width as usize * height as usize * 4;
    let mut out = vec![0u8; HEADER + pixels];
    let put_u32 = |buf: &mut [u8], offset: usize, value: u32| {
        buf[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    };
    let put_i32 = |buf: &mut [u8], offset: usize, value: i32| {
        buf[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    };
    put_u32(&mut out, 0, HEADER as u32); // bV5Size
    put_i32(&mut out, 4, width as i32); // bV5Width
    put_i32(&mut out, 8, height as i32); // bV5Height (bottom-up)
    out[12..14].copy_from_slice(&1u16.to_le_bytes()); // bV5Planes
    out[14..16].copy_from_slice(&32u16.to_le_bytes()); // bV5BitCount
    put_u32(&mut out, 16, BI_BITFIELDS); // bV5Compression
    put_u32(&mut out, 20, pixels as u32); // bV5SizeImage
    put_i32(&mut out, 24, 2835); // bV5XPelsPerMeter
    put_i32(&mut out, 28, 2835); // bV5YPelsPerMeter
    put_u32(&mut out, 40, 0x00FF_0000); // bV5RedMask
    put_u32(&mut out, 44, 0x0000_FF00); // bV5GreenMask
    put_u32(&mut out, 48, 0x0000_00FF); // bV5BlueMask
    put_u32(&mut out, 52, 0xFF00_0000); // bV5AlphaMask
    put_u32(&mut out, 56, 0x7352_4742); // bV5CSType = LCS_sRGB ('sRGB')
    for y in 0..height as usize {
        let src_y = height as usize - 1 - y;
        for x in 0..width as usize {
            let s = (src_y * width as usize + x) * 4;
            let d = HEADER + (y * width as usize + x) * 4;
            out[d] = rgba[s + 2];
            out[d + 1] = rgba[s + 1];
            out[d + 2] = rgba[s];
            out[d + 3] = rgba[s + 3];
        }
    }
    out
}

/// Write a PNG image file back to the clipboard as CF_DIBV5 plus a PNG format for modern apps.
pub fn copy_image_file(path: &Path) -> Result<(), String> {
    let bytes =
        crate::secure_store::read_bytes_with_format(path, crate::secure_store::LegacyFormat::Png)
            .map_err(|err| format!("could not read {}: {err}", path.display()))?
            .ok_or_else(|| format!("{} no longer exists", path.display()))?;
    let (width, height, rgba) = icons::decode_png(&bytes)?;
    if width == 0 || height == 0 || width > MAX_IMAGE_DIMENSION || height > MAX_IMAGE_DIMENSION {
        return Err("image dimensions are out of range".to_owned());
    }
    if u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS {
        return Err("image is too large to copy".to_owned());
    }
    let dib = build_dibv5(width, height, &rgba);
    let mut formats: Vec<(u32, Vec<u8>)> = vec![(CF_DIBV5, dib)];
    let png_format = format_png();
    if png_format != 0 {
        formats.push((png_format, bytes));
    }
    set_clipboard_formats(&formats)
}

/// Build the `DROPFILES` + double-NUL-terminated UTF-16 path list used by `CF_HDROP`.
fn build_dropfiles(paths: &[PathBuf]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&20u32.to_le_bytes()); // pFiles offset
    bytes.extend_from_slice(&[0u8; 12]); // pt.x, pt.y, fNC
    bytes.extend_from_slice(&1i32.to_le_bytes()); // fWide = TRUE
    for path in paths {
        let clean = super::shortcut::strip_extended_prefix(path);
        for unit in clean.as_os_str().encode_wide() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        bytes.extend_from_slice(&0u16.to_le_bytes());
    }
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes
}

/// Put real files/folders on the clipboard as `CF_HDROP` (Explorer paste copies the actual files).
pub fn copy_files(paths: &[PathBuf]) -> Result<(), String> {
    if paths.is_empty() {
        return Err("no files selected".to_owned());
    }
    let mut clean_paths = Vec::with_capacity(paths.len());
    for path in paths {
        let clean = super::shortcut::strip_extended_prefix(path);
        if !clean.exists() {
            return Err(format!("{} no longer exists", clean.display()));
        }
        clean_paths.push(clean);
    }
    let bytes = build_dropfiles(&clean_paths);
    set_clipboard_formats(&[(CF_HDROP_U32, bytes)])
}

pub fn sequence_number() -> u32 {
    // SAFETY: pure query.
    unsafe { GetClipboardSequenceNumber() }
}

/// Kind of self-initiated clipboard write expected back on the next poll.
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

const SELF_COPY_TTL: Duration = Duration::from_secs(3);

struct ListenerShutdown {
    notify_hwnd: Arc<Mutex<Option<isize>>>,
}

impl Drop for ListenerShutdown {
    fn drop(&mut self) {
        let guard = self.notify_hwnd.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(raw_hwnd) = *guard {
            // SAFETY: `notify_hwnd` holds a live message-only HWND while the lock is held.
            unsafe {
                let _ = PostMessageW(raw_hwnd as HWND, WM_CLIPBOARD_SHUTDOWN, 0, 0);
            }
        }
    }
}

/// Handle to the background clipboard worker.
#[derive(Clone)]
pub struct ClipboardWorker {
    sender: Sender<ClipboardCommand>,
    notify_hwnd: Arc<Mutex<Option<isize>>>,
    _shutdown: Arc<ListenerShutdown>,
    /// Texts/images this app is about to put on the clipboard itself. Consumed by matching entry
    /// (with a short TTL) so our own copies are not re-recorded even if another copy races in.
    self_copies: Arc<std::sync::Mutex<Vec<PendingSelfCopy>>>,
}

impl ClipboardWorker {
    pub fn send(&self, command: ClipboardCommand) {
        let guard = self.notify_hwnd.lock().unwrap_or_else(|e| e.into_inner());
        let _ = self.sender.send(command);
        if let Some(raw_hwnd) = *guard {
            // SAFETY: `notify_hwnd` holds a live message-only HWND while the lock is held.
            unsafe {
                let _ = PostMessageW(raw_hwnd as HWND, WM_CLIPBOARD_COMMAND, 0, 0);
            }
        }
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

type SharedSelfCopies = Arc<std::sync::Mutex<Vec<PendingSelfCopy>>>;

fn consume_self_copy(
    self_copies: &std::sync::Mutex<Vec<PendingSelfCopy>>,
    kind: &SelfCopy,
) -> bool {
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

fn prune_expired_self_copies(self_copies: &std::sync::Mutex<Vec<PendingSelfCopy>>) {
    let mut guard = self_copies.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    guard.retain(|entry| now.duration_since(entry.at) <= SELF_COPY_TTL);
}

/// Spawn the clipboard capture thread. The caller owns the returned handle for the app lifetime;
/// dropping it closes the command channel and lets the worker exit.
pub fn spawn_worker(
    handle: AppHandle<AppState>,
    store: Arc<ClipboardStore>,
    paused: Arc<AtomicBool>,
    overlay_visible: Arc<AtomicBool>,
    path: Option<PathBuf>,
    denylist: Vec<String>,
) -> ClipboardWorker {
    let (sender, receiver) = mpsc::channel();
    let notify_hwnd: Arc<Mutex<Option<isize>>> = Arc::new(Mutex::new(None));
    let shutdown = Arc::new(ListenerShutdown {
        notify_hwnd: Arc::clone(&notify_hwnd),
    });
    let thread_notify_hwnd = Arc::clone(&notify_hwnd);
    let self_copies: SharedSelfCopies = Arc::new(std::sync::Mutex::new(Vec::new()));
    let thread_self_copies = Arc::clone(&self_copies);
    let spawned = thread::Builder::new()
        .name("runecall-clipboard".to_owned())
        .spawn(move || {
            worker_loop(
                receiver,
                thread_notify_hwnd,
                handle,
                thread_self_copies,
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
        notify_hwnd,
        _shutdown: shutdown,
        self_copies,
    }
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
    let png = icons::encode_png(width, height, rgba)?;
    if png.len() > MAX_IMAGE_PNG_BYTES {
        return Err("image is too large to store".to_owned());
    }
    // Content hash over dimensions + RGBA so identical screenshots dedupe.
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

unsafe extern "system" fn clipboard_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: delegates all window messages to the default Win32 procedure; queue-posted
    // clipboard, command, timer, and shutdown messages are handled directly in the message loop.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn ensure_listener_class() -> bool {
    static REGISTERED: OnceLock<bool> = OnceLock::new();
    *REGISTERED.get_or_init(|| {
        let class_name = wide("RunecallClipboardListener");
        // SAFETY: passing null retrieves the current executable's module handle.
        let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) };
        if hinstance.is_null() {
            return false;
        }
        let wc = WNDCLASSW {
            lpfnWndProc: Some(clipboard_wnd_proc),
            hInstance: hinstance,
            lpszClassName: class_name.as_ptr(),
            ..Default::default()
        };
        // SAFETY: `class_name` stays alive for the duration of `RegisterClassW`, and
        // `clipboard_wnd_proc` is a valid extern "system" window procedure.
        let atom = unsafe { RegisterClassW(&wc) };
        if atom != 0 {
            return true;
        }
        // SAFETY: reads the thread-local error code from the immediately preceding Win32 call.
        unsafe { GetLastError() == ERROR_CLASS_ALREADY_EXISTS }
    })
}

struct ListenerWindow {
    hwnd: HWND,
    notify_hwnd: Arc<Mutex<Option<isize>>>,
}

impl ListenerWindow {
    fn create(notify_hwnd: Arc<Mutex<Option<isize>>>) -> Option<Self> {
        if !ensure_listener_class() {
            return None;
        }
        let class_name = wide("RunecallClipboardListener");
        // SAFETY: passing null retrieves the current executable's module handle.
        let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) };
        if hinstance.is_null() {
            return None;
        }
        // SAFETY: creates a message-only window owned by this thread using the registered class.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                class_name.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                std::ptr::null_mut(),
                hinstance,
                std::ptr::null(),
            )
        };
        if hwnd.is_null() {
            return None;
        }
        // SAFETY: `hwnd` is a valid window owned by the current thread.
        if unsafe { AddClipboardFormatListener(hwnd) } == 0 {
            // SAFETY: clean up the window we just created on listener registration failure.
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            return None;
        }
        *notify_hwnd.lock().unwrap_or_else(|e| e.into_inner()) = Some(hwnd as isize);
        Some(Self { hwnd, notify_hwnd })
    }
}

impl Drop for ListenerWindow {
    fn drop(&mut self) {
        // Clear the shared handle before destroying the window so `PostMessageW` callers holding
        // `notify_hwnd` never target a destroyed or recycled HWND.
        *self.notify_hwnd.lock().unwrap_or_else(|e| e.into_inner()) = None;
        // SAFETY: `self.hwnd` was registered and created on this thread and is still alive.
        unsafe {
            let _ = KillTimer(self.hwnd, RETRY_TIMER_ID);
            let _ = RemoveClipboardFormatListener(self.hwnd);
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

fn drain_commands(
    receiver: &Receiver<ClipboardCommand>,
    store: &ClipboardStore,
    last_seq: &mut u32,
    path: &Option<PathBuf>,
    known_images: &mut std::collections::HashSet<String>,
    need_persist: &mut bool,
    saw_wake: &mut bool,
) -> bool {
    loop {
        match receiver.try_recv() {
            Ok(ClipboardCommand::Persist) => *need_persist = true,
            Ok(command) => handle_command(
                command,
                store,
                last_seq,
                path,
                known_images,
                need_persist,
                saw_wake,
            ),
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => return true,
        }
    }
}

/// Returns `true` when the worker should exit, or `false` to fall back to periodic polling
/// (for example if arming the retry timer via `SetTimer` fails).
#[allow(clippy::too_many_arguments)]
fn run_event_loop(
    listener: &ListenerWindow,
    receiver: &Receiver<ClipboardCommand>,
    store: &ClipboardStore,
    paused: &AtomicBool,
    handle: &AppHandle<AppState>,
    self_copies: &SharedSelfCopies,
    path: &Option<PathBuf>,
    images_dir: Option<&Path>,
    denylist: &[String],
    last_seq: &mut u32,
    known_images: &mut std::collections::HashSet<String>,
    cleanup_pending: &mut bool,
) -> bool {
    let mut need_persist = false;
    let mut saw_wake = false;
    let disconnected = drain_commands(
        receiver,
        store,
        last_seq,
        path,
        known_images,
        &mut need_persist,
        &mut saw_wake,
    );
    if need_persist {
        persist(store, path.as_ref(), known_images, cleanup_pending);
    }
    if disconnected {
        return true;
    }

    let mut retry_count: u32 = 0;
    let mut retry_armed = false;
    // Catch any clipboard update that arrived between snapshotting `last_seq` and
    // `AddClipboardFormatListener` returning.
    if poll_clipboard(
        store,
        paused,
        handle,
        self_copies,
        path,
        images_dir,
        denylist,
        last_seq,
        known_images,
        cleanup_pending,
    ) {
        let delay = event_retry_delay_ms(retry_count);
        retry_count = retry_count.saturating_add(1);
        // SAFETY: `listener.hwnd` is valid and owned by this thread.
        if unsafe { SetTimer(listener.hwnd, RETRY_TIMER_ID, delay, None) } == 0 {
            return false;
        }
        retry_armed = true;
    }

    let mut msg = MSG::default();
    loop {
        // SAFETY: `msg` is a valid out-pointer; `null_mut()` reads messages for this thread.
        let status = unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) };
        if status <= 0 {
            let mut flush_persist = false;
            let mut ignored_wake = false;
            let _ = drain_commands(
                receiver,
                store,
                last_seq,
                path,
                known_images,
                &mut flush_persist,
                &mut ignored_wake,
            );
            if flush_persist {
                persist(store, path.as_ref(), known_images, cleanup_pending);
            }
            return true;
        }
        let mut should_poll = false;
        let mut should_shutdown = false;
        match msg.message {
            WM_CLIPBOARD_SHUTDOWN => {
                should_shutdown = true;
            }
            WM_CLIPBOARD_COMMAND => {}
            WM_CLIPBOARDUPDATE => {
                retry_count = 0;
                should_poll = true;
            }
            WM_TIMER if msg.wParam == RETRY_TIMER_ID => {
                if retry_armed {
                    // SAFETY: `listener.hwnd` is valid and owned by this thread.
                    unsafe {
                        let _ = KillTimer(listener.hwnd, RETRY_TIMER_ID);
                    }
                    retry_armed = false;
                }
                should_poll = true;
            }
            _ => {
                // SAFETY: standard dispatch for any other thread/system message.
                unsafe {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                continue;
            }
        }
        let mut need_persist = false;
        let mut saw_wake = false;
        let disconnected = drain_commands(
            receiver,
            store,
            last_seq,
            path,
            known_images,
            &mut need_persist,
            &mut saw_wake,
        );
        if need_persist {
            persist(store, path.as_ref(), known_images, cleanup_pending);
        }
        if should_shutdown || disconnected {
            return true;
        }
        if should_poll {
            let needs_retry = poll_clipboard(
                store,
                paused,
                handle,
                self_copies,
                path,
                images_dir,
                denylist,
                last_seq,
                known_images,
                cleanup_pending,
            );
            if needs_retry {
                let delay = event_retry_delay_ms(retry_count);
                retry_count = retry_count.saturating_add(1);
                if retry_armed {
                    // SAFETY: `listener.hwnd` is valid and owned by this thread.
                    unsafe {
                        let _ = KillTimer(listener.hwnd, RETRY_TIMER_ID);
                    }
                }
                // SAFETY: `listener.hwnd` is valid and owned by this thread.
                if unsafe { SetTimer(listener.hwnd, RETRY_TIMER_ID, delay, None) } == 0 {
                    return false;
                }
                retry_armed = true;
            } else {
                retry_count = 0;
                if retry_armed {
                    // SAFETY: `listener.hwnd` is valid and owned by this thread.
                    unsafe {
                        let _ = KillTimer(listener.hwnd, RETRY_TIMER_ID);
                    }
                    retry_armed = false;
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn worker_loop(
    receiver: Receiver<ClipboardCommand>,
    notify_hwnd: Arc<Mutex<Option<isize>>>,
    handle: AppHandle<AppState>,
    self_copies: SharedSelfCopies,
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

    // Snapshot sequence before listener registration so changes between the snapshot and
    // `AddClipboardFormatListener` returning are caught by the initial poll in `run_event_loop`.
    let mut last_seq = sequence_number();
    if let Some(listener) = ListenerWindow::create(notify_hwnd)
        && run_event_loop(
            &listener,
            &receiver,
            &store,
            &paused,
            &handle,
            &self_copies,
            &path,
            images_dir.as_deref(),
            &denylist,
            &mut last_seq,
            &mut known_images,
            &mut cleanup_pending,
        )
    {
        return;
    }

    let mut last_poll = Instant::now();

    loop {
        let poll_interval = if overlay_visible.load(Ordering::Acquire) {
            POLL_INTERVAL
        } else {
            HIDDEN_POLL_INTERVAL
        };
        let wait = poll_interval.saturating_sub(last_poll.elapsed());
        let mut need_persist = false;
        let mut saw_wake = false;
        match receiver.recv_timeout(wait) {
            Ok(ClipboardCommand::Persist) => need_persist = true,
            Ok(command) => handle_command(
                command,
                &store,
                &mut last_seq,
                &path,
                &mut known_images,
                &mut need_persist,
                &mut saw_wake,
            ),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        // Always drain queued commands (especially Resume) before polling so paused copies are
        // never backfilled, and coalesce burst Persist requests into one write.
        let disconnected = drain_commands(
            &receiver,
            &store,
            &mut last_seq,
            &path,
            &mut known_images,
            &mut need_persist,
            &mut saw_wake,
        );
        if need_persist {
            persist(
                &store,
                path.as_ref(),
                &mut known_images,
                &mut cleanup_pending,
            );
        }
        if disconnected {
            break;
        }
        let poll_interval = if overlay_visible.load(Ordering::Acquire) {
            POLL_INTERVAL
        } else {
            HIDDEN_POLL_INTERVAL
        };
        if saw_wake || last_poll.elapsed() >= poll_interval {
            last_poll = Instant::now();
            let _ = poll_clipboard(
                &store,
                &paused,
                &handle,
                &self_copies,
                &path,
                images_dir.as_deref(),
                &denylist,
                &mut last_seq,
                &mut known_images,
                &mut cleanup_pending,
            );
        }
    }
}

fn handle_command(
    command: ClipboardCommand,
    store: &ClipboardStore,
    last_seq: &mut u32,
    path: &Option<PathBuf>,
    _known_images: &mut std::collections::HashSet<String>,
    need_persist: &mut bool,
    saw_wake: &mut bool,
) {
    match command {
        ClipboardCommand::Persist => *need_persist = true,
        ClipboardCommand::Resume => {
            // Never backfill copies made while paused: resync to the current sequence first.
            *last_seq = sequence_number();
            *need_persist = true;
        }
        ClipboardCommand::Wake => {
            let _ = (store, path);
            *saw_wake = true;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn poll_clipboard(
    store: &ClipboardStore,
    paused: &AtomicBool,
    handle: &AppHandle<AppState>,
    self_copies: &SharedSelfCopies,
    path: &Option<PathBuf>,
    images_dir: Option<&Path>,
    denylist: &[String],
    last_seq: &mut u32,
    known_images: &mut std::collections::HashSet<String>,
    cleanup_pending: &mut bool,
) -> bool {
    let seq = sequence_number();
    if paused.load(Ordering::Acquire) {
        // Follow the clipboard while paused so resuming never backfills old copies.
        *last_seq = seq;
        prune_expired_self_copies(self_copies);
        return false;
    }
    if seq == 0 || seq == *last_seq {
        return false;
    }
    match read_clipboard_capture(denylist) {
        Ok(Capture::Text { text, source_app }) => {
            if sequence_number() != seq {
                // Clipboard changed mid-read; retry on the next poll/timer tick.
                return true;
            }
            *last_seq = seq;
            if consume_self_copy(self_copies, &SelfCopy::Text(text.clone())) {
                return false;
            }
            let now = now_unix();
            let millis = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0);
            let outcome = store.upsert_with_source(new_clip_id(millis), text, now, source_app);
            if matches!(outcome, UpsertOutcome::Added(_) | UpsertOutcome::Deduped(_)) {
                persist(store, path.as_ref(), known_images, cleanup_pending);
                notify_changed(handle);
            }
            false
        }
        Ok(Capture::Image {
            width,
            height,
            rgba,
            source_app,
        }) => {
            if sequence_number() != seq {
                return true;
            }
            *last_seq = seq;
            if consume_self_copy(self_copies, &SelfCopy::Image) {
                return false;
            }
            let Some(dir) = images_dir else {
                return false;
            };
            match store_image_capture(store, dir, width, height, &rgba, source_app) {
                Ok(UpsertOutcome::Added(_) | UpsertOutcome::Deduped(_)) => {
                    persist(store, path.as_ref(), known_images, cleanup_pending);
                    notify_changed(handle);
                }
                Ok(_) => {}
                Err(err) => eprintln!("runecall: clipboard image: {err}"),
            }
            false
        }
        Ok(Capture::Files { files, source_app }) => {
            if sequence_number() != seq {
                return true;
            }
            *last_seq = seq;
            let token = files
                .iter()
                .map(|path| normalize_file_token_str(path))
                .collect();
            if consume_self_copy(self_copies, &SelfCopy::Files(token)) {
                return false;
            }
            let now = now_unix();
            let millis = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0);
            let outcome =
                store.upsert_files_with_source(new_clip_id(millis), files, now, source_app);
            if matches!(outcome, UpsertOutcome::Added(_) | UpsertOutcome::Deduped(_)) {
                persist(store, path.as_ref(), known_images, cleanup_pending);
                notify_changed(handle);
            }
            false
        }
        Ok(Capture::Ignore) => {
            // Self-owned copies, excluded formats, denylisted apps, and unsupported formats still
            // advance the sequence so we don't reread the same clipboard forever.
            *last_seq = seq;
            prune_expired_self_copies(self_copies);
            false
        }
        Err(_) => {
            // Clipboard was busy even after retries; keep `last_seq` so the next poll/timer retries.
            true
        }
    }
}

fn notify_changed(handle: &AppHandle<AppState>) {
    handle.update(|s: &mut AppState, _tx: &mut Tx| s.on_clipboard_changed());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_retry_delay_backs_off_without_giving_up() {
        assert_eq!(event_retry_delay_ms(0), RETRY_TIMER_MS);
        assert_eq!(event_retry_delay_ms(4), RETRY_TIMER_MS);
        assert_eq!(event_retry_delay_ms(5), RETRY_TIMER_SLOW_MS);
        assert_eq!(event_retry_delay_ms(9), RETRY_TIMER_SLOW_MS);
        assert_eq!(event_retry_delay_ms(10), RETRY_TIMER_MAX_MS);
        assert_eq!(event_retry_delay_ms(100), RETRY_TIMER_MAX_MS);
    }

    #[test]
    fn privacy_markers_and_denylist_are_enforced() {
        assert!(!excluded_by_markers(&PrivacyMarkers::default()));
        assert!(excluded_by_markers(&PrivacyMarkers {
            exclude_monitor: true,
            ..Default::default()
        }));
        assert!(excluded_by_markers(&PrivacyMarkers {
            viewer_ignore: true,
            ..Default::default()
        }));
        assert!(excluded_by_markers(&PrivacyMarkers {
            include_history: Some(0),
            ..Default::default()
        }));
        assert!(!excluded_by_markers(&PrivacyMarkers {
            include_history: Some(1),
            upload_cloud: Some(1),
            ..Default::default()
        }));
        assert!(excluded_by_markers(&PrivacyMarkers {
            upload_cloud: Some(0),
            ..Default::default()
        }));

        let list = vec!["KeePassXC".to_owned(), "1password.exe".to_owned()];
        assert!(denylisted(Some("keepassxc"), &list));
        assert!(denylisted(Some("KeePassXC.exe"), &list));
        assert!(denylisted(Some("1Password"), &list));
        assert!(!denylisted(Some("notepad"), &list));
        assert!(!denylisted(None, &list));
        assert_eq!(normalize_process("\"Bitwarden.exe\""), "bitwarden");
    }

    #[test]
    fn dib_rgb_32bpp_converts_both_orientations_to_rgba() {
        // 2x2 bottom-up 32bpp BI_RGB: bottom row blue/green, top row red/white.
        let mut dib = vec![0u8; 40 + 16];
        dib[0..4].copy_from_slice(&40u32.to_le_bytes());
        dib[4..8].copy_from_slice(&2i32.to_le_bytes());
        dib[8..12].copy_from_slice(&2i32.to_le_bytes());
        dib[12..14].copy_from_slice(&1u16.to_le_bytes());
        dib[14..16].copy_from_slice(&32u16.to_le_bytes());
        // BGRA pixels bottom-up.
        let pixels = [
            [255, 0, 0, 0],
            [0, 255, 0, 0],
            [0, 0, 255, 0],
            [255, 255, 255, 0],
        ];
        for (i, p) in pixels.iter().enumerate() {
            dib[40 + i * 4..40 + i * 4 + 4].copy_from_slice(p);
        }
        let (w, h, rgba) = dib_to_rgba(&dib).unwrap();
        assert_eq!((w, h), (2, 2));
        // Top row first: red then white; alpha was all zero without an alpha mask -> opaque.
        assert_eq!(&rgba[0..4], &[255, 0, 0, 255]);
        assert_eq!(&rgba[4..8], &[255, 255, 255, 255]);
        assert_eq!(&rgba[8..12], &[0, 0, 255, 255]);
        assert_eq!(&rgba[12..16], &[0, 255, 0, 255]);

        // Negative height means top-down: memory row 0 (blue, green) is the top row.
        let mut top_down = dib.clone();
        top_down[8..12].copy_from_slice(&(-2i32).to_le_bytes());
        let (_, _, rgba_td) = dib_to_rgba(&top_down).unwrap();
        assert_eq!(&rgba_td[0..4], &[0, 0, 255, 255]);
        assert_eq!(&rgba_td[4..8], &[0, 255, 0, 255]);
        assert_eq!(&rgba_td[8..12], &[255, 0, 0, 255]);
        assert_eq!(&rgba_td[12..16], &[255, 255, 255, 255]);
    }

    #[test]
    fn dib_24bpp_and_bitfields_respect_row_stride_and_alpha() {
        // 1x2 24bpp: stride is 4 bytes per row (3 pixel bytes + 1 pad).
        let mut dib = vec![0u8; 40 + 8];
        dib[0..4].copy_from_slice(&40u32.to_le_bytes());
        dib[4..8].copy_from_slice(&1i32.to_le_bytes());
        dib[8..12].copy_from_slice(&2i32.to_le_bytes());
        dib[12..14].copy_from_slice(&1u16.to_le_bytes());
        dib[14..16].copy_from_slice(&24u16.to_le_bytes());
        // bottom row BGR (0,0,255)=red; top row (255,0,0)=blue.
        dib[40..43].copy_from_slice(&[0, 0, 255]);
        dib[44..47].copy_from_slice(&[255, 0, 0]);
        let (w, h, rgba) = dib_to_rgba(&dib).unwrap();
        assert_eq!((w, h), (1, 2));
        assert_eq!(&rgba[0..4], &[0, 0, 255, 255]);
        assert_eq!(&rgba[4..8], &[255, 0, 0, 255]);

        // 40-byte BITMAPINFOHEADER + BI_BITFIELDS has exactly 3 DWORD masks (12 bytes), 32bpp.
        let mut bf40 = vec![0u8; 40 + 12 + 4];
        bf40[0..4].copy_from_slice(&40u32.to_le_bytes());
        bf40[4..8].copy_from_slice(&1i32.to_le_bytes());
        bf40[8..12].copy_from_slice(&(-1i32).to_le_bytes());
        bf40[12..14].copy_from_slice(&1u16.to_le_bytes());
        bf40[14..16].copy_from_slice(&32u16.to_le_bytes());
        bf40[16..20].copy_from_slice(&BI_BITFIELDS.to_le_bytes());
        bf40[40..44].copy_from_slice(&0x00FF_0000u32.to_le_bytes());
        bf40[44..48].copy_from_slice(&0x0000_FF00u32.to_le_bytes());
        bf40[48..52].copy_from_slice(&0x0000_00FFu32.to_le_bytes());
        bf40[52..56].copy_from_slice(&[10, 20, 30, 0]); // B,G,R,X
        let (_, _, rgba) = dib_to_rgba(&bf40).unwrap();
        assert_eq!(&rgba[0..4], &[30, 20, 10, 255]);

        // 56-byte BITMAPV3INFOHEADER + BI_BITFIELDS carries 4 masks inside the header, alpha preserved.
        let mut bf = vec![0u8; 56 + 4];
        bf[0..4].copy_from_slice(&56u32.to_le_bytes());
        bf[4..8].copy_from_slice(&1i32.to_le_bytes());
        bf[8..12].copy_from_slice(&(-1i32).to_le_bytes());
        bf[12..14].copy_from_slice(&1u16.to_le_bytes());
        bf[14..16].copy_from_slice(&32u16.to_le_bytes());
        bf[16..20].copy_from_slice(&BI_BITFIELDS.to_le_bytes());
        bf[40..44].copy_from_slice(&0x00FF_0000u32.to_le_bytes());
        bf[44..48].copy_from_slice(&0x0000_FF00u32.to_le_bytes());
        bf[48..52].copy_from_slice(&0x0000_00FFu32.to_le_bytes());
        bf[52..56].copy_from_slice(&0xFF00_0000u32.to_le_bytes());
        bf[56..60].copy_from_slice(&[10, 20, 30, 128]); // B,G,R,A
        let (_, _, rgba) = dib_to_rgba(&bf).unwrap();
        assert_eq!(&rgba[0..4], &[30, 20, 10, 128]);

        // 124-byte BITMAPV5HEADER + BI_RGB with zero masks must decode RGB, never pure white.
        let mut v5 = vec![0u8; 124 + 4];
        v5[0..4].copy_from_slice(&124u32.to_le_bytes());
        v5[4..8].copy_from_slice(&1i32.to_le_bytes());
        v5[8..12].copy_from_slice(&(-1i32).to_le_bytes());
        v5[12..14].copy_from_slice(&1u16.to_le_bytes());
        v5[14..16].copy_from_slice(&32u16.to_le_bytes());
        v5[16..20].copy_from_slice(&BI_RGB.to_le_bytes());
        v5[124..128].copy_from_slice(&[10, 20, 30, 255]); // B,G,R,A
        let (_, _, rgba) = dib_to_rgba(&v5).unwrap();
        assert_eq!(&rgba[0..4], &[30, 20, 10, 255]);

        // Truncated/bogus DIBs fail cleanly.
        assert!(dib_to_rgba(&[0u8; 12]).is_err());
        let mut bad = bf.clone();
        bad.truncate(50);
        assert!(dib_to_rgba(&bad).is_err());
    }

    #[test]
    fn build_dibv5_roundtrips_through_dib_decoder() {
        let rgba = vec![
            255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 255, 10, 20, 30, 40,
        ];
        let dib = build_dibv5(2, 2, &rgba);
        let (w, h, decoded) = dib_to_rgba(&dib).unwrap();
        assert_eq!((w, h), (2, 2));
        assert_eq!(decoded, rgba);
    }

    #[test]
    fn dropfiles_layout_encodes_utf16_double_nul_paths() {
        let bytes = build_dropfiles(&[
            PathBuf::from(r"C:\a.txt"),
            PathBuf::from("C:/b c"),
            PathBuf::from(r"\\?\D:\d.txt"),
        ]);
        assert_eq!(&bytes[0..4], &20u32.to_le_bytes());
        assert_eq!(&bytes[16..20], &1i32.to_le_bytes());
        let units: Vec<u16> = bytes[20..]
            .chunks_exact(2)
            .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
            .collect();
        let end = units
            .windows(2)
            .position(|pair| pair == [0, 0])
            .expect("double NUL terminator");
        let text = String::from_utf16(&units[..end]).unwrap();
        assert_eq!(text, "C:\\a.txt\0C:\\b c\0D:\\d.txt");
        assert!(copy_files(&[]).is_err());
        let dir = tempfile::tempdir().unwrap();
        let err = copy_files(&[dir.path().join("missing.txt")]).unwrap_err();
        assert!(err.contains("no longer exists"), "err: {err}");
    }

    #[test]
    fn dropfiles_payload_parses_wide_and_ansi_path_lists() {
        let wide = build_dropfiles(&[PathBuf::from(r"C:\a.txt"), PathBuf::from(r"C:\b c")]);
        assert_eq!(
            parse_dropfiles(&wide),
            vec![r"C:\a.txt".to_owned(), r"C:\b c".to_owned()]
        );

        let mut ansi = vec![0u8; 20];
        ansi[0..4].copy_from_slice(&20u32.to_le_bytes());
        ansi[16..20].copy_from_slice(&0i32.to_le_bytes());
        ansi.extend_from_slice(b"C:\\one.txt\0C:\\two.txt\0\0");
        assert_eq!(
            parse_dropfiles(&ansi),
            vec![r"C:\one.txt".to_owned(), r"C:\two.txt".to_owned()]
        );
        assert!(parse_dropfiles(b"short").is_empty());
    }

    #[test]
    fn file_copy_token_normalizes_paths_and_self_copy_is_consumed() {
        let token = file_copy_token(&[PathBuf::from(r"C:\Temp\File.txt")]);
        assert_eq!(token, vec![r"c:\temp\file.txt".to_owned()]);
        let self_copies = std::sync::Mutex::new(Vec::new());
        {
            let mut guard = self_copies.lock().unwrap();
            guard.push(PendingSelfCopy {
                kind: SelfCopy::Files(token.clone()),
                at: Instant::now(),
            });
        }
        let captured = [r"C:\temp\file.txt".to_owned()];
        let captured_token: Vec<String> = captured
            .iter()
            .map(|path| normalize_file_token_str(path))
            .collect();
        assert!(consume_self_copy(
            &self_copies,
            &SelfCopy::Files(captured_token.clone())
        ));
        assert!(!consume_self_copy(
            &self_copies,
            &SelfCopy::Files(captured_token)
        ));
    }

    #[test]
    fn copy_image_file_reports_missing_files_and_validates_bytes() {
        let dir = tempfile::tempdir().unwrap();
        assert!(copy_image_file(&dir.path().join("missing.png")).is_err());
        let bad = dir.path().join("bad.png");
        std::fs::write(&bad, b"not a png").unwrap();
        assert!(copy_image_file(&bad).is_err());
    }

    #[test]
    fn image_capture_is_stored_as_content_addressed_png_and_dedupes() {
        let dir = tempfile::tempdir().unwrap();
        let images = dir.path().join("clipboard-images");
        let store = ClipboardStore::new(Vec::new());
        let rgba = vec![255u8, 0, 0, 255, 0, 255, 0, 255];
        let first = store_image_capture(&store, &images, 2, 1, &rgba, None).unwrap();
        let second = store_image_capture(&store, &images, 2, 1, &rgba, None).unwrap();
        assert!(matches!(first, UpsertOutcome::Added(_)));
        assert!(matches!(second, UpsertOutcome::Deduped(_)));
        assert_eq!(store.len(), 1);
        let entries = store.read().entries.clone();
        let file = entries[0].image_file.clone().unwrap();
        assert!(file.starts_with("img-") && file.ends_with(".png"));
        let stored = std::fs::read(images.join(&file)).unwrap();
        assert!(crate::secure_store::is_encrypted(&stored));
        let png = crate::secure_store::decrypt_bytes(&stored).unwrap();
        let (w, h, decoded) = icons::decode_png(&png).unwrap();
        assert_eq!((w, h), (2, 1));
        assert_eq!(decoded, rgba);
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

        let different = icons::encode_png(2, 1, &[0, 0, 255, 255, 255, 255, 255, 255]).unwrap();
        assert_rejected(&different);

        let matching = icons::encode_png(2, 1, &rgba).unwrap();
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
}
