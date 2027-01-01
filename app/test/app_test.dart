import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:soundsetu/features/connect.dart';
import 'package:soundsetu/features/home.dart';
import 'package:soundsetu/licenses.dart';
import 'package:soundsetu/main.dart';
import 'package:soundsetu/session.dart';
import 'package:soundsetu/theme/tokens.dart';
import 'package:soundsetu/updates.dart';
import 'package:soundsetu/widgets/bridge.dart';

import 'screens.dart';

double _contrast(Color a, Color b) {
  final x = a.computeLuminance(), y = b.computeLuminance();
  return (math.max(x, y) + .05) / (math.min(x, y) + .05);
}

void _useThePc(Session s) {
  for (final mic in [true, false]) {
    s.setPort(Endpoint(s.pc, s.pc.portsFor(mic: mic).first));
  }
}

void main() {
  setUpAll(loadFonts);

  test('text colors pass WCAG AA (4.5:1)', () {
    for (final c in [SetuColors.light, SetuColors.dark]) {
      final pairs = {
        'ink on background': (c.ink, c.background),
        'ink on surface': (c.ink, c.surface),
        'ink on selected': (c.ink, c.selected),
        'muted on background': (c.inkMuted, c.background),
        'muted on surface': (c.inkMuted, c.surface),
        'muted on selected': (c.inkMuted, c.selected),
        'primary on surface': (c.primary, c.surface),
        'button text': (c.onPrimary, c.primary),
        'danger on surface': (c.danger, c.surface),
        'bridge text': (SetuColors.onBridge, c.bridge),
        'bridge muted text': (SetuColors.onBridgeMuted, c.bridge),
        'marigold label': (SetuColors.onMarigold, SetuColors.marigold),
      };
      pairs.forEach((name, p) => expect(_contrast(p.$1, p.$2), greaterThan(4.5), reason: name));
    }
  });

  test('modes set the microphone and the speaker', () {
    final s = Session.sample();
    expect(s.mode, AudioMode.call);
    s.setMode(AudioMode.micOnly);
    expect((s.mic.onPhone, s.speaker.onPhone), (true, false));
    s.setMode(AudioMode.speakerOnly);
    expect((s.mic.onPhone, s.speaker.onPhone), (false, true));
    _useThePc(s);
    expect(s.mode, isNull);
  });

  test('changing the mode keeps a headset that was chosen by hand', () {
    final s = Session.sample();
    s.setPort(Endpoint(s.phone, s.phone.portsFor(mic: true).last));
    s.setMode(AudioMode.micOnly);
    expect(s.mic.port.bluetooth, isTrue);
  });

  testWidgets('the sound moves between loudspeaker and earpiece with one tap', (tester) async {
    final s = Session.sample()
      ..phone = const Device('Phone', DeviceKind.phone, [
        AudioPort('Automatic', id: 'auto-speaker'),
        AudioPort('Earpiece', id: 'out:ear'),
        AudioPort('Loudspeaker', id: 'out:phone'),
      ]);
    s.setPort(Endpoint(s.phone, s.phone.ports.first));
    await showScreen(tester, HomeScreen(session: s), phoneSize);
    expect(s.phoneSpeaker!.loudspeaker, isTrue);
    // the phone listed the earpiece first
    expect(s.phoneSpeakers.first.loudspeaker, isTrue);
    await tester.tap(find.text('Earpiece'));
    await tester.pump();
    expect((s.speaker.port.id, s.phoneSpeaker!.earpiece), ('out:ear', true));
    await tester.tap(find.text('Loudspeaker'));
    await tester.pump();
    // a headset that comes later still takes over
    expect(s.speaker.port.automatic, isTrue);
    s.setMode(AudioMode.micOnly);
    await tester.pump();
    expect(find.text('Earpiece'), findsNothing);
  });

  testWidgets('the volume of the phone follows the slider and its buttons', (tester) async {
    final s = Session.sample();
    await showScreen(tester, HomeScreen(session: s), phoneSize);
    expect(find.text('80%'), findsOneWidget);
    await tester.drag(find.byType(Slider), const Offset(400, 0));
    await tester.pump();
    expect(s.volume, 100);
    expect(find.text('100%'), findsOneWidget);
    // the buttons of the phone
    s.update(() => s.volume = 40);
    await tester.pump();
    expect(find.text('40%'), findsOneWidget);

    // the phone has an older version, or the sound is on the PC
    s.update(() => s.volume = null);
    await tester.pump();
    expect(find.byType(Slider), findsNothing);
    s.update(() => s.volume = 40);
    s.setMode(AudioMode.micOnly);
    await tester.pump();
    expect(find.byType(Slider), findsNothing);
  });

  test('a headset plays while the speaker is automatic', () {
    final s = Session.sample();
    s.phone = Device('Phone', DeviceKind.phone, [
      ...s.phone.ports,
      const AudioPort('Buds', id: 'out:b', bluetooth: true),
    ]);
    s.setPort(Endpoint(s.phone, s.phone.portsFor(mic: false).first));
    expect(s.phoneSpeaker!.name, 'Buds');
    s.usePhoneSpeaker(s.phoneSpeakers.first);
    expect(s.speaker.port.id, 'out:phone');
  });

  testWidgets('tapping a mode moves the speaker to the PC', (tester) async {
    final s = Session.sample();
    await showScreen(tester, HomeScreen(session: s), phoneSize);
    await tester.ensureVisible(find.text('Mic only'));
    await tester.tap(find.text('Mic only'));
    await tester.pump();
    expect(s.mode, AudioMode.micOnly);
    expect(find.textContaining('Realtek speakers'), findsOneWidget);
  });

  testWidgets('mic modes ask for the driver first, speaker only does not', (tester) async {
    final s = Session.sample()..micDriverReady = false;
    _useThePc(s);
    await showScreen(tester, HomeScreen(session: s), desktopSize);
    await tester.tap(find.text('Speaker only'));
    await tester.pump();
    expect(s.mode, AudioMode.speakerOnly);
    await tester.tap(find.text('Calls'));
    await tester.pumpAndSettle();
    expect(find.text('Set up the microphone'), findsOneWidget);
    await tester.tap(find.text('Not now'));
    await tester.pumpAndSettle();
    expect(s.mode, AudioMode.speakerOnly);
  });

  testWidgets('choosing the phone mic by hand also asks for the driver', (tester) async {
    final s = Session.sample()..micDriverReady = false;
    _useThePc(s);
    await showScreen(tester, HomeScreen(session: s), desktopSize);
    await tester.tap(find.text('Microphone'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Phone microphone'));
    await tester.pumpAndSettle();
    expect(s.mic.onPhone, isFalse);
    await tester.tap(find.text('Get VB-CABLE'));
    await tester.pumpAndSettle();
    expect(s.mic.onPhone, isTrue);
  });

  testWidgets('the licenses of the Rust packages are complete', (tester) async {
    final entries = (await tester.runAsync(() => otherLicenses().toList()))!;
    final packages = {for (final e in entries) ...e.packages};
    expect(packages, containsAll(['Hanken Grotesk', 'unsafe-libopus', 'quinn', 'cpal']));
    expect(entries.every((e) => e.paragraphs.isNotEmpty), isTrue);
  });

  testWidgets('says which app does not hear the phone', (tester) async {
    final s = Session.sample()
      ..wrongMic = (app: 'Chrome', settings: 'chrome://settings/content/microphone');
    await showScreen(tester, HomeScreen(session: s), desktopSize);
    expect(find.textContaining('Chrome uses another microphone'), findsOneWidget);
    await tester.tap(find.text('Show me how'));
    await tester.pumpAndSettle();
    expect(find.textContaining('chrome://settings/content/microphone'), findsOneWidget);
    await tester.tap(find.text('Copy address'));
    await tester.pumpAndSettle();
    // the steps stay, the user follows them now
    expect(find.text('Copied'), findsOneWidget);
    await tester.tap(find.text('Close'));
    await tester.pumpAndSettle();
    s.update(() => s.wrongMic = (app: 'Zoom', settings: ''));
    await tester.pump();
    expect(find.textContaining('Zoom uses another microphone'), findsOneWidget);
    expect(find.text('Show me how'), findsNothing);
  });

  testWidgets('muting does not change the layout', (tester) async {
    final s = Session.sample();
    await showScreen(tester, HomeScreen(session: s), phoneSize);
    final before = tester.getTopLeft(find.text('Calls'));
    await tester.tap(find.text('Mute mic'));
    await tester.pumpAndSettle();
    expect(s.micMuted, isTrue);
    expect(tester.getTopLeft(find.text('Calls')), before);
    s.setMode(AudioMode.speakerOnly);
    expect((s.muted, s.micMuted), (true, false));
  });

  testWidgets('losing the other device shows why, and trying again goes back', (tester) async {
    final s = Session.sample();
    await showScreen(tester, HomeScreen(session: s), phoneSize);
    s.update(() => s.link = LinkState.lost);
    await tester.pumpAndSettle();
    expect(find.text('Connection lost'), findsOneWidget);
    expect(find.textContaining('not on the same network'), findsOneWidget);
    expect(find.text('Mute mic'), findsNothing);
    await tester.ensureVisible(find.text('Try again'));
    await tester.tap(find.text('Try again'));
    await tester.pumpAndSettle();
    expect(find.text('Connection lost'), findsNothing);
    expect(find.text('Reconnecting…'), findsOneWidget);
  });

  testWidgets('the app follows the connection, also from the settings', (tester) async {
    final s = Session.sample(thisIs: DeviceKind.phone)
      ..trusted = const []
      ..link = LinkState.idle;
    var asked = 0;
    await tester.pumpWidget(SoundSetuApp(session: s, askPermissions: () async => asked++));
    await tester.tap(find.text('Find devices'));
    await tester.pumpAndSettle();
    expect(asked, 1);
    expect(find.text('Looking for your PC…'), findsOneWidget);

    // the PC started pairing
    s.update(() => s.link = LinkState.pairing);
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), '12345');
    expect(s.link, LinkState.pairing);
    await tester.enterText(find.byType(TextField), '123456');
    await tester.pump(const Duration(seconds: 1));
    expect(find.text('Connected, good signal'), findsOneWidget);

    await tester.tap(find.byTooltip('Settings'));
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    expect(find.text('Sound quality'), findsOneWidget);
    s.disconnect();
    await tester.pumpAndSettle();
    expect(find.text('Connect your PC'), findsOneWidget);
  });

  testWidgets('the bars move only when there is sound', (tester) async {
    final s = Session.sample()..sound = 0;
    await tester.pumpWidget(SoundSetuApp(session: s));
    await tester.pump(const Duration(seconds: 1));
    bool moves() => tester.binding.hasScheduledFrame;
    expect(moves(), isFalse);

    s.sound = .3;
    await tester.pump(const Duration(milliseconds: 100));
    await tester.pump(const Duration(milliseconds: 100));
    expect(moves(), isTrue);

    s.sound = 0;
    for (var i = 0; i < 120; i++) {
      await tester.pump(const Duration(milliseconds: 16));
    }
    expect(moves(), isFalse);
  });

  test('a quiet room is flat and a loud voice is high', () {
    expect(barHeight(0), 0);
    expect(barHeight(.002), 0);
    expect(barHeight(.05), inInclusiveRange(.4, .7));
    expect(barHeight(1), 1);
  });

  testWidgets('a PC without a microphone says so', (tester) async {
    final s = Session.sample()
      ..pc = const Device('My PC', DeviceKind.pc, [AudioPort('Realtek speakers')]);
    s.setMode(AudioMode.speakerOnly);
    expect(s.mic.port.name, 'No microphone found');
    await showScreen(tester, Scaffold(body: PortSheet(session: s, mic: true)), phoneSize);
    await tester.tap(find.text('No microphone found'));
    expect(s.mic.onPhone, isFalse);
  });

  testWidgets('a wrong address is explained', (tester) async {
    final s = Session.sample();
    await showScreen(tester, Scaffold(body: HelpSheet(session: s)), phoneSize);
    await tester.tap(find.text('Search there'));
    await tester.pump();
    expect(find.textContaining('Type an address like'), findsOneWidget);
  });

  testWidgets('an update is offered, and nothing starts without the user', (tester) async {
    final s = Session.sample();
    await showScreen(tester, HomeScreen(session: s), phoneSize);
    expect(find.text('Update'), findsNothing);
    findUpdate(s);
    await showScreen(tester, HomeScreen(session: s), phoneSize);
    s.update(() {});
    await tester.pumpAndSettle();
    await tester.tap(find.text('Update'));
    await tester.pumpAndSettle();
    expect(find.text('SoundSetu 0.1.2'), findsOneWidget);
    expect(find.textContaining('The sound stops'), findsOneWidget);
    await tester.tap(find.text('Later'));
    await tester.pumpAndSettle();
    expect(find.text('Update'), findsOneWidget);
    expect(s.updates.step, UpdateStep.ready);
  });

  // A layout overflow fails the test, so this covers every screen at the sizes that matter.
  for (final MapEntry(key: name, value: build) in screens.entries) {
    for (final (label, size, scale) in [
      ('phone', phoneSize, 1.0),
      ('small phone, large text', const Size(320, 640), 1.6),
      ('desktop', desktopSize, 1.0),
    ]) {
      testWidgets('$name fits on $label', (tester) async {
        await showScreen(tester, build(), size, textScale: scale);
        expect(tester.takeException(), isNull);
      });
    }
  }
}
