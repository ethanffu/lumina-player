use super::*;

fn staged_eq_preset(
    live: lumina_core::AudioEqualizer,
    bands: [f32; 10],
) -> lumina_core::AudioEqualizer {
    let mut eq = live;
    eq.bands = bands;
    eq.preset = lumina_core::AudioEqPreset::Custom;
    eq
}

fn format_audiophile_stepper_value(value: f32, suffix: &str, signed: bool) -> String {
    if signed {
        format!("{value:+.1}{suffix}")
    } else {
        format!("{value:.1}{suffix}")
    }
}

// --- Audiophile Engine ---
#[allow(clippy::too_many_arguments)]
fn render_audiophile_stepper(
    id: &'static str,
    value: f32,
    step: f32,
    min: f32,
    max: f32,
    suffix: &'static str,
    signed: bool,
    palette: UiPalette,
    cx: &mut Context<PlayerView>,
    apply: impl Fn(&mut SettingsModal, f32) + Copy + 'static,
) -> AnyElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .child(
            modal_button((id, 0usize), "−", false, palette).on_click(cx.listener(
                move |this, _, _, cx| {
                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                        apply(settings, (value - step).clamp(min, max));
                    }
                    cx.notify();
                },
            )),
        )
        .child(
            div()
                .w(px(62.))
                .flex()
                .justify_center()
                .text_size(px(12.))
                .text_color(palette.accent)
                .child(format_audiophile_stepper_value(value, suffix, signed)),
        )
        .child(
            modal_button((id, 1usize), "+", false, palette).on_click(cx.listener(
                move |this, _, _, cx| {
                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                        apply(settings, (value + step).clamp(min, max));
                    }
                    cx.notify();
                },
            )),
        )
        .into_any_element()
}

