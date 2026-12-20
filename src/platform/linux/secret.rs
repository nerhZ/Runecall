//! Linux local-data encryption at rest using `ChaCha20-Poly1305` AEAD.
//!
//! Uses a 32-byte per-user master key stored in the Freedesktop Secret Service via
//! `secret-tool` when available, falling back to a `0600` keyfile under
//! `$XDG_STATE_HOME/runecall/.master-key` (separate from the encrypted data directory).
//!
//! Ciphertext format:
//! `b"LC1" || nonce(12) || chacha20poly1305_ciphertext_and_tag`

use std::ffi::OsStr;
#[cfg(not(test))]
use std::fs::{self, OpenOptions};
use std::io;
#[cfg(not(test))]
use std::io::Write;
#[cfg(not(test))]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
#[cfg(not(test))]
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};

const HEADER: &[u8] = b"LC1";
const NONCE_LEN: usize = 12;
const KEY_LEN: usize = 32;

#[cfg(not(test))]
const SECRET_SERVICE_ATTR_KEY: &str = "application";
#[cfg(not(test))]
const SECRET_SERVICE_ATTR_VAL: &str = "dev.rune.runecall.master-key";

static CACHED_KEY: OnceLock<[u8; KEY_LEN]> = OnceLock::new();

/// Resolve the fallback keyfile path without ever pointing directly at the shared temp root.
fn state_keyfile_path(
    xdg_state_home: Option<&OsStr>,
    home: Option<&OsStr>,
    temp_dir: &Path,
    user: Option<&str>,
) -> PathBuf {
    if let Some(dir) = xdg_state_home.filter(|v| !v.is_empty()) {
        return PathBuf::from(dir).join("runecall").join(".master-key");
    }
    if let Some(home) = home.filter(|v| !v.is_empty()) {
        return PathBuf::from(home)
            .join(".local")
            .join("state")
            .join("runecall")
            .join(".master-key");
    }
    let user = user.filter(|u| !u.is_empty()).unwrap_or("user");
    temp_dir
        .join(format!("runecall-{user}-state"))
        .join(".master-key")
}

#[cfg(not(test))]
fn keyfile_path() -> PathBuf {
    let xdg_state_home = std::env::var_os("XDG_STATE_HOME");
    let home = std::env::var_os("HOME");
    let user = std::env::var("USER").ok();
    state_keyfile_path(
        xdg_state_home.as_deref(),
        home.as_deref(),
        &std::env::temp_dir(),
        user.as_deref(),
    )
}

#[cfg(not(test))]
fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

#[cfg(not(test))]
fn hex_decode(text: &str) -> Option<Vec<u8>> {
    let trimmed = text.trim();
    if !trimmed.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(trimmed.len() / 2);
    let bytes = trimmed.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let pair = std::str::from_utf8(&bytes[i..i + 2]).ok()?;
        out.push(u8::from_str_radix(pair, 16).ok()?);
        i += 2;
    }
    Some(out)
}

#[cfg(not(test))]
fn lookup_keyring_key() -> Option<[u8; KEY_LEN]> {
    if cfg!(test) || !super::command_exists("secret-tool") {
        return None;
    }
    let output = Command::new("secret-tool")
        .args(["lookup", SECRET_SERVICE_ATTR_KEY, SECRET_SERVICE_ATTR_VAL])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let raw = String::from_utf8(output.stdout).ok()?;
    let bytes = hex_decode(&raw)?;
    bytes.try_into().ok()
}

#[cfg(not(test))]
fn store_keyring_key(key: &[u8; KEY_LEN]) -> bool {
    if cfg!(test) || !super::command_exists("secret-tool") {
        return false;
    }
    let mut child = match Command::new("secret-tool")
        .args([
            "store",
            "--label=Runecall Local Storage Key",
            SECRET_SERVICE_ATTR_KEY,
            SECRET_SERVICE_ATTR_VAL,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(_) => return false,
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(hex_encode(key).as_bytes());
    }
    child.wait().map(|s| s.success()).unwrap_or(false)
}

#[cfg(not(test))]
fn read_keyfile() -> Option<[u8; KEY_LEN]> {
    let bytes = fs::read(keyfile_path()).ok()?;
    if bytes.len() == KEY_LEN {
        return bytes.try_into().ok();
    }
    if let Ok(text) = std::str::from_utf8(&bytes)
        && let Some(decoded) = hex_decode(text)
    {
        return decoded.try_into().ok();
    }
    None
}

#[cfg(not(test))]
fn write_keyfile(key: &[u8; KEY_LEN]) -> Result<(), String> {
    let path = keyfile_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("Could not create {}: {err}", parent.display()))?;
        let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&path)
        .map_err(|err| format!("Could not create keyfile {}: {err}", path.display()))?;
    file.write_all(key)
        .map_err(|err| format!("Could not write keyfile {}: {err}", path.display()))?;
    let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    Ok(())
}

