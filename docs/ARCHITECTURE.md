# Wine Cellar — architecture

**Status:** Linux x86-64 development preview. Implemented: Bottle management pages with English/Simplified Chinese localization; concurrent per-prefix Wine launch supervision; private daemon/reconnect and bounded persistent history with explicit idle recovery; environment and shortcut edits; typed native Wine tools; generic glibc WoW64/multilib runner profiles and local-only archives; transactional DXVK, VKD3D-Proton and DXVK-NVAPI selection; optional game-tool wrappers; stopped-prefix snapshots, portable backup/import, explicit deletion and reference-aware component removal; direct runner switch and optional isolated migration. See [protocol](PROTOCOL.md), [validation](DEVELOPMENT.md) and [Linux compatibility](LINUX_COMPATIBILITY.md). Linux is the first supported platform; Android native runtime/display/input/audio and macOS remain planned. The independent Linux PocketNT engine is an Alpha; see [its validation and boundaries](POCKETNT_ALPHA.md). Native NVIDIA GPU functionality and broad Windows application compatibility remain unverified.

## 1. Principles

Wine Cellar is a general-purpose manager for Windows application environments, not just a game launcher. Initial targets are Android (ARM64) and desktop Linux (x86-64/ARM64); keep the design open to macOS without claiming untested support.

- Flutter shares the adaptive desktop/mobile UI. The core and platform implementations are independent of that UI.
- Reuse existing open-source Wine runtimes, CPU translation and display technologies where practical rather than reimplementing them.
- Prefer Wayland on Linux and Android; X11/XWayland are optional compatibility paths. macOS can use its native Wine display driver.
- Runtime and display sessions are independent of the management interface. Flutter does not render game frames.
- No mandatory root, forced SELinux policy changes, or blanket host-filesystem access.
- GPL-3.0 for Wine Cellar; respect the license and source-distribution conditions of each third-party component.

## 2. Layers

~~~text
Flutter UI / optional CLI
         | typed async API + events
Rust shared core / session manager
         | platform-independent contracts
    +---------+---------+------------+
    | Android | Linux   | macOS      |
    | JNI/NDK | native  | (future)   |
    +---------+---------+------------+
     runtime / display / OS providers
~~~

Logical modules (not necessarily separate processes or repositories):

| Module | Responsibility |
| --- | --- |
| domain | Typed environment, application, component, task, session and process models |
| catalog | Component manifests, dependency metadata, validation and resolution (manual installation) |
| storage | Versioned metadata, installed component store, environments and snapshots |
| orchestration | Task coordination, session lifecycle, logging and cleanup |
| contracts | Small service interfaces, structured errors and capabilities |
| bridge | Flutter request/response API and state/event streams |
| platform_android / platform_linux | Host-specific implementations and adapters |
| app | Flutter responsive Bottle pages, program library, typed interaction and localized display resources |

The shared core owns configuration and tasks. The UI should not build arbitrary shell strings or write directly to prefixes. Use typed arguments, validated paths and structured errors. Flutter uses versioned JSON-lines over private inherited stdin/stdout to a short-lived Rust bridge. M1 forwards to a same-user Unix-domain socket daemon that owns live sessions. The typed client interface keeps FFI or mobile-native transports replaceable; no TCP listener is exposed.

## 3. Platform service contracts

Services are independently replaceable. An adapter registers providers and reports what they actually support; shared logic does not repeatedly branch on platform names.

| Service | Responsibility |
| --- | --- |
| RuntimeService | Discover/select compatible Wine runner profiles, initialize prefixes and build launch plans; future platforms can supply CPU translators |
| DisplayService | Create, attach, reconfigure and close display sessions; resolution/scaling capabilities |
| InputService | Translate touch, pointer, keyboard and gamepad input |
| AudioService | Initialize audio bridge, supported device settings and cleanup |
| StorageService | Resolve user-granted locations, drive mappings, scoped filesystem operations and snapshot primitives |
| ProcessService | Spawn with argument vectors, enumerate owned session processes, collect available resource stats, terminate and clean up |
| CapabilityService | Detect OS, architecture, GPU, synchronization, display and supported runtime features |
| PlatformLifecycle | Handle Activity/window lifecycle independently of process lifetime |

