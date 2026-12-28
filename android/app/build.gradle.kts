import java.util.Properties
import javax.inject.Inject
import org.gradle.process.ExecOperations

plugins {
    id("com.android.application")
}

// Sergi on Android: KompozActivity (the `:kompoz` module) showing the app's library, libsergi.so — the
// workspace's `sergi` crate (app/) built as a cdylib by cargo-ndk for each ABI (`cargoNdk` below), from the
// Cargo workspace one folder up.
val kompozrWorkspace: File = rootProject.file("..").canonicalFile
val rustAbis: List<String> =
    providers.gradleProperty("kompozr.abis").get().split(',').map(String::trim).filter(String::isNotEmpty)
val rustCrate = "sergi"
// VERSION at the repository's root, for every platform; the code grows with it (0.1.0 -> 100), as Konrul's.
val appVersion: String = rootProject.file("../VERSION").readText().trim()
val appVersionCode: Int = appVersion.split(".").map { it.takeWhile(Char::isDigit).toInt() }
    .let { (major, minor, patch) -> major * 10000 + minor * 100 + patch }
val minSdkLevel = 30
val ndkRelease = "29.0.14206865"

// ONNX Runtime's native library, out of its AAR (nothing else of it goes into the APK).
val onnxruntime: Configuration by configurations.creating
val ortJniLibs = tasks.register<Copy>("ortJniLibs") {
    from({ zipTree(onnxruntime.singleFile) }) {
        include("jni/arm64-v8a/libonnxruntime.so")
        eachFile { path = "arm64-v8a/$name" }
    }
    includeEmptyDirs = false
    into(layout.buildDirectory.dir("ortJniLibs"))
}
tasks.named("preBuild") { dependsOn(ortJniLibs) }

android {
    namespace = "com.plyg.sergi"
    compileSdk {
        version = release(36)
    }
    ndkVersion = ndkRelease

    defaultConfig {
        applicationId = "com.plyg.sergi"
        manifestPlaceholders["kompozrLibrary"] = rustCrate
        minSdk = minSdkLevel
        targetSdk = 36
        versionCode = appVersionCode
        versionName = appVersion
        ndk {
            abiFilters += rustAbis
        }
    }

    // Debug and release signed with Konrul's key, as every plyGround app is (Konrul's API permission is granted by
    // signature: docs/konrul-contract.md). First SERGI_KEYSTORE (the .jks), SERGI_KEYSTORE_PASSWORD, SERGI_KEY_ALIAS,
    // SERGI_KEY_PASSWORD (the keystore's password if unset), as CI sets them; else this computer's
    // ~/.android-keys/plyground.properties (storeFile, storePassword, keyAlias, keyPassword; in no repository). With
    // neither, the release APK is unsigned and debug takes Android's debug key.
    data class Key(val file: File, val storePassword: String, val alias: String, val keyPassword: String)
    val home = System.getProperty("user.home")
    val key: Key? = System.getenv("SERGI_KEYSTORE")?.takeIf(String::isNotEmpty)?.let { path ->
        val password = System.getenv("SERGI_KEYSTORE_PASSWORD").orEmpty()
        Key(File(path), password, System.getenv("SERGI_KEY_ALIAS").orEmpty(), System.getenv("SERGI_KEY_PASSWORD") ?: password)
    } ?: File(home, ".android-keys/plyground.properties").takeIf(File::isFile)?.let { file ->
        val p = Properties().apply { file.inputStream().use { load(it) } }
        val text = { name: String -> p.getProperty(name)?.trim().orEmpty() }
        val store = File(text("storeFile").replaceFirst(Regex("^~(?=/|$)"), Regex.escapeReplacement(home)))
        // (only once it is filled in: an empty password or alias would stop every build)
        Key(store, text("storePassword"), text("keyAlias"), text("keyPassword").ifEmpty { text("storePassword") })
            .takeIf { store.isFile && it.storePassword.isNotEmpty() && it.alias.isNotEmpty() }
    }
    signingConfigs {
        if (key != null) create("plyground") {
            storeFile = key.file
            storePassword = key.storePassword
            keyAlias = key.alias
            keyPassword = key.keyPassword
        }
    }
    buildTypes {
        release {
            if (key != null) signingConfig = signingConfigs.getByName("plyground")
        }
        debug {
            if (key != null) signingConfig = signingConfigs.getByName("plyground")
        }
    }

    // libmpv and FFmpeg (scripts/build-libmpv-android.sh puts them here; not in git).
    sourceSets["main"].jniLibs.srcDir("libs")
    sourceSets["main"].jniLibs.srcDir(layout.buildDirectory.dir("ortJniLibs").get().asFile)

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    implementation(project(":kompoz"))
    implementation(project(":kompoz-media"))
    implementation(project(":kompoz-filekit"))
    implementation(project(":kompoz-wallpaper-color-scheme"))
    implementation(project(":kompoz-pip"))
    implementation(project(":kompoz-authentication"))
    // ONNX Runtime (Microsoft's, MIT): only its libonnxruntime.so, taken out of the AAR (`ortJniLibs` below). The
    // AAR itself isn't a dependency: it would add the INTERNET permission and a telemetry initializer.
    onnxruntime("com.microsoft.onnxruntime:onnxruntime-android:1.32.0@aar")
}

