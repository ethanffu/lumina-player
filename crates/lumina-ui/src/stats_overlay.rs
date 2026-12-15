//! Toggleable (`I`) media / hardware-decoding diagnostics overlay.

use gpui::{AnyElement, IntoElement, ParentElement, Styled, div, hsla, px, rgb};
use lumina_core::{MediaSource, PlaybackStatus, PlayerSnapshot, format_duration};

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
        .child(div().text_color(hsla(0.0, 0.0, 1.0, 0.95)).child(value))
        .into_any_element()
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

    div()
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
                if snapshot.muted && snapshot.volume == 0.0 {
                    t(Key::StatusMuted).to_string()
                } else {
                    format!("{:.0}%", snapshot.volume)
                }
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
        ))
        .child(line(t(Key::StatsSource), source_line))
        .into_any_element()
}
