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

`Wire.From` turns .NET data into a wire value; a double is a BioLang Float
even when it is whole. An array or list of numbers, strings or booleans,
and a table from `Wire.Columns(("gene", genes), ("score", scores))`, are
written to JSON in one pass when sent, with no `JsonNode` for each element.

A value with no wire form (a Variant, an Interval, a Stream...) comes back
as `{"$handle": n, "type", "text", "fields"}`; sending `{"$handle": n}` back
to the same session gives it the value itself. The session keeps it until
`session.Release(value)` or the session closes.

## Installing

The package is not on NuGet yet. Until it is, download
`BioLang.<version>.nupkg` from the [latest release](https://github.com/oriclabs/biolang/releases/latest) into a folder, and add the
package from there:

```sh
dotnet add package BioLang --source path/to/that/folder
```

The release's `sdk-checksums.sha256` lists each file's SHA-256.

https://biolang.dev

## Versions and where it runs

The package's version is the engine's. It carries the native library for Windows
x64, Linux x64 and arm64 (glibc 2.28 or later), and macOS Intel and Apple Silicon,
and needs .NET 8 or later. `new Session()` throws if the library it loads speaks a
different interface version.

**Only run scripts you trust.** A BioLang script can read and write files and use the network, as `bl run` can, and there is not yet a way to switch that off for one session. More in [the C interface's notes](https://github.com/oriclabs/biolang/blob/main/crates/bl-ffi/README.md#versions).