/**
 * The app's Rust library for each ABI: `cargo ndk … rustc -p sergi --lib --crate-type cdylib` (the crate is an
 * rlib for the desktop's program and tests; only here a cdylib), each `.so` put where AGP packs it. Cargo knows
 * what is up to date: it runs each build (in a second when nothing changed).
 */
abstract class CargoNdk : DefaultTask() {
    @get:Input abstract val abis: ListProperty<String>
    @get:Input abstract val crate: Property<String>
    @get:Input abstract val profile: Property<String>
    @get:Input abstract val workspace: Property<String>
    @get:Input abstract val ndkDirectory: Property<String>
    @get:Input abstract val platform: Property<Int>
    @get:OutputDirectory abstract val output: DirectoryProperty
    @get:Inject abstract val exec: ExecOperations

    @TaskAction
    fun build() {
        val out = output.get().asFile
        out.deleteRecursively()
        val cargo = mutableListOf("ndk")
        abis.get().forEach { cargo += listOf("-t", it) }
        cargo += listOf("--platform", platform.get().toString(), "rustc", "-p", crate.get(), "--lib")
        cargo += listOf("--crate-type", "cdylib", "--profile", profile.get())
        exec.exec {
            workingDir = File(workspace.get())
            executable = "cargo"
            args(cargo)
            environment("ANDROID_NDK_HOME", ndkDirectory.get())
        }
        val target = System.getenv("CARGO_TARGET_DIR")?.let(::File) ?: File(workspace.get(), "target")
        val profileDir = if (profile.get() == "dev") "debug" else profile.get()
        val triples = mapOf(
            "arm64-v8a" to "aarch64-linux-android",
            "x86_64" to "x86_64-linux-android",
            "armeabi-v7a" to "armv7-linux-androideabi",
            "x86" to "i686-linux-android",
        )
        for (abi in abis.get()) {
            val triple = triples[abi] ?: throw GradleException("no Rust target for the ABI $abi")
            val library = "lib${crate.get()}.so"
            val built = File(target, "$triple/$profileDir/$library")
            if (!built.isFile) throw GradleException("cargo-ndk left no $built")
            built.copyTo(File(out, "$abi/$library"), overwrite = true)
        }
    }
}

val cargoNdk = tasks.register<CargoNdk>("cargoNdk") {
    abis.set(rustAbis)
    crate.set(rustCrate)
    profile.set(providers.gradleProperty("kompozr.cargoProfile"))
    workspace.set(kompozrWorkspace.path)
    ndkDirectory.set(androidComponents.sdkComponents.sdkDirectory.map { it.dir("ndk/$ndkRelease").asFile.path })
    platform.set(minSdkLevel)
    output.set(layout.buildDirectory.dir("rustJniLibs"))
    outputs.upToDateWhen { false }
}

androidComponents {
    onVariants { variant ->
        variant.sources.jniLibs?.addGeneratedSourceDirectory(cargoNdk, CargoNdk::output)
    }
}
