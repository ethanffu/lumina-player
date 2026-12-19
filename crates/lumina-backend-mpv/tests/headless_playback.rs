//! Headless integration tests for the libmpv backend.
//!
//! A synthetic 3-second H.264/AAC test video is generated with `ffmpeg`; the
//! tests then verify media loading, track parsing, non-empty BGRA frame
//! output (GPU EGL/PBO path and forced software fallback), seeking, playback
//! speed changes, pause/resize behavior, resume offsets, EOF handling and
//! clean shutdown.

use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError};
use lumina_backend_mpv::{
    EngineConfig, MpvBackend, RendererKind, ThumbnailService, VideoFrame, VideoProbeRequest,
    VideoProbeWorker,
};
use lumina_core::{
    AspectRatio, AudioChannelMix, AudioEqPreset, AudioEqualizer, AudioNormalization, Config,
    ContactSheetGrid, ControllerEvent, DeinterlaceMode, EofReason, ExportFormat, ExportRequest,
    GaplessAudioMode, HwDecMode, LibraryDb, MediaSource, NetworkConfig, PlaybackBackend,
    PlaybackCommand, PlaybackController, PlaybackEvent, PlaybackStatus, ReplayGainMode,
    ScreenshotMode, StreamQuality, SubtitleConfig, ToneMappingMode, TrackType, VideoAdjustments,
    VideoCropMode, VideoRotation, VideoTransform, contact_sheet_dimensions, detect_ffmpeg_binary,
    run_contact_sheet_export, run_ffmpeg_export,
};

fn init_tracing() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_test_writer()
        .try_init();
}

fn ffmpeg_command() -> Command {
    let mut cmd = Command::new("ffmpeg");
    cmd.stdin(Stdio::null());
    cmd
}

fn headless_engine_config(config: &Config) -> EngineConfig {
    let mut engine_config = EngineConfig::from_config(config);
    // Headless CI and container environments may lack ALSA/PipeWire/PulseAudio
    // devices; force the null audio output so audio pipelines initialize cleanly
    // and never fall through to thread-unsafe ao/sdl probing.
    engine_config
        .advanced
        .extra_mpv_options
        .entry("ao".to_string())
        .or_insert_with(|| "null".to_string());
    engine_config
}

fn ffmpeg_has_encoder(encoder: &str) -> bool {
    ffmpeg_command()
        .args(["-hide_banner", "-encoders"])
        .output()
        .map(|out| {
            out.status.success()
                && String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .any(|line| line.split_whitespace().nth(1) == Some(encoder))
        })
        .unwrap_or(false)
}

fn ffmpeg_available() -> bool {
    let version_ok = ffmpeg_command()
        .arg("-version")
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false);
    if !version_ok {
        return false;
    }
    // The tests encode fixtures with libx264; distro builds such as Fedora's
    // ffmpeg-free omit it, so skip cleanly instead of failing fixture creation.
    ffmpeg_has_encoder("libx264")
}

fn generate_test_video(path: &Path) {
    let status = ffmpeg_command()
        .args([
            "-nostdin",
            "-y",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=3:size=640x360:rate=30",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=3",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-b:a",
            "96k",
            "-shortest",
        ])
        .arg(path)
        .status()
        .expect("failed to run ffmpeg");
    assert!(
        status.success(),
        "ffmpeg failed to generate {}",
        path.display()
    );
}

fn generate_subtitle_video(path: &Path, subtitle: &Path) {
    let status = ffmpeg_command()
        .args([
            "-nostdin",
            "-y",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=4:size=160x90:rate=10",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=4",
            "-i",
        ])
        .arg(subtitle)
        .args([
            "-map",
            "0:v:0",
            "-map",
            "1:a:0",
            "-map",
            "2:0",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-b:a",
            "64k",
            "-c:s",
            "srt",
            "-disposition:s:0",
            "default",
        ])
        .arg(path)
        .status()
        .expect("failed to run ffmpeg");
    assert!(
        status.success(),
        "ffmpeg failed to generate {}",
        path.display()
    );
}

fn generate_quadrant_video(path: &Path) {
    let status = ffmpeg_command()
        .args([
            "-nostdin",
            "-y",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=320x180:r=5:d=2",
            "-vf",
            "drawbox=x=0:y=0:w=160:h=90:color=red:t=fill,\
             drawbox=x=160:y=0:w=160:h=90:color=green:t=fill,\
             drawbox=x=0:y=90:w=160:h=90:color=blue:t=fill,\
             drawbox=x=160:y=90:w=160:h=90:color=yellow:t=fill",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(path)
        .status()
        .expect("failed to run ffmpeg");
    assert!(
        status.success(),
        "ffmpeg failed to generate {}",
        path.display()
    );
}

fn generate_static_pattern_video(path: &Path) {
    let status = ffmpeg_command()
        .args([
            "-nostdin",
            "-y",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "smptebars=s=160x90:r=30:d=4",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            // Lossless encoding keeps every decoded frame of the static
            // pattern byte-identical so its content fingerprint is stable.
            "-crf",
            "0",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(path)
        .status()
        .expect("failed to run ffmpeg");
    assert!(
        status.success(),
        "ffmpeg failed to generate {}",
        path.display()
    );
}

fn generate_chaptered_video(path: &Path) {
    let metadata_path = path.with_extension("ffmetadata");
    std::fs::write(
        &metadata_path,
        ";FFMETADATA1\n\
         [CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=2000\ntitle=Intro\n\
         [CHAPTER]\nTIMEBASE=1/1000\nSTART=2000\nEND=4000\ntitle=Middle\n\
         [CHAPTER]\nTIMEBASE=1/1000\nSTART=4000\nEND=6000\ntitle=Outro\n",
    )
    .unwrap();
    let status = ffmpeg_command()
        .args([
            "-nostdin",
            "-y",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=6:size=320x180:rate=30",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=6",
            "-i",
        ])
        .arg(&metadata_path)
        .args([
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-map_metadata",
            "2",
            "-map_chapters",
            "2",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-b:a",
            "64k",
            "-shortest",
        ])
        .arg(path)
        .status()
        .expect("failed to run ffmpeg");
    assert!(
        status.success(),
        "ffmpeg failed to generate {}",
        path.display()
    );
    let _ = std::fs::remove_file(metadata_path);
}

fn generate_test_audio_with_duration(path: &Path, duration_secs: &str) {
    let status = ffmpeg_command()
        .args([
            "-nostdin",
            "-y",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            &format!("sine=frequency=330:duration={duration_secs}"),
            "-c:a",
            "aac",
            "-b:a",
            "96k",
        ])
        .arg(path)
        .status()
        .expect("failed to run ffmpeg");
    assert!(
        status.success(),
        "ffmpeg failed to generate {}",
        path.display()
    );
}

fn generate_test_audio(path: &Path) {
    generate_test_audio_with_duration(path, "1.5");
}

fn generate_multitrack_video(path: &Path, english_sub: &Path, spanish_sub: &Path) {
    let status = ffmpeg_command()
        .args([
            "-nostdin",
            "-y",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=6:size=160x90:rate=15",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=6",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=880:duration=6",
            "-i",
        ])
        .arg(english_sub)
        .arg("-i")
        .arg(spanish_sub)
        .args([
            "-map",
            "0:v:0",
            "-map",
            "1:a:0",
            "-map",
            "2:a:0",
            "-map",
            "3:0",
            "-map",
            "4:0",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-b:a",
            "64k",
            "-c:s",
            "srt",
            "-metadata:s:a:0",
            "language=eng",
            "-metadata:s:a:0",
            "title=English audio",
            "-metadata:s:a:1",
            "language=jpn",
            "-metadata:s:a:1",
            "title=Japanese audio",
            "-metadata:s:s:0",
            "language=eng",
            "-metadata:s:s:0",
            "title=English subtitles",
            "-metadata:s:s:1",
            "language=spa",
            "-metadata:s:s:1",
            "title=Spanish subtitles",
            "-disposition:s:0",
            "default",
        ])
        .arg(path)
        .status()
        .expect("failed to run ffmpeg");
    assert!(
        status.success(),
        "ffmpeg failed to generate {}",
        path.display()
    );
}

struct LocalHttpMediaServer {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl LocalHttpMediaServer {
    fn start(path: PathBuf) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind local HTTP media server");
        let addr = listener.local_addr().expect("local HTTP media address");
        listener
            .set_nonblocking(true)
            .expect("set local HTTP listener nonblocking");
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = Arc::clone(&stop);
        let thread = std::thread::Builder::new()
            .name("local-http-media-server".into())
            .spawn(move || {
                while !stop_thread.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((mut stream, _)) => serve_local_http_request(&mut stream, &path),
                        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => break,
                    }
                }
            })
            .expect("spawn local HTTP media server");
        Self {
            addr,
            stop,
            thread: Some(thread),
        }
    }

    fn url(&self) -> String {
        format!("http://{}/stream.mkv", self.addr)
    }
}

impl Drop for LocalHttpMediaServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn serve_local_http_request(stream: &mut TcpStream, path: &Path) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let mut request = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => {
                request.extend_from_slice(&chunk[..read]);
                if request.windows(4).any(|window| window == b"\r\n\r\n")
                    || request.len() > 16 * 1024
                {
                    break;
                }
            }
            Err(_) => return,
        }
    }
    let text = String::from_utf8_lossy(&request);
    let mut lines = text.split("\r\n");
    let Some(request_line) = lines.next() else {
        return;
    };
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");
    if !matches!(method, "GET" | "HEAD") || !target.starts_with("/stream.mkv") {
        let _ = stream
            .write_all(b"HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n");
        let _ = stream.flush();
        let _ = stream.shutdown(Shutdown::Both);
        return;
    }
    let data = match std::fs::read(path) {
        Ok(data) => data,
        Err(_) => {
            let _ = stream.write_all(
                b"HTTP/1.1 500 Internal Server Error\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
            );
            let _ = stream.flush();
            let _ = stream.shutdown(Shutdown::Both);
            return;
        }
    };
    let total = data.len();
    let mut range_start = 0usize;
    let mut range_end = total.saturating_sub(1);
    let mut partial = false;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if !name.eq_ignore_ascii_case("range") {
            continue;
        }
        let Some(spec) = value.trim().strip_prefix("bytes=") else {
            continue;
        };
        let first = spec.split(',').next().unwrap_or("").trim();
        let Some((start_raw, end_raw)) = first.split_once('-') else {
            continue;
        };
        if start_raw.is_empty() {
            if let Ok(suffix) = end_raw.parse::<usize>() {
                range_start = total.saturating_sub(suffix);
                range_end = total.saturating_sub(1);
                partial = true;
            }
        } else if let Ok(start) = start_raw.parse::<usize>() {
            range_start = start.min(total.saturating_sub(1));
            range_end = if end_raw.is_empty() {
                total.saturating_sub(1)
            } else {
                end_raw
                    .parse::<usize>()
                    .unwrap_or(total.saturating_sub(1))
                    .min(total.saturating_sub(1))
            };
            if range_end < range_start {
                range_end = total.saturating_sub(1);
            }
            partial = true;
        }
    }
    let body = if method == "HEAD" || total == 0 {
        &[][..]
    } else {
        &data[range_start..=range_end]
    };
    let status = if partial {
        "206 Partial Content"
    } else {
        "200 OK"
    };
    let mut header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: video/x-matroska\r\nAccept-Ranges: bytes\r\nConnection: close\r\n"
    );
    if partial {
        header.push_str(&format!(
            "Content-Range: bytes {range_start}-{range_end}/{total}\r\n"
        ));
    }
    header.push_str(&format!("Content-Length: {}\r\n\r\n", body.len()));
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
    let _ = stream.shutdown(Shutdown::Both);
}

fn wait_for_event<F>(
    events: &Receiver<PlaybackEvent>,
    timeout: Duration,
    mut predicate: F,
) -> Option<PlaybackEvent>
where
    F: FnMut(&PlaybackEvent) -> bool,
{
    let deadline = Instant::now() + timeout;
    loop {
        let remaining = deadline.checked_duration_since(Instant::now())?;
        match events.recv_timeout(remaining) {
            Ok(event) => {
                if predicate(&event) {
                    return Some(event);
                }
            }
            Err(_) => return None,
        }
    }
}

fn pump_controller_until<F>(
    controller: &mut PlaybackController,
    events: &Receiver<PlaybackEvent>,
    timeout: Duration,
    mut predicate: F,
) -> bool
where
    F: FnMut(&PlaybackController) -> bool,
{
    let deadline = Instant::now() + timeout;
    loop {
        if predicate(controller) {
            return true;
        }
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            return predicate(controller);
        };
        match events.recv_timeout(remaining.min(Duration::from_millis(50))) {
            Ok(event) => {
                let _ = controller.handle_backend_event(event);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return predicate(controller),
        }
    }
}

fn pump_controller_for_event<F>(
    controller: &mut PlaybackController,
    events: &Receiver<PlaybackEvent>,
    timeout: Duration,
    mut predicate: F,
) -> Option<PlaybackEvent>
where
    F: FnMut(&PlaybackEvent) -> bool,
{
    let deadline = Instant::now() + timeout;
    loop {
        let remaining = deadline.checked_duration_since(Instant::now())?;
        match events.recv_timeout(remaining) {
            Ok(event) => {
                let matched = predicate(&event);
                let _ = controller.handle_backend_event(event.clone());
                if matched {
                    return Some(event);
                }
            }
            Err(RecvTimeoutError::Timeout) | Err(RecvTimeoutError::Disconnected) => return None,
        }
    }
}

fn pump_controller_for(
    controller: &mut PlaybackController,
    events: &Receiver<PlaybackEvent>,
    duration: Duration,
) {
    let deadline = Instant::now() + duration;
    while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        match events.recv_timeout(remaining.min(Duration::from_millis(50))) {
            Ok(event) => {
                let _ = controller.handle_backend_event(event);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

fn wait_for_frame(
    backend: &MpvBackend,
    frame_rx: &Receiver<u64>,
    after_generation: u64,
    timeout: Duration,
) -> Option<VideoFrame> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(frame) = backend.frames().take_if_newer(after_generation) {
            return Some(frame);
        }
        let remaining = deadline.checked_duration_since(Instant::now())?;
        match frame_rx.recv_timeout(remaining.min(Duration::from_millis(100))) {
            Ok(_) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return None,
        }
    }
}

fn load(backend: &MpvBackend, path: &Path, start: Option<f64>) {
    backend
        .send_command(PlaybackCommand::Load {
            source: MediaSource::LocalPath(path.to_path_buf()),
            start_position_secs: start,
        })
        .expect("send Load");
}

fn fnv1a_feed(hash: &mut u64, byte: u8) {
    *hash ^= u64::from(byte);
    *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
}

/// Normalized frame content fingerprint over width, height and each pixel's
/// RGB channels sorted ascending. Ignoring alpha and channel order makes it
/// stable across EGL PBO and software renderer pixel layouts while still
/// distinguishing different decoded video frames.
fn frame_fingerprint(frame: &VideoFrame) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in frame
        .width
        .to_le_bytes()
        .into_iter()
        .chain(frame.height.to_le_bytes())
    {
        fnv1a_feed(&mut hash, byte);
    }
    let width_bytes = frame.width as usize * 4;
    let stride = frame.stride as usize;
    if width_bytes == 0 || stride < width_bytes {
        return hash;
    }
    for row in 0..frame.height as usize {
        let start = row * stride;
        let Some(pixels) = frame.pixels.get(start..start + width_bytes) else {
            break;
        };
        for pixel in pixels.as_chunks::<4>().0 {
            let mut rgb = [pixel[0], pixel[1], pixel[2]];
            rgb.sort_unstable();
            for channel in rgb {
                fnv1a_feed(&mut hash, channel);
            }
        }
    }
    hash
}

