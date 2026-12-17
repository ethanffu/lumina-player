//! Player snapshot, pure state machine and the backend-agnostic controller.
//!
//! [`PlayerState`] reduces [`PlaybackEvent`]s into snapshot updates plus
//! [`StateEffect`]s (persist, record, OSD, auto-advance). [`PlaybackController`]
//! wires that reducer to a [`PlaybackBackend`], a [`LibraryDb`] and a [`Config`],
//! implementing auto-advance, sibling scanning and resume playback rules.
//! Nothing in this module knows about GPUI, libmpv or D-Bus.

mod controller;
mod osd;
mod player_state;
mod snapshot;

#[cfg(test)]
mod tests;

pub use controller::{ControllerEvent, PlaybackController};
pub use osd::OsdMessage;
pub use player_state::{PlayerState, StateEffect};
pub use snapshot::{
    GlobalSearchHit, GlobalSearchKind, PlayerSnapshot, SleepTimerAction, SleepTimerMode,
    SleepTimerSnapshot, crossfade_gain, format_speed, resume_decision,
};

/// Positions inside the first 5 seconds are never treated as resumable.
pub const RESUME_MIN_SECS: f64 = 5.0;
/// Positions inside the last 10 seconds are never treated as resumable.
pub const RESUME_END_MARGIN_SECS: f64 = 10.0;
/// Playback positions are persisted every 5 seconds while playing.
pub const RESUME_SAVE_INTERVAL_SECS: f64 = 5.0;
/// Maximum absolute subtitle delay in seconds.
pub const MAX_SUBTITLE_DELAY_SECS: f64 = 60.0;
/// Watch time is flushed to storage once at least this many seconds accumulate.
pub const WATCH_TIME_FLUSH_INTERVAL_SECS: f64 = 5.0;
/// Maximum single position-tick delta counted as continuous playback watch time
/// (larger jumps are treated as seeks and ignored).
pub const MAX_WATCH_TIME_DELTA_SECS: f64 = 15.0;
