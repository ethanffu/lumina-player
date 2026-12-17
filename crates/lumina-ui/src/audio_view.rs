//! Audio-only "now playing" view with `lofty` metadata, embedded album art,
//! a soft gradient backdrop, format specification badges and synchronized
//! lyrics with click-to-seek.

use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, IntoElement, ParentElement, RenderImage, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, Window, div, hsla, img, linear_color_stop, linear_gradient,
    px, rgb,
};
use gpui_kit_assets::IconName;
use lumina_core::{
    AudioArtwork, AudioMetadata, Lyrics, MediaSource, PlayerSnapshot, format_duration,
};
use smallvec::SmallVec;

use crate::i18n::{self, Key, Locale, translate};
use crate::lyrics_bar;
use crate::theme::UiPalette;
// --- Audio Visuals, Tags & Groups ---
use crate::visualizer_view;
use lumina_core::{ArtworkColors, VisualizerMode};

/// Callback for toggling the lyrics pane.
pub type AudioCallback = Rc<dyn Fn(&mut Window, &mut App)>;
/// Callback for seeking to a lyric line timestamp.
pub type LyricSeekCallback = Rc<dyn Fn(f64, &mut Window, &mut App)>;

/// Decoded artwork pixels in BGRA byte order, ready to build a GPUI
/// `RenderImage` on the UI thread after off-thread decoding.
#[derive(Debug, Clone)]
pub(crate) struct DecodedArtwork {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Decode embedded artwork bytes into BGRA pixels (safe to run off-thread).
pub(crate) fn decode_artwork_pixels(artwork: &AudioArtwork) -> Option<DecodedArtwork> {
    let decoded = image::load_from_memory(&artwork.data).ok()?.to_rgba8();
    let (width, height) = decoded.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    let mut pixels = decoded.into_raw();
    // GPUI `RenderImage` expects BGRA byte order.
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some(DecodedArtwork {
        width,
        height,
        pixels,
    })
}

/// Wrap pre-decoded BGRA pixels into a GPUI `RenderImage`.
pub(crate) fn render_decoded_artwork(decoded: DecodedArtwork) -> Option<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(decoded.width, decoded.height, decoded.pixels)?;
    let frame = image::Frame::new(buffer);
    Some(Arc::new(RenderImage::new(SmallVec::from_elem(frame, 1))))
}

/// Decode embedded artwork bytes into a BGRA GPUI `RenderImage`.
pub fn decode_artwork(artwork: &AudioArtwork) -> Option<Arc<RenderImage>> {
    render_decoded_artwork(decode_artwork_pixels(artwork)?)
}

/// Encode a cached artwork file path as an RFC-compliant `file://` URL for
/// MPRIS `mpris:artUrl` (escapes spaces, `#`, `%`, non-ASCII and raw bytes).
pub(crate) fn cached_artwork_file_uri(cached: &std::path::Path) -> Option<String> {
    let absolute = std::fs::canonicalize(cached).unwrap_or_else(|_| cached.to_path_buf());
    MediaSource::LocalPath(absolute).file_uri()
}

/// Information needed to draw the audio view.
pub struct AudioViewProps<'a> {
    pub metadata: Option<&'a AudioMetadata>,
    pub artwork: Option<&'a Arc<RenderImage>>,
    pub source: Option<&'a MediaSource>,
    pub snapshot: &'a PlayerSnapshot,
    pub lyrics: Option<&'a Lyrics>,
    pub show_lyrics: bool,
    pub lyrics_scroll: &'a ScrollHandle,
    pub on_seek_lyric: Option<LyricSeekCallback>,
    pub on_toggle_lyrics: Option<AudioCallback>,
    pub on_toggle_favorite: Option<AudioCallback>,
    // --- Audiophile Engine ---
    pub on_lyrics_action: Option<lyrics_bar::LyricsBarCallback>,
    pub lyrics_fetching: bool,
    pub palette: UiPalette,
    pub locale: Locale,
    // --- Audio Visuals, Tags & Groups ---
    pub visualizer_mode: VisualizerMode,
    pub analysis: Option<&'a lumina_core::AnalysisFrame>,
    pub backdrop: Option<ArtworkColors>,
    pub dynamic_backdrop: bool,
    pub on_edit_tags: Option<AudioCallback>,
}

