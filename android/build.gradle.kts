// Versions figées le 2026-12-10 (ADR 0004). Kotlin intégré à AGP 9 : le plugin
// Compose aligne la version de Kotlin.
plugins {
    id("com.android.application") version "9.5.3" apply false
    id("org.jetbrains.kotlin.plugin.compose") version "2.4.21" apply false
}
