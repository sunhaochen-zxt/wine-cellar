// SPDX-License-Identifier: GPL-3.0-only
import 'dart:async';

import 'package:material_ui/material_ui.dart';

import 'cellar_theme.dart';
import 'bottle_widgets.dart';
import 'component_storage_dialog.dart';
import 'component_updates_dialog.dart';
import 'core/client.dart';
import 'core/desktop_client.dart';
import 'core/models.dart';
import 'launch_settings_dialog.dart';
import 'local_runner_import_dialog.dart';
import 'core/stdio_client.dart';
import 'native_tools_dialog.dart';
import 'prefix_config_dialog.dart';
import 'portable_backup_dialog.dart';
import 'prefix_diagnostics_dialog.dart';
import 'program_discovery_dialog.dart';
import 'storage_directory_dialog.dart';

void main(List<String> args) {
  String? dataDirectory, openedFile;
  for (var i = 0; i < args.length; i++) {
    if (args[i] == '--data-dir') {
      if (dataDirectory != null ||
          i + 1 >= args.length ||
          !args[i + 1].startsWith('/')) {
        // A mistyped explicit path must not silently open the default library.
        runApp(
          const MaterialApp(
            home: Scaffold(
              body: Center(
                child: Text(
                  'Invalid storage directory. Provide one absolute path with --data-dir.',
                ),
              ),
            ),
          ),
        );
        return;
      }
      dataDirectory = args[++i];
    } else if (args[i] == '--open-file' &&
        i + 1 < args.length &&
        args[i + 1].startsWith('/')) {
      final path = args[++i];
      if (path.toLowerCase().endsWith('.exe') ||
          path.toLowerCase().endsWith('.msi')) {
        openedFile = path;
      }
    }
  }
  runApp(
    CellarApp(
      client: StdioCellarClient(dataDirectory: dataDirectory),
      openedFile: openedFile,
    ),
  );
}

class CellarApp extends StatelessWidget {
  const CellarApp({super.key, required this.client, this.openedFile});
  final CellarClient client;
  final String? openedFile;

  @override
  Widget build(BuildContext context) => MaterialApp(
    title: 'Wine Cellar',
    debugShowCheckedModeBanner: false,
    theme: cellarTheme(Brightness.light),
    darkTheme: cellarTheme(Brightness.dark),
    home: CellarHome(client: client, openedFile: openedFile),
  );
}

const _destinations = [
  (Icons.apps_rounded, 'Library'),
  (Icons.science_outlined, 'Bottles'),
  (Icons.inventory_2_outlined, 'Components'),
  (Icons.monitor_heart_outlined, 'Sessions'),
  (Icons.settings_outlined, 'Settings'),
];

class CellarHome extends StatefulWidget {
  const CellarHome({super.key, required this.client, this.openedFile});
  final CellarClient client;
  final String? openedFile;

  @override
  State<CellarHome> createState() => _CellarHomeState();
}

class _CellarHomeState extends State<CellarHome> {
  int _selected = 1;
  String? _bottleId;
  CellarEnvironment? get _selectedBottle =>
      _environments.where((e) => e.id == _bottleId).firstOrNull;

  void _selectDestination(int index) => setState(() {
    _selected = index;
    if (index == 1) _bottleId = null;
  });

  void _openBottle(CellarEnvironment bottle) => setState(() {
    _selected = 1;
    _bottleId = bottle.id;
  });

  void _backToBottles() => setState(() => _bottleId = null);

  bool _loading = true;
  String? _error;
  HostInfo? _host;
  List<CellarEnvironment> _environments = [];
  List<RuntimeInfo> _runtimes = [];
  List<CellarSession> _sessions = [];
  List<CellarApplication> _applications = [];
  List<ComponentEntry> _components = [];
  List<ComponentTask> _installTasks = [];
  bool _componentPolling = false;
  String? _componentError;
  bool _storageDialogOpen = false;
  final _componentSearch = TextEditingController();
  String _componentKind = 'all';
  bool _installedOnly = false;

  String? _logSession;
  SessionLogs? _logs;
  Timer? _pollTimer;
  bool _polling = false;
  bool _probing = false;
  String? _pendingOpenFile;

