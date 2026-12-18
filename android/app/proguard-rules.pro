# Lumina Player ProGuard/R8 rules (P0 skeleton; release minification is off).
# If minification is enabled later, keep the JNI bridge class and native
# method names that map to the exported Java_...JNI symbols in
# crates/lumina-android-bridge.
-keep class io.github.ethanffu.luminaplayer.bridge.LuminaBridge { *; }
