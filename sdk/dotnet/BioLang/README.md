# BioLang for .NET

Bioinformatics functions for .NET, from the BioLang engine: sequences, file
formats, intervals, statistics and more, called as methods. The engine's
native library comes for Windows (x64), Linux (x64, arm64), macOS (x64, arm64),
Android (arm64, arm, x64) and iOS (device arm64, simulator arm64 and x64), so
it also works in .NET MAUI, .NET for Android and .NET for iOS apps.

```csharp
using BioLang;

using var session = new Session();

var seq = Wire.Dna("ATGCGA");
Console.WriteLine(session.GcContent(seq));               // 0.5
Console.WriteLine(session.Translate(seq).Seq);           // MR

// Which genes changed? Two controls, two treated.
var cpm = Wire.Table(
    ["gene", "ctrl_1", "ctrl_2", "drug_1", "drug_2"],
    ["TP53", 120, 131, 262, 251],
    ["MYC", 45, 48, 46, 43],
    ["EGFR", 300, 291, 305, 298]);
var result = session.DiffExpr(cpm, Wire.From(new[] { 0, 0, 1, 1 }));
foreach (var (gene, change) in result.Column<string>("gene").Zip(result.Column<double>("log2fc")))
{
    Console.WriteLine($"{gene}: {change:F3}");
}
// TP53: 1.025
// MYC: -0.062
// EGFR: 0.029
```

## Builtins as methods

Every builtin is a method of `Session`, with the builtin's help in
IntelliSense: `session.GcContent(seq)` is `gc_content(seq)`. A method
returns the value and throws a `BioLangException`, carrying the error's
kind, when the call fails.

- **Names** are the builtin's in PascalCase: `gc_content` is `GcContent`,
  `read_fasta` is `ReadFasta`. A name `Session` already has gets `Builtin`
  added: `set` is `SetBuiltin`, `to_string` is `ToStringBuiltin`.
- **Arguments** are `JsonNode?`, so strings, numbers and booleans convert
  on their own, and `Wire.Dna`, `Wire.Table`, `Wire.From` and the rest
  give the other types. Required parameters come first. Optional ones
  default to `null`, meaning not given; a record of options such as
  `{ambiguous}?` is a parameter named `options` (a `JsonObject`):
  `session.GcContent(Wire.Dna("GCNN"), new JsonObject { ["ambiguous"] = "count" })`.
  A builtin taking any number of values takes them as `params`:
  `session.Max(3, 7, 5)`.
- **Numbers** keep their type: an `int` or `long` is an Int; a `double`,
  `float` or `decimal` is a Float even when whole (`2.0`), and NaN and the
  infinities are sent too. A `ulong` above `long.MaxValue` is refused, as a
  BioLang Int is 64-bit signed.
- **Return types** are .NET types where the builtin has one known return
  type: `GcContent` returns a `double`, `Len` a `long`, `Upper` a `string`,
  `Transcribe` an `Rna`, `Translate` a `Protein`, `ToTable` a `Table`
  (columns and rows); a List is a `JsonArray` and a Record a `JsonObject`.
  `Dna`, `Rna`, `Protein` and `Table` convert back to wire values on their
  own, so a result can be passed straight to another method. The type
  comes from the builtin's metadata, used only where it and the signature
  agree on one type, so a builtin that returns different types for
  different arguments (`Head` of a list or a table), or one whose type is
  not written down yet, returns the `JsonNode?` in BioLang's JSON wire
  format. A value of another type throws a `BioLangException` of kind
  `ReturnTypeError` naming the builtin and both types (`col_max returned
  Nil, not Float` for an empty column), never a silent conversion; the one
  exception is an Int where a Float is promised (the sum of Ints), widened
  to a `double`. Use `Call` for a builtin whose result may be nil.
- **Printing** goes to the `OnOutput` handler if one is set, and otherwise
  to `Console.Out`, since a method returns only the value.

The methods are generated from the builtins the library has
(`scripts/generate-sdk-methods.mjs`); each one calls its builtin by name.

## Calling by name, and running code

`Call` calls a builtin, or a function the session defined, by name, and
`Eval` runs BioLang source. Each returns a `Result` (its value in the wire
format, what it printed, and the error if it failed); `ValueOrThrow()`
throws a `BioLangException` with the error's kind instead. Pass `null` to
`Call` to give a builtin an explicit nil. `EvalAsync` takes a
`CancellationToken`, and `Interrupt()` stops a running call.

