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
    Capability('snapshots', true, 'Snapshot capability'),
    Capability('portable_backups', true, 'Portable backup capability'),
    Capability('runner_migration', true, 'Migration capability'),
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

  final runtimes = <RuntimeInfo>[
    const RuntimeInfo('wine', 'System wine', '/usr/bin/wine'),
  ];
  @override
  Future<List<RuntimeInfo>> listRuntimes() async => [...runtimes];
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

  NativeToolRequest? lastTool;
  @override
  Future<CellarSession> launchTool(NativeToolRequest request) async {
    lastTool = request;
    return startSession(
      LaunchRequest(
        environmentId: request.environmentId,
        runtimeId: request.runtimeId,
        executable: request.kind.label,
        display: request.display,
      ),
    );
  }

  @override
  Future<SessionLogs> sessionLogs(String id, {int after = 0}) async =>
      const SessionLogs([
        SessionLogEntry(1, 'wine', 'stdout', 'Fixture output'),
      ], 0);
  @override
  Future<CellarSession> stopSession(String id, StopMode mode) async =>
      sessions.single;
  @override
  Future<CellarEnvironment> setLaunchSettings(
    String environmentId,
    LaunchSettings settings,
    SyncPreference sync,
  ) async {
    final index = environments.indexWhere((env) => env.id == environmentId);
    final old = environments[index];
    final updated = CellarEnvironment(
      old.id,
      old.name,
      old.template,
      dxvk: old.dxvk,
      vkd3d: old.vkd3d,
      managedRuntimeId: old.managedRuntimeId,
      launchSettings: settings,
      sync: sync,
    );
    environments[index] = updated;
    return updated;
  }

  @override
  Future<CellarApplication> updateApplicationSettings(
    String applicationId,
    LaunchSettings settings,
  ) async {
    final index = applications.indexWhere((app) => app.id == applicationId);
    final old = applications[index];
    final launch = old.launch;
    final updated = CellarApplication(
      old.id,
      old.name,
      LaunchRequest(
        environmentId: launch.environmentId,
        runtimeId: launch.runtimeId,
        executable: launch.executable,
        arguments: launch.arguments,
        wineDebug: launch.wineDebug,
        display: launch.display,
        launchSettings: settings,
      ),
    );
    applications[index] = updated;
    return updated;
  }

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
  final components = <ComponentEntry>[];
  final installTasks = <ComponentTask>[];
  @override
  Future<CellarEnvironment> selectDxvk(
    String environmentId,
    ComponentKey? key,
  ) async {
    final i = environments.indexWhere((e) => e.id == environmentId);
    final old = environments[i];
    final updated = CellarEnvironment(
      old.id,
      old.name,
      old.template,
      dxvk: key == null ? null : LockedDxvk(key, '0' * 64),
      vkd3d: old.vkd3d,
      managedRuntimeId: old.managedRuntimeId,
      launchSettings: old.launchSettings,
      sync: old.sync,
    );
    environments[i] = updated;
    return updated;
  }

  @override
  Future<CellarEnvironment> selectVkd3d(String id, ComponentKey? key) async {
    final old = environments.singleWhere((e) => e.id == id);
    return selectGraphics(id, old.dxvk?.key, key);
  }

  @override
  Future<CellarEnvironment> selectGraphics(
    String id,
    ComponentKey? dxvkKey,
    ComponentKey? vkKey,
  ) async {
    final index = environments.indexWhere((e) => e.id == id);
    final old = environments[index];
    final env = CellarEnvironment(
      old.id,
      old.name,
      old.template,
      managedRuntimeId: old.managedRuntimeId,
      launchSettings: old.launchSettings,
      sync: old.sync,
      dxvk: dxvkKey == null ? null : LockedDxvk(dxvkKey, '0' * 64),
      vkd3d: vkKey == null ? null : LockedDxvk(vkKey, '1' * 64),
    );
    environments[index] = env;
    return env;
  }

  @override
  Future<CellarEnvironment> switchRunner(String id, String runtimeId) async {
    final index = environments.indexWhere((e) => e.id == id);
    final old = environments[index];
    final env = CellarEnvironment(
      old.id,
      old.name,
      old.template,
      managedRuntimeId: runtimeId,
      launchSettings: old.launchSettings,
      sync: old.sync,
      dxvk: old.dxvk,
      vkd3d: old.vkd3d,
    );
    environments[index] = env;
    return env;
  }

  @override
  Future<List<ComponentEntry>> listComponents() async => [...components];
  String? removalError;
  ComponentKey? removedKey;
  @override
  Future<List<ComponentStorageEntry>> listComponentStorage() async => [
    for (final component in components.where((c) => c.installed))
      ComponentStorageEntry(
        component.key,
        component.name,
        const ComponentSize(10 * 1024 * 1024, 12 * 1024 * 1024, 12),
      ),
  ];
  @override
  Future<ComponentRemoval> removeComponent(ComponentKey key) async {
    if (removalError != null) {
      throw CellarException('component_in_use', removalError!);
    }
    final i = components.indexWhere((c) => c.key == key);
    final c = components[i];
    components[i] = ComponentEntry(
      key: c.key,
      name: c.name,
      kind: c.kind,
      provider: c.provider,
      license: c.license,
      sourceUrl: c.sourceUrl,
      artifactUrl: c.artifactUrl,
      sha256: c.sha256,
      hostCompatible: c.hostCompatible,
      installed: false,
      sizeBytes: c.sizeBytes,
    );
    removedKey = key;
    return ComponentRemoval(
      key,
      const ComponentSize(10 * 1024 * 1024, 12 * 1024 * 1024, 12),
    );
  }

  @override
  Future<void> importComponent(String manifestPath) async {
    components.add(
      ComponentEntry(
        key: const ComponentKey(
          'dxvk',
          'fixture',
          'linux',
          'x86_64',
          'windows-pe',
        ),
        name: 'DXVK fixture',
        kind: 'dxvk',
        provider: 'Mock provider',
        license: 'Zlib',
        sourceUrl: 'https://example.com/source',
        artifactUrl: 'https://example.com/archive',
        sha256: '0' * 64,
        hostCompatible: true,
        installed: false,
      ),
    );
  }

  @override
  Future<ComponentTask> installComponent(
    ComponentKey key, {
    String? localArchive,
  }) async {
    final task = ComponentTask(
      id: 'install-1',
      key: key,
      status: InstallStatus.succeeded,
      phase: 'complete',
      bytesProcessed: 1,
      payloadPath: '/test/installed',
    );
    installTasks.add(task);
    return task;
  }

  @override
  Future<List<ComponentTask>> listInstallTasks() async => [...installTasks];
  @override
  Future<ComponentTask> cancelInstall(String taskId) async =>
      installTasks.single;
  final snapshots = <PrefixSnapshot>[];
  final snapshotTasks = <SnapshotTask>[];
  @override
  Future<List<PrefixSnapshot>> listSnapshots(String environmentId) async =>
      snapshots.where((s) => s.environmentId == environmentId).toList();
  @override
  Future<SnapshotTask> createSnapshot(String environmentId, String name) async {
    final record = PrefixSnapshot(
      id: 'snapshot-${snapshots.length}',
      environmentId: environmentId,
      name: name,
      createdUnixMs: 1,
      logicalBytes: 1024,
      treeSha256: '0' * 64,
    );
    snapshots.add(record);
    final task = SnapshotTask(
      id: 'task-${snapshotTasks.length}',
      environmentId: environmentId,
      operation: SnapshotOperation.create,
      status: InstallStatus.succeeded,
      phase: 'complete',
      bytesProcessed: 1024,
      snapshot: record,
    );
    snapshotTasks.add(task);
    return task;
  }

  @override
  Future<SnapshotTask> restoreSnapshot(
    String environmentId,
    String snapshotId,
  ) async {
    final record = PrefixSnapshot(
      id: 'snapshot-${snapshots.length}',
      environmentId: environmentId,
      name: 'Recovery',
      createdUnixMs: 2,
      logicalBytes: 2048,
      treeSha256: '1' * 64,
    );
    snapshots.add(record);
    final task = SnapshotTask(
      id: 'task-${snapshotTasks.length}',
      environmentId: environmentId,
      operation: SnapshotOperation.restore,
      status: InstallStatus.succeeded,
      phase: 'complete',
      bytesProcessed: 2048,
      snapshot: record,
    );
    snapshotTasks.add(task);
    return task;
  }

  @override
  Future<SnapshotTask> migrateRunner(
    String environmentId,
    String runtimeId,
  ) async {
    final index = environments.indexWhere((e) => e.id == environmentId);
    final old = environments[index];
    final record = PrefixSnapshot(
      id: 'snapshot-${snapshots.length}',
      environmentId: environmentId,
      name: 'Before Wine version migration',
      createdUnixMs: 3,
      logicalBytes: 2048,
      treeSha256: '2' * 64,
      managedRuntimeId: old.managedRuntimeId,
      dxvk: old.dxvk,
      vkd3d: old.vkd3d,
    );
    snapshots.add(record);
    environments[index] = CellarEnvironment(
      old.id,
      old.name,
      old.template,
      dxvk: old.dxvk,
      managedRuntimeId: runtimeId,
      launchSettings: old.launchSettings,
      sync: old.sync,
    );
    final task = SnapshotTask(
      id: 'task-${snapshotTasks.length}',
      environmentId: environmentId,
      operation: SnapshotOperation.migrate,
      status: InstallStatus.succeeded,
      phase: 'complete',
      bytesProcessed: 2048,
      snapshot: record,
    );
    snapshotTasks.add(task);
    return task;
  }

  @override
  Future<List<SnapshotTask>> listSnapshotTasks() async => [...snapshotTasks];
  @override
  Future<SnapshotTask> cancelSnapshot(String taskId) async =>
      snapshotTasks.singleWhere((task) => task.id == taskId);

  final backupTasks = <BackupTask>[];
  @override
  Future<BackupTask> exportBackup(String environmentId, String path) async {
    final task = BackupTask(
      id: 'export-1',
      operation: 'export',
      path: path,
      status: InstallStatus.succeeded,
      phase: 'complete',
      bytesProcessed: 0,
    );
    backupTasks.add(task);
    return task;
  }

  @override
  Future<BackupTask> importBackup(String path, String newName) async {
    final env = await createEnvironment(newName, EnvironmentTemplate.custom);
    final task = BackupTask(
      id: 'import-1',
      operation: 'import',
      path: path,
      status: InstallStatus.succeeded,
      phase: 'complete',
      bytesProcessed: 0,
      environment: env,
    );
    backupTasks.add(task);
    return task;
  }

  @override
  Future<List<BackupTask>> listBackupTasks() async => [...backupTasks];
  @override
  Future<BackupTask> cancelBackup(String id) async =>
      backupTasks.singleWhere((t) => t.id == id);
  @override
  Future<void> close() async {}
}

