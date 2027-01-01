# Wine Cellar

An open-source, cross-platform Wine environment manager for Android and Linux, built with Flutter.

> Wine Cellar 是一个面向 Android 和 Linux 的跨平台 Wine 环境管理器。核心理念是像 Bottles 一样管理相互独立的 Windows 应用环境，而不是只做游戏启动器。

**Status: Linux development preview.** Linux supports private Wine prefixes, saved application shortcuts, launching EXEs, concurrent per-program launches in each prefix, local reconnect, bounded logs, Linux host command metrics and optional Windows process enumeration and identity-checked termination. The component catalog supports verified version staging via HTTPS or local archives, and per-environment DXVK and VKD3D-Proton selection with transactional DLL switching and restoration. Linux x86-64 glibc WoW64 Wine runners can also be installed and pinned to fresh prefixes. Stopped-prefix snapshots and verified atomic restore retain the pre-restore state. Managed Wine runners can switch directly without snapshots; optional isolated migration retains the old runner/prefix for rollback. Environment defaults and program-specific overrides are available, alongside typed Wine native tools. Dependency installation remains manual, with a backend extension contract only; Android support is deferred until Linux is stable. Wine compatibility depends on the installed runtime and display; see [validation](docs/DEVELOPMENT.md). No releases are available.

## Goals

- A shared, adaptive Flutter interface for desktop and mobile.
- Independent Wine prefixes (services, applications, games) with per-environment settings.
- Manage Wine runners, dependencies and graphics components separately from the UI.
- Launch applications with reproducible configuration and useful logs.
- Simple import/export and snapshots in later releases.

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
- [ ] Environment configuration model, create/list/edit/delete containers
- [x] Linux launch pipeline: select system Wine, initialize a prefix, launch an EXE, capture logs and request scoped stop
- [x] Saved application shortcuts, prefix-local Windows process probe, owned Linux command metrics and manager reconnect
- [ ] Broader Linux runtime compatibility matrix, persistent history across daemon crash, component installation and additional per-app settings
- [ ] Android backend: runtime packaging, display, input and audio integration
- [x] Versioned component catalog, HTTPS/offline downloads, SHA-256 verification, bounded safe extraction and cancellable installation tasks
- [x] Per-environment DXVK version lock, transactional DLL activation/switch/restore and crash-journal recovery
- [x] Linux x86-64 managed Wine runner installation, compatibility preflight and fresh-prefix version binding
- [x] Stopped-prefix snapshots, verified atomic restore and retained recovery copies
- [x] Direct managed runner switching without automatic snapshots; optional isolated migration and cross-version snapshot rollback
- [x] VKD3D-Proton version lock and independent small DLL transactions with compatible DXVK/DXGI
- [ ] Other component-specific activation providers
- [ ] Dependency management, portable export/import and snapshot deduplication
- [ ] Automated tests and device compatibility documentation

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
are manual-only to preserve runner minutes.

Install a supported system Wine distribution including its matching wineserver.
From Environments, create a profile, choose **Run EXE**, enter an absolute path
to a trusted executable and select the runtime/display. Arguments are provided
one per line (no shell expansion). The first launch initializes the prefix.
Auto display prefers native Wayland when detected; explicit X11 is available for compatibility. Native Wine Wayland window creation was verified locally with Weston headless/Pixman and no X11/XWayland; GPU acceleration remains unverified. The Sessions screen lists owned Linux command PIDs and their cumulative CPU time/working set, exit status and logs. With the optional probe it also lists Windows PIDs within the selected prefix and allows explicit identity-checked termination of non-protected processes. The Windows app opens its own native window. Use **Save shortcut** to register a reusable launch entry without running it; deleting the entry never deletes the EXE or prefix.

The **Wine tools** button on each environment opens Wine's own configuration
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
graphics layer and synchronization changes take effect only when the prefix is idle. Closing the management UI does not force-stop the application. A per-user local daemon owns live sessions, allowing the management UI to reconnect while a session remains active. It exits after 30 seconds with no active sessions or clients. Logs and completed session history are bounded in daemon memory, not persisted/exported automatically. This does not reattach after a daemon crash, but startup checks initialized prefixes for an existing wineserver and refuses to adopt or stop unmanaged activity.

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

For managed Wine, install a Wine 10.0 or 11.0 WoW64 runner from Components, then choose it in the EXE launch dialog for a fresh environment. Versions coexist independently; the exact component key and artifact SHA-256 determine the runtime ID. The immutable payload is reverified at launch and the matching loader/server must pass version probes. Existing prefixes are not silently upgraded or downgraded: a managed prefix remains bound to its first chosen version. Use Switch Wine runner to change that binding directly, without a full snapshot. The next launch updates the prefix with the new Wine version. System Wine remains available. Only Linux x86-64 glibc WoW64 archives with the supported relocatable layout are currently supported; host library/graphics compatibility is not guaranteed. Other component kinds remain staged only.
See [the protocol](docs/PROTOCOL.md) for limits and [validation](docs/DEVELOPMENT.md).

VKD3D-Proton is independently licensed under [LGPL-2.1-or-later](https://github.com/HansKristian-Work/vkd3d-proton).
DXVK is independently licensed under [Zlib](https://github.com/doitsujin/dxvk/blob/v3.1/LICENSE).
Wine itself is licensed under the LGPL-2.1-or-later; its [Kron4ek builds](https://github.com/Kron4ek/Wine-Builds) also retain the licenses of included dependencies. The catalog contains upstream release metadata, not a redistributed runtime.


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
and graphics activation/backup state. It records the desired DXVK and VKD3D-Proton selections.
Restoring requires the recorded runner to be available and the same desired graphics
versions, verifies the snapshot, and atomically exchanges the complete environment
data directories, including the recorded managed runner binding.
The old directory remains as a separate recovery snapshot. Both versions keep
their file contents, ordinary modes, modification times, owned group metadata,
internal hardlinks, supported user attributes and ACLs. External drive links
are copied as links, never as the contents of the external target.

No running or interrupted Wine session, external mount, special file, unsupported
privileged attribute, or unknown environment-level object is silently backed up.
Snapshots use full copies, so allow additional local disk space; there is no
automatic deletion or compression yet. On system Wine, the OS package version
is not pinned. Managed Wine snapshots can restore their recorded installed runner across versions; system-Wine-to-managed conversion is not supported. A restore does not migrate or restore application shortcuts or external drives. See [snapshot protocol and limitations](docs/PROTOCOL.md).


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
selected DXVK and VKD3D-Proton (if any), then atomically switches the prefix and its exact
runner binding. The prior prefix/runner remain as a recovery snapshot. The
original path is backed only by the temporary staged copy during Wine update;
system libraries and runner packages are read-only and the real home and
external drives are not mounted. There is no unsandboxed migration fallback.
Normal application launches are not sandboxed by this migration provider.

To roll back, select the pre-migration snapshot and confirm Restore. Its
recorded managed runner must still be installed and intact; keep the same
desired graphics selections or explicitly reselect them first. Managed application
shortcuts follow the current environment binding, so moving a prefix between
versions does not require editing each shortcut. Direct launch requests still
must match the bound runner. Wine's own update and 32/64-bit console tests
are not proof that every application works; attempting a downgrade can fail,
in which case the original remains active. No isolated migration or full snapshot is performed automatically.
