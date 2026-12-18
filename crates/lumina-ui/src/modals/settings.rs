use super::*;

/// Build an input for a credential-bearing setting. The value starts masked;
/// render sites attach gpui-component's reveal/hide toggle via `mask_toggle()`.
fn secret_input(
    window: &mut Window,
    cx: &mut Context<InputState>,
    placeholder: String,
    value: String,
) -> InputState {
    InputState::new(window, cx)
        .masked(true)
        .placeholder(placeholder)
        .default_value(value)
}

pub(crate) fn render_settings(
    view: &PlayerView,
    modal: &SettingsModal,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let locale = view.locale;
    let snapshot = view.controller.snapshot();
    let hwdec_capabilities = snapshot.hwdec_capabilities.clone();
    let playback_capabilities = snapshot.capabilities.clone();
    let supports_audio_devices =
        capabilities::supports_feature(&playback_capabilities, BackendFeature::AudioDevices);
    let some_capabilities_unavailable = BackendFeature::ALL
        .iter()
        .any(|feature| !playback_capabilities.supports(*feature));
    let palette = palette(cx, &view.controller.config().appearance);
    let tabs = SETTINGS_TABS
        .into_iter()
        .enumerate()
        .map(|(index, (tab, key))| {
            let active = modal.tab == tab;
            choice_button(
                ("settings-tab", index),
                i18n::translate(locale, key),
                active,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                let refreshed_stats =
                    (tab == SettingsTab::Stats).then(|| this.controller.playback_stats());
                let refresh_audio = if let Some(Modal::Settings(settings)) = &mut this.modal {
                    let refresh_audio = switch_settings_tab(
                        &mut settings.tab,
                        &mut settings.confirm_reset_stats,
                        tab,
                    );
                    if let Some(stats) = refreshed_stats {
                        settings.cached_stats = stats;
                    }
                    refresh_audio
                } else {
                    false
                };
                if refresh_audio && supports_audio_devices {
                    let _ = this.controller.refresh_audio_devices();
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let tab_content = match modal.tab {
        SettingsTab::Playback => render_playback_tab(
            modal,
            locale,
            palette,
            &hwdec_capabilities,
            &playback_capabilities,
            cx,
        ),
        SettingsTab::Video => render_video_tab(
            modal,
            locale,
            palette,
            &hwdec_capabilities,
            &playback_capabilities,
            cx,
        ),
        SettingsTab::Audio => {
            render_audio_tab(view, modal, locale, palette, &playback_capabilities, cx)
        }
        SettingsTab::Subtitles => {
            render_subtitles_tab(modal, locale, palette, &playback_capabilities, cx)
        }
        SettingsTab::Network => {
            render_network_tab(modal, locale, palette, &playback_capabilities, cx)
        }
        SettingsTab::Appearance => {
            render_appearance_tab(modal, locale, palette, &playback_capabilities, cx)
        }
        SettingsTab::Shortcuts => render_shortcuts_tab(modal, locale, palette, cx),
        SettingsTab::Stats => render_stats_tab(view, modal, locale, palette, cx),
    };

    let body = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .gap(px(10.))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .flex_wrap()
                .gap(px(6.))
                .px(px(18.))
                .pb(px(2.))
                .children(tabs),
        )
        .when(some_capabilities_unavailable, |el| {
            el.child(div().px(px(18.)).child(capability_hint(
                locale,
                Key::CapabilitySettingsUnavailableHint,
            )))
        })
        .child(tab_content)
        .into_any_element();

    let footer = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .child(
            modal_button(
                "settings-reset",
                i18n::translate(locale, Key::ResetDefaults),
                false,
                palette,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.reset_settings_modal(window, cx);
            })),
        )
        .child(div().ml_auto())
        .child(
            modal_button(
                "settings-cancel",
                i18n::translate(locale, Key::Cancel),
                false,
                palette,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.close_modal(window, cx);
            })),
        )
        .child(
            modal_button(
                "settings-save",
                i18n::translate(locale, Key::SaveApply),
                true,
                palette,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.save_settings_modal(window, cx);
            })),
        )
        .into_any_element();

    modal_shell(
        i18n::translate(locale, Key::SettingsTitle),
        Some(i18n::translate(locale, Key::SettingsSubtitle)),
        680.0,
        Some(560.0),
        body,
        footer,
        palette,
    )
}

