// SPDX-License-Identifier: GPL-3.0-only
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:wine_cellar/core/models.dart';
import 'package:wine_cellar/main.dart';

import 'widget_test.dart' show MockCellar;

void main() {
  testWidgets('external EXE requires environment selection and confirmation', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1400, 1000));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = MockCellar();
    await mock.createEnvironment('My prefix', EnvironmentTemplate.custom);
    await tester.pumpWidget(
      CellarApp(client: mock, openedFile: '/tmp/My App.exe'),
    );
    await tester.pumpAndSettle();
    expect(find.text('Choose Wine environment'), findsOneWidget);
    expect(mock.sessions, isEmpty);
    await tester.tap(
      find.descendant(
        of: find.byType(SimpleDialog),
        matching: find.text('My prefix'),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('Run EXE · My prefix'), findsOneWidget);
    expect(
      find.widgetWithText(TextFormField, '/tmp/My App.exe'),
      findsOneWidget,
    );
    expect(mock.sessions, isEmpty);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(mock.sessions, isEmpty);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('external MSI preselects native tool but does not auto-install', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1400, 1000));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = MockCellar();
    final env = await mock.createEnvironment(
      'MSI target',
      EnvironmentTemplate.custom,
    );
    await tester.pumpWidget(
      CellarApp(client: mock, openedFile: '/tmp/Setup File.msi'),
    );
    await tester.pumpAndSettle();
    await tester.tap(
      find.descendant(
        of: find.byType(SimpleDialog),
        matching: find.text('MSI target'),
      ),
    );
    await tester.pumpAndSettle();
    expect(
      find.widgetWithText(TextFormField, '/tmp/Setup File.msi'),
      findsOneWidget,
    );
    expect(mock.lastTool, isNull);
    await tester.tap(find.text('Open tool'));
    await tester.pumpAndSettle();
    expect(mock.lastTool?.kind, NativeToolKind.msiInstall);
    expect(mock.lastTool?.environmentId, env.id);
    expect(mock.lastTool?.msiPath, '/tmp/Setup File.msi');
    await tester.pumpWidget(const SizedBox.shrink());
  });
}
