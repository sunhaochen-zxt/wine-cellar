# Installed program discovery (Linux)

In **Library → Discover installed programs**, select an environment and
explicitly click **Refresh Start Menu**. This scans the stopped prefix's
common and per-user Start Menu Programs directories (modern AppData and
legacy user Start Menu). It does not initialize uninitialized prefixes,
launch a program, scan arbitrary host drives, watch files automatically,
or modify saved shortcuts. A saved shortcut remains even if its LNK is
deleted or its target is absent at a later refresh.

- **Add** requires a separate confirmation, a name and a selected available
  Wine runner (or the prefix's bound managed runner). It rechecks the link's
  identity and revision before saving a typed EXE path, literal argument
  vector and optional working directory. It never overwrites an existing
  shortcut. Equivalent saved shortcuts are indicated.
- **Ignore** hides that discovery from the default results, without deleting
  the LNK, application or saved shortcut. Enable **Show ignored** and
  **Unignore** to show it again. Ignored IDs are hashes of prefix-relative
  LNK paths, retained in catalog schema 7 and portable environment metadata;
  older catalogs/backups without these IDs remain readable.
- Link name, executable, arguments, description, working directory, and
  a safe local icon path/index are discovered where supported. Icons are
  metadata only: no extraction, loading or external icon lookup is done.

The reader implements the local-file subset of Microsoft's
[Shell Link binary specification](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-shllink),
including [LinkInfo](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-shllink/6813269d-0cc8-4be2-933f-e96e8e3412dc)
and [StringData](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-shllink/17b69472-0f34-4bcf-b290-eccdb8de224b). It also accepts Wine's counted terminal NUL in StringData (see its [IShellLink implementation](https://github.com/wine-mirror/wine/blob/master/dlls/shell32/shelllink.c)).
Arguments follow ordinary Microsoft
[CRT argument quoting](https://learn.microsoft.com/en-us/cpp/c-language/parsing-c-command-line-arguments)
without shell or environment expansion. The target must be a local direct
EXE under managed `drive_c` (C: only), with an MZ signature; relative paths
are resolved against the Start Menu link location, never outside drive_c.
Directory descriptors and no-follow opens prevent following symlinked
directory entries/files; nested real/bind mounts are refused. Unknown
Windows ANSI code pages are not guessed (ASCII or Unicode fields only).
Network targets, MSI advertised shortcuts, item-ID-list-only shortcuts,
environment-variable redirects, elevated/indirect command launchers,
unsupported or missing targets and unsafe working directories are skipped.
A report distinguishes skipped links and scan limits. Limits include
512 links, 256 KiB per link, 16 MiB total reads, 8192 traversed entries,
16 directory levels, 100,000 path lookup inspections and a 2 MiB report.
The shared component-reference gate plus original prefix lease exclude
Cellar mutations and active managed sessions during scan/add. External
applications are not controlled by this lease; it is not a security sandbox.

Typed IPC examples:

```json
{"api_version":1,"id":1,"method":"discover_programs","params":{"environment_id":"env-..."}}
{"api_version":1,"id":2,"method":"ignore_discovered_program","params":{"environment_id":"env-...","program_id":"<id from report>","ignored":true}}
{"api_version":1,"id":3,"method":"add_discovered_program","params":{"environment_id":"env-...","program_id":"<id from report>","revision":"<revision from report>","name":"Office","runtime_id":"system-wine"}}
```

The fixture test `cargo test --locked --test program_discovery` uses
actual stdio IPC and handcrafted binary links to validate Unicode, literal
arguments, safe paths, filtering, ignore persistence, stale-link rejection,
and absence of execution.

## Real Wine smoke test

On a disposable Linux VM with an already initialized managed test prefix,
compile the fixture using MinGW-w64. Copy its executable into that prefix's
C: drive so Wine generates a local-volume link rather than a Z: drive link:

```sh
x86_64-w64-mingw32-gcc -O2 -municode core/tests/fixtures/create_start_menu_link.c \
  -o /tmp/create_start_menu_link.exe -lole32 -luuid -lshell32
# DATA and ENV identify the disposable prefix; RUNTIME is its selected runtime ID.
mkdir -p "$DATA/environments/$ENV/prefix/drive_c/CellarFixture"
cp /tmp/create_start_menu_link.exe "$DATA/environments/$ENV/prefix/drive_c/CellarFixture/"
xvfb-run -a scripts/smoke-program-discovery.py core/target/release/wine-cellar-core \
  "$DATA" "$ENV" "$RUNTIME" "$DATA/environments/$ENV/prefix/drive_c/CellarFixture/create_start_menu_link.exe"
```

The Windows fixture calls IShellLinkW/IPersistFile to create
`Cellar Discovery Fixture.lnk` in the real Wine user's Programs directory,
then exits. The driver waits until the original session releases its lease,
discovers and verifies the local executable, working directory, literal
argv and icon metadata, confirms the saved shortcut catalog is unchanged,
and prints `REAL_WINE_PROGRAM_DISCOVERY_PASS`. It never launches the
discovered LNK. The real Wine smoke is opt-in; normal test execution does
not run Wine.

For minimal guests without Python, build and run the equivalent Rust driver
(the same arguments and success marker):

```sh
cargo build --release --locked --manifest-path core/Cargo.toml --example linux_program_discovery_smoke
xvfb-run -a core/target/release/examples/linux_program_discovery_smoke \
  core/target/release/wine-cellar-core "$DATA" "$ENV" "$RUNTIME" \
  "$DATA/environments/$ENV/prefix/drive_c/CellarFixture/create_start_menu_link.exe"
```

Actual Debian 13 QEMU validation on managed Wine 10.0 WoW64 succeeded:
the COM fixture created the real Start Menu LNK and exited 0. The final
core discovered the exact local executable, working directory and icon
path/index, and preserved all four literal arguments, including an empty
argument and shell metacharacters. The saved application catalog remained
unchanged. REAL_WINE_PROGRAM_DISCOVERY_PASS and
GAPS_FINAL_GUEST_EXIT=0 were recorded. No discovered program was
automatically executed.

The scan also returns a bounded list of skipped shortcuts with a reason
and their prefix-relative source. A skipped document/help link, missing
target, malformed link or unsafe path does not mean the runner is
incompatible. An installer that never creates an LNK cannot be discovered
by this scan; the user may still select its installed EXE directly.
