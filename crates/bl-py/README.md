# biolang for Python

Bioinformatics functions for Python, from the BioLang engine: sequences,
file formats, intervals, statistics and more, called like any other Python
function. It's one native module with no required dependencies; pandas,
polars, pyarrow and NumPy are used when you pass their values in or ask for
them back.

```python
import biolang as bl
import pandas as pd

seq = bl.DNA("ATGCGA")
bl.gc_content(seq)                       # 0.5
bl.reverse_complement(seq)               # DNA("TCGCAT")
bl.translate(seq)                        # Protein("MR")

# Which genes changed? Two controls, two treated.
cpm = pd.DataFrame({
    "gene": ["TP53", "MYC", "EGFR"],
    "ctrl_1": [120, 45, 300], "ctrl_2": [131, 48, 291],
    "drug_1": [262, 46, 305], "drug_2": [251, 43, 298],
})
result = bl.diff_expr(cpm, [0, 0, 1, 1]).to_pandas()
print(result[["gene", "log2fc", "padj"]].round(3))
#    gene  log2fc   padj
# 0  TP53   1.025  0.011
# 1   MYC  -0.062  0.445
# 2  EGFR   0.029  0.445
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
the function in BioLang with `eval` and pass its name, or the function
value `eval` gives back).

A `bl.Value` with fields (a Variant, an Interval, an aligned read, a Gene...)
reads them as attributes, and `.to_dict()` gives them all, as BioLang's
`to_record()` does:

```python
v = bl.variant("chr1", 100, "A", "G")
v.pos, v.is_snp          # (100, True)
v.to_dict()["ref"]       # "A"
```

A stream is a Python iterator, read once: `for record in bl.fastq("reads.fq")`.
A function value can be called: `s.call(s.eval("|x| x * 2"), 21)` gives 42.

## Running BioLang code

You don't need this to use the functions above. A session keeps variables
and functions of its own, and `eval` runs BioLang code in it:

```python
with bl.Session() as s:
    s["counts"] = pd.DataFrame({"gene": ["TP53", "MYC"], "count": [120, 45]})
    s.eval("fn top(t, n) { t |> filter(|r| r.count > n) }")
    s.call("top", s["counts"], 100).to_pandas()
```

## Behaviour

- **Errors** raise `bl.BioLangError`; `.kind` names it (`NameError`,
  `TypeError`, `ArgumentError` for a value BioLang can't take, ...).
- **Printing** goes to `sys.stdout` as it happens, so it shows in Jupyter.
  Warnings are Python warnings of category `bl.BioLangWarning`.
- **Ctrl-C** stops a running call (`KeyboardInterrupt`), and the session
  stays usable. Another thread can call `session.interrupt()`.
- **Memory:** work that does not fit is a `bl.BioLangError` of kind
  `MemoryError`, and Python goes on. Go through a large file as a stream
  (`bl.fastq(path)`), and bring back only what you need of it.
- **Threads:** a call releases the GIL. Each session runs on an engine
  thread of its own with the stack `bl run` has, so calls to one session
  from several threads take turns, and a deep recursion is an error, not a
  crash.
- **The module-level functions** (`bl.gc_content(...)`, `bl.eval(...)`)
  share one session. Use `bl.call("name", ...)` for a builtin whose name the
  module uses itself (`eval`, `call`, `session`, `version`).
- **Settings by name:** keyword arguments go to a function as the record of
  options it takes last: `bl.align(a, b, gap_open=-5)`,
  `bl.gc_content(seq, ambiguous="count")`.
- **Help:** `help(bl.align)`, or `bl.align?` in Jupyter. Editors show the same,
  with the type each function returns.

## In Jupyter

```
%load_ext biolang
```

adds BioLang cells to a Jupyter or IPython session:

```
%%biolang -i counts -o top
let top = counts |> filter(|r| r.count > 100)
top
```

- The value of the last expression is the cell's output: a Table or Matrix
  shows as a table, a plot as a picture. A plot that is printed is shown too.
- `-i` (`--in`) gives the cell Python variables: `-i counts,samples`, or
  `-i genes=adata.var` under another name. `-o` (`--out`) makes BioLang
  variables Python ones after the cell: here `top` is a `bl.Table`, and
  `top.to_pandas()` a DataFrame.
- Cells share one session, the one of `bl.eval(...)` and `bl.session()`, so a
  cell can use what an earlier one defined. `%%biolang --reset` starts again.
- `%biolang` runs one line and gives its value to Python:
  `n = %biolang nrow(top)`.
- An error shows BioLang's own message, with the line in the cell, and stops
  "Run All". The stop button stops a long run and keeps the session.

Notebooks colour the cells as Python, since they do not know BioLang.

## Giving an AI assistant your session

`bl mcp` lets an assistant run BioLang in a session of its own.
`biolang.mcp` offers the same tools over the session your program is
using, so the assistant can work with the tables you loaded:

```python
import pandas as pd
import biolang as bl
from biolang.mcp import serve

s = bl.Session()
s["samples"] = pd.read_csv("samples.csv")
serve(s, variables=["samples"])          # MCP over stdin and stdout
```

`serve` needs the MCP SDK (Python 3.10 or later): `pip install "biolang[mcp]"`.
Register the script with your MCP client as you would `bl mcp`, for example
`claude mcp add biolang -- python analysis.py`.

For a model API you call yourself, `tools()` gives the definitions and runs
the calls, with no MCP SDK:

```python
from biolang.mcp import tools

kit = tools(s, variables=["samples"])
kit.definitions          # [{"name", "description", "input_schema"}, ...]

# In the tool-use loop, for each tool call the model makes:
result = kit.call(call.name, call.input)
reply = {"type": "tool_result", "tool_use_id": call.id,
         "content": result.text, "is_error": result.is_error}
```

`result.text` is what `bl mcp` would answer (usually JSON), `result.is_error`
says whether the call failed, and `result.images` holds a plot the code
returned, as base64 PNG.

The tools, their descriptions and their schemas are `bl mcp`'s, with these
differences:

- `reset_session` is refused, since the session is your program's.
- `list_variables` lists the names in `variables` (a list of names, or a
  dict of names to values, which are set first) and the variables the
  assistant's code defined. Anything else in the session can be used but is
  not listed.
- `run_file` paths are relative to the current directory, and a table's
  `dataset_label` is reported as null.
- The code runs with your program's permissions: `bl mcp`'s limits on files,
  network and processes do not apply. Serve only to an assistant you would
  let run code as you.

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
