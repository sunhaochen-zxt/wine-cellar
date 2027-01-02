// SPDX-License-Identifier: GPL-3.0-only
import 'package:material_ui/material_ui.dart';

import 'cellar_icons.dart';

import 'cellar_localizations.dart';

import 'cellar_theme.dart';
import 'cellar_expressive.dart';
import 'core/models.dart';

CellarIcons bottleIcon(EnvironmentTemplate template) => switch (template) {
  EnvironmentTemplate.gaming => CellarIcons.sportsEsportsOutlined,
  EnvironmentTemplate.application => CellarIcons.appsRounded,
  EnvironmentTemplate.custom => CellarIcons.scienceOutlined,
};

/// A list entry opens its own management page, rather than exposing operations.
class BottleListCard extends StatelessWidget {
  const BottleListCard({
    required this.bottle,
    required this.runner,
    required this.running,
    required this.programCount,
    required this.onOpen,
    this.compact = false,
    this.selected = false,
    super.key,
  });

  final CellarEnvironment bottle;
  final String runner;
  final int running, programCount;
  final VoidCallback onOpen;
  final bool compact, selected;

  @override
  Widget build(BuildContext context) => CellarExpressiveCard(
    onPressed: onOpen,
    selected: selected,
    compact: compact,
    child: ListTile(
      key: ValueKey('open-bottle-${bottle.id}'),
      contentPadding: EdgeInsets.symmetric(
        horizontal: compact ? 12 : 16,
        vertical: compact ? 6 : 10,
      ),
      leading: CellarIconBadge(
        bottleIcon(bottle.template),
        size: compact ? 40 : 52,
        emphasized: selected,
      ),
      title: Text(
        bottle.name,
        style: Theme.of(context).textTheme.titleMedium,
        maxLines: 2,
        overflow: TextOverflow.ellipsis,
      ),
      subtitle: Padding(
        padding: const EdgeInsets.only(top: 6),
        child: Wrap(
          spacing: 8,
          runSpacing: 6,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            Text('${context.tr(bottle.template.label)} · $runner'),
            Text(
              context.tr(programCount == 1 ? '{0} program' : '{0} programs', [
                programCount,
              ]),
            ),
            CellarStatusPill(
              running == 0
                  ? context.tr("Stopped")
                  : context.tr("{0} running", [running]),
              icon: running == 0
                  ? CellarIcons.stopCircleOutlined
                  : CellarIcons.playCircleOutline,
              positive: running > 0,
            ),
          ],
        ),
      ),
      trailing: CellarIcon(
        selected ? CellarIcons.checkCircleOutline : CellarIcons.chevronRight,
      ),
    ),
  );
}

/// Labelled, keyboard-accessible management actions rather than an icon strip.
class BottleAction extends StatelessWidget {
  const BottleAction(
    this.title,
    this.description,
    this.icon,
    this.onTap, {
    this.destructive = false,
    super.key,
  });

  final String title, description;
  final CellarIcons icon;
  final VoidCallback? onTap;
  final bool destructive;

  @override
  Widget build(BuildContext context) {
    final color = destructive && onTap != null
        ? Theme.of(context).colorScheme.error
        : null;
    return Tooltip(
      message: title,
      child: ListTile(
        leading: CellarIcon(icon, color: color),
        title: Text(
          title,
          style: TextStyle(color: color, fontWeight: FontWeight.w500),
        ),
        subtitle: Text(description),
        trailing: const CellarIcon(CellarIcons.chevronRight, size: 20),
        enabled: onTap != null,
        onTap: onTap,
      ),
    );
  }
}

class BottleActionGroup extends StatelessWidget {
  const BottleActionGroup(this.title, this.actions, {super.key});
  final String title;
  final List<Widget> actions;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      Padding(
        padding: const EdgeInsets.fromLTRB(8, 20, 8, 10),
        child: Text(
          title,
          style: Theme.of(context).textTheme.titleLarge
              ?.copyWith(fontWeight: FontWeight.w500),
        ),
      ),
      for (var i = 0; i < actions.length; i++)
        Padding(
          padding: EdgeInsets.only(bottom: i == actions.length - 1 ? 0 : 2),
          child: Material(
            color: Theme.of(context).colorScheme.surfaceContainerLow,
            clipBehavior: Clip.antiAlias,
            shape: RoundedRectangleBorder(
              borderRadius: BorderRadius.vertical(
                top: Radius.circular(i == 0 ? 26 : 7),
                bottom: Radius.circular(i == actions.length - 1 ? 26 : 7),
              ),
            ),
            child: actions[i],
          ),
        ),
    ],
  );
}
