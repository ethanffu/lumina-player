use std::ffi::{CStr, CString, c_void};
use std::os::raw::{c_char, c_int};
use std::path::PathBuf;

use libmpv2::Mpv;
use libmpv2_sys as sys;
use lumina_core::{
    AudioDeviceInfo, ChapterInfo, EofReason, MediaMetadata, MediaStats, PlaybackEvent,
    PlaybackStatus, TrackInfo, TrackType, clamp_speed,
};

use super::filters::{apply_audio_eq_filter, apply_audio_norm_filter, apply_color_properties};
use super::{EngineState, EventHub, sync_audio_analysis};
use super::{
    OBS_AUDIO_DEVICE, OBS_CACHE_BUFFERING, OBS_CHAPTER, OBS_DURATION, OBS_EOF_REACHED,
    OBS_METADATA, OBS_MUTE, OBS_PAUSE, OBS_PAUSED_FOR_CACHE, OBS_SPEED, OBS_SUB_END, OBS_SUB_START,
    OBS_SUB_TEXT, OBS_TIME_POS, OBS_VOLUME, set_buffering,
};

/// Read an `MPV_FORMAT_FLAG` property into a 4-byte `c_int`. libmpv's
/// `MPV_FORMAT_FLAG` always writes an `int`; libmpv2's generic bool getter
/// passes a 1-byte `MaybeUninit<bool>` and overflows the stack.
pub(super) fn get_flag_property(mpv: &Mpv, name: &str) -> Option<bool> {
    let name = CString::new(name).ok()?;
    let mut value: c_int = 0;
    // SAFETY: valid mpv handle, NUL-terminated property name, and
    // MPV_FORMAT_FLAG writes a c_int (4 bytes) through the pointer.
    let status = unsafe {
        sys::mpv_get_property(
            mpv.ctx.as_ptr(),
            name.as_ptr(),
            sys::mpv_format_MPV_FORMAT_FLAG,
            (&mut value as *mut c_int).cast::<c_void>(),
        )
    };
    (status >= 0).then_some(value != 0)
}

pub(super) fn drain_mpv_events(
    mpv: &Mpv,
    state: &mut EngineState,
    event_hub: &EventHub<PlaybackEvent>,
) {
    loop {
        // SAFETY: `mpv.ctx` is valid; the event pointer stays valid until the
        // next `mpv_wait_event` call, which only happens after its event has
        // been fully handled.
        let event_ptr = unsafe { sys::mpv_wait_event(mpv.ctx.as_ptr(), 0.0) };
        if event_ptr.is_null() {
            break;
        }
        // SAFETY: non-null event pointer returned by libmpv.
        let event = unsafe { &*event_ptr };
        if event.event_id == sys::mpv_event_id_MPV_EVENT_NONE {
            break;
        }
        handle_raw_mpv_event(mpv, state, event, event_hub);
    }
    // Coalesce subtitle property changes from this drain and read all cue
    // fields from mpv together so reordered adjacent updates never expose a
    // mixed text/timing snapshot.
    refresh_live_subtitle_cue(mpv, state, event_hub);
}

fn refresh_live_subtitle_cue(
    mpv: &Mpv,
    state: &mut EngineState,
    event_hub: &EventHub<PlaybackEvent>,
) {
    if !state.live_subtitle_dirty {
        return;
    }
    let text = mpv.get_property::<String>("sub-text").ok();
    let start = mpv.get_property::<f64>("sub-start").ok();
    let end = mpv.get_property::<f64>("sub-end").ok();
    state.set_live_subtitle_text(text);
    state.set_live_subtitle_start(start);
    state.set_live_subtitle_end(end);
    state.flush_live_subtitle_cue(event_hub);
}

/// Decide whether a raw libmpv event belongs to the current load generation.
///
/// `handle_command` stores the playlist entry id of each new `loadfile` in
/// `awaiting_start_entry_id`; queued events from older entries (including
/// already-observed FileLoaded/EndFile events) are dropped until that entry's
/// `START_FILE` arrives. After Stop, all events are discarded until the next
/// Load installs a fresh entry id.
pub(super) fn accept_mpv_event(state: &mut EngineState, event: &sys::mpv_event) -> bool {
    if state.discard_events_until_load {
        return false;
    }
    let Some(expected) = state.awaiting_start_entry_id else {
        return true;
    };
    match event.event_id {
        sys::mpv_event_id_MPV_EVENT_START_FILE => {
            if !event.data.is_null() {
                // SAFETY: START_FILE event data is mpv_event_start_file.
                let start = unsafe { &*(event.data as *const sys::mpv_event_start_file) };
                if start.playlist_entry_id == expected {
                    state.awaiting_start_entry_id = None;
                }
            }
            false
        }
        sys::mpv_event_id_MPV_EVENT_END_FILE => {
            if !event.data.is_null() {
                // SAFETY: END_FILE event data is mpv_event_end_file.
                let end = unsafe { &*(event.data as *const sys::mpv_event_end_file) };
                if end.playlist_entry_id == expected {
                    if end.reason == sys::mpv_end_file_reason_MPV_END_FILE_REASON_REDIRECT
                        && end.playlist_insert_id > 0
                    {
                        // Playlist replacement inserted a new entry id; follow it.
                        state.awaiting_start_entry_id = Some(end.playlist_insert_id);
                    } else {
                        // The new entry failed before START_FILE; let the normal
                        // END_FILE error path report it.
                        state.awaiting_start_entry_id = None;
                        return true;
                    }
                }
            }
            false
        }
        _ => false,
    }
}

