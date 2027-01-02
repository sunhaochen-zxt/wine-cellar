# UI design and Material 3 Expressive

Wine Cellar uses Flutter with official `material_ui` and the MIT-licensed
`material_3_expressive` 1.2.5 package. Dependencies are pinned in
`app/pubspec.lock`. The expressive widgets live behind the adapters in
`app/lib/cellar_expressive.dart`: responsive navigation, primary actions,
the engine picker, interactive Bottle cards and transfer progress. Ordinary
Material widgets still handle the dialogs and controls that already work.
The existing application theme supplies colour and typography to the adapters.
No runtime, Wine prefix or PocketNT lifecycle behavior depends on the UI kit.

The Wine and PocketNT tabs are parallel, with mutually exclusive Bottle
formats. A Wine-only core does not show PocketNT. Use the same UI service
contracts on future platform implementations; the Windows program display
remains independent of Flutter.

The desktop Wine workspace uses a master/detail layout when the available
content width reaches 980 logical pixels: the Bottle list and selected
Bottle scroll independently, with a highlighted selected row. Narrow windows
retain the separate detail page and back action. Resizing preserves selection
and search; changing engines remains explicit. Bottle actions use continuous
Material surface groups, with larger corners at the group edges and no
individual outlines. PocketNT follows the same list/detail hierarchy and action groups, with only capabilities provided by the PocketNT engine.

Dynamic colour uses the existing pinned platform plugin directly. Android's
system core palette and a supported desktop accent generate coherent tonal
surfaces; when unavailable the fallback seed is cool teal. Only appearance
changes, never settings, runner choices, or capabilities. Google Messages
and Wallet were visual references for layered tonal surfaces, rounded sheets
and pills, minimal borders, prominent primary actions, and connected rows.
Flutter's ordinary native build generates the plugin registrant; local
preview packaging must supply a fresh native launcher and the linked
dynamic-colour library, with matching Flutter assets and dependency notices.
Do not reuse the old launcher from before this dependency was added.

## Local validation

```sh
cd app
flutter pub get --offline --enforce-lockfile
flutter analyze
flutter test
```

Set `WINE_CELLAR_TEST_CORE` to a built Linux release core to exercise real IPC.
Optional rendered captures from the same widgets, with illustrative fixtures,
are produced by `test/ui_capture_test.dart` when `WINE_CELLAR_CAPTURE_DIR`
is set. No hosted CI is needed. The compact view can be covered at 390px and
the expanded desktop layout at 1280px.

The application uses Solar SVG icons by 480 Design (CC BY 4.0).
Ordinary navigation and actions use Line Duotone; selected navigation and
larger Bottle/category badges use Bold Duotone. Both retain the original
opacity layers while applying the current Material theme color. A pinned
Iconify archive is used to regenerate 84 local SVGs; no online icon service
is needed at runtime. The attribution and license are in `app/assets/icons/`.
Bottle creation and backup import remain one connected pair of equally sized
controls; the count is plain list metadata.

## Session diagnostics and support reports

The Wine Sessions list shows only executable names and states, with
active sessions first. Selecting a row opens a separate detail page with
runner, Bottle, full path, host PID metrics, diagnostic controls, and
applicable stop actions. Opening a newly launched program returns to the
compact list. Logs are requested only after entering the detail page and
selecting a summary or raw view. The actual core session state and exit
code remain the source of truth: an application returning non-zero is flagged without
assuming it crashed; a warning or an `err:` message alone does not mark a
successful session failed. Known core error codes get readable headings.
For blocked operations, the brief notification includes a Details action with
the full error and code; long messages do not fill the workspace.

The summary reconstructs pipe chunks by source and stream, groups identical
recognized errors or warnings (including Wine thread-ID variants), and shows
at most five distinct observations with counts. Ordinary stdout, Wine
`fixme:`/trace output, and unclassified stderr remain available in View logs
rather than being interpreted as failures. Classification is deliberately
conservative and does not diagnose every possible runtime failure. The raw
view stays separately scrollable and copyable. Copy diagnostic report adds
the session, Bottle, runner, executable, status, recorded exit code,
structured error, and retained raw transcript. No upload is automatic.
Reports can contain private paths and program output; review before sharing.

The underlying capture/retention policy remains unchanged (256 Wine log
entries and bounded PocketNT log tails). A notice identifies lost earlier
Wine entries; the UI does not promise unlimited or byte-exact logs. PocketNT
keeps its separate log dialog and compact operation errors.

## Bottles interaction reference

The official [Bottle detail layout](https://github.com/bottlesdevs/Bottles/blob/main/bottles/frontend/ui/details-bottle.blp)
separates daily launch and shortcuts from settings, process tools and
maintenance. The official [component settings](https://github.com/bottlesdevs/Bottles/blob/main/bottles/frontend/ui/details-preferences.blp)
make per-environment component selection distinct from global downloads.
Wine Cellar follows this interaction structure in its own Material UI:
shortcuts and launch remain primary, Wine's Bottle tools open a session
list scoped to that Bottle, and the global session destination can show
all sessions. PocketNT shows only its actual upstream launch, rootfs,
console and log capabilities. No Wine-specific component controls are
presented as supported by PocketNT.

Launch defaults use grouped, collapsible settings: component/runner,
display and graphics, performance, compatibility and paths, and advanced
launch control. Advanced fields retain their values when collapsed; no
option changes simply because a group was opened or closed. See
[Bottles settings comparison](BOTTLES_SETTINGS_REVIEW.md) for tracked
capability gaps rather than adding non-working switches.

## Program library and icons

The Wine library can search shortcut names, executable paths and Bottle names,
and sort by name, Bottle, or most recently added. A shortcut can be added from
the library directly, with a Bottle explicitly chosen first if multiple eligible
Bottles exist. The Linux EXE path field offers a native GTK local-file chooser;
choosing/cancelling a file never launches it. Existing text entry remains
available, including when an old runner has no picker channel. The chooser's
optional MSI filter is used by the local dependency-file flow. Android SAF
content-URI selection/import requires an Android-specific implementation.

The Linux UI displays standard Windows EXE/DLL PE icon resources and standalone
ICO resources without loading or executing Windows code. Discovered Start Menu
shortcuts retain their optional icon path and resource index. Local extraction
uses bounded resource reads on a worker isolate, supports PNG and uncompressed
BITMAPINFOHEADER icons (1/4/8/24/32-bit), and leaves a generic icon for missing,
corrupt, unsupported or unreadable resource formats. PNG animation and ancillary
metadata are not interpreted. Icons are cached in memory by path, index, file
size and modification time. A changed executable drops its former shortcut icon;
portable backups only rebase icons verified to be managed files in the restored
prefix, dropping outside or symlink targets instead.
