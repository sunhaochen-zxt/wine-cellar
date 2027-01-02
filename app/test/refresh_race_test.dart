// SPDX-License-Identifier: GPL-3.0-only
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:wine_cellar/core/models.dart';
import 'package:wine_cellar/main.dart';

import 'widget_test.dart' show MockCellar, openBottle;

class DelayedSessionMock extends MockCellar {
  bool holdNext = false;
  Completer<List<CellarSession>>? held;
  List<CellarSession> captured = [];

  @override
  Future<List<CellarSession>> listSessions() async {
    if (holdNext) {
      holdNext = false;
      captured = [...sessions];
      held = Completer<List<CellarSession>>();
      return held!.future;
    }
    return super.listSessions();
  }
}

void main() {
  testWidgets(
    'an older poll cannot drop newly launched session or its log selection',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(1400, 1000));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final mock = DelayedSessionMock();
      final env = await mock.createEnvironment(
        'Concurrent bottle',
        EnvironmentTemplate.custom,
      );
      mock.sessions.add(
        CellarSession(
          id: 'earlier',
          environmentId: env.id,
          runtimeId: 'wine',
          executable: '/tmp/earlier.exe',
          state: SessionStatus.running,
        ),
      );
      await tester.pumpWidget(CellarApp(client: mock));
      await tester.pumpAndSettle();
      await openBottle(tester, env.id);
      mock.holdNext = true;
      await tester.pump(const Duration(seconds: 1));
      expect(mock.held, isNotNull);
      expect(mock.captured.single.id, 'earlier');

      await tester.tap(find.text('Run EXE'));
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextFormField).first, '/tmp/new.exe');
      await tester.tap(find.text('Launch'));
      // Let the new launch finish while the older IPC response is outstanding.
      await tester.pump(const Duration(milliseconds: 350));
      expect(mock.sessions.map((s) => s.executable), contains('/tmp/new.exe'));
      mock.held!.complete(mock.captured);
      await tester.pumpAndSettle();
      await tester.pump(const Duration(seconds: 1));
      await tester.pumpAndSettle();
      expect(find.text('new.exe'), findsOneWidget);
      expect(find.text('earlier.exe'), findsOneWidget);
      expect(find.text('/tmp/new.exe'), findsNothing);
      expect(find.textContaining('Fixture output'), findsNothing);
      await tester.tap(find.text('new.exe'));
      await tester.pumpAndSettle();
      expect(find.text('/tmp/new.exe'), findsOneWidget);
      await tester.tap(find.text('View logs').last);
      await tester.pumpAndSettle();
      expect(find.textContaining('Fixture output'), findsOneWidget);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );
}
