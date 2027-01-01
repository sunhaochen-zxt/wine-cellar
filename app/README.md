# Wine Cellar Flutter frontend

Start on Linux with Flutter 3.50.4 and Rust/Cargo (see the root README).
`flutter run -d linux` builds the local Rust child as part of CMake.
The UI depends on the typed `CellarClient` interface; `StdioCellarClient` is
the Linux transport and tests use a deterministic in-memory implementation.

This M0 preview can create and persist environment metadata and discover system
Wine executables. Prefix initialization, real Wine launch, component installation,
session process management and other host integrations are not implemented.
