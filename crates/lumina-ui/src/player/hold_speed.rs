//! Hold-Space temporary fast-forward state and top-center speed pill.

use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Context, FontWeight, IntoElement, KeyUpEvent, ParentElement, Styled, Window, div,
    px, rgba,
};

use lumina_core::{ControllerEvent, PlaybackStatus, format_speed};

use super::*;
use crate::theme::UiPalette;

/// Time Space must be held before temporary speed engages.
pub(super) const HOLD_SPACE_THRESHOLD: Duration = Duration::from_millis(280);
const HOLD_PILL_TOP: f32 = 58.0;
const HOLD_PILL_TOP_WITH_OSD: f32 = 104.0;

/// Only reserve Space for hold-to-speed when the active keymap really binds
/// `play_pause` to Space (honoring defaults and invalid-chord fallbacks).
pub(super) fn play_pause_uses_space(config: &lumina_core::Config) -> bool {
    crate::keymap::chord_for(config, "play_pause", "space").eq_ignore_ascii_case("space")
}

fn hold_pill_top(osd_visible: bool) -> f32 {
    if osd_visible {
        HOLD_PILL_TOP_WITH_OSD
    } else {
        HOLD_PILL_TOP
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum HoldRelease {
    Toggle,
    RestoreSpeed(f64),
}

#[derive(Debug, Default)]
pub(crate) struct HoldSpaceState {
    pending_since: Option<Instant>,
    boosted: bool,
    prior_speed: Option<f64>,
    active_speed: Option<f64>,
}

impl HoldSpaceState {
    pub(super) fn on_key_down(&mut self, now: Instant) {
        if self.pending_since.is_none() && !self.boosted {
            self.pending_since = Some(now);
        }
    }

    pub(super) fn should_activate(&self, now: Instant, threshold: Duration) -> bool {
        !self.boosted
            && self
                .pending_since
                .is_some_and(|start| now.duration_since(start) >= threshold)
    }

    pub(super) fn mark_boosted(&mut self, prior_speed: f64, active_speed: f64) {
        self.boosted = true;
        self.prior_speed = Some(prior_speed);
        self.active_speed = Some(active_speed);
    }

    pub(super) fn on_key_up(&mut self) -> Option<HoldRelease> {
        let boosted = std::mem::take(&mut self.boosted);
        let prior = self.prior_speed.take();
        let had_pending = self.pending_since.take().is_some();
        self.active_speed = None;
        if boosted {
            prior.map(HoldRelease::RestoreSpeed)
        } else if had_pending {
            Some(HoldRelease::Toggle)
        } else {
            None
        }
    }

    pub(super) fn is_boosted(&self) -> bool {
        self.boosted
    }

    pub(super) fn is_pending(&self) -> bool {
        self.pending_since.is_some()
    }

    pub(super) fn active_speed(&self) -> Option<f64> {
        self.active_speed
    }

    /// Cancel a pending/active hold. Returns the prior speed when the boost was
    /// active so the caller can restore it.
    pub(super) fn cancel(&mut self) -> Option<f64> {
        let boosted = std::mem::replace(&mut self.boosted, false);
        let prior = self.prior_speed.take();
        self.pending_since = None;
        self.active_speed = None;
        if boosted { prior } else { None }
    }
}

pub(super) fn hold_pill_label(speed: f64) -> String {
    format!("{} >>", format_speed(speed))
}

impl PlayerView {
    pub(super) fn handle_hold_space_key_down(
        &mut self,
        keystroke: &gpui::Keystroke,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> bool {
        if keystroke.key != "space" || keystroke.modifiers.modified() {
            return false;
        }
        if !self.controller.config().hold_space_2x
            || !play_pause_uses_space(self.controller.config())
        {
            return false;
        }
        if self.modal.is_some() || !self.focus_handle.is_focused(window) {
            return false;
        }
        self.hold_space.on_key_down(Instant::now());
        true
    }

    pub(super) fn handle_hold_space_key_up(&mut self, event: &KeyUpEvent, cx: &mut Context<Self>) {
        if event.keystroke.key != "space" {
            return;
        }
        let Some(release) = self.hold_space.on_key_up() else {
            return;
        };
        match release {
            HoldRelease::Toggle => self.action_toggle_playback(cx),
            HoldRelease::RestoreSpeed(prior) => {
                self.apply_speed_silently(prior, cx);
                cx.notify();
            }
        }
    }

    fn apply_speed_silently(&mut self, speed: f64, cx: &mut Context<Self>) {
        let events: Vec<ControllerEvent> = self
            .controller
            .set_speed(speed)
            .into_iter()
            .filter(|event| !matches!(event, ControllerEvent::Osd(_)))
            .collect();
        self.apply_and_notify(events, cx);
    }

    pub(super) fn tick_hold_space(
        &mut self,
        now: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let modal_open = self.modal.is_some();
        let focused = self.focus_handle.is_focused(window);
        let playing = self.controller.snapshot().status == PlaybackStatus::Playing;
        let config = self.controller.config();
        if modal_open || !focused || !config.hold_space_2x || !play_pause_uses_space(config) {
            if let Some(prior) = self.hold_space.cancel() {
                self.apply_speed_silently(prior, cx);
                cx.notify();
                return true;
            }
            return false;
        }
        if self.hold_space.is_boosted() {
            if !playing && let Some(prior) = self.hold_space.cancel() {
                self.apply_speed_silently(prior, cx);
                cx.notify();
                return true;
            }
            return false;
        }
        if self.hold_space.is_pending()
            && self.hold_space.should_activate(now, HOLD_SPACE_THRESHOLD)
            && playing
        {
            let snapshot = self.controller.snapshot();
            let prior = snapshot.speed;
            let requested = lumina_core::clamp_hold_speed(self.controller.config().hold_speed);
            let target = crate::capabilities::clamp_speed_for_capabilities(
                &snapshot.capabilities,
                requested,
            );
            self.hold_space.mark_boosted(prior, target);
            self.apply_speed_silently(target, cx);
            cx.notify();
            return true;
        }
        false
    }

    pub(super) fn render_hold_speed_pill(&self, palette: UiPalette) -> Option<AnyElement> {
        if !self.hold_space.is_boosted() {
            return None;
        }
        let speed = self.hold_space.active_speed()?;
        let label = hold_pill_label(speed);
        Some(
            div()
                .id("hold-speed-pill")
                .absolute()
                .top(px(hold_pill_top(self.osd.message().is_some())))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.))
                        .px(px(12.))
                        .py(px(5.))
                        .rounded_full()
                        .bg(palette.osd_bg)
                        .border_1()
                        .border_color(palette.accent_border)
                        .shadow_lg()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgba(0xffffffff))
                        .child(label),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_tap_toggles_and_long_hold_restores_prior_speed() {
        let start = Instant::now();
        let mut state = HoldSpaceState::default();
        state.on_key_down(start);
        assert!(!state.should_activate(start + Duration::from_millis(100), HOLD_SPACE_THRESHOLD));
        assert_eq!(state.on_key_up(), Some(HoldRelease::Toggle));

        let mut state = HoldSpaceState::default();
        state.on_key_down(start);
        assert!(state.should_activate(start + Duration::from_millis(280), HOLD_SPACE_THRESHOLD));
        state.mark_boosted(1.25, 2.0);
        assert!(state.is_boosted());
        assert_eq!(state.active_speed(), Some(2.0));
        // Repeated key-down events while active must not overwrite the prior speed.
        state.on_key_down(start + Duration::from_millis(300));
        assert_eq!(state.on_key_up(), Some(HoldRelease::RestoreSpeed(1.25)));
        assert_eq!(state.on_key_up(), None);
    }

    #[test]
    fn hold_pill_label_is_compact() {
        assert_eq!(hold_pill_label(2.0), "2.0x >>");
        assert_eq!(hold_pill_label(1.25), "1.25x >>");
    }

    #[test]
    fn hold_space_only_intercepts_when_play_pause_is_bound_to_space() {
        let mut config = lumina_core::Config::default();
        assert!(play_pause_uses_space(&config));

        config.keybindings.insert("play_pause".into(), "k".into());
        assert!(!play_pause_uses_space(&config));

        config
            .keybindings
            .insert("play_pause".into(), "space".into());
        assert!(play_pause_uses_space(&config));

        // Invalid custom chords fall back to the active keymap's default.
        config
            .keybindings
            .insert("play_pause".into(), "secondary-not-bound".into());
        assert!(play_pause_uses_space(&config));
    }

    #[test]
    fn hold_pill_moves_below_visible_osd() {
        assert!(hold_pill_top(true) > hold_pill_top(false));
        assert!(hold_pill_top(true) - hold_pill_top(false) >= 30.0);
    }
}