fn center_bgra(frame: &VideoFrame) -> (u8, u8, u8, u8) {
    let x = frame.width / 2;
    let y = frame.height / 2;
    let offset = (y as usize) * (frame.stride as usize) + (x as usize) * 4;
    (
        frame.pixels[offset],
        frame.pixels[offset + 1],
        frame.pixels[offset + 2],
        frame.pixels[offset + 3],
    )
}

fn frame_fingerprint_diagnostic(frame: &VideoFrame) -> String {
    let (blue, green, red, alpha) = center_bgra(frame);
    format!(
        "{}x{} stride {} generation {} fingerprint=0x{:016x} center BGRA=({blue}, {green}, {red}, {alpha})",
        frame.width,
        frame.height,
        frame.stride,
        frame.pts_generation,
        frame_fingerprint(frame)
    )
}

/// True when a BGRA buffer at `stride` bytes per row has two distinct BGR
/// pixels and at least one BGR channel brighter than 32. Alpha is ignored: the
/// EGL PBO path may return arbitrary alpha bytes, and an opaque black frame
/// (`0, 0, 0, 255`) must never count as visible content.
fn bgr_pixels_have_visible_content(pixels: &[u8], stride: usize, width: u32, height: u32) -> bool {
    let row_bytes = width as usize * 4;
    let Some(total_bytes) = stride.checked_mul(height as usize) else {
        return false;
    };
    if width == 0 || height == 0 || stride < row_bytes || pixels.len() < total_bytes {
        return false;
    }
    let mut first_bgr: Option<[u8; 3]> = None;
    let mut differs = false;
    let mut max_bgr = 0u8;
    for row in 0..height as usize {
        let start = row * stride;
        let Some(row_pixels) = pixels.get(start..start + row_bytes) else {
            return false;
        };
        for pixel in row_pixels.as_chunks::<4>().0 {
            let bgr = [pixel[0], pixel[1], pixel[2]];
            match first_bgr {
                Some(first) if bgr != first => differs = true,
                None => first_bgr = Some(bgr),
                _ => {}
            }
            max_bgr = max_bgr.max(pixel[0]).max(pixel[1]).max(pixel[2]);
        }
    }
    differs && max_bgr > 32
}

fn frame_has_visible_content(
    frame: &VideoFrame,
    expected_width: u32,
    expected_height: u32,
) -> bool {
    if frame.width != expected_width
        || frame.height != expected_height
        || frame.stride != expected_width * 4
        || frame.pixels.len() != (expected_width * expected_height * 4) as usize
        || !frame.is_consistent()
    {
        return false;
    }
    bgr_pixels_have_visible_content(
        &frame.pixels,
        frame.stride as usize,
        frame.width,
        frame.height,
    )
}

fn wait_for_stable_frame_fingerprint(
    backend: &MpvBackend,
    frame_rx: &Receiver<u64>,
    after_generation: u64,
    expected_width: u32,
    expected_height: u32,
    timeout: Duration,
) -> (VideoFrame, u64) {
    let deadline = Instant::now() + timeout;
    let mut seen_generation = after_generation;
    let mut observed_frames = 0usize;
    let mut valid_frames = 0usize;
    let mut previous_fingerprint: Option<u64> = None;
    let mut last_observed: Option<String> = None;
    loop {
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            panic!(
                "timed out waiting for stable static frame after generation {after_generation}: observed {observed_frames} frame(s), {valid_frames} with visible content; last observed={}",
                last_observed.as_deref().unwrap_or("none")
            );
        };
        let Some(frame) = wait_for_frame(backend, frame_rx, seen_generation, remaining) else {
            panic!(
                "no stable static frame published before timeout after generation {after_generation}: observed {observed_frames} frame(s), {valid_frames} with visible content; last observed={}",
                last_observed.as_deref().unwrap_or("none")
            );
        };
        observed_frames += 1;
        seen_generation = frame.pts_generation;
        let diagnostic = frame_fingerprint_diagnostic(&frame);
        if !frame_has_visible_content(&frame, expected_width, expected_height) {
            last_observed = Some(format!("{diagnostic} (visible content check failed)"));
            continue;
        }
        let fingerprint = frame_fingerprint(&frame);
        valid_frames += 1;
        let stable = previous_fingerprint == Some(fingerprint);
        previous_fingerprint = Some(fingerprint);
        last_observed = Some(diagnostic);
        if stable {
            return (frame, fingerprint);
        }
    }
}

fn wait_for_different_frame_content(
    backend: &MpvBackend,
    frame_rx: &Receiver<u64>,
    after_generation: u64,
    old_fingerprint: u64,
    expected_width: u32,
    expected_height: u32,
    timeout: Duration,
) -> (VideoFrame, u64) {
    let deadline = Instant::now() + timeout;
    let mut seen_generation = after_generation;
    let mut observed_frames = 0usize;
    let mut last_observed: Option<String> = None;
    loop {
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            panic!(
                "timed out waiting for new frame content after generation {after_generation}: observed {observed_frames} frame(s); old fingerprint=0x{old_fingerprint:016x}; last observed={}",
                last_observed.as_deref().unwrap_or("none")
            );
        };
        let Some(frame) = wait_for_frame(backend, frame_rx, seen_generation, remaining) else {
            panic!(
                "no new frame content published before timeout after generation {after_generation}: observed {observed_frames} frame(s); old fingerprint=0x{old_fingerprint:016x}; last observed={}",
                last_observed.as_deref().unwrap_or("none")
            );
        };
        observed_frames += 1;
        seen_generation = frame.pts_generation;
        let diagnostic = frame_fingerprint_diagnostic(&frame);
        let fingerprint = frame_fingerprint(&frame);
        if fingerprint != old_fingerprint
            && frame_has_visible_content(&frame, expected_width, expected_height)
        {
            return (frame, fingerprint);
        }
        last_observed = Some(if fingerprint == old_fingerprint {
            format!("{diagnostic} (stale old content)")
        } else {
            format!("{diagnostic} (visible content check failed)")
        });
    }
}

fn assert_frame_has_content(frame: &VideoFrame, expected_width: u32, expected_height: u32) {
    assert_eq!(frame.width, expected_width, "frame width");
    assert_eq!(frame.height, expected_height, "frame height");
    assert_eq!(frame.stride, expected_width * 4, "tight BGRA stride");
    assert_eq!(
        frame.pixels.len(),
        (expected_width * expected_height * 4) as usize,
        "BGRA buffer size"
    );
    assert!(frame.is_consistent());
    assert_eq!(frame.format, lumina_backend_mpv::PixelFormat::Bgra8);
    assert!(frame.pts_generation > 0);
    // testsrc produces color bars, so the BGR channels must not be uniform or
    // all-black; alpha is ignored because the EGL readback alpha is arbitrary.
    assert!(
        bgr_pixels_have_visible_content(
            &frame.pixels,
            frame.stride as usize,
            frame.width,
            frame.height
        ),
        "frame looks uniform/blank or all black: {}",
        frame_fingerprint_diagnostic(frame)
    );
}

#[test]
fn auto_renderer_loads_plays_seeks_and_shuts_down() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let video: PathBuf = dir.path().join("smoke.mp4");
    generate_test_video(&video);

    let config = Config::default();
    let mut engine_config = headless_engine_config(&config);
    engine_config.initial_viewport = (320, 180);
    engine_config.volume = 80.0;
    engine_config.speed = 1.0;

    let backend = MpvBackend::spawn(engine_config).expect("spawn mpv backend");
    let kind = backend.renderer_kind();
    println!("auto-selected renderer: {kind:?} ({})", kind.label());
    assert!(
        matches!(
            kind,
            RendererKind::EglPbo | RendererKind::Metal | RendererKind::Software
        ),
        "unexpected renderer kind: {kind:?}"
    );

    let events = backend.subscribe_events();
    let frame_rx = backend.subscribe_frames();

    load(&backend, &video, None);

    // Tracks are emitted before MediaLoaded for each newly loaded file.
    let tracks = wait_for_event(
        &events,
        Duration::from_secs(10),
        |event| matches!(event, PlaybackEvent::TracksUpdated { audio, .. } if !audio.is_empty()),
    )
    .expect("TracksUpdated event");
    let PlaybackEvent::TracksUpdated { audio, subtitle } = tracks else {
        unreachable!()
    };
    assert_eq!(audio.len(), 1, "one audio track expected: {audio:?}");
    assert_eq!(audio[0].track_type, TrackType::Audio);
    assert!(audio[0].selected, "the single audio track is selected");
    assert!(subtitle.is_empty(), "test clip has no subtitles");

    let loaded = wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(event, PlaybackEvent::MediaLoaded(_))
    })
    .expect("MediaLoaded event");
    let PlaybackEvent::MediaLoaded(metadata) = loaded else {
        unreachable!()
    };
    println!("MediaLoaded: {metadata:?}");
    assert!(
        backend.analysis().generation() == 0,
        "video playback must not publish audio analysis frames"
    );
    assert!(!backend.analysis().is_active());
    assert!(metadata.has_video, "test clip has video");
    assert!(metadata.has_audio, "test clip has audio");
    assert!(
        (metadata.duration_secs - 3.0).abs() < 0.4,
        "duration ~3s, got {}",
        metadata.duration_secs
    );
    assert_eq!(metadata.width, Some(640));
    assert_eq!(metadata.height, Some(360));
    let video_codec = metadata.video_codec.clone().unwrap_or_default();
    assert!(
        video_codec.contains("264") || video_codec.contains("avc"),
        "unexpected video codec {video_codec:?}"
    );
    let audio_codec = metadata.audio_codec.clone().unwrap_or_default();
    assert!(
        audio_codec.contains("aac"),
        "unexpected audio codec {audio_codec:?}"
    );

    // Non-empty BGRA frame at the requested viewport size.
    let first =
        wait_for_frame(&backend, &frame_rx, 0, Duration::from_secs(10)).expect("first video frame");
    println!(
        "frame #{}: {}x{} stride {} ({} bytes)",
        first.pts_generation,
        first.width,
        first.height,
        first.stride,
        first.pixels.len()
    );
    assert_frame_has_content(&first, 320, 180);

    // Ongoing playback produces newer frames (event-driven, no polling).
    let second = wait_for_frame(
        &backend,
        &frame_rx,
        first.pts_generation,
        Duration::from_secs(10),
    )
    .expect("second video frame");
    assert!(second.pts_generation > first.pts_generation);

    // Stats update arrives with codec / hwdec / fps info.
    let stats = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(event, PlaybackEvent::StatsUpdated(stats) if !stats.video_codec.is_empty())
    })
    .expect("StatsUpdated event");
    let PlaybackEvent::StatsUpdated(stats) = stats else {
        unreachable!()
    };
    println!("Stats: {stats:?}");
    assert_eq!(stats.video_width, 640);
    assert_eq!(stats.video_height, 360);
    assert!(!stats.renderer.is_empty());
    assert!(stats.hwdec_current.is_empty() || stats.hwdec_current != "unknown");
    assert!(stats.audio_sample_rate > 0, "sample rate reported");

    // Position updates flow from the observed time-pos property.
    let position = wait_for_event(
        &events,
        Duration::from_secs(5),
        |event| matches!(event, PlaybackEvent::PositionChanged { position, .. } if *position > 0.2),
    )
    .expect("PositionChanged event");
    println!("early position event: {position:?}");

    // Seek absolute to 1.5s.
    backend
        .send_command(PlaybackCommand::SeekAbsolute(1.5))
        .unwrap();
    let seeked = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(
            event,
            PlaybackEvent::PositionChanged { position, .. } if *position >= 1.35 && *position < 2.7
        )
    })
    .expect("position after seek");
    println!("after seek: {seeked:?}");

    // Playback speed change.
    backend
        .send_command(PlaybackCommand::SetSpeed(2.0))
        .unwrap();
    let speed = wait_for_event(
        &events,
        Duration::from_secs(5),
        |event| matches!(event, PlaybackEvent::SpeedChanged(speed) if (*speed - 2.0).abs() < 0.01),
    )
    .expect("SpeedChanged(2.0)");
    println!("speed event: {speed:?}");

    // Volume and mute round-trip.
    backend
        .send_command(PlaybackCommand::SetVolume(55.0))
        .unwrap();
    let _ = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(event, PlaybackEvent::VolumeChanged { volume, .. } if (*volume - 55.0).abs() < 0.1)
    })
    .expect("VolumeChanged(55)");
    backend
        .send_command(PlaybackCommand::SetMute(true))
        .unwrap();
    let _ = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(event, PlaybackEvent::VolumeChanged { muted: true, .. })
    })
    .expect("muted");
    backend
        .send_command(PlaybackCommand::SetMute(false))
        .unwrap();
    let _ = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(event, PlaybackEvent::VolumeChanged { muted: false, .. })
    })
    .expect("unmuted");

    // Pause: mpv emits Paused and rendering must stop completely.
    backend.send_command(PlaybackCommand::Pause).unwrap();
    let _ = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(event, PlaybackEvent::StateChanged(PlaybackStatus::Paused))
    })
    .expect("paused state");
    // mpv may deliver one final redraw right after pausing (to settle the
    // displayed frame), then rendering must become completely quiet.
    std::thread::sleep(Duration::from_millis(450));
    let published_before = backend.frames().published_count();
    let seen_generation = backend.frames().latest_generation();
    std::thread::sleep(Duration::from_millis(600));
    let published_after = backend.frames().published_count();
    assert_eq!(
        published_before, published_after,
        "no frames should be rendered while paused (event-driven refresh)"
    );
    assert!(
        backend.frames().take_if_newer(seen_generation).is_none(),
        "no new frame should be published while paused"
    );

    // Resume at 1.0x, seek close to the end and verify EOF is reported.
    backend.send_command(PlaybackCommand::Play).unwrap();
    let _ = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(event, PlaybackEvent::StateChanged(PlaybackStatus::Playing))
    })
    .expect("playing state after resume");
    backend
        .send_command(PlaybackCommand::SetSpeed(1.0))
        .unwrap();
    let _ = wait_for_event(
        &events,
        Duration::from_secs(5),
        |event| matches!(event, PlaybackEvent::SpeedChanged(speed) if (*speed - 1.0).abs() < 0.01),
    )
    .expect("speed reset to 1.0");
    backend
        .send_command(PlaybackCommand::SeekAbsolute(2.4))
        .unwrap();
    let eof = wait_for_event(&events, Duration::from_secs(8), |event| {
        matches!(event, PlaybackEvent::EndOfFile { .. })
    })
    .expect("EndOfFile event");
    assert_eq!(
        eof,
        PlaybackEvent::EndOfFile {
            reason: EofReason::Eof
        },
        "keep-open must still report a clean EOF"
    );

    // Reload with a resume offset (loadfile start=+1.5) and confirm playback
    // begins near 1.5s.
    load(&backend, &video, Some(1.5));
    let _ = wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(event, PlaybackEvent::MediaLoaded(_))
    })
    .expect("MediaLoaded after reload");
    let resumed = wait_for_event(&events, Duration::from_secs(8), |event| {
        matches!(event, PlaybackEvent::PositionChanged { position, .. } if *position >= 1.4)
    })
    .expect("playback resumed at 1.5s");
    println!("resumed position: {resumed:?}");

    let started = Instant::now();
    backend.shutdown();
    let elapsed = started.elapsed();
    println!("shutdown took {elapsed:?}");
    assert!(
        elapsed < Duration::from_secs(5),
        "shutdown should be prompt, took {elapsed:?}"
    );
    assert!(
        backend.send_command(PlaybackCommand::Pause).is_err(),
        "commands after shutdown must fail cleanly"
    );
}

