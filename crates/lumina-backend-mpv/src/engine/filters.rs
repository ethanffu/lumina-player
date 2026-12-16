use std::ffi::{CString, c_char, c_int, c_void};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use libmpv2::Mpv;
use libmpv2_sys as sys;
use lumina_core::{
    AudioChannelMix, AudioEqualizer, AudioNormalization, EQ_BAND_FREQS, GaplessAudioMode,
    NetworkConfig, PlaybackEvent, ReplayGainMode, ScreenshotMode, VideoAdjustments, VideoCropMode,
    VideoRotation, VideoTransform, build_mpv_http_headers, build_ytdl_headers_config,
    build_ytdl_raw_options_with_headers_config, clamp_replaygain_preamp_db, detect_ytdl_binary,
};

use super::commands::report_command_result;
use super::{EngineState, EventHub, Renderer};
use crate::frame::{FrameExchange, VideoFrame};

/// Encode a value for mpv's comma-separated `script-opts` key/value list with
/// mpv's `%<byte-length>%<value>` length-prefix syntax. This preserves commas
/// and backslashes verbatim; mpv does not unescape backslash sequences in
/// `script-opts` values.
fn encode_script_opt_value(value: &str) -> String {
    let sanitized: String = value
        .chars()
        .map(|ch| match ch {
            '\r' | '\n' => ' ',
            other => other,
        })
        .collect();
    format!("%{}%{}", sanitized.len(), sanitized)
}

static YTDL_HEADERS_CONFIG_COUNTER: AtomicU64 = AtomicU64::new(0);
const YTDL_HEADERS_CONFIG_CREATE_ATTEMPTS: usize = 64;

/// Temporary yt-dlp config file carrying multiple `--add-headers` entries.
/// Removed when dropped so proxy/header credentials do not linger on disk.
#[derive(Debug)]
pub(super) struct YtdlHeadersConfig {
    path: PathBuf,
}

