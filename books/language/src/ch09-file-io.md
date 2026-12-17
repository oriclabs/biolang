# File I/O

Bioinformatics begins and ends with files. Sequencers emit FASTQ, aligners
produce BAM, callers output VCF, annotators read GFF. BioLang provides
first-class readers and writers for every major format, with consistent
interfaces and stream support for files that exceed available memory.

> **Sample data:** BioLang ships with sample files in `examples/sample-data/`
> covering FASTA, FASTQ, VCF, BED, GFF, CSV, TSV, and SAM formats. You can
> substitute these paths wherever the examples below use bare filenames.
> Run `bl run examples/quickstart.bl` to verify all files are present.

## Reading FASTA

`read_fasta()` returns a table with `id`, `description`, `seq`, and `length`
columns.

```biolang
let contigs = read_fasta("data/sequences.fasta")

for c in contigs {
    println(c.id + ": " + str(c.length) + " bp")
}

# Find the longest contig
contigs |> sort_by(|c| -c.length) |> first() |> into longest
println("Longest: " + longest.id + " (" + str(longest.length) + " bp)")
```

<!-- block-equivalents: book-ch09-read-fasta -->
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

contigs = list(SeqIO.parse("data/sequences.fasta", "fasta"))

for c in contigs:
    print(c.id + ": " + str(len(c)) + " bp")

# Find the longest contig
longest = sorted(contigs, key=lambda c: -len(c))[0]
print("Longest: " + longest.id + " (" + str(len(longest)) + " bp)")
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

contigs <- readDNAStringSet("data/sequences.fasta")
# The id is the name up to the first space
ids <- sub(" .*", "", names(contigs))

for (i in seq_along(contigs)) {
  cat(ids[i], ": ", width(contigs)[i], " bp\n", sep = "")
}

# Find the longest contig
longest <- order(-width(contigs))[1]
print(paste0("Longest: ", ids[longest], " (", width(contigs)[longest], " bp)"))
```

</details>
<!-- /block-equivalents -->

FASTA records carry the raw sequence as a string. Use bio literals for
compile-time validated sequences, and `read_fasta` for runtime file data.

## Reading FASTQ

`read_fastq()` returns a table with `id`, `description`, `seq`, `length`, and
`quality` columns. The `quality` value is the FASTQ ASCII quality string; use
`mean_phred`, `min_phred`, or `max_phred` to decode it.

```biolang
let reads = read_fastq("data/reads.fastq")

reads |> map(|r| gc_content(r.seq)) |> mean() |> into gc_mean
let summary = {
    total: len(reads),
    mean_length: reads |> map(|r| len(r.seq)) |> mean(),
    mean_qual: reads |> map(|r| mean_phred(r.quality)) |> mean(),
    gc_pct: gc_mean * 100
}

println("Reads: " + str(summary.total))
println("Mean length: " + str(round(summary.mean_length, 1)))
println("Mean quality: " + str(round(summary.mean_qual, 1)))
println("GC%: " + str(round(summary.gc_pct, 1)))
```

<!-- block-equivalents: book-ch09-read-fastq -->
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

reads = list(SeqIO.parse("data/reads.fastq", "fastq"))

gc_mean = fmean(gc_fraction(r.seq) for r in reads)
summary = {
    "total": len(reads),
    "mean_length": fmean(len(r.seq) for r in reads),
    "mean_qual": fmean(fmean(r.letter_annotations["phred_quality"]) for r in reads),
    "gc_pct": gc_mean * 100,
}

print("Reads: " + str(summary["total"]))
print("Mean length: " + str(round(summary["mean_length"], 1)))
print("Mean quality: " + str(round(summary["mean_qual"], 1)))
print("GC%: " + str(round(summary["gc_pct"], 1)))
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

library(Biostrings)

# Numbers written the way BioLang prints them (a whole float keeps ".0")
num <- function(x) if (x == trunc(x)) sprintf("%.1f", x) else format(x, digits = 15)

reads <- readQualityScaledDNAStringSet("data/reads.fastq")

gc_mean <- mean(letterFrequency(reads, "GC", as.prob = TRUE))
quals <- as(quality(reads), "IntegerList")
summary <- list(
  total = length(reads),
  mean_length = mean(width(reads)),
  mean_qual = mean(sapply(quals, mean)),
  gc_pct = gc_mean * 100
)

print(paste0("Reads: ", summary$total))
print(paste0("Mean length: ", num(round(summary$mean_length, 1))))
print(paste0("Mean quality: ", num(round(summary$mean_qual, 1))))
print(paste0("GC%: ", num(round(summary$gc_pct, 1))))
```

</details>
<!-- /block-equivalents -->

Compressed files (`.gz`) are decompressed transparently.

## Reading VCF

`read_vcf()` returns variant records with fields `chrom`, `pos`, `id`, `ref`,
`alt`, `qual`, `filter`, `info_str`, and `genotypes`.

