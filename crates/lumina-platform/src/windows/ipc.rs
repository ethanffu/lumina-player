//! Windows named-pipe single-instance IPC transport.
//!
//! Implements the same public contract as the Unix transport in
//! `crate::ipc` on top of per-user named pipes:
//!
//! * primary binds `\\.\pipe\lumina-player-<user SID>` (override with
//!   `LUMINA_PIPE`), with an owner-only DACL and
//!   `FILE_FLAG_FIRST_PIPE_INSTANCE` for atomic single-instance election;
//! * secondary invocations forward one newline-terminated JSON
//!   [`IpcRequest`] line and read the `OK` / `ERR <message>` reply;
//! * every client is handled on a worker thread with bounded concurrency and
//!   overlapped I/O timeouts, and the listener stops promptly on `shutdown`;
//! * `LUMINA_NO_IPC` disables the default bind/forward/probe entry points;
//! * launch-only CLI flags are rejected by the handler wrapper, matching the
//!   app-level defensive rejection and returning an `ERR` reply.

use std::ffi::c_void;
use std::io;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_NO_DATA, ERROR_PIPE_CONNECTED,
    ERROR_SEM_TIMEOUT, ERROR_TIMEOUT, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE, HLOCAL,
    INVALID_HANDLE_VALUE, LocalFree, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, FlushFileBuffers,
    OPEN_EXISTING, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    WaitNamedPipeW,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, INFINITE, OpenProcessToken, ResetEvent, SetEvent,
    WaitForMultipleObjects, WaitForSingleObject,
};

use crate::ipc::{IpcError, IpcRequest};
use crate::windows::ipc_logic;

/// Request handler invoked on the primary instance.
pub type RequestHandler = Box<dyn Fn(IpcRequest) -> Result<(), String> + Send + 'static>;

/// Primary-instance named-pipe listener.
///
/// Requests can be consumed either through [`IpcServer::requests`] or through
/// a handler closure passed to [`IpcServer::bind_with_handler`].
pub struct IpcServer {
    pipe_name: String,
    requests: Receiver<IpcRequest>,
    stop: Arc<StopEvent>,
    thread: Option<JoinHandle<()>>,
}

struct OwnedHandle(HANDLE);

// SAFETY: Windows kernel handles are valid to use/close from any thread.
unsafe impl Send for OwnedHandle {}

impl OwnedHandle {
    fn from_raw(handle: HANDLE) -> Option<Self> {
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            None
        } else {
            Some(Self(handle))
        }
    }

    fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            // SAFETY: this handle is owned by this value and closed once.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

struct LocalMemory(*mut c_void);

impl Drop for LocalMemory {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: pointer came from a Win32 API allocating with LocalAlloc.
            unsafe {
                LocalFree(self.0 as HLOCAL);
            }
        }
    }
}

struct StopEvent {
    handle: OwnedHandle,
}

// SAFETY: SetEvent/waiting on a kernel event handle is thread-safe.
unsafe impl Sync for StopEvent {}

impl StopEvent {
    fn new() -> io::Result<Arc<Self>> {
        let event = unsafe { CreateEventW(null(), 1, 0, null()) };
        let handle = OwnedHandle::from_raw(event).ok_or_else(last_os_error)?;
        Ok(Arc::new(Self { handle }))
    }

    fn raw(&self) -> HANDLE {
        self.handle.raw()
    }

    fn signal(&self) {
        // SAFETY: event handle is valid for the lifetime of self.
        unsafe {
            SetEvent(self.handle.raw());
        }
    }
}

struct PipeSecurity {
    attrs: SECURITY_ATTRIBUTES,
    descriptor: *mut c_void,
}

impl PipeSecurity {
    fn for_sid(sid: Option<&str>) -> io::Result<Self> {
        let Some(sid) = sid else {
            return Ok(Self {
                attrs: SECURITY_ATTRIBUTES {
                    nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                    lpSecurityDescriptor: null_mut(),
                    bInheritHandle: 0,
                },
                descriptor: null_mut(),
            });
        };
        let sddl: Vec<u16> = format!("D:P(A;;GA;;;{sid})")
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut descriptor: *mut c_void = null_mut();
        // SAFETY: sddl is NUL-terminated and descriptor is freed by Drop.
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                null_mut(),
            )
        };
        if ok == 0 {
            return Err(last_os_error());
        }
        Ok(Self {
            attrs: SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor,
                bInheritHandle: 0,
            },
            descriptor,
        })
    }

    fn as_ptr(&self) -> *const SECURITY_ATTRIBUTES {
        &self.attrs
    }
}

