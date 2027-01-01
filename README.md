# Wine Cellar

[简体中文](README.zh-CN.md)

An open-source, cross-platform Wine environment manager for Android and Linux, built with Flutter.

> Wine Cellar 是一个面向 Android 和 Linux 的跨平台 Wine 环境管理器。核心理念是像 Bottles 一样管理相互独立的 Windows 应用环境，而不是只做游戏启动器。

**Status: Linux development preview.** Linux supports private Wine prefixes, editable saved shortcuts and literal launch arguments, concurrent per-program launches, reconnectable session management, bounded persistent logs and identity-checked Windows process control. The catalog includes verified standard glibc WoW64 and multilib Wine runners, explicit local archive import, DXVK, VKD3D-Proton and DXVK-NVAPI with independent DLL transactions, and reference-aware component removal. Desktop entries, a native CLI, explicit Start Menu discovery, and direct environment duplication/config/external import are available. Bottle-level defaults (including a persistent runner preference) and per-program overrides, optional MangoHud/GameMode/Gamescope, explicit trusted launch hooks/wrappers and per-program graphics bypass are available. Typed native Wine tools are supported. Stopped-prefix snapshots (including explicit incremental mode and optional strict reflink), alternate library roots, portable backup/import, explicit deletion, direct runner switching and optional isolated migration are implemented. Dependency installation remains manual with an extension contract; Android is deferred until Linux is stable. GPU and application compatibility depend on the selected runtime, host and display; see [validation](docs/DEVELOPMENT.md), [code audit](docs/AUDIT.md), and [Linux compatibility](docs/LINUX_COMPATIBILITY.md). The manager is available in English and Simplified Chinese. No releases are available.

## Goals

- A shared, adaptive Flutter interface for desktop and mobile.
- Independent Wine prefixes (services, applications, games) with per-environment settings.
- Manage Wine runners and graphics components separately from the UI; keep dependency installation manual and extensible.
- Launch applications with reproducible configuration and useful logs.
- Explicit portable import/export and optional snapshots, without mandatory automatic copies.

## Architecture

The Flutter presentation layer and environment configuration model are shared. See [architecture](docs/ARCHITECTURE.md) and [local protocol](docs/PROTOCOL.md). Platform-dependent execution is behind a backend interface; the manager should not assume that Android is a desktop Linux distribution.

| Layer | Linux | Android |
| --- | --- | --- |
| Execution | Installed or managed Wine runners | Compatible ARM64 Wine runtime and x86 translation where required |
| Graphics | Desktop X11/Wayland, Vulkan/OpenGL | Android display/input integration and compatible graphics drivers |
| Storage | Native filesystem paths | App-private storage and user-granted files |
| Process management | Desktop process lifecycle | Android lifecycle and foreground execution requirements |

Existing open-source projects (Wine, Box64, DXVK, VKD3D-Proton and others) may be used as components when compatible. Third-party components retain their own licenses. Wine Cellar will not require a specific custom kernel or disable Android security controls. NTSYNC will be an optional capability when available to the selected runtime.

## Roadmap

- [x] Shared Flutter application scaffold and backend contract
- [x] Linux environment profile creation, listing and persistence
- [x] Discover system Wine binaries and report host capabilities
- [x] Environment creation, configuration, rename and explicit deletion
- [x] Linux launch pipeline: select system Wine, initialize a prefix, launch an EXE, capture logs and request scoped stop
- [x] Saved application shortcuts, prefix-local Windows process probe, owned Linux command metrics and manager reconnect
- [x] Private bounded session history across daemon exit/crash and explicit inactive-prefix recovery diagnostics
- [x] Environment defaults, program-level overrides and saved shortcut editing
- [x] Standard Wine runner catalog and verified local runner imports
- [ ] Continued Linux distro, GPU and real application compatibility matrix
- [ ] Android backend: runtime packaging, display, input and audio integration
- [x] Versioned component catalog, HTTPS/offline downloads, SHA-256 verification, bounded safe extraction and cancellable installation tasks
- [x] Per-environment DXVK version lock, transactional DLL activation/switch/restore and crash-journal recovery
- [x] Linux x86-64 managed Wine runner installation, compatibility preflight and fresh-prefix version binding
- [x] Stopped-prefix snapshots, verified atomic restore and retained recovery copies
- [x] Direct managed runner switching without automatic snapshots; optional isolated migration and cross-version snapshot rollback
- [x] VKD3D-Proton version lock and independent small DLL transactions with compatible DXVK/DXGI
- [x] DXVK-NVAPI version lock and independent DLL transactions; optional MangoHud/GameMode
- [x] Verified portable prefix export/import and reference-aware component removal
- [x] Explicit internal snapshot deletion and durable diagnostics
- [x] Manual EXE/MSI installation and dependency extension interface
- [x] Explicit incremental snapshot deduplication and best-effort reflink copies
- [x] Automated local regression, manual-only CI, and Linux ABI compatibility documentation
- [ ] Android real-device runtime and display validation

