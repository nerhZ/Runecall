//! Resolve `.lnk` shortcuts to their target path without showing the shortcut overlay.

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use windows_sys::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, COINIT_MULTITHREADED,
    CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows_sys::core::GUID;

/// Thread-scoped RAII COM initialiser that balances `CoInitializeEx` with `CoUninitialize`.
/// It is intentionally neither `Send` nor `Sync` because COM apartment state is thread-affine.
pub struct ComGuard(bool, std::marker::PhantomData<*const ()>);

impl ComGuard {
    pub fn init_sta() -> Self {
        // SAFETY: initialises COM apartment state on the calling thread; dropped on the same thread.
        let hr = unsafe {
            CoInitializeEx(
                std::ptr::null(),
                (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
            )
        };
        // S_OK (0) and S_FALSE (1) both increment the COM init refcount and require CoUninitialize.
        Self(hr >= 0, std::marker::PhantomData)
    }

    /// Initialise the calling thread in the multithreaded apartment (background WinRT workers).
    pub fn init_mta() -> Self {
        // SAFETY: initialises COM apartment state on the calling thread; dropped on the same thread.
        let hr = unsafe { CoInitializeEx(std::ptr::null(), COINIT_MULTITHREADED as u32) };
        // S_OK (0) and S_FALSE (1) both increment the COM init refcount and require CoUninitialize.
        Self(hr >= 0, std::marker::PhantomData)
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: matches a successful CoInitializeEx on this thread.
            unsafe {
                CoUninitialize();
            }
        }
    }
}

/// Strip Windows extended-length path prefixes (`\\?\` and `\\?\UNC\`) and normalise forward
/// slashes into native separators so Shell, clipboard, and icon APIs accept the path.
pub fn strip_extended_prefix(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    let stripped = if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        raw.into_owned()
    };
    PathBuf::from(if stripped.contains('/') {
        stripped.replace('/', "\\")
    } else {
        stripped
    })
}

