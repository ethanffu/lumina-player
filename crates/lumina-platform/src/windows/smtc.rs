//! Windows System Media Transport Controls (SMTC) provider.
//!
//! Exposes Lumina Player as a system media session so the Windows media
//! overlay, lock screen and hardware media keys can show track metadata and
//! control playback. The service is best-effort like Linux MPRIS2: failures
//! return a clean [`PlatformError::Other`] and callers should log and continue
//! without SMTC.
//!
//! # WinRT / COM notes
//!
//! * `start` initializes the thread's COM apartment (STA; if the thread already
//!   initialized COM in another mode it continues without balancing) and keeps
//!   the apartment, `SystemMediaTransportControls`, `DisplayUpdater` and
//!   timeline properties alive in the service. `shutdown`/`Drop` remove the
//!   `ButtonPressed` handler, clear metadata, disable controls, drop the WinRT
//!   references and only then uninitialize COM. Construct, update and shut down
//!   the service on the same UI/main thread.
//! * Controls are obtained with
//!   `CoCreateInstance(CLSID_SystemMediaTransportControlsInterop)` and
//!   `ISystemMediaTransportControlsInterop::GetForWindow`, so the caller must
//!   pass a live top-level window handle (`hwnd as isize`).
//! * `ButtonPressed` forwards Play/Pause/Stop/Next/Previous as
//!   [`PlatformCommand`] values on the supplied channel.
//! * `PlaybackPositionChangeRequested`, `PlaybackRateChangeRequested`,
//!   `ShuffleEnabledChangeRequested` and `AutoRepeatModeChangeRequested` are
//!   forwarded as the matching shared [`PlatformCommand`] variants when the
//!   OS exposes them (best-effort; subscription failures are logged at debug
//!   level and do not prevent SMTC startup). SMTC has no volume-change-request
//!   event; [`PlatformCommand::SetVolumePercent`] is therefore not emitted
//!   from SMTC.
//! * `DisplayUpdater::SetType` defaults to `Music` because the shared
//!   `PlatformBridge::update` / `SmtcState` contract has no media-kind field;
//!   [`SmtcService::update_with_media_type`] and
//!   [`SmtcService::update_with_media_type_and_artwork`] accept an explicit
//!   [`SmtcMediaType::Video`] once the shared contract forwards media kind.
//!
//! # Required target dependency (Compass/Helm Item 69)
//!
//! ```toml
//! [target.'cfg(target_os = "windows")'.dependencies]
//! windows = { version = "0.61", features = [
//!     "Media",
//!     "Storage_Streams",
//!     "Win32_System_WinRT",
//!     "Win32_System_Com",
//!     "Win32_Foundation",
//! ] }
//! ```
//!
//! # PlatformBridge wiring sketch
//!
//! `PlatformBridge` stores `Option<SmtcService>` (initialized to `None` until
//! the window exists) and gains an `attach_window` method called once the GPUI
//! window is open:
//!
//! ```ignore
//! // PlatformBridge::attach_window (Windows arm)
//! if self.smtc.is_none() {
//!     match windows::smtc::SmtcService::start(hwnd, self.sender.clone()) {
//!         Ok(service) => self.smtc = Some(service),
//!         Err(err) => tracing::debug!(%err, "SMTC service unavailable"),
//!     }
//! }
//!
//! // PlatformBridge::update (Windows arm)
//! if let Some(smtc) = &self.smtc {
//!     let state = windows::smtc::SmtcState {
//!         title: snapshot.title.clone(),
//!         artist: /* snapshot metadata or tag fallback */,
//!         album: /* snapshot metadata or tag fallback */,
//!         playback_status: windows::smtc::SmtcPlaybackStatus::from(snapshot.status),
//!         position_secs: snapshot.display_position(),
//!         duration_secs: snapshot.display_duration(),
//!         rate: snapshot.speed,
//!     };
//!     smtc.update_with_media_type_and_artwork(&state, media_type, art_url);
//! }
//!
//! // PlatformBridge::shutdown (Windows arm)
//! if let Some(mut smtc) = self.smtc.take() {
//!     smtc.shutdown();
//! }
//! ```
//!
//! `update` normalizes/sanitizes state and artwork through [`smtc_logic`] and
//! skips all WinRT calls when nothing significant changed (metadata, artwork,
//! playback status, duration, rate, or position drift beyond
//! [`smtc_logic::POSITION_REFRESH_SECS`]). Even on significant updates it only
//! touches the changed WinRT properties.
//!
//! # Artwork thumbnail handling
//!
//! [`SmtcService::update_with_media_type_and_artwork`] accepts an optional
//! artwork path/URL (the shared `art_url` cover-art `file://` URL). The value
//! is normalized with [`smtc_logic::sanitize_artwork_url`] and stored in the
//! cached update; artwork changes (including clearing to `None`) force a
//! metadata refresh. When `Some`, [`apply_thumbnail`] creates a
//! `Windows::Foundation::Uri` and a
//! `Windows::Storage::Streams::RandomAccessStreamReference::CreateFromUri` and
//! calls `DisplayUpdater::SetThumbnail`; when `None`, it clears the thumbnail
//! with `SetThumbnail(None)` so no stale image remains. Thumbnail WinRT
//! failures are non-fatal and logged at debug level like other SMTC updates
//! (metadata still updates). The `Storage_Streams` feature is enabled on the
//! Windows `windows` 0.61 dependency (Compass PR #131); shared
//! `PlatformBridge::update` still needs to forward `art_url` to this method.

