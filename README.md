# Wine Cellar

An open-source, cross-platform Wine environment manager for Android and Linux, built with Flutter.

> Wine Cellar 是一个面向 Android 和 Linux 的跨平台 Wine 环境管理器。核心理念是像 Bottles 一样管理相互独立的 Windows 应用环境，而不是只做游戏启动器。

**Status: M0 Linux development preview.** Flutter and the Rust core are connected through private local IPC. Environment metadata and host runtime discovery work; real Wine execution, Android and bundled runtimes are not implemented. No releases are available.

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
- [ ] Linux backend: select a runner and launch an executable with logs
- [ ] Android backend: runtime packaging, display, input and audio integration
- [ ] Runner/component downloads with verified checksums
- [ ] Dependency management, export/import and snapshots
- [ ] Automated tests and device compatibility documentation

## Develop on Linux (x86-64)

Install Flutter 3.50.4 / Dart 3.14.4, Rust 1.101.0 (minimum core Rust 1.89),
and the usual Flutter Linux build dependencies: clang, cmake, ninja-build,
pkg-config, libgtk-3-dev and liblzma-dev. No root is needed to run the manager.

```sh
cd app
flutter pub get
flutter run -d linux
```

The native build compiles the Rust core and places it next to the Flutter
executable. The release bundle is at `app/build/linux/x64/release/bundle/`.
For formatting, static analysis, Rust and Flutter tests and a release build,
run `scripts/check-linux.sh` from the repository root.

## License

Wine Cellar is licensed under the GNU General Public License v3.0. See [LICENSE](LICENSE).
