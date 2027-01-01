// SPDX-License-Identifier: GPL-3.0-only
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:wine_cellar/core/models.dart';
import 'package:wine_cellar/core/stdio_client.dart';

void main() {
  final executable = Platform.environment['WINE_CELLAR_TEST_CORE'];
  test(
    'real Rust IPC: hello, create, errors, reopen',
    () async {
      final dir = await Directory.systemTemp.createTemp('wine-cellar-test-');
      try {
        final client = StdioCellarClient(
          executable: executable,
          dataDirectory: dir.path,
        );
        try {
          expect((await client.hello()).platform, 'linux');
          final components = await client.listComponents();
          expect(
            components.any(
              (c) =>
                  c.key.id == 'dxvk' && c.key.version == '3.1' && !c.installed,
            ),
            isTrue,
          );
          expect(await client.listEnvironments(), isEmpty);
          final env = await client.createEnvironment(
            '测试环境',
            EnvironmentTemplate.custom,
          );
          expect(env.name, '测试环境');
          await expectLater(
            client.createEnvironment('测试环境', EnvironmentTemplate.custom),
            throwsA(
              isA<CellarException>().having(
                (e) => e.code,
                'code',
                'duplicate_name',
              ),
            ),
          );
          expect((await client.listEnvironments()).single.id, env.id);
          final renamed = await client.renameEnvironment(env.id, '重命名');
          expect(renamed.id, env.id);
          expect(renamed.name, '重命名');
        } finally {
          await client.close();
        }
        final reopened = StdioCellarClient(
          executable: executable,
          dataDirectory: dir.path,
        );
        try {
          expect((await reopened.listEnvironments()).single.name, '重命名');
        } finally {
          await reopened.close();
        }
      } finally {
        await dir.delete(recursive: true);
      }
    },
    skip: executable == null
        ? 'Set WINE_CELLAR_TEST_CORE to the built Rust binary'
        : false,
  );
  test(
    'real IPC: typed launch, logs and exit via controlled runner',
    () async {
      final dir = await Directory.systemTemp.createTemp('wine-cellar-session-');
      try {
        final bin = await Directory('${dir.path}/bin').create();
        Future<void> script(String path, String content) async {
          await File(path).writeAsString(content);
          final chmod = await Process.run('chmod', ['700', path]);
          expect(chmod.exitCode, 0);
        }

        await script('${bin.path}/wine', r'''#!/bin/sh
if [ "$1" = wineboot.exe ]; then
  : > "$WINEPREFIX/system.reg"
  : > "$WINEPREFIX/user.reg"
else
  printf 'dart IPC fixture: %s\n' "$2"
  exit 7
fi
''');
        await script('${bin.path}/wineserver', '#!/bin/sh\nexit 0\n');
        // A fixed local wrapper is test infrastructure, not an IPC command.
        final wrapper = '${dir.path}/core-wrapper';
        String quote(String value) => "'${value.replaceAll("'", "'\\''")}'";
        await script(
          wrapper,
          '#!/bin/sh\nexport PATH=${quote(bin.path)}:/usr/bin:/bin\nexec ${quote(executable!)} "\$@"\n',
        );
        final exe = await File('${dir.path}/test.exe')
            .writeAsString('MZ fixture');
        final client = StdioCellarClient(
          executable: wrapper,
          dataDirectory: '${dir.path}/data',
        );
        try {
          final env = await client.createEnvironment(
            'IPC session',
            EnvironmentTemplate.custom,
          );
          final runner = (await client.listRuntimes()).first;
          final preferred = await client.setLaunchSettings(
            env.id,
            const LaunchSettings(),
            SyncPreference.runnerDefault,
            updateDefaultRunner: true,
            defaultRuntimeId: runner.id,
          );
          expect(preferred.defaultRuntimeId, runner.id);
          expect(preferred.managedRuntimeId, isNull);
          expect(
            (await client.listEnvironments()).single.defaultRuntimeId,
            runner.id,
          );
          final saved = await client.registerApplication(
            'Fixture shortcut',
            LaunchRequest(
              environmentId: env.id,
              runtimeId: runner.id,
              executable: exe.path,
              arguments: const ['literal; argument'],
            ),
          );
          expect((await client.listApplications()).single.id, saved.id);
          final edited = await client.updateApplication(
            saved.id,
            ApplicationEdit(
              name: 'Edited fixture',
              executable: exe.path,
              arguments: const ['updated; argument', ''],
              display: DisplayPreference.auto,
            ),
          );
          expect(edited.id, saved.id);
          expect(edited.launch.arguments, ['updated; argument', '']);
          expect(edited.launch.runtimeId, saved.launch.runtimeId);
          final session = await client.launchApplication(saved.id);
          final limit = DateTime.now().add(const Duration(seconds: 5));
          late CellarSession finalSession;
          do {
            finalSession = (await client.listSessions()).singleWhere(
              (s) => s.id == session.id,
            );
            if (finalSession.state.terminal) break;
            await Future<void>.delayed(const Duration(milliseconds: 30));
          } while (DateTime.now().isBefore(limit));
          expect(finalSession.state, SessionStatus.exited);
          expect(finalSession.exitCode, 7);
          final logs = await client.sessionLogs(session.id);
          expect(
            logs.entries.map((e) => e.text).join(),
            contains('dart IPC fixture: updated; argument'),
          );
          await client.removeApplication(saved.id);
          expect(await client.listApplications(), isEmpty);
          expect(await exe.exists(), isTrue);
        } finally {
          await client.close();
        }
      } finally {
        await dir.delete(recursive: true);
      }
    },
    skip: executable == null
        ? 'Set WINE_CELLAR_TEST_CORE to the built Rust binary'
        : false,
  );
}