// --- Audiophile Engine ---
fn localized_audio_badges(locale: Locale, metadata: Option<&AudioMetadata>) -> Vec<String> {
    metadata
        .map(AudioMetadata::badges)
        .unwrap_or_default()
        .into_iter()
        .map(|token| match token.as_str() {
            "Mono" => translate(locale, Key::StatsMono).to_string(),
            "Stereo" => translate(locale, Key::StatsStereo).to_string(),
            _ => token,
        })
        .collect()
}

fn replaygain_badge(snapshot: &PlayerSnapshot, locale: Locale) -> Option<String> {
    if snapshot.replaygain_mode == lumina_core::ReplayGainMode::Off {
        return None;
    }
    let mode = i18n::replaygain_label(locale, snapshot.replaygain_mode);
    let preamp = format!("{:+.1} dB", snapshot.replaygain_preamp_db);
    Some(locale.fmt(Key::ReplayGainBadge, &[mode, &preamp]))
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

fn placeholder_art(size: f32, palette: UiPalette) -> AnyElement {
    div()
        .w(px(size))
        .h(px(size))
        .rounded_2xl()
        .flex()
        .items_center()
        .justify_center()
        .bg(linear_gradient(
            160.0,
            linear_color_stop(hsla(0.72, 0.45, 0.34, 1.0), 0.0),
            linear_color_stop(hsla(palette.accent.h, 0.55, 0.26, 1.0), 1.0),
        ))
        .border_1()
        .border_color(hsla(0.0, 0.0, 1.0, 0.14))
        .shadow_2xl()
        .text_size(px(size * 0.34))
        .text_color(hsla(0.0, 0.0, 1.0, 0.85))
        .child(IconName::Disc)
        .into_any_element()
}

fn artwork_element(
    artwork: Option<&Arc<RenderImage>>,
    metadata: Option<&AudioMetadata>,
    size: f32,
    palette: UiPalette,
) -> AnyElement {
    match (artwork, metadata.and_then(|m| m.artwork.as_ref())) {
        (Some(image), _) => div()
            .w(px(size))
            .h(px(size))
            .rounded_2xl()
            .overflow_hidden()
            .shadow_2xl()
            .border_1()
            .border_color(hsla(0.0, 0.0, 1.0, 0.14))
            .child(img(image.clone()).size(px(size)).rounded_2xl())
            .into_any_element(),
        (None, Some(_)) => placeholder_art(size, palette),
        (None, None) => placeholder_art(size, palette),
    }
}

fn status_row(snapshot: &PlayerSnapshot, locale: Locale) -> AnyElement {
    let is_paused = snapshot.status == lumina_core::PlaybackStatus::Paused;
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
            lumina_core::PlaybackStatus::Playing => translate(locale, Key::NowPlaying),
            lumina_core::PlaybackStatus::Paused => translate(locale, Key::StatusPaused),
            lumina_core::PlaybackStatus::Loading => translate(locale, Key::LoadingEllipsis),
            lumina_core::PlaybackStatus::Stopped => translate(locale, Key::StatusStopped),
            lumina_core::PlaybackStatus::Idle => translate(locale, Key::Ready),
        })
        .when(is_paused, |el| {
            el.child(translate(locale, Key::PausedResumeHint))
        })
        .into_any_element()
}

/// Hide the lyrics toggle when the track has no lyrics to show or hide.
fn show_lyrics_toggle(lyrics: Option<&Lyrics>) -> bool {
    lyrics.is_some()
}

