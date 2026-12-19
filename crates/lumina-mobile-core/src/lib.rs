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
//! * [`models`] — pure-data mobile P2/P3 domain models: library
//!   entries/scan/resume, history/playlists/favorites/search, external subtitles
//!   and basic styling sets, playback profiles, bookmarks, watch
//!   stats/sleep timer/continue watching, and danmaku config. Every model has
//!   `Default`, canonical enum identifiers and validation helpers, with no I/O.
//! * [`p2p3_capabilities`] — additive P2/P3 capability reporting
//!   ([`UiP2P3CapabilityView`], [`UiParityCapabilities`],
//!   [`UiParityFeature`], [`UiMobileFeatureGroup`]) covering every mobile P2/P3
//!   group in `docs/PARITY.md`. The 35 snake_case parity identifiers mirror
//!   Compass's shared `ParityFeature` contract as the single canonical mobile
//!   P2/P3 model (default all off, unknown strings preserved); the legacy six
//!   [`UiP2PlatformCapabilities`] flags are derived convenience aliases. The
//!   three fixed owner-approved exemptions ([`UiExemptFeature`]) are separate
//!   deny flags that can never be declared supported and expose a reason, and
//!   explicit per-shell degradation results (`disable`/`hide`/`explain`) are
//!   reported per group.
//! * [`ffi_contract`] — serde-free typed FFI wire DTOs/helpers
//!   ([`UiMobileCapabilitiesWire`], [`UiWireNaming`]) and degradation encoder
//!   for the Kotlin/Swift/ArkTS shell boundary, backed by the English machine
//!   schema `docs/mobile-p2p3-ffi-schema.json` and prose contract
//!   `docs/mobile-p2p3-ffi-contract.md`.
//!
//! The crate intentionally has no dependency on `lumina-core`, `serde`, GPUI,
//! libmpv or desktop system libraries. Its only external dependency is
//! `parking_lot`, required by [`media::frame::FrameExchange`]. See `README.md`
//! for the Compass follow-up list once this crate joins the workspace and
//! `docs/mobile-adaptation-t3-spec.md` for the T3 `lumina-core` request.

pub mod ffi_contract;
pub mod host;
pub mod media;
pub mod models;
pub mod p2p3_capabilities;
pub mod session;
pub mod ui_capabilities;
mod wire_json;

pub use ffi_contract::{
    EXEMPTION_WIRE_KEYS, MobileWireError, P2_PLATFORM_WIRE_KEYS, PARITY_FEATURE_WIRE_KEYS,
    UiMobileCapabilitiesWire, UiWireNaming, decode_capability_payload, encode_degrade_decisions,
    to_camel_case,
};
pub use host::{FIRST_SEQUENCE, HostBridge, HostEvent, HostEventStatus, HostOp, MobileError};
pub use models::{
    BASIC_SUBTITLE_STYLE_PRESETS, Bookmark, ContinueWatchingEntry, DEFAULT_SEARCH_LIMIT,
    DanmakuConfig, DanmakuPosition, ExternalSubtitleCandidate, FavoriteEntry, HistoryEntry,
    LibraryEntry, LibraryMediaKind, LibraryResumePoint, LibraryScanProgress, LibraryScanRequest,
    LibraryScanStatus, MAX_SEARCH_LIMIT, ModelValidationError, PlaybackProfile, Playlist,
    PlaylistEntry, SearchHit, SearchQuery, SearchResultSet, SleepTimer, SleepTimerMode,
    SmartChapterSkipConfig, SubtitleAlignment, SubtitleDiscoveryRequest, SubtitleDiscoveryResult,
    SubtitleFormat, SubtitleStyle, SubtitleStylePreset, WatchStats, WatchStatsSummary,
};
pub use p2p3_capabilities::{
    UNSUPPORTED_CAPABILITY_REASON, UNSUPPORTED_CAPABILITY_REASON_KEY, UiDegradeAction,
    UiDegradeDecision, UiDegradeOutcome, UiDegradePolicy, UiExemptFeature, UiMobileFeatureGroup,
    UiMobileShell, UiP2P3CapabilityView, UiParityCapabilities, UiParityFeature, UiParityTier,
};
pub use session::{HostSession, SessionPhase};
pub use ui_capabilities::{
    DEFAULT_SPEED, DEFAULT_VOLUME, MAX_SPEED, MAX_VOLUME, MIN_SPEED, MIN_VOLUME,
    UiCapabilitySnapshot, UiCommand, UiCommandName, UiCommandRejection, UiCommandResolution,
    UiFeature, UiHwDecMode, UiNormalizedCommand, UiP2CapabilityView, UiP2Group,
    UiP2PlatformCapabilities, UiP2SubtitleCapabilities, UiSourceKind,
};
