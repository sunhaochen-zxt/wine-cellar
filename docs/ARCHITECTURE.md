# Wine Cellar — architecture

**Status:** M0 and Linux M1 launch, private session daemon/reconnect, saved application shortcuts and Windows/host process supervision implemented. See [local protocol](PROTOCOL.md) and [validation](DEVELOPMENT.md). Native Wayland and X11 window creation tested on Linux; M3 component catalog, immutable verified staging and transactional per-environment DXVK selection implemented. Linux managed x86-64 glibc WoW64 runner staging, integrity revalidation, and initial-version prefix binding are implemented. Stopped-prefix snapshots, isolated managed-runner migration and atomic cross-runner restore with the original directory retained as a recovery snapshot are implemented on Linux. Remaining component-specific activation, Android and daemon-crash recovery are planned.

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
| catalog | Component manifests, dependency graph, validation and resolution |
| storage | Versioned metadata, installed component store, environments and snapshots |
| orchestration | Task coordination, session lifecycle, logging and cleanup |
| contracts | Small service interfaces, structured errors and capabilities |
| bridge | Flutter request/response API and state/event streams |
| platform_android / platform_linux | Host-specific implementations and adapters |
| app | Flutter responsive screens and user interaction |

The shared core owns configuration and tasks. The UI should not build arbitrary shell strings or write directly to prefixes. Use typed arguments, validated paths and structured errors. Flutter uses versioned JSON-lines over private inherited stdin/stdout to a short-lived Rust bridge. M1 forwards to a same-user Unix-domain socket daemon that owns live sessions. The typed client interface keeps FFI or mobile-native transports replaceable; no TCP listener is exposed.

## 3. Platform service contracts

Services are independently replaceable. An adapter registers providers and reports what they actually support; shared logic does not repeatedly branch on platform names.

| Service | Responsibility |
| --- | --- |
| RuntimeService | Discover/select Wine or Proton, CPU translator, initialize prefixes, build launch plans |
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

## 4. Data model and component catalog

Separate three kinds of data:

1. **Components:** immutable versioned artifacts (Wine/Proton, DXVK, VKD3D-Proton, CPU translators, drivers, etc.). Share installed copies where compatible; never overwrite a version in active use.
2. **Environments:** mutable independent Wine prefix, selected components, registry, defaults, drive mappings, dependencies and user data.
3. **Application entries:** identify an environment, executable, arguments and optional per-app overrides. An environment can host multiple applications.

Each persisted format has a schema version, stable IDs, validation and migrations; preserve unknown forward-compatible fields in extension namespaces. Separate portable settings from host-specific data. Use environment-relative paths or explicit user-authorized external mappings; do not export arbitrary absolute host paths or personal files in shareable profiles.

Resolve defaults → template → environment → application → explicit launch overrides. Record exact resolved component versions and checksums in a lock record, so catalog updates cannot silently change execution. Standard templates: application, gaming and custom. The first managed Wine launch binds a fresh prefix to an immutable runner ID (SHA-256 of the exact component key and artifact SHA-256), under the session lock. Never switch initialized prefixes across managed or system runners automatically; snapshot/migration and runtime services collaborate: the snapshot service owns the verified staged copy and recovery exchange, while the Linux runtime provider owns the bubblewrap-isolated Wine update/probe. Managed shortcuts resolve the current environment lock; direct launch requests cannot bypass it. The Linux adapter supports one relocatable glibc WoW64 layout and version probes, not Android or arbitrary Proton launch wrappers.

A component manifest contains ID, kind, provider, version, release channel, target OS/architecture, ABI/runtime family (e.g. Bionic/glibc/ARM64EC), dependencies/conflicts, capabilities, artifact URL/size/SHA-256, license and source reference. Validate artifacts against a trusted catalog and extract into temporary storage before publishing atomically. Reject unsafe archive paths. Support trusted third-party catalogs, local/offline packages and controlled declarative dependency recipes, without granting arbitrary privileged host scripts. Preserve previous versions for rollback.

