# BioLang from Python, R and Other Languages

The previous chapter is about writing BioLang if you know R or Python. This
one goes the other way: you keep your Python or R project, and call BioLang
from it — one builtin, or a function you wrote in BioLang. There are
packages for Python, R, Go, .NET, Dart and Rust, and a C interface for everything
else. They all contain the same engine as `bl`, so a script gives the same
answers wherever it runs.

Which to reach for:

- **The whole analysis in BioLang:** run it with `bl run`.
- **An existing Python or R project that needs a few things BioLang does
  well** (sequences, intervals, file formats, bio APIs): use the package.
- **A BioLang script that needs one thing from Python or R:** use `py()` and
  `r()`, from the previous chapter.

## Installing

**Python 3.9 or later**, from PyPI:

```bash
pip install biolang
```

Wheels cover Windows, Linux (x86_64 and aarch64) and macOS; anywhere else
pip builds it from source, which needs Rust.

**R**, from R-universe, which has binaries for Windows, macOS and Linux:

```r
install.packages("biolang", repos = c("https://oriclabs.r-universe.dev", "https://cloud.r-project.org"))
```

Every
[GitHub release](https://github.com/oriclabs/biolang/releases/latest) also
carries the wheels, the R packages and the source packages as files, with
their SHA-256 checksums in `sdk-checksums.sha256`, for installing without a
registry.

## Calling a builtin

Every builtin is a function of the package, and a sequence's builtins are
its methods in Python:

```python
import biolang as bl

seq = bl.DNA("ATGGCCATTGTAATGGGCCGCTGA")
bl.gc_content(seq)     # 0.5416666666666666
seq.translate()        # Protein("MAIVMGR")
```

```r
library(biolang)

seq <- bl_dna("ATGGCCATTGTAATGGGCCGCTGA")
bl$gc_content(seq)     # 0.5416667
bl$translate(seq)      # Protein MAIVMGR
```

## Running BioLang code

A session keeps its variables and functions between calls. Define a
function in BioLang, then call it with your own data:

```python
import pandas as pd

counts = pd.DataFrame({
    "gene": ["TP53", "MYC", "EGFR", "KRAS"],
    "control": [120, 45, 300, 80],
    "treated": [260, 40, 310, 20],
})

with bl.Session() as s:
    s["counts"] = counts
    s.eval("""
        fn changed(t, min_fold) {
            t |> mutate("fold", |r| r.treated / r.control)
              |> filter(|r| r.fold >= min_fold or r.fold <= 1.0 / min_fold)
        }
    """)
    s.call("changed", s["counts"], 2.0).to_pandas()
#    gene  control  treated      fold
# 0  TP53      120      260  2.166667
# 1  KRAS       80       20  0.250000
```

```r
counts <- data.frame(
  gene = c("TP53", "MYC", "EGFR", "KRAS"),
  control = c(120L, 45L, 300L, 80L),
  treated = c(260L, 40L, 310L, 20L)
)

s <- bl_session()
bl_eval('
  fn changed(t, min_fold) {
    t |> mutate("fold", |r| r.treated / r.control)
      |> filter(|r| r.fold >= min_fold or r.fold <= 1.0 / min_fold)
  }
', session = s)
bl_call("changed", counts, 2, session = s)
#   gene control treated     fold
# 1 TP53     120     260 2.166667
# 2 KRAS      80      20 0.250000
bl_close(s)
```

`bl.eval()` and `bl_eval()` without a session use one shared session.

## Values

Values are converted on the way in and on the way out:

| BioLang | Python | R |
|---|---|---|
| nil | `None` | `NULL`; `NA` inside a vector or data frame |
| Bool, Int, Float, Str | `bool`, `int`, `float`, `str` | a vector of length one |
| List | `list` | a vector, or a list when the elements differ |
| Record | `dict` | a named list |
| Table | `bl.Table` (`.to_pandas()`, `.to_polars()`, `.to_arrow()`) | a data frame |
| Matrix | `bl.Matrix` (`.to_numpy()`) | a numeric matrix |
| DNA, RNA, Protein | `bl.DNA`, `bl.RNA`, `bl.Protein` | `bl_dna()`, `bl_rna()`, `bl_protein()` |

pandas, polars and Arrow tables all go in as Tables. In R, `5L` is an Int
and `5` a Float, and `I(x)` sends a list of one instead of a single value.
Anything with no equivalent (a stream, an interval, a function) comes back
as a handle that you can pass back to BioLang unchanged. You can't pass a
Python or R function in yet: define the function in BioLang and call it by
name, as above.

## Errors and interrupts

A BioLang error is a Python exception or an R condition, and says what kind
of error it was:

```python
try:
    bl.gc_content(42)
except bl.BioLangError as e:
    e.kind             # "TypeError"
```

```r
tryCatch(bl$gc_content(42), biolang_error = function(e) e$kind)   # "TypeError"
```

Ctrl-C stops a long call, and the session stays usable. What a script prints
goes where Python's or R's own printing goes, so it shows in Jupyter and
RStudio.

## BioLang cells in Jupyter

In a notebook with a Python kernel, load the extension once:

```text
%load_ext biolang
```

A cell that starts with `%%biolang` is then BioLang. `-i` gives it Python
variables and `-o` makes its variables Python ones:

```text
%%biolang -i counts -o changed
let changed = counts
    |> mutate("fold", |r| r.treated / r.control)
    |> filter(|r| r.fold >= 2.0 or r.fold <= 0.5)
plot(changed, {type: "bar", x: "gene", y: "fold"})
```

The value of the last expression is the cell's output: a plot is a picture and
a table is a table. Here `changed.to_pandas()` in the next Python cell gives a
DataFrame. The cells share one session, so a function defined in one can be
used in the next; `%%biolang --reset` starts with an empty one. On one line,
`n = %biolang nrow(changed)` gives the value to Python.

## Other languages

- **Go**, **.NET** and **Dart/Flutter** have packages of their own, with
  sessions, values and errors like the ones above.
- **Rust** has the `biolang` crate, which compiles the engine into the
  program and calls it directly, with a typed method for every builtin.
- **C**: the C interface is what Go, .NET and Dart use, and works from any
  language that can call C.

Each one's README says how to install it from a release and use it:
[Python](https://github.com/oriclabs/biolang/blob/main/crates/bl-py/README.md),
[R](https://github.com/oriclabs/biolang/blob/main/crates/bl-r/README.md),
[Go](https://github.com/oriclabs/biolang/blob/main/sdk/go/README.md),
[.NET](https://github.com/oriclabs/biolang/blob/main/sdk/dotnet/BioLang/README.md),
[Dart](https://github.com/oriclabs/biolang/blob/main/sdk/dart/README.md),
[Rust](https://github.com/oriclabs/biolang/blob/main/sdk/rust/README.md),
[C](https://github.com/oriclabs/biolang/blob/main/crates/bl-ffi/README.md).

A script run from a package can do whatever `bl run` can: read and write
files and use the network. Only run scripts you trust.