use std::ffi::c_void;
use std::sync::Mutex;

use crossbeam_channel::Sender;
use windows::Foundation::{TimeSpan, TypedEventHandler, Uri};
use windows::Media::{
    AutoRepeatModeChangeRequestedEventArgs, MediaPlaybackStatus, MediaPlaybackType,
    PlaybackPositionChangeRequestedEventArgs, PlaybackRateChangeRequestedEventArgs,
    ShuffleEnabledChangeRequestedEventArgs, SystemMediaTransportControls,
    SystemMediaTransportControlsButtonPressedEventArgs, SystemMediaTransportControlsDisplayUpdater,
    SystemMediaTransportControlsTimelineProperties,
};
use windows::Storage::Streams::RandomAccessStreamReference;
use windows::Win32::Foundation::{HWND, RPC_E_CHANGED_MODE};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
use windows::core::{GUID, HSTRING, Result as WindowsResult};

use crate::windows::smtc_logic::{self, SmtcTimeline};
pub use crate::windows::smtc_logic::{
    SmtcButton, SmtcMediaType, SmtcMetadata, SmtcPlaybackStatus, SmtcState,
};
use crate::{PlatformCommand, PlatformError};

/// `CLSID_SystemMediaTransportControlsInterop`
/// (`{E2F64E68-AC4D-4C2F-B8E0-9A3B1A5B4F1C}`).
pub const SMTC_INTEROP_CLSID: GUID = GUID::from_u128(0xe2f64e68_ac4d_4c2f_b8e0_9a3b1a5b4f1c);

/// Owns a successful `CoInitializeEx` call on the service thread.
struct ComApartment {
    uninitialize: bool,
}

impl ComApartment {
    fn acquire() -> WindowsResult<Self> {
        // SAFETY: CoInitializeEx has no other preconditions; every successful
        // call (S_OK or S_FALSE) is balanced by CoUninitialize in Drop.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr.is_ok() {
            Ok(Self { uninitialize: true })
        } else if hr == RPC_E_CHANGED_MODE {
            // COM is already initialized on this thread in another apartment
            // (for example MTA by the UI host). Continue without balancing
            // because this call did not increment the COM init count.
            Ok(Self {
                uninitialize: false,
            })
        } else {
            Err(hr.into())
        }
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        if self.uninitialize {
            // SAFETY: pairs the successful CoInitializeEx call on this thread.
            unsafe {
                CoUninitialize();
            }
        }
    }
}