fn toggle_lyrics_button(
    show_lyrics: bool,
    callback: Option<AudioCallback>,
    palette: UiPalette,
    locale: Locale,
) -> Option<AnyElement> {
    let callback = callback?;
    Some(
        div()
            .id("audio-toggle-lyrics")
            .px(px(11.))
            .py(px(5.))
            .rounded_full()
            .bg(hsla(0.0, 0.0, 1.0, 0.08))
            .border_1()
            .border_color(hsla(0.0, 0.0, 1.0, 0.14))
            .text_size(px(11.5))
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(hsla(0.0, 0.0, 1.0, 0.82))
            .cursor_pointer()
            .hover(move |style| style.bg(palette.accent_soft_bg))
            .child(if show_lyrics {
                translate(locale, Key::HideLyrics)
            } else {
                translate(locale, Key::ShowLyrics)
            })
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                callback(window, cx);
            })
            .into_any_element(),
    )
}

fn favorite_button(
    is_favorite: bool,
    callback: Option<AudioCallback>,
    palette: UiPalette,
    locale: Locale,
) -> Option<AnyElement> {
    let callback = callback?;
    let label = if is_favorite {
        translate(locale, Key::Unfavorite)
    } else {
        translate(locale, Key::Favorite)
    };
    Some(
        div()
            .id("audio-toggle-favorite")
            .flex()
            .flex_row()
            .items_center()
            .gap(px(5.))
            .px(px(11.))
            .py(px(5.))
            .rounded_full()
            .bg(if is_favorite {
                palette.accent_soft_bg
            } else {
                hsla(0.0, 0.0, 1.0, 0.08)
            })
            .border_1()
            .border_color(if is_favorite {
                palette.accent_border
            } else {
                hsla(0.0, 0.0, 1.0, 0.14)
            })
            .text_size(px(11.5))
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(if is_favorite {
                palette.accent
            } else {
                hsla(0.0, 0.0, 1.0, 0.82)
            })
            .cursor_pointer()
            .hover(move |style| style.bg(palette.accent_soft_bg))
            .child(if is_favorite {
                IconName::Heart
            } else {
                IconName::HeartOff
            })
            .child(label)
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                callback(window, cx);
            })
            .into_any_element(),
    )
}

// --- Audio Visuals, Tags & Groups ---
fn edit_tags_button(
    callback: Option<AudioCallback>,
    palette: UiPalette,
    locale: Locale,
) -> Option<AnyElement> {
    let callback = callback?;
    Some(
        div()
            .id("audio-edit-tags")
            .flex()
            .flex_row()
            .items_center()
            .gap(px(5.))
            .px(px(11.))
            .py(px(5.))
            .rounded_full()
            .bg(hsla(0.0, 0.0, 1.0, 0.08))
            .border_1()
            .border_color(hsla(0.0, 0.0, 1.0, 0.14))
            .text_size(px(11.5))
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(hsla(0.0, 0.0, 1.0, 0.82))
            .cursor_pointer()
            .hover(move |style| style.bg(palette.accent_soft_bg))
            .child(IconName::PencilLine)
            .child(translate(locale, Key::EditTags))
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                callback(window, cx);
            })
            .into_any_element(),
    )
}

/// Track-relative active lyric index for the current snapshot.
pub(crate) fn active_lyric_index(
    lyrics: Option<&Lyrics>,
    snapshot: &PlayerSnapshot,
) -> Option<usize> {
    lyrics.and_then(|lyrics| lyrics.active_index(snapshot.display_position()))
}

/// Prefer the range-specific CUE track title over backing-file tags, while
/// ordinary files keep using embedded metadata before the snapshot title.
fn preferred_audio_view_title(
    snapshot: &PlayerSnapshot,
    metadata_title: Option<&str>,
) -> Option<String> {
    let snapshot_title = snapshot.title.trim();
    if snapshot.has_track_range() && !snapshot_title.is_empty() {
        return Some(snapshot.title.clone());
    }
    metadata_title
        .filter(|title| !title.trim().is_empty())
        .map(str::to_string)
        .or_else(|| (!snapshot_title.is_empty()).then(|| snapshot.title.clone()))
}

