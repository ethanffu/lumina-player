use super::*;

use lumina_core::{
    CUSTOM_SMART_PLAYLIST_MAX_LIMIT, CUSTOM_SMART_PLAYLIST_MIN_LIMIT, CustomSmartPlaylist,
    CustomSmartPlaylistDraft, SmartPlaylistFolderScope, SmartPlaylistMediaKind,
    SmartPlaylistResume, SmartPlaylistSort, SmartPlaylistWatched, normalize_media_tag_list,
};

/// Format a byte count as a compact human-readable file size.
pub(crate) fn format_file_size(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    let value = bytes as f64;
    if value >= GIB {
        format!("{:.2} GiB", value / GIB)
    } else if value >= MIB {
        format!("{:.2} MiB", value / MIB)
    } else if value >= KIB {
        format!("{:.1} KiB", value / KIB)
    } else {
        format!("{bytes} B")
    }
}

fn media_info_resolution(snapshot: &lumina_core::PlayerSnapshot) -> String {
    let stats = &snapshot.stats;
    if stats.video_width > 0 && stats.video_height > 0 {
        format!("{}×{}", stats.video_width, stats.video_height)
    } else if let Some(meta) = &snapshot.metadata
        && let (Some(width), Some(height)) = (meta.width, meta.height)
    {
        format!("{width}×{height}")
    } else {
        "—".to_string()
    }
}

fn media_info_color_hdr(snapshot: &lumina_core::PlayerSnapshot) -> String {
    let stats = &snapshot.stats;
    let primaries = stats.color_primaries.trim();
    let transfer = stats.color_transfer.trim();
    let is_hdr = transfer.eq_ignore_ascii_case("pq") || transfer.eq_ignore_ascii_case("hlg");
    match (primaries.is_empty(), transfer.is_empty()) {
        (true, true) => "—".to_string(),
        (false, true) => primaries.to_string(),
        (true, false) => {
            if is_hdr {
                format!("{transfer} (HDR)")
            } else {
                transfer.to_string()
            }
        }
        (false, false) => {
            if is_hdr {
                format!("{primaries} / {transfer} (HDR)")
            } else {
                format!("{primaries} / {transfer}")
            }
        }
    }
}

fn media_info_value(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        "—".to_string()
    } else {
        trimmed.to_string()
    }
}

fn media_info_sections(
    snapshot: &lumina_core::PlayerSnapshot,
    locale: Locale,
) -> Vec<(String, Vec<(String, String)>)> {
    let t = |key: Key| i18n::translate(locale, key).to_string();
    let stats = &snapshot.stats;
    let location = snapshot
        .source
        .as_ref()
        .map(|source| match source {
            MediaSource::LocalPath(path) => path.to_string_lossy().into_owned(),
            MediaSource::Uri(uri) => uri.clone(),
            MediaSource::FileDescriptor { fd, display_name } => {
                format!("{display_name} (fd {fd})")
            }
        })
        .unwrap_or_else(|| "—".to_string());
    let file_size = stats.file_size.or_else(|| {
        snapshot
            .source
            .as_ref()
            .and_then(MediaSource::local_path)
            .and_then(|path| std::fs::metadata(path).ok())
            .map(|meta| meta.len())
    });
    let duration = if snapshot.duration > 0.0 {
        format_duration(snapshot.duration)
    } else if let Some(meta) = &snapshot.metadata
        && meta.duration_secs > 0.0
    {
        format_duration(meta.duration_secs)
    } else {
        "0:00".to_string()
    };
    let fps = if stats.fps > 0.0 {
        format!("{:.2} fps", stats.fps)
    } else if let Some(container_fps) = stats.container_fps {
        format!("{container_fps:.2} fps")
    } else {
        "—".to_string()
    };
    let video_bitrate = stats
        .video_bitrate
        .map(|rate| format!("{} kbps", rate / 1000))
        .unwrap_or_else(|| "—".to_string());
    let audio_bitrate = stats
        .audio_bitrate
        .map(|rate| format!("{} kbps", rate / 1000))
        .unwrap_or_else(|| "—".to_string());
    let hwdec = if !stats.hwdec_current.trim().is_empty() {
        stats.hwdec_current.clone()
    } else {
        snapshot.hwdec_requested.as_str().to_string()
    };
    let renderer = media_info_value(&stats.renderer);
    let shaders = if snapshot.active_shaders.is_empty() {
        t(Key::InfoNone)
    } else {
        format!(
            "{}\n{}",
            locale.fmt(
                Key::ShadersActiveCount,
                &[&snapshot.active_shaders.len().to_string()]
            ),
            snapshot.active_shaders.join("\n")
        )
    };
    let sample_rate = if stats.audio_sample_rate > 0 {
        format!("{} Hz", stats.audio_sample_rate)
    } else {
        "—".to_string()
    };
    let channels = match stats.audio_channels {
        0 => "—".to_string(),
        1 => i18n::translate(locale, Key::StatsMono).to_string(),
        2 => i18n::translate(locale, Key::StatsStereo).to_string(),
        n => locale.fmt(Key::StatsChannels, &[&n.to_string()]),
    };
    let audio_device = if !stats.audio_device.trim().is_empty() {
        stats.audio_device.clone()
    } else if !snapshot.active_audio_device.trim().is_empty() {
        snapshot.active_audio_device.clone()
    } else {
        "—".to_string()
    };
    let tags = {
        let artist = snapshot
            .metadata
            .as_ref()
            .and_then(|meta| meta.artist.clone())
            .filter(|value| !value.trim().is_empty());
        let album = snapshot
            .metadata
            .as_ref()
            .and_then(|meta| meta.album.clone())
            .filter(|value| !value.trim().is_empty());
        match (artist, album) {
            (Some(artist), Some(album)) => format!("{artist} · {album}"),
            (Some(artist), None) => artist,
            (None, Some(album)) => album,
            (None, None) => t(Key::InfoNone),
        }
    };
    let audio_tracks = if snapshot.audio_tracks.is_empty() {
        format!("0 · {}", t(Key::InfoNone))
    } else {
        format!(
            "{} · {}",
            snapshot.audio_tracks.len(),
            snapshot
                .audio_tracks
                .iter()
                .map(|track| {
                    let label = i18n::track_label(locale, track);
                    if track.selected {
                        format!("{label} {}", t(Key::MediaSelected))
                    } else {
                        label
                    }
                })
                .collect::<Vec<_>>()
                .join(" · ")
        )
    };
    let subtitle_tracks = if snapshot.subtitle_tracks.is_empty() {
        format!("0 · {}", t(Key::InfoNone))
    } else {
        format!(
            "{} · {}",
            snapshot.subtitle_tracks.len(),
            snapshot
                .subtitle_tracks
                .iter()
                .map(|track| {
                    let label = i18n::track_label(locale, track);
                    if track.selected {
                        format!("{label} {}", t(Key::MediaSelected))
                    } else {
                        label
                    }
                })
                .collect::<Vec<_>>()
                .join(" · ")
        )
    };
    let enabled = |value: bool| t(if value { Key::On } else { Key::Off });
    let supports = |feature: BackendFeature| {
        capabilities::supports_feature_with_parity(&snapshot.capabilities, None, feature)
    };
    let mut video_rows = vec![
        (t(Key::InfoVideoCodec), media_info_value(&stats.video_codec)),
        (t(Key::InfoResolution), media_info_resolution(snapshot)),
        (
            t(Key::InfoPixelFormat),
            media_info_value(&stats.pixel_format),
        ),
        (t(Key::InfoFps), fps),
        (t(Key::InfoVideoBitrate), video_bitrate),
        (t(Key::InfoColorHdr), media_info_color_hdr(snapshot)),
        (t(Key::InfoHwDec), media_info_value(&hwdec)),
        (t(Key::InfoRenderer), renderer),
    ];
    if supports(BackendFeature::Deband) {
        video_rows.push((t(Key::InfoDeband), enabled(snapshot.deband)));
    }
    if supports(BackendFeature::Interpolation) {
        video_rows.push((t(Key::InfoInterpolation), enabled(snapshot.interpolation)));
    }
    if supports(BackendFeature::GlslShaders) {
        video_rows.push((t(Key::InfoShaders), shaders));
    }

    vec![
        (
            t(Key::InfoGeneral),
            vec![
                (
                    t(Key::InfoTitle),
                    if snapshot.title.trim().is_empty() {
                        "—".to_string()
                    } else {
                        snapshot.title.clone()
                    },
                ),
                (t(Key::InfoLocation), location),
                (
                    t(Key::InfoContainerFormat),
                    media_info_value(&stats.file_format),
                ),
                (
                    t(Key::InfoFileSize),
                    file_size
                        .map(format_file_size)
                        .unwrap_or_else(|| "—".to_string()),
                ),
                (t(Key::InfoDuration), duration),
                (
                    t(Key::InfoFavorite),
                    t(if snapshot.is_favorite {
                        Key::InfoYes
                    } else {
                        Key::InfoNo
                    }),
                ),
            ],
        ),
        (t(Key::InfoVideo), video_rows),
        (
            t(Key::InfoAudio),
            vec![
                (t(Key::InfoAudioCodec), media_info_value(&stats.audio_codec)),
                (t(Key::InfoSampleRate), sample_rate),
                (t(Key::InfoChannels), channels),
                (t(Key::InfoAudioBitrate), audio_bitrate),
                (t(Key::InfoAudioDevice), audio_device),
                (
                    t(Key::InfoNormalization),
                    i18n::audio_norm_label(locale, snapshot.audio_normalization).to_string(),
                ),
                // --- Audiophile Engine ---
                (
                    t(Key::InfoReplayGain),
                    format!(
                        "{} ({:+.1} dB)",
                        i18n::replaygain_label(locale, snapshot.replaygain_mode),
                        snapshot.replaygain_preamp_db
                    ),
                ),
                (
                    t(Key::InfoGapless),
                    i18n::gapless_label(locale, snapshot.gapless_audio_mode).to_string(),
                ),
                (
                    t(Key::InfoChannelMix),
                    i18n::channel_mix_label(locale, snapshot.audio_channel_mix).to_string(),
                ),
                (
                    t(Key::InfoEqualizer),
                    if snapshot.audio_eq.enabled {
                        i18n::eq_preset_label(locale, snapshot.audio_eq.preset).to_string()
                    } else {
                        t(Key::Off)
                    },
                ),
                (
                    t(Key::InfoCrossfade),
                    if snapshot.crossfade_secs > 0.0 {
                        format!("{:.1} s", snapshot.crossfade_secs)
                    } else {
                        t(Key::Off)
                    },
                ),
                (t(Key::InfoTags), tags),
            ],
        ),
        (
            t(Key::InfoTracks),
            vec![
                (t(Key::InfoAudioTracks), audio_tracks),
                (t(Key::InfoSubtitleTracks), subtitle_tracks),
                (t(Key::InfoChapters), snapshot.chapters.len().to_string()),
                (t(Key::InfoBookmarks), snapshot.bookmarks.len().to_string()),
            ],
        ),
    ]
}

fn format_media_info_sections(sections: &[(String, Vec<(String, String)>)]) -> String {
    let mut out = String::new();
    for (index, (heading, rows)) in sections.iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        out.push_str(&format!("[{heading}]\n"));
        for (label, value) in rows {
            out.push_str(&format!("{label}: {value}\n"));
        }
    }
    out
}

/// Format the full media info inspector report as plain text (Copy Info).
#[cfg(test)]
pub(crate) fn format_media_info_plain(
    snapshot: &lumina_core::PlayerSnapshot,
    locale: Locale,
) -> String {
    let sections = media_info_sections(snapshot, locale);
    format_media_info_sections(&sections)
}

pub(crate) fn render_media_info(
    _view: &PlayerView,
    modal: &MediaInfoModal,
    locale: Locale,
    palette: UiPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let report_clone = modal.report.clone();
    let sections = modal
        .sections
        .iter()
        .map(|(heading, rows)| {
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(section_label(heading))
                .children(rows.iter().map(|(label, value)| {
                    div()
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap(px(12.))
                        .py(px(1.))
                        .child(
                            div()
                                .w(px(150.))
                                .flex_shrink_0()
                                .text_size(px(11.5))
                                .text_color(TEXT_MUTED)
                                .child(label.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .text_size(px(11.5))
                                .text_color(TEXT)
                                .child(value.clone()),
                        )
                        .into_any_element()
                }))
                .into_any_element()
        })
        .collect::<Vec<_>>();
    let body = div()
        .id("media-info-scroll")
        .flex_1()
        .min_h(px(0.))
        .overflow_y_scroll()
        .px(px(18.))
        .pb(px(12.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .children(sections)
        .into_any_element();
    let footer = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .child(
            modal_button(
                "media-info-copy",
                i18n::translate(locale, Key::MediaInfoCopy),
                false,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                cx.write_to_clipboard(ClipboardItem::new_string(report_clone.clone()));
                this.osd.show(
                    i18n::translate(this.locale, Key::MediaInfoCopied),
                    Instant::now(),
                );
                this.controls_visible = true;
                cx.notify();
            })),
        )
        .child(div().ml_auto())
        .child(
            modal_button(
                "media-info-close",
                i18n::translate(locale, Key::Close),
                true,
                palette,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.close_modal(window, cx);
            })),
        )
        .into_any_element();
    modal_shell(
        i18n::translate(locale, Key::MediaInfoTitle),
        Some(i18n::translate(locale, Key::MediaInfoSubtitle)),
        720.0,
        Some(580.0),
        body,
        footer,
        palette,
    )
}

