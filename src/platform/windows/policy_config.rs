//! Isolated wrapper around the undocumented Windows `IPolicyConfig` COM interface.
//!
//! `IPolicyConfig` is the interface Windows Sound Settings uses to change the default audio
//! endpoint. It is not part of the documented SDK, so the raw vtable stays contained in this
//! module. The interface layout is stable across Windows 10 and 11; callers still receive a
//! clean error if COM creation or any role update fails.

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;

use windows_sys::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows_sys::core::GUID;

const CLSID_CPOLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
const IID_IPOLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);

// ERole values: console (default), multimedia, and communications. Switching a device
// applies it to every role so all Windows apps follow the change.
const ROLE_CONSOLE: i32 = 0;
const ROLE_MULTIMEDIA: i32 = 1;
const ROLE_COMMUNICATIONS: i32 = 2;
const ROLES: [(i32, &str); 3] = [
    (ROLE_CONSOLE, "console"),
    (ROLE_MULTIMEDIA, "multimedia"),
    (ROLE_COMMUNICATIONS, "communications"),
];

#[repr(C)]
struct IUnknownVtbl {
    query_interface: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

/// Vtable of `IPolicyConfig` (`f8679f50-850a-41cf-9c72-430f290290c8`).
///
/// The first ten entries are the unused format/period/share-mode/property methods; they only
/// need to occupy the correct slots so `SetDefaultEndpoint` is called at index 10. The final
/// entry is `SetEndpointVisibility` at index 11.
#[repr(C)]
struct IPolicyConfigVtbl {
    base: IUnknownVtbl,
    _get_mix_format: *const c_void,
    _get_device_format: *const c_void,
    _reset_device_format: *const c_void,
    _set_device_format: *const c_void,
    _get_processing_period: *const c_void,
    _set_processing_period: *const c_void,
    _get_share_mode: *const c_void,
    _set_share_mode: *const c_void,
    _get_property_value: *const c_void,
    _set_property_value: *const c_void,
    set_default_endpoint: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> i32,
    _set_endpoint_visibility: *const c_void,
}

/// Owns the `IPolicyConfig` COM pointer and releases it on drop.
struct PolicyConfig(*mut c_void);

impl Drop for PolicyConfig {
    fn drop(&mut self) {
        if self.0.is_null() {
            return;
        }
        // SAFETY: `self.0` is an owned COM interface pointer created by CoCreateInstance above;
        // reading its vtable and calling Release once is the matching release.
        unsafe {
            let vtbl = *(self.0 as *const *const IPolicyConfigVtbl);
            ((*vtbl).base.release)(self.0);
        }
    }
}

fn create_policy_config() -> Result<PolicyConfig, String> {
    let mut raw: *mut c_void = std::ptr::null_mut();
    // SAFETY: COM has been initialised on this thread by ComGuard. All GUIDs are static, the
    // out pointer is valid for the duration of the call, and a successful interface pointer is
    // owned by the returned guard.
    let hr = unsafe {
        CoCreateInstance(
            &CLSID_CPOLICY_CONFIG_CLIENT,
            std::ptr::null_mut(),
            CLSCTX_ALL,
            &IID_IPOLICY_CONFIG,
            &mut raw,
        )
    };
    if hr < 0 || raw.is_null() {
        return Err(format!(
            "Could not open Windows audio policy configuration (0x{:08x})",
            hr as u32
        ));
    }
    Ok(PolicyConfig(raw))
}

/// Set the given endpoint id as the default device for console, multimedia, and
/// communications roles.
pub fn set_default_endpoint(device_id: &str) -> Result<(), String> {
    let _com = super::shortcut::ComGuard::init_sta();
    let config = create_policy_config()?;
    let wide_id: Vec<u16> = std::ffi::OsStr::new(device_id)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `config.0` is a live IPolicyConfig pointer from CoCreateInstance. The vtable
    // layout above matches IPolicyConfig, `wide_id` is null-terminated and lives for the call,
    // and each role value is a valid ERole (0, 1, 2).
    let mut failure: Option<(&str, i32)> = None;
    unsafe {
        let vtbl = *(config.0 as *const *const IPolicyConfigVtbl);
        for (role, label) in ROLES {
            let hr = ((*vtbl).set_default_endpoint)(config.0, wide_id.as_ptr(), role);
            if hr < 0 && failure.is_none() {
                failure = Some((label, hr));
            }
        }
    }
    if let Some((role, hr)) = failure {
        return Err(format!(
            "Could not set the default audio device for {role} (0x{:08x})",
            hr as u32
        ));
    }
    Ok(())
}
