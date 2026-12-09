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

https://biolang.dev
