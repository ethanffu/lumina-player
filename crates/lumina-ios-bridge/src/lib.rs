//! # lumina-ios-bridge
//!
//! Synchronous C ABI JSON bridge between the iOS/iPadOS SwiftUI shell and the
//! pure-Rust `lumina-core` playback controller / `lumina-backend-ios`
//! AVFoundation adapter contract.
//!
//! Every string-returning entry point returns a heap-allocated UTF-8 JSON
//! string owned by the caller and released with [`lumina_ios_free_string`].
//! Responses use `{"ok": ...}` or `{"error": "...", "errorCode": "..."}`
//! envelopes with stable error prefixes (`invalid_json:`, `invalid_action:`,
//! `not_initialized:`, `already_initialized:`, `null_pointer:`, `core:`) and a
//! machine-readable `errorCode` using the shared mobile snake_case codes
//! (`not_initialized`, `already_initialized`, `invalid_input`,
//! `unsupported_feature`, `backend`, `storage`, `io`, `internal`, `closed`).
//! All entry points catch panics and never unwind across the FFI boundary.
//!
//! All calls share one process-wide singleton guarded by a `Mutex`; the v1
//! Swift host calls them on the main thread.

use std::ffi::{CStr, CString, c_char};
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use crossbeam_channel::Receiver;
use lumina_backend_ios::{
    AppearanceSnapshotDto, BridgeAction, BridgeEvent, BridgeEventsResponse, BridgeSnapshot,
    IosBackend, IosCapabilities, LibraryFolderDto, execute_host_action, parse_bridge_action,
    parse_ios_event,
};
use lumina_core::config::{AppPaths, CONFIG_FILE_NAME, DATABASE_FILE_NAME};
use lumina_core::{
    Config, CoreError, LibraryDb, PlaybackBackend, PlaybackController, PlaybackEvent,
};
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
    #[serde(default, alias = "cacheDir")]
    cache_dir: Option<String>,
    #[serde(default, alias = "tempDir")]
    temp_dir: Option<String>,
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

/// Cooperative cancellation flag checked between library folders while the
/// C ABI scans outside the main bridge mutex. The filesystem traversal itself
/// runs without holding [`STATE`], so snapshot/poll/playback calls from the
/// Swift main thread stay responsive during a large background scan.
static SCAN_CANCELLED: AtomicBool = AtomicBool::new(false);

fn lock_state() -> MutexGuard<'static, Option<SendBridgeState>> {
    STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn ok_json() -> String {
    serialize_or_error(&OkResponse { ok: true })
}

fn error_code_for_message(message: &str) -> &'static str {
    let (prefix, detail) = message.split_once(':').unwrap_or(("", message));
    match prefix.trim() {
        "not_initialized" => "not_initialized",
        "already_initialized" => "already_initialized",
        "invalid_json" | "invalid_action" | "null_pointer" => "invalid_input",
        "unsupported_feature" => "unsupported_feature",
        "backend" => "backend",
        "storage" => "storage",
        "io" => "io",
        "internal" => "internal",
        "closed" => "closed",
        "core" => {
            let detail = detail.trim();
            if detail.starts_with("playback backend error") {
                "backend"
            } else if detail.starts_with("storage error") {
                "storage"
            } else if detail.starts_with("i/o error") {
                "io"
            } else if detail.starts_with("unsupported backend feature") {
                "unsupported_feature"
            } else {
                "invalid_input"
            }
        }
        _ => "internal",
    }
}

fn error_json(message: impl Into<String>) -> String {
    #[derive(Serialize)]
    struct ErrorResponse {
        error: String,
        #[serde(rename = "errorCode")]
        error_code: &'static str,
    }
    let message = message.into();
    let error_code = error_code_for_message(&message);
    serialize_or_error(&ErrorResponse {
        error: message,
        error_code,
    })
}

