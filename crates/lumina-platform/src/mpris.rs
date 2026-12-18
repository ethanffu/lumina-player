//! MPRIS2 D-Bus server (`org.mpris.MediaPlayer2.lumina_player`) with
//! bidirectional control: playback state/metadata sync from the core snapshot
//! and remote Play/Pause/Next/Previous/Seek/SetPosition/Volume/Rate/OpenUri
//! routed back to the UI as [`PlatformCommand`]s.

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crossbeam_channel::Sender;
use mpris_server::zbus::Result as ZbusResult;
use mpris_server::{
    LoopStatus, Metadata, PlaybackStatus as MprisPlaybackStatus, Player, Time, TrackId,
};
use parking_lot::Mutex;
use tokio::sync::mpsc;

use lumina_core::{MediaSource, PlaybackStatus, PlayerSnapshot, Playlist, RepeatMode};

use crate::{LoopStatus as PlatformLoopStatus, PlatformCommand, PlatformError, track_identity};

/// Bus-name suffix; the exported name is `org.mpris.MediaPlayer2.lumina_player`.
pub const BUS_NAME_SUFFIX: &str = "lumina_player";
/// Human readable identity exposed on D-Bus.
pub const IDENTITY: &str = "Lumina Player";

const MPRIS_READY_TIMEOUT: Duration = Duration::from_millis(750);
const MPRIS_BUILD_TIMEOUT: Duration = Duration::from_secs(1);
const MPRIS_OPERATION_TIMEOUT: Duration = Duration::from_millis(500);
const SHUTDOWN_WAIT_TIMEOUT: Duration = Duration::from_millis(500);

/// MPRIS-relevant projection of the player state.
#[derive(Debug, Clone, PartialEq)]
pub struct MprisState {
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub art_url: Option<String>,
    pub source: Option<MediaSource>,
    pub playback_status: PlaybackStatus,
    /// Track-relative playback position exposed through MPRIS.
    pub position_secs: f64,
    /// Track-relative track length exposed through MPRIS.
    pub duration_secs: f64,
    /// Absolute backend position within the backing media file.
    pub absolute_position_secs: f64,
    /// Optional track range start within the backing media file (CUE sheets).
    pub track_range_start: Option<f64>,
    /// Optional track range end within the backing media file.
    pub track_range_end: Option<f64>,
    pub volume_percent: f64,
    pub muted: bool,
    pub speed: f64,
    pub repeat_mode: RepeatMode,
    pub can_go_next: bool,
    pub can_go_previous: bool,
}

fn playlist_navigation_flags(playlist: &Playlist) -> (bool, bool) {
    let len = playlist.len();
    if len <= 1 {
        return (false, false);
    }
    let current = playlist.current_index().filter(|&index| index < len);
    let can_next = match playlist.repeat_mode() {
        RepeatMode::RepeatAll | RepeatMode::RepeatOne | RepeatMode::Shuffle => true,
        RepeatMode::Off => current.is_none_or(|index| index + 1 < len),
    };
    let can_previous = match playlist.repeat_mode() {
        RepeatMode::RepeatAll | RepeatMode::Shuffle => true,
        RepeatMode::Off | RepeatMode::RepeatOne => current.is_some_and(|index| index > 0),
    };
    (can_next, can_previous)
}

impl MprisState {
    /// Build the MPRIS projection from a core snapshot and queue.
    pub fn from_snapshot(snapshot: &PlayerSnapshot, playlist: &Playlist) -> Self {
        let title = snapshot.title.clone();
        let artist = snapshot
            .metadata
            .as_ref()
            .and_then(|meta| meta.artist.clone());
        let album = snapshot
            .metadata
            .as_ref()
            .and_then(|meta| meta.album.clone());
        let (can_go_next, can_go_previous) = playlist_navigation_flags(playlist);
        Self {
            title,
            artist,
            album,
            art_url: None,
            source: snapshot.source.clone(),
            playback_status: snapshot.status,
            position_secs: snapshot.display_position().max(0.0),
            duration_secs: snapshot.display_duration().max(0.0),
            absolute_position_secs: snapshot.position.max(0.0),
            track_range_start: snapshot.track_range_start,
            track_range_end: snapshot.track_range_end,
            volume_percent: snapshot.volume,
            muted: snapshot.muted,
            speed: snapshot.speed,
            repeat_mode: snapshot.repeat_mode,
            can_go_next,
            can_go_previous,
        }
    }

    /// Build the projection and fill artist/album from audio tags (lofty)
    /// when mpv did not report them.
    pub fn from_snapshot_with_tags(
        snapshot: &PlayerSnapshot,
        playlist: &Playlist,
        artist: Option<&str>,
        album: Option<&str>,
        art_url: Option<&str>,
    ) -> Self {
        let mut state = Self::from_snapshot(snapshot, playlist);
        if state.artist.is_none() {
            state.artist = artist
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string);
        }
        if state.album.is_none() {
            state.album = album
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string);
        }
        state.art_url = art_url
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        state
    }

    /// True when anything other than the drifting playback position changed
    /// (a seek jump of more than two seconds also counts).
    pub fn same_significant(&self, other: &Self) -> bool {
        self.title == other.title
            && self.artist == other.artist
            && self.album == other.album
            && self.art_url == other.art_url
            && self.source == other.source
            && self.track_range_start == other.track_range_start
            && self.track_range_end == other.track_range_end
            && self.playback_status == other.playback_status
            && (self.duration_secs - other.duration_secs).abs() < 0.001
            && (self.volume_percent - other.volume_percent).abs() < 0.01
            && self.muted == other.muted
            && (self.speed - other.speed).abs() < 0.001
            && self.repeat_mode == other.repeat_mode
            && self.can_go_next == other.can_go_next
            && self.can_go_previous == other.can_go_previous
            && (self.position_secs - other.position_secs).abs() <= 2.0
    }
}

