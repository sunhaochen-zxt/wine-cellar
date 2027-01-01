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
