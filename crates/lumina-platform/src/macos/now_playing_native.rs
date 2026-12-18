//! Native macOS Now Playing and remote-media-command adapter.
//!
//! This module bridges the pure decision logic in [`super::now_playing`] to
//! `MPNowPlayingInfoCenter` and `MPRemoteCommandCenter` (MediaPlayer.framework).
//! It is compiled only on macOS (`#[cfg(target_os = "macos")]`).
//!
//! Main-thread expectations:
//! * `MPNowPlayingInfoCenter` updates and `MPRemoteCommandCenter` registration /
//!   teardown are expected to run on the main thread (the UI update loop and
//!   `PlatformBridge::shutdown` do this). `NSImage`/artwork objects are
//!   retained on the caller's thread and released when the adapter is dropped;
//!   keep `NowPlayingBridge` on the main thread.
//! * Remote-command handler blocks are invoked by MediaPlayer. They never touch
//!   AppKit; they only lock the shared latest-track-id slot and send mapped
//!   [`PlatformCommand`] values on the thread-safe `crossbeam_channel::Sender`.
//!
//! Artwork is best-effort: local paths are stat-checked (regular file and a
//! conservative size cap) and decoded through `NSImage`. Any failure logs a
//! warning and publishes metadata without artwork so playback is never
//! interrupted.

use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::{Arc, Mutex};

use block2::RcBlock;
use crossbeam_channel::Sender;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, Message};
use objc2_app_kit::NSImage;
use objc2_core_foundation::CGSize;
use objc2_foundation::{NSArray, NSDictionary, NSMutableDictionary, NSNumber, NSString};
use objc2_media_player::{
    MPChangePlaybackPositionCommandEvent, MPMediaItemArtwork, MPMediaItemPropertyAlbumTitle,
    MPMediaItemPropertyArtist, MPMediaItemPropertyArtwork, MPMediaItemPropertyPlaybackDuration,
    MPMediaItemPropertyTitle, MPNowPlayingInfoCenter, MPNowPlayingInfoPropertyElapsedPlaybackTime,
    MPNowPlayingInfoPropertyPlaybackRate, MPNowPlayingPlaybackState, MPRemoteCommand,
    MPRemoteCommandCenter, MPRemoteCommandEvent, MPRemoteCommandHandlerStatus,
    MPSkipIntervalCommandEvent,
};

use crate::PlatformCommand;

use super::now_playing::{
    AppCommandIntent, NowPlayingAction, NowPlayingPublisher, NowPlayingState, PlaybackState,
    RemoteCommand, map_remote_command,
};

/// Upper bound for artwork files decoded into `NSImage` on the UI thread.
const MAX_ARTWORK_BYTES: u64 = 32 * 1024 * 1024;

/// Preferred skip intervals (seconds) advertised for the skip commands.
const SKIP_INTERVALS_SECS: [f64; 2] = [10.0, 30.0];

