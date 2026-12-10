# Chapter 4: Collections and Tables

Bioinformatics data is inherently tabular and set-oriented. BioLang provides
Lists, Sets, Tables, and Ranges as first-class collection types, with rich
operations for filtering, grouping, and summarizing biological datasets.

## Lists

Lists are ordered, heterogeneous sequences:

```biolang
let chromosomes = ["chr1", "chr2", "chr3", "chrX", "chrY"]
let read_lengths = [150, 151, 149, 150, 148, 150]
let mixed = ["TP53", 42, true, dna"ATCG"]
```

Lists support standard access and manipulation:

```biolang
let genes = ["BRCA1", "TP53", "EGFR", "KRAS", "BRAF"]

println(genes[0])        # => "BRCA1"
println(genes[-1])       # => "BRAF"
println(len(genes))      # => 5

# Concatenation
let more = genes ++ ["PIK3CA", "PTEN"]

# Spread: the items of another List, a Set or a Range, in place
let panel = ["MYC", ...genes, "ATM"]
let first_five = [...0..5]   # => [0, 1, 2, 3, 4]

# Nested lists (e.g., paired-end read pairs)
let pairs = [
  ["sample1_R1.fq.gz", "sample1_R2.fq.gz"],
  ["sample2_R1.fq.gz", "sample2_R2.fq.gz"]
]
println(pairs[0][1])   # => "sample1_R2.fq.gz"
```

<!-- block-equivalents: book-collections-lists -->
<details>
<summary>The same in Python and R, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
genes = ["BRCA1", "TP53", "EGFR", "KRAS", "BRAF"]

print(genes[0])
print(genes[-1])
print(len(genes))

# Concatenation
more = genes + ["PIK3CA", "PTEN"]

# Unpacking: the items of another list, a set or a range, in place
panel = ["MYC", *genes, "ATM"]
first_five = [*range(0, 5)]   # [0, 1, 2, 3, 4]

# Nested lists (e.g., paired-end read pairs)
pairs = [
    ["sample1_R1.fq.gz", "sample1_R2.fq.gz"],
    ["sample2_R1.fq.gz", "sample2_R2.fq.gz"],
]
print(pairs[0][1])
```

*R*

```r
genes <- c("BRCA1", "TP53", "EGFR", "KRAS", "BRAF")

# R counts from 1: BioLang's genes[0] is genes[1], genes[-1] the last one
print(genes[1])
print(genes[length(genes)])
print(length(genes))

# Concatenation
more <- c(genes, "PIK3CA", "PTEN")

# c() splices the items of another vector in place
panel <- c("MYC", genes, "ATM")
first_five <- 0:4   # 0 1 2 3 4

# Nested lists (e.g., paired-end read pairs)
pairs <- list(
  c("sample1_R1.fq.gz", "sample1_R2.fq.gz"),
  c("sample2_R1.fq.gz", "sample2_R2.fq.gz")
)
print(pairs[[1]][2])
```

</details>
<!-- /block-equivalents -->

## Sets

Sets are unordered collections of unique elements. They are the right tool for
gene lists, sample IDs, and any membership-testing workload:

```biolang
let panel_genes = set(["BRCA1", "BRCA2", "TP53", "EGFR", "KRAS", "BRAF"])
let mutated_genes = set(["TP53", "KRAS", "APC", "PIK3CA"])

# Set operations
let overlap = intersection(panel_genes, mutated_genes)
println(overlap)   # => set(["TP53", "KRAS"])

let all_genes = union(panel_genes, mutated_genes)
let panel_only = difference(panel_genes, mutated_genes)
let mutated_only = difference(mutated_genes, panel_genes)

println(f"On panel and mutated: {len(overlap)}")
println(f"Mutated, not on panel: {len(mutated_only)}")

# Membership
println(contains(panel_genes, "TP53"))   # => true
```

<!-- block-equivalents: book-collections-sets -->
<details>
<summary>The same in Python and R, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
# Python's set has no order; dict keys keep insertion order, as BioLang's sets do
panel_genes = dict.fromkeys(["BRCA1", "BRCA2", "TP53", "EGFR", "KRAS", "BRAF"])
mutated_genes = dict.fromkeys(["TP53", "KRAS", "APC", "PIK3CA"])

# Set operations
overlap = [g for g in panel_genes if g in mutated_genes]
# BioLang prints a set as #{...}
print("#{" + ", ".join(overlap) + "}")

all_genes = list(panel_genes) + [g for g in mutated_genes if g not in panel_genes]
panel_only = [g for g in panel_genes if g not in mutated_genes]
mutated_only = [g for g in mutated_genes if g not in panel_genes]

print(f"On panel and mutated: {len(overlap)}")
print(f"Mutated, not on panel: {len(mutated_only)}")

# Membership
print("TP53" in panel_genes)
```

