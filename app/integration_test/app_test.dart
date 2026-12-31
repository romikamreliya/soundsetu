import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:soundsetu/main.dart' as app;
import 'package:soundsetu/src/rust/api/engine.dart';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('starts and talks to the Rust engine', (tester) async {
    await app.main();
    await tester.pumpAndSettle();
    expect(engineVersion(), contains('protocol 1'));
    expect(find.text('Find devices'), findsOneWidget);
  });
}
