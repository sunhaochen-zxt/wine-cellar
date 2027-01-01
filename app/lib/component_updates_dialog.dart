// SPDX-License-Identifier: GPL-3.0-only
import 'package:material_ui/material_ui.dart';

import 'cellar_localizations.dart';

import 'core/client.dart';
import 'core/models.dart';
import 'upstream_release_dialog.dart';

class CatalogUpdatesDialog extends StatefulWidget {
  const CatalogUpdatesDialog({super.key, required this.client});
  final CellarClient client;
  @override
  State<CatalogUpdatesDialog> createState() => _CatalogUpdatesDialogState();
}

class _CatalogUpdatesDialogState extends State<CatalogUpdatesDialog> {
  late Future<CatalogUpdateReport> _future = widget.client
      .checkCatalogUpdates();
  @override
  Widget build(BuildContext context) => AlertDialog(
    title: Text(context.tr("Registered catalog updates")),
    content: SizedBox(
      width: 650,
      height: 450,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            context.tr(
              "This compares installed versions with the registered pinned catalog only. It does not contact upstream providers or install anything automatically. Installing a new version does not select it in any Bottle.",
            ),
          ),
          const SizedBox(height: 12),
          Expanded(
            child: FutureBuilder<CatalogUpdateReport>(
              future: _future,
              builder: (context, snapshot) {
                if (snapshot.hasError) return Text(snapshot.error.toString());
                final report = snapshot.data;
                if (report == null) {
                  return const Center(child: CircularProgressIndicator());
                }
                return ListView(
                  children: [
                    if (report.updates.isEmpty)
                      Text(
                        context.tr(
                          "No newer comparable registered versions found.",
                        ),
                      ),
                    if (report.incomparableVersions > 0)
                      Text(
                        context.tr(
                          "{0} custom/non-numeric versions not ordered automatically.",
                          [report.incomparableVersions],
                        ),
                      ),
                    for (final update in report.updates)
                      ListTile(
                        title: Text(
                          '${update.available.name}: ${update.installed.key.version} → ${update.available.key.version}',
                        ),
                        subtitle: SelectableText(
                          context.tr("SHA-256: {0}\n{1}{2}", [
                            update.available.sha256,
                            update.available.localOnly
                                ? "Matching local archive required"
                                : update.available.artifactUrl,
                            update.blockedReason == null
                                ? ""
                                : "\n${update.blockedReason}",
                          ]),
                        ),
                        trailing: FilledButton.tonal(
                          onPressed: update.blockedReason == null
                              ? () => Navigator.pop(context, update.available)
                              : null,
                          child: Text(context.tr("Review install")),
                        ),
                      ),
                  ],
                );
              },
            ),
          ),
        ],
      ),
    ),
    actions: [
      TextButton(
        onPressed: () => showDialog<void>(
          context: context,
          builder: (_) => UpstreamReleaseDialog(client: widget.client),
        ),
        child: Text(context.tr("Official upstream metadata")),
      ),
      TextButton(
        onPressed: () =>
            setState(() => _future = widget.client.checkCatalogUpdates()),
        child: Text(context.tr("Check again")),
      ),
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: Text(context.tr("Close")),
      ),
    ],
  );
}

class DownloadCacheDialog extends StatefulWidget {
  const DownloadCacheDialog({
    super.key,
    required this.client,
    required this.catalog,
  });
  final CellarClient client;
  final List<ComponentEntry> catalog;
  @override
  State<DownloadCacheDialog> createState() => _DownloadCacheDialogState();
}

class _DownloadCacheDialogState extends State<DownloadCacheDialog> {
  late Future<List<DownloadCacheEntry>> _future = widget.client
      .listDownloadCache();
  String? _error;
  bool _busy = false;
  ComponentEntry? _matching(DownloadCacheEntry entry) => widget.catalog
      .where(
        (v) =>
            v.key == entry.manifest?.key &&
            v.sha256 == entry.manifest?.sha256 &&
            !v.localOnly &&
            v.hostCompatible &&
            !v.installed,
      )
      .firstOrNull;

  Future<void> _discard(DownloadCacheEntry entry) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(
          context.tr("Discard {0}?", [
            entry.manifest?.name ?? "unidentified partial",
          ]),
        ),
        content: Text(
          context.tr(
            "Only this private cached download is deleted. Installed components and Bottles remain unchanged.",
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(context.tr("Cancel")),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(context.tr("Discard cached bytes")),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted) return;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await widget.client.discardDownload(entry.id);
    } catch (e) {
      if (mounted) setState(() => _error = e.toString());
    } finally {
      if (mounted) {
        setState(() {
          _busy = false;
          _future = widget.client.listDownloadCache();
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: Text(context.tr("Download cache")),
    content: SizedBox(
      width: 650,
      height: 450,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            context.tr(
              "Paused/interrupted pinned downloads retain only range-checked bytes. Resume may restart if the server does not support ranges or changed its validator. No cached archive is installed without a complete SHA-256 check.",
            ),
          ),
          if (_busy) const LinearProgressIndicator(),
          if (_error != null) Text(_error!),
          const SizedBox(height: 8),
          Expanded(
            child: FutureBuilder<List<DownloadCacheEntry>>(
              future: _future,
              builder: (context, snapshot) {
                if (snapshot.hasError) return Text(snapshot.error.toString());
                final entries = snapshot.data;
                if (entries == null) {
                  return const Center(child: CircularProgressIndicator());
                }
                if (entries.isEmpty) {
                  return Text(context.tr("No retained downloads."));
                }
                return ListView(
                  children: [
                    for (final entry in entries)
                      ListTile(
                        title: Text(
                          entry.manifest?.name ??
                              context.tr("Corrupt cache entry"),
                        ),
                        subtitle: SelectableText(
                          context.tr("{0} MiB retained{1}\n{2}", [
                            (entry.committedBytes / (1024 * 1024))
                                .toStringAsFixed(2),
                            entry.manifest?.sizeBytes == null
                                ? ""
                                : " / ${(entry.manifest!.sizeBytes! / (1024 * 1024)).toStringAsFixed(2)} MiB",
                            entry.active
                                ? "Active"
                                : entry.error ??
                                      entry.manifest?.sha256 ??
                                      entry.id,
                          ]),
                        ),
                        trailing: Wrap(
                          spacing: 4,
                          children: [
                            TextButton(
                              onPressed:
                                  _busy ||
                                      entry.active ||
                                      _matching(entry) == null
                                  ? null
                                  : () => Navigator.pop(
                                      context,
                                      _matching(entry),
                                    ),
                              child: Text(context.tr("Resume")),
                            ),
                            TextButton(
                              onPressed: _busy || entry.active
                                  ? null
                                  : () => _discard(entry),
                              child: Text(context.tr("Discard")),
                            ),
                          ],
                        ),
                      ),
                  ],
                );
              },
            ),
          ),
        ],
      ),
    ),
    actions: [
      TextButton(
        onPressed: _busy
            ? null
            : () => setState(() => _future = widget.client.listDownloadCache()),
        child: Text(context.tr("Refresh")),
      ),
      TextButton(
        onPressed: _busy ? null : () => Navigator.pop(context),
        child: Text(context.tr("Close")),
      ),
    ],
  );
}
