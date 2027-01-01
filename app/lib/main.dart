import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import 'features/connect.dart';
import 'features/home.dart';
import 'features/settings.dart';
import 'licenses.dart';
import 'platform.dart' as platform;
import 'session.dart';
import 'src/rust/api/engine.dart' as engine;
import 'src/rust/frb_generated.dart';
import 'theme/theme.dart';
import 'theme/tokens.dart';
import 'widgets/common.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  LicenseRegistry.addLicense(otherLicenses);
  final thisIs = Platform.isAndroid || Platform.isIOS ? DeviceKind.phone : DeviceKind.pc;
  final LiveSession session;
  try {
    if (!RustLib.instance.initialized) await RustLib.init();
    session = await LiveSession.start(thisIs);
  } catch (e) {
    runApp(StartFailed(reason: '$e'));
    return;
  }
  themeMode.value = ThemeMode.values.asNameMap()[session.theme] ?? ThemeMode.system;
  themeMode.addListener(() => engine.setTheme(theme: themeMode.value.name));
  runApp(SoundSetuApp(session: session, askPermissions: platform.askPermissions));
}

/// Shows the screen that fits the connection, whoever changed it: this device, the other one, or
/// the network.
class SoundSetuApp extends StatefulWidget {
  const SoundSetuApp({super.key, required this.session, this.askPermissions});
  final Session session;
  final Future<void> Function()? askPermissions;

  @override
  State<SoundSetuApp> createState() => _SoundSetuAppState();
}

class _SoundSetuAppState extends State<SoundSetuApp> {
  final _navigator = GlobalKey<NavigatorState>();
  late var _stage = s.stage;
  late var _welcome = s.trusted.isEmpty;

  Session get s => widget.session;

  @override
  void initState() {
    super.initState();
    s.addListener(_follow);
  }

  @override
  void dispose() {
    s.removeListener(_follow);
    super.dispose();
  }

  void _follow() {
    if (s.stage == _stage) return;
    // settings and choosers belong to the screen that is going away
    _navigator.currentState?.popUntil((route) => route.isFirst);
    setState(() => _stage = s.stage);
  }

  Future<void> _start() async {
    await widget.askPermissions?.call();
    setState(() => _welcome = false);
  }

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: themeMode,
    builder: (context, mode, _) => MaterialApp(
      title: 'SoundSetu',
      navigatorKey: _navigator,
      debugShowCheckedModeBanner: false,
      theme: setuTheme(Brightness.light),
      darkTheme: setuTheme(Brightness.dark),
      themeMode: mode,
      home: switch (_stage) {
        Stage.devices when _welcome => WelcomeScreen(onStart: _start),
        Stage.devices => DevicesScreen(session: s),
        Stage.pairing => PairingScreen(session: s),
        Stage.home => HomeScreen(session: s),
      },
    ),
  );
}

/// Without the engine there is nothing else to show.
class StartFailed extends StatelessWidget {
  const StartFailed({super.key, required this.reason});
  final String reason;

  @override
  Widget build(BuildContext context) => MaterialApp(
    debugShowCheckedModeBanner: false,
    theme: setuTheme(Brightness.light),
    darkTheme: setuTheme(Brightness.dark),
    home: Builder(
      builder: (context) => Scaffold(
        body: PageBody(
          children: [
            const SizedBox(height: Gap.xl),
            Text('SoundSetu could not start', style: context.text.headlineMedium),
            const SizedBox(height: Gap.s),
            Text(
              'Close it and open it again. If that does not help, restart this device.',
              style: context.text.bodyLarge,
            ),
            const SizedBox(height: Gap.m),
            SelectableText(reason, style: context.text.bodyMedium),
          ],
        ),
      ),
    ),
  );
}
