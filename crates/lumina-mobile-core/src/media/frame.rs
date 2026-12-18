//! UI-framework-independent video frames and the lock-light "latest frame"
//! exchange shared between a playback render thread and a UI canvas.
//!
//! Extracted verbatim from `lumina-backend-mpv/src/frame.rs`; the only API
//! addition is [`PixelFormat::bytes_per_pixel`], used by
//! [`VideoFrame::is_consistent`].

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::Mutex;

/// Pixel layout of [`VideoFrame::pixels`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PixelFormat {
    /// 4 bytes per pixel: blue, green, red, alpha (matches GPUI `RenderImage`).
    Bgra8,
}

impl PixelFormat {
    /// Number of bytes occupied by one pixel in this layout.
    pub const fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Bgra8 => 4,
        }
    }
}

/// A decoded, scaled and subtitle-composited video frame ready for upload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    /// Bytes per row (normally `width * 4`).
    pub stride: u32,
    /// Tightly or stride-packed BGRA pixels, top-down.
    pub pixels: Vec<u8>,
    pub format: PixelFormat,
    /// Monotonic frame generation assigned by [`FrameExchange::publish`].
    pub pts_generation: u64,
}

impl VideoFrame {
    /// Create a frame with `pts_generation = 0`; the exchange assigns the
    /// real generation on publish.
    pub fn new(width: u32, height: u32, stride: u32, pixels: Vec<u8>, format: PixelFormat) -> Self {
        Self {
            width,
            height,
            stride,
            pixels,
            format,
            pts_generation: 0,
        }
    }

    /// Number of bytes currently stored.
    pub fn byte_len(&self) -> usize {
        self.pixels.len()
    }

    /// True when the frame carries no pixels or has zero dimensions.
    pub fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0 || self.pixels.is_empty()
    }

    /// Validate dimensions against the buffer length.
    pub fn is_consistent(&self) -> bool {
        let row_bytes = self.width as usize * self.format.bytes_per_pixel();
        self.width > 0
            && self.height > 0
            && self.stride as usize >= row_bytes
            && self.pixels.len() >= self.stride as usize * self.height as usize
    }
}

struct ExchangeState {
    latest: Option<VideoFrame>,
    pool: Vec<Vec<u8>>,
}

/// Shared slot holding only the newest frame plus a small pool of reusable
/// pixel buffers. The render thread overwrites stale frames instead of
/// queuing them, and the UI thread takes the latest frame when a new
/// generation arrives.
#[derive(Clone)]
pub struct FrameExchange {
    inner: Arc<ExchangeInner>,
}

struct ExchangeInner {
    state: Mutex<ExchangeState>,
    next_generation: AtomicU64,
    published: AtomicU64,
    max_pool_buffers: usize,
    max_buffer_bytes: usize,
}

impl Default for FrameExchange {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameExchange {
    pub fn new() -> Self {
        Self::with_pool_limits(2, 128 * 1024 * 1024)
    }

    /// Create an exchange with explicit buffer pool limits (bytes per buffer).
    pub fn with_pool_limits(max_pool_buffers: usize, max_buffer_bytes: usize) -> Self {
        Self {
            inner: Arc::new(ExchangeInner {
                state: Mutex::new(ExchangeState {
                    latest: None,
                    pool: Vec::new(),
                }),
                next_generation: AtomicU64::new(0),
                published: AtomicU64::new(0),
                max_pool_buffers,
                max_buffer_bytes,
            }),
        }
    }

    /// Obtain a zeroed pixel buffer of at least `len` bytes, reusing a pooled
    /// buffer when available. The returned buffer keeps its capacity for the
    /// next recycle.
    pub fn acquire_buffer(&self, len: usize) -> Vec<u8> {
        if let Some(mut buffer) = self.inner.state.lock().pool.pop() {
            buffer.resize(len, 0);
            return buffer;
        }
        vec![0u8; len]
    }

    /// Copy `source` into a pixel buffer of exactly `source.len()` bytes,
    /// reusing pooled capacity when available. Fresh allocations copy directly
    /// into uninitialized capacity instead of zero-filling first.
    pub fn acquire_buffer_from_slice(&self, source: &[u8]) -> Vec<u8> {
        let pooled = self.inner.state.lock().pool.pop();
        let mut buffer = pooled.unwrap_or_else(|| Vec::with_capacity(source.len()));
        buffer.clear();
        if buffer.capacity() < source.len() {
            buffer.reserve_exact(source.len());
        }
        buffer.extend_from_slice(source);
        buffer
    }

    fn recycle_locked(&self, state: &mut ExchangeState, mut buffer: Vec<u8>) {
        if buffer.capacity() > self.inner.max_buffer_bytes
            || state.pool.len() >= self.inner.max_pool_buffers
        {
            return;
        }
        buffer.clear();
        state.pool.push(buffer);
    }

