// Builds the BioLang C interface (crates/bl-ffi) for the platform Dart or
// Flutter is building for, and bundles it with the program or app.
//
// It runs cargo in the BioLang source tree this package sits in, so it
// needs Rust and the target's standard library
// (`rustup target add aarch64-linux-android`, and so on). For Android it
// uses the NDK compilers Flutter hands it; for iOS and macOS, Xcode's.
//
// The release profile is the default. An app can ask for the much faster
// to build debug profile in its pubspec.yaml:
//
//   hooks:
//     user_defines:
//       biolang:
//         profile: dev
//
// `jobs: 2` limits how many compilers cargo runs at once. The hook takes
// the library from where cargo reports writing it, so a target directory
// set by CARGO_TARGET_DIR or a .cargo/config.toml is followed.
//
// Or bundle a library built elsewhere, one per target the build is for
// ({target} is the Rust target triple, {abi} the Android ABI):
//
//   hooks:
//     user_defines:
//       biolang:
//         prebuilt: libs/{target}/libbiolang.so
//         # or, for Android: biolang-c-android/jniLibs/{abi}/libbiolang.so
//
// A path without a placeholder is one library, used for whatever target
// is built; the hook refuses it for a target of another architecture (a
// multi-ABI `flutter build apk` asks for three).
//
// Outside the source tree (installed from pub.dev), and with no `prebuilt`,
// it fetches the library its release lists in hook/prebuilt.json and checks
// its SHA-256 before bundling it (lib/src/hook/prebuilt.dart), so no Rust is needed.
// That covers iOS too: a dynamic library per target (device, and the arm64
// and x86_64 simulators), which Flutter wraps in a framework, as Dart native
// assets cannot link a static library yet. `from_source` picks the other
// way explicitly: `from_source: false` in a checkout uses the release's
// library rather than cargo, and `from_source: true` insists on cargo (which
// needs the package inside a checkout):
//
//   hooks:
//     user_defines:
//       biolang:
//         from_source: false

import 'dart:io';

import 'package:code_assets/code_assets.dart';
import 'package:hooks/hooks.dart';

import 'package:biolang/src/hook/locate.dart';
import 'package:biolang/src/hook/prebuilt.dart';

void main(List<String> args) async {
  await build(args, (input, output) async {
    if (!input.config.buildCodeAssets) return;
    final code = input.config.code;
    final target = _rustTarget(code);
    final fileName = _libraryFileName(code.targetOS);

    final File library;
    final prebuilt = input.userDefines.path('prebuilt');
    final inSourceTree = File.fromUri(
            input.packageRoot.resolve('../../crates/bl-ffi/Cargo.toml'))
        .existsSync();
    final fromSource =
        _flag(input.userDefines['from_source'], 'from_source') ?? inSourceTree;
    if (prebuilt != null) {
      library = _prebuiltFor(File.fromUri(prebuilt).path, target, code);
      output.dependencies.add(library.uri);
    } else if (fromSource && !inSourceTree) {
      throw BuildError(
          message: 'biolang: `from_source: true` builds the engine with '
              'cargo, which needs the package inside a checkout of '
              'https://github.com/oriclabs/biolang (as a path dependency on '
              'its sdk/dart).');
    } else if (!fromSource) {
      // Installed on its own: the library its release lists.
      final manifest =
          File.fromUri(input.packageRoot.resolve('hook/prebuilt.json'));
      output.dependencies.add(manifest.uri);
      final entry = prebuiltFor(manifest, target);
      if (entry == null) {
        throw BuildError(
          message:
              'biolang: this release lists no prebuilt library for $target '
              '(hook/prebuilt.json)${inSourceTree ? '' : ', and the package '
                  'is not inside the BioLang source tree to build one'}. Set '
              'the user define `prebuilt` to a built library, or use the '
              'package from a checkout of https://github.com/oriclabs/biolang.',
        );
      }
      try {
        library = await fetchPrebuilt(
            entry,
            Directory.fromUri(
                input.outputDirectoryShared.resolve('prebuilt/')));
      } on PrebuiltError catch (e) {
        throw BuildError(message: e.message);
      }
    } else {
      final root = input.packageRoot.resolve('../../');
      final profile = input.userDefines['profile'] == 'dev' ? 'dev' : 'release';
      final jobs = input.userDefines['jobs'];
      final built = await _cargoBuild(
          root, target, profile, code, jobs == null ? null : '$jobs');
      // Where cargo said it wrote the library; failing that, where its
      // target directory would have it.
      library = File.fromUri(cargoArtifact(built, fileName) ??
          cargoTargetDirectory(root, Platform.environment).resolve(
              '$target/${profile == 'dev' ? 'debug' : 'release'}/$fileName'));
      if (!library.existsSync()) {
        throw BuildError(
            message: 'biolang: cargo built bl-ffi, but there is no '
                '${library.path}');
      }
      // Rebuild when any engine source changes, the packages compiled into
      // it (packages/) included; cargo itself decides what to recompile.
      for (final directory in ['crates', 'packs', 'packages']) {
        final dir = Directory.fromUri(root.resolve('$directory/'));
        if (dir.existsSync()) _addSources(dir, output);
      }
      output.dependencies.add(root.resolve('Cargo.toml'));
    }

    // A copy in the hook's own output folder, so a later cargo build in the
    // shared target folder cannot change what was bundled.
    final bundled = File.fromUri(input.outputDirectory.resolve(fileName));
    library.copySync(bundled.path);
    output.assets.code.add(CodeAsset(
      package: input.packageName,
      name: 'biolang.dart',
      linkMode: DynamicLoadingBundled(),
      file: bundled.uri,
    ));
  });
}

