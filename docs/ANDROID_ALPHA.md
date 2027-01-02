# Android alpha 1 (ARM64)

This is an installable **development alpha**, not a graphics/game compatibility release.
The manager shares the Flutter UI and Rust core with Linux. The tested Android runtime
path is the GameNative x86-64 Bionic Proton 11.0-3 plus the package-installed Box64
from the previously device-tested diagnostic. Android's native Wine/display/audio
providers are incomplete. DroidDeck and Piperella Hangover are independently
selectable download/cache entries only; they are not yet executable through Cellar.

## Build locally

Use Flutter 3.50.4 / Dart 3.14.4, JDK 21, Android SDK 36, Build Tools 36.0.0,
NDK 28.2.13676358, CMake 3.22.1, Rust with `aarch64-linux-android`, and Gradle 9.5.0.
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

## Alpha 1 local build result

The complete Gradle release assembly succeeded with minSdk 31 and targetSdk 36;
version `0.1.0-alpha.1`, code 1, arm64-v8a only. It is debug-signed for
physical testing, with Android native extraction enabled. The APK SHA-256 was
`775878e351b63647c3e1760116a424039700d3fd5826634212985759aaacfa1d`.
Signature, alignment, packaged JNI names, AArch64 ELF headers, Flutter assets,
and exact Box64 bytes passed local preflight. Rust: 30 tests passed. Flutter:
48 tests passed, 2 desktop IPC tests skipped because the fixture binary was
not configured. The three actual Android download artifacts passed the JVM
cache/hash tests. No phone or emulator execution of the formal APK has yet
been verified; the supplied PE32/PE64 tests are the next physical smoke gate.

## Alpha 1 device smoke regression (2027-01-02)

The Xiaomi 13 device trace reached the Bionic wineserver with server-side
synchronization. It subsequently failed with
`Cannot set the dir to C:\\windows (2)` and
`could not load kernel32.dll, status c0000135`. FreeType was also unavailable.
The installed GameNative WCP has an 8,270,828-byte `prefixPack.txz`;
GameNative's ContainerManager (upstream commit
`7d1aa3683c2f35ab7b9060b7af9a0ea972d78ddb`) extracts this pack for the
fallback container pattern and copies the runner's matching architecture
PE files into system32/syswow64. Alpha 1 omitted this prepopulation.

The corrected Android provider verifies the inner prefix-pack SHA-256
and counts (452 entries, 65,760,700 regular bytes), extracts into a private
staging directory, creates only the two expected drive mappings after
regular files, copies the matching 1,030 x86-64 and 1,017 i386 PE files
without hardlinks, and atomically publishes only to an empty prefix.
Existing non-empty prefixes are never replaced. The first successful
wineboot records a separate readiness marker; a failed initialization
does not count as ready solely because the template contains system.reg.
A new Bottle is appropriate for testing this correction. Each child exit
status is logged. The stop path still waits for the private wineserver if
`-k` returned nonzero (the upstream command returns 1 when no server exists).

Host tests using the exact publisher WCP and a fixture translator pass
30/30. The fixture checks C: and both architecture kernel32 files before
wineboot, verifies the copied DLL bytes and registry, and exercises stop
with an already-idle server. This does not prove PE execution on Android;
the corrected physical test is still required. FreeType/native graphics
remain separate work.

To retest without replacing the first app (whose temporary development
signing key is no longer available), the native-only diagnostic package
uses a separate Android package identity `org.winecellar.ap2` and label
`Cellar Test`. The deterministic packaging helper
`scripts/package-android-prefix-hotfix.py` accepts only the recorded original
APK SHA-256 and a newly compiled ARM64 core. It changes exactly three
original ZIP entries: AndroidManifest.xml, resources.arsc, and
libwine_cellar_core.so. Flutter AOT, Java DEX, resources other than the
package-name table, and Box64 remain byte-identical. The app class and JNI
names remain unchanged; the provider authority and signature permission
use the separate test identity. The test APK (version name 0.1.0-alpha.2,
version code 1 for its new package) passed aapt2 identity/resource inspection,
APK signature and 16 KiB zipalign checks. SHA-256:
`001586210a403be83c181f24630d5476e77e0b9b1f4b25f154bd7342d7a0aa7c`.
It is a repair diagnostic, not a full new Flutter build or a stable release.

### Prefix diagnostic alpha.3

The first side-by-side diagnostic launched its UI but failed to load the
catalog with `lock() not supported`. It had been cross-built with Rust
1.89.0; that toolchain's standard file-lock implementation does not support
Android. The catalog and shared component-store locks now use explicit Unix
`flock`, including retry on EINTR and nonblocking acquisition where needed.
The same exclusive advisory lock is retained; no locking is disabled.
The independent-descriptor regression checks contention, blocking and
release on descriptor close. 31 library tests passed, including the actual
WCP fixture; all 22 Linux session integration tests passed. An ARM64
release core was rebuilt and the dynamic symbol table imports Bionic
`flock`. The diagnostic is now version name 0.1.0-alpha.3, version code 2,
with the same diagnostic package ID and certificate as alpha.2, so it can
be installed in place. APK SHA-256:
`8eb9b768f81bed6c5a7b2d2da9703a8abf942a26bd749fc46be9c502e3e59e90`.
The actual phone test remains necessary.

### Physical console smoke milestone (2027-01-02)

The alpha.3 diagnostic on a physical SM8550 ARM64 Android device reached the
manager, initialized the Bionic prefix and launched the provided PE32+ probe
once and the PE32 probe twice. The session UI recorded three exited sessions,
each with exit code 0. This confirms the real manager's console launch and
repeat-launch path, including completion of its wineserver wait. The
screenshots did not include the probe stdout PASS markers, so those markers
are not independently verified. No native graphics, audio, Vulkan, or Wayland
session is claimed working yet. Some early log entries were discarded; the
next logging improvement should preserve concise stage results and program
stdout separately from translator diagnostics.

### Android console log preservation

The device screenshots showed fragmented Box64 messages and the bounded
log ring discarded early entries. Default Box64 verbosity is now reduced;
Wine stderr and program stdout remain separate. Native drains assemble
bounded complete lines, with a short bounded drain at subprocess completion.
A separate bounded important-entry tail preserves stage exit statuses,
supervisor messages and recent Wine stdout. If their original records
were evicted, the terminal response re-publishes them with fresh sequence
numbers and a retained-stream label, preserving the existing contiguous
drop cursor and Flutter polling protocol. The regression generates 500
stderr messages after the test PASS marker and verifies that the marker
and status remain visible. All 32 core library tests passed, including the
actual WCP fixture. These logging changes are source-tested and are not
part of the previously delivered alpha.3 APK.
