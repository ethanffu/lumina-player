//! Host-driven playback bridge skeleton (T4 extension point).
//!
//! Mobile system players (HarmonyOS `AVPlayer`, iOS `AVPlayer`, Android
//! Media3) are driven by the platform shell rather than a Rust engine thread:
//! the Rust side enqueues operations tagged with a monotonic sequence number
//! and a media generation, the host polls and executes them, and host
//! callbacks are fed back with the originating generation (and the sequence
//! number for command results). This module captures that contract without
//! depending on `lumina-core`, `serde` or any FFI crate yet.
//!
//! ## Contract rules
//!
//! * Sequence numbers start at [`FIRST_SEQUENCE`] (`1`); `0` is reserved and
//!   rejected as a malformed host event. Assignment wraps from `u64::MAX` to
//!   `1` (skipping `0`) and never reuses a sequence that is still pending in
//!   the current generation. Sequence numbers are monotonic across
//!   generations until the wrap point, even though pending tracking resets
//!   on [`HostBridge::begin_generation`].
//! * A media generation starts at `0` ("no media generation/load yet").
//!   Events for generation `0` are malformed/pre-load and rejected. Each
//!   [`HostBridge::begin_generation`] advances the generation once, clears
//!   queued ops and pending sequence tracking, and makes callbacks from older
//!   generations stale.
//! * A host event with `seq: Some(n)` completes a pending op only when `n` is
//!   pending in the current generation. Unknown sequences, already-completed
//!   (duplicate) sequences and malformed envelopes are rejected without
//!   mutating pending state. Events with `seq: None` are accepted for the
//!   current generation (state/position callbacks).
//! * [`HostBridge::close`] is idempotent: the first call advances the
//!   generation once and clears queued/pending state; later calls are no-ops.
//!   After close, enqueue/begin-generation fail with [`MobileError::Closed`],
//!   all host events are rejected and [`HostBridge::poll_ops`] returns empty.
//!
//! Extension points for T4:
//!
//! * Replace the `HostOp<O>`/`HostEvent<E>` payload generics with concrete
//!   platform op/event DTOs (or wrap these envelopes in serde-capable types
//!   in the FFI crate).
//! * Wrap [`HostBridge`] in a `lumina-core` `PlaybackBackend` adapter that maps
//!   commands to ops and host events to `PlaybackEvent`s, then expose it
//!   through [`crate::session::HostSession`] and the mobile FFI surface.
//! * Map [`MobileError`] to the FFI error enum via [`MobileError::code`] and
//!   [`MobileError::message`]; the stable mapping table lives on
//!   [`MobileError`].
//! * Add platform-specific release/cancel ops and capability negotiation on
//!   top of the same sequence and generation isolation rules.

use std::collections::{HashSet, VecDeque};
use std::fmt;

/// First sequence number assigned by [`HostBridge::enqueue`].
///
/// Sequence `0` is reserved for "no sequence" and rejected in host events.
pub const FIRST_SEQUENCE: u64 = 1;

/// Number of recently completed sequence numbers retained per generation so
/// duplicate completion callbacks can be distinguished from unknown ones.
const COMPLETED_SEQUENCE_HISTORY: usize = 256;