/// Build a `nowPlayingInfo` dictionary from normalized state.
///
/// Keys follow the `MPMediaItemProperty*` / `MPNowPlayingInfoProperty*`
/// conventions: title, artist, album, duration, elapsed playback time,
/// playback rate, and optional artwork. Empty text fields and a zero duration
/// are omitted; elapsed time and rate are always present.
pub fn build_now_playing_info(
    state: &NowPlayingState,
    artwork: Option<&MPMediaItemArtwork>,
) -> Retained<NSDictionary<NSString, AnyObject>> {
    let info = NSMutableDictionary::<NSString, AnyObject>::new();

    // SAFETY: These are immutable `NSString` constants exported by
    // MediaPlayer.framework and valid for the lifetime of the process.
    let (title_key, artist_key, album_key, duration_key, artwork_key, elapsed_key, rate_key) = unsafe {
        (
            MPMediaItemPropertyTitle,
            MPMediaItemPropertyArtist,
            MPMediaItemPropertyAlbumTitle,
            MPMediaItemPropertyPlaybackDuration,
            MPMediaItemPropertyArtwork,
            MPNowPlayingInfoPropertyElapsedPlaybackTime,
            MPNowPlayingInfoPropertyPlaybackRate,
        )
    };

    if !state.title.is_empty() {
        let value: Retained<AnyObject> = NSString::from_str(&state.title).into();
        info.insert(title_key, &value);
    }
    if let Some(artist) = state.artist.as_deref() {
        let value: Retained<AnyObject> = NSString::from_str(artist).into();
        info.insert(artist_key, &value);
    }
    if let Some(album) = state.album.as_deref() {
        let value: Retained<AnyObject> = NSString::from_str(album).into();
        info.insert(album_key, &value);
    }
    if state.duration_ms > 0 {
        let duration_secs = state.duration_ms as f64 / 1_000.0;
        let value: Retained<AnyObject> = NSNumber::new_f64(duration_secs).into();
        info.insert(duration_key, &value);
    }

    let elapsed_secs = state.position_ms as f64 / 1_000.0;
    let elapsed: Retained<AnyObject> = NSNumber::new_f64(elapsed_secs).into();
    info.insert(elapsed_key, &elapsed);

    let rate: Retained<AnyObject> = NSNumber::new_f64(state.playback_rate).into();
    info.insert(rate_key, &rate);

    if let Some(artwork) = artwork {
        let value: Retained<AnyObject> = artwork.retain().into();
        info.insert(artwork_key, &value);
    }

    // `NSMutableDictionary` derefs to its immutable superclass.
    Retained::from(&*info)
}

/// Publish normalized now-playing metadata and playback state to
/// `MPNowPlayingInfoCenter.default()`.
///
/// Stopped/idle states clear the center instead of publishing stale metadata.
pub fn publish_now_playing(state: &NowPlayingState, artwork: Option<&MPMediaItemArtwork>) {
    if state.should_clear() {
        clear_now_playing();
        return;
    }
    let info = build_now_playing_info(state, artwork);
    // SAFETY: MediaPlayer APIs are called with valid Foundation objects built
    // above; all arguments are retained by the callee and we are on the
    // documented main-thread call path.
    unsafe {
        let center = MPNowPlayingInfoCenter::defaultCenter();
        center.setNowPlayingInfo(Some(&info));
        center.setPlaybackState(playback_state_for(state.state));
    }
}

/// Resolve an optional local cover-art URL (for example a cached `file://`
/// URL from the UI) into a local path for [`NowPlayingBridge::update`].
pub fn artwork_path_for_url(art_url: Option<&str>) -> Option<PathBuf> {
    let raw = art_url?;
    match crate::source_from_arg(raw) {
        lumina_core::MediaSource::LocalPath(path) => Some(path),
        lumina_core::MediaSource::Uri(_) => None,
    }
}

/// Clear now-playing metadata and report the stopped playback state.
pub fn clear_now_playing() {
    // SAFETY: Passing `None` clears `nowPlayingInfo` per Apple's documented
    // contract; the center is a process-wide singleton.
    unsafe {
        let center = MPNowPlayingInfoCenter::defaultCenter();
        center.setNowPlayingInfo(None);
        center.setPlaybackState(MPNowPlayingPlaybackState::Stopped);
    }
}

fn playback_state_for(state: PlaybackState) -> MPNowPlayingPlaybackState {
    match state {
        PlaybackState::Playing => MPNowPlayingPlaybackState::Playing,
        PlaybackState::Paused => MPNowPlayingPlaybackState::Paused,
        PlaybackState::Loading => MPNowPlayingPlaybackState::Unknown,
        PlaybackState::Stopped | PlaybackState::Idle => MPNowPlayingPlaybackState::Stopped,
    }
}

