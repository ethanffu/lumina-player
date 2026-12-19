use std::path::Path;

use libmpv2::Mpv;
use libmpv2_sys as sys;
use lumina_core::{
    DeinterlaceMode, EofReason, HwDecMode, MediaSource, PlaybackCommand, PlaybackEvent,
    VideoCropMode, VideoTransform, clamp_audio_delay, clamp_replaygain_preamp_db, clamp_speed,
    clamp_volume,
};

use super::events::refresh_audio_devices;
use super::filters::{
    apply_audio_channel_mix_filter, apply_audio_eq_filter, apply_audio_norm_filter,
    apply_color_properties, apply_crossfade_gain, apply_effective_volume, apply_flip_filters,
    apply_glsl_shaders, apply_network_options, apply_software_rotate_filter,
    apply_video_crop_filter, build_gapless_option, build_replaygain_options, interpolation_tscale,
    interpolation_video_sync, take_screenshot,
};
use super::{
    EngineState, EventHub, RenderHandle, RendererKind, detect_subtitle_font, set_buffering,
    sync_audio_analysis,
};
use crate::frame::FrameExchange;

pub(super) fn source_to_mpv_path(source: &MediaSource) -> Result<String, String> {
    match source {
        MediaSource::LocalPath(path) => Ok(crate::local_path_mpv_url(path)),
        MediaSource::Uri(uri) => Ok(uri.clone()),
        MediaSource::FileDescriptor { fd, .. } => {
            // HarmonyOS NEXT reports `target_os = "linux"` but its HAP sandbox
            // does not expose `/proc/self/fd`; only Linux desktop supports it.
            if cfg!(all(target_os = "linux", not(target_env = "ohos"))) {
                let proc_path = format!("/proc/self/fd/{fd}");
                if Path::new(&proc_path).exists() {
                    return Ok(proc_path);
                }
            }
            Err(format!(
                "file descriptor {fd} playback is only supported on Linux desktop"
            ))
        }
    }
}

pub(super) fn track_property_value(id: Option<i64>) -> String {
    match id {
        Some(id) => id.to_string(),
        None => "no".to_string(),
    }
}

/// Apply an explicit hwdec mode through its shared-contract libmpv value.
///
/// Every mode maps to a copy-back decoder or `no`, so the same property value
/// is valid for both the platform GPU renderer and the shared software
/// fallback (including Windows `HwDecMode::D3d11va` -> `d3d11va-copy`).
/// Changing the mode on loaded media issues a relative seek to recreate the
/// decoder; reapplying the same mode skips the seek.
pub(super) fn apply_hwdec_mode(
    mpv: &Mpv,
    state: &mut EngineState,
    mode: HwDecMode,
) -> (Result<(), libmpv2::Error>, bool) {
    let changed = state.hwdec_mode != mode;
    state.hwdec_mode = mode;
    let result = mpv.set_property("hwdec", mode.as_mpv_value());
    if changed {
        state.last_stats_at = None;
        if state.media_loaded {
            // Force the video decoder to be re-created with the new mode.
            let _ = mpv.command("seek", &["0", "relative"]);
        }
    }
    (result, changed && state.media_loaded)
}

pub(super) fn report_command_result(
    action: &str,
    result: Result<(), libmpv2::Error>,
    event_hub: &EventHub<PlaybackEvent>,
) {
    if let Err(err) = result {
        tracing::warn!(%err, action, "libmpv command failed");
        event_hub.publish(&PlaybackEvent::Warning(format!("{action}: {err}")));
    }
}

