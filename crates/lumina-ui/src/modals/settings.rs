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
    let effective_parity = capabilities::effective_parity_capabilities(&playback_capabilities);
    let some_capabilities_unavailable = BackendFeature::ALL
        .iter()
        .any(|feature| !playback_capabilities.supports(*feature))
        || lumina_core::ParityFeature::ALL
            .iter()
            .any(|feature| !capabilities::supports_parity_feature(&effective_parity, *feature));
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
        SettingsTab::Shortcuts => {
            render_shortcuts_tab(modal, locale, palette, &playback_capabilities, cx)
        }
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
        let snapshot = self.controller.snapshot();
        let default_ytdl_path = Config::default().network.ytdl_path;
        let draft =
            SettingsSaveDraft::reset_defaults(&snapshot.capabilities, &snapshot.hwdec_capabilities);
        let external_ytdlp_available = capabilities::external_ytdlp_available();
        let locale = self.locale;
        self.settings_eq_draft = None;
        let next_locale;
        {
            let Some(Modal::Settings(settings)) = self.modal.as_mut() else {
                return;
            };
            draft.write_to_modal(settings, window, cx);
            settings.discovered_shaders = discover_shader_files(&shaders_dir());
            settings.profile_editor = None;
            settings.ytdl_binary = if external_ytdlp_available {
                detect_ytdl_binary(default_ytdl_path.as_deref())
            } else {
                None
            };
            next_locale = Locale::from_language(settings.language);
        }
        if next_locale != locale {
            self.locale = next_locale;
            self.refresh_placeholders(window, cx);
        }
        cx.notify();
    }

    pub(crate) fn save_settings_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let previous_ffmpeg_path = self.controller.config().export.ffmpeg_path.clone();
        let draft = {
            let Some(Modal::Settings(settings)) = self.modal.as_ref() else {
                return;
            };
            SettingsSaveDraft::from_modal(settings, cx)
        };
        let playback_capabilities = self.controller.snapshot().capabilities.clone();
        let next = match draft.apply_to_config(
            self.controller.config(),
            &playback_capabilities,
            self.locale,
        ) {
            Ok(next) => next,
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

/// Owned snapshot of the Settings modal's editable values. Keeping the
/// modal-to-config mapping pure lets tests exercise save/reset/capability
/// behavior without constructing GPUI input entities or a window.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SettingsSaveDraft {
    pub hwdec: HwDecMode,
    pub deinterlace: DeinterlaceMode,
    pub tone_mapping: ToneMappingMode,
    pub deband: bool,
    pub interpolation: bool,
    pub active_shaders: Vec<String>,
    pub shader_presets: Vec<ShaderPreset>,
    pub chapter_skip_mode: SkipChapterMode,
    pub chapter_skip_intro: String,
    pub chapter_skip_outro: String,
    pub preferred_audio_languages: String,
    pub preferred_subtitle_languages: String,
    pub audio_output_device: String,
    pub audio_normalization: AudioNormalization,
    pub replaygain_mode: ReplayGainMode,
    pub replaygain_preamp_db: f32,
    pub gapless_audio_mode: GaplessAudioMode,
    pub channel_mix: AudioChannelMix,
    pub crossfade_secs: f32,
    pub eq_presets: Vec<CustomEqPreset>,
    pub resume_playback: bool,
    pub seek_thumbnails: bool,
    pub repeat_mode: RepeatMode,
    pub volume: f64,
    pub speed: f64,
    pub subtitle_auto_load: bool,
    pub subtitle_font: String,
    pub subtitle_font_size: f32,
    pub subtitle_secondary_font_size: f32,
    pub subtitle_codepage: String,
    pub subtitle_delay_step: f64,
    pub subtitle_scale: f32,
    pub subtitle_pos: u8,
    pub subtitle_color: String,
    pub subtitle_border_size: f32,
    pub subtitle_border_color: String,
    pub subtitle_bg_opacity: f32,
    pub subtitle_bold: bool,
    pub subtitle_override_ass: bool,
    pub subtitle_secondary_color: String,
    pub subtitle_secondary_pos: u8,
    pub subtitle_secondary_scale: f32,
    pub subtitle_secondary_bold: bool,
    pub opensubtitles_api_key: String,
    pub screenshot_directory: Option<PathBuf>,
    pub screenshot_format: ScreenshotFormat,
    pub export_directory: Option<PathBuf>,
    pub export_ffmpeg_path: String,
    pub ytdl_enabled: bool,
    pub ytdl_path: String,
    pub ytdl_quality: StreamQuality,
    pub proxy: String,
    pub user_agent: String,
    pub referrer: String,
    pub headers: String,
    pub cache_max_mib: u32,
    pub readahead_secs: u32,
    pub language: Language,
    pub theme_mode: AppThemeMode,
    pub accent_color: AccentColor,
    pub hud_opacity: f32,
    pub hud_auto_hide_secs: f32,
    pub mini_player_always_on_top: bool,
    pub visualizer_mode: VisualizerMode,
    pub dynamic_audio_backdrop: bool,
    pub danmaku_enabled: bool,
    pub danmaku_auto_discover: bool,
    pub danmaku_opacity: f32,
    pub danmaku_font_scale: f32,
    pub danmaku_region: lumina_core::DanmakuRegion,
    pub danmaku_scroll_duration_secs: f64,
    pub danmaku_blocked_keywords: String,
    pub auto_profiles_enabled: bool,
    pub profiles: Vec<PlaybackProfile>,
    pub hold_space_2x: bool,
    pub hold_speed: f64,
    pub library_auto_watch: bool,
    pub input_swipe_seek: bool,
    pub input_pinch_zoom: bool,
    pub input_right_drag_gestures: bool,
    pub desktop_notifications: bool,
    pub close_to_tray: bool,
    pub extra_mpv_options: String,
    pub shortcut_entries: Vec<(String, String, String)>,
}

fn default_shortcut_entries(config: &Config) -> Vec<(String, String, String)> {
    let resolved = config.resolved_keybindings();
    ACTION_LABELS
        .iter()
        .map(|(action, label)| {
            (
                action.to_string(),
                label.to_string(),
                resolved.get(*action).cloned().unwrap_or_default(),
            )
        })
        .collect()
}

