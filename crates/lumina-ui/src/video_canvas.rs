//! Video presentation canvas.
//!
//! Renders the latest [`gpui::RenderImage`] produced from a decoded
//! [`lumina_backend_mpv::VideoFrame`] using `window.paint_image` with
//! aspect-preserving "contain" fit and a black letterbox background.
//!
//! Frame lifecycle contract (owned by `PlayerView`):
//! * every new frame replaces the previous `Arc<RenderImage>`;
//! * the previous image is handed to `window.drop_image(...)` immediately so
//!   the GPUI sprite atlas never accumulates stale full-resolution textures.
//!
//! The custom element also reports its laid-out bounds so the player can
//! debounce viewport resizes and ask libmpv to re-render at the physical
//! pixel size of the canvas.

use std::sync::Arc;

use gpui::{
    App, Bounds, Corners, IntoElement, RenderImage, Styled, Window, canvas, fill, px, size,
};
use lumina_backend_mpv::{FrameExchange, VideoFrame};
use smallvec::SmallVec;

/// Compute the aspect-preserving destination rectangle for an image of
/// `image_size` contained within `bounds` (`ObjectFit::Contain`).
pub fn contain_bounds(
    bounds: Bounds<gpui::Pixels>,
    image_width: u32,
    image_height: u32,
) -> Bounds<gpui::Pixels> {
    if image_width == 0 || image_height == 0 {
        return bounds;
    }
    let box_w = bounds.size.width.as_f32();
    let box_h = bounds.size.height.as_f32();
    let img_w = image_width as f32;
    let img_h = image_height as f32;
    let scale = (box_w / img_w).min(box_h / img_h).max(0.0);
    let draw_w = img_w * scale;
    let draw_h = img_h * scale;
    let origin_x = bounds.origin.x.as_f32() + (box_w - draw_w) * 0.5;
    let origin_y = bounds.origin.y.as_f32() + (box_h - draw_h) * 0.5;
    Bounds {
        origin: gpui::point(px(origin_x), px(origin_y)),
        size: size(px(draw_w), px(draw_h)),
    }
}

/// Convert a decoded BGRA [`VideoFrame`] into a GPUI [`RenderImage`].
///
/// A tightly packed frame transfers its pixel buffer directly into the image,
/// so that buffer is owned by GPUI and cannot be recycled until GPUI drops the
/// image. Frames that are invalid or require stride repacking keep ownership
/// of the source buffer and return it to `frames` for reuse.
pub fn render_image_from_frame(
    frame: VideoFrame,
    frames: &FrameExchange,
) -> Option<Arc<RenderImage>> {
    let VideoFrame {
        width,
        height,
        stride,
        pixels,
        ..
    } = frame;
    if width == 0 || height == 0 {
        frames.recycle_buffer(pixels);
        return None;
    }
    let Some(row_bytes) = (width as usize).checked_mul(4) else {
        frames.recycle_buffer(pixels);
        return None;
    };
    let Some(expected) = row_bytes.checked_mul(height as usize) else {
        frames.recycle_buffer(pixels);
        return None;
    };
    let buffer = if stride as usize == row_bytes && pixels.len() == expected {
        image::RgbaImage::from_raw(width, height, pixels)?
    } else {
        let mut compact = vec![0u8; expected];
        let stride = stride as usize;
        for row in 0..height as usize {
            let start = row.saturating_mul(stride);
            let Some(end) = start.checked_add(row_bytes) else {
                break;
            };
            if end <= pixels.len() {
                compact[row * row_bytes..(row + 1) * row_bytes]
                    .copy_from_slice(&pixels[start..end]);
            }
        }
        frames.recycle_buffer(pixels);
        image::RgbaImage::from_raw(width, height, compact)?
    };
    Some(Arc::new(RenderImage::new(SmallVec::from_elem(
        image::Frame::new(buffer),
        1,
    ))))
}

