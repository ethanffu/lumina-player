//! UI-framework-independent video frames and the lock-light "latest frame"
//! exchange shared between the mpv render thread and the GPUI canvas.
//!
//! The contracts live in `lumina-mobile-core` and are re-exported here so
//! existing `lumina_backend_mpv` paths remain stable.

pub use lumina_mobile_core::media::frame::{FrameExchange, PixelFormat, VideoFrame};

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
