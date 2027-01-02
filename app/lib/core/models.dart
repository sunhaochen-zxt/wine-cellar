// SPDX-License-Identifier: GPL-3.0-only
enum EnvironmentTemplate {
  application,
  gaming,
  custom;

  String get label => switch (this) {
    application => 'Application',
    gaming => 'Gaming',
    custom => 'Custom',
  };
}

class CellarEnvironment {
  const CellarEnvironment(
    this.id,
    this.name,
    this.template, {
    this.dxvk,
    this.vkd3d,
    this.nvapi,
    this.managedRuntimeId,
    this.defaultRuntimeId,
    this.launchSettings = const LaunchSettings(),
    this.sync = SyncPreference.runnerDefault,
  });
  final String id;
  final String name;
  final EnvironmentTemplate template;
  final LockedDxvk? dxvk;
  final LockedDxvk? vkd3d;
  final LockedDxvk? nvapi;
  final String? managedRuntimeId;
  final String? defaultRuntimeId;

  /// A bound runner takes precedence over the stored launch preference.
  String? get preferredRuntimeId => managedRuntimeId ?? defaultRuntimeId;
  final LaunchSettings launchSettings;
  final SyncPreference sync;

  factory CellarEnvironment.fromJson(Map<String, dynamic> json) =>
      CellarEnvironment(
        json['id'] as String,
        json['name'] as String,
        EnvironmentTemplate.values.byName(json['template'] as String),
        managedRuntimeId: json['managed_runtime_id'] as String?,
        defaultRuntimeId: json['default_runtime_id'] as String?,
        launchSettings: LaunchSettings.fromJson(
          (json['launch_settings'] as Map<String, dynamic>?) ?? {},
        ),
        sync: SyncPreference.fromWire(
          json['sync'] as String? ?? 'runner_default',
        ),
        nvapi: json['nvapi'] == null
            ? null
            : LockedDxvk.fromJson(json['nvapi'] as Map<String, dynamic>),
        vkd3d: json['vkd3d'] == null
            ? null
            : LockedDxvk.fromJson(json['vkd3d'] as Map<String, dynamic>),
        dxvk: json['dxvk'] == null
            ? null
            : LockedDxvk.fromJson(json['dxvk'] as Map<String, dynamic>),
      );
}

class RuntimeInfo {
  const RuntimeInfo(this.id, this.name, this.executable);
  final String id;
  final String name;
  final String executable;

  factory RuntimeInfo.fromJson(Map<String, dynamic> json) => RuntimeInfo(
    json['id'] as String,
    json['name'] as String,
    json['executable'] as String,
  );
}

class Capability {
  const Capability(this.feature, this.available, this.detail);
  final String feature;
  final bool available;
  final String detail;

  factory Capability.fromJson(Map<String, dynamic> json) => Capability(
    json['feature'] as String,
    json['available'] as bool,
    json['detail'] as String,
  );
}

class HostInfo {
  const HostInfo(this.platform, this.architecture, this.capabilities);
  final String platform;
  final String architecture;
  final List<Capability> capabilities;

  factory HostInfo.fromJson(Map<String, dynamic> json) => HostInfo(
    json['platform'] as String,
    json['architecture'] as String,
    (json['capabilities'] as List)
        .map((e) => Capability.fromJson(e as Map<String, dynamic>))
        .toList(growable: false),
  );
}

class CellarException implements Exception {
  const CellarException(this.code, this.message);
  final String code;
  final String message;
  @override
  String toString() => message;
}

enum SessionStatus {
  preparing,
  running,
  stopping,
  exited,
  failed,
  interrupted;

  bool get terminal => this == exited || this == failed || this == interrupted;
}

enum PrefixStatus {
  untracked('untracked', 'Not leased by a manager'),
  leased('leased', 'Prefix lease held'),
  recoveryRequired('recovery_required', 'Interrupted session marker'),
  unknown('unknown', 'Cannot verify prefix state');

  const PrefixStatus(this.wire, this.label);
  final String wire;
  final String label;
  static PrefixStatus fromWire(String wire) =>
      values.firstWhere((value) => value.wire == wire);
}

class PrefixDiagnostics {
  const PrefixDiagnostics(
    this.status,
    this.detail, {
    this.recordedRuntimeId,
    this.canVerifyRecovery = false,
  });
  final PrefixStatus status;
  final String detail;
  final String? recordedRuntimeId;
  final bool canVerifyRecovery;
  factory PrefixDiagnostics.fromJson(Map<String, dynamic> json) =>
      PrefixDiagnostics(
        PrefixStatus.fromWire(json['status'] as String),
        json['detail'] as String,
        recordedRuntimeId: json['recorded_runtime_id'] as String?,
        canVerifyRecovery: json['can_verify_recovery'] as bool,
      );
}

