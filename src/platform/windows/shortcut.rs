//! Resolve `.lnk` shortcuts to their target path without showing the shortcut overlay.

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use windows_sys::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
    CoInitializeEx,
};
use windows_sys::core::GUID;

const CLSID_SHELL_LINK: GUID = GUID::from_u128(0x00021401_0000_0000_c000_000000000046);
const IID_ISHELL_LINK_W: GUID = GUID::from_u128(0x000214f9_0000_0000_c000_000000000046);
const IID_IPERSIST_FILE: GUID = GUID::from_u128(0x0000010b_0000_0000_c000_000000000046);
const STGM_READ: u32 = 0;

#[repr(C)]
struct IUnknownVtbl {
    query_interface: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

#[repr(C)]
struct IShellLinkWVtbl {
    base: IUnknownVtbl,
    // Only GetPath is needed; the remaining vtable slots follow in the real interface.
    get_path: unsafe extern "system" fn(*mut c_void, *mut u16, i32, *mut c_void, u32) -> i32,
}

#[repr(C)]
struct IPersistFileVtbl {
    base: IUnknownVtbl,
    get_class_id: unsafe extern "system" fn(*mut c_void, *mut GUID) -> i32,
    is_dirty: unsafe extern "system" fn(*mut c_void) -> i32,
    load: unsafe extern "system" fn(*mut c_void, *const u16, u32) -> i32,
}

#[repr(C, align(8))]
struct Win32FindData([u8; 592]);

fn wide(value: &std::ffi::OsStr) -> Vec<u16> {
    value.encode_wide().chain(std::iter::once(0)).collect()
}

/// Resolve a `.lnk` file through `IShellLinkW`/`IPersistFile`, returning the canonicalized target
/// path when it is absolute. Returns `None` for non-shortcuts or unresolvable links.
pub fn resolve_shortcut_target(path: &Path) -> Option<PathBuf> {
    if !path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
    {
        return None;
    }
    if !path.is_file() {
        return None;
    }
    // SAFETY: COM is initialized for this thread; every interface pointer is null-checked,
    // released before returning, and all buffers live across the calls that use them.
    unsafe {
        let _ = CoInitializeEx(
            std::ptr::null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
        let mut shell_link: *mut c_void = std::ptr::null_mut();
        let hr = CoCreateInstance(
            &CLSID_SHELL_LINK,
            std::ptr::null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_ISHELL_LINK_W,
            &mut shell_link,
        );
        if hr < 0 || shell_link.is_null() {
            return None;
        }
        let shell_vtbl = *(shell_link as *const *const IShellLinkWVtbl);
        let mut persist: *mut c_void = std::ptr::null_mut();
        let hr = ((*shell_vtbl).base.query_interface)(shell_link, &IID_IPERSIST_FILE, &mut persist);
        if hr < 0 || persist.is_null() {
            ((*shell_vtbl).base.release)(shell_link);
            return None;
        }
        let persist_vtbl = *(persist as *const *const IPersistFileVtbl);
        let wide_path = wide(path.as_os_str());
        let loaded = ((*persist_vtbl).load)(persist, wide_path.as_ptr(), STGM_READ);
        let mut target_buf = [0u16; 32_768];
        let mut find_data = Win32FindData([0u8; 592]);
        let got_path = if loaded >= 0 {
            ((*shell_vtbl).get_path)(
                shell_link,
                target_buf.as_mut_ptr(),
                target_buf.len() as i32,
                find_data.0.as_mut_ptr() as *mut c_void,
                0,
            )
        } else {
            loaded
        };
        ((*persist_vtbl).base.release)(persist);
        ((*shell_vtbl).base.release)(shell_link);
        if got_path < 0 {
            return None;
        }
        let end = target_buf.iter().position(|&unit| unit == 0).unwrap_or(0);
        if end == 0 {
            return None;
        }
        let target = PathBuf::from(String::from_utf16_lossy(&target_buf[..end]));
        if !target.is_absolute() {
            return None;
        }
        Some(fs::canonicalize(&target).unwrap_or(target))
    }
}

/// Normalize a path into a stable, case-insensitive dedupe key.
pub fn canonical_path_key(path: &Path) -> String {
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    canonical
        .to_string_lossy()
        .replace('/', "\\")
        .trim_start_matches(r"\\?\")
        .to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_shortcut_paths_resolve_to_none() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("plain.txt");
        fs::write(&file, "x").unwrap();
        assert!(resolve_shortcut_target(&file).is_none());
        assert!(resolve_shortcut_target(&dir.path().join("missing.lnk")).is_none());
    }

    #[test]
    fn canonical_path_key_is_case_and_slash_insensitive() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("App.exe");
        fs::write(&file, "").unwrap();
        let a = canonical_path_key(&file);
        let b = canonical_path_key(Path::new(&a.replace('\\', "/")));
        assert_eq!(a, b);
        assert!(a.contains("app.exe"));
    }
}
