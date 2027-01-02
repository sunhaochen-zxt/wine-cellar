// SPDX-License-Identifier: GPL-3.0-only
import 'package:dynamic_color/dynamic_color.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:wine_cellar/cellar_theme.dart';
import 'package:wine_cellar/main.dart';

import 'widget_test.dart' show MockCellar;

double contrast(Color a, Color b) {
  final x = a.computeLuminance();
  final y = b.computeLuminance();
  return ((x > y ? x : y) + .05) / ((x < y ? x : y) + .05);
}

void main() {
  for (final brightness in Brightness.values) {
    test('tonal fallback maintains readable contrast in $brightness', () {
      final c = cellarTheme(brightness).colorScheme;
      expect(contrast(c.onPrimary, c.primary), greaterThanOrEqualTo(4.5));
      expect(
        contrast(c.onSurface, c.surfaceContainerHigh),
        greaterThanOrEqualTo(4.5),
      );
      expect(
        contrast(c.onSurfaceVariant, c.surfaceContainer),
        greaterThanOrEqualTo(4.5),
      );
      expect(c.surfaceContainerLow, isNot(c.surface));
      expect(c.surfaceContainerHigh, isNot(c.surfaceContainerLow));
    });
  }

  testWidgets('native desktop accent is reflected in tonal theme', (
    tester,
  ) async {
    const accent = Color(0xff814d99);
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(DynamicColorPlugin.channel, (
      call,
    ) async {
      if (call.method == DynamicColorPlugin.accentColorMethodName) {
        return accent.toARGB32();
      }
      return null;
    });
    addTearDown(
      () =>
          messenger.setMockMethodCallHandler(DynamicColorPlugin.channel, null),
    );
    final mock = MockCellar();
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    final context = tester.element(find.byType(CellarHome));
    final colors = Theme.of(context).colorScheme;
    final expected = ColorScheme.fromSeed(seedColor: accent);
    expect(colors.primary, expected.primary);
    expect(colors.surfaceContainerLow, expected.surfaceContainerLow);
    await tester.pumpWidget(const SizedBox.shrink());
  });
}
