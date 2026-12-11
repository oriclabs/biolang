---
name: biolang
description: "Write, run and fix BioLang, the pipe-first bioinformatics language whose CLI is bl (bl run, bl repl, bl test, bl check, bl fmt, bl mcp). Use when the user mentions BioLang or bl, opens or asks for a .bl file, wants FASTQ, FASTA, VCF, BED, GFF or SAM files, sequences, k-mers, intervals, tables, statistics or plots handled in BioLang, or calls BioLang from its SDKs (Python import biolang, R library(biolang), the biolang npm package, .NET, Go, Dart, C). Covers running code, the core syntax, the mistakes that most often break BioLang code, looking builtins up instead of guessing them, setting up the bl mcp server, and verified example programs."
---

# BioLang

BioLang is a dynamically typed language for bioinformatics: data flows left to right
through `|>` pipes, DNA, RNA and protein are values with their own literals, and tables
have dplyr-style verbs. It has 1,265 builtins. You will not remember their names and
arguments reliably, so run code and look names up rather than writing from memory.

Everything below was checked against `bl` 1.9.0. Paths such as
`examples/sample-data/reads.fq` are small files in the BioLang repository
(github.com/oriclabs/biolang); point them at the user's own files.

## 1. Find a way to run code first

Use the first of these that is available, and run what you write before you show it.

1. **The `bl mcp` tools** (named `eval`, `run_file`, `builtin_help`, `list_builtins`,
   `inspect_table`, `codebook`, `list_variables`, `reset_session`, often prefixed with the
   server name, such as `mcp__biolang__eval`). Prefer `eval` for trying code: the session
   keeps variables between calls, like a REPL. Use `run_file` for a `.bl` file on disk.
   By default this code may only touch files under the server's root folder and cannot
   start programs or read environment variables; a refusal names the `--allow` flag the
   user can add.
2. **`bl` on the command line.** Check with `bl --version`. Write the code to a file and
   run it; there is no `-e` flag and `bl run -` does not read standard input.
3. **Neither.** If you may install software, install `bl`
   (`curl -fsSL https://biolang.dev/install.sh | sh` on Linux and macOS,
   `iwr -useb https://biolang.dev/install.ps1 | iex` on Windows). Otherwise say plainly
   that the code has not been run.

To set up the MCP server for the user, see [reference/mcp.md](reference/mcp.md).

| Command | What it does |
|---|---|
| `bl run file.bl` | Run a script. `--param name=value` passes a value, read with `run_param("name", default)`. |
| `bl check file.bl` | Find syntax errors, undefined names and wrong argument counts without running. |
| `bl test [path]` | Run every top-level `test_*` function (no arguments) in the files; fails on a failed `assert`. |
| `bl fmt file.bl` | Rewrite in the canonical layout; `--check` only reports. It does not report syntax errors, so run `bl check` too. |
| `bl repl` | Interactive session. `?name` prints a builtin's signature, `:help name` adds an example, `:builtins` lists them. |
| `bl metadata` | Every builtin as JSON: name, signature, category, summary, example. |

`bl run` writes its status lines (`▶ running`, `compute backend`, warnings) to standard
error; standard output is only what the script prints. Read the warnings: `bl` warns
about mistakes such as a discarded `push` result.

## 2. Look up, don't guess

Before you call a builtin you have not used in this session, check its name and arguments:

- MCP: `builtin_help` with `{"name": "gc_content"}`; `list_builtins` with
  `{"filter": "odds ratio"}` to find one by what it does.
- REPL: `?gc_content` gives `gc_content(seq, {ambiguous}?) → Float  [Bio (sequences, I/O)]`.
- Shell: `bl metadata | jq -r '.builtins[] | select(.name == "gc_content") | .signature, .summary'`
  (or load the JSON in Python or Node).
- `bl check file.bl` names an unknown function and suggests the nearest one.

About 500 builtins have no detailed metadata yet: `?fastq` prints
`fastq(...)  [runtime builtin; detailed metadata unavailable]`, and `bl metadata` gives
`fastq(arg1, arg2?)`. For those, use [reference/builtins-by-task.md](reference/builtins-by-task.md)
and test a call in a scratch file before relying on it.

## 3. Core syntax

