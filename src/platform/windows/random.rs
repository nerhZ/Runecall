//! OS-backed cryptographically secure random bytes for generators.

#![allow(unsafe_code)]

use windows_sys::Win32::Security::Cryptography::{
    BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom,
};

pub fn fill(buf: &mut [u8]) -> Result<(), String> {
    if buf.is_empty() {
        return Ok(());
    }
    let len = u32::try_from(buf.len()).map_err(|_| "random request is too large".to_owned())?;
    // SAFETY: `buf` is a valid writable slice for `len` bytes and a null algorithm handle with
    // `BCRYPT_USE_SYSTEM_PREFERRED_RNG` is explicitly supported by BCryptGenRandom.
    let status = unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            buf.as_mut_ptr(),
            len,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status >= 0 {
        Ok(())
    } else {
        Err(format!(
            "secure random generator failed (NTSTATUS 0x{:08X})",
            status as u32
        ))
    }
}
