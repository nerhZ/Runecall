//! Encrypted local-storage helpers backed by Windows DPAPI.
//!
//! Files written through this module carry a small magic prefix followed by DPAPI ciphertext.
//! Existing plaintext files are still readable for backwards-compatible migration and are
//! re-encrypted on the next save.

use std::fs;
use std::io::{self, Read};
use std::path::Path;

pub const MAGIC: &[u8] = b"RNCDPAPI1";
const UNSUPPORTED_LEGACY: &str =
    "data is neither a valid encrypted envelope nor a supported legacy format";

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LegacyFormat {
    /// Accept the legacy formats supported by the generic byte API: JSON,
    /// strict UTF-8 text, and structurally complete PNG images.
    Auto,
    Json,
    Text,
    Png,
}

impl LegacyFormat {
    fn validates(self, data: &[u8]) -> bool {
        match self {
            Self::Auto => is_valid_json(data) || is_valid_text(data) || is_valid_png(data),
            Self::Json => is_valid_json(data),
            Self::Text => is_valid_text(data),
            Self::Png => is_valid_png(data),
        }
    }
}

#[derive(Debug)]
enum Classification {
    Encrypted(Vec<u8>),
    Legacy,
    Damaged(&'static str),
}

fn validator_for(format: LegacyFormat) -> impl Fn(&[u8]) -> bool {
    move |data| format.validates(data)
}

fn is_valid_json(data: &[u8]) -> bool {
    serde_json::from_slice::<serde_json::Value>(data).is_ok()
}

fn is_valid_text(data: &[u8]) -> bool {
    std::str::from_utf8(data).is_ok_and(|text| {
        text.chars()
            .all(|ch| !ch.is_control() || matches!(ch, '\n' | '\r' | '\t'))
    })
}

/// Validate the complete PNG chunk stream, including every CRC and the final
/// IEND boundary. This avoids treating an arbitrary binary prefix as legacy
/// image data while keeping validation allocation-free.
fn is_valid_png(data: &[u8]) -> bool {
    const SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if !data.starts_with(SIGNATURE) {
        return false;
    }

    let mut pos = SIGNATURE.len();
    let mut seen_ihdr = false;
    let mut seen_plte = false;
    let mut seen_idat = false;
    let mut idat_ended = false;
    let mut ihdr_color = None;
    let mut ihdr_depth = None;
    while pos < data.len() {
        if data.len() - pos < 12 {
            return false;
        }
        let length = u32::from_be_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
        let chunk_type = &data[pos + 4..pos + 8];
        if !chunk_type.iter().all(|byte| byte.is_ascii_alphabetic()) {
            return false;
        }
        let Some(data_end) = pos
            .checked_add(8)
            .and_then(|value| value.checked_add(length))
        else {
            return false;
        };
        let Some(chunk_end) = data_end.checked_add(4) else {
            return false;
        };
        if chunk_end > data.len() {
            return false;
        }
        let expected_crc = u32::from_be_bytes(data[data_end..chunk_end].try_into().unwrap());
        if crc32fast::hash(&data[pos + 4..data_end]) != expected_crc {
            return false;
        }

        let is_idat = chunk_type == b"IDAT";
        if seen_idat && !is_idat {
            idat_ended = true;
        }
        if is_idat && idat_ended {
            return false;
        }

        if !seen_ihdr {
            if chunk_type != b"IHDR" || length != 13 {
                return false;
            }
            let ihdr = &data[pos + 8..data_end];
            let width = u32::from_be_bytes(ihdr[0..4].try_into().unwrap());
            let height = u32::from_be_bytes(ihdr[4..8].try_into().unwrap());
            let depth = ihdr[8];
            let color = ihdr[9];
            let valid_depth = match color {
                0 => matches!(depth, 1 | 2 | 4 | 8 | 16),
                2 => matches!(depth, 8 | 16),
                3 => matches!(depth, 1 | 2 | 4 | 8),
                4 | 6 => matches!(depth, 8 | 16),
                _ => false,
            };
            if width == 0
                || height == 0
                || !valid_depth
                || ihdr[10] != 0
                || ihdr[11] != 0
                || ihdr[12] > 1
            {
                return false;
            }
            ihdr_color = Some(color);
            ihdr_depth = Some(depth);
            seen_ihdr = true;
        } else if chunk_type == b"IHDR" {
            return false;
        }

        if chunk_type == b"PLTE" {
            let valid_length = length > 0 && length <= 768 && length.is_multiple_of(3);
            let forbidden_color = matches!(ihdr_color, Some(0) | Some(4));
            let too_many_entries = ihdr_color == Some(3)
                && ihdr_depth.is_some_and(|depth| length / 3 > (1usize << depth));
            if seen_plte || seen_idat || forbidden_color || !valid_length || too_many_entries {
                return false;
            }
            seen_plte = true;
        }
        if chunk_type == b"IDAT" {
            if ihdr_color == Some(3) && !seen_plte {
                return false;
            }
            seen_idat = true;
        }
        if chunk_type == b"IEND" {
            return length == 0 && seen_idat && chunk_end == data.len();
        }
        pos = chunk_end;
    }
    false
}

#[cfg(any(windows, target_os = "linux"))]
fn payload_probe(data: &[u8]) -> Option<Result<Vec<u8>, String>> {
    let payload = data.get(MAGIC.len()..)?;
    Some(crate::platform::dpapi_unprotect(payload))
}

#[cfg(any(test, not(any(windows, target_os = "linux"))))]
fn identity_payload_probe(data: &[u8]) -> Option<Result<Vec<u8>, String>> {
    // The fallback codec is the identity function. Only an exact outer header
    // identifies its output; probing every nonexact input would make all
    // sufficiently long legacy documents look like damaged encrypted headers.
    data.strip_prefix(MAGIC).map(|payload| Ok(payload.to_vec()))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn payload_probe(data: &[u8]) -> Option<Result<Vec<u8>, String>> {
    identity_payload_probe(data)
}

fn has_ciphertext_structure(data: &[u8]) -> bool {
    data.get(MAGIC.len()..)
        .is_some_and(crate::platform::dpapi_has_ciphertext_structure)
}

/// Classify the complete byte stream. Header mismatch counts are intentionally
/// absent: an authentic payload, a complete ciphertext envelope, or a strict
/// legacy validator must determine the result instead.
fn classify(data: &[u8], legacy_validator: &dyn Fn(&[u8]) -> bool) -> Classification {
    if !data.is_empty() && data.len() < MAGIC.len() && MAGIC.starts_with(data) {
        return Classification::Damaged("encrypted data has a truncated header");
    }
    let probe = payload_probe(data);
    if data.starts_with(MAGIC) {
        return match probe {
            Some(Ok(plaintext)) => Classification::Encrypted(plaintext),
            _ => Classification::Damaged("encrypted data has a damaged payload"),
        };
    }
    if matches!(probe, Some(Ok(_))) {
        return Classification::Damaged("encrypted data has a damaged header");
    }
    if has_ciphertext_structure(data) {
        return Classification::Damaged("encrypted data has a damaged header or payload");
    }
    if legacy_validator(data) {
        return Classification::Legacy;
    }
    Classification::Damaged(UNSUPPORTED_LEGACY)
}

fn decrypt_with(data: &[u8], legacy_validator: &dyn Fn(&[u8]) -> bool) -> Result<Vec<u8>, String> {
    match classify(data, legacy_validator) {
        Classification::Encrypted(plaintext) => Ok(plaintext),
        Classification::Legacy => Ok(data.to_vec()),
        Classification::Damaged(message) => Err(message.to_owned()),
    }
}

pub fn decrypt_bytes(data: &[u8]) -> Result<Vec<u8>, String> {
    decrypt_bytes_with_format(data, LegacyFormat::Auto)
}

pub fn decrypt_bytes_with_format(data: &[u8], format: LegacyFormat) -> Result<Vec<u8>, String> {
    match format {
        LegacyFormat::Auto => decrypt_with(data, &validator_for(LegacyFormat::Auto)),
        _ => decrypt_bytes_with_validator(data, validator_for(format)),
    }
}

pub fn decrypt_bytes_with_validator<F>(data: &[u8], validator: F) -> Result<Vec<u8>, String>
where
    F: Fn(&[u8]) -> bool,
{
    decrypt_with(data, &validator)
}

fn read_file(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::read(path) {
        Ok(data) => Ok(Some(data)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(format!("Could not read {}: {err}", path.display())),
    }
}

fn map_decrypt_read(
    path: &Path,
    result: Result<Vec<u8>, String>,
) -> Result<Option<Vec<u8>>, String> {
    result
        .map(Some)
        .map_err(|err| format!("Could not decrypt {}: {err}", path.display()))
}

fn read_with(
    path: &Path,
    legacy_validator: &dyn Fn(&[u8]) -> bool,
) -> Result<Option<Vec<u8>>, String> {
    let Some(data) = read_file(path)? else {
        return Ok(None);
    };
    map_decrypt_read(path, decrypt_with(&data, legacy_validator))
}

/// Read and decrypt a local file. Returns `None` when the file does not exist.
pub fn read_bytes(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let Some(data) = read_file(path)? else {
        return Ok(None);
    };
    map_decrypt_read(path, decrypt_bytes(&data))
}

pub fn read_bytes_with_format(
    path: &Path,
    format: LegacyFormat,
) -> Result<Option<Vec<u8>>, String> {
    match format {
        LegacyFormat::Auto => read_bytes(path),
        _ => read_with(path, &validator_for(format)),
    }
}

/// Validate an existing stored file (encrypted or legacy plaintext) once without returning its
/// bytes. Missing files return `Ok(true)`; damaged files return `Err(...)`.
pub fn validate_stored_bytes<F>(path: &Path, validator: F) -> Result<bool, String>
where
    F: Fn(&[u8]) -> bool,
{
    let Some(data) = read_file(path)? else {
        return Ok(true);
    };
    match classify(&data, &validator) {
        Classification::Encrypted(plaintext) => Ok(validator(&plaintext)),
        Classification::Legacy => Ok(true),
        Classification::Damaged(message) => {
            Err(format!("Could not decrypt {}: {message}", path.display()))
        }
    }
}

pub fn read_bytes_with_validator<F>(path: &Path, validator: F) -> Result<Option<Vec<u8>>, String>
where
    F: Fn(&[u8]) -> bool,
{
    read_with(path, &validator)
}

fn string_from_optional_bytes(
    path: &Path,
    bytes: Option<Vec<u8>>,
) -> Result<Option<String>, String> {
    let Some(bytes) = bytes else {
        return Ok(None);
    };
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|err| format!("Could not read {}: {err}", path.display()))
}

/// Read, decrypt, and decode a UTF-8 local file. Returns `None` when the file does not exist.
pub fn read_to_string(path: &Path) -> Result<Option<String>, String> {
    string_from_optional_bytes(path, read_bytes(path)?)
}

pub fn read_to_string_with_format(
    path: &Path,
    format: LegacyFormat,
) -> Result<Option<String>, String> {
    match format {
        LegacyFormat::Auto => read_to_string(path),
        _ => string_from_optional_bytes(path, read_bytes_with_format(path, format)?),
    }
}

/// Read a JSON document while retaining the loaders' historical parse-error
/// wording for invalid legacy plaintext. Damaged encrypted envelopes remain
/// decryption errors rather than being misreported as ordinary JSON errors.
pub fn read_json_to_string(path: &Path) -> Result<Option<String>, String> {
    read_json_to_string_with_prefix(path, "Could not parse")
}

pub(crate) fn read_json_to_string_with_prefix(
    path: &Path,
    error_prefix: &str,
) -> Result<Option<String>, String> {
    read_to_string_with_format(path, LegacyFormat::Json).map_err(|err| {
        if !err.contains(UNSUPPORTED_LEGACY) {
            return err;
        }
        let decrypt_prefix = format!("Could not decrypt {}: ", path.display());
        let detail = err.strip_prefix(&decrypt_prefix).unwrap_or(&err);
        format!("{error_prefix} {}: {detail}", path.display())
    })
}

/// Encrypt plaintext bytes and atomically replace `path`.
pub fn write_encrypted(path: &Path, plaintext: &[u8]) -> Result<(), String> {
    let encrypted = encrypt_bytes(plaintext)?;
    crate::config::write_atomic_bytes(path, &encrypted)
}

fn needs_with(path: &Path, legacy_validator: &dyn Fn(&[u8]) -> bool) -> Result<bool, String> {
    let mut file = match fs::File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(format!("Could not read {}: {err}", path.display())),
    };
    // Exact encrypted files need no full read or write during migration. All
    // other files are classified in full so damaged headers cannot fall through
    // as plaintext based on a mismatch threshold.
    let mut header = [0u8; MAGIC.len()];
    let mut filled = 0;
    while filled < header.len() {
        match file.read(&mut header[filled..]) {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(format!("Could not read {}: {err}", path.display())),
        }
    }
    if filled == 0 || (filled == MAGIC.len() && is_encrypted(&header[..filled])) {
        return Ok(false);
    }

    let data = fs::read(path).map_err(|err| format!("Could not read {}: {err}", path.display()))?;
    match classify(&data, legacy_validator) {
        Classification::Legacy => Ok(true),
        Classification::Encrypted(_) => Ok(false),
        Classification::Damaged(message) => Err(message.to_owned()),
    }
}

/// Whether an existing file still needs legacy plaintext migration.
pub fn needs_plaintext_migration(path: &Path) -> Result<bool, String> {
    needs_with(path, &validator_for(LegacyFormat::Auto))
}

pub fn needs_plaintext_migration_with_format(
    path: &Path,
    format: LegacyFormat,
) -> Result<bool, String> {
    match format {
        LegacyFormat::Auto => needs_plaintext_migration(path),
        _ => needs_with(path, &validator_for(format)),
    }
}

pub fn needs_plaintext_migration_with_validator<F>(
    path: &Path,
    validator: F,
) -> Result<bool, String>
where
    F: Fn(&[u8]) -> bool,
{
    needs_with(path, &validator)
}

fn migrate_after_needs(
    path: &Path,
    legacy_validator: &dyn Fn(&[u8]) -> bool,
) -> Result<bool, String> {
    let data = match fs::read(path) {
        Ok(data) => data,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(format!("Could not read {}: {err}", path.display())),
    };
    // Revalidate the exact bytes immediately before replacement. Every error
    // path leaves the original file untouched.
    match classify(&data, legacy_validator) {
        Classification::Legacy => {
            write_encrypted(path, &data)?;
            Ok(true)
        }
        Classification::Encrypted(_) => Ok(false),
        Classification::Damaged(message) => Err(message.to_owned()),
    }
}

fn migrate_with(path: &Path, legacy_validator: &dyn Fn(&[u8]) -> bool) -> Result<bool, String> {
    if !needs_plaintext_migration_with_validator(path, legacy_validator)? {
        return Ok(false);
    }
    migrate_after_needs(path, legacy_validator)
}

/// Encrypt an existing legacy plaintext file in place. Missing or already-encrypted files are
/// left alone. The raw bytes are preserved so parse errors still surface through normal loaders.
pub fn migrate_file_if_plaintext(path: &Path) -> Result<bool, String> {
    migrate_with(path, &validator_for(LegacyFormat::Auto))
}

pub fn migrate_file_if_plaintext_with_format(
    path: &Path,
    format: LegacyFormat,
) -> Result<bool, String> {
    match format {
        LegacyFormat::Auto => migrate_file_if_plaintext(path),
        _ => {
            if !needs_plaintext_migration_with_format(path, format)? {
                return Ok(false);
            }
            migrate_after_needs(path, &validator_for(format))
        }
    }
}

pub fn migrate_file_if_plaintext_with_validator<F>(
    path: &Path,
    validator: F,
) -> Result<bool, String>
where
    F: Fn(&[u8]) -> bool,
{
    migrate_with(path, &validator)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_probe_requires_an_exact_outer_header() {
        let mut exact = MAGIC.to_vec();
        exact.extend_from_slice(b"secret");
        assert_eq!(identity_payload_probe(&exact).unwrap().unwrap(), b"secret");
        assert!(identity_payload_probe(b"ordinary legacy text").is_none());
        assert!(identity_payload_probe(b"RNCDPAPI").is_none());
    }

    #[cfg(not(any(windows, target_os = "linux")))]
    #[test]
    fn fallback_encryption_roundtrips_and_preserves_legacy_text() {
        let legacy = b"ordinary legacy text that is longer than nine bytes";
        assert_eq!(decrypt_bytes(legacy).unwrap(), legacy);

        let encrypted = encrypt_bytes(b"secret").unwrap();
        assert_eq!(decrypt_bytes(&encrypted).unwrap(), b"secret");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data");
        write_encrypted(&path, b"secret").unwrap();
        assert_eq!(read_bytes(&path).unwrap().unwrap(), b"secret");

        fs::write(&path, legacy).unwrap();
        assert!(migrate_file_if_plaintext(&path).unwrap());
        assert_eq!(read_bytes(&path).unwrap().unwrap(), legacy);
    }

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

    fn assert_format_migration(format: LegacyFormat, plaintext: &[u8]) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy");
        fs::write(&path, plaintext).unwrap();
        assert!(migrate_file_if_plaintext_with_format(&path, format).unwrap());
        let encrypted = fs::read(&path).unwrap();
        assert!(is_encrypted(&encrypted));
        assert_eq!(
            decrypt_bytes_with_format(&encrypted, format).unwrap(),
            plaintext
        );
        assert!(!migrate_file_if_plaintext_with_format(&path, format).unwrap());
    }

