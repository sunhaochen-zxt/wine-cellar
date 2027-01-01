# Wine Cellar Flutter frontend

Start on Linux with Flutter 3.50.4 and Rust/Cargo (see the root README).
`flutter run -d linux` builds the local Rust child as part of CMake.
The UI depends on the typed `CellarClient` interface; `StdioCellarClient` is
the Linux transport and tests use a deterministic in-memory implementation.

This M1 preview can create, initialize and launch environments using the system Wine provider, inspect owned commands and view logs. See the root README for runtime requirements and limitations. Component installation, full Windows process management and persistent reconnection are not implemented.
