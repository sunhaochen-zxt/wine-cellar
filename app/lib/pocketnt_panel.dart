// SPDX-License-Identifier: GPL-3.0-only
import 'dart:async';

import 'package:material_ui/material_ui.dart';

import 'cellar_icons.dart';
import 'bottle_widgets.dart';

import 'package:flutter/services.dart';

import 'core/pocketnt_client.dart';
import 'core/models.dart';
import 'cellar_theme.dart';
import 'session_diagnostics.dart';
import 'cellar_expressive.dart';

class PocketNtPanel extends StatefulWidget {
  const PocketNtPanel({
    super.key,
    required this.client,
    this.embedded = false,
    this.showEmbeddedHeader = true,
    this.engineSelector,
  });
  final PocketNtClient client;
  final bool embedded, showEmbeddedHeader;
  final Widget? engineSelector;
  @override
  State<PocketNtPanel> createState() => _PocketNtPanelState();
}

class _PocketNtPanelState extends State<PocketNtPanel> {
  PocketNtOverview? info;
  bool busy = false, refreshing = false;
  Object? error;
  Timer? timer;
  final search = TextEditingController();
  String? selectedId;
  int revision = 0;
  String s(String en, String zh) =>
      Localizations.localeOf(context).languageCode == 'zh' ? zh : en;
  @override
  void initState() {
    super.initState();
    unawaited(refresh());
    timer = Timer.periodic(const Duration(seconds: 2), (_) {
      if (!busy && info?.bottles.any((b) => b.running) == true) {
        unawaited(refresh());
      }
    });
  }

  @override
  void dispose() {
    timer?.cancel();
    search.dispose();
    super.dispose();
  }

  Future<void> refresh() async {
    if (refreshing || busy) return;
    refreshing = true;
    final requestedRevision = revision;
    try {
      final v = await widget.client.pocketNtOverview();
      if (mounted && revision == requestedRevision) {
        setState(() {
          info = v;
          if (!v.bottles.any((b) => b.id == selectedId)) {
            selectedId = null;
          }
          error = null;
        });
      }
    } catch (e) {
      if (mounted && revision == requestedRevision) setState(() => error = e);
    } finally {
      refreshing = false;
    }
  }

