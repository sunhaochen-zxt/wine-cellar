# Android independent components and settings

Wine Cellar is a general Windows environment manager, not a game-only
launcher. Android should keep the Bottles-style design: an independent
version catalog and user-selected defaults within each Bottle, with
per-application overrides where the runtime supports them.

Public UI/design references (not copied implementations):
- [GameHub official overview](https://gamehub.xiaoji.com/game/detail/en?id=19)
  and [public Android UI walkthrough](https://blog.tama.guru/record/gamehub):
  independent compatibility layer, CPU translator, GPU driver, DXVK, VKD3D
  downloads/selection and translation presets.
- [Bottles](https://github.com/bottlesdevs/Bottles) and its component-oriented
  workflow: separate runner and graphics versions, reusable per-Bottle
  configuration.
- [GameNative public configuration strings](https://github.com/utkarshdalal/GameNative/blob/master/app/src/main/res/values/strings.xml):
  translator versions and presets, TSO/x87, present modes, graphics driver,
  input API and touch gestures. No proprietary runtime or private GameHub
  APIs were used.

## Component boundaries

| Component | Compatibility boundary | Initial state |
| --- | --- | --- |
| Wine/Proton | Unix host ABI (Bionic vs glibc), Wine host architecture, matching Wine loader/server and PE prefix | GameNative x86-64 Bionic currently installed by the formal provider; Hangover Wayland verified separately; ARM64EC/FEX packages cached |
| CPU translator | x86-64 Box64 vs native ARM64/ARM64EC FEX/WoW64 guest interfaces | Packaged Box64 0.4.6, independently configurable; FEX/Hangover providers pending formal integration |
| Vulkan driver | Android ARM64/Bionic, supported GPU and API, matching Vulkan loader/ICD | System driver detected in standalone probe; two pinned Turnip packages cache-only |
| Direct3D 8–11 | Guest DLL architecture and Vulkan capability; DXVK supplies DXGI | Three original upstream x86/x64 PE packages cache-only |
| Direct3D 12 | Guest DLL architecture, compatible DXGI and Vulkan capability | Two original VKD3D-Proton upstream PE packages cache-only |
| Display | Runner's matching Unix and PE drivers, compositor backend | Independent native Wayland test works; production session integration pending |
| Audio/input | Android provider and supported Wine client interface | Basic touch/keyboard demonstrated; IME, audio and gamepad integration pending |

Bionic x86-64, ARM64 and ARM64EC are not interchangeable host binaries.
Windows PE-only graphics packages can be independent of the host OS,
but their guest architecture and Vulkan bridge must match. Vulkan driver
packages do not replace the device's system driver. Native translator
and driver code must use an explicitly supported, appropriately packaged
Android loader, not arbitrary downloaded native execution. Do not
provide selectable runtime options which launch a different unsupported
backend or silently ignore the user's requested setting.

### Initial independent download catalog (2027-01-02)

The existing application-owned pinned runner downloader now groups
runners, GPU drivers, DXVK and VKD3D separately and preserves the existing
runner-inbox. New archives are cached under distinct private component
directories. All seven original artifacts were fetched and SHA-256/size
verified on the cloud machine; host JVM tests checked exact re-use,
corruption rejection, group/ID uniqueness, and symlink rejection.
Windows archive layouts include both x86 and x64 PE DLLs. The two
community open-source Mesa Turnip packages include ARM64 driver/meta
files, not system installation scripts. Their publisher support claims
are not device-verified. No downloaded graphics driver is executed or
automatically activated.

| Component | Sources |
| --- | --- |
| DXVK 2.6.2, 3.1.1, 3.2.1 | [Official releases](https://github.com/doitsujin/dxvk/releases); byte-identical to existing Linux catalog artifacts |
| VKD3D-Proton 3.1, 3.2 | [Official releases](https://github.com/HansKristian-Work/vkd3d-proton/releases); same verified guest DLLs |
| Turnip 26.2 Stable V2 | [Publisher release](https://github.com/whitebelyash/AdrenoToolsDrivers/releases/tag/stu_v2), Vulkan 1.4.335, min API 28 |
| Turnip 25.3 devel bbdd688 | [Publisher base release](https://github.com/Weab-chan/freedreno_turnip-CI/releases/tag/25.3.0-devel_bbdd688), unpatched Adreno 7xx build, Vulkan 1.4.328, min API 27 |

A cached archive is **not a selected or working component**. Next
implement separate installed-version staging and the real graphics
activation provider, with the same no-automatic-snapshot preference as
Linux. No modification of the Linux component catalog, no GameHub
downloads, no unverified vendor binary distribution.

## Platform-specific settings

Android retains common working directory, literal launch arguments,
environment variables, DLL rules and Wine logs. It hides desktop
DRI_PRIME/NVIDIA GPU offload, Linux MangoHud/GameMode/Gamescope tools,
desktop hooks, NVAPI and other not-yet-connected graphics/audio controls.
Existing unsupported settings are cleared only on explicit Android
dialog save; user presets/variables are not silently edited. The real
capability API advertises AndroidBox64Settings only when the packaged
translator is present. Fast synchronization options remain unavailable
until a runner and kernel device node are verified.

The Android-only typed settings are merged Bottle default → app override
and map to environment variables documented by the exact pinned
[Box64 source](https://github.com/ptitSeb/box64/blob/585183f5d39a8d19a62ca65f8f7ac8d5acda6703/docs/USAGE.md):
- default dynamic translation (verified baseline), conservative
  experimental preset (BIGBLOCK=0, SAFEFLAGS=2, STRONGMEM=1) or
  interpreter for debugging (very slow);
- exposed CPU count (BOX64_MAXCPU, 0 uses real count; **not** affinity);
- logging off/minimal/debug (0/1/2).
Only typed values reach the provider, not arbitrary raw BOX64_/PROTON_
environment overrides. The effective setting is applied to all commands
within the same private session. Explicit default resets preset flags
rather than retaining them. ARM64EC/FEX options will use their own
documented backend capabilities, not Box64 variables. No new performance
or compatibility claim is made from these settings alone.

Remaining settings for future providers include selectable display
resolution/DPI/refresh/orientation, absolute touch vs trackpad and
controller bindings, audio backend/latency, Vulkan driver choices,
DXVK/VKD3D versions and frame cap/HUD, and runner-specific fast-sync,
FEX preset/TSO/x87 controls. Only expose an actionable selector when
the implementation can honor it.

Validation: Android Java catalog compiles against SDK 36; seven real
artifact JVM checks pass; 36 Rust library tests pass including typed
provider command and reset checks; ARM64 Android core release builds
with NDK r28c. Dart wire round-trip and static analysis pass (only
preexisting style/info lints). The new widget tests are checked in
but the Flutter test launcher stalled in this local environment;
no widget-test success or new formal Android APK is claimed.
