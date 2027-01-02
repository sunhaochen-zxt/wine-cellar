# Linux x86-64 compatibility

The Linux bundle contains a Flutter GTK executable and engine, a Rust
management executable and (when built with MinGW) a Windows process helper.
The desktop's native GTK/GLib, C++ runtime, display and GPU/audio libraries
are still host dependencies. Managed Wine runners have their own, independent
host requirements: a working Cellar bundle does not prove that every Wine
runner, display driver, or Windows application runs on that distribution.

## Local ABI evidence, 2027-01-01

The cloud release artifacts below were built on Debian 13; the current
manual GitHub workflow already uses Ubuntu 24.04. The two core artifacts
have different SHA256 fingerprints and were each tested, not assumed
interchangeable.

| Artifact (SHA256 prefix) | Strong GLIBC requirement | Weak GLIBC version | Strong GLIBCXX / CXXABI |
|---|---:|---:|---|
| Standalone Rust core `6ca7e996a7a3c2105` | 2.34 | 2.39 | none |
| Bundled Rust core `db73e6ca095ce19c` | 2.34 | 2.39 | none |
| Flutter entry point `4721527052376428` | 2.34 | none | 3.4 / 1.3 |
| Flutter engine `9f9c5d3be95c1a87` | 2.17 | 2.18 | none |
| Dart AOT library `437917e7e955f34f` | none | none | none |

These are **maximum imported version tags**, obtained from ELF version-needs
sections, not a complete list of host requirements. In particular,
`pidfd_spawnp` and `pidfd_getpid` are weak GLIBC_2.39 imports in the Rust
cores; treating 2.39 as a hard minimum would be incorrect.

- **Ubuntu 24.04.3 LTS (Noble):** Both cores ran hello, create/list environment,
  and restart/list successfully under its actual glibc 2.39-0ubuntu8.5
  loader. The Flutter executable's 73 resolved loader entries and engine's
  70 entries all pointed into the extracted Noble root or the supplied
  bundle. A separate eager-binding (`LD_BIND_NOW=1`) invocation of the
  executable reached GTK's expected `cannot open display` message with
  headless exit 1. This validates startup linkage, not a rendered GUI or
  Wine execution on Ubuntu.
- **Debian 12 (Bookworm):** Both cores ran exactly the same persistent IPC
  test under glibc 2.36-9+deb12u14, with eager binding. The loader warned
  that weak version GLIBC_2.39 was not found, but the runs exited
  successfully and the created environment was persisted. The full
  Bookworm GTK dependency closure, graphical window, manager daemon and
  Wine execution were **not** tested.
- Debian 13 has separate native QEMU GUI and actual Wine validation (see
  [Development validation](DEVELOPMENT.md)). This evidence does not
  establish compatibility for older releases such as Debian 11, Alpine
  (musl), arbitrary Fedora/Arch versions, ARM64, or Wine's host GPU stack.