enum StopMode { graceful, force }

enum DisplayPreference { auto, wayland, x11 }

enum DllMode {
  native('native'),
  builtin('builtin'),
  nativeBuiltin('native_builtin'),
  builtinNative('builtin_native'),
  disabled('disabled');

  const DllMode(this.wire);
  final String wire;
  static DllMode fromWire(String wire) =>
      values.firstWhere((value) => value.wire == wire);
}

enum GpuPreference {
  defaultGpu('default', 'Driver default'),
  mesaDiscrete('mesa_discrete', 'Mesa · DRI_PRIME=1'),
  nvidiaPrime('nvidia_prime', 'NVIDIA PRIME offload');

  const GpuPreference(this.wire, this.label);
  final String wire;
  final String label;
  static GpuPreference fromWire(String wire) =>
      values.firstWhere((value) => value.wire == wire);
}

enum SyncPreference {
  runnerDefault('runner_default', 'Runner default'),
  server('server', 'Server / disable legacy fast sync (request)'),
  esync('esync', 'ESync (request)'),
  fsync('fsync', 'FSync (request)'),
  ntsync('ntsync', 'NTSync (request)');

  const SyncPreference(this.wire, this.label);
  final String wire;
  final String label;
  static SyncPreference fromWire(String wire) =>
      values.firstWhere((value) => value.wire == wire);
}

/// Explicit host execution policy; null on the settings inherits defaults.
class HostCommandSetting {
  const HostCommandSetting.disabled() : executable = null, arguments = const [];
  const HostCommandSetting.command(this.executable, this.arguments);
  final String? executable;
  final List<String> arguments;
  factory HostCommandSetting.fromJson(Map<String, dynamic> json) =>
      json['kind'] == 'command'
      ? HostCommandSetting.command(
          json['executable'] as String,
          (json['arguments'] as List? ?? []).cast<String>(),
        )
      : const HostCommandSetting.disabled();
  Map<String, dynamic> toJson() => executable == null
      ? {'kind': 'disabled'}
      : {'kind': 'command', 'executable': executable, 'arguments': arguments};
}

enum Box64Mode {
  defaultMode('default', 'Default dynamic translation'),
  conservative('conservative', 'Conservative translation (experimental)'),
  interpreter('interpreter', 'Interpreter (debug, very slow)');

  const Box64Mode(this.wire, this.label);
  final String wire;
  final String label;
  static Box64Mode fromWire(String value) =>
      values.firstWhere((v) => v.wire == value);
}

class AndroidLaunchSettings {
  const AndroidLaunchSettings({
    this.box64Mode,
    this.box64MaxCpu,
    this.box64LogLevel,
  });
  final Box64Mode? box64Mode;
  final int? box64MaxCpu, box64LogLevel;
  factory AndroidLaunchSettings.fromJson(Map<String, dynamic> json) =>
      AndroidLaunchSettings(
        box64Mode: json['box64_mode'] == null
            ? null
            : Box64Mode.fromWire(json['box64_mode'] as String),
        box64MaxCpu: json['box64_max_cpu'] as int?,
        box64LogLevel: json['box64_log_level'] as int?,
      );
  Map<String, dynamic> toJson() => {
    'box64_mode': box64Mode?.wire,
    'box64_max_cpu': box64MaxCpu,
    'box64_log_level': box64LogLevel,
  };
}