Bottles references: [configuration](https://github.com/bottlesdevs/Bottles/blob/main/bottles/backend/models/config.py), [component manifests](https://github.com/bottlesdevs/components), [dependency manager](https://github.com/bottlesdevs/Bottles/blob/main/bottles/backend/managers/dependency.py), [versioning manager](https://github.com/bottlesdevs/Bottles/blob/main/bottles/backend/managers/versioning.py).

## 5. Tasks, sessions and process management

A durable task has a stable ID, progress, cancellation and structured result. Use states queued → running → succeeded/failed/cancelled. Mutating tasks are exclusive for a given environment; other environments may operate concurrently within resource limits.

A runtime session is independent of an Activity/window. States: preparing → running → stopping → exited, or failed. Record environment/app IDs, resolved runtime profile, platform handles and exit status. Reconcile persisted state with actual owned processes after restart; a stale PID alone must not establish ownership. Keep display reattachment separate from ending a session.

The task manager provides:

- A Windows program/process view through supported Wine-side enumeration.
- An owned host process view including Wine, wineserver, Box64/FEX, compositor and helpers; CPU/RAM values when obtainable.
- Graceful stop of an application or whole environment, controlled wineserver restart, scoped cleanup of orphaned processes and explicit force-stop escalation. Never act on unrelated system or container processes. Android only manages its own tracked session children and does not require root.

Capture Wine stdout/stderr, exit status and selectable WINEDEBUG categories. Tag translation, GPU and display logs by source and session ID. Keep normal logs low-volume, enable detail on request, bound log storage and export redacted diagnostics. Never automatically upload user logs.

## 6. Snapshots, permissions and extensibility

- Implemented on Linux: a stopped-prefix snapshot service shares the exact session lock inode, verifies a deterministic tree digest, and retains the pre-restore environment through a same-filesystem atomic directory exchange. Copy external symlinks only; reject mounted descendants, special files and unsupported metadata. This version uses complete local copies including prefix-local caches; automatic cache exclusions, portable export/import and content-addressed deduplication are later work. Explicit managed-to-managed migration uses the same recovery exchange, a private staged-prefix mount at the production absolute path, read-only system/runner mounts, a private home/PID/network namespace and no fallback to a direct host Wine update.
- Share portable profiles separately from full backups. Importing a manifest or profile does not authorize arbitrary host commands.
- Wine prefixes are not themselves security sandboxes. Default to environment-private paths; allow only user-granted external paths and scoped devices/network where enforceable. Disclose unavailable isolation capabilities.
- Apply schema migrations transactionally. Verify package checksums, licenses/source and archive contents.
- Prefer compiled-in, versioned adapters and declarative catalogs first. A third-party plugin SDK with isolated capabilities and trust boundaries can follow once the contracts mature. Respect Android application and dynamic-code restrictions rather than bypassing them.

## 7. Application layout

Adaptive common Flutter UI: Library (application entries and launch), Environments (create/edit/clone/snapshots), Components (versions/install/tasks), Sessions and Processes (owned process management/logs), Settings (templates/repositories/permissions). Provide basic and advanced settings, with options enabled by reported capabilities and reasons for unsupported features. A running Windows program is displayed in its own native execution window, not inside the manager UI.

## 8. Implementation milestones

| Stage | Acceptance |
| --- | --- |
| M0 | Flutter scaffold, Rust core, typed service contracts, mock adapters, tests and CI build checks |
| M1 | Linux: make prefix, select Wine, launch test EXE in separate window, capture logs, list and stop owned processes, reconcile session state |
| M2 | Android: select verified runner, native Wayland display, basic input/audio and lifecycle reattachment, actual Windows test app |
| M3 | Compatible manifest resolution, SHA-256 validation, transactional installation, component selection and rollback |
| M4 | Per-app overrides, declarative dependencies, profile export/import, stopped-environment snapshot and restore |
| M5 | Cross-platform contract tests, crash recovery, privacy-safe diagnostics and tested device compatibility documentation |

Use mock adapters for deterministic UI tests and the same contract tests on both real platform adapters. End-to-end tests must verify actual behavior; compiling an APK does not establish that Wine or GPU rendering works.

## 9. Deferred decisions

The Linux bridge uses private process pipes and versioned JSON metadata at M0; event streams, production storage, component packaging details, Android runtime provider and compositor remain choices to validate through small proofs of concept. The public contracts should survive these decisions. macOS and an external plugin SDK are future extensions, not MVP blockers.
