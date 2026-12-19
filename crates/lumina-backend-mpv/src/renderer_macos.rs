//! macOS VideoToolbox-copy + IOSurface/Metal EDR renderer (Tiller-owned).
//!
//! The renderer keeps the existing `libmpv` render API architecture used by
//! [`crate::renderer_sw`] and [`crate::renderer_egl`]:
//!
//! * libmpv owns decoding. `hwdec=videotoolbox-copy` keeps 10-bit P010 frames
//!   available to the renderer and `hwdec=auto-safe` / `HwDecMode::VideoToolbox`
//!   stay valid baseline/fallback modes. When the negotiated plan selects the
//!   10-bit path (and the user did not force `hwdec=no`), the renderer sets
//!   `hwdec=videotoolbox-copy` and restores the configured value for SDR
//!   fallback.
//! * Frames are rendered by libmpv's OpenGL render API (`MPV_RENDER_API_TYPE_OPENGL`)
//!   into an offscreen FBO whose texture is backed by an IOSurface
//!   (`CGLTexImageIOSurface2D`). SDR uses a `32BGRA` IOSurface / `BGRA8Unorm`
//!   layer; HDR10/HLG uses a `64RGBAHalf` IOSurface / `RGBA16Float` layer so
//!   the output carries the 10-bit/HDR range negotiated by
//!   [`lumina_platform::macos::render_policy`].
//! * The same IOSurface is wrapped directly as an `MTLTexture`
//!   (`newTextureWithDescriptor:iosurface:plane:`) and, once an external
//!   `CAMetalLayer` is attached, blitted to its drawable configured with
//!   `wantsExtendedDynamicRangeContent`, the ITU-R BT.2100 PQ/HLG colorspace and
//!   `CAEDRMetadata` HDR10/HLG metadata. `attach_presentation_layer` binds the
//!   UI layer; detaching clears the external pointer and restores the owned
//!   offscreen internal layer. Until a layer is attached, the renderer keeps
//!   the negotiated output SDR/tone-mapped and only creates/configures the
//!   internal layer/texture (the blit/present handoff is not exercised).
//! * Each rendered frame is also read back as BGRA8 into [`FrameExchange`] so
//!   the current GPUI canvas keeps receiving `VideoFrame::Bgra8` frames while
//!   the HDR/Metal presentation path is integrated. EDR passthrough is enabled
//!   only while an external presentation layer is attached, so the default
//!   readback-only path stays SDR/tone-mapped and never clipped HDR data. Once
//!   an external layer is attached, that layer is the EDR presentation target
//!   while the BGRA8 readback remains a compatibility feed (it is not a
//!   PQ/HLG-to-sRGB conversion). No extra `drop_image`-style GPU image is
//!   published to the UI.
//!
//! # Honest verification status
//!
//! This file is implemented for macOS and type-checked against the Apple target
//! on a non-Mac host, but **real runtime behavior is UNVERIFIED** without Mac
//! hardware: actual `videotoolbox-copy` 10-bit decode, P010->OpenGL->IOSurface
//! rendering, Metal EDR presentation, `CAMetalLayer` PQ/HLG metadata, display
//! headroom and performance. Setup failures in `MacRenderer::new` return the
//! mapped policy error string so `engine/mod.rs` can fall back to the shared
//! `SwRenderer`; post-setup EDR/layer failures downgrade to SDR (or enter a
//! fatal state that stops repeated per-frame errors); frame render failures
//! return a clean message and are reported as frame errors.

use std::ffi::{CStr, c_void};
use std::os::raw::{c_char, c_int, c_uint};
use std::ptr;

use libmpv2::Mpv;
use libmpv2_sys as sys;
use lumina_core::ToneMappingMode;
use lumina_platform::macos::render_policy::{
    CV_PIXEL_FORMAT_64_RGBA_HALF, DisplayCapabilities, ENV_HDR_PREFERENCE, EdrMetadataMode,
    HdrNegotiation, HdrNegotiationInput, HdrPreference, MacRenderCapabilityReport,
    MetalPixelFormat, OutputColorSpace, PixelFormatPlan, PresentationLayerState, RenderErrorCode,
    RenderFallback, RendererImplementation, RendererRuntimeState, SourceColorInfo,
    hdr_preference_from_env_value, map_mpv_render_status, map_render_error, negotiate_hdr,
    runtime_capability_report, sanitize_dimensions, tone_mapping_from_mpv_value,
};

use crate::frame::{FrameExchange, PixelFormat, VideoFrame};

type UpdateCallback = Box<dyn Fn() + Send + Sync + 'static>;

/// CGL attribute/format constants (OpenGL.framework `<OpenGL/CGLTypes.h>`).
const CGL_PFA_OPENGL_PROFILE: u32 = 99;
const CGL_OPENGL_3_2_CORE: u32 = 0x3200;
const CGL_PFA_ACCELERATED: u32 = 73;
const CGL_PFA_COLOR_SIZE: u32 = 8;
const CGL_PFA_ALPHA_SIZE: u32 = 11;
const CGL_PFA_ALLOW_OFFLINE_RENDERERS: u32 = 96;
const CGL_ATTRIBS: [u32; 9] = [
    CGL_PFA_OPENGL_PROFILE,
    CGL_OPENGL_3_2_CORE,
    CGL_PFA_ACCELERATED,
    CGL_PFA_COLOR_SIZE,
    24,
    CGL_PFA_ALPHA_SIZE,
    8,
    CGL_PFA_ALLOW_OFFLINE_RENDERERS,
    0,
];

/// OpenGL constants from `<OpenGL/gl3.h>`.
const GL_TEXTURE_2D: u32 = 0x0DE1;
const GL_RGBA: u32 = 0x1908;
const GL_BGRA: u32 = 0x80E1;
const GL_RGBA8: u32 = 0x8058;
const GL_RGBA16F: u32 = 0x881A;
const GL_HALF_FLOAT: u32 = 0x140B;
const GL_UNSIGNED_BYTE: u32 = 0x1401;
const GL_UNSIGNED_INT_8_8_8_8_REV: u32 = 0x8367;
const GL_TEXTURE_MIN_FILTER: u32 = 0x2801;
const GL_TEXTURE_MAG_FILTER: u32 = 0x2800;
const GL_LINEAR: u32 = 0x2601;
const GL_FRAMEBUFFER: u32 = 0x8D40;
const GL_COLOR_ATTACHMENT0: u32 = 0x8CE0;
const GL_FRAMEBUFFER_COMPLETE: u32 = 0x8CD5;
const GL_NO_ERROR: u32 = 0;
const GL_PACK_ALIGNMENT: u32 = 0x0D05;

/// `kCFNumberSInt32Type` from CoreFoundation.
const CF_NUMBER_SINT32_TYPE: c_int = 3;

type GLenum = c_uint;
type GLuint = c_uint;
type GLint = c_int;
type GLsizei = c_int;

