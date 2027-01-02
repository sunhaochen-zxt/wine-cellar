// SPDX-License-Identifier: GPL-3.0-only
import 'dart:convert';

import 'package:material_ui/material_ui.dart';

import 'cellar_localizations.dart';

import 'core/models.dart';

class LaunchSettingsDialog extends StatefulWidget {
  const LaunchSettingsDialog({
    required this.title,
    required this.settings,
    this.sync,
    this.capabilities = const [],
    this.environment,
    this.runtimes = const [],
    this.androidHost = false,
    super.key,
  });
  final String title;
  final LaunchSettings settings;
  final List<Capability> capabilities;
  final CellarEnvironment? environment;
  final List<RuntimeInfo> runtimes;
  final bool androidHost;
  // Synchronization is a prefix setting, never a per-program setting.
  final SyncPreference? sync;

  @override
  State<LaunchSettingsDialog> createState() => _LaunchSettingsDialogState();
}

class _CommandEditor {
  _CommandEditor(HostCommandSetting? setting)
    : mode = setting == null
          ? 'inherit'
          : setting.executable == null
          ? 'disabled'
          : 'command',
      path = TextEditingController(text: setting?.executable ?? ''),
      args = TextEditingController(
        text: jsonEncode(setting?.arguments ?? const <String>[]),
      );
  String mode;
  final TextEditingController path, args;
  void dispose() {
    path.dispose();
    args.dispose();
  }

  HostCommandSetting? value() {
    if (mode == 'inherit') return null;
    if (mode == 'disabled') return const HostCommandSetting.disabled();
    if (!path.text.startsWith('/')) {
      throw const FormatException(
        'Choose an absolute trusted executable path.',
      );
    }
    final parsed = jsonDecode(args.text);
    if (parsed is! List || parsed.any((v) => v is! String)) {
      throw const FormatException('Arguments must be a JSON array of strings.');
    }
    return HostCommandSetting.command(path.text, parsed.cast<String>());
  }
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
  late SyncPreference? _sync =
      widget.androidHost &&
          widget.sync != null &&
          ![
            SyncPreference.runnerDefault,
            SyncPreference.server,
          ].contains(widget.sync)
      ? SyncPreference.runnerDefault
      : widget.sync;
  bool get _box64Available => widget.capabilities.any(
    (c) => c.feature == 'android_box64_settings' && c.available,
  );
  late Box64Mode? _box64Mode = widget.settings.android?.box64Mode;
  late int? _box64Log = widget.settings.android?.box64LogLevel;
  late final TextEditingController _box64Cpu = TextEditingController(
    text: widget.settings.android?.box64MaxCpu?.toString() ?? '',
  );
  late String _runner = widget.environment?.preferredRuntimeId ?? "";
  late bool? _mangohud = widget.settings.mangohud;
  late bool? _gamemode = widget.settings.gamemode;
  late bool? _gamescope = widget.settings.gamescope;
  late bool? _disableDxvk = widget.settings.disableDxvk,
      _disableVkd3d = widget.settings.disableVkd3d,
      _disableNvapi = widget.settings.disableNvapi;
  late final _gamescopeFps = TextEditingController(
    text: widget.settings.gamescopeFps?.toString() ?? '',
  );
  late final _dxvkFps = TextEditingController(
    text: widget.settings.dxvkFrameRate?.toString() ?? '',
  );
  late final _wrapper = _CommandEditor(widget.settings.wrapper),
      _preLaunch = _CommandEditor(widget.settings.preLaunch),
      _postLaunch = _CommandEditor(widget.settings.postLaunch);
  String? _error;
  @override
  void dispose() {
    _cwd.dispose();
    _env.dispose();
    _dlls.dispose();
    _gamescopeFps.dispose();
    _dxvkFps.dispose();
    _box64Cpu.dispose();
    _wrapper.dispose();
    _preLaunch.dispose();
    _postLaunch.dispose();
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

  int? _rate(TextEditingController controller) {
    final text = controller.text.trim();
    if (text.isEmpty) return null;
    final v = int.tryParse(text);
    if (v == null || v < 0 || v > 1000) {
      throw const FormatException(
        'Frame rate must be between 0 and 1000 FPS, or blank to inherit.',
      );
    }
    return v;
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
      final cpuText = _box64Cpu.text.trim();
      final cpu = cpuText.isEmpty ? null : int.tryParse(cpuText);
      if (widget.androidHost &&
          _box64Available &&
          cpuText.isNotEmpty &&
          (cpu == null || cpu < 0 || cpu > 64)) {
        throw const FormatException(
          "Box64 exposed CPU count must be 0–64 or blank to inherit.",
        );
      }
      final settings = LaunchSettings(
        workingDirectory: _exeDirectory
            ? ''
            : cwd.isEmpty
            ? null
            : cwd,
        environment: _parse(_env.text, dll: false),
        dllOverrides: dlls,
        gpu: widget.androidHost ? null : _gpu,
        mangohud: widget.androidHost ? null : _mangohud,
        gamemode: widget.androidHost ? null : _gamemode,
        gamescope: widget.androidHost ? null : _gamescope,
        gamescopeFps: widget.androidHost ? null : _rate(_gamescopeFps),
        dxvkFrameRate: widget.androidHost ? null : _rate(_dxvkFps),
        disableDxvk: widget.androidHost ? null : _disableDxvk,
        disableVkd3d: widget.androidHost ? null : _disableVkd3d,
        disableNvapi: widget.androidHost ? null : _disableNvapi,
        wrapper: widget.androidHost ? null : _wrapper.value(),
        preLaunch: widget.androidHost ? null : _preLaunch.value(),
        postLaunch: widget.androidHost ? null : _postLaunch.value(),
        android: widget.androidHost && _box64Available
            ? AndroidLaunchSettings(
                box64Mode: _box64Mode,
                box64MaxCpu: cpu,
                box64LogLevel: _box64Log,
              )
            : widget.settings.android,
      );
      Navigator.pop(context, (
        settings,
        _sync,
        _runner.isEmpty ? null : _runner,
      ));
    } on FormatException catch (error) {
      setState(() => _error = context.tr(error.message));
    }
  }

