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
This is a request/response prototype; typed event streams and cancellation are M1+.

Environment metadata is schema-versioned, atomically installed and protected by
an advisory catalog lock. Linux defaults to `$XDG_DATA_HOME/wine-cellar` or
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
processes are terminated through the identity-checked process probe. A normal UI disconnect leaves the private daemon alive while sessions run. Persistent logs/history across daemon exit and full crash/orphan reconciliation remain future work.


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

The core migrates schema 1 through 4 environment catalogs on read, saving schema 5 on the next mutation. Schema 5 adds optional launch defaults, application overrides and prefix synchronization preferences alongside existing DXVK/VKD3D locks. The application list is local-only and contains the chosen absolute
path and launch parameters; removing an entry does not touch application files.

```json
{"api_version":1,"id":9,"method":"list_applications"}
{"api_version":1,"id":10,"method":"register_application","params":{"name":"Office","launch":{"environment_id":"env-...","runtime_id":"system-wine","executable":"/absolute/office.exe","arguments":[],"display":"auto"}}}
{"api_version":1,"id":11,"method":"launch_application","params":{"application_id":"app-..."}}
{"api_version":1,"id":12,"method":"remove_application","params":{"application_id":"app-..."}}
```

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
This is not a complete daemon-crash recovery mechanism.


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

Only compatible host targets are installable; exact declared dependencies
must already be installed and declared conflicting versions are rejected.
Registration and installation of distinct nonconflicting versions are separate.
Workers have typed queued/running/succeeded/failed/cancelled status, phase
and progress. Cancellation deletes temporary staging, never an already
published version. Maximum two installs at once; active installation also
keeps the local daemon alive when the UI is detached. History is in memory.

Artifact archive maximum 1 GiB; unpacked payload maximum 3 GiB, maximum
65,536 files/directories and 48 path components. Tar, tar.gz and tar.xz
support regular files, directories and validated payload-internal symlinks
and hardlinks. Absolute/traversal paths, special files, escaping/dangling
links, duplicate files, PAX extensions, malformed/duplicate/orphaned GNU long-path metadata and oversized XZ dictionaries are rejected (128 MiB decoder memory limit). GNU long pathname/link records are bounded to 4,097 bytes including the NUL terminator and undergo the same path/link safety checks as normal tar entries.
Setuid/setgid permissions are discarded. Extraction uses a private staging
directory, verifies and syncs its files before atomic rename under the store
lock. Installation alone never executes or activates a component. DXVK and VKD3D-Proton have explicit, separate per-environment activation providers. Managed Wine runners have a separate Linux runtime provider. Component removal and dependency activation remain later work.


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
applied/transaction graphics state, runner bindings, unbound application
shortcuts, all retained snapshot manifests and their actual applied graphics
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


## Managed Wine runner versions (Linux x86-64 glibc WoW64)

The built-in catalog pins Wine 10.0 and 11.0 from Kron4ek/Wine-Builds. Install
with the existing `install_component` API (HTTPS or the exact local archive).
A supported `runner` has target `linux/x86_64/glibc-wow64` and one relocatable
layout containing `bin/wine`, `bin/wineserver`, and the WoW64 lib/wine trees.
The two executables must be x86-64 ELF executable files within that payload.
Verified archive extraction creates a deterministic full-tree SHA-256 index
covering relative paths, ordinary mode bits, regular-file contents, directory
entries and internal symbolic-link targets. Older unindexed staged runners
must be reverified against their exact trusted archive; a changed payload is
not silently overwritten.

`list_runtimes` includes named installed managed runners with IDs of the form
`managed-<sha256>` (digest of the exact component key and upstream artifact
SHA-256), alongside the existing system IDs. The list checks the supported
layout and index metadata without running Wine. `start_session` resolves the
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
for bound prefixes. The same ID must be used for later direct launches, including across core restarts. A different ID (including system Wine) fails with `runner_locked` before any prefix operation; managed saved shortcuts resolve the current environment binding after an explicit direct switch, migration or rollback; adopting a
previously initialized or interrupted unmanaged prefix fails with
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
1,000,000 objects, depth 96 and 256 snapshot records per environment. No
compression, automatic deletion or portable archive importer is implemented.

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
space for an additional copy and may retain sizeable recovery data.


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
in catalog schema 5. Ordinary edits do not create prefix snapshots or change
Wine registry data. All settings are optional and schema 4 and earlier
catalogs continue to launch with prior behavior.

```json
{"api_version":1,"id":31,"method":"set_launch_settings","params":{"environment_id":"env-...","sync":"runner_default","settings":{"working_directory":"/home/user/games","environment":{"DXVK_HUD":"fps","MANGOHUD":"1"},"dll_overrides":{"winhttp":"native_builtin"},"gpu":"mesa_discrete"}}}
{"api_version":1,"id":32,"method":"update_application_settings","params":{"application_id":"app-...","settings":{"working_directory":"","environment":{"MANGOHUD":null},"dll_overrides":{"winhttp":null},"gpu":"default"}}}
```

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
