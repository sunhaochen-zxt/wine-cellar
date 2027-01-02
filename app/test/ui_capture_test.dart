// SPDX-License-Identifier: GPL-3.0-only
// Optional capture of the actual Flutter widgets with illustrative fixture data.
// WINE_CELLAR_CAPTURE_DIR enables PNG output without affecting normal tests.
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:wine_cellar/cellar_icons.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:wine_cellar/cellar_localizations.dart';
import 'package:wine_cellar/core/models.dart';
import 'package:wine_cellar/main.dart';

import 'dual_engine_ui_test.dart' show DualEngineMock;
import 'frontend_polish_test.dart' show component;
import 'widget_test.dart' show openBottle;

void main() {
  final output = Platform.environment['WINE_CELLAR_CAPTURE_DIR'];
  testWidgets('capture real desktop layout', (tester) async {
    final fonts = Platform.environment['WINE_CELLAR_CAPTURE_FONT_DIR'];
    await tester.runAsync(() async {
      if (fonts != null) {
        final loader = FontLoader('Roboto');
        for (final style in ['Regular', 'Medium', 'Bold']) {
          final file = File('$fonts/Roboto-$style.ttf');
          if (file.existsSync()) {
            loader.addFont(
              Future.value(ByteData.sublistView(file.readAsBytesSync())),
            );
          }
        }
        await loader.load();
      }
      final loader = FontLoader('Cellar Han UI')
        ..addFont(rootBundle.load('assets/fonts/CellarHanUI-Regular.otf'));
      await loader.load();
      final icons = FontLoader('MaterialIcons')
        ..addFont(rootBundle.load('fonts/MaterialIcons-Regular.otf'));
      await icons.load();
      // Pre-decode all local vector assets so captures never catch a placeholder.
      for (final icon in CellarIcons.values) {
        for (final bold in [false, true]) {
          await SvgAssetLoader(
            icon.asset(bold: bold),
            assetBundle: rootBundle,
          ).loadBytes(null);
        }
      }
    });
    await tester.binding.setSurfaceSize(const Size(1320, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final mock = DualEngineMock();
    final office = await mock.createEnvironment(
      '应用 · Office',
      EnvironmentTemplate.application,
    );
    final game = await mock.createEnvironment(
      '游戏 · Arcade',
      EnvironmentTemplate.gaming,
    );
    await mock.createEnvironment('开发测试', EnvironmentTemplate.custom);
    for (final (bottle, name) in [
      (office, 'Notepad++'),
      (office, '7-Zip'),
      (game, 'Game launcher'),
    ]) {
      await mock.registerApplication(
        name,
        LaunchRequest(
          environmentId: bottle.id,
          runtimeId: 'wine',
          executable: '/opt/programs/$name.exe',
        ),
      );
    }
    mock.components.addAll([
      component('Wine 11.0 WoW64', 'runner', true),
      component('DXVK 3.2.1', 'dxvk', true),
      component('VKD3D-Proton 3.1', 'vkd3d', false),
    ]);
    mock.sessions.add(
      CellarSession(
        id: 'session-running',
        environmentId: office.id,
        runtimeId: 'wine',
        executable: '/opt/programs/notepad++.exe',
        state: SessionStatus.running,
      ),
    );
    final boundary = GlobalKey();
    await tester.pumpWidget(
      RepaintBoundary(
        key: boundary,
        child: CellarApp(
          client: mock,
          initialLanguage: UiLanguage.simplifiedChinese,
        ),
      ),
    );
    await tester.runAsync(() async {
      await rootBundle.loadString('assets/l10n/zh_CN.json');
      await Future<void>.delayed(const Duration(milliseconds: 100));
    });
    await tester.pumpAndSettle();

    Future<void> capture(String name) async {
      await tester.runAsync(() async {
        await Future<void>.delayed(const Duration(milliseconds: 150));
      });
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      await tester.runAsync(() async {
        final render =
            boundary.currentContext!.findRenderObject()!
                as RenderRepaintBoundary;
        final image = await render.toImage(pixelRatio: 1);
        final bytes = await image.toByteData(format: ui.ImageByteFormat.png);
        await Directory(output!).create(recursive: true);
        await File('$output/$name.png')
            .writeAsBytes(bytes!.buffer.asUint8List());
        image.dispose();
      });
    }

    await capture('01-wine-bottles');
    await openBottle(tester, office.id);
    await capture('02-bottle-detail');
    final launchSettings = find.byTooltip('启动设置');
    await tester.ensureVisible(launchSettings);
    await tester.pumpAndSettle();
    await tester.tap(launchSettings);
    await capture('02a-launch-settings');
    await tester.tap(find.text('取消'));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('所有 Bottles'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('PocketNT · Alpha'));
    await capture('03-pocketnt');
    await tester.tap(find.byKey(const ValueKey('open-pocketnt-pnt-one')));
    await capture('03a-pocketnt-detail');
    await tester.tap(find.text('组件').first);
    await capture('04-components');
    await tester.tap(find.text('会话').first);
    await tester.pumpAndSettle();
    await capture('05-sessions');
    await tester.tap(find.byKey(const ValueKey('session-session-running')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('查看日志').first);
    await capture('05a-session-details');
    tester.binding.platformDispatcher.platformBrightnessTestValue =
        Brightness.dark;
    addTearDown(
      tester.binding.platformDispatcher.clearPlatformBrightnessTestValue,
    );
    await tester.tap(find.text('Bottles').first);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Wine'));
    await tester.pumpAndSettle();
    await openBottle(tester, office.id);
    await capture('06-dark');
    tester.binding.platformDispatcher.platformBrightnessTestValue =
        Brightness.light;
    await tester.binding.setSurfaceSize(const Size(390, 900));
    await capture('07-compact-detail');
    await tester.tap(find.byTooltip('所有 Bottles'));
    await capture('08-compact-list');
    await tester.pumpWidget(const SizedBox.shrink());
  }, skip: output == null);
}
