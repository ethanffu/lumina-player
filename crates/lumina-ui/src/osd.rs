//! Lightweight translucent OSD feedback toast (volume, seek, speed, tracks,
//! resume notice, errors).

use std::time::{Duration, Instant};

use gpui::{IntoElement, ParentElement, Styled, div, px};

use crate::theme::UiPalette;

/// How long an OSD message stays visible.
pub const OSD_DURATION: Duration = Duration::from_millis(1700);

/// Transient OSD state owned by the player view.
#[derive(Debug, Clone)]
pub struct OsdState {
    message: Option<String>,
    expires_at: Option<Instant>,
}

impl Default for OsdState {
    fn default() -> Self {
        Self::new()
    }
}

impl OsdState {
    pub fn new() -> Self {
        Self {
            message: None,
            expires_at: None,
        }
    }

    /// Show a message, replacing any previous one and restarting its timer.
    pub fn show(&mut self, message: impl Into<String>, now: Instant) {
        let message = message.into();
        if message.trim().is_empty() {
            return;
        }
        self.message = Some(message);
        self.expires_at = Some(now + OSD_DURATION);
    }

    /// Remove the message once it expired. Returns true when cleared.
    pub fn tick(&mut self, now: Instant) -> bool {
        if let Some(expires_at) = self.expires_at
            && now >= expires_at
            && self.message.is_some()
        {
            self.message = None;
            self.expires_at = None;
            return true;
        }
        false
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    pub fn clear(&mut self) {
        self.message = None;
        self.expires_at = None;
    }
}

/// Render the OSD as a top-center translucent pill above the stage.
pub fn render_osd(message: &str, palette: &UiPalette) -> impl IntoElement {
    div()
        .absolute()
        .top(px(56.))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            div()
                .px(px(16.))
                .py(px(8.))
                .rounded_full()
                .bg(palette.osd_bg)
                .border_1()
                .border_color(palette.accent_border)
                .text_size(px(13.))
                .text_color(gpui::hsla(0.0, 0.0, 1.0, 0.95))
                .font_weight(gpui::FontWeight::MEDIUM)
                .child(message.to_string()),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn osd_shows_and_expires() {
        let start = Instant::now();
        let mut osd = OsdState::new();
        assert!(osd.message().is_none());
        osd.show("Volume 50%", start);
        assert_eq!(osd.message(), Some("Volume 50%"));
        assert!(!osd.tick(start + Duration::from_millis(500)));
        assert_eq!(osd.message(), Some("Volume 50%"));
        assert!(osd.tick(start + OSD_DURATION + Duration::from_millis(1)));
        assert!(osd.message().is_none());
        // Expiring again is a no-op.
        assert!(!osd.tick(start + OSD_DURATION * 3));
    }

    #[test]
    fn new_message_restarts_timer_and_blank_messages_are_ignored() {
        let start = Instant::now();
        let mut osd = OsdState::new();
        osd.show("One", start);
        osd.show("Two", start + Duration::from_secs(1));
        assert!(!osd.tick(start + OSD_DURATION + Duration::from_millis(10)));
        assert_eq!(osd.message(), Some("Two"));
        assert!(osd.tick(start + Duration::from_secs(1) + OSD_DURATION));
        osd.show("   ", start);
        assert!(osd.message().is_none());
    }
}
