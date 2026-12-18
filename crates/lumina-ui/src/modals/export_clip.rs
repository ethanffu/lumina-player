//! A-B clip / GIF / WebP export modal and contact-sheet generation actions.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use gpui::{AnyElement, Context, StatefulInteractiveElement, Window, div, px, relative};
use gpui_component::Disableable;
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::switch::Switch;
use lumina_core::export::{
    EmbeddedSubtitleFormat, ExportSubtitle, ExportSubtitleStyle, ExtractedExportSubtitle,
    extract_embedded_subtitle_for_export_with_format,
};
use lumina_core::{
    CONTACT_SHEET_TIMEOUT_SECS, ContactSheetGrid, EMBEDDED_SUBTITLE_EXTRACTION_TIMEOUT_SECS,
    EXPORT_TIMEOUT_SECS, ExportFormat, ExportRequest, PlayerSnapshot, TrackType, VideoCropMode,
    VideoRotation, detect_ffmpeg_binary, export_dir, is_extractable_text_subtitle_codec,
    reserve_contact_sheet_file_path, reserve_export_file_path, run_contact_sheet_export_reserved,
    run_ffmpeg_export_reserved_with_progress,
};

use super::*;
use crate::i18n::{self, Key};

/// Export modal state.
pub(crate) struct ExportClipModal {
    pub input_path: PathBuf,
    pub title: String,
    pub start_input: Entity<InputState>,
    pub end_input: Entity<InputState>,
    pub format: ExportFormat,
    pub burn_subtitle: bool,
    pub burn_secondary_subtitle: bool,
    pub apply_crop_rotation: bool,
    pub exporting: bool,
    pub progress: f32,
    pub cancel: Arc<AtomicBool>,
    pub ffmpeg_binary: Option<PathBuf>,
    pub _subscriptions: Vec<Subscription>,
}

const EXPORT_TIME_PLACEHOLDER: &str = "0.00";

#[derive(Debug, Clone, PartialEq, Eq)]
enum ActiveExportSubtitle {
    External(PathBuf),
    Embedded {
        stream_ordinal: usize,
        format: EmbeddedSubtitleFormat,
    },
}

fn embedded_export_format(codec: Option<&str>) -> EmbeddedSubtitleFormat {
    match codec
        .map(str::trim)
        .filter(|codec| !codec.is_empty())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("ass" | "ssa") => EmbeddedSubtitleFormat::Ass,
        _ => EmbeddedSubtitleFormat::Srt,
    }
}

fn export_subtitle_for_track(
    snapshot: &PlayerSnapshot,
    track_id: Option<i64>,
) -> Option<ActiveExportSubtitle> {
    let id = track_id?;
    let track = snapshot
        .subtitle_tracks
        .iter()
        .find(|track| track.id == id && track.track_type == TrackType::Subtitle)?;
    if track.external {
        let path = track
            .external_filename
            .as_deref()
            .filter(|path| !path.as_os_str().is_empty())?;
        return Some(ActiveExportSubtitle::External(PathBuf::from(path)));
    }
    if !is_extractable_text_subtitle_codec(track.codec.as_deref()) {
        return None;
    }
    let stream_ordinal = snapshot
        .subtitle_tracks
        .iter()
        .filter(|track| track.track_type == TrackType::Subtitle && !track.external)
        .position(|track| track.id == id)?;
    Some(ActiveExportSubtitle::Embedded {
        stream_ordinal,
        format: embedded_export_format(track.codec.as_deref()),
    })
}

fn active_export_subtitle(snapshot: &PlayerSnapshot) -> Option<ActiveExportSubtitle> {
    export_subtitle_for_track(snapshot, snapshot.active_subtitle_track)
}

fn active_secondary_export_subtitle(snapshot: &PlayerSnapshot) -> Option<ActiveExportSubtitle> {
    let id = snapshot.active_secondary_subtitle_track?;
    if snapshot.active_subtitle_track == Some(id) {
        return None;
    }
    export_subtitle_for_track(snapshot, Some(id))
}

fn snapshot_video_dimensions(snapshot: &PlayerSnapshot) -> Option<(u32, u32)> {
    snapshot
        .metadata
        .as_ref()
        .and_then(|metadata| metadata.width.zip(metadata.height))
        .filter(|(width, height)| *width > 0 && *height > 0)
        .or_else(|| {
            let width = snapshot.stats.video_width;
            let height = snapshot.stats.video_height;
            (width > 0 && height > 0).then_some((width, height))
        })
}

fn ratio_crop_geometry(mode: VideoCropMode, width: u32, height: u32) -> Option<String> {
    if width == 0 || height == 0 {
        return None;
    }
    let (numerator, denominator) = match mode {
        VideoCropMode::Ratio235 => (235.0_f64, 100.0_f64),
        VideoCropMode::Ratio169 => (16.0, 9.0),
        VideoCropMode::Ratio43 => (4.0, 3.0),
        _ => return None,
    };
    let mut crop_width =
        (f64::from(width).min((f64::from(height) * numerator / denominator).floor())) as u32;
    let mut crop_height =
        (f64::from(height).min((f64::from(width) * denominator / numerator).floor())) as u32;
    if crop_width >= 2 {
        crop_width &= !1;
    }
    if crop_height >= 2 {
        crop_height &= !1;
    }
    if crop_width == 0 || crop_height == 0 {
        return None;
    }
    let x = (width - crop_width) / 2;
    let y = (height - crop_height) / 2;
    Some(format!("{crop_width}:{crop_height}:{x}:{y}"))
}

fn active_crop_geometry(snapshot: &PlayerSnapshot) -> Option<String> {
    match snapshot.video_crop.sanitized() {
        VideoCropMode::Off | VideoCropMode::AutoDetect => None,
        VideoCropMode::Custom { w, h, x, y } => {
            (w > 0 && h > 0).then(|| format!("{w}:{h}:{x}:{y}"))
        }
        mode => {
            let (width, height) = snapshot_video_dimensions(snapshot)?;
            ratio_crop_geometry(mode, width, height)
        }
    }
}

