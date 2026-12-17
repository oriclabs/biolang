# biolang for Go

The BioLang bioinformatics engine for Go: sequences, file formats,
intervals, statistics, plots and public databases, called as methods with
Go values. There are two things to install: this Go module, and the
engine's C library for your platform, downloaded from a GitHub release.

## Install

```sh
go get github.com/oriclabs/biolang/sdk/go@v1.9.2
```

The module does not contain the engine. Download the C library for your
platform from the [latest release](https://github.com/oriclabs/biolang/releases/latest) (`biolang-c-linux-x64.tar.gz`,
`biolang-c-linux-arm64.tar.gz`, `biolang-c-macos-arm64.tar.gz`,
`biolang-c-macos-x64.tar.gz` or `biolang-c-windows-x64.zip`), unpack it,
and give `biolang.Open` the library in its `lib` folder: `libbiolang.so`,
`libbiolang.dylib` or `biolang.dll`. macOS will not load a library that a
browser downloaded until you clear its quarantine flag
(`xattr -dr com.apple.quarantine biolang-c-macos-arm64`); one downloaded
with `curl` has no flag. The release's `sdk-checksums.sha256` lists each file's SHA-256.

The package loads the library at run time, so programs build without it.
It needs cgo (a C compiler) to call it.

## A first example

The first two steps of the Hello genomics tutorial: a DNA sequence, then its
base composition. Run it with `BIOLANG_LIBRARY` set to the library you
downloaded.

```go
package main

import (
	"fmt"
	"log"
	"os"

	biolang "github.com/oriclabs/biolang/sdk/go"
)

// must gives back the value, or stops the program on an error.
func must[T any](value T, err error) T {
	if err != nil {
		log.Fatal(err)
	}
	return value
}

func main() {
	// BIOLANG_LIBRARY is the path of the C library you downloaded.
	lib := must(biolang.Open(os.Getenv("BIOLANG_LIBRARY")))
	s := must(lib.Session())
	defer s.Close()

	// Step 1: a DNA sequence
	seq := biolang.DNA("ATGCGATCGATCGATCG")
	fmt.Printf("sequence %s\n", seq)            // sequence ATGCGATCGATCGATCG
	fmt.Printf("length %d\n", must(s.Len(seq))) // length 17
	fmt.Printf("type %s\n", must(s.Type(seq)))  // type DNA

	// Step 2: base composition and GC content
	counts := must(s.BaseCounts(seq))
	fmt.Printf("base_counts A %v C %v G %v T %v\n", counts["A"], counts["C"], counts["G"], counts["T"])
	// base_counts A 4 C 4 G 5 T 4
	gc := must(s.GcContent(seq))
	fmt.Printf("gc_content %.4f\n", gc)   // gc_content 0.5294
	fmt.Printf("at_content %.4f\n", 1-gc) // at_content 0.4706
}
```

