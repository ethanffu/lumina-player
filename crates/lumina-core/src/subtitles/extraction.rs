//! On-demand extraction of embedded text subtitle tracks via `ffmpeg`.
//!
//! The resulting `.srt` files live in a deterministic, content-addressed
//! cache under `$XDG_DATA_HOME/lumina-player/subtitles/extracted/` and are
//! published atomically. Extraction runs in an isolated process group with a
//! hard timeout and cooperative cancellation so stale track requests never
//! leave runaway `ffmpeg` processes behind.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::backend::CoreError;
use crate::process::{
    BoundedPipe, PIPE_DRAIN_TIMEOUT, PIPE_KILLED_DRAIN_TIMEOUT, STDERR_CAPTURE_LIMIT,
    isolate_process_group, kill_process_tree, spawn_bounded_reader,
};

/// Hard timeout for extracting one embedded subtitle track.
pub const EMBEDDED_SUBTITLE_EXTRACTION_TIMEOUT_SECS: u64 = 120;

const FFMPEG_POLL_INTERVAL: Duration = Duration::from_millis(15);
const EMBEDDED_SUBTITLE_CACHE_EXTENSION: &str = "srt";

/// Codecs whose embedded subtitle payload can be decoded to plain text.
///
/// Bitmap subtitle formats (`hdmv_pgs_subtitle`, `dvd_subtitle`,
/// `dvb_subtitle`, `xsub`, ...) are intentionally rejected because they have
/// no textual representation to extract.
pub fn is_extractable_text_subtitle_codec(codec: Option<&str>) -> bool {
    const EXTRACTABLE_CODECS: [&str; 8] = [
        "subrip", "srt", "ass", "ssa", "webvtt", "mov_text", "text", "utf8",
    ];
    codec
        .map(str::trim)
        .filter(|codec| !codec.is_empty())
        .map(str::to_ascii_lowercase)
        .is_some_and(|codec| EXTRACTABLE_CODECS.contains(&codec.as_str()))
}

fn fnv1a_update(mut hash: u64, bytes: &[u8]) -> u64 {
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn hash_field(hash: &mut u64, bytes: &[u8]) {
    *hash = fnv1a_update(*hash, bytes);
    *hash = fnv1a_update(*hash, &(bytes.len() as u64).to_le_bytes());
}

fn extraction_cache_key(
    canonical_path: &Path,
    file_size: u64,
    modified: SystemTime,
    subtitle_stream_ordinal: usize,
) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    hash_field(&mut hash, canonical_path.as_os_str().as_encoded_bytes());
    hash_field(&mut hash, &file_size.to_le_bytes());
    let epoch_delta_nanos: i128 = match modified.duration_since(UNIX_EPOCH) {
        Ok(duration) => {
            i128::from(duration.as_secs()) * 1_000_000_000 + i128::from(duration.subsec_nanos())
        }
        Err(err) => {
            let duration = err.duration();
            -(i128::from(duration.as_secs()) * 1_000_000_000 + i128::from(duration.subsec_nanos()))
        }
    };
    hash_field(&mut hash, &epoch_delta_nanos.to_le_bytes());
    hash_field(&mut hash, &(subtitle_stream_ordinal as u64).to_le_bytes());
    hash
}

fn cancelled_error() -> CoreError {
    CoreError::InvalidInput("embedded subtitle extraction cancelled".to_string())
}

struct TemporaryPath {
    path: PathBuf,
}

impl Drop for TemporaryPath {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn kill_and_drain(child: &mut Child, stderr_pipe: &mut Option<BoundedPipe>) {
    kill_process_tree(child);
    if let Some(pipe) = stderr_pipe.take() {
        let _ = pipe.finish(PIPE_KILLED_DRAIN_TIMEOUT);
    }
}

fn stderr_summary(stderr: &[u8], status: &std::process::ExitStatus) -> String {
    let text = String::from_utf8_lossy(stderr);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return format!("ffmpeg exited with {status}");
    }
    let count = trimmed.chars().count();
    if count > 800 {
        trimmed.chars().skip(count - 800).collect()
    } else {
        trimmed.to_string()
    }
}

