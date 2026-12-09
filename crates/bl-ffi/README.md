# bl-ffi: the BioLang engine behind a C interface

One small C interface that SDKs in other languages wrap, so that C#, Dart,
Go, Swift and Kotlin programs, and mobile apps written in them, can run
BioLang without each language binding the engine on its own.

```
 C# / .NET     Dart / Flutter     Go      Swift, Kotlin, C       Python (PyO3)   R (extendr)   JavaScript
 P/Invoke      dart:ffi           cgo     directly               native types    native types  WebAssembly
     \             |               |          /                         \             |           |
      \____________|_______________|_________/                           \            |           |
                            |                                              \           |           |
                   bl-ffi (this crate)                                      \          |           |
                 include/biolang.h, ~10 functions                            \         |       bl-wasm
                            |                                                  \       |           |
                            +--------------------------------------------------+------+-----------+
                                                         |
                                        bl-runtime, bl-core, bl-bio, bl-apis
```

Python and R keep their own bindings (PyO3 and extendr), because data frames,
NumPy arrays and R vectors should cross natively rather than as text.
JavaScript already has `bl-wasm` and the npm package.

## The interface

`include/biolang.h` declares it:

| Function | Does |
|---|---|
| `bl_version()` | the engine version, a static string |
| `bl_interface_version()` | this interface's version (1) |
| `bl_session_open()` / `bl_session_close(s)` | a session: variables and functions that persist across calls |
| `bl_eval(s, source)` | run BioLang source |
| `bl_call(s, name, args_json)` | call a builtin or a session's function with wire values |
| `bl_get(s, name)` / `bl_set(s, name, value_json)` | read or define a variable |
| `bl_session_set_output(s, callback, context)` | stream what the session prints |
| `bl_session_interrupt(s)` | stop the running call, from any thread |
| `bl_string_free(text)` | free a string the library returned |

Every call returns JSON:

```json
{"ok": true,  "value": <wire value>, "output": "what it printed"}
{"ok": false, "error": {"kind": "NameError", "message": "..."}, "output": "..."}
```

## The wire format

Values cross as JSON. Plain JSON carries the plain types (`null`, booleans,
strings, arrays, objects as records). An Int is a number without a fraction
(`3`) and a Float one with (`3.0`), so the two stay apart both ways. The rest
are one-key objects tagged with `$`: `{"$dna": "ACGT"}`, `{"$set": [...]}`,
`{"$table": {"columns": [...], "rows": [[...]]}}`,
`{"$matrix": {"nrow", "ncol", "data", "row_names"?, "col_names"?}}`,
`{"$float": "NaN"}`, and so on; `src/wire.rs` has the full table. A value with
no wire form (a stream, a function) comes back as
`{"$opaque": {"type": ..., "text": ...}}` and cannot be sent back. Decoding
is strict: a misspelt tag is an error, not a record.

A host serializer may write a whole double as `6`, which BioLang reads as an
Int; send `6.0` when the type matters.

## Memory safety

The engine is safe Rust; the boundary is where C's rules apply, and it is
built so that a mistake on the host's side is an error rather than undefined
behaviour:

- **A session is a number, not a pointer.** It is looked up in a registry, so
  a closed, stale or invented session gives `SessionError`; it cannot reach
  freed memory, and closing twice is harmless.
- **Values are copied, never shared.** The host never holds a pointer into
  the engine, so nothing it does can corrupt the engine's data.
- **Each session runs on its own thread** (`crates/bl-embed`), with the
  256 MB stack `bl run` gives the interpreter. Calls from several host
  threads take turns, and a deep recursion is an error rather than an
  overflow of the host's 1 MB stack that would end the host's process. The
  host's thread only waits, so another thread can interrupt the call.
- **Panics stop at the boundary.** Every entry point catches them and returns
  them as errors; unwinding into C would be undefined behaviour.
- **Inputs are checked.** A null pointer or text that is not UTF-8 is an
  `ArgumentError`.
- **One rule is the caller's:** free each returned string with
  `bl_string_free`, once. SDKs do this inside, so their users never see a
  pointer; the .NET SDK copies and frees in one place (`Native.Take`).