/// Best-effort artwork construction from a local image path.
///
/// Rejects non-regular files and files above [`MAX_ARTWORK_BYTES`]; any
/// decode failure logs a warning and returns `None`. The returned
/// `MPMediaItemArtwork` retains an `NSImage` and is safe to keep in the
/// now-playing dictionary while `NowPlayingBridge` holds it.
pub fn artwork_from_path(path: &Path) -> Option<Retained<MPMediaItemArtwork>> {
    let metadata = match std::fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(err) => {
            tracing::debug!(%err, path = %path.display(), "now-playing artwork unavailable");
            return None;
        }
    };
    if !metadata.is_file() {
        tracing::debug!(path = %path.display(), "now-playing artwork is not a regular file");
        return None;
    }
    if metadata.len() == 0 || metadata.len() > MAX_ARTWORK_BYTES {
        tracing::warn!(
            path = %path.display(),
            bytes = metadata.len(),
            "skipping now-playing artwork with unsupported size"
        );
        return None;
    }

    let ns_path = NSString::from_str(&path.to_string_lossy());
    let Some(image) = NSImage::initWithContentsOfFile(NSImage::alloc(), &ns_path) else {
        tracing::warn!(path = %path.display(), "failed to decode now-playing artwork");
        return None;
    };

    let size = image.size();
    let bounds_size = if size.width > 0.0 && size.height > 0.0 {
        size
    } else {
        CGSize::new(512.0, 512.0)
    };
    let retained_image = image.clone();
    let request_handler: RcBlock<dyn Fn(CGSize) -> NonNull<NSImage>> =
        RcBlock::new(move |_requested_size: CGSize| -> NonNull<NSImage> {
            // The closure owns a retained `NSImage`; `MPMediaItemArtwork`
            // retains this block for its lifetime, so the pointer stays valid
            // while the artwork object is alive.
            NonNull::from(&*retained_image)
        });
    // SAFETY: `bounds_size` is finite/positive and the block returns a live
    // retained NSImage pointer for the lifetime of the artwork object.
    let artwork = unsafe {
        MPMediaItemArtwork::initWithBoundsSize_requestHandler(
            MPMediaItemArtwork::alloc(),
            bounds_size,
            &request_handler,
        )
    };
    Some(artwork)
}

/// Owned registration for every `MPRemoteCommandCenter` handler installed by
/// this adapter. Dropping it (or calling [`Self::unregister`]) removes all
/// targets from the shared command center.
pub struct RemoteCommandRegistration {
    targets: Vec<(Retained<MPRemoteCommand>, Retained<AnyObject>)>,
    latest_track_id: Arc<Mutex<Option<u64>>>,
}

