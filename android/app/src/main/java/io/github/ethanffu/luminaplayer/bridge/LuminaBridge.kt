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
 * Library loading is tolerant: if the `.so` is absent (for example a plain
 * `assembleDebug` without a cargo-ndk step), [isNativeLibraryLoaded] is false
 * and `loadError` carries the `UnsatisfiedLinkError` message. [BridgeManager]
 * checks this flag before calling native methods so the Compose shell still
 * launches and explains that the native bridge is unavailable instead of
 * crashing during object initialization.
 *
 * Config/data directory initialization: call [init] once from app startup with
 * app-private sandbox directories (`filesDir/lumina/data` and
 * `filesDir/lumina/config`). The Rust bridge creates the data/config/cache/temp
 * directories and injects them through `lumina_core::init_app_paths(AppPaths)`
 * before loading `config.toml`/`library.db`; it rejects re-initialization with
 * different directories.
 */
object LuminaBridge {
    private const val LIBRARY_NAME = "lumina_android_bridge"

    private val libraryLoadError: Throwable? = try {
        System.loadLibrary(LIBRARY_NAME)
        null
    } catch (error: UnsatisfiedLinkError) {
        error
    }

    /** True when `liblumina_android_bridge.so` loaded successfully. */
    val isNativeLibraryLoaded: Boolean get() = libraryLoadError == null

    /** Human-readable load failure for diagnostics when the library is absent. */
    val loadError: String?
        get() = libraryLoadError?.message ?: libraryLoadError?.javaClass?.simpleName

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
