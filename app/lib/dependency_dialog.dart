// SPDX-License-Identifier: GPL-3.0-only
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'cellar_localizations.dart';
import 'cellar_icons.dart';
import 'core/client.dart';
import 'core/dependency_client.dart';
import 'core/models.dart';
import 'exe_path_field.dart';

typedef RecipeTextLoader = Future<String> Function(String kind, String path);

/// The upstream catalog is fetched only on an explicit user action. The
/// manifest is interpreted by core, never evaluated as a script.
Future<String> loadBottlesRecipe(String kind, String path) async {
  if (!['dependencies', 'programs'].contains(kind) ||
      !(path == 'index.yml' ||
          RegExp(r'^[A-Za-z0-9_-]+/[A-Za-z0-9_-]+\.yml$').hasMatch(path))) {
    throw const FormatException('Invalid Bottles recipe path');
  }
  final uri = Uri.https(
    'raw.githubusercontent.com',
    '/bottlesdevs/$kind/main/$path',
  );
  final client = HttpClient()..connectionTimeout = const Duration(seconds: 10);
  try {
    final request = await client
        .getUrl(uri)
        .timeout(const Duration(seconds: 15));
    request.followRedirects = false;
    final response = await request.close().timeout(const Duration(seconds: 15));
    if (response.statusCode != HttpStatus.ok) {
      throw HttpException('Bottles catalog: HTTP ${response.statusCode}');
    }
    const limit = 256 * 1024;
    if (response.contentLength > limit) {
      throw const FormatException('Recipe is too large.');
    }
    final bytes = <int>[];
    final watch = Stopwatch()..start();
    await for (final chunk in response.timeout(const Duration(seconds: 10))) {
      if (watch.elapsed > const Duration(seconds: 25)) {
        throw TimeoutException('Bottles recipe request timed out');
      }
      if (bytes.length + chunk.length > limit) {
        throw const FormatException('Recipe is too large.');
      }
      bytes.addAll(chunk);
    }
    return utf8.decode(bytes);
  } finally {
    client.close(force: true);
  }
}

class DependencyDialog extends StatefulWidget {
  const DependencyDialog({
    super.key,
    required this.client,
    required this.sessions,
    required this.bottle,
    required this.runtimes,
    this.loadText = loadBottlesRecipe,
  });
  final DependencyClient client;
  final CellarClient sessions;
  final CellarEnvironment bottle;
  final List<RuntimeInfo> runtimes;
  final RecipeTextLoader loadText;
  @override
  State<DependencyDialog> createState() => _DependencyDialogState();
}

class _DependencyDialogState extends State<DependencyDialog> {
  String _kind = 'dependencies';
  List<DependencyCatalogEntry>? _entries;
  DependencyRecipe? _recipe;
  String? _yaml;
  String? _origin;
  bool _busy = false;
  String? _error;
  CellarSession? _lastSession;
  bool _polling = false;
  Timer? _pollTimer;
  final _search = TextEditingController();
  late String _runtimeId = widget.runtimes.first.id;
  bool get _runningStep =>
      _lastSession != null && !_lastSession!.state.terminal;
  @override
  void dispose() {
    _pollTimer?.cancel();
    _search.dispose();
    super.dispose();
  }

