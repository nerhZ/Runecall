//! Read Windows reparse-point tags without following links.

#![allow(unsafe_code)]

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FindClose, FindFirstFileW, WIN32_FIND_DATAW,
};

const BACKSLASH: u16 = b'\\' as u16;
const SLASH: u16 = b'/' as u16;
const COLON: u16 = b':' as u16;
const QUESTION: u16 = b'?' as u16;
const STAR: u16 = b'*' as u16;
const DOT: u16 = b'.' as u16;

fn normalized_find_pattern(path: &Path) -> Option<Vec<u16>> {
    let original: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .map(|unit| if unit == SLASH { BACKSLASH } else { unit })
        .collect();
    if original.is_empty() || original.contains(&0) {
        return None;
    }
    let verbatim_prefix = original.len() >= 4
        && original[0] == BACKSLASH
        && original[1] == BACKSLASH
        && original[2] == QUESTION
        && original[3] == BACKSLASH;
    let device_prefix = original.len() >= 4
        && original[0] == BACKSLASH
        && original[1] == BACKSLASH
        && original[2] == DOT
        && original[3] == BACKSLASH;
    if device_prefix {
        return None;
    }
    let scan_start = if verbatim_prefix { 4 } else { 0 };
    if original[scan_start..]
        .iter()
        .any(|&unit| unit == STAR || unit == QUESTION)
    {
        return None;
    }
    // Lexically normalise `.`, `..`, and duplicate separators before adding a verbatim prefix,
    // because Win32 verbatim paths skip that normalisation themselves.
    let normalized = crate::path_browse::normalize_lexically(path);
    let mut units: Vec<u16> = normalized
        .as_os_str()
        .encode_wide()
        .map(|unit| if unit == SLASH { BACKSLASH } else { unit })
        .collect();
    if units.is_empty() || units.contains(&0) {
        return None;
    }
    let verbatim_prefix = units.len() >= 4
        && units[0] == BACKSLASH
        && units[1] == BACKSLASH
        && units[2] == QUESTION
        && units[3] == BACKSLASH;
    // FindFirstFileW treats a trailing separator as a search for entries inside the directory
    // (or fails); strip it while preserving bare roots such as `C:\`.
    while units.len() > 1 && units[units.len() - 1] == BACKSLASH {
        let len = units.len();
        if len == 2 && units[0] == BACKSLASH {
            break;
        }
        if len >= 2 && units[len - 2] == COLON {
            break;
        }
        units.pop();
    }
    if verbatim_prefix {
        return Some(units);
    }
    let drive_absolute = units.len() >= 3
        && matches!(units[0], 0x41..=0x5A | 0x61..=0x7A)
        && units[1] == COLON
        && units[2] == BACKSLASH;
    let mut out = Vec::with_capacity(units.len() + 8);
    if drive_absolute {
        out.extend_from_slice(&[BACKSLASH, BACKSLASH, QUESTION, BACKSLASH]);
        out.extend_from_slice(&units);
        return Some(out);
    }
    if units.len() >= 2 && units[0] == BACKSLASH && units[1] == BACKSLASH {
        out.extend(r"\\?\UNC\".encode_utf16());
        out.extend_from_slice(&units[2..]);
        return Some(out);
    }
    Some(units)
}

/// Return the reparse tag for `path` when it carries `FILE_ATTRIBUTE_REPARSE_POINT`.
pub fn reparse_tag(path: &Path) -> Option<u32> {
    let mut wide = normalized_find_pattern(path)?;
    wide.push(0);
    // SAFETY: `wide` is a NUL-terminated UTF-16 path and `data` is a valid out-struct.
    unsafe {
        let mut data: WIN32_FIND_DATAW = std::mem::zeroed();
        let handle = FindFirstFileW(wide.as_ptr(), &mut data);
        if handle == INVALID_HANDLE_VALUE {
            return None;
        }
        let _ = FindClose(handle);
        if data.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
            return None;
        }
        Some(data.dwReserved0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pattern_text(path: &str) -> Option<String> {
        normalized_find_pattern(Path::new(path)).map(|units| String::from_utf16(&units).unwrap())
    }

    #[test]
    fn normalises_trailing_separators_wildcards_and_long_paths() {
        assert_eq!(
            pattern_text(r"C:\Users\me\OneDrive\").as_deref(),
            Some(r"\\?\C:\Users\me\OneDrive")
        );
        assert_eq!(
            pattern_text("C:/Users/me/OneDrive/").as_deref(),
            Some(r"\\?\C:\Users\me\OneDrive")
        );
        assert_eq!(pattern_text(r"C:\").as_deref(), Some(r"\\?\C:\"));
        assert_eq!(
            pattern_text(r"\\?\C:\Users\me\OneDrive\").as_deref(),
            Some(r"\\?\C:\Users\me\OneDrive")
        );
        assert_eq!(
            pattern_text(r"\\server\share\folder\").as_deref(),
            Some(r"\\?\UNC\server\share\folder")
        );
        assert_eq!(pattern_text(r"C:\a\..\b").as_deref(), Some(r"\\?\C:\b"));
        assert_eq!(pattern_text(r"C:\a\\b").as_deref(), Some(r"\\?\C:\a\b"));
        assert_eq!(pattern_text(r"C:\a\.\b").as_deref(), Some(r"\\?\C:\a\b"));
        assert_eq!(pattern_text(r"\\?\C:\a\..\b").as_deref(), Some(r"\\?\C:\b"));
        assert_eq!(
            pattern_text(r"\\server\share\a\..\b").as_deref(),
            Some(r"\\?\UNC\server\share\b")
        );
        assert_eq!(pattern_text(r"C:\dir\*").as_deref(), None);
        assert_eq!(pattern_text(r"\\?\C:\dir\?").as_deref(), None);
        assert_eq!(pattern_text(r"\\.\PhysicalDrive0").as_deref(), None);
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;
        let with_nul =
            OsString::from_wide(&[b'C' as u16, b':' as u16, b'\\' as u16, 0, b'a' as u16]);
        assert_eq!(normalized_find_pattern(Path::new(&with_nul)), None);
        let long = format!(r"C:\{}\OneDrive", "a".repeat(300));
        let normalised = pattern_text(&long).unwrap();
        assert!(normalised.starts_with(r"\\?\C:\"));
        assert!(normalised.ends_with(r"\OneDrive"));
    }

    #[test]
    fn trailing_separator_on_real_directory_does_not_break_lookup() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("sub");
        std::fs::create_dir(&sub).unwrap();
        let with_slash = format!("{}\\", sub.display());
        assert_eq!(reparse_tag(Path::new(&with_slash)), None);
    }
}