impl SettingsSaveDraft {
    /// Seed a draft from a config snapshot, matching how the modal opens.
    pub(crate) fn from_config(config: &Config, capabilities: &PlaybackCapabilities) -> Self {
        Self {
            hwdec: config.hwdec,
            deinterlace: config.video.deinterlace,
            tone_mapping: config.video.tone_mapping,
            deband: config.video.deband,
            interpolation: config.video.interpolation,
            active_shaders: config.video.active_shaders.clone(),
            shader_presets: config.video.shader_presets.clone(),
            chapter_skip_mode: config.chapter_skip.mode,
            chapter_skip_intro: config.chapter_skip.intro_patterns.join(", "),
            chapter_skip_outro: config.chapter_skip.outro_patterns.join(", "),
            preferred_audio_languages: config.audio.preferred_languages.clone(),
            preferred_subtitle_languages: config.subtitles.preferred_languages.clone(),
            audio_output_device: config.audio.output_device.clone().unwrap_or_default(),
            audio_normalization: config.audio.normalization,
            replaygain_mode: config.audio.replaygain_mode,
            replaygain_preamp_db: config.audio.replaygain_preamp_db,
            gapless_audio_mode: config.audio.gapless_audio_mode,
            channel_mix: config.audio.channel_mix,
            crossfade_secs: config.audio.crossfade_secs,
            eq_presets: config.audio.eq_presets.clone(),
            resume_playback: config.resume_playback,
            seek_thumbnails: config.seek_thumbnails,
            repeat_mode: config.default_repeat_mode,
            volume: capabilities::clamp_volume_for_capabilities(capabilities, config.volume),
            speed: capabilities::clamp_speed_for_capabilities(capabilities, config.speed),
            subtitle_auto_load: config.subtitles.auto_load,
            subtitle_font: config.subtitles.font.clone(),
            subtitle_font_size: config.subtitles.font_size,
            subtitle_secondary_font_size: config.subtitles.secondary_font_size,
            subtitle_codepage: config.subtitles.codepage.clone(),
            subtitle_delay_step: config.subtitles.delay_step,
            subtitle_scale: config.subtitles.scale,
            subtitle_pos: config.subtitles.pos,
            subtitle_color: config.subtitles.color.clone(),
            subtitle_border_size: config.subtitles.border_size,
            subtitle_border_color: config.subtitles.border_color.clone(),
            subtitle_bg_opacity: config.subtitles.bg_opacity,
            subtitle_bold: config.subtitles.bold,
            subtitle_override_ass: config.subtitles.override_ass,
            subtitle_secondary_color: config.subtitles.secondary_color.clone(),
            subtitle_secondary_pos: config.subtitles.secondary_pos,
            subtitle_secondary_scale: config.subtitles.secondary_scale,
            subtitle_secondary_bold: config.subtitles.secondary_bold,
            opensubtitles_api_key: config
                .subtitles
                .opensubtitles_api_key
                .clone()
                .unwrap_or_default(),
            screenshot_directory: config.screenshots.directory.clone(),
            screenshot_format: config.screenshots.format,
            export_directory: config.export.directory.clone(),
            export_ffmpeg_path: config
                .export
                .ffmpeg_path
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default(),
            ytdl_enabled: config.network.ytdl_enabled,
            ytdl_path: config
                .network
                .ytdl_path
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default(),
            ytdl_quality: config.network.ytdl_quality,
            proxy: config.network.proxy.clone().unwrap_or_default(),
            user_agent: config.network.user_agent.clone().unwrap_or_default(),
            referrer: config.network.referrer.clone().unwrap_or_default(),
            headers: headers_editor_value(&config.network.headers),
            cache_max_mib: config.network.cache_max_mib,
            readahead_secs: config.network.readahead_secs,
            language: config.appearance.language,
            theme_mode: config.appearance.theme_mode,
            accent_color: config.appearance.accent_color,
            hud_opacity: config.appearance.hud_opacity,
            hud_auto_hide_secs: config.appearance.hud_auto_hide_secs,
            mini_player_always_on_top: config.appearance.mini_player_always_on_top,
            visualizer_mode: config.appearance.visualizer_mode,
            dynamic_audio_backdrop: config.appearance.dynamic_audio_backdrop,
            danmaku_enabled: config.danmaku.enabled,
            danmaku_auto_discover: config.danmaku.auto_discover,
            danmaku_opacity: config.danmaku.opacity,
            danmaku_font_scale: config.danmaku.font_scale,
            danmaku_region: config.danmaku.region,
            danmaku_scroll_duration_secs: config.danmaku.scroll_duration_secs,
            danmaku_blocked_keywords: config.danmaku.blocked_keywords.join(", "),
            auto_profiles_enabled: config.auto_profiles_enabled,
            profiles: config.profiles.clone(),
            hold_space_2x: config.hold_space_2x,
            hold_speed: lumina_core::clamp_hold_speed(capabilities::clamp_speed_for_capabilities(
                capabilities,
                lumina_core::clamp_hold_speed(config.hold_speed),
            )),
            library_auto_watch: config.library_auto_watch,
            input_swipe_seek: config.input.swipe_seek,
            input_pinch_zoom: config.input.pinch_zoom,
            input_right_drag_gestures: config.input.right_drag_gestures,
            desktop_notifications: config.desktop_notifications,
            close_to_tray: config.appearance.close_to_tray,
            extra_mpv_options: extra_mpv_options_editor_value(&config.advanced.extra_mpv_options),
            shortcut_entries: default_shortcut_entries(config),
        }
    }

    /// Defaults written by the modal Reset action, with backend capability
    /// clamping and hwdec-mode resolution applied.
    pub(crate) fn reset_defaults(
        capabilities: &PlaybackCapabilities,
        hwdec_capabilities: &HwDecCapabilities,
    ) -> Self {
        let defaults = Config::default();
        let mut draft = Self::from_config(&defaults, capabilities);
        draft.hwdec = hwdec_capabilities.resolve(defaults.hwdec);
        draft
    }

