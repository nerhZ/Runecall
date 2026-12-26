//! Encrypted local-storage helpers backed by Windows DPAPI.
//!
//! Files written through this module carry a small magic prefix followed by DPAPI ciphertext.
//! Existing plaintext files are still readable for backwards-compatible migration and are
//! re-encrypted on the next save.

use std::fs;
use std::io::{self, Read};
use std::path::Path;

pub const MAGIC: &[u8] = b"RNCDPAPI1";

pub fn is_encrypted(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}

pub fn encrypt_bytes(plaintext: &[u8]) -> Result<Vec<u8>, String> {
    let cipher = crate::platform::dpapi_protect(plaintext)?;
    let mut out = Vec::with_capacity(MAGIC.len() + cipher.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&cipher);
    Ok(out)
}

#[cfg(target_os = "linux")]
fn linux_payload_authentication(data: &[u8]) -> Option<bool> {
    let payload = data.get(MAGIC.len()..)?;
    if !payload.starts_with(b"LC1") {
        return None;
    }
    Some(crate::platform::dpapi_unprotect(payload).is_ok())
}

fn has_damaged_magic(data: &[u8]) -> bool {
    if data.len() < MAGIC.len() {
        return false;
    }
    let mismatches = data[..MAGIC.len()]
        .iter()
        .zip(MAGIC)
        .filter(|(actual, expected)| actual != expected)
        .count();
    if mismatches == 0 {
        return false;
    }
    #[cfg(target_os = "linux")]
    if let Some(authentic) = linux_payload_authentication(data) {
        // Fail closed for a near-matching header even if the payload is also damaged.
        // If every outer byte changed, require successful payload authentication before
        // rejecting the data; this preserves unrelated legacy plaintext containing LC1.
        return authentic || mismatches < MAGIC.len();
    }
    mismatches <= 1
}

pub fn decrypt_bytes(data: &[u8]) -> Result<Vec<u8>, String> {
    match data.strip_prefix(MAGIC) {
        Some(cipher) => crate::platform::dpapi_unprotect(cipher),
        None if has_damaged_magic(data) => Err("encrypted data has a damaged header".to_owned()),
        None => Ok(data.to_vec()),
    }
}

/// Read and decrypt a local file. Returns `None` when the file does not exist.
pub fn read_bytes(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let data = match fs::read(path) {
        Ok(data) => data,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("Could not read {}: {err}", path.display())),
    };
    decrypt_bytes(&data)
        .map(Some)
        .map_err(|err| format!("Could not decrypt {}: {err}", path.display()))
}

/// Read, decrypt, and decode a UTF-8 local file. Returns `None` when the file does not exist.
pub fn read_to_string(path: &Path) -> Result<Option<String>, String> {
    let Some(bytes) = read_bytes(path)? else {
        return Ok(None);
    };
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|err| format!("Could not read {}: {err}", path.display()))
}

/// Encrypt plaintext bytes and atomically replace `path`.
pub fn write_encrypted(path: &Path, plaintext: &[u8]) -> Result<(), String> {
    let encrypted = encrypt_bytes(plaintext)?;
    crate::config::write_atomic_bytes(path, &encrypted)
}

/// Whether an existing file still needs legacy plaintext migration. Reads a small header
/// first, loading the payload only for ambiguous Linux headers so ordinary startup checks
/// do not load every encrypted data file and image into memory.
pub fn needs_plaintext_migration(path: &Path) -> Result<bool, String> {
    let mut file = match fs::File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(format!("Could not read {}: {err}", path.display())),
    };
    // Include the Linux inner ciphertext marker so damaged outer headers can be
    // distinguished from legacy plaintext without reading the whole file.
    let mut header = [0u8; MAGIC.len() + 3];
    let mut filled = 0;
    while filled < header.len() {
        match file.read(&mut header[filled..]) {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(format!("Could not read {}: {err}", path.display())),
        }
    }
    let is_empty = filled == 0;
    let is_encrypted = filled >= MAGIC.len() && header[..MAGIC.len()] == MAGIC[..];
    if filled >= MAGIC.len() && !is_encrypted {
        if has_damaged_magic(&header[..filled]) {
            return Err("encrypted data has a damaged header".to_owned());
        }
        #[cfg(target_os = "linux")]
        if filled >= MAGIC.len() + 3 && header[MAGIC.len()..].starts_with(b"LC1") {
            // The short header cannot authenticate the payload. Read it only for
            // this rare near-header case, then verify it before migrating as plaintext.
            let data = fs::read(path)
                .map_err(|err| format!("Could not read {}: {err}", path.display()))?;
            if has_damaged_magic(&data) {
                return Err("encrypted data has a damaged header".to_owned());
            }
        }
    }
    Ok(!(is_empty || is_encrypted))
}

