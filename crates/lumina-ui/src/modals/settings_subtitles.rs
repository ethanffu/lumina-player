use super::*;

const CODEPAGES: &[&str] = &["auto", "utf-8", "gb18030", "big5", "shift_jis"];
// --- Subtitle Study Tools ---
const EXTRA_SUBTITLE_CODEPAGES: &[&str] = &["euc-kr", "windows-1252"];
const DELAY_STEPS: &[f64] = &[0.05, 0.1, 0.25, 0.5];
const SUB_COLOR_PRESETS: &[(&str, Key, u32)] = &[
    ("#FFFFFF", Key::SubColorWhite, 0xffffff),
    ("#FFE066", Key::SubColorWarmYellow, 0xffe066),
    ("#7DD3FC", Key::SubColorSky, 0x7dd3fc),
    ("#86EFAC", Key::SubColorMint, 0x86efac),
];
const SUB_BORDER_SIZE_PRESETS: &[f32] = &[0.0, 1.5, 2.5, 4.0];
const SUB_BG_OPACITY_PRESETS: &[f32] = &[0.0, 0.35, 0.60, 0.80];
const SUB_SCALE_PRESETS: &[f32] = &[0.75, 1.0, 1.25, 1.5];
const SUB_POS_PRESETS: &[u8] = &[85, 92, 100];
// --- Subtitle Study Tools ---
const SECONDARY_POS_PRESETS: &[u8] = &[5, 10, 15, 25];

