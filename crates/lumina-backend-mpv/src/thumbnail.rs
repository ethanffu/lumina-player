//! Lazy headless `libmpv` software thumbnail worker for seek-bar previews.
//!
//! Runs an isolated paused `libmpv` instance with `vo=libmpv`, `ao=null`,
//! `aid=no`, `sid=no` and `hwdec=no`, renders frames into a compact BGRA
//! software buffer and coalesces rapid scrubbing requests through a single
//! latest-request slot plus a bounded per-file LRU cache.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use libmpv2::events::Event;
use libmpv2::{Mpv, MpvInitializer};
use lumina_core::MediaSource;
use parking_lot::{Condvar, Mutex};

use crate::frame::FrameExchange;
use crate::renderer_sw::SwRenderer;

/// Maximum thumbnail width in pixels.
pub const THUMBNAIL_MAX_WIDTH: u32 = 200;
/// Default height used for a 16:9 frame.
pub const THUMBNAIL_DEFAULT_HEIGHT: u32 = 112;
/// Minimum thumbnail height (ultra-wide sources are clamped).
pub const THUMBNAIL_MIN_HEIGHT: u32 = 80;
/// Maximum thumbnail height (portrait sources are clamped).
pub const THUMBNAIL_MAX_HEIGHT: u32 = 150;
/// Maximum number of cached thumbnail buckets per active URI.
pub const THUMBNAIL_CACHE_CAPACITY: usize = 64;
/// How long the worker waits for a rendered frame after seeking.
const RENDER_TIMEOUT: Duration = Duration::from_millis(400);
/// How long the worker waits for a file to finish loading.
const LOAD_TIMEOUT: Duration = Duration::from_secs(5);

/// A decoded preview thumbnail in BGRA8 (opaque alpha) byte order.
#[derive(Debug, Clone)]
pub struct ThumbnailFrame {
    pub uri: String,
    pub bucket_secs: u64,
    pub timestamp_secs: f64,
    pub width: u32,
    pub height: u32,
    /// Tightly packed top-down BGRA8 pixels (`width * height * 4` bytes).
    pub pixels: Vec<u8>,
}

/// Width of a thumbnail time bucket for media of `duration_secs`.
pub fn thumbnail_bucket_width(duration_secs: f64) -> u64 {
    if duration_secs.is_finite() && duration_secs > 0.0 {
        (duration_secs / 240.0).clamp(1.0, 5.0).round().max(1.0) as u64
    } else {
        1
    }
}

/// Quantized bucket start time in seconds for `timestamp_secs`.
pub fn thumbnail_bucket_secs(timestamp_secs: f64, duration_secs: f64) -> u64 {
    let width = thumbnail_bucket_width(duration_secs) as f64;
    let timestamp = if timestamp_secs.is_finite() {
        timestamp_secs.max(0.0)
    } else {
        0.0
    };
    let timestamp = if duration_secs.is_finite() && duration_secs > 0.0 {
        timestamp.min(duration_secs)
    } else {
        timestamp
    };
    let index = (timestamp / width).floor() as u64;
    index.saturating_mul(width as u64)
}

/// Fit `source_width × source_height` into the thumbnail bounds.
pub fn thumbnail_dimensions(source_width: u32, source_height: u32) -> (u32, u32) {
    if source_width == 0 || source_height == 0 {
        return (THUMBNAIL_MAX_WIDTH, THUMBNAIL_DEFAULT_HEIGHT);
    }
    let scaled = ((THUMBNAIL_MAX_WIDTH as u64 * source_height as u64) / source_width as u64) as u32;
    (
        THUMBNAIL_MAX_WIDTH,
        scaled.clamp(THUMBNAIL_MIN_HEIGHT, THUMBNAIL_MAX_HEIGHT),
    )
}

#[derive(Debug, Clone)]
struct ThumbnailRequest {
    uri: String,
    path: PathBuf,
    bucket_secs: u64,
    duration_secs: f64,
}

struct ServiceState {
    latest: Option<ThumbnailRequest>,
    shutdown: bool,
}

struct ThumbnailCache {
    uri: Option<String>,
    entries: VecDeque<(u64, ThumbnailFrame)>,
}

impl ThumbnailCache {
    fn new() -> Self {
        Self {
            uri: None,
            entries: VecDeque::new(),
        }
    }