  @override
  void initState() {
    super.initState();
    _pendingOpenFile = widget.openedFile;
    unawaited(
      _refresh().then((_) {
        if (mounted && _pendingOpenFile != null && _environments.isNotEmpty) {
          WidgetsBinding.instance.addPostFrameCallback((_) {
            if (mounted) unawaited(_chooseOpenEnvironment());
          });
        }
      }),
    );
    _pollTimer = Timer.periodic(const Duration(seconds: 1), (_) {
      if (!_probing &&
          (_selected == 3 || _sessions.any((s) => !s.state.terminal))) {
        unawaited(_refreshSessions());
      }
      if (!_storageDialogOpen &&
          (_selected == 2 || _installTasks.any((t) => !t.status.terminal))) {
        unawaited(_refreshComponents());
      }
    });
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
      final sessions = await widget.client.listSessions();
      final applications = await widget.client.listApplications();
      final components = await widget.client.listComponents();
      final tasks = await widget.client.listInstallTasks();
      if (!mounted) return;
      setState(() {
        _host = host;
        _environments = environments;
        if (_bottleId != null && !environments.any((e) => e.id == _bottleId)) {
          _bottleId = null;
        }
        _runtimes = runtimes;
        _sessions = sessions;
        _applications = applications;
        _components = components;
        _installTasks = tasks;
      });
    } catch (error) {
      if (mounted) setState(() => _error = error.toString());
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  Future<void> _refreshComponents() async {
    if (_componentPolling) return;
    _componentPolling = true;
    try {
      final components = await widget.client.listComponents();
      final tasks = await widget.client.listInstallTasks();
      final runtimes = await widget.client.listRuntimes();
      if (mounted) {
        setState(() {
          _components = components;
          _installTasks = tasks;
          _runtimes = runtimes;
          _componentError = null;
        });
      }
    } catch (error) {
      if (mounted) setState(() => _componentError = error.toString());
    } finally {
      _componentPolling = false;
    }
  }

  Future<void> _importComponent() async {
    final path = await showDialog<String>(
      context: context,
      builder: (_) => const _PathDialog(
        title: 'Import trusted component manifest',
        label: 'Absolute local JSON path',
        description: 'Review the source, SHA-256 and license before importing. Importing never downloads or executes anything.',
      ),
    );
    if (path == null || !mounted) return;
    try {
      await widget.client.importComponent(path);
      await _refreshComponents();
    } catch (error) {
      if (mounted) setState(() => _componentError = error.toString());
    }
  }

  Future<void> _importLocalRunner() async {
    final request = await showDialog<LocalRunnerRequest>(
      context: context,
      builder: (_) => const LocalRunnerImportDialog(),
    );
    if (request == null || !mounted) return;
    try {
      final task = await widget.client.importLocalRunner(request);
      if (mounted) setState(() => _installTasks = [..._installTasks, task]);
      await _refreshComponents();
    } catch (error) {
      if (mounted) setState(() => _componentError = error.toString());
    }
  }

  Future<void> _componentStorage() async {
    _storageDialogOpen = true;
    try {
      await showDialog<void>(
        context: context,
        barrierDismissible: false,
        builder: (_) => ComponentStorageDialog(widget.client),
      );
    } finally {
      _storageDialogOpen = false;
    }
    if (mounted) await _refreshComponents();
  }

  Future<void> _installComponent(
    ComponentEntry entry, {
    required bool local,
  }) async {
    if (entry.localOnly && !local) {
      setState(
        () => _componentError = 'Select the matching local archive; this runner has no download URL.',
      );
      return;
    }
    String? archive;
    if (local) {
      archive = await showDialog<String>(
        context: context,
        builder: (_) => _PathDialog(
          title: 'Install verified local archive',
          label: 'Absolute archive path',
          description:
              'Only the archive matching SHA-256 ${entry.sha256} will be accepted.',
        ),
      );
      if (archive == null || !mounted) return;
    } else {
      final confirmed = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: Text('Download ${entry.name}?'),
          content: SelectableText(
            'Source: ${entry.artifactUrl}\nLicense: ${entry.license}\nSHA-256: ${entry.sha256}\nVerified staging only. No prefix activation.',
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const Text('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: const Text('Download and verify'),
            ),
          ],
        ),
      );
      if (confirmed != true || !mounted) return;
    }
    try {
      final task = await widget.client.installComponent(
        entry.key,
        localArchive: archive,
        expectedSha256: entry.sha256,
      );
      if (mounted) setState(() => _installTasks = [..._installTasks, task]);
      await _refreshComponents();
    } catch (error) {
      if (mounted) setState(() => _componentError = error.toString());
    }
  }

  Future<void> _checkCatalogUpdates() async {
    final selected = await showDialog<ComponentEntry>(
      context: context,
      builder: (_) => CatalogUpdatesDialog(client: widget.client),
    );
    if (selected != null && mounted) {
      await _installComponent(selected, local: selected.localOnly);
    }
  }

  Future<void> _downloadCache() async {
    final selected = await showDialog<ComponentEntry>(
      context: context,
      builder: (_) =>
          DownloadCacheDialog(client: widget.client, catalog: _components),
    );
    if (selected != null && mounted) {
      await _installComponent(selected, local: false);
    }
    if (mounted) await _refreshComponents();
  }

  Future<void> _pauseInstall(ComponentTask task) async {
    try {
      await widget.client.pauseInstall(task.id);
      await _refreshComponents();
    } catch (error) {
      if (mounted) setState(() => _componentError = error.toString());
    }
  }

  Future<void> _resumeInstall(ComponentTask task) async {
    final entry = _components
        .where((e) => e.key == task.key && !e.localOnly)
        .firstOrNull;
    if (entry != null) await _installComponent(entry, local: false);
  }

  Future<void> _cancelInstall(ComponentTask task) async {
    try {
      await widget.client.cancelInstall(task.id);
      await _refreshComponents();
    } catch (error) {
      if (mounted) setState(() => _componentError = error.toString());
    }
  }

  bool _dxvkSupportsD3d12(ComponentKey? key) {
    if (key == null) return false;
    final parts = key.version.split('.');
    if (parts.length < 2) return false;
    final major = int.tryParse(parts[0]), minor = int.tryParse(parts[1]);
    return major != null &&
        minor != null &&
        (major > 2 || (major == 2 && minor >= 1));
  }

  Future<void> _selectD3d12(CellarEnvironment environment) async {
    final installed = _components
        .where((c) => c.installed && c.hostCompatible && c.kind == 'vkd3d')
        .toList();
    final compatibleDxvk =
        _components
            .where(
              (c) =>
                  c.installed &&
                  c.hostCompatible &&
                  c.kind == 'dxvk' &&
                  _dxvkSupportsD3d12(c.key),
            )
            .toList()
          ..sort((a, b) => b.key.version.compareTo(a.key.version));
    final dxvk = _dxvkSupportsD3d12(environment.dxvk?.key)
        ? environment.dxvk!.key
        : compatibleDxvk.firstOrNull?.key;
    final choice = await showDialog<_GraphicsChoice>(
      context: context,
      builder: (context) => SimpleDialog(
        title: Text('DirectX 12 · ${environment.name}'),
        children: [
          const Padding(
            padding: EdgeInsets.all(16),
            child: Text(
              'VKD3D-Proton uses DXVK for DXGI. Changes apply next launch; only the selected DLLs are backed up and restored.',
            ),
          ),
          SimpleDialogOption(
            onPressed: () =>
                Navigator.pop(context, const _GraphicsChoice(null)),
            child: Text(
              environment.vkd3d == null
                  ? '✓ Wine D3D12 builtin'
                  : 'Wine D3D12 builtin',
            ),
          ),
          if (dxvk == null)
            const Padding(
              padding: EdgeInsets.all(16),
              child: Text('Install DXVK 2.1 or newer to enable VKD3D-Proton.'),
            ),
          for (final component in installed)
            SimpleDialogOption(
              onPressed: dxvk == null
                  ? null
                  : () =>
                        Navigator.pop(context, _GraphicsChoice(component.key)),
              child: Text(
                '${environment.vkd3d?.key == component.key ? '✓ ' : ''}${component.name}${dxvk != null && dxvk != environment.dxvk?.key ? ' + DXVK ${dxvk.version}' : ''}',
              ),
            ),
        ],
      ),
    );
    if (choice == null || !mounted) return;
    try {
      if (choice.key != null && dxvk != environment.dxvk?.key) {
        await widget.client.selectGraphics(environment.id, dxvk, choice.key);
      } else {
        await widget.client.selectVkd3d(environment.id, choice.key);
      }
      final environments = await widget.client.listEnvironments();
      if (mounted) setState(() => _environments = environments);
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text(error.toString())));
      }
    }
  }

  Future<void> _switchWine(CellarEnvironment environment) async {
    final selected = await showDialog<RuntimeInfo>(
      context: context,
      builder: (context) => SimpleDialog(
        title: Text('Wine runner · ${environment.name}'),
        children: [
          const Padding(
            padding: EdgeInsets.all(16),
            child: Text(
              'Switch without a full snapshot. Wine updates the prefix when you next launch. Switch back whenever Wine is stopped; a runner switch does not revert registry or app data.',
            ),
          ),
          for (final runtime in _runtimes.where(
            (r) => r.id.startsWith('managed-'),
          ))
            SimpleDialogOption(
              onPressed: runtime.id == environment.managedRuntimeId
                  ? null
                  : () => Navigator.pop(context, runtime),
              child: Text(
                '${runtime.id == environment.managedRuntimeId ? '✓ ' : ''}${runtime.name}',
              ),
            ),
        ],
      ),
    );
    if (selected == null || !mounted) return;
    setState(() => _loading = true);
    try {
      await widget.client.switchRunner(environment.id, selected.id);
      if (mounted) await _refresh();
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(content: Text('${selected.name} selected for next launch')),
        );
      }
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text(error.toString())));
      }
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  bool _dxvkSupportsNvapi(ComponentKey? key) {
    if (key == null) return false;
    final parts = key.version.split('.');
    if (parts.length < 2) return false;
    final major = int.tryParse(parts[0]), minor = int.tryParse(parts[1]);
    return major != null &&
        minor != null &&
        (major > 2 || (major == 2 && minor >= 7));
  }

  Future<void> _selectNvapi(CellarEnvironment environment) async {
    final installed = _components
        .where((c) => c.installed && c.hostCompatible && c.kind == 'nvapi')
        .toList();
    final compatibleDxvk =
        _components
            .where(
              (c) =>
                  c.installed &&
                  c.hostCompatible &&
                  c.kind == 'dxvk' &&
                  _dxvkSupportsNvapi(c.key),
            )
            .toList()
          ..sort((a, b) => b.key.version.compareTo(a.key.version));
    final dxvk = _dxvkSupportsNvapi(environment.dxvk?.key)
        ? environment.dxvk!.key
        : compatibleDxvk.firstOrNull?.key;
    final choice = await showDialog<_GraphicsChoice>(
      context: context,
      builder: (context) => SimpleDialog(
        title: Text('DXVK-NVAPI · ${environment.name}'),
        children: [
          const Padding(
            padding: EdgeInsets.all(16),
            child: Text(
              'Optional NVIDIA API compatibility DLLs. Requires DXVK 2.7+. Only x86/x64 DLLs are managed; actual DLSS/Reflex/NVIDIA features require compatible hardware, drivers and other libraries. No GPU spoofing or host layer installation.',
            ),
          ),
          SimpleDialogOption(
            onPressed: () =>
                Navigator.pop(context, const _GraphicsChoice(null)),
            child: Text(
              environment.nvapi == null ? '✓ Disabled' : 'Disable DXVK-NVAPI',
            ),
          ),
          if (dxvk == null)
            const Padding(
              padding: EdgeInsets.all(16),
              child: Text('Install DXVK 2.7 or newer first.'),
            ),
          if (installed.isEmpty)
            const Padding(
              padding: EdgeInsets.all(16),
              child: Text('Install a DXVK-NVAPI version from Components.'),
            ),
          for (final component in installed)
            SimpleDialogOption(
              onPressed: dxvk == null
                  ? null
                  : () =>
                        Navigator.pop(context, _GraphicsChoice(component.key)),
              child: Text(
                '${environment.nvapi?.key == component.key ? '✓ ' : ''}${component.name}${dxvk != null && dxvk != environment.dxvk?.key ? ' + DXVK ${dxvk.version}' : ''}',
              ),
            ),
        ],
      ),
    );
    if (choice == null || !mounted) return;
    try {
      if (choice.key != null && dxvk != environment.dxvk?.key) {
        await widget.client.selectGraphicsStack(
          environment.id,
          dxvk,
          environment.vkd3d?.key,
          choice.key,
        );
      } else {
        await widget.client.selectNvapi(environment.id, choice.key);
      }
      final environments = await widget.client.listEnvironments();
      if (mounted) setState(() => _environments = environments);
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text(error.toString())));
      }
    }
  }

  Future<void> _selectGraphics(CellarEnvironment environment) async {
    final installed = _components
        .where((c) => c.installed && c.hostCompatible && c.kind == 'dxvk')
        .toList();
    final choice = await showDialog<_GraphicsChoice>(
      context: context,
      builder: (context) => SimpleDialog(
        title: Text('Graphics · ${environment.name}'),
        children: [
          const Padding(
            padding: EdgeInsets.all(16),
            child: Text(
              'Changes apply on the next launch. Builtin restores the original DLL files. Each Bottle has its own exact version lock.',
            ),
          ),
          SimpleDialogOption(
            onPressed: () => Navigator.pop(
              context,
              const _GraphicsChoice(null, nvapiSettings: true),
            ),
            child: Text(
              'DXVK-NVAPI settings (${environment.nvapi?.key.version ?? 'disabled'})',
            ),
          ),
          SimpleDialogOption(
            onPressed: () =>
                Navigator.pop(context, const _GraphicsChoice(null)),
            child: Text(
              environment.dxvk == null
                  ? '✓ Wine builtin'
                  : environment.nvapi != null
                  ? (environment.vkd3d != null
                        ? 'Wine builtin (disable DXVK-NVAPI and VKD3D-Proton too)'
                        : 'Wine builtin (disable DXVK-NVAPI too)')
                  : environment.vkd3d != null
                  ? 'Wine builtin (disable VKD3D-Proton too)'
                  : 'Wine builtin',
            ),
          ),
          for (final component in installed)
            SimpleDialogOption(
              onPressed: () =>
                  Navigator.pop(context, _GraphicsChoice(component.key)),
              child: Text(
                '${environment.dxvk?.key == component.key ? '✓ ' : ''}${component.name}${environment.vkd3d != null && !_dxvkSupportsD3d12(component.key) ? ' (disable VKD3D-Proton)' : ''}${environment.nvapi != null && !_dxvkSupportsNvapi(component.key) ? ' (disable DXVK-NVAPI)' : ''}',
              ),
            ),
        ],
      ),
    );
    if (choice == null || !mounted) return;
    if (choice.nvapiSettings) {
      await _selectNvapi(environment);
      return;
    }
    try {
      if (environment.nvapi != null && !_dxvkSupportsNvapi(choice.key)) {
        await widget.client.selectGraphicsStack(
          environment.id,
          choice.key,
          _dxvkSupportsD3d12(choice.key) ? environment.vkd3d?.key : null,
          null,
        );
      } else if (environment.vkd3d != null && !_dxvkSupportsD3d12(choice.key)) {
        await widget.client.selectGraphics(environment.id, choice.key, null);
      } else {
        await widget.client.selectDxvk(environment.id, choice.key);
      }
      final environments = await widget.client.listEnvironments();
      if (mounted) {
        setState(() => _environments = environments);
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: Text('Graphics selection saved for the next launch'),
          ),
        );
      }
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text(error.toString())));
      }
    }
  }

  Future<void> _portableBackup(
    CellarEnvironment? environment, {
    String? initialOperation,
  }) async {
    await showDialog<void>(
      context: context,
      barrierDismissible: false,
      builder: (_) => PortableBackupDialog(
        client: widget.client,
        environment: environment,
        initialOperation: initialOperation,
      ),
    );
    if (mounted) await _refresh();
  }

  Future<void> _snapshots(CellarEnvironment environment) async {
    await showDialog<void>(
      context: context,
      builder: (_) => _SnapshotDialog(
        client: widget.client,
        environment: environment,
        deletionAvailable:
            _host?.capabilities.any(
              (c) => c.feature == "managed_deletion" && c.available,
            ) ==
            true,
        migrationAvailable:
            _host?.capabilities.any(
              (c) => c.feature == 'runner_migration' && c.available,
            ) ==
            true,
      ),
    );
    if (mounted) await _refresh();
  }

  Future<void> _deleteEnvironment(CellarEnvironment environment) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text('Permanently delete ${environment.name}?'),
        content: const Text(
          'All files stored in this managed Bottle, including its installed programs, registry and saved application shortcuts, will be deleted. External drive targets and exported backups are not deleted. Delete any internal snapshots separately first. No automatic backup is created.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: const Text('Permanently delete Bottle'),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted) return;
    setState(() => _loading = true);
    try {
      await widget.client.deleteEnvironment(environment.id, environment.name);
      if (mounted) await _refresh();
    } catch (error) {
      if (mounted) {
        await showDialog<void>(
          context: context,
          builder: (context) => AlertDialog(
            title: const Text('Deletion not confirmed'),
            content: Text(
              '${error.toString()}\n\nRefresh the Bottle list before retrying.',
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(context),
                child: const Text('Close'),
              ),
            ],
          ),
        );
      }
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
      ScaffoldMessenger.of(context)
          .showSnackBar(const SnackBar(content: Text('Bottle created')));
    } catch (error) {
      if (!mounted) return;
      ScaffoldMessenger.of(context)
          .showSnackBar(SnackBar(content: Text(error.toString())));
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  Future<void> _refreshSessions() async {
    if (_polling) return;
    _polling = true;
    try {
      final sessions = await widget.client.listSessions();
      final selected = _logSession;
      final previous = _logs;
      final after = previous == null || previous.entries.isEmpty
          ? 0
          : previous.entries.last.sequence;
      final delta = selected == null || !sessions.any((s) => s.id == selected)
          ? null
          : await widget.client.sessionLogs(selected, after: after);
      final logs = delta == null
          ? null
          : SessionLogs([
              for (final entry in previous?.entries ?? <SessionLogEntry>[])
                if (entry.sequence > delta.droppedBefore) entry,
              ...delta.entries,
            ], delta.droppedBefore);
      if (!mounted) return;
      setState(() {
        _sessions = sessions;
        _sessionError = null;
        if (_logSession == selected && _logs == previous) {
          _logs = logs;
          if (selected != null && !sessions.any((s) => s.id == selected)) {
            _logSession = null;
          }
        }
      });
    } catch (error) {
      // Background polls must not continually open error dialogs.
      if (mounted && _selected == 3) {
        setState(() => _sessionError = error.toString());
      }
    } finally {
      _polling = false;
    }
  }

  String? _sessionError;
  List<RuntimeInfo> _availableRuntimes(CellarEnvironment environment) {
    final runtimes = _runtimes
        .where(
          (runtime) =>
              environment.managedRuntimeId == null ||
              runtime.id == environment.managedRuntimeId,
        )
        .toList();
    final preferred = runtimes.indexWhere(
      (runtime) => runtime.id == environment.preferredRuntimeId,
    );
    if (preferred > 0) runtimes.insert(0, runtimes.removeAt(preferred));
    return runtimes;
  }

  String _runnerLabel(CellarEnvironment environment) {
    if (environment.managedRuntimeId == null) {
      if (environment.defaultRuntimeId == null) {
        return 'Choose runtime on launch';
      }
      final runner = _runtimes
          .where((r) => r.id == environment.defaultRuntimeId)
          .firstOrNull;
      return runner == null
          ? 'Default runner unavailable'
          : 'Default: ${runner.name}';
    }
    final matches = _availableRuntimes(environment);
    return matches.isEmpty
        ? 'Locked runner unavailable'
        : 'Locked: ${matches.first.name}';
  }

  Future<void> _renameEnvironment(CellarEnvironment environment) async {
    final name = await showDialog<String>(
      context: context,
      builder: (_) => _RenameEnvironmentDialog(environment.name),
    );
    if (!mounted || name == null) return;
    try {
      final updated = await widget.client.renameEnvironment(
        environment.id,
        name,
      );
      if (mounted) {
        setState(
          () => _environments = _environments
              .map((e) => e.id == updated.id ? updated : e)
              .toList(),
        );
      }
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text(error.toString())));
      }
    }
  }

  Future<void> _editApplication(CellarApplication application) async {
    final edit = await showDialog<ApplicationEdit>(
      context: context,
      builder: (_) => _EditApplicationDialog(application),
    );
    if (!mounted || edit == null) return;
    try {
      final updated = await widget.client.updateApplication(
        application.id,
        edit,
      );
      if (mounted) {
        setState(
          () => _applications = _applications
              .map((a) => a.id == updated.id ? updated : a)
              .toList(),
        );
      }
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text(error.toString())));
      }
    }
  }

  Future<void> _editEnvironmentSettings(CellarEnvironment environment) async {
    final selection =
        await showDialog<(LaunchSettings, SyncPreference?, String?)>(
          context: context,
          builder: (_) => LaunchSettingsDialog(
            title: 'Launch defaults · ${environment.name}',
            settings: environment.launchSettings,
            sync: environment.sync,
            environment: environment,
            runtimes: _runtimes,
            capabilities: _host?.capabilities ?? const [],
          ),
        );
    if (!mounted || selection == null) return;
    try {
      final updated = await widget.client.setLaunchSettings(
        environment.id,
        selection.$1,
        selection.$2!,
        updateDefaultRunner:
            environment.managedRuntimeId == null &&
            selection.$3 != environment.defaultRuntimeId,
        defaultRuntimeId: selection.$3,
      );
      if (mounted) {
        setState(
          () => _environments = _environments
              .map((item) => item.id == updated.id ? updated : item)
              .toList(),
        );
      }
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text(error.toString())));
      }
    }
  }

  Future<void> _editApplicationSettings(CellarApplication application) async {
    final selection =
        await showDialog<(LaunchSettings, SyncPreference?, String?)>(
          context: context,
          builder: (_) => LaunchSettingsDialog(
            title: 'Launch overrides · ${application.name}',
            settings: application.launch.launchSettings,
            capabilities: _host?.capabilities ?? const [],
          ),
        );
    if (!mounted || selection == null) return;
    try {
      final updated = await widget.client.updateApplicationSettings(
        application.id,
        selection.$1,
      );
      if (mounted) {
        setState(
          () => _applications = _applications
              .map((item) => item.id == updated.id ? updated : item)
              .toList(),
        );
      }
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text(error.toString())));
      }
    }
  }

  Future<void> _launch(
    CellarEnvironment environment, {
    String? initialPath,
  }) async {
    final runtimes = _availableRuntimes(environment);
    if (runtimes.isEmpty) return;
    final selection = await showDialog<(LaunchRequest, String?)>(
      context: context,
      builder: (_) => _LaunchDialog(
        environment,
        runtimes,
        _host?.capabilities ?? const [],
        initialPath: initialPath,
      ),
    );
    if (!mounted || selection == null) return;
    setState(() => _loading = true);
    try {
      if (selection.$2 != null) {
        final application = await widget.client.registerApplication(
          selection.$2!,
          selection.$1,
        );
        if (!mounted) return;
        setState(() {
          _applications = [..._applications, application];
          if (_selectedBottle?.id != environment.id || _selected != 1) {
            _selected = 0;
          }
        });
      } else {
        await _openSession(await widget.client.startSession(selection.$1));
      }
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text(error.toString())));
      }
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  Future<void> _prefixConfiguration(CellarEnvironment environment) async {
    final runtimes = _availableRuntimes(environment);
    if (runtimes.isEmpty) return;
    await showDialog<void>(
      context: context,
      builder: (_) => PrefixConfigDialog(widget.client, environment, runtimes),
    );
  }

  Future<void> _nativeTools(
    CellarEnvironment environment, {
    String? initialMsiPath,
  }) async {
    final runtimes = _availableRuntimes(environment);
    if (runtimes.isEmpty) return;
    final request = await showDialog<NativeToolRequest>(
      context: context,
      builder: (_) => NativeToolsDialog(
        environment,
        runtimes,
        initialMsiPath: initialMsiPath,
      ),
    );
    if (!mounted || request == null) return;
    setState(() => _loading = true);
    try {
      await _openSession(await widget.client.launchTool(request));
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text(error.toString())));
      }
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  Future<void> _chooseOpenEnvironment() async {
    final file = _pendingOpenFile;
    if (file == null || _loading || _environments.isEmpty) return;
    final environment = await showDialog<CellarEnvironment>(
      context: context,
      builder: (context) => SimpleDialog(
        title: const Text('Choose Wine Bottle'),
        children: [
          Padding(padding: const EdgeInsets.all(16), child: Text(file)),
          for (final env in _environments)
            SimpleDialogOption(
              onPressed: _availableRuntimes(env).isEmpty
                  ? null
                  : () => Navigator.pop(context, env),
              child: Text(env.name),
            ),
          SimpleDialogOption(
            onPressed: () => Navigator.pop(context),
            child: const Text('Cancel'),
          ),
        ],
      ),
    );
    if (!mounted || environment == null) return;
    setState(() => _pendingOpenFile = null);
    if (file.toLowerCase().endsWith('.msi')) {
      await _nativeTools(environment, initialMsiPath: file);
    } else {
      await _launch(environment, initialPath: file);
    }
  }

  Future<void> _desktopAction(String action, {String? applicationId}) async {
    final client = widget.client;
    if (client is! DesktopClient) return;
    try {
      final desktop = client as DesktopClient;
      final path = switch (action) {
        'add' => await desktop.addDesktopEntry(applicationId!),
        'remove' => await desktop.removeDesktopEntry(applicationId!),
        'register' => await desktop.registerDesktopManager(),
        'unregister' => await desktop.unregisterDesktopManager(),
        _ => throw ArgumentError(action),
      };
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text('Desktop entry: $path')));
      }
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text(error.toString())));
      }
    }
  }

  Future<void> _openSession(CellarSession session) async {
    if (!mounted) return;
    setState(() {
      _sessions = [..._sessions, session];
      _selected = 3;
      _logSession = session.id;
      _logs = null;
      _sessionError = null;
    });
    await _refreshSessions();
    final environments = await widget.client.listEnvironments();
    if (mounted) setState(() => _environments = environments);
  }

  Future<void> _launchSaved(CellarApplication application) async {
    setState(() => _loading = true);
    try {
      await _openSession(await widget.client.launchApplication(application.id));
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text(error.toString())));
      }
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  Future<void> _removeSaved(CellarApplication application) async {
    try {
      await widget.client.removeApplication(application.id);
      if (mounted) {
        setState(
          () => _applications = _applications
              .where((a) => a.id != application.id)
              .toList(),
        );
      }
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text(error.toString())));
      }
    }
  }

  Future<void> _prefixDiagnostics(String environmentId) async {
    await showDialog<void>(
      context: context,
      builder: (_) => PrefixDiagnosticsDialog(widget.client, environmentId),
    );
    if (mounted) unawaited(_refreshSessions());
  }

  bool get _diagnosticsAvailable =>
      _host?.capabilities.any(
        (c) => c.feature == 'session_diagnostics' && c.available,
      ) ==
      true;

  Future<void> _showWindowsProcesses(CellarSession session) async {
    _probing = true;
    try {
      await showDialog<void>(
        context: context,
        builder: (_) => _WindowsProcessesDialog(widget.client, session.id),
      );
    } finally {
      _probing = false;
      if (mounted) unawaited(_refreshSessions());
    }
  }

  Future<void> _stop(CellarSession session, StopMode mode) async {
    if (mode == StopMode.force) {
      final accepted = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: const Text('Force-stop this Bottle?'),
          content: const Text(
            'This terminates the Wine server for this prefix. Unsaved Windows application data may be lost.',
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const Text('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: const Text('Force-stop Bottle'),
            ),
          ],
        ),
      );
      if (!mounted || accepted != true) return;
    }
    try {
      await widget.client.stopSession(session.id, mode);
      await _refreshSessions();
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text(error.toString())));
      }
    }
  }

  @override
  void dispose() {
    _pollTimer?.cancel();
    _componentSearch.dispose();
    unawaited(widget.client.close());
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      final wide = constraints.maxWidth >= 760;
      final body = _body();
      final hasBottle = _selected == 1 && _selectedBottle != null;
      return PopScope(
        canPop: !hasBottle,
        onPopInvokedWithResult: (didPop, _) {
          if (!didPop && hasBottle) _backToBottles();
        },
        child: Scaffold(
          appBar: AppBar(
            leading: hasBottle
                ? IconButton(
                    tooltip: "All Bottles",
                    icon: const Icon(Icons.arrow_back),
                    onPressed: _backToBottles,
                  )
                : null,
            title: const Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                CellarIconBadge(Icons.wine_bar_rounded, size: 34),
                SizedBox(width: 10),
                Text(
                  'Wine Cellar',
                  style: TextStyle(fontWeight: FontWeight.w600),
                ),
              ],
            ),
            actions: [
              if (_host != null && constraints.maxWidth >= 540)
                Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 16),
                  child: Center(
                    child: CellarStatusPill(
                      '${_host!.platform} · ${_host!.architecture}',
                      icon: Icons.computer,
                    ),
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
                      onDestinationSelected: _selectDestination,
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
                  onDestinationSelected: _selectDestination,
                  destinations: [
                    for (final d in _destinations)
                      NavigationDestination(icon: Icon(d.$1), label: d.$2),
                  ],
                ),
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
    return LayoutBuilder(
      builder: (context, constraints) {
        final padding = constraints.maxWidth > 1240
            ? (constraints.maxWidth - 1200) / 2
            : constraints.maxWidth < 600
            ? 12.0
            : 24.0;
        final theme = Theme.of(context);
        const descriptions = [
          'Your saved Windows applications and launch settings.',
          'Independent Wine prefixes. Open a Bottle to manage its programs and settings.',
          'Verified runners and graphics components, installed only on request.',
          'Running programs, diagnostics and local session history.',
          'Host capabilities and explicit desktop or storage settings.',
        ];
        final bottle = _selected == 1 ? _selectedBottle : null;
        return ListView(
          key: ValueKey(
            bottle == null ? 'destination-$_selected' : 'bottle-${bottle.id}',
          ),
          padding: EdgeInsets.fromLTRB(padding, 22, padding, 24),
          children: [
            if (bottle != null) ...[
              if (_loading) const LinearProgressIndicator(),
              _bottleDetail(bottle),
            ] else ...[
              Text(
                _destinations[_selected].$2,
                style: theme.textTheme.headlineMedium?.copyWith(
                  fontWeight: FontWeight.w700,
                  letterSpacing: -.4,
                ),
              ),
              const SizedBox(height: 4),
              Text(
                descriptions[_selected],
                style: theme.textTheme.bodyMedium?.copyWith(
                  color: theme.colorScheme.onSurfaceVariant,
                ),
              ),
              const SizedBox(height: 18),
              if (_loading) const LinearProgressIndicator(),
              ...switch (_selected) {
                0 => _applicationPanel(),
                1 => _environmentPanel(),
                2 => _componentPanel(),
                3 => _sessionPanel(),
                4 => _hostPanel(),
                _ => <Widget>[],
              },
            ],
          ],
        );
      },
    );
  }

  Future<void> _discoverPrograms([CellarEnvironment? bottle]) async {
    await showDialog<void>(
      context: context,
      builder: (_) => ProgramDiscoveryDialog(
        client: widget.client,
        environments: bottle == null ? _environments : [bottle],
        runtimes: _runtimes,
      ),
    );
    if (mounted) await _refresh();
  }

  List<Widget> _applicationPanel() => [
    const _Notice(
      'Application shortcuts',
      'Save an EXE and launch configuration from a Bottle. Removing a shortcut does not delete the executable or prefix.',
    ),
    if (_host?.capabilities.any(
          (c) => c.feature == 'program_discovery' && c.available,
        ) ==
        true)
      Align(
        alignment: Alignment.centerLeft,
        child: OutlinedButton.icon(
          onPressed: _loading || _environments.isEmpty
              ? null
              : _discoverPrograms,
          icon: const Icon(Icons.search),
          label: const Text('Discover installed programs'),
        ),
      ),
    if (_applications.isEmpty)
      const _Notice(
        'No saved applications',
        'Open a Bottle, choose Run EXE, and use Save shortcut.',
      ),
    for (final app in _applications) _applicationCard(app),
  ];

  Widget _applicationCard(
    CellarApplication app, {
    bool showBottle = true,
  }) => Card(
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ListTile(
          leading: const CellarIconBadge(Icons.apps_rounded),
          title: Text(app.name, style: Theme.of(context).textTheme.titleMedium),
          subtitle: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              if (showBottle)
                Text(
                  _environments
                          .where((env) => env.id == app.launch.environmentId)
                          .firstOrNull
                          ?.name ??
                      'Bottle unavailable',
                ),
              Text(
                app.launch.executable,
                style: Theme.of(context).textTheme.bodySmall,
              ),
            ],
          ),
        ),
        Padding(
          padding: const EdgeInsets.fromLTRB(12, 0, 12, 8),
          child: Wrap(
            spacing: 8,
            runSpacing: 4,
            children: [
              IconButton(
                tooltip: 'Edit shortcut',
                onPressed: _loading ? null : () => _editApplication(app),
                icon: const Icon(Icons.edit_outlined),
              ),
              IconButton(
                tooltip: 'Launch overrides',
                onPressed: _loading
                    ? null
                    : () => _editApplicationSettings(app),
                icon: const Icon(Icons.settings),
              ),
              if (widget.client is DesktopClient && _host?.platform == 'linux')
                PopupMenuButton<String>(
                  tooltip: 'Desktop integration',
                  onSelected: (action) =>
                      _desktopAction(action, applicationId: app.id),
                  itemBuilder: (_) => const [
                    PopupMenuItem(
                      value: 'add',
                      child: Text('Add desktop entry'),
                    ),
                    PopupMenuItem(
                      value: 'remove',
                      child: Text('Remove desktop entry'),
                    ),
                  ],
                ),
              IconButton(
                tooltip: 'Remove shortcut',
                onPressed: () => _removeSaved(app),
                icon: const Icon(Icons.delete_outline),
              ),
              FilledButton.tonalIcon(
                onPressed: _loading ? null : () => _launchSaved(app),
                icon: const Icon(Icons.play_arrow),
                label: const Text('Launch'),
              ),
            ],
          ),
        ),
      ],
    ),
  );

  List<Widget> _environmentPanel() => [
    if (_pendingOpenFile != null)
      Card(
        child: ListTile(
          title: const Text('File to open in Wine'),
          subtitle: Text(_pendingOpenFile!),
          trailing: Wrap(
            children: [
              TextButton(
                onPressed: _loading || _environments.isEmpty
                    ? null
                    : _chooseOpenEnvironment,
                child: const Text('Choose Bottle'),
              ),
              IconButton(
                tooltip: 'Dismiss file',
                onPressed: () => setState(() => _pendingOpenFile = null),
                icon: const Icon(Icons.close),
              ),
            ],
          ),
        ),
      ),
    Wrap(
      spacing: 8,
      runSpacing: 8,
      crossAxisAlignment: WrapCrossAlignment.center,
      children: [
        CellarStatusPill(
          '${_environments.length} Bottles',
          icon: Icons.folder_open_outlined,
        ),
        if (_host?.capabilities.any(
              (c) => c.feature == 'portable_backups' && c.available,
            ) ==
            true) ...[
          OutlinedButton.icon(
            onPressed: _loading ? null : () => _portableBackup(null),
            icon: const Icon(Icons.file_download),
            label: const Text('Import backup'),
          ),
          const SizedBox(width: 8),
        ],
        FilledButton.icon(
          onPressed: _loading ? null : _create,
          icon: const Icon(Icons.add),
          label: const Text('New Bottle'),
        ),
      ],
    ),
    const SizedBox(height: 16),
    const _Notice(
      'Development preview',
      'Wine prefixes initialize on first launch. Wine programs can access host resources; a prefix is not a security sandbox. Only run trusted EXEs.',
    ),
    if (_environments.isEmpty)
      const _Notice(
        'Your cellar is empty',
        'Create a Bottle to organize a future Windows application.',
      ),
    for (final bottle in _environments)
      BottleListCard(
        bottle: bottle,
        runner: _runnerLabel(bottle),
        running: _bottleRunning(bottle),
        programCount: _bottlePrograms(bottle).length,
        onOpen: () => _openBottle(bottle),
      ),
  ];

  bool _supports(String feature) =>
      _host?.capabilities.any((c) => c.feature == feature && c.available) ==
      true;

  int _bottleRunning(CellarEnvironment bottle) => _sessions
      .where(
        (session) =>
            session.environmentId == bottle.id && !session.state.terminal,
      )
      .length;
  List<CellarApplication> _bottlePrograms(CellarEnvironment bottle) =>
      _applications
          .where((app) => app.launch.environmentId == bottle.id)
          .toList();

  Widget _bottleDetail(CellarEnvironment bottle) {
    final running = _bottleRunning(bottle);
    final programs = _bottlePrograms(bottle);
    final idle = !_loading && running == 0;
    final ready = !_loading && _availableRuntimes(bottle).isNotEmpty;
    final configuration = BottleActionGroup('Configuration', [
      BottleAction(
        'Launch defaults',
        'Default runner, performance, synchronization and launch options',
        Icons.settings_outlined,
        _loading ? null : () => _editEnvironmentSettings(bottle),
      ),
      if (bottle.managedRuntimeId != null)
        BottleAction(
          'Switch Wine runner',
          _runnerLabel(bottle),
          Icons.swap_horiz,
          idle ? () => _switchWine(bottle) : null,
        ),
      BottleAction(
        'Graphics',
        'DXVK ${bottle.dxvk?.key.version ?? "builtin"} · NVAPI ${bottle.nvapi?.key.version ?? "disabled"}',
        Icons.tune,
        _loading ? null : () => _selectGraphics(bottle),
      ),
      BottleAction(
        'DirectX 12',
        'VKD3D-Proton ${bottle.vkd3d?.key.version ?? "builtin"}',
        Icons.sports_esports_outlined,
        _loading ? null : () => _selectD3d12(bottle),
      ),
      BottleAction(
        'Prefix drives and fonts',
        'Drive mappings, Windows directories and fonts',
        Icons.folder_open_outlined,
        idle && ready ? () => _prefixConfiguration(bottle) : null,
      ),
    ]);
    final tools = BottleActionGroup('Tools', [
      BottleAction(
        'Wine tools',
        'Winecfg, registry editor, installer and other utilities',
        Icons.build_outlined,
        ready ? () => _nativeTools(bottle) : null,
      ),
      if (_diagnosticsAvailable)
        BottleAction(
          'Prefix diagnostics',
          'Inspect interrupted sessions and recover idle prefixes',
          Icons.monitor_heart_outlined,
          _loading ? null : () => _prefixDiagnostics(bottle.id),
        ),
    ]);
    final maintenance = BottleActionGroup('Maintenance', [
      BottleAction(
        'Rename Bottle',
        'Change the display name without moving files',
        Icons.edit_outlined,
        _loading ? null : () => _renameEnvironment(bottle),
      ),
      if (_supports('snapshots'))
        BottleAction(
          'Snapshots',
          'Create or restore manual snapshots and manage versions',
          Icons.history,
          idle ? () => _snapshots(bottle) : null,
        ),
      if (_supports('portable_backups')) ...[
        BottleAction(
          'Export backup',
          'Archive prefix data or export configuration',
          Icons.file_upload,
          idle ? () => _portableBackup(bottle) : null,
        ),
        BottleAction(
          'Duplicate Bottle',
          'Create an independent copy',
          Icons.copy_outlined,
          idle
              ? () => _portableBackup(bottle, initialOperation: 'duplicate')
              : null,
        ),
      ],
      if (_supports('managed_deletion'))
        BottleAction(
          'Delete Bottle',
          'Permanently remove this prefix and its shortcuts',
          Icons.delete_outline,
          idle ? () => _deleteEnvironment(bottle) : null,
          destructive: true,
        ),
    ]);

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Card(
          child: Padding(
            padding: const EdgeInsets.all(20),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    CellarIconBadge(bottleIcon(bottle.template), size: 60),
                    const SizedBox(width: 16),
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            bottle.name,
                            style: Theme.of(context).textTheme.headlineMedium
                                ?.copyWith(fontWeight: FontWeight.w700),
                          ),
                          const SizedBox(height: 8),
                          Wrap(
                            spacing: 8,
                            runSpacing: 6,
                            children: [
                              CellarStatusPill(bottle.template.label),
                              CellarStatusPill(_runnerLabel(bottle)),
                              CellarStatusPill(
                                running == 0 ? 'Stopped' : '$running running',
                                positive: running > 0,
                              ),
                            ],
                          ),
                        ],
                      ),
                    ),
                  ],
                ),
                const SizedBox(height: 18),
                Wrap(
                  spacing: 8,
                  runSpacing: 8,
                  children: [
                    FilledButton.icon(
                      onPressed: ready ? () => _launch(bottle) : null,
                      icon: const Icon(Icons.play_arrow),
                      label: const Text('Run EXE'),
                    ),
                    if (running > 0)
                      OutlinedButton.icon(
                        onPressed: () => setState(() => _selected = 3),
                        icon: const Icon(Icons.monitor_heart_outlined),
                        label: const Text('View sessions'),
                      ),
                  ],
                ),
              ],
            ),
          ),
        ),
        Row(
          children: [
            Expanded(
              child: Text(
                'Programs',
                style: Theme.of(context).textTheme.titleLarge
                    ?.copyWith(fontWeight: FontWeight.w600),
              ),
            ),
          ],
        ),
        const SizedBox(height: 8),
        if (_supports('program_discovery'))
          Align(
            alignment: Alignment.centerLeft,
            child: OutlinedButton.icon(
              onPressed: _loading ? null : () => _discoverPrograms(bottle),
              icon: const Icon(Icons.search),
              label: const Text('Discover installed programs'),
            ),
          ),
        if (programs.isEmpty)
          const _Notice(
            'No saved programs',
            'Run an EXE and save a shortcut, or discover installed programs in this Bottle.',
          ),
        for (final program in programs)
          _applicationCard(program, showBottle: false),
        LayoutBuilder(
          builder: (context, constraints) {
            if (constraints.maxWidth < 760) {
              return Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [configuration, tools, maintenance],
              );
            }
            return Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [configuration, tools],
                  ),
                ),
                const SizedBox(width: 16),
                Expanded(child: maintenance),
              ],
            );
          },
        ),
      ],
    );
  }

  List<ComponentEntry> get _visibleComponents {
    final query = _componentSearch.text.trim().toLowerCase();
    return _components.where((entry) {
      if (_componentKind != 'all' && entry.kind != _componentKind) return false;
      if (_installedOnly && !entry.installed) return false;
      return query.isEmpty ||
          '${entry.name} ${entry.provider} ${entry.key.version}'
              .toLowerCase()
              .contains(query);
    }).toList();
  }

  List<Widget> _componentPanel() => [
    const _Notice(
      'Verified component catalog',
      'Downloads stay in immutable version directories. Choose DXVK and DXVK-NVAPI in Graphics, VKD3D-Proton in DirectX 12, or a managed Wine runner. Small graphics changes never create a full prefix snapshot.',
    ),
    Align(
      alignment: Alignment.centerLeft,
      child: Wrap(
        spacing: 8,
        children: [
          FilledButton.tonalIcon(
            onPressed: _importComponent,
            icon: const Icon(Icons.add),
            label: const Text('Import manifest'),
          ),
          FilledButton.tonalIcon(
            onPressed: _importLocalRunner,
            icon: const Icon(Icons.file_open),
            label: const Text('Import local Wine runner'),
          ),
          FilledButton.tonalIcon(
            onPressed: _componentStorage,
            icon: const Icon(Icons.storage),
            label: const Text('Storage & removal'),
          ),
          FilledButton.tonalIcon(
            onPressed: _checkCatalogUpdates,
            icon: const Icon(Icons.update),
            label: const Text('Check catalog updates'),
          ),
          FilledButton.tonalIcon(
            onPressed: _downloadCache,
            icon: const Icon(Icons.download_outlined),
            label: const Text('Download cache'),
          ),
        ],
      ),
    ),
    if (_installTasks.isNotEmpty) ...[
      const SizedBox(height: 12),
      Text('Transfers', style: Theme.of(context).textTheme.titleMedium),
      const SizedBox(height: 6),
    ],
    for (final task in _installTasks.reversed)
      Card(
        child: Padding(
          padding: const EdgeInsets.all(12),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text('${task.key.id} ${task.key.version} · ${task.phase}'),
              if (!task.status.terminal)
                LinearProgressIndicator(
                  value: task.totalBytes != null && task.totalBytes! > 0
                      ? (task.bytesProcessed / task.totalBytes!).clamp(0.0, 1.0)
                      : null,
                ),
              if (task.error != null) Text(task.error!),
              if (task.payloadPath != null) SelectableText(task.payloadPath!),
              if (task.phase == 'downloading' && task.totalBytes != null)
                TextButton(
                  onPressed: () => _pauseInstall(task),
                  child: const Text('Pause download'),
                ),
              if (task.status == InstallStatus.paused)
                TextButton(
                  onPressed:
                      _installTasks.any(
                        (t) => t.key == task.key && !t.status.terminal,
                      )
                      ? null
                      : () => _resumeInstall(task),
                  child: const Text('Resume download'),
                ),
              if (!task.status.terminal)
                TextButton(
                  onPressed: () => _cancelInstall(task),
                  child: const Text('Cancel installation'),
                ),
            ],
          ),
        ),
      ),
    if (_componentError != null) Text(_componentError!),
    if (_components.isNotEmpty) ...[
      const SizedBox(height: 12),
      TextField(
        key: const ValueKey('component-search'),
        controller: _componentSearch,
        onChanged: (_) => setState(() {}),
        decoration: InputDecoration(
          labelText: 'Search components',
          prefixIcon: const Icon(Icons.search),
          suffixIcon: _componentSearch.text.isEmpty
              ? null
              : IconButton(
                  tooltip: 'Clear component search',
                  onPressed: () => setState(_componentSearch.clear),
                  icon: const Icon(Icons.close),
                ),
        ),
      ),
      const SizedBox(height: 8),
      Wrap(
        spacing: 8,
        runSpacing: 4,
        crossAxisAlignment: WrapCrossAlignment.center,
        children: [
          for (final kind in const [
            ('all', 'All types'),
            ('runner', 'Runners'),
            ('dxvk', 'DXVK'),
            ('vkd3d', 'D3D12'),
            ('nvapi', 'NVAPI'),
          ])
            ChoiceChip(
              label: Text(kind.$2),
              selected: _componentKind == kind.$1,
              onSelected: (_) => setState(() => _componentKind = kind.$1),
            ),
          FilterChip(
            label: const Text('Installed only'),
            selected: _installedOnly,
            onSelected: (selected) => setState(() => _installedOnly = selected),
          ),
          Text(
            '${_visibleComponents.length} versions',
            style: Theme.of(context).textTheme.labelMedium,
          ),
        ],
      ),
      const SizedBox(height: 12),
      if (_visibleComponents.isEmpty)
        const _Notice(
          'No matching components',
          'Try another filter or import a trusted manifest.',
        ),
    ],
    for (final entry in _visibleComponents)
      Card(
        child: Padding(
          padding: const EdgeInsets.all(12),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  CellarIconBadge(
                    entry.kind == 'runner'
                        ? Icons.terminal
                        : Icons.layers_outlined,
                    size: 38,
                  ),
                  const SizedBox(width: 10),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          entry.name,
                          style: Theme.of(context).textTheme.titleMedium
                              ?.copyWith(fontWeight: FontWeight.w600),
                        ),
                        const SizedBox(height: 3),
                        Text(
                          '${entry.provider} · ${entry.license} · ${entry.key.os}/${entry.key.arch}/${entry.key.abi}',
                          style: Theme.of(context).textTheme.bodySmall,
                        ),
                      ],
                    ),
                  ),
                ],
              ),
              const SizedBox(height: 8),
              if (entry.localOnly) const Text('Local archive only'),
              if (entry.hostDependency != null)
                Text(
                  entry.hostDependency!,
                  style: TextStyle(color: Theme.of(context).colorScheme.error),
                ),
              if (entry.sizeBytes != null)
                Text(
                  'Archive: ${(entry.sizeBytes! / (1024 * 1024)).toStringAsFixed(1)} MiB',
                ),
              if (entry.installed) ...[
                const CellarStatusPill(
                  'Verified · staged',
                  icon: Icons.verified_outlined,
                  positive: true,
                ),
                if (entry.kind == 'dxvk' ||
                    entry.kind == 'vkd3d' ||
                    entry.kind == 'nvapi' ||
                    entry.kind == 'runner')
                  Wrap(
                    spacing: 8,
                    children: [
                      if (!entry.localOnly)
                        TextButton(
                          onPressed:
                              _installTasks.any(
                                (t) => t.key == entry.key && !t.status.terminal,
                              )
                              ? null
                              : () => _installComponent(entry, local: false),
                          child: const Text('Reverify'),
                        ),
                      TextButton(
                        onPressed:
                            _installTasks.any(
                              (t) => t.key == entry.key && !t.status.terminal,
                            )
                            ? null
                            : () => _installComponent(entry, local: true),
                        child: const Text('Reverify local archive'),
                      ),
                    ],
                  ),
              ] else if (!entry.hostCompatible)
                const CellarStatusPill(
                  'Incompatible host target',
                  icon: Icons.warning_amber_outlined,
                  warning: true,
                )
              else
                Wrap(
                  spacing: 8,
                  children: [
                    if (!entry.localOnly)
                      FilledButton(
                        onPressed:
                            _installTasks.any(
                              (t) => t.key == entry.key && !t.status.terminal,
                            )
                            ? null
                            : () => _installComponent(entry, local: false),
                        child: const Text('Download'),
                      ),
                    TextButton(
                      onPressed:
                          _installTasks.any(
                            (t) => t.key == entry.key && !t.status.terminal,
                          )
                          ? null
                          : () => _installComponent(entry, local: true),
                      child: const Text('Install local archive'),
                    ),
                  ],
                ),
            ],
          ),
        ),
      ),
    ..._runtimePanel(),
  ];

  List<Widget> _runtimePanel() => [
    const _Notice(
      'Wine runtimes',
      'System Wine and installed managed versions. Managed runners check integrity and host loader compatibility before launch.',
    ),
    if (_runtimes.isEmpty)
      const _Notice(
        'No Wine executable found',
        'Install a managed Wine runner from the catalog or install Wine on your host.',
      ),
    for (final runtime in _runtimes)
      Card(
        child: ListTile(
          leading: const CellarIconBadge(Icons.terminal),
          title: Text(runtime.name),
          subtitle: SelectableText(runtime.executable),
        ),
      ),
  ];

  List<Widget> _sessionPanel() => [
    const _Notice(
      'Wine sessions',
      'Live sessions and bounded local history. An interrupted record means its manager did not record an exit; Wine may still be active. Host PID metrics and Windows process IDs are separate.',
    ),
    if (_sessionError != null) Text(_sessionError!),
    if (_sessions.isEmpty)
      const _Notice('No sessions', 'Launch an EXE from Bottles.'),
    for (final session in _sessions)
      Card(
        child: Padding(
          padding: const EdgeInsets.all(12),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                session.executable,
                style: Theme.of(context).textTheme.titleMedium,
              ),
              const SizedBox(height: 7),
              CellarStatusPill(
                '${session.state.name} · ${session.runtimeId}',
                icon: session.state.terminal
                    ? Icons.history
                    : Icons.play_circle_outline,
                positive:
                    session.state == SessionStatus.running ||
                    (session.exitCode == 0),
                warning:
                    session.state == SessionStatus.failed ||
                    session.state == SessionStatus.interrupted,
              ),
              if (session.exitCode != null)
                Text('Exit code: ${session.exitCode}'),
              if (session.error != null) Text(session.error!),
              for (final process in session.processes)
                Text(
                  '${process.role} · Linux PID ${process.pid} ${_metrics(process.cpuMillis, process.rssBytes)}',
                ),
              Wrap(
                spacing: 8,
                children: [
                  TextButton(
                    onPressed: () {
                      setState(() {
                        _logSession = session.id;
                        _logs = null;
                      });
                      unawaited(_refreshSessions());
                    },
                    child: const Text('View logs'),
                  ),
                  if (_diagnosticsAvailable)
                    TextButton(
                      onPressed: () =>
                          _prefixDiagnostics(session.environmentId),
                      child: const Text('Prefix diagnostics'),
                    ),
                  if (session.state == SessionStatus.running)
                    TextButton(
                      onPressed: () => _showWindowsProcesses(session),
                      child: const Text('Windows processes'),
                    ),
                  if (!session.state.terminal) ...[
                    TextButton(
                      onPressed: () => _stop(session, StopMode.graceful),
                      child: const Text('End Bottle'),
                    ),
                    TextButton(
                      onPressed: () => _stop(session, StopMode.force),
                      child: const Text('Force-stop Bottle'),
                    ),
                  ],
                ],
              ),
              if (_logSession == session.id && _logs != null) ...[
                if (_logs!.droppedBefore > 0)
                  const Text('Earlier log entries were discarded.'),
                SelectableText(
                  _logs!.entries
                      .map((e) => '[${e.source}/${e.stream}] ${e.text}')
                      .join('\n'),
                ),
              ],
            ],
          ),
        ),
      ),
  ];

  List<Widget> _hostPanel() => [
    if (widget.client is DesktopClient && _host?.platform == 'linux')
      Card(
        child: ListTile(
          title: const Text('File manager integration'),
          subtitle: const Text(
            'Register Wine Cellar in Open With for local EXE and MSI files. Does not change default associations.',
          ),
          trailing: Wrap(
            children: [
              TextButton(
                onPressed: () => _desktopAction('register'),
                child: const Text('Register'),
              ),
              TextButton(
                onPressed: () => _desktopAction('unregister'),
                child: const Text('Unregister'),
              ),
            ],
          ),
        ),
      ),
    if (widget.client is StorageDirectoryClient)
      Card(
        child: ListTile(
          title: const Text('Storage directories'),
          subtitle: const Text(
            'Open a separate library on a selected local directory; never moves current data.',
          ),
          trailing: OutlinedButton(
            onPressed: () => showDialog<void>(
              context: context,
              builder: (_) => StorageDirectoryDialog(
                client: widget.client as StorageDirectoryClient,
              ),
            ),
            child: const Text('Choose directory'),
          ),
        ),
      ),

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
      padding: const EdgeInsets.all(16),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const CellarIconBadge(Icons.info_outline, size: 36),
          const SizedBox(width: 12),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  title,
                  style: Theme.of(context).textTheme.titleMedium
                      ?.copyWith(fontWeight: FontWeight.w600),
                ),
                const SizedBox(height: 4),
                Text(
                  description,
                  style: Theme.of(context).textTheme.bodyMedium?.copyWith(
                    color: Theme.of(context).colorScheme.onSurfaceVariant,
                  ),
                ),
              ],
            ),
          ),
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
    title: const Text('New Bottle'),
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

