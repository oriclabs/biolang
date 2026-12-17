# biolang

The BioLang bioinformatics engine for JavaScript, in Node and the browser:
sequences, file formats, intervals, statistics, plots and public databases,
called as methods with JavaScript values. The engine is compiled to
WebAssembly, so there is nothing else to install.

## Install

```bash
npm install biolang
```

Node 18 or later, or any current browser. TypeScript declarations are included.

## A first example

The first steps of the Hello genomics tutorial:

```js
import { BioLang } from "biolang";

const bl = await BioLang.create();

// Step 1: a DNA sequence
const seq = bl.dna("ATGCGATCGATCGATCG");
console.log(`sequence ${seq}`);         // sequence ATGCGATCGATCGATCG
console.log(`length ${bl.len(seq)}`);   // length 17
console.log(`type ${bl.type(seq)}`);    // type DNA

// Step 2: base composition and GC content
const counts = bl.baseCounts(seq);
console.log(`base_counts A ${counts.A} C ${counts.C} G ${counts.G} T ${counts.T}`);
// base_counts A 4 C 4 G 5 T 4
const gc = bl.gcContent(seq);
console.log(`gc_content ${gc.toFixed(4)}`);        // gc_content 0.5294
console.log(`at_content ${(1 - gc).toFixed(4)}`);  // at_content 0.4706
```