#[test]
fn software_fallback_renders_bgra_frames_and_resizes() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("smoke.mp4");
    generate_test_video(&video);

    let mut engine_config = headless_engine_config(&Config::default());
    engine_config.initial_viewport = (160, 90);
    engine_config.force_software_renderer = true;
    engine_config.hwdec = lumina_core::HwDecMode::Off;

    let backend = MpvBackend::spawn(engine_config).expect("spawn software backend");
    assert_eq!(backend.renderer_kind(), RendererKind::Software);
    println!("software renderer: {}", backend.renderer_kind().label());

    let events = backend.subscribe_events();
    let frame_rx = backend.subscribe_frames();
    load(&backend, &video, None);

    let _ = wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(event, PlaybackEvent::MediaLoaded(_))
    })
    .expect("MediaLoaded event");

    let first =
        wait_for_frame(&backend, &frame_rx, 0, Duration::from_secs(10)).expect("software frame");
    assert_frame_has_content(&first, 160, 90);
    // Software output must be opaque BGRA (alpha forced to 255).
    assert!(
        first
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[3] == 255),
        "software frames must have opaque alpha"
    );
    println!(
        "software frame #{}: {}x{} ({} bytes)",
        first.pts_generation,
        first.width,
        first.height,
        first.pixels.len()
    );

    // Resize while playing: a frame with the new dimensions must appear.
    backend
        .send_command(PlaybackCommand::ResizeViewport {
            width: 240,
            height: 136,
        })
        .unwrap();
    // Skip frames still produced at the old size while the asynchronous
    // ResizeViewport command was in flight, until the resized frame arrives.
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut seen_generation = first.pts_generation;
    let mut last_observed = (first.width, first.height);
    let resized = loop {
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            panic!(
                "no resized frame produced before timeout: last observed {}x{} at generation {seen_generation}",
                last_observed.0, last_observed.1
            );
        };
        let Some(frame) = wait_for_frame(&backend, &frame_rx, seen_generation, remaining) else {
            panic!(
                "no resized frame produced before timeout: last observed {}x{} at generation {seen_generation}",
                last_observed.0, last_observed.1
            );
        };
        seen_generation = frame.pts_generation;
        last_observed = (frame.width, frame.height);
        if frame.width == 240 && frame.height == 136 {
            break frame;
        }
    };
    assert_frame_has_content(&resized, 240, 136);
    assert!(
        resized
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[3] == 255)
    );

    // Stats report the software renderer name.
    let stats = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(event, PlaybackEvent::StatsUpdated(stats) if stats.renderer.contains("Software"))
    })
    .expect("StatsUpdated with software renderer");
    let PlaybackEvent::StatsUpdated(stats) = stats else {
        unreachable!()
    };
    assert!(stats.renderer.contains("Software"), "{stats:?}");

    backend.shutdown();
}

#[test]
fn audio_only_file_reports_no_video_and_produces_no_frames() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let audio = dir.path().join("tone.m4a");
    generate_test_audio(&audio);

    let mut engine_config = headless_engine_config(&Config::default());
    engine_config.initial_viewport = (160, 90);
    engine_config.force_software_renderer = true;
    let backend = MpvBackend::spawn(engine_config).expect("spawn mpv backend");
    let events = backend.subscribe_events();
    load(&backend, &audio, None);

    let tracks = wait_for_event(
        &events,
        Duration::from_secs(10),
        |event| matches!(event, PlaybackEvent::TracksUpdated { audio, .. } if !audio.is_empty()),
    )
    .expect("TracksUpdated for audio file");
    let PlaybackEvent::TracksUpdated {
        audio: audio_tracks,
        ..
    } = tracks
    else {
        unreachable!()
    };
    assert_eq!(audio_tracks.len(), 1);

    let loaded = wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(event, PlaybackEvent::MediaLoaded(_))
    })
    .expect("MediaLoaded for audio file");
    let PlaybackEvent::MediaLoaded(metadata) = loaded else {
        unreachable!()
    };
    println!("audio MediaLoaded: {metadata:?}");
    assert!(!metadata.has_video, "audio-only file must not report video");
    assert!(metadata.has_audio);
    assert_eq!(metadata.width, None);
    assert!((metadata.duration_secs - 1.5).abs() < 0.4);
    assert!(metadata.audio_codec.is_some());

    // audio-display=no keeps embedded covers from becoming video tracks.
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(
        backend.frames().published_count(),
        0,
        "no video frames should be rendered for an audio-only file"
    );

    // The decoupled PCM analysis worker publishes live spectrum frames.
    let analysis = backend.analysis();
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut latest_generation = 0;
    let mut saw_spectrum = false;
    while Instant::now() < deadline {
        if let Some(frame) = analysis.take_if_newer(latest_generation) {
            latest_generation = frame.generation;
            assert!(
                frame
                    .spectrum
                    .iter()
                    .all(|value| (0.0..=1.0).contains(value)),
                "spectrum values must be normalized"
            );
            assert!(
                frame
                    .waveform
                    .iter()
                    .all(|sample| (-1.0..=1.0).contains(sample))
            );
            if frame.spectrum.iter().any(|value| *value > 0.01) {
                saw_spectrum = true;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(saw_spectrum, "expected live non-silent spectrum analysis");
    assert!(analysis.is_active());

    // Paused playback must stop analysis frame churn completely.
    backend.send_command(PlaybackCommand::Pause).unwrap();
    let _ = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(event, PlaybackEvent::StateChanged(PlaybackStatus::Paused))
    })
    .expect("paused state");
    let pause_deadline = Instant::now() + Duration::from_secs(5);
    while analysis.is_active() && Instant::now() < pause_deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!analysis.is_active(), "analysis did not stop after pause");
    std::thread::sleep(Duration::from_millis(250));
    let paused_generation = analysis.generation();
    std::thread::sleep(Duration::from_millis(350));
    assert_eq!(
        analysis.generation(),
        paused_generation,
        "no analysis frames should publish while paused"
    );
    backend.shutdown();
}

#[test]
fn visualizer_analysis_tracks_enabled_flag_while_playing_audio() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let audio = dir.path().join("visualizer.m4a");
    generate_test_audio_with_duration(&audio, "4");

    let mut config = Config::default();
    config.appearance.visualizer_mode = lumina_core::VisualizerMode::Off;
    let mut engine_config = headless_engine_config(&config);
    engine_config.initial_viewport = (160, 90);
    engine_config.force_software_renderer = true;
    let backend = MpvBackend::spawn(engine_config).expect("spawn mpv backend");
    let events = backend.subscribe_events();
    load(&backend, &audio, None);
    wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(event, PlaybackEvent::MediaLoaded(_))
    })
    .expect("MediaLoaded for audio file");

    let analysis = backend.analysis();
    std::thread::sleep(Duration::from_millis(350));
    assert_eq!(
        analysis.generation(),
        0,
        "visualizer off must not start auxiliary decoding"
    );
    assert!(!analysis.is_active());

    backend
        .send_command(PlaybackCommand::SetVisualizerEnabled(true))
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut latest_generation = 0;
    let mut saw_spectrum = false;
    while Instant::now() < deadline {
        if let Some(frame) = analysis.take_if_newer(latest_generation) {
            latest_generation = frame.generation;
            if frame.spectrum.iter().any(|value| *value > 0.01) {
                saw_spectrum = true;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        saw_spectrum,
        "enabling the visualizer should publish live spectrum frames"
    );

    backend
        .send_command(PlaybackCommand::SetVisualizerEnabled(false))
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline && analysis.is_active() {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        !analysis.is_active(),
        "disabling visualizer must stop analysis"
    );
    std::thread::sleep(Duration::from_millis(250));
    let stopped_generation = analysis.generation();
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(
        analysis.generation(),
        stopped_generation,
        "stopped visualizer must not publish further frames"
    );
    backend.shutdown();
}

#[test]
fn crossfade_gain_scales_volume_without_spurious_volume_events() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let audio = dir.path().join("crossfade.m4a");
    generate_test_audio(&audio);

    let mut engine_config = headless_engine_config(&Config::default());
    engine_config.initial_viewport = (160, 90);
    engine_config.force_software_renderer = true;
    let backend = MpvBackend::spawn(engine_config).expect("spawn mpv backend");
    let events = backend.subscribe_events();
    load(&backend, &audio, None);
    wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(event, PlaybackEvent::MediaLoaded(_))
    })
    .expect("MediaLoaded for audio file");

    for gain in [0.5, 0.2, 0.75, 1.0] {
        backend
            .send_command(PlaybackCommand::SetCrossfadeGain(gain))
            .unwrap();
    }
    backend
        .send_command(PlaybackCommand::SetVolume(55.0))
        .unwrap();
    backend.send_command(PlaybackCommand::Pause).unwrap();

    let deadline = Instant::now() + Duration::from_secs(8);
    let mut paused = false;
    let mut failures = Vec::new();
    let mut volume_events = Vec::new();
    while Instant::now() < deadline && !paused {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match events.recv_timeout(remaining) {
            Ok(PlaybackEvent::StateChanged(PlaybackStatus::Paused)) => paused = true,
            Ok(PlaybackEvent::VolumeChanged { volume, .. }) => volume_events.push(volume),
            Ok(PlaybackEvent::Error(message)) => failures.push(format!("error: {message}")),
            Ok(PlaybackEvent::Warning(message)) => failures.push(format!("warning: {message}")),
            Ok(_) => {}
            Err(_) => break,
        }
    }
    assert!(paused, "Pause was not processed after crossfade commands");
    assert!(
        failures.is_empty(),
        "unexpected crossfade command failures: {failures:?}"
    );
    assert_eq!(
        volume_events,
        vec![55.0],
        "crossfade gain echoes must not leak into VolumeChanged events"
    );
    backend.shutdown();
}

#[test]
fn subtitle_style_and_hwdec_switching_execute_cleanly() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("style.mp4");
    generate_test_video(&video);

    let mut engine_config = headless_engine_config(&Config::default());
    engine_config.initial_viewport = (160, 90);
    engine_config.force_software_renderer = true;
    let backend = MpvBackend::spawn(engine_config).expect("spawn mpv backend");
    let events = backend.subscribe_events();
    load(&backend, &video, None);
    let _ = wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(event, PlaybackEvent::MediaLoaded(_))
    })
    .expect("MediaLoaded event");

    backend
        .send_command(PlaybackCommand::UpdateSubtitleStyle(SubtitleConfig {
            font: "Noto Sans CJK SC".into(),
            font_size: 40.0,
            secondary_font_size: 28.0,
            codepage: "utf-8".into(),
            auto_load: true,
            scale: 1.25,
            pos: 92,
            color: "#FFE066".into(),
            border_size: 1.5,
            border_color: "#CC000000".into(),
            bg_opacity: 0.35,
            bold: true,
            override_ass: true,
            ..SubtitleConfig::default()
        }))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetHwDecMode(HwDecMode::Off))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetHwDecMode(HwDecMode::AutoSafe))
        .unwrap();
    backend.send_command(PlaybackCommand::Pause).unwrap();

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut paused = false;
    let mut failures = Vec::new();
    while Instant::now() < deadline && !paused {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match events.recv_timeout(remaining) {
            Ok(PlaybackEvent::StateChanged(PlaybackStatus::Paused)) => paused = true,
            Ok(PlaybackEvent::Error(message)) => failures.push(format!("error: {message}")),
            Ok(PlaybackEvent::Warning(message))
                if message.starts_with("sub-")
                    || message.starts_with("hwdec")
                    || message.starts_with("secondary-sub-scale") =>
            {
                failures.push(format!("warning: {message}"));
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    assert!(paused, "Pause was not processed after style/hwdec commands");
    assert!(
        failures.is_empty(),
        "unexpected command failures: {failures:?}"
    );
    backend.shutdown();
}

#[test]
fn chapters_ab_loop_frame_step_screenshots_and_video_audio_controls() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("chapters.mkv");
    generate_chaptered_video(&video);

    let mut engine_config = headless_engine_config(&Config::default());
    engine_config.initial_viewport = (160, 90);
    engine_config.force_software_renderer = true;
    let backend = MpvBackend::spawn(engine_config).expect("spawn mpv backend");
    let events = backend.subscribe_events();
    let frame_rx = backend.subscribe_frames();
    load(&backend, &video, None);

    let chapters_event = wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(event, PlaybackEvent::ChaptersUpdated(_))
    })
    .expect("ChaptersUpdated event");
    let PlaybackEvent::ChaptersUpdated(chapters) = chapters_event else {
        unreachable!();
    };
    assert_eq!(chapters.len(), 3, "three chapters expected: {chapters:?}");
    assert!((chapters[0].start_secs - 0.0).abs() < 0.2);
    assert!((chapters[1].start_secs - 2.0).abs() < 0.2);
    assert!((chapters[2].start_secs - 4.0).abs() < 0.2);
    assert_eq!(chapters[0].title, "Intro");
    assert_eq!(chapters[1].title, "Middle");
    assert_eq!(chapters[2].title, "Outro");

    let _ = wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(event, PlaybackEvent::MediaLoaded(_))
    })
    .expect("MediaLoaded event");

    // Seek to chapter 1 (starts at 2s).
    backend
        .send_command(PlaybackCommand::SeekChapter(1))
        .unwrap();
    let _ = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(
            event,
            PlaybackEvent::PositionChanged { position, .. } if *position >= 1.75 && *position < 2.8
        )
    })
    .expect("position after SeekChapter(1)");

    // Pause and confirm frame stepping produces a new frame for both directions.
    backend.send_command(PlaybackCommand::Pause).unwrap();
    let _ = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(event, PlaybackEvent::StateChanged(PlaybackStatus::Paused))
    })
    .expect("paused state");
    std::thread::sleep(Duration::from_millis(250));
    let before_step = backend.frames().latest_generation();
    backend
        .send_command(PlaybackCommand::FrameStepForward)
        .unwrap();
    let stepped_forward = wait_for_frame(&backend, &frame_rx, before_step, Duration::from_secs(5))
        .expect("frame after FrameStepForward while paused");
    assert!(stepped_forward.pts_generation > before_step);
    backend
        .send_command(PlaybackCommand::FrameStepBackward)
        .unwrap();
    let stepped_back = wait_for_frame(
        &backend,
        &frame_rx,
        stepped_forward.pts_generation,
        Duration::from_secs(5),
    )
    .expect("frame after FrameStepBackward while paused");
    assert!(stepped_back.pts_generation > stepped_forward.pts_generation);

    // A-B loop seeks back to A when the current position is beyond B.
    backend
        .send_command(PlaybackCommand::SeekAbsolute(3.5))
        .unwrap();
    let _ = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(
            event,
            PlaybackEvent::PositionChanged { position, .. } if *position >= 3.2
        )
    })
    .expect("position after SeekAbsolute(3.5)");
    backend
        .send_command(PlaybackCommand::SetAbLoop {
            a: Some(1.0),
            b: Some(2.0),
        })
        .unwrap();
    let _ = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(
            event,
            PlaybackEvent::PositionChanged { position, .. } if *position >= 0.9 && *position < 1.6
        )
    })
    .expect("A-B loop seek back to A");

    // Screenshots in both modes (valid non-empty PNG files).
    let shots = dir.path().join("screenshots");
    for (name, mode) in [
        ("with_subtitles.png", ScreenshotMode::Subtitles),
        ("video_only.png", ScreenshotMode::Video),
    ] {
        let path = shots.join(name);
        backend
            .send_command(PlaybackCommand::TakeScreenshot {
                path: path.clone(),
                mode,
            })
            .unwrap();
        let outcome = wait_for_event(&events, Duration::from_secs(8), |event| {
            matches!(
                event,
                PlaybackEvent::ScreenshotSaved(_) | PlaybackEvent::ScreenshotFailed(_)
            )
        })
        .expect("screenshot outcome event");
        match outcome {
            PlaybackEvent::ScreenshotSaved(saved) => assert_eq!(saved, path),
            PlaybackEvent::ScreenshotFailed(message) => {
                panic!("screenshot {name} failed: {message}");
            }
            _ => unreachable!(),
        }
        let bytes = std::fs::read(&path).expect("screenshot file");
        assert!(bytes.len() > 100, "screenshot should not be empty");
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "valid PNG header");
    }

    // Video transform and color adjustments force immediate redraws while paused.
    let before_transform = backend.frames().latest_generation();
    backend
        .send_command(PlaybackCommand::SetVideoTransform(VideoTransform {
            rotation: VideoRotation::Deg90,
            flip_h: true,
            flip_v: true,
            aspect: AspectRatio::Ratio4x3,
            zoom: 0.4,
            pan_x: 0.1,
            pan_y: -0.05,
        }))
        .unwrap();
    let _ = wait_for_frame(
        &backend,
        &frame_rx,
        before_transform,
        Duration::from_secs(5),
    )
    .expect("frame after SetVideoTransform while paused");
    let before_color = backend.frames().latest_generation();
    backend
        .send_command(PlaybackCommand::SetVideoAdjustments(VideoAdjustments {
            brightness: 20.0,
            contrast: 15.0,
            saturation: 10.0,
            gamma: 5.0,
            hue: -10.0,
        }))
        .unwrap();
    let _ = wait_for_frame(&backend, &frame_rx, before_color, Duration::from_secs(5))
        .expect("frame after SetVideoAdjustments while paused");

    backend
        .send_command(PlaybackCommand::SetAudioDelay(0.25))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetAudioEqualizer(AudioEqualizer {
            enabled: true,
            preset: AudioEqPreset::Custom,
            bands: [5.5, 5.0, 4.0, 2.5, 0.5, 0.0, -0.5, -1.0, -1.5, -2.0],
        }))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetAudioEqualizer(AudioEqualizer::default()))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetAudioDelay(0.0))
        .unwrap();

    // Surface any command failures/warnings that libmpv reported.
    let deadline = Instant::now() + Duration::from_millis(500);
    let mut failures = Vec::new();
    while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        match events.recv_timeout(remaining) {
            Ok(PlaybackEvent::Error(message)) => failures.push(format!("error: {message}")),
            Ok(PlaybackEvent::Warning(message)) => failures.push(format!("warning: {message}")),
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) => break,
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    assert!(
        failures.is_empty(),
        "unexpected command failures: {failures:?}"
    );

    backend.shutdown();
}

