//! Headless EGL + OpenGL FBO renderer with asynchronous double-buffered PBO
//! readback.
//!
//! A surfaceless EGL context (Mesa `EGL_PLATFORM_SURFACELESS_MESA`, falling
//! back to the default EGL display) is created on the engine thread, so no
//! window-system integration is needed: it behaves identically on Wayland, X11
//! and in headless sessions. libmpv's OpenGL render context renders decoded,
//! scaled, tone-mapped and subtitle-composited frames into an offscreen FBO;
//! BGRA pixels are then read back asynchronously through two pixel-pack
//! buffers (PBOs) into the [`FrameExchange`].

use std::ffi::c_void;
use std::ptr;
use std::sync::{Arc, OnceLock};

use gl::types::{GLbitfield, GLenum, GLint, GLsizei, GLsizeiptr, GLuint};
use khronos_egl as egl;
use libmpv2::Mpv;
use libmpv2::render::{OpenGLInitParams, RenderContext, RenderParam, RenderParamApiType};

use crate::frame::{FrameExchange, PixelFormat, VideoFrame};

/// `EGL_PLATFORM_SURFACELESS_MESA` from `egl_mesa_platform_surfaceless.h`.
const EGL_PLATFORM_SURFACELESS_MESA: egl::Enum = 0x31DD;
/// `GL_MAP_READ_BIT` from `GL_ARB_map_buffer_range` / OpenGL 3.0.
const GL_MAP_READ_BIT: GLbitfield = 0x0001;
const MAX_VIEWPORT_DIMENSION: u32 = 8192;

fn sanitize_dimensions(width: u32, height: u32) -> (u32, u32) {
    (
        width.clamp(2, MAX_VIEWPORT_DIMENSION),
        height.clamp(2, MAX_VIEWPORT_DIMENSION),
    )
}

struct EglCore {
    egl: egl::DynamicInstance<egl::EGL1_5>,
    libgl: OnceLock<Option<libloading::Library>>,
}

impl EglCore {
    /// Resolve a GL function through EGL first, then `libGL` as a fallback
    /// for GL 1.0/1.1 entry points that some EGL implementations do not
    /// return from `eglGetProcAddress`.
    fn proc_address(&self, name: &str) -> *mut c_void {
        if let Some(address) = self.egl.get_proc_address(name) {
            return address as *const () as *mut c_void;
        }
        let libgl = self.libgl.get_or_init(|| unsafe {
            libloading::Library::new("libGL.so.1")
                .or_else(|_| libloading::Library::new("libGL.so"))
                .ok()
        });
        if let Some(library) = libgl {
            // SAFETY: loading a symbol by NUL-terminated name; the library
            // outlives the returned address for the lifetime of the process.
            if let Ok(symbol) = unsafe { library.get::<*const c_void>(name.as_bytes()) } {
                return *symbol as *mut c_void;
            }
        }
        ptr::null_mut()
    }
}

/// Cloneable loader handed to libmpv's `OpenGLInitParams`.
#[derive(Clone)]
pub struct GlProcLoader {
    core: Arc<EglCore>,
}

impl GlProcLoader {
    fn get(&self, name: &str) -> *mut c_void {
        self.core.proc_address(name)
    }
}

fn gl_get_proc_address(ctx: &GlProcLoader, name: &str) -> *mut c_void {
    ctx.get(name)
}

/// Owns the headless EGL display and OpenGL context (kept current on the
/// engine thread for the lifetime of the renderer).
pub struct EglHeadless {
    core: Arc<EglCore>,
    display: egl::Display,
    context: egl::Context,
    surface: Option<egl::Surface>,
}

