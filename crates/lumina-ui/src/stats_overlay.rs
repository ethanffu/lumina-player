//! Toggleable (`I`) media / hardware-decoding diagnostics overlay.

use gpui::{AnyElement, IntoElement, ParentElement, Styled, div, hsla, px, rgb};
use lumina_core::{
    BackendFeature, MediaSource, PlaybackStatus, PlayerSnapshot, SleepTimerAction, SleepTimerMode,
    format_duration,
};

use crate::capabilities;
use crate::i18n::{self, Key, Locale};
use crate::theme::UiPalette;

fn line(label: &str, value: impl Into<String>) -> AnyElement {
    let value = value.into();
    div()
        .flex()
        .flex_row()
        .gap(px(12.))
        .justify_between()
        .child(
            div()
                .text_color(hsla(0.0, 0.0, 1.0, 0.55))
                .child(label.to_string()),
        )
        .child(
            div()
                .min_w(px(0.))
                .truncate()
                .text_color(hsla(0.0, 0.0, 1.0, 0.95))
                .child(value),
        )
        .into_any_element()
}

fn volume_status_label(muted: bool, volume: f64, locale: Locale) -> String {
    if muted || volume == 0.0 {
        i18n::translate(locale, Key::StatusMuted).to_string()
    } else {
        format!("{:.0}%", volume)
    }
}