    fn switch_uri(&mut self, uri: &str) {
        if self.uri.as_deref() != Some(uri) {
            self.entries.clear();
            self.uri = Some(uri.to_string());
        }
    }

    fn get(&mut self, uri: &str, bucket_secs: u64) -> Option<ThumbnailFrame> {
        if self.uri.as_deref() != Some(uri) {
            return None;
        }
        let index = self
            .entries
            .iter()
            .position(|(bucket, _)| *bucket == bucket_secs)?;
        let entry = self.entries.remove(index)?;
        let frame = entry.1.clone();
        self.entries.push_back(entry);
        Some(frame)
    }

    fn insert(&mut self, uri: &str, bucket_secs: u64, frame: ThumbnailFrame) {
        self.switch_uri(uri);
        if let Some(index) = self
            .entries
            .iter()
            .position(|(bucket, _)| *bucket == bucket_secs)
        {
            self.entries.remove(index);
        }
        self.entries.push_back((bucket_secs, frame));
        while self.entries.len() > THUMBNAIL_CACHE_CAPACITY {
            self.entries.pop_front();
        }
    }
}

struct ServiceInner {
    state: Mutex<ServiceState>,
    request_cv: Condvar,
    result: Mutex<Option<ThumbnailFrame>>,
    result_cv: Condvar,
    cache: Mutex<ThumbnailCache>,
    shutdown: AtomicBool,
    worker: Mutex<Option<JoinHandle<()>>>,
}

/// Lazy thumbnail service. The worker thread is spawned on the first request
/// and shut down cleanly on [`ThumbnailService::shutdown`] or drop.
pub struct ThumbnailService {
    inner: Arc<ServiceInner>,
}

impl Default for ThumbnailService {
    fn default() -> Self {
        Self::new()
    }
}

impl ThumbnailService {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(ServiceInner {
                state: Mutex::new(ServiceState {
                    latest: None,
                    shutdown: false,
                }),
                request_cv: Condvar::new(),
                result: Mutex::new(None),
                result_cv: Condvar::new(),
                cache: Mutex::new(ThumbnailCache::new()),
                shutdown: AtomicBool::new(false),
                worker: Mutex::new(None),
            }),
        }
    }

    /// Request a thumbnail for `source` at `timestamp_secs`.
    ///
    /// Returns `Some(frame)` immediately on a cache hit, or `None` when the
    /// request was queued/skipped. Queued results are retrieved with
    /// [`ThumbnailService::try_recv`] or [`ThumbnailService::recv_timeout`].
    pub fn request(
        &self,
        source: &MediaSource,
        timestamp_secs: f64,
        duration_secs: f64,
    ) -> Option<ThumbnailFrame> {
        if self.inner.shutdown.load(Ordering::SeqCst) {
            return None;
        }
        if !timestamp_secs.is_finite() || !duration_secs.is_finite() {
            return None;
        }
        let path = source.local_path()?;
        if !path.is_file() || is_audio_path(path) {
            return None;
        }
        let uri = source.storage_uri();
        let bucket_secs = thumbnail_bucket_secs(timestamp_secs, duration_secs);
        {
            let mut cache = self.inner.cache.lock();
            cache.switch_uri(&uri);
            if let Some(frame) = cache.get(&uri, bucket_secs) {
                self.inner.state.lock().latest = None;
                return Some(frame);
            }
        }

        ensure_started(&self.inner);
        if self.inner.shutdown.load(Ordering::SeqCst) {
            return None;
        }
        let request = ThumbnailRequest {
            uri,
            path: path.to_path_buf(),
            bucket_secs,
            duration_secs,
        };
        {
            let mut state = self.inner.state.lock();
            if state.shutdown {
                return None;
            }
            state.latest = Some(request);
        }
        self.inner.request_cv.notify_one();
        None
    }

    /// Take the newest worker result without waiting.
    pub fn try_recv(&self) -> Option<ThumbnailFrame> {
        self.inner.result.lock().take()
    }

    /// Wait up to `timeout` for a worker result (primarily for tests/CLI).
    pub fn recv_timeout(&self, timeout: Duration) -> Option<ThumbnailFrame> {
        let deadline = Instant::now() + timeout;
        let mut result = self.inner.result.lock();
        loop {
            if let Some(frame) = result.take() {
                return Some(frame);
            }
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            let remaining = deadline.saturating_duration_since(now);
            let wait = self.inner.result_cv.wait_for(&mut result, remaining);
            if let Some(frame) = result.take() {
                return Some(frame);
            }
            if wait.timed_out() {
                return None;
            }
        }
    }

    /// Drop any queued request that has not started rendering yet.
    pub fn cancel_pending(&self) {
        self.inner.state.lock().latest = None;
    }

    /// Stop the worker thread and release libmpv. Idempotent.
    pub fn shutdown(&self) {
        self.inner.shutdown.store(true, Ordering::SeqCst);
        {
            let mut state = self.inner.state.lock();
            state.shutdown = true;
            state.latest = None;
        }
        self.inner.request_cv.notify_all();
        self.inner.result_cv.notify_all();
        if let Some(handle) = self.inner.worker.lock().take() {
            let _ = handle.join();
        }
    }
}