*R*

```r
panel_genes <- c("BRCA1", "BRCA2", "TP53", "EGFR", "KRAS", "BRAF")
mutated_genes <- c("TP53", "KRAS", "APC", "PIK3CA")

# Set operations; R's keep the order of the first vector, as BioLang's do
overlap <- intersect(panel_genes, mutated_genes)
# BioLang prints a set as #{...}
print(paste0("#{", paste(overlap, collapse = ", "), "}"))

all_genes <- union(panel_genes, mutated_genes)
panel_only <- setdiff(panel_genes, mutated_genes)
mutated_only <- setdiff(mutated_genes, panel_genes)

print(sprintf("On panel and mutated: %d", length(overlap)))
print(sprintf("Mutated, not on panel: %d", length(mutated_only)))

# Membership
print("TP53" %in% panel_genes)
```

</details>
<!-- /block-equivalents -->

A real use case -- finding shared variants between tumor and normal:

```biolang
let tumor_variants = read_vcf("data/variants.vcf")
  |> map(|v| f"{v.chrom}:{v.pos}:{v.ref}>{v.alt}")
  |> set()

let normal_variants = read_vcf("data/variants.vcf")
  |> map(|v| f"{v.chrom}:{v.pos}:{v.ref}>{v.alt}")
  |> set()

let somatic = difference(tumor_variants, normal_variants)
let germline = intersection(tumor_variants, normal_variants)
println(f"Somatic: {len(somatic)}, Germline: {len(germline)}")
```

<!-- block-equivalents: book-collections-somatic -->
<details>
<summary>The same in Python and R, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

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

def variant_keys(path):
    keys = set()
    for line in open(path):
        if line.startswith("#"):
            continue
        chrom, pos, _id, ref, alt = line.split("\t")[:5]
        keys.add(f"{chrom}:{pos}:{ref}>{alt}")
    return keys


tumor_variants = variant_keys("data/variants.vcf")
normal_variants = variant_keys("data/variants.vcf")

somatic = tumor_variants - normal_variants
germline = tumor_variants & normal_variants
print(f"Somatic: {len(somatic)}, Germline: {len(germline)}")
```

*R*

```r
# The example files, from biolang.dev, unless they are already here.
dir.create("data", showWarnings = FALSE)
for (name in c("variants.vcf")) {
  if (!file.exists(file.path("data", name))) {
    download.file(paste0("https://biolang.dev/books/data/", name), file.path("data", name), mode = "wb", quiet = TRUE)
  }
}

variant_keys <- function(path) {
  lines <- readLines(path)
  fields <- strsplit(lines[!startsWith(lines, "#")], "\t")
  unique(sapply(fields, function(f) sprintf("%s:%s:%s>%s", f[1], f[2], f[4], f[5])))
}

tumor_variants <- variant_keys("data/variants.vcf")
normal_variants <- variant_keys("data/variants.vcf")

somatic <- setdiff(tumor_variants, normal_variants)
germline <- intersect(tumor_variants, normal_variants)
print(sprintf("Somatic: %d, Germline: %d", length(somatic), length(germline)))
```

</details>
<!-- /block-equivalents -->

## Tables

Tables are the central data structure for tabular bioinformatics data. They are
created from lists of records:

```biolang
let samples = table([
  {sample_id: "S001", tissue: "tumor",  reads: 42_000_000, coverage: 35.2},
  {sample_id: "S002", tissue: "normal", reads: 38_000_000, coverage: 31.4},
  {sample_id: "S003", tissue: "tumor",  reads: 51_000_000, coverage: 42.1},
  {sample_id: "S004", tissue: "normal", reads: 44_000_000, coverage: 36.8}
])
```

### Column Access

```biolang
let coverages = col(samples, "coverage")
println(coverages)   # => [35.2, 31.4, 42.1, 36.8]

# Multiple columns
let subset = samples |> select("sample_id", "coverage")
```

### Row Iteration

```biolang
samples |> each(|row| {
  println(f"{row.sample_id}: {row.coverage}x ({row.tissue})")
})
```

## Table Operations

### `select` -- Choose Columns

```biolang
let qc_summary = samples |> select("sample_id", "reads", "coverage")
```

### `mutate` -- Add or Transform Columns

```biolang
let enriched = samples
  |> mutate("reads_millions", |row| row.reads / 1_000_000.0)
  |> mutate("is_high_coverage", |row| row.coverage >= 30.0)
  |> mutate("label", |row| f"{row.sample_id}_{row.tissue}")
