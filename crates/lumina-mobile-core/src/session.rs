//! Minimal std-only host session lifecycle skeleton (T4 extension point).
//!
//! [`HostSession`] wraps [`HostBridge`] with the explicit initialization and
//! idempotent shutdown lifecycle expected by the future `MobileSession` FFI
//! API. It has no dependency on `lumina-core`, `serde` or FFI crates yet.
//!
//! Extension points for T4:
//!
//! * `start` will accept host-provided `data_dir`/`config_dir` paths and build
//!   the concrete `Config`, `LibraryDb` and `PlaybackController` instead of
//!   relying on process-wide environment variables; repeated `start` with the
//!   same paths stays idempotent and conflicting paths return
//!   [`MobileError::AlreadyInitialized`].
//! * `dispatch` will translate a `BridgeAction` into controller calls and
//!   queued host ops; `poll_ops` returns serializable ops for the host shell.
//! * `on_host_event` feeds host callbacks through the generation/sequence
//!   checks in [`HostBridge::accept_event`] before translating them into
//!   `PlaybackEvent`s; `snapshot`/`capabilities` will project controller state
//!   without moving large pixel buffers across FFI.

use std::sync::Mutex;

use crate::host::{HostBridge, HostEvent, HostOp, MobileError};

/// Lifecycle phase of a [`HostSession`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionPhase {
    /// Constructed but not started; `dispatch` returns [`MobileError::NotInitialized`].
    Created,
    /// Initialized and ready to dispatch ops and accept host events.
    Running,
    /// Shut down; `dispatch` returns [`MobileError::Closed`] and `shutdown` is
    /// idempotent.
    Closed,
}

#[derive(Debug)]
struct SessionState<O> {
    phase: SessionPhase,
    host: HostBridge<O>,
}

/// Thread-safe host session skeleton around a [`HostBridge`].
#[derive(Debug)]
pub struct HostSession<O> {
    inner: Mutex<SessionState<O>>,
}

impl<O> Default for HostSession<O> {
    fn default() -> Self {
        Self::new()
    }
}

impl<O> HostSession<O> {
    /// Create a session in [`SessionPhase::Created`].
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(SessionState {
                phase: SessionPhase::Created,
                host: HostBridge::new(),
            }),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, SessionState<O>> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Current lifecycle phase.
    pub fn phase(&self) -> SessionPhase {
        self.lock().phase
    }

    /// Start the session. Idempotent while already running; returns
    /// [`MobileError::Closed`] after shutdown.
    pub fn start(&self) -> Result<(), MobileError> {
        let mut state = self.lock();
        match state.phase {
            SessionPhase::Created => {
                state.phase = SessionPhase::Running;
                Ok(())
            }
            SessionPhase::Running => Ok(()),
            SessionPhase::Closed => Err(MobileError::Closed),
        }
    }

    /// Shut the session down. Idempotent: late host events are ignored,
    /// queued ops and pending sequences are cleared, and the media generation
    /// advances once.
    pub fn shutdown(&self) {
        let mut state = self.lock();
        if state.phase == SessionPhase::Closed {
            return;
        }
        state.host.close();
        state.phase = SessionPhase::Closed;
    }

    /// Queue one host op for polling, returning its sequence number.
    /// Requires a running session.
    pub fn dispatch(&self, op: O) -> Result<u64, MobileError> {
        let mut state = self.lock();
        ensure_running(state.phase)?;
        state.host.enqueue(op)
    }

    /// Advance the media generation (`Load`/`Stop` transition), discarding
    /// queued ops and pending sequences from the previous generation.
    /// Requires a running session.
    pub fn begin_generation(&self) -> Result<u64, MobileError> {
        let mut state = self.lock();
        ensure_running(state.phase)?;
        state.host.begin_generation()
    }

    /// Drain queued ops in FIFO order. Returns empty before `start` and after
    /// `shutdown`.
    pub fn poll_ops(&self) -> Vec<HostOp<O>> {
        let mut state = self.lock();
        if state.phase != SessionPhase::Running {
            return Vec::new();
        }
        state.host.poll_ops()
    }

    /// Current media generation; `0` before the first `begin_generation`.
    pub fn current_generation(&self) -> u64 {
        self.lock().host.current_generation()
    }

    /// Number of pending command sequences in the current generation.
    pub fn pending_ops(&self) -> usize {
        self.lock().host.pending_count()
    }