fn handle_raw_mpv_event(
    mpv: &Mpv,
    state: &mut EngineState,
    event: &sys::mpv_event,
    event_hub: &EventHub<PlaybackEvent>,
) {
    if !accept_mpv_event(state, event) {
        return;
    }
    if event.event_id != sys::mpv_event_id_MPV_EVENT_END_FILE && event.error < 0 {
        tracing::warn!(
            event_id = event.event_id,
            error = event.error,
            "libmpv event error"
        );
        return;
    }
    match event.event_id {
        sys::mpv_event_id_MPV_EVENT_LOG_MESSAGE => {
            if event.data.is_null() {
                return;
            }
            // SAFETY: LOG_MESSAGE event data is mpv_event_log_message.
            let log = unsafe { &*(event.data as *const sys::mpv_event_log_message) };
            let prefix = unsafe { c_str_to_lossy(log.prefix) };
            let level = unsafe { c_str_to_lossy(log.level) };
            let text = unsafe { c_str_to_lossy(log.text) };
            tracing::warn!(target: "libmpv", %prefix, %level, "{}", text.trim_end());
        }
        sys::mpv_event_id_MPV_EVENT_PROPERTY_CHANGE => {
            if event.data.is_null() {
                return;
            }
            // SAFETY: PROPERTY_CHANGE event data is mpv_event_property.
            let property = unsafe { &*(event.data as *const sys::mpv_event_property) };
            handle_property_change(mpv, state, property, event.reply_userdata, event_hub);
        }
        sys::mpv_event_id_MPV_EVENT_START_FILE | sys::mpv_event_id_MPV_EVENT_PLAYBACK_RESTART => {}
        sys::mpv_event_id_MPV_EVENT_FILE_LOADED => handle_file_loaded(mpv, state, event_hub),
        sys::mpv_event_id_MPV_EVENT_END_FILE => {
            if event.data.is_null() {
                return;
            }
            // SAFETY: END_FILE event data is mpv_event_end_file.
            let end_file = unsafe { &*(event.data as *const sys::mpv_event_end_file) };
            handle_end_file(state, end_file.reason, end_file.error, event_hub);
        }
        sys::mpv_event_id_MPV_EVENT_VIDEO_RECONFIG | sys::mpv_event_id_MPV_EVENT_AUDIO_RECONFIG => {
            if state.media_loaded {
                refresh_tracks(mpv, state, event_hub);
                state.last_stats = None;
            }
        }
        sys::mpv_event_id_MPV_EVENT_SEEK => {
            sync_analysis_after_seek(mpv, state);
        }
        sys::mpv_event_id_MPV_EVENT_QUEUE_OVERFLOW => {
            tracing::warn!("libmpv event queue overflow");
        }
        _ => {}
    }
}

unsafe fn c_str_to_lossy(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    // SAFETY: libmpv supplies a NUL-terminated C string for the lifetime of
    // the current event.
    unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned()
}

fn property_flag(data: *mut c_void) -> Option<bool> {
    if data.is_null() {
        return None;
    }
    // SAFETY: MPV_FORMAT_FLAG data points to an event-owned c_int.
    Some(unsafe { *(data as *const c_int) } != 0)
}

fn property_f64(data: *mut c_void) -> Option<f64> {
    if data.is_null() {
        return None;
    }
    // SAFETY: MPV_FORMAT_DOUBLE data points to an event-owned double.
    Some(unsafe { *(data as *const f64) })
}

fn property_string(data: *mut c_void) -> Option<String> {
    if data.is_null() {
        return None;
    }
    // SAFETY: for MPV_FORMAT_STRING event data points to an event-owned
    // `char*` holding a NUL-terminated C string.
    let ptr = unsafe { *(data as *const *const c_char) };
    if ptr.is_null() {
        return None;
    }
    // SAFETY: non-null C string from the current mpv event.
    Some(
        unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned(),
    )
}

fn property_i64(data: *mut c_void) -> Option<i64> {
    if data.is_null() {
        return None;
    }
    // SAFETY: MPV_FORMAT_INT64 data points to an event-owned int64_t.
    Some(unsafe { *(data as *const i64) })
}