#[repr(C)]
struct Opaque {
    _private: [u8; 0],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGSize {
    width: f64,
    height: f64,
}

#[link(name = "objc", kind = "dylib")]
unsafe extern "C" {
    fn objc_msgSend();
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *mut c_void;
    fn objc_release(obj: *mut c_void);
    fn objc_retain(obj: *mut c_void) -> *mut c_void;
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

#[link(name = "Metal", kind = "framework")]
unsafe extern "C" {
    fn MTLCreateSystemDefaultDevice() -> *mut c_void;
}

#[link(name = "QuartzCore", kind = "framework")]
unsafe extern "C" {
    // Force the QuartzCore framework link so CAMetalLayer/CAEDRMetadata are
    // registered with the Objective-C runtime before objc_getClass lookups.
    #[allow(dead_code)]
    fn CACurrentMediaTime() -> f64;
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    // Force the AppKit framework link so NSScreen is registered before the
    // runtime class lookup used by the display EDR probe.
    #[allow(dead_code)]
    fn NSApplicationLoad() -> bool;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: *const c_void);
    fn CFDictionaryCreateMutable(
        allocator: *const c_void,
        capacity: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> *mut c_void;
    fn CFDictionarySetValue(dict: *mut c_void, key: *const c_void, value: *const c_void);
    fn CFNumberCreate(
        allocator: *const c_void,
        number_type: c_int,
        value_ptr: *const c_void,
    ) -> *mut c_void;
    static kCFTypeDictionaryKeyCallBacks: Opaque;
    static kCFTypeDictionaryValueCallBacks: Opaque;
}

#[link(name = "IOSurface", kind = "framework")]
unsafe extern "C" {
    fn IOSurfaceCreate(properties: *const c_void) -> *mut c_void;
    static kIOSurfaceWidth: *const c_void;
    static kIOSurfaceHeight: *const c_void;
    static kIOSurfaceBytesPerElement: *const c_void;
    static kIOSurfacePixelFormat: *const c_void;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGColorSpaceCreateWithName(name: *const c_void) -> *mut c_void;
    fn CGColorSpaceRelease(space: *mut c_void);
    static kCGColorSpaceSRGB: *const c_void;
    static kCGColorSpaceITUR_2100_PQ: *const c_void;
    static kCGColorSpaceITUR_2100_HLG: *const c_void;
}

#[link(name = "OpenGL", kind = "framework")]
unsafe extern "C" {
    fn CGLChoosePixelFormat(attribs: *const u32, pix: *mut *mut c_void, npix: *mut c_int) -> c_int;
    fn CGLCreateContext(pix: *mut c_void, share: *mut c_void, ctx: *mut *mut c_void) -> c_int;
    fn CGLDestroyPixelFormat(pix: *mut c_void) -> c_int;
    fn CGLDestroyContext(ctx: *mut c_void) -> c_int;
    fn CGLSetCurrentContext(ctx: *mut c_void) -> c_int;
    fn CGLTexImageIOSurface2D(
        ctx: *mut c_void,
        target: GLenum,
        internal_format: GLenum,
        width: GLsizei,
        height: GLsizei,
        format: GLenum,
        ty: GLenum,
        io_surface: *mut c_void,
        plane: GLuint,
    ) -> c_int;
    fn glGenFramebuffers(n: GLsizei, framebuffers: *mut GLuint);
    fn glBindFramebuffer(target: GLenum, framebuffer: GLuint);
    fn glDeleteFramebuffers(n: GLsizei, framebuffers: *const GLuint);
    fn glGenTextures(n: GLsizei, textures: *mut GLuint);
    fn glBindTexture(target: GLenum, texture: GLuint);
    fn glDeleteTextures(n: GLsizei, textures: *const GLuint);
    fn glTexParameteri(target: GLenum, pname: GLenum, param: GLint);
    fn glFramebufferTexture2D(
        target: GLenum,
        attachment: GLenum,
        textarget: GLenum,
        texture: GLuint,
        level: GLint,
    );
    fn glCheckFramebufferStatus(target: GLenum) -> GLenum;
    fn glViewport(x: GLint, y: GLint, width: GLsizei, height: GLsizei);
    fn glReadBuffer(mode: GLenum);
    fn glReadPixels(
        x: GLint,
        y: GLint,
        width: GLsizei,
        height: GLsizei,
        format: GLenum,
        ty: GLenum,
        pixels: *mut c_void,
    );
    fn glFinish();
    fn glGetError() -> GLenum;
    fn glPixelStorei(pname: GLenum, param: GLint);
}

unsafe extern "C" {
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

// ---------------------------------------------------------------------------
// Objective-C runtime helpers (no external objc2 dependency in this crate)
// ---------------------------------------------------------------------------

struct AutoreleasePool {
    pool: *mut c_void,
}

impl AutoreleasePool {
    fn new() -> Self {
        // SAFETY: balanced by `Drop`; safe to create on any thread.
        let pool = unsafe { objc_autoreleasePoolPush() };
        Self { pool }
    }
}

impl Drop for AutoreleasePool {
    fn drop(&mut self) {
        if !self.pool.is_null() {
            // SAFETY: matches the `objc_autoreleasePoolPush` in `new`.
            unsafe { objc_autoreleasePoolPop(self.pool) };
        }
    }
}

unsafe fn class(name: &CStr) -> *mut c_void {
    // SAFETY: `name` is a NUL-terminated C string.
    unsafe { objc_getClass(name.as_ptr()) }
}

unsafe fn selector(name: &CStr) -> *mut c_void {
    // SAFETY: `name` is a NUL-terminated C string.
    unsafe { sel_registerName(name.as_ptr()) }
}

unsafe fn msg_send_id(obj: *mut c_void, sel: &CStr) -> *mut c_void {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
        unsafe { std::mem::transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, selector(sel)) }
}

unsafe fn msg_send_id_3f32(obj: *mut c_void, sel: &CStr, a: f32, b: f32, c: f32) -> *mut c_void {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void, f32, f32, f32) -> *mut c_void =
        unsafe { std::mem::transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, selector(sel), a, b, c) }
}

unsafe fn msg_send_id_u64_u64_u64_bool(
    obj: *mut c_void,
    sel: &CStr,
    a: u64,
    b: u64,
    c: u64,
    d: bool,
) -> *mut c_void {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void, u64, u64, u64, bool) -> *mut c_void =
        unsafe { std::mem::transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, selector(sel), a, b, c, d) }
}

unsafe fn msg_send_id_id_id_u64(
    obj: *mut c_void,
    sel: &CStr,
    a: *mut c_void,
    b: *mut c_void,
    c: u64,
) -> *mut c_void {
    let f: unsafe extern "C" fn(
        *mut c_void,
        *mut c_void,
        *mut c_void,
        *mut c_void,
        u64,
    ) -> *mut c_void = unsafe { std::mem::transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, selector(sel), a, b, c) }
}

unsafe fn msg_send_id_u64(obj: *mut c_void, sel: &CStr, arg: u64) -> *mut c_void {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void, u64) -> *mut c_void =
        unsafe { std::mem::transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, selector(sel), arg) }
}

unsafe fn msg_send_u64(obj: *mut c_void, sel: &CStr) -> u64 {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void) -> u64 =
        unsafe { std::mem::transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, selector(sel)) }
}

unsafe fn msg_send_f64(obj: *mut c_void, sel: &CStr) -> f64 {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void) -> f64 =
        unsafe { std::mem::transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, selector(sel)) }
}

unsafe fn msg_send_bool(obj: *mut c_void, sel: &CStr) -> bool {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void) -> bool =
        unsafe { std::mem::transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, selector(sel)) }
}

unsafe fn msg_send_bool_selarg(obj: *mut c_void, sel: &CStr, arg: *mut c_void) -> bool {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> bool =
        unsafe { std::mem::transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, selector(sel), arg) }
}

