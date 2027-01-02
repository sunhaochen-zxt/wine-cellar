// SPDX-License-Identifier: GPL-3.0-only
import 'package:material_ui/material_ui.dart';

const _fontFallback = [
  "Cellar Han UI",
  "Noto Sans CJK SC",
  "Noto Sans SC",
  "WenQuanYi Zen Hei",
  "Noto Sans",
  "DejaVu Sans",
];

/// One restrained wine-coloured Material palette for light and dark desktops.
ThemeData cellarTheme(Brightness brightness) {
  final dark = brightness == Brightness.dark;
  final seeded = ColorScheme.fromSeed(
    seedColor: const Color(0xff803b58),
    brightness: brightness,
  );
  // Use neutral workspace surfaces and reserve wine colours for controls.
  final scheme = seeded.copyWith(
    surface: dark ? const Color(0xff191719) : const Color(0xfff7f6f5),
    surfaceContainerLowest: dark ? const Color(0xff151315) : Colors.white,
    surfaceContainerLow: dark
        ? const Color(0xff222022)
        : const Color(0xfff0eeed),
    surfaceContainer: dark ? const Color(0xff292629) : const Color(0xffeceae9),
    surfaceContainerHigh: dark
        ? const Color(0xff302d30)
        : const Color(0xffe8e5e4),
    surfaceContainerHighest: dark
        ? const Color(0xff393539)
        : const Color(0xffe3dfde),
    outlineVariant: dark ? const Color(0xff454045) : const Color(0xffdedad8),
  );
  return ThemeData(
    colorScheme: scheme,
    useMaterial3: true,
    fontFamilyFallback: _fontFallback,
    scaffoldBackgroundColor: scheme.surface,
    cardTheme: CardThemeData(
      color: scheme.surfaceContainerLowest,
      elevation: 0,
      margin: const EdgeInsets.only(bottom: 10),
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(12),
        side: BorderSide(color: scheme.outlineVariant),
      ),
    ),
    appBarTheme: AppBarThemeData(
      backgroundColor: scheme.surface,
      surfaceTintColor: Colors.transparent,
      elevation: 0,
      scrolledUnderElevation: 0,
    ),
    navigationRailTheme: NavigationRailThemeData(
      backgroundColor: scheme.surfaceContainerLow,
      indicatorColor: scheme.secondaryContainer,
      selectedIconTheme: IconThemeData(color: scheme.onSecondaryContainer),
      selectedLabelTextStyle: TextStyle(
        color: scheme.onSurface,
        fontFamily: 'Roboto',
        fontFamilyFallback: _fontFallback,
        fontSize: 14,
        fontWeight: FontWeight.w600,
      ),
    ),
    navigationBarTheme: NavigationBarThemeData(
      backgroundColor: scheme.surfaceContainerLowest,
      indicatorColor: scheme.secondaryContainer,
      height: 66,
    ),
    filledButtonTheme: FilledButtonThemeData(
      style: FilledButton.styleFrom(
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(10)),
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 12),
      ),
    ),
    outlinedButtonTheme: OutlinedButtonThemeData(
      style: OutlinedButton.styleFrom(
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(10)),
        padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
      ),
    ),
    dividerTheme: DividerThemeData(color: scheme.outlineVariant),
    inputDecorationTheme: InputDecorationThemeData(
      contentPadding: const EdgeInsets.symmetric(horizontal: 14, vertical: 11),
      border: OutlineInputBorder(borderRadius: BorderRadius.circular(12)),
    ),
  );
}

class CellarIconBadge extends StatelessWidget {
  const CellarIconBadge(this.icon, {super.key, this.size = 42});
  final IconData icon;
  final double size;

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    return Container(
      width: size,
      height: size,
      decoration: BoxDecoration(
        color: colors.primaryContainer,
        borderRadius: BorderRadius.circular(12),
      ),
      child: Icon(icon, size: size * .54, color: colors.onPrimaryContainer),
    );
  }
}

class CellarStatusPill extends StatelessWidget {
  const CellarStatusPill(
    this.label, {
    super.key,
    this.icon,
    this.positive = false,
    this.warning = false,
  });
  final String label;
  final IconData? icon;
  final bool positive, warning;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final dark = theme.brightness == Brightness.dark;
    final background = warning
        ? colors.errorContainer
        : positive
        ? (dark ? const Color(0xff244636) : const Color(0xffe2f2e8))
        : colors.surfaceContainerHighest;
    final foreground = warning
        ? colors.onErrorContainer
        : positive
        ? (dark ? const Color(0xffa5e6bc) : const Color(0xff23633f))
        : colors.onSurfaceVariant;
    return DecoratedBox(
      decoration: BoxDecoration(
        color: background,
        borderRadius: BorderRadius.circular(999),
      ),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            if (icon != null) ...[
              Icon(icon, size: 14, color: foreground),
              const SizedBox(width: 5),
            ],
            Flexible(
              child: Text(
                label,
                style: theme.textTheme.labelMedium?.copyWith(color: foreground),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
