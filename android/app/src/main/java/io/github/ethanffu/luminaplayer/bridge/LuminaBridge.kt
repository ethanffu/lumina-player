package io.github.ethanffu.luminaplayer.bridge

import java.io.File
import org.json.JSONObject

/**
 * Kotlin side of the synchronous JSON-over-JNI bridge for Lumina Player.
 *
 * The native library is built from `crates/lumina-android-bridge`
 * (`liblumina_android_bridge.so`) with cargo-ndk and placed in
 * `app/src/main/jniLibs/<abi>/`. Each `native*` method maps to an exported
 * `Java_io_github_ethanffu_luminaplayer_bridge_LuminaBridge_native*` symbol in
 * that crate and exchanges JSON strings. Native failures are reported as
 * `RuntimeException`; callers should catch and surface them without crashing.
 *
 * Config/data directory initialization intent (v1): call [init] once from app
 * startup with app-private sandbox directories (`filesDir/lumina/data` and
 * `filesDir/lumina/config`). The Rust bridge creates both directories, exports
 * them as `LUMINA_DATA_DIR` and `LUMINA_CONFIG_DIR` before loading
 * `config.toml`/`library.db`, and rejects re-initialization with different
 * directories.
 *
 * The bridge is synchronous and serializes all calls behind a process-wide
 * mutex; call it from a dedicated background dispatcher rather than the main
 * thread once playback polling is wired in Phase 1.
 */
object LuminaBridge {
    private const val LIBRARY_NAME = "lumina_android_bridge"

    init {
        System.loadLibrary(LIBRARY_NAME)
    }

    external fun nativeBridgeVersion(): String
    external fun nativeBridgeHealth(): String
    external fun nativeInit(optionsJson: String): String
    external fun nativeShutdown(): String
    external fun nativeCapabilities(): String
    external fun nativeSnapshot(): String
    external fun nativeDispatch(actionJson: String): String
    external fun nativePollEvents(): String
    external fun nativePollHostCommands(): String
    external fun nativeOnHostEvent(eventJson: String): String

    /**
     * Initialize the bridge with app-private data/config directories.
     *
     * Directories are passed explicitly because `directories::BaseDirs` is not
     * reliable on Android. Calling again with the same paths is idempotent;
     * calling with different paths throws `RuntimeException`.
     */
    fun init(dataDir: File, configDir: File): String {
        val options = JSONObject()
            .put("dataDir", dataDir.absolutePath)
            .put("configDir", configDir.absolutePath)
            .toString()
        return nativeInit(options)
    }
}
