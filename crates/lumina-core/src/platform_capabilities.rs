//! Platform-level host tooling capabilities (external CLI helpers).
//!
//! These bits are deliberately separate from `backend::PlaybackCapabilities`
//! (`BackendFeature`): they gate app-level process-wide helpers (`ffmpeg`,
//! `yt-dlp`) used by export, embedded subtitle extraction, playlist
//! resolution and video probing, not commands handled by a playback backend.
//!
//! Mobile sandboxes (Android/iOS) cannot spawn bundled external executables,
//! and OHOS reports `target_os = "linux", target_env = "ohos"`; all three
//! default to disabled at compile time. Desktop targets keep both enabled.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::backend::CoreError;

/// Compile-time default for external helper availability.
///
/// Explicitly excludes OHOS (`target_os = "linux"` + `target_env = "ohos"`)
/// because the Linux `target_os` predicate alone matches OHOS too.
pub const fn default_external_tools_enabled() -> bool {
    !cfg!(any(
        target_os = "android",
        target_os = "ios",
        all(target_os = "linux", target_env = "ohos")
    ))
}

/// Process-wide availability bits for optional external command-line tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default, rename_all = "snake_case")]
pub struct PlatformCapabilities {
    /// External `ffmpeg` executable may be discovered and spawned.
    pub external_ffmpeg: bool,
    /// External `yt-dlp`/`youtube-dl` executable may be discovered and spawned.
    pub external_ytdlp: bool,
}

impl PlatformCapabilities {
    /// Compile-time platform default (desktop enabled; Android/iOS/OHOS disabled).
    pub const fn platform_default() -> Self {
        Self {
            external_ffmpeg: default_external_tools_enabled(),
            external_ytdlp: default_external_tools_enabled(),
        }
    }

    /// Explicit override for host shells and tests.
    pub const fn with_external_tools(external_ffmpeg: bool, external_ytdlp: bool) -> Self {
        Self {
            external_ffmpeg,
            external_ytdlp,
        }
    }

    /// Desktop/full capability set (both external tools available).
    pub const fn all_available() -> Self {
        Self::with_external_tools(true, true)
    }

    /// Mobile profile: no external helper processes.
    pub const fn mobile_disabled() -> Self {
        Self::with_external_tools(false, false)
    }
}

impl Default for PlatformCapabilities {
    fn default() -> Self {
        Self::platform_default()
    }
}

static PLATFORM_CAPABILITIES: OnceLock<PlatformCapabilities> = OnceLock::new();

/// Install process-wide capabilities (host FFI init or integration tests).
///
/// Thread-safe via `OnceLock`; identical repeat calls are idempotent and
/// conflicting calls return `CoreError::Config` (FFI maps this to
/// `MobileError::AlreadyInitialized`).
pub fn init_platform_capabilities(capabilities: PlatformCapabilities) -> Result<(), CoreError> {
    if let Some(existing) = PLATFORM_CAPABILITIES.get() {
        return if *existing == capabilities {
            Ok(())
        } else {
            Err(CoreError::Config(
                "platform capabilities are already initialized with different values".to_string(),
            ))
        };
    }
    match PLATFORM_CAPABILITIES.set(capabilities) {
        Ok(()) => Ok(()),
        Err(capabilities) => {
            if PLATFORM_CAPABILITIES.get() == Some(&capabilities) {
                Ok(())
            } else {
                Err(CoreError::Config(
                    "platform capabilities are already initialized with different values"
                        .to_string(),
                ))
            }
        }
    }
}

/// Active capabilities: installed override, otherwise compile-time platform default.
pub fn platform_capabilities() -> PlatformCapabilities {
    PLATFORM_CAPABILITIES
        .get()
        .copied()
        .unwrap_or_else(PlatformCapabilities::platform_default)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_follow_compile_time_platform_predicates() {
        let desktop = !cfg!(any(target_os = "android", target_os = "ios"))
            && !cfg!(all(target_os = "linux", target_env = "ohos"));
        assert_eq!(default_external_tools_enabled(), desktop);
        assert_eq!(
            PlatformCapabilities::default(),
            PlatformCapabilities::platform_default()
        );
        assert_eq!(
            PlatformCapabilities::mobile_disabled(),
            PlatformCapabilities::with_external_tools(false, false)
        );
        assert_eq!(
            PlatformCapabilities::all_available(),
            PlatformCapabilities::with_external_tools(true, true)
        );
    }

    #[test]
    fn serde_missing_fields_use_platform_default() {
        let parsed: PlatformCapabilities = serde_json::from_str("{}").unwrap();
        assert_eq!(parsed, PlatformCapabilities::platform_default());

        let partial: PlatformCapabilities =
            serde_json::from_str(r#"{"external_ffmpeg": false}"#).unwrap();
        assert!(!partial.external_ffmpeg);
        assert_eq!(
            partial.external_ytdlp,
            PlatformCapabilities::platform_default().external_ytdlp
        );

        let full = PlatformCapabilities::mobile_disabled();
        let json = serde_json::to_string(&full).unwrap();
        assert_eq!(
            serde_json::from_str::<PlatformCapabilities>(&json).unwrap(),
            full
        );
    }
}
