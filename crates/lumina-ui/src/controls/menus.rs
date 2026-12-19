use std::time::Instant;

use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, StatefulInteractiveElement, Styled, Window, div, hsla, px,
};
use gpui_component::switch::Switch;
use gpui_kit_assets::IconName;
use lumina_core::{
    AspectRatio, AudioChannelMix, AudioEqPreset, AudioNormalization, BackendFeature,
    BookmarkExportFormat, DeinterlaceMode, EQ_BAND_FREQS, GaplessAudioMode, HwDecMode, MediaSource,
    PlaybackCapabilities, PlaybackStatus, PlayerSnapshot, ReplayGainMode, ScreenshotMode,
    SleepTimerAction, SleepTimerMode, StreamQuality, ToneMappingMode, VIDEO_PAN_STEP,
    VIDEO_ZOOM_STEP,
    backend::{AUDIO_DELAY_STEP_SECS, CROSSFADE_STEP_SECS},
    format_duration, format_speed,
};
// --- Video Crop, Export & Danmaku ---
use lumina_core::{ContactSheetGrid, DanmakuRegion, VideoCropMode};

use super::{BOOKMARK_COLOR, TEXT, TEXT_MUTED, chip_button, text_button};
use crate::capabilities;
use crate::i18n::{self, Key};
use crate::player::{MenuKind, PlayerView};
use crate::theme::{UiPalette, palette};

fn menu_header(title: &str) -> AnyElement {
    div()
        .px(px(12.))
        .pt(px(7.))
        .pb(px(3.))
        .text_size(px(10.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(TEXT_MUTED)
        .child(title.to_uppercase())
        .into_any_element()
}

fn menu_notice(locale: crate::i18n::Locale, key: Key) -> AnyElement {
    div()
        .px(px(12.))
        .py(px(6.))
        .text_size(px(11.))
        .text_color(TEXT_MUTED)
        .child(i18n::translate(locale, key))
        .into_any_element()
}

fn menu_row(
    id: impl Into<gpui::ElementId>,
    label: String,
    selected: bool,
    cx: &mut Context<PlayerView>,
    handler: impl Fn(&mut PlayerView, &mut Window, &mut Context<PlayerView>) + 'static,
    palette: UiPalette,
) -> AnyElement {
    div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .mx(px(4.))
        .px(px(8.))
        .py(px(6.))
        .rounded_md()
        .cursor_pointer()
        .text_size(px(12.5))
        .text_color(if selected { palette.accent } else { TEXT })
        .when(selected, |el| el.bg(palette.accent_soft_bg))
        .hover(|style| style.bg(hsla(0.0, 0.0, 1.0, 0.10)))
        .child(
            div()
                .w(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(14.))
                .child(if selected {
                    IconName::Check.into_any_element()
                } else {
                    div().into_any_element()
                }),
        )
        .child(div().flex_1().min_w(px(0.)).truncate().child(label))
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            cx.stop_propagation();
            handler(this, window, cx);
        }))
        .into_any_element()
}

/// Hardware decode modes offered by the HwDec menu in canonical order.
fn hwdec_menu_modes(snapshot: &PlayerSnapshot) -> Vec<HwDecMode> {
    snapshot.available_hwdec_modes()
}

fn small_pill(id: impl Into<gpui::ElementId>, label: &'static str) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(26.))
        .rounded_md()
        .bg(hsla(0.0, 0.0, 1.0, 0.10))
        .text_color(TEXT)
        .text_size(px(14.))
        .font_weight(FontWeight::BOLD)
        .cursor_pointer()
        .hover(|style| style.bg(hsla(0.0, 0.0, 1.0, 0.20)))
        .child(label)
}

fn eq_preset_label(locale: crate::i18n::Locale, preset: AudioEqPreset) -> &'static str {
    i18n::eq_preset_label(locale, preset)
}

const DANMAKU_MENU_HEADER: Key = Key::Danmaku;

/// Video processing features offered by the Video menu.
pub(crate) const VIDEO_PROCESSING_FEATURES: [BackendFeature; 2] =
    [BackendFeature::Deinterlace, BackendFeature::ToneMapping];
/// Shader/processing features offered by the Video menu.
pub(crate) const VIDEO_SHADER_FEATURES: [BackendFeature; 3] = [
    BackendFeature::Deband,
    BackendFeature::Interpolation,
    BackendFeature::GlslShaders,
];

/// Features from `features` that the active backend supports.
pub(crate) fn menu_supported_features(
    capabilities: &PlaybackCapabilities,
    features: &[BackendFeature],
) -> Vec<BackendFeature> {
    features
        .iter()
        .copied()
        .filter(|feature| capabilities::supports_feature_with_parity(capabilities, None, *feature))
        .collect()
}

/// Degrade explanation notices for unsupported menu features.
pub(crate) fn menu_missing_feature_notices(
    capabilities: &PlaybackCapabilities,
    features: &[BackendFeature],
) -> Vec<Key> {
    capabilities::degrade_keys_for_missing_features(capabilities, features)
}

fn sleep_timer_can_extend(mode: SleepTimerMode) -> bool {
    matches!(mode, SleepTimerMode::Duration { .. })
}

fn stream_quality_selector_visible(snapshot: &PlayerSnapshot) -> bool {
    matches!(snapshot.source, Some(MediaSource::Uri(_)))
        && snapshot.status != PlaybackStatus::Stopped
}

