// How the build hook finds the library it bundles (lib/src/hook/locate.dart): the
// `prebuilt` path for each target, the architecture a library's header
// gives, and the library cargo reports writing.

import 'dart:convert';
import 'dart:ffi' show Abi;
import 'dart:io';

import 'package:test/test.dart';

import 'package:biolang/src/hook/locate.dart';
import 'conformance_test.dart' show libraryPath;

void main() {
  group('the prebuilt path', () {
    test('{target} and {abi} name the library for each target', () {
      expect(
          expandPrebuilt('libs/{target}/libbiolang.so',
              target: 'aarch64-linux-android', abi: 'arm64-v8a'),
          'libs/aarch64-linux-android/libbiolang.so');
      expect(
          expandPrebuilt('jniLibs/{abi}/libbiolang.so',
              target: 'armv7-linux-androideabi', abi: androidAbis['arm']),
          'jniLibs/armeabi-v7a/libbiolang.so');
      expect(androidAbis['x64'], 'x86_64');
    });

    test('a path without a placeholder is one library', () {
      const plain = r'C:\libs\biolang.dll';
      expect(hasPlaceholder(plain), isFalse);
      expect(expandPrebuilt(plain, target: 'x86_64-pc-windows-msvc'), plain);
      expect(hasPlaceholder('libs/{target}/x.so'), isTrue);
    });

    test('{abi} outside Android, and unknown placeholders, are refused', () {
      expect(
          () => expandPrebuilt('{abi}/libbiolang.so',
              target: 'x86_64-unknown-linux-gnu'),
          throwsArgumentError);
      expect(
          () => expandPrebuilt('{arch}/libbiolang.so',
              target: 'x86_64-unknown-linux-gnu'),
          throwsArgumentError);
    });
  });

  group('a library header', () {
    List<int> elf(int machine, {bool bigEndian = false}) {
      final h = List<int>.filled(64, 0)
        ..setAll(0, [0x7f, 0x45, 0x4c, 0x46, 2, bigEndian ? 2 : 1]);
      if (bigEndian) {
        h[18] = machine >> 8;
        h[19] = machine & 0xff;
      } else {
        h[18] = machine & 0xff;
        h[19] = machine >> 8;
      }
      return h;
    }

    List<int> pe(int machine) {
      final h = List<int>.filled(0x100, 0)..setAll(0, [0x4d, 0x5a]);
      h[0x3c] = 0x80;
      h.setAll(0x80, [0x50, 0x45, 0, 0, machine & 0xff, machine >> 8]);
      return h;
    }

    List<int> le32(int v) => [v & 0xff, v >> 8 & 0xff, v >> 16 & 0xff, v >> 24];
    List<int> be32(int v) => le32(v).reversed.toList();

    test('ELF', () {
      expect(libraryArchitectures(elf(0xb7)), {'arm64'});
      expect(libraryArchitectures(elf(0x28)), {'arm'});
      expect(libraryArchitectures(elf(0x3e)), {'x64'});
      expect(libraryArchitectures(elf(0x03)), {'ia32'});
      expect(libraryArchitectures(elf(0xb7, bigEndian: true)), {'arm64'});
    });

    test('PE', () {
      expect(libraryArchitectures(pe(0x8664)), {'x64'});
      expect(libraryArchitectures(pe(0xaa64)), {'arm64'});
    });

    test('Mach-O, thin and universal', () {
      expect(libraryArchitectures([...le32(0xfeedfacf), ...le32(0x0100000c)]),
          {'arm64'});
      expect(
          libraryArchitectures([
            ...be32(0xcafebabe),
            ...be32(2),
            ...be32(0x01000007),
            ...List.filled(16, 0),
            ...be32(0x0100000c),
            ...List.filled(16, 0),
          ]),
          {'x64', 'arm64'});
    });

    test('anything else is not judged', () {
      expect(libraryArchitectures(utf8.encode('pretend this is a library')),
          isNull);
      expect(libraryArchitectures(elf(0x1234)), isNull);
      expect(libraryArchitectures(const []), isNull);
    });

    test('the library this checkout built', () {
      final library = File(libraryPath());
      if (!library.existsSync()) {
        markTestSkipped('no library at ${library.path}');
        return;
      }
      final machine = switch (Abi.current()) {
        Abi.windowsArm64 || Abi.linuxArm64 || Abi.macosArm64 => 'arm64',
        _ => 'x64',
      };
      expect(fileArchitectures(library), contains(machine));
    });
  });

  group('the library cargo built', () {
    final sep = Platform.pathSeparator;
    final dir = Platform.isWindows ? r'D:\cargo-out' : '/cargo-out';
    String artifact(String name, List<String> files) => jsonEncode({
          'reason': 'compiler-artifact',
          'target': {
            'name': name,
            'kind': ['cdylib', 'rlib']
          },
          'filenames': files,
        });

    test('is where cargo reported writing it', () {
      final messages = [
        'not json',
        jsonEncode({'reason': 'build-script-executed'}),
        artifact('bl_runtime', ['$dir${sep}deps${sep}libbl_runtime.rlib']),
        artifact('biolang', [
          '$dir${sep}x86_64-pc-windows-msvc${sep}debug${sep}biolang.dll',
          '$dir${sep}x86_64-pc-windows-msvc${sep}debug${sep}biolang.dll.lib',
        ]),
        jsonEncode({'reason': 'build-finished', 'success': true}),
      ].join('\n');
      expect(
          cargoArtifact(messages, 'biolang.dll'),
          File('$dir${sep}x86_64-pc-windows-msvc${sep}debug${sep}biolang.dll')
              .absolute
              .uri);
      expect(cargoArtifact(messages, 'libbiolang.so'), isNull);
      expect(cargoArtifact('', 'biolang.dll'), isNull);
    });

    test('else in CARGO_TARGET_DIR, or the workspace target/', () {
      final root = Directory.systemTemp.uri.resolve('biolang-root/');
      expect(cargoTargetDirectory(root, {}), root.resolve('target/'));
      expect(cargoTargetDirectory(root, {'CARGO_TARGET_DIR': ''}),
          root.resolve('target/'));
      expect(cargoTargetDirectory(root, {'CARGO_TARGET_DIR': 'out/cargo'}),
          root.resolve('out/cargo/'));
      expect(cargoTargetDirectory(root, {'CARGO_TARGET_DIR': dir}),
          Directory(dir).uri);
    });
  });
}
