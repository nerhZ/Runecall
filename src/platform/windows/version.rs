//! Read human-friendly executable names from Windows version resources.

#![allow(unsafe_code)]
#![allow(clippy::chunks_exact_to_as_chunks)]

use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain(std::iter::once(0)).collect()
}

/// Query a version-resource string and return it as a clean one-line UTF-8 string.
fn query_string(block: &[u32], subblock: &str) -> Option<String> {
    let block_start = block.as_ptr() as usize;
    let block_end = block_start.checked_add(std::mem::size_of_val(block))?;
    // SAFETY: `block` is a 4-byte aligned version resource buffer that outlives the query;
    // `subblock` is NUL-terminated UTF-16; returned pointers are bounds-checked against `block`
    // and read unaligned.
    unsafe {
        let sub = wide(OsStr::new(subblock));
        let mut ptr: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut len: u32 = 0;
        if VerQueryValueW(
            block.as_ptr() as *const core::ffi::c_void,
            sub.as_ptr(),
            &mut ptr,
            &mut len,
        ) == 0
            || ptr.is_null()
            || len == 0
        {
            return None;
        }
        let start = ptr as usize;
        let max_units = (len as usize).min(2048);
        let byte_len = max_units.checked_mul(2)?;
        if start < block_start || start >= block_end {
            return None;
        }
        let available_units = (block_end - start).min(byte_len) / 2;
        let units_ptr = ptr as *const u16;
        let mut units = Vec::with_capacity(available_units.min(128));
        for i in 0..available_units {
            let unit = std::ptr::read_unaligned(units_ptr.add(i));
            if unit == 0 {
                break;
            }
            units.push(unit);
        }
        if units.is_empty() {
            return None;
        }
        let text = String::from_utf16_lossy(&units);
        let cleaned = text.split_whitespace().collect::<Vec<_>>().join(" ");
        (!cleaned.is_empty()).then_some(cleaned)
    }
}

fn translations(block: &[u32]) -> Vec<(u16, u16)> {
    let mut out = Vec::new();
    let block_start = block.as_ptr() as usize;
    let block_end = block_start.saturating_add(std::mem::size_of_val(block));
    // SAFETY: `block` is a live 4-byte aligned version resource; translation data is bounds-checked
    // against `block` and read byte-wise.
    unsafe {
        let sub = wide(OsStr::new(r"\VarFileInfo\Translation"));
        let mut ptr: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut len: u32 = 0;
        if VerQueryValueW(
            block.as_ptr() as *const core::ffi::c_void,
            sub.as_ptr(),
            &mut ptr,
            &mut len,
        ) != 0
            && !ptr.is_null()
            && (4..=4096).contains(&len)
        {
            let start = ptr as usize;
            let byte_len = (len as usize) & !1;
            if start >= block_start && start.saturating_add(byte_len) <= block_end {
                let bytes = std::slice::from_raw_parts(ptr as *const u8, byte_len);
                for pair in bytes.chunks_exact(4) {
                    let lang = u16::from_le_bytes([pair[0], pair[1]]);
                    let codepage = u16::from_le_bytes([pair[2], pair[3]]);
                    out.push((lang, codepage));
                }
            }
        }
    }
    if out.is_empty() {
        // Common English/Unicode translations for binaries without a translation table.
        out.extend([(0x0409, 0x04b0), (0x0409, 0x04e4), (0x0409, 0x0000)]);
    }
    out
}

static FILE_DESCRIPTION_CACHE: OnceLock<Mutex<HashMap<PathBuf, String>>> = OnceLock::new();

/// Resolve `FileDescription`, then `ProductName`, from an executable's version resource.
/// Positive results are cached in memory because window enumeration asks for the same
/// executables on every summon; misses re-probe so transient failures and newly installed apps
/// recover without a restart.
pub fn file_description(path: &Path) -> Option<String> {
    let cache = FILE_DESCRIPTION_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(cached) = cache
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .get(path)
    {
        return Some(cached.clone());
    }
    let resolved = file_description_uncached(path)?;
    let mut guard = cache.lock().unwrap_or_else(|err| err.into_inner());
    if guard.len() >= 512 {
        guard.clear();
    }
    guard.insert(path.to_path_buf(), resolved.clone());
    Some(resolved)
}

/// Drop cached executable descriptions (for example when the Start Menu catalog is reloaded).
pub fn clear_file_description_cache() {
    if let Some(cache) = FILE_DESCRIPTION_CACHE.get() {
        cache.lock().unwrap_or_else(|err| err.into_inner()).clear();
    }
}

fn file_description_uncached(path: &Path) -> Option<String> {
    if path.as_os_str().is_empty() || !path.is_file() {
        return None;
    }
    let wide_path = wide(path.as_os_str());
    // SAFETY: version APIs accept a NUL-terminated UTF-16 path; the buffer is 4-byte aligned and
    // sized from GetFileVersionInfoSizeW.
    unsafe {
        let size = GetFileVersionInfoSizeW(wide_path.as_ptr(), std::ptr::null_mut());
        if size == 0 || size > 8 * 1024 * 1024 {
            return None;
        }
        let words = (size as usize).div_ceil(4);
        let mut block = vec![0u32; words];
        if GetFileVersionInfoW(
            wide_path.as_ptr(),
            0,
            size,
            block.as_mut_ptr() as *mut core::ffi::c_void,
        ) == 0
        {
            return None;
        }
        let langs = translations(&block);
        for (lang, codepage) in &langs {
            for key in ["FileDescription", "ProductName"] {
                let sub = format!(r"\StringFileInfo\{lang:04X}{codepage:04X}\{key}");
                if let Some(value) = query_string(&block, &sub) {
                    return Some(value);
                }
            }
        }
        None
    }
}

/// Turn a process image stem into a readable fallback label when no version resource exists.
pub fn humanize_process_stem(stem: &str) -> String {
    let trimmed = stem.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.contains(['-', '_']) {
        trimmed
            .split(['-', '_'])
            .filter(|part| !part.is_empty())
            .map(|part| {
                let mut chars = part.chars();
                match chars.next() {
                    Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    } else if trimmed.chars().all(|c| !c.is_uppercase()) {
        let mut chars = trimmed.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            None => String::new(),
        }
    } else {
        trimmed.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn humanizes_common_process_stems() {
        assert_eq!(humanize_process_stem("zen"), "Zen");
        assert_eq!(
            humanize_process_stem("opencode-desktop"),
            "Opencode Desktop"
        );
        assert_eq!(humanize_process_stem("my_tool"), "My Tool");
        assert_eq!(humanize_process_stem("SomeCustomApp"), "SomeCustomApp");
        assert_eq!(humanize_process_stem(""), "");
    }

    #[test]
    fn reads_version_strings_from_a_system_binary() {
        // explorer.exe has a FileDescription on supported Windows versions; if a stripped test
        // image lacks one, the call still returns None cleanly.
        let explorer = Path::new(r"C:\Windows\explorer.exe");
        if explorer.is_file()
            && let Some(description) = file_description(explorer)
        {
            assert!(!description.is_empty());
            assert!(!description.contains('\n'));
        }
        assert!(file_description(Path::new(r"C:\definitely\missing\rune-test.exe")).is_none());
    }
}
