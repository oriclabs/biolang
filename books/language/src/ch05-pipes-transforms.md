# Chapter 5: Pipes and Transforms

The pipe operator is the defining feature of BioLang. Every bioinformatics workflow
is a chain of transformations: read data, filter, transform, summarize, output. Pipes
make these chains explicit, readable, and composable.

## The Pipe Operator `|>`

The pipe `a |> f(b)` desugars to `f(a, b)`. The left-hand value becomes the first
argument of the right-hand function:

```biolang
# These are equivalent:
gc_content(dna"ATCGATCGATCG")
dna"ATCGATCGATCG" |> gc_content()

# And these:
let reads = read_fastq("data/reads.fastq")
filter(reads, |r| mean_phred(r.quality) >= 30)
reads |> filter(|r| mean_phred(r.quality) >= 30)
```

### Chaining with `.`

`x.f(b)` is a third way to write `f(x, b)`, so a chain can be written with
dots, as in JavaScript. A line that begins with `.` continues the chain:

```biolang
let read_lengths = [150, 0, 151, 149, 0]
let trimmed = read_lengths
  .filter(|n| n > 0)
  .map(|n| n - 10)
println(trimmed)   # => [140, 141, 139]
```

<!-- block-equivalents: book-pipes-method-chain -->
<details>
<summary>The same in Python and R, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
read_lengths = [150, 0, 151, 149, 0]
trimmed = [n - 10 for n in read_lengths if n > 0]
print(trimmed)
```

*R*

```r
read_lengths <- c(150, 0, 151, 149, 0)
trimmed <- read_lengths |>
  Filter(f = function(n) n > 0) |>
  sapply(FUN = function(n) n - 10)
print(trimmed)
```

</details>
<!-- /block-equivalents -->

One difference from JavaScript: `r.count()` calls the function `count(r)`,
even when the record `r` has a field named `count`. A call after `.` reaches a
field only when the field holds a function. To read the field, write `r.count`;
`bl check` warns when a call names a field that holds a value.

### Why Pipe-First Matters for Bioinformatics

Without pipes, nested function calls read inside-out:

```biolang
# Hard to follow -- you read from the innermost call outward
write_tsv(
  sort_by(
    summarize(
      group_by(
        filter(read_vcf("data/variants.vcf"), |v| v.qual >= 30),
        "chrom"
      ),
      |chrom, rows| {n: len(rows), mean_qual: mean(map(rows, |v| v.qual))}
    ),
    |row| -row.n
  ),
  "chrom_summary.tsv"
)
```

With pipes, the same workflow reads top-to-bottom, matching how you think about
the analysis:

```biolang
read_vcf("data/variants.vcf")
  |> filter(|v| v.qual >= 30)
  |> group_by("chrom")
  |> summarize(|chrom, rows| {chrom: chrom, n: len(rows), mean_qual: mean(rows |> map(|v| v.qual))})
  |> sort_by(|row| -row.n)
  |> write_tsv("chrom_summary.tsv")
```

Each line is one transformation step. You can read the pipeline like a protocol.

## Chaining Transforms

The real power emerges when you chain multiple operations. Here is a complete
read-to-report workflow:

```biolang
# Read a BAM file, compute per-chromosome alignment statistics
let per_chrom = read_bam("sample.sorted.bam")
  |> filter(|r| r.mapq >= 30 && !r.is_duplicate && !r.is_unmapped)
  |> group_by("chrom")
  |> summarize(|chrom, rows| {
    chrom: chrom,
    mapped_reads: len(rows),
    mean_mapq: mean(col(rows, "mapq")),
    mean_insert: mean(col(rows, "insert_size"))
  })
  |> sort_by(|row| -row.mapped_reads)

# The share of all mapped reads needs the total, so it is a second step.
let total = sum(col(per_chrom, "mapped_reads"))
per_chrom
  |> mutate("pct", |row| row.mapped_reads / total * 100.0)
  |> write_tsv("alignment_stats.tsv")
