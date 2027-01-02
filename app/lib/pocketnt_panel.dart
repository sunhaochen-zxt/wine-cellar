// SPDX-License-Identifier: GPL-3.0-only
import 'dart:async';

import 'package:material_ui/material_ui.dart';

import 'cellar_icons.dart';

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
    super.dispose();
  }

  Future<void> refresh() async {
    if (refreshing || busy) return;
    refreshing = true;
    try {
      final v = await widget.client.pocketNtOverview();
      if (mounted) {
        setState(() {
          info = v;
          error = null;
        });
      }
    } catch (e) {
      if (mounted) setState(() => error = e);
    } finally {
      refreshing = false;
    }
  }

  Future<void> action(Future<void> Function() run) async {
    if (busy) return;
    setState(() {
      busy = true;
      error = null;
    });
    try {
      await run();
      if (mounted) {
        final v = await widget.client.pocketNtOverview();
        if (mounted) setState(() => info = v);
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

  @override
  Widget build(BuildContext context) {
    final i = info;
    final content = LayoutBuilder(
      builder: (context, constraints) {
        final padding = constraints.maxWidth < 600
            ? 12.0
            : constraints.maxWidth > 1240
            ? (constraints.maxWidth - 1200) / 2
            : 24.0;
        return ListView(
          key: const ValueKey('pocketnt-bottles'),
          padding: EdgeInsets.fromLTRB(padding, 22, padding, 24),
          children: [
            if (widget.embedded && widget.showEmbeddedHeader) ...[
              Text(
                'Bottles',
                style: Theme.of(context).textTheme.headlineMedium?.copyWith(
                  fontWeight: FontWeight.w700,
                  letterSpacing: -.65,
                ),
              ),
              const SizedBox(height: 4),
              Text(
                s(
                  'Independent environments for your Windows applications.',
                  '为你的 Windows 应用提供独立环境。',
                ),
                style: Theme.of(context).textTheme.bodyMedium?.copyWith(
                  color: Theme.of(context).colorScheme.onSurfaceVariant,
                ),
              ),
              const SizedBox(height: 18),
              if (widget.engineSelector != null) widget.engineSelector!,
            ],
            Row(
              children: [
                Expanded(
                  child: Text(
                    s('Independent Windows engine', '独立 Windows 运行引擎'),
                    style: Theme.of(context).textTheme.titleLarge
                        ?.copyWith(fontWeight: FontWeight.w600),
                  ),
                ),
                IconButton(
                  tooltip: s('Refresh runtime', '刷新运行器'),
                  onPressed: busy ? null : refresh,
                  icon: const CellarIcon(CellarIcons.refresh),
                ),
              ],
            ),
            const SizedBox(height: 8),
            Text(
              s(
                'PocketNT Bottles use independent Windows root filesystems. First launch requires Windows licensing and a download (~6.4 GB; reserve 14 GB). Only run trusted programs: this is not a security sandbox.',
                'PocketNT Bottle 使用独立 Windows 根文件系统。首次启动需确认 Windows 授权并下载（约 6.4 GB，预留 14 GB）。仅运行可信程序；这不是安全沙箱。',
              ),
            ),
            if (busy) const CellarExpressiveProgress(),
            if (error != null)
              Padding(
                padding: const EdgeInsets.symmetric(vertical: 12),
                child: CompactSessionError(
                  error.toString(),
                  code: error is CellarException
                      ? (error as CellarException).code
                      : null,
                ),
              ),
            if (i == null && !busy && error == null)
              const Center(child: CircularProgressIndicator()),
            if (i != null) ...[
              const SizedBox(height: 16),
              Card(
                child: Padding(
                  padding: const EdgeInsets.all(16),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Row(
                        children: [
                          const CellarIconBadge(
                            CellarIcons.desktopWindowsOutlined,
                            size: 44,
                          ),
                          const SizedBox(width: 12),
                          Expanded(
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                Text(
                                  'PocketNT ${i.version} · ${i.architecture}',
                                  style: Theme.of(context).textTheme.titleLarge
                                      ?.copyWith(fontWeight: FontWeight.w600),
                                ),
                                const SizedBox(height: 4),
                                CellarStatusPill(
                                  i.installed
                                      ? s(
                                          'Official runtime installed',
                                          '已安装官方运行器',
                                        )
                                      : s('Runtime not installed', '尚未安装运行器'),
                                  positive: i.installed,
                                  icon: i.installed
                                      ? CellarIcons.verifiedOutlined
                                      : CellarIcons.downloadOutlined,
                                ),
                              ],
                            ),
                          ),
                        ],
                      ),
                      if (!i.pagesSupported)
                        Text(
                          s(
                            'Requires 4 KiB memory pages.',
                            '当前系统不支持，需 4 KiB 内存页。',
                          ),
                        ),
                      const SizedBox(height: 12),
                      Wrap(
                        spacing: 10,
                        runSpacing: 8,
                        children: [
                          if (!i.installed)
                            CellarExpressiveAction(
                              onPressed: busy
                                  ? null
                                  : () => action(() async {
                                      await widget.client.installPocketNt();
                                    }),
                              icon: const CellarIcon(CellarIcons.download),
                              label: Text(s('Download runtime', '下载运行器')),
                            ),
                          if (!i.installed)
                            OutlinedButton(
                              onPressed: busy ? null : localInstall,
                              child: Text(
                                s('Import official archive', '导入官方包'),
                              ),
                            ),
                          TextButton.icon(
                            onPressed: busy
                                ? null
                                : () => Clipboard.setData(
                                    ClipboardData(text: i.downloadUrl),
                                  ),
                            icon: const CellarIcon(CellarIcons.copy),
                            label: Text(s('Copy download URL', '复制下载链接')),
                          ),
                        ],
                      ),
                    ],
                  ),
                ),
              ),
              const SizedBox(height: 12),
              Wrap(
                spacing: 12,
                runSpacing: 8,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  CellarExpressiveAction(
                    onPressed: busy ? null : newBottle,
                    icon: const CellarIcon(CellarIcons.add),
                    label: Text(s('New PocketNT Bottle', '新建 PocketNT Bottle')),
                  ),
                  CellarStatusPill(
                    s(
                      '${i.bottles.length} Bottles',
                      '${i.bottles.length} 个 Bottle',
                    ),
                  ),
                ],
              ),
              const SizedBox(height: 8),
              if (i.bottles.isEmpty)
                Card(
                  child: Padding(
                    padding: const EdgeInsets.all(16),
                    child: Text(
                      s(
                        'Create a PocketNT Bottle to begin.',
                        '新建 PocketNT Bottle 以开始使用。',
                      ),
                    ),
                  ),
                ),
              for (final b in i.bottles)
                Card(
                  child: Padding(
                    padding: const EdgeInsets.all(16),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Row(
                          children: [
                            const CellarIconBadge(
                              CellarIcons.desktopWindowsOutlined,
                              size: 42,
                            ),
                            const SizedBox(width: 12),
                            Expanded(
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                children: [
                                  Text(
                                    b.name,
                                    style: Theme.of(context)
                                        .textTheme
                                        .titleLarge
                                        ?.copyWith(fontWeight: FontWeight.w600),
                                  ),
                                  const SizedBox(height: 5),
                                  Wrap(
                                    spacing: 6,
                                    runSpacing: 5,
                                    children: [
                                      CellarStatusPill(
                                        b.initialized
                                            ? s('Initialized', '已初始化')
                                            : s('Not initialized', '未初始化'),
                                      ),
                                      CellarStatusPill(
                                        b.running
                                            ? s('Running', '运行中')
                                            : s('Stopped', '已停止'),
                                        positive: b.running,
                                      ),
                                      if (b.exitCode != null)
                                        CellarStatusPill(
                                          s(
                                            'Exit code: ${b.exitCode}',
                                            '退出代码：${b.exitCode}',
                                          ),
                                          positive: b.exitCode == 0,
                                          warning: b.exitCode != 0,
                                        ),
                                    ],
                                  ),
                                ],
                              ),
                            ),
                          ],
                        ),
                        const SizedBox(height: 8),
                        SelectableText(
                          b.rootfs,
                          style: Theme.of(context).textTheme.bodySmall,
                        ),
                        const SizedBox(height: 10),
                        Wrap(
                          spacing: 10,
                          runSpacing: 8,
                          children: [
                            CellarExpressiveAction(
                              onPressed:
                                  busy ||
                                      b.running ||
                                      !i.installed ||
                                      !i.pagesSupported
                                  ? null
                                  : () => action(() async {
                                      await widget.client.launchPocketNt(
                                        b.id,
                                        mode: 'desktop',
                                      );
                                    }),
                              icon: const CellarIcon(
                                CellarIcons.desktopWindows,
                              ),
                              label: Text(
                                b.initialized
                                    ? s('Open desktop', '打开桌面')
                                    : s('Initialize Windows', '初始化 Windows'),
                              ),
                            ),
                            OutlinedButton.icon(
                              onPressed:
                                  busy ||
                                      b.running ||
                                      !i.installed ||
                                      !b.initialized
                                  ? null
                                  : () => openExe(b),
                              icon: const CellarIcon(CellarIcons.playArrow),
                              label: Text(s('Run EXE', '运行 EXE')),
                            ),
                            OutlinedButton(
                              onPressed:
                                  busy ||
                                      b.running ||
                                      !i.installed ||
                                      !b.initialized
                                  ? null
                                  : () => action(() async {
                                      await widget.client.launchPocketNt(
                                        b.id,
                                        mode: 'console',
                                        executable: 'cmd.exe',
                                        arguments: ['/c', 'ver'],
                                      );
                                    }),
                              child: Text(s('Test console', '测试控制台')),
                            ),
                            TextButton(
                              onPressed: () => logs(b),
                              child: Text(s('Logs', '查看日志')),
                            ),
                          ],
                        ),
                        if (b.running)
                          Text(
                            s(
                              'Close the upstream desktop to stop the session.',
                              '关闭上游桌面窗口即可结束会话。',
                            ),
                          ),
                      ],
                    ),
                  ),
                ),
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
