plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "org.pointage.app"
    compileSdk = 37
    ndkVersion = "30.0.16248370"

    defaultConfig {
        applicationId = "org.pointage.app"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
    }

    buildFeatures { compose = true }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    sourceSets.named("main") {
        jniLibs.directories += layout.buildDirectory.dir("rust/jniLibs").get().asFile.path
        kotlin.directories += layout.buildDirectory.dir("generated/uniffi").get().asFile.path
    }
}

dependencies {
    val compose = platform("androidx.compose:compose-bom:2026.09.00")
    implementation(compose)
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.activity:activity-compose:1.13.0")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.11.1")
    // UniFFI appelle la bibliothèque Rust par JNA (5.12 au moins).
    implementation("net.java.dev.jna:jna:5.19.1@aar")
    // Scan et dessin des QR par la caméra, sans services Google Play (ADR 0005).
    implementation("com.journeyapps:zxing-android-embedded:4.3.0")
    // Synchro périodique en arrière-plan.
    implementation("androidx.work:work-runtime-ktx:2.12.0")
    // Réveil par UnifiedPush (distributeur ntfy) quand un dépôt arrive dans la boîte.
    implementation("org.unifiedpush.android:connector:3.3.6")
}

// ---------- cœur Rust (ADR 0004) ----------
// cargo-ndk compile pointage-ffi pour les téléphones, puis UniFFI génère les
// liaisons Kotlin depuis la bibliothèque compilée. Prérequis : Rust, les cibles
// Android (rustup target add aarch64-linux-android armv7-linux-androideabi),
// cargo-ndk et le NDK indiqué plus haut.
val racine = rootProject.projectDir.parentFile
val jniRust = layout.buildDirectory.dir("rust/jniLibs")
val liaisons = layout.buildDirectory.dir("generated/uniffi")

val ndk = androidComponents.sdkComponents.ndkDirectory

val compilerRust = tasks.register<Exec>("compilerRust") {
    workingDir = racine
    doFirst { environment("ANDROID_NDK_HOME", ndk.get().asFile.path) }
    commandLine(
        "cargo", "ndk", "-t", "arm64-v8a", "-t", "armeabi-v7a", "-P", "26",
        "-o", jniRust.get().asFile.path, "build", "--release", "-p", "pointage-ffi",
    )
    inputs.dir(File(racine, "core/src"))
    inputs.dir(File(racine, "ffi/src"))
    outputs.dir(jniRust)
}

val genererLiaisons = tasks.register<Exec>("genererLiaisons") {
    dependsOn(compilerRust)
    workingDir = racine
    commandLine(
        "cargo", "run", "-q", "-p", "pointage-ffi", "--features", "bindgen", "--bin", "uniffi-bindgen", "--",
        "generate", "--library", jniRust.get().file("arm64-v8a/libpointage_ffi.so").asFile.path,
        "--language", "kotlin", "--no-format", "--out-dir", liaisons.get().asFile.path,
    )
    inputs.dir(jniRust)
    outputs.dir(liaisons)
}

tasks.named("preBuild") { dependsOn(genererLiaisons) }