struct SmtcTokens {
    button: Option<i64>,
    position: Option<i64>,
    rate: Option<i64>,
    shuffle: Option<i64>,
    repeat: Option<i64>,
}

impl SmtcTokens {
    fn remove_all(&mut self, controls: &SystemMediaTransportControls) {
        if let Some(token) = self.button.take() {
            let _ = controls.RemoveButtonPressed(token);
        }
        if let Some(token) = self.position.take() {
            let _ = controls.RemovePlaybackPositionChangeRequested(token);
        }
        if let Some(token) = self.rate.take() {
            let _ = controls.RemovePlaybackRateChangeRequested(token);
        }
        if let Some(token) = self.shuffle.take() {
            let _ = controls.RemoveShuffleEnabledChangeRequested(token);
        }
        if let Some(token) = self.repeat.take() {
            let _ = controls.RemoveAutoRepeatModeChangeRequested(token);
        }
    }
}

struct CachedSmtcUpdate {
    state: SmtcState,
    media_type: SmtcMediaType,
    /// Normalized artwork URI/path, `None` when no thumbnail is set.
    artwork: Option<String>,
}

struct SmtcInner {
    controls: SystemMediaTransportControls,
    updater: SystemMediaTransportControlsDisplayUpdater,
    timeline: SystemMediaTransportControlsTimelineProperties,
    tokens: SmtcTokens,
    cache: Mutex<Option<CachedSmtcUpdate>>,
}

/// Running SMTC provider. Dropping the service (or calling
/// [`SmtcService::shutdown`]) unregisters media controls and releases all COM
/// and WinRT references.
pub struct SmtcService {
    state: Option<SmtcInner>,
    apartment: Option<ComApartment>,
}

impl SmtcService {
    /// Attach SMTC to the window identified by `hwnd` (`HWND` as `isize`).
    ///
    /// Registers a `ButtonPressed` handler that forwards Play, Pause, Stop,
    /// Next and Previous on `sender`. Returns a classified, non-fatal
    /// [`PlatformError::Other`] when COM/WinRT activation fails.
    pub fn start(hwnd: isize, sender: Sender<PlatformCommand>) -> Result<Self, PlatformError> {
        if !smtc_logic::is_valid_hwnd(hwnd) {
            return Err(PlatformError::Other(smtc_logic::format_error_message(
                "start",
                0x8007_0057_u32 as i32,
                "window handle is null",
            )));
        }
        let apartment = ComApartment::acquire().map_err(|err| {
            let hresult = err.code().0;
            PlatformError::Other(smtc_logic::format_error_message(
                "COM initialization",
                hresult,
                &err.message(),
            ))
        })?;
        // `windows` 0.61 wraps HWND as a transparent newtype around `*mut c_void`.
        let hwnd = HWND(hwnd as *mut c_void);
        let inner = create_controls(hwnd, sender)?;
        Ok(Self {
            state: Some(inner),
            apartment: Some(apartment),
        })
    }

    /// Push normalized playback state to SMTC using the default `Music` media
    /// type (the shared update contract has no media-kind field yet).
    /// Redundant updates are skipped and each WinRT property is only touched
    /// when its corresponding value changed significantly.
    pub fn update(&self, state: &SmtcState) {
        self.update_with_media_type_and_artwork(state, SmtcMediaType::Music, None);
    }

    /// Push normalized playback state with an explicit media type and no
    /// artwork change.
    ///
    /// Switching between `Music` and `Video` always refreshes display
    /// metadata. Redundant updates are skipped and each WinRT property is only
    /// touched when its corresponding value changed significantly.
    pub fn update_with_media_type(&self, state: &SmtcState, media_type: SmtcMediaType) {
        self.update_with_media_type_and_artwork(state, media_type, None);
    }

