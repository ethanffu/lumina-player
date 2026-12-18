use super::*;

const CACHE_PRESETS: &[u32] = &[32, 64, 128, 256, 512];
const READAHEAD_PRESETS: &[u32] = &[15, 30, 60, 120];

pub(crate) fn render_network_tab(
    settings: &SettingsModal,
    locale: Locale,
    palette: UiPalette,
    playback_capabilities: &PlaybackCapabilities,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let external_ytdlp_available = capabilities::external_ytdlp_available();
    let network_config_supported =
        capabilities::supports_feature(playback_capabilities, BackendFeature::NetworkConfig);
    let status_text = if !external_ytdlp_available {
        i18n::translate(locale, Key::CapabilityExternalYtdlpUnavailable).to_string()
    } else {
        match settings.ytdl_binary.as_ref() {
            Some(path) => locale.fmt(Key::SettingsYtdlDetected, &[&path.display().to_string()]),
            None => i18n::translate(locale, Key::SettingsYtdlNotFound).to_string(),
        }
    };
    let status_color = if !external_ytdlp_available {
        TEXT_MUTED
    } else if settings.ytdl_binary.is_some() {
        hsla(0.42, 0.85, 0.62, 1.0)
    } else {
        DANGER
    };

    let quality_chips = StreamQuality::ALL
        .into_iter()
        .enumerate()
        .map(|(index, quality)| {
            let selected = settings.ytdl_quality == quality;
            choice_button(
                ("settings-ytdl-quality", index),
                quality_label(locale, quality),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.ytdl_quality = quality;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let cache_chips = CACHE_PRESETS
        .iter()
        .copied()
        .enumerate()
        .map(|(index, size)| {
            let selected = settings.cache_max_mib == size;
            choice_button(
                ("settings-cache", index),
                locale.fmt(Key::SettingsCachePreset, &[&size.to_string()]),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.cache_max_mib = size;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let readahead_chips = READAHEAD_PRESETS
        .iter()
        .copied()
        .enumerate()
        .map(|(index, secs)| {
            let selected = settings.readahead_secs == secs;
            choice_button(
                ("settings-readahead", index),
                locale.fmt(Key::SettingsReadaheadPreset, &[&secs.to_string()]),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.readahead_secs = secs;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let input_row = |label: &str, input: &Entity<InputState>, secret: bool| -> AnyElement {
        let field = Input::new(input).small().w_full().cleanable(true);
        let field = if secret { field.mask_toggle() } else { field };
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(11.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(TEXT)
                    .child(label.to_string()),
            )
            .child(div().w_full().child(field))
            .into_any_element()
    };
    let textarea_row = |label: &str, input: &Entity<TextareaState>| -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(11.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(TEXT)
                    .child(label.to_string()),
            )
            .child(div().w_full().child(Textarea::new(input).w_full()))
            .into_any_element()
    };

    div()
        .id("settings-panel-network")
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
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(TEXT)
                                .child(i18n::translate(locale, Key::SettingsYtdl)),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(status_color)
                                .child(status_text),
                        ),
                )
                .when(external_ytdlp_available, |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(TEXT_MUTED)
                                    .child(i18n::translate(locale, Key::SettingsYtdlEnable)),
                            )
                            .child(
                                Switch::new("settings-ytdl-enabled")
                                    .checked(settings.ytdl_enabled)
                                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                        if let Some(Modal::Settings(settings)) = &mut this.modal {
                                            settings.ytdl_enabled = *checked;
                                        }
                                        cx.notify();
                                    })),
                            ),
                    )
                }),
        )
        .when(external_ytdlp_available, |el| {
            el.child(input_row(
                i18n::translate(locale, Key::SettingsYtdlPath),
                &settings.ytdl_path_input,
                false,
            ))
            .child(section_label(i18n::translate(locale, Key::SettingsQuality)))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(quality_chips),
            )
        })
        .when(!network_config_supported, |el| {
            el.child(capability_hint(locale, Key::CapabilityBackendUnsupported))
        })
        .when(network_config_supported, |el| {
            el.child(input_row(
                i18n::translate(locale, Key::SettingsProxy),
                &settings.proxy_input,
                true,
            ))
            .child(input_row(
                i18n::translate(locale, Key::SettingsUserAgent),
                &settings.user_agent_input,
                false,
            ))
            .child(input_row(
                i18n::translate(locale, Key::SettingsReferrer),
                &settings.referrer_input,
                false,
            ))
            .child(textarea_row(
                i18n::translate(locale, Key::SettingsHeaders),
                &settings.headers_input,
            ))
            .child(secret_storage_note(locale))
            .child(section_label(i18n::translate(
                locale,
                Key::SettingsCacheSize,
            )))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(cache_chips),
            )
            .child(section_label(i18n::translate(
                locale,
                Key::SettingsReadahead,
            )))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(readahead_chips),
            )
        })
        .into_any_element()
}
