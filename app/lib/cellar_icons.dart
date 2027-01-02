// SPDX-License-Identifier: GPL-3.0-only
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_svg/flutter_svg.dart';

import 'cellar_icon_data.dart';
export 'cellar_icon_data.dart';

/// Solar monochrome vectors, tinted through their original alpha layers.
/// The parent button or navigation control continues to own interaction.
class CellarIcon extends StatelessWidget {
  const CellarIcon(
    this.icon, {
    super.key,
    this.size,
    this.color,
    this.bold = false,
  });

  final CellarIcons icon;
  final double? size;
  final Color? color;
  final bool bold;

  @override
  Widget build(BuildContext context) {
    final theme = IconTheme.of(context);
    final dimension = size ?? theme.size ?? 24;
    final tint = color ?? theme.color ?? const Color(0xff000000);
    final alpha = tint.a * (theme.opacity ?? 1);
    return Center(
      widthFactor: 1,
      heightFactor: 1,
      child: SizedBox.square(
        dimension: dimension,
        child: SvgPicture.asset(
          icon.asset(bold: bold),
          bundle: rootBundle,
          width: dimension,
          height: dimension,
          matchTextDirection: icon.mirror,
          colorFilter: ColorFilter.mode(
            tint.withValues(alpha: alpha),
            BlendMode.srcIn,
          ),
          excludeFromSemantics: true,
        ),
      ),
    );
  }
}