/// Stable error surface for the mobile host/session contract.
///
/// T4 aligns this with the future `MobileError` FFI enum: [`Self::code`]
/// returns stable snake_case identifiers, [`Self::message`] returns the
/// human-readable detail without the prefix, and [`fmt::Display`] renders
/// `"{code}: {message}"`. Constructors below keep future FFI/`CoreError`
/// mapping concise.
///
/// Mapping table for the future `CoreError` conversion (the crate does not
/// depend on `lumina-core` yet):
///
/// | `lumina-core` error | `MobileError` |
/// | --- | --- |
/// | `CoreError::Backend` | [`Self::Backend`] |
/// | `CoreError::Storage` | [`Self::Storage`] |
/// | `CoreError::Io` | [`Self::Io`] |
/// | `CoreError::Config` / `CoreError::Metadata` | [`Self::InvalidInput`] (or `Internal` for config corruption) |
/// | `CoreError::InvalidInput` | [`Self::InvalidInput`] |
/// | `CoreError::UnsupportedFeature(feature)` | [`Self::Unsupported`] with `feature.to_string()` |
/// | app-path/init conflict | [`Self::AlreadyInitialized`] |
/// | session not started | [`Self::NotInitialized`] |
/// | session shut down | [`Self::Closed`] |
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MobileError {
    /// Operation requires an initialized/running session.
    NotInitialized,
    /// Session or bridge was already initialized with different parameters.
    AlreadyInitialized,
    /// Caller supplied invalid input.
    InvalidInput(String),
    /// Feature or command is not supported by this platform backend.
    ///
    /// The detail is the stable identifier of the unsupported feature (for
    /// example a future `BackendFeature::as_str()` string).
    Unsupported(String),
    /// Backend-reported failure.
    Backend(String),
    /// Persistence/storage failure.
    Storage(String),
    /// Filesystem or OS I/O failure.
    Io(String),
    /// Unexpected internal invariant failure.
    Internal(String),
    /// Session or host bridge has been shut down.
    Closed,
}

impl MobileError {
    /// Stable snake_case error code suitable for FFI error mapping.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::NotInitialized => "not_initialized",
            Self::AlreadyInitialized => "already_initialized",
            Self::InvalidInput(_) => "invalid_input",
            Self::Unsupported(_) => "unsupported_feature",
            Self::Backend(_) => "backend",
            Self::Storage(_) => "storage",
            Self::Io(_) => "io",
            Self::Internal(_) => "internal",
            Self::Closed => "closed",
        }
    }

    /// Human-readable message without the stable code prefix.
    pub fn message(&self) -> &str {
        match self {
            Self::NotInitialized => "host session is not initialized",
            Self::AlreadyInitialized => "host session is already initialized",
            Self::InvalidInput(detail)
            | Self::Unsupported(detail)
            | Self::Backend(detail)
            | Self::Storage(detail)
            | Self::Io(detail)
            | Self::Internal(detail) => detail,
            Self::Closed => "host session has been shut down",
        }
    }

    /// Construct [`Self::InvalidInput`].
    pub fn invalid_input(message: impl Into<String>) -> Self {
        Self::InvalidInput(message.into())
    }

    /// Construct [`Self::Unsupported`].
    pub fn unsupported(feature: impl Into<String>) -> Self {
        Self::Unsupported(feature.into())
    }

    /// Construct [`Self::Backend`].
    pub fn backend(detail: impl Into<String>) -> Self {
        Self::Backend(detail.into())
    }

    /// Construct [`Self::Storage`].
    pub fn storage(detail: impl Into<String>) -> Self {
        Self::Storage(detail.into())
    }

    /// Construct [`Self::Io`].
    pub fn io(detail: impl Into<String>) -> Self {
        Self::Io(detail.into())
    }

    /// Construct [`Self::Internal`].
    pub fn internal(detail: impl Into<String>) -> Self {
        Self::Internal(detail.into())
    }
}

impl fmt::Display for MobileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code(), self.message())
    }
}

impl std::error::Error for MobileError {}

impl From<std::io::Error> for MobileError {
    fn from(error: std::io::Error) -> Self {
        Self::from_io(error)
    }
}

impl MobileError {
    /// Convert an I/O error while preserving its message.
    pub fn from_io(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

impl From<MobileError> for String {
    fn from(error: MobileError) -> Self {
        error.to_string()
    }
}

/// One host-executed operation envelope: `{seq, generation, op}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostOp<O> {
    /// Monotonic command sequence assigned by [`HostBridge::enqueue`].
    pub seq: u64,
    /// Media generation in effect when the op was enqueued.
    pub generation: u64,
    /// Platform-specific operation payload.
    pub op: O,
}

/// One host callback envelope: `{generation, seq?, event}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostEvent<E> {
    /// Media generation reported by the host.
    pub generation: u64,
    /// Originating op sequence for command results/errors.
    pub seq: Option<u64>,
    /// Platform-specific event payload.
    pub event: E,
}