  Future<void> action(Future<void> Function() run) async {
    if (busy) return;
    revision++;
    setState(() {
      busy = true;
      error = null;
    });
    try {
      await run();
      if (mounted) {
        final v = await widget.client.pocketNtOverview();
        if (mounted) {
          setState(() {
            info = v;
            if (!v.bottles.any((b) => b.id == selectedId)) {
              selectedId = null;
            }
          });
        }
      }
    } catch (e) {
      if (mounted) setState(() => error = e);
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  Future<String?> prompt(String title, String placeholder) async {
    final c = TextEditingController();
    final value = await showDialog<String>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: Text(title),
        content: TextField(
          controller: c,
          autofocus: true,
          decoration: InputDecoration(hintText: placeholder),
          onSubmitted: (v) => Navigator.pop(ctx, v.trim()),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(ctx),
            child: Text(s('Cancel', '取消')),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(ctx, c.text.trim()),
            child: Text(s('Continue', '继续')),
          ),
        ],
      ),
    );
    c.dispose();
    return value == null || value.isEmpty ? null : value;
  }

  Future<void> newBottle() async {
    final name = await prompt(
      s('New PocketNT Bottle', '新建 PocketNT Bottle'),
      s('Bottle name', '环境名称'),
    );
    if (name != null && mounted) {
      await action(() => widget.client.createPocketNtBottle(name));
    }
  }

  Future<void> localInstall() async {
    final p = await prompt(
      s('Import official archive', '导入官方压缩包'),
      '/home/user/Downloads/PocketNT-0.6.3-linux-x64.tar.gz',
    );
    if (p != null && mounted) {
      await action(() async {
        await widget.client.installPocketNt(localArchive: p);
      });
    }
  }

  Future<void> openExe(PocketNtBottle b) async {
    final p = await prompt(
      s('Windows EXE (absolute path)', 'Windows EXE（绝对路径）'),
      '/home/user/Downloads/setup.exe',
    );
    if (p != null && mounted) {
      await action(() async {
        await widget.client.launchPocketNt(
          b.id,
          mode: 'desktop',
          executable: p,
        );
      });
    }
  }

  Future<void> logs(PocketNtBottle b) async {
    try {
      final result = await widget.client.pocketNtLogs(b.id);
      if (!mounted) return;
      final text = result.isEmpty ? s('No logs yet', '尚无日志') : result;
      await showDialog<void>(
        context: context,
        builder: (ctx) => AlertDialog(
          title: Text(s('PocketNT log tails', 'PocketNT 日志末尾')),
          content: SizedBox(
            width: 780,
            height: 460,
            child: SingleChildScrollView(
              child: SelectableText(
                text,
                style: const TextStyle(fontFamily: 'monospace', fontSize: 12),
              ),
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Clipboard.setData(
                ClipboardData(
                  text: [
                    'Wine Cellar diagnostic report',
                    'Engine: PocketNT',
                    'Bottle: ${b.name}',
                    'Runner: PocketNT ${info?.version ?? "unknown"}',
                    'Running: ${b.running}',
                    'Exit code: ${b.exitCode ?? "not recorded"}',
                    'Retained log tails (up to 48 KiB per log):',
                    text,
                  ].join('\n'),
                ),
              ),
              child: Text(s('Copy', '复制')),
            ),
            TextButton(
              onPressed: () => Navigator.pop(ctx),
              child: Text(s('Close', '关闭')),
            ),
          ],
        ),
      );
    } catch (e) {
      if (mounted) setState(() => error = e);
    }
  }

  Future<void> deleteBottle(PocketNtBottle b) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: Text(s('Permanently delete ${b.name}?', '永久删除 ${b.name}？')),
        content: Text(
          s(
            'This removes this Bottle’s Windows root filesystem, installed programs, and local state and logs. Other Bottles, shared runtime files, external link targets and portable backups are not deleted. No automatic backup is created.',
            '将删除此 Bottle 的 Windows 根文件系统、已安装程序、本地状态和日志。不会删除其他 Bottle、共享运行器、外部链接目标和便携备份。不自动创建备份。',
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(ctx, false),
            child: Text(s('Cancel', '取消')),
          ),
          FilledButton(
            style: FilledButton.styleFrom(
              backgroundColor: Theme.of(ctx).colorScheme.error,
              foregroundColor: Theme.of(ctx).colorScheme.onError,
            ),
            onPressed: () => Navigator.pop(ctx, true),
            child: Text(s('Permanently delete Bottle', '永久删除 Bottle')),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted) return;
    // Revalidate identity and exact name in the native deletion operation.
    await action(() => widget.client.deletePocketNtBottle(b.id, b.name));
  }

  Widget _status(PocketNtBottle b) => CellarStatusPill(
    b.running ? s('Running', '运行中') : s('Stopped', '已停止'),
    positive: b.running,
    icon: b.running
        ? CellarIcons.playCircleOutline
        : CellarIcons.stopCircleOutlined,
  );

  String _initialization(PocketNtBottle b) =>
      b.initialized ? s('Initialized', '已初始化') : s('Not initialized', '未初始化');

  List<Widget> _heading() => [
    Text(
      'Bottles',
      style: Theme.of(context).textTheme.headlineMedium
          ?.copyWith(fontWeight: FontWeight.w700, letterSpacing: -.65),
    ),
    const SizedBox(height: 4),
    Text(
      s(
        'Independent environments for your Windows applications.',
        '为你的 Windows 应用提供独立环境。',
      ),
      style: Theme.of(context).textTheme.bodyMedium
          ?.copyWith(color: Theme.of(context).colorScheme.onSurfaceVariant),
    ),
    const SizedBox(height: 18),
    if (widget.engineSelector != null) widget.engineSelector!,
  ];

  Widget _notice(String title, String message) => Card(
    color: Theme.of(context).colorScheme.surfaceContainerLow,
    child: ListTile(
      leading: const CellarIconBadge(CellarIcons.infoOutline, size: 40),
      title: Text(title),
      subtitle: Text(message),
    ),
  );

  Widget _runner(PocketNtOverview i) => Card(
    color: Theme.of(context).colorScheme.surfaceContainerLow,
    child: Padding(
      padding: const EdgeInsets.all(12),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              const CellarIconBadge(
                CellarIcons.desktopWindowsOutlined,
                size: 40,
              ),
              const SizedBox(width: 10),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      'PocketNT ${i.version} · ${i.architecture}',
                      style: Theme.of(context).textTheme.titleMedium,
                    ),
                    Text(
                      i.installed
                          ? s('Official runtime installed', '已安装官方运行器')
                          : s('Runtime not installed', '尚未安装运行器'),
                      style: Theme.of(context).textTheme.bodySmall,
                    ),
                  ],
                ),
              ),
              IconButton(
                tooltip: s('Copy download URL', '复制下载链接'),
                onPressed: busy
                    ? null
                    : () =>
                          Clipboard.setData(ClipboardData(text: i.downloadUrl)),
                icon: const CellarIcon(CellarIcons.copy),
              ),
            ],
          ),
          if (!i.pagesSupported)
            Text(s('Requires 4 KiB memory pages.', '当前系统不支持，需 4 KiB 内存页。')),
          if (!i.installed) ...[
            const SizedBox(height: 12),
            FilledButton.icon(
              onPressed: busy
                  ? null
                  : () => action(() async {
                      await widget.client.installPocketNt();
                    }),
              icon: const CellarIcon(CellarIcons.download),
              label: Text(s('Download runtime', '下载运行器')),
            ),
            OutlinedButton(
              onPressed: busy ? null : localInstall,
              child: Text(s('Import official archive', '导入官方包')),
            ),
          ],
        ],
      ),
    ),
  );

  Widget _listCard(PocketNtOverview i, PocketNtBottle b, bool wide) {
    final selected = wide && selectedId == b.id;
    return CellarExpressiveCard(
      selected: selected,
      compact: wide,
      onPressed: () => setState(() => selectedId = b.id),
      child: ListTile(
        key: ValueKey('open-pocketnt-${b.id}'),
        contentPadding: EdgeInsets.symmetric(
          horizontal: wide ? 12 : 16,
          vertical: wide ? 6 : 10,
        ),
        leading: CellarIconBadge(
          CellarIcons.desktopWindowsOutlined,
          size: wide ? 40 : 52,
          emphasized: selected,
        ),
        title: Text(
          b.name,
          style: Theme.of(context).textTheme.titleMedium,
          maxLines: 2,
          overflow: TextOverflow.ellipsis,
        ),
        subtitle: Padding(
          padding: const EdgeInsets.only(top: 6),
          child: Wrap(
            spacing: 8,
            runSpacing: 6,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              Text('PocketNT ${i.version}'),
              Text(_initialization(b)),
              _status(b),
            ],
          ),
        ),
        trailing: CellarIcon(
          selected ? CellarIcons.checkCircleOutline : CellarIcons.chevronRight,
        ),
      ),
    );
  }

  List<Widget> _master(PocketNtOverview i, bool wide) {
    final query = search.text.trim().toLowerCase();
    final visible = i.bottles
        .where((b) => b.name.toLowerCase().contains(query))
        .toList();
    return [
      Row(
        children: [
          Expanded(
            child: FilledButton.icon(
              onPressed: busy ? null : newBottle,
              style: FilledButton.styleFrom(minimumSize: const Size(48, 48)),
              icon: const CellarIcon(CellarIcons.add),
              label: Text(
                s('New PocketNT Bottle', '新建 PocketNT Bottle'),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
              ),
            ),
          ),
          const SizedBox(width: 4),
          IconButton(
            tooltip: s('Refresh runtime', '刷新运行器'),
            onPressed: busy ? null : refresh,
            icon: const CellarIcon(CellarIcons.refresh),
          ),
        ],
      ),
      const SizedBox(height: 16),
      if (i.bottles.length > 1 || search.text.isNotEmpty) ...[
        TextField(
          key: const ValueKey('pocketnt-bottle-search'),
          controller: search,
          onChanged: (_) => setState(() {}),
          decoration: InputDecoration(
            hintText: s('Search Bottles', '搜索 Bottle'),
            prefixIcon: const CellarIcon(CellarIcons.search),
            suffixIcon: search.text.isEmpty
                ? null
                : IconButton(
                    tooltip: s('Clear search', '清除搜索'),
                    onPressed: () => setState(search.clear),
                    icon: const CellarIcon(CellarIcons.close),
                  ),
          ),
        ),
        const SizedBox(height: 12),
      ],
      Padding(
        padding: const EdgeInsets.fromLTRB(8, 3, 8, 10),
        child: Text(
          s('${i.bottles.length} Bottles', '${i.bottles.length} 个 Bottle'),
          style: Theme.of(context).textTheme.bodyMedium?.copyWith(
            color: Theme.of(context).colorScheme.onSurfaceVariant,
            fontWeight: FontWeight.w500,
          ),
        ),
      ),
      if (i.bottles.isEmpty)
        _notice(
          s('Your cellar is empty', '酒窖为空'),
          s('Create a PocketNT Bottle to begin.', '新建 PocketNT Bottle 以开始使用。'),
        ),
      if (i.bottles.isNotEmpty && visible.isEmpty)
        _notice(
          s('No matching Bottles', '没有匹配的 Bottle'),
          s('Try another search.', '尝试其他搜索词。'),
        ),
      for (final b in visible) _listCard(i, b, wide),
      const SizedBox(height: 8),
      _runner(i),
      _notice(
        s('Development preview', '开发预览版'),
        s(
          'PocketNT uses an independent Windows root filesystem. First launch requires Windows licensing and a download (~6.4 GB; reserve 14 GB). Only run trusted programs: this is not a security sandbox.',
          'PocketNT 使用独立 Windows 根文件系统。首次启动需确认 Windows 授权并下载（约 6.4 GB，预留 14 GB）。仅运行可信程序；这不是安全沙箱。',
        ),
      ),
    ];
  }

  Future<void> rootDetails(PocketNtBottle b) => showDialog<void>(
    context: context,
    builder: (ctx) => AlertDialog(
      title: Text(s('Windows root filesystem', 'Windows 根文件系统')),
      content: SelectableText(b.rootfs),
      actions: [
        TextButton(
          onPressed: () => Clipboard.setData(ClipboardData(text: b.rootfs)),
          child: Text(s('Copy path', '复制路径')),
        ),
        TextButton(
          onPressed: () => Navigator.pop(ctx),
          child: Text(s('Close', '关闭')),
        ),
      ],
    ),
  );

  Widget _detail(PocketNtOverview i, PocketNtBottle b) {
    final theme = Theme.of(context);
    final ready = !busy && !b.running && i.installed && i.pagesSupported;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Card(
          color: theme.colorScheme.surfaceContainerHigh,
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
                    const CellarIconBadge(
                      CellarIcons.desktopWindowsOutlined,
                      size: 60,
                      emphasized: true,
                    ),
                    const SizedBox(width: 16),
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            b.name,
                            style: theme.textTheme.headlineMedium?.copyWith(
                              fontWeight: FontWeight.w500,
                            ),
                          ),
                          const SizedBox(height: 6),
                          Wrap(
                            spacing: 8,
                            runSpacing: 6,
                            children: [
                              Text('PocketNT ${i.version}'),
                              Text(_initialization(b)),
                              _status(b),
                            ],
                          ),
                        ],
                      ),
                    ),
                  ],
                ),
                const SizedBox(height: 18),
                Wrap(
                  spacing: 12,
                  runSpacing: 8,
                  children: [
                    CellarExpressiveAction(
                      prominent: true,
                      onPressed: ready
                          ? () => action(() async {
                              await widget.client.launchPocketNt(
                                b.id,
                                mode: 'desktop',
                              );
                            })
                          : null,
                      icon: const CellarIcon(CellarIcons.desktopWindows),
                      label: Text(
                        b.initialized
                            ? s('Open desktop', '打开桌面')
                            : s('Initialize Windows', '初始化 Windows'),
                      ),
                    ),
                    if (b.initialized)
                      OutlinedButton.icon(
                        onPressed: ready ? () => openExe(b) : null,
                        icon: const CellarIcon(CellarIcons.playArrow),
                        label: Text(s('Run EXE', '运行 EXE')),
                      ),
                  ],
                ),
                if (b.running)
                  Padding(
                    padding: const EdgeInsets.only(top: 10),
                    child: Text(
                      s(
                        'Close the upstream desktop to stop the session.',
                        '关闭上游桌面窗口即可结束会话。',
                      ),
                    ),
                  ),
              ],
            ),
          ),
        ),
        BottleActionGroup(s('Configuration', '配置'), [
          BottleAction(
            s('Windows root filesystem', 'Windows 根文件系统'),
            s(
              'View or copy this Bottle’s Windows data directory',
              '查看或复制此 Bottle 的 Windows 数据目录',
            ),
            CellarIcons.folderOpenOutlined,
            () => rootDetails(b),
          ),
        ]),
        BottleActionGroup(s('Tools', '工具'), [
          BottleAction(
            s('Test console', '测试控制台'),
            s(
              'Run cmd.exe /c ver through this engine',
              '使用此引擎运行 cmd.exe /c ver',
            ),
            CellarIcons.buildOutlined,
            ready && b.initialized
                ? () => action(() async {
                    await widget.client.launchPocketNt(
                      b.id,
                      mode: 'console',
                      executable: 'cmd.exe',
                      arguments: ['/c', 'ver'],
                    );
                  })
                : null,
          ),
          BottleAction(
            s('Logs', '查看日志'),
            b.exitCode == null
                ? s('Inspect launcher and kernel log tails', '查看启动器和内核日志末尾')
                : s('Last exit code: ${b.exitCode}', '上次退出代码：${b.exitCode}'),
            CellarIcons.monitorHeartOutlined,
            () => logs(b),
          ),
        ]),
        BottleActionGroup(s('Maintenance', '维护'), [
          BottleAction(
            s('Delete Bottle', '删除 Bottle'),
            s(
              'Permanently remove this Windows root and local state',
              '永久删除此 Windows 根文件系统及本地状态',
            ),
            CellarIcons.deleteOutline,
            !busy && !b.running ? () => deleteBottle(b) : null,
            destructive: true,
          ),
        ]),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final i = info;
    final b = i?.bottles.where((b) => b.id == selectedId).firstOrNull;
    final theme = Theme.of(context);
    final content = LayoutBuilder(
      builder: (context, constraints) {
        final wide =
            !widget.showEmbeddedHeader &&
            widget.embedded &&
            constraints.maxWidth >= 980;
        final padding = constraints.maxWidth < 600 ? 12.0 : 24.0;
        final errorWidget = error == null
            ? null
            : Padding(
                padding: const EdgeInsets.symmetric(vertical: 12),
                child: CompactSessionError(
                  error.toString(),
                  code: error is CellarException
                      ? (error as CellarException).code
                      : null,
                ),
              );
        if (wide && i != null) {
          return Column(
            children: [
              if (busy) const CellarExpressiveProgress(),
              ?errorWidget,
              Expanded(
                child: Row(
                  children: [
                    SizedBox(
                      width: 342,
                      child: ListView(
                        key: const ValueKey('pocketnt-bottles'),
                        primary: false,
                        padding: const EdgeInsets.fromLTRB(20, 12, 12, 24),
                        children: _master(i, true),
                      ),
                    ),
                    Expanded(
                      child: Padding(
                        padding: const EdgeInsets.fromLTRB(0, 0, 16, 16),
                        child: Material(
                          color: theme.colorScheme.surface,
                          borderRadius: BorderRadius.circular(32),
                          clipBehavior: Clip.antiAlias,
                          child: b == null
                              ? Center(
                                  child: Column(
                                    mainAxisSize: MainAxisSize.min,
                                    children: [
                                      const CellarIconBadge(
                                        CellarIcons.desktopWindowsOutlined,
                                        size: 64,
                                      ),
                                      const SizedBox(height: 16),
                                      Text(
                                        s('Choose Bottle', '选择 Bottle'),
                                        style: theme.textTheme.titleLarge,
                                      ),
                                    ],
                                  ),
                                )
                              : ListView(
                                  key: ValueKey('pocketnt-detail-${b.id}'),
                                  primary: false,
                                  padding: const EdgeInsets.all(24),
                                  children: [_detail(i, b)],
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
        return ListView(
          key: b == null
              ? const ValueKey('pocketnt-bottles')
              : ValueKey('pocketnt-detail-${b.id}'),
          padding: EdgeInsets.fromLTRB(padding, 22, padding, 24),
          children: [
            if (widget.embedded && widget.showEmbeddedHeader && b == null)
              ..._heading(),
            if (busy) const CellarExpressiveProgress(),
            ?errorWidget,
            if (i == null && !busy && error == null)
              const Center(child: CircularProgressIndicator()),
            if (i != null && b == null) ..._master(i, false),
            if (i != null && b != null) ...[
              Align(
                alignment: Alignment.centerLeft,
                child: TextButton.icon(
                  onPressed: () => setState(() => selectedId = null),
                  icon: const CellarIcon(CellarIcons.arrowBack),
                  label: Text(s('All Bottles', '所有 Bottle')),
                ),
              ),
              _detail(i, b),
            ],
          ],
        );
      },
    );
    if (widget.embedded) return content;
    return Scaffold(
      appBar: AppBar(
        title: const Text('PocketNT · Alpha'),
        actions: [
          IconButton(
            onPressed: busy ? null : refresh,
            icon: const CellarIcon(CellarIcons.refresh),
            tooltip: s('Refresh', '刷新'),
          ),
        ],
      ),
      body: content,
    );
  }
}
