// SPDX-License-Identifier: GPL-3.0-only
import 'dart:async';

import 'package:material_ui/material_ui.dart';

import 'cellar_localizations.dart';

import 'core/client.dart';
import 'core/models.dart';

String _bytes(int bytes) {
  const mib = 1024 * 1024;
  const gib = 1024 * mib;
  if (bytes >= gib) return '${(bytes / gib).toStringAsFixed(2)} GiB';
  if (bytes >= mib) return '${(bytes / mib).toStringAsFixed(2)} MiB';
  if (bytes >= 1024) return '${(bytes / 1024).toStringAsFixed(1)} KiB';
  return '$bytes B';
}

/// Sizes are measured only on explicit refresh, not every catalog poll.
class ComponentStorageDialog extends StatefulWidget {
  const ComponentStorageDialog(this.client, {super.key});
  final CellarClient client;

  @override
  State<ComponentStorageDialog> createState() => _ComponentStorageDialogState();
}

class _ComponentStorageDialogState extends State<ComponentStorageDialog> {
  List<ComponentStorageEntry> _entries = [];
  bool _busy = true;
  String? _message;

  @override
  void initState() {
    super.initState();
    unawaited(_refresh());
  }

  Future<void> _refresh({String? message}) async {
    if (!mounted) return;
    setState(() {
      _busy = true;
      _message = message;
    });
    try {
      final entries = await widget.client.listComponentStorage();
      if (mounted) setState(() => _entries = entries);
    } catch (error) {
      if (mounted) setState(() => _message = error.toString());
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _remove(ComponentStorageEntry entry) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(context.tr("Remove {0}?", [entry.name])),
        content: Text(
          context.tr(
            "Remove the installed {0} version ({1}/{2}/{3}, {4} allocated). The catalog entry, existing installer/archive, Wine prefixes and snapshots will remain. You can reinstall this version later.",
            [
              entry.key.version,
              entry.key.os,
              entry.key.arch,
              entry.key.abi,
              _bytes(entry.size.allocatedBytes),
            ],
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(context.tr("Cancel")),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(context.tr("Remove version")),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted) return;
    setState(() {
      _busy = true;
      _message = null;
    });
    try {
      final removed = await widget.client.removeComponent(entry.key);
      if (!mounted) return;
      await _refresh(
        message:
            removed.cleanupWarning ??
            'Removed ${entry.name}. Catalog retained; reinstall any time.',
      );
    } catch (error) {
      if (mounted) {
        setState(() {
          _message = error.toString();
          _busy = false;
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: Text(context.tr("Installed component storage")),
    content: SizedBox(
      width: 620,
      child: SingleChildScrollView(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(
              context.tr("Allocated: {0}", [
                _bytes(
                  _entries.fold(0, (sum, e) => sum + e.size.allocatedBytes),
                ),
              ]),
              style: Theme.of(context).textTheme.titleMedium,
            ),
            Text(
              context.tr(
                "Measured version directories include payload and metadata, without following symlinks. Allocated blocks can differ from eventual freed space because of shared files or filesystem behavior. Referenced components and active Bottle operations cannot be removed.",
              ),
            ),
            if (_busy) const LinearProgressIndicator(),
            if (_message != null)
              Padding(
                padding: const EdgeInsets.symmetric(vertical: 12),
                child: SelectableText(_message!),
              ),
            if (_entries.isEmpty && !_busy)
              Padding(
                padding: EdgeInsets.only(top: 12),
                child: Text(context.tr("No installed component versions.")),
              ),
            for (final entry in _entries)
              ListTile(
                title: Text(entry.name),
                subtitle: Text(
                  context.tr("{0} · {1}/{2}/{3}\n{4} allocated · {5} logical", [
                    entry.key.version,
                    entry.key.os,
                    entry.key.arch,
                    entry.key.abi,
                    _bytes(entry.size.allocatedBytes),
                    _bytes(entry.size.logicalBytes),
                  ]),
                ),
                trailing: TextButton(
                  onPressed: _busy ? null : () => _remove(entry),
                  child: Text(context.tr("Remove")),
                ),
              ),
          ],
        ),
      ),
    ),
    actions: [
      TextButton(
        onPressed: _busy ? null : () => _refresh(),
        child: Text(context.tr("Refresh sizes")),
      ),
      TextButton(
        onPressed: _busy ? null : () => Navigator.pop(context),
        child: Text(context.tr("Close")),
      ),
    ],
  );
}
