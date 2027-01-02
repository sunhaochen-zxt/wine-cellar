# Local core protocol (v1, experimental)

The Flutter Linux manager creates a short-lived Rust stdio bridge over inherited pipes. The bridge connects to a per-data-directory, same-user Unix socket daemon (see below); direct stdio remains available for tests. No network listener, shell or root is involved in the IPC transport; explicit component installs may use HTTPS. The client
interface is transport-independent; mobile may later use FFI or a native service.

Each request is one UTF-8 JSON line. Responses are one JSON line with the same
request ID, status and API version. Stdout is reserved for protocol messages.

```json
{"api_version":1,"id":1,"method":"hello"}
{"api_version":1,"id":2,"method":"list_runtimes"}
{"api_version":1,"id":3,"method":"create_environment","params":{"name":"Office","template":"application"}}
{"api_version":1,"id":4,"method":"list_environments"}
```

Successful response: `{"api_version":1,"id":4,"status":"ok","result":[]}`.
Errors have `status:"error"` and `error:{"code":"...","message":"..."}`.
Unknown versions and methods fail explicitly, without executing commands.
This is a request/response protocol. Typed polling and explicit task cancellation are implemented; push event streams remain future work.

Environment metadata is schema-versioned, atomically installed and protected by
an advisory catalog lock. On Linux, the root must be owned and not writable by other users; catalog and lock files must be independent regular owned files, not symbolic or hard links into another library. Linux defaults to `$XDG_DATA_HOME/wine-cellar` or
`$HOME/.local/share/wine-cellar`. The core also accepts an explicit absolute
`--data-dir` for isolated testing. Profiles do not initialize a Wine prefix until first launch. Runtime discovery
checks system executable paths and installed managed-runner layouts without executing candidates. Linux display selection
is an independent provider; explicit input/audio adapters are not implemented. No Android/macOS adapter is claimed.


## M1 Linux sessions

Start a launch by selecting a discovered runtime and an existing environment.

```json
{"api_version":1,"id":5,"method":"start_session","params":{"environment_id":"env-...","runtime_id":"system-wine","executable":"/absolute/program.exe","arguments":["one literal argument"],"display":"auto","wine_debug":"fixme-all"}}
{"api_version":1,"id":6,"method":"list_sessions"}
{"api_version":1,"id":7,"method":"session_logs","params":{"session_id":"session-...","after":0}}
{"api_version":1,"id":8,"method":"stop_session","params":{"session_id":"session-...","mode":"graceful"}}
```

The launch call returns immediately with a session in `preparing`. The
prefix coordinator initializes a private prefix once, then admits compatible
launches with literal arguments and their own logs. It exclusively leases the
prefix until every admitted launcher and the prefix wineserver have exited.
A separate manager cannot join the coordinator or modify the prefix. Error details are included in the session.
`display` is optional: auto prefers Wayland if present, otherwise X11 or
headless; explicit `wayland` or `x11` requires a detected host session.
This is not evidence of GPU compatibility. An explicit force-stop request
uses the matching wineserver scoped to the selected cellar prefix and kills
only an owned (unreaped) child process group if necessary. Graceful stop
requests Wine's end-session command, and may require another explicit force
request if applications refuse to exit.

`session_logs` returns bounded, sequenced stdout/stderr/core chunks and
`dropped_before`; poll with the last received sequence. The session process list tracks host commands started by the supervisor and includes CPU milliseconds/RSS when the captured Linux process start time still matches. It is separate from prefix-local Windows process enumeration. The manager does not auto-upload logs. Up to eight concurrent launch records
across prefixes and 32 retained records; several records may share a prefix.
An individual launcher can exit while another runs; the final launch record
remains active while the coordinator drains detached Wine activity. Additional
compatible launches can join while the server is draining. A running prefix
rejects a new launch with different runtime, managed graphics locks or effective
server synchronization flags. The selected settings can be saved for later,
but no DLL activation, runner switch or snapshot runs while the prefix is live.
`stop_session` deliberately stops the entire environment; individual Windows
processes are terminated through the identity-checked process probe. A normal UI disconnect leaves the private daemon alive while sessions run. Session records and the last 256 log chunks are also persisted locally under
the private data-root history directory. Independent managers retain exclusive
per-record ownership locks; a nonterminal record whose owner lock has been
released is returned with state `interrupted`, no exit code, no process handles,
and no controllable PIDs. A completed record keeps its observed exit code.
Unowned oldest records are pruned to keep at most 32 journal directories; live
journals of other managers are not adopted or pruned. The append log compacts
periodically and is capped at 8 MiB per persisted record. Log chunks are written
directly and synced periodically; sudden power loss may lose recent chunks.
The daemon never uploads this history. If journal writes fail, current
in-memory supervision remains available and a warning appears in live logs.
Historical records do not support stop or Windows-process control.


## Optional host game tools

The existing `launch_settings` object accepts nullable boolean
`mangohud` and `gamemode`. Omitted or null inherits environment defaults
or leaves host behavior unchanged; true requests the matching host
wrapper; false explicitly suppresses Cellar's wrapper (and sets
`MANGOHUD=0` when MangoHud is explicitly disabled).

Host capability records `mangohud` and `gamemode` report whether the
corresponding `mangohud` or `gamemoderun` executable was found in absolute
host PATH entries. Discovery is not a driver/library/daemon test and
does not execute either tool. Enabled but unavailable tools return
`game_tool_unavailable` before prefix launch. With both enabled, the
actual application command is wrapped in GameMode then MangoHud then
Wine, with literal argv boundaries. No custom shell strings are built.
The upstream GameMode wrapper's `GAMEMODERUNEXEC` environment variable is
cleared when Cellar invokes it, preventing an extra arbitrary prefix.
Native Wine utilities, initialization, probes and server controls are
unwrapped. Cellar does not install host packages, start or configure
the daemon globally, spoof hardware, or guarantee performance gains.
Explicit disable does not unload libraries manually preloaded by the user.

## Wine native tools

Use a typed operation to run Wine's native Windows utility through the same
runtime, initialization, graphics activation, session supervisor and logs as
an application. A managed runner's binding is still enforced.

```json
{"api_version":1,"id":31,"method":"launch_tool","params":{"environment_id":"env-...","runtime_id":"system-wine","display":"x11","tool":{"kind":"winecfg"}}}
{"api_version":1,"id":32,"method":"launch_tool","params":{"environment_id":"env-...","runtime_id":"system-wine","tool":{"kind":"msi_install","path":"/absolute/installer.msi"}}}
{"api_version":1,"id":33,"method":"launch_tool","params":{"environment_id":"env-...","runtime_id":"system-wine","tool":{"kind":"virtual_desktop","width":1280,"height":720}}}
```

Other tool kinds are `regedit`, `console`, `uninstaller` and `explorer`.
Use winecfg tabs for Windows version, DLLs, desktop defaults and drive mapping.
The graphical console invokes wineconsole.exe with cmd.exe. The desktop
operation uses the constant name Cellar and requires dimensions between
320–7680 wide and 200–4320 high. The MSI path must be an existing absolute
path with .msi extension and the compound-file header; that verifies the
container format only, not whether the package is trusted or valid.
MSI installation is interactive, not silent. The runner handles the
actual tool availability and package processing. Arguments are fixed by
the backend, with no shell expansion and no arbitrary caller command
fragments; unknown tool kinds and fields are rejected. The normal
start_session API still only accepts an existing absolute .exe path.
The tools create no automatic snapshots.

