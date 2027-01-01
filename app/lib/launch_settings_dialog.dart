// SPDX-License-Identifier: GPL-3.0-only
import 'package:material_ui/material_ui.dart';

import 'core/models.dart';

class LaunchSettingsDialog extends StatefulWidget {
  const LaunchSettingsDialog({
    required this.title,
    required this.settings,
    this.sync,
    this.capabilities = const [],
    super.key,
  });
  final String title;
  final LaunchSettings settings;
  final List<Capability> capabilities;
  // Synchronization is a prefix setting, never a per-program setting.
  final SyncPreference? sync;

  @override
  State<LaunchSettingsDialog> createState() => _LaunchSettingsDialogState();
}

class _LaunchSettingsDialogState extends State<LaunchSettingsDialog> {
  late final TextEditingController _cwd = TextEditingController(
    text: widget.settings.workingDirectory ?? '',
  );
  late final TextEditingController _env = TextEditingController(
    text: widget.settings.environment.entries
        .map((e) => e.value == null ? e.key : '${e.key}=${e.value}')
        .join('\n'),
  );
  late final TextEditingController _dlls = TextEditingController(
    text: widget.settings.dllOverrides.entries
        .map((e) => e.value == null ? e.key : '${e.key}=${e.value!.wire}')
        .join('\n'),
  );
  late bool _exeDirectory = widget.settings.workingDirectory == '';
  late GpuPreference? _gpu = widget.settings.gpu;
  late SyncPreference? _sync = widget.sync;
  late bool? _mangohud = widget.settings.mangohud;
  late bool? _gamemode = widget.settings.gamemode;
  String? _error;
  @override
  void dispose() {
    _cwd.dispose();
    _env.dispose();
    _dlls.dispose();
    super.dispose();
  }

  Map<String, String?> _parse(String lines, {required bool dll}) {
    final result = <String, String?>{};
    for (final line in lines.split('\n')) {
      if (line.trim().isEmpty) continue;
      final separator = line.indexOf('=');
      final name = (separator < 0 ? line : line.substring(0, separator)).trim();
      final value = separator < 0 ? null : line.substring(separator + 1);
      final pattern = dll
          ? RegExp(r'^[a-zA-Z0-9_.-]+$')
          : RegExp(r'^[a-zA-Z_][a-zA-Z0-9_]*$');
      if (!pattern.hasMatch(name) || result.containsKey(name)) {
        throw FormatException('Invalid or duplicate name: $name');
      }
      result[name] = value;
    }
    return result;
  }

  void _submit() {
    try {
      final cwd = _cwd.text.trim();
      if (!_exeDirectory && cwd.isNotEmpty && !cwd.startsWith('/')) {
        throw const FormatException(
          'Working directory must be an absolute path.',
        );
      }
      final dlls = _parse(_dlls.text, dll: true).map((name, mode) {
        if (mode == null) return MapEntry<String, DllMode?>(name, null);
        try {
          return MapEntry<String, DllMode?>(
            name,
            DllMode.fromWire(mode.trim()),
          );
        } on StateError {
          throw FormatException('Unknown DLL mode for $name: $mode');
        }
      });
      final settings = LaunchSettings(
        workingDirectory: _exeDirectory
            ? ''
            : cwd.isEmpty
            ? null
            : cwd,
        environment: _parse(_env.text, dll: false),
        dllOverrides: dlls,
        gpu: _gpu,
        mangohud: _mangohud,
        gamemode: _gamemode,
      );
      Navigator.pop(context, (settings, _sync));
    } on FormatException catch (error) {
      setState(() => _error = error.message);
    }
  }

