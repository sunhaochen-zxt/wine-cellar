// SPDX-License-Identifier: GPL-3.0-only
import 'package:material_ui/material_ui.dart';

import 'cellar_icons.dart';

const _fontFallback = [
  "Cellar Han UI",
  "Noto Sans CJK SC",
  "Noto Sans SC",
  "WenQuanYi Zen Hei",
  "Noto Sans",
  "DejaVu Sans",
];

/// A tonal Material You palette: every workspace surface belongs to the same
/// colour family. Use a cool fallback seed until a native system accent is
/// available, rather than a white/grey dashboard with isolated brand chips.
ThemeData cellarTheme(Brightness brightness, {ColorScheme? systemScheme}) {
  final scheme =
      systemScheme ??
      ColorScheme.fromSeed(
        seedColor: const Color(0xff19636e),
        brightness: brightness,
      );
  final base = ThemeData(
    colorScheme: scheme,
    useMaterial3: true,
    fontFamilyFallback: _fontFallback,
  );
  final type = base.textTheme;
  return base.copyWith(
    scaffoldBackgroundColor: scheme.surfaceContainerLow,
    iconTheme: IconThemeData(color: scheme.onSurfaceVariant),
    textTheme: type.copyWith(
      headlineMedium: type.headlineMedium?.copyWith(
        fontSize: 30,
        fontWeight: FontWeight.w500,
        letterSpacing: -.5,
      ),
      titleLarge: type.titleLarge?.copyWith(fontWeight: FontWeight.w500),
      titleMedium: type.titleMedium?.copyWith(fontWeight: FontWeight.w500),
      bodyMedium: type.bodyMedium?.copyWith(height: 1.4),
      labelLarge: type.labelLarge?.copyWith(fontWeight: FontWeight.w600),
    ),
    cardTheme: CardThemeData(
      color: scheme.surfaceContainerLow,
      elevation: 0,
      margin: const EdgeInsets.only(bottom: 8),
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(24)),
    ),
    appBarTheme: AppBarThemeData(
      backgroundColor: scheme.surfaceContainerLow,
      surfaceTintColor: Colors.transparent,
      elevation: 0,
      scrolledUnderElevation: 0,
    ),
    navigationRailTheme: NavigationRailThemeData(
      backgroundColor: scheme.surfaceContainerLow,
      indicatorColor: scheme.secondaryContainer,
      selectedIconTheme: IconThemeData(color: scheme.onSecondaryContainer),
      selectedLabelTextStyle: TextStyle(
        color: scheme.onSecondaryContainer,
        fontFamily: 'Roboto',
        fontFamilyFallback: _fontFallback,
        fontSize: 14,
        fontWeight: FontWeight.w600,
      ),
    ),
    navigationBarTheme: NavigationBarThemeData(
      backgroundColor: scheme.surfaceContainerLow,
      indicatorColor: scheme.secondaryContainer,
      height: 72,
    ),
    filledButtonTheme: FilledButtonThemeData(
      style: FilledButton.styleFrom(
        shape: const StadiumBorder(),
        minimumSize: const Size(48, 44),
        padding: const EdgeInsets.symmetric(horizontal: 20, vertical: 12),
      ),
    ),
    outlinedButtonTheme: OutlinedButtonThemeData(
      style: OutlinedButton.styleFrom(
        shape: const StadiumBorder(),
        side: BorderSide(color: scheme.outlineVariant),
        minimumSize: const Size(48, 44),
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 12),
      ),
    ),
    dividerTheme: DividerThemeData(color: scheme.outlineVariant),
    inputDecorationTheme: InputDecorationThemeData(
      contentPadding: const EdgeInsets.symmetric(horizontal: 14, vertical: 15),
      filled: true,
      fillColor: scheme.surfaceContainerHighest,
      border: OutlineInputBorder(
        borderRadius: BorderRadius.circular(28),
        borderSide: BorderSide.none,
      ),
      enabledBorder: OutlineInputBorder(
        borderRadius: BorderRadius.circular(28),
        borderSide: BorderSide.none,
      ),
      focusedBorder: OutlineInputBorder(
        borderRadius: BorderRadius.circular(28),
        borderSide: BorderSide(color: scheme.primary, width: 2),
      ),
    ),
  );
}

class CellarIconBadge extends StatelessWidget {
  const CellarIconBadge(
    this.icon, {
    super.key,
    this.size = 42,
    this.emphasized = false,
  });
  final CellarIcons icon;
  final double size;
  final bool emphasized;

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    return Container(
      width: size,
      height: size,
      decoration: BoxDecoration(
        color: emphasized ? colors.primary : colors.secondaryContainer,
        shape: BoxShape.circle,
      ),
      child: CellarIcon(
        icon,
        size: size * .60,
        bold: true,

        color: emphasized ? colors.onPrimary : colors.onSecondaryContainer,
      ),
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
  final CellarIcons? icon;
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
              CellarIcon(icon!, size: 14, color: foreground),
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
