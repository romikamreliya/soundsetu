import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:soundsetu/features/home.dart';
import 'package:soundsetu/main.dart';
import 'package:soundsetu/session.dart';
import 'package:soundsetu/theme/tokens.dart';

import 'screens.dart';

double _contrast(Color a, Color b) {
  final x = a.computeLuminance(), y = b.computeLuminance();
  return (math.max(x, y) + .05) / (math.min(x, y) + .05);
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
    s.usePcAudio();
    expect(s.mode, isNull);
  });

  test('changing the mode keeps a headset that was chosen by hand', () {
    final s = Session.sample();
    s.setPort(Endpoint(s.phone, s.phone.portsFor(mic: true).last));
    s.setMode(AudioMode.micOnly);
    expect(s.mic.port.bluetooth, isTrue);
  });

  testWidgets('tapping a mode moves the speaker to the PC', (tester) async {
    final s = Session.sample();
    await showScreen(tester, HomeScreen(session: s, onDisconnect: () {}), phoneSize);
    await tester.ensureVisible(find.text('Mic only'));
    await tester.tap(find.text('Mic only'));
    await tester.pump();
    expect(s.mode, AudioMode.micOnly);
    expect(find.textContaining('Realtek speakers'), findsOneWidget);
  });

  testWidgets('mic modes ask for the driver first, speaker only does not', (tester) async {
    final s = Session.sample()
      ..usePcAudio()
      ..micDriverReady = false;
    await showScreen(tester, HomeScreen(session: s, onDisconnect: () {}), desktopSize);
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
    final s = Session.sample()
      ..usePcAudio()
      ..micDriverReady = false;
    await showScreen(tester, HomeScreen(session: s, onDisconnect: () {}), desktopSize);
    await tester.tap(find.text('Microphone'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Built-in microphone'));
    await tester.pumpAndSettle();
    expect(s.mic.onPhone, isFalse);
    await tester.tap(find.text('Install VB-CABLE'));
    await tester.pumpAndSettle();
    expect(s.mic.onPhone, isTrue);
  });

  testWidgets('muting does not change the layout', (tester) async {
    final s = Session.sample();
    await showScreen(tester, HomeScreen(session: s, onDisconnect: () {}), phoneSize);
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
    var left = 0;
    await showScreen(tester, HomeScreen(session: s, onDisconnect: () => left++), phoneSize);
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

    s.update(() => s.link = LinkState.lost);
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Use PC mic and speaker'));
    await tester.tap(find.text('Use PC mic and speaker'));
    expect((s.mode, left), (null, 1));
  });

  testWidgets('first start leads to pairing', (tester) async {
    await tester.pumpWidget(SoundSetuApp(session: Session.sample(thisIs: DeviceKind.phone)));
    await tester.tap(find.text('Find devices'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('My PC'));
    await tester.pumpAndSettle();
    expect(find.text('Scan QR code'), findsOneWidget);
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
