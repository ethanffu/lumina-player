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

use std::ffi::{CStr, c_void};
use std::marker::PhantomData;
use std::os::raw::{c_char, c_int};
use std::ptr;
use std::sync::{Arc, Mutex, OnceLock};

use gl::types::{GLbitfield, GLenum, GLint, GLsizei, GLsizeiptr, GLuint};
use khronos_egl as egl;
use libmpv2::Mpv;
use libmpv2_sys as sys;

use crate::frame::{FrameExchange, PixelFormat, VideoFrame};

type UpdateCallback = Box<dyn Fn() + Send + Sync + 'static>;

fn render_param(type_: sys::mpv_render_param_type, data: *mut c_void) -> sys::mpv_render_param {
    sys::mpv_render_param { type_, data }
}

unsafe extern "C" fn egl_update_callback(ctx: *mut c_void) {
    if ctx.is_null() {
        return;
    }
    // SAFETY: `ctx` is the `UpdateCallback` box leaked in `EglRenderer::new`,
    // which stays alive until after the callback is unregistered in `Drop`.
    let callback = unsafe { &*(ctx as *const UpdateCallback) };
    // Never allow a Rust panic to unwind across the FFI boundary into libmpv.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(callback));
}

unsafe extern "C" fn gl_get_proc_address(ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    if ctx.is_null() || name.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: `ctx` points to the boxed `GlProcLoader` stored in `EglRenderer`,
    // which outlives the render context; `name` is a NUL-terminated GL symbol.
    let loader = unsafe { &*(ctx as *const GlProcLoader) };
    let Ok(name) = (unsafe { CStr::from_ptr(name) }).to_str() else {
        return ptr::null_mut();
    };
    loader.get(name)
}

/// `EGL_PLATFORM_SURFACELESS_MESA` from `egl_mesa_platform_surfaceless.h`.
const EGL_PLATFORM_SURFACELESS_MESA: egl::Enum = 0x31DD;
/// `GL_MAP_READ_BIT` from `GL_ARB_map_buffer_range` / OpenGL 3.0.
const GL_MAP_READ_BIT: GLbitfield = 0x0001;
const MAX_VIEWPORT_DIMENSION: u32 = 8192;
/// The `gl` crate stores loaded entry points in process-global statics.
static GL_LOAD_LOCK: Mutex<()> = Mutex::new(());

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

/// Cloneable loader handed to libmpv's OpenGL render initializer.
#[derive(Clone)]
pub struct GlProcLoader {
    core: Arc<EglCore>,
}

impl GlProcLoader {
    fn get(&self, name: &str) -> *mut c_void {
        self.core.proc_address(name)
    }
}

fn first_missing_gl_symbol() -> Option<&'static str> {
    macro_rules! check {
        ($symbol:ident) => {
            if !gl::$symbol::is_loaded() {
                return Some(stringify!($symbol));
            }
        };
    }
    check!(GetString);
    check!(GenFramebuffers);
    check!(BindFramebuffer);
    check!(DeleteFramebuffers);
    check!(FramebufferTexture2D);
    check!(CheckFramebufferStatus);
    check!(ReadBuffer);
    check!(GenTextures);
    check!(BindTexture);
    check!(TexParameteri);
    check!(TexImage2D);
    check!(DeleteTextures);
    check!(GenBuffers);
    check!(BindBuffer);
    check!(BufferData);
    check!(DeleteBuffers);
    check!(MapBufferRange);
    check!(UnmapBuffer);
    check!(PixelStorei);
    check!(Viewport);
    check!(GetError);
    check!(ReadPixels);
    None
}

/// Owns the headless EGL display and OpenGL context (kept current on the
/// engine thread for the lifetime of the renderer).
pub struct EglHeadless {
    core: Arc<EglCore>,
    display: egl::Display,
    context: egl::Context,
    surface: Option<egl::Surface>,
    renderer: String,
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

        let (context, surface) = match initialize_egl_objects(&core, display) {
            Ok(objects) => objects,
            Err(err) => {
                let _ = core.egl.terminate(display);
                return Err(err);
            }
        };

        let mut headless = Self {
            core,
            display,
            context,
            surface,
            renderer: String::new(),
        };
        let loader = headless.loader();
        // Serialize loading of the process-global GL function table so
        // concurrent backend creation cannot race on it.
        let _gl_load_guard = GL_LOAD_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // The EGL context is current on this thread while GL entry points load.
        gl::load_with(|symbol| loader.get(symbol));
        if let Some(missing) = first_missing_gl_symbol() {
            // Drop runs while the context is still current.
            return Err(format!(
                "headless OpenGL context is missing required symbol {missing}"
            ));
        }
        let version = unsafe { gl_string(gl::VERSION) };
        let renderer = unsafe { gl_string(gl::RENDERER) };
        tracing::debug!(?version, ?renderer, "headless OpenGL context ready");
        if version.is_none() {
            // Drop runs while the context is still current.
            return Err("headless OpenGL context did not expose GL_VERSION".to_string());
        }
        headless.renderer = renderer.unwrap_or_default();
        Ok(headless)
    }

    /// GL_RENDERER string reported by the current headless context.
    pub fn renderer(&self) -> &str {
        &self.renderer
    }

    fn loader(&self) -> GlProcLoader {
        GlProcLoader {
            core: self.core.clone(),
        }
    }
}

