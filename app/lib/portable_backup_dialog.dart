// SPDX-License-Identifier: GPL-3.0-only
import 'dart:async';

import 'package:material_ui/material_ui.dart';

import 'core/client.dart';
import 'core/models.dart';

class PortableBackupDialog extends StatefulWidget {
  const PortableBackupDialog({
    required this.client,
    this.environment,
    super.key,
  });
  final CellarClient client;
  final CellarEnvironment? environment;

  @override
  State<PortableBackupDialog> createState() => _PortableBackupDialogState();
}

class _PortableBackupDialogState extends State<PortableBackupDialog> {
  final _path = TextEditingController();
  final _name = TextEditingController();
  BackupTask? _task;
  Timer? _timer;
  bool _starting = false, _polling = false, _cancelRequested = false;
  String? _error;
  bool get _import => widget.environment == null;
  bool get _running => _starting || (_task != null && !_task!.status.terminal);
  @override
  void initState() {
    super.initState();
    unawaited(_resume());
  }

  void _observe(BackupTask task) {
    _timer?.cancel();
    setState(() => _task = task);
    if (!task.status.terminal) {
      _timer = Timer.periodic(
        const Duration(milliseconds: 500),
        (_) => unawaited(_poll()),
      );
    }
  }

  Future<void> _resume() async {
    try {
      final tasks = await widget.client.listBackupTasks();
      if (!mounted || _starting || _task != null) return;
      final running = tasks.where(
        (task) =>
            !task.status.terminal &&
            task.operation == (_import ? 'import' : 'export') &&
            (_import || task.environmentId == widget.environment!.id),
      );
      if (running.isNotEmpty) {
        _path.text = running.last.path;
        _observe(running.last);
      }
    } catch (error) {
      if (mounted) setState(() => _error = error.toString());
    }
  }

  @override
  void dispose() {
    _timer?.cancel();
    _path.dispose();
    _name.dispose();
    super.dispose();
  }

  Future<void> _start() async {
    final path = _path.text.trim(), name = _name.text.trim();
    if (!path.startsWith('/') || (_import && name.isEmpty)) {
      setState(
        () => _error =
            'Enter an absolute local file path and a new environment name.',
      );
      return;
    }
    setState(() {
      _starting = true;
      _error = null;
      _task = null;
      _cancelRequested = false;
    });
    try {
      final task = _import
          ? await widget.client.importBackup(path, name)
          : await widget.client.exportBackup(widget.environment!.id, path);
      if (!mounted) return;
      _observe(task);
    } catch (error) {
      if (mounted) setState(() => _error = error.toString());
    } finally {
      if (mounted) setState(() => _starting = false);
    }
  }

  Future<void> _poll() async {
    if (_polling || _task == null || _task!.status.terminal) return;
    _polling = true;
    try {
      final list = await widget.client.listBackupTasks();
      final task = list.firstWhere((item) => item.id == _task!.id);
      if (!mounted) return;
      setState(() {
        _task = task;
        _error = null;
      });
      if (task.status.terminal) _timer?.cancel();
    } catch (error) {
      if (mounted) setState(() => _error = error.toString());
    } finally {
      _polling = false;
    }
  }

  Future<void> _cancel() async {
    final task = _task;
    if (task == null || _cancelRequested) return;
    setState(() => _cancelRequested = true);
    try {
      await widget.client.cancelBackup(task.id);
      await _poll();
    } catch (error) {
      if (mounted) {
        setState(() {
          _error = error.toString();
          _cancelRequested = false;
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) => PopScope(
    canPop: !_starting,
    child: AlertDialog(
      title: Text(
        _import
            ? 'Import portable environment'
            : 'Export · ${widget.environment!.name}',
      ),
      content: SizedBox(
        width: 520,
        child: SingleChildScrollView(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(
                _import
                    ? 'Choose a trusted backup archive. Import creates a new environment, never overwrites one, and does not execute Wine. Review external path mappings and install missing runner/components before launching.'
                    : 'Stop all programs before exporting. Choose a new local output filename, for example /home/user/Office.cellar. Prefix data and settings are included, not runner downloads or external drives. No snapshot is created.',
              ),
              const SizedBox(height: 16),
              TextField(
                controller: _path,
                enabled: !_running,
                decoration: const InputDecoration(
                  labelText: 'Backup file path',
                ),
              ),
              if (_import) ...[
                const SizedBox(height: 12),
                TextField(
                  controller: _name,
                  enabled: !_running,
                  decoration: const InputDecoration(
                    labelText: 'New environment name',
                  ),
                ),
              ],
              if (_task != null) ...[
                const SizedBox(height: 16),
                if (_running) const LinearProgressIndicator(),
                Text(
                  '${_task!.status.name} · ${_task!.phase.replaceAll("_", " ")} · ${(_task!.bytesProcessed / 1048576).toStringAsFixed(1)} MiB',
                ),
                if (_task!.error != null) Text(_task!.error!),
                for (final warning in _task!.warnings)
                  Padding(
                    padding: const EdgeInsets.only(top: 8),
                    child: Text(warning),
                  ),
              ],
              if (_error != null)
                Text(
                  _error!,
                  style: TextStyle(color: Theme.of(context).colorScheme.error),
                ),
            ],
          ),
        ),
      ),
      actions: [
        TextButton(
          onPressed: _starting ? null : () => Navigator.pop(context),
          child: Text(_running ? 'Close (continues)' : 'Close'),
        ),
        if (_running)
          TextButton(
            onPressed: _task == null || _cancelRequested ? null : _cancel,
            child: const Text('Cancel task'),
          ),
        if (_task?.status != InstallStatus.succeeded)
          FilledButton(
            onPressed: _running ? null : _start,
            child: Text(_import ? 'Import' : 'Export'),
          ),
      ],
    ),
  );
}
