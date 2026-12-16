//! Real-time audio visualizer canvas and dynamic cover-art backdrop helpers.
//!
//! Rendering is event-driven from `PlayerView::pump`: while paused, stopped or
//! playing video, [`should_animate`] returns false and neither the pump nor
//! this canvas schedules animation frames.

use gpui::prelude::*;
use gpui::{
    AnyElement, Bounds, Hsla, IntoElement, PathBuilder, Pixels, Rgba, Styled, Window, canvas, div,
    fill, hsla, point, px, rgba, size,
};
use lumina_core::{
    AnalysisFrame, ArtworkColors, AudioArtwork, PlaybackStatus, SPECTRUM_BANDS, VisualizerMode,
    WAVEFORM_SAMPLES, extract_dominant_colors,
};

/// Inputs used to draw the audio visualizer.
pub struct VisualizerProps<'a> {
    pub mode: VisualizerMode,
    pub analysis: Option<&'a AnalysisFrame>,
    pub accent: Hsla,
    pub backdrop: Option<ArtworkColors>,
}

/// True only when audio playback is running for an audio-only item and the
/// visualizer is enabled. Paused/stopped states and video playback produce no
/// visualizer wakeups.
pub fn should_animate(mode: VisualizerMode, status: PlaybackStatus, has_video: bool) -> bool {
    !matches!(mode, VisualizerMode::Off) && status == PlaybackStatus::Playing && !has_video
}

/// Decode embedded artwork and extract its clamped dark dominant/secondary
/// backdrop colors.
pub fn artwork_colors(artwork: &AudioArtwork) -> Option<ArtworkColors> {
    let decoded = image::load_from_memory(&artwork.data).ok()?.to_rgba8();
    extract_dominant_colors(decoded.as_raw(), decoded.width(), decoded.height())
}

fn color_rgba(rgb: [u8; 3]) -> Rgba {
    rgba(((rgb[0] as u32) << 24) | ((rgb[1] as u32) << 16) | ((rgb[2] as u32) << 8) | 0xFF)
}

/// Gradient stops for the audio-view backdrop. Uses the extracted cover-art
/// colors when enabled and available, otherwise falls back to a dark gradient
/// derived from the active UI accent palette.
pub fn audio_backdrop_stops(
    accent: Hsla,
    backdrop: Option<ArtworkColors>,
    dynamic_enabled: bool,
) -> (Hsla, Hsla) {
    if dynamic_enabled && let Some(colors) = backdrop {
        (
            color_rgba(colors.dominant).into(),
            color_rgba(colors.secondary).into(),
        )
    } else {
        (
            hsla(accent.h + 0.04, 0.38, 0.10, 1.0),
            hsla(accent.h + 0.12, 0.42, 0.07, 1.0),
        )
    }
}

fn mix_hsla(from: Hsla, to: Hsla, t: f32) -> Hsla {
    let t = t.clamp(0.0, 1.0);
    let mut hue_delta = (to.h - from.h).rem_euclid(1.0);
    if hue_delta > 0.5 {
        hue_delta -= 1.0;
    }
    let h = (from.h + hue_delta * t).rem_euclid(1.0);
    let s = from.s + (to.s - from.s) * t;
    let l = from.l + (to.l - from.l) * t;
    let a = from.a + (to.a - from.a) * t;
    hsla(h, s.clamp(0.0, 1.0), l.clamp(0.0, 1.0), a)
}