pub(crate) fn render_save_shader_preset(
    view: &PlayerView,
    modal: &SaveShaderPresetModal,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let locale = view.locale;
    let palette = palette(cx, &view.controller.config().appearance);
    let active_count = match &modal.return_to_settings {
        Some(settings) => settings.active_shaders.len(),
        None => view.controller.snapshot().active_shaders.len(),
    };
    let body = div()
        .px(px(18.))
        .pb(px(10.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .text_size(px(11.5))
                .text_color(TEXT_MUTED)
                .child(i18n::translate(locale, Key::SaveShaderPresetNameLabel)),
        )
        .child(
            div()
                .w_full()
                .child(Input::new(&modal.input).w_full().cleanable(true)),
        )
        .child(
            div()
                .text_size(px(10.5))
                .text_color(TEXT_MUTED)
                .child(locale.fmt(Key::ShadersCountBadge, &[&active_count.to_string()])),
        )
        .into_any_element();
    let footer = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .child(div().ml_auto())
        .child(
            modal_button(
                "shader-preset-cancel",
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
                "shader-preset-save",
                i18n::translate(locale, Key::Save),
                true,
                palette,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.submit_save_shader_preset(window, cx);
            })),
        )
        .into_any_element();
    modal_shell(
        i18n::translate(locale, Key::SaveShaderPresetTitle),
        Some(i18n::translate(locale, Key::SaveShaderPresetSubtitle)),
        460.0,
        None,
        body,
        footer,
        palette,
    )
}

pub(crate) fn render_save_eq_preset(
    _view: &PlayerView,
    modal: &SaveEqPresetModal,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let locale = _view.locale;
    let palette = palette(cx, &_view.controller.config().appearance);
    let body = div()
        .px(px(18.))
        .pb(px(10.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .text_size(px(11.5))
                .text_color(TEXT_MUTED)
                .child(i18n::translate(locale, Key::SaveEqPresetNameLabel)),
        )
        .child(
            div()
                .w_full()
                .child(Input::new(&modal.input).w_full().cleanable(true)),
        )
        .into_any_element();
    let footer = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .child(div().ml_auto())
        .child(
            modal_button(
                "eq-preset-cancel",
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
                "eq-preset-save",
                i18n::translate(locale, Key::Save),
                true,
                palette,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.submit_save_eq_preset(window, cx);
            })),
        )
        .into_any_element();
    modal_shell(
        i18n::translate(locale, Key::SaveEqPresetTitle),
        Some(i18n::translate(locale, Key::SaveEqPresetSubtitle)),
        460.0,
        None,
        body,
        footer,
        palette,
    )
}

fn next_open_url_modal_token(token: &mut u64) -> u64 {
    *token = token.wrapping_add(1);
    *token
}

fn open_url_resolver_is_current(active_modal_token: Option<u64>, request_token: u64) -> bool {
    active_modal_token == Some(request_token)
}

fn open_url_resolver_generation_is_current(
    active_generation: u64,
    request_generation: u64,
) -> bool {
    active_generation == request_generation
}

fn open_url_resolver_result_is_current(
    active_modal_token: Option<u64>,
    request_token: u64,
    active_generation: u64,
    request_generation: u64,
) -> bool {
    open_url_resolver_is_current(active_modal_token, request_token)
        && open_url_resolver_generation_is_current(active_generation, request_generation)
}

fn invalidate_open_url_resolver_on_input_change(
    resolve_generation: &mut u64,
    resolving: &mut bool,
) {
    *resolve_generation = resolve_generation.wrapping_add(1);
    *resolving = false;
}

fn update_open_url_quality_draft(draft: &mut StreamQuality, selected: StreamQuality) {
    *draft = selected;
}

/// Persist the modal's selected quality through the validated network config path.
fn commit_open_url_quality(
    controller: &mut lumina_core::state::PlaybackController,
    quality: StreamQuality,
) -> Result<(), lumina_core::CoreError> {
    let mut network = controller.config().network.clone();
    if network.ytdl_quality == quality {
        return Ok(());
    }
    network.ytdl_quality = quality;
    controller.update_network_config(network).map(|_| ())
}

/// Confirm the Open URL modal: commit the quality draft, then route the
/// trimmed URL through `PlaybackController::open_url` (play now or enqueue).
pub(crate) fn submit_open_url_flow(
    controller: &mut lumina_core::state::PlaybackController,
    raw_value: &str,
    quality: StreamQuality,
    enqueue: bool,
) -> Result<Vec<lumina_core::ControllerEvent>, lumina_core::CoreError> {
    commit_open_url_quality(controller, quality)?;
    Ok(controller.open_url(raw_value.trim(), enqueue))
}

/// Whether the Resolve Playlist buttons are actionable in the Open URL modal.
fn open_url_resolve_enabled(
    external_ytdlp_available: bool,
    ytdl_binary: Option<&PathBuf>,
    resolving: bool,
    raw_input: &str,
) -> bool {
    external_ytdlp_available && ytdl_binary.is_some() && !resolving && !raw_input.trim().is_empty()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OpenUrlResolvePreflight {
    Ignore,
    ShowMessage { key: Key, show_controls: bool },
    Proceed,
}

/// Pre-flight checks before spawning the external yt-dlp playlist resolver.
pub(crate) fn open_url_resolve_preflight(
    raw_url: &str,
    already_resolving: bool,
    external_ytdlp_available: bool,
    ytdl_binary: Option<&std::path::Path>,
) -> OpenUrlResolvePreflight {
    if raw_url.trim().is_empty() || already_resolving {
        return OpenUrlResolvePreflight::Ignore;
    }
    if !external_ytdlp_available {
        return OpenUrlResolvePreflight::ShowMessage {
            key: Key::CapabilityExternalYtdlpUnavailable,
            show_controls: true,
        };
    }
    if ytdl_binary.is_none() {
        return OpenUrlResolvePreflight::ShowMessage {
            key: Key::SettingsYtdlNotFound,
            show_controls: false,
        };
    }
    OpenUrlResolvePreflight::Proceed
}

/// Apply a completed yt-dlp playlist result through the controller and report
/// the resolved item count used for the confirmation OSD.
pub(crate) fn apply_resolved_playlist_flow(
    controller: &mut lumina_core::state::PlaybackController,
    items: Vec<lumina_core::PlaylistItem>,
    enqueue: bool,
) -> (Vec<lumina_core::ControllerEvent>, usize) {
    let count = items.len();
    (controller.open_resolved_items(items, enqueue), count)
}

pub(crate) fn render_open_url(
    view: &PlayerView,
    modal: &OpenUrlModal,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let locale = view.locale;
    let palette = palette(cx, &view.controller.config().appearance);
    let external_ytdlp_available = capabilities::external_ytdlp_available();
    let detected = modal
        .ytdl_binary
        .as_ref()
        .filter(|_| external_ytdlp_available);
    let input_value = modal.input.read(cx).value();
    let can_resolve = open_url_resolve_enabled(
        external_ytdlp_available,
        modal.ytdl_binary.as_ref(),
        modal.resolving,
        input_value.as_ref(),
    );

    let quality_buttons = StreamQuality::ALL
        .into_iter()
        .enumerate()
        .map(|(index, quality)| {
            let selected = modal.quality == quality;
            choice_button(
                ("open-url-quality", index),
                quality_label(locale, quality),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if let Some(Modal::OpenUrl(modal)) = &mut this.modal {
                    update_open_url_quality_draft(&mut modal.quality, quality);
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let detected_line = if !external_ytdlp_available {
        i18n::translate(locale, Key::CapabilityExternalYtdlpUnavailable).to_string()
    } else {
        match detected {
            Some(path) => locale.fmt(Key::SettingsYtdlDetected, &[&path.display().to_string()]),
            None => i18n::translate(locale, Key::SettingsYtdlNotFound).to_string(),
        }
    };

    let resolving_label = if modal.resolving {
        i18n::translate(locale, Key::ResolvingPlaylist)
    } else {
        i18n::translate(locale, Key::ResolvePlaylistButton)
    };
    let mut resolve_button =
        modal_button("modal-open-url-resolve", resolving_label, false, palette);
    let mut resolve_enqueue_button = modal_button(
        "modal-open-url-resolve-enqueue",
        i18n::translate(locale, Key::ResolvePlaylistEnqueueButton),
        false,
        palette,
    );
    if can_resolve {
        resolve_button = resolve_button.on_click(cx.listener(|this, _, window, cx| {
            cx.stop_propagation();
            this.resolve_playlist_from_modal(false, window, cx);
        }));
        resolve_enqueue_button =
            resolve_enqueue_button.on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.resolve_playlist_from_modal(true, window, cx);
            }));
    } else {
        resolve_button = resolve_button.opacity(0.5);
        resolve_enqueue_button = resolve_enqueue_button.opacity(0.5);
    }

    let body = div()
        .px(px(18.))
        .pb(px(12.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .text_size(px(11.5))
                .text_color(TEXT_MUTED)
                .child(i18n::translate(locale, Key::OpenUrlHint)),
        )
        .child(
            div()
                .w_full()
                .child(Input::new(&modal.input).w_full().cleanable(true)),
        )
        .when(external_ytdlp_available, |el| {
            el.child(section_label(i18n::translate(
                locale,
                Key::StreamQualityLabel,
            )))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(quality_buttons),
            )
        })
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .pt(px(2.))
                .child(resolve_button)
                .child(resolve_enqueue_button)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .text_size(px(10.5))
                        .text_color(TEXT_MUTED)
                        .child(detected_line),
                ),
        )
        .into_any_element();
    let footer = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .child(
            modal_button(
                "modal-open-url-cancel",
                i18n::translate(locale, Key::Cancel),
                false,
                palette,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.close_modal(window, cx);
            })),
        )
        .child(div().ml_auto())
        .child(
            modal_button(
                "modal-open-url-enqueue",
                i18n::translate(locale, Key::Enqueue),
                false,
                palette,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.submit_open_url(true, window, cx);
            })),
        )
        .child(
            modal_button(
                "modal-open-url-play",
                i18n::translate(locale, Key::PlayNow),
                true,
                palette,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.submit_open_url(false, window, cx);
            })),
        )
        .into_any_element();
    modal_shell(
        i18n::translate(locale, Key::OpenUrlTitle),
        Some(i18n::translate(locale, Key::OpenUrlSubtitle)),
        560.0,
        None,
        body,
        footer,
        palette,
    )
}

pub(crate) fn render_playlist_name(
    modal: &PlaylistNameModal,
    locale: Locale,
    palette: UiPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let overwrite_name = modal.pending_overwrite.clone();
    let (title, hint, confirm_label) = if overwrite_name.is_some() {
        (
            i18n::translate(locale, Key::PlaylistOverwriteTitle),
            i18n::translate(locale, Key::PlaylistOverwriteHint),
            i18n::translate(locale, Key::Overwrite),
        )
    } else {
        match modal.purpose {
            PlaylistNamePurpose::SaveQueue => (
                i18n::translate(locale, Key::PlaylistSaveTitle),
                i18n::translate(locale, Key::PlaylistSaveHint),
                i18n::translate(locale, Key::Save),
            ),
            PlaylistNamePurpose::Create => (
                i18n::translate(locale, Key::PlaylistCreateTitle),
                i18n::translate(locale, Key::PlaylistCreateHint),
                i18n::translate(locale, Key::Create),
            ),
            PlaylistNamePurpose::Rename(_) => (
                i18n::translate(locale, Key::PlaylistRenameTitle),
                i18n::translate(locale, Key::PlaylistRenameHint),
                i18n::translate(locale, Key::Rename),
            ),
        }
    };
    let field: AnyElement = if let Some(name) = overwrite_name {
        div()
            .w_full()
            .px(px(10.))
            .py(px(7.))
            .rounded_md()
            .bg(hsla(0.0, 0.0, 0.0, 0.16))
            .text_size(px(12.5))
            .text_color(TEXT)
            .child(name)
            .into_any_element()
    } else {
        div()
            .w_full()
            .child(Input::new(&modal.input).w_full().cleanable(true))
            .into_any_element()
    };
    let body = div()
        .px(px(18.))
        .pb(px(12.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(field)
        .into_any_element();
    let footer = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .child(
            modal_button(
                "modal-playlist-cancel",
                i18n::translate(locale, Key::Cancel),
                false,
                palette,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.close_modal(window, cx);
            })),
        )
        .child(div().ml_auto())
        .child(
            modal_button("modal-playlist-confirm", confirm_label, true, palette).on_click(
                cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.submit_playlist_name(window, cx);
                }),
            ),
        )
        .into_any_element();
    modal_shell(title, Some(hint), 460.0, None, body, footer, palette)
}

