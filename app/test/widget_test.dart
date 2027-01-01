// SPDX-License-Identifier: GPL-3.0-only
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:wine_cellar/core/client.dart';
import 'package:wine_cellar/core/models.dart';
import 'package:wine_cellar/main.dart';

class MockCellar implements CellarClient {
  final environments = <CellarEnvironment>[];
  @override
  Future<HostInfo> hello() async => const HostInfo('mock', 'test', [
    Capability('runtime_discovery', true, 'Mock host capability'),
  ]);
  @override
  Future<List<CellarEnvironment>> listEnvironments() async => [...environments];
  @override
  Future<CellarEnvironment> createEnvironment(
    String name,
    EnvironmentTemplate template,
  ) async {
    final env = CellarEnvironment(
      'mock-${environments.length}',
      name,
      template,
    );
    environments.add(env);
    return env;
  }

  @override
  Future<List<RuntimeInfo>> listRuntimes() async => [
    const RuntimeInfo('wine', 'System wine', '/usr/bin/wine'),
  ];
  @override
  Future<void> close() async {}
}

void main() {
  testWidgets('creates a profile via the typed client', (tester) async {
    final mock = MockCellar();
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    expect(find.text('Your cellar is empty'), findsOneWidget);
    await tester.tap(find.text('New environment'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Create'));
    await tester.pumpAndSettle();
    expect(find.text('Enter a name'), findsOneWidget);
    await tester.enterText(find.byType(TextFormField), 'Office');
    await tester.tap(find.text('Create'));
    await tester.pumpAndSettle();
    expect(find.text('Office'), findsOneWidget);
    expect(mock.environments.single.name, 'Office');
  });

  testWidgets('displays runtime and capability data', (tester) async {
    await tester.binding.setSurfaceSize(const Size(1200, 800));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    await tester.pumpWidget(CellarApp(client: MockCellar()));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Components'));
    await tester.pumpAndSettle();
    expect(find.text('System wine'), findsOneWidget);
    await tester.tap(find.text('Settings'));
    await tester.pumpAndSettle();
    expect(find.text('Mock host capability'), findsOneWidget);
  });
}
