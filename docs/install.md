# Installing BioLang

The one-line installer, the release archives, building from source, and how to check a download.

## One line

```bash
# Linux and macOS
curl -fsSL https://biolang.dev/install.sh | sh
```

```powershell
# Windows
iwr -useb https://biolang.dev/install.ps1 | iex
```

Both detect your platform, verify the download against the `checksums.sha256`
published with the release, and install `bl` and `bl-lsp`. Set
`BIOLANG_INSTALL_DIR` to choose where they go — it defaults to `/usr/local/bin`
on Linux and macOS, and `%LOCALAPPDATA%\Programs\BioLang\bin` on Windows, which
needs no administrator rights.

## From releases

Pre-built binaries for every tagged release are on the
[Releases](https://github.com/oriclabs/biolang/releases) page, for Linux
(x86_64, aarch64), macOS (x86_64, Apple Silicon) and Windows (x86_64).

```bash
# Linux x86_64
curl -L https://github.com/oriclabs/biolang/releases/latest/download/biolang-linux-x86_64.tar.gz | tar xz
sudo mv bl /usr/local/bin/

# macOS (Apple Silicon)
curl -L https://github.com/oriclabs/biolang/releases/latest/download/biolang-macos-aarch64.tar.gz | tar xz
sudo mv bl /usr/local/bin/
```

```powershell
# Windows
Invoke-WebRequest -Uri https://github.com/oriclabs/biolang/releases/latest/download/biolang-windows-x86_64.zip -OutFile biolang.zip
Expand-Archive biolang.zip -DestinationPath .
```

## From source

Needs Rust 1.90 or newer.

```bash
cargo install --git https://github.com/oriclabs/biolang bl-cli
```

Or from a clone, which is what you want if you intend to change anything:

```bash
git clone https://github.com/oriclabs/biolang.git
cd biolang
cargo install --path crates/bl-cli
```

The lightweight converter ships in the release archives beside `bl`, and can
also be built from the same source checkout. It stays a separate executable:

```bash
cargo install --path crates/bl-convert
bl-convert formats
# With both executables present, this delegates to bl-convert:
bl convert input.vcf output.bed
```

## What a release contains

Pre-built binaries are published on every tagged release for 5 platforms:

| Platform | Archive |
|---|---|
| Linux x86_64 | `biolang-linux-x86_64.tar.gz` |
| Linux ARM64 | `biolang-linux-aarch64.tar.gz` |
| macOS x86_64 | `biolang-macos-x86_64.tar.gz` |
| macOS ARM (Apple Silicon) | `biolang-macos-aarch64.tar.gz` |
| Windows x86_64 | `biolang-windows-x86_64.zip` |

Download from [Releases](https://github.com/oriclabs/biolang/releases).

Each archive contains:
- **`bl`** -- main CLI: run scripts, interactive REPL, manage plugins
- **`bl-lsp`** -- language server for editor integration (VS Code, Neovim, etc.)
- **`bl-convert`** -- optional format converter and external-tool runner, which
  is also what `bl convert ...` delegates to
- **`packages/`** -- the bundled BioLang packages, so `import "statistics"`
  resolves without a checkout

`checksums.sha256` is published alongside the archives.

Releases are built automatically via GitHub Actions when a version tag is pushed:

```bash
git tag v0.1.0
git push origin v0.1.0
# CI builds the binaries for all 5 platforms and creates a GitHub Release
```

### Packages for other languages

From 1.9.0, releases also carry the packages for other languages. Most people
install them from PyPI, R-universe, NuGet, npm or pub.dev instead; these files
are for installing without a registry:

| For | Files |
|---|---|
| Python 3.9+ | `biolang-<version>-cp39-abi3-<platform>.whl`, and the source package `biolang-<version>.tar.gz` |
| R | `biolang_<version>.zip` (Windows), `biolang_<version>.tgz` (macOS, Apple silicon), `biolang_<version>_R_x86_64-pc-linux-gnu.tar.gz` (Linux), and the source package `biolang_<version>.tar.gz` |
| .NET 8+ | `BioLang.<version>.nupkg` and `BioLang.Native.<platform>.<version>.nupkg` (win-x64, linux-x64, linux-arm64, osx-x64, osx-arm64, android, ios); install `BioLang` with the folder as a source |
| Go, Dart, C | `biolang-c-<platform>.tar.gz` (`.zip` for Windows), `biolang-c-android.tar.gz`, `biolang-c-ios.tar.gz`: the C library and header |

`sdk-checksums.sha256` lists their checksums. How to install each:
[BioLang from Python, R and other languages](../books/language/src/ch00c-from-other-languages.md).

### Verify downloads

```bash
sha256sum -c checksums.sha256
sha256sum -c --ignore-missing sdk-checksums.sha256   # for the packages you downloaded
```

## Behind a proxy

Every request `bl` makes (API builtins, `http_get`, `read_csv` of a URL,
`bl update`, `bl data`, remote scripts) uses the same settings, read from the
environment in lower or upper case. They are read once, at the first request,
so a program using an SDK sets them before that:

| Variable | Used for |
|---|---|
| `https_proxy` | `https://` addresses; if unset, `all_proxy`, then `http_proxy` |
| `http_proxy` | `http://` addresses; if unset, `all_proxy` |
| `no_proxy` | hosts reached directly, separated by commas |

The proxy itself must be an `http://` address (`http://user:pass@host:port`
works). A `socks5://` or `https://` proxy is not supported: `bl` warns once
and tries the next variable.

In `no_proxy`, `example.org` and `.example.org` both cover `example.org` and
every name under it; `host:8080` covers one port; IP addresses and blocks such
as `10.0.0.0/8` are accepted; `*` means every host. `localhost`, `127.0.0.1`
and `::1` are always reached directly.

HTTPS trusts the Mozilla roots built into `bl` and the operating system's
certificate store, so a proxy that inspects TLS works once its certificate is
installed in the system. To trust a certificate without installing it, point
`SSL_CERT_FILE` at a PEM file holding it (or `SSL_CERT_DIR` at a folder of
them); either is then read in place of the system store, beside the built-in
roots.

---

[Back to the README](../README.md)