    /// Push normalized playback state with an explicit media type and optional
    /// artwork path/URI for the display updater thumbnail.
    ///
    /// `artwork` is sanitized with [`smtc_logic::sanitize_artwork_url`]; a
    /// change between `Some`/`None` or between distinct URIs refreshes display
    /// metadata (`SetThumbnail` is applied or cleared) and updates the cache.
    /// Redundant updates are skipped and each WinRT property is only touched
    /// when its corresponding value changed significantly.
    pub fn update_with_media_type_and_artwork(
        &self,
        state: &SmtcState,
        media_type: SmtcMediaType,
        artwork: Option<&str>,
    ) {
        let Some(inner) = self.state.as_ref() else {
            return;
        };
        let normalized = state.normalized();
        let artwork = smtc_logic::sanitize_artwork_url(artwork);
        let mut cache = inner
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let previous = cache.as_ref();
        if previous.is_some_and(|previous| {
            previous.media_type == media_type
                && smtc_logic::same_artwork(previous.artwork.as_deref(), artwork.as_deref())
                && smtc_logic::same_significant_normalized(&previous.state, &normalized)
        }) {
            return;
        }
        let metadata_changed = previous.is_none_or(|previous| {
            previous.media_type != media_type
                || !smtc_logic::same_artwork(previous.artwork.as_deref(), artwork.as_deref())
                || !smtc_logic::same_metadata_normalized(&previous.state, &normalized)
        });
        let status_changed = previous
            .is_none_or(|previous| previous.state.playback_status != normalized.playback_status);
        let timeline_changed = previous.is_none_or(|previous| {
            !smtc_logic::same_timeline_normalized(&previous.state, &normalized)
        });
        let rate_changed = previous
            .is_none_or(|previous| !smtc_logic::same_rate_normalized(&previous.state, &normalized));

        if metadata_changed
            && let Err(err) = apply_metadata(inner, &normalized, media_type, artwork.as_deref())
        {
            tracing::debug!(%err, "SMTC metadata update failed");
        }
        if status_changed {
            let status = playback_status_for_smtc(normalized.playback_status);
            if let Err(err) = inner.controls.SetPlaybackStatus(status) {
                let err = windows_error("SetPlaybackStatus", err);
                tracing::debug!(%err, "SMTC playback status update failed");
            }
        }
        if timeline_changed {
            let timeline = normalized.timeline();
            if let Err(err) = apply_timeline(inner, &timeline) {
                tracing::debug!(%err, "SMTC timeline update failed");
            }
        }
        if rate_changed && let Err(err) = inner.controls.SetPlaybackRate(normalized.rate) {
            let err = windows_error("SetPlaybackRate", err);
            tracing::debug!(%err, "SMTC playback rate update failed");
        }
        *cache = Some(CachedSmtcUpdate {
            state: normalized,
            media_type,
            artwork,
        });
    }

    /// Clear metadata, disable controls, unregister all event handlers and
    /// release all WinRT/COM references. Idempotent; also called by `Drop`.
    pub fn shutdown(&mut self) {
        if let Some(mut inner) = self.state.take() {
            inner.tokens.remove_all(&inner.controls);
            let _ = inner.updater.ClearAll();
            let _ = inner.updater.Update();
            let _ = inner
                .controls
                .SetPlaybackStatus(MediaPlaybackStatus::Stopped);
            let _ = inner.controls.SetIsPlayEnabled(false);
            let _ = inner.controls.SetIsPauseEnabled(false);
            let _ = inner.controls.SetIsStopEnabled(false);
            let _ = inner.controls.SetIsNextEnabled(false);
            let _ = inner.controls.SetIsPreviousEnabled(false);
            let _ = inner.controls.SetIsEnabled(false);
            drop(inner);
        }
        // Dropping the guard calls CoUninitialize after all WinRT references
        // above have been released.
        self.apartment.take();
    }
}