class LaunchSettings {
  const LaunchSettings({
    this.workingDirectory,
    this.environment = const {},
    this.dllOverrides = const {},
    this.gpu,
    this.mangohud,
    this.gamemode,
    this.gamescope,
    this.gamescopeFps,
    this.dxvkFrameRate,
    this.disableDxvk,
    this.disableVkd3d,
    this.disableNvapi,
    this.wrapper,
    this.preLaunch,
    this.postLaunch,
    this.android,
  });
  final String? workingDirectory;
  final Map<String, String?> environment;
  final Map<String, DllMode?> dllOverrides;
  final GpuPreference? gpu;
  final bool? mangohud,
      gamemode,
      gamescope,
      disableDxvk,
      disableVkd3d,
      disableNvapi;
  final int? gamescopeFps, dxvkFrameRate;
  final HostCommandSetting? wrapper, preLaunch, postLaunch;
  final AndroidLaunchSettings? android;
  factory LaunchSettings.fromJson(Map<String, dynamic> json) => LaunchSettings(
    workingDirectory: json['working_directory'] as String?,
    environment: (json['environment'] as Map<String, dynamic>? ?? {})
        .cast<String, String?>(),
    dllOverrides: (json['dll_overrides'] as Map<String, dynamic>? ?? {}).map(
      (name, mode) => MapEntry(
        name,
        mode == null ? null : DllMode.fromWire(mode as String),
      ),
    ),
    gpu: json['gpu'] == null
        ? null
        : GpuPreference.fromWire(json['gpu'] as String),
    mangohud: json['mangohud'] as bool?,
    gamemode: json['gamemode'] as bool?,
    gamescope: json['gamescope'] as bool?,
    gamescopeFps: json['gamescope_fps'] as int?,
    dxvkFrameRate: json['dxvk_frame_rate'] as int?,
    disableDxvk: json['disable_dxvk'] as bool?,
    disableVkd3d: json['disable_vkd3d'] as bool?,
    disableNvapi: json['disable_nvapi'] as bool?,
    wrapper: json['wrapper'] == null
        ? null
        : HostCommandSetting.fromJson(json['wrapper'] as Map<String, dynamic>),
    preLaunch: json['pre_launch'] == null
        ? null
        : HostCommandSetting.fromJson(
            json['pre_launch'] as Map<String, dynamic>,
          ),
    android: json['android'] == null
        ? null
        : AndroidLaunchSettings.fromJson(
            json['android'] as Map<String, dynamic>,
          ),
    postLaunch: json['post_launch'] == null
        ? null
        : HostCommandSetting.fromJson(
            json['post_launch'] as Map<String, dynamic>,
          ),
  );
  Map<String, dynamic> toJson() => {
    'working_directory': workingDirectory,
    'environment': environment,
    'dll_overrides': dllOverrides.map(
      (name, mode) => MapEntry(name, mode?.wire),
    ),
    'gpu': gpu?.wire,
    'mangohud': mangohud,
    'gamemode': gamemode,
    'gamescope': gamescope,
    'gamescope_fps': gamescopeFps,
    'dxvk_frame_rate': dxvkFrameRate,
    'disable_dxvk': disableDxvk,
    'disable_vkd3d': disableVkd3d,
    'disable_nvapi': disableNvapi,
    'wrapper': wrapper?.toJson(),
    'pre_launch': preLaunch?.toJson(),
    'post_launch': postLaunch?.toJson(),
    'android': android?.toJson(),
  };
}

class LaunchRequest {
  const LaunchRequest({
    required this.environmentId,
    required this.runtimeId,
    required this.executable,
    this.arguments = const [],
    this.wineDebug,
    this.display = DisplayPreference.auto,
    this.launchSettings = const LaunchSettings(),
  });
  final String environmentId;
  final String runtimeId;
  final String executable;
  final List<String> arguments;
  final String? wineDebug;
  final DisplayPreference display;
  final LaunchSettings launchSettings;
  factory LaunchRequest.fromJson(Map<String, dynamic> json) => LaunchRequest(
    environmentId: json['environment_id'] as String,
    runtimeId: json['runtime_id'] as String,
    executable: json['executable'] as String,
    arguments: (json['arguments'] as List? ?? []).cast<String>(),
    wineDebug: json['wine_debug'] as String?,
    launchSettings: LaunchSettings.fromJson(
      (json['launch_settings'] as Map<String, dynamic>?) ?? {},
    ),
    display: DisplayPreference.values.byName(
      json['display'] as String? ?? 'auto',
    ),
  );
  Map<String, dynamic> toJson() => {
    'environment_id': environmentId,
    'runtime_id': runtimeId,
    'executable': executable,
    'arguments': arguments,
    'wine_debug': ?wineDebug,
    'display': display.name,
    'launch_settings': launchSettings.toJson(),
  };
}