All of the `unsafe` code is in `src/lib.rs`. `tests/c_interface.rs` calls the
exported functions as C does, including with null pointers, invalid UTF-8,
closed sessions, eight threads sharing one session, a deep recursion on a
1 MB thread, and an interrupt from another thread. Sequences sent in are
checked as `dna()`, `rna()` and `protein()` check them.

The fully safe alternatives each cost something: the engine compiled to
WebAssembly and run inside the host (wazero for Go, Wasmtime for .NET) is
memory-safe by construction but slower and without threads; a `bl`
subprocess speaking JSON shares nothing but starts slowly and is not allowed
on iOS.

## Conformance

`sdk/conformance/cases.json` holds cases every SDK runs through its own
binding: evaluation, each wire type both ways, calls, variables, output, and
the errors. `tests/c_interface.rs` runs them against the C interface, and
each SDK has a runner (the .NET one is `sdk/dotnet/BioLang.Conformance`). An
SDK that passes them speaks the interface; a change to the interface changes
the cases.

## SDKs

| SDK | State | Where |
|---|---|---|
| .NET (C#, F#; .NET MAUI for iOS and Android) | sessions, eval, call, get/set, output, errors, cancellation | `sdk/dotnet` |
| Python (PyO3) | Python values in and out, pandas/polars/Arrow tables, NumPy, Ctrl-C | `crates/bl-py` |
| R (extendr) | R vectors, lists, data frames and matrices in and out, NA as nil, Ctrl-C | `crates/bl-r` |
| Dart / Flutter (`dart:ffi`) | Dart values in and out, background isolates with interrupt, a build hook that bundles the library (Android tested on an emulator; iOS untested) | `sdk/dart` |
| Go (cgo, library loaded at run time) | Go values in and out, `EvalContext`, shared across goroutines | `sdk/go` |

To try the .NET SDK:

```sh
cargo build -p bl-ffi
dotnet run --project sdk/dotnet/BioLang.Conformance -- sdk/conformance/cases.json target/debug/biolang.dll
dotnet run --project sdk/dotnet/samples/Hello -- target/debug/biolang.dll
```

(`libbiolang.so` on Linux, `libbiolang.dylib` on macOS.) CI runs the
.NET runners and the Python, R, Dart and Go tests in the `sdks` job.

The packages a release ships beside `bl` (`packages/` here) are compiled
into the library, so `import "statistics"` works with no folder beside
it. A package of the same name on disk is used first.

## Builds

`.github/workflows/sdk-builds.yml` builds the files each SDK installs
from and tests each one as a user would install it; run it from the
Actions tab, or push a `v*` tag. It keeps them as workflow artifacts and
publishes nothing.

| Artifact | Holds |
|---|---|
| `biolang-c-<platform>` | `lib/` and `include/biolang.h`, for linux-x64 and linux-arm64 (glibc 2.28 and later), macos-x64, macos-arm64, windows-x64 (with `biolang.lib` to link against) |
| `biolang-c-android` | `jniLibs/<abi>/libbiolang.so` for arm64-v8a, armeabi-v7a, x86_64; API 24 and later |
| `biolang-c-ios` | `Biolang.xcframework`: device, and simulator for Apple Silicon and Intel |
| `python-wheel-<platform>` | one abi3 wheel per platform, for Python 3.9 and later |
| `nuget` | `BioLang.<version>.nupkg`, with the library for every desktop platform |
| `r-binary-<platform>` | an R binary package: `.zip` for Windows, `.tgz` for macOS, `.tar.gz` for Linux; built for the R version current at build time |
| `r-source-package` | `biolang_<version>.tar.gz`, which installs offline wherever Rust is |

## Still to do for mobile

- **A slim build.** The default build carries the desktop runtime: SQLite,
  Parquet, PDF, FTP and native HTTP clients, about 31 MB per Android ABI
  once stripped. A mobile feature set leaves them out.
- **The host does the network.** A request callback, as the browser build
  has, so the library needs no TLS stack and the app's own networking and
  permissions apply.
- **iOS on a device.** The Dart package's build hook builds a dylib per
  architecture, which Flutter wraps in a framework; it has not yet run on
  an iPhone or the simulator. Android (one `.so` per ABI) runs on an
  emulator.
- **Files** are reached through the app's own storage.
- **Larger data** (big tables, matrices) as Arrow buffers rather than JSON,
  where the host has an Arrow library.
