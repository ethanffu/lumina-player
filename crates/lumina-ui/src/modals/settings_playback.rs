use super::settings_profiles::render_profile_editor_panel;
use super::*;

pub(crate) fn render_playback_tab(
    settings: &SettingsModal,
    locale: Locale,
    palette: UiPalette,
    hwdec_capabilities: &HwDecCapabilities,
    playback_capabilities: &PlaybackCapabilities,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let chapter_skip_supported =
        capabilities::supports_feature(playback_capabilities, BackendFeature::Chapters);
    let external_ffmpeg_available = capabilities::external_ffmpeg_available();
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

    let volume_presets = capabilities::volume_presets_for(playback_capabilities)
        .into_iter()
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

    let speed_presets = capabilities::speed_presets_for(playback_capabilities)
        .into_iter()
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

    // --- Profiles & Workflow ---
    let starter_profile_chips = lumina_core::starter_templates()
        .into_iter()
        .enumerate()
        .map(|(index, template)| {
            let exists = settings
                .profiles
                .iter()
                .any(|profile| profile.name.eq_ignore_ascii_case(&template.name));
            let display = i18n::profile_name_label(locale, &template.name);
            let label = locale.fmt(Key::ProfileAddStarter, &[&display]);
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
    let editing_profile = settings.profile_editor.is_some();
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
                let name = i18n::profile_name_label(locale, &profile.name);
                let detail = if profile.is_manual_only() {
                    i18n::translate(locale, Key::ProfileManualOnly).to_string()
                } else {
                    locale.fmt(
                        Key::ProfileConditionsCount,
                        &[&profile.specificity().to_string()],
                    )
                };
                let mut row = div()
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
                    );
                if !editing_profile {
                    row = row
                        .child(
                            modal_button(
                                ("settings-profile-edit", index),
                                i18n::translate(locale, Key::ProfileEdit),
                                false,
                                palette,
                            )
                            .h(px(22.))
                            .px(px(6.))
                            .text_size(px(10.))
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.open_profile_editor(window, Some(index), cx);
                                },
                            )),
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
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.remove_profile_at(index, cx);
                                },
                            )),
                        );
                }
                row.into_any_element()
            })
            .collect::<Vec<_>>()
    };
    let profile_editor_panel = settings.profile_editor.as_ref().map(|editor| {
        render_profile_editor_panel(
            editor,
            locale,
            palette,
            hwdec_capabilities,
            playback_capabilities,
            cx,
        )
    });
    let new_profile_button = (!editing_profile).then(|| {
        modal_button(
            "settings-profile-new",
            i18n::translate(locale, Key::ProfileNew),
            false,
            palette,
        )
        .h(px(22.))
        .px(px(6.))
        .text_size(px(10.))
        .on_click(cx.listener(|this, _, window, cx| {
            cx.stop_propagation();
            this.open_profile_editor(window, None, cx);
        }))
    });
    let hold_speed_chips = capabilities::hold_speed_presets_for(playback_capabilities)
        .into_iter()
        .enumerate()
        .map(|(index, preset)| {
            let selected = (settings.hold_speed - preset).abs() < 0.005;
            let speed = format_speed(preset);
            let label = locale.fmt(Key::HoldSpeedPreset, &[speed.trim_end_matches('x')]);
            choice_button(("settings-hold-speed", index), label, selected, palette).on_click(
                cx.listener(move |this, _, _, cx| {
                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                        settings.hold_speed = preset;
                    }
                    cx.notify();
                }),
            )
        })
        .collect::<Vec<_>>();

    let export_directory = lumina_core::export_dir(&lumina_core::ExportConfig {
        directory: settings.export_directory.clone(),
        ..Default::default()
    });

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
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsChapterSkip,
        )))
        .when(chapter_skip_supported, |el| {
            el.child(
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
        })
        .when(!chapter_skip_supported, |el| {
            el.child(capability_hint(locale, Key::CapabilityBackendUnsupported))
        })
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
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(TEXT)
                        .child(i18n::translate(locale, Key::ProfilesStarters)),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.))
                        .children(new_profile_button)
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
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.open_save_profile_modal(window, cx);
                                },
                            )),
                        ),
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
        .children(profile_editor_panel)
        // --- Export settings ---
        .child(section_label(i18n::translate(locale, Key::SettingsExport)))
        .when(external_ffmpeg_available, |el| {
            el.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(TEXT_MUTED)
                            .child(i18n::translate(locale, Key::SettingsExportDirectory)),
                    )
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
                                    .child(export_directory.display().to_string()),
                            )
                            .child(
                                modal_button(
                                    "settings-export-browse",
                                    i18n::translate(locale, Key::ChooseFolder),
                                    false,
                                    palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.pick_export_folder(cx);
                                    },
                                )),
                            )
                            .child(
                                modal_button(
                                    "settings-export-default",
                                    i18n::translate(locale, Key::Default),
                                    false,
                                    palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        cx.stop_propagation();
                                        if let Some(Modal::Settings(settings)) = &mut this.modal {
                                            settings.export_directory = None;
                                        }
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(TEXT_MUTED)
                            .child(i18n::translate(locale, Key::SettingsFfmpegPath)),
                    )
                    .child(
                        Input::new(&settings.export_ffmpeg_path_input)
                            .w_full()
                            .cleanable(true),
                    ),
            )
        })
        .when(!external_ffmpeg_available, |el| {
            el.child(capability_hint(
                locale,
                Key::CapabilityExternalFfmpegUnavailable,
            ))
        })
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
                .child(Textarea::new(&settings.extra_mpv_options_input).w_full())
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(TEXT_MUTED)
                        .child(i18n::translate(locale, Key::SettingsExtraMpvOptionsHint)),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(DANGER)
                        .child(i18n::translate(
                            locale,
                            Key::SettingsExtraMpvOptionsRestartHint,
                        )),
                ),
        )
        .into_any_element()
}
