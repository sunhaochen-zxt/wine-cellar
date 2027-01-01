// SPDX-License-Identifier: GPL-3.0-only
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:wine_cellar/core/models.dart';
import 'package:wine_cellar/main.dart';

import 'widget_test.dart' show MockCellar, openBottle, tapBottleAction;

void main() {
  testWidgets('Bottle detail is scoped and returns safely to the clean list', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1350, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = MockCellar();
    final first = await mock.createEnvironment(
      'Studio',
      EnvironmentTemplate.application,
    );
    final second = await mock.createEnvironment(
      'Arcade',
      EnvironmentTemplate.gaming,
    );
    for (final (bottle, name) in [(first, 'Editor'), (second, 'Game')]) {
      await mock.registerApplication(
        name,
        LaunchRequest(
          environmentId: bottle.id,
          runtimeId: 'wine',
          executable: '/tmp/$name.exe',
        ),
      );
    }
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    expect(find.text('Studio'), findsOneWidget);
    expect(find.text('Arcade'), findsOneWidget);
    expect(find.text('Run EXE'), findsNothing);
    expect(find.byTooltip('Delete Bottle'), findsNothing);
    await openBottle(tester, first.id);
    expect(find.text('Editor'), findsOneWidget);
    expect(find.text('Game'), findsNothing);
    expect(find.text('Arcade'), findsNothing);
    expect(find.text('Configuration'), findsOneWidget);
    expect(find.byTooltip('Launch defaults'), findsOneWidget);
    await tapBottleAction(tester, 'Launch defaults');
    await tester.pumpAndSettle();
    expect(find.text('Launch defaults · Studio'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.byTooltip('All Bottles'));
    await tester.tap(find.byTooltip('All Bottles'));
    await tester.pumpAndSettle();
    await openBottle(tester, second.id);
    expect(find.text('Game'), findsOneWidget);
    expect(find.text('Editor'), findsNothing);
    await tester.tap(find.text('Discover installed programs'));
    await tester.pumpAndSettle();
    expect(find.text('Arcade'), findsWidgets);
    expect(find.text('Studio'), findsNothing);
    await tester.tap(find.text('Close'));
    await tester.pumpAndSettle();
    expect(mock.environments.length, 2);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('detail actions stack and remain accessible in a narrow window', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(500, 800));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = MockCellar();
    final bottle = await mock.createEnvironment(
      'Pocket Cellar',
      EnvironmentTemplate.custom,
    );
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    await openBottle(tester, bottle.id);
    expect(find.text('Run EXE'), findsOneWidget);
    await tapBottleAction(tester, 'Delete Bottle');
    await tester.pumpAndSettle();
    expect(find.text('Permanently delete Pocket Cellar?'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(mock.environments.single.id, bottle.id);
    expect(tester.takeException(), isNull);
    await tester.ensureVisible(find.byTooltip('All Bottles'));
    await tester.tap(find.byTooltip('All Bottles'));
    await tester.pumpAndSettle();
    expect(find.text('Pocket Cellar'), findsOneWidget);
    expect(find.text('Run EXE'), findsNothing);
    await tester.pumpWidget(const SizedBox.shrink());
  });
}
