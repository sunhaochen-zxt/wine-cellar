// SPDX-License-Identifier: GPL-3.0-only
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:wine_cellar/core/models.dart';
import 'package:wine_cellar/launch_settings_dialog.dart';

void main() {
  test(
    'Advanced launch settings wire format round-trips trusted command argv',
    () {
      final settings = LaunchSettings(
        gamescope: true,
        gamescopeFps: 90,
        dxvkFrameRate: 60,
        disableDxvk: true,
        wrapper: const HostCommandSetting.command('/tmp/wrapper', [
          'literal ; token',
        ]),
        preLaunch: const HostCommandSetting.disabled(),
        postLaunch: const HostCommandSetting.command('/tmp/post', ['']),
      );
      final round = LaunchSettings.fromJson(settings.toJson());
      expect(round.gamescope, true);
      expect(round.gamescopeFps, 90);
      expect(round.disableDxvk, true);
      expect(round.wrapper!.arguments, ['literal ; token']);
      expect(round.preLaunch!.toJson(), {'kind': 'disabled'});
      expect(round.postLaunch!.arguments, ['']);
    },
  );

  testWidgets('Advanced launch UI edits app-only graphics and frame rate', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1400, 1200));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    LaunchSettings? result;
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => Scaffold(
            body: FilledButton(
              onPressed: () async {
                final value =
                    await showDialog<
                      (LaunchSettings, SyncPreference?, String?)
                    >(
                      context: context,
                      builder: (_) => const LaunchSettingsDialog(
                        title: 'Advanced test',
                        settings: LaunchSettings(),
                      ),
                    );
                result = value?.$1;
              },
              child: const Text('Open'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('Open'));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Advanced launch control'));
    await tester.tap(find.text('Advanced launch control'));
    await tester.pumpAndSettle();
    final dxvk = find.text('DXVK');
    await tester.ensureVisible(dxvk);
    await tester.tap(dxvk);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Disable DXVK for this launch').last);
    await tester.pumpAndSettle();
    final fps = find.widgetWithText(TextField, 'DXVK FPS cap');
    await tester.ensureVisible(fps);
    await tester.enterText(fps, '75');
    await tester.tap(find.text('Save settings'));
    await tester.pumpAndSettle();
    expect(result?.disableDxvk, true);
    expect(result?.dxvkFrameRate, 75);
  });
  test('Android typed translator wire roundtrip', () {
    final original = const LaunchSettings(
      android: AndroidLaunchSettings(
        box64Mode: Box64Mode.conservative,
        box64MaxCpu: 0,
        box64LogLevel: 2,
      ),
    );
    final copy = LaunchSettings.fromJson(original.toJson());
    expect(copy.android?.box64Mode, Box64Mode.conservative);
    expect(copy.android?.box64MaxCpu, 0);
    expect(copy.android?.box64LogLevel, 2);
  });
  testWidgets(
    'Android settings hide desktop-only controls and retain useful typed options',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(1400, 1200));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      (LaunchSettings, SyncPreference?, String?)? result;
      await tester.pumpWidget(
        MaterialApp(
          home: Builder(
            builder: (context) => Scaffold(
              body: FilledButton(
                onPressed: () async {
                  result =
                      await showDialog<
                        (LaunchSettings, SyncPreference?, String?)
                      >(
                        context: context,
                        builder: (_) => const LaunchSettingsDialog(
                          title: 'Android settings',
                          androidHost: true,
                          sync: SyncPreference.fsync,
                          settings: LaunchSettings(
                            gamemode: true,
                            gamescope: true,
                            gpu: GpuPreference.nvidiaPrime,
                          ),
                          capabilities: [
                            Capability(
                              'android_box64_settings',
                              true,
                              'packaged',
                            ),
                          ],
                        ),
                      );
                },
                child: const Text('Open'),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('Open'));
      await tester.pumpAndSettle();
      for (final desktop in [
        'MangoHud',
        'GameMode',
        'Gamescope',
        'GPU preference',
        'PulseAudio latency',
        'DXVK HUD',
        'Advanced launch control',
        'NVAPI',
        'FSync (request)',
      ]) {
        expect(find.text(desktop), findsNothing);
      }
      expect(find.text('Environment variables'), findsOneWidget);
      expect(find.text('DLL overrides'), findsOneWidget);
      await tester.ensureVisible(find.text('Box64 translation mode'));
      await tester.tap(find.text('Box64 translation mode'));
      await tester.pumpAndSettle();
      await tester.tap(
        find.text('Conservative translation (experimental)').last,
      );
      await tester.pumpAndSettle();
      final cpu = find.widgetWithText(TextField, 'Box64 exposed CPU count');
      await tester.ensureVisible(cpu);
      await tester.enterText(cpu, '4');
      await tester.tap(find.text('Save settings'));
      await tester.pumpAndSettle();
      expect(result?.$1.android?.box64Mode, Box64Mode.conservative);
      expect(result?.$1.android?.box64MaxCpu, 4);
      expect(result?.$1.gpu, isNull);
      expect(result?.$1.gamemode, isNull);
      expect(result?.$2, SyncPreference.runnerDefault);
    },
  );
}