pub(super) fn handle_property_change(
    mpv: &Mpv,
    state: &mut EngineState,
    property: &sys::mpv_event_property,
    reply_userdata: u64,
    event_hub: &EventHub<PlaybackEvent>,
) {
    let name = unsafe { c_str_to_lossy(property.name) };
    match reply_userdata {
        OBS_PAUSE if property.format == sys::mpv_format_MPV_FORMAT_FLAG => {
            let Some(paused) = property_flag(property.data) else {
                return;
            };
            tracing::debug!(
                paused,
                media_loaded = state.media_loaded,
                "pause property changed"
            );
            if state.media_loaded {
                event_hub.publish(&PlaybackEvent::StateChanged(if paused {
                    PlaybackStatus::Paused
                } else {
                    PlaybackStatus::Playing
                }));
                // --- Audio Visuals, Tags & Groups ---
                if state.has_audio
                    && !state.has_video
                    && let Some(analysis) = &state.analysis
                {
                    analysis.set_paused(paused);
                }
            }
        }
        OBS_TIME_POS if property.format == sys::mpv_format_MPV_FORMAT_DOUBLE => {
            if let Some(position) = property_f64(property.data)
                && state.media_loaded
                && position.is_finite()
            {
                let position = position.max(0.0);
                state.last_position = position;
                event_hub.publish(&PlaybackEvent::PositionChanged {
                    position,
                    duration: state.last_duration,
                });
            }
        }
        OBS_DURATION if property.format == sys::mpv_format_MPV_FORMAT_DOUBLE => {
            if let Some(duration) = property_f64(property.data)
                && duration.is_finite()
                && duration >= 0.0
            {
                state.last_duration = duration;
            }
        }
        OBS_VOLUME if property.format == sys::mpv_format_MPV_FORMAT_DOUBLE => {
            // The engine owns the mpv volume property (base volume scaled by
            // the crossfade gain) and publishes VolumeChanged from the
            // SetVolume command, so property echoes are ignored.
        }
        OBS_MUTE if property.format == sys::mpv_format_MPV_FORMAT_FLAG => {
            if let Some(muted) = property_flag(property.data) {
                state.muted = muted;
                event_hub.publish(&PlaybackEvent::VolumeChanged {
                    volume: state.volume,
                    muted,
                });
            }
        }
        OBS_SPEED if property.format == sys::mpv_format_MPV_FORMAT_DOUBLE => {
            if let Some(speed) = property_f64(property.data) {
                let speed = clamp_speed(speed);
                state.speed = speed;
                event_hub.publish(&PlaybackEvent::SpeedChanged(speed));
            }
        }
        OBS_PAUSED_FOR_CACHE if property.format == sys::mpv_format_MPV_FORMAT_FLAG => {
            if let Some(paused) = property_flag(property.data) {
                let percent = if paused {
                    mpv.get_property::<i64>("cache-buffering-state")
                        .ok()
                        .map(|value| value.clamp(0, 100) as u8)
                        .or(state.buffering_percent)
                } else {
                    None
                };
                set_buffering(state, paused, percent, event_hub);
            }
        }
        OBS_CACHE_BUFFERING if property.format == sys::mpv_format_MPV_FORMAT_INT64 => {
            if let Some(value) = property_i64(property.data) {
                let percent = Some(value.clamp(0, 100) as u8);
                let buffering = state.buffering;
                set_buffering(state, buffering, percent, event_hub);
            }
        }
        OBS_CHAPTER if property.format == sys::mpv_format_MPV_FORMAT_INT64 => {
            if let Some(chapter) = property_i64(property.data)
                && state.media_loaded
            {
                let index = usize::try_from(chapter).ok();
                event_hub.publish(&PlaybackEvent::CurrentChapterChanged(index));
            }
        }
        OBS_AUDIO_DEVICE if property.format == sys::mpv_format_MPV_FORMAT_STRING => {
            refresh_audio_devices(mpv, state, event_hub, false);
        }
        OBS_SUB_TEXT
            if matches!(
                property.format,
                sys::mpv_format_MPV_FORMAT_STRING | sys::mpv_format_MPV_FORMAT_NONE
            ) =>
        {
            if !state.media_loaded {
                return;
            }
            let text = if property.format == sys::mpv_format_MPV_FORMAT_STRING {
                property_string(property.data)
            } else {
                None
            };
            state.set_live_subtitle_text(text);
        }
        OBS_SUB_START
            if matches!(
                property.format,
                sys::mpv_format_MPV_FORMAT_DOUBLE | sys::mpv_format_MPV_FORMAT_NONE
            ) =>
        {
            if !state.media_loaded {
                return;
            }
            let start = if property.format == sys::mpv_format_MPV_FORMAT_DOUBLE {
                property_f64(property.data)
            } else {
                None
            };
            state.set_live_subtitle_start(start);
        }
        OBS_SUB_END
            if matches!(
                property.format,
                sys::mpv_format_MPV_FORMAT_DOUBLE | sys::mpv_format_MPV_FORMAT_NONE
            ) =>
        {
            if !state.media_loaded {
                return;
            }
            let end = if property.format == sys::mpv_format_MPV_FORMAT_DOUBLE {
                property_f64(property.data)
            } else {
                None
            };
            state.set_live_subtitle_end(end);
        }
        OBS_METADATA
            if property.format == sys::mpv_format_MPV_FORMAT_NODE
                || property.format == sys::mpv_format_MPV_FORMAT_NONE
                || property.data.is_null() =>
        {
            let parsed =
                if property.format == sys::mpv_format_MPV_FORMAT_NODE && !property.data.is_null() {
                    // SAFETY: MPV_FORMAT_NODE property changes carry an event-owned mpv_node.
                    let node = unsafe { &*(property.data as *const sys::mpv_node) };
                    unsafe { parse_metadata_node(node) }
                } else {
                    ParsedMetadata::default()
                };
            if state.media_loaded {
                if state.last_metadata.as_ref() != Some(&parsed) {
                    state.last_metadata = Some(parsed.clone());
                    event_hub.publish(&PlaybackEvent::MetadataUpdated {
                        title: parsed.title,
                        artist: parsed.artist,
                        album: parsed.album,
                    });
                }
            } else {
                state.last_metadata = Some(parsed);
            }
        }
        OBS_EOF_REACHED if property.format == sys::mpv_format_MPV_FORMAT_FLAG => {
            // With keep-open=yes mpv keeps the last frame on screen and
            // defers MPV_EVENT_END_FILE; report EOF as soon as the
            // eof-reached property flips so auto-advance works promptly.
            if let Some(true) = property_flag(property.data)
                && state.media_loaded
                && !state.eof_emitted
            {
                state.eof_emitted = true;
                state.media_loaded = false;
                state.at_eof = true;
                state.eof_has_video = state.has_video;
                state.eof_has_audio = state.has_audio;
                state.clear_live_subtitle_cue(event_hub);
                state.has_video = false;
                state.has_audio = false;
                state.force_redraw = false;
                // --- Audio Visuals, Tags & Groups ---
                if let Some(analysis) = &state.analysis {
                    analysis.stop();
                }
                set_buffering(state, false, None, event_hub);
                event_hub.publish(&PlaybackEvent::EndOfFile {
                    reason: EofReason::Eof,
                });
            }
        }
        _ => {
            tracing::trace!(property = %name, "unhandled property change");
        }
    }
}