impl EglHeadless {
    fn new() -> Result<Self, String> {
        // SAFETY: dynamically loading libEGL.so.1; function signatures are
        // trusted from the EGL 1.5 specification.
        let egl = unsafe { egl::DynamicInstance::<egl::EGL1_5>::load_required() }
            .map_err(|err| format!("failed to load libEGL: {err}"))?;
        let core = Arc::new(EglCore {
            egl,
            libgl: OnceLock::new(),
        });

        // Prefer the surfaceless platform (Wayland/X11/headless identical).
        let display = match unsafe {
            core.egl.get_platform_display(
                EGL_PLATFORM_SURFACELESS_MESA,
                egl::DEFAULT_DISPLAY,
                &[egl::ATTRIB_NONE],
            )
        } {
            Ok(display) => display,
            Err(err) => {
                tracing::debug!(
                    ?err,
                    "EGL surfaceless platform unavailable; trying the default display"
                );
                unsafe { core.egl.get_display(egl::DEFAULT_DISPLAY) }
                    .ok_or_else(|| "eglGetDisplay(default) failed".to_string())?
            }
        };

        let (major, minor) = core
            .egl
            .initialize(display)
            .map_err(|err| format!("eglInitialize failed: {err:?}"))?;
        tracing::debug!(major, minor, "EGL display initialized");

        core.egl
            .bind_api(egl::OPENGL_API)
            .map_err(|err| format!("eglBindAPI(OPENGL_API) failed: {err:?}"))?;

        let preferred_config = [
            egl::SURFACE_TYPE,
            egl::PBUFFER_BIT,
            egl::RENDERABLE_TYPE,
            egl::OPENGL_BIT,
            egl::RED_SIZE,
            8,
            egl::GREEN_SIZE,
            8,
            egl::BLUE_SIZE,
            8,
            egl::ALPHA_SIZE,
            8,
            egl::NONE,
        ];
        let config = match core
            .egl
            .choose_first_config(display, &preferred_config)
            .map_err(|err| format!("eglChooseConfig failed: {err:?}"))?
        {
            Some(config) => config,
            None => core
                .egl
                .choose_first_config(display, &[egl::RENDERABLE_TYPE, egl::OPENGL_BIT, egl::NONE])
                .map_err(|err| format!("eglChooseConfig fallback failed: {err:?}"))?
                .ok_or_else(|| "no EGL config with OpenGL support".to_string())?,
        };

        let context_attempts: [&[egl::Int]; 2] = [
            &[
                egl::CONTEXT_MAJOR_VERSION,
                3,
                egl::CONTEXT_MINOR_VERSION,
                3,
                egl::CONTEXT_OPENGL_PROFILE_MASK,
                egl::CONTEXT_OPENGL_CORE_PROFILE_BIT,
                egl::NONE,
            ],
            &[
                egl::CONTEXT_MAJOR_VERSION,
                2,
                egl::CONTEXT_MINOR_VERSION,
                1,
                egl::NONE,
            ],
        ];
        let mut context = None;
        let mut last_error = None;
        for attributes in context_attempts {
            match core.egl.create_context(display, config, None, attributes) {
                Ok(created) => {
                    context = Some(created);
                    break;
                }
                Err(err) => last_error = Some(err),
            }
        }
        let context = context.ok_or_else(|| {
            format!("eglCreateContext failed (OpenGL 3.3 and 2.1): {last_error:?}")
        })?;

        // Surfaceless contexts are supported by EGL_KHR_surfaceless_context on
        // Mesa and NVIDIA; otherwise fall back to a tiny pbuffer.
        let mut surface = None;
        if let Err(err) = core.egl.make_current(display, None, None, Some(context)) {
            tracing::debug!(
                ?err,
                "surfaceless eglMakeCurrent failed; creating a 1x1 pbuffer"
            );
            let pbuffer = match core.egl.create_pbuffer_surface(
                display,
                config,
                &[egl::WIDTH, 1, egl::HEIGHT, 1, egl::NONE],
            ) {
                Ok(pbuffer) => pbuffer,
                Err(err) => {
                    let _ = core.egl.destroy_context(display, context);
                    let _ = core.egl.terminate(display);
                    return Err(format!("eglCreatePbufferSurface failed: {err:?}"));
                }
            };
            if let Err(err) =
                core.egl
                    .make_current(display, Some(pbuffer), Some(pbuffer), Some(context))
            {
                let _ = core.egl.destroy_surface(display, pbuffer);
                let _ = core.egl.destroy_context(display, context);
                let _ = core.egl.terminate(display);
                return Err(format!("eglMakeCurrent(pbuffer) failed: {err:?}"));
            }
            surface = Some(pbuffer);
        }

        let headless = Self {
            core,
            display,
            context,
            surface,
        };
        let loader = headless.loader();
        // The EGL context is current on this thread while GL entry points load.
        gl::load_with(|symbol| loader.get(symbol));
        let version = unsafe { gl_string(gl::VERSION) };
        let renderer = unsafe { gl_string(gl::RENDERER) };
        tracing::debug!(?version, ?renderer, "headless OpenGL context ready");
        if version.is_none() {
            // Drop runs while the context is still current.
            return Err("headless OpenGL context did not expose GL_VERSION".to_string());
        }
        Ok(headless)
    }

