// SPDX-License-Identifier: GPL-3.0-only
import 'dart:async';

import 'package:material_ui/material_ui.dart';

import 'core/client.dart';
import 'core/models.dart';
import 'core/stdio_client.dart';

void main() {
  runApp(CellarApp(client: StdioCellarClient()));
}

class CellarApp extends StatelessWidget {
  const CellarApp({super.key, required this.client});
  final CellarClient client;

  @override
  Widget build(BuildContext context) => MaterialApp(
    title: 'Wine Cellar',
    debugShowCheckedModeBanner: false,
    theme: ThemeData(
      colorScheme: ColorScheme.fromSeed(seedColor: const Color(0xff803b58)),
      useMaterial3: true,
    ),
    darkTheme: ThemeData(
      colorScheme: ColorScheme.fromSeed(
        seedColor: const Color(0xff803b58),
        brightness: Brightness.dark,
      ),
      useMaterial3: true,
    ),
    home: CellarHome(client: client),
  );
}

const _destinations = [
  (Icons.apps_rounded, 'Library'),
  (Icons.folder_open_rounded, 'Environments'),
  (Icons.inventory_2_outlined, 'Components'),
  (Icons.monitor_heart_outlined, 'Sessions'),
  (Icons.settings_outlined, 'Settings'),
];

class CellarHome extends StatefulWidget {
  const CellarHome({super.key, required this.client});
  final CellarClient client;

  @override
  State<CellarHome> createState() => _CellarHomeState();
}

class _CellarHomeState extends State<CellarHome> {
  int _selected = 1;
  bool _loading = true;
  String? _error;
  HostInfo? _host;
  List<CellarEnvironment> _environments = [];
  List<RuntimeInfo> _runtimes = [];

  @override
  void initState() {
    super.initState();
    unawaited(_refresh());
  }

  Future<void> _refresh() async {
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      final host = await widget.client.hello();
      final environments = await widget.client.listEnvironments();
      final runtimes = await widget.client.listRuntimes();
      if (!mounted) return;
      setState(() {
        _host = host;
        _environments = environments;
        _runtimes = runtimes;
      });
    } catch (error) {
      if (mounted) setState(() => _error = error.toString());
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  Future<void> _create() async {
    final result = await showDialog<(String, EnvironmentTemplate)>(
      context: context,
      builder: (_) => const _CreateEnvironmentDialog(),
    );
    if (!mounted || result == null) return;
    setState(() => _loading = true);
    try {
      final created = await widget.client.createEnvironment(
        result.$1,
        result.$2,
      );
      if (!mounted) return;
      setState(() => _environments = [..._environments, created]);
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(content: Text('Environment metadata created')),
      );
    } catch (error) {
      if (!mounted) return;
      ScaffoldMessenger.of(context)
          .showSnackBar(SnackBar(content: Text(error.toString())));
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  @override
  void dispose() {
    unawaited(widget.client.close());
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      final wide = constraints.maxWidth >= 760;
      final body = _body();
      return Scaffold(
        appBar: AppBar(
          title: const Text('Wine Cellar'),
          actions: [
            if (_host != null)
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 16),
                child: Center(
                  child: Text('${_host!.platform} · ${_host!.architecture}'),
                ),
              ),
            IconButton(
              tooltip: 'Refresh',
              onPressed: _loading ? null : _refresh,
              icon: const Icon(Icons.refresh),
            ),
          ],
        ),
        body: wide
            ? Row(
                children: [
                  NavigationRail(
                    extended: constraints.maxWidth >= 1000,
                    selectedIndex: _selected,
                    onDestinationSelected: (i) => setState(() => _selected = i),
                    destinations: [
                      for (final d in _destinations)
                        NavigationRailDestination(
                          icon: Icon(d.$1),
                          label: Text(d.$2),
                        ),
                    ],
                  ),
                  const VerticalDivider(width: 1),
                  Expanded(child: body),
                ],
              )
            : body,
        bottomNavigationBar: wide
            ? null
            : NavigationBar(
                selectedIndex: _selected,
                onDestinationSelected: (i) => setState(() => _selected = i),
                destinations: [
                  for (final d in _destinations)
                    NavigationDestination(icon: Icon(d.$1), label: d.$2),
                ],
              ),
      );
    },
  );

  Widget _body() {
    if (_error != null) {
      return Center(
        child: Padding(
          padding: const EdgeInsets.all(24),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              const Icon(Icons.error_outline, size: 40),
              const SizedBox(height: 12),
              const Text('Unable to connect to the core'),
              Text(_error!, textAlign: TextAlign.center),
              const SizedBox(height: 12),
              FilledButton(onPressed: _refresh, child: const Text('Retry')),
            ],
          ),
        ),
      );
    }
    if (_loading && _host == null) {
      return const Center(child: CircularProgressIndicator());
    }
    return ListView(
      padding: const EdgeInsets.all(24),
      children: [
        Text(
          _destinations[_selected].$2,
          style: Theme.of(context).textTheme.headlineMedium,
        ),
        const SizedBox(height: 16),
        if (_loading) const LinearProgressIndicator(),
        ...switch (_selected) {
          0 => [
            const _Notice(
              'Application library',
              'Application registration and Wine launch arrive in M1.',
            ),
          ],
          1 => _environmentPanel(),
          2 => _runtimePanel(),
          3 => [
            const _Notice(
              'No sessions',
              'Owned process management and Wine logs arrive in M1.',
            ),
          ],
          4 => _hostPanel(),
          _ => <Widget>[],
        },
      ],
    );
  }

  List<Widget> _environmentPanel() => [
    Row(
      children: [
        Expanded(child: Text('${_environments.length} environments')),
        FilledButton.icon(
          onPressed: _loading ? null : _create,
          icon: const Icon(Icons.add),
          label: const Text('New environment'),
        ),
      ],
    ),
    const SizedBox(height: 16),
    const _Notice(
      'Development preview · M0',
      'Create and store environment profiles. Wine prefixes and Windows app launch are not implemented yet.',
    ),
    if (_environments.isEmpty)
      const _Notice(
        'Your cellar is empty',
        'Create an environment to organize a future Windows application.',
      ),
    for (final environment in _environments)
      Card(
        child: ListTile(
          leading: const Icon(Icons.folder_outlined),
          title: Text(environment.name),
          subtitle: Text('${environment.template.label} · Metadata only'),
          trailing: const Icon(Icons.info_outline),
        ),
      ),
  ];

  List<Widget> _runtimePanel() => [
    const _Notice(
      'System runtimes',
      'Detected executables on the host PATH. Availability does not prove compatibility.',
    ),
    if (_runtimes.isEmpty)
      const _Notice(
        'No Wine executable found',
        'Install Wine on the host to make it discoverable. The component installer is not implemented.',
      ),
    for (final runtime in _runtimes)
      Card(
        child: ListTile(
          leading: const Icon(Icons.terminal),
          title: Text(runtime.name),
          subtitle: SelectableText(runtime.executable),
        ),
      ),
  ];

  List<Widget> _hostPanel() => [
    const _Notice(
      'Host capabilities',
      'Only implemented and detected capabilities are enabled.',
    ),
    for (final capability in _host?.capabilities ?? <Capability>[])
      Card(
        child: ListTile(
          leading: Icon(
            capability.available
                ? Icons.check_circle_outline
                : Icons.remove_circle_outline,
          ),
          title: Text(capability.feature.replaceAll('_', ' ')),
          subtitle: Text(capability.detail),
        ),
      ),
  ];
}

