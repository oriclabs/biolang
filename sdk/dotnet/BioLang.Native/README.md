# BioLang.Native

The native library of the BioLang engine for one platform. Install the
[BioLang](https://www.nuget.org/packages/BioLang) package instead:

```sh
dotnet add package BioLang
```

BioLang depends on the native packages the app's target framework can use,
all of the same version:

| App's target framework | Native packages |
|---|---|
| `net8.0` and later (console, ASP.NET, libraries) | `win-x64`, `linux-x64`, `linux-arm64`, `osx-x64`, `osx-arm64` |
| `net8.0-windows` (WPF, WinForms, WinUI, MAUI on Windows) | `win-x64` |
| `net8.0-macos` | `osx-x64`, `osx-arm64` |
| `net8.0-android` (.NET for Android, MAUI) | `android`: arm64-v8a, armeabi-v7a, x86_64 |
| `net8.0-ios` (.NET for iOS, MAUI) | `ios`: a static XCFramework linked into the app |

https://biolang.dev
