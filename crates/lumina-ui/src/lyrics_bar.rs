//! LRC live-offset tuning + online lyrics toolbar rendered inside the audio
//! view. Kept in its own module so `audio_view.rs` only delegates the whole
//! toolbar through a single helper call.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, FontWeight, ParentElement, SharedString, StatefulInteractiveElement, Styled,
    Window, div, hsla, px,
};
use lumina_core::Lyrics;

use crate::i18n::{self, Key, Locale};
use crate::theme::UiPalette;

/// Actions emitted by the lyrics toolbar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LyricsBarAction {
    Offset(f64),
    ResetOffset,
    Save,
    SavePlain,
    ClearPlain,
    FetchOnline,
}

/// Callback used by the audio view to route toolbar actions to `PlayerView`.
pub type LyricsBarCallback = Rc<dyn Fn(LyricsBarAction, &mut Window, &mut App)>;

/// Props for [`render_lyrics_bar`].
pub struct LyricsBarProps<'a> {
    pub lyrics: Option<&'a Lyrics>,
    pub is_fetching: bool,
    pub on_action: Option<LyricsBarCallback>,
    pub palette: UiPalette,
    pub locale: Locale,
}

/// Format the current offset pill (`0.0s`, `+0.5s`, `-0.5s`).
pub fn format_offset_label(offset_secs: f64) -> String {
    let offset = if offset_secs.is_finite() {
        offset_secs
    } else {
        0.0
    };
    if offset.abs() < 0.0005 {
        "0.0s".to_string()
    } else {
        format!("{offset:+.1}s")
    }
}

fn lyrics_button(
    id: &'static str,
    label: impl Into<SharedString>,
    active: bool,
    palette: UiPalette,
    on_action: Option<LyricsBarCallback>,
    action: LyricsBarAction,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(24.))
        .px(px(8.))
        .rounded_md()
        .border_1()
        .border_color(if active {
            palette.accent_border
        } else {
            hsla(0.0, 0.0, 1.0, 0.14)
        })
        .bg(if active {
            palette.accent_soft_bg
        } else {
            hsla(0.0, 0.0, 1.0, 0.06)
        })
        .text_size(px(10.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(if active {
            palette.accent
        } else {
            hsla(0.0, 0.0, 1.0, 0.82)
        })
        .cursor_pointer()
        .hover(move |style| style.bg(palette.accent_soft_bg))
        .child(label.into())
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            if let Some(callback) = &on_action {
                callback(action, window, cx);
            }
        })
}