class _RenameEnvironmentDialog extends StatefulWidget {
  const _RenameEnvironmentDialog(this.name);
  final String name;
  @override
  State<_RenameEnvironmentDialog> createState() =>
      _RenameEnvironmentDialogState();
}

class _RenameEnvironmentDialogState extends State<_RenameEnvironmentDialog> {
  final _form = GlobalKey<FormState>();
  late final _name = TextEditingController(text: widget.name);
  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const Text('Rename Bottle'),
    content: Form(
      key: _form,
      child: TextFormField(
        controller: _name,
        decoration: const InputDecoration(labelText: 'Bottle name'),
        validator: _validateEditName,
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
            Navigator.pop(context, _name.text.trim());
          }
        },
        child: const Text('Save'),
      ),
    ],
  );
}

String? _validateEditName(String? value) {
  final name = value?.trim() ?? '';
  return name.isEmpty ||
          name.runes.length > 80 ||
          name.runes.any((r) => r <= 31 || (r >= 127 && r <= 159))
      ? 'Enter a name of 1–80 characters without control characters'
      : null;
}

class _EditApplicationDialog extends StatefulWidget {
  const _EditApplicationDialog(this.application);
  final CellarApplication application;
  @override
  State<_EditApplicationDialog> createState() => _EditApplicationDialogState();
}

