plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

// -PmarkiiVersion=0.7.0 (CI passes the version from crates/markii-gpui/Cargo.toml)
val markiiVersion = (project.findProperty("markiiVersion") as String?) ?: "0.7.0"

android {
    namespace = "com.akaineko.markii"
    compileSdk = 35

    defaultConfig {
        applicationId = "com.akaineko.markii"
        // Quest / Pico run Android 10+; 19 (Android 4.4) keeps old tablets usable as a stream deck.
        // Newer calls are behind version checks (Compat.kt, DeviceInfo, Material You).
        minSdk = 19
        targetSdk = 34
        versionName = markiiVersion
        versionCode = markiiVersion.split(".").map { it.toIntOrNull() ?: 0 }.let { (it.getOrElse(0) { 0 } * 10000) + (it.getOrElse(1) { 0 } * 100) + it.getOrElse(2) { 0 } }
    }

    // Fixed key so updates install over the old app (CI: GitHub secrets).
    // Without it (local builds) the release falls back to the debug key.
    val ks = System.getenv("MARKII_KEYSTORE")?.let { file(it) }?.takeIf { it.exists() }
    signingConfigs {
        if (ks != null) {
            create("markii") {
                storeFile = ks
                storePassword = System.getenv("MARKII_KEYSTORE_PASSWORD")
                keyAlias = "markii"
                keyPassword = System.getenv("MARKII_KEYSTORE_PASSWORD")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            // installed by sideload (adb / SideQuest / Pico developer mode); not a store build
            signingConfig = signingConfigs.findByName("markii") ?: signingConfigs.getByName("debug")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions {
        jvmTarget = "17"
    }
}
