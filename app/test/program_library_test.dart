// SPDX-License-Identifier: GPL-3.0-only
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:wine_cellar/core/models.dart';
import 'package:wine_cellar/exe_path_field.dart';
import 'package:wine_cellar/main.dart';
import 'package:wine_cellar/program_icons.dart';

import 'widget_test.dart' show MockCellar;

Uint8List dib() {
  final b = Uint8List(64), v = ByteData.sublistView(b);
  v.setUint32(0, 40, Endian.little);
  v.setUint32(4, 2, Endian.little);
  v.setUint32(8, 4, Endian.little); // XOR + AND heights.
  v.setUint16(12, 1, Endian.little);
  v.setUint16(14, 32, Endian.little);
  // Red, blue, green and fully transparent pixels, bottom-up BGRA.
  b.setRange(40, 56, [
    0,
    0,
    255,
    255,
    255,
    0,
    0,
    255,
    0,
    255,
    0,
    255,
    0,
    0,
    0,
    0,
  ]);
  return b;
}

Uint8List ico() {
  final image = dib();
  final b = Uint8List(22 + image.length), v = ByteData.sublistView(b);
  v.setUint16(2, 1, Endian.little);
  v.setUint16(4, 1, Endian.little);
  b[6] = b[7] = 2;
  v.setUint16(10, 1, Endian.little);
  v.setUint16(12, 32, Endian.little);
  v.setUint32(14, image.length, Endian.little);
  v.setUint32(18, 22, Endian.little);
  b.setRange(22, b.length, image);
  return b;
}

Uint8List pe({required bool x64}) {
  final b = Uint8List(0x800), v = ByteData.sublistView(b);
  void u16(int at, int n) => v.setUint16(at, n, Endian.little);
  void u32(int at, int n) => v.setUint32(at, n, Endian.little);
  const peAt = 0x80, optionalAt = peAt + 24, raw = 0x400, rva = 0x1000;
  final optionalSize = x64 ? 0xf0 : 0xe0;
  final directories = x64 ? 112 : 96;
  b[0] = 0x4d;
  b[1] = 0x5a;
  u32(60, peAt);
  u32(peAt, 0x4550);
  u16(peAt + 6, 1);
  u16(peAt + 20, optionalSize);
  u16(optionalAt, x64 ? 0x20b : 0x10b);
  u32(optionalAt + directories - 4, 16);
  u32(optionalAt + directories + 16, rva);
  u32(optionalAt + directories + 20, 0x400);
  final section = optionalAt + optionalSize;
  u32(section + 12, rva);
  u32(section + 16, 0x400);
  u32(section + 20, raw);
  void directory(int at, List<(int, int)> entries) {
    u16(raw + at + 14, entries.length);
    for (var i = 0; i < entries.length; i++) {
      u32(raw + at + 16 + i * 8, entries[i].$1);
      u32(raw + at + 20 + i * 8, entries[i].$2);
    }
  }

  directory(0, [(3, 0x80000030), (14, 0x80000070)]);
  directory(0x30, [(1, 0x80000050)]);
  directory(0x50, [(1033, 0xb0)]);
  directory(0x70, [(101, 0x80000090)]);
  directory(0x90, [(1033, 0xc0)]);
  final image = dib();
  u32(raw + 0xb0, rva + 0x100);
  u32(raw + 0xb4, image.length);
  u32(raw + 0xc0, rva + 0xe0);
  u32(raw + 0xc4, 20);
  u16(raw + 0xe2, 1);
  u16(raw + 0xe4, 1);
  b[raw + 0xe6] = b[raw + 0xe7] = 2;
  u16(raw + 0xea, 1);
  u16(raw + 0xec, 32);
  u32(raw + 0xee, image.length);
  u16(raw + 0xf2, 1);
  b.setRange(raw + 0x100, raw + 0x100 + image.length, image);
  return b;
}

