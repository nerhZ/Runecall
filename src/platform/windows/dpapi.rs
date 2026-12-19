//! Windows Data Protection API helpers for local encryption at rest.
//!
//! Ciphertext is bound to the current Windows user and an application-specific optional
//! entropy value. The plaintext never leaves the process in unprotected form.

#![allow(unsafe_code)]

use windows_sys::Win32::Foundation::{HLOCAL, LocalFree};
use windows_sys::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};

const ENTROPY: &[u8] = b"runecall-local-at-rest-v1";

fn input_blob(bytes: &[u8]) -> Result<CRYPT_INTEGER_BLOB, String> {
    let len =
        u32::try_from(bytes.len()).map_err(|_| "local data is too large to protect".to_owned())?;
    Ok(CRYPT_INTEGER_BLOB {
        cbData: len,
        pbData: if bytes.is_empty() {
            std::ptr::null_mut()
        } else {
            bytes.as_ptr().cast_mut()
        },
    })
}

fn entropy_blob() -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB {
        cbData: ENTROPY.len() as u32,
        pbData: ENTROPY.as_ptr().cast_mut(),
    }
}

fn take_output(output: CRYPT_INTEGER_BLOB, zeroize: bool) -> Vec<u8> {
    if output.pbData.is_null() {
        return Vec::new();
    }
    let len = output.cbData as usize;
    // SAFETY: DPAPI returned an owned buffer of `cbData` bytes; copy it before freeing.
    let bytes = if len == 0 {
        Vec::new()
    } else {
        unsafe { std::slice::from_raw_parts(output.pbData, len).to_vec() }
    };
    // SAFETY: LocalFree releases buffers allocated by CryptProtectData/CryptUnprotectData. For
    // decrypted plaintext, overwrite the DPAPI-owned buffer before releasing it.
    unsafe {
        if zeroize && len > 0 {
            std::ptr::write_bytes(output.pbData, 0, len);
        }
        let _ = LocalFree(output.pbData as HLOCAL);
    }
    bytes
}

/// Encrypt bytes for the current Windows user.
pub fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
    let input = input_blob(data)?;
    let entropy = entropy_blob();
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: all pointers reference live buffers for the duration of the call; output is
    // released with LocalFree via `take_output`.
    let ok = unsafe {
        CryptProtectData(
            &input,
            std::ptr::null(),
            &entropy,
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if ok == 0 {
        return Err(format!(
            "DPAPI protect failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(take_output(output, false))
}

/// Decrypt bytes previously protected by [`protect`] for the current Windows user.
pub fn unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    let input = input_blob(data)?;
    let entropy = entropy_blob();
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: all pointers reference live buffers for the duration of the call; output is
    // released with LocalFree via `take_output`.
    let ok = unsafe {
        CryptUnprotectData(
            &input,
            std::ptr::null_mut(),
            &entropy,
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if ok == 0 {
        return Err(format!(
            "DPAPI unprotect failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(take_output(output, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_roundtrips_and_rejects_tampering() {
        let plaintext = b"secret clipboard text\x00with bytes";
        let encrypted = protect(plaintext).unwrap();
        assert_ne!(encrypted, plaintext);
        assert!(!encrypted.windows(plaintext.len()).any(|w| w == plaintext));
        assert_eq!(unprotect(&encrypted).unwrap(), plaintext);

        let mut tampered = encrypted.clone();
        tampered[0] ^= 0x01;
        assert!(unprotect(&tampered).is_err());
    }
}
