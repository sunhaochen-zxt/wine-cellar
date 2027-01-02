// SPDX-License-Identifier: GPL-3.0-only
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'cellar_icons.dart';
import 'cellar_localizations.dart';

const localFileChooserChannel = MethodChannel('wine_cellar/local_file_chooser');

/// GTK selects a local, absolute path only. No file is imported or opened.
/// Android content URIs require a distinct SAF/import implementation.
Future<String?> chooseLocalExe(
  BuildContext context, {
  bool allowMsi = false,
}) async {
  if (!Platform.isLinux) return null;
  final selected = await localFileChooserChannel.invokeMethod<String>(
    'chooseExe',
    {
      'title': context.tr(
        allowMsi ? 'Choose Windows installer' : 'Choose Windows EXE',
      ),
      'filter': context.tr(
        allowMsi ? 'Windows installer files' : 'Windows EXE files',
      ),
      'allow_msi': allowMsi,
    },
  );
  if (selected == null) return null;
  if (!selected.startsWith('/') ||
      !(selected.toLowerCase().endsWith('.exe') ||
          (allowMsi && selected.toLowerCase().endsWith('.msi')))) {
    throw const FormatException('Expected a local EXE path');
  }
  return selected;
}

/// The text field remains editable and functions if GTK's picker is not
/// available (including older packaged native runners).
class ExePathField extends StatefulWidget {
  const ExePathField({
    super.key,
    required this.controller,
    this.label = 'Absolute EXE path',
    this.validator,
    this.allowMsi = false,
  });
  final TextEditingController controller;
  final String label;
  final bool allowMsi;
  final String? Function(String?)? validator;

  @override
  State<ExePathField> createState() => _ExePathFieldState();
}

class _ExePathFieldState extends State<ExePathField> {
  bool _busy = false;

  Future<void> _browse() async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      final selected = await chooseLocalExe(context, allowMsi: widget.allowMsi);
      if (mounted && selected != null) {
        widget.controller.text = selected;
      }
    } catch (_) {
      if (mounted) {
        ScaffoldMessenger.maybeOf(context)?.showSnackBar(
          SnackBar(
            content: Text(
              context.tr('File chooser unavailable. Enter the path manually.'),
            ),
          ),
        );
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) => TextFormField(
    controller: widget.controller,
    decoration: InputDecoration(
      labelText: context.tr(widget.label),
      suffixIcon: Platform.isLinux
          ? IconButton(
              tooltip: context.tr(
                widget.allowMsi
                    ? 'Choose Windows installer'
                    : 'Choose Windows EXE',
              ),
              onPressed: _busy ? null : _browse,
              icon: const CellarIcon(CellarIcons.fileOpen),
            )
          : null,
    ),
    validator: widget.validator,
  );
}
