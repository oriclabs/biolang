# Complete BioLang programs

Each program runs as it stands with `bl run` from the root of the BioLang repository
(github.com/oriclabs/biolang); the data are the small files in `examples/sample-data/`.
The block after each program is exactly what it prints. To use one on real data, change
the paths.

1. [FASTQ quality summary](#1-fastq-quality-summary)
2. [GC content per FASTA record](#2-gc-content-per-fasta-record)
3. [Filter a VCF and compute Ti/Tv](#3-filter-a-vcf-and-compute-titv)
4. [Peaks in promoters: BED overlap](#4-peaks-in-promoters-bed-overlap)
5. [Group and summarise a table](#5-group-and-summarise-a-table)
6. [A t-test per gene with BH correction](#6-a-t-test-per-gene-with-bh-correction)
7. [Save plots as SVG](#7-save-plots-as-svg)
8. [One pass over a large FASTQ](#8-one-pass-over-a-large-fastq)
9. [Errors per file, cleanup with defer](#9-errors-per-file-cleanup-with-defer)
10. [Top k-mers per contig](#10-top-k-mers-per-contig)
11. [Tests for `bl test`](#11-tests-for-bl-test)

## 1. FASTQ quality summary

```biolang
let reads = read_fastq("examples/sample-data/reads.fq")
let quals = reads |> map(|r| mean_phred(r.quality))
let good = quals |> filter(|q| q >= 30)
let lengths = reads |> col("length")

println(f"reads:          {nrow(reads)}")
println(f"total bases:    {sum(lengths)}")
println(f"mean length:    {mean(lengths):.1f}")
println(f"length range:   {min(lengths)}-{max(lengths)}")
println(f"mean quality:   {mean(quals):.1f}")
println(f"reads Q>=30:    {len(good)} ({len(good) / nrow(reads):.0%})")
println(f"mean GC:        {mean(reads |> map(|r| gc_content(r.seq))):.3f}")
```

```text
reads:          8
total bases:    836
mean length:    104.5
length range:   103-106
mean quality:   34.0
reads Q>=30:    7 (88%)
mean GC:        0.506
```

`read_fastq` holds every read in memory. For a large file, see program 8.

## 2. GC content per FASTA record

```biolang
let contigs = read_fasta("examples/sample-data/contigs.fa")
  |> mutate("gc", |r| round(gc_content(r.seq), 3))
  |> select("id", "length", "gc")
  |> arrange("-gc")
println(contigs)
let rich = contigs |> filter(|r| r.gc > 0.5) |> col("id")
println(f"GC-rich: {rich}")
```

```text
Table: 4 rows x 3 cols
 id         | length | gc
 <str>      | <int>  | <dbl>
 -----------+--------+------
 contig_002 | 763    | 0.574
 contig_004 | 2026   | 0.528
 contig_001 | 1189   | 0.5
 contig_003 | 407    | 0.432

GC-rich: [contig_002, contig_004]
```

## 3. Filter a VCF and compute Ti/Tv

`v.info` is a record of the INFO field with typed values; `v.is_snp` and
`v.is_transition` look at the first ALT allele, while `tstv_ratio` counts every ALT allele
of a multi-allelic record.

```biolang
let variants = read_vcf("examples/sample-data/calls.vcf")
let kept = variants |> filter(|v| v.filter == "PASS" && v.qual >= 30 && v.info.DP >= 20)
let snps = kept |> filter(|v| v.is_snp)
let ts = snps |> filter(|v| v.is_transition) |> len()
println(f"{len(variants)} variants, {len(kept)} pass, {len(snps)} SNPs")
println(f"transitions {ts}, transversions {len(snps) - ts}")
println(f"Ti/Tv (every ALT allele): {tstv_ratio(snps)}")
let by_impact = kept |> map(|v| {impact: v.info.IMPACT}) |> table() |> count_by("impact")
println(by_impact)
```

```text
12 variants, 10 pass, 8 SNPs
transitions 7, transversions 1
Ti/Tv (every ALT allele): 3.5
Table: 4 rows x 2 cols
 count | key
 <int> | <str>
 ------+---------
 7     | HIGH
 1     | LOW
 1     | MODIFIER
 1     | MODERATE
```

For a VCF too large to hold, `vcf(path)` streams the same records:
`vcf(path) |> filter(|v| v.filter == "PASS") |> count()`.

## 4. Peaks in promoters: BED overlap

BED coordinates stay 0-based and half-open, as in the file.

```biolang
let peaks = read_bed("examples/sample-data/chip_peaks.bed")
let promoters = read_bed("examples/sample-data/promoters.bed")

let hits = bed_intersect(peaks, promoters)
println(f"{nrow(hits)} of {nrow(peaks)} peaks overlap a promoter")

# An index for many lookups
let tree = interval_tree(promoters)
for p in peaks {
  let names = query_overlaps(tree, p.chrom, p.start, p.end) |> col("name") |> join(",")
  println(f"{p.name}  {p.chrom}:{p.start}-{p.end}  {names}")
}

let uncovered = bed_subtract(promoters, peaks)
println(f"promoter bases without a peak: {sum(uncovered |> map(|r| r.end - r.start))}")
```

```text
7 of 7 peaks overlap a promoter
peak_001  chr1:10500-11500  DDX11L1_promoter
peak_002  chr1:14500-15500  WASH7P_promoter
peak_003  chr7:55185000-55195000  EGFR_promoter
peak_004  chr7:55245000-55252000  EGFR_enhancer
peak_005  chr13:32335000-32342000  BRCA2_promoter
peak_006  chr17:7672000-7676000  TP53_promoter
peak_007  chr17:43091000-43094000  BRCA1_promoter
promoter bases without a peak: 27000
```

## 5. Group and summarise a table

```biolang
let samples = ["CTRL_1", "CTRL_2", "CTRL_3", "TREAT_1", "TREAT_2", "TREAT_3"]
let long = read_csv("examples/sample-data/gene_counts.csv")
  |> pivot_longer(samples, "sample", "count")
  |> mutate("condition", |r| if starts_with(r.sample, "CTRL") then "control" else "treated")
println(f"{nrow(long)} rows, columns {columns(long)}")

let per_gene = long
  |> filter(|r| r.condition == "treated")
  |> group_by("gene_name")
  |> summarize(|gene, rows| {gene: gene, mean_treated: mean(col(rows, "count"))})
  |> arrange("-mean_treated")
println(per_gene |> head(3))
```

```text
90 rows, columns [gene_id, gene_name, sample, count, condition]
Table: 3 rows x 2 cols
 gene  | mean_treated
 <str> | <dbl>
 ------+-------------
 MYC   | 8500.0
 EGFR  | 5500.0
 ERBB2 | 4200.0
```

## 6. A t-test per gene with BH correction

`ttest` is Welch's test. `p_adjust(p, "bh")` gives Benjamini-Hochberg adjusted p-values
in the same order.

```biolang
let counts = read_csv("examples/sample-data/gene_counts.csv")

let tested = counts |> map(|r| {
  let ctrl = [r.CTRL_1, r.CTRL_2, r.CTRL_3] |> map(|x| log2(x + 1))
  let treat = [r.TREAT_1, r.TREAT_2, r.TREAT_3] |> map(|x| log2(x + 1))
  {gene: r.gene_name, log2fc: mean(treat) - mean(ctrl), p: ttest(treat, ctrl).p_value}
})
let padj = p_adjust(tested |> map(|t| t.p), "bh")

let results = zip(tested, padj)
  |> map(|pair| {...pair[0], padj: pair[1]})
  |> table()
  |> mutate("log2fc", |r| round(r.log2fc, 2))
let significant = results |> filter(|r| r.padj < 0.01)
println(f"{nrow(significant)} of {nrow(results)} genes at FDR < 1%")
println(significant |> arrange("log2fc") |> select("gene", "log2fc") |> head(3))
```

```text
15 of 15 genes at FDR < 1%
Table: 3 rows x 2 cols
 gene  | log2fc
 <str> | <dbl>
 ------+-------
 SETD2 | -1.01
 VHL   | -1.0
 NF1   | -1.0
```

## 7. Save plots as SVG

Plot builtins return SVG text; `save_svg` writes it and returns the path. These write
`read_quality.svg` and `volcano.svg` in the working directory.

```biolang
let reads = read_fastq("examples/sample-data/reads.fq")
let quals = reads |> map(|r| mean_phred(r.quality))
let svg = histogram(quals, {title: "Mean read quality", bins: 5})
let path = save_svg(svg, "read_quality.svg")
println(f"wrote {path}: {file_exists(path)}")

let points = table([
  {gene: "TP53", log2fc: 1.6, pvalue: 0.0001},
  {gene: "MYC", log2fc: 2.3, pvalue: 0.00001},
  {gene: "BRCA1", log2fc: -1.0, pvalue: 0.002},
  {gene: "GAPDH", log2fc: 0.05, pvalue: 0.9}
])
save_svg(volcano(points, {title: "Treated vs control"}), "volcano.svg")
println(file_exists("volcano.svg"))
```

```text
wrote read_quality.svg: true
true
```

## 8. One pass over a large FASTQ

`fastq()` streams, so memory stays flat whatever the file size. `reduce` folds the stream
into one record; `filter_reads` copies passing reads from file to file without holding
them. Run it with `bl run qc.bl --param min_q=35` to change the threshold.

```biolang
let min_q = run_param("min_q", 30)

let stats = fastq("examples/sample-data/reads.fq")
  |> map(|r| {len: r.length, pass: mean_phred(r.quality) >= min_q})
  |> reduce(|acc, r| {
    reads: acc.reads + 1,
    bases: acc.bases + r.len,
    passed: acc.passed + (if r.pass then 1 else 0)
  }, {reads: 0, bases: 0, passed: 0})
println(stats)

let report = filter_reads("examples/sample-data/reads.fq", "passed.fq", {min_quality: min_q})
println(f"kept {report.passed} of {report.total}")
println(fastq("passed.fq") |> count())
```

```text
{bases: 836, passed: 7, reads: 8}
kept 7 of 8
7
```

`write_fastq` needs a list or table, so `fastq(...) |> filter(...) |> write_fastq(path)`
fails; collect first only if the result fits in memory.

## 9. Errors per file, cleanup with defer

`try` is an expression; the caught `e` is the message as a Str. `defer` runs when the
function exits, whether it returns or fails.

```biolang
fn gc_of(path) {
  defer println(f"  done with {path}")
  let records = read_fasta(path)
  if nrow(records) == 0 { error(f"{path} has no records") }
  mean(records |> map(|r| gc_content(r.seq)))
}

let paths = ["examples/sample-data/contigs.fa", "missing.fa"]
let results = paths |> map(|p| {
  try {
    {path: p, gc: round(gc_of(p), 3), error: nil}
  } catch e {
    {path: p, gc: nil, error: e}
  }
})
for r in results {
  if r.error == nil {
    println(f"{r.path}: mean GC {r.gc}")
  } else {
    println(f"{r.path}: skipped")
  }
}
```

```text
  done with examples/sample-data/contigs.fa
  done with missing.fa
examples/sample-data/contigs.fa: mean GC 0.509
missing.fa: skipped
```

## 10. Top k-mers per contig

`kmer_count(seq, k, top_n)` counts canonical k-mers and keeps the `top_n` most frequent.

```biolang
let contigs = read_fasta("examples/sample-data/contigs.fa")
for c in contigs {
  let top = kmer_count(c.seq, 4, 3) |> map(|r| f"{r.kmer}:{r.count}") |> join(" ")
  println(f"{c.id}  {top}")
}
```

```text
contig_001  GCTA:247 ATCG:243 AGCT:140
contig_002  ATCG:148 GCTA:134 GATC:84
contig_003  ATCG:76 GCTA:49 GATC:37
contig_004  ATCG:395 GCTA:392 GATC:225
```

## 11. Tests for `bl test`

Save as `qc_test.bl` and run `bl test qc_test.bl`. `bl test` runs the file's top level
once, then each top-level `test_*` function that takes no arguments; a failed `assert`
fails the test and the run exits with status 1. Do not call the tests yourself.

```biolang
fn passes_qc(read, min_q) {
  mean_phred(read.quality) >= min_q && read.length >= 50
}

fn test_good_read_passes() {
  let read = {quality: "IIIIIIIIII", length: 100}
  assert passes_qc(read, 30), "a Q40 read of 100 bases should pass"
}

fn test_short_read_fails() {
  let read = {quality: "IIIII", length: 5}
  assert !passes_qc(read, 30), "a 5-base read should fail"
}
```

`bl test qc_test.bl` prints, with timings that vary:

```text
qc_test.bl
  ok   good read passes (2 ms)
  ok   short read fails (0 ms)

2 passed, 0 failed in 1 file (7.16ms)
```