/// Render the currently open popup menu (speed / audio / subtitles), anchored
/// above the HUD.
pub fn render_menu(view: &PlayerView, cx: &mut Context<PlayerView>) -> Option<AnyElement> {
    let kind = view.open_menu?;
    let palette = palette(cx, &view.controller.config().appearance);
    let locale = view.locale;
    let snapshot = view.controller.snapshot().clone();
    let config = view.controller.config().clone();
    let delay_step = config.subtitles.delay_step;
    let supports = |feature: BackendFeature| {
        capabilities::supports_feature_with_parity(&snapshot.capabilities, None, feature)
    };

    let mut rows: Vec<AnyElement> = Vec::new();
    match kind {
        MenuKind::Speed => {
            rows.push(menu_header(i18n::translate(locale, Key::PlaybackSpeed)));
            for (index, preset) in capabilities::speed_presets_for(&snapshot.capabilities)
                .into_iter()
                .enumerate()
            {
                let selected = (snapshot.speed - preset).abs() < 0.005;
                rows.push(menu_row(
                    ("speed-option", index),
                    format_speed(preset),
                    selected,
                    cx,
                    move |this, _window, cx| {
                        this.open_menu = None;
                        let events = this.controller.set_speed(preset);
                        this.apply_and_show(events, cx);
                    },
                    palette,
                ));
            }
        }
        MenuKind::Audio => {
            if supports(BackendFeature::AudioTrackSelection) {
                rows.push(menu_header(i18n::translate(locale, Key::AudioTrack)));
                let selected_off = snapshot.active_audio_track.is_none();
                rows.push(menu_row(
                    "audio-off",
                    i18n::translate(locale, Key::Off).to_string(),
                    selected_off,
                    cx,
                    |this, _window, cx| {
                        this.open_menu = None;
                        let events = this.controller.set_audio_track(None);
                        this.apply_and_show(events, cx);
                    },
                    palette,
                ));
                for (index, track) in snapshot.audio_tracks.iter().enumerate() {
                    let id = track.id;
                    let label = locale.fmt(
                        Key::TrackNumberPrefix,
                        &[&track.id.to_string(), &i18n::track_label(locale, track)],
                    );
                    let selected = snapshot.active_audio_track == Some(id);
                    rows.push(menu_row(
                        ("audio-track", index),
                        label,
                        selected,
                        cx,
                        move |this, _window, cx| {
                            this.open_menu = None;
                            let events = this.controller.set_audio_track(Some(id));
                            this.apply_and_show(events, cx);
                        },
                        palette,
                    ));
                }
            }

            if supports(BackendFeature::AudioDevices) {
                rows.push(
                    div()
                        .px(px(12.))
                        .pt(px(7.))
                        .pb(px(3.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(10.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(TEXT_MUTED)
                                .child(
                                    i18n::translate(locale, Key::AudioOutputDevice).to_uppercase(),
                                ),
                        )
                        .child(
                            chip_button(
                                "audio-devices-refresh",
                                i18n::translate(locale, Key::Refresh),
                                false,
                                palette,
                            )
                            .h(px(20.))
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.refresh_audio_devices();
                                this.apply_and_show(events, cx);
                            })),
                        )
                        .into_any_element(),
                );
                if snapshot.audio_devices.is_empty() {
                    let selected = snapshot.active_audio_device.is_empty()
                        || snapshot.active_audio_device == "auto";
                    rows.push(menu_row(
                        "audio-device-auto",
                        i18n::translate(locale, Key::AudioDeviceAuto).to_string(),
                        selected,
                        cx,
                        |this, _window, cx| {
                            let events = this.controller.set_audio_device("auto");
                            this.apply_and_show(events, cx);
                        },
                        palette,
                    ));
                } else {
                    for (index, device) in snapshot.audio_devices.iter().enumerate() {
                        let device_name = device.name.clone();
                        let label = if device.name == "auto" {
                            i18n::translate(locale, Key::AudioDeviceAuto).to_string()
                        } else if device.description.trim().is_empty() {
                            device.name.clone()
                        } else {
                            device.description.clone()
                        };
                        let selected = snapshot.active_audio_device == device.name
                            || (snapshot.active_audio_device.is_empty() && device.name == "auto");
                        rows.push(menu_row(
                            ("audio-device", index),
                            label,
                            selected,
                            cx,
                            move |this, _window, cx| {
                                let events = this.controller.set_audio_device(device_name.clone());
                                this.apply_and_show(events, cx);
                            },
                            palette,
                        ));
                    }
                }
            }

            if supports(BackendFeature::AudioNormalization) {
                rows.push(menu_header(i18n::translate(
                    locale,
                    Key::AudioNormalization,
                )));
                let norm_chips = AudioNormalization::ALL
                    .into_iter()
                    .enumerate()
                    .map(|(index, mode)| {
                        let selected = snapshot.audio_normalization == mode;
                        chip_button(
                            ("audio-norm", index),
                            i18n::audio_norm_label(locale, mode),
                            selected,
                            palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.set_audio_normalization(mode);
                            this.apply_and_show(events, cx);
                        }))
                    })
                    .collect::<Vec<_>>();
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .pb(px(4.))
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(4.))
                        .children(norm_chips)
                        .into_any_element(),
                );
            }

            if supports(BackendFeature::AudioDelay) {
                rows.push(menu_header(i18n::translate(locale, Key::AudioDelay)));
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .py(px(6.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.))
                        .rounded_md()
                        .bg(hsla(0.0, 0.0, 1.0, 0.06))
                        .text_size(px(12.))
                        .text_color(TEXT)
                        .child(
                            div()
                                .flex_1()
                                .child(i18n::translate(locale, Key::AudioDelay)),
                        )
                        .child(small_pill("audio-delay-minus", "−").on_click(cx.listener(
                            |this, _, _, cx| {
                                cx.stop_propagation();
                                let events =
                                    this.controller.adjust_audio_delay(-AUDIO_DELAY_STEP_SECS);
                                this.apply_and_show(events, cx);
                            },
                        )))
                        .child(
                            div()
                                .w(px(46.))
                                .flex()
                                .justify_center()
                                .text_size(px(11.5))
                                .text_color(palette.accent)
                                .child(format!("{:+.2}s", snapshot.audio_delay)),
                        )
                        .child(small_pill("audio-delay-plus", "+").on_click(cx.listener(
                            |this, _, _, cx| {
                                cx.stop_propagation();
                                let events =
                                    this.controller.adjust_audio_delay(AUDIO_DELAY_STEP_SECS);
                                this.apply_and_show(events, cx);
                            },
                        )))
                        .child(
                            text_button(
                                "audio-delay-reset",
                                i18n::translate(locale, Key::Reset).into(),
                                false,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.reset_audio_delay();
                                this.apply_and_show(events, cx);
                            })),
                        )
                        .into_any_element(),
                );
            }

            if supports(BackendFeature::AudioEqualizer) {
                rows.push(menu_header(i18n::translate(locale, Key::AudioEqualizer)));
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .py(px(4.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .text_size(px(12.))
                        .text_color(TEXT)
                        .child(div().flex_1().child(i18n::translate(locale, Key::Enable)))
                        .child(
                            Switch::new("audio-eq-enable")
                                .checked(snapshot.audio_eq.enabled)
                                .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                    cx.stop_propagation();
                                    let mut eq = this.controller.snapshot().audio_eq;
                                    if eq.enabled == *checked {
                                        return;
                                    }
                                    eq.enabled = *checked;
                                    let events = this.controller.set_audio_equalizer(eq);
                                    this.apply_and_show(events, cx);
                                })),
                        )
                        .into_any_element(),
                );
                let preset_chips = AudioEqPreset::ALL
                    .iter()
                    .copied()
                    .enumerate()
                    .map(|(index, preset)| {
                        let selected = snapshot.audio_eq.preset == preset;
                        chip_button(
                            ("audio-eq-preset", index),
                            eq_preset_label(locale, preset),
                            selected,
                            palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.set_audio_eq_preset(preset);
                            this.apply_and_show(events, cx);
                        }))
                    })
                    .collect::<Vec<_>>();
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .pb(px(4.))
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(4.))
                        .children(preset_chips)
                        .into_any_element(),
                );
                for (band, freq) in EQ_BAND_FREQS.iter().copied().enumerate() {
                    let gain = snapshot.audio_eq.bands[band];
                    rows.push(
                        div()
                            .mx(px(4.))
                            .px(px(8.))
                            .py(px(3.))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.))
                            .rounded_md()
                            .text_size(px(11.5))
                            .text_color(TEXT)
                            .child(div().flex_1().child(
                                locale.fmt(Key::AudioDelayUnit, &[&(freq as u32).to_string()]),
                            ))
                            .child(small_pill(("audio-eq-band-minus", band), "−").on_click(
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    let events = this.controller.adjust_audio_eq_band(band, -1.0);
                                    this.apply_and_show(events, cx);
                                }),
                            ))
                            .child(
                                div()
                                    .w(px(52.))
                                    .flex()
                                    .justify_center()
                                    .text_color(palette.accent)
                                    .child(format!("{gain:+.1} dB")),
                            )
                            .child(small_pill(("audio-eq-band-plus", band), "+").on_click(
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    let events = this.controller.adjust_audio_eq_band(band, 1.0);
                                    this.apply_and_show(events, cx);
                                }),
                            ))
                            .into_any_element(),
                    );
                }
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .py(px(2.))
                        .flex()
                        .flex_row()
                        .justify_end()
                        .child(
                            text_button(
                                "audio-eq-reset",
                                i18n::translate(locale, Key::ResetEqualizer).into(),
                                false,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.reset_audio_equalizer();
                                this.apply_and_show(events, cx);
                            })),
                        )
                        .into_any_element(),
                );

                // --- Audiophile Engine: custom EQ presets + ReplayGain + gapless + channel mix + crossfade ---
                rows.push(menu_header(i18n::translate(locale, Key::CustomEqPresets)));
                if config.audio.eq_presets.is_empty() {
                    rows.push(
                        div()
                            .px(px(12.))
                            .py(px(4.))
                            .text_size(px(11.))
                            .text_color(TEXT_MUTED)
                            .child(i18n::translate(locale, Key::NoCustomEqPresets))
                            .into_any_element(),
                    );
                } else {
                    for (index, preset) in config.audio.eq_presets.iter().enumerate() {
                        let apply_name = preset.name.clone();
                        let delete_name = preset.name.clone();
                        rows.push(
                            div()
                                .id(("audio-eq-custom-preset", index))
                                .mx(px(4.))
                                .px(px(8.))
                                .py(px(3.))
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(5.))
                                .rounded_md()
                                .text_size(px(11.5))
                                .text_color(TEXT)
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .truncate()
                                        .child(preset.name.clone()),
                                )
                                .child(
                                    chip_button(
                                        ("audio-eq-custom-apply", index),
                                        i18n::translate(locale, Key::ShaderPresetApply),
                                        false,
                                        palette,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            let events =
                                                this.controller.apply_custom_eq_preset(&apply_name);
                                            this.apply_and_show(events, cx);
                                        },
                                    )),
                                )
                                .child(
                                    chip_button(
                                        ("audio-eq-custom-delete", index),
                                        i18n::translate(locale, Key::ShaderPresetDelete),
                                        false,
                                        palette,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            let events = this
                                                .controller
                                                .delete_custom_eq_preset(&delete_name);
                                            this.apply_and_show(events, cx);
                                        },
                                    )),
                                )
                                .into_any_element(),
                        );
                    }
                }
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .py(px(2.))
                        .flex()
                        .flex_row()
                        .justify_end()
                        .child(
                            text_button(
                                "audio-eq-save-preset",
                                i18n::translate(locale, Key::SaveEqPreset).into(),
                                false,
                                palette,
                            )
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.open_menu = None;
                                    this.open_save_eq_preset_modal(window, cx);
                                },
                            )),
                        )
                        .into_any_element(),
                );
            }

            if supports(BackendFeature::ReplayGain) {
                rows.push(menu_header(i18n::translate(locale, Key::ReplayGain)));
                let replaygain_chips = ReplayGainMode::ALL
                    .into_iter()
                    .enumerate()
                    .map(|(index, mode)| {
                        let selected = snapshot.replaygain_mode == mode;
                        chip_button(
                            ("audio-replaygain", index),
                            i18n::replaygain_label(locale, mode),
                            selected,
                            palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.set_replaygain_mode(mode);
                            this.apply_and_show(events, cx);
                        }))
                    })
                    .collect::<Vec<_>>();
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .pb(px(4.))
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(4.))
                        .children(replaygain_chips)
                        .into_any_element(),
                );
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .py(px(4.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.))
                        .rounded_md()
                        .bg(hsla(0.0, 0.0, 1.0, 0.06))
                        .text_size(px(11.5))
                        .text_color(TEXT)
                        .child(
                            div()
                                .flex_1()
                                .child(i18n::translate(locale, Key::ReplayGainPreamp)),
                        )
                        .child(
                            small_pill("audio-replaygain-minus", "−").on_click(cx.listener(
                                |this, _, _, cx| {
                                    cx.stop_propagation();
                                    let target =
                                        this.controller.snapshot().replaygain_preamp_db - 1.0;
                                    let events = this.controller.set_replaygain_preamp(target);
                                    this.apply_and_show(events, cx);
                                },
                            )),
                        )
                        .child(
                            div()
                                .w(px(58.))
                                .flex()
                                .justify_center()
                                .text_color(palette.accent)
                                .child(format!("{:+.1} dB", snapshot.replaygain_preamp_db)),
                        )
                        .child(
                            small_pill("audio-replaygain-plus", "+").on_click(cx.listener(
                                |this, _, _, cx| {
                                    cx.stop_propagation();
                                    let target =
                                        this.controller.snapshot().replaygain_preamp_db + 1.0;
                                    let events = this.controller.set_replaygain_preamp(target);
                                    this.apply_and_show(events, cx);
                                },
                            )),
                        )
                        .into_any_element(),
                );
            }

            if supports(BackendFeature::GaplessAudio) {
                rows.push(menu_header(i18n::translate(locale, Key::GaplessAudio)));
                let gapless_chips = GaplessAudioMode::ALL
                    .into_iter()
                    .enumerate()
                    .map(|(index, mode)| {
                        let selected = snapshot.gapless_audio_mode == mode;
                        chip_button(
                            ("audio-gapless", index),
                            i18n::gapless_label(locale, mode),
                            selected,
                            palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.set_gapless_audio(mode);
                            this.apply_and_show(events, cx);
                        }))
                    })
                    .collect::<Vec<_>>();
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .pb(px(4.))
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(4.))
                        .children(gapless_chips)
                        .into_any_element(),
                );
            }

            if supports(BackendFeature::AudioChannelMix) {
                rows.push(menu_header(i18n::translate(locale, Key::AudioChannelMix)));
                let channel_mix_chips = AudioChannelMix::ALL
                    .into_iter()
                    .enumerate()
                    .map(|(index, mix)| {
                        let selected = snapshot.audio_channel_mix == mix;
                        chip_button(
                            ("audio-channel-mix", index),
                            i18n::channel_mix_label(locale, mix),
                            selected,
                            palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.set_audio_channel_mix(mix);
                            this.apply_and_show(events, cx);
                        }))
                    })
                    .collect::<Vec<_>>();
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .pb(px(4.))
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(4.))
                        .children(channel_mix_chips)
                        .into_any_element(),
                );
            }

            if supports(BackendFeature::CrossfadeGain) {
                rows.push(menu_header(i18n::translate(locale, Key::AudioCrossfade)));
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .py(px(4.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.))
                        .rounded_md()
                        .bg(hsla(0.0, 0.0, 1.0, 0.06))
                        .text_size(px(11.5))
                        .text_color(TEXT)
                        .child(
                            div()
                                .flex_1()
                                .child(i18n::translate(locale, Key::AudioCrossfade)),
                        )
                        .child(
                            small_pill("audio-crossfade-minus", "−").on_click(cx.listener(
                                |this, _, _, cx| {
                                    cx.stop_propagation();
                                    let target = this.controller.config().audio.crossfade_secs
                                        - CROSSFADE_STEP_SECS;
                                    let events = this.controller.set_crossfade_secs(target);
                                    this.apply_and_show(events, cx);
                                },
                            )),
                        )
                        .child(
                            div()
                                .w(px(46.))
                                .flex()
                                .justify_center()
                                .text_color(palette.accent)
                                .child(format!("{:.1}s", config.audio.crossfade_secs)),
                        )
                        .child(
                            small_pill("audio-crossfade-plus", "+").on_click(cx.listener(
                                |this, _, _, cx| {
                                    cx.stop_propagation();
                                    let target = this.controller.config().audio.crossfade_secs
                                        + CROSSFADE_STEP_SECS;
                                    let events = this.controller.set_crossfade_secs(target);
                                    this.apply_and_show(events, cx);
                                },
                            )),
                        )
                        .into_any_element(),
                );
            }
        }
        MenuKind::Subtitles => {
            if supports(BackendFeature::SubtitleVisibility) {
                rows.push(menu_row(
                    "sub-visibility",
                    i18n::translate(
                        locale,
                        if snapshot.subtitle_visible {
                            Key::HideSubtitles
                        } else {
                            Key::ShowSubtitles
                        },
                    )
                    .to_string(),
                    snapshot.subtitle_visible,
                    cx,
                    |this, _window, cx| {
                        let events = this.controller.toggle_subtitle_visibility();
                        this.apply_and_show(events, cx);
                    },
                    palette,
                ));
            }
            if supports(BackendFeature::SubtitleCueSeek) {
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .py(px(3.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.))
                        .child(
                            text_button(
                                "sub-seek-prev",
                                i18n::translate(locale, Key::PrevSubtitleCue).into(),
                                false,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.seek_prev_subtitle();
                                this.apply_and_show(events, cx);
                            })),
                        )
                        .child(
                            text_button(
                                "sub-seek-next",
                                i18n::translate(locale, Key::NextSubtitleCue).into(),
                                false,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.seek_next_subtitle();
                                this.apply_and_show(events, cx);
                            })),
                        )
                        .into_any_element(),
                );
            }
            let primary = snapshot.active_subtitle_track;
            let secondary = snapshot.active_secondary_subtitle_track;
            if supports(BackendFeature::SubtitleTrackSelection) {
                rows.push(menu_header(i18n::translate(locale, Key::PrimarySubtitle)));
                rows.push(menu_row(
                    "sub-off",
                    i18n::translate(locale, Key::Off).to_string(),
                    primary.is_none(),
                    cx,
                    |this, _window, cx| {
                        let events = this.controller.set_subtitle_track(None);
                        this.apply_and_show(events, cx);
                    },
                    palette,
                ));
                for (index, track) in snapshot.subtitle_tracks.iter().enumerate() {
                    let id = track.id;
                    let label = locale.fmt(
                        Key::TrackNumberPrefix,
                        &[&track.id.to_string(), &i18n::track_label(locale, track)],
                    );
                    rows.push(menu_row(
                        ("sub-track", index),
                        label,
                        primary == Some(id),
                        cx,
                        move |this, _window, cx| {
                            let events = this.controller.set_subtitle_track(Some(id));
                            this.apply_and_show(events, cx);
                        },
                        palette,
                    ));
                }
            }

            if supports(BackendFeature::SecondarySubtitle) {
                rows.push(menu_header(i18n::translate(locale, Key::SecondarySubtitle)));
                rows.push(menu_row(
                    "sub2-off",
                    i18n::translate(locale, Key::Off).to_string(),
                    secondary.is_none(),
                    cx,
                    |this, _window, cx| {
                        let events = this.controller.set_secondary_subtitle_track(None);
                        this.apply_and_show(events, cx);
                    },
                    palette,
                ));
                for (index, track) in snapshot
                    .subtitle_tracks
                    .iter()
                    .enumerate()
                    .filter(|(_, track)| Some(track.id) != primary)
                {
                    let id = track.id;
                    let label = locale.fmt(
                        Key::TrackNumberPrefix,
                        &[&track.id.to_string(), &i18n::track_label(locale, track)],
                    );
                    rows.push(menu_row(
                        ("sub2-track", index),
                        label,
                        secondary == Some(id),
                        cx,
                        move |this, _window, cx| {
                            let events = this.controller.set_secondary_subtitle_track(Some(id));
                            this.apply_and_show(events, cx);
                        },
                        palette,
                    ));
                }
            }

            // Subtitle delay adjustment row.
            if supports(BackendFeature::SubtitleDelay) {
                rows.push(
                    div()
                        .mx(px(4.))
                        .mt(px(4.))
                        .px(px(8.))
                        .py(px(6.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .rounded_md()
                        .bg(hsla(0.0, 0.0, 1.0, 0.06))
                        .text_size(px(12.))
                        .text_color(TEXT)
                        .child(
                            div()
                                .flex_1()
                                .child(i18n::translate(locale, Key::SubtitleDelay)),
                        )
                        .child(small_pill("sub-delay-minus", "−").on_click(cx.listener(
                            move |this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.adjust_subtitle_delay(-delay_step);
                                this.apply_and_show(events, cx);
                            },
                        )))
                        .child(
                            div()
                                .w(px(48.))
                                .flex()
                                .justify_center()
                                .text_size(px(12.))
                                .text_color(palette.accent)
                                .child(format!("{:+.1}s", snapshot.subtitle_delay)),
                        )
                        .child(small_pill("sub-delay-plus", "+").on_click(cx.listener(
                            move |this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.adjust_subtitle_delay(delay_step);
                                this.apply_and_show(events, cx);
                            },
                        )))
                        .into_any_element(),
                );
            }

            // Live subtitle scale row.
            if supports(BackendFeature::SubtitleStyle) {
                rows.push(
                    div()
                        .mx(px(4.))
                        .mt(px(2.))
                        .px(px(8.))
                        .py(px(5.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(5.))
                        .rounded_md()
                        .bg(hsla(0.0, 0.0, 1.0, 0.06))
                        .text_size(px(11.5))
                        .text_color(TEXT)
                        .child(
                            div()
                                .flex_1()
                                .child(i18n::translate(locale, Key::SubtitleScale)),
                        )
                        .child(small_pill("sub-scale-minus", "−").on_click(cx.listener(
                            |this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.adjust_subtitle_scale(-0.1);
                                this.apply_and_show(events, cx);
                            },
                        )))
                        .child(
                            div()
                                .w(px(40.))
                                .flex()
                                .justify_center()
                                .text_color(palette.accent)
                                .child(format!("{:.0}%", snapshot.subtitle_scale * 100.0)),
                        )
                        .child(small_pill("sub-scale-plus", "+").on_click(cx.listener(
                            |this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.adjust_subtitle_scale(0.1);
                                this.apply_and_show(events, cx);
                            },
                        )))
                        .child(
                            chip_button(
                                "sub-scale-reset",
                                i18n::translate(locale, Key::Reset),
                                (snapshot.subtitle_scale - 1.0).abs() > 0.01,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.reset_subtitle_scale();
                                this.apply_and_show(events, cx);
                            })),
                        )
                        .into_any_element(),
                );

                // Live subtitle vertical position row.
                rows.push(
                    div()
                        .mx(px(4.))
                        .mt(px(2.))
                        .px(px(8.))
                        .py(px(5.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(5.))
                        .rounded_md()
                        .bg(hsla(0.0, 0.0, 1.0, 0.06))
                        .text_size(px(11.5))
                        .text_color(TEXT)
                        .child(
                            div()
                                .flex_1()
                                .child(i18n::translate(locale, Key::SubtitlePosition)),
                        )
                        .child(small_pill("sub-pos-up", "↑").on_click(cx.listener(
                            |this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.adjust_subtitle_pos(-5);
                                this.apply_and_show(events, cx);
                            },
                        )))
                        .child(
                            div()
                                .w(px(40.))
                                .flex()
                                .justify_center()
                                .text_color(palette.accent)
                                .child(format!("{}%", snapshot.subtitle_pos)),
                        )
                        .child(small_pill("sub-pos-down", "↓").on_click(cx.listener(
                            |this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.adjust_subtitle_pos(5);
                                this.apply_and_show(events, cx);
                            },
                        )))
                        .child(
                            chip_button(
                                "sub-pos-reset",
                                i18n::translate(locale, Key::Reset),
                                snapshot.subtitle_pos != 100,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.reset_subtitle_pos();
                                this.apply_and_show(events, cx);
                            })),
                        )
                        .into_any_element(),
                );
            }

            // Load external subtitle file.
            if supports(BackendFeature::ExternalSubtitles) {
                rows.push(menu_row(
                    "sub-load-external",
                    i18n::translate(locale, Key::LoadExternalSubtitle).to_string(),
                    false,
                    cx,
                    |this, _window, cx| {
                        this.open_menu = None;
                        this.load_subtitle_dialog(cx);
                    },
                    palette,
                ));
            }
            // --- Subtitle Study Tools ---
            if supports(BackendFeature::SubtitleCodepage) {
                rows.push(menu_header(i18n::translate(locale, Key::SubtitleEncoding)));
                let current_codepage = lumina_core::normalize_codepage(&config.subtitles.codepage);
                for (index, (_, value)) in lumina_core::SUBTITLE_CODEPAGE_OPTIONS
                    .iter()
                    .copied()
                    .enumerate()
                {
                    rows.push(menu_row(
                        ("sub-codepage-option", index),
                        i18n::subtitle_codepage_label(locale, value),
                        current_codepage == value,
                        cx,
                        move |this, _window, cx| {
                            let events = this.controller.set_subtitle_codepage(value);
                            this.apply_and_show(events, cx);
                        },
                        palette,
                    ));
                }
            }
            if supports(BackendFeature::SubtitleDelay) && view.controller.can_save_subtitle_delay()
            {
                let label = locale.fmt(
                    Key::SaveDelayToSrt,
                    &[&format!("{:+.1}s", snapshot.subtitle_delay)],
                );
                rows.push(menu_row(
                    "sub-save-delay",
                    label,
                    false,
                    cx,
                    |this, _window, cx| {
                        this.open_menu = None;
                        let events = this.controller.save_subtitle_delay_to_file();
                        this.apply_and_show(events, cx);
                    },
                    palette,
                ));
            }
            if capabilities::online_subtitle_search_available_with(&snapshot.capabilities) {
                rows.push(menu_row(
                    "sub-online-search",
                    i18n::translate(locale, Key::OnlineSubtitleSearch).to_string(),
                    false,
                    cx,
                    |this, _window, cx| {
                        this.open_menu = None;
                        this.pending_subtitle_search_modal = true;
                        cx.notify();
                    },
                    palette,
                ));
            }
            rows.push(menu_row(
                "sub-open-transcript",
                i18n::translate(locale, Key::OpenTranscriptSidebar).to_string(),
                view.sidebar_tab == crate::sidebar::SidebarTab::Transcript,
                cx,
                |this, window, cx| {
                    this.open_menu = None;
                    this.sidebar_visible = true;
                    this.set_sidebar_tab(crate::sidebar::SidebarTab::Transcript, window, cx);
                },
                palette,
            ));

            // --- Video Crop, Export & Danmaku ---
            rows.push(menu_header(i18n::translate(locale, DANMAKU_MENU_HEADER)));
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .py(px(4.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(12.))
                    .text_color(TEXT)
                    .child(
                        div()
                            .flex_1()
                            .child(i18n::translate(locale, Key::DanmakuEnable)),
                    )
                    .child(
                        Switch::new("danmaku-enable-submenu")
                            .checked(config.danmaku.enabled)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                cx.stop_propagation();
                                if this.controller.config().danmaku.enabled == *checked {
                                    return;
                                }
                                let events = this.controller.set_danmaku_enabled(*checked);
                                this.apply_and_show(events, cx);
                                this.refresh_danmaku_after_settings(*checked, cx);
                            })),
                    )
                    .into_any_element(),
            );
            rows.push(menu_row(
                "danmaku-load-file",
                i18n::translate(locale, Key::LoadDanmaku).to_string(),
                false,
                cx,
                |this, _window, cx| {
                    this.open_menu = None;
                    this.load_danmaku_dialog(cx);
                },
                palette,
            ));
            let danmaku_region_chips = DanmakuRegion::ALL
                .iter()
                .copied()
                .enumerate()
                .map(|(index, region)| {
                    let active = config.danmaku.region == region;
                    chip_button(
                        ("danmaku-region", index),
                        i18n::danmaku_region_label(locale, region),
                        active,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        let mut next = this.controller.config().danmaku.clone();
                        next.region = region;
                        let events = this.controller.update_danmaku_config(next);
                        this.apply_and_show(events, cx);
                    }))
                })
                .collect::<Vec<_>>();
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .pb(px(4.))
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(4.))
                    .children(danmaku_region_chips)
                    .into_any_element(),
            );
        }
        MenuKind::Chapters => {
            rows.push(menu_header(i18n::translate(locale, Key::Chapters)));
            if !supports(BackendFeature::Chapters) {
                rows.push(menu_notice(locale, Key::CapabilityBackendUnsupported));
            } else {
                let current = snapshot.active_chapter_index();
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .py(px(4.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            text_button(
                                "chapters-prev",
                                i18n::translate(locale, Key::Prev).into(),
                                false,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.previous_chapter();
                                this.apply_and_show(events, cx);
                            })),
                        )
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .justify_center()
                                .text_size(px(11.5))
                                .text_color(TEXT_MUTED)
                                .child(match current {
                                    Some(index) => locale.fmt(
                                        Key::ChapterPosition,
                                        &[
                                            &(index + 1).to_string(),
                                            &snapshot.chapters.len().to_string(),
                                        ],
                                    ),
                                    None => locale.fmt(
                                        Key::ChapterUnknownPosition,
                                        &[&snapshot.chapters.len().to_string()],
                                    ),
                                }),
                        )
                        .child(
                            text_button(
                                "chapters-next",
                                i18n::translate(locale, Key::Next).into(),
                                false,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.next_chapter();
                                this.apply_and_show(events, cx);
                            })),
                        )
                        .into_any_element(),
                );
                if snapshot.chapters.is_empty() {
                    rows.push(
                        div()
                            .px(px(12.))
                            .py(px(8.))
                            .text_size(px(12.))
                            .text_color(TEXT_MUTED)
                            .child(i18n::translate(locale, Key::NoChapters))
                            .into_any_element(),
                    );
                }
                for (index, chapter) in snapshot.chapters.iter().enumerate() {
                    let title = chapter.title.trim();
                    let label = if title.is_empty() {
                        format_duration(chapter.start_secs)
                    } else {
                        format!("{} · {}", format_duration(chapter.start_secs), title)
                    };
                    rows.push(menu_row(
                        ("chapter-option", index),
                        label,
                        current == Some(index),
                        cx,
                        move |this, _window, cx| {
                            this.open_menu = None;
                            let events = this.controller.jump_to_chapter(index);
                            this.apply_and_show(events, cx);
                        },
                        palette,
                    ));
                }
            }
        }
        MenuKind::Bookmarks => {
            rows.push(menu_header(i18n::translate(locale, Key::Bookmarks)));
            let add_shortcut =
                crate::keymap::display_chord_for(view.controller.config(), "add_bookmark")
                    .unwrap_or_else(|| crate::keymap::display_chord("ctrl-d"));
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(4.))
                    .py(px(2.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        text_button(
                            "bookmarks-add",
                            i18n::translate(locale, Key::AddBookmarkAtCurrent).into(),
                            false,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.add_bookmark(None);
                            this.apply_and_show(events, cx);
                        })),
                    )
                    .child(
                        div()
                            .ml_auto()
                            .pr(px(6.))
                            .text_size(px(10.))
                            .text_color(TEXT_MUTED)
                            .child(add_shortcut),
                    )
                    .into_any_element(),
            );
            // --- Subtitle Study Tools ---
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(4.))
                    .py(px(2.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .child(
                        text_button(
                            "bookmarks-add-segment",
                            i18n::translate(locale, Key::AddSegmentBookmark).into(),
                            false,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.add_segment_bookmark(None);
                            this.apply_and_show(events, cx);
                        })),
                    )
                    .into_any_element(),
            );
            rows.push(menu_header(i18n::translate(locale, Key::ExportBookmarks)));
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .pb(px(4.))
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(5.))
                    .children(BookmarkExportFormat::ALL.into_iter().map(|format| {
                        chip_button(
                            ("bookmarks-export", format as usize),
                            i18n::bookmark_export_label(locale, format),
                            false,
                            palette,
                        )
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.export_bookmarks_dialog(format, cx);
                            },
                        ))
                    }))
                    .into_any_element(),
            );
            if snapshot.bookmarks.is_empty() {
                rows.push(
                    div()
                        .px(px(12.))
                        .py(px(8.))
                        .text_size(px(12.))
                        .text_color(TEXT_MUTED)
                        .child(i18n::translate(locale, Key::NoBookmarks))
                        .into_any_element(),
                );
            } else {
                for (index, bookmark) in snapshot.bookmarks.iter().enumerate() {
                    let id = bookmark.id;
                    let position = bookmark.position_secs;
                    // --- Subtitle Study Tools ---
                    let end_secs = bookmark.end_secs;
                    let time_label = match end_secs {
                        Some(end) => {
                            format!("[{} - {}]", format_duration(position), format_duration(end))
                        }
                        None => format_duration(position),
                    };
                    let label = if bookmark.label.trim().is_empty() {
                        locale.fmt(Key::BookmarkAt, &[&format_duration(position)])
                    } else {
                        bookmark.label.clone()
                    };
                    let rename_label = bookmark.label.clone();
                    let edit_note = bookmark.note.clone();
                    rows.push(
                        div()
                            .id(("bookmark-row", index))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.))
                            .mx(px(4.))
                            .px(px(8.))
                            .py(px(5.))
                            .rounded_md()
                            .cursor_pointer()
                            .hover(|style| style.bg(hsla(0.0, 0.0, 1.0, 0.10)))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                cx.stop_propagation();
                                this.open_menu = None;
                                let events = this.controller.jump_to_bookmark(id);
                                this.apply_and_show(events, cx);
                            }))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .px(px(6.))
                                    .py(px(1.))
                                    .rounded_md()
                                    .bg(hsla(0.11, 0.9, 0.55, 0.18))
                                    .text_size(px(10.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(BOOKMARK_COLOR)
                                    .child(time_label),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(TEXT)
                                    .child(label),
                            )
                            // --- Subtitle Study Tools ---
                            .when(
                                end_secs.is_some() && supports(BackendFeature::AbLoop),
                                |el| {
                                    el.child(
                                        div()
                                            .id(("bookmark-load-ab", index))
                                            .flex_shrink_0()
                                            .px(px(5.))
                                            .py(px(2.))
                                            .rounded_md()
                                            .bg(hsla(0.0, 0.0, 1.0, 0.10))
                                            .text_size(px(9.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(TEXT)
                                            .cursor_pointer()
                                            .hover(|style| style.bg(hsla(0.0, 0.0, 1.0, 0.18)))
                                            .child(i18n::translate(locale, Key::LoadAsAbLoop))
                                            .on_click(cx.listener(
                                                move |this, _: &ClickEvent, _window, cx| {
                                                    cx.stop_propagation();
                                                    this.open_menu = None;
                                                    let events = this
                                                        .controller
                                                        .load_segment_bookmark_as_ab_loop(id);
                                                    this.apply_and_show(events, cx);
                                                },
                                            )),
                                    )
                                },
                            )
                            .child(
                                div()
                                    .id(("bookmark-rename", index))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .size(px(24.))
                                    .rounded_md()
                                    .cursor_pointer()
                                    .text_size(px(13.))
                                    .text_color(TEXT)
                                    .hover(|style| style.bg(hsla(0.0, 0.0, 1.0, 0.16)))
                                    .child(IconName::PencilLine)
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            cx.stop_propagation();
                                            this.open_bookmark_label_modal(
                                                id,
                                                rename_label.clone(),
                                                edit_note.clone(),
                                                window,
                                                cx,
                                            );
                                        },
                                    )),
                            )
                            .child(
                                div()
                                    .id(("bookmark-delete", index))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .size(px(24.))
                                    .rounded_md()
                                    .cursor_pointer()
                                    .text_size(px(13.))
                                    .text_color(TEXT_MUTED)
                                    .hover(|style| style.bg(hsla(0.0, 0.0, 1.0, 0.16)))
                                    .child(IconName::Trash)
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, _window, cx| {
                                            cx.stop_propagation();
                                            let events = this.controller.delete_bookmark(id);
                                            this.apply_and_show(events, cx);
                                        },
                                    )),
                            )
                            .into_any_element(),
                    );
                }
            }
        }
        MenuKind::Video => {
            let transform = snapshot.video_transform;
            let adjustments = snapshot.video_adjustments;
            let geometry_modified = !transform.is_default();

            if stream_quality_selector_visible(&snapshot)
                && supports(BackendFeature::NetworkConfig)
                && capabilities::external_ytdlp_available()
            {
                rows.push(menu_header(i18n::translate(locale, Key::StreamQuality)));
                let current_quality = config.network.ytdl_quality;
                let quality_chips = StreamQuality::ALL
                    .into_iter()
                    .enumerate()
                    .map(|(index, quality)| {
                        let active = current_quality == quality;
                        chip_button(
                            ("video-stream-quality", index),
                            i18n::quality_label(locale, quality),
                            active,
                            palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.set_stream_quality(quality);
                            this.apply_and_show(events, cx);
                        }))
                    })
                    .collect::<Vec<_>>();
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .pb(px(4.))
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(4.))
                        .children(quality_chips)
                        .into_any_element(),
                );
            }

            if supports(BackendFeature::VideoTransform) {
                rows.push(menu_header(i18n::translate(locale, Key::Geometry)));
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .py(px(4.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(12.))
                        .text_color(TEXT)
                        .child(div().flex_1().child(i18n::translate(locale, Key::Rotate)))
                        .child(
                            text_button(
                                "video-rotate",
                                transform.rotation.label().to_string(),
                                transform.rotation.degrees() != 0,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.rotate_video();
                                this.apply_and_show(events, cx);
                            })),
                        )
                        .into_any_element(),
                );
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .py(px(2.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(12.))
                                .text_color(TEXT)
                                .child(i18n::translate(locale, Key::Flip)),
                        )
                        .child(
                            text_button(
                                "video-flip-h",
                                i18n::translate(locale, Key::FlipH).into(),
                                transform.flip_h,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.toggle_flip_horizontal();
                                this.apply_and_show(events, cx);
                            })),
                        )
                        .child(
                            text_button(
                                "video-flip-v",
                                i18n::translate(locale, Key::FlipV).into(),
                                transform.flip_v,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.toggle_flip_vertical();
                                this.apply_and_show(events, cx);
                            })),
                        )
                        .into_any_element(),
                );
                rows.push(menu_header(i18n::translate(locale, Key::AspectRatio)));
                let aspect_chips = AspectRatio::ALL
                    .iter()
                    .copied()
                    .enumerate()
                    .map(|(index, aspect)| {
                        let active = transform.aspect == aspect;
                        chip_button(
                            ("video-aspect", index),
                            i18n::aspect_ratio_label(locale, aspect),
                            active,
                            palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.set_aspect_ratio(aspect);
                            this.apply_and_show(events, cx);
                        }))
                    })
                    .collect::<Vec<_>>();
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .pb(px(4.))
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(4.))
                        .children(aspect_chips)
                        .into_any_element(),
                );
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .py(px(3.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(5.))
                        .text_size(px(11.5))
                        .text_color(TEXT)
                        .child(div().flex_1().child(i18n::translate(locale, Key::Zoom)))
                        .child(small_pill("video-zoom-minus", "−").on_click(cx.listener(
                            |this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.adjust_video_zoom(-VIDEO_ZOOM_STEP);
                                this.apply_and_show(events, cx);
                            },
                        )))
                        .child(
                            div()
                                .w(px(42.))
                                .flex()
                                .justify_center()
                                .text_color(palette.accent)
                                .child(format!("{}%", transform.zoom_percent())),
                        )
                        .child(small_pill("video-zoom-plus", "+").on_click(cx.listener(
                            |this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.adjust_video_zoom(VIDEO_ZOOM_STEP);
                                this.apply_and_show(events, cx);
                            },
                        )))
                        .child(
                            chip_button(
                                "video-zoom-reset",
                                i18n::translate(locale, Key::Reset),
                                transform.zoom.abs() > 1e-6,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.reset_video_zoom();
                                this.apply_and_show(events, cx);
                            })),
                        )
                        .into_any_element(),
                );
                let pan_modified = transform.pan_x.abs() > 1e-6 || transform.pan_y.abs() > 1e-6;
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .py(px(3.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.))
                        .text_size(px(11.5))
                        .text_color(TEXT)
                        .child(div().flex_1().child(i18n::translate(locale, Key::Pan)))
                        .child(small_pill("video-pan-left", "←").on_click(cx.listener(
                            |this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.adjust_video_pan(-VIDEO_PAN_STEP, 0.0);
                                this.apply_and_show(events, cx);
                            },
                        )))
                        .child(small_pill("video-pan-up", "↑").on_click(cx.listener(
                            |this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.adjust_video_pan(0.0, -VIDEO_PAN_STEP);
                                this.apply_and_show(events, cx);
                            },
                        )))
                        .child(small_pill("video-pan-down", "↓").on_click(cx.listener(
                            |this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.adjust_video_pan(0.0, VIDEO_PAN_STEP);
                                this.apply_and_show(events, cx);
                            },
                        )))
                        .child(small_pill("video-pan-right", "→").on_click(cx.listener(
                            |this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.adjust_video_pan(VIDEO_PAN_STEP, 0.0);
                                this.apply_and_show(events, cx);
                            },
                        )))
                        .child(
                            chip_button(
                                "video-pan-center",
                                i18n::translate(locale, Key::Center),
                                pan_modified,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.reset_video_pan();
                                this.apply_and_show(events, cx);
                            })),
                        )
                        .into_any_element(),
                );
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .py(px(2.))
                        .flex()
                        .flex_row()
                        .justify_end()
                        .child(
                            text_button(
                                "video-transform-reset",
                                i18n::translate(locale, Key::ResetGeometry).into(),
                                geometry_modified,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.reset_video_transform();
                                this.apply_and_show(events, cx);
                            })),
                        )
                        .into_any_element(),
                );
            }

            let processing_features =
                menu_supported_features(&snapshot.capabilities, &VIDEO_PROCESSING_FEATURES);
            let processing_notices =
                menu_missing_feature_notices(&snapshot.capabilities, &VIDEO_PROCESSING_FEATURES);
            if !processing_features.is_empty() || !processing_notices.is_empty() {
                rows.push(menu_header(i18n::translate(locale, Key::Processing)));
                let deint_chips = DeinterlaceMode::ALL
                    .into_iter()
                    .enumerate()
                    .map(|(index, mode)| {
                        let active = snapshot.deinterlace == mode;
                        chip_button(
                            ("video-deinterlace", index),
                            i18n::deinterlace_label(locale, mode),
                            active,
                            palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.set_deinterlace(mode);
                            this.apply_and_show(events, cx);
                        }))
                    })
                    .collect::<Vec<_>>();
                if supports(BackendFeature::Deinterlace) {
                    rows.push(
                        div()
                            .mx(px(4.))
                            .px(px(8.))
                            .py(px(3.))
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(6.))
                            .text_size(px(11.5))
                            .text_color(TEXT)
                            .child(div().child(i18n::translate(locale, Key::Deinterlace)))
                            .child(div().flex().flex_row().gap(px(4.)).children(deint_chips))
                            .into_any_element(),
                    );
                }
                if supports(BackendFeature::ToneMapping) {
                    rows.push(
                        div()
                            .mx(px(4.))
                            .px(px(8.))
                            .pt(px(2.))
                            .text_size(px(11.))
                            .text_color(TEXT_MUTED)
                            .child(i18n::translate(locale, Key::HdrToneMapping))
                            .into_any_element(),
                    );
                    let tone_chips = ToneMappingMode::ALL
                        .into_iter()
                        .enumerate()
                        .map(|(index, mode)| {
                            let active = snapshot.tone_mapping == mode;
                            chip_button(
                                ("video-tone-mapping", index),
                                i18n::tone_mapping_label(locale, mode),
                                active,
                                palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    let events = this.controller.set_tone_mapping(mode);
                                    this.apply_and_show(events, cx);
                                },
                            ))
                        })
                        .collect::<Vec<_>>();
                    rows.push(
                        div()
                            .mx(px(4.))
                            .px(px(8.))
                            .pb(px(4.))
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap(px(4.))
                            .children(tone_chips)
                            .into_any_element(),
                    );
                }
                for key in processing_notices {
                    rows.push(menu_notice(locale, key));
                }
            }

            let shader_features =
                menu_supported_features(&snapshot.capabilities, &VIDEO_SHADER_FEATURES);
            let shader_notices =
                menu_missing_feature_notices(&snapshot.capabilities, &VIDEO_SHADER_FEATURES);
            if !shader_features.is_empty() || !shader_notices.is_empty() {
                rows.push(menu_header(i18n::translate(locale, Key::Shaders)));
                if supports(BackendFeature::Deband) {
                    rows.push(
                        div()
                            .mx(px(4.))
                            .px(px(8.))
                            .py(px(4.))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(12.))
                            .text_color(TEXT)
                            .child(
                                div()
                                    .flex_1()
                                    .child(i18n::translate(locale, Key::Debanding)),
                            )
                            .child(
                                Switch::new("video-deband-enable")
                                    .checked(snapshot.deband)
                                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                        cx.stop_propagation();
                                        if this.controller.snapshot().deband == *checked {
                                            return;
                                        }
                                        let events = this.controller.set_deband(*checked);
                                        this.apply_and_show(events, cx);
                                    })),
                            )
                            .into_any_element(),
                    );
                }
                if supports(BackendFeature::Interpolation) {
                    rows.push(
                        div()
                            .mx(px(4.))
                            .px(px(8.))
                            .py(px(4.))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(12.))
                            .text_color(TEXT)
                            .child(
                                div()
                                    .flex_1()
                                    .child(i18n::translate(locale, Key::MotionInterpolation)),
                            )
                            .child(
                                Switch::new("video-interpolation-enable")
                                    .checked(snapshot.interpolation)
                                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                        cx.stop_propagation();
                                        if this.controller.snapshot().interpolation == *checked {
                                            return;
                                        }
                                        let events = this.controller.set_interpolation(*checked);
                                        this.apply_and_show(events, cx);
                                    })),
                            )
                            .into_any_element(),
                    );
                }
                if supports(BackendFeature::GlslShaders) {
                    rows.push(
                        div()
                            .mx(px(4.))
                            .px(px(8.))
                            .py(px(3.))
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(6.))
                            .text_size(px(11.5))
                            .text_color(TEXT)
                            .child(div().child(i18n::translate(locale, Key::Shaders)))
                            .child(chip_button(
                                "video-shader-count",
                                locale.fmt(
                                    Key::ShadersCountBadge,
                                    &[&snapshot.active_shaders.len().to_string()],
                                ),
                                !snapshot.active_shaders.is_empty(),
                                palette,
                            ))
                            .into_any_element(),
                    );
                    if !config.video.shader_presets.is_empty() {
                        let preset_chips = config
                            .video
                            .shader_presets
                            .iter()
                            .enumerate()
                            .map(|(index, preset)| {
                                let active = snapshot.active_shaders == preset.shaders;
                                let name = preset.name.clone();
                                chip_button(
                                    ("video-shader-preset", index),
                                    preset.name.clone(),
                                    active,
                                    palette,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        let events = this.controller.apply_shader_preset(&name);
                                        this.apply_and_show(events, cx);
                                        if !this.controller.snapshot().active_shaders.is_empty()
                                            && this.is_software_renderer()
                                        {
                                            this.osd.show(
                                                i18n::translate(
                                                    this.locale,
                                                    Key::ShadersSoftwareNote,
                                                ),
                                                Instant::now(),
                                            );
                                        }
                                    },
                                ))
                            })
                            .collect::<Vec<_>>();
                        rows.push(
                            div()
                                .mx(px(4.))
                                .px(px(8.))
                                .pb(px(4.))
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .gap(px(4.))
                                .children(preset_chips)
                                .into_any_element(),
                        );
                    }
                    rows.push(
                        div()
                            .mx(px(4.))
                            .px(px(8.))
                            .py(px(3.))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                text_button(
                                    "video-shader-clear",
                                    i18n::translate(locale, Key::ShadersClear).into(),
                                    false,
                                    palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        cx.stop_propagation();
                                        let events = this.controller.clear_shaders();
                                        this.apply_and_show(events, cx);
                                    },
                                )),
                            )
                            .child(
                                text_button(
                                    "video-shader-save-preset",
                                    i18n::translate(locale, Key::ShaderPresetSaveCurrent).into(),
                                    false,
                                    palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.open_menu = None;
                                        this.open_save_shader_preset_modal(window, cx);
                                    },
                                )),
                            )
                            .child(div().ml_auto())
                            .child(
                                text_button(
                                    "video-shader-manage",
                                    i18n::translate(locale, Key::ShadersManage).into(),
                                    false,
                                    palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.open_menu = None;
                                        this.open_settings_modal_at(
                                            window,
                                            cx,
                                            crate::modals::manage_shaders_settings_tab(),
                                        );
                                    },
                                )),
                            )
                            .into_any_element(),
                    );
                }
                for key in shader_notices {
                    rows.push(menu_notice(locale, key));
                }
            }

            if supports(BackendFeature::VideoAdjustments) {
                rows.push(menu_header(i18n::translate(locale, Key::Color)));
                let color_fields = [
                    (
                        i18n::translate(locale, Key::Brightness),
                        adjustments.brightness,
                    ),
                    (i18n::translate(locale, Key::Contrast), adjustments.contrast),
                    (
                        i18n::translate(locale, Key::Saturation),
                        adjustments.saturation,
                    ),
                    (i18n::translate(locale, Key::Gamma), adjustments.gamma),
                    (i18n::translate(locale, Key::Hue), adjustments.hue),
                ];
                for (index, (label, value)) in color_fields.into_iter().enumerate() {
                    rows.push(
                        div()
                            .mx(px(4.))
                            .px(px(8.))
                            .py(px(3.))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.))
                            .rounded_md()
                            .text_size(px(11.5))
                            .text_color(TEXT)
                            .child(div().flex_1().child(label))
                            .child(small_pill(("video-color-minus", index), "−").on_click(
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    let events = match index {
                                        0 => this.controller.adjust_video_brightness(-5.0),
                                        1 => this.controller.adjust_video_contrast(-5.0),
                                        2 => this.controller.adjust_video_saturation(-5.0),
                                        3 => this.controller.adjust_video_gamma(-5.0),
                                        _ => this.controller.adjust_video_hue(-5.0),
                                    };
                                    this.apply_and_show(events, cx);
                                }),
                            ))
                            .child(
                                div()
                                    .w(px(42.))
                                    .flex()
                                    .justify_center()
                                    .text_color(palette.accent)
                                    .child(format!("{value:+.0}")),
                            )
                            .child(small_pill(("video-color-plus", index), "+").on_click(
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    let events = match index {
                                        0 => this.controller.adjust_video_brightness(5.0),
                                        1 => this.controller.adjust_video_contrast(5.0),
                                        2 => this.controller.adjust_video_saturation(5.0),
                                        3 => this.controller.adjust_video_gamma(5.0),
                                        _ => this.controller.adjust_video_hue(5.0),
                                    };
                                    this.apply_and_show(events, cx);
                                }),
                            ))
                            .into_any_element(),
                    );
                }
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .py(px(2.))
                        .flex()
                        .flex_row()
                        .justify_end()
                        .child(
                            text_button(
                                "video-color-reset",
                                i18n::translate(locale, Key::ResetColor).into(),
                                !adjustments.is_default(),
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.reset_video_adjustments();
                                this.apply_and_show(events, cx);
                            })),
                        )
                        .into_any_element(),
                );
            }

            if supports(BackendFeature::AbLoop)
                || supports(BackendFeature::FrameStep)
                || supports(BackendFeature::Screenshot)
            {
                rows.push(menu_header(i18n::translate(locale, Key::PlaybackTools)));
                let ab_state = match (snapshot.ab_loop_a, snapshot.ab_loop_b) {
                    (Some(a), Some(b)) => {
                        format!("{} – {}", format_duration(a), format_duration(b))
                    }
                    (Some(a), None) => format!("A {}", format_duration(a)),
                    _ => i18n::translate(locale, Key::AbStateOff).to_string(),
                };
                if supports(BackendFeature::AbLoop) {
                    rows.push(
                        div()
                            .mx(px(4.))
                            .px(px(8.))
                            .py(px(4.))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(11.5))
                            .text_color(TEXT)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .child(locale.fmt(Key::ABLoopState, &[&ab_state])),
                            )
                            .child(
                                text_button(
                                    "video-ab-cycle",
                                    i18n::translate(locale, Key::Cycle).into(),
                                    false,
                                    palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        cx.stop_propagation();
                                        let events = this.controller.cycle_ab_loop();
                                        this.apply_and_show(events, cx);
                                    },
                                )),
                            )
                            .child(
                                text_button(
                                    "video-ab-clear",
                                    i18n::translate(locale, Key::Clear).into(),
                                    false,
                                    palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        cx.stop_propagation();
                                        let events = this.controller.clear_ab_loop();
                                        this.apply_and_show(events, cx);
                                    },
                                )),
                            )
                            .into_any_element(),
                    );
                }
                if supports(BackendFeature::FrameStep) {
                    rows.push(
                        div()
                            .mx(px(4.))
                            .px(px(8.))
                            .py(px(4.))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(11.5))
                            .text_color(TEXT)
                            .child(
                                div()
                                    .flex_1()
                                    .child(i18n::translate(locale, Key::FrameStep)),
                            )
                            .child(
                                text_button(
                                    "video-frame-back",
                                    i18n::translate(locale, Key::BackOneFrame).into(),
                                    false,
                                    palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        cx.stop_propagation();
                                        let events = this.controller.frame_step_backward();
                                        this.apply_and_show(events, cx);
                                    },
                                )),
                            )
                            .child(
                                text_button(
                                    "video-frame-forward",
                                    i18n::translate(locale, Key::ForwardOneFrame).into(),
                                    false,
                                    palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        cx.stop_propagation();
                                        let events = this.controller.frame_step_forward();
                                        this.apply_and_show(events, cx);
                                    },
                                )),
                            )
                            .into_any_element(),
                    );
                }
                if supports(BackendFeature::Screenshot) {
                    rows.push(
                        div()
                            .mx(px(4.))
                            .px(px(8.))
                            .py(px(4.))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(11.5))
                            .text_color(TEXT)
                            .child(
                                div()
                                    .flex_1()
                                    .child(i18n::translate(locale, Key::Screenshot)),
                            )
                            .child(
                                text_button(
                                    "video-shot-subtitles",
                                    i18n::translate(locale, Key::WithSubs).into(),
                                    false,
                                    palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        cx.stop_propagation();
                                        let events = this
                                            .controller
                                            .take_screenshot(ScreenshotMode::Subtitles);
                                        this.apply_and_show(events, cx);
                                    },
                                )),
                            )
                            .child(
                                text_button(
                                    "video-shot-video",
                                    i18n::translate(locale, Key::VideoOnly).into(),
                                    false,
                                    palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        cx.stop_propagation();
                                        let events =
                                            this.controller.take_screenshot(ScreenshotMode::Video);
                                        this.apply_and_show(events, cx);
                                    },
                                )),
                            )
                            .into_any_element(),
                    );
                }
            }

            // --- Video Crop, Export & Danmaku ---
            if supports(BackendFeature::VideoCrop) {
                rows.push(menu_header(i18n::translate(locale, Key::VideoCrop)));
                let crop_label = |mode: VideoCropMode| -> String {
                    match mode {
                        VideoCropMode::Off => i18n::translate(locale, Key::Off).to_string(),
                        VideoCropMode::AutoDetect => {
                            i18n::translate(locale, Key::CropAuto).to_string()
                        }
                        VideoCropMode::Ratio235 => "2.35:1".to_string(),
                        VideoCropMode::Ratio169 => "16:9".to_string(),
                        VideoCropMode::Ratio43 => "4:3".to_string(),
                        VideoCropMode::Custom { .. } => {
                            i18n::translate(locale, Key::CropCustom).to_string()
                        }
                    }
                };
                let mut crop_chips = VideoCropMode::ALL
                    .into_iter()
                    .enumerate()
                    .map(|(index, mode)| {
                        let active = snapshot.video_crop == mode;
                        chip_button(("video-crop", index), crop_label(mode), active, palette)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.set_video_crop(mode);
                                this.apply_and_show(events, cx);
                            }))
                    })
                    .collect::<Vec<_>>();
                if matches!(snapshot.video_crop, VideoCropMode::Custom { .. }) {
                    crop_chips.push(chip_button(
                        "video-crop-custom",
                        crop_label(VideoCropMode::Custom {
                            w: 1,
                            h: 1,
                            x: 0,
                            y: 0,
                        }),
                        true,
                        palette,
                    ));
                }
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .pb(px(4.))
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(4.))
                        .children(crop_chips)
                        .into_any_element(),
                );
            }

            rows.push(menu_header(i18n::translate(locale, Key::ExportTools)));
            if capabilities::external_ffmpeg_available() {
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .py(px(3.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            text_button(
                                "video-export-clip",
                                i18n::translate(locale, Key::ExportClipMenu).into(),
                                false,
                                palette,
                            )
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.open_menu = None;
                                    this.open_export_clip_modal(window, cx);
                                },
                            )),
                        )
                        .child(
                            text_button(
                                "video-contact-sheet",
                                i18n::translate(locale, Key::GenerateContactSheet).into(),
                                false,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.open_menu = None;
                                this.generate_contact_sheet(cx);
                            })),
                        )
                        .into_any_element(),
                );
                let contact_grid_chips = ContactSheetGrid::ALL
                    .iter()
                    .copied()
                    .enumerate()
                    .map(|(index, grid)| {
                        let active = config.export.contact_sheet_grid == grid;
                        chip_button(("video-contact-grid", index), grid.label(), active, palette)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.select_contact_sheet_grid(grid, cx);
                            }))
                    })
                    .collect::<Vec<_>>();
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .pb(px(4.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .flex_wrap()
                        .gap(px(4.))
                        .text_size(px(11.))
                        .text_color(TEXT_MUTED)
                        .child(i18n::translate(locale, Key::ContactSheetGridLabel))
                        .children(contact_grid_chips)
                        .into_any_element(),
                );
            } else {
                rows.push(menu_notice(
                    locale,
                    Key::CapabilityExternalFfmpegUnavailable,
                ));
            }

            rows.push(menu_header(i18n::translate(locale, DANMAKU_MENU_HEADER)));
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .py(px(4.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(12.))
                    .text_color(TEXT)
                    .child(
                        div()
                            .flex_1()
                            .child(i18n::translate(locale, Key::DanmakuEnable)),
                    )
                    .child(
                        Switch::new("danmaku-enable-video-menu")
                            .checked(config.danmaku.enabled)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                cx.stop_propagation();
                                if this.controller.config().danmaku.enabled == *checked {
                                    return;
                                }
                                let events = this.controller.set_danmaku_enabled(*checked);
                                this.apply_and_show(events, cx);
                                this.refresh_danmaku_after_settings(*checked, cx);
                            })),
                    )
                    .into_any_element(),
            );
            // --- Profiles & Workflow ---
            rows.push(menu_header(i18n::translate(locale, Key::Profiles)));
            let active_profile = snapshot.active_profile.clone();
            let mut profile_chips = vec![
                chip_button(
                    "video-profile-off",
                    i18n::translate(locale, Key::ProfileOff),
                    active_profile.is_none(),
                    palette,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    let events = this.controller.clear_active_profile();
                    this.apply_and_show(events, cx);
                })),
            ];
            for (index, profile) in config.profiles.iter().enumerate() {
                let name = profile.name.clone();
                let selected = active_profile
                    .as_deref()
                    .is_some_and(|active| active.eq_ignore_ascii_case(&profile.name));
                profile_chips.push(
                    chip_button(
                        ("video-profile", index),
                        i18n::profile_name_label(locale, &profile.name),
                        selected,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        let events = this.controller.apply_profile(&name);
                        this.apply_and_show(events, cx);
                    })),
                );
            }
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .pb(px(4.))
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(4.))
                    .children(profile_chips)
                    .into_any_element(),
            );
            if config.profiles.is_empty() {
                rows.push(
                    div()
                        .px(px(12.))
                        .py(px(3.))
                        .text_size(px(11.))
                        .text_color(TEXT_MUTED)
                        .child(i18n::translate(locale, Key::ProfileNoProfiles))
                        .into_any_element(),
                );
            }
            let cycle_hint = crate::keymap::display_chord_for(&config, "cycle_profile")
                .unwrap_or_else(|| crate::keymap::display_chord("ctrl-p"));
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .py(px(3.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        text_button(
                            "video-profile-save",
                            i18n::translate(locale, Key::ProfileSaveCurrent).into(),
                            false,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.open_menu = None;
                            this.open_save_profile_modal(window, cx);
                        })),
                    )
                    .child(
                        div()
                            .ml_auto()
                            .pr(px(6.))
                            .text_size(px(10.))
                            .text_color(TEXT_MUTED)
                            .child(locale.fmt(Key::ProfileCycleHint, &[&cycle_hint])),
                    )
                    .into_any_element(),
            );
        }
        MenuKind::HwDec => {
            rows.push(menu_header(i18n::translate(locale, Key::HardwareDecoding)));
            let effective_mode = snapshot.effective_hwdec_mode();
            for (index, mode) in hwdec_menu_modes(&snapshot).into_iter().enumerate() {
                let selected = effective_mode == mode;
                let label = match mode {
                    HwDecMode::AutoSafe => i18n::translate(locale, Key::AutoSafe),
                    HwDecMode::VaApi => i18n::translate(locale, Key::VaApi),
                    HwDecMode::NvDec => i18n::translate(locale, Key::NvDec),
                    HwDecMode::Vulkan => i18n::translate(locale, Key::VulkanVideo),
                    HwDecMode::VideoToolbox => i18n::translate(locale, Key::VideoToolbox),
                    HwDecMode::D3d11va => i18n::translate(locale, Key::D3d11va),
                    HwDecMode::Off => i18n::translate(locale, Key::Software),
                };
                rows.push(menu_row(
                    ("hwdec-option", index),
                    label.to_string(),
                    selected,
                    cx,
                    move |this, _window, cx| {
                        this.open_menu = None;
                        let events = this.controller.set_hwdec(mode);
                        this.apply_and_show(events, cx);
                    },
                    palette,
                ));
            }
        }
        MenuKind::SleepTimer => {
            rows.push(menu_header(i18n::translate(locale, Key::SleepTimer)));
            let timer = snapshot.sleep_timer;
            if timer.is_active() {
                let status_text = match timer.mode {
                    SleepTimerMode::Duration { remaining_secs } => locale.fmt(
                        Key::SleepTimerRemaining,
                        &[&format_duration(remaining_secs as f64)],
                    ),
                    SleepTimerMode::EndOfFile => {
                        i18n::translate(locale, Key::SleepTimerEndOfFileActive).to_string()
                    }
                    SleepTimerMode::Off => String::new(),
                };
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .py(px(6.))
                        .rounded_md()
                        .bg(hsla(0.11, 0.9, 0.52, 0.14))
                        .border_1()
                        .border_color(hsla(0.11, 0.95, 0.60, 0.35))
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(BOOKMARK_COLOR)
                                .child(status_text),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(6.))
                                .when(sleep_timer_can_extend(timer.mode), |el| {
                                    el.child(
                                        chip_button(
                                            "sleep-extend-15",
                                            i18n::translate(locale, Key::SleepTimerExtend15),
                                            false,
                                            palette,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                cx.stop_propagation();
                                                let events =
                                                    this.controller.extend_sleep_timer(15 * 60);
                                                this.apply_and_show(events, cx);
                                            }),
                                        ),
                                    )
                                })
                                .child(
                                    chip_button(
                                        "sleep-cancel",
                                        i18n::translate(locale, Key::Cancel),
                                        false,
                                        palette,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            cx.stop_propagation();
                                            let events = this.controller.cancel_sleep_timer();
                                            this.apply_and_show(events, cx);
                                        },
                                    )),
                                ),
                        )
                        .into_any_element(),
                );
            }

            let preset_minutes: &[u64] = &[15, 30, 45, 60, 90, 120];
            let mut preset_chips = preset_minutes
                .iter()
                .copied()
                .enumerate()
                .map(|(index, mins)| {
                    let secs = mins * 60;
                    let active = matches!(
                        timer.mode,
                        SleepTimerMode::Duration { remaining_secs }
                            if remaining_secs > secs.saturating_sub(60) && remaining_secs <= secs
                    );
                    let action = timer.action;
                    chip_button(
                        ("sleep-preset", index),
                        locale.fmt(Key::SleepTimerPresetMin, &[&mins.to_string()]),
                        active,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        let events = this.controller.set_sleep_timer(
                            SleepTimerMode::Duration {
                                remaining_secs: secs,
                            },
                            action,
                        );
                        this.apply_and_show(events, cx);
                    }))
                })
                .collect::<Vec<_>>();
            let eof_action = timer.action;
            preset_chips.push(
                chip_button(
                    "sleep-preset-eof",
                    i18n::translate(locale, Key::SleepTimerEof),
                    timer.mode == SleepTimerMode::EndOfFile,
                    palette,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    let events = this
                        .controller
                        .set_sleep_timer(SleepTimerMode::EndOfFile, eof_action);
                    this.apply_and_show(events, cx);
                })),
            );
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .py(px(4.))
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(5.))
                    .children(preset_chips)
                    .into_any_element(),
            );

            rows.push(menu_header(i18n::translate(locale, Key::SleepTimerAction)));
            let current_mode = timer.mode;
            let action_chips = [
                (SleepTimerAction::Pause, Key::SleepTimerPause),
                (SleepTimerAction::Quit, Key::SleepTimerQuit),
                // --- Profiles & Workflow ---
                (SleepTimerAction::Suspend, Key::SleepTimerSuspend),
                (SleepTimerAction::LockScreen, Key::SleepTimerLockScreen),
            ]
            .into_iter()
            .enumerate()
            .map(|(index, (action, key))| {
                let active = timer.action == action;
                chip_button(
                    ("sleep-action", index),
                    i18n::translate(locale, key),
                    active,
                    palette,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    let events = this.controller.set_sleep_timer(current_mode, action);
                    this.apply_and_show(events, cx);
                }))
            })
            .collect::<Vec<_>>();
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .pb(px(6.))
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(5.))
                    .children(action_chips)
                    .into_any_element(),
            );
        }
    }

    let panel = div()
        .id("hud-menu-panel")
        .absolute()
        .bottom(px(104.))
        .right(px(14.))
        .w(px(292.))
        .max_h(px(430.))
        .flex()
        .flex_col()
        .py(px(4.))
        .rounded_xl()
        .bg(palette.menu_bg)
        .border_1()
        .border_color(hsla(0.0, 0.0, 1.0, 0.14))
        .shadow_2xl()
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.stop_propagation()))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()),
        )
        .child(
            div()
                .id("menu-scroll")
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(1.))
                .children(rows),
        );
    Some(panel.into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sleep_timer_extension_only_applies_to_duration_timers() {
        assert!(sleep_timer_can_extend(SleepTimerMode::Duration {
            remaining_secs: 60
        }));
        assert!(!sleep_timer_can_extend(SleepTimerMode::EndOfFile));
        assert!(!sleep_timer_can_extend(SleepTimerMode::Off));
    }

    #[test]
    fn danmaku_menu_header_and_settings_label_are_localized() {
        assert_eq!(DANMAKU_MENU_HEADER, Key::Danmaku);
        for locale in crate::i18n::Locale::ALL {
            let menu = i18n::translate(locale, DANMAKU_MENU_HEADER);
            let overlay = i18n::translate(locale, Key::DanmakuOverlay);
            assert!(!menu.trim().is_empty());
            assert!(!overlay.trim().is_empty());
        }
        assert_eq!(
            i18n::translate(crate::i18n::Locale::ZhCn, DANMAKU_MENU_HEADER),
            "弹幕"
        );
    }

    #[test]
    fn hwdec_menu_filters_by_capabilities_and_checks_effective_mode() {
        let macos = PlayerSnapshot {
            hwdec_requested: HwDecMode::VaApi,
            hwdec_capabilities: lumina_core::HwDecCapabilities {
                modes: vec![HwDecMode::Off, HwDecMode::VideoToolbox, HwDecMode::AutoSafe],
            },
            ..PlayerSnapshot::default()
        };
        assert_eq!(
            hwdec_menu_modes(&macos),
            vec![HwDecMode::AutoSafe, HwDecMode::VideoToolbox, HwDecMode::Off]
        );
        assert_eq!(macos.effective_hwdec_mode(), HwDecMode::AutoSafe);

        let legacy = PlayerSnapshot::default();
        assert_eq!(hwdec_menu_modes(&legacy), HwDecMode::ALL.to_vec());
    }

    #[test]
    fn video_stream_quality_selector_only_shows_for_active_uris() {
        let playing_uri = PlayerSnapshot {
            source: Some(MediaSource::Uri("https://example.com/live.m3u8".into())),
            status: PlaybackStatus::Playing,
            ..PlayerSnapshot::default()
        };
        assert!(stream_quality_selector_visible(&playing_uri));
        let paused_uri = PlayerSnapshot {
            status: PlaybackStatus::Paused,
            ..playing_uri.clone()
        };
        assert!(stream_quality_selector_visible(&paused_uri));
        let stopped_uri = PlayerSnapshot {
            status: PlaybackStatus::Stopped,
            ..playing_uri.clone()
        };
        assert!(!stream_quality_selector_visible(&stopped_uri));
        let local = PlayerSnapshot {
            source: Some(MediaSource::LocalPath(std::path::PathBuf::from(
                "/tmp/movie.mkv",
            ))),
            status: PlaybackStatus::Playing,
            ..PlayerSnapshot::default()
        };
        assert!(!stream_quality_selector_visible(&local));
    }

    #[test]
    fn video_processing_menu_hides_unsupported_features_and_maps_degrade_keys() {
        let desktop = PlaybackCapabilities::default();
        assert_eq!(
            menu_supported_features(&desktop, &VIDEO_PROCESSING_FEATURES),
            VIDEO_PROCESSING_FEATURES.to_vec()
        );
        assert_eq!(
            menu_supported_features(&desktop, &VIDEO_SHADER_FEATURES),
            VIDEO_SHADER_FEATURES.to_vec()
        );
        assert!(menu_missing_feature_notices(&desktop, &VIDEO_PROCESSING_FEATURES).is_empty());
        assert!(menu_missing_feature_notices(&desktop, &VIDEO_SHADER_FEATURES).is_empty());

        let mut sw = PlaybackCapabilities::default();
        sw.features.retain(|feature| {
            !matches!(
                feature,
                BackendFeature::Visualizer
                    | BackendFeature::GlslShaders
                    | BackendFeature::ToneMapping
                    | BackendFeature::Deband
                    | BackendFeature::Interpolation
            )
        });
        assert_eq!(
            menu_supported_features(&sw, &VIDEO_PROCESSING_FEATURES),
            vec![BackendFeature::Deinterlace]
        );
        assert!(menu_supported_features(&sw, &VIDEO_SHADER_FEATURES).is_empty());
        assert_eq!(
            menu_missing_feature_notices(&sw, &VIDEO_PROCESSING_FEATURES),
            vec![Key::CapabilityBackendUnsupported]
        );
        assert_eq!(
            menu_missing_feature_notices(&sw, &VIDEO_SHADER_FEATURES),
            vec![
                Key::ExemptDebandUnavailable,
                Key::ExemptInterpolationUnavailable,
                Key::ExemptShadersUnavailable,
            ]
        );
    }
}
