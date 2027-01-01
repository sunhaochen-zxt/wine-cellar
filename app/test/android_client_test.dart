// SPDX-License-Identifier: GPL-3.0-only
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:wine_cellar/main.dart';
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
  testWidgets(
    'Android preview uses shared Bottle UI and hides unsupported component operations',
    (tester) async {
      messenger.setMockMethodCallHandler(channel, (call) async {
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
      final run = tester.widget<FilledButton>(
        find.widgetWithText(FilledButton, 'Run EXE'),
      );
      expect(run.onPressed, isNull);
      await tester.tap(find.byIcon(Icons.inventory_2_outlined));
      await tester.pumpAndSettle();
      expect(
        tester
            .widget<NavigationRail>(find.byType(NavigationRail))
            .selectedIndex,
        2,
      );
      expect(find.text('Import manifest'), findsNothing);
    },
  );
}
