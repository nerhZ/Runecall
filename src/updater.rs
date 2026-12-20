//! Background and on-demand auto-updater backed by GitHub Releases.
//!
//! Fetches `latest.json` from the latest stable GitHub release, verifies the
//! downloaded NSIS setup installer's SHA-256 digest against the manifest, and
//! runs it silently (`/S`) so it replaces and relaunches Runecall cleanly.

#[cfg(target_os = "windows")]
use std::collections::HashMap;
use std::path::Path;
#[cfg(target_os = "windows")]
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(target_os = "windows")]
use serde::Deserialize;

#[cfg(target_os = "windows")]
const MANIFEST_URL: &str = "https://github.com/nerhZ/Runecall/releases/latest/download/latest.json";

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
const PLATFORM_KEY: &str = "windows-x86_64";
#[cfg(all(target_os = "windows", target_arch = "aarch64"))]
const PLATFORM_KEY: &str = "windows-aarch64";
#[cfg(all(
    target_os = "windows",
    not(any(target_arch = "x86_64", target_arch = "aarch64"))
))]
const PLATFORM_KEY: &str = "windows-unknown";

#[cfg(target_os = "windows")]
const TEMP_INSTALLER_PREFIX: &str = "Runecall-";
#[cfg(target_os = "windows")]
const TEMP_INSTALLER_SUFFIX: &str = "-setup.exe";

#[cfg(target_os = "windows")]
const STARTUP_DELAY: std::time::Duration = std::time::Duration::from_secs(15);
#[cfg(target_os = "windows")]
const RETRY_DELAY: std::time::Duration = std::time::Duration::from_secs(30);
#[cfg(target_os = "windows")]
const INSTALL_TOAST_MARGIN: std::time::Duration = std::time::Duration::from_millis(200);
#[cfg(target_os = "windows")]
const LAUNCH_FALLBACK_DELAY: std::time::Duration = std::time::Duration::from_secs(2);

#[cfg(target_os = "windows")]
fn install_launch_delay() -> std::time::Duration {
    crate::hud::UPDATE_TOAST_DURATION + INSTALL_TOAST_MARGIN
}
#[cfg(target_os = "windows")]
const MAX_MANIFEST_BYTES: usize = 512 * 1024;
#[cfg(target_os = "windows")]
const MAX_BINARY_BYTES: u64 = 128 * 1024 * 1024;
#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

static CHECK_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheckResult {
    UpToDate(String),
    SkippedLocalBuild,
    AlreadyChecking,
    Failed(String),
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheckEvent {
    Checking,
    Installing(String),
    /// The installer spawned successfully; emitted only if the old process survives the launch
    /// grace period so the app can flush state and quit cleanly.
    Launched,
    Finished(UpdateCheckResult),
}

/// Persist the target update version so the relaunched app can show the Updated toast.
pub fn write_pending_update(path: &Path, version: &str) -> Result<(), String> {
    let version = version.trim().trim_start_matches('v');
    if version.is_empty() {
        return Err("missing update version".to_owned());
    }
    crate::secure_store::write_encrypted(path, version.as_bytes())
}

/// Consume the pending-update marker on startup. Returns the version only when it matches the
/// currently running build; stale or corrupt markers are removed silently.
pub fn take_pending_update(path: &Path, current_version: &str) -> Option<String> {
    let raw = match crate::secure_store::read_to_string(path) {
        Ok(Some(raw)) => raw,
        _ => {
            let _ = std::fs::remove_file(path);
            return None;
        }
    };
    let _ = std::fs::remove_file(path);
    let pending = raw.trim().trim_start_matches('v');
    let current = current_version.trim().trim_start_matches('v');
    (!pending.is_empty() && pending == current).then(|| pending.to_owned())
}

/// Remove a pending-update marker after a failed installer launch.
pub fn clear_pending_update(path: &Path) {
    let _ = std::fs::remove_file(path);
}

#[cfg(target_os = "windows")]
#[derive(Debug, Deserialize)]
struct LatestManifest {
    version: String,
    platforms: HashMap<String, PlatformAsset>,
}

#[cfg(target_os = "windows")]
#[derive(Debug, Deserialize)]
struct PlatformAsset {
    url: String,
    sha256: String,
}

/// True when running straight out of a local Cargo `target/` directory so dev builds
/// do not overwrite themselves with an older published release.
pub fn is_local_cargo_build() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let lower = exe.to_string_lossy().to_ascii_lowercase();
    lower.contains("\\target\\debug\\")
        || lower.contains("\\target\\release\\")
        || lower.contains("/target/debug/")
        || lower.contains("/target/release/")
}