    /// Read the live modal, including entity-backed text fields.
    pub(crate) fn from_modal(settings: &SettingsModal, cx: &mut Context<PlayerView>) -> Self {
        let shortcut_entries = settings
            .shortcut_inputs
            .iter()
            .map(|(action, label, input)| {
                (
                    action.clone(),
                    label.clone(),
                    input.read(cx).value().trim().to_string(),
                )
            })
            .collect();
        Self {
            hwdec: settings.hwdec,
            deinterlace: settings.deinterlace,
            tone_mapping: settings.tone_mapping,
            deband: settings.deband,
            interpolation: settings.interpolation,
            active_shaders: settings.active_shaders.clone(),
            shader_presets: settings.shader_presets.clone(),
            chapter_skip_mode: settings.chapter_skip_mode,
            chapter_skip_intro: settings.chapter_skip_intro.read(cx).value().to_string(),
            chapter_skip_outro: settings.chapter_skip_outro.read(cx).value().to_string(),
            preferred_audio_languages: settings.preferred_audio_input.read(cx).value().to_string(),
            preferred_subtitle_languages: settings
                .preferred_subtitle_input
                .read(cx)
                .value()
                .to_string(),
            audio_output_device: settings
                .audio_output_device_input
                .read(cx)
                .value()
                .to_string(),
            audio_normalization: settings.audio_normalization,
            replaygain_mode: settings.replaygain_mode,
            replaygain_preamp_db: settings.replaygain_preamp_db,
            gapless_audio_mode: settings.gapless_audio_mode,
            channel_mix: settings.channel_mix,
            crossfade_secs: settings.crossfade_secs,
            eq_presets: settings.eq_presets.clone(),
            resume_playback: settings.resume_playback,
            seek_thumbnails: settings.seek_thumbnails,
            repeat_mode: settings.repeat_mode,
            volume: settings.volume,
            speed: settings.speed,
            subtitle_auto_load: settings.subtitle_auto_load,
            subtitle_font: settings.subtitle_font.read(cx).value().to_string(),
            subtitle_font_size: settings.subtitle_font_size,
            subtitle_secondary_font_size: settings.subtitle_secondary_font_size,
            subtitle_codepage: settings.subtitle_codepage.clone(),
            subtitle_delay_step: settings.subtitle_delay_step,
            subtitle_scale: settings.subtitle_scale,
            subtitle_pos: settings.subtitle_pos,
            subtitle_color: settings.subtitle_color.clone(),
            subtitle_border_size: settings.subtitle_border_size,
            subtitle_border_color: settings
                .subtitle_border_color_input
                .read(cx)
                .value()
                .to_string(),
            subtitle_bg_opacity: settings.subtitle_bg_opacity,
            subtitle_bold: settings.subtitle_bold,
            subtitle_override_ass: settings.subtitle_override_ass,
            subtitle_secondary_color: settings.subtitle_secondary_color.clone(),
            subtitle_secondary_pos: settings.subtitle_secondary_pos,
            subtitle_secondary_scale: settings.subtitle_secondary_scale,
            subtitle_secondary_bold: settings.subtitle_secondary_bold,
            opensubtitles_api_key: settings
                .opensubtitles_api_key_input
                .read(cx)
                .value()
                .to_string(),
            screenshot_directory: settings.screenshot_directory.clone(),
            screenshot_format: settings.screenshot_format,
            export_directory: settings.export_directory.clone(),
            export_ffmpeg_path: settings
                .export_ffmpeg_path_input
                .read(cx)
                .value()
                .to_string(),
            ytdl_enabled: settings.ytdl_enabled,
            ytdl_path: settings.ytdl_path_input.read(cx).value().to_string(),
            ytdl_quality: settings.ytdl_quality,
            proxy: settings.proxy_input.read(cx).value().to_string(),
            user_agent: settings.user_agent_input.read(cx).value().to_string(),
            referrer: settings.referrer_input.read(cx).value().to_string(),
            headers: settings.headers_input.read(cx).value().to_string(),
            cache_max_mib: settings.cache_max_mib,
            readahead_secs: settings.readahead_secs,
            language: settings.language,
            theme_mode: settings.theme_mode,
            accent_color: settings.accent_color,
            hud_opacity: settings.hud_opacity,
            hud_auto_hide_secs: settings.hud_auto_hide_secs,
            mini_player_always_on_top: settings.mini_player_always_on_top,
            visualizer_mode: settings.visualizer_mode,
            dynamic_audio_backdrop: settings.dynamic_audio_backdrop,
            danmaku_enabled: settings.danmaku_enabled,
            danmaku_auto_discover: settings.danmaku_auto_discover,
            danmaku_opacity: settings.danmaku_opacity,
            danmaku_font_scale: settings.danmaku_font_scale,
            danmaku_region: settings.danmaku_region,
            danmaku_scroll_duration_secs: settings.danmaku_scroll_duration,
            danmaku_blocked_keywords: settings
                .danmaku_blocklist_input
                .read(cx)
                .value()
                .to_string(),
            auto_profiles_enabled: settings.auto_profiles_enabled,
            profiles: settings.profiles.clone(),
            hold_space_2x: settings.hold_space_2x,
            hold_speed: settings.hold_speed,
            library_auto_watch: settings.library_auto_watch,
            input_swipe_seek: settings.input_swipe_seek,
            input_pinch_zoom: settings.input_pinch_zoom,
            input_right_drag_gestures: settings.input_right_drag_gestures,
            desktop_notifications: settings.desktop_notifications,
            close_to_tray: settings.close_to_tray,
            extra_mpv_options: settings
                .extra_mpv_options_input
                .read(cx)
                .value()
                .to_string(),
            shortcut_entries,
        }
    }

    /// Build the next config exactly like the Save/Apply button, returning
    /// shortcut validation errors before any controller state changes.
    pub(crate) fn apply_to_config(
        &self,
        base: &Config,
        capabilities: &PlaybackCapabilities,
        locale: Locale,
    ) -> Result<Config, ShortcutDraftError> {
        let keybindings = validate_shortcut_draft(locale, &self.shortcut_entries)?;
        let split_list = |value: &str| -> Vec<String> {
            value
                .split(',')
                .map(|part| part.trim().to_string())
                .filter(|part| !part.is_empty())
                .collect()
        };
        let mut next = base.clone();
        next.hwdec = self.hwdec;
        next.video.deinterlace = self.deinterlace;
        next.video.tone_mapping = self.tone_mapping;
        next.video.deband = self.deband;
        next.video.interpolation = self.interpolation;
        next.video.active_shaders = self.active_shaders.clone();
        next.video.shader_presets = self.shader_presets.clone();
        next.chapter_skip = ChapterSkipConfig {
            mode: self.chapter_skip_mode,
            intro_patterns: split_list(&self.chapter_skip_intro),
            outro_patterns: split_list(&self.chapter_skip_outro),
        };
        next.audio.preferred_languages = self.preferred_audio_languages.clone();
        next.audio.output_device = parse_audio_output_device_draft(&self.audio_output_device);
        next.subtitles.preferred_languages = self.preferred_subtitle_languages.clone();
        next.audio.normalization = self.audio_normalization;
        next.audio.replaygain_mode = self.replaygain_mode;
        next.audio.replaygain_preamp_db = self.replaygain_preamp_db;
        next.audio.gapless_audio_mode = self.gapless_audio_mode;
        next.audio.channel_mix = self.channel_mix;
        next.audio.crossfade_secs = self.crossfade_secs;
        next.audio.eq_presets = self.eq_presets.clone();
        next.resume_playback = self.resume_playback;
        next.seek_thumbnails = self.seek_thumbnails;
        next.default_repeat_mode = self.repeat_mode;
        next.volume = capabilities::clamp_volume_for_capabilities(capabilities, self.volume);
        next.speed = capabilities::clamp_speed_for_capabilities(capabilities, self.speed);
        next.subtitles.auto_load = self.subtitle_auto_load;
        next.subtitles.font = self.subtitle_font.trim().to_string();
        next.subtitles.font_size = self.subtitle_font_size;
        next.subtitles.secondary_font_size = self.subtitle_secondary_font_size;
        next.subtitles.codepage = self.subtitle_codepage.clone();
        next.subtitles.delay_step = self.subtitle_delay_step;
        next.subtitles.scale = self.subtitle_scale;
        next.subtitles.pos = self.subtitle_pos;
        next.subtitles.color = self.subtitle_color.clone();
        next.subtitles.border_size = self.subtitle_border_size;
        next.subtitles.border_color = self.subtitle_border_color.trim().to_string();
        next.subtitles.bg_opacity = self.subtitle_bg_opacity;
        next.subtitles.bold = self.subtitle_bold;
        next.subtitles.override_ass = self.subtitle_override_ass;
        next.subtitles.secondary_color = self.subtitle_secondary_color.clone();
        next.subtitles.secondary_pos = self.subtitle_secondary_pos;
        next.subtitles.secondary_scale = self.subtitle_secondary_scale;
        next.subtitles.secondary_bold = self.subtitle_secondary_bold;
        let opensubtitles_key = self.opensubtitles_api_key.trim().to_string();
        next.subtitles.opensubtitles_api_key =
            (!opensubtitles_key.is_empty()).then_some(opensubtitles_key);
        next.screenshots.directory = self.screenshot_directory.clone();
        next.screenshots.format = self.screenshot_format;
        next.export.directory = self.export_directory.clone();
        next.export.ffmpeg_path = parse_optional_path_draft(&self.export_ffmpeg_path);
        next.keybindings = keybindings;
        let ytdl_path = self.ytdl_path.trim().to_string();
        let proxy = self.proxy.trim().to_string();
        let user_agent = self.user_agent.trim().to_string();
        let referrer = self.referrer.trim().to_string();
        next.network = NetworkConfig {
            ytdl_enabled: self.ytdl_enabled,
            ytdl_path: if ytdl_path.is_empty() {
                None
            } else {
                Some(PathBuf::from(ytdl_path))
            },
            ytdl_quality: self.ytdl_quality,
            proxy: (!proxy.is_empty()).then_some(proxy),
            user_agent: (!user_agent.is_empty()).then_some(user_agent),
            referrer: (!referrer.is_empty()).then_some(referrer),
            headers: parse_headers_editor_value(&self.headers),
            cache_max_mib: self.cache_max_mib,
            readahead_secs: self.readahead_secs,
        };
        next.appearance.language = self.language;
        next.appearance.theme_mode = self.theme_mode;
        next.appearance.accent_color = self.accent_color;
        next.appearance.hud_opacity = self.hud_opacity;
        next.appearance.hud_auto_hide_secs = self.hud_auto_hide_secs;
        next.appearance.mini_player_always_on_top = self.mini_player_always_on_top;
        next.appearance.visualizer_mode = self.visualizer_mode;
        next.appearance.dynamic_audio_backdrop = self.dynamic_audio_backdrop;
        next.danmaku.enabled = self.danmaku_enabled;
        next.danmaku.auto_discover = self.danmaku_auto_discover;
        next.danmaku.opacity = self.danmaku_opacity;
        next.danmaku.font_scale = self.danmaku_font_scale;
        next.danmaku.region = self.danmaku_region;
        next.danmaku.scroll_duration_secs = self.danmaku_scroll_duration_secs;
        next.danmaku.blocked_keywords = split_list(&self.danmaku_blocked_keywords);
        next.auto_profiles_enabled = self.auto_profiles_enabled;
        next.profiles = self.profiles.clone();
        next.hold_space_2x = self.hold_space_2x;
        next.hold_speed =
            lumina_core::clamp_hold_speed(capabilities::clamp_speed_for_capabilities(
                capabilities,
                lumina_core::clamp_hold_speed(self.hold_speed),
            ));
        next.library_auto_watch = self.library_auto_watch;
        next.input.swipe_seek = self.input_swipe_seek;
        next.input.pinch_zoom = self.input_pinch_zoom;
        next.input.right_drag_gestures = self.input_right_drag_gestures;
        next.desktop_notifications = self.desktop_notifications;
        next.appearance.close_to_tray = self.close_to_tray;
        next.advanced.extra_mpv_options =
            parse_extra_mpv_options_editor_value(&self.extra_mpv_options);
        Ok(next)
    }