fn initialize_egl_objects(
    core: &EglCore,
    display: egl::Display,
) -> Result<(egl::Context, Option<egl::Surface>), String> {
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
    let context = context
        .ok_or_else(|| format!("eglCreateContext failed (OpenGL 3.3 and 2.1): {last_error:?}"))?;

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
                return Err(format!("eglCreatePbufferSurface failed: {err:?}"));
            }
        };
        if let Err(err) =
            core.egl
                .make_current(display, Some(pbuffer), Some(pbuffer), Some(context))
        {
            let _ = core.egl.destroy_surface(display, pbuffer);
            let _ = core.egl.destroy_context(display, context);
            return Err(format!("eglMakeCurrent(pbuffer) failed: {err:?}"));
        }
        surface = Some(pbuffer);
    }
    Ok((context, surface))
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
    ctx: *mut sys::mpv_render_context,
    callback: *mut UpdateCallback,
    _loader: Box<GlProcLoader>,
    _marker: PhantomData<&'a Mpv>,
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
        on_update: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let (width, height) = sanitize_dimensions(width, height);
        let gl_ctx = EglHeadless::new()?;
        // Mesa software rasterizers (llvmpipe/softpipe/swrast) can intermittently
        // render completely black frames through mpv 0.37's default RGBA16F
        // intermediate OpenGL FBO pipeline. Use an 8-bit intermediate format
        // when running on a software GL renderer; hardware drivers keep the
        // default high-precision FBO format.
        let gl_renderer = gl_ctx.renderer().to_ascii_lowercase();
        if gl_renderer.contains("llvmpipe")
            || gl_renderer.contains("softpipe")
            || gl_renderer.contains("swrast")
        {
            if let Err(err) = mpv.set_property("fbo-format", "rgba8") {
                tracing::warn!(
                    %err,
                    renderer = gl_ctx.renderer(),
                    "failed to set fbo-format=rgba8 for software OpenGL renderer"
                );
            } else {
                tracing::debug!(
                    renderer = gl_ctx.renderer(),
                    "using rgba8 intermediate FBO for software OpenGL renderer"
                );
            }
        }
        let resources = GlResources::new(width, height)?;
        let loader = Box::new(gl_ctx.loader());
        let mut init_params = sys::mpv_opengl_init_params {
            get_proc_address: Some(gl_get_proc_address),
            get_proc_address_ctx: (&*loader as *const GlProcLoader) as *mut GlProcLoader
                as *mut c_void,
        };
        let mut params = [
            render_param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE,
                sys::MPV_RENDER_API_TYPE_OPENGL.as_ptr() as *mut c_void,
            ),
            render_param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
                (&mut init_params as *mut sys::mpv_opengl_init_params).cast::<c_void>(),
            ),
            render_param(0, ptr::null_mut()),
        ];
        let mut ctx: *mut sys::mpv_render_context = ptr::null_mut();
        // SAFETY: valid mpv handle; `params` is terminated and its pointed-to
        // structures stay alive for the duration of the call.
        let err = unsafe {
            sys::mpv_render_context_create(&mut ctx, mpv.ctx.as_ptr(), params.as_mut_ptr())
        };
        if err < 0 || ctx.is_null() {
            return Err(format!(
                "failed to create mpv OpenGL render context: {}",
                sys::mpv_error_str(err)
            ));
        }
        let callback_box: UpdateCallback = Box::new(on_update);
        let callback: *mut UpdateCallback = Box::into_raw(Box::new(callback_box));
        // SAFETY: `ctx` is a valid render context; callback stays alive until
        // after it is unregistered in `Drop`.
        unsafe {
            sys::mpv_render_context_set_update_callback(
                ctx,
                Some(egl_update_callback),
                callback.cast::<c_void>(),
            );
        }
        Ok(Self {
            resources: Some(resources),
            ctx,
            callback,
            _loader: loader,
            _marker: PhantomData,
            gl_ctx,
            width,
            height,
            next_pbo: 0,
            pending: None,
        })
    }

    fn report_swap(&self) {
        if !self.ctx.is_null() {
            // SAFETY: `ctx` is a live render context until dropped.
            unsafe { sys::mpv_render_context_report_swap(self.ctx) };
        }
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
            self.report_swap();
        }
        self.next_pbo = 0;
        let _ = &self.gl_ctx;
        Ok(())
    }

    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// Advance the libmpv render API update state and return its flags.
    pub fn update(&mut self) -> u64 {
        if self.ctx.is_null() {
            return 0;
        }
        // SAFETY: `ctx` is a live render context until dropped, and this is
        // called on the engine thread with the GL context current.
        unsafe { sys::mpv_render_context_update(self.ctx) }
    }

    /// Discard an in-flight PBO readback without publishing it. Used when a
    /// `Load`/`Stop` clears the frame exchange so a frame from the previous
    /// file cannot surface after the transition. The swap is still reported
    /// so mpv does not stall waiting for the readback acknowledgement.
    pub fn discard_pending(&mut self) {
        if self.pending.take().is_some() {
            self.report_swap();
        }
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
            self.report_swap();
            return Ok(());
        };
        if pending.width != resources.width || pending.height != resources.height {
            // Target was resized while this readback was in flight.
            self.report_swap();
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
                self.report_swap();
                return Err("glMapBufferRange returned null during PBO readback".to_string());
            }
            // SAFETY: the completed PBO mapping exposes `byte_len` initialized
            // BGRA bytes; the slice is copied before the mapping is released.
            let mapped_bytes = std::slice::from_raw_parts(mapped.cast::<u8>(), byte_len);
            let pixels = frames.acquire_buffer_from_slice(mapped_bytes);
            gl::UnmapBuffer(gl::PIXEL_PACK_BUFFER);
            gl::BindBuffer(gl::PIXEL_PACK_BUFFER, 0);
            pixels
        };
        self.report_swap();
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
            let mut fbo_param = sys::mpv_opengl_fbo {
                fbo: fbo as c_int,
                w: width as c_int,
                h: height as c_int,
                internal_format: gl::RGBA8 as c_int,
            };
            let mut flip_y: c_int = 0;
            let mut params = [
                render_param(
                    sys::mpv_render_param_type_MPV_RENDER_PARAM_OPENGL_FBO,
                    (&mut fbo_param as *mut sys::mpv_opengl_fbo).cast::<c_void>(),
                ),
                render_param(
                    sys::mpv_render_param_type_MPV_RENDER_PARAM_FLIP_Y,
                    (&mut flip_y as *mut c_int).cast::<c_void>(),
                ),
                render_param(0, ptr::null_mut()),
            ];
            // SAFETY: `self.ctx` is valid, `params` is terminated and all
            // pointed-to values live for the duration of the call.
            let err = unsafe { sys::mpv_render_context_render(self.ctx, params.as_mut_ptr()) };
            if err < 0 {
                return Err(format!(
                    "mpv OpenGL render failed: {}",
                    sys::mpv_error_str(err)
                ));
            }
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
                self.report_swap();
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

