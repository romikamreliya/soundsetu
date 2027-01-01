import 'dart:io';

import 'package:flutter/services.dart';

/// See `MainActivity.kt`.
const _android = MethodChannel('soundsetu');

/// Where to keep settings, and the name other devices see.
Future<({String dir, String name})> aboutThisDevice() async {
  if (Platform.isAndroid) {
    final about = (await _android.invokeMapMethod<String, String>('about'))!;
    return (dir: about['dir']!, name: about['name']!);
  }
  final base = Platform.environment['APPDATA'] ?? Directory.systemTemp.path;
  return (dir: '$base\\SoundSetu', name: Platform.localHostname);
}

/// Microphone and notifications. Nothing to ask on Windows. Returns whether the microphone may be
/// used. After "Don't ask again" only the phone's settings can change it.
Future<bool> askPermissions({bool orOpenSettings = false}) async {
  if (!Platform.isAndroid) return true;
  return await _android.invokeMethod<bool>('askPermissions', orOpenSettings) ?? false;
}

/// Keep the connection while the app is in the background. Ends by itself after disconnecting.
Future<void> keepRunning() async {
  if (Platform.isAndroid) await _android.invokeMethod<void>('keepRunning');
}

/// Whether Android lets the app run in the background without limits. Always true elsewhere.
Future<bool> runsFreely() async =>
    !Platform.isAndroid || (await _android.invokeMethod<bool>('runsFreely') ?? true);

Future<void> askToRunFreely() async {
  if (Platform.isAndroid) await _android.invokeMethod<void>('askToRunFreely');
}

/// Put the downloaded version in the place of this one.
Future<void> install(String file) async {
  if (Platform.isAndroid) {
    await _android.invokeMethod<void>('install', file);
  } else {
    // it ends this app, and opens the new one
    const quiet = ['/SILENT', '/SUPPRESSMSGBOXES', '/NORESTART'];
    await Process.start(file, quiet, mode: ProcessStartMode.detached);
  }
}

/// Open a web page or a page of the Windows settings.
Future<void> openOnPc(String address) async {
  if (Platform.isWindows) await Process.start('explorer', [address]);
}
