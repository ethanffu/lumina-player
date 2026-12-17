//! Software fallback renderer using `libmpv2-sys` with `MPV_RENDER_API_TYPE_SW`.
//!
//! Used automatically when no headless EGL/OpenGL context can be created
//! (headless CI, Docker, software-only VMs, missing GPU drivers). Pixels are
//! written top-down as BGRA bytes (via mpv's `bgra`/`bgr0` software format)
//! straight into a pooled [`FrameExchange`] buffer.

use std::ffi::c_void;
use std::os::raw::c_char;
use std::ptr;

use libmpv2::Mpv;
use libmpv2_sys::{
    MPV_RENDER_API_TYPE_SW, mpv_error_MPV_ERROR_INVALID_PARAMETER, mpv_render_context,
    mpv_render_context_create, mpv_render_context_free, mpv_render_context_render,
    mpv_render_context_report_swap, mpv_render_context_set_update_callback, mpv_render_param,
    mpv_render_param_type, mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE,
    mpv_render_param_type_MPV_RENDER_PARAM_SW_FORMAT,
    mpv_render_param_type_MPV_RENDER_PARAM_SW_POINTER,
    mpv_render_param_type_MPV_RENDER_PARAM_SW_SIZE,
    mpv_render_param_type_MPV_RENDER_PARAM_SW_STRIDE,
};

use crate::frame::{FrameExchange, PixelFormat, VideoFrame};

type UpdateCallback = Box<dyn Fn() + Send + Sync + 'static>;

/// Maximum viewport dimension accepted by the renderers; bounds software
/// buffer allocations and keeps `SW_SIZE`/stride casts within `i32`.
const MAX_VIEWPORT_DIMENSION: u32 = 8192;
const MIN_VIEWPORT_DIMENSION: u32 = 2;

fn sanitize_dimensions(width: u32, height: u32) -> (u32, u32) {
    (
        width.clamp(MIN_VIEWPORT_DIMENSION, MAX_VIEWPORT_DIMENSION),
        height.clamp(MIN_VIEWPORT_DIMENSION, MAX_VIEWPORT_DIMENSION),
    )
}

unsafe extern "C" fn sw_update_callback(ctx: *mut c_void) {
    if ctx.is_null() {
        return;
    }
    // SAFETY: `ctx` is the `UpdateCallback` box leaked in `SwRenderer::new`,
    // which stays alive until after the callback is unregistered in `Drop`.
    let callback = unsafe { &*(ctx as *const UpdateCallback) };
    // Never allow a Rust panic to unwind across the FFI boundary into libmpv.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(callback));
}

fn render_param(type_: mpv_render_param_type, data: *mut c_void) -> mpv_render_param {
    mpv_render_param { type_, data }
}

/// Software renderer backed by `mpv_render_context` with the `sw` API.
pub struct SwRenderer {
    ctx: *mut mpv_render_context,
    callback: *mut UpdateCallback,
    width: u32,
    height: u32,
    /// Whether mpv accepted `"bgra"`; falls back to `"bgr0"` + opaque alpha.
    bgra_format: bool,
}

impl SwRenderer {
    /// Create the software render context for `mpv`.
    ///
    /// # Safety
    /// The caller must keep `mpv` alive and drop this renderer before `mpv`.
    pub unsafe fn new(
        mpv: &Mpv,
        width: u32,
        height: u32,
        on_update: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let (width, height) = sanitize_dimensions(width, height);
        let mut ctx: *mut mpv_render_context = ptr::null_mut();
        let mut params = [
            render_param(
                mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE,
                MPV_RENDER_API_TYPE_SW.as_ptr() as *mut c_void,
            ),
            render_param(0, ptr::null_mut()),
        ];
        // SAFETY: `mpv.ctx` is a valid mpv handle for the lifetime of `mpv`,
        // params is a properly terminated array valid for the call.
        let err =
            unsafe { mpv_render_context_create(&mut ctx, mpv.ctx.as_ptr(), params.as_mut_ptr()) };
        if err < 0 || ctx.is_null() {
            return Err(format!(
                "failed to create mpv software render context: {}",
                libmpv2_sys::mpv_error_str(err)
            ));
        }

        let callback: *mut UpdateCallback = Box::into_raw(Box::new(Box::new(on_update)));
        unsafe {
            mpv_render_context_set_update_callback(
                ctx,
                Some(sw_update_callback),
                callback as *mut c_void,
            );
        }
        Ok(Self {
            ctx,
            callback,
            width,
            height,
            bgra_format: true,
        })
    }

