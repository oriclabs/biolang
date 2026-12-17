# Running BioLang scripts through the SDKs

Small programs, one per SDK that has no BioPython or Bioconductor of
its own to compare against: each runs a BioLang script in a session of that
SDK, writes what the script printed to stdout, and exits with 1 and the
error on stderr if it fails. `validate_sdks.py` runs the correctness tasks
(`../biolang/*.bl`) through them and compares the output with the Python
references.

| SDK | Run one script |
|---|---|
| .NET | `dotnet run -c Release --project dotnet -- script.bl` |
| Go | `go run ./go script.bl` |
| Dart | `dart run dart/bin/run_bl.dart script.bl` |
| Rust | `cargo run -p biolang --example run_bl -- script.bl` (from the repository root) |

`BIOLANG_LIBRARY` names the C library (`cargo build -p bl-ffi --release`
builds it in `target/release`). Dart can do without: its build hook builds
the library from this checkout. Rust needs no library: its runner is the
`biolang` crate's own example (`sdk/rust/examples/run_bl.rs`), which builds
the engine in.