```biolang
let genes = ["TP53", "BRCA1", "EGFR"]         # a list; indexes start at 0
const MIN_Q = 30                              # const cannot be reassigned
let n = 0
n = n + 1                                     # reassign without let
let rec = {gene: "TP53", chrom: "chr17"}      # a record
let rec2 = {...rec, score: 0.9}               # spread: copy, add or override fields

fn gc_label(seq) {                            # the last expression is the value
  let gc = gc_content(seq)
  if gc > 0.6 then "GC-rich" else "normal"
}
let square = |x| x * x                        # a lambda
let shout = |s| {                             # a lambda with a block body
  let t = upper(s)
  t + "!"
}

println(genes[1], len(genes), rec2.score)     # BRCA1 3 0.9
println(gc_label(dna"GCGCGCAT"))              # GC-rich
println([1, 2, 3] |> map(square))             # [1, 4, 9]
println("x" |> shout())                       # X!
println(f"{rec.gene} on {rec.chrom}, gc={0.4567:.2f}")  # TP53 on chr17, gc=0.46

let total = [5, 3, 8]
  |>> |xs| println(f"{len(xs)} values")       # 3 values
  |> filter(|x| x > 4)
  |> sum()
println(total)                                # 13

let kind = match "G" {
  "A" | "G" => "purine",
  "C" | "T" => "pyrimidine",
  _ => "other"
}
println(kind)                                 # purine

for [i, g] in enumerate(genes) {
  if i == 2 { println(f"{i}: {g}") }          # 2: EGFR
}
let k = 0
while k < 3 { k = k + 1 }
println(k)                                    # 3

let safe = try { int("x") } catch e { -1 }    # e is the error message, a Str
println(safe)                                 # -1

let t = table([{gene: "TP53", lfc: 2.1}, {gene: "MYC", lfc: -0.4}])
println(t |> filter(|r| r.lfc > 0) |> col("gene"))  # [TP53]
println([x * 2 for x in range(4) if x > 1])   # [4, 6]
```

- `x |> f(a)` is `f(x, a)`: the left side becomes the **first** argument. When it must go
  elsewhere, pipe into a lambda: `"hello" |> (|s| replace(s, "h", "H"))`.
- `x |>> f` (tap) calls `f(x)` for its effect and passes `x` on unchanged.
- A pipe chain may continue on the next line when the line ends with `|>` or the next
  starts with `|>`. Semicolons do not separate statements; use one statement per line.
- `if` and `match` are expressions. Inline form: `if c then a else b`; block form:
  `if c { a } else { b }`. A `match` with no matching arm gives `nil`; guards are
  `n if n < 0 => ...`.
- `fn f(x) where x > 0 { ... }` adds a precondition; a call that breaks it fails with
  `where clause failed: precondition not met`.
- `defer expr` runs `expr` when the enclosing block exits, even on an error.
- `try { ... } catch e { ... }` is an expression; `error("message")` raises;
  `assert cond, "message"` fails when `cond` is false.
- f-strings take format specs: `f"{x:.2f}"`, `f"{x:.1%}"`.
- Comments start with `#`; `#{1, 2}` is a set literal, not a comment.
- Tables: `table([records])` or `read_csv`/`read_tsv`; verbs `filter`, `select`,
  `mutate(t, "col", |r| ...)`, `arrange(t, "-col")`, `group_by(t, "col")` then
  `summarize(|key, rows| {...})`, `col(t, "name")`, joins such as `inner_join(a, b, "key")`.

Imports (a fragment: these files do not exist here):

```biolang
# fragment
import "lib/qc.bl" as qc                      # every top-level name, as qc.name
from "lib/qc.bl" import check_quality         # only the names listed
let passed = qc.check_quality(reads, 20)
```

More grammar, the full operator precedence table and the reserved words are in
[reference/syntax.md](reference/syntax.md).

## 4. Bio literals

```biolang
let s = dna"ATGGCCTAA"                        # also rna"AUG...", protein"MKT..."
println(type(s), len(s), gc_content(s))       # DNA 9 0.4444444444444444
println(reverse_complement(s), translate(s))  # TTAGGCCAT MA
println(transcribe(s))                        # AUGGCCUAA
println(dna"acgt")                            # ACGT
let q = qual"IIII#"                           # Phred+33 quality
println(type(q), mean_phred(q))               # Quality 32.4
println(dna("AC" + "GT"))                     # ACGT
```

A literal is checked before the script runs. A string built at run time becomes a
sequence with `dna()`, `rna()` or `protein()`, which reject invalid letters. Sequences
read from FASTA and FASTQ files are already DNA.

## 5. Rules that trip people up

**`/` always gives a Float.** Use `idiv` for whole-number division (it truncates toward zero).

```biolang
println(7 / 2, 6 / 3, idiv(7, 2), idiv(-7, 2))  # 3.5 2.0 3 -3
println(10 % 3, 2 ** 10)                      # 1 1024
println(try { 1 / 0 } catch e { e })          # division by zero
```

**Lists are values.** `push`, `pop`, `sort` and `reverse` return a new list and leave the
original alone. Keep the result.

```biolang
let xs = [1, 2]
xs = push(xs, 3)
println(xs)                                   # [1, 2, 3]
```

**`read_*` loads a whole file; the short names stream.** `read_fastq`, `read_fasta` and
`read_bed` give a Table and `read_vcf` a List, all reusable. `fastq()`, `fasta()`,
`vcf()`, `bed()` and `gff()` give a Stream that reads one record at a time. Use streams
for large files.

```biolang
println(type(read_fastq("examples/sample-data/reads.fq")))  # Table
println(type(fastq("examples/sample-data/reads.fq")))       # Stream
println(type(read_vcf("examples/sample-data/calls.vcf")))   # List
```