const SEEK_JUMP_THRESHOLD_SECS: f64 = 2.0;

/// True when both states describe the same track, including its playback
/// range so distinct CUE tracks from one backing file stay separate.
pub(crate) fn same_track(previous: &MprisState, next: &MprisState) -> bool {
    previous.source == next.source
        && previous.title == next.title
        && previous.track_range_start == next.track_range_start
        && previous.track_range_end == next.track_range_end
}

fn is_active_playback(status: PlaybackStatus) -> bool {
    matches!(status, PlaybackStatus::Playing | PlaybackStatus::Paused)
}

/// True when playback jumped on the same track beyond expected playback drift.
pub(crate) fn is_seek_jump(previous: &MprisState, next: &MprisState, elapsed_secs: f64) -> bool {
    // Stop/EOF/idle/loading transitions reset the core position to zero; only
    // seekable Playing/Paused transitions should emit MPRIS Seeked signals.
    if !is_active_playback(previous.playback_status) || !is_active_playback(next.playback_status) {
        return false;
    }
    if !same_track(previous, next) {
        return false;
    }
    let expected_drift = if previous.playback_status == PlaybackStatus::Playing {
        elapsed_secs.max(0.0) * previous.speed.max(0.0)
    } else {
        0.0
    };
    let expected_position = previous.position_secs + expected_drift;
    (next.position_secs - expected_position).abs() > SEEK_JUMP_THRESHOLD_SECS
}

/// Map a core playback status to the MPRIS enum (idle/loading/stopped -> Stopped).
pub fn mpris_playback_status(status: PlaybackStatus) -> MprisPlaybackStatus {
    match status {
        PlaybackStatus::Playing => MprisPlaybackStatus::Playing,
        PlaybackStatus::Paused => MprisPlaybackStatus::Paused,
        PlaybackStatus::Idle | PlaybackStatus::Loading | PlaybackStatus::Stopped => {
            MprisPlaybackStatus::Stopped
        }
    }
}

/// Map a core repeat mode to MPRIS loop status.
pub fn mpris_loop_status(mode: RepeatMode) -> LoopStatus {
    match mode {
        RepeatMode::Off | RepeatMode::Shuffle => LoopStatus::None,
        RepeatMode::RepeatOne => LoopStatus::Track,
        RepeatMode::RepeatAll => LoopStatus::Playlist,
    }
}

/// Map an incoming MPRIS loop status to a core repeat mode.
pub fn loop_status_to_platform(status: LoopStatus) -> PlatformLoopStatus {
    match status {
        LoopStatus::None => PlatformLoopStatus::None,
        LoopStatus::Track => PlatformLoopStatus::Track,
        LoopStatus::Playlist => PlatformLoopStatus::Playlist,
    }
}

/// Convert seconds to an MPRIS microsecond timestamp, clamping invalid values.
pub fn secs_to_time(secs: f64) -> Time {
    if !secs.is_finite() || secs <= 0.0 {
        Time::ZERO
    } else {
        let micros = (secs * 1_000_000.0).min(i64::MAX as f64) as i64;
        Time::from_micros(micros)
    }
}

const TRACK_ID_PREFIX: &str = "/io/github/lumina_player/track/";
const TRACK_ID_ELEMENT_PREFIX: char = 't';

fn is_idle_state(state: &MprisState) -> bool {
    state.source.is_none() && state.title.trim().is_empty()
}

/// Stable D-Bus object path for the current track
/// (`/io/github/lumina_player/track/t<hash>`). The `t` prefix keeps the
/// object-path element valid when the hash starts with a digit.
pub fn track_id_for(state: &MprisState) -> TrackId {
    if is_idle_state(state) {
        return TrackId::NO_TRACK;
    }
    let hash = track_identity(
        state.source.as_ref(),
        &state.title,
        state.track_range_start,
        state.track_range_end,
    );
    let path = format!("{TRACK_ID_PREFIX}{TRACK_ID_ELEMENT_PREFIX}{hash:016x}");
    TrackId::try_from(path.as_str()).unwrap_or(TrackId::NO_TRACK)
}

fn track_identity_from_id(track_id: &TrackId) -> Option<u64> {
    let element = track_id.as_str().strip_prefix(TRACK_ID_PREFIX)?;
    let hex = element.strip_prefix(TRACK_ID_ELEMENT_PREFIX)?;
    if hex.len() != 16 {
        return None;
    }
    u64::from_str_radix(hex, 16).ok()
}

/// Build the MPRIS metadata map for the current state.
pub fn build_metadata(state: &MprisState) -> Metadata {
    if is_idle_state(state) {
        return Metadata::builder().trackid(TrackId::NO_TRACK).build();
    }
    let mut builder = Metadata::builder().trackid(track_id_for(state));
    if !state.title.trim().is_empty() {
        builder = builder.title(state.title.clone());
    }
    if let Some(artist) = state.artist.as_ref().filter(|a| !a.trim().is_empty()) {
        builder = builder.artist([artist.clone()]);
    }
    if let Some(album) = state.album.as_ref().filter(|a| !a.trim().is_empty()) {
        builder = builder.album(album.clone());
    }
    if state.duration_secs > 0.0 {
        builder = builder.length(secs_to_time(state.duration_secs));
    }
    if let Some(uri) = state
        .source
        .as_ref()
        .and_then(MediaSource::file_uri)
        .filter(|uri| !uri.is_empty())
    {
        builder = builder.url(uri);
    }
    if let Some(art_url) = state.art_url.as_ref().filter(|url| !url.trim().is_empty()) {
        builder = builder.art_url(art_url.clone());
    }
    builder.build()
}

enum MprisUpdate {
    State { state: MprisState, seeked: bool },
}

