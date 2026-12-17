# BioLang for .NET

The BioLang bioinformatics engine for .NET: sequences, file formats,
intervals, statistics, plots and public databases, called as methods with
.NET values. There is one package to install. It carries the engine's native
library for Windows, Linux, macOS, Android and iOS, so it also works in .NET
MAUI, .NET for Android and .NET for iOS apps.

## Install

```sh
dotnet add package BioLang
```

It needs .NET 8 or later (an iOS app, .NET 9 or later). The package carries
the engine for Windows x64, Linux x64 and arm64, macOS (Intel and Apple
silicon), Android (arm64-v8a, armeabi-v7a, x86_64) and iOS; nothing else is
downloaded. Each [GitHub release](https://github.com/oriclabs/biolang/releases/latest)
also has `BioLang.<version>.nupkg`, with its SHA-256 in `sdk-checksums.sha256`;
`dotnet add package BioLang --source path/to/its/folder` installs that file.

## A first example

The first two steps of the Hello genomics tutorial: a DNA sequence, then its
base composition.

```csharp
using System.Globalization;
using BioLang;

using var bl = new Session();

string Fixed(double x, int digits) => x.ToString("F" + digits, CultureInfo.InvariantCulture);

// Step 1: a DNA sequence
var seq = new Dna("ATGCGATCGATCGATCG");
Console.WriteLine($"sequence {seq}");        // sequence ATGCGATCGATCGATCG
Console.WriteLine($"length {bl.Len(seq)}");  // length 17
Console.WriteLine($"type {bl.Type(seq)}");   // type DNA

// Step 2: base composition and GC content
var counts = bl.BaseCounts(seq);
Console.WriteLine($"base_counts A {counts["A"]} C {counts["C"]} G {counts["G"]} T {counts["T"]}");
// base_counts A 4 C 4 G 5 T 4
var gc = bl.GcContent(seq);
Console.WriteLine($"gc_content {Fixed(gc, 4)}");      // gc_content 0.5294
Console.WriteLine($"at_content {Fixed(1 - gc, 4)}");  // at_content 0.4706
```

The tutorial goes on from here: [Hello genomics in .NET](https://learn.biolang.dev/tutorials/hello-genomics/?language=dotnet)

## Documentation

- **Guide:** [BioLang for .NET](https://biolang.dev/docs/tools/dotnet)
- **API:** [.NET API reference](https://biolang.dev/docs/tools/dotnet-api)
- **Every function:** [every builtin as a .NET method](https://biolang.dev/docs/tools/dotnet-builtins)
- **Tutorials:** [Real analyses, shown in .NET](https://learn.biolang.dev/tutorials/hello-genomics/?language=dotnet), and [all tutorials](https://learn.biolang.dev/tutorials/)
- **Examples:** [.NET samples](https://github.com/oriclabs/biolang-samples/tree/main/dotnet), and [a MAUI app](https://github.com/oriclabs/biolang-samples/tree/main/mobile/maui)
- **Help:** [Questions and bug reports](https://github.com/oriclabs/biolang/issues)

## What is in it

- Every BioLang builtin as a method of `Session`, with its help in
  IntelliSense: `bl.GcContent(seq)` is `gc_content(seq)`.
- Sequences; FASTA and FASTQ read one record at a time; VCF, SAM and BAM;
  intervals, tables and statistics, such as differential expression.
- Plots as SVG text, and queries to NCBI, Ensembl and UniProt.
- Results as .NET types where the builtin has one: `double`, `long`,
  `string`, `Dna`, `Rna`, `Protein`, `Table`.
- BioLang source run in the session with `Eval`, or `EvalAsync` with a
  `CancellationToken`.
- The same package in console, server, MAUI, Android and iOS apps.

There is not yet a way to switch off a script's file and network access for
one session (see [Only run scripts you trust](#only-run-scripts-you-trust)).

## On this page

- [Builtins as methods](#builtins-as-methods)
- [Tables: which genes changed](#tables-which-genes-changed)
- [Calling by name, and running code](#calling-by-name-and-running-code)
- [Large data, and values kept in the session](#large-data-and-values-kept-in-the-session)
- [Versions and where it runs](#versions-and-where-it-runs)
- [iOS and MAUI](#ios-and-maui)
- [Loading the native library](#loading-the-native-library)
- [Only run scripts you trust](#only-run-scripts-you-trust)
- [Licence](#licence)

## Builtins as methods

Every builtin is a method of `Session`, with the builtin's help in
IntelliSense: `bl.GcContent(seq)` is `gc_content(seq)`. A method
returns the value and throws a `BioLangException`, carrying the error's
kind, when the call fails.

- **Names** are the builtin's in PascalCase: `gc_content` is `GcContent`,
  `read_fasta` is `ReadFasta`. A name `Session` already has gets `Builtin`
  added: `set` is `SetBuiltin`, `to_string` is `ToStringBuiltin`.
- **Arguments** are `JsonNode?`, so strings, numbers and booleans convert
  on their own; so do `new Dna(...)`, `new Rna(...)`, `new Protein(...)`
  and `new Table(columns, rows)`. A list is a `JsonArray`
  (`bl.Mean(new JsonArray(12.0, 30.0, 18.0))`) and a record a `JsonObject`.
  Required parameters come first. Optional ones default to `null`, meaning
  not given; a record of options such as `{ambiguous}?` is a parameter
  named `options` (a `JsonObject`):
  `bl.GcContent(new Dna("GCNN"), new JsonObject { ["ambiguous"] = "count" })`.
  A builtin taking any number of values takes them as `params`:
  `bl.Max(3, 7, 5)`.
- **Numbers** keep their type: an `int` or `long` is an Int; a `double`,
  `float` or `decimal` is a Float even when whole (`2.0`), and NaN and the
  infinities are sent too. A `ulong` above `long.MaxValue` is refused, as a
  BioLang Int is 64-bit signed.
- **Return types** are .NET types where the builtin has one known return
  type: `GcContent` returns a `double`, `Len` a `long`, `Upper` a `string`,
  `Transcribe` an `Rna`, `Translate` a `Protein`, `ToTable` a `Table`
  (columns and rows); a List is a `JsonArray` and a Record a `JsonObject`.
  `Dna`, `Rna`, `Protein` and `Table` convert back to BioLang values on their
  own, so a result can be passed straight to another method. The type
  comes from the builtin's metadata, used only where it and the signature
  agree on one type, so a builtin that returns different types for
  different arguments (`Head` of a list or a table), or one whose type is
  not written down yet, returns the `JsonNode?` in BioLang's JSON
  format. A value of another type throws a `BioLangException` of kind
  `ReturnTypeError` naming the builtin and both types (`col_max returned
  Nil, not Float` for an empty column), never a silent conversion; the one
  exception is an Int where a Float is promised (the sum of Ints), widened
  to a `double`. Use `Call` for a builtin whose result may be nil.
- **Printing** goes to the `OnOutput` handler if one is set, and otherwise
  to `Console.Out`, since a method returns only the value.

The methods are generated from the builtins the library has
(`scripts/generate-sdk-methods.mjs`); each one calls its builtin by name.

## Tables: which genes changed

`new Table(columns, rows)` makes a table from column names and rows. Here,
two controls and two treated samples:

```csharp
using System.Text.Json.Nodes;
using BioLang;

using var bl = new Session();

var cpm = new Table(
    ["gene", "ctrl_1", "ctrl_2", "drug_1", "drug_2"],
    [
        ["TP53", 120, 131, 262, 251],
        ["MYC", 45, 48, 46, 43],
        ["EGFR", 300, 291, 305, 298],
    ]);
var result = bl.DiffExpr(cpm, new JsonArray(0, 0, 1, 1));
foreach (var (gene, change) in result.Column<string>("gene").Zip(result.Column<double>("log2fc")))
{
    Console.WriteLine($"{gene}: {change:F3}");
}
// TP53: 1.025
// MYC: -0.062
// EGFR: 0.029
```

`DiffExpr` returns a `Table`, with `Columns`, `Rows`, `RowCount` and
`Column(name)`; `Column<T>(name)` gives a column as `T`.

## Calling by name, and running code

`Call` calls a builtin, or a function the session defined, by name, and
`Eval` runs BioLang source. Each returns a `Result` (its value as JSON, what it printed, and the error if it failed); `ValueOrThrow()`
throws a `BioLangException` with the error's kind instead. Pass `null` to
`Call` to give a builtin an explicit nil. `EvalAsync` takes a
`CancellationToken`, and `Interrupt()` stops a running call.

## Large data, and values kept in the session

A sequence can be as long as a human chromosome. For a file, give its path to
`bl.Fasta` or `bl.Fastq`, which read one record at a time. Work that does not
fit in memory fails with a `BioLangException` of kind `MemoryError`, and the
program goes on. For sending large arrays and tables column by column, see
the [API reference](https://biolang.dev/docs/tools/dotnet-api).

A value with no JSON form (a Variant, an Interval, a Stream...) comes back
as `{"$handle": n, "type", "text", "fields"}`; sending `{"$handle": n}` back
to the same session gives it the value itself. The session keeps it until
`bl.Release(value)` or the session closes. When you go through a VCF, SAM
or BAM in batches, call `bl.ReleaseAll(batch)` after each one.

## Versions and where it runs

The package's version is the engine's. It carries the native library for Windows
x64, Linux x64 and arm64 (glibc 2.28 or later), macOS Intel and Apple Silicon, and
Android 7.0 (API 24) or later on arm64, arm and x64, and iOS 13 or later (devices,
and the simulator on Apple silicon and Intel), and needs .NET 8 or later (an iOS app,
.NET 9 or later; its `SupportedOSPlatformVersion` can be no lower than its iOS SDK
allows, 15.0 with .NET 10). `new Session()` throws if the library it loads speaks a
different interface version.

## iOS and MAUI

iOS apps cannot load a native library at run time, so on iOS the engine is a
static library linked into the app. The package carries it as
`native/ios/BioLang.xcframework`, and its `buildTransitive/BioLang.targets`
adds it to any iOS app (a MAUI app's iOS head included) as a static
`NativeReference`, with libc++ and CoreFoundation, and keeps its symbols; the
SDK then finds the engine in the app itself. Nothing to set up: `dotnet add
package BioLang` is enough, with Mono (the default) or Native AOT. Building
for iOS needs a Mac, as any iOS build does. Android apps get `libbiolang.so`
for their ABIs from `runtimes/android-*/native`, as usual.

## Loading the native library

On Windows the package's native library is `runtimes/win-x64/native/biolang_native.dll`,
not `biolang.dll`: Windows file names ignore case, and a build for a runtime
identifier (`dotnet publish -r win-x64`, any MAUI or WinUI app) puts the
native library in the same folder as the managed `BioLang.dll`. The SDK
looks for `biolang_native` first on Windows, then `biolang`. To load a
library from a path of your own (a build of the C interface, say), set a
resolver before the first `Session`:
`NativeLibrary.SetDllImportResolver(typeof(Session).Assembly, (name, _, _) => name == "biolang" ? NativeLibrary.Load(path) : IntPtr.Zero)`.

## Only run scripts you trust

A BioLang script can read and write files and use the network, as `bl run`
can, and there is not yet a way to switch that off for one session. More in
[the C interface's notes](https://github.com/oriclabs/biolang/blob/main/crates/bl-ffi/README.md#versions).

## Licence

MIT ([LICENSE](https://github.com/oriclabs/biolang/blob/main/LICENSE)). The
package also carries `THIRD_PARTY_LICENSES.txt`, the licences of the libraries
compiled into the engine, and `THIRD_PARTY_NOTICES.md`.
