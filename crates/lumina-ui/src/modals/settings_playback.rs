use super::*;

const VOLUME_PRESETS: &[f64] = &[25.0, 50.0, 75.0, 100.0, 125.0, 150.0];

fn hwdec_label(locale: Locale, mode: HwDecMode) -> &'static str {
    match mode {
        HwDecMode::AutoSafe => i18n::translate(locale, Key::AutoSafe),
        HwDecMode::VaApi => i18n::translate(locale, Key::VaApi),
        HwDecMode::NvDec => i18n::translate(locale, Key::NvDec),
        HwDecMode::Vulkan => i18n::translate(locale, Key::VulkanVideo),
        HwDecMode::Off => i18n::translate(locale, Key::Software),
    }
}

pub(crate) fn render_playback_tab(
    settings: &SettingsModal,
    locale: Locale,
    palette: UiPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let hwdec_modes = HwDecMode::ALL
        .into_iter()
        .enumerate()
        .map(|(index, mode)| {
            let selected = settings.hwdec == mode;
            choice_button(
                ("settings-hwdec", index),
                hwdec_label(locale, mode),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.hwdec = mode;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let deinterlace_modes = DeinterlaceMode::ALL
        .into_iter()
        .enumerate()
        .map(|(index, mode)| {
            let selected = settings.deinterlace == mode;
            choice_button(
                ("settings-deinterlace", index),
                i18n::deinterlace_label(locale, mode),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.deinterlace = mode;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let tone_mapping_modes = ToneMappingMode::ALL
        .into_iter()
        .enumerate()
        .map(|(index, mode)| {
            let selected = settings.tone_mapping == mode;
            choice_button(
                ("settings-tone-mapping", index),
                i18n::tone_mapping_label(locale, mode),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.tone_mapping = mode;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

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

    let repeat_modes = RepeatMode::ALL
        .into_iter()
        .enumerate()
        .map(|(index, mode)| {
            let selected = settings.repeat_mode == mode;
            choice_button(
                ("settings-repeat", index),
                i18n::repeat_label(locale, mode),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.repeat_mode = mode;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let volume_presets = VOLUME_PRESETS
        .iter()
        .copied()
        .map(|preset| {
            let selected = (settings.volume - preset).abs() < 0.01;
            choice_button(
                ("settings-volume", preset as usize),
                format!("{preset:.0}%"),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.volume = preset;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let speed_presets = SPEED_PRESETS
        .iter()
        .copied()
        .enumerate()
        .map(|(index, preset)| {
            let selected = (settings.speed - preset).abs() < 0.005;
            choice_button(
                ("settings-speed", index),
                format_speed(preset),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.speed = preset;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let screenshot_directory = screenshot_dir(&ScreenshotConfig {
        directory: settings.screenshot_directory.clone(),
        format: settings.screenshot_format,
    });
    let screenshot_formats = [ScreenshotFormat::Png, ScreenshotFormat::Jpeg]
        .into_iter()
        .enumerate()
        .map(|(index, format)| {
            let selected = settings.screenshot_format == format;
            let label = match format {
                ScreenshotFormat::Png => "PNG",
                ScreenshotFormat::Jpeg => "JPEG",
            };
            choice_button(
                ("settings-screenshot-format", index),
                label,
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.screenshot_format = format;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let chapter_skip_modes = SkipChapterMode::ALL
        .into_iter()
        .enumerate()
        .map(|(index, mode)| {
            let selected = settings.chapter_skip_mode == mode;
            choice_button(
                ("settings-chapter-skip-mode", index),
                i18n::skip_chapter_mode_label(locale, mode),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.chapter_skip_mode = mode;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let active_shader_rows = settings
        .active_shaders
        .iter()
        .enumerate()
        .map(|(index, shader)| {
            let mut row = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.))
                .px(px(8.))
                .py(px(4.))
                .rounded_md()
                .bg(hsla(0.0, 0.0, 1.0, 0.05))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .text_size(px(11.))
                        .text_color(TEXT)
                        .child(format!("{}. {}", index + 1, shader)),
                );
            if index > 0 {
                row = row.child(
                    modal_button(
                        ("shader-move-up", index),
                        i18n::translate(locale, Key::ShadersMoveUp),
                        false,
                        palette,
                    )
                    .h(px(22.))
                    .px(px(6.))
                    .text_size(px(10.))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(Modal::Settings(settings)) = &mut this.modal
                            && index > 0
                            && index < settings.active_shaders.len()
                        {
                            settings.active_shaders.swap(index, index - 1);
                        }
                        cx.notify();
                    })),
                );
            }
            if index + 1 < settings.active_shaders.len() {
                row = row.child(
                    modal_button(
                        ("shader-move-down", index),
                        i18n::translate(locale, Key::ShadersMoveDown),
                        false,
                        palette,
                    )
                    .h(px(22.))
                    .px(px(6.))
                    .text_size(px(10.))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(Modal::Settings(settings)) = &mut this.modal
                            && index + 1 < settings.active_shaders.len()
                        {
                            settings.active_shaders.swap(index, index + 1);
                        }
                        cx.notify();
                    })),
                );
            }
            row.child(
                modal_button(
                    ("shader-remove", index),
                    i18n::translate(locale, Key::ShadersRemove),
                    false,
                    palette,
                )
                .h(px(22.))
                .px(px(6.))
                .text_size(px(10.))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(Modal::Settings(settings)) = &mut this.modal
                        && index < settings.active_shaders.len()
                    {
                        settings.active_shaders.remove(index);
                    }
                    cx.notify();
                })),
            )
            .into_any_element()
        })
        .collect::<Vec<_>>();

    let discovered_shader_rows = if settings.discovered_shaders.is_empty() {
        vec![
            div()
                .text_size(px(11.))
                .text_color(TEXT_MUTED)
                .px(px(8.))
                .py(px(4.))
                .child(i18n::translate(locale, Key::ShadersNoDiscovered))
                .into_any_element(),
        ]
    } else {
        settings
            .discovered_shaders
            .iter()
            .enumerate()
            .map(|(index, path)| {
                let path_string = path.to_string_lossy().into_owned();
                let active = settings.active_shaders.contains(&path_string);
                let label = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path_string.clone());
                choice_button(("shader-discovered", index), label, active, palette)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let mut added = false;
                        if let Some(Modal::Settings(settings)) = &mut this.modal {
                            if let Some(position) = settings
                                .active_shaders
                                .iter()
                                .position(|candidate| candidate == &path_string)
                            {
                                settings.active_shaders.remove(position);
                            } else if is_shader_path(std::path::Path::new(&path_string)) {
                                settings.active_shaders.push(path_string.clone());
                                added = true;
                            }
                        }
                        if added && this.is_software_renderer() {
                            this.osd.show(
                                i18n::translate(this.locale, Key::ShadersSoftwareNote),
                                Instant::now(),
                            );
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect::<Vec<_>>()
    };

    let preset_rows = if settings.shader_presets.is_empty() {
        vec![
            div()
                .text_size(px(11.))
                .text_color(TEXT_MUTED)
                .px(px(8.))
                .py(px(4.))
                .child(i18n::translate(locale, Key::NoShaderPresets))
                .into_any_element(),
        ]
    } else {
        settings
            .shader_presets
            .iter()
            .enumerate()
            .map(|(index, preset)| {
                let name = preset.name.clone();
                let delete_name = preset.name.clone();
                let shaders = preset.shaders.clone();
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.))
                    .px(px(8.))
                    .py(px(3.))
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
                        modal_button(
                            ("shader-preset-apply", index),
                            i18n::translate(locale, Key::ShaderPresetApply),
                            false,
                            palette,
                        )
                        .h(px(22.))
                        .px(px(6.))
                        .text_size(px(10.))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let mut applied = false;
                            if let Some(Modal::Settings(settings)) = &mut this.modal {
                                settings.active_shaders = shaders.clone();
                                applied = !shaders.is_empty();
                            }
                            if applied && this.is_software_renderer() {
                                this.osd.show(
                                    i18n::translate(this.locale, Key::ShadersSoftwareNote),
                                    Instant::now(),
                                );
                            }
                            cx.notify();
                        })),
                    )
                    .child(
                        modal_button(
                            ("shader-preset-delete", index),
                            i18n::translate(locale, Key::ShaderPresetDelete),
                            false,
                            palette,
                        )
                        .h(px(22.))
                        .px(px(6.))
                        .text_size(px(10.))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(Modal::Settings(settings)) = &mut this.modal {
                                settings.shader_presets.retain(|candidate| {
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

    // --- Profiles & Workflow ---
    let starter_profile_chips = lumina_core::starter_templates()
        .into_iter()
        .enumerate()
        .map(|(index, template)| {
            let exists = settings
                .profiles
                .iter()
                .any(|profile| profile.name.eq_ignore_ascii_case(&template.name));
            let label = locale.fmt(Key::ProfileAddStarter, &[&template.name]);
            choice_button(("settings-profile-starter", index), label, exists, palette).on_click(
                cx.listener(move |this, _, _, cx| {
                    if let Some(Modal::Settings(settings)) = &mut this.modal
                        && !settings
                            .profiles
                            .iter()
                            .any(|profile| profile.name.eq_ignore_ascii_case(&template.name))
                    {
                        settings.profiles.push(template.clone());
                    }
                    cx.notify();
                }),
            )
        })
        .collect::<Vec<_>>();
    let profile_rows = if settings.profiles.is_empty() {
        vec![
            div()
                .text_size(px(11.))
                .text_color(TEXT_MUTED)
                .px(px(8.))
                .py(px(4.))
                .child(i18n::translate(locale, Key::ProfilesNone))
                .into_any_element(),
        ]
    } else {
        settings
            .profiles
            .iter()
            .enumerate()
            .map(|(index, profile)| {
                let name = profile.name.clone();
                let detail = if profile.is_manual_only() {
                    i18n::translate(locale, Key::ProfileManualOnly).to_string()
                } else {
                    locale.fmt(
                        Key::ProfileConditionsCount,
                        &[&profile.specificity().to_string()],
                    )
                };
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
                        div()
                            .flex_shrink_0()
                            .text_size(px(10.))
                            .text_color(TEXT_MUTED)
                            .child(detail),
                    )
                    .child(
                        modal_button(
                            ("settings-profile-remove", index),
                            i18n::translate(locale, Key::ProfileRemove),
                            false,
                            palette,
                        )
                        .h(px(22.))
                        .px(px(6.))
                        .text_size(px(10.))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(Modal::Settings(settings)) = &mut this.modal
                                && index < settings.profiles.len()
                            {
                                settings.profiles.remove(index);
                            }
                            cx.notify();
                        })),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>()
    };
    let hold_speed_chips = [1.25_f64, 1.5, 2.0, 2.5, 3.0, 4.0]
        .into_iter()
        .enumerate()
        .map(|(index, preset)| {
            let selected = (settings.hold_speed - preset).abs() < 0.005;
            choice_button(
                ("settings-hold-speed", index),
                format_speed(preset),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.hold_speed = preset;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    div()
        .id("settings-panel-playback")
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
            Key::SettingsHardwareDecoding,
        )))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(hwdec_modes),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .py(px(2.))
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(TEXT)
                        .child(i18n::translate(locale, Key::SettingsResumePlayback)),
                )
                .child(
                    Switch::new("settings-resume")
                        .checked(settings.resume_playback)
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            if let Some(Modal::Settings(settings)) = &mut this.modal {
                                settings.resume_playback = *checked;
                            }
                            cx.notify();
                        })),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .py(px(2.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(TEXT)
                                .child(i18n::translate(locale, Key::SettingsSeekThumbnails)),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(TEXT_MUTED)
                                .child(i18n::translate(locale, Key::SettingsSeekThumbnailsHint)),
                        ),
                )
                .child(
                    Switch::new("settings-seek-thumbnails")
                        .checked(settings.seek_thumbnails)
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            if let Some(Modal::Settings(settings)) = &mut this.modal {
                                settings.seek_thumbnails = *checked;
                            }
                            cx.notify();
                        })),
                ),
        )
        // --- Library Watch, Grid, Gestures & Tray ---
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .py(px(2.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(TEXT)
                                .child(i18n::translate(locale, Key::SettingsLibraryAutoWatch)),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(TEXT_MUTED)
                                .child(i18n::translate(locale, Key::SettingsLibraryAutoWatchHint)),
                        ),
                )
                .child(
                    Switch::new("settings-library-auto-watch")
                        .checked(settings.library_auto_watch)
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            if let Some(Modal::Settings(settings)) = &mut this.modal {
                                settings.library_auto_watch = *checked;
                            }
                            cx.notify();
                        })),
                ),
        )
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsInputGestures,
        )))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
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
                                .child(i18n::translate(locale, Key::SettingsSwipeSeek)),
                        )
                        .child(
                            Switch::new("settings-input-swipe-seek")
                                .checked(settings.input_swipe_seek)
                                .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                                        settings.input_swipe_seek = *checked;
                                    }
                                    cx.notify();
                                })),
                        ),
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
                                .child(i18n::translate(locale, Key::SettingsPinchZoom)),
                        )
                        .child(
                            Switch::new("settings-input-pinch-zoom")
                                .checked(settings.input_pinch_zoom)
                                .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                                        settings.input_pinch_zoom = *checked;
                                    }
                                    cx.notify();
                                })),
                        ),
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
                                .child(i18n::translate(locale, Key::SettingsRightDragGestures)),
                        )
                        .child(
                            Switch::new("settings-input-right-drag")
                                .checked(settings.input_right_drag_gestures)
                                .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                                        settings.input_right_drag_gestures = *checked;
                                    }
                                    cx.notify();
                                })),
                        ),
                ),
        )
        .child(section_label(i18n::translate(locale, Key::SettingsRepeat)))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(repeat_modes),
        )
        .child(section_label(i18n::translate(locale, Key::SettingsVolume)))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(volume_presets),
        )
        .child(section_label(i18n::translate(locale, Key::SettingsSpeed)))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(speed_presets),
        )
        .child(section_label(i18n::translate(locale, Key::Deinterlace)))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(deinterlace_modes),
        )
        .child(section_label(i18n::translate(locale, Key::HdrToneMapping)))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(tone_mapping_modes),
        )
        .child(section_label(i18n::translate(
            locale,
            Key::AudioNormalization,
        )))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(audio_norm_modes),
        )
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsScreenshots,
        )))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_size(px(11.5))
                                .text_color(TEXT_MUTED)
                                .child(screenshot_directory.display().to_string()),
                        )
                        .child(
                            modal_button(
                                "settings-screenshot-browse",
                                i18n::translate(locale, Key::ChooseFolder),
                                false,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.pick_screenshot_folder(cx);
                            })),
                        )
                        .child(
                            modal_button(
                                "settings-screenshot-default",
                                i18n::translate(locale, Key::Default),
                                false,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                if let Some(Modal::Settings(settings)) = &mut this.modal {
                                    settings.screenshot_directory = None;
                                }
                                cx.notify();
                            })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(TEXT_MUTED)
                                .child(i18n::translate(locale, Key::Format)),
                        )
                        .children(screenshot_formats),
                ),
        )
        .child(section_label(i18n::translate(locale, Key::Debanding)))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .py(px(2.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(TEXT)
                                .child(i18n::translate(locale, Key::Debanding)),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(TEXT_MUTED)
                                .child(i18n::translate(locale, Key::DebandingHint)),
                        ),
                )
                .child(
                    Switch::new("settings-deband")
                        .checked(settings.deband)
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            if let Some(Modal::Settings(settings)) = &mut this.modal {
                                settings.deband = *checked;
                            }
                            cx.notify();
                        })),
                ),
        )
        .child(section_label(i18n::translate(
            locale,
            Key::MotionInterpolation,
        )))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .py(px(2.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(TEXT)
                                .child(i18n::translate(locale, Key::MotionInterpolation)),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(TEXT_MUTED)
                                .child(i18n::translate(locale, Key::MotionInterpolationHint)),
                        ),
                )
                .child(
                    Switch::new("settings-interpolation")
                        .checked(settings.interpolation)
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            if let Some(Modal::Settings(settings)) = &mut this.modal {
                                settings.interpolation = *checked;
                            }
                            cx.notify();
                        })),
                ),
        )
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsPreferredAudioLanguage,
        )))
        .child(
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
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsChapterSkip,
        )))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(chapter_skip_modes),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(TEXT_MUTED)
                        .child(i18n::translate(locale, Key::SettingsChapterIntroPatterns)),
                )
                .child(
                    Input::new(&settings.chapter_skip_intro)
                        .w_full()
                        .cleanable(true),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(TEXT_MUTED)
                        .child(i18n::translate(locale, Key::SettingsChapterOutroPatterns)),
                )
                .child(
                    Input::new(&settings.chapter_skip_outro)
                        .w_full()
                        .cleanable(true),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(TEXT_MUTED)
                        .child(i18n::translate(locale, Key::SettingsChapterPatternsHint)),
                ),
        )
        .child(section_label(i18n::translate(locale, Key::Shaders)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(TEXT_MUTED)
                        .child(i18n::translate(locale, Key::ShadersDirectory)),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_size(px(11.))
                                .text_color(TEXT_MUTED)
                                .child(shaders_dir().display().to_string()),
                        )
                        .child(
                            modal_button(
                                "settings-shaders-import",
                                i18n::translate(locale, Key::ShadersImport),
                                false,
                                palette,
                            )
                            .h(px(24.))
                            .px(px(8.))
                            .text_size(px(10.5))
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.import_shaders_dialog(cx);
                            })),
                        )
                        .child(
                            modal_button(
                                "settings-shaders-rescan",
                                i18n::translate(locale, Key::ShadersRescan),
                                false,
                                palette,
                            )
                            .h(px(24.))
                            .px(px(8.))
                            .text_size(px(10.5))
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.rescan_shaders(cx);
                            })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(6.))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(TEXT)
                                .child(i18n::translate(locale, Key::ShadersActiveStack)),
                        )
                        .when(!settings.active_shaders.is_empty(), |el| {
                            el.child(
                                modal_button(
                                    "settings-shaders-clear",
                                    i18n::translate(locale, Key::ShadersClearAll),
                                    false,
                                    palette,
                                )
                                .h(px(22.))
                                .px(px(6.))
                                .text_size(px(10.))
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        if let Some(Modal::Settings(settings)) = &mut this.modal {
                                            settings.active_shaders.clear();
                                        }
                                        cx.notify();
                                    },
                                )),
                            )
                        }),
                )
                .when(settings.active_shaders.is_empty(), |el| {
                    el.child(
                        div()
                            .text_size(px(11.))
                            .text_color(TEXT_MUTED)
                            .px(px(8.))
                            .py(px(4.))
                            .child(i18n::translate(locale, Key::ShadersActiveEmpty)),
                    )
                })
                .children(active_shader_rows)
                .child(
                    div()
                        .pt(px(4.))
                        .text_size(px(11.5))
                        .text_color(TEXT)
                        .child(i18n::translate(locale, Key::ShadersDiscovered)),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(4.))
                        .children(discovered_shader_rows),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(6.))
                        .pt(px(4.))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(TEXT)
                                .child(i18n::translate(locale, Key::ShaderPresets)),
                        )
                        .child(
                            modal_button(
                                "settings-shader-preset-save",
                                i18n::translate(locale, Key::ShaderPresetSaveCurrent),
                                false,
                                palette,
                            )
                            .h(px(22.))
                            .px(px(6.))
                            .text_size(px(10.))
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.open_save_shader_preset_modal(window, cx);
                                },
                            )),
                        ),
                )
                .children(preset_rows),
        )
        // --- Audiophile Engine ---
        .child(section_label(i18n::translate(locale, Key::ReplayGain)))
        .child(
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
        .child(section_label(i18n::translate(locale, Key::GaplessAudio)))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(gapless_modes),
        )
        .child(section_label(i18n::translate(locale, Key::AudioChannelMix)))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(channel_mix_modes),
        )
        .child(section_label(i18n::translate(locale, Key::AudioCrossfade)))
        .child(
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
        // --- Profiles & Workflow ---
        .child(section_label(i18n::translate(locale, Key::Profiles)))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .py(px(2.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(TEXT)
                                .child(i18n::translate(locale, Key::ProfilesAuto)),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(TEXT_MUTED)
                                .child(i18n::translate(locale, Key::ProfilesAutoHint)),
                        ),
                )
                .child(
                    Switch::new("settings-auto-profiles")
                        .checked(settings.auto_profiles_enabled)
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            if let Some(Modal::Settings(settings)) = &mut this.modal {
                                settings.auto_profiles_enabled = *checked;
                            }
                            cx.notify();
                        })),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .py(px(2.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(TEXT)
                                .child(i18n::translate(locale, Key::SettingsHoldSpace2x)),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(TEXT_MUTED)
                                .child(i18n::translate(locale, Key::SettingsHoldSpace2xHint)),
                        ),
                )
                .child(
                    Switch::new("settings-hold-space")
                        .checked(settings.hold_space_2x)
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            if let Some(Modal::Settings(settings)) = &mut this.modal {
                                settings.hold_space_2x = *checked;
                            }
                            cx.notify();
                        })),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(TEXT_MUTED)
                        .child(i18n::translate(locale, Key::SettingsHoldSpeed)),
                )
                .children(hold_speed_chips),
        )
        .child(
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
                        .child(i18n::translate(locale, Key::ProfilesStarters)),
                )
                .child(
                    modal_button(
                        "settings-profile-save-current",
                        i18n::translate(locale, Key::ProfileSaveCurrent),
                        false,
                        palette,
                    )
                    .h(px(22.))
                    .px(px(6.))
                    .text_size(px(10.))
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.open_save_profile_modal(window, cx);
                    })),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(4.))
                .children(starter_profile_chips),
        )
        .child(div().flex().flex_col().gap(px(3.)).children(profile_rows))
        // --- Library Watch, Grid, Gestures & Tray ---
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsAdvancedMpv,
        )))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(TEXT_MUTED)
                        .child(i18n::translate(locale, Key::SettingsExtraMpvOptions)),
                )
                .child(
                    Input::new(&settings.extra_mpv_options_input)
                        .w_full()
                        .cleanable(true),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(TEXT_MUTED)
                        .child(i18n::translate(locale, Key::SettingsExtraMpvOptionsHint)),
                ),
        )
        .into_any_element()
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

#[cfg(test)]
mod tests {
    use super::format_audiophile_stepper_value;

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
}
