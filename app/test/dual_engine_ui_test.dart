// SPDX-License-Identifier: GPL-3.0-only
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:wine_cellar/core/models.dart';
import 'package:wine_cellar/core/pocketnt_client.dart';
import 'package:wine_cellar/main.dart';
import 'package:wine_cellar/pocketnt_panel.dart';

import 'widget_test.dart' show MockCellar, openBottle;

class DualEngineMock extends MockCellar implements PocketNtClient {
  bool pocketSupported = true;
  final deletedPocketNt = <(String, String)>[];
  final pocket = <PocketNtBottle>[
    const PocketNtBottle(
      'pnt-one',
      'Pocket workspace',
      '/test/pocketnt',
      true,
      false,
      0,
    ),
  ];

  @override
  Future<HostInfo> hello() async {
    final host = await super.hello();
    return HostInfo('linux', 'x86_64', [
      ...host.capabilities,
      if (pocketSupported)
        const Capability('pocketnt_engine', true, 'Test provider'),
    ]);
  }

  @override
  Future<PocketNtOverview> pocketNtOverview() async => PocketNtOverview(
    '0.6.3',
    'x86_64',
    true,
    true,
    'https://example.invalid/pocketnt',
    pocket,
  );

  @override
  Future<void> createPocketNtBottle(String name) async {
    pocket.add(PocketNtBottle('new', name, '/test/new', false, false, null));
  }

  @override
  Future<void> deletePocketNtBottle(
    String bottleId,
    String confirmedName,
  ) async {
    deletedPocketNt.add((bottleId, confirmedName));
    pocket.removeWhere((b) => b.id == bottleId && b.name == confirmedName);
  }

  @override
  Future<PocketNtOverview> installPocketNt({String? localArchive}) =>
      pocketNtOverview();

  @override
  Future<PocketNtOverview> launchPocketNt(
    String bottleId, {
    required String mode,
    String? executable,
    List<String> arguments = const [],
  }) => pocketNtOverview();

  @override
  Future<String> pocketNtLogs(String bottleId) async => 'PocketNT test output';
}