```

## The Tap Pipe `|>>`

Sometimes you need a side effect in the middle of a chain -- logging, writing
an intermediate file, printing a progress message -- without disrupting the data
flow. The tap pipe `|>>` evaluates the right side for its effect but passes the
left side through unchanged:

```biolang
read_fastq("data/reads.fastq")
  |>> |reads| println(f"Raw reads: {len(reads)}")
  |> filter(|r| mean_phred(r.quality) >= 25)
  |>> |reads| println(f"After quality filter: {len(reads)}")
  |> filter(|r| seq_len(r.seq) >= 50)
  |>> |reads| println(f"After length filter: {len(reads)}")
  |> write_fastq("filtered_R1.fastq.gz")
```

Output:

```
Raw reads: 2847291
After quality filter: 2541083
After length filter: 2539847
```

The tap pipe is invaluable for debugging pipelines:

```biolang
read_vcf("data/variants.vcf")
  |>> |vs| println(f"Step 0 - Raw: {len(vs)} variants")
  |> filter(|v| v.filter == "PASS")
  |>> |vs| println(f"Step 1 - PASS only: {len(vs)}")
  |> filter(|v| v.qual >= 30)
  |>> |vs| println(f"Step 2 - Qual >= 30: {len(vs)}")
  |> filter(|v| into(v.info?.DP ?? "0", "Int") >= 10)
  |>> |vs| println(f"Step 3 - Depth >= 10: {len(vs)}")
  |> write_vcf("filtered_calls.vcf.gz")
```

You can also use tap to write intermediate checkpoints:

```biolang
read_fasta("data/sequences.fasta")
  |> filter(|s| seq_len(s.seq) >= 1000)
  |>> |seqs| write_fasta(seqs, "contigs_gt1kb.fa")
  |> filter(|s| gc_content(s.seq) >= 0.3 && gc_content(s.seq) <= 0.7)
  |>> |seqs| write_fasta(seqs, "contigs_normal_gc.fa")
  |> sort_by(|s| -seq_len(s.seq))
  |> take(100)
  |> write_fasta("top100_contigs.fa")
```

## Higher-Order Functions in Pipe Chains

### `map` -- Transform Each Element

```biolang
# Extract GC content per contig
let gc_profile = read_fasta("data/sequences.fasta")
  |> map(|seq| {id: seq.id, gc: gc_content(seq.seq), length: seq_len(seq.seq)})
```

### `filter` -- Select Elements by Predicate

```biolang
# Keep only high-quality mapped reads
let good_reads = read_bam("aligned.bam")
  |> filter(|r| r.mapq >= 30)
  |> filter(|r| !r.is_duplicate)
  |> filter(|r| r.is_proper_pair)
```

### `reduce` -- Accumulate a Single Value

```biolang
# Total bases across all chromosomes
let total_bases = read_fasta("data/sequences.fasta")
  |> map(|s| seq_len(s.seq))
  |> reduce(0, |acc, n| acc + n)

println(f"Reference genome size: {total_bases / 1e9:.2f} Gb")
```

<!-- block-equivalents: book-pipes-reduce -->
<details>
<summary>The same in BioPython and Bioconductor, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*BioPython*

```python
# The example files, from biolang.dev, unless they are already here.
import os, urllib.request
os.makedirs("data", exist_ok=True)
for name in ["sequences.fasta"]:
    if not os.path.exists(f"data/{name}"):
        request = urllib.request.Request(f"https://biolang.dev/books/data/{name}", headers={"User-Agent": "biolang-docs"})
        with urllib.request.urlopen(request) as response, open(f"data/{name}", "wb") as out:
            out.write(response.read())

from functools import reduce
from Bio import SeqIO

# Total bases across all chromosomes
total_bases = reduce(lambda acc, n: acc + n,
                     (len(s.seq) for s in SeqIO.parse("data/sequences.fasta", "fasta")), 0)

print(f"Reference genome size: {total_bases / 1e9:.2f} Gb")
```

*Bioconductor*

```r
# The example files, from biolang.dev, unless they are already here.
dir.create("data", showWarnings = FALSE)
for (name in c("sequences.fasta")) {
  if (!file.exists(file.path("data", name))) {
    download.file(paste0("https://biolang.dev/books/data/", name), file.path("data", name), mode = "wb", quiet = TRUE)
  }
}

library(Biostrings)

# Total bases across all chromosomes
total_bases <- Reduce(`+`, width(readDNAStringSet("data/sequences.fasta")), 0)

