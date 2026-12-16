//! A-B clip / GIF / WebP export modal and contact-sheet generation actions.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use gpui::{AnyElement, Context, StatefulInteractiveElement, Window, div, px, relative};
use gpui_component::input::{Input, InputEvent, InputState};
use lumina_core::{
    CONTACT_SHEET_TIMEOUT_SECS, ContactSheetGrid, EXPORT_TIMEOUT_SECS, ExportFormat, ExportRequest,
    detect_ffmpeg_binary, export_dir, reserve_contact_sheet_file_path, reserve_export_file_path,
    run_contact_sheet_export_reserved, run_ffmpeg_export_reserved_with_progress,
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
    pub exporting: bool,
    pub progress: f32,
    pub cancel: Arc<AtomicBool>,
    pub ffmpeg_binary: Option<PathBuf>,
    pub _subscriptions: Vec<Subscription>,
}

const EXPORT_TIME_PLACEHOLDER: &str = "0.00";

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
    let ffmpeg = modal.ffmpeg_binary.as_ref();
    let detected_line = match ffmpeg {
        Some(path) => locale.fmt(Key::ExportFfmpegDetected, &[&path.display().to_string()]),
        None => i18n::translate(locale, Key::ExportFfmpegNotFound).to_string(),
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
    if modal.exporting || ffmpeg.is_none() {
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
        let ffmpeg_binary =
            detect_ffmpeg_binary(self.controller.config().export.ffmpeg_path.as_deref());
        self.modal = Some(Modal::ExportClip(ExportClipModal {
            input_path: local_path,
            title,
            start_input: start_input.clone(),
            end_input: end_input.clone(),
            format: ExportFormat::CopyVideo,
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
        let (input_path, title, start_text, end_text, format, ffmpeg_binary) =
            match self.modal.as_ref() {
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
        let output = reservation.path().to_path_buf();
        let request = ExportRequest {
            input: input_path,
            output,
            start_secs: start,
            end_secs: end,
            format,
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
            let task_output = output.clone();
            let progress_worker = progress.clone();
            let finished_worker = finished.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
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
}
