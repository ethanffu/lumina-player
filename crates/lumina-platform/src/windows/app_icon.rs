//! Shared Windows application icon loader for the tray and notification UI.
//!
//! Prefers the embedded Lumina icon resource (`1 ICON` in
//! `assets/windows/lumina-player.rc`), then the icon of the running
//! executable via `ExtractIconW`, and finally falls back to the shared
//! `IDI_APPLICATION` icon. The returned [`AppIcon`] owns extracted handles and
//! destroys them in `Drop`; shared resource/system icons are never destroyed
//! (per Win32 `LoadIconW` lifetime rules).

use std::ptr::{null, null_mut};

use windows_sys::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};
use windows_sys::Win32::UI::Shell::ExtractIconW;
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON, IDI_APPLICATION, LoadIconW};

/// Resource id of the embedded application icon compiled from
/// `assets/windows/lumina-player.rc` (`1 ICON`).
const APP_ICON_RESOURCE_ID: u16 = 1;

/// Where the loaded icon handle came from (for debug logging).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppIconSource {
    /// Embedded resource icon (`1 ICON`) from the current executable.
    EmbeddedResource,
    /// First icon extracted from the current executable.
    Executable,
    /// Shared `IDI_APPLICATION` fallback.
    DefaultApplication,
    /// Loading failed entirely (null handle).
    Unavailable,
}

/// Owned or shared icon handle with correct Win32 lifetime management.
pub struct AppIcon {
    handle: HICON,
    owned: bool,
    source: AppIconSource,
}

impl AppIcon {
    /// Load the best available application icon for the current executable.
    ///
    /// Never panics: a null handle is returned if every source fails, and
    /// callers treat a null `HICON` as "omit `NIF_ICON`".
    pub fn load() -> Self {
        // SAFETY: a null module name requests the current executable's module.
        let module = unsafe { GetModuleHandleW(null()) };

        // SAFETY: `module` is the current executable and the resource id is a
        // small integer cast to PCWSTR per the Win32 MAKEINTRESOURCE convention.
        let resource = unsafe { LoadIconW(module, APP_ICON_RESOURCE_ID as usize as *const u16) };
        if !resource.is_null() {
            return Self {
                handle: resource,
                owned: false,
                source: AppIconSource::EmbeddedResource,
            };
        }

        if let Some(extracted) = extract_executable_icon() {
            return Self {
                handle: extracted,
                owned: true,
                source: AppIconSource::Executable,
            };
        }

        // SAFETY: loading the shared system application icon has no other
        // preconditions and the returned shared handle must not be destroyed.
        let fallback = unsafe { LoadIconW(null_mut(), IDI_APPLICATION) };
        Self {
            handle: fallback,
            owned: false,
            source: if fallback.is_null() {
                AppIconSource::Unavailable
            } else {
                AppIconSource::DefaultApplication
            },
        }
    }

    /// Raw handle for `NOTIFYICONDATAW::hIcon` / `WNDCLASSEXW::hIcon`.
    pub fn handle(&self) -> HICON {
        self.handle
    }

    /// True when no icon handle could be loaded.
    pub fn is_null(&self) -> bool {
        self.handle.is_null()
    }

    /// Source of the loaded handle, for diagnostics.
    pub fn source(&self) -> AppIconSource {
        self.source
    }
}

impl Drop for AppIcon {
    fn drop(&mut self) {
        if self.owned && !self.handle.is_null() {
            // SAFETY: `self.handle` came from ExtractIconW and is owned by
            // this struct; DestroyIcon releases it exactly once.
            unsafe {
                DestroyIcon(self.handle);
            }
        }
    }
}

fn extract_executable_icon() -> Option<HICON> {
    let mut buffer = vec![0u16; 32_768];
    // SAFETY: buffer is valid for `buffer.len()` UTF-16 code units; a null
    // module requests the current executable's path.
    let length = unsafe { GetModuleFileNameW(null_mut(), buffer.as_mut_ptr(), buffer.len() as u32) }
        as usize;
    if length == 0 || length >= buffer.len() {
        return None;
    }
    // Ensure NUL termination even if the API returned a full buffer.
    buffer[length] = 0;
    // SAFETY: buffer is NUL-terminated; index 0 requests the first icon.
    let icon = unsafe { ExtractIconW(null_mut(), buffer.as_ptr(), 0) };
    if icon.is_null() { None } else { Some(icon) }
}
