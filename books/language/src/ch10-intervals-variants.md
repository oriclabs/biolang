# Genomic Intervals and Variants

Two data types sit at the heart of genomic analysis: intervals (regions on a
chromosome) and variants (differences from a reference). BioLang provides
built-in types and operations for both, including interval trees for fast
overlap queries and variant classification functions that handle the full
spectrum from SNPs to complex structural events.

## Genomic Intervals

An interval represents a contiguous region on a chromosome. Create one with
the `interval()` constructor.

```biolang
let promoter = interval("chr1", 11869, 14409)
let exon = interval("chr1", 11869, 12227, "+")
```

### Interval Fields

Every interval has `chrom`, `start`, `end`, and `strand`. Attach names, scores,
or other annotations to table rows before building an interval tree.

```biolang
let region = interval("chr7", 55181000, 55182000, "+")

println(region.chrom)   # chr7
println(region.start)   # 55181000
println(region.end)     # 55182000
println(region.strand)  # +

let width = region.end - region.start
println("Width: " + str(width) + " bp")
```

<!-- block-equivalents: book-ch10-interval-fields -->
<details>
<summary>The same in Python and Bioconductor, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
from collections import namedtuple

# A BED-style interval: 0-based start, end excluded, as BioLang's
Interval = namedtuple("Interval", "chrom start end strand")
region = Interval("chr7", 55181000, 55182000, "+")

print(region.chrom)
print(region.start)
print(region.end)
print(region.strand)

width = region.end - region.start
print("Width: " + str(width) + " bp")
```

*Bioconductor*

```r
suppressPackageStartupMessages(library(GenomicRanges))

# GRanges starts at 1 and includes the end: BED 55181000-55182000 is 55181001-55182000
region <- GRanges("chr7", IRanges(55181001, 55182000), strand = "+")

print(as.character(seqnames(region)))
print(start(region) - 1L)  # the 0-based start BioLang shows
print(end(region))
print(as.character(strand(region)))

print(paste0("Width: ", width(region), " bp"))
```

</details>
<!-- /block-equivalents -->

BioLang uses 0-based, half-open coordinates (BED convention) throughout.

### Interval Arithmetic

Test relationships between intervals directly.

```biolang
let a = interval("chr1", 100, 200)
let b = interval("chr1", 150, 250)
let c = interval("chr1", 300, 400)

# Overlap test
println(a.start < b.end and b.start < a.end)   # true
println(a.start < c.end and c.start < a.end)   # false

# Containment
let outer = interval("chr1", 100, 500)
println(outer.start <= c.start and c.end <= outer.end)  # true

# Distance between non-overlapping intervals
let dist = if a.end <= c.start then c.start - a.end else a.start - c.end
println(dist)   # 100

# Merge overlapping intervals into one (merge_intervals takes a table)
let merged = merge_intervals(table([
    {chrom: a.chrom, start: a.start, end: a.end},
    {chrom: b.chrom, start: b.start, end: b.end}
]))
# one row: chr1, 100, 250

# Intersection
let common = interval(a.chrom, max(a.start, b.start), min(a.end, b.end))
# interval("chr1", 150, 200)
```

<!-- block-equivalents: book-ch10-interval-arithmetic -->
<details>
<summary>The same in Python and Bioconductor, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
from collections import namedtuple

# BED-style intervals: 0-based start, end excluded, as BioLang's
Interval = namedtuple("Interval", "chrom start end")
a = Interval("chr1", 100, 200)
b = Interval("chr1", 150, 250)
c = Interval("chr1", 300, 400)

# Overlap test
print(a.start < b.end and b.start < a.end)  # Python writes True for BioLang's true
print(a.start < c.end and c.start < a.end)

# Containment
outer = Interval("chr1", 100, 500)
print(outer.start <= c.start and c.end <= outer.end)

# Distance between non-overlapping intervals
dist = c.start - a.end if a.end <= c.start else a.start - c.end
print(dist)

# Merge overlapping intervals into one
merged = Interval(a.chrom, min(a.start, b.start), max(a.end, b.end))
# Interval(chrom='chr1', start=100, end=250)

# Intersection
common = Interval(a.chrom, max(a.start, b.start), min(a.end, b.end))
# Interval(chrom='chr1', start=150, end=200)
```

*Bioconductor*

