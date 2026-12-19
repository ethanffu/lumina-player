//! # lumina-ohos-bridge
//!
//! Synchronous JSON-over-NAPI bridge between the HarmonyOS ArkTS shell and the
//! pure-Rust `lumina-core` playback controller / `lumina-backend-ohos`
//! AVPlayer adapter contract.
//!
//! The exported module functions are camelCase in ArkTS:
//! `bridgeVersion`, `bridgeHealth`, `init`, `shutdown`, `capabilities`,
//! `snapshot`, `dispatch`, `pollEvents`, `pollAvCommands`,
//! `onAvPlayerEvent`.
//!
//! All calls share one process-wide singleton guarded by a `Mutex`; the v1
//! ArkTS host calls them on the main thread and never panics across FFI.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use crossbeam_channel::Receiver;
use lumina_backend_ohos::{
    AvPlayerBackend, AvPlayerCapabilities, BridgeCapabilitiesResponse, BridgeCapabilityMetadata,
    BridgeEvent, BridgeEventAssembler, BridgeEventsResponse, BridgeSnapshot, ContentSnapshotCache,
    SubtitleCue, SubtitleStyle, execute_action_with_backend, parse_av_player_event,
    parse_bridge_action, validate_bridge_action,
};
use lumina_core::config::{AppPaths, CONFIG_FILE_NAME, DATABASE_FILE_NAME, init_app_paths};
use lumina_core::{
    Config, CoreError, LibraryDb, PlaybackBackend, PlaybackController, PlaybackEvent,
};
use napi_derive_ohos::napi;
use napi_ohos::Error;
use serde::{Deserialize, Serialize};

