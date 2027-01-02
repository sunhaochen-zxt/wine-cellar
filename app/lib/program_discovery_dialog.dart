// SPDX-License-Identifier: GPL-3.0-only
import 'dart:convert';

import 'package:material_ui/material_ui.dart';

import 'cellar_icons.dart';
import 'program_icons.dart';

import 'cellar_localizations.dart';

import 'core/client.dart';
import 'core/models.dart';

String skippedReason(BuildContext context, String code) => context.tr(
  switch (code) {
    'indirect_launcher' => 'Indirect launcher, not a regular program shortcut.',
    'invalid_executable' => 'Target is not a valid Windows EXE.',
    'invalid_shortcut_name' => 'Invalid shortcut name.',
    'missing_or_unsafe_target' => 'Target is missing, external or unsafe.',
    'missing_working_directory' => 'Working directory is missing or unsafe.',
    'non_executable' => 'Target is not an EXE (for example, a help document).',
    'scan_limit' => 'Shortcut exceeds the scan size limit.',
    'shortcut_changed' => 'Shortcut changed during scanning.',
    'unreadable_shortcut' => 'Shortcut is unreadable or not a regular file.',
    'unsafe_target' => 'Target path is unsafe or unreadable.',
    'unsupported_shortcut' => 'Shortcut format is unsupported or corrupt.',
    _ => 'Shortcut could not be safely imported.',
  },
);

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
        title: Text(context.tr("Add {0}?", [candidate.name])),
        content: SizedBox(
          width: 500,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              TextFormField(
                initialValue: candidate.name,
                onChanged: (value) => enteredName = value,
                decoration: InputDecoration(
                  labelText: context.tr("Saved shortcut name"),
                ),
              ),
              const SizedBox(height: 12),
              Text(
                context.tr(
                  "This saves a shortcut only. Review the executable and arguments before launching it.",
                ),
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
            child: Text(context.tr("Cancel")),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, enteredName.trim()),
            child: Text(context.tr("Save discovered shortcut")),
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
      title: Text(context.tr("Discover installed programs")),
      content: SizedBox(
        width: 680,
        height: 570,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            DropdownButtonFormField<String>(
              initialValue: _environmentId,
              isExpanded: true,
              decoration: InputDecoration(labelText: context.tr("Bottle")),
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
              decoration: InputDecoration(
                labelText: context.tr("Wine runner for new shortcuts"),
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
            Text(
              context.tr(
                "Refresh scans local Start Menu .lnk files in a stopped prefix. Nothing runs or is added automatically; missing programs never remove saved shortcuts.",
              ),
            ),
            Row(
              children: [
                OutlinedButton.icon(
                  onPressed: _busy ? null : () => _operation(() async {}),
                  icon: const CellarIcon(CellarIcons.refresh),
                  label: Text(context.tr("Refresh Start Menu")),
                ),
                const SizedBox(width: 12),
                Expanded(
                  child: CheckboxListTile(
                    contentPadding: EdgeInsets.zero,
                    title: Text(context.tr("Show ignored")),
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
                context.tr("{0} links scanned · {1} shortcuts skipped{2}", [
                  report.scannedLinks,
                  report.skippedLinks,
                  report.truncated ? ' · scan limit reached' : '',
                ]),
              ),
            if (report != null && report.skippedShortcuts.isNotEmpty)
              Align(
                alignment: Alignment.centerLeft,
                child: TextButton.icon(
                  icon: const CellarIcon(CellarIcons.infoOutline),
                  label: Text(context.tr("Show skipped shortcuts")),
                  onPressed: () => showDialog<void>(
                    context: context,
                    builder: (ctx) => AlertDialog(
                      title: Text(ctx.tr("Skipped shortcuts")),
                      content: SizedBox(
                        width: 600,
                        child: SingleChildScrollView(
                          child: Column(
                            mainAxisSize: MainAxisSize.min,
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Text(
                                ctx.tr(
                                  "Only direct local EXE shortcuts are imported. Skipped links do not mean the runner is incompatible.",
                                ),
                              ),
                              const SizedBox(height: 8),
                              for (final item in report.skippedShortcuts)
                                ListTile(
                                  contentPadding: EdgeInsets.zero,
                                  leading: const CellarIcon(
                                    CellarIcons.infoOutline,
                                  ),
                                  title: Text(item.source.split('/').last),
                                  subtitle: SelectableText(
                                    '${skippedReason(ctx, item.reason)}\n${item.source}',
                                  ),
                                ),
                              if (report.skippedLinks >
                                  report.skippedShortcuts.length)
                                Text(
                                  ctx.tr(
                                    "{0} additional skipped shortcuts omitted.",
                                    [
                                      report.skippedLinks -
                                          report.skippedShortcuts.length,
                                    ],
                                  ),
                                ),
                            ],
                          ),
                        ),
                      ),
                      actions: [
                        TextButton(
                          onPressed: () => Navigator.pop(ctx),
                          child: Text(ctx.tr("Close")),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            const Divider(),
            Expanded(
              child: report == null
                  ? Center(
                      child: Text(
                        context.tr("Choose Refresh Start Menu to scan."),
                      ),
                    )
                  : report.candidates
                        .where((p) => _showIgnored || !p.ignored)
                        .isEmpty
                  ? Center(
                      child: Text(
                        context.tr("No visible installed programs found."),
                      ),
                    )
                  : ListView(
                      children: [
                        for (final candidate in report.candidates.where(
                          (p) => _showIgnored || !p.ignored,
                        ))
                          ListTile(
                            leading: ProgramIcon(
                              executable: candidate.executable,
                              iconPath: candidate.iconPath,
                              iconIndex: candidate.iconIndex,
                            ),
                            title: Text(candidate.name),
                            subtitle: SelectableText(
                              context.tr("{0}\n{1}\nArgs: {2}{3}{4}{5}", [
                                candidate.source,
                                candidate.executable,
                                candidate.arguments.isEmpty
                                    ? "(none)"
                                    : jsonEncode(candidate.arguments),
                                candidate.workingDirectory == null
                                    ? ""
                                    : "\nDirectory: ${candidate.workingDirectory}",
                                candidate.iconPath == null
                                    ? ""
                                    : "\nIcon: ${candidate.iconPath} (#${candidate.iconIndex})",
                                candidate.ignored ? "\nIgnored" : "",
                              ]),
                            ),
                            trailing: Wrap(
                              spacing: 4,
                              children: [
                                if (candidate.savedApplicationId != null)
                                  Text(context.tr("Saved"))
                                else if (!candidate.ignored)
                                  FilledButton.tonal(
                                    onPressed: _busy || _runtime == null
                                        ? null
                                        : () => _add(candidate),
                                    child: Text(context.tr("Add")),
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
                                    candidate.ignored
                                        ? context.tr("Unignore")
                                        : context.tr("Ignore"),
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
          child: Text(context.tr("Close")),
        ),
      ],
    );
  }
}
