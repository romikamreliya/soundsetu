import 'package:flutter/material.dart';

import '../session.dart';
import '../theme/tokens.dart';
import '../widgets/bridge.dart';
import '../widgets/common.dart';

/// Replaces the main screen when the devices cannot reach each other: what happened, what to
/// do, and that no sound is being sent.
class ConnectionLost extends StatelessWidget {
  const ConnectionLost({super.key, required this.session, required this.onDisconnect});
  final Session session;
  final VoidCallback onDisconnect;

  @override
  Widget build(BuildContext context) {
    final here = session.here.name, other = session.other.name;
    final (reason, fix) = switch (session.lostReason) {
      LostReason.offline => ('$here has no network.', 'Connect it to the same network as $other.'),
      LostReason.notFound => (
        '$here and $other are not on the same network, or $other is off.',
        'Connect both to the same Wi-Fi or router. If they already are, open SoundSetu on $other.',
      ),
      LostReason.closed => ('SoundSetu was closed on $other.', 'Open it there to continue.'),
    };
    return PageBody(
      children: [
        BridgePanel(session: session),
        const SizedBox(height: Gap.l),
        Semantics(
          liveRegion: true,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Semantics(
                header: true,
                child: Text('Connection lost', style: context.text.headlineMedium),
              ),
              const SizedBox(height: Gap.s),
              Text(reason, style: context.text.bodyLarge),
              const SizedBox(height: Gap.s),
              Text(fix, style: context.text.bodyLarge),
            ],
          ),
        ),
        const SizedBox(height: Gap.m),
        Text(
          'No sound is being sent. It starts again by itself when the connection is back.',
          style: context.text.bodyMedium,
        ),
        const SizedBox(height: Gap.l),
        FilledButton(onPressed: session.retry, child: const Text('Try again')),
        const SizedBox(height: 12),
        OutlinedButton(onPressed: onDisconnect, child: const Text('Choose another device')),
        if (session.thisIs == DeviceKind.pc) ...[
          const SizedBox(height: 12),
          TextButton(
            onPressed: () {
              session.usePcAudio();
              onDisconnect();
            },
            child: const Text('Use PC mic and speaker'),
          ),
        ],
      ],
    );
  }
}
