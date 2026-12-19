//! # lumina-android-bridge
//!
//! Synchronous JSON-over-JNI bridge between the Android Kotlin app shell and
//! the pure-Rust `lumina-core` playback controller / `lumina-backend-android`
//! Media3/ExoPlayer contract backend.
//!
//! The exported JNI entry points are static JNI symbols for the Kotlin
//! `io.github.ethanffu.luminaplayer.bridge.LuminaBridge` object:
//! `nativeBridgeVersion`, `nativeBridgeHealth`, `nativeInit`,
//! `nativeShutdown`, `nativeCapabilities`, `nativeSnapshot`, `nativeDispatch`,
//! `nativePollEvents`, `nativePollHostCommands` and `nativeOnHostEvent`.
//!
//! All calls share one process-wide singleton guarded by a `Mutex`; the Kotlin
//! host calls them from a dedicated coroutine dispatcher, and no panic crosses
//! the JNI boundary. Errors are classified through `lumina_mobile_core::MobileError`
//! (stable snake_case code prefix) and thrown as Java `RuntimeException`.
//!
//! Initialization injects explicit app-private directories via
//! `lumina_core::init_app_paths(AppPaths::new(config_dir, data_dir, cache_dir, temp_dir))`;
//! no process environment variables are mutated. Existing camelCase
//! `dataDir`/`configDir` options are supported unchanged; optional additive
//! `cacheDir`/`tempDir` options default to `dataDir/cache` and `cacheDir/tmp`.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use crossbeam_channel::Receiver;
use jni::JNIEnv;
use jni::objects::{JObject, JString};
use jni::sys::jstring;
use lumina_backend_android::{
    AndroidParitySnapshot, BridgeCapabilitiesResponse, BridgeEvent, BridgeEventsResponse,
    BridgeSnapshot, ExoPlayerBackend, ExoPlayerCapabilities, UiCapabilitiesJson, execute_action,
    parse_bridge_action, parse_exoplayer_event,
};
use lumina_core::config::{CONFIG_FILE_NAME, DATABASE_FILE_NAME};
use lumina_core::{
    AppPaths, Config, CoreError, LibraryDb, PlaybackBackend, PlaybackCapabilities,
    PlaybackController, PlaybackEvent, init_app_paths,
};
use lumina_mobile_core::MobileError;
use serde::{Deserialize, Serialize};

const BRIDGE_VERSION: &str = env!("CARGO_PKG_VERSION");
// Both crates inherit the workspace package version, so the core version is
// currently identical to the bridge crate version.
const CORE_VERSION: &str = env!("CARGO_PKG_VERSION");
const BRIDGE_API_VERSION: u32 = 1;
const TARGET: &str = "android";