  Widget _gameTool(
    String name,
    String feature,
    bool? value,
    ValueChanged<bool?> change,
  ) {
    final available = widget.capabilities.any(
      (c) => c.feature == feature && c.available,
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        DropdownButtonFormField<String>(
          initialValue: value == null
              ? 'inherit'
              : value
              ? 'on'
              : 'off',
          decoration: InputDecoration(labelText: name),
          items: [
            DropdownMenuItem(
              value: 'inherit',
              child: Text(
                widget.sync == null ? 'Inherit environment' : 'Host default',
              ),
            ),
            DropdownMenuItem(value: 'on', child: Text('Enable $name')),
            DropdownMenuItem(value: 'off', child: Text('Disable $name')),
          ],
          onChanged: (value) => change(
            value == null || value == 'inherit' ? null : value == 'on',
          ),
        ),
        Text(
          available
              ? 'Executable found on host. Actual support depends on libraries, driver and daemon.'
              : 'Not detected on host. Install separately before enabling; no automatic installation.',
        ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: Text(widget.title),
    content: SizedBox(
      width: 520,
      child: SingleChildScrollView(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(
              widget.sync == null
                  ? 'Unset fields inherit environment defaults. Settings affect only this launch or saved shortcut.'
                  : 'These defaults apply to future launches. Synchronization belongs to the whole prefix; stop running programs before changing its active mode.',
            ),
            const SizedBox(height: 12),
            TextField(
              controller: _cwd,
              enabled: !_exeDirectory,
              decoration: const InputDecoration(
                labelText: 'Working directory (absolute path)',
              ),
            ),
            CheckboxListTile(
              contentPadding: EdgeInsets.zero,
              title: const Text('Use executable directory'),
              value: _exeDirectory,
              onChanged: (value) =>
                  setState(() => _exeDirectory = value ?? false),
            ),
            const SizedBox(height: 12),
            TextField(
              controller: _env,
              minLines: 2,
              maxLines: 5,
              decoration: const InputDecoration(
                labelText: 'Environment variables',
                helperText:
                    'NAME=value per line; NAME alone removes a variable.',
              ),
            ),
            const SizedBox(height: 16),
            TextField(
              controller: _dlls,
              minLines: 2,
              maxLines: 5,
              decoration: const InputDecoration(
                labelText: 'DLL overrides',
                helperText: 'name=native, builtin, native_builtin, builtin_native or disabled. Name alone removes an inherited custom rule.',
                helperMaxLines: 3,
              ),
            ),
            const SizedBox(height: 16),
            DropdownButtonFormField<String>(
              initialValue: _gpu?.wire ?? '',
              decoration: const InputDecoration(labelText: 'GPU preference'),
              items: [
                const DropdownMenuItem(
                  value: '',
                  child: Text('Inherit / host default'),
                ),
                for (final gpu in GpuPreference.values)
                  DropdownMenuItem(value: gpu.wire, child: Text(gpu.label)),
              ],
              onChanged: (value) => setState(
                () => _gpu = value == null || value.isEmpty
                    ? null
                    : GpuPreference.fromWire(value),
              ),
            ),
            const Text(
              'GPU offload is a driver request; hardware availability is not guaranteed.',
            ),
            const SizedBox(height: 16),
            _gameTool(
              'MangoHud',
              'mangohud',
              _mangohud,
              (value) => setState(() => _mangohud = value),
            ),
            const SizedBox(height: 16),
            _gameTool(
              'GameMode',
              'gamemode',
              _gamemode,
              (value) => setState(() => _gamemode = value),
            ),
            if (_sync != null) ...[
              const SizedBox(height: 16),
              DropdownButtonFormField<SyncPreference>(
                initialValue: _sync,
                isExpanded: true,
                decoration: const InputDecoration(
                  labelText: 'Prefix synchronization',
                ),
                items: [
                  for (final sync in SyncPreference.values)
                    DropdownMenuItem(value: sync, child: Text(sync.label)),
                ],
                onChanged: (value) => setState(() => _sync = value),
              ),
              const Text(
                'Runner-specific flags may be ignored by unsupported runners. NTSync also requires accessible /dev/ntsync. Windows version is configured through Winecfg.',
              ),
            ],
            if (_error != null)
              Padding(
                padding: const EdgeInsets.only(top: 12),
                child: Text(
                  _error!,
                  style: TextStyle(color: Theme.of(context).colorScheme.error),
                ),
              ),
          ],
        ),
      ),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: const Text('Cancel'),
      ),
      FilledButton(onPressed: _submit, child: const Text('Save settings')),
    ],
  );
}