/// Classification returned when validating one [`HostEvent`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostEventStatus {
    /// Event is for the current open generation. When it carried `Some(seq)`
    /// that sequence was pending and has now been completed.
    Accepted,
    /// The bridge has been closed; late events are always rejected.
    Closed,
    /// Event carries generation `0` or sequence `0`, both reserved values.
    Malformed,
    /// Event belongs to a different (usually older) media generation.
    StaleGeneration,
    /// `Some(seq)` was already completed in the current generation.
    DuplicateSequence(u64),
    /// `Some(seq)` was never issued in the current generation or is not
    /// pending.
    UnknownSequence(u64),
}

/// Platform-independent host op queue with generation and sequence isolation.
///
/// The bridge is intentionally synchronous and lock-free internally; callers
/// such as [`crate::session::HostSession`] add their own `Mutex` around it.
#[derive(Debug)]
pub struct HostBridge<O> {
    next_seq: u64,
    generation: u64,
    pending: HashSet<u64>,
    completed: VecDeque<u64>,
    ops: VecDeque<HostOp<O>>,
    closed: bool,
}

impl<O> Default for HostBridge<O> {
    fn default() -> Self {
        Self::new()
    }
}

impl<O> HostBridge<O> {
    /// Create an open bridge at generation `0` with no pending ops.
    ///
    /// Generation `0` represents "no media generation yet"; call
    /// [`Self::begin_generation`] before accepting host callbacks for a load.
    pub fn new() -> Self {
        Self {
            next_seq: 0,
            generation: 0,
            pending: HashSet::new(),
            completed: VecDeque::with_capacity(COMPLETED_SEQUENCE_HISTORY),
            ops: VecDeque::new(),
            closed: false,
        }
    }

    /// Current media generation; `Load`/`Stop`-style transitions advance it
    /// via [`Self::begin_generation`].
    pub fn current_generation(&self) -> u64 {
        self.generation
    }

    /// True after [`Self::close`].
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Number of command sequences still awaiting a host result/event.
    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    /// Number of queued ops not yet drained by [`Self::poll_ops`].
    pub fn queued_count(&self) -> usize {
        self.ops.len()
    }

    /// Last sequence number assigned by [`Self::enqueue`] (`0` before the
    /// first enqueue).
    pub fn last_assigned_sequence(&self) -> u64 {
        self.next_seq
    }

    /// True when `seq` is still tracked as pending in the current generation.
    pub fn is_pending(&self, seq: u64) -> bool {
        self.pending.contains(&seq)
    }

    /// Advance the media generation (called for a new `Load` or `Stop`).
    ///
    /// Discards queued ops and pending sequence tracking from the previous
    /// generation so stale host callbacks cannot complete or apply to the new
    /// media. The sequence counter is intentionally not reset; new ops keep
    /// increasing monotonically until the wrapping-safe boundary.
    pub fn begin_generation(&mut self) -> Result<u64, MobileError> {
        if self.closed {
            return Err(MobileError::Closed);
        }
        self.generation = self.generation.wrapping_add(1);
        self.pending.clear();
        self.completed.clear();
        self.ops.clear();
        Ok(self.generation)
    }

    /// Allocate the next sequence number, skipping the reserved `0` on wrap
    /// and any sequence still pending in the current generation.
    fn allocate_sequence(&mut self) -> u64 {
        loop {
            self.next_seq = self.next_seq.wrapping_add(1);
            if self.next_seq != 0 && !self.pending.contains(&self.next_seq) {
                return self.next_seq;
            }
        }
    }