fn resolved_audio_view_tags(
    snapshot: &PlayerSnapshot,
    metadata: Option<&AudioMetadata>,
) -> (Option<String>, Option<String>) {
    let clean = |value: Option<&str>| {
        value
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    let backend = snapshot.metadata.as_ref();
    (
        clean(metadata.and_then(|meta| meta.artist.as_deref()))
            .or_else(|| clean(backend.and_then(|meta| meta.artist.as_deref()))),
        clean(metadata.and_then(|meta| meta.album.as_deref()))
            .or_else(|| clean(backend.and_then(|meta| meta.album.as_deref()))),
    )
}

fn render_lyrics_pane(props: &AudioViewProps<'_>) -> AnyElement {
    let lyrics = props.lyrics.expect("lyrics pane requires lyrics");
    let active_lyric_index = active_lyric_index(Some(lyrics), props.snapshot);
    let mut container = div()
        .id("audio-lyrics-scroll")
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.))
        .max_w(px(460.))
        .max_h(px(430.))
        .overflow_y_scroll()
        .track_scroll(props.lyrics_scroll)
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .gap(px(1.))
        .px(px(6.))
        .py(px(8.));
    for (index, line) in lyrics.lines.iter().enumerate() {
        let is_active = active_lyric_index == Some(index);
        let clickable = lyrics.synced && props.on_seek_lyric.is_some();
        let text_color = if is_active {
            hsla(0.0, 0.0, 1.0, 1.0)
        } else if lyrics.synced {
            hsla(0.0, 0.0, 1.0, 0.42)
        } else {
            hsla(0.0, 0.0, 1.0, 0.78)
        };
        let mut line_el = div()
            .id(("lyric-line", index))
            .py(px(6.))
            .px(px(10.))
            .rounded_lg()
            .flex()
            .flex_col()
            .gap(px(2.))
            .when(is_active, |el| el.bg(props.palette.accent_soft_bg))
            .when(clickable, |el| el.cursor_pointer())
            .hover(|style| style.bg(hsla(0.0, 0.0, 1.0, 0.07)))
            .child(
                div()
                    .text_size(if is_active { px(18.) } else { px(15.) })
                    .font_weight(if is_active {
                        gpui::FontWeight::SEMIBOLD
                    } else {
                        gpui::FontWeight::NORMAL
                    })
                    .text_color(text_color)
                    .child(line.text.clone()),
            );
        if let Some(translation) = &line.translation {
            line_el = line_el.child(
                div()
                    .text_size(px(13.))
                    .text_color(if is_active {
                        props.palette.accent
                    } else {
                        hsla(0.0, 0.0, 1.0, 0.34)
                    })
                    .child(translation.clone()),
            );
        }
        if clickable {
            let callback = props
                .on_seek_lyric
                .clone()
                .expect("clickable lyric requires callback");
            let target = (line.time_secs + lyrics.offset_secs).max(0.0);
            line_el = line_el.on_click(move |_, window, cx| {
                cx.stop_propagation();
                callback(target, window, cx);
            });
        }
        container = container.child(line_el);
    }
    container.into_any_element()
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

    let title = preferred_audio_view_title(snapshot, metadata.and_then(|m| m.title.as_deref()))
        .unwrap_or(fallback_title);
    let (artist, album) = resolved_audio_view_tags(snapshot, metadata);
    let album_artist = metadata.and_then(|m| m.album_artist.clone());
    let subtitle_line = match (&artist, &album) {
        (Some(artist), Some(album)) => format!("{artist} · {album}"),
        (Some(artist), None) => artist.clone(),
        (None, Some(album)) => album.clone(),
        (None, None) => match &album_artist {
            Some(album_artist) => album_artist.clone(),
            None => translate(props.locale, Key::UnknownArtist).to_string(),
        },
    };

    let mut badges = localized_audio_badges(props.locale, metadata);
    if let Some(meta) = metadata
        && meta.format.is_empty()
        && badges.is_empty()
    {
        badges.push(translate(props.locale, Key::Audio).to_string());
    }
    if let Some(replaygain) = replaygain_badge(snapshot, props.locale) {
        badges.push(replaygain);
    }
    if snapshot.display_duration() > 0.0 {
        badges.push(format_duration(snapshot.display_duration()));
    }

    let lyrics_visible = props.lyrics.is_some() && props.show_lyrics;
    let art_size = if lyrics_visible { 220.0 } else { 280.0 };
    let artwork_el = artwork_element(props.artwork, metadata, art_size, props.palette);
    let toggle = show_lyrics_toggle(props.lyrics)
        .then(|| {
            toggle_lyrics_button(
                props.show_lyrics,
                props.on_toggle_lyrics.clone(),
                props.palette,
                props.locale,
            )
        })
        .flatten();
    let favorite = favorite_button(
        snapshot.is_favorite,
        props.on_toggle_favorite.clone(),
        props.palette,
        props.locale,
    );
    // --- Audio Visuals, Tags & Groups ---
    let (backdrop_start, backdrop_end) = visualizer_view::audio_backdrop_stops(
        props.palette.accent,
        props.backdrop,
        props.dynamic_backdrop,
    );
    let lyrics_toolbar = lyrics_bar::render_lyrics_bar(lyrics_bar::LyricsBarProps {
        lyrics: props.lyrics,
        is_fetching: props.lyrics_fetching,
        on_action: props.on_lyrics_action.clone(),
        palette: props.palette,
        locale: props.locale,
    });

    let mut root = div()
        .size_full()
        .relative()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(18.))
        .bg(linear_gradient(
            135.0,
            linear_color_stop(backdrop_start, 0.0),
            linear_color_stop(backdrop_end, 1.0),
        ))
        .child(
            div()
                .absolute()
                .top(px(-120.))
                .right(px(-80.))
                .w(px(420.))
                .h(px(420.))
                .rounded_full()
                .bg(hsla(props.palette.accent.h + 0.17, 0.65, 0.55, 0.16)),
        )
        .child(
            div()
                .absolute()
                .bottom(px(-160.))
                .left(px(-80.))
                .w(px(460.))
                .h(px(460.))
                .rounded_full()
                .bg(hsla(props.palette.accent.h, 0.7, 0.5, 0.12)),
        );

    if lyrics_visible {
        let left = div()
            .w(px(300.))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .px(px(8.))
            .text_center()
            .child(artwork_el)
            .child(
                div()
                    .text_size(px(22.))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(0xffffff))
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(14.))
                    .text_color(hsla(0.0, 0.0, 1.0, 0.72))
                    .child(subtitle_line),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .justify_center()
                    .gap(px(8.))
                    .max_w(px(300.))
                    .children(badges.into_iter().map(badge)),
            )
            .child(status_row(snapshot, props.locale))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .children(toggle)
                    .children(favorite)
                    // --- Audio Visuals, Tags & Groups ---
                    .children(edit_tags_button(
                        props.on_edit_tags.clone(),
                        props.palette,
                        props.locale,
                    )),
            );

        let right = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .text_size(px(10.5))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(hsla(0.0, 0.0, 1.0, 0.45))
                    .child(translate(props.locale, Key::LyricsHeading)),
            )
            .child(lyrics_toolbar)
            .child(render_lyrics_pane(&props));

        root = root.child(
            div()
                .w_full()
                .max_w(px(920.))
                .flex()
                .flex_row()
                .items_center()
                .justify_center()
                .gap(px(44.))
                .px(px(20.))
                .child(left)
                .child(right),
        );
    } else {
        let mut column = div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(18.))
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
            .child(status_row(snapshot, props.locale))
            .child(lyrics_toolbar);
        // --- Audio Visuals, Tags & Groups ---
        let edit_tags = edit_tags_button(props.on_edit_tags.clone(), props.palette, props.locale);
        if toggle.is_some() || favorite.is_some() || edit_tags.is_some() {
            column = column.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .children(toggle)
                    .children(favorite)
                    .children(edit_tags),
            );
        }
        root = root.child(column);
    }

    // --- Audio Visuals, Tags & Groups ---
    if let Some(visualizer) = visualizer_view::render_visualizer(visualizer_view::VisualizerProps {
        mode: props.visualizer_mode,
        analysis: props.analysis,
        accent: props.palette.accent,
        backdrop: props.backdrop,
    }) {
        root = root.child(visualizer);
    }

    root.into_any_element()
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

    #[test]
    fn lyrics_toggle_is_hidden_without_loaded_lyrics() {
        assert!(!show_lyrics_toggle(None));
        let lyrics = Lyrics {
            lines: Vec::new(),
            offset_secs: 0.0,
            synced: false,
            source: lumina_core::LyricsSource::ManualFile,
            source_path: None,
        };
        assert!(show_lyrics_toggle(Some(&lyrics)));
    }

    #[test]
    fn lyrics_match_track_relative_position() {
        let lyrics = Lyrics {
            lines: vec![
                lumina_core::LyricLine {
                    time_secs: 5.0,
                    text: "first".into(),
                    translation: None,
                },
                lumina_core::LyricLine {
                    time_secs: 20.0,
                    text: "second".into(),
                    translation: None,
                },
                lumina_core::LyricLine {
                    time_secs: 80.0,
                    text: "late".into(),
                    translation: None,
                },
            ],
            offset_secs: 0.0,
            synced: true,
            source: lumina_core::LyricsSource::SidecarFile,
            source_path: None,
        };
        let snapshot = PlayerSnapshot {
            position: 85.0,
            duration: 240.0,
            track_range_start: Some(60.0),
            track_range_end: Some(120.0),
            ..PlayerSnapshot::default()
        };
        // Absolute position 85s would match the 80s line; the track-relative
        // position 25s must match the 20s line.
        assert_eq!(active_lyric_index(Some(&lyrics), &snapshot), Some(1));
        assert_eq!(snapshot.display_duration(), 60.0);

        let earlier = PlayerSnapshot {
            position: 65.0,
            ..snapshot.clone()
        };
        assert_eq!(active_lyric_index(Some(&lyrics), &earlier), Some(0));

        let mut unsynced = lyrics.clone();
        unsynced.synced = false;
        assert_eq!(active_lyric_index(Some(&unsynced), &snapshot), None);
        assert_eq!(active_lyric_index(None, &snapshot), None);
    }

    #[test]
    fn ranged_audio_view_title_prefers_cue_track_title() {
        let ranged = PlayerSnapshot {
            title: "Track Two".into(),
            track_range_start: Some(60.0),
            track_range_end: Some(120.0),
            ..PlayerSnapshot::default()
        };
        assert_eq!(
            preferred_audio_view_title(&ranged, Some("Backing Album")),
            Some("Track Two".to_string())
        );
        let ranged_without_title = PlayerSnapshot {
            title: "   ".into(),
            ..ranged.clone()
        };
        assert_eq!(
            preferred_audio_view_title(&ranged_without_title, Some("Backing Album")),
            Some("Backing Album".to_string())
        );

        let ordinary = PlayerSnapshot {
            title: "Snapshot Title".into(),
            ..PlayerSnapshot::default()
        };
        assert_eq!(
            preferred_audio_view_title(&ordinary, Some("Tagged Title")),
            Some("Tagged Title".to_string())
        );
        assert_eq!(
            preferred_audio_view_title(&ordinary, None),
            Some("Snapshot Title".to_string())
        );
        assert_eq!(
            preferred_audio_view_title(&PlayerSnapshot::default(), None),
            None
        );
    }

    #[test]
    fn audio_channel_badges_are_localized_in_place() {
        let mono = AudioMetadata {
            format: "FLAC".into(),
            sample_rate: Some(96_000),
            bit_depth: Some(24),
            channels: Some(1),
            bitrate_kbps: Some(1411),
            ..AudioMetadata::default()
        };
        assert_eq!(
            localized_audio_badges(Locale::En, Some(&mono)),
            vec!["FLAC", "96kHz", "24-bit", "mono", "1411kbps"]
        );
        assert_eq!(
            localized_audio_badges(Locale::ZhCn, Some(&mono)),
            vec!["FLAC", "96kHz", "24-bit", "单声道", "1411kbps"]
        );

        let stereo = AudioMetadata {
            channels: Some(2),
            ..mono.clone()
        };
        assert_eq!(
            localized_audio_badges(Locale::En, Some(&stereo)),
            vec!["FLAC", "96kHz", "24-bit", "stereo", "1411kbps"]
        );
        assert_eq!(
            localized_audio_badges(Locale::ZhCn, Some(&stereo)),
            vec!["FLAC", "96kHz", "24-bit", "立体声", "1411kbps"]
        );

        let multichannel = AudioMetadata {
            channels: Some(6),
            ..mono
        };
        assert_eq!(
            localized_audio_badges(Locale::ZhCn, Some(&multichannel)),
            vec!["FLAC", "96kHz", "24-bit", "6ch", "1411kbps"]
        );
        assert!(localized_audio_badges(Locale::ZhCn, None).is_empty());
    }

    #[test]
    fn replaygain_badge_uses_localized_mode_label() {
        let snapshot = PlayerSnapshot {
            replaygain_mode: lumina_core::ReplayGainMode::Track,
            replaygain_preamp_db: 3.5,
            ..PlayerSnapshot::default()
        };
        assert_eq!(
            replaygain_badge(&snapshot, Locale::En),
            Some("RG Track (+3.5 dB)".to_string())
        );
        let zh = replaygain_badge(&snapshot, Locale::ZhCn).unwrap();
        assert!(zh.contains("单曲"), "{zh}");
        let album = PlayerSnapshot {
            replaygain_mode: lumina_core::ReplayGainMode::Album,
            ..PlayerSnapshot::default()
        };
        assert!(
            replaygain_badge(&album, Locale::ZhCn)
                .unwrap()
                .contains("专辑")
        );
        let off = PlayerSnapshot::default();
        assert_eq!(replaygain_badge(&off, Locale::En), None);
    }

    #[test]
    fn audio_view_tags_fall_back_to_stream_metadata_and_clear_when_absent() {
        let mut snapshot = PlayerSnapshot {
            metadata: Some(lumina_core::MediaMetadata {
                title: "Live Song".into(),
                artist: Some("Stream Artist".into()),
                album: Some("Stream Album".into()),
                ..lumina_core::MediaMetadata::default()
            }),
            ..PlayerSnapshot::default()
        };
        assert_eq!(
            resolved_audio_view_tags(&snapshot, None),
            (
                Some("Stream Artist".to_string()),
                Some("Stream Album".to_string())
            )
        );
        snapshot.metadata.as_mut().unwrap().artist = None;
        snapshot.metadata.as_mut().unwrap().album = Some("  ".into());
        assert_eq!(resolved_audio_view_tags(&snapshot, None), (None, None));
    }

    #[test]
    fn cached_artwork_uri_escapes_path_characters() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("lumina-artwork-uri-{}-{nonce}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cover = dir.join("cover #1 50%.png");
        std::fs::write(&cover, tiny_png()).unwrap();
        let uri = cached_artwork_file_uri(&cover).unwrap();
        assert!(uri.starts_with("file:///"), "{uri}");
        assert!(uri.ends_with("/cover%20%231%2050%25.png"), "{uri}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
