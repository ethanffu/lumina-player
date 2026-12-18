plugins {
    alias(libs.plugins.android.application) apply false
    alias(libs.plugins.kotlin.android) apply false
    alias(libs.plugins.kotlin.compose) apply false
}

// Convenience aggregate tasks so `gradle test lint assembleDebug` works from
// android/ with a system Gradle installation and no wrapper JAR.
tasks.register("test") {
    dependsOn(":app:testDebugUnitTest")
}

tasks.register("lint") {
    dependsOn(":app:lintDebug")
}

tasks.register("assembleDebug") {
    dependsOn(":app:assembleDebug")
}
