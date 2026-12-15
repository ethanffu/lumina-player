//! Toggleable (`I`) media / hardware-decoding diagnostics overlay.

use gpui::{AnyElement, IntoElement, ParentElement, Styled, div, hsla, px, rgb};
use lumina_core::{MediaSource, PlayerSnapshot, format_duration};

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

fn section(title: &str) -> AnyElement {
    div()
        .pt(px(6.))
        .pb(px(2.))
        .text_size(px(10.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(hsla(0.58, 0.9, 0.7, 0.95))
        .child(title.to_uppercase())
        .into_any_element()
}

fn format_fps(fps: f64) -> String {
    if fps > 0.0 {
        format!("{fps:.2} fps")
    } else {
        "—".to_string()
    }
}

/// Render the diagnostics card (top-left, monospace, translucent dark).
pub fn render_stats_overlay(snapshot: &PlayerSnapshot, mono_font: &str) -> AnyElement {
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
                1 => "mono".to_string(),
                2 => "stereo".to_string(),
                n => format!("{n} ch"),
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
        .bg(hsla(0.65, 0.18, 0.07, 0.90))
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
                .child("Playback Diagnostics")
                .child(
                    div()
                        .px(px(6.))
                        .py(px(1.))
                        .rounded_md()
                        .bg(hsla(0.58, 0.9, 0.6, 0.25))
                        .text_size(px(10.))
                        .text_color(hsla(0.58, 0.9, 0.75, 1.0))
                        .child(snapshot.hwdec_badge()),
                ),
        )
        .child(section("Video"))
        .child(line("Codec", video_value(&stats.video_codec)))
        .child(line("Resolution", resolution))
        .child(line("Pixel format", video_value(&stats.pixel_format)))
        .child(line("HW decode (requested)", requested))
        .child(line("HW decode (active)", current))
        .child(line("Render FPS", format_fps(stats.fps)))
        .child(line("Dropped frames", stats.dropped_frames.to_string()))
        .child(line("Video bitrate", video_bitrate))
        .child(line(
            "Renderer",
            if stats.renderer.is_empty() {
                "—".to_string()
            } else {
                stats.renderer.clone()
            },
        ))
        .child(section("Audio"))
        .child(line("Codec", video_value(&stats.audio_codec)))
        .child(line("Sample rate / channels", audio_spec))
        .child(line("Bitrate", audio_bitrate))
        .child(section("Playback"))
        .child(line(
            "Status",
            format!(
                "{} · {}",
                snapshot.status,
                if snapshot.muted && snapshot.volume == 0.0 {
                    "muted".to_string()
                } else {
                    format!("{:.0}%", snapshot.volume)
                }
            ),
        ))
        .child(line(
            "Time",
            format!(
                "{} / {}",
                format_duration(snapshot.position),
                format_duration(snapshot.duration)
            ),
        ))
        .child(line("Speed", format!("{:.2}×", snapshot.speed)))
        .child(line(
            "Subtitle delay",
            format!("{:+.1}s", snapshot.subtitle_delay),
        ))
        .child(line("Source", source_line))
        .into_any_element()
}