fn run_ffmpeg_extraction(
    ffmpeg: &Path,
    media_path: &Path,
    subtitle_stream_ordinal: usize,
    output_path: &Path,
    cancel: &AtomicBool,
    timeout: Duration,
) -> Result<(), CoreError> {
    let args: Vec<OsString> = vec![
        "-y".into(),
        "-v".into(),
        "error".into(),
        "-i".into(),
        media_path.as_os_str().to_owned(),
        "-map".into(),
        format!("0:s:{subtitle_stream_ordinal}").into(),
        "-c:s".into(),
        "srt".into(),
        output_path.as_os_str().to_owned(),
    ];
    let mut command = Command::new(ffmpeg);
    command
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    isolate_process_group(&mut command);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(CoreError::InvalidInput(format!(
                "ffmpeg not found: {}",
                ffmpeg.display()
            )));
        }
        Err(err) => return Err(CoreError::Io(err)),
    };
    let mut stderr_pipe = child
        .stderr
        .take()
        .map(|pipe| spawn_bounded_reader(pipe, STDERR_CAPTURE_LIMIT, true));

    let deadline = Instant::now() + timeout;
    let status = loop {
        if cancel.load(Ordering::SeqCst) {
            kill_and_drain(&mut child, &mut stderr_pipe);
            return Err(cancelled_error());
        }
        if Instant::now() >= deadline {
            kill_and_drain(&mut child, &mut stderr_pipe);
            return Err(CoreError::Backend(format!(
                "ffmpeg timed out after {} seconds",
                timeout.as_secs()
            )));
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(FFMPEG_POLL_INTERVAL),
            Err(err) => {
                kill_and_drain(&mut child, &mut stderr_pipe);
                return Err(CoreError::Io(err));
            }
        }
    };

    let stderr = stderr_pipe
        .take()
        .map(|pipe| pipe.finish(PIPE_DRAIN_TIMEOUT))
        .unwrap_or_default();
    if !status.success() {
        return Err(CoreError::Backend(format!(
            "ffmpeg failed: {}",
            stderr_summary(&stderr, &status)
        )));
    }
    Ok(())
}

fn extract_embedded_subtitle_to_cache_with_timeout(
    ffmpeg: &Path,
    media_path: &Path,
    subtitle_stream_ordinal: usize,
    cache_dir: &Path,
    cancel: &AtomicBool,
    timeout: Duration,
) -> Result<PathBuf, CoreError> {
    if cancel.load(Ordering::SeqCst) {
        return Err(cancelled_error());
    }
    let canonical_path = std::fs::canonicalize(media_path)?;
    let metadata = std::fs::metadata(&canonical_path)?;
    let modified = metadata.modified()?;
    let cache_key = extraction_cache_key(
        &canonical_path,
        metadata.len(),
        modified,
        subtitle_stream_ordinal,
    );
    let target = cache_dir.join(format!(
        "{cache_key:016x}.{EMBEDDED_SUBTITLE_CACHE_EXTENSION}"
    ));
    if target.is_file() {
        return Ok(target);
    }
    if cancel.load(Ordering::SeqCst) {
        return Err(cancelled_error());
    }
    std::fs::create_dir_all(cache_dir)?;
    // Reserve a unique same-directory path, then release the placeholder so
    // ffmpeg can create it with the `.srt` extension. `TemporaryPath` removes
    // partial output on error, timeout or cancellation.
    let placeholder = tempfile::Builder::new()
        .prefix(".embedded-subtitle-")
        .suffix(".srt")
        .tempfile_in(cache_dir)?;
    let temporary = TemporaryPath {
        path: placeholder.path().to_path_buf(),
    };
    drop(placeholder);

    run_ffmpeg_extraction(
        ffmpeg,
        &canonical_path,
        subtitle_stream_ordinal,
        &temporary.path,
        cancel,
        timeout,
    )?;
    if cancel.load(Ordering::SeqCst) {
        return Err(cancelled_error());
    }
    if !temporary.path.is_file() {
        return Err(CoreError::Backend(
            "ffmpeg did not produce an embedded subtitle file".to_string(),
        ));
    }
    match std::fs::rename(&temporary.path, &target) {
        Ok(()) => Ok(target),
        Err(err) => {
            if target.is_file() {
                Ok(target)
            } else {
                Err(CoreError::Io(err))
            }
        }
    }
}