#[test]
fn audio_devices_event_is_retained_for_late_subscribers() {
    init_tracing();
    let backend =
        MpvBackend::spawn(headless_engine_config(&Config::default())).expect("spawn mpv backend");
    let events = backend.subscribe_events();
    let event = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(event, PlaybackEvent::AudioDevicesUpdated { .. })
    })
    .expect("initial AudioDevicesUpdated must replay to late subscribers");
    let PlaybackEvent::AudioDevicesUpdated { devices, active } = event else {
        unreachable!()
    };
    assert!(!active.is_empty());
    assert!(!devices.is_empty());
    backend.shutdown();
}

#[test]
fn video_probe_worker_extracts_duration_and_resolution() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let video: PathBuf = dir.path().join("probe.mp4");
    generate_test_video(&video);
    let uri = MediaSource::LocalPath(video.clone()).storage_uri();

    for (label, ffmpeg_path) in [
        ("ffmpeg", None),
        ("libmpv-fallback", Some(dir.path().join("missing-ffmpeg"))),
    ] {
        let worker = VideoProbeWorker::start(ffmpeg_path);
        worker.request(VideoProbeRequest {
            uri: uri.clone(),
            path: video.clone(),
        });
        let deadline = Instant::now() + Duration::from_secs(15);
        let result = loop {
            if let Some(result) = worker.try_recv() {
                break result;
            }
            assert!(
                Instant::now() < deadline,
                "{label} probe timed out waiting for result"
            );
            std::thread::sleep(Duration::from_millis(20));
        };
        let metadata = result.metadata.unwrap_or_else(|| {
            panic!(
                "{label} probe failed: {}",
                result.error.unwrap_or_else(|| "no error".to_string())
            )
        });
        let duration = metadata.duration_secs.expect("duration");
        assert!(
            (duration - 3.0).abs() < 0.25,
            "{label} duration {duration} not near 3s"
        );
        assert_eq!(metadata.video_width, Some(640), "{label} width");
        assert_eq!(metadata.video_height, Some(360), "{label} height");
        worker.shutdown();
    }
}

#[test]
fn thumbnail_service_renders_caches_and_shuts_down() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let video: PathBuf = dir.path().join("thumbs.mp4");
    generate_test_video(&video);
    let source = MediaSource::LocalPath(video);

    let service = ThumbnailService::new();
    // Non-local sources are skipped cleanly.
    assert!(
        service
            .request(
                &MediaSource::Uri("https://example.com/stream.m3u8".into()),
                1.0,
                3.0
            )
            .is_none()
    );

    // First request queues a frame; subsequent polling receives it.
    assert!(service.request(&source, 1.0, 3.0).is_none());
    let frame = service
        .recv_timeout(Duration::from_secs(10))
        .expect("thumbnail frame");
    assert_eq!(frame.uri, source.storage_uri());
    assert_eq!(frame.bucket_secs, 1);
    assert!((frame.timestamp_secs - 1.0).abs() < 1e-9);
    assert_eq!(frame.width, 200);
    assert_eq!(frame.height, 112);
    assert_eq!(frame.pixels.len(), (200 * 112 * 4) as usize);
    // Opaque BGRA and non-uniform test pattern content.
    assert!(
        frame
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|px| px[3] == 255)
    );
    assert!(
        bgr_pixels_have_visible_content(&frame.pixels, 200 * 4, 200, 112),
        "thumbnail looks blank or all black"
    );

    // Same bucket (even at a slightly different timestamp) is a cache hit.
    let cached = service
        .request(&source, 1.2, 3.0)
        .expect("cache hit should be returned synchronously");
    assert_eq!(cached.bucket_secs, frame.bucket_secs);
    assert_eq!(cached.width, frame.width);
    assert_eq!(cached.height, frame.height);
    assert_eq!(cached.pixels, frame.pixels);
    assert!(service.try_recv().is_none());

    // A different bucket decodes another frame.
    assert!(service.request(&source, 2.0, 3.0).is_none());
    let second = service
        .recv_timeout(Duration::from_secs(10))
        .expect("second thumbnail frame");
    assert_eq!(second.bucket_secs, 2);
    assert_eq!(second.width, 200);
    assert_eq!(second.height, 112);
    assert_eq!(second.pixels.len(), frame.pixels.len());

    // Timestamp zero also renders via the fast keyframe seek path.
    assert!(service.request(&source, 0.0, 3.0).is_none());
    let first_bucket = service
        .recv_timeout(Duration::from_secs(10))
        .expect("first-bucket thumbnail frame");
    assert_eq!(first_bucket.bucket_secs, 0);
    assert_eq!(first_bucket.width, 200);
    assert_eq!(first_bucket.height, 112);
    assert_eq!(first_bucket.pixels.len(), frame.pixels.len());

    // Known audio-only sources are skipped without spawning/rendering.
    let audio: PathBuf = dir.path().join("song.flac");
    std::fs::write(&audio, b"not really audio").unwrap();
    assert!(
        service
            .request(&MediaSource::LocalPath(audio), 1.0, 3.0)
            .is_none()
    );
    assert!(service.try_recv().is_none());

    service.shutdown();
    // Idempotent shutdown and requests after shutdown.
    service.shutdown();
    assert!(service.request(&source, 0.0, 3.0).is_none());
}

// macOS ffmpeg rejects non-UTF-8 filenames with "Illegal byte sequence", and
// Windows paths are UTF-16, so this test only applies to Linux desktop.
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
#[test]
fn non_utf8_local_path_plays_and_renders_thumbnail() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let name = OsString::from_vec(b"non-utf8-\xff-clip.mp4".to_vec());
    let video = dir.path().join(name);
    generate_test_video(&video);
    let source = MediaSource::LocalPath(video);

    let mut engine_config = headless_engine_config(&Config::default());
    engine_config.initial_viewport = (160, 90);
    engine_config.force_software_renderer = true;
    let backend = MpvBackend::spawn(engine_config).expect("spawn mpv backend");
    let events = backend.subscribe_events();
    let frame_rx = backend.subscribe_frames();
    backend
        .send_command(PlaybackCommand::Load {
            source: source.clone(),
            start_position_secs: None,
        })
        .unwrap();
    let loaded = wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(event, PlaybackEvent::MediaLoaded(_))
    })
    .expect("non-UTF-8 media should load in libmpv");
    let PlaybackEvent::MediaLoaded(metadata) = loaded else {
        unreachable!()
    };
    assert!(metadata.has_video && metadata.has_audio);
    let frame = wait_for_frame(&backend, &frame_rx, 0, Duration::from_secs(10))
        .expect("first frame from non-UTF-8 path");
    assert_frame_has_content(&frame, 160, 90);
    backend.shutdown();

    let service = ThumbnailService::new();
    assert!(service.request(&source, 1.0, 3.0).is_none());
    let thumbnail = service
        .recv_timeout(Duration::from_secs(10))
        .expect("thumbnail from non-UTF-8 path");
    assert_eq!(thumbnail.width, 200);
    assert_eq!(thumbnail.height, 112);
    assert!(
        bgr_pixels_have_visible_content(&thumbnail.pixels, 200 * 4, 200, 112),
        "thumbnail from non-UTF-8 path looks blank or all black"
    );
    service.shutdown();
}

#[test]
fn invalid_media_reports_error_and_engine_stays_alive() {
    init_tracing();
    let dir = tempfile::tempdir().unwrap();
    let bogus = dir.path().join("not-a-video.mp4");
    std::fs::write(&bogus, b"definitely not an mp4 file").unwrap();

    let mut engine_config = headless_engine_config(&Config::default());
    engine_config.force_software_renderer = true;
    let backend = MpvBackend::spawn(engine_config).expect("spawn mpv backend");
    let events = backend.subscribe_events();
    load(&backend, &bogus, None);

    let failure = wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(
            event,
            PlaybackEvent::Error(_)
                | PlaybackEvent::EndOfFile {
                    reason: EofReason::Error
                }
        )
    })
    .expect("load failure should surface as an error/EndOfFile");
    println!("invalid media surfaced as: {failure:?}");

    // The engine still accepts commands afterwards.
    backend
        .send_command(PlaybackCommand::SetVolume(42.0))
        .expect("engine alive after failed load");
    backend.shutdown();
}

#[test]
fn live_network_config_update_is_applied_and_playback_continues() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("network.mp4");
    generate_test_video(&video);

    let mut engine_config = headless_engine_config(&Config::default());
    engine_config.initial_viewport = (160, 90);
    engine_config.force_software_renderer = true;
    let backend = MpvBackend::spawn(engine_config).expect("spawn mpv backend");
    let events = backend.subscribe_events();

    let mut network = NetworkConfig {
        ytdl_enabled: true,
        ytdl_quality: StreamQuality::Max720p,
        proxy: Some("http://127.0.0.1:9".into()),
        user_agent: Some("LuminaTest/1.0".into()),
        referrer: Some("https://example.com/ref".into()),
        cache_max_mib: 128,
        readahead_secs: 60,
        ..NetworkConfig::default()
    };
    network
        .headers
        .insert("Authorization".into(), "Bearer super-secret".into());
    backend
        .send_command(PlaybackCommand::UpdateNetworkConfig(network))
        .unwrap();

    load(&backend, &video, None);
    let _ = wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(event, PlaybackEvent::MediaLoaded(_))
    })
    .expect("MediaLoaded after UpdateNetworkConfig");
    backend.send_command(PlaybackCommand::Pause).unwrap();
    let paused = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(event, PlaybackEvent::StateChanged(PlaybackStatus::Paused))
    });
    assert!(
        paused.is_some(),
        "playback should pause normally after network update"
    );
    backend.shutdown();
}

#[test]
fn phase5_av_controls_subtitle_styling_normalization_and_audio_devices() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("phase5.mp4");
    generate_test_video(&video);

    let mut engine_config = headless_engine_config(&Config::default());
    engine_config.initial_viewport = (160, 90);
    engine_config.force_software_renderer = true;
    let backend = MpvBackend::spawn(engine_config).expect("spawn mpv backend");
    let events = backend.subscribe_events();
    let frame_rx = backend.subscribe_frames();

    // RefreshAudioDevices emits AudioDevicesUpdated with an active device string.
    backend
        .send_command(PlaybackCommand::RefreshAudioDevices)
        .unwrap();
    let device_event = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(event, PlaybackEvent::AudioDevicesUpdated { .. })
    })
    .expect("AudioDevicesUpdated event after RefreshAudioDevices");
    let PlaybackEvent::AudioDevicesUpdated { devices, active } = device_event else {
        unreachable!()
    };
    assert!(!active.is_empty(), "active audio device should be reported");
    assert!(
        !devices.is_empty(),
        "libmpv audio-device-list should at least include auto"
    );

    load(&backend, &video, None);
    let _ = wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(event, PlaybackEvent::MediaLoaded(_))
    })
    .expect("MediaLoaded event");

    backend.send_command(PlaybackCommand::Pause).unwrap();
    let _ = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(event, PlaybackEvent::StateChanged(PlaybackStatus::Paused))
    })
    .expect("paused state");
    std::thread::sleep(Duration::from_millis(250));

    // Zoom + pan trigger a redraw while paused.
    let before_zoom = backend.frames().latest_generation();
    backend
        .send_command(PlaybackCommand::SetVideoTransform(VideoTransform {
            zoom: 0.5,
            pan_x: 0.15,
            pan_y: -0.1,
            ..VideoTransform::default()
        }))
        .unwrap();
    let after_zoom = wait_for_frame(&backend, &frame_rx, before_zoom, Duration::from_secs(5))
        .expect("frame after zoom/pan");
    assert!(after_zoom.pts_generation > before_zoom);

    // Deinterlace & tone mapping live updates trigger redraws cleanly.
    let before_deint = backend.frames().latest_generation();
    backend
        .send_command(PlaybackCommand::SetDeinterlace(DeinterlaceMode::Auto))
        .unwrap();
    let _ = wait_for_frame(&backend, &frame_rx, before_deint, Duration::from_secs(5))
        .expect("frame after SetDeinterlace");
    backend
        .send_command(PlaybackCommand::SetDeinterlace(DeinterlaceMode::Off))
        .unwrap();

    let before_tm = backend.frames().latest_generation();
    backend
        .send_command(PlaybackCommand::SetToneMapping(ToneMappingMode::Bt2390))
        .unwrap();
    let _ = wait_for_frame(&backend, &frame_rx, before_tm, Duration::from_secs(5))
        .expect("frame after SetToneMapping");

    // Extended subtitle styling applies cleanly.
    let before_sub = backend.frames().latest_generation();
    backend
        .send_command(PlaybackCommand::UpdateSubtitleStyle(SubtitleConfig {
            scale: 1.5,
            pos: 85,
            color: "#7DD3FC".into(),
            border_size: 4.0,
            border_color: "#CC000000".into(),
            bg_opacity: 0.6,
            bold: true,
            override_ass: true,
            ..SubtitleConfig::default()
        }))
        .unwrap();
    let _ = wait_for_frame(&backend, &frame_rx, before_sub, Duration::from_secs(5))
        .expect("frame after extended UpdateSubtitleStyle");

    // Loudness normalization composes alongside the 10-band equalizer without conflict.
    backend
        .send_command(PlaybackCommand::SetAudioEqualizer(AudioEqualizer {
            enabled: true,
            preset: AudioEqPreset::BassBoost,
            bands: [5.5, 5.0, 4.0, 2.5, 0.5, 0.0, -0.5, -1.0, -1.5, -2.0],
        }))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetAudioNormalization(
            AudioNormalization::Dynamic,
        ))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetAudioNormalization(
            AudioNormalization::EbuR128,
        ))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetAudioNormalization(
            AudioNormalization::Off,
        ))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetAudioEqualizer(AudioEqualizer::default()))
        .unwrap();

    // Check no command errors or filter warnings were emitted.
    let deadline = Instant::now() + Duration::from_millis(500);
    let mut failures = Vec::new();
    while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        match events.recv_timeout(remaining) {
            Ok(PlaybackEvent::Error(message)) => failures.push(format!("error: {message}")),
            Ok(PlaybackEvent::Warning(message)) => failures.push(format!("warning: {message}")),
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) | Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    assert!(
        failures.is_empty(),
        "unexpected phase 5 command failures: {failures:?}"
    );
    backend.shutdown();
}

