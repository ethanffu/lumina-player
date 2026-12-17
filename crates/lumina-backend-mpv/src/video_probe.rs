//! Cancellable background worker that probes local video duration and
//! dimensions for the library metadata backfill.
//!
//! Prefers `ffmpeg` when available (metadata-only, no output/transcode) and
//! otherwise falls back to a paused headless libmpv instance (`vo=null`,
//! `ao=null`, `hwdec=no`) that only inspects demuxed properties. Every probe
//! observes the worker's cancel flag so shutdown kills in-flight subprocesses
//! and wakes libmpv polling promptly.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, TryRecvError, unbounded};
use libmpv2::{Mpv, MpvInitializer};
use libmpv2_sys as sys;
use lumina_core::detect_ffmpeg_binary;

/// Maximum time allowed for a single ffmpeg or libmpv metadata probe.
const VIDEO_PROBE_TIMEOUT: Duration = Duration::from_secs(15);
/// Polling interval while waiting for a probe subprocess/event.
const VIDEO_PROBE_POLL_INTERVAL: Duration = Duration::from_millis(10);
/// Maximum stderr bytes captured from `ffmpeg -i`.
const FFMPEG_STDERR_LIMIT: usize = 256 * 1024;

/// Subset of video stream metadata recovered by the background prober.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct VideoProbeMetadata {
    pub duration_secs: Option<f64>,
    pub video_width: Option<u32>,
    pub video_height: Option<u32>,
}

impl VideoProbeMetadata {
    pub fn is_empty(&self) -> bool {
        self.duration_secs.is_none() && self.video_width.is_none() && self.video_height.is_none()
    }
}

/// A single library video queued for background probing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoProbeRequest {
    pub uri: String,
    pub path: PathBuf,
}

/// Outcome delivered back to the UI for one [`VideoProbeRequest`].
#[derive(Debug, Clone, PartialEq)]
pub struct VideoProbeResult {
    pub uri: String,
    pub metadata: Option<VideoProbeMetadata>,
    pub error: Option<String>,
}

impl VideoProbeResult {
    fn success(uri: impl Into<String>, metadata: VideoProbeMetadata) -> Self {
        Self {
            uri: uri.into(),
            metadata: Some(metadata),
            error: None,
        }
    }

    fn failure(uri: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            uri: uri.into(),
            metadata: None,
            error: Some(error.into()),
        }
    }
}

/// Background probe thread with a request queue, result channel and
/// idempotent cooperative cancellation. Dropping it shuts the worker down.
pub struct VideoProbeWorker {
    cancel: Arc<AtomicBool>,
    requests: StdMutex<Option<Sender<VideoProbeRequest>>>,
    results: Receiver<VideoProbeResult>,
    thread: StdMutex<Option<JoinHandle<()>>>,
}

impl VideoProbeWorker {
    /// Start the probe worker. `ffmpeg_path` mirrors `[export].ffmpeg_path`;
    /// `None` searches `PATH`, and absence falls back to headless libmpv.
    pub fn start(ffmpeg_path: Option<PathBuf>) -> Self {
        let ffmpeg = detect_ffmpeg_binary(ffmpeg_path.as_deref());
        Self::start_with_probe(move |request, cancel| {
            probe_video_request(request, ffmpeg.as_deref(), cancel)
        })
    }

    fn start_with_probe(
        mut probe: impl FnMut(&VideoProbeRequest, &AtomicBool) -> VideoProbeResult + Send + 'static,
    ) -> Self {
        let (request_tx, request_rx) = unbounded::<VideoProbeRequest>();
        let (result_tx, result_rx) = unbounded::<VideoProbeResult>();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let thread = thread::Builder::new()
            .name("lumina-video-probe".into())
            .spawn(move || run_probe_loop(request_rx, result_tx, &worker_cancel, &mut probe))
            .ok();
        Self {
            cancel,
            requests: StdMutex::new(Some(request_tx)),
            results: result_rx,
            thread: StdMutex::new(thread),
        }
    }

    /// Queue one video file for background probing.
    pub fn request(&self, request: VideoProbeRequest) {
        if self.cancel.load(Ordering::SeqCst) {
            return;
        }
        if let Ok(guard) = self.requests.lock()
            && let Some(tx) = guard.as_ref()
        {
            let _ = tx.send(request);
        }
    }