/// Expand `%VAR%` environment references in a path string. Unknown references are left intact.
pub(crate) fn expand_env_vars(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('%') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let name = &after[..end];
        if !name.is_empty()
            && let Some(expanded) = std::env::var_os(name)
        {
            out.push_str(&expanded.to_string_lossy());
        } else {
            out.push('%');
            out.push_str(name);
            out.push('%');
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// True when `target` is definitely missing. Unresolved `%VAR%` references are treated as
/// unknown rather than missing so valid shortcuts are not pruned.
pub fn target_path_missing(target: &Path) -> bool {
    let raw = target.to_string_lossy();
    if raw.contains('%') {
        let expanded = expand_env_vars(&raw);
        if expanded.contains('%') {
            return false;
        }
        return !Path::new(&expanded).exists();
    }
    !target.exists()
}

/// True when `path` is missing or is a `.lnk` shortcut whose resolved target is definitely gone.
pub fn shortcut_target_missing(path: &Path) -> bool {
    if !path.exists() {
        return true;
    }
    let is_lnk = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"));
    if !is_lnk {
        return false;
    }
    match resolve_shortcut_target(path) {
        Some(target) => target_path_missing(&target),
        None => true,
    }
}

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
    get_path: unsafe extern "system" fn(*mut c_void, *mut u16, i32, *mut c_void, u32) -> i32,
    _get_id_list: *const c_void,
    _set_id_list: *const c_void,
    _get_description: *const c_void,
    _set_description: *const c_void,
    _get_working_directory: *const c_void,
    _set_working_directory: *const c_void,
    get_arguments: unsafe extern "system" fn(*mut c_void, *mut u16, i32) -> i32,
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

/// Resolve a `.lnk` file through `IShellLinkW`/`IPersistFile`, returning the target path (with
/// any `\\?\` prefix stripped so Shell APIs accept it) and its arguments string.
pub fn resolve_shortcut_target_and_args(path: &Path) -> Option<(PathBuf, String)> {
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
    let _com = ComGuard::init_sta();
    // SAFETY: COM is initialised for this thread; every interface pointer is null-checked,
    // released before returning, and all buffers live across the calls that use them.
    unsafe {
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
        let mut target_buf = vec![0u16; 32_768];
        let mut args_buf = vec![0u16; 4_096];
        let mut find_data = Win32FindData([0u8; 592]);
        let (got_path, got_args) = if loaded >= 0 {
            let p = ((*shell_vtbl).get_path)(
                shell_link,
                target_buf.as_mut_ptr(),
                target_buf.len() as i32,
                find_data.0.as_mut_ptr() as *mut c_void,
                0,
            );
            let a = ((*shell_vtbl).get_arguments)(
                shell_link,
                args_buf.as_mut_ptr(),
                args_buf.len() as i32,
            );
            (p, a)
        } else {
            (loaded, loaded)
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
        let args = if got_args >= 0 {
            let a_end = args_buf.iter().position(|&unit| unit == 0).unwrap_or(0);
            String::from_utf16_lossy(&args_buf[..a_end])
                .trim()
                .to_owned()
        } else {
            String::new()
        };
        let resolved = fs::canonicalize(&target)
            .map(|p| strip_extended_prefix(&p))
            .unwrap_or(target);
        Some((resolved, args))
    }
}

/// Resolve a `.lnk` file through `IShellLinkW`/`IPersistFile`, returning the target path without
/// the Win32 `\\?\` extended prefix. Returns `None` for non-shortcuts or unresolvable links.
pub fn resolve_shortcut_target(path: &Path) -> Option<PathBuf> {
    resolve_shortcut_target_and_args(path).map(|(target, _)| target)
}

/// Normalise a path into a stable, case-insensitive dedupe key.
pub fn canonical_path_key(path: &Path) -> String {
    let canonical = fs::canonicalize(path)
        .map(|p| strip_extended_prefix(&p))
        .unwrap_or_else(|_| strip_extended_prefix(path));
    canonical
        .to_string_lossy()
        .replace('/', "\\")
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

    #[test]
    fn detects_missing_targets_and_keeps_unresolved_environment_paths() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir
            .path()
            .join("Program Files")
            .join("Demo App")
            .join("demo.exe");
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(&exe, "x").unwrap();
        assert!(!target_path_missing(&exe));
        assert!(target_path_missing(&dir.path().join("missing.exe")));
        assert!(
            !target_path_missing(Path::new(
                r"%RUNECALL_DEFINITELY_UNSET_ENV_VAR%\missing.exe"
            )),
            "unresolved environment references must not be treated as missing"
        );
        if let Ok(root) = std::env::var("SystemRoot") {
            let cmd = Path::new(&root).join("System32").join("cmd.exe");
            if cmd.exists() {
                assert!(!target_path_missing(Path::new(
                    r"%SystemRoot%\System32\cmd.exe"
                )));
            }
        }
        let url = dir.path().join("site.url");
        fs::write(&url, "https://example.com").unwrap();
        assert!(!shortcut_target_missing(&url));
        assert!(shortcut_target_missing(&dir.path().join("missing.lnk")));
        let dummy = dir.path().join("dead.lnk");
        fs::write(&dummy, "not a real link").unwrap();
        assert!(shortcut_target_missing(&dummy));
    }

    #[test]
    fn strip_extended_prefix_normalises_forward_slashes() {
        assert_eq!(
            strip_extended_prefix(Path::new("C:/Temp/File.txt")),
            PathBuf::from(r"C:\Temp\File.txt")
        );
        assert_eq!(
            strip_extended_prefix(Path::new(r"\\?\C:/Temp/File.txt")),
            PathBuf::from(r"C:\Temp\File.txt")
        );
        assert_eq!(
            strip_extended_prefix(Path::new(r"\\?\UNC\server/share/file.txt")),
            PathBuf::from(r"\\server\share\file.txt")
        );
    }
}
