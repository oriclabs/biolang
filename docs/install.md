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

Needs Rust 1.82 or newer.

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

### Verify downloads

```bash
sha256sum -c checksums.sha256
```

---

[Back to the README](../README.md)