/// Remove any leftover `Runecall-*-setup.exe` installers from `%TEMP%`.
#[cfg(target_os = "windows")]
pub fn cleanup_temp_installers() {
    let temp = std::env::temp_dir();
    let Ok(entries) = std::fs::read_dir(&temp) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if name_str.starts_with(TEMP_INSTALLER_PREFIX) && name_str.ends_with(TEMP_INSTALLER_SUFFIX)
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub fn cleanup_temp_installers() {}

/// Enforce HTTPS URLs pointing strictly to Runecall's GitHub Releases downloads.
#[cfg(target_os = "windows")]
pub fn allowed_download_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.starts_with("https://github.com/nerhz/runecall/releases/download/")
        || lower.starts_with("https://objects.githubusercontent.com/")
}

#[cfg(target_os = "windows")]
#[derive(Debug, PartialEq, Eq)]
struct ParsedVersion {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Option<String>,
}

#[cfg(target_os = "windows")]
fn parse_version(raw: &str) -> Result<ParsedVersion, String> {
    let trimmed = raw.trim().trim_start_matches('v');
    let without_build = trimmed.split('+').next().unwrap_or(trimmed);
    let (core, pre) = match without_build.split_once('-') {
        Some((c, p)) => (c, Some(p.to_owned())),
        None => (without_build, None),
    };
    let mut parts = core.split('.');
    let major = parts
        .next()
        .ok_or_else(|| format!("invalid version '{raw}'"))?
        .parse::<u64>()
        .map_err(|_| format!("invalid version '{raw}'"))?;
    let minor = parts
        .next()
        .ok_or_else(|| format!("invalid version '{raw}'"))?
        .parse::<u64>()
        .map_err(|_| format!("invalid version '{raw}'"))?;
    let patch = parts
        .next()
        .ok_or_else(|| format!("invalid version '{raw}'"))?
        .parse::<u64>()
        .map_err(|_| format!("invalid version '{raw}'"))?;
    if parts.next().is_some() {
        return Err(format!("invalid version '{raw}'"));
    }
    Ok(ParsedVersion {
        major,
        minor,
        patch,
        pre,
    })
}

#[cfg(target_os = "windows")]
fn cmp_prerelease(a: &Option<String>, b: &Option<String>) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (a, b) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(pa), Some(pb)) => {
            let mut ia = pa.split('.');
            let mut ib = pb.split('.');
            loop {
                match (ia.next(), ib.next()) {
                    (None, None) => return Ordering::Equal,
                    (None, Some(_)) => return Ordering::Less,
                    (Some(_), None) => return Ordering::Greater,
                    (Some(sa), Some(sb)) => {
                        let ord = match (sa.parse::<u64>(), sb.parse::<u64>()) {
                            (Ok(na), Ok(nb)) => na.cmp(&nb),
                            (Ok(_), Err(_)) => Ordering::Less,
                            (Err(_), Ok(_)) => Ordering::Greater,
                            (Err(_), Err(_)) => sa.cmp(sb),
                        };
                        if ord != Ordering::Equal {
                            return ord;
                        }
                    }
                }
            }
        }
    }
}

/// Return true if `remote_version` is strictly newer than `current_version`.
#[cfg(target_os = "windows")]
pub fn is_newer_version(current_version: &str, remote_version: &str) -> Result<bool, String> {
    let cur = parse_version(current_version)?;
    let rem = parse_version(remote_version)?;
    let core_ord = (rem.major, rem.minor, rem.patch).cmp(&(cur.major, cur.minor, cur.patch));
    if core_ord != std::cmp::Ordering::Equal {
        return Ok(core_ord == std::cmp::Ordering::Greater);
    }
    Ok(cmp_prerelease(&rem.pre, &cur.pre) == std::cmp::Ordering::Greater)
}

/// Compute lowercase hex SHA-256 digest using the workspace `sha2` dependency.
#[cfg(target_os = "windows")]
pub fn sha256_hex(input: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(input))
}

#[cfg(target_os = "windows")]
struct ResetGuard;

#[cfg(target_os = "windows")]
impl Drop for ResetGuard {
    fn drop(&mut self) {
        CHECK_IN_PROGRESS.store(false, Ordering::SeqCst);
    }
}

#[cfg(target_os = "windows")]
fn curl_binary() -> PathBuf {
    let root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let sys_curl = root.join(r"System32\curl.exe");
    if sys_curl.is_file() {
        sys_curl
    } else {
        PathBuf::from("curl.exe")
    }
}

