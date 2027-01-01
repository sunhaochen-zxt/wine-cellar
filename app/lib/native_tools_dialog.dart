// SPDX-License-Identifier: GPL-3.0-only
import 'package:material_ui/material_ui.dart';

import 'cellar_localizations.dart';

import 'core/models.dart';

/// Explicit entry points to Wine's tools; settings remain native Wine UI and
/// the tool executes in the selected environment through the session manager.
class NativeToolsDialog extends StatefulWidget {
  const NativeToolsDialog(
    this.environment,
    this.runtimes, {
    super.key,
    this.initialMsiPath,
  });
  final String? initialMsiPath;
  final CellarEnvironment environment;
  final List<RuntimeInfo> runtimes;

  @override
  State<NativeToolsDialog> createState() => _NativeToolsDialogState();
}

class _NativeToolsDialogState extends State<NativeToolsDialog> {
  final _form = GlobalKey<FormState>();
  late final _msi = TextEditingController(text: widget.initialMsiPath);
  final _width = TextEditingController(text: '1280');
  final _height = TextEditingController(text: '720');
  final _debug = TextEditingController();
  late String _runtime = widget.runtimes.first.id;
  late NativeToolKind _tool = widget.initialMsiPath == null
      ? NativeToolKind.winecfg
      : NativeToolKind.msiInstall;
  String _version = "win10";
  DisplayPreference _display = DisplayPreference.auto;

  @override
  void dispose() {
    _msi.dispose();
    _width.dispose();
    _height.dispose();
    _debug.dispose();
    super.dispose();
  }

  String? _dimension(String? text, int min, int max) {
    final value = int.tryParse(text ?? '');
    return value != null && value >= min && value <= max
        ? null
        : context.tr('Enter {0}–{1}', [min, max]);
  }

  void _launch() {
    if (!_form.currentState!.validate()) return;
    Navigator.pop(
      context,
      NativeToolRequest(
        environmentId: widget.environment.id,
        runtimeId: _runtime,
        display: _display,
        wineDebug: _debug.text.isEmpty ? null : _debug.text,
        kind: _tool,
        msiPath: _tool == NativeToolKind.msiInstall ? _msi.text : null,
        windowsVersion: _tool == NativeToolKind.windowsVersion
            ? _version
            : null,
        width: _tool == NativeToolKind.virtualDesktop
            ? int.parse(_width.text)
            : null,
        height: _tool == NativeToolKind.virtualDesktop
            ? int.parse(_height.text)
            : null,
      ),
    );
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: Text(context.tr("Wine tools · {0}", [widget.environment.name])),
    content: SizedBox(
      width: 460,
      child: SingleChildScrollView(
        child: Form(
          key: _form,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              DropdownButtonFormField<String>(
                initialValue: _runtime,
                decoration: InputDecoration(
                  labelText: context.tr("Wine runtime"),
                ),
                items: [
                  for (final runtime in widget.runtimes)
                    DropdownMenuItem(
                      value: runtime.id,
                      child: Text(runtime.name),
                    ),
                ],
                onChanged: (value) {
                  if (value != null) setState(() => _runtime = value);
                },
              ),
              const SizedBox(height: 16),
              DropdownButtonFormField<NativeToolKind>(
                initialValue: _tool,
                decoration: InputDecoration(
                  labelText: context.tr("Native tool"),
                ),
                items: [
                  for (final tool in NativeToolKind.values)
                    DropdownMenuItem(
                      value: tool,
                      child: Text(context.tr(tool.label)),
                    ),
                ],
                onChanged: (value) {
                  if (value != null) setState(() => _tool = value);
                },
              ),
              Padding(
                padding: const EdgeInsets.only(top: 8),
                child: Text(context.tr(_tool.description)),
              ),
              if (_tool == NativeToolKind.windowsVersion) ...[
                const SizedBox(height: 16),
                DropdownButtonFormField<String>(
                  initialValue: _version,
                  decoration: InputDecoration(
                    labelText: context.tr("Windows version"),
                  ),
                  items: [
                    for (final item in const {
                      'win11': 'Windows 11',
                      'win10': 'Windows 10',
                      'win81': 'Windows 8.1',
                      'win8': 'Windows 8',
                      'win7': 'Windows 7',
                      'vista': 'Windows Vista',
                      'winxp': 'Windows XP',
                    }.entries)
                      DropdownMenuItem(
                        value: item.key,
                        child: Text(item.value),
                      ),
                  ],
                  onChanged: (v) {
                    if (v != null) setState(() => _version = v);
                  },
                ),
              ],
              if (_tool == NativeToolKind.msiInstall) ...[
                const SizedBox(height: 16),
                TextFormField(
                  controller: _msi,
                  decoration: InputDecoration(
                    labelText: context.tr("Absolute MSI path"),
                  ),
                  validator: (value) =>
                      value != null &&
                          value.startsWith('/') &&
                          value.toLowerCase().endsWith('.msi')
                      ? null
                      : context.tr('Enter an absolute .msi path'),
                ),
              ],
              if (_tool == NativeToolKind.virtualDesktop) ...[
                const SizedBox(height: 16),
                Row(
                  children: [
                    Expanded(
                      child: TextFormField(
                        controller: _width,
                        keyboardType: TextInputType.number,
                        decoration: InputDecoration(
                          labelText: context.tr("Width"),
                        ),
                        validator: (value) => _dimension(value, 320, 7680),
                      ),
                    ),
                    const SizedBox(width: 16),
                    Expanded(
                      child: TextFormField(
                        controller: _height,
                        keyboardType: TextInputType.number,
                        decoration: InputDecoration(
                          labelText: context.tr("Height"),
                        ),
                        validator: (value) => _dimension(value, 200, 4320),
                      ),
                    ),
                  ],
                ),
              ],
              const SizedBox(height: 16),
              DropdownButtonFormField<DisplayPreference>(
                initialValue: _display,
                decoration: InputDecoration(
                  labelText: context.tr("Display backend"),
                ),
                items: [
                  DropdownMenuItem(
                    value: DisplayPreference.auto,
                    child: Text(context.tr("Auto · prefer Wayland")),
                  ),
                  DropdownMenuItem(
                    value: DisplayPreference.wayland,
                    child: Text(context.tr("Native Wayland")),
                  ),
                  DropdownMenuItem(
                    value: DisplayPreference.x11,
                    child: Text(context.tr("X11 compatibility")),
                  ),
                ],
                onChanged: (value) {
                  if (value != null) setState(() => _display = value);
                },
              ),
              const SizedBox(height: 16),
              TextFormField(
                controller: _debug,
                decoration: InputDecoration(
                  labelText: context.tr("WINEDEBUG (optional)"),
                ),
              ),
            ],
          ),
        ),
      ),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: Text(context.tr("Cancel")),
      ),
      FilledButton(onPressed: _launch, child: Text(context.tr("Open tool"))),
    ],
  );
}
