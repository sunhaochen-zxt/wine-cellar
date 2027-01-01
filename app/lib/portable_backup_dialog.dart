// SPDX-License-Identifier: GPL-3.0-only
import 'dart:async';

import 'package:material_ui/material_ui.dart';

import 'cellar_localizations.dart';

import 'core/client.dart';
import 'core/models.dart';

class PortableBackupDialog extends StatefulWidget {
  const PortableBackupDialog({
    required this.client,
    this.environment,
    this.initialOperation,
    super.key,
  });
  final CellarClient client;
  final CellarEnvironment? environment;
  final String? initialOperation;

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
  late String _mode =
      widget.initialOperation ?? (_import ? 'import' : 'export');
  bool _confirmedStopped = false;
  bool get _needsName => _import || _mode == 'duplicate';
  bool get _needsPath => _mode != 'duplicate';
  String get _action => switch (_mode) {
    'duplicate' => 'Duplicate',
    'export_config' => 'Export settings',
    'import_config' => 'Import settings',
    'import_external' => 'Import prefix',
    _ => _import ? 'Import' : 'Export',
  };

  bool get _running => _starting || (_task != null && !_task!.status.terminal);
  @override
  void initState() {
    super.initState();
    if (_mode == 'duplicate') _name.text = "${widget.environment!.name} copy";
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
            task.operation == _mode &&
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
    if ((_needsPath && !path.startsWith('/')) ||
        (_needsName && name.isEmpty) ||
        (_mode == 'import_external' && !_confirmedStopped)) {
      setState(
        () => _error = context.tr(
          'Enter the required absolute path, new name, and stopped confirmation.',
        ),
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
      final task = await switch (_mode) {
        'duplicate' => widget.client.duplicateEnvironment(
          widget.environment!.id,
          name,
        ),
        'export_config' => widget.client.exportConfig(
          widget.environment!.id,
          path,
        ),
        'import_config' => widget.client.importConfig(path, name),
        'import_external' => widget.client.importExternalPrefix(
          path,
          name,
          _confirmedStopped,
        ),
        'import' => widget.client.importBackup(path, name),
        _ => widget.client.exportBackup(widget.environment!.id, path),
      };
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
        _mode == 'import'
            ? context.tr("Import portable Bottle")
            : _import
            ? _action
            : '$_action · ${widget.environment!.name}',
      ),
      content: SizedBox(
        width: 520,
        child: SingleChildScrollView(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            mainAxisSize: MainAxisSize.min,
            children: [
              DropdownButtonFormField<String>(
                initialValue: _mode,
                decoration: InputDecoration(labelText: context.tr("Operation")),
                items: _import
                    ? [
                        DropdownMenuItem(
                          value: 'import',
                          child: Text(context.tr("Import portable backup")),
                        ),
                        DropdownMenuItem(
                          value: 'import_config',
                          child: Text(context.tr("Import configuration only")),
                        ),
                        DropdownMenuItem(
                          value: 'import_external',
                          child: Text(
                            context.tr("Import external Wine prefix"),
                          ),
                        ),
                      ]
                    : [
                        DropdownMenuItem(
                          value: 'export',
                          child: Text(context.tr("Export portable backup")),
                        ),
                        DropdownMenuItem(
                          value: 'duplicate',
                          child: Text(context.tr("Duplicate Bottle")),
                        ),
                        DropdownMenuItem(
                          value: 'export_config',
                          child: Text(context.tr("Export configuration only")),
                        ),
                      ],
                onChanged: _running
                    ? null
                    : (value) {
                        if (value == null) return;
                        setState(() {
                          _mode = value;
                          _task = null;
                          _error = null;
                          if (value == 'duplicate' && _name.text.isEmpty) {
                            _name.text = "${widget.environment!.name} copy";
                          }
                        });
                        unawaited(_resume());
                      },
              ),
              const SizedBox(height: 12),
              Text(
                context.tr(switch (_mode) {
                  'duplicate' => 'Copies a stopped Bottle into a new independent prefix, preserving internal shortcuts and settings. No snapshot is created.',
                  'export_config' => 'Exports only Bottle settings, not applications, runner binding, or prefix files. Never overwrites a file.',
                  'import_config' => 'Creates a fresh profile with recorded settings, without installing any dependencies or choosing a runner.',
                  'import_external' => 'Choose the actual trusted Wine prefix directory containing system.reg and user.reg. Close its Wine and wineserver first. Copies data, not foreign launcher settings or runner packages. Review external mappings before launch.',
                  'import' => 'Choose a trusted backup archive. Import creates a new Bottle, never overwrites one, and does not execute Wine. Review external path mappings and install missing runner/components before launching.',
                  _ => 'Stop all programs before exporting. Choose a new local output filename, for example /home/user/Office.cellar. Prefix data and settings are included, not runner downloads or external drives. No snapshot is created.',
                }),
              ),
              const SizedBox(height: 16),
              if (_needsPath)
                TextField(
                  controller: _path,
                  enabled: !_running,
                  decoration: InputDecoration(
                    labelText: _mode == 'import_external'
                        ? context.tr("External prefix path")
                        : _mode.endsWith('config')
                        ? context.tr("Configuration file path")
                        : context.tr("Backup file path"),
                  ),
                ),
              if (_needsName) ...[
                const SizedBox(height: 12),
                TextField(
                  controller: _name,
                  enabled: !_running,
                  decoration: InputDecoration(
                    labelText: context.tr("New Bottle name"),
                  ),
                ),
              ],
              if (_mode == 'import_external')
                CheckboxListTile(
                  value: _confirmedStopped,
                  onChanged: _running
                      ? null
                      : (value) =>
                            setState(() => _confirmedStopped = value ?? false),
                  title: Text(
                    context.tr(
                      "All external Wine programs and wineserver are stopped",
                    ),
                  ),
                ),
              if (_task != null) ...[
                const SizedBox(height: 16),
                if (_running) const LinearProgressIndicator(),
                Text(
                  context.tr("{0} · {1} · {2} MiB", [
                    context.tr(_task!.status.name),
                    context.tr(_task!.phase.replaceAll("_", " ")),
                    (_task!.bytesProcessed / 1048576).toStringAsFixed(1),
                  ]),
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
          child: Text(
            _running ? context.tr("Close (continues)") : context.tr("Close"),
          ),
        ),
        if (_running)
          TextButton(
            onPressed: _task == null || _cancelRequested ? null : _cancel,
            child: Text(context.tr("Cancel task")),
          ),
        if (_task?.status != InstallStatus.succeeded)
          FilledButton(
            onPressed: _running ? null : _start,
            child: Text(context.tr(_action)),
          ),
      ],
    ),
  );
}