    /// Return a pixel buffer to the pool for the next [`Self::acquire_buffer`]
    /// call. Oversized buffers are dropped instead of retained.
    pub fn recycle_buffer(&self, buffer: Vec<u8>) {
        let mut state = self.inner.state.lock();
        self.recycle_locked(&mut state, buffer);
    }

    /// Publish a new frame as the latest frame and return its generation.
    /// Any unconsumed previous frame has its pixel buffer recycled.
    pub fn publish(&self, mut frame: VideoFrame) -> u64 {
        let generation = self.inner.next_generation.fetch_add(1, Ordering::SeqCst) + 1;
        frame.pts_generation = generation;
        {
            let mut state = self.inner.state.lock();
            if let Some(previous) = state.latest.replace(frame) {
                self.recycle_locked(&mut state, previous.pixels);
            }
        }
        self.inner.published.fetch_add(1, Ordering::SeqCst);
        generation
    }

    /// Generation of the most recently published frame (0 before the first).
    pub fn latest_generation(&self) -> u64 {
        self.inner.next_generation.load(Ordering::SeqCst)
    }

    /// Total number of frames published since creation.
    pub fn published_count(&self) -> u64 {
        self.inner.published.load(Ordering::SeqCst)
    }

    /// Take the latest frame only if it is newer than `seen_generation`.
    pub fn take_if_newer(&self, seen_generation: u64) -> Option<VideoFrame> {
        let mut state = self.inner.state.lock();
        let is_newer = state
            .latest
            .as_ref()
            .is_some_and(|frame| frame.pts_generation > seen_generation);
        if is_newer { state.latest.take() } else { None }
    }

    /// Unconditionally take the latest frame, leaving the slot empty.
    pub fn take_latest(&self) -> Option<VideoFrame> {
        self.inner.state.lock().latest.take()
    }

    /// Drop the latest frame (recycling its pixel buffer when possible) so a
    /// previous file's frame cannot leak into the next load or an audio-only
    /// track.
    pub fn clear(&self) {
        let mut state = self.inner.state.lock();
        if let Some(previous) = state.latest.take() {
            self.recycle_locked(&mut state, previous.pixels);
        }
    }

    /// Non-destructively clone the latest published frame without consuming
    /// it (used by the screenshot fallback and diagnostics).
    pub fn peek_latest(&self) -> Option<VideoFrame> {
        self.inner.state.lock().latest.clone()
    }

    /// Clone the latest frame (used by tests and diagnostics; the hot path
    /// should use [`Self::take_if_newer`]).
    pub fn snapshot(&self) -> Option<VideoFrame> {
        self.peek_latest()
    }

