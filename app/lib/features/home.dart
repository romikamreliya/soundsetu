import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../session.dart';
import '../theme/tokens.dart';
import '../widgets/bridge.dart';
import '../widgets/common.dart';
import 'connection_lost.dart';
import 'settings.dart';

/// Main screen: the bridge, three modes, and the exact mic and speaker.
class HomeScreen extends StatelessWidget {
  const HomeScreen({super.key, required this.session});
  final Session session;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: session,
    builder: (context, _) {
      final wide = MediaQuery.sizeOf(context).width >= wideLayout;
      final status = Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          BridgePanel(session: session),
          if (session.problem case final problem?) ...[
            const SizedBox(height: Gap.m),
            _ProblemNotice(session: session, problem: problem),
          ] else if (session.wrongMic case final wrong?) ...[
            const SizedBox(height: Gap.m),
            Notice(
              text:
                  '${wrong.app} uses another microphone, so it does not hear the phone. '
                  'Choose “${session.micName}” in its settings.',
              action: wrong.settings.isEmpty ? null : 'Show me how',
              onAction: () => showDialog<void>(
                context: context,
                builder: (_) => BrowserMicDialog(wrong: wrong, micName: session.micName),
              ),
            ),
          ],
          const SizedBox(height: Gap.m),
          _Actions(session: session),
          if (session.speaker.onPhone && session.phoneSpeakers.length > 1) ...[
            const SizedBox(height: Gap.m),
            SpeakerSwitch(session: session),
          ],
          if (session.volume case final volume? when session.speaker.onPhone) ...[
            const SizedBox(height: Gap.m),
            VolumePanel(session: session, volume: volume),
          ],
        ],
      );
      final choices = Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _Modes(session: session, top: wide ? 0 : Gap.l),
          _Ports(session: session),
        ],
      );
      return Scaffold(
        appBar: AppBar(
          title: const Text('SoundSetu'),
          actions: [
            TopButtons(session: session),
            const SizedBox(width: Gap.s),
          ],
        ),
        body: session.link == LinkState.lost
            ? ConnectionLost(session: session)
            : PageBody(
                maxWidth: wide ? 1040 : 560,
                children: [
                  if (wide)
                    Row(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Expanded(child: status),
                        const SizedBox(width: Gap.l),
                        Expanded(child: choices),
                      ],
                    )
                  else ...[
                    status,
                    choices,
                  ],
                ],
              ),
      );
    },
  );
}

/// Connected, but something on this device keeps the sound away.
class _ProblemNotice extends StatelessWidget {
  const _ProblemNotice({required this.session, required this.problem});
  final Session session;
  final Problem problem;

  @override
  Widget build(BuildContext context) => switch (problem) {
    Problem.microphone => Notice(
      text: 'SoundSetu cannot use the microphone of this device.',
      action: 'Allow microphone',
      onAction: session.allowMicrophone,
    ),
    Problem.speaker => const Notice(text: 'Sound does not work on this device right now.'),
    Problem.virtualMic => Notice(
      text: 'PC apps cannot hear the phone yet. VB-CABLE is not installed.',
      action: 'Set up the microphone',
      onAction: () => _phoneMicReady(context, session),
    ),
    Problem.speakerIsVirtualMic => Notice(
      text: 'Windows plays into “CABLE Input”, so nobody hears it. Choose your real speaker.',
      action: 'Open sound settings',
      onAction: session.openSoundSettings,
    ),
  };
}

class _Actions extends StatelessWidget {
  const _Actions({required this.session});
  final Session session;

  @override
  Widget build(BuildContext context) {
    final muted = session.muted;
    if (!session.mic.onPhone) {
      return OutlinedButton(onPressed: session.disconnect, child: const Text('Disconnect'));
    }
    return Row(
      children: [
        Expanded(
          child: FilledButton.icon(
            onPressed: session.link == LinkState.connected ? () => session.setMuted(!muted) : null,
            icon: Icon(muted ? SetuIcons.mic : SetuIcons.micOff, size: 20),
            label: Text(muted ? 'Unmute mic' : 'Mute mic'),
          ),
        ),
        const SizedBox(width: 12),
        Expanded(
          child: OutlinedButton(onPressed: session.disconnect, child: const Text('Disconnect')),
        ),
      ],
    );
  }
}

/// Loud, or quiet at the ear like a phone call, or the headset. The other choices are in the list
/// below.
class SpeakerSwitch extends StatelessWidget {
  const SpeakerSwitch({super.key, required this.session});
  final Session session;