    /// Write the draft back into the modal, including entity-backed inputs.
    pub(crate) fn write_to_modal(
        &self,
        settings: &mut SettingsModal,
        window: &mut Window,
        cx: &mut Context<PlayerView>,
    ) {
        settings.hwdec = self.hwdec;
        settings.deinterlace = self.deinterlace;
        settings.tone_mapping = self.tone_mapping;
        settings.deband = self.deband;
        settings.interpolation = self.interpolation;
        settings.active_shaders = self.active_shaders.clone();
        settings.shader_presets = self.shader_presets.clone();
        settings.chapter_skip_mode = self.chapter_skip_mode;
        settings.audio_normalization = self.audio_normalization;
        settings.replaygain_mode = self.replaygain_mode;
        settings.replaygain_preamp_db = self.replaygain_preamp_db;
        settings.gapless_audio_mode = self.gapless_audio_mode;
        settings.channel_mix = self.channel_mix;
        settings.crossfade_secs = self.crossfade_secs;
        settings.eq_presets = self.eq_presets.clone();
        settings.resume_playback = self.resume_playback;
        settings.seek_thumbnails = self.seek_thumbnails;
        settings.repeat_mode = self.repeat_mode;
        settings.volume = self.volume;
        settings.speed = self.speed;
        settings.subtitle_auto_load = self.subtitle_auto_load;
        settings.subtitle_font_size = self.subtitle_font_size;
        settings.subtitle_secondary_font_size = self.subtitle_secondary_font_size;
        settings.subtitle_codepage = self.subtitle_codepage.clone();
        settings.subtitle_delay_step = self.subtitle_delay_step;
        settings.subtitle_scale = self.subtitle_scale;
        settings.subtitle_pos = self.subtitle_pos;
        settings.subtitle_color = self.subtitle_color.clone();
        settings.subtitle_border_size = self.subtitle_border_size;
        settings.subtitle_bg_opacity = self.subtitle_bg_opacity;
        settings.subtitle_bold = self.subtitle_bold;
        settings.subtitle_override_ass = self.subtitle_override_ass;
        settings.subtitle_secondary_color = self.subtitle_secondary_color.clone();
        settings.subtitle_secondary_pos = self.subtitle_secondary_pos;
        settings.subtitle_secondary_scale = self.subtitle_secondary_scale;
        settings.subtitle_secondary_bold = self.subtitle_secondary_bold;
        settings.screenshot_directory = self.screenshot_directory.clone();
        settings.screenshot_format = self.screenshot_format;
        settings.export_directory = self.export_directory.clone();
        settings.ytdl_enabled = self.ytdl_enabled;
        settings.ytdl_quality = self.ytdl_quality;
        settings.cache_max_mib = self.cache_max_mib;
        settings.readahead_secs = self.readahead_secs;
        settings.language = self.language;
        settings.theme_mode = self.theme_mode;
        settings.accent_color = self.accent_color;
        settings.hud_opacity = self.hud_opacity;
        settings.hud_auto_hide_secs = self.hud_auto_hide_secs;
        settings.mini_player_always_on_top = self.mini_player_always_on_top;
        settings.visualizer_mode = self.visualizer_mode;
        settings.dynamic_audio_backdrop = self.dynamic_audio_backdrop;
        settings.danmaku_enabled = self.danmaku_enabled;
        settings.danmaku_auto_discover = self.danmaku_auto_discover;
        settings.danmaku_opacity = self.danmaku_opacity;
        settings.danmaku_font_scale = self.danmaku_font_scale;
        settings.danmaku_region = self.danmaku_region;
        settings.danmaku_scroll_duration = self.danmaku_scroll_duration_secs;
        settings.auto_profiles_enabled = self.auto_profiles_enabled;
        settings.profiles = self.profiles.clone();
        settings.hold_space_2x = self.hold_space_2x;
        settings.hold_speed = self.hold_speed;
        settings.library_auto_watch = self.library_auto_watch;
        settings.input_swipe_seek = self.input_swipe_seek;
        settings.input_pinch_zoom = self.input_pinch_zoom;
        settings.input_right_drag_gestures = self.input_right_drag_gestures;
        settings.desktop_notifications = self.desktop_notifications;
        settings.close_to_tray = self.close_to_tray;

        settings.subtitle_font.update(cx, |state, cx| {
            state.set_value(self.subtitle_font.clone(), window, cx);
        });
        settings
            .subtitle_border_color_input
            .update(cx, |state, cx| {
                state.set_value(self.subtitle_border_color.clone(), window, cx);
            });
        settings
            .opensubtitles_api_key_input
            .update(cx, |state, cx| {
                state.set_value(self.opensubtitles_api_key.clone(), window, cx);
                state.set_masked(true, window, cx);
            });
        settings.export_ffmpeg_path_input.update(cx, |state, cx| {
            state.set_value(self.export_ffmpeg_path.clone(), window, cx);
        });
        settings.audio_output_device_input.update(cx, |state, cx| {
            state.set_value(self.audio_output_device.clone(), window, cx);
        });
        settings.ytdl_path_input.update(cx, |state, cx| {
            state.set_value(self.ytdl_path.clone(), window, cx);
        });
        settings.proxy_input.update(cx, |state, cx| {
            state.set_value(self.proxy.clone(), window, cx);
            state.set_masked(true, window, cx);
        });
        settings.user_agent_input.update(cx, |state, cx| {
            state.set_value(self.user_agent.clone(), window, cx);
        });
        settings.referrer_input.update(cx, |state, cx| {
            state.set_value(self.referrer.clone(), window, cx);
        });
        settings.headers_input.update(cx, |state, cx| {
            state.set_value(self.headers.clone(), window, cx);
        });
        settings.chapter_skip_intro.update(cx, |state, cx| {
            state.set_value(self.chapter_skip_intro.clone(), window, cx);
        });
        settings.chapter_skip_outro.update(cx, |state, cx| {
            state.set_value(self.chapter_skip_outro.clone(), window, cx);
        });
        settings.preferred_audio_input.update(cx, |state, cx| {
            state.set_value(self.preferred_audio_languages.clone(), window, cx);
        });
        settings.preferred_subtitle_input.update(cx, |state, cx| {
            state.set_value(self.preferred_subtitle_languages.clone(), window, cx);
        });
        settings.danmaku_blocklist_input.update(cx, |state, cx| {
            state.set_value(self.danmaku_blocked_keywords.clone(), window, cx);
        });
        settings.extra_mpv_options_input.update(cx, |state, cx| {
            state.set_value(self.extra_mpv_options.clone(), window, cx);
        });
        for (action, _label, input) in &settings.shortcut_inputs {
            let chord = self
                .shortcut_entries
                .iter()
                .find(|(draft_action, _, _)| draft_action == action)
                .map(|(_, _, chord)| chord.clone())
                .unwrap_or_default();
            input.update(cx, |state, cx| state.set_value(chord, window, cx));
        }
    }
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
    struct SettingsTestBackend {
        commands: crossbeam_channel::Sender<lumina_core::PlaybackCommand>,
        events: crossbeam_channel::Receiver<lumina_core::PlaybackEvent>,
        capabilities: PlaybackCapabilities,
    }