    pub fn kind(&self) -> &'static str {
        "sw"
    }

    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        let (width, height) = sanitize_dimensions(width, height);
        self.width = width;
        self.height = height;
        Ok(())
    }

    pub fn has_pending(&self) -> bool {
        false
    }

    /// Advance the libmpv render API update state and return its flags.
    pub fn update(&mut self) -> u64 {
        // SAFETY: `ctx` is a live render context until dropped.
        unsafe { libmpv2_sys::mpv_render_context_update(self.ctx) }
    }

    /// Discard any pending frame. The software path publishes synchronously,
    /// so there is never an in-flight readback to drop.
    pub fn discard_pending(&mut self) {}

    /// Render the current mpv frame into a pooled BGRA buffer and publish it.
    pub fn render(
        &mut self,
        frames: &FrameExchange,
        notify: &mut dyn FnMut(u64),
    ) -> Result<(), String> {
        let (width, height) = sanitize_dimensions(self.width, self.height);
        self.width = width;
        self.height = height;
        let stride = width as usize * 4;
        let len = stride * height as usize;
        let mut buffer = frames.acquire_buffer(len);
        let mut bgra = self.bgra_format;

        let err = loop {
            // SAFETY: all pointers in `params` live for the duration of the
            // call and the pixel buffer is writable for `stride * height`.
            let err = unsafe {
                run_sw_render(self.ctx, width, height, stride, bgra, buffer.as_mut_ptr())
            };
            if err >= 0 {
                self.bgra_format = bgra;
                break err;
            }
            // "bgra" is not officially documented for the SW API; if mpv
            // rejects it, retry with the documented "bgr0" format and fill
            // the unused fourth byte with opaque alpha.
            if bgra && err == mpv_error_MPV_ERROR_INVALID_PARAMETER {
                bgra = false;
                continue;
            }
            frames.recycle_buffer(buffer);
            return Err(format!(
                "mpv software render failed: {}",
                libmpv2_sys::mpv_error_str(err)
            ));
        };
        let _ = err;

        // mpv's software renderer leaves the fourth byte (alpha / "0" dummy)
        // undefined for BGRA/BGR0 output; force opaque alpha so the frame can
        // be composited by GPUI without transparency artifacts.
        for pixel in buffer.as_chunks_mut::<4>().0 {
            pixel[3] = 255;
        }
        // SAFETY: context is valid until `Drop`.
        unsafe { mpv_render_context_report_swap(self.ctx) };

        let frame = VideoFrame::new(width, height, stride as u32, buffer, PixelFormat::Bgra8);
        let generation = frames.publish(frame);
        notify(generation);
        Ok(())
    }

    /// No asynchronous readback exists on the software path.
    pub fn flush_pending(
        &mut self,
        _frames: &FrameExchange,
        _notify: &mut dyn FnMut(u64),
    ) -> Result<(), String> {
        Ok(())
    }
}

unsafe fn run_sw_render(
    ctx: *mut mpv_render_context,
    width: u32,
    height: u32,
    stride: usize,
    bgra: bool,
    pixels: *mut u8,
) -> i32 {
    let mut size: [i32; 2] = [width as i32, height as i32];
    let format: &std::ffi::CStr = if bgra { c"bgra" } else { c"bgr0" };
    let mut stride_size: usize = stride;
    let mut params = [
        render_param(
            mpv_render_param_type_MPV_RENDER_PARAM_SW_SIZE,
            size.as_mut_ptr() as *mut c_void,
        ),
        render_param(
            mpv_render_param_type_MPV_RENDER_PARAM_SW_FORMAT,
            format.as_ptr() as *mut c_char as *mut c_void,
        ),
        render_param(
            mpv_render_param_type_MPV_RENDER_PARAM_SW_STRIDE,
            &mut stride_size as *mut usize as *mut c_void,
        ),
        // `MPV_RENDER_PARAM_SW_POINTER` has type `void*`: the pixel pointer is
        // passed directly (not the address of the pointer).
        render_param(
            mpv_render_param_type_MPV_RENDER_PARAM_SW_POINTER,
            pixels as *mut c_void,
        ),
        render_param(0, ptr::null_mut()),
    ];
    // SAFETY: params follow the layout documented in <mpv/render.h>.
    unsafe { mpv_render_context_render(ctx, params.as_mut_ptr()) }
}

impl Drop for SwRenderer {
    fn drop(&mut self) {
        // SAFETY: unregister the callback before freeing the context and the
        // callback allocation. `ctx` is valid until `mpv_render_context_free`.
        unsafe {
            mpv_render_context_set_update_callback(self.ctx, None, ptr::null_mut());
            mpv_render_context_free(self.ctx);
            if !self.callback.is_null() {
                drop(Box::from_raw(self.callback));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    #[test]
    fn sanitize_dimensions_clamps_extreme_sizes() {
        assert_eq!(sanitize_dimensions(0, 1), (2, 2));
        assert_eq!(sanitize_dimensions(320, 180), (320, 180));
        assert_eq!(
            sanitize_dimensions(u32::MAX, MAX_VIEWPORT_DIMENSION + 1),
            (MAX_VIEWPORT_DIMENSION, MAX_VIEWPORT_DIMENSION)
        );
        let (width, height) = sanitize_dimensions(100_000, 100_000);
        assert!(width as i32 > 0 && height as i32 > 0);
        let stride = width as usize * 4;
        let len = stride * height as usize;
        assert_eq!(
            len,
            (MAX_VIEWPORT_DIMENSION * MAX_VIEWPORT_DIMENSION * 4) as usize
        );
        assert!(stride <= u32::MAX as usize);
    }

    #[test]
    fn update_callback_runs_and_catches_panics() {
        let ran = Arc::new(AtomicBool::new(false));
        let ran_clone = ran.clone();
        let callback: UpdateCallback = Box::new(move || {
            ran_clone.store(true, Ordering::SeqCst);
            panic!("callback panic must not unwind across FFI");
        });
        let ptr = Box::into_raw(Box::new(callback)).cast::<c_void>();
        // SAFETY: `ptr` is a valid leaked `UpdateCallback` box for this call.
        let result = std::panic::catch_unwind(|| unsafe { sw_update_callback(ptr) });
        // SAFETY: reclaim the box leaked above.
        unsafe { drop(Box::from_raw(ptr.cast::<UpdateCallback>())) };
        assert!(result.is_ok());
        assert!(ran.load(Ordering::SeqCst));
    }
}