```r
suppressPackageStartupMessages(library(GenomicRanges))

# GRanges starts at 1 and includes the end: BED 100-200 is 101-200
a <- GRanges("chr1", IRanges(101, 200))
b <- GRanges("chr1", IRanges(151, 250))
c <- GRanges("chr1", IRanges(301, 400))

# Overlap test
print(overlapsAny(a, b))
print(overlapsAny(a, c))

# Containment
outer <- GRanges("chr1", IRanges(101, 500))
print(c %within% outer)

# Distance between non-overlapping intervals: the bases between them
dist <- distance(a, c)
print(dist)

# Merge overlapping intervals into one
merged <- reduce(c(a, b))
# chr1 101-250, which is BED 100-250

# Intersection
common <- pintersect(a, b)
# chr1 151-200, which is BED 150-200
```

</details>
<!-- /block-equivalents -->

### When two files name chromosomes differently

One file says `chr1` and the other says `1`; one says `chrM` and the other
`MT`. Nothing overlaps, and an analysis that should have found thousands of
hits reports none. The interval functions that compare two inputs warn when
the two share no sequence name but would if the names were spelled the same
way, and say which spelling each input uses.

`strip_chr` and `add_chr` change the spelling. They take a single name, and
also a whole table, returning a copy with its chromosome column rewritten:

```biolang
let peaks = read_bed("peaks.bed")          # chr1, chr2, ...
let genes = read_bed("ensembl_genes.bed")  # 1, 2, ...

let hits = bed_intersect(strip_chr(peaks), genes)
```

`bed_intersect` gives a row for each overlap, with `a`'s columns and where
the overlap starts and ends. Pass `{keep_b: true}` to keep `b`'s columns
too, named `b_chrom`, `b_start`, `b_name` and so on:

```biolang
let annotated = bed_intersect(peaks, strip_chr(genes), {keep_b: true})
```

## Interval Trees

When you have thousands of intervals and need to query overlaps repeatedly,
build an interval tree. Construction is O(n log n); each query is O(log n + k)
where k is the number of hits.

```biolang
let exons = read_bed("data/exons.bed")

let tree = interval_tree(exons)
```

### query_overlaps

Find all intervals in the tree that overlap a query region.

```biolang
let query = interval("chr17", 43044294, 43044295)  # single position in BRCA1
let hits = query_overlaps(tree, query.chrom, query.start, query.end)

for hit in hits {
    println("Overlaps: " + hit.chrom + ":" + str(hit.start) + "-" + str(hit.end))
}
```

### query_nearest

Find the closest interval to a query, even if there is no overlap.

```text
# Conceptual or diagnostic example; not directly executable.
let snp_pos = interval("chr7", 55181378, 55181379)
let nearest = query_nearest(tree, snp_pos)

let d = if snp_pos.end <= nearest.start then nearest.start - snp_pos.end else snp_pos.start - nearest.end
println("Nearest feature: " + nearest.name
    + " at distance " + str(d) + " bp")
```

### coverage

Compute per-base coverage across a set of intervals -- how many intervals
cover each position.

```biolang
let aligned_reads = table([
    {chrom: "chr17", start: 43044000, end: 43044400},
    {chrom: "chr17", start: 43044200, end: 43044600},
    {chrom: "chr17", start: 43044800, end: 43045200}
])
let tree = interval_tree(aligned_reads)
let target = interval("chr17", 43044000, 43045000)

let cov = coverage(tree)
    |> filter(|row| row.chrom == target.chrom && row.start < target.end && row.end > target.start)
println("Mean segment depth over target: " + str(mean(col(cov, "depth"))))
println("Segments >= 2x: " + str(cov |> filter(|row| row.depth >= 2) |> len()))
```

<!-- block-equivalents: book-ch10-coverage -->
<details>
<summary>The same in Python and Bioconductor, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
from statistics import fmean

# BED-style reads: 0-based start, end excluded
aligned_reads = [("chr17", 43044000, 43044400), ("chr17", 43044200, 43044600), ("chr17", 43044800, 43045200)]
target = ("chr17", 43044000, 43045000)

# Coverage as bedtools genomecov -bg reports it: runs of equal depth,
# leaving out the runs no read covers
edges = sorted({p for _, s, e in aligned_reads for p in (s, e)})
cov = []
for start, end in zip(edges, edges[1:]):
    depth = sum(1 for _, s, e in aligned_reads if s <= start and end <= e)
    if depth > 0:
        cov.append(("chr17", start, end, depth))