Every BioLang builtin is a method of the session, and a whole BioLang program
runs with `bl.run(source)`. The tutorial goes on from here:
[Hello genomics in JavaScript](https://learn.biolang.dev/tutorials/hello-genomics/?language=javascript).

## Documentation

- **Guide:** [The JavaScript package](https://biolang.dev/docs/tools/javascript)
- **API:** [Classes, methods and options](https://biolang.dev/docs/tools/javascript-api)
- **Every function:** [The builtins as JavaScript methods](https://biolang.dev/docs/tools/javascript-builtins)
- **Tutorials:** [Real analyses, shown in JavaScript](https://learn.biolang.dev/tutorials/hello-genomics/?language=javascript), and [all tutorials](https://learn.biolang.dev/tutorials/)
- **Examples:** [JavaScript samples](https://github.com/oriclabs/biolang-samples/tree/main/javascript)
- **Try it:** [The BioLang playground](https://biolang.dev/playground)
- **Help:** [Questions and bug reports](https://github.com/oriclabs/biolang/issues)

## What is in it

- Sequences, FASTA, FASTQ, VCF, BED, GFF and more, read from files or text;
  large files are read in pieces.
- Tables, statistics, differential expression, enrichment, and plots that
  come back as SVG.
- Sessions that keep their variables, run whole BioLang programs, and can be
  handed to an AI assistant over MCP.
- NCBI, Ensembl, UniProt and other public databases.
- The same engine as BioLang's other packages (Python, R, Go, .NET, Dart and
  C), so the same call gives the same answer in each.

Two things need one of the native packages instead: running tools in
containers (Docker, Podman, Singularity, Apptainer), and plots as PNG. The
BioContainers registry lookups (`biocontainers_search` and the others) only
send requests, and are here.

## On this page

- [Sessions](#sessions)
- [Values and callbacks](#values-and-callbacks)
- [Results and errors](#results-and-errors)
- [Files in Node and the browser](#files-in-node-and-the-browser)
- [Public databases](#public-databases)
- [Building BioLang from JavaScript](#building-biolang-from-javascript)
- [Converting BioLang to JavaScript](#converting-biolang-to-javascript)
- [Giving an AI assistant your session](#giving-an-ai-assistant-your-session)
- [The low-level API](#the-low-level-api)
- [Licence](#licence)

## Sessions

State persists between `run` calls, and the session can list, inspect and
export its live values:

```js
bl.run("let values = [1, 2, 3]");
bl.variables();
bl.inspectVariable("values", { offset: 0, limit: 20 });
bl.exportVariable("values", { format: "json" });
bl.registerModule("my-package", "export let answer = 42");
bl.reset();
bl.dispose();
```

Each `BioLang.create()` call owns a separate Rust interpreter. Variables,
registered modules, and `reset()` are isolated even when several sessions run
in the same Node process or browser Worker. File and network policies are also
reactivated per call, so creating a second session cannot change the first
session's `cwd` or reader. Call `dispose()` when a long-lived application no
longer needs a session. A session dropped without `dispose()` is freed by the
garbage collector, but only once the event loop turns, so a loop that creates
sessions without yielding to the event loop keeps them all until it does. The WebAssembly memory
they used is reused, never returned to the system.

A WebAssembly trap (a `RuntimeError` such as "memory access out of bounds",
which a very deep recursion can cause) stops the module it happens in: every
session on it then throws an error saying so. In Node, the next
`BioLang.create()` loads a fresh module; in a browser, reload the page or start
a new Worker.

## Values and callbacks

Calls such as `bl.mean(values)` and `bl.gcContent(sequence)` use the value API
by default. `evalValue()` and `callValue()` remain useful for dynamic function
names, generated source and custom inline-size limits. Small values are copied
into ordinary JavaScript data; tables, matrices, sequences and quality scores
retain explicit wrapper types so their meaning and shape are not lost.

```js
const summary = bl.evalValue('summary([12, 14, 15, 19])');
bl.setValue("sample", { id: "S1", values: [12, 14, 15, 19] });

const centre = bl.callValue("mean", [[12, 14, 15, 19]]);
console.log(centre); // 15

const sequence = bl.dna("ATGC");
console.log(bl.gcContent(sequence)); // 0.5
```

What BioLang prints during these calls (`bl.print(...)`, `println` inside
`evalValue`) is written to stdout in Node and to the console in a browser. Pass
`onOutput` to `BioLang.create` to receive it instead; `run()` keeps returning
its output in the result.

```js
const bl = await BioLang.create({ onOutput: (text) => notebookCell.append(text) });
```

Integers outside JavaScript's safe-number range become `bigint`. Numeric
matrices use `Float64Array`, quality scores use `Uint8Array`, and a large value
remains in Rust as a `BioValueHandle`. A handle can be paged, passed back into
the same session without copying, converted to `Float64Array` when appropriate,
and explicitly disposed:

```js
const genes = bl.evalValue("repeat([1], 1000000)", { maximumInlineBytes: 1024 });
console.log(genes.valueType, genes.length);
console.log(genes.page({ offset: 100, limit: 20 }));
genes.dispose();
```

Handles are session-bound and become stale after `reset()`. Passing one to a
different session is rejected instead of resolving an unrelated value with the
same internal ID.

A table over 1 MB is a handle too, and is read as a small one is: `toRows()`
gives every row, `column("gene")` one column, and `for (const row of table)`
reads it a part at a time. `page()` gives 100 rows unless `limit` asks for more.
A text, such as the SVG of a plot, is always a JavaScript string, however long.

Synchronous JavaScript functions can be registered for use inside BioLang,
including higher-order operations such as `map`:

```js
const calibrate = bl.registerFunction(
  "calibrate",
  { parameters: ["Number"], returns: "Number" },
  (measurement) => measurement * 1.5,
);

console.log(bl.evalValue("map([10, 20, 30], calibrate)"));
// [ 15, 30, 45 ]

// Or stay entirely on the direct-value API; no BioLang source is constructed.
console.log(bl.callValue("map", [[10, 20, 30], calibrate]));
// [ 15, 30, 45 ]
```

Callbacks must finish synchronously, cannot re-enter their owning session, and
receive copied values up to 8 MB per argument. That keeps interpreter state and
memory use predictable. Keep callbacks for scalar or modest record transforms;
use `callValue()` with handles for large local values, and a browser Worker
to keep the page responsive.

## Results and errors

`run()` returns a typed result object rather than a JSON string:

| Field | Meaning |
|---|---|
| `ok` | Whether evaluation completed |
| `value` | Formatted final value |
| `type` | BioLang runtime type |
| `output` | Text written by `print` and `println` |
| `structured` | Structured table or plot result |
| `results` | All displayed structured values, including those from before an error |
| `trace` | Source line associated with each display |
| `error` | Error message when execution failed |

`run()` returns an error; the other calls throw it. An error from BioLang code
or a builtin is a `BioLangError`, an `Error` with `kind`, `message` and
`hint` as in the other SDKs:

```js
import { BioLang, BioLangError } from "biolang";

try {
  bl.gcContent(42);
} catch (error) {
  if (error instanceof BioLangError) console.log(error.message);
  // gc_content() requires DNA or RNA, got Int
}
```

`error.kind` is the engine's error kind (`"TypeError"`, `"DivisionByZero"`...),
as in the other SDKs, and `error.hint` its suggestion or null. A JavaScript argument that cannot be passed to BioLang is a
`TypeError`.

## Files in Node and the browser

Node reads relative paths from `cwd`. Network access can be disabled:

```js
const bl = await BioLang.create({ cwd: "./data", network: false });
```

In a browser a file's address is a request too, so `network: false` leaves only
files handed over with `registerFile` and what your own `fetchSync` gives.

BioLang writes files only in a session opened with `write: true`, so that code
you did not write changes nothing on your disk unless you allow it:

```js
const bl = await BioLang.create({ write: true });
bl.filterReads("reads.fastq.gz", "kept.fastq.gz", { min_len: 50, min_quality: 20 });
bl.writeFasta([{ id: "s1", seq: "ACGT" }], "new.fa");
```

A file that was there stays until the new one is complete. In a browser there is
no disk to write to: `write_csv` and the other writers say so, and the result
can be kept as text instead, to hand to the page. The charts (`plot`,
`histogram`, `volcano` and the others) return SVG, `json_stringify` gives JSON,
`to_markdown` and `to_html` give a table, and `to_newick` a tree.

`bl.fastq(path)`, `bl.fasta(path)` and the other streams of records read a local
file in pieces of 1 MB, `.gz` files too, so the file can be larger than memory.
Take records in batches, or let BioLang go through the whole file:

```js
const reads = bl.fastq("reads.fastq.gz");
for (;;) {
  const batch = bl.streamTake(reads, 1000);
  if (batch.length === 0) break;
  console.log(bl.qcReport(batch).mean_quality);
  batch.dispose?.();
}

const total = bl.evalValue(`
  fastq("reads.fastq.gz") |> reduce(0, |sum, r| sum + len(r.seq))
`);
```

A batch over 1 MB stays in the session as a `BioValueHandle`, so `dispose()` of
each one keeps memory level. Work that does not fit in memory is a `BioLangError`
of kind `MemoryError`. Two limits are JavaScript's own: WebAssembly has 4 GB of
memory, and a string in Node at most 536,870,888 characters.

Browser applications should provide a synchronous reader backed by files that
were prepared before evaluation. Run the interpreter in a Worker so synchronous
evaluation cannot block the page:

```js
const files = new Map([["reads.fa", ">a\nACGT\n"]]);
const bl = await BioLang.create({
  fetchSync: (path) => files.get(path) ?? "ERROR:not found"
});
```

## Public databases

The functions for public databases, such as NCBI, Ensembl and UniProt, send
their requests through `curl`, which Windows 10 and later, macOS and most Linux
systems have:

```js
const entry = bl.uniprotEntry("P68871");
console.log(entry.name, entry.sequence_length);
```

A session waits for each answer, and so does the rest of your program: put it in
a Worker when that matters. Answers are kept in memory for a day, up to 32 MB,
while the program runs, where the other packages keep them on disk;
`BIOLANG_API_CACHE=0` asks each time. `NCBI_API_KEY` and the `BIOLANG_..._URL` variables work as
they do there.

In a browser the page asks by itself, and some databases do not let a page of
another site read their answers. Run the session in a Web Worker: in the page
itself, everything stands still until the answer is there.

## Building BioLang from JavaScript

The package root is execution-only: methods on `bl` run immediately and return
decoded JavaScript values. Structural functions from `biolang/expressions`
build lazy `BioExpression` objects; nothing is calculated until an expression
is passed to a session. Keeping the two surfaces separate
means `bl.mean(values)` always executes and `mean(values)` from the explicit
expressions subpath always constructs source.

```js
import { BioLang } from "biolang";

const bl = await BioLang.create({ cwd: "./data" });

const analysis = bl.csvExpression("nhanes.csv")
  .where({ Age: { gte: 18 }, BMI: { lt: 40 } })
  .column("BMI")
  .mean();

console.log(analysis.toBioLang());
const result = await analysis.run(bl);
```

JavaScript cannot overload `===`, `>=`, `&&` or similar operators at runtime.
So the builders use `.eq()`, `.gte()` and `.and()`. A comparison written
with JavaScript's own operators on a builder throws an error rather than
silently dropping the condition.

The `Expression` suffix is deliberate: `csvExpression()`, `tableExpression()`
and `matrixExpression()` build lazy pipelines. The unsuffixed `bl.csv()`,
`bl.table()`, `bl.matrix()` and `bl.format()` names are the real BioLang
builtins and execute immediately, returning decoded values or throwing a
`BioLangError`. Source formatting is available separately as
`bl.formatSource(source)`. Use `bl.run(source)` or `bl.invoke(name, ...args)`
when the formatted `RunResult` envelope is specifically wanted.

Row fields that share a name with a builder method or internal property use
the explicit field accessor. This avoids ambiguity while keeping method calls
such as `row.mean()` available:

```js
lambda("row", (row) => row.field("mean").gte(5))
lambda("row", (row) => row.field("source").eq("study-a"))
```

An accidental `row.mean.eq(5)` reports this collision and names the
`.field("mean")` escape hatch instead of failing with an unrelated JavaScript
“not a function” error.

### Every builtin

Every builtin reported by the shipped WASM module has a generated JavaScript
function and TypeScript declaration:

```js
import {
  gc_content,
  histogram,
  kaplan_meier,
  reverse_complement,
  sc_sctransform
} from "biolang/expressions";
```

The list of names is also available as `biolang/catalog`, and `session.supports(name)` asks the session.

### Programs and functions

Common BioLang statements have JavaScript builders:

```js
import { function_, if_, program, ref, return_ } from "biolang/expressions";

const classify = program(
  function_(
    "classify",
    ["x"],
    if_(ref("x").gte(10), return_("high"), return_("low"))
  )
);

bl.run(classify);
```

`raw(source)`, a string passed to `program()`, and a string passed directly to
`sourceOf()` are trusted-source escape hatches for a newly added language
construct before a dedicated JavaScript builder is released. Never place a
user or dataset value in those strings; pass data through `literal()`, `call()`
or another builder so BioLang quoting is applied.

## Converting BioLang to JavaScript

Existing BioLang can also be converted into direct JavaScript. Structural
builders appear only when a BioLang-only language construct needs them:

```js
const javascript = bl.transpileJavaScript(
  "let measurements = [12, 14, 15]\nsummary(measurements)"
);
// // Direct JavaScript API; computation still runs in BioLang WASM.
// let measurements = [12, 14, 15];
// let result = bl.summary(measurements);
// result;
```

The converted JavaScript computes what the BioLang computes. An operator is
plain JavaScript where that gives BioLang's answer, as for `x / 2` when `x` is a
Float. Elsewhere it calls a helper that keeps BioLang's meaning:

- `bl.divide`, `bl.subtractValues`, `bl.moduloValues` and `bl.powerValues`:
  `nil - 1` and `7 % 0` are errors in BioLang (-1 and NaN in JavaScript), and
  an Int past 2^53 is a `bigint`, which JavaScript will not mix with a number.
- `bl.addValues` and `bl.multiplyValues`: `"ab" * 3` repeats the string, and
  Ints stay exact up to 64 bits, past which it is an overflow error.
- `bl.bitwiseValues`: 64-bit Ints (JavaScript's bitwise operators use 32).
- `bl.compareValues`: anything compared with nil is false (`nil < 1` is true
  in JavaScript).
- `bl.containsValue` for `in`: record keys, and list items compared by value.
- `bl.truthy` for conditions: an empty list, record or string is false.

An Int variable may hold a `bigint`, so arithmetic on one goes through a helper:
`i % 2` becomes `bl.moduloValues(i, 2)`. JavaScript has one number type, so a
whole-number Float prints as `7`, not `7.0`, once it is a JavaScript number.

## Giving an AI assistant your session

`bl mcp` lets an assistant run BioLang in a session of its own.
`biolang/mcp` offers the same tools over a session your program already has,
so the assistant can work with the values you set:

```js
import { BioLang } from "biolang";
import { serve } from "biolang/mcp";

const session = await BioLang.create();
session.setValue("samples", samplesTable);
await serve(session);                     // MCP over stdin and stdout
```

`serve()` needs the optional peer dependency `@modelcontextprotocol/sdk`
(`npm install @modelcontextprotocol/sdk`). While it serves on stdio, nothing
else in the program may write to stdout. Register the script with your MCP
client as you would `bl mcp`. Pass `{ transport }` to serve on another MCP
transport; the promise resolves to the SDK's server, whose `close()` stops it.

For a model API you call yourself, `tools()` gives the definitions and runs
the calls, with no MCP SDK:

```js
import { tools } from "biolang/mcp";

const kit = tools(session);
kit.definitions;          // [{ name, description, input_schema }, ...]

// In the tool-use loop, for each tool_use block the model returns:
const result = await kit.call(block.name, block.input);
const reply = { type: "tool_result", tool_use_id: block.id,
  content: result.text, is_error: result.isError };
```

`result.text` is what `bl mcp` would answer (usually JSON) and
`result.isError` says whether the call failed.

The tools, their descriptions and their schemas are `bl mcp`'s, with these
differences:

- `reset_session` is refused unless you pass `{ allowReset: true }`, since
  resetting would drop the variables your program set.
- A plot is described but not attached as an image: the WebAssembly engine
  cannot render PNG. A table returned by `eval` has `dtypes` and
  `dataset_label` null; `inspect_table` and `codebook` give the column types.
- `run_file` reads a path relative to `cwd` (an option, or the process's
  directory), under Node only.
- `bl mcp`'s limits on files and network do not apply. The code can do what
  the session can: read files under its `cwd`, fetch from the web unless
  the session was created with `network: false`, and write files if it was
  created with `write: true`.

## The low-level API

The WebAssembly module's own API is available from `biolang/raw`. Its older
module-level `evaluate`, `reset`, `list_variables` and `export_variable`
functions intentionally share one default interpreter. They are not isolated
sessions. Applications handling concurrent, private or patient-derived data
should use `BioLang.create()` (or instantiate raw `WasmSession`) instead.
The Node and browser loaders share one compiled WASM payload in the installed
package; consumers do not download a second runtime for an environment they do
not use.

## Licence

MIT. The licences of the Rust crates compiled into the engine are in
`THIRD_PARTY_LICENSES.txt`, and their notices in `THIRD_PARTY_NOTICES.md`.
