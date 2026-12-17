//! Local danmaku overlay: sidecar loading, deterministic layout caching and
//! lightweight GPUI text rendering.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Context, FontWeight, IntoElement, ParentElement, Styled, Window, div, px, rgba,
};
use lumina_core::{
    DanmakuComment, DanmakuConfig, DanmakuLayout, DanmakuVisual, MediaSource, PlaybackStatus,
    discover_sidecar_danmaku, load_danmaku_file,
};

use crate::i18n::{self, Key};
use crate::player::PlayerView;

/// Dark outline color behind danmaku text, scaled by overlay opacity.
fn danmaku_outline_alpha(opacity: f32) -> u32 {
    if !opacity.is_finite() {
        return 0;
    }
    ((opacity.clamp(0.2, 1.0) * 0.72) * 255.0).round() as u32
}

fn danmaku_outline_color(opacity: f32) -> gpui::Rgba {
    rgba(danmaku_outline_alpha(opacity))
}

fn danmaku_load_result_is_current(
    current_token: u64,
    expected_token: u64,
    current_key: Option<&str>,
    expected_key: &str,
) -> bool {
    current_token == expected_token && current_key == Some(expected_key)
}

#[derive(Debug, Clone, PartialEq)]
struct LayoutKey {
    width_bits: u32,
    height_bits: u32,
    config: DanmakuConfig,
    revision: u64,
}

/// Per-player danmaku source and cached layout state.
pub(crate) struct DanmakuOverlayState {
    pub comments: Vec<DanmakuComment>,
    pub source_path: Option<PathBuf>,
    media_source: Option<MediaSource>,
    media_key: Option<String>,
    auto_attempted_key: Option<String>,
    manual: bool,
    layout: Option<DanmakuLayout>,
    layout_key: Option<LayoutKey>,
    revision: u64,
    last_repaint: Instant,
}

impl Default for DanmakuOverlayState {
    fn default() -> Self {
        Self::new()
    }
}

impl DanmakuOverlayState {
    pub fn new() -> Self {
        Self {
            comments: Vec::new(),
            source_path: None,
            media_source: None,
            media_key: None,
            auto_attempted_key: None,
            manual: false,
            layout: None,
            layout_key: None,
            revision: 0,
            last_repaint: Instant::now(),
        }
    }

    fn invalidate_layout(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.layout = None;
        self.layout_key = None;
    }

    fn clear_comments(&mut self) {
        self.comments.clear();
        self.source_path = None;
        self.manual = false;
        self.invalidate_layout();
    }

    pub fn clear(&mut self) {
        self.clear_comments();
        self.media_source = None;
    }

    /// A failed manual load that targeted a different source must not leave the
    /// previous source's comments/layout over the new media.
    fn apply_manual_load_failure(&mut self, source_changed: bool) {
        if source_changed {
            self.clear_comments();
        }
    }

    pub fn set_comments(
        &mut self,
        comments: Vec<DanmakuComment>,
        source_path: Option<PathBuf>,
        media_key: Option<String>,
        manual: bool,
    ) {
        self.comments = comments;
        self.source_path = source_path;
        self.media_key = media_key;
        self.manual = manual;
        self.invalidate_layout();
    }

    fn sync_layout(&mut self, config: &DanmakuConfig, width: f32, height: f32) {
        if self.comments.is_empty() || width <= 0.0 || height <= 0.0 {
            self.layout = None;
            self.layout_key = None;
            return;
        }
        let key = LayoutKey {
            width_bits: width.to_bits(),
            height_bits: height.to_bits(),
            config: config.clone(),
            revision: self.revision,
        };
        if self.layout_key.as_ref() != Some(&key) {
            self.layout = Some(DanmakuLayout::build(&self.comments, config, width, height));
            self.layout_key = Some(key);
        }
    }

    fn visible_at(&self, position_secs: f64) -> Vec<DanmakuVisual> {
        self.layout
            .as_ref()
            .map(|layout| layout.visible_at(position_secs))
            .unwrap_or_default()
    }
}

/// Bind the overlay to a manual danmaku target source. Switching to a different
/// source key clears stale comments/layout and bumps the load token before the
/// async read starts so late old-source results are rejected.
fn prepare_manual_danmaku_load(
    state: &mut DanmakuOverlayState,
    load_token: &mut u64,
    source: MediaSource,
    key: String,
) -> bool {
    let source_changed = state.media_key.as_deref() != Some(key.as_str());
    if source_changed {
        state.clear();
        *load_token = load_token.wrapping_add(1);
    }
    state.media_source = Some(source);
    state.media_key = Some(key.clone());
    state.auto_attempted_key = Some(key);
    source_changed
}

