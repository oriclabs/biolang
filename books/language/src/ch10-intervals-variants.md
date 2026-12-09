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
println(contains(outer, c))  # true

# Distance between non-overlapping intervals
let dist = if a.end <= c.start then c.start - a.end else a.start - c.end
println(dist)   # 100

# Merge overlapping intervals into one
let merged = merge_intervals([a, b])
# [interval("chr1", 100, 250)]

# Intersection
let common = intersect(a, b)
# interval("chr1", 150, 200)
```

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
    let info = parse_info(v.info_str)
    let ad = info?.AD ?? [0, 0]
    let total = ad |> reduce(0, |a, b| a + b)
    if total > 0 { ad[1] / total } else { 0.0 }
})

println("Median allele balance (het): " + str(round(median(allele_balances), 3)))
```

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
