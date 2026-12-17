# Calling BioLang from other languages

Every SDK runs the same engine as `bl run`, so a builtin gives the same answer from any of
them. Each can call any builtin with the host language's values, and run BioLang source in
a session that keeps its variables and functions between calls. From the SDK guides at
biolang.dev/docs/tools/ (python.html, r.html, javascript.html, dotnet.html, go.html,
dart.html, c.html).

Names: a builtin keeps its snake_case name in Python, R, Rust and C; it is camelCase in
JavaScript (`gcContent`, and `gc_content` works too) and Dart (`gcContent`), and
PascalCase in .NET and Go (`GcContent`). To check a builtin's arguments, look it up as in
SKILL.md; the SDK adds nothing to them.

| | Install | Call a builtin | Run code |
|---|---|---|---|
| Python | `pip install biolang` | `bl.gc_content(bl.DNA("ATGC"))` | `bl.eval(src)`, `bl.Session()` |
| R | `install.packages("biolang", repos = c("https://oriclabs.r-universe.dev", "https://cloud.r-project.org"))` | `bl$gc_content(bl_dna("ATGC"))` | `bl_eval(src)`, `bl_session()` |
| JavaScript | `npm install biolang` | `bl.gcContent(bl.dna("ATGC"))` | `bl.evalValue(src)`, `bl.run(src)` |
| .NET | `dotnet add package BioLang` | `session.GcContent(Wire.Dna("ATGC"))` | `session.Eval(src)` |
| Go | `go get github.com/oriclabs/biolang/sdk/go@v<version>` plus the C library from the release | `s.GcContent(biolang.DNA("ATGC"))` | `s.Eval(src)` |
| Dart | `dart pub add biolang` | `session.gcContent(const Dna('ATGC'))` | `session.eval(src)` |
| Rust | `cargo add biolang` | `bl.gc_content(&Dna::new("ATGC"))` | `bl.eval(src)` |
| C | `biolang.h` and the library from the release (`biolang-c-<platform>`) | `bl_call(s, "gc_content", "[{\"$dna\": \"ATGC\"}]")` | `bl_eval(s, src)` |

Sequences must be passed as the SDK's sequence type (`bl.DNA`, `bl_dna`, `bl.dna`,
`Wire.Dna`, `biolang.DNA`, `Dna`, `Dna::new`, `{"$dna": ...}`): a plain string is a Str, and
`gc_content` of a Str is a TypeError, as in BioLang itself.

## Python

```python
import biolang as bl

bl.gc_content(bl.DNA("ATGCGC"))        # 0.6666666666666666
bl.DNA("ATGC").reverse_complement()    # DNA("GCAT"): any builtin is also a method of a sequence
bl.mean([1.0, 2.0, 4.5])               # 2.5
bl.eval('translate(dna"ATGGCCTAA")')   # Protein("MA")

with bl.Session() as s:                # a session with its own variables
    s["counts"] = counts_df            # a pandas, polars or Arrow table becomes a Table
    s.eval("fn top(t, n) { t |> filter(|r| r.count > n) }")
    top = s.call("top", s["counts"], 100)
    top.to_pandas()                    # also .to_polars(), .to_arrow(), .to_dicts()
```

- The module-level functions share one session. Builtins whose names the module uses
  (`eval`, `call`, `session`, `version`) are reached with `bl.call("name", ...)`.
- Values: nil/Bool/Int/Float/Str are `None`/`bool`/`int`/`float`/`str`; List is `list`;
  Record and Map are `dict`; Table is `bl.Table`; Matrix is `bl.Matrix` (`.to_numpy()`);
  streams, intervals and functions are `bl.Value`, which goes back unchanged. A 2-D NumPy
  array goes in as a Matrix; NaN and None go in as nil.
- Errors raise `bl.BioLangError` with `.kind` (`TypeError`, `NameError`, `ArgumentError`, ...).
  Printing goes to `sys.stdout`. Ctrl-C interrupts; `session.interrupt()` from another thread.
- In Jupyter: `%load_ext biolang`, then cells starting `%%biolang -i python_vars -o biolang_vars` (one shared session; tables and plots shown), or `x = %biolang expr`.
- A Python function cannot be passed in: define it in BioLang with `eval` and pass its name.

## R

```r
library(biolang)

bl$gc_content(bl_dna("ATGCGC"))            # 0.6666667
bl_call("mean", c(1, 2, 4.5))              # 2.5
bl_eval('translate(dna"ATGGCCTAA")')       # Protein MA

counts <- data.frame(gene = c("TP53", "MYC", "EGFR"), count = c(120L, 45L, 300L))
bl_eval("counts |> filter(|r| r.count > 100)", bindings = list(counts = counts))

s <- bl_session()
bl_eval("fn top(t, n) { t |> filter(|r| r.count > n) }", session = s)
bl_call("top", counts, 100L, session = s)
bl_assign("threshold", 50L, session = s); bl_get("threshold", session = s)
bl_close(s)
```

