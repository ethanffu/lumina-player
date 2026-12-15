//! Audio-only "now playing" view with `lofty` metadata, embedded album art,
//! a soft gradient backdrop and format specification badges.

use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    AnyElement, IntoElement, ParentElement, RenderImage, SharedString, Styled, div, hsla, img,
    linear_color_stop, linear_gradient, px, rgb,
};
use gpui_kit_assets::IconName;
use lumina_core::{AudioArtwork, AudioMetadata, MediaSource, PlayerSnapshot, format_duration};
use smallvec::SmallVec;

/// Decode embedded artwork bytes into a BGRA GPUI `RenderImage`.
pub fn decode_artwork(artwork: &AudioArtwork) -> Option<Arc<RenderImage>> {
    let decoded = image::load_from_memory(&artwork.data).ok()?.to_rgba8();
    let (width, height) = decoded.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    let mut pixels = decoded.into_raw();
    // GPUI `RenderImage` expects BGRA byte order.
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    let buffer = image::RgbaImage::from_raw(width, height, pixels)?;
    let frame = image::Frame::new(buffer);
    Some(Arc::new(RenderImage::new(SmallVec::from_elem(frame, 1))))
}

/// Information needed to draw the audio view.
pub struct AudioViewProps<'a> {
    pub metadata: Option<&'a AudioMetadata>,
    pub artwork: Option<&'a Arc<RenderImage>>,
    pub source: Option<&'a MediaSource>,
    pub snapshot: &'a PlayerSnapshot,
}

fn badge(label: impl Into<SharedString>) -> AnyElement {
    div()
        .px(px(10.))
        .py(px(4.))
        .rounded_full()
        .bg(hsla(0.0, 0.0, 1.0, 0.10))
        .border_1()
        .border_color(hsla(0.0, 0.0, 1.0, 0.14))
        .text_size(px(12.))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(hsla(0.0, 0.0, 1.0, 0.88))
        .child(label.into())
        .into_any_element()
}

/// Render the full-stage audio view.
pub fn render_audio_view(props: AudioViewProps<'_>) -> AnyElement {
    let snapshot = props.snapshot;
    let metadata = props.metadata;
    let source_name = props
        .source
        .map(MediaSource::display_name)
        .unwrap_or_else(|| snapshot.title.clone());
    let fallback_title = source_name
        .rsplit_once('.')
        .map(|(stem, _)| stem.to_string())
        .filter(|stem| !stem.is_empty())
        .unwrap_or_else(|| source_name.clone());

    let title = metadata
        .and_then(|m| m.title.clone())
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| snapshot.title.clone());
    let title = if title.trim().is_empty() {
        fallback_title
    } else {
        title
    };
    let artist = metadata.and_then(|m| m.artist.clone());
    let album = metadata.and_then(|m| m.album.clone());
    let album_artist = metadata.and_then(|m| m.album_artist.clone());
    let subtitle_line = match (&artist, &album) {
        (Some(artist), Some(album)) => format!("{artist} · {album}"),
        (Some(artist), None) => artist.clone(),
        (None, Some(album)) => album.clone(),
        (None, None) => match &album_artist {
            Some(album_artist) => album_artist.clone(),
            None => "Unknown Artist".to_string(),
        },
    };

    let mut badges: Vec<String> = metadata.map(AudioMetadata::badges).unwrap_or_default();
    if let Some(meta) = metadata
        && meta.format.is_empty()
        && badges.is_empty()
    {
        badges.push("Audio".to_string());
    }
    if snapshot.duration > 0.0 {
        badges.push(format_duration(snapshot.duration));
    }

    let artwork_el: AnyElement = match (props.artwork, metadata.and_then(|m| m.artwork.as_ref())) {
        (Some(image), _) => div()
            .w(px(280.))
            .h(px(280.))
            .rounded_2xl()
            .overflow_hidden()
            .shadow_2xl()
            .border_1()
            .border_color(hsla(0.0, 0.0, 1.0, 0.14))
            .child(img(image.clone()).size(px(280.)).rounded_2xl())
            .into_any_element(),
        (None, Some(artwork)) => {
            // Artwork bytes exist but failed to decode; show a styled placeholder.
            let _ = &artwork.data;
            placeholder_art()
        }
        (None, None) => placeholder_art(),
    };

    let is_paused = snapshot.status == lumina_core::PlaybackStatus::Paused;

    div()
        .size_full()
        .relative()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(18.))
        .bg(linear_gradient(
            135.0,
            linear_color_stop(rgb(0x161a33), 0.0),
            linear_color_stop(rgb(0x2a1440), 1.0),
        ))
        .child(
            div()
                .absolute()
                .top(px(-120.))
                .right(px(-80.))
                .w(px(420.))
                .h(px(420.))
                .rounded_full()
                .bg(hsla(0.75, 0.65, 0.55, 0.16)),
        )
        .child(
            div()
                .absolute()
                .bottom(px(-160.))
                .left(px(-80.))
                .w(px(460.))
                .h(px(460.))
                .rounded_full()
                .bg(hsla(0.58, 0.7, 0.5, 0.12)),
        )
        .child(artwork_el)
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.))
                .max_w(px(560.))
                .px(px(16.))
                .text_center()
                .child(
                    div()
                        .text_size(px(26.))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(0xffffff))
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(15.))
                        .text_color(hsla(0.0, 0.0, 1.0, 0.72))
                        .child(subtitle_line),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .justify_center()
                .gap(px(8.))
                .max_w(px(600.))
                .children(badges.into_iter().map(badge)),
        )
        .child(
            div()
                .mt(px(4.))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .text_size(px(12.))
                .text_color(hsla(0.0, 0.0, 1.0, 0.55))
                .child(if snapshot.status == lumina_core::PlaybackStatus::Playing {
                    div()
                        .size(px(7.))
                        .rounded_full()
                        .bg(hsla(0.42, 0.85, 0.55, 1.0))
                        .into_any_element()
                } else {
                    div()
                        .size(px(7.))
                        .rounded_full()
                        .bg(hsla(0.0, 0.0, 1.0, 0.35))
                        .into_any_element()
                })
                .child(match snapshot.status {
                    lumina_core::PlaybackStatus::Playing => "Now Playing",
                    lumina_core::PlaybackStatus::Paused => "Paused",
                    lumina_core::PlaybackStatus::Loading => "Loading…",
                    lumina_core::PlaybackStatus::Stopped => "Stopped",
                    lumina_core::PlaybackStatus::Idle => "Ready",
                })
                .when(is_paused, |el| el.child("· Press Space to resume")),
        )
        .into_any_element()
}