  Widget _envPreset(String label, String key, Map<String, String> presets) {
    final lines = _env.text.split('\n');
    final matches = lines
        .where((line) => line.split('=').first.trim() == key)
        .toList();
    final raw = matches.length == 1 ? matches.first : null;
    final separator = raw?.indexOf('=') ?? -1;
    final value = raw == null
        ? (matches.isEmpty ? 'inherit' : 'custom')
        : separator < 0
        ? 'unset'
        : raw.substring(separator + 1);
    final selected =
        presets.containsKey(value) || value == 'inherit' || value == 'unset'
        ? value
        : 'custom';
    return DropdownButtonFormField<String>(
      isExpanded: true,
      key: ValueKey('$key:$selected'),
      initialValue: selected,
      decoration: InputDecoration(labelText: context.tr(label)),
      items: [
        DropdownMenuItem(
          value: 'inherit',
          child: Text(context.tr("Inherit / host default")),
        ),
        DropdownMenuItem(
          value: 'unset',
          child: Text(context.tr("Unset variable")),
        ),
        for (final p in presets.entries)
          DropdownMenuItem(value: p.key, child: Text(context.tr(p.value))),
        DropdownMenuItem(
          value: 'custom',
          child: Text(context.tr("Custom (advanced environment variables)")),
        ),
      ],
      onChanged: (choice) {
        if (choice == null || choice == 'custom') return;
        setState(() {
          final next = lines
              .where((line) => line.split('=').first.trim() != key)
              .toList();
          if (choice == 'unset') {
            next.add(key);
          } else if (choice != 'inherit') {
            next.add('$key=$choice');
          }
          _env.text = next.where((line) => line.trim().isNotEmpty).join('\n');
        });
      },
    );
  }

  Widget _graphicsOverride(
    String name,
    bool? value,
    void Function(bool?) change,
  ) => DropdownButtonFormField<String>(
    isExpanded: true,
    initialValue: value == null
        ? 'inherit'
        : value
        ? 'disable'
        : 'enable',
    decoration: InputDecoration(labelText: context.tr(name)),
    items: [
      DropdownMenuItem(
        value: 'inherit',
        child: Text(context.tr("Inherit / selected prefix components")),
      ),
      DropdownMenuItem(
        value: 'disable',
        child: Text(
          context.tr("Disable {0} for this launch", [context.tr(name)]),
        ),
      ),
      DropdownMenuItem(
        value: 'enable',
        child: Text(
          context.tr("Use {0} if selected in prefix", [context.tr(name)]),
        ),
      ),
    ],
    onChanged: (v) =>
        change(v == null || v == 'inherit' ? null : v == 'disable'),
  );

