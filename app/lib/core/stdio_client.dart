// SPDX-License-Identifier: GPL-3.0-only
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'client.dart';
import 'desktop_client.dart';
import 'dependency_client.dart';
import 'models.dart';
import 'pocketnt_client.dart';

/// Private inherited pipes only: no network listener or shell command.
class StdioCellarClient
    implements
        CellarClient,
        DesktopClient,
        StorageDirectoryClient,
        PocketNtClient,
        DependencyClient {
  StdioCellarClient({String? executable, this.dataDirectory, bool? persistent})
    : persistent = persistent ?? executable == null,
      executable =
          executable ??
          Platform.environment['WINE_CELLAR_CORE'] ??
          '${File(Platform.resolvedExecutable).parent.path}/wine-cellar-core';

  final String executable;
  final String? dataDirectory;
  final bool persistent;
  Future<Process>? _starting;
  Process? _process;
  final Map<int, Completer<dynamic>> _pending = {};
  int _nextId = 1;
  bool _closed = false;
  StreamSubscription<String>? _stdout;
  StreamSubscription<List<int>>? _stderr;
  static const apiVersion = 1;

  Future<String> _desktop(List<String> arguments) async {
    if (!Platform.isLinux || !persistent) {
      throw const CellarException(
        'unsupported',
        'Desktop entries require the Linux manager',
      );
    }
    final result = await Process.run(executable, [
      '--cli',
      if (dataDirectory != null) ...['--data-dir', dataDirectory!],
      '--json',
      if (arguments.first != 'storage') 'desktop',
      ...arguments,
    ], runInShell: false).timeout(const Duration(seconds: 30));
    if (result.exitCode != 0) {
      throw CellarException('desktop_entry', result.stderr.toString().trim());
    }
    final value = jsonDecode(result.stdout.toString());
    if (value is! Map || value['path'] is! String) {
      throw const CellarException(
        'invalid_response',
        'Missing desktop entry path',
      );
    }
    return value['path'] as String;
  }

  @override
  Future<String> addDesktopEntry(String applicationId) =>
      _desktop(['add', applicationId]);

  @override
  Future<String> removeDesktopEntry(String applicationId) =>
      _desktop(['remove', applicationId]);

  @override
  Future<String> registerDesktopManager() => _desktop(['register-manager']);

  @override
  Future<String> unregisterDesktopManager() => _desktop(['unregister-manager']);

  @override
  Future<String> currentStorageDirectory() => _desktop(['storage', 'current']);

  @override
  Future<String> openStorageDirectory(String path) async {
    final prepared = await _desktop(['storage', 'prepare', path]);
    await Process.start(
      Platform.resolvedExecutable,
      ['--data-dir', prepared],
      mode: ProcessStartMode.detached,
      runInShell: false,
    );
    return prepared;
  }

  Future<Process> _start() async {
    if (_closed) throw const CellarException('closed', 'Core client is closed');
    final process = await Process.start(executable, [
      if (persistent) "--manager",
      if (dataDirectory != null) ...['--data-dir', dataDirectory!],
    ], runInShell: false);
    if (_closed) {
      process.kill();
      throw const CellarException('closed', 'Core client is closed');
    }
    _process = process;
    _stdout = process.stdout
        .transform(utf8.decoder)
        .transform(const LineSplitter())
        .listen(
          (line) => _receive(line, process),
          onError: (Object e) =>
              _broken('Invalid core output', source: process),
          onDone: () => _broken('Core output closed', source: process),
        );
    // Drain stderr so an unexpected diagnostic cannot block the child.
    _stderr = process.stderr.listen((_) {});
    unawaited(
      process.exitCode.then((code) {
        _broken('Core exited ($code)', source: process);
      }),
    );
    return process;
  }

  void _broken(String message, {Process? source}) {
    if (source != null && source != _process) return;
    final process = _process;
    _process = null;
    _starting = null;
    if (process != null) {
      unawaited(
        process.stdin.close().then<void>((_) {}, onError: (Object _) {}),
      );
    }
    for (final request in _pending.values) {
      if (!request.isCompleted) {
        request.completeError(CellarException('transport_error', message));
      }
    }
    _pending.clear();
  }

  void _receive(String line, Process source) {
    if (_process != source) return;
    try {
      final response = jsonDecode(line) as Map<String, dynamic>;
      if (response['api_version'] != apiVersion) {
        _broken('Incompatible core protocol');
        return;
      }
      final request = _pending.remove(response['id']);
      if (request == null) return; // e.g. late reply after a timeout
      if (response['status'] == 'ok') {
        request.complete(response['result']);
      } else {
        final error = response['error'];
        request.completeError(
          CellarException(
            error is Map ? error['code'].toString() : 'invalid_response',
            error is Map
                ? error['message'].toString()
                : 'Invalid core response',
          ),
        );
      }
    } catch (_) {
      _broken('Invalid core response');
    }
  }

  Future<dynamic> _call(String method, [Map<String, dynamic>? params]) async {
    if (_closed) throw const CellarException('closed', 'Core client is closed');
    final starting = _starting ??= _start();
    late final Process process;
    try {
      process = await starting;
    } catch (_) {
      if (_starting == starting) _starting = null;
      rethrow;
    }
    if (_closed) throw const CellarException('closed', 'Core client is closed');
    final id = _nextId++;
    final request = Completer<dynamic>();
    _pending[id] = request;
    try {
      process.stdin.writeln(
        jsonEncode({
          'api_version': apiVersion,
          'id': id,
          'method': method,
          'params': ?params,
        }),
      );
      final results = await Future.wait<dynamic>([
        process.stdin.flush(),
        request.future.timeout(
          Duration(
            seconds: method == "pocketnt_install"
                ? 100
                : method == "windows_processes" ||
                      method == "terminate_windows_process"
                ? 25
                : method == 'list_component_storage' ||
                      method == 'remove_component'
                ? 120
                : method == 'delete_environment' ||
                      method == 'delete_snapshot' ||
                      method == 'pocketnt_delete'
                ? 300
                : method == 'discover_programs' ||
                      method == 'add_discovered_program'
                ? 60
                : method == 'launch_dependency_step'
                ? 300
                : method == 'switch_runner'
                ? 90
                : 10,
          ),
        ),
      ], eagerError: true);
      return results[1];
    } finally {
      _pending.remove(id);
    }
  }

  @override
  Future<List<DependencyCatalogEntry>> inspectDependencyCatalog(
    String yaml,
    String kind,
  ) async =>
      ((await _call('inspect_dependency_catalog', {
            'index_yaml': yaml,
            'catalog_kind': kind,
          })) as List)
          .map(
            (v) => DependencyCatalogEntry.fromJson(v as Map<String, dynamic>),
          )
          .toList();

  @override
  Future<DependencyRecipe> inspectDependency(String yaml) async =>
      DependencyRecipe.fromJson(
        await _call('inspect_dependency', {'manifest_yaml': yaml})
            as Map<String, dynamic>,
      );

  @override
  Future<CellarSession> launchDependencyStep({
    required String environmentId,
    required String runtimeId,
    required String manifestYaml,
    required int stepIndex,
    required String localPath,
    required String expectedSha256,
  }) async => CellarSession.fromJson(
    await _call('launch_dependency_step', {
      'environment_id': environmentId,
      'runtime_id': runtimeId,
      'manifest_yaml': manifestYaml,
      'step_index': stepIndex,
      'local_path': localPath,
      'expected_sha256': expectedSha256,
    }) as Map<String, dynamic>,
  );

  @override
  Future<CellarSession> applyDependencyOverride({
    required String environmentId,
    required String runtimeId,
    required String manifestYaml,
    required int stepIndex,
  }) async => CellarSession.fromJson(
    await _call('apply_dependency_override', {
      'environment_id': environmentId,
      'runtime_id': runtimeId,
      'manifest_yaml': manifestYaml,
      'step_index': stepIndex,
    }) as Map<String, dynamic>,
  );

  @override
  Future<PocketNtOverview> pocketNtOverview() async =>
      PocketNtOverview.fromJson(
        await _call('pocketnt_overview') as Map<String, dynamic>,
      );
  @override
  Future<void> createPocketNtBottle(String name) async {
    await _call('pocketnt_create', {'name': name});
  }

  @override
  Future<void> deletePocketNtBottle(
    String bottleId,
    String confirmedName,
  ) async {
    await _call('pocketnt_delete', {
      'bottle_id': bottleId,
      'confirmed_name': confirmedName,
    });
  }

  @override
  Future<PocketNtOverview> installPocketNt({String? localArchive}) async =>
      PocketNtOverview.fromJson(
        await _call('pocketnt_install', {'local_archive': localArchive})
            as Map<String, dynamic>,
      );
  @override
  Future<PocketNtOverview> launchPocketNt(
    String bottleId, {
    required String mode,
    String? executable,
    List<String> arguments = const [],
  }) async => PocketNtOverview.fromJson(
    await _call('pocketnt_launch', {
      'bottle_id': bottleId,
      'mode': mode,
      'executable': executable,
      'arguments': arguments,
    }) as Map<String, dynamic>,
  );
  @override
  Future<String> pocketNtLogs(String bottleId) async =>
      await _call('pocketnt_logs', {'bottle_id': bottleId}) as String;

  @override
  Future<HostInfo> hello() async =>
      HostInfo.fromJson(await _call('hello') as Map<String, dynamic>);

  @override
  Future<List<CellarEnvironment>> listEnvironments() async =>
      (await _call('list_environments') as List)
          .map((e) => CellarEnvironment.fromJson(e as Map<String, dynamic>))
          .toList(growable: false);

  @override
  Future<CellarEnvironment> createEnvironment(
    String name,
    EnvironmentTemplate template,
  ) async => CellarEnvironment.fromJson(
    await _call('create_environment', {'name': name, 'template': template.name})
        as Map<String, dynamic>,
  );

  @override
  Future<CellarEnvironment> renameEnvironment(String id, String name) async =>
      CellarEnvironment.fromJson(
        await _call('rename_environment', {'environment_id': id, 'name': name})
            as Map<String, dynamic>,
      );

  @override
  Future<CellarApplication> updateApplication(
    String id,
    ApplicationEdit edit,
  ) async => CellarApplication.fromJson(
    await _call('update_application', {
      'application_id': id,
      'edit': edit.toJson(),
    }) as Map<String, dynamic>,
  );

  @override
  Future<List<RuntimeInfo>> listRuntimes() async =>
      (await _call('list_runtimes') as List)
          .map((e) => RuntimeInfo.fromJson(e as Map<String, dynamic>))
          .toList(growable: false);

  @override
  Future<CellarSession> startSession(LaunchRequest request) async =>
      CellarSession.fromJson(
        await _call('start_session', request.toJson()) as Map<String, dynamic>,
      );

  @override
  Future<PrefixConfiguration> configurePrefix(
    String environmentId,
    String runtimeId,
    PrefixConfigOperation operation,
  ) async => PrefixConfiguration.fromJson(
    await _call('configure_prefix', {
      'environment_id': environmentId,
      'runtime_id': runtimeId,
      'operation': operation.toJson(),
    }) as Map<String, dynamic>,
  );
  @override
  Future<CellarSession> launchTool(NativeToolRequest request) async =>
      CellarSession.fromJson(
        await _call('launch_tool', request.toJson()) as Map<String, dynamic>,
      );

  @override
  Future<List<CellarSession>> listSessions() async =>
      (await _call('list_sessions') as List)
          .map((e) => CellarSession.fromJson(e as Map<String, dynamic>))
          .toList(growable: false);

  @override
  Future<PrefixDiagnostics> prefixDiagnostics(String environmentId) async =>
      PrefixDiagnostics.fromJson(
        await _call('prefix_diagnostics', {'environment_id': environmentId})
            as Map<String, dynamic>,
      );

  @override
  Future<PrefixDiagnostics> verifyPrefixRecovery(String environmentId) async =>
      PrefixDiagnostics.fromJson(
        await _call('verify_prefix_recovery', {'environment_id': environmentId})
            as Map<String, dynamic>,
      );

  @override
  Future<SessionLogs> sessionLogs(String id, {int after = 0}) async =>
      SessionLogs.fromJson(
        await _call('session_logs', {'session_id': id, 'after': after})
            as Map<String, dynamic>,
      );

  @override
  Future<CellarSession> stopSession(String id, StopMode mode) async =>
      CellarSession.fromJson(
        await _call('stop_session', {'session_id': id, 'mode': mode.name})
            as Map<String, dynamic>,
      );

  @override
  Future<CellarEnvironment> setLaunchSettings(
    String environmentId,
    LaunchSettings settings,
    SyncPreference sync, {
    bool updateDefaultRunner = false,
    String? defaultRuntimeId,
  }) async => CellarEnvironment.fromJson(
    await _call('set_launch_settings', {
      'environment_id': environmentId,
      'settings': settings.toJson(),
      'sync': sync.wire,
      if (updateDefaultRunner)
        'default_runner': {'runtime_id': defaultRuntimeId},
    }) as Map<String, dynamic>,
  );
  @override
  Future<CellarApplication> updateApplicationSettings(
    String applicationId,
    LaunchSettings settings,
  ) async => CellarApplication.fromJson(
    await _call('update_application_settings', {
      'application_id': applicationId,
      'settings': settings.toJson(),
    }) as Map<String, dynamic>,
  );

  @override
  Future<ProgramDiscovery> discoverPrograms(String environmentId) async =>
      ProgramDiscovery.fromJson(
        await _call('discover_programs', {'environment_id': environmentId})
            as Map<String, dynamic>,
      );
  @override
  Future<CellarApplication> addDiscoveredProgram(
    String environmentId,
    ProgramCandidate candidate,
    String name,
    String runtimeId,
  ) async => CellarApplication.fromJson(
    await _call('add_discovered_program', {
      'environment_id': environmentId,
      'program_id': candidate.id,
      'revision': candidate.revision,
      'name': name,
      'runtime_id': runtimeId,
    }) as Map<String, dynamic>,
  );
  @override
  Future<void> ignoreDiscoveredProgram(
    String environmentId,
    String programId,
    bool ignored,
  ) async {
    await _call('ignore_discovered_program', {
      'environment_id': environmentId,
      'program_id': programId,
      'ignored': ignored,
    });
  }

  @override
  Future<List<CellarApplication>> listApplications() async =>
      (await _call('list_applications') as List)
          .map((e) => CellarApplication.fromJson(e as Map<String, dynamic>))
          .toList(growable: false);
  @override
  Future<CellarApplication> registerApplication(
    String name,
    LaunchRequest launch,
  ) async => CellarApplication.fromJson(
    await _call('register_application', {
      'name': name,
      'launch': launch.toJson(),
    }) as Map<String, dynamic>,
  );
  @override
  Future<void> removeApplication(String id) async {
    await _call('remove_application', {'application_id': id});
  }

  @override
  Future<CellarSession> launchApplication(String id) async =>
      CellarSession.fromJson(
        await _call('launch_application', {'application_id': id})
            as Map<String, dynamic>,
      );
  @override
  Future<List<WindowsProcess>> windowsProcesses(String sessionId) async =>
      (await _call('windows_processes', {'session_id': sessionId}) as List)
          .map((e) => WindowsProcess.fromJson(e as Map<String, dynamic>))
          .toList(growable: false);
  @override
  Future<void> terminateWindowsProcess(
    String sessionId,
    int pid,
    String creationTime,
  ) async {
    await _call('terminate_windows_process', {
      'session_id': sessionId,
      'pid': pid,
      'creation_time': creationTime,
    });
  }

  @override
  Future<CellarEnvironment> selectDxvk(
    String environmentId,
    ComponentKey? key,
  ) async => CellarEnvironment.fromJson(
    await _call('select_dxvk', {
      'environment_id': environmentId,
      'key': key?.toJson(),
    }) as Map<String, dynamic>,
  );

  @override
  Future<CellarEnvironment> selectVkd3d(
    String environmentId,
    ComponentKey? key,
  ) async => CellarEnvironment.fromJson(
    await _call('select_vkd3d', {
      'environment_id': environmentId,
      'key': key?.toJson(),
    }) as Map<String, dynamic>,
  );
  @override
  Future<CellarEnvironment> selectGraphics(
    String environmentId,
    ComponentKey? dxvkKey,
    ComponentKey? vkd3dKey,
  ) async => CellarEnvironment.fromJson(
    await _call('select_graphics', {
      'environment_id': environmentId,
      'dxvk_key': dxvkKey?.toJson(),
      'vkd3d_key': vkd3dKey?.toJson(),
    }) as Map<String, dynamic>,
  );
  @override
  Future<CellarEnvironment> selectNvapi(
    String environmentId,
    ComponentKey? key,
  ) async => CellarEnvironment.fromJson(
    await _call('select_nvapi', {
      'environment_id': environmentId,
      'key': key?.toJson(),
    }) as Map<String, dynamic>,
  );

  @override
  Future<CellarEnvironment> selectGraphicsStack(
    String environmentId,
    ComponentKey? dxvkKey,
    ComponentKey? vkd3dKey,
    ComponentKey? nvapiKey,
  ) async => CellarEnvironment.fromJson(
    await _call('select_graphics_stack', {
      'environment_id': environmentId,
      'dxvk_key': dxvkKey?.toJson(),
      'vkd3d_key': vkd3dKey?.toJson(),
      'nvapi_key': nvapiKey?.toJson(),
    }) as Map<String, dynamic>,
  );

  @override
  Future<CellarEnvironment> switchRunner(
    String environmentId,
    String runtimeId,
  ) async => CellarEnvironment.fromJson(
    await _call('switch_runner', {
      'environment_id': environmentId,
      'runtime_id': runtimeId,
    }) as Map<String, dynamic>,
  );

  @override
  Future<List<PrefixSnapshot>> listSnapshots(String environmentId) async =>
      (await _call('list_snapshots', {'environment_id': environmentId}) as List)
          .map((e) => PrefixSnapshot.fromJson(e as Map<String, dynamic>))
          .toList(growable: false);
  @override
  Future<SnapshotTask> createSnapshot(
    String environmentId,
    String name, {
    bool requireReflink = false,
    String? incrementalBase,
  }) async => SnapshotTask.fromJson(
    await _call('create_snapshot', {
      'environment_id': environmentId,
      'name': name,
      'require_reflink': requireReflink,
      'incremental_base': ?incrementalBase,
    }) as Map<String, dynamic>,
  );
  @override
  Future<void> deleteEnvironment(
    String environmentId,
    String confirmedName,
  ) async {
    await _call('delete_environment', {
      'environment_id': environmentId,
      'confirmed_name': confirmedName,
    });
  }

  @override
  Future<void> deleteSnapshot(String environmentId, String snapshotId) async {
    await _call('delete_snapshot', {
      'environment_id': environmentId,
      'snapshot_id': snapshotId,
    });
  }

  @override
  Future<SnapshotTask> restoreSnapshot(
    String environmentId,
    String snapshotId,
  ) async => SnapshotTask.fromJson(
    await _call('restore_snapshot', {
      'environment_id': environmentId,
      'snapshot_id': snapshotId,
    }) as Map<String, dynamic>,
  );
  @override
  Future<SnapshotTask> migrateRunner(
    String environmentId,
    String runtimeId,
  ) async => SnapshotTask.fromJson(
    await _call('migrate_runner', {
      'environment_id': environmentId,
      'runtime_id': runtimeId,
    }) as Map<String, dynamic>,
  );

  @override
  Future<List<SnapshotTask>> listSnapshotTasks() async =>
      (await _call('list_snapshot_tasks') as List)
          .map((e) => SnapshotTask.fromJson(e as Map<String, dynamic>))
          .toList(growable: false);
  @override
  Future<BackupTask> exportBackup(String environmentId, String path) async =>
      BackupTask.fromJson(
        await _call('export_backup', {
          'environment_id': environmentId,
          'path': path,
        }) as Map<String, dynamic>,
      );
  @override
  Future<BackupTask> importBackup(String path, String newName) async =>
      BackupTask.fromJson(
        await _call('import_backup', {'path': path, 'name': newName})
            as Map<String, dynamic>,
      );
  @override
  Future<BackupTask> duplicateEnvironment(String id, String name) async =>
      BackupTask.fromJson(
        await _call('duplicate_environment', {
          'environment_id': id,
          'name': name,
        }) as Map<String, dynamic>,
      );
  @override
  Future<BackupTask> exportConfig(String id, String path) async =>
      BackupTask.fromJson(
        await _call('export_config', {'environment_id': id, 'path': path})
            as Map<String, dynamic>,
      );
  @override
  Future<BackupTask> importConfig(String path, String name) async =>
      BackupTask.fromJson(
        await _call('import_config', {'path': path, 'name': name})
            as Map<String, dynamic>,
      );
  @override
  Future<BackupTask> importExternalPrefix(
    String path,
    String name,
    bool confirmedStopped,
  ) async => BackupTask.fromJson(
    await _call('import_external_prefix', {
      'path': path,
      'name': name,
      'confirmed_stopped': confirmedStopped,
    }) as Map<String, dynamic>,
  );
  @override
  Future<List<BackupTask>> listBackupTasks() async =>
      (await _call('list_backup_tasks') as List)
          .map((e) => BackupTask.fromJson(e as Map<String, dynamic>))
          .toList();
  @override
  Future<BackupTask> cancelBackup(String taskId) async => BackupTask.fromJson(
    await _call('cancel_backup_task', {'task_id': taskId})
        as Map<String, dynamic>,
  );

  @override
  Future<SnapshotTask> cancelSnapshot(String taskId) async =>
      SnapshotTask.fromJson(
        await _call('cancel_snapshot', {'task_id': taskId})
            as Map<String, dynamic>,
      );

  @override
  Future<List<ComponentStorageEntry>> listComponentStorage() async =>
      (await _call('list_component_storage') as List)
          .map((e) => ComponentStorageEntry.fromJson(e as Map<String, dynamic>))
          .toList(growable: false);

  @override
  Future<ComponentRemoval> removeComponent(ComponentKey key) async =>
      ComponentRemoval.fromJson(
        await _call('remove_component', {'key': key.toJson()})
            as Map<String, dynamic>,
      );

  @override
  Future<List<ComponentEntry>> listComponents() async =>
      (await _call('list_components') as List)
          .map((e) => ComponentEntry.fromJson(e as Map<String, dynamic>))
          .toList(growable: false);
  @override
  Future<void> importComponent(String manifestPath) async {
    await _call('import_component', {'manifest_path': manifestPath});
  }

  @override
  Future<ComponentTask> importLocalRunner(LocalRunnerRequest request) async =>
      ComponentTask.fromJson(
        await _call('import_local_runner', request.toJson())
            as Map<String, dynamic>,
      );

  @override
  Future<ComponentTask> installComponent(
    ComponentKey key, {
    String? localArchive,
    String? expectedSha256,
  }) async => ComponentTask.fromJson(
    await _call(
      expectedSha256 == null ? 'install_component' : 'install_pinned_component',
      {
        'expected_sha256': ?expectedSha256,
        'key': key.toJson(),
        'local_archive': localArchive,
      },
    ) as Map<String, dynamic>,
  );
  @override
  Future<CatalogUpdateReport> checkCatalogUpdates() async =>
      CatalogUpdateReport.fromJson(
        await _call('check_catalog_updates') as Map<String, dynamic>,
      );
  @override
  Future<UpstreamRelease> checkUpstreamRelease(
    UpstreamProvider provider,
  ) async => UpstreamRelease.fromJson(
    await _call('check_upstream_release', {'provider': provider.wire})
        as Map<String, dynamic>,
  );
  @override
  Future<List<DownloadCacheEntry>> listDownloadCache() async =>
      (await _call('list_download_cache') as List)
          .map((v) => DownloadCacheEntry.fromJson(v as Map<String, dynamic>))
          .toList();
  @override
  Future<void> discardDownload(String cacheId) async {
    await _call('discard_download', {'cache_id': cacheId});
  }

  @override
  Future<ComponentTask> pauseInstall(String taskId) async =>
      ComponentTask.fromJson(
        await _call('pause_install', {'task_id': taskId})
            as Map<String, dynamic>,
      );
  @override
  Future<List<ComponentTask>> listInstallTasks() async =>
      (await _call('list_install_tasks') as List)
          .map((e) => ComponentTask.fromJson(e as Map<String, dynamic>))
          .toList(growable: false);
  @override
  Future<ComponentTask> cancelInstall(String taskId) async =>
      ComponentTask.fromJson(
        await _call('cancel_install', {'task_id': taskId})
            as Map<String, dynamic>,
      );

  @override
  Future<void> close() async {
    _closed = true;
    // EOF detaches this bridge. The private manager remains available for
    // reconnect while sessions run; closing UI is never force-stop.
    _broken('Core client closed');
    await _stdout?.cancel();
    await _stderr?.cancel();
  }
}
