//! Pure video-probe DTOs shared by probing workers and UI queues.
//!
//! Extracted verbatim from `lumina-backend-mpv/src/video_probe.rs`. The
//! libmpv/ffmpeg-backed `VideoProbeWorker` remains owned by
//! `lumina-backend-mpv`; mobile backends use their native metadata APIs with
//! these types. [`VideoProbeResult::success`] and
//! [`VideoProbeResult::failure`] are public so the mpv worker can keep calling
//! them unchanged after switching to a `pub use` re-export.

use std::path::PathBuf;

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
    /// Build a successful result carrying probed metadata.
    pub fn success(uri: impl Into<String>, metadata: VideoProbeMetadata) -> Self {
        Self {
            uri: uri.into(),
            metadata: Some(metadata),
            error: None,
        }
    }

    /// Build a failed result carrying a human-readable error message.
    pub fn failure(uri: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            uri: uri.into(),
            metadata: None,
            error: Some(error.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_is_empty_only_when_all_fields_are_missing() {
        assert!(VideoProbeMetadata::default().is_empty());
        assert!(
            !VideoProbeMetadata {
                duration_secs: Some(1.0),
                ..VideoProbeMetadata::default()
            }
            .is_empty()
        );
        assert!(
            !VideoProbeMetadata {
                video_width: Some(1280),
                ..VideoProbeMetadata::default()
            }
            .is_empty()
        );
        assert!(
            !VideoProbeMetadata {
                video_height: Some(720),
                ..VideoProbeMetadata::default()
            }
            .is_empty()
        );
    }

    #[test]
    fn result_constructors_set_exactly_one_outcome() {
        let metadata = VideoProbeMetadata {
            duration_secs: Some(60.0),
            video_width: Some(1920),
            video_height: Some(1080),
        };
        let success = VideoProbeResult::success("/media/a.mp4", metadata.clone());
        assert_eq!(success.uri, "/media/a.mp4");
        assert_eq!(success.metadata, Some(metadata));
        assert_eq!(success.error, None);

        let failure = VideoProbeResult::failure("/media/b.mp4", "probe tool unavailable");
        assert_eq!(failure.uri, "/media/b.mp4");
        assert_eq!(failure.metadata, None);
        assert_eq!(failure.error.as_deref(), Some("probe tool unavailable"));

        let request = VideoProbeRequest {
            uri: "/media/a.mp4".into(),
            path: PathBuf::from("/media/a.mp4"),
        };
        assert_eq!(request.uri, "/media/a.mp4");
        assert_eq!(request.path, PathBuf::from("/media/a.mp4"));
    }
}
