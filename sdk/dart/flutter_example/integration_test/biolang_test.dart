// Runs on a device or emulator:
//
//   flutter test integration_test -d <device>
//
// It checks the library the build hook bundled into the app: it loads, it
// runs BioLang, values cross both ways, a background run can be stopped,
// a deep recursion is an error rather than a crash, and the app's buttons
// work.

import 'package:biolang/biolang.dart';
import 'package:biolang_flutter_example/main.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  final bioLang = BioLang.open();

  test('the bundled library loads and runs BioLang', () {
    expect(bioLang.interfaceVersion, BioLang.interfaceVersionSpoken);
    final printed = StringBuffer();
    final s = bioLang.session(onOutput: printed.write);
    expect(s.eval('println("hello from the device")\n6 * 7'), 42);
    expect(printed.toString(), 'hello from the device\n');
    expect(
      s.call('reverse_complement', [const Dna('ATGCCA')]),
      const Dna('TGGCAT'),
    );
    expect(s.call('gc_content', [const Dna('GGCC')]), 1.0);
    s['counts'] = BlTable(
      ['gene', 'count'],
      [
        ['TP53', 120],
        ['MYC', 45],
        ['EGFR', 300],
      ],
    );
    final top =
        s.eval('counts |> filter(|r| r.count > 100) |> sort_by(|r| -r.count)')
            as BlTable;
    expect(top.column('gene'), ['EGFR', 'TP53']);
    expect(
      () => s.eval('gc_content(42)'),
      throwsA(
        isA<BioLangException>().having((e) => e.kind, 'kind', 'TypeError'),
      ),
    );
    s.close();
  });

  test('a deep recursion is an error, not a crash of the app', () {
    final s = bioLang.session();
    s.eval('fn depth(n) { if n == 0 { 0 } else { 1 + depth(n - 1) } }');
    expect(s.eval('depth(590)'), 590);
    expect(
      () => s.eval('depth(100000)'),
      throwsA(
        isA<BioLangException>().having((e) => e.kind, 'kind', 'RecursionLimit'),
      ),
    );
    s.close();
  });

  test('a run on a background isolate stops when interrupted', () async {
    final s = bioLang.session();
    final running = s.evalAsync('let n = 0\nwhile true { n = n + 1 }');
    await Future<void>.delayed(const Duration(milliseconds: 500));
    s.interrupt();
    await expectLater(
      running,
      throwsA(
        isA<BioLangException>().having((e) => e.kind, 'kind', 'Interrupted'),
      ),
    );
    expect(await s.evalAsync('1 + 1'), 2);
    s.close();
  });

  testWidgets('the app runs the code in its editor, and Stop stops it', (
    tester,
  ) async {
    await tester.pumpWidget(const BioLangExample());
    await tester.tap(find.byKey(const Key('run')));
    await _pumpUntil(tester, () => _output(tester).contains('=>'));
    expect(_output(tester), contains('GC: 0.5'));
    expect(_output(tester), contains('=> GCTAACGTACGCAT'));

    await tester.enterText(
      find.byKey(const Key('code')),
      'let n = 0\nwhile true { n = n + 1 }',
    );
    await tester.tap(find.byKey(const Key('run')));
    await tester.pump(const Duration(milliseconds: 500));
    await tester.tap(find.byKey(const Key('stop')));
    await _pumpUntil(tester, () => _output(tester).contains('=>'));
    expect(_output(tester), contains('=> Interrupted'));
  });
}

String _output(WidgetTester tester) =>
    tester.widget<SelectableText>(find.byKey(const Key('output'))).data ?? '';

Future<void> _pumpUntil(WidgetTester tester, bool Function() done) async {
  for (var i = 0; i < 300 && !done(); i++) {
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 100)),
    );
    await tester.pump();
  }
  expect(done(), isTrue, reason: 'timed out; output: ${_output(tester)}');
}