  @override
  Widget build(BuildContext context) {
    final c = context.colors;
    final now = session.phoneSpeaker;
    Widget choice(AudioPort p) {
      final on = p.id == now?.id;
      final (icon, name) = switch (p) {
        _ when p.loudspeaker => (SetuIcons.speaker, 'Loudspeaker'),
        _ when p.earpiece => (SetuIcons.ear, 'Earpiece'),
        _ => (p.bluetooth ? SetuIcons.bluetooth : SetuIcons.headset, p.name),
      };
      return Semantics(
        inMutuallyExclusiveGroup: true,
        checked: on,
        child: Material(
          color: on ? c.selected : Colors.transparent,
          child: InkWell(
            onTap: () => session.usePhoneSpeaker(p),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: Gap.s, vertical: 12),
              child: Column(
                children: [
                  Icon(icon, size: 24, color: on ? c.primary : c.inkMuted),
                  const SizedBox(height: Gap.xs),
                  Text(
                    name,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: context.text.labelLarge!.copyWith(color: on ? c.ink : c.inkMuted),
                  ),
                ],
              ),
            ),
          ),
        ),
      );
    }

    return Panel(
      children: [
        IntrinsicHeight(
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              for (final (i, p) in session.phoneSpeakers.indexed) ...[
                if (i > 0) VerticalDivider(width: 1, thickness: 1, color: c.line),
                Expanded(child: choice(p)),
              ],
            ],
          ),
        ),
      ],
    );
  }
}

/// The volume of the phone, also from the PC. The buttons of the phone move it too.
class VolumePanel extends StatefulWidget {
  const VolumePanel({super.key, required this.session, required this.volume});
  final Session session;
  final int volume;

  @override
  State<VolumePanel> createState() => _VolumePanelState();
}

class _VolumePanelState extends State<VolumePanel> {
  /// Under the finger. The phone answers a little later and must not pull it back.
  double? _dragged;

  void _set(double value) {
    final before = (_dragged ?? widget.volume).round();
    setState(() => _dragged = value);
    if (value.round() != before) widget.session.setVolume(value.round());
  }

  @override
  Widget build(BuildContext context) {
    final value = _dragged ?? widget.volume.toDouble();
    final percent = '${value.round()}%';
    return Panel(
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(Gap.m, 12, Gap.m, Gap.xs),
          child: Column(
            children: [
              ExcludeSemantics(
                child: Row(
                  children: [
                    Expanded(child: Text('Speaker volume', style: context.text.titleMedium)),
                    Text(percent, style: context.text.bodyMedium),
                  ],
                ),
              ),
              Semantics(
                label: 'Speaker volume',
                child: Slider(
                  value: value,
                  max: 100,
                  padding: const EdgeInsets.symmetric(vertical: 12),
                  semanticFormatterCallback: (v) => '${v.round()}%',
                  onChanged: widget.session.link == LinkState.connected ? _set : null,
                  onChangeEnd: (_) => setState(() => _dragged = null),
                ),
              ),
            ],
          ),
        ),
      ],
    );
  }
}

/// PC apps hear the phone's mic through VB-CABLE, so offer to install it the first time.
Future<bool> _phoneMicReady(BuildContext context, Session session) async {
  if (session.micDriverReady) return true;
  final install = await showDialog<bool>(context: context, builder: (_) => const MicDriverDialog());
  if (install ?? false) session.installDriver();
  return session.micDriverReady;
}

class _Modes extends StatelessWidget {
  const _Modes({required this.session, required this.top});
  final Session session;
  final double top;

  Future<void> _choose(BuildContext context, AudioMode mode) async {
    if (mode == AudioMode.speakerOnly || await _phoneMicReady(context, session)) {
      session.setMode(mode);
    }
  }

  @override
  Widget build(BuildContext context) {
    SetuRow row(AudioMode mode, IconData icon, String title, String detail) => SetuRow(
      icon: icon,
      title: title,
      detail: detail,
      selected: session.mode == mode,
      onTap: () => _choose(context, mode),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        SectionTitle('Use the phone for', top: top),
        Panel(
          children: [
            row(AudioMode.call, SetuIcons.headset, 'Calls', 'Talk and listen on the phone'),
            row(
              AudioMode.micOnly,
              SetuIcons.mic,
              'Mic only',
              'Talk into the phone, listen on the PC',
            ),
            row(
              AudioMode.speakerOnly,
              SetuIcons.speaker,
              'Speaker only',
              'Hear PC sound on the phone',
            ),
          ],
        ),
      ],
    );
  }
}

class _Ports extends StatelessWidget {
  const _Ports({required this.session});
  final Session session;

  @override
  Widget build(BuildContext context) {
    SetuRow row(IconData icon, String title, Endpoint now, {required bool mic}) => SetuRow(
      icon: icon,
      title: title,
      detail: '${now.device.name}, ${now.port.name}',
      trailing: Icon(SetuIcons.next, size: 18, color: context.colors.inkMuted),
      onTap: () => showModalBottomSheet<void>(
        context: context,
        isScrollControlled: true,
        builder: (_) => PortSheet(session: session, mic: mic),
      ),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const SectionTitle('Right now'),
        Panel(
          children: [
            row(SetuIcons.mic, 'Microphone', session.mic, mic: true),
            row(SetuIcons.speaker, 'Speaker', session.speaker, mic: false),
          ],
        ),
        if (session.thisIs == DeviceKind.pc && session.mic.onPhone && session.wrongMic == null)
          Padding(
            padding: const EdgeInsets.fromLTRB(Gap.xs, 12, Gap.xs, 0),
            child: Text(
              'PC apps hear the phone now. If one does not, choose “${session.micName}” as its '
              'microphone. Chrome shows a new name after a restart of Chrome.',
              style: context.text.bodyMedium,
            ),
          ),
      ],
    );
  }
}