/// Extract embedded subtitle stream `subtitle_stream_ordinal` (zero-based
/// across embedded subtitle streams only, excluding external tracks) from
/// `media_path` into a deterministic `.srt` cache file.
///
/// A cache hit returns immediately without spawning `ffmpeg`. On a miss the
/// process runs in its own process group with a bounded timeout and
/// cooperative cancellation; partial output is discarded and successful
/// output is published atomically.
fn ensure_ffmpeg_enabled(
    capabilities: crate::platform_capabilities::PlatformCapabilities,
) -> Result<(), CoreError> {
    if capabilities.external_ffmpeg {
        Ok(())
    } else {
        Err(CoreError::InvalidInput(
            "embedded subtitle extraction is unavailable: external ffmpeg is disabled on this platform"
                .to_string(),
        ))
    }
}

pub fn extract_embedded_subtitle_to_cache(
    ffmpeg: &Path,
    media_path: &Path,
    subtitle_stream_ordinal: usize,
    cache_dir: &Path,
    cancel: &AtomicBool,
) -> Result<PathBuf, CoreError> {
    ensure_ffmpeg_enabled(crate::platform_capabilities::platform_capabilities())?;
    extract_embedded_subtitle_to_cache_with_timeout(
        ffmpeg,
        media_path,
        subtitle_stream_ordinal,
        cache_dir,
        cancel,
        Duration::from_secs(EMBEDDED_SUBTITLE_EXTRACTION_TIMEOUT_SECS),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::detect_ffmpeg_binary;
    use std::sync::Arc;

    fn ffmpeg_or_skip() -> Option<PathBuf> {
        let ffmpeg = detect_ffmpeg_binary(None)?;
        Some(ffmpeg)
    }

    fn run_ffmpeg_fixture(ffmpeg: &Path, dir: &Path, args: &[&str]) {
        let status = Command::new(ffmpeg)
            .args(["-y", "-v", "error"])
            .args(args)
            .current_dir(dir)
            .status()
            .expect("spawn ffmpeg test fixture");
        assert!(status.success(), "ffmpeg fixture failed: {args:?}");
    }

    #[test]
    fn extractable_text_codecs_are_recognized_case_insensitively() {
        for codec in [
            Some("subrip"),
            Some("SRT"),
            Some("ass"),
            Some("ssa"),
            Some("webvtt"),
            Some("mov_text"),
            Some(" text "),
            Some("UTF8"),
        ] {
            assert!(is_extractable_text_subtitle_codec(codec), "{codec:?}");
        }
        for codec in [
            None,
            Some(""),
            Some("   "),
            Some("hdmv_pgs_subtitle"),
            Some("dvd_subtitle"),
            Some("dvb_subtitle"),
            Some("xsub"),
            Some("unknown"),
        ] {
            assert!(!is_extractable_text_subtitle_codec(codec), "{codec:?}");
        }
    }

    #[test]
    fn extracts_deterministic_srt_cache_and_uses_cache_hit() {
        let Some(ffmpeg) = ffmpeg_or_skip() else {
            eprintln!("skipping embedded subtitle extraction test: ffmpeg unavailable");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first.srt");
        let second = dir.path().join("second.srt");
        std::fs::write(&first, "1\n00:00:00,000 --> 00:00:01,000\nFirst track\n").unwrap();
        std::fs::write(
            &second,
            "1\n00:00:00,000 --> 00:00:01,000\nSecond track 第二轨\n",
        )
        .unwrap();
        let media = dir.path().join("muxed.mkv");
        run_ffmpeg_fixture(
            &ffmpeg,
            dir.path(),
            &[
                "-i",
                "first.srt",
                "-i",
                "second.srt",
                "-map",
                "0:0",
                "-map",
                "1:0",
                "-c:s",
                "srt",
                media.to_str().unwrap(),
            ],
        );
        let cache_dir = dir.path().join("cache").join("extracted");
        let cancel = AtomicBool::new(false);

        let cache_path =
            extract_embedded_subtitle_to_cache(&ffmpeg, &media, 1, &cache_dir, &cancel).unwrap();
        assert_eq!(
            cache_path.extension().and_then(|ext| ext.to_str()),
            Some("srt")
        );
        assert_eq!(cache_path.parent(), Some(cache_dir.as_path()));
        let extracted = std::fs::read_to_string(&cache_path).unwrap();
        assert!(extracted.contains("Second track 第二轨"), "{extracted}");
        assert!(!extracted.contains("First track"), "{extracted}");

        // A cached request returns the same path without spawning ffmpeg at all.
        let hit = extract_embedded_subtitle_to_cache(
            Path::new("/nonexistent/ffmpeg"),
            &media,
            1,
            &cache_dir,
            &cancel,
        )
        .unwrap();
        assert_eq!(hit, cache_path);

        // Different stream ordinals use distinct cache entries.
        let first_path =
            extract_embedded_subtitle_to_cache(&ffmpeg, &media, 0, &cache_dir, &cancel).unwrap();
        assert_ne!(first_path, cache_path);
        let first_text = std::fs::read_to_string(&first_path).unwrap();
        assert!(first_text.contains("First track"), "{first_text}");

        // Cache key is canonical-path based: a non-canonical alias hits the
        // same entry, while a changed mtime produces a new key.
        let alias = dir.path().join(".").join("muxed.mkv");
        let alias_hit =
            extract_embedded_subtitle_to_cache(&ffmpeg, &alias, 1, &cache_dir, &cancel).unwrap();
        assert_eq!(alias_hit, cache_path);
        let file = std::fs::OpenOptions::new()
            .write(true)
            .open(&media)
            .unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_secs(1_700_000_000))
            .unwrap();
        drop(file);
        let refreshed =
            extract_embedded_subtitle_to_cache(&ffmpeg, &media, 1, &cache_dir, &cancel).unwrap();
        assert_ne!(refreshed, cache_path);
        assert!(refreshed.is_file());

        // Atomic publication leaves no temporary staging files behind.
        let leftovers: Vec<_> = std::fs::read_dir(&cache_dir)
            .unwrap()
            .flatten()
            .filter(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                name.ends_with(".tmp") || name.starts_with(".embedded-subtitle-")
            })
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[test]
    fn reports_ffmpeg_failure_without_publishing_partial_cache() {
        let Some(ffmpeg) = ffmpeg_or_skip() else {
            eprintln!("skipping embedded subtitle failure test: ffmpeg unavailable");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let media = dir.path().join("no-subs.mkv");
        run_ffmpeg_fixture(
            &ffmpeg,
            dir.path(),
            &[
                "-f",
                "lavfi",
                "-i",
                "color=c=black:s=16x16:d=0.1:r=1",
                "-c:v",
                "mpeg4",
                media.to_str().unwrap(),
            ],
        );
        let cache_dir = dir.path().join("cache");
        let cancel = AtomicBool::new(false);
        let err = extract_embedded_subtitle_to_cache(&ffmpeg, &media, 0, &cache_dir, &cancel)
            .expect_err("missing subtitle stream must fail");
        assert!(err.to_string().contains("ffmpeg failed"), "{err}");
        let entries = std::fs::read_dir(&cache_dir)
            .map(|entries| entries.flatten().collect::<Vec<_>>())
            .unwrap_or_default();
        assert!(entries.is_empty(), "{entries:?}");
    }

    #[cfg(unix)]
    fn write_sleep_script(dir: &Path, marker: &Path) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let script = dir.join("fake-ffmpeg");
        let body = format!(
            "#!/bin/sh\ntouch '{}'\nsleep 30\n",
            marker.to_string_lossy().replace('\'', "'\\''")
        );
        std::fs::write(&script, body).unwrap();
        let mut permissions = std::fs::metadata(&script).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&script, permissions).unwrap();
        script
    }

    #[cfg(unix)]
    #[test]
    fn cancellation_kills_running_ffmpeg_and_removes_partial_output() {
        let dir = tempfile::tempdir().unwrap();
        let media = dir.path().join("media.mkv");
        std::fs::write(&media, b"media").unwrap();
        let marker = dir.path().join("started");
        let script = write_sleep_script(dir.path(), &marker);
        let cache_dir = dir.path().join("cache");
        let cancel = Arc::new(AtomicBool::new(false));
        let caller_cancel = cancel.clone();
        let caller_script = script.clone();
        let caller_media = media.clone();
        let caller_cache = cache_dir.clone();
        let handle = std::thread::spawn(move || {
            extract_embedded_subtitle_to_cache(
                &caller_script,
                &caller_media,
                0,
                &caller_cache,
                &caller_cancel,
            )
        });
        let started = Instant::now();
        while !marker.exists() && started.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(marker.exists(), "fake ffmpeg did not start");
        cancel.store(true, Ordering::SeqCst);
        let result = handle.join().unwrap();
        let err = result.expect_err("cancelled extraction must fail");
        assert!(err.to_string().contains("cancelled"), "{err}");
        assert!(started.elapsed() < Duration::from_secs(5));
        let entries: Vec<_> = std::fs::read_dir(&cache_dir)
            .map(|entries| entries.flatten().collect())
            .unwrap_or_default();
        assert!(entries.is_empty(), "{:?}", entries.len());
    }

    #[cfg(unix)]
    #[test]
    fn extraction_timeout_bounds_ffmpeg_lifetime() {
        let dir = tempfile::tempdir().unwrap();
        let media = dir.path().join("media.mkv");
        std::fs::write(&media, b"media").unwrap();
        let marker = dir.path().join("started");
        let script = write_sleep_script(dir.path(), &marker);
        let cache_dir = dir.path().join("cache");
        let cancel = AtomicBool::new(false);
        let started = Instant::now();
        let err = extract_embedded_subtitle_to_cache_with_timeout(
            &script,
            &media,
            0,
            &cache_dir,
            &cancel,
            Duration::from_millis(200),
        )
        .expect_err("timed out extraction must fail");
        assert!(err.to_string().contains("timed out"), "{err}");
        assert!(marker.exists());
        assert!(started.elapsed() < Duration::from_secs(5));
        let entries: Vec<_> = std::fs::read_dir(&cache_dir)
            .map(|entries| entries.flatten().collect())
            .unwrap_or_default();
        assert!(entries.is_empty(), "{:?}", entries.len());
    }

    #[test]
    fn ensure_ffmpeg_enabled_respects_capabilities() {
        assert!(matches!(
            ensure_ffmpeg_enabled(
                crate::platform_capabilities::PlatformCapabilities::mobile_disabled()
            ),
            Err(CoreError::InvalidInput(_))
        ));
        assert!(
            ensure_ffmpeg_enabled(
                crate::platform_capabilities::PlatformCapabilities::all_available()
            )
            .is_ok()
        );
    }

    #[test]
    fn pre_cancelled_request_does_not_spawn_ffmpeg() {
        let dir = tempfile::tempdir().unwrap();
        let media = dir.path().join("media.mkv");
        std::fs::write(&media, b"media").unwrap();
        let cache_dir = dir.path().join("cache");
        let cancel = AtomicBool::new(true);
        let err = extract_embedded_subtitle_to_cache(
            Path::new("/nonexistent/ffmpeg"),
            &media,
            0,
            &cache_dir,
            &cancel,
        )
        .expect_err("pre-cancelled extraction must fail");
        assert!(err.to_string().contains("cancelled"), "{err}");
    }
}