  Widget _hostCommand(String label, _CommandEditor editor) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      DropdownButtonFormField<String>(
        isExpanded: true,
        initialValue: editor.mode,
        decoration: InputDecoration(labelText: context.tr(label)),
        items: [
          DropdownMenuItem(
            value: 'inherit',
            child: Text(context.tr("Inherit / off")),
          ),
          DropdownMenuItem(
            value: 'disabled',
            child: Text(context.tr("Explicitly off")),
          ),
          DropdownMenuItem(
            value: 'command',
            child: Text(context.tr("Run trusted local executable")),
          ),
        ],
        onChanged: (v) {
          if (v != null) setState(() => editor.mode = v);
        },
      ),
      if (editor.mode == 'command') ...[
        TextField(
          controller: editor.path,
          decoration: InputDecoration(
            labelText: context.tr("{0} executable (absolute path)", [
              context.tr(label),
            ]),
          ),
        ),
        TextField(
          controller: editor.args,
          minLines: 1,
          maxLines: 3,
          decoration: InputDecoration(
            labelText: context.tr("{0} literal arguments (JSON string array)", [
              label,
            ]),
            helperText: context.tr(
              "Example: [\"--flag\", \"file with spaces\"]",
            ),
          ),
        ),
      ],
      const SizedBox(height: 12),
    ],
  );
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
          isExpanded: true,
          initialValue: value == null
              ? 'inherit'
              : value
              ? 'on'
              : 'off',
          decoration: InputDecoration(labelText: context.tr(name)),
          items: [
            DropdownMenuItem(
              value: 'inherit',
              child: Text(
                widget.sync == null
                    ? context.tr("Inherit Bottle")
                    : context.tr("Host default"),
              ),
            ),
            DropdownMenuItem(
              value: 'on',
              child: Text(context.tr("Enable {0}", [context.tr(name)])),
            ),
            DropdownMenuItem(
              value: 'off',
              child: Text(context.tr("Disable {0}", [context.tr(name)])),
            ),
          ],
          onChanged: (value) => change(
            value == null || value == 'inherit' ? null : value == 'on',
          ),
        ),
        Text(
          available
              ? context.tr(
                  "Executable found on host. Actual support depends on libraries, driver and daemon.",
                )
              : context.tr(
                  "Not detected on host. Install separately before enabling; no automatic installation.",
                ),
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
                  ? context.tr(
                      "Unset fields inherit Bottle defaults. Settings affect only this launch or saved shortcut.",
                    )
                  : context.tr(
                      "These defaults apply to future launches. Synchronization belongs to the whole prefix; stop running programs before changing its active mode.",
                    ),
            ),
            const SizedBox(height: 12),
            if (widget.environment != null) ...[
              if (widget.environment!.managedRuntimeId != null)
                Text(
                  context.tr(
                    "Bound runner: {0}. Use Switch Wine runner to change it.",
                    [
                      widget.runtimes
                              .where((r) => r.id == _runner)
                              .firstOrNull
                              ?.name ??
                          "Unavailable",
                    ],
                  ),
                )
              else
                DropdownButtonFormField<String>(
                  initialValue: _runner,
                  isExpanded: true,
                  decoration: InputDecoration(
                    labelText: context.tr("Default Wine runner"),
                    helperText: context.tr(
                      "Preselected for new launches. Change it anytime.",
                    ),
                  ),
                  items: [
                    DropdownMenuItem(
                      value: '',
                      child: Text(context.tr("Choose on launch")),
                    ),
                    if (_runner.isNotEmpty &&
                        !widget.runtimes.any((r) => r.id == _runner))
                      DropdownMenuItem(
                        value: _runner,
                        child: Text(context.tr("Saved runner unavailable")),
                      ),
                    for (final runner in widget.runtimes)
                      DropdownMenuItem(
                        value: runner.id,
                        child: Text(runner.name),
                      ),
                  ],
                  onChanged: (value) => setState(() => _runner = value ?? ''),
                ),
              const SizedBox(height: 12),
            ],
            TextField(
              controller: _cwd,
              enabled: !_exeDirectory,
              decoration: InputDecoration(
                labelText: context.tr("Working directory (absolute path)"),
              ),
            ),
            CheckboxListTile(
              contentPadding: EdgeInsets.zero,
              title: Text(context.tr("Use executable directory")),
              value: _exeDirectory,
              onChanged: (value) =>
                  setState(() => _exeDirectory = value ?? false),
            ),
            const SizedBox(height: 12),
            TextField(
              controller: _env,
              onChanged: (_) => setState(() {}),
              minLines: 2,
              maxLines: 5,
              decoration: InputDecoration(
                labelText: context.tr("Environment variables"),
                helperText: context.tr(
                  "NAME=value per line; NAME alone removes a variable.",
                ),
              ),
            ),
            const SizedBox(height: 16),
            if (!widget.androidHost) ...[
              _envPreset('PulseAudio latency', 'PULSE_LATENCY_MSEC', const {
                '20': '20 ms',
                '40': '40 ms',
                '60': '60 ms',
                '80': '80 ms',
                '120': '120 ms',
                '200': '200 ms',
              }),
              Text(
                context.tr(
                  "Request for PulseAudio-compatible Wine audio; lower latency may stutter.",
                ),
              ),
              const SizedBox(height: 12),
              _envPreset('DXVK HUD', 'DXVK_HUD', const {
                '0': 'Off',
                'fps': 'FPS',
                'fps,frametimes': 'FPS + frame times',
                'full': 'Full HUD',
              }),
              Text(
                context.tr("Only DXVK-rendered applications honor this value."),
              ),
              const SizedBox(height: 16),
            ],
            TextField(
              controller: _dlls,
              minLines: 2,
              maxLines: 5,
              decoration: InputDecoration(
                labelText: context.tr("DLL overrides"),
                helperText: context.tr(
                  "name=native, builtin, native_builtin, builtin_native or disabled. Name alone removes an inherited custom rule.",
                ),
                helperMaxLines: 3,
              ),
            ),
            const SizedBox(height: 16),
            if (!widget.androidHost) ...[
              DropdownButtonFormField<String>(
                isExpanded: true,
                initialValue: _gpu?.wire ?? '',
                decoration: InputDecoration(
                  labelText: context.tr("GPU preference"),
                ),
                items: [
                  DropdownMenuItem(
                    value: '',
                    child: Text(context.tr("Inherit / host default")),
                  ),
                  for (final gpu in GpuPreference.values)
                    DropdownMenuItem(
                      value: gpu.wire,
                      child: Text(context.tr(gpu.label)),
                    ),
                ],
                onChanged: (value) => setState(
                  () => _gpu = value == null || value.isEmpty
                      ? null
                      : GpuPreference.fromWire(value),
                ),
              ),
              Text(
                context.tr(
                  "GPU offload is a driver request; hardware availability is not guaranteed.",
                ),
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
              const SizedBox(height: 12),
              ExpansionTile(
                title: Text(context.tr("Advanced launch control")),
                children: [
                  Text(
                    context.tr(
                      "Per-program graphics overrides do not change DLL files or other running programs. Disabling DXVK also disables dependent VKD3D and NVAPI. Built-in fallback depends on Wine.",
                    ),
                  ),
                  _graphicsOverride(
                    'DXVK',
                    _disableDxvk,
                    (v) => setState(() => _disableDxvk = v),
                  ),
                  _graphicsOverride(
                    'VKD3D',
                    _disableVkd3d,
                    (v) => setState(() => _disableVkd3d = v),
                  ),
                  _graphicsOverride(
                    'NVAPI',
                    _disableNvapi,
                    (v) => setState(() => _disableNvapi = v),
                  ),
                  const SizedBox(height: 12),
                  _gameTool(
                    'Gamescope',
                    'gamescope',
                    _gamescope,
                    (v) => setState(() => _gamescope = v),
                  ),
                  TextField(
                    controller: _gamescopeFps,
                    keyboardType: TextInputType.number,
                    decoration: InputDecoration(
                      labelText: context.tr("Gamescope nested refresh (FPS)"),
                      helperText: context.tr(
                        "Blank inherits; 0 omits the refresh override. Uses nested X11.",
                      ),
                    ),
                  ),
                  TextField(
                    controller: _dxvkFps,
                    keyboardType: TextInputType.number,
                    decoration: InputDecoration(
                      labelText: context.tr("DXVK FPS cap"),
                      helperText: context.tr(
                        "Blank inherits; 0 requests uncapped.",
                      ),
                    ),
                  ),
                  const SizedBox(height: 12),
                  Text(
                    context.tr(
                      "Host commands run as you, not inside a sandbox. Only choose trusted executables. Wrapper receives the original command and literal argv. Pre-hook failure aborts launch; post-hook runs after the tracked launcher exits (not necessarily all Wine descendants). Hooks time out after 60 seconds.",
                    ),
                  ),
                  _hostCommand('Launch wrapper', _wrapper),
                  _hostCommand('Pre-launch hook', _preLaunch),
                  _hostCommand('Post-launch hook', _postLaunch),
                ],
              ),
            ],
            if (widget.androidHost) ...[
              Text(context.tr('Android runtime options')),
              Text(
                context.tr(
                  'Desktop-only settings are not used here and are cleared when saving. Graphics and audio controls appear once their providers are available.',
                ),
              ),
              if (_box64Available) ...[
                const SizedBox(height: 12),
                DropdownButtonFormField<String>(
                  initialValue: _box64Mode?.wire ?? '',
                  isExpanded: true,
                  decoration: InputDecoration(
                    labelText: context.tr('Box64 translation mode'),
                  ),
                  items: [
                    DropdownMenuItem(
                      value: '',
                      child: Text(context.tr('Inherit / runner default')),
                    ),
                    for (final mode in Box64Mode.values)
                      DropdownMenuItem(
                        value: mode.wire,
                        child: Text(context.tr(mode.label)),
                      ),
                  ],
                  onChanged: (v) => setState(
                    () => _box64Mode = v == null || v.isEmpty
                        ? null
                        : Box64Mode.fromWire(v),
                  ),
                ),
                TextField(
                  controller: _box64Cpu,
                  keyboardType: TextInputType.number,
                  decoration: InputDecoration(
                    labelText: context.tr('Box64 exposed CPU count'),
                    helperText: context.tr(
                      'Blank inherits; 0 uses device count. This is not CPU affinity.',
                    ),
                  ),
                ),
                DropdownButtonFormField<String>(
                  initialValue: _box64Log?.toString() ?? '',
                  isExpanded: true,
                  decoration: InputDecoration(
                    labelText: context.tr('Box64 logging'),
                  ),
                  items: [
                    DropdownMenuItem(
                      value: '',
                      child: Text(context.tr('Inherit / runner default')),
                    ),
                    for (final entry in const {
                      '0': 'Off',
                      '1': 'Minimal',
                      '2': 'Debug',
                    }.entries)
                      DropdownMenuItem(
                        value: entry.key,
                        child: Text(context.tr(entry.value)),
                      ),
                  ],
                  onChanged: (v) => setState(
                    () => _box64Log = v == null || v.isEmpty
                        ? null
                        : int.parse(v),
                  ),
                ),
              ] else
                Text(
                  context.tr(
                    'Packaged Box64 provider is not available in this build.',
                  ),
                ),
            ],
            if (_sync != null) ...[
              const SizedBox(height: 16),
              DropdownButtonFormField<SyncPreference>(
                initialValue: _sync,
                isExpanded: true,
                decoration: InputDecoration(
                  labelText: context.tr("Prefix synchronization"),
                ),
                items: [
                  for (final sync
                      in (widget.androidHost
                          ? const [
                              SyncPreference.runnerDefault,
                              SyncPreference.server,
                            ]
                          : SyncPreference.values))
                    DropdownMenuItem(
                      value: sync,
                      child: Text(context.tr(sync.label)),
                    ),
                ],
                onChanged: (value) => setState(() => _sync = value),
              ),
              Text(
                context.tr(
                  "Runner-specific flags may be ignored by unsupported runners. NTSync also requires accessible /dev/ntsync. Windows version is configured through Winecfg.",
                ),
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
        child: Text(context.tr("Cancel")),
      ),
      FilledButton(
        onPressed: _submit,
        child: Text(context.tr("Save settings")),
      ),
    ],
  );
}