fn handle_file_loaded(mpv: &Mpv, state: &mut EngineState, event_hub: &EventHub<PlaybackEvent>) {
    state.clear_live_subtitle_cue(event_hub);
    state.media_loaded = true;
    state.eof_emitted = false;
    state.at_eof = false;
    state.eof_has_video = false;
    state.eof_has_audio = false;
    state.last_position = 0.0;
    state.last_stats = None;
    let duration = mpv.get_property::<f64>("duration").unwrap_or(0.0);
    state.last_duration = if duration.is_finite() {
        duration.max(0.0)
    } else {
        0.0
    };
    let paused = get_flag_property(mpv, "pause").unwrap_or(false);

    let tracks = match query_track_snapshot(mpv) {
        Ok(tracks) => tracks,
        Err(err) => {
            tracing::warn!(%err, "failed to query track-list after FileLoaded");
            TrackSnapshot::default()
        }
    };
    tracing::debug!(
        video = tracks.video.len(),
        audio = tracks.audio.len(),
        subtitle = tracks.subtitle.len(),
        "FileLoaded track snapshot"
    );
    refresh_tracks_from_snapshot(state, &tracks, event_hub);

    let chapters = match query_raw_chapters(mpv) {
        Ok(chapters) => chapters,
        Err(err) => {
            tracing::warn!(%err, "failed to query chapter-list after FileLoaded");
            Vec::new()
        }
    };
    state.chapters = chapters.clone();
    event_hub.publish(&PlaybackEvent::ChaptersUpdated(chapters));
    let initial_chapter = mpv
        .get_property::<i64>("chapter")
        .ok()
        .and_then(|chapter| usize::try_from(chapter).ok());
    event_hub.publish(&PlaybackEvent::CurrentChapterChanged(initial_chapter));
    // Session-scoped adjustments, equalizer and loudness normalization survive file loads.
    apply_color_properties(mpv, state.video_adjustments, None);
    apply_audio_eq_filter(mpv, &state.audio_eq, event_hub);
    apply_audio_norm_filter(mpv, state.audio_normalization, event_hub);

    let video_track = tracks.video.first();
    let video_codec = video_track
        .and_then(|track| track.codec.clone())
        .or_else(|| {
            mpv.get_property::<String>("video-codec")
                .ok()
                .filter(|codec| !codec.is_empty())
        });
    let audio_codec = mpv
        .get_property::<String>("audio-codec-name")
        .ok()
        .filter(|codec| !codec.is_empty())
        .or_else(|| tracks.audio.first().and_then(|track| track.codec.clone()));
    let width = tracks.video_width.or_else(|| {
        mpv.get_property::<i64>("dwidth")
            .ok()
            .filter(|w| *w > 0)
            .map(|w| w as u32)
    });
    let height = tracks.video_height.or_else(|| {
        mpv.get_property::<i64>("dheight")
            .ok()
            .filter(|h| *h > 0)
            .map(|h| h as u32)
    });
    let has_video = !tracks.video.is_empty() || width.is_some();
    state.has_video = has_video;
    state.loaded_video_size = width.zip(height);
    if has_video {
        // Draw the first frame even if the update callback raced
        // ahead of FileLoaded.
        state.force_redraw = true;
    }
    let has_audio = !tracks.audio.is_empty() || audio_codec.is_some();
    state.has_audio = has_audio;
    // --- Audio Visuals, Tags & Groups ---
    // Only local audio with the visualizer enabled starts the auxiliary
    // decoder; network streams reuse the main playback connection instead of
    // opening a second one.
    sync_audio_analysis(mpv, state);
    let parsed_metadata = query_raw_metadata(mpv);
    state.last_metadata = Some(parsed_metadata.clone());
    let media_title = mpv
        .get_property::<String>("media-title")
        .unwrap_or_default();
    let title = parsed_metadata.title.clone().unwrap_or_else(|| {
        if media_title.trim().is_empty() {
            String::new()
        } else {
            media_title
        }
    });
    let metadata = MediaMetadata {
        title,
        artist: parsed_metadata.artist,
        album: parsed_metadata.album,
        duration_secs: state.last_duration,
        has_video,
        has_audio,
        width: if has_video { width } else { None },
        height: if has_video { height } else { None },
        video_codec: if has_video { video_codec } else { None },
        audio_codec,
    };
    event_hub.publish(&PlaybackEvent::MediaLoaded(metadata));
    event_hub.publish(&PlaybackEvent::StateChanged(if paused {
        PlaybackStatus::Paused
    } else {
        PlaybackStatus::Playing
    }));
}

pub(super) fn handle_end_file(
    state: &mut EngineState,
    reason: sys::mpv_end_file_reason,
    error: c_int,
    event_hub: &EventHub<PlaybackEvent>,
) {
    let was_loaded = state.media_loaded;
    let eof_already_emitted = state.eof_emitted;
    // --- Audio Visuals, Tags & Groups ---
    if let Some(analysis) = &state.analysis {
        analysis.stop();
    }
    set_buffering(state, false, None, event_hub);
    state.media_loaded = false;
    state.has_video = false;
    state.has_audio = false;
    state.eof_emitted = false;
    state.at_eof = false;
    state.eof_has_video = false;
    state.eof_has_audio = false;
    state.force_redraw = false;
    state.clear_live_subtitle_cue(event_hub);
    state.last_metadata = None;
    let is_error = error < 0 || reason == sys::mpv_end_file_reason_MPV_END_FILE_REASON_ERROR;
    let mapped = if is_error {
        EofReason::Error
    } else if reason == sys::mpv_end_file_reason_MPV_END_FILE_REASON_EOF {
        EofReason::Eof
    } else if reason == sys::mpv_end_file_reason_MPV_END_FILE_REASON_STOP {
        EofReason::Stopped
    } else if reason == sys::mpv_end_file_reason_MPV_END_FILE_REASON_QUIT {
        EofReason::Quit
    } else if reason == sys::mpv_end_file_reason_MPV_END_FILE_REASON_REDIRECT {
        EofReason::Redirect
    } else {
        EofReason::Error
    };
    match mapped {
        EofReason::Eof => {
            // Ignore the deferred END_FILE mpv emits when replacing a
            // finished file (keep-open), and avoid a duplicate report
            // when `eof-reached` already surfaced this EOF.
            if was_loaded && !eof_already_emitted {
                event_hub.publish(&PlaybackEvent::EndOfFile {
                    reason: EofReason::Eof,
                });
            }
        }
        EofReason::Stopped | EofReason::Quit => {
            if was_loaded {
                event_hub.publish(&PlaybackEvent::EndOfFile { reason: mapped });
            }
        }
        EofReason::Redirect => {}
        EofReason::Error => {
            event_hub.publish(&PlaybackEvent::EndOfFile {
                reason: EofReason::Error,
            });
            let message = if error < 0 {
                format!(
                    "playback ended because of an error: {}",
                    sys::mpv_error_str(error)
                )
            } else {
                "playback ended because of an error".to_string()
            };
            event_hub.publish(&PlaybackEvent::Error(message));
        }
    }
}

fn sync_analysis_after_seek(mpv: &Mpv, state: &EngineState) {
    if !state.media_loaded || state.has_video {
        return;
    }
    let Some(analysis) = &state.analysis else {
        return;
    };
    if let Ok(position) = mpv.get_property::<f64>("time-pos")
        && position.is_finite()
        && position >= 0.0
    {
        analysis.seek_absolute(position);
    }
}

// ---------------------------------------------------------------------------
// Track-list inspection via raw mpv_node (libmpv2's safe API has no Node
// support in property-change events).
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
struct RawTrack {
    id: i64,
    kind: String,
    title: Option<String>,
    lang: Option<String>,
    codec: Option<String>,
    selected: bool,
    external: bool,
    external_filename: Option<PathBuf>,
    default: bool,
    /// Embedded album art attached to audio files (`albumart` in track-list).
    albumart: bool,
    demux_w: Option<u32>,
    demux_h: Option<u32>,
}

