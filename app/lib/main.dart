// SPDX-License-Identifier: GPL-3.0-only
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:dynamic_color/dynamic_color.dart';

import 'package:material_ui/material_ui.dart';

import 'cellar_icons.dart';

import 'cellar_localizations.dart';

import 'cellar_theme.dart';
import 'session_diagnostics.dart';
import 'cellar_expressive.dart';
import 'pocketnt_panel.dart';
import 'core/pocketnt_client.dart';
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
import 'dependency_dialog.dart';
import 'core/dependency_client.dart';
import 'program_icons.dart';
import 'exe_path_field.dart';
import 'storage_directory_dialog.dart';

Future<void> main(List<String> args) async {
  WidgetsFlutterBinding.ensureInitialized();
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
  final languageStore = UiLanguageStore.standard();
  final language = await languageStore.read();
  runApp(
    CellarApp(
      languageStore: languageStore,
      initialLanguage: language,
      client: StdioCellarClient(dataDirectory: dataDirectory),
      openedFile: openedFile,
    ),
  );
}

class CellarApp extends StatefulWidget {
  const CellarApp({
    super.key,
    required this.client,
    this.openedFile,
    this.initialLanguage = UiLanguage.system,
    this.languageStore,
  });
  final CellarClient client;
  final String? openedFile;
  final UiLanguage initialLanguage;
  final UiLanguageStore? languageStore;

  @override
  State<CellarApp> createState() => _CellarAppState();
}

class _CellarAppState extends State<CellarApp> {
  late UiLanguage _language = widget.initialLanguage;

  Future<void> _changeLanguage(UiLanguage language) async {
    await widget.languageStore?.write(language);
    if (mounted) setState(() => _language = language);
  }

  @override
  Widget build(BuildContext context) => DynamicColorBuilder(
    builder: (light, dark) => MaterialApp(
      title: 'Wine Cellar',
      debugShowCheckedModeBanner: false,
      theme: cellarTheme(Brightness.light, systemScheme: light),
      darkTheme: cellarTheme(Brightness.dark, systemScheme: dark),
      locale: _language.locale,
      supportedLocales: CellarStrings.supportedLocales,
      localizationsDelegates: const [
        CellarStrings.delegate,
        ...GlobalMaterialLocalizations.delegates,
      ],
      home: CellarHome(
        client: widget.client,
        openedFile: widget.openedFile,
        language: _language,
        onLanguageChanged: _changeLanguage,
      ),
    ),
  );
}

const _destinations = [
  (CellarIcons.appsRounded, 'Library'),
  (CellarIcons.scienceOutlined, 'Bottles'),
  (CellarIcons.buildOutlined, 'Components'),
  (CellarIcons.monitorHeartOutlined, 'Sessions'),
  (CellarIcons.settingsOutlined, 'Settings'),
];

class CellarHome extends StatefulWidget {
  const CellarHome({
    super.key,
    required this.client,
    this.openedFile,
    this.language = UiLanguage.system,
    this.onLanguageChanged,
  });
  final UiLanguage language;
  final Future<void> Function(UiLanguage)? onLanguageChanged;
  final CellarClient client;
  final String? openedFile;

  @override
  State<CellarHome> createState() => _CellarHomeState();
}

enum _EngineView { wine, pocketNt }

enum _ApplicationOrder { name, recent, bottle }

class _CellarHomeState extends State<CellarHome> {
  int _selected = 1;
  String? _bottleId;
  _EngineView _engineView = _EngineView.wine;
  final _bottleSearch = TextEditingController();
  final _pocketNtPanelKey = GlobalKey();
  CellarEnvironment? get _selectedBottle =>
      _environments.where((e) => e.id == _bottleId).firstOrNull;

  void _selectDestination(int index) => setState(() {
    _selected = index;
    _sessionBottleId = null;
    if (index == 1) _bottleId = null;
    _forgetSessionDetails();
  });

  void _openBottle(CellarEnvironment bottle) => setState(() {
    _selected = 1;
    _bottleId = bottle.id;
    _engineView = _EngineView.wine;
    _forgetSessionDetails();
  });

  void _backToBottles() => setState(() => _bottleId = null);

  bool _loading = true;
  String? _error;
  HostInfo? _host;
  List<CellarEnvironment> _environments = [];
  List<RuntimeInfo> _runtimes = [];
  List<CellarSession> _sessions = [];
  List<CellarApplication> _applications = [];
  final _applicationSearch = TextEditingController();
  _ApplicationOrder _applicationOrder = _ApplicationOrder.name;
  int _applicationIconRevision = 0;
  List<ComponentEntry> _components = [];
  List<ComponentTask> _installTasks = [];
  bool _componentPolling = false;
  String? _componentError;
  bool _storageDialogOpen = false;
  final _componentSearch = TextEditingController();
  String _componentKind = 'all';
  bool _installedOnly = false;

  String? _sessionBottleId;
  List<CellarSession> get _visibleSessions => _sessionBottleId == null
      ? _sessions
      : _sessions.where((s) => s.environmentId == _sessionBottleId).toList();
  String? _sessionId;
  CellarSession? get _selectedSession =>
      _sessions.where((s) => s.id == _sessionId).firstOrNull;

