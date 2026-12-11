using System.Text.Json.Nodes;
using BioLang;

namespace MobileCheck;

/// <summary>
/// What the iOS and Android check apps run: a few calls through the BioLang
/// package as an app gets it from NuGet, each compared with its known
/// answer. The first word of the report is PASS or FAIL.
/// </summary>
public static class Check
{
    public static string Run()
    {
        var lines = new List<string>();
        var ok = true;
        void Expect(string what, bool passed, string detail)
        {
            ok &= passed;
            lines.Add($"{(passed ? "ok" : "WRONG")} {what}: {detail}");
        }
        try
        {
            using var session = new Session();
            lines.Add($"BioLang {Session.EngineVersion}");

            var gc = session.GcContent(Wire.Dna("ATGCGC"));
            Expect("gc_content", Math.Abs(gc - 2.0 / 3.0) < 1e-12, gc.ToString("R"));

            var adjusted = session.Eval("import \"statistics\" as stat\nstat.bonferroni([0.01, 0.02])")
                .ValueOrThrow()?.ToJsonString();
            Expect("bonferroni", adjusted == "[0.02,0.04]", adjusted ?? "null");

            var reversed = session.Call("reverse_complement", Wire.Dna("ATGCCA")).ValueOrThrow()?.ToJsonString();
            Expect("reverse_complement", reversed == "{\"$dna\":\"TGGCAT\"}", reversed ?? "null");

            // A value the session keeps goes back by its handle, until it is released.
            var variant = session.Eval("variant(\"chr1\", 100, \"A\", \"G\")").ValueOrThrow();
            var snp = session.Call("is_snp", variant).ValueOrThrow()?.ToJsonString();
            var released = session.Release(variant!["$handle"]!.GetValue<ulong>());
            var gone = session.Call("is_snp", variant);
            Expect("a value handle", snp == "true" && released.Ok && gone.ErrorKind == "ArgumentError", $"{snp} {released.Ok} {gone.ErrorKind}");

            // Printing comes back through a callback from native code.
            var printed = new List<string>();
            session.OnOutput(printed.Add);
            session.Eval("println(\"from the engine\")").ValueOrThrow();
            session.OnOutput(null);
            Expect("OnOutput", string.Concat(printed) == "from the engine\n", JsonValue.Create(string.Concat(printed))!.ToJsonString());

            var failed = session.Eval("1 + nope");
            Expect("an error", !failed.Ok && failed.ErrorKind == "NameError", $"{failed.ErrorKind}");
        }
        catch (Exception e)
        {
            ok = false;
            lines.Add($"threw {e}");
        }
        return $"{(ok ? "PASS" : "FAIL")}\n{string.Join("\n", lines)}\n";
    }
}