```

### `summarize` -- Aggregate Statistics

```biolang
let coverages = col(samples, "coverage")
let all_reads = col(samples, "reads")

let stats = {
  n_samples: len(samples),
  total_reads: sum(all_reads),
  mean_coverage: mean(coverages),
  min_coverage: min(coverages),
  max_coverage: max(coverages),
}

println(f"Samples: {stats.n_samples}, Mean coverage: {stats.mean_coverage:.1f}x")
```

### `group_by` -- Split-Apply-Combine

```biolang
let by_tissue = samples
  |> group_by("tissue")
  |> summarize(|tissue, group| {
    tissue: tissue,
    n: len(group),
    mean_cov: mean(col(group, "coverage")),
    mean_reads: mean(col(group, "reads")),
  })

by_tissue |> each(|row|
  println(f"{row.tissue}: n={row.n}, cov={row.mean_cov:.1f}x, reads={row.mean_reads:.0f}")
)
```

### `sort` -- Order Rows

```biolang
# Sort by coverage descending
let ranked = samples |> sort_by(|row| -row.coverage)

# Sort by a field ascending
let ordered = samples |> sort_by(|row| row.tissue)
```

### `filter` -- Select Rows by Condition

```biolang
let high_cov = samples |> filter(|row| row.coverage >= 30.0)
let tumor_only = samples |> filter(|row| row.tissue == "tumor")

# Chained filters
let good_tumor = samples
  |> filter(|row| row.tissue == "tumor")
  |> filter(|row| row.coverage >= 30.0)
  |> filter(|row| row.reads >= 40_000_000)
```

### Joins

Use `inner_join` when only matched rows should remain, or `left_join` when all
rows from the first table must be preserved:

```biolang
let annotations = table([
  {sample_id: "S001", patient: "P101", stage: "III"},
  {sample_id: "S002", patient: "P101", stage: "III"},
  {sample_id: "S003", patient: "P202", stage: "II"}
])

let joined = left_join(samples, annotations, "sample_id")
```

Keys match by value, so `1` and `1.0` are the same key, and a row with no key
matches nothing. If both tables have a column of the same name other than the
key, both are kept: the second table's copy gets `_right` added to its name,
such as `stage_right`. `right_join` keeps every row of the second table, and
the first table's columns still come first.

## Ranges

Ranges generate sequences of integers, useful for genomic coordinate windows:

```biolang
let indices = range(0, 10)          # [0, 1, 2, ..., 9]
let inclusive = range(0, 11)        # [0, 1, 2, ..., 10]
let stepped = range(0, 100, 10)     # [0, 10, 20, ..., 90]

# Chromosome positions in 1 Mb windows
let chrom_length = 248_956_422   # chr1
let windows = range(0, chrom_length, 1_000_000)
  |> map(|start| {
    chrom: "chr1",
    start: start,
    end: min(start + 1_000_000, chrom_length)
  })

println(f"Generated {len(windows)} windows for chr1")
```

<!-- block-equivalents: book-collections-ranges -->
<details>
<summary>The same in Python and R, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
indices = range(0, 10)          # 0, 1, 2, ..., 9
inclusive = range(0, 11)        # 0, 1, 2, ..., 10
stepped = range(0, 100, 10)     # 0, 10, 20, ..., 90

# Chromosome positions in 1 Mb windows
chrom_length = 248_956_422   # chr1
windows = [
    {"chrom": "chr1", "start": start, "end": min(start + 1_000_000, chrom_length)}
    for start in range(0, chrom_length, 1_000_000)
]

print(f"Generated {len(windows)} windows for chr1")
```

*R*

```r
indices <- seq(0, 9)            # 0, 1, 2, ..., 9
inclusive <- seq(0, 10)         # 0, 1, 2, ..., 10
stepped <- seq(0, 90, by = 10)  # 0, 10, 20, ..., 90

# Chromosome positions in 1 Mb windows
chrom_length <- 248956422   # chr1
starts <- seq(0, chrom_length - 1, by = 1000000)
windows <- data.frame(chrom = "chr1", start = starts, end = pmin(starts + 1000000, chrom_length))

print(sprintf("Generated %d windows for chr1", nrow(windows)))
```

</details>
<!-- /block-equivalents -->

## Example: Sample QC Summary Table from FASTQ Stats

Read multiple FASTQ files, compute QC metrics, and build a summary table.

