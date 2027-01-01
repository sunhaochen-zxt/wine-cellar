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
