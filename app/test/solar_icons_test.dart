// SPDX-License-Identifier: GPL-3.0-only
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:material_ui/material_ui.dart';
import 'package:wine_cellar/cellar_icons.dart';

void main() {
  testWidgets('each Solar variant is bundled and decodes locally', (
    tester,
  ) async {
    await tester.runAsync(() async {
      final manifest = await AssetManifest.loadFromAssetBundle(rootBundle);
      final expected = {
        for (final icon in CellarIcons.values)
          for (final bold in [false, true]) icon.asset(bold: bold),
      };
      expect(expected.length, 84);
      expect(manifest.listAssets().toSet().containsAll(expected), isTrue);
      for (final path in expected) {
        final bytes = await SvgAssetLoader(
          path,
          assetBundle: rootBundle,
        ).loadBytes(null);
        expect(bytes.lengthInBytes, greaterThan(0), reason: path);
      }
      final credit = await rootBundle.loadString(
        'assets/icons/SOLAR-ATTRIBUTION.txt',
      );
      expect(credit, contains('480 Design'));
      expect(credit, contains('creativecommons.org/licenses/by/4.0/'));
    });
  });

  testWidgets('badge vector uses measured icon size and matching color', (
    tester,
  ) async {
    await tester.pumpWidget(
      const MaterialApp(
        home: Center(
          child: IconTheme(
            data: IconThemeData(size: 26, color: Colors.teal),
            child: CellarIcon(CellarIcons.scienceOutlined, bold: true),
          ),
        ),
      ),
    );
    final svg = tester.widget<SvgPicture>(find.byType(SvgPicture));
    expect(svg.width, 26);
    expect(svg.height, 26);
    expect(svg.excludeFromSemantics, isTrue);
    expect(svg.bytesLoader.toString(), contains('flask-bold-duotone'));
    expect(
      svg.colorFilter,
      const ColorFilter.mode(Color(0xff009688), BlendMode.srcIn),
    );
    await tester.pumpWidget(const SizedBox.shrink());
  });
}
