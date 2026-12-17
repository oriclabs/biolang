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
NumPy arrays and R vectors should cross natively rather than as text. Rust
needs no C at all: the `biolang` crate (`sdk/rust`) calls `bl-embed` (published as `biolang-embed`), which
this crate is built on, in-process.
JavaScript already has `bl-wasm` and the npm package.

## Downloading

From 1.9.0, each release carries the library and
header for every platform (the [latest release](https://github.com/oriclabs/biolang/releases/latest)):

| File | Holds |
|---|---|
| `biolang-c-<platform>.tar.gz` (`.zip` for Windows) | `include/biolang.h` and `lib/`, for linux-x64, linux-arm64, macos-x64, macos-arm64 and windows-x64 |
| `biolang-c-android.tar.gz` | `jniLibs/<abi>/libbiolang.so` for arm64-v8a, armeabi-v7a and x86_64 |
| `biolang-c-ios.tar.gz` | `BioLang.xcframework` (static, for devices and the simulator) |

Building a C program against it on Linux or macOS:

```sh
cc app.c -Ibiolang-c-linux-x64/include -Lbiolang-c-linux-x64/lib -lbiolang \
   -Wl,-rpath,"$PWD/biolang-c-linux-x64/lib" -o app
```

On Windows with MSVC, compile with `/I biolang-c-windows-x64/include`, link
`biolang-c-windows-x64/lib/biolang.lib`, and keep `biolang.dll` next to the
program. For Android, copy `jniLibs` into `app/src/main/`; for iOS, add
`BioLang.xcframework` to the target and link `libc++`. macOS will not load
a library that a browser downloaded until you clear its quarantine flag
(`xattr -dr com.apple.quarantine biolang-c-macos-arm64`). The release's `sdk-checksums.sha256` lists each file's SHA-256.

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
| `bl_handle_release(s, handle)` | forget a value the session sent out by handle |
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
`{"$float": "NaN"}`, and so on; `src/wire.rs` has the full table. Decoding
is strict: a misspelt tag is an error, not a record.

A value with no wire form (a Variant, an Interval, a Stream, a function)
comes back as a handle: the session keeps the value, and the JSON names it
with what it is for showing:

```json
{"$handle": 1, "type": "Variant", "text": "...", "fields": {"chrom": "chr1", "pos": 100, ...}}
```

`fields` is there when the value has fields. Send `{"$handle": 1}` back (the
other keys may come along) in a call or a set, and BioLang gets the value
itself: `bl_call(s, "is_snp", "[{\"$handle\": 1}]")`. Handles are numbered
from 1 in each session and last until `bl_handle_release` or the session
closes; a released or unknown handle is an `ArgumentError`.

Both directions stream: the library reads JSON text straight into BioLang
values and writes it straight from them, without a JSON tree in between.
Peak memory of the whole C program (biolang-samples' stress driver, release
build, Windows), before this and after:

| step | JSON | before | after |
|---|---|---|---|
| set a 1M-row, 5-column table | 42 MB | 1182 MB | 363 MB |
| get that table back | 42 MB | 1197 MB | 588 MB |
| set a list of 10M floats | 98 MB | 1635 MB | 675 MB |
| get it back | 98 MB | 1918 MB | 1078 MB |
| set 100M bases of DNA | 100 MB | 531 MB | 442 MB |

What is left is mostly the values themselves (a BioLang value takes up to 56
bytes, a JSON float about 10) and, for the gets, building the data in
BioLang first.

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
| .NET (C#, F#) on Windows, Linux and macOS; the package has no Android or iOS libraries yet, so not .NET MAUI on phones | sessions, eval, call, get/set, output, errors, cancellation | `sdk/dotnet` |
| Python (PyO3) | Python values in and out, pandas/polars/Arrow tables, NumPy, Ctrl-C | `crates/bl-py` |
| R (extendr) | R vectors, lists, data frames and matrices in and out, NA as nil, Ctrl-C | `crates/bl-r` |
| Dart / Flutter (`dart:ffi`) | Dart values in and out, background isolates with interrupt, a build hook that bundles the library (tested on an Android emulator and the iOS simulator, not on devices) | `sdk/dart` |
| Go (cgo, library loaded at run time) | Go values in and out, `EvalContext`, shared across goroutines | `sdk/go` |
| Rust (`bl-embed` in-process, not this interface) | Rust values in and out, a typed method per builtin, `eval_timeout`, shared across threads | `sdk/rust` |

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
Actions tab, or push a `v*` tag. It keeps them as workflow artifacts, and
on a `v*` tag also attaches them to that tag's GitHub release (the C
libraries packed into one archive each, as above). It uploads nothing to a
registry.

| Artifact | Holds |
|---|---|
| `biolang-c-<platform>` | `lib/` and `include/biolang.h`, for linux-x64 and linux-arm64 (glibc 2.28 and later), macos-x64, macos-arm64, windows-x64 (with `biolang.lib` to link against) |
| `biolang-c-android` | `jniLibs/<abi>/libbiolang.so` for arm64-v8a, armeabi-v7a, x86_64; API 24 and later |
| `biolang-c-ios` | `BioLang.xcframework` of static libraries (the App Store refuses a bare dylib): device, and simulator for Apple Silicon and Intel; link with `-lc++` |
| `python-wheel-<platform>` | one abi3 wheel per platform, for Python 3.9 and later |
| `nuget` | `BioLang.<version>.nupkg`, with the library for every desktop platform, Android and iOS |
| `r-binary-<platform>` | an R binary package: `.zip` for Windows, `.tgz` for macOS, `.tar.gz` for Linux; built for the R version current at build time |
| `r-source-package` | `biolang_<version>.tar.gz`, which installs offline wherever Rust is |

## Versions

Every SDK carries the engine's version: `biolang` 1.9.1 on PyPI, NuGet,
R-universe or pub.dev holds engine 1.9.1, and the Go module's tag is `sdk/go/v1.9.1`.

`bl_interface_version()` is a separate number, 1 today. It goes up only when
a C function or the wire format changes in a way an older SDK would misread.
Adding a function does not change it. Every SDK that loads the library checks it before the first call
(Go and Dart when the library is opened, .NET when a `Session` is created) and
fails with a clear message if it differs, rather than misreading results.
Python and R compile the engine in, so their versions cannot disagree.

A minor engine release (1.9) may add builtins and fix wrong results; a
script that worked keeps working unless it relied on a result that was wrong.
A major release (2.0) may change behaviour, and says how in the changelog.

## Where it runs

| | |
|---|---|
| Linux | x86_64 and arm64, glibc 2.28 or later (built in manylinux_2_28: RHEL 8, Debian 10, Ubuntu 18.10 and later) |
| macOS | 10.12 or later on Intel, 11 or later on Apple Silicon |
| Windows | x86_64 |
| Android | API 24 (7.0) or later; arm64-v8a, armeabi-v7a, x86_64 |
| iOS | built for devices and the simulator; run **only on the simulator** so far |
| Python | 3.9 or later, one abi3 wheel per platform |
| .NET | 8 or later |
| R | a binary package is for the R minor version it was built with (4.6 today); the source package needs Rust, and has been tested on R 4.3 and 4.5 |

macOS, Linux on arm64, Android and iOS are built and tested in CI only.

## Only run scripts you trust

An embedded engine can do what `bl run` can: read and write files the
program can reach, and use the network (the bio APIs, `download`, FTP and
HTTP). There is not yet a way to switch those off for one session. A program
that runs scripts written by its users, such as a web service, should run
them only where that is acceptable (a container, a sandboxed account), until
a per-session policy is part of the interface.

## Still to do for mobile

- **A slim build.** The default build carries the desktop runtime: SQLite,
  Parquet, PDF, FTP and native HTTP clients, about 31 MB per Android ABI
  once stripped. A mobile feature set leaves them out.
- **The host does the network.** A request callback, as the browser build
  has, so the library needs no TLS stack and the app's own networking and
  permissions apply.
- **iOS on a device.** The Dart package's build hook builds a dylib per
  architecture, which Flutter wraps in a framework; the example app has run
  on the simulator, as have the static library from C, React Native and .NET,
  but nothing has run on an iPhone yet. Android (one `.so` per ABI) runs on an
  emulator.
- **Files** are reached through the app's own storage.
- **Larger data** (big tables, matrices) as Arrow buffers rather than JSON,
  where the host has an Arrow library.
