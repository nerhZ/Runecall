//! Background and on-demand auto-updater backed by GitHub Releases.
//!
//! Fetches `latest.json` and its detached Minisign signature from the latest stable GitHub
//! release, verifies the manifest before parsing it, then verifies each downloaded artifact's
//! `.minisig` signature and SHA-256 digest against the signed manifest before installing it:
//! - Windows: runs the NSIS setup installer silently (`/S`) and quits so it can replace and
//!   relaunch Runecall.
//! - Linux: stages the verified `.tar.gz`, prepares a same-directory replacement binary, quits,
//!   and lets a detached post-exit helper atomically swap the binary and start it with the
//!   original arguments.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(target_os = "linux")]
use std::io::Read;
#[cfg(target_os = "linux")]
use std::os::unix::fs::PermissionsExt;
#[cfg(target_os = "linux")]
use std::process::{Command, Stdio};

use minisign_verify::{PublicKey, Signature};
use serde::Deserialize;

const MANIFEST_URL: &str = "https://github.com/nerhZ/Runecall/releases/latest/download/latest.json";
/// Release signing public key (Minisign Ed25519). The matching secret key signs
/// `latest.json` and every release artifact in `.github/workflows/release.yml`.
const UPDATE_PUBLIC_KEY: &str = include_str!("../minisign.pub");

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
const PLATFORM_KEY: &str = "windows-x86_64";
#[cfg(all(target_os = "windows", target_arch = "aarch64"))]
const PLATFORM_KEY: &str = "windows-aarch64";
#[cfg(all(
    target_os = "windows",
    not(any(target_arch = "x86_64", target_arch = "aarch64"))
))]
const PLATFORM_KEY: &str = "windows-unknown";
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const PLATFORM_KEY: &str = "linux-x86_64";
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
const PLATFORM_KEY: &str = "linux-aarch64";
#[cfg(all(
    target_os = "linux",
    not(any(target_arch = "x86_64", target_arch = "aarch64"))
))]
const PLATFORM_KEY: &str = "linux-unknown";
#[cfg(not(any(target_os = "windows", target_os = "linux")))]
const PLATFORM_KEY: &str = "unknown";

#[cfg(target_os = "windows")]
const TEMP_INSTALLER_PREFIX: &str = "Runecall-";
#[cfg(target_os = "windows")]
const TEMP_INSTALLER_SUFFIX: &str = "-setup.exe";

const STARTUP_DELAY: std::time::Duration = std::time::Duration::from_secs(15);
const RETRY_DELAY: std::time::Duration = std::time::Duration::from_secs(30);
const INSTALL_TOAST_MARGIN: std::time::Duration = std::time::Duration::from_millis(200);
#[cfg(target_os = "windows")]
const LAUNCH_FALLBACK_DELAY: std::time::Duration = std::time::Duration::from_secs(2);

fn install_launch_delay() -> std::time::Duration {
    crate::hud::UPDATE_TOAST_DURATION + INSTALL_TOAST_MARGIN
}
const MAX_MANIFEST_BYTES: usize = 512 * 1024;
const MAX_SIGNATURE_BYTES: usize = 16 * 1024;
const MAX_BINARY_BYTES: u64 = 128 * 1024 * 1024;
#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