void main() {
  test('bounded PE32, PE64 and ICO extraction using real icon resources', () {
    final dir = Directory.systemTemp.createTempSync('cellar-icon');
    addTearDown(() => dir.deleteSync(recursive: true));
    final icon = File('${dir.path}/fixture.ico')..writeAsBytesSync(ico());
    final png = extractWindowsIcon(icon.path);
    expect(png, isNotNull);
    expect(png!.sublist(0, 8), [137, 80, 78, 71, 13, 10, 26, 10]);
    final header = ByteData.sublistView(png);
    expect(header.getUint32(16), 2);
    expect(header.getUint32(20), 2);
    // Single generated IDAT payload, verify the actual decoded pixel rows.
    final n = header.getUint32(33);
    expect(zlib.decode(png.sublist(41, 41 + n)), [
      0,
      0,
      255,
      0,
      255,
      0,
      0,
      0,
      0,
      0,
      255,
      0,
      0,
      255,
      0,
      0,
      255,
      255,
    ]);
    for (final x64 in [false, true]) {
      final exe = File('${dir.path}/fixture-$x64.exe')
        ..writeAsBytesSync(pe(x64: x64));
      expect(extractWindowsIcon(exe.path), png);
      expect(extractWindowsIcon(exe.path, index: -101), png);
      expect(extractWindowsIcon(exe.path, index: 2), isNull);
      exe.writeAsBytesSync(pe(x64: x64).sublist(0, 0x480));
      expect(extractWindowsIcon(exe.path), isNull);
    }
    icon.writeAsBytesSync([0, 0, 1]);
    expect(extractWindowsIcon(icon.path), isNull);
    expect(extractWindowsIcon('${dir.path}/absent.exe'), isNull);
  });

  test('old or discovered shortcut metadata is compatible', () {
    final json = {
      'id': 'legacy',
      'name': 'Tool',
      'launch': {
        'environment_id': 'b',
        'runtime_id': 'r',
        'executable': '/app.exe',
        'arguments': [],
      },
    };
    expect(CellarApplication.fromJson(json).iconPath, isNull);
    final app = CellarApplication.fromJson({
      ...json,
      'icon_path': '/icon.dll',
      'icon_index': -101,
    });
    expect(app.iconPath, '/icon.dll');
    expect(app.iconIndex, -101);
  });

  testWidgets('file chooser path, cancel and MSI filter stay literal', (
    tester,
  ) async {
    final c = TextEditingController(text: '/old.exe');
    addTearDown(c.dispose);
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    var next = '/with spaces/选择.EXE';
    Map<dynamic, dynamic>? options;
    messenger.setMockMethodCallHandler(localFileChooserChannel, (call) async {
      options = call.arguments as Map;
      expect(call.method, 'chooseExe');
      return next.isEmpty ? null : next;
    });
    addTearDown(
      () => messenger.setMockMethodCallHandler(localFileChooserChannel, null),
    );
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(body: ExePathField(controller: c, allowMsi: true)),
      ),
    );
    await tester.tap(find.byTooltip('Choose Windows installer'));
    await tester.pumpAndSettle();
    expect(options?['allow_msi'], isTrue);
    expect(c.text, '/with spaces/选择.EXE');
    next = '';
    await tester.tap(find.byTooltip('Choose Windows installer'));
    await tester.pumpAndSettle();
    expect(c.text, '/with spaces/选择.EXE');
    next = '/installer.msi';
    await tester.tap(find.byTooltip('Choose Windows installer'));
    await tester.pumpAndSettle();
    expect(c.text, '/installer.msi');
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets(
    'library search by path or bottle, sorting, direct shortcut entry',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(1280, 900));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final mock = MockCellar();
      final work = await mock.createEnvironment(
        'Office work',
        EnvironmentTemplate.application,
      );
      final games = await mock.createEnvironment(
        'Games',
        EnvironmentTemplate.gaming,
      );
      await mock.registerApplication(
        'Zeta',
        LaunchRequest(
          environmentId: work.id,
          runtimeId: 'wine',
          executable: '/tools/zeta.exe',
        ),
      );
      await mock.registerApplication(
        'Alpha',
        LaunchRequest(
          environmentId: games.id,
          runtimeId: 'wine',
          executable: '/games/special.exe',
        ),
      );
      await tester.pumpWidget(CellarApp(client: mock));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Library'));
      await tester.pumpAndSettle();
      expect(
        tester.getTopLeft(find.text('Alpha')).dy,
        lessThan(tester.getTopLeft(find.text('Zeta')).dy),
      );
      final search = find.byKey(const ValueKey('application-search'));
      await tester.enterText(search, 'office');
      await tester.pumpAndSettle();
      expect(find.text('Zeta'), findsOneWidget);
      expect(find.text('Alpha'), findsNothing);
      await tester.enterText(search, 'special.exe');
      await tester.pumpAndSettle();
      expect(find.text('Alpha'), findsOneWidget);
      expect(find.text('Zeta'), findsNothing);
      await tester.tap(find.byTooltip('Clear search'));
      await tester.tap(find.byKey(const ValueKey('application-sort')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Recently added').last);
      await tester.pumpAndSettle();
      expect(find.text('Alpha'), findsOneWidget);
      await tester.tap(find.text('Add shortcut'));
      await tester.pumpAndSettle();
      expect(find.text('Choose Bottle'), findsOneWidget);
      await tester.tap(find.text('Office work').last);
      await tester.pumpAndSettle();
      expect(find.text('Add shortcut · Office work'), findsOneWidget);
      expect(find.byTooltip('Choose Windows EXE'), findsOneWidget);
      await tester.pumpWidget(const SizedBox.shrink());
      expect(tester.takeException(), isNull);
    },
  );
}
