# Local core protocol (v1, experimental)

The Flutter Linux manager creates a child Rust core over inherited stdin/stdout.
No network service, shell, root or runtime downloads are involved. The client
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
checks executable paths without executing candidates. Linux display selection
is an independent provider; explicit input/audio adapters and persistent
lifecycle reattachment are not implemented. No Android/macOS adapter is claimed.


## M1 Linux sessions

Start a launch by selecting a discovered runtime and an existing environment.

```json
{"api_version":1,"id":5,"method":"start_session","params":{"environment_id":"env-...","runtime_id":"system-wine","executable":"/absolute/program.exe","arguments":["one literal argument"],"display":"auto","wine_debug":"fixme-all"}}
{"api_version":1,"id":6,"method":"list_sessions"}
{"api_version":1,"id":7,"method":"session_logs","params":{"session_id":"session-...","after":0}}
{"api_version":1,"id":8,"method":"stop_session","params":{"session_id":"session-...","mode":"graceful"}}
```

The launch call returns immediately with a session in `preparing`. The
supervisor initializes a private prefix on its first run, starts Wine with
literal arguments, and waits for the prefix's wineserver to terminate before
releasing its advisory lock. Error details are included in the session.
`display` is optional: auto prefers Wayland if present, otherwise X11 or
headless; explicit `wayland` or `x11` requires a detected host session.
This is not evidence of GPU compatibility. An explicit force-stop request
uses the matching wineserver scoped to the selected cellar prefix and kills
only an owned (unreaped) child process group if necessary. Graceful stop
requests Wine's end-session command, and may require another explicit force
request if applications refuse to exit.

`session_logs` returns bounded, sequenced stdout/stderr/core chunks and
`dropped_before`; poll with the last received sequence. The process list
tracks the host commands started by the supervisor, not all Wine/Windows
processes. The manager does not auto-upload logs. One active session per
prefix, at most eight concurrent sessions and 32 retained records. A normal
UI pipe disconnect allows the core to finish existing sessions without killing
applications. New UI reconnection, persistent log store, and crash/orphan
reconciliation remain future work.