print(sprintf("Reference genome size: %.2f Gb", total_bases / 1e9))
```

</details>
<!-- /block-equivalents -->

### `sort` -- Order Elements

```biolang
# Rank genes by expression level
let top_genes = read_csv("tpm.csv")
  |> sort_by(|row| -row.tpm)
  |> take(50)
  |> map(|row| row.gene_name)
```

### `flat_map` -- Map and Flatten

Essential when each input produces multiple outputs:

```biolang
# Extract all exons from a gene annotation, gene by gene
let features = read_gff("data/annotations.gff")
let all_exons = features
  |> filter(|f| f.type == "gene")
  |> flat_map(|gene| features |> filter(|c| c.type == "exon" && c.seqid == gene.seqid && c.start >= gene.start && c.end <= gene.end))

# Count k-mers across multiple sequences, reading the file one record at a time
let top_kmers = fasta("contigs.fa")
  |> kmer_count(21)        # Table sorted by count descending
  |> head(20)

# The top-N parameter returns only the most frequent k-mers. Counting still
# holds every distinct k-mer in memory; it is the result that is small.
# fasta("contigs.fa") |> kmer_count(21, 100)  # only top 100
```

### `take_while` -- Stream Until Condition Fails

```biolang
# Read sorted variants until we pass a genomic position
let nearby_variants = read_vcf("data/variants.vcf")
  |> filter(|v| v.chrom == "chr17")
  |> take_while(|v| v.pos <= 7700000)
  |> filter(|v| v.pos >= 7660000)
```

### `scan` -- Running Accumulation

Like `reduce`, but emits every intermediate value:

```biolang
# Cumulative read count across sorted BAM regions
let cumulative = read_bam("sorted.bam")
  |> group_by("chrom")
  |> summarize(|chrom, rows| {chrom: chrom, count: len(rows)})
  |> sort_by(|row| row.chrom)
  |> col("count")
  |> scan(0, |acc, n| acc + n)
```

### `window` and `chunk` -- Sliding and Fixed Blocks

```biolang
# Sliding window GC content
let gc_track = dna"ATCGATCGATCGATCGCCCCGGGG"
  |> window(10)
  |> map(|w| gc_content(w))

# Chunk reads into batches for parallel processing
let batches = read_fastq("data/reads.fastq")
  |> chunk(100_000)
  |> map(|batch| {n_reads: len(batch), mean_gc: batch |> map(|r| gc_content(r.seq)) |> mean()})
```

### `zip` -- Pair Two Collections

```biolang
# Pair forward and reverse reads
let r1 = read_fastq("data/reads.fastq")
let r2 = read_fastq("data/reads.fastq")

let paired = zip(r1, r2) |> map(|pair| {
  id: pair[0].id,
  r1_qual: mean_phred(pair[0].quality),
  r2_qual: mean_phred(pair[1].quality),
  combined_length: seq_len(pair[0].seq) + seq_len(pair[1].seq)
})
```

### `enumerate` -- Track Position

```biolang
# Number contigs by size rank
read_fasta("data/sequences.fasta")
  |> sort_by(|s| -seq_len(s.seq))
  |> enumerate()
  |> map(|pair| {rank: pair[0] + 1, id: pair[1].id, length: seq_len(pair[1].seq)})
  |> take(10)
  |> each(|row| println(f"#{row.rank}: {row.id} ({row.length} bp)"))
```

<!-- block-equivalents: book-pipes-enumerate -->
<details>
<summary>The same in BioPython and Bioconductor, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*BioPython*

```python
# The example files, from biolang.dev, unless they are already here.
import os, urllib.request
os.makedirs("data", exist_ok=True)
for name in ["sequences.fasta"]:
    if not os.path.exists(f"data/{name}"):
        request = urllib.request.Request(f"https://biolang.dev/books/data/{name}", headers={"User-Agent": "biolang-docs"})
        with urllib.request.urlopen(request) as response, open(f"data/{name}", "wb") as out:
            out.write(response.read())

from Bio import SeqIO

