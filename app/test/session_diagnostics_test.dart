// SPDX-License-Identifier: GPL-3.0-only
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:wine_cellar/core/models.dart';
import 'package:wine_cellar/main.dart';
import 'package:wine_cellar/session_diagnostics.dart';

import 'widget_test.dart' show MockCellar;

class SessionListMock extends MockCellar {
  int logRequests = 0;
  String? stoppedSession;
  StopMode? stopMode;

  @override
  Future<SessionLogs> sessionLogs(String id, {int after = 0}) async {
    logRequests++;
    return super.sessionLogs(id, after: after);
  }

  @override
  Future<CellarSession> stopSession(String id, StopMode mode) async {
    stoppedSession = id;
    stopMode = mode;
    return sessions.firstWhere((session) => session.id == id);
  }
}

void main() {
  for (final width in [390.0, 1280.0]) {
    testWidgets(
      'compact live session list and second-level controls at $width',
      (tester) async {
        await tester.binding.setSurfaceSize(Size(width, 900));
        addTearDown(() => tester.binding.setSurfaceSize(null));
        final mock = SessionListMock()..diagnosticsAvailable = true;
        final bottle = await mock.createEnvironment(
          'Desk work',
          EnvironmentTemplate.application,
        );
        mock.sessions.addAll([
          CellarSession(
            id: 'old',
            environmentId: bottle.id,
            runtimeId: 'wine',
            executable: '/test/old.exe',
            state: SessionStatus.exited,
            exitCode: 2,
          ),
          CellarSession(
            id: 'live',
            environmentId: bottle.id,
            runtimeId: 'wine',
            executable: '/test/live.exe',
            state: SessionStatus.running,
            processes: [const OwnedProcess(123, 'wine', cpuMillis: 100)],
          ),
        ]);
        await tester.pumpWidget(CellarApp(client: mock));
        await tester.pumpAndSettle();
        await tester.tap(find.text('Sessions'));
        await tester.pumpAndSettle();
        expect(find.text('live.exe'), findsOneWidget);
        expect(find.text('running'), findsOneWidget);
        expect(find.text('old.exe'), findsOneWidget);
        expect(find.text('Exited with code 2'), findsOneWidget);
        expect(find.text('System wine'), findsNothing);
        expect(find.text('/test/live.exe'), findsNothing);
        expect(find.text('View logs'), findsNothing);
        expect(find.text('End Bottle'), findsNothing);
        expect(find.textContaining('Linux PID'), findsNothing);
        expect(mock.logRequests, 0);
        expect(
          tester.getTopLeft(find.byKey(const ValueKey('session-live'))).dy,
          lessThan(
            tester.getTopLeft(find.byKey(const ValueKey('session-old'))).dy,
          ),
        );

        await tester.tap(find.byKey(const ValueKey('session-live')));
        await tester.pumpAndSettle();
        expect(find.text('Session details'), findsOneWidget);
        expect(find.text('old.exe'), findsNothing);
        expect(find.text('System wine'), findsOneWidget);
        expect(find.text('Desk work'), findsOneWidget);
        expect(find.textContaining('Linux PID 123'), findsOneWidget);
        expect(mock.logRequests, 0);
        await tester.ensureVisible(find.text('End Bottle'));
        await tester.tap(find.text('End Bottle'));
        await tester.pumpAndSettle();
        expect(mock.stoppedSession, 'live');
        expect(mock.stopMode, StopMode.graceful);
        await tester.ensureVisible(find.text('View logs'));
        await tester.tap(find.text('View logs'));
        await tester.pumpAndSettle();
        expect(mock.logRequests, greaterThan(0));
        expect(find.textContaining('Fixture output'), findsOneWidget);
        await tester.tap(find.byTooltip('All sessions'));
        await tester.pumpAndSettle();
        expect(find.text('old.exe'), findsOneWidget);
        expect(find.text('View logs'), findsNothing);
        expect(find.textContaining('Fixture output'), findsNothing);
        expect(tester.takeException(), isNull);
        await tester.pumpWidget(const SizedBox.shrink());
      },
    );
  }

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

  test('optional Wayland protocols do not obscure real errors', () {
    final logs = SessionLogs([
      const SessionLogEntry(
        1,
        'wine',
        'stderr',
        "004c:err:waylanddrv:wayland_process_init Wayland compositor doesn't support xdg_toplevel_icon_manager_v1 (window icons will not be supported)\n",
      ),
      const SessionLogEntry(
        2,
        'wine',
        'stderr',
        "0054:err:waylanddrv:wayland_process_init Wayland compositor doesn't support optional zwlr_data_control_manager_v1 (clipboard functionality will be limited)\n",
      ),
      const SessionLogEntry(
        3,
        'wine',
        'stderr',
        '0054:err:waylanddrv:wayland_read_events_thread Failed to read events from the compositor\n',
      ),
      const SessionLogEntry(4, 'wine', 'stderr', 'Error: open EBADF\n'),
    ], 0);
    final findings = summarizeLogs(logs);
    expect(findings.map((m) => m.severity), [
      'Error',
      'Error',
      'Compatibility notice',
      'Compatibility notice',
    ]);
    expect(findings.first.text, 'Error: open EBADF');
    expect(findings.last.explanation, contains('Window icons'));
  });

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
    expect(find.text('test.exe'), findsOneWidget);
    expect(find.text('failed'), findsOneWidget);
    expect(find.text('Bottle initialization failed'), findsNothing);
    expect(find.text('Show diagnostic summary'), findsNothing);
    expect(find.textContaining('SECOND_LINE'), findsNothing);
    await tester.tap(find.byKey(const ValueKey('session-failure')));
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
