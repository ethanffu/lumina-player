//! Headless Windows WGL + OpenGL FBO renderer with asynchronous
//! double-buffered PBO readback.
//!
//! A hidden dummy Win32 window/HDC and WGL context are created on the engine
//! thread, so no visible window-system integration is needed. libmpv's OpenGL
//! render API (`MPV_RENDER_API_TYPE_OPENGL`) renders decoded, scaled,
//! tone-mapped and subtitle-composited frames into an offscreen FBO; BGRA
//! pixels are then read back asynchronously through two pixel-pack buffers
//! (PBOs) into the [`FrameExchange`].
//!
//! The crate has no `windows`, `gl`, `khronos-egl` or `libloading`
//! dependencies on Windows (`crates/lumina-backend-mpv/Cargo.toml` is
//! Chord-owned), so this module declares the minimal Win32/WGL/OpenGL FFI it
//! needs directly and resolves GL > 1.1 entry points at runtime through
//! `wglGetProcAddress`, with a `GetProcAddress(opengl32)` fallback for GL 1.1
//! symbols. Failure to create a context or load required GL symbols returns
//! `Err(String)` so `create_renderer` can fall back to `SwRenderer`.
//!
//! # Shared wiring status
//!
//! This module is Rudder-owned; the shared Chord-owned wiring landed in
//! PR #143 (merged `238d4b4`):
//!
//! 1. `src/lib.rs` declares
//!    `#[cfg(target_os = "windows")] pub mod renderer_windows;`
//!    (and the module compiles in the hosted Windows compile check).
//! 2. `src/engine/mod.rs` has the Windows `Renderer::Windows` variant with its
//!    match arms, and the `create_renderer` Windows arm respects
//!    `config.force_software_renderer` before trying `WindowsRenderer::new`,
//!    falling back to `SwRenderer` when WGL context or GL symbol setup fails.
//! 3. `RendererKind::WglPbo` exists with label
//!    "WGL/OpenGL (FBO + double PBO)" and `is_gpu() == true`; this renderer
//!    reports that dedicated GPU kind.
//!
//! Windows now selects this renderer through `create_renderer` unless
//! `force_software_renderer` is set or WGL/GPU context initialization fails, in
//! which case libmpv falls back to `SwRenderer`. Windows runtime/device
//! behavior remains **UNVERIFIED** on a real Windows 10/11 machine.

// Win32 type aliases mirror the Windows SDK names for FFI clarity.
#![allow(clippy::upper_case_acronyms)]

use std::ffi::{CStr, CString, c_void};
use std::marker::PhantomData;
use std::os::raw::{c_char, c_int, c_uchar};
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};

use libmpv2::Mpv;
use libmpv2_sys as sys;

use crate::engine::{EngineRenderer, RendererKind};
use crate::frame::{FrameExchange, PixelFormat, VideoFrame};

type UpdateCallback = Box<dyn Fn() + Send + Sync + 'static>;

/// Maximum viewport dimension accepted by the renderer, matching the EGL and
/// software renderers.
const MAX_VIEWPORT_DIMENSION: u32 = 8192;
const MIN_VIEWPORT_DIMENSION: u32 = 2;

/// Dedicated GPU renderer kind reported to the shared engine contract.
const RENDERER_KIND: RendererKind = RendererKind::WglPbo;

/// `GL_MAP_READ_BIT` from `GL_ARB_map_buffer_range` / OpenGL 3.0.
const GL_MAP_READ_BIT: u32 = 0x0001;
const GL_NO_ERROR: u32 = 0;
const GL_BGRA: u32 = 0x80E1;
const GL_UNSIGNED_BYTE: u32 = 0x1401;
const GL_TEXTURE_2D: u32 = 0x0DE1;
const GL_TEXTURE_MIN_FILTER: u32 = 0x2801;
const GL_TEXTURE_MAG_FILTER: u32 = 0x2800;
const GL_LINEAR: i32 = 0x2601;
const GL_TEXTURE_WRAP_S: u32 = 0x2802;
const GL_TEXTURE_WRAP_T: u32 = 0x2803;
const GL_CLAMP_TO_EDGE: i32 = 0x812F;
const GL_RGBA8: i32 = 0x8058;
const GL_RGBA: u32 = 0x1908;
const GL_FRAMEBUFFER: u32 = 0x8D40;
const GL_READ_FRAMEBUFFER: u32 = 0x8CA9;
const GL_COLOR_ATTACHMENT0: u32 = 0x8CE0;
const GL_FRAMEBUFFER_COMPLETE: u32 = 0x8CD5;
const GL_PIXEL_PACK_BUFFER: u32 = 0x88EB;
const GL_STREAM_READ: u32 = 0x88E1;
const GL_PACK_ALIGNMENT: u32 = 0x0D05;
const GL_VERSION: u32 = 0x1F02;
const GL_RENDERER: u32 = 0x1F01;

// Win32 / GDI / WGL constants.
const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
const PFD_DRAW_TO_WINDOW: u32 = 0x0000_0004;
const PFD_SUPPORT_OPENGL: u32 = 0x0000_0020;
const PFD_DOUBLEBUFFER: u32 = 0x0000_0001;
const PFD_TYPE_RGBA: u8 = 0;
const PFD_MAIN_PLANE: u8 = 0;

// WGL_ARB_create_context constants.
const WGL_CONTEXT_MAJOR_VERSION_ARB: c_int = 0x2091;
const WGL_CONTEXT_MINOR_VERSION_ARB: c_int = 0x2092;
const WGL_CONTEXT_PROFILE_MASK_ARB: c_int = 0x9126;
const WGL_CONTEXT_CORE_PROFILE_BIT_ARB: c_int = 0x0000_0001;

