//! Pure-Rust macOS platform modules (P0/P1/P2).
//!
//! These modules contain no Objective-C/AppKit/IOKit/MediaPlayer FFI and use
//! only `std`, so they can be unit-tested on Linux/Windows before Compass wires
//! the native adapters and target dependencies. See `README.md` in this
//! directory for the standalone test harness and the full Compass wiring
//! request.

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
/// Menu bar (`NSStatusItem`) model and shared-command mapping.
pub mod menu_bar;
#[cfg(target_os = "macos")]
/// Native `NSStatusItem`/`NSMenu` adapter backed by `objc2-app-kit`.
pub mod menu_bar_native;
/// Track-change notification payload, setup and delegate state machines.
pub mod notifications;
#[cfg(target_os = "macos")]
/// Native `NSUserNotificationCenter` adapter backed by `objc2-foundation`.
pub mod notifications_native;
/// Now Playing metadata/state and remote-command mapping.
pub mod now_playing;
#[cfg(target_os = "macos")]
/// Native `MPNowPlayingInfoCenter`/`MPRemoteCommandCenter` adapter.
pub mod now_playing_native;
/// Open-file normalization and primary/secondary routing.
pub mod open_file;
/// MacOS power-action strategy selection and error mapping.
pub mod power;
#[cfg(target_os = "macos")]
/// Native IOKit/`login.framework`/AppleScript power-action adapter.
pub mod power_native;
/// MacOS VideoToolbox/Metal EDR renderer negotiation, fallback and
/// capability/parity reporting policy.
pub mod render_policy;