    /// Take the newest worker result without waiting.
    pub fn try_recv(&self) -> Option<VideoProbeResult> {
        match self.results.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => None,
        }
    }

    /// Drain up to `limit` completed results so the UI can persist and notify
    /// in small batches instead of once per file.
    pub fn try_recv_batch(&self, limit: usize) -> Vec<VideoProbeResult> {
        drain_result_batch(&self.results, limit)
    }

    /// Stop the worker, cancel any active probe and join the thread.
    /// Idempotent; safe to call from shutdown and `Drop`.
    pub fn shutdown(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        if let Ok(mut guard) = self.requests.lock() {
            guard.take();
        }
        let handle = self.thread.lock().ok().and_then(|mut guard| guard.take());
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }
}

impl Drop for VideoProbeWorker {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn drain_result_batch(results: &Receiver<VideoProbeResult>, limit: usize) -> Vec<VideoProbeResult> {
    let mut batch = Vec::new();
    while batch.len() < limit {
        match results.try_recv() {
            Ok(result) => batch.push(result),
            Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => break,
        }
    }
    batch
}

fn run_probe_loop(
    requests: Receiver<VideoProbeRequest>,
    results: Sender<VideoProbeResult>,
    cancel: &AtomicBool,
    probe: &mut impl FnMut(&VideoProbeRequest, &AtomicBool) -> VideoProbeResult,
) {
    while let Ok(request) = requests.recv() {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        let result = probe(&request, cancel);
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        if results.send(result).is_err() {
            break;
        }
    }
}

fn probe_video_request(
    request: &VideoProbeRequest,
    ffmpeg: Option<&Path>,
    cancel: &AtomicBool,
) -> VideoProbeResult {
    if cancel.load(Ordering::SeqCst) {
        return VideoProbeResult::failure(&request.uri, "probe cancelled");
    }
    let mut ffmpeg_error = None;
    if let Some(ffmpeg) = ffmpeg {
        match probe_with_ffmpeg(ffmpeg, &request.path, cancel) {
            Ok(metadata) if !metadata.is_empty() => {
                return VideoProbeResult::success(&request.uri, metadata);
            }
            Ok(_) => {
                ffmpeg_error = Some("ffmpeg reported no video metadata".to_string());
            }
            Err(err) if cancel.load(Ordering::SeqCst) => {
                return VideoProbeResult::failure(&request.uri, err);
            }
            Err(err) => {
                ffmpeg_error = Some(err);
            }
        }
    }
    match probe_with_mpv(&request.path, cancel) {
        Ok(metadata) if !metadata.is_empty() => VideoProbeResult::success(&request.uri, metadata),
        Ok(_) => {
            let error = ffmpeg_error
                .map(|err| format!("{err}; libmpv reported no metadata"))
                .unwrap_or_else(|| "libmpv reported no metadata".to_string());
            VideoProbeResult::failure(&request.uri, error)
        }
        Err(_) if cancel.load(Ordering::SeqCst) => {
            VideoProbeResult::failure(&request.uri, "probe cancelled")
        }
        Err(err) => {
            let error = match ffmpeg_error {
                Some(ffmpeg_err) => format!("{ffmpeg_err}; libmpv probe failed: {err}"),
                None => format!("libmpv probe failed: {err}"),
            };
            VideoProbeResult::failure(&request.uri, error)
        }
    }
}

fn probe_with_ffmpeg(
    ffmpeg: &Path,
    path: &Path,
    cancel: &AtomicBool,
) -> Result<VideoProbeMetadata, String> {
    if cancel.load(Ordering::SeqCst) {
        return Err("probe cancelled".to_string());
    }
    let mut command = Command::new(ffmpeg);
    command
        .args(["-hide_banner", "-nostdin", "-i"])
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|err| format!("failed to spawn ffmpeg: {err}"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "ffmpeg stderr pipe unavailable".to_string())?;
    let reader = thread::spawn(move || read_bounded_stderr(stderr, FFMPEG_STDERR_LIMIT));

    let deadline = Instant::now() + VIDEO_PROBE_TIMEOUT;
    let mut timed_out = false;
    loop {
        if cancel.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();
            return Err("probe cancelled".to_string());
        }
        match child.try_wait() {
            Ok(Some(_status)) => break,
            Ok(None) => {
                if Instant::now() >= deadline {
                    timed_out = true;
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                thread::sleep(VIDEO_PROBE_POLL_INTERVAL);
            }
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return Err(format!("failed to wait for ffmpeg: {err}"));
            }
        }
    }
    let stderr_bytes = reader.join().unwrap_or_default();
    if timed_out {
        return Err("ffmpeg metadata probe timed out".to_string());
    }
    if cancel.load(Ordering::SeqCst) {
        return Err("probe cancelled".to_string());
    }
    let metadata = parse_ffmpeg_metadata(&String::from_utf8_lossy(&stderr_bytes));
    if metadata.is_empty() {
        return Err("ffmpeg output contained no duration or video dimensions".to_string());
    }
    Ok(metadata)
}

