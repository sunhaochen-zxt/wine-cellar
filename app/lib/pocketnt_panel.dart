// SPDX-License-Identifier: GPL-3.0-only
import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';

import 'core/pocketnt_client.dart';

class PocketNtPanel extends StatefulWidget {
  const PocketNtPanel({super.key, required this.client});
  final PocketNtClient client;
  @override
  State<PocketNtPanel> createState() => _PocketNtPanelState();
}

class _PocketNtPanelState extends State<PocketNtPanel> {
  PocketNtOverview? info;
  bool busy = false, refreshing = false;
  String? error;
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
      if (mounted) setState(() => error = e.toString());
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
      if (mounted) setState(() => error = e.toString());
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
          title: Text(s('PocketNT logs', 'PocketNT 日志')),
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
              onPressed: () => Clipboard.setData(ClipboardData(text: text)),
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
      if (mounted) setState(() => error = e.toString());
    }
  }

  @override
  Widget build(BuildContext context) {
    final i = info;
    return Scaffold(
      appBar: AppBar(
        title: Text(s('PocketNT Bottles · Alpha', 'PocketNT Bottles · Alpha')),
        actions: [
          IconButton(
            onPressed: busy ? null : refresh,
            icon: const Icon(Icons.refresh),
          ),
        ],
      ),
      body: ListView(
        padding: const EdgeInsets.all(24),
        children: [
          Text(
            s('Independent Windows engine', '独立 Windows 运行引擎'),
            style: Theme.of(context).textTheme.headlineMedium,
          ),
          const SizedBox(height: 8),
          Text(
            s(
              'Official PocketNT runtime; each Bottle owns its own Windows rootfs. Wine Bottles are unchanged. The upstream desktop asks you to accept Windows licensing and download Windows (about 6.4 GB; allow 14 GB disk space). Only run trusted applications; Windows programs can access host files.',
              '独立官方 PocketNT 运行器；每个 Bottle 有自己的 Windows rootfs，不能改为 Wine 引擎。首次启动由上游界面提示 Windows 授权并下载（约 6.4GB，建议预留 14GB）。仅运行可信程序，Windows 程序可能访问主机文件。',
            ),
          ),
          if (busy) const LinearProgressIndicator(),
          if (error != null)
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 12),
              child: SelectableText(
                error!,
                style: TextStyle(color: Theme.of(context).colorScheme.error),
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
                    Text(
                      'PocketNT ${i.version} · ${i.architecture}',
                      style: Theme.of(context).textTheme.titleLarge,
                    ),
                    Text(
                      i.installed
                          ? s('Official runtime installed', '已安装官方运行器')
                          : s('Runtime not installed', '尚未安装运行器'),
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
                        FilledButton.icon(
                          onPressed: busy || i.installed
                              ? null
                              : () => action(() async {
                                  await widget.client.installPocketNt();
                                }),
                          icon: const Icon(Icons.download),
                          label: Text(s('Download runtime', '下载运行器')),
                        ),
                        OutlinedButton(
                          onPressed: busy || i.installed ? null : localInstall,
                          child: Text(s('Import official archive', '导入官方包')),
                        ),
                        OutlinedButton.icon(
                          onPressed: busy
                              ? null
                              : () => Clipboard.setData(
                                  ClipboardData(text: i.downloadUrl),
                                ),
                          icon: const Icon(Icons.copy),
                          label: Text(s('Copy download URL', '复制下载链接')),
                        ),
                        FilledButton.icon(
                          onPressed: busy ? null : newBottle,
                          icon: const Icon(Icons.add),
                          label: Text(
                            s('New PocketNT Bottle', '新建 PocketNT Bottle'),
                          ),
                        ),
                      ],
                    ),
                  ],
                ),
              ),
            ),
            const SizedBox(height: 12),
            for (final b in i.bottles)
              Card(
                child: Padding(
                  padding: const EdgeInsets.all(16),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        b.name,
                        style: Theme.of(context).textTheme.titleLarge,
                      ),
                      Text(
                        'PocketNT · ${b.initialized ? s('Initialized', '已初始化') : s('Not initialized', '未初始化')} · ${b.running ? s('Running', '运行中') : s('Stopped', '已停止')}${b.exitCode != null ? ' · exit ${b.exitCode}' : ''}',
                      ),
                      SelectableText(
                        b.rootfs,
                        style: Theme.of(context).textTheme.bodySmall,
                      ),
                      const SizedBox(height: 10),
                      Wrap(
                        spacing: 10,
                        runSpacing: 8,
                        children: [
                          FilledButton.icon(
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
                            icon: const Icon(Icons.desktop_windows),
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
                            icon: const Icon(Icons.play_arrow),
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
      ),
    );
  }
}
