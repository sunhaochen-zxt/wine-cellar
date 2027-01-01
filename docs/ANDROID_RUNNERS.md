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
