// SPDX-License-Identifier: GPL-3.0-only
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'cellar_icons.dart';
import 'cellar_localizations.dart';
import 'core/models.dart';

/// A log observation, not a conclusion about whether a program failed.
class DiagnosticMessage {
  DiagnosticMessage(this.source, this.severity, this.text);
  final String source, severity, text;
  int count = 1;
}

/// Runtime output arrives in arbitrary byte chunks. Reassemble each stream
/// separately before interpreting line-oriented diagnostics. The original
/// retained entries are never altered by this presentation-only summary.
List<DiagnosticMessage> summarizeLogs(
  SessionLogs logs, {
  bool lineRecords = false,
}) {
  final streams = <(String, String), StringBuffer>{};
  final groups = <(String, String, String), DiagnosticMessage>{};
  final ansi = RegExp(r'\x1b\[[0-9;]*m');
  final wine = RegExp(
    r'^(?:(?:[0-9a-fA-F]{4,8}):)+(?:(err|warn|fixme|trace):)(.*)$',
  );
  for (final entry in logs.entries) {
    final key = (entry.source, entry.stream);
    streams.putIfAbsent(key, StringBuffer.new).write(entry.text);
    // Manager-generated messages are individual records, not pipe chunks.
    if (lineRecords || entry.stream == 'core') streams[key]!.write('\n');
  }
  for (final stream in streams.entries) {
    // Regular stdout, including strings containing "error", is not a
    // diagnostic unless explicitly marked by the runtime/manager.
    if (stream.key.$2 == 'stdout' ||
        stream.key.$2 == 'retained-stdout' ||
        stream.key.$2 == 'status' ||
        stream.key.$2 == 'retained-status') {
      continue;
    }
    for (final raw in stream.value.toString().split('\n')) {
      var line = raw.replaceAll(ansi, '').trim();
      if (line.isEmpty) continue;
      final match = wine.firstMatch(line);
      String? severity;
      if (match != null) {
        if (match[1] == 'err') severity = 'Error';
        if (match[1] == 'warn') severity = 'Warning';
        line = match[2]!.trim();
      } else if (RegExp(
            r'^(?:\[BOX64\]\s*)?(?:error|fatal|panic)(?:\s|:)',
            caseSensitive: false,
          ).hasMatch(line) ||
          RegExp(
            r'^wine: (?:could not|failed to|unhandled)',
            caseSensitive: false,
          ).hasMatch(line) ||
          RegExp(
            r'^(?:Log read error:|Persistent (?:log|session record) write failed)',
            caseSensitive: false,
          ).hasMatch(line)) {
        severity = 'Error';
      } else if (RegExp(
        r'^(?:\[BOX64\]\s*)?warning(?:[:,\s])',
        caseSensitive: false,
      ).hasMatch(line)) {
        severity = 'Warning';
      }
      if (severity == null) continue;
      final key = (stream.key.$1, severity, line);
      final existing = groups[key];
      if (existing == null) {
        groups[key] = DiagnosticMessage(stream.key.$1, severity, line);
      } else {
        existing.count++;
      }
    }
  }
  // Important observations before warnings; newest distinct observations
  // first within each severity. Retained raw output stays chronological.
  return [
    ...groups.values.toList().reversed.where((m) => m.severity == 'Error'),
    ...groups.values.toList().reversed.where((m) => m.severity == 'Warning'),
  ];
}

/// User-initiated support export. The report contains local paths and log
/// contents; it is copied locally, never uploaded or sent automatically.
String diagnosticReport(
  CellarSession session,
  SessionLogs logs, {
  String? runnerName,
  String? bottleName,
  String? platform,
}) => [
  'Wine Cellar diagnostic report',
  'Engine: Wine',
  if (platform != null) 'Platform: $platform',
  'Bottle: ${bottleName ?? session.environmentId}',
  'Runner: ${runnerName ?? session.runtimeId}',
  'Executable: ${session.executable}',
  'State: ${session.state.name}',
  'Exit code: ${session.exitCode ?? "not recorded"}',
  if (session.errorCode != null) 'Error code: ${session.errorCode}',
  if (session.error != null) 'Error: ${session.error}',
  if (logs.droppedBefore > 0)
    'Earlier log entries discarded (through sequence ${logs.droppedBefore}).',
  '',
  'Retained raw output:',
  for (final entry in logs.entries)
    '[${entry.source}/${entry.stream}] ${entry.text}',
].join('\n');

String conciseDiagnostic(String value, {int limit = 180}) {
  final first = value
      .split(RegExp(r'[\r\n]+'))
      .map((s) => s.trim())
      .firstWhere((s) => s.isNotEmpty, orElse: () => '');
  final points = first.runes.toList();
  return points.length > limit
      ? '${String.fromCharCodes(points.take(limit))}…'
      : first;
}

String errorHeading(BuildContext context, String? code) =>
    context.tr(switch (code) {
      'prefix_init_failed' ||
      'prefix_wait_failed' ||
      'android_prefix_invalid' => 'Bottle initialization failed',
      'runner_update_failed' => 'Runner update failed',
      'runtime_not_found' ||
      'runtime_incomplete' ||
      'runner_incompatible' ||
      'android_runner_invalid' ||
      'runner_download' => 'Wine runner is unavailable or incompatible',
      'display_unavailable' => 'Display backend unavailable',
      'invalid_executable' => 'Invalid Windows executable',
      'supervisor_interrupted' ||
      'recovery_required' => 'Previous session needs verification',
      'spawn_failed' || 'launch_failed' => 'Program launch failed',
      'session_wait_failed' ||
      'server_wait_failed' ||
      'stop_failed' => 'Wine session did not finish cleanly',
      'session_timeout' => 'Session stage timed out',
      'host_hook_failed' || 'host_hook_timeout' => 'Launch hook failed',
      _ => 'Operation failed',
    });