cov = [row for row in cov if row[0] == target[0] and row[1] < target[2] and row[2] > target[1]]
print("Mean segment depth over target: " + str(fmean(row[3] for row in cov)))
print("Segments >= 2x: " + str(len([row for row in cov if row[3] >= 2])))
```

*Bioconductor*

```r
suppressPackageStartupMessages(library(GenomicRanges))

# GRanges starts at 1 and includes the end: BED 43044000-43044400 is 43044001-43044400
aligned_reads <- GRanges("chr17", IRanges(c(43044001, 43044201, 43044801), c(43044400, 43044600, 43045200)))
target <- GRanges("chr17", IRanges(43044001, 43045000))

# coverage() gives runs of equal depth; keep the covered ones, as BioLang does
runs <- as(coverage(aligned_reads), "GRanges")
cov <- runs[runs$score > 0]

cov <- subsetByOverlaps(cov, target)
print(paste0("Mean segment depth over target: ", mean(cov$score)))
print(paste0("Segments >= 2x: ", sum(cov$score >= 2)))
```

</details>
<!-- /block-equivalents -->

## Variants

A variant represents a difference from the reference genome. Create one with
the `variant()` constructor.

```biolang
let snp = variant("chr7", 55181378, "T", "A")           # EGFR T790M
let del = variant("chr17", 43045684, "TCAA", "T")       # BRCA1 deletion
let ins = variant("chr2", 29416089, "A", "AGCTGCTG")    # ALK insertion
```

### Variant Classification

BioLang provides functions to classify variants by their molecular type.

```biolang
let v = variant("chr7", 55181378, "T", "A")

println(is_snp(v))           # true
println(is_indel(v))         # false
println(is_transition(v))    # false  (T>A is transversion)
println(is_transversion(v))  # true
println(variant_type(v))     # "Snp"
```

<!-- block-equivalents: book-ch10-classify-variant -->
<details>
<summary>The same in Python and Bioconductor, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
PURINES = set("AG")


def is_snp(ref, alt):
    return len(ref) == 1 and len(alt) == 1


def is_indel(ref, alt):
    return len(ref) != len(alt)


def is_transition(ref, alt):
    # purine <-> purine or pyrimidine <-> pyrimidine
    return is_snp(ref, alt) and (ref in PURINES) == (alt in PURINES)


ref, alt = "T", "A"

print(is_snp(ref, alt))  # Python writes True for BioLang's true
print(is_indel(ref, alt))
print(is_transition(ref, alt))
print(is_snp(ref, alt) and not is_transition(ref, alt))
# BioLang names the classes Snp, Indel, Mnp
print("Snp" if is_snp(ref, alt) else "Indel" if is_indel(ref, alt) else "Mnp")
```

*Bioconductor*

```r
suppressPackageStartupMessages(library(VariantAnnotation))

v <- VRanges("chr7", IRanges(55181378, width = 1), ref = "T", alt = "A")

print(as.logical(isSNV(v)))
print(as.logical(isIndel(v)))
print(isTransition(v))
print(as.logical(isSNV(v)) & !isTransition(v))
# BioLang names the classes Snp, Indel, Mnp
print(if (as.logical(isSNV(v))) "Snp" else if (as.logical(isIndel(v))) "Indel" else "Mnp")
```

</details>
<!-- /block-equivalents -->

The full classification set:

```biolang
let examples = [
    variant("chr1", 100, "A", "G"),      # transition (purine to purine)
    variant("chr1", 200, "A", "T"),      # transversion
    variant("chr1", 300, "ACG", "A"),    # deletion
    variant("chr1", 400, "A", "ATCG"),   # insertion
    variant("chr1", 500, "ACG", "TGA"),  # MNP (multi-nucleotide polymorphism)
]

for v in examples {
    let vtype = variant_type(v)
    let detail = given {
        is_snp(v) && is_transition(v)   => "transition"
        is_snp(v) && is_transversion(v) => "transversion"
        is_indel(v)                     => "indel (" + str(abs(len(v.alt) - len(v.ref))) + "bp)"
        otherwise                       => vtype
    }
    println(v.chrom + ":" + str(v.pos) + " " + v.ref + ">" + v.alt + " => " + detail)
}
```

<!-- block-equivalents: book-ch10-classification-set -->
<details>
<summary>The same in Python and Bioconductor, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
PURINES = set("AG")