`Wire.From` turns .NET data into a wire value; a double is a BioLang Float
even when it is whole. An array or list of numbers, strings or booleans,
and a table from `Wire.Columns(("gene", genes), ("score", scores))`, are
written to JSON in one pass when sent, with no `JsonNode` for each element.
A sequence can be as long as a human chromosome. For a file, give its path to
`session.Fasta` or `session.Fastq`, which read one record at a time. Work that
does not fit in memory fails with a `BioLangException` of kind `MemoryError`,
and the program goes on.

A value with no wire form (a Variant, an Interval, a Stream...) comes back
as `{"$handle": n, "type", "text", "fields"}`; sending `{"$handle": n}` back
to the same session gives it the value itself. The session keeps it until
`session.Release(value)` or the session closes. When you go through a VCF, SAM
or BAM in batches, call `session.ReleaseAll(batch)` after each one.

## Installing

```sh
dotnet add package BioLang
```

`BioLang` holds the managed code. The engine's native library is in a
package for each platform, `BioLang.Native.<platform>`, at the same version,
and NuGet adds the ones your app's target framework can use:

| App's target framework | Native packages it gets | Download |
|---|---|---|
| `net8.0` and later (console, ASP.NET, libraries) | `win-x64`, `linux-x64`, `linux-arm64`, `osx-x64`, `osx-arm64` | 91 MB |
| `net8.0-windows` (WPF, WinForms, WinUI, MAUI on Windows) | `win-x64` | 18 MB |
| `net8.0-macos` | `osx-x64`, `osx-arm64` | 35 MB |
| `net8.0-android` (.NET for Android, MAUI) | `android` (arm64-v8a, armeabi-v7a, x86_64) | 49 MB |
| `net8.0-ios` (.NET for iOS, MAUI) | `ios` (a static XCFramework) | 77 MB |

(Sizes of 1.9.1. Before the split one package carried all of them, 217 MB.)
A later version of a framework (`net10.0-ios`) gets the same. A plain
`net8.0` app gets all five desktop libraries even when built for one runtime
(`-r win-x64`), because NuGet chooses dependencies by target framework, not
by runtime identifier. To leave the others out of such an app, list them in
the project as packages to prune (the .NET 9.0.200 SDK or later):

```xml
<PropertyGroup>
  <RestoreEnablePackagePruning>true</RestoreEnablePackagePruning>
</PropertyGroup>
<ItemGroup>
  <!-- A Windows-only app. Versions up to this one are pruned: keep it at BioLang's. -->
  <PrunePackageReference Include="BioLang.Native.linux-x64;BioLang.Native.linux-arm64;BioLang.Native.osx-x64;BioLang.Native.osx-arm64" Version="1.9.1" />
</ItemGroup>
```

Each [GitHub release](https://github.com/oriclabs/biolang/releases/latest)
also has `BioLang.<version>.nupkg` and the seven
`BioLang.Native.<platform>.<version>.nupkg`, with their SHA-256 in
`sdk-checksums.sha256`. Put them in one folder; `dotnet add package BioLang
--source path/to/that/folder` installs from it. For one platform, the
`BioLang` file and that platform's native file are enough.

https://biolang.dev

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
static library linked into the app. The package `BioLang.Native.ios` carries
it as `native/ios/BioLang.xcframework`, and its
`buildTransitive/BioLang.Native.ios.targets` adds it to any iOS app (a MAUI
app's iOS head included) as a static
`NativeReference`, with libc++ and CoreFoundation, and keeps its symbols; the
SDK then finds the engine in the app itself. Nothing to set up: `dotnet add
package BioLang` is enough, with Mono (the default) or Native AOT. Building
for iOS needs a Mac, as any iOS build does. Android apps get `libbiolang.so`
for their ABIs from `BioLang.Native.android`'s `runtimes/android-*/native`, as usual.

On Windows the native library is `runtimes/win-x64/native/biolang_native.dll` (in `BioLang.Native.win-x64`),
not `biolang.dll`: Windows file names ignore case, and a build for a runtime
identifier (`dotnet publish -r win-x64`, any MAUI or WinUI app) puts the
native library in the same folder as the managed `BioLang.dll`. The SDK
looks for `biolang_native` first on Windows, then `biolang`. To load a
library from a path of your own (a build of the C interface, say), set a
resolver before the first `Session`:
`NativeLibrary.SetDllImportResolver(typeof(Session).Assembly, (name, _, _) => name == "biolang" ? NativeLibrary.Load(path) : IntPtr.Zero)`.

**Only run scripts you trust.** A BioLang script can read and write files and use the network, as `bl run` can, and there is not yet a way to switch that off for one session. More in [the C interface's notes](https://github.com/oriclabs/biolang/blob/main/crates/bl-ffi/README.md#versions).
