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

Dynamic colour is a transitive platform plugin. The Linux desktop presently
uses its stable burgundy palette rather than querying the system accent.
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