    /// Validate and accept one host callback event.
    ///
    /// Returns `Ok(None)` for stale/pre-load generation events and for events
    /// delivered after shutdown; returns `Err(MobileError::NotInitialized)`
    /// before `start`. Accepted events have their optional sequence removed
    /// from pending tracking.
    pub fn on_host_event<E>(&self, event: HostEvent<E>) -> Result<Option<E>, MobileError> {
        let mut state = self.lock();
        match state.phase {
            SessionPhase::Created => Err(MobileError::NotInitialized),
            SessionPhase::Closed => Ok(None),
            SessionPhase::Running => {
                if state.host.accept_event(&event) {
                    Ok(Some(event.event))
                } else {
                    Ok(None)
                }
            }
        }
    }
}

fn ensure_running(phase: SessionPhase) -> Result<(), MobileError> {
    match phase {
        SessionPhase::Created => Err(MobileError::NotInitialized),
        SessionPhase::Running => Ok(()),
        SessionPhase::Closed => Err(MobileError::Closed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_is_idempotent_and_dispatch_requires_running_session() {
        let session: HostSession<&'static str> = HostSession::new();
        assert_eq!(session.phase(), SessionPhase::Created);
        assert_eq!(session.dispatch("play"), Err(MobileError::NotInitialized));
        assert_eq!(
            session.on_host_event(HostEvent {
                generation: 1,
                seq: None,
                event: "state",
            }),
            Err(MobileError::NotInitialized)
        );
        assert!(session.poll_ops().is_empty());

        session.start().unwrap();
        session.start().unwrap(); // idempotent
        assert_eq!(session.phase(), SessionPhase::Running);

        assert_eq!(session.begin_generation().unwrap(), 1);
        let seq = session.dispatch("play").unwrap();
        assert_eq!(seq, 1);
        assert_eq!(session.pending_ops(), 1);
        let ops = session.poll_ops();
        assert_eq!(ops.len(), 1);
        assert_eq!(ops[0].seq, 1);
        assert_eq!(ops[0].generation, 1);
        assert_eq!(ops[0].op, "play");
        assert!(session.poll_ops().is_empty());
    }

    #[test]
    fn generation_and_sequence_isolation_drops_stale_host_events() {
        let session: HostSession<&'static str> = HostSession::new();
        session.start().unwrap();
        assert_eq!(session.begin_generation().unwrap(), 1);
        let play_seq = session.dispatch("play").unwrap();
        let seek_seq = session.dispatch("seek").unwrap();
        assert_eq!((play_seq, seek_seq), (1, 2));

        // Generation 0/stale events are ignored without completing pending seqs.
        assert_eq!(
            session.on_host_event(HostEvent {
                generation: 0,
                seq: Some(play_seq),
                event: "result",
            }),
            Ok(None)
        );
        assert_eq!(
            session.on_host_event(HostEvent {
                generation: 2,
                seq: Some(play_seq),
                event: "result",
            }),
            Ok(None)
        );
        assert_eq!(session.pending_ops(), 2);

        // Current generation event is accepted and completes its sequence.
        assert_eq!(
            session.on_host_event(HostEvent {
                generation: 1,
                seq: Some(play_seq),
                event: "play_result",
            }),
            Ok(Some("play_result"))
        );
        assert_eq!(session.pending_ops(), 1);

        // Advancing generation drops queued ops and pending traces from gen 1.
        let queued = session.dispatch("pause").unwrap();
        assert_eq!(queued, 3);
        assert_eq!(session.begin_generation().unwrap(), 2);
        assert_eq!(session.pending_ops(), 0);
        assert!(session.poll_ops().is_empty());
        assert_eq!(
            session.on_host_event(HostEvent {
                generation: 1,
                seq: Some(seek_seq),
                event: "late_result",
            }),
            Ok(None)
        );
        assert_eq!(
            session.on_host_event(HostEvent {
                generation: 2,
                seq: None,
                event: "prepared",
            }),
            Ok(Some("prepared"))
        );
    }

    #[test]
    fn shutdown_is_idempotent_and_ignores_late_events() {
        let session: HostSession<&'static str> = HostSession::new();
        session.start().unwrap();
        assert_eq!(session.begin_generation().unwrap(), 1);
        session.dispatch("play").unwrap();

        session.shutdown();
        assert_eq!(session.phase(), SessionPhase::Closed);
        assert_eq!(session.current_generation(), 2);
        assert_eq!(session.pending_ops(), 0);
        assert!(session.poll_ops().is_empty());
        assert_eq!(session.dispatch("play"), Err(MobileError::Closed));
        assert_eq!(session.begin_generation(), Err(MobileError::Closed));
        assert_eq!(session.start(), Err(MobileError::Closed));
        assert_eq!(
            session.on_host_event(HostEvent {
                generation: 2,
                seq: None,
                event: "late",
            }),
            Ok(None)
        );

        // Second shutdown is a no-op.
        session.shutdown();
        assert_eq!(session.current_generation(), 2);
        assert_eq!(session.phase(), SessionPhase::Closed);
    }
}
