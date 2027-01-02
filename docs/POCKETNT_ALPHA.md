# PocketNT engine — Linux Alpha

Wine Cellar manages two distinct runtime families. Existing Wine environments
remain Wine prefixes. A PocketNT Bottle has its own fixed `pocketnt` engine ID
and private Windows rootfs; it does not enter the Wine catalog, runner switch,
snapshot or prefix mutation paths. No cross-engine conversion is offered.
The parallel Wine and PocketNT tabs in Bottles call the same private JSON-Lines
core/daemon through their independent runtime interfaces.
The official native desktop owns the Windows session, setup, display, and audio.
This Alpha tracks the desktop/console launcher locally and exposes its output
and the upstream per-Bottle kernel log. It has no automatic migration, snapshot,
Windows process enumeration or forcibly killing an entire NT session.

- Linux x86-64 package; backend also recognizes ARM64 official runtime catalog.
- PocketNT 0.6.3 official archive is downloaded only on explicit request or
  imported from a local file. Both architecture-specific SHA-256 and byte
  lengths are pinned. No PocketNT source code or binaries are vendored in
  Wine Cellar. The archive is published atomically after verification; its
  original GPL-3.0 licenses and notices remain intact.
- Windows rootfs is not shipped. Upstream desktop asks the end user to accept
  Microsoft terms and obtain Windows; do not auto-accept them. It needs about
  14 GB free during setup including a 6.4 GB download and 4 KiB memory pages.
- See [official Linux documentation](https://pocketnt.com/docs/linux) for
  platform requirements. PocketNT's own desktop is independent from Flutter.
  Use only trusted Windows apps: the host filesystem is accessible.

## Try the Alpha

Extract the package and run `./start-pocketnt-alpha.sh` (isolated test data
directory, avoids contacting an older Wine Cellar daemon). In Bottles choose
PocketNT · Alpha, download/locally import the official archive, create a
PocketNT Bottle, then Initialize Windows. Finish the upstream interactive
setup. Open desktop or Run EXE (absolute host path); Test console runs
`cmd.exe /c ver` after initialization. View logs for the launcher and NT
kernel. Close the upstream desktop to end its session. The original Wine
manager remains available in the same app; old default-storage Wine Bottles
are untouched by the isolated Alpha profile.

The host-side API smoke test imports the official x64 release and checks
its actual desktop --version, the two distinct roots, rejection of the
uninitialized console and Wine operations on PocketNT IDs. Real Microsoft
Windows execution must be verified by a licensed end user. No Windows
image was downloaded or license accepted in the development computer.

## Bottle management and deletion

The PocketNT tab uses the same Bottle list, desktop master/detail layout
and compact Bottle detail navigation as Wine. The separate detail exposes
only supported actions (Windows root location, desktop/EXE, console test,
diagnostic log tails, and deletion); Wine-specific runner switching,
graphics and snapshots remain absent.

For deletion, open a stopped PocketNT Bottle and choose Maintenance →
Delete Bottle. Confirm its name; this removes the managed Windows rootfs,
installed programs, local state and log files. Other Bottles, the shared
PocketNT runner, external symlink targets and portable backups are not
deleted. The manager never stops a process as a side effect of deletion.
Deletion acquires the Bottle's exclusive launch lease, checks matching
live legacy launcher root arguments and directory identity, then uses
the shared durable staged-deletion transaction. A nested mount, foreign
ownership, a backup in the managed tree or interrupted deletion is a
blocker; inspect the reported path before retrying. Managed launches
inherit the lease into the launcher, protecting deletion after a manager
crash while that descriptor remains open. Upstream descendants can close
inherited descriptors and manually launched external PocketNT processes
are not fully tracked; always close the upstream desktop before deleting.