## Develop on Linux (x86-64)

Install Flutter 3.50.4 / Dart 3.14.4, Rust 1.101.0 (minimum core Rust 1.89),
and the usual Flutter Linux build dependencies: clang, cmake, ninja-build,
pkg-config, libgtk-3-dev and liblzma-dev, plus curl for Linux HTTPS component downloads. Install MinGW-w64 (e.g. gcc-mingw-w64-x86-64-posix on Debian/Ubuntu) to build the optional Windows process probe for x86-64 Wine. No root is needed to run the manager.

```sh
cd app
flutter pub get
flutter run -d linux
```

The native build compiles the Rust core and places it next to the Flutter
executable. The release bundle is at `app/build/linux/x64/release/bundle/`.
For formatting, static analysis, Rust and Flutter tests and a release build,
run `scripts/check-linux.sh` from the repository root. Hosted GitHub Actions
are manual-only to preserve runner minutes. To package a locally validated
release for manual testing, run
`scripts/package-linux.sh /absolute/new-output-directory`. This creates a
relocatable x86-64 tar.gz, a companion tracked-source archive and SHA-256
checksums; it does not install system files, publish a release or run CI.

Install a supported system Wine distribution including its matching wineserver.
From **Bottles**, create a Bottle, open its card and choose **Run EXE**. Enter an absolute path
to a trusted executable and select the runtime/display. Arguments are provided
one per line (no shell expansion). The first launch initializes the prefix.
Auto display prefers native Wayland when detected; explicit X11 is available for compatibility. Native Wine Wayland window creation was verified locally with Weston headless/Pixman and no X11/XWayland; GPU acceleration remains unverified. The Sessions screen lists owned Linux command PIDs and their cumulative CPU time/working set, exit status and logs. With the optional probe it also lists Windows PIDs within the selected prefix and allows explicit identity-checked termination of non-protected processes. The Windows app opens its own native window. Use **Save shortcut** to register a reusable launch entry without running it; deleting the entry never deletes the EXE or prefix. Use **Edit shortcut** to change its name, executable, literal argument list, display backend or debug setting; runtime, environment and launch overrides remain unchanged. **Rename Bottle** changes only the display name, not the prefix identity or runner binding. Neither edit creates a snapshot.

The Bottle list shows each prefix's name, template, runner, saved program
count and active-session state. Open a card to manage that Bottle: launch
programs, discover Start Menu shortcuts scoped to its prefix, change
configuration or graphics, open Wine tools, create/restore manual snapshots,
export/duplicate, rename or delete. The global Library still aggregates all
saved programs; Components and Sessions remain global. The back arrow returns
to the list even when the detail page is scrolled. Narrow windows stack the
management groups. "Bottle" is the UI name for an existing environment; the
stored identifiers, prefix layout, CLI and IPC are unchanged.

The interface supports English and Simplified Chinese, follows the system
language by default, and allows a persistent override in Settings. Language
resources are extensible JSON catalogs in app/assets/l10n/; program names,
paths, provider metadata and original Wine logs remain literal. A small bundled
OFL-licensed Cellar Han UI font subset covers the interface glyphs; install
normal system CJK fonts for wider user-name/path coverage.

The **Wine tools** entry on the Bottle detail page opens Wine's own configuration
(winecfg includes Windows version, library overrides, drive mappings and virtual
desktop settings), Registry Editor, graphical Command Prompt, MSI installer,
Uninstaller, File Explorer, or a named virtual desktop with explicit dimensions.
They use the selected environment and runner through the same session/log
supervisor. Virtual desktop and graphical tool behavior depend on the Wine
runner and display backend; try X11 if needed. MSI accepts trusted local
packages only. No dependency manager or automatic full-prefix snapshot is used
for these actions.

**Isolation and lifecycle:** a Wine prefix is not a security sandbox. Run
trusted applications only. The manager supports multiple simultaneous programs in each prefix under one
exclusive prefix supervisor. Each launch has its own logs and exit status;
Windows process enumeration and identity-checked termination are prefix-local.
End environment and Force-stop environment affect the entire prefix; use the
Windows process panel to terminate an individual Windows process. Shared runner,
graphics layer and synchronization changes take effect only when the prefix is idle. Closing the management UI does not force-stop the application. A per-user local daemon owns live sessions, allowing the management UI to reconnect while a session remains active. It exits after 30 seconds with no active sessions or clients. Session logs and exit records are retained locally (32 records, last 256 chunks each), including interrupted records after manager crashes. Interrupted records never advertise old PIDs as controllable. Prefix diagnostics distinguish leased prefixes from stale session markers and let you explicitly verify the recorded Wine server is idle before clearing a marker. This does not reattach after a daemon crash, and existing Wine activity is never adopted or stopped automatically.

