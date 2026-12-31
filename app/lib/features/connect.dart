import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:qr/qr.dart';

import '../session.dart';
import '../theme/tokens.dart';
import '../widgets/common.dart';

/// First start only.
class WelcomeScreen extends StatelessWidget {
  const WelcomeScreen({super.key, required this.onStart});
  final VoidCallback onStart;

  @override
  Widget build(BuildContext context) => Scaffold(
    body: PageBody(
      maxWidth: 440,
      children: [
        const SizedBox(height: Gap.xl * 2),
        Center(
          child: ClipRRect(
            borderRadius: const BorderRadius.all(Radius.circular(22)),
            child: Image.asset('assets/brand/icon.png', width: 96, height: 96),
          ),
        ),
        const SizedBox(height: Gap.xl),
        Text(
          'Any mic. Any speaker.',
          textAlign: TextAlign.center,
          style: context.text.headlineMedium,
        ),
        const SizedBox(height: Gap.s),
        Text(
          'Use your phone as the microphone or speaker of your PC. '
          'Both devices need the same Wi-Fi or network.',
          textAlign: TextAlign.center,
          style: context.text.bodyLarge!.copyWith(color: context.colors.inkMuted),
        ),
        const SizedBox(height: Gap.xl),
        FilledButton(onPressed: onStart, child: const Text('Find devices')),
        const SizedBox(height: Gap.m),
        Text(
          'Sound goes straight between your devices. Nothing is recorded or uploaded.',
          textAlign: TextAlign.center,
          style: context.text.bodyMedium,
        ),
      ],
    ),
  );
}

class DevicesScreen extends StatelessWidget {
  const DevicesScreen({
    super.key,
    required this.thisIs,
    required this.trusted,
    required this.nearby,
    required this.onOpen,
  });

  final DeviceKind thisIs;
  final List<Device> trusted;
  final List<Device> nearby;
  final void Function(Device device, {required bool paired}) onOpen;

