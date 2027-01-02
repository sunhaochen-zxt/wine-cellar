// SPDX-License-Identifier: GPL-3.0-only
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:wine_cellar/core/models.dart';
import 'package:wine_cellar/main.dart';
import 'package:wine_cellar/session_diagnostics.dart';

import 'widget_test.dart' show MockCellar;

void main() {
  test(
    'reassembles stream chunks, groups repeated Wine messages, ignores noise',
    () {
      final logs = SessionLogs([
        const SessionLogEntry(
          1,
          'wineboot',
          'stderr',
          '004c:err:loader:missing ',
        ),
        const SessionLogEntry(
          2,
          'wine',
          'stdout',
          'ERROR: application output\n',
        ),
        const SessionLogEntry(
          3,
          'wineboot',
          'stderr',
          'library\n0054:err:loader:missing library\n',
        ),
        const SessionLogEntry(
          4,
          'wineboot',
          'stderr',
          '0054:fixme:rpc:stub\n0054:warn:rpc:warning\n',
        ),
        const SessionLogEntry(
          5,
          'wine',
          'stderr',
          '\x1b[31m[BOX64]\x1b[0m Error: missing symbol\n',
        ),
        const SessionLogEntry(6, 'wine', 'stderr', 'ordinary stderr\n'),
        const SessionLogEntry(
          7,
          'history',
          'core',
          'Persistent log write failed; live logs remain available: disk full',
        ),
      ], 0);
      final findings = summarizeLogs(logs);
      expect(findings.map((m) => m.severity), [
        'Error',
        'Error',
        'Error',
        'Warning',
      ]);
      expect(
        findings.singleWhere((m) => m.text == 'loader:missing library').count,
        2,
      );
      expect(findings.any((m) => m.text.contains('missing symbol')), isTrue);
      expect(findings.any((m) => m.text.contains('disk full')), isTrue);
      expect(logs.entries[0].text, '004c:err:loader:missing ');
      expect(conciseDiagnostic('🍷' * 200).runes.length, 181);
    },
  );

  test('support report retains error code, chunks, exit status and truncation notice', () {
    final session = CellarSession.fromJson({
      'id': 's',
      'environment_id': 'b',
      'runtime_id': 'r',
      'executable': '/foo.exe',
      'state': 'failed',
      'processes': [],
      'error': {'code': 'prefix_init_failed', 'message': 'line 1\nline 2'},
    });
    final report = diagnosticReport(
      session,
      const SessionLogs([
        SessionLogEntry(42, 'wineboot', 'stderr', 'kept raw text'),
      ], 41),
    );
    expect(report, contains('Error code: prefix_init_failed'));
    expect(report, contains('line 1\nline 2'));
    expect(report, contains('through sequence 41'));
    expect(report, contains('[wineboot/stderr] kept raw text'));
    expect(report, contains('Exit code: not recorded'));
  });

  testWidgets('failure stays compact and details preserve full text', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1100, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = MockCellar();
    final bottle = await mock.createEnvironment(
      'Test',
      EnvironmentTemplate.application,
    );
    mock.sessions.add(
      CellarSession(
        id: 'failure',
        environmentId: bottle.id,
        runtimeId: 'wine',
        executable: '/test.exe',
        state: SessionStatus.failed,
        errorCode: 'prefix_init_failed',
        error: 'wineboot: exit status 53\nSECOND_LINE',
      ),
    );
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Sessions'));
    await tester.pumpAndSettle();
    expect(find.text('Bottle initialization failed'), findsOneWidget);
    expect(find.textContaining('SECOND_LINE'), findsNothing);
    await tester.tap(find.text('Details'));
    await tester.pumpAndSettle();
    expect(find.textContaining('SECOND_LINE'), findsOneWidget);
    expect(find.textContaining('prefix_init_failed'), findsOneWidget);
    await tester.tap(find.text('Close'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Show diagnostic summary'));
    await tester.pumpAndSettle();
    expect(
      find.textContaining('No recognized errors or warnings'),
      findsOneWidget,
    );
    expect(find.textContaining('Fixture output'), findsNothing);
    expect(find.text('Copy diagnostic report'), findsOneWidget);
    await tester.tap(find.text('View logs'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Fixture output'), findsOneWidget);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });
}
