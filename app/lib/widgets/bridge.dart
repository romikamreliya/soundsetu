import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../session.dart';
import '../theme/tokens.dart';
import 'common.dart';

/// From a sample between 0 and 1 to the height of the bars. Ears hear steps of loudness, not
/// samples: -50 dB is the silence of a room, -6 dB is loud.
double barHeight(double sample) {
  if (sample <= 0) return 0;
  final dB = 20 * math.log(sample) / math.ln10;
  return ((dB + 50) / 44).clamp(0, 1);
}

/// The two devices with a bridge between them. It answers one question at a glance:
/// which device is the microphone and which one is the speaker. The bars move only with the sound
/// that really goes from one device to the other.
class BridgePanel extends StatefulWidget {
  const BridgePanel({super.key, required this.session});
  final Session session;

  @override
  State<BridgePanel> createState() => _BridgePanelState();
}

class _BridgePanelState extends State<BridgePanel> with SingleTickerProviderStateMixin {
  /// Runs only while there is something to hear.
  late final _clock = AnimationController(vsync: this, duration: const Duration(seconds: 4))
    ..addListener(_follow);
  late final _app = AppLifecycleListener(onShow: _sync, onHide: _stop);
  Timer? _listen;

  /// Height of the bars, 0 to 1: what was heard last, and what is drawn on the way there.
  double _heard = 0, _shown = 0;

  Session get s => widget.session;
  bool get _live => s.link == LinkState.connected && s.mode != null;
  bool get _still => MediaQuery.disableAnimationsOf(context);

  void _sync() {
    if (!_live || _still) return _stop();
    _app; // from now on
    _listen ??= Timer.periodic(const Duration(milliseconds: 50), (_) {
      _heard = barHeight(s.level());
      if (_heard > 0 && !_clock.isAnimating) _clock.repeat();
    });
  }

  void _stop() {
    _listen?.cancel();
    _listen = null;
    _clock.stop();
    _heard = _shown = 0;
  }

  /// Up at once, down slowly, like the meter of a mixer.
  void _follow() {
    _shown += (_heard - _shown) * (_heard > _shown ? .5 : .12);
    if (_heard == 0 && _shown < .01) {
      _shown = 0;
      _clock.stop();
    }
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _sync();
  }

  @override
  void didUpdateWidget(BridgePanel old) {
    super.didUpdateWidget(old);
    _sync();
  }

