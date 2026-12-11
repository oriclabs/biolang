# BioLang for .NET

The BioLang bioinformatics engine, through its C interface. The package
carries the engine's native library for Windows (x64), Linux (x64, arm64)
and macOS (x64, arm64).

```csharp
using BioLang;

using var session = new Session();
var gc = session.Call("gc_content", Wire.Dna("ATGCGC")).ValueOrThrow();  // 0.666...
session.Eval("fn double(x) { x * 2 }");
var answer = session.Call("double", 21).ValueOrThrow();                  // 42
```

Each call returns a `Result` (its value in BioLang's JSON wire format,
what it printed, and the error if it failed); `ValueOrThrow()` throws a
`BioLangException` with the error's kind instead. `EvalAsync` takes a
`CancellationToken`, and `Interrupt()` stops a running call.

## Installing

```sh
dotnet add package BioLang
```

The package carries the engine for Windows x64, Linux x64 and arm64, and
macOS (Intel and Apple silicon). Each [GitHub release](https://github.com/oriclabs/biolang/releases/latest) also
has `BioLang.<version>.nupkg`, with its SHA-256 in `sdk-checksums.sha256`;
`dotnet add package BioLang --source path/to/its/folder` installs that file.

https://biolang.dev

## Versions and where it runs

The package's version is the engine's. It carries the native library for Windows
x64, Linux x64 and arm64 (glibc 2.28 or later), and macOS Intel and Apple Silicon,
and needs .NET 8 or later. `new Session()` throws if the library it loads speaks a
different interface version.

**Only run scripts you trust.** A BioLang script can read and write files and use the network, as `bl run` can, and there is not yet a way to switch that off for one session. More in [the C interface's notes](https://github.com/oriclabs/biolang/blob/main/crates/bl-ffi/README.md#versions).
