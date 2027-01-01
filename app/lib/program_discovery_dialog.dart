// SPDX-License-Identifier: GPL-3.0-only
import 'dart:convert';

import 'package:material_ui/material_ui.dart';

import 'core/client.dart';
import 'core/models.dart';

class ProgramDiscoveryDialog extends StatefulWidget {
  const ProgramDiscoveryDialog({
    super.key,
    required this.client,
    required this.environments,
    required this.runtimes,
  });
  final CellarClient client;
  final List<CellarEnvironment> environments;
  final List<RuntimeInfo> runtimes;
  @override
  State<ProgramDiscoveryDialog> createState() => _ProgramDiscoveryDialogState();
}

class _ProgramDiscoveryDialogState extends State<ProgramDiscoveryDialog> {
  late String _environmentId = widget.environments.first.id;
  String? _runtimeId;
  ProgramDiscovery? _report;
  String? _error;
  bool _busy = false, _showIgnored = false;
  CellarEnvironment get _environment =>
      widget.environments.firstWhere((e) => e.id == _environmentId);
  List<RuntimeInfo> get _runtimes => widget.runtimes
      .where(
        (r) =>
            _environment.managedRuntimeId == null ||
            r.id == _environment.managedRuntimeId,
      )
      .toList();
  String? get _runtime => _runtimes.any((r) => r.id == _runtimeId)
      ? _runtimeId
      : (_runtimes
                    .where((r) => r.id == _environment.preferredRuntimeId)
                    .firstOrNull ??
                _runtimes.firstOrNull)
            ?.id;

  Future<void> _operation(Future<void> Function() fn) async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await fn();
      final result = await widget.client.discoverPrograms(_environmentId);
      if (mounted) setState(() => _report = result);
    } catch (e) {
      if (mounted) setState(() => _error = e.toString());
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _add(ProgramCandidate candidate) async {
    final runtime = _runtime;
    if (runtime == null) return;
    var enteredName = candidate.name;
    final name = await showDialog<String>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text('Add ${candidate.name}?'),
        content: SizedBox(
          width: 500,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              TextFormField(
                initialValue: candidate.name,
                onChanged: (value) => enteredName = value,
                decoration: const InputDecoration(
                  labelText: 'Saved shortcut name',
                ),
              ),
              const SizedBox(height: 12),
              const Text(
                'This saves a shortcut only. Review the executable and arguments before launching it.',
              ),
              SelectableText(candidate.executable),
              if (candidate.arguments.isNotEmpty)
                SelectableText(jsonEncode(candidate.arguments)),
            ],
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, enteredName.trim()),
            child: const Text('Save discovered shortcut'),
          ),
        ],
      ),
    );
    if (name == null || name.isEmpty || !mounted) return;
    await _operation(() async {
      await widget.client.addDiscoveredProgram(
        _environmentId,
        candidate,
        name,
        runtime,
      );
    });
  }

  @override
  Widget build(BuildContext context) {
    final report = _report;
    return AlertDialog(
      title: const Text('Discover installed programs'),
      content: SizedBox(
        width: 680,
        height: 570,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            DropdownButtonFormField<String>(
              initialValue: _environmentId,
              isExpanded: true,
              decoration: const InputDecoration(labelText: 'Environment'),
              items: widget.environments
                  .map(
                    (e) => DropdownMenuItem(value: e.id, child: Text(e.name)),
                  )
                  .toList(),
              onChanged: _busy
                  ? null
                  : (value) {
                      if (value != null) {
                        setState(() {
                          _environmentId = value;
                          _runtimeId = null;
                          _report = null;
                          _error = null;
                        });
                      }
                    },
            ),
            const SizedBox(height: 12),
            DropdownButtonFormField<String>(
              key: ValueKey(_environmentId),
              initialValue: _runtime,
              isExpanded: true,
              decoration: const InputDecoration(
                labelText: 'Wine runner for new shortcuts',
              ),
              items: _runtimes
                  .map(
                    (r) => DropdownMenuItem(value: r.id, child: Text(r.name)),
                  )
                  .toList(),
              onChanged: _busy
                  ? null
                  : (value) => setState(() => _runtimeId = value),
            ),
            const SizedBox(height: 8),
            const Text(
              'Refresh scans local Start Menu .lnk files in a stopped prefix. Nothing runs or is added automatically; missing programs never remove saved shortcuts.',
            ),
            Row(
              children: [
                OutlinedButton.icon(
                  onPressed: _busy ? null : () => _operation(() async {}),
                  icon: const Icon(Icons.refresh),
                  label: const Text('Refresh Start Menu'),
                ),
                const SizedBox(width: 12),
                Expanded(
                  child: CheckboxListTile(
                    contentPadding: EdgeInsets.zero,
                    title: const Text('Show ignored'),
                    value: _showIgnored,
                    onChanged: (value) =>
                        setState(() => _showIgnored = value ?? false),
                  ),
                ),
              ],
            ),
            if (_busy) const LinearProgressIndicator(),
            if (_error != null)
              Text(
                _error!,
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
            if (report != null)
              Text(
                '${report.scannedLinks} links scanned · ${report.skippedLinks} unsupported or missing${report.truncated ? ' · scan limit reached' : ''}',
              ),
            const Divider(),
            Expanded(
              child: report == null
                  ? const Center(
                      child: Text('Choose Refresh Start Menu to scan.'),
                    )
                  : report.candidates
                        .where((p) => _showIgnored || !p.ignored)
                        .isEmpty
                  ? const Center(
                      child: Text('No visible installed programs found.'),
                    )
                  : ListView(
                      children: [
                        for (final candidate in report.candidates.where(
                          (p) => _showIgnored || !p.ignored,
                        ))
                          ListTile(
                            leading: const Icon(Icons.apps_outlined),
                            title: Text(candidate.name),
                            subtitle: SelectableText(
                              '${candidate.source}\n${candidate.executable}\nArgs: ${candidate.arguments.isEmpty ? "(none)" : jsonEncode(candidate.arguments)}'
                              '${candidate.workingDirectory == null ? "" : "\nDirectory: ${candidate.workingDirectory}"}'
                              '${candidate.iconPath == null ? "" : "\nIcon: ${candidate.iconPath} (#${candidate.iconIndex})"}'
                              '${candidate.ignored ? "\nIgnored" : ""}',
                            ),
                            trailing: Wrap(
                              spacing: 4,
                              children: [
                                if (candidate.savedApplicationId != null)
                                  const Text('Saved')
                                else if (!candidate.ignored)
                                  FilledButton.tonal(
                                    onPressed: _busy || _runtime == null
                                        ? null
                                        : () => _add(candidate),
                                    child: const Text('Add'),
                                  ),
                                TextButton(
                                  onPressed: _busy
                                      ? null
                                      : () => _operation(
                                          () => widget.client
                                              .ignoreDiscoveredProgram(
                                                _environmentId,
                                                candidate.id,
                                                !candidate.ignored,
                                              ),
                                        ),
                                  child: Text(
                                    candidate.ignored ? 'Unignore' : 'Ignore',
                                  ),
                                ),
                              ],
                            ),
                          ),
                      ],
                    ),
            ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: _busy ? null : () => Navigator.pop(context),
          child: const Text('Close'),
        ),
      ],
    );
  }
}