```biolang
let variants = read_vcf("data/variants.vcf")

let passing = variants |> filter(|v| v.filter == "PASS")
let snps = passing |> filter(|v| is_snp(v))
let indels = passing |> filter(|v| is_indel(v))

println("PASS variants: " + str(len(passing)))
println("  SNPs: " + str(len(snps)))
println("  Indels: " + str(len(indels)))
```

<!-- block-equivalents: book-ch09-read-vcf -->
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

# BioPython has no VCF reader; read the eight fixed columns directly
with open("data/variants.vcf") as f:
    variants = [line.rstrip("\n").split("\t") for line in f if not line.startswith("#")]

# columns: CHROM POS ID REF ALT QUAL FILTER INFO
passing = [v for v in variants if v[6] == "PASS"]
snps = [v for v in passing if len(v[3]) == 1 and len(v[4]) == 1]
indels = [v for v in passing if len(v[3]) != len(v[4])]

print("PASS variants: " + str(len(passing)))
print("  SNPs: " + str(len(snps)))
print("  Indels: " + str(len(indels)))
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

variants <- readVcf("data/variants.vcf")

passing <- variants[fixed(variants)$FILTER == "PASS"]
snps <- passing[isSNV(passing)]
indels <- passing[isIndel(passing)]

print(paste0("PASS variants: ", length(passing)))
print(paste0("  SNPs: ", length(snps)))
print(paste0("  Indels: ", length(indels)))
```

</details>
<!-- /block-equivalents -->

## Reading BED

`read_bed()` returns interval records with `chrom`, `start`, `end`, and
optional `name`, `score`, `strand` fields depending on the number of columns.

```biolang
let targets = read_bed("data/exons.bed")

let total_bp = targets |> map(|t| t.end - t.start) |> reduce(0, |a, b| a + b)
println("Total target region: " + str(total_bp) + " bp")
println("Number of targets: " + str(len(targets)))

# Group by chromosome
let by_chrom = targets
    |> group_by("chrom")
    |> summarize(|chrom, regions| {
        chrom: chrom,
        targets: len(regions),
        bp: regions |> map(|r| r.end - r.start) |> reduce(0, |a, b| a + b)
    })
by_chrom |> each(|row|
    println(row.chrom + ": " + str(row.targets) + " targets, " + str(row.bp) + " bp")
)
```

<!-- block-equivalents: book-ch09-read-bed -->
<details>
<summary>The same in Python and Bioconductor, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
# The example files, from biolang.dev, unless they are already here.
import os, urllib.request
os.makedirs("data", exist_ok=True)
for name in ["exons.bed"]:
    if not os.path.exists(f"data/{name}"):
        request = urllib.request.Request(f"https://biolang.dev/books/data/{name}", headers={"User-Agent": "biolang-docs"})
        with urllib.request.urlopen(request) as response, open(f"data/{name}", "wb") as out:
            out.write(response.read())

from collections import defaultdict

# BioPython has no BED reader; BED starts are 0-based and ends excluded,
# so end - start is the length
with open("data/exons.bed") as f:
    targets = [(chrom, int(start), int(end)) for chrom, start, end, *_ in
               (line.split("\t") for line in f if line.strip())]

total_bp = sum(end - start for _, start, end in targets)
print("Total target region: " + str(total_bp) + " bp")
print("Number of targets: " + str(len(targets)))

# Group by chromosome; group_by lists the groups in sorted order
by_chrom = defaultdict(list)
for chrom, start, end in targets:
    by_chrom[chrom].append(end - start)
for chrom in sorted(by_chrom):
    print(chrom + ": " + str(len(by_chrom[chrom])) + " targets, " + str(sum(by_chrom[chrom])) + " bp")
```

*Bioconductor*

```r
# The example files, from biolang.dev, unless they are already here.
dir.create("data", showWarnings = FALSE)
for (name in c("exons.bed")) {
  if (!file.exists(file.path("data", name))) {
    download.file(paste0("https://biolang.dev/books/data/", name), file.path("data", name), mode = "wb", quiet = TRUE)
  }
}

library(rtracklayer)

targets <- import("data/exons.bed")

# width() is the length, whatever the coordinate convention
total_bp <- sum(width(targets))
print(paste0("Total target region: ", total_bp, " bp"))
print(paste0("Number of targets: ", length(targets)))

# Group by chromosome; group_by lists the groups in sorted order
chroms <- as.character(seqnames(targets))
for (chrom in sort(unique(chroms))) {
  regions <- targets[chroms == chrom]
  cat(chrom, ": ", length(regions), " targets, ", sum(width(regions)), " bp\n", sep = "")
}
```

</details>
<!-- /block-equivalents -->

## Reading GFF/GTF

`read_gff()` parses GFF3 into a table with `seqid`, `source`, `type`, `start`,
`end`, `score`, `strand`, `phase`, and the raw `attributes` text. Use
`read_gtf()` when you need parsed GTF attributes as a record.