# Number contigs by size rank; sorted() keeps ties in file order, as sort_by does
records = sorted(SeqIO.parse("data/sequences.fasta", "fasta"), key=lambda s: -len(s.seq))
rows = [{"rank": i + 1, "id": s.id, "length": len(s.seq)} for i, s in enumerate(records)]
for row in rows[:10]:
    print(f"#{row['rank']}: {row['id']} ({row['length']} bp)")
```

*Bioconductor*

```r
# The example files, from biolang.dev, unless they are already here.
dir.create("data", showWarnings = FALSE)
for (name in c("sequences.fasta")) {
  if (!file.exists(file.path("data", name))) {
    download.file(paste0("https://biolang.dev/books/data/", name), file.path("data", name), mode = "wb", quiet = TRUE)
  }
}

library(Biostrings)

# Number contigs by size rank; order() keeps ties in file order, as sort_by does
seqs <- readDNAStringSet("data/sequences.fasta")
seqs <- seqs[order(-width(seqs))]
ids <- sub(" .*", "", names(seqs))
for (i in seq_len(min(10, length(seqs)))) {
  cat(sprintf("#%d: %s (%d bp)\n", i, ids[i], width(seqs)[i]))
}
```

</details>
<!-- /block-equivalents -->

## Pipe Binding with `|> into`

When you want to capture an intermediate result from a pipe chain, the usual
approach is `let name = expr`. But this reads right-to-left, breaking the flow.
The `|> into` operator binds the result of a pipe chain to a name while
preserving left-to-right reading order:

```biolang
# Traditional style — reads right-to-left:
let variants = read_vcf("data/variants.vcf")
let passed = variants |> filter(|v| v.qual >= 30)

# With |> into — reads left-to-right:
variants |> filter(|v| v.qual >= 30) |> into passed_again
```

The syntax `expr |> into name` is equivalent to `let name = expr`. It evaluates
the expression, binds the result to `name` (creating or shadowing), and returns
the value.

This is especially useful in multi-step workflows where you need to reference
intermediate results:

```biolang
# Multi-step pipeline with into
read_fastq("data/reads.fastq")
  |> filter(|r| mean_phred(r.quality) >= 30)
  |> into high_quality

high_quality
  |> map(|r| {...r, trim_end: trim_quality(r.quality, 20)})
  |> into trimmed

println(f"Kept {len(high_quality)} reads, trimmed to {len(trimmed)}")
```

Each `|> into` step saves the result under a name so it can be reused later,
without wrapping the whole chain in `let x = (...)`. The pipeline reads
top-to-bottom, matching the conceptual flow of the analysis.

## Example: FASTQ Quality Filtering Pipeline

A complete quality filtering workflow with logging at each step.

```biolang
# quality_filter.bl
# Multi-step FASTQ quality filtering pipeline.

let input_r1 = "raw_data/sample_R1.fastq.gz"
let input_r2 = "raw_data/sample_R2.fastq.gz"

# Process R1 and R2 in parallel-style
let process_reads = |input_path, label| {
  read_fastq(input_path)
    |>> |reads| println(f"[{label}] Input: {len(reads)} reads")

    # Step 1: Remove short reads
    |> filter(|r| seq_len(r.seq) >= 50)
    |>> |reads| println(f"[{label}] After length filter: {len(reads)}")

    # Step 2: Filter by mean quality
    |> filter(|r| mean_phred(r.quality) >= 25)
    |>> |reads| println(f"[{label}] After quality filter: {len(reads)}")

    # Step 3: Remove low-complexity reads
    |> filter(|r| {
      let gc = gc_content(r.seq)
      gc > 0.1 && gc < 0.9
    })
    |>> |reads| println(f"[{label}] After complexity filter: {len(reads)}")
}

let filtered_r1 = process_reads(input_r1, "R1")
let filtered_r2 = process_reads(input_r2, "R2")

# Keep only concordant pairs (both mates survived)
let r1_ids = filtered_r1 |> map(|r| r.id) |> set()
let r2_ids = filtered_r2 |> map(|r| r.id) |> set()
let shared_ids = intersection(r1_ids, r2_ids)

let paired_r1 = filtered_r1 |> filter(|r| contains(shared_ids, r.id))
let paired_r2 = filtered_r2 |> filter(|r| contains(shared_ids, r.id))

println(f"\nFinal paired reads: {len(paired_r1)} pairs")

