// SPDX-License-Identifier: GPL-3.0-only
/// Optional independent Windows engine; never exposes Wine prefix operations.
abstract interface class PocketNtClient {
  Future<PocketNtOverview> pocketNtOverview();
  Future<void> createPocketNtBottle(String name);
  Future<void> deletePocketNtBottle(String bottleId, String confirmedName);
  Future<PocketNtOverview> installPocketNt({String? localArchive});
  Future<PocketNtOverview> launchPocketNt(
    String bottleId, {
    required String mode,
    String? executable,
    List<String> arguments = const [],
  });
  Future<String> pocketNtLogs(String bottleId);
}

class PocketNtBottle {
  const PocketNtBottle(
    this.id,
    this.name,
    this.rootfs,
    this.initialized,
    this.running,
    this.exitCode,
  );
  final String id, name, rootfs;
  final bool initialized, running;
  final int? exitCode;
  factory PocketNtBottle.fromJson(Map<String, dynamic> json) {
    final bottle = json['bottle'] as Map<String, dynamic>;
    if (bottle['engine'] != 'pocketnt') {
      throw const FormatException('Invalid PocketNT engine binding');
    }
    return PocketNtBottle(
      bottle['id'] as String,
      bottle['name'] as String,
      json['rootfs'] as String,
      json['initialized'] as bool,
      json['running'] as bool,
      json['exit_code'] as int?,
    );
  }
}

class PocketNtOverview {
  const PocketNtOverview(
    this.version,
    this.architecture,
    this.installed,
    this.pagesSupported,
    this.downloadUrl,
    this.bottles,
  );
  final String version, architecture, downloadUrl;
  final bool installed, pagesSupported;
  final List<PocketNtBottle> bottles;
  factory PocketNtOverview.fromJson(Map<String, dynamic> json) =>
      PocketNtOverview(
        json['version'] as String,
        json['architecture'] as String,
        json['installed'] as bool,
        json['page_size_supported'] as bool,
        json['download_url'] as String,
        (json['bottles'] as List)
            .map((b) => PocketNtBottle.fromJson(b as Map<String, dynamic>))
            .toList(),
      );
}
