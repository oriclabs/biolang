# Benchmarks & Correctness

BioLang is benchmarked against Python (BioPython) and R (Bioconductor) on 32 bioinformatics tasks spanning sequence I/O, k-mer analysis, interval overlaps, variant processing, and multi-step pipelines. All results are reproducible from the `benchmarks/` directory.

Every number below comes from `benchmarks/results/latest/linux/scores.yaml` and `benchmarks/results/latest/windows/scores.yaml`, which the benchmark runner writes. If a figure here disagrees with those files, the files are right.

## Test Environment

Measured 2026-12-17 with BioLang 1.9.1 (the released binary, checksum-verified) by the repository's benchmark workflow on GitHub-hosted runners. Both runners have an AMD EPYC 7763 with 4 vCPU (2 cores, 4 threads). Each task is the best of 3 runs.

### Linux

- GitHub runner `ubuntu-24.04`, 15 GB RAM, Linux 7.0 (Azure kernel)
- Python 3.12.16 with Biopython 1.88; R 4.6.2 with Bioconductor 3.24

### Windows

- GitHub runner `windows-2025` (Windows Server 2025, build 26100), 16 GB RAM
- Python 3.12.10 with Biopython 1.88; R 4.6.2 with Bioconductor 3.24

The earlier set, measured in August 2026 with bl 1.0.0 (Linux) and bl 1.1.0 (Windows) on an Intel i9-12900K desktop, is kept in `benchmarks/results/archive/2026-08/`. It is not like-for-like with this one: different hardware, a desktop rather than a shared cloud VM, and different versions of every tool.

## Read the times before the ratios

These are **whole-script** times: interpreter startup and library imports included, because that is what a one-off analysis actually costs. `import Bio` is a large part of every Python time, and BioLang starts in a few milliseconds on Linux.

That framing flatters BioLang on small inputs. A 26.9x on a 30 KB FASTA on Linux (0.008s against 0.215s) is mostly a measurement of Python's start-up. The k-mer rows, where real work dominates the launch, are the ones worth comparing.

## Results Summary

BioLang is faster than Python on 27 of the 32 tasks on Linux and 19 of 32 on Windows. It is faster than R on all 21 tasks that have an R version, on both platforms.

### Where BioLang Wins

The Rust I/O engine (noodles) and native 2-bit DNA encoding deliver the biggest gains on (Linux):

| Task | BioLang | Python | Speedup |
|---|---|---|---|
| ENCODE Peak Overlap | 0.159s | 5.477s | **34.4x** |
| Protein K-mers | 0.020s | 0.238s | **11.9x** |
| FASTQ QC Pipeline | 1.032s | 7.887s | **7.6x** |
| FASTQ QC | 0.764s | 4.867s | **6.4x** |
| E. coli Genome Stats | 0.047s | 0.263s | **5.6x** |
| FASTA gzipped (1.3 MB) | 0.057s | 0.258s | **4.5x** |
| GC Content (51 MB) | 0.591s | 1.375s | **2.3x** |
| K-mer Counting (21-mers) | 14.893s | 29.391s | **2.0x** |
| Chr22 21-mer Count | 21.491s | 43.224s | **2.0x** |

The last two are the load-bearing rows. They run long enough that startup is a rounding error, and they are the ones to cite.

These speedups are smaller than the August set's (k-mer counting 3.3x then, 2.0x now; GC content 5.8x then, 2.3x now): on the runners BioLang's times rose more than Python's. ENCODE peak overlap is the one that widened.

### Where Python Wins

Python's `csv`, `re` and `dict` are heavily optimised C extensions, and on text-heavy parsing they win outright (Linux):

| Task | BioLang | Python | Result |
|---|---|---|---|
| GFF3 Ensembl chr22 | 0.121s | 0.069s | Py 1.8x faster |
| GFF3 (1.7 MB) | 0.039s | 0.028s | Py 1.4x faster |
| VCF (2.3 MB) | 0.030s | 0.023s | Py 1.3x faster |
| ClinVar + Ensembl Annotation | 0.079s | 0.061s | Py 1.3x faster |
| ClinVar Variants | 0.159s | 0.136s | Py 1.2x faster |