type BridgeResult<T> = Result<T, MobileError>;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InitOptions {
    data_dir: String,
    config_dir: String,
    #[serde(default)]
    cache_dir: Option<String>,
    #[serde(default)]
    temp_dir: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct InitResponse {
    ok: bool,
    bridge_version: &'static str,
    core_version: &'static str,
    capabilities: ExoPlayerCapabilities,
    playback_capabilities: PlaybackCapabilities,
    ui_capabilities: UiCapabilitiesJson,
    #[serde(flatten)]
    parity: AndroidParitySnapshot,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct HealthResponse {
    bridge_version: &'static str,
    core_version: &'static str,
    api_version: u32,
    target: &'static str,
    capabilities: ExoPlayerCapabilities,
    playback_capabilities: PlaybackCapabilities,
    ui_capabilities: UiCapabilitiesJson,
    #[serde(flatten)]
    parity: AndroidParitySnapshot,
}

#[derive(Debug, Serialize)]
struct OkResponse {
    ok: bool,
}

struct BridgeState {
    backend: Arc<ExoPlayerBackend>,
    controller: PlaybackController,
    event_rx: Receiver<PlaybackEvent>,
    paths: AppPaths,
    closed: bool,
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
/// though the concrete `ExoPlayerBackend` is `Send + Sync`. JNI calls run on the
/// Kotlin bridge dispatcher thread and this wrapper is only ever accessed
/// through the process-wide mutex, which serializes all access.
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

fn serialize<T: Serialize>(value: &T) -> BridgeResult<String> {
    serde_json::to_string(value)
        .map_err(|err| MobileError::internal(format!("host: failed to serialize response: {err}")))
}

fn map_core_error(error: CoreError) -> MobileError {
    match error {
        CoreError::Backend(detail) => MobileError::backend(detail),
        CoreError::Storage(err) => MobileError::storage(err.to_string()),
        CoreError::Io(err) => MobileError::io(err.to_string()),
        CoreError::Config(detail) | CoreError::Metadata(detail) => {
            if detail.contains("already initialized") {
                MobileError::AlreadyInitialized
            } else {
                MobileError::invalid_input(detail)
            }
        }
        CoreError::InvalidInput(detail) => MobileError::invalid_input(detail),
        CoreError::UnsupportedFeature(feature) => MobileError::unsupported(feature.as_str()),
    }
}

fn platform_capabilities() -> ExoPlayerCapabilities {
    ExoPlayerBackend::capabilities()
}

fn init_response() -> InitResponse {
    let capabilities = platform_capabilities();
    let playback_capabilities = capabilities.shared_playback_capabilities();
    let ui_capabilities = UiCapabilitiesJson::from_playback_capabilities(&playback_capabilities);
    let parity = AndroidParitySnapshot::android_current(&capabilities);
    InitResponse {
        ok: true,
        bridge_version: BRIDGE_VERSION,
        core_version: CORE_VERSION,
        capabilities,
        playback_capabilities,
        ui_capabilities,
        parity,
    }
}

fn health_response() -> HealthResponse {
    let capabilities = platform_capabilities();
    let playback_capabilities = capabilities.shared_playback_capabilities();
    let ui_capabilities = UiCapabilitiesJson::from_playback_capabilities(&playback_capabilities);
    let parity = AndroidParitySnapshot::android_current(&capabilities);
    HealthResponse {
        bridge_version: BRIDGE_VERSION,
        core_version: CORE_VERSION,
        api_version: BRIDGE_API_VERSION,
        target: TARGET,
        capabilities,
        playback_capabilities,
        ui_capabilities,
        parity,
    }
}

fn not_initialized() -> MobileError {
    MobileError::NotInitialized
}

fn bridge_version_inner() -> BridgeResult<String> {
    Ok(BRIDGE_VERSION.to_string())
}

fn bridge_health_inner() -> BridgeResult<String> {
    serialize(&health_response())
}

fn capabilities_inner() -> BridgeResult<String> {
    serialize(&BridgeCapabilitiesResponse::from_exoplayer(
        platform_capabilities(),
    ))
}

fn init_inner(options_json: &str) -> BridgeResult<String> {
    let options: InitOptions = serde_json::from_str(options_json).map_err(|err| {
        MobileError::invalid_input(format!(
            "invalid_json: failed to parse init options JSON: {err}"
        ))
    })?;
    if options.data_dir.trim().is_empty() || options.config_dir.trim().is_empty() {
        return Err(MobileError::invalid_input(
            "invalid_json: init options dataDir and configDir must be non-empty strings",
        ));
    }
    let data_dir = PathBuf::from(options.data_dir);
    let config_dir = PathBuf::from(options.config_dir);
    let cache_dir = options
        .cache_dir
        .filter(|value| !value.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| data_dir.join("cache"));
    let temp_dir = options
        .temp_dir
        .filter(|value| !value.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| cache_dir.join("tmp"));
    let paths = AppPaths::new(
        config_dir.clone(),
        data_dir.clone(),
        cache_dir.clone(),
        temp_dir.clone(),
    );

    let mut guard = lock_state();
    if let Some(existing) = guard.as_ref() {
        if existing.0.paths == paths {
            return serialize(&init_response());
        }
        return Err(MobileError::AlreadyInitialized);
    }

    paths.validate().map_err(map_core_error)?;

    for (label, dir) in [
        ("data", &paths.data_dir),
        ("config", &paths.config_dir),
        ("cache", &paths.cache_dir),
        ("temp", &paths.temp_dir),
    ] {
        std::fs::create_dir_all(dir).map_err(|err| {
            MobileError::io(format!(
                "failed to create {label} directory {}: {err}",
                dir.display()
            ))
        })?;
    }

    init_app_paths(paths.clone()).map_err(map_core_error)?;

    let config_path = paths.config_dir.join(CONFIG_FILE_NAME);
    let config = Config::load_from(&config_path).map_err(map_core_error)?;

    let db_path = paths.data_dir.join(DATABASE_FILE_NAME);
    let db = match LibraryDb::open(&db_path) {
        Ok(db) => db,
        Err(err) => {
            tracing::warn!(
                %err,
                path = %db_path.display(),
                "failed to open library database; falling back to in-memory storage"
            );
            LibraryDb::open_in_memory().map_err(map_core_error)?
        }
    };

    let backend = Arc::new(ExoPlayerBackend::new());
    let event_rx = backend.subscribe_events();
    let backend_trait: Arc<dyn PlaybackBackend> = backend.clone();
    let controller =
        PlaybackController::new(backend_trait, db, config).with_config_path(config_path);
    *guard = Some(SendBridgeState(BridgeState {
        backend,
        controller,
        event_rx,
        paths,
        closed: false,
    }));
    serialize(&init_response())
}

fn shutdown_inner() -> BridgeResult<String> {
    let mut guard = lock_state();
    if let Some(send_state) = guard.as_mut()
        && !send_state.0.closed
    {
        send_state.0.controller.shutdown();
        send_state.0.closed = true;
    }
    serialize(&OkResponse { ok: true })
}

fn ensure_open(state: &BridgeState) -> BridgeResult<()> {
    if state.closed {
        Err(MobileError::Closed)
    } else {
        Ok(())
    }
}

fn snapshot_inner() -> BridgeResult<String> {
    let guard = lock_state();
    let Some(send_state) = guard.as_ref() else {
        return Err(not_initialized());
    };
    let state = &send_state.0;
    ensure_open(state)?;
    let snapshot = BridgeSnapshot::project(
        state.controller.snapshot(),
        state.controller.playlist(),
        state.backend.viewport(),
    );
    serialize(&snapshot)
}

fn dispatch_inner(action_json: &str) -> BridgeResult<String> {
    let mut guard = lock_state();
    let Some(send_state) = guard.as_mut() else {
        return Err(not_initialized());
    };
    let state = &mut send_state.0;
    ensure_open(state)?;
    let action = parse_bridge_action(action_json).map_err(MobileError::invalid_input)?;
    let mut events: Vec<BridgeEvent> = execute_action(&mut state.controller, action)
        .into_iter()
        .map(BridgeEvent::from)
        .collect();
    state.pump_backend_events(&mut events);
    serialize(&BridgeEventsResponse::new(events))
}

fn poll_events_inner() -> BridgeResult<String> {
    let mut guard = lock_state();
    let Some(send_state) = guard.as_mut() else {
        return Err(not_initialized());
    };
    let state = &mut send_state.0;
    ensure_open(state)?;
    let mut events = Vec::new();
    state.pump_backend_events(&mut events);
    serialize(&BridgeEventsResponse::new(events))
}

fn poll_host_commands_inner() -> BridgeResult<String> {
    let guard = lock_state();
    let Some(send_state) = guard.as_ref() else {
        return Err(not_initialized());
    };
    let state = &send_state.0;
    ensure_open(state)?;
    let ops = state.backend.drain_ops();
    serialize(&ops)
}

fn on_host_event_inner(event_json: &str) -> BridgeResult<String> {
    let mut guard = lock_state();
    let Some(send_state) = guard.as_mut() else {
        return Err(not_initialized());
    };
    let state = &mut send_state.0;
    ensure_open(state)?;
    let event = parse_exoplayer_event(event_json).map_err(MobileError::invalid_input)?;
    let mut events = Vec::new();
    // Process marker/control events (LoadStarted, StopApplied, warnings)
    // before translated host events so PlaybackController clears its pending
    // backend marker before MediaLoaded arrives.
    state.pump_backend_events(&mut events);
    let translated = state.backend.handle_host_event(event);
    for playback_event in translated {
        for controller_event in state.controller.handle_backend_event(playback_event) {
            events.push(BridgeEvent::from(controller_event));
        }
    }
    serialize(&BridgeEventsResponse::new(events))
}

fn panic_message(payload: Box<dyn Any + Send>) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_string()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "unknown panic".to_string()
    }
}

fn new_java_string(env: &mut JNIEnv<'_>, value: &str) -> jstring {
    match env.new_string(value) {
        Ok(output) => output.into_raw(),
        Err(err) => {
            let message =
                MobileError::internal(format!("host: failed to allocate Java string: {err}"))
                    .to_string();
            let _ = env.throw_new("java/lang/RuntimeException", message);
            std::ptr::null_mut()
        }
    }
}

fn throw_and_null(env: &mut JNIEnv<'_>, message: &str) -> jstring {
    if let Err(err) = env.throw_new("java/lang/RuntimeException", message) {
        tracing::error!(%err, "failed to throw Java exception from lumina-android-bridge");
    }
    std::ptr::null_mut()
}

fn read_java_string(env: &mut JNIEnv<'_>, input: &JString<'_>) -> BridgeResult<String> {
    env.get_string(input)
        .map(Into::into)
        .map_err(|err| MobileError::internal(format!("host: failed to read Java string: {err}")))
}

fn guard<F>(env: &mut JNIEnv<'_>, f: F) -> jstring
where
    F: FnOnce() -> BridgeResult<String>,
{
    let result = match catch_unwind(AssertUnwindSafe(f)) {
        Ok(result) => result,
        Err(payload) => {
            let detail = panic_message(payload);
            tracing::error!(%detail, "lumina-android-bridge panicked across FFI boundary");
            Err(MobileError::internal(format!(
                "host: internal bridge panic: {detail}"
            )))
        }
    };
    match result {
        Ok(json) => new_java_string(env, &json),
        Err(error) => {
            let message = error.to_string();
            throw_and_null(env, &message)
        }
    }
}

/// `Java_io_github_ethanffu_luminaplayer_bridge_LuminaBridge_nativeBridgeVersion`
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_ethanffu_luminaplayer_bridge_LuminaBridge_nativeBridgeVersion<
    'local,
>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
) -> jstring {
    guard(&mut env, bridge_version_inner)
}

/// `Java_io_github_ethanffu_luminaplayer_bridge_LuminaBridge_nativeBridgeHealth`
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_ethanffu_luminaplayer_bridge_LuminaBridge_nativeBridgeHealth<
    'local,
>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
) -> jstring {
    guard(&mut env, bridge_health_inner)
}

