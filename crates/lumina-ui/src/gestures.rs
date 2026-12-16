//! Trackpad / mouse gesture math and state for the player stage.
//!
//! Pure, UI-framework-light helpers make deadzone, axis disambiguation and
//! right-button drag thresholds unit-testable without a real window.

use gpui::{ScrollDelta, TouchPhase};

/// Distance a two-finger horizontal swipe must accumulate before seeking.
pub const SWIPE_SEEK_DEADZONE_PX: f32 = 24.0;
/// Seconds of seek per horizontal pixel after the deadzone.
pub const SWIPE_SEEK_SECONDS_PER_PX: f64 = 0.04;
/// Movement in pixels before a right-button press becomes a drag gesture.
pub const RIGHT_DRAG_THRESHOLD_PX: f32 = 10.0;

/// Convert a scroll delta into logical pixels.
pub fn scroll_delta_px(delta: ScrollDelta) -> (f32, f32) {
    match delta {
        ScrollDelta::Pixels(point) => (point.x.as_f32(), point.y.as_f32()),
        ScrollDelta::Lines(point) => (point.x * 40.0, point.y * 40.0),
    }
}

/// True when a scroll gesture is predominantly horizontal.
pub fn is_horizontal_scroll(dx: f32, dy: f32) -> bool {
    dx.abs() >= 1.0 && dx.abs() > dy.abs() * 1.15
}

/// True when a scroll gesture should keep driving vertical volume control.
pub fn is_vertical_scroll(dx: f32, dy: f32) -> bool {
    dy.abs() >= 1.0 && !is_horizontal_scroll(dx, dy)
}

/// Convert Ctrl+scroll vertical pixel delta into a smooth video zoom delta.
pub fn scroll_zoom_delta(dy_px: f32) -> f64 {
    ((dy_px / 40.0) * 0.1).clamp(-0.5, 0.5) as f64
}

/// Convert a pinch gesture delta into a smooth video zoom delta.
pub fn pinch_zoom_delta(delta: f32) -> f64 {
    (delta as f64 * 0.5).clamp(-0.5, 0.5)
}

/// Accumulated horizontal swipe seeking with a deadzone.
#[derive(Debug, Clone, Default)]
pub struct SwipeSeekState {
    accumulated: f32,
    active: bool,
}

impl SwipeSeekState {
    pub fn reset(&mut self) {
        self.accumulated = 0.0;
        self.active = false;
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Feed a horizontal scroll delta. Returns a seek delta in seconds once
    /// the deadzone has been crossed.
    pub fn update(&mut self, dx: f32, phase: TouchPhase) -> Option<f64> {
        if matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled) {
            self.reset();
            return None;
        }
        if !dx.is_finite() {
            return None;
        }
        if !self.active {
            self.accumulated += dx;
            if self.accumulated.abs() < SWIPE_SEEK_DEADZONE_PX {
                return None;
            }
            let sign = self.accumulated.signum();
            self.accumulated -= sign * SWIPE_SEEK_DEADZONE_PX;
            self.active = true;
        } else {
            self.accumulated += dx;
        }
        if self.accumulated.abs() < 0.5 {
            return None;
        }
        let delta_secs = self.accumulated as f64 * SWIPE_SEEK_SECONDS_PER_PX;
        self.accumulated = 0.0;
        (delta_secs.abs() >= 0.01).then_some(delta_secs)
    }
}

/// Active right-button drag axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RightDragMode {
    Seek,
    Brightness,
    Volume,
}

/// Result of a right-button drag update.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RightDragUpdate {
    /// Still below threshold or no button down.
    None,
    /// Gesture exceeded the threshold and is now active.
    Delta {
        mode: RightDragMode,
        dx: f32,
        dy: f32,
    },
}

/// Result of releasing the right button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RightDragEnd {
    /// Never crossed the drag threshold: treat as a normal right-click.
    Click,
    /// Gesture was dragged: suppress the context menu.
    Consumed,
}

/// Tracks a right-button press from mouse-down to mouse-up.
#[derive(Debug, Clone, Default)]
pub struct RightDragState {
    pressed: bool,
    start_x: f32,
    start_y: f32,
    last_x: f32,
    last_y: f32,
    start_left_half: bool,
    mode: Option<RightDragMode>,
}

impl RightDragState {
    /// Begin tracking a right-button press at `(x, y)` inside a stage whose
    /// horizontal extent is `[stage_left, stage_left + stage_width]`.
    pub fn begin(&mut self, x: f32, y: f32, stage_left: f32, stage_width: f32) {
        self.pressed = true;
        self.start_x = x;
        self.start_y = y;
        self.last_x = x;
        self.last_y = y;
        self.start_left_half = x < stage_left + stage_width * 0.5;
        self.mode = None;
    }

    pub fn is_active(&self) -> bool {
        self.mode.is_some()
    }

