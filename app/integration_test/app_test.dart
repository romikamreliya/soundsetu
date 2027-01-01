import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:soundsetu/main.dart' as app;
import 'package:soundsetu/src/rust/api/engine.dart';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('starts and talks to the Rust engine', (tester) async {
    await app.main();
    await tester.pump(const Duration(seconds: 1));
    expect(engineVersion(), contains('protocol 1'));
    // the first screen depends on what was paired before
    expect(find.byType(app.SoundSetuApp), findsOneWidget);
  });
}