    fn assert_damaged_file_is_untouched(data: &[u8]) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("damaged");
        fs::write(&path, data).unwrap();
        let before = fs::read(&path).unwrap();
        assert!(needs_plaintext_migration(&path).is_err());
        assert!(migrate_file_if_plaintext(&path).is_err());
        assert!(needs_plaintext_migration_with_format(&path, LegacyFormat::Json).is_err());
        assert!(migrate_file_if_plaintext_with_format(&path, LegacyFormat::Json).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    #[test]
    fn regression_outer_header_flips_never_fall_back_to_plaintext() {
        for flips in [1, 2, 8, 9] {
            let mut encrypted = encrypt_bytes(b"secret").unwrap();
            for byte in &mut encrypted[..flips] {
                *byte ^= 0x01;
            }
            assert!(decrypt_bytes(&encrypted).is_err(), "flips={flips}");
            assert_damaged_file_is_untouched(&encrypted);
        }
    }

    #[test]
    fn regression_truncated_magic_prefixes_are_not_legacy_text() {
        let encrypted = encrypt_bytes(b"secret").unwrap();
        for len in 1..MAGIC.len() {
            let truncated = &encrypted[..len];
            assert!(decrypt_bytes(truncated).is_err(), "len={len}");
            assert!(
                decrypt_bytes_with_format(truncated, LegacyFormat::Text).is_err(),
                "len={len}"
            );

            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("truncated");
            fs::write(&path, truncated).unwrap();
            let before = fs::read(&path).unwrap();
            assert!(needs_plaintext_migration(&path).is_err(), "len={len}");
            assert!(migrate_file_if_plaintext(&path).is_err(), "len={len}");
            assert!(
                needs_plaintext_migration_with_format(&path, LegacyFormat::Text).is_err(),
                "len={len}"
            );
            assert!(
                migrate_file_if_plaintext_with_format(&path, LegacyFormat::Text).is_err(),
                "len={len}"
            );
            assert_eq!(fs::read(&path).unwrap(), before, "len={len}");
        }
    }

    #[test]
    fn regression_damaged_header_and_payload_are_not_migrated() {
        let mut encrypted = encrypt_bytes(b"secret").unwrap();
        encrypted[0] ^= 0x01;
        encrypted[1] ^= 0x01;
        let last = encrypted.len() - 1;
        encrypted[last] ^= 0x01;
        assert!(decrypt_bytes(&encrypted).is_err());
        assert_damaged_file_is_untouched(&encrypted);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn regression_linux_all_header_bytes_and_tag_damage_are_not_migrated() {
        let mut encrypted = encrypt_bytes(b"secret").unwrap();
        for byte in &mut encrypted[..MAGIC.len()] {
            *byte ^= 0x01;
        }
        let last = encrypted.len() - 1;
        encrypted[last] ^= 0x01;
        assert!(decrypt_bytes(&encrypted).is_err());
        assert_damaged_file_is_untouched(&encrypted);
    }

    #[test]
    fn regression_exact_header_with_bad_tag_is_not_rewritten() {
        let mut encrypted = encrypt_bytes(b"secret").unwrap();
        let last = encrypted.len() - 1;
        encrypted[last] ^= 0x01;
        assert!(decrypt_bytes(&encrypted).is_err());

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad-tag");
        fs::write(&path, &encrypted).unwrap();
        assert!(!needs_plaintext_migration(&path).unwrap());
        assert!(!migrate_file_if_plaintext(&path).unwrap());
        assert_eq!(fs::read(&path).unwrap(), encrypted);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn regression_linux_ciphertext_structure_requires_a_complete_payload() {
        let encrypted = encrypt_bytes(b"").unwrap();
        let payload = &encrypted[MAGIC.len()..];
        assert_eq!(payload.len(), 31);
        assert!(crate::platform::dpapi_has_ciphertext_structure(payload));
        assert!(!crate::platform::dpapi_has_ciphertext_structure(
            &payload[..30]
        ));

        let mut bad_tag = encrypted.clone();
        bad_tag[0] ^= 0x01;
        let last = bad_tag.len() - 1;
        bad_tag[last] ^= 0x01;
        assert!(crate::platform::dpapi_has_ciphertext_structure(
            &bad_tag[MAGIC.len()..]
        ));
        assert_damaged_file_is_untouched(&bad_tag);

        let mut valid_payload_bad_header = encrypted;
        valid_payload_bad_header[0] ^= 0x01;
        assert!(crate::platform::dpapi_has_ciphertext_structure(
            &valid_payload_bad_header[MAGIC.len()..]
        ));
        assert_damaged_file_is_untouched(&valid_payload_bad_header);
    }

    #[test]
    fn regression_legacy_formats_are_validated_explicitly() {
        let json = "{\"message\":\"héllo 世界\"}".as_bytes();
        assert_eq!(
            decrypt_bytes_with_format(json, LegacyFormat::Json).unwrap(),
            json
        );
        assert!(decrypt_bytes_with_format(br#"{"a":1} trailing"#, LegacyFormat::Json).is_err());

        let text = "héllo 世界\n".as_bytes();
        assert_eq!(
            decrypt_bytes_with_format(text, LegacyFormat::Text).unwrap(),
            text
        );
        assert!(decrypt_bytes_with_format(text, LegacyFormat::Json).is_err());
        assert_format_migration(LegacyFormat::Json, json);
        assert_format_migration(LegacyFormat::Text, text);
        assert!(
            decrypt_bytes_with_format(
                &[
                    0xff, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09
                ],
                LegacyFormat::Auto
            )
            .is_err()
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn regression_linux_ciphertext_shaped_json_fails_closed() {
        let plaintext = br#"{"a":"xxxLC1aaaaaaaaaaaaaaaaaaaaaaaaaaaa"}"#;
        assert!(is_valid_json(plaintext));
        assert!(crate::platform::dpapi_has_ciphertext_structure(
            &plaintext[MAGIC.len()..]
        ));
        assert!(decrypt_bytes_with_format(plaintext, LegacyFormat::Json).is_err());
    }

    fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(data.len() + 12);
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let crc = crc32fast::hash(&out[4..]);
        out.extend_from_slice(&crc.to_be_bytes());
        out
    }

    fn png_chunks(bytes: &[u8]) -> Vec<([u8; 4], Vec<u8>)> {
        let mut chunks = Vec::new();
        let mut pos = 8;
        while pos < bytes.len() {
            let len = u32::from_be_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
            let kind = bytes[pos + 4..pos + 8].try_into().unwrap();
            let data = bytes[pos + 8..pos + 8 + len].to_vec();
            chunks.push((kind, data));
            pos += len + 12;
        }
        chunks
    }

    fn assemble_png(chunks: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        for (kind, data) in chunks {
            out.extend_from_slice(&png_chunk(kind, data));
        }
        out
    }

    fn indexed_png() -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, 1, 1);
            encoder.set_color(png::ColorType::Indexed);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_palette(vec![255, 0, 0]);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&[0]).unwrap();
        }
        out
    }

    #[test]
    fn regression_png_validation_enforces_palette_and_idat_ordering() {
        let indexed = indexed_png();
        assert!(decrypt_bytes_with_format(&indexed, LegacyFormat::Png).is_ok());
        let without_plte = assemble_png(
            &png_chunks(&indexed)
                .into_iter()
                .filter(|(kind, _)| kind != b"PLTE")
                .collect::<Vec<_>>(),
        );
        assert!(decrypt_bytes_with_format(&without_plte, LegacyFormat::Png).is_err());

        let rgba = crate::platform::png_util::encode_png(1, 1, &[0, 0, 0, 255]).unwrap();
        let mut consecutive = Vec::new();
        let mut separated = Vec::new();
        for (kind, data) in png_chunks(&rgba) {
            if kind == *b"IDAT" {
                let midpoint = data.len() / 2;
                consecutive.push((kind, data[..midpoint].to_vec()));
                consecutive.push((kind, data[midpoint..].to_vec()));
                separated.push((kind, data[..midpoint].to_vec()));
                separated.push((*b"tEXt", b"comment\0split".to_vec()));
                separated.push((kind, data[midpoint..].to_vec()));
            } else {
                consecutive.push((kind, data.clone()));
                separated.push((kind, data));
            }
        }
        assert!(decrypt_bytes_with_format(&assemble_png(&consecutive), LegacyFormat::Png).is_ok());
        assert!(decrypt_bytes_with_format(&assemble_png(&separated), LegacyFormat::Png).is_err());
    }

    #[test]
    fn regression_png_validation_rejects_truncation_crc_and_trailing_data() {
        let png = crate::platform::png_util::encode_png(1, 1, &[0, 0, 0, 255]).unwrap();
        assert_eq!(
            decrypt_bytes_with_format(&png, LegacyFormat::Png).unwrap(),
            png
        );
        assert_format_migration(LegacyFormat::Png, &png);

        let mut truncated = png.clone();
        truncated.pop();
        assert!(decrypt_bytes_with_format(&truncated, LegacyFormat::Png).is_err());

        let mut bad_crc = png.clone();
        let last = bad_crc.len() - 1;
        bad_crc[last] ^= 0x01;
        assert!(decrypt_bytes_with_format(&bad_crc, LegacyFormat::Png).is_err());

        let mut trailing = png;
        trailing.push(0);
        assert!(decrypt_bytes_with_format(&trailing, LegacyFormat::Png).is_err());
    }
}