    pub fn is_pressed(&self) -> bool {
        self.pressed
    }

    pub fn active_mode(&self) -> Option<RightDragMode> {
        self.mode
    }

    /// Process a mouse move while the right button is pressed.
    pub fn update(&mut self, x: f32, y: f32) -> RightDragUpdate {
        if !self.pressed {
            return RightDragUpdate::None;
        }
        if !x.is_finite() || !y.is_finite() {
            return RightDragUpdate::None;
        }
        let total_dx = x - self.start_x;
        let total_dy = y - self.start_y;
        if self.mode.is_none() {
            if total_dx.abs() < RIGHT_DRAG_THRESHOLD_PX && total_dy.abs() < RIGHT_DRAG_THRESHOLD_PX
            {
                self.last_x = x;
                self.last_y = y;
                return RightDragUpdate::None;
            }
            let mode = if total_dx.abs() >= total_dy.abs() {
                RightDragMode::Seek
            } else if self.start_left_half {
                RightDragMode::Brightness
            } else {
                RightDragMode::Volume
            };
            self.mode = Some(mode);
            self.last_x = x;
            self.last_y = y;
            return RightDragUpdate::Delta {
                mode,
                dx: total_dx,
                dy: total_dy,
            };
        }
        let dx = x - self.last_x;
        let dy = y - self.last_y;
        self.last_x = x;
        self.last_y = y;
        let mode = self.mode.expect("checked above");
        if dx == 0.0 && dy == 0.0 {
            RightDragUpdate::None
        } else {
            RightDragUpdate::Delta { mode, dx, dy }
        }
    }

    /// Finish the right-button gesture.
    pub fn end(&mut self) -> RightDragEnd {
        let was_dragged = self.mode.is_some();
        self.pressed = false;
        self.mode = None;
        if was_dragged {
            RightDragEnd::Consumed
        } else {
            RightDragEnd::Click
        }
    }

    pub fn cancel(&mut self) {
        self.pressed = false;
        self.mode = None;
    }

    /// Reset a stale pressed gesture when a mouse-move reports that the right
    /// button is no longer held (e.g. release happened outside the window).
    /// Returns true when stale state was cleared.
    pub fn reset_if_button_released(&mut self, right_button_pressed: bool) -> bool {
        if self.pressed && !right_button_pressed {
            self.cancel();
            true
        } else {
            false
        }
    }
}

/// Seek delta in seconds for a right-drag horizontal delta.
pub fn right_drag_seek_secs(dx_px: f32) -> f64 {
    dx_px as f64 * 0.08
}

/// Brightness adjustment for a left-half vertical right-drag (drag up = brighter).
pub fn right_drag_brightness_delta(dy_px: f32) -> f64 {
    (-dy_px as f64 * 0.25).clamp(-12.0, 12.0)
}

/// Volume percentage delta for a right-half vertical right-drag (up = louder).
pub fn right_drag_volume_delta(dy_px: f32) -> f64 {
    (-dy_px as f64 * 0.25).clamp(-15.0, 15.0)
}

