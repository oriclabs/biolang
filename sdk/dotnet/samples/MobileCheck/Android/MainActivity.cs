using Android.Util;

namespace MobileCheck;

[Activity(Label = "BioLang check", MainLauncher = true)]
public class MainActivity : Activity
{
    protected override void OnCreate(Bundle? savedInstanceState)
    {
        base.OnCreate(savedInstanceState);
        var report = Check.Run();
        foreach (var line in report.TrimEnd().Split('\n'))
        {
            Log.Info("BioLangCheck", line);
        }
        SetContentView(new TextView(this) { Text = report });
    }
}
