# Development validation

M0 validates the management stack rather than Wine execution. Use the tests in
`core/tests` and `app/test` to exercise the real JSON-line entry point as well
as provider and UI fixtures.

Local Linux x86-64 validation (Flutter 3.50.4, Dart 3.14.4, Rust 1.101.0):

- Rust: 5 tests, including actual child-process IPC, malformed request/version
  handling, runtime discovery without execution, duplicate/invalid names,
  persistence across restart, unknown schema rejection and concurrent writers,
  plus independently injected mock providers.
- Flutter: 3 tests, including actual Rust subprocess transport, and two widget
  tests covering environment creation/validation and host capability views.
- Static analysis, Rust Clippy, formatting and Linux release build passed.
  The bundle contains the Flutter executable and Rust core; the bundled core
  also responded to hello/list requests.
- Native window smoke testing was attempted but the local isolated environment
  could not create X11 listening sockets. CI includes a separate Xvfb smoke
  test for the installed bundle; do not consider the native window verified
  until that check succeeds.

No real Wine prefix, Windows executable, Wayland display connection, Wine
process handling, GPU performance, Android or macOS behavior is verified by M0.

## M1 Linux launch and supervision

Local validation (same Flutter/Rust versions as M0):

- Rust: 9 tests passed, including the actual child-process protocol and
  controlled runner tests covering prefix creation/reuse, literal argument
  vectors, exit codes, bounded sequence logs, prefix exclusivity across
  separate manager processes, scoped graceful/force stop, rejected paths,
  and Wayland-first/X11 display selection.
- Flutter: 5 tests passed (three widget tests, two real Rust IPC tests);
  static analysis and Linux release build passed. The launch UI and logs
  are functional, with fixtures used for UI tests rather than real Wine.
- GitHub Actions is manual-only from commit 903c425; no remote M1 build was
  triggered. The earlier M0 CI run #1 passed its native window/IPC smoke test.

### Actual Wine test

On 2027-01-01, a local offline QEMU x86-64 Debian 13 guest (4 virtual CPUs,
3 GiB RAM, kernel 6.12.117, software Xvfb display) ran distribution Wine
10.0 with both 64-bit and 32-bit packages. The first extraction-only
attempt failed in both Wine Cellar and direct wineboot because Debian's
package post-install hook had not staged zlib1.dll. After reproducing
the package's normal DLL staging in the disposable guest, the test passed.

The locally built Rust release core was invoked through the
`examples/linux_wine_smoke.rs` stdio test driver; Windows fixture
`tests/fixtures/wine_window.c` was compiled with MinGW-w64 into a real PE32+
x86-64 EXE. Results:

- First Wine prefix boot: wineboot exit 0.
- Launch opened a real Windows program window and printed
  `CELLAR_WINE_WINDOW_OK argv=literal argument` and
  `CELLAR_WINE_EXIT_OK`. Wine returned the expected code 7;
  wineserver wait returned 0.
- Re-launch in the same prefix: independent X11 window tree inspection
  confirmed the fixture window. Explicit prefix-scoped force stop returned
  session state exited, child exit 1 and zero tracked child processes.
- Test driver `REAL_WINE_SMOKE_PASS`, guest exit 0.

Reproduce on a desktop Linux system with installed matching Wine/wineserver,
MinGW-w64, and Xvfb/xwininfo (or a working X11 session):

```sh
cd core
cargo build --release --locked --examples --bin wine-cellar-core
x86_64-w64-mingw32-gcc -O2 tests/fixtures/wine_window.c -luser32 -o /tmp/cellar-smoke.exe
xvfb-run -a target/release/examples/linux_wine_smoke \
  "$PWD/target/release/wine-cellar-core" /tmp/cellar-smoke.exe "$(mktemp -d)"
```

The real run verifies X11 window creation and forced prefix shutdown;
the graceful stop path is tested with the controlled runner fixture.
Native Wayland rendering, Android, macOS, GPU acceleration, Proton/DXVK,
full Windows process enumeration and reconnect after manager restart
remain unverified or not implemented.

## M1 application shortcuts, process metrics, live reconnect

Local verification: 12 Rust tests and 6 Flutter tests, rustfmt, Clippy,
Dart formatting/static analysis and Linux release build passed. The optional
MinGW-w64 probe was compiled into a PE32+ Windows x86-64 executable and
bundled beside the Rust executable. CI remains manual-only; no hosted build
was triggered.

Two actual offline QEMU Debian 13/Wine 10/Xvfb runs used
`core/examples/linux_reconnect_smoke.rs` and a real MinGW-built EXE fixture.
The second run used the final core release binary and the existing initialized
prefix after a guest restart:

- Saved application shortcut started the actual Windows window.
- Confirmed Linux PID, process start identity, CPU time and RSS.
- Closed the first management bridge and reconnected through a new bridge
  while the EXE was still running; same live session ID and captured log
  retained, and private socket permissions 0700/0600 were verified.
- Prefix-local Win32 snapshot returned 11 processes in the first run and
  10 in the reuse run, including sample.exe with CPU time and working-set
  RAM; system process rows were marked protected.
- Incorrect creation identity was rejected, with the target still present.
  Correct PID+creation identity terminated only sample.exe through a
  Win32 handle. Session exited and no tracked host child remained.
- Removed the application shortcut without deleting the EXE.
- Both drivers printed `REAL_RECONNECT_PROCESS_SMOKE_PASS`; guest exit 0.
- Controlled local test also verifies that a pre-existing unmanaged prefix
  is refused without issuing a shutdown command.

To reproduce, build the core, test EXE and process helper, then run the
example with a live display and a fresh absolute test data directory:

```sh
cd core
cargo build --release --locked --examples --bin wine-cellar-core
x86_64-w64-mingw32-gcc -O2 -municode helpers/windows/winprobe.c -lpsapi \
  -o target/release/wine-cellar-winprobe.exe
x86_64-w64-mingw32-gcc -O2 tests/fixtures/wine_window.c -luser32 -o /tmp/cellar-smoke.exe
xvfb-run -a target/release/examples/linux_reconnect_smoke \
  "$PWD/target/release/wine-cellar-core" /tmp/cellar-smoke.exe "$(mktemp -d)"
```

CPU time/RAM are not a CPU load percentage or whole-prefix aggregate.
Actual testing was Linux x86-64 Wine 10 with X11; native Wayland, graphics
acceleration, Android, macOS and post-crash session adoption are not verified.

