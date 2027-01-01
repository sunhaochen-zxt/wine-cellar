# Wine Cellar Flutter frontend

Start on Linux with Flutter 3.50.4 and Rust/Cargo (see the root README).
`flutter run -d linux` builds the local Rust child as part of CMake.
The UI depends on the typed `CellarClient` interface; `StdioCellarClient` uses a short-lived local pipe bridge to the per-user Linux Unix-socket daemon, and tests use a deterministic in-memory implementation.

This M1 preview can create, initialize and launch environments using the system Wine provider, save application shortcuts, reconnect to live sessions, inspect host/Windows processes and view logs. The optional project-built Win32 probe is bundled when MinGW-w64 is installed. See the root README for runtime requirements and limitations.
