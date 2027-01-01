// SPDX-License-Identifier: GPL-3.0-only
import 'package:material_ui/material_ui.dart';

import 'cellar_localizations.dart';

import 'core/client.dart';
import 'core/models.dart';

class PrefixDiagnosticsDialog extends StatefulWidget {
  const PrefixDiagnosticsDialog(this.client, this.environmentId, {super.key});
  final CellarClient client;
  final String environmentId;

  @override
  State<PrefixDiagnosticsDialog> createState() =>
      _PrefixDiagnosticsDialogState();
}

class _PrefixDiagnosticsDialogState extends State<PrefixDiagnosticsDialog> {
  PrefixDiagnostics? _diagnostics;
  String? _error;
  bool _busy = true;

  @override
  void initState() {
    super.initState();
    _inspect();
  }

  Future<void> _inspect({bool recover = false}) async {
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final value = recover
          ? await widget.client.verifyPrefixRecovery(widget.environmentId)
          : await widget.client.prefixDiagnostics(widget.environmentId);
      if (mounted) setState(() => _diagnostics = value);
    } catch (error) {
      if (mounted) setState(() => _error = error.toString());
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: Text(context.tr("Prefix diagnostics")),
    content: SizedBox(
      width: 510,
      child: SingleChildScrollView(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            if (_busy) const LinearProgressIndicator(),
            if (_diagnostics != null) ...[
              Text(
                context.tr(_diagnostics!.status.label),
                style: Theme.of(context).textTheme.titleMedium,
              ),
              if (_diagnostics!.recordedRuntimeId != null)
                SelectableText(
                  context.tr("Recorded runtime: {0}", [
                    _diagnostics!.recordedRuntimeId,
                  ]),
                ),
              const SizedBox(height: 8),
              Text(_diagnostics!.detail),
            ],
            if (_error != null) ...[const SizedBox(height: 8), Text(_error!)],
            const SizedBox(height: 8),
            Text(
              context.tr(
                "Recovery never terminates Wine or reconnects to unknown process handles.",
              ),
            ),
          ],
        ),
      ),
    ),
    actions: [
      TextButton(
        onPressed: _busy ? null : () => _inspect(),
        child: Text(context.tr("Refresh")),
      ),
      if (_diagnostics?.canVerifyRecovery == true)
        FilledButton(
          onPressed: _busy ? null : () => _inspect(recover: true),
          child: Text(context.tr("Verify idle and clear marker")),
        ),
      TextButton(
        onPressed: _busy ? null : () => Navigator.pop(context),
        child: Text(context.tr("Close")),
      ),
    ],
  );
}