const BRIDGE_VERSION: &str = env!("CARGO_PKG_VERSION");
// Both crates inherit the workspace package version, so the core version is
// currently identical to the bridge crate version.
const CORE_VERSION: &str = env!("CARGO_PKG_VERSION");
const BRIDGE_API_VERSION: u32 = 1;
const TARGET: &str = "ohos";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InitOptions {
    data_dir: String,
    config_dir: String,
    /// Optional explicit cache directory; defaults to `<dataDir>/cache`.
    #[serde(default)]
    cache_dir: Option<String>,
    /// Optional explicit temp directory; defaults to `<cacheDir>/tmp`.
    #[serde(default)]
    temp_dir: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct InitResponse {
    ok: bool,
    bridge_version: &'static str,
    core_version: &'static str,
    capabilities: AvPlayerCapabilities,
    #[serde(flatten)]
    capability_metadata: BridgeCapabilityMetadata,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct HealthResponse {
    bridge_version: &'static str,
    core_version: &'static str,
    api_version: u32,
    target: &'static str,
    capabilities: AvPlayerCapabilities,
    #[serde(flatten)]
    capability_metadata: BridgeCapabilityMetadata,
}

#[derive(Debug, Serialize)]
struct OkResponse {
    ok: bool,
}

struct BridgeState {
    backend: Arc<AvPlayerBackend>,
    controller: PlaybackController,
    event_rx: Receiver<PlaybackEvent>,
    paths: AppPaths,
    event_assembler: BridgeEventAssembler,
    content_cache: ContentSnapshotCache,
}

fn events_affect_content(events: &[BridgeEvent]) -> bool {
    events.iter().any(|event| {
        matches!(
            event,
            BridgeEvent::HistoryChanged
                | BridgeEvent::SavedPlaylistsChanged
                | BridgeEvent::LibraryChanged
                | BridgeEvent::FavoritesChanged
        )
    })
}

impl BridgeState {
    fn pump_backend_events(&mut self, events: &mut Vec<BridgeEvent>) {
        while let Ok(event) = self.event_rx.try_recv() {
            let controller_events = self.controller.handle_backend_event(event);
            self.event_assembler
                .push_controller_events(events, controller_events);
        }
    }

    fn observe_subtitle_cue(&mut self, events: &mut Vec<BridgeEvent>) {
        let cue = self
            .controller
            .active_subtitle_cue()
            .map(|(_, cue)| (cue.text.clone(), cue.start_secs, cue.end_secs));
        let observed = cue
            .as_ref()
            .map(|(text, start, end)| (text.as_str(), *start, *end));
        self.event_assembler.observe_cue(events, observed);
    }
}

/// `PlaybackController` stores `Arc<dyn PlaybackBackend>`; the core trait only
/// requires `Send` (not `Sync`), so the trait object wrapper is not `Send` even
/// though the concrete `AvPlayerBackend` is `Send + Sync`. NAPI v1 calls run on
/// the ArkTS main thread and this wrapper is only ever accessed through the
/// process-wide mutex, which serializes all access.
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

fn not_initialized() -> Error {
    Error::from_reason("not_initialized: bridge is not initialized; call init first")
}

fn serialize<T: Serialize>(value: &T) -> napi_ohos::Result<String> {
    serde_json::to_string(value)
        .map_err(|err| Error::from_reason(format!("host: failed to serialize response: {err}")))
}

fn init_response() -> InitResponse {
    let capabilities = AvPlayerBackend::avplayer_capabilities();
    let capability_metadata = BridgeCapabilityMetadata::from_capabilities(&capabilities);
    InitResponse {
        ok: true,
        bridge_version: BRIDGE_VERSION,
        core_version: CORE_VERSION,
        capabilities,
        capability_metadata,
    }
}

fn health_response() -> HealthResponse {
    let capabilities = AvPlayerBackend::avplayer_capabilities();
    let capability_metadata = BridgeCapabilityMetadata::from_capabilities(&capabilities);
    HealthResponse {
        bridge_version: BRIDGE_VERSION,
        core_version: CORE_VERSION,
        api_version: BRIDGE_API_VERSION,
        target: TARGET,
        capabilities,
        capability_metadata,
    }
}

fn ensure_app_dir(path: &std::path::Path, label: &str) -> napi_ohos::Result<()> {
    std::fs::create_dir_all(path).map_err(|err| {
        Error::from_reason(format!(
            "core: failed to create {label} directory {}: {err}",
            path.display()
        ))
    })
}

fn guard<F>(f: F) -> napi_ohos::Result<String>
where
    F: FnOnce() -> napi_ohos::Result<String>,
{
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(result) => result,
        Err(payload) => {
            let detail = if let Some(text) = payload.downcast_ref::<&str>() {
                (*text).to_string()
            } else if let Some(text) = payload.downcast_ref::<String>() {
                text.clone()
            } else {
                "unknown panic".to_string()
            };
            tracing::error!(%detail, "lumina-ohos-bridge panicked across FFI boundary");
            Err(Error::from_reason(format!(
                "host: internal bridge panic: {detail}"
            )))
        }
    }
}

fn init_inner(options_json: &str) -> napi_ohos::Result<String> {
    let options: InitOptions = serde_json::from_str(options_json).map_err(|err| {
        Error::from_reason(format!(
            "invalid_json: failed to parse init options JSON: {err}"
        ))
    })?;
    if options.data_dir.trim().is_empty() || options.config_dir.trim().is_empty() {
        return Err(Error::from_reason(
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
    let paths = AppPaths::new(config_dir, data_dir, cache_dir, temp_dir);

    let mut guard = lock_state();
    if let Some(existing) = guard.as_ref() {
        if existing.0.paths == paths {
            return serialize(&init_response());
        }
        return Err(Error::from_reason(
            "already_initialized: bridge is already initialized with different directories",
        ));
    }

    // Validate explicit paths before touching the filesystem, then install
    // them through the shared T3 AppPaths contract instead of process-wide
    // environment variables.
    paths
        .validate()
        .map_err(|err| Error::from_reason(format!("invalid_json: {err}")))?;
    ensure_app_dir(&paths.data_dir, "data")?;
    ensure_app_dir(&paths.config_dir, "config")?;
    ensure_app_dir(&paths.cache_dir, "cache")?;
    ensure_app_dir(&paths.temp_dir, "temp")?;
    match init_app_paths(paths.clone()) {
        Ok(()) => {}
        Err(CoreError::InvalidInput(err)) => {
            return Err(Error::from_reason(format!("invalid_json: {err}")));
        }
        Err(CoreError::Config(err)) => {
            return Err(Error::from_reason(format!("already_initialized: {err}")));
        }
        Err(err) => return Err(Error::from_reason(format!("core: {err}"))),
    }

    let config_path = paths.config_dir.join(CONFIG_FILE_NAME);
    let config = Config::load_from(&config_path)
        .map_err(|err| Error::from_reason(format!("core: {err}")))?;

    let db_path = paths.data_dir.join(DATABASE_FILE_NAME);
    let db = match LibraryDb::open(&db_path) {
        Ok(db) => db,
        Err(err) => {
            tracing::warn!(
                %err,
                path = %db_path.display(),
                "failed to open library database; falling back to in-memory storage"
            );
            LibraryDb::open_in_memory().map_err(|err| Error::from_reason(format!("core: {err}")))?
        }
    };

    let backend = Arc::new(AvPlayerBackend::new());
    let event_rx = backend.subscribe_events();
    let backend_trait: Arc<dyn PlaybackBackend> = backend.clone();
    let controller =
        PlaybackController::new(backend_trait, db, config).with_config_path(config_path);
    *guard = Some(SendBridgeState(BridgeState {
        backend,
        controller,
        event_rx,
        paths,
        event_assembler: BridgeEventAssembler::default(),
        content_cache: ContentSnapshotCache::new(),
    }));
    serialize(&init_response())
}

/// Bridge crate version string (`"0.1.0"`).
#[napi]
pub fn bridge_version() -> napi_ohos::Result<String> {
    guard(|| Ok(BRIDGE_VERSION.to_string()))
}

/// JSON health/version/capability summary for the ArkTS shell.
#[napi]
pub fn bridge_health() -> napi_ohos::Result<String> {
    guard(|| serialize(&health_response()))
}

/// OHOS AVPlayer capability snapshot (JSON), including additive
/// `playbackCapabilities` and `uiCapabilities` fields alongside the existing
/// platform capability object.
#[napi]
pub fn capabilities() -> napi_ohos::Result<String> {
    guard(|| {
        serialize(&BridgeCapabilitiesResponse::from_capabilities(
            AvPlayerBackend::avplayer_capabilities(),
        ))
    })
}

/// Initialize the process-wide bridge singleton with app sandbox directories.
#[napi]
pub fn init(options_json: String) -> napi_ohos::Result<String> {
    guard(|| init_inner(&options_json))
}

/// Persist state and stop the backend; idempotent.
#[napi]
pub fn shutdown() -> napi_ohos::Result<String> {
    guard(|| {
        let mut guard = lock_state();
        if let Some(send_state) = guard.as_mut() {
            send_state.0.controller.shutdown();
        }
        serialize(&OkResponse { ok: true })
    })
}

/// Current projected player/playlist snapshot (JSON).
#[napi]
pub fn snapshot() -> napi_ohos::Result<String> {
    guard(|| {
        let mut guard = lock_state();
        let Some(send_state) = guard.as_mut() else {
            return Err(not_initialized());
        };
        let state = &mut send_state.0;
        let config = state.controller.config();
        let subtitle_style = SubtitleStyle::from_config(&config.subtitles);
        let active_subtitle_cue =
            state
                .controller
                .active_subtitle_cue()
                .map(|(_, cue)| SubtitleCue {
                    text: cue.text.clone(),
                    start_secs: Some(cue.start_secs),
                    end_secs: Some(cue.end_secs),
                });
        let subtitle_candidates = state.backend.subtitle_candidates().candidates;
        let content = {
            let session = state.backend.content_state();
            let scan = state.backend.library_scan_view();
            state
                .content_cache
                .snapshot(&state.controller, &session, &scan)
                .clone()
        };
        let snapshot = BridgeSnapshot::project_full(
            state.controller.snapshot(),
            state.controller.playlist(),
            state.backend.viewport(),
            state.backend.surface_id().as_deref(),
            &config.appearance,
            subtitle_style,
            &config.subtitles.codepage,
            config.subtitles.auto_load,
            active_subtitle_cue,
            subtitle_candidates,
        )
        .with_content(content);
        serialize(&snapshot)
    })
}

/// Dispatch one high-level bridge action (JSON) and return resulting events.
#[napi]
pub fn dispatch(action_json: String) -> napi_ohos::Result<String> {
    guard(|| {
        let mut guard = lock_state();
        let Some(send_state) = guard.as_mut() else {
            return Err(not_initialized());
        };
        let action = parse_bridge_action(&action_json).map_err(Error::from_reason)?;
        let discover = matches!(
            action,
            lumina_backend_ohos::BridgeAction::DiscoverExternalSubtitles { .. }
        );
        let capabilities = AvPlayerBackend::avplayer_capabilities();
        validate_bridge_action(&action, &capabilities).map_err(Error::from_reason)?;
        let state = &mut send_state.0;
        let backend = state.backend.clone();
        let mut events: Vec<BridgeEvent> = Vec::new();
        let controller_events =
            execute_action_with_backend(&mut state.controller, &backend, action);
        state
            .event_assembler
            .push_controller_events(&mut events, controller_events);
        state.pump_backend_events(&mut events);
        if discover {
            let candidates = state.backend.subtitle_candidates().candidates;
            state
                .event_assembler
                .push_discovery(&mut events, candidates);
        }
        state.observe_subtitle_cue(&mut events);
        state.content_cache.invalidate();
        serialize(&BridgeEventsResponse::new(events))
    })
}

/// Drain backend events into the controller and return resulting events.
#[napi]
pub fn poll_events() -> napi_ohos::Result<String> {
    guard(|| {
        let mut guard = lock_state();
        let Some(send_state) = guard.as_mut() else {
            return Err(not_initialized());
        };
        let mut events = Vec::new();
        send_state.0.pump_backend_events(&mut events);
        send_state.0.observe_subtitle_cue(&mut events);
        if events_affect_content(&events) {
            send_state.0.content_cache.invalidate();
        }
        serialize(&BridgeEventsResponse::new(events))
    })
}

/// Drain queued AVPlayer ops for ArkTS as a JSON array.
#[napi]
pub fn poll_av_commands() -> napi_ohos::Result<String> {
    guard(|| {
        let guard = lock_state();
        let Some(send_state) = guard.as_ref() else {
            return Err(not_initialized());
        };
        let ops = send_state.0.backend.drain_ops();
        serialize(&ops)
    })
}

/// Translate one ArkTS AVPlayer event (JSON) and return resulting events.
#[napi]
pub fn on_av_player_event(event_json: String) -> napi_ohos::Result<String> {
    guard(|| {
        let mut guard = lock_state();
        let Some(send_state) = guard.as_mut() else {
            return Err(not_initialized());
        };
        let event = parse_av_player_event(&event_json).map_err(Error::from_reason)?;
        let state = &mut send_state.0;
        let mut events = Vec::new();
        // Process marker/control events (LoadStarted, StopApplied, warnings)
        // before translated host events so PlaybackController clears its
        // pending backend marker before MediaLoaded arrives.
        state.pump_backend_events(&mut events);
        let translated = state.backend.handle_host_event(event);
        for playback_event in translated {
            let controller_events = state.controller.handle_backend_event(playback_event);
            state
                .event_assembler
                .push_controller_events(&mut events, controller_events);
        }
        state.observe_subtitle_cue(&mut events);
        if events_affect_content(&events) {
            state.content_cache.invalidate();
        }
        serialize(&BridgeEventsResponse::new(events))
    })
}