A third local guest run used the **exact installed Flutter release bundle**
(including its own Rust executable and compiled PE32+ helper). With Xvfb,
the real Linux Flutter window appeared and the app opened its private control
socket and catalog (`NATIVE_FLUTTER_DAEMON_READY`). The test then reused the
initialized prefix with the bundled core and helper; the real process probe,
live reconnect and identity-checked termination all passed again
(`REAL_RECONNECT_PROCESS_SMOKE_PASS`, guest exit 0). This verifies the
native desktop entry point and packaged backend, not native Wayland rendering.


## Native Wayland and M3 verified component staging

Native Wayland test: local offline QEMU Debian 13 guest, Wine 10.0 and Weston
14.0.2 headless compositor (Pixman, kiosk shell). The guest did not set DISPLAY
or start XWayland. `linux_wayland_smoke` used the real core and compiled
Windows PE32+ fixture, confirmed Wayland available/X11 unavailable, captured
the application-window marker and successfully stopped the session.
Independent Weston server protocol trace:
`xdg_toplevel#18.set_title("Wine Cellar EXE smoke")`.
`REAL_NATIVE_WAYLAND_SMOKE_PASS`, guest exit 0. This is native Wayland
protocol/window validation, not real GPU, touch/gamepad or audio validation.

M3 local tests: 17 Rust tests (five added component suites covering tar/gzip/xz,
internal hardlinks/symlinks, version immutability, dependency/conflict checks,
wrong checksums/size, invalid URLs/targets, traversal/absolute paths/special
files, extended metadata, cancellation and absence of partial publication);
seven Flutter tests including catalog import and offline-install UI flow;
Rust/Flutter static analysis and Linux release build passed.