impl RemoteCommandRegistration {
    /// Register play, pause, togglePlayPause, nextTrack, previousTrack,
    /// changePlaybackPosition, skipForward and skipBackward handlers.
    ///
    /// Must be called on the main thread. Mapped intents are sent to `sender`
    /// as [`PlatformCommand`] values.
    pub fn register(sender: Sender<PlatformCommand>) -> Self {
        let latest_track_id = Arc::new(Mutex::new(None));
        let mut targets = Vec::new();
        // SAFETY: `sharedCommandCenter` is a process-wide singleton whose
        // command objects are valid for the lifetime of the process.
        let center = unsafe { MPRemoteCommandCenter::sharedCommandCenter() };

        macro_rules! simple_command {
            ($command:ident, $remote:expr) => {{
                // SAFETY: Objective-C command getters return retained
                // `MPRemoteCommand` objects on the main thread.
                let command = unsafe { center.$command() };
                let handler_sender = sender.clone();
                let block = RcBlock::new(
                    move |_event: NonNull<MPRemoteCommandEvent>| -> MPRemoteCommandHandlerStatus {
                        dispatch_intent(&handler_sender, map_remote_command($remote, None))
                    },
                );
                attach_handler(command, &block, &mut targets);
            }};
        }

        simple_command!(playCommand, RemoteCommand::Play);
        simple_command!(pauseCommand, RemoteCommand::Pause);
        simple_command!(togglePlayPauseCommand, RemoteCommand::TogglePlayPause);
        simple_command!(nextTrackCommand, RemoteCommand::Next);
        simple_command!(previousTrackCommand, RemoteCommand::Previous);

        {
            let command = unsafe { center.changePlaybackPositionCommand() }.into_super();
            let handler_sender = sender.clone();
            let track_slot = Arc::clone(&latest_track_id);
            let block = RcBlock::new(
                move |event: NonNull<MPRemoteCommandEvent>| -> MPRemoteCommandHandlerStatus {
                    // SAFETY: MediaPlayer passes a non-null event valid for the
                    // duration of the callback.
                    let event = unsafe { event.as_ref() };
                    let any: &AnyObject = event.as_ref();
                    let Some(position_event) =
                        any.downcast_ref::<MPChangePlaybackPositionCommandEvent>()
                    else {
                        return MPRemoteCommandHandlerStatus::CommandFailed;
                    };
                    // SAFETY: `positionTime` is a value property on the event.
                    let position_secs = unsafe { position_event.positionTime() };
                    let track_id = lock_track_id(&track_slot);
                    dispatch_intent(
                        &handler_sender,
                        map_remote_command(
                            RemoteCommand::ChangePlaybackPosition { position_secs },
                            track_id,
                        ),
                    )
                },
            );
            attach_handler(command, &block, &mut targets);
        }

        {
            let command = unsafe { center.skipForwardCommand() };
            let preferred = NSArray::from_retained_slice(&[
                NSNumber::new_f64(SKIP_INTERVALS_SECS[0]),
                NSNumber::new_f64(SKIP_INTERVALS_SECS[1]),
            ]);
            // SAFETY: `preferred` is an NSArray<NSNumber> of NSTimeIntervals.
            unsafe { command.setPreferredIntervals(&preferred) };
            let handler_sender = sender.clone();
            let block = RcBlock::new(
                move |event: NonNull<MPRemoteCommandEvent>| -> MPRemoteCommandHandlerStatus {
                    // SAFETY: MediaPlayer passes a non-null event valid for the
                    // duration of the callback.
                    let event = unsafe { event.as_ref() };
                    let any: &AnyObject = event.as_ref();
                    let Some(skip_event) = any.downcast_ref::<MPSkipIntervalCommandEvent>() else {
                        return MPRemoteCommandHandlerStatus::CommandFailed;
                    };
                    // SAFETY: `interval` is a value property on the event.
                    let interval = unsafe { skip_event.interval() };
                    dispatch_intent(
                        &handler_sender,
                        map_remote_command(
                            RemoteCommand::SeekRelative {
                                offset_secs: interval.abs(),
                            },
                            None,
                        ),
                    )
                },
            );
            attach_handler(command.into_super(), &block, &mut targets);
        }

        {
            let command = unsafe { center.skipBackwardCommand() };
            let preferred = NSArray::from_retained_slice(&[
                NSNumber::new_f64(SKIP_INTERVALS_SECS[0]),
                NSNumber::new_f64(SKIP_INTERVALS_SECS[1]),
            ]);
            // SAFETY: `preferred` is an NSArray<NSNumber> of NSTimeIntervals.
            unsafe { command.setPreferredIntervals(&preferred) };
            let handler_sender = sender;
            let block = RcBlock::new(
                move |event: NonNull<MPRemoteCommandEvent>| -> MPRemoteCommandHandlerStatus {
                    // SAFETY: MediaPlayer passes a non-null event valid for the
                    // duration of the callback.
                    let event = unsafe { event.as_ref() };
                    let any: &AnyObject = event.as_ref();
                    let Some(skip_event) = any.downcast_ref::<MPSkipIntervalCommandEvent>() else {
                        return MPRemoteCommandHandlerStatus::CommandFailed;
                    };
                    // SAFETY: `interval` is a value property on the event.
                    let interval = unsafe { skip_event.interval() };
                    dispatch_intent(
                        &handler_sender,
                        map_remote_command(
                            RemoteCommand::SeekRelative {
                                offset_secs: -interval.abs(),
                            },
                            None,
                        ),
                    )
                },
            );
            attach_handler(command.into_super(), &block, &mut targets);
        }

        Self {
            targets,
            latest_track_id,
        }
    }

    /// Update the latest track identity used to scope
    /// `changePlaybackPosition` commands.
    pub fn set_track_id(&self, track_id: Option<u64>) {
        let mut slot = lock_track_id_slot(&self.latest_track_id);
        *slot = track_id;
    }