enum NativeToolKind {
  windowsVersion(
    'Windows version',
    'Set the global Windows version using Wine’s own configuration tool. Stop other programs first; verify completion in Sessions.',
    'windows_version',
  ),
  winecfg(
    'Wine configuration',
    'Change Windows version, libraries, graphics, virtual desktop and drive mappings in Wine’s configuration tabs.',
    'winecfg',
  ),
  regedit(
    'Registry editor',
    'Inspect or edit this environment’s Windows registry.',
    'regedit',
  ),
  console(
    'Command prompt',
    'Open an interactive Windows command prompt in Wine’s graphical console.',
    'console',
  ),
  msiInstall(
    'Install MSI',
    'Run the selected trusted local MSI interactively using Wine Windows Installer.',
    'msi_install',
  ),
  uninstaller(
    'Uninstall programs',
    'Open Wine’s native Add/Remove Programs tool.',
    'uninstaller',
  ),
  explorer(
    'File explorer',
    'Browse files and mapped drives inside Wine’s native Explorer.',
    'explorer',
  ),
  virtualDesktop(
    'Virtual desktop',
    'Open an isolated Wine desktop window with a chosen resolution. Display support depends on the Wine runner; X11 is often the compatible option.',
    'virtual_desktop',
  );

  const NativeToolKind(this.label, this.description, this.wireName);
  final String label, description, wireName;
}

class NativeToolRequest {
  const NativeToolRequest({
    required this.environmentId,
    required this.runtimeId,
    required this.kind,
    this.display = DisplayPreference.auto,
    this.wineDebug,
    this.msiPath,
    this.windowsVersion,
    this.width,
    this.height,
  });
  final String environmentId, runtimeId;
  final NativeToolKind kind;
  final DisplayPreference display;
  final String? wineDebug, msiPath;
  final String? windowsVersion;
  final int? width, height;

  Map<String, dynamic> toJson() => {
    'environment_id': environmentId,
    'runtime_id': runtimeId,
    'display': display.name,
    'wine_debug': ?wineDebug,
    'tool': {
      'kind': kind.wireName,
      if (kind == NativeToolKind.msiInstall) 'path': msiPath,
      if (kind == NativeToolKind.windowsVersion) 'version': windowsVersion,
      if (kind == NativeToolKind.virtualDesktop) ...{
        'width': width,
        'height': height,
      },
    },
  };
}

class OwnedProcess {
  const OwnedProcess(this.pid, this.role, {this.cpuMillis, this.rssBytes});
  final int pid;
  final String role;
  final int? cpuMillis;
  final int? rssBytes;
  factory OwnedProcess.fromJson(Map<String, dynamic> json) => OwnedProcess(
    json['pid'] as int,
    json['role'] as String,
    cpuMillis: json['cpu_millis'] as int?,
    rssBytes: json['rss_bytes'] as int?,
  );
}

/// Metadata edit intentionally excludes runtime, environment and overrides.
class ApplicationEdit {
  const ApplicationEdit({
    required this.name,
    required this.executable,
    required this.arguments,
    required this.display,
    this.wineDebug,
  });
  final String name;
  final String executable;
  final List<String> arguments;
  final DisplayPreference display;
  final String? wineDebug;
  Map<String, dynamic> toJson() => {
    'name': name,
    'executable': executable,
    'arguments': arguments,
    'display': display.name,
    'wine_debug': wineDebug,
  };
}

class CellarApplication {
  const CellarApplication(this.id, this.name, this.launch);
  final String id;
  final String name;
  final LaunchRequest launch;
  factory CellarApplication.fromJson(Map<String, dynamic> json) =>
      CellarApplication(
        json['id'] as String,
        json['name'] as String,
        LaunchRequest.fromJson(json['launch'] as Map<String, dynamic>),
      );
}

class WindowsProcess {
  const WindowsProcess({
    required this.pid,
    required this.name,
    required this.canTerminate,
    this.creationTime,
    this.cpuMillis,
    this.rssBytes,
  });
  final int pid;
  final String name;
  final bool canTerminate;
  final String? creationTime;
  final int? cpuMillis;
  final int? rssBytes;
  factory WindowsProcess.fromJson(Map<String, dynamic> json) => WindowsProcess(
    pid: json['pid'] as int,
    name: json['name'] as String,
    canTerminate: json['can_terminate'] as bool,
    creationTime: json['creation_time'] as String?,
    cpuMillis: json['cpu_millis'] as int?,
    rssBytes: json['rss_bytes'] as int?,
  );
}

class CellarSession {
  const CellarSession({
    required this.id,
    required this.environmentId,
    required this.runtimeId,
    required this.executable,
    required this.state,
    this.processes = const [],
    this.exitCode,
    this.error,
    this.errorCode,
  });
  final String id;
  final String environmentId;
  final String runtimeId;
  final String executable;
  final SessionStatus state;
  final List<OwnedProcess> processes;
  final int? exitCode;
  final String? error, errorCode;