fn load_or_create_key() -> Result<[u8; KEY_LEN], String> {
    if let Some(key) = CACHED_KEY.get() {
        return Ok(*key);
    }
    // Keep unit tests isolated from the user's real keyring and state directory.
    #[cfg(test)]
    {
        let mut key = [0u8; KEY_LEN];
        key.copy_from_slice(b"runecall-unit-test-master-key-00");
        let _ = CACHED_KEY.set(key);
        Ok(key)
    }
    #[cfg(not(test))]
    {
        let key = if let Some(k) = lookup_keyring_key() {
            k
        } else if let Some(k) = read_keyfile() {
            k
        } else {
            let mut k = [0u8; KEY_LEN];
            crate::platform::secure_random(&mut k)?;
            if !store_keyring_key(&k) {
                write_keyfile(&k)?;
            }
            k
        };
        let _ = CACHED_KEY.set(key);
        Ok(key)
    }
}

pub fn protect_with_key(key: &[u8; KEY_LEN], data: &[u8]) -> Result<Vec<u8>, String> {
    let mut nonce_bytes = [0u8; NONCE_LEN];
    crate::platform::secure_random(&mut nonce_bytes)?;
    let cipher = ChaCha20Poly1305::new(key.into());
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(
            nonce,
            Payload {
                msg: data,
                aad: HEADER,
            },
        )
        .map_err(|_| "Local storage encryption failed".to_owned())?;

    let mut out = Vec::with_capacity(HEADER.len() + NONCE_LEN + ciphertext.len());
    out.extend_from_slice(HEADER);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

pub fn unprotect_with_key(key: &[u8; KEY_LEN], data: &[u8]) -> Result<Vec<u8>, String> {
    let Some(rest) = data.strip_prefix(HEADER) else {
        return Err("Unrecognised Linux local storage ciphertext header".to_owned());
    };
    if rest.len() < NONCE_LEN + 16 {
        return Err("Truncated local storage ciphertext".to_owned());
    }
    let (nonce_bytes, ciphertext) = rest.split_at(NONCE_LEN);
    let cipher = ChaCha20Poly1305::new(key.into());
    let nonce = Nonce::from_slice(nonce_bytes);
    cipher
        .decrypt(
            nonce,
            Payload {
                msg: ciphertext,
                aad: HEADER,
            },
        )
        .map_err(|_| "Local storage authentication failed".to_owned())
}

pub fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
    let key = load_or_create_key()?;
    protect_with_key(&key, data)
}

pub fn unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    let key = load_or_create_key()?;
    unprotect_with_key(&key, data)
}

#[allow(dead_code)]
fn _ignore_io(_: io::Error) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyfile_paths_never_target_the_temp_root() {
        let temp = Path::new("/tmp");
        assert_eq!(
            state_keyfile_path(
                Some(OsStr::new("/state")),
                Some(OsStr::new("/home/alex")),
                temp,
                Some("alex"),
            ),
            PathBuf::from("/state/runecall/.master-key")
        );
        assert_eq!(
            state_keyfile_path(None, Some(OsStr::new("/home/alex")), temp, Some("alex")),
            PathBuf::from("/home/alex/.local/state/runecall/.master-key")
        );
        let fallback = state_keyfile_path(None, None, temp, Some("alex"));
        assert_eq!(
            fallback,
            PathBuf::from("/tmp/runecall-alex-state/.master-key")
        );
        assert_eq!(fallback.parent().and_then(|p| p.parent()), Some(temp));
        assert_ne!(fallback.parent(), Some(temp));
    }

    #[test]
    fn protect_and_unprotect_roundtrip_and_detect_tampering() {
        let key = [0x42u8; KEY_LEN];
        let plaintext = b"super secret clipboard entry";
        let ct1 = protect_with_key(&key, plaintext).unwrap();
        let ct2 = protect_with_key(&key, plaintext).unwrap();
        assert_ne!(ct1, ct2, "fresh nonce must produce distinct ciphertexts");
        assert!(!ct1.windows(plaintext.len()).any(|w| w == plaintext));
        assert_eq!(unprotect_with_key(&key, &ct1).unwrap(), plaintext);

        let mut tampered = ct1.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0x01;
        assert!(unprotect_with_key(&key, &tampered).is_err());

        let wrong_key = [0x99u8; KEY_LEN];
        assert!(unprotect_with_key(&wrong_key, &ct1).is_err());
    }
}