impl Drop for PipeSecurity {
    fn drop(&mut self) {
        if !self.descriptor.is_null() {
            // SAFETY: descriptor came from the SDDL conversion API.
            unsafe {
                LocalFree(self.descriptor as HLOCAL);
            }
        }
    }
}

fn last_os_error() -> io::Error {
    // SAFETY: GetLastError has no preconditions.
    let code = unsafe { GetLastError() };
    io::Error::from_raw_os_error(code as i32)
}

fn to_wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn create_event() -> io::Result<OwnedHandle> {
    // SAFETY: default security attributes and an unnamed manual-reset event.
    let event = unsafe { CreateEventW(null(), 1, 0, null()) };
    OwnedHandle::from_raw(event).ok_or_else(last_os_error)
}

fn disabled_error() -> IpcError {
    IpcError::Io(io::Error::new(
        io::ErrorKind::Unsupported,
        "single-instance IPC disabled by LUMINA_NO_IPC",
    ))
}

fn ipc_disabled_now() -> bool {
    ipc_logic::ipc_disabled(std::env::var_os(ipc_logic::ENV_NO_IPC).as_deref())
}

/// Resolve the default per-user pipe name and, when available, the SID string
/// used for the owner-only pipe DACL.
fn resolve_default_pipe() -> Result<(String, Option<String>), IpcError> {
    let sid = current_user_sid_string();
    let override_raw = std::env::var_os(ipc_logic::ENV_PIPE);
    let override_ref = override_raw.as_deref().filter(|value| !value.is_empty());
    let identity = if override_ref.is_some() {
        None
    } else if let Some(sid) = sid.as_deref() {
        Some(sid.to_string())
    } else {
        Some(fallback_user_identity().ok_or_else(|| {
            IpcError::Io(io::Error::new(
                io::ErrorKind::NotFound,
                "unable to determine current Windows user identity for IPC pipe",
            ))
        })?)
    };
    let name = ipc_logic::resolve_pipe_name(override_ref, identity.as_deref())
        .map_err(|message| IpcError::Io(io::Error::other(message)))?;
    Ok((name, sid))
}

/// Default pipe path: `\\.\pipe\lumina-player-<SID>`, overridable through
/// `LUMINA_PIPE`.
pub fn pipe_name() -> Result<String, IpcError> {
    resolve_default_pipe().map(|(name, _)| name)
}

fn fallback_user_identity() -> Option<String> {
    let user = std::env::var("USERNAME")
        .ok()
        .filter(|value| !value.is_empty())?;
    let domain = std::env::var("USERDOMAIN")
        .ok()
        .filter(|value| !value.is_empty());
    Some(match domain {
        Some(domain) => format!("{domain}\\{user}"),
        None => user,
    })
}

fn current_user_sid_string() -> Option<String> {
    // SAFETY: every Win32 handle allocated below is wrapped in OwnedHandle or
    // LocalMemory before any early return; buffers are sized from API output.
    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let token = OwnedHandle::from_raw(token)?;

        let mut needed = 0u32;
        let _ = GetTokenInformation(token.raw(), TokenUser, null_mut(), 0, &mut needed);
        if needed == 0 {
            return None;
        }
        let words = (needed as usize).div_ceil(std::mem::size_of::<usize>());
        let mut buffer = vec![0usize; words];
        let mut returned = 0u32;
        let ok = GetTokenInformation(
            token.raw(),
            TokenUser,
            buffer.as_mut_ptr().cast(),
            needed,
            &mut returned,
        );
        if ok == 0 || (needed as usize) < std::mem::size_of::<TOKEN_USER>() {
            return None;
        }
        let user = &*(buffer.as_ptr() as *const TOKEN_USER);
        let mut sid_string: *mut u16 = null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut sid_string) == 0 {
            return None;
        }
        let _sid_guard = LocalMemory(sid_string as *mut c_void);
        let mut len = 0usize;
        while *sid_string.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(sid_string, len);
        Some(String::from_utf16_lossy(slice))
    }
}