class _EditApplicationDialogState extends State<_EditApplicationDialog> {
  final _form = GlobalKey<FormState>();
  late final _name = TextEditingController(text: widget.application.name);
  late final _path = TextEditingController(
    text: widget.application.launch.executable,
  );
  late final _debug = TextEditingController(
    text: widget.application.launch.wineDebug ?? '',
  );
  late final _args = widget.application.launch.arguments
      .map((arg) => TextEditingController(text: arg))
      .toList();
  late var _display = widget.application.launch.display;
  @override
  void dispose() {
    _name.dispose();
    _path.dispose();
    _debug.dispose();
    for (final arg in _args) {
      arg.dispose();
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const Text('Edit shortcut'),
    content: SizedBox(
      width: 460,
      child: SingleChildScrollView(
        child: Form(
          key: _form,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              TextFormField(
                controller: _name,
                decoration: const InputDecoration(labelText: 'Shortcut name'),
                validator: _validateEditName,
              ),
              const SizedBox(height: 16),
              TextFormField(
                controller: _path,
                decoration: const InputDecoration(
                  labelText: 'Absolute EXE path',
                ),
                validator: (value) =>
                    value == widget.application.launch.executable ||
                        (value != null &&
                            value.startsWith('/') &&
                            value.toLowerCase().endsWith('.exe'))
                    ? null
                    : 'Enter an absolute .exe path',
              ),
              const SizedBox(height: 16),
              DropdownButtonFormField<DisplayPreference>(
                initialValue: _display,
                decoration: const InputDecoration(labelText: 'Display backend'),
                items: const [
                  DropdownMenuItem(
                    value: DisplayPreference.auto,
                    child: Text('Auto · prefer Wayland'),
                  ),
                  DropdownMenuItem(
                    value: DisplayPreference.wayland,
                    child: Text('Native Wayland'),
                  ),
                  DropdownMenuItem(
                    value: DisplayPreference.x11,
                    child: Text('X11 compatibility'),
                  ),
                ],
                onChanged: (value) {
                  if (value != null) setState(() => _display = value);
                },
              ),
              const SizedBox(height: 16),
              TextFormField(
                controller: _debug,
                decoration: const InputDecoration(
                  labelText: 'WINEDEBUG (optional)',
                ),
              ),
              const SizedBox(height: 16),
              const Text('Arguments'),
              const Text(
                'Each field is one literal argument. Spaces, quotes and empty arguments are preserved.',
              ),
              for (var index = 0; index < _args.length; index++)
                Row(
                  key: ObjectKey(_args[index]),
                  children: [
                    Expanded(
                      child: TextFormField(
                        controller: _args[index],
                        minLines: 1,
                        maxLines: 3,
                        decoration: InputDecoration(
                          labelText: 'Argument ${index + 1}',
                        ),
                      ),
                    ),
                    IconButton(
                      tooltip: 'Remove argument ${index + 1}',
                      icon: const Icon(Icons.remove_circle_outline),
                      onPressed: () {
                        final removed = _args[index];
                        setState(() => _args.removeAt(index));
                        WidgetsBinding.instance.addPostFrameCallback(
                          (_) => removed.dispose(),
                        );
                      },
                    ),
                  ],
                ),
              TextButton.icon(
                onPressed: _args.length >= 128
                    ? null
                    : () => setState(() => _args.add(TextEditingController())),
                icon: const Icon(Icons.add),
                label: const Text('Add argument'),
              ),
              const Text(
                'Runner, Bottle and dedicated launch overrides stay unchanged.',
              ),
            ],
          ),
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
            Navigator.pop(
              context,
              ApplicationEdit(
                name: _name.text.trim(),
                executable: _path.text,
                arguments: _args.map((arg) => arg.text).toList(),
                wineDebug: _debug.text.isEmpty ? null : _debug.text,
                display: _display,
              ),
            );
          }
        },
        child: const Text('Save'),
      ),
    ],
  );
}

