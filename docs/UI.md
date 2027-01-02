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
individual outlines. PocketNT retains its independent existing management view.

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