/// User-input validation error in the custom smart playlist create/edit form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CustomSmartPlaylistFormError {
    EmptyName,
    InvalidLimit,
    InvalidMinPlayCount,
    InvalidMinDuration,
    InvalidMaxDuration,
    InvalidDurationRange,
    InvalidAddedWithin,
}

impl CustomSmartPlaylistFormError {
    pub(crate) fn message_key(self) -> Key {
        match self {
            Self::EmptyName => Key::SmartPlaylistNameEmpty,
            Self::InvalidLimit => Key::OsdSmartPlaylistInvalidLimit,
            Self::InvalidMinPlayCount => Key::SmartPlaylistInvalidMinPlayCount,
            Self::InvalidMinDuration => Key::SmartPlaylistInvalidMinDuration,
            Self::InvalidMaxDuration => Key::SmartPlaylistInvalidMaxDuration,
            Self::InvalidDurationRange => Key::SmartPlaylistInvalidDurationRange,
            Self::InvalidAddedWithin => Key::SmartPlaylistInvalidAddedWithin,
        }
    }
}

/// Raw field values captured from the custom smart playlist modal.
pub(crate) struct CustomSmartPlaylistFormValues<'a> {
    pub name: &'a str,
    pub query: &'a str,
    pub tag: &'a str,
    pub excluded_tags: &'a str,
    pub require_all_tags: bool,
    pub media_kind: SmartPlaylistMediaKind,
    pub watched: SmartPlaylistWatched,
    pub resume: SmartPlaylistResume,
    pub sort: SmartPlaylistSort,
    pub min_play_count: &'a str,
    pub min_duration_secs: &'a str,
    pub max_duration_secs: &'a str,
    pub added_within_days: &'a str,
    pub limit: &'a str,
    pub folder_ids: &'a [i64],
    pub folder_scope: SmartPlaylistFolderScope,
}

fn parse_optional_u32(
    value: &str,
    error: CustomSmartPlaylistFormError,
) -> Result<Option<u32>, CustomSmartPlaylistFormError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        Ok(None)
    } else {
        trimmed.parse::<u32>().map(Some).map_err(|_| error)
    }
}

/// Validate raw modal field values into a normalized rule draft.
pub(crate) fn build_custom_smart_playlist_draft(
    values: &CustomSmartPlaylistFormValues<'_>,
) -> Result<CustomSmartPlaylistDraft, CustomSmartPlaylistFormError> {
    let name = values.name.trim();
    if name.is_empty() {
        return Err(CustomSmartPlaylistFormError::EmptyName);
    }
    let limit = values
        .limit
        .trim()
        .parse::<u32>()
        .map_err(|_| CustomSmartPlaylistFormError::InvalidLimit)?;
    if !(CUSTOM_SMART_PLAYLIST_MIN_LIMIT..=CUSTOM_SMART_PLAYLIST_MAX_LIMIT).contains(&limit) {
        return Err(CustomSmartPlaylistFormError::InvalidLimit);
    }
    let min_play_count = parse_optional_u32(
        values.min_play_count,
        CustomSmartPlaylistFormError::InvalidMinPlayCount,
    )?;
    let min_duration_secs = parse_optional_u32(
        values.min_duration_secs,
        CustomSmartPlaylistFormError::InvalidMinDuration,
    )?;
    let max_duration_secs = parse_optional_u32(
        values.max_duration_secs,
        CustomSmartPlaylistFormError::InvalidMaxDuration,
    )?;
    if let (Some(min), Some(max)) = (min_duration_secs, max_duration_secs)
        && min > max
    {
        return Err(CustomSmartPlaylistFormError::InvalidDurationRange);
    }
    let added_within_days = parse_optional_u32(
        values.added_within_days,
        CustomSmartPlaylistFormError::InvalidAddedWithin,
    )?;
    if added_within_days == Some(0) {
        return Err(CustomSmartPlaylistFormError::InvalidAddedWithin);
    }
    let mut folder_ids = values.folder_ids.to_vec();
    folder_ids.retain(|id| *id > 0);
    folder_ids.sort_unstable();
    folder_ids.dedup();
    Ok(CustomSmartPlaylistDraft {
        name: name.to_string(),
        media_kind: values.media_kind,
        query: values.query.trim().to_string(),
        tag: normalize_media_tag_list(values.tag),
        excluded_tags: normalize_media_tag_list(values.excluded_tags),
        require_all_tags: values.require_all_tags,
        watched: values.watched,
        resume: values.resume,
        min_play_count,
        min_duration_secs,
        max_duration_secs,
        added_within_days,
        sort: values.sort,
        limit,
        folder_ids,
        folder_scope: values.folder_scope,
    })
}

/// Pick an unused name for a duplicated custom smart playlist.
pub(crate) fn duplicate_smart_playlist_name(
    locale: Locale,
    existing: &[String],
    base: &str,
) -> String {
    let base = base.trim();
    let candidate = locale.fmt(Key::SmartPlaylistCopyName, &[base]);
    if !existing.iter().any(|name| name == &candidate) {
        return candidate;
    }
    for suffix in 2..=existing.len() + 2 {
        let candidate = locale.fmt(
            Key::SmartPlaylistCopyNameNumbered,
            &[base, &suffix.to_string()],
        );
        if !existing.iter().any(|name| name == &candidate) {
            return candidate;
        }
    }
    locale.fmt(Key::SmartPlaylistCopyName, &[base])
}

fn smart_playlist_form_field(label: &str, control: AnyElement) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .text_size(px(11.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(TEXT_MUTED)
                .child(label.to_string()),
        )
        .child(control)
        .into_any_element()
}

pub(crate) fn render_custom_smart_playlist(
    modal: &CustomSmartPlaylistModal,
    locale: Locale,
    palette: UiPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let editing = modal.editing_id.is_some();
    let title = i18n::translate(
        locale,
        if editing {
            Key::SmartPlaylistEditTitle
        } else {
            Key::SmartPlaylistNew
        },
    );
    let hint = i18n::translate(
        locale,
        if editing {
            Key::SmartPlaylistEditHint
        } else {
            Key::SmartPlaylistCreateHint
        },
    );
    let confirm_label = i18n::translate(locale, if editing { Key::Save } else { Key::Create });

    let media_buttons = SmartPlaylistMediaKind::ALL
        .into_iter()
        .enumerate()
        .map(|(index, kind)| {
            let selected = modal.media_kind == kind;
            choice_button(
                ("smart-playlist-media", index),
                i18n::smart_playlist_media_label(locale, kind),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if let Some(Modal::CustomSmartPlaylist(modal)) = &mut this.modal {
                    modal.media_kind = kind;
                    modal.preview = None;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();
    let watched_buttons = SmartPlaylistWatched::ALL
        .into_iter()
        .enumerate()
        .map(|(index, watched)| {
            let selected = modal.watched == watched;
            choice_button(
                ("smart-playlist-watched", index),
                i18n::smart_playlist_watched_label(locale, watched),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if let Some(Modal::CustomSmartPlaylist(modal)) = &mut this.modal {
                    modal.watched = watched;
                    modal.preview = None;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();
    let resume_buttons = SmartPlaylistResume::ALL
        .into_iter()
        .enumerate()
        .map(|(index, resume)| {
            let selected = modal.resume == resume;
            choice_button(
                ("smart-playlist-resume", index),
                i18n::smart_playlist_resume_label(locale, resume),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if let Some(Modal::CustomSmartPlaylist(modal)) = &mut this.modal {
                    modal.resume = resume;
                    modal.preview = None;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();
    let sort_buttons = SmartPlaylistSort::ALL
        .into_iter()
        .enumerate()
        .map(|(index, sort)| {
            let selected = modal.sort == sort;
            choice_button(
                ("smart-playlist-sort", index),
                i18n::smart_playlist_sort_label(locale, sort),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if let Some(Modal::CustomSmartPlaylist(modal)) = &mut this.modal {
                    modal.sort = sort;
                    modal.preview = None;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();
    let tag_mode_buttons = [
        (true, Key::SmartPlaylistTagMatchAll),
        (false, Key::SmartPlaylistTagMatchAny),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (require_all, key))| {
        let selected = modal.require_all_tags == require_all;
        choice_button(
            ("smart-playlist-tag-mode", index),
            i18n::translate(locale, key),
            selected,
            palette,
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            if let Some(Modal::CustomSmartPlaylist(modal)) = &mut this.modal {
                modal.require_all_tags = require_all;
                modal.preview = None;
            }
            cx.notify();
        }))
    })
    .collect::<Vec<_>>();
    let folder_buttons = modal
        .folders
        .available
        .iter()
        .enumerate()
        .map(|(index, folder)| {
            let folder_id = folder.id;
            let selected = modal.folders.selected_ids.contains(&folder_id);
            let label = folder.path.clone();
            choice_button(("smart-playlist-folder", index), label, selected, palette).on_click(
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if let Some(Modal::CustomSmartPlaylist(modal)) = &mut this.modal {
                        if let Some(position) = modal
                            .folders
                            .selected_ids
                            .iter()
                            .position(|id| *id == folder_id)
                        {
                            modal.folders.selected_ids.remove(position);
                        } else {
                            modal.folders.selected_ids.push(folder_id);
                            modal.folders.selected_ids.sort_unstable();
                            modal.folders.selected_ids.dedup();
                        }
                        modal.preview = None;
                    }
                    cx.notify();
                }),
            )
        })
        .collect::<Vec<_>>();
    let folder_scope_buttons = SmartPlaylistFolderScope::ALL
        .into_iter()
        .enumerate()
        .map(|(index, scope)| {
            let selected = modal.folder_scope == scope;
            choice_button(
                ("smart-playlist-folder-scope", index),
                i18n::smart_playlist_folder_scope_label(locale, scope),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if let Some(Modal::CustomSmartPlaylist(modal)) = &mut this.modal {
                    modal.folder_scope = scope;
                    modal.preview = None;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();
    let has_selected_folders = !modal.folders.selected_ids.is_empty();
    let has_missing_folders = modal.folders.selected_ids.iter().any(|id| {
        !modal
            .folders
            .available
            .iter()
            .any(|folder| folder.id == *id)
    });
    let folders_empty = modal.folders.available.is_empty();

    let mut body = div()
        .id("custom-smart-playlist-form")
        .flex_1()
        .min_h(px(0.))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(10.))
        .px(px(18.))
        .pb(px(12.))
        .child(smart_playlist_form_field(
            i18n::translate(locale, Key::SmartPlaylistNamePlaceholder),
            Input::new(&modal.name_input)
                .w_full()
                .cleanable(true)
                .into_any_element(),
        ))
        .child(smart_playlist_form_field(
            i18n::translate(locale, Key::SmartPlaylistQueryLabel),
            Input::new(&modal.query_input)
                .w_full()
                .cleanable(true)
                .into_any_element(),
        ))
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .child(smart_playlist_form_field(
                            i18n::translate(locale, Key::SmartPlaylistTagLabel),
                            Input::new(&modal.tag_input)
                                .w_full()
                                .cleanable(true)
                                .into_any_element(),
                        )),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .child(smart_playlist_form_field(
                            i18n::translate(locale, Key::SmartPlaylistExcludedTagsLabel),
                            Input::new(&modal.excluded_tags_input)
                                .w_full()
                                .cleanable(true)
                                .into_any_element(),
                        )),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(TEXT_MUTED)
                        .child(i18n::translate(locale, Key::SmartPlaylistTagMatchLabel)),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(6.))
                        .children(tag_mode_buttons),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(TEXT_MUTED)
                        .child(i18n::translate(locale, Key::SmartPlaylistFolderScopeLabel)),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(TEXT_MUTED)
                        .child(i18n::translate(locale, Key::SmartPlaylistFolderScopeHint)),
                )
                .when(folders_empty, |el| {
                    el.child(
                        div()
                            .text_size(px(10.5))
                            .text_color(TEXT_MUTED)
                            .child(i18n::translate(locale, Key::LibraryNoFolders)),
                    )
                })
                .when(!folders_empty, |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap(px(6.))
                            .children(folder_buttons),
                    )
                })
                .when(has_missing_folders, |el| {
                    el.child(
                        div()
                            .text_size(px(10.5))
                            .text_color(TEXT_MUTED)
                            .child(i18n::translate(locale, Key::SmartPlaylistFolderMissingHint)),
                    )
                })
                .when(has_selected_folders, |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.))
                            .children(folder_scope_buttons)
                            .child(
                                choice_button(
                                    "smart-playlist-folders-clear",
                                    i18n::translate(locale, Key::SmartPlaylistFoldersClear),
                                    false,
                                    palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        cx.stop_propagation();
                                        if let Some(Modal::CustomSmartPlaylist(modal)) =
                                            &mut this.modal
                                        {
                                            modal.folders.selected_ids.clear();
                                            modal.preview = None;
                                        }
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(TEXT_MUTED)
                        .child(i18n::translate(locale, Key::SmartPlaylistMediaKindLabel)),
                )
                .child(div().flex().flex_row().gap(px(6.)).children(media_buttons)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(TEXT_MUTED)
                        .child(i18n::translate(locale, Key::SmartPlaylistWatchedLabel)),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(6.))
                        .children(watched_buttons),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(TEXT_MUTED)
                        .child(i18n::translate(locale, Key::SmartPlaylistResumeLabel)),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(6.))
                        .children(resume_buttons),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(TEXT_MUTED)
                        .child(i18n::translate(locale, Key::SmartPlaylistSortLabel)),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(6.))
                        .children(sort_buttons),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .child(smart_playlist_form_field(
                            i18n::translate(locale, Key::SmartPlaylistMinDurationLabel),
                            Input::new(&modal.min_duration_input)
                                .w_full()
                                .cleanable(true)
                                .into_any_element(),
                        )),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .child(smart_playlist_form_field(
                            i18n::translate(locale, Key::SmartPlaylistMaxDurationLabel),
                            Input::new(&modal.max_duration_input)
                                .w_full()
                                .cleanable(true)
                                .into_any_element(),
                        )),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .child(smart_playlist_form_field(
                            i18n::translate(locale, Key::SmartPlaylistAddedWithinLabel),
                            Input::new(&modal.added_within_input)
                                .w_full()
                                .cleanable(true)
                                .into_any_element(),
                        )),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .child(smart_playlist_form_field(
                            i18n::translate(locale, Key::SmartPlaylistLimitLabel),
                            Input::new(&modal.limit_input)
                                .w_full()
                                .cleanable(true)
                                .into_any_element(),
                        )),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .child(smart_playlist_form_field(
                            i18n::translate(locale, Key::SmartPlaylistMinPlayCountLabel),
                            Input::new(&modal.min_play_count_input)
                                .w_full()
                                .cleanable(true)
                                .into_any_element(),
                        )),
                ),
        );
    if let Some(preview) = &modal.preview {
        let summary = if preview.titles.is_empty() {
            i18n::translate(locale, Key::SmartPlaylistEmpty).to_string()
        } else {
            let count = preview.titles.len();
            let count_text = locale.fmt(Key::SmartPlaylistPreviewCount, &[&count.to_string()]);
            let sample = preview
                .titles
                .iter()
                .take(5)
                .cloned()
                .collect::<Vec<_>>()
                .join(" · ");
            let mut summary = locale.fmt(Key::SmartPlaylistPreviewList, &[&count_text, &sample]);
            if count > 5 {
                let more = (count - 5).to_string();
                summary.push(' ');
                summary.push_str(&locale.fmt(Key::SmartPlaylistPreviewMore, &[&more]));
            }
            summary
        };
        body = body.child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(TEXT)
                        .child(summary),
                )
                .into_any_element(),
        );
    }
    let body = body.into_any_element();
    let footer = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .child(
            modal_button(
                "modal-smart-playlist-cancel",
                i18n::translate(locale, Key::Cancel),
                false,
                palette,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.close_modal(window, cx);
            })),
        )
        .child(div().ml_auto())
        .child(
            modal_button(
                "modal-smart-playlist-preview",
                i18n::translate(locale, Key::SmartPlaylistPreview),
                false,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.preview_custom_smart_playlist(cx);
            })),
        )
        .child(
            modal_button("modal-smart-playlist-confirm", confirm_label, true, palette).on_click(
                cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.submit_custom_smart_playlist(window, cx);
                }),
            ),
        )
        .into_any_element();
    modal_shell(title, Some(hint), 560.0, None, body, footer, palette)
}

