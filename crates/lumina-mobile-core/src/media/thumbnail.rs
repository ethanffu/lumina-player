//! Pure thumbnail DTO, bounds and time-bucket helpers shared by thumbnail
//! providers.
//!
//! Extracted verbatim from `lumina-backend-mpv/src/thumbnail.rs`. The
//! libmpv-backed `ThumbnailService` and its cache remain owned by
//! `lumina-backend-mpv`; mobile hosts implement their own provider using these
//! helpers.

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
}