#[test]
fn extra_mpv_options_apply_and_blocklist_protects_core_options() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("extra-options.mp4");
    generate_test_video(&video);

    let mut config = Config::default();
    config
        .advanced
        .extra_mpv_options
        .insert("volume".into(), "37".into());
    for (name, value) in [
        ("vo", "null"),
        ("vid", "no"),
        ("idle", "no"),
        ("keep-open", "no"),
        ("osc", "yes"),
        ("input-default-bindings", "yes"),
        ("definitely-not-a-real-mpv-option", "1"),
    ] {
        config
            .advanced
            .extra_mpv_options
            .insert(name.into(), value.into());
    }

    let mut engine_config = headless_engine_config(&config);
    engine_config.initial_viewport = (160, 90);
    engine_config.force_software_renderer = true;
    let backend = MpvBackend::spawn(engine_config).expect("spawn with extra mpv options");
    let events = backend.subscribe_events();
    let frame_rx = backend.subscribe_frames();

    // The accepted volume override must reach libmpv at startup (37, not 100).
    let volume_event = wait_for_event(
        &events,
        Duration::from_secs(5),
        |event| matches!(event, PlaybackEvent::VolumeChanged { volume, .. } if (*volume - 37.0).abs() < 0.01),
    );
    assert!(
        volume_event.is_some(),
        "extra_mpv_options volume override should be applied at startup"
    );

    // Blocked `idle = no`/`vo = null`/`vid = no` options must not break the
    // engine: media still loads and renders normally.
    load(&backend, &video, None);
    let loaded = wait_for_event(
        &events,
        Duration::from_secs(10),
        |event| matches!(event, PlaybackEvent::MediaLoaded(metadata) if metadata.has_video),
    )
    .expect("MediaLoaded with blocklisted extra options present");
    let _ = loaded;
    let frame = wait_for_frame(&backend, &frame_rx, 0, Duration::from_secs(10))
        .expect("frame rendered with blocklisted extra options present");
    assert_frame_has_content(&frame, 160, 90);
    backend.send_command(PlaybackCommand::Pause).unwrap();
    backend.shutdown();
}

#[test]
fn phase6_shaders_enhancements_visibility_sub_seek_languages_and_stats() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("phase6.mp4");
    generate_test_video(&video);

    let subtitle = dir.path().join("phase6.srt");
    std::fs::write(
        &subtitle,
        "1\n00:00:00,000 --> 00:00:01,000\nHello\n\n2\n00:00:01,500 --> 00:00:02,500\nWorld\n",
    )
    .unwrap();

    let shader = dir.path().join("minimal.glsl");
    std::fs::write(
        &shader,
        "//!HOOK MAIN\n//!BIND HOOKED\n//!DESC Lumina minimal passthrough\nvec4 hook() { return HOOKED_tex(HOOKED_pos); }\n",
    )
    .unwrap();

    let mut config = Config::default();
    config.video.deband = true;
    config.audio.preferred_languages = "ja,en".into();
    config.subtitles.preferred_languages = "zh,en".into();
    let mut engine_config = headless_engine_config(&config);
    engine_config.initial_viewport = (160, 90);
    engine_config.force_software_renderer = true;

    let backend = MpvBackend::spawn(engine_config).expect("spawn mpv backend");
    let events = backend.subscribe_events();
    load(&backend, &video, None);
    let _ = wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(event, PlaybackEvent::MediaLoaded(_))
    })
    .expect("MediaLoaded event");

    // MediaStats now reports container format and file size.
    let stats_event = wait_for_event(&events, Duration::from_secs(8), |event| {
        matches!(
            event,
            PlaybackEvent::StatsUpdated(stats)
                if !stats.file_format.is_empty() && stats.file_size.is_some()
        )
    })
    .expect("StatsUpdated with file_format and file_size");
    let PlaybackEvent::StatsUpdated(stats) = stats_event else {
        unreachable!()
    };
    assert!(
        stats.file_format.to_ascii_lowercase().contains("mp4")
            || stats.file_format.to_ascii_lowercase().contains("mov"),
        "unexpected file_format {:?}",
        stats.file_format
    );
    assert_eq!(
        stats.file_size,
        Some(std::fs::metadata(&video).unwrap().len()),
        "file_size should match the local file length"
    );

    backend
        .send_command(PlaybackCommand::AddExternalSubtitle(subtitle))
        .unwrap();

    // Missing shader files emit a non-fatal warning and are skipped.
    let missing = dir.path().join("missing.glsl");
    backend
        .send_command(PlaybackCommand::SetGlslShaders(vec![missing]))
        .unwrap();
    let warning = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(
            event,
            PlaybackEvent::Warning(message) if message.contains("shader file not found")
        )
    })
    .expect("missing shader warning");
    let PlaybackEvent::Warning(message) = warning else {
        unreachable!()
    };
    assert!(message.contains("missing.glsl"));

    // Apply a valid shader hook, then clear the stack.
    backend
        .send_command(PlaybackCommand::SetGlslShaders(vec![shader]))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetGlslShaders(Vec::new()))
        .unwrap();

    backend
        .send_command(PlaybackCommand::SetDeband(false))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetDeband(true))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetInterpolation(true))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetInterpolation(false))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetSubtitleVisibility(false))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetSubtitleVisibility(true))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SeekSubtitle(-1))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SeekSubtitle(1))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetPreferredLanguages {
            audio: "ja,en".into(),
            subtitle: "zh,en".into(),
        })
        .unwrap();
    backend.send_command(PlaybackCommand::Pause).unwrap();

    let deadline = Instant::now() + Duration::from_secs(8);
    let mut paused = false;
    let mut failures = Vec::new();
    while Instant::now() < deadline && !paused {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match events.recv_timeout(remaining) {
            Ok(PlaybackEvent::StateChanged(PlaybackStatus::Paused)) => paused = true,
            Ok(PlaybackEvent::Error(message)) => failures.push(format!("error: {message}")),
            Ok(PlaybackEvent::Warning(message)) => failures.push(format!("warning: {message}")),
            Ok(_) => {}
            Err(_) => break,
        }
    }
    assert!(paused, "Pause was not processed after phase 6 commands");
    assert!(
        failures.is_empty(),
        "unexpected phase 6 command failures: {failures:?}"
    );
    backend.shutdown();
}

#[test]
fn audiophile_replaygain_gapless_eq_and_channel_mix_apply_cleanly() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let audio = dir.path().join("audiophile.m4a");
    generate_test_audio(&audio);

    let mut config = Config::default();
    config.audio.replaygain_mode = ReplayGainMode::Album;
    config.audio.replaygain_preamp_db = 3.0;
    config.audio.gapless_audio_mode = GaplessAudioMode::On;
    config.audio.channel_mix = AudioChannelMix::StereoDownmix;
    let mut engine_config = headless_engine_config(&config);
    engine_config.initial_viewport = (160, 90);
    engine_config.force_software_renderer = true;
    let backend = MpvBackend::spawn(engine_config).expect("spawn mpv backend");
    let events = backend.subscribe_events();
    load(&backend, &audio, None);

    wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(event, PlaybackEvent::MediaLoaded(_))
    })
    .expect("MediaLoaded for audio file");

    // 10-band equalizer with all ISO bands active.
    backend
        .send_command(PlaybackCommand::SetAudioEqualizer(AudioEqualizer {
            enabled: true,
            preset: AudioEqPreset::Electronic,
            bands: [4.0, 3.0, 2.0, 1.0, 0.0, -1.0, -2.0, -3.0, -4.0, -5.0],
        }))
        .unwrap();

    // ReplayGain mode/preamp live changes.
    backend
        .send_command(PlaybackCommand::SetReplayGain {
            mode: ReplayGainMode::Track,
            preamp_db: -6.0,
        })
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetReplayGain {
            mode: ReplayGainMode::Off,
            preamp_db: 0.0,
        })
        .unwrap();

    // Gapless modes.
    for mode in [
        GaplessAudioMode::Off,
        GaplessAudioMode::Weak,
        GaplessAudioMode::On,
    ] {
        backend
            .send_command(PlaybackCommand::SetGaplessAudio(mode))
            .unwrap();
    }

    // Channel mix filters compose with the EQ and normalization filters.
    backend
        .send_command(PlaybackCommand::SetAudioNormalization(
            AudioNormalization::Dynamic,
        ))
        .unwrap();
    for mix in [
        AudioChannelMix::StereoDownmix,
        AudioChannelMix::Mono,
        AudioChannelMix::NightMode,
        AudioChannelMix::Auto,
    ] {
        backend
            .send_command(PlaybackCommand::SetAudioChannelMix(mix))
            .unwrap();
    }
    // Crossfade gain filter ramps and resets cleanly.
    backend
        .send_command(PlaybackCommand::SetCrossfadeGain(0.5))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetCrossfadeGain(0.0))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetCrossfadeGain(1.0))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetAudioEqualizer(AudioEqualizer::default()))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetAudioNormalization(
            AudioNormalization::Off,
        ))
        .unwrap();

    // Wait until commands were processed and verify no failures were reported.
    backend.send_command(PlaybackCommand::Pause).unwrap();
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut paused = false;
    let mut failures = Vec::new();
    while Instant::now() < deadline && !paused {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match events.recv_timeout(remaining) {
            Ok(PlaybackEvent::StateChanged(PlaybackStatus::Paused)) => paused = true,
            Ok(PlaybackEvent::Error(message)) => failures.push(format!("error: {message}")),
            Ok(PlaybackEvent::Warning(message)) => failures.push(format!("warning: {message}")),
            Ok(_) => {}
            Err(_) => break,
        }
    }
    assert!(paused, "Pause was not processed after audiophile commands");
    assert!(
        failures.is_empty(),
        "unexpected audiophile command failures: {failures:?}"
    );
    backend.shutdown();
}

// --- Video Crop, Export & Danmaku ---

#[test]
fn video_crop_filters_render_and_compose_with_flips() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("crop.mp4");
    generate_test_video(&video);

    let mut engine_config = headless_engine_config(&Config::default());
    engine_config.initial_viewport = (160, 90);
    engine_config.force_software_renderer = true;
    engine_config.hwdec = lumina_core::HwDecMode::Off;
    let backend = MpvBackend::spawn(engine_config).expect("spawn software backend");
    let events = backend.subscribe_events();
    let frame_rx = backend.subscribe_frames();
    load(&backend, &video, None);
    let _ = wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(event, PlaybackEvent::MediaLoaded(_))
    })
    .expect("MediaLoaded");
    let baseline =
        wait_for_frame(&backend, &frame_rx, 0, Duration::from_secs(10)).expect("baseline frame");
    assert_frame_has_content(&baseline, 160, 90);

    backend.send_command(PlaybackCommand::Pause).unwrap();
    let _ = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(event, PlaybackEvent::StateChanged(PlaybackStatus::Paused))
    })
    .expect("paused");
    std::thread::sleep(Duration::from_millis(200));
    let before_crop = backend.frames().latest_generation();
    backend
        .send_command(PlaybackCommand::SetVideoCrop(VideoCropMode::Custom {
            w: 160,
            h: 90,
            x: 0,
            y: 0,
        }))
        .unwrap();
    let mut cropped = wait_for_frame(&backend, &frame_rx, before_crop, Duration::from_secs(5))
        .expect("frame after custom crop");
    let crop_deadline = Instant::now() + Duration::from_secs(5);
    while cropped.pixels == baseline.pixels && Instant::now() < crop_deadline {
        let Some(next) = wait_for_frame(
            &backend,
            &frame_rx,
            cropped.pts_generation,
            Duration::from_millis(500),
        ) else {
            continue;
        };
        cropped = next;
    }
    assert_frame_has_content(&cropped, 160, 90);
    assert!(
        cropped.pixels != baseline.pixels,
        "custom crop should change the rendered content"
    );

    // Compose crop with horizontal/vertical flips and the ratio presets.
    backend
        .send_command(PlaybackCommand::SetVideoTransform(VideoTransform {
            flip_h: true,
            flip_v: true,
            ..VideoTransform::default()
        }))
        .unwrap();
    let before_ratio = backend.frames().latest_generation();
    backend
        .send_command(PlaybackCommand::SetVideoCrop(VideoCropMode::Ratio43))
        .unwrap();
    let _ = wait_for_frame(&backend, &frame_rx, before_ratio, Duration::from_secs(5))
        .expect("frame after 4:3 crop with flips");
    backend
        .send_command(PlaybackCommand::SetVideoCrop(VideoCropMode::Ratio235))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetVideoCrop(VideoCropMode::Ratio169))
        .unwrap();
    let before_auto = backend.frames().latest_generation();
    backend
        .send_command(PlaybackCommand::SetVideoCrop(VideoCropMode::AutoDetect))
        .unwrap();
    let _ = wait_for_frame(&backend, &frame_rx, before_auto, Duration::from_secs(5))
        .expect("frame after AutoDetect crop");
    // Give the engine time to poll cropdetect metadata and replace the filter.
    std::thread::sleep(Duration::from_millis(350));
    backend
        .send_command(PlaybackCommand::SetVideoCrop(VideoCropMode::Off))
        .unwrap();

    // Crop state resets on the next file load.
    load(&backend, &video, None);
    let _ = wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(event, PlaybackEvent::MediaLoaded(_))
    })
    .expect("MediaLoaded after reload");

    let deadline = Instant::now() + Duration::from_millis(500);
    let mut failures = Vec::new();
    while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        match events.recv_timeout(remaining) {
            Ok(PlaybackEvent::Error(message)) => failures.push(format!("error: {message}")),
            Ok(PlaybackEvent::Warning(message)) => failures.push(format!("warning: {message}")),
            Ok(_) => {}
            Err(_) => break,
        }
    }
    assert!(
        failures.is_empty(),
        "unexpected crop command failures: {failures:?}"
    );
    backend.shutdown();
}