GFF3 parsing is still the clearest gap, now 1.8x on Ensembl chr22 against 8.2x in August.

### Windows

On Windows BioLang wins 19 of 32. The difference from Linux is process start-up: the 30 KB FASTA parse, almost all of it start-up, takes 0.090s on the Windows runner and 0.008s on Linux, so each `bl` process costs about 90 ms there against about 8 ms. Every task carries it, and BioLang loses every task that Python finishes in under 100 ms (nine of them, among them CSV, CSV join, BED overlap and the RNA-seq and multi-sample pipelines). It also loses ClinVar Variants, Variant Annotation, VCF Filtering (0.159s against 0.133s) and, narrowly, FASTA Large (0.485s against 0.471s): 13 losses in all. The longer tasks keep their lead:

| Task | BioLang | Python | R | Result |
|---|---|---|---|---|
| ENCODE Peak Overlap | 0.217s | 5.119s | -- | **23.6x** |
| FASTQ QC Pipeline | 1.177s | 7.509s | -- | **6.4x** |
| FASTQ QC | 0.961s | 4.655s | 4.174s | **4.8x** |
| GC Content (51 MB) | 0.677s | 1.168s | 2.371s | **1.7x** |
| Chr22 21-mer Count | 21.917s | 38.536s | -- | **1.8x** |
| K-mer Counting | 15.465s | 26.052s | -- | **1.7x** |
| VCF (2.3 MB) | 0.123s | 0.037s | 0.216s | Py 3.3x faster |
| GFF3 (1.7 MB) | 0.109s | 0.043s | 0.328s | Py 2.5x faster |
| GFF3 Ensembl chr22 | 0.175s | 0.092s | -- | Py 1.9x faster |

The GFF3 weakness reproduces on both platforms, which is the useful thing about running the suite twice.

The Windows runner starts processes directly (`System.Diagnostics.Process`). Earlier editions of this chapter blamed Windows for about a second of overhead per invocation; that was PowerShell's `Start-Process -Wait` in the old runner, which cost both languages equally and has been gone since the August set.

## Code Conciseness

BioLang scripts average 50-70% fewer lines of code than equivalent Python for the same analysis task. This comes from pipe-first syntax, built-in bio types, and higher-order functions on streams.

## Correctness Validation

A fast wrong answer is no use. `benchmarks/correctness/` checks BioLang's answers against Python (BioPython, SciPy, pandas) and R (Bioconductor and base R), each written independently, in four suites:

| Suite | Cases | What it compares |
|---|---|---|
| Synthetic | 14 vs Python, 12 vs R | whole tasks on generated files |
| Real data | 9 vs Python, 8 vs R | the same tasks on NCBI, ClinVar and ENCODE files |
| One-liners | 94 vs Python, 92 vs R | single expressions from the reference, on literal inputs and the example files |
| Guide blocks | 201 vs Python, 201 vs R | the guides' examples and 71 from this book, every printed line |

The examples in this book with a "The same in BioPython and Bioconductor" panel are among the guide blocks: the panel is only added when all three printed the same, and the check fails if the example is edited afterwards without running it again. The one-liners and the synthetic tasks also run through the Python and R packages, so their conversions are checked along with the engine. The two R one-liners without an R case are differences of convention, recorded as such.

### Synthetic Data Validation

Uses generated test data with controlled inputs for deterministic comparison:

| Task | What it checks | Tolerance | R |
|---|---|---|---|
| `gc_content` | GC% per sequence from FASTA | float ±1e-6 | yes |
| `kmer_count` | Canonical 5-mer counts from DNA | exact integer | -- |
| `vcf_filter` | Filter VCF by QUAL>=30, count per chrom | exact integer | yes |
| `reverse_complement` | Reverse complement of DNA sequences | exact string | yes |
| `translate` | DNA→protein translation | exact string | yes |
| `csv_groupby` | Group-by aggregation (count, mean) | float ±1e-6 | yes |
| `gff_features` | Count features by type from GFF | exact integer | yes |
| `sequence_stats` | N50, total length, GC from FASTA | float ±1e-6 | yes |
| `bed_intervals` | BED parse, span, merge overlapping | exact integer | yes |

### Real-World Data Validation

Uses actual biological data from NCBI and ClinVar to test edge cases that synthetic data misses — non-standard bases, multi-allelic variants, overlapping bacterial genes, and variable naming conventions:

| Task | Real Data Source | Tolerance | R |
|---|---|---|---|
| `gc_content` | S. cerevisiae genome (16 chromosomes) | float ±1e-6 | yes |
| `kmer_count` | E. coli K-12 genome (50 KB) | exact integer | -- |
| `vcf_filter` | ClinVar VCF (5,000 variants, pathogenic filter) | exact integer | yes |
| `reverse_complement` | S. cerevisiae (5 chroms, 200bp each) | exact string | yes |
| `translate` | S. cerevisiae (3 chroms, 99bp each) | exact string | yes |
| `csv_groupby` | ClinVar variants CSV (group by significance) | float ±1e-6 | yes |
| `gff_features` | E. coli K-12 GFF3 annotation | exact integer | yes |
| `sequence_stats` | S. cerevisiae genome | float ±1e-6 | yes |
| `bed_intervals` | E. coli gene BED (derived from GFF) | exact integer | yes |

Real-world data is downloaded automatically via `python download_real_data.py` (~25 MB total from NCBI FTP).

### How It Works

Each task has three implementations — BioLang, Python, and R — that compute the same result and output JSON to stdout. A recursive comparator checks:

- **Floats**: ±1e-6 tolerance
- **Integers**: exact match
- **Strings**: exact match
- **Dicts/lists**: recursive key-by-key comparison

### Running Validation

```bash
# Synthetic data validation
cd benchmarks/correctness
./validate.sh [bl_binary] [python_binary] [rscript_binary]

# Real-world data validation
python download_real_data.py
./validate_real.sh [bl_binary] [python_binary] [rscript_binary]

# Windows
.\validate.ps1 [-BL bl] [-PY python] [-RS Rscript]
.\validate_real.ps1 [-BL bl] [-PY python] [-RS Rscript]
```

R tests are skipped automatically if R/Bioconductor is not installed.

## Reproducing Benchmarks

```bash
# Generate synthetic test data
python benchmarks/generate_data.py

# Run all benchmarks (Linux)
cd benchmarks && ./run_all.sh

# Run correctness validation (synthetic)
cd benchmarks/correctness && ./validate.sh

# Run correctness validation (real-world)
python download_real_data.py && ./validate_real.sh
```

Each run writes timestamped files to `benchmarks/results/` and copies `scores.yaml`, `summary.md` and the per-category reports (`lang_<category>_*` for the language tasks, `pipe_<category>_*` for the pipelines) to `benchmarks/results/latest/{linux,windows}/`. Earlier published sets are under `benchmarks/results/archive/`.

The published figures come from `.github/workflows/benchmarks.yml`, which runs the suite on GitHub-hosted Linux and Windows runners against a released, checksum-verified `bl`.

## Methodology

- **Timing**: Best of 3 wall-clock runs
- **Data**: Mix of synthetic (generated) and real-world (NCBI, ClinVar, ENCODE, Ensembl)
- **K-mers**: BioLang uses canonical (strand-agnostic) 21-mers; Python uses forward-only — BioLang does strictly more work
- **Fair comparison**: Same input files, same output format, same machine (one GitHub-hosted runner per platform)
- **Correctness**: four suites (synthetic, real-world, one-liners, guide blocks) check that BioLang, Python and R give the same answers