/// Render the complete LRC offset + Save + Fetch Online Lyrics toolbar.
pub fn render_lyrics_bar(props: LyricsBarProps<'_>) -> AnyElement {
    let locale = props.locale;
    let palette = props.palette;
    let offset = props.lyrics.map(|lyrics| lyrics.offset_secs).unwrap_or(0.0);
    let on_action = props.on_action.clone();
    let pill = div()
        .id("lyrics-offset-pill")
        .flex()
        .items_center()
        .justify_center()
        .h(px(24.))
        .px(px(9.))
        .rounded_full()
        .bg(palette.accent_soft_bg)
        .border_1()
        .border_color(palette.accent_border)
        .text_size(px(10.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(palette.accent)
        .cursor_pointer()
        .child(format_offset_label(offset))
        .on_click({
            let on_action = on_action.clone();
            move |_, window, cx| {
                cx.stop_propagation();
                if let Some(callback) = &on_action {
                    callback(LyricsBarAction::ResetOffset, window, cx);
                }
            }
        });

    let fetch_label = if props.is_fetching {
        i18n::translate(locale, Key::FetchingLyrics)
    } else {
        i18n::translate(locale, Key::FetchOnlineLyrics)
    };

    let mut toolbar = div()
        .id("lyrics-toolbar")
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_center()
        .gap(px(4.));
    if show_offset_controls(props.lyrics) {
        toolbar = toolbar
            .child(
                div()
                    .text_size(px(10.))
                    .text_color(hsla(0.0, 0.0, 1.0, 0.55))
                    .child(i18n::translate(locale, Key::LyricsOffset)),
            )
            .child(lyrics_button(
                "lyrics-offset-down",
                i18n::translate(locale, Key::LyricsOffsetDownLabel),
                false,
                palette,
                on_action.clone(),
                LyricsBarAction::Offset(-0.5),
            ))
            .child(pill)
            .child(lyrics_button(
                "lyrics-offset-up",
                i18n::translate(locale, Key::LyricsOffsetUpLabel),
                false,
                palette,
                on_action.clone(),
                LyricsBarAction::Offset(0.5),
            ))
            .child(
                div()
                    .text_size(px(9.5))
                    .text_color(hsla(0.0, 0.0, 1.0, 0.45))
                    .child(i18n::translate(locale, Key::LyricsOffsetResetHint)),
            )
            .child(lyrics_button(
                "lyrics-save-offset",
                i18n::translate(locale, Key::Save),
                false,
                palette,
                on_action.clone(),
                LyricsBarAction::Save,
            ));
    }
    if show_unsynced_badge(props.lyrics) {
        toolbar = toolbar.child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .h(px(24.))
                .px(px(8.))
                .rounded_full()
                .border_1()
                .border_color(hsla(0.11, 0.85, 0.55, 0.45))
                .bg(hsla(0.11, 0.85, 0.5, 0.14))
                .text_size(px(10.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(hsla(0.11, 0.9, 0.72, 0.95))
                .child(i18n::translate(locale, Key::LyricsUnsynced)),
        );
    }
    if show_plain_cache_controls(props.lyrics) {
        let cached = plain_lyrics_cached(props.lyrics);
        let (id, label, action) = if cached {
            (
                "lyrics-clear-plain",
                i18n::translate(locale, Key::ClearPlainLyrics),
                LyricsBarAction::ClearPlain,
            )
        } else {
            (
                "lyrics-save-plain",
                i18n::translate(locale, Key::SavePlainLyrics),
                LyricsBarAction::SavePlain,
            )
        };
        toolbar = toolbar.child(lyrics_button(
            id,
            label,
            cached,
            palette,
            on_action.clone(),
            action,
        ));
    }
    toolbar
        .child(lyrics_button(
            "lyrics-fetch-online",
            fetch_label,
            props.is_fetching,
            palette,
            on_action,
            LyricsBarAction::FetchOnline,
        ))
        .into_any_element()
}

fn show_offset_controls(lyrics: Option<&Lyrics>) -> bool {
    lyrics.is_some_and(|lyrics| lyrics.synced)
}

fn show_unsynced_badge(lyrics: Option<&Lyrics>) -> bool {
    lyrics.is_some_and(|lyrics| !lyrics.synced)
}

fn show_plain_cache_controls(lyrics: Option<&Lyrics>) -> bool {
    lyrics.is_some_and(|lyrics| !lyrics.synced)
}

fn plain_lyrics_cached(lyrics: Option<&Lyrics>) -> bool {
    lyrics.is_some_and(|lyrics| {
        !lyrics.synced
            && lyrics
                .source_path
                .as_deref()
                .is_some_and(lumina_core::lyrics_online::is_plain_lyrics_cache_path)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offset_label_formats_signed_seconds() {
        assert_eq!(format_offset_label(0.0), "0.0s");
        assert_eq!(format_offset_label(-0.0), "0.0s");
        assert_eq!(format_offset_label(0.5), "+0.5s");
        assert_eq!(format_offset_label(-1.5), "-1.5s");
        assert_eq!(format_offset_label(f64::NAN), "0.0s");
    }

    #[test]
    fn offset_controls_require_synced_lyrics() {
        assert!(!show_offset_controls(None));
        let mut lyrics = Lyrics {
            lines: Vec::new(),
            offset_secs: 0.0,
            synced: false,
            source: lumina_core::LyricsSource::ManualFile,
            source_path: None,
        };
        assert!(!show_offset_controls(Some(&lyrics)));
        lyrics.synced = true;
        assert!(show_offset_controls(Some(&lyrics)));
    }

    #[test]
    fn unsynced_badge_shows_only_for_unsynced_lyrics() {
        let mut lyrics = Lyrics {
            lines: Vec::new(),
            offset_secs: 0.0,
            synced: false,
            source: lumina_core::LyricsSource::ManualFile,
            source_path: None,
        };
        assert!(!show_unsynced_badge(None));
        assert!(show_unsynced_badge(Some(&lyrics)));
        lyrics.synced = true;
        assert!(!show_unsynced_badge(Some(&lyrics)));
    }

    #[test]
    fn plain_cache_controls_show_for_unsynced_and_detect_cached_state() {
        assert!(!show_plain_cache_controls(None));
        let mut lyrics = Lyrics {
            lines: Vec::new(),
            offset_secs: 0.0,
            synced: false,
            source: lumina_core::LyricsSource::ManualFile,
            source_path: None,
        };
        assert!(show_plain_cache_controls(Some(&lyrics)));
        assert!(!plain_lyrics_cached(Some(&lyrics)));

        lyrics.source_path = Some(
            lumina_core::lyrics_online::plain_lyrics_cache_path_for_audio(std::path::Path::new(
                "/music/song.flac",
            )),
        );
        assert!(plain_lyrics_cached(Some(&lyrics)));
        // Sidecar `.lrc` files are never treated as saved plain lyrics.
        lyrics.source_path = Some(std::path::PathBuf::from("/music/song.lrc"));
        assert!(!plain_lyrics_cached(Some(&lyrics)));

        lyrics.synced = true;
        assert!(!show_plain_cache_controls(Some(&lyrics)));
        assert!(!plain_lyrics_cached(Some(&lyrics)));
    }
}
