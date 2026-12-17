# Introduction

BioLang is a domain-specific language built for bioinformatics. It is not a general-purpose language that happens to have biology libraries — every feature, from its type system to its operators, exists because bioinformatics workflows demand it.

## Why a DSL?

Bioinformaticians spend most of their time gluing tools together: reading FASTA files, filtering variants, piping data through transformations, querying biological databases, and building reproducible pipelines. General-purpose languages require dozens of imports, boilerplate, and framework knowledge before you can write your first useful script.

BioLang eliminates that friction. A complete variant filtering workflow:

```biolang
read_vcf("data/variants.vcf")
    |> filter(|v| v.qual > 30)
    |> filter(|v| is_snp(v))
    |> filter(|v| is_transition(v))
    |> map(|v| {chrom: v.chrom, pos: v.pos, ref: v.ref_allele, alt: v.alt_allele, qual: v.qual})
    |> table()
    |> write_tsv("filtered_transitions.tsv")
```

No imports. No boilerplate. No framework. DNA, RNA, proteins, intervals, variants, and quality scores are first-class types — not strings pretending to be biology.

## Design Principles

**Pipe-first.** The `|>` operator is the backbone of BioLang. Bioinformatics is inherently a series of transformations: raw reads become aligned reads become variant calls become annotated reports. Pipes make this natural:

```biolang
let samples = [
  {id: "S1", path: "data/reads.fastq"},
  {id: "S2", path: "data/sample.fastq"}
]
samples
    |> par_map(|s| {sample: s.id, reads: read_fastq(s.path)})
    |> map(|s| {sample: s.sample, good: filter(s.reads, |r| mean_phred(r.quality) > 20)})
    |> map(|s| {sample: s.sample, mean_gc: mean(map(s.good, |r| gc_content(r.seq)))})
    |> table()
```

**Biology is built in.** DNA, RNA, protein, and quality score literals are part of the syntax. Genomic intervals and variants have dedicated types with domain-specific methods. You do not need to install a package to reverse-complement a sequence:

```biolang
let seq = dna"ATCGATCGATCG"
let rc = reverse_complement(seq)    # dna"CGATCGATCGAT"
let rna = transcribe(seq)           # rna"AUCGAUCGAUCG"
let protein = translate(rna)        # protein"IDRS"
```

**Tables are native.** Bioinformatics lives in tables — sample sheets, count matrices, variant lists, BED files. BioLang tables support column operations, grouping, summarization, and joins without any library:

```biolang
let counts = read_csv("gene_counts.csv")
    |> pivot_longer(["CTRL_1", "CTRL_2", "CTRL_3", "TREAT_1", "TREAT_2", "TREAT_3"], "sample", "count")
counts
    |> mutate("log_count", |row| log2(row.count + 1))
    |> group_by("sample")
    |> summarize(|sample, rows| {sample: sample, mean_expr: mean(map(rows, |r| r.log_count)), n_genes: len(rows)})
```

**Twenty-one bio databases at your fingertips.** NCBI, NCBI Datasets, Ensembl, UniProt, UCSC, KEGG, STRING, PDB, Reactome, Gene Ontology (QuickGO), ClinVar, gnomAD, GTEx, GEO, cBioPortal, Open Targets, COSMIC, BioMart, nf-core, BioContainers, and Galaxy ToolShed are built-in — no API keys required for most (NCBI key optional for higher rate limits, COSMIC key required):

```biolang
# requires: internet connection
# requires: NCBI_API_KEY (optional, increases rate limit)
let gene = ncbi_gene("TP53")
let pathways = reactome_pathways("TP53")
let interactions = string_network(["TP53"], 9606)
```

**Pipelines are natural.** Data flows through pipes just like a bioinformatics workflow. No separate workflow engine needed — compose operations with `|>` and use `group_by`, `count_by`, and `filter_by` for efficient data processing:

```biolang
# Complete QC pipeline in 5 lines
let reads = read_fastq("data/reads.fastq") |> collect()
let passed = reads |> filter(|r| mean_phred(r.quality) >= 25)
let gc_vals = passed |> map(|r| gc_content(r.seq))
println(f"Passed: {len(passed)}/{len(reads)}")
println(f"Mean GC: {mean(gc_vals)}")
```

<!-- block-equivalents: book-intro-qc-pipeline -->
<details>
<summary>The same in BioPython and Bioconductor, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*BioPython*

```python
# The example files, from biolang.dev, unless they are already here.
import os, urllib.request
os.makedirs("data", exist_ok=True)
for name in ["reads.fastq"]:
    if not os.path.exists(f"data/{name}"):
        request = urllib.request.Request(f"https://biolang.dev/books/data/{name}", headers={"User-Agent": "biolang-docs"})
        with urllib.request.urlopen(request) as response, open(f"data/{name}", "wb") as out:
            out.write(response.read())

from statistics import fmean

from Bio import SeqIO
from Bio.SeqUtils import gc_fraction

# Complete QC pipeline
reads = list(SeqIO.parse("data/reads.fastq", "fastq"))
passed = [r for r in reads if fmean(r.letter_annotations["phred_quality"]) >= 25]
gc_vals = [gc_fraction(r.seq) for r in passed]
print(f"Passed: {len(passed)}/{len(reads)}")
print(f"Mean GC: {fmean(gc_vals)}")
```

