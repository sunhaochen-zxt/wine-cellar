// SPDX-License-Identifier: GPL-3.0-only
import 'package:material_ui/material_ui.dart';

import 'cellar_localizations.dart';

import 'cellar_theme.dart';
import 'cellar_expressive.dart';
import 'core/models.dart';

IconData bottleIcon(EnvironmentTemplate template) => switch (template) {
  EnvironmentTemplate.gaming => Icons.sports_esports_outlined,
  EnvironmentTemplate.application => Icons.apps_rounded,
  EnvironmentTemplate.custom => Icons.science_outlined,
};

/// A list entry opens its own management page, rather than exposing operations.
class BottleListCard extends StatelessWidget {
  const BottleListCard({
    required this.bottle,
    required this.runner,
    required this.running,
    required this.programCount,
    required this.onOpen,
    super.key,
  });

  final CellarEnvironment bottle;
  final String runner;
  final int running, programCount;
  final VoidCallback onOpen;

  @override
  Widget build(BuildContext context) => CellarExpressiveCard(
    onPressed: onOpen,
    child: ListTile(
      key: ValueKey('open-bottle-${bottle.id}'),
      contentPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
      leading: CellarIconBadge(bottleIcon(bottle.template), size: 48),
      title: Text(bottle.name, style: Theme.of(context).textTheme.titleMedium),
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
                  ? Icons.stop_circle_outlined
                  : Icons.play_circle_outline,
              positive: running > 0,
            ),
          ],
        ),
      ),
      trailing: const Icon(Icons.chevron_right),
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
  final IconData icon;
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
        leading: Icon(icon, color: color),
        title: Text(
          title,
          style: TextStyle(color: color, fontWeight: FontWeight.w500),
        ),
        subtitle: Text(description),
        trailing: const Icon(Icons.chevron_right, size: 20),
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
        padding: const EdgeInsets.fromLTRB(4, 12, 4, 8),
        child: Text(
          title,
          style: Theme.of(context).textTheme.titleMedium
              ?.copyWith(fontWeight: FontWeight.w600),
        ),
      ),
      Card(
        clipBehavior: Clip.antiAlias,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            for (var i = 0; i < actions.length; i++) ...[
              if (i > 0) const Divider(height: 1, indent: 52),
              actions[i],
            ],
          ],
        ),
      ),
    ],
  );
}