impl Drop for ThumbnailService {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn ensure_started(inner: &Arc<ServiceInner>) {
    let mut worker = inner.worker.lock();
    if worker.is_some() {
        return;
    }
    let thread_inner = inner.clone();
    match thread::Builder::new()
        .name("lumina-thumbs".to_string())
        .spawn(move || worker_main(thread_inner))
    {
        Ok(handle) => *worker = Some(handle),
        Err(err) => {
            tracing::warn!(%err, "failed to spawn thumbnail worker");
            inner.shutdown.store(true, Ordering::SeqCst);
        }
    }
}

fn is_audio_path(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .as_deref(),
        Some(
            "mp3"
                | "flac"
                | "wav"
                | "m4a"
                | "m4b"
                | "aac"
                | "ogg"
                | "oga"
                | "opus"
                | "wma"
                | "ape"
                | "aiff"
                | "aif"
                | "mpc"
                | "wv"
                | "mka"
                | "alac"
        )
    )
}

#[cfg(unix)]
fn set_numeric_locale_c() -> Result<(), String> {
    // SAFETY: plain libc call with a static NUL-terminated string.
    let result = unsafe { libc::setlocale(libc::LC_NUMERIC, c"C".as_ptr()) };
    if result.is_null() {
        Err("setlocale(LC_NUMERIC, \"C\") failed".to_string())
    } else {
        Ok(())
    }
}

#[cfg(not(unix))]
fn set_numeric_locale_c() -> Result<(), String> {
    Ok(())
}

fn configure_thumbnail_mpv(init: &MpvInitializer) -> Result<(), libmpv2::Error> {
    let options: Vec<(&str, String)> = vec![
        ("config", "no".to_string()),
        ("vo", "libmpv".to_string()),
        ("ao", "null".to_string()),
        ("aid", "no".to_string()),
        ("sid", "no".to_string()),
        ("sub-auto", "no".to_string()),
        ("audio-display", "no".to_string()),
        ("hwdec", "no".to_string()),
        ("hr-seek", "no".to_string()),
        ("pause", "yes".to_string()),
        ("osc", "no".to_string()),
        ("osd-level", "0".to_string()),
        ("input-default-bindings", "no".to_string()),
        ("input-vo-keyboard", "no".to_string()),
        ("terminal", "no".to_string()),
        ("msg-level", "all=error".to_string()),
        ("idle", "yes".to_string()),
        ("cache", "no".to_string()),
        ("video-timing-offset", "0".to_string()),
    ];
    for (name, value) in options {
        if let Err(err) = init.set_option(name, value) {
            tracing::debug!(%err, option = name, "failed to set thumbnail mpv option");
        }
    }
    Ok(())
}

fn wait_next_request(inner: &ServiceInner) -> Option<ThumbnailRequest> {
    let mut state = inner.state.lock();
    loop {
        if state.shutdown || inner.shutdown.load(Ordering::SeqCst) {
            return None;
        }
        if let Some(request) = state.latest.take() {
            return Some(request);
        }
        inner.request_cv.wait(&mut state);
    }
}