impl Drop for SmtcService {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn windows_error(context: &str, err: windows::core::Error) -> PlatformError {
    let hresult = err.code().0;
    PlatformError::Other(smtc_logic::format_error_message(
        context,
        hresult,
        &err.message(),
    ))
}

fn create_controls(
    hwnd: HWND,
    sender: Sender<PlatformCommand>,
) -> Result<SmtcInner, PlatformError> {
    // SAFETY: CLSID and IID come from the `windows` crate interface definitions;
    // CoCreateInstance returns a fully owned interface reference.
    let interop: ISystemMediaTransportControlsInterop = unsafe {
        CoCreateInstance(
            &SMTC_INTEROP_CLSID,
            None::<&windows::core::IUnknown>,
            CLSCTX_INPROC_SERVER,
        )
    }
    .map_err(|err| windows_error("interop activation", err))?;
    // SAFETY: hwnd is a live window handle supplied by the caller and the
    // returned interface is owned by `controls`.
    let controls: SystemMediaTransportControls = unsafe {
        interop
            .GetForWindow::<SystemMediaTransportControls>(hwnd)
            .map_err(|err| windows_error("GetForWindow", err))?
    };
    let updater = controls
        .DisplayUpdater()
        .map_err(|err| windows_error("DisplayUpdater", err))?;
    let timeline = SystemMediaTransportControlsTimelineProperties::new()
        .map_err(|err| windows_error("TimelineProperties", err))?;

    let button_commands = sender.clone();
    let handler = TypedEventHandler::<
        SystemMediaTransportControls,
        SystemMediaTransportControlsButtonPressedEventArgs,
    >::new(move |_sender, args| {
        if let Ok(args) = args.ok()
            && let Ok(button) = args.Button()
            && let Some(command) = smtc_logic::command_for_button_id(button.0)
        {
            let _ = button_commands.send(command);
        }
        Ok(())
    });
    let button_token = controls
        .ButtonPressed(&handler)
        .map_err(|err| windows_error("ButtonPressed handler", err))?;
    let mut tokens = SmtcTokens {
        button: Some(button_token),
        position: None,
        rate: None,
        shuffle: None,
        repeat: None,
    };

    let position_commands = sender.clone();
    let position_handler = TypedEventHandler::<
        SystemMediaTransportControls,
        PlaybackPositionChangeRequestedEventArgs,
    >::new(move |_sender, args| {
        if let Ok(args) = args.ok()
            && let Ok(position) = args.RequestedPlaybackPosition()
        {
            let _ =
                position_commands.send(smtc_logic::command_for_position_ticks(position.Duration));
        }
        Ok(())
    });
    tokens.position = subscribe_optional_event(
        "PlaybackPositionChangeRequested",
        controls.PlaybackPositionChangeRequested(&position_handler),
    );

    let rate_commands = sender.clone();
    let rate_handler = TypedEventHandler::<
        SystemMediaTransportControls,
        PlaybackRateChangeRequestedEventArgs,
    >::new(move |_sender, args| {
        if let Ok(args) = args.ok()
            && let Ok(rate) = args.RequestedPlaybackRate()
        {
            let _ = rate_commands.send(smtc_logic::command_for_rate_change(rate));
        }
        Ok(())
    });
    tokens.rate = subscribe_optional_event(
        "PlaybackRateChangeRequested",
        controls.PlaybackRateChangeRequested(&rate_handler),
    );

    let shuffle_commands = sender.clone();
    let shuffle_handler = TypedEventHandler::<
        SystemMediaTransportControls,
        ShuffleEnabledChangeRequestedEventArgs,
    >::new(move |_sender, args| {
        if let Ok(args) = args.ok()
            && let Ok(shuffle) = args.RequestedShuffleEnabled()
        {
            let _ = shuffle_commands.send(smtc_logic::command_for_shuffle_enabled(shuffle));
        }
        Ok(())
    });
    tokens.shuffle = subscribe_optional_event(
        "ShuffleEnabledChangeRequested",
        controls.ShuffleEnabledChangeRequested(&shuffle_handler),
    );

    let repeat_commands = sender.clone();
    let repeat_handler = TypedEventHandler::<
        SystemMediaTransportControls,
        AutoRepeatModeChangeRequestedEventArgs,
    >::new(move |_sender, args| {
        if let Ok(args) = args.ok()
            && let Ok(mode) = args.RequestedAutoRepeatMode()
            && let Some(command) = smtc_logic::command_for_auto_repeat_mode(mode.0)
        {
            let _ = repeat_commands.send(command);
        }
        Ok(())
    });
    tokens.repeat = subscribe_optional_event(
        "AutoRepeatModeChangeRequested",
        controls.AutoRepeatModeChangeRequested(&repeat_handler),
    );

    if let Err(err) = configure_controls(&controls) {
        tokens.remove_all(&controls);
        let _ = controls.SetIsPlayEnabled(false);
        let _ = controls.SetIsPauseEnabled(false);
        let _ = controls.SetIsStopEnabled(false);
        let _ = controls.SetIsNextEnabled(false);
        let _ = controls.SetIsPreviousEnabled(false);
        let _ = controls.SetIsEnabled(false);
        return Err(err);
    }

    Ok(SmtcInner {
        controls,
        updater,
        timeline,
        tokens,
        cache: Mutex::new(None),
    })
}

fn subscribe_optional_event(name: &'static str, result: WindowsResult<i64>) -> Option<i64> {
    match result {
        Ok(token) => Some(token),
        Err(err) => {
            let err = windows_error(name, err);
            tracing::debug!(%err, "SMTC optional event handler unavailable");
            None
        }
    }
}

fn configure_controls(controls: &SystemMediaTransportControls) -> Result<(), PlatformError> {
    controls
        .SetIsPlayEnabled(true)
        .map_err(|err| windows_error("enable Play", err))?;
    controls
        .SetIsPauseEnabled(true)
        .map_err(|err| windows_error("enable Pause", err))?;
    controls
        .SetIsStopEnabled(true)
        .map_err(|err| windows_error("enable Stop", err))?;
    controls
        .SetIsNextEnabled(true)
        .map_err(|err| windows_error("enable Next", err))?;
    controls
        .SetIsPreviousEnabled(true)
        .map_err(|err| windows_error("enable Previous", err))?;
    controls
        .SetPlaybackStatus(MediaPlaybackStatus::Stopped)
        .map_err(|err| windows_error("SetPlaybackStatus", err))?;
    controls
        .SetIsEnabled(true)
        .map_err(|err| windows_error("enable SMTC", err))?;
    Ok(())
}

fn media_playback_type(media_type: SmtcMediaType) -> MediaPlaybackType {
    match media_type {
        SmtcMediaType::Music => MediaPlaybackType::Music,
        SmtcMediaType::Video => MediaPlaybackType::Video,
    }
}

fn apply_metadata(
    inner: &SmtcInner,
    state: &SmtcState,
    media_type: SmtcMediaType,
    artwork: Option<&str>,
) -> Result<(), PlatformError> {
    inner
        .updater
        .SetType(media_playback_type(media_type))
        .map_err(|err| windows_error("set media type", err))?;
    match media_type {
        SmtcMediaType::Music => {
            let music = inner
                .updater
                .MusicProperties()
                .map_err(|err| windows_error("MusicProperties", err))?;
            let title = HSTRING::from(state.title.as_str());
            music
                .SetTitle(&title)
                .map_err(|err| windows_error("set title", err))?;
            let artist = HSTRING::from(state.artist.as_deref().unwrap_or_default());
            music
                .SetArtist(&artist)
                .map_err(|err| windows_error("set artist", err))?;
            let album = HSTRING::from(state.album.as_deref().unwrap_or_default());
            music
                .SetAlbumTitle(&album)
                .map_err(|err| windows_error("set album", err))?;
        }
        SmtcMediaType::Video => {
            let video = inner
                .updater
                .VideoProperties()
                .map_err(|err| windows_error("VideoProperties", err))?;
            let title = HSTRING::from(state.title.as_str());
            video
                .SetTitle(&title)
                .map_err(|err| windows_error("set video title", err))?;
            // Video properties have no artist/album fields; surface the artist
            // (or album when no artist exists) as the subtitle line. Always
            // write the property (empty when absent) so stale subtitle text is
            // cleared across metadata updates.
            let subtitle_text =
                smtc_logic::video_subtitle_text(state.artist.as_deref(), state.album.as_deref());
            let subtitle = HSTRING::from(subtitle_text);
            video
                .SetSubtitle(&subtitle)
                .map_err(|err| windows_error("set video subtitle", err))?;
        }
    }
    // Thumbnail failures are non-fatal: log them and continue updating the
    // rest of the display metadata.
    if let Err(err) = apply_thumbnail(&inner.updater, artwork) {
        tracing::debug!(%err, "SMTC artwork update failed");
    }
    inner
        .updater
        .Update()
        .map_err(|err| windows_error("update display", err))?;
    Ok(())
}

/// Apply or clear the display updater thumbnail for the normalized artwork
/// URI (`None` clears any stale image).
fn apply_thumbnail(
    updater: &SystemMediaTransportControlsDisplayUpdater,
    artwork: Option<&str>,
) -> Result<(), PlatformError> {
    let Some(uri) = artwork else {
        // Passing null clears the thumbnail property so switching from a track
        // with artwork to one without does not leave a stale image behind.
        updater
            .SetThumbnail(None::<&RandomAccessStreamReference>)
            .map_err(|err| windows_error("clear thumbnail", err))?;
        return Ok(());
    };
    let uri = Uri::CreateUri(&HSTRING::from(uri))
        .map_err(|err| windows_error("create artwork URI", err))?;
    let thumbnail = RandomAccessStreamReference::CreateFromUri(&uri)
        .map_err(|err| windows_error("create artwork stream reference", err))?;
    updater
        .SetThumbnail(&thumbnail)
        .map_err(|err| windows_error("set thumbnail", err))?;
    Ok(())
}

fn apply_timeline(inner: &SmtcInner, timeline: &SmtcTimeline) -> Result<(), PlatformError> {
    inner
        .timeline
        .SetStartTime(TimeSpan {
            Duration: timeline.start_ticks,
        })
        .map_err(|err| windows_error("set timeline start", err))?;
    inner
        .timeline
        .SetEndTime(TimeSpan {
            Duration: timeline.end_ticks,
        })
        .map_err(|err| windows_error("set timeline end", err))?;
    inner
        .timeline
        .SetMinSeekTime(TimeSpan {
            Duration: timeline.min_seek_ticks,
        })
        .map_err(|err| windows_error("set timeline min seek", err))?;
    inner
        .timeline
        .SetMaxSeekTime(TimeSpan {
            Duration: timeline.max_seek_ticks,
        })
        .map_err(|err| windows_error("set timeline max seek", err))?;
    inner
        .timeline
        .SetPosition(TimeSpan {
            Duration: timeline.position_ticks,
        })
        .map_err(|err| windows_error("set timeline position", err))?;
    inner
        .controls
        .UpdateTimelineProperties(&inner.timeline)
        .map_err(|err| windows_error("UpdateTimelineProperties", err))?;
    Ok(())
}

fn playback_status_for_smtc(status: SmtcPlaybackStatus) -> MediaPlaybackStatus {
    match status {
        SmtcPlaybackStatus::Playing => MediaPlaybackStatus::Playing,
        SmtcPlaybackStatus::Paused => MediaPlaybackStatus::Paused,
        SmtcPlaybackStatus::Stopped => MediaPlaybackStatus::Stopped,
    }
}
