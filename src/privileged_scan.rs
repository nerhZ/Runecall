//! Elevated file scan helper for folders that require administrator or root access.
//!
//! The normal file indexer skips protected directories and records them as privileged routes.
//! When the user chooses **Add privileged routes** in Settings -> Files, Runecall re-launches
//! itself with `--scan-privileged <request> <response> <cancel>` through UAC (`runas`) on
//! Windows or `pkexec` on Linux. The elevated child scans only the requested routes and writes a
//! small JSON response back to the requesting process; the main UI process stays unprivileged.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::model::FileEntry;

pub const FLAG: &str = "--scan-privileged";

const MAX_REQUEST_BYTES: u64 = 16 * 1024 * 1024;
const MAX_RESPONSE_BYTES: u64 = 512 * 1024 * 1024;
const CANCEL_POLL_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Serialize, Deserialize)]
struct FileRequest {
    routes: Vec<WirePath>,
}

#[derive(Serialize, Deserialize, Default)]
struct FileResponse {
    #[serde(default)]
    files: Vec<WirePath>,
    #[serde(default)]
    issues: Vec<String>,
    #[serde(default)]
    privileged_routes: Vec<WirePath>,
    #[serde(default)]
    error: Option<String>,
}

/// JSON-safe path that keeps non-UTF-8 Unix paths intact by falling back to a byte array.
#[derive(Serialize, Deserialize)]
struct WirePath {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    raw: Option<Vec<u8>>,
}

impl WirePath {
    fn from_path(path: &Path) -> Self {
        if let Some(text) = path.to_str() {
            return Self {
                text: Some(text.to_owned()),
                raw: None,
            };
        }
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            Self {
                text: None,
                raw: Some(path.as_os_str().as_bytes().to_vec()),
            }
        }
        #[cfg(not(unix))]
        Self {
            text: Some(path.to_string_lossy().into_owned()),
            raw: None,
        }
    }

    fn into_path(self) -> Result<PathBuf, String> {
        if let Some(text) = self.text {
            if text.contains('\0') {
                return Err("Privileged scan path contains a NUL byte".to_owned());
            }
            return Ok(PathBuf::from(text));
        }
        if let Some(raw) = self.raw {
            #[cfg(unix)]
            {
                use std::os::unix::ffi::OsStringExt;
                if raw.contains(&0) {
                    return Err("Privileged scan path contains a NUL byte".to_owned());
                }
                return Ok(PathBuf::from(OsString::from_vec(raw)));
            }
            #[cfg(not(unix))]
            {
                let _ = raw;
                return Err("Privileged scan path is not valid Unicode".to_owned());
            }
        }
        Err("Privileged scan path is missing".to_owned())
    }
}

pub struct PrivilegedScanOutcome {
    pub files: Vec<FileEntry>,
    pub issues: Vec<String>,
    pub privileged_routes: Vec<PathBuf>,
}

fn open_no_follow(options: &mut OpenOptions, path: &Path) -> io::Result<File> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Open reparse points themselves rather than following them; post-open metadata
        // validation below rejects any reparse point.
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Refuse symlinks inside the helper workspace.
        options.custom_flags(libc::O_NOFOLLOW);
    }
    let file = options.open(path)?;
    let meta = file.metadata()?;
    validate_private_file_meta(&meta)?;
    Ok(file)
}

fn workspace_owner(dir: &Path) -> io::Result<u32> {
    let meta = fs::symlink_metadata(dir)?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "privileged scan workspace is not a regular directory",
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.mode() & 0o077 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "privileged scan workspace is accessible by other users",
            ));
        }
        Ok(meta.uid())
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "privileged scan workspace is a reparse point",
            ));
        }
        Ok(0)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = meta;
        Ok(0)
    }
}