class _LaunchDialog extends StatefulWidget {
  const _LaunchDialog(
    this.environment,
    this.runtimes,
    this.capabilities, {
    this.initialPath,
  });
  final String? initialPath;
  final CellarEnvironment environment;
  final List<RuntimeInfo> runtimes;
  final List<Capability> capabilities;
  @override
  State<_LaunchDialog> createState() => _LaunchDialogState();
}

class _LaunchDialogState extends State<_LaunchDialog> {
  final _form = GlobalKey<FormState>();
  late final _path = TextEditingController(text: widget.initialPath);
  final _args = TextEditingController();
  final _debug = TextEditingController();
  final _shortcut = TextEditingController();
  late String _runtime = widget.runtimes.first.id;
  DisplayPreference _display = DisplayPreference.auto;
  LaunchSettings _settings = const LaunchSettings();
  Future<void> _advanced() async {
    final selection =
        await showDialog<(LaunchSettings, SyncPreference?, String?)>(
          context: context,
          builder: (_) => LaunchSettingsDialog(
            title: 'Launch overrides',
            settings: _settings,
            capabilities: widget.capabilities,
          ),
        );
    if (mounted && selection != null) setState(() => _settings = selection.$1);
  }

  @override
  void dispose() {
    _path.dispose();
    _args.dispose();
    _debug.dispose();
    _shortcut.dispose();
    super.dispose();
  }

