// Runs a BioLang script through the Dart SDK and prints what it printed:
//
//   cd benchmarks/correctness/sdk_runners/dart
//   dart run bin/run_bl.dart [--cwd DIR] script.bl
//
// `dart run` has to start in this package, so --cwd names the folder the
// script runs in (its relative paths are read from there). BIOLANG_LIBRARY
// names the C library; without it the build hook's build of this checkout
// is used.

import 'dart:io';

import 'package:biolang/biolang.dart';

void main(List<String> arguments) {
  final args = [...arguments];
  final at = args.indexOf('--cwd');
  if (at >= 0 && at + 1 < args.length) {
    Directory.current = args[at + 1];
    args.removeRange(at, at + 2);
  }
  if (args.length != 1) {
    stderr.writeln('usage: run_bl [--cwd DIR] <script.bl>');
    exitCode = 2;
    return;
  }
  final library = Platform.environment['BIOLANG_LIBRARY'];
  final bioLang =
      BioLang.open(library == null || library.isEmpty ? null : library);
  final session = bioLang.session(onOutput: stdout.write);
  try {
    session.eval(File(args[0]).readAsStringSync());
  } on BioLangException catch (e) {
    stderr.writeln('${e.kind}: ${e.message}');
    exitCode = 1;
  } finally {
    session.close();
  }
}