#[cfg(target_os = "windows")]
fn fetch_bytes(url: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    use std::os::windows::process::CommandExt;
    let output = std::process::Command::new(curl_binary())
        .args([
            "-fsSL",
            "--proto",
            "=https",
            "--max-time",
            "15",
            "--user-agent",
            "Runecall-Updater",
            url,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|err| format!("failed to run curl: {err}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(if stderr.is_empty() {
            format!("HTTP request failed ({})", output.status)
        } else {
            stderr
        });
    }
    if output.stdout.len() > max_bytes {
        return Err(format!("manifest exceeded {max_bytes} byte limit"));
    }
    Ok(output.stdout)
}

#[cfg(target_os = "windows")]
fn download_file(url: &str, dest: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let status = std::process::Command::new(curl_binary())
        .args([
            "-fsSL",
            "--proto",
            "=https",
            "--max-time",
            "120",
            "--user-agent",
            "Runecall-Updater",
            "-o",
        ])
        .arg(dest)
        .arg(url)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|err| format!("failed to download update: {err}"))?;
    if !status.success() {
        let _ = std::fs::remove_file(dest);
        return Err(format!("download failed ({status})"));
    }
    let meta = std::fs::metadata(dest).map_err(|err| format!("downloaded file missing: {err}"))?;
    if meta.len() == 0 || meta.len() > MAX_BINARY_BYTES {
        let _ = std::fs::remove_file(dest);
        return Err("downloaded file size is invalid".to_owned());
    }
    Ok(())
}

#[cfg(target_os = "windows")]
struct PreparedUpdate {
    version: String,
    installer: PathBuf,
}

#[cfg(target_os = "windows")]
fn prepare_if_newer(manifest_bytes: &[u8]) -> Result<Option<PreparedUpdate>, String> {
    let manifest: LatestManifest = serde_json::from_slice(manifest_bytes)
        .map_err(|err| format!("failed to parse latest.json: {err}"))?;
    let current = crate::model::APP_VERSION;
    if !is_newer_version(current, &manifest.version)? {
        return Ok(None);
    }
    let asset = manifest
        .platforms
        .get(PLATFORM_KEY)
        .ok_or_else(|| format!("release has no binary for {PLATFORM_KEY}"))?;
    if !allowed_download_url(&asset.url) {
        return Err("refusing unexpected update download URL".to_owned());
    }

    let temp_path = std::env::temp_dir().join(format!(
        "{TEMP_INSTALLER_PREFIX}{}{TEMP_INSTALLER_SUFFIX}",
        manifest.version
    ));
    let _ = std::fs::remove_file(&temp_path);
    download_file(&asset.url, &temp_path)?;

    let bytes = std::fs::read(&temp_path).map_err(|err| format!("failed to read update: {err}"))?;
    let actual = sha256_hex(&bytes);
    if !actual.eq_ignore_ascii_case(asset.sha256.trim()) {
        let _ = std::fs::remove_file(&temp_path);
        return Err("update SHA-256 verification failed".to_owned());
    }

    Ok(Some(PreparedUpdate {
        version: manifest.version,
        installer: temp_path,
    }))
}

#[cfg(target_os = "windows")]
fn run_check(retry: bool) -> Result<Option<PreparedUpdate>, String> {
    let manifest_bytes = match fetch_bytes(MANIFEST_URL, MAX_MANIFEST_BYTES) {
        Ok(bytes) => bytes,
        Err(_) if retry => {
            std::thread::sleep(RETRY_DELAY);
            fetch_bytes(MANIFEST_URL, MAX_MANIFEST_BYTES)?
        }
        Err(err) => return Err(err),
    };
    prepare_if_newer(&manifest_bytes)
}

#[cfg(target_os = "windows")]
fn launch_installer(path: &Path) -> Result<(), String> {
    std::process::Command::new(path)
        .arg("/S")
        .spawn()
        .map(|_| ())
        .map_err(|err| format!("failed to launch installer: {err}"))
}