class _Notice extends StatelessWidget {
  const _Notice(this.title, this.description);
  final String title;
  final String description;
  @override
  Widget build(BuildContext context) => Card(
    child: Padding(
      padding: const EdgeInsets.all(20),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(title, style: Theme.of(context).textTheme.titleMedium),
          const SizedBox(height: 6),
          Text(description),
        ],
      ),
    ),
  );
}

class _CreateEnvironmentDialog extends StatefulWidget {
  const _CreateEnvironmentDialog();

  @override
  State<_CreateEnvironmentDialog> createState() =>
      _CreateEnvironmentDialogState();
}

class _CreateEnvironmentDialogState extends State<_CreateEnvironmentDialog> {
  final _name = TextEditingController();
  EnvironmentTemplate _template = EnvironmentTemplate.application;
  final _form = GlobalKey<FormState>();

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const Text('New environment'),
    content: SizedBox(
      width: 400,
      child: Form(
        key: _form,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            TextFormField(
              controller: _name,
              autofocus: true,
              maxLength: 80,
              decoration: const InputDecoration(labelText: 'Name'),
              validator: (value) =>
                  value == null || value.trim().isEmpty ? 'Enter a name' : null,
            ),
            const SizedBox(height: 16),
            DropdownButtonFormField<EnvironmentTemplate>(
              initialValue: _template,
              decoration: const InputDecoration(labelText: 'Template'),
              items: [
                for (final template in EnvironmentTemplate.values)
                  DropdownMenuItem(
                    value: template,
                    child: Text(template.label),
                  ),
              ],
              onChanged: (value) {
                if (value != null) setState(() => _template = value);
              },
            ),
          ],
        ),
      ),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: const Text('Cancel'),
      ),
      FilledButton(
        onPressed: () {
          if (_form.currentState!.validate()) {
            Navigator.pop(context, (_name.text.trim(), _template));
          }
        },
        child: const Text('Create'),
      ),
    ],
  );
}