Noble test inputs were the official
[Ubuntu Base 24.04.3 archive](https://cdimage.ubuntu.com/ubuntu-base/releases/noble/release/)
(SHA256
`6bc2cde3930ad088b3bb46fa45279e96d25bc3810f209850ecbe4722711874f9`,
signed SHA256SUMS verified with Ubuntu CD Image signing key fingerprint
`843938DF228D22F7B3742BC0D94AA3F0EFE21092`), plus 89 extracted runtime
packages selected from the
[official Noble main archive](https://archive.ubuntu.com/ubuntu/dists/noble/).
Noble InRelease signature and Packages.xz SHA256 were validated, then each
downloaded package's SHA256 was matched against the index. Bookworm libc6,
libgcc-s1 and libstdc++6 came from the
[official Debian Bookworm archive](https://deb.debian.org/debian/dists/bookworm/)
with signed InRelease, index digest and each package SHA256 verified.
No distro packages were installed onto the host and no privilege escalation,
container/chroot or hosted Actions run was needed.

## Repeatable release checks

Run after a native release build, with Python 3 and GNU binutils installed:

```sh
scripts/check-linux-abi.py app/build/linux/x64/release/bundle \
  --standalone-core core/target/release/wine-cellar-core
```

The script defaults to Ubuntu 24.04 symbol-version limits. To detect
regressions against an older intended ABI, pass e.g.
`--glibc 2.36 --glibcxx 3.4.30 --cxxabi 1.3.13` (Debian 12).
To additionally gate optional weak symbol versions, add `--strict-weak`.
The default treats a missing weak version only as a reported optional
dependency, so the actual dynamic smoke is still important.

An independently prepared distro root can be tested without installing
its libraries in the host. Use an official rootfs or packages authenticated
through the distro's signed package index, with the intended release's
GTK runtime dependencies available (for Ubuntu: `libgtk-3-0t64`,
`libepoxy0`, `libwayland-egl1`, `libfontconfig1` and their dependencies).
The root must contain x86-64 libc and its matching loader:

```sh
scripts/check-linux-abi.py app/build/linux/x64/release/bundle \
  --standalone-core core/target/release/wine-cellar-core \
  --sysroot /path/to/extracted/noble
# A minimal root with matching glibc and libgcc can exercise only the cores:
scripts/check-linux-abi.py app/build/linux/x64/release/bundle \
  --standalone-core core/target/release/wine-cellar-core --core-only \
  --sysroot /path/to/extracted/bookworm \
  --glibc 2.36 --glibcxx 3.4.30 --cxxabi 1.3.13
```

The check invokes the root's ELF loader with an explicit library search path
and cache disabled, rejects dependencies that resolve outside the bundle
or sysroot, and tests each core with a new temporary data directory.
Direct loader invocation is not a VM/chroot and does not validate privileged
operations, spawned helpers, daemon reconnect, runtime plugins loaded later,
GTK rendering, Wine or GPU support. For those use a real installation or a
disposable VM of the target distro with the dependencies installed, running
`scripts/smoke-linux.sh` and the native Wine examples.

## Build policy

Use Ubuntu 24.04 as the currently configured release-builder baseline, not
whatever latest desktop host happens to be available. If broadening the
baseline to Bookworm, build the **complete** native bundle in a Debian 12
userland (e.g. a disposable Debian 12 VM or unprivileged container on a
machine that supports it; install the native packages documented in
`.github/workflows/linux.yml`, using Debian package names where different),
use the pinned Rust and verified Flutter toolchains from the manual workflow,
and run `scripts/check-linux.sh`, the ABI check above with Bookworm limits,
and `scripts/smoke-linux.sh` there. A static check alone cannot replace a
native release build/test of that environment. Avoid copying hosts' glibc
into distributed app bundles or forcing users to replace their system
libraries. Keep managed Wine runtime compatibility separate from the
manager ABI; no runner-specific adapter is needed for this issue.

## Final integrated Linux release check (2027-01-01)

The standalone core and the core shipped with the release Flutter bundle
were byte-identical (SHA-256
`4f20cfe4083eddb147d6f7dd16de50ecba7a5bd54f65db273b9afa24e1bb01b0`).
The independently authenticated Noble and Bookworm loaders repeated the
hello/create/list/restart IPC smoke against both exact binaries. Noble also
resolved all 73 GUI and 70 Flutter engine dependencies within the
bundle/sysroot. Bookworm core-only validation passed despite the optional
GLIBC_2.39 weak-version diagnostic; GLIBC_2.34 remains the mandatory
symbol-version floor. These checks do not establish native GUI rendering
on either distro or Wine/GPU compatibility there.

### Subsequent Linux management update

After adding desktop/CLI integration, program discovery, prefix
copy/config/import and direct configuration, the release core and bundled
core again matched byte-for-byte (SHA-256
`7a3ea9024b6a07a4ee20e6e54c95ef0770d12f6894c3ed0e2e38b849cb382534`).
Both authenticated Noble and Bookworm loaders repeated the isolated
hello/create/list/restart test; Noble resolved the same 73 GUI and 70
Flutter-engine dynamic dependencies within the isolated sysroot. The
updated Debian 13 QEMU GUI mapped a real 1280x720 window; the included
`wine-cellar-cli` used its private daemon to get an empty environment list.
No Ubuntu/Bookworm physical desktop rendering or hardware GPU test
was implied.

### Advanced launch, storage and interface update

The final Linux release core and bundled core again matched byte-for-byte
(SHA-256 e9bba4db7c09383f96a79407dc60a97e05e671b1a78beac0e8b51a37c34a623e).
The authenticated Ubuntu 24.04 and Debian 12 isolated loaders repeated
the persistent IPC smoke. The Debian 13 real X11 manager and CLI shared
the private daemon; the advanced graphics and incremental real-Wine
regressions passed separately. The tests do not imply physical GPU,
native Gamescope compositor or arbitrary application compatibility.

### Bottle navigation, localization and audit update

The audited Linux release bundle core
`21484e741c393cda5e2579d9f4f59c2e9f5fbd174adaeef58b62e845edc397bc`
retains maximum strong GLIBC_2.34 and weak GLIBC_2.39 imports. The Flutter
entry point retains GLIBC_2.34, GLIBCXX_3.4 and CXXABI_1.3; the engine retains
strong GLIBC_2.17 and weak GLIBC_2.18. The bundled core passed
hello/create/list/restart under the authenticated Noble and Bookworm loaders.
Noble again resolved 73 GUI and 70 engine dependencies in the isolated root.
This does not establish actual GPU/app compatibility; the Chinese UI has a
bundled OFL fallback for its interface glyphs, with wider CJK input dependent
on installed host fonts.

### Optional Wayland integration and omitted Wine menu helper

Linux detects the two optional Wayland registry globals for window icons
and clipboard control without binding them. Missing globals are not
fatal; the host compositor controls their availability. X11 remains an
explicit fallback, never an automatic switch. Raw runtime output remains
available, while the diagnostic summary distinguishes these two known
notices from actual errors.

Some managed standard-layout Wine distributions omit winemenubuilder
while retaining its default RunServices entry in the upstream wine.inf.
Once the private wineserver is idle, the manager may remove only that
exact stale default from the stopped prefix if both the runner and prefix
lack the executable. It does not replace executables or other user
registry values. The first wineboot can still report the absent helper;
Wine Cellar provides separate program discovery and desktop integration.

[Node.js documents the distinct file and socket/pipe stdout stream types](https://nodejs.org/api/process.html#processstdout).
If a Windows application fails specifically in Node/Electron stdout
initialization with `open EBADF`, an opt-in comparison is available:
select the absolute path to `diagnose-file-stdio.sh` as that application's
launch wrapper and leave the argument list empty. After stopping and
relaunching the application, the wrapper passes the original Wine command
and arguments unchanged, but redirects stdout/stderr to separate private
regular files inside the Wine prefix. The manager logs the output
directory. Remove the wrapper after comparison. This is diagnostic only;
it does not establish that pipes cause QQ's failure, and the files are not
live-streamed through the manager. Delete the temporary comparison
directory when no longer needed.