examples = [
    ("chr1", 100, "A", "G"),      # transition (purine to purine)
    ("chr1", 200, "A", "T"),      # transversion
    ("chr1", 300, "ACG", "A"),    # deletion
    ("chr1", 400, "A", "ATCG"),   # insertion
    ("chr1", 500, "ACG", "TGA"),  # MNP (multi-nucleotide polymorphism)
]

for chrom, pos, ref, alt in examples:
    snp = len(ref) == 1 and len(alt) == 1
    indel = len(ref) != len(alt)
    if snp and (ref in PURINES) == (alt in PURINES):
        detail = "transition"
    elif snp:
        detail = "transversion"
    elif indel:
        detail = "indel (" + str(abs(len(alt) - len(ref))) + "bp)"
    else:
        detail = "Mnp"  # BioLang's variant_type name for an MNP
    print(chrom + ":" + str(pos) + " " + ref + ">" + alt + " => " + detail)
```

*Bioconductor*

```r
suppressPackageStartupMessages(library(VariantAnnotation))

ref <- c("A", "A", "ACG", "A", "ACG")
alt <- c("G", "T", "A", "ATCG", "TGA")
examples <- VRanges("chr1", IRanges(c(100, 200, 300, 400, 500), width = nchar(ref)), ref = ref, alt = alt)

snv <- as.logical(isSNV(examples))
indel <- as.logical(isIndel(examples))
transition <- isTransition(examples)
for (i in seq_along(examples)) {
  detail <- if (snv[i] && transition[i]) "transition"
    else if (snv[i]) "transversion"
    else if (indel[i]) paste0("indel (", abs(nchar(alt[i]) - nchar(ref[i])), "bp)")
    else "Mnp"  # BioLang's variant_type name for an MNP
  cat("chr1:", start(examples)[i], " ", ref[i], ">", alt[i], " => ", detail, "\n", sep = "")
}
```

</details>
<!-- /block-equivalents -->

### Genotype Queries

When a variant carries genotype information (from a VCF), query zygosity.

```biolang
let variants = read_vcf("data/variants.vcf")

let het_snps = variants
    |> filter(|v| is_snp(v) && is_het(v))

let hom_alt = variants
    |> filter(|v| is_hom_alt(v))

println("Heterozygous SNPs: " + str(len(het_snps)))
println("Homozygous alt calls: " + str(len(hom_alt)))

# Allele balance for heterozygous calls
let allele_balances = het_snps |> map(|v| {
    let info = v.info
    let ad = info?.AD ?? [0, 0]
    let total = ad |> reduce(0, |a, b| a + b)
    if total > 0 { ad[1] / total } else { 0.0 }
})

println("Median allele balance (het): " + str(round(median(allele_balances), 3)))
```

<!-- block-equivalents: book-ch10-genotype-queries -->
<details>
<summary>The same in Python and Bioconductor, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
# The example files, from biolang.dev, unless they are already here.
import os, urllib.request
os.makedirs("data", exist_ok=True)
for name in ["variants.vcf"]:
    if not os.path.exists(f"data/{name}"):
        request = urllib.request.Request(f"https://biolang.dev/books/data/{name}", headers={"User-Agent": "biolang-docs"})
        with urllib.request.urlopen(request) as response, open(f"data/{name}", "wb") as out:
            out.write(response.read())

from statistics import median

# BioPython has no VCF reader; read the columns directly
with open("data/variants.vcf") as f:
    variants = [line.rstrip("\n").split("\t") for line in f if not line.startswith("#")]

# columns: CHROM POS ID REF ALT QUAL FILTER INFO FORMAT SAMPLE; GT is the first FORMAT field
def genotype(v):
    return v[9].split(":")[0].replace("|", "/")


het_snps = [v for v in variants if len(v[3]) == 1 and len(v[4]) == 1 and genotype(v) in ("0/1", "1/0")]
hom_alt = [v for v in variants if genotype(v) == "1/1"]

print("Heterozygous SNPs: " + str(len(het_snps)))
print("Homozygous alt calls: " + str(len(hom_alt)))

# Allele balance for heterozygous calls, from an AD key in INFO
allele_balances = []
for v in het_snps:
    info = dict(kv.split("=", 1) for kv in v[7].split(";") if "=" in kv)
    ad = [int(x) for x in info["AD"].split(",")] if "AD" in info else [0, 0]
    total = sum(ad)
    allele_balances.append(ad[1] / total if total > 0 else 0.0)

print("Median allele balance (het): " + str(round(float(median(allele_balances)), 3)))
```