enum ServiceEvent {
    Shutdown,
    ServerDone,
    Update(Box<MprisUpdate>),
    Closed,
}

async fn next_service_event<S>(
    update_rx: &mut mpsc::UnboundedReceiver<MprisUpdate>,
    shutdown_rx: &mut tokio::sync::oneshot::Receiver<()>,
    server: std::pin::Pin<&mut S>,
) -> ServiceEvent
where
    S: std::future::Future<Output = ()>,
{
    tokio::select! {
        biased;
        _ = shutdown_rx => ServiceEvent::Shutdown,
        _ = server => ServiceEvent::ServerDone,
        update = update_rx.recv() => match update {
            Some(update) => ServiceEvent::Update(Box::new(update)),
            None => ServiceEvent::Closed,
        },
    }
}

async fn apply_state(player: &Player, state: &MprisState, seeked: bool) -> ZbusResult<()> {
    player
        .set_playback_status(mpris_playback_status(state.playback_status))
        .await?;
    player.set_metadata(build_metadata(state)).await?;
    let volume = if state.muted {
        0.0
    } else {
        (state.volume_percent / 100.0).max(0.0)
    };
    player.set_volume(volume).await?;
    player.set_rate(state.speed).await?;
    player
        .set_loop_status(mpris_loop_status(state.repeat_mode))
        .await?;
    player
        .set_shuffle(state.repeat_mode == RepeatMode::Shuffle)
        .await?;
    player.set_can_go_next(state.can_go_next).await?;
    player.set_can_go_previous(state.can_go_previous).await?;
    player.set_can_play(true).await?;
    player.set_can_pause(true).await?;
    player.set_can_seek(state.duration_secs > 0.0).await?;
    player.set_position(secs_to_time(state.position_secs));
    if seeked {
        player.seeked(secs_to_time(state.position_secs)).await?;
    }
    Ok(())
}

/// Running MPRIS2 service. Dropping (or calling [`MprisService::shutdown`])
/// stops the D-Bus thread and releases `org.mpris.MediaPlayer2.lumina_player`.
pub struct MprisService {
    update_tx: Option<mpsc::UnboundedSender<MprisUpdate>>,
    shutdown_tx: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Mutex<Option<JoinHandle<()>>>,
    done_rx: Mutex<Option<Receiver<()>>>,
}

fn wait_for_worker(thread: JoinHandle<()>, done_rx: Option<Receiver<()>>) {
    let finished = match done_rx {
        Some(rx) => !matches!(
            rx.recv_timeout(SHUTDOWN_WAIT_TIMEOUT),
            Err(RecvTimeoutError::Timeout)
        ),
        None => false,
    };
    if finished {
        let _ = thread.join();
    } else {
        tracing::warn!(
            timeout_ms = SHUTDOWN_WAIT_TIMEOUT.as_millis(),
            "MPRIS worker did not stop before timeout; detaching"
        );
    }
}