/// The library the `prebuilt` user define names for [target]: [template]
/// with its placeholders filled in, checked to exist and, when its header
/// says, to be built for the target's architecture.
File _prebuiltFor(String template, String target, CodeConfig code) {
  final String path;
  try {
    path = expandPrebuilt(template,
        target: target,
        abi: code.targetOS == OS.android
            ? androidAbis[code.targetArchitecture.name]
            : null);
  } on ArgumentError catch (e) {
    throw BuildError(message: 'biolang: `prebuilt: $template`: ${e.message}');
  }
  final library = File(path);
  if (!library.existsSync()) {
    throw BuildError(
        message: 'biolang: no prebuilt library for $target at $path');
  }
  final built = fileArchitectures(library);
  final wanted = code.targetArchitecture.name;
  if (built != null && !built.contains(wanted)) {
    throw BuildError(
      message: 'biolang: the prebuilt library $path is for '
          '${built.join(' and ')}, and this build is for $target ($wanted). '
          '${hasPlaceholder(template) ? '' : 'A build for several targets '
              '(flutter build apk builds arm64-v8a, armeabi-v7a and x86_64) '
              'needs a library for each: put {target} (the Rust target '
              'triple) or {abi} (the Android ABI) in the path, as in '
              'jniLibs/{abi}/libbiolang.so.'}',
    );
  }
  return library;
}

/// A yes/no user define: true, false, or null when it is not set.
bool? _flag(Object? value, String name) => switch (value) {
      null => null,
      bool b => b,
      'true' => true,
      'false' => false,
      _ => throw BuildError(
          message: 'biolang: the user define `$name` is true or false, '
              'not $value'),
    };

const _sourceEndings = ['.rs', 'Cargo.toml', '.bl', '.h', '.c', '.cpp'];

/// Adds the engine's source files under [dir] as dependencies of the build,
/// leaving out build output and hidden folders (a Python venv, say).
void _addSources(Directory dir, BuildOutputBuilder output) {
  for (final entity in dir.listSync(followLinks: false)) {
    final name = entity.uri.pathSegments.lastWhere((s) => s.isNotEmpty);
    if (entity is Directory) {
      if (name == 'target' || name == 'node_modules' || name.startsWith('.')) {
        continue;
      }
      _addSources(entity, output);
    } else if (entity is File && _sourceEndings.any(name.endsWith)) {
      output.dependencies.add(entity.uri);
    }
  }
}

String _libraryFileName(OS os) => switch (os) {
      OS.windows => 'biolang.dll',
      OS.macOS || OS.iOS => 'libbiolang.dylib',
      _ => 'libbiolang.so',
    };