fn validate_private_file_meta(meta: &Metadata) -> io::Result<()> {
    if !meta.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "privileged scan message is not a regular file",
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "privileged scan message has multiple hard links",
            ));
        }
        if meta.mode() & 0o077 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "privileged scan message is accessible by other users",
            ));
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "privileged scan message is a reparse point",
            ));
        }
    }
    Ok(())
}

#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

fn validate_owner(path: &Path, dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = fs::symlink_metadata(path)?;
        validate_private_file_meta(&meta)?;
        let owner = workspace_owner(dir)?;
        if meta.uid() != owner {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "privileged scan message is owned by another user",
            ));
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (path, dir);
    }
    Ok(())
}

fn validate_opened_owner(file: &File, dir: &Path) -> io::Result<()> {
    let meta = file.metadata()?;
    validate_private_file_meta(&meta)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let owner = workspace_owner(dir)?;
        if meta.uid() != owner {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "privileged scan message is owned by another user",
            ));
        }
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
    }
    Ok(())
}

fn private_path(path: &Path) -> io::Result<&Path> {
    let dir = path.parent().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "privileged scan message has no parent directory",
        )
    })?;
    workspace_owner(dir)?;
    validate_owner(path, dir)?;
    Ok(path)
}

fn create_private_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "privileged scan message has no parent directory",
        )
    })?;
    workspace_owner(dir)?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = open_no_follow(&mut options, path)?;
    validate_owner(path, dir)?;
    validate_opened_owner(&file, dir)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn overwrite_private_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    private_path(path)?;
    let dir = path.parent().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "privileged scan message has no parent directory",
        )
    })?;
    let mut options = OpenOptions::new();
    options.write(true);
    let mut file = open_no_follow(&mut options, path)?;
    validate_opened_owner(&file, dir)?;
    file.set_len(0)?;
    file.seek(std::io::SeekFrom::Start(0))?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn read_private_file(path: &Path, max_bytes: u64) -> io::Result<String> {
    private_path(path)?;
    let dir = path.parent().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "privileged scan message has no parent directory",
        )
    })?;
    let mut options = OpenOptions::new();
    options.read(true);
    let file = open_no_follow(&mut options, path)?;
    validate_opened_owner(&file, dir)?;
    let mut bytes = Vec::new();
    file.take(max_bytes + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max_bytes {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "privileged scan message exceeds the size limit",
        ));
    }
    String::from_utf8(bytes).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "privileged scan message is not UTF-8",
        )
    })
}

fn create_private_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = fs::DirBuilder::new();
        builder.mode(0o700);
        builder.create(dir)?;
    }
    #[cfg(windows)]
    {
        crate::platform::windows::private_fs::create_private_dir(dir)?;
    }
    #[cfg(not(any(unix, windows)))]
    {
        fs::create_dir(dir)?;
    }
    workspace_owner(dir)?;
    Ok(())
}