pub(crate) fn render_bookmark_label(
    modal: &BookmarkLabelModal,
    locale: Locale,
    palette: UiPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let body = div()
        .px(px(18.))
        .pb(px(12.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .text_size(px(11.5))
                .text_color(TEXT_MUTED)
                .child(i18n::translate(locale, Key::BookmarkLabelHint)),
        )
        .child(
            div()
                .w_full()
                .child(Input::new(&modal.label_input).w_full().cleanable(true)),
        )
        .child(
            div()
                .pt(px(4.))
                .text_size(px(11.5))
                .text_color(TEXT_MUTED)
                .child(i18n::translate(locale, Key::BookmarkNoteHint)),
        )
        .child(
            div()
                .w_full()
                .child(Input::new(&modal.note_input).w_full().cleanable(true)),
        )
        .into_any_element();
    let footer = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .child(
            modal_button(
                "modal-bookmark-cancel",
                i18n::translate(locale, Key::Cancel),
                false,
                palette,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.close_modal(window, cx);
            })),
        )
        .child(div().ml_auto())
        .child(
            modal_button(
                "modal-bookmark-confirm",
                i18n::translate(locale, Key::Save),
                true,
                palette,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.submit_bookmark_label(window, cx);
            })),
        )
        .into_any_element();
    modal_shell(
        i18n::translate(locale, Key::BookmarkRenameTitle),
        Some(i18n::translate(locale, Key::BookmarkRenameSubtitle)),
        460.0,
        None,
        body,
        footer,
        palette,
    )
}

impl PlayerView {
    fn try_commit_open_url_quality(
        &mut self,
        quality: StreamQuality,
        cx: &mut Context<Self>,
    ) -> bool {
        match commit_open_url_quality(&mut self.controller, quality) {
            Ok(()) => true,
            Err(err) => {
                self.osd.show(
                    self.locale
                        .fmt(Key::FailedSaveSettings, &[&err.to_string()]),
                    Instant::now(),
                );
                self.controls_visible = true;
                cx.notify();
                false
            }
        }
    }