*Bioconductor*

```r
# The example files, from biolang.dev, unless they are already here.
dir.create("data", showWarnings = FALSE)
for (name in c("variants.vcf")) {
  if (!file.exists(file.path("data", name))) {
    download.file(paste0("https://biolang.dev/books/data/", name), file.path("data", name), mode = "wb", quiet = TRUE)
  }
}

suppressPackageStartupMessages(library(VariantAnnotation))

# Numbers written the way BioLang prints them (a whole float keeps ".0")
num <- function(x) if (x == trunc(x)) sprintf("%.1f", x) else format(x, digits = 15)

variants <- readVcf("data/variants.vcf")
gt <- sub("|", "/", geno(variants)$GT[, 1], fixed = TRUE)

het_snps <- variants[isSNV(variants) & gt %in% c("0/1", "1/0")]
hom_alt <- variants[gt == "1/1"]

print(paste0("Heterozygous SNPs: ", length(het_snps)))
print(paste0("Homozygous alt calls: ", length(hom_alt)))

# Allele balance for heterozygous calls, from an AD key in INFO
ad_info <- if ("AD" %in% names(info(het_snps))) info(het_snps)$AD else NULL
allele_balances <- sapply(seq_along(het_snps), function(i) {
  ad <- if (is.null(ad_info)) c(0, 0) else as.numeric(ad_info[[i]])
  total <- sum(ad)
  if (total > 0) ad[2] / total else 0.0
})

print(paste0("Median allele balance (het): ", num(round(median(allele_balances), 3))))
```

</details>
<!-- /block-equivalents -->

### parse_vcf_info

The VCF INFO column packs key-value pairs into a semicolon-delimited string.
`parse_vcf_info()` turns it into a record.

```biolang
let info_str = "DP=42;MQ=60.0;AF=0.48;CLNSIG=Pathogenic;GENEINFO=BRCA1:672"
let info = parse_info(info_str)

println(info.DP)       # 42
println(info.AF)       # 0.48
println(info.CLNSIG)   # "Pathogenic"
println(info.GENEINFO) # "BRCA1:672"
```

<!-- block-equivalents: book-ch10-parse-info -->
<details>
<summary>The same in Python and R, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
def parse_info(text):
    """A VCF INFO string as a dict; numbers become int or float."""
    out = {}
    for item in text.split(";"):
        key, _, value = item.partition("=")
        for kind in (int, float):
            try:
                value = kind(value)
                break
            except ValueError:
                pass
        out[key] = value
    return out


info_str = "DP=42;MQ=60.0;AF=0.48;CLNSIG=Pathogenic;GENEINFO=BRCA1:672"
info = parse_info(info_str)

print(info["DP"])
print(info["AF"])
print(info["CLNSIG"])
print(info["GENEINFO"])
```

*R*

```r
info_str <- "DP=42;MQ=60.0;AF=0.48;CLNSIG=Pathogenic;GENEINFO=BRCA1:672"
pairs <- strsplit(strsplit(info_str, ";")[[1]], "=")
# type.convert makes numbers of the numeric values
info <- setNames(lapply(pairs, function(p) type.convert(p[2], as.is = TRUE)), sapply(pairs, `[`, 1))

print(info$DP)
print(info$AF)
print(info$CLNSIG)
print(info$GENEINFO)
```

</details>
<!-- /block-equivalents -->

## Example: Find Genes Overlapping with ChIP-seq Peaks

Identify which genes have promoter regions that overlap with transcription
factor binding peaks from a ChIP-seq experiment.

```text
# Conceptual or diagnostic example; not directly executable.
# Load gene annotations
let genes = read_gff("data/annotations.gff")
    |> filter(|f| f.type == "gene" && f.attributes.gene_type == "protein_coding")

# Define promoter regions: 2kb upstream of TSS
let promoters = genes |> map(|g| {
    let tss = if g.strand == "+" { g.start } else { g.end }
    let prom_start = if g.strand == "+" { tss - 2000 } else { tss }
    let prom_end = if g.strand == "+" { tss } else { tss + 2000 }
    interval(g.chrom, max(0, prom_start), prom_end,
             name: g.attributes.gene_name)
})

# Load ChIP-seq peaks
let peaks = read_bed("data/regions.bed")
    |> map(|p| interval(p.chrom, p.start, p.end, name: p.name ?? "peak"))