fn worker_main(inner: Arc<ServiceInner>) {
    if let Err(err) = set_numeric_locale_c() {
        tracing::warn!(%err, "LC_NUMERIC=C could not be set for thumbnail worker");
    }
    let mpv = match Mpv::with_initializer(|init| configure_thumbnail_mpv(&init)) {
        Ok(mpv) => mpv,
        Err(err) => {
            tracing::warn!(%err, "thumbnail worker failed to initialize libmpv");
            inner.shutdown.store(true, Ordering::SeqCst);
            return;
        }
    };
    let update_flag = Arc::new(AtomicBool::new(false));
    let thread_flag = update_flag.clone();
    let mut renderer = match unsafe {
        SwRenderer::new(
            &mpv,
            THUMBNAIL_MAX_WIDTH,
            THUMBNAIL_DEFAULT_HEIGHT,
            move || thread_flag.store(true, Ordering::SeqCst),
        )
    } {
        Ok(renderer) => renderer,
        Err(err) => {
            tracing::warn!(%err, "thumbnail worker failed to create software renderer");
            inner.shutdown.store(true, Ordering::SeqCst);
            return;
        }
    };
    let frames = FrameExchange::new();
    let mut active_uri: Option<String> = None;
    let mut active_has_video = false;

    while let Some(request) = wait_next_request(&inner) {
        if inner.shutdown.load(Ordering::SeqCst) {
            break;
        }
        if active_uri.as_deref() != Some(request.uri.as_str()) {
            active_uri = Some(request.uri.clone());
            active_has_video = match load_file_paused(&mpv, &request.path) {
                Ok(Some((source_width, source_height))) => {
                    let (width, height) = thumbnail_dimensions(source_width, source_height);
                    if let Err(err) = renderer.resize(width, height) {
                        tracing::debug!(%err, "thumbnail renderer resize failed");
                    }
                    true
                }
                Ok(None) => {
                    tracing::debug!(
                        path = %request.path.display(),
                        "thumbnail skipped audio-only source"
                    );
                    false
                }
                Err(err) => {
                    tracing::debug!(
                        %err,
                        path = %request.path.display(),
                        "thumbnail failed to load source"
                    );
                    false
                }
            };
        }
        if !active_has_video {
            continue;
        }
        let seek_target = if request.duration_secs > 0.0 {
            (request.bucket_secs as f64).min((request.duration_secs - 0.05).max(0.0))
        } else {
            request.bucket_secs as f64
        };
        match render_at(&mpv, &mut renderer, &frames, &update_flag, seek_target) {
            Ok(frame) => {
                let thumbnail = ThumbnailFrame {
                    uri: request.uri.clone(),
                    bucket_secs: request.bucket_secs,
                    timestamp_secs: request.bucket_secs as f64,
                    width: frame.width,
                    height: frame.height,
                    pixels: frame.pixels,
                };
                inner
                    .cache
                    .lock()
                    .insert(&request.uri, request.bucket_secs, thumbnail.clone());
                let mut result = inner.result.lock();
                *result = Some(thumbnail);
                inner.result_cv.notify_all();
            }
            Err(err) => {
                tracing::debug!(
                    %err,
                    path = %request.path.display(),
                    bucket = request.bucket_secs,
                    "thumbnail render failed"
                );
            }
        }
    }

    tracing::debug!("thumbnail worker shutting down");
    drop(renderer);
    drop(mpv);
}

