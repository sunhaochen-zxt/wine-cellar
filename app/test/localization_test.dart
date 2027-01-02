// SPDX-License-Identifier: GPL-3.0-only
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:wine_cellar/cellar_localizations.dart';
import 'package:wine_cellar/core/models.dart';
import 'package:wine_cellar/main.dart';

import 'widget_test.dart' show MockCellar, openBottle;

void main() {
  test('every Chinese message preserves format arguments', () async {
    TestWidgetsFlutterBinding.ensureInitialized();
    final catalog = jsonDecode(
      await rootBundle.loadString('assets/l10n/zh_CN.json'),
    ) as Map<String, dynamic>;
    final pattern = RegExp(r'\{\d+\}');
    for (final entry in catalog.entries) {
      expect(entry.value, isA<String>());
      expect((entry.value as String).isNotEmpty, true);
      expect(
        pattern.allMatches(entry.value as String).map((m) => m[0]).toSet(),
        pattern.allMatches(entry.key).map((m) => m[0]).toSet(),
        reason: entry.key,
      );
    }
    final strings = CellarStrings(catalog.cast<String, String>());
    expect(strings.text('Default: {0}', ['My {0} Wine']), '默认：My {0} Wine');
    expect(strings.text('Missing {0}', ['A']), 'Missing A');
  });

  test(
    'language preference survives restart and invalid data follows system',
    () async {
      final root = await Directory.systemTemp.createTemp('cellar-lang-');
      try {
        final store = UiLanguageStore(File('${root.path}/ui/language'));
        expect(await store.read(), UiLanguage.system);
        await store.write(UiLanguage.simplifiedChinese);
        expect(
          await UiLanguageStore(store.file).read(),
          UiLanguage.simplifiedChinese,
        );
        await store.file!.writeAsString('not-a-language');
        expect(await store.read(), UiLanguage.system);
      } finally {
        await root.delete(recursive: true);
      }
    },
  );

  testWidgets(
    'Chinese Bottle pages and core dialogs retain literal user data',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(1400, 1000));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final mock = MockCellar();
      final bottle = await mock.createEnvironment(
        'My Wine · 测试',
        EnvironmentTemplate.application,
      );
      await tester.pumpWidget(
        CellarApp(client: mock, initialLanguage: UiLanguage.simplifiedChinese),
      );
      await tester.runAsync(() async {
        await rootBundle.loadString('assets/l10n/zh_CN.json');
        await Future<void>.delayed(const Duration(milliseconds: 100));
      });
      await tester.pumpAndSettle();
      expect(find.text('新建 Bottle'), findsOneWidget);
      expect(find.text('My Wine · 测试'), findsOneWidget);
      await openBottle(tester, bottle.id);
      expect(find.text('运行 EXE'), findsOneWidget);
      expect(find.text('程序'), findsOneWidget);
      expect(find.text('配置'), findsOneWidget);
      final settings = find.byTooltip('启动设置');
      await tester.ensureVisible(settings);
      await tester.tap(settings);
      await tester.pumpAndSettle();
      expect(find.text('启动设置 · My Wine · 测试'), findsOneWidget);
      expect(find.text('默认 Wine 运行器'), findsOneWidget);
      expect(find.text('保存设置'), findsOneWidget);
      await tester.ensureVisible(find.text('高级启动控制'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('高级启动控制'));
      await tester.pumpAndSettle();
      final env = find.widgetWithText(TextField, '环境变量');
      await tester.ensureVisible(env);
      await tester.enterText(env, 'Settings=literal value');
      await tester.tap(find.text('保存设置'));
      await tester.pumpAndSettle();
      expect(mock.environments.single.launchSettings.environment, {
        'Settings': 'literal value',
      });
      await tester.tap(find.byTooltip('所有 Bottles'));
      await tester.pumpAndSettle();
      expect(find.text('My Wine · 测试'), findsOneWidget);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets('language can be switched from settings without resetting data', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1400, 1000));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = MockCellar();
    final bottle = await mock.createEnvironment(
      'Existing',
      EnvironmentTemplate.application,
    );
    await tester.pumpWidget(
      CellarApp(client: mock, initialLanguage: UiLanguage.english),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Settings'));
    await tester.pumpAndSettle();
    await tester.tap(find.byType(DropdownButton<UiLanguage>));
    await tester.pumpAndSettle();
    await tester.tap(find.text('简体中文').last);
    await tester.pumpAndSettle();
    await tester.runAsync(() async {
      await rootBundle.loadString('assets/l10n/zh_CN.json');
      await Future<void>.delayed(const Duration(milliseconds: 100));
    });
    await tester.pumpAndSettle();
    expect(find.text('语言'), findsOneWidget);
    expect(find.text('组件'), findsOneWidget);
    await tester.tap(find.text('Bottles').first);
    await tester.pumpAndSettle();
    expect(find.text('Existing'), findsOneWidget);
    expect(find.text('新建 Bottle'), findsOneWidget);
    expect(mock.environments.single.id, bottle.id);
    await tester.pumpWidget(const SizedBox.shrink());
  });
}