  LaunchRequest _request() => LaunchRequest(
    environmentId: widget.environment.id,
    runtimeId: _runtime,
    executable: _path.text,
    arguments: _args.text.isEmpty ? [] : _args.text.split('\n'),
    wineDebug: _debug.text.isEmpty ? null : _debug.text,
    display: _display,
    launchSettings: _settings,
  );

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: Text('Run EXE · ${widget.environment.name}'),
    content: SizedBox(
      width: 460,
      child: SingleChildScrollView(
        child: Form(
          key: _form,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              DropdownButtonFormField<String>(
                initialValue: _runtime,
                decoration: const InputDecoration(labelText: 'Wine runtime'),
                items: [
                  for (final runtime in widget.runtimes)
                    DropdownMenuItem(
                      value: runtime.id,
                      child: Text(runtime.name),
                    ),
                ],
                onChanged: (value) {
                  if (value != null) setState(() => _runtime = value);
                },
              ),
              if (_runtime.startsWith('managed-'))
                const Padding(
                  padding: EdgeInsets.only(top: 8),
                  child: Text(
                    'Managed Wine binds to a fresh prefix on first launch. Create a new Bottle to try another version; automatic migration is not supported.',
                  ),
                ),
              const SizedBox(height: 16),
              DropdownButtonFormField<DisplayPreference>(
                initialValue: _display,
                decoration: const InputDecoration(labelText: 'Display backend'),
                items: const [
                  DropdownMenuItem(
                    value: DisplayPreference.auto,
                    child: Text('Auto · prefer Wayland'),
                  ),
                  DropdownMenuItem(
                    value: DisplayPreference.wayland,
                    child: Text('Native Wayland'),
                  ),
                  DropdownMenuItem(
                    value: DisplayPreference.x11,
                    child: Text('X11 compatibility'),
                  ),
                ],
                onChanged: (value) {
                  if (value != null) setState(() => _display = value);
                },
              ),
              const SizedBox(height: 16),
              TextFormField(
                controller: _path,
                decoration: const InputDecoration(
                  labelText: 'Absolute EXE path',
                ),
                validator: (value) =>
                    value != null &&
                        value.startsWith('/') &&
                        value.toLowerCase().endsWith('.exe')
                    ? null
                    : 'Enter an absolute .exe path',
              ),
              const SizedBox(height: 16),
              TextFormField(
                controller: _args,
                minLines: 2,
                maxLines: 5,
                decoration: const InputDecoration(
                  labelText: 'Arguments (one per line)',
                ),
              ),
              const SizedBox(height: 16),
              TextFormField(
                controller: _debug,
                decoration: const InputDecoration(
                  labelText: 'WINEDEBUG (optional)',
                ),
              ),
              const SizedBox(height: 16),
              OutlinedButton.icon(
                onPressed: _advanced,
                icon: const Icon(Icons.settings),
                label: const Text('Advanced launch settings'),
              ),
              const SizedBox(height: 16),
              TextFormField(
                controller: _shortcut,
                decoration: const InputDecoration(
                  labelText: 'Shortcut name (optional)',
                ),
                onChanged: (_) => setState(() {}),
              ),
            ],
          ),
        ),
      ),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: const Text('Cancel'),
      ),
      TextButton(
        onPressed: _shortcut.text.trim().isEmpty
            ? null
            : () {
                if (_form.currentState!.validate()) {
                  Navigator.pop<(LaunchRequest, String?)>(context, (
                    _request(),
                    _shortcut.text.trim(),
                  ));
                }
              },
        child: const Text('Save shortcut'),
      ),
      FilledButton(
        onPressed: () {
          if (_form.currentState!.validate()) {
            Navigator.pop<(LaunchRequest, String?)>(context, (
              _request(),
              null,
            ));
          }
        },
        child: const Text('Launch'),
      ),
    ],
  );
}

