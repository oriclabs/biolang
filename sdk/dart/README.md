# biolang for Dart and Flutter

Bioinformatics functions for Dart and Flutter, from the BioLang engine:
sequences, file formats, intervals, statistics and more, called as methods
with Dart values.

```dart
import 'package:biolang/biolang.dart';

void main() {
  final session = BioLang.open().session();

  const seq = Dna('ATGCGA');
  print(session.gcContent(seq)); // 0.5
  print(session.translate(seq).seq); // MR

  // Which genes changed? Two controls, two treated.
  final cpm = BlTable(
    ['gene', 'ctrl_1', 'ctrl_2', 'drug_1', 'drug_2'],
    [
      ['TP53', 120, 131, 262, 251],
      ['MYC', 45, 48, 46, 43],
      ['EGFR', 300, 291, 305, 298],
    ],
  );
  final result = session.diffExpr(cpm, [0, 0, 1, 1]);
  print(result.columns); // [gene, log2fc, pvalue, padj, mean_a, mean_b]
  print(result.rows.first);

  session.close();
}
```

## Builtins as methods

Every builtin is a method of `Session`, documented with the builtin's
help: `session.gcContent(seq)` is `gc_content(seq)`. A method returns the
value as Dart values (below) and throws a `BioLangException` when the call
fails. The methods come from the `SessionBuiltins` extension, which
`package:biolang/biolang.dart` exports.

- **Names** are the builtin's in lowerCamelCase: `gc_content` is
  `gcContent`, `read_fasta` is `readFasta`. A name `Session` or `Object`
  already has, a reserved word, or a `dart:core` type a method returns
  gets `Builtin` added: `assert` is `assertBuiltin`, `set` is
  `setBuiltin`, `to_string` is `toStringBuiltin`, `int` is `intBuiltin`.
- **Arguments** are `Object?`, taking what `call` takes. Required
  parameters come first; optional ones are optional positional, where
  `null` means not given, and a record of options such as `{ambiguous}?` is
  a parameter named `options`:
  `session.gcContent(const Dna('GCNN'), {'ambiguous': 'count'})`. A builtin
  taking any number of values takes the rest as a list:
  `session.max(3, [7, 5])`, `session.println(['hello', 1])`.
- **Return types** are Dart types where the builtin has one known return
  type: `gcContent` returns a `double`, `len` an `int`, `upper` a
  `String`, `transcribe` an `Rna`, `toTable` a `BlTable`; a List is
  `List<Object?>` and a Record `Map<String, Object?>`. The type comes from
  the builtin's metadata, used only where it and the signature agree on one
  type, so a builtin that returns different types for different arguments
  (`head` of a list or a table), or one whose type is not written down yet,
  returns `Object?`. A value of another type throws a `BioLangException` of
  kind `ReturnTypeError` naming the builtin and both types (`col_max
  returned Nil, not Float` for an empty column), never a silent
  conversion; the one exception is an Int where a Float is promised (the
  sum of Ints), widened to a `double`. Use `call` for a builtin whose
  result may be nil.

The methods are generated from the builtins the library has
(`scripts/generate-sdk-methods.mjs`); each one calls its builtin by name.
`call` does the same for any builtin, or a function the session defined, by
name (pass `null` in its list to give a builtin an explicit nil), and `eval`
runs BioLang source.

## Running BioLang code

You don't need this to use the methods. `eval` runs BioLang source in the
session, and `evalAsync` does it off the UI isolate:

```dart
session['counts'] = BlTable(['gene', 'count'], [['TP53', 120], ['MYC', 45]]);
final top = session.eval('counts |> filter(|r| r.count > 100)') as BlTable;

final total = await session.evalAsync('sum([1, 2, 3])');
session.interrupt(); // stops a running call, from here
```

## Installing

```sh
dart pub add biolang        # or: flutter pub add biolang
```

