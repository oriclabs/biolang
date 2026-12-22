// Runs sdk/conformance/cases.json through the .NET SDK, as the Rust test in
// crates/bl-ffi runs it through the C interface. Exits 1 on any failure.
//
//   dotnet run --project sdk/dotnet/BioLang.Conformance -- <cases.json> <native library>

using System.Reflection;
using System.Runtime.InteropServices;
using System.Text.Json.Nodes;
using BioLang;

if (args.Length != 2)
{
    Console.Error.WriteLine("usage: BioLang.Conformance <cases.json> <path to biolang.dll / libbiolang.so / libbiolang.dylib>");
    return 2;
}
var library = Path.GetFullPath(args[1]);
NativeLibrary.SetDllImportResolver(typeof(Session).Assembly, (name, _, _) =>
    name == "biolang" ? NativeLibrary.Load(library) : IntPtr.Zero);

Console.WriteLine($"BioLang {Session.EngineVersion}, interface {Session.InterfaceVersion}");
if (!Session.LibraryMatches)
{
    Console.Error.WriteLine("the library speaks a different interface version");
    return 1;
}

var document = JsonNode.Parse(File.ReadAllText(args[0]))!;
var failures = new List<string>();
var steps = 0;
// Each package's private name, as every SDK makes it.
foreach (var (name, alias) in document["package_aliases"]!["names"]!.AsObject())
{
    if (Session.Alias(name) != alias!.GetValue<string>())
        failures.Add($"alias of '{name}' is {Session.Alias(name)}, not {alias}");
}
foreach (var testCase in document["cases"]!.AsArray())
{
    var name = testCase!["name"]!.GetValue<string>();
    using var session = new Session();
    var index = 0;
    foreach (var step in testCase["steps"]!.AsArray())
    {
        var got = step!["eval"] is { } source ? session.Eval(source.GetValue<string>())
            : step["call"] is { } function ? session.Call(function.GetValue<string>(),
                step["args"]!.AsArray().Select(a => a?.DeepClone()).ToArray())
            : step["set"] is { } variable ? session.Set(variable.GetValue<string>(), step["value"]?.DeepClone())
            : step["get"] is { } read ? session.Get(read.GetValue<string>())
            : step["release"] is { } handle ? session.Release(handle.GetValue<ulong>())
            : throw new InvalidDataException($"{name}: step {index} has no operation");
        var expect = step["expect"]!.AsObject();
        var wrong = new List<string>();
        if (got.Ok != expect["ok"]!.GetValue<bool>()) wrong.Add("ok");
        if (expect.ContainsKey("value") && !JsonNode.DeepEquals(got.Value, expect["value"])) wrong.Add("value");
        if (expect["output"] is { } output && got.Output != output.GetValue<string>()) wrong.Add("output");
        if (expect["error_kind"] is { } kind && got.ErrorKind != kind.GetValue<string>()) wrong.Add("error_kind");
        if (expect["error_contains"] is { } part && !(got.ErrorMessage ?? "").Contains(part.GetValue<string>())) wrong.Add("error_contains");
        if (wrong.Count > 0)
        {
            failures.Add($"{name}, step {index}: {string.Join(", ", wrong)} wrong (ok={got.Ok}, value={got.Value?.ToJsonString()}, output={got.Output}, error={got.ErrorKind}: {got.ErrorMessage})");
        }
        // A builtin's call step again, through its generated method (Methods.g.cs).
        if (step["call"] is { } builtin
            && Methods.ByBuiltin.TryGetValue(builtin.GetValue<string>(), out var method)
            && step["args"]!.AsArray() is var given
            && given.Count >= method.Minimum && (method.Maximum < 0 || given.Count <= method.Maximum))
        {
            var viaMethod = new List<string>();
            try
            {
                var value = method.Call(session, given.Select(a => a?.DeepClone()).ToArray());
                if (!expect["ok"]!.GetValue<bool>()) viaMethod.Add("ok");
                if (expect.ContainsKey("value") && !JsonNode.DeepEquals(value, expect["value"])) viaMethod.Add("value");
            }
            catch (BioLangException e)
            {
                if (expect["ok"]!.GetValue<bool>()) viaMethod.Add("ok");
                if (expect["error_kind"] is { } wantKind && e.Kind != wantKind.GetValue<string>()) viaMethod.Add("error_kind");
                if (expect["error_contains"] is { } wantPart && !e.Message.Contains(wantPart.GetValue<string>())) viaMethod.Add("error_contains");
            }
            steps++;
            if (viaMethod.Count > 0) failures.Add($"{name}, step {index}, through the method: {string.Join(", ", viaMethod)} wrong");
        }
        index++;
        steps++;
    }
}