fn load_file_paused(mpv: &Mpv, path: &Path) -> Result<Option<(u32, u32)>, String> {
    let _ = mpv.set_property("pause", true);
    let path_string = path.to_string_lossy().into_owned();
    mpv.command("loadfile", &[path_string.as_str(), "replace"])
        .map_err(|err| format!("loadfile failed: {err}"))?;
    let deadline = Instant::now() + LOAD_TIMEOUT;
    let mut loaded = false;
    while Instant::now() < deadline {
        while let Some(event) = mpv.wait_event(0.0) {
            match event {
                Ok(Event::FileLoaded) => loaded = true,
                Ok(Event::EndFile(reason)) if !loaded => {
                    return Err(format!(
                        "thumbnail file ended during load (reason {reason})"
                    ));
                }
                Ok(_) => {}
                Err(err) => {
                    tracing::trace!(%err, "thumbnail mpv event error during load");
                }
            }
        }
        if loaded {
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    if !loaded {
        return Err("timed out waiting for thumbnail file load".to_string());
    }
    // Some property updates land just after FileLoaded; poll briefly for
    // decoded video dimensions (audio-only files never provide them).
    let dims_deadline = Instant::now() + Duration::from_millis(500);
    loop {
        let width = mpv
            .get_property::<i64>("dwidth")
            .ok()
            .filter(|value| *value > 0)
            .or_else(|| {
                mpv.get_property::<i64>("width")
                    .ok()
                    .filter(|value| *value > 0)
            })
            .map(|value| value as u32);
        let height = mpv
            .get_property::<i64>("dheight")
            .ok()
            .filter(|value| *value > 0)
            .or_else(|| {
                mpv.get_property::<i64>("height")
                    .ok()
                    .filter(|value| *value > 0)
            })
            .map(|value| value as u32);
        if let (Some(width), Some(height)) = (width, height) {
            return Ok(Some((width, height)));
        }
        if Instant::now() >= dims_deadline {
            return Ok(None);
        }
        while mpv.wait_event(0.0).is_some() {}
        thread::sleep(Duration::from_millis(5));
    }
}

fn render_at(
    mpv: &Mpv,
    renderer: &mut SwRenderer,
    frames: &FrameExchange,
    update_flag: &AtomicBool,
    target_secs: f64,
) -> Result<crate::frame::VideoFrame, String> {
    while mpv.wait_event(0.0).is_some() {}
    update_flag.store(false, Ordering::SeqCst);
    let target = format!("{:.3}", target_secs.max(0.0));
    mpv.command("seek", &[target.as_str(), "absolute+keyframes"])
        .map_err(|err| format!("seek failed: {err}"))?;
    let deadline = Instant::now() + RENDER_TIMEOUT;
    let mut ready = false;
    while Instant::now() < deadline {
        while let Some(event) = mpv.wait_event(0.0) {
            if let Err(err) = event {
                tracing::trace!(%err, "thumbnail mpv event error during seek");
            }
        }
        if update_flag.swap(false, Ordering::SeqCst) {
            ready = true;
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    if !ready {
        return Err("timed out waiting for thumbnail frame".to_string());
    }
    let mut ignore_notify = |_generation: u64| {};
    renderer.render(frames, &mut ignore_notify)?;
    let frame = frames
        .take_latest()
        .ok_or_else(|| "thumbnail renderer produced no frame".to_string())?;
    if frame.width == 0 || frame.height == 0 || !frame.is_consistent() {
        return Err("thumbnail renderer produced an invalid frame".to_string());
    }
    Ok(frame)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bucket_quantization_scales_with_duration() {
        assert_eq!(thumbnail_bucket_width(3.0), 1);
        assert_eq!(thumbnail_bucket_width(120.0), 1);
        assert_eq!(thumbnail_bucket_width(600.0), 3); // 2.5 rounds to 3
        assert_eq!(thumbnail_bucket_width(3600.0), 5);
        assert_eq!(thumbnail_bucket_width(0.0), 1);
        assert_eq!(thumbnail_bucket_secs(0.9, 100.0), 0);
        assert_eq!(thumbnail_bucket_secs(1.0, 100.0), 1);
        assert_eq!(thumbnail_bucket_secs(1.9, 100.0), 1);
        assert_eq!(thumbnail_bucket_secs(7.0, 600.0), 6);
        assert_eq!(thumbnail_bucket_secs(-5.0, 100.0), 0);
    }

    #[test]
    fn dimensions_preserve_aspect_and_clamp_height() {
        assert_eq!(thumbnail_dimensions(640, 360), (200, 112));
        assert_eq!(thumbnail_dimensions(1920, 1080), (200, 112));
        assert_eq!(thumbnail_dimensions(1920, 800), (200, 83));
        assert_eq!(thumbnail_dimensions(1000, 2000), (200, 150));
        assert_eq!(thumbnail_dimensions(4000, 500), (200, 80));
        assert_eq!(thumbnail_dimensions(0, 0), (200, 112));
    }

    #[test]
    fn cache_evicts_least_recently_used_and_clears_on_uri_change() {
        let mut cache = ThumbnailCache::new();
        let frame = |bucket: u64| ThumbnailFrame {
            uri: "/a.mp4".into(),
            bucket_secs: bucket,
            timestamp_secs: bucket as f64,
            width: 2,
            height: 2,
            pixels: vec![0; 16],
        };
        for bucket in 0..THUMBNAIL_CACHE_CAPACITY as u64 {
            cache.insert("/a.mp4", bucket, frame(bucket));
        }
        assert!(cache.get("/a.mp4", 0).is_some());
        cache.insert("/a.mp4", 999, frame(999));
        assert!(
            cache.get("/a.mp4", 1).is_none(),
            "bucket 1 should be evicted"
        );
        assert!(
            cache.get("/a.mp4", 0).is_some(),
            "recently used bucket kept"
        );
        cache.switch_uri("/b.mp4");
        assert!(cache.entries.is_empty());
    }
}