  String? _logSession;
  SessionLogs? _logs;
  bool _showRawLogs = false;
  Timer? _pollTimer;
  Future<void>? _sessionPoll;
  int _sessionGeneration = 0;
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
      if (!_loading &&
          !_probing &&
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
    final sessionGeneration = ++_sessionGeneration;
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
        if (sessionGeneration == _sessionGeneration) {
          _sessions = sessions;
          if (_sessionId != null && _selectedSession == null) {
            _forgetSessionDetails();
          }
        }
        _applications = applications;
        _applicationIconRevision++;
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
        () => _componentError = context.tr(
          'Select the matching local archive; this runner has no download URL.',
        ),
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
          description: context.tr(
            'Only the archive matching SHA-256 {0} will be accepted.',
            [entry.sha256],
          ),
        ),
      );
      if (archive == null || !mounted) return;
    } else {
      final confirmed = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: Text(context.tr("Download {0}?", [entry.name])),
          content: SelectableText(
            context.tr(
              "Source: {0}\nLicense: {1}\nSHA-256: {2}\nVerified staging only. No prefix activation.",
              [entry.artifactUrl, entry.license, entry.sha256],
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: Text(context.tr("Cancel")),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: Text(context.tr("Download and verify")),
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
        title: Text(context.tr("DirectX 12 · {0}", [environment.name])),
        children: [
          Padding(
            padding: EdgeInsets.all(16),
            child: Text(
              context.tr(
                "VKD3D-Proton uses DXVK for DXGI. Changes apply next launch; only the selected DLLs are backed up and restored.",
              ),
            ),
          ),
          SimpleDialogOption(
            onPressed: () =>
                Navigator.pop(context, const _GraphicsChoice(null)),
            child: Text(
              environment.vkd3d == null
                  ? context.tr("✓ Wine D3D12 builtin")
                  : context.tr("Wine D3D12 builtin"),
            ),
          ),
          if (dxvk == null)
            Padding(
              padding: EdgeInsets.all(16),
              child: Text(
                context.tr("Install DXVK 2.1 or newer to enable VKD3D-Proton."),
              ),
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
        showOperationError(context, error);
      }
    }
  }

  Future<void> _switchWine(CellarEnvironment environment) async {
    final selected = await showDialog<RuntimeInfo>(
      context: context,
      builder: (context) => SimpleDialog(
        title: Text(context.tr("Wine runner · {0}", [environment.name])),
        children: [
          Padding(
            padding: EdgeInsets.all(16),
            child: Text(
              context.tr(
                "Switch without a full snapshot. Wine updates the prefix when you next launch. Switch back whenever Wine is stopped; a runner switch does not revert registry or app data.",
              ),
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
          SnackBar(
            content: Text(
              context.tr("{0} selected for next launch", [selected.name]),
            ),
          ),
        );
      }
    } catch (error) {
      if (mounted) {
        showOperationError(context, error);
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
        title: Text(context.tr("DXVK-NVAPI · {0}", [environment.name])),
        children: [
          Padding(
            padding: EdgeInsets.all(16),
            child: Text(
              context.tr(
                "Optional NVIDIA API compatibility DLLs. Requires DXVK 2.7+. Only x86/x64 DLLs are managed; actual DLSS/Reflex/NVIDIA features require compatible hardware, drivers and other libraries. No GPU spoofing or host layer installation.",
              ),
            ),
          ),
          SimpleDialogOption(
            onPressed: () =>
                Navigator.pop(context, const _GraphicsChoice(null)),
            child: Text(
              environment.nvapi == null
                  ? context.tr("✓ Disabled")
                  : context.tr("Disable DXVK-NVAPI"),
            ),
          ),
          if (dxvk == null)
            Padding(
              padding: EdgeInsets.all(16),
              child: Text(context.tr("Install DXVK 2.7 or newer first.")),
            ),
          if (installed.isEmpty)
            Padding(
              padding: EdgeInsets.all(16),
              child: Text(
                context.tr("Install a DXVK-NVAPI version from Components."),
              ),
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
        showOperationError(context, error);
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
        title: Text(context.tr("Graphics · {0}", [environment.name])),
        children: [
          Padding(
            padding: EdgeInsets.all(16),
            child: Text(
              context.tr(
                "Changes apply on the next launch. Builtin restores the original DLL files. Each Bottle has its own exact version lock.",
              ),
            ),
          ),
          SimpleDialogOption(
            onPressed: () => Navigator.pop(
              context,
              const _GraphicsChoice(null, nvapiSettings: true),
            ),
            child: Text(
              context.tr("DXVK-NVAPI settings ({0})", [
                environment.nvapi?.key.version ?? 'disabled',
              ]),
            ),
          ),
          SimpleDialogOption(
            onPressed: () =>
                Navigator.pop(context, const _GraphicsChoice(null)),
            child: Text(
              environment.dxvk == null
                  ? context.tr("✓ Wine builtin")
                  : environment.nvapi != null
                  ? (environment.vkd3d != null
                        ? 'Wine builtin (disable DXVK-NVAPI and VKD3D-Proton too)'
                        : 'Wine builtin (disable DXVK-NVAPI too)')
                  : environment.vkd3d != null
                  ? context.tr("Wine builtin (disable VKD3D-Proton too)")
                  : context.tr("Wine builtin"),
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
          SnackBar(
            content: Text(
              context.tr("Graphics selection saved for the next launch"),
            ),
          ),
        );
      }
    } catch (error) {
      if (mounted) {
        showOperationError(context, error);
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
        title: Text(context.tr("Permanently delete {0}?", [environment.name])),
        content: Text(
          context.tr(
            "All files stored in this managed Bottle, including its installed programs, registry and saved application shortcuts, will be deleted. External drive targets and exported backups are not deleted. Delete any internal snapshots separately first. No automatic backup is created.",
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(context.tr("Cancel")),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(context.tr("Permanently delete Bottle")),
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
            title: Text(context.tr("Deletion not confirmed")),
            content: Text(
              context.tr("{0}\n\nRefresh the Bottle list before retrying.", [
                error.toString(),
              ]),
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(context),
                child: Text(context.tr("Close")),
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
          .showSnackBar(SnackBar(content: Text(context.tr("Bottle created"))));
    } catch (error) {
      if (!mounted) return;
      showOperationError(context, error);
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  // A forced refresh follows a user action and must see a response newer than
  // any background poll already in flight. The generation also prevents
  // older results from dropping the newly selected session or log cursor.
  Future<void> _refreshSessions({bool force = false}) async {
    if (force) _sessionGeneration++;
    final active = _sessionPoll;
    if (active != null) {
      if (!force) return;
      await active;
      if (!mounted) return;
    }
    final newer = _sessionPoll;
    if (newer != null) {
      await newer;
      return;
    }
    final generation = _sessionGeneration;
    final poll = _pollSessions(generation);
    _sessionPoll = poll;
    try {
      await poll;
    } finally {
      if (identical(_sessionPoll, poll)) _sessionPoll = null;
    }
  }

  Future<void> _pollSessions(int generation) async {
    final selected = _logSession;
    final previous = _logs;
    var fetchingLogs = false;
    try {
      final sessions = await widget.client.listSessions();
      if (!mounted || generation != _sessionGeneration) return;
      final after = previous == null || previous.entries.isEmpty
          ? 0
          : previous.entries.last.sequence;
      fetchingLogs = selected != null && sessions.any((s) => s.id == selected);
      final delta = fetchingLogs
          ? await widget.client.sessionLogs(selected, after: after)
          : null;
      final logs = delta == null
          ? null
          : SessionLogs([
              for (final entry in previous?.entries ?? <SessionLogEntry>[])
                if (entry.sequence > delta.droppedBefore) entry,
              for (final entry in delta.entries)
                if (entry.sequence > after) entry,
            ], delta.droppedBefore);
      if (!mounted || generation != _sessionGeneration) return;
      setState(() {
        _sessions = sessions;
        _sessionError = null;
        if (_sessionId != null && _selectedSession == null) {
          _forgetSessionDetails();
        }
        if (_logSession == selected && _logs == previous) {
          _logs = logs;
          if (selected != null && !sessions.any((s) => s.id == selected)) {
            _logSession = null;
          }
        }
      });
    } catch (error) {
      // A stale poll is not allowed to replace the newer selection's status.
      if (mounted &&
          generation == _sessionGeneration &&
          _selected == 3 &&
          (!fetchingLogs || _logSession == selected)) {
        setState(() => _sessionError = error.toString());
      }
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
        return context.tr('Choose runtime on launch');
      }
      final runner = _runtimes
          .where((r) => r.id == environment.defaultRuntimeId)
          .firstOrNull;
      return runner == null
          ? context.tr('Default runner unavailable')
          : context.tr('Default: {0}', [runner.name]);
    }
    final matches = _availableRuntimes(environment);
    return matches.isEmpty
        ? context.tr('Locked runner unavailable')
        : context.tr('Locked: {0}', [matches.first.name]);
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
        showOperationError(context, error);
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
        showOperationError(context, error);
      }
    }
  }

  Future<void> _editEnvironmentSettings(CellarEnvironment environment) async {
    final selection =
        await showDialog<(LaunchSettings, SyncPreference?, String?)>(
          context: context,
          builder: (_) => LaunchSettingsDialog(
            title: context.tr('Launch defaults · {0}', [environment.name]),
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
        showOperationError(context, error);
      }
    }
  }

  Future<void> _editApplicationSettings(CellarApplication application) async {
    final selection =
        await showDialog<(LaunchSettings, SyncPreference?, String?)>(
          context: context,
          builder: (_) => LaunchSettingsDialog(
            title: context.tr('Launch overrides · {0}', [application.name]),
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
        showOperationError(context, error);
      }
    }
  }

  Future<void> _launch(
    CellarEnvironment environment, {
    String? initialPath,
    bool shortcutOnly = false,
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
        shortcutOnly: shortcutOnly,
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
        showOperationError(context, error);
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
        showOperationError(context, error);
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
        title: Text(context.tr("Choose Wine Bottle")),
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
            child: Text(context.tr("Cancel")),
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
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(content: Text(context.tr("Desktop entry: {0}", [path]))),
        );
      }
    } catch (error) {
      if (mounted) {
        showOperationError(context, error);
      }
    }
  }

  Future<void> _openSession(CellarSession session) async {
    if (!mounted) return;
    setState(() {
      _sessions = [..._sessions.where((s) => s.id != session.id), session];
      _selected = 3;
      _sessionBottleId = null;
      _forgetSessionDetails();
      _sessionError = null;
    });
    await _refreshSessions(force: true);
    final environments = await widget.client.listEnvironments();
    if (mounted) setState(() => _environments = environments);
  }

  Future<void> _launchSaved(CellarApplication application) async {
    setState(() => _loading = true);
    try {
      await _openSession(await widget.client.launchApplication(application.id));
    } catch (error) {
      if (mounted) {
        showOperationError(context, error);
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
        showOperationError(context, error);
      }
    }
  }

  Future<void> _prefixDiagnostics(String environmentId) async {
    await showDialog<void>(
      context: context,
      builder: (_) => PrefixDiagnosticsDialog(widget.client, environmentId),
    );
    if (mounted) unawaited(_refreshSessions(force: true));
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
      if (mounted) unawaited(_refreshSessions(force: true));
    }
  }

  Future<void> _stop(CellarSession session, StopMode mode) async {
    if (mode == StopMode.force) {
      final accepted = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: Text(context.tr("Force-stop this Bottle?")),
          content: Text(
            context.tr(
              "This terminates the Wine server for this prefix. Unsaved Windows application data may be lost.",
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: Text(context.tr("Cancel")),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: Text(context.tr("Force-stop Bottle")),
            ),
          ],
        ),
      );
      if (!mounted || accepted != true) return;
    }
    try {
      await widget.client.stopSession(session.id, mode);
      await _refreshSessions(force: true);
    } catch (error) {
      if (mounted) {
        showOperationError(context, error);
      }
    }
  }

  @override
  void dispose() {
    _pollTimer?.cancel();
    _componentSearch.dispose();
    _bottleSearch.dispose();
    _applicationSearch.dispose();
    unawaited(widget.client.close());
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      final wide = constraints.maxWidth >= 760;
      final body = _body();
      final hasBottle = _selected == 1 && _selectedBottle != null;
      final hasSession = _selected == 3 && _selectedSession != null;
      return PopScope(
        canPop: !hasBottle && !hasSession,
        onPopInvokedWithResult: (didPop, _) {
          if (didPop) return;
          if (hasBottle) _backToBottles();
          if (hasSession) _backToSessions();
        },
        child: Scaffold(
          appBar: AppBar(
            toolbarHeight: wide ? 66 : 68,
            leading: hasBottle
                ? IconButton(
                    tooltip: context.tr("All Bottles"),
                    icon: const CellarIcon(CellarIcons.arrowBack),
                    onPressed: _backToBottles,
                  )
                : hasSession
                ? IconButton(
                    tooltip: context.tr("All sessions"),
                    icon: const CellarIcon(CellarIcons.arrowBack),
                    onPressed: _backToSessions,
                  )
                : null,
            title: const Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                CellarIconBadge(
                  CellarIcons.wineBarRounded,
                  size: 38,
                  emphasized: true,
                ),
                SizedBox(width: 10),
                Flexible(
                  child: Text(
                    'Wine Cellar',
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(fontSize: 22, fontWeight: FontWeight.w500),
                  ),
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
                      icon: CellarIcons.computer,
                    ),
                  ),
                ),
              IconButton(
                tooltip: context.tr("Refresh"),
                onPressed: _loading ? null : _refresh,
                icon: const CellarIcon(CellarIcons.refresh),
              ),
            ],
          ),
          body: wide
              ? Row(
                  children: [
                    CellarExpressiveNavigation(
                      rail: true,
                      expanded: constraints.maxWidth >= 960,
                      selectedIndex: _selected,
                      onSelected: _selectDestination,
                      destinations: [
                        for (final d in _destinations) (d.$1, context.tr(d.$2)),
                      ],
                    ),
                    Expanded(child: body),
                  ],
                )
              : Material(
                  color: Theme.of(context).colorScheme.surface,
                  borderRadius: const BorderRadius.vertical(
                    top: Radius.circular(28),
                  ),
                  clipBehavior: Clip.antiAlias,
                  child: body,
                ),
          bottomNavigationBar: wide
              ? null
              : CellarExpressiveNavigation(
                  rail: false,
                  selectedIndex: _selected,
                  onSelected: _selectDestination,
                  destinations: [
                    for (final d in _destinations) (d.$1, context.tr(d.$2)),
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
              const CellarIcon(CellarIcons.errorOutline, size: 40),
              const SizedBox(height: 12),
              Text(context.tr("Unable to connect to the core")),
              CompactSessionError(_error!),
              const SizedBox(height: 12),
              FilledButton(
                onPressed: _refresh,
                child: Text(context.tr("Retry")),
              ),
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
            ? 16.0
            : 24.0;
        final theme = Theme.of(context);
        const descriptions = [
          'Your saved Windows applications and launch settings.',
          'Independent environments for your Windows applications.',
          'Verified runners and graphics components, installed only on request.',
          'Running programs, diagnostics and local session history.',
          'Host capabilities and explicit desktop or storage settings.',
        ];
        final bottle = _selected == 1 ? _selectedBottle : null;
        final session = _selected == 3 ? _selectedSession : null;
        if (_selected == 1 &&
            bottle == null &&
            _engineView == _EngineView.pocketNt &&
            _pocketNtAvailable) {
          final wide = constraints.maxWidth >= 980;
          final panel = PocketNtPanel(
            key: _pocketNtPanelKey,
            client: widget.client as PocketNtClient,
            embedded: true,
            showEmbeddedHeader: !wide,
            engineSelector: wide ? null : _engineSelector(),
          );
          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (wide) _wideBottleHeader(),
              // Preserve the running provider's widget state on resize.
              Expanded(key: const ValueKey('pocketnt-provider'), child: panel),
            ],
          );
        }
        if (_selected == 1 && constraints.maxWidth >= 980) {
          return _wideBottleWorkspace(bottle);
        }
        return ListView(
          key: ValueKey(
            bottle != null
                ? 'bottle-${bottle.id}'
                : session != null
                ? 'session-detail-${session.id}'
                : 'destination-$_selected',
          ),
          padding: EdgeInsets.fromLTRB(padding, 22, padding, 24),
          children: [
            if (bottle != null) ...[
              if (_loading) const LinearProgressIndicator(),
              _bottleDetail(bottle),
            ] else if (session != null) ...[
              ..._sessionDetail(session),
            ] else ...[
              Text(
                context.tr(_destinations[_selected].$2),
                style: theme.textTheme.headlineMedium?.copyWith(
                  fontWeight: FontWeight.w700,
                  letterSpacing: -.65,
                ),
              ),
              const SizedBox(height: 4),
              Text(
                context.tr(descriptions[_selected]),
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

  // Keep engine navigation in the same position across desktop providers.
  Widget _wideBottleHeader() {
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.fromLTRB(24, 16, 24, 8),
      child: Row(
        children: [
          Expanded(
            child: Text(
              context.tr('Bottles'),
              style: theme.textTheme.headlineMedium?.copyWith(
                fontWeight: FontWeight.w700,
                letterSpacing: -.65,
              ),
            ),
          ),
          if (_pocketNtAvailable) _engineSelector(),
        ],
      ),
    );
  }

  /// Keep the selected Bottle and search state when resizing. The two panes
  /// scroll independently; the compact route remains the existing detail page.
  Widget _wideBottleWorkspace(CellarEnvironment? bottle) {
    final theme = Theme.of(context);
    return Column(
      key: const ValueKey('bottle-workspace'),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _wideBottleHeader(),
        if (_loading) const LinearProgressIndicator(),
        Expanded(
          child: Row(
            children: [
              SizedBox(
                width: 342,
                child: ListView(
                  key: const PageStorageKey('bottle-master-pane'),
                  primary: false,
                  padding: const EdgeInsets.fromLTRB(20, 12, 12, 24),
                  children: _environmentPanel(split: true),
                ),
              ),
              Expanded(
                child: Padding(
                  padding: const EdgeInsets.fromLTRB(0, 0, 16, 16),
                  child: Material(
                    color: theme.colorScheme.surface,
                    borderRadius: BorderRadius.circular(32),
                    clipBehavior: Clip.antiAlias,
                    child: bottle == null
                        ? Center(
                            child: Padding(
                              padding: const EdgeInsets.all(24),
                              child: Column(
                                mainAxisSize: MainAxisSize.min,
                                children: [
                                  const CellarIconBadge(
                                    CellarIcons.scienceOutlined,
                                    size: 64,
                                  ),
                                  const SizedBox(height: 16),
                                  Text(
                                    context.tr('Choose Bottle'),
                                    style: theme.textTheme.titleLarge,
                                  ),
                                  const SizedBox(height: 8),
                                  Text(
                                    context.tr(
                                      'Independent environments for your Windows applications.',
                                    ),
                                    textAlign: TextAlign.center,
                                    style: theme.textTheme.bodyMedium?.copyWith(
                                      color: theme.colorScheme.onSurfaceVariant,
                                    ),
                                  ),
                                ],
                              ),
                            ),
                          )
                        : ListView(
                            key: PageStorageKey('bottle-detail-${bottle.id}'),
                            primary: false,
                            padding: const EdgeInsets.fromLTRB(24, 20, 24, 24),
                            children: [_bottleDetail(bottle)],
                          ),
                  ),
                ),
              ),
            ],
          ),
        ),
      ],
    );
  }

  Future<void> _openDependencies(CellarEnvironment bottle) async {
    final client = widget.client;
    final runners = _availableRuntimes(bottle);
    if (client is! DependencyClient || runners.isEmpty) return;
    final session = await showDialog<CellarSession>(
      context: context,
      builder: (_) => DependencyDialog(
        client: client as DependencyClient,
        sessions: widget.client,
        bottle: bottle,
        runtimes: runners,
      ),
    );
    if (!mounted) return;
    if (session != null) {
      await _openSession(session);
    } else {
      await _refreshSessions(force: true);
    }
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

  String _applicationBottleName(CellarApplication app) =>
      _environments
          .where((env) => env.id == app.launch.environmentId)
          .firstOrNull
          ?.name ??
      context.tr("Bottle unavailable");

  List<CellarApplication> get _visibleApplications {
    final query = _applicationSearch.text.trim().toLowerCase();
    final applications = _applications
        .where(
          (app) =>
              query.isEmpty ||
              [
                app.name,
                app.launch.executable,
                _applicationBottleName(app),
              ].join(' ').toLowerCase().contains(query),
        )
        .toList();
    if (_applicationOrder == _ApplicationOrder.recent) {
      return applications.reversed.toList();
    }
    applications.sort((a, b) {
      final names = a.name.toLowerCase().compareTo(b.name.toLowerCase());
      if (_applicationOrder == _ApplicationOrder.bottle) {
        final bottles = _applicationBottleName(a)
            .toLowerCase()
            .compareTo(_applicationBottleName(b).toLowerCase());
        if (bottles != 0) return bottles;
      }
      return names != 0 ? names : a.id.compareTo(b.id);
    });
    return applications;
  }

  Future<void> _addLibraryShortcut() async {
    final bottles = _environments
        .where((b) => _availableRuntimes(b).isNotEmpty)
        .toList();
    if (bottles.isEmpty) return;
    final selected = bottles.length == 1
        ? bottles.first
        : await showDialog<CellarEnvironment>(
            context: context,
            builder: (_) => SimpleDialog(
              title: Text(context.tr("Choose Bottle")),
              children: [
                for (final bottle in bottles)
                  SimpleDialogOption(
                    onPressed: () => Navigator.pop(context, bottle),
                    child: Text(bottle.name),
                  ),
              ],
            ),
          );
    if (mounted && selected != null) {
      await _launch(selected, shortcutOnly: true);
    }
  }

  List<Widget> _applicationPanel() {
    final applications = _visibleApplications;
    return [
      Wrap(
        spacing: 8,
        runSpacing: 8,
        children: [
          FilledButton.icon(
            onPressed:
                _loading ||
                    !_environments.any((b) => _availableRuntimes(b).isNotEmpty)
                ? null
                : _addLibraryShortcut,
            icon: const CellarIcon(CellarIcons.add),
            label: Text(context.tr("Add shortcut")),
          ),
          if (_supports('program_discovery'))
            OutlinedButton.icon(
              onPressed: _loading || _environments.isEmpty
                  ? null
                  : _discoverPrograms,
              icon: const CellarIcon(CellarIcons.search),
              label: Text(context.tr("Discover installed programs")),
            ),
        ],
      ),
      const SizedBox(height: 14),
      if (_applications.isNotEmpty) ...[
        TextField(
          key: const ValueKey('application-search'),
          controller: _applicationSearch,
          onChanged: (_) => setState(() {}),
          decoration: InputDecoration(
            hintText: context.tr("Search programs"),
            prefixIcon: const CellarIcon(CellarIcons.search),
            suffixIcon: _applicationSearch.text.isEmpty
                ? null
                : IconButton(
                    tooltip: context.tr("Clear search"),
                    onPressed: () => setState(_applicationSearch.clear),
                    icon: const CellarIcon(CellarIcons.close),
                  ),
          ),
        ),
        Wrap(
          spacing: 16,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            Text(context.tr("{0} programs", [applications.length])),
            DropdownButton<_ApplicationOrder>(
              key: const ValueKey('application-sort'),
              value: _applicationOrder,
              onChanged: (order) {
                if (order != null) setState(() => _applicationOrder = order);
              },
              items: [
                DropdownMenuItem(
                  value: _ApplicationOrder.name,
                  child: Text(context.tr("Name A–Z")),
                ),
                DropdownMenuItem(
                  value: _ApplicationOrder.recent,
                  child: Text(context.tr("Recently added")),
                ),
                DropdownMenuItem(
                  value: _ApplicationOrder.bottle,
                  child: Text(context.tr("By Bottle")),
                ),
              ],
            ),
          ],
        ),
      ],
      if (_applications.isEmpty)
        _Notice(
          context.tr("No saved applications"),
          context.tr("Open a Bottle, choose Run EXE, and use Save shortcut."),
        )
      else if (applications.isEmpty)
        _Notice(
          context.tr("No matching programs"),
          context.tr("Try another search."),
        ),
      for (final app in applications) _applicationCard(app),
    ];
  }

  Widget _applicationCard(
    CellarApplication app, {
    bool showBottle = true,
    bool groupFirst = true,
    bool groupLast = true,
  }) {
    final details = ListTile(
      leading: ProgramIcon(
        executable: app.launch.executable,
        iconPath: app.iconPath,
        iconIndex: app.iconIndex,
        revision: _applicationIconRevision,
      ),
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
                  context.tr("Bottle unavailable"),
            ),
          Text(
            app.launch.executable,
            style: Theme.of(context).textTheme.bodySmall,
          ),
        ],
      ),
    );
    final actions = Wrap(
      alignment: WrapAlignment.end,
      spacing: 4,
      runSpacing: 4,
      children: [
        IconButton(
          tooltip: context.tr("Edit shortcut"),
          onPressed: _loading ? null : () => _editApplication(app),
          icon: const CellarIcon(CellarIcons.editOutlined),
        ),
        IconButton(
          tooltip: context.tr("Launch overrides"),
          onPressed: _loading ? null : () => _editApplicationSettings(app),
          icon: const CellarIcon(CellarIcons.settings),
        ),
        if (widget.client is DesktopClient && _host?.platform == 'linux')
          PopupMenuButton<String>(
            tooltip: context.tr("Desktop integration"),
            onSelected: (action) =>
                _desktopAction(action, applicationId: app.id),
            itemBuilder: (_) => [
              PopupMenuItem(
                value: 'add',
                child: Text(context.tr("Add desktop entry")),
              ),
              PopupMenuItem(
                value: 'remove',
                child: Text(context.tr("Remove desktop entry")),
              ),
            ],
          ),
        IconButton(
          tooltip: context.tr("Remove shortcut"),
          onPressed: () => _removeSaved(app),
          icon: const CellarIcon(CellarIcons.deleteOutline),
        ),
        CellarExpressiveAction(
          tonal: true,
          onPressed: _loading ? null : () => _launchSaved(app),
          icon: const CellarIcon(CellarIcons.playArrow),
          label: Text(context.tr("Launch")),
        ),
      ],
    );
    return Card(
      key: ValueKey('application-${app.id}'),
      margin: EdgeInsets.only(bottom: groupLast ? 8 : 2),
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.vertical(
          top: Radius.circular(groupFirst ? 26 : 7),
          bottom: Radius.circular(groupLast ? 26 : 7),
        ),
      ),
      child: LayoutBuilder(
        builder: (context, constraints) {
          if (constraints.maxWidth >= 640) {
            return Row(
              children: [
                Expanded(child: details),
                Padding(
                  padding: const EdgeInsets.only(right: 12),
                  child: actions,
                ),
              ],
            );
          }
          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              details,
              Padding(
                padding: const EdgeInsets.fromLTRB(12, 0, 12, 8),
                child: actions,
              ),
            ],
          );
        },
      ),
    );
  }

  bool get _pocketNtAvailable =>
      widget.client is PocketNtClient && _supports('pocketnt_engine');

  Widget _engineSelector() => Padding(
    padding: const EdgeInsets.only(bottom: 16),
    child: CellarEnginePicker<_EngineView>(
      engines: [
        (_EngineView.wine, CellarIcons.wineBarOutlined, 'Wine'),
        if (_pocketNtAvailable)
          (
            _EngineView.pocketNt,
            CellarIcons.desktopWindowsOutlined,
            'PocketNT · Alpha',
          ),
      ],
      selected: _pocketNtAvailable ? _engineView : _EngineView.wine,
      onSelected: (selected) => setState(() {
        _engineView = selected;
        _bottleId = null;
      }),
    ),
  );

  List<CellarEnvironment> get _visibleBottles {
    final query = _bottleSearch.text.trim().toLowerCase();
    return _environments
        .where(
          (b) =>
              query.isEmpty ||
              [
                b.name,
                _runnerLabel(b),
                context.tr(b.template.label),
              ].join(' ').toLowerCase().contains(query),
        )
        .toList();
  }

  /// Related actions are a connected pair, not three unequal chips.
  /// The count lives below the search as non-interactive list metadata.
  Widget _bottleActions() {
    final hasImport = _supports('portable_backups');
    final label = context.tr('New Bottle');
    final importLabel = context.tr('Import backup');
    final rounded = const Radius.circular(24);
    final join = const Radius.circular(6);
    ButtonStyle style({required bool first}) => FilledButton.styleFrom(
      minimumSize: const Size(48, 48),
      padding: const EdgeInsets.symmetric(horizontal: 8),
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.horizontal(
          left: first ? rounded : join,
          right: first && hasImport ? join : rounded,
        ),
      ),
    );
    Widget buttonLabel(String text) =>
        Text(text, maxLines: 1, overflow: TextOverflow.ellipsis);
    return Row(
      children: [
        Expanded(
          child: Tooltip(
            message: label,
            child: FilledButton.icon(
              onPressed: _loading ? null : _create,
              style: style(first: true),
              icon: const CellarIcon(CellarIcons.add),
              label: buttonLabel(label),
            ),
          ),
        ),
        if (hasImport) ...[
          const SizedBox(width: 2),
          Expanded(
            child: Tooltip(
              message: importLabel,
              child: FilledButton.tonalIcon(
                onPressed: _loading ? null : () => _portableBackup(null),
                style: style(first: false),
                icon: const CellarIcon(CellarIcons.fileDownload),
                label: buttonLabel(importLabel),
              ),
            ),
          ),
        ],
      ],
    );
  }

  List<Widget> _environmentPanel({bool split = false}) => [
    if (_pocketNtAvailable && !split) _engineSelector(),

    if (_pendingOpenFile != null)
      Card(
        child: ListTile(
          title: Text(context.tr("File to open in Wine")),
          subtitle: Text(_pendingOpenFile!),
          trailing: Wrap(
            children: [
              TextButton(
                onPressed: _loading || _environments.isEmpty
                    ? null
                    : _chooseOpenEnvironment,
                child: Text(context.tr("Choose Bottle")),
              ),
              IconButton(
                tooltip: context.tr("Dismiss file"),
                onPressed: () => setState(() => _pendingOpenFile = null),
                icon: const CellarIcon(CellarIcons.close),
              ),
            ],
          ),
        ),
      ),
    _bottleActions(),
    const SizedBox(height: 16),
    if (_environments.length > 1 || _bottleSearch.text.isNotEmpty) ...[
      TextField(
        key: const ValueKey('bottle-search'),
        controller: _bottleSearch,
        onChanged: (_) => setState(() {}),
        decoration: InputDecoration(
          hintText: context.tr('Search Bottles'),
          prefixIcon: const CellarIcon(CellarIcons.search),
          suffixIcon: _bottleSearch.text.isEmpty
              ? null
              : IconButton(
                  tooltip: context.tr('Clear search'),
                  onPressed: () => setState(_bottleSearch.clear),
                  icon: const CellarIcon(CellarIcons.close),
                ),
        ),
      ),
      const SizedBox(height: 12),
    ],
    Padding(
      padding: const EdgeInsets.fromLTRB(8, 3, 8, 10),
      child: Text(
        context.tr("{0} Bottles", [_environments.length]),
        style: Theme.of(context).textTheme.bodyMedium?.copyWith(
          color: Theme.of(context).colorScheme.onSurfaceVariant,
          fontWeight: FontWeight.w500,
        ),
      ),
    ),
    if (_environments.isEmpty)
      _Notice(
        context.tr("Your cellar is empty"),
        context.tr("Create a Bottle to organize a future Windows application."),
      ),
    if (_environments.isNotEmpty && _visibleBottles.isEmpty)
      _Notice(
        context.tr('No matching Bottles'),
        context.tr('Try another search.'),
      ),
    for (final bottle in _visibleBottles)
      BottleListCard(
        bottle: bottle,
        runner: _runnerLabel(bottle),
        running: _bottleRunning(bottle),
        programCount: _bottlePrograms(bottle).length,
        onOpen: () => _openBottle(bottle),
        compact: split,
        selected: split && bottle.id == _bottleId,
      ),
    const SizedBox(height: 8),
    _Notice(
      context.tr("Development preview"),
      context.tr(
        "Wine prefixes initialize on first launch. Wine programs can access host resources; a prefix is not a security sandbox. Only run trusted EXEs.",
      ),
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
    final configuration = BottleActionGroup(context.tr("Configuration"), [
      BottleAction(
        context.tr("Launch defaults"),
        context.tr(
          "Default runner, performance, synchronization and launch options",
        ),
        CellarIcons.settingsOutlined,
        _loading ? null : () => _editEnvironmentSettings(bottle),
      ),
      if (bottle.managedRuntimeId != null)
        BottleAction(
          context.tr("Switch Wine runner"),
          _runnerLabel(bottle),
          CellarIcons.swapHoriz,
          idle ? () => _switchWine(bottle) : null,
        ),
      BottleAction(
        context.tr("Graphics"),
        context.tr("DXVK {0} · NVAPI {1}", [
          bottle.dxvk?.key.version ?? context.tr('builtin'),
          bottle.nvapi?.key.version ?? context.tr('disabled'),
        ]),
        CellarIcons.tune,
        _loading ? null : () => _selectGraphics(bottle),
      ),
      BottleAction(
        context.tr("DirectX 12"),
        context.tr("VKD3D-Proton {0}", [
          bottle.vkd3d?.key.version ?? context.tr('builtin'),
        ]),
        CellarIcons.sportsEsportsOutlined,
        _loading ? null : () => _selectD3d12(bottle),
      ),
      BottleAction(
        context.tr("Prefix drives and fonts"),
        context.tr("Drive mappings, Windows directories and fonts"),
        CellarIcons.folderOpenOutlined,
        idle && ready ? () => _prefixConfiguration(bottle) : null,
      ),
    ]);
    final tools = BottleActionGroup(context.tr("Tools"), [
      if (_supports('dependency_install') && widget.client is DependencyClient)
        BottleAction(
          context.tr("Dependencies and installers"),
          context.tr("Browse Bottles recipes and run supported steps"),
          CellarIcons.buildOutlined,
          idle && ready ? () => _openDependencies(bottle) : null,
        ),
      BottleAction(
        context.tr("View sessions"),
        context.tr("Running programs and history for this Bottle"),
        CellarIcons.monitorHeartOutlined,
        () => _openBottleSessions(bottle),
      ),
      BottleAction(
        context.tr("Wine tools"),
        context.tr("Winecfg, registry editor, installer and other utilities"),
        CellarIcons.buildOutlined,
        ready ? () => _nativeTools(bottle) : null,
      ),
      if (_diagnosticsAvailable)
        BottleAction(
          context.tr("Prefix diagnostics"),
          context.tr("Inspect interrupted sessions and recover idle prefixes"),
          CellarIcons.monitorHeartOutlined,
          _loading ? null : () => _prefixDiagnostics(bottle.id),
        ),
    ]);
    final maintenance = BottleActionGroup(context.tr("Maintenance"), [
      BottleAction(
        context.tr("Rename Bottle"),
        context.tr("Change the display name without moving files"),
        CellarIcons.editOutlined,
        _loading ? null : () => _renameEnvironment(bottle),
      ),
      if (_supports('snapshots'))
        BottleAction(
          context.tr("Snapshots"),
          context.tr("Create or restore manual snapshots and manage versions"),
          CellarIcons.history,
          idle ? () => _snapshots(bottle) : null,
        ),
      if (_supports('portable_backups')) ...[
        BottleAction(
          context.tr("Export backup"),
          context.tr("Archive prefix data or export configuration"),
          CellarIcons.fileUpload,
          idle ? () => _portableBackup(bottle) : null,
        ),
        BottleAction(
          context.tr("Duplicate Bottle"),
          context.tr("Create an independent copy"),
          CellarIcons.copyOutlined,
          idle
              ? () => _portableBackup(bottle, initialOperation: 'duplicate')
              : null,
        ),
      ],
      if (_supports('managed_deletion'))
        BottleAction(
          context.tr("Delete Bottle"),
          context.tr("Permanently remove this prefix and its shortcuts"),
          CellarIcons.deleteOutline,
          idle ? () => _deleteEnvironment(bottle) : null,
          destructive: true,
        ),
    ]);

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Card(
          color: Theme.of(context).colorScheme.surfaceContainerHigh,
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(30),
          ),
          child: Padding(
            padding: const EdgeInsets.all(24),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    CellarIconBadge(
                      bottleIcon(bottle.template),
                      size: 60,
                      emphasized: true,
                    ),
                    const SizedBox(width: 16),
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            bottle.name,
                            style: Theme.of(context).textTheme.headlineMedium
                                ?.copyWith(
                                  fontWeight: FontWeight.w500,
                                  color: Theme.of(context)
                                      .colorScheme
                                      .onSurface,
                                ),
                          ),
                          const SizedBox(height: 6),
                          Wrap(
                            spacing: 8,
                            runSpacing: 6,
                            children: [
                              Text(
                                context.tr(bottle.template.label),
                                style: TextStyle(
                                  color: Theme.of(context)
                                      .colorScheme
                                      .onSurface,
                                ),
                              ),
                              Text(
                                '· Wine',
                                style: TextStyle(
                                  color: Theme.of(context)
                                      .colorScheme
                                      .onSurface,
                                ),
                              ),
                              Text(
                                _runnerLabel(bottle),
                                style: TextStyle(
                                  color: Theme.of(context)
                                      .colorScheme
                                      .onSurface,
                                ),
                              ),
                              CellarStatusPill(
                                running == 0
                                    ? context.tr("Stopped")
                                    : context.tr("{0} running", [running]),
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
                LayoutBuilder(
                  builder: (context, constraints) {
                    final run = CellarExpressiveAction(
                      prominent: true,
                      onPressed: ready ? () => _launch(bottle) : null,
                      icon: const CellarIcon(CellarIcons.playArrow),
                      label: Text(context.tr("Run EXE")),
                    );
                    if (constraints.maxWidth < 400) {
                      return Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [run],
                      );
                    }
                    return Wrap(
                      spacing: 12,
                      runSpacing: 8,
                      crossAxisAlignment: WrapCrossAlignment.center,
                      children: [run],
                    );
                  },
                ),
              ],
            ),
          ),
        ),
        const SizedBox(height: 14),
        Row(
          children: [
            Expanded(
              child: Text(
                context.tr("Programs"),
                style: Theme.of(context).textTheme.titleLarge
                    ?.copyWith(fontWeight: FontWeight.w600),
              ),
            ),
          ],
        ),
        const SizedBox(height: 8),
        Wrap(
          spacing: 10,
          runSpacing: 6,
          children: [
            TextButton.icon(
              onPressed: ready
                  ? () => _launch(bottle, shortcutOnly: true)
                  : null,
              icon: const CellarIcon(CellarIcons.add),
              label: Text(context.tr("Add shortcut")),
            ),
            if (_supports('program_discovery'))
              TextButton.icon(
                onPressed: _loading ? null : () => _discoverPrograms(bottle),
                icon: const CellarIcon(CellarIcons.search),
                label: Text(context.tr("Discover installed programs")),
              ),
          ],
        ),
        if (programs.isEmpty)
          _Notice(
            context.tr("No saved programs"),
            context.tr(
              "Run an EXE and save a shortcut, or discover installed programs in this Bottle.",
            ),
          ),
        for (var i = 0; i < programs.length; i++)
          _applicationCard(
            programs[i],
            showBottle: false,
            groupFirst: i == 0,
            groupLast: i == programs.length - 1,
          ),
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
    _Notice(
      context.tr("Verified component catalog"),
      context.tr(
        "Downloads stay in immutable version directories. Choose DXVK and DXVK-NVAPI in Graphics, VKD3D-Proton in DirectX 12, or a managed Wine runner. Small graphics changes never create a full prefix snapshot.",
      ),
    ),
    Align(
      alignment: Alignment.centerLeft,
      child: Wrap(
        spacing: 8,
        children: [
          FilledButton.tonalIcon(
            onPressed: _importComponent,
            icon: const CellarIcon(CellarIcons.add),
            label: Text(context.tr("Import manifest")),
          ),
          FilledButton.tonalIcon(
            onPressed: _importLocalRunner,
            icon: const CellarIcon(CellarIcons.fileOpen),
            label: Text(context.tr("Import local Wine runner")),
          ),
          FilledButton.tonalIcon(
            onPressed: _componentStorage,
            icon: const CellarIcon(CellarIcons.storage),
            label: Text(context.tr("Storage & removal")),
          ),
          FilledButton.tonalIcon(
            onPressed: _checkCatalogUpdates,
            icon: const CellarIcon(CellarIcons.update),
            label: Text(context.tr("Check catalog updates")),
          ),
          FilledButton.tonalIcon(
            onPressed: _downloadCache,
            icon: const CellarIcon(CellarIcons.downloadOutlined),
            label: Text(context.tr("Download cache")),
          ),
        ],
      ),
    ),
    if (_installTasks.isNotEmpty) ...[
      const SizedBox(height: 12),
      Text(
        context.tr("Transfers"),
        style: Theme.of(context).textTheme.titleMedium,
      ),
      const SizedBox(height: 6),
    ],
    for (final task in _installTasks.reversed)
      Card(
        child: Padding(
          padding: const EdgeInsets.all(12),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                '${task.key.id} ${task.key.version} · ${context.tr(task.phase)}',
              ),
              if (!task.status.terminal)
                CellarExpressiveProgress(
                  value: task.totalBytes != null && task.totalBytes! > 0
                      ? (task.bytesProcessed / task.totalBytes!).clamp(0.0, 1.0)
                      : null,
                ),
              if (task.error != null) Text(task.error!),
              if (task.payloadPath != null) SelectableText(task.payloadPath!),
              if (task.phase == 'downloading' && task.totalBytes != null)
                TextButton(
                  onPressed: () => _pauseInstall(task),
                  child: Text(context.tr("Pause download")),
                ),
              if (task.status == InstallStatus.paused)
                TextButton(
                  onPressed:
                      _installTasks.any(
                        (t) => t.key == task.key && !t.status.terminal,
                      )
                      ? null
                      : () => _resumeInstall(task),
                  child: Text(context.tr("Resume download")),
                ),
              if (!task.status.terminal)
                TextButton(
                  onPressed: () => _cancelInstall(task),
                  child: Text(context.tr("Cancel installation")),
                ),
            ],
          ),
        ),
      ),
    if (_componentError != null) CompactSessionError(_componentError!),
    if (_components.isNotEmpty) ...[
      const SizedBox(height: 12),
      TextField(
        key: const ValueKey('component-search'),
        controller: _componentSearch,
        onChanged: (_) => setState(() {}),
        decoration: InputDecoration(
          labelText: context.tr("Search components"),
          prefixIcon: const CellarIcon(CellarIcons.search),
          suffixIcon: _componentSearch.text.isEmpty
              ? null
              : IconButton(
                  tooltip: context.tr("Clear component search"),
                  onPressed: () => setState(_componentSearch.clear),
                  icon: const CellarIcon(CellarIcons.close),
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
              label: Text(context.tr(kind.$2)),
              selected: _componentKind == kind.$1,
              onSelected: (_) => setState(() => _componentKind = kind.$1),
            ),
          FilterChip(
            label: Text(context.tr("Installed only")),
            selected: _installedOnly,
            onSelected: (selected) => setState(() => _installedOnly = selected),
          ),
          Text(
            context.tr("{0} versions", [_visibleComponents.length]),
            style: Theme.of(context).textTheme.labelMedium,
          ),
        ],
      ),
      const SizedBox(height: 12),
      if (_visibleComponents.isEmpty)
        _Notice(
          context.tr("No matching components"),
          context.tr("Try another filter or import a trusted manifest."),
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
                        ? CellarIcons.terminal
                        : CellarIcons.layersOutlined,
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
              if (entry.localOnly) Text(context.tr("Local archive only")),
              if (entry.hostDependency != null)
                Text(
                  entry.hostDependency!,
                  style: TextStyle(color: Theme.of(context).colorScheme.error),
                ),
              if (entry.sizeBytes != null)
                Text(
                  context.tr("Archive: {0} MiB", [
                    (entry.sizeBytes! / (1024 * 1024)).toStringAsFixed(1),
                  ]),
                ),
              if (entry.installed) ...[
                CellarStatusPill(
                  context.tr("Verified · staged"),
                  icon: CellarIcons.verifiedOutlined,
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
                          child: Text(context.tr("Reverify")),
                        ),
                      TextButton(
                        onPressed:
                            _installTasks.any(
                              (t) => t.key == entry.key && !t.status.terminal,
                            )
                            ? null
                            : () => _installComponent(entry, local: true),
                        child: Text(context.tr("Reverify local archive")),
                      ),
                    ],
                  ),
              ] else if (!entry.hostCompatible)
                CellarStatusPill(
                  context.tr("Incompatible host target"),
                  icon: CellarIcons.warningAmberOutlined,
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
                        child: Text(context.tr("Download")),
                      ),
                    TextButton(
                      onPressed:
                          _installTasks.any(
                            (t) => t.key == entry.key && !t.status.terminal,
                          )
                          ? null
                          : () => _installComponent(entry, local: true),
                      child: Text(context.tr("Install local archive")),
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
    _Notice(
      context.tr("Wine runtimes"),
      context.tr(
        "System Wine and installed managed versions. Managed runners check integrity and host loader compatibility before launch.",
      ),
    ),
    if (_runtimes.isEmpty)
      _Notice(
        context.tr("No Wine executable found"),
        context.tr(
          "Install a managed Wine runner from the catalog or install Wine on your host.",
        ),
      ),
    for (final runtime in _runtimes)
      Card(
        child: ListTile(
          leading: const CellarIconBadge(CellarIcons.terminal),
          title: Text(runtime.name),
          subtitle: SelectableText(runtime.executable),
        ),
      ),
  ];

  void _closeSessionLogs() => setState(_forgetSessionLogs);

  void _forgetSessionLogs() {
    _logSession = null;
    _logs = null;
    _showRawLogs = false;
  }

  void _forgetSessionDetails() {
    _sessionId = null;
    _forgetSessionLogs();
  }

  void _backToSessions() => setState(_forgetSessionDetails);

  void _openBottleSessions(CellarEnvironment bottle) {
    setState(() {
      _selected = 3;
      _sessionBottleId = bottle.id;
      _forgetSessionDetails();
    });
    unawaited(_refreshSessions(force: true));
  }

  String _sessionName(CellarSession session) =>
      session.executable.split(RegExp(r'[/\\]')).last;

  Widget _sessionStatus(CellarSession session) => CellarStatusPill(
    session.state == SessionStatus.exited &&
            session.exitCode != null &&
            session.exitCode != 0
        ? context.tr("Exited with code {0}", [session.exitCode])
        : context.tr(session.state.name),
    icon: session.state.terminal
        ? CellarIcons.history
        : CellarIcons.playCircleOutline,
    positive: session.state == SessionStatus.running || session.exitCode == 0,
    warning:
        session.state == SessionStatus.failed ||
        session.state == SessionStatus.interrupted ||
        (session.exitCode != null && session.exitCode != 0),
  );

  List<Widget> _sessionPanel() => [
    if (_sessionBottleId != null)
      Row(
        children: [
          Expanded(
            child: Text(
              context.tr("Bottle: {0}", [
                _environments
                        .where((b) => b.id == _sessionBottleId)
                        .firstOrNull
                        ?.name ??
                    _sessionBottleId,
              ]),
              style: Theme.of(context).textTheme.titleMedium,
            ),
          ),
          TextButton(
            onPressed: () => setState(() => _sessionBottleId = null),
            child: Text(context.tr("Show all sessions")),
          ),
        ],
      ),
    if (_sessionError != null) CompactSessionError(_sessionError!),
    if (_visibleSessions.isEmpty)
      _Notice(
        context.tr("No sessions"),
        context.tr("Launch an EXE from Bottles."),
      ),
    for (final session in [
      ..._visibleSessions.where((s) => !s.state.terminal),
      ..._visibleSessions.where((s) => s.state.terminal),
    ])
      Card(
        child: ListTile(
          key: ValueKey('session-${session.id}'),
          leading: CellarIconBadge(
            session.state.terminal
                ? CellarIcons.history
                : CellarIcons.playArrow,
            size: 38,
          ),
          title: Text(
            _sessionName(session),
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: Theme.of(context).textTheme.titleMedium,
          ),
          subtitle: Align(
            alignment: AlignmentDirectional.centerStart,
            child: _sessionStatus(session),
          ),
          trailing: const CellarIcon(CellarIcons.chevronRight),
          onTap: () {
            setState(() {
              _forgetSessionLogs();
              _sessionId = session.id;
            });
          },
        ),
      ),
  ];

  List<Widget> _sessionDetail(CellarSession session) => [
    Text(
      context.tr("Session details"),
      style: Theme.of(context).textTheme.headlineMedium
          ?.copyWith(fontWeight: FontWeight.w700, letterSpacing: -.65),
    ),
    const SizedBox(height: 12),
    if (_sessionError != null) CompactSessionError(_sessionError!),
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
                  session.state.terminal
                      ? CellarIcons.history
                      : CellarIcons.playArrow,
                  size: 36,
                ),
                const SizedBox(width: 10),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        _sessionName(session),
                        style: Theme.of(context).textTheme.titleMedium
                            ?.copyWith(fontWeight: FontWeight.w600),
                      ),
                      if (session.executable != _sessionName(session))
                        Tooltip(
                          message: session.executable,
                          child: Text(
                            session.executable,
                            style: Theme.of(context).textTheme.bodySmall,
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                          ),
                        ),
                      Text(
                        _environments
                                .where((b) => b.id == session.environmentId)
                                .firstOrNull
                                ?.name ??
                            session.environmentId,
                        style: Theme.of(context).textTheme.bodySmall,
                      ),
                      Text(
                        _runtimes
                                .where((r) => r.id == session.runtimeId)
                                .firstOrNull
                                ?.name ??
                            session.runtimeId,
                        style: Theme.of(context).textTheme.bodySmall,
                      ),
                    ],
                  ),
                ),
              ],
            ),
            const SizedBox(height: 7),
            _sessionStatus(session),
            if (session.state == SessionStatus.interrupted)
              Text(
                context.tr(
                  "An interrupted record means its manager did not record an exit; Wine may still be active.",
                ),
              ),
            if (session.exitCode != null)
              Text(context.tr("Exit code: {0}", [session.exitCode])),
            if (session.error != null)
              CompactSessionError(session.error!, code: session.errorCode)
            else if (session.exitCode != null && session.exitCode != 0)
              Text(context.tr('Program returned a non-zero exit code.')),

            if (session.processes.isNotEmpty)
              Text(
                context.tr(
                  "Host PID metrics and Windows process IDs are separate.",
                ),
              ),
            for (final process in session.processes)
              Text(
                context.tr("{0} · Linux PID {1} {2}", [
                  process.role,
                  process.pid,
                  _metrics(process.cpuMillis, process.rssBytes),
                ]),
              ),
            Wrap(
              spacing: 8,
              children: [
                TextButton(
                  onPressed: () {
                    setState(() {
                      if (_logSession != session.id) _logs = null;
                      _logSession = session.id;
                      _showRawLogs = true;
                    });
                    unawaited(_refreshSessions(force: true));
                  },
                  child: Text(context.tr("View logs")),
                ),
                TextButton(
                  onPressed: () {
                    setState(() {
                      if (_logSession != session.id) _logs = null;
                      _logSession = session.id;
                      _showRawLogs = false;
                    });
                    unawaited(_refreshSessions(force: true));
                  },
                  child: Text(context.tr("Show diagnostic summary")),
                ),
                if (_diagnosticsAvailable)
                  TextButton(
                    onPressed: () => _prefixDiagnostics(session.environmentId),
                    child: Text(context.tr("Prefix diagnostics")),
                  ),
                if (session.state == SessionStatus.running)
                  TextButton(
                    onPressed: () => _showWindowsProcesses(session),
                    child: Text(context.tr("Windows processes")),
                  ),
                if (!session.state.terminal) ...[
                  TextButton(
                    onPressed: () => _stop(session, StopMode.graceful),
                    child: Text(context.tr("End Bottle")),
                  ),
                  TextButton(
                    onPressed: () => _stop(session, StopMode.force),
                    child: Text(context.tr("Force-stop Bottle")),
                  ),
                ],
              ],
            ),
            if (_logSession == session.id && _logs == null)
              Text(context.tr('Loading diagnostics…')),
            if (_logSession == session.id && _logs != null) ...[
              Align(
                alignment: Alignment.centerLeft,
                child: TextButton.icon(
                  icon: const CellarIcon(CellarIcons.copyOutlined),
                  label: Text(context.tr('Copy diagnostic report')),
                  onPressed: () {
                    final runner = _runtimes
                        .where((r) => r.id == session.runtimeId)
                        .firstOrNull;
                    final bottle = _environments
                        .where((b) => b.id == session.environmentId)
                        .firstOrNull;
                    Clipboard.setData(
                      ClipboardData(
                        text: diagnosticReport(
                          session,
                          _logs!,
                          runnerName: runner?.name,
                          bottleName: bottle?.name,
                        ),
                      ),
                    );
                  },
                ),
              ),
              if (!_showRawLogs)
                SessionDiagnosticSummary(_logs!, onClose: _closeSessionLogs)
              else ...[
                if (_logs!.droppedBefore > 0)
                  Text(context.tr("Earlier log entries were discarded.")),
                CellarLogView(
                  text: _logs!.entries
                      .map((e) => '[${e.source}/${e.stream}] ${e.text}')
                      .join('\n'),
                  onClose: _closeSessionLogs,
                ),
              ],
            ],
          ],
        ),
      ),
    ),
  ];

  List<Widget> _hostPanel() => [
    if (widget.onLanguageChanged != null)
      Card(
        child: ListTile(
          leading: const CellarIcon(CellarIcons.language),
          title: Text(context.tr('Language')),
          subtitle: Text(
            context.tr(
              'Follow the system language or choose a language for Wine Cellar.',
            ),
          ),
          trailing: DropdownButton<UiLanguage>(
            value: widget.language,
            items: [
              DropdownMenuItem(
                value: UiLanguage.system,
                child: Text(context.tr('Follow system')),
              ),
              const DropdownMenuItem(
                value: UiLanguage.english,
                child: Text('English'),
              ),
              const DropdownMenuItem(
                value: UiLanguage.simplifiedChinese,
                child: Text('简体中文'),
              ),
            ],
            onChanged: (choice) async {
              if (choice == null) return;
              try {
                await widget.onLanguageChanged!(choice);
              } catch (e) {
                if (mounted) {
                  ScaffoldMessenger.of(context)
                      .showSnackBar(SnackBar(content: Text(e.toString())));
                }
              }
            },
          ),
        ),
      ),

    if (widget.client is DesktopClient && _host?.platform == 'linux')
      Card(
        child: ListTile(
          title: Text(context.tr("File manager integration")),
          subtitle: Text(
            context.tr(
              "Register Wine Cellar in Open With for local EXE and MSI files. Does not change default associations.",
            ),
          ),
          trailing: Wrap(
            children: [
              TextButton(
                onPressed: () => _desktopAction('register'),
                child: Text(context.tr("Register")),
              ),
              TextButton(
                onPressed: () => _desktopAction('unregister'),
                child: Text(context.tr("Unregister")),
              ),
            ],
          ),
        ),
      ),
    if (widget.client is StorageDirectoryClient)
      Card(
        child: ListTile(
          title: Text(context.tr("Storage directories")),
          subtitle: Text(
            context.tr(
              "Open a separate library on a selected local directory; never moves current data.",
            ),
          ),
          trailing: OutlinedButton(
            onPressed: () => showDialog<void>(
              context: context,
              builder: (_) => StorageDirectoryDialog(
                client: widget.client as StorageDirectoryClient,
              ),
            ),
            child: Text(context.tr("Choose directory")),
          ),
        ),
      ),

    Card(
      child: ListTile(
        leading: const CellarIcon(CellarIcons.monitorHeartOutlined),
        title: Text(context.tr("Host capabilities")),
        subtitle: Text(
          context.tr("Only implemented and detected capabilities are enabled."),
        ),
        trailing: const CellarIcon(CellarIcons.chevronRight),
        onTap: () => showDialog<void>(
          context: context,
          builder: (ctx) => AlertDialog(
            title: Text(ctx.tr("Host capabilities")),
            content: SizedBox(
              width: 560,
              height: 460,
              child: ListView(
                children: [
                  for (final capability
                      in _host?.capabilities ?? <Capability>[])
                    ListTile(
                      leading: CellarIcon(
                        capability.available
                            ? CellarIcons.checkCircleOutline
                            : CellarIcons.removeCircleOutline,
                      ),
                      title: Text(
                        ctx.tr(capability.feature.replaceAll('_', ' ')),
                      ),
                      subtitle: Text(ctx.tr(capability.detail)),
                    ),
                ],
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
    Card(
      child: ListTile(
        leading: const CellarIcon(CellarIcons.infoOutline),
        title: const Text('Solar · 480 Design'),
        subtitle: const Text('CC BY 4.0'),
        trailing: const CellarIcon(CellarIcons.chevronRight),
        onTap: () => showDialog<void>(
          context: context,
          builder: (context) => AlertDialog(
            title: const Text('Solar · 480 Design'),
            content: const SelectableText(
              'Solar icons © 480 Design\n'
              'Creative Commons Attribution 4.0 International\n\n'
              'https://www.figma.com/community/file/1166831539721848736\n'
              'https://creativecommons.org/licenses/by/4.0/\n\n'
              'SVG subset, themed with the current UI color.',
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(context),
                child: Text(context.tr('Close')),
              ),
            ],
          ),
        ),
      ),
    ),
  ];
}

/// Keep long runtime output readable without taking over the session list.
class CellarLogView extends StatelessWidget {
  const CellarLogView({super.key, required this.text, required this.onClose});
  final String text;
  final VoidCallback onClose;

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    return Container(
      decoration: BoxDecoration(
        color: colors.surfaceContainerLow,
        borderRadius: BorderRadius.circular(10),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              const SizedBox(width: 12),
              Expanded(
                child: Text(
                  context.tr('Session output'),
                  style: Theme.of(context).textTheme.labelLarge,
                ),
              ),
              IconButton(
                tooltip: context.tr('Copy logs'),
                onPressed: () => Clipboard.setData(ClipboardData(text: text)),
                icon: const CellarIcon(CellarIcons.copyOutlined),
              ),
              IconButton(
                tooltip: context.tr('Hide logs'),
                onPressed: onClose,
                icon: const CellarIcon(CellarIcons.close),
              ),
            ],
          ),
          const Divider(height: 1),
          ConstrainedBox(
            constraints: const BoxConstraints(maxHeight: 260),
            child: SingleChildScrollView(
              primary: false,
              padding: const EdgeInsets.all(12),
              child: SelectableText(
                text,
                style: const TextStyle(
                  fontFamily: 'monospace',
                  fontSize: 12,
                  height: 1.35,
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _Notice extends StatelessWidget {
  const _Notice(this.title, this.description);
  final String title;
  final String description;
  @override
  Widget build(BuildContext context) => Card(
    color: Theme.of(context).colorScheme.surfaceContainerHigh,
    child: Padding(
      padding: const EdgeInsets.all(16),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const CellarIconBadge(
            CellarIcons.infoOutline,
            size: 36,
            emphasized: true,
          ),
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
    title: Text(context.tr("New Bottle")),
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
              decoration: InputDecoration(labelText: context.tr("Name")),
              validator: (value) => value == null || value.trim().isEmpty
                  ? context.tr('Enter a name')
                  : null,
            ),
            const SizedBox(height: 16),
            DropdownButtonFormField<EnvironmentTemplate>(
              initialValue: _template,
              decoration: InputDecoration(labelText: context.tr("Template")),
              items: [
                for (final template in EnvironmentTemplate.values)
                  DropdownMenuItem(
                    value: template,
                    child: Text(context.tr(template.label)),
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
        child: Text(context.tr("Cancel")),
      ),
      FilledButton(
        onPressed: () {
          if (_form.currentState!.validate()) {
            Navigator.pop(context, (_name.text.trim(), _template));
          }
        },
        child: Text(context.tr("Create")),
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
    title: Text(context.tr("Rename Bottle")),
    content: Form(
      key: _form,
      child: TextFormField(
        controller: _name,
        decoration: InputDecoration(labelText: context.tr("Bottle name")),
        validator: (value) {
          final reason = _validateEditName(value);
          return reason == null ? null : context.tr(reason);
        },
      ),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: Text(context.tr("Cancel")),
      ),
      FilledButton(
        onPressed: () {
          if (_form.currentState!.validate()) {
            Navigator.pop(context, _name.text.trim());
          }
        },
        child: Text(context.tr("Save")),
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
    title: Text(context.tr("Edit shortcut")),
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
                decoration: InputDecoration(
                  labelText: context.tr("Shortcut name"),
                ),
                validator: (value) {
                  final reason = _validateEditName(value);
                  return reason == null ? null : context.tr(reason);
                },
              ),
              const SizedBox(height: 16),
              ExePathField(
                controller: _path,
                validator: (value) =>
                    value == widget.application.launch.executable ||
                        (value != null &&
                            value.startsWith('/') &&
                            value.toLowerCase().endsWith('.exe'))
                    ? null
                    : context.tr('Enter an absolute .exe path'),
              ),
              const SizedBox(height: 16),
              DropdownButtonFormField<DisplayPreference>(
                initialValue: _display,
                decoration: InputDecoration(
                  labelText: context.tr("Display backend"),
                ),
                items: [
                  DropdownMenuItem(
                    value: DisplayPreference.auto,
                    child: Text(context.tr("Auto · prefer Wayland")),
                  ),
                  DropdownMenuItem(
                    value: DisplayPreference.wayland,
                    child: Text(context.tr("Native Wayland")),
                  ),
                  DropdownMenuItem(
                    value: DisplayPreference.x11,
                    child: Text(context.tr("X11 compatibility")),
                  ),
                ],
                onChanged: (value) {
                  if (value != null) setState(() => _display = value);
                },
              ),
              const SizedBox(height: 16),
              TextFormField(
                controller: _debug,
                decoration: InputDecoration(
                  labelText: context.tr("WINEDEBUG (optional)"),
                ),
              ),
              const SizedBox(height: 16),
              Text(context.tr("Arguments")),
              Text(
                context.tr(
                  "Each field is one literal argument. Spaces, quotes and empty arguments are preserved.",
                ),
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
                          labelText: context.tr("Argument {0}", [index + 1]),
                        ),
                      ),
                    ),
                    IconButton(
                      tooltip: context.tr("Remove argument {0}", [index + 1]),
                      icon: const CellarIcon(CellarIcons.removeCircleOutline),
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
                icon: const CellarIcon(CellarIcons.add),
                label: Text(context.tr("Add argument")),
              ),
              Text(
                context.tr(
                  "Runner, Bottle and dedicated launch overrides stay unchanged.",
                ),
              ),
            ],
          ),
        ),
      ),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: Text(context.tr("Cancel")),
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
        child: Text(context.tr("Save")),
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
    this.shortcutOnly = false,
  });
  final String? initialPath;
  final bool shortcutOnly;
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
            title: context.tr('Launch overrides'),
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
    title: Text(
      context.tr(widget.shortcutOnly ? "Add shortcut · {0}" : "Run EXE · {0}", [
        widget.environment.name,
      ]),
    ),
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
                decoration: InputDecoration(
                  labelText: context.tr("Wine runtime"),
                ),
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
                Padding(
                  padding: EdgeInsets.only(top: 8),
                  child: Text(
                    context.tr(
                      "Managed Wine binds to a fresh prefix on first launch. Create a new Bottle to try another version; automatic migration is not supported.",
                    ),
                  ),
                ),
              const SizedBox(height: 16),
              DropdownButtonFormField<DisplayPreference>(
                initialValue: _display,
                decoration: InputDecoration(
                  labelText: context.tr("Display backend"),
                ),
                items: [
                  DropdownMenuItem(
                    value: DisplayPreference.auto,
                    child: Text(context.tr("Auto · prefer Wayland")),
                  ),
                  DropdownMenuItem(
                    value: DisplayPreference.wayland,
                    child: Text(context.tr("Native Wayland")),
                  ),
                  DropdownMenuItem(
                    value: DisplayPreference.x11,
                    child: Text(context.tr("X11 compatibility")),
                  ),
                ],
                onChanged: (value) {
                  if (value != null) setState(() => _display = value);
                },
              ),
              const SizedBox(height: 16),
              ExePathField(
                controller: _path,
                validator: (value) =>
                    value != null &&
                        value.startsWith('/') &&
                        value.toLowerCase().endsWith('.exe')
                    ? null
                    : context.tr('Enter an absolute .exe path'),
              ),
              const SizedBox(height: 16),
              TextFormField(
                controller: _args,
                minLines: 2,
                maxLines: 5,
                decoration: InputDecoration(
                  labelText: context.tr("Arguments (one per line)"),
                ),
              ),
              const SizedBox(height: 16),
              TextFormField(
                controller: _debug,
                decoration: InputDecoration(
                  labelText: context.tr("WINEDEBUG (optional)"),
                ),
              ),
              const SizedBox(height: 16),
              OutlinedButton.icon(
                onPressed: _advanced,
                icon: const CellarIcon(CellarIcons.settings),
                label: Text(context.tr("Advanced launch settings")),
              ),
              const SizedBox(height: 16),
              TextFormField(
                controller: _shortcut,
                decoration: InputDecoration(
                  labelText: context.tr(
                    widget.shortcutOnly
                        ? "Shortcut name"
                        : "Shortcut name (optional)",
                  ),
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
        child: Text(context.tr("Cancel")),
      ),
      if (widget.shortcutOnly)
        FilledButton(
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
          child: Text(context.tr("Save shortcut")),
        )
      else ...[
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
          child: Text(context.tr("Save shortcut")),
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
          child: Text(context.tr("Launch")),
        ),
      ],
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
        title: Text(context.tr("Terminate {0}?", [process.name])),
        content: Text(
          context.tr("Windows PID {0}. Unsaved data may be lost.", [
            process.pid,
          ]),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(context.tr("Cancel")),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(context.tr("Terminate")),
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
    title: Text(context.tr("Windows processes")),
    content: SizedBox(
      width: 620,
      height: 440,
      child: Column(
        children: [
          Text(
            context.tr(
              "Prefix-local Windows PIDs. CPU is cumulative time; RAM is working set when available.",
            ),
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
                      context.tr("Windows PID {0} {1}", [
                        process.pid,
                        _metrics(process.cpuMillis, process.rssBytes),
                      ]),
                    ),
                    trailing: TextButton(
                      onPressed:
                          process.canTerminate &&
                              process.creationTime != null &&
                              !_loading
                          ? () => _terminate(process)
                          : null,
                      child: Text(context.tr("Terminate")),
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
        child: Text(context.tr("Refresh")),
      ),
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: Text(context.tr("Close")),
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
    title: Text(context.tr(widget.title)),
    content: SizedBox(
      width: 460,
      child: Form(
        key: _form,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(context.tr(widget.description)),
            const SizedBox(height: 16),
            TextFormField(
              controller: _path,
              decoration: InputDecoration(labelText: context.tr(widget.label)),
              validator: (value) => value != null && value.startsWith('/')
                  ? null
                  : context.tr('Enter an absolute path'),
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
        onPressed: () {
          if (_form.currentState!.validate()) {
            Navigator.pop(context, _path.text);
          }
        },
        child: Text(context.tr("Continue")),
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
    if (id == null) return context.tr('System Wine');
    return _runtimes.where((r) => r.id == id).firstOrNull?.name ??
        context.tr('Unavailable managed runner');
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
        title: Text(context.tr("Permanently delete {0}?", [snapshot.name])),
        content: Text(
          context.tr(
            "Only this internal snapshot of {0} will be deleted. The current Bottle, other snapshots and exported backups remain unchanged. You cannot restore this snapshot after deletion.",
            [widget.environment.name],
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(context.tr("Cancel")),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(context.tr("Permanently delete snapshot")),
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
        title: Text(context.tr("Restore {0}?", [snapshot.name])),
        content: Text(
          context.tr(
            "The stopped prefix is replaced only after verification. Its current contents are retained as a separate recovery snapshot. External drive targets are not restored.\n\nRecorded runner: {0}{1}",
            [
              _runtimeName(snapshot.managedRuntimeId),
              snapshot.managedRuntimeId != _environment.managedRuntimeId
                  ? ' (the runner will also roll back)'
                  : '',
            ],
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(context.tr("Cancel")),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(context.tr("Restore and keep recovery")),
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
        title: Text(context.tr("Migrate to {0}?", [_runtimeName(target)])),
        content: Text(
          context.tr(
            "Wine updates and tests the isolated prefix copy first. The old version and data remain as a recovery snapshot. Application compatibility is not guaranteed, especially when downgrading; use Restore to roll back. Linux bubblewrap is required.",
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(context.tr("Cancel")),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(context.tr("Migrate and keep recovery")),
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
      title: Text(context.tr("Snapshots · {0}", [widget.environment.name])),
      content: SizedBox(
        width: 520,
        child: SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                context.tr(
                  "Stop Wine and external programs using this prefix first. Snapshots keep prefix data, Wine binding and graphics state; external symlink targets are not copied. Restoring keeps the current data as a recovery copy.",
                ),
              ),
              const SizedBox(height: 14),
              TextField(
                controller: _name,
                enabled: !_busy,
                maxLength: 80,
                decoration: InputDecoration(
                  labelText: context.tr("Snapshot name"),
                ),
              ),
              if (_snapshots.any((s) => !s.pendingRecovery))
                DropdownButtonFormField<String>(
                  key: ValueKey(_incrementalBase ?? ''),
                  initialValue: _incrementalBase ?? '',
                  decoration: InputDecoration(
                    labelText: context.tr(
                      "Incremental snapshot base (optional)",
                    ),
                  ),
                  items: [
                    DropdownMenuItem(
                      value: '',
                      child: Text(context.tr("No incremental base")),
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
                Text(
                  context.tr(
                    "Reuses unchanged file data from the verified internal snapshot. Stored snapshot files must not be edited manually. The base may be deleted later; the new snapshot remains restorable.",
                  ),
                ),
              CheckboxListTile(
                value: _requireReflink,
                title: Text(context.tr("Require copy-on-write snapshot")),
                subtitle: Text(
                  context.tr(
                    "Only succeeds when the filesystem can clone file data without duplicating extents. Normal snapshots fall back to a byte copy.",
                  ),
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
                          setState(
                            () => _error = context.tr('Enter a snapshot name'),
                          );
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
                icon: const CellarIcon(CellarIcons.saveOutlined),
                label: Text(context.tr("Create snapshot")),
              ),
              if (_environment.managedRuntimeId != null) ...[
                const Divider(),
                Text(
                  context.tr("Current runner: {0}", [
                    _runtimeName(_environment.managedRuntimeId),
                  ]),
                ),
                if (!widget.migrationAvailable)
                  Text(
                    context.tr(
                      "Install Linux bubblewrap to enable safe runner migration.",
                    ),
                  )
                else if (_migrationTargets.isEmpty)
                  Text(context.tr("Install another managed runner to migrate."))
                else ...[
                  DropdownButtonFormField<String>(
                    key: ValueKey(_environment.managedRuntimeId),
                    initialValue: _targetRuntime,
                    decoration: InputDecoration(
                      labelText: context.tr("Target Wine version"),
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
                    icon: const CellarIcon(CellarIcons.swapHoriz),
                    label: Text(context.tr("Migrate Wine")),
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
                  '${context.tr(tasks.last.operation.name)} · ${context.tr(tasks.last.status.name)} · ${context.tr(tasks.last.phase)} · ${_size(tasks.last.bytesProcessed)}',
                ),
                if (tasks.last.deduplicatedBytes > 0)
                  Text(
                    context.tr(
                      "Unchanged file data reused: {0} (logical size)",
                      [_size(tasks.last.deduplicatedBytes)],
                    ),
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
                    child: Text(context.tr("Cancel operation")),
                  ),
              ],
              const Divider(),
              if (_snapshots.isEmpty && !_initial)
                Text(context.tr("No snapshots yet.")),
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
                        child: Text(context.tr("Restore")),
                      ),
                      if (widget.deletionAvailable)
                        IconButton(
                          tooltip: context.tr("Delete snapshot"),
                          onPressed: _busy || snapshot.pendingRecovery
                              ? null
                              : () => _deleteSnapshot(snapshot),
                          icon: const CellarIcon(CellarIcons.deleteOutline),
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
          child: Text(context.tr("Close")),
        ),
      ],
    );
  }
}
