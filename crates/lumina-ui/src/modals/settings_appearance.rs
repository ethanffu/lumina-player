use super::*;

const HUD_OPACITY_PRESETS: &[f32] = &[0.60, 0.75, 0.85, 0.95];
const HUD_AUTO_HIDE_PRESETS: &[f32] = &[1.5, 2.5, 4.0, 6.0];

pub(crate) fn render_appearance_tab(
    settings: &SettingsModal,
    locale: Locale,
    palette: UiPalette,
    playback_capabilities: &PlaybackCapabilities,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let visualizer_supported = capabilities::supports_feature_with_parity(
        playback_capabilities,
        None,
        BackendFeature::Visualizer,
    );
    let language_chips = [
        (Language::System, Key::SettingsLanguageSystem),
        (Language::En, Key::SettingsLanguageEn),
        (Language::ZhCn, Key::SettingsLanguageZhCn),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (language, key))| {
        let selected = settings.language == language;
        choice_button(
            ("settings-language", index),
            i18n::translate(locale, key),
            selected,
            palette,
        )
        .on_click(cx.listener(move |this, _, window, cx| {
            if let Some(Modal::Settings(settings)) = &mut this.modal {
                settings.language = language;
            }
            let next_locale = Locale::from_language(language);
            if next_locale != this.locale {
                this.locale = next_locale;
                this.refresh_placeholders(window, cx);
            }
            cx.notify();
        }))
    })
    .collect::<Vec<_>>();

    let theme_chips = [
        (AppThemeMode::System, Key::SettingsThemeSystem),
        (AppThemeMode::Dark, Key::SettingsThemeDark),
        (AppThemeMode::Light, Key::SettingsThemeLight),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (mode, key))| {
        let selected = settings.theme_mode == mode;
        choice_button(
            ("settings-theme-mode", index),
            i18n::translate(locale, key),
            selected,
            palette,
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(Modal::Settings(settings)) = &mut this.modal {
                settings.theme_mode = mode;
            }
            cx.notify();
        }))
    })
    .collect::<Vec<_>>();

    let accent_swatches = AccentColor::ALL
        .into_iter()
        .enumerate()
        .map(|(index, color)| {
            let selected = settings.accent_color == color;
            let label_key = match color {
                AccentColor::Sky => Key::AccentSky,
                AccentColor::Violet => Key::AccentViolet,
                AccentColor::Emerald => Key::AccentEmerald,
                AccentColor::Amber => Key::AccentAmber,
                AccentColor::Rose => Key::AccentRose,
                AccentColor::Coral => Key::AccentCoral,
            };
            div()
                .id(("settings-accent", index))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(3.))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                        settings.accent_color = color;
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .size(px(26.))
                        .rounded_full()
                        .bg(accent_hsla(color))
                        .border_2()
                        .border_color(if selected {
                            hsla(0.0, 0.0, 1.0, 1.0)
                        } else {
                            hsla(0.0, 0.0, 1.0, 0.16)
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

    let opacity_chips = HUD_OPACITY_PRESETS
        .iter()
        .copied()
        .enumerate()
        .map(|(index, opacity)| {
            let selected = (settings.hud_opacity - opacity).abs() < 0.01;
            choice_button(
                ("settings-hud-opacity", index),
                format!("{:.0}%", opacity * 100.0),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.hud_opacity = opacity;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let auto_hide_chips = HUD_AUTO_HIDE_PRESETS
        .iter()
        .copied()
        .enumerate()
        .map(|(index, secs)| {
            let selected = (settings.hud_auto_hide_secs - secs).abs() < 0.01;
            choice_button(
                ("settings-hud-auto-hide", index),
                format!("{secs:.1}s"),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.hud_auto_hide_secs = secs;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    // --- Audio Visuals, Tags & Groups ---
    let visualizer_chips = VisualizerMode::ALL
        .into_iter()
        .enumerate()
        .map(|(index, mode)| {
            let selected = settings.visualizer_mode == mode;
            choice_button(
                ("settings-visualizer-mode", index),
                i18n::visualizer_mode_label(locale, mode),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.visualizer_mode = mode;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    div()
        .id("settings-panel-appearance")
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
            Key::SettingsLanguage,
        )))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(language_chips),
        )
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsThemeMode,
        )))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(theme_chips),
        )
        .child(section_label(i18n::translate(locale, Key::SettingsAccent)))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(14.))
                .children(accent_swatches),
        )
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsHudOpacity,
        )))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(opacity_chips),
        )
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsHudAutoHide,
        )))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(auto_hide_chips),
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
                        .child(i18n::translate(locale, Key::SettingsMiniAlwaysOnTop)),
                )
                .child(
                    Switch::new("settings-mini-on-top")
                        .checked(settings.mini_player_always_on_top)
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            if let Some(Modal::Settings(settings)) = &mut this.modal {
                                settings.mini_player_always_on_top = *checked;
                            }
                            cx.notify();
                        })),
                ),
        )
        // --- Audio Visuals, Tags & Groups ---
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsVisualizer,
        )))
        .when(visualizer_supported, |el| {
            el.child(
                div()
                    .text_size(px(10.5))
                    .text_color(TEXT_MUTED)
                    .child(i18n::translate(locale, Key::SettingsVisualizerHint)),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(visualizer_chips),
            )
        })
        .when(!visualizer_supported, |el| {
            el.child(capability_hint(
                locale,
                capabilities::degrade_key_for_feature(BackendFeature::Visualizer),
            ))
        })
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .py(px(2.))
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
                                .text_color(TEXT)
                                .child(i18n::translate(locale, Key::SettingsDynamicBackdrop)),
                        )
                        .child(
                            Switch::new("settings-dynamic-backdrop")
                                .checked(settings.dynamic_audio_backdrop)
                                .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                                        settings.dynamic_audio_backdrop = *checked;
                                    }
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(TEXT_MUTED)
                        .child(i18n::translate(locale, Key::SettingsDynamicBackdropHint)),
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
                                .child(i18n::translate(locale, Key::SettingsCloseToTray)),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(TEXT_MUTED)
                                .child(i18n::translate(locale, Key::SettingsCloseToTrayHint)),
                        ),
                )
                .child(
                    Switch::new("settings-close-to-tray")
                        .checked(settings.close_to_tray)
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            if let Some(Modal::Settings(settings)) = &mut this.modal {
                                settings.close_to_tray = *checked;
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
                                .child(i18n::translate(locale, Key::SettingsDesktopNotifications)),
                        )
                        .child(div().text_size(px(10.5)).text_color(TEXT_MUTED).child(
                            i18n::translate(locale, Key::SettingsDesktopNotificationsHint),
                        )),
                )
                .child(
                    Switch::new("settings-desktop-notifications")
                        .checked(settings.desktop_notifications)
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            if let Some(Modal::Settings(settings)) = &mut this.modal {
                                settings.desktop_notifications = *checked;
                            }
                            cx.notify();
                        })),
                ),
        )
        .into_any_element()
}