/// Combined stage gesture state held by [`crate::player::PlayerView`].
#[derive(Debug, Clone, Default)]
pub struct StageGestures {
    pub swipe: SwipeSeekState,
    pub right_drag: RightDragState,
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px};

    #[test]
    fn scroll_axis_classification_preserves_vertical_volume() {
        assert!(is_horizontal_scroll(40.0, 5.0));
        assert!(!is_horizontal_scroll(5.0, 40.0));
        assert!(!is_horizontal_scroll(30.0, 30.0));
        assert!(is_vertical_scroll(5.0, 40.0));
        assert!(is_vertical_scroll(30.0, 30.0));
        assert!(!is_vertical_scroll(40.0, 5.0));
        let (dx, dy) = scroll_delta_px(ScrollDelta::Pixels(point(px(3.0), px(-2.0))));
        assert_eq!((dx, dy), (3.0, -2.0));
        let (dx, dy) = scroll_delta_px(ScrollDelta::Lines(point(1.0, -1.0)));
        assert_eq!((dx, dy), (40.0, -40.0));
    }

    #[test]
    fn swipe_seek_applies_deadzone_and_accumulates_delta() {
        let mut swipe = SwipeSeekState::default();
        assert_eq!(swipe.update(10.0, TouchPhase::Moved), None);
        assert_eq!(swipe.update(10.0, TouchPhase::Moved), None);
        assert!(!swipe.is_active());
        // Crossing the 24 px deadzone emits only the movement past it.
        let first = swipe.update(8.0, TouchPhase::Moved).expect("seek delta");
        assert!(swipe.is_active());
        assert!((first - 4.0 * SWIPE_SEEK_SECONDS_PER_PX).abs() < 1e-6);
        let second = swipe.update(-10.0, TouchPhase::Moved).expect("seek delta");
        assert!((second - (-10.0 * SWIPE_SEEK_SECONDS_PER_PX)).abs() < 1e-6);
        // Ending the gesture resets state for the next swipe.
        assert_eq!(swipe.update(0.0, TouchPhase::Ended), None);
        assert!(!swipe.is_active());
        assert_eq!(swipe.update(5.0, TouchPhase::Moved), None);
        // A cancelled gesture resets identically.
        let _ = swipe.update(40.0, TouchPhase::Moved).expect("seek delta");
        assert!(swipe.is_active());
        assert_eq!(swipe.update(0.0, TouchPhase::Cancelled), None);
        assert!(!swipe.is_active());
        assert_eq!(swipe.update(5.0, TouchPhase::Moved), None);
    }

    #[test]
    fn ctrl_scroll_and_pinch_zoom_math_is_smooth_and_clamped() {
        assert!((scroll_zoom_delta(40.0) - 0.1).abs() < 1e-6);
        assert!((scroll_zoom_delta(-80.0) + 0.2).abs() < 1e-6);
        assert_eq!(scroll_zoom_delta(10_000.0), 0.5);
        assert_eq!(scroll_zoom_delta(-10_000.0), -0.5);
        assert!((pinch_zoom_delta(0.2) - 0.1).abs() < 1e-6);
        assert_eq!(pinch_zoom_delta(5.0), 0.5);
    }

    #[test]
    fn right_drag_threshold_preserves_context_click() {
        let mut drag = RightDragState::default();
        drag.begin(100.0, 100.0, 0.0, 400.0);
        assert_eq!(drag.update(104.0, 103.0), RightDragUpdate::None);
        assert!(!drag.is_active());
        assert_eq!(drag.end(), RightDragEnd::Click);

        drag.begin(100.0, 100.0, 0.0, 400.0);
        let update = drag.update(105.0, 100.0);
        assert_eq!(update, RightDragUpdate::None);
        assert_eq!(drag.end(), RightDragEnd::Click);
    }

    #[test]
    fn right_drag_disambiguates_half_and_axis_and_locks_mode() {
        // Left half vertical -> brightness.
        let mut drag = RightDragState::default();
        drag.begin(80.0, 100.0, 0.0, 400.0);
        let RightDragUpdate::Delta { mode, dy, .. } = drag.update(82.0, 120.0) else {
            panic!("expected active drag");
        };
        assert_eq!(mode, RightDragMode::Brightness);
        assert_eq!(dy, 20.0);
        // Crossing into the right half keeps the locked mode.
        let RightDragUpdate::Delta { mode, dx, .. } = drag.update(320.0, 125.0) else {
            panic!("expected continuation");
        };
        assert_eq!(mode, RightDragMode::Brightness);
        assert_eq!(dx, 238.0);
        assert_eq!(drag.end(), RightDragEnd::Consumed);

        // Right half vertical -> volume.
        drag.begin(300.0, 100.0, 0.0, 400.0);
        let RightDragUpdate::Delta { mode, .. } = drag.update(302.0, 90.0) else {
            panic!("expected volume drag");
        };
        assert_eq!(mode, RightDragMode::Volume);
        drag.cancel();

        // Horizontal dominates in either half -> seek.
        drag.begin(300.0, 100.0, 0.0, 400.0);
        let RightDragUpdate::Delta { mode, .. } = drag.update(330.0, 106.0) else {
            panic!("expected seek drag");
        };
        assert_eq!(mode, RightDragMode::Seek);
        assert!(right_drag_seek_secs(10.0) > 0.0);
        assert!(right_drag_brightness_delta(-20.0) > 0.0);
        assert!(right_drag_volume_delta(-20.0) > 0.0);
        assert!(right_drag_brightness_delta(-1000.0) <= 12.0);
        assert!(right_drag_volume_delta(-1000.0) <= 15.0);
    }

    #[test]
    fn right_drag_resets_when_button_release_is_lost() {
        let mut drag = RightDragState::default();
        drag.begin(100.0, 100.0, 0.0, 400.0);
        let RightDragUpdate::Delta { mode, .. } = drag.update(130.0, 100.0) else {
            panic!("expected active drag");
        };
        assert_eq!(mode, RightDragMode::Seek);
        // While the right button is still held the gesture stays alive.
        assert!(!drag.reset_if_button_released(true));
        assert!(drag.is_pressed());
        assert!(drag.is_active());
        // A move arriving after an out-of-window release reports no right
        // button and clears the stale gesture.
        assert!(drag.reset_if_button_released(false));
        assert!(!drag.is_pressed());
        assert!(!drag.is_active());
        assert!(!drag.reset_if_button_released(false));
        assert_eq!(drag.update(200.0, 100.0), RightDragUpdate::None);
    }
}