fn paint_spectrum_bars(
    bounds: Bounds<Pixels>,
    spectrum: &[f32; SPECTRUM_BANDS],
    low: Hsla,
    high: Hsla,
    window: &mut Window,
) {
    let origin_x = bounds.origin.x.as_f32();
    let origin_y = bounds.origin.y.as_f32();
    let width = bounds.size.width.as_f32().max(1.0);
    let height = bounds.size.height.as_f32().max(1.0);
    let pad_x = 6.0f32;
    let bottom = origin_y + height - 4.0;
    let top = origin_y + 6.0;
    let usable_height = (bottom - top).max(1.0);
    let gap = 2.0f32;
    let count = SPECTRUM_BANDS as f32;
    let bar_width = ((width - pad_x * 2.0 - gap * (count - 1.0)) / count).max(1.0);
    let radius = px((bar_width * 0.5).clamp(1.0, 3.0));
    for (index, value) in spectrum.iter().enumerate() {
        let level = if value.is_finite() {
            value.clamp(0.0, 1.0)
        } else {
            0.0
        };
        // Keep a subtle baseline so the visualizer never collapses completely.
        let bar_height = (usable_height * level).max(2.0);
        let x = origin_x + pad_x + index as f32 * (bar_width + gap);
        let bar_bounds = Bounds {
            origin: point(px(x), px(bottom - bar_height)),
            size: size(px(bar_width), px(bar_height)),
        };
        let t = index as f32 / (SPECTRUM_BANDS - 1) as f32;
        let color = mix_hsla(low, high, t);
        window.paint_quad(fill(bar_bounds, color).corner_radii(radius));
    }
}

