import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../session.dart';
import '../theme/tokens.dart';
import '../widgets/common.dart';
import 'settings.dart';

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
  const DevicesScreen({super.key, required this.session});
  final Session session;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: session,
    builder: (context, _) {
      final other = session.other.kind == DeviceKind.pc ? 'PC' : 'phone';
      final Session(:trusted, :nearby) = session;
      Widget list(List<Device> devices, {required bool paired}) => Panel(
        children: [
          for (final d in devices)
            SetuRow(
              icon: SetuIcons.device(d.kind),
              title: d.name,
              detail: switch ((paired, d.nearby)) {
                (true, true) => 'Ready to connect',
                (true, false) => 'Not found on this network',
                (false, _) => 'New device, needs pairing',
              },
              trailing: Icon(SetuIcons.next, size: 18, color: context.colors.inkMuted),
              onTap: () => session.open(d),
            ),
        ],
      );
      return Scaffold(
        appBar: AppBar(
          title: Text('Connect your $other'),
          actions: [
            SettingsButton(session: session),
            const SizedBox(width: Gap.s),
          ],
        ),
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
                  builder: (_) => HelpSheet(session: session),
                ),
              ),
            ),
          ],
        ),
      );
    },
  );
}

/// The PC looks for the phone, so the address is shown on the phone and typed on the PC.
class HelpSheet extends StatefulWidget {
  const HelpSheet({super.key, required this.session});
  final Session session;

  @override
  State<HelpSheet> createState() => _HelpSheetState();
}

class _HelpSheetState extends State<HelpSheet> {
  final _address = TextEditingController();
  String? _error;

  @override
  void dispose() {
    _address.dispose();
    super.dispose();
  }

  void _search() {
    if (widget.session.askAddress(_address.text)) {
      Navigator.pop(context);
    } else {
      setState(() => _error = 'Type an address like 192.168.1.20');
    }
  }

  @override
  Widget build(BuildContext context) {
    final onPc = widget.session.thisIs == DeviceKind.pc;
    final other = onPc ? 'phone' : 'PC';
    final address = widget.session.address;
    return SafeArea(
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
              'Use the same Wi-Fi or router. Guest and office Wi-Fi often block devices from '
              'seeing each other.',
              style: context.text.bodyLarge,
            ),
            const SizedBox(height: Gap.s),
            if (onPc) ...[
              Text(
                'Still nothing? Open this help on the phone and type its address here.',
                style: context.text.bodyLarge,
              ),
              const SizedBox(height: Gap.m),
              TextField(
                controller: _address,
                keyboardType: TextInputType.url,
                onSubmitted: (_) => _search(),
                decoration: InputDecoration(
                  labelText: 'Address of the phone',
                  hintText: '192.168.1.20',
                  errorText: _error,
                  border: const OutlineInputBorder(borderRadius: Radii.control),
                ),
              ),
              const SizedBox(height: Gap.m),
              FilledButton(onPressed: _search, child: const Text('Search there')),
            ] else
              Text(
                address.isEmpty
                    ? 'This phone is not connected to Wi-Fi.'
                    : 'Still nothing? On the PC, open this help and type: $address',
                style: context.text.bodyLarge,
              ),
          ],
        ),
      ),
    );
  }
}

/// The PC shows a number and the phone types it. Only needed once.
class PairingScreen extends StatelessWidget {
  const PairingScreen({super.key, required this.session});
  final Session session;

  @override
  Widget build(BuildContext context) => PopScope(
    canPop: false,
    onPopInvokedWithResult: (_, _) => session.disconnect(),
    child: ListenableBuilder(
      listenable: session,
      builder: (context, _) => Scaffold(
        appBar: AppBar(title: Text('Pair with ${session.other.name}')),
        body: PageBody(
          maxWidth: 440,
          children: [
            const SizedBox(height: Gap.l),
            if (session.thisIs == DeviceKind.pc)
              ..._show(context, session.code ?? '')
            else
              _EnterCode(session: session),
            const SizedBox(height: Gap.l),
            Text(
              'You only need to do this once.',
              textAlign: TextAlign.center,
              style: context.text.bodyMedium,
            ),
            const SizedBox(height: Gap.l),
            OutlinedButton(onPressed: session.disconnect, child: const Text('Cancel')),
          ],
        ),
      ),
    ),
  );

  List<Widget> _show(BuildContext context, String code) => [
    Text(
      'Type this number on your phone',
      textAlign: TextAlign.center,
      style: context.text.titleMedium,
    ),
    const SizedBox(height: Gap.m),
    Panel(
      children: [
        Padding(
          padding: const EdgeInsets.symmetric(vertical: Gap.l),
          child: Semantics(
            label: code.split('').join(' '),
            excludeSemantics: true,
            child: Text(
              code.length == 6 ? '${code.substring(0, 3)} ${code.substring(3)}' : '…',
              textAlign: TextAlign.center,
              style: context.text.headlineMedium!.copyWith(
                fontSize: 44,
                height: 1.2,
                letterSpacing: 4,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
          ),
        ),
      ],
    ),
  ];
}

class _EnterCode extends StatefulWidget {
  const _EnterCode({required this.session});
  final Session session;

  @override
  State<_EnterCode> createState() => _EnterCodeState();
}

class _EnterCodeState extends State<_EnterCode> {
  final _code = TextEditingController();

  @override
  void dispose() {
    _code.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      Text(
        'Type the number that your PC is showing',
        textAlign: TextAlign.center,
        style: context.text.titleMedium,
      ),
      const SizedBox(height: Gap.m),
      TextField(
        controller: _code,
        autofocus: true,
        keyboardType: TextInputType.number,
        inputFormatters: [
          FilteringTextInputFormatter.digitsOnly,
          LengthLimitingTextInputFormatter(6),
        ],
        textAlign: TextAlign.center,
        style: context.text.headlineMedium!.copyWith(letterSpacing: 8),
        decoration: InputDecoration(
          labelText: '6-digit number',
          floatingLabelAlignment: FloatingLabelAlignment.center,
          errorText: widget.session.wrongCode && _code.text.isEmpty
              ? 'That number was not right. Try again.'
              : null,
          border: const OutlineInputBorder(borderRadius: Radii.control),
        ),
        onChanged: (v) {
          if (v.length < 6) return;
          _code.clear();
          widget.session.enterCode(v);
        },
      ),
    ],
  );
}
