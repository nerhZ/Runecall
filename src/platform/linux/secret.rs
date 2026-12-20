//! Linux local-data encryption at rest.
//!
//! Uses a 32-byte per-user master key stored in the Freedesktop Secret Service via
//! `secret-tool` when available, falling back to a `0600` keyfile under
//! `$XDG_DATA_HOME/runecall/.master-key` (or `RUNECALL_DATA_DIR`).
//!
//! Ciphertext format (encrypt-then-MAC, pure Rust using `sha2`):
//! `b"LS1" || nonce(16) || ctr_sha256_ciphertext(N) || hmac_sha256_tag(32)`

#[cfg(not(test))]
use std::fs::{self, OpenOptions};
use std::io;
#[cfg(not(test))]
use std::io::Write;
#[cfg(not(test))]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
#[cfg(not(test))]
use std::path::PathBuf;
#[cfg(not(test))]
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use sha2::{Digest, Sha256};

const HEADER: &[u8] = b"LS1";
const NONCE_LEN: usize = 16;
const TAG_LEN: usize = 32;
const KEY_LEN: usize = 32;

#[cfg(not(test))]
const SECRET_SERVICE_ATTR_KEY: &str = "application";
#[cfg(not(test))]
const SECRET_SERVICE_ATTR_VAL: &str = "dev.rune.runecall.master-key";

static CACHED_KEY: OnceLock<[u8; KEY_LEN]> = OnceLock::new();

#[cfg(not(test))]
fn keyfile_path() -> PathBuf {
    if let Some(dir) = std::env::var_os("RUNECALL_DATA_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(dir).join("runecall").join(".master-key");
    }
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(xdg).join("runecall").join(".master-key");
    }
    if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("runecall")
            .join(".master-key");
    }
    std::env::temp_dir().join("runecall-master-key")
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
    // Keep unit tests isolated from the user's real keyring and data directory.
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

fn derive_subkey(master: &[u8; KEY_LEN], label: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(label);
    hasher.update([0u8]);
    hasher.update(master);
    hasher.finalize().into()
}

fn xor_keystream(enc_key: &[u8; 32], nonce: &[u8; NONCE_LEN], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    for (counter, chunk) in (0_u64..).zip(data.chunks(32)) {
        let mut hasher = Sha256::new();
        hasher.update(enc_key);
        hasher.update(nonce);
        hasher.update(counter.to_le_bytes());
        let block = hasher.finalize();
        for (i, byte) in chunk.iter().enumerate() {
            out.push(byte ^ block[i]);
        }
    }
    out
}

fn hmac_sha256(key: &[u8; 32], header: &[u8], nonce: &[u8; NONCE_LEN], body: &[u8]) -> [u8; 32] {
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for (i, &b) in key.iter().enumerate() {
        ipad[i] ^= b;
        opad[i] ^= b;
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(header);
    inner.update(nonce);
    inner.update(body);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    outer.finalize().into()
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn protect_with_key(key: &[u8; KEY_LEN], data: &[u8]) -> Result<Vec<u8>, String> {
    let mut nonce = [0u8; NONCE_LEN];
    crate::platform::secure_random(&mut nonce)?;
    let enc_key = derive_subkey(key, b"runecall-enc-v1");
    let mac_key = derive_subkey(key, b"runecall-mac-v1");
    let ciphertext = xor_keystream(&enc_key, &nonce, data);
    let tag = hmac_sha256(&mac_key, HEADER, &nonce, &ciphertext);

    let mut out = Vec::with_capacity(HEADER.len() + NONCE_LEN + ciphertext.len() + TAG_LEN);
    out.extend_from_slice(HEADER);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ciphertext);
    out.extend_from_slice(&tag);
    Ok(out)
}

pub fn unprotect_with_key(key: &[u8; KEY_LEN], data: &[u8]) -> Result<Vec<u8>, String> {
    let Some(rest) = data.strip_prefix(HEADER) else {
        return Err("Unrecognised Linux local storage ciphertext header".to_owned());
    };
    if rest.len() < NONCE_LEN + TAG_LEN {
        return Err("Truncated local storage ciphertext".to_owned());
    }
    let (nonce_bytes, tail) = rest.split_at(NONCE_LEN);
    let (ciphertext, tag_bytes) = tail.split_at(tail.len() - TAG_LEN);
    let nonce: [u8; NONCE_LEN] = nonce_bytes
        .try_into()
        .map_err(|_| "Invalid nonce length".to_owned())?;
    let mac_key = derive_subkey(key, b"runecall-mac-v1");
    let expected_tag = hmac_sha256(&mac_key, HEADER, &nonce, ciphertext);
    if !constant_time_eq(tag_bytes, &expected_tag) {
        return Err("Local storage authentication failed".to_owned());
    }
    let enc_key = derive_subkey(key, b"runecall-enc-v1");
    Ok(xor_keystream(&enc_key, &nonce, ciphertext))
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
