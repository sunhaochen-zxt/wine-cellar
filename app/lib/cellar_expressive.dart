// SPDX-License-Identifier: GPL-3.0-only
import 'package:material_3_expressive/material_3_expressive.dart' as m3e;
import 'package:material_ui/material_ui.dart';

import 'cellar_icons.dart';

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
    this.prominent = false,
  });

  final VoidCallback? onPressed;
  final Widget icon, label;
  final bool tonal, prominent;

  @override
  Widget build(BuildContext context) => m3e.M3EButton.icon(
    onPressed: onPressed,
    icon: icon,
    label: label,
    style: tonal ? m3e.M3EButtonStyle.tonal : m3e.M3EButtonStyle.filled,
    size: prominent ? m3e.M3EButtonSize.md : m3e.M3EButtonSize.sm,
    shape: m3e.M3EButtonShape.round,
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
  final List<(CellarIcons, String)> destinations;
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
          // The rail is a separate pane. Do not observe horizontal scroll
          // notifications from text editors in sibling panes during layout.
          scrollUnder: false,
          background: colors.surfaceContainerLow,
          selectedIndex: selectedIndex,
          onDestinationSelected: onSelected,
          sections: [
            m3e.M3ENavigationRailSection(
              destinations: [
                for (var i = 0; i < destinations.length; i++)
                  m3e.M3ENavigationRailDestination(
                    icon: CellarIcon(
                      destinations[i].$1,
                      bold: i == selectedIndex,
                    ),
                    label: destinations[i].$2,
                  ),
              ],
            ),
          ],
        ),
      );
    }
    return m3e.M3ENavigationBar(
      autoLayout: false,
      size: m3e.M3ENavBarSize.medium,
      density: m3e.M3ENavBarDensity.regular,
      backgroundColor: colors.surfaceContainerLow,
      selectedIndex: selectedIndex,
      onDestinationSelected: onSelected,
      destinations: [
        for (var i = 0; i < destinations.length; i++)
          m3e.M3ENavigationBarDestination(
            icon: CellarIcon(destinations[i].$1, bold: i == selectedIndex),
            label: destinations[i].$2,
          ),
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
    this.selected = false,
    this.compact = false,
  });
  final VoidCallback onPressed;
  final Widget child;
  final bool selected, compact;
  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    return Padding(
      padding: const EdgeInsets.only(bottom: 10),
      child: m3e.M3ECard(
        variant: m3e.M3ECardVariant.filled,
        color: selected ? colors.secondaryContainer : colors.surfaceContainer,
        borderRadius: BorderRadius.circular(compact ? 22 : 28),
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

/// Render only registered engines. The picker does not know individual engine
/// names or assume exactly two backends; capability checks belong to the caller.
class CellarEnginePicker<T> extends StatelessWidget {
  const CellarEnginePicker({
    super.key,
    required this.engines,
    required this.selected,
    required this.onSelected,
  });
  final List<(T, CellarIcons, String)> engines;
  final T selected;
  final ValueChanged<T> onSelected;

  @override
  Widget build(BuildContext context) => Align(
    alignment: Alignment.centerLeft,
    child: ConstrainedBox(
      constraints: BoxConstraints(maxWidth: engines.length > 2 ? 520 : 360),
      child: m3e.M3ESegmentedButton<T>(
        segments: [
          for (final (id, icon, label) in engines)
            m3e.M3ESegment(value: id, icon: CellarIcon(icon), label: label),
        ],
        selected: {selected},
        onSelectionChanged: (selected) => onSelected(selected.single),
        showSelectedIcon: false,
      ),
    ),
  );
}