    pub(crate) fn open_url_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_menu = None;
        self.context_menu = None;
        let locale = self.locale;
        let placeholder = i18n::translate(locale, Key::OpenUrlPlaceholder);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let subscription = cx.subscribe_in(
            &input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => {
                    this.submit_open_url(false, window, cx);
                }
                InputEvent::Change => {
                    if let Some(Modal::OpenUrl(modal)) = &mut this.modal {
                        invalidate_open_url_resolver_on_input_change(
                            &mut modal.resolve_generation,
                            &mut modal.resolving,
                        );
                    }
                    cx.notify();
                }
                _ => {}
            },
        );
        let quality = self.controller.config().network.ytdl_quality;
        let ytdl_binary = if capabilities::external_ytdlp_available() {
            detect_ytdl_binary(self.controller.config().network.ytdl_path.as_deref())
        } else {
            None
        };
        self.open_url_modal_token = next_open_url_modal_token(&mut self.open_url_modal_token);
        self.modal = Some(Modal::OpenUrl(OpenUrlModal {
            input: input.clone(),
            quality,
            resolving: false,
            token: self.open_url_modal_token,
            resolve_generation: 0,
            ytdl_binary,
            _subscription: subscription,
        }));
        input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn open_playlist_name_modal(
        &mut self,
        purpose: PlaylistNamePurpose,
        initial_name: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_menu = None;
        self.context_menu = None;
        let locale = self.locale;
        let placeholder = match purpose {
            PlaylistNamePurpose::SaveQueue => i18n::translate(locale, Key::PlaylistNamePlaceholder),
            PlaylistNamePurpose::Create => i18n::translate(locale, Key::NewPlaylistNamePlaceholder),
            PlaylistNamePurpose::Rename(_) => i18n::translate(locale, Key::PlaylistNamePlaceholder),
        };
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(placeholder);
            if let Some(name) = initial_name {
                state = state.default_value(name);
            }
            state
        });
        let subscription =
            cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.submit_playlist_name(window, cx);
                }
            });
        self.modal = Some(Modal::PlaylistName(PlaylistNameModal {
            purpose,
            input: input.clone(),
            pending_overwrite: None,
            _subscription: subscription,
        }));
        input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn open_custom_smart_playlist_modal(
        &mut self,
        editing: Option<CustomSmartPlaylist>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let editing_id = editing.as_ref().map(|rule| rule.id);
        let draft = editing
            .as_ref()
            .map(CustomSmartPlaylist::draft)
            .unwrap_or_default();
        self.open_custom_smart_playlist_modal_with_draft(editing_id, draft, window, cx);
    }

    pub(crate) fn open_duplicate_custom_smart_playlist_modal(
        &mut self,
        source: CustomSmartPlaylist,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let existing = self
            .controller
            .custom_smart_playlists()
            .into_iter()
            .map(|rule| rule.name)
            .collect::<Vec<_>>();
        let mut draft = source.draft();
        draft.name = duplicate_smart_playlist_name(self.locale, &existing, &draft.name);
        self.open_custom_smart_playlist_modal_with_draft(None, draft, window, cx);
    }

    fn open_custom_smart_playlist_modal_with_draft(
        &mut self,
        editing_id: Option<i64>,
        draft: CustomSmartPlaylistDraft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_menu = None;
        self.context_menu = None;
        let locale = self.locale;
        let default_name = draft.name;
        let default_query = draft.query;
        let default_tag = draft.tag;
        let default_excluded_tags = draft.excluded_tags;
        let default_require_all_tags = draft.require_all_tags;
        let default_folder_scope = draft.folder_scope;
        let default_folder_ids = draft.folder_ids;
        let default_limit = draft.limit.to_string();
        let default_min_play_count = draft
            .min_play_count
            .map(|count| count.to_string())
            .unwrap_or_default();
        let default_min_duration = draft
            .min_duration_secs
            .map(|secs| secs.to_string())
            .unwrap_or_default();
        let default_max_duration = draft
            .max_duration_secs
            .map(|secs| secs.to_string())
            .unwrap_or_default();
        let default_added_within = draft
            .added_within_days
            .map(|days| days.to_string())
            .unwrap_or_default();
        let media_kind = draft.media_kind;
        let watched = draft.watched;
        let resume = draft.resume;
        let sort = draft.sort;
        let available_folders = self.controller.library_folders();

        let name_placeholder = i18n::translate(locale, Key::SmartPlaylistNamePlaceholder);
        let name_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(name_placeholder);
            if !default_name.is_empty() {
                state = state.default_value(default_name);
            }
            state
        });
        let query_placeholder = i18n::translate(locale, Key::SmartPlaylistQueryPlaceholder);
        let query_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(query_placeholder);
            if !default_query.is_empty() {
                state = state.default_value(default_query);
            }
            state
        });
        let tag_placeholder = i18n::translate(locale, Key::SmartPlaylistTagPlaceholder);
        let tag_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(tag_placeholder);
            if !default_tag.is_empty() {
                state = state.default_value(default_tag);
            }
            state
        });
        let excluded_tags_placeholder =
            i18n::translate(locale, Key::SmartPlaylistExcludedTagsPlaceholder);
        let excluded_tags_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(excluded_tags_placeholder);
            if !default_excluded_tags.is_empty() {
                state = state.default_value(default_excluded_tags);
            }
            state
        });
        let duration_placeholder = i18n::translate(locale, Key::SmartPlaylistDurationPlaceholder);
        let min_duration_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(duration_placeholder);
            if !default_min_duration.is_empty() {
                state = state.default_value(default_min_duration);
            }
            state
        });
        let max_duration_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(duration_placeholder);
            if !default_max_duration.is_empty() {
                state = state.default_value(default_max_duration);
            }
            state
        });
        let added_placeholder = i18n::translate(locale, Key::SmartPlaylistAddedWithinPlaceholder);
        let added_within_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(added_placeholder);
            if !default_added_within.is_empty() {
                state = state.default_value(default_added_within);
            }
            state
        });
        let min_play_count_placeholder =
            i18n::translate(locale, Key::SmartPlaylistMinPlayCountPlaceholder);
        let min_play_count_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(min_play_count_placeholder);
            if !default_min_play_count.is_empty() {
                state = state.default_value(default_min_play_count);
            }
            state
        });
        let limit_input = cx.new(|cx| InputState::new(window, cx).default_value(default_limit));
        let inputs = [
            name_input.clone(),
            query_input.clone(),
            tag_input.clone(),
            excluded_tags_input.clone(),
            min_duration_input.clone(),
            max_duration_input.clone(),
            added_within_input.clone(),
            min_play_count_input.clone(),
            limit_input.clone(),
        ];
        let mut subscriptions = Vec::with_capacity(inputs.len());
        for input in inputs {
            subscriptions.push(cx.subscribe_in(
                &input,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => {
                        this.submit_custom_smart_playlist(window, cx);
                    }
                    InputEvent::Change => {
                        let had_preview =
                            if let Some(Modal::CustomSmartPlaylist(modal)) = &mut this.modal {
                                modal.preview.take().is_some()
                            } else {
                                false
                            };
                        if had_preview {
                            cx.notify();
                        }
                    }
                    _ => {}
                },
            ));
        }
        self.modal = Some(Modal::CustomSmartPlaylist(CustomSmartPlaylistModal {
            editing_id,
            name_input: name_input.clone(),
            query_input,
            tag_input,
            excluded_tags_input,
            min_duration_input,
            max_duration_input,
            added_within_input,
            min_play_count_input,
            limit_input,
            media_kind,
            watched,
            resume,
            sort,
            require_all_tags: default_require_all_tags,
            folder_scope: default_folder_scope,
            folders: Box::new(CustomSmartPlaylistFolders {
                available: available_folders,
                selected_ids: default_folder_ids,
            }),
            preview: None,
            _subscriptions: subscriptions,
        }));
        name_input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn preview_custom_smart_playlist(&mut self, cx: &mut Context<Self>) {
        let Some(Modal::CustomSmartPlaylist(modal)) = self.modal.as_ref() else {
            return;
        };
        let mut name = modal.name_input.read(cx).value().to_string();
        let query = modal.query_input.read(cx).value().to_string();
        let tag = modal.tag_input.read(cx).value().to_string();
        let excluded_tags = modal.excluded_tags_input.read(cx).value().to_string();
        let min_duration = modal.min_duration_input.read(cx).value().to_string();
        let max_duration = modal.max_duration_input.read(cx).value().to_string();
        let added_within = modal.added_within_input.read(cx).value().to_string();
        let min_play_count = modal.min_play_count_input.read(cx).value().to_string();
        let limit = modal.limit_input.read(cx).value().to_string();
        let media_kind = modal.media_kind;
        let watched = modal.watched;
        let resume = modal.resume;
        let sort = modal.sort;
        let require_all_tags = modal.require_all_tags;
        let folder_scope = modal.folder_scope;
        let folder_ids = modal.folders.selected_ids.clone();
        if name.trim().is_empty() {
            name = "Preview".to_string();
        }
        let values = CustomSmartPlaylistFormValues {
            name: &name,
            query: &query,
            tag: &tag,
            excluded_tags: &excluded_tags,
            require_all_tags,
            media_kind,
            watched,
            resume,
            sort,
            min_play_count: &min_play_count,
            min_duration_secs: &min_duration,
            max_duration_secs: &max_duration,
            added_within_days: &added_within,
            limit: &limit,
            folder_ids: &folder_ids,
            folder_scope,
        };
        let draft = match build_custom_smart_playlist_draft(&values) {
            Ok(draft) => draft,
            Err(err) => {
                if let Some(Modal::CustomSmartPlaylist(modal)) = &mut self.modal {
                    modal.preview = None;
                }
                self.osd.show(
                    i18n::translate(self.locale, err.message_key()),
                    Instant::now(),
                );
                cx.notify();
                return;
            }
        };
        let titles = self
            .controller
            .preview_custom_smart_playlist(&draft)
            .into_iter()
            .map(|item| {
                let title = item.title.trim();
                if title.is_empty() {
                    item.source().display_name()
                } else {
                    title.to_string()
                }
            })
            .collect::<Vec<_>>();
        if let Some(Modal::CustomSmartPlaylist(modal)) = &mut self.modal {
            modal.preview = Some(CustomSmartPlaylistPreview { titles });
        }
        cx.notify();
    }

    pub(crate) fn open_bookmark_label_modal(
        &mut self,
        bookmark_id: i64,
        initial_label: String,
        initial_note: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_menu = None;
        self.context_menu = None;
        let locale = self.locale;
        let label_placeholder = i18n::translate(locale, Key::BookmarkLabelPlaceholder);
        let note_placeholder = i18n::translate(locale, Key::BookmarkNotePlaceholder);
        let label_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(label_placeholder);
            if !initial_label.is_empty() {
                state = state.default_value(initial_label);
            }
            state
        });
        let note_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(note_placeholder);
            if !initial_note.is_empty() {
                state = state.default_value(initial_note);
            }
            state
        });
        let label_subscription = cx.subscribe_in(
            &label_input,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.submit_bookmark_label(window, cx);
                }
            },
        );
        let note_subscription = cx.subscribe_in(
            &note_input,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.submit_bookmark_label(window, cx);
                }
            },
        );
        self.modal = Some(Modal::BookmarkLabel(BookmarkLabelModal {
            bookmark_id,
            label_input: label_input.clone(),
            note_input,
            _subscriptions: vec![label_subscription, note_subscription],
        }));
        label_input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn submit_bookmark_label(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (bookmark_id, label, note) = match self.modal.as_ref() {
            Some(Modal::BookmarkLabel(modal)) => (
                modal.bookmark_id,
                modal.label_input.read(cx).value().trim().to_string(),
                modal.note_input.read(cx).value().trim().to_string(),
            ),
            _ => return,
        };
        if label.is_empty() {
            self.osd.show(
                i18n::translate(self.locale, Key::BookmarkLabelEmpty),
                Instant::now(),
            );
            cx.notify();
            return;
        }
        self.close_modal(window, cx);
        let events = self.controller.update_bookmark(bookmark_id, label, note);
        self.apply_and_show(events, cx);
    }

    pub(crate) fn submit_open_url(
        &mut self,
        enqueue: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (value, quality) = match self.modal.as_ref() {
            Some(Modal::OpenUrl(modal)) => (
                modal.input.read(cx).value().trim().to_string(),
                modal.quality,
            ),
            _ => return,
        };
        let events = match submit_open_url_flow(&mut self.controller, &value, quality, enqueue) {
            Ok(events) => events,
            Err(err) => {
                self.osd.show(
                    self.locale
                        .fmt(Key::FailedSaveSettings, &[&err.to_string()]),
                    Instant::now(),
                );
                self.controls_visible = true;
                cx.notify();
                return;
            }
        };
        self.close_modal(window, cx);
        self.apply_and_show(events, cx);
    }

    pub(crate) fn resolve_playlist_from_modal(
        &mut self,
        enqueue: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (url, quality, modal_token, resolve_generation, already_resolving, ytdl_binary) =
            match self.modal.as_ref() {
                Some(Modal::OpenUrl(modal)) => (
                    modal.input.read(cx).value().trim().to_string(),
                    modal.quality,
                    modal.token,
                    modal.resolve_generation,
                    modal.resolving,
                    modal.ytdl_binary.clone(),
                ),
                _ => return,
            };
        match open_url_resolve_preflight(
            &url,
            already_resolving,
            capabilities::external_ytdlp_available(),
            ytdl_binary.as_deref(),
        ) {
            OpenUrlResolvePreflight::Ignore => return,
            OpenUrlResolvePreflight::ShowMessage { key, show_controls } => {
                self.osd
                    .show(i18n::translate(self.locale, key), Instant::now());
                if show_controls {
                    self.controls_visible = true;
                }
                cx.notify();
                return;
            }
            OpenUrlResolvePreflight::Proceed => {}
        }
        let Some(binary) = ytdl_binary else {
            return;
        };
        if !self.try_commit_open_url_quality(quality, cx) {
            return;
        }
        let network = self.controller.config().network.clone();
        if let Some(Modal::OpenUrl(modal)) = self.modal.as_mut() {
            modal.resolving = true;
        }
        cx.notify();
        let locale = self.locale;
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { resolve_ytdl_playlist(&binary, &url, &network) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                let (active_token, active_generation) = match &this.modal {
                    Some(Modal::OpenUrl(modal)) => (Some(modal.token), modal.resolve_generation),
                    _ => (None, 0),
                };
                if !open_url_resolver_result_is_current(
                    active_token,
                    modal_token,
                    active_generation,
                    resolve_generation,
                ) {
                    tracing::debug!(
                        modal_token,
                        resolve_generation,
                        active_generation,
                        "discarding stale yt-dlp resolver result"
                    );
                    return;
                }
                if let Some(Modal::OpenUrl(modal)) = this.modal.as_mut() {
                    modal.resolving = false;
                }
                match result {
                    Ok(items) => {
                        let (events, count) =
                            apply_resolved_playlist_flow(&mut this.controller, items, enqueue);
                        this.close_modal(window, cx);
                        this.apply_and_show(events, cx);
                        let key = if enqueue {
                            Key::PlaylistResolvedEnqueued
                        } else {
                            Key::PlaylistResolved
                        };
                        this.osd
                            .show(locale.fmt(key, &[&count.to_string()]), Instant::now());
                    }
                    Err(err) => {
                        this.osd.show(
                            locale.fmt(Key::PlaylistResolveFailed, &[&err.to_string()]),
                            Instant::now(),
                        );
                    }
                }
                this.controls_visible = true;
                this.last_mouse_activity = Instant::now();
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn submit_playlist_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (value, purpose, pending_overwrite) = match self.modal.as_ref() {
            Some(Modal::PlaylistName(modal)) => (
                modal.input.read(cx).value().trim().to_string(),
                modal.purpose,
                modal.pending_overwrite.clone(),
            ),
            _ => return,
        };
        if value.is_empty() {
            self.osd.show(
                i18n::translate(self.locale, Key::PlaylistNameEmpty),
                Instant::now(),
            );
            cx.notify();
            return;
        }
        if matches!(purpose, PlaylistNamePurpose::SaveQueue) {
            let exists = self
                .controller
                .saved_playlists()
                .iter()
                .any(|playlist| playlist.name == value);
            let confirmed = pending_overwrite.as_deref() == Some(value.as_str());
            if exists && !confirmed {
                if let Some(Modal::PlaylistName(modal)) = self.modal.as_mut() {
                    modal.pending_overwrite = Some(value);
                }
                cx.notify();
                return;
            }
            self.close_modal(window, cx);
            let events = self
                .controller
                .save_queue_as_playlist_with_overwrite(&value, confirmed);
            self.apply_and_show(events, cx);
            return;
        }
        self.close_modal(window, cx);
        let events = match purpose {
            PlaylistNamePurpose::SaveQueue => self.controller.save_queue_as_playlist(&value),
            PlaylistNamePurpose::Create => self.controller.create_saved_playlist(&value),
            PlaylistNamePurpose::Rename(id) => self.controller.rename_saved_playlist(id, &value),
        };
        self.apply_and_show(events, cx);
    }
    pub(crate) fn submit_custom_smart_playlist(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Modal::CustomSmartPlaylist(modal)) = self.modal.as_ref() else {
            return;
        };
        let editing_id = modal.editing_id;
        let name = modal.name_input.read(cx).value().to_string();
        let query = modal.query_input.read(cx).value().to_string();
        let tag = modal.tag_input.read(cx).value().to_string();
        let excluded_tags = modal.excluded_tags_input.read(cx).value().to_string();
        let min_duration = modal.min_duration_input.read(cx).value().to_string();
        let max_duration = modal.max_duration_input.read(cx).value().to_string();
        let added_within = modal.added_within_input.read(cx).value().to_string();
        let min_play_count = modal.min_play_count_input.read(cx).value().to_string();
        let limit = modal.limit_input.read(cx).value().to_string();
        let media_kind = modal.media_kind;
        let watched = modal.watched;
        let resume = modal.resume;
        let sort = modal.sort;
        let require_all_tags = modal.require_all_tags;
        let folder_scope = modal.folder_scope;
        let folder_ids = modal.folders.selected_ids.clone();
        let values = CustomSmartPlaylistFormValues {
            name: &name,
            query: &query,
            tag: &tag,
            excluded_tags: &excluded_tags,
            require_all_tags,
            media_kind,
            watched,
            resume,
            sort,
            min_play_count: &min_play_count,
            min_duration_secs: &min_duration,
            max_duration_secs: &max_duration,
            added_within_days: &added_within,
            limit: &limit,
            folder_ids: &folder_ids,
            folder_scope,
        };
        let draft = match build_custom_smart_playlist_draft(&values) {
            Ok(draft) => draft,
            Err(err) => {
                self.osd.show(
                    i18n::translate(self.locale, err.message_key()),
                    Instant::now(),
                );
                cx.notify();
                return;
            }
        };
        self.close_modal(window, cx);
        let events = match editing_id {
            Some(id) => self.controller.update_custom_smart_playlist(id, &draft),
            None => self.controller.create_custom_smart_playlist(&draft),
        };
        self.apply_and_show(events, cx);
    }

    pub(crate) fn open_media_info_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_menu = None;
        self.context_menu = None;
        let snapshot = self.controller.snapshot().clone();
        let sections = media_info_sections(&snapshot, self.locale);
        let report = format_media_info_sections(&sections);
        self.modal = Some(Modal::MediaInfo(MediaInfoModal { report, sections }));
        window.focus(&self.modal_focus_handle, cx);
        cx.notify();
    }

    pub(crate) fn open_save_shader_preset_modal(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_menu = None;
        self.context_menu = None;
        let return_to_settings = match self.modal.take() {
            Some(Modal::Settings(settings)) => Some(settings),
            other => {
                self.modal = other;
                None
            }
        };
        let locale = self.locale;
        let placeholder = i18n::translate(locale, Key::SaveShaderPresetPlaceholder);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let subscription = cx.subscribe_in(
            &input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => {
                    this.submit_save_shader_preset(window, cx);
                }
                InputEvent::Change => cx.notify(),
                _ => {}
            },
        );
        self.modal = Some(Modal::SaveShaderPreset(SaveShaderPresetModal {
            input: input.clone(),
            return_to_settings,
            _subscription: subscription,
        }));
        input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn open_save_eq_preset_modal(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_menu = None;
        self.context_menu = None;
        let return_to_settings = match self.modal.take() {
            Some(Modal::Settings(settings)) => Some(settings),
            other => {
                self.modal = other;
                None
            }
        };
        let locale = self.locale;
        let placeholder = i18n::translate(locale, Key::SaveEqPresetPlaceholder);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let subscription = cx.subscribe_in(
            &input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => {
                    this.submit_save_eq_preset(window, cx);
                }
                InputEvent::Change => cx.notify(),
                _ => {}
            },
        );
        let bands = self.controller.snapshot().audio_eq.bands;
        self.modal = Some(Modal::SaveEqPreset(SaveEqPresetModal {
            input: input.clone(),
            bands,
            return_to_settings,
            _subscription: subscription,
        }));
        input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn submit_save_eq_preset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (name, bands, return_to_settings) = match self.modal.as_mut() {
            Some(Modal::SaveEqPreset(modal)) => (
                modal.input.read(cx).value().trim().to_string(),
                modal.bands,
                modal.return_to_settings.take(),
            ),
            _ => return,
        };
        if name.is_empty() {
            if let Some(Modal::SaveEqPreset(modal)) = &mut self.modal
                && return_to_settings.is_some()
            {
                modal.return_to_settings = return_to_settings;
            }
            self.osd.show(
                i18n::translate(self.locale, Key::SaveEqPresetNameEmpty),
                Instant::now(),
            );
            self.controls_visible = true;
            cx.notify();
            return;
        }
        if let Some(mut settings) = return_to_settings {
            upsert_custom_eq_preset(&mut settings.eq_presets, &name, bands);
            self.modal = Some(Modal::Settings(settings));
            window.focus(&self.modal_focus_handle, cx);
            cx.notify();
            return;
        }
        self.close_modal(window, cx);
        let events = self.controller.save_custom_eq_preset(&name);
        self.apply_and_show(events, cx);
    }

    pub(crate) fn submit_save_shader_preset(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = match self.modal.as_ref() {
            Some(Modal::SaveShaderPreset(modal)) => modal.input.read(cx).value().trim().to_string(),
            _ => return,
        };
        if name.is_empty() {
            self.osd.show(
                i18n::translate(self.locale, Key::SaveShaderPresetNameEmpty),
                Instant::now(),
            );
            cx.notify();
            return;
        }
        let return_to_settings = match self.modal.as_mut() {
            Some(Modal::SaveShaderPreset(modal)) => modal.return_to_settings.take(),
            _ => None,
        };
        if let Some(mut settings) = return_to_settings {
            if settings.active_shaders.is_empty() {
                self.osd.show(
                    i18n::translate(self.locale, Key::ShadersActiveEmpty),
                    Instant::now(),
                );
                if let Some(Modal::SaveShaderPreset(modal)) = &mut self.modal {
                    modal.return_to_settings = Some(settings);
                }
                self.controls_visible = true;
                cx.notify();
                return;
            }
            upsert_shader_preset(
                &mut settings.shader_presets,
                &name,
                settings.active_shaders.clone(),
            );
            self.modal = Some(Modal::Settings(settings));
            window.focus(&self.modal_focus_handle, cx);
            cx.notify();
            return;
        }
        self.close_modal(window, cx);
        let events = self.controller.save_shader_preset(name);
        self.apply_and_show(events, cx);
    }
}

