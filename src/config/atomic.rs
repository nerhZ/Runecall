use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

pub(super) static TMP_SEQUENCE: AtomicU64 = AtomicU64::new(1);

/// Write bytes atomically with a unique temp file, `sync_all`, and Windows sharing-violation retry.
/// Write and fsync bytes into a temporary file beside `path` without replacing `path` yet.
pub fn prepare_atomic_bytes(path: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|err| format!("Could not create {}: {err}", parent.display()))?;
    }
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let seq = TMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_file_name(format!(".{file_name}.{}.{seq}.tmp", std::process::id()));
    let write_res = (|| -> io::Result<()> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        #[cfg(unix)]
        if let Ok(metadata) = fs::metadata(path) {
            fs::set_permissions(&tmp, metadata.permissions())?;
        }
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Could not write {}: {err}", tmp.display()));
    }
    Ok(tmp)
}

/// Atomically rename a prepared temporary file over `path`.
pub fn commit_atomic_bytes(tmp: &Path, path: &Path) -> Result<(), String> {
    let mut last_err = None;
    for attempt in 0..5 {
        match fs::rename(tmp, path) {
            Ok(()) => return Ok(()),
            Err(err) => {
                let retryable = err.kind() == io::ErrorKind::PermissionDenied
                    || matches!(err.raw_os_error(), Some(5 | 32));
                last_err = Some(err);
                if retryable && attempt < 4 {
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                }
                break;
            }
        }
    }
    let _ = fs::remove_file(tmp);
    let err = last_err.unwrap();
    Err(format!("Could not replace {}: {err}", path.display()))
}

pub fn write_atomic_bytes(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = prepare_atomic_bytes(path, bytes)?;
    commit_atomic_bytes(&tmp, path)
}