# Build interval tree from promoters for fast lookup
let promoter_tree = interval_tree(promoters)

# Query each peak against promoters
let genes_with_peaks = []

for peak in peaks {
    let hits = query_overlaps(promoter_tree, peak)
    for hit in hits {
        genes_with_peaks = genes_with_peaks + [{
            gene: hit.name,
            peak_chrom: peak.chrom,
            peak_start: peak.start,
            peak_end: peak.end,
            overlap_bp: let iv = intersect(peak, hit); iv.end - iv.start
        }]
    }
}

# Deduplicate by gene name
let unique_genes = genes_with_peaks
    |> map(|g| g.gene)
    |> unique()

println("ChIP-seq peaks: " + str(len(peaks)))
println("Genes with H3K27ac at promoter: " + str(len(unique_genes)))

# Top genes by peak overlap size
let top = genes_with_peaks
    |> sort(|a, b| b.overlap_bp - a.overlap_bp)
    |> take(20)

for entry in top {
    println(entry.gene + ": " + str(entry.overlap_bp) + " bp overlap at "
        + entry.peak_chrom + ":" + str(entry.peak_start) + "-" + str(entry.peak_end))
}

write_tsv(genes_with_peaks, "genes_with_h3k27ac_peaks.tsv")
```

## Example: Classify Variants and Generate a Ti/Tv Report

Transition/transversion ratio (Ti/Tv) is a key quality metric for SNP calling.
Whole-genome sequencing typically yields Ti/Tv around 2.0-2.1; exome around
2.8-3.0. Deviations suggest systematic errors.

```text
# Conceptual or diagnostic example; not directly executable.
let variants = read_vcf("data/variants.vcf")

# Keep only PASS SNPs
let pass_snps = variants
    |> filter(|v| v.filter == "PASS" && is_snp(v))

# Classify each SNP
let classified = pass_snps |> map(|v| {
    let cls = if is_transition(v) { "Ti" } else { "Tv" }
    let change = v.ref + ">" + v.alt
    {chrom: v.chrom, pos: v.pos, change: change, class: cls, qual: v.qual}
})

classified |> filter(|v| v.class == "Ti") |> len() |> into ti_count
classified |> filter(|v| v.class == "Tv") |> len() |> into tv_count
let ratio = if tv_count > 0 { ti_count / tv_count } else { 0.0 }

println("Transitions: " + str(ti_count))
println("Transversions: " + str(tv_count))
println("Ti/Tv ratio: " + str(round(ratio, 3)))

# Per-chromosome Ti/Tv
let by_chrom = classified |> group_by("chrom")

let chrom_report = by_chrom |> map(|group| {
    let chrom = group.0
    let vars = group.1
    let ti = vars |> filter(|v| v.class == "Ti") |> len()
    let tv = vars |> filter(|v| v.class == "Tv") |> len()
    {
        chrom: chrom,
        ti: ti,
        tv: tv,
        ratio: if tv > 0 { round(ti / tv, 3) } else { 0.0 },
        total: ti + tv
    }
})

chrom_report |> sort(|a, b| compare(a.chrom, b.chrom)) |> into sorted_report

println("\nPer-chromosome Ti/Tv:")
println("Chrom\tTi\tTv\tRatio\tTotal")
for row in sorted_report {
    println(row.chrom + "\t" + str(row.ti) + "\t" + str(row.tv)
        + "\t" + str(row.ratio) + "\t" + str(row.total))
}

# Substitution spectrum: count each of the 12 possible changes
let spectrum = classified
    |> group_by("change")
    |> map(|g| {change: g.0, count: len(g.1)})
    |> sort(|a, b| b.count - a.count)

println("\nSubstitution spectrum:")
for entry in spectrum {
    let bar = str_repeat("*", entry.count / 100)
    println(entry.change + "\t" + str(entry.count) + "\t" + bar)
}

write_tsv(sorted_report, "titv_per_chromosome.tsv")
write_tsv(spectrum, "substitution_spectrum.tsv")
```

## Example: Annotate Variants with Overlapping Regulatory Regions

Given a set of variants and a regulatory region BED file (e.g., ENCODE cCREs),
annotate each variant with the regulatory elements it falls within.

```text
# Conceptual or diagnostic example; not directly executable.
# Load regulatory regions from ENCODE
let regulatory = read_bed("data/regions.bed")
    |> map(|r| interval(r.chrom, r.start, r.end, name: r.name ?? "cCRE"))