    fn loader(&self) -> GlProcLoader {
        GlProcLoader {
            core: self.core.clone(),
        }
    }
}

unsafe fn gl_string(name: GLenum) -> Option<String> {
    // SAFETY: valid GL enum, current context.
    let ptr = unsafe { gl::GetString(name) };
    if ptr.is_null() {
        None
    } else {
        // SAFETY: GL returns a NUL-terminated string.
        Some(
            unsafe { std::ffi::CStr::from_ptr(ptr as *const std::os::raw::c_char) }
                .to_string_lossy()
                .into_owned(),
        )
    }
}

impl Drop for EglHeadless {
    fn drop(&mut self) {
        // All GL objects and the mpv render context are dropped before this
        // type (see `EglRenderer` field order), so the context can go away.
        let _ = self.core.egl.make_current(self.display, None, None, None);
        if let Some(surface) = self.surface {
            let _ = self.core.egl.destroy_surface(self.display, surface);
        }
        let _ = self.core.egl.destroy_context(self.display, self.context);
        let _ = self.core.egl.terminate(self.display);
    }
}

/// Offscreen FBO, color texture and two pixel-pack buffers for readback.
struct GlResources {
    width: u32,
    height: u32,
    fbo: GLuint,
    texture: GLuint,
    pbos: [GLuint; 2],
    byte_len: usize,
}

impl GlResources {
    fn new(width: u32, height: u32) -> Result<Self, String> {
        let byte_len = width as usize * 4 * height as usize;
        let mut fbo: GLuint = 0;
        let mut texture: GLuint = 0;
        let mut pbos: [GLuint; 2] = [0, 0];
        // SAFETY: OpenGL calls on the current engine-thread context.
        unsafe {
            gl::GenFramebuffers(1, &mut fbo);
            gl::GenTextures(1, &mut texture);
            gl::BindTexture(gl::TEXTURE_2D, texture);
            gl::TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MIN_FILTER, gl::LINEAR as GLint);
            gl::TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MAG_FILTER, gl::LINEAR as GLint);
            gl::TexParameteri(
                gl::TEXTURE_2D,
                gl::TEXTURE_WRAP_S,
                gl::CLAMP_TO_EDGE as GLint,
            );
            gl::TexParameteri(
                gl::TEXTURE_2D,
                gl::TEXTURE_WRAP_T,
                gl::CLAMP_TO_EDGE as GLint,
            );
            gl::TexImage2D(
                gl::TEXTURE_2D,
                0,
                gl::RGBA8 as GLint,
                width as GLsizei,
                height as GLsizei,
                0,
                gl::RGBA,
                gl::UNSIGNED_BYTE,
                ptr::null(),
            );
            gl::BindFramebuffer(gl::FRAMEBUFFER, fbo);
            gl::FramebufferTexture2D(
                gl::FRAMEBUFFER,
                gl::COLOR_ATTACHMENT0,
                gl::TEXTURE_2D,
                texture,
                0,
            );
            let status = gl::CheckFramebufferStatus(gl::FRAMEBUFFER);
            if status != gl::FRAMEBUFFER_COMPLETE {
                gl::BindFramebuffer(gl::FRAMEBUFFER, 0);
                gl::DeleteFramebuffers(1, &fbo);
                gl::DeleteTextures(1, &texture);
                return Err(format!(
                    "offscreen framebuffer incomplete (status 0x{status:x})"
                ));
            }
            gl::GenBuffers(2, pbos.as_mut_ptr());
            for pbo in pbos {
                gl::BindBuffer(gl::PIXEL_PACK_BUFFER, pbo);
                gl::BufferData(
                    gl::PIXEL_PACK_BUFFER,
                    byte_len as GLsizeiptr,
                    ptr::null(),
                    gl::STREAM_READ,
                );
            }
            gl::BindBuffer(gl::PIXEL_PACK_BUFFER, 0);
            gl::BindFramebuffer(gl::FRAMEBUFFER, 0);
            gl::PixelStorei(gl::PACK_ALIGNMENT, 1);
        }
        tracing::debug!(width, height, "allocated offscreen FBO and double PBOs");
        Ok(Self {
            width,
            height,
            fbo,
            texture,
            pbos,
            byte_len,
        })
    }
}