fn active_export_geometry(snapshot: &PlayerSnapshot) -> bool {
    snapshot.video_transform.rotation != VideoRotation::Deg0
        || active_crop_geometry(snapshot).is_some()
}

fn active_crop_unresolved(snapshot: &PlayerSnapshot) -> bool {
    !matches!(snapshot.video_crop, VideoCropMode::Off) && active_crop_geometry(snapshot).is_none()
}

fn burn_subtitle_toggle_enabled(format: ExportFormat, snapshot: &PlayerSnapshot) -> bool {
    format.reencodes_video() && active_export_subtitle(snapshot).is_some()
}

fn burn_secondary_subtitle_toggle_enabled(format: ExportFormat, snapshot: &PlayerSnapshot) -> bool {
    format.reencodes_video()
        && active_export_subtitle(snapshot).is_some()
        && active_secondary_export_subtitle(snapshot).is_some()
}

struct ResolvedExportSubtitle {
    path: PathBuf,
    encoding: Option<String>,
    _extracted: Option<ExtractedExportSubtitle>,
}

fn resolve_export_subtitle(
    ffmpeg: &Path,
    input: &Path,
    target: Option<&ActiveExportSubtitle>,
    default_encoding: Option<&str>,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<Option<ResolvedExportSubtitle>, lumina_core::ExportError> {
    let Some(target) = target else {
        return Ok(None);
    };
    match target {
        ActiveExportSubtitle::External(path) => Ok(Some(ResolvedExportSubtitle {
            path: path.clone(),
            encoding: default_encoding.map(str::to_string),
            _extracted: None,
        })),
        ActiveExportSubtitle::Embedded {
            stream_ordinal,
            format,
        } => {
            let extracted = extract_embedded_subtitle_for_export_with_format(
                ffmpeg,
                input,
                *stream_ordinal,
                *format,
                timeout,
                cancel,
            )?;
            let path = extracted.path().to_path_buf();
            Ok(Some(ResolvedExportSubtitle {
                path,
                encoding: None,
                _extracted: Some(extracted),
            }))
        }
    }
}

fn crop_rotation_toggle_enabled(format: ExportFormat, snapshot: &PlayerSnapshot) -> bool {
    format.reencodes_video() && active_export_geometry(snapshot)
}

fn crop_rotation_hint_key(format: ExportFormat, snapshot: &PlayerSnapshot) -> Option<Key> {
    if !format.reencodes_video() || !active_crop_unresolved(snapshot) {
        return None;
    }
    if snapshot.video_transform.rotation != VideoRotation::Deg0 {
        Some(Key::ExportCropUnresolvedRotationOnly)
    } else {
        Some(Key::ExportCropUnresolvedNoRotation)
    }
}

fn export_progress_percent(progress: f32) -> u32 {
    if !progress.is_finite() {
        return 0;
    }
    (progress.clamp(0.0, 1.0) * 100.0).round() as u32
}

fn remove_active_cancel(cancels: &mut Vec<Arc<AtomicBool>>, finished: &Arc<AtomicBool>) {
    cancels.retain(|active| !Arc::ptr_eq(active, finished));
}

fn modal_cancel_matches(modal: &ExportClipModal, cancel: &Arc<AtomicBool>) -> bool {
    Arc::ptr_eq(&modal.cancel, cancel)
}

/// Parse an export time field: seconds (`12.5`), `M:SS` or `H:MM:SS`.
pub(crate) fn parse_export_time(text: &str) -> Option<f64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    if !trimmed.contains(':') {
        return trimmed
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite() && *value >= 0.0);
    }
    let parts: Vec<&str> = trimmed.split(':').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return None;
    }
    let (hours, minutes, seconds) = match parts.as_slice() {
        [minutes, seconds] => (
            0.0,
            minutes.parse::<f64>().ok()?,
            seconds.parse::<f64>().ok()?,
        ),
        [hours, minutes, seconds] => (
            hours.parse::<f64>().ok()?,
            minutes.parse::<f64>().ok()?,
            seconds.parse::<f64>().ok()?,
        ),
        _ => return None,
    };
    if !hours.is_finite()
        || !minutes.is_finite()
        || !seconds.is_finite()
        || hours < 0.0
        || minutes < 0.0
        || minutes >= 60.0
        || seconds < 0.0
        || seconds >= 60.0
    {
        return None;
    }
    Some(hours * 3600.0 + minutes * 60.0 + seconds)
}

