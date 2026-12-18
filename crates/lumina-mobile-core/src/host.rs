//! Minimal std-only host-driven playback bridge skeleton (T4 extension point).
//!
//! Mobile system players (HarmonyOS `AVPlayer`, iOS `AVPlayer`, Android
//! Media3) are driven by the platform shell rather than a Rust engine thread:
//! the Rust side enqueues operations tagged with a monotonic sequence number
//! and a media generation, the host polls and executes them, and host
//! callbacks are fed back with the originating generation (and the sequence
//! number for command results). This module captures that contract without
//! depending on `lumina-core`, `serde` or any FFI crate yet.
//!
//! Extension points for T4:
//!
//! * Replace the `HostOp<O>`/`HostEvent<E>` payload generics with concrete
//!   platform op/event DTOs (or wrap these envelopes in serde-capable types
//!   in the FFI crate).
//! * Wrap [`HostBridge`] in a `lumina-core` `PlaybackBackend` adapter that maps
//!   commands to ops and host events to `PlaybackEvent`s, then expose it
//!   through [`crate::session::HostSession`] and the mobile FFI surface.
//! * Add platform-specific release/cancel ops and capability negotiation on
//!   top of the same sequence and generation isolation rules.

use std::collections::{HashSet, VecDeque};
use std::fmt;

/// Stable error surface for the mobile host/session contract.
///
/// T4 aligns this with the future `MobileError` FFI enum: [`Self::code`]
/// returns stable snake_case identifiers and [`fmt::Display`] carries a
/// human-readable message. `Unsupported` will carry a `BackendFeature` once
/// the crate may depend on `lumina-core`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MobileError {
    /// Operation requires an initialized/running session.
    NotInitialized,
    /// Session or bridge was already initialized with different parameters.
    AlreadyInitialized,
    /// Caller supplied invalid input.
    InvalidInput(String),
    /// Feature or command is not supported by this platform backend.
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
}

impl fmt::Display for MobileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotInitialized => f.write_str("not_initialized: host session is not initialized"),
            Self::AlreadyInitialized => {
                f.write_str("already_initialized: host session is already initialized")
            }
            Self::InvalidInput(detail) => write!(f, "invalid_input: {detail}"),
            Self::Unsupported(detail) => write!(f, "unsupported_feature: {detail}"),
            Self::Backend(detail) => write!(f, "backend: {detail}"),
            Self::Storage(detail) => write!(f, "storage: {detail}"),
            Self::Io(detail) => write!(f, "io: {detail}"),
            Self::Internal(detail) => write!(f, "internal: {detail}"),
            Self::Closed => f.write_str("closed: host session has been shut down"),
        }
    }
}

impl std::error::Error for MobileError {}

impl From<std::io::Error> for MobileError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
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

/// Platform-independent host op queue with generation and sequence isolation.
///
/// The bridge is intentionally synchronous and lock-free internally; callers
/// such as [`crate::session::HostSession`] add their own `Mutex` around it.
#[derive(Debug)]
pub struct HostBridge<O> {
    next_seq: u64,
    generation: u64,
    pending: HashSet<u64>,
    ops: VecDeque<HostOp<O>>,
    closed: bool,
}

impl<O> Default for HostBridge<O> {
    fn default() -> Self {
        Self::new()
    }
}

