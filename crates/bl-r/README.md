# biolang for R

The BioLang engine in R: call any of BioLang's builtins with R values, or
run BioLang code in a session. Vectors, lists, data frames and matrices go
in and come back as the same.

```r
library(biolang)

bl$gc_content(bl_dna("ATGCGC"))            # 0.666...
bl$reverse_complement(bl_dna("ATGC"))      # DNA GCAT
bl_call("mean", c(1, 2, 4.5))              # 2.5

counts <- data.frame(gene = c("TP53", "MYC", "EGFR"), count = c(120L, 45L, 300L))
bl_eval("counts |> filter(|r| r.count > 100)", bindings = list(counts = counts))

s <- bl_session()                          # variables and functions of its own
bl_eval("fn top(t, n) { t |> filter(|r| r.count > n) }", session = s)
bl_call("top", counts, 100L, session = s)
bl_close(s)
```

## Installing

The package is not on CRAN or R-universe yet. Until it is, download the
binary package for your system from the [latest release](https://github.com/oriclabs/biolang/releases/latest) and install the file:

```r
install.packages("biolang_<version>.zip", repos = NULL)    # Windows x64
install.packages("biolang_<version>.tgz", repos = NULL)    # macOS, Apple silicon
install.packages("biolang_<version>_R_x86_64-pc-linux-gnu.tar.gz", repos = NULL)  # Linux x86_64
```

The binaries are built for the R release that was current when BioLang's
release was made (4.5 for now). On anything else (an Intel Mac, Linux arm64,
another version of R), install the source package, which needs Rust, and
Rtools on Windows; it installs offline:

```r
install.packages("biolang_<version>.tar.gz", repos = NULL, type = "source")
```

The release's `sdk-checksums.sha256` lists each file's SHA-256.

## Values

| BioLang | R |
|---|---|
| nil | `NULL`; inside a vector or data frame, `NA` |
| Bool, Int, Float, Str | a logical, integer, double or character of length one |
| List | a vector when every element is the same kind of scalar, otherwise a list; a list of one scalar is `I(x)` |
| Record, Map | a named list |
| Table | a data frame |
| Matrix | a numeric matrix, with dimnames |
| DNA, RNA, Protein | `bl_dna()`, `bl_rna()`, `bl_protein()`: a string with a class |
| Set, Tuple | a vector or list of class `bl_set` or `bl_tuple` |
| anything else (streams, intervals, functions...) | a `bl_value`, which goes back to BioLang unchanged |

R has no scalars, so a vector of length one is sent as a single value; wrap
it in `I()` to send a list of one. A list of one comes back wrapped in `I()`
the same way, so it goes back as a list: a record holding a list of one
keeps it. An R integer (`5L`) is a BioLang Int and
a double (`5`) a Float. An Int outside R's 32-bit integers comes back as a
double. `NA` is nil, a factor is sent as its labels, and the names of an
atomic vector are dropped (a named list is a record). BioLang has no date
type, so a `Date`, `POSIXct`, `POSIXlt` or `difftime` is refused with an
`ArgumentError`; send dates as text with `format(x)`. Sequences are checked
as BioLang's `dna()` checks them. An R function cannot be passed in yet:
define the function in BioLang with `bl_eval()` and pass its name.

## Behaviour

- **Errors** are conditions of class `biolang_error`, with `$kind`
  (`NameError`, `TypeError`, `ArgumentError` for a value BioLang can't
  take, ...): `tryCatch(..., biolang_error = function(e) e$kind)`.
- **Printing** goes to the R console as it happens, so `sink()` and
  `capture.output()` see it. BioLang's warnings are R warnings.
- **Ctrl-C** (Esc in RGui) stops a running call with a `biolang_error` of
  kind `Interrupted`; the session stays usable.
- **Sessions** run on an engine thread of their own with the stack `bl run`
  has, so a deep recursion is an error and not a crash of R. The engine
  thread never calls R: what it prints is written from R's own thread.
- The functions take `session = NULL` for the shared session, which
  `bl$name(...)` also uses.

## Building

Rust (with Cargo) is needed; on Windows also Rtools and Rust's
`x86_64-pc-windows-gnu` target (`rustup target add x86_64-pc-windows-gnu`).

```sh
R CMD INSTALL crates/bl-r                    # release build: slow, once
BIOLANG_PROFILE=dev R CMD INSTALL crates/bl-r  # debug build, for working on it
Rscript crates/bl-r/tests/biolang.R
Rscript crates/bl-r/tests/conformance.R
```

`tests/conformance.R` runs the cases every BioLang SDK runs
(`sdk/conformance/cases.json`), converting them to R values and back.

The Rust code is built from the BioLang crates in this repository by
path, so the package installs from a checkout. For a source package that
installs anywhere Rust is, without the repository or network access:

```sh
node scripts/build-r-package.mjs target/r-package
R CMD INSTALL target/r-package/biolang_1.8.0.tar.gz
```

It copies in the engine crates the package needs and every crates.io
dependency (as `src/rust/vendor.tar.xz`), which makes it about 56 MB: too
large for CRAN's 5 MB limit, fine for R-universe or a GitHub release.

## Versions and where it runs

The package's version is the engine's. A binary package (`.zip` for Windows, `.tgz`
for macOS) is for the R minor version it was built with, 4.5 today. The source
package installs without network access wherever Rust is, and has been tested on
R 4.3 and 4.5.

**Only run scripts you trust.** A BioLang script can read and write files and use the network, as `bl run` can, and there is not yet a way to switch that off for one session. More in [the C interface's notes](https://github.com/oriclabs/biolang/blob/main/crates/bl-ffi/README.md#versions).