void main() {
  testWidgets('portable backup import creates a separate environment', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1400, 1000));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = MockCellar();
    await mock.createEnvironment('Original', EnvironmentTemplate.custom);
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Import backup'));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.widgetWithText(TextField, 'Backup file path'),
      '/tmp/environment.cellar',
    );
    await tester.enterText(
      find.widgetWithText(TextField, 'New environment name'),
      'Restored',
    );
    await tester.tap(find.text('Import'));
    await tester.pumpAndSettle();
    expect(mock.backupTasks.single.operation, 'import');
    await tester.tap(find.text('Close'));
    await tester.pumpAndSettle();
    expect(mock.environments.map((e) => e.name), ['Original', 'Restored']);
    await tester.pumpWidget(const SizedBox.shrink());
  });
  testWidgets(
    'shows allocated component storage and protects referenced removals',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(1200, 800));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      const key = ComponentKey('dxvk', '1', 'linux', 'x86_64', 'windows-pe');
      final mock = MockCellar()
        ..components.add(
          ComponentEntry(
            key: key,
            name: 'Installed fixture',
            kind: 'dxvk',
            provider: 'Test',
            license: 'Zlib',
            sourceUrl: 'https://example.com',
            artifactUrl: 'https://example.com/archive',
            sha256: '0' * 64,
            hostCompatible: true,
            installed: true,
            sizeBytes: 1024,
          ),
        )
        ..removalError = 'Office selects this graphics version';
      await tester.pumpWidget(CellarApp(client: mock));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Components'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Storage & removal'));
      await tester.pumpAndSettle();
      expect(find.text('Installed component storage'), findsOneWidget);
      expect(find.textContaining('12.00 MiB allocated'), findsOneWidget);
      expect(find.textContaining('10.00 MiB logical'), findsOneWidget);
      await tester.tap(find.text('Remove'));
      await tester.pumpAndSettle();
      expect(mock.removedKey, isNull);
      await tester.tap(find.text('Remove version'));
      await tester.pumpAndSettle();
      expect(find.text('Office selects this graphics version'), findsOneWidget);
      expect(mock.components.single.installed, isTrue);
      mock.removalError = null;
      await tester.tap(find.text('Remove'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Remove version'));
      await tester.pumpAndSettle();
      expect(mock.removedKey, key);
      expect(find.text('No installed component versions.'), findsOneWidget);
      await tester.tap(find.text('Close'));
      await tester.pumpAndSettle();
      expect(mock.components.single.installed, isFalse);
      expect(find.text('Installed fixture'), findsOneWidget);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets('opens native Wine tools through the selected managed runner', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1200, 800));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = MockCellar()
      ..runtimes.add(
        const RuntimeInfo('managed-test', 'Managed Wine', '/runtime/bin/wine'),
      )
      ..environments.add(
        const CellarEnvironment(
          'tools',
          'Native tools',
          EnvironmentTemplate.custom,
          managedRuntimeId: 'managed-test',
        ),
      );
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Wine tools'));
    await tester.pumpAndSettle();
    expect(find.text('Wine tools · Native tools'), findsOneWidget);
    expect(find.text('Managed Wine'), findsWidgets);
    expect(find.text('Wine configuration'), findsWidgets);
    expect(find.textContaining('drive mappings'), findsOneWidget);
    await tester.tap(find.text('Open tool'));
    await tester.pumpAndSettle();
    expect(mock.lastTool!.environmentId, 'tools');
    expect(mock.lastTool!.runtimeId, 'managed-test');
    expect(mock.lastTool!.kind, NativeToolKind.winecfg);
    expect(find.textContaining('Fixture output'), findsOneWidget);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  test('native tool request serializes only the relevant typed parameters', () {
    const request = NativeToolRequest(
      environmentId: 'env',
      runtimeId: 'system-wine',
      kind: NativeToolKind.msiInstall,
      msiPath: '/tmp/installer with spaces.msi',
    );
    expect(request.toJson(), {
      'environment_id': 'env',
      'runtime_id': 'system-wine',
      'display': 'auto',
      'tool': {'kind': 'msi_install', 'path': '/tmp/installer with spaces.msi'},
    });
  });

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

  testWidgets(
    'environment defaults and saved shortcut overrides are independent',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(1400, 1000));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final mock = MockCellar();
      final env = await mock.createEnvironment(
        'Office',
        EnvironmentTemplate.application,
      );
      await mock.registerApplication(
        'Writer',
        LaunchRequest(
          environmentId: env.id,
          runtimeId: 'wine',
          executable: '/test/writer.exe',
        ),
      );
      await tester.pumpWidget(CellarApp(client: mock));
      await tester.pumpAndSettle();
      // Environment settings are edited
      // independently and do not change the shortcut's explicit overrides.
      await tester.tap(find.text('Environments').first);
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Launch defaults'));
      await tester.pumpAndSettle();
      final envField = find.byWidgetPredicate(
        (widget) =>
            widget is TextField &&
            widget.decoration?.labelText == 'Environment variables',
      );
      await tester.ensureVisible(envField);
      await tester.enterText(envField, 'CELLAR_DEFAULT=value');
      await tester.tap(find.text('Save settings'));
      await tester.pumpAndSettle();
      expect(
        mock.environments.single.launchSettings.environment['CELLAR_DEFAULT'],
        'value',
      );
      expect(
        mock.applications.single.launch.launchSettings.environment,
        isEmpty,
      );
      // Return to the saved application panel and edit an explicit unset.
      await tester.tap(find.text('Library').first);
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Launch overrides'));
      await tester.pumpAndSettle();
      await tester.ensureVisible(envField);
      await tester.enterText(envField, 'CELLAR_DEFAULT');
      await tester.tap(find.text('Save settings'));
      await tester.pumpAndSettle();
      expect(mock.applications.single.launch.launchSettings.environment, {
        'CELLAR_DEFAULT': null,
      });
      expect(
        mock.environments.single.launchSettings.environment['CELLAR_DEFAULT'],
        'value',
      );
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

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
  testWidgets('imports catalog manifest and requests verified local install', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1200, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = MockCellar();
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Components'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Import manifest'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextFormField), '/test/component.json');
    await tester.tap(find.text('Continue'));
    await tester.pumpAndSettle();
    expect(find.text('DXVK fixture'), findsOneWidget);
    await tester.tap(find.text('Install local archive'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextFormField), '/test/dxvk.tar.gz');
    await tester.tap(find.text('Continue'));
    await tester.pumpAndSettle();
    expect(mock.installTasks.single.status, InstallStatus.succeeded);
    expect(find.text('/test/installed'), findsOneWidget);
    await tester.pumpWidget(const SizedBox.shrink());
  });
  testWidgets('selects per-environment graphics and reverts selection', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1200, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = MockCellar();
    await mock.createEnvironment('Office', EnvironmentTemplate.application);
    mock.components.add(
      ComponentEntry(
        key: const ComponentKey('dxvk', '3.1', 'linux', 'x86_64', 'windows-pe'),
        name: 'DXVK 3.1',
        kind: 'dxvk',
        provider: 'Mock',
        license: 'Zlib',
        sourceUrl: 'https://example.com/source',
        artifactUrl: 'https://example.com/archive',
        sha256: '0' * 64,
        hostCompatible: true,
        installed: true,
      ),
    );
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Graphics'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('DXVK 3.1'));
    await tester.pumpAndSettle();
    expect(mock.environments.single.dxvk?.key.version, '3.1');
    await tester.tap(find.byTooltip('Graphics'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Wine builtin'));
    await tester.pumpAndSettle();
    expect(mock.environments.single.dxvk, isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });
  testWidgets('locked environment only offers its pinned managed runtime', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1200, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = MockCellar();
    mock.runtimes.addAll([
      const RuntimeInfo('managed-a', 'Wine A (WoW64)', '/runner/a/bin/wine'),
      const RuntimeInfo('managed-b', 'Wine B (WoW64)', '/runner/b/bin/wine'),
    ]);
    mock.environments.add(
      const CellarEnvironment(
        'env-one',
        'Pinned environment',
        EnvironmentTemplate.custom,
        managedRuntimeId: 'managed-b',
      ),
    );
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    expect(find.textContaining('Locked: Wine B'), findsOneWidget);
    await tester.tap(find.text('Run EXE'));
    await tester.pumpAndSettle();
    expect(find.text('Wine B (WoW64)'), findsOneWidget);
    expect(find.text('Wine A (WoW64)'), findsNothing);
    expect(find.text('System wine'), findsNothing);
    await tester.enterText(find.byType(TextFormField).first, '/test/app.exe');
    await tester.tap(find.text('Launch'));
    await tester.pumpAndSettle();
    expect(mock.sessions.single.runtimeId, 'managed-b');
    await tester.pumpWidget(const SizedBox.shrink());
  });
  testWidgets('creates and confirms restoration of a prefix snapshot', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1200, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = MockCellar();
    await mock.createEnvironment('Office', EnvironmentTemplate.application);
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Snapshots'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'Before upgrade');
    await tester.tap(find.text('Create snapshot'));
    await tester.pumpAndSettle();
    expect(mock.snapshots.single.name, 'Before upgrade');
    expect(find.text('Before upgrade'), findsOneWidget);
    await tester.tap(find.text('Restore'));
    await tester.pumpAndSettle();
    expect(find.text('Restore and keep recovery'), findsOneWidget);
    expect(mock.snapshotTasks.length, 1);
    await tester.tap(find.text('Restore and keep recovery'));
    await tester.pumpAndSettle();
    expect(mock.snapshotTasks.last.operation, SnapshotOperation.restore);
    expect(find.text('Recovery'), findsOneWidget);
    await tester.tap(find.text('Close'));
    await tester.pumpAndSettle();
    await tester.pumpWidget(const SizedBox.shrink());
  });
  testWidgets('confirms managed runner migration and exposes recovery', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1200, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = MockCellar();
    mock.runtimes.addAll([
      const RuntimeInfo('managed-a', 'Wine A (WoW64)', '/runner/a/bin/wine'),
      const RuntimeInfo('managed-b', 'Wine B (WoW64)', '/runner/b/bin/wine'),
    ]);
    mock.environments.add(
      const CellarEnvironment(
        'env-1',
        'Migratable',
        EnvironmentTemplate.custom,
        managedRuntimeId: 'managed-a',
      ),
    );
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Snapshots'));
    await tester.pumpAndSettle();
    expect(find.text('Current runner: Wine A (WoW64)'), findsOneWidget);
    await tester.tap(find.text('Migrate Wine'));
    await tester.pumpAndSettle();
    expect(find.text('Migrate and keep recovery'), findsOneWidget);
    expect(mock.snapshotTasks, isEmpty);
    await tester.tap(find.text('Migrate and keep recovery'));
    await tester.pumpAndSettle();
    expect(mock.snapshotTasks.single.operation, SnapshotOperation.migrate);
    expect(mock.environments.single.managedRuntimeId, 'managed-b');
    expect(mock.snapshots.single.managedRuntimeId, 'managed-a');
    expect(find.text('Current runner: Wine B (WoW64)'), findsOneWidget);
    expect(find.text('Before Wine version migration'), findsOneWidget);
    await tester.tap(find.text('Close'));
    await tester.pumpAndSettle();
    await tester.pumpWidget(const SizedBox.shrink());
  });
  testWidgets('VKD3D selects its installed DXVK dependency without snapshots', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1200, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = MockCellar();
    await mock.createEnvironment('Gaming', EnvironmentTemplate.gaming);
    mock.components.addAll([
      ComponentEntry(
        key: const ComponentKey('dxvk', '3.1', 'linux', 'x86_64', 'windows-pe'),
        name: 'DXVK 3.1',
        kind: 'dxvk',
        provider: 'Fixture',
        license: 'Zlib',
        sourceUrl: 'https://example.com',
        artifactUrl: 'https://example.com',
        sha256: '0' * 64,
        hostCompatible: true,
        installed: true,
      ),
      ComponentEntry(
        key: const ComponentKey(
          'vkd3d-proton',
          '3.2',
          'linux',
          'x86_64',
          'windows-pe',
        ),
        name: 'VKD3D-Proton 3.2',
        kind: 'vkd3d',
        provider: 'Fixture',
        license: 'LGPL',
        sourceUrl: 'https://example.com',
        artifactUrl: 'https://example.com',
        sha256: '1' * 64,
        hostCompatible: true,
        installed: true,
      ),
    ]);
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('DirectX 12'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('VKD3D-Proton 3.2 + DXVK 3.1'));
    await tester.pumpAndSettle();
    expect(mock.environments.single.dxvk?.key.version, '3.1');
    expect(mock.environments.single.vkd3d?.key.version, '3.2');
    expect(mock.snapshots, isEmpty);
    expect(mock.snapshotTasks, isEmpty);
    await tester.tap(find.byTooltip('Graphics'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Wine builtin (disable VKD3D-Proton too)'));
    await tester.pumpAndSettle();
    expect(mock.environments.single.dxvk, isNull);
    expect(mock.environments.single.vkd3d, isNull);
    expect(mock.snapshots, isEmpty);
    await tester.pumpWidget(const SizedBox.shrink());
  });
  testWidgets(
    'direct runner switch does not create snapshot or migration task',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(1200, 900));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final mock = MockCellar();
      mock.runtimes.addAll([
        const RuntimeInfo('managed-a', 'Wine A', '/runner/a/bin/wine'),
        const RuntimeInfo('managed-b', 'Wine B', '/runner/b/bin/wine'),
      ]);
      mock.environments.add(
        const CellarEnvironment(
          'env-one',
          'Daily Wine',
          EnvironmentTemplate.custom,
          managedRuntimeId: 'managed-a',
        ),
      );
      await tester.pumpWidget(CellarApp(client: mock));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Switch Wine runner'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Wine B'));
      await tester.pumpAndSettle();
      expect(mock.environments.single.managedRuntimeId, 'managed-b');
      expect(mock.snapshots, isEmpty);
      expect(mock.snapshotTasks, isEmpty);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );
}
