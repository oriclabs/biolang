# How BioLang is checked

Three kinds of evidence: published answers, agreement with the tools people already use, and measured speed.

## Verified against Rosalind

[Rosalind](https://rosalind.info) is the bioinformatics problem set used in teaching
worldwide. These problems are not mine to choose, and the answers are not mine to mark: 276
of the 278 solutions assert Rosalind's published sample answer, and CI runs every one on each
commit. Rosalind asks that solutions not be published outside its site, so they are kept in a
private repository; the [Rosalind page](https://biolang.dev/docs/examples/rosalind.html) says
what that means and lists every problem, and the "Rosalind (private solutions)" job in
[CI](https://github.com/oriclabs/biolang/actions/workflows/ci.yml) shows each one passing.

| Track | Covered | |
|---|---|---|
| [Armory](https://biolang.dev/docs/examples/rosalind-armory.html) | **15 / 15** | 14 solved, 1 partial (MEME) |
| [Algorithmic Heights](https://biolang.dev/docs/examples/rosalind-algorithmic-heights.html) | **34 / 34** | complete |
| [Stronghold](https://biolang.dev/docs/examples/rosalind-stronghold.html) | **105 / 105** | complete |
| [Textbook Track](https://biolang.dev/docs/examples/rosalind-textbook.html) | **124 / 124** | complete |

**278 problems; 276 assert their answer.** 274 run with no network. The other four reach out to
NCBI or UniProt, so CI runs them against recorded responses, and live in a separate advisory job
rather than gating the build on a remote service being up. Two of those, GBK and FRMT, assert
nothing: the GenBank records they query change, so there is no fixed answer. MEME is partial:
BioLang has no probabilistic motif discovery, so it finds the exact substrings shared by every
input instead of a MEME position-weight motif.

**Through the SDKs.** 65 of the problems are also solved in Python, R, JavaScript, React Native,
C#, Go and Dart: 14 of the Armory, 21 of the Stronghold and 30 of the Textbook Track. They are the
ones where BioLang's biology functions do the work, and each solution calls the SDK's own methods,
with no BioLang code. CI runs them on every commit and compares 63 answers with Rosalind's, on the
score alone where several alignments or paths are equally good. GBK and FRMT read NCBI records
that change, so they run against recorded responses and have no lasting answer to compare. React
Native's run in Node here, over the same C library, not on a phone.

Writing them is also what surfaced most of the language fixes in recent releases: `{}`
parsing as a block rather than an empty map, quadratic `push` and `unique`, and an
alignment builtin that could not reach a substitution matrix.

Problem statements belong to rosalind.info — each solution paraphrases Given/Return in a line
or two and links to the original rather than reproducing it.

## Checked against BioPython and Bioconductor

Rosalind answers the question "is this right against a published answer". The other half is
whether it agrees with the tools people already use. [`benchmarks/correctness/`](../benchmarks/correctness)
holds 23 tasks — GC content, k-mer counts, VCF filtering, reverse complement, translation,
group-by aggregation, GFF feature counts, sequence stats, interval merges — each written in
BioLang and in Python with BioPython, and all but three in R with Bioconductor. All emit JSON and
a recursive comparator checks them: floats to 1e-6, integers and strings exactly.

Fourteen run on generated data; the [other nine](../benchmarks/correctness/real_world) use real genomes
and variant sets from NCBI, ClinVar and ENCODE, which is where the awkward cases live —
non-standard bases, multi-allelic variants, overlapping bacterial genes.

```bash
cd benchmarks/correctness && ./validate.sh          # generated data
python download_real_data.py && ./validate_real.sh  # real data (~25 MB)
```

Agreement is strong evidence, not proof: it adopts BioPython's and Bioconductor's conventions as
the reference, and a shared misreading of a format would stay invisible to it.

## Verified against NIST StRD

The [NIST Statistical Reference Datasets (StRD)](https://www.itl.nist.gov/div898/strd/) provide
certified answers for summary statistics, one-way ANOVA, and linear and nonlinear least-squares
regression, worked out in 500-digit arithmetic and published to 15 significant digits (11 for
the nonlinear ones) — including deliberately ill-conditioned datasets (`NumAcc4`, `SmLs07`–`SmLs09`,
`Longley`, `Wampler1`–`Wampler5`, and the degree-10 `Filip` polynomial).

| Category | Covered | What it checks |
|---|---|---|
| Univariate summary statistics | **9 / 9** | `mean()` and `stdev()`. The lag-1 autocorrelation is computed in the test script from `mean()`; `cor()` and `pearson_correlation()` are only checked to land within 0.05 of it |
| One-way ANOVA | **11 / 11** | `anova()` df, SS between/within, F-statistic, $R^2$ |
| Linear least squares | **9 / 11 with `lm()`** | `lm()` coefficients, standard errors, $R^2$, F-statistic. `lm()` always fits an intercept, so the two through-origin datasets (`NoInt1`, `NoInt2`) are fitted by formulas written in the test script and check BioLang's arithmetic, not a builtin |

All **31 / 31** datasets in those three categories are checked against NIST's unmodified `.dat`
files (`tests/data/nist-strd/`, public domain) in `crates/bl-runtime/tests/nist_strd_tests.rs` on
every commit. The 27 nonlinear datasets are checked in `crates/bl-runtime/tests/nist_nls_tests.rs`
and described below.

Running NIST StRD immediately surfaced real numerical bugs: `lm()` had been solving the normal
equations $X^T X \beta = X^T y$ (giving 0 digits on `Filip` and losing accuracy on `Longley` and
`Wampler1`), `pearson_correlation()` used a single-pass formula susceptible to cancellation, and
`mean()`/`variance()`/`anova()` accumulated uncompensated sums. Switching `lm()` to column-scaled
Householder QR with pivoting and `mean()`/`variance()`/`anova()`/`pearson_correlation()` to
shifted Neumaier compensated two-pass sums brought all 31 datasets within the accuracy each test
requires.

That accuracy is not the same everywhere. Each check has a floor in matching significant digits
(NIST's log relative error), set per dataset in the test file: 12 or more for every mean, 7.5 to
14 for standard deviations, 7 to 11 for most ANOVA results, 9 for `Longley`, 5 for `Filip`, 4 to
8 for `Wampler1`–`Wampler5`, and 2.5 for the three hardest ANOVA datasets (`SmLs07`–`SmLs09`),
whose values differ only in the 13th digit. Standard errors are not checked for `Wampler1` and
`Wampler2`, which are exact fits.

### Nonlinear least squares

`nls()` fits each of NIST's 27 nonlinear datasets, with the model written in BioLang as NIST
states it, from both starting points NIST publishes: one far from the answer and one nearer.

| From | Fitted | Matching digits: parameters | standard errors | residual sum of squares |
|---|---|---|---|---|
| The nearer start | **27 / 27** | 6.6 to 11 | 7.0 to 10.6 | 9.9 to 11 |
| The farther start | **25 / 27** | 6.9 to 11 | 7.0 to 10.6 | 9.9 to 11 |

The tests require 6 digits for parameters and standard errors and 9 for the residual sum of
squares. NIST certifies 11.

The two it does not fit from the farther start are reported as failures, not as answers:

- `BoxBOD` from (1, 1): the rate parameter runs away until the curve is a flat line. That is a
  stationary point, and `nls()` refuses it as a flat region instead of calling it a fit.
- `MGH10` from 25,000-fold away: no minimum is found in 1,000 iterations, and `nls()` says so.

One qualification: `Lanczos1` is generated data that its model fits exactly, so its certified
residual sum of squares (1.4e-25) is rounding in the 14th digit of the data. BioLang's
parameters agree to 10 digits there; the residual and standard errors are checked only for
being that small, since nothing reproduces rounding noise digit for digit.

`nls()` uses Levenberg-Marquardt with derivatives taken numerically, so it will not reach all 11
certified digits; packages that are handed analytic derivatives can.

## Bio format and interval conformance (`hts-specs` & `bedtools`)

`crates/bl-runtime/tests/bio_conformance_tests.rs` checks BioLang's native bio I/O and interval
builtins against specification corner cases on every commit:

- **BED & genomic intervals (`bedtools` semantics):** 0-based half-open `[start, end)` bookended
  non-overlap, nested intervals, multi-chromosome isolation, `track`/`browser` headers,
  multi-member `.bed.gz`, strand-aware `extend_interval()` / `flank()`, `coord_bed` ↔ `coord_gff`
  conversions, and malformed BED rejection in `validate()`.
- **VCF 4.2/4.3 (`hts-specs`):** quoted `=` inside meta-header descriptions, multi-allelic `ALT`,
  missing `.` fields, bare `INFO` flags and multi-value lists, multi-member `.vcf.gz`, and
  malformed VCF rejection.
- **SAM / BAM (`hts-specs` / `htslib`):** `@HD`/`@SQ`/`@RG` headers, all CIGAR ops
  (`=`, `X`, `I`, `D`, `S`, etc.), unmapped reads, real BGZF-compressed binary BAM v1 parity with
  SAM, and BGZF BAM validation.
- **GFF3 & FASTA/FASTQ edge cases:** stopping feature parsing at `##FASTA`, `.gff3.gz`, IUPAC
  ambiguity bases, CRLF multi-line FASTA, `@` and `+` inside FASTQ quality strings, and
  multi-member `.fa.gz` / `.fq.gz`.

Writing these checks exposed real format bugs: `read_bed()`, `read_gff()`, and `read_vcf()` did
not decompress `.gz` files, `read_gff()` did not stop at `##FASTA`, `validate()` rejected every
BGZF-compressed BAM file because it checked raw bytes for `BAM\x01`, and `flank()` ignored strand
for `"5'"` and `"3'"`. All five were fixed.

## Benchmarks

Benchmarked against Python (BioPython) and R (Bioconductor) on 32 bioinformatics tasks using real-world data (NCBI, UniProt, ClinVar, ENCODE). Correctness validated on both synthetic and real biological data (E. coli K-12, S. cerevisiae, ClinVar) with 9-task three-way comparison.

| Task | Linux BL / Py | Linux | Windows BL / Py | Windows |
|---|---|---|---|---|
| ENCODE Peak Overlap | 0.159s / 5.477s | **34.4x** | 0.217s / 5.119s | **23.6x** |
| Protein K-mers | 0.020s / 0.238s | **11.9x** | 0.105s / 0.273s | **2.6x** |
| E. coli Genome Stats | 0.047s / 0.263s | **5.6x** | 0.132s / 0.297s | **2.2x** |
| GC Content (51 MB) | 0.591s / 1.375s | **2.3x** | 0.677s / 1.168s | **1.7x** |
| K-mer Counting (21-mers) | 14.893s / 29.391s | **2.0x** | 15.465s / 26.052s | **1.7x** |
| GFF3 Ensembl chr22 | 0.121s / 0.069s | Py 1.8x | 0.175s / 0.092s | Py 1.9x |
| VCF (2.3 MB) | 0.030s / 0.023s | Py 1.3x | 0.123s / 0.037s | Py 3.3x |

BioLang 1.9.1, measured 2026-12-17 on GitHub-hosted runners (`ubuntu-24.04` and
`windows-2025`, AMD EPYC 7763, 4 vCPU) with Python 3.12, Biopython 1.88, R 4.6.2 and
Bioconductor 3.24; best of 3, whole-script times. BioLang is faster than Python on 27 of
32 tasks on Linux and 19 of 32 on Windows, and faster than R on all 21 tasks with an R
version. Python wins GFF3, VCF and ClinVar parsing on both. On Windows each `bl` process
takes about 90 ms to start (about 8 ms on Linux), so BioLang loses every task Python
finishes in under 100 ms there. BioLang scripts average **50-70% fewer lines** of code.

Read from `benchmarks/results/latest/{linux,windows}/scores.yaml`, which the suite
writes. The speedups are smaller than in the August 2026 set (k-mer counting 3.3x then),
which ran bl 1.0 and 1.1 on an Intel i9-12900K desktop and is kept in
`benchmarks/results/archive/2026-08/`; the two are not like-for-like.

See the [full benchmark results](https://biolang.dev/benchmarks.html) for all 32 tasks across Linux and Windows, methodology, and correctness validation. Raw data and reproducible scripts in [`benchmarks/`](benchmarks/).

---

[Back to the README](../README.md)
