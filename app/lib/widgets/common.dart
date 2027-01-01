import 'package:flutter/material.dart';

import '../session.dart';
import '../theme/tokens.dart';

/// Phosphor icons (MIT). The phosphor_flutter package does not compile with this Flutter,
/// so the font files are bundled. Look up new code points at phosphoricons.com.
abstract final class SetuIcons {
  static const pc = IconData(0xe586, fontFamily: 'Phosphor');
  static const phone = IconData(0xe1e0, fontFamily: 'Phosphor');
  static const mic = IconData(0xe326, fontFamily: 'Phosphor');
  static const micOff = IconData(0xe328, fontFamily: 'Phosphor');
  static const speaker = IconData(0xe44a, fontFamily: 'Phosphor');
  static const ear = IconData(0xe70c, fontFamily: 'Phosphor');
  static const headset = IconData(0xe584, fontFamily: 'Phosphor');
  static const bluetooth = IconData(0xe0da, fontFamily: 'Phosphor');
  static const wifi = IconData(0xe4ea, fontFamily: 'Phosphor');
  static const warning = IconData(0xe4e2, fontFamily: 'Phosphor');
  static const settings = IconData(0xe272, fontFamily: 'Phosphor');
  static const next = IconData(0xe13a, fontFamily: 'Phosphor');
  static const check = IconData(0xe182, fontFamily: 'Phosphor Bold');
  static const lock = IconData(0xe2fe, fontFamily: 'Phosphor');
  static const scan = IconData(0xe3e6, fontFamily: 'Phosphor');
  static const help = IconData(0xe3e8, fontFamily: 'Phosphor');

  static IconData device(DeviceKind kind) => kind == DeviceKind.pc ? pc : phone;
}

/// White card that groups related rows.
class Panel extends StatelessWidget {
  const Panel({super.key, required this.children});
  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    final c = context.colors;
    return Material(
      color: c.surface,
      clipBehavior: Clip.antiAlias,
      shape: RoundedRectangleBorder(
        borderRadius: Radii.panel,
        side: BorderSide(color: c.line),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          for (final (i, child) in children.indexed) ...[
            if (i > 0) const Divider(indent: Gap.m, endIndent: Gap.m),
            child,
          ],
        ],
      ),
    );
  }
}

/// Icon, title, one line of help, and something on the right.
class SetuRow extends StatelessWidget {
  const SetuRow({
    super.key,
    required this.title,
    this.icon,
    this.detail,
    this.trailing,
    this.onTap,
    this.selected,
  });

  final IconData? icon;
  final String title;
  final String? detail;
  final Widget? trailing;
  final VoidCallback? onTap;

  /// Not null for a row that is one of several choices.
  final bool? selected;

  @override
  Widget build(BuildContext context) {
    final c = context.colors;
    final on = selected ?? false;
    return MergeSemantics(
      child: Semantics(
        button: onTap != null && selected == null,
        inMutuallyExclusiveGroup: selected != null ? true : null,
        checked: selected,
        child: Material(
          color: on ? c.selected : Colors.transparent,
          child: InkWell(
            onTap: onTap,
            child: ConstrainedBox(
              constraints: const BoxConstraints(minHeight: 64),
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: Gap.m, vertical: 12),
                child: Row(
                  children: [
                    if (icon != null) ...[
                      Icon(icon, size: 24, color: c.primary),
                      const SizedBox(width: Gap.m),
                    ],
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(title, style: context.text.titleMedium),
                          if (detail != null) Text(detail!, style: context.text.bodyMedium),
                        ],
                      ),
                    ),
                    if (trailing != null) ...[const SizedBox(width: Gap.m), trailing!],
                    if (on) ...[
                      const SizedBox(width: Gap.m),
                      Icon(SetuIcons.check, size: 20, color: c.primary),
                    ],
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class SectionTitle extends StatelessWidget {
  const SectionTitle(this.text, {super.key, this.top = Gap.l});
  final String text;
  final double top;

  @override
  Widget build(BuildContext context) => Padding(
    padding: EdgeInsets.fromLTRB(Gap.xs, top, Gap.xs, Gap.s),
    child: Semantics(header: true, child: Text(text, style: context.text.labelMedium)),
  );
}

/// Something is wrong, and what to do about it.
class Notice extends StatelessWidget {
  const Notice({super.key, required this.text, this.action, this.onAction});
  final String text;
  final String? action;
  final VoidCallback? onAction;

  @override
  Widget build(BuildContext context) => Semantics(
    liveRegion: true,
    child: Panel(
      children: [
        Padding(
          padding: const EdgeInsets.all(Gap.m),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Row(
                children: [
                  Icon(SetuIcons.warning, color: context.colors.danger),
                  const SizedBox(width: Gap.m),
                  Expanded(child: Text(text, style: context.text.bodyLarge)),
                ],
              ),
              if (action != null) ...[
                const SizedBox(height: 12),
                FilledButton(onPressed: onAction, child: Text(action!)),
              ],
            ],
          ),
        ),
      ],
    ),
  );
}

/// Scrolling page body with a comfortable maximum width.
class PageBody extends StatelessWidget {
  const PageBody({super.key, required this.children, this.maxWidth = 560});
  final List<Widget> children;
  final double maxWidth;

  @override
  Widget build(BuildContext context) => SafeArea(
    child: SingleChildScrollView(
      padding: const EdgeInsets.fromLTRB(Gap.m, Gap.s, Gap.m, Gap.l),
      child: Center(
        child: ConstrainedBox(
          constraints: BoxConstraints(maxWidth: maxWidth),
          child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: children),
        ),
      ),
    ),
  );
}
