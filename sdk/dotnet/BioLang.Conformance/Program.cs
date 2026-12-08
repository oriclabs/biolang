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
        index++;
        steps++;
    }
}

foreach (var failure in failures)
{
    Console.WriteLine($"FAIL {failure}");
}
Console.WriteLine($"{steps - failures.Count} of {steps} steps passed");
return failures.Count == 0 ? 0 : 1;