// WGL context creation attempts: OpenGL 3.3 core, 3.2 core, then 2.1.
const WGL_CONTEXT_ATTEMPTS: [&[c_int]; 3] = [
    &[
        WGL_CONTEXT_MAJOR_VERSION_ARB,
        3,
        WGL_CONTEXT_MINOR_VERSION_ARB,
        3,
        WGL_CONTEXT_PROFILE_MASK_ARB,
        WGL_CONTEXT_CORE_PROFILE_BIT_ARB,
        0,
    ],
    &[
        WGL_CONTEXT_MAJOR_VERSION_ARB,
        3,
        WGL_CONTEXT_MINOR_VERSION_ARB,
        2,
        WGL_CONTEXT_PROFILE_MASK_ARB,
        WGL_CONTEXT_CORE_PROFILE_BIT_ARB,
        0,
    ],
    &[
        WGL_CONTEXT_MAJOR_VERSION_ARB,
        2,
        WGL_CONTEXT_MINOR_VERSION_ARB,
        1,
        0,
    ],
];

type HINSTANCE = *mut c_void;
type HWND = *mut c_void;
type HDC = *mut c_void;
type HGLRC = *mut c_void;
type HMODULE = *mut c_void;
type HICON = *mut c_void;
type HCURSOR = *mut c_void;
type HBRUSH = *mut c_void;
type HMENU = *mut c_void;
type ATOM = u16;
type BOOL = i32;
type UINT = u32;
type DWORD = u32;
type WORD = u16;
type BYTE = u8;
type LPCWSTR = *const u16;
type LPCSTR = *const c_char;
type WNDPROC = Option<unsafe extern "system" fn(HWND, UINT, usize, isize) -> isize>;

#[repr(C)]
struct WNDCLASSW {
    style: UINT,
    lpfn_wnd_proc: WNDPROC,
    cb_cls_extra: c_int,
    cb_wnd_extra: c_int,
    h_instance: HINSTANCE,
    h_icon: HICON,
    h_cursor: HCURSOR,
    h_br_background: HBRUSH,
    lpsz_menu_name: LPCWSTR,
    lpsz_class_name: LPCWSTR,
}

#[repr(C)]
struct PixelFormatDescriptor {
    n_size: WORD,
    n_version: WORD,
    dw_flags: DWORD,
    i_pixel_type: BYTE,
    c_color_bits: BYTE,
    c_red_bits: BYTE,
    c_red_shift: BYTE,
    c_green_bits: BYTE,
    c_green_shift: BYTE,
    c_blue_bits: BYTE,
    c_blue_shift: BYTE,
    c_alpha_bits: BYTE,
    c_alpha_shift: BYTE,
    c_accum_bits: BYTE,
    c_accum_red_bits: BYTE,
    c_accum_green_bits: BYTE,
    c_accum_blue_bits: BYTE,
    c_accum_alpha_bits: BYTE,
    c_depth_bits: BYTE,
    c_stencil_bits: BYTE,
    c_aux_buffers: BYTE,
    i_layer_type: BYTE,
    b_reserved: BYTE,
    dw_layer_mask: DWORD,
    dw_visible_mask: DWORD,
    dw_damage_mask: DWORD,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassW(lp_wnd_class: *const WNDCLASSW) -> ATOM;
    fn UnregisterClassW(lp_class_name: LPCWSTR, h_instance: HINSTANCE) -> BOOL;
    fn CreateWindowExW(
        dw_ex_style: DWORD,
        lp_class_name: LPCWSTR,
        lp_window_name: LPCWSTR,
        dw_style: DWORD,
        x: c_int,
        y: c_int,
        n_width: c_int,
        n_height: c_int,
        h_wnd_parent: HWND,
        h_menu: HMENU,
        h_instance: HINSTANCE,
        lp_param: *mut c_void,
    ) -> HWND;
    fn DestroyWindow(h_wnd: HWND) -> BOOL;
    fn DefWindowProcW(h_wnd: HWND, msg: UINT, w_param: usize, l_param: isize) -> isize;
    fn GetDC(h_wnd: HWND) -> HDC;
    fn ReleaseDC(h_wnd: HWND, h_dc: HDC) -> c_int;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn ChoosePixelFormat(h_dc: HDC, ppfd: *const PixelFormatDescriptor) -> c_int;
    fn SetPixelFormat(h_dc: HDC, format: c_int, ppfd: *const PixelFormatDescriptor) -> BOOL;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(lp_module_name: LPCWSTR) -> HMODULE;
    fn GetProcAddress(h_module: HMODULE, lp_proc_name: LPCSTR) -> *mut c_void;
}

#[link(name = "opengl32")]
unsafe extern "system" {
    fn wglGetProcAddress(lpsz_proc: LPCSTR) -> *mut c_void;
    fn wglCreateContext(h_dc: HDC) -> HGLRC;
    fn wglMakeCurrent(h_dc: HDC, h_gl_rc: HGLRC) -> BOOL;
    fn wglDeleteContext(h_gl_rc: HGLRC) -> BOOL;
    fn wglGetCurrentContext() -> HGLRC;
}

type GlGetStringFn = unsafe extern "system" fn(u32) -> *const c_uchar;
type GlGetErrorFn = unsafe extern "system" fn() -> u32;
type GlViewportFn = unsafe extern "system" fn(c_int, c_int, c_int, c_int);
type GlPixelStoreiFn = unsafe extern "system" fn(u32, c_int);
type GlGenObjectsFn = unsafe extern "system" fn(c_int, *mut u32);
type GlBindFn = unsafe extern "system" fn(u32, u32);
type GlDeleteObjectsFn = unsafe extern "system" fn(c_int, *const u32);
type GlTexParameteriFn = unsafe extern "system" fn(u32, u32, c_int);
type GlTexImage2DFn =
    unsafe extern "system" fn(u32, c_int, c_int, c_int, c_int, c_int, u32, u32, *const c_void);
