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

## Winlator source review and native runtime gate

Reviewed the upstream [winlator-app 6179f85](https://github.com/brunodev85/winlator-app/tree/6179f856dc9b16f6c632e4d9ca2691180af0d181).
Useful patterns:
- [GuestProgramLauncherComponent](https://github.com/brunodev85/winlator-app/blob/6179f856dc9b16f6c632e4d9ca2691180af0d181/app/src/main/java/com/winlator/xenvironment/components/GuestProgramLauncherComponent.java)
  uses a translator and a matched guest runtime with explicit environment
  variables (guest HOME, library path, X server and shared-memory endpoint).
- [XServerDisplayActivity](https://github.com/brunodev85/winlator-app/blob/6179f856dc9b16f6c632e4d9ca2691180af0d181/app/src/main/java/com/winlator/XServerDisplayActivity.java)
  starts display/shared-memory/audio and optional graphics services before Wine.
- [XEnvironment](https://github.com/brunodev85/winlator-app/blob/6179f856dc9b16f6c632e4d9ca2691180af0d181/app/src/main/java/com/winlator/xenvironment/XEnvironment.java)
  manages lifecycle components separately. Cellar should scope these resources
  to the Bottle/session and unwind in reverse order on partial startup failure,
  not clear global temporary files or use a single static guest PID.

The reference app's targetSdk is 28; its writable rootfs loader and reflective
process PID handling are not a direct implementation for our targetSdk 36.
Our launch plan must use literal argument vectors, a source-built native
bootstrap installed via the package manager, private mutable guest data, and
a verified compatible runner/translator, with no lowering targetSdk or relaxing
platform security. No upstream code has been copied into this diagnostic.

A small independent device probe APK now tests whether a package-installed
ARM64 PIE child can start using Android's ordinary process API. It is built
with NDK r28c, SDK 36, 16 KiB ELF and ZIP alignment, no permissions, target 36.
It tests Unicode/space/empty arguments, explicit environment, child exit status,
whether the child can open `/dev/ntsync`, and Vulkan loader visibility (not actual
GPU rendering). No Wine executable is included. It is intentionally a different
package from the Wine Cellar app; it does not modify the existing app or data.

```sh
export ANDROID_SDK_ROOT=/path/to/android-sdk
export JAVA_HOME=/path/to/jdk
scripts/build-android-runtime-probe.sh /path/to/new/runtime-probe.apk
```

Install on an ARM64 Android test phone, open "Wine Cellar Runtime Probe" and
capture the output. A `CELLAR_NATIVE_CHILD=PASS` plus exit code 0 validates
child startup and argument transport only. An NTSYNC open failure is informative,
not a reason to alter permissions; choose the Wine runner's verified fallback.
The probe APK's signature, target ABI, resource manifest and alignment have been
checked. The same C test runs successfully on the Linux host. Android device execution of this diagnostic is confirmed by the following
user-reported test; actual Wine execution is still pending.


### Physical device result (2027-01-01)

User-reported output from the target-36 probe on an ARM64 Android API 37
device (4 KiB pages):

| Check | Result |
| --- | --- |
| Package-installed native executable | Present; child exited 0 |
| Literal Unicode, space and empty arguments | PASS |
| Explicit environment | PASS |
| Native child | PASS |
| NTSYNC device open | Unavailable (ENOENT, errno 2); no device node visible |
| Vulkan loader | Visible, reported API 1.4.0 |

This establishes normal app-permission native process startup at targetSdk 36
on that tested device. It does **not** establish Wine, FEX/Box64, Vulkan device
creation, 16 KiB-device execution, graphics acceleration or general runner
compatibility. Select an appropriate runner-provided synchronization fallback
when the NTSYNC node is absent; no permission or kernel changes are needed
for this diagnostic.

## CPU translator diagnostic

The original native child gate passed on API 37. This second, independent APK
runs real source-built [Box64 v0.4.6](https://github.com/ptitSeb/box64/tree/585183f5d39a8d19a62ca65f8f7ac8d5acda6703)
(MIT license, upstream commit 585183f5d39a8d19a62ca65f8f7ac8d5acda6703). It
uses the upstream Android/Bionic ARM64 dynarec build configuration, NDK r28c
and API 31 rather than Winlator's writable glibc rootfs. The native translator
is installed by PackageManager; the two fixed guest ELF payloads are treated as
read-only guest data and handed to the translator explicitly. No Android
security setting is changed, no binfmt installation, root, or executable
Android payload extracted to a writable directory is needed.

The separate diagnostic app (`org.winecellar.translatorprobe`, targetSdk 36,
minSdk 31, ARM64 only, no requested permissions) runs:
1. Minimal freestanding x86-64 syscall guest, independent of libc.
2. Dynamic x86-64 glibc guest with `BOX64_DYNAREC=0`.
3. The same dynamic guest with `BOX64_DYNAREC=1`.

The dynamic guest checks literal Unicode/space/empty arguments, environment,
deterministic 64-bit integer arithmetic, SSE2, threads, TLS and 8,000 atomic
increments. Both guests ran successfully on the x86-64 build host to establish
the expected outputs; that host result is **not** translation verification.
Logs and child return codes are retained separately for each mode. Box64's
startup banner must also identify dynamic recompilation for the dynarec result
to establish that the mode actually ran. The static guest is intentionally
small because general static Linux binary support is limited.

Build with a clean pinned upstream checkout, SDK 36, NDK r28c, JDK 21,
CMake/Ninja and an x86-64 Linux C compiler:

```sh
git clone --branch v0.4.6 --depth 1 https://github.com/ptitSeb/box64.git /path/to/box64
scripts/build-android-box64-probe.sh /path/to/box64 /path/to/cpu-probe.apk
```

Device execution remains the acceptance gate. It is not Wine/Windows
compatibility, and FEX/ARM64EC remains an independent candidate provider.

Build verification: the Box64 binary was source-built with the upstream
Android flags and NDK r28c, ARM64 PIE with `/system/bin/linker64`, and linked
against Android libc/libm/libdl. Its LOAD segments are 0x4000 aligned. The
APK was built and its signature, ZIP alignment, no requested permissions,
guest x86-64 machine headers and ARM64 translator machine header verified.

### CPU probe physical-device result (2027-01-01)

On the same ARM64 Android API 37 device, the original upstream Android build
successfully ran the freestanding syscall guest (exit 0). The glibc interpreter
and dynarec runs both failed before guest main: the wrapper tried to resolve
`my___libc_start_main` and reported an unresolved `__libc_start_main`
R_X86_64_GLOB_DAT relocation, followed by SIGSEGV / exit 139. Both modes
therefore remain unverified for dynamic Linux programs. The ARM64 dynarec
startup banner and decoded CPU extensions establish availability, not complete
glibc guest compatibility. These results were reported from a physical device.

Source inspection of upstream v0.4.6 showed that
`src/emu/entrypoint.c` compiles the Bionic `my___libc_init` entry point on
Android instead of the glibc `my___libc_start_main` entry point, even though
the latter is present in the wrapped libc symbol list. This is an upstream
configuration/ABI mismatch, not a device-specific dynarec failure.

The follow-up diagnostic (separate package
`org.winecellar.translatorprobe.v2`) applies a minimal experimental patch to
compile both 64-bit guest entry points, retaining upstream 32-bit behavior.
It builds in an isolated worktree, retains the patch/source reference and
MIT license, and checks that both defined symbols appear in the stripped
translator's dynamic symbol table. It repeats the original guests and adds
a genuine NDK-built x86-64 Bionic guest as a separate control, with progress
markers before arithmetic and threading. No permissions or targetSdk changes
are involved. This patch tests a specific missing entry point; it does not
claim arbitrary Linux/glibc ABI compatibility, which may still require a
different runtime design. Device rerun is required.

Follow-up build verification: the actual rebuilt ARM64 Bionic executable
exports both startup symbols after stripping, retains 0x4000-aligned LOAD
segments, and the APK has a valid v3 signature, targetSdk 36, no requested
permissions and ARM64 ABI. The amended glibc guest's native x86-64 host
checks pass; the independent Bionic guest has a verifiable x86-64 ELF,
`__libc_init@LIBC` import and TLS symbol. Neither guest's new translated
execution is established until the physical-device rerun.


### Revised CPU probe physical-device result (2027-01-01)

The user reported all four runs successful on an ARM64 Android API 37 device
(targetSdk 36, 4 KiB pages) with the patched Box64 diagnostic:

| Guest / mode | Exit | Result |
| --- | --- | --- |
| Freestanding x86-64 syscall, dynarec enabled | 0 | PASS |
| x86-64 glibc, interpreter requested | 0 | PASS |
| x86-64 glibc, ARM64 dynarec enabled | 0 | PASS |
| x86-64 Bionic, ARM64 dynarec enabled | 0 | PASS |

All three dynamic runs reached guest main, preserved literal arguments and
environment, produced the expected 64-bit arithmetic value
`77d3893f42a8aee9`, passed SSE2 and TLS/thread checks, and completed 8,000
atomic increments. The logs show the missing start-main relocation no longer
occurs, ARM64 dynarec available, and the requested mode overrides applied.
The startup banner alone is not a measurement of how many guest blocks were
dynamically compiled.

This confirms the targeted startup fix and these specific guest workloads
on one physical device. The next integration gate is an actual Wine console
process, including wineserver launch, prefix creation, and test PE execution.
No Windows compatibility, graphics, broad glibc ABI coverage or 16 KiB
device execution is inferred from the CPU probe.

## Wine console diagnostic (private-prefix socket)

The CPU probe passed; the next independent package (`org.winecellar.wineprobe`,
targetSdk 36, minSdk 31) imports the pinned published Wine 10.0 WoW64 archive
via Android's Storage Access Framework. It never downloads or installs
components automatically. It rejects every other archive by exact size and
SHA-256, bounds XZ decoder memory/output and tar entry count, stages in a
fresh private directory, rejects traversal/duplicates/unsupported types and
skips only the two known compiler-alias symlinks. The original runner has
2,719 entries and 670,527,873 bytes of regular-file content.

Ordinary Linux Wine uses `/tmp/.wine-UID`. Android does not provide that
directory to ordinary apps. Wine 10.0 already has an Android-specific
prefix-relative `.wineserver/server-...` branch in both the Unix ntdll
client and wineserver. The experimental patch builds only those two
version-matched x86-64 Wine components with that existing socket layout
selected. The source is Wine 10.0 commit
`b073859675060c9211fcbccfd90e4e87520dc2c2`; no other runtime files are changed.
The standalone app uses the **exact** Box64 translator from CPU Probe 2
and the signed Debian trixie x86-64 libgcc-s1 14.2.0-19 package. XZ for
Java 1.10 (0BSD) is used to stream the archive; the original Wine binary
archive is selected by the user, not redistributed in the APK.

Build entry points: `scripts/build-android-wine-socket.sh` for the two
patched Wine components, and `scripts/build-android-wine-probe.sh` for
the APK. The former requires native GCC, GNU make, Bison, Flex and M4.
The latter requires the exact tested CPU Probe 2 APK, verified XZ 1.10
JAR and license, verified Debian libgcc runtime/copyright, SDK 36,
NDK r28c and JDK 21. The fixed PE32 and PE32+ guests are built using
LLVM clang/dlltool/lld-link without a CRT and call only kernel32
GetStdHandle, WriteFile, and ExitProcess. The probe checks both versions,
creates a private prefix via wineboot, runs both PE guests if the prefix
initialized and stops only the probe's own wineserver.

Local verification: the actual publisher archive passed the Java JVM
importer; a bad archive was rejected before extraction. Both patched Wine
components compiled and reported Wine 10.0, and a native host launch
created the expected prefix-relative socket directory and lock. The cloud
environment denied the Unix socket operation even with an authorized
local test, so actual wineboot and PE execution could not be verified
there. The physical-device acceptance gate remains open.
APK signing, native ABI and alignment were verified; this is an isolated
diagnostic, not full Android Wine Cellar or a graphics implementation.

### In-app publisher download (Wine Probe 2)

The second package `org.winecellar.wineprobe.v2` keeps manual archive
selection and adds an explicit "Download Wine 10.0 and test" action.
Only the exact existing Wine 10.0 release is fetched from GitHub.
The connection uses normal TLS validation, bounded redirects restricted to
GitHub's known HTTPS release download hosts, connect/read timeouts, an
exact size ceiling, streamed progress, then the same complete SHA-256
verification before extraction. It declares only INTERNET, disables
cleartext traffic, and never downloads on app start. Failed imports remove
their private staging directory.

The JVM transport fixture uses the real publisher archive to verify
the successful redirect/content path and checks rejection of unsafe
redirects, incorrect lengths, corrupt input and redirect loops. The live
publisher URL was independently confirmed to redirect to
release-assets.githubusercontent.com with the expected Content-Length.
Direct JVM networking in the cloud is restricted; live in-app download
and subsequent Wine execution still require the physical-device check.
The rebuilt APK signature, ARM64 type, alignment and INTERNET-only
permission were verified.

### Wine Probe 2 physical-device result (2027-01-01)

The user reported successful in-app HTTPS download, exact SHA-256
verification, and private Wine archive import on ARM64 Android API 37.
The patched `wineserver --version` returned Wine 10.0 and exit 0. This
verifies the executable starts, not a running server connection.
`wine --version` loaded the emulated x86-64 Unix ntdll and libgcc_s,
then failed its ntdll PLT relocation for `__errno_location` and
`__assert_fail`. The server also warned about missing
`__ctype_b_loc` and `__ctype_tolower_loc`; wineboot was skipped.

The next diagnostic adds a tightly scoped experimental Box64 patch for
Android's Bionic host. It uses the host's actual thread-local errno,
forwards the glibc assertion failure ABI to Bionic's non-returning
assertion handler with the correct argument order, and adds immutable
glibc-layout C-locale ctype/classification and case-conversion tables.
It pins the diagnostic guest to LC_ALL=C; full glibc locale support is
not implemented. The host test compares all 384 entries of all three
tables with actual glibc and passes. A separate x86-64 ABI guest on the
host tests ctype values, real failed open/errno, thread-local errno and
assert symbol lookup; it passes, and the Android rerun will execute
that guest before Wine. The Box64 wrapper generator passed, and
static preflight of the four x86-64 ELF inputs (wine, wineserver,
ntdll.so and libgcc_s) found no remaining unwrapped GLIBC imports
absent from the API 31 NDK stubs. This is a name-level check, not
proof of ABI equivalence or Wine functionality.

The new package is `org.winecellar.wineprobe.v3` with version 3.
The build can use a private local development keystore via
`WINE_PROBE_KEYSTORE` to allow later in-place upgrades while that key
is retained; the key must never be included in source or delivered
archives. Previously delivered probe APKs used ephemeral independent
keys, so the new package must be installed separately. Its runner
data is cached inside the app for future runs.

Build verification: both startup symbols and all six new ABI shim
functions were present in the stripped ARM64 Bionic Box64 ELF dynamic
symbol table. The new Wine diagnostic APK signed and aligned successfully,
includes the new exact translator and glibc ABI guest, and requests
only INTERNET. No hosted CI was used. Actual translated ABI and Wine
execution remain pending on the physical device.


### Wine Probe 3 physical-device startup results (2027-01-01)

On the reported ARM64 API 37 device, all four ABI guest checks passed:
C-locale ctype, real errno, thread-local errno, and assert symbol lookup.
The guest exited 0. Both the Wine 10.0 launcher (including loading the
actual x86-64 Unix ntdll and libgcc_s) and wineserver returned their
expected version and exit 0. The previous missing symbols no longer
appear in these runs. Download, SHA-256 and import also passed again.
The user-reported log was captured while the private prefix's wineboot
was starting; prefix completion and PE execution are not yet verified.

### Wine Probe 3 wineboot result / provider decision (2027-01-01)

A later device log showed the actual Wine loader launching the x86-64
wineserver through Box64's posix_spawn redirection (return 0). wineboot
then timed out: glibc's sysconf page-size query was interpreted as a
different Bionic constant, and nl_langinfo(CODESET) returned a day name.
No prefix registry was created. This is a further libc ABI mismatch of
desktop Wine, not proof of an Android page-size problem. The user
requested that we adopt existing Android-specific runtimes instead of
continuing ad-hoc desktop compatibility fixes.

See [Android runner providers](ANDROID_RUNNERS.md) for the verified
GameNative Bionic Proton WCP, separate ARM64EC route, and combined
component-profile design. The existing test app now has an alternate
Bionic diagnostic without changing the original Linux test data.

### Bionic Proton device result (2027-01-01)

The user reported the Bionic Proton console diagnostic completed
successfully on the physical Android device. Their screenshot shows
the Bionic libdl/libc/libpthread/libm/libbsd wrappers, wineserver
cleanup, and exit 0 / wineserver_cleanup=PASS. The full per-stage PE
and prefix markers were not included in the screenshot; the overall
pass is a user-reported result rather than an independently captured
per-check transcript. This supports continuing with the Bionic provider
instead of the desktop glibc path.

The next diagnostic shows a short PASS/FAIL/exit-code summary and one
overall result, separately from bounded detailed logs. Failure output
includes up to three relevant error lines. "Copy short results" and
"Copy full log" are separate buttons. A JVM transcript fixture passed
(including missing success marker, timeout, truncation, reset and
separator checks), and the Java application sources compiled against
SDK 36. No new APK was issued solely for the log presentation change.

## Formal Android backend: Bionic console vertical slice

The real Android app now has a distinct RuntimeService/ProcessService,
rather than the diagnostic Activity or Linux supervisor. An explicitly
pinned GameNative WCP download is initiated by the user through Flutter,
transported via the application Java bridge, then verified independently
by the Rust installer. The installer copies into its private staging
area, checks exact size and SHA-256, bounds entry count and unpacked size,
accepts only the fourteen documented internal aliases, creates links
after regular files, checks ELF machine and publishes atomically. A
versioned managed runner ID binds the prefix on first execution.

Android can import a selected EXE via SAF into a private unique path, use
the standard Bottle metadata and typed launch protocol, and launch via
the package-installed ARM64 Box64 (not an Android executable from
writable storage). Arguments are literal. One active session per Bottle,
a prefix lease, interruption marker, bounded stdout/stderr logs, and
session-scoped wineserver stop/wait are implemented. Interrupted prefix
recovery verifies the private server has stopped without killing an
unrelated process. Only server synchronization is supported; Linux
host tools and provider-controlled environment overrides are rejected.
No display, graphics, audio, Windows process enumeration, foreground
service lifecycle, automatic snapshot, or durable session log is claimed.
SAF import currently handles a single EXE, not an arbitrary directory
or companion DLL tree.

Compile a formal APK only when a tested source-built Box64 CPU probe APK
is supplied through CELLAR_ANDROID_BOX64_APK and its SHA-256 through
CELLAR_ANDROID_BOX64_SHA256. Gradle stages the ARM64 ELF and source/license
notices as generated assets/native libraries, and requests extraction of
the native executable. Without that explicit input the app remains a
metadata-only preview. No binary is committed to this repository.

Verification: the actual pinned 78,337,732-byte WCP was imported by the
new Rust installer on the host; its internal links were verified.
A replaceable, fake test translator validated the full IPC path including
runner install, discovery, literal argv, prefix initialization, log
capture, competing session rejection, force stop, prefix binding, and
non-destructive interruption recovery. This is a host integration
fixture, not physical Wine execution. 29 Rust library tests passed;
the ARM64 Android core cross-compiled with NDK r28c and its LOAD
segments were 16 KiB aligned. Java app sources compiled against SDK 36
and the genuine Flutter embedding plus lifecycle dependency. Full
Flutter analysis/Gradle APK and physical formal-app launches remain
unverified, and no hosted CI was used.
