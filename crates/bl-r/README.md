# biolang for R

The BioLang bioinformatics engine for R: sequences, file formats, intervals,
statistics, plots and public databases, called as `bl$name()`. Vectors,
lists, data frames and matrices go in and come back as the same. There is
one package to install, with the engine compiled in.

## Install

From [R-universe](https://oriclabs.r-universe.dev), which has binaries for
Windows, macOS and Linux and the current R versions:

```r
install.packages("biolang", repos = c("https://oriclabs.r-universe.dev", "https://cloud.r-project.org"))
```

Each [GitHub release](https://github.com/oriclabs/biolang/releases/latest) also carries binary packages for one R
version (4.6 for now) and the source package, with their SHA-256 in
`sdk-checksums.sha256`:

```r
install.packages("biolang_<version>.zip", repos = NULL)    # Windows x64
install.packages("biolang_<version>.tgz", repos = NULL)    # macOS, Apple silicon
install.packages("biolang_<version>_R_x86_64-pc-linux-gnu.tar.gz", repos = NULL)  # Linux x86_64
install.packages("biolang_<version>.tar.gz", repos = NULL, type = "source")       # anywhere; needs Rust
```

- A binary package (`.zip` for Windows, `.tgz` for macOS) is for the R minor
  version it was built with, 4.6 today.
- The source package installs without network access wherever Rust is, and
  has been tested on R 4.3 and 4.5.
- The package's version is the engine's.

## A first example

```r
library(biolang)

# Step 1: a DNA sequence
seq <- bl_dna("ATGCGATCGATCGATCG")
cat(sprintf("sequence %s\n", seq))              # sequence ATGCGATCGATCGATCG
cat(sprintf("length %d\n", bl$len(seq)))        # length 17
cat(sprintf("type %s\n", bl$type(seq)))         # type DNA

# Step 2: base composition and GC content
counts <- bl$base_counts(seq)                 # a named list
cat(sprintf("base_counts A %d C %d G %d T %d\n", counts$A, counts$C, counts$G, counts$T))
# base_counts A 4 C 4 G 5 T 4
gc <- bl$gc_content(seq)
cat(sprintf("gc_content %.4f\n", gc))           # gc_content 0.5294
cat(sprintf("at_content %.4f\n", 1 - gc))       # at_content 0.4706
```

The tutorial goes on from here: [Hello genomics in R](https://learn.biolang.dev/tutorials/hello-genomics/?language=r).

## Documentation

- **Guide:** [R SDK](https://biolang.dev/docs/tools/r)
- **API:** [R API reference](https://biolang.dev/docs/tools/r-api)
- **Every function:** [R builtins](https://biolang.dev/docs/tools/r-builtins)
- **Tutorials:** [Real analyses, shown in R](https://learn.biolang.dev/tutorials/hello-genomics/?language=r), and [all tutorials](https://learn.biolang.dev/tutorials/)
- **Examples:** [R samples](https://github.com/oriclabs/biolang-samples/tree/main/r)
- **Help:** [Questions and bug reports](https://github.com/oriclabs/biolang/issues)

## What is in it

- Every BioLang builtin as an R function: `bl$gc_content()`, `bl$ttest()`,
  `bl$diff_expr()`.
- Sequences as `bl_dna()`, `bl_rna()` and `bl_protein()`, checked as
  BioLang checks them.
- Data frames in and out as Tables, matrices with their dimnames, and `NA`
  as nil.
- Variants, intervals and streams kept as `bl_value`s that go back to
  BioLang unchanged.
- Sessions that run BioLang code with `bl_eval()`, and errors as R
  conditions.

It cannot take an R function as an argument yet: define the function in
BioLang with `bl_eval()` and pass its name.

## On this page

- [Help](#help)
- [Values](#values)
- [Running BioLang code](#running-biolang-code)
- [Behaviour](#behaviour)
- [Only run scripts you trust](#only-run-scripts-you-trust)
- [Building from source](#building-from-source)
- [Licence](#licence)

## Help

```r
bl_help("align")      # its signature, what it does and an example
bl_help("phred")      # the functions about Phred scores
```

Settings a function takes as a record are a named list:
`bl$align(a, b, list(gap_open = -5L))`.

## Values

A data frame goes in as a Table and comes back as a data frame:

```r
# Which genes changed? Two controls, two treated.
cpm <- data.frame(
  gene = c("TP53", "MYC", "EGFR"),
  ctrl_1 = c(120, 45, 300), ctrl_2 = c(131, 48, 291),
  drug_1 = c(262, 46, 305), drug_2 = c(251, 43, 298)
)
# Group labels are whole numbers: 0L and 1L, not 0 and 1.
result <- bl$diff_expr(cpm, c(0L, 0L, 1L, 1L))
print(result[c("gene", "log2fc", "padj")], digits = 3)
#   gene  log2fc   padj
# 1 TP53  1.0254 0.0105
# 2  MYC -0.0621 0.4453
# 3 EGFR  0.0289 0.4453
```

| BioLang | R |
|---|---|
| nil | `NULL`; inside a vector or data frame, `NA` |
| Bool, Int, Float, Str | a logical, integer, double or character of length one |
| List | a vector when every element is the same kind of scalar, otherwise a list; a list of one scalar is `I(x)` |
| Record, Map | a named list (an empty one is `named list()`) |
| Table | a data frame |
| Matrix | a numeric matrix, with dimnames |
| DNA, RNA, Protein | `bl_dna()`, `bl_rna()`, `bl_protein()`: a string with a class |
| Set, Tuple | a vector or list of class `bl_set` or `bl_tuple` |
| anything else (streams, intervals, functions...) | a `bl_value`, which goes back to BioLang unchanged |

R has no scalars, so a vector of length one is sent as a single value; wrap
it in `I()` to send a list of one. A list of one comes back wrapped in `I()`
the same way, so it goes back as a list: a record holding a list of one
keeps it. An R integer (`5L`) is a BioLang Int and
a double (`5`) a Float, except that a single whole number given to a function
(`bl$head(x, 2)`) is an Int, so counts need no `L`. An Int outside R's 32-bit integers comes back as a
double. `NA` is nil, a factor is sent as its labels, and the names of an
atomic vector are dropped (a named list is a record). BioLang has no date
type, so a `Date`, `POSIXct`, `POSIXlt` or `difftime` is refused with an
`ArgumentError`; send dates as text with `format(x)`. Sequences are checked
as BioLang's `dna()` checks them. An R function cannot be passed in yet:
define the function in BioLang with `bl_eval()` and pass its name.

## Running BioLang code

You don't need this to use the functions above. A session keeps variables
and functions of its own, and `bl_eval()` runs BioLang code in it:

```r
counts <- data.frame(gene = c("TP53", "MYC"), count = c(120L, 45L))

s <- bl_session()
bl_eval("fn top(t, n) { t |> filter(|r| r.count > n) }", session = s)
bl_call("top", counts, 100L, session = s)
bl_close(s)
```

## Behaviour

- **Errors** are conditions of class `biolang_error`, with `$kind`
  (`NameError`, `TypeError`, `ArgumentError` for a value BioLang can't
  take, ...): `tryCatch(..., biolang_error = function(e) e$kind)`.
- **Printing** goes to the R console as it happens, so `sink()` and
  `capture.output()` see it. BioLang's warnings are R warnings.
- **Ctrl-C** (Esc in RGui) stops a running call with a `biolang_error` of
  kind `Interrupted`; the session stays usable.
- **Memory**: work that does not fit is a `biolang_error` of kind
  `MemoryError`, and R goes on. Go through a large file as a stream
  (`bl$fastq(path)`), and bring back only what you need of it. R's longest
  text is 2,147,483,647 characters.
- **Sessions** run on an engine thread of their own with the stack `bl run`
  has, so a deep recursion is an error and not a crash of R. The engine
  thread never calls R: what it prints is written from R's own thread.
- The functions take `session = NULL` for the shared session, which
  `bl$name(...)` also uses.

## Only run scripts you trust

A BioLang script can read and write files and use the network, as `bl run`
can, and there is not yet a way to switch that off for one session. More in
[the C interface's notes](https://github.com/oriclabs/biolang/blob/main/crates/bl-ffi/README.md#only-run-scripts-you-trust).

## Building from source

For working on the package itself, in a checkout of
[the BioLang repository](https://github.com/oriclabs/biolang). Rust (with
Cargo) is needed; on Windows also Rtools and Rust's `x86_64-pc-windows-gnu`
target (`rustup target add x86_64-pc-windows-gnu`).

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
R CMD INSTALL target/r-package/biolang_1.9.2.tar.gz
```

It copies in the engine crates the package needs and every crates.io
dependency (as `src/rust/vendor.tar.xz`), which makes it about 56 MB: too
large for CRAN's 5 MB limit, fine for R-universe or a GitHub release.

## Licence

MIT (`MIT + file LICENSE`). The package also carries
`THIRD_PARTY_NOTICES.md`, for code adapted from other projects, and
`THIRD_PARTY_LICENSES.txt`, the licences of the Rust crates compiled into it.