- A length-one vector is sent as a single value; wrap it in `I()` to send a list of one.
  `5L` is an Int and `5` a Float. A data frame is a Table, a named list a Record, `NA` is nil.
- Errors are conditions of class `biolang_error` with `$kind`.

## JavaScript and TypeScript

```js
import { BioLang } from "biolang";

const bl = await BioLang.create();            // loads the WebAssembly engine
bl.gcContent(bl.dna("ATGC"));                 // 0.5
bl.mean([1, 2, 3]);                           // 2
bl.evalValue("summary([12, 14, 15, 19])");    // { count: 4, mean: 15, median: 14.5, ... }
bl.setValue("sample", { id: "S1", values: [12, 14, 15, 19] });
bl.run("let x = 1");                          // { ok, ... } instead of throwing
bl.dispose();
```

- It runs the WebAssembly build: 1,041 builtins, with no writing files, starting programs
  or bio API clients. Under Node, relative paths resolve against `cwd`; in a browser there
  is no file system (hand it files), and run it in a Worker.
- A failed direct call or `evalValue` throws an `Error` with BioLang's message.
- Large values come back as handles (`.page()`, `.dispose()`) rather than copies.

## .NET (C#, F#)

```csharp
using BioLang;
using var session = new Session();
var gc = session.GcContent(Wire.Dna("ATGCGC"));        // 0.6666666666666666 (a JsonNode)
session.Set("counts", Wire.Table(["gene", "count"], ["TP53", 120], ["MYC", 45]));
session.Eval("fn top(t, n) { t |> filter(|r| r.count > n) }");
var top = session.Call("top", session.Get("counts").ValueOrThrow(), 100).ValueOrThrow();
```

- Values are `JsonNode`s in the wire format: plain JSON for nil, Bool, numbers, Str, List
  and Record; tagged objects `{"$dna": ...}`, `{"$table": {"columns", "rows"}}`,
  `{"$set": [...]}`, `{"$matrix": ...}`. `System.Text.Json` writes `6.0` as `6`, which
  BioLang reads as an Int; send `JsonNode.Parse("6.0")` when a Float matters.
- Methods return the value or throw `BioLangException` (`.Kind`); `Eval`, `Call`, `Get`
  return a `Result` with `Ok`, `ErrorKind`, `ErrorMessage`, `Output` and `ValueOrThrow()`.

## Go

```go
lib, err := biolang.Open(os.Getenv("BIOLANG_LIBRARY")) // biolang.dll, libbiolang.so or .dylib
s, err := lib.Session()
defer s.Close()
gc, _ := s.GcContent(biolang.DNA("ATGCGC"))            // 0.6666666666666666
s.Set("counts", biolang.Table{Columns: []string{"gene", "count"}, Rows: [][]any{{"TP53", 120}}})
s.Eval("fn top(t, n) { t |> filter(|r| r.count > n) }")
```

- Needs cgo and the C library from the release (`biolang-c-<platform>`); the module does
  not contain the engine.
- Methods return `(any, error)`; the error is a `*biolang.Error` with `Kind` and `Message`.
  Int is `int64`, Float `float64`, List `[]any`, Record `map[string]any`, Table
  `biolang.Table` (`Records()`, `Column(name)`); structs are refused.

## Dart and Flutter

```dart
import 'package:biolang/biolang.dart';

final bioLang = BioLang.open();                 // or BioLang.open(path)
final session = bioLang.session();
print(session.gcContent(const Dna('ATGCGC')));  // 0.6666666666666666
session['counts'] = BlTable(['gene', 'count'], [['TP53', 120], ['MYC', 45]]);
session.eval('fn top(t, n) { t |> filter(|r| r.count > n) }');
final top = session.call('top', [session['counts'], 100]) as BlTable;
session.close();
```

- The build hook downloads the engine for Windows, Linux, macOS and Android; iOS builds it
  from source (needs Rust). Errors throw `BioLangException` with `kind`.
- A Table is `BlTable` (not `Table`, a Flutter widget), with `toRecords()`.

## C

```c
#include "biolang.h"
uint64_t s = bl_session_open();                 /* 0 on failure */
char *r = bl_call(s, "gc_content", "[{\"$dna\": \"ATGCGC\"}]");
/* {"ok":true,"value":0.6666666666666666,"output":""} */
bl_string_free(r);
r = bl_eval(s, "[1, 2, 3] |> map(|x| x * 2)");
bl_string_free(r);
bl_session_close(s);
```

- Eleven functions: `bl_version`, `bl_interface_version`, `bl_session_open`/`close`,
  `bl_eval`, `bl_call`, `bl_get`, `bl_set`, `bl_session_set_output`,
  `bl_session_interrupt`, `bl_string_free`.
- Every result is JSON: `{"ok": true, "value": ..., "output": ...}` or
  `{"ok": false, "error": {"kind": ..., "message": ...}, "output": ...}`, in the same wire
  format as .NET. Free every returned string with `bl_string_free`.

## Trust

An embedded engine can do what `bl run` can: read and write files and use the network.
Run code written by other people only where that is acceptable.