let reg_tree = interval_tree(regulatory)

# Load variants
let variants = read_vcf("data/variants.vcf")

# Annotate each variant with overlapping regulatory regions
let annotated = variants |> map(|v| {
    let pos_interval = interval(v.chrom, v.pos - 1, v.pos + len(v.ref) - 1)
    let overlapping = query_overlaps(reg_tree, pos_interval)
    let nearest = query_nearest(reg_tree, pos_interval)

    let reg_names = overlapping |> map(|r| r.name) |> join(";")
    let nearest_name = nearest?.name ?? "none"
    let nearest_dist = if len(overlapping) > 0 {
        0
    } else {
        if pos_interval.end <= nearest.start then nearest.start - pos_interval.end else pos_interval.start - nearest.end
    }

    {
        chrom: v.chrom,
        pos: v.pos,
        ref: v.ref,
        alt: v.alt,
        in_regulatory: len(overlapping) > 0,
        regulatory_elements: if len(reg_names) > 0 { reg_names } else { "none" },
        num_overlapping: len(overlapping),
        nearest_element: nearest_name,
        distance_to_nearest: nearest_dist
    }
})

# Summary statistics
let in_reg = annotated |> filter(|v| v.in_regulatory) |> len()
let total = len(annotated)
println("Variants in regulatory regions: " + str(in_reg) + "/" + str(total)
    + " (" + str(round(in_reg / total * 100, 1)) + "%)")

# Distribution of distance to nearest regulatory element
let distances = annotated
    |> filter(|v| !v.in_regulatory)
    |> map(|v| v.distance_to_nearest)

println("Non-regulatory variants:")
println("  Median distance to nearest cCRE: " + str(median(distances)) + " bp")
println("  Within 1kb of cCRE: " + str(distances |> filter(|d| d <= 1000) |> len()))
println("  Within 10kb of cCRE: " + str(distances |> filter(|d| d <= 10000) |> len()))

# Variants overlapping multiple regulatory elements
let multi = annotated |> filter(|v| v.num_overlapping > 1)
println("\nVariants in multiple regulatory regions: " + str(len(multi)))
for v in multi |> take(10) {
    println("  " + v.chrom + ":" + str(v.pos) + " overlaps " + str(v.num_overlapping)
        + " elements: " + v.regulatory_elements)
}

write_tsv(annotated, "variants_regulatory_annotation.tsv")
```

## The Same in Bioconductor

BioLang's correctness suite runs each of these in BioLang, in Python and in R, and they appear here only because the values matched on the last run; the suite also runs them through BioLang's Python and R packages. BED coordinates start at 0 and GenomicRanges' at 1; the widths and overlaps agree. The full set is on the [equivalents page](https://biolang.dev/docs/examples/equivalents.html).

<!-- verified-equivalents: bed_total_width bed_overlapping vcf_snps -->

#### `read_bed`

*BioLang*

```biolang
println(read_bed("data/regions.bed") |> map(|r| r.end - r.start) |> sum())
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println(bl.sum(bl.map(bl.readBed("data/regions.bed"), (r) => (bl.subtractValues((r).end, (r).start)))));
```

*Python*

```python
# The example files, from biolang.dev, unless they are already here.
import os, urllib.request
os.makedirs("data", exist_ok=True)
for name in ["regions.bed"]:
    if not os.path.exists(f"data/{name}"):
        request = urllib.request.Request(f"https://biolang.dev/books/data/{name}", headers={"User-Agent": "biolang-docs"})
        with urllib.request.urlopen(request) as response, open(f"data/{name}", "wb") as out:
            out.write(response.read())

print(sum(int(f[2]) - int(f[1]) for f in (line.split("\t") for line in open("data/regions.bed"))))
```

*Bioconductor*

```r
# The example files, from biolang.dev, unless they are already here.
dir.create("data", showWarnings = FALSE)
for (name in c("regions.bed")) {
  if (!file.exists(file.path("data", name))) {
    download.file(paste0("https://biolang.dev/books/data/", name), file.path("data", name), mode = "wb", quiet = TRUE)
  }
}

