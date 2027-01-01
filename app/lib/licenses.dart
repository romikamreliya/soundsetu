import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

/// What Flutter does not know: fonts, icons and the Rust packages (`tool/licenses.py`).
Stream<LicenseEntry> otherLicenses() async* {
  Future<String> read(String asset) => rootBundle.loadString('assets/$asset', cache: false);
  yield LicenseEntryWithLineBreaks(['Hanken Grotesk'], await read('fonts/OFL.txt'));
  yield LicenseEntryWithLineBreaks(['Phosphor Icons'], await read('fonts/Phosphor-LICENSE.txt'));
  for (final entry in (await read('licenses/rust.txt')).split('\n${'-' * 80}\n')) {
    final end = entry.indexOf('\n\n');
    yield LicenseEntryWithLineBreaks(entry.substring(0, end).split('\n'), entry.substring(end + 2));
  }
}