pub(crate) fn upsert_custom_eq_preset(
    presets: &mut Vec<CustomEqPreset>,
    name: &str,
    bands: [f32; 10],
) {
    let preset = CustomEqPreset {
        name: name.trim().to_string(),
        bands,
    }
    .clamped();
    if let Some(existing) = presets
        .iter_mut()
        .find(|candidate| candidate.name.eq_ignore_ascii_case(&preset.name))
    {
        *existing = preset;
    } else {
        presets.push(preset);
    }
}

pub(crate) fn upsert_shader_preset(
    presets: &mut Vec<ShaderPreset>,
    name: &str,
    shaders: Vec<String>,
) {
    if let Some(existing) = presets
        .iter_mut()
        .find(|preset| preset.name.eq_ignore_ascii_case(name))
    {
        existing.name = name.to_string();
        existing.shaders = shaders;
    } else {
        presets.push(ShaderPreset {
            name: name.to_string(),
            shaders,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumina_core::{
        AudioNormalization, ChapterInfo, DeinterlaceMode, MediaStats, PlayerSnapshot,
        ToneMappingMode, TrackInfo, TrackType,
    };

    #[test]
    fn stale_open_url_resolver_is_rejected_after_close_or_new_modal() {
        assert!(open_url_resolver_is_current(Some(7), 7));
        assert!(!open_url_resolver_is_current(None, 7));
        assert!(!open_url_resolver_is_current(Some(8), 7));
    }

    #[test]
    fn stale_open_url_resolver_is_rejected_after_url_edit() {
        let mut resolve_generation = 4u64;
        let mut resolving = true;
        let request_generation = resolve_generation;
        assert!(open_url_resolver_is_current(Some(7), 7));
        assert!(open_url_resolver_generation_is_current(
            resolve_generation,
            request_generation
        ));

        invalidate_open_url_resolver_on_input_change(&mut resolve_generation, &mut resolving);
        assert!(!resolving, "editing the URL must re-enable the UI");
        assert!(
            !open_url_resolver_generation_is_current(resolve_generation, request_generation),
            "late resolver result for the previous URL must be discarded"
        );

        let request_generation = resolve_generation;
        assert!(open_url_resolver_generation_is_current(
            resolve_generation,
            request_generation
        ));
    }

    struct OpenUrlTestBackend {
        commands: crossbeam_channel::Sender<lumina_core::PlaybackCommand>,
        events: crossbeam_channel::Receiver<lumina_core::PlaybackEvent>,
    }

    impl lumina_core::PlaybackBackend for OpenUrlTestBackend {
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
    }

    fn open_url_test_controller(
        config: Config,
        config_path: std::path::PathBuf,
    ) -> (
        lumina_core::PlaybackController,
        crossbeam_channel::Receiver<lumina_core::PlaybackCommand>,
    ) {
        let db = lumina_core::LibraryDb::open_in_memory().unwrap();
        let (command_tx, commands) = crossbeam_channel::unbounded();
        let (_event_tx, events) = crossbeam_channel::unbounded();
        let backend = std::sync::Arc::new(OpenUrlTestBackend {
            commands: command_tx,
            events,
        });
        let controller =
            lumina_core::PlaybackController::new(backend, db, config).with_config_path(config_path);
        (controller, commands)
    }

    fn open_url_test_dir(label: &str) -> std::path::PathBuf {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "lumina-open-url-{label}-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn open_url_quality_draft_waits_for_confirm_before_persisting() {
        let dir = open_url_test_dir("quality");
        let config_path = dir.join("config.toml");
        let initial = Config::default();
        let initial_quality = initial.network.ytdl_quality;
        let selected = StreamQuality::ALL
            .into_iter()
            .find(|quality| *quality != initial_quality)
            .expect("expected another stream quality");
        initial.save_to(&config_path).unwrap();
        let (mut controller, commands) = open_url_test_controller(initial, config_path.clone());

        // Opening the modal seeds a draft; clicking a quality chip only updates
        // the draft, so cancel/close leaves config and playback untouched.
        let mut draft = controller.config().network.ytdl_quality;
        update_open_url_quality_draft(&mut draft, selected);
        assert_eq!(draft, selected);
        assert_eq!(controller.config().network.ytdl_quality, initial_quality);
        assert!(commands.try_recv().is_err());
        assert_eq!(
            Config::load_from(&config_path)
                .unwrap()
                .network
                .ytdl_quality,
            initial_quality
        );

        // Confirming persists the draft through the validated config path and
        // updates the backend.
        commit_open_url_quality(&mut controller, draft).unwrap();
        assert_eq!(controller.config().network.ytdl_quality, selected);
        assert_eq!(
            Config::load_from(&config_path)
                .unwrap()
                .network
                .ytdl_quality,
            selected
        );
        assert!(matches!(
            commands.try_recv(),
            Ok(lumina_core::PlaybackCommand::UpdateNetworkConfig(network))
                if network.ytdl_quality == selected
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_url_quality_commit_surfaces_config_save_errors() {
        let dir = open_url_test_dir("quality-error");
        let initial = Config::default();
        let initial_quality = initial.network.ytdl_quality;
        let selected = StreamQuality::ALL
            .into_iter()
            .find(|quality| *quality != initial_quality)
            .expect("expected another stream quality");
        // Pointing at an existing directory forces the atomic save to fail.
        let (mut controller, commands) = open_url_test_controller(initial, dir.clone());

        let err = commit_open_url_quality(&mut controller, selected).unwrap_err();
        assert!(!err.to_string().trim().is_empty());
        assert_eq!(controller.config().network.ytdl_quality, initial_quality);
        assert!(commands.try_recv().is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn media_info_plain_text_formatter_includes_all_sections() {
        let snapshot = PlayerSnapshot {
            title: "Example Movie".into(),
            source: Some(MediaSource::Uri("https://example.com/movie.mkv".into())),
            duration: 3723.0,
            is_favorite: true,
            deband: true,
            interpolation: false,
            active_shaders: vec!["/tmp/shaders/a.glsl".into()],
            audio_normalization: AudioNormalization::EbuR128,
            // --- Audiophile Engine ---
            replaygain_mode: lumina_core::ReplayGainMode::Track,
            replaygain_preamp_db: 3.5,
            gapless_audio_mode: lumina_core::GaplessAudioMode::Weak,
            audio_channel_mix: lumina_core::AudioChannelMix::Auto,
            audio_tracks: vec![TrackInfo {
                id: 1,
                track_type: TrackType::Audio,
                title: Some("Japanese".into()),
                lang: Some("jpn".into()),
                codec: Some("aac".into()),
                selected: true,
                external: false,
                external_filename: None,
                default: true,
            }],
            subtitle_tracks: vec![TrackInfo {
                id: 2,
                track_type: TrackType::Subtitle,
                title: Some("English".into()),
                lang: Some("eng".into()),
                codec: Some("subrip".into()),
                selected: false,
                external: true,
                external_filename: None,
                default: false,
            }],
            chapters: vec![ChapterInfo {
                index: 0,
                title: "Intro".into(),
                start_secs: 0.0,
            }],
            stats: MediaStats {
                video_codec: "h264".into(),
                video_width: 1920,
                video_height: 1080,
                pixel_format: "yuv420p".into(),
                hwdec_current: "vaapi".into(),
                fps: 23.976,
                file_format: "matroska,webm".into(),
                file_size: Some(1_572_864),
                audio_codec: "aac".into(),
                audio_sample_rate: 48_000,
                audio_channels: 2,
                audio_bitrate: Some(192_000),
                video_bitrate: Some(5_000_000),
                renderer: "EGL/OpenGL".into(),
                audio_device: "pipewire".into(),
                ..MediaStats::default()
            },
            deinterlace: DeinterlaceMode::Auto,
            tone_mapping: ToneMappingMode::Bt2390,
            ..PlayerSnapshot::default()
        };
        let report = format_media_info_plain(&snapshot, Locale::En);
        for needle in [
            "[General]",
            "Example Movie",
            "https://example.com/movie.mkv",
            "matroska,webm",
            "1.50 MiB",
            "1:02:03",
            "[Video]",
            "1920×1080",
            "yuv420p",
            "23.98 fps",
            "Debanding: On",
            "Motion interpolation: Off",
            "GLSL shaders:",
            "/tmp/shaders/a.glsl",
            "[Audio]",
            "48000 Hz",
            "stereo",
            "EBU R128",
            "ReplayGain: Track (+3.5 dB)",
            "Gapless audio: Weak",
            "Channel mix: Auto",
            "[Tracks & Structure]",
            "Japanese",
            "English",
            "Chapters: 1",
            "Bookmarks: 0",
        ] {
            assert!(report.contains(needle), "missing {needle:?} in:\n{report}");
        }
        let zh = format_media_info_plain(&snapshot, Locale::ZhCn);
        assert!(zh.contains("[常规]"));
        assert!(zh.contains("[音频]"));
        assert!(zh.contains("1920×1080"));
    }

    #[test]
    fn media_info_omits_unsupported_processing_rows() {
        let mut snapshot = PlayerSnapshot {
            title: "Example".into(),
            deband: true,
            interpolation: true,
            active_shaders: vec!["/tmp/a.glsl".into()],
            ..PlayerSnapshot::default()
        };
        snapshot.capabilities.features.retain(|feature| {
            !matches!(
                feature,
                BackendFeature::Deband
                    | BackendFeature::Interpolation
                    | BackendFeature::GlslShaders
            )
        });
        let report = format_media_info_plain(&snapshot, Locale::En);
        assert!(report.contains("Example"), "report:\n{report}");
        for hidden in [
            "Debanding:",
            "Motion interpolation:",
            "GLSL shaders:",
            "/tmp/a.glsl",
        ] {
            assert!(
                !report.contains(hidden),
                "unexpected {hidden:?} in:\n{report}"
            );
        }
    }

    #[test]
    fn media_info_uses_local_metadata_file_size_fallback() {
        let path = std::env::temp_dir().join(format!(
            "lumina-media-info-{}-{}.mp4",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&path, vec![0u8; 2048]).unwrap();
        let snapshot = PlayerSnapshot {
            title: "Local".into(),
            source: Some(MediaSource::LocalPath(path.clone())),
            stats: MediaStats::default(),
            ..PlayerSnapshot::default()
        };
        let report = format_media_info_plain(&snapshot, Locale::En);
        assert!(report.contains("2.0 KiB"), "report:\n{report}");
        let _ = std::fs::remove_file(path);
        assert_eq!(format_file_size(512), "512 B");
        assert_eq!(format_file_size(1536), "1.5 KiB");
        assert_eq!(format_file_size(2 * 1024 * 1024), "2.00 MiB");
    }

    #[test]
    fn shader_preset_upsert_uses_draft_shaders_and_replaces_case_insensitively() {
        let mut presets = vec![ShaderPreset {
            name: "Anime".into(),
            shaders: vec!["/tmp/old.glsl".into()],
        }];
        upsert_shader_preset(
            &mut presets,
            "anime",
            vec!["/tmp/draft-a.glsl".into(), "/tmp/draft-b.glsl".into()],
        );
        assert_eq!(presets.len(), 1);
        assert_eq!(presets[0].name, "anime");
        assert_eq!(
            presets[0].shaders,
            vec![
                "/tmp/draft-a.glsl".to_string(),
                "/tmp/draft-b.glsl".to_string()
            ]
        );
        upsert_shader_preset(&mut presets, "Cinema", vec!["/tmp/draft-c.glsl".into()]);
        assert_eq!(presets.len(), 2);
        assert_eq!(presets[1].name, "Cinema");
    }

    #[test]
    fn eq_preset_upsert_preserves_draft_and_replaces_case_insensitively() {
        let mut presets = vec![CustomEqPreset {
            name: "Warm".into(),
            bands: [1.0; 10],
        }];
        let mut replacement = [0.0; 10];
        replacement[0] = -30.0;
        replacement[9] = 30.0;
        upsert_custom_eq_preset(&mut presets, "warm", replacement);
        assert_eq!(presets.len(), 1);
        assert_eq!(presets[0].name, "warm");
        assert_eq!(presets[0].bands[0], -12.0);
        assert_eq!(presets[0].bands[9], 12.0);
        upsert_custom_eq_preset(&mut presets, "  Bright  ", [2.5; 10]);
        assert_eq!(presets.len(), 2);
        assert_eq!(presets[1].name, "Bright");
        assert_eq!(presets[1].bands, [2.5; 10]);
    }

    #[allow(clippy::too_many_arguments)]
    fn form_values<'a>(
        name: &'a str,
        query: &'a str,
        tag: &'a str,
        media_kind: SmartPlaylistMediaKind,
        watched: SmartPlaylistWatched,
        resume: SmartPlaylistResume,
        sort: SmartPlaylistSort,
        min_play_count: &'a str,
        min_duration_secs: &'a str,
        max_duration_secs: &'a str,
        added_within_days: &'a str,
        limit: &'a str,
    ) -> CustomSmartPlaylistFormValues<'a> {
        CustomSmartPlaylistFormValues {
            name,
            query,
            tag,
            excluded_tags: "",
            require_all_tags: true,
            media_kind,
            watched,
            resume,
            sort,
            min_play_count,
            min_duration_secs,
            max_duration_secs,
            added_within_days,
            limit,
            folder_ids: &[],
            folder_scope: SmartPlaylistFolderScope::Any,
        }
    }

    #[test]
    fn custom_smart_playlist_form_validates_and_builds_draft() {
        let draft = build_custom_smart_playlist_draft(&form_values(
            "  Road Trip  ",
            "  synth  ",
            " #Road ",
            SmartPlaylistMediaKind::Audio,
            SmartPlaylistWatched::Unwatched,
            SmartPlaylistResume::InProgress,
            SmartPlaylistSort::MostPlayed,
            "",
            " 60 ",
            " 3600 ",
            " 30 ",
            " 50 ",
        ))
        .unwrap();
        assert_eq!(draft.name, "Road Trip");
        assert_eq!(draft.query, "synth");
        assert_eq!(draft.tag, "Road");
        assert_eq!(draft.media_kind, SmartPlaylistMediaKind::Audio);
        assert_eq!(draft.watched, SmartPlaylistWatched::Unwatched);
        assert_eq!(draft.resume, SmartPlaylistResume::InProgress);
        assert_eq!(draft.sort, SmartPlaylistSort::MostPlayed);
        assert_eq!(draft.min_play_count, None);
        assert_eq!(draft.min_duration_secs, Some(60));
        assert_eq!(draft.max_duration_secs, Some(3600));
        assert_eq!(draft.added_within_days, Some(30));
        assert_eq!(draft.limit, 50);
        assert_eq!(draft.tag, "Road");
        assert_eq!(draft.excluded_tags, "");
        assert!(draft.require_all_tags);
        assert!(draft.folder_ids.is_empty());
        assert_eq!(draft.folder_scope, SmartPlaylistFolderScope::Any);

        let with_min = build_custom_smart_playlist_draft(&form_values(
            "Played",
            "",
            "",
            SmartPlaylistMediaKind::Video,
            SmartPlaylistWatched::Watched,
            SmartPlaylistResume::NotInProgress,
            SmartPlaylistSort::Duration,
            " 3 ",
            "",
            "",
            "",
            "77",
        ))
        .unwrap();
        assert_eq!(with_min.min_play_count, Some(3));
        assert_eq!(with_min.limit, 77);
        assert_eq!(with_min.query, "");
        assert_eq!(with_min.name, "Played");
        assert_eq!(with_min.resume, SmartPlaylistResume::NotInProgress);
        assert_eq!(with_min.min_duration_secs, None);
        assert_eq!(with_min.max_duration_secs, None);
        assert_eq!(with_min.added_within_days, None);

        for blank in ["", "   ", "\t"] {
            assert_eq!(
                build_custom_smart_playlist_draft(&form_values(
                    blank,
                    "q",
                    "",
                    SmartPlaylistMediaKind::Any,
                    SmartPlaylistWatched::Any,
                    SmartPlaylistResume::Any,
                    SmartPlaylistSort::RecentlyAdded,
                    "",
                    "",
                    "",
                    "",
                    "50",
                )),
                Err(CustomSmartPlaylistFormError::EmptyName)
            );
        }
        for bad_limit in ["0", "1", "abc", "-1", "4294967296", ""] {
            let expected = if bad_limit == "1" {
                None
            } else {
                Some(CustomSmartPlaylistFormError::InvalidLimit)
            };
            let result = build_custom_smart_playlist_draft(&form_values(
                "Name",
                "q",
                "",
                SmartPlaylistMediaKind::Any,
                SmartPlaylistWatched::Any,
                SmartPlaylistResume::Any,
                SmartPlaylistSort::RecentlyAdded,
                "",
                "",
                "",
                "",
                bad_limit,
            ));
            match expected {
                Some(err) => assert_eq!(result, Err(err), "limit {bad_limit:?}"),
                None => assert_eq!(result.unwrap().limit, 1),
            }
        }
        for bad_limit in ["501", "999", "5000"] {
            assert_eq!(
                build_custom_smart_playlist_draft(&form_values(
                    "Name",
                    "q",
                    "",
                    SmartPlaylistMediaKind::Any,
                    SmartPlaylistWatched::Any,
                    SmartPlaylistResume::Any,
                    SmartPlaylistSort::RecentlyAdded,
                    "",
                    "",
                    "",
                    "",
                    bad_limit,
                )),
                Err(CustomSmartPlaylistFormError::InvalidLimit)
            );
        }
        for bad_min in ["-1", "abc", "1.5", "4294967296"] {
            assert_eq!(
                build_custom_smart_playlist_draft(&form_values(
                    "Name",
                    "q",
                    "",
                    SmartPlaylistMediaKind::Any,
                    SmartPlaylistWatched::Any,
                    SmartPlaylistResume::Any,
                    SmartPlaylistSort::RecentlyAdded,
                    bad_min,
                    "",
                    "",
                    "",
                    "50",
                )),
                Err(CustomSmartPlaylistFormError::InvalidMinPlayCount)
            );
        }
        for bad_duration in ["-1", "abc", "1.5", "4294967296"] {
            assert_eq!(
                build_custom_smart_playlist_draft(&form_values(
                    "Name",
                    "q",
                    "",
                    SmartPlaylistMediaKind::Any,
                    SmartPlaylistWatched::Any,
                    SmartPlaylistResume::Any,
                    SmartPlaylistSort::RecentlyAdded,
                    "",
                    bad_duration,
                    "",
                    "",
                    "50",
                )),
                Err(CustomSmartPlaylistFormError::InvalidMinDuration)
            );
            assert_eq!(
                build_custom_smart_playlist_draft(&form_values(
                    "Name",
                    "q",
                    "",
                    SmartPlaylistMediaKind::Any,
                    SmartPlaylistWatched::Any,
                    SmartPlaylistResume::Any,
                    SmartPlaylistSort::RecentlyAdded,
                    "",
                    "",
                    bad_duration,
                    "",
                    "50",
                )),
                Err(CustomSmartPlaylistFormError::InvalidMaxDuration)
            );
        }
        assert_eq!(
            build_custom_smart_playlist_draft(&form_values(
                "Name",
                "q",
                "",
                SmartPlaylistMediaKind::Any,
                SmartPlaylistWatched::Any,
                SmartPlaylistResume::Any,
                SmartPlaylistSort::RecentlyAdded,
                "",
                "120",
                "60",
                "",
                "50",
            )),
            Err(CustomSmartPlaylistFormError::InvalidDurationRange)
        );
        for bad_days in ["0", "-1", "abc", "1.5", "4294967296"] {
            assert_eq!(
                build_custom_smart_playlist_draft(&form_values(
                    "Name",
                    "q",
                    "",
                    SmartPlaylistMediaKind::Any,
                    SmartPlaylistWatched::Any,
                    SmartPlaylistResume::Any,
                    SmartPlaylistSort::RecentlyAdded,
                    "",
                    "",
                    "",
                    bad_days,
                    "50",
                )),
                Err(CustomSmartPlaylistFormError::InvalidAddedWithin)
            );
        }
        for (err, zh_fragment) in [
            (CustomSmartPlaylistFormError::EmptyName, "名称"),
            (CustomSmartPlaylistFormError::InvalidLimit, "1 到 500"),
            (CustomSmartPlaylistFormError::InvalidMinPlayCount, "整数"),
            (CustomSmartPlaylistFormError::InvalidMinDuration, "整数秒"),
            (CustomSmartPlaylistFormError::InvalidMaxDuration, "整数秒"),
            (
                CustomSmartPlaylistFormError::InvalidDurationRange,
                "最短时长",
            ),
            (CustomSmartPlaylistFormError::InvalidAddedWithin, "正整数"),
        ] {
            let en = i18n::translate(Locale::En, err.message_key());
            let zh = i18n::translate(Locale::ZhCn, err.message_key());
            assert!(!en.trim().is_empty());
            assert!(zh.contains(zh_fragment), "{zh}");
            assert_ne!(en, zh);
        }
    }

    #[test]
    fn custom_smart_playlist_form_round_trips_all_rule_fields() {
        let stored = CustomSmartPlaylistDraft {
            name: "Deep Focus".into(),
            media_kind: SmartPlaylistMediaKind::Audio,
            query: "night".into(),
            tag: "ambient, focus".into(),
            excluded_tags: "sleep, intro".into(),
            require_all_tags: false,
            watched: SmartPlaylistWatched::Unwatched,
            resume: SmartPlaylistResume::InProgress,
            min_play_count: Some(2),
            min_duration_secs: Some(120),
            max_duration_secs: Some(600),
            added_within_days: Some(14),
            sort: SmartPlaylistSort::Duration,
            limit: 25,
            folder_ids: vec![2, 5],
            folder_scope: SmartPlaylistFolderScope::All,
        };
        let min_play_count = stored.min_play_count.unwrap().to_string();
        let min_duration = stored.min_duration_secs.unwrap().to_string();
        let max_duration = stored.max_duration_secs.unwrap().to_string();
        let added_within = stored.added_within_days.unwrap().to_string();
        let limit = stored.limit.to_string();
        let rebuilt = build_custom_smart_playlist_draft(&CustomSmartPlaylistFormValues {
            name: &stored.name,
            query: &stored.query,
            tag: "#ambient, focus",
            excluded_tags: "sleep, #intro",
            require_all_tags: stored.require_all_tags,
            media_kind: stored.media_kind,
            watched: stored.watched,
            resume: stored.resume,
            sort: stored.sort,
            min_play_count: &min_play_count,
            min_duration_secs: &min_duration,
            max_duration_secs: &max_duration,
            added_within_days: &added_within,
            limit: &limit,
            folder_ids: &[5, 2, 5, 0, -3],
            folder_scope: stored.folder_scope,
        })
        .unwrap();
        assert_eq!(rebuilt, stored);
    }

    #[test]
    fn custom_smart_playlist_form_normalizes_tags_and_folders() {
        let draft = build_custom_smart_playlist_draft(&CustomSmartPlaylistFormValues {
            name: "Scoped",
            query: "",
            tag: " #Road , chill, ROAD ",
            excluded_tags: "#Skip, road, SKIP",
            require_all_tags: false,
            media_kind: SmartPlaylistMediaKind::Any,
            watched: SmartPlaylistWatched::Any,
            resume: SmartPlaylistResume::Any,
            sort: SmartPlaylistSort::RecentlyAdded,
            min_play_count: "",
            min_duration_secs: "",
            max_duration_secs: "",
            added_within_days: "",
            limit: "50",
            folder_ids: &[4, 2, 4, 0, -7],
            folder_scope: SmartPlaylistFolderScope::All,
        })
        .unwrap();
        assert_eq!(draft.tag, "Road, chill");
        assert_eq!(draft.excluded_tags, "Skip, road");
        assert!(!draft.require_all_tags);
        assert_eq!(draft.folder_ids, vec![2, 4]);
        assert_eq!(draft.folder_scope, SmartPlaylistFolderScope::All);
    }

    #[test]
    fn duplicate_smart_playlist_names_are_unique_and_localized() {
        let existing = ["Road", "Road (copy)"].map(String::from);
        assert_eq!(
            duplicate_smart_playlist_name(Locale::En, &["Road".to_string()], "Road"),
            "Road (copy)"
        );
        assert_eq!(
            duplicate_smart_playlist_name(Locale::En, &existing, "Road"),
            "Road (copy 2)"
        );
        assert_eq!(
            duplicate_smart_playlist_name(Locale::ZhCn, &["公路".to_string()], "公路"),
            "公路（副本）"
        );
        assert_eq!(
            duplicate_smart_playlist_name(
                Locale::ZhCn,
                &["公路".to_string(), "公路（副本）".to_string()],
                "公路"
            ),
            "公路（副本 2）"
        );
    }
    #[test]
    fn open_url_modal_token_guard_rejects_stale_resolver_results() {
        let mut token = u64::MAX;
        assert_eq!(next_open_url_modal_token(&mut token), 0);
        assert_eq!(next_open_url_modal_token(&mut token), 1);
        let old_token = 0;
        let new_token = token;
        assert!(open_url_resolver_result_is_current(
            Some(new_token),
            new_token,
            2,
            2
        ));
        assert!(
            !open_url_resolver_result_is_current(Some(new_token), old_token, 2, 2),
            "closing/reopening the modal must discard the previous resolver"
        );
        assert!(
            !open_url_resolver_result_is_current(Some(new_token), new_token, 3, 2),
            "editing the URL must discard the previous resolver generation"
        );
        assert!(!open_url_resolver_result_is_current(None, new_token, 2, 2));
    }

    #[test]
    fn open_url_submit_flow_dispatches_trimmed_uri_play_now_and_enqueue() {
        let dir = open_url_test_dir("submit");
        let config_path = dir.join("config.toml");
        let initial = Config::default();
        initial.save_to(&config_path).unwrap();
        let (mut controller, commands) = open_url_test_controller(initial, config_path.clone());

        // Cancel (modal closed without confirming) leaves config and playback
        // untouched; editing the quality draft alone also persists nothing.
        assert_eq!(
            controller.config().network.ytdl_quality,
            StreamQuality::Best
        );
        assert!(commands.try_recv().is_err());
        assert_eq!(
            Config::load_from(&config_path)
                .unwrap()
                .network
                .ytdl_quality,
            StreamQuality::Best
        );

        // Enter / Play Now: quality draft is persisted, trimmed URL becomes a
        // MediaSource::Uri and dispatches a Load for the backing backend.
        let events = submit_open_url_flow(
            &mut controller,
            "  https://example.com/live.m3u8  ",
            StreamQuality::Max720p,
            false,
        )
        .unwrap();
        assert!(
            events
                .iter()
                .any(|event| matches!(event, lumina_core::ControllerEvent::PlaylistChanged))
        );
        assert_eq!(
            controller.config().network.ytdl_quality,
            StreamQuality::Max720p
        );
        assert_eq!(
            Config::load_from(&config_path)
                .unwrap()
                .network
                .ytdl_quality,
            StreamQuality::Max720p
        );
        assert_eq!(controller.playlist().len(), 1);
        assert_eq!(
            controller.playlist().items()[0].source,
            MediaSource::Uri("https://example.com/live.m3u8".to_string())
        );
        let mut sent = Vec::new();
        while let Ok(command) = commands.try_recv() {
            sent.push(command);
        }
        assert!(sent.iter().any(|command| matches!(
            command,
            lumina_core::PlaybackCommand::UpdateNetworkConfig(network)
                if network.ytdl_quality == StreamQuality::Max720p
        )));
        assert!(sent.iter().any(|command| matches!(
            command,
            lumina_core::PlaybackCommand::Load { source: MediaSource::Uri(uri), .. }
                if uri == "https://example.com/live.m3u8"
        )));

        // Enqueue path appends the trimmed URL without issuing a second Load.
        let events = submit_open_url_flow(
            &mut controller,
            "  rtsp://camera.local/stream  ",
            StreamQuality::Max720p,
            true,
        )
        .unwrap();
        assert!(
            events
                .iter()
                .any(|event| matches!(event, lumina_core::ControllerEvent::PlaylistChanged))
        );
        assert_eq!(controller.playlist().len(), 2);
        assert_eq!(
            controller.playlist().items()[1].source,
            MediaSource::Uri("rtsp://camera.local/stream".to_string())
        );
        let mut sent = Vec::new();
        while let Ok(command) = commands.try_recv() {
            sent.push(command);
        }
        assert!(
            sent.iter()
                .all(|command| !matches!(command, lumina_core::PlaybackCommand::Load { .. })),
            "enqueue must not start playback, got {sent:?}"
        );

        // Empty/invalid input closes through the controller OSD path without
        // mutating the playlist or sending commands.
        for (input, expected_fragment) in [("   ", "URL"), ("not a url", "not a url")] {
            let events =
                submit_open_url_flow(&mut controller, input, StreamQuality::Max720p, false)
                    .unwrap();
            assert!(
                events.iter().any(|event| matches!(
                    event,
                    lumina_core::ControllerEvent::Osd(message)
                        if message.to_english_string().contains(expected_fragment)
                )),
                "expected URL error for {input:?}, got {events:?}"
            );
            assert_eq!(controller.playlist().len(), 2);
            assert!(commands.try_recv().is_err());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_url_submit_flow_surfaces_quality_commit_errors_without_dispatch() {
        let dir = open_url_test_dir("submit-error");
        let initial = Config::default();
        initial.save_to(dir.join("config.toml")).unwrap();
        // Point persistence at the directory itself so the atomic save fails.
        let (mut controller, commands) = open_url_test_controller(initial, dir.clone());

        let err = submit_open_url_flow(
            &mut controller,
            "https://example.com/movie.mkv",
            StreamQuality::Max720p,
            false,
        )
        .unwrap_err();
        assert!(!err.to_string().trim().is_empty());
        assert!(controller.playlist().is_empty());
        assert_eq!(
            controller.config().network.ytdl_quality,
            StreamQuality::Best
        );
        assert!(commands.try_recv().is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_url_resolve_gate_handles_disabled_external_tools_and_playlists() {
        let binary = std::path::PathBuf::from("/usr/bin/yt-dlp");
        assert!(open_url_resolve_enabled(
            true,
            Some(&binary),
            false,
            "https://example.com/list"
        ));
        assert!(!open_url_resolve_enabled(
            false,
            Some(&binary),
            false,
            "https://example.com/list"
        ));
        assert!(!open_url_resolve_enabled(
            true,
            None,
            false,
            "https://example.com/list"
        ));
        assert!(!open_url_resolve_enabled(
            true,
            Some(&binary),
            true,
            "https://example.com/list"
        ));
        assert!(!open_url_resolve_enabled(true, Some(&binary), false, "   "));

        assert_eq!(
            open_url_resolve_preflight("   ", false, true, Some(binary.as_path())),
            OpenUrlResolvePreflight::Ignore
        );
        assert_eq!(
            open_url_resolve_preflight(
                "https://example.com/list",
                true,
                true,
                Some(binary.as_path())
            ),
            OpenUrlResolvePreflight::Ignore
        );
        assert_eq!(
            open_url_resolve_preflight("https://example.com/list", false, false, None),
            OpenUrlResolvePreflight::ShowMessage {
                key: Key::CapabilityExternalYtdlpUnavailable,
                show_controls: true,
            }
        );
        assert_eq!(
            open_url_resolve_preflight("https://example.com/list", false, true, None),
            OpenUrlResolvePreflight::ShowMessage {
                key: Key::SettingsYtdlNotFound,
                show_controls: false,
            }
        );
        assert_eq!(
            open_url_resolve_preflight(
                "https://example.com/list",
                false,
                true,
                Some(binary.as_path())
            ),
            OpenUrlResolvePreflight::Proceed
        );
        for locale in Locale::ALL {
            assert!(
                !i18n::translate(locale, Key::CapabilityExternalYtdlpUnavailable)
                    .trim()
                    .is_empty()
            );
            assert!(
                !i18n::translate(locale, Key::SettingsYtdlNotFound)
                    .trim()
                    .is_empty()
            );
        }

        // Resolved playlist items preserve titles, open or enqueue correctly,
        // and report the count used for the OSD message.
        let dir = open_url_test_dir("playlist-result");
        let config_path = dir.join("config.toml");
        let initial = Config::default();
        initial.save_to(&config_path).unwrap();
        let (mut controller, commands) = open_url_test_controller(initial, config_path);
        let items = vec![
            lumina_core::PlaylistItem::with_title(
                MediaSource::Uri("https://example.com/watch?v=1".to_string()),
                "Episode 1",
            ),
            lumina_core::PlaylistItem::with_title(
                MediaSource::Uri("https://example.com/watch?v=2".to_string()),
                "Episode 2",
            ),
        ];
        let (events, count) = apply_resolved_playlist_flow(&mut controller, items, false);
        assert_eq!(count, 2);
        assert!(
            events
                .iter()
                .any(|event| matches!(event, lumina_core::ControllerEvent::PlaylistChanged))
        );
        assert_eq!(controller.playlist().len(), 2);
        assert_eq!(controller.playlist().items()[0].title, "Episode 1");
        assert_eq!(controller.playlist().items()[1].title, "Episode 2");
        let mut sent = Vec::new();
        while let Ok(command) = commands.try_recv() {
            sent.push(command);
        }
        assert!(sent.iter().any(|command| matches!(
            command,
            lumina_core::PlaybackCommand::Load { source: MediaSource::Uri(uri), .. }
                if uri == "https://example.com/watch?v=1"
        )));

        let (events, count) = apply_resolved_playlist_flow(
            &mut controller,
            vec![lumina_core::PlaylistItem::with_title(
                MediaSource::Uri("https://example.com/watch?v=3".to_string()),
                "Episode 3",
            )],
            true,
        );
        assert_eq!(count, 1);
        assert!(
            events
                .iter()
                .any(|event| matches!(event, lumina_core::ControllerEvent::PlaylistChanged))
        );
        assert_eq!(controller.playlist().len(), 3);
        assert!(commands.try_recv().is_err());
        let (events, count) = apply_resolved_playlist_flow(&mut controller, Vec::new(), false);
        assert_eq!(count, 0);
        assert!(events.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
