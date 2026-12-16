// The cases every BioLang SDK runs (sdk/conformance/cases.json), through
// Dart values. Wire values in a case become Dart values, results become
// wire values again, and the comparison keeps int and double apart (in Dart
// `6 == 6.0` is true; in BioLang an Int is not a Float).
//
// BIOLANG_LIBRARY names the library to load; by default the debug build in
// this checkout's target directory.

import 'dart:convert';
import 'dart:io';

import 'package:biolang/biolang.dart';
import 'package:biolang/src/session.dart' show packageAlias;
import 'package:test/test.dart';

import 'methods.g.dart';

String libraryPath() {
  final given = Platform.environment['BIOLANG_LIBRARY'];
  if (given != null && given.isNotEmpty) return given;
  final name = Platform.isWindows
      ? 'biolang.dll'
      : Platform.isMacOS
          ? 'libbiolang.dylib'
          : 'libbiolang.so';
  return '../../target/debug/$name';
}

bool same(Object? got, Object? expected) {
  if (expected is Map &&
      expected.length == 1 &&
      expected.containsKey(r'$set')) {
    if (got is! Map || !got.containsKey(r'$set')) return false;
    String key(Object? v) => jsonEncode(v);
    final a = [...(got[r'$set'] as List)]
      ..sort((x, y) => key(x).compareTo(key(y)));
    final b = [...(expected[r'$set'] as List)]
      ..sort((x, y) => key(x).compareTo(key(y)));
    return same(a, b);
  }
  if (expected is int) return got is int && got == expected;
  if (expected is double) return got is double && got == expected;
  if (expected is List) {
    if (got is! List || got.length != expected.length) return false;
    for (var i = 0; i < expected.length; i++) {
      if (!same(got[i], expected[i])) return false;
    }
    return true;
  }
  if (expected is Map) {
    if (got is! Map || got.length != expected.length) return false;
    for (final key in expected.keys) {
      if (!got.containsKey(key) || !same(got[key], expected[key])) return false;
    }
    return true;
  }
  return got == expected;
}

void main() {
  final bioLang = BioLang.open(libraryPath());
  final document =
      jsonDecode(File('../conformance/cases.json').readAsStringSync()) as Map;

  test('each package has an alias of its own', () {
    final names = (document['package_aliases'] as Map)['names'] as Map;
    names.forEach((name, alias) => expect(packageAlias(name as String), alias, reason: name));
  });

  test('the library speaks this package\'s interface', () {
    expect(bioLang.interfaceVersion, document['interface_version']);
  });

  test('the shared cases', () {
    final failures = <String>[];
    var steps = 0;
    for (final testCase in document['cases'] as List) {
      final printed = StringBuffer();
      final session = bioLang.session(onOutput: printed.write);
      final stepsOfCase = testCase['steps'] as List;
      for (var index = 0; index < stepsOfCase.length; index++) {
        final step = stepsOfCase[index] as Map;
        if (step['wire_only'] == true) continue;
        steps++;
        printed.clear();
        final expect_ = step['expect'] as Map;
        var ok = true;
        Object? value;
        String? kind;
        var message = '';
        try {
          if (step.containsKey('eval')) {
            value = session.eval(step['eval'] as String);
          } else if (step.containsKey('call')) {
            value = session.call(step['call'] as String,
                Wire.decode(step['args']) as List<Object?>);
          } else if (step.containsKey('set')) {
            session[step['set'] as String] = Wire.decode(step['value']);
            value = null;
          } else if (step.containsKey('release')) {
            session.release(Opaque('', '', handle: step['release'] as int));
            value = null;
          } else {
            value = session[step['get'] as String];
          }
        } on BioLangException catch (e) {
          ok = false;
          kind = e.kind;
          message = e.message;
        }
        final wrong = <String>[];
        if (ok != expect_['ok']) wrong.add('ok');
        if (expect_.containsKey('value') &&
            !same(jsonDecode(Wire.encode(value)), expect_['value'])) {
          wrong.add('value');
        }
        if (expect_.containsKey('output') &&
            printed.toString() != expect_['output']) {
          wrong.add('output');
        }
        if (expect_.containsKey('error_kind') &&
            kind != expect_['error_kind']) {
          wrong.add('error_kind');
        }
        if (expect_.containsKey('error_contains') &&
            !message.contains(expect_['error_contains'] as String)) {
          wrong.add('error_contains');
        }
        if (wrong.isNotEmpty) {
          failures.add('${testCase['name']}, step $index: $wrong wrong '
              '(value=${ok ? Wire.encode(value) : ''}, output=${jsonEncode(printed.toString())}, error=$kind: $message)');
        }
        // A builtin's call step again, through its generated method
        // (methods.g.dart).
        final method = methodCases[step['call']];
        final args = step.containsKey('call')
            ? Wire.decode(step['args']) as List<Object?>
            : const <Object?>[];
        if (method != null &&
            args.length >= method.$1 &&
            (method.$2 < 0 || args.length <= method.$2)) {
          steps++;
          final viaMethod = <String>[];
          try {
            final got = method.$3(session, args);
            if (expect_['ok'] != true) viaMethod.add('ok');
            if (expect_.containsKey('value') &&
                !same(jsonDecode(Wire.encode(got)), expect_['value'])) {
              viaMethod.add('value');
            }
          } on BioLangException catch (e) {
            if (expect_['ok'] == true) viaMethod.add('ok');
            if (expect_.containsKey('error_kind') &&
                e.kind != expect_['error_kind']) {
              viaMethod.add('error_kind');
            }
            if (expect_.containsKey('error_contains') &&
                !e.message.contains(expect_['error_contains'] as String)) {
              viaMethod.add('error_contains');
            }
          }
          if (viaMethod.isNotEmpty) {
            failures.add('${testCase['name']}, step $index, through the '
                'method: $viaMethod wrong');
          }
        }
      }
      session.close();
    }
    expect(failures, isEmpty, reason: failures.join('\n'));
    expect(steps, greaterThan(20));
  });
}