## Application shortcuts (catalog schema 3)

The core migrates schema 1 through 5 environment catalogs on read, saving schema 6 on the next mutation. Schema 6 adds the optional DXVK-NVAPI version lock; schema 5 introduced launch defaults, application overrides and synchronization. The application list is local-only and contains the chosen absolute
path and launch parameters; removing an entry does not touch application files.

```json
{"api_version":1,"id":9,"method":"list_applications"}
{"api_version":1,"id":10,"method":"register_application","params":{"name":"Office","launch":{"environment_id":"env-...","runtime_id":"system-wine","executable":"/absolute/office.exe","arguments":[],"display":"auto"}}}
{"api_version":1,"id":11,"method":"launch_application","params":{"application_id":"app-..."}}
{"api_version":1,"id":12,"method":"remove_application","params":{"application_id":"app-..."}}
```

### Editing environment and shortcut metadata

```json
{"api_version":1,"id":13,"method":"rename_environment","params":{"environment_id":"env-...","name":"Office renamed"}}
{"api_version":1,"id":14,"method":"update_application","params":{"application_id":"app-...","edit":{"name":"Writer","executable":"/absolute/writer.exe","arguments":["","a literal argument"],"display":"x11","wine_debug":null}}}
```

These operations atomically update catalog metadata and return the updated
environment or shortcut. IDs, runtime binding, program-specific launch
overrides and prefix files remain untouched. The editable fields are explicit;
runtime/environment/override fields are not accepted inside `edit`. Names
follow the same uniqueness rules as creation. Changed executable paths follow
the same existing absolute EXE validation as registration; an unchanged path
may be temporarily unavailable. Every argument is preserved literally,
including empty arguments. Edits affect future launches only.

## Windows process probe

Optional `wine-cellar-winprobe.exe` is built from the project-owned Win32 C
source with MinGW-w64 and placed next to the Linux core. The runtime service
prepares a fixed Wine launch plan using the same prefix and display. No caller
can submit arbitrary native commands. Linux host metrics are separate.

```json
{"api_version":1,"id":13,"method":"windows_processes","params":{"session_id":"session-..."}}
{"api_version":1,"id":14,"method":"terminate_windows_process","params":{"session_id":"session-...","pid":412,"creation_time":"134432543546615780"}}
```

Each Windows process includes a Windows PID, name, creation time (decimal
FILETIME string), CPU milliseconds, RSS bytes, and `can_terminate`. Missing
metrics are null. The process helper uses Toolhelp32, process times and memory
queries. Explicit termination opens a Windows process handle and checks its
creation identity on that same handle before calling TerminateProcess. Core
system processes are protected by the helper; stale identity is rejected.
Windows PIDs are never passed to Unix kill. Probe is on demand, bounded, and
available only in an active session; no background global process collection.

## Private Linux daemon

Bundled Flutter uses `wine-cellar-core --manager [--data-dir PATH]`.
The bridge starts/connects to `PATH/.ipc/core.sock`, scoped to the
canonical data directory. Directory permissions 0700, socket and lock 0600,
both peers checked using Linux SO_PEERCRED. No TCP listening socket.
The daemon remains alive while sessions run or clients are connected, and
exits after 30 seconds idle. Reconnect preserves the live session IDs, state,
logs and metrics for that daemon instance. It is not a persistent system
service and will not restart after machine reboot. Normal direct stdio
(`wine-cellar-core --data-dir PATH`) still works for tests.

An initialized prefix or leftover active marker is checked with the selected
wineserver wait command under a prefix lock before launching. Existing
unmanaged Wine activity is refused rather than silently adopted or stopped.
A newer active marker records the runtime ID and the resolved wineserver file
identity. The identity must still match before a new launch can replace it;
legacy empty markers keep the original relaunch/preflight behavior.

## Prefix recovery diagnostics

```json
{"api_version":1,"id":37,"method":"prefix_diagnostics","params":{"environment_id":"env-..."}}
{"api_version":1,"id":38,"method":"verify_prefix_recovery","params":{"environment_id":"env-..."}}
```

The first call describes the prefix lease and marker without running Wine. Its
result includes `status` (`untracked`, `leased`, `recovery_required`, or
`unknown`), optional `recorded_runtime_id`, `can_verify_recovery`, and a
human-readable `detail`. An untracked prefix is not proof that external Wine
activity has stopped. A leased prefix may belong to another manager or another
maintenance operation, not necessarily an active Windows process.

For a known interrupted marker, the user may explicitly request idle
verification. The core holds the existing prefix lease, checks the managed
binding and resolves the exact recorded runtime through its installed
provider, compares the wineserver identity, and runs its bounded, non-killing
`wineserver -w` check. Only when that completes successfully and the marker
still matches does the core remove the marker. An active server, changed or
unavailable runtime, unsafe marker, or ambiguous identity blocks recovery
without stopping Wine. A legacy empty marker lacks runtime identity; close
Wine apps manually and reopen the prefix with its original trusted runtime so
normal launch preflight can check before proceeding. Stale markers must be
resolved before switching Wine runners, and graphics transaction recovery
remains separate. This does not reattach to an interrupted process or search
for global Wine PIDs.


## Component catalog and installation tasks (schema 1)

The built-in catalog provides the verified DXVK 2.7.1 and 3.1 release metadata;
no artifact is downloaded automatically. Users may register an explicit
manifest object or import a trusted local manifest file. See
[`catalog/dxvk-3.1-linux-x86_64.json`](../catalog/dxvk-3.1-linux-x86_64.json)
for the complete schema. Key: ID, version, target OS, host architecture, ABI;
manifest includes provider/license/source URL, dependencies, conflicts,
capabilities, HTTPS artifact URL, optional exact byte length, required
SHA-256 and archive format. Built-in metadata cannot be silently replaced.

```json
{"api_version":1,"id":15,"method":"list_components"}
{"api_version":1,"id":16,"method":"import_component","params":{"manifest_path":"/absolute/component.json"}}
{"api_version":1,"id":17,"method":"install_component","params":{"key":{"id":"dxvk","version":"3.1","os":"linux","arch":"x86_64","abi":"windows-pe"},"local_archive":null}}
{"api_version":1,"id":18,"method":"list_install_tasks"}
{"api_version":1,"id":19,"method":"cancel_install","params":{"task_id":"install-..."}}
```

`register_component` takes the same typed manifest object as params. Set
`local_archive` to an explicit absolute regular file for offline install. On
Linux the isolated transfer provider uses curl without user config or shell
expansion, HTTPS only, validates each redirect and uses ordinary TLS
certificate verification. The core validates the final byte count (when
declared) and SHA-256 independently of the downloader. No credentials are
supplied. Importing a catalog does not authorize execution or download.