unsafe fn msg_send_void(obj: *mut c_void, sel: &CStr) {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void) =
        unsafe { std::mem::transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, selector(sel)) };
}

unsafe fn msg_send_void_id(obj: *mut c_void, sel: &CStr, arg: *mut c_void) {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) =
        unsafe { std::mem::transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, selector(sel), arg) };
}

unsafe fn msg_send_void_id_id(obj: *mut c_void, sel: &CStr, a: *mut c_void, b: *mut c_void) {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *mut c_void) =
        unsafe { std::mem::transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, selector(sel), a, b) };
}

unsafe fn msg_send_void_u64(obj: *mut c_void, sel: &CStr, arg: u64) {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void, u64) =
        unsafe { std::mem::transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, selector(sel), arg) };
}

unsafe fn msg_send_void_bool(obj: *mut c_void, sel: &CStr, arg: bool) {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void, bool) =
        unsafe { std::mem::transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, selector(sel), arg) };
}

unsafe fn msg_send_void_cgsize(obj: *mut c_void, sel: &CStr, size: CGSize) {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void, CGSize) =
        unsafe { std::mem::transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, selector(sel), size) };
}

unsafe fn responds_to(obj: *mut c_void, sel_name: &CStr) -> bool {
    if obj.is_null() {
        return false;
    }
    // SAFETY: `sel_name` is a NUL-terminated C string; `respondsToSelector:`
    // takes a SEL pointer (not a C string).
    let sel_ptr = unsafe { selector(sel_name) };
    unsafe { msg_send_bool_selarg(obj, c"respondsToSelector:", sel_ptr) }
}

unsafe fn color_space_constant(space: OutputColorSpace) -> *const c_void {
    // SAFETY: reading exported CFStringRef symbols from CoreGraphics.
    unsafe {
        match space {
            OutputColorSpace::Srgb => kCGColorSpaceSRGB,
            OutputColorSpace::Itur2100Pq => kCGColorSpaceITUR_2100_PQ,
            OutputColorSpace::Itur2100Hlg => kCGColorSpaceITUR_2100_HLG,
        }
    }
}

// ---------------------------------------------------------------------------
// Metal presenter: IOSurface -> MTLTexture -> CAMetalLayer EDR drawable
// ---------------------------------------------------------------------------

struct MetalPresenter {
    device: *mut c_void,
    queue: *mut c_void,
    /// Owned offscreen `CAMetalLayer` always available as a safe fallback.
    internal_layer: *mut c_void,
    /// Active layer: either `internal_layer` or a caller-owned external layer.
    layer: *mut c_void,
    layer_state: PresentationLayerState,
    edr_metadata: *mut c_void,
    colorspace: *mut c_void,
}

impl MetalPresenter {
    fn new() -> Result<Self, RenderErrorCode> {
        let _pool = AutoreleasePool::new();
        // SAFETY: Metal returns a retained device or nil.
        let device = unsafe { MTLCreateSystemDefaultDevice() };
        if device.is_null() {
            return Err(RenderErrorCode::MetalDeviceUnavailable);
        }
        // SAFETY: `device` is a valid MTLDevice.
        let queue = unsafe { msg_send_id(device, c"newCommandQueue") };
        if queue.is_null() {
            // SAFETY: `device` was returned +1 by MTLCreateSystemDefaultDevice.
            unsafe { objc_release(device) };
            return Err(RenderErrorCode::MetalCommandQueueUnavailable);
        }
        // SAFETY: QuartzCore is linked above; CAMetalLayer is an NSObject
        // subclass created with alloc/init on the current thread.
        let layer = unsafe {
            let layer_class = class(c"CAMetalLayer");
            if layer_class.is_null() {
                ptr::null_mut()
            } else {
                let allocated = msg_send_id(layer_class, c"alloc");
                if allocated.is_null() {
                    ptr::null_mut()
                } else {
                    msg_send_id(allocated, c"init")
                }
            }
        };
        if layer.is_null() {
            unsafe {
                objc_release(queue);
                objc_release(device);
            }
            return Err(RenderErrorCode::MetalLayerUnavailable);
        }
        Ok(Self {
            device,
            queue,
            internal_layer: layer,
            layer,
            layer_state: PresentationLayerState::new(),
            edr_metadata: ptr::null_mut(),
            colorspace: ptr::null_mut(),
        })
    }

    fn attach_layer(&mut self, layer: *mut c_void) {
        if layer.is_null() {
            self.detach_layer();
            return;
        }
        // The caller retains ownership of the external layer; we never release
        // it, and detach replaces this pointer with our owned internal layer.
        self.layer = layer;
        self.layer_state.attach_external();
    }

    fn detach_layer(&mut self) {
        self.layer_state.detach();
        // Clear the external pointer so a caller that releases the layer after
        // detaching cannot leave a dangling pointer to configure/present to.
        self.layer = self.internal_layer;
    }

    fn is_attached(&self) -> bool {
        self.layer_state.is_external_attached()
    }

    fn configure_layer(
        &mut self,
        plan: &PixelFormatPlan,
        width: u32,
        height: u32,
    ) -> Result<(), RenderErrorCode> {
        if self.layer.is_null()
            || !self
                .layer_state
                .has_configured_layer(!self.internal_layer.is_null())
        {
            return Err(RenderErrorCode::MetalLayerUnavailable);
        }
        let _pool = AutoreleasePool::new();
        let hdr = plan.layer_pixel_format.is_hdr_capable()
            && !matches!(plan.edr_metadata, EdrMetadataMode::None);
        // SAFETY: all ObjC/CF calls use valid retained objects; the layer is
        // configured on the render thread (a CAMetalLayer can be configured
        // off the main thread; attaching to a view happens in the UI layer).
        unsafe {
            msg_send_void_id(self.layer, c"setDevice:", self.device);
            msg_send_void_u64(
                self.layer,
                c"setPixelFormat:",
                plan.layer_pixel_format.raw_value(),
            );
            // `present` uses a blit encoder into the drawable texture, so the
            // drawable must not be framebuffer-only; a framebuffer-only layer
            // permits only render-target/framebuffer attachment use.
            msg_send_void_bool(self.layer, c"setFramebufferOnly:", false);
            msg_send_void_cgsize(
                self.layer,
                c"setDrawableSize:",
                CGSize {
                    width: f64::from(width),
                    height: f64::from(height),
                },
            );
            msg_send_void_bool(self.layer, c"setWantsExtendedDynamicRangeContent:", hdr);

            let cs_name = color_space_constant(plan.color_space);
            let colorspace = CGColorSpaceCreateWithName(cs_name);
            if colorspace.is_null() {
                return Err(RenderErrorCode::EdrMetadataUnavailable);
            }
            let old_colorspace = self.colorspace;
            self.colorspace = colorspace;
            if !old_colorspace.is_null() {
                CGColorSpaceRelease(old_colorspace);
            }
            msg_send_void_id(self.layer, c"setColorspace:", colorspace);

            let metadata = match plan.edr_metadata {
                EdrMetadataMode::None => ptr::null_mut(),
                EdrMetadataMode::Hdr10 {
                    min_luminance,
                    max_luminance,
                    optical_output_scale,
                } => {
                    let metadata_class = class(c"CAEDRMetadata");
                    if !responds_to(
                        metadata_class,
                        c"HDR10MetadataWithMinLuminance:maxLuminance:opticalOutputScale:",
                    ) {
                        return Err(RenderErrorCode::EdrMetadataUnavailable);
                    }
                    let created = msg_send_id_3f32(
                        metadata_class,
                        c"HDR10MetadataWithMinLuminance:maxLuminance:opticalOutputScale:",
                        min_luminance as f32,
                        max_luminance as f32,
                        optical_output_scale as f32,
                    );
                    if created.is_null() {
                        return Err(RenderErrorCode::EdrMetadataUnavailable);
                    }
                    // Class factory methods return autoreleased objects; retain
                    // for the lifetime of the presenter.
                    objc_retain(created)
                }
                EdrMetadataMode::Hlg => {
                    let metadata_class = class(c"CAEDRMetadata");
                    if !responds_to(metadata_class, c"HLGMetadata") {
                        return Err(RenderErrorCode::EdrMetadataUnavailable);
                    }
                    let created = msg_send_id(metadata_class, c"HLGMetadata");
                    if created.is_null() {
                        return Err(RenderErrorCode::EdrMetadataUnavailable);
                    }
                    objc_retain(created)
                }
            };
            let old_metadata = self.edr_metadata;
            self.edr_metadata = metadata;
            if !old_metadata.is_null() {
                objc_release(old_metadata);
            }
            msg_send_void_id(self.layer, c"setEDRMetadata:", metadata);
        }
        Ok(())
    }