#[derive(Debug, Clone, Default)]
struct TrackSnapshot {
    video: Vec<TrackInfo>,
    audio: Vec<TrackInfo>,
    subtitle: Vec<TrackInfo>,
    video_width: Option<u32>,
    video_height: Option<u32>,
}

pub(super) unsafe fn node_map_get<'a>(
    list: &'a sys::mpv_node_list,
    key: &str,
) -> Option<&'a sys::mpv_node> {
    if list.num <= 0 || list.keys.is_null() || list.values.is_null() {
        return None;
    }
    for index in 0..list.num as usize {
        // SAFETY: keys/values have `num` valid entries for NODE_MAP.
        let key_ptr = unsafe { *list.keys.add(index) };
        if key_ptr.is_null() {
            continue;
        }
        let Ok(key_str) = (unsafe { CStr::from_ptr(key_ptr) }).to_str() else {
            continue;
        };
        if key_str == key {
            return Some(unsafe { &*list.values.add(index) });
        }
    }
    None
}

pub(super) unsafe fn node_map_get_case_insensitive<'a>(
    list: &'a sys::mpv_node_list,
    key: &str,
) -> Option<&'a sys::mpv_node> {
    if list.num <= 0 || list.keys.is_null() || list.values.is_null() {
        return None;
    }
    for index in 0..list.num as usize {
        // SAFETY: keys/values have `num` valid entries for NODE_MAP.
        let key_ptr = unsafe { *list.keys.add(index) };
        if key_ptr.is_null() {
            continue;
        }
        let Ok(key_str) = (unsafe { CStr::from_ptr(key_ptr) }).to_str() else {
            continue;
        };
        if key_str.eq_ignore_ascii_case(key) {
            return Some(unsafe { &*list.values.add(index) });
        }
    }
    None
}

/// Metadata fields extracted from libmpv's `metadata` map.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct ParsedMetadata {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
}

fn clean_metadata_value(value: String) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

unsafe fn metadata_value(list: &sys::mpv_node_list, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(node) = unsafe { node_map_get_case_insensitive(list, key) }
            && let Some(value) = unsafe { node_as_string(node) }
            && let Some(value) = clean_metadata_value(value)
        {
            return Some(value);
        }
    }
    None
}

pub(super) unsafe fn parse_metadata_map(list: &sys::mpv_node_list) -> ParsedMetadata {
    ParsedMetadata {
        // Live ICY song titles take precedence over a static container/station
        // title so mid-stream song changes surface even when `title` is fixed.
        title: unsafe { metadata_value(list, &["icy-title", "title", "icy-name"]) },
        artist: unsafe { metadata_value(list, &["artist", "album_artist"]) },
        album: unsafe { metadata_value(list, &["album"]) },
    }
}

pub(super) unsafe fn parse_metadata_node(node: &sys::mpv_node) -> ParsedMetadata {
    if node.format != sys::mpv_format_MPV_FORMAT_NODE_MAP {
        return ParsedMetadata::default();
    }
    // SAFETY: NODE_MAP guarantees `u.list` is a valid map.
    let list_ptr = unsafe { node.u.list };
    if list_ptr.is_null() {
        return ParsedMetadata::default();
    }
    let list = unsafe { &*list_ptr };
    unsafe { parse_metadata_map(list) }
}

/// Query `metadata` as a raw `mpv_node`.
fn query_raw_metadata(mpv: &Mpv) -> ParsedMetadata {
    let mut node = std::mem::MaybeUninit::<sys::mpv_node>::zeroed();
    // SAFETY: valid handle, static property name, node is owned by us until
    // mpv_free_node_contents.
    let err = unsafe {
        sys::mpv_get_property(
            mpv.ctx.as_ptr(),
            c"metadata".as_ptr(),
            sys::mpv_format_MPV_FORMAT_NODE,
            node.as_mut_ptr() as *mut c_void,
        )
    };
    if err < 0 {
        return ParsedMetadata::default();
    }
    let mut node = unsafe { node.assume_init() };
    let parsed = unsafe { parse_metadata_node(&node) };
    unsafe { sys::mpv_free_node_contents(&mut node) };
    parsed
}

unsafe fn node_as_string(node: &sys::mpv_node) -> Option<String> {
    if node.format != sys::mpv_format_MPV_FORMAT_STRING {
        return None;
    }
    // SAFETY: format guarantees `u.string` is a NUL-terminated C string.
    let ptr = unsafe { node.u.string };
    if ptr.is_null() {
        return None;
    }
    unsafe { CStr::from_ptr(ptr) }
        .to_str()
        .ok()
        .map(str::to_string)
}

unsafe fn node_as_i64(node: &sys::mpv_node) -> Option<i64> {
    if node.format == sys::mpv_format_MPV_FORMAT_INT64 {
        Some(unsafe { node.u.int64 })
    } else {
        None
    }
}

unsafe fn node_as_f64(node: &sys::mpv_node) -> Option<f64> {
    match node.format {
        sys::mpv_format_MPV_FORMAT_DOUBLE => Some(unsafe { node.u.double_ }),
        sys::mpv_format_MPV_FORMAT_INT64 => Some(unsafe { node.u.int64 as f64 }),
        _ => None,
    }
}

unsafe fn node_as_bool(node: &sys::mpv_node) -> Option<bool> {
    match node.format {
        sys::mpv_format_MPV_FORMAT_FLAG => Some(unsafe { node.u.flag } != 0),
        sys::mpv_format_MPV_FORMAT_INT64 => Some(unsafe { node.u.int64 } != 0),
        _ => None,
    }
}

