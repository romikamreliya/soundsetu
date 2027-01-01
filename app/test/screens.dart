import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:soundsetu/features/connect.dart';
import 'package:soundsetu/features/home.dart';
import 'package:soundsetu/features/settings.dart';
import 'package:soundsetu/features/update.dart';
import 'package:soundsetu/session.dart';
import 'package:soundsetu/theme/theme.dart';
import 'package:soundsetu/updates.dart';

const phoneSize = Size(390, 844);
const desktopSize = Size(1080, 720);

Widget _home(void Function(Session s) change, {DeviceKind thisIs = DeviceKind.pc}) {
  final s = Session.sample(thisIs: thisIs);
  change(s);
  return HomeScreen(session: s);
}

final _s = Session.sample(appVersion: '0.1.1')
  ..nearby = const [Device('Redmi Note 14', DeviceKind.phone, [])];

Session _pairing(DeviceKind thisIs) => Session.sample(thisIs: thisIs)
  ..link = LinkState.pairing
  ..code = '482915';

void findUpdate(Session s, [UpdateStep step = UpdateStep.ready]) => s.updates
  ..update = const Update(version: '0.1.2', file: '', sha256: '')
  ..step = step
  ..progress = .4;

Widget _update(UpdateStep step, {DeviceKind thisIs = DeviceKind.pc}) {
  final s = Session.sample(thisIs: thisIs);
  findUpdate(s, step);
  return Scaffold(body: UpdateDialog(session: s));
}

/// Every screen and state, by name. Tests and screenshots both use this list.
final screens = <String, Widget Function()>{
  'welcome': () => WelcomeScreen(onStart: () {}),
  'devices': () => DevicesScreen(session: _s),
  'devices-searching': () =>
      DevicesScreen(session: Session.sample(thisIs: DeviceKind.phone)..trusted = const []),
  'help-pc': () => Scaffold(body: HelpSheet(session: _s)),
  'help-phone': () => Scaffold(
    body: HelpSheet(session: Session.sample(thisIs: DeviceKind.phone)),
  ),
  'pairing-pc': () => PairingScreen(session: _pairing(DeviceKind.pc)),
  'pairing-phone': () => PairingScreen(session: _pairing(DeviceKind.phone)),
  'pairing-phone-wrong': () => PairingScreen(session: _pairing(DeviceKind.phone)..wrongCode = true),
  'home-call': () => _home((s) {}),
  'home-mic-only': () => _home((s) => s.setMode(AudioMode.micOnly)),
  'home-problem': () => _home((s) => s.problem = Problem.virtualMic),
  'home-wrong-mic': () =>
      _home((s) => s.wrongMic = (app: 'Chrome', settings: 'chrome://settings/content/microphone')),
  'home-earpiece': () =>
      _home((s) => s.usePhoneSpeaker(s.phoneSpeakers.last), thisIs: DeviceKind.phone),
  'home-headset': () => _home((s) {
    s.phone = Device('Galaxy E15', DeviceKind.phone, [
      ...s.phone.ports,
      const AudioPort('Galaxy Buds2 Pro', id: 'out:bluetooth:buds', bluetooth: true),
    ]);
    s.setPort(Endpoint(s.phone, s.phone.portsFor(mic: true).first));
    s.usePhoneSpeaker(s.phoneSpeakers.last);
  }),
  'choose-speaker': () => Scaffold(body: PortSheet(session: _s, mic: false)),
  'home-muted': () => _home((s) => s.muted = true),
  'home-reconnecting': () => _home((s) => s.link = LinkState.reconnecting),
  'lost-not-found': () => _home(
    (s) => s
      ..link = LinkState.lost
      ..speakerSilent = true,
  ),
  'lost-on-the-phone': () => _home((s) => s.link = LinkState.lost, thisIs: DeviceKind.phone),
  'lost-offline': () => _home(
    (s) => s
      ..link = LinkState.lost
      ..lostReason = LostReason.offline,
  ),
  'lost-closed': () => _home(
    (s) => s
      ..link = LinkState.lost
      ..lostReason = LostReason.closed,
  ),
  'home-speaker-only': () => _home((s) => s.setMode(AudioMode.speakerOnly)),
  'choose-mic': () => Scaffold(body: PortSheet(session: _s, mic: true)),
  'browser-mic': () => const Scaffold(
    body: BrowserMicDialog(
      wrong: (app: 'Chrome', settings: 'chrome://settings/content/microphone'),
      micName: 'SoundSetu',
    ),
  ),
  'mic-driver': () => const Scaffold(body: MicDriverDialog()),
  'choose-mic-none-on-the-pc': () => Scaffold(
    body: PortSheet(
      session: Session.sample()
        ..pc = const Device('My PC', DeviceKind.pc, [AudioPort('Realtek speakers')]),
      mic: true,
    ),
  ),
  'home-update': () => _home(findUpdate),
  'update': () => _update(UpdateStep.ready),
  'update-phone': () => _update(UpdateStep.ready, thisIs: DeviceKind.phone),
  'update-loading': () => _update(UpdateStep.loading),
  'update-failed': () => _update(UpdateStep.failed),
  'settings': () => SettingsScreen(session: _s),
  'settings-phone': () => SettingsScreen(session: Session.sample(thisIs: DeviceKind.phone)),
};

Future<void> loadFonts() async {
  for (final (family, file) in [
    ('Hanken Grotesk', 'HankenGrotesk'),
    ('Phosphor', 'Phosphor'),
    ('Phosphor Bold', 'Phosphor-Bold'),
  ]) {
    final font = File('assets/fonts/$file.ttf').readAsBytes().then(ByteData.sublistView);
    await (FontLoader(family)..addFont(font)).load();
  }
}

Future<void> showScreen(
  WidgetTester tester,
  Widget screen,
  Size size, {
  Brightness brightness = Brightness.light,
  double textScale = 1,
}) async {
  tester.view
    ..devicePixelRatio = 1
    ..physicalSize = size;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      debugShowCheckedModeBanner: false,
      theme: setuTheme(brightness),
      builder: (context, child) => MediaQuery(
        // still pictures: the bridge does not move
        data: MediaQuery.of(
          context,
        ).copyWith(disableAnimations: true, textScaler: TextScaler.linear(textScale)),
        child: child!,
      ),
      home: screen,
    ),
  );
  await tester.pumpAndSettle();
}
