// Sergi on Android: the app (`:app`) and KompozR's Android side (`:kompoz`, the Kotlin half of kompoz-platform),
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

// KompozR's Android modules, where Cargo has their crates (a path dependency's folder, or the checkout of a git one):
// `cargo metadata`'s manifests. kompoz-platform's android/ module is `:kompoz` (KompozActivity, what every module
// compiles against); a library's is its crate's name. Only the libraries Sergi uses on the phone and that bring no
// Google dependency: the authentication prompt (the phone's own lock for hidden albums).
val kompozModules: Map<String, File> = run {
    val process = ProcessBuilder("cargo", "metadata", "--format-version", "1", "--manifest-path",
        rootDir.resolve("../Cargo.toml").path)
        .redirectError(ProcessBuilder.Redirect.INHERIT)
        .start()
    val json = process.inputStream.bufferedReader().readText()
    if (process.waitFor() != 0) throw GradleException("cargo metadata failed for ../Cargo.toml")
    val crates = Regex("\"manifest_path\":\"((?:[^\"\\\\]|\\\\.)*)\"").findAll(json)
        .map { File(it.groupValues[1].replace("\\\\", "\\")).parentFile }
        .associateBy { it.name }
    mapOf("kompoz" to "kompoz-platform", "kompoz-authentication" to "kompoz-authentication").mapValues { (_, crate) ->
        crates[crate]?.resolve("android") ?: throw GradleException("$crate isn't among the app's crates (cargo metadata)")
    }
}

rootProject.name = "sergi"
include(":app")
for ((name, dir) in kompozModules) {
    include(":$name")
    project(":$name").projectDir = dir
}
// (no `:kompoz-media`: it brings Media3's ExoPlayer; Sergi plays video on KompozR's own MediaCodec engine)
