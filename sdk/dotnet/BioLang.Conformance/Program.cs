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
        ("GcContent", session.GcContent(Wire.Dna("ATGCGC")), session.Call("gc_content", Wire.Dna("ATGCGC"))),
        ("GcContent with options", session.GcContent(Wire.Dna("GCNN"), new JsonObject { ["ambiguous"] = "count" }),
            session.Call("gc_content", Wire.Dna("GCNN"), new JsonObject { ["ambiguous"] = "count" })),
        ("Mean", session.Mean(new JsonArray(1, 2, 3, 4)), session.Call("mean", new JsonArray(1, 2, 3, 4))),
        ("Nrow", session.Nrow(counts()), session.Call("nrow", counts())),
        ("Select, variadic", session.Select(counts(), "gene"), session.Call("select", counts(), "gene")),
        ("Max, variadic", session.Max(3, 7, 5), session.Call("max", 3, 7, 5)),
        ("Head, optional left out", session.Head(new JsonArray(1, 2, 3, 4, 5, 6)), session.Call("head", new JsonArray(1, 2, 3, 4, 5, 6))),
        ("Head, optional given", session.Head(new JsonArray(1, 2, 3), 2), session.Call("head", new JsonArray(1, 2, 3), 2)),
        ("SetBuiltin, renamed", session.SetBuiltin(new JsonArray("a", "b", "a")), session.Call("set", new JsonArray("a", "b", "a"))),
    };
    var wrong = same.Where(s => !s.Call.Ok || !JsonNode.DeepEquals(s.Method, s.Call.Value)).Select(s => s.What).ToList();
    if (session.GcContent(Wire.Dna("GCNN"))?.GetValue<double>() != 1.0) wrong.Add("GcContent without options");
    if (session.GcContent(Wire.Dna("GCNN"), new JsonObject { ["ambiguous"] = "count" })?.GetValue<double>() != 0.5) wrong.Add("GcContent with options");
    // A node passed to two calls: Call must not keep it.
    var reused = Wire.Dna("ATGC");
    if (session.Len(reused)?.GetValue<long>() != 4 || session.Len(reused)?.GetValue<long>() != 4) wrong.Add("reused node");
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