## License

Wine Cellar is licensed under the GNU General Public License v3.0. See [LICENSE](LICENSE).


### Component catalog

The Components page includes reviewed, pinned DXVK 2.7.1 and 3.1 and VKD3D-Proton 3.0.1 and 3.2 manifests from the
official upstream releases, and allows importing a trusted local JSON manifest.
Click Download or Install local archive to explicitly begin a background
install. Downloads use the Linux curl provider over HTTPS with normal
certificate verification; the Rust core checks the declared size and
SHA-256 before extracting tar, tar.gz, tar.xz or tar.zst to an immutable version
directory. Installation stages components only; it does not execute an archive's contents or automatically enable DXVK. To explicitly select an installed DXVK version, open an environment's Graphics settings. Its exact version and archive digest are stored per environment and applied only on the next launch. The managed activation verifies PE architecture and per-DLL integrity, backs up and restores original prefix DLL files or symbolic links, and sets native Wine DLL overrides only for that application's launch. Select Wine builtin/original to restore the original files on the next launch. A crash journal protects interrupted switches; changed external files fail closed. DXVK and VKD3D-Proton both support x86-64 Wine prefixes containing system32/syswow64. VKD3D-Proton uses DXVK 2.1 or newer for DXGI; DirectX 12 selection offers an installed compatible DXVK version if needed. The two layers retain only their own DLL backups (10 for DXVK, 4 for VKD3D-Proton); switching them never creates a full prefix snapshot.

For managed Wine, install a Wine 10.0 or 11.0, Wine 11.0 Staging or Staging-TKG (Kron4ek), Caffe 10.0 (pure WoW64), or Soda 11.0-10 (multilib) runner from Components, then select it as the default runner in the environment’s **Launch defaults**, or choose it in the EXE launch dialog for a fresh environment. The default preselects the runner in launch, Wine tools and new shortcut dialogs; it does not bind or initialize a prefix. Existing explicitly configured shortcuts keep their selected runner while the Bottle is unbound; after first managed binding all its shortcuts follow the bound version, including shortcuts previously saved with System Wine. Versions coexist independently; the exact component key and artifact SHA-256 determine the runtime ID. The immutable payload is reverified at launch and the matching loader/server must pass version probes. Existing prefixes are not silently upgraded or downgraded: a managed prefix remains bound to its first chosen version. Use Switch Wine runner to change that binding directly, without a full snapshot. The next launch updates the prefix with the new Wine version. System Wine remains available when a matching executable wineserver is detected next to its Wine executable. Linux x86-64 glibc pure WoW64 and multilib archives with the supported relocatable layouts are currently supported; runtime selection is ABI/layout-based, not brand-specific. Multilib runners require an executable i386 glibc loader at `/lib/ld-linux.so.2` and the distribution’s 32-bit Wine host libraries. If you already have a trusted compatible build, use **Import local Wine runner** in Components, supply the absolute archive path and a name/ID/version, and let the installer pin its exact SHA-256 and size. The local-only entry has no download URL; keep the archive for future explicit reinstalls. Other trusted compatible releases can be imported via a pinned component manifest. Wine64-only releases and launchers requiring Steam/Proton-specific setup are not accepted as supported runner profiles. Host library/graphics compatibility is not guaranteed. Other component kinds remain staged only.
See [the protocol](docs/PROTOCOL.md) for limits and [validation](docs/DEVELOPMENT.md).

