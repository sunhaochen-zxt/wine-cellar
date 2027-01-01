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
        } finally {
          await client.close();
        }
        final reopened = StdioCellarClient(
          executable: executable,
          dataDirectory: dir.path,
        );
        try {
          expect((await reopened.listEnvironments()).single.name, '测试环境');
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
}
