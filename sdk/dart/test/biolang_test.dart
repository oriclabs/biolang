// The parts of the Dart package the shared cases do not reach.

import 'dart:async';
import 'dart:ffi';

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
        'hits': [1, 2],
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
    final table = BlTable(
      ['gene', 'n'],
      [
        ['TP53', 1],
        ['MYC', null],
      ],
    );
    expect(roundTrip(table), table);
    final matrix = Matrix(2, 2, [1, 2, 3, 4], rowNames: ['r1', 'r2']);
    expect(roundTrip(matrix), matrix);
    expect(roundTrip(double.nan), isNaN);
  });

  test('values Dart has no form for come out opaque and go back by handle', () {
    final range = session.eval('1..4');
    expect(range, isA<Opaque>().having((o) => o.type, 'type', 'Range'));
    session['y'] = range;
    expect(session.eval('str(y)'), (range as Opaque).text);
    final variant = session.eval('variant("chr1", 100, "A", "G")') as Opaque;
    expect(variant.fields?['pos'], 100);
    expect(session.call('is_snp', [variant]), true);
    expect(
      () => session['y'] = const Opaque('Range', '1..4'),
      throwsA(kind('ArgumentError')),
    );
  });

  test('refusals', () {
    expect(
      () => session['x'] = const Dna('ACGZ'),
      throwsA(kind('ArgumentError')),
    );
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

  test('releaseAll frees what a batch holds', () {
    final batch = session.eval(
      '[variant("chr1", 100, "A", "G"), '
      '{v: variant("chr2", 5, "C", "T"), n: 7}]',
    );
    expect(session.releaseAll(batch), 2);
    expect(
      () => session.isSnp((batch as List)[0]),
      throwsA(kind('ArgumentError')),
    );
    expect(session.releaseAll(batch), 0);
    expect(session.releaseAll([1, 'a', null]), 0);
  });

  test('printing reaches onOutput, also before an error', () {
    session.eval('println("hello")');
    expect(printed.toString(), 'hello\n');
    printed.clear();
    expect(
      () => session.eval('println("before")\nnope()'),
      throwsA(kind('NameError')),
    );
    expect(printed.toString(), 'before\n');
  });

  test('the generated methods give what call gives', () {
    final counts = BlTable(
      ['gene', 'count'],
      [
        ['TP53', 120],
        ['MYC', 45],
      ],
    );
    const ambiguous = {'ambiguous': 'count'};
    expect(
      session.gcContent(const Dna('ATGCGC')),
      session.call('gc_content', [const Dna('ATGCGC')]),
    );
    expect(session.gcContent(const Dna('GCNN')), 1.0);
    expect(session.gcContent(const Dna('GCNN'), ambiguous), 0.5);
    expect(
      session.mean([1, 2, 3, 4]),
      session.call('mean', [
        [1, 2, 3, 4],
      ]),
    );
    expect(session.nrow(counts), 2);
    expect(
      session.select(counts, 'gene', ['count']),
      session.call('select', [counts, 'gene', 'count']),
    );
    expect(session.max(3, [7, 5]), session.call('max', [3, 7, 5]));
    expect(
      session.head([1, 2, 3, 4, 5, 6]),
      session.call('head', [
        [1, 2, 3, 4, 5, 6],
      ]),
    );
    expect(session.head([1, 2, 3], 2), [1, 2]);
    // Renamed: `set` begins a setter, and every object has toString.
    expect(session.setBuiltin(['a', 'b', 'a']), {'a', 'b'});
    expect(session.toStringBuiltin(42), '42');
    printed.clear();
    session.println(['hello', 1]);
    expect(printed.toString(), 'hello 1\n');
    expect(() => session.mean('not a list'), throwsA(kind('TypeError')));
  });

  test('a method whose builtin has one return type returns that type', () {
    final double gc = session.gcContent(const Dna('GGCA'));
    final int length = session.len(const Dna('ACGT'));
    final String upper = session.upper('tp53');
    final Rna rna = session.transcribe(const Dna('ATGGCC'));
    final Protein protein = session.translate(rna);
    final BlTable table = session.toTable([
      {'gene': 'TP53', 'count': 3},
      {'gene': 'MYC', 'count': 5},
    ]);
    // sum is Int|Float in the metadata, so it returns the value as it came.
    final Object? sum = session.sum([1, 2, 3]);
    expect(gc, 0.75);
    expect(length, 4);
    expect(upper, 'TP53');
    expect(rna, const Rna('AUGGCC'));
    expect(protein, const Protein('MA'));
    expect(table.column('gene'), ['TP53', 'MYC']);
    expect(sum, 6);
    // The max of an empty column is nil, not the Float col_max promises.
    expect(
      () => session.colMax(BlTable(['a']), 'a'),
      throwsA(
        isA<BioLangException>()
            .having((e) => e.kind, 'kind', 'ReturnTypeError')
            .having(
              (e) => e.message,
              'message',
              'col_max returned Nil, not Float',
            ),
      ),
    );
    // A failed call throws its own error, as before.
    expect(() => session.len(42), throwsA(kind('TypeError')));
  });

  test('a closed session is an error', () {
    final other = bioLang.session();
    other.close();
    other.close();
    expect(() => other.eval('1'), throwsA(kind('SessionError')));
  });

  test('a session dropped without close is closed by the collector', () async {
    // The library's own functions, to see which sessions it still has:
    // interrupting one it no longer has fails. Ids count up, so a session
    // alone between two probes is the one dropped here. The other test files
    // open sessions in this process at the same time: a try that one of
    // theirs fell into is left out.
    final library = DynamicLibrary.open(libraryPath());
    final open = library.lookupFunction<Uint64 Function(), int Function()>(
      'bl_session_open',
    );
    final close = library
        .lookupFunction<Int32 Function(Uint64), int Function(int)>(
          'bl_session_close',
        );
    final interrupt = library
        .lookupFunction<Int32 Function(Uint64), int Function(int)>(
          'bl_session_interrupt',
        );
    final ids = <int>[];
    for (var tries = 0; tries < 1000 && ids.length < 20; tries++) {
      final before = open();
      close(before);
      final dropped = bioLang.session();
      final after = open();
      close(after);
      dropped.eval('let x = str_repeat("A", 100000)');
      if (after == before + 2) ids.add(before + 1);
    }
    expect(ids, hasLength(20));
    var stillOpen = ids.length;
    // Dart cannot be told to collect: make garbage until it does.
    for (var round = 0; round < 200 && stillOpen > 0; round++) {
      var junk = <List<int>>[];
      for (var i = 0; i < 2000; i++) {
        junk.add(List<int>.filled(500, i));
      }
      junk = [];
      await Future<void>.delayed(const Duration(milliseconds: 5));
      stillOpen = ids.where((id) => interrupt(id) == 0).length;
    }
    expect(stillOpen, 0, reason: 'dropped sessions still open');
    // Closing by hand detaches the finalizer, and a session in use is left
    // alone.
    final kept = bioLang.session();
    expect(kept.eval('1 + 1'), 2);
    kept.close();
    expect(session.eval('2 + 2'), 4);
  });

  test('a lone surrogate is an ArgumentError, not a JSON error', () {
    const lone = 'ab\uD800c';
    for (final value in <Object?>[
      lone,
      ['ok', lone],
      {lone: 1},
      const Dna(lone),
      BlTable([lone]),
      Matrix(1, 1, [1], rowNames: [lone]),
    ]) {
      expect(
        () => session['x'] = value,
        throwsA(kind('ArgumentError')),
        reason: '$value',
      );
    }
    expect(() => session.eval('"$lone"'), throwsA(kind('ArgumentError')));
    expect(() => session.call(lone), throwsA(kind('ArgumentError')));
    expect(() => session['x'] = 'a\uDC00', throwsA(kind('ArgumentError')));
    // A pair is one character, and goes through.
    expect(roundTrip('gene \u{1F9EC}'), 'gene \u{1F9EC}');
  });

  test('a deep recursion is an error, not a crash', () {
    session.eval('fn depth(n) { if n == 0 { 0 } else { 1 + depth(n - 1) } }');
    expect(session.eval('depth(590)'), 590);
    expect(
      () => session.eval('depth(100000)'),
      throwsA(kind('RecursionLimit')),
    );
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
    expect(
      s.call('reverse_complement', [const Dna('ATGCCA')]),
      const Dna('TGGCAT'),
    );
    s.close();
  });

  test('the version', () {
    expect(bioLang.version, matches(RegExp(r'^\d+\.\d+\.\d+')));
  });

  test('a registered package is used by name, within what it declares', () {
    final s = bioLang.session();
    addTearDown(s.close);
    final name = s.registerPackage({
      'schema': 1,
      'name': 'dart_calc',
      'version': '0.1.0',
      'capabilities': <String>[],
      'modules': {
        'dart_calc':
            'import "dart_calc/src/h" as h\nfn twice(x) { h.dbl(x) }\nfn peek(p) { read_text(p) }\n',
        'dart_calc/src/h': 'fn dbl(x) { x * 2 }\n',
      },
    });
    expect(name, 'dart_calc');
    final calc = s.use('dart_calc');
    expect(calc.call('twice', [21]), 42);
    expect(calc.functions()..sort(), ['peek', 'twice']);
    expect(
      () => calc.call('peek', ['pubspec.yaml']),
      throwsA(
        isA<BioLangException>().having(
          (e) => e.kind,
          'kind',
          'PermissionDenied',
        ),
      ),
    );
    s.registerPackage(
      '{"schema":1,"name":"dart_calc","version":"0.2.0","modules":{"dart_calc":"fn twice(x) { x * 3 }"}}',
    );
    expect(calc.call('twice', [2]), 6);
    expect(
      () => s.registerPackage(
        '{"schema":1,"name":"dart_new","version":"1","biolang":">=99","modules":{"dart_new":"1"}}',
      ),
      throwsA(
        isA<BioLangException>().having((e) => e.kind, 'kind', 'PackageError'),
      ),
    );
    expect(() => s.use('apis" as x'), throwsArgumentError);
    expect(s.use('apis').functions(), contains('ncbi_gene'));
  });
}