    fn texture_from_iosurface(
        &self,
        iosurface: *mut c_void,
        format: MetalPixelFormat,
        width: u32,
        height: u32,
    ) -> Result<*mut c_void, RenderErrorCode> {
        let _pool = AutoreleasePool::new();
        // SAFETY: descriptor/texture are created and consumed inside this
        // autorelease pool; `iosurface` is a live IOSurfaceRef.
        unsafe {
            let descriptor_class = class(c"MTLTextureDescriptor");
            if descriptor_class.is_null() {
                return Err(RenderErrorCode::MetalTextureFromIosurfaceFailed);
            }
            let descriptor = msg_send_id_u64_u64_u64_bool(
                descriptor_class,
                c"texture2DDescriptorWithPixelFormat:width:height:mipmapped:",
                format.raw_value(),
                u64::from(width),
                u64::from(height),
                false,
            );
            if descriptor.is_null() {
                return Err(RenderErrorCode::MetalTextureFromIosurfaceFailed);
            }
            let texture = msg_send_id_id_id_u64(
                self.device,
                c"newTextureWithDescriptor:iosurface:plane:",
                descriptor,
                iosurface,
                0,
            );
            if texture.is_null() {
                return Err(RenderErrorCode::MetalTextureFromIosurfaceFailed);
            }
            Ok(texture)
        }
    }

    fn present(&self, target: &RenderTarget) -> Result<(), RenderErrorCode> {
        if !self.is_attached() || self.layer.is_null() || self.queue.is_null() {
            return Ok(());
        }
        let _pool = AutoreleasePool::new();
        // SAFETY: the source texture wraps the live IOSurface rendered into by
        // OpenGL; `waitUntilCompleted` keeps the texture alive across the GPU
        // copy before returning to the caller.
        unsafe {
            let drawable = msg_send_id(self.layer, c"nextDrawable");
            if drawable.is_null() {
                // Offscreen/unattached display or timeout: skip presentation.
                return Ok(());
            }
            let destination = msg_send_id(drawable, c"texture");
            if destination.is_null() {
                return Ok(());
            }
            let command_buffer = msg_send_id(self.queue, c"commandBuffer");
            if command_buffer.is_null() {
                return Err(RenderErrorCode::MetalCommandQueueUnavailable);
            }
            let encoder = msg_send_id(command_buffer, c"blitCommandEncoder");
            if encoder.is_null() {
                return Err(RenderErrorCode::MetalPipelineCreationFailed);
            }
            msg_send_void_id_id(
                encoder,
                c"copyFromTexture:toTexture:",
                target.metal_texture,
                destination,
            );
            msg_send_void(encoder, c"endEncoding");
            msg_send_void_id(command_buffer, c"presentDrawable:", drawable);
            msg_send_void(command_buffer, c"commit");
            msg_send_void(command_buffer, c"waitUntilCompleted");
        }
        Ok(())
    }
}

impl Drop for MetalPresenter {
    fn drop(&mut self) {
        // SAFETY: all released objects were retained/created by this presenter.
        unsafe {
            if !self.edr_metadata.is_null() {
                objc_release(self.edr_metadata);
                self.edr_metadata = ptr::null_mut();
            }
            if !self.colorspace.is_null() {
                CGColorSpaceRelease(self.colorspace);
                self.colorspace = ptr::null_mut();
            }
            if !self.internal_layer.is_null() {
                // Only the owned internal layer is released; an attached
                // external layer is caller-owned and never released here.
                objc_release(self.internal_layer);
                self.internal_layer = ptr::null_mut();
                self.layer = ptr::null_mut();
            }
            if !self.queue.is_null() {
                objc_release(self.queue);
                self.queue = ptr::null_mut();
            }
            if !self.device.is_null() {
                objc_release(self.device);
                self.device = ptr::null_mut();
            }
        }
    }
}

// ---------------------------------------------------------------------------
// CGL offscreen OpenGL context (libmpv OpenGL render API target)
// ---------------------------------------------------------------------------

struct CglContext {
    ctx: *mut c_void,
}

impl CglContext {
    fn new() -> Result<Self, RenderErrorCode> {
        let mut pixel_format: *mut c_void = ptr::null_mut();
        let mut count: c_int = 0;
        // SAFETY: attribute list is NUL-terminated; output pointers are valid.
        let err =
            unsafe { CGLChoosePixelFormat(CGL_ATTRIBS.as_ptr(), &mut pixel_format, &mut count) };
        if err != 0 || pixel_format.is_null() {
            return Err(RenderErrorCode::OpenGlContextFailed(err));
        }
        let mut ctx: *mut c_void = ptr::null_mut();
        // SAFETY: `pixel_format` was returned by CGLChoosePixelFormat.
        let err = unsafe { CGLCreateContext(pixel_format, ptr::null_mut(), &mut ctx) };
        // Pixel format can be destroyed once the context is created.
        unsafe { CGLDestroyPixelFormat(pixel_format) };
        if err != 0 || ctx.is_null() {
            return Err(RenderErrorCode::OpenGlContextFailed(err));
        }
        let context = Self { ctx };
        context.make_current()?;
        Ok(context)
    }

    fn make_current(&self) -> Result<(), RenderErrorCode> {
        // SAFETY: `ctx` is a live CGLContextObj until dropped.
        let err = unsafe { CGLSetCurrentContext(self.ctx) };
        if err == 0 {
            Ok(())
        } else {
            Err(RenderErrorCode::OpenGlContextFailed(err))
        }
    }
}

impl Drop for CglContext {
    fn drop(&mut self) {
        if !self.ctx.is_null() {
            // SAFETY: clear current context before destroying it.
            unsafe {
                CGLSetCurrentContext(ptr::null_mut());
                CGLDestroyContext(self.ctx);
            }
            self.ctx = ptr::null_mut();
        }
    }
}

// ---------------------------------------------------------------------------
// IOSurface + FBO/MTLTexture target
// ---------------------------------------------------------------------------