Official [DXVK 3.1 release asset](https://github.com/doitsujin/dxvk/releases/expanded_assets/v3.1)
was independently downloaded, byte length 18,056,721, SHA-256
`30f9cc326874be344285582275446968cfa4c069db31ce56df312d6644179154`
matching the upstream release page. The actual component installer fetched
the official HTTPS URL and independently installed the pre-downloaded local
archive into separate stores. Both paths emitted
`COMPONENT_INSTALL_SMOKE_PASS`; all ten x32/x64 DLLs were byte-identical
between the stores (45,703,308 unpacked bytes). No DLL was copied into a
prefix or executed. The initial direct network-client experiment failed to
connect in this cloud environment; Linux uses an isolated curl transfer
adapter and verifies bytes in the Rust core.

Reproduce using the compiled core, local data root and repository manifest:

```sh
cd core
cargo build --release --locked --examples --bin wine-cellar-core
target/release/examples/component_install_smoke   "$PWD/target/release/wine-cellar-core"   "$PWD/../catalog/dxvk-3.1-linux-x86_64.json" "$(mktemp -d)"
```

Append an absolute local DXVK archive path to the example for offline install.
No hosted CI has been triggered.


## M3 DXVK version selection / activation / rollback

Local verification: 21 Rust tests and eight Flutter tests; format,
Clippy, Flutter analyze and Linux release build passed. Additional tests
exercise PE machine checking, legacy verified re-indexing, modified component
detection, separate prefix isolation, version switching, failed transaction
rollback, externally modified DLL preservation and simulated interrupted
transaction recovery.

A real offline QEMU Debian 13 / Wine 10.0 / Weston Wayland guest reused the
initialized test prefix and Mesa 25.0.7 Lavapipe software Vulkan driver.
Two original upstream release archives were verified (see catalog manifests):
[DXVK 2.7.1](https://github.com/doitsujin/dxvk/releases/expanded_assets/v2.7.1)
(10,310,666 bytes; upstream SHA-256
`d85ce7c79f57ecd765aaa1b9e7007cb875e6fde9f6d331df799bce73d513ce87`)
and DXVK 3.1. The test compiled a real x86-64 Windows D3D9 probe from
`core/tests/fixtures/d3d9_probe.c` and ran
`core/examples/linux_dxvk_switch_smoke.rs` over the production management IPC.

1. Set exact DXVK 2.7.1 lock, launched the EXE: Wine loader logged native
   d3d9.dll; DXVK emitted its version 2.7.1; Direct3DCreate9 returned one adapter.
2. Selected 3.1 in the same stopped prefix, launched again: native d3d9.dll,
   DXVK version 3.1, one adapter. All selected ten DLL hashes matched the
   installed per-DLL integrity index, and version fingerprints differed.
3. Cleared the lock and launched again: Wine loader logged builtin d3d9.dll;
   Direct3DCreate9 returned one adapter. The ten original file byte hashes,
   ordinary modes, symbolic-link targets or missing-file state were restored
   to their pre-activation values.
4. All three fixture invocations returned the expected exit code 7;
   `REAL_DXVK_SWITCH_ROLLBACK_PASS`; guest exit 0.

This proves actual native library loading, API initialization with a software
Vulkan adapter and exact tested file restoration, not rendered-game
performance or physical GPU/driver compatibility. No hosted workflows ran.

## M3 managed Wine runner versions

Both stable WoW64 artifacts were fetched from their upstream
[Kron4ek Wine 10.0 release](https://github.com/Kron4ek/Wine-Builds/releases/tag/10.0)
and [Wine 11.0 release](https://github.com/Kron4ek/Wine-Builds/releases/tag/11.0).
Their exact byte lengths (65,074,156 and 73,144,724) and upstream SHA-256
digests match the shipped manifests. The production component installer
installed both offline archives into independent immutable version paths
(`COMPONENT_INSTALL_SMOKE_PASS` twice). This also tested the real GNU long
pathname entry contained in both archives. The actual loaders and matching
wineservers printed Wine 10.0 and Wine 11.0, with successful exit status.

In an offline local QEMU x86-64 Debian 13 guest (Linux 6.12.117, Xvfb),
`linux_managed_runner_smoke` used the real session IPC and two independently
initialized Wine prefixes. Each exact installed runner executed both its real
x86-64 and i386 Windows `cmd.exe /c echo` fixture. All four sessions logged the
expected marker and exited 0. Both cross-version launch attempts returned
`runner_locked`, left the existing registry bytes unchanged, and both prefix
bindings survived restarting the core. Result:
`REAL_MANAGED_WINE_RUNNERS_PASS`, `MANAGED_GUEST_EXIT=0`.
The cloud host command sandbox itself denied Wine's Unix socket creation
(`Operation not permitted`), so the actual Windows execution was performed
in the isolated guest, not on the unrestricted host.

The full guest run used the feature build before final small refinements to
system-only discovery, read-only binding reporting, GNU metadata length
checking, and the early rejection of a mismatched runner. The final core
passed 25 Rust regression tests, Clippy, and release compilation; a separate
direct IPC regression against both previously bound environments verified
the final early rejection and that DXVK selection preserves the reported
runner binding. Nine Flutter tests passed, including the pinned-runner UI
and the real stdio client; Dart analysis had no issues, and the Linux release
bundle compiled with its optional PE32+ process probe. The bundled core is
byte-identical to the independently built final release core (SHA-256
`cd9881105ac10fe8164b22e5a6587d812b6e97127088f083a77ec87180327bf9`).
No GitHub Actions workflows were triggered.

To reproduce after installing the two pinned archives into a fresh data root:

```sh
cd core
cargo build --release --locked --examples --bin wine-cellar-core
DATA="$(mktemp -d)"
target/release/examples/component_install_smoke "$PWD/target/release/wine-cellar-core" "$PWD/../catalog/wine-10.0-linux-x86_64-wow64.json" "$DATA" /absolute/wine-10.0-amd64-wow64.tar.xz
target/release/examples/component_install_smoke "$PWD/target/release/wine-cellar-core" "$PWD/../catalog/wine-11.0-linux-x86_64-wow64.json" "$DATA" /absolute/wine-11.0-amd64-wow64.tar.xz
target/release/examples/linux_managed_runner_smoke "$PWD/target/release/wine-cellar-core" "$DATA"
```

Run on a Linux desktop or an isolated Linux guest with a working Wine host
library/display environment. This is real 32/64-bit console application and
prefix lifecycle testing, not a managed-runner graphical-game, physical GPU,
Android or macOS compatibility test.

## M4 stopped-prefix snapshot and restore

Local regression validation: 28 Rust tests and 10 Flutter tests passed,
including actual stdio IPC, confirmed UI restoration, preservation of
regular-file contents/mode/internal hardlinks/user attributes and external
symbolic-link targets, DXVK state capture, retained recovery directories,
verified pending recovery across restart, rejecting corrupt snapshots and
incompatible runner/graphics settings, cancellation, special files,
interrupted sessions and active managed or foreign wineservers. Rust Clippy,
Dart analysis and the native Linux release build passed. The bundled core
was byte-identical to the independently built production core, SHA-256:
`54efbab841b9130664457c8b777d9071fd532d2be541b046a3673ba7b7f90d02`.

Real validation used an isolated Debian 13 x86-64 QEMU guest with Xvfb and
previously initialized managed Wine 10.0 and 11.0 WoW64 prefixes. The initial
feature build captured the Wine 10.0 prefix (561,371,612 unique regular-file
bytes, 1,863 objects), modified test data, restored the snapshot, compared
the original registry bytes and confirmed the newer data remained in the
recovery snapshot. Actual Wine cmd.exe read the restored file, printed
`BEFORE_SNAPSHOT` and exited 0: `REAL_MANAGED_WINE_SNAPSHOT_RESTORE_PASS`,
guest exit 0.

The final core added owned-group metadata, supported extended attribute/ACL
capture, data syncing before exchange and staged binding verification.
Wine 11.0 successfully captured 563,522,966 bytes and 1,976 objects,
including a test user extended attribute. Insufficient space in the guest
caused restore to report `No space left on device (os error 28)` during
copying, before publication or directory exchange. After reboot and
expanding the isolated disk, `--resume` verified the original registry,
newer file data, newly created file and newer attribute remained intact:
`FAILED_RESTORE_ORIGINAL_DATA_INTACT`. The resumed restore completed copy
and snapshot verification and reached the original-data check. The cloud
test computer was subsequently reset before the final result could be
retrieved; the full final Wine 11.0 restore/launch result is not claimed.
The final core's successful restoration, xattr preservation and retained
recovery are independently covered by the passing local IPC regression.
No hosted workflows were triggered.

To repeat in an isolated Linux guest with both managed runners installed and
a previously initialized prefix from `linux_managed_runner_smoke`:

```sh
cd core
cargo build --release --locked --examples --bin wine-cellar-core
target/release/examples/linux_snapshot_smoke "$PWD/target/release/wine-cellar-core" /absolute/test-data-dir "Managed runner smoke 0"
```

Only in an isolated smoke fixture where snapshot creation succeeded but an
attempted restore failed before the exchange, supply `--resume` to verify the
modified test data are intact and retry restore. Allow free space for two
additional full copies (snapshot and staged restoration). This validates
local prefix data and lifecycle, not portable exports or automatic Wine
version migration.

## Managed Wine migration and version rollback

Local regression: 31 Rust tests and 11 Flutter tests pass, including the new
staged migration/rollback fixture, failure injected after writing the copy,
missing target/sandbox, retained external mapping links, rejection of a real
file replacing a mapping, and explicit UI confirmation. Managed shortcuts
follow the current runner binding after a migration or cross-version restore;
the normal session binding guard still rejects an inconsistent direct launch.
Rust Clippy, Dart analysis and native Linux release passed. The independently
compiled final core and the bundled core have identical SHA-256:
`b4033fd37f25f3cbe435301f2bcb8707d5a896b10eb6b4b6b98473dfa74590a7`.

Real testing uses the exact pinned Wine 10.0 and 11.0 WoW64 artifacts from
the catalog, reinstalled in the local Debian 13 x86-64 QEMU guest. The guest
runs Cellar and Wine as a non-root test user. An unprivileged bubblewrap
user/PID/network namespace smoke passed (`BWRAP_NAMESPACE_TEST_PASS`),
and actual Wine 10.0 initialized a fresh prefix, printed
`INITIAL_WINE_OK` and exited 0. The migration example creates a saved
shortcut, a prefix-local data marker and an external drive mapping before
requesting migration.

The verified-copy bubblewrap migration to Wine 11.0 passed both internal 64-
and 32-bit console probes, then atomically switched the live binding. The
pre-migration recovery snapshot retained 561,371,716 bytes and the exact old
registry. The original external drive mapping and external file remained
unchanged. A normal launch of the already saved shortcut used the new
Wine 11.0 runtime ID, printed the preserved `ORIGINAL_VERSION_DATA` and
exited 0. After modifying that file in the new prefix, restoring the
pre-migration snapshot switched the binding back to Wine 10.0, restored
the original registry and data, and preserved the newer file in a separate
563,639,643-byte recovery copy. The same saved shortcut then ran through
Wine 10.0, printed the original data and exited 0.

`REAL_MANAGED_WINE_MIGRATION_ROLLBACK_PASS`, `MIGRATION_GUEST_EXIT=0`.
The guest ran the feature build before the final Clippy-only rewrite of an
output-draining loop (guest core SHA-256
`0a7642c2d745b31a70050638e073fffc45f89eaca13971aba490c3bb9c4296da`).
The final core passed the regression suite and release build noted above.
No GitHub Actions ran. This is real upgrade and snapshot rollback testing,
not a claim that arbitrary application compatibility or reverse in-place
Wine updates are guaranteed.

To reproduce in a disposable Linux guest with both installed managed runners,
bubblewrap and working host Wine dependencies:

```sh
cd core
cargo build --release --locked --examples --bin wine-cellar-core
target/release/examples/linux_migration_smoke "$PWD/target/release/wine-cellar-core" /absolute/fresh-test-data
```

Install the two managed Wine runner archives into that fresh test data
directory with `component_install_smoke` before using the migration smoke.

## VKD3D-Proton and lightweight runner changes

The Linux core and Flutter UI expose direct runner switching as the ordinary
operation and retain snapshot-based migration as an explicit alternative.
DXVK and VKD3D-Proton are two independent DLL activation layers; no full
prefix snapshot is created during ordinary switching. The tests cover
combined DXGI selection, independent layer rollback, pinned zstd archive and
PE-machine integrity checks, and direct binding changes with no snapshot.
35 Rust tests, 13 Flutter tests, Clippy, Dart analysis and a native Linux
release build passed. The final standalone and bundled core SHA-256 match:
`4a7bb43aa327eeb3cff7484ff8f358529e1d1e2bb3101a2f00fb3674d34fc171`.

The real fixture `linux_vkd3d_smoke` reuses the disposable managed migration
guest (Wine 10.0 and 11.0 installed). It checks that selecting Wine 11.0
does not alter the registry or create a snapshot; the next saved shortcut
invokes the new Wine's in-place update successfully and prints
`ORIGINAL_VERSION_DATA` (exit 0). The guest then installs the official
pinned DXVK 3.1 and VKD3D-Proton 3.0.1 and 3.2 packages. Under the Debian
13 x86-64 QEMU guest, Xvfb and Mesa lavapipe software Vulkan, each version
loads both native d3d12.dll and d3d12core.dll and successfully calls
D3D12CreateDevice (HRESULT 0, `D3D12_DEVICE_OK`). The probe compares the
four selected VKD3D DLLs and all ten DXVK DLLs against the staged hashes.
Disabling VKD3D restores its original files while leaving DXVK active;
disabling DXVK then restores its originals. Both subsequent saved
shortcut runs exit 0 and retain the data marker. Switching directly back
to Wine 10.0 invokes its own wineboot update successfully, the same saved
shortcut still prints the original data and exits 0, and the snapshot list
remains unchanged across the entire sequence.
`REAL_VKD3D_AND_DIRECT_RUNNER_SWITCH_PASS`, `MIGRATION_GUEST_EXIT=0`.
This validates device
creation, not rendering throughput, a game, physical GPU, or Android.
The guest core differs from the final standalone core only by the updated
runner mismatch diagnostic (guest SHA-256
`1c8910b0ed92a45ffc6f1f912d50249b125c68ecc49f16902fb329a372ef179a`).
No hosted workflows were triggered.

To repeat, install both Wine runners and run the preceding migration smoke
in a disposable test data directory. Compile the Windows PE fixture with
a suitable MinGW-w64 compiler and run:

```sh
cd core
cargo build --release --locked --example linux_vkd3d_smoke --bin wine-cellar-core
x86_64-w64-mingw32-gcc -O2 tests/fixtures/d3d12_probe.c -o /absolute/d3d12_probe.exe
target/release/examples/linux_vkd3d_smoke "$PWD/target/release/wine-cellar-core" /absolute/d3d12_probe.exe /absolute/test-data \
  ../catalog/dxvk-3.1-linux-x86_64.json /absolute/dxvk-3.1.tar.gz \
  ../catalog/vkd3d-proton-3.0.1-linux-x86_64.json /absolute/vkd3d-proton-3.0.1.tar.zst \
  ../catalog/vkd3d-proton-3.2-linux-x86_64.json /absolute/vkd3d-proton-3.2.tar.zst
```

## Concurrent Wine sessions, advanced settings and native tools

Linux now coordinates a single prefix lease across compatible launchers,
rather than acquiring a separate exclusive lease for every application's
lifetime. Concurrent launchers have independent output and exit status;
the coordinator prepares the prefix once, retains the lock while detached
Wine activity drains, and refuses conflicting shared runner/graphics/sync
settings or operations from another manager. Environment stop is explicit
and prefix-wide; individual Windows processes use the existing identity-
checked probe.

Local regression passed **40 Rust tests and 16 Flutter tests** (56 total),
all-target Clippy, Dart analysis and a native Linux release. Coverage
includes concurrent first launch, independent short and long launchers,
new launch during detached-server drain, snapshot and other manager
exclusion, shared synchronization mismatch, backward-compatible settings
serialization, typed launcher environment/cwd/DLL/GPU flags, protected
graphics overrides, seven native tool request variants and UI dialogs.
Independent and bundled release core SHA-256:
`465e3f91c1fa1b88c9c6cb0409240ebb22e73c9710ea935405ab3d41fe1ddc3d`.

Real local testing used a disposable Debian 13 x86-64 QEMU guest
(Linux 6.12, Xvfb), with the pinned Wine 10.0 WoW64 archive verified and
installed via the real component protocol. A fresh managed prefix launched
two long-running PE64 processes and one short PE64 process concurrently.
The short process exited 0 and printed its per-program environment
override and `Z:\home\cellar\run-dir` working directory while both long
processes were still running. A synchronization change was saved but a
new launch with conflicting server mode was refused. The probe identified
both long-running Windows executables and terminated one by PID and
creation time; its launcher exited while the other remained running.
Explicit force-stop then shut down the remaining prefix.
`REAL_MULTI_SESSION_SETTINGS_TERMINATION_PASS`.

The same prefix launched the actual Winecfg and Wineconsole/cmd.exe
tools. Each was observed in the live Windows process enumeration and
the explicit environment force-stop completed with wineserver wait exit
0. `REAL_NATIVE_TOOLS_PASS`, `MULTI_SESSION_GUEST_EXIT=0`.
The guest logged virtual-disk I/O errors during powerdown, after all
assertions and the guest exit marker; these tests are not a storage
durability certification. Other native utility requests were exercised
with controlled runner IPC fixtures, not full GUI interactions; real
GPU offload, NTSync/ESync/FSync performance and additional Wine builds
remain to be validated. No GitHub Actions ran.

To repeat, install the pinned Wine 10.0 runner into a disposable data
directory, put the built Win32 probe next to the release core, and compile
the project-owned PE fixture:

```sh
cd core
cargo build --release --locked --examples --bin wine-cellar-core
x86_64-w64-mingw32-gcc -O2 tests/fixtures/multi_launch.c -o /absolute/pe/cellar-hold-a.exe
cp /absolute/pe/cellar-hold-a.exe /absolute/pe/cellar-hold-b.exe
cp /absolute/pe/cellar-hold-a.exe /absolute/pe/cellar-quick.exe
mkdir -p /absolute/run-dir
target/release/examples/linux_multi_session_smoke "$PWD/target/release/wine-cellar-core" /absolute/test-data /absolute/pe /absolute/run-dir
target/release/examples/linux_native_tools_smoke "$PWD/target/release/wine-cellar-core" /absolute/test-data "Multi-session smoke" <managed-wine-10-runtime-id>
```

The last command expects a disposable prefix and a functioning X11 display.
Both examples explicitly stop fixture programs; do not point them at a
prefix that contains running personal applications.

## Portable environment backup and explicit component removal

The export/import and reference-aware component-removal changes passed
**45 Rust tests and 18 Flutter tests** (63 total), all-target Clippy,
Dart analysis and the native Linux release. The independently compiled
and bundled core SHA-256 match:
`db73e6ca095ce19c753e763baf5d57afa9a0ed24346a723020f3b461e1e04bf4`.
The portable IPC fixture tests independent target roots, original file
bytes/modes/mtime, user xattrs, regular-file hardlinks, internal path and
shortcut rebasing, retaining external mapping text without copying external
data, new-directory publication, checksum failure and path traversal.
Removal fixtures validate unique inode logical and allocated byte counts,
retention of catalog/archives/external targets, reinstallation, protection
of live/applied/journal/snapshot/runner/dependency references and exclusion
across independently running managers. No automatic removal or full
snapshot is performed.

The actual Debian 13 QEMU managed Wine 10.0 prefix from the multi-session
smoke was exported (561,370,001 unique file bytes verified against the
source) and imported as a new environment. The archive retained the
recorded runner binding and application shortcut; its external working
directory was reset with a warning, and external symlink mappings were
retained as text. The imported shortcut actually ran through Wine, printed
`PORTABLE_WINE_DATA` and exited 0. Both prefixes contained the exact marker
and neither acquired a new snapshot: `REAL_PORTABLE_WINE_ROUNDTRIP_PASS`.

The real pinned DXVK 3.1 archive was also installed and measured via the
component protocol. Attempting removal of the bound Wine runner was
rejected; unused DXVK removal succeeded, preserved catalog metadata, and
returned 45,705,514 logical bytes / 45,772,800 allocated bytes (17 unique
objects), with no cleanup warning. Original and imported data remained
unchanged: `REAL_COMPONENT_REMOVAL_PASS`, `MULTI_SESSION_GUEST_EXIT=0`.
As in the preceding guest run, virtual disk read errors occurred only
during powerdown after successful assertions. This scope does not certify
arbitrary applications' opaque registry or external path portability;
review the explicit import warnings. No GitHub Actions ran.

Repeat in an isolated Linux fixture by first running the multi-session
smoke (initialized environment named "Multi-session smoke"), installing
the catalog-pinned DXVK 3.1, then:

```sh
cd core
cargo build --release --locked --example linux_portable_remove_smoke --bin wine-cellar-core
target/release/examples/linux_portable_remove_smoke "$PWD/target/release/wine-cellar-core" /absolute/test-data /absolute/new-backup.cellar
```

The test intentionally writes a marker, adds a shortcut, imports a new
environment and removes the unused DXVK package from the disposable
test catalog only. Do not run it on a personal prefix.
## Generic relocatable runner catalog

In addition to Kron4ek Wine 10.0/11.0 WoW64, the Linux built-in catalog
pins two official bottlesdevs/wine x86-64 releases (Caffe: new WoW64;
Soda: multilib with both 64-bit and 32-bit Unix libraries):

| Release | Official archive SHA-256 | Bytes |
|---|---|---:|
| [Caffe 10.0](https://github.com/bottlesdevs/wine/releases/tag/caffe-10.0) | `cfe9642fc4dbfbbdfa2b0efc393fb1d23d916aad1535c104fdf43bd956ad6636` | 64194468 |
| [Soda 11.0-10](https://github.com/bottlesdevs/wine/releases/tag/soda-11.0-10) | `14633fabd180d308d2c1ebcb84a16f36d0484dded5809c64f8a7c93e654d7296` | 174028776 |

Both publisher-pinned local archives were staged through the real IPC
installer in a disposable data root on Linux x86-64, their tree integrity
indexes verified, listed together with distinct managed IDs, and the
production resolver ran bounded `--version` checks successfully on both
matching Wine and wineserver binaries:
`GENERIC_RUNNER_STAGE_SMOKE_PASS`. This is archive/layout/loader validation;
it does not claim prefix initialization, actual program compatibility,
graphics throughput or physical GPU testing. No GitHub Actions ran.

To repeat with the exact release archives in a local directory:

```sh
cd core
cargo build --release --locked --example linux_generic_runner_stage_smoke --bin wine-cellar-core
target/release/examples/linux_generic_runner_stage_smoke \
  "$PWD/target/release/wine-cellar-core" /absolute/fresh-test-data /absolute/archive-dir
```

The generic ABI profile is independent of branding and existing callers
can import other compatible pinned manifests. An explicit fixture confirms
that declaring `glibc-wow64` cannot make a 64-bit-only layout acceptable.
The inspected Vaniglia 10.19 x86-64 package has only the x86-64 Windows
DLL tree, not i386-windows, so is not offered under this WoW64 profile.
A separate Wine64-only profile would need explicit executable architecture,
prefix-switch and graphics compatibility rules. Proton/Steam-specific
startup adapters are intentionally outside this generic Wine integration.

Kron4ek's 11.0 Staging variants were also verified against the official
release asset digests and exact downloaded byte sizes:

| Release | Official archive SHA-256 | Bytes |
|---|---|---:|
| [Wine 11.0 Staging](https://github.com/Kron4ek/Wine-Builds/releases/tag/11.0) | `e6538a417dd2e7f738ad77addf74bfd9e45c9d970653674f93bde2df29055f2f` | 74975524 |
| [Wine 11.0 Staging-TKG](https://github.com/Kron4ek/Wine-Builds/releases/tag/11.0) | `4cd7d6a7bd9aa1352ac1b16bed6ada696aee253beab2bde428b1944512fd9212` | 75000500 |

Both exact local archives passed real IPC staging, separate managed
runtime discovery and the production full-tree reverify plus bounded
Wine/wineserver version probes (`GENERIC_RUNNER_STAGE_SMOKE_PASS`).
The two component IDs differ from each other and from vanilla Wine 11.0;
no Proton, Steam, or brand-specific startup adapter is involved. This
staging validation alone does not prove actual application behavior.

A separate Debian 13 x86-64 QEMU boot ran actual PE32 and PE32+
cmd.exe processes using Caffe, Staging and Staging-TKG, each exiting 0.
Soda's first launch without 32-bit glibc failed because its i386 Unix
loader was unavailable. Its catalog entry now uses the generic
`glibc-multilib` profile, which checks for a working i386 ELF loader
and reports missing host prerequisites instead of claiming it is ready.
With Debian's authenticated i386 glibc runtime present, Soda also
initialized a fresh prefix and executed the 64-bit and 32-bit cmd.exe
probes with exit 0. Both ABI profiles use the same Wine session launcher;
no runner brand-specific launch logic is required. Integration testing
also detected that the official Wine 10.0 WoW64 archive contains an
i386-unix library tree but no native 32-bit Wine launcher. Classification
now checks the actual executable ELF launcher architecture rather than
directory presence. The exact pinned Wine 10.0 release staged again
successfully; regression tests distinguish the library-only layout
from a true multilib launcher.

```sh
cd core
cargo build --release --locked --examples --bin wine-cellar-core
target/release/examples/linux_generic_runner_stage_smoke \
  "$PWD/target/release/wine-cellar-core" /absolute/fresh-test-data /absolute/archive-dir \
  kron4ek-wine-staging@11.0 kron4ek-wine-staging-tkg@11.0
```

Once installed on a host where Wine can actually run, the generic
PE32/PE32+ execution smoke also accepts two distinct runtime IDs or display
names; use a disposable data directory:

```sh
target/release/examples/linux_managed_runner_smoke \
  "$PWD/target/release/wine-cellar-core" /absolute/fresh-test-data \
  "Wine 11.0 Staging (WoW64)" "Wine 11.0 Staging-TKG (WoW64)"
```

## Final integrated Linux regression and preview packaging

The integrated core passed 63 ordinary Rust tests, the explicit official
DXVK-NVAPI release-archive integrity test, and 24 Flutter tests (88 total).
Rust Clippy with warnings denied, Dart analysis and the native release
build passed. See [Linux compatibility](LINUX_COMPATIBILITY.md) for the
final binary's isolated Noble/Bookworm loader checks. The Debian 13 QEMU
release bundle opened a real mapped 1280x720 Wine Cellar window on Xvfb
and created its private daemon IPC socket. Headless software rendering is
not a measurement of desktop compositor or hardware GPU performance.

For the native Wine smoke examples, use a disposable data directory and
the pinned official Wine 10.0 WoW64, DXVK 3.1, and DXVK-NVAPI 0.9.3
archives from the catalog. Compile the small Windows fixtures with MinGW:

```sh
cd core
x86_64-w64-mingw32-gcc -O2 tests/fixtures/nvapi_load_probe.c -o /absolute/nvapi_load_probe.exe
x86_64-w64-mingw32-gcc -O2 tests/fixtures/recovery_hold.c -o /absolute/recovery_hold.exe
cargo build --locked --release --bin wine-cellar-core --example component_install_smoke --example linux_nvapi_smoke --example linux_real_recovery_smoke
target/release/examples/component_install_smoke "$PWD/target/release/wine-cellar-core" ../catalog/wine-10.0-linux-x86_64-wow64.json /absolute/disposable-data /absolute/wine-10.tar.xz
target/release/examples/linux_nvapi_smoke "$PWD/target/release/wine-cellar-core" /absolute/disposable-data /absolute/nvapi_load_probe.exe /absolute/dxvk-3.1.tar.gz /absolute/dxvk-nvapi-v0.9.3.tar.gz
target/release/examples/linux_real_recovery_smoke "$PWD/target/release/wine-cellar-core" /absolute/disposable-data /absolute/recovery_hold.exe
```

The actual Debian 13 Wine 10.0 smoke loaded the pinned native
`nvapi64.dll`, resolved the NVAPI query entry, also loaded NVOFAPI,
and exited 0 with DXVK 3.1 selected. All three NVAPI and ten DXVK DLL
hashes matched the official verified indexes. Disabling NVAPI restored
the exact previous files without disturbing DXVK; disabling DXVK then
restored its files as well. No full-prefix snapshot was created
(`REAL_NVAPI_NATIVE_LOAD_RESTORE_PASS`).

The recovery example intentionally terminates only its disposable test
supervisor. In the actual Wine 10.0 recovery test, the Windows fixture
continued running through supervisor termination. The new core restored
the interrupted session history and its earlier logs with no controllable
stale PIDs. Explicit recovery returned environment_busy while the
Windows program was alive. After the fixture exited voluntarily, the
manager verified the recorded server was idle, cleared the marker and
successfully ran a new cmd.exe in the same prefix, leaving the original
record interrupted (`REAL_WINE_CRASH_RECOVERY_PASS`). The complete
final QEMU run returned `FINAL_LINUX_GUEST_EXIT=0`.

Never run either example with a personal Wine prefix. Actual
NVIDIA features such as DLSS, Reflex, or hardware video support require
separate testing on a compatible physical GPU.

The offline preview packaging script was executed on the locally built
release: both the binary and companion source tar.gz SHA-256 checksums
matched, all extracted binary-file checksums matched, and the extracted
core was byte-identical to the standalone release core. No GitHub Actions
or release publication was performed.

## Linux management feature regression (2027-01-01)

The integrated four-feature build passed 70 ordinary Rust tests,
the separate official NVAPI archive test, and 30 Flutter tests (101 total).
Rust Clippy with warnings denied and Dart analysis passed. During
integration the expanded environment action toolbar and long preset
dropdowns caused narrow-view layout failures; actions were moved into a
wrapping row below the card header and selectors expanded. The complete
Flutter suite then passed without layout errors.

The native CLI and desktop registration were validated in an isolated
user-data directory, including a bundle path containing spaces and a
literal percent character. `desktop-file-validate` accepted the generated
entry; duplicate export refused to overwrite it, and explicit removal
deleted only that entry. Flutter tests verify that file-manager EXE/MSI
requests ask for the environment and then require a normal launch/install
confirmation. The real Debian 13 Wine 10.0 VM test used a CLI-launched
saved program while another manager client observed the same session in
the private daemon (`REAL_CLI_DAEMON_DESKTOP_PASS`).

The direct prefix configuration smoke set Windows 7, observed Windows
version 6.1 via the actual Windows `RtlGetVersion` API, then set Windows 10
and observed 10.0. A Windows executable read the exact marker on the
explicitly mapped D: drive, then removing the mapping preserved the source
directory and marker. A tiny original TrueType font was copied into the
prefix, found via actual Windows GDI enumeration, then removed; a new
Windows process no longer enumerated it. The source font was retained.
These results are on the tested managed Wine 10.0 runtime and do not
guarantee support for every font or renderer. The same real Wine
management smoke duplicated the initialized stopped prefix, verified a
new identity, rebased the saved program into the copied prefix, and
executed it via the CLI with exit 0. It removed the disposable duplicate
without changing the source. Config-only export/import produced a fresh
unbound profile without Windows files; the config-only profile was
then removed (`REAL_DUPLICATE_CONFIG_PASS`, `MANAGEMENT_GUEST_EXIT=0`).
Explicit foreign-prefix import was exercised separately against
disposable fixture data, not against a running third-party manager.

Repeat on a disposable Linux VM with an initialized managed Wine 10
prefix using the fixture in `core/tests/fixtures/prefix_config_probe.c`
and the original test font generator `generate_test_font.py` (fonttools).
Build `core/examples/linux_management_smoke.rs` in release mode. This test
explicitly modifies the designated disposable prefix and creates a duplicate
and a config-only environment; it must never be run against personal data.

The final program discovery run on the integrated binary also passed:
Wine itself produced the .lnk via COM; the scanner returned the exact
C: executable, argv, working directory and icon metadata without adding
or launching a saved shortcut. The final native manager window and its
CLI shared the same private daemon. The final guest returned exit 0.
The rebuilt relocatable Linux preview and corresponding tracked source
archive passed checksums, the CLI executable was present, and its help
command ran directly from the extracted package. No hosted workflow ran.

## Optional component catalog additions (2027-01-01)

Official published archive digests were checked against the downloaded
bytes. Each of these packages passed the real production component
installer with its exact pinned manifest, including graphics PE layout
and runner payload integrity checks:

| Component | SHA-256 | Bytes |
| --- | --- | ---: |
| [DXVK 3.2.1](https://github.com/doitsujin/dxvk/releases/expanded_assets/v3.2.1) | 18798917339c189a6b310f7f72a52fb85bbffc3b2c947b7934b5d271e522405c | 18671440 |
| [DXVK 3.1.1](https://github.com/doitsujin/dxvk/releases/expanded_assets/v3.1.1) | 40565b4a724aadc4433fa4e010b4b23916d9b1f1baeee64e17186db94f54e608 | 18041512 |
| [DXVK 2.6.2](https://github.com/doitsujin/dxvk/releases/expanded_assets/v2.6.2) | 17761876556afd55736cb895d184f5a1c55d43350f1b1e3b129f8d28706d7992 | 10107492 |
| [VKD3D-Proton 3.1](https://github.com/HansKristian-Work/vkd3d-proton/releases/expanded_assets/v3.1) | b85ea8219b71093a3924913dd7aae6172333dc0c069983ed510816d67f02120b | 5665978 |
| [Wine 11.23 WoW64](https://github.com/Kron4ek/Wine-Builds/releases/expanded_assets/11.23) | 9f5cda8a0f5f8ca0e08337fd133952ae49f0eddf9f63a6879ccec47cdfcc294d | 98499932 |

Wine 11.23 is a development version, labelled accordingly in the catalog.
Existing stable Wine and graphics selections do not change automatically.
The newer Soda experimental pre-releases and Wine 12 release candidates
are not silently added or made the default. DXVK and VKD3D still require
compatible Vulkan drivers; the older DXVK 2.6.2 does not meet the pinned
NVAPI minimum (2.7), and that stack combination remains rejected.

The catalog matrix subsequently ran in a Debian 13 x86-64 QEMU guest using
the already initialized disposable managed Wine 10 prefix. All three
DXVK versions loaded native D3D9 and enumerated one software Vulkan
adapter. VKD3D-Proton 3.1 loaded both native D3D12 modules and returned
HRESULT 0 from D3D12CreateDevice on software Vulkan. The ten DXVK and
four VKD3D DLL hashes were checked and the original graphics files
restored exactly; installed test versions were removed afterward.
A separate fresh-prefix test of Wine 11.23 (development WoW64) confirmed
matching Wine and wineserver version, actual PE32 and PE32+ command
execution, and both exit codes 0. The entire guest returned exit 0.
This is software/loader validation, not evidence of physical GPU
performance or compatibility with arbitrary games.

## Advanced launch, component management and frontend validation

The integrated round passed 83 ordinary Rust tests, the separate official
NVAPI archive test, and 38 Flutter tests (122 total). Clippy with warnings
denied, Dart analysis and the Linux release build passed. The Flutter
tests include a 500-pixel-wide viewport, component filter/search,
explicit upstream inspection, storage directory selection and concurrent
UI launch availability. A modest Material design refinement provides
consistent light/dark surfaces, icon badges, status labels, transfer
visibility and responsive action rows.

The real Wine 10.0 QEMU advanced-launch smoke explicitly selected
trusted local test hooks and a wrapper. Their original literal argument
(including shell metacharacters) was retained, with pre/wrapper/post
in order. The Windows process observed the typed DXVK_CONFIG limiter
record; this is not a measured frame-rate result. In the same live
prefix, one real program loaded native DXVK, VKD3D and NVAPI DLLs,
another explicitly bypassed them and used Wine builtin D3D9, D3D11,
DXGI and D3D12; the first program remained running and the shared
prefix DLL fingerprints did not change. After the first exited, another
program again loaded native graphics. Explicit deselection restored
the original files. The first test run had a Wine trace-text matcher
error (the real log says build_module Loaded rather than Loaded module);
correcting the test and explicitly recovering its disposable prefix
verified the intended behavior.

The optional Gamescope wrapper has real argv/control-flow fixture tests,
but no actual Gamescope compositor, GPU workload or measured frame
pacing in this environment. The native release manager opened a mapped
1280x720 window with CLI access to the same private daemon; an explicit
alternate library was prepared without changing the current library.

The optional official upstream query returned current release tags for
all five allowlisted projects in actual network testing. Independently,
the production HTTPS DXVK 3.2.1 transfer paused after retaining
1,290,240 committed bytes, survived the core restart and installed with
the exact pinned archive SHA-256. Controlled HTTP tests prove exact
validated Range/If-Range resumption and safe fallback; no claim is made
about network bytes saved by the remote server. See [component downloads](COMPONENT_DOWNLOADS.md).

The real stopped Wine 10 prefix contained 1,873 objects and 562,354,043
logical bytes in the manually requested base snapshot. After changing
one small marker file, the manually requested incremental snapshot
reused 562,354,037 logical bytes. The base was then explicitly deleted,
the current marker changed again, and the independent incremental
snapshot restored. The real Windows cmd.exe read the restored marker
and exited 0, and the disposable snapshot copies were explicitly
removed. The complete advanced and storage guest returned exit 0.
This is reused logical file data, not a claim that exactly that many
physical blocks were saved; staging may temporarily require a full copy.
Strict FICLONE correctly fails closed on the ext4 test filesystem, while
best-effort reflink falls back without changing source data.

The final Material frontend also passed all 38 Flutter tests and
static analysis. The native Linux release rendered the environment
page at 1280x720 in Debian 13's Xvfb session with disposable sample
environments; no user data or physical GPU was used. The UI retains
manual component changes and snapshots, and a running environment no
longer prevents a second application launch.

## Bottle detail, localization and integrated audit (2027-01-01)

The Bottle list was separated from its detailed management page without
changing stored environment IDs or the IPC schema; program discovery in the
detail view is scoped to the selected Bottle. A user-selected default runner
is persisted independently of managed-prefix binding. The new frontend
supports English and Simplified Chinese and a saved language override. The
484-entry Chinese catalog preserves numbered placeholders, typed argument
vectors, environment variable identifiers and original Wine logs. The
Cellar Han UI fallback covers 489 catalog/interface CJK glyphs and is
licensed separately under OFL 1.1.

Nine reproduced code-audit findings were fixed in the storage, snapshot,
runner discovery, shortcut binding, component integrity and compatibility,
and frontend polling paths. See [audit findings and test names](AUDIT.md).
The integrated Rust suite passed 92 ordinary tests plus one separately
executed pinned upstream NVAPI archive activation/restore test; the
Flutter suite passed all 46 tests, including real Rust IPC, locale switch,
preference persistence and stale session poll regression. Rust fmt,
Clippy all-targets with warnings denied, Dart analyzer and native Linux
release build completed successfully. The exact bundled core SHA-256 was
`21484e741c393cda5e2579d9f4f59c2e9f5fbd174adaeef58b62e845edc397bc`;
the AOT library SHA-256 was
`00f15795d859a7bfab584d90df29bb01d5078dfad472cc9fa6e2a9ba72e78539`.
These are separate from historical release artifacts documented above.

Isolated Ubuntu Noble loader closure and Debian Bookworm core IPC smoke
again passed on the new bundled binary. No Actions workflow was dispatched.

The audited native Linux release also opened a real Debian 13 QEMU/Xvfb
window with its bundled core and successful CLI enumeration of the
disposable Bottle library. At 1280x900 the Simplified Chinese list,
individual Bottle page and launch settings dialog rendered successfully
using the bundled CJK fallback; the previous test-only external CJK
fonts were removed before this run. The screenshots are actual release
window captures, not designs; see the two-language project README.
No physical GPU was used.

## Post-audit pre-release Wine and package regression

A separate offline Debian 13 x86-64 QEMU guest ran the **exact audited
release core**, SHA-256
`21484e741c393cda5e2579d9f4f59c2e9f5fbd174adaeef58b62e845edc397bc`.
The independently rebuilt standalone core matched the Flutter bundle
byte-for-byte. The initialized managed Wine 10 WoW64 prefix was disposable
test data only; Xvfb and software Vulkan served its displays. The guest
completed with exit 0. Results:

- Real concurrent native DXVK/VKD3D/NVAPI loading versus a second
  builtin-only launch, literal wrapper/pre/post command arguments,
  restoration of the original DLL files and a subsequent native launch
  passed again on the audited binary.
- `linux_audit_portable_smoke` exported a full **562,913,764-byte** portable
  archive from the stopped real Wine prefix while it had explicit
  host-command metadata. The live catalog (including the hooks and all
  shortcuts) was identical before and after export. The imported Bottle
  had a new identity, verified marker data and rebased shortcut, and did
  not retain the host commands. The restored real Windows cmd.exe printed
  its marker and exited 0, demonstrating that the intentionally failing
  source pre-hook could not affect the imported copy. Explicit cleanup
  removed only the new test Bottle, shortcut and backup, and restored
  the original test catalog settings.
- `linux_incremental_real_smoke` used an initialized prefix with 1,873
  objects and 562,354,043 logical bytes in its normal base snapshot.
  The explicit incremental snapshot reused 562,354,037 logical bytes.
  Deleting the base, changing the live marker, restoring the incremental
  snapshot independently and reading the original marker through actual
  Windows cmd.exe all passed. The terminal task was followed immediately
  by the next requested operation, including base deletion/restore; all
  completed successfully. Reused logical bytes are not a measurement of
  exact physical blocks saved. All disposable snapshots were removed.

Repeat these test entry points only in a **disposable** initialized
managed prefix with test-local components and a functioning display.
The new portable smoke requires the explicit
`WINE_CELLAR_DISPOSABLE_TEST=1` guard, named prefix, and a new output
archive path. It changes test metadata and creates/removes a restored
test Bottle; never point it at a real user's library. See the usage
strings in `core/examples/linux_audit_portable_smoke.rs`,
`linux_advanced_graphics_smoke.rs` and `linux_incremental_real_smoke.rs`.

The local Linux x86-64 preview archives were also built using
`scripts/package-linux.sh`. The new
`scripts/check-linux-package.py` verified the archive and full payload
SHA-256 manifests, source archive, font license, packaged CLI help and
core hello/create/list/restart through directly inherited stdio with
spaces in the application and disposable library paths. A deliberately
corrupted archive and a checksum-matching archive containing a traversal
member were rejected. This package-only checker does not require a
host Unix socket daemon or run Wine; native manager/daemon and actual
Wine validation were performed separately in the guest. The bundle is
a relocatable **development preview**, not a signed/published release.
No GitHub Actions work or physical GPU test was performed.