fn placeholder_art() -> AnyElement {
    div()
        .w(px(280.))
        .h(px(280.))
        .rounded_2xl()
        .flex()
        .items_center()
        .justify_center()
        .bg(linear_gradient(
            160.0,
            linear_color_stop(hsla(0.72, 0.45, 0.34, 1.0), 0.0),
            linear_color_stop(hsla(0.58, 0.55, 0.26, 1.0), 1.0),
        ))
        .border_1()
        .border_color(hsla(0.0, 0.0, 1.0, 0.14))
        .shadow_2xl()
        .text_size(px(96.))
        .text_color(hsla(0.0, 0.0, 1.0, 0.85))
        .child(IconName::Disc)
        .into_any_element()
}

/// Convenience helper for unit tests: encode a tiny PNG used as fake artwork.
#[cfg(test)]
use std::io::Cursor;

#[cfg(test)]
fn tiny_png() -> Vec<u8> {
    let image = image::RgbaImage::from_fn(4, 4, |x, y| {
        image::Rgba([(x * 60) as u8, (y * 60) as u8, 128, 255])
    });
    let mut bytes = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .unwrap();
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_artwork_to_bgra_render_image() {
        let artwork = AudioArtwork {
            data: tiny_png(),
            mime: Some("image/png".into()),
        };
        let image = decode_artwork(&artwork).expect("decoded artwork");
        assert_eq!(image.frame_count(), 1);
        let size = image.size(0);
        assert_eq!(size.width.0, 4);
        assert_eq!(size.height.0, 4);
        let bytes = image.as_bytes(0).unwrap();
        assert_eq!(bytes.len(), 4 * 4 * 4);
        // Top-left pixel was RGBA (0, 0, 128, 255) -> BGRA (128, 0, 0, 255).
        assert_eq!(&bytes[0..4], &[128, 0, 0, 255]);
    }

    #[test]
    fn invalid_artwork_returns_none() {
        let artwork = AudioArtwork {
            data: b"not an image".to_vec(),
            mime: None,
        };
        assert!(decode_artwork(&artwork).is_none());
    }
}