fn create_pipe_instance(
    pipe_name_wide: &[u16],
    security: &PipeSecurity,
    first: bool,
) -> io::Result<OwnedHandle> {
    let mut open_mode = PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED;
    if first {
        open_mode |= FILE_FLAG_FIRST_PIPE_INSTANCE;
    }
    let pipe_mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
    let buffer_size = (ipc_logic::MAX_IPC_LINE_BYTES + 4096) as u32;
    // SAFETY: name and security attributes are valid for the call.
    let handle = unsafe {
        CreateNamedPipeW(
            pipe_name_wide.as_ptr(),
            open_mode,
            pipe_mode,
            PIPE_UNLIMITED_INSTANCES,
            buffer_size,
            buffer_size,
            0,
            security.as_ptr(),
        )
    };
    OwnedHandle::from_raw(handle).ok_or_else(last_os_error)
}

fn open_client_pipe(pipe_name_wide: &[u16], overlapped: bool) -> io::Result<OwnedHandle> {
    let flags = if overlapped { FILE_FLAG_OVERLAPPED } else { 0 };
    // SAFETY: name is NUL-terminated and no security attributes are needed for
    // the client side.
    let handle = unsafe {
        CreateFileW(
            pipe_name_wide.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            0,
            null(),
            OPEN_EXISTING,
            flags,
            null_mut(),
        )
    };
    OwnedHandle::from_raw(handle).ok_or_else(last_os_error)
}

fn probe_pipe(pipe_name_wide: &[u16]) -> ipc_logic::ProbeDisposition {
    match open_client_pipe(pipe_name_wide, false) {
        Ok(handle) => {
            drop(handle);
            ipc_logic::ProbeDisposition::Live
        }
        Err(err) => ipc_logic::classify_probe_result(err.raw_os_error()),
    }
}

fn create_first_instance(pipe_name: &str, sid: Option<&str>) -> Result<OwnedHandle, IpcError> {
    let wide = to_wide(pipe_name);
    let security = PipeSecurity::for_sid(sid).map_err(IpcError::Io)?;
    match create_pipe_instance(&wide, &security, true) {
        Ok(handle) => Ok(handle),
        Err(err) => match ipc_logic::classify_bind_error(err.raw_os_error()) {
            ipc_logic::BindDisposition::Io => Err(IpcError::Io(err)),
            ipc_logic::BindDisposition::AlreadyRunning => match probe_pipe(&wide) {
                ipc_logic::ProbeDisposition::Gone => {
                    // The pipe disappeared between creation and probe; try once more.
                    match create_pipe_instance(&wide, &security, true) {
                        Ok(handle) => Ok(handle),
                        Err(retry_err) => {
                            match ipc_logic::classify_bind_error(retry_err.raw_os_error()) {
                                ipc_logic::BindDisposition::AlreadyRunning => {
                                    Err(IpcError::AlreadyRunning)
                                }
                                ipc_logic::BindDisposition::Io => Err(IpcError::Io(retry_err)),
                            }
                        }
                    }
                }
                // A reachable, busy, protected or otherwise unresolved pipe
                // object means we must not start a second primary.
                ipc_logic::ProbeDisposition::Live | ipc_logic::ProbeDisposition::Io => {
                    Err(IpcError::AlreadyRunning)
                }
            },
        },
    }
}

fn reset_overlapped(overlapped: &mut OVERLAPPED) {
    let event = overlapped.hEvent;
    *overlapped = OVERLAPPED {
        hEvent: event,
        ..Default::default()
    };
    // SAFETY: event handle is valid for the connection/listener lifetime.
    unsafe {
        ResetEvent(event);
    }
}