    /// Enqueue one op for host polling, assigning the next monotonic sequence
    /// number and the current generation.
    ///
    /// Returns [`MobileError::Closed`] after [`Self::close`].
    pub fn enqueue(&mut self, op: O) -> Result<u64, MobileError> {
        if self.closed {
            return Err(MobileError::Closed);
        }
        let seq = self.allocate_sequence();
        self.pending.insert(seq);
        self.ops.push_back(HostOp {
            seq,
            generation: self.generation,
            op,
        });
        Ok(seq)
    }

    /// Drain all queued ops in FIFO order.
    ///
    /// Polling never clears pending sequence tracking; completion requires a
    /// host event carrying the sequence. Returns empty after [`Self::close`]
    /// and before any enqueue.
    pub fn poll_ops(&mut self) -> Vec<HostOp<O>> {
        self.ops.drain(..).collect()
    }

    fn remember_completed(&mut self, seq: u64) {
        if self.completed.len() == COMPLETED_SEQUENCE_HISTORY {
            self.completed.pop_front();
        }
        self.completed.push_back(seq);
    }

    fn was_completed(&self, seq: u64) -> bool {
        self.completed.contains(&seq)
    }

    /// Validate and accept one host callback event, returning its
    /// [`HostEventStatus`].
    ///
    /// Only [`HostEventStatus::Accepted`] mutates state. For an accepted event
    /// with `seq: Some(n)`, `n` must be pending in the current generation and
    /// is removed from pending tracking (and remembered for duplicate
    /// detection). Events with `seq: None` are accepted for the current
    /// generation. Stale generations, malformed envelopes (`generation == 0`
    /// or `seq == Some(0)`), unknown sequences and duplicate completions are
    /// rejected without mutating pending state.
    pub fn accept_event_status<E>(&mut self, event: &HostEvent<E>) -> HostEventStatus {
        if self.closed {
            return HostEventStatus::Closed;
        }
        if event.generation == 0 || event.seq == Some(0) {
            return HostEventStatus::Malformed;
        }
        if event.generation != self.generation {
            return HostEventStatus::StaleGeneration;
        }
        if let Some(seq) = event.seq {
            if !self.pending.remove(&seq) {
                return if self.was_completed(seq) {
                    HostEventStatus::DuplicateSequence(seq)
                } else {
                    HostEventStatus::UnknownSequence(seq)
                };
            }
            self.remember_completed(seq);
        }
        HostEventStatus::Accepted
    }

    /// Validate one host callback event.
    ///
    /// Returns `true` only when [`Self::accept_event_status`] accepts the
    /// event (bridge open, non-zero generation matching the current
    /// generation, no malformed sequence, and when a sequence is present it
    /// must be pending in this generation). Stale, malformed, unknown-seq and
    /// duplicate events return `false` without mutating state.
    pub fn accept_event<E>(&mut self, event: &HostEvent<E>) -> bool {
        self.accept_event_status(event) == HostEventStatus::Accepted
    }

    /// Shut the bridge down. Idempotent: the first call advances the
    /// generation and clears queued ops/pending sequences; later calls are
    /// no-ops and all enqueue/begin-generation/event calls are rejected.
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.generation = self.generation.wrapping_add(1);
        self.pending.clear();
        self.completed.clear();
        self.ops.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enqueue_assigns_monotonic_sequences_and_current_generation() {
        let mut bridge = HostBridge::new();
        assert_eq!(bridge.current_generation(), 0);
        assert_eq!(bridge.pending_count(), 0);
        assert_eq!(bridge.queued_count(), 0);
        assert_eq!(bridge.last_assigned_sequence(), 0);

        let first = bridge.enqueue("load").unwrap();
        let second = bridge.enqueue("play").unwrap();
        assert_eq!((first, second), (FIRST_SEQUENCE, 2));
        assert_eq!(bridge.pending_count(), 2);
        assert_eq!(bridge.queued_count(), 2);
        assert_eq!(bridge.last_assigned_sequence(), 2);
        assert!(bridge.is_pending(1));

        let ops = bridge.poll_ops();
        assert_eq!(
            ops,
            vec![
                HostOp {
                    seq: 1,
                    generation: 0,
                    op: "load",
                },
                HostOp {
                    seq: 2,
                    generation: 0,
                    op: "play",
                },
            ]
        );
        assert!(bridge.poll_ops().is_empty());
        assert_eq!(bridge.queued_count(), 0);
        // Polling does not discard pending sequence tracking.
        assert_eq!(bridge.pending_count(), 2);
    }