**`take` on a stream is eager and returns a List**, and the records it read are gone
from the stream. `map`, `filter` and `stream_skip` on a stream are lazy; `collect`,
`count`, `reduce`, `each` and `take` consume it.

```biolang
let s = fastq("examples/sample-data/reads.fq")
let first3 = s |> take(3)
println(type(first3), len(first3))            # List 3
println(s |> count())                         # 5
```

**Streams are one-shot.** Reading a used-up stream again is an error for `collect` and
`map`, but `count` quietly gives 0. Make a new stream, or `collect` once and reuse the list.

```biolang
let st = fasta("examples/sample-data/contigs.fa")
println(st |> count())                        # 4
println(st |> count())                        # 0
println(try { st |> collect() } catch e { "error" })  # error
```

**`each` returns nil.** It is for side effects at the end of a chain. Use `map` to get
values, or `|>>` / `tap` to look part-way through.

```biolang
println(each([1, 2], |x| x * 10))             # nil
println(map([1, 2], |x| x * 10))              # [10, 20]
```

**k-mers come back as strings, and `kmer_count` counts canonical k-mers** (a k-mer and its
reverse complement together, under whichever sorts first).

```biolang
println(kmers(dna"ACGTAC", 4))                # [ACGT, CGTA, GTAC]
println(type(kmers(dna"ACGTAC", 4)[0]))       # Str
println(kmer_count(dna"ACGTACGT", 2) |> col("kmer"))  # [AC, CG, TA]
```

**Coordinates are as stored in the file.** BED starts are 0-based (half-open); VCF and GFF
positions are 1-based. Subtract 1 from a VCF position before comparing it with BED.

```biolang
let promoters = read_bed("examples/sample-data/promoters.bed")
let v = read_vcf("examples/sample-data/calls.vcf")[0]
println(promoters[0].start, v.pos)            # 10000 10177
let hit = promoters |> filter(|p| p.chrom == v.chrom && v.pos - 1 >= p.start && v.pos - 1 < p.end)
println(hit |> col("name"))                   # [DDX11L1_promoter]
```

**There is no `-e` flag.** `bl -e 'code'` and `bl run -e` are errors. Write a file and
`bl run` it, use the REPL, or use the MCP `eval` tool.

**Type annotations are not checked.** They document intent only.

```biolang
let x: Int = "not an int"
fn half(n: Int) -> Int { n / 2 }
println(type(x), half(5))                     # Str 2.5
```

**A missing record field is an error, except under `??` or `?.`.**

```biolang
let r = {gene: "TP53"}
println(try { r.chrom } catch e { e })        # no field 'chrom' on record
println(r.chrom ?? "unknown", r?.chrom)       # unknown nil
println(has_key(r, "chrom"))                  # false
```

**`&` binds looser than `==`.** `1 & 3 == 1` is `1 & (3 == 1)`, a TypeError. Bracket it.

```biolang
println((6 & 3) == 2)                         # true
```

**Rounding goes half away from zero**, and `round(x)` with no digits gives an Int.

```biolang
println(round(2.5), round(-2.5), round(0.5), round(-0.125, 2))  # 3 -3 1 -0.13
println(type(round(2.5)), type(round(2.5, 1)))  # Int Float
```

**A variable named like a builtin hides the builtin** for the rest of the scope. Avoid
names such as `len`, `count`, `filter`, `mean`, `max`, `min`, `sum`, `first`, `range`.

```biolang
let len = 5
println(try { len([1, 2]) } catch e { e })    # Int is not callable
```

**Plain strings are not sequences.** `reverse_complement("ATCG")` fails with
`reverse_complement() requires DNA or RNA, got Str`; use `dna"ATCG"` or `dna(s)`.
`len` of a Str counts bytes (`len("héllo")` is 6).

**Windows paths:** backslashes in `"..."` are escapes. Write `r"C:\data\reads.fq"` or
`"C:/data/reads.fq"`. Relative paths are relative to the working directory, not the script.

## 6. Writing good BioLang

- Prefer a pipe chain of builtins to a loop that builds a list. Write your own functions
  with the data as the first parameter so they chain.
- Read small files with `read_*`; stream large ones and finish with `count`, `reduce`,
  `collect` or a writer.
- Print with `println`; `print` adds no line ending.
- After a change, run `bl check` and then `bl run`; for a library, write `test_*`
  functions and run `bl test`.

## Reference

- [reference/syntax.md](reference/syntax.md): grammar, operator precedence, reserved words, literals.
- [reference/builtins-by-task.md](reference/builtins-by-task.md): the most-used builtins by task, with signatures.
- [reference/examples.md](reference/examples.md): complete programs (FASTQ QC, GC per record, VCF filter and Ti/Tv, BED overlap, group and summarise, t-test with BH, SVG plot, streaming, error handling).
- [reference/sdks.md](reference/sdks.md): calling BioLang from Python, R, JavaScript, .NET, Go, Dart and C.
- [reference/mcp.md](reference/mcp.md): setting up `bl mcp` in Claude Code, Claude Desktop, VS Code and Cursor.