impl MprisService {
    /// Start the MPRIS2 service on a dedicated thread. Returns an error when
    /// no D-Bus session is available, the bus name cannot be acquired, or the
    /// service does not become ready within the startup deadline.
    pub fn start(commands: Sender<PlatformCommand>) -> Result<Self, PlatformError> {
        let (update_tx, mut update_rx) = mpsc::unbounded_channel::<MprisUpdate>();
        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<(), String>>(1);
        let (done_tx, done_rx) = std::sync::mpsc::sync_channel::<()>(1);

        let thread = thread::Builder::new()
            .name("lumina-mpris".into())
            .spawn(move || {
                let run = move || {
                    let runtime = match tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    {
                        Ok(runtime) => runtime,
                        Err(err) => {
                            let _ = ready_tx.send(Err(format!("tokio runtime: {err}")));
                            return;
                        }
                    };
                    let local = tokio::task::LocalSet::new();
                    local.block_on(&runtime, async move {
                        let builder = Player::builder(BUS_NAME_SUFFIX)
                            .identity(IDENTITY)
                            .desktop_entry("io.github.ethanffu.LuminaPlayer")
                            .supported_uri_schemes(["file", "http", "https", "rtsp", "rtmp", "mms"])
                            .supported_mime_types([
                                "video/mp4",
                                "video/x-matroska",
                                "video/webm",
                                "video/quicktime",
                                "video/x-msvideo",
                                "audio/mpeg",
                                "audio/flac",
                                "audio/ogg",
                                "audio/opus",
                                "audio/mp4",
                                "audio/wav",
                            ])
                            .can_quit(true)
                            .can_raise(true)
                            .can_play(true)
                            .can_pause(true)
                            .can_seek(true)
                            .can_go_next(false)
                            .can_go_previous(false)
                            .can_control(true)
                            .minimum_rate(lumina_core::backend::MIN_SPEED)
                            .maximum_rate(lumina_core::backend::MAX_SPEED);
                        let player = match tokio::time::timeout(
                            MPRIS_BUILD_TIMEOUT,
                            builder.build(),
                        )
                        .await
                        {
                            Ok(Ok(player)) => player,
                            Ok(Err(err)) => {
                                let _ = ready_tx.send(Err(format!("D-Bus session: {err}")));
                                return;
                            }
                            Err(_) => {
                                let _ = ready_tx.send(Err(format!(
                                    "D-Bus session timed out after {}ms",
                                    MPRIS_BUILD_TIMEOUT.as_millis()
                                )));
                                return;
                            }
                        };

                        connect_commands(&player, commands);

                        let mut server = std::pin::pin!(player.run());
                        let mut shutdown_rx = shutdown_rx;
                        let _ = ready_tx.send(Ok(()));
                        loop {
                            match next_service_event(
                                &mut update_rx,
                                &mut shutdown_rx,
                                server.as_mut(),
                            )
                            .await
                            {
                                ServiceEvent::Shutdown => {
                                    tracing::debug!("MPRIS shutdown requested");
                                    break;
                                }
                                ServiceEvent::ServerDone => {
                                    tracing::debug!("MPRIS server task ended");
                                    break;
                                }
                                ServiceEvent::Closed => break,
                                ServiceEvent::Update(update) => {
                                    let MprisUpdate::State { state, seeked } = *update;
                                    tokio::select! {
                                        biased;
                                        _ = &mut shutdown_rx => break,
                                        result = tokio::time::timeout(
                                            MPRIS_OPERATION_TIMEOUT,
                                            apply_state(&player, &state, seeked),
                                        ) => match result {
                                            Ok(Ok(())) => {}
                                            Ok(Err(err)) => {
                                                tracing::debug!(%err, "MPRIS state update failed");
                                            }
                                            Err(_) => {
                                                tracing::debug!("MPRIS state update timed out");
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        // Dropping `server` and `player` releases the bus name.
                    });
                };
                run();
                let _ = done_tx.send(());
            })
            .map_err(|err| PlatformError::Mpris(format!("failed to spawn MPRIS thread: {err}")))?;

        match ready_rx.recv_timeout(MPRIS_READY_TIMEOUT) {
            Ok(Ok(())) => Ok(Self {
                update_tx: Some(update_tx),
                shutdown_tx: Some(shutdown_tx),
                thread: Mutex::new(Some(thread)),
                done_rx: Mutex::new(Some(done_rx)),
            }),
            Ok(Err(message)) => {
                drop(update_tx);
                let _ = shutdown_tx.send(());
                wait_for_worker(thread, Some(done_rx));
                Err(PlatformError::Mpris(message))
            }
            Err(RecvTimeoutError::Timeout) => {
                tracing::warn!(
                    timeout_ms = MPRIS_READY_TIMEOUT.as_millis(),
                    "MPRIS service did not become ready before timeout; disabling"
                );
                drop(update_tx);
                let _ = shutdown_tx.send(());
                wait_for_worker(thread, Some(done_rx));
                Err(PlatformError::Mpris(format!(
                    "MPRIS service did not become ready within {}ms",
                    MPRIS_READY_TIMEOUT.as_millis()
                )))
            }
            Err(RecvTimeoutError::Disconnected) => {
                drop(update_tx);
                let _ = shutdown_tx.send(());
                wait_for_worker(thread, Some(done_rx));
                Err(PlatformError::Mpris(
                    "MPRIS thread exited before becoming ready".into(),
                ))
            }
        }
    }

    /// Queue a state update (coalesced by the service thread).
    pub fn update(&self, state: MprisState) {
        self.update_with_seek(state, false);
    }

    pub(crate) fn update_with_seek(&self, state: MprisState, seeked: bool) {
        if let Some(tx) = &self.update_tx {
            let _ = tx.send(MprisUpdate::State { state, seeked });
        }
    }

    /// Stop the service and wait briefly for its thread, detaching it if a
    /// stuck D-Bus operation outlives the shutdown deadline.
    pub fn shutdown(&mut self) {
        if let Some(shutdown_tx) = self.shutdown_tx.take() {
            let _ = shutdown_tx.send(());
        }
        self.update_tx.take();
        let thread = self.thread.lock().take();
        let done_rx = self.done_rx.lock().take();
        if let Some(thread) = thread {
            wait_for_worker(thread, done_rx);
        }
    }
}

impl Drop for MprisService {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn set_position_is_for_current_track(current: Option<TrackId>, requested: &TrackId) -> bool {
    match current {
        Some(current) => current == *requested,
        None => *requested == TrackId::NO_TRACK,
    }
}

/// Translate an MPRIS SetPosition call into a track-scoped relative
/// microsecond command, ignoring requests targeting stale tracks.
fn set_position_command(
    current: Option<TrackId>,
    requested: &TrackId,
    position: Time,
) -> Option<PlatformCommand> {
    if !set_position_is_for_current_track(current, requested) {
        return None;
    }
    let track_id = track_identity_from_id(requested)?;
    Some(PlatformCommand::SetPositionForTrackMicros {
        track_id,
        position_micros: position.as_micros(),
    })
}

fn connect_commands(player: &Player, commands: Sender<PlatformCommand>) {
    macro_rules! simple_cb {
        ($connect:ident, $command:expr) => {{
            let commands = commands.clone();
            player.$connect(move |_| {
                let _ = commands.send($command);
            });
        }};
    }

    simple_cb!(connect_play, PlatformCommand::Play);
    simple_cb!(connect_pause, PlatformCommand::Pause);
    simple_cb!(connect_play_pause, PlatformCommand::TogglePlayPause);
    simple_cb!(connect_stop, PlatformCommand::Stop);
    simple_cb!(connect_next, PlatformCommand::Next);
    simple_cb!(connect_previous, PlatformCommand::Previous);
    simple_cb!(connect_raise, PlatformCommand::Raise);
    simple_cb!(connect_quit, PlatformCommand::Quit);

    {
        let commands = commands.clone();
        player.connect_seek(move |_, offset: Time| {
            let _ = commands.send(PlatformCommand::SeekRelativeMicros(offset.as_micros()));
        });
    }
    {
        let commands = commands.clone();
        player.connect_set_position(move |player, track_id: &TrackId, position: Time| {
            let current = player.metadata().trackid();
            if let Some(command) = set_position_command(current, track_id, position) {
                let _ = commands.send(command);
            }
        });
    }
    {
        let commands = commands.clone();
        player.connect_set_volume(move |_, volume: f64| {
            let _ = commands.send(PlatformCommand::SetVolumePercent(volume * 100.0));
        });
    }
    {
        let commands = commands.clone();
        player.connect_set_rate(move |_, rate: f64| {
            let _ = commands.send(PlatformCommand::SetRate(rate));
        });
    }
    {
        let commands = commands.clone();
        player.connect_set_loop_status(move |_, status: LoopStatus| {
            let _ = commands.send(PlatformCommand::SetLoopStatus(loop_status_to_platform(
                status,
            )));
        });
    }
    {
        let commands = commands.clone();
        player.connect_set_shuffle(move |_, shuffle: bool| {
            let _ = commands.send(PlatformCommand::SetShuffle(shuffle));
        });
    }
    {
        let commands = commands.clone();
        player.connect_open_uri(move |_, uri: &str| {
            let _ = commands.send(PlatformCommand::OpenUri(uri.to_string()));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumina_core::{HwDecMode, MediaMetadata, PlaybackStatus, PlaylistItem};

    fn snapshot() -> PlayerSnapshot {
        PlayerSnapshot {
            status: PlaybackStatus::Playing,
            source: Some(MediaSource::Uri("https://example.com/movie.mkv".into())),
            title: "Movie".into(),
            position: 42.5,
            duration: 120.0,
            volume: 80.0,
            speed: 1.25,
            hwdec_requested: HwDecMode::AutoSafe,
            ..PlayerSnapshot::default()
        }
    }

    #[test]
    fn state_projection_and_significance() {
        let playlist = Playlist::new();
        let base = MprisState::from_snapshot(&snapshot(), &playlist);
        assert_eq!(base.title, "Movie");
        assert_eq!(base.playback_status, PlaybackStatus::Playing);
        assert_eq!(base.volume_percent, 80.0);
        assert!(!base.can_go_next);

        // Position drift under 2s is not significant.
        let mut drifted = base.clone();
        drifted.position_secs += 1.5;
        assert!(base.same_significant(&drifted));

        // Seek jump is significant.
        let mut seeked = base.clone();
        seeked.position_secs += 30.0;
        assert!(!base.same_significant(&seeked));

        // Any other field change is significant.
        let mut louder = base.clone();
        louder.volume_percent = 100.0;
        assert!(!base.same_significant(&louder));
        let mut paused = base.clone();
        paused.playback_status = PlaybackStatus::Paused;
        assert!(!base.same_significant(&paused));

        let mut artwork = base.clone();
        artwork.art_url = Some("file:///tmp/cover.png".into());
        assert!(!base.same_significant(&artwork));
        let mut artwork_changed = artwork.clone();
        artwork_changed.art_url = Some("file:///tmp/cover2.png".into());
        assert!(!artwork.same_significant(&artwork_changed));
        let mut same_artwork = artwork.clone();
        same_artwork.position_secs += 0.5;
        assert!(artwork.same_significant(&same_artwork));

        // Same-URI artist/title/album updates and clearing are significant so
        // the bridge pushes them without waiting for the periodic refresh.
        let mut tagged = base.clone();
        tagged.artist = Some("Artist A".into());
        tagged.album = Some("Album".into());
        let mut artist_updated = tagged.clone();
        artist_updated.artist = Some("Artist B".into());
        assert!(!tagged.same_significant(&artist_updated));
        let mut title_updated = tagged.clone();
        title_updated.title = "Next Song".into();
        assert!(!tagged.same_significant(&title_updated));
        let mut cleared = tagged.clone();
        cleared.artist = None;
        cleared.album = None;
        assert!(!tagged.same_significant(&cleared));
        let mut same_tags = tagged.clone();
        same_tags.position_secs += 0.5;
        assert!(tagged.same_significant(&same_tags));
    }

    #[test]
    fn from_snapshot_with_tags_includes_artwork_url() {
        let playlist = Playlist::new();
        let state = MprisState::from_snapshot_with_tags(
            &snapshot(),
            &playlist,
            Some("Artist"),
            Some("Album"),
            Some(" file:///tmp/cover.jpg "),
        );
        assert_eq!(state.artist.as_deref(), Some("Artist"));
        assert_eq!(state.album.as_deref(), Some("Album"));
        assert_eq!(state.art_url.as_deref(), Some("file:///tmp/cover.jpg"));
    }

    #[test]
    fn playlist_controls_can_go_next_and_previous() {
        let mut playlist = Playlist::new();
        assert!(!MprisState::from_snapshot(&snapshot(), &playlist).can_go_next);
        assert!(!MprisState::from_snapshot(&snapshot(), &playlist).can_go_previous);

        playlist.push(PlaylistItem::new(MediaSource::Uri("https://x/1".into())));
        let single = MprisState::from_snapshot(&snapshot(), &playlist);
        assert!(!single.can_go_next);
        assert!(!single.can_go_previous);

        playlist.push(PlaylistItem::new(MediaSource::Uri("https://x/2".into())));
        playlist.push(PlaylistItem::new(MediaSource::Uri("https://x/3".into())));
        playlist.select(1);
        let middle = MprisState::from_snapshot(&snapshot(), &playlist);
        assert!(middle.can_go_next);
        assert!(middle.can_go_previous);

        playlist.select(2);
        let last = MprisState::from_snapshot(&snapshot(), &playlist);
        assert!(!last.can_go_next, "repeat off at the tail has no next item");
        assert!(last.can_go_previous);

        playlist.select(0);
        let first = MprisState::from_snapshot(&snapshot(), &playlist);
        assert!(first.can_go_next);
        assert!(!first.can_go_previous);

        playlist.set_repeat_mode(RepeatMode::RepeatAll);
        playlist.select(2);
        let repeat_all = MprisState::from_snapshot(&snapshot(), &playlist);
        assert!(repeat_all.can_go_next);
        assert!(repeat_all.can_go_previous);

        playlist.set_repeat_mode(RepeatMode::RepeatOne);
        playlist.select(2);
        let repeat_one_tail = MprisState::from_snapshot(&snapshot(), &playlist);
        assert!(repeat_one_tail.can_go_next);
        assert!(repeat_one_tail.can_go_previous);
        playlist.select(0);
        let repeat_one_head = MprisState::from_snapshot(&snapshot(), &playlist);
        assert!(repeat_one_head.can_go_next);
        assert!(!repeat_one_head.can_go_previous);

        playlist.set_repeat_mode(RepeatMode::Shuffle);
        playlist.select(0);
        let shuffle = MprisState::from_snapshot(&snapshot(), &playlist);
        assert!(shuffle.can_go_next);
        assert!(shuffle.can_go_previous);
    }

    #[test]
    fn status_and_loop_mappings() {
        assert_eq!(
            mpris_playback_status(PlaybackStatus::Playing),
            MprisPlaybackStatus::Playing
        );
        assert_eq!(
            mpris_playback_status(PlaybackStatus::Paused),
            MprisPlaybackStatus::Paused
        );
        for status in [
            PlaybackStatus::Idle,
            PlaybackStatus::Loading,
            PlaybackStatus::Stopped,
        ] {
            assert_eq!(mpris_playback_status(status), MprisPlaybackStatus::Stopped);
        }
        assert_eq!(mpris_loop_status(RepeatMode::Off), LoopStatus::None);
        assert_eq!(mpris_loop_status(RepeatMode::Shuffle), LoopStatus::None);
        assert_eq!(mpris_loop_status(RepeatMode::RepeatOne), LoopStatus::Track);
        assert_eq!(
            mpris_loop_status(RepeatMode::RepeatAll),
            LoopStatus::Playlist
        );
        assert_eq!(
            loop_status_to_platform(LoopStatus::Track),
            PlatformLoopStatus::Track
        );
        assert_eq!(
            loop_status_to_platform(LoopStatus::Playlist),
            PlatformLoopStatus::Playlist
        );
        assert_eq!(
            loop_status_to_platform(LoopStatus::None),
            PlatformLoopStatus::None
        );
    }

    #[test]
    fn metadata_and_track_ids_are_stable_and_valid() {
        let playlist = Playlist::new();
        let mut state = MprisState::from_snapshot(&snapshot(), &playlist);
        state.artist = Some("Artist".into());
        state.album = Some("Album".into());
        state.art_url = Some("file:///tmp/cover.png".into());
        let metadata = build_metadata(&state);
        assert_eq!(metadata.title(), Some("Movie"));
        assert_eq!(metadata.length(), Some(secs_to_time(120.0)));
        assert_eq!(
            metadata.url().as_deref(),
            Some("https://example.com/movie.mkv")
        );
        assert_eq!(metadata.art_url().as_deref(), Some("file:///tmp/cover.png"));
        let first = track_id_for(&state);
        let second = track_id_for(&state);
        assert_eq!(first, second);
        assert!(
            first
                .as_str()
                .starts_with("/io/github/lumina_player/track/")
        );
        assert_ne!(first, TrackId::NO_TRACK);

        state.title = "Other".into();
        assert_ne!(track_id_for(&state), first);
    }

    fn is_valid_dbus_object_path(path: &str) -> bool {
        let Some(rest) = path.strip_prefix('/') else {
            return false;
        };
        !rest.is_empty()
            && rest.split('/').all(|element| {
                let mut chars = element.chars();
                let Some(first) = chars.next() else {
                    return false;
                };
                (first.is_ascii_alphabetic() || first == '_')
                    && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
            })
    }

    #[test]
    fn track_ids_are_valid_dbus_paths_for_many_identities() {
        let playlist = Playlist::new();
        for index in 0..64 {
            let mut snap = snapshot();
            snap.title = format!("Track {index}");
            snap.source = Some(MediaSource::Uri(format!(
                "https://example.com/track-{index}.mp3"
            )));
            let state = MprisState::from_snapshot(&snap, &playlist);
            let id = track_id_for(&state);
            assert_ne!(id, TrackId::NO_TRACK);
            assert!(
                is_valid_dbus_object_path(id.as_str()),
                "invalid D-Bus object path for track {index}: {}",
                id.as_str()
            );
            let element = id
                .as_str()
                .strip_prefix(TRACK_ID_PREFIX)
                .expect("track id prefix");
            assert!(element.starts_with('t'));
            assert_eq!(element.len(), 17);
            assert_eq!(
                track_identity_from_id(&id),
                Some(crate::snapshot_track_identity(&snap))
            );
            assert_eq!(build_metadata(&state).trackid(), Some(id));
        }
    }

    #[test]
    fn idle_state_uses_no_track_metadata() {
        let playlist = Playlist::new();
        let idle_snapshot = PlayerSnapshot {
            status: PlaybackStatus::Idle,
            ..PlayerSnapshot::default()
        };
        let mut state = MprisState::from_snapshot(&idle_snapshot, &playlist);
        state.artist = Some("Stale Artist".into());
        state.album = Some("Stale Album".into());
        state.art_url = Some("file:///tmp/stale.png".into());

        assert_eq!(track_id_for(&state), TrackId::NO_TRACK);
        let metadata = build_metadata(&state);
        assert_eq!(metadata.trackid(), Some(TrackId::NO_TRACK));
        assert_eq!(metadata.title(), None);
        assert_eq!(metadata.artist(), None);
        assert_eq!(metadata.album(), None);
        assert_eq!(metadata.url(), None);
        assert_eq!(metadata.length(), None);
        assert_eq!(metadata.art_url(), None);
    }

    #[test]
    fn stop_and_idle_position_reset_is_not_a_seek_jump() {
        let playlist = Playlist::new();
        let mut playing = snapshot();
        playing.position = 100.0;
        let playing_state = MprisState::from_snapshot(&playing, &playlist);
        for status in [
            PlaybackStatus::Stopped,
            PlaybackStatus::Idle,
            PlaybackStatus::Loading,
        ] {
            let mut reset_snapshot = playing.clone();
            reset_snapshot.status = status;
            reset_snapshot.position = 0.0;
            let reset_state = MprisState::from_snapshot(&reset_snapshot, &playlist);
            assert!(!is_seek_jump(&playing_state, &reset_state, 0.1));
            assert!(!is_seek_jump(&reset_state, &playing_state, 0.1));
        }
    }

    #[test]
    fn queued_updates_do_not_delay_mpris_shutdown() {
        let (update_tx, mut update_rx) = mpsc::unbounded_channel::<MprisUpdate>();
        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<()>(1);
        let (done_tx, done_rx) = std::sync::mpsc::sync_channel::<()>(1);
        let processed = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let processed_thread = processed.clone();
        let thread = std::thread::Builder::new()
            .name("lumina-mpris-shutdown-test".into())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("build test runtime");
                runtime.block_on(async move {
                    let server = std::future::pending::<()>();
                    let mut server = std::pin::pin!(server);
                    let mut shutdown_rx = shutdown_rx;
                    let _ = ready_tx.send(());
                    while let ServiceEvent::Update(_) =
                        next_service_event(&mut update_rx, &mut shutdown_rx, server.as_mut()).await
                    {
                        processed_thread.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                    }
                });
                let _ = done_tx.send(());
            })
            .expect("spawn test service thread");
        ready_rx.recv().expect("service thread ready");
        let state = MprisState::from_snapshot(&snapshot(), &Playlist::new());
        for _ in 0..200 {
            update_tx
                .send(MprisUpdate::State {
                    state: state.clone(),
                    seeked: false,
                })
                .expect("queue update");
        }
        let mut service = MprisService {
            update_tx: Some(update_tx),
            shutdown_tx: Some(shutdown_tx),
            thread: Mutex::new(Some(thread)),
            done_rx: Mutex::new(Some(done_rx)),
        };
        let started = std::time::Instant::now();
        service.shutdown();
        let elapsed = started.elapsed();
        assert!(
            elapsed < std::time::Duration::from_millis(500),
            "shutdown took {elapsed:?}"
        );
        assert!(processed.load(std::sync::atomic::Ordering::SeqCst) < 200);
    }

    #[test]
    fn time_conversion_clamps_invalid_values() {
        assert_eq!(secs_to_time(-5.0), Time::ZERO);
        assert_eq!(secs_to_time(f64::NAN), Time::ZERO);
        assert_eq!(secs_to_time(0.0), Time::ZERO);
        assert_eq!(secs_to_time(1.5).as_micros(), 1_500_000);
    }

    #[test]
    fn seek_jumps_on_the_same_track_are_detected_beyond_expected_drift() {
        let playlist = Playlist::new();
        let base = MprisState::from_snapshot(&snapshot(), &playlist);

        let mut drifted = base.clone();
        drifted.position_secs += 1.0;
        assert!(!is_seek_jump(&base, &drifted, 1.0));

        let mut seeked = base.clone();
        seeked.position_secs += 30.0;
        assert!(is_seek_jump(&base, &seeked, 1.0));

        let mut accelerated = base.clone();
        accelerated.speed = 2.0;
        let mut expected_drift = accelerated.clone();
        expected_drift.position_secs += 4.0;
        assert!(!is_seek_jump(&accelerated, &expected_drift, 2.0));
        assert!(is_seek_jump(&accelerated, &expected_drift, 0.5));

        let mut paused = base.clone();
        paused.playback_status = PlaybackStatus::Paused;
        let mut paused_advanced = paused.clone();
        paused_advanced.position_secs += 5.0;
        assert!(is_seek_jump(&paused, &paused_advanced, 5.0));

        let mut other_track = seeked.clone();
        other_track.title = "Other".into();
        assert!(!is_seek_jump(&base, &other_track, 1.0));
    }

    #[test]
    fn set_position_requires_matching_track_id() {
        let playlist = Playlist::new();
        let state = MprisState::from_snapshot(&snapshot(), &playlist);
        let current = track_id_for(&state);
        let mut other_state = state.clone();
        other_state.title = "Other".into();
        let other = track_id_for(&other_state);

        assert!(set_position_is_for_current_track(
            Some(current.clone()),
            &current
        ));
        assert!(!set_position_is_for_current_track(
            Some(current.clone()),
            &other
        ));
        assert!(!set_position_is_for_current_track(
            Some(current),
            &TrackId::NO_TRACK
        ));
        assert!(set_position_is_for_current_track(None, &TrackId::NO_TRACK));
        assert!(!set_position_is_for_current_track(None, &other));
    }

    fn cue_snapshot(start: f64, end: Option<f64>, position: f64) -> PlayerSnapshot {
        PlayerSnapshot {
            status: PlaybackStatus::Playing,
            source: Some(MediaSource::Uri("file:///music/album.flac".into())),
            title: "CUE Track".into(),
            position,
            duration: 300.0,
            track_range_start: Some(start),
            track_range_end: end,
            ..PlayerSnapshot::default()
        }
    }

    #[test]
    fn cue_tracks_expose_track_relative_position_and_length() {
        let playlist = Playlist::new();
        let ranged = cue_snapshot(60.0, Some(120.0), 75.0);
        let state = MprisState::from_snapshot(&ranged, &playlist);
        assert_eq!(state.position_secs, 15.0);
        assert_eq!(state.duration_secs, 60.0);
        assert_eq!(state.absolute_position_secs, 75.0);
        assert_eq!(state.track_range_start, Some(60.0));
        assert_eq!(state.track_range_end, Some(120.0));

        let metadata = build_metadata(&state);
        assert_eq!(metadata.length(), Some(secs_to_time(60.0)));

        let open_ended = cue_snapshot(150.0, None, 200.0);
        let open_state = MprisState::from_snapshot(&open_ended, &playlist);
        assert_eq!(open_state.position_secs, 50.0);
        assert_eq!(open_state.duration_secs, 150.0);
        assert_eq!(open_state.absolute_position_secs, 200.0);

        let plain = MprisState::from_snapshot(&snapshot(), &playlist);
        assert_eq!(plain.position_secs, 42.5);
        assert_eq!(plain.duration_secs, 120.0);
        assert_eq!(plain.absolute_position_secs, 42.5);
    }

    #[test]
    fn same_file_cue_tracks_have_distinct_track_identity() {
        let playlist = Playlist::new();
        let first = MprisState::from_snapshot(&cue_snapshot(60.0, Some(120.0), 75.0), &playlist);
        let second = MprisState::from_snapshot(&cue_snapshot(120.0, Some(180.0), 121.0), &playlist);
        let first_id = track_id_for(&first);
        let second_id = track_id_for(&second);
        assert_ne!(first_id, second_id);
        assert_eq!(build_metadata(&first).trackid(), Some(first_id));
        assert_eq!(build_metadata(&second).trackid(), Some(second_id));
        assert!(!same_track(&first, &second));
        assert!(!is_seek_jump(&first, &second, 1.0));
        assert!(!first.same_significant(&second));

        // Equal-length consecutive tracks with identical titles still differ.
        let next_equal =
            MprisState::from_snapshot(&cue_snapshot(120.0, Some(180.0), 121.0), &playlist);
        let shifted =
            MprisState::from_snapshot(&cue_snapshot(180.0, Some(240.0), 181.0), &playlist);
        assert!(same_track(&next_equal, &second));
        assert_ne!(track_id_for(&next_equal), track_id_for(&shifted));
        assert!(!same_track(&next_equal, &shifted));
    }

    #[test]
    fn cue_track_identity_survives_live_metadata_updates() {
        let playlist = Playlist::new();
        let mut ranged = cue_snapshot(60.0, Some(120.0), 75.0);
        ranged.metadata = Some(MediaMetadata {
            title: "Backing Album".into(),
            artist: Some("Old Artist".into()),
            album: Some("Old Album".into()),
            ..MediaMetadata::default()
        });
        let before = MprisState::from_snapshot(&ranged, &playlist);
        let id_before = track_id_for(&before);
        assert!(
            id_before
                .as_str()
                .starts_with("/io/github/lumina_player/track/")
        );

        ranged.metadata.as_mut().unwrap().artist = Some("New Artist".into());
        ranged.metadata.as_mut().unwrap().album = None;
        let after = MprisState::from_snapshot(&ranged, &playlist);
        assert_eq!(track_id_for(&after), id_before);
        assert!(same_track(&before, &after));
        assert!(!before.same_significant(&after));
        let metadata = build_metadata(&after);
        assert_eq!(metadata.title(), Some("CUE Track"));
        assert_eq!(metadata.artist(), Some(vec!["New Artist".to_string()]));
        assert_eq!(metadata.album(), None);
    }

    #[test]
    fn set_position_rejects_stale_cue_track_and_keeps_relative_micros() {
        let playlist = Playlist::new();
        let previous = MprisState::from_snapshot(&cue_snapshot(60.0, Some(120.0), 75.0), &playlist);
        let current =
            MprisState::from_snapshot(&cue_snapshot(120.0, Some(180.0), 125.0), &playlist);
        let previous_id = track_id_for(&previous);
        let current_id = track_id_for(&current);
        let position = Time::from_micros(12_500_000);

        assert_eq!(
            set_position_command(Some(current_id.clone()), &previous_id, position),
            None
        );
        assert_eq!(
            set_position_command(Some(current_id.clone()), &current_id, position),
            Some(PlatformCommand::SetPositionForTrackMicros {
                track_id: crate::snapshot_track_identity(&cue_snapshot(120.0, Some(180.0), 125.0)),
                position_micros: 12_500_000,
            })
        );
    }

    #[test]
    fn queued_set_position_from_previous_cue_track_is_ignored_after_advance() {
        let playlist = Playlist::new();
        let track_a = cue_snapshot(60.0, Some(120.0), 75.0);
        let track_b = cue_snapshot(120.0, Some(180.0), 125.0);
        assert_eq!(track_a.source, track_b.source);
        assert_eq!(track_a.title, track_b.title);

        let state_a = MprisState::from_snapshot(&track_a, &playlist);
        let track_a_id = track_id_for(&state_a);
        assert_eq!(
            track_identity_from_id(&track_a_id),
            Some(crate::snapshot_track_identity(&track_a))
        );
        let command = set_position_command(
            Some(track_a_id.clone()),
            &track_a_id,
            Time::from_micros(12_500_000),
        )
        .expect("request for current track A");
        let PlatformCommand::SetPositionForTrackMicros {
            track_id,
            position_micros,
        } = command
        else {
            panic!("expected track-scoped SetPosition command");
        };

        // Playback advances to B before the queued command is consumed.
        assert_eq!(
            crate::track_position_relative_secs(&track_b, track_id, position_micros),
            None
        );
        assert_eq!(
            crate::track_position_relative_secs(&track_a, track_id, position_micros),
            Some(12.5)
        );

        let ordinary = snapshot();
        let ordinary_id = track_id_for(&MprisState::from_snapshot(&ordinary, &playlist));
        let ordinary_command = set_position_command(
            Some(ordinary_id.clone()),
            &ordinary_id,
            Time::from_micros(5_000_000),
        )
        .expect("request for ordinary track");
        let PlatformCommand::SetPositionForTrackMicros {
            track_id,
            position_micros,
        } = ordinary_command
        else {
            panic!("expected track-scoped SetPosition command");
        };
        assert_eq!(
            crate::track_position_relative_secs(&ordinary, track_id, position_micros),
            Some(5.0)
        );
    }
}
