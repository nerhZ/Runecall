//! Read human-friendly executable names from Windows version resources.

#![allow(unsafe_code)]
#![allow(clippy::chunks_exact_to_as_chunks)]

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain(std::iter::once(0)).collect()
}

/// Query a version-resource string and return it as a clean one-line UTF-8 string.
fn query_string(block: &[u8], subblock: &str) -> Option<String> {
    // SAFETY: `block` is a validated version resource buffer that outlives the query; `subblock`
    // is NUL-terminated UTF-16; the returned pointer is only read until a bounded NUL.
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
        let units = ptr as *const u16;
        let max = (len as usize).min(2048);
        let mut end = 0usize;
        while end < max && *units.add(end) != 0 {
            end += 1;
        }
        if end == 0 {
            return None;
        }
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(units, end));
        let cleaned = text.split_whitespace().collect::<Vec<_>>().join(" ");
        (!cleaned.is_empty()).then_some(cleaned)
    }
}

fn translations(block: &[u8]) -> Vec<(u16, u16)> {
    let mut out = Vec::new();
    // SAFETY: `block` is a live version resource; translation data is an array of LANGID/
    // codepage pairs; the reported byte length is bounds-checked against a sane maximum.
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
            let bytes = std::slice::from_raw_parts(ptr as *const u8, (len as usize) & !1);
            for pair in bytes.chunks_exact(4) {
                let lang = u16::from_le_bytes([pair[0], pair[1]]);
                let codepage = u16::from_le_bytes([pair[2], pair[3]]);
                out.push((lang, codepage));
            }
        }
    }
    if out.is_empty() {
        // Common English/Unicode translations for binaries without a translation table.
        out.extend([(0x0409, 0x04b0), (0x0409, 0x04e4), (0x0409, 0x0000)]);
    }
    out
}

/// Resolve `FileDescription`, then `ProductName`, from an executable's version resource.
pub fn file_description(path: &Path) -> Option<String> {
    if path.as_os_str().is_empty() || !path.is_file() {
        return None;
    }
    let wide_path = wide(path.as_os_str());
    // SAFETY: version APIs accept a NUL-terminated UTF-16 path; the size is checked before
    // allocating the buffer used by GetFileVersionInfoW.
    unsafe {
        let size = GetFileVersionInfoSizeW(wide_path.as_ptr(), std::ptr::null_mut());
        if size == 0 || size > 8 * 1024 * 1024 {
            return None;
        }
        let mut block = vec![0u8; size as usize];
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