/// Check GitHub Releases in the background. Boot checks wait briefly so logon is not slowed.
pub fn spawn_update_check(manual: bool, on_event: impl Fn(UpdateCheckEvent) + Send + 'static) {
    if cfg!(debug_assertions) || is_local_cargo_build() {
        if manual {
            on_event(UpdateCheckEvent::Finished(
                UpdateCheckResult::SkippedLocalBuild,
            ));
        }
        return;
    }
    if CHECK_IN_PROGRESS.swap(true, Ordering::SeqCst) {
        if manual {
            on_event(UpdateCheckEvent::Finished(
                UpdateCheckResult::AlreadyChecking,
            ));
        }
        return;
    }

    #[cfg(target_os = "windows")]
    {
        let on_event = std::sync::Arc::new(std::sync::Mutex::new(on_event));
        let cb = std::sync::Arc::clone(&on_event);
        let spawned = std::thread::Builder::new()
            .name("runecall-updater".to_owned())
            .spawn(move || {
                let _guard = ResetGuard;
                if !manual {
                    std::thread::sleep(STARTUP_DELAY);
                }
                let notify = |event: UpdateCheckEvent| {
                    if let Ok(callback) = cb.lock() {
                        (*callback)(event);
                    }
                };
                notify(UpdateCheckEvent::Checking);
                match run_check(!manual) {
                    Ok(Some(prepared)) => {
                        notify(UpdateCheckEvent::Installing(prepared.version));
                        std::thread::sleep(install_launch_delay());
                        match launch_installer(&prepared.installer) {
                            Ok(()) => {
                                std::thread::sleep(LAUNCH_FALLBACK_DELAY);
                                notify(UpdateCheckEvent::Launched);
                            }
                            Err(err) => {
                                notify(UpdateCheckEvent::Finished(UpdateCheckResult::Failed(err)));
                            }
                        }
                    }
                    Ok(None) => notify(UpdateCheckEvent::Finished(UpdateCheckResult::UpToDate(
                        crate::model::APP_VERSION.to_owned(),
                    ))),
                    Err(err) => notify(UpdateCheckEvent::Finished(UpdateCheckResult::Failed(err))),
                }
            });
        if spawned.is_err() {
            CHECK_IN_PROGRESS.store(false, Ordering::SeqCst);
            if let Ok(callback) = on_event.lock() {
                (*callback)(UpdateCheckEvent::Finished(UpdateCheckResult::Failed(
                    "failed to start updater thread".to_owned(),
                )));
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        CHECK_IN_PROGRESS.store(false, Ordering::SeqCst);
        if manual {
            on_event(UpdateCheckEvent::Finished(UpdateCheckResult::Failed(
                "auto-update is only supported on Windows".to_owned(),
            )));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "windows")]
    #[test]
    fn version_comparison_handles_v_prefix_and_prereleases() {
        assert!(is_newer_version("0.2.0", "0.2.1").unwrap());
        assert!(is_newer_version("0.2.0", "v0.3.0").unwrap());
        assert!(is_newer_version("0.2.0-beta.1", "0.2.0").unwrap());
        assert!(is_newer_version("0.2.0-beta.1", "0.2.0-beta.2").unwrap());
        assert!(!is_newer_version("0.2.0", "0.2.0").unwrap());
        assert!(!is_newer_version("0.3.0", "0.2.9").unwrap());
        assert!(!is_newer_version("0.2.0", "0.2.0-beta.1").unwrap());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn sha256_matches_nist_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn installer_launch_delay_covers_update_toast_duration() {
        assert!(install_launch_delay() >= crate::hud::UPDATE_TOAST_DURATION);
    }

    #[test]
    fn pending_update_marker_matches_installed_version() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pending-update.txt");
        write_pending_update(&path, "v0.5.0").unwrap();
        assert!(path.is_file());
        assert!(crate::secure_store::is_encrypted(
            &std::fs::read(&path).unwrap()
        ));
        assert_eq!(
            take_pending_update(&path, "0.5.0"),
            Some("0.5.0".to_owned())
        );
        assert!(!path.exists());

        write_pending_update(&path, "0.5.0").unwrap();
        assert_eq!(take_pending_update(&path, "0.4.0"), None);
        assert!(!path.exists());

        std::fs::write(&path, "corrupt").unwrap();
        assert_eq!(take_pending_update(&path, "0.5.0"), None);
        assert!(!path.exists());

        write_pending_update(&path, "0.6.0").unwrap();
        clear_pending_update(&path);
        assert!(!path.exists());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn allowed_download_url_restricts_to_runecall_releases() {
        assert!(allowed_download_url(
            "https://github.com/nerhZ/Runecall/releases/download/v0.3.0/runecall-0.3.0-windows-x64.exe"
        ));
        assert!(allowed_download_url(
            "https://objects.githubusercontent.com/github-production-release-asset/123"
        ));
        assert!(!allowed_download_url(
            "http://github.com/nerhZ/Runecall/releases/download/v0.3.0/runecall.exe"
        ));
        assert!(!allowed_download_url("https://evil.example/runecall.exe"));
    }
}