paired_r1 |> write_fastq("filtered/sample_R1.fastq.gz")
paired_r2 |> write_fastq("filtered/sample_R2.fastq.gz")

# Orphan reads (mate was filtered out)
let orphan_r1 = filtered_r1 |> filter(|r| !contains(shared_ids, r.id))
let orphan_r2 = filtered_r2 |> filter(|r| !contains(shared_ids, r.id))
let orphans = concat(orphan_r1, orphan_r2)
println(f"Orphan reads: {len(orphans)}")
orphans |> write_fastq("filtered/sample_orphans.fastq.gz")
```

## Example: Variant Annotation Pipeline

Read VCF, classify variants, annotate against known databases, filter, and report.

```biolang
# annotate_variants.bl
# Variant annotation and classification pipeline.

let known_pathogenic = read_csv("clinvar_pathogenic.csv")
  |> map(|r| f"{r.chrom}:{r.pos}:{r.ref}>{r.alt}")
  |> set()

let gnomad_af = read_csv("gnomad_af.csv")
  |> map(|r| {key: f"{r.chrom}:{r.pos}:{r.ref}>{r.alt}", af: into(r.af, "Float")})
  |> group_by("key")
  |> summarize(|key, rows| {key: key, af: first(rows).af})

read_vcf("data/variants.vcf") |> to_table()

  # Step 1: Basic quality filter
  |> filter(|v| v.qual >= 30 && v.filter == "PASS")
  |>> |vs| println(f"After quality filter: {len(vs)}")

  # Step 2: Classify variant type
  |> map(|v| {
    ...v,
    key: f"{v.chrom}:{v.pos}:{v.ref}>{v.alt}",
    vtype: variant_type(variant(v.chrom, v.pos, v.ref, v.alt))
  })

  # Step 3: Annotate with population frequency
  |> map(|v| {
    let gnomad = gnomad_af |> filter(|g| g.key == v.key) |> first()
    {...v, gnomad_af: gnomad?.af ?? 0.0}
  })

  # Step 4: Annotate with ClinVar pathogenicity
  |> map(|v| {
    ...v,
    is_known_pathogenic: contains(known_pathogenic, v.key)
  })

  # Step 5: Assign priority tier
  |> map(|v| {
    let tier = if v.is_known_pathogenic then "Tier1_Known"
      else if v.gnomad_af < 0.001 && v.vtype != "Snp" then "Tier2_RareIndel"
      else if v.gnomad_af < 0.01 then "Tier3_Rare"
      else "Tier4_Common"
    {...v, tier: tier}
  })
  |>> |vs| {
    let by_tier = vs |> group_by("tier")
    let tier_counts = keys(by_tier) |> map(|tier| f"{tier}: {len(by_tier[tier])}")
    println(f"Tier distribution: {tier_counts}")
  }

  # Step 6: Filter to actionable variants
  |> filter(|v| v.tier == "Tier1_Known" || v.tier == "Tier2_RareIndel")
  |>> |vs| println(f"Actionable variants: {len(vs)}")

  # Step 7: Sort by priority and position
  |> sort_by(|v| v.pos)
  |> sort_by(|v| v.chrom)
  |> sort_by(|v| v.tier)

  # Step 8: Generate report
  |> map(|v| {
    chrom: v.chrom,
    pos: v.pos,
    ref_allele: v.ref,
    alt_allele: v.alt,
    type: v.vtype,
    qual: v.qual,
    gnomad_af: v.gnomad_af,
    tier: v.tier,
    clinvar: if v.is_known_pathogenic then "Pathogenic" else "."
  })
  |> table()
  |> write_tsv("annotated_actionable.tsv")
```

## Example: Multi-Sample Comparison with Zip and Reduce

Compare variant calls across matched tumor-normal pairs and compute concordance.

```biolang
# multi_sample_compare.bl
# Compare variant calls across tumor-normal pairs.

let pairs = [
  {tumor: "patient1_tumor.vcf.gz", normal: "patient1_normal.vcf.gz", patient: "P001"},
  {tumor: "patient2_tumor.vcf.gz", normal: "patient2_normal.vcf.gz", patient: "P002"},
  {tumor: "patient3_tumor.vcf.gz", normal: "patient3_normal.vcf.gz", patient: "P003"}
]

