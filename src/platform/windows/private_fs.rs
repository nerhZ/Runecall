//! Owner-only private directory creation for sensitive IPC workspaces.

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::io;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    EXPLICIT_ACCESS_W, NO_MULTIPLE_TRUSTEE, SET_ACCESS, SetEntriesInAclW, TRUSTEE_IS_GROUP,
    TRUSTEE_IS_SID, TRUSTEE_IS_USER, TRUSTEE_W,
};
use windows_sys::Win32::Security::{
    ACL, CreateWellKnownSid, GetTokenInformation, InitializeSecurityDescriptor,
    PSECURITY_DESCRIPTOR, SE_DACL_PROTECTED, SECURITY_ATTRIBUTES, SECURITY_DESCRIPTOR,
    SetSecurityDescriptorControl, SetSecurityDescriptorDacl, TOKEN_QUERY, TOKEN_USER, TokenUser,
    WinBuiltinAdministratorsSid,
};
use windows_sys::Win32::Storage::FileSystem::{CreateDirectoryW, FILE_ALL_ACCESS};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

const SECURITY_DESCRIPTOR_REVISION: u32 = 1;
const SUB_CONTAINERS_AND_OBJECTS_INHERIT: u32 = 3;

/// Create `path` with a protected DACL granting full access to the current user and
/// `BUILTIN\Administrators`, inheritable by children created inside the directory.
pub fn create_private_dir(path: &Path) -> io::Result<()> {
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    if wide[..wide.len().saturating_sub(1)].contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "path contains a NUL character",
        ));
    }

    let mut token: HANDLE = null_mut();
    // SAFETY: `token` is an out parameter; the pseudo process handle is always valid.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let result = create_with_token(&wide, token);
    // SAFETY: `token` was opened by OpenProcessToken above and is owned by this function.
    unsafe {
        CloseHandle(token);
    }
    result
}

fn create_with_token(wide: &[u16], token: HANDLE) -> io::Result<()> {
    let mut needed = 0u32;
    // SAFETY: null buffer is valid for the required-size query; `needed` is writable.
    unsafe {
        GetTokenInformation(token, TokenUser, null_mut(), 0, &mut needed);
    }
    if needed == 0 {
        return Err(io::Error::last_os_error());
    }
    // Back the variable-length token buffer with u64 words so TOKEN_USER is properly aligned.
    let words = (needed as usize).div_ceil(size_of::<u64>());
    let mut buffer = vec![0u64; words];
    let capacity = buffer
        .len()
        .checked_mul(size_of::<u64>())
        .and_then(|bytes| u32::try_from(bytes).ok())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "token buffer too large"))?;
    let mut returned = 0u32;
    // SAFETY: `buffer` is aligned and has `capacity` writable bytes; `returned` is writable.
    if unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            capacity,
            &mut returned,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    if (returned as usize) < size_of::<TOKEN_USER>() || (returned as usize) > capacity as usize {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "token user information is incomplete",
        ));
    }
    // SAFETY: `buffer` is 8-byte aligned, the API succeeded, and the returned length covers
    // TOKEN_USER. The SID pointer points into `buffer`, which stays alive through ACL creation.
    let user_sid = unsafe { (&*(buffer.as_ptr() as *const TOKEN_USER)).User.Sid };
    let user_trustee = TRUSTEE_W {
        pMultipleTrustee: null_mut(),
        MultipleTrusteeOperation: NO_MULTIPLE_TRUSTEE,
        TrusteeForm: TRUSTEE_IS_SID,
        TrusteeType: TRUSTEE_IS_USER,
        // TRUSTEE_IS_SID carries the SID pointer in `ptstrName`.
        ptstrName: user_sid as *mut u16,
    };

    let mut admin_sid_buffer = [0u64; 9];
    let mut admin_sid_size = (admin_sid_buffer.len() * size_of::<u64>()) as u32;
    // SAFETY: `admin_sid_buffer` is aligned and large enough for any well-known SID.
    if unsafe {
        CreateWellKnownSid(
            WinBuiltinAdministratorsSid,
            null_mut(),
            admin_sid_buffer.as_mut_ptr().cast(),
            &mut admin_sid_size,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let admin_trustee = TRUSTEE_W {
        pMultipleTrustee: null_mut(),
        MultipleTrusteeOperation: NO_MULTIPLE_TRUSTEE,
        TrusteeForm: TRUSTEE_IS_SID,
        TrusteeType: TRUSTEE_IS_GROUP,
        ptstrName: admin_sid_buffer.as_mut_ptr().cast::<u16>(),
    };

    let explicit = [
        EXPLICIT_ACCESS_W {
            grfAccessPermissions: FILE_ALL_ACCESS,
            grfAccessMode: SET_ACCESS,
            grfInheritance: SUB_CONTAINERS_AND_OBJECTS_INHERIT,
            Trustee: user_trustee,
        },
        EXPLICIT_ACCESS_W {
            grfAccessPermissions: FILE_ALL_ACCESS,
            grfAccessMode: SET_ACCESS,
            grfInheritance: SUB_CONTAINERS_AND_OBJECTS_INHERIT,
            Trustee: admin_trustee,
        },
    ];
    let mut acl: *mut ACL = null_mut();
    // SAFETY: two valid aligned EXPLICIT_ACCESS_W entries and an out pointer for the new ACL.
    let acl_status =
        unsafe { SetEntriesInAclW(explicit.len() as u32, explicit.as_ptr(), null(), &mut acl) };
    if acl_status != ERROR_SUCCESS || acl.is_null() {
        return Err(io::Error::from_raw_os_error(acl_status as i32));
    }
    let result = create_directory_with_acl(wide, acl);
    // SAFETY: `acl` was allocated by SetEntriesInAclW with LocalAlloc semantics.
    unsafe {
        LocalFree(acl as *mut c_void);
    }
    result
}

fn create_directory_with_acl(wide: &[u16], acl: *mut ACL) -> io::Result<()> {
    let mut descriptor = SECURITY_DESCRIPTOR::default();
    let descriptor_ptr = &mut descriptor as *mut SECURITY_DESCRIPTOR as PSECURITY_DESCRIPTOR;
    // SAFETY: `descriptor` is a valid writable SECURITY_DESCRIPTOR.
    if unsafe { InitializeSecurityDescriptor(descriptor_ptr, SECURITY_DESCRIPTOR_REVISION) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `descriptor` was initialised above and `acl` remains alive for this call.
    if unsafe { SetSecurityDescriptorDacl(descriptor_ptr, 1, acl, 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: protect the explicit DACL from parent inheritance.
    if unsafe { SetSecurityDescriptorControl(descriptor_ptr, SE_DACL_PROTECTED, SE_DACL_PROTECTED) }
        == 0
    {
        return Err(io::Error::last_os_error());
    }
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor_ptr,
        bInheritHandle: 0,
    };
    // SAFETY: `wide` is NUL-terminated and `attributes` points at the live descriptor above.
    if unsafe { CreateDirectoryW(wide.as_ptr(), &attributes) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_private_directory_with_inheritable_user_dacl() {
        let parent = tempfile::tempdir().unwrap();
        let dir = parent.path().join("private-workspace");
        create_private_dir(&dir).unwrap();
        assert!(dir.is_dir());
        // The owner ACE must inherit so files created inside remain accessible.
        let file = dir.join("message.json");
        std::fs::write(&file, b"ok").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"ok");
        assert!(
            create_private_dir(&dir).is_err(),
            "existing workspace must not be reused"
        );
    }
}
