plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.android)
    alias(libs.plugins.kotlin.compose)
}

android {
    namespace = "io.github.ethanffu.luminaplayer"
    compileSdk = 35

    defaultConfig {
        applicationId = "io.github.ethanffu.luminaplayer"
        minSdk = 26
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.0"
    }

    testOptions {
        unitTests {
            isIncludeAndroidResources = true
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    buildFeatures {
        compose = true
    }

    packaging {
        resources {
            excludes += "/META-INF/{AL2.0,LGPL2.1}"
        }
    }

    // In-app Follow System / English / 简体中文 switching requires the app
    // bundle to ship all locale resources rather than Play-installed splits.
    bundle {
        language {
            enableSplit = false
        }
    }
}

kotlin {
    jvmToolchain(17)
}

dependencies {
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.lifecycle.runtime.ktx)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    implementation(libs.androidx.activity.compose)
    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.compose.ui)
    implementation(libs.androidx.compose.ui.tooling.preview)
    implementation(libs.androidx.compose.material3)
    implementation(libs.androidx.media3.exoplayer)
    implementation(libs.androidx.media3.exoplayer.hls)
    implementation(libs.androidx.media3.ui)
    implementation(libs.androidx.media3.session)
    implementation(libs.kotlinx.coroutines.android)

    testImplementation(platform(libs.androidx.compose.bom))
    testImplementation(libs.junit)
    testImplementation(libs.org.json)
    testImplementation(libs.robolectric)
    testImplementation(libs.androidx.test.core)
    testImplementation(libs.androidx.compose.ui.test.junit4)
    debugImplementation(libs.androidx.compose.ui.tooling)
    debugImplementation(libs.androidx.compose.ui.test.manifest)
}

// ---------------------------------------------------------------------------
// Shared i18n catalog projection (synchronized with Prism's shared catalog)
//
// Android P2 UI labels are generated from the single source of truth
// `crates/lumina-ui/assets/i18n_catalog.tsv` (key ids + en/zh_cn copy) rather
// than forking a checked-in copy. The generated Kotlin object is written under
// the module build directory and added as a main source directory, so every
// Gradle build/test derives the same key ids and strings from the shared file.
// ---------------------------------------------------------------------------
val sharedI18nCatalogFile = rootProject.layout.projectDirectory
    .file("../crates/lumina-ui/assets/i18n_catalog.tsv")
val sharedI18nOutputDir = layout.buildDirectory.dir("generated/sharedI18n/kotlin")

val generateSharedI18nCatalog by tasks.registering {
    inputs.file(sharedI18nCatalogFile)
    outputs.dir(sharedI18nOutputDir)
    doLast {
        val source = inputs.files.singleFile
        require(source.isFile) { "Shared i18n catalog not found: ${source.absolutePath}" }
        val en = LinkedHashMap<String, String>()
        val zh = LinkedHashMap<String, String>()
        source.readLines(Charsets.UTF_8).forEach { rawLine ->
            val line = rawLine.trimEnd('\r')
            if (line.isBlank() || line.startsWith("#")) return@forEach
            val columns = line.split('\t')
            if (columns.size < 4) return@forEach
            fun unescape(value: String): String {
                val out = StringBuilder(value.length)
                var index = 0
                while (index < value.length) {
                    val ch = value[index]
                    if (ch == '\\' && index + 1 < value.length) {
                        when (val next = value[index + 1]) {
                            '\\' -> out.append('\\')
                            't' -> out.append('\t')
                            'n' -> out.append('\n')
                            'r' -> out.append('\r')
                            else -> out.append(next)
                        }
                        index += 2
                    } else {
                        out.append(ch)
                        index += 1
                    }
                }
                return out.toString()
            }
            val id = columns[0].trim()
            if (id.isEmpty()) return@forEach
            en[id] = unescape(columns[2])
            zh[id] = unescape(columns[3])
        }
        require(en.isNotEmpty()) { "Shared i18n catalog contained no keys: ${source.absolutePath}" }
        val outDir = outputs.files.singleFile
        val packageDir = File(outDir, "io/github/ethanffu/luminaplayer/i18n")
        packageDir.mkdirs()
        fun kotlinLiteral(value: String): String {
            val escaped = buildString(value.length + 8) {
                for (ch in value) {
                    when (ch) {
                        '\\' -> append("\\\\")
                        '"' -> append("\\\"")
                        '$' -> append("\\$")
                        '\n' -> append("\\n")
                        '\r' -> append("\\r")
                        '\t' -> append("\\t")
                        else -> append(ch)
                    }
                }
            }
            return "\"$escaped\""
        }
        val builder = StringBuilder()
        builder.append("package io.github.ethanffu.luminaplayer.i18n\n\n")
        builder.append("/** Generated from crates/lumina-ui/assets/i18n_catalog.tsv. Do not edit by hand. */\n")
        builder.append("object SharedI18nCatalog {\n")
        fun emitChunked(mapName: String, entries: Map<String, String>) {
            val chunks = entries.entries.toList().chunked(220)
            chunks.forEachIndexed { chunkIndex, chunk ->
                builder.append("    private fun ${mapName}Chunk${chunkIndex}(): Map<String, String> = buildMap {\n")
                for ((key, value) in chunk) {
                    builder.append("        put(${kotlinLiteral(key)}, ${kotlinLiteral(value)})\n")
                }
                builder.append("    }\n\n")
            }
            builder.append("    val ${mapName}: Map<String, String> = buildMap {\n")
            chunks.indices.forEach { chunkIndex ->
                builder.append("        putAll(${mapName}Chunk${chunkIndex}())\n")
            }
            builder.append("    }\n\n")
        }
        emitChunked("en", en)
        emitChunked("zhCn", zh)
        builder.append("    val keys: Set<String> get() = en.keys\n")
        builder.append("}\n")
        File(packageDir, "SharedI18nCatalog.kt").writeText(builder.toString(), Charsets.UTF_8)
    }
}

android.sourceSets.getByName("main").java.srcDir(sharedI18nOutputDir)
tasks.named("preBuild") {
    dependsOn(generateSharedI18nCatalog)
}
