//! Welcome screen "Continue Watching" shelf with up to four resume cards.

use gpui::{
    AnyElement, Context, FontWeight, IntoElement, ParentElement, Styled, div, hsla, px, relative,
};

use super::*;
use crate::theme::palette;

impl PlayerView {
    /// Refresh the cached Welcome shelf entries from SQLite.
    pub(crate) fn reload_continue_watching(&mut self) {
        self.continue_watching = self.controller.recent_in_progress(4);
    }

    pub(super) fn render_continue_watching_shelf(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let entries = &self.continue_watching;
        if entries.is_empty() {
            return None;
        }
        let locale = self.locale;
        let palette = palette(cx, &self.controller.config().appearance);
        let cards = entries
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                let source = entry.source();
                let title = if entry.title.trim().is_empty() {
                    source.display_name()
                } else {
                    entry.title.clone()
                };
                let progress = entry.progress().clamp(0.0, 1.0);
                let remaining = (entry.duration_secs - entry.position_secs).max(0.0);
                let remaining_label = locale.fmt(
                    Key::WelcomeRemaining,
                    &[&lumina_core::format_duration(remaining)],
                );
                div()
                    .id(("welcome-resume-card", index))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .w(px(126.))
                    .px(px(10.))
                    .py(px(8.))
                    .rounded_lg()
                    .bg(hsla(0.0, 0.0, 1.0, 0.07))
                    .border_1()
                    .border_color(palette.accent_border)
                    .cursor_pointer()
                    .hover(move |style| style.bg(hsla(0.0, 0.0, 1.0, 0.14)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        let events = this.controller.open_source(source.clone());
                        this.apply_and_show(events, cx);
                    }))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(hsla(0.0, 0.0, 1.0, 0.92))
                            .child(title),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(3.))
                            .rounded_full()
                            .bg(hsla(0.0, 0.0, 1.0, 0.14))
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(progress))
                                    .rounded_full()
                                    .bg(palette.accent_solid),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(10.))
                            .text_color(hsla(0.0, 0.0, 1.0, 0.58))
                            .child(remaining_label),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        Some(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.))
                .pt(px(4.))
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(hsla(0.0, 0.0, 1.0, 0.62))
                        .child(i18n::translate(locale, Key::WelcomeContinueWatching)),
                )
                .child(div().flex().flex_row().gap(px(8.)).children(cards))
                .into_any_element(),
        )
    }
}