On Windows, Linux, macOS, Android and iOS the build hook downloads the
engine library from the matching [GitHub release](https://github.com/oriclabs/biolang/releases/latest) and checks its
SHA-256, so no Rust is needed. You can also bundle a library you downloaded
yourself:

```yaml
hooks:
  user_defines:
    biolang:
      prebuilt: biolang-c-windows-x64/lib/biolang.dll   # relative to this pubspec.yaml
```

A path like that is one library, so it serves one platform, and the hook
refuses it for a build of another architecture. For a build of several
targets (`flutter build apk` builds arm64-v8a, armeabi-v7a and x86_64), put
a placeholder in the path, which the hook fills in for each target:

| Placeholder | Becomes | Example |
|---|---|---|
| `{target}` | the Rust target triple | `aarch64-linux-android`, `x86_64-pc-windows-msvc`, `aarch64-apple-ios-sim` |
| `{abi}` | the Android ABI (Android only) | `arm64-v8a`, `armeabi-v7a`, `x86_64` |

```yaml
      prebuilt: biolang-c-android/jniLibs/{abi}/libbiolang.so   # the release's Android archive
      prebuilt: libs/libbiolang-{target}.so                     # the release's per-target files
      prebuilt: ../target/{target}/release/libbiolang.so       # your own cargo builds
```

Before bundling a library, the hook reads its header (ELF, PE or Mach-O)
and stops the build if the library is for another architecture than the
target's.

## Values

| BioLang | Dart |
|---|---|
| nil, Bool, Int, Float, Str | `null`, `bool`, `int`, `double`, `String` |
| List, Record | `List`, `Map<String, Object?>` |
| Set, Tuple | `Set`, `BlTuple` |
| Map | `Map` (sent back, it becomes a Record) |
| DNA, RNA, Protein | `Dna`, `Rna`, `Protein` |
| Table, Matrix | `BlTable` (not `Table`, which is a Flutter widget), `Matrix` (row by row, names kept) |
| anything else (Variant, Interval, Stream...) | `Opaque` (type, text, fields, and a handle: passed back to the same session, it is the value itself; `session.release(o)` frees it early) |

`6.0` stays a Float and `6` an Int. NaN and the infinities cross intact.
Sequences are checked as BioLang's `dna()` checks them.

## Behaviour

- **Errors** throw `BioLangException` with `kind` and the `output` printed
  before the error.
- **Printing** goes to `onOutput` (by default stdout) when each call
  returns. Dart receives a callback from another thread only after the
  callback has returned, and by then the text it points to is freed, so
  the package does not stream printing as it happens.
- **Memory:** work that does not fit is a `BioLangException` of kind
  `MemoryError`, and the app goes on. Go through a large file as a stream
  (`bl.fastq(path)`), and bring back only what you need of it. The session
  keeps each variant of a VCF and the interval of each SAM or BAM read until it
  is released, so after each batch call `bl.releaseAll(batch)`.
- **Isolates:** a session is a number, so `evalAsync` runs a call on a
  background isolate and `interrupt()` stops it from this one. Each session
  runs on an engine thread with a large stack; a deep recursion is an
  error, not a crash of the app.

## The library

`BioLang.open()` opens the library the package's build hook
(`hook/build.dart`) bundled with the program or app;
`BioLang.open(path)` opens one at a path instead. The hook gets the library
for whatever Dart or Flutter is building (Windows, Linux, macOS, Android
arm64, armv7 and x86_64, and iOS) in the first of these ways that applies:

1. **`prebuilt` is set** (below): it bundles that file.
2. **The package is inside the BioLang source tree** (a checkout of this
   repository): it runs cargo. That needs Rust and the target's standard
   library, for example
   `rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android`.
   It bundles the library from where cargo reports writing it, so a target
   directory moved with `CARGO_TARGET_DIR` or `.cargo/config.toml` is
   followed. (Dart and Flutter run build hooks with only a few environment
   variables, such as `PATH` and `HOME`, so a `.cargo/config.toml` is the
   dependable way to move it for a hook's build.)
3. **Otherwise** (installed on its own, as from pub.dev): it downloads the
   library its release lists in `hook/prebuilt.json`, checks it against the
   SHA-256 recorded there, refusing any other file, and keeps it so the
   download happens once. No Rust needed. Each release attaches these
   libraries for Windows x64, Linux x64 and arm64, macOS Intel and Apple
   silicon, Android arm64, armv7 and x86_64, and iOS (device arm64,
   simulator arm64 and x86_64); `node scripts/write-dart-prebuilt.mjs`
   writes the list from the release before the package is published, and
   fails if a library is missing; run it with `--check` right before
   `dart pub publish`. In a checkout the list is empty.

`from_source` overrides the choice between 2 and 3: `from_source: false`
makes a checkout use the release's library (with the list written), and
`from_source: true` insists on cargo.

**iOS** gets a dynamic library (`libbiolang-<target>.dylib`), which Flutter
wraps in a framework inside the app, as it does any native asset; the App
Store accepts that. A static library would be the usual shape on iOS, but
Dart's native assets cannot link one yet (`StaticLinking` in
`package:code_assets` is "not yet supported in the Dart and Flutter SDK").
The release also has `BioLang.xcframework.zip`, the static form, for
Xcode, Swift Package Manager, .NET and React Native apps.

An app's `pubspec.yaml` can set:

```yaml
hooks:
  user_defines:
    biolang:
      profile: dev          # debug build of the engine: much faster to compile
      jobs: 2               # how many compilers cargo runs at once
      prebuilt: libs/{target}/libbiolang.so   # bundle libraries built elsewhere instead
      from_source: false        # in a checkout: the release's library, not cargo
```

The release library is large: about 31 MB per Android ABI once stripped
(13 MB compressed in an APK or app bundle download), because it is the
whole runtime, files and databases and network clients included.

## Testing

```sh
cargo build -p bl-ffi
cd sdk/dart
dart pub get
dart test                      # BIOLANG_LIBRARY=... to test another build
dart run example/hello.dart ../../target/debug/biolang.dll
```

`test/conformance_test.dart` runs the cases every BioLang SDK runs
(`sdk/conformance/cases.json`).

## Flutter

In the BioLang repository (it is not part of the published package),
`sdk/dart/flutter_example` is a small app (BioLang code in, Run and Stop)
with an integration test that runs on a device or emulator:

```sh
cd sdk/dart/flutter_example
flutter test integration_test -d <device>
```

It checks that the bundled library loads and runs, that values cross,
that a deep recursion is an error rather than a crash, that a run on a
background isolate stops when interrupted, and that the app's buttons
work. It passes on an Android emulator (x86_64, API 34); the arm64 and
armv7 libraries build and link with nothing missing. On iOS, CI runs it on
the simulator two ways: with the hook building the engine (ci.yml,
flutter-ios) and with the downloaded library and no Rust (sdk-builds.yml,
flutter-ios-prebuilt).

## Versions and where it runs

The package's version is the engine's. It runs on Android API 24 or later
(arm64-v8a, armeabi-v7a, x86_64), iOS 13 or later (device arm64, simulator arm64
and x86_64), Windows, Linux and macOS. `BioLang.open()` fails if the library speaks
a different interface version.

**Only run scripts you trust.** A BioLang script can read and write files and use the network, as `bl run` can, and there is not yet a way to switch that off for one session. More in [the C interface's notes](https://github.com/oriclabs/biolang/blob/main/crates/bl-ffi/README.md#versions).
