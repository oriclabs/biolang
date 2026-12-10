/// The BioLang bioinformatics engine for Dart and Flutter.
///
/// ```dart
/// final bioLang = BioLang.open('path/to/biolang.dll');
/// final session = bioLang.session();
/// session.call('gc_content', [const Dna('ATGCGC')]); // 0.666...
/// session.eval('fn double(x) { x * 2 }');
/// session.call('double', [21]);                     // 42
/// session.close();
/// ```
library;

export 'src/session.dart' show BioLang, Session;
export 'src/values.dart';
