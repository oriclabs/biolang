// Where build.dart finds the library it bundles: the `prebuilt` user define
// for the target being built, the architecture a library file was built
// for, and the library cargo wrote. Kept apart from build.dart, so the
// tests can reach it without running a hook.

import 'dart:convert';
import 'dart:io';

/// Android's name for each architecture's ABI: the folder a library sits
/// in under jniLibs/ (and lib/ in an APK).
const androidAbis = {
  'arm64': 'arm64-v8a',
  'arm': 'armeabi-v7a',
  'x64': 'x86_64',
  'ia32': 'x86',
};

/// The `prebuilt` path for one target: [template] with `{target}` replaced
/// by the Rust target triple, and `{abi}` by the Android ABI ([abi]; null
/// when not building for Android). Throws an [ArgumentError] for `{abi}`
/// outside Android and for any other `{...}`.
String expandPrebuilt(String template, {required String target, String? abi}) {
  return template.replaceAllMapped(RegExp(r'\{([^{}]*)\}'), (match) {
    switch (match[1]) {
      case 'target':
        return target;
      case 'abi':
        if (abi == null) {
          throw ArgumentError('{abi} is an Android ABI, and this build is for '
              '$target; use {target}');
        }
        return abi;
      default:
        throw ArgumentError('${match[0]} is not a placeholder: use {target} '
            '(the Rust target triple) or {abi} (the Android ABI)');
    }
  });
}

/// Whether [template] has a placeholder, so names a library per target.
bool hasPlaceholder(String template) =>
    RegExp(r'\{[^{}]*\}').hasMatch(template);

/// The architectures (as `Architecture.name`: x64, arm64, arm, ia32,
/// riscv64) a library was built for, read from the start of the file: an
/// ELF, PE or Mach-O header, a universal Mach-O giving each of its slices.
/// Null when the header is none of these, or for an architecture not
/// listed here.
Set<String>? libraryArchitectures(List<int> header) {
  int u16le(int at) => header[at] | header[at + 1] << 8;
  int u32le(int at) => u16le(at) | u16le(at + 2) << 16;
  int u32be(int at) =>
      header[at] << 24 |
      header[at + 1] << 16 |
      header[at + 2] << 8 |
      header[at + 3];
  bool has(int length) => header.length >= length;

  // ELF: e_machine at 18, in the byte order byte 5 gives.
  if (has(20) &&
      header[0] == 0x7f &&
      header[1] == 0x45 &&
      header[2] == 0x4c &&
      header[3] == 0x46) {
    final machine = header[5] == 2 ? header[18] << 8 | header[19] : u16le(18);
    final name = switch (machine) {
      0x3e => 'x64',
      0xb7 => 'arm64',
      0x28 => 'arm',
      0x03 => 'ia32',
      0xf3 => 'riscv64',
      _ => null,
    };
    return name == null ? null : {name};
  }
  // PE: "MZ", the PE header's offset at 0x3c, its Machine after "PE\0\0".
  if (has(0x40) && header[0] == 0x4d && header[1] == 0x5a) {
    final pe = u32le(0x3c);
    if (!has(pe + 6) ||
        header[pe] != 0x50 ||
        header[pe + 1] != 0x45 ||
        header[pe + 2] != 0 ||
        header[pe + 3] != 0) {
      return null;
    }
    final name = switch (u16le(pe + 4)) {
      0x8664 => 'x64',
      0xaa64 => 'arm64',
      0x01c4 => 'arm',
      0x014c => 'ia32',
      _ => null,
    };
    return name == null ? null : {name};
  }
  String? machO(int cpu) => switch (cpu) {
        0x01000007 => 'x64',
        0x0100000c => 'arm64',
        0x0000000c => 'arm',
        0x00000007 => 'ia32',
        _ => null,
      };
  // Mach-O, 64-bit and 32-bit, little-endian: cputype at 4.
  if (has(8) && (u32le(0) == 0xfeedfacf || u32le(0) == 0xfeedface)) {
    final name = machO(u32le(4));
    return name == null ? null : {name};
  }
  // Universal Mach-O: big-endian, a count, then 20 bytes per slice.
  if (has(8) && u32be(0) == 0xcafebabe) {
    final count = u32be(4);
    final names = <String>{};
    for (var i = 0; i < count; i++) {
      final at = 8 + i * 20;
      if (!has(at + 4)) return null;
      final name = machO(u32be(at));
      if (name == null) return null;
      names.add(name);
    }
    return names.isEmpty ? null : names;
  }
  return null;
}

/// The architectures [library] was built for ([libraryArchitectures]).
Set<String>? fileArchitectures(File library) {
  final file = library.openSync();
  try {
    return libraryArchitectures(file.readSync(4096));
  } finally {
    file.closeSync();
  }
}

/// The library named [fileName] that a `cargo build
/// --message-format=json-render-diagnostics` reported writing, from its
/// standard output; null when it reported none. This is where cargo put
/// it, whatever its target directory: CARGO_TARGET_DIR, `build.target-dir`
/// in a .cargo/config.toml, or the workspace's target/.
Uri? cargoArtifact(String messages, String fileName) {
  Uri? found;
  for (final line in const LineSplitter().convert(messages)) {
    if (!line.startsWith('{')) continue;
    final Object? message;
    try {
      message = jsonDecode(line);
    } on FormatException {
      continue;
    }
    if (message is! Map || message['reason'] != 'compiler-artifact') continue;
    final filenames = message['filenames'];
    if (filenames is! List) continue;
    for (final path in filenames.whereType<String>()) {
      final name = path.split(RegExp(r'[/\\]')).last;
      if (name == fileName) found = File(path).absolute.uri;
    }
  }
  return found;
}

/// Cargo's target directory for the workspace at [root] going by the
/// environment alone: CARGO_TARGET_DIR (absolute, or relative to [root],
/// where the hook runs cargo), else `target/` in [root]. For when cargo's
/// own report names no library.
Uri cargoTargetDirectory(Uri root, Map<String, String> environment) {
  final given = environment['CARGO_TARGET_DIR'];
  if (given == null || given.isEmpty) return root.resolve('target/');
  final directory = Directory(given);
  return directory.isAbsolute
      ? directory.uri
      : root.resolveUri(Uri.directory(given, windows: Platform.isWindows));
}
