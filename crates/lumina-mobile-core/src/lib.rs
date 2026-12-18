//! # lumina-mobile-core
//!
//! Mobile-only shared Rust core for **Lumina Player**, owned by Keel.
//!
//! This crate carries platform-agnostic building blocks shared by the planned
//! Android and iOS/iPadOS backends and the HarmonyOS AVPlayer adapter:
//!
//! * [`media`] — pure media contracts extracted from `lumina-backend-mpv`
//!   (`PixelFormat`, `VideoFrame`, `FrameExchange`, `ThumbnailFrame` helpers and
//!   video-probe DTOs) so non-mpv system players can reuse the same types.
//! * [`host`] — a std-only host-driven op/event bridge with monotonic
//!   wrapping-safe sequence assignment, generation isolation, pending
//!   completion tracking, stale/duplicate/malformed event rejection and the
//!   stable [`MobileError`] code/Display surface.
//! * [`session`] — a std-only session lifecycle skeleton with explicit
//!   initialization, idempotent shutdown, poison-lock recovery and host-event
//!   validation.
//! * [`ui_capabilities`] — a pure-data UI-facing capability snapshot and
//!   command-normalization helper mirroring the 39 `BackendFeature`
//!   identifiers and all 46 `PlaybackCommand` capability mappings from
//!   `lumina-core`, with safe bound clamping and forward-compatible parsing
//!   of unknown future feature strings. It also exposes additive P2
//!   core-experience helpers ([`UiP2SubtitleCapabilities`],
//!   [`UiP2PlatformCapabilities`], [`UiP2Group`] and [`UiP2CapabilityView`])
//!   that derive subtitle/track support from the T2 bits and keep
//!   platform-only P2 surfaces behind conservative default-off flags.
//!
//! The crate intentionally has no dependency on `lumina-core`, `serde`, GPUI,
//! libmpv or desktop system libraries. Its only external dependency is
//! `parking_lot`, required by [`media::frame::FrameExchange`]. See `README.md`
//! for the Compass follow-up list once this crate joins the workspace and
//! `docs/mobile-adaptation-t3-spec.md` for the T3 `lumina-core` request.

pub mod host;
pub mod media;
pub mod session;
pub mod ui_capabilities;

pub use host::{FIRST_SEQUENCE, HostBridge, HostEvent, HostEventStatus, HostOp, MobileError};
pub use session::{HostSession, SessionPhase};
pub use ui_capabilities::{
    DEFAULT_SPEED, DEFAULT_VOLUME, MAX_SPEED, MAX_VOLUME, MIN_SPEED, MIN_VOLUME,
    UiCapabilitySnapshot, UiCommand, UiCommandName, UiCommandRejection, UiCommandResolution,
    UiFeature, UiHwDecMode, UiNormalizedCommand, UiP2CapabilityView, UiP2Group,
    UiP2PlatformCapabilities, UiP2SubtitleCapabilities, UiSourceKind,
};