  factory CellarSession.fromJson(Map<String, dynamic> json) => CellarSession(
    id: json['id'] as String,
    environmentId: json['environment_id'] as String,
    runtimeId: json['runtime_id'] as String,
    executable: json['executable'] as String,
    state: SessionStatus.values.byName(json['state'] as String),
    processes: (json['processes'] as List)
        .map((value) => OwnedProcess.fromJson(value as Map<String, dynamic>))
        .toList(growable: false),
    exitCode: json['exit_code'] as int?,
    error: (json['error'] as Map?)?['message'] as String?,
    errorCode: (json['error'] as Map?)?['code'] as String?,
  );
}

class SessionLogEntry {
  const SessionLogEntry(this.sequence, this.source, this.stream, this.text);
  final int sequence;
  final String source;
  final String stream;
  final String text;
  factory SessionLogEntry.fromJson(Map<String, dynamic> json) =>
      SessionLogEntry(
        json['sequence'] as int,
        json['source'] as String,
        json['stream'] as String,
        json['text'] as String,
      );
}

class SessionLogs {
  const SessionLogs(this.entries, this.droppedBefore);
  final List<SessionLogEntry> entries;
  final int droppedBefore;
  factory SessionLogs.fromJson(Map<String, dynamic> json) => SessionLogs(
    (json['entries'] as List)
        .map((value) => SessionLogEntry.fromJson(value as Map<String, dynamic>))
        .toList(growable: false),
    json['dropped_before'] as int,
  );
}

class ComponentKey {
  const ComponentKey(this.id, this.version, this.os, this.arch, this.abi);
  final String id, version, os, arch, abi;
  factory ComponentKey.fromJson(Map<String, dynamic> json) => ComponentKey(
    json['id'] as String,
    json['version'] as String,
    json['os'] as String,
    json['arch'] as String,
    json['abi'] as String,
  );
  Map<String, dynamic> toJson() => {
    'id': id,
    'version': version,
    'os': os,
    'arch': arch,
    'abi': abi,
  };
  @override
  bool operator ==(Object other) =>
      other is ComponentKey &&
      id == other.id &&
      version == other.version &&
      os == other.os &&
      arch == other.arch &&
      abi == other.abi;
  @override
  int get hashCode => Object.hash(id, version, os, arch, abi);
}

class ComponentEntry {
  const ComponentEntry({
    required this.key,
    required this.name,
    required this.kind,
    required this.provider,
    required this.license,
    required this.sourceUrl,
    required this.artifactUrl,
    required this.sha256,
    required this.hostCompatible,
    required this.installed,
    this.sizeBytes,
    this.localOnly = false,
    this.hostDependency,
  });
  final ComponentKey key;
  final String name, kind, provider, license, sha256;
  final String? sourceUrl, artifactUrl, hostDependency;
  final int? sizeBytes;
  final bool hostCompatible, installed, localOnly;
  factory ComponentEntry.fromJson(Map<String, dynamic> json) {
    final manifest = json['manifest'] as Map<String, dynamic>;
    final artifact = manifest['artifact'] as Map<String, dynamic>;
    return ComponentEntry(
      key: ComponentKey.fromJson(manifest['key'] as Map<String, dynamic>),
      name: manifest['name'] as String,
      kind: manifest['kind'] as String,
      provider: manifest['provider'] as String,
      license: manifest['license'] as String,
      sourceUrl: manifest['source_url'] as String?,
      artifactUrl: artifact['url'] as String?,
      localOnly: artifact['source'] == 'local',
      sha256: artifact['sha256'] as String,
      sizeBytes: artifact['size_bytes'] as int?,
      hostCompatible: json['host_compatible'] as bool,
      hostDependency: json['host_dependency'] as String?,
      installed: json['installed'] as bool,
    );
  }
}

class LocalRunnerRequest {
  const LocalRunnerRequest({
    required this.path,
    required this.id,
    required this.version,
    required this.name,
  });
  final String path, id, version, name;
  Map<String, dynamic> toJson() => {
    'path': path,
    'id': id,
    'version': version,
    'name': name,
  };
}

/// Measured installed version directory, distinct from download size.
class ComponentSize {
  const ComponentSize(this.logicalBytes, this.allocatedBytes, this.objects);
  final int logicalBytes, allocatedBytes, objects;
  factory ComponentSize.fromJson(Map<String, dynamic> json) => ComponentSize(
    json['logical_bytes'] as int,
    json['allocated_bytes'] as int,
    json['objects'] as int,
  );
}

