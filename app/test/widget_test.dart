// SPDX-License-Identifier: GPL-3.0-only
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:wine_cellar/core/client.dart';
import 'package:wine_cellar/core/desktop_client.dart';
import 'package:wine_cellar/core/models.dart';
import 'package:wine_cellar/main.dart';

Future<void> openBottle(WidgetTester tester, String id) async {
  final tile = find.byKey(ValueKey('open-bottle-$id'));
  await tester.ensureVisible(tile);
  await tester.tap(tile);
  await tester.pumpAndSettle();
}

Future<void> tapBottleAction(WidgetTester tester, String label) async {
  final target = find.byTooltip(label);
  await tester.ensureVisible(target);
  await tester.pumpAndSettle();
  await tester.tap(target);
}

class MockCellar implements CellarClient {
  @override
  Future<PrefixConfiguration> configurePrefix(
    String environmentId,
    String runtimeId,
    PrefixConfigOperation operation,
  ) async => const PrefixConfiguration([], []);

  final environments = <CellarEnvironment>[];
  bool diagnosticsAvailable = false;
  @override
  Future<HostInfo> hello() async => HostInfo('mock', 'test', [
    const Capability('runtime_discovery', true, 'Mock host capability'),
    const Capability('snapshots', true, 'Snapshot capability'),
    const Capability('managed_deletion', true, 'Managed deletion'),
    const Capability('program_discovery', true, 'Program discovery'),
    const Capability('portable_backups', true, 'Portable backup capability'),
    const Capability('runner_migration', true, 'Migration capability'),
    const Capability('mangohud', true, 'MangoHud found'),
    const Capability('gamemode', false, 'GameMode unavailable'),
    if (diagnosticsAvailable)
      const Capability('session_diagnostics', true, 'Diagnostics capability'),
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
  Future<CellarEnvironment> renameEnvironment(String id, String name) async {
    final index = environments.indexWhere((e) => e.id == id);
    final old = environments[index];
    final updated = CellarEnvironment(
      old.id,
      name,
      old.template,
      dxvk: old.dxvk,
      vkd3d: old.vkd3d,
      nvapi: old.nvapi,
      managedRuntimeId: old.managedRuntimeId,
      defaultRuntimeId: old.defaultRuntimeId,
      launchSettings: old.launchSettings,
      sync: old.sync,
    );
    environments[index] = updated;
    return updated;
  }

  @override
  Future<CellarApplication> updateApplication(
    String id,
    ApplicationEdit edit,
  ) async {
    final index = applications.indexWhere((a) => a.id == id);
    final old = applications[index];
    final updated = CellarApplication(
      old.id,
      edit.name,
      LaunchRequest(
        environmentId: old.launch.environmentId,
        runtimeId: old.launch.runtimeId,
        executable: edit.executable,
        arguments: edit.arguments,
        display: edit.display,
        wineDebug: edit.wineDebug,
        launchSettings: old.launch.launchSettings,
      ),
    );
    applications[index] = updated;
    return updated;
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
  Future<PrefixDiagnostics> prefixDiagnostics(String environmentId) async =>
      const PrefixDiagnostics(
        PrefixStatus.recoveryRequired,
        'A stale marker remains.',
        recordedRuntimeId: 'wine',
        canVerifyRecovery: true,
      );
  String? recoveredPrefix;
  @override
  Future<PrefixDiagnostics> verifyPrefixRecovery(String environmentId) async {
    recoveredPrefix = environmentId;
    return const PrefixDiagnostics(PrefixStatus.untracked, 'Verified idle.');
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
    SyncPreference sync, {
    bool updateDefaultRunner = false,
    String? defaultRuntimeId,
  }) async {
    final index = environments.indexWhere((env) => env.id == environmentId);
    final old = environments[index];
    final updated = CellarEnvironment(
      old.id,
      old.name,
      old.template,
      dxvk: old.dxvk,
      vkd3d: old.vkd3d,
      nvapi: old.nvapi,
      managedRuntimeId: old.managedRuntimeId,
      defaultRuntimeId: updateDefaultRunner
          ? defaultRuntimeId
          : old.defaultRuntimeId,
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

  final discovered = <ProgramCandidate>[];
  final skippedDiscoveries = <SkippedShortcut>[];
  final ignoredDiscoveries = <String>{};
  int discoveryRefreshes = 0;
  @override
  Future<ProgramDiscovery> discoverPrograms(String environmentId) async {
    discoveryRefreshes++;
    return ProgramDiscovery(
      discovered
          .map(
            (candidate) => ProgramCandidate(
              id: candidate.id,
              revision: candidate.revision,
              name: candidate.name,
              source: candidate.source,
              executable: candidate.executable,
              arguments: candidate.arguments,
              workingDirectory: candidate.workingDirectory,
              ignored: ignoredDiscoveries.contains(candidate.id),
              savedApplicationId: applications
                  .where(
                    (a) =>
                        a.launch.environmentId == environmentId &&
                        a.launch.executable == candidate.executable,
                  )
                  .firstOrNull
                  ?.id,
            ),
          )
          .toList(),
      discovered.length + skippedDiscoveries.length,
      skippedDiscoveries.length,
      false,
      skippedShortcuts: skippedDiscoveries,
    );
  }

  @override
  Future<CellarApplication> addDiscoveredProgram(
    String environmentId,
    ProgramCandidate candidate,
    String name,
    String runtimeId,
  ) => registerApplication(
    name,
    LaunchRequest(
      environmentId: environmentId,
      runtimeId: runtimeId,
      executable: candidate.executable,
      arguments: candidate.arguments,
      launchSettings: LaunchSettings(
        workingDirectory: candidate.workingDirectory,
      ),
    ),
  );
  @override
  Future<void> ignoreDiscoveredProgram(
    String environmentId,
    String programId,
    bool ignored,
  ) async {
    if (ignored) {
      ignoredDiscoveries.add(programId);
    } else {
      ignoredDiscoveries.remove(programId);
    }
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
  Future<void> deleteEnvironment(String id, String confirmedName) async {
    final env = environments.singleWhere((e) => e.id == id);
    if (env.name != confirmedName) throw StateError('Environment changed');
    if (snapshots.any((s) => s.environmentId == id)) {
      throw StateError('Delete internal snapshots individually first');
    }
    environments.removeWhere((e) => e.id == id);
    applications.removeWhere((a) => a.launch.environmentId == id);
  }

  @override
  Future<void> deleteSnapshot(String environmentId, String id) async {
    snapshots.removeWhere(
      (s) =>
          s.id == id && s.environmentId == environmentId && !s.pendingRecovery,
    );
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
      nvapi: old.nvapi,
      managedRuntimeId: old.managedRuntimeId,
      defaultRuntimeId: old.defaultRuntimeId,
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
      defaultRuntimeId: old.defaultRuntimeId,
      launchSettings: old.launchSettings,
      sync: old.sync,
      dxvk: dxvkKey == null ? null : LockedDxvk(dxvkKey, '0' * 64),
      vkd3d: vkKey == null ? null : LockedDxvk(vkKey, '1' * 64),
      nvapi: old.nvapi,
    );
    environments[index] = env;
    return env;
  }

  @override
  Future<CellarEnvironment> selectNvapi(String id, ComponentKey? key) async {
    final old = environments.singleWhere((e) => e.id == id);
    return selectGraphicsStack(id, old.dxvk?.key, old.vkd3d?.key, key);
  }

  @override
  Future<CellarEnvironment> selectGraphicsStack(
    String id,
    ComponentKey? dxvk,
    ComponentKey? vkd3d,
    ComponentKey? nvapi,
  ) async {
    final i = environments.indexWhere((e) => e.id == id);
    final old = environments[i];
    final updated = CellarEnvironment(
      old.id,
      old.name,
      old.template,
      managedRuntimeId: old.managedRuntimeId,
      defaultRuntimeId: old.defaultRuntimeId,
      launchSettings: old.launchSettings,
      sync: old.sync,
      dxvk: dxvk == null ? null : LockedDxvk(dxvk, '0' * 64),
      vkd3d: vkd3d == null ? null : LockedDxvk(vkd3d, '1' * 64),
      nvapi: nvapi == null ? null : LockedDxvk(nvapi, '2' * 64),
    );
    environments[i] = updated;
    return updated;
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
      nvapi: old.nvapi,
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
      localOnly: c.localOnly,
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

  LocalRunnerRequest? importedLocalRunner;
  String? selectedLocalArchive;
  @override
  Future<ComponentTask> importLocalRunner(LocalRunnerRequest request) async {
    importedLocalRunner = request;
    final key = ComponentKey(
      request.id,
      request.version,
      'linux',
      'x86_64',
      'glibc-wow64',
    );
    components.add(
      ComponentEntry(
        key: key,
        name: request.name,
        kind: 'runner',
        provider: 'Local archive',
        license: 'Unspecified (local archive)',
        sourceUrl: null,
        artifactUrl: null,
        sha256: '1' * 64,
        hostCompatible: true,
        installed: true,
        localOnly: true,
      ),
    );
    return installComponent(key, localArchive: request.path);
  }

  @override
  Future<ComponentTask> installComponent(
    ComponentKey key, {
    String? localArchive,
    String? expectedSha256,
  }) async {
    pinnedSha = expectedSha256;
    selectedLocalArchive = localArchive;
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

  String? pinnedSha;
  final cachedDownloads = <DownloadCacheEntry>[];
  final catalogUpdates = <CatalogUpdate>[];
  int checks = 0;
  @override
  Future<CatalogUpdateReport> checkCatalogUpdates() async {
    checks++;
    return CatalogUpdateReport(catalogUpdates, 0);
  }

  int upstreamChecks = 0;
  @override
  Future<UpstreamRelease> checkUpstreamRelease(
    UpstreamProvider provider,
  ) async {
    upstreamChecks++;
    return UpstreamRelease(
      provider: provider,
      repository: 'doitsujin/dxvk',
      releasesUrl: 'https://github.com/doitsujin/dxvk/releases',
      tag: 'v3.2.1',
      publishedAt: '2026-12-31T11:22:33Z',
    );
  }

  @override
  Future<List<DownloadCacheEntry>> listDownloadCache() async => [
    ...cachedDownloads,
  ];
  @override
  Future<void> discardDownload(String cacheId) async {
    cachedDownloads.removeWhere((e) => e.id == cacheId);
  }

  @override
  Future<ComponentTask> pauseInstall(String taskId) async {
    final i = installTasks.indexWhere((t) => t.id == taskId);
    final old = installTasks[i];
    final updated = ComponentTask(
      id: old.id,
      key: old.key,
      status: InstallStatus.paused,
      phase: 'paused',
      bytesProcessed: old.bytesProcessed,
      totalBytes: old.totalBytes,
    );
    installTasks[i] = updated;
    return updated;
  }

  @override
  Future<List<ComponentTask>> listInstallTasks() async => [...installTasks];
  @override
  Future<ComponentTask> cancelInstall(String taskId) async =>
      installTasks.single;
  bool lastRequireReflink = false;
  String? lastIncrementalBase;
  final snapshots = <PrefixSnapshot>[];
  final snapshotTasks = <SnapshotTask>[];
  @override
  Future<List<PrefixSnapshot>> listSnapshots(String environmentId) async =>
      snapshots.where((s) => s.environmentId == environmentId).toList();
  @override
  Future<SnapshotTask> createSnapshot(
    String environmentId,
    String name, {
    bool requireReflink = false,
    String? incrementalBase,
  }) async {
    lastRequireReflink = requireReflink;
    lastIncrementalBase = incrementalBase;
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
      nvapi: old.nvapi,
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

  Future<BackupTask> _fixtureBackup(
    String operation,
    String path, {
    String? name,
    String? environmentId,
  }) async {
    final env = name == null
        ? null
        : await createEnvironment(name, EnvironmentTemplate.custom);
    final task = BackupTask(
      id: 'task-${backupTasks.length}',
      operation: operation,
      path: path,
      status: InstallStatus.succeeded,
      phase: 'complete',
      bytesProcessed: 0,
      environment: env,
      environmentId: environmentId,
    );
    backupTasks.add(task);
    return task;
  }

  @override
  Future<BackupTask> duplicateEnvironment(String id, String name) =>
      _fixtureBackup('duplicate', '', name: name, environmentId: id);
  @override
  Future<BackupTask> exportConfig(String id, String path) =>
      _fixtureBackup('export_config', path, environmentId: id);
  @override
  Future<BackupTask> importConfig(String path, String name) =>
      _fixtureBackup('import_config', path, name: name);
  @override
  Future<BackupTask> importExternalPrefix(
    String path,
    String name,
    bool confirmedStopped,
  ) {
    if (!confirmedStopped) throw StateError('Stop external Wine first');
    return _fixtureBackup('import_external', path, name: name);
  }

  @override
  Future<List<BackupTask>> listBackupTasks() async => [...backupTasks];
  @override
  Future<BackupTask> cancelBackup(String id) async =>
      backupTasks.singleWhere((t) => t.id == id);
  @override
  Future<void> close() async {}
}

class StorageMockCellar extends MockCellar implements StorageDirectoryClient {
  String? opened;
  @override
  Future<String> currentStorageDirectory() async => '/local/current library';
  @override
  Future<String> openStorageDirectory(String path) async {
    opened = path;
    return path;
  }
}

void main() {
  testWidgets(
    'interrupted session history exposes only explicit idle recovery',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(1400, 1000));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final mock = MockCellar()..diagnosticsAvailable = true;
      final env = await mock.createEnvironment(
        'Recovered',
        EnvironmentTemplate.custom,
      );
      mock.sessions.add(
        CellarSession(
          id: 'interrupted-1',
          environmentId: env.id,
          runtimeId: 'wine',
          executable: '/test/lost.exe',
          state: SessionStatus.interrupted,
        ),
      );
      await tester.pumpWidget(CellarApp(client: mock));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Sessions'));
      await tester.pumpAndSettle();
      expect(find.text('interrupted'), findsOneWidget);
      expect(find.text('System wine'), findsNothing);
      expect(find.text('Prefix diagnostics'), findsNothing);
      await tester.tap(find.byKey(const ValueKey('session-interrupted-1')));
      await tester.pumpAndSettle();
      expect(find.text('System wine'), findsOneWidget);
      expect(find.text('Force-stop Bottle'), findsNothing);
      await tester.tap(find.text('Prefix diagnostics'));
      await tester.pumpAndSettle();
      expect(find.text('A stale marker remains.'), findsOneWidget);
      expect(mock.recoveredPrefix, isNull);
      await tester.tap(find.text('Verify idle and clear marker'));
      await tester.pumpAndSettle();
      expect(mock.recoveredPrefix, env.id);
      expect(find.text('Verified idle.'), findsOneWidget);
      await tester.tap(find.text('Close'));
      await tester.pumpAndSettle();
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    'optional game launch settings display host support and persist explicit selection',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(1400, 1000));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final mock = MockCellar();
      await mock.createEnvironment('Game', EnvironmentTemplate.gaming);
      await tester.pumpWidget(CellarApp(client: mock));
      await tester.pumpAndSettle();
      await openBottle(tester, mock.environments.first.id);
      await tapBottleAction(tester, 'Launch defaults');
      await tester.pumpAndSettle();
      await tester.tap(find.text('Performance'));
      await tester.pumpAndSettle();
      final hud = find.text('MangoHud');
      await tester.ensureVisible(hud);
      await tester.tap(hud);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Enable MangoHud').last);
      await tester.pumpAndSettle();
      final mode = find.text('GameMode');
      await tester.ensureVisible(mode);
      expect(find.textContaining('Not detected on host'), findsOneWidget);
      await tester.tap(mode);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Disable GameMode').last);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Save settings'));
      await tester.pumpAndSettle();
      final settings = mock.environments.single.launchSettings;
      expect(settings.mangohud, isTrue);
      expect(settings.gamemode, isFalse);
      expect(LaunchSettings.fromJson(settings.toJson()).mangohud, isTrue);
      expect(LaunchSettings.fromJson(settings.toJson()).gamemode, isFalse);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets('imports local runner archive and hides download controls', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1400, 1000));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = MockCellar();
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Components'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Import local Wine runner'));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.widgetWithText(TextField, 'Absolute archive path'),
      '/tmp/my-wine.tar.xz',
    );
    await tester.enterText(
      find.widgetWithText(TextField, 'Display name'),
      'Local Wine',
    );
    await tester.enterText(
      find.widgetWithText(TextField, 'Component ID'),
      'local-wine',
    );
    await tester.enterText(find.widgetWithText(TextField, 'Version'), '11.0');
    await tester.tap(find.text('Import and verify'));
    await tester.pumpAndSettle();
    expect(mock.importedLocalRunner?.path, '/tmp/my-wine.tar.xz');
    expect(mock.importedLocalRunner?.id, 'local-wine');
    expect(find.text('Local archive only'), findsOneWidget);
    expect(find.text('Reverify'), findsNothing);
    expect(find.text('Download'), findsNothing);
    await tester.tap(find.text('Reverify local archive'));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.descendant(
        of: find.byType(AlertDialog),
        matching: find.byType(TextField),
      ),
      '/tmp/same-wine.tar.xz',
    );
    await tester.tap(find.text('Continue'));
    await tester.pumpAndSettle();
    expect(mock.selectedLocalArchive, '/tmp/same-wine.tar.xz');
    await tester.pumpWidget(const SizedBox.shrink());
  });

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
      find.widgetWithText(TextField, 'New Bottle name'),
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
    await openBottle(tester, mock.environments.first.id);
    await tapBottleAction(tester, 'Wine tools');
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
    expect(find.textContaining('Fixture output'), findsNothing);
    await tester.tap(find.byKey(const ValueKey('session-session-1')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('View logs').last);
    await tester.pumpAndSettle();
    expect(find.textContaining('Fixture output'), findsOneWidget);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  test('prefix configuration and Windows version request serialize only typed values', () {
    expect(
      const PrefixConfigOperation.addDrive('D', '/tmp/my folder').toJson(),
      {'kind': 'add_drive', 'letter': 'D', 'path': '/tmp/my folder'},
    );
    expect(const PrefixConfigOperation.removeFont('font.ttf').toJson(), {
      'kind': 'remove_font',
      'name': 'font.ttf',
    });
    final req = NativeToolRequest(
      environmentId: 'env',
      runtimeId: 'system-wine',
      kind: NativeToolKind.windowsVersion,
      windowsVersion: 'win7',
    );
    expect(req.toJson()['tool'], {
      'kind': 'windows_version',
      'version': 'win7',
    });
  });

  testWidgets(
    'PulseAudio latency and DXVK HUD presets save explicit environment overrides',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(1400, 1200));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final mock = MockCellar();
      await mock.createEnvironment('Game presets', EnvironmentTemplate.gaming);
      await tester.pumpWidget(CellarApp(client: mock));
      await tester.pumpAndSettle();
      await openBottle(tester, mock.environments.first.id);
      await tapBottleAction(tester, 'Launch defaults');
      await tester.pumpAndSettle();
      expect(find.text('Environment variables'), findsNothing);
      await tester.tap(find.text('Compatibility and paths'));
      await tester.pumpAndSettle();
      final pulse = find.text('PulseAudio latency');
      await tester.ensureVisible(pulse);
      await tester.tap(pulse);
      await tester.pumpAndSettle();
      await tester.tap(find.text('60 ms').last);
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text('Display and graphics'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Display and graphics'));
      await tester.pumpAndSettle();
      final hud = find.text('DXVK HUD');
      await tester.ensureVisible(hud);
      await tester.tap(hud);
      await tester.pumpAndSettle();
      await tester.tap(find.text('FPS + frame times').last);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Save settings'));
      await tester.pumpAndSettle();
      expect(
        mock
            .environments
            .single
            .launchSettings
            .environment['PULSE_LATENCY_MSEC'],
        '60',
      );
      expect(
        mock.environments.single.launchSettings.environment['DXVK_HUD'],
        'fps,frametimes',
      );
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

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
    await tester.tap(find.text('New Bottle'));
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
      await tester.tap(find.text('Bottles').first);
      await tester.pumpAndSettle();
      await openBottle(tester, mock.environments.first.id);
      await tapBottleAction(tester, 'Launch defaults');
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text('Advanced launch control'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Advanced launch control'));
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
      await tester.ensureVisible(find.text('Advanced launch control'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Advanced launch control'));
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
    expect(find.text('Mock host capability'), findsNothing);
    await tester.tap(find.text('Host capabilities'));
    await tester.pumpAndSettle();
    expect(find.text('Mock host capability'), findsOneWidget);
    await tester.tap(find.text('Close'));
    await tester.pumpAndSettle();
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
    await openBottle(tester, mock.environments.first.id);
    await tester.tap(find.text('Run EXE'));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byType(TextFormField).first,
      '/test/Office.exe',
    );
    await tester.tap(find.text('Launch'));
    await tester.pumpAndSettle();
    expect(mock.sessions.single.executable, '/test/Office.exe');
    expect(find.text('Office.exe'), findsOneWidget);
    expect(find.text('exited'), findsOneWidget);
    expect(find.text('Exit code: 0'), findsNothing);
    expect(find.text('View logs'), findsNothing);
    await tester.tap(find.byKey(const ValueKey('session-session-1')));
    await tester.pumpAndSettle();
    expect(find.text('Exit code: 0'), findsOneWidget);
    expect(find.textContaining('Fixture output'), findsNothing);
    await tester.tap(find.text('View logs').last);
    await tester.pumpAndSettle();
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
    await openBottle(tester, mock.environments.first.id);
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
  testWidgets(
    'official upstream metadata is separately explicit and non-installing',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(1400, 900));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final mock = MockCellar();
      await tester.pumpWidget(CellarApp(client: mock));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Components').first);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Check catalog updates'));
      await tester.pumpAndSettle();
      expect(mock.upstreamChecks, 0);
      await tester.tap(find.text('Official upstream metadata'));
      await tester.pumpAndSettle();
      expect(mock.upstreamChecks, 0);
      await tester.tap(find.text('Check official release'));
      await tester.pumpAndSettle();
      expect(mock.upstreamChecks, 1);
      expect(find.text('Published tag: v3.2.1'), findsOneWidget);
      expect(mock.installTasks, isEmpty);
      expect(mock.components, isEmpty);
      await tester.tap(find.text('Close').last);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Close'));
      await tester.pumpAndSettle();
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets('checks pinned catalog explicitly and confirms new version', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1400, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = MockCellar();
    ComponentEntry version(String v, bool installed) => ComponentEntry(
      key: ComponentKey('dxvk', v, 'linux', 'x86_64', 'windows-pe'),
      name: 'DXVK $v',
      kind: 'dxvk',
      provider: 'Official',
      license: 'zlib',
      sourceUrl: 'https://example.com',
      artifactUrl: 'https://example.com/dxvk-$v.tar.gz',
      sha256: 'a' * 64,
      hostCompatible: true,
      installed: installed,
      sizeBytes: 1024,
    );
    final installed = version('1.0', true), available = version('2.0', false);
    mock.components.addAll([installed, available]);
    mock.catalogUpdates.add(CatalogUpdate(installed, available, null));
    mock.cachedDownloads.add(
      DownloadCacheEntry('id', available, 512, false, null),
    );
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Components').first);
    await tester.pumpAndSettle();
    expect(mock.checks, 0);
    await tester.tap(find.text('Check catalog updates'));
    await tester.pumpAndSettle();
    expect(mock.checks, 1);
    expect(mock.installTasks, isEmpty);
    await tester.tap(find.text('Review install'));
    await tester.pumpAndSettle();
    expect(mock.installTasks, isEmpty);
    await tester.tap(find.text('Download and verify'));
    await tester.pumpAndSettle();
    expect(mock.installTasks.single.key, available.key);
    expect(mock.pinnedSha, available.sha256);
    await tester.tap(find.text('Download cache'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Discard'));
    await tester.pumpAndSettle();
    expect(mock.cachedDownloads.length, 1);
    await tester.tap(find.text('Discard cached bytes'));
    await tester.pumpAndSettle();
    expect(mock.cachedDownloads, isEmpty);
    await tester.tap(find.text('Close'));
    await tester.pumpAndSettle();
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
    await openBottle(tester, mock.environments.first.id);
    await tapBottleAction(tester, 'Graphics');
    await tester.pumpAndSettle();
    await tester.tap(find.text('DXVK 3.1'));
    await tester.pumpAndSettle();
    expect(mock.environments.single.dxvk?.key.version, '3.1');
    await tapBottleAction(tester, 'Graphics');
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
    await openBottle(tester, mock.environments.first.id);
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
  testWidgets('explicit refresh, ignore and add installed program', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1400, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = MockCellar();
    await mock.createEnvironment('Office', EnvironmentTemplate.application);
    mock.discovered.add(
      const ProgramCandidate(
        id: 'candidate',
        revision: 'rev',
        name: 'Installed app',
        source: 'drive_c/ProgramData/Start Menu/Installed app.lnk',
        executable: '/prefix/drive_c/app.exe',
        arguments: ['literal argument', r';$(not executed)'],
      ),
    );
    mock.skippedDiscoveries.add(
      const SkippedShortcut(
        'drive_c/ProgramData/Start Menu/Help.lnk',
        'non_executable',
      ),
    );
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Library').first);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Discover installed programs'));
    await tester.pumpAndSettle();
    expect(mock.discoveryRefreshes, 0);
    await tester.tap(find.text('Refresh Start Menu'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Show skipped shortcuts'));
    await tester.pumpAndSettle();
    expect(find.text('Help.lnk'), findsOneWidget);
    expect(find.textContaining('Target is not an EXE'), findsOneWidget);
    await tester.tap(find.text('Close').last);
    await tester.pumpAndSettle();
    expect(find.text('Installed app'), findsOneWidget);
    expect(mock.applications, isEmpty);
    await tester.tap(find.text('Ignore'));
    await tester.pumpAndSettle();
    expect(find.text('Installed app'), findsNothing);
    await tester.tap(find.text('Show ignored'));
    await tester.pumpAndSettle();
    expect(find.text('Installed app'), findsOneWidget);
    await tester.tap(find.text('Unignore'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Add'));
    await tester.pumpAndSettle();
    expect(mock.applications, isEmpty);
    await tester.tap(find.text('Save discovered shortcut'));
    await tester.pumpAndSettle();
    expect(mock.applications.single.launch.arguments, [
      'literal argument',
      r';$(not executed)',
    ]);
    await tester.tap(find.text('Close'));
    await tester.pumpAndSettle();
    expect(find.text('Installed app'), findsOneWidget);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('Bottle task entry scopes sessions and can show all', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1400, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = MockCellar();
    final office = await mock.createEnvironment(
      'Office',
      EnvironmentTemplate.application,
    );
    final arcade = await mock.createEnvironment(
      'Arcade',
      EnvironmentTemplate.gaming,
    );
    mock.sessions.addAll([
      CellarSession(
        id: 'office',
        environmentId: office.id,
        runtimeId: 'wine',
        executable: '/test/office.exe',
        state: SessionStatus.exited,
        exitCode: 0,
      ),
      CellarSession(
        id: 'arcade',
        environmentId: arcade.id,
        runtimeId: 'wine',
        executable: '/test/arcade.exe',
        state: SessionStatus.exited,
        exitCode: 0,
      ),
    ]);
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    await openBottle(tester, office.id);
    await tapBottleAction(tester, 'View sessions');
    await tester.pumpAndSettle();
    expect(find.text('office.exe'), findsOneWidget);
    expect(find.text('arcade.exe'), findsNothing);
    await tester.tap(find.text('Show all sessions'));
    await tester.pumpAndSettle();
    expect(find.text('office.exe'), findsOneWidget);
    expect(find.text('arcade.exe'), findsOneWidget);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('Bottle add shortcut does not start the executable', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1400, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = MockCellar();
    final bottle = await mock.createEnvironment(
      'Office',
      EnvironmentTemplate.application,
    );
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    await openBottle(tester, bottle.id);
    await tester.ensureVisible(find.text('Add shortcut'));
    await tester.tap(find.text('Add shortcut'));
    await tester.pumpAndSettle();
    expect(find.text('Add shortcut · Office'), findsOneWidget);
    expect(find.text('Launch'), findsNothing);
    await tester.enterText(
      find.widgetWithText(TextFormField, 'Absolute EXE path'),
      '/test/app.exe',
    );
    final name = find.widgetWithText(TextFormField, 'Shortcut name');
    await tester.ensureVisible(name);
    await tester.enterText(name, 'Test shortcut');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Save shortcut'));
    await tester.pumpAndSettle();
    expect(mock.applications.single.name, 'Test shortcut');
    expect(mock.sessions, isEmpty);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('explicitly confirms snapshot and environment deletion', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1400, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = MockCellar();
    final office = await mock.createEnvironment(
      'Office',
      EnvironmentTemplate.application,
    );
    await mock.createEnvironment('Keep me', EnvironmentTemplate.custom);
    await mock.createSnapshot(office.id, 'Before upgrade');
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    await openBottle(tester, mock.environments.first.id);
    await tapBottleAction(tester, 'Delete Bottle');
    await tester.pumpAndSettle();
    expect(find.text('Permanently delete Office?'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(mock.environments.length, 2);
    await tapBottleAction(tester, 'Snapshots');
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Delete snapshot'));
    await tester.pumpAndSettle();
    expect(find.text('Permanently delete Before upgrade?'), findsOneWidget);
    await tester.tap(find.text('Permanently delete snapshot'));
    await tester.pumpAndSettle();
    expect(mock.snapshots, isEmpty);
    await tester.tap(find.text('Close'));
    await tester.pumpAndSettle();
    await tapBottleAction(tester, 'Delete Bottle');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Permanently delete Bottle'));
    await tester.pumpAndSettle();
    expect(mock.environments.single.name, 'Keep me');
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
    await openBottle(tester, mock.environments.first.id);
    await tapBottleAction(tester, 'Snapshots');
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
    await openBottle(tester, mock.environments.first.id);
    await tapBottleAction(tester, 'Snapshots');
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
  testWidgets('DXVK-NVAPI chooses compatible DXVK and disables atomically', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1200, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = MockCellar();
    await mock.createEnvironment('NVIDIA test', EnvironmentTemplate.gaming);
    ComponentEntry component(
      String id,
      String version,
      String kind,
      String name,
    ) => ComponentEntry(
      key: ComponentKey(id, version, 'linux', 'x86_64', 'windows-pe'),
      name: name,
      kind: kind,
      provider: 'Fixture',
      license: 'MIT',
      sourceUrl: 'https://example.com',
      artifactUrl: 'https://example.com',
      sha256: 'a' * 64,
      hostCompatible: true,
      installed: true,
    );
    mock.components.addAll([
      component('dxvk', '3.1', 'dxvk', 'DXVK 3.1'),
      component('dxvk-nvapi', '0.9.3', 'nvapi', 'DXVK-NVAPI 0.9.3'),
    ]);
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    await openBottle(tester, mock.environments.first.id);
    await tapBottleAction(tester, 'Graphics');
    await tester.pumpAndSettle();
    await tester.tap(find.text('DXVK-NVAPI settings (disabled)'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('DXVK-NVAPI 0.9.3 + DXVK 3.1'));
    await tester.pumpAndSettle();
    expect(mock.environments.single.dxvk?.key.version, '3.1');
    expect(mock.environments.single.nvapi?.key.version, '0.9.3');
    expect(mock.snapshotTasks, isEmpty);
    await tapBottleAction(tester, 'Graphics');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Wine builtin (disable DXVK-NVAPI too)'));
    await tester.pumpAndSettle();
    expect(mock.environments.single.dxvk, isNull);
    expect(mock.environments.single.nvapi, isNull);
    expect(mock.snapshotTasks, isEmpty);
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
    await openBottle(tester, mock.environments.first.id);
    await tapBottleAction(tester, 'DirectX 12');
    await tester.pumpAndSettle();
    await tester.tap(find.text('VKD3D-Proton 3.2 + DXVK 3.1'));
    await tester.pumpAndSettle();
    expect(mock.environments.single.dxvk?.key.version, '3.1');
    expect(mock.environments.single.vkd3d?.key.version, '3.2');
    expect(mock.snapshots, isEmpty);
    expect(mock.snapshotTasks, isEmpty);
    await tapBottleAction(tester, 'Graphics');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Wine builtin (disable VKD3D-Proton too)'));
    await tester.pumpAndSettle();
    expect(mock.environments.single.dxvk, isNull);
    expect(mock.environments.single.vkd3d, isNull);
    expect(mock.snapshots, isEmpty);
    await tester.pumpWidget(const SizedBox.shrink());
  });
  testWidgets(
    'unbound environment saves a default runner and preselects it on launch',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(1400, 1000));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final mock = MockCellar();
      mock.runtimes.add(
        const RuntimeInfo(
          'managed-default',
          'Preferred Wine',
          '/runner/bin/wine',
        ),
      );
      await mock.createEnvironment('Fresh Wine', EnvironmentTemplate.custom);
      await tester.pumpWidget(CellarApp(client: mock));
      await tester.pumpAndSettle();
      await openBottle(tester, mock.environments.first.id);
      await tapBottleAction(tester, 'Launch defaults');
      await tester.pumpAndSettle();
      await tester.tap(find.text('Default Wine runner'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Preferred Wine').last);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Save settings'));
      await tester.pumpAndSettle();
      expect(mock.environments.single.defaultRuntimeId, 'managed-default');
      expect(mock.environments.single.managedRuntimeId, isNull);
      expect(find.text('Default: Preferred Wine'), findsOneWidget);
      await tester.ensureVisible(find.text('Run EXE'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Run EXE'));
      await tester.pumpAndSettle();
      expect(find.text('Preferred Wine'), findsOneWidget);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      await tapBottleAction(tester, 'Launch defaults');
      await tester.pumpAndSettle();
      await tester.tap(find.text('Default Wine runner'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Choose on launch').last);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Save settings'));
      await tester.pumpAndSettle();
      expect(mock.environments.single.defaultRuntimeId, isNull);
      expect(mock.snapshots, isEmpty);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );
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
      await openBottle(tester, mock.environments.first.id);
      await tapBottleAction(tester, 'Switch Wine runner');
      await tester.pumpAndSettle();
      await tester.tap(find.text('Wine B'));
      await tester.pumpAndSettle();
      expect(mock.environments.single.managedRuntimeId, 'managed-b');
      expect(mock.snapshots, isEmpty);
      expect(mock.snapshotTasks, isEmpty);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );
  testWidgets(
    'renames environment and edits shortcut without changing bindings or overrides',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(1450, 1000));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final mock = MockCellar();
      final env = await mock.createEnvironment(
        'Original environment',
        EnvironmentTemplate.custom,
      );
      final app = await mock.registerApplication(
        'Original shortcut',
        LaunchRequest(
          environmentId: env.id,
          runtimeId: 'wine',
          executable: '/old.exe',
          arguments: const ['', 'line\nbreak', 'literal ; arg'],
          launchSettings: const LaunchSettings(mangohud: false),
        ),
      );
      await tester.pumpWidget(CellarApp(client: mock));
      await tester.pumpAndSettle();
      await openBottle(tester, mock.environments.first.id);
      await tapBottleAction(tester, 'Rename Bottle');
      await tester.pumpAndSettle();
      await tester.enterText(
        find.widgetWithText(TextFormField, 'Bottle name'),
        'Renamed environment',
      );
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      expect(mock.environments.single.id, env.id);
      expect(find.text('Renamed environment'), findsWidgets);
      await tester.tap(find.text('Library'));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Edit shortcut'));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.widgetWithText(TextFormField, 'Shortcut name'),
        'Edited shortcut',
      );
      await tester.enterText(
        find.widgetWithText(TextFormField, 'Absolute EXE path'),
        '/new.exe',
      );
      await tester.enterText(
        find.widgetWithText(TextFormField, 'WINEDEBUG (optional)'),
        '+seh',
      );
      await tester.ensureVisible(find.text('Add argument'));
      await tester.tap(find.text('Add argument'));
      await tester.pumpAndSettle();
      await tester.ensureVisible(
        find.widgetWithText(TextFormField, 'Argument 4'),
      );
      await tester.enterText(
        find.widgetWithText(TextFormField, 'Argument 4'),
        ' spaced ',
      );
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      expect(mock.applications.single.id, app.id);
      expect(mock.applications.single.launch.environmentId, env.id);
      expect(mock.applications.single.launch.runtimeId, 'wine');
      expect(mock.applications.single.launch.launchSettings.mangohud, false);
      expect(mock.applications.single.launch.arguments, [
        '',
        'line\nbreak',
        'literal ; arg',
        ' spaced ',
      ]);
      expect(mock.applications.single.launch.wineDebug, '+seh');
      expect(find.text('Edited shortcut'), findsOneWidget);
      expect(find.text('/new.exe'), findsOneWidget);
      expect(mock.snapshotTasks, isEmpty);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );
  testWidgets(
    'duplicates environment directly and imports external prefix after stopped confirmation',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(1450, 1000));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final mock = MockCellar();
      await mock.createEnvironment('Daily', EnvironmentTemplate.custom);
      await tester.pumpWidget(CellarApp(client: mock));
      await tester.pumpAndSettle();
      await openBottle(tester, mock.environments.first.id);
      await tapBottleAction(tester, 'Duplicate Bottle');
      await tester.pumpAndSettle();
      expect(find.text('Daily copy'), findsOneWidget);
      await tester.tap(find.widgetWithText(FilledButton, 'Duplicate'));
      await tester.pumpAndSettle();
      expect(mock.backupTasks.last.operation, 'duplicate');
      await tester.tap(find.text('Close'));
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.byTooltip('All Bottles'));
      await tester.tap(find.byTooltip('All Bottles'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Import backup'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Import portable backup').first);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Import external Wine prefix').last);
      await tester.pumpAndSettle();
      await tester.enterText(
        find.widgetWithText(TextField, 'External prefix path'),
        '/tmp/old-prefix',
      );
      await tester.enterText(
        find.widgetWithText(TextField, 'New Bottle name'),
        'Imported',
      );
      await tester.tap(find.widgetWithText(FilledButton, 'Import prefix'));
      await tester.pumpAndSettle();
      expect(mock.backupTasks.length, 1);
      await tester.tap(
        find.text('All external Wine programs and wineserver are stopped'),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Import prefix'));
      await tester.pumpAndSettle();
      expect(mock.backupTasks.last.operation, 'import_external');
      expect(mock.environments.map((e) => e.name), [
        'Daily',
        'Daily copy',
        'Imported',
      ]);
      await tester.tap(find.text('Close'));
      await tester.pumpAndSettle();
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );
  testWidgets('opens separate storage without changing current environment', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1400, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = StorageMockCellar();
    await mock.createEnvironment('Current', EnvironmentTemplate.custom);
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Settings'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Choose directory'));
    await tester.pumpAndSettle();
    expect(
      find.text('Current library: /local/current library'),
      findsOneWidget,
    );
    await tester.enterText(
      find.widgetWithText(TextField, 'Other storage directory (absolute path)'),
      '/mnt/storage with spaces',
    );
    await tester.tap(find.text('Open separate library'));
    await tester.pumpAndSettle();
    expect(mock.opened, '/mnt/storage with spaces');
    expect(mock.environments.single.name, 'Current');
    await tester.tap(find.text('Close'));
    await tester.pumpAndSettle();
    await tester.pumpWidget(const SizedBox.shrink());
  });
  testWidgets(
    'snapshot can require reflink or choose verified incremental base',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(1400, 1000));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final mock = MockCellar();
      final env = await mock.createEnvironment(
        'Office',
        EnvironmentTemplate.custom,
      );
      final base = await mock.createSnapshot(env.id, 'Base');
      await tester.pumpWidget(CellarApp(client: mock));
      await tester.pumpAndSettle();
      await openBottle(tester, mock.environments.first.id);
      await tapBottleAction(tester, 'Snapshots');
      await tester.pumpAndSettle();
      await tester.tap(find.text('Require copy-on-write snapshot'));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.widgetWithText(TextField, 'Snapshot name'),
        'Strict',
      );
      await tester.tap(find.text('Create snapshot'));
      await tester.pumpAndSettle();
      expect(mock.lastRequireReflink, true);
      expect(mock.lastIncrementalBase, isNull);
      await tester.tap(find.text('No incremental base'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Base').last);
      await tester.pumpAndSettle();
      await tester.enterText(
        find.widgetWithText(TextField, 'Snapshot name'),
        'Incremental',
      );
      await tester.ensureVisible(find.text('Create snapshot'));
      await tester.tap(find.text('Create snapshot'));
      await tester.pumpAndSettle();
      expect(mock.lastRequireReflink, false);
      expect(mock.lastIncrementalBase, base.snapshot!.id);
      await tester.tap(find.text('Close'));
      await tester.pumpAndSettle();
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );
}