```biolang
# fastq_qc_summary.bl
# Build a QC summary table from raw FASTQ files.

let sample_sheet = read_csv("samples.csv")

let read_stats = |reads| {
  let quals = reads |> map(|r| mean_phred(r.quality))
  let lengths = reads |> map(|r| seq_len(r.seq))
  let gc_vals = reads |> map(|r| gc_content(r.seq))
  {
    total_reads: len(reads),
    total_bases: sum(lengths),
    mean_length: mean(lengths),
    mean_quality: mean(quals),
    q30_pct: reads |> filter(|r| mean_phred(r.quality) >= 30) |> len() / len(reads) * 100.0,
    gc_pct: mean(gc_vals) * 100.0
  }
}

let qc_results = sample_sheet |> map(|row| {
  let r1 = read_fastq(row.fastq_r1)
  let r1_stats = read_stats(r1)
  let r2_stats = if !is_nil(row.fastq_r2) then
    read_stats(read_fastq(row.fastq_r2))
  else nil

  {
    sample_id: row.sample_id,
    total_reads: r1_stats.total_reads + (r2_stats?.total_reads ?? 0),
    total_bases: r1_stats.total_bases + (r2_stats?.total_bases ?? 0),
    mean_length: r1_stats.mean_length,
    mean_quality: r1_stats.mean_quality,
    q30_pct: r1_stats.q30_pct,
    gc_pct: r1_stats.gc_pct
  }
})

let qc_table = table(qc_results)

# Add pass/fail column
let qc_flagged = qc_table |> mutate("qc_pass", |row| row.mean_quality >= 30.0 && row.q30_pct >= 80.0 && row.total_reads >= 10_000_000)

# Summary by pass/fail
let summary = qc_flagged |> group_by("qc_pass") |> summarize(|pass, group| {
  qc_pass: pass,
  count: len(group),
  mean_reads: mean(col(group, "total_reads")),
  mean_q: mean(col(group, "mean_quality")),
})

println("QC Summary:")
println("=" * 60)
qc_flagged |> each(|row| {
  let flag = if row.qc_pass then "PASS" else "FAIL"
  println(f"  [{flag}] {row.sample_id}: {row.total_reads / 1e6:.1f}M reads, Q={row.mean_quality:.1f}, Q30={row.q30_pct:.1f}%")
})

let pass_count = qc_flagged |> filter(|r| r.qc_pass) |> len()
let fail_count = qc_flagged |> filter(|r| !r.qc_pass) |> len()
println(f"\n{pass_count} passed, {fail_count} failed out of {len(qc_flagged)} samples")

# Write results
qc_flagged |> write_tsv("qc_summary.tsv")
```

## Example: Gene Expression Matrix -- Filter and Normalize

Load a counts matrix, filter low-count genes, and apply TPM normalization.

```text
# Conceptual or diagnostic example; not directly executable.
# expression_normalize.bl
# Filter low-count genes and compute TPM from a raw counts matrix.

let counts = read_csv("gene_counts.csv")   # rows = genes, columns = samples
let gene_lengths = read_csv("gene_lengths.csv")  # gene_id, length

# Build a length lookup
let length_map = gene_lengths |> group_by("gene_id")

# Convert to table with gene metadata
let expr_table = table(counts)
let sample_cols = columns(expr_table) |> filter(|c| c != "gene_id")

# Filter: keep genes with >= 10 counts in at least 3 samples
let filtered = expr_table |> filter(|row| {
  let expressed = sample_cols |> filter(|col| row[col] >= 10) |> len()
  expressed >= 3
})

println(f"Genes before filter: {len(expr_table)}")
println(f"Genes after filter: {len(filtered)}")

# RPK: reads per kilobase — transform each row
let rpk_table = filtered |> map(|gene_row| {
  let gene_group = length_map[gene_row.gene_id]
  let gene_len = if !is_nil(gene_group) then first(gene_group) else nil
  let len_kb = (gene_len?.length ?? 1000) / 1000.0
  let updated = sample_cols |> reduce({...gene_row}, |acc, col| {
    ...acc, [col]: gene_row[col] / len_kb
  })
  updated
}) |> table()

# TPM: normalize RPK to sum to 1 million per sample
let rpk_sums = sample_cols |> map(|col| {
  col: col,
  total: rpk_table |> select(col) |> sum()
})

let tpm_table = rpk_table |> map(|row| {
  sample_cols |> reduce({...row}, |acc, col| {
    let col_sum = rpk_sums |> find(|s| s.col == col)
    {...acc, [col]: (row[col] / col_sum.total) * 1e6}
  })
}) |> table()

# Summary statistics per gene
let gene_stats = tpm_table
  |> mutate("mean_tpm", |row| sample_cols |> map(|c| row[c]) |> mean())
  |> mutate("max_tpm", |row| sample_cols |> map(|c| row[c]) |> max())
  |> mutate("cv", |row| {
    let vals = sample_cols |> map(|c| row[c])
    stdev(vals) / (mean(vals) + 1e-10)
  })

# Top variable genes
let top_variable = gene_stats
  |> sort_by(|g| -g.cv)
  |> take(20)

println("\nTop 20 most variable genes (by CV):")
top_variable |> each(|g|
  println(f"  {g.gene_id}: mean TPM={g.mean_tpm:.1f}, CV={g.cv:.2f}")
)

tpm_table |> write_tsv("tpm_normalized.tsv")
```