String _metrics(int? cpuMillis, int? rssBytes) {
  final values = <String>[
    if (cpuMillis != null) 'CPU ${(cpuMillis / 1000).toStringAsFixed(2)}s',
    if (rssBytes != null)
      'RAM ${(rssBytes / (1024 * 1024)).toStringAsFixed(1)} MiB',
  ];
  return values.isEmpty ? '' : '· ${values.join(' · ')}';
}

class _WindowsProcessesDialog extends StatefulWidget {
  const _WindowsProcessesDialog(this.client, this.sessionId);
  final CellarClient client;
  final String sessionId;
  @override
  State<_WindowsProcessesDialog> createState() =>
      _WindowsProcessesDialogState();
}

class _WindowsProcessesDialogState extends State<_WindowsProcessesDialog> {
  bool _loading = true;
  List<WindowsProcess> _processes = [];
  String? _error;
  @override
  void initState() {
    super.initState();
    unawaited(_refresh());
  }

  Future<void> _refresh() async {
    setState(() => _loading = true);
    try {
      final processes = await widget.client.windowsProcesses(widget.sessionId);
      if (mounted) {
        setState(() {
          _processes = processes;
          _error = null;
        });
      }
    } catch (error) {
      if (mounted) setState(() => _error = error.toString());
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  Future<void> _terminate(WindowsProcess process) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text('Terminate ${process.name}?'),
        content: Text('Windows PID ${process.pid}. Unsaved data may be lost.'),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: const Text('Terminate'),
          ),
        ],
      ),
    );
    if (!mounted || confirmed != true || process.creationTime == null) return;
    try {
      await widget.client.terminateWindowsProcess(
        widget.sessionId,
        process.pid,
        process.creationTime!,
      );
      if (mounted) await _refresh();
    } catch (error) {
      if (mounted) setState(() => _error = error.toString());
    }
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const Text('Windows processes'),
    content: SizedBox(
      width: 620,
      height: 440,
      child: Column(
        children: [
          const Text(
            'Prefix-local Windows PIDs. CPU is cumulative time; RAM is working set when available.',
          ),
          if (_loading) const LinearProgressIndicator(),
          if (_error != null) Text(_error!),
          Expanded(
            child: ListView(
              children: [
                for (final process in _processes)
                  ListTile(
                    title: Text(process.name),
                    subtitle: Text(
                      'Windows PID ${process.pid} ${_metrics(process.cpuMillis, process.rssBytes)}',
                    ),
                    trailing: TextButton(
                      onPressed:
                          process.canTerminate &&
                              process.creationTime != null &&
                              !_loading
                          ? () => _terminate(process)
                          : null,
                      child: const Text('Terminate'),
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
        onPressed: _loading ? null : _refresh,
        child: const Text('Refresh'),
      ),
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: const Text('Close'),
      ),
    ],
  );
}

class _PathDialog extends StatefulWidget {
  const _PathDialog({
    required this.title,
    required this.label,
    required this.description,
  });
  final String title, label, description;
  @override
  State<_PathDialog> createState() => _PathDialogState();
}

class _PathDialogState extends State<_PathDialog> {
  final _path = TextEditingController();
  final _form = GlobalKey<FormState>();
  @override
  void dispose() {
    _path.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: Text(widget.title),
    content: SizedBox(
      width: 460,
      child: Form(
        key: _form,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(widget.description),
            const SizedBox(height: 16),
            TextFormField(
              controller: _path,
              decoration: InputDecoration(labelText: widget.label),
              validator: (value) => value != null && value.startsWith('/')
                  ? null
                  : 'Enter an absolute path',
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
            Navigator.pop(context, _path.text);
          }
        },
        child: const Text('Continue'),
      ),
    ],
  );
}

class _GraphicsChoice {
  const _GraphicsChoice(this.key, {this.nvapiSettings = false});
  final ComponentKey? key;
  final bool nvapiSettings;
}

class _SnapshotDialog extends StatefulWidget {
  const _SnapshotDialog({
    required this.client,
    required this.environment,
    required this.migrationAvailable,
    required this.deletionAvailable,
  });
  final CellarClient client;
  final CellarEnvironment environment;
  final bool migrationAvailable;
  final bool deletionAvailable;
  @override
  State<_SnapshotDialog> createState() => _SnapshotDialogState();
}

class _SnapshotDialogState extends State<_SnapshotDialog> {
  final _name = TextEditingController();
  bool _requireReflink = false;
  String? _incrementalBase;
  Timer? _timer;
  List<PrefixSnapshot> _snapshots = [];
  List<SnapshotTask> _tasks = [];
  late CellarEnvironment _environment = widget.environment;
  List<RuntimeInfo> _runtimes = [];
  String? _targetRuntime;
  List<RuntimeInfo> get _migrationTargets => _runtimes
      .where(
        (r) =>
            r.id.startsWith('managed-') &&
            r.id != _environment.managedRuntimeId,
      )
      .toList();
  String _runtimeName(String? id) {
    if (id == null) return 'System Wine';
    return _runtimes.where((r) => r.id == id).firstOrNull?.name ??
        'Unavailable managed runner';
  }

  bool _requesting = false, _refreshing = false, _initial = true;
  String? _error;
  bool get _busy => _requesting || _tasks.any((task) => !task.status.terminal);

  @override
  void initState() {
    super.initState();
    unawaited(_refresh());
    _timer = Timer.periodic(
      const Duration(seconds: 1),
      (_) => unawaited(_refresh()),
    );
  }

  @override
  void dispose() {
    _timer?.cancel();
    _name.dispose();
    super.dispose();
  }

  Future<void> _refresh() async {
    if (_refreshing) return;
    _refreshing = true;
    try {
      final tasks = await widget.client.listSnapshotTasks();
      final snapshots = await widget.client.listSnapshots(
        widget.environment.id,
      );
      final environments = await widget.client.listEnvironments();
      final runtimes = await widget.client.listRuntimes();
      if (mounted) {
        setState(() {
          _tasks = tasks;
          _snapshots = snapshots;
          if (!_snapshots.any(
            (s) => s.id == _incrementalBase && !s.pendingRecovery,
          )) {
            _incrementalBase = null;
          }
          _environment =
              environments
                  .where((e) => e.id == widget.environment.id)
                  .firstOrNull ??
              _environment;
          _runtimes = runtimes;
          if (!_migrationTargets.any((r) => r.id == _targetRuntime)) {
            _targetRuntime = _migrationTargets.firstOrNull?.id;
          }
          _initial = false;
        });
      }
    } catch (e) {
      if (mounted) {
        setState(() {
          _initial = false;
          _error = e.toString();
        });
      }
    } finally {
      _refreshing = false;
    }
  }

  Future<void> _submit(Future<SnapshotTask> Function() operation) async {
    if (_busy) return;
    setState(() {
      _requesting = true;
      _error = null;
    });
    try {
      final task = await operation();
      if (mounted) {
        setState(() {
          _tasks = [..._tasks, task];
          if (task.operation == SnapshotOperation.create) {
            _name.clear();
          }
        });
      }
      await _refresh();
    } catch (e) {
      if (mounted) setState(() => _error = e.toString());
    } finally {
      if (mounted) setState(() => _requesting = false);
    }
  }

  Future<void> _deleteSnapshot(PrefixSnapshot snapshot) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text('Permanently delete ${snapshot.name}?'),
        content: Text(
          'Only this internal snapshot of ${widget.environment.name} will be deleted. The current Bottle, other snapshots and exported backups remain unchanged. You cannot restore this snapshot after deletion.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: const Text('Permanently delete snapshot'),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted || _busy) return;
    setState(() {
      _requesting = true;
      _error = null;
    });
    try {
      await widget.client.deleteSnapshot(widget.environment.id, snapshot.id);
      await _refresh();
    } catch (e) {
      if (mounted) setState(() => _error = e.toString());
    } finally {
      if (mounted) setState(() => _requesting = false);
    }
  }

  Future<void> _restore(PrefixSnapshot snapshot) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text('Restore ${snapshot.name}?'),
        content: Text(
          'The stopped prefix is replaced only after verification. Its current contents are retained as a separate recovery snapshot. External drive targets are not restored.'
          '\n\nRecorded runner: ${_runtimeName(snapshot.managedRuntimeId)}'
          '${snapshot.managedRuntimeId != _environment.managedRuntimeId ? ' (the runner will also roll back)' : ''}',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: const Text('Restore and keep recovery'),
          ),
        ],
      ),
    );
    if (confirmed == true && mounted) {
      await _submit(
        () => widget.client.restoreSnapshot(widget.environment.id, snapshot.id),
      );
    }
  }

  Future<void> _migrate() async {
    final target = _targetRuntime;
    if (target == null || _busy) return;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text('Migrate to ${_runtimeName(target)}?'),
        content: const Text(
          'Wine updates and tests the isolated prefix copy first. The old version and data remain as a recovery snapshot. Application compatibility is not guaranteed, especially when downgrading; use Restore to roll back. Linux bubblewrap is required.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: const Text('Migrate and keep recovery'),
          ),
        ],
      ),
    );
    if (confirmed == true && mounted) {
      await _submit(
        () => widget.client.migrateRunner(widget.environment.id, target),
      );
    }
  }

  String _size(int bytes) =>
      '${(bytes / (1024 * 1024)).toStringAsFixed(1)} MiB';

  @override
  Widget build(BuildContext context) {
    final tasks = _tasks
        .where((task) => task.environmentId == widget.environment.id)
        .toList();
    return AlertDialog(
      title: Text('Snapshots · ${widget.environment.name}'),
      content: SizedBox(
        width: 520,
        child: SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              const Text(
                'Stop Wine and external programs using this prefix first. Snapshots keep prefix data, Wine binding and graphics state; external symlink targets are not copied. Restoring keeps the current data as a recovery copy.',
              ),
              const SizedBox(height: 14),
              TextField(
                controller: _name,
                enabled: !_busy,
                maxLength: 80,
                decoration: const InputDecoration(labelText: 'Snapshot name'),
              ),
              if (_snapshots.any((s) => !s.pendingRecovery))
                DropdownButtonFormField<String>(
                  key: ValueKey(_incrementalBase ?? ''),
                  initialValue: _incrementalBase ?? '',
                  decoration: const InputDecoration(
                    labelText: 'Incremental snapshot base (optional)',
                  ),
                  items: [
                    const DropdownMenuItem(
                      value: '',
                      child: Text('No incremental base'),
                    ),
                    for (final snapshot in _snapshots.where(
                      (s) => !s.pendingRecovery,
                    ))
                      DropdownMenuItem(
                        value: snapshot.id,
                        child: Text(snapshot.name),
                      ),
                  ],
                  onChanged: _busy
                      ? null
                      : (value) => setState(() {
                          _incrementalBase = value == null || value.isEmpty
                              ? null
                              : value;
                          if (_incrementalBase != null) _requireReflink = false;
                        }),
                ),
              if (_incrementalBase != null)
                const Text(
                  'Reuses unchanged file data from the verified internal snapshot. Stored snapshot files must not be edited manually. The base may be deleted later; the new snapshot remains restorable.',
                ),
              CheckboxListTile(
                value: _requireReflink,
                title: const Text('Require copy-on-write snapshot'),
                subtitle: const Text(
                  'Only succeeds when the filesystem can clone file data without duplicating extents. Normal snapshots fall back to a byte copy.',
                ),
                onChanged: _busy || _incrementalBase != null
                    ? null
                    : (value) =>
                          setState(() => _requireReflink = value ?? false),
              ),
              FilledButton.icon(
                onPressed: _busy || _initial
                    ? null
                    : () {
                        final name = _name.text.trim();
                        if (name.isEmpty) {
                          setState(() => _error = 'Enter a snapshot name');
                          return;
                        }
                        unawaited(
                          _submit(
                            () => widget.client.createSnapshot(
                              widget.environment.id,
                              name,
                              requireReflink: _requireReflink,
                              incrementalBase: _incrementalBase,
                            ),
                          ),
                        );
                      },
                icon: const Icon(Icons.save_outlined),
                label: const Text('Create snapshot'),
              ),
              if (_environment.managedRuntimeId != null) ...[
                const Divider(),
                Text(
                  'Current runner: ${_runtimeName(_environment.managedRuntimeId)}',
                ),
                if (!widget.migrationAvailable)
                  const Text(
                    'Install Linux bubblewrap to enable safe runner migration.',
                  )
                else if (_migrationTargets.isEmpty)
                  const Text('Install another managed runner to migrate.')
                else ...[
                  DropdownButtonFormField<String>(
                    key: ValueKey(_environment.managedRuntimeId),
                    initialValue: _targetRuntime,
                    decoration: const InputDecoration(
                      labelText: 'Target Wine version',
                    ),
                    items: _migrationTargets
                        .map(
                          (r) => DropdownMenuItem(
                            value: r.id,
                            child: Text(r.name),
                          ),
                        )
                        .toList(),
                    onChanged: _busy
                        ? null
                        : (value) => setState(() => _targetRuntime = value),
                  ),
                  FilledButton.tonalIcon(
                    onPressed: _busy || _targetRuntime == null
                        ? null
                        : _migrate,
                    icon: const Icon(Icons.swap_horiz),
                    label: const Text('Migrate Wine'),
                  ),
                ],
              ],
              if (_initial || _busy) const LinearProgressIndicator(),
              if (_error != null)
                Text(
                  _error!,
                  style: TextStyle(color: Theme.of(context).colorScheme.error),
                ),
              if (tasks.isNotEmpty) ...[
                const SizedBox(height: 8),
                Text(
                  '${tasks.last.operation.name} · ${tasks.last.status.name} · ${tasks.last.phase} · ${_size(tasks.last.bytesProcessed)}',
                ),
                if (tasks.last.deduplicatedBytes > 0)
                  Text(
                    'Unchanged file data reused: ${_size(tasks.last.deduplicatedBytes)} (logical size)',
                  ),

                if (tasks.last.error != null) Text(tasks.last.error!),
                if (!tasks.last.status.terminal)
                  TextButton(
                    onPressed: () async {
                      try {
                        await widget.client.cancelSnapshot(tasks.last.id);
                        await _refresh();
                      } catch (e) {
                        if (mounted) setState(() => _error = e.toString());
                      }
                    },
                    child: const Text('Cancel operation'),
                  ),
              ],
              const Divider(),
              if (_snapshots.isEmpty && !_initial)
                const Text('No snapshots yet.'),
              for (final snapshot in _snapshots)
                ListTile(
                  contentPadding: EdgeInsets.zero,
                  title: Text(snapshot.name),
                  subtitle: Text(
                    '${_size(snapshot.logicalBytes)} · ${DateTime.fromMillisecondsSinceEpoch(snapshot.createdUnixMs).toLocal()}\n'
                    '${_runtimeName(snapshot.managedRuntimeId)} · ${snapshot.dxvk == null ? 'Wine builtin' : 'DXVK ${snapshot.dxvk!.key.version}'}'
                    ' · ${snapshot.vkd3d == null ? 'D3D12 builtin' : 'VKD3D-Proton ${snapshot.vkd3d!.key.version}'}'
                    ' · ${snapshot.nvapi == null ? 'NVAPI disabled' : 'DXVK-NVAPI ${snapshot.nvapi!.key.version}'}'
                    '${snapshot.pendingRecovery ? ' · interrupted recovery, verify before use' : ''}',
                  ),
                  trailing: Wrap(
                    children: [
                      TextButton(
                        onPressed: _busy ? null : () => _restore(snapshot),
                        child: const Text('Restore'),
                      ),
                      if (widget.deletionAvailable)
                        IconButton(
                          tooltip: 'Delete snapshot',
                          onPressed: _busy || snapshot.pendingRecovery
                              ? null
                              : () => _deleteSnapshot(snapshot),
                          icon: const Icon(Icons.delete_outline),
                        ),
                    ],
                  ),
                ),
            ],
          ),
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('Close'),
        ),
      ],
    );
  }
}