fn section(title: &str, palette: &UiPalette) -> AnyElement {
    div()
        .pt(px(6.))
        .pb(px(2.))
        .text_size(px(10.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(palette.accent)
        .child(title.to_uppercase())
        .into_any_element()
}

fn format_fps(fps: f64, locale: Locale) -> String {
    if fps > 0.0 {
        locale.fmt(Key::StatsFpsValue, &[&format!("{fps:.2}")])
    } else {
        "—".to_string()
    }
}

/// Video processing rows shown by the diagnostics overlay, gated to the
/// active backend's capabilities.
pub(crate) fn stats_processing_rows(
    snapshot: &PlayerSnapshot,
    locale: Locale,
) -> Vec<(String, String)> {
    let t = |key: Key| i18n::translate(locale, key).to_string();
    let supported = |feature: BackendFeature| {
        capabilities::supports_feature_with_parity(&snapshot.capabilities, None, feature)
    };
    let mut rows = Vec::new();
    if supported(BackendFeature::Deinterlace) {
        rows.push((
            t(Key::StatsDeinterlace),
            i18n::deinterlace_label(locale, snapshot.deinterlace).to_string(),
        ));
    }
    if supported(BackendFeature::ToneMapping) {
        rows.push((
            t(Key::StatsToneMapping),
            i18n::tone_mapping_label(locale, snapshot.tone_mapping).to_string(),
        ));
    }
    if supported(BackendFeature::Deband) {
        rows.push((
            t(Key::StatsDeband),
            t(if snapshot.deband { Key::On } else { Key::Off }),
        ));
    }
    if supported(BackendFeature::Interpolation) {
        rows.push((
            t(Key::StatsInterpolation),
            t(if snapshot.interpolation {
                Key::On
            } else {
                Key::Off
            }),
        ));
    }
    if supported(BackendFeature::GlslShaders) {
        let shaders = if snapshot.active_shaders.is_empty() {
            t(Key::Off)
        } else {
            locale.fmt(
                Key::ShadersActiveCount,
                &[&snapshot.active_shaders.len().to_string()],
            )
        };
        rows.push((t(Key::StatsGlslShaders), shaders));
    }
    rows
}

/// Render the diagnostics card (top-left, monospace, translucent dark).
pub fn render_stats_overlay(
    snapshot: &PlayerSnapshot,
    mono_font: &str,
    palette: &UiPalette,
    locale: Locale,
) -> AnyElement {
    let t = |key: Key| i18n::translate(locale, key);
    let stats = &snapshot.stats;
    let requested = snapshot.hwdec_requested.as_str();
    let current = if stats.hwdec_current.is_empty() {
        "—"
    } else {
        stats.hwdec_current.as_str()
    };

    let video_value = |value: &str| {
        if value.is_empty() {
            "—".to_string()
        } else {
            value.to_string()
        }
    };

    let resolution = if stats.video_width > 0 && stats.video_height > 0 {
        format!("{}×{}", stats.video_width, stats.video_height)
    } else if let Some(meta) = &snapshot.metadata
        && let (Some(w), Some(h)) = (meta.width, meta.height)
    {
        format!("{w}×{h}")
    } else {
        "—".to_string()
    };

    let audio_spec = {
        let mut parts = Vec::new();
        if stats.audio_sample_rate > 0 {
            parts.push(format!("{} Hz", stats.audio_sample_rate));
        }
        if stats.audio_channels > 0 {
            parts.push(match stats.audio_channels {
                1 => t(Key::StatsMono).to_string(),
                2 => t(Key::StatsStereo).to_string(),
                n => locale.fmt(Key::StatsChannels, &[&n.to_string()]),
            });
        }
        if parts.is_empty() {
            "—".to_string()
        } else {
            parts.join(" · ")
        }
    };

    let audio_bitrate = stats
        .audio_bitrate
        .map(|rate| format!("{} kbps", rate / 1000))
        .unwrap_or_else(|| "—".to_string());
    let video_bitrate = stats
        .video_bitrate
        .map(|rate| format!("{} kbps", rate / 1000))
        .unwrap_or_else(|| "—".to_string());
    let source_line = snapshot
        .source
        .as_ref()
        .map(|source| match source {
            MediaSource::LocalPath(path) => path.to_string_lossy().into_owned(),
            MediaSource::Uri(uri) => uri.clone(),
            MediaSource::FileDescriptor { fd, display_name } => format!("{display_name} (fd {fd})"),
        })
        .unwrap_or_else(|| "—".to_string());

    let color_hdr = {
        let primaries = stats.color_primaries.trim();
        let transfer = stats.color_transfer.trim();
        let is_hdr = transfer.eq_ignore_ascii_case("pq") || transfer.eq_ignore_ascii_case("hlg");
        match (primaries.is_empty(), transfer.is_empty()) {
            (true, true) => "—".to_string(),
            (false, true) => primaries.to_string(),
            (true, false) => {
                if is_hdr {
                    format!("{transfer} (HDR)")
                } else {
                    transfer.to_string()
                }
            }
            (false, false) => {
                if is_hdr {
                    format!("{primaries} / {transfer} (HDR)")
                } else {
                    format!("{primaries} / {transfer}")
                }
            }
        }
    };

    let audio_device = if !stats.audio_device.trim().is_empty() {
        stats.audio_device.clone()
    } else if !snapshot.active_audio_device.trim().is_empty() {
        snapshot.active_audio_device.clone()
    } else {
        "—".to_string()
    };

    let sleep_timer_line = if snapshot.sleep_timer.is_active() {
        let action = match snapshot.sleep_timer.action {
            SleepTimerAction::Pause => t(Key::SleepTimerPause),
            SleepTimerAction::Quit => t(Key::SleepTimerQuit),
            // --- Profiles & Workflow ---
            SleepTimerAction::Suspend => t(Key::SleepTimerSuspend),
            SleepTimerAction::LockScreen => t(Key::SleepTimerLockScreen),
        };
        let detail = match snapshot.sleep_timer.mode {
            SleepTimerMode::Duration { remaining_secs } => format_duration(remaining_secs as f64),
            SleepTimerMode::EndOfFile => t(Key::SleepTimerEof).to_string(),
            SleepTimerMode::Off => unreachable!(),
        };
        Some(format!("{detail} · {action}"))
    } else {
        None
    };

    let mut card = div()
        .absolute()
        .top(px(52.))
        .left(px(14.))
        .w(px(360.))
        .flex()
        .flex_col()
        .gap(px(2.))
        .px(px(12.))
        .py(px(10.))
        .rounded_lg()
        .bg(palette.stats_bg)
        .border_1()
        .border_color(hsla(0.0, 0.0, 1.0, 0.12))
        .shadow_lg()
        .text_size(px(11.5))
        .font_family(mono_font.to_string())
        .child(
            div()
                .pb(px(4.))
                .flex()
                .flex_row()
                .gap(px(8.))
                .items_center()
                .text_size(px(12.))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(0xffffff))
                .child(t(Key::StatsTitle))
                .child(
                    div()
                        .px(px(6.))
                        .py(px(1.))
                        .rounded_md()
                        .bg(palette.accent_soft_bg)
                        .text_size(px(10.))
                        .text_color(palette.accent)
                        .child(snapshot.hwdec_badge()),
                ),
        )
        .child(section(t(Key::StatsVideo), palette))
        .child(line(t(Key::StatsCodec), video_value(&stats.video_codec)))
        .child(line(t(Key::StatsResolution), resolution))
        .child(line(
            t(Key::StatsPixelFormat),
            video_value(&stats.pixel_format),
        ))
        .child(line(t(Key::StatsColorHdr), color_hdr))
        .children(
            stats_processing_rows(snapshot, locale)
                .into_iter()
                .map(|(label, value)| line(&label, value)),
        )
        .child(line(t(Key::StatsHwRequested), requested))
        .child(line(t(Key::StatsHwActive), current))
        .child(line(t(Key::StatsRenderFps), format_fps(stats.fps, locale)))
        .child(line(
            t(Key::StatsDroppedFrames),
            stats.dropped_frames.to_string(),
        ))
        .child(line(t(Key::StatsVideoBitrate), video_bitrate))
        .child(line(
            t(Key::StatsRenderer),
            if stats.renderer.is_empty() {
                "—".to_string()
            } else {
                stats.renderer.clone()
            },
        ))
        .child(section(t(Key::StatsAudio), palette))
        .child(line(t(Key::StatsCodec), video_value(&stats.audio_codec)))
        .child(line(t(Key::StatsSampleRateChannels), audio_spec))
        .child(line(t(Key::StatsBitrate), audio_bitrate))
        .child(line(t(Key::StatsAudioDevice), audio_device))
        .child(section(t(Key::StatsPlayback), palette))
        .child(line(
            t(Key::StatsStatus),
            format!(
                "{} · {}",
                match snapshot.status {
                    PlaybackStatus::Idle => t(Key::StatusIdle),
                    PlaybackStatus::Loading => t(Key::StatusLoading),
                    PlaybackStatus::Playing => t(Key::StatusPlaying),
                    PlaybackStatus::Paused => t(Key::StatusPaused),
                    PlaybackStatus::Stopped => t(Key::StatusStopped),
                },
                volume_status_label(snapshot.muted, snapshot.volume, locale)
            ),
        ))
        .child(line(
            t(Key::StatsTime),
            format!(
                "{} / {}",
                format_duration(snapshot.position),
                format_duration(snapshot.duration)
            ),
        ))
        .child(line(t(Key::StatsSpeed), format!("{:.2}×", snapshot.speed)))
        .child(line(
            t(Key::StatsSubtitleDelay),
            format!("{:+.1}s", snapshot.subtitle_delay),
        ));
    if let Some(cache_secs) = stats.cache_duration_secs {
        card = card.child(line(t(Key::StatsStreamCache), format!("{cache_secs:.1}s")));
    }
    if let Some(timer_text) = sleep_timer_line {
        card = card.child(line(t(Key::StatsSleepTimer), timer_text));
    }
    card.child(line(t(Key::StatsSource), source_line))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processing_rows_follow_backend_capabilities() {
        let desktop = PlayerSnapshot::default();
        assert_eq!(stats_processing_rows(&desktop, Locale::En).len(), 5);

        let mut sw = PlayerSnapshot::default();
        sw.capabilities.features.retain(|feature| {
            !matches!(
                feature,
                BackendFeature::ToneMapping
                    | BackendFeature::Deband
                    | BackendFeature::Interpolation
                    | BackendFeature::GlslShaders
            )
        });
        let rows = stats_processing_rows(&sw, Locale::En);
        assert_eq!(rows.len(), 1, "only deinterlace should remain: {rows:?}");
        assert_eq!(rows[0].0, "Deinterlace");
        let labels: Vec<&str> = rows.iter().map(|(label, _)| label.as_str()).collect();
        assert!(!labels.contains(&"Tone mapping"));
        assert!(!labels.contains(&"Debanding"));
        assert!(!labels.contains(&"Interpolation"));
        assert!(!labels.contains(&"GLSL shaders"));
    }

    #[test]
    fn muted_or_zero_volume_displays_muted_label() {
        assert_eq!(
            volume_status_label(true, 80.0, Locale::En),
            i18n::translate(Locale::En, Key::StatusMuted)
        );
        assert_eq!(
            volume_status_label(false, 0.0, Locale::En),
            i18n::translate(Locale::En, Key::StatusMuted)
        );
        assert_eq!(volume_status_label(false, 80.0, Locale::En), "80%");
        assert_eq!(volume_status_label(true, 0.0, Locale::ZhCn), "静音");
    }
}