#[test]
fn software_rotation_applies_after_crop_in_source_coordinates() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("quadrants.mp4");
    generate_quadrant_video(&video);

    let mut engine_config = headless_engine_config(&Config::default());
    engine_config.initial_viewport = (160, 120);
    engine_config.force_software_renderer = true;
    engine_config.hwdec = HwDecMode::Off;
    let backend = MpvBackend::spawn(engine_config).expect("spawn software backend");
    let events = backend.subscribe_events();
    let frame_rx = backend.subscribe_frames();
    load(&backend, &video, None);
    let _ = wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(event, PlaybackEvent::MediaLoaded(_))
    })
    .expect("MediaLoaded");
    let _ = wait_for_frame(&backend, &frame_rx, 0, Duration::from_secs(10))
        .expect("initial quadrant frame");
    backend.send_command(PlaybackCommand::Pause).unwrap();
    let _ = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(event, PlaybackEvent::StateChanged(PlaybackStatus::Paused))
    })
    .expect("paused");

    for rotation in [VideoRotation::Deg90, VideoRotation::Deg270] {
        backend
            .send_command(PlaybackCommand::SetVideoCrop(VideoCropMode::Off))
            .unwrap();
        let before_rotation = backend.frames().latest_generation();
        backend
            .send_command(PlaybackCommand::SetVideoTransform(VideoTransform {
                rotation,
                ..VideoTransform::default()
            }))
            .unwrap();
        let _ = wait_for_frame(&backend, &frame_rx, before_rotation, Duration::from_secs(5))
            .expect("frame after rotation");
        let before_crop = backend.frames().latest_generation();
        backend
            .send_command(PlaybackCommand::SetVideoCrop(VideoCropMode::Custom {
                w: 80,
                h: 60,
                x: 0,
                y: 0,
            }))
            .unwrap();
        let crop_started = Instant::now();
        let deadline = crop_started + Duration::from_secs(5);
        let mut frame = wait_for_frame(&backend, &frame_rx, before_crop, Duration::from_secs(5))
            .expect("frame after rotation then crop");
        let mut saw_red = false;
        let mut checked = 0usize;
        loop {
            checked += 1;
            let x = frame.width / 2;
            let y = frame.height / 2;
            let offset = (y * frame.stride + x * 4) as usize;
            let blue = frame.pixels[offset];
            let green = frame.pixels[offset + 1];
            let red = frame.pixels[offset + 2];
            if red > 150 && green < 90 && blue < 90 {
                saw_red = true;
                break;
            }
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            match wait_for_frame(&backend, &frame_rx, frame.pts_generation, remaining) {
                Some(next) => frame = next,
                None => break,
            }
        }
        let x = frame.width / 2;
        let y = frame.height / 2;
        let offset = (y * frame.stride + x * 4) as usize;
        let (blue, green, red, alpha) = (
            frame.pixels[offset],
            frame.pixels[offset + 1],
            frame.pixels[offset + 2],
            frame.pixels[offset + 3],
        );
        assert!(
            saw_red,
            "{rotation:?} should crop source top-left red before rotating: checked {checked} frame(s) through generation {}, last center BGRA=({blue}, {green}, {red}, {alpha}), elapsed {:.1?}",
            frame.pts_generation,
            crop_started.elapsed()
        );
    }
    backend.shutdown();
}

#[test]
fn clip_export_runs_on_generated_media_and_honors_cancellation() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("export_source.mp4");
    generate_test_video(&video);
    let ffmpeg = detect_ffmpeg_binary(None).expect("ffmpeg binary");
    let has_libwebp = ffmpeg_has_encoder("libwebp");

    for format in [
        ExportFormat::CopyVideo,
        ExportFormat::EncodeMp4,
        ExportFormat::AudioOnly,
        ExportFormat::Gif,
        ExportFormat::WebP,
    ] {
        if format == ExportFormat::WebP && !has_libwebp {
            eprintln!("skipping WebP export: ffmpeg lacks libwebp encoder");
            continue;
        }
        let output = dir.path().join(format!("clip.{}", format.extension()));
        let request = ExportRequest {
            input: video.clone(),
            output: output.clone(),
            start_secs: 0.5,
            end_secs: 1.5,
            format,
            burn_subtitle: None,
            burn_secondary_subtitle: None,
            video_crop: None,
            rotation: VideoRotation::Deg0,
        };
        let cancel = std::sync::atomic::AtomicBool::new(false);
        run_ffmpeg_export(&ffmpeg, &request, Duration::from_secs(90), &cancel)
            .unwrap_or_else(|err| panic!("export {format} failed: {err}"));
        let bytes = std::fs::read(&output).expect("exported file");
        assert!(bytes.len() > 100, "{format} output should not be empty");
        match format {
            ExportFormat::CopyVideo | ExportFormat::AudioOnly => {
                assert_eq!(&bytes[..4], &[0x1A, 0x45, 0xDF, 0xA3], "{format} EBML");
            }
            ExportFormat::EncodeMp4 => {
                assert_eq!(&bytes[4..8], b"ftyp", "MP4 ftyp box");
            }
            ExportFormat::Gif => assert!(&bytes.starts_with(b"GIF8"), "GIF header"),
            ExportFormat::WebP => {
                assert_eq!(&bytes[..4], b"RIFF", "WebP RIFF");
                assert_eq!(&bytes[8..12], b"WEBP", "WebP magic");
            }
        }
    }

    // Pre-cancelled request stops before spawning and leaves no partial file.
    let cancelled_output = dir.path().join("cancelled.mkv");
    let request = ExportRequest {
        input: video.clone(),
        output: cancelled_output.clone(),
        start_secs: 0.0,
        end_secs: 1.0,
        format: ExportFormat::CopyVideo,
        burn_subtitle: None,
        burn_secondary_subtitle: None,
        video_crop: None,
        rotation: VideoRotation::Deg0,
    };
    let cancel = std::sync::atomic::AtomicBool::new(true);
    let err = run_ffmpeg_export(&ffmpeg, &request, Duration::from_secs(10), &cancel).unwrap_err();
    assert!(matches!(err, lumina_core::ExportError::Cancelled));
    assert!(!cancelled_output.exists());

    // Contact sheet: sample the generated video into a 3x3 PNG grid.
    let sheet = dir.path().join("sheet.png");
    let cancel = std::sync::atomic::AtomicBool::new(false);
    run_contact_sheet_export(
        &ffmpeg,
        &video,
        &sheet,
        "Generated Sheet",
        3.0,
        ContactSheetGrid::ThreeByThree,
        Duration::from_secs(90),
        &cancel,
    )
    .expect("contact sheet export");
    let decoded = image::open(&sheet).expect("decode sheet").to_rgba8();
    assert_eq!(
        decoded.dimensions(),
        contact_sheet_dimensions(ContactSheetGrid::ThreeByThree)
    );
}

#[test]
fn rapid_media_switch_suppresses_stale_backend_events() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("rapid-a.m4a");
    let second = dir.path().join("rapid-b.m4a");
    generate_test_audio_with_duration(&first, "2.5");
    generate_test_audio_with_duration(&second, "4.5");

    let mut engine_config = headless_engine_config(&Config::default());
    engine_config.initial_viewport = (160, 90);
    engine_config.force_software_renderer = true;
    let backend = MpvBackend::spawn(engine_config).expect("spawn mpv backend");
    let events = backend.subscribe_events();

    load(&backend, &first, None);
    // Let the first load start producing events, then switch rapidly.
    std::thread::sleep(Duration::from_millis(80));
    load(&backend, &second, None);

    let marker = wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(
            event,
            PlaybackEvent::LoadStarted { source }
                if *source == MediaSource::LocalPath(second.clone())
        )
    })
    .expect("LoadStarted marker for second file");
    println!("second load marker: {marker:?}");

    let loaded = wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(event, PlaybackEvent::MediaLoaded(_))
    })
    .expect("MediaLoaded for second file");
    let PlaybackEvent::MediaLoaded(metadata) = loaded else {
        unreachable!()
    };
    assert!(
        (metadata.duration_secs - 4.5).abs() < 0.5,
        "stale MediaLoaded from first file leaked after switch: {metadata:?}"
    );

    // No delayed events from the replaced first file may surface afterwards.
    let deadline = Instant::now() + Duration::from_millis(500);
    while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        match events.recv_timeout(remaining) {
            Ok(PlaybackEvent::MediaLoaded(stale)) => {
                panic!("stale MediaLoaded after rapid switch: {stale:?}")
            }
            Ok(PlaybackEvent::LoadStarted { .. }) => {
                panic!("unexpected extra LoadStarted after second marker")
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    backend.shutdown();
}

#[test]
fn same_file_cue_style_seeks_resume_without_reloading() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let audio = dir.path().join("cue-album.m4a");
    generate_test_audio_with_duration(&audio, "6");

    let mut engine_config = headless_engine_config(&Config::default());
    engine_config.initial_viewport = (160, 90);
    engine_config.force_software_renderer = true;
    let backend = MpvBackend::spawn(engine_config).expect("spawn mpv backend");
    let events = backend.subscribe_events();

    load(&backend, &audio, None);
    wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(event, PlaybackEvent::MediaLoaded(_))
    })
    .expect("MediaLoaded for audio file");
    wait_for_event(
        &events,
        Duration::from_secs(8),
        |event| matches!(event, PlaybackEvent::PositionChanged { position, .. } if *position > 0.2),
    )
    .expect("initial playback position");

    let wait_for_seek_without_reload = |start: f64, end: f64, label: &str| {
        let deadline = Instant::now() + Duration::from_secs(8);
        let mut seeked = false;
        let mut forbidden = Vec::new();
        while Instant::now() < deadline && !seeked {
            let remaining = deadline.saturating_duration_since(Instant::now());
            match events.recv_timeout(remaining) {
                Ok(PlaybackEvent::PositionChanged { position, .. })
                    if position >= start && position < end =>
                {
                    seeked = true;
                }
                Ok(event @ PlaybackEvent::LoadStarted { .. })
                | Ok(event @ PlaybackEvent::MediaLoaded(_)) => forbidden.push(event),
                Ok(PlaybackEvent::Error(message)) => {
                    panic!("{label}: backend error {message}");
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
        assert!(seeked, "{label}: position did not reach {start}..{end}");
        assert!(
            forbidden.is_empty(),
            "{label}: same-file seek must not reload: {forbidden:?}"
        );
    };

    // A CUE-style track jump seeks inside the loaded file without reload.
    backend
        .send_command(PlaybackCommand::SeekAbsolute(2.0))
        .unwrap();
    wait_for_seek_without_reload(1.8, 3.8, "forward track jump");

    // Pausing at a boundary, seeking to the next track start and resuming
    // keeps the same loaded media.
    backend.send_command(PlaybackCommand::Pause).unwrap();
    wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(event, PlaybackEvent::StateChanged(PlaybackStatus::Paused))
    })
    .expect("paused state");
    backend
        .send_command(PlaybackCommand::SeekAbsolute(4.0))
        .unwrap();
    backend.send_command(PlaybackCommand::Play).unwrap();
    wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(event, PlaybackEvent::StateChanged(PlaybackStatus::Playing))
    })
    .expect("playing state after resume");
    wait_for_seek_without_reload(3.8, 5.8, "paused resume jump");

    backend.shutdown();
}

#[test]
fn embedded_subtitle_emits_live_cue_events_from_muxed_mkv() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let subtitle = dir.path().join("cue_source.srt");
    std::fs::write(
        &subtitle,
        "1\n00:00:00,400 --> 00:00:02,400\nEmbedded live cue\n",
    )
    .unwrap();
    let video = dir.path().join("muxed.mkv");
    generate_subtitle_video(&video, &subtitle);
    std::fs::remove_file(&subtitle).unwrap();

    let mut engine_config = headless_engine_config(&Config::default());
    engine_config.initial_viewport = (160, 90);
    engine_config.force_software_renderer = true;
    let backend = MpvBackend::spawn(engine_config).expect("spawn mpv backend");
    let events = backend.subscribe_events();
    load(&backend, &video, None);

    let cue = wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(
            event,
            PlaybackEvent::ActiveSubtitleCueChanged {
                text: Some(text),
                start_secs: Some(start),
                end_secs: Some(end),
            } if text.contains("Embedded live cue")
                && (*start - 0.4).abs() < 0.2
                && (*end - 2.4).abs() < 0.2
        )
    })
    .expect("ActiveSubtitleCueChanged for embedded MKV subtitle");
    match cue {
        PlaybackEvent::ActiveSubtitleCueChanged {
            text,
            start_secs,
            end_secs,
        } => {
            assert_eq!(text.as_deref(), Some("Embedded live cue"));
            assert!((start_secs.unwrap() - 0.4).abs() < 0.2);
            assert!((end_secs.unwrap() - 2.4).abs() < 0.2);
        }
        other => panic!("unexpected cue event: {other:?}"),
    }

    // When the cue leaves the screen the backend clears all cue fields.
    wait_for_event(&events, Duration::from_secs(8), |event| {
        matches!(
            event,
            PlaybackEvent::ActiveSubtitleCueChanged {
                text: None,
                start_secs: None,
                end_secs: None,
            }
        )
    })
    .expect("ActiveSubtitleCueChanged clear after cue end");
    backend.shutdown();
}

#[test]
fn embedded_subtitle_repeat_applies_sub_delay_once_with_headless_mpv() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let subtitle = dir.path().join("delay_source.srt");
    std::fs::write(&subtitle, "1\n00:00:00,400 --> 00:00:02,400\nDelayed cue\n").unwrap();
    let video = dir.path().join("delayed.mkv");
    generate_subtitle_video(&video, &subtitle);
    std::fs::remove_file(&subtitle).unwrap();

    let mut engine_config = headless_engine_config(&Config::default());
    engine_config.initial_viewport = (160, 90);
    engine_config.force_software_renderer = true;
    let backend = Arc::new(MpvBackend::spawn(engine_config).expect("spawn mpv backend"));
    let events = backend.subscribe_events();
    let db = LibraryDb::open_in_memory().unwrap();
    let mut controller = PlaybackController::new(backend.clone(), db, Config::default());
    controller.load_playlist_and_play(vec![MediaSource::LocalPath(video)], 0);

    let deadline = Instant::now() + Duration::from_secs(12);
    let mut delay_set = false;
    let mut toggled = false;
    while Instant::now() < deadline && !toggled {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match events.recv_timeout(remaining) {
            Ok(event) => {
                let is_media_loaded = matches!(event, PlaybackEvent::MediaLoaded(_));
                let _ = controller.handle_backend_event(event);
                if is_media_loaded && !delay_set {
                    controller.set_subtitle_delay(0.5);
                    delay_set = true;
                }
                let snapshot = controller.snapshot();
                if snapshot.live_subtitle_text.as_deref() == Some("Delayed cue")
                    && let (Some(start), Some(end)) = (
                        snapshot.live_subtitle_start_secs,
                        snapshot.live_subtitle_end_secs,
                    )
                {
                    assert!(
                        (start - 0.4).abs() < 0.2,
                        "raw live cue start must not include sub-delay: {start}"
                    );
                    assert!(
                        (end - 2.4).abs() < 0.2,
                        "raw live cue end must not include sub-delay: {end}"
                    );
                    let events = controller.toggle_sentence_repeat();
                    assert!(events.iter().any(|event| matches!(
                        event,
                        ControllerEvent::Osd(message) if message.to_english_string().contains("Sentence repeat")
                    )));
                    let snapshot = controller.snapshot();
                    assert!(snapshot.sentence_repeat);
                    let a = snapshot.ab_loop_a.expect("A-B loop A");
                    let b = snapshot.ab_loop_b.expect("A-B loop B");
                    assert!(
                        (a - (start + 0.5)).abs() < 1e-6,
                        "delay must be applied exactly once to loop start: {a}"
                    );
                    assert!(
                        (b - (end + 0.5)).abs() < 1e-6,
                        "delay must be applied exactly once to loop end: {b}"
                    );
                    toggled = true;
                }
            }
            Err(_) => break,
        }
    }
    assert!(delay_set, "MediaLoaded should set the subtitle delay");
    assert!(toggled, "live embedded subtitle cue was not observed");
}

