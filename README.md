# BioLang

[![Listed on bio.tools](https://img.shields.io/badge/bio.tools-biolang-blue)](https://bio.tools/biolang)

> **Warning**: BioLang is experimental and under active development. The language syntax, builtins, and APIs may change without notice between releases. Not recommended for production use yet. Feedback and bug reports are welcome.

A pipe-first domain-specific language (DSL) for bioinformatics.

BioLang is a DSL purpose-built for genomics and molecular biology. It brings
first-class biological types, 1,300+ builtins, 21 bio API clients, and composable pipelines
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

**[All downloads](https://github.com/oriclabs/biolang/blob/main/docs/downloads.md)**: `bl` for each system, the packages for other languages, and the C library.
Older versions are on the [releases page](https://github.com/oriclabs/biolang/releases).

```bash
bl run analysis.bl    # run a script
bl repl               # try things interactively
bl doctor             # see what this machine has and what is missing
```

Release archives, building from source and checking a download: [Installing BioLang](https://github.com/oriclabs/biolang/blob/main/docs/install.md).

## Checked, not just claimed

- **278 [Rosalind](https://rosalind.info) problems across all four tracks: 277 solved, 1
  partial.** 276 assert Rosalind's published sample answer, and CI runs all 278 on every
  commit. 65 of them are also solved in Python, R, JavaScript, React Native, C#, Go and
  Dart, with each SDK's own methods. At Rosalind's request the solutions
  are kept in a private repository; the
  [Rosalind page](https://biolang.dev/docs/examples/rosalind.html) lists every problem.
- **23 tasks compared with Python and R**, 14 on generated data and 9 on real genomes and
  variant sets. Each is written again with BioPython, and most with Bioconductor: floats agree
  to 1e-6, integers and strings exactly. Nearly 300 shorter examples are compared the same way.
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
- **1,300+ builtins**: sequence operations, genomic intervals, statistics, tables and more
  than 40 plot types.
- **File formats**: FASTQ, FASTA, SAM, BAM, CRAM, VCF, BED, GFF, GenBank, EMBL, BLAST and
  HMMER results, alignments, trees, PDB and mmCIF structures, `.h5ad`, mzML and Excel.
- **RNA-seq and regression models**: negative-binomial and log-value models for any design,
  `lm`, `glm` and mixed-effects models.
- **21 database clients**: NCBI, Ensembl, UniProt, UCSC, KEGG, STRING, PDB, Reactome, GO,
  ClinVar, gnomAD, GTEx, GEO, cBioPortal, Open Targets and more.
- **Streams and tables**: lazy reading of large files, and R-like data frames.
- **Notebooks**: Markdown and code in one `.bln` file, with HTML export and Jupyter
  import and export.
- **Tooling**: a REPL, a language server, a plugin system, and `bl upgrade`.

Examples of each: [A tour of the language](https://github.com/oriclabs/biolang/blob/main/docs/language-tour.md).

## From Python, R and other languages

Packages for other languages put the same engine inside your own program:

| Language | Install |
|---|---|
| [Python](https://biolang.dev/docs/tools/python.html) 3.9+ | `pip install biolang` |
| [R](https://biolang.dev/docs/tools/r.html) | `install.packages("biolang", repos = c("https://oriclabs.r-universe.dev", "https://cloud.r-project.org"))` |
| [JavaScript](https://biolang.dev/docs/tools/javascript.html) | `npm install biolang` |
| [.NET](https://biolang.dev/docs/tools/dotnet.html) 8+ | `dotnet add package BioLang` |
| [Dart and Flutter](https://biolang.dev/docs/tools/dart.html) | `dart pub add biolang` or `flutter pub add biolang` |
| React Native | `npm install @biolang/react-native` |
| [Go](https://biolang.dev/docs/tools/go.html) | `go get github.com/oriclabs/biolang/sdk/go`, and the C library from the [latest release](https://github.com/oriclabs/biolang/releases/latest) |
| [C](https://biolang.dev/docs/tools/c.html), and any language that can call it | the C library from the [latest release](https://github.com/oriclabs/biolang/releases/latest) |

```python
import biolang as bl

bl.gc_content(bl.DNA("ATGCGC"))   # 0.666...
```

```r
library(biolang)

bl$gc_content(bl_dna("ATGCGC"))   # 0.666...
```

Which to pick, and how values cross between the languages:
[BioLang from other languages](https://biolang.dev/docs/tools/sdks.html). Worked examples
in each language, with their output: [biolang-samples](https://github.com/oriclabs/biolang-samples).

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
| [Downloads](https://github.com/oriclabs/biolang/blob/main/docs/downloads.md) | Every file and package, by system and language |
| [Installing BioLang](https://github.com/oriclabs/biolang/blob/main/docs/install.md) | Installer, release archives, building from source, verifying downloads |
| [Using the `bl` command](https://github.com/oriclabs/biolang/blob/main/docs/cli.md) | Everyday commands and reproducible recorded runs |
| [Running code from a URL](https://github.com/oriclabs/biolang/blob/main/docs/remote-scripts.md) | What a fetched script can do, and the limits of the protection |
| [A tour of the language](https://github.com/oriclabs/biolang/blob/main/docs/language-tour.md) | Bio literals, tables, intervals, API queries, graphs, notebooks |
| [How BioLang is checked](https://github.com/oriclabs/biolang/blob/main/docs/verification.md) | Rosalind, BioPython and Bioconductor agreement, NIST reference datasets, file-format tests, benchmarks |
| [Working on BioLang](https://github.com/oriclabs/biolang/blob/main/docs/development.md) | How the source is laid out |
| [BL Convert guide](https://biolang.dev/docs/tools/bl-convert.html) | Safe file conversion and optional external-tool backends |
| [Samples](https://github.com/oriclabs/biolang-samples) | The same analyses in every supported language, and phone apps |
| [Workflows](https://github.com/oriclabs/biolang-workflows) | Runnable analyses, courses, notebooks and independent validation |
| [bio.tools entry](https://bio.tools/biolang) | BioLang in the registry of life science software; cite it as `biotools:biolang` |
| [How to cite](https://github.com/oriclabs/biolang/blob/main/CITATION.cff) | The citation, for papers and reference managers |
| [Changelog](https://github.com/oriclabs/biolang/blob/main/CHANGELOG.md) | What changed in each release |

## License

MIT -- see [LICENSE](LICENSE).

## Contributing

BioLang is developed by [ORIC Labs](https://github.com/oriclabs). Issues and pull requests welcome.