    impl lumina_core::PlaybackBackend for SettingsTestBackend {
        fn send_command(
            &self,
            cmd: lumina_core::PlaybackCommand,
        ) -> Result<(), lumina_core::CoreError> {
            self.commands
                .send(cmd)
                .map_err(|err| lumina_core::CoreError::Backend(err.to_string()))
        }

        fn subscribe_events(&self) -> crossbeam_channel::Receiver<lumina_core::PlaybackEvent> {
            self.events.clone()
        }

        fn shutdown(&self) {}

        fn capabilities(&self) -> PlaybackCapabilities {
            self.capabilities.clone()
        }
    }

    fn settings_test_dir(label: &str) -> PathBuf {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "lumina-settings-{label}-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn settings_test_controller(
        config: Config,
        config_path: PathBuf,
        capabilities: PlaybackCapabilities,
    ) -> (
        lumina_core::PlaybackController,
        crossbeam_channel::Receiver<lumina_core::PlaybackCommand>,
    ) {
        let db = lumina_core::LibraryDb::open_in_memory().unwrap();
        let (command_tx, commands) = crossbeam_channel::unbounded();
        let (_event_tx, events) = crossbeam_channel::unbounded();
        let backend = std::sync::Arc::new(SettingsTestBackend {
            commands: command_tx,
            events,
            capabilities,
        });
        let controller =
            lumina_core::PlaybackController::new(backend, db, config).with_config_path(config_path);
        (controller, commands)
    }

    fn restricted_settings_capabilities() -> PlaybackCapabilities {
        let mut capabilities = PlaybackCapabilities::desktop_full(HwDecCapabilities {
            modes: vec![HwDecMode::Off],
        });
        capabilities.features = vec![BackendFeature::LocalPathSource];
        capabilities.volume_min = 10.0;
        capabilities.volume_max = 80.0;
        capabilities.speed_range = lumina_core::backend::SpeedRange { min: 0.5, max: 1.5 };
        capabilities
    }