# Process each pair
let pair_results = pairs |> map(|pair| {
  let tumor_vars = read_vcf(pair.tumor)
    |> filter(|v| v.qual >= 30)
    |> map(|v| f"{v.chrom}:{v.pos}:{v.ref}>{v.alt}")
    |> set()

  let normal_vars = read_vcf(pair.normal)
    |> filter(|v| v.qual >= 30)
    |> map(|v| f"{v.chrom}:{v.pos}:{v.ref}>{v.alt}")
    |> set()

  let somatic = difference(tumor_vars, normal_vars)
  let germline = intersection(tumor_vars, normal_vars)
  let normal_only = difference(normal_vars, tumor_vars)

  {
    patient: pair.patient,
    tumor_total: len(tumor_vars),
    normal_total: len(normal_vars),
    somatic: len(somatic),
    germline: len(germline),
    normal_only: len(normal_only),
    somatic_variants: somatic
  }
})

# Summary table
let summary = table(pair_results |> map(|r| {
  patient: r.patient,
  tumor_total: r.tumor_total,
  normal_total: r.normal_total,
  somatic: r.somatic,
  germline: r.germline,
  somatic_rate: r.somatic / r.tumor_total * 100.0
}))

println("Patient Variant Comparison")
println("=" * 70)
summary |> each(|row|
  println(f"  {row.patient}: tumor={row.tumor_total}, somatic={row.somatic} ({row.somatic_rate:.1f}%), germline={row.germline}")
)

# Find recurrent somatic variants (present in 2+ patients)
let all_somatic = pair_results
  |> flat_map(|r| into(r.somatic_variants, "List") |> map(|v| {variant: v, patient: r.patient}))
  |> group_by("variant")
  |> summarize(|variant, rows| {
    variant: variant,
    n_patients: len(rows),
    patients: rows |> map(|v| v.patient)
  })
  |> filter(|row| row.n_patients >= 2)
  |> sort_by(|row| -row.n_patients)

println(f"\nRecurrent somatic variants (in >= 2 patients): {len(all_somatic)}")
all_somatic |> take(20) |> each(|v|
  println(f"  {v.variant} -- found in {v.n_patients} patients: {v.patients}")
)

# Cross-patient aggregates via reduce
let totals = pair_results |> reduce(
  {total_somatic: 0, total_germline: 0, patients: 0},
  |acc, r| {
    total_somatic: acc.total_somatic + r.somatic,
    total_germline: acc.total_germline + r.germline,
    patients: acc.patients + 1
  }
)

println(f"\nCohort totals across {totals.patients} patients:")
println(f"  Mean somatic variants: {totals.total_somatic / totals.patients:.0f}")
println(f"  Mean germline variants: {totals.total_germline / totals.patients:.0f}")

# Zip tumor-normal read depths for concordance check
let p1_tumor_depths = read_vcf(pairs[0].tumor) |> map(|v| into(v.info?.DP ?? "0", "Int"))
let p1_normal_depths = read_vcf(pairs[0].normal) |> map(|v| into(v.info?.DP ?? "0", "Int"))

let depth_comparison = zip(p1_tumor_depths, p1_normal_depths)
  |> map(|pair| {tumor_dp: pair[0], normal_dp: pair[1], ratio: pair[0] / (pair[1] + 1.0)})
  |> filter(|d| d.ratio > 3.0)   # flag positions with 3x tumor vs normal depth

println(f"\nPatient 1 depth outliers (tumor/normal > 3x): {len(depth_comparison)}")
```

## Summary

Pipes and transforms are the backbone of BioLang. The `|>` operator turns nested
function calls into linear, readable workflows. The tap pipe `|>>` lets you
observe and debug without disrupting the data flow. The `|> into` operator
captures intermediate results without breaking left-to-right reading order.
Higher-order functions like `map`, `filter`, `reduce`, `flat_map`, `zip`, and
`window` cover the full range of data transformation patterns you encounter in
bioinformatics pipelines.

Every example in this chapter represents a real analysis pattern: quality filtering,
variant annotation, multi-sample comparison. As your pipelines grow more complex,
pipes keep them readable and composable.