pub(crate) fn render_subtitles_tab(
    settings: &SettingsModal,
    locale: Locale,
    palette: UiPalette,
    playback_capabilities: &PlaybackCapabilities,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let external_subtitles_supported =
        capabilities::supports_feature(playback_capabilities, BackendFeature::ExternalSubtitles);
    let online_subtitle_search_supported =
        capabilities::online_subtitle_search_available_with(playback_capabilities);
    let style_supported =
        capabilities::supports_feature(playback_capabilities, BackendFeature::SubtitleStyle);
    let secondary_subtitle_supported =
        capabilities::supports_feature(playback_capabilities, BackendFeature::SecondarySubtitle);
    let preferred_languages_supported =
        capabilities::supports_feature(playback_capabilities, BackendFeature::PreferredLanguages);
    let codepage_supported =
        capabilities::supports_feature(playback_capabilities, BackendFeature::SubtitleCodepage);
    let subtitle_delay_supported =
        capabilities::supports_feature(playback_capabilities, BackendFeature::SubtitleDelay);
    let codepages = CODEPAGES
        .iter()
        .chain(EXTRA_SUBTITLE_CODEPAGES.iter())
        .copied()
        .enumerate()
        .map(|(index, codepage)| {
            let selected = lumina_core::normalize_codepage(&settings.subtitle_codepage)
                == lumina_core::normalize_codepage(codepage);
            choice_button(
                ("settings-codepage", index),
                i18n::subtitle_codepage_label(locale, codepage),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.subtitle_codepage = codepage.to_string();
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let delay_steps = DELAY_STEPS
        .iter()
        .copied()
        .enumerate()
        .map(|(index, step)| {
            let selected = (settings.subtitle_delay_step - step).abs() < 1e-6;
            choice_button(
                ("settings-delay-step", index),
                format!("{step}s"),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.subtitle_delay_step = step;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let primary_stepper = render_stepper(
        "settings-font-size-minus",
        "settings-font-size-plus",
        settings.subtitle_font_size,
        (2.0, 12.0, 160.0),
        palette,
        cx,
        |settings, value| {
            settings.subtitle_font_size = value.clamp(12.0, 160.0);
        },
    );
    let secondary_stepper = render_stepper(
        "settings-secondary-font-size-minus",
        "settings-secondary-font-size-plus",
        settings.subtitle_secondary_font_size,
        (2.0, 10.0, 160.0),
        palette,
        cx,
        |settings, value| {
            settings.subtitle_secondary_font_size = value.clamp(10.0, 160.0);
        },
    );

    let color_swatches = SUB_COLOR_PRESETS
        .iter()
        .copied()
        .enumerate()
        .map(|(index, (hex, label_key, color_u32))| {
            let selected = settings.subtitle_color.eq_ignore_ascii_case(hex);
            div()
                .id(("settings-sub-color", index))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(3.))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                        settings.subtitle_color = hex.to_string();
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .size(px(24.))
                        .rounded_full()
                        .bg(rgb(color_u32))
                        .border_2()
                        .border_color(if selected {
                            palette.accent
                        } else {
                            hsla(0.0, 0.0, 1.0, 0.22)
                        })
                        .when(selected, |el| el.shadow_lg()),
                )
                .child(
                    div()
                        .text_size(px(10.))
                        .text_color(if selected { TEXT } else { TEXT_MUTED })
                        .child(i18n::translate(locale, label_key)),
                )
                .into_any_element()
        })
        .collect::<Vec<_>>();

    let border_chips = SUB_BORDER_SIZE_PRESETS
        .iter()
        .copied()
        .enumerate()
        .map(|(index, size)| {
            let selected = (settings.subtitle_border_size - size).abs() < 0.05;
            let label = if size == 0.0 {
                "0".to_string()
            } else {
                format!("{size:.1}")
            };
            choice_button(("settings-sub-border", index), label, selected, palette).on_click(
                cx.listener(move |this, _, _, cx| {
                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                        settings.subtitle_border_size = size;
                    }
                    cx.notify();
                }),
            )
        })
        .collect::<Vec<_>>();

    let bg_opacity_chips = SUB_BG_OPACITY_PRESETS
        .iter()
        .copied()
        .enumerate()
        .map(|(index, opacity)| {
            let selected = (settings.subtitle_bg_opacity - opacity).abs() < 0.02;
            choice_button(
                ("settings-sub-bg-opacity", index),
                format!("{:.0}%", opacity * 100.0),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.subtitle_bg_opacity = opacity;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let scale_chips = SUB_SCALE_PRESETS
        .iter()
        .copied()
        .enumerate()
        .map(|(index, scale)| {
            let selected = (settings.subtitle_scale - scale).abs() < 0.02;
            choice_button(
                ("settings-sub-scale", index),
                format!("{:.0}%", scale * 100.0),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.subtitle_scale = scale;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let pos_chips = SUB_POS_PRESETS
        .iter()
        .copied()
        .enumerate()
        .map(|(index, pos)| {
            let selected = settings.subtitle_pos == pos;
            choice_button(
                ("settings-sub-pos", index),
                format!("{pos}%"),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.subtitle_pos = pos;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    div()
        .id("settings-panel-subtitles")
        .flex_1()
        .min_h(px(0.))
        .overflow_y_scroll()
        .px(px(18.))
        .pb(px(12.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(if external_subtitles_supported {
                            TEXT
                        } else {
                            TEXT_MUTED
                        })
                        .child(i18n::translate(locale, Key::SettingsAutoLoadSubs)),
                )
                .when(external_subtitles_supported, |el| {
                    el.child(
                        Switch::new("settings-sub-auto-load")
                            .checked(settings.subtitle_auto_load)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                if let Some(Modal::Settings(settings)) = &mut this.modal {
                                    settings.subtitle_auto_load = *checked;
                                }
                                cx.notify();
                            })),
                    )
                }),
        )
        .when(!external_subtitles_supported, |el| {
            el.child(capability_hint(locale, Key::CapabilityBackendUnsupported))
        })
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsSubtitleFont,
        )))
        .when(style_supported, |el| {
            el.child(
                div()
                    .w_full()
                    .child(Input::new(&settings.subtitle_font).w_full().cleanable(true)),
            )
        })
        .when(!style_supported, |el| {
            el.child(capability_hint(locale, Key::CapabilityBackendUnsupported))
        })
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsPreferredSubtitleLanguage,
        )))
        .when(preferred_languages_supported, |el| {
            el.child(
                div().w_full().child(
                    Input::new(&settings.preferred_subtitle_input)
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
                        Key::SettingsPreferredSubtitleLanguageHint,
                    )),
            )
        })
        .when(!preferred_languages_supported, |el| {
            el.child(capability_hint(locale, Key::CapabilityBackendUnsupported))
        })
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsFontSizes,
        )))
        .when(style_supported, |el| {
            el.child(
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
                            .child(i18n::translate(locale, Key::SettingsPrimary)),
                    )
                    .child(primary_stepper),
            )
            .when(secondary_subtitle_supported, |el| {
                el.child(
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
                                .child(i18n::translate(locale, Key::SettingsSecondary)),
                        )
                        .child(secondary_stepper),
                )
            })
        })
        .when(!style_supported, |el| {
            el.child(capability_hint(locale, Key::CapabilityBackendUnsupported))
        })
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsCodepage,
        )))
        .when(codepage_supported, |el| {
            el.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(codepages),
            )
        })
        .when(!codepage_supported, |el| {
            el.child(capability_hint(locale, Key::CapabilityBackendUnsupported))
        })
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsDelayStep,
        )))
        .when(subtitle_delay_supported, |el| {
            el.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(delay_steps),
            )
        })
        .when(!subtitle_delay_supported, |el| {
            el.child(capability_hint(locale, Key::CapabilityBackendUnsupported))
        })
        .when(style_supported, |el| {
            el.child(section_label(i18n::translate(
                locale,
                Key::SettingsSubtitleColor,
            )))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(14.))
                    .children(color_swatches),
            )
            .child(section_label(i18n::translate(
                locale,
                Key::SettingsSubtitleBorderSize,
            )))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(border_chips),
            )
            .child(section_label(i18n::translate(
                locale,
                Key::SettingsSubtitleBorderColor,
            )))
            .child(
                div().w_full().child(
                    Input::new(&settings.subtitle_border_color_input)
                        .w_full()
                        .cleanable(true),
                ),
            )
            .child(section_label(i18n::translate(
                locale,
                Key::SettingsSubtitleBgOpacity,
            )))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(bg_opacity_chips),
            )
            .child(section_label(i18n::translate(
                locale,
                Key::SettingsSubtitleScale,
            )))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(scale_chips),
            )
            .child(section_label(i18n::translate(
                locale,
                Key::SettingsSubtitlePosition,
            )))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(pos_chips),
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
                            .child(i18n::translate(locale, Key::SettingsSubtitleBold)),
                    )
                    .child(
                        Switch::new("settings-sub-bold")
                            .checked(settings.subtitle_bold)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                if let Some(Modal::Settings(settings)) = &mut this.modal {
                                    settings.subtitle_bold = *checked;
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
                            .text_size(px(12.5))
                            .text_color(TEXT)
                            .child(i18n::translate(locale, Key::SettingsSubtitleOverrideAss)),
                    )
                    .child(
                        Switch::new("settings-sub-override-ass")
                            .checked(settings.subtitle_override_ass)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                if let Some(Modal::Settings(settings)) = &mut this.modal {
                                    settings.subtitle_override_ass = *checked;
                                }
                                cx.notify();
                            })),
                    ),
            )
            // --- Subtitle Study Tools ---
        })
        .when(!style_supported, |el| {
            el.child(capability_hint(locale, Key::CapabilityBackendUnsupported))
        })
        .when(style_supported && secondary_subtitle_supported, |el| {
            el.child(section_label(i18n::translate(
                locale,
                Key::SettingsSecondaryColor,
            )))
            .child(
                div().flex().flex_row().flex_wrap().gap(px(14.)).children(
                    SUB_COLOR_PRESETS
                        .iter()
                        .copied()
                        .enumerate()
                        .map(|(index, (hex, label_key, color_u32))| {
                            let selected =
                                settings.subtitle_secondary_color.eq_ignore_ascii_case(hex);
                            div()
                                .id(("settings-secondary-sub-color", index))
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(3.))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                                        settings.subtitle_secondary_color = hex.to_string();
                                    }
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .size(px(24.))
                                        .rounded_full()
                                        .bg(rgb(color_u32))
                                        .border_2()
                                        .border_color(if selected {
                                            palette.accent
                                        } else {
                                            hsla(0.0, 0.0, 1.0, 0.22)
                                        })
                                        .when(selected, |el| el.shadow_lg()),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.))
                                        .text_color(if selected { TEXT } else { TEXT_MUTED })
                                        .child(i18n::translate(locale, label_key)),
                                )
                                .into_any_element()
                        })
                        .collect::<Vec<_>>(),
                ),
            )
            .child(section_label(i18n::translate(
                locale,
                Key::SettingsSecondaryPosition,
            )))
            .child(
                div().flex().flex_row().flex_wrap().gap(px(6.)).children(
                    SECONDARY_POS_PRESETS
                        .iter()
                        .copied()
                        .enumerate()
                        .map(|(index, pos)| {
                            let selected = settings.subtitle_secondary_pos == pos;
                            choice_button(
                                ("settings-secondary-sub-pos", index),
                                format!("{pos}%"),
                                selected,
                                palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                                        settings.subtitle_secondary_pos = pos;
                                    }
                                    cx.notify();
                                },
                            ))
                        })
                        .collect::<Vec<_>>(),
                ),
            )
            .child(section_label(i18n::translate(
                locale,
                Key::SettingsSecondaryScale,
            )))
            .child(
                div().flex().flex_row().flex_wrap().gap(px(6.)).children(
                    SUB_SCALE_PRESETS
                        .iter()
                        .copied()
                        .enumerate()
                        .map(|(index, scale)| {
                            let selected = (settings.subtitle_secondary_scale - scale).abs() < 0.02;
                            choice_button(
                                ("settings-secondary-sub-scale", index),
                                format!("{:.0}%", scale * 100.0),
                                selected,
                                palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                                        settings.subtitle_secondary_scale = scale;
                                    }
                                    cx.notify();
                                },
                            ))
                        })
                        .collect::<Vec<_>>(),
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
                            .text_size(px(12.5))
                            .text_color(TEXT)
                            .child(i18n::translate(locale, Key::SettingsSecondaryBold)),
                    )
                    .child(
                        Switch::new("settings-secondary-sub-bold")
                            .checked(settings.subtitle_secondary_bold)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                if let Some(Modal::Settings(settings)) = &mut this.modal {
                                    settings.subtitle_secondary_bold = *checked;
                                }
                                cx.notify();
                            })),
                    ),
            )
        })
        .when(!(style_supported && secondary_subtitle_supported), |el| {
            el.child(capability_hint(locale, Key::CapabilityBackendUnsupported))
        })
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsOpenSubtitles,
        )))
        .when(online_subtitle_search_supported, |el| {
            el.child(
                div().w_full().child(
                    Input::new(&settings.opensubtitles_api_key_input)
                        .w_full()
                        .cleanable(true)
                        .mask_toggle(),
                ),
            )
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(TEXT_MUTED)
                    .child(i18n::translate(locale, Key::SettingsOpenSubtitlesHint)),
            )
            .child(secret_storage_note(locale))
        })
        .when(!online_subtitle_search_supported, |el| {
            el.child(capability_hint(locale, Key::CapabilityBackendUnsupported))
        })
        // --- Video Crop, Export & Danmaku ---
        .child(section_label(i18n::translate(locale, Key::DanmakuOverlay)))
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
                        .child(i18n::translate(locale, Key::DanmakuEnable)),
                )
                .child(
                    Switch::new("settings-danmaku-enabled")
                        .checked(settings.danmaku_enabled)
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            if let Some(Modal::Settings(settings)) = &mut this.modal {
                                settings.danmaku_enabled = *checked;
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
                        .text_size(px(12.5))
                        .text_color(TEXT)
                        .child(i18n::translate(locale, Key::DanmakuAutoDiscover)),
                )
                .child(
                    Switch::new("settings-danmaku-auto-discover")
                        .checked(settings.danmaku_auto_discover)
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            if let Some(Modal::Settings(settings)) = &mut this.modal {
                                settings.danmaku_auto_discover = *checked;
                            }
                            cx.notify();
                        })),
                ),
        )
        .child(section_label(i18n::translate(locale, Key::DanmakuOpacity)))
        .child(
            div().flex().flex_row().flex_wrap().gap(px(6.)).children(
                [0.35_f32, 0.6, 0.85, 1.0]
                    .iter()
                    .copied()
                    .enumerate()
                    .map(|(index, opacity)| {
                        let selected = (settings.danmaku_opacity - opacity).abs() < 0.02;
                        choice_button(
                            ("settings-danmaku-opacity", index),
                            format!("{:.0}%", opacity * 100.0),
                            selected,
                            palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(Modal::Settings(settings)) = &mut this.modal {
                                settings.danmaku_opacity = opacity;
                            }
                            cx.notify();
                        }))
                    })
                    .collect::<Vec<_>>(),
            ),
        )
        .child(section_label(i18n::translate(
            locale,
            Key::DanmakuFontScale,
        )))
        .child(
            div().flex().flex_row().flex_wrap().gap(px(6.)).children(
                [0.75_f32, 1.0, 1.25, 1.5, 2.0]
                    .iter()
                    .copied()
                    .enumerate()
                    .map(|(index, scale)| {
                        let selected = (settings.danmaku_font_scale - scale).abs() < 0.02;
                        choice_button(
                            ("settings-danmaku-scale", index),
                            format!("{:.0}%", scale * 100.0),
                            selected,
                            palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(Modal::Settings(settings)) = &mut this.modal {
                                settings.danmaku_font_scale = scale;
                            }
                            cx.notify();
                        }))
                    })
                    .collect::<Vec<_>>(),
            ),
        )
        .child(section_label(i18n::translate(locale, Key::DanmakuRegion)))
        .child(
            div().flex().flex_row().flex_wrap().gap(px(6.)).children(
                lumina_core::DanmakuRegion::ALL
                    .iter()
                    .copied()
                    .enumerate()
                    .map(|(index, region)| {
                        let selected = settings.danmaku_region == region;
                        choice_button(
                            ("settings-danmaku-region", index),
                            i18n::danmaku_region_label(locale, region),
                            selected,
                            palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(Modal::Settings(settings)) = &mut this.modal {
                                settings.danmaku_region = region;
                            }
                            cx.notify();
                        }))
                    })
                    .collect::<Vec<_>>(),
            ),
        )
        .child(section_label(i18n::translate(
            locale,
            Key::DanmakuScrollDuration,
        )))
        .child(
            div().flex().flex_row().flex_wrap().gap(px(6.)).children(
                [4.0_f64, 6.0, 8.0, 10.0, 12.0]
                    .iter()
                    .copied()
                    .enumerate()
                    .map(|(index, duration)| {
                        let selected = (settings.danmaku_scroll_duration - duration).abs() < 0.1;
                        choice_button(
                            ("settings-danmaku-scroll", index),
                            format!("{duration:.0}s"),
                            selected,
                            palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(Modal::Settings(settings)) = &mut this.modal {
                                settings.danmaku_scroll_duration = duration;
                            }
                            cx.notify();
                        }))
                    })
                    .collect::<Vec<_>>(),
            ),
        )
        .child(section_label(i18n::translate(
            locale,
            Key::DanmakuBlocklist,
        )))
        .child(
            div().w_full().child(
                Input::new(&settings.danmaku_blocklist_input)
                    .w_full()
                    .cleanable(true),
            ),
        )
        .child(
            div()
                .text_size(px(10.5))
                .text_color(TEXT_MUTED)
                .child(i18n::translate(locale, Key::DanmakuBlocklistHint)),
        )
        .into_any_element()
}
