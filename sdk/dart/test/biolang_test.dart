// The parts of the Dart package the shared cases do not reach.

import 'dart:async';

import 'package:biolang/biolang.dart';
import 'package:test/test.dart';

import 'conformance_test.dart' show libraryPath;

void main() {
  final bioLang = BioLang.open(libraryPath());
  late Session session;
  final printed = StringBuffer();

  setUp(() {
    printed.clear();
    session = bioLang.session(onOutput: printed.write);
  });
  tearDown(() => session.close());

  Object? roundTrip(Object? value) {
    session['x'] = value;
    return session['x'];
  }

  Matcher kind(String kind) =>
      isA<BioLangException>().having((e) => e.kind, 'kind', kind);

  test('values keep their Dart types', () {
    for (final value in <Object?>[
      null,
      true,
      0,
      -7,
      1 << 62,
      1.5,
      6.0,
      'TP53',
      [1, 'a', null],
      {
        'gene': 'TP53',
        'hits': [1, 2]
      },
      const Dna('ACGT'),
      const Protein('MEEP'),
    ]) {
      final got = roundTrip(value);
      expect(got, equals(value));
      if (value is! List && value is! Map) {
        expect(got.runtimeType, value.runtimeType, reason: '$value');
      }
    }
    expect(roundTrip(6.0), isA<double>());
    expect(roundTrip(6), isA<int>());
  });

  test('sets, tuples, tables and matrices', () {
    expect(roundTrip(<Object?>{'s1', 's2'}), {'s1', 's2'});
    expect(roundTrip(BlTuple([1, 'a'])), BlTuple([1, 'a']));
    final table = BlTable([
      'gene',
      'n'
    ], [
      ['TP53', 1],
      ['MYC', null]
    ]);
    expect(roundTrip(table), table);
    final matrix = Matrix(2, 2, [1, 2, 3, 4], rowNames: ['r1', 'r2']);
    expect(roundTrip(matrix), matrix);
    expect(roundTrip(double.nan), isNaN);
  });

  test('values Dart has no form for come out opaque and cannot go back', () {
    final range = session.eval('1..4');
    expect(range, isA<Opaque>().having((o) => o.type, 'type', 'Range'));
    expect(() => session['y'] = range, throwsA(kind('ArgumentError')));
  });

  test('refusals', () {
    expect(
        () => session['x'] = const Dna('ACGZ'), throwsA(kind('ArgumentError')));
    expect(() => session['x'] = {1: 'a'}, throwsA(kind('ArgumentError')));
    expect(() => session['x'] = DateTime(2026), throwsA(kind('ArgumentError')));
    final loop = <Object?>[];
    loop.add(loop);
    expect(() => session['x'] = loop, throwsA(kind('ArgumentError')));
    expect(() => session.eval('undefined_thing'), throwsA(kind('NameError')));
    for (final run in [
      () => session.eval('gc_content(42)'),
      () => session.call('gc_content', [42]),
    ]) {
      try {
        run();
        fail('no error');
      } on BioLangException catch (e) {
        // An eval message already names its kind; toString names it once.
        expect('TypeError'.allMatches(e.toString()).length, 1, reason: '$e');
      }
    }
  });

  test('printing reaches onOutput, also before an error', () {
    session.eval('println("hello")');
    expect(printed.toString(), 'hello\n');
    printed.clear();
    expect(() => session.eval('println("before")\nnope()'),
        throwsA(kind('NameError')));
    expect(printed.toString(), 'before\n');
  });

  test('the generated methods give what call gives', () {
    final counts = BlTable([
      'gene',
      'count'
    ], [
      ['TP53', 120],
      ['MYC', 45]
    ]);
    const ambiguous = {'ambiguous': 'count'};
    expect(session.gcContent(const Dna('ATGCGC')),
        session.call('gc_content', [const Dna('ATGCGC')]));
    expect(session.gcContent(const Dna('GCNN')), 1.0);
    expect(session.gcContent(const Dna('GCNN'), ambiguous), 0.5);
    expect(
        session.mean([1, 2, 3, 4]),
        session.call('mean', [
          [1, 2, 3, 4]
        ]));
    expect(session.nrow(counts), 2);
    expect(session.select(counts, 'gene', ['count']),
        session.call('select', [counts, 'gene', 'count']));
    expect(session.max(3, [7, 5]), session.call('max', [3, 7, 5]));
    expect(
        session.head([1, 2, 3, 4, 5, 6]),
        session.call('head', [
          [1, 2, 3, 4, 5, 6]
        ]));
    expect(session.head([1, 2, 3], 2), [1, 2]);
    // Renamed: `set` begins a setter, and every object has toString.
    expect(session.setBuiltin(['a', 'b', 'a']), {'a', 'b'});
    expect(session.toStringBuiltin(42), '42');
    printed.clear();
    session.println(['hello', 1]);
    expect(printed.toString(), 'hello 1\n');
    expect(() => session.mean('not a list'), throwsA(kind('TypeError')));
  });

  test('a closed session is an error', () {
    final other = bioLang.session();
    other.close();
    other.close();
    expect(() => other.eval('1'), throwsA(kind('SessionError')));
  });

  test('a deep recursion is an error, not a crash', () {
    session.eval('fn depth(n) { if n == 0 { 0 } else { 1 + depth(n - 1) } }');
    expect(session.eval('depth(590)'), 590);
    expect(
        () => session.eval('depth(100000)'), throwsA(kind('RecursionLimit')));
  });

  test('a call on a background isolate can be interrupted from here', () async {
    final running = session.evalAsync('let n = 0\nwhile true { n = n + 1 }');
    await Future<void>.delayed(const Duration(milliseconds: 300));
    session.interrupt();
    await expectLater(running, throwsA(kind('Interrupted')));
    expect(await session.evalAsync('1 + 1'), 2);
  });

  test('the library the build hook bundles opens without a path', () {
    final bundled = BioLang.open();
    expect(bundled.path, isNull);
    final s = bundled.session();
    expect(s.call('reverse_complement', [const Dna('ATGCCA')]),
        const Dna('TGGCAT'));
    s.close();
  });

  test('the version', () {
    expect(bioLang.version, matches(RegExp(r'^\d+\.\d+\.\d+')));
  });
}
