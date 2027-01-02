// SPDX-License-Identifier: GPL-3.0-only
import 'package:material_ui/material_ui.dart';

import 'cellar_icons.dart';

import 'cellar_localizations.dart';

import 'core/client.dart';
import 'core/models.dart';

class UpstreamReleaseDialog extends StatefulWidget {
  const UpstreamReleaseDialog({super.key, required this.client});
  final CellarClient client;
  @override
  State<UpstreamReleaseDialog> createState() => _UpstreamReleaseDialogState();
}

class _UpstreamReleaseDialogState extends State<UpstreamReleaseDialog> {
  UpstreamProvider _provider = UpstreamProvider.dxvk;
  bool _busy = false;
  String? _error;
  final _results = <UpstreamProvider, UpstreamRelease>{};
  Future<void> _check() async {
    if (_busy) return;
    final provider = _provider;
    setState(() {
      _busy = true;
      _error = null;
      _results.remove(provider);
    });
    try {
      final result = await widget.client.checkUpstreamRelease(provider);
      if (mounted) setState(() => _results[provider] = result);
    } catch (e) {
      if (mounted) setState(() => _error = e.toString());
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final result = _results[_provider];
    return AlertDialog(
      title: Text(context.tr("Official upstream release metadata")),
      content: SizedBox(
        width: 540,
        height: 340,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(
              context.tr(
                "Optional GitHub metadata request to one known official provider. It does not register manifests, download assets, compare Wine editions or install anything. GitHub may deny or rate-limit requests.",
              ),
            ),
            const SizedBox(height: 16),
            DropdownButtonFormField<UpstreamProvider>(
              initialValue: _provider,
              isExpanded: true,
              decoration: InputDecoration(
                labelText: context.tr("Official provider"),
              ),
              items: UpstreamProvider.values
                  .map(
                    (v) => DropdownMenuItem(
                      value: v,
                      child: Text(context.tr(v.label)),
                    ),
                  )
                  .toList(),
              onChanged: _busy
                  ? null
                  : (v) {
                      if (v != null) {
                        setState(() {
                          _provider = v;
                          _error = null;
                        });
                      }
                    },
            ),
            const SizedBox(height: 12),
            FilledButton.tonalIcon(
              onPressed: _busy ? null : _check,
              icon: const CellarIcon(CellarIcons.public),
              label: Text(context.tr("Check official release")),
            ),
            if (_busy) const LinearProgressIndicator(),
            if (_error != null)
              Text(
                _error!,
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
            if (result != null) ...[
              const SizedBox(height: 12),
              Text(result.repository),
              if (result.error != null)
                Text(
                  result.error!,
                  style: TextStyle(color: Theme.of(context).colorScheme.error),
                )
              else ...[
                Text(context.tr("Published tag: {0}", [result.tag])),
                Text(context.tr("Published (UTC): {0}", [result.publishedAt])),
              ],
              if (result.retryAfterSeconds != null)
                Text(
                  context.tr("Server retry-after: {0} seconds", [
                    result.retryAfterSeconds,
                  ]),
                ),
              SelectableText(result.releasesUrl),
            ],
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