struct RenderTarget {
    framebuffer: GLuint,
    texture: GLuint,
    iosurface: *mut c_void,
    metal_texture: *mut c_void,
    internal_format: GLenum,
}

impl Drop for RenderTarget {
    fn drop(&mut self) {
        // GL objects are deleted while the CGL context is current; the Metal
        // texture is released before the IOSurface it wraps.
        unsafe {
            if self.framebuffer != 0 {
                glDeleteFramebuffers(1, &self.framebuffer);
                self.framebuffer = 0;
            }
            if self.texture != 0 {
                glDeleteTextures(1, &self.texture);
                self.texture = 0;
            }
            if !self.metal_texture.is_null() {
                objc_release(self.metal_texture);
                self.metal_texture = ptr::null_mut();
            }
            if !self.iosurface.is_null() {
                CFRelease(self.iosurface);
                self.iosurface = ptr::null_mut();
            }
        }
    }
}

fn create_iosurface(
    width: u32,
    height: u32,
    pixel_format: u32,
    bytes_per_element: u32,
) -> Result<*mut c_void, RenderErrorCode> {
    // SAFETY: CoreFoundation/IOSurface calls use valid objects and release
    // everything on both success and failure paths.
    unsafe {
        let dict = CFDictionaryCreateMutable(
            ptr::null(),
            0,
            ptr::addr_of!(kCFTypeDictionaryKeyCallBacks).cast::<c_void>(),
            ptr::addr_of!(kCFTypeDictionaryValueCallBacks).cast::<c_void>(),
        );
        if dict.is_null() {
            return Err(RenderErrorCode::IosurfaceCreateFailed);
        }
        let ok = cf_dict_set_u32(dict, kIOSurfaceWidth, width)
            && cf_dict_set_u32(dict, kIOSurfaceHeight, height)
            && cf_dict_set_u32(dict, kIOSurfaceBytesPerElement, bytes_per_element)
            && cf_dict_set_u32(dict, kIOSurfacePixelFormat, pixel_format);
        let surface = if ok {
            IOSurfaceCreate(dict)
        } else {
            ptr::null_mut()
        };
        CFRelease(dict);
        if surface.is_null() {
            Err(RenderErrorCode::IosurfaceCreateFailed)
        } else {
            Ok(surface)
        }
    }
}

unsafe fn cf_dict_set_u32(dict: *mut c_void, key: *const c_void, value: u32) -> bool {
    let mut raw = value as i32;
    // SAFETY: `raw` is a valid SInt32 value for CFNumberCreate.
    let number = unsafe {
        CFNumberCreate(
            ptr::null(),
            CF_NUMBER_SINT32_TYPE,
            ptr::addr_of_mut!(raw).cast::<c_void>(),
        )
    };
    if number.is_null() {
        return false;
    }
    // SAFETY: `dict`, `key` and `number` are valid CF objects.
    unsafe {
        CFDictionarySetValue(dict, key, number);
        CFRelease(number);
    }
    true
}

fn create_target(
    gl: &CglContext,
    presenter: &MetalPresenter,
    width: u32,
    height: u32,
    plan: &PixelFormatPlan,
) -> Result<RenderTarget, RenderErrorCode> {
    let bytes_per_element = if plan.iosurface_format == CV_PIXEL_FORMAT_64_RGBA_HALF {
        8
    } else {
        4
    };
    let iosurface = create_iosurface(width, height, plan.iosurface_format, bytes_per_element)?;
    let hdr_surface = plan.metal_source_format == MetalPixelFormat::Rgba16Float;
    let (internal_format, gl_format, gl_type) = if hdr_surface {
        (GL_RGBA16F, GL_RGBA, GL_HALF_FLOAT)
    } else {
        (GL_RGBA8, GL_BGRA, GL_UNSIGNED_INT_8_8_8_8_REV)
    };

    let mut texture: GLuint = 0;
    let mut framebuffer: GLuint = 0;
    // SAFETY: GL calls run on the render thread with the CGL context current;
    // resources are cleaned up on every failure path below.
    unsafe {
        glGenTextures(1, &mut texture);
        if texture == 0 {
            CFRelease(iosurface);
            return Err(RenderErrorCode::UnsupportedPixelFormat);
        }
        glBindTexture(GL_TEXTURE_2D, texture);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
        let bind_err = CGLTexImageIOSurface2D(
            gl.ctx,
            GL_TEXTURE_2D,
            internal_format,
            width as GLsizei,
            height as GLsizei,
            gl_format,
            gl_type,
            iosurface,
            0,
        );
        if bind_err != 0 {
            glDeleteTextures(1, &texture);
            CFRelease(iosurface);
            return Err(RenderErrorCode::IosurfaceBindFailed(bind_err));
        }

        glGenFramebuffers(1, &mut framebuffer);
        if framebuffer == 0 {
            glDeleteTextures(1, &texture);
            CFRelease(iosurface);
            return Err(RenderErrorCode::UnsupportedPixelFormat);
        }
        glBindFramebuffer(GL_FRAMEBUFFER, framebuffer);
        glFramebufferTexture2D(
            GL_FRAMEBUFFER,
            GL_COLOR_ATTACHMENT0,
            GL_TEXTURE_2D,
            texture,
            0,
        );
        let status = glCheckFramebufferStatus(GL_FRAMEBUFFER);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        if status != GL_FRAMEBUFFER_COMPLETE {
            glDeleteFramebuffers(1, &framebuffer);
            glDeleteTextures(1, &texture);
            CFRelease(iosurface);
            return Err(RenderErrorCode::UnsupportedPixelFormat);
        }
    }

    let metal_texture = match presenter.texture_from_iosurface(
        iosurface,
        plan.metal_source_format,
        width,
        height,
    ) {
        Ok(texture) => texture,
        Err(err) => {
            // SAFETY: context is current and resources were created above.
            unsafe {
                glDeleteFramebuffers(1, &framebuffer);
                glDeleteTextures(1, &texture);
                CFRelease(iosurface);
            }
            return Err(err);
        }
    };

    Ok(RenderTarget {
        framebuffer,
        texture,
        iosurface,
        metal_texture,
        internal_format,
    })
}

// ---------------------------------------------------------------------------
// libmpv OpenGL render API callback plumbing
// ---------------------------------------------------------------------------

fn render_param(type_: sys::mpv_render_param_type, data: *mut c_void) -> sys::mpv_render_param {
    sys::mpv_render_param { type_, data }
}

unsafe extern "C" fn macos_update_callback(ctx: *mut c_void) {
    if ctx.is_null() {
        return;
    }
    // SAFETY: `ctx` is the `UpdateCallback` box leaked in `MacRenderer::new`,
    // kept alive until after the callback is unregistered in `Drop`.
    let callback = unsafe { &*(ctx as *const UpdateCallback) };
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(callback));
}

unsafe extern "C" fn macos_get_proc_address(_ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    if name.is_null() {
        return ptr::null_mut();
    }
    // `RTLD_DEFAULT` on macOS is `(void *)-2`.
    let handle = (-2isize) as *mut c_void;
    // SAFETY: dlsym with RTLD_DEFAULT resolves symbols from loaded frameworks
    // including OpenGL.framework linked above.
    unsafe { dlsym(handle, name) }
}