pub(super) fn handle_command(
    mpv: &Mpv,
    renderer: &RenderHandle,
    state: &mut EngineState,
    command: PlaybackCommand,
    event_hub: &EventHub<PlaybackEvent>,
    frames: &FrameExchange,
) {
    match &command {
        PlaybackCommand::UpdateNetworkConfig(_) => {
            tracing::debug!("handling playback command UpdateNetworkConfig");
        }
        _ => tracing::debug!(?command, "handling playback command"),
    }
    match command {
        PlaybackCommand::Load {
            source,
            start_position_secs,
        } => {
            // Fence stale events and drop any stale rendered frame from the
            // previous file before starting the new load.
            renderer.set_media_ready(false);
            renderer.discard_pending();
            frames.clear();
            state.awaiting_start_entry_id = None;
            state.discard_events_until_load = true;
            state.clear_live_subtitle_cue(event_hub);
            event_hub.publish(&PlaybackEvent::LoadStarted {
                source: source.clone(),
            });
            let path = match source_to_mpv_path(&source) {
                Ok(path) => path,
                Err(message) => {
                    // The load never reaches mpv; stop any previous file so it
                    // cannot keep playing invisibly behind fenced events, and
                    // reset the active media/render state.
                    let _ = mpv.command("stop", &[]);
                    // --- Audio Visuals, Tags & Groups ---
                    if let Some(analysis) = &state.analysis {
                        analysis.stop();
                    }
                    state.loaded_source = None;
                    state.last_metadata = None;
                    state.has_audio = false;
                    state.crossfade_gain = 1.0;
                    apply_effective_volume(mpv, state.volume, 1.0, event_hub);
                    state.awaiting_start_entry_id = None;
                    state.discard_events_until_load = true;
                    state.media_loaded = false;
                    state.has_video = false;
                    state.eof_emitted = false;
                    state.at_eof = false;
                    state.eof_has_video = false;
                    state.eof_has_audio = false;
                    state.force_redraw = false;
                    state.last_position = 0.0;
                    state.last_duration = 0.0;
                    state.last_tracks = None;
                    state.loaded_video_size = None;
                    state.last_stats = None;
                    state.last_stats_at = None;
                    state.chapters.clear();
                    set_buffering(state, false, None, event_hub);
                    event_hub.publish(&PlaybackEvent::Error(message));
                    return;
                }
            };
            // --- Audio Visuals, Tags & Groups ---
            if let Some(analysis) = &state.analysis {
                analysis.stop();
            }
            state.loaded_source = Some(source);
            // Reset per-file state before mpv starts emitting events for the
            // next file.
            set_buffering(state, false, None, event_hub);
            state.media_loaded = false;
            state.has_video = false;
            state.has_audio = false;
            state.eof_emitted = false;
            state.at_eof = false;
            state.eof_has_video = false;
            state.eof_has_audio = false;
            state.force_redraw = false;
            if state.crossfade_gain < 0.999 {
                state.crossfade_gain = 1.0;
                apply_effective_volume(mpv, state.volume, 1.0, event_hub);
            }
            state.last_position = 0.0;
            state.last_duration = 0.0;
            state.last_tracks = None;
            state.last_metadata = None;
            state.loaded_video_size = None;
            state.last_stats = None;
            state.last_stats_at = None;
            state.chapters.clear();
            state.video_transform = VideoTransform::default();
            // --- Video Crop, Export & Danmaku ---
            state.video_crop = VideoCropMode::Off;
            state.auto_crop_pending = false;
            state.audio_delay = 0.0;
            // --- Subtitle Study Tools ---
            state.last_external_subtitle = None;

            let _ = mpv.set_property("pause", false);
            let _ = mpv.set_property("sub-delay", 0.0);
            let _ = mpv.set_property("audio-delay", 0.0);
            let _ = mpv.set_property("video-rotate", 0i64);
            let _ = mpv.set_property("video-aspect-override", "-1");
            let _ = mpv.set_property("video-zoom", 0.0f64);
            let _ = mpv.set_property("video-pan-x", 0.0f64);
            let _ = mpv.set_property("video-pan-y", 0.0f64);
            let _ = mpv.set_property("ab-loop-a", "no");
            let _ = mpv.set_property("ab-loop-b", "no");
            let _ = mpv.command("vf", &["remove", "@lumina_rotate"]);
            let _ = mpv.command("vf", &["remove", "@lumina_hflip"]);
            let _ = mpv.command("vf", &["remove", "@lumina_vflip"]);
            // --- Video Crop, Export & Danmaku ---
            let _ = mpv.command("vf", &["remove", "@lumina_crop"]);
            let _ = mpv.set_property("secondary-sid", "no");
            let _ = mpv.set_property("sid", "auto");
            let _ = mpv.set_property("aid", "auto");
            // Session-scoped color adjustments remain active across files.
            apply_color_properties(mpv, state.video_adjustments, None);

            let start_arg = start_position_secs
                .filter(|p| p.is_finite() && *p > 0.0)
                .map(|position| format!("start=+{position:.3}"));
            let result = crate::loadfile_replace(mpv, &path, start_arg.as_deref());
            match result {
                Ok(()) => {
                    // libmpv replaces the playlist entry immediately; remember
                    // its id so events from the old entry can be dropped until
                    // the new entry's START_FILE arrives.
                    if let Ok(entry_id) = mpv.get_property::<i64>("playlist/0/id") {
                        state.awaiting_start_entry_id = Some(entry_id);
                        state.discard_events_until_load = false;
                    } else {
                        tracing::warn!(
                            "could not read playlist/0/id after loadfile; event fencing disabled for this load"
                        );
                        state.awaiting_start_entry_id = None;
                        state.discard_events_until_load = false;
                    }
                }
                Err(err) => {
                    // Ensure a previous mpv file cannot continue invisibly
                    // while events are fenced for the failed load.
                    let _ = mpv.command("stop", &[]);
                    state.awaiting_start_entry_id = None;
                    state.discard_events_until_load = true;
                    event_hub.publish(&PlaybackEvent::Error(format!(
                        "failed to load {path}: {err}"
                    )));
                }
            }
        }
        PlaybackCommand::Play => {
            report_command_result("play", mpv.set_property("pause", false), event_hub);
        }
        PlaybackCommand::Pause => {
            report_command_result("pause", mpv.set_property("pause", true), event_hub);
        }
        PlaybackCommand::TogglePause => {
            report_command_result("toggle pause", mpv.command("cycle", &["pause"]), event_hub);
        }
        PlaybackCommand::Stop => {
            let was_loaded = state.media_loaded;
            report_command_result("stop", mpv.command("stop", &[]), event_hub);
            renderer.set_media_ready(false);
            renderer.discard_pending();
            frames.clear();
            // --- Audio Visuals, Tags & Groups ---
            if let Some(analysis) = &state.analysis {
                analysis.stop();
            }
            state.loaded_source = None;
            state.last_metadata = None;
            state.has_audio = false;
            state.crossfade_gain = 1.0;
            apply_effective_volume(mpv, state.volume, 1.0, event_hub);
            state.awaiting_start_entry_id = None;
            state.discard_events_until_load = true;
            state.media_loaded = false;
            state.has_video = false;
            state.eof_emitted = false;
            state.at_eof = false;
            state.eof_has_video = false;
            state.eof_has_audio = false;
            state.force_redraw = false;
            state.clear_live_subtitle_cue(event_hub);
            set_buffering(state, false, None, event_hub);
            if was_loaded {
                event_hub.publish(&PlaybackEvent::EndOfFile {
                    reason: EofReason::Stopped,
                });
            }
            event_hub.publish(&PlaybackEvent::StopApplied);
        }
        PlaybackCommand::SeekAbsolute(seconds) => {
            // Ignore seeks while no file is resident (mpv rejects them). A file
            // parked at natural EOF under keep-open still accepts seeks.
            if state.has_loaded_file() && seconds.is_finite() {
                let target = seconds.max(0.0);
                state.last_position = target;
                let result = mpv.command("seek", &[&format!("{target:.3}"), "absolute+exact"]);
                if result.is_ok() {
                    state.resume_from_eof(mpv, true);
                }
                report_command_result("seek", result, event_hub);
                // --- Audio Visuals, Tags & Groups ---
                if let Some(analysis) = &state.analysis {
                    analysis.seek_absolute(target);
                }
            }
        }
        PlaybackCommand::SeekRelative(delta) => {
            if state.has_loaded_file() && delta.is_finite() {
                let result = mpv.command("seek", &[&format!("{delta:.3}"), "relative"]);
                if result.is_ok() {
                    state.resume_from_eof(mpv, true);
                }
                report_command_result("seek", result, event_hub);
                // --- Audio Visuals, Tags & Groups ---
                if let Some(analysis) = &state.analysis {
                    analysis.seek_relative(delta);
                }
            }
        }
        PlaybackCommand::SetVolume(volume) => {
            let volume = clamp_volume(volume);
            state.volume = volume;
            apply_effective_volume(mpv, volume, state.crossfade_gain, event_hub);
            event_hub.publish(&PlaybackEvent::VolumeChanged {
                volume: state.volume,
                muted: state.muted,
            });
        }
        PlaybackCommand::SetMute(muted) => {
            state.muted = muted;
            report_command_result("mute", mpv.set_property("mute", muted), event_hub);
        }
        PlaybackCommand::SetSpeed(speed) => {
            let speed = clamp_speed(speed);
            state.speed = speed;
            report_command_result("speed", mpv.set_property("speed", speed), event_hub);
            // --- Audio Visuals, Tags & Groups ---
            if let Some(analysis) = &state.analysis {
                analysis.set_speed(speed);
            }
        }
        PlaybackCommand::SetAudioTrack(id) => {
            let value = track_property_value(id);
            report_command_result("aid", mpv.set_property("aid", value), event_hub);
        }
        PlaybackCommand::SetSubtitleTrack(id) => {
            let previous_selected = state.last_tracks.as_ref().and_then(|(_, subtitle)| {
                subtitle
                    .iter()
                    .find(|track| track.selected)
                    .map(|track| track.id)
            });
            if previous_selected != id {
                state.clear_live_subtitle_cue(event_hub);
            }
            let value = track_property_value(id);
            report_command_result("sid", mpv.set_property("sid", value), event_hub);
        }
        PlaybackCommand::SetSecondarySubtitleTrack(id) => {
            let value = track_property_value(id);
            report_command_result(
                "secondary-sid",
                mpv.set_property("secondary-sid", value),
                event_hub,
            );
        }
        PlaybackCommand::AddExternalSubtitle(path) => {
            // --- Subtitle Study Tools ---
            state.last_external_subtitle = Some(path.clone());
            state.clear_live_subtitle_cue(event_hub);
            let path = path.to_string_lossy().into_owned();
            report_command_result(
                "sub-add",
                mpv.command("sub-add", &[&path, "select"]),
                event_hub,
            );
        }
        PlaybackCommand::SetSubtitleDelay(delay) => {
            if delay.is_finite() {
                report_command_result("sub-delay", mpv.set_property("sub-delay", delay), event_hub);
            }
        }
        PlaybackCommand::UpdateSubtitleStyle(mut style) => {
            style.validate();
            // --- Subtitle Study Tools ---
            let scale = ((style.secondary_font_size / style.font_size).clamp(0.1, 10.0)
                * style.secondary_scale)
                .clamp(0.0, 100.0);
            let font = detect_subtitle_font(&style.font);
            report_command_result("sub-font", mpv.set_property("sub-font", font), event_hub);
            report_command_result(
                "sub-font-size",
                mpv.set_property("sub-font-size", style.font_size as f64),
                event_hub,
            );
            // --- Subtitle Study Tools ---
            // Unknown properties on older libmpv (e.g. libmpv 0.37) warn in the
            // log instead of surfacing a playback error or warning event.
            if let Err(err) = mpv.set_property("secondary-sub-scale", scale as f64) {
                if matches!(
                    err,
                    libmpv2::Error::Raw(code)
                        if code == sys::mpv_error_MPV_ERROR_PROPERTY_NOT_FOUND
                ) {
                    tracing::warn!(
                        %err,
                        property = "secondary-sub-scale",
                        "libmpv does not support secondary subtitle property"
                    );
                } else {
                    report_command_result("secondary-sub-scale", Err(err), event_hub);
                }
            }
            if let Err(err) =
                mpv.set_property("secondary-sub-color", style.secondary_color.as_str())
            {
                tracing::warn!(
                    %err,
                    property = "secondary-sub-color",
                    "libmpv does not support secondary subtitle property"
                );
            }
            if let Err(err) = mpv.set_property("secondary-sub-pos", i64::from(style.secondary_pos))
            {
                tracing::warn!(
                    %err,
                    property = "secondary-sub-pos",
                    "libmpv does not support secondary subtitle property"
                );
            }
            let secondary_bold = if style.secondary_bold { "yes" } else { "no" };
            if let Err(err) = mpv.set_property("secondary-sub-bold", secondary_bold) {
                tracing::warn!(
                    %err,
                    property = "secondary-sub-bold",
                    "libmpv does not support secondary subtitle property"
                );
            }
            report_command_result(
                "sub-codepage",
                mpv.set_property("sub-codepage", style.codepage.as_str()),
                event_hub,
            );
            let auto_value = if style.auto_load { "fuzzy" } else { "no" };
            report_command_result(
                "sub-auto",
                mpv.set_property("sub-auto", auto_value),
                event_hub,
            );
            report_command_result(
                "sub-scale",
                mpv.set_property("sub-scale", style.scale as f64),
                event_hub,
            );
            report_command_result(
                "sub-pos",
                mpv.set_property("sub-pos", i64::from(style.pos)),
                event_hub,
            );
            report_command_result(
                "sub-color",
                mpv.set_property("sub-color", style.color.as_str()),
                event_hub,
            );
            report_command_result(
                "sub-border-size",
                mpv.set_property("sub-border-size", style.border_size as f64),
                event_hub,
            );
            report_command_result(
                "sub-border-color",
                mpv.set_property("sub-border-color", style.border_color.as_str()),
                event_hub,
            );
            let back_color = style.mpv_back_color();
            report_command_result(
                "sub-back-color",
                mpv.set_property("sub-back-color", back_color.as_str()),
                event_hub,
            );
            let bold_value = if style.bold { "yes" } else { "no" };
            report_command_result(
                "sub-bold",
                mpv.set_property("sub-bold", bold_value),
                event_hub,
            );
            let ass_override = if style.override_ass { "force" } else { "yes" };
            report_command_result(
                "sub-ass-override",
                mpv.set_property("sub-ass-override", ass_override),
                event_hub,
            );
            if state.media_loaded && state.has_video {
                state.force_redraw = true;
            }
        }
        PlaybackCommand::SetHwDecMode(mode) => {
            let (result, _reseeked) = apply_hwdec_mode(mpv, state, mode);
            report_command_result("hwdec", result, event_hub);
        }
        PlaybackCommand::ResizeViewport { width, height } => {
            if width == 0 || height == 0 {
                return;
            }
            state.viewport = (width, height);
            match renderer.resize(width, height) {
                Ok(()) => {
                    state.force_redraw = true;
                }
                Err(err) => {
                    tracing::warn!(%err, width, height, "failed to resize video target");
                    event_hub.publish(&PlaybackEvent::Warning(format!("resize failed: {err}")));
                }
            }
        }
        PlaybackCommand::SeekChapter(index) => {
            if state.has_loaded_file()
                && let Some(chapter) = state.chapters.get(index).cloned()
            {
                state.last_position = chapter.start_secs;
                let result = mpv.command(
                    "seek",
                    &[&format!("{:.3}", chapter.start_secs), "absolute+exact"],
                );
                if result.is_ok() {
                    state.resume_from_eof(mpv, true);
                }
                report_command_result("seek chapter", result, event_hub);
                // --- Audio Visuals, Tags & Groups ---
                if let Some(analysis) = &state.analysis {
                    analysis.seek_absolute(chapter.start_secs);
                }
            }
        }
        PlaybackCommand::SetAbLoop { a, b } => {
            let normalize = |value: Option<f64>| {
                value
                    .filter(|value| value.is_finite())
                    .map(|value| value.max(0.0))
            };
            let a = normalize(a);
            let b = normalize(b);
            let value_string = |value: Option<f64>| match value {
                Some(value) => format!("{value:.3}"),
                None => "no".to_string(),
            };
            report_command_result(
                "ab-loop-a",
                mpv.set_property("ab-loop-a", value_string(a)),
                event_hub,
            );
            report_command_result(
                "ab-loop-b",
                mpv.set_property("ab-loop-b", value_string(b)),
                event_hub,
            );
            if let (Some(a_value), Some(b_value)) = (a, b)
                && state.has_loaded_file()
                && state.last_position > b_value
            {
                state.last_position = a_value;
                let result = mpv.command("seek", &[&format!("{a_value:.3}"), "absolute+exact"]);
                if result.is_ok() {
                    state.resume_from_eof(mpv, true);
                }
                report_command_result("ab-loop seek", result, event_hub);
                // --- Audio Visuals, Tags & Groups ---
                if let Some(analysis) = &state.analysis {
                    analysis.seek_absolute(a_value);
                }
            }
        }
        PlaybackCommand::TakeScreenshot { path, mode } => {
            take_screenshot(mpv, renderer, state, &path, mode, event_hub, frames);
        }
        PlaybackCommand::FrameStepForward => {
            if state.has_loaded_file() && state.has_loaded_video() {
                let result = mpv.command("frame-step", &[]);
                if result.is_ok() {
                    state.resume_from_eof(mpv, false);
                }
                report_command_result("frame-step", result, event_hub);
                state.force_redraw = true;
            }
        }
        PlaybackCommand::FrameStepBackward => {
            if state.has_loaded_file() && state.has_loaded_video() {
                let result = mpv.command("frame-back-step", &[]);
                if result.is_ok() {
                    state.resume_from_eof(mpv, false);
                }
                report_command_result("frame-back-step", result, event_hub);
                state.force_redraw = true;
            }
        }
        PlaybackCommand::SetVideoTransform(transform) => {
            let transform = transform.clamped();
            state.video_transform = transform;
            if renderer.kind() == RendererKind::Software {
                report_command_result(
                    "video-rotate",
                    mpv.set_property("video-rotate", 0i64),
                    event_hub,
                );
                apply_software_rotate_filter(mpv, transform.rotation, event_hub);
            } else {
                report_command_result(
                    "video-rotate",
                    mpv.set_property("video-rotate", transform.rotation.degrees() as i64),
                    event_hub,
                );
            }
            report_command_result(
                "video-aspect-override",
                mpv.set_property("video-aspect-override", transform.aspect.mpv_value()),
                event_hub,
            );
            report_command_result(
                "video-zoom",
                mpv.set_property("video-zoom", transform.zoom),
                event_hub,
            );
            report_command_result(
                "video-pan-x",
                mpv.set_property("video-pan-x", transform.pan_x),
                event_hub,
            );
            report_command_result(
                "video-pan-y",
                mpv.set_property("video-pan-y", transform.pan_y),
                event_hub,
            );
            apply_flip_filters(mpv, transform, event_hub);
            // Do not force a synchronous redraw: filter/property changes make
            // mpv issue a refresh seek and emit an update frame once the new
            // video chain is ready. Rendering in between can present a blank
            // frame while mpv is reconfiguring the VO.
        }
        PlaybackCommand::SetVideoAdjustments(adjustments) => {
            let adjustments = adjustments.clamped();
            state.video_adjustments = adjustments;
            apply_color_properties(mpv, adjustments, Some(event_hub));
            if state.media_loaded && state.has_video {
                state.force_redraw = true;
            }
        }
        PlaybackCommand::SetDeinterlace(mode) => {
            state.video_deinterlace = mode;
            let result = match mpv.set_property("deinterlace", mode.as_mpv_value()) {
                Err(libmpv2::Error::Raw(code))
                    if mode == DeinterlaceMode::Auto
                        && (code == sys::mpv_error_MPV_ERROR_PROPERTY_FORMAT
                            || code == sys::mpv_error_MPV_ERROR_INVALID_PARAMETER) =>
                {
                    // libmpv < 0.38 only supports boolean `deinterlace` ("yes"/"no");
                    // fall back to "no" so progressive playback is unaffected.
                    tracing::debug!("libmpv does not support deinterlace=auto; falling back to no");
                    mpv.set_property("deinterlace", "no")
                }
                other => other,
            };
            report_command_result("deinterlace", result, event_hub);
            if state.media_loaded && state.has_video {
                state.force_redraw = true;
            }
        }
        PlaybackCommand::SetToneMapping(mode) => {
            state.tone_mapping = mode;
            report_command_result(
                "tone-mapping",
                mpv.set_property("tone-mapping", mode.as_mpv_value()),
                event_hub,
            );
            if state.media_loaded && state.has_video {
                state.force_redraw = true;
            }
        }
        PlaybackCommand::SetAudioDelay(delay) => {
            let delay = clamp_audio_delay(delay);
            state.audio_delay = delay;
            report_command_result(
                "audio-delay",
                mpv.set_property("audio-delay", delay),
                event_hub,
            );
        }
        PlaybackCommand::SetAudioEqualizer(eq) => {
            let eq = eq.clamped();
            state.audio_eq = eq;
            apply_audio_eq_filter(mpv, &eq, event_hub);
        }
        PlaybackCommand::SetAudioDevice(name) => {
            let value = {
                let trimmed = name.trim();
                if trimmed.is_empty() { "auto" } else { trimmed }
            };
            report_command_result(
                "audio-device",
                mpv.set_property("audio-device", value),
                event_hub,
            );
            refresh_audio_devices(mpv, state, event_hub, true);
        }
        PlaybackCommand::RefreshAudioDevices => {
            refresh_audio_devices(mpv, state, event_hub, true);
        }
        PlaybackCommand::SetAudioNormalization(mode) => {
            state.audio_normalization = mode;
            apply_audio_norm_filter(mpv, mode, event_hub);
        }
        PlaybackCommand::UpdateNetworkConfig(network) => {
            apply_network_options(mpv, &network, state, event_hub);
        }
        PlaybackCommand::SetDeband(enabled) => {
            report_command_result("deband", mpv.set_property("deband", enabled), event_hub);
            if state.media_loaded && state.has_video {
                state.force_redraw = true;
            }
        }
        PlaybackCommand::SetInterpolation(enabled) => {
            let video_sync = interpolation_video_sync(enabled);
            report_command_result(
                "video-sync",
                mpv.set_property("video-sync", video_sync),
                event_hub,
            );
            report_command_result(
                "tscale",
                mpv.set_property("tscale", interpolation_tscale()),
                event_hub,
            );
            report_command_result(
                "interpolation",
                mpv.set_property("interpolation", enabled),
                event_hub,
            );
            if state.media_loaded && state.has_video {
                state.force_redraw = true;
            }
        }
        PlaybackCommand::SetGlslShaders(paths) => {
            apply_glsl_shaders(mpv, &paths, event_hub);
            if state.media_loaded && state.has_video {
                state.force_redraw = true;
            }
        }
        PlaybackCommand::SetSubtitleVisibility(visible) => {
            report_command_result(
                "sub-visibility",
                mpv.set_property("sub-visibility", visible),
                event_hub,
            );
        }
        PlaybackCommand::SeekSubtitle(delta) => {
            let delta = delta.to_string();
            report_command_result(
                "sub-seek",
                mpv.command("sub-seek", &[delta.as_str()]),
                event_hub,
            );
        }
        // --- Subtitle Study Tools ---
        PlaybackCommand::SetSubtitleCodepage(codepage) => {
            let codepage = codepage.trim();
            let value = if codepage.is_empty() {
                "auto"
            } else {
                codepage
            };
            let result = mpv.set_property("sub-codepage", value);
            report_command_result("sub-codepage", result, event_hub);
            if state.media_loaded
                && mpv.command("sub-reload", &[]).is_err()
                && let Some(path) = state.last_external_subtitle.clone()
            {
                let path = path.to_string_lossy().into_owned();
                report_command_result(
                    "sub-codepage reload",
                    mpv.command("sub-add", &[&path, "select"]),
                    event_hub,
                );
            }
        }
        PlaybackCommand::SetPreferredLanguages { audio, subtitle } => {
            report_command_result(
                "alang",
                mpv.set_property("alang", audio.as_str()),
                event_hub,
            );
            report_command_result(
                "slang",
                mpv.set_property("slang", subtitle.as_str()),
                event_hub,
            );
        }
        // --- Audiophile Engine ---
        PlaybackCommand::SetReplayGain { mode, preamp_db } => {
            let preamp_db = clamp_replaygain_preamp_db(preamp_db);
            for (name, value) in build_replaygain_options(mode, preamp_db) {
                report_command_result(name, mpv.set_property(name, value.as_str()), event_hub);
            }
        }
        PlaybackCommand::SetGaplessAudio(mode) => {
            let (name, value) = build_gapless_option(mode);
            report_command_result(name, mpv.set_property(name, value.as_str()), event_hub);
        }
        PlaybackCommand::SetAudioChannelMix(mix) => {
            state.audio_channel_mix = mix;
            apply_audio_channel_mix_filter(mpv, mix, event_hub);
        }
        PlaybackCommand::SetCrossfadeGain(gain) => {
            apply_crossfade_gain(mpv, state, gain, event_hub);
        }
        PlaybackCommand::SetVisualizerEnabled(enabled) => {
            state.visualizer_enabled = enabled;
            sync_audio_analysis(mpv, state);
        }
        // --- Video Crop, Export & Danmaku ---
        PlaybackCommand::SetVideoCrop(mode) => {
            let mode = mode.sanitized();
            state.video_crop = mode;
            state.auto_crop_pending = matches!(mode, VideoCropMode::AutoDetect);
            apply_video_crop_filter(mpv, mode, event_hub);
            if renderer.kind() == RendererKind::Software {
                // Keep crop before software rotation so coordinates stay in
                // decoded source space, matching the hardware video-rotate
                // property applied after the vf chain.
                apply_software_rotate_filter(mpv, state.video_transform.rotation, event_hub);
            }
            // Let mpv's refresh seek drive the next frame instead of forcing a
            // redraw that could render a stale or blank frame mid-reconfigure.
        }
    }
}