```biolang
let features = read_gff("data/annotations.gff")

let genes = features |> filter(|f| f.type == "gene")
let protein_coding = genes |> filter(|g| contains(g.attributes, "protein_coding"))

println("Total genes: " + str(len(genes)))
println("Protein-coding: " + str(len(protein_coding)))

# Gene length distribution
let lengths = protein_coding |> map(|g| g.end - g.start + 1)  # GFF ends are inclusive
println("Median gene length: " + str(median(lengths)) + " bp")
println("Mean gene length: " + str(round(mean(lengths), 0)) + " bp")
```

<!-- block-equivalents: book-ch09-read-gff -->
<details>
<summary>The same in Python and Bioconductor, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
# The example files, from biolang.dev, unless they are already here.
import os, urllib.request
os.makedirs("data", exist_ok=True)
for name in ["annotations.gff"]:
    if not os.path.exists(f"data/{name}"):
        request = urllib.request.Request(f"https://biolang.dev/books/data/{name}", headers={"User-Agent": "biolang-docs"})
        with urllib.request.urlopen(request) as response, open(f"data/{name}", "wb") as out:
            out.write(response.read())

from statistics import fmean, median

# BioPython has no GFF reader; read the nine columns directly
with open("data/annotations.gff") as f:
    features = [line.rstrip("\n").split("\t") for line in f if line.strip() and not line.startswith("#")]

genes = [f for f in features if f[2] == "gene"]
protein_coding = [g for g in genes if "protein_coding" in g[8]]

print("Total genes: " + str(len(genes)))
print("Protein-coding: " + str(len(protein_coding)))

# Gene length distribution; GFF is 1-based with the end included
lengths = [int(g[4]) - int(g[3]) + 1 for g in protein_coding]
print("Median gene length: " + str(float(median(lengths))) + " bp")
print("Mean gene length: " + str(round(fmean(lengths), 0)) + " bp")
```

*Bioconductor*

```r
# The example files, from biolang.dev, unless they are already here.
dir.create("data", showWarnings = FALSE)
for (name in c("annotations.gff")) {
  if (!file.exists(file.path("data", name))) {
    download.file(paste0("https://biolang.dev/books/data/", name), file.path("data", name), mode = "wb", quiet = TRUE)
  }
}

library(rtracklayer)

# Numbers written the way BioLang prints them (a whole float keeps ".0")
num <- function(x) if (x == trunc(x)) sprintf("%.1f", x) else format(x, digits = 15)

features <- import("data/annotations.gff")

genes <- features[features$type == "gene"]
protein_coding <- genes[genes$biotype == "protein_coding"]

print(paste0("Total genes: ", length(genes)))
print(paste0("Protein-coding: ", length(protein_coding)))

# Gene length distribution; width() counts both ends
lengths <- width(protein_coding)
print(paste0("Median gene length: ", num(median(lengths)), " bp"))
print(paste0("Mean gene length: ", num(round(mean(lengths), 0)), " bp"))
```

</details>
<!-- /block-equivalents -->

## Reading GenBank and EMBL

`read_genbank()` reads both formats, plain or gzipped, and gives a list of
records: the header fields, the sequence and the features. A feature's
qualifiers are lists, since a file may repeat one. Positions are 1-based with
the end included, as in the file.

```biolang
let phage = read_genbank("J02482.gb")[0]
println(phage.id, phage.organism, phage.topology)

for f in phage.features |> filter(|f| f.type == "CDS") {
    let protein = feature_translate(phage, f)
    println(f.qualifiers.product[0], f.location, len(protein))
}

# Any location can be cut out, not only a feature's
let promoter = feature_seq(phage, "complement(join(5300..5386,1..20))")
```

`feature_translate()` uses the feature's own genetic code and reading frame,
so the result is the `/translation` in the file. Give `{table: 2}` or
`{codon_start: 3}` to override them.

For a file too large to hold, `genbank(path)` goes through it one record at a
time. `parse_genbank(text)` reads text you already have, and works in the
browser. To write, use `write_genbank(records, path)`; a name ending in
`.embl`, or `{format: "embl"}`, writes EMBL.

## Reading BLAST and HMMER Results

`read_blast()` reads BLAST's tables (`-outfmt 6` and `7`) and XML, and finds
out which it has been given. Each alignment is a row, under the column names
BLAST itself uses, with BLAST's positions.

```biolang
let hits = read_blast("hits.tsv")
let best = hits
    |> filter(|h| h.evalue < 1e-10 && h.pident > 90.0)
    |> arrange("-bitscore")
```

If you asked BLAST for other columns, name them the same way:
`read_blast("hits.tsv", {columns: "qseqid sseqid evalue qcovs"})`. Queries
without hits are left out; `{no_hits: true}` gives each a row with the other
columns empty.

`read_hmmer()` reads the `--tblout` and `--domtblout` tables of HMMER3, a row
for each target or each domain.

## Reading and Writing Alignments

`read_alignment()` reads Clustal, Stockholm, PHYLIP and aligned FASTA files and
finds out which it has been given. The result is the record `msa()` gives, so it goes
straight on to the builtins for alignments.

```biolang
let aln = read_alignment("globins.sto")
println(aln.n_seqs, "sequences of", aln.length, "columns")
println(consensus(aln))