/// Every microphone (or speaker) on both devices. Headsets appear while it is open.
class PortSheet extends StatelessWidget {
  const PortSheet({super.key, required this.session, required this.mic});
  final Session session;
  final bool mic;

  @override
  Widget build(BuildContext context) =>
      ListenableBuilder(listenable: session, builder: (context, _) => _sheet(context));

  Widget _sheet(BuildContext context) {
    final now = mic ? session.mic : session.speaker;
    final icon = mic ? SetuIcons.mic : SetuIcons.speaker;
    return SafeArea(
      child: SingleChildScrollView(
        padding: const EdgeInsets.fromLTRB(Gap.m, 0, Gap.m, Gap.l),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(mic ? 'Choose a microphone' : 'Choose a speaker', style: context.text.titleLarge),
            for (final device in [session.phone, session.pc]) ...[
              SectionTitle(device.name),
              Panel(
                children: [
                  if (device.portsFor(mic: mic).isEmpty)
                    SetuRow(
                      icon: icon,
                      title: mic ? 'No microphone found' : 'No speaker found',
                      detail: 'Plug one in and it appears here',
                    ),
                  for (final port in device.portsFor(mic: mic))
                    SetuRow(
                      icon: port.bluetooth
                          ? SetuIcons.bluetooth
                          : port.earpiece
                          ? SetuIcons.ear
                          : icon,
                      title: port.name,
                      detail: switch ((port.automatic, port.bluetooth, mic)) {
                        _ when port.loudspeaker => 'For music, videos and talking hands-free',
                        _ when port.earpiece => 'Quiet, at your ear like in a phone call',
                        (true, _, _) => 'Your headset if there is one, or the phone',
                        (_, true, true) => 'Sounds like a phone call',
                        (_, true, false) => 'Sound arrives a little later',
                        _ => null,
                      },
                      selected:
                          now.device.kind == device.kind &&
                          now.port.id == port.id &&
                          now.port.name == port.name,
                      onTap: () async {
                        final next = Endpoint(device, port);
                        if (mic && next.onPhone && !await _phoneMicReady(context, session)) return;
                        session.setPort(next);
                        if (context.mounted) Navigator.pop(context);
                      },
                    ),
                ],
              ),
            ],
          ],
        ),
      ),
    );
  }
}

/// Browsers remember a microphone of their own, and no other app may open their settings.
class BrowserMicDialog extends StatefulWidget {
  const BrowserMicDialog({super.key, required this.wrong, required this.micName});
  final WrongMic wrong;
  final String micName;

  @override
  State<BrowserMicDialog> createState() => _BrowserMicDialogState();
}

class _BrowserMicDialogState extends State<BrowserMicDialog> {
  bool _copied = false;

  @override
  Widget build(BuildContext context) {
    Widget step(int number, String text) => Padding(
      padding: const EdgeInsets.only(top: 12),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(width: Gap.l, child: Text('$number.')),
          Expanded(child: Text(text)),
        ],
      ),
    );
    final wrong = widget.wrong;
    return AlertDialog(
      scrollable: true,
      title: Text('Let ${wrong.app} hear the phone'),
      content: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 420),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text('${wrong.app} keeps its own choice. You only do this once.'),
            step(1, 'Copy this address and open it in ${wrong.app}:\n${wrong.settings}'),
            step(
              2,
              'Choose “${widget.micName}” in the list at the top. '
              'If it is missing, restart ${wrong.app} once.',
            ),
            step(3, 'Reload the page that uses the microphone.'),
          ],
        ),
      ),
      actions: [
        TextButton(onPressed: () => Navigator.pop(context), child: const Text('Close')),
        FilledButton(
          onPressed: () {
            Clipboard.setData(ClipboardData(text: wrong.settings));
            setState(() => _copied = true);
          },
          child: Text(_copied ? 'Copied' : 'Copy address'),
        ),
      ],
    );
  }
}

/// Shown the first time a mode needs the phone's mic inside PC apps.
class MicDriverDialog extends StatelessWidget {
  const MicDriverDialog({super.key});

  @override
  Widget build(BuildContext context) => AlertDialog(
    scrollable: true,
    title: const Text('Set up the microphone'),
    content: ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: 420),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const Text(
            'PC apps need a virtual microphone to hear your phone. '
            'SoundSetu uses VB-CABLE for this.',
          ),
          const SizedBox(height: 12),
          const Text(
            'Download it, install it and restart the PC. After you connect, your phone is the '
            'microphone “SoundSetu” in Zoom, Meet or Discord.',
          ),
          const SizedBox(height: 12),
          Text(
            'VB-CABLE is donationware by VB-Audio. If you find it useful, you can support '
            'it at www.vb-cable.com.',
            style: context.text.bodyMedium,
          ),
        ],
      ),
    ),
    actions: [
      TextButton(onPressed: () => Navigator.pop(context, false), child: const Text('Not now')),
      FilledButton(
        onPressed: () => Navigator.pop(context, true),
        child: const Text('Get VB-CABLE'),
      ),
    ],
  );
}
