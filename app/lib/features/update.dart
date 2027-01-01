import 'package:flutter/material.dart';

import '../session.dart';
import '../theme/tokens.dart';
import '../updates.dart';

/// Next to the settings, only while there is a newer version.
class UpdateButton extends StatelessWidget {
  const UpdateButton({super.key, required this.session});
  final Session session;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: session.updates,
    builder: (context, _) => session.updates.update == null
        ? const SizedBox.shrink()
        : Padding(
            padding: const EdgeInsets.only(right: Gap.xs),
            child: FilledButton(
              style: FilledButton.styleFrom(
                minimumSize: const Size(0, 36),
                padding: const EdgeInsets.symmetric(horizontal: 12),
              ),
              onPressed: () => showUpdate(context, session),
              child: const Text('Update'),
            ),
          ),
  );
}

Future<void> showUpdate(BuildContext context, Session session) => showDialog<void>(
  context: context,
  builder: (_) => UpdateDialog(session: session),
);

/// What happens during the update, and the button that starts it. Closing it stops nothing.
class UpdateDialog extends StatelessWidget {
  const UpdateDialog({super.key, required this.session});
  final Session session;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: session.updates,
    builder: (context, _) {
      final updates = session.updates;
      final step = updates.step;
      final working = step == UpdateStep.loading || step == UpdateStep.installing;
      final onPc = session.thisIs == DeviceKind.pc;
      final sound = session.link == LinkState.connected;
      final text = switch (step) {
        UpdateStep.loading => 'Downloading, ${(updates.progress * 100).round()} %',
        UpdateStep.installing => 'Installing…',
        UpdateStep.failed =>
          'The update did not work, so nothing was changed. '
              'Check the internet connection and the firewall, or get the new version from '
              'romikamreliya.github.io/soundsetu.',
        _ when onPc =>
          'SoundSetu closes for a moment and opens again by itself.'
              '${sound ? ' The sound stops for that time.' : ''}',
        _ =>
          'Android asks you to confirm the update. The first time, it also asks you to allow '
              'SoundSetu to install it: then come back here. Open SoundSetu again at the end.'
              '${sound ? ' The sound stops until then.' : ''}',
      };
      return AlertDialog(
        scrollable: true,
        title: Text('SoundSetu ${updates.update?.version ?? ''}'),
        content: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 420),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text(text),
              if (working) ...[
                const SizedBox(height: Gap.m),
                LinearProgressIndicator(
                  value: step == UpdateStep.loading ? updates.progress : 1,
                  semanticsLabel: 'Update',
                ),
              ],
            ],
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context),
            child: Text(working ? 'Close' : 'Later'),
          ),
          if (!working)
            FilledButton(
              onPressed: step == UpdateStep.looking ? null : updates.start,
              child: Text(step == UpdateStep.failed ? 'Try again' : 'Update now'),
            ),
        ],
      );
    },
  );
}