## Example: Merge Variant Calls from Multiple Samples

Combine VCF calls from multiple samples into a unified genotype matrix.

```text
# Conceptual or diagnostic example; not directly executable.
# merge_variants.bl
# Merge variant calls from multiple samples into a unified table.

let sample_vcfs = [
  {sample: "tumor_A",  vcf: "tumor_A.vcf.gz"},
  {sample: "tumor_B",  vcf: "tumor_B.vcf.gz"},
  {sample: "normal_A", vcf: "normal_A.vcf.gz"},
  {sample: "normal_B", vcf: "normal_B.vcf.gz"}
]

# Read all variants with sample tag
let all_calls = sample_vcfs |> flat_map(|s| {
  read_vcf(s.vcf) |> map(|v| {
    key: f"{v.chrom}:{v.pos}:{v.ref}>{v.alt}",
    chrom: v.chrom,
    pos: v.pos,
    ref_allele: v.ref,
    alt_allele: v.alt,
    sample: s.sample,
    qual: into(v.qual ?? "0", "Float"),
    depth: into(v.info?.DP ?? "0", "Int"),
    af: into(v.info?.AF ?? "0.0", "Float"),
    genotype: v.samples?.GT ?? "./."
  })
})

# Collect unique variant sites
let unique_sites = all_calls
  |> map(|v| v.key)
  |> unique()
  |> sort()

println(f"Total calls: {len(all_calls)}")
println(f"Unique variant sites: {len(unique_sites)}")

# Build genotype matrix: one row per variant site, one column per sample
let sample_names = sample_vcfs |> map(|s| s.sample)
let calls_by_key = all_calls |> group_by("key")

let merged = unique_sites |> map(|site_key| {
  let site_vals = calls_by_key[site_key]
  let first_call = first(site_vals)

  let base = {
    chrom: first_call.chrom,
    pos: first_call.pos,
    ref_allele: first_call.ref_allele,
    alt_allele: first_call.alt_allele,
    n_samples: len(site_vals)
  }

  # Add per-sample genotype columns
  let gt_fields = sample_names |> reduce({}, |acc, sname| {
    let call = site_vals |> find(|v| v.sample == sname)
    {...acc, [f"{sname}_GT"]: call?.genotype ?? "./.", [f"{sname}_AF"]: call?.af ?? 0.0}
  })

  {...base, ...gt_fields}
})

let merged_table = table(merged)

# Find variants present in tumor but absent in normal (somatic candidates)
let somatic = merged_table |> filter(|row| {
  let tumor_present = row.tumor_A_GT != "./." || row.tumor_B_GT != "./."
  let normal_absent = row.normal_A_GT == "./." && row.normal_B_GT == "./."
  tumor_present && normal_absent
})

let shared_tumor = merged_table |> filter(|row|
  row.tumor_A_GT != "./." && row.tumor_B_GT != "./."
)

println(f"\nSomatic candidates: {len(somatic)}")
println(f"Shared across tumors: {len(shared_tumor)}")
println(f"\nTop somatic candidates:")
somatic
  |> sort_by(|v| -v.n_samples)
  |> take(10)
  |> each(|v| print(f"  {v.chrom}:{v.pos} {v.ref_allele}>{v.alt_allele} (in {v.n_samples} sample(s))"))

merged_table |> write_tsv("merged_genotypes.tsv")
```

## Summary

Collections and tables give you the tools to handle the data shapes that
dominate bioinformatics: sample sheets, QC matrices, expression counts,
and multi-sample variant calls. Combined with `group_by`, `summarize`,
and `mutate`, you can express complex data wrangling pipelines concisely.

The next chapter introduces pipes and transforms -- the core of BioLang's
workflow composition model.
