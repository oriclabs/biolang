# biolang for C

The BioLang bioinformatics engine behind a small C interface: sequences,
file formats, intervals, statistics, plots and public databases, called from
C with values passed as JSON text. C, Swift and Kotlin programs can use it
directly, and the .NET, Dart and Go SDKs wrap it, so that their programs and
mobile apps run BioLang without each language binding the engine on its
own. There is one archive to download per platform, holding the header and
the library. This crate in the BioLang repository is `bl-ffi`.

## Install

Each release, from 1.9.0, carries the library and header for every platform
(the [latest release](https://github.com/oriclabs/biolang/releases/latest)):

| File | Holds |
|---|---|
| `biolang-c-<platform>.tar.gz` (`.zip` for Windows) | `include/biolang.h` and `lib/`, for linux-x64, linux-arm64, macos-x64, macos-arm64 and windows-x64 |
| `biolang-c-android.tar.gz` | `jniLibs/<abi>/libbiolang.so` for arm64-v8a, armeabi-v7a and x86_64 |
| `biolang-c-ios.tar.gz` | `BioLang.xcframework` (static, for devices and the simulator) |

The release's `sdk-checksums.sha256` lists each file's SHA-256.

Building a C program against it on Linux or macOS:

```sh
cc app.c -Ibiolang-c-linux-x64/include -Lbiolang-c-linux-x64/lib -lbiolang \
   -Wl,-rpath,"$PWD/biolang-c-linux-x64/lib" -o app
```

- **Windows:** with MSVC, compile with `/I biolang-c-windows-x64/include`,
  link `biolang-c-windows-x64/lib/biolang.lib`, and keep `biolang.dll` next
  to the program. MinGW's gcc can link the DLL itself:
  `gcc app.c -Ibiolang-c-windows-x64/include biolang-c-windows-x64/lib/biolang.dll -o app.exe`.
- **Android:** copy `jniLibs` into `app/src/main/`.
- **iOS:** add `BioLang.xcframework` to the target and link `libc++`.
- **macOS** will not load a library that a browser downloaded until you clear
  its quarantine flag (`xattr -dr com.apple.quarantine biolang-c-macos-arm64`).

Where it runs:

| | |
|---|---|
| Linux | x86_64 and arm64, glibc 2.28 or later (built in manylinux_2_28: RHEL 8, Debian 10, Ubuntu 18.10 and later) |
| macOS | 10.12 or later on Intel, 11 or later on Apple Silicon |
| Windows | x86_64 |
| Android | API 24 (7.0) or later; arm64-v8a, armeabi-v7a, x86_64 |
| iOS | built for devices and the simulator; run **only on the simulator** so far |

macOS, Linux on arm64, Android and iOS are built and tested in CI only.
Mobile builds are tested on an Android emulator and the iOS simulator, not
yet on devices.

## A first example

The first two steps of the tutorial, shortened. Values go in and come back
as JSON text: a DNA sequence is `{"$dna": "ACGT"}`, a call takes its
arguments as a JSON array, and the library answers
`{"ok":true,"value":...,"output":"..."}`.

```c
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "biolang.h"

static uint64_t bl; /* the session */

/* Calls a builtin on one DNA sequence and copies the JSON of its value into out.
 * The library answers {"ok":true,"value":...,"output":"..."}. */
static const char *call(char out[256], const char *name, const char *seq) {
    char arguments[256];
    snprintf(arguments, sizeof arguments, "[{\"$dna\": \"%s\"}]", seq);
    char *result = bl_call(bl, name, arguments);
    const char *start = strstr(result, "\"value\":"), *end = strstr(result, ",\"output\":");
    if (!start || !end) { fprintf(stderr, "%s failed: %s\n", name, result); exit(1); }
    start += strlen("\"value\":");
    snprintf(out, 256, "%.*s", (int)(end - start), start);
    bl_string_free(result);
    return out;
}

int main(void) {
    char value[256];
    bl = bl_session_open();
    if (bl == 0) return 1;

    /* Step 1: a DNA sequence */
    const char *seq = "ATGCGATCGATCGATCG";
    printf("sequence %s\n", seq);                      /* sequence ATGCGATCGATCGATCG */
    printf("length %s\n", call(value, "len", seq));    /* length 17 */
    printf("type %s\n", call(value, "type", seq));     /* type "DNA" */

    /* Step 2: base composition and GC content */
    printf("base_counts %s\n", call(value, "base_counts", seq));
    /* base_counts {"A":4,"T":4,"G":5,"C":4,"N":0,"GC":0.5294117647058824,"total":17} */
    double gc = atof(call(value, "gc_content", seq));
    printf("gc_content %.4f\n", gc);                   /* gc_content 0.5294 */
    printf("at_content %.4f\n", 1 - gc);               /* at_content 0.4706 */

    bl_session_close(bl);
    return 0;
}
```

The tutorial goes on from here: [Hello genomics in C](https://learn.biolang.dev/tutorials/hello-genomics/?language=c).

## Documentation

- **Guide:** [C interface](https://biolang.dev/docs/tools/c)
- **API:** [C API reference](https://biolang.dev/docs/tools/c-api)
- **Every function:** [C builtins](https://biolang.dev/docs/tools/c-builtins)
- **Tutorials:** [Real analyses, shown in C](https://learn.biolang.dev/tutorials/hello-genomics/?language=c), and [all tutorials](https://learn.biolang.dev/tutorials/)
- **Examples:** [C samples](https://github.com/oriclabs/biolang-samples/tree/main/c)
- **Help:** [Questions and bug reports](https://github.com/oriclabs/biolang/issues)

## What is in it

- About ten C functions: sessions, running BioLang source, calling a
  function, reading and setting variables, streaming output, and stopping a
  call from another thread.
- Every BioLang builtin by name through `bl_call`, with values as JSON
  text, in the format described below.
- Variants, intervals, streams and other values with no JSON form, kept in
  the session and passed by handle.
- Libraries for Linux, macOS, Windows, Android and iOS in each release.
- A boundary built so that a mistake on the host's side is an error, not
  undefined behaviour.

It has not run on an iPhone yet: iOS builds have run only on the simulator.

## On this page

- [The interface](#the-interface)
- [The wire format](#the-wire-format)
- [Memory safety](#memory-safety)
- [Only run scripts you trust](#only-run-scripts-you-trust)
- [SDKs built on it](#sdks-built-on-it)
- [Versions](#versions)
- [Building from source](#building-from-source)
- [Licence](#licence)

## The interface

`include/biolang.h` declares it:

| Function | Does |
|---|---|
| `bl_version()` | the engine version, a static string |
| `bl_interface_version()` | this interface's version (1) |
| `bl_session_open()` / `bl_session_close(s)` | a session: variables and functions that persist across calls |
| `bl_eval(s, source)` | run BioLang source |
| `bl_call(s, name, args_json)` | call a builtin or a session's function, its arguments a JSON array |
| `bl_get(s, name)` / `bl_set(s, name, value_json)` | read or define a variable |
| `bl_session_set_output(s, callback, context)` | stream what the session prints |
| `bl_session_interrupt(s)` | stop the running call, from any thread |
| `bl_handle_release(s, handle)` | forget a value the session sent out by handle |
| `bl_string_free(text)` | free a string the library returned |

Every call returns JSON:

```json
{"ok": true,  "value": <the value, as JSON>, "output": "what it printed"}
{"ok": false, "error": {"kind": "NameError", "message": "..."}, "output": "..."}
```

The packages a release ships beside `bl` (`packages/` in the repository) are
compiled into the library, so `import "statistics"` works with no folder
beside it. A package of the same name on disk is used first.

## The wire format

Values cross between your program and the engine as JSON text; this page
calls that the wire format. Plain JSON carries the plain types (`null`, booleans,
strings, arrays, objects as records). An Int is a number without a fraction
(`3`) and a Float one with (`3.0`), so the two stay apart both ways. The rest
are one-key objects tagged with `$`: `{"$dna": "ACGT"}`, `{"$set": [...]}`,
`{"$table": {"columns": [...], "rows": [[...]]}}`,
`{"$matrix": {"nrow", "ncol", "data", "row_names"?, "col_names"?}}`,
`{"$float": "NaN"}`, and so on; `src/wire.rs` has the full table. Decoding
is strict: a misspelt tag is an error, not a record.

A value with no JSON form (a Variant, an Interval, a Stream, a function)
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

## Only run scripts you trust

An embedded engine can do what `bl run` can: read and write files the
program can reach, and use the network (the bio APIs, `download`, FTP and
HTTP). There is not yet a way to switch those off for one session. A program
that runs scripts written by its users, such as a web service, should run
them only where that is acceptable (a container, a sandboxed account), until
a per-session policy is part of the interface.

## SDKs built on it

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

| SDK | State | Where |
|---|---|---|
| .NET (C#, F#) on Windows, Linux and macOS, and in .NET MAUI, Android and iOS apps (the package carries those libraries) | sessions, eval, call, get/set, output, errors, cancellation | `sdk/dotnet` |
| Python (PyO3) | Python values in and out, pandas/polars/Arrow tables, NumPy, Ctrl-C | `crates/bl-py` |
| R (extendr) | R vectors, lists, data frames and matrices in and out, NA as nil, Ctrl-C | `crates/bl-r` |
| Dart / Flutter (`dart:ffi`) | Dart values in and out, background isolates with interrupt, a build hook that bundles the library (tested on an Android emulator and the iOS simulator, not on devices) | `sdk/dart` |
| Go (cgo, library loaded at run time) | Go values in and out, `EvalContext`, shared across goroutines | `sdk/go` |

The SDKs need: Python 3.9 or later (one abi3 wheel per platform); .NET 8 or
later; for R, a binary package is for the R minor version it was built with
(4.6 today), and the source package needs Rust and has been tested on R 4.3
and 4.5.

## Versions

Every SDK carries the engine's version: `biolang` 1.9.2 on PyPI, NuGet,
R-universe or pub.dev holds engine 1.9.2, and the Go module's tag is `sdk/go/v1.9.2`.

`bl_interface_version()` is a separate number, 1 today. It goes up only when
a C function or the wire format changes in a way an older SDK would misread.
Adding a function does not change it. Every SDK that loads the library checks it before the first call
(Go and Dart when the library is opened, .NET when a `Session` is created) and
fails with a clear message if it differs, rather than misreading results.
Python and R compile the engine in, so their versions cannot disagree.

A minor engine release (1.9) may add builtins and fix wrong results; a
script that worked keeps working unless it relied on a result that was wrong.
A major release (2.0) may change behaviour, and says how in the changelog.

## Building from source

This part is for working on the library and the SDKs, in a checkout of
[the BioLang repository](https://github.com/oriclabs/biolang).

### Conformance

`sdk/conformance/cases.json` holds cases every SDK runs through its own
binding: evaluation, each kind of value both ways, calls, variables, output, and
the errors. `tests/c_interface.rs` runs them against the C interface, and
each SDK has a runner (the .NET one is `sdk/dotnet/BioLang.Conformance`). An
SDK that passes them speaks the interface; a change to the interface changes
the cases.

To try the .NET SDK:

```sh
cargo build -p bl-ffi
dotnet run --project sdk/dotnet/BioLang.Conformance -- sdk/conformance/cases.json target/debug/biolang.dll
dotnet run --project sdk/dotnet/samples/Hello -- target/debug/biolang.dll
```

(`libbiolang.so` on Linux, `libbiolang.dylib` on macOS.) CI runs the
.NET runners and the Python, R, Dart and Go tests in the `sdks` job.

### Release builds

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

## Licence

MIT. Each archive also carries `THIRD_PARTY_NOTICES.md`, for code adapted
from other projects, and `THIRD_PARTY_LICENSES.txt`, the licences of the
Rust crates compiled into the library.
