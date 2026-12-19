//! Background and on-demand auto-updater backed by GitHub Releases.
//!
//! Fetches `latest.json` from the latest stable GitHub release, verifies the
//! downloaded NSIS setup installer's SHA-256 digest against the manifest, and
//! runs it silently (`/S`) so it replaces and relaunches Runecall cleanly.

use std::collections::HashMap;
#[cfg(target_os = "windows")]
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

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

const TEMP_INSTALLER_PREFIX: &str = "Runecall-";
const TEMP_INSTALLER_SUFFIX: &str = "-setup.exe";

#[cfg(target_os = "windows")]
const STARTUP_DELAY: std::time::Duration = std::time::Duration::from_secs(15);
#[cfg(target_os = "windows")]
const RETRY_DELAY: std::time::Duration = std::time::Duration::from_secs(30);
#[cfg(target_os = "windows")]
const MAX_MANIFEST_BYTES: usize = 512 * 1024;
#[cfg(target_os = "windows")]
const MAX_BINARY_BYTES: u64 = 128 * 1024 * 1024;
#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

static CHECK_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheckResult {
    UpToDate(String),
    Installing(String),
    SkippedLocalBuild,
    AlreadyChecking,
    Failed(String),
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
    lower.contains("\\target\\debug\\") || lower.contains("\\target\\release\\")
}

/// Remove any leftover `Runecall-*-setup.exe` installers from `%TEMP%`.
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
pub fn is_newer_version(current_version: &str, remote_version: &str) -> Result<bool, String> {
    let cur = parse_version(current_version)?;
    let rem = parse_version(remote_version)?;
    let core_ord = (rem.major, rem.minor, rem.patch).cmp(&(cur.major, cur.minor, cur.patch));
    if core_ord != std::cmp::Ordering::Equal {
        return Ok(core_ord == std::cmp::Ordering::Greater);
    }
    Ok(cmp_prerelease(&rem.pre, &cur.pre) == std::cmp::Ordering::Greater)
}

/// Compute lowercase hex SHA-256 digest (FIPS 180-4) without external dependencies.
pub fn sha256_hex(input: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (input.len() as u64).wrapping_mul(8);
    let mut msg = input.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 64];
    for chunk in msg.as_chunks::<64>().0 {
        for (i, slot) in w.iter_mut().take(16).enumerate() {
            let j = i * 4;
            *slot = u32::from_be_bytes([chunk[j], chunk[j + 1], chunk[j + 2], chunk[j + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write as _;
        let _ = write!(out, "{word:08x}");
    }
    out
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
fn apply_if_newer(manifest_bytes: &[u8]) -> Result<Option<String>, String> {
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

    std::process::Command::new(&temp_path)
        .arg("/S")
        .spawn()
        .map_err(|err| format!("failed to launch installer: {err}"))?;

    Ok(Some(manifest.version))
}

#[cfg(target_os = "windows")]
fn run_check(retry: bool) -> Result<Option<String>, String> {
    let manifest_bytes = match fetch_bytes(MANIFEST_URL, MAX_MANIFEST_BYTES) {
        Ok(bytes) => bytes,
        Err(_) if retry => {
            std::thread::sleep(RETRY_DELAY);
            fetch_bytes(MANIFEST_URL, MAX_MANIFEST_BYTES)?
        }
        Err(err) => return Err(err),
    };
    apply_if_newer(&manifest_bytes)
}

/// Check GitHub Releases in the background. Boot checks wait briefly so logon is not slowed.
pub fn spawn_update_check(
    manual: bool,
    on_result: impl FnOnce(UpdateCheckResult) + Send + 'static,
) {
    if cfg!(debug_assertions) || is_local_cargo_build() {
        if manual {
            on_result(UpdateCheckResult::SkippedLocalBuild);
        }
        return;
    }
    if CHECK_IN_PROGRESS.swap(true, Ordering::SeqCst) {
        if manual {
            on_result(UpdateCheckResult::AlreadyChecking);
        }
        return;
    }

    #[cfg(target_os = "windows")]
    {
        let on_result = std::sync::Arc::new(std::sync::Mutex::new(Some(on_result)));
        let cb = std::sync::Arc::clone(&on_result);
        let spawned = std::thread::Builder::new()
            .name("runecall-updater".to_owned())
            .spawn(move || {
                let _guard = ResetGuard;
                if !manual {
                    std::thread::sleep(STARTUP_DELAY);
                }
                let notify = |res: UpdateCheckResult| {
                    if let Ok(mut slot) = cb.lock()
                        && let Some(f) = slot.take()
                    {
                        f(res);
                    }
                };
                match run_check(!manual) {
                    Ok(Some(version)) => notify(UpdateCheckResult::Installing(version)),
                    Ok(None) => {
                        if manual {
                            notify(UpdateCheckResult::UpToDate(
                                crate::model::APP_VERSION.to_owned(),
                            ));
                        }
                    }
                    Err(err) => {
                        if manual {
                            notify(UpdateCheckResult::Failed(err));
                        }
                    }
                }
            });
        if spawned.is_err() {
            CHECK_IN_PROGRESS.store(false, Ordering::SeqCst);
            if manual
                && let Ok(mut slot) = on_result.lock()
                && let Some(f) = slot.take()
            {
                f(UpdateCheckResult::Failed(
                    "failed to start updater thread".to_owned(),
                ));
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        CHECK_IN_PROGRESS.store(false, Ordering::SeqCst);
        if manual {
            on_result(UpdateCheckResult::Failed(
                "auto-update is only supported on Windows".to_owned(),
            ));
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
