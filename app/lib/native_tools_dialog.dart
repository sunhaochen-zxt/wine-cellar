// SPDX-License-Identifier: GPL-3.0-only
import 'package:material_ui/material_ui.dart';

import 'core/models.dart';

/// Explicit entry points to Wine's tools; settings remain native Wine UI and
/// the tool executes in the selected environment through the session manager.
class NativeToolsDialog extends StatefulWidget {
  const NativeToolsDialog(this.environment, this.runtimes, {super.key});
  final CellarEnvironment environment;
  final List<RuntimeInfo> runtimes;

  @override
  State<NativeToolsDialog> createState() => _NativeToolsDialogState();
}

class _NativeToolsDialogState extends State<NativeToolsDialog> {
  final _form = GlobalKey<FormState>();
  final _msi = TextEditingController();
  final _width = TextEditingController(text: '1280');
  final _height = TextEditingController(text: '720');
  final _debug = TextEditingController();
  late String _runtime = widget.runtimes.first.id;
  NativeToolKind _tool = NativeToolKind.winecfg;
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
        : 'Enter $min–$max';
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
    title: Text('Wine tools · ${widget.environment.name}'),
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
                decoration: const InputDecoration(labelText: 'Wine runtime'),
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
                decoration: const InputDecoration(labelText: 'Native tool'),
                items: [
                  for (final tool in NativeToolKind.values)
                    DropdownMenuItem(value: tool, child: Text(tool.label)),
                ],
                onChanged: (value) {
                  if (value != null) setState(() => _tool = value);
                },
              ),
              Padding(
                padding: const EdgeInsets.only(top: 8),
                child: Text(_tool.description),
              ),
              if (_tool == NativeToolKind.msiInstall) ...[
                const SizedBox(height: 16),
                TextFormField(
                  controller: _msi,
                  decoration: const InputDecoration(
                    labelText: 'Absolute MSI path',
                  ),
                  validator: (value) =>
                      value != null &&
                          value.startsWith('/') &&
                          value.toLowerCase().endsWith('.msi')
                      ? null
                      : 'Enter an absolute .msi path',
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
                        decoration: const InputDecoration(labelText: 'Width'),
                        validator: (value) => _dimension(value, 320, 7680),
                      ),
                    ),
                    const SizedBox(width: 16),
                    Expanded(
                      child: TextFormField(
                        controller: _height,
                        keyboardType: TextInputType.number,
                        decoration: const InputDecoration(labelText: 'Height'),
                        validator: (value) => _dimension(value, 200, 4320),
                      ),
                    ),
                  ],
                ),
              ],
              const SizedBox(height: 16),
              DropdownButtonFormField<DisplayPreference>(
                initialValue: _display,
                decoration: const InputDecoration(labelText: 'Display backend'),
                items: const [
                  DropdownMenuItem(
                    value: DisplayPreference.auto,
                    child: Text('Auto · prefer Wayland'),
                  ),
                  DropdownMenuItem(
                    value: DisplayPreference.wayland,
                    child: Text('Native Wayland'),
                  ),
                  DropdownMenuItem(
                    value: DisplayPreference.x11,
                    child: Text('X11 compatibility'),
                  ),
                ],
                onChanged: (value) {
                  if (value != null) setState(() => _display = value);
                },
              ),
              const SizedBox(height: 16),
              TextFormField(
                controller: _debug,
                decoration: const InputDecoration(
                  labelText: 'WINEDEBUG (optional)',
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
        child: const Text('Cancel'),
      ),
      FilledButton(onPressed: _launch, child: const Text('Open tool')),
    ],
  );
}