fn read_bounded_stderr(mut stderr: impl Read, limit: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match stderr.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if bytes.len() < limit {
                    let take = n.min(limit - bytes.len());
                    bytes.extend_from_slice(&chunk[..take]);
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    bytes
}

/// Parse `ffmpeg -i` stderr for container duration and the first video
/// stream's `WIDTHxHEIGHT` token. Pure helper covered by unit tests.
fn parse_ffmpeg_metadata(stderr: &str) -> VideoProbeMetadata {
    let duration_secs = parse_ffmpeg_duration(stderr);
    let mut dimensions = None;
    for line in stderr.lines() {
        if line.contains("Video:") {
            dimensions = find_ffmpeg_dimensions(line);
            if dimensions.is_some() {
                break;
            }
        }
    }
    let (video_width, video_height) = match dimensions {
        Some((width, height)) => (Some(width), Some(height)),
        None => (None, None),
    };
    VideoProbeMetadata {
        duration_secs,
        video_width,
        video_height,
    }
}

fn parse_ffmpeg_duration(stderr: &str) -> Option<f64> {
    for line in stderr.lines() {
        let Some((_, rest)) = line.split_once("Duration:") else {
            continue;
        };
        let token = rest
            .trim_start()
            .split(|ch: char| ch == ',' || ch.is_whitespace())
            .next()?;
        if token.eq_ignore_ascii_case("N/A") {
            continue;
        }
        let mut parts = token.split(':');
        let hours: f64 = parts.next()?.parse().ok()?;
        let minutes: f64 = parts.next()?.parse().ok()?;
        let seconds: f64 = parts.next()?.parse().ok()?;
        if parts.next().is_some() {
            continue;
        }
        let total = hours * 3600.0 + minutes * 60.0 + seconds;
        if total.is_finite() && total > 0.0 {
            return Some(total);
        }
    }
    None
}

fn find_ffmpeg_dimensions(line: &str) -> Option<(u32, u32)> {
    let bytes = line.as_bytes();
    for (index, &byte) in bytes.iter().enumerate() {
        if byte != b'x' && byte != b'X' {
            continue;
        }
        let mut left = index;
        while left > 0 && bytes[left - 1].is_ascii_digit() {
            left -= 1;
        }
        if left == index {
            continue;
        }
        if left > 0 && (bytes[left - 1].is_ascii_alphanumeric() || bytes[left - 1] == b'_') {
            continue;
        }
        let mut right = index + 1;
        while right < bytes.len() && bytes[right].is_ascii_digit() {
            right += 1;
        }
        if right == index + 1 {
            continue;
        }
        if right < bytes.len() && (bytes[right].is_ascii_alphanumeric() || bytes[right] == b'_') {
            continue;
        }
        let width_text = &line[left..index];
        let height_text = &line[index + 1..right];
        let (Ok(width), Ok(height)) = (width_text.parse::<u32>(), height_text.parse::<u32>())
        else {
            continue;
        };
        if width > 0 && height > 0 {
            return Some((width, height));
        }
    }
    None
}

fn configure_probe_mpv(initializer: MpvInitializer) -> Result<(), libmpv2::Error> {
    // Keep the probe a minimal demux-only client: no display/audio output and
    // no hardware decoding, paused immediately after load.
    let options = [
        ("config", "no"),
        ("vo", "null"),
        ("ao", "null"),
        ("hwdec", "no"),
        ("pause", "yes"),
        ("aid", "no"),
        ("sid", "no"),
        ("sub-auto", "no"),
        ("audio-display", "no"),
        ("hr-seek", "no"),
        ("osc", "no"),
        ("osd-level", "0"),
        ("input-default-bindings", "no"),
        ("input-vo-keyboard", "no"),
        ("terminal", "no"),
        ("msg-level", "all=error"),
        ("idle", "yes"),
        ("cache", "no"),
        ("load-scripts", "no"),
    ];
    for (name, value) in options {
        if let Err(err) = initializer.set_option(name, value) {
            tracing::debug!(%err, option = name, "failed to set video probe mpv option");
        }
    }
    Ok(())
}

fn drain_mpv_events(mpv: &Mpv) {
    loop {
        // SAFETY: valid mpv handle; event pointer is only dereferenced while
        // valid until the next `mpv_wait_event` call.
        let event_ptr = unsafe { sys::mpv_wait_event(mpv.ctx.as_ptr(), 0.0) };
        if event_ptr.is_null() {
            break;
        }
        // SAFETY: non-null event pointer returned by libmpv.
        let event = unsafe { &*event_ptr };
        if event.event_id == sys::mpv_event_id_MPV_EVENT_NONE {
            break;
        }
    }
}

fn probe_with_mpv(path: &Path, cancel: &AtomicBool) -> Result<VideoProbeMetadata, String> {
    if cancel.load(Ordering::SeqCst) {
        return Err("probe cancelled".to_string());
    }
    let mpv = Mpv::with_initializer(configure_probe_mpv)
        .map_err(|err| format!("failed to initialize libmpv: {err}"))?;
    drain_mpv_events(&mpv);
    let _ = mpv.set_property("pause", true);
    let url = crate::local_path_mpv_url(path);
    mpv.command("loadfile", &[url.as_str(), "replace"])
        .map_err(|err| format!("loadfile failed: {err}"))?;

    let deadline = Instant::now() + VIDEO_PROBE_TIMEOUT;
    let mut started = false;
    let mut loaded = false;
    while Instant::now() < deadline {
        if cancel.load(Ordering::SeqCst) {
            return Err("probe cancelled".to_string());
        }
        loop {
            if cancel.load(Ordering::SeqCst) {
                return Err("probe cancelled".to_string());
            }
            // SAFETY: valid mpv handle; event pointer is valid until the next
            // `mpv_wait_event` call.
            let event_ptr = unsafe { sys::mpv_wait_event(mpv.ctx.as_ptr(), 0.0) };
            if event_ptr.is_null() {
                break;
            }
            // SAFETY: non-null event pointer returned by libmpv.
            let event = unsafe { &*event_ptr };
            if event.event_id == sys::mpv_event_id_MPV_EVENT_NONE {
                break;
            }
            match event.event_id {
                sys::mpv_event_id_MPV_EVENT_START_FILE => started = true,
                sys::mpv_event_id_MPV_EVENT_FILE_LOADED => loaded = true,
                sys::mpv_event_id_MPV_EVENT_END_FILE if started && !loaded => {
                    return Err("libmpv file ended during probe load".to_string());
                }
                _ => {}
            }
        }
        if loaded {
            break;
        }
        thread::sleep(VIDEO_PROBE_POLL_INTERVAL);
    }
    if !loaded {
        return Err("timed out waiting for libmpv probe load".to_string());
    }

    let properties_deadline = Instant::now() + Duration::from_millis(500);
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err("probe cancelled".to_string());
        }
        let duration = mpv
            .get_property::<f64>("duration")
            .ok()
            .filter(|value| value.is_finite() && *value > 0.0);
        let width = mpv
            .get_property::<i64>("dwidth")
            .ok()
            .filter(|value| *value > 0)
            .or_else(|| {
                mpv.get_property::<i64>("width")
                    .ok()
                    .filter(|value| *value > 0)
            })
            .and_then(|value| u32::try_from(value).ok());
        let height = mpv
            .get_property::<i64>("dheight")
            .ok()
            .filter(|value| *value > 0)
            .or_else(|| {
                mpv.get_property::<i64>("height")
                    .ok()
                    .filter(|value| *value > 0)
            })
            .and_then(|value| u32::try_from(value).ok());
        let metadata = VideoProbeMetadata {
            duration_secs: duration,
            video_width: width,
            video_height: height,
        };
        if !metadata.is_empty() || Instant::now() >= properties_deadline {
            return Ok(metadata);
        }
        drain_mpv_events(&mpv);
        thread::sleep(VIDEO_PROBE_POLL_INTERVAL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn request(uri: &str) -> VideoProbeRequest {
        VideoProbeRequest {
            uri: uri.to_string(),
            path: PathBuf::from(uri),
        }
    }

    fn wait_for_results(worker: &VideoProbeWorker, count: usize) -> Vec<VideoProbeResult> {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut results = Vec::new();
        while results.len() < count && Instant::now() < deadline {
            results.extend(worker.try_recv_batch(count - results.len()));
            if results.len() < count {
                thread::sleep(Duration::from_millis(5));
            }
        }
        results
    }

    #[test]
    fn parse_ffmpeg_metadata_extracts_duration_and_dimensions() {
        let stderr = "\
Input #0, mov,mp4,m4a,3gp,3g2,mj2, from '/media/clip.mp4':
  Duration: 01:02:03.50, start: 0.000000, bitrate: 1234 kb/s
  Stream #0:0[0x1](und): Video: h264 (High) (avc1 / 0x31637661), yuv420p(progressive), 1920x1080 [SAR 1:1 DAR 16:9], 30 fps
  Stream #0:1[0x2](und): Audio: aac (LC), 48000 Hz, stereo
";
        let metadata = parse_ffmpeg_metadata(stderr);
        assert_eq!(metadata.duration_secs, Some(3723.5));
        assert_eq!(metadata.video_width, Some(1920));
        assert_eq!(metadata.video_height, Some(1080));

        let attached = "Duration: N/A, bitrate: N/A\n  Stream #0:0: Video: mjpeg, yuvj420p, 640x480, 90k tbn\n";
        let metadata = parse_ffmpeg_metadata(attached);
        assert_eq!(metadata.duration_secs, None);
        assert_eq!(metadata.video_width, Some(640));
        assert_eq!(metadata.video_height, Some(480));

        let audio_only =
            "Duration: 00:03:20.00, start: 0.0\n  Stream #0:0: Audio: flac, 44100 Hz\n";
        let metadata = parse_ffmpeg_metadata(audio_only);
        assert_eq!(metadata.duration_secs, Some(200.0));
        assert_eq!(metadata.video_width, None);
        assert_eq!(metadata.video_height, None);
        assert!(parse_ffmpeg_metadata("no media here").is_empty());
    }

    #[test]
    fn worker_shutdown_cancels_active_probe_promptly_and_is_idempotent() {
        let (started_tx, started_rx) = mpsc::channel();
        let worker = VideoProbeWorker::start_with_probe(move |request, cancel| {
            let _ = started_tx.send(());
            while !cancel.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(5));
            }
            VideoProbeResult::failure(&request.uri, "cancelled")
        });
        worker.request(request("/media/slow.mp4"));
        started_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("worker started probe");

        let shutdown_started = Instant::now();
        worker.shutdown();
        assert!(
            shutdown_started.elapsed() < Duration::from_secs(1),
            "shutdown should cancel active probe promptly"
        );
        assert!(worker.cancel.load(Ordering::SeqCst));
        worker.shutdown();
        assert!(worker.cancel.load(Ordering::SeqCst));
        // Requests queued after shutdown are ignored and results stay empty.
        worker.request(request("/media/after.mp4"));
        assert!(worker.try_recv().is_none());
    }

    #[test]
    fn unavailable_probe_tool_reports_failure_and_worker_keeps_serving() {
        let worker = VideoProbeWorker::start_with_probe(|request, _cancel| {
            VideoProbeResult::failure(&request.uri, "probe tool unavailable")
        });
        worker.request(request("/media/a.mp4"));
        worker.request(request("/media/b.mp4"));
        let results = wait_for_results(&worker, 2);
        assert_eq!(results.len(), 2);
        for result in &results {
            assert!(result.metadata.is_none());
            assert_eq!(result.error.as_deref(), Some("probe tool unavailable"));
        }

        // An unavailable configured ffmpeg path also fails gracefully for an
        // unreadable media path instead of hanging or panicking.
        let dir = tempfile::tempdir().unwrap();
        let missing_ffmpeg = dir.path().join("missing-ffmpeg");
        let missing_media = dir.path().join("missing.mp4");
        let cancel = AtomicBool::new(false);
        let result = probe_video_request(
            &VideoProbeRequest {
                uri: missing_media.to_string_lossy().into_owned(),
                path: missing_media,
            },
            Some(&missing_ffmpeg),
            &cancel,
        );
        assert!(result.metadata.is_none());
        assert!(result.error.is_some());
        worker.shutdown();
    }

    #[test]
    fn try_recv_batch_respects_limit_and_drains_remaining_results() {
        let (tx, rx) = unbounded::<VideoProbeResult>();
        for index in 0..3 {
            tx.send(VideoProbeResult::success(
                format!("/media/{index}.mp4"),
                VideoProbeMetadata {
                    duration_secs: Some(60.0),
                    video_width: Some(1920),
                    video_height: Some(1080),
                },
            ))
            .unwrap();
        }
        let first = drain_result_batch(&rx, 2);
        assert_eq!(first.len(), 2);
        assert_eq!(first[0].uri, "/media/0.mp4");
        assert_eq!(first[1].uri, "/media/1.mp4");
        let second = drain_result_batch(&rx, 8);
        assert_eq!(second.len(), 1);
        assert_eq!(second[0].uri, "/media/2.mp4");
        assert!(drain_result_batch(&rx, 8).is_empty());
        assert!(drain_result_batch(&rx, 0).is_empty());
    }
}
