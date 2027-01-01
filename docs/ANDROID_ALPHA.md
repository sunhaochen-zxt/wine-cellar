# Android alpha 1 (ARM64)

This is an installable **development alpha**, not a graphics/game compatibility release.
The manager shares the Flutter UI and Rust core with Linux. The tested Android runtime
path is the GameNative x86-64 Bionic Proton 11.0-3 plus the package-installed Box64
from the previously device-tested diagnostic. Android's native Wine/display/audio
providers are incomplete. DroidDeck and Piperella Hangover are independently
selectable download/cache entries only; they are not yet executable through Cellar.

## Build locally

Use Flutter 3.50.4 / Dart 3.14.4, JDK 21, Android SDK 36, Build Tools 36.0.0,
NDK 28.2.13676358, Rust with `aarch64-linux-android`, and Gradle 9.5.0.
Point `CELLAR_ANDROID_BOX64_APK` at a trusted source-built diagnostic APK and
`CELLAR_ANDROID_BOX64_SHA256` at its exact SHA-256. The staging script verifies
this digest and the two source patches; it accepts both current and legacy
asset names for the same patches. It embeds the MIT notices. The translator
is packaged via the Android native library directory rather than executed
from writable storage. No root or SELinux changes are required.

From `app`, resolve locked pub dependencies then run:

```sh
flutter pub get --enforce-lockfile
flutter test --no-pub test/android_client_test.dart
flutter build apk --release --target-platform android-arm64 \
  --build-name 0.1.0-alpha.1 --build-number 1
```

For a local SDK/Gradle installation without a wrapper binary, set `sdk.dir`,
`flutter.sdk`, `flutter.versionName` and `flutter.versionCode` in
`app/android/local.properties`, then use `gradle :app:assembleRelease
-Ptarget-platform=android-arm64 -Ptarget=lib/main.dart` in `app/android`.
The source tree does not contain any signing key. Alpha builds use the local
development debug signing key; later builds must use that same key for an
in-place update. Do not publish a debug-signed APK as a stable release.

`ANDROID_SDK_ROOT=... scripts/check-android-alpha.sh APK PROBE_APK` verifies
APK signature, package, arm64-only native ELF files, target SDK, alignment,
Flutter assets and byte-for-byte translator identity. These checks and the
host JVM/Rust/Flutter tests do not substitute for a real device run.

## Physical smoke test

1. Install the APK as a separate `org.winecellar.app` app, without replacing
   earlier diagnostic apps. It targets SDK 36, min SDK 31 (Box64 is built for API 31). This alpha is intended for modern Android ARM64 phones.
2. In Components, select **GameNative Proton 11.0-3** and Install. Only this
   entry enables the console runtime. Downloading a Wayland runner does not
   change the active runtime or install automatically.
3. Create a Bottle, open it and choose Run EXE. Select the included harmless
   source-built 64-bit or 32-bit console test executable via the system file
   picker. First launch initializes its private Wine prefix; it may take up to
   two minutes. Observe session logs and exit status. Try a second launch in
   the same Bottle and a separate Bottle to check prefix persistence and isolation.
4. Report the session result and log error tail if a test fails. A graphical
   EXE is not expected to display until the Wayland/X11 transport is connected.

No automatic snapshots or runner switching, no hosted CI. Do not use this
alpha for work-critical applications or expect production game compatibility.
