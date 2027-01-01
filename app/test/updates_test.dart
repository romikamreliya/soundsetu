import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:soundsetu/updates.dart';

const _found = Update(version: '9.0.0', file: 'app.bin', sha256: 'abc');
final _bytes = List.filled(300000, 7);

void main() {
  late HttpServer server;
  late Directory dir;
  late Map<String, List<int>> files;
  final installed = <String>[];

  Updates updates({Update? newest = _found, bool genuine = true}) => Updates(
    dir: '${dir.path}/update',
    from: 'http://127.0.0.1:${server.port}',
    newer: ({required list, required signature}) {
      expect([...list, ...signature], [1, 2]);
      return newest;
    },
    check: ({required file, required sha256}) async {
      expect(sha256, 'abc');
      if (!genuine) throw Exception('not ours');
    },
    install: (file) async => installed.add(file),
  );

  setUp(() async {
    installed.clear();
    dir = await Directory.systemTemp.createTemp('soundsetu-test');
    files = {
      '/SHA256SUMS.txt': [1],
      '/SHA256SUMS.txt.sig': [2],
      '/app.bin': _bytes,
    };
    server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    server.listen((request) {
      final file = files[request.uri.path];
      request.response.statusCode = file == null ? 404 : 200;
      request.response.contentLength = file?.length ?? 0;
      request.response.add(file ?? const []);
      request.response.close();
    });
  });

  tearDown(() async {
    await server.close(force: true);
    await dir.delete(recursive: true);
  });

  /// Until the installer runs or the update ends in another way.
  Future<void> start(Updates u) async {
    final done = u.start();
    while (u.step == UpdateStep.loading) {
      await Future<void>.delayed(const Duration(milliseconds: 5));
    }
    if (u.step != UpdateStep.installing) await done;
  }

  test('finds a new version, downloads it and starts the installer', () async {
    final u = updates();
    await u.look();
    expect((u.step, u.update), (UpdateStep.ready, _found));
    final seen = <double>[];
    u.addListener(() => seen.add(u.progress));
    await start(u);
    expect(u.step, UpdateStep.installing);
    expect(await File(installed.single).readAsBytes(), _bytes);
    expect(seen.last, 1);
  });

  test('says when this is the newest version, and when it cannot know', () async {
    final u = updates(newest: null);
    await u.look();
    expect((u.step, u.update), (UpdateStep.newest, null));
    files.remove('/SHA256SUMS.txt.sig');
    await u.look();
    expect((u.step, u.update), (UpdateStep.unknown, null));
  });

  test('never installs a file that is not ours, and removes it', () async {
    final u = updates(genuine: false);
    await start(u);
    expect(u.step, UpdateStep.failed);
    expect(installed, isEmpty);
    expect(Directory(u.dir).existsSync(), isFalse);
  });

  test('a good file is not downloaded twice', () async {
    final u = updates();
    await File('${u.dir}/app.bin').create(recursive: true);
    files.remove('/app.bin');
    await start(u);
    expect(installed, hasLength(1));
  });

  test('a download that is not there can be tried again', () async {
    final u = updates();
    files.remove('/app.bin');
    await start(u);
    expect(u.step, UpdateStep.failed);
    expect(installed, isEmpty);
    files['/app.bin'] = _bytes;
    await start(u);
    expect(installed, hasLength(1));
  });
}