    /// Number of buffers currently parked in the reuse pool.
    pub fn pooled_buffers(&self) -> usize {
        self.inner.state.lock().pool.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(width: u32, height: u32, fill: u8) -> VideoFrame {
        VideoFrame::new(
            width,
            height,
            width * 4,
            vec![fill; (width * height * 4) as usize],
            PixelFormat::Bgra8,
        )
    }

    #[test]
    fn publish_assigns_monotonic_generations() {
        let exchange = FrameExchange::new();
        assert_eq!(exchange.latest_generation(), 0);
        assert!(exchange.take_latest().is_none());

        let first = exchange.publish(frame(4, 3, 0x11));
        let second = exchange.publish(frame(4, 3, 0x22));
        assert_eq!(first, 1);
        assert_eq!(second, 2);
        assert_eq!(exchange.latest_generation(), 2);
        assert_eq!(exchange.published_count(), 2);

        let taken = exchange.take_latest().unwrap();
        assert_eq!(taken.pts_generation, 2);
        assert_eq!(taken.pixels[0], 0x22);
        assert!(exchange.take_latest().is_none());
    }

    #[test]
    fn take_if_newer_only_returns_new_frames() {
        let exchange = FrameExchange::new();
        let generation = exchange.publish(frame(2, 2, 0xAA));
        assert!(exchange.take_if_newer(generation).is_none());
        assert!(exchange.take_if_newer(0).is_some());
        assert!(exchange.take_if_newer(generation).is_none());

        let next = exchange.publish(frame(2, 2, 0xBB));
        assert!(next > generation);
        let taken = exchange.take_if_newer(generation).unwrap();
        assert_eq!(taken.pts_generation, next);
        assert_eq!(taken.pixels[0], 0xBB);
    }

    #[test]
    fn peek_latest_is_non_destructive() {
        let exchange = FrameExchange::new();
        assert!(exchange.peek_latest().is_none());
        let generation = exchange.publish(frame(3, 2, 0x44));
        let peeked = exchange.peek_latest().expect("latest frame");
        assert_eq!(peeked.pts_generation, generation);
        assert_eq!(peeked.pixels[0], 0x44);
        // Peeking does not consume the frame.
        assert!(exchange.peek_latest().is_some());
        let taken = exchange.take_latest().expect("frame still present");
        assert_eq!(taken.pts_generation, generation);
        assert!(exchange.peek_latest().is_none());
        let _ = exchange.publish(frame(3, 2, 0x55));
        let consumed = exchange.take_if_newer(0).expect("frame newer than 0");
        assert_eq!(consumed.pixels[0], 0x55);
        assert!(exchange.peek_latest().is_none());
    }

    #[test]
    fn overwritten_frames_recycle_buffers() {
        let exchange = FrameExchange::with_pool_limits(2, 1024 * 1024);
        exchange.publish(frame(8, 8, 1));
        assert_eq!(exchange.pooled_buffers(), 0);
        // Publishing without consuming recycles the previous latest buffer.
        exchange.publish(frame(8, 8, 2));
        assert_eq!(exchange.pooled_buffers(), 1);
        exchange.publish(frame(8, 8, 3));
        assert_eq!(exchange.pooled_buffers(), 2);
        // Pool is bounded.
        exchange.publish(frame(8, 8, 4));
        assert_eq!(exchange.pooled_buffers(), 2);

        let buffer = exchange.acquire_buffer(8 * 8 * 4);
        assert_eq!(buffer.len(), 8 * 8 * 4);
        assert!(buffer.iter().all(|&b| b == 0));
        assert_eq!(exchange.pooled_buffers(), 1);

        // Recycle caps by buffer capacity.
        let small = exchange.acquire_buffer(16);
        exchange.recycle_buffer(small);
        exchange.publish(frame(8, 8, 5));
        let oversized = vec![0u8; 64];
        exchange.recycle_buffer(oversized);
        assert!(exchange.pooled_buffers() <= 2);
    }

    #[test]
    fn acquire_buffer_from_slice_reuses_pool_without_zeroing_or_stale_bytes() {
        let exchange = FrameExchange::with_pool_limits(2, 1024 * 1024);
        let fresh = exchange.acquire_buffer_from_slice(&[1, 2, 3]);
        assert_eq!(fresh, vec![1, 2, 3]);
        assert_eq!(fresh.len(), 3);

        let mut recycled = exchange.acquire_buffer(32);
        recycled.fill(0xAA);
        let recycled_capacity = recycled.capacity();
        exchange.recycle_buffer(recycled);
        assert_eq!(exchange.pooled_buffers(), 1);

        let reused = exchange.acquire_buffer_from_slice(&[9, 8, 7, 6]);
        assert_eq!(reused, vec![9, 8, 7, 6]);
        assert_eq!(reused.len(), 4);
        assert_eq!(reused.capacity(), recycled_capacity);
        assert_eq!(exchange.pooled_buffers(), 0);
        assert!(reused.iter().all(|&byte| byte != 0xAA));

        // Growing a pooled buffer fills the full requested range cleanly.
        let expanded_source: Vec<u8> = (0..=255).collect();
        let expanded = exchange.acquire_buffer_from_slice(&expanded_source);
        assert_eq!(expanded, expanded_source);
        assert!(expanded.capacity() >= expanded_source.len());
    }

    #[test]
    fn oversized_buffers_are_not_retained() {
        let exchange = FrameExchange::with_pool_limits(2, 64);
        exchange.publish(frame(8, 8, 1)); // 256 bytes > 64 limit
        exchange.publish(frame(8, 8, 2));
        assert_eq!(exchange.pooled_buffers(), 0);
        exchange.recycle_buffer(vec![0u8; 256]);
        assert_eq!(exchange.pooled_buffers(), 0);
    }

    #[test]
    fn frame_validation() {
        assert_eq!(PixelFormat::Bgra8.bytes_per_pixel(), 4);
        let good = frame(4, 2, 9);
        assert!(good.is_consistent());
        assert!(!good.is_empty());
        assert_eq!(good.byte_len(), 32);

        let empty = VideoFrame::new(0, 0, 0, Vec::new(), PixelFormat::Bgra8);
        assert!(empty.is_empty());
        assert!(!empty.is_consistent());

        let bad_stride = VideoFrame::new(4, 2, 4, vec![0; 32], PixelFormat::Bgra8);
        assert!(!bad_stride.is_consistent());
        let short = VideoFrame::new(4, 2, 16, vec![0; 16], PixelFormat::Bgra8);
        assert!(!short.is_consistent());
    }

    #[test]
    fn clear_drops_stale_latest_frame_and_recycles_buffer() {
        let exchange = FrameExchange::with_pool_limits(2, 1024 * 1024);
        exchange.publish(frame(8, 8, 1));
        assert!(exchange.peek_latest().is_some());
        exchange.clear();
        assert!(exchange.peek_latest().is_none());
        assert!(exchange.take_latest().is_none());
        assert_eq!(exchange.pooled_buffers(), 1);
        // Clearing an empty exchange is a no-op.
        exchange.clear();
        assert_eq!(exchange.pooled_buffers(), 1);
    }
}