Future<void> showErrorDetails(
  BuildContext context,
  String message, {
  String? code,
}) => showDialog<void>(
  context: context,
  builder: (ctx) => AlertDialog(
    title: Text(ctx.tr('Error details')),
    content: SizedBox(
      width: 600,
      child: SingleChildScrollView(
        child: SelectableText(
          code == null ? message : '[$code]\n$message',
          style: const TextStyle(fontFamily: 'monospace', fontSize: 12),
        ),
      ),
    ),
    actions: [
      TextButton(
        onPressed: () => Clipboard.setData(
          ClipboardData(text: code == null ? message : '[$code]\n$message'),
        ),
        child: Text(ctx.tr('Copy')),
      ),
      TextButton(
        onPressed: () => Navigator.pop(ctx),
        child: Text(ctx.tr('Close')),
      ),
    ],
  ),
);

void showOperationError(BuildContext context, Object error) {
  final code = error is CellarException ? error.code : null;
  final message = error.toString();
  final messenger = ScaffoldMessenger.of(context);
  messenger.hideCurrentSnackBar();
  messenger.showSnackBar(
    SnackBar(
      content: Text(
        '${errorHeading(context, code)}\n${conciseDiagnostic(message)}',
        maxLines: 3,
        overflow: TextOverflow.ellipsis,
      ),
      action: SnackBarAction(
        label: context.tr('Details'),
        onPressed: () {
          if (context.mounted) showErrorDetails(context, message, code: code);
        },
      ),
    ),
  );
}

class CompactSessionError extends StatelessWidget {
  const CompactSessionError(this.message, {super.key, this.code});
  final String message;
  final String? code;

  @override
  Widget build(BuildContext context) => Container(
    padding: const EdgeInsets.all(12),
    decoration: BoxDecoration(
      color: Theme.of(context).colorScheme.errorContainer,
      borderRadius: BorderRadius.circular(16),
    ),
    child: Row(
      children: [
        const CellarIcon(CellarIcons.errorOutline),
        const SizedBox(width: 8),
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                errorHeading(context, code),
                style: Theme.of(context).textTheme.titleSmall,
              ),
              Text(
                conciseDiagnostic(message),
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
              ),
            ],
          ),
        ),
        TextButton(
          onPressed: () => showErrorDetails(context, message, code: code),
          child: Text(context.tr('Details')),
        ),
      ],
    ),
  );
}

class SessionDiagnosticSummary extends StatelessWidget {
  const SessionDiagnosticSummary(
    this.logs, {
    super.key,
    required this.onClose,
    this.lineRecords = false,
  });
  final SessionLogs logs;
  final VoidCallback onClose;
  final bool lineRecords;

  @override
  Widget build(BuildContext context) {
    final messages = summarizeLogs(logs, lineRecords: lineRecords);
    // Android emits complete bounded records, and may re-publish earlier
    // evicted status/stdout entries at terminal state. Keep them separate from
    // diagnostics: exit status and application output are not error guesses.
    final statuses = lineRecords
        ? logs.entries
              .where(
                (e) => e.stream == 'status' || e.stream == 'retained-status',
              )
              .toList()
        : <SessionLogEntry>[];
    final output = lineRecords
        ? logs.entries
              .where(
                (e) =>
                    e.source == 'wine' &&
                    (e.stream == 'stdout' || e.stream == 'retained-stdout'),
              )
              .toList()
        : <SessionLogEntry>[];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          children: [
            Expanded(
              child: Text(
                context.tr('Diagnostic summary'),
                style: Theme.of(context).textTheme.titleSmall,
              ),
            ),
            IconButton(
              tooltip: context.tr('Hide logs'),
              icon: const CellarIcon(CellarIcons.close),
              onPressed: onClose,
            ),
          ],
        ),
        Text(
          context.tr(
            'Runtime messages are observations, not proof of failure.',
          ),
        ),
        if (logs.droppedBefore > 0)
          Text(context.tr('Earlier log entries were discarded.')),
        if (messages.isEmpty)
          Text(
            context.tr('No recognized errors or warnings in retained output.'),
          ),
        for (final message in messages.take(5))
          Padding(
            padding: const EdgeInsets.only(top: 8),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  context.tr('{0} · {1} occurrences', [
                    context.tr(message.severity),
                    message.count,
                  ]),
                  style: Theme.of(context).textTheme.labelLarge?.copyWith(
                    color: message.severity == 'Error'
                        ? Theme.of(context).colorScheme.error
                        : null,
                  ),
                ),
                Text(
                  '${message.source}: ${conciseDiagnostic(message.text)}',
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                ),
              ],
            ),
          ),
        if (statuses.isNotEmpty) ...[
          const SizedBox(height: 8),
          Text(
            context.tr('Recorded stages'),
            style: Theme.of(context).textTheme.labelLarge,
          ),
          for (final e in statuses.reversed.take(4).toList().reversed)
            Text(
              '${e.source}: ${conciseDiagnostic(e.text)}',
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
            ),
        ],
        if (output.isNotEmpty) ...[
          const SizedBox(height: 8),
          Text(
            context.tr('Recent program output'),
            style: Theme.of(context).textTheme.labelLarge,
          ),
          for (final e in output.reversed.take(3).toList().reversed)
            Text(
              conciseDiagnostic(e.text),
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
            ),
        ],
        if (messages.length > 5)
          Text(
            context.tr('{0} more distinct messages. See raw logs.', [
              messages.length - 5,
            ]),
          ),
      ],
    );
  }
}