unsafe fn parse_track_list(node: &sys::mpv_node) -> Result<Vec<RawTrack>, String> {
    if node.format != sys::mpv_format_MPV_FORMAT_NODE_ARRAY {
        return Err("track-list is not an array".to_string());
    }
    // SAFETY: format guarantees `u.list` points to a valid node list.
    let list_ptr = unsafe { node.u.list };
    if list_ptr.is_null() {
        return Ok(Vec::new());
    }
    let list = unsafe { &*list_ptr };
    if list.num <= 0 || list.values.is_null() {
        return Ok(Vec::new());
    }
    let values = unsafe { std::slice::from_raw_parts(list.values, list.num as usize) };
    let mut tracks = Vec::with_capacity(values.len());
    for item in values {
        if item.format != sys::mpv_format_MPV_FORMAT_NODE_MAP {
            continue;
        }
        // SAFETY: NODE_MAP guarantees `u.list` is a valid map.
        let map_ptr = unsafe { item.u.list };
        if map_ptr.is_null() {
            continue;
        }
        let map = unsafe { &*map_ptr };
        let id = unsafe { node_map_get(map, "id") }
            .and_then(|n| unsafe { node_as_i64(n) })
            .unwrap_or(0);
        let kind = unsafe { node_map_get(map, "type") }
            .and_then(|n| unsafe { node_as_string(n) })
            .unwrap_or_default();
        let title =
            unsafe { node_map_get(map, "title") }.and_then(|n| unsafe { node_as_string(n) });
        let lang = unsafe { node_map_get(map, "lang") }.and_then(|n| unsafe { node_as_string(n) });
        let codec =
            unsafe { node_map_get(map, "codec") }.and_then(|n| unsafe { node_as_string(n) });
        let selected = unsafe { node_map_get(map, "selected") }
            .and_then(|n| unsafe { node_as_bool(n) })
            .unwrap_or(false);
        let external = unsafe { node_map_get(map, "external") }
            .and_then(|n| unsafe { node_as_bool(n) })
            .unwrap_or(false);
        let external_filename = unsafe { node_map_get(map, "external-filename") }
            .and_then(|n| unsafe { node_as_string(n) })
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
            .map(PathBuf::from);
        let default = unsafe { node_map_get(map, "default") }
            .and_then(|n| unsafe { node_as_bool(n) })
            .unwrap_or(false);
        let albumart = unsafe { node_map_get(map, "albumart") }
            .and_then(|n| unsafe { node_as_bool(n) })
            .unwrap_or(false);
        let demux_w = unsafe { node_map_get(map, "demux-w") }
            .and_then(|n| unsafe { node_as_i64(n) })
            .filter(|w| *w > 0)
            .map(|w| w as u32);
        let demux_h = unsafe { node_map_get(map, "demux-h") }
            .and_then(|n| unsafe { node_as_i64(n) })
            .filter(|h| *h > 0)
            .map(|h| h as u32);
        tracks.push(RawTrack {
            id,
            kind,
            title,
            lang,
            codec,
            selected,
            external,
            external_filename,
            default,
            albumart,
            demux_w,
            demux_h,
        });
    }
    Ok(tracks)
}

unsafe fn parse_chapter_list(node: &sys::mpv_node) -> Result<Vec<ChapterInfo>, String> {
    if node.format != sys::mpv_format_MPV_FORMAT_NODE_ARRAY {
        return Err("chapter-list is not an array".to_string());
    }
    // SAFETY: format guarantees `u.list` points to a valid node list.
    let list_ptr = unsafe { node.u.list };
    if list_ptr.is_null() {
        return Ok(Vec::new());
    }
    let list = unsafe { &*list_ptr };
    if list.num <= 0 || list.values.is_null() {
        return Ok(Vec::new());
    }
    let values = unsafe { std::slice::from_raw_parts(list.values, list.num as usize) };
    let mut chapters = Vec::with_capacity(values.len());
    for item in values {
        if item.format != sys::mpv_format_MPV_FORMAT_NODE_MAP {
            continue;
        }
        // SAFETY: NODE_MAP guarantees `u.list` is a valid map.
        let map_ptr = unsafe { item.u.list };
        if map_ptr.is_null() {
            continue;
        }
        let map = unsafe { &*map_ptr };
        let title = unsafe { node_map_get(map, "title") }
            .and_then(|node| unsafe { node_as_string(node) })
            .map(|title| title.trim().to_string())
            .unwrap_or_default();
        let start_secs = unsafe { node_map_get(map, "time") }
            .and_then(|node| unsafe { node_as_f64(node) })
            .filter(|time| time.is_finite())
            .map(|time| time.max(0.0))
            .unwrap_or(0.0);
        chapters.push(ChapterInfo {
            index: chapters.len(),
            title,
            start_secs,
        });
    }
    Ok(chapters)
}

/// Query `chapter-list` as a raw `mpv_node`.
fn query_raw_chapters(mpv: &Mpv) -> Result<Vec<ChapterInfo>, String> {
    let mut node = std::mem::MaybeUninit::<sys::mpv_node>::zeroed();
    // SAFETY: valid handle, static property name, node is owned by us until
    // mpv_free_node_contents.
    let err = unsafe {
        sys::mpv_get_property(
            mpv.ctx.as_ptr(),
            c"chapter-list".as_ptr(),
            sys::mpv_format_MPV_FORMAT_NODE,
            node.as_mut_ptr() as *mut c_void,
        )
    };
    if err < 0 {
        return Err(sys::mpv_error_str(err).to_string());
    }
    let mut node = unsafe { node.assume_init() };
    let parsed = unsafe { parse_chapter_list(&node) };
    unsafe { sys::mpv_free_node_contents(&mut node) };
    parsed
}

unsafe fn parse_audio_device_list(node: &sys::mpv_node) -> Result<Vec<AudioDeviceInfo>, String> {
    if node.format != sys::mpv_format_MPV_FORMAT_NODE_ARRAY {
        return Err("audio-device-list is not an array".to_string());
    }
    // SAFETY: format guarantees `u.list` points to a valid node list.
    let list_ptr = unsafe { node.u.list };
    if list_ptr.is_null() {
        return Ok(Vec::new());
    }
    let list = unsafe { &*list_ptr };
    if list.num <= 0 || list.values.is_null() {
        return Ok(Vec::new());
    }
    let values = unsafe { std::slice::from_raw_parts(list.values, list.num as usize) };
    let mut devices = Vec::with_capacity(values.len());
    for item in values {
        if item.format != sys::mpv_format_MPV_FORMAT_NODE_MAP {
            continue;
        }
        // SAFETY: NODE_MAP guarantees `u.list` is a valid map.
        let map_ptr = unsafe { item.u.list };
        if map_ptr.is_null() {
            continue;
        }
        let map = unsafe { &*map_ptr };
        let Some(name) = unsafe { node_map_get(map, "name") }
            .and_then(|node| unsafe { node_as_string(node) })
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
        else {
            continue;
        };
        let description = unsafe { node_map_get(map, "description") }
            .and_then(|node| unsafe { node_as_string(node) })
            .map(|desc| desc.trim().to_string())
            .unwrap_or_default();
        devices.push(AudioDeviceInfo { name, description });
    }
    Ok(devices)
}