print(sum(width(rtracklayer::import("data/regions.bed"))))
```

Returns `1200` in BioLang, `1200` in Python, `1200` in Bioconductor.

#### `intersect`

*BioLang*

```biolang
println(len(intersect(read_bed("data/regions.bed"), read_bed("data/exons.bed"))))
```

*Python*

```python
# The example files, from biolang.dev, unless they are already here.
import os, urllib.request
os.makedirs("data", exist_ok=True)
for name in ["exons.bed", "regions.bed"]:
    if not os.path.exists(f"data/{name}"):
        request = urllib.request.Request(f"https://biolang.dev/books/data/{name}", headers={"User-Agent": "biolang-docs"})
        with urllib.request.urlopen(request) as response, open(f"data/{name}", "wb") as out:
            out.write(response.read())

print(sum(any(p[0] == q[0] and int(p[1]) < int(q[2]) and int(q[1]) < int(p[2]) for q in (line.split("\t") for line in open("data/exons.bed"))) for p in (line.split("\t") for line in open("data/regions.bed"))))
```

*Bioconductor*

```r
# The example files, from biolang.dev, unless they are already here.
dir.create("data", showWarnings = FALSE)
for (name in c("regions.bed", "exons.bed")) {
  if (!file.exists(file.path("data", name))) {
    download.file(paste0("https://biolang.dev/books/data/", name), file.path("data", name), mode = "wb", quiet = TRUE)
  }
}

library(GenomicRanges)
print(length(subsetByOverlaps(rtracklayer::import("data/regions.bed"), rtracklayer::import("data/exons.bed"), ignore.strand = TRUE)))
```

Returns `4` in BioLang, `4` in Python, `4` in Bioconductor.

#### `read_vcf`

*BioLang*

```biolang
println(read_vcf("data/variants.vcf") |> filter(|v| is_snp(v)) |> len())
```

*Python*

```python
# The example files, from biolang.dev, unless they are already here.
import os, urllib.request
os.makedirs("data", exist_ok=True)
for name in ["variants.vcf"]:
    if not os.path.exists(f"data/{name}"):
        request = urllib.request.Request(f"https://biolang.dev/books/data/{name}", headers={"User-Agent": "biolang-docs"})
        with urllib.request.urlopen(request) as response, open(f"data/{name}", "wb") as out:
            out.write(response.read())

print(sum(len(f[3]) == 1 and all(len(a) == 1 for a in f[4].split(",")) for f in (line.split("\t") for line in open("data/variants.vcf") if not line.startswith("#"))))
```

*Bioconductor*

```r
# The example files, from biolang.dev, unless they are already here.
dir.create("data", showWarnings = FALSE)
for (name in c("variants.vcf")) {
  if (!file.exists(file.path("data", name))) {
    download.file(paste0("https://biolang.dev/books/data/", name), file.path("data", name), mode = "wb", quiet = TRUE)
  }
}

print(sum(VariantAnnotation::isSNV(VariantAnnotation::readVcf("data/variants.vcf"), singleAltOnly = FALSE)))
```

Returns `6` in BioLang, `6` in Python, `6` in Bioconductor.

<!-- /verified-equivalents -->

## Summary

### Interval Operations

| Function | Description |
|---|---|
| `interval(chrom, start, end)` | Create an interval |
| `a.start < b.end and b.start < a.end` | Test for overlap |
| `contains(a, b)` | Test containment |
| `if a.end <= b.start then b.start - a.end else a.start - b.end` | Gap between non-overlapping intervals |
| `intersect(a, b)` | Overlapping portion |
| `merge_intervals([a, b])` | Merge list of overlapping intervals |
| `interval_tree(list)` | Build tree for fast queries |
| `query_overlaps(tree, q)` | All intervals overlapping q |
| `query_nearest(tree, q)` | Closest interval to q |
| `coverage(tree, region)` | Per-base depth array |

### Variant Operations

| Function | Description |
|---|---|
| `variant(chrom, pos, ref, alt)` | Create a variant |
| `variant_type(v)` | "Snp", "Indel", "Mnp", "Other" |
| `is_snp(v)` | Single nucleotide change |
| `is_indel(v)` | Insertion or deletion |
| `is_transition(v)` | Purine-purine or pyrimidine-pyrimidine |
| `is_transversion(v)` | Purine-pyrimidine or vice versa |
| `is_het(v)` | Heterozygous genotype |
| `is_hom_ref(v)` | Homozygous reference |
| `is_hom_alt(v)` | Homozygous alternate |
| `parse_vcf_info(str)` | Parse INFO column to record |

Intervals and variants are the coordinate system of genomics. Master these
types and you can express peak-calling, variant annotation, coverage analysis,
and regulatory overlap queries concisely and efficiently.
