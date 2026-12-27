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

// Little-endian bytes of {DF9D8CD0-1501-11D1-8C7A-00C04FC297EB}, the
// standard CryptProtectData provider GUID stored in each DPAPI blob.
const PROVIDER_GUID: &[u8; 16] = &[
    0xd0, 0x8c, 0x9d, 0xdf, 0x01, 0x15, 0xd1, 0x11, 0x8c, 0x7a, 0x00, 0xc0, 0x4f, 0xc2, 0x97, 0xeb,
];

fn take_bytes<'a>(data: &'a [u8], pos: &mut usize, len: usize) -> Option<&'a [u8]> {
    let end = pos.checked_add(len)?;
    let bytes = data.get(*pos..end)?;
    *pos = end;
    Some(bytes)
}

fn take_u32(data: &[u8], pos: &mut usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        take_bytes(data, pos, 4)?.try_into().ok()?,
    ))
}

/// Recognize the complete length-prefixed DPAPI envelope without attempting
/// decryption. The optional signature may be absent in older blobs.
pub fn has_ciphertext_structure(data: &[u8]) -> bool {
    const FIXED_HEADER_LEN: usize = 48;
    if data.len() < FIXED_HEADER_LEN
        || data[..4] != 1u32.to_le_bytes()
        || data[4..20] != PROVIDER_GUID[..]
    {
        return false;
    }

    // Walk the fixed fields sequentially: master-key version, master-key
    // GUID, flags, then description length. The GUID is why DescriptionLen
    // is at byte 44 (not byte 28) in a CryptProtectData blob.
    let mut pos = 20;
    if take_u32(data, &mut pos).is_none()
        || take_bytes(data, &mut pos, 16).is_none()
        || take_u32(data, &mut pos).is_none()
    {
        return false;
    }
    let Some(description_len) = take_u32(data, &mut pos) else {
        return false;
    };
    if take_bytes(data, &mut pos, description_len as usize).is_none()
        || take_u32(data, &mut pos).is_none()
        || take_u32(data, &mut pos).is_none()
    {
        return false;
    }
    let Some(salt_len) = take_u32(data, &mut pos) else {
        return false;
    };
    if take_bytes(data, &mut pos, salt_len as usize).is_none() {
        return false;
    }
    let Some(hmac_key_len) = take_u32(data, &mut pos) else {
        return false;
    };
    if take_bytes(data, &mut pos, hmac_key_len as usize).is_none()
        || take_u32(data, &mut pos).is_none()
        || take_u32(data, &mut pos).is_none()
    {
        return false;
    }
    let Some(hmac2_key_len) = take_u32(data, &mut pos) else {
        return false;
    };
    if take_bytes(data, &mut pos, hmac2_key_len as usize).is_none() {
        return false;
    }
    let Some(data_len) = take_u32(data, &mut pos) else {
        return false;
    };
    if data_len == 0 || take_bytes(data, &mut pos, data_len as usize).is_none() {
        return false;
    }
    if pos == data.len() {
        return true;
    }
    let Some(sign_len) = take_u32(data, &mut pos) else {
        return false;
    };
    take_bytes(data, &mut pos, sign_len as usize).is_some() && pos == data.len()
}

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

    fn push_u32(out: &mut Vec<u8>, value: u32) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn spec_blob(description: &[u8], signature: Option<&[u8]>) -> (Vec<u8>, usize) {
        let mut out = Vec::new();
        push_u32(&mut out, 1); // version
        out.extend_from_slice(PROVIDER_GUID);
        push_u32(&mut out, 1); // master-key version
        out.extend_from_slice(&[0x42; 16]); // master-key GUID
        push_u32(&mut out, 0); // flags
        push_u32(&mut out, description.len() as u32);
        out.extend_from_slice(description);
        push_u32(&mut out, 0x6610); // algCrypt
        push_u32(&mut out, 256); // algCryptLen
        push_u32(&mut out, 0); // salt length
        push_u32(&mut out, 0); // HMAC key length
        push_u32(&mut out, 0x8004); // algHash
        push_u32(&mut out, 160); // algHashLen
        push_u32(&mut out, 0); // HMAC2 key length
        push_u32(&mut out, 1); // data length
        out.push(0xaa);
        let data_end = out.len();
        if let Some(signature) = signature {
            push_u32(&mut out, signature.len() as u32);
            out.extend_from_slice(signature);
        }
        (out, data_end)
    }

    #[test]
    fn dpapi_structure_accepts_static_layouts_and_rejects_truncation() {
        let descriptions: [&[u8]; 2] = [b"", b"desc"];
        let signatures: [Option<&[u8]>; 3] = [None, Some(b""), Some(b"sig")];
        for description in descriptions {
            for signature in signatures {
                let (blob, data_end) = spec_blob(description, signature);
                assert!(has_ciphertext_structure(&blob));
                for cut in 0..blob.len() {
                    // Omitting the optional signature entirely is valid.
                    if signature.is_some() && cut == data_end {
                        continue;
                    }
                    assert!(
                        !has_ciphertext_structure(&blob[..cut]),
                        "description={description:?}, signature={signature:?}, cut={cut}"
                    );
                }
            }
        }
    }

    #[test]
    fn dpapi_roundtrips_and_rejects_tampering() {
        let plaintext = b"secret clipboard text\x00with bytes";
        let encrypted = protect(plaintext).unwrap();
        assert_ne!(encrypted, plaintext);
        assert!(!encrypted.windows(plaintext.len()).any(|w| w == plaintext));
        assert_eq!(unprotect(&encrypted).unwrap(), plaintext);
        assert!(
            has_ciphertext_structure(&encrypted),
            "unrecognized DPAPI blob: {:02x?}",
            &encrypted[..encrypted.len().min(96)]
        );
        assert!(!has_ciphertext_structure(&encrypted[..47]));
        assert!(!has_ciphertext_structure(&encrypted[..48]));
        assert!(!has_ciphertext_structure(&encrypted[..49]));
        assert!(!has_ciphertext_structure(b"not a DPAPI blob"));
        let mut forged_description = encrypted.clone();
        forged_description[44..48].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(!has_ciphertext_structure(&forged_description));
        let mut trailing = encrypted.clone();
        trailing.push(0);
        assert!(!has_ciphertext_structure(&trailing));

        let mut tampered = encrypted.clone();
        tampered[0] ^= 0x01;
        assert!(unprotect(&tampered).is_err());
    }
}
