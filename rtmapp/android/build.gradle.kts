// Wraps the library that `cargo ndk` builds (doc/rtmapp.md, "Android") in an APK. Kotlin is built
// into the Android Gradle plugin 9.
plugins {
    id("com.android.application") version "9.5.0"
}

// The Android shell's SDK is read-only: the platform, build tools and NDK named here are exactly
// the ones it holds, or the plugin tries to install them.
android {
    namespace = "com.brcha.rtm"
    compileSdk = 36
    buildToolsVersion = "36.0.0"
    ndkVersion = "30.0.16248370"

    defaultConfig {
        applicationId = "com.brcha.rtm"
        minSdk = 30
        targetSdk = 36
        versionCode = 1
        // The first `version` line of rtmapp/Cargo.toml is the package's.
        versionName = file("../Cargo.toml").readLines()
            .first { it.startsWith("version = ") }.substringAfter('"').substringBefore('"')
        ndk { abiFilters += "arm64-v8a" }
    }

    buildTypes {
        // Beside the release on one phone; the label comes from src/debug.
        debug { applicationIdSuffix = ".debug" }
    }
}
