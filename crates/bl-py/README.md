# biolang for Python

The BioLang engine in Python: call any of BioLang's builtins with Python
values, or run BioLang code in a session. It's one native module with no
required dependencies; pandas, polars, pyarrow and NumPy are used when you
pass their values in or ask for them back.

```python
import biolang as bl

bl.gc_content(bl.DNA("ATGCGC"))          # 0.666...
bl.DNA("ATGC").reverse_complement()      # DNA("GCAT"): any builtin is a method of a sequence
bl.mean([1.0, 2.0, 4.5])                 # 2.5

with bl.Session() as s:
    s["counts"] = counts_frame           # a pandas, polars or Arrow table
    s.eval("fn top(t, n) { t |> filter(|r| r.count > n) }")
    s.call("top", s["counts"], 100).to_pandas()
```

## Installing

```bash
pip install biolang
pip install "biolang[pandas]"    # with pandas; also [polars], [arrow], [numpy]
```

Wheels are built for Python 3.9 and later on Windows x64, Linux x86_64 and
aarch64, and macOS (Intel and Apple silicon), with the engine compiled in.
On any other platform pip builds it from source, which needs Rust. Each
[GitHub release](https://github.com/oriclabs/biolang/releases/latest) carries the same wheels and the source package,
with their SHA-256 in `sdk-checksums.sha256`.

## Values

| BioLang | Python |
|---|---|
| nil, Bool, Int, Float, Str | `None`, `bool`, `int`, `float`, `str` |
| List, Tuple, Set | `list`, `tuple`, `set` (a list when a member cannot be hashed) |
| Record, Map | `dict` (a dict sent back becomes a Record) |
| DNA, RNA, Protein | `bl.DNA`, `bl.RNA`, `bl.Protein` |
| Table | `bl.Table`: `.to_pandas()`, `.to_polars()`, `.to_arrow()`, `.to_dicts()` |
| Matrix | `bl.Matrix`: `.to_numpy()`, `.to_pandas()`, row and column names kept |
| anything else (streams, intervals, functions...) | `bl.Value`, which goes back to BioLang unchanged |

Going in, pandas, polars and Arrow tables become Tables. A pandas missing
value (NaN, None, NA) becomes nil. NumPy scalars become numbers, a 2-D array
becomes a Matrix, and other arrays and Series become lists. Sequences are
checked as BioLang's `dna()` checks them. An Int must fit in 64 bits, record
keys must be strings, and a Python function cannot be passed in yet (define
the function in BioLang with `eval` and pass its name).

## Behaviour

- **Errors** raise `bl.BioLangError`; `.kind` names it (`NameError`,
  `TypeError`, `ArgumentError` for a value BioLang can't take, ...).
- **Printing** goes to `sys.stdout` as it happens, so it shows in Jupyter.
  Warnings are Python warnings of category `bl.BioLangWarning`.
- **Ctrl-C** stops a running call (`KeyboardInterrupt`), and the session
  stays usable. Another thread can call `session.interrupt()`.
- **Threads:** a call releases the GIL. Each session runs on an engine
  thread of its own with the stack `bl run` has, so calls to one session
  from several threads take turns, and a deep recursion is an error, not a
  crash.
- **The module-level functions** (`bl.gc_content(...)`, `bl.eval(...)`)
  share one session. Use `bl.call("name", ...)` for a builtin whose name the
  module uses itself (`eval`, `call`, `session`, `version`).

## Building

```sh
pip install maturin
cd crates/bl-py
maturin develop            # into the active virtualenv
python -m unittest discover -s tests
```

`tests/test_conformance.py` runs the cases every BioLang SDK runs
(`sdk/conformance/cases.json`), converting them to Python values and back.

The source distribution, for platforms with no wheel (pip compiles it, which
needs Rust), comes from `node scripts/build-python-sdist.mjs`, not from
`maturin sdist` alone: the script adds the packages the engine compiles in
(`packages/`), which lie outside every crate.

## Versions and where it runs

The package's version is the engine's. One wheel per platform serves Python 3.9 and
later: Linux x86_64 and arm64 (glibc 2.28 or later), macOS Intel and Apple Silicon,
and Windows x86_64. Building from source needs Rust.

**Only run scripts you trust.** A BioLang script can read and write files and use the network, as `bl run` can, and there is not yet a way to switch that off for one session. More in [the C interface's notes](https://github.com/oriclabs/biolang/blob/main/crates/bl-ffi/README.md#versions).
