// Writes a picture of every screen to docs/design/screens. Run from app/:
//   flutter test tool/screenshots_test.dart --update-goldens
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import '../test/screens.dart';

void main() {
  setUpAll(loadFonts);
  for (final MapEntry(key: name, value: build) in screens.entries) {
    for (final (size, device) in [(phoneSize, 'phone'), (desktopSize, 'desktop')]) {
      for (final b in Brightness.values) {
        testWidgets('$name $device ${b.name}', (tester) async {
          await showScreen(tester, build(), size, brightness: b);
          for (final e in find.byType(Image).evaluate()) {
            await tester.runAsync(() => precacheImage((e.widget as Image).image, e));
          }
          await tester.pump();
          await expectLater(
            find.byType(MaterialApp),
            matchesGoldenFile('../../docs/design/screens/$name-$device-${b.name}.png'),
          );
        });
      }
    }
  }
}