impl Drop for EglRenderer<'_> {
    fn drop(&mut self) {
        // Preserve the required teardown order: GL objects while the context
        // is current, unregister the mpv update callback, free the mpv render
        // context, then release the callback allocation. `gl_ctx` is the last
        // field and drops afterwards, destroying EGL.
        self.resources = None;
        unsafe {
            if !self.ctx.is_null() {
                sys::mpv_render_context_set_update_callback(self.ctx, None, ptr::null_mut());
                sys::mpv_render_context_free(self.ctx);
                self.ctx = ptr::null_mut();
            }
            if !self.callback.is_null() {
                drop(Box::from_raw(self.callback));
                self.callback = ptr::null_mut();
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
    fn sanitize_dimensions_clamps_to_renderable_bounds() {
        assert_eq!(sanitize_dimensions(0, 1), (2, 2));
        assert_eq!(sanitize_dimensions(640, 360), (640, 360));
        assert_eq!(
            sanitize_dimensions(MAX_VIEWPORT_DIMENSION + 10, MAX_VIEWPORT_DIMENSION + 10),
            (MAX_VIEWPORT_DIMENSION, MAX_VIEWPORT_DIMENSION)
        );
    }

    #[test]
    fn update_callback_catches_panics() {
        let ran = Arc::new(AtomicBool::new(false));
        let ran_clone = ran.clone();
        let callback: UpdateCallback = Box::new(move || {
            ran_clone.store(true, Ordering::SeqCst);
            panic!("callback panic must not unwind across FFI");
        });
        let ptr = Box::into_raw(Box::new(callback)).cast::<c_void>();
        // SAFETY: `ptr` is a valid leaked `UpdateCallback` box for this call.
        let result = std::panic::catch_unwind(|| unsafe { egl_update_callback(ptr) });
        // SAFETY: reclaim the box leaked above.
        unsafe { drop(Box::from_raw(ptr.cast::<UpdateCallback>())) };
        assert!(result.is_ok());
        assert!(ran.load(Ordering::SeqCst));
    }
}