impl YtdlHeadersConfig {
    pub(super) fn create_with_writer(
        path: &Path,
        write_contents: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
    ) -> std::io::Result<Self> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(path)?;
        // Take ownership of the freshly created file before writing so a
        // failed partial write still removes it on drop.
        let guard = Self {
            path: path.to_path_buf(),
        };
        if let Err(err) = write_contents(&mut file) {
            drop(file);
            return Err(err);
        }
        Ok(guard)
    }

    pub(super) fn prepare(network: &NetworkConfig) -> Result<Option<Self>, String> {
        let content = build_ytdl_headers_config(network);
        let line_count = content.lines().filter(|line| !line.is_empty()).count();
        if line_count <= 1 {
            return Ok(None);
        }
        for _ in 0..YTDL_HEADERS_CONFIG_CREATE_ATTEMPTS {
            let unique = YTDL_HEADERS_CONFIG_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "lumina-ytdl-headers-{}-{unique}.conf",
                std::process::id()
            ));
            match Self::create_with_writer(&path, |file| file.write_all(content.as_bytes())) {
                Ok(config) => return Ok(Some(config)),
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(format!("failed to write yt-dlp headers config: {err}")),
            }
        }
        Err("failed to allocate yt-dlp headers config file".to_string())
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for YtdlHeadersConfig {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Build the libmpv string options derived from [`NetworkConfig`].
/// `http-header-fields` is applied separately as an `MPV_FORMAT_NODE_ARRAY`
/// by [`apply_http_header_fields`]. Values are never logged by callers because
/// they may contain proxy credentials or headers.
#[allow(dead_code)]
pub(super) fn network_options(network: &NetworkConfig) -> Vec<(&'static str, String)> {
    network_options_with_headers_config(network, None)
}

pub(super) fn network_options_with_headers_config(
    network: &NetworkConfig,
    headers_config: Option<&Path>,
) -> Vec<(&'static str, String)> {
    let binary = detect_ytdl_binary(network.ytdl_path.as_deref());
    let ytdl_enabled = network.ytdl_enabled && binary.is_some();
    let script_opts = if ytdl_enabled {
        match &binary {
            Some(path) => format!(
                "ytdl_hook-ytdl_path={}",
                encode_script_opt_value(&path.to_string_lossy())
            ),
            None => String::new(),
        }
    } else {
        String::new()
    };
    vec![
        ("ytdl", if ytdl_enabled { "yes" } else { "no" }.to_string()),
        (
            "ytdl-format",
            network.ytdl_quality.ytdl_format().to_string(),
        ),
        ("script-opts", script_opts),
        (
            "ytdl-raw-options",
            build_ytdl_raw_options_with_headers_config(network, headers_config),
        ),
        ("http-proxy", network.proxy.clone().unwrap_or_default()),
        ("user-agent", network.user_agent.clone().unwrap_or_default()),
        ("referrer", network.referrer.clone().unwrap_or_default()),
        ("cache", "auto".to_string()),
        ("demuxer-max-bytes", format!("{}MiB", network.cache_max_mib)),
        ("demuxer-readahead-secs", network.readahead_secs.to_string()),
    ]
}

pub(super) fn set_http_header_fields(mpv: &Mpv, headers: &[String]) -> Result<(), String> {
    let c_headers = headers
        .iter()
        .map(|header| {
            CString::new(header.as_str()).map_err(|_| "HTTP header contains a NUL byte".to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut values: Vec<sys::mpv_node> = c_headers
        .iter()
        .map(|header| sys::mpv_node {
            u: sys::mpv_node__bindgen_ty_1 {
                string: header.as_ptr() as *mut c_char,
            },
            format: sys::mpv_format_MPV_FORMAT_STRING,
        })
        .collect();
    let mut list = sys::mpv_node_list {
        num: values.len() as c_int,
        values: if values.is_empty() {
            ptr::null_mut()
        } else {
            values.as_mut_ptr()
        },
        keys: ptr::null_mut(),
    };
    let mut node = sys::mpv_node {
        u: sys::mpv_node__bindgen_ty_1 {
            list: &mut list as *mut sys::mpv_node_list,
        },
        format: sys::mpv_format_MPV_FORMAT_NODE_ARRAY,
    };
    // SAFETY: `mpv.ctx` is valid, the property name is NUL-terminated, and the
    // node array plus all string pointers stay alive for the duration of the
    // call. mpv copies the data it needs.
    let status = unsafe {
        sys::mpv_set_property(
            mpv.ctx.as_ptr(),
            c"http-header-fields".as_ptr(),
            sys::mpv_format_MPV_FORMAT_NODE,
            (&mut node as *mut sys::mpv_node).cast::<c_void>(),
        )
    };
    if status < 0 {
        Err(format!("mpv_set_property failed ({status})"))
    } else {
        Ok(())
    }
}

pub(super) fn apply_http_header_fields(
    mpv: &Mpv,
    network: &NetworkConfig,
    event_hub: &EventHub<PlaybackEvent>,
) {
    let headers = build_mpv_http_headers(network);
    if let Err(err) = set_http_header_fields(mpv, &headers) {
        tracing::warn!(
            option = "http-header-fields",
            %err,
            "failed to apply libmpv network option"
        );
        event_hub.publish(&PlaybackEvent::Warning(
            "failed to apply network option http-header-fields".to_string(),
        ));
    }
}

pub(super) fn apply_network_options(
    mpv: &Mpv,
    network: &NetworkConfig,
    state: &mut EngineState,
    event_hub: &EventHub<PlaybackEvent>,
) {
    let headers_config = match YtdlHeadersConfig::prepare(network) {
        Ok(config) => config,
        Err(err) => {
            tracing::warn!(%err, "failed to prepare yt-dlp headers config");
            event_hub.publish(&PlaybackEvent::Warning(
                "failed to apply custom HTTP headers to yt-dlp".to_string(),
            ));
            None
        }
    };
    let headers_path = headers_config.as_ref().map(YtdlHeadersConfig::path);
    for (name, value) in network_options_with_headers_config(network, headers_path) {
        if mpv.set_property(name, value.as_str()).is_err() {
            tracing::warn!(option = name, "failed to apply libmpv network option");
            event_hub.publish(&PlaybackEvent::Warning(format!(
                "failed to apply network option {name}"
            )));
        }
    }
    state.ytdl_headers_config = headers_config;
    apply_http_header_fields(mpv, network, event_hub);
}

/// Build the labeled libmpv audio filter for the ten-band ISO equalizer. Bands
/// within 0.0001 dB of zero are omitted; disabled or flat equalizers return
/// `None` so the `@lumina_eq` filter can be removed.
pub fn build_audio_eq_filter(eq: &AudioEqualizer) -> Option<String> {
    if !eq.enabled {
        return None;
    }
    let mut parts = Vec::new();
    for (freq, gain) in EQ_BAND_FREQS.iter().copied().zip(eq.bands.iter().copied()) {
        if gain.abs() < 1e-4 {
            continue;
        }
        parts.push(format!("equalizer=f={freq}:t=q:w=1.4:g={gain}"));
    }
    if parts.is_empty() {
        None
    } else {
        Some(format!("@lumina_eq:lavfi=[{}]", parts.join(",")))
    }
}

fn set_labeled_filter(
    mpv: &Mpv,
    chain: &str,
    label: &str,
    filter: Option<String>,
    event_hub: &EventHub<PlaybackEvent>,
) {
    let remove_target = format!("@{label}");
    let _ = mpv.command(chain, &["remove", remove_target.as_str()]);
    if let Some(filter) = filter {
        report_command_result(
            chain,
            mpv.command(chain, &["add", filter.as_str()]),
            event_hub,
        );
    }
}

pub(super) fn apply_audio_eq_filter(
    mpv: &Mpv,
    eq: &AudioEqualizer,
    event_hub: &EventHub<PlaybackEvent>,
) {
    set_labeled_filter(mpv, "af", "lumina_eq", build_audio_eq_filter(eq), event_hub);
}

/// Build the labeled libmpv audio filter for loudness normalization. Uses an
/// independent `@lumina_norm` label so it composes cleanly alongside `@lumina_eq`.
pub fn build_audio_norm_filter(mode: AudioNormalization) -> Option<String> {
    match mode {
        AudioNormalization::Off => None,
        AudioNormalization::Dynamic => {
            Some("@lumina_norm:lavfi=[dynaudnorm=f=150:g=15]".to_string())
        }
        AudioNormalization::EbuR128 => {
            Some("@lumina_norm:lavfi=[loudnorm=I=-16:TP=-1.5:LRA=11]".to_string())
        }
    }
}

pub(super) fn apply_audio_norm_filter(
    mpv: &Mpv,
    mode: AudioNormalization,
    event_hub: &EventHub<PlaybackEvent>,
) {
    set_labeled_filter(
        mpv,
        "af",
        "lumina_norm",
        build_audio_norm_filter(mode),
        event_hub,
    );
}

// --- Audiophile Engine ---

/// Build the labeled libmpv channel-mix filter (`@lumina_mix`). Composes
/// independently alongside `@lumina_eq` and `@lumina_norm`.
pub fn build_audio_channel_mix_filter(mix: AudioChannelMix) -> Option<String> {
    match mix {
        AudioChannelMix::Auto => None,
        AudioChannelMix::StereoDownmix => {
            Some("@lumina_mix:lavfi=[aformat=channel_layouts=stereo]".to_string())
        }
        AudioChannelMix::Mono => {
            Some("@lumina_mix:lavfi=[aformat=channel_layouts=mono]".to_string())
        }
        AudioChannelMix::NightMode => Some(
            "@lumina_mix:lavfi=[acompressor=threshold=0.05:ratio=4:attack=20:release=250]"
                .to_string(),
        ),
    }
}

/// Alias for [`build_audio_channel_mix_filter`] for callers using the shorter name.
pub fn build_audio_mix_filter(mix: AudioChannelMix) -> Option<String> {
    build_audio_channel_mix_filter(mix)
}

pub(super) fn apply_audio_channel_mix_filter(
    mpv: &Mpv,
    mix: AudioChannelMix,
    event_hub: &EventHub<PlaybackEvent>,
) {
    set_labeled_filter(
        mpv,
        "af",
        "lumina_mix",
        build_audio_channel_mix_filter(mix),
        event_hub,
    );
}

/// Build the labeled crossfade gain filter (`@lumina_crossfade`). A gain of
/// `1.0` removes the filter so normal playback is bit-identical.
pub fn build_crossfade_filter(gain: f32) -> Option<String> {
    let gain = if gain.is_finite() {
        gain.clamp(0.0, 1.0)
    } else {
        1.0
    };
    if gain >= 0.999 {
        None
    } else {
        Some(format!("@lumina_crossfade:lavfi=[volume={gain:.3}]"))
    }
}

/// Normalize a crossfade gain multiplier into `0.0..=1.0`.
pub fn normalize_crossfade_gain(gain: f32) -> f32 {
    if gain.is_finite() {
        gain.clamp(0.0, 1.0)
    } else {
        1.0
    }
}

/// Scale the user volume by the active crossfade gain. The gain is applied to
/// the output volume property instead of rebuilding the audio filter graph on
/// every ramp step, so equalizer/normalization filters keep running smoothly.
pub fn effective_crossfade_volume(volume: f64, gain: f32) -> f64 {
    lumina_core::clamp_volume(volume * f64::from(normalize_crossfade_gain(gain)))
}

pub(super) fn apply_effective_volume(
    mpv: &Mpv,
    volume: f64,
    gain: f32,
    event_hub: &EventHub<PlaybackEvent>,
) {
    let effective = effective_crossfade_volume(volume, gain);
    report_command_result(
        "crossfade volume",
        mpv.set_property("volume", effective),
        event_hub,
    );
}

pub(super) fn apply_crossfade_gain(
    mpv: &Mpv,
    state: &mut EngineState,
    gain: f32,
    event_hub: &EventHub<PlaybackEvent>,
) {
    state.crossfade_gain = normalize_crossfade_gain(gain);
    apply_effective_volume(mpv, state.volume, state.crossfade_gain, event_hub);
}

/// Libmpv properties for ReplayGain mode and preamp.
pub fn build_replaygain_options(
    mode: ReplayGainMode,
    preamp_db: f32,
) -> Vec<(&'static str, String)> {
    vec![
        ("replaygain", mode.as_mpv_value().to_string()),
        (
            "replaygain-preamp",
            format!("{:.1}", clamp_replaygain_preamp_db(preamp_db)),
        ),
    ]
}

/// Libmpv property for gapless audio handling.
pub fn build_gapless_option(mode: GaplessAudioMode) -> (&'static str, String) {
    ("gapless-audio", mode.as_mpv_value().to_string())
}

/// libmpv `video-sync` value matching the interpolation toggle.
pub(super) fn interpolation_video_sync(enabled: bool) -> &'static str {
    if enabled { "display-resample" } else { "audio" }
}

/// libmpv `tscale` value used when motion interpolation is enabled.
pub(super) fn interpolation_tscale() -> &'static str {
    "oversample"
}

/// Build `alang` / `slang` startup options for non-empty preferred language
/// lists (normalized and deduplicated).
pub(super) fn startup_language_options(audio: &str, subtitle: &str) -> Vec<(&'static str, String)> {
    let mut options = Vec::new();
    let audio = lumina_core::normalize_language_codes(audio);
    if !audio.is_empty() {
        options.push(("alang", audio));
    }
    let subtitle = lumina_core::normalize_language_codes(subtitle);
    if !subtitle.is_empty() {
        options.push(("slang", subtitle));
    }
    options
}

/// Validate a shader path for `change-list` append, returning the path string
/// or a user-facing warning message when the file does not exist.
pub(super) fn shader_append_path(path: &Path) -> Result<String, String> {
    if !path.exists() {
        return Err(format!("shader file not found: {}", path.display()));
    }
    Ok(path.to_string_lossy().into_owned())
}

/// Replace libmpv's active GLSL shader stack. The list is cleared first and
/// each shader is appended via `change-list` to avoid `:` / `;` separator
/// escaping issues. Missing files produce a non-fatal warning and are skipped.
pub(super) fn apply_glsl_shaders<P: AsRef<Path>>(
    mpv: &Mpv,
    shaders: &[P],
    event_hub: &EventHub<PlaybackEvent>,
) {
    report_command_result(
        "glsl-shaders",
        mpv.command("change-list", &["glsl-shaders", "clr", ""]),
        event_hub,
    );
    for shader in shaders {
        match shader_append_path(shader.as_ref()) {
            Ok(path_string) => {
                report_command_result(
                    "glsl-shaders",
                    mpv.command(
                        "change-list",
                        &["glsl-shaders", "append", path_string.as_str()],
                    ),
                    event_hub,
                );
            }
            Err(message) => {
                tracing::warn!(%message, "skipping missing GLSL shader");
                event_hub.publish(&PlaybackEvent::Warning(message));
            }
        }
    }
}

/// Build the labeled `@lumina_rotate` video filter for the software renderer.
///
/// `libmpv`'s `MPV_RENDER_API_TYPE_SW` backend does not rotate frames via the
/// `video-rotate` property (and in libmpv 0.37.0 setting `video-rotate=90|270`
/// triggers an assertion abort in `mp_image_crop`). Rotating through FFmpeg's
/// `lavfi` filter chain keeps `video-rotate=0` and rotates the pixels before
/// software presentation.
pub fn build_software_rotate_filter(rotation: VideoRotation) -> Option<&'static str> {
    match rotation {
        VideoRotation::Deg0 => None,
        VideoRotation::Deg90 => Some("@lumina_rotate:lavfi=[transpose=1]"),
        VideoRotation::Deg180 => Some("@lumina_rotate:lavfi=[hflip,vflip]"),
        VideoRotation::Deg270 => Some("@lumina_rotate:lavfi=[transpose=2]"),
    }
}

pub(super) fn apply_software_rotate_filter(
    mpv: &Mpv,
    rotation: VideoRotation,
    event_hub: &EventHub<PlaybackEvent>,
) {
    set_labeled_filter(
        mpv,
        "vf",
        "lumina_rotate",
        build_software_rotate_filter(rotation).map(str::to_string),
        event_hub,
    );
}

pub(super) fn apply_flip_filters(
    mpv: &Mpv,
    transform: VideoTransform,
    event_hub: &EventHub<PlaybackEvent>,
) {
    let hflip = transform.flip_h.then(|| "@lumina_hflip:hflip".to_string());
    set_labeled_filter(mpv, "vf", "lumina_hflip", hflip, event_hub);
    let vflip = transform.flip_v.then(|| "@lumina_vflip:vflip".to_string());
    set_labeled_filter(mpv, "vf", "lumina_vflip", vflip, event_hub);
}

// --- Video Crop, Export & Danmaku ---

/// Build the labeled `@lumina_crop` video filter for a crop mode.
///
/// Ratio modes use FFmpeg crop expressions with `min(...)` so they adapt to
/// the decoded frame size. `AutoDetect` starts with `cropdetect`; the engine
/// replaces it with a numeric `crop=...` filter once metadata is available.
pub fn build_video_crop_filter(mode: VideoCropMode) -> Option<String> {
    match mode.sanitized() {
        VideoCropMode::Off => None,
        VideoCropMode::AutoDetect => Some(
            "@lumina_crop:lavfi=[cropdetect=limit=24:round=2:reset=1:skip=0]".to_string(),
        ),
        VideoCropMode::Ratio235 => Some(
            "@lumina_crop:lavfi=[crop=w='min(iw,ih*235/100)':h='min(ih,iw*100/235)':x='(iw-ow)/2':y='(ih-oh)/2']"
                .to_string(),
        ),
        VideoCropMode::Ratio169 => Some(
            "@lumina_crop:lavfi=[crop=w='min(iw,ih*16/9)':h='min(ih,iw*9/16)':x='(iw-ow)/2':y='(ih-oh)/2']"
                .to_string(),
        ),
        VideoCropMode::Ratio43 => Some(
            "@lumina_crop:lavfi=[crop=w='min(iw,ih*4/3)':h='min(ih,iw*3/4)':x='(iw-ow)/2':y='(ih-oh)/2']"
                .to_string(),
        ),
        VideoCropMode::Custom { w, h, x, y } => Some(format!(
            "@lumina_crop:lavfi=[crop=w={w}:h={h}:x={x}:y={y}]"
        )),
    }
}

pub(super) fn apply_video_crop_filter(
    mpv: &Mpv,
    mode: VideoCropMode,
    event_hub: &EventHub<PlaybackEvent>,
) {
    set_labeled_filter(
        mpv,
        "vf",
        "lumina_crop",
        build_video_crop_filter(mode),
        event_hub,
    );
}

/// Read `cropdetect` results from libmpv's `vf-metadata/lumina_crop` map.
pub(super) fn read_cropdetect_result(mpv: &Mpv) -> Option<(u32, u32, u32, u32)> {
    use std::ffi::{CStr, CString};
    use std::os::raw::c_void;

    let name = CString::new("vf-metadata/lumina_crop").ok()?;
    // SAFETY: zeroed mpv_node is a valid empty node per libmpv docs.
    let mut node: libmpv2_sys::mpv_node = unsafe { std::mem::zeroed() };
    // SAFETY: valid mpv handle, NUL-terminated property name and node pointer.
    let status = unsafe {
        libmpv2_sys::mpv_get_property(
            mpv.ctx.as_ptr(),
            name.as_ptr(),
            libmpv2_sys::mpv_format_MPV_FORMAT_NODE,
            &mut node as *mut _ as *mut c_void,
        )
    };
    if status < 0 {
        return None;
    }
    let mut parsed: Option<(u32, u32, u32, u32)> = None;
    // SAFETY: node was filled by mpv and is freed below.
    unsafe {
        if node.format == libmpv2_sys::mpv_format_MPV_FORMAT_NODE_MAP {
            let list_ptr = node.u.list;
            if !list_ptr.is_null() {
                let list = &*list_ptr;
                if list.num > 0 && !list.keys.is_null() && !list.values.is_null() {
                    let keys = std::slice::from_raw_parts(list.keys, list.num as usize);
                    let values = std::slice::from_raw_parts(list.values, list.num as usize);
                    let mut w = None;
                    let mut h = None;
                    let mut x = None;
                    let mut y = None;
                    for (key_ptr, value) in keys.iter().zip(values.iter()) {
                        if key_ptr.is_null() {
                            continue;
                        }
                        let key = CStr::from_ptr(*key_ptr).to_string_lossy();
                        let text = if value.format == libmpv2_sys::mpv_format_MPV_FORMAT_STRING
                            && !value.u.string.is_null()
                        {
                            Some(
                                CStr::from_ptr(value.u.string)
                                    .to_string_lossy()
                                    .into_owned(),
                            )
                        } else if value.format == libmpv2_sys::mpv_format_MPV_FORMAT_INT64 {
                            Some(value.u.int64.to_string())
                        } else {
                            None
                        };
                        let Some(text) = text else { continue };
                        let parsed_value =
                            text.trim().parse::<f64>().ok().map(|v| v.round() as u32);
                        match key.as_ref() {
                            "lavfi.cropdetect.w" => w = parsed_value,
                            "lavfi.cropdetect.h" => h = parsed_value,
                            "lavfi.cropdetect.x" => x = parsed_value,
                            "lavfi.cropdetect.y" => y = parsed_value,
                            _ => {}
                        }
                    }
                    if let (Some(w), Some(h), Some(x), Some(y)) = (w, h, x, y) {
                        parsed = Some((w, h, x, y));
                    }
                }
            }
        }
        libmpv2_sys::mpv_free_node_contents(&mut node);
    }
    parsed
}

/// Replace the `cropdetect` filter with the detected numeric crop once
/// metadata is available. Returns true when the filter was replaced.
pub(super) fn resolve_auto_crop(mpv: &Mpv, event_hub: &EventHub<PlaybackEvent>) -> bool {
    let Some((w, h, x, y)) = read_cropdetect_result(mpv) else {
        return false;
    };
    if w == 0 || h == 0 {
        return false;
    }
    let filter = format!("@lumina_crop:lavfi=[crop=w={w}:h={h}:x={x}:y={y}]");
    set_labeled_filter(mpv, "vf", "lumina_crop", Some(filter), event_hub);
    true
}

pub(super) fn apply_color_properties(
    mpv: &Mpv,
    adjustments: VideoAdjustments,
    event_hub: Option<&EventHub<PlaybackEvent>>,
) {
    for (name, value) in [
        ("brightness", adjustments.brightness),
        ("contrast", adjustments.contrast),
        ("saturation", adjustments.saturation),
        ("gamma", adjustments.gamma),
        ("hue", adjustments.hue),
    ] {
        let result = mpv.set_property(name, value);
        if let Some(event_hub) = event_hub {
            report_command_result(name, result, event_hub);
        } else if let Err(err) = result {
            tracing::debug!(%err, property = name, "failed to apply color adjustment");
        }
    }
}

/// Encode a rendered BGRA frame to PNG or JPEG (chosen by the destination
/// extension), swizzling BGRA to RGBA for the `image` crate.
pub fn encode_bgra_frame(frame: &VideoFrame, path: &Path) -> Result<(), String> {
    if !frame.is_consistent() {
        return Err("frame has inconsistent dimensions or pixel buffer".to_string());
    }
    let width = frame.width;
    let height = frame.height;
    let row_bytes = width as usize * 4;
    let stride = frame.stride as usize;
    let mut rgba = vec![0u8; row_bytes * height as usize];
    for row in 0..height as usize {
        let src_start = row * stride;
        let dst_start = row * row_bytes;
        let src = &frame.pixels[src_start..src_start + row_bytes];
        let dst = &mut rgba[dst_start..dst_start + row_bytes];
        for (src_px, dst_px) in src
            .as_chunks::<4>()
            .0
            .iter()
            .zip(dst.as_chunks_mut::<4>().0)
        {
            dst_px[0] = src_px[2];
            dst_px[1] = src_px[1];
            dst_px[2] = src_px[0];
            dst_px[3] = src_px[3];
        }
    }
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent).map_err(|err| {
            format!(
                "failed to create screenshot directory {}: {err}",
                parent.display()
            )
        })?;
    }
    let is_jpeg = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg"));
    if is_jpeg {
        let mut rgb = Vec::with_capacity(width as usize * height as usize * 3);
        for pixel in rgba.as_chunks::<4>().0 {
            rgb.extend_from_slice(&pixel[..3]);
        }
        let image = image::RgbImage::from_raw(width, height, rgb)
            .ok_or_else(|| "failed to allocate JPEG image buffer".to_string())?;
        image
            .save(path)
            .map_err(|err| format!("failed to encode JPEG: {err}"))
    } else {
        let image = image::RgbaImage::from_raw(width, height, rgba)
            .ok_or_else(|| "failed to allocate PNG image buffer".to_string())?;
        image
            .save(path)
            .map_err(|err| format!("failed to encode PNG: {err}"))
    }
}