/// Options controlling HDR negotiation for [`MacRenderer`].
#[derive(Debug, Clone, Default)]
pub struct MacRendererOptions {
    /// `LUMINA_MACOS_HDR` preference (`Auto` by default).
    pub preference: HdrPreference,
    /// Allow EDR output when the display/layer supports it. EDR passthrough
    /// additionally requires an attached external presentation layer and a
    /// display EDR probe > 1.0; otherwise the negotiated output stays SDR.
    pub allow_edr: bool,
    /// Tone-mapping operator used for SDR fallback; `None` reads the mpv
    /// `tone-mapping` property (or defaults to `Auto`).
    pub tone_mapping: Option<ToneMappingMode>,
}

impl MacRendererOptions {
    /// Build options from `LUMINA_MACOS_HDR` and the mpv `tone-mapping`
    /// property. Unknown environment values log a warning and use `Auto`.
    pub fn from_env_and_mpv(mpv: &Mpv) -> Self {
        let raw = std::env::var(ENV_HDR_PREFERENCE).ok();
        let preference = match hdr_preference_from_env_value(raw.as_deref()) {
            Ok(preference) => preference,
            Err(code) => {
                tracing::warn!(
                    raw_value = %raw.as_deref().unwrap_or(""),
                    error = %map_render_error(code),
                    "invalid macOS HDR preference; using auto"
                );
                HdrPreference::Auto
            }
        };
        let tone_mapping = mpv
            .get_property::<String>("tone-mapping")
            .ok()
            .map(|value| tone_mapping_from_mpv_value(Some(&value)));
        Self {
            preference,
            allow_edr: true,
            tone_mapping,
        }
    }
}

/// macOS GPU/HDR renderer backed by libmpv OpenGL FBO, IOSurface and Metal.
pub struct MacRenderer<'a> {
    mpv: &'a Mpv,
    ctx: *mut sys::mpv_render_context,
    callback: *mut UpdateCallback,
    gl: CglContext,
    presenter: MetalPresenter,
    display: DisplayCapabilities,
    implementation: RendererImplementation,
    preference: HdrPreference,
    allow_edr: bool,
    tone_mapping: ToneMappingMode,
    configured_hwdec: String,
    applied_hwdec: Option<String>,
    width: u32,
    height: u32,
    active: Option<HdrNegotiation>,
    target: Option<RenderTarget>,
    target_key: Option<(u32, u32, PixelFormatPlan)>,
    layer_configured: bool,
    edr_downgraded: bool,
    fatal: Option<String>,
}

impl<'a> MacRenderer<'a> {
    /// Create the macOS renderer for `mpv`.
    ///
    /// `on_update` is invoked from mpv whenever a new frame or redraw is
    /// needed and must not call libmpv APIs.
    ///
    /// # Safety
    /// The caller must keep `mpv` alive and drop this renderer before `mpv`.
    pub unsafe fn new(
        mpv: &'a Mpv,
        width: u32,
        height: u32,
        on_update: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let options = MacRendererOptions::from_env_and_mpv(mpv);
        // SAFETY: forwarded from this function's contract.
        unsafe { Self::new_with_options(mpv, width, height, on_update, options) }
    }

    /// Create the renderer with explicit HDR options.
    ///
    /// # Safety
    /// The caller must keep `mpv` alive and drop this renderer before `mpv`.
    pub unsafe fn new_with_options(
        mpv: &'a Mpv,
        width: u32,
        height: u32,
        on_update: impl Fn() + Send + Sync + 'static,
        options: MacRendererOptions,
    ) -> Result<Self, String> {
        let (width, height) = sanitize_dimensions(width, height);

        let gl = CglContext::new().map_err(|code| map_render_error(code))?;
        gl.make_current().map_err(|code| map_render_error(code))?;
        let presenter = MetalPresenter::new().map_err(|code| map_render_error(code))?;
        let display = probe_display_capabilities(true);
        let implementation = RendererImplementation::native_metal_edr();

        let configured_hwdec = mpv
            .get_property::<String>("hwdec")
            .unwrap_or_else(|_| "auto-safe".to_string());
        let tone_mapping = options.tone_mapping.unwrap_or_else(|| {
            let value = mpv.get_property::<String>("tone-mapping").ok();
            tone_mapping_from_mpv_value(value.as_deref())
        });

        let mut init_params = sys::mpv_opengl_init_params {
            get_proc_address: Some(macos_get_proc_address),
            get_proc_address_ctx: ptr::null_mut(),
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
        // SAFETY: valid mpv handle, terminated param list and init params live
        // for the duration of the call.
        let err = unsafe {
            sys::mpv_render_context_create(&mut ctx, mpv.ctx.as_ptr(), params.as_mut_ptr())
        };
        if err < 0 || ctx.is_null() {
            return Err(map_render_error(
                RenderErrorCode::MpvRenderContextCreateFailed(err),
            ));
        }
        let callback: *mut UpdateCallback = Box::into_raw(Box::new(Box::new(on_update)));
        // SAFETY: `ctx` is live; callback outlives the registration and is
        // unregistered in `Drop`.
        unsafe {
            sys::mpv_render_context_set_update_callback(
                ctx,
                Some(macos_update_callback),
                callback.cast::<c_void>(),
            );
        }

        Ok(Self {
            mpv,
            ctx,
            callback,
            gl,
            presenter,
            display,
            implementation,
            preference: options.preference,
            allow_edr: options.allow_edr,
            tone_mapping,
            configured_hwdec,
            applied_hwdec: None,
            width,
            height,
            active: None,
            target: None,
            target_key: None,
            layer_configured: false,
            edr_downgraded: false,
            fatal: None,
        })
    }

    /// Short renderer identifier matching `renderer_sw`/`renderer_egl`.
    pub fn kind(&self) -> &'static str {
        "metal-edr"
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// Last negotiated HDR output plan, if a frame has been rendered.
    pub fn negotiated_output(&self) -> Option<&HdrNegotiation> {
        self.active.as_ref()
    }

    /// Probed display EDR capabilities used by the policy.
    pub fn display_capabilities(&self) -> DisplayCapabilities {
        self.display
    }

    /// Honest capability report for the live renderer/output state.
    ///
    /// Reports EDR/HDR/10-bit output only while an external presentation layer
    /// is attached, EDR has not been downgraded and the probed display supports
    /// the mode; a fatal target error falls back to the software baseline. An
    /// unattached/default renderer therefore advertises safe SDR/tone-mapped
    /// output even though the native module is compiled in.
    pub fn capabilities(&self) -> MacRenderCapabilityReport {
        runtime_capability_report(
            self.implementation,
            RendererRuntimeState {
                presentation_layer_attached: self.presenter.is_attached(),
                edr_downgraded: self.edr_downgraded,
                fatal: self.fatal.is_some(),
            },
            self.display,
        )
    }

    /// Update the HDR preference/EDR switch; takes effect on the next frame.
    pub fn set_hdr_preference(&mut self, preference: HdrPreference, allow_edr: bool) {
        self.preference = preference;
        self.allow_edr = allow_edr;
        self.active = None;
        // Give an explicit preference change one fresh chance to negotiate
        // EDR instead of staying permanently downgraded from a prior failure.
        self.edr_downgraded = false;
        self.fatal = None;
    }

    /// Fatal setup error that disabled frame output, if any.
    ///
    /// After a fatal post-setup error, `render` returns `Ok(())` without
    /// publishing frames so the engine does not enter a per-frame error loop.
    pub fn fatal_error(&self) -> Option<&str> {
        self.fatal.as_deref()
    }

    /// Attach the `CAMetalLayer` that should receive EDR drawables.
    ///
    /// Pass a null pointer to detach and stop presenting while still
    /// rendering/reading back frames. The caller retains the layer; the
    /// renderer configures its device, pixel format, colorspace, EDR metadata
    /// and drawable size on the next render.
    ///
    /// Detaching (passing null) clears the caller-owned pointer immediately and
    /// restores the owned internal offscreen layer, so a caller may safely
    /// release the layer after detaching.
    ///
    /// # Safety
    /// `layer` must be a live `CAMetalLayer` (`*mut c_void`) valid until it is
    /// detached or this renderer is dropped.
    pub unsafe fn attach_presentation_layer(&mut self, layer: *mut c_void) -> Result<(), String> {
        if layer.is_null() {
            self.presenter.detach_layer();
        } else {
            self.presenter.attach_layer(layer);
            // Refresh display EDR capability when an on-screen layer is bound.
            self.display = probe_display_capabilities(true);
        }
        self.active = None;
        self.layer_configured = false;
        Ok(())
    }

    /// Resize the offscreen target. Any target resources are recreated on the
    /// next rendered frame.
    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        let (width, height) = sanitize_dimensions(width, height);
        if width == self.width && height == self.height && self.target.is_some() {
            return Ok(());
        }
        // Dropping RenderTarget deletes GL objects; make sure the context is
        // current on this thread first.
        self.gl
            .make_current()
            .map_err(|code| map_render_error(code))?;
        self.target = None;
        self.target_key = None;
        self.layer_configured = false;
        self.width = width;
        self.height = height;
        Ok(())
    }

