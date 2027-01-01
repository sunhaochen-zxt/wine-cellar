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
  const CellarEnvironment(this.id, this.name, this.template);
  final String id;
  final String name;
  final EnvironmentTemplate template;

  factory CellarEnvironment.fromJson(Map<String, dynamic> json) =>
      CellarEnvironment(
        json['id'] as String,
        json['name'] as String,
        EnvironmentTemplate.values.byName(json['template'] as String),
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
  failed;

  bool get terminal => this == exited || this == failed;
}

enum StopMode { graceful, force }

enum DisplayPreference { auto, wayland, x11 }

class LaunchRequest {
  const LaunchRequest({
    required this.environmentId,
    required this.runtimeId,
    required this.executable,
    this.arguments = const [],
    this.wineDebug,
    this.display = DisplayPreference.auto,
  });
  final String environmentId;
  final String runtimeId;
  final String executable;
  final List<String> arguments;
  final String? wineDebug;
  final DisplayPreference display;
  factory LaunchRequest.fromJson(Map<String, dynamic> json) => LaunchRequest(
    environmentId: json['environment_id'] as String,
    runtimeId: json['runtime_id'] as String,
    executable: json['executable'] as String,
    arguments: (json['arguments'] as List? ?? []).cast<String>(),
    wineDebug: json['wine_debug'] as String?,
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
  });
  final String id;
  final String environmentId;
  final String runtimeId;
  final String executable;
  final SessionStatus state;
  final List<OwnedProcess> processes;
  final int? exitCode;
  final String? error;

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