static CHECK_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheckResult {
    UpToDate(String),
    SkippedLocalBuild,
    SkippedUnsupportedInstall(String),
    AlreadyChecking,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheckEvent {
    Checking,
    Installing(String),
    /// The update was applied (or its installer launched) successfully so the app can flush
    /// state and quit or relaunch cleanly.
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
    let raw = match crate::secure_store::read_to_string_with_format(
        path,
        crate::secure_store::LegacyFormat::Text,
    ) {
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

#[derive(Debug, Deserialize)]
struct LatestManifest {
    version: String,
    platforms: HashMap<String, PlatformAsset>,
}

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

/// Remove leftover Linux update archives and staging directories.
#[cfg(target_os = "linux")]
pub fn cleanup_temp_installers() {
    let Ok(updates_dir) = linux_updates_dir() else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(&updates_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if name_str.starts_with("Runecall-") || name_str.starts_with("staging-") {
            let path = entry.path();
            if path.is_dir() {
                let _ = std::fs::remove_dir_all(path);
            } else {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
pub fn cleanup_temp_installers() {}

/// Enforce HTTPS URLs pointing strictly to Runecall's GitHub Releases downloads.
pub fn allowed_download_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.starts_with("https://github.com/nerhz/runecall/releases/download/")
        || lower.starts_with("https://objects.githubusercontent.com/")
}

#[derive(Debug, PartialEq, Eq)]
struct ParsedVersion {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Option<String>,
}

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

fn compare_numeric_identifiers(a: &str, b: &str) -> std::cmp::Ordering {
    let a = a.trim_start_matches('0');
    let b = b.trim_start_matches('0');
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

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
                        let a_numeric = !sa.is_empty() && sa.bytes().all(|b| b.is_ascii_digit());
                        let b_numeric = !sb.is_empty() && sb.bytes().all(|b| b.is_ascii_digit());
                        let ord = match (a_numeric, b_numeric) {
                            (true, true) => compare_numeric_identifiers(sa, sb),
                            (true, false) => Ordering::Less,
                            (false, true) => Ordering::Greater,
                            (false, false) => sa.cmp(sb),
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
pub fn sha256_hex(input: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(input))
}

struct ResetGuard;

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

#[cfg(not(target_os = "windows"))]
fn curl_binary() -> PathBuf {
    PathBuf::from("curl")
}

fn curl_spawn_error(err: std::io::Error) -> String {
    if err.kind() == std::io::ErrorKind::NotFound {
        "curl is required for auto-updates; install curl and retry".to_owned()
    } else {
        format!("failed to run curl: {err}")
    }
}

fn fetch_bytes(url: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    let mut cmd = std::process::Command::new(curl_binary());
    cmd.args([
        "-fsSL",
        "--proto",
        "=https",
        "--max-time",
        "15",
        "--user-agent",
        "Runecall-Updater",
        url,
    ]);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = cmd.output().map_err(curl_spawn_error)?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(if stderr.is_empty() {
            format!("HTTP request failed ({})", output.status)
        } else {
            stderr
        });
    }
    if output.stdout.len() > max_bytes {
        return Err(format!("download exceeded {max_bytes} byte limit"));
    }
    Ok(output.stdout)
}

fn download_file(url: &str, dest: &Path) -> Result<(), String> {
    let mut cmd = std::process::Command::new(curl_binary());
    cmd.args([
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
    .arg(url);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let status = cmd.status().map_err(|err| match err.kind() {
        std::io::ErrorKind::NotFound => curl_spawn_error(err),
        _ => format!("failed to download update: {err}"),
    })?;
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

fn verify_minisign(data: &[u8], signature_text: &str, public_key_text: &str) -> Result<(), String> {
    let public_key = PublicKey::decode(public_key_text.trim())
        .map_err(|err| format!("invalid update public key: {err}"))?;
    let signature = Signature::decode(signature_text.trim())
        .map_err(|err| format!("invalid signature: {err}"))?;
    public_key
        .verify(data, &signature, true)
        .map_err(|err| format!("signature check failed: {err}"))
}

fn verify_manifest_signature(manifest_bytes: &[u8], signature_bytes: &[u8]) -> Result<(), String> {
    let signature = std::str::from_utf8(signature_bytes)
        .map_err(|_| "update manifest signature is not valid UTF-8".to_owned())?;
    verify_minisign(manifest_bytes, signature, UPDATE_PUBLIC_KEY)
        .map_err(|err| format!("update manifest {err}"))
}

/// Verify a downloaded release artifact's signature before trusting the manifest SHA-256.
fn verify_asset_data(
    bytes: &[u8],
    signature_bytes: &[u8],
    expected_sha256: &str,
) -> Result<(), String> {
    let signature = std::str::from_utf8(signature_bytes)
        .map_err(|_| "update artifact signature is not valid UTF-8".to_owned())?;
    verify_minisign(bytes, signature, UPDATE_PUBLIC_KEY)
        .map_err(|err| format!("update artifact {err}"))?;
    let actual = sha256_hex(bytes);
    if !actual.eq_ignore_ascii_case(expected_sha256.trim()) {
        return Err("update SHA-256 verification failed".to_owned());
    }
    Ok(())
}

fn signature_url(url: &str) -> String {
    format!("{url}.minisig")
}

fn verify_asset_bytes(bytes: &[u8], asset: &PlatformAsset) -> Result<(), String> {
    let signature_url = signature_url(&asset.url);
    if !allowed_download_url(&signature_url) {
        return Err("refusing unexpected update signature URL".to_owned());
    }
    let signature_bytes = fetch_bytes(&signature_url, MAX_SIGNATURE_BYTES)
        .map_err(|err| format!("could not download update signature: {err}"))?;
    verify_asset_data(bytes, &signature_bytes, &asset.sha256)
}

#[derive(Debug)]
struct PreparedUpdate {
    version: String,
    /// Windows: downloaded NSIS installer. Linux: extracted staging directory.
    artifact: PathBuf,
}

#[cfg(target_os = "linux")]
fn linux_state_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("XDG_STATE_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(dir).join(crate::config::app_dir_name()));
    }
    let home = std::env::var_os("HOME").filter(|v| !v.is_empty())?;
    Some(
        PathBuf::from(home)
            .join(".local")
            .join("state")
            .join(crate::config::app_dir_name()),
    )
}

#[cfg(target_os = "linux")]
fn linux_updates_dir() -> Result<PathBuf, String> {
    let dir = linux_state_dir()
        .ok_or_else(|| {
            "Could not determine a state directory (set HOME or XDG_STATE_HOME)".to_owned()
        })?
        .join("updates");
    std::fs::create_dir_all(&dir)
        .map_err(|err| format!("Could not create update directory {}: {err}", dir.display()))?;
    let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    Ok(dir)
}

/// Extract only the allowlisted update files from a verified release archive.
#[cfg(target_os = "linux")]
fn extract_linux_archive(archive: &Path, staging: &Path) -> Result<(), String> {
    let file = std::fs::File::open(archive)
        .map_err(|err| format!("Could not open update archive: {err}"))?;
    let decoder = flate2::read::GzDecoder::new(file);
    let mut tar = tar::Archive::new(decoder);
    let entries = tar
        .entries()
        .map_err(|err| format!("Could not read update archive: {err}"))?;
    for entry in entries {
        let mut entry = entry.map_err(|err| format!("Could not read update entry: {err}"))?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let path = entry
            .path()
            .map_err(|err| format!("Invalid path in update archive: {err}"))?
            .into_owned();
        let mut components = path
            .components()
            .filter(|component| !matches!(component, std::path::Component::CurDir));
        let Some(std::path::Component::Normal(name)) = components.next() else {
            continue;
        };
        if components.next().is_some() {
            return Err("Update archive contains nested paths".to_owned());
        }
        let Some(name) = name.to_str() else {
            continue;
        };
        if !matches!(name, "runecall" | "runecall.desktop" | "runecall.svg") {
            continue;
        }
        let dest = staging.join(name);
        let mut out = std::fs::File::create(&dest)
            .map_err(|err| format!("Could not create {}: {err}", dest.display()))?;
        let mut limited = (&mut entry).take(MAX_BINARY_BYTES + 1);
        let copied = std::io::copy(&mut limited, &mut out)
            .map_err(|err| format!("Could not extract {}: {err}", dest.display()))?;
        if copied > MAX_BINARY_BYTES {
            return Err("Update archive member is too large".to_owned());
        }
    }
    let binary = staging.join("runecall");
    if !binary.is_file() {
        return Err("Update archive is missing the runecall binary".to_owned());
    }
    std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755))
        .map_err(|err| format!("Could not mark updated binary executable: {err}"))?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn prepare_linux_update(
    manifest: &LatestManifest,
    asset: &PlatformAsset,
) -> Result<PreparedUpdate, String> {
    let updates_dir = linux_updates_dir()?;
    let version = manifest.version.trim().trim_start_matches('v');
    let archive = updates_dir.join(format!("Runecall-{version}.tar.gz"));
    let _ = std::fs::remove_file(&archive);
    download_file(&asset.url, &archive)?;

    let bytes =
        std::fs::read(&archive).map_err(|err| format!("failed to read update archive: {err}"))?;
    if let Err(err) = verify_asset_bytes(&bytes, asset) {
        let _ = std::fs::remove_file(&archive);
        return Err(err);
    }
    drop(bytes);

    let staging = updates_dir.join(format!("staging-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging)
        .map_err(|err| format!("Could not create update staging directory: {err}"))?;
    let _ = std::fs::set_permissions(&staging, std::fs::Permissions::from_mode(0o700));
    if let Err(err) = extract_linux_archive(&archive, &staging) {
        let _ = std::fs::remove_file(&archive);
        let _ = std::fs::remove_dir_all(&staging);
        return Err(err);
    }
    let _ = std::fs::remove_file(&archive);
    Ok(PreparedUpdate {
        version: manifest.version.clone(),
        artifact: staging,
    })
}

/// True when the executable lives inside the user's home directory.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn is_user_owned_install(exe: &Path, home: &Path) -> bool {
    exe.starts_with(home) && exe != home
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn render_desktop_entry(template: &str, exec_quoted: &str) -> String {
    let mut out = String::new();
    for line in template.lines() {
        if line == "Exec=runecall open" {
            out.push_str("Exec=");
            out.push_str(exec_quoted);
            out.push_str(" open\n");
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

#[cfg(target_os = "linux")]
fn linux_data_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    let home = std::env::var_os("HOME").filter(|v| !v.is_empty())?;
    Some(PathBuf::from(home).join(".local").join("share"))
}

#[cfg(target_os = "linux")]
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("Invalid target path {}", path.display()))?;
    let temp = parent.join(format!(
        ".{}.tmp.{}",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("runecall"),
        std::process::id()
    ));
    std::fs::write(&temp, bytes)
        .map_err(|err| format!("Could not write {}: {err}", temp.display()))?;
    if let Err(err) = std::fs::rename(&temp, path) {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("Could not replace {}: {err}", path.display()));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
const LINUX_UPDATE_HELPER: &str = r#"cat >/dev/null
if mv -f "$1" "$2"; then
  rm -rf "$3"
else
  rm -f "$1"
  rm -rf "$3"
  exit 1
fi
shift 3
exec "$@""#;

/// Validate that this Linux install can self-update before downloading anything.
#[cfg(target_os = "linux")]
fn linux_update_preflight() -> Result<PathBuf, String> {
    if std::env::var_os("APPIMAGE").is_some() {
        return Err(
            "AppImage updates are not supported; download the new release from GitHub".to_owned(),
        );
    }
    let current = std::env::current_exe()
        .map_err(|err| format!("Could not locate the running Runecall binary: {err}"))?;
    let current = current.canonicalize().unwrap_or(current);
    let home = std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| "Could not determine the home directory for the update".to_owned())?;
    let home = home.canonicalize().unwrap_or(home);
    if !is_user_owned_install(&current, &home) {
        return Err(format!(
            "Runecall is installed outside your home directory ({}); update it with your package manager",
            current.display()
        ));
    }
    crate::platform::linux::system::validate_desktop_exec_path(&current.to_string_lossy())?;
    Ok(current)
}

#[cfg(target_os = "linux")]
fn apply_linux_update_inner(prepared: &PreparedUpdate) -> Result<(), String> {
    let current = linux_update_preflight()?;
    let staging = &prepared.artifact;
    let new_binary = staging.join("runecall");
    if !new_binary.is_file() {
        return Err("Update staging is missing the runecall binary".to_owned());
    }
    let parent = current
        .parent()
        .ok_or_else(|| "Could not determine the binary directory".to_owned())?;
    // Copy beside the target before quitting so cross-filesystem, permission and disk-space
    // failures surface while the app is still running; the post-exit swap is then a same-filesystem
    // atomic rename.
    let temp_binary = parent.join(format!(".runecall.new.{}", std::process::id()));
    if let Err(err) = std::fs::copy(&new_binary, &temp_binary) {
        let _ = std::fs::remove_file(&temp_binary);
        return Err(format!("Could not stage the updated binary: {err}"));
    }
    if let Err(err) = std::fs::set_permissions(&temp_binary, std::fs::Permissions::from_mode(0o755))
    {
        let _ = std::fs::remove_file(&temp_binary);
        return Err(format!(
            "Could not mark the updated binary executable: {err}"
        ));
    }

    if let Some(data_dir) = linux_data_dir() {
        let desktop_target = data_dir.join("applications").join("runecall.desktop");
        if desktop_target.exists()
            && let Ok(template) = std::fs::read_to_string(staging.join("runecall.desktop"))
        {
            let exec =
                crate::platform::linux::system::quote_desktop_exec_arg(&current.to_string_lossy());
            let body = render_desktop_entry(&template, &exec);
            let _ = write_atomic(&desktop_target, body.as_bytes());
        }
        let icon_target = data_dir
            .join("icons")
            .join("hicolor")
            .join("scalable")
            .join("apps")
            .join("runecall.svg");
        if icon_target.exists()
            && let Ok(bytes) = std::fs::read(staging.join("runecall.svg"))
        {
            let _ = write_atomic(&icon_target, &bytes);
        }
    }

    // The helper waits on stdin until this process exits, then renames the same-directory temp
    // binary over the target and starts it. Replacing the running executable before exit would
    // make Rune's `current_exe()` resolve to a deleted path.
    let mut cmd = if crate::platform::linux::command_exists("setsid") {
        let mut c = Command::new("setsid");
        c.arg("/bin/sh");
        c
    } else {
        Command::new("/bin/sh")
    };
    cmd.arg("-c")
        .arg(LINUX_UPDATE_HELPER)
        .arg("runecall-update")
        .arg(&temp_binary)
        .arg(&current)
        .arg(staging)
        .arg(&current)
        .args(std::env::args_os().skip(1))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(err) => {
            let _ = std::fs::remove_file(&temp_binary);
            return Err(format!("Could not start the update helper: {err}"));
        }
    };
    if let Some(stdin) = child.stdin.take() {
        // Keep the write end open until this process exits; EOF wakes the helper to swap files.
        std::mem::forget(stdin);
    } else {
        let _ = child.kill();
        let _ = std::fs::remove_file(&temp_binary);
        return Err("Could not keep the update helper waiting".to_owned());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn apply_linux_update(prepared: &PreparedUpdate) -> Result<(), String> {
    let result = apply_linux_update_inner(prepared);
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&prepared.artifact);
    }
    result
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Debug)]
enum CheckOutcome {
    UpToDate,
    Prepared(PreparedUpdate),
    Unsupported(String),
}

fn parse_verified_manifest(
    manifest_bytes: &[u8],
    signature_bytes: &[u8],
) -> Result<LatestManifest, String> {
    verify_manifest_signature(manifest_bytes, signature_bytes)?;
    serde_json::from_slice(manifest_bytes)
        .map_err(|err| format!("failed to parse latest.json: {err}"))
}

fn prepare_if_newer(manifest_bytes: &[u8], signature_bytes: &[u8]) -> Result<CheckOutcome, String> {
    let manifest = parse_verified_manifest(manifest_bytes, signature_bytes)?;
    prepare_manifest_if_newer(manifest)
}

fn prepare_manifest_if_newer(manifest: LatestManifest) -> Result<CheckOutcome, String> {
    let current = crate::model::APP_VERSION;
    if !is_newer_version(current, &manifest.version)? {
        return Ok(CheckOutcome::UpToDate);
    }

    #[cfg(target_os = "windows")]
    {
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

        let bytes =
            std::fs::read(&temp_path).map_err(|err| format!("failed to read update: {err}"))?;
        if let Err(err) = verify_asset_bytes(&bytes, asset) {
            let _ = std::fs::remove_file(&temp_path);
            return Err(err);
        }

        Ok(CheckOutcome::Prepared(PreparedUpdate {
            version: manifest.version,
            artifact: temp_path,
        }))
    }

    #[cfg(target_os = "linux")]
    {
        if let Err(reason) = linux_update_preflight() {
            return Ok(CheckOutcome::Unsupported(reason));
        }
        let asset = manifest
            .platforms
            .get(PLATFORM_KEY)
            .ok_or_else(|| format!("release has no binary for {PLATFORM_KEY}"))?;
        if !allowed_download_url(&asset.url) {
            return Err("refusing unexpected update download URL".to_owned());
        }
        prepare_linux_update(&manifest, asset).map(CheckOutcome::Prepared)
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = &manifest;
        Ok(CheckOutcome::Unsupported(
            "auto-update is only supported on Windows and Linux".to_owned(),
        ))
    }
}

fn fetch_manifest(retry: bool) -> Result<(Vec<u8>, Vec<u8>), String> {
    let fetch = || -> Result<(Vec<u8>, Vec<u8>), String> {
        let manifest_bytes = fetch_bytes(MANIFEST_URL, MAX_MANIFEST_BYTES)?;
        let signature_url = signature_url(MANIFEST_URL);
        let signature_bytes = fetch_bytes(&signature_url, MAX_SIGNATURE_BYTES)
            .map_err(|err| format!("could not download update manifest signature: {err}"))?;
        Ok((manifest_bytes, signature_bytes))
    };
    match fetch() {
        Ok(pair) => Ok(pair),
        Err(_) if retry => {
            std::thread::sleep(RETRY_DELAY);
            fetch()
        }
        Err(err) => Err(err),
    }
}

fn run_check(retry: bool) -> Result<CheckOutcome, String> {
    let (manifest_bytes, signature_bytes) = fetch_manifest(retry)?;
    prepare_if_newer(&manifest_bytes, &signature_bytes)
}

#[cfg(target_os = "windows")]
fn install_prepared(prepared: &PreparedUpdate) -> Result<(), String> {
    std::process::Command::new(&prepared.artifact)
        .arg("/S")
        .spawn()
        .map(|_| ())
        .map_err(|err| format!("failed to launch installer: {err}"))?;
    std::thread::sleep(LAUNCH_FALLBACK_DELAY);
    Ok(())
}

#[cfg(target_os = "linux")]
fn install_prepared(prepared: &PreparedUpdate) -> Result<(), String> {
    apply_linux_update(prepared)
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
fn install_prepared(_prepared: &PreparedUpdate) -> Result<(), String> {
    Err("auto-update is only supported on Windows and Linux".to_owned())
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

    #[cfg(any(target_os = "windows", target_os = "linux"))]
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
                    Ok(CheckOutcome::Prepared(prepared)) => {
                        notify(UpdateCheckEvent::Installing(prepared.version.clone()));
                        std::thread::sleep(install_launch_delay());
                        match install_prepared(&prepared) {
                            Ok(()) => notify(UpdateCheckEvent::Launched),
                            Err(err) => {
                                notify(UpdateCheckEvent::Finished(UpdateCheckResult::Failed(err)));
                            }
                        }
                    }
                    Ok(CheckOutcome::UpToDate) => notify(UpdateCheckEvent::Finished(
                        UpdateCheckResult::UpToDate(crate::model::APP_VERSION.to_owned()),
                    )),
                    Ok(CheckOutcome::Unsupported(reason)) => notify(UpdateCheckEvent::Finished(
                        UpdateCheckResult::SkippedUnsupportedInstall(reason),
                    )),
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

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        CHECK_IN_PROGRESS.store(false, Ordering::SeqCst);
        if manual {
            on_event(UpdateCheckEvent::Finished(UpdateCheckResult::Failed(
                "auto-update is only supported on Windows and Linux".to_owned(),
            )));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn user_owned_install_check_rejects_system_paths() {
        let home = Path::new("/home/alex");
        assert!(is_user_owned_install(
            Path::new("/home/alex/.local/bin/runecall"),
            home
        ));
        assert!(is_user_owned_install(
            Path::new("/home/alex/bin/runecall"),
            home
        ));
        assert!(!is_user_owned_install(Path::new("/usr/bin/runecall"), home));
        assert!(!is_user_owned_install(
            Path::new("/home/alex2/runecall"),
            home
        ));
        assert!(!is_user_owned_install(home, home));
    }

    #[test]
    fn desktop_entry_renderer_quotes_absolute_exec_path() {
        let template = "[Desktop Entry]\nType=Application\nExec=runecall open\nIcon=runecall\n";
        let rendered = render_desktop_entry(template, "\"/home/alex/My Apps/runecall\"");
        assert!(rendered.contains("Exec=\"/home/alex/My Apps/runecall\" open\n"));
        assert!(rendered.contains("Icon=runecall\n"));
        assert!(!rendered.contains("Exec=runecall open"));
    }

    const TEST_PUBLIC_KEY: &str = "untrusted comment: minisign public key E7620F1842B4E81F\nRWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3";
    const TEST_PREHASHED_SIG: &str = "untrusted comment: signature from minisign secret key\nRUQf6LRCGA9i559r3g7V1qNyJDApGip8MfqcadIgT9CuhV3EMhHoN1mGTkUidF/z7SrlQgXdy8ofjb7bNJJylDOocrCo8KLzZwo=\ntrusted comment: timestamp:1556193335\tfile:test\ny/rUw2y8/hOUYjZU71eHp/Wo1KZ40fGy2VJEDl34XMJM+TX48Ss/17u3IvIfbVR1FkZZSNCisQbuQY+bHwhEBg==";
    const TEST_LEGACY_SIG: &str = "untrusted comment: signature from minisign secret key\nRWQf6LRCGA9i59SLOFxz6NxvASXDJeRtuZykwQepbDEGt87ig1BNpWaVWuNrm73YiIiJbq71Wi+dP9eKL8OC351vwIasSSbXxwA=\ntrusted comment: timestamp:1555779966\tfile:test\nQtKMXWyYcwdpZAlPF7tE2ENJkRd1ujvKjlj1m9RtHTBnZPa5WKU5uWRs5GoP5M/VqE81QFuMKI5k/SfNQUaOAA==";

    const MANIFEST_FIXTURE: &[u8] = br#"{"version":"0.0.1","platforms":{}}"#;
    const MANIFEST_SIGNATURE: &str = "untrusted comment: signature from minisign secret key\nRUR6ltBxDpWtV9KZjt1QmNBAR37cphppDEgocT/mW5DXEikVcUARk1Q52HOMnwrRbaQJLPjrde97W45I4aeZNMitKRvY2X3zfQk=\ntrusted comment: timestamp:1797950235\tfile:fixture-manifest.json\thashed\nBDWcukqlUmpv2Ww7KVvne1LydF1F+S+YlnXl+3uyBvJhYIjBQaIjWmpF5iPap26YHjailWiruVQHqGEhMfnNDA==";

    const ARTIFACT_FIXTURE: &[u8] = b"runecall-test-artifact";
    const ARTIFACT_SIGNATURE: &str = "untrusted comment: signature from minisign secret key\nRUR6ltBxDpWtV0AAN4AZfXDGILMPKHc+FNx93T9siVTD6W946zWC/cyrhRGd+jya5iO+fZLJor5ieFl3DeZLgj4FFuV+viRLLAs=\ntrusted comment: timestamp:1797950235\tfile:fixture-artifact.bin\thashed\nvfO1Og6Qn6c8HZvUsrf4P06Zv8kiBvefRPM57GRv3VL3eI/i8q8h/DkaEnXQHN5azdWpmB1MTtJv9T5slaZ9BQ==";
    const ARTIFACT_SHA256: &str =
        "58fdd8e3666c59ab812c734477cc7af4fe621fe36c1a658395cf8134d0d0d7ca";

    #[test]
    fn embedded_update_public_key_is_valid_minisign() {
        assert!(PublicKey::decode(UPDATE_PUBLIC_KEY.trim()).is_ok());
    }

    #[test]
    fn minisign_verification_accepts_prehashed_and_legacy_signatures() {
        assert!(verify_minisign(b"test", TEST_PREHASHED_SIG, TEST_PUBLIC_KEY).is_ok());
        assert!(verify_minisign(b"test", TEST_LEGACY_SIG, TEST_PUBLIC_KEY).is_ok());
        let err = verify_minisign(b"Test", TEST_PREHASHED_SIG, TEST_PUBLIC_KEY).unwrap_err();
        assert!(err.contains("signature check failed"), "{err}");
        assert!(verify_minisign(b"test", "not a signature", TEST_PUBLIC_KEY).is_err());
    }

    #[test]
    fn manifest_signature_is_checked_before_parsing() {
        assert!(matches!(
            prepare_if_newer(MANIFEST_FIXTURE, MANIFEST_SIGNATURE.as_bytes()),
            Ok(CheckOutcome::UpToDate)
        ));

        let tampered = br#"{"version":"9.9.9","platforms":{}}"#;
        let err = prepare_if_newer(tampered, MANIFEST_SIGNATURE.as_bytes()).unwrap_err();
        assert!(err.contains("update manifest"), "{err}");
        assert!(err.contains("signature"), "{err}");

        // Malformed JSON with an invalid signature must fail signature verification before parsing.
        let err = prepare_if_newer(b"not json", MANIFEST_SIGNATURE.as_bytes()).unwrap_err();
        assert!(err.contains("signature"), "{err}");
        assert!(!err.contains("failed to parse"), "{err}");

        let err = prepare_if_newer(MANIFEST_FIXTURE, b"garbage").unwrap_err();
        assert!(err.contains("update manifest"), "{err}");
        assert!(err.contains("signature"), "{err}");
    }

    #[test]
    fn artifact_signature_is_verified_before_sha256() {
        assert!(
            verify_asset_data(
                ARTIFACT_FIXTURE,
                ARTIFACT_SIGNATURE.as_bytes(),
                ARTIFACT_SHA256
            )
            .is_ok()
        );

        // Tampered bytes fail the signature check even before comparing the manifest digest.
        let mut tampered = ARTIFACT_FIXTURE.to_vec();
        tampered.push(b'!');
        let err = verify_asset_data(&tampered, ARTIFACT_SIGNATURE.as_bytes(), ARTIFACT_SHA256)
            .unwrap_err();
        assert!(err.contains("update artifact"), "{err}");
        assert!(err.contains("signature"), "{err}");
        assert!(!err.contains("SHA-256"), "{err}");

        // A valid signature with a mismatched manifest digest still fails SHA-256 verification.
        let err =
            verify_asset_data(ARTIFACT_FIXTURE, ARTIFACT_SIGNATURE.as_bytes(), "0000").unwrap_err();
        assert_eq!(err, "update SHA-256 verification failed");

        let err =
            verify_asset_data(ARTIFACT_FIXTURE, b"not a signature", ARTIFACT_SHA256).unwrap_err();
        assert!(err.contains("update artifact"), "{err}");
    }

    #[test]
    fn artifact_signature_url_appends_minisig_suffix() {
        let url = "https://github.com/nerhZ/Runecall/releases/download/v1.0.0/Runecall_1.0.0_x64-setup.exe";
        let sig = signature_url(url);
        assert_eq!(sig, format!("{url}.minisig"));
        assert!(allowed_download_url(&sig));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_archive_extracts_only_allowlisted_files() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("update.tar.gz");
        {
            let file = std::fs::File::create(&archive).unwrap();
            let encoder = flate2::write::GzEncoder::new(file, flate2::Compression::default());
            let mut builder = tar::Builder::new(encoder);
            let files: [(&str, &[u8]); 4] = [
                ("runecall", b"#!/bin/sh\nexit 0\n"),
                ("runecall.desktop", b"Exec=runecall open\n"),
                ("runecall.svg", b"<svg/>"),
                ("install.sh", b"ignored"),
            ];
            for (name, data) in files {
                let mut header = tar::Header::new_gnu();
                header.set_path(name).unwrap();
                header.set_size(data.len() as u64);
                header.set_mode(0o644);
                header.set_cksum();
                builder.append(&header, data).unwrap();
            }
            builder.into_inner().unwrap().finish().unwrap();
        }
        let staging = dir.path().join("staging");
        std::fs::create_dir_all(&staging).unwrap();
        extract_linux_archive(&archive, &staging).unwrap();
        assert!(staging.join("runecall").is_file());
        assert!(staging.join("runecall.desktop").is_file());
        assert!(staging.join("runecall.svg").is_file());
        assert!(!staging.join("install.sh").exists());
    }

    #[test]
    fn regression_large_prerelease_numbers_compare_numerically() {
        assert!(
            is_newer_version(
                "1.0.0-alpha.99999999999999999999",
                "1.0.0-alpha.100000000000000000000"
            )
            .unwrap()
        );
    }
}
