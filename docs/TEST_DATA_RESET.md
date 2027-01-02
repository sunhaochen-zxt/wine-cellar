# Offline test data reset (Linux)

Close **all** Wine Cellar windows and Windows applications first. The native
manager can remain idle for up to 30 seconds after the UI closes; wait for it
to exit. The reset will not forcibly stop a Wine or PocketNT session.

From the extracted preview directory:

```sh
./cleanup-test-data.sh
```

The tool previews the default Wine Cellar library, isolated Alpha library, and
libraries registered when the manager opens them (including alternate disks).
If a pre-existing library was created by an older version and is not listed,
specify its exact absolute path. Explicit paths replace the automatic list:

```sh
./cleanup-test-data.sh "/mnt/another disk/WineCellarTests" "$HOME/.local/share/wine-cellar-pocketnt-alpha"
```

Check paths, logical bytes, unavailable disks, and preserved files. Type
`DELETE TEST DATA` exactly only if all listed managed data should be erased.
There is no automatic cleanup, no automatic backup and no disk-wide search.
Unavailable devices are reported, not claimed cleaned; reconnect them and
run the command again. Applications, Wine/PocketNT Bottles, downloaded
runners/components, component caches, snapshots, and session history in the
recognized libraries are in scope. Recognized desktop entries belonging to
the selected libraries are also removed. CLI JSON preview and exact-token
confirmation are available under `storage cleanup-preview` and
`storage cleanup-confirm`.

The directory itself, its tiny ownership/lock files, preferences, the manager
binaries, unrelated files, exported backups, external drive targets, external
EXEs/MSIs, other Wine installations and data written by Windows software
outside known managed directories are **not** deleted. A Wine program can
write through a drive mapping; Wine Cellar cannot reliably identify ownership
of arbitrary files it wrote elsewhere. Symlinks are never traversed and
mounted descendants, non-owned trees, embedded portable backups, active or
unverifiable sessions, and pending deletion data prevent cleanup. Unexpected
interrupted cleanup stages require inspection rather than automatic retry.

All selected accessible libraries are preflighted before detaching anything.
Cleanup takes daemon, catalog, component and per-environment/provider locks.
No system-wide installer, package manager, sudo, or arbitrary `rm -rf` is used.
