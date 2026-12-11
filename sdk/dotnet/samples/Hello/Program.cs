// A .NET program using BioLang: run a script, call builtins with .NET data,
// and read a table back.
//
//   dotnet run --project sdk/dotnet/samples/Hello -- <path to the biolang native library>

using System.Runtime.InteropServices;
using BioLang;

if (args.Length == 1)
{
    var library = Path.GetFullPath(args[0]);
    NativeLibrary.SetDllImportResolver(typeof(Session).Assembly, (name, _, _) =>
        name == "biolang" ? NativeLibrary.Load(library) : IntPtr.Zero);
}

using var session = new Session();
Console.WriteLine($"BioLang {Session.EngineVersion}");

// Printing can stream as it happens.
session.OnOutput(text => Console.Write($"[biolang] {text}"));
session.Eval("""
    let primer = dna"ATGCGTACGTTAGC"
    println(f"GC content: {gc_content(primer)}")
    """).ValueOrThrow();
session.OnOutput(null);

// Every builtin is a method, taking .NET data through the wire format;
// Call reaches the same builtins by name.
var reverse = session.ReverseComplement(Wire.Dna("ATGCCA"));
Console.WriteLine($"reverse complement: {reverse!["$dna"]}");
var mean = session.Call("mean", Wire.From(new[] { 2.5, 3.5, 6.0 })).ValueOrThrow();
Console.WriteLine($"mean: {mean}");

// Data set from .NET is a BioLang variable; a table comes back with columns and rows.
session.Set("counts", Wire.Columns(("gene", new[] { "TP53", "MYC", "EGFR" }), ("count", new[] { 120, 45, 300 })));
var top = session.Eval("counts |> filter(|r| r.count > 100) |> sort_by(|r| -r.count)").ValueOrThrow()!["$table"]!;
foreach (var row in top["rows"]!.AsArray())
{
    Console.WriteLine($"  {row![0]}: {row[1]}");
}

// An error is an exception carrying BioLang's message.
try
{
    session.Eval("gc_content(42)").ValueOrThrow();
}
catch (BioLangException error)
{
    Console.WriteLine($"caught {error.Kind}");
}

// A long run can be cancelled; the session stays usable.
using var cancel = new CancellationTokenSource(TimeSpan.FromMilliseconds(300));
var stopped = await session.EvalAsync("let n = 0\nwhile true { n = n + 1 }", cancel.Token);
Console.WriteLine($"cancelled: {stopped.ErrorKind}; next result: {session.Eval("1 + 1").ValueOrThrow()}");
