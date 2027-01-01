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
`--data-dir` for isolated testing. Profiles do not initialize a Wine prefix.
Runtime discovery checks executable paths but intentionally does not run them.
Display, input, audio, process and lifecycle services report unavailable until
implemented. No Android/macOS adapter is claimed yet.
