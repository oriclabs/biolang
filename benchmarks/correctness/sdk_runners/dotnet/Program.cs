// Runs a BioLang script through the .NET SDK and prints what it printed:
//
//   dotnet run -c Release --project benchmarks/correctness/sdk_runners/dotnet -- script.bl
//
// BIOLANG_LIBRARY names the C library; without it the usual search applies.

using System.Runtime.InteropServices;
using BioLang;

if (args.Length != 1)
{
    Console.Error.WriteLine("usage: RunBl <script.bl>");
    return 2;
}

var library = Environment.GetEnvironmentVariable("BIOLANG_LIBRARY");
if (!string.IsNullOrEmpty(library))
{
    var path = Path.GetFullPath(library);
    NativeLibrary.SetDllImportResolver(typeof(Session).Assembly, (name, _, _) =>
        name == "biolang" ? NativeLibrary.Load(path) : IntPtr.Zero);
}

var stdout = Console.OpenStandardOutput();
using var session = new Session();
session.OnOutput(text =>
{
    var bytes = System.Text.Encoding.UTF8.GetBytes(text);
    stdout.Write(bytes, 0, bytes.Length);
});
var result = session.Eval(File.ReadAllText(args[0]));
stdout.Flush();
if (!result.Ok)
{
    Console.Error.WriteLine($"{result.ErrorKind}: {result.ErrorMessage}");
    return 1;
}
return 0;