// What the cases cannot say: cancellation, and the output callback's lifetime.
var endless = "let n = 0\nwhile true { n = n + 1 }";
async Task Check(string name, Func<Task<bool>> check)
{
    steps++;
    var run = check();
    if (await Task.WhenAny(run, Task.Delay(TimeSpan.FromSeconds(10))) != run)
        failures.Add($"{name}: did not finish in 10 seconds");
    else if (!await run)
        failures.Add($"{name}: wrong result");
}
// An eval message already names its kind; the exception's text names it once.
await Check("An error's message names its kind once", () =>
{
    using var session = new Session();
    var texts = new[]
    {
        Assert.Throws(() => session.Eval("gc_content(42)").ValueOrThrow()),
        Assert.Throws(() => session.Call("gc_content", JsonValue.Create(42)).ValueOrThrow()),
    };
    return Task.FromResult(texts.All(t => t.StartsWith("TypeError: ") && t.Split("TypeError").Length == 2));
});
// The generated methods (Builtins.g.cs) give what Call gives.
await Check("Generated methods give what Call gives", () =>
{
    using var session = new Session();
    var printed = new List<string>();
    session.OnOutput(printed.Add);
    var counts = () => Wire.Table(["gene", "count"], ["TP53", 120], ["MYC", 45]);
    var same = new (string What, JsonNode? Method, Result Call)[]
    {
        ("GcContent", Wire.From(session.GcContent(Wire.Dna("ATGCGC"))), session.Call("gc_content", Wire.Dna("ATGCGC"))),
        ("GcContent with options", Wire.From(session.GcContent(Wire.Dna("GCNN"), new JsonObject { ["ambiguous"] = "count" })),
            session.Call("gc_content", Wire.Dna("GCNN"), new JsonObject { ["ambiguous"] = "count" })),
        ("Mean", Wire.From(session.Mean(new JsonArray(1, 2, 3, 4))), session.Call("mean", new JsonArray(1, 2, 3, 4))),
        ("Nrow", Wire.From(session.Nrow(counts())), session.Call("nrow", counts())),
        ("Select, variadic", Wire.From(session.Select(counts(), "gene")), session.Call("select", counts(), "gene")),
        ("Max, variadic", session.Max(3, 7, 5), session.Call("max", 3, 7, 5)),
        ("Head, optional left out", session.Head(new JsonArray(1, 2, 3, 4, 5, 6)), session.Call("head", new JsonArray(1, 2, 3, 4, 5, 6))),
        ("Head, optional given", session.Head(new JsonArray(1, 2, 3), 2), session.Call("head", new JsonArray(1, 2, 3), 2)),
        ("SetBuiltin, renamed", session.SetBuiltin(new JsonArray("a", "b", "a")), session.Call("set", new JsonArray("a", "b", "a"))),
    };
    var wrong = same.Where(s => !s.Call.Ok || !JsonNode.DeepEquals(s.Method, s.Call.Value)).Select(s => s.What).ToList();
    if (session.GcContent(Wire.Dna("GCNN")) != 1.0) wrong.Add("GcContent without options");
    if (session.GcContent(Wire.Dna("GCNN"), new JsonObject { ["ambiguous"] = "count" }) != 0.5) wrong.Add("GcContent with options");
    // A node passed to two calls: Call must not keep it.
    var reused = Wire.Dna("ATGC");
    if (session.Len(reused) != 4 || session.Len(reused) != 4) wrong.Add("reused node");
    // Printing reaches OnOutput, and a lone null to a variadic method is one nil.
    session.Println("hello", 1);
    session.Println(null);
    if (string.Concat(printed) != "hello 1\nnil\n") wrong.Add($"Println printed {JsonValue.Create(string.Concat(printed))}");
    // A failure throws, with the kind Call reports.
    var thrown = Assert.Throws(() => session.Mean("not a list"));
    var called = session.Call("mean", "not a list");
    if (called.Ok || !thrown.StartsWith(called.ErrorKind + ": ")) wrong.Add($"Mean of a string threw {thrown}");
    foreach (var w in wrong) Console.WriteLine($"  {w}");
    return Task.FromResult(wrong.Count == 0);
});
// A method whose builtin has one return type returns it as that .NET type.
await Check("Typed methods return .NET types", () =>
{
    using var session = new Session();
    var wrong = new List<string>();
    double gc = session.GcContent(Wire.Dna("GGCA"));
    long length = session.Len(Wire.Dna("ACGT"));
    string upper = session.Upper("tp53");
    Rna rna = session.Transcribe(Wire.Dna("ATGGCC"));
    Protein protein = session.Translate(rna);
    Table table = session.ToTable(Wire.From(new[]
    {
        new Dictionary<string, object> { ["gene"] = "TP53", ["count"] = 3 },
        new Dictionary<string, object> { ["gene"] = "MYC", ["count"] = 5 },
    }));
    // sum is Int|Float in the metadata, so it returns the JsonNode as it came.
    double sum = (double)session.Sum(new JsonArray(1, 2, 3))!;
    if (gc != 0.75) wrong.Add($"GcContent gave {gc}");
    if (length != 4) wrong.Add($"Len gave {length}");
    if (upper != "TP53") wrong.Add($"Upper gave {upper}");
    if (rna != new Rna("AUGGCC") || protein.Seq != "MA") wrong.Add($"Transcribe and Translate gave {rna}, {protein}");
    if (table.RowCount != 2 || string.Join(",", table.Columns) != "gene,count"
        || string.Join(",", table.Column("gene").Select(g => g!.GetValue<string>())) != "TP53,MYC")
        wrong.Add($"ToTable gave {table}");
    if (!table.Column<string>("gene").SequenceEqual(["TP53", "MYC"]) || table.Column<double>("count").Sum() != 8
        || table.Column<int>("count")[1] != 5 || table.Column<long?>("count")[0] != 3)
        wrong.Add("Column<T> of ToTable's table");
    var reads = new Table(["seq", "score"], [[new Dna("ACGT"), 1.5], [new Dna("GG"), null]]);
    if (reads.Column<Dna>("seq")[1] != new Dna("GG") || reads.Column<string>("seq")[0] != "ACGT"
        || reads.Column<double?>("score")[1] is not null || reads.Column<double?>("score")[0] != 1.5)
        wrong.Add("Column<T> of sequences and missing values");
    var missing = Assert.Throws(() => reads.Column<double>("score"));
    if (missing != "ReturnTypeError: column score, row 1 holds Nil, not Float") wrong.Add($"Column<double> over a missing value threw {missing}");
    if (sum != 6.0) wrong.Add($"Sum gave {sum}");
    var orf = session.FindOrfs(Wire.Dna("ATGGCCTAA"), 1)[0]!;
    if (Wire.Letters(orf["protein"]) != "MA" || Wire.Letters("ACGT") != "ACGT") wrong.Add("Wire.Letters");
    // The typed values go back in as they came out.
    if (session.Nrow(table) != 2 || session.Len(protein) != 2) wrong.Add("a Table or Protein passed back");
    if (Wire.From(new { seq = rna })!.ToJsonString() != "{\"seq\":{\"$rna\":\"AUGGCC\"}}") wrong.Add("Wire.From of an Rna");
    // The max of an empty column is nil, not the Float col_max promises.
    var thrown = Assert.Throws(() => session.ColMax(Wire.Table(["a"]), "a"));
    if (thrown != "ReturnTypeError: col_max returned Nil, not Float") wrong.Add($"ColMax of an empty column threw {thrown}");
    // A failed call throws its own error, as before.
    if (!Assert.Throws(() => session.Len(42)).StartsWith("TypeError: ")) wrong.Add("Len(42)");
    foreach (var w in wrong) Console.WriteLine($"  {w}");
    return Task.FromResult(wrong.Count == 0);
});
// .NET numbers keep their BioLang type: System.Text.Json writes a whole
// double as 2 (an Int) and cannot write NaN at all.
await Check("Host numbers keep their BioLang types", () =>
{
    using var session = new Session();
    var wrong = new List<string>();
    string? TypeOf(JsonNode? value)
    {
        var got = session.Call("type", value);
        return got.Ok ? got.Value?.GetValue<string>() : $"{got.ErrorKind}: {got.ErrorMessage}";
    }
    var expected = new (string What, JsonNode? Value, string Type)[]
    {
        ("JsonValue.Create(2.0)", JsonValue.Create(2.0), "Float"),
        ("(JsonNode)4.0", (JsonNode)4.0, "Float"),
        ("-0.0", JsonValue.Create(-0.0), "Float"),
        ("1e308", JsonValue.Create(1e308), "Float"),
        ("2f", JsonValue.Create(2f), "Float"),
        ("4m", JsonValue.Create(4m), "Float"),
        ("NaN", JsonValue.Create(double.NaN), "Float"),
        ("-Infinity", JsonValue.Create(double.NegativeInfinity), "Float"),
        ("2", JsonValue.Create(2), "Int"),
        ("2L", JsonValue.Create(2L), "Int"),
        ("5UL", JsonValue.Create(5UL), "Int"),
        ("Wire.From(2.0)", Wire.From(2.0), "Float"),
        ("Wire.From(4m)", Wire.From(4m), "Float"),
        ("Wire.From(NaN)", Wire.From(double.NaN), "Float"),
        ("Wire.From(Infinity)", Wire.From(double.PositiveInfinity), "Float"),
        ("Wire.From(2)", Wire.From(2), "Int"),
        ("2.0 from a result", session.Eval("2.0").Value, "Float"),
    };
    foreach (var (what, value, type) in expected)
    {
        if (TypeOf(value) is var got && got != type) wrong.Add($"{what} arrived as {got}");
    }
    // Inside lists and records too, and the values survive the trip.
    session.Set("xs", Wire.From(new[] { 1.0, 2.5, double.NaN, -0.0 })).ValueOrThrow();
    var types = session.Eval("xs |> map(|x| type(x))").Value?.ToJsonString();
    if (types != "[\"Float\",\"Float\",\"Float\",\"Float\"]") wrong.Add($"a double[] arrived as {types}");
    if (session.Eval("is_nan(xs[2]) and str(xs[3]) == \"-0.0\" and xs[0] == 1.0").Value?.GetValue<bool>() != true)
        wrong.Add($"a double[] arrived as {session.Eval("str(xs)").Value}");
    session.Set("r", Wire.From(new Dictionary<string, object> { ["n"] = 3.0, ["k"] = 3 })).ValueOrThrow();
    if (session.Eval("type(r.n) + type(r.k)").Value?.GetValue<string>() != "FloatInt") wrong.Add("a record's numbers");
    if (session.Get("xs").Value?[2]?.ToJsonString() != "{\"$float\":\"NaN\"}") wrong.Add("NaN came back as " + session.Get("xs").Value?[2]?.ToJsonString());
    // A ulong past long.MaxValue is no BioLang Int; it is refused, not sent as a Float.
    try
    {
        Wire.From(ulong.MaxValue);
        wrong.Add("Wire.From(ulong.MaxValue) did not throw");
    }
    catch (ArgumentException)
    {
    }
    var big = session.Call("type", JsonValue.Create(ulong.MaxValue));
    if (big.Ok || big.ErrorKind != "ArgumentError") wrong.Add($"ulong.MaxValue gave {big.Ok} {big.ErrorKind}");
    var bigSet = session.Set("x", new JsonArray(1, JsonValue.Create(9223372036854775808UL)));
    if (bigSet.Ok || bigSet.ErrorKind != "ArgumentError") wrong.Add("Set took ulong 2^63");
    foreach (var w in wrong) Console.WriteLine($"  {w}");
    return Task.FromResult(wrong.Count == 0);
});
// Wire.Set and Wire.Table take nodes that already sit in another tree.
await Check("Wire.Set and Wire.Table take nodes from an earlier result", () =>
{
    using var session = new Session();
    var wrong = new List<string>();
    var items = session.Eval("[1, 2.5, \"a\"]").Value!.AsArray();
    try
    {
        var set = Wire.Set(items[0], items[1], items[2], items[0]);
        var table = Wire.Table(["n", "s"], [items[0], items[2]], [items[1], items[2]]);
        if (session.Call("len", set).Value?.GetValue<long>() != 3) wrong.Add("the set");
        if (session.Call("nrow", table).Value?.GetValue<long>() != 2) wrong.Add("the table");
        if (session.Call("type", Wire.Set(items[1])).Value?.GetValue<string>() != "Set") wrong.Add("a Set");
        if (items.Count != 3 || items[0]?.Parent != items) wrong.Add("the result's own nodes moved");
        var one = JsonValue.Create(7);
        if (session.Call("len", Wire.Set(one, one)).Value?.GetValue<long>() != 1) wrong.Add("one node given twice");
    }
    catch (InvalidOperationException e)
    {
        wrong.Add(e.Message);
    }
    foreach (var w in wrong) Console.WriteLine($"  {w}");
    return Task.FromResult(wrong.Count == 0);
});
// Utf8JsonWriter refuses a text this long, so the SDK writes it in pieces.
// The pairs of surrogates here fall across the first piece's end.
await Check("A text longer than System.Text.Json writes goes both ways", () =>
{
    using var session = new Session();
    var head = "a" + string.Concat(Enumerable.Repeat("\U0001F9EC", 600_000)) + "\"\\\n";
    var text = head + new string('G', 167_000_000 - head.Length);
    session.Set("text", JsonValue.Create(text)).ValueOrThrow();
    return Task.FromResult(session.Get("text").Value?.GetValue<string>() == text);
});
await Check("A sequence of a whole chromosome's length goes both ways", () =>
{
    using var session = new Session();
    var bases = new string('A', 167_000_000) + "CG";
    return Task.FromResult(session.ReverseComplement(Wire.From(new Dna(bases))) is { } back
        && back["$dna"]?.GetValue<string>() is { } letters && letters.Length == bases.Length && letters.StartsWith("CGT"));
});
await Check("EvalAsync with a token already cancelled", async () =>
{
    using var session = new Session();
    var got = await session.EvalAsync(endless, new CancellationToken(true));
    return !got.Ok && got.ErrorKind == "Interrupted";
});
await Check("EvalAsync cancelled while running", async () =>
{
    using var session = new Session();
    using var cancel = new CancellationTokenSource(TimeSpan.FromMilliseconds(200));
    var got = await session.EvalAsync(endless, cancel.Token);
    return !got.Ok && got.ErrorKind == "Interrupted" && session.Eval("1 + 1").Value?.ToString() == "2";
});
await Check("EvalAsync cancelled the moment it starts, many times", async () =>
{
    using var session = new Session();
    for (var i = 0; i < 200; i++)
    {
        using var cancel = new CancellationTokenSource();
        var call = session.EvalAsync(endless, cancel.Token);
        cancel.Cancel();
        if ((await call).ErrorKind != "Interrupted") return false;
    }
    return true;
});
await Check("Cancelling a call waiting its turn leaves the running one alone", async () =>
{
    using var session = new Session();
    var first = Task.Run(() => session.Eval("let n = 0\nwhile n < 3000000 { n = n + 1 }\nn"));
    await Task.Delay(100);
    using var cancel = new CancellationTokenSource();
    var second = session.EvalAsync("1", cancel.Token);
    await Task.Delay(50);
    cancel.Cancel();
    var a = await first;
    var b = await second;
    if (!a.Ok) Console.WriteLine($"  the running call: {a.ErrorKind}: {a.ErrorMessage}");
    return a.Ok && b.ErrorKind == "Interrupted";
});
await Check("Dispose while a call is printing to OnOutput", async () =>
{
    for (var i = 0; i < 10; i++)
    {
        var session = new Session();
        var printed = 0;
        session.OnOutput(_ => Interlocked.Increment(ref printed));
        var call = Task.Run(() => session.Eval("let n = 0\nwhile n < 5000 { print(\".\")\nn = n + 1 }"));
        while (Volatile.Read(ref printed) == 0) await Task.Delay(1);
        session.Dispose();
        GC.Collect();
        GC.WaitForPendingFinalizers();
        GC.Collect();
        await call.ContinueWith(_ => { });
    }
    return true;
});