/// Build the video canvas element.
///
/// * `image` – current frame image (or `None` for a black canvas while
///   waiting for the first frame).
/// * `on_bounds` – invoked during layout with the canvas's logical size so the
///   owner can debounce a `ResizeViewport` command.
pub fn video_canvas(
    image: Option<Arc<RenderImage>>,
    mut on_bounds: impl FnMut(gpui::Size<gpui::Pixels>, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    canvas(
        move |bounds, window, cx| {
            on_bounds(bounds.size, window, cx);
            bounds.size
        },
        move |bounds, _prepaint, window, _cx| {
            // Always clear to black first: letterbox bars and the loading
            // state stay black and never flash the previous frame.
            window.paint_quad(fill(bounds, gpui::rgba(0x000000ff)));
            let Some(image) = image.as_ref() else {
                return;
            };
            if image.frame_count() == 0 {
                return;
            }
            let frame_size = image.size(0);
            let image_bounds = contain_bounds(
                bounds,
                frame_size.width.0.max(0) as u32,
                frame_size.height.0.max(0) as u32,
            );
            let _ = window.paint_image(
                bounds,
                image_bounds,
                Corners::default(),
                image.clone(),
                0,
                false,
            );
        },
    )
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, size};

    #[test]
    fn contain_bounds_centers_letterboxed_video() {
        // 16:9 image inside a square box -> 100x56.25 centered vertically.
        let bounds = Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(100.), px(100.)),
        };
        let fitted = contain_bounds(bounds, 160, 90);
        assert!((fitted.size.width.as_f32() - 100.0).abs() < 0.01);
        assert!((fitted.size.height.as_f32() - 56.25).abs() < 0.01);
        assert!((fitted.origin.x.as_f32()).abs() < 0.01);
        assert!((fitted.origin.y.as_f32() - 21.875).abs() < 0.01);
    }

    #[test]
    fn contain_bounds_pillarboxes_wide_boxes() {
        // 1:1 image inside 200x100 -> 100x100 centered horizontally.
        let bounds = Bounds {
            origin: point(px(10.), px(20.)),
            size: size(px(200.), px(100.)),
        };
        let fitted = contain_bounds(bounds, 50, 50);
        assert!((fitted.size.width.as_f32() - 100.0).abs() < 0.01);
        assert!((fitted.size.height.as_f32() - 100.0).abs() < 0.01);
        assert!((fitted.origin.x.as_f32() - 60.0).abs() < 0.01);
        assert!((fitted.origin.y.as_f32() - 20.0).abs() < 0.01);
    }

    #[test]
    fn render_image_from_frame_moves_tight_buffers_and_recycles_repacked_or_invalid_ones() {
        use lumina_backend_mpv::PixelFormat;

        let exchange = FrameExchange::with_pool_limits(4, 1024 * 1024);
        let tight_pixels = vec![1, 2, 3, 4, 5, 6, 7, 8];
        let tight = VideoFrame::new(2, 1, 8, tight_pixels.clone(), PixelFormat::Bgra8);
        let image = render_image_from_frame(tight, &exchange).expect("tight frame image");
        assert_eq!(image.frame_count(), 1);
        assert_eq!(image.size(0).width.0, 2);
        assert_eq!(image.size(0).height.0, 1);
        assert_eq!(image.as_bytes(0), Some(tight_pixels.as_slice()));
        assert_eq!(exchange.pooled_buffers(), 0);

        // Padded rows are compacted and the original buffer returns to the pool.
        let padded = VideoFrame::new(
            2,
            2,
            12,
            vec![
                1, 2, 3, 4, 5, 6, 7, 8, 0xEE, 0xEE, 0xEE, 0xEE, // row 0 + padding
                9, 10, 11, 12, 13, 14, 15, 16, 0xDD, 0xDD, 0xDD, 0xDD, // row 1 + padding
            ],
            PixelFormat::Bgra8,
        );
        let image = render_image_from_frame(padded, &exchange).expect("padded frame image");
        assert_eq!(image.size(0).width.0, 2);
        assert_eq!(image.size(0).height.0, 2);
        assert_eq!(
            image.as_bytes(0),
            Some([1u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16].as_slice())
        );
        assert_eq!(exchange.pooled_buffers(), 1);

        // Invalid zero-sized frames return None and recycle their buffer.
        let empty = VideoFrame::new(0, 2, 0, vec![0u8; 8], PixelFormat::Bgra8);
        assert!(render_image_from_frame(empty, &exchange).is_none());
        assert_eq!(exchange.pooled_buffers(), 2);
    }

    #[test]
    fn contain_bounds_handles_zero_dimensions() {
        let bounds = Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(100.), px(100.)),
        };
        assert_eq!(contain_bounds(bounds, 0, 100), bounds);
        assert_eq!(contain_bounds(bounds, 100, 0), bounds);
    }
}