let tree = distance_matrix(aln) |> neighbor_joining()

write_alignment(aln, "globins.phy")
```

A Stockholm file also has `annotations`, `sequence_annotations`,
`residue_annotations` and `column_annotations`; a Clustal file has
`conservation`. The sequences of a FASTA file must all have the same length;
the error names one that has not. `distance_matrix()` and `neighbor_joining()`
also take the table `read_fasta()` gives. For a file of many alignments, such as Pfam, `alignments(path)`
goes through them one at a time.

PHYLIP files do not say whether names are ten columns wide or end at a space,
or whether the sequences are in blocks. BioLang works it out, and if a file can
be read in two ways it asks: `{names: "strict", layout: "sequential"}`. The same
options choose how one is written.

## Reading CSV and TSV

`read_csv()` and `read_tsv()` return tables where column headers become field names.

```biolang
let metadata = read_csv("sample_metadata.csv")

# Group samples by condition
let groups = metadata |> group_by("condition")

for (condition, samples) in groups {
    let ids = samples |> map(|s| s.sample_id) |> join(", ")
    println(condition + ": " + ids)
}

# DESeq2-style count matrix
let counts = read_tsv("gene_counts.tsv")
let gene_names = counts |> map(|row| row.gene_id)
println("Genes in count matrix: " + str(len(gene_names)))
```

## Writing Files

Writer functions take the data and an output path, and the function name says
the format. Sequence writers take the records a reader gave you; table writers
take a table, so a list of records goes through `table()` first.

```biolang
# Write FASTA
let contigs = read_fasta("examples/sample-data/contigs.fa")
let filtered = contigs |> filter(|c| len(c.seq) >= 500)
write_fasta(filtered, "assembly_filtered.fasta")

# Write FASTQ
let reads = read_fastq("examples/sample-data/reads.fq")
let passing = reads |> filter(|r| mean_phred(r.quality) >= 20)
write_fastq(passing, "passing_R1.fastq.gz")

# Write TSV
let qc = [
    {sample: "CTRL_1", total_reads: 1200000, mapped: 1110000, depth: 31.24},
    {sample: "TREAT_1", total_reads: 980000, mapped: 902000, depth: 27.81}
]
let stats_table = qc |> map(|s| {
    sample: s.sample,
    total_reads: s.total_reads,
    pct_mapped: round(float(s.mapped) / s.total_reads * 100, 2),
    mean_depth: round(s.depth, 1)
}) |> table()
write_tsv(stats_table, "qc_summary.tsv")
```

The `.gz` extension triggers gzip compression automatically.

## Stream-Based Reading

For files too large to fit in memory -- a 300 GB whole-genome BAM, a
multi-sample VCF with millions of records -- use streaming. Stream readers
return a lazy sequence that is consumed once, record by record.

```biolang
# Stream a large FASTQ without loading it all
let stream = fastq("data/reads.fastq")

# filter and count work on the stream -- processing is lazy
let high_qual_count = stream
    |> filter(|r| mean_phred(r.quality) >= 30)
    |> filter(|r| len(r.seq) >= 100)
    |> count()

println("High-quality long reads: " + str(high_qual_count))
```

<!-- block-equivalents: book-ch09-stream-fastq -->
<details>
<summary>The same in BioPython and R, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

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

# SeqIO.parse is lazy: one record at a time
stream = SeqIO.parse("data/reads.fastq", "fastq")

high_qual_count = sum(
    1 for r in stream
    if fmean(r.letter_annotations["phred_quality"]) >= 30 and len(r.seq) >= 100
)

print("High-quality long reads: " + str(high_qual_count))
```

*R*

```r
# The example files, from biolang.dev, unless they are already here.
dir.create("data", showWarnings = FALSE)
for (name in c("reads.fastq")) {
  if (!file.exists(file.path("data", name))) {
    download.file(paste0("https://biolang.dev/books/data/", name), file.path("data", name), mode = "wb", quiet = TRUE)
  }
}

library(ShortRead)

# FastqStreamer reads the file in chunks
stream <- FastqStreamer("data/reads.fastq", n = 10000)
high_qual_count <- 0
while (length(chunk <- yield(stream))) {
  quals <- as(quality(chunk), "matrix")
  keep <- rowMeans(quals, na.rm = TRUE) >= 30 & width(chunk) >= 100
  high_qual_count <- high_qual_count + sum(keep)
}
close(stream)

print(paste0("High-quality long reads: ", high_qual_count))
```

</details>
<!-- /block-equivalents -->

Streams are consumed once. If you need multiple passes, collect into a list
or read the file again:

```biolang
# Two-pass: first pass counts, second pass filters
let total = read_fastq("data/reads.fastq") |> len()
let passing = read_fastq("data/reads.fastq")
    |> filter(|r| mean_phred(r.quality) >= 20)
    |> len()

println("Pass rate: " + str(round(passing / total * 100, 2)) + "%")
```

