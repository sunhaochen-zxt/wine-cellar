# Wine Cellar

**A flexible Windows application environment manager powered by Wine and PocketNT.**

[English](README.md) · [简体中文](README.zh-CN.md)

`Linux development preview` · `Flutter + Rust` · `GPL-3.0-only`

Wine Cellar organizes Windows applications into independent **Bottles**.
Wine Bottles have a Wine prefix, runner, graphics components and launch
configuration. Experimental PocketNT Bottles use an independent Windows
rootfs and the official PocketNT runtime. The engine is fixed at creation;
Wine and PocketNT environments never share a prefix. Inspired by the approachable workflow of Bottles, it
aims to offer a powerful, predictable management experience without
tying the interface to a particular operating system or runner.

Linux comes first. An independent platform backend leaves room for
Android and other platforms later.

![Wine Cellar — individual Bottle management on Linux](docs/images/bottle-detail-en.png)

*The native Linux development build, running with disposable test data.*

## What you can do

| | |
| :--- | :--- |
| **PocketNT engine (Linux Alpha)** | Independent official runtime download/import, separate Windows rootfs, native desktop and EXE launch, console probe and local logs. Windows setup is performed interactively by upstream PocketNT. |
| **Bottles & programs** | Create, duplicate and configure independent Wine prefixes. Discover installed programs, save shortcuts and run multiple compatible applications from the same Bottle. |
| **Runners & components** | Use system Wine or install verified WoW64/multilib runners, DXVK, VKD3D-Proton and DXVK-NVAPI. Versions coexist, with explicit switching, SHA-256 validation and resumable downloads. |
| **Launch control** | Set Bottle defaults or per-program overrides: Wayland/X11, GPU preference, synchronization, DLL overrides, environment variables, MangoHud, GameMode, Gamescope and trusted command hooks. |
| **Session management** | View Wine logs, exit status, tracked Linux and Windows processes and available CPU/RAM metrics. Reconnect to ongoing sessions and recover interrupted prefixes explicitly. |
| **Tools & storage** | Access Winecfg, Windows tools, drive mappings and fonts. Use portable backups, optional incremental or reflink snapshots, independent restoration and alternate library directories. |
| **Desktop integration** | Launch EXE/MSI files, create desktop entries and use the native CLI. Switch between English and Simplified Chinese. |

**You stay in control.** Installing a component does not change a
Bottle's selected version. Ordinary runner and graphics configuration
changes do not automatically create snapshots. Dependencies can be
installed manually; extensible provider interfaces leave room for future
integrations.

## Getting started

Wine Cellar is currently a **Linux x86-64 development preview**. There
are no published release packages yet.

1. Install a usable system Wine distribution with its matching wineserver,
   or install a managed runner in **Components**.
2. Create a **Bottle**, open it and optionally choose its default runner
   in **Launch defaults**.
3. Select **Run EXE** to launch a trusted Windows executable, or save it
   as a shortcut in the Bottle.
4. Configure graphics and launch options as needed. Use **Snapshots**
   and **Export backup** when you want a recovery point or portable copy.

For the second engine, choose **Bottles → PocketNT · Alpha**. See the
[PocketNT Alpha guide](docs/POCKETNT_ALPHA.md) for the requirements,
Windows licensing/setup and current test boundaries.

For component selection, version switching, backups, Wine tools and
command-line examples, see the [Linux user guide](docs/USER_GUIDE.md).

## Build locally

Requirements: Flutter 3.50.4 / Dart 3.14.4 and Rust (1.101.0 validated;
minimum core Rust 1.89), Clang, CMake, Ninja, pkg-config, GTK 3 development
files, liblzma and curl. A MinGW-w64 x86-64 compiler enables the optional
Windows process probe.

From the repository root:

```sh
cd app
flutter pub get
flutter build linux --release
```

Run the resulting manager:

```sh
./build/linux/x64/release/bundle/wine_cellar
```

The build includes the Rust management executable. Keep the entire
bundle together; no system-wide Wine Cellar installation or root
privileges are required. For a development session, use
`flutter run -d linux` instead.

From the repository root, `scripts/check-linux.sh` checks and builds
the project; `scripts/package-linux.sh /absolute/new-output-directory`
packages an already validated local release and its source with checksums.
Run `scripts/check-linux-package.py /absolute/output-directory` to verify the
archives, complete payload and a disposable packaged-core restart.
GitHub Actions workflows are manual-only.

## Architecture

```text
Flutter interface / native CLI
              │
         Typed client
              │
      Rust shared core
              │
   Replaceable service contracts
       ┌──────┴──────┐
   Linux backend    Future backends
       │             Android / macOS
  Wine · display · processes · storage
```

Wine Cellar manages the runtime rather than drawing Windows application
frames itself. Each launched program appears in its own native execution
window. Platform-specific execution, display, process control and storage
are separated from Flutter; dependencies and component providers are
replaceable rather than assumed to work identically across platforms.

| Directory | Purpose |
| :--- | :--- |
| [`app/`](app/) | Adaptive Flutter manager and language resources |
| [`core/`](core/) | Rust domain, IPC, orchestration and platform providers |
| [`catalog/`](catalog/) | Pinned component manifests |
| [`scripts/`](scripts/) | Local checks, packaging and smoke tests |
| [`docs/`](docs/) | User guide, protocols, audit and compatibility evidence |

## Project status & roadmap

| Platform | Status |
| :--- | :--- |
| **Linux x86-64** | Development preview; implemented and locally validated |
| Linux ARM64 | Planned; runtime and host compatibility need validation |
| Android ARM64 | Planned; native runtime, display, input and audio integration |
| macOS | Future exploration |

**Current priority:** Linux correctness, compatibility and usability.
The development tests include real Wine and X11/Wayland execution,
software Vulkan, core IPC and storage recovery; the current audit
records 93 Rust and 46 Flutter tests passing. Physical GPU coverage,
broader Windows application compatibility, Gamescope and wider Linux
distribution testing remain ongoing work.

Wine prefixes are not security sandboxes. Only launch trusted Windows
programs and explicitly chosen host commands.

## Documentation

- [Linux user guide](docs/USER_GUIDE.md): practical setup and operation
- [Architecture](docs/ARCHITECTURE.md): layered design and platform services
- [Local protocol](docs/PROTOCOL.md): typed core API and data formats
- [Component downloads](docs/COMPONENT_DOWNLOADS.md): pinned archives, versions and resumption
- [Dependency and installer preview](docs/DEPENDENCY_INSTALLERS.md): explicit Bottles recipe steps
- [Program discovery](docs/PROGRAM_DISCOVERY.md): Start Menu shortcut discovery
- [Development validation](docs/DEVELOPMENT.md) and [Linux compatibility](docs/LINUX_COMPATIBILITY.md): test evidence and known limitations
- [Code audit](docs/AUDIT.md): reproduced defects, fixes and regression tests

## License

Wine Cellar source code is licensed under [GPL-3.0-only](LICENSE).
Third-party Wine runners, graphics components and dependencies retain their
respective licenses. The bundled CJK interface font is a small derivative
of Noto Sans CJK SC under the [SIL Open Font License 1.1](app/assets/fonts/OFL.txt).


For repeated preview testing, close all manager windows and run the bundled
`./cleanup-test-data.sh`. It previews and explicitly resets recognized test
libraries, including separately registered storage directories, without
following external drive mappings. See [offline test data reset](docs/TEST_DATA_RESET.md).
