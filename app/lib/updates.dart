import 'dart:async';
import 'dart:io';
import 'dart:math' as math;
import 'dart:typed_data' show BytesBuilder;

import 'package:flutter/foundation.dart';

import 'platform.dart' as platform;
import 'src/rust/api/engine.dart' as engine;
import 'src/rust/api/engine.dart' show Update;

export 'src/rust/api/engine.dart' show Update;

enum UpdateStep { idle, looking, newest, unknown, ready, loading, installing, failed }

/// Finds the newest release on GitHub, and installs it when the user wants it. The engine checks
/// that the files are ours, see `core/engine/src/update.rs`.
class Updates extends ChangeNotifier {
  Updates({
    required this.dir,
    this.from = _release,
    this.newer = engine.newerVersion,
    this.check = engine.checkDownload,
    this.install = platform.install,
  });

  // tests of the whole way use a server of their own
  static const _release = String.fromEnvironment(
    'UPDATES',
    defaultValue: 'https://github.com/romikamreliya/soundsetu/releases/latest/download',
  );

  /// For the download.
  final String dir;
  final String from;
  final Update? Function({required List<int> list, required List<int> signature}) newer;
  final Future<void> Function({required String file, required String sha256}) check;
  final Future<void> Function(String file) install;

  UpdateStep step = UpdateStep.idle;

  /// Newer than this app. Stays once it was found.
  Update? update;

  /// Of the download, 0 to 1.
  double progress = 0;

  bool get _busy =>
      const {UpdateStep.looking, UpdateStep.loading, UpdateStep.installing}.contains(step);

  void _go(UpdateStep next) {
    step = next;
    notifyListeners();
  }

  Future<void> look() async {
    if (_busy) return;
    _go(UpdateStep.looking);
    try {
      update = await _newest();
      _go(update == null ? UpdateStep.newest : UpdateStep.ready);
    } catch (e) {
      debugPrint('update: $e');
      _go(update == null ? UpdateStep.unknown : UpdateStep.ready);
    }
  }

  Future<void> start() async {
    if (_busy) return;
    progress = 0;
    _go(UpdateStep.loading);
    try {
      // an even newer one may have come since the last look
      final found = await _newest();
      update = found;
      if (found == null) return _go(UpdateStep.newest);
      final file = File('$dir${Platform.pathSeparator}${found.file}');
      // Android goes back to the app after its first question, and the user starts once more
      if (!await _isGood(file, found)) {
        await _download(found.file, file);
        await check(file: file.path, sha256: found.sha256);
      }
      _go(UpdateStep.installing);
      await install(file.path);
      // on the PC the installer ends this app now. Otherwise the user said no to it.
      if (!Platform.isAndroid) await Future<void>.delayed(const Duration(minutes: 1));
      _go(UpdateStep.ready);
    } catch (e) {
      debugPrint('update: $e');
      await clean();
      _go(UpdateStep.failed);
    }
  }

  /// Remove the download of the last update.
  Future<void> clean() async {
    try {
      await Directory(dir).delete(recursive: true);
    } on FileSystemException {
      // there is none, or its installer is just finishing
    }
  }

  Future<Update?> _newest() async {
    final [list, signature] = await Future.wait([
      _small('SHA256SUMS.txt'),
      _small('SHA256SUMS.txt.sig'),
    ]);
    return newer(list: list, signature: signature);
  }

  Future<List<int>> _small(String name) => _open(name, (response) async {
    final bytes = BytesBuilder(copy: false);
    await for (final part in response.timeout(_patience)) {
      bytes.add(part);
      if (bytes.length > 1 << 16) throw const HttpException('too long');
    }
    return bytes.takeBytes();
  });

  Future<bool> _isGood(File file, Update found) async {
    if (!file.existsSync()) return false;
    try {
      await check(file: file.path, sha256: found.sha256);
      return true;
    } catch (_) {
      return false;
    }
  }

  Future<void> _download(String name, File file) => _open(name, (response) async {
    await file.create(recursive: true);
    final out = file.openWrite();
    var done = 0;
    try {
      await for (final part in response.timeout(_patience)) {
        out.add(part);
        done += part.length;
        final now = (done * 100 ~/ math.max(done, response.contentLength)) / 100;
        if (now != progress) {
          progress = now;
          notifyListeners();
          // a fast network must not fill the memory
          await out.flush();
        }
      }
    } finally {
      await out.close();
    }
  });

  static const _patience = Duration(seconds: 20);

  Future<T> _open<T>(String name, Future<T> Function(HttpClientResponse response) read) async {
    final client = HttpClient()
      ..connectionTimeout = _patience
      ..userAgent = 'SoundSetu';
    try {
      final request = await client.getUrl(Uri.parse('$from/$name'));
      final response = await request.close().timeout(_patience);
      if (response.statusCode != HttpStatus.ok) {
        throw HttpException('$name: ${response.statusCode}');
      }
      return await read(response);
    } finally {
      client.close(force: true);
    }
  }
}
