// SPDX-License-Identifier: GPL-3.0-only
import 'models.dart';

/// Optional, capability-gated Linux Wine dependency provider.
abstract interface class DependencyClient {
  Future<List<DependencyCatalogEntry>> inspectDependencyCatalog(
    String yaml,
    String kind,
  );
  Future<DependencyRecipe> inspectDependency(String yaml);
  Future<CellarSession> launchDependencyStep({
    required String environmentId,
    required String runtimeId,
    required String manifestYaml,
    required int stepIndex,
    required String localPath,
    required String expectedSha256,
  });
  Future<CellarSession> applyDependencyOverride({
    required String environmentId,
    required String runtimeId,
    required String manifestYaml,
    required int stepIndex,
  });
}

class DependencyCatalogEntry {
  const DependencyCatalogEntry({
    required this.id,
    required this.name,
    required this.description,
    required this.category,
    required this.manifestPath,
    this.architecture,
    this.grade,
  });
  final String id, name, description, category, manifestPath;
  final String? architecture, grade;
  factory DependencyCatalogEntry.fromJson(Map<String, dynamic> j) =>
      DependencyCatalogEntry(
        id: j['id'] as String,
        name: j['name'] as String? ?? j['id'] as String,
        description: j['description'] as String? ?? '',
        category: j['category'] as String,
        manifestPath: j['manifest_path'] as String,
        architecture: j['architecture']?.toString(),
        grade: j['grade']?.toString(),
      );
}

class DependencyRecipe {
  const DependencyRecipe({
    required this.name,
    required this.description,
    required this.dependencies,
    required this.steps,
    required this.supported,
    required this.notices,
    this.provider,
    this.license,
    this.licenseUrl,
  });
  final String name, description;
  final String? provider, license, licenseUrl;
  final List<String> dependencies, notices;
  final List<DependencyRecipeStep> steps;
  final bool supported;
  factory DependencyRecipe.fromJson(Map<String, dynamic> j) => DependencyRecipe(
    name: j['name'] as String,
    description: j['description'] as String? ?? '',
    provider: j['provider'] as String?,
    license: j['license'] as String?,
    licenseUrl: j['license_url'] as String?,
    dependencies: (j['dependencies'] as List? ?? []).cast<String>(),
    notices: (j['notices'] as List? ?? []).cast<String>(),
    steps: (j['steps'] as List)
        .map((v) => DependencyRecipeStep.fromJson(v as Map<String, dynamic>))
        .toList(),
    supported: j['supported'] == true,
  );
}

class DependencyRecipeStep {
  const DependencyRecipeStep({
    required this.index,
    required this.kind,
    required this.arguments,
    required this.architecture,
    required this.supported,
    this.filename,
    this.url,
    this.checksum,
    this.reason,
    this.dllName,
    this.dllMode,
    this.fileSize,
  });
  final int index;
  final String kind;
  final String? filename, url, checksum, reason, dllName, dllMode;
  final int? fileSize;
  final List<String> arguments, architecture;
  final bool supported;
  factory DependencyRecipeStep.fromJson(Map<String, dynamic> j) =>
      DependencyRecipeStep(
        index: j['index'] as int,
        kind: j['kind'] as String,
        filename: j['filename'] as String?,
        url: j['url'] as String?,
        checksum: j['checksum'] as String?,
        arguments: (j['arguments'] as List? ?? []).cast<String>(),
        architecture: (j['architecture'] as List? ?? []).cast<String>(),
        supported: j['supported'] == true,
        reason: j['reason'] as String?,
        fileSize: j['file_size'] as int?,
        dllName: j['dll_name'] as String?,
        dllMode: j['dll_mode'] as String?,
      );
}