    #[test]
    fn fifo_poll_drains_batch_and_preserves_order_across_enqueues() {
        let mut bridge = HostBridge::new();
        for op in ["a", "b", "c"] {
            bridge.enqueue(op).unwrap();
        }
        assert_eq!(
            bridge.poll_ops(),
            vec![
                HostOp {
                    seq: 1,
                    generation: 0,
                    op: "a"
                },
                HostOp {
                    seq: 2,
                    generation: 0,
                    op: "b"
                },
                HostOp {
                    seq: 3,
                    generation: 0,
                    op: "c"
                },
            ]
        );
        assert!(bridge.poll_ops().is_empty());
        let seq = bridge.enqueue("d").unwrap();
        assert_eq!(seq, 4);
        assert_eq!(
            bridge.poll_ops(),
            vec![HostOp {
                seq: 4,
                generation: 0,
                op: "d",
            }]
        );
    }

    #[test]
    fn sequence_assignment_wraps_safely_skipping_zero_and_pending() {
        let mut bridge = HostBridge::new();
        bridge.next_seq = u64::MAX;
        assert_eq!(bridge.enqueue("wrap").unwrap(), FIRST_SEQUENCE);
        assert_eq!(bridge.last_assigned_sequence(), 1);
        assert!(bridge.is_pending(1));

        // Force the counter back to 0 while seq 1 is still pending: the next
        // allocation must skip both the reserved 0 and the pending seq 1.
        bridge.next_seq = 0;
        assert_eq!(bridge.enqueue("second").unwrap(), 2);
        assert_eq!(bridge.last_assigned_sequence(), 2);
        assert_eq!(bridge.pending_count(), 2);
    }

    #[test]
    fn begin_generation_clears_stale_ops_and_pending_sequences() {
        let mut bridge = HostBridge::new();
        let seq = bridge.enqueue("play").unwrap();
        assert!(bridge.is_pending(seq));

        assert_eq!(bridge.begin_generation().unwrap(), 1);
        assert!(!bridge.is_pending(seq));
        assert_eq!(bridge.pending_count(), 0);
        assert_eq!(bridge.queued_count(), 0);
        assert!(bridge.poll_ops().is_empty());

        let load_seq = bridge.enqueue("load").unwrap();
        assert_eq!(load_seq, 2);
        let ops = bridge.poll_ops();
        assert_eq!(ops.len(), 1);
        assert_eq!(ops[0].generation, 1);
    }

    #[test]
    fn accept_event_rejects_stale_generations_and_completes_sequences() {
        let mut bridge = HostBridge::new();
        assert_eq!(bridge.begin_generation().unwrap(), 1);
        let seq = bridge.enqueue("set_speed").unwrap();

        // Generation 0 (pre-load) and wrong generations are ignored.
        assert_eq!(
            bridge.accept_event_status(&HostEvent {
                generation: 0,
                seq: Some(seq),
                event: "result",
            }),
            HostEventStatus::Malformed
        );
        assert_eq!(
            bridge.accept_event_status(&HostEvent {
                generation: 2,
                seq: Some(seq),
                event: "result",
            }),
            HostEventStatus::StaleGeneration
        );
        assert!(bridge.is_pending(seq));

        // Current generation event is accepted and resolves the sequence.
        assert!(bridge.accept_event(&HostEvent {
            generation: 1,
            seq: Some(seq),
            event: "result",
        }));
        assert!(!bridge.is_pending(seq));

        // Position/state events without a sequence are still accepted.
        assert_eq!(
            bridge.accept_event_status(&HostEvent {
                generation: 1,
                seq: None,
                event: "state",
            }),
            HostEventStatus::Accepted
        );

        // Advancing the generation makes previously current events stale.
        assert_eq!(bridge.begin_generation().unwrap(), 2);
        assert!(!bridge.accept_event(&HostEvent {
            generation: 1,
            seq: None,
            event: "late_position",
        }));
    }