impl PlayerView {
    /// Refresh the cached layout before rendering (no-op when disabled).
    pub(crate) fn sync_danmaku_overlay(&mut self, window: &Window) {
        let config = self.controller.config().danmaku.clone();
        let snapshot = self.controller.snapshot();
        if !config.enabled || !snapshot.has_video || snapshot.source.is_none() {
            return;
        }
        let viewport = window.viewport_size();
        let mut width = viewport.width.as_f32().max(0.0);
        if self.sidebar_visible {
            width = (width - crate::sidebar::sidebar_width().as_f32()).max(0.0);
        }
        let height = viewport.height.as_f32().max(0.0);
        self.danmaku.sync_layout(&config, width, height);
    }

    /// Render visible danmaku as absolutely positioned GPUI text elements.
    pub(crate) fn render_danmaku_overlay(&self) -> Option<AnyElement> {
        let config = &self.controller.config().danmaku;
        if !config.enabled {
            return None;
        }
        let snapshot = self.controller.snapshot();
        if !snapshot.has_video || snapshot.source.is_none() {
            return None;
        }
        let visuals = self.danmaku.visible_at(snapshot.position);
        if visuals.is_empty() {
            return None;
        }
        let children = visuals
            .into_iter()
            .map(|visual| {
                let opacity = visual.opacity.clamp(0.2, 1.0);
                let alpha = (opacity * 255.0).round() as u32;
                let color = rgba(((visual.color & 0xFF_FFFF) << 8) | alpha);
                let shadow = danmaku_outline_color(opacity);
                let mut comment = div()
                    .absolute()
                    .left(px(visual.x))
                    .top(px(visual.y))
                    .whitespace_nowrap()
                    .text_size(px(visual.font_size))
                    .font_weight(FontWeight::SEMIBOLD);
                // Subtle 1px dark outline behind light comments so they stay
                // legible over bright scenes; opacity follows the overlay.
                for (dx, dy) in [
                    (-1.0, 0.0),
                    (1.0, 0.0),
                    (0.0, -1.0),
                    (0.0, 1.0),
                    (-1.0, -1.0),
                    (1.0, -1.0),
                    (-1.0, 1.0),
                    (1.0, 1.0),
                ] {
                    comment = comment.child(
                        div()
                            .absolute()
                            .left(px(dx))
                            .top(px(dy))
                            .whitespace_nowrap()
                            .text_size(px(visual.font_size))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(shadow)
                            .child(visual.text.clone()),
                    );
                }
                comment
                    .child(
                        div()
                            .relative()
                            .whitespace_nowrap()
                            .text_size(px(visual.font_size))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(color)
                            .child(visual.text),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .overflow_hidden()
                .children(children)
                .into_any_element(),
        )
    }

    /// Source-change / sidecar discovery + repaint pacing for the overlay.
    /// Returns true when the UI should schedule a danmaku animation frame.
    pub(crate) fn pump_danmaku(&mut self, cx: &mut Context<Self>) -> bool {
        let (enabled, auto_discover) = {
            let config = &self.controller.config().danmaku;
            (config.enabled, config.auto_discover)
        };
        if !enabled {
            return false;
        }
        let source_changed = {
            let snapshot = self.controller.snapshot();
            snapshot.source.as_ref() != self.danmaku.media_source.as_ref()
        };
        if source_changed {
            let (source, key) = {
                let snapshot = self.controller.snapshot();
                (
                    snapshot.source.clone(),
                    snapshot.source.as_ref().map(MediaSource::storage_uri),
                )
            };
            self.danmaku_load_token = self.danmaku_load_token.wrapping_add(1);
            self.danmaku.clear();
            self.danmaku.media_source = source.clone();
            self.danmaku.media_key = key.clone();
            self.danmaku.auto_attempted_key = None;
            if auto_discover
                && let (Some(key), Some(source)) = (&key, &source)
                && let Some(local) = source.local_path()
            {
                self.danmaku.auto_attempted_key = Some(key.clone());
                if let Some(sidecar) = discover_sidecar_danmaku(local) {
                    self.spawn_danmaku_load(sidecar, key.clone(), false, false, cx);
                }
            }
        } else if auto_discover && !self.danmaku.manual {
            let local_path = self
                .controller
                .snapshot()
                .source
                .as_ref()
                .and_then(MediaSource::local_path)
                .map(PathBuf::from);
            let key = self.danmaku.media_key.clone();
            if let (Some(key), Some(local)) = (key, local_path)
                && self.danmaku.auto_attempted_key.as_deref() != Some(key.as_str())
            {
                self.danmaku.auto_attempted_key = Some(key.clone());
                if let Some(sidecar) = discover_sidecar_danmaku(&local) {
                    self.spawn_danmaku_load(sidecar, key, false, false, cx);
                }
            }
        }

        let (playing, has_video) = {
            let snapshot = self.controller.snapshot();
            (
                snapshot.status == PlaybackStatus::Playing,
                snapshot.has_video,
            )
        };
        if !playing || !has_video || self.danmaku.comments.is_empty() {
            return false;
        }
        let layout_active = match &self.danmaku.layout {
            Some(layout) => !layout.is_empty(),
            None => true,
        };
        if !layout_active {
            return false;
        }
        let now = Instant::now();
        if now.duration_since(self.danmaku.last_repaint) >= Duration::from_millis(16) {
            self.danmaku.last_repaint = now;
            true
        } else {
            false
        }
    }

    fn spawn_danmaku_load(
        &mut self,
        path: PathBuf,
        media_key: String,
        manual: bool,
        source_changed: bool,
        cx: &mut Context<Self>,
    ) {
        let load_token = self.danmaku_load_token.wrapping_add(1);
        self.danmaku_load_token = load_token;
        let expected_key = media_key.clone();
        cx.spawn(async move |this, cx| {
            let load_path = path.clone();
            let result = cx
                .background_executor()
                .spawn(async move { load_danmaku_file(&load_path) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let current_key = this
                    .controller
                    .snapshot()
                    .source
                    .as_ref()
                    .map(MediaSource::storage_uri);
                if !danmaku_load_result_is_current(
                    this.danmaku_load_token,
                    load_token,
                    current_key.as_deref(),
                    expected_key.as_str(),
                ) {
                    return;
                }
                match result {
                    Ok(comments) => {
                        let count = comments.len();
                        this.danmaku
                            .set_comments(comments, Some(path), Some(media_key), manual);
                        let message = this.locale.fmt(Key::DanmakuLoaded, &[&count.to_string()]);
                        this.osd.show(message, Instant::now());
                    }
                    Err(err) => {
                        this.danmaku.apply_manual_load_failure(source_changed);
                        let message = this.locale.fmt(Key::DanmakuLoadFailed, &[&err]);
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

    /// Load a specific local danmaku file (picker or drag-and-drop).
    pub(crate) fn load_danmaku_from_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let snapshot_source = self.controller.snapshot().source.clone();
        let Some(source) = snapshot_source else {
            self.osd.show(
                i18n::translate(self.locale, Key::OpenMediaBeforeDanmaku),
                Instant::now(),
            );
            self.controls_visible = true;
            self.last_mouse_activity = Instant::now();
            cx.notify();
            return;
        };
        if !self.controller.config().danmaku.enabled {
            let events = self.controller.set_danmaku_enabled(true);
            let _ = self.apply_controller_events(events, cx);
        }
        let key = source.storage_uri();
        let source_changed = prepare_manual_danmaku_load(
            &mut self.danmaku,
            &mut self.danmaku_load_token,
            source,
            key.clone(),
        );
        self.spawn_danmaku_load(path, key, true, source_changed, cx);
    }

    pub(crate) fn load_danmaku_dialog(&mut self, cx: &mut Context<Self>) {
        if self.controller.snapshot().source.is_none() {
            self.osd.show(
                i18n::translate(self.locale, Key::OpenMediaBeforeDanmaku),
                Instant::now(),
            );
            self.controls_visible = true;
            self.last_mouse_activity = Instant::now();
            cx.notify();
            return;
        }
        let labels = i18n::dialog_labels(self.locale);
        cx.spawn(async move |this, cx| {
            let Some(path) = lumina_platform::dialog::pick_danmaku_file(&labels).await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.load_danmaku_from_path(path, cx);
            });
        })
        .detach();
    }

    /// React to settings-panel changes: retry sidecar discovery and drop the
    /// cached layout when the overlay is disabled.
    pub(crate) fn refresh_danmaku_after_settings(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if enabled {
            if self.danmaku.comments.is_empty() {
                self.danmaku.auto_attempted_key = None;
            }
            let _ = self.pump_danmaku(cx);
        } else {
            self.danmaku.invalidate_layout();
        }
        cx.notify();
    }

    pub(crate) fn action_toggle_danmaku(&mut self, cx: &mut Context<Self>) {
        let enabled = !self.controller.config().danmaku.enabled;
        let events = self.controller.set_danmaku_enabled(enabled);
        self.apply_and_show(events, cx);
        if enabled {
            if self.danmaku.comments.is_empty() {
                self.danmaku.auto_attempted_key = None;
            }
            let _ = self.pump_danmaku(cx);
        } else {
            self.danmaku.invalidate_layout();
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn danmaku_outline_alpha_scales_with_opacity() {
        let low = danmaku_outline_alpha(0.2);
        let mid = danmaku_outline_alpha(0.5);
        let high = danmaku_outline_alpha(1.0);
        assert!(low > 0 && low < mid && mid < high);
        assert_eq!(high, 184);
        assert_eq!(danmaku_outline_alpha(0.0), low);
        assert_eq!(danmaku_outline_alpha(2.0), high);
        assert_eq!(danmaku_outline_alpha(f32::NAN), 0);
        assert!(danmaku_outline_color(0.5).a > 0.0);
    }

    #[test]
    fn stale_or_old_source_danmaku_loads_are_rejected() {
        assert!(danmaku_load_result_is_current(
            2,
            2,
            Some("file:///a.mp4"),
            "file:///a.mp4"
        ));
        assert!(!danmaku_load_result_is_current(
            1,
            2,
            Some("file:///a.mp4"),
            "file:///a.mp4"
        ));
        assert!(!danmaku_load_result_is_current(
            2,
            2,
            Some("file:///b.mp4"),
            "file:///a.mp4"
        ));
        assert!(!danmaku_load_result_is_current(2, 2, None, "file:///a.mp4"));
    }

    fn comment(text: &str) -> DanmakuComment {
        DanmakuComment {
            time_secs: 1.0,
            mode: Default::default(),
            font_size: 25.0,
            color: 0xFF_FFFF,
            text: text.into(),
        }
    }

    #[test]
    fn manual_danmaku_source_change_clears_old_state_and_applies_new_comments() {
        let mut state = DanmakuOverlayState::new();
        let source_a = MediaSource::Uri("https://example.com/a.mp4".into());
        let key_a = source_a.storage_uri();
        state.media_source = Some(source_a);
        state.set_comments(
            vec![comment("old")],
            Some(PathBuf::from("/danmaku/a.xml")),
            Some(key_a),
            true,
        );
        state.sync_layout(&DanmakuConfig::default(), 1280.0, 720.0);
        assert!(state.layout.is_some());

        let source_b = MediaSource::Uri("https://example.com/b.mp4".into());
        let key_b = source_b.storage_uri();
        let mut load_token = 7;
        let source_changed = prepare_manual_danmaku_load(
            &mut state,
            &mut load_token,
            source_b.clone(),
            key_b.clone(),
        );
        assert!(source_changed);
        assert_eq!(load_token, 8);
        assert!(state.comments.is_empty());
        assert!(state.layout.is_none());
        assert_eq!(state.media_source, Some(source_b.clone()));
        assert_eq!(state.media_key.as_deref(), Some(key_b.as_str()));

        let new_path = PathBuf::from("/danmaku/b.xml");
        state.set_comments(
            vec![comment("new")],
            Some(new_path.clone()),
            Some(key_b.clone()),
            true,
        );
        assert_eq!(state.comments.len(), 1);
        assert_eq!(state.comments[0].text, "new");
        assert_eq!(state.source_path, Some(new_path));
        assert!(state.manual);
        assert_eq!(state.media_source, Some(source_b));
        assert_eq!(state.media_key.as_deref(), Some(key_b.as_str()));
    }

    #[test]
    fn failed_manual_danmaku_load_for_different_source_clears_comments_and_layout() {
        let mut state = DanmakuOverlayState::new();
        let source_a = MediaSource::Uri("https://example.com/a.mp4".into());
        let key_a = source_a.storage_uri();
        state.media_source = Some(source_a);
        state.set_comments(
            vec![comment("old")],
            Some(PathBuf::from("/danmaku/a.xml")),
            Some(key_a),
            true,
        );
        state.sync_layout(&DanmakuConfig::default(), 1280.0, 720.0);
        assert!(state.layout.is_some());

        let source_b = MediaSource::Uri("https://example.com/b.mp4".into());
        let key_b = source_b.storage_uri();
        let mut load_token = 11;
        let source_changed =
            prepare_manual_danmaku_load(&mut state, &mut load_token, source_b, key_b.clone());
        assert!(source_changed);
        // Even if stale comments were still present, a failed load for the
        // changed source must drop them and the cached layout.
        state.set_comments(
            vec![comment("stale")],
            Some(PathBuf::from("/danmaku/a.xml")),
            Some(key_b.clone()),
            false,
        );
        state.sync_layout(&DanmakuConfig::default(), 1280.0, 720.0);
        assert!(state.layout.is_some());
        state.apply_manual_load_failure(source_changed);
        assert!(state.comments.is_empty());
        assert!(state.source_path.is_none());
        assert!(state.layout.is_none());
        assert_eq!(state.media_key.as_deref(), Some(key_b.as_str()));
    }
}