  Future<void> _work(Future<void> Function() op) async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await op();
    } catch (e) {
      if (mounted) setState(() => _error = e.toString());
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _refreshCatalog() => _work(() async {
    final kind = _kind;
    final yaml = await widget.loadText(kind, 'index.yml');
    final list = await widget.client.inspectDependencyCatalog(yaml, kind);
    if (mounted && _kind == kind) setState(() => _entries = list);
  });

  Future<void> _inspect(DependencyCatalogEntry entry) => _work(() async {
    final kind = _kind;
    final yaml = await widget.loadText(kind, entry.manifestPath);
    final recipe = await widget.client.inspectDependency(yaml);
    if (mounted && _kind == kind) {
      setState(() {
        _yaml = yaml;
        _recipe = recipe;
        _origin = 'bottlesdevs/$kind/${entry.manifestPath}';
      });
    }
  });

  Future<void> _paste() async {
    final controller = TextEditingController();
    try {
      final route = DialogRoute<String>(
        context: context,
        builder: (ctx) => AlertDialog(
          title: Text(ctx.tr('Paste Bottles manifest')),
          content: SizedBox(
            width: 580,
            child: TextField(
              controller: controller,
              minLines: 8,
              maxLines: 14,
              decoration: InputDecoration(
                hintText: ctx.tr('Paste YAML recipe text'),
              ),
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(ctx),
              child: Text(ctx.tr('Cancel')),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(ctx, controller.text),
              child: Text(ctx.tr('Inspect manifest')),
            ),
          ],
        ),
      );
      final value = await Navigator.of(
        context,
        rootNavigator: true,
      ).push(route);
      await route.completed;
      if (value == null || value.trim().isEmpty || !mounted) return;
      await _work(() async {
        final recipe = await widget.client.inspectDependency(value);
        if (mounted) {
          setState(() {
            _yaml = value;
            _recipe = recipe;
            _origin = null;
          });
        }
      });
    } finally {
      controller.dispose();
    }
  }

  void _track(CellarSession session) {
    setState(() => _lastSession = session);
    _pollTimer?.cancel();
    if (!session.state.terminal) {
      _pollTimer = Timer.periodic(
        const Duration(seconds: 1),
        (_) => unawaited(_poll()),
      );
    }
  }

  Future<void> _poll() async {
    if (_polling || !_runningStep) return;
    _polling = true;
    try {
      final id = _lastSession!.id;
      final items = await widget.sessions.listSessions();
      if (!mounted || _lastSession?.id != id) return;
      final updated = items.where((s) => s.id == id).firstOrNull;
      if (updated != null) {
        setState(() => _lastSession = updated);
        if (updated.state.terminal) _pollTimer?.cancel();
      }
    } catch (e) {
      if (mounted) setState(() => _error = e.toString());
    } finally {
      _polling = false;
    }
  }

  Future<void> _runStep(DependencyRecipeStep step) async {
    if (_busy || _runningStep || !step.supported || _yaml == null) return;
    final yaml = _yaml!;
    final runtime = _runtimeId;
    if (step.kind == 'override_dll') {
      final accepted = await showDialog<bool>(
        context: context,
        builder: (ctx) => AlertDialog(
          title: Text(ctx.tr('Apply DLL override?')),
          content: Text(
            ctx.tr('Set {0} = {1} in this Bottle only.', [
              step.dllName,
              step.dllMode,
            ]),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(ctx, false),
              child: Text(ctx.tr('Cancel')),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(ctx, true),
              child: Text(ctx.tr('Apply')),
            ),
          ],
        ),
      );
      if (accepted != true || !mounted) return;
      await _work(() async {
        final session = await widget.client.applyDependencyOverride(
          environmentId: widget.bottle.id,
          runtimeId: runtime,
          manifestYaml: yaml,
          stepIndex: step.index,
        );
        if (mounted) _track(session);
      });
      return;
    }
    if (step.kind != 'install_exe' && step.kind != 'install_msi') return;
    final path = TextEditingController();
    final knownSha = RegExp(r'^[0-9a-fA-F]{64}$').hasMatch(step.checksum ?? '');
    final sha = TextEditingController(text: knownSha ? step.checksum : '');
    final form = GlobalKey<FormState>();
    try {
      final route = DialogRoute<bool>(
        context: context,
        builder: (ctx) => AlertDialog(
          title: Text(ctx.tr('Review and run installer')),
          content: SizedBox(
            width: 560,
            child: SingleChildScrollView(
              child: Form(
                key: form,
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Text(
                      ctx.tr(
                        'Only run installers obtained from a trusted source. This executes Windows code in this Bottle, not in a security sandbox.',
                      ),
                    ),
                    const SizedBox(height: 12),
                    if (step.url != null) ...[
                      SelectableText(step.url!),
                      Align(
                        alignment: AlignmentDirectional.centerEnd,
                        child: TextButton(
                          onPressed: () =>
                              Clipboard.setData(ClipboardData(text: step.url!)),
                          child: Text(ctx.tr('Copy source URL')),
                        ),
                      ),
                    ],
                    if (step.checksum != null)
                      SelectableText(
                        ctx.tr('Upstream checksum: {0}', [step.checksum]),
                      ),
                    if (!knownSha)
                      Text(
                        ctx.tr(
                          'The recipe does not provide a SHA-256 pin. Obtain an independently verified SHA-256 before launching; a weak or missing checksum is not proof of authenticity.',
                        ),
                      ),
                    const SizedBox(height: 12),
                    ExePathField(
                      controller: path,
                      label: step.kind == 'install_msi'
                          ? 'Absolute MSI path'
                          : 'Absolute EXE path',
                      allowMsi: step.kind == 'install_msi',
                      validator: (v) =>
                          v != null &&
                              v.startsWith('/') &&
                              v.toLowerCase().endsWith(
                                step.kind == 'install_msi' ? '.msi' : '.exe',
                              )
                          ? null
                          : ctx.tr(
                              step.kind == 'install_msi'
                                  ? 'Enter an absolute .msi path'
                                  : 'Enter an absolute .exe path',
                            ),
                    ),
                    const SizedBox(height: 12),
                    TextFormField(
                      controller: sha,
                      decoration: const InputDecoration(labelText: 'SHA-256'),
                      validator: (v) =>
                          RegExp(r'^[0-9a-fA-F]{64}$').hasMatch(v?.trim() ?? '')
                          ? null
                          : ctx.tr('Enter a 64-character SHA-256 digest'),
                    ),
                    const SizedBox(height: 12),
                    if (step.arguments.isNotEmpty)
                      SelectableText(
                        ctx.tr('Arguments: {0}', [step.arguments.join(' ')]),
                      ),
                  ],
                ),
              ),
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(ctx, false),
              child: Text(ctx.tr('Cancel')),
            ),
            FilledButton(
              onPressed: () {
                if (form.currentState!.validate()) Navigator.pop(ctx, true);
              },
              child: Text(ctx.tr('Launch verified step')),
            ),
          ],
        ),
      );
      final approved = await Navigator.of(
        context,
        rootNavigator: true,
      ).push(route);
      await route.completed;
      if (approved != true || !mounted) return;
      await _work(() async {
        final session = await widget.client.launchDependencyStep(
          environmentId: widget.bottle.id,
          runtimeId: runtime,
          manifestYaml: yaml,
          stepIndex: step.index,
          localPath: path.text,
          expectedSha256: sha.text.trim(),
        );
        if (mounted) _track(session);
      });
    } finally {
      path.dispose();
      sha.dispose();
    }
  }

  Widget _catalog(BuildContext context) {
    final q = _search.text.trim().toLowerCase();
    final items = (_entries ?? const <DependencyCatalogEntry>[]).where(
      (e) => '${e.id} ${e.name} ${e.description} ${e.category}'
          .toLowerCase()
          .contains(q),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(
          context.tr(
            'Choose a curated upstream recipe or paste a local manifest. Nothing is downloaded or executed automatically.',
          ),
        ),
        const SizedBox(height: 12),
        SegmentedButton<String>(
          segments: [
            ButtonSegment(
              value: 'dependencies',
              label: Text(context.tr('Dependencies')),
            ),
            ButtonSegment(
              value: 'programs',
              label: Text(context.tr('Installers')),
            ),
          ],
          selected: {_kind},
          onSelectionChanged: _busy
              ? null
              : (v) => setState(() {
                  _kind = v.first;
                  _entries = null;
                  _search.clear();
                  _error = null;
                }),
        ),
        Wrap(
          spacing: 8,
          children: [
            FilledButton.tonal(
              onPressed: _busy ? null : _refreshCatalog,
              child: Text(context.tr('Load Bottles catalog')),
            ),
            TextButton(
              onPressed: _busy ? null : _paste,
              child: Text(context.tr('Paste Bottles manifest')),
            ),
          ],
        ),
        if (_entries != null)
          TextField(
            controller: _search,
            onChanged: (_) => setState(() {}),
            decoration: InputDecoration(
              labelText: context.tr('Search recipes'),
            ),
          ),
        if (_error != null)
          Text(
            _error!,
            style: TextStyle(color: Theme.of(context).colorScheme.error),
          ),
        if (_busy) const LinearProgressIndicator(),
        const SizedBox(height: 8),
        Expanded(
          child: _entries == null
              ? Center(
                  child: Text(
                    context.tr('Load the official catalog when you need it.'),
                  ),
                )
              : ListView(
                  children: [
                    if (items.isEmpty) Text(context.tr('No matching recipes')),
                    for (final e in items)
                      Card(
                        child: ListTile(
                          title: Text(e.name),
                          subtitle: Text(
                            e.description.isEmpty
                                ? e.category
                                : '${e.category} · ${e.description}',
                          ),
                          trailing: const CellarIcon(CellarIcons.chevronRight),
                          onTap: _busy ? null : () => _inspect(e),
                        ),
                      ),
                  ],
                ),
        ),
      ],
    );
  }

  Widget _details(BuildContext context) {
    final recipe = _recipe!;
    final session = _lastSession;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Align(
          alignment: AlignmentDirectional.centerStart,
          child: TextButton.icon(
            onPressed: _busy
                ? null
                : () => setState(() {
                    _recipe = null;
                    _yaml = null;
                    _error = null;
                  }),
            icon: const CellarIcon(CellarIcons.arrowBack),
            label: Text(context.tr('Back to catalog')),
          ),
        ),
        Text(recipe.name, style: Theme.of(context).textTheme.titleLarge),
        if (_origin != null)
          Text(_origin!, style: Theme.of(context).textTheme.bodySmall),
        if (session != null)
          Card(
            child: Padding(
              padding: const EdgeInsets.all(12),
              child: LayoutBuilder(
                builder: (ctx, constraints) {
                  final info = Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        context.tr('Last dependency step: {0}', [
                          context.tr(session.state.name),
                        ]),
                      ),
                      if (session.exitCode != null)
                        Text(context.tr('Exit code: {0}', [session.exitCode])),
                    ],
                  );
                  final action = TextButton(
                    onPressed: () => Navigator.pop(context, session),
                    child: Text(context.tr('Session details')),
                  );
                  return constraints.maxWidth < 360
                      ? Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [info, action],
                        )
                      : Row(
                          children: [
                            Expanded(child: info),
                            action,
                          ],
                        );
                },
              ),
            ),
          ),
        if (_error != null)
          Text(
            _error!,
            style: TextStyle(color: Theme.of(context).colorScheme.error),
          ),
        if (_busy) const LinearProgressIndicator(),
        Expanded(
          child: ListView(
            key: const ValueKey('dependency-steps-list'),
            children: [
              if (recipe.description.isNotEmpty) Text(recipe.description),
              if (recipe.provider != null)
                Text(context.tr('Provider: {0}', [recipe.provider])),
              if (recipe.license != null)
                Text(context.tr('License: {0}', [recipe.license])),
              if (recipe.licenseUrl != null) SelectableText(recipe.licenseUrl!),
              if (recipe.dependencies.isNotEmpty)
                Text(
                  context.tr('Required dependencies (install manually): {0}', [
                    recipe.dependencies.join(', '),
                  ]),
                ),
              if (!recipe.supported)
                Text(
                  context.tr(
                    'This recipe includes steps or settings requiring manual review. Unsupported actions are not executed.',
                  ),
                ),
              Text(
                context.tr(
                  'Review and run supported steps individually, in order. A completed step does not mark the whole recipe installed.',
                ),
              ),
              DropdownButtonFormField<String>(
                initialValue: _runtimeId,
                isExpanded: true,
                decoration: InputDecoration(
                  labelText: context.tr('Wine runtime'),
                ),
                items: widget.runtimes
                    .map(
                      (r) => DropdownMenuItem(value: r.id, child: Text(r.name)),
                    )
                    .toList(),
                onChanged: _busy || _runningStep
                    ? null
                    : (v) {
                        if (v != null) setState(() => _runtimeId = v);
                      },
              ),
              const SizedBox(height: 8),
              for (final step in recipe.steps)
                Card(
                  key: ValueKey('dependency-step-${step.index}'),
                  child: Padding(
                    padding: const EdgeInsets.all(12),
                    child: LayoutBuilder(
                      builder: (ctx, constraints) {
                        final description = Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Text(
                              '${step.index + 1}. ${step.kind}',
                              style: Theme.of(context).textTheme.titleSmall,
                            ),
                            Text(
                              [
                                if (step.filename != null) step.filename!,
                                if (step.dllName != null)
                                  '${step.dllName} = ${step.dllMode}',
                                if (step.architecture.isNotEmpty)
                                  step.architecture.join(', '),
                                if (step.reason != null)
                                  context.tr(step.reason!),
                              ].join('\n'),
                            ),
                          ],
                        );
                        final action = step.supported
                            ? TextButton(
                                onPressed: _busy || _runningStep
                                    ? null
                                    : () => _runStep(step),
                                child: Text(context.tr('Review step')),
                              )
                            : Text(context.tr('Unsupported'));
                        return constraints.maxWidth < 360
                            ? Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                children: [description, action],
                              )
                            : Row(
                                children: [
                                  Expanded(child: description),
                                  const SizedBox(width: 8),
                                  action,
                                ],
                              );
                      },
                    ),
                  ),
                ),
              for (final note in recipe.notices)
                Padding(
                  padding: const EdgeInsets.only(top: 6),
                  child: Text(
                    context.tr(note),
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                ),
            ],
          ),
        ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: Text(
      context.tr('Dependencies and installers · {0}', [widget.bottle.name]),
    ),
    content: SizedBox(
      width: 680,
      height: 580,
      child: _recipe == null ? _catalog(context) : _details(context),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: Text(context.tr('Close')),
      ),
    ],
  );
}