void main() {
  for (final width in [390.0, 1280.0]) {
    testWidgets('engine navigation and Wine search stay separate at $width', (
      tester,
    ) async {
      await tester.binding.setSurfaceSize(Size(width, 900));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final mock = DualEngineMock();
      final office = await mock.createEnvironment(
        'Wine office',
        EnvironmentTemplate.application,
      );
      await mock.createEnvironment('Wine game', EnvironmentTemplate.gaming);
      await tester.pumpWidget(CellarApp(client: mock));
      await tester.pumpAndSettle();
      expect(find.text('Wine office'), findsOneWidget);
      expect(find.text('Pocket workspace'), findsNothing);
      final search = find.byKey(const ValueKey('bottle-search'));
      await tester.enterText(search, 'office');
      await tester.pumpAndSettle();
      expect(find.text('Wine game'), findsNothing);
      await tester.tap(find.byTooltip('Clear search'));
      await tester.pumpAndSettle();
      expect(find.text('Wine game'), findsOneWidget);
      await tester.tap(find.text('PocketNT · Alpha'));
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('pocketnt-bottles')), findsOneWidget);
      final pocketScroll = find
          .descendant(
            of: find.byKey(const ValueKey('pocketnt-bottles')),
            matching: find.byType(Scrollable),
          )
          .first;
      await tester.scrollUntilVisible(
        find.text('Pocket workspace'),
        160,
        scrollable: pocketScroll,
      );
      expect(find.text('Pocket workspace'), findsOneWidget);
      expect(find.text('Wine office'), findsNothing);
      expect(find.text('New PocketNT Bottle'), findsOneWidget);
      expect(find.text('Switch Wine runner'), findsNothing);
      await tester.scrollUntilVisible(
        find.text('Wine'),
        -160,
        scrollable: pocketScroll,
      );
      await tester.tap(find.text('Wine'));
      await tester.pumpAndSettle();
      expect(find.text('Wine office'), findsOneWidget);
      expect(find.text('Pocket workspace'), findsNothing);
      await openBottle(tester, office.id);
      expect(find.byTooltip('Launch defaults'), findsOneWidget);
      expect(find.text('New PocketNT Bottle'), findsNothing);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    });
  }

  for (final width in [390.0, 1280.0]) {
    testWidgets('PocketNT detail and confirmed deletion at $width', (
      tester,
    ) async {
      await tester.binding.setSurfaceSize(Size(width, 900));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final mock = DualEngineMock();
      await tester.pumpWidget(CellarApp(client: mock));
      await tester.pumpAndSettle();
      await tester.tap(find.text('PocketNT · Alpha'));
      await tester.pumpAndSettle();
      expect(find.text('Delete Bottle'), findsNothing);
      expect(find.text('Logs'), findsNothing);
      expect(find.text('/test/pocketnt'), findsNothing);
      final card = find.byKey(const ValueKey('open-pocketnt-pnt-one'));
      await tester.ensureVisible(card);
      await tester.tap(card);
      await tester.pumpAndSettle();
      final details = find.byKey(const ValueKey('pocketnt-detail-pnt-one'));
      expect(details, findsOneWidget);
      final scroll = find
          .descendant(of: details, matching: find.byType(Scrollable))
          .first;
      await tester.scrollUntilVisible(
        find.text('Delete Bottle'),
        120,
        scrollable: scroll,
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Delete Bottle'));
      await tester.pumpAndSettle();
      expect(find.text('Permanently delete Pocket workspace?'), findsOneWidget);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(mock.deletedPocketNt, isEmpty);
      await tester.tap(find.text('Delete Bottle'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Permanently delete Bottle'));
      await tester.pumpAndSettle();
      expect(mock.deletedPocketNt, [('pnt-one', 'Pocket workspace')]);
      expect(find.byKey(const ValueKey('pocketnt-bottles')), findsOneWidget);
      expect(find.text('Pocket workspace'), findsNothing);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    });
  }

  testWidgets('Running PocketNT Bottle cannot be deleted', (tester) async {
    await tester.binding.setSurfaceSize(const Size(1280, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = DualEngineMock();
    mock.pocket[0] = const PocketNtBottle(
      'pnt-one',
      'Pocket workspace',
      '/test/pocketnt',
      true,
      true,
      null,
    );
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    await tester.tap(find.text('PocketNT · Alpha'));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('open-pocketnt-pnt-one')));
    await tester.pumpAndSettle();
    final details = find.byKey(const ValueKey('pocketnt-detail-pnt-one'));
    await tester.scrollUntilVisible(
      find.text('Delete Bottle'),
      120,
      scrollable: find
          .descendant(of: details, matching: find.byType(Scrollable))
          .first,
    );
    final deletion = tester.widget<ListTile>(
      find
          .ancestor(
            of: find.text('Delete Bottle'),
            matching: find.byType(ListTile),
          )
          .first,
    );
    expect(deletion.onTap, isNull);
    expect(mock.deletedPocketNt, isEmpty);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('resizing keeps the PocketNT provider instance', (tester) async {
    await tester.binding.setSurfaceSize(const Size(1280, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = DualEngineMock();
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    await tester.tap(find.text('PocketNT · Alpha'));
    await tester.pumpAndSettle();
    final provider = tester.state(find.byType(PocketNtPanel));
    await tester.binding.setSurfaceSize(const Size(390, 900));
    await tester.pumpAndSettle();
    expect(tester.state(find.byType(PocketNtPanel)), same(provider));
    await tester.binding.setSurfaceSize(const Size(1280, 900));
    await tester.pumpAndSettle();
    expect(tester.state(find.byType(PocketNtPanel)), same(provider));
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('PocketNT is hidden with an older core', (tester) async {
    final mock = DualEngineMock()..pocketSupported = false;
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    expect(find.text('PocketNT · Alpha'), findsNothing);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('session display offers transcript copy and collapse', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1100, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = MockCellar();
    final bottle = await mock.createEnvironment(
      'Wine office',
      EnvironmentTemplate.application,
    );
    mock.sessions.add(
      CellarSession(
        id: 'session-1',
        environmentId: bottle.id,
        runtimeId: 'wine',
        executable: '/test/long/path/program.exe',
        state: SessionStatus.exited,
        exitCode: 0,
      ),
    );
    await tester.pumpWidget(CellarApp(client: mock));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Sessions'));
    await tester.pumpAndSettle();
    expect(find.text('program.exe'), findsOneWidget);
    expect(find.text('exited'), findsOneWidget);
    expect(find.text('System wine'), findsNothing);
    expect(find.text('View logs'), findsNothing);
    await tester.tap(find.byKey(const ValueKey('session-session-1')));
    await tester.pumpAndSettle();
    expect(find.text('System wine'), findsOneWidget);
    await tester.tap(find.text('View logs'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Fixture output'), findsOneWidget);
    expect(find.byTooltip('Copy logs'), findsOneWidget);
    await tester.tap(find.byTooltip('Hide logs'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Fixture output'), findsNothing);
    await tester.tap(find.byTooltip('All sessions'));
    await tester.pumpAndSettle();
    expect(find.text('program.exe'), findsOneWidget);
    expect(find.text('View logs'), findsNothing);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });
}