    /// Remove every registered target from `MPRemoteCommandCenter`. Idempotent.
    pub fn unregister(&mut self) {
        for (command, target) in self.targets.drain(..) {
            // SAFETY: `target` is the token returned by
            // `addTargetWithHandler:` for this command.
            unsafe { command.removeTarget(Some(&target)) };
        }
    }
}

impl Drop for RemoteCommandRegistration {
    fn drop(&mut self) {
        self.unregister();
    }
}

type RemoteHandlerBlock =
    RcBlock<dyn Fn(NonNull<MPRemoteCommandEvent>) -> MPRemoteCommandHandlerStatus>;

fn attach_handler(
    command: Retained<MPRemoteCommand>,
    block: &RemoteHandlerBlock,
    targets: &mut Vec<(Retained<MPRemoteCommand>, Retained<AnyObject>)>,
) {
    // Ensure commands respond even if the system had them disabled by default.
    // SAFETY: Objective-C property setter on a valid command object.
    unsafe { command.setEnabled(true) };
    // SAFETY: `block` is a live RcBlock with the expected event handler
    // signature; the returned token is retained for teardown.
    let target = unsafe { command.addTargetWithHandler(block) };
    targets.push((command, target));
}

fn lock_track_id_slot(slot: &Mutex<Option<u64>>) -> std::sync::MutexGuard<'_, Option<u64>> {
    slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn lock_track_id(slot: &Mutex<Option<u64>>) -> Option<u64> {
    *lock_track_id_slot(slot)
}

fn dispatch_intent(
    sender: &Sender<PlatformCommand>,
    intent: Option<AppCommandIntent>,
) -> MPRemoteCommandHandlerStatus {
    let Some(intent) = intent else {
        return MPRemoteCommandHandlerStatus::CommandFailed;
    };
    let command = match intent {
        AppCommandIntent::Play => PlatformCommand::Play,
        AppCommandIntent::Pause => PlatformCommand::Pause,
        AppCommandIntent::TogglePlayPause => PlatformCommand::TogglePlayPause,
        AppCommandIntent::Next => PlatformCommand::Next,
        AppCommandIntent::Previous => PlatformCommand::Previous,
        AppCommandIntent::SeekRelativeMicros(micros) => PlatformCommand::SeekRelativeMicros(micros),
        AppCommandIntent::SetPositionMicros(micros) => PlatformCommand::SetPositionMicros(micros),
        AppCommandIntent::SetPositionForTrackMicros {
            track_id,
            position_micros,
        } => PlatformCommand::SetPositionForTrackMicros {
            track_id,
            position_micros,
        },
    };
    match sender.send(command) {
        Ok(()) => MPRemoteCommandHandlerStatus::Success,
        Err(_) => MPRemoteCommandHandlerStatus::CommandFailed,
    }
}

/// High-level Now Playing bridge combining the pure publisher, artwork cache
/// and `MPRemoteCommandCenter` registration.
///
/// Construct on the main thread; call [`Self::update`] from the UI update loop
/// and [`Self::shutdown`] from `PlatformBridge::shutdown`/`Drop`.
pub struct NowPlayingBridge {
    publisher: NowPlayingPublisher,
    remote: RemoteCommandRegistration,
    artwork_path: Option<PathBuf>,
    artwork: Option<Retained<MPMediaItemArtwork>>,
}

impl NowPlayingBridge {
    /// Create the publisher and register remote command handlers.
    pub fn start(sender: Sender<PlatformCommand>) -> Self {
        Self {
            publisher: NowPlayingPublisher::new(),
            remote: RemoteCommandRegistration::register(sender),
            artwork_path: None,
            artwork: None,
        }
    }

    /// Feed a normalized now-playing state, update the remote-seek track
    /// identity and apply the pure [`NowPlayingPublisher`] decision.
    pub fn update(
        &mut self,
        state: &NowPlayingState,
        artwork_path: Option<&Path>,
        now_ms: u64,
    ) -> NowPlayingAction {
        self.remote.set_track_id(if state.should_clear() {
            None
        } else {
            Some(state.track_id)
        });
        let action = self.publisher.decide(state, now_ms);
        match action {
            NowPlayingAction::Publish => {
                self.update_artwork(artwork_path);
                publish_now_playing(state, self.artwork.as_deref());
            }
            NowPlayingAction::Clear => {
                self.artwork = None;
                self.artwork_path = None;
                clear_now_playing();
            }
            NowPlayingAction::None => {}
        }
        action
    }

