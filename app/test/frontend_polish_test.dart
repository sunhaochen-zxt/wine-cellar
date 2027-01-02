// SPDX-License-Identifier: GPL-3.0-only
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:wine_cellar/core/models.dart';
import 'package:wine_cellar/main.dart';
import 'package:wine_cellar/cellar_expressive.dart';

import 'widget_test.dart' show MockCellar, openBottle;

ComponentEntry component(String name, String kind, bool installed) =>
    ComponentEntry(
      key: ComponentKey(kind, '1.0', 'linux', 'x86_64', 'fixture'),
      name: name,
      kind: kind,
      provider: 'Fixture source',
      license: 'GPL',
      sourceUrl: null,
      artifactUrl: null,
      sha256: 'a' * 64,
      hostCompatible: true,
      installed: installed,
    );

void main() {
  testWidgets('narrow layout and component filters remain usable', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(500, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = MockCellar();
    await mock.createEnvironment(
      'Office workspace',
      EnvironmentTemplate.application,
    );
    mock.components.addAll([
      component('Wine fixture', 'runner', true),
      component('DXVK fixture', 'dxvk', false),
    ]);
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    expect(find.text('Office workspace'), findsOneWidget);
    expect(tester.takeException(), isNull);
    await tester.tap(find.text('Components').first);
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Runners'));
    await tester.tap(find.text('Runners'));
    await tester.pumpAndSettle();
    expect(find.text('Wine fixture'), findsOneWidget);
    expect(find.text('DXVK fixture'), findsNothing);
    await tester.tap(find.text('All types'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Installed only'));
    await tester.pumpAndSettle();
    expect(find.text('Wine fixture'), findsOneWidget);
    expect(find.text('DXVK fixture'), findsNothing);
    await tester.tap(find.text('Installed only'));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('component-search')),
      'DXVK',
    );
    await tester.pumpAndSettle();
    expect(find.text('Wine fixture'), findsNothing);
    expect(find.text('DXVK fixture'), findsOneWidget);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets(
    'an already active prefix still offers another application launch',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(1200, 900));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final mock = MockCellar();
      final env = await mock.createEnvironment(
        'Concurrent',
        EnvironmentTemplate.custom,
      );
      mock.sessions.add(
        CellarSession(
          id: 'active',
          environmentId: env.id,
          runtimeId: 'wine',
          executable: '/tmp/first.exe',
          state: SessionStatus.running,
        ),
      );
      await mock.registerApplication(
        'Second shortcut',
        LaunchRequest(
          environmentId: env.id,
          runtimeId: 'wine',
          executable: '/tmp/second.exe',
        ),
      );
      await tester.pumpWidget(CellarApp(client: mock));
      await tester.pumpAndSettle();
      await openBottle(tester, env.id);
      final run = find.widgetWithText(CellarExpressiveAction, 'Run EXE');
      expect(tester.widget<CellarExpressiveAction>(run).onPressed, isNotNull);
      await tester.tap(find.text('Library').first);
      await tester.pumpAndSettle();
      final launch = find.widgetWithText(CellarExpressiveAction, 'Launch');
      expect(
        tester.widget<CellarExpressiveAction>(launch).onPressed,
        isNotNull,
      );
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );
}
