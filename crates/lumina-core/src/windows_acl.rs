//! Owner-only Windows DACL hardening for files that may contain secrets.
//!
//! `config.toml` can hold proxy credentials, API keys and custom headers, and
//! the temporary yt-dlp config file carries proxy credentials/User-Agent/
//! Referer/headers. On Unix those files are created with mode `0600`; on
//! Windows this module applies a protected DACL with a single full-access ACE
//! for the file owner (`OW` = Owner Rights SID `S-1-3-4`) so no inherited
//! ACEs (for example other local users or `Users`) remain.

use std::ffi::c_void;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows_sys::Win32::Foundation::{GetLastError, HLOCAL, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1, SE_FILE_OBJECT,
    SetNamedSecurityInfoW,
};
use windows_sys::Win32::Security::{
    ACL, DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, PROTECTED_DACL_SECURITY_INFORMATION,
};

/// SDDL for a protected DACL (`P`) with no inherited ACEs and a single
/// full-access (`FA`) ACE for the file owner (`OW`).
const OWNER_ONLY_SDDL: &str = "D:P(A;;FA;;;OW)";

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn os_wide(path: &Path) -> Vec<u16> {
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn last_os_error() -> io::Error {
    // SAFETY: GetLastError has no preconditions.
    let code = unsafe { GetLastError() };
    io::Error::from_raw_os_error(code as i32)
}

/// Apply a protected owner-only DACL to an existing file.
pub(crate) fn harden_owner_only(path: &Path) -> io::Result<()> {
    let path_wide = os_wide(path);
    let sddl_wide = wide(OWNER_ONLY_SDDL);
    let mut descriptor: *mut c_void = std::ptr::null_mut();
    // SAFETY: both strings are NUL-terminated and `descriptor` is freed below.
    let ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl_wide.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(last_os_error());
    }
    let result = (|| -> io::Result<()> {
        let mut dacl_present = 0;
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let mut dacl_defaulted = 0;
        // SAFETY: `descriptor` is a valid security descriptor for this scope.
        let ok = unsafe {
            GetSecurityDescriptorDacl(
                descriptor,
                &mut dacl_present,
                &mut dacl,
                &mut dacl_defaulted,
            )
        };
        if ok == 0 {
            return Err(last_os_error());
        }
        if dacl_present == 0 || dacl.is_null() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "owner-only SDDL did not produce a DACL",
            ));
        }
        // SAFETY: path is NUL-terminated; `dacl` points into `descriptor`,
        // which stays alive until `SetNamedSecurityInfoW` returns.
        let status = unsafe {
            SetNamedSecurityInfoW(
                path_wide.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                dacl,
                std::ptr::null(),
            )
        };
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        Ok(())
    })();
    // SAFETY: `descriptor` was allocated by the SDDL conversion API.
    unsafe { LocalFree(descriptor as HLOCAL) };
    result
}

#[cfg(test)]
pub(crate) fn is_owner_only_dacl(path: &Path) -> bool {
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSidToSidW, GetNamedSecurityInfoW,
    };
    use windows_sys::Win32::Security::{
        ACCESS_ALLOWED_ACE, ACL_SIZE_INFORMATION, AclSizeInformation, EqualSid, GetAce,
        GetAclInformation,
    };

    let path_wide = os_wide(path);
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let mut descriptor: *mut c_void = std::ptr::null_mut();
    // SAFETY: path is NUL-terminated and out pointers are valid; the returned
    // descriptor is freed below by `LocalFree`.
    let status = unsafe {
        GetNamedSecurityInfoW(
            path_wide.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut dacl,
            std::ptr::null_mut(),
            &mut descriptor,
        )
    };
    if status != 0 || descriptor.is_null() || dacl.is_null() {
        if !descriptor.is_null() {
            // SAFETY: descriptor was allocated by GetNamedSecurityInfoW.
            unsafe { LocalFree(descriptor as HLOCAL) };
        }
        return false;
    }
    let result = (|| -> bool {
        let mut info = ACL_SIZE_INFORMATION::default();
        // SAFETY: info is valid for the requested information class and size.
        let ok = unsafe {
            GetAclInformation(
                dacl,
                (&mut info as *mut ACL_SIZE_INFORMATION).cast(),
                std::mem::size_of::<ACL_SIZE_INFORMATION>() as u32,
                AclSizeInformation,
            )
        };
        if ok == 0 || info.AceCount != 1 {
            return false;
        }
        let mut ace_ptr: *mut c_void = std::ptr::null_mut();
        // SAFETY: ACE index 0 exists because AceCount == 1.
        if unsafe { GetAce(dacl, 0, &mut ace_ptr) } == 0 || ace_ptr.is_null() {
            return false;
        }
        // SAFETY: GetAce returns a pointer to an ACE large enough for the
        // common header; expect an access-allowed ACE for this test.
        let ace = unsafe { &*ace_ptr.cast::<ACCESS_ALLOWED_ACE>() };
        if ace.Header.AceType != 0 {
            return false;
        }
        let owner_rights_sid: Vec<u16> = wide("S-1-3-4");
        let mut expected_sid: *mut c_void = std::ptr::null_mut();
        // SAFETY: SID string is NUL-terminated; expected_sid is freed below.
        if unsafe { ConvertStringSidToSidW(owner_rights_sid.as_ptr(), &mut expected_sid) } == 0
            || expected_sid.is_null()
        {
            return false;
        }
        // SAFETY: both SIDs are valid; the ACE SID begins at `SidStart` and the
        // rest of the variable-length SID follows in the original ACE memory.
        let ace_sid = std::ptr::addr_of!(ace.SidStart).cast::<c_void>().cast_mut();
        let matches = unsafe { EqualSid(ace_sid, expected_sid) } != 0;
        // SAFETY: expected_sid was allocated by ConvertStringSidToSidW.
        unsafe { LocalFree(expected_sid as HLOCAL) };
        matches
    })();
    // SAFETY: descriptor was allocated by GetNamedSecurityInfoW.
    unsafe { LocalFree(descriptor as HLOCAL) };
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harden_owner_only_replaces_dacl_with_single_owner_ace() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("secret.conf");
        std::fs::write(&path, b"secret").unwrap();
        harden_owner_only(&path).unwrap();
        harden_owner_only(&path).unwrap();
        assert!(is_owner_only_dacl(&path));
        assert_eq!(std::fs::read(&path).unwrap(), b"secret");
    }
}