    /// Update the shared track identity without changing the publisher.
    pub fn set_track_id(&self, track_id: Option<u64>) {
        self.remote.set_track_id(track_id);
    }

    /// Clear now-playing info and release cached artwork.
    pub fn clear(&mut self) {
        self.artwork = None;
        self.artwork_path = None;
        clear_now_playing();
    }

    /// Clear now-playing info and unregister remote command handlers.
    pub fn shutdown(&mut self) {
        self.clear();
        self.remote.unregister();
    }

    fn update_artwork(&mut self, path: Option<&Path>) {
        if self.artwork_path.as_deref() == path {
            return;
        }
        self.artwork_path = path.map(Path::to_path_buf);
        self.artwork = path.and_then(artwork_from_path);
    }
}

impl Drop for NowPlayingBridge {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::macos::now_playing::{AppCommandIntent, map_remote_command};

    #[test]
    fn intent_maps_to_platform_commands() {
        let (sender, receiver) = crossbeam_channel::unbounded();
        assert_eq!(
            dispatch_intent(&sender, Some(AppCommandIntent::Play)),
            MPRemoteCommandHandlerStatus::Success
        );
        assert_eq!(
            dispatch_intent(&sender, Some(AppCommandIntent::Pause)),
            MPRemoteCommandHandlerStatus::Success
        );
        assert_eq!(
            dispatch_intent(&sender, Some(AppCommandIntent::TogglePlayPause)),
            MPRemoteCommandHandlerStatus::Success
        );
        assert_eq!(
            dispatch_intent(&sender, Some(AppCommandIntent::Next)),
            MPRemoteCommandHandlerStatus::Success
        );
        assert_eq!(
            dispatch_intent(&sender, Some(AppCommandIntent::Previous)),
            MPRemoteCommandHandlerStatus::Success
        );
        assert_eq!(
            dispatch_intent(
                &sender,
                Some(AppCommandIntent::SeekRelativeMicros(-5_000_000))
            ),
            MPRemoteCommandHandlerStatus::Success
        );
        assert_eq!(
            dispatch_intent(
                &sender,
                Some(AppCommandIntent::SetPositionMicros(12_000_000))
            ),
            MPRemoteCommandHandlerStatus::Success
        );
        assert_eq!(
            dispatch_intent(
                &sender,
                Some(AppCommandIntent::SetPositionForTrackMicros {
                    track_id: 7,
                    position_micros: 3_000_000,
                }),
            ),
            MPRemoteCommandHandlerStatus::Success
        );
        assert_eq!(
            dispatch_intent(&sender, None),
            MPRemoteCommandHandlerStatus::CommandFailed
        );
        assert_eq!(
            receiver.try_iter().collect::<Vec<_>>(),
            vec![
                PlatformCommand::Play,
                PlatformCommand::Pause,
                PlatformCommand::TogglePlayPause,
                PlatformCommand::Next,
                PlatformCommand::Previous,
                PlatformCommand::SeekRelativeMicros(-5_000_000),
                PlatformCommand::SetPositionMicros(12_000_000),
                PlatformCommand::SetPositionForTrackMicros {
                    track_id: 7,
                    position_micros: 3_000_000,
                },
            ]
        );
    }

    #[test]
    fn change_position_is_track_scoped_through_shared_slot() {
        let slot = Mutex::new(Some(42));
        let intent = map_remote_command(
            RemoteCommand::ChangePlaybackPosition { position_secs: 1.5 },
            lock_track_id(&slot),
        );
        assert_eq!(
            intent,
            Some(AppCommandIntent::SetPositionForTrackMicros {
                track_id: 42,
                position_micros: 1_500_000,
            })
        );
    }
}
