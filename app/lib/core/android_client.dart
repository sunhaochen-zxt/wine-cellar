// SPDX-License-Identifier: GPL-3.0-only
import 'dart:convert';

import 'package:flutter/services.dart';

import 'models.dart';
import 'protocol_client.dart';

/// Application-owned JNI core. The same versioned JSON protocol is used on
/// Linux, but no executable is spawned from Android's writable filesDir.
class AndroidCellarClient extends ProtocolCellarClient {
  AndroidCellarClient({
    this.channel = const MethodChannel('org.winecellar.app/core'),
  });

  final MethodChannel channel;
  var _nextId = 1;
  var _closed = false;

  Future<String?> configDirectory() =>
      channel.invokeMethod<String>('configDirectory');

  Future<bool> waylandProbeAvailable() async =>
      await channel.invokeMethod<bool>('waylandProbeAvailable') ?? false;

  Future<void> openWaylandProbe() => channel.invokeMethod<void>('openWaylandProbe');

  Future<String?> selectWindowsExecutable() =>
      channel.invokeMethod<String>('selectWindowsExecutable');

  /// Explicit, pinned publisher download. Core re-verifies before installing.
  Future<void> installBionicRunner() async {
    final path = await channel.invokeMethod<String>('downloadBionicRunner');
    if (path == null) {
      throw const CellarException('runner_download', 'Runner download failed');
    }
    await call('install_runtime_archive', {'archive_path': path});
  }

  @override
  Future<dynamic> call(String method, [Map<String, dynamic>? params]) async {
    if (_closed) {
      throw const CellarException('closed', 'Core client is closed');
    }
    final id = _nextId++;
    final String? raw;
    try {
      raw = await channel.invokeMethod<String>(
        'call',
        jsonEncode({
          'api_version': 1,
          'id': id,
          'method': method,
          'params': ?params,
        }),
      );
    } on PlatformException catch (error) {
      throw CellarException(error.code, error.message ?? 'Native core failed');
    } on MissingPluginException {
      throw const CellarException('transport_error', 'Native core unavailable');
    }
    if (_closed) {
      throw const CellarException('closed', 'Core client is closed');
    }
    final Map<String, dynamic> response;
    try {
      response = jsonDecode(raw!) as Map<String, dynamic>;
    } catch (_) {
      throw const CellarException('invalid_response', 'Invalid core response');
    }
    if (response['api_version'] != 1 || response['id'] != id) {
      throw const CellarException(
        'invalid_response',
        'Incompatible core response',
      );
    }
    if (response['status'] == 'ok') return response['result'];
    final error = response['error'];
    if (response['status'] == 'error' && error is Map) {
      throw CellarException(
        error['code'].toString(),
        error['message'].toString(),
      );
    }
    throw const CellarException('invalid_response', 'Invalid core response');
  }

  @override
  Future<void> close() async {
    // An Activity or Flutter engine closing does not destroy a native session.
    _closed = true;
  }
}
