# biolang for Rust

Bioinformatics functions for Rust, from the BioLang engine: sequences, file
formats, intervals, statistics, plots and more, called as typed methods. The
engine is compiled into your program and runs in-process: no C library to
download, no Python.

```rust
use biolang::{args, Dna, Session, Table, Value};

fn main() -> biolang::Result<()> {
    let bl = Session::new()?;

    let seq = Dna::new("ATGCGA");
    let gc: f64 = bl.gc_content(&seq)?;
    println!("{gc}"); // 0.5
    println!("{}", bl.translate(&seq)?); // MR

    // Which genes changed? Two controls, two treated.
    let cpm = Table::new(
        ["gene", "ctrl_1", "ctrl_2", "drug_1", "drug_2"],
        vec![
            args!["TP53", 120, 131, 262, 251],
            args!["MYC", 45, 48, 46, 43],
            args!["EGFR", 300, 291, 305, 298],
        ],
    )?;
    let result: Table = bl.diff_expr(cpm, vec![0, 0, 1, 1])?;
    println!("{:?}", result.columns);
    // ["gene", "log2fc", "pvalue", "padj", "mean_a", "mean_b"]
    println!("{}", Value::List(result.rows[0].clone()));
    // ["TP53", 1.0254350473762706, 0.0035069014064888263, 0.010520704219466478, 125.5, 256.5]
    assert_eq!(result.columns[1], "log2fc");
    assert_eq!(gc, 0.5);
    Ok(())
}
```

## Installing

```sh
cargo add biolang
```

The crate builds the engine from source, so the first build takes a few
minutes. It needs Rust 1.90 or later and a C and C++ compiler (for the
bundled SQLite, zstd and xz, and one C++ file), which `cc` finds where they
usually are (MSVC, gcc, clang). It is tested on Linux, macOS and Windows.
There are no features to choose: every builtin is in.

Its version is the engine's: `biolang` 1.10.0 holds engine 1.10.0, as `bl`
1.10.0 and the Python, R, .NET, Go and Dart packages of that version do.
The crates it is built from (`biolang-embed`, `biolang-runtime`,
`biolang-core` and the other `biolang-*` crates) are BioLang's internals,
published only so this one can be: they have no stable API of their own,
so depend on this crate.

## Builtins as methods

Every builtin is a method of `Session`, documented with the builtin's help:
`bl.gc_content(&seq)` is `gc_content(seq)`.

- **Names** are the builtin's own. A Rust keyword, or a name `Session` or a
  standard trait already has, gets `_builtin` added: `set_builtin`,
  `type_builtin`, `to_string_builtin`.
- **Arguments** are anything that is `Into<Value>`: numbers, `&str`,
  `String`, vectors and slices of those, `Dna`, `Table`, `Value`... A
  reference is copied, so `bl.gc_content(&seq)` leaves `seq` to you.
- **Optional arguments**: Rust has none, so a builtin with optional
  parameters has two methods, one with the required parameters alone and
  one ending `_with` that takes the rest, in the signature's order, as a
  `Vec<Value>`: `bl.gc_content(&seq)`,
  `bl.gc_content_with(&seq, args![Value::record([("ambiguous", "count")])])`.
  A builtin that takes any number of arguments takes them as a final
  `Vec<Value>`: `bl.max(3, args![7, 5])`. The `args!` macro converts each
  value.
- **Return types** are Rust types where the builtin has one known return
  type: `gc_content` returns `Result<f64>`, `len` `Result<i64>`, `upper`
  `Result<String>`, `transcribe` `Result<Rna>`, `diff_expr`
  `Result<Table>`; a List is `Vec<Value>` and a Record a `Record`. The
  type comes from the builtin's metadata, used only where it and the
  signature agree on one type, so a builtin that returns different types
  for different arguments (`head` of a list or of a table) returns
  `Result<Value>`. A value of another type is an `Error` of kind
  `ReturnTypeError` naming the builtin and both types (`col_max returned
  Nil, not Float` for an empty column), never a silent conversion; the one
  exception is an Int where a Float is promised, widened to an `f64`. Use
  `Session::call` for a builtin whose result may be nil.

The methods are generated from the engine's builtins
(`scripts/generate-sdk-methods.mjs` in the repository); each one calls its
builtin by name, as `Session::call` does for any builtin, or for a function
the session defined.

## Running BioLang code

You don't need this to use the methods. `Session::eval` runs BioLang
source in the session, whose variables and functions last from call to call:

```rust
use std::time::Duration;
use biolang::{args, Session, Table, Value};

fn main() -> biolang::Result<()> {
    let bl = Session::new()?;
    let counts = Table::new(["gene", "count"], vec![args!["TP53", 120], args!["MYC", 45]])?;
    bl.set("counts", counts)?;
    let top = bl.eval("counts |> filter(|r| r.count > 100)")?;
    assert_eq!(top.as_table().unwrap().len(), 1);

    bl.eval("fn double(x) { x * 2 }")?;
    assert_eq!(bl.call("double", args![21])?, Value::Int(42));

    // Stopped after a second, and the session goes on.
    let stopped = bl.eval_timeout("while true { }", Duration::from_secs(1)).unwrap_err();
    assert!(stopped.is_interrupted());
    Ok(())
}
```

## Values

| BioLang | Rust |
|---|---|
| nil, Bool, Int, Float, Str | `Value::Nil`, `Bool(bool)`, `Int(i64)`, `Float(f64)`, `Str(String)` |
| List, Tuple, Set | `Value::List`, `Tuple`, `Set`, each a `Vec<Value>` |
| Record, Map | `Value::Record`, `Map`: a `Record`, its fields in order |
| DNA, RNA, Protein | `Dna`, `Rna`, `Protein` |
| Table | `Table`: column names in order, and rows |
| Matrix | `Matrix`: numbers row by row, with row and column names |
| anything else (Variant, Interval, Stream, function...) | `Opaque`: its type, text and fields, and the value itself |

`6.0` stays a Float and `6` an Int. NaN and the infinities cross intact.
Sequences are checked as BioLang's `dna()` checks them when they reach the
engine: a letter that is not a base is an error of kind `ArgumentError`. An
`Opaque` passed back to a session is the engine's value itself.

## Behaviour

- **Errors** are `biolang::Error`, with the engine's `kind` (`NameError`,
  `TypeError`, `IOError`, `MemoryError`, `Interrupted`...) and `message`.
  It implements `std::error::Error`, so `?` works with `anyhow` and the
  like. Work that does not fit in memory is a `MemoryError`, and the
  program goes on.
- **Printing** goes to the program's stdout, and warnings to stderr, unless
  `Session::set_output` sends both somewhere else.
- **Threads:** each session runs on a thread of its own with a large stack,
  so a deep recursion is an error and not a crash. A `Session` can be shared
  between threads; its calls take turns. `Session::interrupt` stops the
  running call from another thread, and `Session::eval_timeout` stops it
  after a time.

**Only run scripts you trust.** A BioLang script can read and write files
and use the network, as `bl run` can.

## Testing

From the repository:

```sh
cargo test -p biolang                  # the shared SDK cases, these examples and more
cargo run -p biolang --example hello   # the first program above
python benchmarks/correctness/validate_sdks.py --sdk rust   # the 14 correctness tasks
```

The tests run the cases every BioLang SDK runs (`sdk/conformance/cases.json`).

MIT licensed. The notices for code and tables compiled into the engine are
in `THIRD_PARTY_NOTICES.md`.
