# Android development branch

Status: **native manager foundation only**. Linux `main` is not changed by
this branch. Android is not yet a functioning Wine runtime, and an APK build
is not evidence that Windows programs work.

## First vertical slice

- Keep the Flutter Bottle pages and typed protocol-v1 client. Android uses a
  private Flutter MethodChannel, an application-process Java bridge, and a
  Rust JNI library, rather than spawning the Linux stdio daemon.
- The native worker serializes calls without blocking the main thread. A new
  Activity reuses the application-process core; closing a Flutter client does
  not own or terminate the native core. Process death is not session survival.
- Store Bottle metadata under the application's `filesDir/wine-cellar`;
  language preferences use a separate app-private directory. No root, broad
  storage permission, external device access or Linux Wine runner is assumed.
- The initial provider creates, lists, renames and saves Bottle settings using
  the existing validated JSON catalog. It intentionally rejects real prefix
  creation, runner installation, EXE execution, components and snapshots.
  Capability flags and the preview UI make those limitations visible.

## Build and checks

First supported build host: x86-64 Linux, Flutter 3.50.4 / Dart 3.14.4,
JDK 21, Android SDK 36, NDK r28c (28.2.13676358), Rust with the
`aarch64-linux-android` target. The application currently packages
`arm64-v8a` only and declares minSdk 28/targetSdk 36. The Rust library is
built by Gradle before packaging via `scripts/build-android-core.sh`, not
downloaded as a prebuilt. Use the usual local SDK and dependency caches.

```sh
rustup target add aarch64-linux-android
cargo test --locked --manifest-path core/Cargo.toml
scripts/check-android-jni-host.sh  # actual Java/Rust JNI on a Linux JVM
cd app
flutter pub get
flutter analyze
flutter test
flutter build apk --debug --target-platform android-arm64
```

The host JNI test is not a device test. Check 16 KiB ELF/ZIP alignment for the
whole APK after packaging; the Rust core uses NDK r28c with 16 KiB LOAD
alignment. Test on both 4 KiB and 16 KiB configurations. Do not lower target SDK
or disable security controls just to make a runtime load.

## Runtime integration (next gate)

| Service | Candidate and acceptance criterion |
| --- | --- |
| Runtime | Prefer a source-buildable Android Bionic ARM64EC Wine + FEX pairing; alternatively standard x86-64 Wine via Box64. Verify loader, wineserver, WoW64 layout, translations and actual PE32/PE32+ console execution. Pin coherent ABI/versions; do not copy Wine unixlibs between releases. |
| Display | Dedicated native Activity/SurfaceView with embedded Wayland compositor; validate shared-memory frames first, then DMA-BUF GPU buffers, synchronization and resize. Embedded X11 is an optional fallback. No frame rendering through Flutter. |
| CPU and GPU | Separate translator and Vulkan driver providers, testing Turnip on Adreno 740 first. Use system Vulkan where supported; DXVK/VKD3D builds must match the runtime ABI and driver capabilities. |
| Storage | SAF user-granted files, private Bottle prefix and explicit import/copy when a document URI has no usable local path. Never treat a URI as a Unix path. |
| Process/audio/input | Application-owned runtime supervision and independent display lifecycle; capture own stdout/stderr, reconcile after process restart, basic keyboard/mouse/touch then gamepad, native audio bridge. Follow Android foreground-service rules. |
| Synchronization | Probe NTSYNC availability/permissions/actual runner functionality; if absent, use the runner's verified fallback. Do not require root, change SELinux policy or assume a phone kernel module is available to an ordinary app. |

First device target: Xiaomi 13 (SM8550/Adreno 740). Initial success means a
32-bit and a 64-bit Windows test EXE start, render correctly and exit cleanly
with logs under normal Android app permissions. Then test Vulkan, input,
audio, resume and concurrent sessions. Generic desktop Linux Wine bundles
are not Android runtime bundles.

Primary upstream references:
- [GameNative's Android Wine fork](https://github.com/GameNative/proton-wine)
  and [third-party notices](https://github.com/utkarshdalal/GameNative/blob/master/THIRD_PARTY_NOTICES)
  reveal useful source-buildable components but also proprietary helpers.
  Do not depend on those closed binaries.
- [FEX](https://github.com/FEX-Emu/FEX), [Box64](https://github.com/ptitSeb/box64).
- [Piperella](https://github.com/Piperella/Piperella-Wayland-Compositor):
  Android 16+ ARM64 compositor candidate; validate build, data flow and input
  without requiring an accessibility service for ordinary focused windows.
- [WinNative Wayland notes](https://github.com/WinNative-Emu/WinNative/blob/main/docs/WAYLAND-DISPLAY.md):
  specific matched ARM64EC Wine/Wayland Turnip combinations, not universal.
- [Android executable-file restrictions](https://developer.android.com/about/versions/10/behavior-changes-10),
  [16 KiB page sizes](https://developer.android.com/guide/practices/page-sizes),
  [foreground-service types](https://developer.android.com/develop/background-work/services/fgs/service-types).

### Validation performed

- Linux core suite: 93 passed, one opt-in upstream archive test skipped.
- Flutter shared client/UI regression suite passed; Android channel cases
  exercise Unicode, request correlation and structured unsupported errors.
- Java host JVM loaded the actual JNI library, created a Unicode Bottle,
  reconnected, read it back and rejected a mismatched protocol/root.
- Android ARM64 Rust NDK r28c release library built with 0x4000 LOAD alignment.
- Java Android entry point compiled against SDK 36 and Flutter embedding;
  Flutter ARM64 AOT bundle compiled independently.
- Complete Gradle APK assembly remains blocked by dependency resolution
  in the cloud environment (Gradle Kotlin DSL plugin 6.5.7 is available via
  the official repository but Gradle cannot resolve it here). No device
  installation, Android Wine execution, or GPU verification has been done.
