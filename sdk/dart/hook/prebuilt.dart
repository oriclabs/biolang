// Fetches a prebuilt BioLang library for one platform, as listed in
// hook/prebuilt.json, and checks it against the SHA-256 recorded there
// before anything uses it. Used by build.dart when the package is not
// inside the BioLang source tree, which is how it arrives from pub.dev.
//
// prebuilt.json:
//
//   {
//     "base_url": "https://github.com/oriclabs/biolang/releases/download/v1.9.0/",
//     "files": {
//       "aarch64-linux-android": {"name": "libbiolang-aarch64-linux-android.so", "sha256": "..."},
//       ...
//     }
//   }
//
// Keys are Rust target triples, the same ones build.dart builds for.
// `base_url` may be https:, http: or file: (file: is for tests and mirrors
// on disk).

import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';

/// One platform's entry in prebuilt.json.
class PrebuiltFile {
  PrebuiltFile(this.url, this.sha256);

  final Uri url;
  final String sha256;
}

/// The entry for [target] in the manifest at [manifest], or null when the
/// manifest lists no library for it.
PrebuiltFile? prebuiltFor(File manifest, String target) {
  final json = jsonDecode(manifest.readAsStringSync()) as Map<String, dynamic>;
  final files = (json['files'] as Map<String, dynamic>?) ?? const {};
  final entry = files[target] as Map<String, dynamic>?;
  if (entry == null) return null;
  final base = Uri.parse(json['base_url'] as String);
  return PrebuiltFile(
    base.resolve(entry['name'] as String),
    (entry['sha256'] as String).toLowerCase(),
  );
}

/// Why a prebuilt library could not be used.
class PrebuiltError implements Exception {
  PrebuiltError(this.message);

  final String message;

  @override
  String toString() => message;
}

/// The library for [file], in [cacheDirectory]: fetched once, and checked
/// against its SHA-256 every time, so a damaged or swapped file is refused
/// rather than bundled into an app.
Future<File> fetchPrebuilt(PrebuiltFile file, Directory cacheDirectory) async {
  final name = file.url.pathSegments.lastWhere((s) => s.isNotEmpty);
  final cached =
      File.fromUri(cacheDirectory.uri.resolve('${file.sha256}-$name'));
  if (cached.existsSync() && _sha256(cached) == file.sha256) return cached;

  cacheDirectory.createSync(recursive: true);
  // Its own name per process: two builds may fetch the same library at once.
  final partial = File('${cached.path}.$pid.part');
  if (partial.existsSync()) partial.deleteSync();
  if (file.url.scheme == 'file') {
    final source = File.fromUri(file.url);
    if (!source.existsSync()) {
      throw PrebuiltError('biolang: no prebuilt library at ${source.path}');
    }
    source.copySync(partial.path);
  } else if (file.url.scheme == 'https' || file.url.scheme == 'http') {
    await _download(file.url, partial);
  } else {
    throw PrebuiltError(
        'biolang: cannot fetch ${file.url}: unsupported scheme');
  }

  final got = _sha256(partial);
  if (got != file.sha256) {
    partial.deleteSync();
    throw PrebuiltError('biolang: the library at ${file.url} is not the one '
        'this package was released with (SHA-256 $got, expected ${file.sha256}); '
        'it was not used');
  }
  if (cached.existsSync()) {
    // Another build finished first, or the copy was damaged.
    if (_sha256(cached) == file.sha256) {
      partial.deleteSync();
      return cached;
    }
    cached.deleteSync();
  }
  return partial.renameSync(cached.path);
}

Future<void> _download(Uri url, File to) async {
  final client = HttpClient()..connectionTimeout = const Duration(seconds: 30);
  try {
    final request = await client.getUrl(url);
    final response = await request.close();
    if (response.statusCode != HttpStatus.ok) {
      await response.drain<void>();
      throw PrebuiltError(
          'biolang: downloading $url failed: HTTP ${response.statusCode}');
    }
    final sink = to.openWrite();
    try {
      await response.pipe(sink);
    } finally {
      await sink.close();
    }
  } on SocketException catch (e) {
    throw PrebuiltError('biolang: downloading $url failed: ${e.message}');
  } finally {
    client.close();
  }
}

String _sha256(File file) => sha256.convert(file.readAsBytesSync()).toString();
