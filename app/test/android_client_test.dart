// SPDX-License-Identifier: GPL-3.0-only
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:wine_cellar/main.dart';
import 'package:wine_cellar/cellar_expressive.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:wine_cellar/core/android_client.dart';
import 'package:wine_cellar/core/models.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  const channel = MethodChannel('org.winecellar.app/core');
  final messenger =
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  tearDown(() => messenger.setMockMethodCallHandler(channel, null));

  test(
    'Android uses shared typed JSON protocol with literal Unicode',
    () async {
      final calls = <Map<String, dynamic>>[];
      messenger.setMockMethodCallHandler(channel, (call) async {
        if (call.method == 'configDirectory') return '/private/config';
        expect(call.method, 'call');
        final request =
            jsonDecode(call.arguments as String) as Map<String, dynamic>;
        calls.add(request);
        return jsonEncode({
          'api_version': 1,
          'id': request['id'],
          'status': 'ok',
          'result': request['method'] == 'hello'
              ? {
                  'platform': 'android',
                  'architecture': 'aarch64',
                  'capabilities': [],
                }
              : {
                  'id': 'env-1',
                  'name': request['params']['name'],
                  'template': 'gaming',
                },
        });
      });
      final client = AndroidCellarClient(channel: channel);
      expect(await client.configDirectory(), '/private/config');
      expect((await client.hello()).platform, 'android');
      final bottle = await client.createEnvironment(
        '测试 🍷',
        EnvironmentTemplate.gaming,
      );
      expect(bottle.name, '测试 🍷');
      expect(calls.map((v) => v['id']), [1, 2]);
      expect(calls.last['params']['name'], '测试 🍷');
      await client.close();
      await expectLater(client.hello(), throwsA(isA<CellarException>()));
    },
  );

  test(
    'Android reports unsupported and rejects mismatched response IDs',
    () async {
      var wrongId = false;
      messenger.setMockMethodCallHandler(channel, (call) async {
        final req = jsonDecode(call.arguments as String) as Map;
        return jsonEncode({
          'api_version': 1,
          'id': wrongId ? 99 : req['id'],
          'status': 'error',
          'error': {'code': 'unsupported', 'message': 'No runtime'},
        });
      });
      final client = AndroidCellarClient(channel: channel);
      await expectLater(
        client.call('start_session'),
        throwsA(
          isA<CellarException>().having((e) => e.code, 'code', 'unsupported'),
        ),
      );
      wrongId = true;
      await expectLater(
        client.hello(),
        throwsA(
          isA<CellarException>().having(
            (e) => e.code,
            'code',
            'invalid_response',
          ),
        ),
      );
    },
  );
  test(
    'Android runner catalog downloads independently of install readiness',
    () async {
      final calls = <MethodCall>[];
      messenger.setMockMethodCallHandler(channel, (call) async {
        calls.add(call);
        if (call.method == 'androidRunnerCatalog') {
          return [
            {
              'id': 'x86',
              'name': 'GameNative',
              'abi': 'x86-64',
              'display': 'X11',
              'size': 1,
              'downloaded': false,
              'canInstall': true,
              'runtimeId': 'managed-x86',
            },
            {
              'id': 'arm',
              'name': 'DroidDeck',
              'abi': 'ARM64EC',
              'display': 'Wayland',
              'size': 2,
              'downloaded': false,
              'canInstall': false,
              'runtimeId': null,
            },
            {
              'id': 'hangover',
              'name': 'Hangover',
              'abi': 'AArch64',
              'display': 'Wayland',
              'size': 3,
              'downloaded': true,
              'canInstall': false,
              'runtimeId': null,
            },
            {
              'id': 'dxvk',
              'name': 'DXVK',
              'kind': 'dxvk',
              'abi': 'x86/x64 Windows PE',
              'display': 'Vulkan',
              'size': 4,
              'downloaded': false,
              'canInstall': false,
              'runtimeId': null,
            },
          ];
        }
        if (call.method == 'downloadAndroidRunner') {
          return '/private/${call.arguments}';
        }
        final req = jsonDecode(call.arguments as String) as Map;
        expect(req['method'], 'install_runtime_archive');
        expect(req['params']['archive_path'], '/private/x86');
        return jsonEncode({
          'api_version': 1,
          'id': req['id'],
          'status': 'ok',
          'result': {},
        });
      });
      final client = AndroidCellarClient(channel: channel);
      final rows = await client.runnerCatalog();
      expect(rows.map((e) => e.id), ['x86', 'arm', 'hangover', 'dxvk']);
      expect(rows[2].downloaded, true);
      expect(rows.last.kind, 'dxvk');
      await client.downloadRunner(rows[1]);
      await client.downloadRunner(rows[2]);
      await client.downloadRunner(rows.last);
      expect(calls.map((e) => e.method), [
        'androidRunnerCatalog',
        'downloadAndroidRunner',
        'downloadAndroidRunner',
        'downloadAndroidRunner',
      ]);
      await client.downloadRunner(rows.first);
      expect(calls.last.method, 'call');
    },
  );

  testWidgets(
    'Android preview uses shared Bottle UI and hides unsupported component operations',
    (tester) async {
      messenger.setMockMethodCallHandler(channel, (call) async {
        if (call.method == 'androidRunnerCatalog') {
          return [
            {
              'id': 'arm',
              'name': 'DroidDeck',
              'abi': 'ARM64EC',
              'display': 'Wayland',
              'size': 101697470,
              'downloaded': false,
              'canInstall': false,
              'runtimeId': null,
            },
            {
              'id': 'hangover',
              'name': 'Hangover',
              'abi': 'AArch64',
              'display': 'Wayland',
              'size': 339589120,
              'downloaded': true,
              'canInstall': false,
              'runtimeId': null,
            },
            {
              'id': 'dxvk',
              'name': 'DXVK 3.2.1',
              'kind': 'dxvk',
              'abi': 'x86/x64 PE',
              'display': 'Vulkan',
              'size': 18671440,
              'downloaded': false,
              'canInstall': false,
              'runtimeId': null,
            },
          ];
        }
        final req = jsonDecode(call.arguments as String) as Map;
        final dynamic result;
        switch (req['method']) {
          case 'hello':
            result = {
              'platform': 'android',
              'architecture': 'aarch64',
              'capabilities': [],
            };
            break;
          case 'list_environments':
            result = [
              {
                'id': 'env-android',
                'name': 'Android test',
                'template': 'gaming',
              },
            ];
            break;
          default:
            result = <dynamic>[];
        }
        return jsonEncode({
          'api_version': 1,
          'id': req['id'],
          'status': 'ok',
          'result': result,
        });
      });
      await tester.pumpWidget(
        CellarApp(client: AndroidCellarClient(channel: channel)),
      );
      await tester.pumpAndSettle();
      expect(find.text('Android development preview'), findsOneWidget);
      expect(find.text('Android test'), findsOneWidget);
      await tester.tap(find.text('Android test'));
      await tester.pumpAndSettle();
      final run = tester.widget<CellarExpressiveAction>(
        find.widgetWithText(CellarExpressiveAction, 'Run EXE'),
      );
      expect(run.onPressed, isNull);
      await tester.tap(find.text('Components'));
      await tester.pumpAndSettle();
      expect(
        tester
            .widget<CellarExpressiveNavigation>(
              find.byType(CellarExpressiveNavigation),
            )
            .selectedIndex,
        2,
      );
      expect(find.text('Import manifest'), findsNothing);
      expect(find.text('DroidDeck'), findsOneWidget);
      expect(find.text('Hangover'), findsOneWidget);
      expect(find.text('Wine / Proton runners'), findsOneWidget);
      expect(find.text('CPU translators'), findsOneWidget);
      expect(find.text('DXVK · Direct3D 8–11'), findsOneWidget);
      expect(find.text('DXVK 3.2.1'), findsOneWidget);
      expect(find.widgetWithText(FilledButton, 'Download'), findsNWidgets(3));
    },
  );
  testWidgets(
    'Android diagnostics keep complete record boundaries and preserve retained stdout',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(390, 900));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      messenger.setMockMethodCallHandler(channel, (call) async {
        if (call.method == 'waylandProbeAvailable') return false;
        final req = jsonDecode(call.arguments as String) as Map;
        final result = switch (req['method']) {
          'hello' => {
            'platform': 'android',
            'architecture': 'aarch64',
            'capabilities': [
              {
                'feature': 'runtime_discovery',
                'available': true,
                'detail': 'Bionic',
              },
            ],
          },
          'list_environments' => [
            {'id': 'b', 'name': 'Android Bottle', 'template': 'application'},
          ],
          'list_runtimes' => [
            {'id': 'r', 'name': 'GameNative', 'executable': '/private/wine'},
          ],
          'list_sessions' => [
            {
              'id': 's',
              'environment_id': 'b',
              'runtime_id': 'r',
              'executable': '/private/test.exe',
              'processes': [],
              'state': 'failed',
              'error': {
                'code': 'prefix_init_failed',
                'message': 'wineboot failed\nFULL ERROR DETAILS',
              },
            },
          ],
          'session_logs' => {
            'entries':
                [
                      for (final e in [
                        (
                          1,
                          'wineboot',
                          'stderr',
                          '004c:err:loader:missing file',
                        ),
                        (
                          2,
                          'wineboot',
                          'stderr',
                          '0054:err:loader:missing file',
                        ),
                        (
                          3,
                          'wine',
                          'stderr',
                          '[BOX64] Warning, program break not found',
                        ),
                        (4, 'wine', 'retained-stdout', 'CELLAR_WINE_PE64=PASS'),
                        (5, 'wineboot', 'retained-status', 'exit status: 53'),
                        (6, 'wine', 'stderr', 'other debug output'),
                      ])
                        {
                          'sequence': e.$1,
                          'source': e.$2,
                          'stream': e.$3,
                          'text': e.$4,
                        },
                    ]
                    .where(
                      (e) =>
                          (e['sequence'] as int) >
                          (req['params']['after'] as int? ?? 0),
                    )
                    .toList(),
            'dropped_before': 0,
          },
          _ => <dynamic>[],
        };
        return jsonEncode({
          'api_version': 1,
          'id': req['id'],
          'status': 'ok',
          'result': result,
        });
      });
      await tester.pumpWidget(
        CellarApp(client: AndroidCellarClient(channel: channel)),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Sessions'));
      await tester.pumpAndSettle();
      expect(find.text('Bottle initialization failed'), findsOneWidget);
      expect(find.textContaining('FULL ERROR DETAILS'), findsNothing);
      final summary = find.text('Show diagnostic summary');
      await tester.ensureVisible(summary);
      await tester.pumpAndSettle();
      await tester.tap(summary);
      await tester.pumpAndSettle();
      expect(find.text('Error · 2 occurrences'), findsOneWidget);
      expect(find.text('CELLAR_WINE_PE64=PASS'), findsOneWidget);
      expect(find.textContaining('exit status: 53'), findsOneWidget);
      expect(find.textContaining('other debug output'), findsNothing);
      expect(find.text('Copy diagnostic report'), findsOneWidget);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );
}