    #[test]
    fn malformed_zero_generation_and_zero_sequence_events_are_rejected() {
        let mut bridge = HostBridge::new();
        // Even at the initial generation 0, host events for generation 0 are
        // malformed/pre-load and must not mutate state.
        assert_eq!(
            bridge.accept_event_status(&HostEvent {
                generation: 0,
                seq: None,
                event: "state",
            }),
            HostEventStatus::Malformed
        );
        assert_eq!(
            bridge.accept_event_status(&HostEvent {
                generation: 1,
                seq: Some(0),
                event: "result",
            }),
            HostEventStatus::Malformed
        );
        assert_eq!(bridge.pending_count(), 0);

        bridge.begin_generation().unwrap();
        let seq = bridge.enqueue("op").unwrap();
        assert_eq!(
            bridge.accept_event_status(&HostEvent {
                generation: 1,
                seq: Some(0),
                event: "result",
            }),
            HostEventStatus::Malformed
        );
        assert_eq!(
            bridge.accept_event_status(&HostEvent {
                generation: 0,
                seq: Some(seq),
                event: "result",
            }),
            HostEventStatus::Malformed
        );
        assert!(bridge.is_pending(seq));
    }

    #[test]
    fn unknown_and_duplicate_sequence_events_are_rejected_without_mutation() {
        let mut bridge = HostBridge::new();
        bridge.begin_generation().unwrap();
        let seq = bridge.enqueue("op").unwrap();
        let pending_seq = bridge.enqueue("other").unwrap();

        assert_eq!(
            bridge.accept_event_status(&HostEvent {
                generation: 1,
                seq: Some(999),
                event: "unknown",
            }),
            HostEventStatus::UnknownSequence(999)
        );
        assert_eq!(
            bridge.accept_event_status(&HostEvent {
                generation: 1,
                seq: Some(42),
                event: "unknown2",
            }),
            HostEventStatus::UnknownSequence(42)
        );
        assert_eq!(bridge.pending_count(), 2);
        assert!(bridge.is_pending(pending_seq));

        // First completion succeeds; repeating it is classified duplicate.
        assert_eq!(
            bridge.accept_event_status(&HostEvent {
                generation: 1,
                seq: Some(seq),
                event: "result",
            }),
            HostEventStatus::Accepted
        );
        assert!(!bridge.is_pending(seq));
        assert_eq!(
            bridge.accept_event_status(&HostEvent {
                generation: 1,
                seq: Some(seq),
                event: "duplicate",
            }),
            HostEventStatus::DuplicateSequence(seq)
        );
        assert_eq!(bridge.pending_count(), 1);
        assert!(bridge.is_pending(pending_seq));

        // Duplicate history is cleared by a generation switch: the old seq
        // becomes unknown rather than duplicate in the new generation.
        bridge.begin_generation().unwrap();
        assert_eq!(
            bridge.accept_event_status(&HostEvent {
                generation: 2,
                seq: Some(seq),
                event: "old_gen",
            }),
            HostEventStatus::UnknownSequence(seq)
        );
    }

    #[test]
    fn completed_history_is_bounded() {
        let mut bridge = HostBridge::new();
        bridge.begin_generation().unwrap();
        let total = (COMPLETED_SEQUENCE_HISTORY + 10) as u64;
        for _ in 0..total {
            let seq = bridge.enqueue("op").unwrap();
            assert_eq!(
                bridge.accept_event_status(&HostEvent {
                    generation: 1,
                    seq: Some(seq),
                    event: "done",
                }),
                HostEventStatus::Accepted
            );
        }
        assert_eq!(bridge.pending_count(), 0);
        assert_eq!(bridge.completed.len(), COMPLETED_SEQUENCE_HISTORY);
        // Oldest entries evicted from duplicate history; recent ones remain.
        assert_eq!(
            bridge.accept_event_status(&HostEvent {
                generation: 1,
                seq: Some(total),
                event: "duplicate_recent",
            }),
            HostEventStatus::DuplicateSequence(total)
        );
        assert_eq!(
            bridge.accept_event_status(&HostEvent {
                generation: 1,
                seq: Some(1),
                event: "evicted",
            }),
            HostEventStatus::UnknownSequence(1)
        );
    }