pub(crate) fn render_export_clip(
    view: &PlayerView,
    modal: &ExportClipModal,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let locale = view.locale;
    let palette = palette(cx, &view.controller.config().appearance);
    let external_ffmpeg_available = capabilities::external_ffmpeg_available();
    let ffmpeg = modal
        .ffmpeg_binary
        .as_ref()
        .filter(|_| external_ffmpeg_available);
    let detected_line = if !external_ffmpeg_available {
        i18n::translate(locale, Key::CapabilityExternalFfmpegUnavailable).to_string()
    } else {
        match ffmpeg {
            Some(path) => locale.fmt(Key::ExportFfmpegDetected, &[&path.display().to_string()]),
            None => i18n::translate(locale, Key::ExportFfmpegNotFound).to_string(),
        }
    };

    let format_buttons = ExportFormat::ALL
        .into_iter()
        .enumerate()
        .map(|(index, format)| {
            let selected = modal.format == format;
            choice_button(
                ("export-format", index),
                i18n::export_format_label(locale, format),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if this.modal.as_ref().is_some_and(
                    |modal| matches!(modal, Modal::ExportClip(modal) if modal.exporting),
                ) {
                    return;
                }
                if let Some(Modal::ExportClip(modal)) = &mut this.modal {
                    modal.format = format;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let snapshot = view.controller.snapshot();
    let burn_subtitle_enabled = burn_subtitle_toggle_enabled(modal.format, snapshot);
    let burn_secondary_enabled =
        modal.burn_subtitle && burn_secondary_subtitle_toggle_enabled(modal.format, snapshot);
    let crop_rotation_enabled = crop_rotation_toggle_enabled(modal.format, snapshot);
    let crop_rotation_hint =
        crop_rotation_hint_key(modal.format, snapshot).map(|key| i18n::translate(locale, key));
    let progress = if modal.progress.is_finite() {
        modal.progress.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let progress_percent = export_progress_percent(progress);
    let body = div()
        .px(px(18.))
        .pb(px(12.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(10.))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(TEXT_MUTED)
                                .child(i18n::translate(locale, Key::ExportStartLabel)),
                        )
                        .child(
                            div()
                                .w_full()
                                .child(Input::new(&modal.start_input).w_full().cleanable(true)),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(TEXT_MUTED)
                                .child(i18n::translate(locale, Key::ExportEndLabel)),
                        )
                        .child(
                            div()
                                .w_full()
                                .child(Input::new(&modal.end_input).w_full().cleanable(true)),
                        ),
                ),
        )
        .child(
            div()
                .text_size(px(10.5))
                .text_color(TEXT_MUTED)
                .child(i18n::translate(locale, Key::ExportTimeHint)),
        )
        .child(section_label(i18n::translate(
            locale,
            Key::ExportFormatLabel,
        )))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(format_buttons),
        )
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
                        .justify_between()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(if burn_subtitle_enabled {
                                    TEXT
                                } else {
                                    TEXT_MUTED
                                })
                                .child(i18n::translate(locale, Key::ExportBurnSubtitleToggle)),
                        )
                        .child(
                            Switch::new("export-burn-subtitle")
                                .checked(modal.burn_subtitle && burn_subtitle_enabled)
                                .disabled(!burn_subtitle_enabled || modal.exporting)
                                .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                    if let Some(Modal::ExportClip(modal)) = &mut this.modal {
                                        modal.burn_subtitle = *checked;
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
                                .text_color(if burn_secondary_enabled {
                                    TEXT
                                } else {
                                    TEXT_MUTED
                                })
                                .child(i18n::translate(
                                    locale,
                                    Key::ExportBurnSecondarySubtitleToggle,
                                )),
                        )
                        .child(
                            Switch::new("export-burn-secondary-subtitle")
                                .checked(modal.burn_secondary_subtitle && burn_secondary_enabled)
                                .disabled(!burn_secondary_enabled || modal.exporting)
                                .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                    if let Some(Modal::ExportClip(modal)) = &mut this.modal {
                                        modal.burn_secondary_subtitle = *checked;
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
                                .text_color(if crop_rotation_enabled {
                                    TEXT
                                } else {
                                    TEXT_MUTED
                                })
                                .child(i18n::translate(locale, Key::ExportApplyCropRotationToggle)),
                        )
                        .child(
                            Switch::new("export-apply-crop-rotation")
                                .checked(modal.apply_crop_rotation && crop_rotation_enabled)
                                .disabled(!crop_rotation_enabled || modal.exporting)
                                .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                    if let Some(Modal::ExportClip(modal)) = &mut this.modal {
                                        modal.apply_crop_rotation = *checked;
                                    }
                                    cx.notify();
                                })),
                        ),
                )
                .when(crop_rotation_hint.is_some(), |el| {
                    el.child(
                        div()
                            .text_size(px(10.5))
                            .text_color(TEXT_MUTED)
                            .child(crop_rotation_hint.unwrap_or_default()),
                    )
                }),
        )
        .child(
            div()
                .pt(px(2.))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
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
        .when(modal.exporting, |el| {
            el.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(px(10.5))
                                    .text_color(TEXT_MUTED)
                                    .child(i18n::translate(locale, Key::Exporting)),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(TEXT)
                                    .child(format!("{progress_percent}%")),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(6.))
                            .rounded_full()
                            .bg(hsla(0.0, 0.0, 1.0, 0.12))
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(progress))
                                    .rounded_full()
                                    .bg(palette.accent_solid),
                            ),
                    ),
            )
        })
        .into_any_element();

    let cancel_label = if modal.exporting {
        i18n::translate(locale, Key::ExportCancelButton)
    } else {
        i18n::translate(locale, Key::Cancel)
    };
    let mut cancel_button = modal_button("export-clip-cancel", cancel_label, false, palette);
    cancel_button = cancel_button.on_click(cx.listener(|this, _, window, cx| {
        cx.stop_propagation();
        if let Some(Modal::ExportClip(modal)) = &mut this.modal
            && modal.exporting
        {
            modal.cancel.store(true, Ordering::SeqCst);
            cx.notify();
            return;
        }
        this.close_modal(window, cx);
    }));
    let export_label = if modal.exporting {
        i18n::translate(locale, Key::Exporting)
    } else {
        i18n::translate(locale, Key::ExportButton)
    };
    let mut export_button = modal_button("export-clip-start", export_label, true, palette);
    if modal.exporting || ffmpeg.is_none() || !external_ffmpeg_available {
        export_button = export_button.opacity(0.5);
    } else {
        export_button = export_button.on_click(cx.listener(|this, _, window, cx| {
            cx.stop_propagation();
            this.submit_export_clip(window, cx);
        }));
    }
    let footer = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .child(cancel_button)
        .child(div().ml_auto())
        .child(export_button)
        .into_any_element();

    modal_shell(
        i18n::translate(locale, Key::ExportClipTitle),
        Some(i18n::translate(locale, Key::ExportClipSubtitle)),
        520.0,
        None,
        body,
        footer,
        palette,
    )
}