  @override
  void dispose() {
    _stop();
    _app.dispose();
    _clock.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final (icon, status) = switch ((s.link, s.health)) {
      (LinkState.connecting, _) => (SetuIcons.wifi, 'Connecting…'),
      (LinkState.reconnecting, _) => (SetuIcons.wifi, 'Reconnecting…'),
      (LinkState.lost, _) => (SetuIcons.warning, 'Disconnected'),
      (_, Health.good) => (SetuIcons.wifi, 'Connected, good signal'),
      (_, Health.fair) => (SetuIcons.wifi, 'Connected, fair signal'),
      (_, Health.poor) => (SetuIcons.warning, 'Weak signal. Move closer to the router.'),
    };
    return DecoratedBox(
      decoration: BoxDecoration(color: context.colors.bridge, borderRadius: Radii.panel),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(Gap.m, Gap.m, Gap.m, Gap.l),
        child: Column(
          children: [
            Semantics(
              liveRegion: true,
              child: Row(
                mainAxisAlignment: MainAxisAlignment.center,
                children: [
                  Icon(icon, size: 18, color: SetuColors.onBridgeMuted),
                  const SizedBox(width: Gap.s),
                  Flexible(
                    child: Text(
                      status,
                      style: context.text.labelMedium!.copyWith(color: SetuColors.onBridgeMuted),
                    ),
                  ),
                ],
              ),
            ),
            const SizedBox(height: Gap.m),
            ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 380),
              child: Column(
                children: [
                  ExcludeSemantics(
                    child: AspectRatio(
                      aspectRatio: 2.3,
                      child: AnimatedBuilder(
                        animation: _clock,
                        builder: (_, _) => CustomPaint(
                          painter: _BridgePainter(
                            time: _clock.value,
                            sound: _still ? 1 : _shown,
                            live: _live,
                            pcActive: _live && (!s.mic.onPhone || !s.speaker.onPhone),
                            phoneActive: _live && (s.mic.onPhone || s.speaker.onPhone),
                          ),
                        ),
                      ),
                    ),
                  ),
                  const SizedBox(height: Gap.m),
                  Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Expanded(
                        child: _DeviceLabel(session: s, device: s.pc),
                      ),
                      Expanded(
                        child: _DeviceLabel(session: s, device: s.phone),
                      ),
                    ],
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _DeviceLabel extends StatelessWidget {
  const _DeviceLabel({required this.session, required this.device});
  final Session session;
  final Device device;

  @override
  Widget build(BuildContext context) {
    final mic = session.mic.device == device;
    final speaker = session.speaker.device == device;
    final live = session.link == LinkState.connected;
    return Column(
      children: [
        Row(
          mainAxisAlignment: MainAxisAlignment.center,
          children: [
            Icon(SetuIcons.device(device.kind), size: 20, color: SetuColors.onBridge),
            const SizedBox(width: 6),
            Flexible(
              child: Text(
                device.name,
                overflow: TextOverflow.ellipsis,
                style: context.text.titleMedium!.copyWith(color: SetuColors.onBridge),
              ),
            ),
          ],
        ),
        const SizedBox(height: Gap.s),
        ConstrainedBox(
          constraints: const BoxConstraints(minHeight: 28),
          child: Wrap(
            alignment: WrapAlignment.center,
            spacing: 6,
            runSpacing: 6,
            children: [
              if (mic)
                _Role(
                  // same visible word in both states, so the panel keeps its height
                  icon: session.micMuted ? SetuIcons.micOff : SetuIcons.mic,
                  label: 'Mic',
                  spoken: session.micMuted ? 'Mic muted' : null,
                  on: live && !session.micMuted,
                ),
              if (speaker) _Role(icon: SetuIcons.speaker, label: 'Speaker', on: live),
            ],
          ),
        ),
      ],
    );
  }
}

class _Role extends StatelessWidget {
  const _Role({required this.icon, required this.label, required this.on, this.spoken});
  final IconData icon;
  final String label;
  final String? spoken;
  final bool on;

  @override
  Widget build(BuildContext context) {
    final ink = on ? SetuColors.onMarigold : SetuColors.onBridge;
    return DecoratedBox(
      decoration: ShapeDecoration(
        color: on ? SetuColors.marigold : Colors.transparent,
        shape: StadiumBorder(
          side: BorderSide(color: on ? SetuColors.marigold : SetuColors.onBridgeMuted),
        ),
      ),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(8, 4, 10, 4),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(icon, size: 16, color: ink),
            const SizedBox(width: 4),
            Text(
              label,
              semanticsLabel: spoken,
              style: context.text.labelMedium!.copyWith(color: ink),
            ),
          ],
        ),
      ),
    );
  }
}

/// Same shapes as the logo: an arch, two ends, and sound bars.
class _BridgePainter extends CustomPainter {
  _BridgePainter({
    required this.time,
    required this.sound,
    required this.live,
    required this.pcActive,
    required this.phoneActive,
  });

  final double time, sound;
  final bool live, pcActive, phoneActive;

  static const _bars = [.30, .52, .38, .72, 1.0, .64, .86, .44, .28];

  @override
  void paint(Canvas canvas, Size size) {
    final w = size.width, h = size.height;
    final padW = w * .085, padH = h * .36;
    // pad centers sit above the middle of each device label
    final left = w * .25, right = w * .75;
    final radius = (right - left) / 2;
    final stroke = w * .03;
    final padTop = h - padH;
    final springY = padTop + padH * .3;
    final archTop = stroke / 2;

    final idle = Paint()..color = SetuColors.onBridgeMuted.withValues(alpha: .45);
    final white = Paint()..color = SetuColors.onBridge;

    final arch = Path()
      ..moveTo(left, springY)
      ..lineTo(left, archTop + radius * .82)
      ..arcToPoint(
        Offset(right, archTop + radius * .82),
        radius: Radius.elliptical(radius, radius * .82),
      )
      ..lineTo(right, springY);
    canvas.drawPath(
      arch,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = stroke
        ..color = live ? white.color : idle.color,
    );

    void end(double x, bool on) => canvas.drawRRect(
      RRect.fromRectAndRadius(
        Rect.fromLTWH(x - padW / 2, padTop, padW, padH),
        Radius.circular(padW * .42),
      ),
      on ? (Paint()..color = SetuColors.marigold) : (Paint()..color = const Color(0xFF6F9794)),
    );
    end(left, pcActive);
    end(right, phoneActive);

    final inner = right - left - padW - w * .06;
    final step = inner / _bars.length;
    final barW = step * .46;
    final maxH = h * .56;
    for (var i = 0; i < _bars.length; i++) {
      final wave = .72 + .28 * math.sin(2 * math.pi * (time * (2 + i % 3) + i * .37));
      final v = live ? _bars[i] * wave * sound : 0.0;
      final bh = math.max(barW, maxH * v);
      final x = left + padW / 2 + w * .03 + step * (i + .5);
      canvas.drawRRect(
        RRect.fromRectAndRadius(
          Rect.fromLTWH(x - barW / 2, h - bh, barW, bh),
          Radius.circular(barW / 2),
        ),
        live ? white : idle,
      );
    }
  }

  @override
  bool shouldRepaint(_BridgePainter old) =>
      old.time != time ||
      old.sound != sound ||
      old.live != live ||
      old.pcActive != pcActive ||
      old.phoneActive != phoneActive;
}
