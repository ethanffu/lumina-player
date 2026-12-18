//! # lumina-ios-bridge
//!
//! Synchronous C ABI JSON bridge between the iOS/iPadOS SwiftUI shell and the
//! pure-Rust `lumina-core` playback controller / `lumina-backend-ios`
//! AVFoundation adapter contract.
//!
//! Every string-returning entry point returns a heap-allocated UTF-8 JSON
//! string owned by the caller and released with [`lumina_ios_free_string`].
//! Responses use `{"ok": ...}` or `{"error": "..."}` envelopes with stable
//! error prefixes (`invalid_json:`, `invalid_action:`, `not_initialized:`,
//! `already_initialized:`, `null_pointer:`). All entry points catch panics and
//! never unwind across the FFI boundary.
//!
//! All calls share one process-wide singleton guarded by a `Mutex`; the v1
//! Swift host calls them on the main thread.

use std::ffi::{CStr, CString, c_char};
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use crossbeam_channel::Receiver;
use lumina_backend_ios::{
    BridgeEvent, BridgeEventsResponse, BridgeSnapshot, IosBackend, IosCapabilities, execute_action,
    parse_bridge_action, parse_ios_event,
};
use lumina_core::config::{CONFIG_FILE_NAME, DATABASE_FILE_NAME, ENV_CONFIG_DIR, ENV_DATA_DIR};
use lumina_core::{Config, LibraryDb, PlaybackBackend, PlaybackController, PlaybackEvent};
use serde::{Deserialize, Serialize};

const BRIDGE_VERSION: &str = env!("CARGO_PKG_VERSION");
// Both crates use the same concrete package version (0.1.0), so the core
// version reported to Swift is currently identical to the bridge version.
const CORE_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
struct InitOptions {
    #[serde(alias = "configDir")]
    config_dir: String,
    #[serde(alias = "dataDir")]
    data_dir: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct InitResponse {
    ok: bool,
    bridge_version: &'static str,
    core_version: &'static str,
    capabilities: IosCapabilities,
}

#[derive(Debug, Serialize)]
struct OkResponse {
    ok: bool,
}

struct BridgeState {
    backend: Arc<IosBackend>,
    controller: PlaybackController,
    event_rx: Receiver<PlaybackEvent>,
}

impl BridgeState {
    fn pump_backend_events(&mut self, events: &mut Vec<BridgeEvent>) {
        while let Ok(event) = self.event_rx.try_recv() {
            let controller_events = self.controller.handle_backend_event(event);
            events.extend(controller_events.into_iter().map(BridgeEvent::from));
        }
    }
}

/// `PlaybackController` stores `Arc<dyn PlaybackBackend>`; the core trait only
/// requires `Send` (not `Sync`), so the trait object wrapper is not `Send` even
/// though the concrete `IosBackend` is `Send + Sync`. v1 calls run on the Swift
/// main thread and this wrapper is only ever accessed through the process-wide
/// mutex, which serializes all access.
struct SendBridgeState(BridgeState);

// SAFETY: see the comment above; ownership never escapes the mutex guard and
// the concrete backend/controller state is only touched under that lock.
unsafe impl Send for SendBridgeState {}

static STATE: Mutex<Option<SendBridgeState>> = Mutex::new(None);

fn lock_state() -> MutexGuard<'static, Option<SendBridgeState>> {
    STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn ok_json() -> String {
    serialize_or_error(&OkResponse { ok: true })
}

fn error_json(message: impl Into<String>) -> String {
    #[derive(Serialize)]
    struct ErrorResponse {
        error: String,
    }
    serialize_or_error(&ErrorResponse {
        error: message.into(),
    })
}

fn serialize_or_error<T: Serialize>(value: &T) -> String {
    match serde_json::to_string(value) {
        Ok(json) => json,
        Err(err) => format!(
            "{{\"error\":\"internal: failed to serialize response: {}\"}}",
            escape_json_error(&err.to_string())
        ),
    }
}

fn escape_json_error(detail: &str) -> String {
    let mut out = String::with_capacity(detail.len());
    for ch in detail.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' | '\r' | '\t' => out.push(' '),
            other if other.is_control() => out.push(' '),
            other => out.push(other),
        }
    }
    out
}

fn panic_detail(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_string()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "unknown panic".to_string()
    }
}

/// Run one FFI entry point, converting both `Err` and panics into JSON error
/// envelopes so nothing unwinds across the C boundary.
fn guard<F>(f: F) -> String
where
    F: FnOnce() -> Result<String, String>,
{
    match std::panic::catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(json)) => json,
        Ok(Err(message)) => error_json(message),
        Err(payload) => {
            let detail = panic_detail(payload.as_ref());
            tracing::error!(%detail, "lumina-ios-bridge panicked across FFI boundary");
            error_json(format!("internal: bridge panic: {detail}"))
        }
    }
}

