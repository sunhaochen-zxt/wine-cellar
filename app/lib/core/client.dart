// SPDX-License-Identifier: GPL-3.0-only
import 'models.dart';

/// UI depends on this typed interface, not process/FFI protocol details.
abstract interface class CellarClient {
  Future<HostInfo> hello();
  Future<List<CellarEnvironment>> listEnvironments();
  Future<CellarEnvironment> createEnvironment(
    String name,
    EnvironmentTemplate template,
  );
  Future<CellarEnvironment> renameEnvironment(String id, String name);
  Future<CellarApplication> updateApplication(String id, ApplicationEdit edit);
  Future<List<RuntimeInfo>> listRuntimes();
  Future<PrefixConfiguration> configurePrefix(
    String environmentId,
    String runtimeId,
    PrefixConfigOperation operation,
  );
  Future<CellarSession> startSession(LaunchRequest request);
  Future<CellarSession> launchTool(NativeToolRequest request);
  Future<List<CellarSession>> listSessions();
  Future<PrefixDiagnostics> prefixDiagnostics(String environmentId);
  Future<PrefixDiagnostics> verifyPrefixRecovery(String environmentId);
  Future<SessionLogs> sessionLogs(String id, {int after = 0});
  Future<CellarSession> stopSession(String id, StopMode mode);
  Future<CellarEnvironment> setLaunchSettings(
    String environmentId,
    LaunchSettings settings,
    SyncPreference sync, {
    bool updateDefaultRunner = false,
    String? defaultRuntimeId,
  });
  Future<CellarApplication> updateApplicationSettings(
    String applicationId,
    LaunchSettings settings,
  );
  Future<ProgramDiscovery> discoverPrograms(String environmentId);
  Future<CellarApplication> addDiscoveredProgram(
    String environmentId,
    ProgramCandidate candidate,
    String name,
    String runtimeId,
  );
  Future<void> ignoreDiscoveredProgram(
    String environmentId,
    String programId,
    bool ignored,
  );
  Future<List<CellarApplication>> listApplications();
  Future<CellarApplication> registerApplication(
    String name,
    LaunchRequest launch,
  );
  Future<void> removeApplication(String id);
  Future<CellarSession> launchApplication(String id);
  Future<List<WindowsProcess>> windowsProcesses(String sessionId);
  Future<void> terminateWindowsProcess(
    String sessionId,
    int pid,
    String creationTime,
  );
  Future<CellarEnvironment> selectDxvk(String environmentId, ComponentKey? key);
  Future<CellarEnvironment> selectVkd3d(
    String environmentId,
    ComponentKey? key,
  );
  Future<CellarEnvironment> selectGraphics(
    String environmentId,
    ComponentKey? dxvkKey,
    ComponentKey? vkd3dKey,
  );
  Future<CellarEnvironment> selectNvapi(
    String environmentId,
    ComponentKey? key,
  );
  Future<CellarEnvironment> selectGraphicsStack(
    String environmentId,
    ComponentKey? dxvkKey,
    ComponentKey? vkd3dKey,
    ComponentKey? nvapiKey,
  );
  Future<CellarEnvironment> switchRunner(
    String environmentId,
    String runtimeId,
  );
  Future<List<ComponentEntry>> listComponents();
  Future<List<ComponentStorageEntry>> listComponentStorage();
  Future<ComponentRemoval> removeComponent(ComponentKey key);
  Future<void> importComponent(String manifestPath);
  Future<ComponentTask> importLocalRunner(LocalRunnerRequest request);
  Future<ComponentTask> installComponent(
    ComponentKey key, {
    String? localArchive,
    String? expectedSha256,
  });
  Future<CatalogUpdateReport> checkCatalogUpdates();
  Future<UpstreamRelease> checkUpstreamRelease(UpstreamProvider provider);
  Future<List<DownloadCacheEntry>> listDownloadCache();
  Future<void> discardDownload(String cacheId);
  Future<ComponentTask> pauseInstall(String taskId);
  Future<List<ComponentTask>> listInstallTasks();
  Future<ComponentTask> cancelInstall(String taskId);
  Future<List<PrefixSnapshot>> listSnapshots(String environmentId);
  Future<SnapshotTask> createSnapshot(
    String environmentId,
    String name, {
    bool requireReflink = false,
    String? incrementalBase,
  });
  Future<void> deleteEnvironment(String environmentId, String confirmedName);
  Future<void> deleteSnapshot(String environmentId, String snapshotId);
  Future<SnapshotTask> restoreSnapshot(String environmentId, String snapshotId);
  Future<SnapshotTask> migrateRunner(String environmentId, String runtimeId);
  Future<List<SnapshotTask>> listSnapshotTasks();
  Future<SnapshotTask> cancelSnapshot(String taskId);
  Future<BackupTask> exportBackup(String environmentId, String path);
  Future<BackupTask> importBackup(String path, String newName);
  Future<BackupTask> duplicateEnvironment(String id, String name);
  Future<BackupTask> exportConfig(String id, String path);
  Future<BackupTask> importConfig(String path, String name);
  Future<BackupTask> importExternalPrefix(
    String path,
    String name,
    bool confirmedStopped,
  );
  Future<List<BackupTask>> listBackupTasks();
  Future<BackupTask> cancelBackup(String taskId);
  Future<void> close();
}