class ComponentStorageEntry {
  const ComponentStorageEntry(this.key, this.name, this.size);
  final ComponentKey key;
  final String name;
  final ComponentSize size;
  factory ComponentStorageEntry.fromJson(Map<String, dynamic> json) {
    final manifest = json['manifest'] as Map<String, dynamic>;
    return ComponentStorageEntry(
      ComponentKey.fromJson(manifest['key'] as Map<String, dynamic>),
      manifest['name'] as String,
      ComponentSize.fromJson(json['size'] as Map<String, dynamic>),
    );
  }
}

class ComponentRemoval {
  const ComponentRemoval(this.key, this.size, {this.cleanupWarning});
  final ComponentKey key;
  final ComponentSize size;
  final String? cleanupWarning;
  factory ComponentRemoval.fromJson(Map<String, dynamic> json) =>
      ComponentRemoval(
        ComponentKey.fromJson(json['key'] as Map<String, dynamic>),
        ComponentSize.fromJson(json['size'] as Map<String, dynamic>),
        cleanupWarning: json['cleanup_warning'] as String?,
      );
}

enum InstallStatus {
  queued,
  running,
  succeeded,
  failed,
  cancelled,
  paused;

  bool get terminal =>
      this == succeeded ||
      this == failed ||
      this == cancelled ||
      this == paused;
}

class ComponentTask {
  const ComponentTask({
    required this.id,
    required this.key,
    required this.status,
    required this.phase,
    required this.bytesProcessed,
    this.totalBytes,
    this.error,
    this.payloadPath,
  });
  final String id, phase;
  final ComponentKey key;
  final InstallStatus status;
  final int bytesProcessed;
  final int? totalBytes;
  final String? error, payloadPath;
  factory ComponentTask.fromJson(Map<String, dynamic> json) => ComponentTask(
    id: json['id'] as String,
    key: ComponentKey.fromJson(json['key'] as Map<String, dynamic>),
    status: InstallStatus.values.byName(json['status'] as String),
    phase: json['phase'] as String,
    bytesProcessed: json['bytes_processed'] as int,
    totalBytes: json['total_bytes'] as int?,
    error: (json['error'] as Map?)?['message'] as String?,
    payloadPath: (json['installed'] as Map?)?['payload_path'] as String?,
  );
}

class LockedDxvk {
  const LockedDxvk(this.key, this.artifactSha256);
  final ComponentKey key;
  final String artifactSha256;
  factory LockedDxvk.fromJson(Map<String, dynamic> json) => LockedDxvk(
    ComponentKey.fromJson(json['key'] as Map<String, dynamic>),
    json['artifact_sha256'] as String,
  );
}

class PrefixSnapshot {
  const PrefixSnapshot({
    required this.id,
    required this.environmentId,
    required this.name,
    required this.createdUnixMs,
    required this.logicalBytes,
    required this.treeSha256,
    this.managedRuntimeId,
    this.dxvk,
    this.vkd3d,
    this.nvapi,
    this.pendingRecovery = false,
  });
  final String id, environmentId, name, treeSha256;
  final int createdUnixMs, logicalBytes;
  final String? managedRuntimeId;
  final LockedDxvk? dxvk;
  final LockedDxvk? vkd3d;
  final LockedDxvk? nvapi;
  final bool pendingRecovery;
  factory PrefixSnapshot.fromJson(Map<String, dynamic> json) => PrefixSnapshot(
    id: json['id'] as String,
    environmentId: json['environment_id'] as String,
    name: json['name'] as String,
    createdUnixMs: json['created_unix_ms'] as int,
    logicalBytes: json['logical_bytes'] as int,
    treeSha256: json['tree_sha256'] as String,
    managedRuntimeId: json['managed_runtime_id'] as String?,
    nvapi: json['nvapi'] == null
        ? null
        : LockedDxvk.fromJson(json['nvapi'] as Map<String, dynamic>),
    vkd3d: json['vkd3d'] == null
        ? null
        : LockedDxvk.fromJson(json['vkd3d'] as Map<String, dynamic>),
    dxvk: json['dxvk'] == null
        ? null
        : LockedDxvk.fromJson(json['dxvk'] as Map<String, dynamic>),
    pendingRecovery: json['pending_recovery'] == true,
  );
}

enum SnapshotOperation { create, restore, migrate }