String _rustTarget(CodeConfig code) {
  final os = code.targetOS;
  final arch = code.targetArchitecture;
  final target = switch ((os, arch)) {
    (OS.android, Architecture.arm64) => 'aarch64-linux-android',
    (OS.android, Architecture.arm) => 'armv7-linux-androideabi',
    (OS.android, Architecture.x64) => 'x86_64-linux-android',
    (OS.android, Architecture.ia32) => 'i686-linux-android',
    (OS.iOS, Architecture.arm64) => code.iOS.targetSdk == IOSSdk.iPhoneSimulator
        ? 'aarch64-apple-ios-sim'
        : 'aarch64-apple-ios',
    (OS.iOS, Architecture.x64) => 'x86_64-apple-ios',
    (OS.macOS, Architecture.arm64) => 'aarch64-apple-darwin',
    (OS.macOS, Architecture.x64) => 'x86_64-apple-darwin',
    (OS.linux, Architecture.arm64) => 'aarch64-unknown-linux-gnu',
    (OS.linux, Architecture.x64) => 'x86_64-unknown-linux-gnu',
    (OS.windows, Architecture.arm64) => 'aarch64-pc-windows-msvc',
    (OS.windows, Architecture.x64) => 'x86_64-pc-windows-msvc',
    _ => null,
  };
  if (target == null) {
    throw BuildError(message: 'biolang: no Rust target for $os on $arch');
  }
  return target;
}

/// Runs cargo, and returns its JSON messages (the libraries it wrote).
Future<String> _cargoBuild(Uri root, String target, String profile,
    CodeConfig code, String? jobs) async {
  final environment = <String, String>{};
  final envTarget = target.replaceAll('-', '_');
  final cargoTarget = envTarget.toUpperCase();
  final rustflags = <String>[];

  if (code.targetOS == OS.android) {
    final compiler = code.cCompiler?.compiler;
    if (compiler == null) {
      throw BuildError(
          message: 'biolang: Flutter gave no Android NDK compiler');
    }
    // The NDK's wrapper scripts set the target and API level for clang.
    final bin = File.fromUri(compiler).parent.path;
    final clangTriple = switch (target) {
      'armv7-linux-androideabi' => 'armv7a-linux-androideabi',
      _ => target,
    };
    final api = code.android.targetNdkApi;
    final script = Platform.isWindows ? '.cmd' : '';
    final sep = Platform.pathSeparator;
    final clang = '$bin$sep$clangTriple$api-clang$script';
    environment['CARGO_TARGET_${cargoTarget}_LINKER'] = clang;
    environment['CC_$envTarget'] = clang;
    environment['CXX_$envTarget'] = '$bin$sep$clangTriple$api-clang++$script';
    environment['AR_$envTarget'] =
        '$bin${sep}llvm-ar${Platform.isWindows ? '.exe' : ''}';
    // The engine has some C++ (Annoy). Link its runtime in statically, with
    // libc++abi, which the static runtime does not include: an app does not
    // ship libc++_shared.so for us, and a missing C++ symbol only shows when
    // Android loads the library.
    environment['CXXSTDLIB_$envTarget'] = 'c++_static';
    rustflags.add('-Clink-arg=-lc++abi');
  }
  if (code.targetOS == OS.iOS || code.targetOS == OS.macOS) {
    // Flutter wraps the library in a framework and finds it by rpath.
    rustflags.add('-Clink-arg=-Wl,-install_name,@rpath/libbiolang.dylib');
  }
  if (rustflags.isNotEmpty) {
    environment['CARGO_TARGET_${cargoTarget}_RUSTFLAGS'] = rustflags.join(' ');
  }

  final arguments = [
    'build',
    '-p',
    'bl-ffi',
    '--target',
    target,
    '--profile',
    profile,
    // Diagnostics as usual on stderr; on stdout, what it built, as JSON.
    '--message-format=json-render-diagnostics',
    if (jobs != null) ...['--jobs', jobs],
  ];
  final result = await Process.run('cargo', arguments,
      workingDirectory: root.toFilePath(),
      environment: environment,
      runInShell: Platform.isWindows);
  if (result.exitCode != 0) {
    final stderr = '${result.stderr}';
    final hint = stderr.contains("can't find crate for `core`") ||
            stderr.contains('target may not be installed')
        ? '\nInstall the target with: rustup target add $target'
        : '';
    throw BuildError(
        message: 'biolang: cargo ${arguments.join(' ')} failed$hint\n'
            '${stderr.length > 4000 ? stderr.substring(stderr.length - 4000) : stderr}');
  }
  return '${result.stdout}';
}