/// Wait for an overlapped operation that returned `ERROR_IO_PENDING`.
fn wait_overlapped(
    handle: HANDLE,
    overlapped: &mut OVERLAPPED,
    timeout_ms: u32,
    stop: Option<&StopEvent>,
) -> io::Result<u32> {
    if let Some(stop) = stop {
        let handles = [stop.raw(), overlapped.hEvent];
        // SAFETY: handles array contains two valid kernel handles.
        let wait = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, timeout_ms) };
        match wait {
            WAIT_OBJECT_0 => {
                // SAFETY: cancel the pending overlapped operation and wait for
                // its completion before the stack OVERLAPPED goes away.
                unsafe {
                    CancelIoEx(handle, overlapped);
                    let mut transferred = 0u32;
                    let _ = GetOverlappedResult(handle, overlapped, &mut transferred, 1);
                }
                Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "IPC operation cancelled by shutdown",
                ))
            }
            value if value == WAIT_OBJECT_0 + 1 => completed_overlapped(handle, overlapped),
            WAIT_TIMEOUT => cancel_timed_out(handle, overlapped),
            _ => Err(last_os_error()),
        }
    } else {
        // SAFETY: event handle is valid.
        let wait = unsafe { WaitForSingleObject(overlapped.hEvent, timeout_ms) };
        match wait {
            WAIT_OBJECT_0 => completed_overlapped(handle, overlapped),
            WAIT_TIMEOUT => cancel_timed_out(handle, overlapped),
            _ => Err(last_os_error()),
        }
    }
}

fn completed_overlapped(handle: HANDLE, overlapped: &mut OVERLAPPED) -> io::Result<u32> {
    let mut transferred = 0u32;
    // SAFETY: the overlapped event was signaled, so the operation completed.
    let ok = unsafe { GetOverlappedResult(handle, overlapped, &mut transferred, 0) };
    if ok == 0 {
        Err(last_os_error())
    } else {
        Ok(transferred)
    }
}

fn cancel_timed_out(handle: HANDLE, overlapped: &mut OVERLAPPED) -> io::Result<u32> {
    // SAFETY: cancel the pending overlapped operation and wait for completion
    // before the stack OVERLAPPED is reused.
    unsafe {
        CancelIoEx(handle, overlapped);
        let mut transferred = 0u32;
        let _ = GetOverlappedResult(handle, overlapped, &mut transferred, 1);
    }
    Err(io::Error::new(
        io::ErrorKind::TimedOut,
        "IPC operation timed out",
    ))
}

fn connect_named_pipe(
    handle: HANDLE,
    overlapped: &mut OVERLAPPED,
    stop: &StopEvent,
) -> io::Result<bool> {
    reset_overlapped(overlapped);
    // SAFETY: handle is a valid overlapped named-pipe server instance.
    let ok = unsafe { ConnectNamedPipe(handle, overlapped) };
    if ok != 0 {
        return Ok(true);
    }
    // SAFETY: GetLastError has no preconditions.
    let err = unsafe { GetLastError() };
    if err == ERROR_PIPE_CONNECTED {
        return Ok(true);
    }
    if err == ERROR_NO_DATA || err == ERROR_BROKEN_PIPE {
        // A client connected and closed before the server accepted it; let the
        // worker observe the closed end instead of stopping the listener.
        return Ok(true);
    }
    if err != ERROR_IO_PENDING {
        return Err(io::Error::from_raw_os_error(err as i32));
    }
    match wait_overlapped(handle, overlapped, INFINITE, Some(stop)) {
        Ok(_) => Ok(true),
        Err(err) if err.kind() == io::ErrorKind::Interrupted => Ok(false),
        Err(err) => Err(err),
    }
}

fn read_some(
    handle: HANDLE,
    buffer: &mut [u8],
    overlapped: &mut OVERLAPPED,
    timeout_ms: u32,
    stop: Option<&StopEvent>,
) -> io::Result<usize> {
    if buffer.is_empty() {
        return Ok(0);
    }
    reset_overlapped(overlapped);
    let mut transferred = 0u32;
    // SAFETY: buffer and overlapped are valid for the duration of the call.
    let ok = unsafe {
        ReadFile(
            handle,
            buffer.as_mut_ptr(),
            buffer.len() as u32,
            &mut transferred,
            overlapped,
        )
    };
    if ok != 0 {
        return Ok(transferred as usize);
    }
    // SAFETY: GetLastError has no preconditions.
    let err = unsafe { GetLastError() };
    if err != ERROR_IO_PENDING {
        return Err(io::Error::from_raw_os_error(err as i32));
    }
    wait_overlapped(handle, overlapped, timeout_ms, stop).map(|value| value as usize)
}

