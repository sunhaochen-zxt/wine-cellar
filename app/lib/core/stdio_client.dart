// SPDX-License-Identifier: GPL-3.0-only
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'protocol_client.dart';
import 'desktop_client.dart';
import 'models.dart';

/// Private inherited pipes only: no network listener or shell command.
class StdioCellarClient extends ProtocolCellarClient
    implements DesktopClient, StorageDirectoryClient {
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

  @override
  Future<dynamic> call(String method, [Map<String, dynamic>? params]) async {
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
            seconds:
                method == "windows_processes" ||
                    method == "terminate_windows_process"
                ? 25
                : method == 'list_component_storage' ||
                      method == 'remove_component'
                ? 120
                : method == 'delete_environment' || method == 'delete_snapshot'
                ? 300
                : method == 'discover_programs' ||
                      method == 'add_discovered_program'
                ? 60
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
  Future<void> close() async {
    _closed = true;
    // EOF detaches this bridge. The private manager remains available for
    // reconnect while sessions run; closing UI is never force-stop.
    _broken('Core client closed');
    await _stdout?.cancel();
    await _stderr?.cancel();
  }
}
