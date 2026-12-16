use std::ffi::{CStr, c_void};

use libmpv2::Mpv;
use libmpv2::events::{Event, PropertyData};
use libmpv2_sys as sys;
use lumina_core::{
    AudioDeviceInfo, ChapterInfo, EofReason, MediaMetadata, MediaStats, PlaybackEvent,
    PlaybackStatus, TrackInfo, TrackType, clamp_speed, clamp_volume,
};

use super::filters::{apply_audio_eq_filter, apply_audio_norm_filter, apply_color_properties};
use super::{EngineState, EventHub};
use super::{
    OBS_AUDIO_DEVICE, OBS_CACHE_BUFFERING, OBS_CHAPTER, OBS_DURATION, OBS_EOF_REACHED, OBS_MUTE,
    OBS_PAUSE, OBS_PAUSED_FOR_CACHE, OBS_SPEED, OBS_TIME_POS, OBS_VOLUME, set_buffering,
};

pub(super) fn handle_mpv_event(
    mpv: &Mpv,
    state: &mut EngineState,
    event: Event<'_>,
    event_hub: &EventHub<PlaybackEvent>,
) {
    match event {
        Event::LogMessage {
            prefix,
            level,
            text,
            ..
        } => {
            tracing::warn!(target: "libmpv", prefix, level, "{}", text.trim_end());
        }
        Event::PropertyChange {
            name,
            change,
            reply_userdata,
        } => match (reply_userdata, change) {
            (OBS_PAUSE, PropertyData::Flag(paused)) => {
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
                    if !state.has_video
                        && let Some(analysis) = &state.analysis
                    {
                        analysis.set_paused(paused);
                    }
                }
            }
            (OBS_TIME_POS, PropertyData::Double(position)) => {
                if state.media_loaded && position.is_finite() {
                    let position = position.max(0.0);
                    state.last_position = position;
                    event_hub.publish(&PlaybackEvent::PositionChanged {
                        position,
                        duration: state.last_duration,
                    });
                }
            }
            (OBS_DURATION, PropertyData::Double(duration)) => {
                if duration.is_finite() && duration >= 0.0 {
                    state.last_duration = duration;
                }
            }
            (OBS_VOLUME, PropertyData::Double(volume)) => {
                let volume = clamp_volume(volume);
                state.volume = volume;
                event_hub.publish(&PlaybackEvent::VolumeChanged {
                    volume,
                    muted: state.muted,
                });
            }
            (OBS_MUTE, PropertyData::Flag(muted)) => {
                state.muted = muted;
                event_hub.publish(&PlaybackEvent::VolumeChanged {
                    volume: state.volume,
                    muted,
                });
            }
            (OBS_SPEED, PropertyData::Double(speed)) => {
                let speed = clamp_speed(speed);
                state.speed = speed;
                event_hub.publish(&PlaybackEvent::SpeedChanged(speed));
            }
            (OBS_PAUSED_FOR_CACHE, PropertyData::Flag(paused)) => {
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
            (OBS_CACHE_BUFFERING, PropertyData::Int64(value)) => {
                let percent = Some(value.clamp(0, 100) as u8);
                let buffering = state.buffering;
                set_buffering(state, buffering, percent, event_hub);
            }
            (OBS_CHAPTER, PropertyData::Int64(chapter)) => {
                if state.media_loaded {
                    let index = usize::try_from(chapter).ok();
                    event_hub.publish(&PlaybackEvent::CurrentChapterChanged(index));
                }
            }
            (OBS_AUDIO_DEVICE, PropertyData::Str(_)) => {
                refresh_audio_devices(mpv, state, event_hub, false);
            }
            (OBS_EOF_REACHED, PropertyData::Flag(true)) => {
                // With keep-open=yes mpv keeps the last frame on screen and
                // defers MPV_EVENT_END_FILE; report EOF as soon as the
                // eof-reached property flips so auto-advance works promptly.
                if state.media_loaded && !state.eof_emitted {
                    state.eof_emitted = true;
                    state.media_loaded = false;
                    state.has_video = false;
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
                tracing::trace!(property = name, "unhandled property change");
            }
        },
        Event::FileLoaded => {
            state.media_loaded = true;
            state.eof_emitted = false;
            state.last_position = 0.0;
            state.last_stats = None;
            let duration = mpv.get_property::<f64>("duration").unwrap_or(0.0);
            state.last_duration = if duration.is_finite() {
                duration.max(0.0)
            } else {
                0.0
            };
            let paused = mpv.get_property::<bool>("pause").unwrap_or(false);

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
            if has_video {
                // Draw the first frame even if the update callback raced
                // ahead of FileLoaded.
                state.force_redraw = true;
            }
            let has_audio = !tracks.audio.is_empty() || audio_codec.is_some();
            // --- Audio Visuals, Tags & Groups ---
            if !has_video && has_audio {
                let path = state
                    .loaded_source
                    .as_ref()
                    .and_then(|source| super::commands::source_to_mpv_path(source).ok());
                if let (Some(analysis), Some(path)) = (&state.analysis, path) {
                    let position = mpv
                        .get_property::<f64>("time-pos")
                        .ok()
                        .filter(|value| value.is_finite())
                        .unwrap_or(0.0)
                        .max(0.0);
                    analysis.load(&path, position, paused);
                }
            } else if let Some(analysis) = &state.analysis {
                // Video playback never starts the audio visualizer decoder.
                analysis.stop();
            }
            let title = mpv
                .get_property::<String>("media-title")
                .unwrap_or_default();
            let metadata = MediaMetadata {
                title,
                artist: None,
                album: None,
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
        Event::VideoReconfig | Event::AudioReconfig => {
            if state.media_loaded {
                refresh_tracks(mpv, state, event_hub);
                state.last_stats = None;
            }
        }
        Event::EndFile(reason) => {
            let was_loaded = state.media_loaded;
            let eof_already_emitted = state.eof_emitted;
            // --- Audio Visuals, Tags & Groups ---
            if let Some(analysis) = &state.analysis {
                analysis.stop();
            }
            set_buffering(state, false, None, event_hub);
            state.media_loaded = false;
            state.has_video = false;
            state.eof_emitted = false;
            state.force_redraw = false;
            let mapped = if reason == sys::mpv_end_file_reason_MPV_END_FILE_REASON_EOF {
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
                    event_hub.publish(&PlaybackEvent::Error(
                        "playback ended because of an error".to_string(),
                    ));
                }
            }
        }
        Event::Seek | Event::PlaybackRestart | Event::StartFile => {}
        Event::QueueOverflow => {
            tracing::warn!("libmpv event queue overflow");
        }
        _ => {}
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

unsafe fn node_map_get<'a>(list: &'a sys::mpv_node_list, key: &str) -> Option<&'a sys::mpv_node> {
    if list.num <= 0 || list.keys.is_null() || list.values.is_null() {
        return None;
    }
    for index in 0..list.num as usize {
        // SAFETY: keys/values have `num` valid entries for NODE_MAP.
        let key_ptr = unsafe { *list.keys.add(index) };
        if key_ptr.is_null() {
            continue;
        }
        let key_str = unsafe { CStr::from_ptr(key_ptr) }.to_str().ok()?;
        if key_str == key {
            return Some(unsafe { &*list.values.add(index) });
        }
    }
    None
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
        event_hub.publish(&PlaybackEvent::AudioDevicesUpdated { devices, active });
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
    let changed = state
        .last_tracks
        .as_ref()
        .map(|(last_audio, last_subtitle)| *last_audio != audio || *last_subtitle != subtitle)
        .unwrap_or(true);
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

pub(super) fn build_stats(mpv: &Mpv, renderer_name: &str) -> MediaStats {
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
    let stats = build_stats(mpv, renderer_name);
    if state.last_stats.as_ref() != Some(&stats) {
        state.last_stats = Some(stats.clone());
        event_hub.publish(&PlaybackEvent::StatsUpdated(stats));
    }
}
