namespace MobileCheck;

public static class Application
{
    // Runs the check, leaves the report in the app's Documents folder (CI
    // reads it with `xcrun simctl get_app_container`) and on stdout, and exits.
    static void Main(string[] args)
    {
        var report = Check.Run();
        var documents = Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments);
        Directory.CreateDirectory(documents);
        File.WriteAllText(Path.Combine(documents, "biolang-check.txt"), report);
        Console.WriteLine(report);
        Environment.Exit(report.StartsWith("PASS", StringComparison.Ordinal) ? 0 : 1);
    }
}