fn remove_empty_screenshot_placeholder(path: &Path) {
    if std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() == 0) {
        let _ = std::fs::remove_file(path);
    }
}

fn screenshot_file_ready(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|meta| meta.is_file() && meta.len() > 0)
        .unwrap_or(false)
}

fn wait_for_screenshot_file(path: &Path, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if screenshot_file_ready(path) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

static SCREENSHOT_TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Hidden sibling path used for the asynchronous libmpv screenshot command so
/// it can never race with the engine's frame-encode fallback at `path`.
pub(super) fn temporary_screenshot_path(path: &Path) -> PathBuf {
    let unique = SCREENSHOT_TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("screenshot");
    let extension = path.extension().and_then(|ext| ext.to_str());
    let file_name = match extension {
        Some(extension) => format!(
            ".{stem}.{}.{unique}.mpv-part.{extension}",
            std::process::id()
        ),
        None => format!(".{stem}.{}.{unique}.mpv-part", std::process::id()),
    };
    match parent {
        Some(parent) => parent.join(file_name),
        None => PathBuf::from(file_name),
    }
}

/// Clean up a libmpv screenshot temp file on a helper thread after the frame
/// fallback already produced the requested output.
fn spawn_screenshot_cleanup(path: PathBuf) {
    std::thread::spawn(move || {
        if wait_for_screenshot_file(&path, Duration::from_millis(500)) {
            let _ = std::fs::remove_file(&path);
        }
    });
}

pub(super) fn take_screenshot(
    mpv: &Mpv,
    renderer: &mut Renderer<'_>,
    state: &mut EngineState,
    path: &Path,
    mode: ScreenshotMode,
    event_hub: &EventHub<PlaybackEvent>,
    frames: &FrameExchange,
) {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        && let Err(err) = std::fs::create_dir_all(parent)
    {
        remove_empty_screenshot_placeholder(path);
        event_hub.publish(&PlaybackEvent::ScreenshotFailed(format!(
            "failed to create screenshot directory {}: {err}",
            parent.display()
        )));
        return;
    }

    let mpv_path = temporary_screenshot_path(path);
    let mpv_path_string = mpv_path.to_string_lossy().into_owned();
    let mpv_command_succeeded = match mpv.command(
        "screenshot-to-file",
        &[mpv_path_string.as_str(), mode.as_mpv_arg()],
    ) {
        Ok(()) => true,
        Err(err) => {
            tracing::debug!(%err, "libmpv screenshot-to-file failed; using frame fallback");
            false
        }
    };
    if mpv_command_succeeded && screenshot_file_ready(&mpv_path) {
        match std::fs::rename(&mpv_path, path) {
            Ok(()) => {
                event_hub.publish(&PlaybackEvent::ScreenshotSaved(path.to_path_buf()));
                return;
            }
            Err(err) => {
                tracing::debug!(%err, "failed to finalize libmpv screenshot; trying frame fallback");
                let _ = std::fs::remove_file(&mpv_path);
            }
        }
    }

    let mut latest = frames.peek_latest();
    if latest.is_none() && state.media_loaded && state.has_video {
        let mut ignore_notify = |_generation: u64| {};
        if let Err(err) = renderer.render(frames, &mut ignore_notify) {
            tracing::debug!(%err, "failed to render frame for screenshot fallback");
        } else if let Err(err) = renderer.flush_pending(frames, &mut ignore_notify) {
            tracing::debug!(%err, "failed to flush frame for screenshot fallback");
        }
        latest = frames.peek_latest();
    }

    match latest {
        Some(frame) if frame.is_consistent() => match encode_bgra_frame(&frame, path) {
            Ok(()) => {
                if mpv_command_succeeded {
                    spawn_screenshot_cleanup(mpv_path);
                }
                event_hub.publish(&PlaybackEvent::ScreenshotSaved(path.to_path_buf()));
            }
            Err(message) => {
                remove_empty_screenshot_placeholder(path);
                if mpv_command_succeeded {
                    spawn_screenshot_cleanup(mpv_path);
                } else {
                    let _ = std::fs::remove_file(&mpv_path);
                }
                event_hub.publish(&PlaybackEvent::ScreenshotFailed(message));
            }
        },
        _ if mpv_command_succeeded => {
            let target = path.to_path_buf();
            let hub = event_hub.clone();
            std::thread::spawn(move || {
                if wait_for_screenshot_file(&mpv_path, Duration::from_millis(500)) {
                    match std::fs::rename(&mpv_path, &target) {
                        Ok(()) => hub.publish(&PlaybackEvent::ScreenshotSaved(target)),
                        Err(err) => {
                            let _ = std::fs::remove_file(&mpv_path);
                            remove_empty_screenshot_placeholder(&target);
                            hub.publish(&PlaybackEvent::ScreenshotFailed(format!(
                                "failed to finalize libmpv screenshot: {err}"
                            )));
                        }
                    }
                } else {
                    let _ = std::fs::remove_file(&mpv_path);
                    remove_empty_screenshot_placeholder(&target);
                    hub.publish(&PlaybackEvent::ScreenshotFailed(
                        "libmpv screenshot failed and no rendered frame is available".to_string(),
                    ));
                }
            });
        }
        _ => {
            remove_empty_screenshot_placeholder(path);
            event_hub.publish(&PlaybackEvent::ScreenshotFailed(
                "libmpv screenshot failed and no rendered frame is available".to_string(),
            ));
        }
    }
}