fn paint_waveform(
    bounds: Bounds<Pixels>,
    waveform: &[f32; WAVEFORM_SAMPLES],
    low: Hsla,
    high: Hsla,
    window: &mut Window,
) {
    let origin_x = bounds.origin.x.as_f32();
    let origin_y = bounds.origin.y.as_f32();
    let width = bounds.size.width.as_f32().max(1.0);
    let height = bounds.size.height.as_f32().max(1.0);
    let pad_x = 8.0f32;
    let center_y = origin_y + height * 0.5;
    let amplitude = height * 0.42;

    // Center line.
    let baseline = Bounds {
        origin: point(px(origin_x + pad_x), px(center_y - 0.5)),
        size: size(px((width - pad_x * 2.0).max(1.0)), px(1.0)),
    };
    window.paint_quad(fill(baseline, hsla(0.0, 0.0, 1.0, 0.12)));

    let usable_width = (width - pad_x * 2.0).max(1.0);
    let points: Vec<gpui::Point<Pixels>> = waveform
        .iter()
        .enumerate()
        .map(|(index, sample)| {
            let value = if sample.is_finite() {
                sample.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            let x = origin_x + pad_x + usable_width * index as f32 / (WAVEFORM_SAMPLES - 1) as f32;
            let y = center_y - value * amplitude;
            point(px(x), px(y))
        })
        .collect();
    if points.is_empty() {
        return;
    }

    let mut fill_builder = PathBuilder::stroke(px(6.0));
    fill_builder.move_to(points[0]);
    for point in &points[1..] {
        fill_builder.line_to(*point);
    }
    if let Ok(path) = fill_builder.build() {
        window.paint_path(path, mix_hsla(low, high, 0.45).opacity(0.22));
    }

    let mut stroke_builder = PathBuilder::stroke(px(2.2));
    stroke_builder.move_to(points[0]);
    for point in &points[1..] {
        stroke_builder.line_to(*point);
    }
    if let Ok(path) = stroke_builder.build() {
        window.paint_path(path, mix_hsla(low, high, 0.35));
    }
}

fn visualizer_colors(accent: Hsla, backdrop: Option<ArtworkColors>) -> (Hsla, Hsla) {
    match backdrop {
        Some(colors) => {
            let dominant: Hsla = color_rgba(colors.dominant).into();
            let secondary: Hsla = color_rgba(colors.secondary).into();
            (
                mix_hsla(dominant, accent, 0.55),
                mix_hsla(secondary, accent, 0.30),
            )
        }
        None => (
            accent,
            hsla(
                (accent.h + 0.10).rem_euclid(1.0),
                accent.s,
                accent.l,
                accent.a,
            ),
        ),
    }
}

/// Render the visualizer canvas for the audio-only view. Returns `None` when
/// the visualizer is disabled.
pub fn render_visualizer(props: VisualizerProps<'_>) -> Option<AnyElement> {
    if matches!(props.mode, VisualizerMode::Off) {
        return None;
    }
    let mode = props.mode;
    let spectrum = props
        .analysis
        .map(|frame| frame.spectrum)
        .unwrap_or([0.0; SPECTRUM_BANDS]);
    let waveform = props
        .analysis
        .map(|frame| frame.waveform)
        .unwrap_or([0.0; WAVEFORM_SAMPLES]);
    let (low, high) = visualizer_colors(props.accent, props.backdrop);
    let canvas_el = canvas(
        move |bounds, _window, _cx| bounds.size,
        move |bounds, _size, window, _cx| match mode {
            VisualizerMode::Off => {}
            VisualizerMode::SpectrumBars => {
                paint_spectrum_bars(bounds, &spectrum, low, high, window);
            }
            VisualizerMode::Waveform => {
                paint_waveform(bounds, &waveform, low, high, window);
            }
        },
    )
    .size_full();
    Some(
        div()
            .w_full()
            .max_w(px(640.))
            .h(px(84.))
            .px(px(8.))
            .rounded_xl()
            .bg(hsla(0.0, 0.0, 1.0, 0.035))
            .border_1()
            .border_color(hsla(0.0, 0.0, 1.0, 0.06))
            .child(canvas_el)
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumina_core::PlaybackStatus;

    #[test]
    fn visualizer_gates_animation_off_for_paused_stopped_off_and_video() {
        for mode in [VisualizerMode::SpectrumBars, VisualizerMode::Waveform] {
            assert!(should_animate(mode, PlaybackStatus::Playing, false));
            assert!(!should_animate(mode, PlaybackStatus::Paused, false));
            assert!(!should_animate(mode, PlaybackStatus::Stopped, false));
            assert!(!should_animate(mode, PlaybackStatus::Idle, false));
            assert!(!should_animate(mode, PlaybackStatus::Loading, false));
            assert!(!should_animate(mode, PlaybackStatus::Playing, true));
        }
        assert!(!should_animate(
            VisualizerMode::Off,
            PlaybackStatus::Playing,
            false
        ));
    }

    #[test]
    fn backdrop_stops_use_artwork_when_enabled_and_fallback_to_palette() {
        let accent = hsla(0.58, 0.95, 0.68, 1.0);
        let colors = ArtworkColors {
            dominant: [24, 12, 60],
            secondary: [10, 40, 56],
        };
        let dynamic = audio_backdrop_stops(accent, Some(colors), true);
        assert!(dynamic.0.l <= 0.18);
        assert!(dynamic.1.l <= 0.18);
        let fallback = audio_backdrop_stops(accent, Some(colors), false);
        assert!((fallback.0.h - (accent.h + 0.04).rem_euclid(1.0)).abs() < 1e-4);
        assert!(fallback.0.l <= 0.12 && fallback.1.l <= 0.12);
        let no_art = audio_backdrop_stops(accent, None, true);
        assert_eq!(no_art.0, fallback.0);
        assert_eq!(no_art.1, fallback.1);
    }

    #[test]
    fn artwork_colors_extract_from_encoded_png() {
        let image = image::RgbaImage::from_fn(8, 8, |x, _| {
            if x < 4 {
                image::Rgba([200, 40, 40, 255])
            } else {
                image::Rgba([30, 50, 200, 255])
            }
        });
        let mut bytes = Vec::new();
        image
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        let artwork = AudioArtwork {
            data: bytes,
            mime: Some("image/png".into()),
        };
        let colors = artwork_colors(&artwork).expect("palette");
        assert_ne!(colors.dominant, colors.secondary);
        assert!(lumina_core::visualizer::contrast_ratio_with_white(colors.dominant) >= 6.9);
        let invalid = AudioArtwork {
            data: b"not an image".to_vec(),
            mime: None,
        };
        assert!(artwork_colors(&invalid).is_none());
    }
}