<!-- block-equivalents: book-ch09-two-pass -->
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

# Two-pass: first pass counts, second pass filters
total = sum(1 for _ in SeqIO.parse("data/reads.fastq", "fastq"))
passing = sum(1 for r in SeqIO.parse("data/reads.fastq", "fastq")
              if fmean(r.letter_annotations["phred_quality"]) >= 20)

print("Pass rate: " + str(round(passing / total * 100, 2)) + "%")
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

library(Biostrings)

# Numbers written the way BioLang prints them (a whole float keeps ".0")
num <- function(x) if (x == trunc(x)) sprintf("%.1f", x) else format(x, digits = 15)

# Two-pass: first pass counts, second pass filters
total <- length(readQualityScaledDNAStringSet("data/reads.fastq"))
reads <- readQualityScaledDNAStringSet("data/reads.fastq")
passing <- sum(sapply(as(quality(reads), "IntegerList"), mean) >= 20)

print(paste0("Pass rate: ", num(round(passing / total * 100, 2)), "%"))
```

</details>
<!-- /block-equivalents -->

## Reading One Region of a Large File

Most questions about a whole-genome file are about a small part of it: the
reads over one gene, the variants in one interval. Reading the whole file to
keep a thousandth of it is slow, and for a 300 GB BAM it is not possible at
all. An index lets a reader go straight to the blocks that hold a region.

`read_bam`, `read_vcf`, `read_bed`, `read_gff` and `read_fasta` take the
region as a second argument:

```biolang
# The reads over TP53, not the other three billion bases
let reads = read_bam("sample.bam", "chr17:7661779-7687538")
println(nrow(reads), "reads")

# The same for variants, annotations and reference sequence
let variants = read_vcf("cohort.vcf.gz", "chr17:7661779-7687538")
let exons    = read_gff("genes.gff3.gz", "chr17:7661779-7687538")
let tp53     = read_fasta("hg38.fa", "chr17:7661779-7687538")
```

A region is written the way `samtools` writes it, for every format: 1-based,
with both ends included. `"chr17"` alone means the whole sequence, and commas
in the numbers are allowed, so a coordinate can be pasted from a genome
browser. A deletion or a structural variant that starts before the region and
runs into it is included.

The file has to be indexed first. `index_file` writes the index each format
needs, beside the file:

```biolang
index_file("sample.bam")        # sample.bam.bai
index_file("cohort.vcf.gz")     # cohort.vcf.gz.tbi
index_file("hg38.fa")           # hg38.fa.fai
```

VCF, BED and GFF files must be compressed with `bgzip`, not plain `gzip`;
`bgzip("cohort.vcf", "cohort.vcf.gz")` does that. A `.bai` or `.tbi` index cannot address a
position past 512 Mb, which some plant and amphibian chromosomes exceed.
`index_file` notices and writes a `.csi` index instead, and
`index_file(path, {format: "csi"})` asks for one outright.

The stream readers take the same region. `bam("sample.bam", "chr1")` returns
a stream that decodes each read as it is asked for, so a whole chromosome
costs the memory of one read:

```biolang
let deep = vcf("cohort.vcf.gz", "chr1")
    |> filter(|v| v.qual >= 50)
    |> count()
```

Two mistakes are caught instead of returning nothing. Asking for `"17"` in a
file that calls the sequence `chr17`, or for `chrM` in one that calls it
`MT`, is an error that names the difference. A second argument that is not a
region, such as a misspelled `{regoin: "chr17"}`, is an error too, not a
silent read of the whole file.

## Reading bigWig Signal Tracks

A bigWig holds a number along the genome: read depth, ChIP-seq or ATAC-seq
enrichment, a conservation score. It is its own index, so there is nothing to
build first.

```biolang
let signal = read_bigwig("h3k27ac.bw", "chr17:7661779-7687538")
# chrom | start | end | value

# Mean signal over the region, weighted by the bases each interval covers
let covered = signal |> mutate("bases", |r| r.end - r.start)
let area = covered |> mutate("area", |r| r.value * r.bases) |> col("area") |> sum()
println(area / sum(col(covered, "bases")))
```

The region is written as for the other readers. The intervals that come back
are the file's own, bedGraph-style: the start counts from 0 and the end is
left out, and the first and last can reach past the region. Without a region
the whole track is read, which for a whole-genome track is a great many rows;
`bigwig(path, region?)` returns the same intervals as a stream.

## Example: Convert FASTQ to FASTA

Strip quality scores from a FASTQ file to produce a FASTA for downstream
assembly or BLAST.

```biolang
let reads = read_fastq("data/reads.fastq")

let fasta_records = reads |> map(|r| {
    id: r.id,
    description: r.description ?? "",
    seq: r.seq
})