*Bioconductor*

```r
# The example files, from biolang.dev, unless they are already here.
dir.create("data", showWarnings = FALSE)
for (name in c("reads.fastq")) {
  if (!file.exists(file.path("data", name))) {
    download.file(paste0("https://biolang.dev/books/data/", name), file.path("data", name), mode = "wb", quiet = TRUE)
  }
}

library(ShortRead)

# A number written as BioLang and Python write it: the shortest digits that
# read back as the same double
num <- function(x) {
  if (x == trunc(x)) return(sprintf("%.1f", x))
  for (d in 15:17) {
    s <- sprintf("%.*g", d, x)
    if (as.numeric(s) == x) return(s)
  }
}

# Complete QC pipeline
reads <- readFastq("data/reads.fastq")
mean_phred <- rowMeans(as(quality(reads), "matrix"), na.rm = TRUE)
passed <- reads[mean_phred >= 25]
gc_vals <- as.numeric(letterFrequency(sread(passed), "GC", as.prob = TRUE))
print(paste0("Passed: ", length(passed), "/", length(reads)))
# sum / n, as BioLang and Python do; R's mean() adds a correction pass that
# can change the last digit
print(paste0("Mean GC: ", num(sum(gc_vals) / length(gc_vals))))
```

</details>
<!-- /block-equivalents -->

**Fast without trying.** BioLang is implemented in Rust with native I/O. On benchmarks against Python (BioPython) and R (Bioconductor) across 32 tasks, BioLang 1.9.1 is **34.4x** faster on ENCODE peak overlap, **11.9x** on protein k-mers, **2.3x** on GC content across 51 MB, and **2.0x** on k-mer counting (Linux GitHub runner, whole-script times, December 2026), and faster than R on every task with an R version, while using 50–70% fewer lines of code. Python wins on GFF3, VCF and ClinVar parsing, and on Windows, where each `bl` process takes about 90 ms to start, it wins every task that takes it under 100 ms. See [Benchmarks & Correctness](./ch19-benchmarks.md) for full results, methodology, and three-way correctness validation.

**Streams handle scale.** `fastq()` and the other stream readers hand over one record at a time, so a 100 GB FASTQ never has to fit in memory. Here only the per-read GC values are collected, never the reads:

```biolang
fastq("data/reads.fastq")
    |> filter(|r| mean_phred(r.quality) > 25)
    |> map(|r| gc_content(r.seq))
    |> collect()
    |> mean()
```

## Who This Book Is For

This book is for bioinformaticians, computational biologists, and genomics researchers who want to write analysis scripts faster and more clearly. You do not need deep programming experience — if you have used R, Python, or shell scripts for bioinformatics, you will feel at home.

Every example in this book uses real biological data and real analysis tasks. There are no toy examples. By the end, you will be able to:

- Process sequencing data (FASTA, FASTQ, BAM, VCF, BED, GFF)
- Query biological databases directly from your scripts
- Build reproducible analysis pipelines
- Perform statistical analysis on expression and variant data
- Scale to large datasets using streams and parallel operations
- Extend BioLang with plugins in Python, R, or TypeScript

## Running the Examples

Install BioLang — this needs nothing installed beforehand:

```bash
curl -fsSL https://biolang.dev/install.sh | sh
```

On Windows:

```powershell
iwr -useb https://biolang.dev/install.ps1 | iex
```

Or, if you already have Rust and would rather build it:

```bash
cargo install --git https://github.com/oriclabs/biolang bl-cli
```

[Chapter 1](ch01-getting-started.md) covers the options in more detail. You can
also skip installing altogether and run every example in the browser at
[biolang.dev/workbench](https://biolang.dev/workbench/).

Run any example from this book:

```bash
bl run example.bl
```

Or use the interactive REPL:

```bash
bl repl
```

Every block labeled `biolang` or `bio` is syntax-checked against the current
BioLang parser. Conceptual workflows and deliberate error demonstrations are
labeled as text rather than executable BioLang.

### Sample Data

Many examples in this book reference files like `contigs.fa`, `reads.fq`, `calls.vcf`,
and `gene_counts.csv`. BioLang ships with sample data for all of these in the
`examples/sample-data/` directory:

```
examples/sample-data/
  contigs.fa          4 assembled contigs (FASTA)
  reads.fq            8 sequencing reads with quality scores (FASTQ)
  calls.vcf           12 variants across 5 chromosomes (VCF)
  promoters.bed       10 promoter regions (BED)
  chip_peaks.bed      7 ChIP-seq peaks (BED)
  annotations.gff     16 gene features for 6 genes (GFF3)
  samples.csv         6-sample sheet with conditions and batches (CSV)
  gene_counts.csv     15 cancer genes × 6 samples expression matrix (CSV)
  counts.tsv          8 genomic region read counts (TSV)
  data.sam            6 SAM alignment records with headers (SAM)
```

To run the quickstart script that exercises all sample data:

```bash
bl run examples/quickstart.bl
```

When a book example references a bare filename like `read_fasta("data/sequences.fasta")`,
you can substitute the sample data path:

```biolang
let sequences = read_fasta("data/sequences.fasta")
```