/// `Java_io_github_ethanffu_luminaplayer_bridge_LuminaBridge_nativeCapabilities`
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_ethanffu_luminaplayer_bridge_LuminaBridge_nativeCapabilities<
    'local,
>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
) -> jstring {
    guard(&mut env, capabilities_inner)
}

/// `Java_io_github_ethanffu_luminaplayer_bridge_LuminaBridge_nativeInit`
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_ethanffu_luminaplayer_bridge_LuminaBridge_nativeInit<
    'local,
>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
    options_json: JString<'local>,
) -> jstring {
    let options_json = match read_java_string(&mut env, &options_json) {
        Ok(value) => value,
        Err(error) => return throw_and_null(&mut env, &error.to_string()),
    };
    guard(&mut env, move || init_inner(&options_json))
}

/// `Java_io_github_ethanffu_luminaplayer_bridge_LuminaBridge_nativeShutdown`
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_ethanffu_luminaplayer_bridge_LuminaBridge_nativeShutdown<
    'local,
>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
) -> jstring {
    guard(&mut env, shutdown_inner)
}

/// `Java_io_github_ethanffu_luminaplayer_bridge_LuminaBridge_nativeSnapshot`
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_ethanffu_luminaplayer_bridge_LuminaBridge_nativeSnapshot<
    'local,