type GlFramebufferTexture2DFn = unsafe extern "system" fn(u32, u32, u32, u32, c_int);
type GlCheckFramebufferStatusFn = unsafe extern "system" fn(u32) -> u32;
type GlBufferDataFn = unsafe extern "system" fn(u32, isize, *const c_void, u32);
type GlMapBufferRangeFn = unsafe extern "system" fn(u32, isize, isize, u32) -> *mut c_void;
type GlUnmapBufferFn = unsafe extern "system" fn(u32) -> u8;
type GlReadBufferFn = unsafe extern "system" fn(u32);
type GlReadPixelsFn = unsafe extern "system" fn(c_int, c_int, c_int, c_int, u32, u32, *mut c_void);

/// Loaded OpenGL 1.1 + FBO/PBO entry points for the current WGL context.
#[derive(Clone, Copy)]
struct GlFns {
    get_string: GlGetStringFn,
    get_error: GlGetErrorFn,
    viewport: GlViewportFn,
    pixel_storei: GlPixelStoreiFn,
    read_buffer: GlReadBufferFn,
    read_pixels: GlReadPixelsFn,
    gen_textures: GlGenObjectsFn,
    bind_texture: GlBindFn,
    tex_parameteri: GlTexParameteriFn,
    tex_image_2d: GlTexImage2DFn,
    delete_textures: GlDeleteObjectsFn,
    gen_framebuffers: GlGenObjectsFn,
    bind_framebuffer: GlBindFn,
    delete_framebuffers: GlDeleteObjectsFn,
    framebuffer_texture_2d: GlFramebufferTexture2DFn,
    check_framebuffer_status: GlCheckFramebufferStatusFn,
    gen_buffers: GlGenObjectsFn,
    bind_buffer: GlBindFn,
    buffer_data: GlBufferDataFn,
    delete_buffers: GlDeleteObjectsFn,
    map_buffer_range: GlMapBufferRangeFn,
    unmap_buffer: GlUnmapBufferFn,
}

fn is_invalid_gl_proc(ptr: *mut c_void) -> bool {
    ptr.is_null()
        || ptr as isize == 1
        || ptr as isize == 2
        || ptr as isize == 3
        || ptr as isize == -1
}

/// Resolve a GL function through `wglGetProcAddress`, falling back to
/// `GetProcAddress(opengl32)` for GL 1.1 entry points that some WGL
/// implementations do not return from `wglGetProcAddress`.
fn proc_address(name: &str) -> *mut c_void {
    let Ok(c_name) = CString::new(name) else {
        return ptr::null_mut();
    };
    // SAFETY: a WGL context is current when this runs, and `c_name` is a
    // NUL-terminated symbol name.
    let direct = unsafe { wglGetProcAddress(c_name.as_ptr()) };
    if !is_invalid_gl_proc(direct) {
        return direct;
    }
    // SAFETY: opengl32 is linked into the process; the module name and symbol
    // name are NUL-terminated wide/ANSI strings.
    unsafe {
        let module = GetModuleHandleW(OP_OPENGL32.as_ptr());
        if module.is_null() {
            return ptr::null_mut();
        }
        let fallback = GetProcAddress(module, c_name.as_ptr());
        if is_invalid_gl_proc(fallback) {
            ptr::null_mut()
        } else {
            fallback
        }
    }
}

/// `opengl32.dll` as a NUL-terminated UTF-16 string.
const OP_OPENGL32: [u16; 13] = [
    b'o' as u16,
    b'p' as u16,
    b'e' as u16,
    b'n' as u16,
    b'g' as u16,
    b'l' as u16,
    b'3' as u16,
    b'2' as u16,
    b'.' as u16,
    b'd' as u16,
    b'l' as u16,
    b'l' as u16,
    0,
];

macro_rules! load_gl_fn {
    ($name:literal, $ty:ty) => {{
        let raw = proc_address($name);
        if raw.is_null() {
            return Err(format!(
                "WGL/OpenGL context is missing required symbol {}",
                $name
            ));
        }
        // SAFETY: the address came from WGL/opengl32 for a documented OpenGL
        // entry point; the function pointer type matches the GL specification.
        unsafe { std::mem::transmute::<*mut c_void, $ty>(raw) }
    }};
}

impl GlFns {
    fn load() -> Result<Self, String> {
        Ok(Self {
            get_string: load_gl_fn!("glGetString", GlGetStringFn),
            get_error: load_gl_fn!("glGetError", GlGetErrorFn),
            viewport: load_gl_fn!("glViewport", GlViewportFn),
            pixel_storei: load_gl_fn!("glPixelStorei", GlPixelStoreiFn),
            read_buffer: load_gl_fn!("glReadBuffer", GlReadBufferFn),
            read_pixels: load_gl_fn!("glReadPixels", GlReadPixelsFn),
            gen_textures: load_gl_fn!("glGenTextures", GlGenObjectsFn),
            bind_texture: load_gl_fn!("glBindTexture", GlBindFn),
            tex_parameteri: load_gl_fn!("glTexParameteri", GlTexParameteriFn),
            tex_image_2d: load_gl_fn!("glTexImage2D", GlTexImage2DFn),
            delete_textures: load_gl_fn!("glDeleteTextures", GlDeleteObjectsFn),
            gen_framebuffers: load_gl_fn!("glGenFramebuffers", GlGenObjectsFn),
            bind_framebuffer: load_gl_fn!("glBindFramebuffer", GlBindFn),
            delete_framebuffers: load_gl_fn!("glDeleteFramebuffers", GlDeleteObjectsFn),
            framebuffer_texture_2d: load_gl_fn!("glFramebufferTexture2D", GlFramebufferTexture2DFn),
            check_framebuffer_status: load_gl_fn!(
                "glCheckFramebufferStatus",
                GlCheckFramebufferStatusFn
            ),
            gen_buffers: load_gl_fn!("glGenBuffers", GlGenObjectsFn),
            bind_buffer: load_gl_fn!("glBindBuffer", GlBindFn),
            buffer_data: load_gl_fn!("glBufferData", GlBufferDataFn),
            delete_buffers: load_gl_fn!("glDeleteBuffers", GlDeleteObjectsFn),
            map_buffer_range: load_gl_fn!("glMapBufferRange", GlMapBufferRangeFn),
            unmap_buffer: load_gl_fn!("glUnmapBuffer", GlUnmapBufferFn),
        })
    }