class SnapshotTask {
  const SnapshotTask({
    required this.id,
    required this.environmentId,
    required this.operation,
    required this.status,
    required this.phase,
    required this.bytesProcessed,
    this.deduplicatedBytes = 0,
    this.error,
    this.snapshot,
  });
  final String id, environmentId, phase;
  final SnapshotOperation operation;
  final InstallStatus status;
  final int bytesProcessed, deduplicatedBytes;
  final String? error;
  final PrefixSnapshot? snapshot;
  factory SnapshotTask.fromJson(Map<String, dynamic> json) => SnapshotTask(
    id: json['id'] as String,
    environmentId: json['environment_id'] as String,
    operation: SnapshotOperation.values.byName(json['operation'] as String),
    status: InstallStatus.values.byName(json['status'] as String),
    phase: json['phase'] as String,
    bytesProcessed: json['bytes_processed'] as int,
    deduplicatedBytes: json['deduplicated_bytes'] as int? ?? 0,
    error: (json['error'] as Map?)?['message'] as String?,
    snapshot: json['snapshot'] == null
        ? null
        : PrefixSnapshot.fromJson(json['snapshot'] as Map<String, dynamic>),
  );
}

class BackupTask {
  const BackupTask({
    required this.id,
    required this.operation,
    required this.path,
    required this.status,
    required this.phase,
    required this.bytesProcessed,
    this.environment,
    this.environmentId,
    this.error,
    this.warnings = const [],
  });
  final String id, operation, path, phase;
  final InstallStatus status;
  final int bytesProcessed;
  final CellarEnvironment? environment;
  final String? environmentId;
  final String? error;
  final List<String> warnings;
  factory BackupTask.fromJson(Map<String, dynamic> json) => BackupTask(
    id: json['id'] as String,
    operation: json['operation'] as String,
    environmentId: json['environment_id'] as String?,
    path: json['path'] as String,
    phase: json['phase'] as String,
    status: InstallStatus.values.byName(json['status'] as String),
    bytesProcessed: json['bytes_processed'] as int,
    environment: json['environment'] == null
        ? null
        : CellarEnvironment.fromJson(
            json['environment'] as Map<String, dynamic>,
          ),
    error: (json['error'] as Map?)?['message'] as String?,
    warnings: (json['warnings'] as List? ?? []).cast<String>(),
  );
}

class DriveMapping {
  const DriveMapping(this.letter, this.target, this.editable);
  final String letter, target;
  final bool editable;
  factory DriveMapping.fromJson(Map<String, dynamic> json) => DriveMapping(
    json['letter'] as String,
    json['target'] as String,
    json['editable'] as bool,
  );
}

class PrefixConfiguration {
  const PrefixConfiguration(this.drives, this.fonts);
  final List<DriveMapping> drives;
  final List<String> fonts;
  factory PrefixConfiguration.fromJson(Map<String, dynamic> json) =>
      PrefixConfiguration(
        (json['drives'] as List)
            .map((d) => DriveMapping.fromJson(d as Map<String, dynamic>))
            .toList(),
        (json['fonts'] as List).cast<String>(),
      );
}

class PrefixConfigOperation {
  const PrefixConfigOperation._(this.kind, {this.letter, this.path, this.name});
  const PrefixConfigOperation.inspect() : this._('inspect');
  const PrefixConfigOperation.addDrive(String letter, String path)
    : this._('add_drive', letter: letter, path: path);
  const PrefixConfigOperation.removeDrive(String letter)
    : this._('remove_drive', letter: letter);
  const PrefixConfigOperation.installFont(String path)
    : this._('install_font', path: path);
  const PrefixConfigOperation.removeFont(String name)
    : this._('remove_font', name: name);
  final String kind;
  final String? letter, path, name;
  Map<String, dynamic> toJson() => {
    'kind': kind,
    'letter': ?letter,
    'path': ?path,
    'name': ?name,
  };
}

