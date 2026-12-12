# BioLang

> **Warning**: BioLang is experimental and under active development. The language syntax, builtins, and APIs may change without notice between releases. Not recommended for production use yet. Feedback and bug reports are welcome.

A pipe-first domain-specific language (DSL) for bioinformatics.

BioLang is a DSL purpose-built for genomics and molecular biology. It brings
first-class biological types, 1000+ domain builtins, 21 bio API clients, and composable pipelines
to bioinformatics workflows. Write analysis scripts that read like the science
they describe.

```
let reads = read_fastq("sample_R1.fq.gz")
  |> filter(|r| mean_phred(r.quality) >= 25)
  |> collect()

let gc = reads |> map(|r| gc_content(r.seq)) |> mean()
println("Mean GC: " + str(gc))

reads
  |> filter(|r| len(r.seq) >= 50)
  |> write_fastq("filtered.fq.gz")
```

## Try it

**In the browser, nothing to install:** the [Workbench](https://biolang.dev/workbench/) has an
editor, file tree, console and plots, and runs the same interpreter as the CLI.

**On your machine:**

```bash
# Linux and macOS
curl -fsSL https://biolang.dev/install.sh | sh
```

```powershell
# Windows
iwr -useb https://biolang.dev/install.ps1 | iex
```

Or download it yourself: [latest release](https://github.com/oriclabs/biolang/releases/latest)
([all releases](https://github.com/oriclabs/biolang/releases)).

```bash
bl run analysis.bl    # run a script
bl repl               # try things interactively
bl doctor             # see what this machine has and what is missing
```

Release archives, building from source and checking a download: [Installing BioLang](https://github.com/oriclabs/biolang/blob/main/docs/install.md).

## Checked, not just claimed

- **278 [Rosalind](https://rosalind.info) problems across all four tracks: 277 solved, 1
  partial.** 276 assert Rosalind's published sample answer, and CI runs all 278 on every
  commit. At Rosalind's request the solutions are kept in a private repository; the
  [Rosalind page](https://biolang.dev/docs/examples/rosalind.html) lists every problem.
- **18 tasks written three times**, in BioLang, in Python with BioPython and in R with
  Bioconductor, with the three outputs compared: floats to 1e-6, integers and strings exactly.
- **Statistics checked against NIST's reference datasets.** `mean`, `stdev`, `anova`, `lm` and
  `nls` are compared with the certified values of 56 of the 58
  [NIST StRD](https://www.itl.nist.gov/div898/strd/) datasets on every commit. Agreement runs
  from 12 or more digits on the ordinary datasets, through 6.6 to 11 on the nonlinear fits,
  down to 2.5 on the three NIST built to break double-precision arithmetic.
- **File readers tested on the awkward cases in the format specifications**: SAM and BAM,
  VCF, GFF3, BED, FASTA and FASTQ, including multi-member gzip, every CIGAR operation and
  half-open interval arithmetic.
- **Benchmarked on 32 tasks** against BioPython and Bioconductor, with the raw results in the
  repository. Python wins on VCF and CSV text parsing, and the results say so.

The detail, the commands to reproduce it, and what this evidence does not prove:
[How BioLang is checked](https://github.com/oriclabs/biolang/blob/main/docs/verification.md).

## What is in it

- **Biological types**: DNA, RNA, Protein, Interval, Variant, Gene, AlignedRead, Quality.
- **A pipe operator**: `a |> f(b)` means `f(a, b)`, so an analysis reads top to bottom.
- **1000+ builtins**: FASTQ, FASTA, VCF, BED and GFF I/O, sequence operations, statistics,
  genomic intervals, tables, 42 plot types.
- **21 database clients**: NCBI, Ensembl, UniProt, UCSC, KEGG, STRING, PDB, Reactome, GO,
  ClinVar, gnomAD, GTEx, GEO, cBioPortal, Open Targets and more.
- **Streams and tables**: lazy reading of large files, and R-like data frames.
- **Notebooks**: Markdown and code in one `.bln` file, with HTML export and Jupyter
  import and export.
- **Tooling**: a REPL, a language server, a plugin system, and `bl upgrade`.

Examples of each: [A tour of the language](https://github.com/oriclabs/biolang/blob/main/docs/language-tour.md).

## From Python, R and other languages

Packages for Python, R, Go, .NET and Dart, and a C interface, put the same
engine inside your own program:

```python
import biolang as bl

bl.gc_content(bl.DNA("ATGCGC"))   # 0.666...
```

```r
library(biolang)

bl$gc_content(bl_dna("ATGCGC"))   # 0.666...
```

They are not on PyPI, CRAN, NuGet or pub.dev yet. Until they are, each
release carries them as files to download and install:
[BioLang from Python, R and other languages](https://github.com/oriclabs/biolang/blob/main/books/language/src/ch00c-from-other-languages.md).

## Running a script someone sent you

A `.bl` file is code. It can read environment variables, send data anywhere, and start
Python, R or a container. So `bl run <url>` does not simply run it:

```bash
bl fetch https://example.org/qc.bl    # download and describe; runs nothing
bl run https://example.org/qc.bl      # report, ask once, then run with limits
```

A fetched script may read and write under the working directory and fetch from the network.
Subprocesses, environment variables, outbound POSTs and files elsewhere are refused until
you grant them with `--allow`. This stops accidents and casual malice. It is **not** a
sandbox: the process still runs as you.

Read before relying on it: [Running code from a URL](https://github.com/oriclabs/biolang/blob/main/docs/remote-scripts.md) and
[SECURITY.md](https://github.com/oriclabs/biolang/blob/main/SECURITY.md).

## Documentation

| | |
|---|---|
| [Website](https://biolang.dev) | Getting started, tutorials, every builtin, runnable examples |
| [Language reference](https://biolang.dev/books/language/html/) | The complete guide |
| [Playground](https://biolang.dev/playground.html) | Try BioLang in the browser |
| [Installing BioLang](https://github.com/oriclabs/biolang/blob/main/docs/install.md) | Installer, release archives, building from source, verifying downloads |
| [Using the `bl` command](https://github.com/oriclabs/biolang/blob/main/docs/cli.md) | Everyday commands and reproducible recorded runs |
| [Running code from a URL](https://github.com/oriclabs/biolang/blob/main/docs/remote-scripts.md) | What a fetched script can do, and the limits of the protection |
| [A tour of the language](https://github.com/oriclabs/biolang/blob/main/docs/language-tour.md) | Bio literals, tables, intervals, API queries, graphs, notebooks |
| [How BioLang is checked](https://github.com/oriclabs/biolang/blob/main/docs/verification.md) | Rosalind, BioPython and Bioconductor agreement, NIST reference datasets, file-format tests, benchmarks |
| [Working on BioLang](https://github.com/oriclabs/biolang/blob/main/docs/development.md) | How the source is laid out |
| [BL Convert guide](https://biolang.dev/docs/tools/bl-convert.html) | Safe file conversion and optional external-tool backends |
| [Workflows](https://github.com/oriclabs/biolang-workflows) | Runnable analyses, courses, notebooks and independent validation |
| [Changelog](https://github.com/oriclabs/biolang/blob/main/CHANGELOG.md) | What changed in each release |

## License

MIT -- see [LICENSE](LICENSE).

## Contributing

BioLang is developed by [ORIC Labs](https://github.com/oriclabs). Issues and pull requests welcome.
