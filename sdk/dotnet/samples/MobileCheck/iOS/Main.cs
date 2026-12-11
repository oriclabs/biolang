using Foundation;

namespace MobileCheck;

public static class Application
{
    // Runs the check, leaves the report in the app's Documents folder (CI
    // reads it with `xcrun simctl get_app_container`) and on stdout, and exits.
    static void Main(string[] args)
    {
        var report = Check.Run();
        // The Documents folder as iOS names it. (Using Microsoft.iOS.dll also
        // keeps it in a trimmed app: Native AOT's registrar step fails with
        // "No platform assembly!" when nothing does, dotnet/macios#24447.)
        var documents = NSFileManager.DefaultManager
            .GetUrls(NSSearchPathDirectory.DocumentDirectory, NSSearchPathDomain.User)[0].Path!;
        Directory.CreateDirectory(documents);
        File.WriteAllText(Path.Combine(documents, "biolang-check.txt"), report);
        Console.WriteLine(report);
        Environment.Exit(report.StartsWith("PASS", StringComparison.Ordinal) ? 0 : 1);
    }
}