fn read_c_string_arg(ptr: *const c_char, name: &str) -> Result<String, String> {
    if ptr.is_null() {
        return Err(format!("null_pointer: {name} is null"));
    }
    // SAFETY: the C caller guarantees a valid NUL-terminated string for the
    // duration of the call.
    let cstr = unsafe { CStr::from_ptr(ptr) };
    match cstr.to_str() {
        Ok(value) => Ok(value.to_owned()),
        Err(err) => Err(format!("invalid_json: {name} is not valid UTF-8: {err}")),
    }
}

fn into_c_string(json: String) -> *mut c_char {
    match CString::new(json) {
        Ok(cstr) => cstr.into_raw(),
        Err(_) => match CString::new("{\"error\":\"internal: response contained NUL byte\"}") {
            Ok(cstr) => cstr.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
    }
}

fn not_initialized() -> String {
    "not_initialized: bridge is not initialized; call lumina_ios_init first".to_string()
}

fn init_response() -> InitResponse {
    InitResponse {
        ok: true,
        bridge_version: BRIDGE_VERSION,
        core_version: CORE_VERSION,
        capabilities: IosBackend::capabilities(),
    }
}

fn init_inner(options_json: &str) -> Result<String, String> {
    let options: InitOptions = serde_json::from_str(options_json)
        .map_err(|err| format!("invalid_json: failed to parse init options JSON: {err}"))?;
    if options.data_dir.trim().is_empty() || options.config_dir.trim().is_empty() {
        return Err(
            "invalid_json: init options data_dir and config_dir must be non-empty strings"
                .to_string(),
        );
    }
    let data_dir = PathBuf::from(options.data_dir);
    let config_dir = PathBuf::from(options.config_dir);

    let mut guard = lock_state();
    if guard.is_some() {
        return Err(
            "already_initialized: bridge is already initialized; call lumina_ios_shutdown first"
                .to_string(),
        );
    }

    std::fs::create_dir_all(&data_dir).map_err(|err| {
        format!(
            "core: failed to create data directory {}: {err}",
            data_dir.display()
        )
    })?;
    std::fs::create_dir_all(&config_dir).map_err(|err| {
        format!(
            "core: failed to create config directory {}: {err}",
            config_dir.display()
        )
    })?;

    // SAFETY: initialization runs once under the state mutex before any
    // playback/FFI worker uses the environment. The Swift shell must pass its
    // app sandbox Application Support / Caches directories.
    unsafe {
        std::env::set_var(ENV_CONFIG_DIR, &config_dir);
        std::env::set_var(ENV_DATA_DIR, &data_dir);
    }

    let config_path = config_dir.join(CONFIG_FILE_NAME);
    let config = Config::load_from(&config_path).map_err(|err| format!("core: {err}"))?;

    let db_path = data_dir.join(DATABASE_FILE_NAME);
    let db = match LibraryDb::open(&db_path) {
        Ok(db) => db,
        Err(err) => {
            tracing::warn!(
                %err,
                path = %db_path.display(),
                "failed to open library database; falling back to in-memory storage"
            );
            LibraryDb::open_in_memory().map_err(|err| format!("core: {err}"))?
        }
    };

    let backend = Arc::new(IosBackend::new());
    let event_rx = backend.subscribe_events();
    let backend_trait: Arc<dyn PlaybackBackend> = backend.clone();
    let controller =
        PlaybackController::new(backend_trait, db, config).with_config_path(config_path);
    *guard = Some(SendBridgeState(BridgeState {
        backend,
        controller,
        event_rx,
    }));
    Ok(serialize_or_error(&init_response()))
}

/// Return the bridge crate version as a static NUL-terminated C string.
///
/// The returned pointer references static storage and must **not** be freed
/// with [`lumina_ios_free_string`].
#[unsafe(no_mangle)]
pub extern "C" fn lumina_ios_bridge_version() -> *const c_char {
    static VERSION: &[u8] = concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes();
    VERSION.as_ptr().cast::<c_char>()
}

/// Initialize the process-wide bridge singleton with app sandbox directories.
///
/// `options_json` is `{"config_dir": "...", "data_dir": "..."}` (camelCase
/// `configDir`/`dataDir` aliases are also accepted). Sets
/// `LUMINA_CONFIG_DIR`/`LUMINA_DATA_DIR`, loads `config.toml` (defaults when
/// absent) and opens `library.db` with an in-memory fallback.
#[unsafe(no_mangle)]
pub extern "C" fn lumina_ios_init(options_json: *const c_char) -> *mut c_char {
    let json = guard(|| {
        let input = read_c_string_arg(options_json, "options_json")?;
        init_inner(&input)
    });
    into_c_string(json)
}

/// Return the static iOS v1 capability matrix as JSON.
#[unsafe(no_mangle)]
pub extern "C" fn lumina_ios_capabilities() -> *mut c_char {
    let json = guard(|| Ok(serialize_or_error(&IosBackend::capabilities())));
    into_c_string(json)
}

/// Return the current projected player/playlist snapshot as JSON.
#[unsafe(no_mangle)]
pub extern "C" fn lumina_ios_snapshot() -> *mut c_char {
    let json = guard(|| {
        let guard = lock_state();
        let Some(send_state) = guard.as_ref() else {
            return Err(not_initialized());
        };
        let state = &send_state.0;
        let snapshot = BridgeSnapshot::project(
            state.controller.snapshot(),
            state.controller.playlist(),
            state.backend.viewport(),
        );
        Ok(serialize_or_error(&snapshot))
    });
    into_c_string(json)
}

/// Dispatch one high-level bridge action JSON and return `{"events":[...]}`.
#[unsafe(no_mangle)]
pub extern "C" fn lumina_ios_dispatch(action_json: *const c_char) -> *mut c_char {
    let json = guard(|| {
        let input = read_c_string_arg(action_json, "action_json")?;
        let mut guard = lock_state();
        let Some(send_state) = guard.as_mut() else {
            return Err(not_initialized());
        };
        let action = parse_bridge_action(&input)?;
        let state = &mut send_state.0;
        let mut events: Vec<BridgeEvent> = execute_action(&mut state.controller, action)
            .into_iter()
            .map(BridgeEvent::from)
            .collect();
        state.pump_backend_events(&mut events);
        Ok(serialize_or_error(&BridgeEventsResponse::new(events)))
    });
    into_c_string(json)
}

/// Drain backend events into the controller and return `{"events":[...]}`.
#[unsafe(no_mangle)]
pub extern "C" fn lumina_ios_poll_events() -> *mut c_char {
    let json = guard(|| {
        let mut guard = lock_state();
        let Some(send_state) = guard.as_mut() else {
            return Err(not_initialized());
        };
        let mut events = Vec::new();
        send_state.0.pump_backend_events(&mut events);
        Ok(serialize_or_error(&BridgeEventsResponse::new(events)))
    });
    into_c_string(json)
}

/// Drain queued AVFoundation host ops for Swift as a JSON array.
#[unsafe(no_mangle)]
pub extern "C" fn lumina_ios_poll_ops() -> *mut c_char {
    let json = guard(|| {
        let guard = lock_state();
        let Some(send_state) = guard.as_ref() else {
            return Err(not_initialized());
        };
        let ops = send_state.0.backend.drain_ops();
        Ok(serialize_or_error(&ops))
    });
    into_c_string(json)
}

/// Translate one Swift host event JSON and return `{"events":[...]}`.
#[unsafe(no_mangle)]
pub extern "C" fn lumina_ios_on_host_event(event_json: *const c_char) -> *mut c_char {
    let json = guard(|| {
        let input = read_c_string_arg(event_json, "event_json")?;
        let mut guard = lock_state();
        let Some(send_state) = guard.as_mut() else {
            return Err(not_initialized());
        };
        let event = parse_ios_event(&input)?;
        let state = &mut send_state.0;
        let mut events = Vec::new();
        // Process marker/control events (LoadStarted, StopApplied, warnings)
        // before translated host events so PlaybackController clears its
        // pending backend marker before MediaLoaded arrives.
        state.pump_backend_events(&mut events);
        let translated = state.backend.handle_host_event(event);
        for playback_event in translated {
            for controller_event in state.controller.handle_backend_event(playback_event) {
                events.push(BridgeEvent::from(controller_event));
            }
        }
        Ok(serialize_or_error(&BridgeEventsResponse::new(events)))
    });
    into_c_string(json)
}

/// Shut down the singleton and release its state; idempotent.
#[unsafe(no_mangle)]
pub extern "C" fn lumina_ios_shutdown() -> *mut c_char {
    let json = guard(|| {
        let mut guard = lock_state();
        if let Some(mut send_state) = guard.take() {
            send_state.0.controller.shutdown();
        }
        Ok(ok_json())
    });
    into_c_string(json)
}

/// Free a heap JSON string returned by another `lumina_ios_*` function.
///
/// Passing NULL is a no-op. Do not free the static pointer returned by
/// [`lumina_ios_bridge_version`].
///
/// # Safety
/// `ptr` must be either NULL or a pointer previously returned by this library
/// and not yet freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lumina_ios_free_string(ptr: *mut c_char) {
    if ptr.is_null() {
        return;
    }
    let _ = std::panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: guaranteed by this function's contract above.
        let _ = unsafe { CString::from_raw(ptr) };
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bridge_metadata_constants_are_stable() {
        assert_eq!(BRIDGE_VERSION, "0.1.0");
        assert_eq!(CORE_VERSION, "0.1.0");
    }

    #[test]
    fn error_json_escapes_control_characters() {
        assert_eq!(
            error_json("bad \"quote\"\nnext"),
            r#"{"error":"bad \"quote\"\nnext"}"#
        );
    }
}
