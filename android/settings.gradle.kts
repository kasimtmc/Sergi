// Gallery on Android: the app (`:app`) and KompozR's Android side (`:kompoz`, the Kotlin half of kompoz-platform),
// the Rust library built by cargo-ndk from the app's build (`./gradlew
// assembleDebug`, or `cargo xtask package android --manifest-path ../Cargo.toml` from KompozR).

pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}

// kompoz-platform's android/ module, where Cargo has the crate (a path dependency's folder, or the checkout of a git
// one): `cargo metadata`'s manifest of kompoz-platform; its android-media/ module beside it.
val kompozPlatform: File = run {
    val process = ProcessBuilder("cargo", "metadata", "--format-version", "1", "--manifest-path",
        rootDir.resolve("../Cargo.toml").path)
        .redirectError(ProcessBuilder.Redirect.INHERIT)
        .start()
    val json = process.inputStream.bufferedReader().readText()
    if (process.waitFor() != 0) throw GradleException("cargo metadata failed for ../Cargo.toml")
    val manifest = Regex("\"manifest_path\":\"((?:[^\"\\\\]|\\\\.)*)\"").findAll(json)
        .map { File(it.groupValues[1].replace("\\\\", "\\")) }
        .firstOrNull { it.parentFile.name == "kompoz-platform" }
        ?: throw GradleException("kompoz-platform isn't among the app's crates (cargo metadata)")
    manifest.parentFile
}

rootProject.name = "sergi"
include(":app")
include(":kompoz")
project(":kompoz").projectDir = kompozPlatform.resolve("android")
// (no `:kompoz-media`: without it KompozR plays video on its own MediaCodec engine, not ExoPlayer)
