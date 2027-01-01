// SPDX-License-Identifier: GPL-3.0-only
import 'package:material_ui/material_ui.dart';

import 'cellar_localizations.dart';

import 'core/models.dart';

class LocalRunnerImportDialog extends StatefulWidget {
  const LocalRunnerImportDialog({super.key});
  @override
  State<LocalRunnerImportDialog> createState() =>
      _LocalRunnerImportDialogState();
}

class _LocalRunnerImportDialogState extends State<LocalRunnerImportDialog> {
  final _path = TextEditingController(),
      _name = TextEditingController(),
      _id = TextEditingController(),
      _version = TextEditingController();
  String? _error;
  @override
  void dispose() {
    _path.dispose();
    _name.dispose();
    _id.dispose();
    _version.dispose();
    super.dispose();
  }

  void _submit() {
    final path = _path.text.trim(),
        name = _name.text.trim(),
        id = _id.text.trim(),
        version = _version.text.trim();
    final suffix = path.toLowerCase();
    if (!path.startsWith('/') ||
        !['.tar', '.tar.xz', '.tar.gz', '.tar.zst'].any(suffix.endsWith)) {
      setState(
        () => _error = context.tr(
          'Choose an absolute path to a .tar, .tar.xz, .tar.gz or .tar.zst archive.',
        ),
      );
      return;
    }
    final token = RegExp(r'^[A-Za-z0-9][A-Za-z0-9._-]{0,79}$');
    if (name.isEmpty ||
        name.runes.length > 80 ||
        !token.hasMatch(id) ||
        !token.hasMatch(version)) {
      setState(
        () => _error = context.tr(
          'Enter a name (1–80 characters), ID and version. Use letters, digits, periods, hyphens or underscores for the identifiers.',
        ),
      );
      return;
    }
    Navigator.pop(
      context,
      LocalRunnerRequest(path: path, id: id, version: version, name: name),
    );
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: Text(context.tr("Import local Wine runner")),
    content: SizedBox(
      width: 500,
      child: SingleChildScrollView(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(
              context.tr(
                "Choose a trusted Linux x86-64 glibc WoW64 or multilib Wine archive with the standard bin/wine, bin/wineserver and both Windows architecture trees. The profile is detected automatically; multilib needs 32-bit host libraries. The exact bytes are hashed and staged without running code or creating a prefix. No download URL is stored; reselect the matching archive to reinstall.",
              ),
            ),
            const SizedBox(height: 16),
            TextField(
              controller: _path,
              decoration: InputDecoration(
                labelText: context.tr("Absolute archive path"),
              ),
            ),
            const SizedBox(height: 12),
            TextField(
              controller: _name,
              decoration: InputDecoration(
                labelText: context.tr("Display name"),
              ),
            ),
            const SizedBox(height: 12),
            TextField(
              controller: _id,
              decoration: InputDecoration(
                labelText: context.tr("Component ID"),
                helperText: context.tr(
                  "For example local-wine; an existing ID/version is immutable.",
                ),
              ),
            ),
            const SizedBox(height: 12),
            TextField(
              controller: _version,
              decoration: InputDecoration(labelText: context.tr("Version")),
            ),
            if (_error != null)
              Text(
                _error!,
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
          ],
        ),
      ),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: Text(context.tr("Cancel")),
      ),
      FilledButton(
        onPressed: _submit,
        child: Text(context.tr("Import and verify")),
      ),
    ],
  );
}