Only compatible host targets are installable; the same compatibility
predicate drives the catalog, update candidates and installation. Graphics
DLL layers require the x86-64 Windows-PE ABI and runners must match a
supported generic ABI profile. Exact declared dependencies must already
be installed and declared conflicting versions are rejected.
Registration and installation of distinct nonconflicting versions are separate.
Workers have typed queued/running/succeeded/failed/cancelled/paused status,
phase and progress. Cancellation deletes temporary staging, never an already
published version. A pinned-size HTTPS download can be paused explicitly;
committed range-checked cache bytes survive manager restart and can be resumed
or discarded. See [catalog and download controls](COMPONENT_DOWNLOADS.md)
for explicit update checks, upstream metadata lookup and cache semantics.
Maximum two installs at once; active installation also keeps the local
daemon alive when the UI is detached. Task history is in memory.

Artifact archive maximum 1 GiB; unpacked payload maximum 3 GiB, maximum
65,536 files/directories and 48 path components. Tar, tar.gz, tar.xz and
tar.zst support regular files, directories and validated payload-internal
symlinks and hardlinks. Absolute/traversal paths, special files, escaping/dangling
links, duplicate files, PAX extensions, malformed/duplicate/orphaned GNU long-path metadata and oversized XZ dictionaries are rejected (128 MiB decoder memory limit). GNU long pathname/link records are bounded to 4,097 bytes including the NUL terminator and undergo the same path/link safety checks as normal tar entries.
Zstandard decoding is also limited to a 128 MiB window. The bounded decoder
is consumed to its end, including compression integrity trailers; only zero
tar padding after the end marker is allowed. Truncated or corrupt compression
trailers, nonzero data after the tar end, and directory entries declaring
data (including the archive root) are rejected before publication.
Setuid/setgid permissions are discarded. Extraction uses a private staging
directory, verifies and syncs its files before atomic rename under the store
lock. Installation alone never executes or activates a component. DXVK, VKD3D-Proton and DXVK-NVAPI have explicit, separate per-environment activation layers. Managed Wine runners have a separate Linux runtime provider. Reference-aware removal is explicit; dependency installation remains manual with an extension contract.


## Component storage and explicit removal (Linux)

```json
{"api_version":1,"id":18,"method":"list_component_storage"}
{"api_version":1,"id":19,"method":"remove_component","params":{"key":{"id":"dxvk","version":"3.1","os":"linux","arch":"x86_64","abi":"windows-pe"}}}
```

The size query scans installed version directories on demand and returns
each manifest with `size.logical_bytes`, `size.allocated_bytes`, and
`size.objects`. It uses unique inode accounting, does not follow symlinks,
and rejects nested mounts or unexpected special files. Logical bytes include
non-directory entries; allocated bytes include directory blocks and metadata.
Values are measurements, not guarantees of free-space changes (e.g. hardlinks
and filesystem sharing).

Removal checks installed dependency relationships, catalog desired graphics,
applied/transaction graphics state, runner bindings, unbound environment
default runners and unbound application shortcuts, all retained snapshot manifests and their actual applied graphics
and runner state. Active or unresolved environments and in-flight tasks
block deletion. Cross-process reference updates use a shared usage lock;
removal checks it exclusively and holds existing environment session locks
through the operation. All managers participating in the protocol must use
these locks. Unreadable or unsafe reference metadata fails closed.

Only the requested version directory is atomically detached from the
installed store and cleaned up without following symlinks. The result
contains `key`, its measured `size`, and nullable `cleanup_warning` if
physical cleanup or directory sync failed after publication. The catalog
manifest and any downloaded/source archive remain immutable, so the exact
version can be reinstalled. No prefix or snapshot is deleted or created.
An externally exported portable backup may require reinstalling its pinned
components before import; arbitrary user backup paths are not scanned.

## Per-environment DXVK version lock and activation

```json
{"api_version":1,"id":20,"method":"select_dxvk","params":{"environment_id":"env-...","key":{"id":"dxvk","version":"3.1","os":"linux","arch":"x86_64","abi":"windows-pe"}}}
{"api_version":1,"id":21,"method":"select_dxvk","params":{"environment_id":"env-...","key":null}}
```

The requested version must be installed, compatible, and have a verified
per-DLL integrity index. Installing a DXVK component computes SHA-256 for
the required x32/x64 DLLs after archive verification and checks the PE
machine fields. Legacy component installs from the first staging version may
be reverified using the exact pinned local/HTTPS archive; the original
payload must match before the missing index is added. Modified payloads
are rejected rather than silently overwritten.

`select_dxvk` stores the exact component key and upstream artifact SHA-256
in the selected environment (desired configuration). A running session is
not modified. On next launch, after initialization and any existing
wineserver preflight, the supervisor holds the environment's exclusive
session lock and activates the selected version inside that prefix only.
The provider copies the five required DLLs to each system32/syswow64
directory, verifying each copy. It sets Wine native overrides for the
application process only; no global environment settings or Wine registry
edits are made. File logging by DXVK is disabled; diagnostics are captured
by the existing bounded stdout/stderr store.

An activation transaction snapshots prior DLL state (regular file bytes
and ordinary permission bits, symbolic-link target, or absent path);
original backups are retained across version switches. The persistent
journal is fsynced before file changes and records previous and desired
activation state. Files are atomically replaced individually; interrupted
transactions are recovered/rolled back on the next launch before further
activation. External changes to active DLLs, altered component contents,
invalid PE architecture, modified backups and unsafe target paths cause
a structured failure. Clearing the lock restores original DLL files or
symbolic links rather than assuming every prefix began with Wine builtins.
The first activation provider is for DXVK in x86-64 Wine system32/syswow64
prefixes only. Other component kinds remain staged.


## DXVK-NVAPI selection

```json
{"api_version":1,"id":40,"method":"select_nvapi","params":{"environment_id":"env-...","key":{"id":"dxvk-nvapi","version":"0.9.3","os":"linux","arch":"x86_64","abi":"windows-pe"}}}
{"api_version":1,"id":41,"method":"select_graphics_stack","params":{"environment_id":"env-...","dxvk_key":null,"vkd3d_key":null,"nvapi_key":null}}
```

The existing DXVK and VKD3D methods retain unrelated selections. The full
stack action atomically replaces all three locks, validating dependencies
before saving. DXVK-NVAPI selection requires DXVK 2.7+; VKD3D-Proton still
requires DXVK 2.1+. Disabling or downgrading DXVK without clearing an
incompatible NVAPI selection fails with `graphics_dependency`. Selection
requires installed verified component files. The NVAPI manifest has kind
`nvapi` and the same target ABI `windows-pe`. The shared layer layout
describes independent architecture-specific DLL lists; this version uses
two x64 DLLs and one x32 DLL (not a symmetric pair). Activation sets native
DLL rules for these three names and `DXVK_ENABLE_NVAPI=1`, captures
console logs without file logging, and retains individual original files
under `.nvapi`. Custom DLL or enable/log-path overrides conflicting with
the selected managed layer are rejected. Prefix groups compare all three
graphics locks before admitting another launch. All normal component
switches remain snapshot-free.

Snapshot metadata, applied/transaction state, runner migration and direct
runner updates, component removal reference checks and portable backup
trees include the NVAPI layer. Portable backup manifest schema 2 includes
it (new code reads schema 1 or 2). The Linux Reflex layer and ARM64/test
extras in the official archive are only staged, not installed or launched.

## Managed Wine runner versions (Linux x86-64 glibc WoW64)