    #[test]
    fn close_is_idempotent_and_rejects_later_operations() {
        let mut bridge = HostBridge::new();
        assert_eq!(bridge.begin_generation().unwrap(), 1);
        let seq = bridge.enqueue("play").unwrap();

        bridge.close();
        assert!(bridge.is_closed());
        assert_eq!(bridge.current_generation(), 2);
        assert_eq!(bridge.pending_count(), 0);
        assert_eq!(bridge.queued_count(), 0);
        assert!(bridge.poll_ops().is_empty());

        // Second close does not advance generation again.
        bridge.close();
        assert_eq!(bridge.current_generation(), 2);
        assert_eq!(bridge.pending_count(), 0);

        assert_eq!(bridge.enqueue("play"), Err(MobileError::Closed));
        assert_eq!(bridge.begin_generation(), Err(MobileError::Closed));
        assert_eq!(
            bridge.accept_event_status(&HostEvent {
                generation: 2,
                seq: None,
                event: "late_event",
            }),
            HostEventStatus::Closed
        );
        // Even an event replaying the pre-close sequence is rejected as Closed.
        assert_eq!(
            bridge.accept_event_status(&HostEvent {
                generation: 1,
                seq: Some(seq),
                event: "late_result",
            }),
            HostEventStatus::Closed
        );
        assert!(!bridge.accept_event(&HostEvent {
            generation: 2,
            seq: None,
            event: "late_event",
        }));
        assert_eq!(bridge.pending_count(), 0);
    }

    #[test]
    fn mobile_error_codes_display_and_constructors_are_stable() {
        let cases: [(MobileError, &str, &str, &str); 9] = [
            (
                MobileError::NotInitialized,
                "not_initialized",
                "host session is not initialized",
                "not_initialized: host session is not initialized",
            ),
            (
                MobileError::AlreadyInitialized,
                "already_initialized",
                "host session is already initialized",
                "already_initialized: host session is already initialized",
            ),
            (
                MobileError::invalid_input("bad viewport"),
                "invalid_input",
                "bad viewport",
                "invalid_input: bad viewport",
            ),
            (
                MobileError::unsupported("glsl_shaders"),
                "unsupported_feature",
                "glsl_shaders",
                "unsupported_feature: glsl_shaders",
            ),
            (
                MobileError::backend("decode failed"),
                "backend",
                "decode failed",
                "backend: decode failed",
            ),
            (
                MobileError::storage("db locked"),
                "storage",
                "db locked",
                "storage: db locked",
            ),
            (
                MobileError::io("permission denied"),
                "io",
                "permission denied",
                "io: permission denied",
            ),
            (
                MobileError::internal("invariant"),
                "internal",
                "invariant",
                "internal: invariant",
            ),
            (
                MobileError::Closed,
                "closed",
                "host session has been shut down",
                "closed: host session has been shut down",
            ),
        ];
        for (error, code, message, display) in cases {
            assert_eq!(error.code(), code);
            assert_eq!(error.message(), message);
            assert_eq!(error.to_string(), display);
            assert_eq!(String::from(error.clone()), display);
            assert_eq!(error.to_string(), format!("{code}: {message}"));
        }
        let io: MobileError = std::io::Error::other("boom").into();
        assert_eq!(io, MobileError::Io("boom".to_string()));
        assert_eq!(io.code(), "io");
        assert_eq!(
            MobileError::from_io(std::io::Error::other("x")).message(),
            "x"
        );
    }
}