    /// The macOS OpenGL/SW path publishes frames synchronously.
    pub fn has_pending(&self) -> bool {
        false
    }

    /// Advance the libmpv render API update state and return its flags.
    pub fn update(&mut self) -> u64 {
        if self.ctx.is_null() {
            return 0;
        }
        // SAFETY: `ctx` is a live render context until dropped.
        unsafe { sys::mpv_render_context_update(self.ctx) }
    }

    /// No asynchronous readback is in flight on this renderer.
    pub fn discard_pending(&mut self) {}

    /// No asynchronous readback to flush; frames are published in `render`.
    pub fn flush_pending(
        &mut self,
        _frames: &FrameExchange,
        _notify: &mut dyn FnMut(u64),
    ) -> Result<(), String> {
        Ok(())
    }

    fn ensure_target(&mut self) -> Result<(), RenderErrorCode> {
        let Some(plan) = self
            .active
            .as_ref()
            .map(|output| output.pixel_format.clone())
        else {
            return Ok(());
        };
        let matches = self.target.is_some()
            && self
                .target_key
                .as_ref()
                .is_some_and(|(width, height, target_plan)| {
                    *width == self.width && *height == self.height && *target_plan == plan
                });
        if matches {
            if !self.layer_configured {
                self.presenter
                    .configure_layer(&plan, self.width, self.height)?;
                self.layer_configured = true;
            }
            return Ok(());
        }

        // Drop the old target while the CGL context is current.
        self.gl.make_current()?;
        self.target = None;
        self.target_key = None;
        self.layer_configured = false;

        let target = create_target(&self.gl, &self.presenter, self.width, self.height, &plan)?;
        self.presenter
            .configure_layer(&plan, self.width, self.height)?;
        self.target = Some(target);
        self.target_key = Some((self.width, self.height, plan));
        self.layer_configured = true;
        Ok(())
    }

    fn apply_negotiation(&mut self, negotiation: &HdrNegotiation) -> Result<(), RenderErrorCode> {
        let plan = &negotiation.pixel_format;
        let requested_hwdec = if plan.decode.is_ten_bit()
            && !matches!(self.configured_hwdec.as_str(), "no" | "off")
        {
            "videotoolbox-copy"
        } else {
            self.configured_hwdec.as_str()
        };
        if self.applied_hwdec.as_deref() != Some(requested_hwdec) {
            match self.mpv.set_property("hwdec", requested_hwdec) {
                Ok(()) => self.applied_hwdec = Some(requested_hwdec.to_string()),
                Err(err) => {
                    tracing::warn!(
                        %err,
                        value = requested_hwdec,
                        "failed to apply macOS renderer hwdec mode"
                    );
                }
            }
        }
        let options = [
            ("target-prim", plan.mpv.target_prim),
            ("target-trc", plan.mpv.target_trc),
            ("tone-mapping", plan.mpv.tone_mapping.as_mpv_value()),
            ("hdr-compute-peak", plan.mpv.hdr_compute_peak),
            ("target-colorspace-hint", plan.mpv.target_colorspace_hint),
        ];
        for (property, value) in options {
            if let Err(err) = self.mpv.set_property(property, value) {
                tracing::warn!(
                    %err,
                    property,
                    value,
                    "failed to apply macOS HDR mpv option"
                );
            }
        }
        tracing::debug!(
            mode = negotiation.output_mode.as_str(),
            edr = negotiation.edr_enabled,
            reason = ?negotiation.reason,
            decode = plan.decode.as_str(),
            surface = ?plan.surface,
            "macOS renderer negotiated HDR output"
        );
        Ok(())
    }

    fn query_source_color(&self) -> SourceColorInfo {
        let gamma = self.mpv.get_property::<String>("video-params/gamma").ok();
        let primaries = self
            .mpv
            .get_property::<String>("video-params/primaries")
            .ok();
        let pixel_format = self
            .mpv
            .get_property::<String>("video-params/pixelformat")
            .ok();
        let color_range = self
            .mpv
            .get_property::<String>("video-params/colorlevels")
            .ok();
        SourceColorInfo::from_mpv(
            gamma.as_deref(),
            primaries.as_deref(),
            pixel_format.as_deref(),
            color_range.as_deref(),
        )
    }

    /// Negotiate and prepare the output plan/target.
    ///
    /// EDR passthrough is only allowed while an external presentation layer is
    /// attached (otherwise the BGRA8 readback would receive clipped HDR data),
    /// and post-setup layer/EDR failures downgrade once to SDR. Unrecoverable
    /// target failures record a fatal state and log once instead of repeating
    /// every frame.
    fn prepare_output(&mut self) -> Result<(), String> {
        for _attempt in 0..2 {
            let source = self.query_source_color();
            let input = HdrNegotiationInput {
                preference: self.preference,
                source,
                display: self.display,
                implementation: self.implementation,
                tone_mapping: self.tone_mapping,
                allow_edr: self.allow_edr && self.presenter.is_attached() && !self.edr_downgraded,
            };
            let negotiation = negotiate_hdr(&input);
            if self.active.as_ref() != Some(&negotiation) {
                self.apply_negotiation(&negotiation)
                    .map_err(|code| map_render_error(code))?;
                self.active = Some(negotiation);
            }
            match self.ensure_target() {
                Ok(()) => return Ok(()),
                Err(code) => {
                    let message = map_render_error(code);
                    if code.fallback() == RenderFallback::DowngradeToSdr && !self.edr_downgraded {
                        tracing::warn!(
                            error = %message,
                            "macOS EDR/layer setup failed; downgrading to SDR tone-mapped output"
                        );
                        self.edr_downgraded = true;
                        self.active = None;
                        self.target = None;
                        self.target_key = None;
                        self.layer_configured = false;
                        continue;
                    }
                    tracing::error!(
                        error = %message,
                        "macOS renderer target setup failed fatally; disabling frame output"
                    );
                    self.fatal = Some(message.clone());
                    return Err(message);
                }
            }
        }
        let message = "macOS renderer failed to prepare output".to_string();
        tracing::error!(error = %message, "macOS renderer target setup failed fatally");
        self.fatal = Some(message.clone());
        Err(message)
    }