  @override
  Widget build(BuildContext context) {
    final other = thisIs == DeviceKind.pc ? 'phone' : 'PC';
    Widget list(List<Device> devices, {required bool paired}) => Panel(
      children: [
        for (final d in devices)
          SetuRow(
            icon: SetuIcons.device(d.kind),
            title: d.name,
            detail: paired ? 'Ready to connect' : 'New device, needs pairing',
            trailing: Icon(SetuIcons.next, size: 18, color: context.colors.inkMuted),
            onTap: () => onOpen(d, paired: paired),
          ),
      ],
    );
    return Scaffold(
      appBar: AppBar(title: Text('Connect your $other')),
      body: PageBody(
        children: [
          if (trusted.isEmpty && nearby.isEmpty) ...[
            const SizedBox(height: Gap.xl),
            Icon(SetuIcons.wifi, size: 48, color: context.colors.primary),
            const SizedBox(height: Gap.m),
            Text(
              'Looking for your $other…',
              textAlign: TextAlign.center,
              style: context.text.titleLarge,
            ),
            const SizedBox(height: Gap.s),
            Text(
              'Open SoundSetu on your $other and keep both devices on the same network.',
              textAlign: TextAlign.center,
              style: context.text.bodyLarge!.copyWith(color: context.colors.inkMuted),
            ),
            const SizedBox(height: Gap.l),
          ],
          if (trusted.isNotEmpty) ...[
            const SectionTitle('Your devices'),
            list(trusted, paired: true),
          ],
          if (nearby.isNotEmpty) ...[const SectionTitle('Nearby'), list(nearby, paired: false)],
          const SizedBox(height: Gap.m),
          Align(
            child: TextButton.icon(
              icon: const Icon(SetuIcons.help, size: 20),
              label: Text('Can’t see your $other?'),
              onPressed: () => showModalBottomSheet<void>(
                context: context,
                isScrollControlled: true,
                builder: (_) => HelpSheet(other: other),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class HelpSheet extends StatelessWidget {
  const HelpSheet({super.key, required this.other});
  final String other;

  @override
  Widget build(BuildContext context) => SafeArea(
    child: SingleChildScrollView(
      padding: EdgeInsets.fromLTRB(
        Gap.m,
        0,
        Gap.m,
        Gap.l + MediaQuery.viewInsetsOf(context).bottom,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          Text('Can’t see your $other?', style: context.text.titleLarge),
          const SizedBox(height: Gap.m),
          Text('Check that SoundSetu is open on both devices.', style: context.text.bodyLarge),
          const SizedBox(height: Gap.s),
          Text(
            'Use the same Wi-Fi. Guest and office Wi-Fi often block devices from '
            'seeing each other.',
            style: context.text.bodyLarge,
          ),
          const SizedBox(height: Gap.s),
          Text(
            'Still nothing? Type the address shown in Settings on your $other.',
            style: context.text.bodyLarge,
          ),
          const SizedBox(height: Gap.m),
          const TextField(
            keyboardType: TextInputType.url,
            decoration: InputDecoration(
              labelText: 'Address',
              hintText: '192.168.1.20',
              border: OutlineInputBorder(borderRadius: Radii.control),
            ),
          ),
          const SizedBox(height: Gap.m),
          FilledButton(onPressed: () => Navigator.pop(context), child: const Text('Connect')),
        ],
      ),
    ),
  );
}

/// The PC shows a QR code and a number. The phone scans one or types the other.
class PairingScreen extends StatelessWidget {
  const PairingScreen({
    super.key,
    required this.thisIs,
    required this.other,
    required this.code,
    required this.onPaired,
  });

  final DeviceKind thisIs;
  final Device other;
  final String code;
  final VoidCallback onPaired;

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: Text('Pair with ${other.name}')),
    body: PageBody(
      maxWidth: 440,
      children: thisIs == DeviceKind.pc ? _show(context) : _enter(context),
    ),
  );

  List<Widget> _show(BuildContext context) => [
    const SizedBox(height: Gap.m),
    Text(
      'Scan this with SoundSetu on your phone',
      textAlign: TextAlign.center,
      style: context.text.titleMedium,
    ),
    const SizedBox(height: Gap.l),
    Center(
      child: Semantics(
        label: 'Pairing QR code',
        image: true,
        child: Container(
          width: 232,
          height: 232,
          padding: const EdgeInsets.all(20),
          decoration: const BoxDecoration(color: Colors.white, borderRadius: Radii.panel),
          child: CustomPaint(painter: _QrPainter('soundsetu://pair?code=$code')),
        ),
      ),
    ),
    const SizedBox(height: Gap.l),
    Text(
      'Or type this code on the phone',
      textAlign: TextAlign.center,
      style: context.text.bodyLarge,
    ),
    const SizedBox(height: Gap.s),
    Semantics(
      label: code.split('').join(' '),
      excludeSemantics: true,
      child: Text(
        '${code.substring(0, 3)} ${code.substring(3)}',
        textAlign: TextAlign.center,
        style: context.text.headlineMedium!.copyWith(
          fontSize: 36,
          letterSpacing: 4,
          fontFeatures: const [FontFeature.tabularFigures()],
        ),
      ),
    ),
    const SizedBox(height: Gap.l),
    Text(
      'You only need to do this once.',
      textAlign: TextAlign.center,
      style: context.text.bodyMedium,
    ),
  ];

  List<Widget> _enter(BuildContext context) => [
    const SizedBox(height: Gap.m),
    Text('Your PC is showing a QR code and a 6-digit number.', style: context.text.bodyLarge),
    const SizedBox(height: Gap.l),
    FilledButton.icon(
      onPressed: onPaired,
      icon: const Icon(SetuIcons.scan, size: 20),
      label: const Text('Scan QR code'),
    ),
    const SizedBox(height: Gap.l),
    Text('Or type the number', style: context.text.titleMedium),
    const SizedBox(height: Gap.s),
    TextField(
      keyboardType: TextInputType.number,
      autofillHints: const [AutofillHints.oneTimeCode],
      inputFormatters: [
        FilteringTextInputFormatter.digitsOnly,
        LengthLimitingTextInputFormatter(6),
      ],
      textAlign: TextAlign.center,
      style: context.text.headlineMedium!.copyWith(letterSpacing: 8),
      decoration: const InputDecoration(
        labelText: '6-digit number',
        floatingLabelAlignment: FloatingLabelAlignment.center,
        border: OutlineInputBorder(borderRadius: Radii.control),
      ),
      onChanged: (v) {
        if (v.length == 6) onPaired();
      },
    ),
    const SizedBox(height: Gap.m),
    Text('You only need to do this once.', style: context.text.bodyMedium),
  ];
}

class _QrPainter extends CustomPainter {
  _QrPainter(this.data);
  final String data;

  @override
  void paint(Canvas canvas, Size size) {
    final image = QrImage(QrCode(payload: QrPayload.fromString(data)));
    final n = image.moduleCount;
    final cell = size.width / n;
    final ink = Paint()
      ..color = SetuColors.light.ink
      ..isAntiAlias = false;
    for (var y = 0; y < n; y++) {
      for (var x = 0; x < n; x++) {
        if (image.isDark(y, x)) {
          canvas.drawRect(Rect.fromLTWH(x * cell, y * cell, cell, cell), ink);
        }
      }
    }
  }

  @override
  bool shouldRepaint(_QrPainter old) => old.data != data;
}