// Any package by name, and bundles registered from .NET.
await Check("A registered package is used by name, within what it declares", () =>
{
    using var session = new Session();
    var bundle = new JsonObject
    {
        ["schema"] = 1, ["name"] = "cs_calc", ["version"] = "0.1.0", ["capabilities"] = new JsonArray(),
        ["modules"] = new JsonObject
        {
            ["cs_calc"] = "import \"cs_calc/src/h\" as h\nfn twice(x) { h.dbl(x) }\nfn peek(p) { read_text(p) }\n",
            ["cs_calc/src/h"] = "fn dbl(x) { x * 2 }\n",
        },
    };
    var name = session.RegisterPackage(bundle.ToJsonString()).ValueOrThrow()?.GetValue<string>();
    var calc = session.Use("cs_calc");
    var twice = calc.Call("twice", JsonValue.Create(21))?.GetValue<long>();
    var functions = string.Join(",", calc.Functions().Order());
    var denied = Assert.Throws(() => calc.Call("peek", JsonValue.Create("Program.cs")));
    session.RegisterPackage("""{"schema":1,"name":"cs_calc","version":"0.2.0","modules":{"cs_calc":"fn twice(x) { x * 3 }"}}""").ValueOrThrow();
    var again = calc.Call("twice", JsonValue.Create(2))?.GetValue<long>();
    var newer = session.RegisterPackage("""{"schema":1,"name":"cs_new","version":"1","biolang":">=99","modules":{"cs_new":"1"}}""");
    var badName = false;
    try { session.Use("apis\" as x"); } catch (ArgumentException) { badName = true; }
    return Task.FromResult(name == "cs_calc" && twice == 42 && functions == "peek,twice"
        && denied.StartsWith("PermissionDenied") && again == 6
        && !newer.Ok && newer.ErrorKind == "PackageError" && badName);
});
foreach (var failure in failures)
{
    Console.WriteLine($"FAIL {failure}");
}
Console.WriteLine($"{steps - failures.Count} of {steps} steps passed");
return failures.Count == 0 ? 0 : 1;

static class Assert
{
    public static string Throws(Action run)
    {
        try { run(); } catch (BioLangException e) { return e.Message; }
        return "(no error)";
    }
}