fn write_all_overlapped(
    handle: HANDLE,
    data: &[u8],
    overlapped: &mut OVERLAPPED,
    timeout_ms: u32,
    stop: Option<&StopEvent>,
) -> io::Result<()> {
    let mut offset = 0usize;
    while offset < data.len() {
        let slice = &data[offset..];
        let mut transferred = 0u32;
        reset_overlapped(overlapped);
        // SAFETY: slice and overlapped are valid for the duration of the call.
        let ok = unsafe {
            WriteFile(
                handle,
                slice.as_ptr(),
                slice.len() as u32,
                &mut transferred,
                overlapped,
            )
        };
        let written = if ok != 0 {
            transferred as usize
        } else {
            // SAFETY: GetLastError has no preconditions.
            let err = unsafe { GetLastError() };
            if err != ERROR_IO_PENDING {
                return Err(io::Error::from_raw_os_error(err as i32));
            }
            wait_overlapped(handle, overlapped, timeout_ms, stop)? as usize
        };
        if written == 0 {
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "failed to write IPC data",
            ));
        }
        offset += written;
    }
    Ok(())
}

fn connect_client(pipe_name_wide: &[u16]) -> Result<OwnedHandle, IpcError> {
    let deadline =
        Instant::now() + Duration::from_millis(u64::from(ipc_logic::CONNECT_IO_TIMEOUT_MS));
    loop {
        match open_client_pipe(pipe_name_wide, true) {
            Ok(handle) => return Ok(handle),
            Err(err) => match ipc_logic::classify_connect_error(err.raw_os_error()) {
                ipc_logic::ConnectDisposition::NotRunning => return Err(IpcError::NotRunning),
                ipc_logic::ConnectDisposition::Io => return Err(IpcError::Io(err)),
                ipc_logic::ConnectDisposition::RetryBusy => {
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    if remaining.is_zero() {
                        return Err(IpcError::Io(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "timed out waiting for the Lumina Player IPC pipe",
                        )));
                    }
                    let wait_ms = remaining.as_millis().min(u128::from(u32::MAX)).max(1) as u32;
                    // SAFETY: pipe name is NUL-terminated.
                    let ok = unsafe { WaitNamedPipeW(pipe_name_wide.as_ptr(), wait_ms) };
                    if ok == 0 {
                        let wait_err = last_os_error();
                        return Err(
                            match ipc_logic::classify_connect_error(wait_err.raw_os_error()) {
                                ipc_logic::ConnectDisposition::NotRunning => IpcError::NotRunning,
                                ipc_logic::ConnectDisposition::RetryBusy => {
                                    IpcError::Io(io::Error::new(
                                        io::ErrorKind::TimedOut,
                                        "timed out waiting for the Lumina Player IPC pipe",
                                    ))
                                }
                                ipc_logic::ConnectDisposition::Io => {
                                    if matches!(
                                        wait_err.raw_os_error(),
                                        Some(code)
                                            if code == ERROR_SEM_TIMEOUT as i32
                                                || code == ERROR_TIMEOUT as i32
                                    ) {
                                        IpcError::Io(io::Error::new(
                                            io::ErrorKind::TimedOut,
                                            "timed out waiting for the Lumina Player IPC pipe",
                                        ))
                                    } else {
                                        IpcError::Io(wait_err)
                                    }
                                }
                            },
                        );
                    }
                }
            },
        }
    }
}

/// Send a request to the primary instance at the default per-user pipe.
pub fn send_request(request: &IpcRequest) -> Result<(), IpcError> {
    if ipc_disabled_now() {
        return Err(IpcError::NotRunning);
    }
    let (pipe_name, _) = resolve_default_pipe()?;
    send_request_to(&pipe_name, request)
}