The built-in catalog pins Wine 10.0 and 11.0 plus Wine 11.0 Staging and
Staging-TKG from [Kron4ek/Wine-Builds](https://github.com/Kron4ek/Wine-Builds/releases/tag/11.0),
[Caffe 10.0](https://github.com/bottlesdevs/wine/releases/tag/caffe-10.0) and
[Soda 11.0-10](https://github.com/bottlesdevs/wine/releases/tag/soda-11.0-10)
from bottlesdevs/wine. All exact versions have distinct component keys and
managed IDs, so the regular Wine, Staging and Staging-TKG variants can coexist.
Install with the existing `install_component` API
(HTTPS or the exact local archive); additional trusted release manifests
may be imported using the existing catalog contract. The generic
`RunnerProfile` is selected by platform/architecture/ABI, not provider name.
A supported `runner` has target `linux/x86_64/glibc-wow64` and one relocatable
layout containing `bin/wine`, `bin/wineserver`, `lib/wine/x86_64-unix`,
`lib/wine/x86_64-windows` and `lib/wine/i386-windows` at the payload root
or within one enclosing archive directory. The two executables must be x86-64
ELF executable files within that payload. No brand-specific launch script,
Steam or Proton setup is invoked. A Wine64-only archive (for example the
Vaniglia 10.19 x86_64 release lacks the i386-windows tree) cannot be staged
under the WoW64 profile. A future Wine64-only or other ABI provider will
require its own explicit prefix/graphics compatibility contract, rather
than silently switching existing WoW64 environments to an incompatible
runtime.
Verified archive extraction creates a deterministic full-tree SHA-256 index
covering relative paths, ordinary mode bits, regular-file contents, directory
entries and internal symbolic-link targets. Older unindexed staged runners
must be reverified against their exact trusted archive; a changed payload is
not silently overwritten.

`list_runtimes` includes named installed managed runners with IDs of the form
`managed-<sha256>` (digest of the exact component key and upstream artifact
SHA-256), alongside usable system IDs (a PATH loader and its sibling wineserver must
both be executable). The list checks the supported layout and index metadata
without running Wine. `start_session` resolves the
requested managed ID, rehashes the full payload and runs bounded five-second
`--version` checks on the exact matching loader and server. This catches
loader/host library failures but is not a guarantee of graphics or
application compatibility. Runtime resolution/preflight may take time before
the session request returns. The managed launch removes inherited Wine
loader/library and host preload/library-path overrides, uses the matching
loader/server, and preserves the existing explicit DXVK activation pipeline.

The first managed launch of a **fresh, empty** prefix writes a schema-versioned
binding beside the prefix under its existing exclusive session lock.
`list_environments` includes the read-only optional `managed_runtime_id`
for bound prefixes. The same ID must be used for later direct launches,
including across core restarts. A different ID (including system Wine) fails
with `runner_locked` before any prefix operation. All saved shortcuts in a
bound environment resolve its current binding, including ones created while
it was fresh with System Wine selected, after an explicit first managed
launch, direct switch, migration or rollback. Adopting a previously
initialized or interrupted unmanaged prefix fails with
`runner_migration_required`. A failed first initialization conservatively
retains the binding. Select another installed managed runner with switch_runner for normal in-place updates, or explicitly use the optional isolated migration/rollback operation below.
System-Wine-only prefixes keep their existing behavior. Only explicitly
trusted runner archives and Windows programs should be executed; this is not
a security sandbox.


## Stopped-prefix snapshots (Linux)

```json
{"api_version":1,"id":22,"method":"list_snapshots","params":{"environment_id":"env-..."}}
{"api_version":1,"id":23,"method":"create_snapshot","params":{"environment_id":"env-...","name":"Before update"}}
{"api_version":1,"id":24,"method":"restore_snapshot","params":{"environment_id":"env-...","snapshot_id":"snapshot-..."}}
{"api_version":1,"id":25,"method":"list_snapshot_tasks"}
{"api_version":1,"id":26,"method":"cancel_snapshot","params":{"task_id":"snapshot-task-..."}}
```

The host advertises `snapshots` capability. Create and restore are background
operations with typed phase, processed bytes, error, status, and result
snapshot. One active snapshot task per manager; task history is bounded in
memory, while completed snapshot records persist. Active tasks keep the
daemon running if the UI disconnects. Cancellation is effective until the
publication step; once publication starts the task reports its real outcome.

An environment must have initialized regular registry files and no unfinished
session or graphics transaction marker. Both operations acquire the *same* advisory
session lock as Wine launch, use the matching runner's `wineserver -w` preflight
without stopping external processes, and repeat the stopped check before
publication. Do not modify the prefix from tools outside Cellar during
snapshot work: the session lock coordinates Cellar operations, not arbitrary
external writers. A system Wine prefix uses the discovered system wineserver;
its package version is not immutable as a managed runner is.

The tracked environment data are the prefix, `.runner-binding.json` if present,
and `.dxvk` / `.vkd3d` including original DLL backups and applied state. The metadata
records the desired graphics versions and immutable managed runner ID. Application
shortcuts, current environment name/template, component installation caches,
and external drive contents are not restored. Prefix-local caches are copied,
not automatically excluded. Cross-version restore is allowed only between managed Wine prefixes, with the recorded target runner installed, its artifact verified and loader/server checked. A different system/managed binding is rejected (`runner_mismatch`); a different desired graphics selection is rejected (`graphics_mismatch`). The user can select the recorded graphics setting separately before restoring. The restore exchanges the binding and prefix together under the session lock, never silently invokes Wine to downgrade the registry.

Snapshot copies walk owned directory descriptors without following symbolic
links, preserve regular files, ordinary mode bits, modification times,
owned group and internal hardlinks, and supported extended attributes
(`user.*` and POSIX ACLs). Their deterministic full-tree SHA-256 covers
relative names, topology, owned identity, mode/mtime, attributes, and file
contents; links are hashed by their raw target. Symlink target data is not
copied. Special permission bits, foreign ownership, unsupported visible
privileged attributes, sockets/devices/FIFOs, real or bind-mounted descendants,
and unknown environment-level objects fail closed. Sparse layout, symlink
timestamps, invisible privileged attributes and environment-parent mode are not
preserved. Full copies are limited to 64 GiB of unique regular-file bytes,
1,000,000 objects, depth 96 and 256 snapshot records per environment. Snapshot compression and automatic deletion are not implemented. Portable backup import/export is a distinct service, documented below. Explicit reflink and incremental options are described in the storage section.

Creation checks the copied tree, verifies the original again, fsyncs the
staged data and publishes only a complete snapshot. Restore first copies and
independently verifies the selected snapshot, checks its binding, then hashes
and syncs the current stopped environment before publication. A recovery
record is published with a pending marker and the exact existing session-lock
inode is hardlinked into the staged directory. Linux `RENAME_EXCHANGE` swaps
the complete old and verified directories atomically on the same filesystem;
the prior directory becomes the recovery snapshot. Parent directories are
synced, and the pending marker is cleared on success. The original is not
deleted. A crash before or after exchange can leave a pending record; the
data are always verified against its recorded digest before use. Pending
records of incomplete pre-exchange operations may fail verification but are
not silently deleted. Unsupported atomic exchange, insufficient space or
invalid metadata fails without replacing the original. Restoring requires
space for an additional copy and may retain sizeable recovery data. Successful terminal task status is published only after the prefix and usage locks are released, so the next explicit operation can acquire them.


## Explicit Wine runner migration (Linux)

```json
{"api_version":1,"id":27,"method":"migrate_runner","params":{"environment_id":"env-...","runtime_id":"managed-..."}}
```

A host reports `runner_migration` when the Linux system bubblewrap executable
is present. Unprivileged user, PID, mount, IPC, UTS and network namespaces must
actually work. The task is asynchronous and appears in the existing
`list_snapshot_tasks` API with operation `migrate`; cancel before publication
using `cancel_snapshot`. It rejects unbound or system Wine prefixes, the same
runner, unavailable target versions, active or interrupted prefixes, and
unavailable isolation. It never falls back to running the update directly
on the live prefix.

The snapshot provider verifies the source, checks that Wine stopped, copies
and verifies the whole owned prefix and component state, and removes the
active VKD3D-Proton and DXVK DLL layers in the staging tree only. The Linux runtime provider
resolves the exact installed managed source and target loaders and servers.
It runs a fixed Wine boot/update and 64-bit/32-bit cmd.exe console-probe
sequence within bubblewrap, with a 240-second bound and cancellation.
The private mount namespace maps the staged prefix to its usual production
path instead of the original; system libraries and the two runner packages
are mounted read-only, the home/tmp/run are private and the inherited
environment, display and network are not used. Existing external mapping
symlinks are retained; a mapping replaced with actual data causes safe
failure rather than silently discarding that data. Wine's processes must
exit before the staged copy can be committed. Normal Wine sessions remain
unsandboxed.

On success the snapshot provider changes the binding in the staged copy,
reapplies the exact selected graphics layers against the new builtin DLLs, syncs and
validates the migrated tree, checks the original was unchanged and stopped,
and uses the same atomic directory exchange as snapshot restore. The
result contains the retained pre-migration recovery snapshot with its
original runner lock. On failed update, incompatible runner, unsupported
isolation, timeout, cancellation or failed verification, the original
prefix/binding remain unchanged, with the same pending-transaction safety
as snapshot restore if publication was interrupted. Existing external data
are not migrated. A successful console probe does not guarantee that all
applications, graphics drivers or downgraded Wine registry features work;
roll back by restoring the exact pre-migration snapshot. Managed shortcuts
follow an explicit environment binding change; direct launch requests
require the exact bound runtime.

## VKD3D-Proton and paired graphics selection

VKD3D-Proton 3.0.1 and 3.2 are pinned in the built-in catalog. The tar.zst
decoder has a bounded 128 MiB window and the same extraction limits as other
archives. PE32 and PE32+ d3d12.dll/d3d12core.dll are independently checked
and indexed. No upstream setup script is executed. The activation uses its
own .vkd3d journal and original-DLL backups, separate from .dxvk.
VKD3D-Proton requires a selected DXVK version >=2.1 for shared DXGI.

```json
{"api_version":1,"id":28,"method":"select_vkd3d","params":{"environment_id":"env-...","key":{"id":"vkd3d-proton","version":"3.2","os":"linux","arch":"x86_64","abi":"windows-pe"}}}
{"api_version":1,"id":29,"method":"select_graphics","params":{"environment_id":"env-...","dxvk_key":null,"vkd3d_key":null}}
```

The second operation sets both desired locks atomically; supply installed
keys to enable both together. Removing DXVK while leaving VKD3D-Proton
selected is rejected. Selection is applied at the next launch under the
prefix lock, with native DLL overrides for that launch only. No environment
snapshot is created. Small DLL transactions restore only their own files.

## Direct managed runner switch (default)

```json
{"api_version":1,"id":30,"method":"switch_runner","params":{"environment_id":"env-...","runtime_id":"managed-..."}}
```

The prefix must be stopped and already bound to a managed runner. The
target must be installed and verified; selection atomically records the
new binding and pending_update without copying the prefix. The next
launch removes managed graphics DLLs, runs the new Wine version's
wineboot --update, waits for its wineserver, checks the registries and
reapplies the desired graphics components. A failed update retains the
pending flag; the user may select another installed runner and retry.
Selecting the previous runner is not a restoration of registry or file
changes made by Wine. Full snapshots and isolated migration remain
explicit optional operations.

## Advanced launch settings (Linux)

Environment defaults and saved shortcut overrides are persisted independently
in catalog schema 6. Ordinary edits do not create prefix snapshots or change
Wine registry data. All settings are optional and schema 4 and earlier
catalogs continue to launch with prior behavior.

```json
{"api_version":1,"id":31,"method":"set_launch_settings","params":{"environment_id":"env-...","sync":"runner_default","settings":{"working_directory":"/home/user/games","environment":{"DXVK_HUD":"fps","MANGOHUD":"1"},"dll_overrides":{"winhttp":"native_builtin"},"gpu":"mesa_discrete"}}}
{"api_version":1,"id":32,"method":"update_application_settings","params":{"application_id":"app-...","settings":{"working_directory":"","environment":{"MANGOHUD":null},"dll_overrides":{"winhttp":null},"gpu":"default"}}}
```

For an unbound environment, `set_launch_settings` also accepts an optional
`"default_runner":{"runtime_id":"system-wine"}` (or an installed managed ID).
Set `runtime_id` to null to clear it; omitting `default_runner` leaves the
preference unchanged. This is a saved UI launch preference, not a binding
or runtime initialization. A bound prefix still uses explicit runner switching.


The same `launch_settings` object may be supplied within a `start_session`
or `register_application.launch` request. Non-null scalar fields override
the environment's default. Omitted or null working directory inherits;
an empty string explicitly uses the executable directory. A nonempty path
must be an existing absolute directory on launch. Environment maps and
case-insensitive DLL maps are merged by key, with null removing the inherited
value/rule. DLL values are `native`, `builtin`, `native_builtin`,
`builtin_native`, and `disabled`. Component-controlled DLLs cannot be
overridden while that DXVK/VKD3D selection is active; other DLL rules append
to, rather than replace, managed rules. Application overrides do not affect
bootstrap, wineserver stop/wait or process probe commands. Raw variables
controlling loader/prefix, sync, display, GPU offload and component log paths
are reserved so they cannot override manager control settings.

GPU preference is an explicit driver request: `mesa_discrete` sets
DRI_PRIME=1; `nvidia_prime` sets NVIDIA PRIME GL/Vulkan offload variables;
`default` clears those offload variables; omitted/null inherits. This is
not GPU detection or a guarantee of hardware or driver compatibility.
The prefix-wide `sync` setting is one of `runner_default`, `server`,
`esync`, `fsync`, or `ntsync`; explicit modes apply WINEESYNC,
WINEFSYNC, WINENTSYNC and WINE_DISABLE_FAST_SYNC consistently to the
runtime and its control commands. These are runner-dependent requests,
not a promise that a given Wine build implements or honors all the flags
(upstream fast-sync can behave differently than third-party patches). The
NTSync request additionally checks that /dev/ntsync can be opened. Synchronization
is not a per-app override because applications sharing wineserver must
agree. Windows version remains a Wine registry preference configurable
through Winecfg, not an invented environment-variable override.


## Dependency extension point

Dependency installation remains manual via EXE launch or the typed MSI tool.
The backend exports a `DependencyInstaller` trait and an installer plan enum
with ordinary executable/native installer requests. Future extensions may
prepare an explicitly requested package for the same supervisor, but there
is no dependency catalog, resolver, installer automation, UI or implicit
snapshot. Native configuration tools ignore program-specific/default custom
working directories, DLL overrides and environment variables so they remain
usable for recovery; they retain the selected display, graphics and
prefix-wide synchronization policy.

## Explicit managed deletion (Linux)

The host capability `managed_deletion` exposes these explicit operations.
Both return `true` only after the requested deletion has completed.
The client must display the named target and obtain confirmation first.

```json
{"api_version":1,"id":51,"method":"delete_environment","params":{"environment_id":"env-...","confirmed_name":"Office"}}
{"api_version":1,"id":52,"method":"delete_snapshot","params":{"environment_id":"env-...","snapshot_id":"snapshot-..."}}
```

Environment deletion removes only that owned managed environment directory
(including Wine application data, graphics/runner state) and its catalog row
and saved shortcuts; a metadata-only environment can be deleted without
installing Wine. A changed name returns `environment_changed` to require
fresh confirmation. If there are any internal snapshots or incomplete
snapshot records, `snapshots_exist` advises deleting snapshots individually
first. A snapshot's pending-recovery marker must be resolved, not discarded.
No automatic snapshot, portable backup, component deletion, cleanup of other
environment records, or process termination is performed.

Both operations acquire the exclusive cross-process component-reference gate
before acquiring the original prefix lease (when the environment directory
exists) and checking the matching Wine server non-destructively (`wineserver -w`) for a nonempty prefix. A stale
session marker or graphics transaction returns `recovery_required`. Nested
mounts, foreign ownership, symlinked managed directory roots, and excessive
tree depth/object count are rejected. Wine drive mappings are unlinked as
links; their external targets and external shortcut executables are untouched.
A recognized portable archive inside the target tree returns
`backup_inside_deletion` with its path so it can be moved elsewhere.
Exported backups must be stored outside all managed environment/snapshot/
deletion directories.

Before detaching the single owned directory, the provider durably writes a
transaction marker at `.deletion-pending/<environment-id>/transaction.json`
under the data root and moves the directory on the same filesystem using
`RENAME_NOREPLACE`. The original prefix lease inode moves with it and stays
held. The catalog removal is durably published before prefix data are
discarded; if publication fails and the old record is known still present,
the provider rolls the directory back. Interrupted or uncertain publication
or cleanup leaves identifiable data (possibly partially removed during
cleanup) and a marker; it returns `deletion_pending`. No subsequent launch,
snapshot creation/listing or component removal can silently reuse the affected
directory or discard its component dependencies. Environment deletion
does not delete internal snapshot trees: explicit separate deletion avoids
cross-tree atomicity ambiguity.

An interrupted transaction is not cleaned automatically. Close managers
and Wine, inspect the marker, current catalog and original/staged paths
before taking any recovery action. If publication is known not to have
happened and original path is absent, the retained staged tree can be moved
back without overwriting anything; if publication already happened or
the state is ambiguous, retain/copy the staged data before deciding whether
to recover it. Never remove a pending marker just to bypass the guard.
The cross-process lease coordinates Cellar operations, not arbitrary
external filesystem writers; do not externally modify a managed tree during
deletion.

## Portable environment backups (Linux)

Export/import is a separate explicit local-file operation, not a full
snapshot or a restore over an existing environment. Both use background
tasks and return a `BackupTask` (operation, phase, status, bytes_processed,
environment_id, warnings, error, imported environment on success).

```json
{"api_version":1,"id":41,"method":"export_backup","params":{"environment_id":"env-...","path":"/home/user/Office.cellar"}}
{"api_version":1,"id":42,"method":"import_backup","params":{"path":"/home/user/Office.cellar","name":"Office restored"}}
{"api_version":1,"id":43,"method":"list_backup_tasks"}
{"api_version":1,"id":44,"method":"cancel_backup_task","params":{"task_id":"backup-task-..."}}
```

Export requires an initialized, stopped prefix and takes the same exclusive
prefix lock as snapshots, without creating a snapshot or duplicating the
whole tree. It checks that wineserver is stopped, streams the guarded
snapshot tree to a private temporary file alongside the destination,
rechecks the tree/settings and publishes without overwriting any existing
file. An import verifies a versioned archive's metadata SHA-256 and
ownership-normalized tree digest in a private staging directory before
registering a newly named environment. No executable is launched. Input
must be a regular local file, never a symlink, socket or device. Absolute
record paths, traversal, duplicates, forward or external hardlinks, writes
through symlink parents, special files, unsupported attributes and trailing
data are rejected. Limits: 64 GiB of file payload, 256 MiB metadata,
1,000,000 objects, bounded depth (96 nested directories), 4 KiB paths,
8 MiB metadata frames. Archive V1 is intentionally uncompressed and not
an authenticated signature; only import archives you trust.

The archive preserves Wine prefix content, managed runner binding,
graphics selection/state, launch defaults, prefix-local application
shortcuts, ordinary file modes, nanosecond file/directory modification
times, user extended attributes, internal hardlinks and symlink target text.
UID/GID normalize to the importing user; host-specific POSIX ACLs are
rejected rather than silently assigning another user's rights. Special
permission bits and real/bind-mounted nested filesystems are rejected.
Symlink targets are never traversed to archive external data. Absolute
internal symlinks and shortcut executable/working directory paths are
rebased to the new prefix; external or missing application shortcuts are
omitted and external working directories reset with warnings. External
absolute and relative symlink mappings remain text, so inspect drive
mappings before launching on another host. Wine registry content, opaque
arguments/variables and embedded application paths are not rewritten.
Runner and graphics packages are not included; install the recorded
components if unavailable. Existing environments, files and snapshot
records are never overwritten or imported as part of this archive.

## Explicit local Wine runner import (Linux)

A user who already has a trusted compatible Wine build can use the normal
generic relocatable Linux x86-64 glibc Wine profiles without writing a
component manifest or providing a download URL:

```json
{"api_version":1,"id":46,"method":"import_local_runner","params":{"path":"/absolute/custom-wine.tar.xz","id":"local-wine","version":"11.0-custom","name":"My Wine 11.0"}}
```

The action returns the ordinary asynchronous `InstallTask`. The
`hashing_local_archive` phase reads one bounded regular-file descriptor
(no final symlink following), computes the exact SHA-256 and byte size,
and rewinds that same descriptor. Installation copies and verifies the
pinned bytes and invokes the existing safe archive extraction and generic
runner layout/index checks. Supported filename suffixes are `.tar`,
`.tar.xz`, `.tar.gz`, and `.tar.zst`. Archive data is limited to 1 GiB
compressed and the existing bounded extraction limits. No archive code,
installer script or per-brand bootstrap is executed. The generic Linux
x86-64 glibc WoW64 and multilib profiles are detected during verified
extraction; archives missing either required Windows architecture are
rejected.

Schema-1 HTTPS manifests retain their original fields and behavior:
`artifact.source` defaults to `https` (omitted on serialization), with
required HTTPS `source_url` and `artifact.url`. The local manifest has
`artifact.source: "local"`, an exact SHA-256 and nonzero pinned size, and
**no** `source_url` or `artifact.url`. It is visibly labeled Local archive,
with unspecified license metadata (the actual license remains the user's
responsibility). An explicit local source with a URL is invalid and file
URLs are never downloaded. The original archive path and filename are
not persisted in the metadata; only the installed payload and its pinned
manifest are retained.

Registration occurs only after a complete verified staged layout and
runner integrity index. A successful local version behaves exactly like
other managed versions; a different archive under the same component
ID/version is rejected rather than replacing it. A failure before
verification publishes no new manifest or installed version. If publication
is interrupted after catalog save, the valid pinned but uninstalled record
may remain and the same archive can be reselected.

Install/reverify of a local-only version requires an explicit matching
archive path through `install_component.local_archive`, even after
component removal. An explicit local archive is verified against the
pinned bytes even when its version is already installed. Re-selecting
identical bytes under a different filename is allowed. The checksum pins
identity; it does not establish provenance or safety of an unknown build.
For portable environment restores using a local runner, import/install
the same key and exact archive bytes on the destination host.

### Generic multilib Wine profile

A Linux x86-64 archive with the above standard Wine layout **and**
an actual executable i386 Unix Wine launcher is classified as `glibc-multilib`, not pure
`glibc-wow64`. Local imports detect the exact ABI during verified extraction;
subsequent explicit archive reinstalls must match it. Both profiles may be
staged without executing Wine. The catalog reports a separate
`host_dependency` message when a multilib runner lacks an executable i386
glibc ELF loader at `/lib/ld-linux.so.2`. Such a runner is omitted from
`list_runtimes` and launch is refused. Passing this prerequisite is not a
guarantee that every 32-bit host library is present; install the relevant
distribution Wine dependencies manually. No system packages are installed by
Cellar. This is architecture-based, not a vendor adapter.

Packages declared as pure WoW64 but containing actual native i386 Wine
launchers fail layout validation. Older WoW64 packages may still include
32-bit Unix libraries without those launchers. Install the corrected manifest and explicitly
reselect its distinct runtime ID; existing environment bindings are not silently
rewritten. The old staged component can be removed only when no references remain.

### Duplicate, configuration and external prefix import

The portable task queue also accepts:
```json
{"api_version":1,"id":60,"method":"duplicate_environment","params":{"environment_id":"env-...","name":"Office copy"}}
{"api_version":1,"id":61,"method":"export_config","params":{"environment_id":"env-...","path":"/absolute/office.json"}}
{"api_version":1,"id":62,"method":"import_config","params":{"path":"/absolute/office.json","name":"Office configuration"}}
{"api_version":1,"id":63,"method":"import_external_prefix","params":{"path":"/absolute/foreign-prefix","name":"External copy","confirmed_stopped":true}}
```
All return a typed backup task, observed/cancelled through the existing backup
task API. Duplicate requires a stopped initialized Cellar environment; it
copies the prefix directly into private staging, verifies both trees, rebases
internal shortcuts and paths, and publishes a new identity only on success.
Snapshots are not copied or implicitly created. External shortcuts and
nonportable working directories are omitted with warnings.

Configuration files are bounded strict JSON, separate from portable backup
archives. They contain environment template, exact desired graphics selections,
sync and launch defaults (without a host working directory), but not prefix
files, shortcuts, runner binding or installed package payloads. Import creates
a new unbound profile; missing components must be installed explicitly.
Environment values remain opaque and should be reviewed before launch.

External prefix import copies only the explicitly selected real directory
containing regular Wine registry files. It never launches an external runner,
interprets scripts, scans other prefixes, or follows mapping symlinks. The
operator must stop all foreign Wine processes and confirm this; unlike a
Cellar-managed prefix, its foreign wineserver cannot be independently
supervised. The source and copied content are rechecked before publication.
Internal absolute symlinks are rebased; external mappings remain text for
review. Bottles metadata, when detected inside the selected directory, is
copied as inert data. Bottles/Lutris runner, graphics settings and application
launchers are not translated. The imported prefix is unbound and intended for
compatible system Wine; managed runner adoption of pre-existing prefixes is
not implicit. Untrusted sources, symlink ancestors, overlapping Cellar data (including existing alternate Cellar library internal trees),
special files, unsupported ownership and nested mounts are rejected. Use the owning library’s export or duplicate operation instead of bypassing its lease.

### Direct common prefix configuration

`launch_tool` accepts `{"kind":"windows_version","version":"win10"}`
with a typed version from win11, win10, win81, win8, win7, vista, winxp.
This calls the selected Wine runner's own `winecfg.exe /v VERSION`, not a
host shell or manually edited registry. It runs as an exclusive prefix
session: other programs must stop, including concurrent launch attempts.
The session exit/logs report tool completion; no claimed current Windows
version is inferred, and older Wine versions may reject a value.
Wine configuration remains available to inspect the actual settings.

`configure_prefix` accepts environment_id, runtime_id and operation:

- `{"kind":"inspect"}`
- `{"kind":"add_drive","letter":"D","path":"/absolute/existing/directory"}`
- `{"kind":"remove_drive","letter":"D"}`
- `{"kind":"install_font","path":"/absolute/local/font.ttf"}`
- `{"kind":"remove_font","name":"<exact imported filename from inspect>"}`

All operations require an initialized prefix, idle matching Wine runner,
exclusive prefix lease and no interrupted-session marker. Addition requires
an unused D–Y drive letter, never overwrites a link/file or raw-device
mapping. Unmap removes the symbolic link itself, not its target directory.
A/B/C/Z and raw device links are not modified. A Windows application
can access any host directory explicitly mapped by the user; this is not
a security sandbox. No automatic snapshot or backup is taken.

Local font import accepts bounded regular TTF/OTF/TTC files with a recognized
container signature, copies into the existing ordinary prefix Windows Fonts
directory without overwriting, and identifies the copy by a SHA-256-bearing
basename. Removal requires the exact managed name and matching bytes; no
other fonts or source files are removed. This is a local file import, not
a full font parser or registry installer. Wine/application enumeration
(in particular DirectWrite) may differ; use native Wine tools/manual
installation if registration beyond the directory copy is needed. The
fixture tests verify filesystem safety and do not prove actual font display.

Launch settings include UI presets for `PULSE_LATENCY_MSEC` and
`DXVK_HUD` over the existing per-environment/per-application environment
override map. Inherit removes an override; Unset removes the inherited
variable; explicit values are passed only to the launched application.
Existing custom env values remain editable. These are optional requests,
not guarantees of audio latency or a visible graphics HUD.

### Advanced application launch controls

Launch settings retain their environment/application inheritance. The optional
typed fields `gamescope`, `gamescope_fps`, `dxvk_frame_rate`,
`disable_dxvk`, `disable_vkd3d`, and `disable_nvapi` default to unset.
A per-app boolean false explicitly reverses a true environment default.
Gamescope availability reports only the executable found on host PATH; the
host must provide working drivers and nested Xwayland. When enabled it wraps
only the application command, passing [Gamescope's](https://github.com/ValveSoftware/gamescope/blob/master/src/main.cpp) `-r FPS --` for a positive requested
nested refresh rate, and the child uses Gamescope's nested X11 display rather than the host
Wayland socket. A zero Gamescope rate omits the rate flag (not a guarantee of
uncapped compositor behavior). DXVK frame rate controls `DXVK_CONFIG` on the app command only, using
the upstream `dxgi.maxFrameRate` / `d3d9.maxFrameRate` and newer
`dxvk.maxFrameRate` options ([v2.7.1 config](https://github.com/doitsujin/dxvk/blob/v2.7.1/dxvk.conf)
and [v3.1 config](https://github.com/doitsujin/dxvk/blob/v3.1/dxvk.conf)).
UI 0 requests disabling the built-in limiter (upstream -1). Explicit typed
FPS replaces only conflicting rate keys and unsets the obsolete
`DXVK_FRAME_RATE` variable; other custom DXVK_CONFIG records are preserved.
Absent options preserve env values. Actual rendering and FPS support depends on the installed host tools
and graphics stack.

The per-program DXVK/VKD3D bypass changes the managed DLL load policy from
native to Wine builtin-only on that program and its children; the prefix
DLL files and shared component locks remain unchanged. DXVK bypass forces
both dependent VKD3D and NVAPI off. NVAPI bypass disables its managed DLLs
and sets `DXVK_ENABLE_NVAPI=0`. Programs that need native implementations
may fail under these requests; a runner's builtin implementation is not
guaranteed. The app cannot enable a graphics component which is not selected
in the prefix. Other concurrent applications continue using their own
effective policy. No component removal, replacement, or snapshot occurs.

The optional fields `wrapper`, `pre_launch`, `post_launch` use
`{"kind":"command","executable":"/absolute/trusted/executable",
"arguments":["one argument","literal ; text"]}` or explicit
`{"kind":"disabled"}` to suppress an inherited command. Null/unset inherits,
and defaults are off. Only existing executable regular files are accepted at
launch; they run with the user's permissions and are not sandboxed. Arguments
are literal argv elements; no shell command string is constructed. An
explicit trusted script may itself interpret its arguments. The user wrapper
runs outermost and receives the wrapped launcher pathname plus its arguments
after the specified wrapper arguments. It must exec or wait for its wrapped
process to preserve launcher tracking.

Pre-hook executes once after prefix preparation for that session; nonzero exit
or timeout prevents application launch. Post-hook executes after that session's
tracked launcher exits including nonzero exit, before group member release;
it is not a guarantee that every detached Windows process has finished.
Post nonzero exit or timeout produces a failed session; the application has
already run. Hooks are foreground commands with a 60-second timeout, their
own process group, bounded session logs, and selected working directory.
They receive CELLAR_PREFIX (not Wine's control env). Both are skipped on
session cancellation before execution; running hooks are stopped on
cancellation or group failure. Do not detach/background work from a hook:
detached children may outlive the tracked command. Native recovery/config
tools ignore ordinary app hook/wrapper settings.

Portable backup/template exports omit host commands, and imports/duplicates
clear host wrapper/hook selections (including legacy files containing those
fields). Review imported settings and explicitly reselect trusted local
executables. No arbitrary host script is activated from imported
configuration metadata.

Fixture verification uses the actual stdio core IPC and simultaneous
launches but not a real Gamescope compositor or real Windows GPU workload.
Real host driver and compositor behavior and application-level builtin
graphics fallback still require separate testing.

### Explicit storage roots and space-saving snapshots

The Linux manager and CLI use the same private data root. To open another
library, Settings → Storage directories opens a separate manager process with
`--data-dir`; the current library and daemon remain unchanged. The launcher
can also be invoked directly with an absolute `--data-dir` path, and native
desktop entries pin their library's root. The native validation entry points:
```sh
wine-cellar-core --cli --data-dir /current/library --json storage current
wine-cellar-core --cli --data-dir /current/library --json storage prepare /other/library
```
The latter accepts an owned, non-shared empty directory (or creates its final
directory under an existing real parent), or validates an existing Cellar
library; it rejects symlinks, overlapping roots, and unrelated nonempty
directories. It does not move or remove anything from either library. This
is an alternate whole-library root, not automatic per-prefix relocation. Export destinations must be outside managed internal trees of any recognized Cellar library.

Ordinary stopped-prefix copying (including duplicate, snapshot create and
restore) attempts native Linux FICLONE on fresh independent file inodes and
falls back to a verified byte copy when the filesystem does not support it.
The source is hashed and the complete destination is independently verified.
The ordinary snapshot format, including existing v1 manifests, is unchanged.
The explicit snapshot modes are:

```json
{"api_version":1,"id":64,"method":"create_snapshot","params":{"environment_id":"env-...","name":"Require COW","require_reflink":true}}
{"api_version":1,"id":65,"method":"create_snapshot","params":{"environment_id":"env-...","name":"Incremental","incremental_base":"snapshot-..."}}
```

Strict COW requires FICLONE for every nonempty file and cancels publication if
that operation is unsupported; it does not fall back silently. Filesystem
copy-on-write preserves independent inodes, sharing only unchanged extents.
The amount of physical space saved depends on the filesystem and later writes.

Incremental mode is independent of FICLONE support. Select an existing
completed snapshot in the same environment. Cellar verifies the base tree,
copies the current stopped prefix into private staging, and replaces only
unchanged singly-linked staged files with hardlinks to matching files in the
verified internal snapshot (same relative path, bytes, owner/group,
permissions, mtime and xattrs). It never links a live prefix inode and never
merges separate intra-tree hardlink groups. Base, staged, and live tree
digests must still match before publication. The task reports reused logical
file bytes, not an estimate of physical blocks saved. Staging can temporarily
require the space for a full copy; final retained data avoids those duplicate
allocated inodes. The resulting snapshot is a complete normal v1 tree,
independently restorable even after deleting the base. Restore copies to
fresh live inodes; the manager does not edit internal snapshot file contents.
Do not manually edit internal snapshot directories: shared snapshot file
contents may be affected together and checksum checks will reject damage.
There is no automatic snapshot, scheduling, deletion, or migration.


## PocketNT Alpha (Linux only)

Separate runtime family with fixed engine binding and isolated Bottle records.
`list_engines` returns descriptors including `engine`, `label`,
`stage`, `available` and `environment_format`. Hello advertises
`pocketnt_engine` when an optional host adapter is registered. These
are discovery hints, not claims of successful Windows initialization.
Requests use the existing API envelope. No Wine prefix or runner operation
accepts PocketNT IDs. See [POCKETNT_ALPHA.md](POCKETNT_ALPHA.md).

| Method | Parameters | Result |
| --- | --- | --- |
| `pocketnt_overview` | none | version, architecture, installed, page_size_supported, download_url, bottles |
| `pocketnt_create` | name | Bottle record (id, name, engine=pocketnt) |
| `pocketnt_install` | optional local_archive (absolute path); null downloads pinned official package | overview |
| `pocketnt_launch` | bottle_id, mode (desktop or console), optional executable, arguments array | overview |
| `pocketnt_logs` | bottle_id | bounded launcher and upstream kernel log text |

Desktop setup is upstream's interactive flow, not a silent Windows installer.
Console mode requires initialized rootfs. Desktop EXEs are absolute host file
paths; program argument vectors are supported in console mode, not desktop
mode. Launch status is the owned launcher status, not enumeration of NT
descendants. No cross-engine conversion, automatic snapshots, or Windows
process force-termination is offered by the Alpha.