fn random_nonce() -> String {
    let mut bytes = [0u8; 16];
    if crate::platform::secure_random(&mut bytes).is_err() {
        let fallback = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        bytes[..8].copy_from_slice(&(fallback as u64).to_le_bytes());
    }
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Run the elevated helper when this process was launched with `--scan-privileged`.
/// Returns `Some(exit_code)` when the process should exit immediately.
pub fn run_cli_if_requested() -> Option<i32> {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    if args.first().map(OsString::as_os_str) != Some(OsStr::new(FLAG)) {
        return None;
    }
    if args.len() != 4 {
        return Some(2);
    }
    let request_path = Path::new(&args[1]);
    let response_path = Path::new(&args[2]);
    let cancel_path = Path::new(&args[3]);
    let response = match read_private_file(request_path, MAX_REQUEST_BYTES)
        .map_err(|err| err.to_string())
        .and_then(|raw| serde_json::from_str::<FileRequest>(&raw).map_err(|err| err.to_string()))
    {
        Ok(request) => {
            let mut routes = Vec::with_capacity(request.routes.len());
            let mut path_error = None;
            for route in request.routes {
                match route.into_path() {
                    Ok(path) => routes.push(path),
                    Err(err) => {
                        path_error = Some(err);
                        break;
                    }
                }
            }
            if let Some(err) = path_error {
                FileResponse {
                    error: Some(err),
                    ..FileResponse::default()
                }
            } else {
                let cancel_flag = AtomicBool::new(false);
                let done = AtomicBool::new(false);
                let cancelled = std::thread::scope(|scope| {
                    let watcher = scope.spawn(|| {
                        while !done.load(Ordering::Acquire) {
                            if fs::symlink_metadata(cancel_path).is_ok() {
                                cancel_flag.store(true, Ordering::Release);
                                return true;
                            }
                            std::thread::sleep(CANCEL_POLL_INTERVAL);
                        }
                        false
                    });
                    let scan = crate::file_index::scan_file_roots_with_progress(
                        &routes,
                        &crate::file_index::FileScanOptions::privileged(),
                        Some(&cancel_flag),
                        &mut |_| {},
                    );
                    done.store(true, Ordering::Release);
                    let cancelled =
                        watcher.join().unwrap_or(false) || cancel_flag.load(Ordering::Acquire);
                    (scan, cancelled)
                });
                let (scan, was_cancelled) = cancelled;
                if was_cancelled {
                    FileResponse {
                        error: Some("Privileged scan cancelled".to_owned()),
                        ..FileResponse::default()
                    }
                } else {
                    FileResponse {
                        files: scan
                            .files
                            .into_iter()
                            .map(|file| WirePath::from_path(&file.path))
                            .collect(),
                        issues: scan.issues,
                        privileged_routes: scan
                            .privileged_routes
                            .iter()
                            .map(|route| WirePath::from_path(route))
                            .collect(),
                        error: None,
                    }
                }
            }
        }
        Err(err) => FileResponse {
            error: Some(format!("Privileged scan request could not be read: {err}")),
            ..FileResponse::default()
        },
    };
    let Ok(bytes) = serde_json::to_vec(&response) else {
        return Some(1);
    };
    if overwrite_private_file(response_path, &bytes).is_err() {
        return Some(1);
    }
    Some(0)
}

/// Launch the elevated helper for `routes`, wait for it to finish, and parse its response.
pub fn run_elevated_scan(
    routes: &[PathBuf],
    cancel: &AtomicBool,
) -> Result<PrivilegedScanOutcome, String> {
    if routes.is_empty() {
        return Err("No privileged routes to scan".to_owned());
    }
    let exe = std::env::current_exe()
        .map_err(|err| format!("Could not locate the Runecall executable: {err}"))?;
    let dir = std::env::temp_dir().join(format!(
        "runecall-privileged-{}-{}",
        std::process::id(),
        random_nonce()
    ));
    create_private_dir(&dir)
        .map_err(|err| format!("Could not create privileged scan workspace: {err}"))?;
    let request_path = dir.join("request.json");
    let response_path = dir.join("response.json");
    let cancel_path = dir.join("cancel");
    let request = FileRequest {
        routes: routes
            .iter()
            .map(|route| WirePath::from_path(route))
            .collect(),
    };
    let write_files = serde_json::to_vec(&request)
        .map_err(|err| format!("Could not encode privileged scan request: {err}"))
        .and_then(|bytes| {
            create_private_file(&request_path, &bytes)
                .and_then(|()| create_private_file(&response_path, b""))
                .map_err(|err| format!("Could not prepare privileged scan workspace: {err}"))
        });
    if let Err(err) = write_files {
        let _ = fs::remove_dir_all(&dir);
        return Err(err);
    }
    let args = vec![
        OsString::from(FLAG),
        request_path.as_os_str().to_owned(),
        response_path.as_os_str().to_owned(),
        cancel_path.as_os_str().to_owned(),
    ];
    let wait_result =
        crate::platform::run_privileged_scan_helper(&exe, &args, cancel, &cancel_path);
    let response = read_private_file(&response_path, MAX_RESPONSE_BYTES)
        .ok()
        .and_then(|raw| serde_json::from_str::<FileResponse>(&raw).ok());
    if fs::remove_dir_all(&dir).is_err() {
        // An elevated helper that ignored cancellation may still be exiting. Retry cleanup
        // briefly in the background instead of deleting files underneath it.
        let cleanup_dir = dir.clone();
        let _ = std::thread::Builder::new()
            .name("runecall-privileged-cleanup".to_owned())
            .spawn(move || {
                for _ in 0..20 {
                    std::thread::sleep(Duration::from_millis(250));
                    if fs::remove_dir_all(&cleanup_dir).is_ok() {
                        break;
                    }
                }
            });
    }
    if let Err(err) = wait_result {
        if let Some(message) = response
            .as_ref()
            .and_then(|response| response.error.as_deref())
        {
            return Err(message.to_owned());
        }
        return Err(err);
    }
    let Some(response) = response else {
        return Err("Privileged scan finished without returning a result".to_owned());
    };
    if let Some(err) = response.error {
        return Err(err);
    }
    let mut files = Vec::with_capacity(response.files.len());
    for file in response.files {
        files.push(FileEntry::from_path(file.into_path()?));
    }
    let mut privileged_routes = Vec::with_capacity(response.privileged_routes.len());
    for route in response.privileged_routes {
        privileged_routes.push(route.into_path()?);
    }
    Ok(PrivilegedScanOutcome {
        files,
        issues: response.issues,
        privileged_routes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn private_tempdir() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        }
        dir
    }

    #[test]
    fn private_request_and_response_files_roundtrip_owner_only() {
        let dir = private_tempdir();
        let path = dir.path().join("message.json");
        create_private_file(&path, b"one").unwrap();
        assert!(create_private_file(&path, b"again").is_err());
        assert_eq!(read_private_file(&path, 1024).unwrap(), "one");
        overwrite_private_file(&path, b"two").unwrap();
        assert_eq!(read_private_file(&path, 1024).unwrap(), "two");
        assert!(read_private_file(&path, 1).is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
    }

    #[test]
    fn wire_paths_roundtrip_utf8() {
        let path = PathBuf::from("C:/somewhere/example.txt");
        let wire = serde_json::to_string(&WirePath::from_path(&path)).unwrap();
        let decoded: WirePath = serde_json::from_str(&wire).unwrap();
        assert_eq!(decoded.into_path().unwrap(), path);
    }

    #[cfg(unix)]
    #[test]
    fn wire_paths_preserve_non_utf8_unix_paths() {
        use std::os::unix::ffi::OsStringExt;
        let path = PathBuf::from(OsString::from_vec(vec![b'/', b'a', 0xff, b'b']));
        let wire: WirePath =
            serde_json::from_str(&serde_json::to_string(&WirePath::from_path(&path)).unwrap())
                .unwrap();
        assert_eq!(wire.into_path().unwrap(), path);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn private_file_helpers_refuse_symlinks() {
        let dir = private_tempdir();
        let target = dir.path().join("target.json");
        let link = dir.path().join("link.json");
        fs::write(&target, b"secret").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let mut options = OpenOptions::new();
        options.read(true);
        assert!(open_no_follow(&mut options, &link).is_err());
        options = OpenOptions::new();
        options.write(true).truncate(true);
        assert!(open_no_follow(&mut options, &link).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn private_file_helpers_refuse_hardlinks_and_world_readable_files() {
        let dir = private_tempdir();
        let path = dir.path().join("message.json");
        create_private_file(&path, b"one").unwrap();
        let hardlink = dir.path().join("alias.json");
        fs::hard_link(&path, &hardlink).unwrap();
        assert!(read_private_file(&path, 1024).is_err());
        let unrelated = dir.path().join("unrelated.json");
        fs::write(&unrelated, b"{}").unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&unrelated, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(read_private_file(&unrelated, 1024).is_err());
    }
}