VKD3D-Proton is independently licensed under [LGPL-2.1-or-later](https://github.com/HansKristian-Work/vkd3d-proton).
DXVK is independently licensed under [Zlib](https://github.com/doitsujin/dxvk/blob/v3.1/LICENSE).
Wine itself is licensed under the LGPL-2.1-or-later; its [Kron4ek builds](https://github.com/Kron4ek/Wine-Builds) and [Caffe/Soda builds](https://github.com/bottlesdevs/wine) also retain the licenses of included dependencies. The catalog contains upstream release metadata, not a redistributed runtime.


### DXVK-NVAPI (Linux x86-64, optional)

The catalog includes the pinned [DXVK-NVAPI 0.9.3 release](https://github.com/jp7677/dxvk-nvapi/releases/tag/v0.9.3).
Use **Graphics → DXVK-NVAPI settings** to choose an installed version.
It requires a selected DXVK version 2.7 or newer (the pinned 2.7.1 and
3.1 support the required enable flag). The manager stages the official
archive, independently verifies the three x86/x64 PE DLLs, and
transactionally installs only `nvapi64.dll` and `nvofapi64.dll` in
system32 and `nvapi.dll` in syswow64. Turning it off restores the exact
original files without a prefix snapshot; selecting Wine builtin can
also disable the dependent layers explicitly. Other DLL layers are
independent. Existing snapshots, portable backups, runner migrations and
component removal track the NVAPI lock and applied state.

DXVK-NVAPI provides NVIDIA API translation/forwarding, not the actual
DLSS, Reflex or PhysX implementation. The needed hardware, proprietary
driver libraries and extensions are not included. Cellar does not
spoof GPUs, install the optional Vulkan Reflex layer or execute the
archive's test programs automatically. Actual NVIDIA GPU feature use
has not been tested.

### Optional host gaming tools (Linux)

MangoHud and GameMode can be requested as environment launch defaults or
overridden per saved application and one-off launch. The manager detects
the `mangohud` and `gamemoderun` executables on the host PATH. Install either
tool yourself when wanted; neither is downloaded, installed, or enabled
automatically. The wrappers apply only to the selected Windows application,
not Wine configuration tools, initialization, process probes or wineserver
controls. An unavailable requested wrapper gives an actionable error.

MangoHud provides an overlay with compatible Vulkan/OpenGL drivers; GameMode
requests temporary host optimizations as provided by its existing daemon.
Executable detection is not proof of actual overlay rendering, daemon access,
GPU compatibility or a performance improvement.

### Installed component storage (Linux)

Open **Components → Storage & removal** to measure installed versions on
demand. The dialog separates logical file sizes from allocated filesystem
blocks (including metadata and payload, counted once per inode). This is
not the compressed archive size or a promise of exact freed disk space.

Remove an unused version explicitly. Its catalog entry and source archive
remain available for reinstall. Removal refuses components referenced by
desired or applied graphics, an unfinished activation, a bound runner,
an unbound shortcut, snapshots, or an installed dependency. Close active
Wine environments and finish install/snapshot/backup operations first.
No prefix files, user snapshots, or unrelated versions are removed; no
automatic deletion or snapshot is performed.

### Prefix snapshots (Linux)

Use **Snapshots** on a stopped, initialized environment. Give a snapshot a
name; the background task copies and verifies its prefix, managed Wine binding,
and graphics activation/backup state. It records the desired DXVK, VKD3D-Proton and DXVK-NVAPI selections.
Restoring requires the recorded runner to be available and the same desired graphics
versions, verifies the snapshot, and atomically exchanges the complete environment
data directories, including the recorded managed runner binding.
The old directory remains as a separate recovery snapshot. Both versions keep
their file contents, ordinary modes, modification times, owned group metadata,
internal hardlinks, supported user attributes and ACLs. External drive links
are copied as links, never as the contents of the external target.

No running or interrupted Wine session, external mount, special file, unsupported
privileged attribute, or unknown environment-level object is silently backed up.
Ordinary copies attempt filesystem reflink and fall back to a verified byte copy. Explicit incremental snapshots reuse unchanged internal snapshot data; strict reflink mode fails if unsupported. Allow additional local disk space for staging. There is no automatic creation, deletion or compression. Internal snapshots can be deleted explicitly. On system Wine, the OS package version
is not pinned. Managed Wine snapshots can restore their recorded installed runner across versions; system-Wine-to-managed conversion is not supported. A restore does not migrate or restore application shortcuts or external drives. See [snapshot protocol and limitations](docs/PROTOCOL.md).



### Portable backups and explicit deletion (Linux)

Open the Bottle, choose **Export backup**, and choose a new absolute local
filename outside the managed internal directories of any Cellar library. **Import backup** creates a distinct verified environment with a new
ID/name, prefix data, saved shortcuts and the recorded configuration. Archives
never replace an existing file or environment. They retain link mappings as
text without copying external drive contents; internal paths are rebased and
nonportable settings are reported. Runner and component packages are not
embedded. Trusted host wrappers and pre/post commands are removed from the
archive copy, not the live Bottle. Cross-library prefix imports must use portable
export/import through the owning library rather than bypassing its lease. See the [format and limitations](docs/PROTOCOL.md#portable-environment-backups-linux).

Environment and snapshot deletion are separate, explicit actions with
confirmation. Stop the prefix, resolve interrupted recovery markers, and
delete any internal snapshots individually before deleting the environment.
Only its managed prefix and associated catalog entries are removed; portable
backups and external mapped data are not followed or removed. A portable
backup stored inside a managed tree must be moved outside before deletion.
There is no automatic cleanup, full backup, or snapshot.

### Switch managed Wine versions

For routine version changes, select **Switch Wine runner** on a stopped
environment. Selection changes only its binding; on the next launch Wine
updates the prefix and Cellar reapplies the selected graphics layers. No
full snapshot is created. You can select the old installed runner again,
although that does not reverse registry or file changes Wine may have made.

For optional verified migration and a complete rollback, open **Snapshots**,
choose another installed managed runner and confirm **Migrate Wine**. Requires the system Linux `bubblewrap` package and working
unprivileged user/mount/PID/network namespaces. The task copies the stopped
prefix, verifies the copy, runs the target Wine's update and 64-bit/32-bit
console probes inside a private mount and network namespace, reapplies the
selected DXVK, VKD3D-Proton and DXVK-NVAPI (if any), then atomically switches the prefix and its exact
runner binding. The prior prefix/runner remain as a recovery snapshot. The
original path is backed only by the temporary staged copy during Wine update;
system libraries and runner packages are read-only and the real home and
external drives are not mounted. There is no unsandboxed migration fallback.
Normal application launches are not sandboxed by this migration provider.

To roll back, select the pre-migration snapshot and confirm Restore. Its
recorded managed runner must still be installed and intact; keep the same
desired graphics selections or explicitly reselect them first. All saved application
shortcuts follow the current managed Bottle binding, so moving a prefix between
versions does not require editing each shortcut. Direct launch requests still
must match the bound runner. Wine's own update and 32/64-bit console tests
are not proof that every application works; attempting a downgrade can fail,
in which case the original remains active. No isolated migration or full snapshot is performed automatically.

## Desktop and command-line integration (Linux)

The release includes `wine-cellar-cli` beside the manager. Run
`./wine-cellar-cli --help` for explicit commands, e.g.
`./wine-cellar-cli list applications`, `./wine-cellar-cli run APP_ID`,
`./wine-cellar-cli list sessions` and `./wine-cellar-cli logs SESSION_ID`.
Add `--json` before the command for machine-readable successful results.
Direct EXE arguments after `--` are literal, not shell commands. CLI and
Flutter use the same private per-user daemon; launching from a terminal
or application menu does not spawn a different prefix manager.

From a saved program in Library, choose **Desktop integration → Add
desktop entry**. This creates a user-local application menu entry pointing
to its stable application ID, so runner switching and later launch
settings remain effective. The explicit remove operation only removes
the matching Cellar entry, not the EXE or prefix. Existing desktop entries
are not overwritten. Register the manager from Settings to provide an
Open With option for local EXE/MSI files; file-open requests ask which
environment to use and then show the normal launch/install dialog.
No MIME default is changed. If the extracted bundle moves, remove and
re-register its entries. No Steam library or system-wide writes are made.

The Library also offers [explicit Start Menu program discovery](docs/PROGRAM_DISCOVERY.md),
including local EXE paths and literal arguments from supported Wine
shortcuts. The backup menu supports direct duplication, config-only
export/import and copying in a user-selected stopped foreign Wine prefix.
Foreign Bottles/Lutris metadata is not executed or silently translated;
review runner and graphics settings before using an imported prefix.
Prefix configuration and Wine tools offer explicit Windows versions,
drive mappings, local font copies/removal, and optional PulseAudio and
DXVK HUD settings. No operation automatically installs dependencies or
creates a snapshot.


### Advanced controls and components

Launch overrides support optional Gamescope, DXVK frame-rate settings,
per-application graphics bypass and explicit trusted executable wrappers
and pre/post hooks. Neither selecting a component nor these client-only
overrides changes other applications' settings. Imported backups and
templates never activate host commands from another installation. See
[protocol details](docs/PROTOCOL.md).

The component list supports [manual pinned-catalog comparison and pause/resume
of verified downloads](docs/COMPONENT_DOWNLOADS.md). A distinct official
release metadata query is explicit and read-only; it does not install or
trust a new component automatically. Existing versions remain installed
and selected until explicitly changed. The optional development Wine 11.23
is labelled rather than made a default.

Settings → Storage directories opens a separate library in another
owned directory without moving the existing environment. Copy operations
attempt reflink and safely fall back; explicit strict reflink snapshots
fail on unsupported filesystems. Manual incremental snapshots reuse
unchanged internal snapshot files and remain independently restorable
even after deleting the base. Peak staging can still require full-copy
space. Do not modify internal snapshot directories manually.
