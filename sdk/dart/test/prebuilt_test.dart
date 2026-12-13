// The build hook's download of a prebuilt library (lib/src/hook/prebuilt.dart):
// what it accepts, what it refuses, and that it fetches once. A server in
// this process stands in for the release.

import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';
import 'package:test/test.dart';

import 'package:biolang/src/hook/prebuilt.dart';

void main() {
  late Directory temp;
  late HttpServer server;
  var requests = 0;
  final library = utf8.encode('pretend this is libbiolang.so');
  final digest = sha256.convert(library).toString();

  setUp(() async {
    temp = Directory.systemTemp.createTempSync('biolang-prebuilt-');
    requests = 0;
    server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    server.listen((request) {
      requests++;
      if (request.uri.path == '/v1/libbiolang.so') {
        request.response.add(library);
      } else {
        request.response.statusCode = HttpStatus.notFound;
      }
      request.response.close();
    });
  });

  tearDown(() async {
    await server.close(force: true);
    temp.deleteSync(recursive: true);
  });

  Uri at(String path) => Uri.parse('http://127.0.0.1:${server.port}$path');
  Directory cache() => Directory('${temp.path}/cache');

  test('a library with the recorded SHA-256 is fetched once and reused',
      () async {
    final file = PrebuiltFile(at('/v1/libbiolang.so'), digest);
    final first = await fetchPrebuilt(file, cache());
    expect(first.readAsBytesSync(), library);
    final second = await fetchPrebuilt(file, cache());
    expect(second.path, first.path);
    expect(requests, 1);
  });

  test('a library that does not match its SHA-256 is refused and not kept',
      () async {
    final file = PrebuiltFile(at('/v1/libbiolang.so'), 'ab' * 32);
    await expectLater(
        fetchPrebuilt(file, cache()),
        throwsA(isA<PrebuiltError>()
            .having((e) => e.message, 'message', contains('not the one'))));
    expect(cache().listSync(), isEmpty);
  });

  test('an HTTP error is an error, not a library', () async {
    final file = PrebuiltFile(at('/v1/missing.so'), digest);
    await expectLater(
        fetchPrebuilt(file, cache()),
        throwsA(isA<PrebuiltError>()
            .having((e) => e.message, 'message', contains('HTTP 404'))));
  });

  test('a file: URL is copied and checked the same way', () async {
    final source = File('${temp.path}/libbiolang.so')
      ..writeAsBytesSync(library);
    final got = await fetchPrebuilt(PrebuiltFile(source.uri, digest), cache());
    expect(got.readAsBytesSync(), library);
  });

  test('the manifest gives the URL and SHA-256 for a target, or nothing', () {
    final manifest = File('${temp.path}/prebuilt.json')
      ..writeAsStringSync(jsonEncode({
        'base_url': 'https://example.org/releases/v1.8.0/',
        'files': {
          'aarch64-linux-android': {
            'name': 'libbiolang-aarch64-linux-android.so',
            'sha256': digest.toUpperCase()
          },
        },
      }));
    final entry = prebuiltFor(manifest, 'aarch64-linux-android')!;
    expect(entry.url.toString(),
        'https://example.org/releases/v1.8.0/libbiolang-aarch64-linux-android.so');
    expect(entry.sha256, digest);
    expect(prebuiltFor(manifest, 'x86_64-apple-ios'), isNull);
  });

  test('the shipped manifest parses', () {
    final shipped = File('hook/prebuilt.json');
    expect(
        () => prebuiltFor(shipped, 'aarch64-linux-android'), returnsNormally);
  });
}
