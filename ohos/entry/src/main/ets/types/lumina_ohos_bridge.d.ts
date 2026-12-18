/**
 * Hand-written ArkTS declaration for the Rust NAPI bridge module
 * `liblumina_ohos_bridge.so` (NAPI module name `lumina_ohos_bridge`).
 *
 * All functions are synchronous and exchange JSON strings. Failures throw a
 * JavaScript Error; ArkTS callers must catch and surface them without crashing.
 * Keep this contract in sync with crates/lumina-ohos-bridge.
 */
declare module 'liblumina_ohos_bridge.so' {
  export interface LuminaOhosBridge {
    /** Bridge semver string, e.g. "0.1.0". */
    bridgeVersion(): string;
    /** JSON bridge health object: bridgeVersion, coreVersion, apiVersion, target, capabilities. */
    bridgeHealth(): string;
    /**
     * Initialise the singleton bridge once.
     * @param optionsJson {"dataDir":"<sandbox>/lumina/data","configDir":"<sandbox>/lumina/config"}
     */
    init(optionsJson: string): string;
    /** Shut down the controller and backend; idempotent. */
    shutdown(): string;
    /** JSON capability object for the AVPlayer backend. */
    capabilities(): string;
    /** JSON snapshot: status, title, source, position, duration, volume, muted, speed, buffering, tracks, chapters, viewport, playlist. */
    snapshot(): string;
    /**
     * Dispatch a high-level action.
     * Actions: open_source, play, pause, toggle_pause, stop, seek_absolute,
     * seek_relative, set_volume, set_muted, set_speed, resize_viewport
     * ({"action":"resize_viewport","width":<vp>,"height":<vp>}; zero and
     * non-positive dimensions are ignored, values are clamped by the bridge).
     * Returns {"events":[BridgeEvent...]}.
     */
    dispatch(actionJson: string): string;
    /** Drain controller/bridge events: {"events":[BridgeEvent...]}. */
    pollEvents(): string;
    /** Drain pending AVPlayer ops (JSON array, each with seq/generation/op). */
    pollAvCommands(): string;
    /**
     * Report one AVPlayer event to the bridge.
     * Types: prepared, state, position, buffering, completed, error, warning,
     * tracks, command_result.
     */
    onAvPlayerEvent(eventJson: string): string;
  }

  const bridge: LuminaOhosBridge;
  export default bridge;
}
