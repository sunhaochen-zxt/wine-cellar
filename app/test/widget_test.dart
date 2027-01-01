// SPDX-License-Identifier: GPL-3.0-only
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:wine_cellar/core/client.dart';
import 'package:wine_cellar/core/models.dart';
import 'package:wine_cellar/main.dart';

class MockCellar implements CellarClient {
  final environments = <CellarEnvironment>[];
  @override
  Future<HostInfo> hello() async => const HostInfo('mock', 'test', [
    Capability('runtime_discovery', true, 'Mock host capability'),
  ]);
  @override
  Future<List<CellarEnvironment>> listEnvironments() async => [...environments];
  @override
  Future<CellarEnvironment> createEnvironment(
    String name,
    EnvironmentTemplate template,
  ) async {
    final env = CellarEnvironment(
      'mock-${environments.length}',
      name,
      template,
    );
    environments.add(env);
    return env;
  }

  @override
  Future<List<RuntimeInfo>> listRuntimes() async => [
    const RuntimeInfo('wine', 'System wine', '/usr/bin/wine'),
  ];
  final sessions = <CellarSession>[];
  @override
  Future<List<CellarSession>> listSessions() async => [...sessions];
  @override
  Future<CellarSession> startSession(LaunchRequest request) async {
    final session = CellarSession(
      id: 'session-1',
      environmentId: request.environmentId,
      runtimeId: request.runtimeId,
      executable: request.executable,
      state: SessionStatus.exited,
      exitCode: 0,
    );
    sessions.add(session);
    return session;
  }

  @override
  Future<SessionLogs> sessionLogs(String id, {int after = 0}) async =>
      const SessionLogs([
        SessionLogEntry(1, 'wine', 'stdout', 'Fixture output'),
      ], 0);
  @override
  Future<CellarSession> stopSession(String id, StopMode mode) async =>
      sessions.single;
  final applications = <CellarApplication>[];
  @override
  Future<List<CellarApplication>> listApplications() async => [...applications];
  @override
  Future<CellarApplication> registerApplication(
    String name,
    LaunchRequest launch,
  ) async {
    final app = CellarApplication('app-${applications.length}', name, launch);
    applications.add(app);
    return app;
  }

  @override
  Future<void> removeApplication(String id) async {
    applications.removeWhere((a) => a.id == id);
  }

  @override
  Future<CellarSession> launchApplication(String id) =>
      startSession(applications.singleWhere((a) => a.id == id).launch);
  @override
  Future<List<WindowsProcess>> windowsProcesses(String sessionId) async =>
      const [];
  @override
  Future<void> terminateWindowsProcess(
    String sessionId,
    int pid,
    String creationTime,
  ) async {}
  @override
  Future<void> close() async {}
}

void main() {
  testWidgets('creates a profile via the typed client', (tester) async {
    final mock = MockCellar();
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    expect(find.text('Your cellar is empty'), findsOneWidget);
    await tester.tap(find.text('New environment'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Create'));
    await tester.pumpAndSettle();
    expect(find.text('Enter a name'), findsOneWidget);
    await tester.enterText(find.byType(TextFormField), 'Office');
    await tester.tap(find.text('Create'));
    await tester.pumpAndSettle();
    expect(find.text('Office'), findsOneWidget);
    expect(mock.environments.single.name, 'Office');
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('displays runtime and capability data', (tester) async {
    await tester.binding.setSurfaceSize(const Size(1200, 800));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    await tester.pumpWidget(CellarApp(client: MockCellar()));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Components'));
    await tester.pumpAndSettle();
    expect(find.text('System wine'), findsOneWidget);
    await tester.tap(find.text('Settings'));
    await tester.pumpAndSettle();
    expect(find.text('Mock host capability'), findsOneWidget);
    await tester.pumpWidget(const SizedBox.shrink());
  });
  testWidgets('launches a profile and displays typed session logs', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1200, 800));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = MockCellar();
    await mock.createEnvironment('Office', EnvironmentTemplate.application);
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Run EXE'));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byType(TextFormField).first,
      '/test/Office.exe',
    );
    await tester.tap(find.text('Launch'));
    await tester.pumpAndSettle();
    expect(mock.sessions.single.executable, '/test/Office.exe');
    expect(find.text('Exit code: 0'), findsOneWidget);
    expect(find.textContaining('Fixture output'), findsOneWidget);
    await tester.pumpWidget(const SizedBox.shrink());
  });
  testWidgets('saves and launches application shortcut', (tester) async {
    await tester.binding.setSurfaceSize(const Size(1200, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = MockCellar();
    await mock.createEnvironment('Office', EnvironmentTemplate.application);
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Run EXE'));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byType(TextFormField).first,
      '/test/Office.exe',
    );
    await tester.enterText(find.byType(TextFormField).last, 'Office shortcut');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Save shortcut'));
    await tester.pumpAndSettle();
    expect(find.text('Office shortcut'), findsOneWidget);
    expect(mock.applications.single.launch.executable, '/test/Office.exe');
    await tester.tap(find.text('Launch'));
    await tester.pumpAndSettle();
    expect(mock.sessions.single.executable, '/test/Office.exe');
    await tester.pumpWidget(const SizedBox.shrink());
  });
}