#[test]
fn paused_stream_quality_reload_stays_paused_at_captured_position() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let audio = dir.path().join("quality-reload.m4a");
    generate_test_audio_with_duration(&audio, "6");

    let config = Config::default();
    let mut engine_config = headless_engine_config(&config);
    engine_config.initial_viewport = (160, 90);
    engine_config.force_software_renderer = true;
    let backend = Arc::new(MpvBackend::spawn(engine_config).expect("spawn software backend"));
    let db = LibraryDb::open_in_memory().unwrap();
    let mut controller = PlaybackController::new(backend.clone(), db, config);
    let events = controller.subscribe_backend_events();
    let uri = MediaSource::LocalPath(audio.clone())
        .file_uri()
        .expect("local file URI");
    let source = MediaSource::Uri(uri);
    let _ = controller.open_source(source.clone());
    assert!(
        pump_controller_until(
            &mut controller,
            &events,
            Duration::from_secs(10),
            |controller| controller.snapshot().metadata.is_some()
        ),
        "initial MediaLoaded"
    );
    assert!(
        pump_controller_until(
            &mut controller,
            &events,
            Duration::from_secs(8),
            |controller| controller.snapshot().position > 0.5
        ),
        "initial position advancement"
    );

    let _ = controller.seek_absolute(2.0);
    pump_controller_for_event(&mut controller, &events, Duration::from_secs(8), |event| {
        matches!(
            event,
            PlaybackEvent::PositionChanged { position, .. }
                if (*position - 2.0).abs() < 0.4
        )
    })
    .expect("seek to captured position");
    let _ = controller.pause();
    pump_controller_for_event(&mut controller, &events, Duration::from_secs(8), |event| {
        matches!(event, PlaybackEvent::StateChanged(PlaybackStatus::Paused))
    })
    .expect("backend paused state");
    pump_controller_for(&mut controller, &events, Duration::from_millis(150));
    let captured = controller.snapshot().position;
    assert!(
        (1.5..3.0).contains(&captured),
        "unexpected captured paused position: {captured}"
    );

    let _ = controller.set_stream_quality(StreamQuality::Max480p);
    assert_eq!(controller.snapshot().status, PlaybackStatus::Paused);
    assert!(controller.snapshot().metadata.is_none());
    assert!((controller.snapshot().position - captured).abs() < 1e-6);

    pump_controller_for_event(&mut controller, &events, Duration::from_secs(10), |event| {
        matches!(event, PlaybackEvent::MediaLoaded(_))
    })
    .expect("MediaLoaded after paused quality reload");
    assert_eq!(
        controller.config().network.ytdl_quality,
        StreamQuality::Max480p
    );
    assert_eq!(
        controller.snapshot().status,
        PlaybackStatus::Paused,
        "paused quality reload must stay paused after MediaLoaded"
    );
    assert!(controller.snapshot().metadata.is_some());

    pump_controller_for_event(&mut controller, &events, Duration::from_secs(10), |event| {
        matches!(
            event,
            PlaybackEvent::PositionChanged { position, .. }
                if (*position - captured).abs() < 0.6
        )
    })
    .expect("backend position restored after quality reload");
    let settled = controller.snapshot().position;
    assert!(
        (settled - captured).abs() < 0.6,
        "position not restored: captured={captured}, settled={settled}"
    );
    pump_controller_for(&mut controller, &events, Duration::from_millis(700));
    assert_eq!(
        controller.snapshot().status,
        PlaybackStatus::Paused,
        "paused quality reload must not resume playback"
    );
    let final_position = controller.snapshot().position;
    assert!(
        (final_position - settled).abs() < 0.25,
        "position advanced while paused reload: settled={settled}, final={final_position}"
    );
    assert!(
        (final_position - captured).abs() < 0.7,
        "paused reload drifted from captured position: captured={captured}, final={final_position}"
    );

    drop(controller);
    backend.shutdown();
}

#[test]
fn post_eof_seek_resumes_playback_and_publishes_target_frame() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg with libx264 is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("eof-seek.mp4");
    generate_test_video(&video);

    let mut engine_config = headless_engine_config(&Config::default());
    engine_config.initial_viewport = (160, 90);
    engine_config.force_software_renderer = true;
    engine_config.hwdec = HwDecMode::Off;
    let backend = MpvBackend::spawn(engine_config).expect("spawn mpv backend");
    let events = backend.subscribe_events();
    let frame_rx = backend.subscribe_frames();

    load(&backend, &video, None);
    wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(event, PlaybackEvent::MediaLoaded(_))
    })
    .expect("MediaLoaded event");

    // Jump near the end so the natural EOF happens promptly.
    backend
        .send_command(PlaybackCommand::SeekAbsolute(2.6))
        .unwrap();
    let eof = wait_for_event(&events, Duration::from_secs(8), |event| {
        matches!(event, PlaybackEvent::EndOfFile { .. })
    })
    .expect("EndOfFile event");
    assert_eq!(
        eof,
        PlaybackEvent::EndOfFile {
            reason: EofReason::Eof
        }
    );

    // With keep-open=yes the file is still loaded at EOF; seeking back must
    // resume playback instead of being dropped by the media_loaded guard.
    let generation_before_seek = backend.frames().latest_generation();
    let deadline = Instant::now() + Duration::from_millis(100);
    while Instant::now() < deadline {
        if let Ok(event) = events.try_recv()
            && matches!(event, PlaybackEvent::EndOfFile { .. })
        {
            panic!("duplicate EndOfFile delivered before post-EOF seek: {event:?}");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    backend
        .send_command(PlaybackCommand::SeekAbsolute(1.0))
        .unwrap();
    wait_for_event(&events, Duration::from_secs(8), |event| {
        matches!(
            event,
            PlaybackEvent::PositionChanged { position, .. }
                if *position >= 0.8 && *position < 2.4
        )
    })
    .expect("position event after post-EOF SeekAbsolute(1.0)");
    let frame = wait_for_frame(
        &backend,
        &frame_rx,
        generation_before_seek,
        Duration::from_secs(8),
    )
    .expect("frame published after post-EOF seek");
    assert_frame_has_content(&frame, 160, 90);
    // Playback must advance past the seek target rather than staying paused at
    // the keep-open EOF state.
    wait_for_event(&events, Duration::from_secs(8), |event| {
        matches!(
            event,
            PlaybackEvent::PositionChanged { position, .. }
                if *position > 1.25 && *position < 2.9
        )
    })
    .expect("playback did not resume after post-EOF seek");

    // Reaching EOF again must report a new EndOfFile (eof_emitted was re-armed
    // by resuming) and post-EOF frame stepping must not be dropped either.
    backend
        .send_command(PlaybackCommand::SeekAbsolute(2.6))
        .unwrap();
    let second_eof = wait_for_event(&events, Duration::from_secs(8), |event| {
        matches!(event, PlaybackEvent::EndOfFile { .. })
    })
    .expect("second EndOfFile event after post-EOF resume");
    assert_eq!(
        second_eof,
        PlaybackEvent::EndOfFile {
            reason: EofReason::Eof
        }
    );
    let generation_before_step = backend.frames().latest_generation();
    backend
        .send_command(PlaybackCommand::FrameStepBackward)
        .unwrap();
    let stepped = wait_for_frame(
        &backend,
        &frame_rx,
        generation_before_step,
        Duration::from_secs(5),
    )
    .expect("frame step after natural EOF");
    assert!(stepped.pts_generation > generation_before_step);
    assert_frame_has_content(&stepped, 160, 90);

    let _ = backend.send_command(PlaybackCommand::Pause);
    backend.shutdown();
}

#[test]
fn invalid_file_descriptor_load_after_loaded_media_stops_and_clears_playback() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg with libx264 is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("fd-load.mp4");
    generate_test_video(&video);

    let mut engine_config = headless_engine_config(&Config::default());
    engine_config.initial_viewport = (160, 90);
    engine_config.force_software_renderer = true;
    engine_config.hwdec = HwDecMode::Off;
    let backend = MpvBackend::spawn(engine_config).expect("spawn mpv backend");
    let events = backend.subscribe_events();
    let frame_rx = backend.subscribe_frames();

    load(&backend, &video, None);
    wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(event, PlaybackEvent::MediaLoaded(_))
    })
    .expect("MediaLoaded event");
    let first = wait_for_frame(&backend, &frame_rx, 0, Duration::from_secs(10))
        .expect("first frame before invalid load");
    assert_frame_has_content(&first, 160, 90);

    let invalid_source = MediaSource::FileDescriptor {
        fd: i32::MAX,
        display_name: "missing-descriptor".into(),
    };
    backend
        .send_command(PlaybackCommand::Load {
            source: invalid_source.clone(),
            start_position_secs: None,
        })
        .unwrap();
    wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(
            event,
            PlaybackEvent::LoadStarted { source } if *source == invalid_source
        )
    })
    .expect("LoadStarted for invalid FileDescriptor");
    let failure = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(event, PlaybackEvent::Error(_))
    })
    .expect("Error for invalid FileDescriptor");
    let PlaybackEvent::Error(message) = failure else {
        unreachable!()
    };
    assert!(
        message.contains("file descriptor"),
        "unexpected invalid descriptor error: {message:?}"
    );

    // The previously loaded file must be stopped/reset instead of continuing
    // to play and render invisibly behind fenced events.
    let count_after_error = backend.frames().published_count();
    let generation_after_error = backend.frames().latest_generation();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        backend.frames().published_count(),
        count_after_error,
        "previous media kept rendering after the failed Load"
    );
    assert_eq!(
        backend.frames().latest_generation(),
        generation_after_error,
        "previous media published a frame after the failed Load"
    );
    assert!(
        backend.frames().take_latest().is_none(),
        "stale frame exchange content must be cleared on failed Load"
    );

    // The engine remains usable for a subsequent valid load.
    load(&backend, &video, None);
    wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(event, PlaybackEvent::MediaLoaded(_))
    })
    .expect("MediaLoaded after reloading valid media");
    let reloaded = wait_for_frame(
        &backend,
        &frame_rx,
        generation_after_error,
        Duration::from_secs(10),
    )
    .expect("frame after reloading valid media");
    assert_frame_has_content(&reloaded, 160, 90);
    backend.shutdown();
}

#[test]
fn egl_transitions_discard_stale_pending_frames() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg with libx264 is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let static_video = dir.path().join("static-pattern.mp4");
    let new_video = dir.path().join("testsrc.mp4");
    generate_static_pattern_video(&static_video);
    generate_test_video(&new_video);

    let mut engine_config = headless_engine_config(&Config::default());
    engine_config.initial_viewport = (160, 90);
    engine_config.force_software_renderer = false;
    engine_config.hwdec = HwDecMode::Off;
    let backend = MpvBackend::spawn(engine_config).expect("spawn mpv backend");
    if backend.renderer_kind() != RendererKind::EglPbo {
        eprintln!(
            "skipping: headless EGL renderer unavailable (selected {:?})",
            backend.renderer_kind()
        );
        backend.shutdown();
        return;
    }
    let events = backend.subscribe_events();
    let frame_rx = backend.subscribe_frames();

    // 1. Stop while a frame from the static pattern PBO readback is in
    //    flight: no frame may be published after StopApplied.
    load(&backend, &static_video, None);
    wait_for_event(&events, Duration::from_secs(20), |event| {
        matches!(event, PlaybackEvent::MediaLoaded(_))
    })
    .expect("MediaLoaded for static pattern video");
    let (first, _) =
        wait_for_stable_frame_fingerprint(&backend, &frame_rx, 0, 160, 90, Duration::from_secs(30));
    assert_frame_has_content(&first, 160, 90);
    while frame_rx.try_recv().is_ok() {}
    frame_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("frame notification before Stop");
    backend.send_command(PlaybackCommand::Stop).unwrap();
    wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(event, PlaybackEvent::StopApplied)
    })
    .expect("StopApplied event");
    let count_after_stop = backend.frames().published_count();
    let generation_after_stop = backend.frames().latest_generation();
    std::thread::sleep(Duration::from_millis(120));
    assert_eq!(
        backend.frames().published_count(),
        count_after_stop,
        "stale PBO frame published after StopApplied"
    );
    assert_eq!(
        backend.frames().latest_generation(),
        generation_after_stop,
        "stale PBO frame generation advanced after StopApplied"
    );
    assert!(
        backend.frames().take_latest().is_none(),
        "frame exchange should stay clear after Stop"
    );

    // 2. Switch from the static pattern to testsrc while a static-pattern
    //    PBO readback is in flight: no frame published after the new
    //    LoadStarted marker may carry the old content fingerprint.
    load(&backend, &static_video, None);
    wait_for_event(&events, Duration::from_secs(20), |event| {
        matches!(event, PlaybackEvent::MediaLoaded(_))
    })
    .expect("MediaLoaded for second static pattern load");
    let (static_frame, old_fingerprint) = wait_for_stable_frame_fingerprint(
        &backend,
        &frame_rx,
        generation_after_stop,
        160,
        90,
        Duration::from_secs(30),
    );
    assert_frame_has_content(&static_frame, 160, 90);
    while frame_rx.try_recv().is_ok() {}
    frame_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("frame notification before Load");
    let new_source = MediaSource::LocalPath(new_video.clone());
    backend
        .send_command(PlaybackCommand::Load {
            source: new_source.clone(),
            start_position_secs: None,
        })
        .unwrap();

    let deadline = Instant::now() + Duration::from_secs(30);
    let mut load_started = false;
    let mut new_loaded = false;
    let mut checked_different_frames = 0usize;
    while Instant::now() < deadline && !(load_started && new_loaded) {
        while let Ok(event) = events.try_recv() {
            match event {
                PlaybackEvent::LoadStarted { source } if source == new_source => {
                    load_started = true;
                }
                PlaybackEvent::MediaLoaded(_) if load_started => {
                    new_loaded = true;
                }
                PlaybackEvent::Error(message) => {
                    panic!("unexpected error during new Load: {message}")
                }
                _ => {}
            }
        }
        if load_started && let Some(frame) = backend.frames().take_latest() {
            let fingerprint = frame_fingerprint(&frame);
            assert!(
                fingerprint != old_fingerprint,
                "stale old-content frame published after new LoadStarted: {}",
                frame_fingerprint_diagnostic(&frame)
            );
            if frame_has_visible_content(&frame, 160, 90) {
                checked_different_frames += 1;
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(load_started, "new LoadStarted not observed");
    assert!(new_loaded, "new MediaLoaded not observed");
    if checked_different_frames == 0 {
        let (new_frame, new_fingerprint) = wait_for_different_frame_content(
            &backend,
            &frame_rx,
            0,
            old_fingerprint,
            160,
            90,
            Duration::from_secs(30),
        );
        assert_ne!(new_fingerprint, old_fingerprint);
        assert_frame_has_content(&new_frame, 160, 90);
    }
    backend.shutdown();
}

#[test]
fn p2_external_subtitle_discovery_and_basic_styling_headless() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg with libx264 is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("sidecar_video.mp4");
    generate_test_video(&video);
    let sidecar = dir.path().join("sidecar_video.en.srt");
    std::fs::write(
        &sidecar,
        "1\n00:00:00,400 --> 00:00:02,400\nExternal sidecar cue\n",
    )
    .unwrap();
    let sidecar_canon = std::fs::canonicalize(&sidecar).unwrap();

    let mut config = Config::default();
    config.subtitles.auto_load = true;
    config.subtitles.scale = 1.2;
    config.subtitles.pos = 88;
    config.subtitles.color = "#FFE066".into();
    config.subtitles.border_size = 1.9;
    config.subtitles.bg_opacity = 0.35;
    config.subtitles.bold = true;
    config.subtitles.override_ass = true;

    let mut engine_config = headless_engine_config(&config);
    engine_config.initial_viewport = (160, 90);
    engine_config.force_software_renderer = true;
    let backend = MpvBackend::spawn(engine_config).expect("spawn mpv backend");
    let events = backend.subscribe_events();
    load(&backend, &video, None);

    let tracks_event = wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(
            event,
            PlaybackEvent::TracksUpdated { subtitle, .. }
                if subtitle.iter().any(|track| {
                    track.external
                        && track
                            .external_filename
                            .as_ref()
                            .and_then(|path| std::fs::canonicalize(path).ok())
                            .is_some_and(|path| path == sidecar_canon)
                })
        )
    })
    .expect("TracksUpdated with discovered external sidecar subtitle");
    let PlaybackEvent::TracksUpdated { subtitle, .. } = tracks_event else {
        unreachable!()
    };
    let external = subtitle
        .iter()
        .find(|track| track.external)
        .expect("external sidecar subtitle track");
    assert_eq!(
        external
            .external_filename
            .as_ref()
            .and_then(|path| std::fs::canonicalize(path).ok()),
        Some(sidecar_canon),
        "discovered sidecar path should be reported by libmpv"
    );
    let external_id = external.id;
    if !external.selected {
        backend
            .send_command(PlaybackCommand::SetSubtitleTrack(Some(external_id)))
            .unwrap();
        let _ = wait_for_event(&events, Duration::from_secs(5), |event| {
            matches!(
                event,
                PlaybackEvent::TracksUpdated { subtitle, .. }
                    if subtitle
                        .iter()
                        .find(|track| track.selected)
                        .is_some_and(|track| track.id == external_id)
            )
        })
        .expect("external sidecar subtitle selected");
    }
    wait_for_event(&events, Duration::from_secs(8), |event| {
        matches!(
            event,
            PlaybackEvent::ActiveSubtitleCueChanged { text: Some(text), .. }
                if text.contains("External sidecar cue")
        )
    })
    .expect("live cue from discovered external sidecar subtitle");

    // Basic styling updates apply live while an external cue is active.
    backend
        .send_command(PlaybackCommand::UpdateSubtitleStyle(SubtitleConfig {
            scale: 1.5,
            pos: 80,
            color: "#7DD3FC".into(),
            border_size: 3.0,
            border_color: "#CC000000".into(),
            bg_opacity: 0.5,
            bold: true,
            override_ass: true,
            ..SubtitleConfig::default()
        }))
        .unwrap();
    backend.send_command(PlaybackCommand::Pause).unwrap();
    let _ = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(event, PlaybackEvent::StateChanged(PlaybackStatus::Paused))
    })
    .expect("paused state after live subtitle styling");

    let deadline = Instant::now() + Duration::from_millis(300);
    let mut failures = Vec::new();
    while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        match events.recv_timeout(remaining) {
            Ok(PlaybackEvent::Error(message)) => failures.push(format!("error: {message}")),
            Ok(PlaybackEvent::Warning(message))
                if message.starts_with("sub-") || message.starts_with("secondary-sub-scale") =>
            {
                failures.push(format!("warning: {message}"));
            }
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) | Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    assert!(
        failures.is_empty(),
        "unexpected subtitle discovery/styling failures: {failures:?}"
    );
    backend.shutdown();
}