pub(crate) fn render_audio_tab(
    view: &PlayerView,
    settings: &SettingsModal,
    locale: Locale,
    palette: UiPalette,
    playback_capabilities: &PlaybackCapabilities,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let audio_devices_supported =
        capabilities::supports_feature(playback_capabilities, BackendFeature::AudioDevices);
    let preferred_languages_supported =
        capabilities::supports_feature(playback_capabilities, BackendFeature::PreferredLanguages);
    let normalization_supported =
        capabilities::supports_feature(playback_capabilities, BackendFeature::AudioNormalization);
    let replaygain_supported =
        capabilities::supports_feature(playback_capabilities, BackendFeature::ReplayGain);
    let gapless_supported =
        capabilities::supports_feature(playback_capabilities, BackendFeature::GaplessAudio);
    let channel_mix_supported =
        capabilities::supports_feature(playback_capabilities, BackendFeature::AudioChannelMix);
    let crossfade_supported =
        capabilities::supports_feature(playback_capabilities, BackendFeature::CrossfadeGain);
    let equalizer_supported =
        capabilities::supports_feature(playback_capabilities, BackendFeature::AudioEqualizer);
    let audio_devices = view.controller.snapshot().audio_devices.clone();
    let current_device = settings
        .audio_output_device_input
        .read(cx)
        .value()
        .trim()
        .to_string();
    let auto_selected = current_device.is_empty() || current_device.eq_ignore_ascii_case("auto");
    let mut device_choices = vec![
        choice_button(
            "settings-audio-device-auto",
            i18n::translate(locale, Key::AudioDeviceAuto),
            auto_selected,
            palette,
        )
        .on_click(cx.listener(|this, _, window, cx| {
            cx.stop_propagation();
            if let Some(Modal::Settings(settings)) = &mut this.modal {
                settings.audio_output_device_input.update(cx, |state, cx| {
                    state.set_value(String::new(), window, cx);
                });
            }
            cx.notify();
        }))
        .into_any_element(),
    ];
    for (index, device) in audio_devices.iter().enumerate() {
        let name = device.name.clone();
        let selected = !auto_selected && current_device.eq_ignore_ascii_case(&device.name);
        let label = if device.name == "auto" {
            i18n::translate(locale, Key::AudioDeviceAuto).to_string()
        } else if device.description.trim().is_empty() {
            device.name.clone()
        } else {
            device.description.clone()
        };
        let target = if device.name == "auto" {
            String::new()
        } else {
            name
        };
        device_choices.push(
            choice_button(("settings-audio-device", index), label, selected, palette)
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                        let value = target.clone();
                        settings.audio_output_device_input.update(cx, |state, cx| {
                            state.set_value(value, window, cx);
                        });
                    }
                    cx.notify();
                }))
                .into_any_element(),
        );
    }

    let audio_norm_modes = AudioNormalization::ALL
        .into_iter()
        .enumerate()
        .map(|(index, mode)| {
            let selected = settings.audio_normalization == mode;
            choice_button(
                ("settings-audio-norm", index),
                i18n::audio_norm_label(locale, mode),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.audio_normalization = mode;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    // --- Audiophile Engine ---
    let replaygain_modes = ReplayGainMode::ALL
        .into_iter()
        .enumerate()
        .map(|(index, mode)| {
            let selected = settings.replaygain_mode == mode;
            choice_button(
                ("settings-replaygain-mode", index),
                i18n::replaygain_label(locale, mode),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.replaygain_mode = mode;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let gapless_modes = GaplessAudioMode::ALL
        .into_iter()
        .enumerate()
        .map(|(index, mode)| {
            let selected = settings.gapless_audio_mode == mode;
            choice_button(
                ("settings-gapless-mode", index),
                i18n::gapless_label(locale, mode),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.gapless_audio_mode = mode;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let channel_mix_modes = AudioChannelMix::ALL
        .into_iter()
        .enumerate()
        .map(|(index, mix)| {
            let selected = settings.channel_mix == mix;
            choice_button(
                ("settings-channel-mix", index),
                i18n::channel_mix_label(locale, mix),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.channel_mix = mix;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let replaygain_preamp_stepper = render_audiophile_stepper(
        "settings-replaygain-preamp",
        settings.replaygain_preamp_db,
        1.0,
        -12.0,
        12.0,
        " dB",
        true,
        palette,
        cx,
        |settings, value| settings.replaygain_preamp_db = value,
    );
    let crossfade_stepper = render_audiophile_stepper(
        "settings-crossfade",
        settings.crossfade_secs,
        0.5,
        0.0,
        12.0,
        " s",
        false,
        palette,
        cx,
        |settings, value| settings.crossfade_secs = value,
    );

    let active_eq = view
        .settings_eq_draft
        .unwrap_or(view.controller.snapshot().audio_eq);
    let eq_preset_rows = if settings.eq_presets.is_empty() {
        vec![
            div()
                .text_size(px(11.))
                .text_color(TEXT_MUTED)
                .px(px(8.))
                .py(px(4.))
                .child(i18n::translate(locale, Key::NoCustomEqPresets))
                .into_any_element(),
        ]
    } else {
        settings
            .eq_presets
            .iter()
            .enumerate()
            .map(|(index, preset)| {
                let name = preset.name.clone();
                let delete_name = preset.name.clone();
                let bands = preset.bands;
                let selected = active_eq.preset == lumina_core::AudioEqPreset::Custom
                    && active_eq.bands == bands;
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.))
                    .px(px(8.))
                    .py(px(3.))
                    .rounded_md()
                    .bg(hsla(0.0, 0.0, 1.0, 0.05))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .text_size(px(11.5))
                            .text_color(TEXT)
                            .child(name),
                    )
                    .child(
                        choice_button(
                            ("settings-eq-preset-apply", index),
                            i18n::translate(locale, Key::ShaderPresetApply),
                            selected,
                            palette,
                        )
                        .h(px(22.))
                        .px(px(6.))
                        .text_size(px(10.))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let live = this.controller.snapshot().audio_eq;
                            this.settings_eq_draft = Some(staged_eq_preset(live, bands));
                            cx.notify();
                        })),
                    )
                    .child(
                        modal_button(
                            ("settings-eq-preset-delete", index),
                            i18n::translate(locale, Key::ShaderPresetDelete),
                            false,
                            palette,
                        )
                        .h(px(22.))
                        .px(px(6.))
                        .text_size(px(10.))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(Modal::Settings(settings)) = &mut this.modal {
                                settings.eq_presets.retain(|candidate| {
                                    !candidate.name.eq_ignore_ascii_case(&delete_name)
                                });
                            }
                            cx.notify();
                        })),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>()
    };

    div()
        .id("settings-panel-audio")
        .flex_1()
        .min_h(px(0.))
        .overflow_y_scroll()
        .px(px(18.))
        .pb(px(12.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(section_label(i18n::translate(
            locale,
            Key::AudioOutputDevice,
        )))
        .when(audio_devices_supported, |el| {
            el.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(device_choices),
            )
            .child(
                div().w_full().child(
                    Input::new(&settings.audio_output_device_input)
                        .w_full()
                        .cleanable(true),
                ),
            )
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(TEXT_MUTED)
                    .child(i18n::translate(locale, Key::SettingsAudioOutputDeviceHint)),
            )
        })
        .when(!audio_devices_supported, |el| {
            el.child(capability_hint(locale, Key::CapabilityBackendUnsupported))
        })
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsPreferredAudioLanguage,
        )))
        .when(preferred_languages_supported, |el| {
            el.child(
                div().w_full().child(
                    Input::new(&settings.preferred_audio_input)
                        .w_full()
                        .cleanable(true),
                ),
            )
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(TEXT_MUTED)
                    .child(i18n::translate(
                        locale,
                        Key::SettingsPreferredAudioLanguageHint,
                    )),
            )
        })
        .when(!preferred_languages_supported, |el| {
            el.child(capability_hint(locale, Key::CapabilityBackendUnsupported))
        })
        .child(section_label(i18n::translate(
            locale,
            Key::AudioNormalization,
        )))
        .when(normalization_supported, |el| {
            el.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(audio_norm_modes),
            )
        })
        .when(!normalization_supported, |el| {
            el.child(capability_hint(locale, Key::CapabilityBackendUnsupported))
        })
        // --- Audiophile Engine ---
        .child(section_label(i18n::translate(locale, Key::ReplayGain)))
        .when(replaygain_supported, |el| {
            el.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(replaygain_modes),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(TEXT)
                            .child(i18n::translate(locale, Key::ReplayGainPreamp)),
                    )
                    .child(replaygain_preamp_stepper),
            )
        })
        .when(!replaygain_supported, |el| {
            el.child(capability_hint(locale, Key::CapabilityBackendUnsupported))
        })
        .child(section_label(i18n::translate(locale, Key::GaplessAudio)))
        .when(gapless_supported, |el| {
            el.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(gapless_modes),
            )
        })
        .when(!gapless_supported, |el| {
            el.child(capability_hint(locale, Key::CapabilityBackendUnsupported))
        })
        .child(section_label(i18n::translate(locale, Key::AudioChannelMix)))
        .when(channel_mix_supported, |el| {
            el.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(channel_mix_modes),
            )
        })
        .when(!channel_mix_supported, |el| {
            el.child(capability_hint(locale, Key::CapabilityBackendUnsupported))
        })
        .child(section_label(i18n::translate(locale, Key::AudioCrossfade)))
        .when(crossfade_supported, |el| {
            el.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(TEXT_MUTED)
                            .child(i18n::translate(locale, Key::AudioCrossfadeHint)),
                    )
                    .child(crossfade_stepper),
            )
        })
        .when(!crossfade_supported, |el| {
            el.child(capability_hint(locale, Key::CapabilityBackendUnsupported))
        })
        .when(equalizer_supported, |el| {
            el.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(TEXT)
                            .child(i18n::translate(locale, Key::CustomEqPresets)),
                    )
                    .child(
                        modal_button(
                            "settings-eq-preset-save",
                            i18n::translate(locale, Key::SaveEqPreset),
                            false,
                            palette,
                        )
                        .h(px(22.))
                        .px(px(6.))
                        .text_size(px(10.))
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.open_save_eq_preset_modal(window, cx);
                        })),
                    ),
            )
            .child(div().flex().flex_col().gap(px(3.)).children(eq_preset_rows))
        })
        .when(!equalizer_supported, |el| {
            el.child(capability_hint(locale, Key::CapabilityBackendUnsupported))
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{format_audiophile_stepper_value, staged_eq_preset};
    use lumina_core::{AudioEqPreset, AudioEqualizer};

    #[test]
    fn crossfade_stepper_has_no_spurious_plus_sign() {
        assert_eq!(format_audiophile_stepper_value(0.0, " s", false), "0.0 s");
        assert_eq!(format_audiophile_stepper_value(2.5, " s", false), "2.5 s");
        assert_eq!(format_audiophile_stepper_value(3.0, " dB", true), "+3.0 dB");
        assert_eq!(
            format_audiophile_stepper_value(-1.5, " dB", true),
            "-1.5 dB"
        );
    }

    #[test]
    fn applying_eq_preset_only_stages_draft_and_cancel_leaves_live_eq_unchanged() {
        let live = AudioEqualizer {
            enabled: true,
            preset: AudioEqPreset::Flat,
            bands: [0.0; 10],
        };
        let bands = [1.5, 2.0, 2.5, 3.0, 2.0, 1.0, 0.0, -1.0, -1.5, -2.0];
        let staged = staged_eq_preset(live, bands);
        assert_eq!(staged.preset, AudioEqPreset::Custom);
        assert_eq!(staged.bands, bands);
        assert!(staged.enabled);
        // Discarding/cancelling the modal drops the draft and never touches
        // the live equalizer snapshot.
        assert_eq!(live.preset, AudioEqPreset::Flat);
        assert_eq!(live.bands, [0.0; 10]);
    }
}