The tutorial goes on from here: [Hello genomics in Go](https://learn.biolang.dev/tutorials/hello-genomics/?language=go)

## Documentation

- **Guide:** [BioLang for Go](https://biolang.dev/docs/tools/go)
- **API:** [Go API reference](https://biolang.dev/docs/tools/go-api)
- **Every function:** [every builtin as a Go method](https://biolang.dev/docs/tools/go-builtins)
- **Tutorials:** [Real analyses, shown in Go](https://learn.biolang.dev/tutorials/hello-genomics/?language=go), and [all tutorials](https://learn.biolang.dev/tutorials/)
- **Examples:** [Go samples](https://github.com/oriclabs/biolang-samples/tree/main/go)
- **Help:** [Questions and bug reports](https://github.com/oriclabs/biolang/issues)

## What is in it

- Every BioLang builtin as a method of `*Session`, documented with the
  builtin's help: `s.GcContent(seq)` is `gc_content(seq)`.
- Sequences; FASTA, FASTQ, VCF, SAM and BAM; intervals, tables and
  statistics, such as differential expression.
- Plots as SVG text, and queries to NCBI, Ensembl and UniProt.
- BioLang values as Go values: `biolang.DNA`, `biolang.Table`, slices and
  maps.
- BioLang source run in the session with `Eval`, or `EvalContext`, which
  stops when its context ends.
- A session that goroutines can share.

The module does not contain the engine: you download the C library once
(see [Install](#install)).

## On this page

- [Builtins as methods](#builtins-as-methods)
- [Tables: which genes changed](#tables-which-genes-changed)
- [Running BioLang code](#running-biolang-code)
- [Values](#values)
- [Behaviour](#behaviour)
- [Versions](#versions)
- [Only run scripts you trust](#only-run-scripts-you-trust)
- [Testing](#testing)
- [Licence](#licence)

## Builtins as methods

Every builtin is a method of `*Session`, documented with the builtin's
help: `s.GcContent(seq)` is `gc_content(seq)`. Each returns the value as Go
values (see [Values](#values)) or an `*biolang.Error`.

- **Names** are the builtin's in CamelCase: `gc_content` is `GcContent`,
  `read_fasta` is `ReadFasta`. A name `Session` already has (`Set`), one
  `go vet` expects a standard signature for (`Format`, `Scan`), and
  `String` and `Error` get `Builtin` added: `SetBuiltin`, `FormatBuiltin`,
  `ScanBuiltin`, `ErrorBuiltin`.
- **Arguments** are `any`, taking what `Call` takes. Required parameters
  come first. Go has no optional parameters, so a builtin's optional ones
  are a final `...any`, in the signature's order, as is the rest of a
  builtin that takes any number: `s.GcContent(seq, map[string]any{"ambiguous": "count"})`,
  `s.Head(list, 2)`, `s.Max(3, 7, 5)`. This keeps each method one call,
  as in BioLang, where a struct of options or functional options would need
  a type per builtin; the doc comment names the optional parameters.
- **Return types** are Go types where the builtin has one known return
  type: `GcContent` returns `(float64, error)`, `Len` `(int64, error)`,
  `Upper` `(string, error)`, `Transcribe` `(biolang.RNA, error)`,
  `ToTable` `(biolang.Table, error)`; a List is `[]any` and a Record
  `map[string]any`. The type comes from the builtin's metadata, used only
  where it and the signature agree on one type, so a builtin that returns
  different types for different arguments (`head` of a list or a table),
  or one whose type is not written down yet, returns `(any, error)`. A value
  of another type is an `*biolang.Error` of kind `ReturnTypeError` naming
  the builtin and both types (`col_max returned Nil, not Float` for an
  empty column), never a silent conversion; the one exception is an Int
  where a Float is promised (the sum of Ints), widened to a `float64`. Use
  `Call` for a builtin whose result may be nil.

The methods are generated from the builtins the library has
(`scripts/generate-sdk-methods.mjs`); each one calls its builtin by name.
`Call` does the same for any builtin, or a function the session defined,
by name, and `Eval` runs BioLang source.

## Tables: which genes changed

A `biolang.Table` is column names and rows. Here, two controls and two
treated samples:

```go
cpm := biolang.Table{
	Columns: []string{"gene", "ctrl_1", "ctrl_2", "drug_1", "drug_2"},
	Rows: [][]any{
		{"TP53", 120, 131, 262, 251},
		{"MYC", 45, 48, 46, 43},
		{"EGFR", 300, 291, 305, 298},
	},
}
result := must(s.DiffExpr(cpm, []int{0, 0, 1, 1}))
fmt.Println(result.Columns) // [gene log2fc pvalue padj mean_a mean_b]
for _, row := range result.Rows {
	fmt.Printf("%v: %.3f\n", row[0], row[1])
}
// TP53: 1.025
// MYC: -0.062
// EGFR: 0.029
```

## Running BioLang code

You don't need this to use the methods. `Eval` runs BioLang source in the
session, and `EvalContext` stops it when the context ends:

```go
s.Set("counts", biolang.Table{Columns: []string{"gene", "count"},
	Rows: [][]any{{"TP53", 120}, {"MYC", 45}}})
top, err := s.Eval("counts |> filter(|r| r.count > 100)") // a biolang.Table

ctx, cancel := context.WithTimeout(context.Background(), time.Second)
defer cancel()
_, err = s.EvalContext(ctx, "while true { }") // stopped when ctx ends
```

## Values

| BioLang | Go, coming out | Go, going in |
|---|---|---|
| nil, Bool, Str | `nil`, `bool`, `string` | the same, and nil pointers |
| Int | `int64` | any integer type (a `uint64` over 2^63 is refused) |
| Float | `float64` | `float64`, `float32` |
| List | `[]any` | any slice or array |
| Record, Map | `map[string]any` | any map with string keys |
| Set, Tuple | `biolang.Set`, `biolang.Tuple` | the same |
| DNA, RNA, Protein | `biolang.DNA`, `RNA`, `Protein` | the same |
| Table, Matrix | `biolang.Table`, `biolang.Matrix` | the same |
| anything else (Variant, Interval, Stream...) | `biolang.Opaque` (handle, type, text, fields) | passed back by handle, to the same session; `s.Release(o)` frees it early |

`6.0` stays a Float and `6` an Int. NaN and the infinities cross intact.
Sequences are checked as BioLang's `dna()` checks them. Structs are
refused; pass a map.

A Go map has no order, so a record's fields, and the columns of a table
made from a `[]map[string]any` (`s.ToTable(records)`), arrive sorted by
name. To keep the order you want, build the table in Go:
`biolang.TableFromRecords([]string{"gene", "count"}, records)`, or
`biolang.Table{Columns, Rows}`.

## Behaviour

- **Errors** are `*biolang.Error` with `Kind`, `Message`, and the `Output`
  printed before the error. A value BioLang cannot take is an error of
  kind `ArgumentError`, and so is text containing a NUL character.
- **Printing** is written to `Session.Output` (by default `os.Stdout`)
  when each call returns.
- **Goroutines:** a session may be shared; its calls take turns on its own
  engine thread, which has a large stack, so a deep recursion is an
  error and not a crash. `Interrupt` stops the running call from another
  goroutine; `EvalContext` does it when the context ends.
- **Memory:** work that does not fit in memory is an `*biolang.Error` of
  kind `MemoryError`, and the program goes on. Go through a large file as a
  stream (`s.Fastq(path)`), and bring back only what you need of it. The
  session keeps each variant of a VCF and the interval of each SAM or BAM
  read until it is released, so after each batch call `s.ReleaseAll(batch)`.

## Versions

The module lives in a subfolder, so its versions are tags with that
prefix: `sdk/go/v1.9.2` is what `go get github.com/oriclabs/biolang/sdk/go@v1.9.2`
fetches. The release workflow pushes that tag beside each `v1.9.2`. The package
checks that the library it loads speaks its interface version, so a
program fails at `Open` rather than later if the two do not match.

## Only run scripts you trust

A BioLang script can read and write files and use the network, as `bl run`
can, and there is not yet a way to switch that off for one session. Where
the library runs, and how its versions work:
[the C interface's notes](https://github.com/oriclabs/biolang/blob/main/crates/bl-ffi/README.md#versions).

## Testing

For working on the package itself, in the BioLang repository:

```sh
cargo build -p bl-ffi
cd sdk/go
go test ./...                 # BIOLANG_LIBRARY=... to test another build
go run ./example/hello ../../target/debug/biolang.dll
```

The tests run the cases every BioLang SDK runs
(`sdk/conformance/cases.json`).

## Licence

MIT ([LICENSE](https://github.com/oriclabs/biolang/blob/main/LICENSE)). The
licences of the libraries compiled into the engine are in
`THIRD_PARTY_LICENSES.txt`, in each C library archive.
