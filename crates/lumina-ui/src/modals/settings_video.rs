use super::*;

fn hwdec_label(locale: Locale, mode: HwDecMode) -> &'static str {
    match mode {
        HwDecMode::AutoSafe => i18n::translate(locale, Key::AutoSafe),
        HwDecMode::VaApi => i18n::translate(locale, Key::VaApi),
        HwDecMode::NvDec => i18n::translate(locale, Key::NvDec),
        HwDecMode::Vulkan => i18n::translate(locale, Key::VulkanVideo),
        HwDecMode::VideoToolbox => i18n::translate(locale, Key::VideoToolbox),
        HwDecMode::D3d11va => i18n::translate(locale, Key::D3d11va),
        HwDecMode::Off => i18n::translate(locale, Key::Software),
    }
}

/// Supported hwdec modes in canonical menu order; falls back to all modes
/// when backend capabilities were not reported.
fn available_hwdec_modes(capabilities: &HwDecCapabilities) -> Vec<HwDecMode> {
    capabilities.effective_modes()
}

pub(crate) fn render_video_tab(
    settings: &SettingsModal,
    locale: Locale,
    palette: UiPalette,
    hwdec_capabilities: &HwDecCapabilities,
    playback_capabilities: &PlaybackCapabilities,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let deinterlace_supported = capabilities::supports_feature_with_parity(
        playback_capabilities,
        None,
        BackendFeature::Deinterlace,
    );
    let tone_mapping_supported = capabilities::supports_feature_with_parity(
        playback_capabilities,
        None,
        BackendFeature::ToneMapping,
    );
    let deband_supported = capabilities::supports_feature_with_parity(
        playback_capabilities,
        None,
        BackendFeature::Deband,
    );
    let interpolation_supported = capabilities::supports_feature_with_parity(
        playback_capabilities,
        None,
        BackendFeature::Interpolation,
    );
    let shaders_supported = capabilities::supports_feature_with_parity(
        playback_capabilities,
        None,
        BackendFeature::GlslShaders,
    );
    let screenshots_supported = capabilities::supports_feature_with_parity(
        playback_capabilities,
        None,
        BackendFeature::Screenshot,
    );
    let selected_hwdec = hwdec_capabilities.resolve(settings.hwdec);
    let hwdec_modes = available_hwdec_modes(hwdec_capabilities)
        .into_iter()
        .enumerate()
        .map(|(index, mode)| {
            let selected = selected_hwdec == mode;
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

    div()
        .id("settings-panel-video")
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
        .child(section_label(i18n::translate(locale, Key::Deinterlace)))
        .when(deinterlace_supported, |el| {
            el.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(deinterlace_modes),
            )
        })
        .when(!deinterlace_supported, |el| {
            el.child(capability_hint(
                locale,
                capabilities::degrade_key_for_feature(BackendFeature::Deinterlace),
            ))
        })
        .child(section_label(i18n::translate(locale, Key::HdrToneMapping)))
        .when(tone_mapping_supported, |el| {
            el.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(tone_mapping_modes),
            )
        })
        .when(!tone_mapping_supported, |el| {
            el.child(capability_hint(
                locale,
                capabilities::degrade_key_for_feature(BackendFeature::ToneMapping),
            ))
        })
        .child(section_label(i18n::translate(locale, Key::Debanding)))
        .when(deband_supported, |el| {
            el.child(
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
        })
        .when(!deband_supported, |el| {
            el.child(capability_hint(
                locale,
                capabilities::degrade_key_for_feature(BackendFeature::Deband),
            ))
        })
        .child(section_label(i18n::translate(
            locale,
            Key::MotionInterpolation,
        )))
        .when(interpolation_supported, |el| {
            el.child(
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
        })
        .when(!interpolation_supported, |el| {
            el.child(capability_hint(
                locale,
                capabilities::degrade_key_for_feature(BackendFeature::Interpolation),
            ))
        })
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
        .child(section_label(i18n::translate(locale, Key::Shaders)))
        .when(shaders_supported, |el| {
            el.child(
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
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.import_shaders_dialog(cx);
                                    },
                                )),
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
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.rescan_shaders(cx);
                                    },
                                )),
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
                                            if let Some(Modal::Settings(settings)) = &mut this.modal
                                            {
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
        })
        .when(!shaders_supported, |el| {
            el.child(capability_hint(
                locale,
                capabilities::degrade_key_for_feature(BackendFeature::GlslShaders),
            ))
        })
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsScreenshots,
        )))
        .when(screenshots_supported, |el| {
            el.child(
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
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.pick_screenshot_folder(cx);
                                    },
                                )),
                            )
                            .child(
                                modal_button(
                                    "settings-screenshot-default",
                                    i18n::translate(locale, Key::Default),
                                    false,
                                    palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        cx.stop_propagation();
                                        if let Some(Modal::Settings(settings)) = &mut this.modal {
                                            settings.screenshot_directory = None;
                                        }
                                        cx.notify();
                                    },
                                )),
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
        })
        .when(!screenshots_supported, |el| {
            el.child(capability_hint(
                locale,
                capabilities::degrade_key_for_feature(BackendFeature::Screenshot),
            ))
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_hwdec_modes_filter_by_capabilities_and_fallback_to_all() {
        let macos = lumina_core::HwDecCapabilities {
            modes: vec![HwDecMode::AutoSafe, HwDecMode::VideoToolbox, HwDecMode::Off],
        };
        assert_eq!(
            available_hwdec_modes(&macos),
            vec![HwDecMode::AutoSafe, HwDecMode::VideoToolbox, HwDecMode::Off]
        );
        assert_eq!(macos.resolve(HwDecMode::VaApi), HwDecMode::AutoSafe);

        let empty = lumina_core::HwDecCapabilities::default();
        assert_eq!(available_hwdec_modes(&empty), HwDecMode::ALL.to_vec());
    }

    #[test]
    fn video_tab_uses_feature_specific_degrade_notices_for_sw_renderer() {
        let desktop = PlaybackCapabilities::default();
        let features = [
            BackendFeature::Deinterlace,
            BackendFeature::ToneMapping,
            BackendFeature::Deband,
            BackendFeature::Interpolation,
            BackendFeature::GlslShaders,
        ];
        assert!(capabilities::degrade_keys_for_missing_features(&desktop, &features).is_empty());

        let mut sw = PlaybackCapabilities::default();
        sw.features.retain(|feature| {
            !matches!(
                feature,
                BackendFeature::ToneMapping
                    | BackendFeature::Deband
                    | BackendFeature::Interpolation
                    | BackendFeature::GlslShaders
            )
        });
        assert_eq!(
            capabilities::degrade_keys_for_missing_features(&sw, &features),
            vec![
                Key::CapabilityBackendUnsupported,
                Key::ExemptDebandUnavailable,
                Key::ExemptInterpolationUnavailable,
                Key::ExemptShadersUnavailable,
            ]
        );
    }
}
