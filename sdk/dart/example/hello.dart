// A Dart program using BioLang.
//
//   dart run example/hello.dart <path to biolang.dll / libbiolang.so / libbiolang.dylib>

import 'package:biolang/biolang.dart';

Future<void> main(List<String> args) async {
  final bioLang = BioLang.open(args.isEmpty ? null : args.first);
  final session = bioLang.session(
      onOutput: (text) => print('[biolang] ${text.trimRight()}'));
  print('BioLang ${bioLang.version}');

  session.eval('println(f"GC content: {gc_content(dna\\"ATGCGTACGTTAGC\\")}")');
  // Every builtin is a method; call reaches the same builtins by name.
  print('reverse complement: '
      '${session.reverseComplement(const Dna('ATGCCA'))}');
  print('mean: ${session.call('mean', [
        [2.5, 3.5, 6.0]
      ])}');

  session['counts'] = BlTable([
    'gene',
    'count'
  ], [
    ['TP53', 120],
    ['MYC', 45],
    ['EGFR', 300]
  ]);
  final top = session
          .eval('counts |> filter(|r| r.count > 100) |> sort_by(|r| -r.count)')
      as BlTable;
  for (final row in top.toRecords()) {
    print('  ${row['gene']}: ${row['count']}');
  }

  try {
    session.eval('gc_content(42)');
  } on BioLangException catch (e) {
    print('caught ${e.kind}');
  }

  // A long run on a background isolate, stopped from this one.
  final running = session.evalAsync('let n = 0\nwhile true { n = n + 1 }');
  await Future<void>.delayed(const Duration(milliseconds: 300));
  session.interrupt();
  try {
    await running;
  } on BioLangException catch (e) {
    print('stopped: ${e.kind}; next result: ${session.eval('1 + 1')}');
  }
  session.close();
}