/// Send a request to an explicit named pipe, waiting for the acknowledgement.
pub fn send_request_to(pipe_name: &str, request: &IpcRequest) -> Result<(), IpcError> {
    ipc_logic::validate_pipe_path(pipe_name)
        .map_err(|message| IpcError::Io(io::Error::new(io::ErrorKind::InvalidInput, message)))?;
    let encoded = ipc_logic::encode_request_line(request).map_err(IpcError::Protocol)?;
    let wide = to_wide(pipe_name);
    let handle = connect_client(&wide)?;
    let event = create_event().map_err(IpcError::Io)?;
    let mut overlapped = OVERLAPPED {
        hEvent: event.raw(),
        ..Default::default()
    };
    write_all_overlapped(
        handle.raw(),
        &encoded,
        &mut overlapped,
        ipc_logic::CONNECT_IO_TIMEOUT_MS,
        None,
    )
    .map_err(IpcError::Io)?;
    let reply_bytes = read_reply_line(
        handle.raw(),
        &mut overlapped,
        ipc_logic::CONNECT_IO_TIMEOUT_MS,
    )
    .map_err(IpcError::Io)?;
    let reply = String::from_utf8(reply_bytes)
        .map_err(|_| IpcError::Protocol("invalid UTF-8 in IPC reply".into()))?;
    match ipc_logic::parse_reply(&reply) {
        ipc_logic::ParsedReply::Accepted => Ok(()),
        ipc_logic::ParsedReply::Rejected(message) => Err(IpcError::Rejected(message)),
        ipc_logic::ParsedReply::Protocol(message) => Err(IpcError::Protocol(message)),
    }
}

/// Best-effort probe for a live primary instance at the default pipe.
pub fn is_running() -> bool {
    if ipc_disabled_now() {
        return false;
    }
    match resolve_default_pipe() {
        Ok((pipe_name, _)) => is_running_at(&pipe_name),
        Err(err) => {
            tracing::debug!(%err, "failed to resolve Windows IPC pipe name");
            false
        }
    }
}

/// Best-effort probe for a live primary instance at an explicit pipe.
pub fn is_running_at(pipe_name: &str) -> bool {
    if ipc_logic::validate_pipe_path(pipe_name).is_err() {
        return false;
    }
    let wide = to_wide(pipe_name);
    match open_client_pipe(&wide, false) {
        Ok(handle) => {
            drop(handle);
            true
        }
        Err(err) => matches!(
            ipc_logic::classify_probe_result(err.raw_os_error()),
            ipc_logic::ProbeDisposition::Live
        ),
    }
}

fn read_reply_line(
    handle: HANDLE,
    overlapped: &mut OVERLAPPED,
    timeout_ms: u32,
) -> io::Result<Vec<u8>> {
    let mut reply = Vec::new();
    let mut chunk = [0u8; 512];
    loop {
        let read = match read_some(handle, &mut chunk, overlapped, timeout_ms, None) {
            Ok(read) => read,
            Err(err) if ipc_logic::is_pipe_closed_error(err.raw_os_error()) => break,
            Err(err) => return Err(err),
        };
        if read == 0 {
            break;
        }
        reply.extend_from_slice(&chunk[..read]);
        if let Some(end) = ipc_logic::find_line_end(&reply) {
            reply.truncate(end);
            break;
        }
        if reply.len() > ipc_logic::MAX_IPC_LINE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "IPC reply line too long",
            ));
        }
    }
    Ok(reply)
}

fn read_request_line(
    handle: HANDLE,
    overlapped: &mut OVERLAPPED,
    stop: &StopEvent,
) -> io::Result<Vec<u8>> {
    let mut line = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        if line.len() >= ipc_logic::MAX_IPC_LINE_BYTES {
            break;
        }
        let remaining = ipc_logic::MAX_IPC_LINE_BYTES - line.len();
        let read_len = remaining.min(chunk.len());
        let read = match read_some(
            handle,
            &mut chunk[..read_len],
            overlapped,
            ipc_logic::CLIENT_IO_TIMEOUT_MS,
            Some(stop),
        ) {
            Ok(read) => read,
            Err(err) if ipc_logic::is_pipe_closed_error(err.raw_os_error()) => break,
            Err(err) => return Err(err),
        };
        if read == 0 {
            break;
        }
        line.extend_from_slice(&chunk[..read]);
        if let Some(end) = ipc_logic::find_line_end(&line) {
            line.truncate(end);
            break;
        }
    }
    Ok(line)
}