class ProgramCandidate {
  const ProgramCandidate({
    required this.id,
    required this.revision,
    required this.name,
    required this.source,
    required this.executable,
    required this.arguments,
    this.workingDirectory,
    this.description,
    this.iconPath,
    this.iconIndex,
    this.ignored = false,
    this.savedApplicationId,
  });
  final String id, revision, name, source, executable;
  final List<String> arguments;
  final String? workingDirectory, description, iconPath, savedApplicationId;
  final int? iconIndex;
  final bool ignored;
  factory ProgramCandidate.fromJson(Map<String, dynamic> json) =>
      ProgramCandidate(
        id: json['id'] as String,
        revision: json['revision'] as String,
        name: json['name'] as String,
        source: json['source'] as String,
        executable: json['executable'] as String,
        arguments: (json['arguments'] as List).cast<String>(),
        workingDirectory: json['working_directory'] as String?,
        description: json['description'] as String?,
        iconPath: json['icon_path'] as String?,
        iconIndex: json['icon_index'] as int?,
        ignored: json['ignored'] == true,
        savedApplicationId: json['saved_application_id'] as String?,
      );
}

class ProgramDiscovery {
  const ProgramDiscovery(
    this.candidates,
    this.scannedLinks,
    this.skippedLinks,
    this.truncated,
  );
  final List<ProgramCandidate> candidates;
  final int scannedLinks, skippedLinks;
  final bool truncated;
  factory ProgramDiscovery.fromJson(Map<String, dynamic> json) =>
      ProgramDiscovery(
        (json['candidates'] as List)
            .map((v) => ProgramCandidate.fromJson(v as Map<String, dynamic>))
            .toList(),
        json['scanned_links'] as int,
        json['skipped_links'] as int,
        json['truncated'] == true,
      );
}

class CatalogUpdate {
  const CatalogUpdate(this.installed, this.available, this.blockedReason);
  final ComponentEntry installed, available;
  final String? blockedReason;
  factory CatalogUpdate.fromJson(Map<String, dynamic> json) => CatalogUpdate(
    ComponentEntry.fromJson({
      'manifest': json['installed'],
      'host_compatible': true,
      'installed': true,
    }),
    ComponentEntry.fromJson({
      'manifest': json['available'],
      'host_compatible': true,
      'installed': false,
    }),
    json['blocked_reason'] as String?,
  );
}

class CatalogUpdateReport {
  const CatalogUpdateReport(this.updates, this.incomparableVersions);
  final List<CatalogUpdate> updates;
  final int incomparableVersions;
  factory CatalogUpdateReport.fromJson(Map<String, dynamic> json) =>
      CatalogUpdateReport(
        (json['updates'] as List)
            .map((v) => CatalogUpdate.fromJson(v as Map<String, dynamic>))
            .toList(),
        json['incomparable_versions'] as int,
      );
}

class DownloadCacheEntry {
  const DownloadCacheEntry(
    this.id,
    this.manifest,
    this.committedBytes,
    this.active,
    this.error,
  );
  final String id;
  final ComponentEntry? manifest;
  final int committedBytes;
  final bool active;
  final String? error;
  factory DownloadCacheEntry.fromJson(Map<String, dynamic> json) =>
      DownloadCacheEntry(
        json['id'] as String,
        json['manifest'] == null
            ? null
            : ComponentEntry.fromJson({
                'manifest': json['manifest'],
                'host_compatible': true,
                'installed': false,
              }),
        json['committed_bytes'] as int,
        json['active'] as bool,
        json['error'] as String?,
      );
}

enum UpstreamProvider {
  dxvk('dxvk', 'DXVK'),
  vkd3dProton('vkd3d_proton', 'VKD3D-Proton'),
  dxvkNvapi('dxvk_nvapi', 'DXVK-NVAPI'),
  kron4ekWine('kron4ek_wine', 'Kron4ek Wine Builds'),
  bottlesWine('bottles_wine', 'Bottles Wine builds');

  const UpstreamProvider(this.wire, this.label);
  final String wire, label;
  static UpstreamProvider fromWire(String value) =>
      values.singleWhere((item) => item.wire == value);
}

class UpstreamRelease {
  const UpstreamRelease({
    required this.provider,
    required this.repository,
    required this.releasesUrl,
    this.tag,
    this.publishedAt,
    this.error,
    this.retryAfterSeconds,
  });
  final UpstreamProvider provider;
  final String repository, releasesUrl;
  final String? tag, publishedAt, error;
  final int? retryAfterSeconds;
  factory UpstreamRelease.fromJson(Map<String, dynamic> json) =>
      UpstreamRelease(
        provider: UpstreamProvider.fromWire(json['provider'] as String),
        repository: json['repository'] as String,
        releasesUrl: json['releases_url'] as String,
        tag: json['tag'] as String?,
        publishedAt: json['published_at'] as String?,
        error: (json['error'] as Map?)?['message'] as String?,
        retryAfterSeconds: json['retry_after_seconds'] as int?,
      );
}
