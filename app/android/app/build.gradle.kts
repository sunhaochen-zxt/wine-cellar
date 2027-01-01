import java.util.Properties
import java.security.MessageDigest

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    // The Flutter Gradle Plugin must be applied after the Android and Kotlin Gradle plugins.
    id("dev.flutter.flutter-gradle-plugin")
}

val box64Apk = providers.environmentVariable("CELLAR_ANDROID_BOX64_APK")
val box64Sha = providers.environmentVariable("CELLAR_ANDROID_BOX64_SHA256")
val piperellaAar = providers.environmentVariable("CELLAR_PIPERELLA_AAR")
val piperellaSha = providers.environmentVariable("CELLAR_PIPERELLA_SHA256")

android {
    namespace = "org.winecellar.app"
    compileSdk = 36
    ndkVersion = "28.2.13676358"

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    defaultConfig {
        // TODO: Specify your own unique Application ID (https://developer.android.com/studio/build/application-id.html).
        applicationId = "org.winecellar.app"
        // You can update the following values to match your application needs.
        // For more information, see: https://flutter.dev/to/review-gradle-config.
        minSdk = when {
            piperellaAar.isPresent -> 36
            box64Apk.isPresent -> 31
            else -> 28
        }
        targetSdk = 36
        ndk { abiFilters += "arm64-v8a" }
        // Uses the version code from pubspec.yaml. When using split APKs, 1000 * ABI_VERSION
        // is added automatically by Flutter. (https://developer.android.com/studio/build/configure-apk-splits#configure-APK-versions)
        // You can force using the value of versionCode by specifying the `-P force-version-code-ignoring-abi=true`
        // flag during build.
        versionCode = flutter.versionCode
        versionName = flutter.versionName
    }

    buildTypes {
        release {
            // TODO: Add your own signing config for the release build.
            // Signing with the debug keys for now, so `flutter run --release` works.
            signingConfig = signingConfigs.getByName("debug")
        }
    }
}

kotlin {
    compilerOptions {
        jvmTarget = org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17
    }
}

flutter {
    source = "../.."
}

// Build the native core from this checkout, never reuse an untracked binary.
val repository = rootProject.projectDir.resolve("../..").canonicalFile
val nativeOutput = layout.buildDirectory.dir("generated/cellarJniLibs")
val localProperties = Properties().apply {
    rootProject.file("local.properties").inputStream().use { load(it) }
}
val sdkDirectory = file(requireNotNull(localProperties.getProperty("sdk.dir")) {
    "Android SDK path is missing"
})
val buildCellarCore by tasks.registering(Exec::class) {
    group = "build"
    description = "Compile Rust core for Android ARM64"
    inputs.files(fileTree(repository.resolve("core/src")), repository.resolve("core/Cargo.toml"),
        repository.resolve("core/Cargo.lock"), repository.resolve("scripts/build-android-core.sh"))
    outputs.dir(nativeOutput)
    commandLine("bash", repository.resolve("scripts/build-android-core.sh").absolutePath,
        nativeOutput.get().asFile.absolutePath,
        sdkDirectory.resolve("ndk/28.2.13676358").absolutePath)
}
android.sourceSets.getByName("main").jniLibs.srcDir(nativeOutput.get().asFile)
tasks.named("preBuild").configure { dependsOn(buildCellarCore) }

// Optional, explicitly pinned translator derived from our source-built CPU
// probe. Without it the Android core remains a metadata-only preview.
val box64Output = layout.buildDirectory.dir("generated/cellarBox64JniLibs")
val box64Notices = layout.buildDirectory.dir("generated/cellarBox64Assets")
if (box64Apk.isPresent) {
    require(box64Sha.isPresent) { "Set CELLAR_ANDROID_BOX64_SHA256" }
    val stageBox64 by tasks.registering(Exec::class) {
        inputs.file(file(box64Apk.get()))
        inputs.property("sha256", box64Sha.get())
        outputs.dir(box64Output)
        outputs.dir(box64Notices)
        commandLine("bash", repository.resolve("scripts/stage-android-box64.sh").absolutePath,
            file(box64Apk.get()).absolutePath, box64Sha.get(), box64Output.get().asFile.absolutePath,
            box64Notices.get().asFile.absolutePath)
    }
    android.sourceSets.getByName("main").jniLibs.srcDir(box64Output.get().asFile)
    android.sourceSets.getByName("main").assets.srcDir(box64Notices.get().asFile)
    android.packaging.jniLibs.useLegacyPackaging = true
    // Preserve the exact device-validated translator executable.
    android.packaging.jniLibs.keepDebugSymbols += "**/libcellar_box64.so"
    tasks.named("preBuild").configure { dependsOn(stageBox64) }
}


// Standalone compositor smoke build only, no renderer capability is enabled
// until a matching runner and a tested endpoint are connected.
if (piperellaAar.isPresent) {
    require(piperellaSha.isPresent) { "Set CELLAR_PIPERELLA_SHA256" }
    val aar = file(piperellaAar.get())
    val digest = MessageDigest.getInstance("SHA-256")
    aar.inputStream().use { input ->
        val buffer = ByteArray(65536)
        while (true) {
            val n = input.read(buffer)
            if (n < 0) break
            digest.update(buffer, 0, n)
        }
    }
    val actual = digest.digest().joinToString("") { "%02x".format(it.toInt() and 0xff) }
    require(actual == piperellaSha.get()) { "Piperella AAR SHA-256 mismatch" }
    dependencies {
        implementation(files(aar))
        implementation("androidx.core:core-ktx:1.15.0")
        implementation("androidx.appcompat:appcompat:1.7.1")
    }
}