fn reject_busy_client(handle: HANDLE, overlapped: &mut OVERLAPPED, stop: &StopEvent) {
    let reply = ipc_logic::format_error_reply("too many concurrent IPC clients");
    let _ = write_all_overlapped(
        handle,
        &reply,
        overlapped,
        ipc_logic::CLIENT_IO_TIMEOUT_MS,
        Some(stop),
    );
    // SAFETY: handle is a connected server pipe instance owned by the caller.
    unsafe {
        DisconnectNamedPipe(handle);
    }
}

struct ActiveClientGuard {
    active: Arc<AtomicUsize>,
}

impl Drop for ActiveClientGuard {
    fn drop(&mut self) {
        self.active.fetch_sub(1, Ordering::AcqRel);
    }
}

fn handle_client_worker(
    client: OwnedHandle,
    handler: Arc<Mutex<Option<RequestHandler>>>,
    queue: Sender<IpcRequest>,
    stop: Arc<StopEvent>,
) {
    let event = match create_event() {
        Ok(event) => event,
        Err(_) => return,
    };
    let mut overlapped = OVERLAPPED {
        hEvent: event.raw(),
        ..Default::default()
    };
    let reply = match read_request_line(client.raw(), &mut overlapped, &stop) {
        Ok(line) => {
            if ipc_logic::line_is_too_long(line.len(), line.ends_with(b"\n")) {
                ipc_logic::format_error_reply("request line too long")
            } else {
                ipc_logic::process_request_bytes::<IpcRequest, _>(&line, |request| {
                    let guard = handler
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    match guard.as_ref() {
                        Some(handler) => handler(request),
                        None => queue
                            .send(request)
                            .map_err(|_| "UI loop is not running".to_string()),
                    }
                })
            }
        }
        Err(err) if err.kind() == io::ErrorKind::Interrupted => return,
        Err(err) => ipc_logic::format_error_reply(&format!("read failed: {err}")),
    };
    if write_all_overlapped(
        client.raw(),
        &reply,
        &mut overlapped,
        ipc_logic::CLIENT_IO_TIMEOUT_MS,
        Some(&stop),
    )
    .is_ok()
    {
        // SAFETY: flush ensures the reply reaches the client before disconnect.
        unsafe {
            FlushFileBuffers(client.raw());
        }
    }
    // SAFETY: client is a connected server pipe instance owned here.
    unsafe {
        DisconnectNamedPipe(client.raw());
    }
}

fn try_admit_client(active: &AtomicUsize) -> bool {
    let mut count = active.load(Ordering::Acquire);
    loop {
        if count >= ipc_logic::MAX_CONCURRENT_CLIENTS {
            return false;
        }
        match active.compare_exchange_weak(count, count + 1, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return true,
            Err(actual) => count = actual,
        }
    }
}

fn dispatch_connection(
    client: OwnedHandle,
    active: &Arc<AtomicUsize>,
    handler: &Arc<Mutex<Option<RequestHandler>>>,
    queue: &Sender<IpcRequest>,
    stop: &Arc<StopEvent>,
    connect_overlapped: &mut OVERLAPPED,
) {
    let admitted = try_admit_client(active);
    if admitted {
        let guard = ActiveClientGuard {
            active: active.clone(),
        };
        let handler = handler.clone();
        let queue = queue.clone();
        let stop = stop.clone();
        let _ = thread::Builder::new()
            .name("lumina-ipc-client".into())
            .spawn(move || {
                let _guard = guard;
                handle_client_worker(client, handler, queue, stop);
            })
            .map_err(|err| {
                tracing::debug!(%err, "failed to spawn Windows IPC client worker");
            });
    } else {
        reject_busy_client(client.raw(), connect_overlapped, stop);
    }
}