/// Query `audio-device-list` as a raw `mpv_node`.
fn query_raw_audio_devices(mpv: &Mpv) -> Result<Vec<AudioDeviceInfo>, String> {
    let mut node = std::mem::MaybeUninit::<sys::mpv_node>::zeroed();
    // SAFETY: valid handle, static property name, node is owned by us until
    // mpv_free_node_contents.
    let err = unsafe {
        sys::mpv_get_property(
            mpv.ctx.as_ptr(),
            c"audio-device-list".as_ptr(),
            sys::mpv_format_MPV_FORMAT_NODE,
            node.as_mut_ptr() as *mut c_void,
        )
    };
    if err < 0 {
        return Err(sys::mpv_error_str(err).to_string());
    }
    let mut node = unsafe { node.assume_init() };
    let parsed = unsafe { parse_audio_device_list(&node) };
    unsafe { sys::mpv_free_node_contents(&mut node) };
    parsed
}

pub(super) fn refresh_audio_devices(
    mpv: &Mpv,
    state: &mut EngineState,
    event_hub: &EventHub<PlaybackEvent>,
    force: bool,
) {
    let devices = match query_raw_audio_devices(mpv) {
        Ok(devices) => devices,
        Err(err) => {
            tracing::debug!(%err, "failed to query audio-device-list");
            Vec::new()
        }
    };
    let active = mpv
        .get_property::<String>("audio-device")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "auto".to_string());
    let changed = state
        .last_audio_devices
        .as_ref()
        .map(|(last_devices, last_active)| *last_devices != devices || *last_active != active)
        .unwrap_or(true);
    if force || changed {
        state.last_audio_devices = Some((devices.clone(), active.clone()));
        event_hub.publish_retained(&PlaybackEvent::AudioDevicesUpdated { devices, active });
    }
}