impl<O> HostBridge<O> {
    /// Create an open bridge at generation 0 with no pending ops.
    pub fn new() -> Self {
        Self {
            next_seq: 0,
            generation: 0,
            pending: HashSet::new(),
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

    /// True when `seq` is still tracked as pending in the current generation.
    pub fn is_pending(&self, seq: u64) -> bool {
        self.pending.contains(&seq)
    }

    /// Advance the media generation (called for a new `Load` or `Stop`).
    ///
    /// Discards queued ops and pending sequence tracking from the previous
    /// generation so stale host callbacks cannot complete or apply to the new
    /// media.
    pub fn begin_generation(&mut self) -> Result<u64, MobileError> {
        if self.closed {
            return Err(MobileError::Closed);
        }
        self.generation = self.generation.wrapping_add(1);
        self.pending.clear();
        self.ops.clear();
        Ok(self.generation)
    }

    /// Enqueue one op for host polling, assigning the next monotonic sequence
    /// number and the current generation.
    pub fn enqueue(&mut self, op: O) -> Result<u64, MobileError> {
        if self.closed {
            return Err(MobileError::Closed);
        }
        self.next_seq = self.next_seq.wrapping_add(1);
        let seq = self.next_seq;
        self.pending.insert(seq);
        self.ops.push_back(HostOp {
            seq,
            generation: self.generation,
            op,
        });
        Ok(seq)
    }

    /// Drain all queued ops in FIFO order.
    pub fn poll_ops(&mut self) -> Vec<HostOp<O>> {
        self.ops.drain(..).collect()
    }

    /// Validate one host callback event.
    ///
    /// Returns `true` only when the bridge is open, the event carries a
    /// non-zero generation matching the current generation, and (when
    /// present) removes its sequence from pending tracking. Stale or
    /// pre-load events return `false` without mutating state.
    pub fn accept_event<E>(&mut self, event: &HostEvent<E>) -> bool {
        if self.closed || event.generation == 0 || event.generation != self.generation {
            return false;
        }
        if let Some(seq) = event.seq {
            self.pending.remove(&seq);
        }
        true
    }

    /// Shut the bridge down. Idempotent: the first call advances the
    /// generation and clears queued ops/pending sequences; later calls are
    /// no-ops and all enqueue/event calls are rejected.
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.generation = self.generation.wrapping_add(1);
        self.pending.clear();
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

        let first = bridge.enqueue("load").unwrap();
        let second = bridge.enqueue("play").unwrap();
        assert_eq!((first, second), (1, 2));
        assert_eq!(bridge.pending_count(), 2);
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
        // Polling does not discard pending sequence tracking.
        assert_eq!(bridge.pending_count(), 2);
    }

    #[test]
    fn begin_generation_clears_stale_ops_and_pending_sequences() {
        let mut bridge = HostBridge::new();
        let seq = bridge.enqueue("play").unwrap();
        assert!(bridge.is_pending(seq));

        assert_eq!(bridge.begin_generation().unwrap(), 1);
        assert!(!bridge.is_pending(seq));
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
        assert!(!bridge.accept_event(&HostEvent {
            generation: 0,
            seq: Some(seq),
            event: "result",
        }));
        assert!(!bridge.accept_event(&HostEvent {
            generation: 2,
            seq: Some(seq),
            event: "result",
        }));
        assert!(bridge.is_pending(seq));

        // Current generation event is accepted and resolves the sequence.
        assert!(bridge.accept_event(&HostEvent {
            generation: 1,
            seq: Some(seq),
            event: "result",
        }));
        assert!(!bridge.is_pending(seq));

        // Position/state events without a sequence are still accepted.
        assert!(bridge.accept_event(&HostEvent {
            generation: 1,
            seq: None,
            event: "state",
        }));

        // Advancing the generation makes previously current events stale.
        assert_eq!(bridge.begin_generation().unwrap(), 2);
        assert!(!bridge.accept_event(&HostEvent {
            generation: 1,
            seq: None,
            event: "late_position",
        }));
    }

    #[test]
    fn close_is_idempotent_and_rejects_later_operations() {
        let mut bridge = HostBridge::new();
        assert_eq!(bridge.begin_generation().unwrap(), 1);
        bridge.enqueue("play").unwrap();

        bridge.close();
        assert!(bridge.is_closed());
        assert_eq!(bridge.current_generation(), 2);
        assert_eq!(bridge.pending_count(), 0);
        assert!(bridge.poll_ops().is_empty());

        // Second close does not advance generation again.
        bridge.close();
        assert_eq!(bridge.current_generation(), 2);

        assert_eq!(bridge.enqueue("play"), Err(MobileError::Closed));
        assert_eq!(bridge.begin_generation(), Err(MobileError::Closed));
        assert!(!bridge.accept_event(&HostEvent {
            generation: 2,
            seq: None,
            event: "late_event",
        }));
    }

    #[test]
    fn mobile_error_codes_and_display_are_stable() {
        assert_eq!(MobileError::NotInitialized.code(), "not_initialized");
        assert_eq!(MobileError::Closed.code(), "closed");
        assert_eq!(
            MobileError::Unsupported("glsl".to_string()).to_string(),
            "unsupported_feature: glsl"
        );
        let io: MobileError = std::io::Error::other("boom").into();
        assert_eq!(io.code(), "io");
    }
}
