# Android runner providers

The Android backend should consume an existing Android-compatible runner,
not try to make arbitrary desktop glibc Wine run on Bionic by adding
one wrapper at a time. Linux and Android runner variants are not
interchangeable. The earlier CPU/ABI test is retained as experimental
evidence, not the default runtime.

## First candidate: GameNative Bionic Proton

- Source: [GameNative/proton-wine](https://github.com/GameNative/proton-wine/tree/ad1a826e2c9932c0a4478450ffecf8ba79245e52),
  based on Valve Wine; build logic is in the repository's Android and
  build-scripts directories. Wine source is LGPL; check each bundled
  component's own license.
- Publisher release: [Proton 11.0-3, 2026-12-29](https://github.com/GameNative/proton-wine/releases/tag/proton-11.0-3-20261229).
- x86-64 Bionic WCP: [official XZ asset](https://github.com/GameNative/proton-wine/releases/download/proton-11.0-3-20261229/proton-wine-11.0-3-x86_64.wcp.xz),
  78,337,732 bytes, SHA-256
  aef2dde1d2af22801bcff09d0df66505543d89d2a13e564e11a203d1b09ab542.
- ARM64EC asset is a separate provider for FEX/WoW64, not a drop-in
  replacement for the x86-64 Box64 path. Its Android native executable
  packaging, libraries, translator and display stack require independent
  validation.

The exact x86-64 release archive was downloaded and digest-checked. It
contains 2,255 tar entries, including 14 internal symlinks; regular
content totals 398,679,820 bytes. Metadata declares Wine and bin/lib
paths, plus a compressed prebuilt prefix. ELF inspection of the launcher,
wineserver and ntdll confirms NDK r27d Android 28 x86-64, libc.so
and libdl.so dependencies, /system/bin/linker64 for executables, and
0x4000 LOAD alignment. The server/client already use a private-prefix
socket; no local Wine socket patch is substituted. A static symbol-name
preflight of the three ELF inputs found the Bionic imports covered by
the current Box64 wrapper definitions and API 31 NDK stubs/custom
wrappers. This does not prove complete runtime compatibility.

The release includes an optional kernel/userspace NTSYNC path and
fsync. This diagnostic disables NTSYNC to reduce variables; the physical
device's earlier /dev/ntsync check was unavailable. Graphics software
and actual game compatibility remain separate gates. The release
publisher explicitly marks it for testing.

## Other upstream sources

- [GameNative/wine](https://github.com/GameNative/wine), default branch
  wine-11.3, is a non-Proton Android/Bionic Wine source base. The
  [wine-wcp-builder](https://github.com/TouseefX/wine-wcp-builder) shows
  the Android NDK x86-64 and ARM64EC build paths; no releases were found
  from that builder during this check.
- [Winlator](https://github.com/brunodev85/winlator) uses native glibc
  and an integrated rootfs in its conventional route. Keep as a
  separate provider possibility rather than mixing its host libraries
  with Bionic.
- [WinNative](https://github.com/WinNative-Emu/WinNative) and
  [GameNative](https://github.com/utkarshdalal/GameNative) demonstrate
  mature Android runtime/graphics integration including FEX/ARM64EC.
  Application code and runtime components have separate dependency
  and license requirements; do not embed game storefront logic or
  proprietary hooks just to reuse the Wine runner.
- [Winlator WCP Hub](https://github.com/Arihany/WinlatorWCPHub) publishes
  separate matched variants of DXVK, VKD3D-Proton, FEX and related
  components. [GameNative's content manifest](https://github.com/utkarshdalal/GameNative/blob/master/manifest.json)
  is another upstream catalog example.

## Combined runtime profiles

A Proton-like distribution can be presented as one tested profile
with a runner, CPU translator, graphics libraries, audio/display backend,
and optional GPU driver. Keep the actual packages independently
versioned and replaceable, rather than inseparably copying a full game
launcher. A manifest can specify compatible architecture/ABI, SHA-256,
dependencies and a tested combination. A user may select a bundle or
manually replace individual components. Do not auto-update a user's
chosen version, introduce mandatory snapshots, or automatically enable
graphics options. ARM64EC components must not be mixed blindly with
x86-64 components.

The selected WCP itself is an Android Proton Wine runtime, not a
complete Proton distribution: inspection found no bundled standalone
DXVK/VKD3D-Proton/FEX/Turnip packages. Those are separate components.
Verify the actual console execution first; only then add matched
graphics and a display backend.

## Diagnostic integration

The Bionic Probe (same version-3 app package, versionCode 4) imports the
pinned official WCP via the existing HTTPS/SAF and hash pipeline into
a separate private directory and prefix. It defers creation of known,
relative internal alias links until regular file extraction is finished,
rejects unknown links/escapes, verifies exact count/size, and does not
unpack the publisher's prefixPack or replace Wine's ELF binaries.
Existing experimental Linux-Wine data is left intact. The JVM imported
the genuine archive with all links resolved within the runner root.
The probe reuses the locally built Box64 binary and performs the
same console version, wineboot and PE checks; no new Box64 patch or
Wine compilation is made. Actual Android Wine/PE execution awaits
physical testing. No hosted CI is needed.

## Display backend separation and Wayland candidate

The exact installed GameNative 11.0-3 x86-64 WCP was inspected for
display drivers: it contains the matching PE winex11.drv and Unix
winex11.so, but no winewayland.drv / winewayland.so pair. It also
contains winevulkan, winepulse, and winealsa. The X11 client therefore
needs an Android-hosted X server, not Android's native UI system.
No graphics capability should be announced merely because the Wine
executable starts.

For a Wayland-native path, [WinNative's display notes](https://github.com/WinNative-Emu/WinNative/blob/main/docs/WAYLAND-DISPLAY.md)
describe using a matched ARM64EC Wine Wayland Unix/PE driver together
with a Wayland-capable Vulkan driver and FEX. They also explain why
copying a Unix driver from a different Proton fails ABI compatibility
and why an x86-64 Winewayland build alone is insufficient. Bannerlator’s Wayland layers are available as pinned official archives (see catalog below). The source-level presence of a driver is not
a successful launch.

We inspected the GPL-3.0 [Piperella Wayland compositor](https://github.com/Piperella/Piperella-Wayland-Compositor)
at df06380a7c3ec890baf8f8385de8237ce84541ed. It is an Android 16+
ARM64 reusable library with a Kotlin Activity API, native SurfaceView
renderer, EGL/GLES, Wayland shm and DMA-BUF paths. Its committed native
prebuilts and protocol glue exist; its current build requires NDK r29.
The engine currently has a process-global native handle and one socket,
so multiple independently isolated compositor instances are **not**
assumed. The upstream examples document a bionic Hangover/FEX Wayland
route; the example notes a previous missing FEX-backend failure. Build 19 was downloaded and inspected, as detailed below.
Do not rely on those artifacts before checking the exact Wine driver
pair, ARM64EC/FEX PE backends, dependencies and Android native process
launch with an app-package-installed executable (no root/SELinux
changes). Keep the currently tested x86 Bionic console runner available.

The formal Android backend now inspects installed runner driver pairs
and gives distinct errors for missing drivers versus an unconnected
display provider. Auto remains the console mode, while explicit X11
or Wayland is refused before process launch when no provider exists.
The actual pinned WCP integration fixture checks both error results.
This preserves an honest capability boundary.

There is also an independent, optional WaylandDisplayActivity entry
point for a standalone compositor smoke test. It attaches Piperella's
CompositorEngine only in an explicitly selected Android 16+ build with
a local source-built AAR and its SHA-256 declared in
CELLAR_PIPERELLA_AAR and CELLAR_PIPERELLA_SHA256. It is launched by
a user action in the Host panel when the library is present. It is not
a Wine display session: no launcher socket is injected and no Wine
driver is started. The host manifest removes the library's global
accessibility/notification-listener service declarations and corresponding
permissions for this display-only test. Ordinary surface input remains
separate from optional privileged integration.

Validation: the Java entry points compile against SDK 36 and the real
Flutter embedding. Rust driver pairing/preflight and the actual WCP
session fixture pass. The optional compositor AAR and matching
ARM64EC Wayland runner have not been built or installed into the formal
APK; physical SurfaceView, input, window lifecycle, Wine and GPU rendering
remain separate gates. No hosted build was launched.


## Android download catalog

Components now lists three independently selectable, version-pinned packages.
Only GameNative can currently install into the existing x86-64 Box64
runtime. The two ARM64EC/AArch64 candidates are download-and-cache entries,
not launchable runners yet. No automatic downloads, installation, migration
or substitution. SHA-256 and exact size are checked before publishing the
private cache entry, and again when checking cached status. Unknown IDs,
redirects outside the allowlist and symlink cache entries are rejected.

| Package | Exact asset size | SHA-256 |
| --- | ---: | --- |
| [DroidDeck Proton 11.0-19.1 ARM64EC v21](https://github.com/The412Banner/winlator-contents/releases/tag/bionic-layers-20261222-v21) | 101697470 | `a49551e04207c15f3df789e9620e9e2528f57223ddab78b6e237f5c7ca0378e6` |
| [Piperella Hangover 11.9 build19](https://github.com/piperella/Piperella-Hangover-Bionic/releases/tag/hangover-bionic-11.9-build19) | 339589120 | `09cc7c2f43a1607d64b5f79e916939d0fefc8e1d094d09aee923abc4b8608793` |

DroidDeck's WCP is Zstandard-compressed and contains matching aarch64
Unix/PE winewayland drivers, i386 PE driver and the Wayland Turnip ICD.
It needs an external matching FEX backend. Hangover's TAR contains a
Debian-format Wine package and Bionic dependency packages; the Wine
package contains aarch64 Unix/PE and i386 PE Wayland drivers plus
libarm64ecfex.dll, libwow64fex.dll and wowbox64.dll. Neither archive
is passed to the x86 XZ importer. Their distinct native executable and
library installation, FEX, graphics and compositor connection are still
pending. No Wine/graphics execution was performed as part of download testing.

### Standalone Wayland shared-memory diagnostic (2027-01-02)

After the Bionic console alpha passed PE64 and PE32 launches on the phone,
the first independent graphics gate is a small separate application, not
a change to the existing tested runner. The pinned upstream Piperella C++
compositor (df06380a7c3ec890baf8f8385de8237ce84541ed) builds from source with
NDK r28c/API 35 and CMake 3.22.1 in this diagnostic. Its committed Wayland
client/server and xkbcommon libraries are packaged with libc++_shared.
The thin Java host calls the actual Piperella native lifecycle and
Choreographer entry points. It does not include the upstream AIDL input
queue, accessibility service, notification service, or foreground service;
the manifest requests no permissions.

A separate package-installed AArch64 PIE client opens the private
Wayland Unix socket, binds wl_compositor, wl_shm and xdg_wm_base, waits for
configure, attaches memfd-backed ARGB8888 buffers and receives frame-done
callbacks. It paints four rotating colors and a central checkerboard.
The diagnostic exposes an explicit redraw button, surface destruction/
recreation reporting, a restart button and a short copyable transcript.
No Wine or Vulkan client is involved; actual Android GLES composition and
surface recreation still require device verification.

Build using `scripts/build-android-wayland-probe.sh` with the fixed upstream
checkout, Android SDK 36, NDK r28c, ECJ Java compiler, output directory and
local development key. The package is `org.winecellar.waylandprobe`, min and
target SDK 36, version 0.1, arm64-v8a. Signature, 16 KiB zip alignment,
JNI symbols, native dependency SONAMEs and PIE/interpreter were checked.
The APK SHA-256 is
`dfa2fcd344a9a039033c90cf64b484a9f722d121b436afbe40154d439da59ab9`.
It installs alongside prior diagnostics and the formal manager.

`scripts/check-wayland-client-host.sh` runs the same client against a real
libwayland-server protocol fixture in two host processes. The cloud
sandbox denies AF_UNIX pathname bind, so the fixture uses an inherited
Unix socketpair and a host-only compile flag. Three shm frame commits,
frame callbacks, actual sampled pixel colors and the explicit close
all passed. This is not a substitute for Android's real pathname socket
or Piperella EGL lifecycle verification. The Android APK uses a pathname
socket only.

#### Surface context recreation regression and diagnostic 0.2

Physical SM8550 test of 0.1 reached the independent client, announced all
three required Wayland globals, and delivered 11 frame callbacks, including
after Android destroyed/recreated its Surface. However, the user observed
black output after returning to the app. This demonstrates why protocol
callback counts alone cannot establish actual presentation.

Source inspection identified a specific EGL context lifetime defect:
`compositor_on_window_destroyed` tears down its context but preserves each
surface's old texture name, allocation dimensions and EGL image. The new
renderer then attempts a subimage upload without allocating storage in
the new context. The audited patch in
`core/tests/android_wayland_probe/patches/piperella-context-recreation.patch`
invalidates those GPU resources before teardown, clears queued old-context
texture names, and forces storage allocation for a newly generated texture.
The build script applies this patch to a disposable copy of the pinned
source, not the original checkout. This diagnostic does not validate DMA-BUF.

Version 0.2 uses Android PixelCopy on the app's own SurfaceView after a
frame callback. It samples a 64x64 bitmap for actual colored pixels, without
capturing other app windows; the output distinguishes a missing colored
pattern or PixelCopy error from a successful callback. The rebuilt APK has
the same test package and signing certificate, version code 2. Signature
and alignment passed. APK SHA-256:
`f08ad301f83dd12be25cb07442e39ff9ee32a2e63a4bee8937c9089878df4347`.
The device visual/lifecycle test of this patch is pending.

Physical verification of 0.2: the device reported successful compositor
startup and a separate Wayland client with wl_shm/xdg-shell globals. The
first run confirmed three actual PixelCopy color samples. In a second run,
a startup PixelCopy initially returned error 3 before a later sample was
available. Redraw then succeeded with 384 colored and 460 lit pixels in
the sampled bitmap. After SURFACE_DESTROYED and SURFACE_RECREATED, a new
SHM commit (#6) and its frame callback succeeded; PixelCopy again counted
384 colored/460 lit pixels, and the tester confirmed the picture was
visible. This verifies this specific physical SurfaceView/EGL restoration
path, including the separate process continuing through surface recreation.
The result does not yet establish Wine Wayland window rendering, input,
audio, DMA-BUF or Vulkan compatibility. The native Android core with the
log-preservation change also cross-compiled successfully.

### Hangover Bionic native GUI diagnostic (2027-01-02)

The repaired compositor and physical SHM path remain intact. A separate
`org.winecellar.hangoverprobe` app tests the pinned Hangover 11.9 build19
with that exact compositor. Unlike the upstream example's app-data
linker64/exec trampoline, this diagnostic installs all native ARM64 Wine
ELFs and the resolved Termux dependency closure as APK native libraries.
The generated map contains 78 runtime paths and 78 exact upstream native
ELFs (63,671,768 bytes); the child process alone uses the Termux library
directory through aliases to package-installed files. A narrow
`realpath` shim restores the logical paths for the four Wine loader,
wineserver and ntdll native filenames, rather than hooking execve or
posix_spawn. It leaves unrelated paths unchanged; an independent host
fixture checks this. No SELinux/root changes or userland-exec loader.

The diagnostic's first action runs wine and wineserver version commands
before downloading the large runtime. If these pass, it requests the
exact publisher tar (339,589,120 bytes, previously documented SHA-256)
over HTTPS and checks the hash. Rust independently verifies the bytes and
streams only the selected PE files, Wine NLS/share data and XKB rules
from the pinned main + XKB debs into a disposable staging tree. No native
ELF, package maintainer scripts, arbitrary symlink or development import
library is extracted from the downloaded data for native execution. The
tree is published atomically; the exact publisher archive installation
host test passed and confirmed that no Wine executable or native ntdll
was extracted. The app then links the APK-installed native paths, uses
the private Wayland socket, initializes its own prefix, sets the Wayland
driver registry entry and attempts Wine's builtin Notepad. It provides
short results, a manual pixel sample and compositor window list. The
APK requests INTERNET only.

The separate development APK compiled and passed signature, 16 KiB
zipalignment, package ID, 85 ARM64 ELF headers, native map completeness,
and JNI export checks. Its SHA-256 is
`eb19989a00d1922ff7eed1d1b45251b16ff371a91edba07f0c6d1b5f5d970b92`.
The physical native launch, Wine prefix, GUI, FEX guest compatibility and
input are all pending. The native probe is not the production runner
provider: no existing Bottle or GameNative runtime is replaced.

#### Hangover native preflight 0.2

The physical test of 0.1 reached NTDLL and spawned wineserver from the
APK-installed native runtime. Its log resolved the correct relocatable
private data path, but the preflight intentionally had not yet downloaded
the Wine data and consequently lacked `locale.nls` and `l_intl.nls`.
Wine returned 1 and the large download was not started. No Windows window
was expected at that point.

The 0.2 diagnostic embeds the 76 actual publisher .nls tables (10,326,434
uncompressed bytes), excluding the unrelated larger ICU data file, and
copies them into the preflight tree before starting Wine. APK contents
were checked byte-for-byte against the verified publisher release.
The version check now uses its own prefix; the real window test uses a
new private prefix to avoid inheriting an interrupted preflight. The
top-level launch also no longer forces WINELOADERNOEXEC, since skipping
normal option parsing can cause `wine --version` to enter Windows process
initialization. No new native runtime bytes or permissions were added.
Version code 2, same package and signing identity, signature and
alignment verified. APK SHA-256:
`d1dc83fc0469954828240654ded508cbbb0a1152518e6aa9cd1bd8dc52665d96`.
Awaiting the device result.

#### Hangover diagnostic 0.3: native alias upgrades and Wine initialization

On the physical device, replacing 0.1 with 0.2 changed Android's random
native-library installation directory. The existing generated aliases
still pointed to the old directory and 0.2 correctly refused to overwrite
an unexpected mapping, but required clearing the *diagnostic-only* data
before retrying. The 0.3 code can atomically renew an old absolute alias
under the same installed app package and same native basename. It refuses
unrelated symlinks and regular files. The independent JVM fixture passed
dangling-link repair, idempotence, unrelated-link rejection and preservation
of a real file. It is safe to retain the downloaded data across this update.

After clearing the original diagnostic, the 0.2 phone run passed the
packaged NLS preflight, Wine 11.9 and wineserver version commands, complete
download, official SHA-256 extraction (2,031 files, 2,262,437,812 bytes),
native alias linking and Wine Wayland driver startup. Wineboot then
encountered missing versioned EGL/Vulkan loader names, OLE/RPC errors,
a fatal wp_viewport OUT_OF_BUFFER error and kernel32 status c0000135,
exiting 53 without a completed initialization.

The compositor's pre-commit viewport hook validated a new source rectangle
against the **previous** current buffer dimensions rather than the buffer
being attached by the new commit. The 0.3 diagnostic patches this to select
the pending buffer (including NULL), query its SHM or DMA-BUF dimensions,
and account for transform/scale before enforcing the same protocol bound.
The previous tested GPU-context-recreation patch remains applied.
The matching native layout also now includes 96 aliases to the same 78
APK ELFs, including libEGL.so.1 and libGL.so.1; the publisher's Vulkan
override is set to Android's public libvulkan.so (not a claim of Vulkan
rendering support).

Before wineboot, 0.3 transactionally seeds a **new** private prefix with
the extracted runner's matching ARM64/ARM64EC system32 and i386 syswow64
PE files, NLS tables and standard C:/Z: links, without inventing a
registry or sharing writable hardlinks. The existing diagnostic prefix
and downloaded data are not removed. The exact real archive host test
passed extraction, both kernel32 files, standard drive mapping, absence of
a synthetic registry, and preservation of an existing prefix. The revised
native compositor and Rust core compiled; version code 3, same signing
certificate and package identity verified. APK SHA-256:
`73ca4d7a6989fb0deff452769a650c23b3d6618abf35e85e0a7e3324df026586`.
Physical Wineboot/Notepad verification remains pending.

### Physical Wine Wayland result and input diagnostic 0.4 (2027-01-02)

On the Xiaomi 13 (Android API 37, 4 KiB pages), the 0.3 diagnostic
reused its verified download and seeded 1,670 prefix files
(2,227,045,282 bytes). Wineboot displayed its actual configuration
progress dialog, then Wine's builtin Notepad rendered a complete window.
The compositor reported `app_id=notepad.exe`, title
`Untitled - Notepad`, size 1080x1286, and a nonzero PixelCopy sample.
This establishes real Wine/Wayland SHM graphical output, not merely a
synthetic client or successful protocol callback. Optional clipboard and
window-icon protocols remain absent; EGL lacks
`EGL_KHR_client_get_all_proc_addresses` and OLE/RpcSs errors remain.
Hardware 3D, audio, x86/x64 GUI compatibility and input are not yet
device-validated.

The 0.4 input diagnostic uses Piperella's existing primitive JNI inputs
and wl_pointer/wl_keyboard seat implementation, not X11 or a second
compositor. The pinned [Piperella Notepad++ example](https://github.com/Piperella/Piperella-Wayland-Compositor/tree/df06380a7c3ec890baf8f8385de8237ce84541ed/examples/android-notepad++)
demonstrates touch-as-mouse/trackpad and a raw IME/evdev keyboard bridge.
Further design references are the [Winlator touchpad](https://github.com/brunodev85/winlator-app/blob/6179f856dc9b16f6c632e4d9ca2691180af0d181/app/src/main/java/com/winlator/widget/TouchpadView.java)
(coordinate transforms, held-button cleanup and pointer capture)
and [GameNative touchpad](https://github.com/utkarshdalal/GameNative/blob/7d1aa3683c2f35ab7b9060b7af9a0ea972d78ddb/app/src/main/java/com/winlator/widget/TouchpadView.java)
(gesture cancellation/multitouch arbitration). Those X11 implementations
are architectural references only: Wine Cellar forwards through the
existing Wayland seat.

The new view translates local coordinates to render-buffer coordinates,
implements tap/long-press/drag, forwards mouse hover/button/wheel,
cancels in-flight gestures on multitouch and releases pressed keys/buttons
on focus loss or surface destruction. A keyboard button requests the
Android IME. Raw key events and committed characters representable by the
US keymap use evdev; arbitrary Unicode/IME composition and configurable
trackpad mode require further implementation. Wine's prefix is marked
initialized only after a successful wineboot, rather than treating a
partial system.reg as proof. The diagnostic retains its bounded logs.

The V4 APK repack verified all 174 native/asset entries against the
physical-tested V3, the three exact compositor JNI exports, 44 independent
host evdev mapping checks, ZIP integrity, signature, 16 KiB alignment and
manifest. It has a separate diagnostic application ID
(`org.winecellar.hangoverinput`) because the previous temporary signer
was lost in a workspace reset; V3 app data is untouched, but this separate
app must install its own copy of the publisher runtime. No production
signer or Linux branch change.

APK SHA-256:
`9d76ddc73aa8ee016b70b6886bf6f07c2857b2d8813ac01ec5eb9471c2dc8753`.
Real touch navigation, keystrokes, modifiers and text selection await
device test.

#### Physical V4 input and V5 initialization recovery

V4 physically rendered a focused Wine Notepad and accepted text
(`wineboot hello`). Its long-press opened the actual Windows editing
context menu. This verifies basic pointer focus, click/right-click and
keyboard input through Wayland. The screenshot does not establish full
modifier handling, drag-selection, clipboard, or hardware acceleration.

The first V4 fresh run logged `WINEBOOT_EXIT=0` but immediately failed
the diagnostic's on-disk registry existence check. A retry without
clearing data succeeded, consistent with a persistence race. V5 now
checks live Windows registry access via Wine's own `reg query`. A valid
existing prefix is reused, and successful wineboot no longer depends on
immediate system.reg persistence. It only notes a disk checkpoint when
both nonempty regular registry files exist; live registry and Wayland
registry operations remain required before launching Notepad. The
fontconfig cache folder is created before Wine starts. Five independent
host checkpoint tests passed (empty, partial, zero-length, complete,
and symlink rejection). The 174 native/assets entries remain unchanged.

Same V4 app ID/signing certificate, code 5; APK signature and 16 KiB
zipalignment verified. SHA-256:
`957af31d06367b357e5f7bdcbde49e0ca8acb4ca0199a1b791b318ca5b0b4882`.
Fresh initialization with V5 remains to be device-validated.

#### V6: Android IME via Wayland text-input-v3

Inspection of the exact V5 APK confirmed Piperella exports its legacy
IME JNI method and Hangover's actual winewayland driver contains
text-input-v3 initialization, enter, enable, commit and done handlers.
However, the pinned compositor previously sent text-input enter only
after enable, while Wine 11.9 sends enable only after enter. The
compositor also permitted an unrelated client's text-input object to
refer to the current focus surface. A simple Java JNI call would
therefore be neither reliable nor suitable for multiple windows.

The focused text-input patch sends enter/leave with real keyboard
focus (including late binding), validates the resource's owning client,
applies enable/disable only at the client's commit, allows only one
enabled recipient, and clears stale surface references on destruction.
IME protocol events are marshalled through the existing dispatch queue.
A focus epoch rejects delayed compositions after focus/enable changes,
while the done serial is the client's commit count. The new JNI method
accepts standard UTF-8 bytes instead of JNI modified UTF-8, preserving
supplementary characters. No clipboard workaround or fake text events.

Android's text-mode InputConnection keeps interim composition local;
only committed candidates go to Wine. Cancellation, composition
replacement, focus token, and deletion bookkeeping are covered by five
host checks. Hardware and control keys retain evdev; ASCII commit fallback
is used only when no text-input recipient exists, never for stale text.
Guest preedit display, full surrounding-text editing, independent guest
window activity, configurable keyboard layouts and Chinese font
rendering remain separate tasks.

The host regression invokes the actual patched text-input request
handlers using two real libwayland client connections and asserts
the outgoing wire events: enter-before-enable, late bind, buffered
enable/disable, exclusive recipient, Chinese and supplementary UTF-8,
client serial, cross-client focus transitions, queued and captured
stale-epoch rejection, and surface/resource destruction. It passed
both normal and address/undefined behavior sanitizer runs (cloud
LeakSanitizer unavailable; leak checks not claimed). Native ARM64
compositor build succeeded with both existing display patches intact;
its DT_NEEDED list is identical to V5.

The APK retains the V4/V5 package and signer; 173 runner/asset entries
are byte-identical, with only the compositor native library replaced.
Signature, ZIP integrity, JNI exports and 16 KiB alignment passed.
SHA-256:
`2e39dff688170d3dd59a4e914806df6b7e1daa2e1ae1787d9f8a95139295e69c`.
Physical Pinyin candidate commit and cancellation remain pending, as
does V5 fresh-prefix recovery on device.

#### V7: external Windows GUI executables and document import

The standalone Wayland diagnostic no longer launches only builtin
Notepad. Its program selector offers two freestanding Windows PE GUI
applications, x86 and x64, plus a user-imported EXE. The public
source `guest/gui_pe.c` is built with NDK's LLVM Windows targets,
without CRT or runtime redistribution. Both import only USER32's
MessageBoxW and KERNEL32's ExitProcess, show architecture-specific
dialogs, and return zero only when the OK button is acknowledged.
Actual PE headers/imports and Windows GUI subsystem were checked.
Two independent builds produced identical bytes:
x64 `b0f433fcc51cbef94a146d1fb3e9ef9844ec4dbf14e6ca213f30c951c5f16d91`,
x86 `2180e6b39d4cbf9d83f82d583e967b54f2f93724b1358f78a70f71c55e9c59c6`.

Android's system file picker uses ACTION_OPEN_DOCUMENT; selection
copies the document to a new per-import private directory (512 MiB
stream cap), validates MZ/PE signature, bounds, machine/optional
header and executable/subsystem flags, and atomically publishes
the file. Filename is sanitized and UTF-8 length bounded; each
import is independent, the most recent is selectable on restart.
No executable starts simply from selecting a file. Launch supplies
its exact path as a literal argument using the existing Hangover
provider and uses its own directory as the working directory.
No broad storage permission, external native ELF execution, or shell
command construction. The host import regression passed on actual
both-architecture GUI files, malformed headers/offset/DLL/architecture/
subsystem/truncation, traversal, duplicate names, cleanup and UTF-8 names.
A single selected EXE is supported; multi-file programs/folder imports,
production process supervision and Flutter integration are future work.

The V7 package includes the V6 IME fix and matches all 174 original
native/asset payload entries; only two PE assets, Java and program
selection changed. Same signer/app ID, signature and 16 KiB alignment
verified. SHA-256:
`dd6e9e8274656323e4e32badddf8578d35b66524a6009ba030fd35f6ba4dcd68`.
Actual Hangover execution of external x86/x64 GUI binaries on the
Xiaomi 13 remains pending; each dialog and exit code must be tested.
