#![allow(unsafe_code)]

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;

use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS,
};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_DWORD, REG_EXPAND_SZ, REG_SZ,
    RRF_RT_REG_DWORD, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegGetValueW,
};

const MAX_VALUE_BYTES: u32 = 64 * 1024;

fn wide(value: &str) -> Vec<u16> {
    OsStr::new(value)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn parse_key(key: &str) -> Result<(HKEY, String), String> {
    let normalized = key.trim().replace('/', "\\");
    let trimmed = normalized.trim_end_matches('\\');
    let (hive, subkey) = trimmed
        .split_once('\\')
        .ok_or_else(|| "registry key must include a hive and subkey".to_owned())?;
    if subkey.is_empty() {
        return Err("registry key subkey must not be empty".to_owned());
    }
    let root = match hive.to_ascii_uppercase().as_str() {
        "HKCU" | "HKEY_CURRENT_USER" => HKEY_CURRENT_USER,
        "HKLM" | "HKEY_LOCAL_MACHINE" => HKEY_LOCAL_MACHINE,
        _ => return Err(format!("unsupported registry hive '{hive}'")),
    };
    Ok((root, subkey.to_owned()))
}

fn decode_utf16_z(bytes: &[u8]) -> Result<String, String> {
    let mut units = Vec::new();
    let mut index = 0;
    while index + 1 < bytes.len() {
        let unit = u16::from_le_bytes([bytes[index], bytes[index + 1]]);
        if unit == 0 {
            break;
        }
        units.push(unit);
        index += 2;
    }
    String::from_utf16(&units).map_err(|err| format!("registry string is not valid UTF-16: {err}"))
}

pub fn read_value(key: &str, value_name: &str) -> Result<Option<String>, String> {
    let (root, subkey) = parse_key(key)?;
    let subkey_w = wide(&subkey);
    let value_w = wide(value_name);
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_RT_REG_DWORD;
    let mut value_type = 0_u32;
    let mut size = 0_u32;

    // SAFETY: `root` is a predefined hive handle; the wide strings are NUL-terminated and live
    // for the duration of the call. A null data pointer with a valid size pointer is the
    // documented sizing query for RegGetValueW.
    let status = unsafe {
        RegGetValueW(
            root,
            subkey_w.as_ptr(),
            value_w.as_ptr(),
            flags,
            &mut value_type,
            std::ptr::null_mut(),
            &mut size,
        )
    };
    if status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND {
        return Ok(None);
    }
    if status != ERROR_SUCCESS && status != ERROR_MORE_DATA {
        return Err(format!("RegGetValueW sizing query failed (error {status})"));
    }
    if size > MAX_VALUE_BYTES {
        return Err("registry value exceeds the 64 KiB limit".to_owned());
    }
    if size == 0 {
        return Ok(Some(String::new()));
    }

    let mut data = vec![0_u8; size as usize];
    // SAFETY: `data` owns at least `size` writable bytes and the pointer is valid for the call;
    // the wide strings remain NUL-terminated and live for the call.
    let status = unsafe {
        RegGetValueW(
            root,
            subkey_w.as_ptr(),
            value_w.as_ptr(),
            flags,
            &mut value_type,
            data.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND {
        return Ok(None);
    }
    if status != ERROR_SUCCESS {
        return Err(format!("RegGetValueW failed (error {status})"));
    }
    data.truncate(size as usize);
    match value_type {
        REG_SZ | REG_EXPAND_SZ => decode_utf16_z(&data).map(Some),
        REG_DWORD => {
            let bytes: [u8; 4] = data
                .get(..4)
                .and_then(|slice| slice.try_into().ok())
                .ok_or_else(|| "REG_DWORD value was shorter than four bytes".to_owned())?;
            Ok(Some(u32::from_le_bytes(bytes).to_string()))
        }
        other => Err(format!("unsupported registry value type {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_supported_hives_and_rejects_others() {
        assert!(parse_key("HKCU\\Software\\Test").is_ok());
        assert!(parse_key("HKEY_CURRENT_USER\\Software\\Test").is_ok());
        assert!(parse_key("HKLM/Software/Test").is_ok());
        assert!(parse_key("HKEY_LOCAL_MACHINE\\Software\\Test").is_ok());
        assert!(parse_key("HKCR\\Software\\Test").is_err());
        assert!(parse_key("HKCU").is_err());
        assert!(parse_key("HKCU\\").is_err());
    }

    #[test]
    fn decodes_utf16_dword_bytes_helpers() {
        let mut text = Vec::new();
        for unit in "hello".encode_utf16() {
            text.extend_from_slice(&unit.to_le_bytes());
        }
        text.extend_from_slice(&[0, 0]);
        assert_eq!(decode_utf16_z(&text).unwrap(), "hello");
        assert_eq!(u32::from_le_bytes([0x78, 0x56, 0x34, 0x12]), 0x1234_5678);
    }
}