impl PlayerView {
    pub(crate) fn open_settings_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_modal_at(window, cx, SettingsTab::Playback);
    }

    pub(crate) fn open_settings_modal_at(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        tab: SettingsTab,
    ) {
        self.open_menu = None;
        self.context_menu = None;
        self.settings_eq_draft = None;
        let snapshot = self.controller.snapshot();
        let playback_capabilities = snapshot.capabilities.clone();
        if tab == SettingsTab::Audio
            && capabilities::supports_feature(&playback_capabilities, BackendFeature::AudioDevices)
        {
            let _ = self.controller.refresh_audio_devices();
        }
        let locale = self.locale;
        let config = self.controller.config().clone();
        let cached_stats = self.controller.playback_stats();
        let external_ytdlp_available = capabilities::external_ytdlp_available();
        let ytdl_binary = if external_ytdlp_available {
            detect_ytdl_binary(config.network.ytdl_path.as_deref())
        } else {
            None
        };
        let subtitle_font = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::translate(
                    locale,
                    Key::SettingsSubtitleFontPlaceholder,
                ))
                .default_value(config.subtitles.font.clone())
        });
        let mut subscriptions = Vec::new();
        subscriptions
            .push(cx.subscribe(&subtitle_font, |_this, _, _: &InputEvent, cx| cx.notify()));

        let ytdl_path_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::translate(locale, Key::SettingsYtdlPathPlaceholder))
                .default_value(
                    config
                        .network
                        .ytdl_path
                        .as_ref()
                        .map(|path| path.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                )
        });
        let proxy_input = cx.new(|cx| {
            secret_input(
                window,
                cx,
                i18n::translate(locale, Key::SettingsProxyPlaceholder).to_string(),
                config.network.proxy.clone().unwrap_or_default(),
            )
        });
        let user_agent_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::translate(locale, Key::SettingsUserAgentPlaceholder))
                .default_value(config.network.user_agent.clone().unwrap_or_default())
        });
        let referrer_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::translate(locale, Key::SettingsReferrerPlaceholder))
                .default_value(config.network.referrer.clone().unwrap_or_default())
        });
        let headers_initial = headers_editor_value(&config.network.headers);
        let headers_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(3)
                .placeholder(i18n::translate(locale, Key::SettingsHeadersPlaceholder))
                .default_value(headers_initial)
        });
        let chapter_skip_intro = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::translate(
                    locale,
                    Key::SettingsChapterIntroPatternsPlaceholder,
                ))
                .default_value(config.chapter_skip.intro_patterns.join(", "))
        });
        let chapter_skip_outro = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::translate(
                    locale,
                    Key::SettingsChapterOutroPatternsPlaceholder,
                ))
                .default_value(config.chapter_skip.outro_patterns.join(", "))
        });
        let preferred_audio_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::translate(
                    locale,
                    Key::SettingsPreferredAudioPlaceholder,
                ))
                .default_value(config.audio.preferred_languages.clone())
        });
        let preferred_subtitle_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::translate(
                    locale,
                    Key::SettingsPreferredSubtitlePlaceholder,
                ))
                .default_value(config.subtitles.preferred_languages.clone())
        });
        // --- Subtitle Study Tools ---
        let opensubtitles_api_key_input = cx.new(|cx| {
            secret_input(
                window,
                cx,
                i18n::translate(locale, Key::SettingsOpenSubtitlesPlaceholder).to_string(),
                config
                    .subtitles
                    .opensubtitles_api_key
                    .clone()
                    .unwrap_or_default(),
            )
        });
        // --- Library Watch, Grid, Gestures & Tray ---
        let extra_mpv_options_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(3)
                .placeholder(i18n::translate(
                    locale,
                    Key::SettingsExtraMpvOptionsPlaceholder,
                ))
                .default_value(extra_mpv_options_editor_value(
                    &config.advanced.extra_mpv_options,
                ))
        });
        for input in [
            &proxy_input,
            &user_agent_input,
            &referrer_input,
            &chapter_skip_intro,
            &chapter_skip_outro,
            &preferred_audio_input,
            &preferred_subtitle_input,
            &opensubtitles_api_key_input,
        ] {
            subscriptions.push(cx.subscribe(input, |_this, _, _: &InputEvent, cx| cx.notify()));
        }
        for input in [&headers_input, &extra_mpv_options_input] {
            subscriptions.push(cx.subscribe(input, |_this, _, _: &InputEvent, cx| cx.notify()));
        }
        subscriptions.push(cx.subscribe(
            &ytdl_path_input,
            move |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change)
                    && let Some(Modal::Settings(settings)) = &mut this.modal
                {
                    let value = input.read(cx).value().trim().to_string();
                    let configured = (!value.is_empty()).then(|| PathBuf::from(value));
                    settings.ytdl_binary = if external_ytdlp_available {
                        detect_ytdl_binary(configured.as_deref())
                    } else {
                        None
                    };
                }
                cx.notify();
            },
        ));
        // --- Video Crop, Export & Danmaku ---
        let danmaku_blocklist_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::translate(locale, Key::DanmakuBlocklistPlaceholder))
                .default_value(config.danmaku.blocked_keywords.join(", "))
        });
        subscriptions.push(
            cx.subscribe(&danmaku_blocklist_input, |_this, _, _: &InputEvent, cx| {
                cx.notify()
            }),
        );
        let subtitle_border_color_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::translate(locale, Key::SettingsColorHexPlaceholder))
                .default_value(config.subtitles.border_color.clone())
        });
        subscriptions.push(cx.subscribe(
            &subtitle_border_color_input,
            |_this, _, _: &InputEvent, cx| cx.notify(),
        ));
        let export_ffmpeg_path_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::translate(locale, Key::SettingsFfmpegPathPlaceholder))
                .default_value(
                    config
                        .export
                        .ffmpeg_path
                        .as_ref()
                        .map(|path| path.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                )
        });
        subscriptions.push(
            cx.subscribe(&export_ffmpeg_path_input, |_this, _, _: &InputEvent, cx| {
                cx.notify()
            }),
        );
        let audio_output_device_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::translate(locale, Key::AudioDeviceAuto))
                .default_value(config.audio.output_device.clone().unwrap_or_default())
        });
        subscriptions.push(cx.subscribe(
            &audio_output_device_input,
            |_this, _, _: &InputEvent, cx| cx.notify(),
        ));

        let resolved = config.resolved_keybindings();
        let modal_volume =
            capabilities::clamp_volume_for_capabilities(&playback_capabilities, config.volume);
        let modal_speed =
            capabilities::clamp_speed_for_capabilities(&playback_capabilities, config.speed);
        let modal_hold_speed = capabilities::clamp_speed_for_capabilities(
            &playback_capabilities,
            lumina_core::clamp_hold_speed(config.hold_speed),
        );
        let shortcut_inputs = ACTION_LABELS
            .iter()
            .map(|(action, label)| {
                let chord = resolved.get(*action).cloned().unwrap_or_default();
                let input = cx.new(|cx| InputState::new(window, cx).default_value(chord));
                subscriptions
                    .push(cx.subscribe(&input, |_this, _, _: &InputEvent, cx| cx.notify()));
                (action.to_string(), label.to_string(), input)
            })
            .collect();
        self.modal = Some(Modal::Settings(Box::new(SettingsModal {
            tab,
            hwdec: config.hwdec,
            deinterlace: config.video.deinterlace,
            tone_mapping: config.video.tone_mapping,
            deband: config.video.deband,
            interpolation: config.video.interpolation,
            active_shaders: config.video.active_shaders.clone(),
            shader_presets: config.video.shader_presets.clone(),
            discovered_shaders: discover_shader_files(&shaders_dir()),
            chapter_skip_mode: config.chapter_skip.mode,
            chapter_skip_intro,
            chapter_skip_outro,
            preferred_audio_input,
            preferred_subtitle_input,
            audio_normalization: config.audio.normalization,
            // --- Audiophile Engine ---
            replaygain_mode: config.audio.replaygain_mode,
            replaygain_preamp_db: config.audio.replaygain_preamp_db,
            gapless_audio_mode: config.audio.gapless_audio_mode,
            channel_mix: config.audio.channel_mix,
            crossfade_secs: config.audio.crossfade_secs,
            resume_playback: config.resume_playback,
            seek_thumbnails: config.seek_thumbnails,
            repeat_mode: config.default_repeat_mode,
            volume: modal_volume,
            speed: modal_speed,
            subtitle_auto_load: config.subtitles.auto_load,
            subtitle_font,
            subtitle_font_size: config.subtitles.font_size,
            subtitle_secondary_font_size: config.subtitles.secondary_font_size,
            subtitle_codepage: config.subtitles.codepage.clone(),
            subtitle_delay_step: config.subtitles.delay_step,
            subtitle_scale: config.subtitles.scale,
            subtitle_pos: config.subtitles.pos,
            subtitle_color: config.subtitles.color.clone(),
            subtitle_border_size: config.subtitles.border_size,
            subtitle_border_color_input,
            subtitle_bg_opacity: config.subtitles.bg_opacity,
            subtitle_bold: config.subtitles.bold,
            subtitle_override_ass: config.subtitles.override_ass,
            screenshot_directory: config.screenshots.directory.clone(),
            screenshot_format: config.screenshots.format,
            export_directory: config.export.directory.clone(),
            export_ffmpeg_path_input,
            audio_output_device_input,
            eq_presets: config.audio.eq_presets.clone(),
            ytdl_enabled: config.network.ytdl_enabled,
            ytdl_path_input,
            ytdl_quality: config.network.ytdl_quality,
            proxy_input,
            user_agent_input,
            referrer_input,
            headers_input,
            cache_max_mib: config.network.cache_max_mib,
            readahead_secs: config.network.readahead_secs,
            language: config.appearance.language,
            theme_mode: config.appearance.theme_mode,
            accent_color: config.appearance.accent_color,
            hud_opacity: config.appearance.hud_opacity,
            hud_auto_hide_secs: config.appearance.hud_auto_hide_secs,
            mini_player_always_on_top: config.appearance.mini_player_always_on_top,
            // --- Audio Visuals, Tags & Groups ---
            visualizer_mode: config.appearance.visualizer_mode,
            dynamic_audio_backdrop: config.appearance.dynamic_audio_backdrop,
            confirm_reset_stats: false,
            cached_stats,
            ytdl_binary,
            shortcut_inputs,
            _subscriptions: subscriptions,
            // --- Subtitle Study Tools ---
            subtitle_secondary_color: config.subtitles.secondary_color.clone(),
            subtitle_secondary_pos: config.subtitles.secondary_pos,
            subtitle_secondary_scale: config.subtitles.secondary_scale,
            subtitle_secondary_bold: config.subtitles.secondary_bold,
            opensubtitles_api_key_input,
            // --- Video Crop, Export & Danmaku ---
            danmaku_enabled: config.danmaku.enabled,
            danmaku_auto_discover: config.danmaku.auto_discover,
            danmaku_opacity: config.danmaku.opacity,
            danmaku_font_scale: config.danmaku.font_scale,
            danmaku_region: config.danmaku.region,
            danmaku_scroll_duration: config.danmaku.scroll_duration_secs,
            danmaku_blocklist_input,
            // --- Profiles & Workflow ---
            auto_profiles_enabled: config.auto_profiles_enabled,
            profiles: config.profiles.clone(),
            profile_editor: None,
            hold_space_2x: config.hold_space_2x,
            hold_speed: modal_hold_speed,
            // --- Library Watch, Grid, Gestures & Tray ---
            library_auto_watch: config.library_auto_watch,
            input_swipe_seek: config.input.swipe_seek,
            input_pinch_zoom: config.input.pinch_zoom,
            input_right_drag_gestures: config.input.right_drag_gestures,
            desktop_notifications: config.desktop_notifications,
            close_to_tray: config.appearance.close_to_tray,
            extra_mpv_options_input,
        })));
        window.focus(&self.modal_focus_handle, cx);
        cx.notify();
    }

    pub(crate) fn import_shaders_dialog(&mut self, cx: &mut Context<Self>) {
        let labels = i18n::dialog_labels(self.locale);
        cx.spawn(async move |this, cx| {
            let Some(files) = lumina_platform::dialog::pick_shader_files(&labels).await else {
                return;
            };
            let dir = shaders_dir();
            let copied = cx
                .background_executor()
                .spawn(async move {
                    let mut copied = Vec::new();
                    if std::fs::create_dir_all(&dir).is_err() {
                        return copied;
                    }
                    for source in files {
                        if !is_shader_path(&source) {
                            continue;
                        }
                        let Some(file_name) = source.file_name() else {
                            continue;
                        };
                        let mut target = dir.join(file_name);
                        let stem = source
                            .file_stem()
                            .map(|value| value.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "shader".to_string());
                        let extension = source
                            .extension()
                            .map(|value| value.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "glsl".to_string());
                        let mut suffix = 1u32;
                        while target.exists() && target != source {
                            target = dir.join(format!("{stem}-{suffix}.{extension}"));
                            suffix += 1;
                        }
                        if target == source || std::fs::copy(&source, &target).is_ok() {
                            copied.push(target);
                        }
                    }
                    copied
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let count = copied.len();
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.discovered_shaders = discover_shader_files(&shaders_dir());
                    for path in copied {
                        let path_string = path.to_string_lossy().into_owned();
                        if !settings.active_shaders.contains(&path_string) {
                            settings.active_shaders.push(path_string);
                        }
                    }
                }
                if count > 0 {
                    this.osd.show(
                        this.locale.fmt(Key::ShadersImported, &[&count.to_string()]),
                        Instant::now(),
                    );
                    if this.is_software_renderer() {
                        this.osd.show(
                            i18n::translate(this.locale, Key::ShadersSoftwareNote),
                            Instant::now(),
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn rescan_shaders(&mut self, cx: &mut Context<Self>) {
        if let Some(Modal::Settings(settings)) = &mut self.modal {
            settings.discovered_shaders = discover_shader_files(&shaders_dir());
        }
        cx.notify();
    }

    pub(crate) fn pick_screenshot_folder(&mut self, cx: &mut Context<Self>) {
        let labels = i18n::dialog_labels(self.locale);
        cx.spawn(async move |this, cx| {
            if let Some(folder) = lumina_platform::dialog::pick_folder(&labels).await {
                let _ = this.update(cx, |this, cx| {
                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                        settings.screenshot_directory = Some(folder);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn pick_export_folder(&mut self, cx: &mut Context<Self>) {
        let labels = i18n::dialog_labels(self.locale);
        cx.spawn(async move |this, cx| {
            if let Some(folder) = lumina_platform::dialog::pick_folder(&labels).await {
                let _ = this.update(cx, |this, cx| {
                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                        settings.export_directory = Some(folder);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn reset_settings_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let defaults = Config::default();
        let snapshot = self.controller.snapshot();
        let default_hwdec = snapshot.hwdec_capabilities.resolve(defaults.hwdec);
        let playback_capabilities = snapshot.capabilities.clone();
        let external_ytdlp_available = capabilities::external_ytdlp_available();
        let locale = self.locale;
        self.settings_eq_draft = None;
        let Some(Modal::Settings(settings)) = self.modal.as_mut() else {
            return;
        };
        settings.hwdec = default_hwdec;
        settings.deinterlace = defaults.video.deinterlace;
        settings.tone_mapping = defaults.video.tone_mapping;
        settings.deband = defaults.video.deband;
        settings.interpolation = defaults.video.interpolation;
        settings.active_shaders = defaults.video.active_shaders.clone();
        settings.shader_presets = defaults.video.shader_presets.clone();
        settings.discovered_shaders = discover_shader_files(&shaders_dir());
        settings.chapter_skip_mode = defaults.chapter_skip.mode;
        settings.audio_normalization = defaults.audio.normalization;
        // --- Audiophile Engine ---
        settings.replaygain_mode = defaults.audio.replaygain_mode;
        settings.replaygain_preamp_db = defaults.audio.replaygain_preamp_db;
        settings.gapless_audio_mode = defaults.audio.gapless_audio_mode;
        settings.channel_mix = defaults.audio.channel_mix;
        settings.crossfade_secs = defaults.audio.crossfade_secs;
        settings.resume_playback = defaults.resume_playback;
        settings.seek_thumbnails = defaults.seek_thumbnails;
        settings.repeat_mode = defaults.default_repeat_mode;
        settings.volume =
            capabilities::clamp_volume_for_capabilities(&playback_capabilities, defaults.volume);
        settings.speed =
            capabilities::clamp_speed_for_capabilities(&playback_capabilities, defaults.speed);
        settings.subtitle_auto_load = defaults.subtitles.auto_load;
        settings.subtitle_font_size = defaults.subtitles.font_size;
        settings.subtitle_secondary_font_size = defaults.subtitles.secondary_font_size;
        settings.subtitle_codepage = defaults.subtitles.codepage.clone();
        settings.subtitle_delay_step = defaults.subtitles.delay_step;
        settings.subtitle_scale = defaults.subtitles.scale;
        settings.subtitle_pos = defaults.subtitles.pos;
        settings.subtitle_color = defaults.subtitles.color.clone();
        settings.subtitle_border_size = defaults.subtitles.border_size;
        settings.subtitle_bg_opacity = defaults.subtitles.bg_opacity;
        settings.subtitle_bold = defaults.subtitles.bold;
        settings.subtitle_override_ass = defaults.subtitles.override_ass;
        // --- Subtitle Study Tools ---
        settings.subtitle_secondary_color = defaults.subtitles.secondary_color.clone();
        settings.subtitle_secondary_pos = defaults.subtitles.secondary_pos;
        settings.subtitle_secondary_scale = defaults.subtitles.secondary_scale;
        settings.subtitle_secondary_bold = defaults.subtitles.secondary_bold;
        settings.screenshot_directory = defaults.screenshots.directory.clone();
        settings.screenshot_format = defaults.screenshots.format;
        settings.export_directory = defaults.export.directory.clone();
        settings.eq_presets = defaults.audio.eq_presets.clone();
        settings.ytdl_enabled = defaults.network.ytdl_enabled;
        settings.ytdl_quality = defaults.network.ytdl_quality;
        settings.cache_max_mib = defaults.network.cache_max_mib;
        settings.readahead_secs = defaults.network.readahead_secs;
        settings.language = defaults.appearance.language;
        settings.theme_mode = defaults.appearance.theme_mode;
        settings.accent_color = defaults.appearance.accent_color;
        settings.hud_opacity = defaults.appearance.hud_opacity;
        settings.hud_auto_hide_secs = defaults.appearance.hud_auto_hide_secs;
        settings.mini_player_always_on_top = defaults.appearance.mini_player_always_on_top;
        // --- Audio Visuals, Tags & Groups ---
        settings.visualizer_mode = defaults.appearance.visualizer_mode;
        settings.dynamic_audio_backdrop = defaults.appearance.dynamic_audio_backdrop;
        // --- Profiles & Workflow ---
        settings.auto_profiles_enabled = defaults.auto_profiles_enabled;
        settings.profiles = defaults.profiles.clone();
        settings.profile_editor = None;
        settings.hold_space_2x = defaults.hold_space_2x;
        settings.hold_speed =
            lumina_core::clamp_hold_speed(capabilities::clamp_speed_for_capabilities(
                &playback_capabilities,
                lumina_core::clamp_hold_speed(defaults.hold_speed),
            ));
        // --- Library Watch, Grid, Gestures & Tray ---
        settings.library_auto_watch = defaults.library_auto_watch;
        settings.input_swipe_seek = defaults.input.swipe_seek;
        settings.input_pinch_zoom = defaults.input.pinch_zoom;
        settings.input_right_drag_gestures = defaults.input.right_drag_gestures;
        settings.desktop_notifications = defaults.desktop_notifications;
        settings.close_to_tray = defaults.appearance.close_to_tray;
        settings.extra_mpv_options_input.update(cx, |state, cx| {
            state.set_value(
                extra_mpv_options_editor_value(&defaults.advanced.extra_mpv_options),
                window,
                cx,
            );
        });
        settings.subtitle_font.update(cx, |state, cx| {
            state.set_value(defaults.subtitles.font.clone(), window, cx);
        });
        settings.ytdl_path_input.update(cx, |state, cx| {
            state.set_value(
                defaults
                    .network
                    .ytdl_path
                    .as_ref()
                    .map(|path| path.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                window,
                cx,
            );
        });
        settings.ytdl_binary = if external_ytdlp_available {
            detect_ytdl_binary(defaults.network.ytdl_path.as_deref())
        } else {
            None
        };
        settings.proxy_input.update(cx, |state, cx| {
            state.set_value(
                defaults.network.proxy.clone().unwrap_or_default(),
                window,
                cx,
            );
            state.set_masked(true, window, cx);
        });
        settings.user_agent_input.update(cx, |state, cx| {
            state.set_value(
                defaults.network.user_agent.clone().unwrap_or_default(),
                window,
                cx,
            );
        });
        settings.referrer_input.update(cx, |state, cx| {
            state.set_value(
                defaults.network.referrer.clone().unwrap_or_default(),
                window,
                cx,
            );
        });
        settings.headers_input.update(cx, |state, cx| {
            state.set_value(String::new(), window, cx);
        });
        settings.chapter_skip_intro.update(cx, |state, cx| {
            state.set_value(defaults.chapter_skip.intro_patterns.join(", "), window, cx);
        });
        settings.chapter_skip_outro.update(cx, |state, cx| {
            state.set_value(defaults.chapter_skip.outro_patterns.join(", "), window, cx);
        });
        settings.preferred_audio_input.update(cx, |state, cx| {
            state.set_value(defaults.audio.preferred_languages.clone(), window, cx);
        });
        settings.preferred_subtitle_input.update(cx, |state, cx| {
            state.set_value(defaults.subtitles.preferred_languages.clone(), window, cx);
        });
        // --- Subtitle Study Tools ---
        settings
            .opensubtitles_api_key_input
            .update(cx, |state, cx| {
                state.set_value(String::new(), window, cx);
                state.set_masked(true, window, cx);
            });
        let resolved = defaults.resolved_keybindings();
        for (action, _label, input) in &settings.shortcut_inputs {
            let chord = resolved.get(action).cloned().unwrap_or_default();
            input.update(cx, |state, cx| state.set_value(chord, window, cx));
        }
        // --- Video Crop, Export & Danmaku ---
        settings.danmaku_enabled = defaults.danmaku.enabled;
        settings.danmaku_auto_discover = defaults.danmaku.auto_discover;
        settings.danmaku_opacity = defaults.danmaku.opacity;
        settings.danmaku_font_scale = defaults.danmaku.font_scale;
        settings.danmaku_region = defaults.danmaku.region;
        settings.danmaku_scroll_duration = defaults.danmaku.scroll_duration_secs;
        settings.danmaku_blocklist_input.update(cx, |state, cx| {
            state.set_value(defaults.danmaku.blocked_keywords.join(", "), window, cx);
        });
        settings
            .subtitle_border_color_input
            .update(cx, |state, cx| {
                state.set_value(defaults.subtitles.border_color.clone(), window, cx);
            });
        settings.export_ffmpeg_path_input.update(cx, |state, cx| {
            state.set_value(
                defaults
                    .export
                    .ffmpeg_path
                    .as_ref()
                    .map(|path| path.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                window,
                cx,
            );
        });
        settings.audio_output_device_input.update(cx, |state, cx| {
            state.set_value(
                defaults.audio.output_device.clone().unwrap_or_default(),
                window,
                cx,
            );
        });
        let next_locale = Locale::from_language(settings.language);
        if next_locale != locale {
            self.locale = next_locale;
            self.refresh_placeholders(window, cx);
        }
        cx.notify();
    }

    pub(crate) fn save_settings_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut next = self.controller.config().clone();
        let playback_capabilities = self.controller.snapshot().capabilities.clone();
        let previous_ffmpeg_path = next.export.ffmpeg_path.clone();
        let entries = {
            let Some(Modal::Settings(settings)) = self.modal.as_ref() else {
                return;
            };
            settings
                .shortcut_inputs
                .iter()
                .map(|(action, label, input)| {
                    (
                        action.clone(),
                        label.clone(),
                        input.read(cx).value().trim().to_string(),
                    )
                })
                .collect::<Vec<_>>()
        };
        let keybindings = match validate_shortcut_draft(self.locale, &entries) {
            Ok(keybindings) => keybindings,
            Err(error) => {
                let tab = shortcut_error_tab(&error);
                let message = match error {
                    ShortcutDraftError::Invalid(message)
                    | ShortcutDraftError::Duplicate(message) => message,
                };
                if let Some(Modal::Settings(settings)) = &mut self.modal {
                    settings.tab = tab;
                    settings.confirm_reset_stats = false;
                }
                self.osd.show(message, Instant::now());
                self.controls_visible = true;
                cx.notify();
                return;
            }
        };
        let Some(Modal::Settings(settings)) = self.modal.as_ref() else {
            return;
        };
        let font = settings.subtitle_font.read(cx).value().trim().to_string();
        next.hwdec = settings.hwdec;
        next.video.deinterlace = settings.deinterlace;
        next.video.tone_mapping = settings.tone_mapping;
        next.video.deband = settings.deband;
        next.video.interpolation = settings.interpolation;
        next.video.active_shaders = settings.active_shaders.clone();
        next.video.shader_presets = settings.shader_presets.clone();
        let split_patterns = |value: String| -> Vec<String> {
            value
                .split(',')
                .map(|part| part.trim().to_string())
                .filter(|part| !part.is_empty())
                .collect()
        };
        next.chapter_skip = ChapterSkipConfig {
            mode: settings.chapter_skip_mode,
            intro_patterns: split_patterns(
                settings.chapter_skip_intro.read(cx).value().to_string(),
            ),
            outro_patterns: split_patterns(
                settings.chapter_skip_outro.read(cx).value().to_string(),
            ),
        };
        next.audio.preferred_languages =
            settings.preferred_audio_input.read(cx).value().to_string();
        next.audio.output_device =
            parse_audio_output_device_draft(&settings.audio_output_device_input.read(cx).value());
        next.subtitles.preferred_languages = settings
            .preferred_subtitle_input
            .read(cx)
            .value()
            .to_string();
        next.audio.normalization = settings.audio_normalization;
        // --- Audiophile Engine ---
        next.audio.replaygain_mode = settings.replaygain_mode;
        next.audio.replaygain_preamp_db = settings.replaygain_preamp_db;
        next.audio.gapless_audio_mode = settings.gapless_audio_mode;
        next.audio.channel_mix = settings.channel_mix;
        next.audio.crossfade_secs = settings.crossfade_secs;
        next.audio.eq_presets = settings.eq_presets.clone();
        next.resume_playback = settings.resume_playback;
        next.seek_thumbnails = settings.seek_thumbnails;
        next.default_repeat_mode = settings.repeat_mode;
        next.volume =
            capabilities::clamp_volume_for_capabilities(&playback_capabilities, settings.volume);
        next.speed =
            capabilities::clamp_speed_for_capabilities(&playback_capabilities, settings.speed);
        next.subtitles.auto_load = settings.subtitle_auto_load;
        next.subtitles.font = font;
        next.subtitles.font_size = settings.subtitle_font_size;
        next.subtitles.secondary_font_size = settings.subtitle_secondary_font_size;
        next.subtitles.codepage = settings.subtitle_codepage.clone();
        next.subtitles.delay_step = settings.subtitle_delay_step;
        next.subtitles.scale = settings.subtitle_scale;
        next.subtitles.pos = settings.subtitle_pos;
        next.subtitles.color = settings.subtitle_color.clone();
        next.subtitles.border_size = settings.subtitle_border_size;
        next.subtitles.border_color = settings
            .subtitle_border_color_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        next.subtitles.bg_opacity = settings.subtitle_bg_opacity;
        next.subtitles.bold = settings.subtitle_bold;
        next.subtitles.override_ass = settings.subtitle_override_ass;
        // --- Subtitle Study Tools ---
        next.subtitles.secondary_color = settings.subtitle_secondary_color.clone();
        next.subtitles.secondary_pos = settings.subtitle_secondary_pos;
        next.subtitles.secondary_scale = settings.subtitle_secondary_scale;
        next.subtitles.secondary_bold = settings.subtitle_secondary_bold;
        let opensubtitles_key = settings
            .opensubtitles_api_key_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        next.subtitles.opensubtitles_api_key =
            (!opensubtitles_key.is_empty()).then_some(opensubtitles_key);
        next.screenshots.directory = settings.screenshot_directory.clone();
        next.screenshots.format = settings.screenshot_format;
        next.export.directory = settings.export_directory.clone();
        next.export.ffmpeg_path =
            parse_optional_path_draft(&settings.export_ffmpeg_path_input.read(cx).value());
        next.keybindings = keybindings;

        let ytdl_path = settings.ytdl_path_input.read(cx).value().trim().to_string();
        let proxy = settings.proxy_input.read(cx).value().trim().to_string();
        let user_agent = settings
            .user_agent_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        let referrer = settings.referrer_input.read(cx).value().trim().to_string();
        let headers_raw = settings.headers_input.read(cx).value().to_string();
        next.network = NetworkConfig {
            ytdl_enabled: settings.ytdl_enabled,
            ytdl_path: if ytdl_path.is_empty() {
                None
            } else {
                Some(PathBuf::from(ytdl_path))
            },
            ytdl_quality: settings.ytdl_quality,
            proxy: (!proxy.is_empty()).then_some(proxy),
            user_agent: (!user_agent.is_empty()).then_some(user_agent),
            referrer: (!referrer.is_empty()).then_some(referrer),
            headers: parse_headers_editor_value(&headers_raw),
            cache_max_mib: settings.cache_max_mib,
            readahead_secs: settings.readahead_secs,
        };
        next.appearance.language = settings.language;
        next.appearance.theme_mode = settings.theme_mode;
        next.appearance.accent_color = settings.accent_color;
        next.appearance.hud_opacity = settings.hud_opacity;
        next.appearance.hud_auto_hide_secs = settings.hud_auto_hide_secs;
        next.appearance.mini_player_always_on_top = settings.mini_player_always_on_top;
        // --- Audio Visuals, Tags & Groups ---
        next.appearance.visualizer_mode = settings.visualizer_mode;
        next.appearance.dynamic_audio_backdrop = settings.dynamic_audio_backdrop;
        // --- Video Crop, Export & Danmaku ---
        next.danmaku.enabled = settings.danmaku_enabled;
        next.danmaku.auto_discover = settings.danmaku_auto_discover;
        next.danmaku.opacity = settings.danmaku_opacity;
        next.danmaku.font_scale = settings.danmaku_font_scale;
        next.danmaku.region = settings.danmaku_region;
        next.danmaku.scroll_duration_secs = settings.danmaku_scroll_duration;
        next.danmaku.blocked_keywords = settings
            .danmaku_blocklist_input
            .read(cx)
            .value()
            .split(',')
            .map(|part| part.trim().to_string())
            .filter(|part| !part.is_empty())
            .collect();
        // --- Profiles & Workflow ---
        next.auto_profiles_enabled = settings.auto_profiles_enabled;
        next.profiles = settings.profiles.clone();
        next.hold_space_2x = settings.hold_space_2x;
        next.hold_speed =
            lumina_core::clamp_hold_speed(capabilities::clamp_speed_for_capabilities(
                &playback_capabilities,
                lumina_core::clamp_hold_speed(settings.hold_speed),
            ));
        // --- Library Watch, Grid, Gestures & Tray ---
        next.library_auto_watch = settings.library_auto_watch;
        next.input.swipe_seek = settings.input_swipe_seek;
        next.input.pinch_zoom = settings.input_pinch_zoom;
        next.input.right_drag_gestures = settings.input_right_drag_gestures;
        next.desktop_notifications = settings.desktop_notifications;
        next.appearance.close_to_tray = settings.close_to_tray;
        next.advanced.extra_mpv_options = parse_extra_mpv_options_editor_value(
            &settings.extra_mpv_options_input.read(cx).value(),
        );
        match self.controller.update_config(next) {
            Ok(mut events) => {
                let config = self.controller.config().clone();
                if capabilities::video_probe_available()
                    && video_probe_ffmpeg_path_changed(
                        previous_ffmpeg_path.as_deref(),
                        config.export.ffmpeg_path.as_deref(),
                    )
                {
                    self.restart_video_probe_worker(config.export.ffmpeg_path.clone());
                }
                let apply_eq_draft = capabilities::supports_feature(
                    &self.controller.snapshot().capabilities,
                    BackendFeature::AudioEqualizer,
                );
                if let Some(eq) = self.settings_eq_draft.take()
                    && apply_eq_draft
                {
                    events.extend(self.controller.set_audio_equalizer(eq));
                }
                apply_theme_mode(config.appearance.theme_mode, window, cx);
                self.locale = Locale::from_language(config.appearance.language);
                self.refresh_placeholders(window, cx);
                keymap::register(cx, &config);
                let software_shader_note =
                    !config.video.active_shaders.is_empty() && self.is_software_renderer();
                // --- Video Crop, Export & Danmaku ---
                let danmaku_enabled = config.danmaku.enabled;
                self.close_modal(window, cx);
                self.apply_and_show(events, cx);
                self.sync_library_watcher();
                self.refresh_danmaku_after_settings(danmaku_enabled, cx);
                if software_shader_note {
                    self.osd.show(
                        i18n::translate(self.locale, Key::ShadersSoftwareNote),
                        Instant::now(),
                    );
                    self.controls_visible = true;
                    cx.notify();
                }
            }
            Err(err) => {
                self.osd.show(
                    self.locale
                        .fmt(Key::FailedSaveSettings, &[&err.to_string()]),
                    Instant::now(),
                );
                self.controls_visible = true;
                cx.notify();
            }
        }
    }
}

/// Switch the active Settings tab without disturbing unsaved draft fields.
/// Returns true when the transition enters the Audio tab and should refresh
/// the audio output device list.
pub(crate) fn switch_settings_tab(
    current: &mut SettingsTab,
    confirm_reset_stats: &mut bool,
    target: SettingsTab,
) -> bool {
    let entered_audio = *current != SettingsTab::Audio && target == SettingsTab::Audio;
    *current = target;
    if target != SettingsTab::Stats {
        *confirm_reset_stats = false;
    }
    entered_audio
}

/// Format HTTP headers for the multiline Settings textarea (one per line).
pub(crate) fn headers_editor_value(headers: &BTreeMap<String, String>) -> String {
    lumina_core::format_custom_headers(headers)
}

/// Parse the multiline HTTP headers textarea draft back into headers.
pub(crate) fn parse_headers_editor_value(raw: &str) -> BTreeMap<String, String> {
    parse_custom_headers(raw)
}

/// Format extra libmpv options for the multiline Settings textarea (one per line).
pub(crate) fn extra_mpv_options_editor_value(options: &BTreeMap<String, String>) -> String {
    format_extra_mpv_options(options)
}

/// Parse the multiline extra libmpv options textarea draft back into options.
pub(crate) fn parse_extra_mpv_options_editor_value(raw: &str) -> BTreeMap<String, String> {
    parse_extra_mpv_options(raw)
}

/// Normalize an audio output device draft; empty or `auto` selects system default.
pub(crate) fn parse_audio_output_device_draft(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Normalize an optional filesystem path draft.
pub(crate) fn parse_optional_path_draft(value: &str) -> Option<PathBuf> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| PathBuf::from(trimmed))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ShortcutDraftError {
    Invalid(String),
    Duplicate(String),
}

pub(crate) fn shortcut_error_tab(error: &ShortcutDraftError) -> SettingsTab {
    match error {
        ShortcutDraftError::Invalid(_) | ShortcutDraftError::Duplicate(_) => SettingsTab::Shortcuts,
    }
}

pub(crate) fn video_probe_ffmpeg_path_changed(
    previous: Option<&std::path::Path>,
    next: Option<&std::path::Path>,
) -> bool {
    previous != next
}

pub(crate) fn validate_shortcut_draft(
    locale: Locale,
    entries: &[(String, String, String)],
) -> Result<BTreeMap<String, String>, ShortcutDraftError> {
    let defaults = default_keybindings();
    let mut keybindings = BTreeMap::new();
    let mut current = BTreeMap::new();
    let mut labels = BTreeMap::new();
    for (action, label, chord) in entries {
        labels.insert(action.as_str(), label.as_str());
        let trimmed = chord.trim().to_string();
        if !keymap::validate_chord(&trimmed) {
            let display = shortcut_label(locale, action).unwrap_or(label.as_str());
            return Err(ShortcutDraftError::Invalid(
                locale.fmt(Key::InvalidShortcut, &[display, &trimmed]),
            ));
        }
        current.insert(action.clone(), trimmed.clone());
        if defaults.get(action).map(String::as_str) != Some(trimmed.as_str()) {
            keybindings.insert(action.clone(), trimmed);
        }
    }
    let duplicates = keymap::find_duplicate_chords(&current);
    if !duplicates.is_empty() {
        let mut conflicts = duplicates
            .into_iter()
            .map(|(chord, actions)| {
                let mut action_labels = actions
                    .iter()
                    .map(|action| {
                        let fallback = labels
                            .get(action.as_str())
                            .copied()
                            .unwrap_or(action.as_str());
                        format!(
                            "{} ({chord})",
                            shortcut_label(locale, action).unwrap_or(fallback)
                        )
                    })
                    .collect::<Vec<_>>();
                action_labels.sort();
                action_labels.join(" / ")
            })
            .collect::<Vec<_>>();
        conflicts.sort();
        let summary = conflicts.join(", ");
        return Err(ShortcutDraftError::Duplicate(
            locale.fmt(Key::DuplicateShortcutConflict, &[&summary]),
        ));
    }
    Ok(keybindings)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(pairs: &[(&str, &str, &str)]) -> Vec<(String, String, String)> {
        pairs
            .iter()
            .map(|(action, label, chord)| {
                (action.to_string(), label.to_string(), chord.to_string())
            })
            .collect()
    }

    #[test]
    fn invalid_shortcut_message_has_single_quotes_and_localized_label() {
        let error = validate_shortcut_draft(
            Locale::En,
            &entries(&[("play_pause", "Play / Pause", "not a chord")]),
        )
        .unwrap_err();
        assert_eq!(
            error,
            ShortcutDraftError::Invalid(
                "Invalid shortcut for Play / Pause: 'not a chord'".to_string()
            )
        );
        let error = validate_shortcut_draft(
            Locale::ZhCn,
            &entries(&[("play_pause", "Play / Pause", "not a chord")]),
        )
        .unwrap_err();
        match error {
            ShortcutDraftError::Invalid(message) => {
                assert!(message.contains("播放 / 暂停"), "{message}");
                assert!(message.contains("'not a chord'"), "{message}");
                assert!(!message.contains("''"), "{message}");
            }
            other => panic!("expected invalid shortcut error, got {other:?}"),
        }
    }

    #[test]
    fn duplicate_shortcut_draft_is_rejected_with_localized_warning() {
        let error = validate_shortcut_draft(
            Locale::En,
            &entries(&[
                ("play_pause", "Play / Pause", "m"),
                ("mute", "Mute / Unmute", "m"),
            ]),
        )
        .unwrap_err();
        match error {
            ShortcutDraftError::Duplicate(message) => {
                assert!(message.contains("Play / Pause"), "{message}");
                assert!(message.contains("Mute / Unmute"), "{message}");
            }
            other => panic!("expected duplicate shortcut error, got {other:?}"),
        }
        let error = validate_shortcut_draft(
            Locale::ZhCn,
            &entries(&[
                ("play_pause", "Play / Pause", "m"),
                ("mute", "Mute / Unmute", "m"),
            ]),
        )
        .unwrap_err();
        assert!(
            matches!(error, ShortcutDraftError::Duplicate(ref message) if message.contains("冲突"))
        );
    }

    #[test]
    fn valid_shortcut_draft_only_returns_changed_bindings() {
        let bindings = validate_shortcut_draft(
            Locale::En,
            &entries(&[
                ("play_pause", "Play / Pause", "ctrl-space"),
                ("mute", "Mute / Unmute", "m"),
            ]),
        )
        .unwrap();
        assert_eq!(
            bindings.get("play_pause").map(String::as_str),
            Some("ctrl-space")
        );
        assert!(!bindings.contains_key("mute"));
    }

    #[test]
    fn settings_tab_switch_preserves_stats_confirmation_only_on_stats() {
        let mut tab = SettingsTab::Playback;
        let mut confirm_reset_stats = true;
        let entered_audio =
            switch_settings_tab(&mut tab, &mut confirm_reset_stats, SettingsTab::Video);
        assert_eq!(tab, SettingsTab::Video);
        assert!(!confirm_reset_stats);
        assert!(!entered_audio);
        confirm_reset_stats = true;
        let entered_audio =
            switch_settings_tab(&mut tab, &mut confirm_reset_stats, SettingsTab::Audio);
        assert_eq!(tab, SettingsTab::Audio);
        assert!(!confirm_reset_stats);
        assert!(entered_audio);
        confirm_reset_stats = true;
        let entered_audio =
            switch_settings_tab(&mut tab, &mut confirm_reset_stats, SettingsTab::Audio);
        assert_eq!(tab, SettingsTab::Audio);
        assert!(!entered_audio);
        confirm_reset_stats = true;
        let entered_audio =
            switch_settings_tab(&mut tab, &mut confirm_reset_stats, SettingsTab::Stats);
        assert_eq!(tab, SettingsTab::Stats);
        assert!(confirm_reset_stats);
        assert!(!entered_audio);
    }

    #[test]
    fn settings_draft_normalizers_trim_and_drop_empty_or_auto_values() {
        assert_eq!(parse_audio_output_device_draft("   "), None);
        assert_eq!(parse_audio_output_device_draft("auto"), None);
        assert_eq!(parse_audio_output_device_draft("AUTO"), None);
        assert_eq!(
            parse_audio_output_device_draft(" pipewire/hdmi "),
            Some("pipewire/hdmi".to_string())
        );
        assert_eq!(parse_optional_path_draft("  "), None);
        assert_eq!(
            parse_optional_path_draft(" /usr/bin/ffmpeg "),
            Some(PathBuf::from("/usr/bin/ffmpeg"))
        );
    }

    #[test]
    fn multiline_settings_fields_use_textarea_state() {
        let _headers: fn(&SettingsModal) -> &Entity<TextareaState> = |m| &m.headers_input;
        let _mpv: fn(&SettingsModal) -> &Entity<TextareaState> = |m| &m.extra_mpv_options_input;
    }

    #[test]
    fn headers_and_extra_mpv_editor_values_round_trip_multiple_entries() {
        let mut headers = BTreeMap::new();
        headers.insert("Authorization".to_string(), "Bearer abc".to_string());
        headers.insert("X-Trace".to_string(), "3".to_string());
        let display = headers_editor_value(&headers);
        assert_eq!(display, "Authorization: Bearer abc\nX-Trace: 3");
        assert!(display.contains('\n'));
        assert_eq!(parse_headers_editor_value(&display), headers);

        let mut options = BTreeMap::new();
        options.insert("hwdec".to_string(), "auto-safe".to_string());
        options.insert("volume-max".to_string(), "170".to_string());
        let display = extra_mpv_options_editor_value(&options);
        assert_eq!(display, "hwdec = auto-safe\nvolume-max = 170");
        assert!(display.contains('\n'));
        assert_eq!(parse_extra_mpv_options_editor_value(&display), options);
    }

    #[test]
    fn settings_tab_routes_shader_management_to_video_tab() {
        assert_eq!(manage_shaders_settings_tab(), SettingsTab::Video);
        let mut tab = SettingsTab::Playback;
        let mut confirm = true;
        let entered_audio =
            switch_settings_tab(&mut tab, &mut confirm, manage_shaders_settings_tab());
        assert_eq!(tab, SettingsTab::Video);
        assert!(!entered_audio);
    }

    #[test]
    fn shortcut_errors_route_settings_to_shortcuts_tab() {
        assert_eq!(
            shortcut_error_tab(&ShortcutDraftError::Invalid("bad".into())),
            SettingsTab::Shortcuts
        );
        assert_eq!(
            shortcut_error_tab(&ShortcutDraftError::Duplicate("duplicate".into())),
            SettingsTab::Shortcuts
        );
    }

    #[test]
    fn ffmpeg_path_change_detection_triggers_probe_worker_restart() {
        let default_path = std::path::Path::new("/usr/bin/ffmpeg");
        let custom_path = std::path::Path::new("/opt/custom/ffmpeg");
        assert!(!video_probe_ffmpeg_path_changed(None, None));
        assert!(!video_probe_ffmpeg_path_changed(
            Some(default_path),
            Some(std::path::Path::new("/usr/bin/ffmpeg"))
        ));
        assert!(video_probe_ffmpeg_path_changed(None, Some(custom_path)));
        assert!(video_probe_ffmpeg_path_changed(Some(default_path), None));
        assert!(video_probe_ffmpeg_path_changed(
            Some(default_path),
            Some(custom_path)
        ));
    }
}