write_fasta(fasta_records, "nanopore_reads.fasta")
println("Converted " + str(len(fasta_records)) + " reads to FASTA")
```

<!-- block-equivalents: book-ch09-fastq-to-fasta -->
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

from Bio import SeqIO

reads = SeqIO.parse("data/reads.fastq", "fastq")

# SeqIO.write drops the quality scores when it writes FASTA
count = SeqIO.write(reads, "nanopore_reads.fasta", "fasta")
print("Converted " + str(count) + " reads to FASTA")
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

library(Biostrings)

reads <- readQualityScaledDNAStringSet("data/reads.fastq")

# writeXStringSet writes FASTA by default, without the qualities
writeXStringSet(DNAStringSet(reads), "nanopore_reads.fasta")
print(paste0("Converted ", length(reads), " reads to FASTA"))
```

</details>
<!-- /block-equivalents -->

For large files, this streams through without holding everything in memory
because `map` on a stream produces a stream.

## Example: Extract Coding Sequences from GFF + FASTA

Combine a genome FASTA with GFF annotation to extract CDS sequences for each
protein-coding gene.

```text
# Conceptual or diagnostic example; not directly executable.
let genome = read_fasta("data/sequences.fasta")
let features = read_gff("data/annotations.gff")

# Build a lookup from chromosome name to sequence
let chrom_seqs = {}
for contig in genome {
    let name = split(contig.header, " ") |> first()
    chrom_seqs = {...chrom_seqs, [name]: contig.seq}
}

# Collect CDS exons grouped by transcript
let cds_features = features
    |> filter(|f| f.type == "CDS")
    |> group_by("transcript_id")

let cds_records = []

for (tx_id, exons) in cds_features {
    let sorted_exons = exons |> sort(|a, b| a.start - b.start)
    let chrom = sorted_exons[0].chrom
    let strand = sorted_exons[0].strand

    guard chrom_seqs[chrom] != nil else { continue }

    let seq = sorted_exons
        |> map(|e| slice(chrom_seqs[chrom], e.start - 1, e.end))
        |> join("")

    let final_seq = if strand == "-" { reverse_complement(seq) } else { seq }

    cds_records = cds_records + [{
        header: tx_id + " " + chrom + " " + strand,
        seq: final_seq
    }]
}

write_fasta(cds_records, "coding_sequences.fasta")
println("Extracted " + str(len(cds_records)) + " coding sequences")
```

## Example: Filter VCF by Quality and Write Passing Variants

Apply multiple quality filters to a VCF and write both passing and failing
records to separate files.

```text
# Conceptual or diagnostic example; not directly executable.
let variants = read_vcf("data/variants.vcf")

let results = variants |> map(|v| {
    let info = parse_info(v.info_str)
    let dp = info?.DP ?? 0
    let mq = info?.MQ ?? 0.0
    let af = info?.AF ?? 0.0

    let pass = v.qual >= 30.0
        && dp >= 10
        && mq >= 40.0
        && v.filter != "LowQual"

    {...v, qc_pass: pass, depth: dp, map_qual: mq, allele_freq: af}
})

let passing = results |> filter(|v| v.qc_pass)
let failing = results |> filter(|v| !v.qc_pass)

write_vcf(passing, "filtered_PASS.vcf")
write_vcf(failing, "filtered_FAIL.vcf")

println("Total: " + str(len(results)))
println("PASS: " + str(len(passing)))
println("FAIL: " + str(len(failing)))

# Summarise failure reasons
let low_qual = failing |> filter(|v| v.qual < 30.0) |> len()
let low_depth = failing |> filter(|v| v.depth < 10) |> len()
let low_mq = failing |> filter(|v| v.map_qual < 40.0) |> len()

println("Reasons (not mutually exclusive):")
println("  Low QUAL (<30): " + str(low_qual))
println("  Low depth (<10): " + str(low_depth))
println("  Low MQ (<40): " + str(low_mq))
```

## Example: Merge BED Files and Compute Coverage

Load target regions from multiple BED files, merge overlapping intervals, and
compute total coverage.

```text
# Conceptual or diagnostic example; not directly executable.
let bed_files = [
    "targets_panel_v1.bed",
    "targets_panel_v2.bed",
    "custom_hotspots.bed"
]

# Read and concatenate all regions
let all_regions = bed_files
    |> flat_map(|path| {
        let regions = read_bed(path)
        println("Loaded " + str(len(regions)) + " regions from " + path)
        regions
    })

println("Total regions before merge: " + str(len(all_regions)))

# Sort by chromosome and start position
let sorted = all_regions
    |> sort(|a, b| {
        if a.chrom != b.chrom {
            compare(a.chrom, b.chrom)
        } else {
            a.start - b.start
        }
    })

# Merge overlapping intervals
fn merge_intervals(intervals) {
    guard len(intervals) > 0 else { return [] }

    let merged = [intervals[0]]

    for region in intervals |> drop(1) {
        let last_region = merged |> last()
        if region.chrom == last_region.chrom && region.start <= last_region.end {
            # Overlapping -- extend the current interval
            let new_end = max(last_region.end, region.end)
            merged = merged |> take(len(merged) - 1)
            merged = merged + [{...last_region, end: new_end}]
        } else {
            merged = merged + [region]
        }
    }
    merged
}

let merged = merge_intervals(sorted)
println("Regions after merge: " + str(len(merged)))

let total_bp = merged |> map(|r| r.end - r.start) |> reduce(0, |a, b| a + b)
println("Total coverage: " + str(total_bp) + " bp (" + str(round(total_bp / 1e6, 2)) + " Mb)")

# Per-chromosome summary
let by_chrom = merged |> group_by("chrom")
for (chrom, regions) in by_chrom |> sort(|a, b| compare(a.0, b.0)) {
    let bp = regions |> map(|r| r.end - r.start) |> reduce(0, |a, b| a + b)
    println("  " + chrom + ": " + str(len(regions)) + " regions, " + str(bp) + " bp")
}

# Write merged BED
write_bed(merged, "merged_targets.bed")
```

