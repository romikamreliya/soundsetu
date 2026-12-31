import 'dart:io';

import 'package:flutter/material.dart';
import 'package:soundsetu/src/rust/api/engine.dart';
import 'package:soundsetu/src/rust/frb_generated.dart';

import 'features/connect.dart';
import 'features/home.dart';
import 'features/settings.dart';
import 'session.dart';
import 'theme/theme.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  await RustLib.init();
  final thisIs = Platform.isAndroid || Platform.isIOS ? DeviceKind.phone : DeviceKind.pc;
  runApp(
    SoundSetuApp(
      session: Session.sample(thisIs: thisIs, appVersion: engineVersion()),
    ),
  );
}

class SoundSetuApp extends StatelessWidget {
  const SoundSetuApp({super.key, required this.session});

  final Session session;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: themeMode,
    builder: (context, mode, _) => MaterialApp(
      title: 'SoundSetu',
      debugShowCheckedModeBanner: false,
      theme: setuTheme(Brightness.light),
      darkTheme: setuTheme(Brightness.dark),
      themeMode: mode,
      home: Builder(builder: (context) => WelcomeScreen(onStart: () => _devices(context))),
    ),
  );

  // Sample flow until discovery and pairing arrive in Phase 3.
  void _devices(BuildContext context) {
    final other = session.thisIs == DeviceKind.pc ? session.phone : session.pc;
    Navigator.of(context).push(
      MaterialPageRoute<void>(
        builder: (context) => DevicesScreen(
          thisIs: session.thisIs,
          trusted: const [],
          nearby: [other],
          onOpen: (device, {required paired}) => Navigator.of(context).push(
            MaterialPageRoute<void>(
              builder: (context) => GestureDetector(
                // sample only: the PC cannot see a real phone yet, so a tap finishes pairing
                onTap: session.thisIs == DeviceKind.pc ? () => _home(context) : null,
                child: PairingScreen(
                  thisIs: session.thisIs,
                  other: device,
                  code: '482915',
                  onPaired: () => _home(context),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  void _home(BuildContext context) => Navigator.of(context).pushAndRemoveUntil(
    MaterialPageRoute<void>(
      builder: (context) => HomeScreen(
        session: session,
        onDisconnect: () => Navigator.of(context).pushReplacement(
          MaterialPageRoute<void>(
            builder: (context) => WelcomeScreen(onStart: () => _devices(context)),
          ),
        ),
      ),
    ),
    (_) => false,
  );
}
