//! Pure-Rust macOS platform modules (P0/P1).
//!
//! These modules contain no Objective-C/AppKit/IOKit/MediaPlayer FFI and use
//! only `std`, so they can be unit-tested on Linux before Compass wires the
//! native adapters and target dependencies. See `README.md` in this directory
//! for the standalone test harness and the full Compass wiring request.

/// Always-on-top level decision state machine (`NSWindow.level`).
pub mod always_on_top;
#[cfg(target_os = "macos")]
/// Native `NSWindow.level` adapter backed by `objc2-app-kit`.
pub mod always_on_top_native;
/// Idle-inhibit lifecycle state machine (`IOPMAssertion`).
pub mod idle_inhibit;
#[cfg(target_os = "macos")]
/// Native `IOPMAssertion` adapter backed by `objc2-io-kit`.
pub mod idle_inhibit_native;
/// Now Playing metadata/state and remote-command mapping.
pub mod now_playing;
#[cfg(target_os = "macos")]
/// Native `MPNowPlayingInfoCenter`/`MPRemoteCommandCenter` adapter.
pub mod now_playing_native;
/// Open-file normalization and primary/secondary routing.
pub mod open_file;