>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
) -> jstring {
    guard(&mut env, snapshot_inner)
}

/// `Java_io_github_ethanffu_luminaplayer_bridge_LuminaBridge_nativeDispatch`
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_ethanffu_luminaplayer_bridge_LuminaBridge_nativeDispatch<
    'local,
>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
    action_json: JString<'local>,
) -> jstring {
    let action_json = match read_java_string(&mut env, &action_json) {
        Ok(value) => value,
        Err(error) => return throw_and_null(&mut env, &error.to_string()),
    };
    guard(&mut env, move || dispatch_inner(&action_json))
}

/// `Java_io_github_ethanffu_luminaplayer_bridge_LuminaBridge_nativePollEvents`
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_ethanffu_luminaplayer_bridge_LuminaBridge_nativePollEvents<
    'local,
>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
) -> jstring {
    guard(&mut env, poll_events_inner)
}

/// `Java_io_github_ethanffu_luminaplayer_bridge_LuminaBridge_nativePollHostCommands`
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_ethanffu_luminaplayer_bridge_LuminaBridge_nativePollHostCommands<
    'local,
>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
) -> jstring {
    guard(&mut env, poll_host_commands_inner)
}

/// `Java_io_github_ethanffu_luminaplayer_bridge_LuminaBridge_nativeOnHostEvent`
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_ethanffu_luminaplayer_bridge_LuminaBridge_nativeOnHostEvent<
    'local,
>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
    event_json: JString<'local>,
) -> jstring {
    let event_json = match read_java_string(&mut env, &event_json) {
        Ok(value) => value,
        Err(error) => return throw_and_null(&mut env, &error.to_string()),
    };
    guard(&mut env, move || on_host_event_inner(&event_json))
}