## The Same in BioPython and Bioconductor

BioLang's correctness suite runs each of these in BioLang, in Python and in R, and they appear here only because the values matched on the last run; the suite also runs them through BioLang's Python and R packages. The files are the ones the website's guides use, served at https://biolang.dev/books/data/; the Python and R blocks start by downloading any they need into a `data` folder, so they run as pasted. BioPython has no BED, VCF or GFF reader, so those Python blocks read the text directly. The full set is on the [equivalents page](https://biolang.dev/docs/examples/equivalents.html).

<!-- verified-equivalents: fasta_records fasta_total_length fasta_first_gc fastq_records fastq_first_mean_phred vcf_records vcf_snps gff_genes gff_exon_length -->

#### `read_fasta`

*BioLang*

```biolang
println(len(read_fasta("data/sequences.fasta")))
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println(bl.len(bl.readFasta("data/sequences.fasta")));
```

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
print(len(list(SeqIO.parse("data/sequences.fasta", "fasta"))))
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
print(length(readDNAStringSet("data/sequences.fasta")))
```

Returns `5` in BioLang, `5` in BioPython, `5` in Bioconductor.

*BioLang*

```biolang
println(read_fasta("data/sequences.fasta") |> col("length") |> sum())
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println(bl.sum(bl.col(bl.readFasta("data/sequences.fasta"), "length")));
```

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
print(sum(len(r) for r in SeqIO.parse("data/sequences.fasta", "fasta")))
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
print(sum(width(readDNAStringSet("data/sequences.fasta"))))
```

Returns `426` in BioLang, `426` in BioPython, `426` in Bioconductor.

#### `gc_content`

*BioLang*

```biolang
println(gc_content((read_fasta("data/sequences.fasta") |> first()).seq))
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println(bl.gcContent((bl.first(bl.readFasta("data/sequences.fasta"))).seq));
```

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
from Bio.SeqUtils import gc_fraction
print(gc_fraction(next(SeqIO.parse("data/sequences.fasta", "fasta")).seq))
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
print(as.numeric(letterFrequency(readDNAStringSet("data/sequences.fasta")[[1]], "GC", as.prob = TRUE)))
```

Returns `0.3023255813953488` in BioLang, `0.3023255813953488` in BioPython, `0.3023255813953` in Bioconductor.

#### `read_fastq`

*BioLang*

```biolang
println(len(read_fastq("data/reads.fastq")))
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println(bl.len(bl.readFastq("data/reads.fastq")));
```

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

from Bio import SeqIO
print(len(list(SeqIO.parse("data/reads.fastq", "fastq"))))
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

library(Biostrings)
print(length(readQualityScaledDNAStringSet("data/reads.fastq")))
```

Returns `40` in BioLang, `40` in BioPython, `40` in Bioconductor.

#### `mean_phred`

*BioLang*

```biolang
println(mean_phred((read_fastq("data/reads.fastq") |> first()).quality))
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println(bl.meanPhred((bl.first(bl.readFastq("data/reads.fastq"))).quality));
```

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

import statistics
from Bio import SeqIO
print(statistics.mean(next(SeqIO.parse("data/reads.fastq", "fastq")).letter_annotations["phred_quality"]))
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

library(Biostrings)
print(mean(as.integer(quality(readQualityScaledDNAStringSet("data/reads.fastq"))[1])))
```

Returns `33.083333333333336` in BioLang, `33.083333333333336` in BioPython, `33.083333333333` in Bioconductor.

#### `read_vcf`

*BioLang*

```biolang
println(len(read_vcf("data/variants.vcf")))
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println(bl.len(bl.readVcf("data/variants.vcf")));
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

print(sum(not line.startswith("#") for line in open("data/variants.vcf")))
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