fn listener_thread(
    first_handle: OwnedHandle,
    pipe_name: String,
    sid: Option<String>,
    handler: Arc<Mutex<Option<RequestHandler>>>,
    queue: Sender<IpcRequest>,
    stop: Arc<StopEvent>,
) {
    let wide = to_wide(&pipe_name);
    let security = match PipeSecurity::for_sid(sid.as_deref()) {
        Ok(security) => security,
        Err(err) => {
            tracing::debug!(%err, "failed to build Windows IPC pipe security descriptor");
            return;
        }
    };
    let connect_event = match create_event() {
        Ok(event) => event,
        Err(err) => {
            tracing::debug!(%err, "failed to create Windows IPC connect event");
            return;
        }
    };
    let mut connect_overlapped = OVERLAPPED {
        hEvent: connect_event.raw(),
        ..Default::default()
    };
    let active = Arc::new(AtomicUsize::new(0));
    let mut current = first_handle;
    loop {
        let connected = match connect_named_pipe(current.raw(), &mut connect_overlapped, &stop) {
            Ok(connected) => connected,
            Err(err) => {
                tracing::debug!(%err, "Windows IPC listener stopped");
                false
            }
        };
        if !connected {
            break;
        }
        let next = create_pipe_instance(&wide, &security, false)
            .map_err(|err| {
                tracing::debug!(%err, "failed to create next Windows IPC pipe instance");
            })
            .ok();
        dispatch_connection(
            current,
            &active,
            &handler,
            &queue,
            &stop,
            &mut connect_overlapped,
        );
        match next {
            Some(next) => current = next,
            None => break,
        }
    }
}

impl IpcServer {
    /// Bind the default per-user pipe; incoming requests are queued for
    /// [`IpcServer::requests`].
    pub fn bind() -> Result<Self, IpcError> {
        if ipc_disabled_now() {
            return Err(disabled_error());
        }
        let (pipe_name, _) = resolve_default_pipe()?;
        Self::bind_at(pipe_name, None)
    }

    /// Bind the default per-user pipe and call `handler` for every incoming
    /// request on the listener thread. The reply reflects the handler result.
    pub fn bind_with_handler(
        handler: impl Fn(IpcRequest) -> Result<(), String> + Send + 'static,
    ) -> Result<Self, IpcError> {
        if ipc_disabled_now() {
            return Err(disabled_error());
        }
        let (pipe_name, _) = resolve_default_pipe()?;
        Self::bind_at(pipe_name, Some(Box::new(handler)))
    }

    /// Bind an explicit pipe path (tests / custom runtime paths). The caller
    /// is responsible for the pipe path and for `LUMINA_NO_IPC` policy.
    pub fn bind_at(
        pipe_name: impl AsRef<str>,
        handler: Option<RequestHandler>,
    ) -> Result<Self, IpcError> {
        let pipe_name = pipe_name.as_ref();
        ipc_logic::validate_pipe_path(pipe_name).map_err(|message| {
            IpcError::Io(io::Error::new(io::ErrorKind::InvalidInput, message))
        })?;
        let sid = current_user_sid_string();
        let first = create_first_instance(pipe_name, sid.as_deref())?;
        let stop = StopEvent::new().map_err(IpcError::Io)?;
        let (tx, rx) = unbounded();
        // Reject startup-only CLI flags defensively before invoking the app
        // handler, matching the app-level rejection while preserving the
        // shared `IpcRequest` fields on the wire.
        let handler = Arc::new(Mutex::new(handler.map(|handler| -> RequestHandler {
            Box::new(move |request: IpcRequest| {
                if let Some(rejection) = ipc_logic::launch_flags_rejection(
                    request.hwdec.as_deref(),
                    request.software_render,
                ) {
                    return Err(rejection);
                }
                handler(request)
            })
        })));
        let thread_pipe_name = pipe_name.to_string();
        let thread_stop = stop.clone();
        let spawn_result = thread::Builder::new()
            .name("lumina-ipc".into())
            .spawn(move || {
                listener_thread(first, thread_pipe_name, sid, handler, tx, thread_stop);
            });
        let thread = match spawn_result {
            Ok(thread) => thread,
            Err(err) => return Err(IpcError::Spawn(err.to_string())),
        };
        Ok(Self {
            pipe_name: pipe_name.to_string(),
            requests: rx,
            stop,
            thread: Some(thread),
        })
    }

    /// Queue of requests received when no handler was supplied.
    pub fn requests(&self) -> Receiver<IpcRequest> {
        self.requests.clone()
    }

    /// Named pipe path of the bound server.
    pub fn pipe_name(&self) -> &str {
        &self.pipe_name
    }

    /// Stop listening and release the pipe instances.
    pub fn shutdown(&mut self) {
        self.stop.signal();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}
