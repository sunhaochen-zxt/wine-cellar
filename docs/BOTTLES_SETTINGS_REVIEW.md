# Bottles settings comparison (Linux)

Reference: upstream [Bottle settings](https://github.com/bottlesdevs/Bottles/blob/main/bottles/frontend/ui/details-preferences.blp),
[manager preferences](https://github.com/bottlesdevs/Bottles/blob/main/bottles/frontend/ui/preferences.blp),
[Gamescope dialog](https://github.com/bottlesdevs/Bottles/blob/main/bottles/frontend/ui/dialog-gamescope.blp),
and [Bottle detail](https://github.com/bottlesdevs/Bottles/blob/main/bottles/frontend/ui/details-bottle.blp).
Reviewed January 2027. This is a comparison of the controls exposed by
upstream, not an assertion that every feature works in every environment.

| Area | Wine Cellar status | Next work |
| --- | --- | --- |
| Runner, DXVK, VKD3D-Proton, NVAPI | Independent verified version selection, per-Bottle binding and compatible per-app bypass | Consolidate component selectors in the Bottle interface, preserving manual selection |
| GPU selection, Wayland/X11 | GPU preference and per-launch/saved shortcut display selection | Remember the display backend at Bottle scope; keep explicit override for programs |
| Advanced display | Winecfg and isolated virtual desktop tool exist | Typed settings for DPI, desktop size and display behavior instead of requiring external Winecfg |
| Gamescope | Optional host tool and nested refresh setting | Internal/output resolution, window/fullscreen, scaling, unfocused refresh; detect supported flags |
| Synchronization, MangoHud, GameMode | Explicit settings, host tool discovery; NTSync requires real device support | Host- and runner-aware validation; structured MangoHud configuration |
| Windows version, paths and environment | Typed Winecfg version control, drive mappings, working directory, DLL and environment overrides | Program locale/language with actual host locale and Wine verification; optionally manage Z: exposure but do not describe this as sandboxing |
| Audio | PulseAudio-compatible latency setting; runtime uses host audio | Detect and select actual supported audio drivers; never advertise a backend until tested |
| vkBasalt, OBS capture, LatencyFleX, file preloading | Not managed | Independent optional, host-/runner-capability-checked tools; lower priority for general Windows applications |
| Bottles/Steam runtimes, WineBridge, sandbox | No equivalents promised | Evaluate external runtime support generically; dedicated sandbox requires a separate isolation design and threat model |
| Global settings | Language, local storage libraries, component catalogs and local logs exist | Consider text scale, program ordering and display preferences; native file chooser and browse Bottle files are usability priorities |
| Steam/Epic/Ubisoft library and UMU | Not managed as first-class providers | Optional integration only; engine-specific prefixes remain separate |

Use groups and secondary pages to keep the interface compact. Frequent
launch, saved shortcuts and settings categories are accessible directly.
Detailed fields, raw diagnostics and host hooks are on demand. Wine
settings must not be shown as PocketNT or Android capabilities without
actual backend support. No automatic full snapshot or dependency install
is implied.

## Implementation lessons, not just UI

Reviewed upstream [WineCommand](https://github.com/bottlesdevs/Bottles/blob/main/bottles/backend/wine/winecommand.py),
[WineProgram](https://github.com/bottlesdevs/Bottles/blob/main/bottles/backend/wine/wineprogram.py),
[WineBoot](https://github.com/bottlesdevs/Bottles/blob/main/bottles/backend/wine/wineboot.py)
and [WineServer](https://github.com/bottlesdevs/Bottles/blob/main/bottles/backend/wine/wineserver.py).

* Managed loader and server selection should be coherent. The selected
  runner's binary directory is now preferred in the launch environment;
  unrelated machine-wide Wine installations do not come first. Existing
  absolute host tool directories are retained and paths containing the
  PATH separator are not injected. Keep the absolute runner/server pair
  and literal argv, rather than converting the command to a shell string.
* The first Wine services in a prefix may retain a display environment
  that differs from the next app. The upstream
  [display regression report](https://github.com/bottlesdevs/Bottles/issues/4915)
  illustrates how a mismatched startup display can break applications.
  Wine Cellar resolves Auto to the actual host protocol and refuses
  an incompatible live-prefix display change. A fresh Gamescope
  compositor owns a distinct nested X11 display, so it cannot reuse
  another live managed session. Normal same-backend sessions still
  share the private wineserver as before.
* Bottles uses a temporary boot-only Mono override and suppresses its
  menu generator because it manages desktop integration itself.
  Wine Cellar already scopes Mono/Gecko overrides to boot/update and
  waits for the private server before verifying persistence. Keep the
  exact, stopped-prefix stale-menu repair only for runners proven to
  omit the helper; don't globally disable arbitrary user-installed
  components or suppress all error logs. Do not copy undocumented
  Wineboot flags from patched distributions into generic Wine.
* Bottles also captures stdout through a pipe. Its implementation does
  not establish that QQ's Electron EBADF is specifically a Cellar bug.
  Compare normal pipes with the opt-in file-stdio wrapper on the same
  stopped Bottle and selected runner. If needed, compare a separate
  Bottles prefix using exactly the same runner and app version.
* Bottles adds runner/runtime-specific library and GStreamer paths,
  locale encoding and several Proton-specific workarounds. These are
  useful subjects for the generic runner capability scan, but should
  not be turned into unconditional driver paths, forced Vulkan ICDs,
  arbitrary runtime bundles, or brand-specific environment flags.
