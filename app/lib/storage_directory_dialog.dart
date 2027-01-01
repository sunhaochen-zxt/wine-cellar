// SPDX-License-Identifier: GPL-3.0-only
import 'package:material_ui/material_ui.dart';

import 'cellar_localizations.dart';

import 'core/desktop_client.dart';

class StorageDirectoryDialog extends StatefulWidget {
  const StorageDirectoryDialog({required this.client, super.key});
  final StorageDirectoryClient client;
  @override
  State<StorageDirectoryDialog> createState() => _StorageDirectoryDialogState();
}

class _StorageDirectoryDialogState extends State<StorageDirectoryDialog> {
  final _path = TextEditingController();
  String? _current, _error, _opened;
  bool _busy = false;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final current = await widget.client.currentStorageDirectory();
      if (mounted) setState(() => _current = current);
    } catch (error) {
      if (mounted) setState(() => _error = error.toString());
    }
  }

  Future<void> _open() async {
    final selected = _path.text;
    if (!selected.startsWith('/')) {
      setState(() => _error = context.tr('Enter an absolute local directory.'));
      return;
    }
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final path = await widget.client.openStorageDirectory(selected);
      if (mounted) setState(() => _opened = path);
    } catch (error) {
      if (mounted) setState(() => _error = error.toString());
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  void dispose() {
    _path.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: Text(context.tr("Storage directories")),
    content: SizedBox(
      width: 480,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(context.tr("Current library: {0}", [_current ?? "Loading…"])),
          const SizedBox(height: 12),
          Text(
            context.tr(
              "Open a separate manager window using an empty folder or an existing Wine Cellar library. Your current Bottles, components, shortcuts, and sessions remain in this library; no files are moved.",
            ),
          ),
          const SizedBox(height: 12),
          TextField(
            controller: _path,
            enabled: !_busy,
            decoration: InputDecoration(
              labelText: context.tr("Other storage directory (absolute path)"),
            ),
          ),
          if (_error != null)
            Text(
              _error!,
              style: TextStyle(color: Theme.of(context).colorScheme.error),
            ),
          if (_opened != null)
            Text(context.tr("Opened separate library: {0}", [_opened])),
        ],
      ),
    ),
    actions: [
      TextButton(
        onPressed: _busy ? null : () => Navigator.pop(context),
        child: Text(context.tr("Close")),
      ),
      FilledButton(
        onPressed: _busy || _current == null ? null : _open,
        child: Text(context.tr("Open separate library")),
      ),
    ],
  );
}
