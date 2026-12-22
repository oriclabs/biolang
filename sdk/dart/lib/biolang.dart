/// The BioLang bioinformatics engine for Dart and Flutter.
///
/// ```dart
/// final bioLang = BioLang.open('path/to/biolang.dll');
/// final session = bioLang.session();
/// session.gcContent(const Dna('ATGCGC'));           // 0.666...
/// session.call('gc_content', [const Dna('ATGCGC')]); // the same, by name
/// session.eval('fn double(x) { x * 2 }');
/// session.call('double', [21]);                     // 42
/// session.close();
/// ```
///
/// Every builtin is a method of [Session], through the [SessionBuiltins]
/// extension; [Session.call] calls one, or a function the session defined,
/// by name. The functions of the bundled `apis` package are methods of
/// `session.apis`, through the [SessionPackages] extension:
/// `session.apis.ncbiGene('TP53')`.
library;

export 'src/builtins.g.dart' show SessionBuiltins;
export 'src/packages.g.dart';
export 'src/session.dart' show BioLang, BioLangPackage, Session;
export 'src/values.dart';