    unsafe fn string(&self, name: u32) -> Option<String> {
        // SAFETY: valid GL enum on the current context.
        let ptr = unsafe { (self.get_string)(name) };
        if ptr.is_null() {
            None
        } else {
            // SAFETY: OpenGL returns a NUL-terminated string valid until the
            // next GL call; it is copied into a String immediately.
            Some(
                unsafe { CStr::from_ptr(ptr.cast::<c_char>()) }
                    .to_string_lossy()
                    .into_owned(),
            )
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn sanitize_dimensions(width: u32, height: u32) -> (u32, u32) {
    (
        width.clamp(MIN_VIEWPORT_DIMENSION, MAX_VIEWPORT_DIMENSION),
        height.clamp(MIN_VIEWPORT_DIMENSION, MAX_VIEWPORT_DIMENSION),
    )
}

fn is_software_gl_renderer(renderer: &str) -> bool {
    let renderer = renderer.to_ascii_lowercase();
    renderer.contains("llvmpipe") || renderer.contains("softpipe") || renderer.contains("swrast")
}

unsafe extern "C" fn gl_get_proc_address(_ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    if name.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: libmpv passes a NUL-terminated GL symbol name.
    let Ok(name) = (unsafe { CStr::from_ptr(name) }).to_str() else {
        return ptr::null_mut();
    };
    proc_address(name)
}

unsafe extern "C" fn wgl_update_callback(ctx: *mut c_void) {
    if ctx.is_null() {
        return;
    }
    // SAFETY: `ctx` is the `UpdateCallback` box leaked in
    // `WindowsRenderer::new`, which stays alive until after the callback is
    // unregistered in `Drop`.
    let callback = unsafe { &*(ctx as *const UpdateCallback) };
    // Never allow a Rust panic to unwind across the FFI boundary into libmpv.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(callback));
}

unsafe fn release_wgl_objects(context: &mut RawWgl) {
    // SAFETY: fields are owned by this struct and were created on this thread.
    unsafe {
        if !context.hglrc.is_null() {
            let _ = wglMakeCurrent(ptr::null_mut(), ptr::null_mut());
            let _ = wglDeleteContext(context.hglrc);
            context.hglrc = ptr::null_mut();
        }
        if !context.hdc.is_null() {
            let _ = ReleaseDC(context.hwnd, context.hdc);
            context.hdc = ptr::null_mut();
        }
        if !context.hwnd.is_null() {
            let _ = DestroyWindow(context.hwnd);
            context.hwnd = ptr::null_mut();
        }
        if !context.class_name.is_empty() {
            let _ = UnregisterClassW(context.class_name.as_ptr(), context.instance);
            context.class_name.clear();
        }
    }
}

/// Owns the hidden window, HDC and WGL context; drops them in reverse order.
struct RawWgl {
    hwnd: HWND,
    hdc: HDC,
    hglrc: HGLRC,
    class_name: Vec<u16>,
    instance: HINSTANCE,
}

impl Drop for RawWgl {
    fn drop(&mut self) {
        // SAFETY: teardown only touches handles owned by this struct.
        unsafe { release_wgl_objects(self) };
    }
}

/// Hidden dummy window + WGL context (kept current on the engine thread for
/// the lifetime of the renderer).
struct WglContext {
    raw: RawWgl,
    fns: GlFns,
    renderer: String,
}

type WglCreateContextAttribsArb = unsafe extern "system" fn(HDC, HGLRC, *const c_int) -> HGLRC;

impl WglContext {
    fn new() -> Result<Self, String> {
        static CLASS_COUNTER: AtomicUsize = AtomicUsize::new(0);

        // SAFETY: GetModuleHandleW(null) returns the current executable module
        // handle, valid for process lifetime.
        let instance = unsafe { GetModuleHandleW(ptr::null()) };
        let class_label = format!(
            "LuminaMpvWglOffscreen_{}_{}",
            std::process::id(),
            CLASS_COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let class_name = wide(&class_label);
        let window_name = wide("Lumina Player mpv offscreen");

        let mut raw = RawWgl {
            hwnd: ptr::null_mut(),
            hdc: ptr::null_mut(),
            hglrc: ptr::null_mut(),
            class_name: Vec::new(),
            instance,
        };

        let window_class = WNDCLASSW {
            style: 0,
            lpfn_wnd_proc: Some(DefWindowProcW),
            cb_cls_extra: 0,
            cb_wnd_extra: 0,
            h_instance: instance,
            h_icon: ptr::null_mut(),
            h_cursor: ptr::null_mut(),
            h_br_background: ptr::null_mut(),
            lpsz_menu_name: ptr::null(),
            lpsz_class_name: class_name.as_ptr(),
        };
        // SAFETY: `window_class` and its class name string live for the call.
        let atom = unsafe { RegisterClassW(&window_class) };
        if atom == 0 {
            return Err(format!(
                "RegisterClassW for the offscreen WGL window failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        raw.class_name = class_name;

        // SAFETY: the registered class name is valid UTF-16, the window is
        // created hidden (no WS_VISIBLE) and owned by `raw` until destroyed.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                raw.class_name.as_ptr(),
                window_name.as_ptr(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                32,
                32,
                ptr::null_mut(),
                ptr::null_mut(),
                instance,
                ptr::null_mut(),
            )
        };
        if hwnd.is_null() {
            return Err(format!(
                "CreateWindowExW for the offscreen WGL window failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        raw.hwnd = hwnd;

        // SAFETY: `hwnd` is a live window handle owned by `raw`.
        let hdc = unsafe { GetDC(hwnd) };
        if hdc.is_null() {
            return Err("GetDC failed for the offscreen WGL window".to_string());
        }
        raw.hdc = hdc;

        let pfd = PixelFormatDescriptor {
            n_size: std::mem::size_of::<PixelFormatDescriptor>() as WORD,
            n_version: 1,
            dw_flags: PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER,
            i_pixel_type: PFD_TYPE_RGBA,
            c_color_bits: 32,
            c_red_bits: 0,
            c_red_shift: 0,
            c_green_bits: 0,
            c_green_shift: 0,
            c_blue_bits: 0,
            c_blue_shift: 0,
            c_alpha_bits: 8,
            c_alpha_shift: 0,
            c_accum_bits: 0,
            c_accum_red_bits: 0,
            c_accum_green_bits: 0,
            c_accum_blue_bits: 0,
            c_accum_alpha_bits: 0,
            c_depth_bits: 24,
            c_stencil_bits: 8,
            c_aux_buffers: 0,
            i_layer_type: PFD_MAIN_PLANE,
            b_reserved: 0,
            dw_layer_mask: 0,
            dw_visible_mask: 0,
            dw_damage_mask: 0,
        };
        // SAFETY: `hdc` is valid and `pfd` is a properly initialized
        // PIXELFORMATDESCRIPTOR for the duration of both calls.
        let format = unsafe { ChoosePixelFormat(hdc, &pfd) };
        if format == 0 {
            return Err(format!(
                "ChoosePixelFormat failed for the offscreen WGL window: {}",
                std::io::Error::last_os_error()
            ));
        }
        // SAFETY: same as above; SetPixelFormat may only be called once for
        // this newly created hidden window's DC.
        if unsafe { SetPixelFormat(hdc, format, &pfd) } == 0 {
            return Err(format!(
                "SetPixelFormat failed for the offscreen WGL window: {}",
                std::io::Error::last_os_error()
            ));
        }

        // Create a legacy context first so wglGetProcAddress can resolve
        // wglCreateContextAttribsARB, then replace it with a modern context
        // when the driver supports one.
        // SAFETY: `hdc` is a valid device context; returned context is owned.
        let legacy = unsafe { wglCreateContext(hdc) };
        if legacy.is_null() {
            return Err("wglCreateContext failed for the offscreen WGL window".to_string());
        }
        raw.hglrc = legacy;
        // SAFETY: `hdc` and `legacy` are valid and this runs on the engine
        // thread that owns the renderer.
        if unsafe { wglMakeCurrent(hdc, legacy) } == 0 {
            return Err("wglMakeCurrent failed for the offscreen WGL context".to_string());
        }

        let create_attribs = proc_address("wglCreateContextAttribsARB");
        if !create_attribs.is_null() {
            // SAFETY: non-null address came from WGL for
            // wglCreateContextAttribsARB; the signature matches the extension.
            let create_attribs: WglCreateContextAttribsArb = unsafe {
                std::mem::transmute::<*mut c_void, WglCreateContextAttribsArb>(create_attribs)
            };
            let mut modern = ptr::null_mut();
            for attributes in WGL_CONTEXT_ATTEMPTS {
                // SAFETY: `hdc` is valid, `attributes` is a NUL-terminated
                // attribute list, and `legacy` is the current share context.
                let candidate = unsafe { create_attribs(hdc, legacy, attributes.as_ptr()) };
                if !candidate.is_null() {
                    modern = candidate;
                    break;
                }
            }
            if !modern.is_null() {
                // SAFETY: both contexts are valid; `modern` was created on
                // `hdc` and is made current before deleting the legacy context.
                unsafe {
                    if wglMakeCurrent(hdc, modern) == 0 {
                        let _ = wglDeleteContext(modern);
                        return Err("wglMakeCurrent failed for the modern WGL context".to_string());
                    }
                    let _ = wglDeleteContext(legacy);
                    raw.hglrc = modern;
                }
            }
        }

        // SAFETY: a WGL context is current on this thread; the returned handle
        // must be non-null.
        let current = unsafe { wglGetCurrentContext() };
        if current.is_null() {
            return Err("wglGetCurrentContext returned null after context creation".to_string());
        }

        let fns = GlFns::load()?;
        // SAFETY: `fns` entry points are loaded and the WGL context is current.
        let version = unsafe { fns.string(GL_VERSION) };
        let renderer = unsafe { fns.string(GL_RENDERER) }.unwrap_or_default();
        let version =
            version.ok_or_else(|| "offscreen WGL context did not expose GL_VERSION".to_string())?;
        tracing::debug!(?version, ?renderer, "offscreen WGL OpenGL context ready");
        Ok(Self { raw, fns, renderer })
    }

    fn loader(&self) -> &GlFns {
        &self.fns
    }

    fn renderer(&self) -> &str {
        &self.renderer
    }

    fn make_current(&self) {
        // SAFETY: `hdc` and `hglrc` are owned by this context and this runs on
        // the thread that created it.
        unsafe {
            let _ = wglMakeCurrent(self.raw.hdc, self.raw.hglrc);
        }
    }
}

/// Offscreen FBO, color texture and two pixel-pack buffers for readback.
struct GlResources {
    width: u32,
    height: u32,
    fbo: u32,
    texture: u32,
    pbos: [u32; 2],
    byte_len: usize,
    fns: GlFns,
}

impl GlResources {
    fn new(width: u32, height: u32, fns: &GlFns) -> Result<Self, String> {
        let byte_len = width as usize * 4 * height as usize;
        let fns = *fns;
        let mut fbo: u32 = 0;
        let mut texture: u32 = 0;
        let mut pbos: [u32; 2] = [0, 0];
        // SAFETY: every call runs on the engine thread with the WGL context
        // current; generated object names are owned by this struct.
        unsafe {
            (fns.gen_framebuffers)(1, &mut fbo);
            (fns.gen_textures)(1, &mut texture);
            (fns.bind_texture)(GL_TEXTURE_2D, texture);
            (fns.tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
            (fns.tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
            (fns.tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
            (fns.tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
            (fns.tex_image_2d)(
                GL_TEXTURE_2D,
                0,
                GL_RGBA8,
                width as c_int,
                height as c_int,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                ptr::null(),
            );
            (fns.bind_framebuffer)(GL_FRAMEBUFFER, fbo);
            (fns.framebuffer_texture_2d)(
                GL_FRAMEBUFFER,
                GL_COLOR_ATTACHMENT0,
                GL_TEXTURE_2D,
                texture,
                0,
            );
            let status = (fns.check_framebuffer_status)(GL_FRAMEBUFFER);
            if status != GL_FRAMEBUFFER_COMPLETE {
                (fns.bind_framebuffer)(GL_FRAMEBUFFER, 0);
                (fns.delete_framebuffers)(1, &fbo);
                (fns.delete_textures)(1, &texture);
                return Err(format!(
                    "offscreen framebuffer incomplete (status 0x{status:x})"
                ));
            }
            (fns.gen_buffers)(2, pbos.as_mut_ptr());
            for pbo in pbos {
                (fns.bind_buffer)(GL_PIXEL_PACK_BUFFER, pbo);
                (fns.buffer_data)(
                    GL_PIXEL_PACK_BUFFER,
                    byte_len as isize,
                    ptr::null(),
                    GL_STREAM_READ,
                );
            }
            (fns.bind_buffer)(GL_PIXEL_PACK_BUFFER, 0);
            (fns.bind_framebuffer)(GL_FRAMEBUFFER, 0);
            (fns.pixel_storei)(GL_PACK_ALIGNMENT, 1);
        }
        tracing::debug!(width, height, "allocated WGL offscreen FBO and double PBOs");
        Ok(Self {
            width,
            height,
            fbo,
            texture,
            pbos,
            byte_len,
            fns,
        })
    }
}

impl Drop for GlResources {
    fn drop(&mut self) {
        // SAFETY: the WGL context is current on this thread; all object names
        // were generated by this struct's context.
        unsafe {
            let fns = self.fns;
            (fns.bind_buffer)(GL_PIXEL_PACK_BUFFER, 0);
            (fns.bind_framebuffer)(GL_FRAMEBUFFER, 0);
            (fns.delete_buffers)(2, self.pbos.as_ptr());
            (fns.delete_framebuffers)(1, &self.fbo);
            (fns.delete_textures)(1, &self.texture);
        }
    }
}

/// State of an in-flight asynchronous readback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PendingFrame {
    pbo_index: usize,
    width: u32,
    height: u32,
}

/// Pure double-PBO scheduling state: alternates the next PBO between 0 and 1,
/// tracks the in-flight readback and its target size.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct PboState {
    next_pbo: usize,
    pending: Option<PendingFrame>,
}

impl PboState {
    fn next_index(&self) -> usize {
        self.next_pbo
    }

    fn commit_readback(&mut self, width: u32, height: u32) {
        debug_assert!(
            self.pending.is_none(),
            "render must publish/discard the previous readback before starting another"
        );
        let pbo_index = self.next_pbo;
        self.next_pbo = 1 - self.next_pbo;
        self.pending = Some(PendingFrame {
            pbo_index,
            width,
            height,
        });
    }

    fn take_pending(&mut self) -> Option<PendingFrame> {
        self.pending.take()
    }

    fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    fn pending_is_current(&self, width: u32, height: u32) -> bool {
        self.pending
            .is_some_and(|pending| pending.width == width && pending.height == height)
    }

    /// Drop any pending readback and restart from PBO 0 (used after a resize
    /// swaps in newly allocated PBOs).
    fn reset(&mut self) {
        self.pending = None;
        self.next_pbo = 0;
    }
}

fn render_param(type_: sys::mpv_render_param_type, data: *mut c_void) -> sys::mpv_render_param {
    sys::mpv_render_param { type_, data }
}

/// Windows WGL/OpenGL renderer for libmpv.
pub struct WindowsRenderer<'a> {
    // Field order is significant for Drop: GL objects first, then the mpv
    // render context (needs the GL context current), then the callback box,
    // then WGL itself.
    resources: Option<GlResources>,
    ctx: *mut sys::mpv_render_context,
    callback: *mut UpdateCallback,
    _marker: PhantomData<&'a Mpv>,
    gl_ctx: WglContext,
    width: u32,
    height: u32,
    pbo: PboState,
}

impl<'a> WindowsRenderer<'a> {
    /// Create the hidden WGL context, FBO/PBO resources and libmpv's OpenGL
    /// render context. `on_update` is invoked from mpv whenever a new frame or
    /// a redraw is needed (must not call mpv APIs).
    ///
    /// # Safety
    /// The caller must keep `mpv` alive and drop this renderer before `mpv`.
    pub unsafe fn new(
        mpv: &'a Mpv,
        width: u32,
        height: u32,
        on_update: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let (width, height) = sanitize_dimensions(width, height);
        let gl_ctx = WglContext::new()?;
        // Mesa software rasterizers running through WGL can intermittently
        // render black frames with mpv's default RGBA16F intermediate FBO;
        // use an 8-bit intermediate format there while hardware drivers keep
        // the default high-precision format (same mitigation as EGL).
        if is_software_gl_renderer(gl_ctx.renderer()) {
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
        let resources = GlResources::new(width, height, gl_ctx.loader())?;
        let mut init_params = sys::mpv_opengl_init_params {
            get_proc_address: Some(gl_get_proc_address),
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
        // SAFETY: valid mpv handle; `params` is terminated and its pointed-to
        // structures stay alive for the call.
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
                Some(wgl_update_callback),
                callback.cast::<c_void>(),
            );
        }
        Ok(Self {
            resources: Some(resources),
            ctx,
            callback,
            _marker: PhantomData,
            gl_ctx,
            width,
            height,
            pbo: PboState::default(),
        })
    }

    fn report_swap(&self) {
        if !self.ctx.is_null() {
            // SAFETY: `ctx` is a live render context until dropped.
            unsafe { sys::mpv_render_context_report_swap(self.ctx) };
        }
    }

    pub fn kind(&self) -> &'static str {
        "wgl-pbo"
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
        let resources = GlResources::new(width, height, self.gl_ctx.loader())?;
        self.resources = Some(resources);
        self.width = width;
        self.height = height;
        if self.pbo.take_pending().is_some() {
            // Complete the swap for the discarded in-flight frame so mpv does
            // not stall waiting for the previous readback to be acknowledged.
            self.report_swap();
        }
        self.pbo.reset();
        Ok(())
    }

    pub fn has_pending(&self) -> bool {
        self.pbo.has_pending()
    }

    /// Advance the libmpv render API update state and return its flags.
    pub fn update(&mut self) -> u64 {
        if self.ctx.is_null() {
            return 0;
        }
        // SAFETY: `ctx` is a live render context until dropped, and this is
        // called on the engine thread with the WGL context current.
        unsafe { sys::mpv_render_context_update(self.ctx) }
    }

    /// Discard an in-flight PBO readback without publishing it. The swap is
    /// still reported so mpv does not stall waiting for the readback
    /// acknowledgement.
    pub fn discard_pending(&mut self) {
        if self.pbo.take_pending().is_some() {
            self.report_swap();
        }
    }

    /// Publish the frame whose asynchronous readback was previously issued.
    pub fn flush_pending(
        &mut self,
        frames: &FrameExchange,
        notify: &mut dyn FnMut(u64),
    ) -> Result<(), String> {
        let Some(resources) = self.resources.as_ref() else {
            if self.pbo.take_pending().is_some() {
                self.report_swap();
            }
            return Ok(());
        };
        if !self.pbo.has_pending() {
            return Ok(());
        }
        if !self
            .pbo
            .pending_is_current(resources.width, resources.height)
        {
            // Target was resized while this readback was in flight.
            let _ = self.pbo.take_pending();
            self.report_swap();
            return Ok(());
        }
        let Some(pending) = self.pbo.take_pending() else {
            return Ok(());
        };
        let byte_len = resources.byte_len;
        let fns = resources.fns;
        let pbo = resources.pbos[pending.pbo_index];
        // SAFETY: `pbo` has `byte_len` bytes allocated and holds the completed
        // glReadPixels result; the mapping is copied before being released.
        let pixels = unsafe {
            (fns.bind_buffer)(GL_PIXEL_PACK_BUFFER, pbo);
            let mapped =
                (fns.map_buffer_range)(GL_PIXEL_PACK_BUFFER, 0, byte_len as isize, GL_MAP_READ_BIT);
            if mapped.is_null() {
                (fns.bind_buffer)(GL_PIXEL_PACK_BUFFER, 0);
                self.report_swap();
                return Err("glMapBufferRange returned null during PBO readback".to_string());
            }
            // SAFETY: the completed PBO mapping exposes `byte_len` initialized
            // BGRA bytes; the slice is copied before the mapping is released.
            let mapped_bytes = std::slice::from_raw_parts(mapped.cast::<u8>(), byte_len);
            let pixels = frames.acquire_buffer_from_slice(mapped_bytes);
            (fns.unmap_buffer)(GL_PIXEL_PACK_BUFFER);
            (fns.bind_buffer)(GL_PIXEL_PACK_BUFFER, 0);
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
    /// the frame just rendered once its transfer completes.
    pub fn render(
        &mut self,
        frames: &FrameExchange,
        notify: &mut dyn FnMut(u64),
    ) -> Result<(), String> {
        self.flush_pending(frames, notify)?;
        let Some(resources) = self.resources.as_ref() else {
            return Ok(());
        };
        let width = resources.width;
        let height = resources.height;
        let fbo = resources.fbo;
        let fns = resources.fns;

        {
            // SAFETY: FBO id and dimensions belong to the current WGL context.
            unsafe {
                (fns.bind_framebuffer)(GL_FRAMEBUFFER, fbo);
                (fns.viewport)(0, 0, width as c_int, height as c_int);
            }
            let mut fbo_param = sys::mpv_opengl_fbo {
                fbo: fbo as c_int,
                w: width as c_int,
                h: height as c_int,
                internal_format: GL_RGBA8,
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

        let current_pbo = self.pbo.next_index();
        let pbo = resources.pbos[current_pbo];
        // SAFETY: `pbo` is one of our two sized PBOs; `fbo` contains the
        // freshly rendered frame. Bind both as READ_FRAMEBUFFER and
        // PIXEL_PACK_BUFFER so the DMA copy runs asynchronously.
        unsafe {
            // Clear any stale error so we only observe errors from this block.
            while (fns.get_error)() != GL_NO_ERROR {}
            (fns.bind_framebuffer)(GL_READ_FRAMEBUFFER, fbo);
            (fns.read_buffer)(GL_COLOR_ATTACHMENT0);
            (fns.bind_buffer)(GL_PIXEL_PACK_BUFFER, pbo);
            (fns.read_pixels)(
                0,
                0,
                width as c_int,
                height as c_int,
                GL_BGRA,
                GL_UNSIGNED_BYTE,
                ptr::null_mut(),
            );
            let error = (fns.get_error)();
            (fns.bind_buffer)(GL_PIXEL_PACK_BUFFER, 0);
            (fns.bind_framebuffer)(GL_READ_FRAMEBUFFER, 0);
            if error != GL_NO_ERROR {
                self.report_swap();
                return Err(format!(
                    "glReadPixels into PBO failed (GL error 0x{error:x})"
                ));
            }
        }

        self.pbo.commit_readback(width, height);
        Ok(())
    }
}

impl EngineRenderer for WindowsRenderer<'_> {
    fn renderer_kind(&self) -> RendererKind {
        RENDERER_KIND
    }

    fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        WindowsRenderer::resize(self, width, height)
    }

    fn render(
        &mut self,
        frames: &FrameExchange,
        notify: &mut dyn FnMut(u64),
    ) -> Result<(), String> {
        WindowsRenderer::render(self, frames, notify)
    }

    fn flush_pending(
        &mut self,
        frames: &FrameExchange,
        notify: &mut dyn FnMut(u64),
    ) -> Result<(), String> {
        WindowsRenderer::flush_pending(self, frames, notify)
    }

    fn has_pending(&self) -> bool {
        WindowsRenderer::has_pending(self)
    }

    fn discard_pending(&mut self) {
        WindowsRenderer::discard_pending(self);
    }

    fn update(&mut self) -> u64 {
        WindowsRenderer::update(self)
    }
}

impl Drop for WindowsRenderer<'_> {
    fn drop(&mut self) {
        // Preserve the required teardown order: GL objects while the WGL
        // context is current, unregister the mpv update callback, free the
        // mpv render context, then release the callback allocation. `gl_ctx`
        // is the last field and drops afterwards, destroying the WGL context
        // and hidden window.
        self.gl_ctx.make_current();
        self.resources = None;
        // SAFETY: `ctx`/`callback` are owned and non-null or already cleared;
        // the callback is unregistered before its allocation is freed.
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
    fn renderer_kind_is_dedicated_wgl_pbo_gpu_variant() {
        assert_eq!(RENDERER_KIND, RendererKind::WglPbo);
        assert_eq!(RENDERER_KIND.label(), "WGL/OpenGL (FBO + double PBO)");
        assert!(RENDERER_KIND.is_gpu());
        assert_ne!(RENDERER_KIND, RendererKind::EglPbo);
    }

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
    fn software_gl_renderer_detection_matches_mesa_software_names() {
        assert!(is_software_gl_renderer("llvmpipe (LLVM 17.0.6, 256 bits)"));
        assert!(is_software_gl_renderer("softpipe"));
        assert!(is_software_gl_renderer("Mesa SWRAST"));
        assert!(!is_software_gl_renderer("NVIDIA GeForce RTX 4070"));
        assert!(!is_software_gl_renderer("Intel(R) UHD Graphics"));
        assert!(!is_software_gl_renderer(""));
    }

    #[test]
    fn wgl_context_attempts_prefer_core_profiles_and_terminate() {
        assert_eq!(WGL_CONTEXT_ATTEMPTS.len(), 3);
        for attempt in WGL_CONTEXT_ATTEMPTS {
            assert_eq!(attempt.last(), Some(&0));
            assert_eq!(attempt.first(), Some(&WGL_CONTEXT_MAJOR_VERSION_ARB));
        }
        assert_eq!(WGL_CONTEXT_ATTEMPTS[0][1], 3);
        assert_eq!(WGL_CONTEXT_ATTEMPTS[0][3], 3);
        assert_eq!(WGL_CONTEXT_ATTEMPTS[0][5], WGL_CONTEXT_CORE_PROFILE_BIT_ARB);
    }

    #[test]
    fn pbo_state_machine_alternates_buffers_and_tracks_readiness() {
        let mut state = PboState::default();
        assert_eq!(state.next_index(), 0);
        assert!(!state.has_pending());
        assert!(!state.pending_is_current(640, 360));

        state.commit_readback(640, 360);
        assert!(state.has_pending());
        assert!(state.pending_is_current(640, 360));
        assert!(!state.pending_is_current(1280, 720));

        let first = state.take_pending().expect("first pending frame");
        assert_eq!(
            first,
            PendingFrame {
                pbo_index: 0,
                width: 640,
                height: 360,
            }
        );
        assert!(!state.has_pending());

        state.commit_readback(640, 360);
        let second = state.take_pending().expect("second pending frame");
        assert_eq!(second.pbo_index, 1);

        state.commit_readback(800, 600);
        // Resize reset drops the outstanding frame and restarts at PBO 0.
        state.reset();
        assert!(!state.has_pending());
        assert_eq!(state.next_index(), 0);
        state.commit_readback(320, 180);
        assert_eq!(state.take_pending().expect("resized frame").pbo_index, 0);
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
        let result = std::panic::catch_unwind(|| unsafe { wgl_update_callback(ptr) });
        // SAFETY: reclaim the box leaked above.
        unsafe { drop(Box::from_raw(ptr.cast::<UpdateCallback>())) };
        assert!(result.is_ok());
        assert!(ran.load(Ordering::SeqCst));
    }

    #[test]
    fn gl_get_proc_address_handles_null_and_unknown_symbols() {
        // SAFETY: null pointer arguments must be rejected without dereference.
        let null_ctx = unsafe { gl_get_proc_address(ptr::null_mut(), ptr::null()) };
        assert!(null_ctx.is_null());
        // SAFETY: NUL-terminated symbol name; resolving without a current GL
        // context yields null rather than panicking.
        let missing =
            unsafe { gl_get_proc_address(ptr::null_mut(), c"lumina_not_a_gl_symbol".as_ptr()) };
        assert!(missing.is_null());
    }

    #[test]
    fn wgl_context_creation_succeeds_or_fails_gracefully() {
        // On headless/CI Windows hosts without a GL 2.1+ device driver this
        // may fail cleanly (GDI Generic lacks FBO/PBO symbols); either outcome
        // is acceptable as long as it does not panic or leak a window/context.
        match WglContext::new() {
            Ok(context) => {
                assert!(!context.raw.hwnd.is_null());
                assert!(!context.raw.hdc.is_null());
                assert!(!context.raw.hglrc.is_null());
                assert!(!context.raw.class_name.is_empty());
                let _ = context.renderer();
            }
            Err(error) => assert!(!error.is_empty()),
        }
    }
}