impl Drop for GlResources {
    fn drop(&mut self) {
        // SAFETY: context is current on this thread; objects belong to it.
        unsafe {
            gl::BindBuffer(gl::PIXEL_PACK_BUFFER, 0);
            gl::BindFramebuffer(gl::FRAMEBUFFER, 0);
            gl::DeleteBuffers(2, self.pbos.as_ptr());
            gl::DeleteFramebuffers(1, &self.fbo);
            gl::DeleteTextures(1, &self.texture);
        }
    }
}

/// State of an in-flight asynchronous readback.
struct PendingFrame {
    pbo_index: usize,
    width: u32,
    height: u32,
}

/// Headless EGL/OpenGL renderer for libmpv.
pub struct EglRenderer<'a> {
    // Field order is significant for Drop: GL objects first, then the mpv
    // render context (needs the GL context current), then EGL itself.
    resources: Option<GlResources>,
    render_ctx: RenderContext<'a>,
    gl_ctx: EglHeadless,
    width: u32,
    height: u32,
    next_pbo: usize,
    pending: Option<PendingFrame>,
}

impl<'a> EglRenderer<'a> {
    /// Create the headless context, FBO/PBO resources and libmpv's OpenGL
    /// render context. `on_update` is invoked from mpv whenever a new frame
    /// or a redraw is needed (must not call mpv APIs).
    pub fn new(
        mpv: &'a Mpv,
        width: u32,
        height: u32,
        on_update: impl Fn() + Send + 'static,
    ) -> Result<Self, String> {
        let (width, height) = sanitize_dimensions(width, height);
        let gl_ctx = EglHeadless::new()?;
        let resources = GlResources::new(width, height)?;
        let loader = gl_ctx.loader();
        let mut render_ctx = mpv
            .create_render_context(vec![
                RenderParam::ApiType(RenderParamApiType::OpenGl),
                RenderParam::InitParams(OpenGLInitParams {
                    get_proc_address: gl_get_proc_address,
                    ctx: loader,
                }),
            ])
            .map_err(|err| format!("failed to create mpv OpenGL render context: {err}"))?;
        render_ctx.set_update_callback(on_update);
        Ok(Self {
            resources: Some(resources),
            render_ctx,
            gl_ctx,
            width,
            height,
            next_pbo: 0,
            pending: None,
        })
    }

