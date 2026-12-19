//! Owner-only Windows DACL creation for files that may contain secrets.
//!
//! `config.toml` can hold proxy credentials, API keys and custom headers, and
//! the temporary yt-dlp config file carries proxy credentials/User-Agent/
//! Referer/headers. On Unix those files are created with mode `0600`; on
//! Windows this module passes an explicit security descriptor at creation
//! time (`CreateFileW` + `SECURITY_ATTRIBUTES`) with a protected DACL and a
//! single full-access ACE for the file owner (`OW` = Owner Rights SID
//! `S-1-3-4`), so there is no window where secret bytes exist under inherited
//! permissions.
//!
//! ACLs are not supported on every volume (for example FAT/exFAT or some
//! redirected/network filesystems). When creation with the explicit descriptor
//! fails with `ERROR_INVALID_FUNCTION`, `ERROR_NOT_SUPPORTED` or
//! `ERROR_INVALID_PARAMETER`, creation is retried without the descriptor and a
//! warning is logged; callers keep working with the volume's inherited
//! permissions instead of failing config saves or yt-dlp setup outright.

use std::ffi::c_void;
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{FromRawHandle, RawHandle};
use std::path::Path;

use windows_sys::Win32::Foundation::{
    ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED, GENERIC_WRITE,
    GetLastError, HLOCAL, INVALID_HANDLE_VALUE, LocalFree,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::Storage::FileSystem::{CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_NORMAL};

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

fn owner_only_descriptor() -> io::Result<*mut c_void> {
    let sddl_wide = wide(OWNER_ONLY_SDDL);
    let mut descriptor: *mut c_void = std::ptr::null_mut();
    // SAFETY: the SDDL string is NUL-terminated; `descriptor` is freed by the
    // caller after `CreateFileW` returns.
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
    Ok(descriptor)
}

fn is_unsupported_acl_volume_error(raw_os_error: Option<i32>) -> bool {
    let code = raw_os_error.map(|value| value as u32);
    matches!(
        code,
        Some(ERROR_INVALID_FUNCTION) | Some(ERROR_NOT_SUPPORTED) | Some(ERROR_INVALID_PARAMETER)
    )
}

fn create_file_with_security(
    path_wide: &[u16],
    security_attributes: Option<&SECURITY_ATTRIBUTES>,
) -> io::Result<File> {
    // SAFETY: `path_wide` is NUL-terminated and `security_attributes` (when
    // present) outlives this call; CREATE_NEW enforces exclusive creation.
    let handle = unsafe {
        CreateFileW(
            path_wide.as_ptr(),
            GENERIC_WRITE,
            0,
            security_attributes.map_or(std::ptr::null(), |attributes| attributes as *const _),
            CREATE_NEW,
            FILE_ATTRIBUTE_NORMAL,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(last_os_error());
    }
    // SAFETY: CreateFileW returned a valid owned handle for this process.
    Ok(unsafe { File::from_raw_handle(handle as RawHandle) })
}

/// Create a fresh exclusive file at `path` with an owner-only protected DACL
/// applied by `CreateFileW` itself (no create-then-harden window). Falls back
/// to a normal inherited DACL on volumes/filesystems that do not support ACLs.
pub(crate) fn create_owner_only_file(path: &Path) -> io::Result<File> {
    let path_wide = os_wide(path);
    let descriptor = owner_only_descriptor()?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    let result = match create_file_with_security(&path_wide, Some(&attributes)) {
        Ok(file) => Ok(file),
        Err(err) if is_unsupported_acl_volume_error(err.raw_os_error()) => {
            let fallback = create_file_with_security(&path_wide, None);
            if fallback.is_ok() {
                tracing::warn!(
                    path = %path.display(),
                    error = %err,
                    "owner-only DACL is unsupported on this volume; created file with inherited permissions"
                );
            }
            fallback
        }
        Err(err) => Err(err),
    };
    // SAFETY: descriptor was allocated by the SDDL conversion API and is no
    // longer referenced after `CreateFileW` returned.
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
        GetAclInformation, GetSecurityDescriptorControl, SE_DACL_PROTECTED,
    };
    use windows_sys::Win32::Storage::FileSystem::FILE_ALL_ACCESS;

    let path_wide = os_wide(path);
    let mut dacl: *mut windows_sys::Win32::Security::ACL = std::ptr::null_mut();
    let mut descriptor: *mut c_void = std::ptr::null_mut();
    // SAFETY: path is NUL-terminated and out pointers are valid; the returned
    // descriptor is freed below by `LocalFree`.
    let status = unsafe {
        GetNamedSecurityInfoW(
            path_wide.as_ptr(),
            windows_sys::Win32::Security::Authorization::SE_FILE_OBJECT,
            windows_sys::Win32::Security::DACL_SECURITY_INFORMATION,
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
        let mut control = 0u16;
        let mut revision = 0u32;
        // SAFETY: descriptor is valid and out pointers are valid.
        if unsafe { GetSecurityDescriptorControl(descriptor, &mut control, &mut revision) } == 0
            || control & SE_DACL_PROTECTED == 0
        {
            return false;
        }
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
        // `AceFlags` must be zero: the protected owner-only SDDL has no
        // inherited (`INHERITED_ACE`) or inheritance-control flags.
        if ace.Header.AceType != 0 || ace.Header.AceFlags != 0 || ace.Mask != FILE_ALL_ACCESS {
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
    use std::io::Write as _;
    use windows_sys::Win32::Foundation::ERROR_FILE_EXISTS;

    #[test]
    fn create_owner_only_file_applies_single_protected_full_access_owner_ace() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("secret.conf");
        let mut file = create_owner_only_file(&path).unwrap();
        file.write_all(b"secret").unwrap();
        file.sync_all().unwrap();
        drop(file);
        assert!(is_owner_only_dacl(&path));
        assert_eq!(std::fs::read(&path).unwrap(), b"secret");

        let duplicate = create_owner_only_file(&path).unwrap_err();
        assert_eq!(duplicate.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(duplicate.raw_os_error(), Some(ERROR_FILE_EXISTS as i32));
    }

    #[test]
    fn unsupported_acl_volume_error_classification() {
        assert!(is_unsupported_acl_volume_error(Some(
            ERROR_INVALID_FUNCTION as i32
        )));
        assert!(is_unsupported_acl_volume_error(Some(
            ERROR_NOT_SUPPORTED as i32
        )));
        assert!(is_unsupported_acl_volume_error(Some(
            ERROR_INVALID_PARAMETER as i32
        )));
        assert!(!is_unsupported_acl_volume_error(Some(
            ERROR_FILE_EXISTS as i32
        )));
        assert!(!is_unsupported_acl_volume_error(None));
    }
}