    /// Render the current mpv frame into the IOSurface-backed FBO, present it
    /// through Metal when a layer is attached, and publish a BGRA8 frame to
    /// [`FrameExchange`] for the current GPUI canvas.
    pub fn render(
        &mut self,
        frames: &FrameExchange,
        notify: &mut dyn FnMut(u64),
    ) -> Result<(), String> {
        if self.ctx.is_null() || self.fatal.is_some() {
            return Ok(());
        }
        self.gl
            .make_current()
            .map_err(|code| map_render_error(code))?;
        self.prepare_output()?;

        let width = self.width;
        let height = self.height;
        let Some(target) = self.target.as_ref() else {
            return Ok(());
        };
        let framebuffer = target.framebuffer;
        let internal_format = target.internal_format;

        // Render mpv's current frame into the IOSurface-backed FBO.
        // SAFETY: the CGL context is current on this thread; the FBO belongs
        // to the current context and matches the requested dimensions.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, framebuffer);
            glViewport(0, 0, width as GLsizei, height as GLsizei);
        }
        let mut fbo_param = sys::mpv_opengl_fbo {
            fbo: framebuffer as c_int,
            w: width as c_int,
            h: height as c_int,
            internal_format: internal_format as c_int,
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
        // SAFETY: `ctx` is live; params are terminated and point to values
        // valid for the call.
        let err = unsafe { sys::mpv_render_context_render(self.ctx, params.as_mut_ptr()) };
        map_mpv_render_status(err, false).map_err(|code| map_render_error(code))?;

        // Finish GL writes before Metal reads the shared IOSurface.
        // SAFETY: GL context is current.
        unsafe { glFinish() };

        if let Err(code) = self.presenter.present(target) {
            tracing::warn!(
                error = %map_render_error(code),
                "macOS Metal IOSurface presentation failed; continuing with readback frame"
            );
        }

        // Read the rendered frame back as RGBA8 for the shared FrameExchange
        // contract, then swizzle to BGRA8 and force opaque alpha.
        let stride = width as usize * 4;
        let byte_len = stride * height as usize;
        let mut pixels = frames.acquire_buffer(byte_len);
        // SAFETY: FBO is complete and bound; `pixels` is writable for
        // `width * height * 4` bytes; pack alignment is 1. Clear stale GL
        // errors before the readback so we only observe errors from this
        // block, matching renderer_egl.
        unsafe {
            while glGetError() != GL_NO_ERROR {}
            glBindFramebuffer(GL_FRAMEBUFFER, framebuffer);
            glReadBuffer(GL_COLOR_ATTACHMENT0);
            glPixelStorei(GL_PACK_ALIGNMENT, 1);
            glReadPixels(
                0,
                0,
                width as GLsizei,
                height as GLsizei,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                pixels.as_mut_ptr().cast::<c_void>(),
            );
        }
        let gl_error = unsafe { glGetError() };
        // Report the swap after every readback attempt following a successful
        // render, including readback errors, so mpv timing never stalls.
        // SAFETY: the render call completed and the readback consumed/aborted
        // the frame.
        unsafe { sys::mpv_render_context_report_swap(self.ctx) };
        if gl_error != GL_NO_ERROR {
            frames.recycle_buffer(pixels);
            return Err(format!(
                "macOS renderer glReadPixels failed (GL error 0x{gl_error:x})"
            ));
        }
        for pixel in pixels.chunks_exact_mut(4) {
            pixel.swap(0, 2);
            pixel[3] = 255;
        }

        let frame = VideoFrame::new(width, height, width * 4, pixels, PixelFormat::Bgra8);
        let generation = frames.publish(frame);
        notify(generation);
        Ok(())
    }
}

impl Drop for MacRenderer<'_> {
    fn drop(&mut self) {
        // Deletion of FBO/texture requires the CGL context current; the
        // target is dropped before the mpv render context and CGL context.
        let _ = self.gl.make_current();
        self.target = None;
        self.target_key = None;
        // SAFETY: unregister callback before freeing context/callback box.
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

/// Probe actual Metal/EDR display availability through the Objective-C runtime.
///
/// In addition to `CAEDRMetadata` availability/factories, this queries the
/// active `NSScreen`(s) for
/// `maximumPotentialExtendedDynamicRangeColorComponentValue` /
/// `maximumExtendedDynamicRangeColorComponentValue` and requires headroom > 1.0
/// before reporting EDR/HDR10/HLG support. SDR-only displays therefore report
/// [`DisplayCapabilities::metal_without_edr`] and the policy selects the SDR
/// tone-map fallback. `NSScreen` is AppKit; calling it from the render thread
/// and real-Mac multi-display behavior remain UNVERIFIED.
fn probe_display_capabilities(metal_available: bool) -> DisplayCapabilities {
    if !metal_available {
        return DisplayCapabilities::sdr_only();
    }
    let _pool = AutoreleasePool::new();
    // SAFETY: class/selector lookups and runtime calls use valid objects;
    // unknown classes/selectors are guarded before messaging.
    unsafe {
        let metadata_class = class(c"CAEDRMetadata");
        if metadata_class.is_null() {
            return DisplayCapabilities::metal_without_edr();
        }
        let is_available = responds_to(metadata_class, c"isAvailable")
            && msg_send_bool(metadata_class, c"isAvailable");
        if !is_available {
            return DisplayCapabilities::metal_without_edr();
        }
        let hdr10 = responds_to(
            metadata_class,
            c"HDR10MetadataWithMinLuminance:maxLuminance:opticalOutputScale:",
        );
        let hlg = responds_to(metadata_class, c"HLGMetadata");
        if !hdr10 && !hlg {
            return DisplayCapabilities::metal_without_edr();
        }

        let screen_class = class(c"NSScreen");
        if screen_class.is_null() {
            return DisplayCapabilities::metal_without_edr();
        }
        let screens = msg_send_id(screen_class, c"screens");
        if screens.is_null() {
            return DisplayCapabilities::metal_without_edr();
        }
        let count = msg_send_u64(screens, c"count");
        let mut max_headroom = 1.0_f64;
        for index in 0..count {
            let screen = msg_send_id_u64(screens, c"objectAtIndex:", index);
            if screen.is_null() {
                continue;
            }
            for selector_name in [
                c"maximumPotentialExtendedDynamicRangeColorComponentValue",
                c"maximumExtendedDynamicRangeColorComponentValue",
            ] {
                if responds_to(screen, selector_name) {
                    let value = msg_send_f64(screen, selector_name);
                    if value.is_finite() {
                        max_headroom = max_headroom.max(value);
                    }
                }
            }
        }
        if max_headroom <= 1.0 {
            return DisplayCapabilities::metal_without_edr();
        }
        DisplayCapabilities {
            edr_available: true,
            hdr10_supported: hdr10,
            hlg_supported: hlg,
            metal_available: true,
            max_edr_headroom: max_headroom,
        }
    }
}