    pub fn kind(&self) -> &'static str {
        "egl-pbo"
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// Resize the offscreen target, recreating the FBO texture and PBOs.
    /// Any in-flight readback for the old size is discarded.
    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        let (width, height) = sanitize_dimensions(width, height);
        if width == self.width && height == self.height && self.resources.is_some() {
            return Ok(());
        }
        let resources = GlResources::new(width, height)?;
        self.resources = Some(resources);
        self.width = width;
        self.height = height;
        if self.pending.take().is_some() {
            // Complete the swap for the discarded in-flight frame so mpv does
            // not stall waiting for the previous readback to be acknowledged.
            self.render_ctx.report_swap();
        }
        self.next_pbo = 0;
        let _ = &self.gl_ctx;
        Ok(())
    }

    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// Publish the frame whose asynchronous readback was previously issued.
    pub fn flush_pending(
        &mut self,
        frames: &FrameExchange,
        notify: &mut dyn FnMut(u64),
    ) -> Result<(), String> {
        let Some(pending) = self.pending.take() else {
            return Ok(());
        };
        let Some(resources) = self.resources.as_ref() else {
            self.render_ctx.report_swap();
            return Ok(());
        };
        if pending.width != resources.width || pending.height != resources.height {
            // Target was resized while this readback was in flight.
            self.render_ctx.report_swap();
            return Ok(());
        }
        let byte_len = resources.byte_len;
        // SAFETY: PBO `pending.pbo_index` has `byte_len` bytes allocated and
        // holds the completed glReadPixels result.
        let pixels = unsafe {
            gl::BindBuffer(gl::PIXEL_PACK_BUFFER, resources.pbos[pending.pbo_index]);
            let mapped = gl::MapBufferRange(
                gl::PIXEL_PACK_BUFFER,
                0,
                byte_len as GLsizeiptr,
                GL_MAP_READ_BIT,
            );
            if mapped.is_null() {
                gl::BindBuffer(gl::PIXEL_PACK_BUFFER, 0);
                return Err("glMapBufferRange returned null during PBO readback".to_string());
            }
            let mut pixels = frames.acquire_buffer(byte_len);
            ptr::copy_nonoverlapping(mapped as *const u8, pixels.as_mut_ptr(), byte_len);
            gl::UnmapBuffer(gl::PIXEL_PACK_BUFFER);
            gl::BindBuffer(gl::PIXEL_PACK_BUFFER, 0);
            pixels
        };
        self.render_ctx.report_swap();
        let frame = VideoFrame::new(
            pending.width,
            pending.height,
            pending.width * 4,
            pixels,
            PixelFormat::Bgra8,
        );
        let generation = frames.publish(frame);
        notify(generation);
        Ok(())
    }

    /// Render mpv's current frame into the FBO and start an asynchronous
    /// readback into the next PBO. The previously in-flight readback (if any)
    /// is published first. Call [`Self::flush_pending`] afterwards to publish
    /// the frame just rendered once its DMA transfer completes.
    pub fn render(
        &mut self,
        frames: &FrameExchange,
        notify: &mut dyn FnMut(u64),
    ) -> Result<(), String> {
        // Publish the previous frame first so the GPU transfer completes
        // while we render the next one, and so we never overwrite a PBO that
        // is still in flight.
        self.flush_pending(frames, notify)?;
        let Some(resources) = self.resources.as_ref() else {
            return Ok(());
        };
        let width = resources.width;
        let height = resources.height;
        let fbo = resources.fbo;
        let pbo = resources.pbos[self.next_pbo];

        // Render the video frame (with subtitles/OSD/scaling applied by mpv)
        // into the offscreen FBO. With `flip=false`, mpv's OpenGL renderer
        // draws the frame so that glReadPixels from the framebuffer origin
        // yields rows in top-down order (verified on Mesa/NVIDIA: subtitles
        // would otherwise appear vertically mirrored in the canvas).
        {
            // SAFETY: FBO id and dimensions belong to the current context.
            unsafe {
                gl::BindFramebuffer(gl::FRAMEBUFFER, fbo);
                gl::Viewport(0, 0, width as GLint, height as GLint);
            }
            self.render_ctx
                .render::<GlProcLoader>(fbo as i32, width as i32, height as i32, false)
                .map_err(|err| format!("mpv OpenGL render failed: {err}"))?;
        }

        let current_pbo = self.next_pbo;
        self.next_pbo = 1 - self.next_pbo;

        // SAFETY: `pbo` is one of our two sized PBOs; `fbo` contains the
        // freshly rendered frame. Bind both as READ_FRAMEBUFFER and
        // PIXEL_PACK_BUFFER so the DMA copy runs asynchronously.
        unsafe {
            // Clear any stale error so we only observe errors from this block.
            while gl::GetError() != gl::NO_ERROR {}
            gl::BindFramebuffer(gl::READ_FRAMEBUFFER, fbo);
            gl::ReadBuffer(gl::COLOR_ATTACHMENT0);
            gl::BindBuffer(gl::PIXEL_PACK_BUFFER, pbo);
            gl::ReadPixels(
                0,
                0,
                width as GLsizei,
                height as GLsizei,
                gl::BGRA,
                gl::UNSIGNED_BYTE,
                ptr::null_mut(),
            );
            let error = gl::GetError();
            gl::BindBuffer(gl::PIXEL_PACK_BUFFER, 0);
            gl::BindFramebuffer(gl::READ_FRAMEBUFFER, 0);
            if error != gl::NO_ERROR {
                return Err(format!(
                    "glReadPixels into PBO failed (GL error 0x{error:x})"
                ));
            }
        }

        self.pending = Some(PendingFrame {
            pbo_index: current_pbo,
            width,
            height,
        });
        Ok(())
    }
}