fn serialize_or_error<T: Serialize>(value: &T) -> String {
    match serde_json::to_string(value) {
        Ok(json) => json,
        Err(err) => format!(
            "{{\"error\":\"internal: failed to serialize response: {}\",\"errorCode\":\"internal\"}}",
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
        Err(_) => match CString::new(
            "{\"error\":\"internal: response contained NUL byte\",\"errorCode\":\"internal\"}",
        ) {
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

fn validate_abs_path(label: &str, value: &str) -> Result<PathBuf, String> {
    if value.trim().is_empty() {
        return Err(format!(
            "invalid_json: init options {label} must be a non-empty absolute path"
        ));
    }
    let path = PathBuf::from(value);
    if !path.is_absolute() {
        return Err(format!(
            "invalid_json: init options {label} must be an absolute path: {value}"
        ));
    }
    Ok(path)
}

fn create_dir(path: &PathBuf, label: &str) -> Result<(), String> {
    std::fs::create_dir_all(path).map_err(|err| {
        format!(
            "core: i/o error: failed to create {label} directory {}: {err}",
            path.display()
        )
    })
}

fn init_inner(options_json: &str) -> Result<String, String> {
    let options: InitOptions = serde_json::from_str(options_json)
        .map_err(|err| format!("invalid_json: failed to parse init options JSON: {err}"))?;
    let config_dir = validate_abs_path("config_dir", &options.config_dir)?;
    let data_dir = validate_abs_path("data_dir", &options.data_dir)?;
    let cache_dir = match options.cache_dir.as_deref() {
        Some(value) => validate_abs_path("cache_dir", value)?,
        None => data_dir.join("cache"),
    };
    let temp_dir = match options.temp_dir.as_deref() {
        Some(value) => validate_abs_path("temp_dir", value)?,
        None => cache_dir.join("tmp"),
    };

    let mut guard = lock_state();
    if guard.is_some() {
        return Err(
            "already_initialized: bridge is already initialized; call lumina_ios_shutdown first"
                .to_string(),
        );
    }

    create_dir(&config_dir, "config")?;
    create_dir(&data_dir, "data")?;
    create_dir(&cache_dir, "cache")?;
    create_dir(&temp_dir, "temp")?;

    // Install explicit app paths in lumina-core (T3 `init_app_paths`) instead
    // of mutating process environment variables. Injected paths take
    // precedence over LUMINA_CONFIG_DIR/LUMINA_DATA_DIR fallback variables.
    lumina_core::init_app_paths(AppPaths::new(
        &config_dir,
        &data_dir,
        &cache_dir,
        &temp_dir,
    ))
    .map_err(|err| match err {
        CoreError::Config(detail) => format!(
            "already_initialized: app paths are already initialized with different directories: {detail}"
        ),
        other => format!("core: {other}"),
    })?;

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
    backend.set_initial_subtitle_config(&config.subtitles);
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
/// `options_json` is
/// `{"config_dir": "...", "data_dir": "...", "cache_dir": "...", "temp_dir": "..."}`
/// (camelCase `configDir`/`dataDir`/`cacheDir`/`tempDir` aliases are also
/// accepted). All four paths must be absolute; `cache_dir` defaults to
/// `data_dir/cache` and `temp_dir` to `cache_dir/tmp`. Installs the paths via
/// `lumina_core::init_app_paths`, loads `config.toml` (defaults when absent)
/// and opens `library.db` with an in-memory fallback.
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
        let position = state.controller.snapshot().position;
        let projection = state.backend.subtitle_projection(position);
        let appearance = AppearanceSnapshotDto::from_config(&state.controller.config().appearance);
        let snapshot = BridgeSnapshot::project(
            state.controller.snapshot(),
            state.controller.playlist(),
            state.backend.viewport(),
        )
        .with_subtitle_projection(&projection)
        .with_appearance(appearance)
        .with_p2_projection(&state.controller);
        Ok(serialize_or_error(&snapshot))
    });
    into_c_string(json)
}

/// Run a library scan outside the bridge mutex so main-thread snapshot/poll
/// calls are not blocked by filesystem traversal. Only the quick plan and
/// apply phases hold the mutex; cancellation is checked between folders.
fn dispatch_scan_library(folder_id: Option<i64>, refresh_metadata: bool) -> Result<String, String> {
    let plan = {
        let guard = lock_state();
        let Some(send_state) = guard.as_ref() else {
            return Err(not_initialized());
        };
        let state = &send_state.0;
        let folders: Vec<_> = state
            .controller
            .library_folders()
            .into_iter()
            .filter(|folder| folder_id.is_none_or(|id| folder.id == id))
            .collect();
        if folders.is_empty() {
            let detail = match folder_id {
                Some(id) => format!("library folder {id} was not found"),
                None => "no library folders configured".to_string(),
            };
            let events = vec![BridgeEvent::from(lumina_core::ControllerEvent::Osd(
                lumina_core::OsdMessage::LibraryScanFailed(detail),
            ))];
            let library_folders = Some(
                state
                    .controller
                    .library_folders()
                    .into_iter()
                    .map(LibraryFolderDto::from)
                    .collect(),
            );
            let response = BridgeEventsResponse {
                events,
                library_folders,
                ..Default::default()
            };
            return Ok(serialize_or_error(&response));
        }
        folders
            .into_iter()
            .map(|folder| {
                let existing = if refresh_metadata {
                    Default::default()
                } else {
                    state.controller.folder_fingerprints(folder.id)
                };
                (folder.id, folder.path, existing)
            })
            .collect::<Vec<_>>()
    };

    SCAN_CANCELLED.store(false, Ordering::SeqCst);
    let mut results = Vec::new();
    for (id, path, existing) in plan {
        if SCAN_CANCELLED.load(Ordering::SeqCst) {
            break;
        }
        let result = lumina_core::scan_library_folder(Path::new(&path), &existing)
            .map_err(|err| err.to_string());
        results.push((id, result));
    }

    let mut guard = lock_state();
    let Some(send_state) = guard.as_mut() else {
        return Err(not_initialized());
    };
    let state = &mut send_state.0;
    let mut events = Vec::new();
    for (id, result) in results {
        match result {
            Ok(items) => {
                for event in state.controller.apply_library_scan(id, items) {
                    events.push(BridgeEvent::from(event));
                }
            }
            Err(detail) => events.push(BridgeEvent::from(lumina_core::ControllerEvent::Osd(
                lumina_core::OsdMessage::LibraryScanFailed(detail),
            ))),
        }
    }
    let library_folders = Some(
        state
            .controller
            .library_folders()
            .into_iter()
            .map(LibraryFolderDto::from)
            .collect(),
    );
    let response = BridgeEventsResponse {
        events,
        library_folders,
        ..Default::default()
    };
    Ok(serialize_or_error(&response))
}

fn dispatch_inner(input: &str) -> Result<String, String> {
    // Preserve the existing not_initialized precedence over malformed action
    // JSON while allowing scan work to run without holding the state lock.
    {
        let guard = lock_state();
        if guard.is_none() {
            return Err(not_initialized());
        }
    }
    match parse_bridge_action(input)? {
        BridgeAction::CancelLibraryScan => {
            SCAN_CANCELLED.store(true, Ordering::SeqCst);
            Ok(serialize_or_error(&BridgeEventsResponse::new(Vec::new())))
        }
        BridgeAction::ScanLibrary {
            folder_id,
            refresh_metadata,
        } => dispatch_scan_library(folder_id, refresh_metadata),
        action => {
            let mut guard = lock_state();
            let Some(send_state) = guard.as_mut() else {
                return Err(not_initialized());
            };
            let state = &mut send_state.0;
            let mut outcome = execute_host_action(&mut state.controller, &state.backend, action);
            state.pump_backend_events(&mut outcome.events);
            Ok(serialize_or_error(&BridgeEventsResponse::from_outcome(
                outcome,
            )))
        }
    }
}

/// Dispatch one high-level bridge action JSON and return `{"events":[...]}`.
#[unsafe(no_mangle)]
pub extern "C" fn lumina_ios_dispatch(action_json: *const c_char) -> *mut c_char {
    let json = guard(|| {
        let input = read_c_string_arg(action_json, "action_json")?;
        dispatch_inner(&input)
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
            error_json("invalid_json: bad \"quote\"\nnext"),
            r#"{"error":"invalid_json: bad \"quote\"\nnext","errorCode":"invalid_input"}"#
        );
        assert_eq!(
            error_code_for_message("not_initialized: x"),
            "not_initialized"
        );
        assert_eq!(
            error_code_for_message("already_initialized: x"),
            "already_initialized"
        );
        assert_eq!(error_code_for_message("invalid_action: x"), "invalid_input");
        assert_eq!(error_code_for_message("null_pointer: x"), "invalid_input");
        assert_eq!(
            error_code_for_message("core: storage error: disk"),
            "storage"
        );
        assert_eq!(
            error_code_for_message("core: playback backend error: x"),
            "backend"
        );
        assert_eq!(error_code_for_message("core: i/o error: x"), "io");
        assert_eq!(error_code_for_message("internal: panic"), "internal");
    }
}
