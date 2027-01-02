// SPDX-License-Identifier: GPL-3.0-only
import 'package:material_3_expressive/material_3_expressive.dart' as m3e;
import 'package:material_ui/material_ui.dart';

/// UI-only adapters. Expressive controls derive their palette and type scale
/// from Cellar's Material theme; no platform dynamic-colour call is made here.
/// Keeping these at the widget boundary avoids coupling runtime APIs to a UI kit.
class CellarExpressiveAction extends StatelessWidget {
  const CellarExpressiveAction({
    super.key,
    required this.onPressed,
    required this.icon,
    required this.label,
    this.tonal = false,
  });

  final VoidCallback? onPressed;
  final Widget icon, label;
  final bool tonal;

  @override
  Widget build(BuildContext context) => m3e.M3EButton.icon(
    onPressed: onPressed,
    icon: icon,
    label: label,
    style: tonal ? m3e.M3EButtonStyle.tonal : m3e.M3EButtonStyle.filled,
    size: m3e.M3EButtonSize.sm,
    shape: m3e.M3EButtonShape.square,
    // The semantic and keyboard target remain provided by the M3E control.
    enableFeedback: true,
  );
}

/// The navigation UI is independent of its selection state and platform.
class CellarExpressiveNavigation extends StatelessWidget {
  const CellarExpressiveNavigation({
    super.key,
    required this.destinations,
    required this.selectedIndex,
    required this.onSelected,
    required this.rail,
    this.expanded = false,
  });
  final List<(IconData, String)> destinations;
  final int selectedIndex;
  final ValueChanged<int> onSelected;
  final bool rail, expanded;

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    if (rail) {
      final base = m3e.M3EThemeData.fromMaterial(Theme.of(context));
      return m3e.M3ETheme(
        data: base.copyWith(
          navigationRailTheme: base.navigationRailTheme.copyWith(
            indicatorFillsWidth: true,
            labelFontSize: 14,
            topSpace: 20,
            expandedIndicatorHeight: 48,
            expandedIndicatorRadius: 24,
          ),
        ),
        child: m3e.M3ENavigationRail(
          type: expanded
              ? m3e.M3ENavigationRailType.alwaysExpand
              : m3e.M3ENavigationRailType.alwaysCollapse,
          expandedWidth: 220,
          background: colors.surfaceContainerLow,
          selectedIndex: selectedIndex,
          onDestinationSelected: onSelected,
          sections: [
            m3e.M3ENavigationRailSection(
              destinations: [
                for (final d in destinations)
                  m3e.M3ENavigationRailDestination(
                    icon: Icon(d.$1),
                    label: d.$2,
                  ),
              ],
            ),
          ],
        ),
      );
    }
    return m3e.M3ENavigationBar(
      autoLayout: false,
      size: m3e.M3ENavBarSize.small,
      density: m3e.M3ENavBarDensity.compact,
      backgroundColor: colors.surfaceContainerLowest,
      selectedIndex: selectedIndex,
      onDestinationSelected: onSelected,
      destinations: [
        for (final d in destinations)
          m3e.M3ENavigationBarDestination(icon: Icon(d.$1), label: d.$2),
      ],
    );
  }
}

/// Expressive interactive card for opening a Bottle. Its contents remain the
/// existing title, runner/status information and stable navigation key.
class CellarExpressiveCard extends StatelessWidget {
  const CellarExpressiveCard({
    super.key,
    required this.onPressed,
    required this.child,
  });
  final VoidCallback onPressed;
  final Widget child;
  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    return Padding(
      padding: const EdgeInsets.only(bottom: 10),
      child: m3e.M3ECard(
        variant: m3e.M3ECardVariant.outlined,
        color: colors.surfaceContainerLowest,
        borderRadius: BorderRadius.circular(12),
        border: BorderSide(color: colors.outlineVariant),
        padding: EdgeInsets.zero,
        onPressed: onPressed,
        child: child,
      ),
    );
  }
}

class CellarExpressiveProgress extends StatelessWidget {
  const CellarExpressiveProgress({super.key, this.value});
  final double? value;
  @override
  Widget build(BuildContext context) => m3e.M3EProgressIndicator.linearWavy(
    value: value,
    // Respect reduced-motion requests while retaining determinate progress.
    waveSpeed: MediaQuery.disableAnimationsOf(context) ? 0 : null,
  );
}

/// Two explicit, mutually exclusive engine views. A bounded width keeps the
/// expressive segmented control from stretching across a desktop workspace.
class CellarEnginePicker extends StatelessWidget {
  const CellarEnginePicker({
    super.key,
    required this.pocketNt,
    required this.onSelected,
  });
  final bool pocketNt;
  final ValueChanged<bool> onSelected;

  @override
  Widget build(BuildContext context) => Align(
    alignment: Alignment.centerLeft,
    child: ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: 360),
      child: m3e.M3ESegmentedButton<bool>(
        segments: const [
          m3e.M3ESegment(
            value: false,
            icon: Icon(Icons.wine_bar_outlined),
            label: 'Wine',
          ),
          m3e.M3ESegment(
            value: true,
            icon: Icon(Icons.desktop_windows_outlined),
            label: 'PocketNT · Alpha',
          ),
        ],
        selected: {pocketNt},
        onSelectionChanged: (selected) => onSelected(selected.single),
        showSelectedIcon: false,
      ),
    ),
  );
}