/// Query `track-list` as a raw `mpv_node` (the safe libmpv2 API panics on
/// NODE property changes, and exposes no typed TrackList getter).
fn query_raw_tracks(mpv: &Mpv) -> Result<Vec<RawTrack>, String> {
    let mut node = std::mem::MaybeUninit::<sys::mpv_node>::zeroed();
    // SAFETY: valid handle, static property name, node is owned by us until
    // mpv_free_node_contents.
    let err = unsafe {
        sys::mpv_get_property(
            mpv.ctx.as_ptr(),
            c"track-list".as_ptr(),
            sys::mpv_format_MPV_FORMAT_NODE,
            node.as_mut_ptr() as *mut c_void,
        )
    };
    if err < 0 {
        return Err(sys::mpv_error_str(err).to_string());
    }
    let mut node = unsafe { node.assume_init() };
    let parsed = unsafe { parse_track_list(&node) };
    unsafe { sys::mpv_free_node_contents(&mut node) };
    parsed
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CurrentSelection {
    Id(i64),
    None,
    Unknown,
}

fn query_current_selection(mpv: &Mpv, property: &str) -> CurrentSelection {
    match mpv.get_property::<i64>(property) {
        Ok(id) => CurrentSelection::Id(id),
        Err(libmpv2::Error::Raw(code)) if code == sys::mpv_error_MPV_ERROR_PROPERTY_UNAVAILABLE => {
            CurrentSelection::None
        }
        Err(_) => CurrentSelection::Unknown,
    }
}

fn apply_selection(raw_selected: bool, selection: CurrentSelection, id: i64) -> bool {
    match selection {
        CurrentSelection::Id(current) => current == id,
        CurrentSelection::None => false,
        CurrentSelection::Unknown => raw_selected,
    }
}

fn query_track_snapshot(mpv: &Mpv) -> Result<TrackSnapshot, String> {
    let raw_tracks = query_raw_tracks(mpv)?;
    // The primary selection is derived from `current-tracks/*/id` so a
    // secondary subtitle never appears as the primary selected subtitle.
    let current_audio = query_current_selection(mpv, "current-tracks/audio/id");
    let current_sub = query_current_selection(mpv, "current-tracks/sub/id");
    let current_video = query_current_selection(mpv, "current-tracks/video/id");

    let mut snapshot = TrackSnapshot::default();
    for raw in raw_tracks {
        // Attached cover art is exposed by mpv as a video track flagged
        // `albumart`. Those files are audio-only for Lumina Player: the
        // dedicated album-art view (lofty) handles them and the video
        // pipeline must stay completely idle.
        if raw.kind == "video" && raw.albumart {
            continue;
        }
        let info = TrackInfo {
            id: raw.id,
            track_type: match raw.kind.as_str() {
                "video" => TrackType::Video,
                "audio" => TrackType::Audio,
                "sub" => TrackType::Subtitle,
                _ => continue,
            },
            title: raw.title.clone(),
            lang: raw.lang.clone(),
            codec: raw.codec.clone(),
            selected: raw.selected,
            external: raw.external,
            external_filename: raw.external_filename,
            default: raw.default,
        };
        match info.track_type {
            TrackType::Video => {
                let mut info = info;
                info.selected = apply_selection(raw.selected, current_video, raw.id);
                if snapshot.video_width.is_none() {
                    snapshot.video_width = raw.demux_w;
                    snapshot.video_height = raw.demux_h;
                }
                snapshot.video.push(info);
            }
            TrackType::Audio => {
                let mut info = info;
                info.selected = apply_selection(raw.selected, current_audio, raw.id);
                snapshot.audio.push(info);
            }
            TrackType::Subtitle => {
                let mut info = info;
                info.selected = apply_selection(raw.selected, current_sub, raw.id);
                snapshot.subtitle.push(info);
            }
        }
    }
    Ok(snapshot)
}

fn refresh_tracks_from_snapshot(
    state: &mut EngineState,
    snapshot: &TrackSnapshot,
    event_hub: &EventHub<PlaybackEvent>,
) {
    let audio = snapshot.audio.clone();
    let subtitle = snapshot.subtitle.clone();
    let previous_subtitle = state.last_tracks.as_ref().and_then(|(_, subtitle)| {
        subtitle
            .iter()
            .find(|track| track.selected)
            .map(|track| track.id)
    });
    let current_subtitle = subtitle
        .iter()
        .find(|track| track.selected)
        .map(|track| track.id);
    let subtitle_selection_changed = previous_subtitle != current_subtitle;
    let changed = state
        .last_tracks
        .as_ref()
        .map(|(last_audio, last_subtitle)| *last_audio != audio || *last_subtitle != subtitle)
        .unwrap_or(true);
    if subtitle_selection_changed {
        state.clear_live_subtitle_cue(event_hub);
    }
    if changed {
        state.last_tracks = Some((audio.clone(), subtitle.clone()));
        event_hub.publish(&PlaybackEvent::TracksUpdated { audio, subtitle });
    }
}

pub(super) fn refresh_tracks(
    mpv: &Mpv,
    state: &mut EngineState,
    event_hub: &EventHub<PlaybackEvent>,
) {
    match query_track_snapshot(mpv) {
        Ok(snapshot) => refresh_tracks_from_snapshot(state, &snapshot, event_hub),
        Err(err) => tracing::debug!(%err, "failed to query track-list"),
    }
}

// ---------------------------------------------------------------------------
// Diagnostics
// ---------------------------------------------------------------------------

// During decoder startup the display dimensions can lag behind FILE_LOADED.
// Keep the pair together so a partial update cannot distort the aspect ratio.
pub(super) fn stats_video_size(display: (u32, u32), loaded: Option<(u32, u32)>) -> (u32, u32) {
    match display {
        (0, _) | (_, 0) => loaded.unwrap_or_default(),
        size => size,
    }
}

fn build_stats(mpv: &Mpv, renderer_name: &str, loaded: Option<(u32, u32)>) -> MediaStats {
    let video_codec = mpv
        .get_property::<String>("video-codec")
        .unwrap_or_default();
    let video_width = mpv
        .get_property::<i64>("dwidth")
        .ok()
        .filter(|w| *w > 0)
        .map(|w| w as u32)
        .unwrap_or(0);
    let video_height = mpv
        .get_property::<i64>("dheight")
        .ok()
        .filter(|h| *h > 0)
        .map(|h| h as u32)
        .unwrap_or(0);
    let (video_width, video_height) = stats_video_size((video_width, video_height), loaded);
    let pixel_format = mpv
        .get_property::<String>("video-params/pixelformat")
        .unwrap_or_default();
    let hwdec_current = mpv
        .get_property::<String>("hwdec-current")
        .unwrap_or_default();
    let container_fps = mpv
        .get_property::<f64>("container-fps")
        .ok()
        .filter(|fps| fps.is_finite() && *fps > 0.0);
    let fps = mpv
        .get_property::<f64>("estimated-vf-fps")
        .ok()
        .filter(|fps| fps.is_finite() && *fps > 0.0)
        .or(container_fps)
        .unwrap_or(0.0);
    let dropped_frames = mpv
        .get_property::<i64>("frame-drop-count")
        .ok()
        .filter(|count| *count > 0)
        .map(|count| count as u64)
        .unwrap_or(0);
    let audio_codec = mpv
        .get_property::<String>("audio-codec-name")
        .unwrap_or_default();
    let audio_sample_rate = mpv
        .get_property::<i64>("audio-params/samplerate")
        .ok()
        .filter(|rate| *rate > 0)
        .map(|rate| rate as u32)
        .unwrap_or(0);
    let audio_channels = mpv
        .get_property::<i64>("audio-params/channel-count")
        .ok()
        .filter(|channels| *channels > 0)
        .map(|channels| channels as u32)
        .unwrap_or(0);
    let audio_bitrate = mpv
        .get_property::<i64>("audio-bitrate")
        .ok()
        .and_then(|rate| u64::try_from(rate).ok());
    let video_bitrate = mpv
        .get_property::<i64>("video-bitrate")
        .ok()
        .and_then(|rate| u64::try_from(rate).ok());
    let color_primaries = mpv
        .get_property::<String>("video-params/primaries")
        .unwrap_or_default();
    let color_transfer = mpv
        .get_property::<String>("video-params/gamma")
        .unwrap_or_default();
    let active_device = mpv
        .get_property::<String>("audio-device")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let current_ao = mpv
        .get_property::<String>("current-ao")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let audio_device = match (active_device, current_ao) {
        (Some(dev), Some(ao)) if dev == "auto" => format!("auto ({ao})"),
        (Some(dev), _) => dev,
        (None, Some(ao)) => ao,
        (None, None) => String::new(),
    };
    let cache_duration_secs = mpv
        .get_property::<f64>("demuxer-cache-duration")
        .ok()
        .filter(|secs| secs.is_finite() && *secs >= 0.0);
    let file_format = mpv
        .get_property::<String>("file-format")
        .unwrap_or_default();
    let file_size = mpv
        .get_property::<i64>("file-size")
        .ok()
        .and_then(|size| u64::try_from(size).ok());
    MediaStats {
        video_codec,
        video_width,
        video_height,
        pixel_format,
        hwdec_current,
        fps,
        container_fps,
        dropped_frames,
        audio_codec,
        audio_sample_rate,
        audio_channels,
        audio_bitrate,
        video_bitrate,
        renderer: renderer_name.to_string(),
        color_primaries,
        color_transfer,
        audio_device,
        cache_duration_secs,
        file_format,
        file_size,
    }
}

pub(super) fn publish_stats(
    mpv: &Mpv,
    state: &mut EngineState,
    event_hub: &EventHub<PlaybackEvent>,
    renderer_name: &str,
) {
    let stats = build_stats(mpv, renderer_name, state.loaded_video_size);
    if state.last_stats.as_ref() != Some(&stats) {
        state.last_stats = Some(stats.clone());
        event_hub.publish(&PlaybackEvent::StatsUpdated(stats));
    }
}
