# Downloads

Everything BioLang publishes, and where to get it. The file links always give the newest
release. Earlier versions, and what changed in each, are on the
[releases page](https://github.com/oriclabs/biolang/releases).

## The `bl` command

Runs scripts and notebooks. Each download also has the language server, the file converter and
the bundled packages.

| System | Download |
|---|---|
| Windows (x64) | [`biolang-windows-x86_64.zip`](https://github.com/oriclabs/biolang/releases/latest/download/biolang-windows-x86_64.zip) |
| macOS, Apple silicon | [`biolang-macos-aarch64.tar.gz`](https://github.com/oriclabs/biolang/releases/latest/download/biolang-macos-aarch64.tar.gz) |
| macOS, Intel | [`biolang-macos-x86_64.tar.gz`](https://github.com/oriclabs/biolang/releases/latest/download/biolang-macos-x86_64.tar.gz) |
| Linux (x64) | [`biolang-linux-x86_64.tar.gz`](https://github.com/oriclabs/biolang/releases/latest/download/biolang-linux-x86_64.tar.gz) |
| Linux (ARM64) | [`biolang-linux-aarch64.tar.gz`](https://github.com/oriclabs/biolang/releases/latest/download/biolang-linux-aarch64.tar.gz) |

Linux needs glibc 2.28 or later. The [installers](install.md) pick the right file, check it and
put `bl` on your path.

## Packages for other languages

Each package has the same engine inside, so you do not need `bl` as well.

| Language | Install | Package page | Guide |
|---|---|---|---|
| Python 3.9+ | `pip install biolang` | [PyPI](https://pypi.org/project/biolang/) | [Python](https://biolang.dev/docs/tools/python.html) |
| R | See below | [R-universe](https://oriclabs.r-universe.dev/biolang) | [R](https://biolang.dev/docs/tools/r.html) |
| JavaScript | `npm install biolang` | [npm](https://www.npmjs.com/package/biolang) | [JavaScript](https://biolang.dev/docs/tools/javascript.html) |
| .NET 8+ | `dotnet add package BioLang` | [NuGet](https://www.nuget.org/packages/BioLang) | [.NET](https://biolang.dev/docs/tools/dotnet.html) |
| Dart | `dart pub add biolang` | [pub.dev](https://pub.dev/packages/biolang) | [Dart](https://biolang.dev/docs/tools/dart.html) |
| Flutter | `flutter pub add biolang` | [pub.dev](https://pub.dev/packages/biolang) | [Dart](https://biolang.dev/docs/tools/dart.html) |
| React Native | `npm install @biolang/react-native` | [npm](https://www.npmjs.com/package/@biolang/react-native) | [README](../sdk/react-native/README.md) |
| Go | `go get github.com/oriclabs/biolang/sdk/go`, and the C library | [pkg.go.dev](https://pkg.go.dev/github.com/oriclabs/biolang/sdk/go) | [Go](https://biolang.dev/docs/tools/go.html) |
| Rust 1.90+ | `cargo add biolang` | [crates.io](https://crates.io/crates/biolang) | [README](../sdk/rust/README.md), [docs.rs](https://docs.rs/biolang) |
| C, and anything that can call it | The C library | | [C](https://biolang.dev/docs/tools/c.html) |

In R:

```r
install.packages("biolang", repos = c("https://oriclabs.r-universe.dev", "https://cloud.r-project.org"))
```

## The C library

For C, Go and any other language that can call C. Each file has the library and its header.

| System | Download |
|---|---|
| Windows (x64) | [`biolang-c-windows-x64.zip`](https://github.com/oriclabs/biolang/releases/latest/download/biolang-c-windows-x64.zip) |
| macOS, Apple silicon | [`biolang-c-macos-arm64.tar.gz`](https://github.com/oriclabs/biolang/releases/latest/download/biolang-c-macos-arm64.tar.gz) |
| macOS, Intel | [`biolang-c-macos-x64.tar.gz`](https://github.com/oriclabs/biolang/releases/latest/download/biolang-c-macos-x64.tar.gz) |
| Linux (x64) | [`biolang-c-linux-x64.tar.gz`](https://github.com/oriclabs/biolang/releases/latest/download/biolang-c-linux-x64.tar.gz) |
| Linux (ARM64) | [`biolang-c-linux-arm64.tar.gz`](https://github.com/oriclabs/biolang/releases/latest/download/biolang-c-linux-arm64.tar.gz) |
| Android | [`biolang-c-android.tar.gz`](https://github.com/oriclabs/biolang/releases/latest/download/biolang-c-android.tar.gz) |
| iOS | [`biolang-c-ios.tar.gz`](https://github.com/oriclabs/biolang/releases/latest/download/biolang-c-ios.tar.gz) |
| iOS, for Xcode | [`BioLang.xcframework.zip`](https://github.com/oriclabs/biolang/releases/latest/download/BioLang.xcframework.zip) |

## Without a package registry

The [latest release](https://github.com/oriclabs/biolang/releases/latest) also has the Python,
R and .NET packages as files. [Installing BioLang](install.md#packages-for-other-languages) says
which file is for which system.

## Checking a download

[`checksums.sha256`](https://github.com/oriclabs/biolang/releases/latest/download/checksums.sha256) lists the SHA-256 of the `bl` downloads, and
[`sdk-checksums.sha256`](https://github.com/oriclabs/biolang/releases/latest/download/sdk-checksums.sha256) those of everything else.

```bash
sha256sum -c --ignore-missing checksums.sha256
sha256sum -c --ignore-missing sdk-checksums.sha256
```
