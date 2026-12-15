//! Headless integration tests for the libmpv backend.
//!
//! A synthetic 3-second H.264/AAC test video is generated with `ffmpeg`; the
//! tests then verify media loading, track parsing, non-empty BGRA frame
//! output (GPU EGL/PBO path and forced software fallback), seeking, playback
//! speed changes, pause/resize behavior, resume offsets, EOF handling and
//! clean shutdown.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError};
use lumina_backend_mpv::{EngineConfig, MpvBackend, RendererKind, VideoFrame};
use lumina_core::{
    Config, EofReason, HwDecMode, MediaSource, PlaybackBackend, PlaybackCommand, PlaybackEvent,
    PlaybackStatus, TrackType,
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

fn ffmpeg_available() -> bool {
    Command::new("ffmpeg")
        .arg("-version")
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false)
}

fn generate_test_video(path: &Path) {
    let status = Command::new("ffmpeg")
        .args([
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

fn generate_test_audio(path: &Path) {
    let status = Command::new("ffmpeg")
        .args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=330:duration=1.5",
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
    // testsrc produces color bars, so the frame must not be uniform.
    let first = frame.pixels[0];
    assert!(
        frame.pixels.iter().step_by(257).any(|&byte| byte != first),
        "frame looks uniform/blank"
    );
    let max = frame.pixels.iter().step_by(101).copied().max().unwrap_or(0);
    assert!(max > 32, "frame appears to be all black (max byte {max})");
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
    let mut engine_config = EngineConfig::from_config(&config);
    engine_config.initial_viewport = (320, 180);
    engine_config.volume = 80.0;
    engine_config.speed = 1.0;

    let backend = MpvBackend::spawn(engine_config).expect("spawn mpv backend");
    let kind = backend.renderer_kind();
    println!("auto-selected renderer: {kind:?} ({})", kind.label());
    assert!(
        matches!(kind, RendererKind::EglPbo | RendererKind::Software),
        "unexpected renderer kind"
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

    let mut engine_config = EngineConfig::from_config(&Config::default());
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
        first.pixels.chunks_exact(4).all(|pixel| pixel[3] == 255),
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
    let resized = wait_for_frame(
        &backend,
        &frame_rx,
        first.pts_generation,
        Duration::from_secs(8),
    )
    .map(|frame| {
        // Skip any frame still produced at the old size before the resize
        // command was processed.
        if frame.width == 240 && frame.height == 136 {
            frame
        } else {
            wait_for_frame(
                &backend,
                &frame_rx,
                frame.pts_generation,
                Duration::from_secs(8),
            )
            .expect("resized frame")
        }
    })
    .expect("frame after resize");
    assert_frame_has_content(&resized, 240, 136);
    assert!(resized.pixels.chunks_exact(4).all(|pixel| pixel[3] == 255));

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

    let mut engine_config = EngineConfig::from_config(&Config::default());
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

    let mut engine_config = EngineConfig::from_config(&Config::default());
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
        .send_command(PlaybackCommand::UpdateSubtitleStyle {
            font: "Noto Sans CJK SC".into(),
            font_size: 40.0,
            secondary_font_size: 28.0,
            codepage: "utf-8".into(),
            auto_load: true,
        })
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
fn invalid_media_reports_error_and_engine_stays_alive() {
    init_tracing();
    let dir = tempfile::tempdir().unwrap();
    let bogus = dir.path().join("not-a-video.mp4");
    std::fs::write(&bogus, b"definitely not an mp4 file").unwrap();

    let mut engine_config = EngineConfig::from_config(&Config::default());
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