/// Encrypt an existing legacy plaintext file in place. Missing or already-encrypted files are
/// left alone. The raw bytes are preserved so parse errors still surface through normal loaders.
pub fn migrate_file_if_plaintext(path: &Path) -> Result<bool, String> {
    if !needs_plaintext_migration(path)? {
        return Ok(false);
    }
    let data = match fs::read(path) {
        Ok(data) => data,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(format!("Could not read {}: {err}", path.display())),
    };
    if data.is_empty() || is_encrypted(&data) {
        return Ok(false);
    }
    write_encrypted(path, &data)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn regression_linux_damaged_magic_with_three_changes_is_rejected() {
        let mut encrypted = encrypt_bytes(b"secret").unwrap();
        for byte in &mut encrypted[..3] {
            *byte ^= 0x01;
        }
        assert!(decrypt_bytes(&encrypted).is_err());

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("damaged-three");
        fs::write(&path, encrypted).unwrap();
        assert!(needs_plaintext_migration(&path).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn regression_linux_unauthentic_payload_is_not_migrated() {
        let mut encrypted = encrypt_bytes(b"secret").unwrap();
        encrypted[0] ^= 0x01;
        encrypted[1] ^= 0x01;
        let last = encrypted.len() - 1;
        encrypted[last] ^= 0x01;
        assert!(decrypt_bytes(&encrypted).is_err());

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("damaged-payload");
        fs::write(&path, encrypted).unwrap();
        assert!(needs_plaintext_migration(&path).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn regression_linux_plaintext_with_inner_marker_remains_legacy() {
        let plaintext = br#"{"a":"xxxLC1"}"#;
        assert_eq!(decrypt_bytes(plaintext).unwrap(), plaintext);

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy");
        fs::write(&path, plaintext).unwrap();
        assert!(needs_plaintext_migration(&path).unwrap());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn regression_linux_damaged_magic_with_two_changes_is_rejected() {
        let mut encrypted = encrypt_bytes(b"secret").unwrap();
        encrypted[0] ^= 0x01;
        encrypted[1] ^= 0x01;
        assert!(decrypt_bytes(&encrypted).is_err());

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("damaged");
        fs::write(&path, encrypted).unwrap();
        assert!(needs_plaintext_migration(&path).is_err());
    }

    #[test]
    fn encrypted_file_roundtrips_and_plaintext_legacy_is_readable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.json");
        let plaintext = br#"{"hello":"world","secret":"value"}"#;
        write_encrypted(&path, plaintext).unwrap();
        let raw = fs::read(&path).unwrap();
        assert!(is_encrypted(&raw));
        assert!(
            !raw.windows(plaintext.len()).any(|w| w == plaintext),
            "ciphertext must not contain plaintext"
        );
        assert_eq!(read_bytes(&path).unwrap().unwrap(), plaintext);
        assert_eq!(
            read_to_string(&path).unwrap().unwrap(),
            String::from_utf8_lossy(plaintext)
        );

        // Legacy plaintext files remain readable for migration.
        let legacy = dir.path().join("legacy.json");
        fs::write(&legacy, plaintext).unwrap();
        assert_eq!(read_bytes(&legacy).unwrap().unwrap(), plaintext);
        assert!(
            read_bytes(&dir.path().join("missing.json"))
                .unwrap()
                .is_none()
        );

        // Corrupted ciphertext fails rather than returning garbage.
        let mut corrupted = raw;
        let last = corrupted.len() - 1;
        corrupted[last] ^= 0xff;
        fs::write(&path, corrupted).unwrap();
        assert!(read_bytes(&path).is_err());
    }

    #[test]
    fn migrates_legacy_plaintext_files_once_without_changing_content() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy.json");
        let plaintext = br#"{"version":1,"entries":["secret"]}"#;
        fs::write(&path, plaintext).unwrap();
        assert!(migrate_file_if_plaintext(&path).unwrap());
        let encrypted = fs::read(&path).unwrap();
        assert!(is_encrypted(&encrypted));
        assert_eq!(decrypt_bytes(&encrypted).unwrap(), plaintext);
        assert!(
            !migrate_file_if_plaintext(&path).unwrap(),
            "already encrypted files are left alone"
        );
        assert!(!needs_plaintext_migration(&path).unwrap());
        assert!(!migrate_file_if_plaintext(&dir.path().join("missing.json")).unwrap());

        // Short plaintext files still migrate; empty files are left untouched.
        let short = dir.path().join("short.json");
        fs::write(&short, b"abc").unwrap();
        assert!(needs_plaintext_migration(&short).unwrap());
        assert!(migrate_file_if_plaintext(&short).unwrap());
        assert!(is_encrypted(&fs::read(&short).unwrap()));
        let empty = dir.path().join("empty.json");
        fs::write(&empty, b"").unwrap();
        assert!(!needs_plaintext_migration(&empty).unwrap());
        assert!(!migrate_file_if_plaintext(&empty).unwrap());
    }

    #[test]
    fn regression_damaged_magic_is_rejected() {
        let mut encrypted = encrypt_bytes(b"secret").unwrap();
        encrypted[0] ^= 0x01;
        assert!(decrypt_bytes(&encrypted).is_err());
    }
}
