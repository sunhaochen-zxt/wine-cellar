// SPDX-License-Identifier: GPL-3.0-only
import 'package:material_ui/material_ui.dart';

import 'cellar_localizations.dart';

import 'core/client.dart';
import 'core/models.dart';

class PrefixConfigDialog extends StatefulWidget {
  const PrefixConfigDialog(
    this.client,
    this.environment,
    this.runtimes, {
    super.key,
  });
  final CellarClient client;
  final CellarEnvironment environment;
  final List<RuntimeInfo> runtimes;

  @override
  State<PrefixConfigDialog> createState() => _PrefixConfigDialogState();
}

class _PrefixConfigDialogState extends State<PrefixConfigDialog> {
  late String _runtime = widget.runtimes.first.id;
  String _letter = 'D';
  final _drive = TextEditingController(), _font = TextEditingController();
  PrefixConfiguration? _config;
  String? _error;
  bool _busy = false;

  @override
  void initState() {
    super.initState();
    _apply(const PrefixConfigOperation.inspect());
  }

  @override
  void dispose() {
    _drive.dispose();
    _font.dispose();
    super.dispose();
  }

  Future<void> _apply(PrefixConfigOperation operation) async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final result = await widget.client.configurePrefix(
        widget.environment.id,
        _runtime,
        operation,
      );
      if (mounted) setState(() => _config = result);
    } catch (e) {
      if (mounted) setState(() => _error = e.toString());
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _removeFont(String name) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: Text(context.tr("Remove imported font?")),
        content: Text(
          context.tr(
            "Only the imported prefix copy will be removed; the original font file is not touched.",
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(ctx, false),
            child: Text(context.tr("Cancel")),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(ctx, true),
            child: Text(context.tr("Remove")),
          ),
        ],
      ),
    );
    if (confirmed == true && mounted) {
      await _apply(PrefixConfigOperation.removeFont(name));
    }
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: Text(
      context.tr("Prefix configuration · {0}", [widget.environment.name]),
    ),
    content: SizedBox(
      width: 540,
      child: SingleChildScrollView(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(
              context.tr(
                "Use the runner which initialized this Bottle. Stop Wine first. Drive mappings grant Windows programs access to the selected host folder. Only links and explicitly imported font copies are changed; no automatic backup.",
              ),
            ),
            const SizedBox(height: 12),
            DropdownButtonFormField<String>(
              initialValue: _runtime,
              decoration: InputDecoration(labelText: context.tr("Wine runner")),
              items: [
                for (final r in widget.runtimes)
                  DropdownMenuItem(value: r.id, child: Text(r.name)),
              ],
              onChanged: _busy
                  ? null
                  : (v) {
                      if (v != null) {
                        setState(() {
                          _runtime = v;
                          _config = null;
                        });
                        _apply(const PrefixConfigOperation.inspect());
                      }
                    },
            ),
            if (_busy) const LinearProgressIndicator(),
            if (_error != null)
              Text(
                _error!,
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
            if (_config != null) ...[
              const SizedBox(height: 14),
              Text(
                context.tr("Drive mappings"),
                style: Theme.of(context).textTheme.titleMedium,
              ),
              for (final d in _config!.drives)
                ListTile(
                  contentPadding: EdgeInsets.zero,
                  title: Text('${d.letter}:'),
                  subtitle: Text(d.target),
                  trailing: d.editable
                      ? TextButton(
                          onPressed: _busy
                              ? null
                              : () => _apply(
                                  PrefixConfigOperation.removeDrive(d.letter),
                                ),
                          child: Text(context.tr("Unmap")),
                        )
                      : Text(context.tr("Read only")),
                ),
              Row(
                children: [
                  SizedBox(
                    width: 78,
                    child: DropdownButtonFormField<String>(
                      initialValue: _letter,
                      items: [
                        for (int i = 68; i <= 89; i++)
                          DropdownMenuItem(
                            value: String.fromCharCode(i),
                            child: Text('${String.fromCharCode(i)}:'),
                          ),
                      ],
                      onChanged: _busy
                          ? null
                          : (v) {
                              if (v != null) setState(() => _letter = v);
                            },
                    ),
                  ),
                  const SizedBox(width: 8),
                  Expanded(
                    child: TextField(
                      controller: _drive,
                      decoration: InputDecoration(
                        labelText: context.tr("Absolute host directory"),
                      ),
                    ),
                  ),
                ],
              ),
              const SizedBox(height: 8),
              FilledButton.tonal(
                onPressed: _busy
                    ? null
                    : () => _apply(
                        PrefixConfigOperation.addDrive(
                          _letter,
                          _drive.text.trim(),
                        ),
                      ),
                child: Text(context.tr("Map drive")),
              ),
              const SizedBox(height: 16),
              Text(
                context.tr("Local fonts"),
                style: Theme.of(context).textTheme.titleMedium,
              ),
              Text(
                context.tr(
                  "Import trusted .ttf, .otf or .ttc files into this prefix. Wine may enumerate them at the next start; individual application support is not guaranteed.",
                ),
              ),
              for (final name in _config!.fonts)
                ListTile(
                  contentPadding: EdgeInsets.zero,
                  title: Text(
                    name.replaceFirst(
                      RegExp(r'^cellar-font-[0-9a-f]{64}-'),
                      '',
                    ),
                  ),
                  trailing: TextButton(
                    onPressed: _busy ? null : () => _removeFont(name),
                    child: Text(context.tr("Remove font")),
                  ),
                ),
              TextField(
                controller: _font,
                decoration: InputDecoration(
                  labelText: context.tr("Absolute local font file"),
                ),
              ),
              const SizedBox(height: 8),
              FilledButton.tonal(
                onPressed: _busy
                    ? null
                    : () => _apply(
                        PrefixConfigOperation.installFont(_font.text.trim()),
                      ),
                child: Text(context.tr("Install font")),
              ),
            ],
          ],
        ),
      ),
    ),
    actions: [
      TextButton(
        onPressed: _busy
            ? null
            : () => _apply(const PrefixConfigOperation.inspect()),
        child: Text(context.tr("Refresh")),
      ),
      TextButton(
        onPressed: _busy ? null : () => Navigator.pop(context),
        child: Text(context.tr("Close")),
      ),
    ],
  );
}
