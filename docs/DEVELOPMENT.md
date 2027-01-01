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