#[test]
fn p1_audio_and_subtitle_track_selection_headless() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg with libx264 is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let english_sub = dir.path().join("english.srt");
    let spanish_sub = dir.path().join("spanish.srt");
    std::fs::write(
        &english_sub,
        "1\n00:00:00,500 --> 00:00:05,500\nEnglish acceptance cue\n",
    )
    .unwrap();
    std::fs::write(
        &spanish_sub,
        "1\n00:00:00,500 --> 00:00:05,500\nSpanish acceptance cue\n",
    )
    .unwrap();
    let video = dir.path().join("multitrack.mkv");
    generate_multitrack_video(&video, &english_sub, &spanish_sub);

    let mut engine_config = headless_engine_config(&Config::default());
    engine_config.initial_viewport = (160, 90);
    engine_config.force_software_renderer = true;
    let backend = MpvBackend::spawn(engine_config).expect("spawn mpv backend");
    let events = backend.subscribe_events();
    load(&backend, &video, None);

    let tracks_event = wait_for_event(&events, Duration::from_secs(10), |event| {
        matches!(
            event,
            PlaybackEvent::TracksUpdated { audio, subtitle }
                if audio.len() == 2 && subtitle.len() == 2
        )
    })
    .expect("TracksUpdated with two audio and two subtitle tracks");
    let PlaybackEvent::TracksUpdated { audio, subtitle } = tracks_event else {
        unreachable!()
    };
    let english_audio = audio
        .iter()
        .find(|track| track.lang.as_deref() == Some("eng"))
        .unwrap_or_else(|| panic!("missing English audio track: {audio:?}"));
    let japanese_audio = audio
        .iter()
        .find(|track| track.lang.as_deref() == Some("jpn"))
        .unwrap_or_else(|| panic!("missing Japanese audio track: {audio:?}"));
    let english_subtitle = subtitle
        .iter()
        .find(|track| track.lang.as_deref() == Some("eng"))
        .unwrap_or_else(|| panic!("missing English subtitle track: {subtitle:?}"));
    let spanish_subtitle = subtitle
        .iter()
        .find(|track| track.lang.as_deref() == Some("spa"))
        .unwrap_or_else(|| panic!("missing Spanish subtitle track: {subtitle:?}"));
    assert_eq!(
        audio.iter().filter(|track| track.selected).count(),
        1,
        "exactly one audio track should be selected: {audio:?}"
    );
    assert_eq!(
        subtitle.iter().filter(|track| track.selected).count(),
        1,
        "exactly one subtitle track should be selected: {subtitle:?}"
    );

    let selected_audio = audio
        .iter()
        .find(|track| track.selected)
        .expect("selected audio track")
        .id;
    let target_audio = if selected_audio == english_audio.id {
        japanese_audio.id
    } else {
        english_audio.id
    };
    let selected_subtitle = subtitle
        .iter()
        .find(|track| track.selected)
        .expect("selected subtitle track")
        .id;
    let (initial_cue, target_cue, target_subtitle) = if selected_subtitle == english_subtitle.id {
        (
            "English acceptance cue",
            "Spanish acceptance cue",
            spanish_subtitle.id,
        )
    } else {
        (
            "Spanish acceptance cue",
            "English acceptance cue",
            english_subtitle.id,
        )
    };
    wait_for_event(&events, Duration::from_secs(8), |event| {
        matches!(
            event,
            PlaybackEvent::ActiveSubtitleCueChanged { text: Some(text), .. }
                if text.contains(initial_cue)
        )
    })
    .unwrap_or_else(|| panic!("expected subtitle cue {initial_cue:?}"));

    backend
        .send_command(PlaybackCommand::SetAudioTrack(Some(target_audio)))
        .unwrap();
    let switched_audio = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(
            event,
            PlaybackEvent::TracksUpdated { audio, .. }
                if audio
                    .iter()
                    .find(|track| track.selected)
                    .is_some_and(|track| track.id == target_audio)
        )
    })
    .expect("TracksUpdated after audio track switch");
    let PlaybackEvent::TracksUpdated { audio, .. } = switched_audio else {
        unreachable!()
    };
    assert_eq!(
        audio
            .iter()
            .filter(|track| track.selected)
            .map(|track| track.id)
            .collect::<Vec<_>>(),
        vec![target_audio],
        "audio track switch should select exactly the requested track"
    );

    backend
        .send_command(PlaybackCommand::SetSubtitleTrack(Some(target_subtitle)))
        .unwrap();
    let switched_subtitle = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(
            event,
            PlaybackEvent::TracksUpdated { subtitle, .. }
                if subtitle
                    .iter()
                    .find(|track| track.selected)
                    .is_some_and(|track| track.id == target_subtitle)
        )
    })
    .expect("TracksUpdated after subtitle track switch");
    let PlaybackEvent::TracksUpdated { subtitle, .. } = switched_subtitle else {
        unreachable!()
    };
    assert_eq!(
        subtitle
            .iter()
            .filter(|track| track.selected)
            .map(|track| track.id)
            .collect::<Vec<_>>(),
        vec![target_subtitle],
        "subtitle track switch should select exactly the requested track"
    );
    backend
        .send_command(PlaybackCommand::SeekAbsolute(1.0))
        .unwrap();
    let _ = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(
            event,
            PlaybackEvent::PositionChanged { position, .. } if *position >= 0.9 && *position < 1.5
        )
    })
    .expect("position after seeking to the switched subtitle track");
    wait_for_event(&events, Duration::from_secs(8), |event| {
        matches!(
            event,
            PlaybackEvent::ActiveSubtitleCueChanged { text: Some(text), .. }
                if text.contains(target_cue)
        )
    })
    .unwrap_or_else(|| panic!("expected subtitle cue {target_cue:?} after switching tracks"));

    backend.send_command(PlaybackCommand::Pause).unwrap();
    let _ = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(event, PlaybackEvent::StateChanged(PlaybackStatus::Paused))
    })
    .expect("paused state after track selection");
    let deadline = Instant::now() + Duration::from_millis(300);
    let mut errors = Vec::new();
    while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        match events.recv_timeout(remaining) {
            Ok(PlaybackEvent::Error(message)) => errors.push(message),
            Ok(_) => {}
            Err(_) => break,
        }
    }
    assert!(
        errors.is_empty(),
        "unexpected backend errors during track selection: {errors:?}"
    );
    backend.shutdown();
}

#[test]
fn p1_local_http_url_opens_plays_and_seeks_headless() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg with libx264 is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let media = dir.path().join("stream.mkv");
    generate_test_video(&media);
    let server = LocalHttpMediaServer::start(media);

    let mut engine_config = headless_engine_config(&Config::default());
    engine_config.initial_viewport = (160, 90);
    engine_config.force_software_renderer = true;
    let backend = MpvBackend::spawn(engine_config).expect("spawn mpv backend");
    let events = backend.subscribe_events();
    let frame_rx = backend.subscribe_frames();
    backend
        .send_command(PlaybackCommand::Load {
            source: MediaSource::Uri(server.url()),
            start_position_secs: None,
        })
        .unwrap();

    let loaded = wait_for_event(&events, Duration::from_secs(12), |event| {
        matches!(event, PlaybackEvent::MediaLoaded(metadata) if metadata.has_video && metadata.has_audio)
    })
    .expect("MediaLoaded from local HTTP URL");
    let PlaybackEvent::MediaLoaded(metadata) = loaded else {
        unreachable!()
    };
    assert!(
        (metadata.duration_secs - 3.0).abs() < 0.6,
        "unexpected HTTP media duration: {}",
        metadata.duration_secs
    );
    let frame = wait_for_frame(&backend, &frame_rx, 0, Duration::from_secs(10))
        .expect("frame from local HTTP URL");
    assert_frame_has_content(&frame, 160, 90);

    backend
        .send_command(PlaybackCommand::SeekAbsolute(1.5))
        .unwrap();
    let _ = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(
            event,
            PlaybackEvent::PositionChanged { position, .. } if *position >= 1.35 && *position < 2.7
        )
    })
    .expect("position after seeking HTTP stream");
    backend.send_command(PlaybackCommand::Pause).unwrap();
    let _ = wait_for_event(&events, Duration::from_secs(5), |event| {
        matches!(event, PlaybackEvent::StateChanged(PlaybackStatus::Paused))
    })
    .expect("paused state after HTTP playback");
    backend.shutdown();
    drop(server);
}

#[test]
fn p1_playlist_queue_advances_navigates_and_restores_headless() {
    init_tracing();
    if !ffmpeg_available() {
        eprintln!("skipping: ffmpeg with libx264 is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first.m4a");
    let second = dir.path().join("second.m4a");
    generate_test_audio_with_duration(&first, "1.5");
    generate_test_audio_with_duration(&second, "1.5");
    let first_source = MediaSource::LocalPath(std::fs::canonicalize(&first).unwrap());
    let second_source = MediaSource::LocalPath(std::fs::canonicalize(&second).unwrap());

    let mut engine_config = headless_engine_config(&Config::default());
    engine_config.initial_viewport = (160, 90);
    engine_config.force_software_renderer = true;
    let backend = Arc::new(MpvBackend::spawn(engine_config).expect("spawn mpv backend"));
    let db_path = dir.path().join("library.db");
    let db = LibraryDb::open(&db_path).unwrap();
    let mut controller = PlaybackController::new(backend.clone(), db, Config::default());
    let events = controller.subscribe_backend_events();

    let open_events =
        controller.load_playlist_and_play(vec![first_source.clone(), second_source.clone()], 0);
    assert!(
        open_events.contains(&ControllerEvent::PlaylistChanged),
        "loading a queue should report PlaylistChanged: {open_events:?}"
    );
    assert_eq!(controller.playlist().len(), 2);
    assert_eq!(controller.playlist().current_index(), Some(0));
    assert!(
        pump_controller_until(
            &mut controller,
            &events,
            Duration::from_secs(10),
            |controller| controller.playlist().current_index() == Some(0)
                && controller.snapshot().source.as_ref() == Some(&first_source)
                && controller.snapshot().status == PlaybackStatus::Playing
                && controller.snapshot().metadata.is_some(),
        ),
        "first queue item should load and start playing"
    );
    assert!(
        pump_controller_until(
            &mut controller,
            &events,
            Duration::from_secs(15),
            |controller| controller.playlist().current_index() == Some(1)
                && controller.snapshot().source.as_ref() == Some(&second_source)
                && controller.snapshot().status == PlaybackStatus::Playing
                && controller.snapshot().metadata.is_some(),
        ),
        "queue should auto-advance to the second item at EOF"
    );

    let _ = controller.previous_track();
    assert!(
        pump_controller_until(
            &mut controller,
            &events,
            Duration::from_secs(10),
            |controller| controller.playlist().current_index() == Some(0)
                && controller.snapshot().source.as_ref() == Some(&first_source)
                && controller.snapshot().metadata.is_some(),
        ),
        "previous_track should reload the first queue item"
    );
    let _ = controller.pause();
    assert!(
        pump_controller_until(
            &mut controller,
            &events,
            Duration::from_secs(5),
            |controller| controller.snapshot().status == PlaybackStatus::Paused,
        ),
        "controller pause should reach the paused state"
    );
    let _ = controller.set_volume(60.0);
    let _ = controller.set_speed(1.5);
    assert_eq!(controller.snapshot().volume, 60.0);
    assert_eq!(controller.snapshot().speed, 1.5);

    controller.shutdown();
    drop(controller);
    let db = LibraryDb::open(&db_path).unwrap();
    let (queue, cursor) = db.load_queue().unwrap();
    assert_eq!(queue.len(), 2);
    assert_eq!(cursor, Some(0));
    assert_eq!(queue[0].source, first_source);
    assert_eq!(queue[1].source, second_source);
}

fn test_bgra_frame(width: u32, height: u32, pixels: Vec<u8>) -> VideoFrame {
    let mut frame = VideoFrame::new(
        width,
        height,
        width * 4,
        pixels,
        lumina_backend_mpv::PixelFormat::Bgra8,
    );
    frame.pts_generation = 1;
    frame
}

fn solid_bgra_frame(width: u32, height: u32, bgra: [u8; 4]) -> VideoFrame {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for _ in 0..width * height {
        pixels.extend_from_slice(&bgra);
    }
    test_bgra_frame(width, height, pixels)
}

#[test]
fn completely_black_opaque_frame_is_not_visible_content() {
    let black = solid_bgra_frame(8, 4, [0, 0, 0, 255]);
    assert!(!bgr_pixels_have_visible_content(&black.pixels, 32, 8, 4));
    assert!(!frame_has_visible_content(&black, 8, 4));
}

#[test]
fn alpha_variation_alone_is_not_visible_content() {
    let mut pixels = Vec::with_capacity(8 * 4 * 4);
    for index in 0..8 * 4 {
        let alpha = if index % 2 == 0 { 0 } else { 255 };
        pixels.extend_from_slice(&[0, 0, 0, alpha]);
    }
    let frame = test_bgra_frame(8, 4, pixels);
    assert!(!bgr_pixels_have_visible_content(&frame.pixels, 32, 8, 4));
    assert!(!frame_has_visible_content(&frame, 8, 4));
}

#[test]
fn colored_frame_is_visible_content_regardless_of_alpha() {
    for alpha in [0, 255] {
        let mut pixels = Vec::with_capacity(8 * 4 * 4);
        for index in 0..8 * 4 {
            if index % 2 == 0 {
                pixels.extend_from_slice(&[0, 0, 200, alpha]);
            } else {
                pixels.extend_from_slice(&[200, 200, 0, alpha]);
            }
        }
        let frame = test_bgra_frame(8, 4, pixels);
        assert!(bgr_pixels_have_visible_content(&frame.pixels, 32, 8, 4));
        assert!(frame_has_visible_content(&frame, 8, 4));
        assert_frame_has_content(&frame, 8, 4);
    }
}

#[test]
#[should_panic(expected = "frame looks uniform/blank or all black")]
fn assert_frame_has_content_rejects_opaque_black_frame() {
    let black = solid_bgra_frame(8, 4, [0, 0, 0, 255]);
    assert_frame_has_content(&black, 8, 4);
}