print(length(VariantAnnotation::readVcf("data/variants.vcf")))
```

Returns `6` in BioLang, `6` in Python, `6` in Bioconductor.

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

#### `read_gff`

*BioLang*

```biolang
println(read_gff("data/annotations.gff") |> filter(|r| r.type == "gene") |> len())
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println(bl.len(bl.filter(bl.readGff("data/annotations.gff"), (r) => (bl.equalValues((r).type, "gene")))));
```

*Python*

```python
# The example files, from biolang.dev, unless they are already here.
import os, urllib.request
os.makedirs("data", exist_ok=True)
for name in ["annotations.gff"]:
    if not os.path.exists(f"data/{name}"):
        request = urllib.request.Request(f"https://biolang.dev/books/data/{name}", headers={"User-Agent": "biolang-docs"})
        with urllib.request.urlopen(request) as response, open(f"data/{name}", "wb") as out:
            out.write(response.read())

print(sum(line.split("\t")[2] == "gene" for line in open("data/annotations.gff") if not line.startswith("#")))
```

*Bioconductor*

```r
# The example files, from biolang.dev, unless they are already here.
dir.create("data", showWarnings = FALSE)
for (name in c("annotations.gff")) {
  if (!file.exists(file.path("data", name))) {
    download.file(paste0("https://biolang.dev/books/data/", name), file.path("data", name), mode = "wb", quiet = TRUE)
  }
}

print(sum(rtracklayer::import("data/annotations.gff")$type == "gene"))
```

Returns `4` in BioLang, `4` in Python, `4` in Bioconductor.

*BioLang*

```biolang
println(read_gff("data/annotations.gff") |> filter(|r| r.type == "exon") |> map(|r| r.end - r.start + 1) |> sum())
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println(bl.sum(bl.map(bl.filter(bl.readGff("data/annotations.gff"), (r) => (bl.equalValues((r).type, "exon"))), (r) => (bl.addValues(bl.subtractValues((r).end, (r).start), 1)))));
```

*Python*

```python
# The example files, from biolang.dev, unless they are already here.
import os, urllib.request
os.makedirs("data", exist_ok=True)
for name in ["annotations.gff"]:
    if not os.path.exists(f"data/{name}"):
        request = urllib.request.Request(f"https://biolang.dev/books/data/{name}", headers={"User-Agent": "biolang-docs"})
        with urllib.request.urlopen(request) as response, open(f"data/{name}", "wb") as out:
            out.write(response.read())

print(sum(int(f[4]) - int(f[3]) + 1 for f in (line.split("\t") for line in open("data/annotations.gff") if not line.startswith("#")) if f[2] == "exon"))
```

*Bioconductor*

```r
# The example files, from biolang.dev, unless they are already here.
dir.create("data", showWarnings = FALSE)
for (name in c("annotations.gff")) {
  if (!file.exists(file.path("data", name))) {
    download.file(paste0("https://biolang.dev/books/data/", name), file.path("data", name), mode = "wb", quiet = TRUE)
  }
}

print({gff <- rtracklayer::import("data/annotations.gff"); sum(width(gff[gff$type == "exon"]))})
```

Returns `804` in BioLang, `804` in Python, `804` in Bioconductor.

<!-- /verified-equivalents -->

## Format Reference

| Function | Format | Returns |
|---|---|---|
| `read_fasta(path)` | FASTA | `[{header, seq}]` |
| `read_fastq(path)` | FASTQ | `[{id, seq, quality, comment}]` |
| `read_vcf(path)` | VCF | `[{chrom, pos, id, ref, alt, qual, filter, info_str, genotypes}]` |
| `read_bed(path)` | BED | `[{chrom, start, end, name?, score?, strand?}]` |
| `read_gff(path)` | GFF3/GTF | `[{chrom, source, type, start, end, score, strand, phase, attributes}]` |
| `read_genbank(path)` | GenBank, EMBL | `[{id, seq, organism, ..., features}]` |
| `read_blast(path)` | BLAST tables and XML | `[{qseqid, sseqid, pident, ..., evalue, bitscore}]` |
| `read_hmmer(path)` | HMMER3 tables | `[{target, query, evalue, bitscore, ...}]` |
| `read_alignment(path)` | Clustal, Stockholm, PHYLIP, FASTA | `{names, sequences, n_seqs, length, ...}` |
| `read_bam(path, region)` | BAM | reads overlapping the region (needs an index) |
| `read_bigwig(path, region?)` | bigWig | `[{chrom, start, end, value}]` |
| `index_file(path)` | BAM, FASTA, bgzipped VCF/BED/GFF | writes `.bai`, `.fai`, `.tbi` or `.csi` |
| `read_csv(path)` | CSV | `[{col1: val, col2: val, ...}]` |
| `read_tsv(path)` | TSV | `[{col1: val, col2: val, ...}]` |
| `write_fasta(records, path)` | FASTA | writes file |
| `write_fastq(records, path)` | FASTQ | writes file |
| `write_vcf(records, path)` | VCF | writes file |
| `write_bed(records, path)` | BED | writes file |
| `write_genbank(records, path)` | GenBank, EMBL | writes file |
| `write_alignment(alignment, path)` | Clustal, Stockholm, PHYLIP, FASTA | writes file |
| `write_tsv(records, path)` | CSV | writes file |

All readers accept `.gz` paths and decompress automatically. All writers
compress when the output path ends in `.gz`.