Version contracts and capability definitions explicitly. Missing capabilities must be reported with meaningful reasons. Platform details are encapsulated rather than forced into identical implementations. Linux can attach to the host Wayland compositor. Android needs an embedded compositor that outputs to an Android Surface, with an independent native Activity and lifecycle-aware runtime service. macOS may rely on native Cocoa Wine windows. Android process survival is not guaranteed; reconcile sessions after recreation and reattach where possible.

Candidate references to review and test, not fixed dependencies:

- [Wine](https://gitlab.winehq.org/wine/wine) — Wine's native Wayland driver.
- [Winlator](https://github.com/brunodev85/winlator), [Winlator app source](https://github.com/brunodev85/winlator-app), [GameNative](https://github.com/utkarshdalal/GameNative) — existing Android runtime, Bionic/CPU translation and integration approaches. Verify licenses and buildable source; do not require closed binary-only helpers.
- [Piperella Wayland Compositor](https://github.com/Piperella/Piperella-Wayland-Compositor) — GPL-3.0 Android Wayland proof of concept. Validate build, buffer sharing, input, permissions and real driver compatibility before choosing it.

### Runtime families

The shared core recognizes typed `EngineKind` values, distinct from
runner versions. The protocol exposes `list_engines` and the Hello
capability `pocketnt_engine`; availability means a provider is registered,
not that its runner or Windows rootfs is installed.

- `contracts::Services` owns the registered engines and host capability
  services. `WineServices` explicitly groups all Wine-only prefix,
  component, launch, process and snapshot operations. Its runtime contract
  is `WineRuntimeService` (the original name is a source-level alias so
  existing Wine helper modules remain compatible).
- `engines::pocketnt::PocketNtService` is platform-neutral; its typed
  Bottle records, overview and launch mode use no Wine terms. Linux's
  implementation in `pocketnt_linux/` separates release catalog and
  installation (`runners.rs`), fixed-engine rootfs metadata
  (`bottles.rs`), launcher/session ownership (`sessions.rs`), and
  orchestration (`mod.rs`). Programs use the upstream desktop and its
  license/setup flow. No PocketNT upstream source is embedded.
- Flutter shares navigation and transport. Wine-specific panels and the
  optional PocketNT panel remain distinct while capability support differs.

Existing Wine metadata and PocketNT Alpha wire methods are preserved.
PocketNT Bottle metadata still serializes `engine: "pocketnt"`, and
Wine operations cannot target these IDs. No cross-engine conversion or
automatic migration. Official archive publication and active-session ownership
are separate locks: downloading a provider does not acquire Wine's
component gate. The per-Bottle launcher lease is held while the manager
tracks the child; it is not a security sandbox or protection against an
unmanaged upstream process or a manager crash. Engine-specific settings
must be routed through the appropriate provider.

## 4. Data model and component catalog

Separate three kinds of data:

1. **Components:** immutable versioned artifacts (Wine/Proton, DXVK, VKD3D-Proton, CPU translators, drivers, etc.). Share installed copies where compatible; never overwrite a version in active use.
2. **Environments (Bottles in the UI):** mutable independent Wine prefix, selected components, registry, defaults, drive mappings, dependencies and user data.
3. **Application entries:** identify an environment, executable, arguments and optional per-app overrides. An environment can host multiple applications.

Each persisted format has a schema version, stable IDs, validation and migrations; preserve unknown forward-compatible fields in extension namespaces. Separate portable settings from host-specific data. Use environment-relative paths or explicit user-authorized external mappings; do not export arbitrary absolute host paths or personal files in shareable profiles.

Resolve defaults → template → environment → application → explicit launch overrides. Record exact resolved component versions and checksums in a lock record, so catalog updates cannot silently change execution. Standard templates: application, gaming and custom. A saved default runner is a preference for an unbound Bottle and is not a prefix binding. The first managed Wine launch binds a fresh prefix to an immutable runner ID (SHA-256 of the exact component key and artifact SHA-256), under the session lock. Never switch initialized prefixes across managed or system runners automatically. Explicit direct managed-runner switching records the selected version and updates the stopped prefix on next launch without a full snapshot. For optional migration and rollback, snapshot/migration and runtime services collaborate: the snapshot service owns the verified staged copy and recovery exchange, while the Linux runtime provider owns the bubblewrap-isolated Wine update/probe. All shortcuts in a managed Bottle resolve the current binding; direct launch requests cannot bypass it. System Wine discovery accepts only an executable Wine/wineserver pair from the same directory; discovery does not run the binaries. The Linux adapter supports relocatable glibc pure WoW64 and multilib profiles with generic host readiness and version probes, not Android or arbitrary Proton/Steam-specific launch wrappers.

A component manifest contains ID, kind, provider, version, release channel, target OS/architecture, ABI/runtime family (e.g. Bionic/glibc/ARM64EC), dependencies/conflicts, capabilities, artifact source (HTTPS or explicit local-only), pinned size/SHA-256, license and source reference when available. Validate artifacts against a trusted catalog and extract into temporary storage before publishing atomically. Reject unsafe archive paths. Support trusted third-party manifests and explicit local/offline packages without arbitrary privileged scripts. Dependency installation is currently manual; a typed extension contract is reserved. Preserve previous versions until the user explicitly removes unused versions.

Bottles references: [configuration](https://github.com/bottlesdevs/Bottles/blob/main/bottles/backend/models/config.py), [component manifests](https://github.com/bottlesdevs/components), [dependency manager](https://github.com/bottlesdevs/Bottles/blob/main/bottles/backend/managers/dependency.py), [versioning manager](https://github.com/bottlesdevs/Bottles/blob/main/bottles/backend/managers/versioning.py).

## 5. Tasks, sessions and process management

A durable task has a stable ID, progress, cancellation and structured result. Use states queued → running → succeeded/failed/cancelled. Mutating tasks are exclusive for a given environment; other environments may operate concurrently within resource limits.

A runtime session is independent of an Activity/window. States: preparing → running → stopping → exited, failed or interrupted. One prefix coordinator owns the exclusive lease, prepares the shared runner/graphics once and admits multiple compatible launchers. Each launcher has its own output and state. Persistent history records verified exits; a manager crash produces interrupted historical records, never presumed-live PIDs. Explicit recovery checks the recorded server is idle before clearing a stale marker. Keep display reattachment separate from ending a session.

The task manager provides:

- A Windows program/process view through supported Wine-side enumeration.
- An owned host process view including Wine, wineserver, Box64/FEX, compositor and helpers; CPU/RAM values when obtainable.
- Explicit graceful/force stop of the whole environment and individual Windows-process termination using verified process identity. Recovery detects interrupted-prefix state without automatic killing or adopting orphaned processes. Never act on unrelated system or container processes. Android only manages its own tracked session children and does not require root.

Capture Wine stdout/stderr, exit status and selectable WINEDEBUG categories. Tag translation, GPU and display logs by source and session ID. Keep normal logs low-volume, enable detail on request, bound local log storage and keep user-provided diagnostic export optional. Never automatically upload user logs.

## 6. Snapshots, permissions and extensibility

- Implemented on Linux: a stopped-prefix snapshot service shares the exact session lock inode, verifies a deterministic tree digest, and retains the pre-restore environment through a same-filesystem atomic directory exchange. Copy external symlinks only; reject mounted descendants, special files and unsupported metadata. The stored tree is complete, including prefix-local caches. Ordinary copies attempt reflink and fall back to a byte copy; explicit strict reflink mode refuses unsupported filesystems, and explicit incremental mode deduplicates verified unchanged internal snapshot files without sharing live prefix inodes. Restoring and deleting the base remain independent. Automatic cache exclusions and a global content-addressed store remain later work. Portable backup streams a verified archive and imports into a fresh environment, preserving source data and treating external symlinks as text. Host wrapper/hooks are stripped from only disposable archive/config copies. An alternate whole-library root opens in a separate manager; catalog and lease files must be independent owned regular files. Internal directories of a recognized Cellar library are not valid cross-library export destinations or external-prefix import sources. Explicit snapshot/environment deletion is guarded by prefix and component-use locks and transactional staging; no automatic snapshot or cleanup. Explicit managed-to-managed migration uses the same recovery exchange, a private staged-prefix mount at the production absolute path, read-only system/runner mounts, a private home/PID/network namespace and no fallback to a direct host Wine update.
- Share portable profiles separately from full backups. Importing a manifest or profile does not authorize arbitrary host commands.
- Wine prefixes are not themselves security sandboxes. Default to environment-private paths; allow only user-granted external paths and scoped devices/network where enforceable. Disclose unavailable isolation capabilities.
- Apply schema migrations transactionally. Verify package checksums, licenses/source and archive contents.
- Prefer compiled-in, versioned adapters and declarative catalogs first. A third-party plugin SDK with isolated capabilities and trust boundaries can follow once the contracts mature. Respect Android application and dynamic-code restrictions rather than bypassing them.

## 7. Application layout

Adaptive common Flutter UI: Library aggregates saved programs; Bottles
lists independent prefixes and opens a scoped details page with programs,
configuration, tools and maintenance. The details page groups operations
in two columns on wide windows, one column on narrow windows, with a
persistent back action. Components manages versions and installation tasks;
Sessions tracks owned processes and logs; Settings contains host capabilities,
language, desktop integration and alternate library roots. A running Windows
program is displayed in its own native execution window, outside the manager.

The UI consumes a typed CellarClient; it polls the core for task and session
changes. A forced session refresh after a user action invalidates older
in-flight polls, so a newly launched program's log selection cannot be
cleared by a stale response. English message keys and independent JSON
catalogs supply localization; user paths, arguments and logs remain literal.
Language follows the system or a persisted explicit preference, outside the
Wine library. An OFL-licensed CJK fallback subset supplies the interface
glyphs without installing system fonts.

## 8. Implementation milestones

| Stage | Acceptance |
| --- | --- |
| M0 | Flutter scaffold, Rust core, typed service contracts, mock adapters, tests and CI build checks |
| M1 | Linux: make prefix, select Wine, launch test EXE in separate window, capture logs, list and stop owned processes, reconcile session state |
| M2 | Android: select verified runner, native Wayland display, basic input/audio and lifecycle reattachment, actual Windows test app |
| M3 | Compatible manifest resolution, SHA-256 validation, transactional installation, component selection and rollback |
| M4 | Linux per-app overrides, manual installer extension point, portable backup import/export, explicit deletion and stopped-environment snapshot/restore |
| M5 | Cross-platform contract tests, crash recovery, privacy-safe diagnostics and tested device compatibility documentation |

Use mock adapters for deterministic UI tests and the same contract tests on both real platform adapters. End-to-end tests must verify actual behavior; compiling an APK does not establish that Wine or GPU rendering works.

## 9. Deferred decisions

The Linux bridge uses private process pipes and a same-user daemon with versioned JSON metadata; typed task polling, transactional component storage and portable backups are implemented. Event streams, wider distribution packaging, Android runtime provider and compositor remain choices to validate through small proofs of concept. The public contracts should survive these decisions. macOS and an external plugin SDK are future extensions, not MVP blockers.