impl PlayerView {
    /// Open the clip export modal pre-filled with the A-B loop or ±5 s.
    pub(crate) fn open_export_clip_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_menu = None;
        self.context_menu = None;
        if !capabilities::external_ffmpeg_available() {
            self.osd.show(
                i18n::translate(self.locale, Key::CapabilityExternalFfmpegUnavailable),
                Instant::now(),
            );
            self.controls_notify(cx);
            return;
        }
        let snapshot = self.controller.snapshot();
        let Some(source) = snapshot.source.as_ref() else {
            self.osd.show(
                i18n::translate(self.locale, Key::ExportNeedsLocalMedia),
                Instant::now(),
            );
            self.controls_notify(cx);
            return;
        };
        let Some(local_path) = source.local_path().map(PathBuf::from) else {
            self.osd.show(
                i18n::translate(self.locale, Key::ExportNeedsLocalMedia),
                Instant::now(),
            );
            self.controls_notify(cx);
            return;
        };
        let duration = snapshot.duration.max(0.0);
        let (start, end) = match (snapshot.ab_loop_a, snapshot.ab_loop_b) {
            (Some(a), Some(b)) if b > a => {
                let start = a.max(0.0);
                let end = if duration > 0.0 { b.min(duration) } else { b };
                (start, end)
            }
            _ => {
                let position = snapshot.position.max(0.0);
                let mut start = (position - 5.0).max(0.0);
                let mut end = position + 5.0;
                if duration > 0.0 {
                    end = end.min(duration);
                    if end <= start + 0.1 {
                        end = duration.max(start + 0.5);
                        start = (end - 10.0).max(0.0);
                    }
                    end = end.min(duration);
                }
                (start, end)
            }
        };
        let start = if start.is_finite() {
            start.max(0.0)
        } else {
            0.0
        };
        let mut end = if end.is_finite() { end.max(0.0) } else { 10.0 };
        if duration > 0.0 {
            end = end.min(duration);
        }
        if end <= start {
            end = start + 5.0;
        }
        let start_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(EXPORT_TIME_PLACEHOLDER)
                .default_value(format!("{start:.2}"))
        });
        let end_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(EXPORT_TIME_PLACEHOLDER)
                .default_value(format!("{end:.2}"))
        });
        let mut subscriptions = Vec::new();
        for input in [&start_input, &end_input] {
            subscriptions.push(cx.subscribe_in(
                input,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.submit_export_clip(window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            ));
        }
        let title = if snapshot.title.trim().is_empty() {
            source.display_name()
        } else {
            snapshot.title.clone()
        };
        let ffmpeg_binary = capabilities::external_ffmpeg_available()
            .then(|| detect_ffmpeg_binary(self.controller.config().export.ffmpeg_path.as_deref()))
            .flatten();
        self.modal = Some(Modal::ExportClip(ExportClipModal {
            input_path: local_path,
            title,
            start_input: start_input.clone(),
            end_input: end_input.clone(),
            format: ExportFormat::CopyVideo,
            burn_subtitle: false,
            burn_secondary_subtitle: false,
            apply_crop_rotation: false,
            exporting: false,
            progress: 0.0,
            cancel: Arc::new(AtomicBool::new(false)),
            ffmpeg_binary,
            _subscriptions: subscriptions,
        }));
        start_input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    fn controls_notify(&mut self, cx: &mut Context<Self>) {
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        cx.notify();
    }

    pub(crate) fn submit_export_clip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !capabilities::external_ffmpeg_available() {
            self.osd.show(
                i18n::translate(self.locale, Key::CapabilityExternalFfmpegUnavailable),
                Instant::now(),
            );
            self.controls_notify(cx);
            return;
        }
        let (
            input_path,
            title,
            start_text,
            end_text,
            format,
            burn_subtitle_checked,
            burn_secondary_subtitle_checked,
            crop_rotation_checked,
            ffmpeg_binary,
        ) = match self.modal.as_ref() {
            Some(Modal::ExportClip(modal)) => {
                if modal.exporting {
                    return;
                }
                (
                    modal.input_path.clone(),
                    modal.title.clone(),
                    modal.start_input.read(cx).value().to_string(),
                    modal.end_input.read(cx).value().to_string(),
                    modal.format,
                    modal.burn_subtitle,
                    modal.burn_secondary_subtitle,
                    modal.apply_crop_rotation,
                    modal.ffmpeg_binary.clone(),
                )
            }
            _ => return,
        };
        let (Some(start), Some(end)) =
            (parse_export_time(&start_text), parse_export_time(&end_text))
        else {
            self.osd.show(
                i18n::translate(self.locale, Key::ExportInvalidRange),
                Instant::now(),
            );
            self.controls_notify(cx);
            return;
        };
        if end <= start {
            self.osd.show(
                i18n::translate(self.locale, Key::ExportInvalidRange),
                Instant::now(),
            );
            self.controls_notify(cx);
            return;
        }
        let config = self.controller.config().clone();
        let Some(ffmpeg) = ffmpeg_binary else {
            self.osd.show(
                i18n::translate(self.locale, Key::ExportFfmpegNotFound),
                Instant::now(),
            );
            self.controls_notify(cx);
            return;
        };
        let directory = export_dir(&config.export);
        let reservation =
            match reserve_export_file_path(&directory, &title, format, SystemTime::now()) {
                Ok(reservation) => reservation,
                Err(err) => {
                    let message = self.locale.fmt(Key::ExportFailed, &[&err.to_string()]);
                    self.osd.show(message, Instant::now());
                    self.controls_notify(cx);
                    return;
                }
            };
        let snapshot = self.controller.snapshot().clone();
        let burn_subtitle_target = if burn_subtitle_checked && format.reencodes_video() {
            active_export_subtitle(&snapshot)
        } else {
            None
        };
        let burn_secondary_subtitle_target = if burn_subtitle_target.is_some()
            && burn_secondary_subtitle_checked
            && format.reencodes_video()
        {
            active_secondary_export_subtitle(&snapshot)
        } else {
            None
        };
        let subtitle_delay = snapshot.subtitle_delay;
        let subtitle_style = ExportSubtitleStyle::from_config(&config.subtitles);
        let secondary_subtitle_style =
            ExportSubtitleStyle::secondary_from_config(&config.subtitles);
        let subtitle_encoding = config.subtitles.codepage.clone();
        let (video_crop, rotation) =
            if crop_rotation_checked && crop_rotation_toggle_enabled(format, &snapshot) {
                (
                    active_crop_geometry(&snapshot),
                    snapshot.video_transform.rotation,
                )
            } else {
                (None, VideoRotation::Deg0)
            };
        let output = reservation.path().to_path_buf();
        let request = ExportRequest {
            input: input_path,
            output,
            start_secs: start,
            end_secs: end,
            format,
            burn_subtitle: None,
            burn_secondary_subtitle: None,
            video_crop,
            rotation,
        };
        if let Err(err) = request.timing() {
            let message = self.locale.fmt(Key::ExportFailed, &[&err.to_string()]);
            self.osd.show(message, Instant::now());
            self.controls_notify(cx);
            return;
        }
        let output = reservation.path().to_path_buf();
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(0.0f32));
        let finished = Arc::new(AtomicBool::new(false));
        self.active_export_cancels.push(cancel.clone());
        if let Some(Modal::ExportClip(modal)) = self.modal.as_mut() {
            modal.exporting = true;
            modal.progress = 0.0;
            modal.cancel = cancel.clone();
        }
        self.osd
            .show(i18n::translate(self.locale, Key::Exporting), Instant::now());
        cx.notify();

        let progress_ui = progress.clone();
        let finished_ui = finished.clone();
        let poll_cancel = cancel.clone();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let value = *progress_ui.lock().unwrap_or_else(|err| err.into_inner());
                let done = finished_ui.load(Ordering::SeqCst);
                let keep_polling = this
                    .update_in(cx, |this, _window, cx| {
                        let Some(Modal::ExportClip(modal)) = this.modal.as_mut() else {
                            return false;
                        };
                        if !modal_cancel_matches(modal, &poll_cancel) || !modal.exporting {
                            return false;
                        }
                        let clamped = if value.is_finite() {
                            value.clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        if (modal.progress - clamped).abs() > f32::EPSILON {
                            modal.progress = clamped;
                            cx.notify();
                        }
                        !done
                    })
                    .unwrap_or(false);
                if !keep_polling {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
            }
        })
        .detach();

        let locale = self.locale;
        cx.spawn_in(window, async move |this, cx| {
            let task_cancel = cancel.clone();
            let task_request = request.clone();
            let task_input = request.input.clone();
            let task_subtitle_target = burn_subtitle_target;
            let task_secondary_subtitle_target = burn_secondary_subtitle_target;
            let task_subtitle_style = subtitle_style;
            let task_secondary_subtitle_style = secondary_subtitle_style;
            let task_subtitle_encoding = subtitle_encoding;
            let task_output = output.clone();
            let progress_worker = progress.clone();
            let finished_worker = finished.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let extraction_timeout =
                        Duration::from_secs(EMBEDDED_SUBTITLE_EXTRACTION_TIMEOUT_SECS)
                            .min(Duration::from_secs(EXPORT_TIMEOUT_SECS));
                    let primary_subtitle = match resolve_export_subtitle(
                        &ffmpeg,
                        &task_input,
                        task_subtitle_target.as_ref(),
                        Some(&task_subtitle_encoding),
                        extraction_timeout,
                        &task_cancel,
                    ) {
                        Ok(resolved) => resolved,
                        Err(err) => {
                            finished_worker.store(true, Ordering::SeqCst);
                            return Err(err);
                        }
                    };
                    let secondary_subtitle = match resolve_export_subtitle(
                        &ffmpeg,
                        &task_input,
                        task_secondary_subtitle_target.as_ref(),
                        Some(&task_subtitle_encoding),
                        extraction_timeout,
                        &task_cancel,
                    ) {
                        Ok(resolved) => resolved,
                        Err(err) => {
                            finished_worker.store(true, Ordering::SeqCst);
                            return Err(err);
                        }
                    };
                    let task_request = ExportRequest {
                        burn_subtitle: primary_subtitle.as_ref().map(|subtitle| ExportSubtitle {
                            path: subtitle.path.clone(),
                            delay_secs: subtitle_delay,
                            style: Some(task_subtitle_style.clone()),
                            encoding: subtitle.encoding.clone(),
                        }),
                        burn_secondary_subtitle: secondary_subtitle.as_ref().map(|subtitle| {
                            ExportSubtitle {
                                path: subtitle.path.clone(),
                                delay_secs: subtitle_delay,
                                style: Some(task_secondary_subtitle_style.clone()),
                                encoding: subtitle.encoding.clone(),
                            }
                        }),
                        ..task_request
                    };
                    let progress_callback = move |fraction: f32| {
                        let clamped = if fraction.is_finite() {
                            fraction.clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        let mut guard = progress_worker
                            .lock()
                            .unwrap_or_else(|err| err.into_inner());
                        *guard = clamped;
                    };
                    let result = run_ffmpeg_export_reserved_with_progress(
                        &ffmpeg,
                        &task_request,
                        reservation,
                        Duration::from_secs(EXPORT_TIMEOUT_SECS),
                        &task_cancel,
                        progress_callback,
                    );
                    drop(primary_subtitle);
                    drop(secondary_subtitle);
                    finished_worker.store(true, Ordering::SeqCst);
                    result
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                remove_active_cancel(&mut this.active_export_cancels, &cancel);
                let owns_modal = matches!(
                    this.modal.as_ref(),
                    Some(Modal::ExportClip(modal)) if modal_cancel_matches(modal, &cancel)
                );
                if owns_modal {
                    if let Some(Modal::ExportClip(modal)) = this.modal.as_mut() {
                        modal.exporting = false;
                    }
                    this.close_modal(window, cx);
                }
                match result {
                    Ok(()) => {
                        let message =
                            locale.fmt(Key::ExportComplete, &[&task_output.display().to_string()]);
                        this.osd.show(message, Instant::now());
                    }
                    Err(lumina_core::ExportError::Cancelled) => {
                        this.osd.show(
                            i18n::translate(locale, Key::ExportCancelled),
                            Instant::now(),
                        );
                    }
                    Err(err) => {
                        let message = locale.fmt(Key::ExportFailed, &[&err.to_string()]);
                        this.osd.show(message, Instant::now());
                    }
                }
                this.controls_visible = true;
                this.last_mouse_activity = Instant::now();
                cx.notify();
            });
        })
        .detach();
    }

    /// Generate a PNG contact sheet for the current local video using the
    /// configured grid preset (3x3 / 4x4 / 5x5).
    pub(crate) fn generate_contact_sheet(&mut self, cx: &mut Context<Self>) {
        self.open_menu = None;
        self.context_menu = None;
        if !capabilities::external_ffmpeg_available() {
            self.osd.show(
                i18n::translate(self.locale, Key::CapabilityExternalFfmpegUnavailable),
                Instant::now(),
            );
            self.controls_notify(cx);
            return;
        }
        let snapshot = self.controller.snapshot().clone();
        let Some(source) = snapshot.source.as_ref() else {
            self.osd.show(
                i18n::translate(self.locale, Key::ContactSheetNeedsVideo),
                Instant::now(),
            );
            self.controls_notify(cx);
            return;
        };
        let Some(input) = source.local_path().map(PathBuf::from) else {
            self.osd.show(
                i18n::translate(self.locale, Key::ContactSheetNeedsVideo),
                Instant::now(),
            );
            self.controls_notify(cx);
            return;
        };
        if !snapshot.has_video || snapshot.duration <= 0.0 {
            self.osd.show(
                i18n::translate(self.locale, Key::ContactSheetNeedsVideo),
                Instant::now(),
            );
            self.controls_notify(cx);
            return;
        }
        let config = self.controller.config().clone();
        let Some(ffmpeg) = detect_ffmpeg_binary(config.export.ffmpeg_path.as_deref()) else {
            self.osd.show(
                i18n::translate(self.locale, Key::ExportFfmpegNotFound),
                Instant::now(),
            );
            self.controls_notify(cx);
            return;
        };
        let grid = config.export.contact_sheet_grid;
        let title = if snapshot.title.trim().is_empty() {
            source.display_name()
        } else {
            snapshot.title.clone()
        };
        let duration = snapshot.duration;
        let reservation = match reserve_contact_sheet_file_path(
            &export_dir(&config.export),
            &title,
            SystemTime::now(),
        ) {
            Ok(reservation) => reservation,
            Err(err) => {
                let message = self
                    .locale
                    .fmt(Key::ContactSheetFailed, &[&err.to_string()]);
                self.osd.show(message, Instant::now());
                self.controls_notify(cx);
                return;
            }
        };
        let output = reservation.path().to_path_buf();
        let cancel = Arc::new(AtomicBool::new(false));
        self.active_export_cancels.push(cancel.clone());
        self.osd.show(
            i18n::translate(self.locale, Key::ContactSheetGenerating),
            Instant::now(),
        );
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        cx.notify();
        let locale = self.locale;
        cx.spawn(async move |this, cx| {
            let task_cancel = cancel.clone();
            let task_title = title.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    run_contact_sheet_export_reserved(
                        &ffmpeg,
                        &input,
                        reservation,
                        &task_title,
                        duration,
                        grid,
                        Duration::from_secs(CONTACT_SHEET_TIMEOUT_SECS),
                        &task_cancel,
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                remove_active_cancel(&mut this.active_export_cancels, &cancel);
                match result {
                    Ok(()) => {
                        let message =
                            locale.fmt(Key::ContactSheetSaved, &[&output.display().to_string()]);
                        this.osd.show(message, Instant::now());
                    }
                    Err(lumina_core::ExportError::Cancelled) => {
                        this.osd.show(
                            i18n::translate(locale, Key::ExportCancelled),
                            Instant::now(),
                        );
                    }
                    Err(err) => {
                        let message = locale.fmt(Key::ContactSheetFailed, &[&err.to_string()]);
                        this.osd.show(message, Instant::now());
                    }
                }
                this.controls_visible = true;
                this.last_mouse_activity = Instant::now();
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn select_contact_sheet_grid(
        &mut self,
        grid: ContactSheetGrid,
        cx: &mut Context<Self>,
    ) {
        let events = self.controller.set_contact_sheet_grid(grid);
        self.apply_and_show(events, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_time_parser_handles_seconds_and_clock_formats() {
        assert_eq!(parse_export_time("12.5"), Some(12.5));
        assert_eq!(parse_export_time(" 0.25 "), Some(0.25));
        assert_eq!(parse_export_time("1:05"), Some(65.0));
        assert_eq!(parse_export_time("1:05.5"), Some(65.5));
        assert_eq!(parse_export_time("1:02:03.5"), Some(3723.5));
        assert_eq!(parse_export_time(""), None);
        assert_eq!(parse_export_time("-1"), None);
        assert_eq!(parse_export_time("1:75"), None);
        assert_eq!(parse_export_time("abc"), None);
    }

    #[test]
    fn export_progress_percent_clamps_and_handles_non_finite_values() {
        assert_eq!(export_progress_percent(0.0), 0);
        assert_eq!(export_progress_percent(0.256), 26);
        assert_eq!(export_progress_percent(1.0), 100);
        assert_eq!(export_progress_percent(-0.5), 0);
        assert_eq!(export_progress_percent(2.5), 100);
        assert_eq!(export_progress_percent(f32::NAN), 0);
        assert_eq!(export_progress_percent(f32::INFINITY), 0);
    }

    #[test]
    fn cancel_registry_tracks_concurrent_exports_by_identity() {
        let first = Arc::new(AtomicBool::new(false));
        let second = Arc::new(AtomicBool::new(false));
        let mut cancels = vec![first.clone(), second.clone()];

        // The same allocation (cloned handle) removes its entry.
        remove_active_cancel(&mut cancels, &first.clone());
        assert_eq!(cancels.len(), 1);
        assert!(Arc::ptr_eq(&cancels[0], &second));

        // A different allocation with the same initial value is not matched.
        let unrelated = Arc::new(AtomicBool::new(false));
        remove_active_cancel(&mut cancels, &unrelated);
        assert_eq!(cancels.len(), 1);

        // Cancelling all remaining handles affects only their own flags.
        for cancel in &cancels {
            cancel.store(true, Ordering::SeqCst);
        }
        assert!(second.load(Ordering::SeqCst));
        assert!(!unrelated.load(Ordering::SeqCst));
    }

    fn subtitle_track(
        id: i64,
        external: bool,
        external_filename: Option<&str>,
    ) -> lumina_core::TrackInfo {
        let mut track = lumina_core::TrackInfo {
            id,
            track_type: TrackType::Subtitle,
            title: None,
            lang: None,
            codec: None,
            selected: true,
            external,
            external_filename: external_filename.map(PathBuf::from),
            default: false,
        };
        if !external {
            track.codec = Some("subrip".to_string());
        }
        track
    }

    fn subtitle_track_with_codec(id: i64, codec: &str) -> lumina_core::TrackInfo {
        let mut track = subtitle_track(id, false, None);
        track.codec = Some(codec.to_string());
        track
    }

    #[test]
    fn active_export_subtitle_resolves_selected_external_or_embedded_file() {
        let mut snapshot = PlayerSnapshot {
            subtitle_tracks: vec![
                subtitle_track(1, false, None),
                subtitle_track(2, true, Some("/tmp/subs: 'a' [b].srt")),
                subtitle_track(3, true, Some("")),
            ],
            ..PlayerSnapshot::default()
        };

        assert_eq!(active_export_subtitle(&snapshot), None);
        snapshot.active_subtitle_track = Some(1);
        assert_eq!(
            active_export_subtitle(&snapshot),
            Some(ActiveExportSubtitle::Embedded {
                stream_ordinal: 0,
                format: EmbeddedSubtitleFormat::Srt,
            })
        );
        snapshot.active_subtitle_track = Some(3);
        assert_eq!(active_export_subtitle(&snapshot), None);
        snapshot.active_subtitle_track = Some(2);
        assert_eq!(
            active_export_subtitle(&snapshot),
            Some(ActiveExportSubtitle::External(PathBuf::from(
                "/tmp/subs: 'a' [b].srt"
            )))
        );

        for format in [ExportFormat::CopyVideo, ExportFormat::AudioOnly] {
            assert!(!burn_subtitle_toggle_enabled(format, &snapshot));
        }
        for format in [
            ExportFormat::EncodeMp4,
            ExportFormat::Gif,
            ExportFormat::WebP,
        ] {
            assert!(burn_subtitle_toggle_enabled(format, &snapshot));
        }
    }

    #[test]
    fn active_export_subtitle_counts_embedded_streams_and_rejects_bitmap_tracks() {
        let mut snapshot = PlayerSnapshot {
            subtitle_tracks: vec![
                subtitle_track_with_codec(10, "subrip"),
                subtitle_track(11, true, Some("/tmp/external.srt")),
                subtitle_track_with_codec(12, "ass"),
                subtitle_track_with_codec(13, "hdmv_pgs_subtitle"),
            ],
            active_subtitle_track: Some(12),
            ..PlayerSnapshot::default()
        };
        assert_eq!(
            active_export_subtitle(&snapshot),
            Some(ActiveExportSubtitle::Embedded {
                stream_ordinal: 1,
                format: EmbeddedSubtitleFormat::Ass,
            })
        );
        assert!(burn_subtitle_toggle_enabled(
            ExportFormat::EncodeMp4,
            &snapshot
        ));

        snapshot.active_subtitle_track = Some(10);
        assert_eq!(
            active_export_subtitle(&snapshot),
            Some(ActiveExportSubtitle::Embedded {
                stream_ordinal: 0,
                format: EmbeddedSubtitleFormat::Srt,
            })
        );

        snapshot.active_subtitle_track = Some(13);
        assert_eq!(active_export_subtitle(&snapshot), None);
        for format in ExportFormat::ALL {
            assert!(!burn_subtitle_toggle_enabled(format, &snapshot));
        }

        snapshot.active_subtitle_track = None;
        assert_eq!(active_export_subtitle(&snapshot), None);
    }

    #[test]
    fn secondary_export_subtitle_resolves_only_with_distinct_primary_and_reencode() {
        let mut snapshot = PlayerSnapshot {
            subtitle_tracks: vec![
                subtitle_track_with_codec(10, "subrip"),
                subtitle_track_with_codec(11, "ssa"),
                subtitle_track(12, true, Some("/tmp/secondary.srt")),
                subtitle_track_with_codec(13, "hdmv_pgs_subtitle"),
            ],
            active_subtitle_track: Some(10),
            ..PlayerSnapshot::default()
        };

        assert_eq!(active_secondary_export_subtitle(&snapshot), None);
        assert!(!burn_secondary_subtitle_toggle_enabled(
            ExportFormat::EncodeMp4,
            &snapshot
        ));

        snapshot.active_secondary_subtitle_track = Some(11);
        assert_eq!(
            active_secondary_export_subtitle(&snapshot),
            Some(ActiveExportSubtitle::Embedded {
                stream_ordinal: 1,
                format: EmbeddedSubtitleFormat::Ass,
            })
        );
        snapshot.active_secondary_subtitle_track = Some(12);
        assert_eq!(
            active_secondary_export_subtitle(&snapshot),
            Some(ActiveExportSubtitle::External(PathBuf::from(
                "/tmp/secondary.srt"
            )))
        );
        assert!(burn_secondary_subtitle_toggle_enabled(
            ExportFormat::EncodeMp4,
            &snapshot
        ));
        assert!(burn_secondary_subtitle_toggle_enabled(
            ExportFormat::WebP,
            &snapshot
        ));
        for format in [ExportFormat::CopyVideo, ExportFormat::AudioOnly] {
            assert!(!burn_secondary_subtitle_toggle_enabled(format, &snapshot));
        }

        // The secondary track is ignored when it duplicates the primary or is
        // a non-extractable bitmap track.
        snapshot.active_secondary_subtitle_track = Some(10);
        assert_eq!(active_secondary_export_subtitle(&snapshot), None);
        snapshot.active_secondary_subtitle_track = Some(13);
        assert_eq!(active_secondary_export_subtitle(&snapshot), None);
        assert!(!burn_secondary_subtitle_toggle_enabled(
            ExportFormat::EncodeMp4,
            &snapshot
        ));

        snapshot.active_secondary_subtitle_track = Some(12);
        snapshot.active_subtitle_track = None;
        assert!(active_secondary_export_subtitle(&snapshot).is_some());
        assert!(!burn_secondary_subtitle_toggle_enabled(
            ExportFormat::EncodeMp4,
            &snapshot
        ));
    }

    #[test]
    fn active_crop_and_rotation_derive_numeric_export_filters() {
        let mut snapshot = PlayerSnapshot::default();
        assert!(!active_export_geometry(&snapshot));
        assert_eq!(active_crop_geometry(&snapshot), None);

        snapshot.video_crop = VideoCropMode::Custom {
            w: 320,
            h: 180,
            x: 10,
            y: 20,
        };
        assert_eq!(
            active_crop_geometry(&snapshot),
            Some("320:180:10:20".to_string())
        );
        assert!(active_export_geometry(&snapshot));
        assert!(crop_rotation_toggle_enabled(
            ExportFormat::EncodeMp4,
            &snapshot
        ));
        assert!(!crop_rotation_toggle_enabled(
            ExportFormat::CopyVideo,
            &snapshot
        ));

        snapshot.stats.video_width = 640;
        snapshot.stats.video_height = 360;
        snapshot.video_crop = VideoCropMode::Ratio43;
        assert_eq!(
            active_crop_geometry(&snapshot),
            Some("480:360:80:0".to_string())
        );
        snapshot.video_crop = VideoCropMode::Ratio235;
        assert_eq!(
            active_crop_geometry(&snapshot),
            Some("640:272:0:44".to_string())
        );
        snapshot.video_crop = VideoCropMode::AutoDetect;
        assert_eq!(active_crop_geometry(&snapshot), None);
        assert!(!active_export_geometry(&snapshot));
        assert!(active_crop_unresolved(&snapshot));
        assert!(!crop_rotation_toggle_enabled(
            ExportFormat::EncodeMp4,
            &snapshot
        ));
        assert_eq!(
            crop_rotation_hint_key(ExportFormat::EncodeMp4, &snapshot),
            Some(Key::ExportCropUnresolvedNoRotation)
        );
        snapshot.video_transform.rotation = VideoRotation::Deg90;
        assert!(active_export_geometry(&snapshot));
        assert!(crop_rotation_toggle_enabled(
            ExportFormat::EncodeMp4,
            &snapshot
        ));
        assert_eq!(
            crop_rotation_hint_key(ExportFormat::EncodeMp4, &snapshot),
            Some(Key::ExportCropUnresolvedRotationOnly)
        );
        assert_eq!(
            crop_rotation_hint_key(ExportFormat::CopyVideo, &snapshot),
            None
        );

        snapshot.video_transform.rotation = VideoRotation::Deg0;
        snapshot.video_crop = VideoCropMode::Ratio169;
        snapshot.stats.video_width = 0;
        snapshot.stats.video_height = 0;
        assert_eq!(active_crop_geometry(&snapshot), None);
        assert!(!active_export_geometry(&snapshot));
        assert!(!crop_rotation_toggle_enabled(
            ExportFormat::EncodeMp4,
            &snapshot
        ));
        assert_eq!(
            crop_rotation_hint_key(ExportFormat::EncodeMp4, &snapshot),
            Some(Key::ExportCropUnresolvedNoRotation)
        );
        snapshot.video_transform.rotation = VideoRotation::Deg270;
        assert!(active_export_geometry(&snapshot));
        assert!(crop_rotation_toggle_enabled(
            ExportFormat::EncodeMp4,
            &snapshot
        ));
        assert_eq!(
            crop_rotation_hint_key(ExportFormat::EncodeMp4, &snapshot),
            Some(Key::ExportCropUnresolvedRotationOnly)
        );

        snapshot.video_crop = VideoCropMode::Off;
        snapshot.video_transform.rotation = VideoRotation::Deg90;
        assert!(active_export_geometry(&snapshot));
        assert!(!active_crop_unresolved(&snapshot));
        assert_eq!(
            crop_rotation_hint_key(ExportFormat::EncodeMp4, &snapshot),
            None
        );
        assert!(crop_rotation_toggle_enabled(ExportFormat::WebP, &snapshot));
        assert!(!crop_rotation_toggle_enabled(
            ExportFormat::AudioOnly,
            &snapshot
        ));
    }
}