    #[test]
    fn settings_save_draft_edits_config_snapshot_and_persists_to_disk() {
        let dir = settings_test_dir("save");
        let config_path = dir.join("config.toml");
        let initial = Config {
            window_width: Some(1024),
            window_height: Some(600),
            ..Config::default()
        };
        initial.save_to(&config_path).unwrap();
        let (mut controller, commands) = settings_test_controller(
            initial.clone(),
            config_path.clone(),
            PlaybackCapabilities::default(),
        );
        let capabilities = controller.snapshot().capabilities.clone();

        let mut draft = SettingsSaveDraft::from_config(controller.config(), &capabilities);
        // Editing the draft (including fields that previously lived in modal
        // input entities) must not mutate the live controller until Save.
        draft.hwdec = HwDecMode::VaApi;
        draft.deinterlace = DeinterlaceMode::On;
        draft.tone_mapping = ToneMappingMode::Bt2390;
        draft.deband = true;
        draft.interpolation = true;
        draft.active_shaders = vec!["/tmp/shaders/grade.glsl".to_string()];
        draft.chapter_skip_mode = SkipChapterMode::AutoSkip;
        draft.chapter_skip_intro = " Intro , Opening ".to_string();
        draft.chapter_skip_outro = "Outro, Credits".to_string();
        draft.preferred_audio_languages = "ja, en".to_string();
        draft.preferred_subtitle_languages = "en, zh".to_string();
        draft.audio_output_device = " pipewire/hdmi ".to_string();
        draft.audio_normalization = AudioNormalization::EbuR128;
        draft.replaygain_mode = ReplayGainMode::Album;
        draft.replaygain_preamp_db = 2.5;
        draft.gapless_audio_mode = GaplessAudioMode::On;
        draft.channel_mix = AudioChannelMix::NightMode;
        draft.crossfade_secs = 1.5;
        draft.resume_playback = false;
        draft.seek_thumbnails = false;
        draft.repeat_mode = RepeatMode::RepeatAll;
        draft.volume = 130.0;
        draft.speed = 1.4;
        draft.subtitle_auto_load = false;
        draft.subtitle_font = "  Noto Sans Mono  ".to_string();
        draft.subtitle_font_size = 48.0;
        draft.subtitle_secondary_font_size = 28.0;
        draft.subtitle_codepage = "gb18030".to_string();
        draft.subtitle_delay_step = 0.25;
        draft.subtitle_scale = 1.25;
        draft.subtitle_pos = 80;
        draft.subtitle_color = "#FFAA00".to_string();
        draft.subtitle_border_size = 3.5;
        draft.subtitle_border_color = " #112233 ".to_string();
        draft.subtitle_bg_opacity = 0.4;
        draft.subtitle_bold = true;
        draft.subtitle_override_ass = true;
        draft.subtitle_secondary_color = "#00AAFF".to_string();
        draft.subtitle_secondary_pos = 20;
        draft.subtitle_secondary_scale = 0.9;
        draft.subtitle_secondary_bold = true;
        draft.opensubtitles_api_key = "  secret-key  ".to_string();
        draft.screenshot_directory = Some(PathBuf::from("/tmp/shots"));
        draft.screenshot_format = ScreenshotFormat::Jpeg;
        draft.export_directory = Some(PathBuf::from("/tmp/clips"));
        draft.export_ffmpeg_path = " /opt/ffmpeg/bin/ffmpeg ".to_string();
        draft.ytdl_enabled = false;
        draft.ytdl_path = " /opt/yt-dlp ".to_string();
        draft.ytdl_quality = StreamQuality::Max720p;
        draft.proxy = " http://proxy.local:8080 ".to_string();
        draft.user_agent = " LuminaTest/1.0 ".to_string();
        draft.referrer = " https://ref.example ".to_string();
        draft.headers = "X-Trace: abc\nAuthorization: Bearer token".to_string();
        draft.cache_max_mib = 256;
        draft.readahead_secs = 45;
        draft.language = Language::ZhCn;
        draft.theme_mode = AppThemeMode::Dark;
        draft.accent_color = AccentColor::Emerald;
        draft.hud_opacity = 0.7;
        draft.hud_auto_hide_secs = 4.0;
        draft.mini_player_always_on_top = false;
        draft.visualizer_mode = lumina_core::VisualizerMode::Waveform;
        draft.dynamic_audio_backdrop = false;
        draft.danmaku_enabled = false;
        draft.danmaku_auto_discover = false;
        draft.danmaku_opacity = 0.6;
        draft.danmaku_font_scale = 1.2;
        draft.danmaku_region = lumina_core::DanmakuRegion::TopThird;
        draft.danmaku_scroll_duration_secs = 7.5;
        draft.danmaku_blocked_keywords = " spoiler , ad ".to_string();
        draft.auto_profiles_enabled = false;
        draft.hold_space_2x = false;
        draft.hold_speed = 2.5;
        draft.library_auto_watch = false;
        draft.input_swipe_seek = false;
        draft.input_pinch_zoom = false;
        draft.input_right_drag_gestures = false;
        draft.desktop_notifications = true;
        draft.close_to_tray = true;
        draft.extra_mpv_options = "hwdec-fallback = no\nvolume-max = 170".to_string();
        let play_pause = draft
            .shortcut_entries
            .iter()
            .position(|(action, _, _)| action == "play_pause")
            .expect("play_pause shortcut entry");
        draft.shortcut_entries[play_pause].2 = "ctrl-space".to_string();

        assert_eq!(controller.config().volume, 100.0);
        assert_eq!(
            Config::load_from(&config_path).unwrap().volume,
            100.0,
            "draft edits must not persist before Save/Apply"
        );

        let next = draft
            .apply_to_config(controller.config(), &capabilities, Locale::En)
            .unwrap();
        let events = controller.update_config(next).unwrap();

        // Config in memory matches the edited draft and capability validation.
        let config = controller.config();
        assert_eq!(config.hwdec, HwDecMode::VaApi);
        assert_eq!(config.video.deinterlace, DeinterlaceMode::On);
        assert_eq!(config.video.tone_mapping, ToneMappingMode::Bt2390);
        assert!(config.video.deband && config.video.interpolation);
        assert_eq!(
            config.video.active_shaders,
            vec!["/tmp/shaders/grade.glsl".to_string()]
        );
        assert_eq!(config.chapter_skip.mode, SkipChapterMode::AutoSkip);
        assert_eq!(config.chapter_skip.intro_patterns, vec!["Intro", "Opening"]);
        assert_eq!(config.chapter_skip.outro_patterns, vec!["Outro", "Credits"]);
        assert_eq!(config.audio.preferred_languages, "ja,en");
        assert_eq!(config.subtitles.preferred_languages, "en,zh");
        assert_eq!(config.audio.output_device.as_deref(), Some("pipewire/hdmi"));
        assert_eq!(config.audio.normalization, AudioNormalization::EbuR128);
        assert_eq!(config.audio.replaygain_mode, ReplayGainMode::Album);
        assert_eq!(config.audio.replaygain_preamp_db, 2.5);
        assert_eq!(config.audio.gapless_audio_mode, GaplessAudioMode::On);
        assert_eq!(config.audio.channel_mix, AudioChannelMix::NightMode);
        assert_eq!(config.audio.crossfade_secs, 1.5);
        assert!(!config.resume_playback && !config.seek_thumbnails);
        assert_eq!(config.default_repeat_mode, RepeatMode::RepeatAll);
        assert_eq!(config.volume, 130.0);
        assert_eq!(config.speed, 1.4);
        assert!(!config.subtitles.auto_load);
        assert_eq!(config.subtitles.font, "Noto Sans Mono");
        assert_eq!(config.subtitles.font_size, 48.0);
        assert_eq!(config.subtitles.secondary_font_size, 28.0);
        assert_eq!(config.subtitles.codepage, "gb18030");
        assert_eq!(config.subtitles.delay_step, 0.25);
        assert_eq!(config.subtitles.scale, 1.25);
        assert_eq!(config.subtitles.pos, 80);
        assert_eq!(config.subtitles.color, "#FFAA00");
        assert_eq!(config.subtitles.border_size, 3.5);
        assert_eq!(config.subtitles.border_color, "#112233");
        assert_eq!(config.subtitles.bg_opacity, 0.4);
        assert!(config.subtitles.bold && config.subtitles.override_ass);
        assert_eq!(config.subtitles.secondary_color, "#00AAFF");
        assert_eq!(config.subtitles.secondary_pos, 20);
        assert_eq!(config.subtitles.secondary_scale, 0.9);
        assert!(config.subtitles.secondary_bold);
        assert_eq!(
            config.subtitles.opensubtitles_api_key.as_deref(),
            Some("secret-key")
        );
        assert_eq!(
            config.screenshots.directory,
            Some(PathBuf::from("/tmp/shots"))
        );
        assert_eq!(config.screenshots.format, ScreenshotFormat::Jpeg);
        assert_eq!(config.export.directory, Some(PathBuf::from("/tmp/clips")));
        assert_eq!(
            config.export.ffmpeg_path,
            Some(PathBuf::from("/opt/ffmpeg/bin/ffmpeg"))
        );
        assert_eq!(config.keybindings.len(), 1);
        assert_eq!(
            config.keybindings.get("play_pause").map(String::as_str),
            Some("ctrl-space")
        );
        assert_eq!(
            config.network,
            NetworkConfig {
                ytdl_enabled: false,
                ytdl_path: Some(PathBuf::from("/opt/yt-dlp")),
                ytdl_quality: StreamQuality::Max720p,
                proxy: Some("http://proxy.local:8080".to_string()),
                user_agent: Some("LuminaTest/1.0".to_string()),
                referrer: Some("https://ref.example".to_string()),
                headers: parse_custom_headers("X-Trace: abc\nAuthorization: Bearer token"),
                cache_max_mib: 256,
                readahead_secs: 45,
            }
        );
        assert_eq!(config.appearance.language, Language::ZhCn);
        assert_eq!(config.appearance.theme_mode, AppThemeMode::Dark);
        assert_eq!(config.appearance.accent_color, AccentColor::Emerald);
        assert_eq!(config.appearance.hud_opacity, 0.7);
        assert_eq!(config.appearance.hud_auto_hide_secs, 4.0);
        assert!(!config.appearance.mini_player_always_on_top);
        assert_eq!(
            config.appearance.visualizer_mode,
            lumina_core::VisualizerMode::Waveform
        );
        assert!(!config.appearance.dynamic_audio_backdrop);
        assert!(config.appearance.close_to_tray);
        assert!(!config.danmaku.enabled && !config.danmaku.auto_discover);
        assert_eq!(config.danmaku.opacity, 0.6);
        assert_eq!(config.danmaku.font_scale, 1.2);
        assert_eq!(config.danmaku.region, lumina_core::DanmakuRegion::TopThird);
        assert_eq!(config.danmaku.scroll_duration_secs, 7.5);
        assert_eq!(config.danmaku.blocked_keywords, vec!["spoiler", "ad"]);
        assert!(!config.auto_profiles_enabled);
        assert!(!config.hold_space_2x);
        assert_eq!(config.hold_speed, 2.5);
        assert!(!config.library_auto_watch);
        assert!(
            !config.input.swipe_seek
                && !config.input.pinch_zoom
                && !config.input.right_drag_gestures
        );
        assert!(config.desktop_notifications);
        assert_eq!(
            config
                .advanced
                .extra_mpv_options
                .get("hwdec-fallback")
                .map(String::as_str),
            Some("no")
        );
        assert_eq!(
            config
                .advanced
                .extra_mpv_options
                .get("volume-max")
                .map(String::as_str),
            Some("170")
        );
        assert_eq!(config.window_width, Some(1024));
        assert_eq!(config.window_height, Some(600));

        // Snapshot reflects the live-applied fields.
        let snapshot = controller.snapshot();
        assert_eq!(snapshot.volume, 130.0);
        assert_eq!(snapshot.speed, 1.4);
        assert_eq!(snapshot.subtitle_scale, 1.25);
        assert_eq!(snapshot.subtitle_pos, 80);
        assert_eq!(snapshot.deinterlace, DeinterlaceMode::On);
        assert_eq!(snapshot.tone_mapping, ToneMappingMode::Bt2390);
        assert!(snapshot.deband && snapshot.interpolation);
        assert_eq!(
            snapshot.active_shaders,
            vec!["/tmp/shaders/grade.glsl".to_string()]
        );
        assert_eq!(snapshot.audio_normalization, AudioNormalization::EbuR128);
        assert_eq!(snapshot.replaygain_mode, ReplayGainMode::Album);
        assert_eq!(snapshot.replaygain_preamp_db, 2.5);
        assert_eq!(snapshot.gapless_audio_mode, GaplessAudioMode::On);
        assert_eq!(snapshot.audio_channel_mix, AudioChannelMix::NightMode);
        assert_eq!(snapshot.crossfade_secs, 1.5);
        assert_eq!(snapshot.hwdec_requested, HwDecMode::VaApi);
        assert_eq!(snapshot.repeat_mode, RepeatMode::RepeatAll);
        assert_eq!(snapshot.active_audio_device, "pipewire/hdmi");
        assert!(
            events.iter().any(|event| matches!(
                event,
                lumina_core::ControllerEvent::Osd(lumina_core::OsdMessage::SettingsSaved)
            )),
            "save should emit SettingsSaved OSD, got {events:?}"
        );

        // Persisted config.toml round-trips the edited values.
        let loaded = Config::load_from(&config_path).unwrap();
        assert_eq!(loaded.volume, 130.0);
        assert_eq!(loaded.speed, 1.4);
        assert_eq!(
            loaded.subtitles.opensubtitles_api_key.as_deref(),
            Some("secret-key")
        );
        assert_eq!(
            loaded.export.ffmpeg_path,
            Some(PathBuf::from("/opt/ffmpeg/bin/ffmpeg"))
        );
        assert_eq!(loaded.network.ytdl_quality, StreamQuality::Max720p);
        assert_eq!(loaded.network.cache_max_mib, 256);
        assert_eq!(loaded.appearance.language, Language::ZhCn);
        assert_eq!(loaded.danmaku.blocked_keywords, vec!["spoiler", "ad"]);
        assert_eq!(
            loaded.keybindings.get("play_pause").map(String::as_str),
            Some("ctrl-space")
        );

        // Live commands were issued for representative changed settings.
        let mut sent = Vec::new();
        while let Ok(command) = commands.try_recv() {
            sent.push(command);
        }
        assert!(sent.iter().any(|cmd| matches!(cmd, lumina_core::PlaybackCommand::SetVolume(v) if (*v - 130.0).abs() < f64::EPSILON)));
        assert!(sent.iter().any(|cmd| matches!(cmd, lumina_core::PlaybackCommand::SetSpeed(v) if (*v - 1.4).abs() < f64::EPSILON)));
        assert!(sent.iter().any(|cmd| matches!(cmd, lumina_core::PlaybackCommand::UpdateNetworkConfig(network) if network.ytdl_quality == StreamQuality::Max720p && network.cache_max_mib == 256)));
        assert!(sent.iter().any(|cmd| matches!(
            cmd,
            lumina_core::PlaybackCommand::SetAudioNormalization(AudioNormalization::EbuR128)
        )));
        assert!(sent.iter().any(|cmd| matches!(cmd, lumina_core::PlaybackCommand::SetPreferredLanguages { audio, subtitle } if audio == "ja,en" && subtitle == "en,zh")));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_capability_gates_clamp_save_and_reset_drafts() {
        let capabilities = restricted_settings_capabilities();
        let hwdec_caps = HwDecCapabilities {
            modes: vec![HwDecMode::Off],
        };
        let base = Config {
            volume: 120.0,
            speed: 3.0,
            hold_speed: 4.0,
            window_width: Some(1440),
            appearance: lumina_core::AppearanceConfig {
                show_remaining_time: true,
                ..Default::default()
            },
            export: lumina_core::ExportConfig {
                contact_sheet_grid: lumina_core::ContactSheetGrid::FiveByFive,
                ..Default::default()
            },
            ..Config::default()
        };

        let mut draft = SettingsSaveDraft::from_config(&base, &capabilities);
        assert_eq!(draft.volume, 80.0);
        assert_eq!(draft.speed, 1.5);
        assert_eq!(draft.hold_speed, 1.5);
        draft.hwdec = HwDecMode::VaApi;
        draft.volume = 140.0;
        draft.speed = 4.0;
        draft.hold_speed = 4.0;
        draft.audio_normalization = AudioNormalization::Dynamic;
        let saved = draft
            .apply_to_config(&base, &capabilities, Locale::En)
            .unwrap();
        assert_eq!(saved.volume, 80.0);
        assert_eq!(saved.speed, 1.5);
        assert_eq!(saved.hold_speed, 1.5);
        assert_eq!(saved.audio.normalization, AudioNormalization::Dynamic);
        // Fields not owned by the Settings modal are preserved.
        assert_eq!(saved.window_width, Some(1440));
        assert!(saved.appearance.show_remaining_time);
        assert_eq!(
            saved.export.contact_sheet_grid,
            lumina_core::ContactSheetGrid::FiveByFive
        );

        // Reset restores defaults but still clamps to the backend's supported
        // volume/speed range and resolves hwdec to a supported mode.
        let reset = SettingsSaveDraft::reset_defaults(&capabilities, &hwdec_caps);
        assert_eq!(reset.hwdec, HwDecMode::Off);
        assert_eq!(reset.volume, 80.0);
        assert_eq!(reset.speed, 1.0);
        assert_eq!(reset.hold_speed, 1.5);
        assert_eq!(reset.audio_normalization, AudioNormalization::Off);
        let reset_config = reset
            .apply_to_config(&saved, &capabilities, Locale::En)
            .unwrap();
        assert_eq!(reset_config.hwdec, HwDecMode::Off);
        assert_eq!(reset_config.volume, 80.0);
        assert_eq!(reset_config.speed, 1.0);
        assert_eq!(reset_config.hold_speed, 1.5);
        assert_eq!(reset_config.audio.normalization, AudioNormalization::Off);
        assert_eq!(reset_config.default_repeat_mode, RepeatMode::Off);
        assert_eq!(reset_config.window_width, Some(1440));
        assert!(reset_config.appearance.show_remaining_time);
        assert_eq!(
            reset_config.export.contact_sheet_grid,
            lumina_core::ContactSheetGrid::FiveByFive
        );
    }

    #[test]
    fn settings_save_capability_gating_applies_through_controller_persistence() {
        let dir = settings_test_dir("capabilities");
        let config_path = dir.join("config.toml");
        let initial = Config::default();
        initial.save_to(&config_path).unwrap();
        let capabilities = restricted_settings_capabilities();
        let (mut controller, commands) =
            settings_test_controller(initial, config_path.clone(), capabilities.clone());
        assert_eq!(controller.snapshot().capabilities, capabilities);

        let mut draft = SettingsSaveDraft::from_config(controller.config(), &capabilities);
        draft.volume = 140.0;
        draft.speed = 4.0;
        draft.hold_speed = 4.0;
        draft.hwdec = HwDecMode::VaApi;
        let next = draft
            .apply_to_config(controller.config(), &capabilities, Locale::En)
            .unwrap();
        let _events = controller.update_config(next).unwrap();

        let saved = controller.config();
        assert_eq!(saved.volume, 80.0);
        assert_eq!(saved.speed, 1.5);
        assert_eq!(saved.hold_speed, 1.5);
        assert_eq!(saved.hwdec, HwDecMode::Off);
        let snapshot = controller.snapshot();
        assert_eq!(snapshot.volume, 80.0);
        assert_eq!(snapshot.speed, 1.5);
        assert_eq!(snapshot.hwdec_requested, HwDecMode::Off);
        let loaded = Config::load_from(&config_path).unwrap();
        assert_eq!(loaded.hwdec, HwDecMode::Off);
        assert_eq!(loaded.volume, 80.0);
        assert_eq!(loaded.speed, 1.5);
        assert_eq!(loaded.hold_speed, 1.5);
        // Clamped values must not emit out-of-range live commands.
        let mut sent = Vec::new();
        while let Ok(command) = commands.try_recv() {
            sent.push(command);
        }
        assert!(
            sent.iter()
                .all(|cmd| !matches!(cmd, lumina_core::PlaybackCommand::SetVolume(v) if *v > 80.0))
        );
        assert!(
            sent.iter()
                .all(|cmd| !matches!(cmd, lumina_core::PlaybackCommand::SetSpeed(v) if *v > 1.5))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_cancel_discards_draft_and_invalid_shortcuts_never_apply() {
        let dir = settings_test_dir("cancel");
        let config_path = dir.join("config.toml");
        let initial = Config {
            volume: 70.0,
            appearance: lumina_core::AppearanceConfig {
                language: Language::En,
                ..Default::default()
            },
            ..Config::default()
        };
        initial.save_to(&config_path).unwrap();
        let (controller, _commands) = settings_test_controller(
            initial.clone(),
            config_path.clone(),
            PlaybackCapabilities::default(),
        );
        let capabilities = controller.snapshot().capabilities.clone();
        let baseline = controller.config().clone();

        // Cancel: local draft edits are simply dropped; nothing reaches the
        // controller, config file, or saved locale.
        let mut cancelled = SettingsSaveDraft::from_config(controller.config(), &capabilities);
        cancelled.volume = 25.0;
        cancelled.language = Language::ZhCn;
        drop(cancelled);
        assert_eq!(controller.config(), &baseline);
        assert_eq!(Config::load_from(&config_path).unwrap().volume, 70.0);
        assert_eq!(
            Config::load_from(&config_path).unwrap().appearance.language,
            Language::En
        );

        // Invalid and duplicate shortcut drafts are rejected before any config
        // update, and route back to the Shortcuts tab.
        let mut invalid = SettingsSaveDraft::from_config(controller.config(), &capabilities);
        let play_pause = invalid
            .shortcut_entries
            .iter()
            .position(|(action, _, _)| action == "play_pause")
            .unwrap();
        invalid.shortcut_entries[play_pause].2 = "not a chord".to_string();
        let error = invalid
            .apply_to_config(controller.config(), &capabilities, Locale::En)
            .unwrap_err();
        assert!(matches!(error, ShortcutDraftError::Invalid(_)));
        assert_eq!(shortcut_error_tab(&error), SettingsTab::Shortcuts);

        let mut duplicate = SettingsSaveDraft::from_config(controller.config(), &capabilities);
        let play_pause = duplicate
            .shortcut_entries
            .iter()
            .position(|(action, _, _)| action == "play_pause")
            .unwrap();
        let mute = duplicate
            .shortcut_entries
            .iter()
            .position(|(action, _, _)| action == "mute")
            .unwrap();
        duplicate.shortcut_entries[play_pause].2 = duplicate.shortcut_entries[mute].2.clone();
        let error = duplicate
            .apply_to_config(controller.config(), &capabilities, Locale::En)
            .unwrap_err();
        assert!(matches!(error, ShortcutDraftError::Duplicate(_)));
        assert_eq!(shortcut_error_tab(&error), SettingsTab::Shortcuts);
        assert_eq!(controller.config(), &baseline);
        assert_eq!(Config::load_from(&config_path).unwrap().volume, 70.0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
