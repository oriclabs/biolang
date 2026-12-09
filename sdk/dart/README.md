# biolang for Dart and Flutter

The BioLang engine in Dart, through its C interface (`crates/bl-ffi`): run
BioLang code, and call its builtins with Dart values.

```dart
import 'package:biolang/biolang.dart';

final bioLang = BioLang.open('path/to/biolang.dll');
final session = bioLang.session();

session.call('gc_content', [const Dna('ATGCGC')]);       // 0.666...
session['counts'] = Table(['gene', 'count'], [['TP53', 120], ['MYC', 45]]);
final top = session.eval('counts |> filter(|r| r.count > 100)') as Table;

final result = await session.evalAsync(longScript);     // off the UI isolate
session.interrupt();                                    // stops it, from here
session.close();
```

## Values

| BioLang | Dart |
|---|---|
| nil, Bool, Int, Float, Str | `null`, `bool`, `int`, `double`, `String` |
| List, Record | `List`, `Map<String, Object?>` |
| Set, Tuple | `Set`, `BlTuple` |
| Map | `Map` (sent back, it becomes a Record) |
| DNA, RNA, Protein | `Dna`, `Rna`, `Protein` |
| Table, Matrix | `Table`, `Matrix` (row by row, names kept) |
| anything else | `Opaque` (its type and text; it cannot be sent back) |

`6.0` stays a Float and `6` an Int. NaN and the infinities cross intact.
Sequences are checked as BioLang's `dna()` checks them.

## Behaviour

- **Errors** throw `BioLangException` with `kind` and the `output` printed
  before the error.
- **Printing** goes to `onOutput` (by default stdout) when each call
  returns. Dart receives a callback from another thread only after the
  callback has returned, and by then the text it points to is freed, so
  the package does not stream printing as it happens.
- **Isolates:** a session is a number, so `evalAsync` runs a call on a
  background isolate and `interrupt()` stops it from this one. Each session
  runs on an engine thread with a large stack; a deep recursion is an
  error, not a crash of the app.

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

The package is pure Dart over `dart:ffi`, so a Flutter app can use it
today with a library it ships itself. Building that library per platform
(an `.so` per Android ABI, a static library in an XCFramework for iOS) and
bundling it through Dart's native-assets build hooks is still to do; so is
the slim mobile build without the desktop-only parts of the runtime.
