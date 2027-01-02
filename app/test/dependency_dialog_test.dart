// SPDX-License-Identifier: GPL-3.0-only
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:wine_cellar/core/dependency_client.dart';
import 'package:wine_cellar/core/models.dart';
import 'package:wine_cellar/dependency_dialog.dart';

import 'widget_test.dart' show MockCellar;

class RecipeMock extends MockCellar implements DependencyClient {
  final actions = <String>[];
  static const pin =
      '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef';
  final recipe = const DependencyRecipe(
    name: 'Test redistributable',
    description: 'Fixture recipe',
    provider: 'Fixture provider',
    license: 'Fixture license',
    dependencies: [],
    notices: [],
    supported: false,
    steps: [
      DependencyRecipeStep(
        index: 0,
        kind: 'install_exe',
        filename: 'setup.exe',
        url: 'https://example.invalid/setup.exe',
        checksum: pin,
        arguments: ['/silent'],
        architecture: [],
        supported: true,
      ),
      DependencyRecipeStep(
        index: 1,
        kind: 'override_dll',
        dllName: 'vcruntime140',
        dllMode: 'native,builtin',
        arguments: [],
        architecture: [],
        supported: true,
      ),
      DependencyRecipeStep(
        index: 2,
        kind: 'run_script',
        arguments: [],
        architecture: [],
        supported: false,
        reason: 'Unsupported recipe action: run_script',
      ),
    ],
  );
  @override
  Future<List<DependencyCatalogEntry>> inspectDependencyCatalog(
    String yaml,
    String kind,
  ) async {
    expect(yaml, 'fixture index');
    expect(kind, 'dependencies');
    return const [
      DependencyCatalogEntry(
        id: 'fixture',
        name: 'Fixture dependency',
        description: 'Installer fixture',
        category: 'Essentials',
        manifestPath: 'Essentials/fixture.yml',
      ),
    ];
  }

  @override
  Future<DependencyRecipe> inspectDependency(String yaml) async {
    expect(yaml, 'fixture manifest');
    return recipe;
  }

  CellarSession done(String environmentId, String runtimeId, String exe) {
    final session = CellarSession(
      id: 'step-${actions.length}',
      environmentId: environmentId,
      runtimeId: runtimeId,
      executable: exe,
      state: SessionStatus.exited,
      exitCode: 0,
    );
    sessions.add(session);
    return session;
  }

  @override
  Future<CellarSession> launchDependencyStep({
    required String environmentId,
    required String runtimeId,
    required String manifestYaml,
    required int stepIndex,
    required String localPath,
    required String expectedSha256,
  }) async {
    expect(manifestYaml, 'fixture manifest');
    expect(stepIndex, 0);
    expect(localPath, '/tmp/setup.exe');
    expect(expectedSha256, pin);
    actions.add('installer');
    return done(environmentId, runtimeId, localPath);
  }

  @override
  Future<CellarSession> applyDependencyOverride({
    required String environmentId,
    required String runtimeId,
    required String manifestYaml,
    required int stepIndex,
  }) async {
    expect(manifestYaml, 'fixture manifest');
    expect(stepIndex, 1);
    actions.add('override');
    return done(environmentId, runtimeId, 'reg.exe');
  }
}

void main() {
  test('rejects untrusted URL paths before network', () async {
    await expectLater(
      loadBottlesRecipe('dependencies', '../../secret'),
      throwsFormatException,
    );
    await expectLater(
      loadBottlesRecipe('other', 'index.yml'),
      throwsFormatException,
    );
  });
  for (final width in [390.0, 1200.0]) {
    testWidgets(
      'catalog is opt-in; reviewed dependency steps execute individually at $width',
      (tester) async {
        await tester.binding.setSurfaceSize(Size(width, 900));
        addTearDown(() => tester.binding.setSurfaceSize(null));
        final mock = RecipeMock();
        final bottle = await mock.createEnvironment(
          'Test Bottle',
          EnvironmentTemplate.application,
        );
        final requests = <String>[];
        await tester.pumpWidget(
          MaterialApp(
            home: Builder(
              builder: (ctx) => Scaffold(
                body: TextButton(
                  onPressed: () => showDialog<CellarSession>(
                    context: ctx,
                    builder: (_) => DependencyDialog(
                      client: mock,
                      sessions: mock,
                      bottle: bottle,
                      runtimes: mock.runtimes,
                      loadText: (kind, path) async {
                        requests.add('$kind/$path');
                        return path == 'index.yml'
                            ? 'fixture index'
                            : 'fixture manifest';
                      },
                    ),
                  ),
                  child: const Text('Open'),
                ),
              ),
            ),
          ),
        );
        await tester.tap(find.text('Open'));
        await tester.pumpAndSettle();
        expect(requests, isEmpty);
        await tester.tap(find.text('Load Bottles catalog'));
        await tester.pumpAndSettle();
        expect(requests, ['dependencies/index.yml']);
        await tester.tap(find.text('Fixture dependency'));
        await tester.pumpAndSettle();
        expect(requests, [
          'dependencies/index.yml',
          'dependencies/Essentials/fixture.yml',
        ]);
        expect(find.text('Test redistributable'), findsOneWidget);
        final scrollable = find.descendant(
          of: find.byKey(const ValueKey('dependency-steps-list')),
          matching: find.byType(Scrollable),
        );
        await tester.scrollUntilVisible(
          find.text('Unsupported'),
          100,
          scrollable: scrollable,
        );
        await tester.pumpAndSettle();
        expect(find.text('Unsupported'), findsOneWidget);
        expect(mock.actions, isEmpty);
        final firstStep = find.descendant(
          of: find.byKey(const ValueKey('dependency-step-0')),
          matching: find.text('Review step'),
        );
        await tester.scrollUntilVisible(
          firstStep,
          -100,
          scrollable: scrollable,
        );
        await tester.pumpAndSettle();
        await tester.tap(firstStep);
        await tester.pumpAndSettle();
        expect(find.text('Review and run installer'), findsOneWidget);
        await tester.tap(find.text('Launch verified step'));
        await tester.pumpAndSettle();
        expect(mock.actions, isEmpty);
        final path = find.widgetWithText(TextFormField, 'Absolute EXE path');
        await tester.ensureVisible(path);
        await tester.enterText(path, '/tmp/setup.exe');
        await tester.pumpAndSettle();
        await tester.tap(find.text('Launch verified step'));
        await tester.pumpAndSettle();
        expect(mock.actions, ['installer']);
        expect(find.text('Last dependency step: exited'), findsOneWidget);
        final secondStep = find.descendant(
          of: find.byKey(const ValueKey('dependency-step-1')),
          matching: find.text('Review step'),
        );
        await tester.scrollUntilVisible(
          secondStep,
          100,
          scrollable: scrollable,
        );
        await tester.pumpAndSettle();
        await tester.tap(secondStep);
        await tester.pumpAndSettle();
        expect(find.text('Apply DLL override?'), findsOneWidget);
        await tester.tap(find.text('Cancel'));
        await tester.pumpAndSettle();
        expect(mock.actions, ['installer']);
        await tester.tap(secondStep);
        await tester.pumpAndSettle();
        await tester.tap(find.text('Apply'));
        await tester.pumpAndSettle();
        expect(mock.actions, ['installer', 'override']);
        expect(tester.takeException(), isNull);
        await tester.pumpWidget(const SizedBox.shrink());
      },
    );
  }
}
