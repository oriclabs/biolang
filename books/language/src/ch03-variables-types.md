# Chapter 3: Variables and Types

BioLang has a rich type system designed around bioinformatics data. This chapter
covers variable bindings, the full set of types, records, type checking and coercion,
and nil handling.

## `let` Bindings

Variables are introduced with `let` and are immutable by default:

```biolang
let sample_id = "TCGA-A1-A0SP"
let min_depth = 30
let reference = dna"ATCGATCGATCG"
```

Binding a name again with `let` in the same scope shadows the earlier binding:

```biolang
let threshold = 0.05
let threshold = 0.01   # threshold is now 0.01
```

## Reassignment

Use `=` without `let` to reassign an existing variable:

```biolang
let total_reads = 0
total_reads = total_reads + 1847293

let status = "pending"
status = "complete"
```

## Primitive Types

| Type | Examples | Description |
|------|----------|-------------|
| `Int` | `42`, `-1`, `1_000_000` | 64-bit integer |
| `Float` | `3.14`, `1e-10`, `0.05` | 64-bit float |
| `Str` | `"hello"`, `f"GC: {gc}"`, `r"C:\data"` | UTF-8 string |
| `Bool` | `true`, `false` | Boolean |
| `Nil` | `nil` | Absence of value |

```biolang
let num_samples = 48
let p_value = 3.2e-8
let experiment = "RNA-seq time course"
let is_paired_end = true
let adapter_seq = nil   # not yet determined

# String variants
let name = "sample_01"                  # regular string (\n = newline, \t = tab)
let msg = f"Found {num_samples} reads"  # f-string with interpolation
let path = r"C:\Users\data\reads.fq"    # raw string (backslashes literal)
```

## Bio Types

These types carry domain semantics beyond raw data:

| Type | Literal | Description |
|------|---------|-------------|
| `DNA` | `dna"ATCG"` | DNA sequence (IUPAC) |
| `RNA` | `rna"AUGC"` | RNA sequence |
| `Protein` | `protein"MVLK"` | Amino acid sequence |
| `Quality` | `qual"IIIHH"` | Phred+33 quality scores |
| `Interval` | `interval("chr1", 1000, 2000)` | Genomic interval |
| `Variant` | `variant("chr17", 7674220, "C", "T")` | Sequence variant |

```biolang
let primer_fwd = dna"TGTAAAACGACGGCCAGT"
let stop_codon = rna"UAG"
let signal_peptide = protein"MKWVTFISLLFLFSSAYS"
let read_quals = qual"IIIIIIIIHHHHHGGGGFFFF"

# Genomic coordinates
let tp53_exon1 = interval("chr17", 7668421, 7669690)
let brca1_snp = variant("chr17", 43094464, "G", "A")
```

### Interval Type

Intervals represent genomic regions with chromosome, start, and end:

```biolang
let region = interval("chr1", 1000000, 2000000)
println(region.chrom)   # => "chr1"
println(region.start)   # => 1000000
println(region.end)     # => 2000000
println(region.end - region.start)  # => 1000000

# Interval arithmetic
let exon1 = interval("chr1", 1000, 1500)
let exon2 = interval("chr1", 1400, 2000)
println(exon1.end > exon2.start && exon2.end > exon1.start)  # => true
println(interval("chr1", max(exon1.start, exon2.start), min(exon1.end, exon2.end)))  # => interval("chr1", 1400, 1500)
```

<!-- block-equivalents: book-types-interval -->
<details>
<summary>The same in Python and Bioconductor, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
# An interval as BioLang keeps one: 0-based start, end excluded
region = {"chrom": "chr1", "start": 1000000, "end": 2000000}
print(region["chrom"])
print(region["start"])
print(region["end"])
print(region["end"] - region["start"])

# Interval arithmetic
exon1 = {"chrom": "chr1", "start": 1000, "end": 1500}
exon2 = {"chrom": "chr1", "start": 1400, "end": 2000}
print(exon1["end"] > exon2["start"] and exon2["end"] > exon1["start"])
# BioLang writes an interval as chrom:start-end(strand), "." for no strand
start, end = max(exon1["start"], exon2["start"]), min(exon1["end"], exon2["end"])
print(f"chr1:{start}-{end}(.)")
```

*Bioconductor*

```r
suppressPackageStartupMessages(library(GenomicRanges))

# GRanges counts from 1 and includes the end; BioLang's [1000000, 2000000)
# is 1000001..2000000 here
region <- GRanges("chr1", IRanges(start = 1000000 + 1, end = 2000000))
print(as.character(seqnames(region)))
print(start(region) - 1)
print(end(region))
print(width(region))

# Interval arithmetic
exon1 <- GRanges("chr1", IRanges(start = 1000 + 1, end = 1500))
exon2 <- GRanges("chr1", IRanges(start = 1400 + 1, end = 2000))
print(overlapsAny(exon1, exon2))
# BioLang writes an interval as chrom:start-end(strand), 0-based start
common <- pintersect(exon1, exon2)
print(sprintf("%s:%d-%d(.)", as.character(seqnames(common)), start(common) - 1, end(common)))
```

</details>
<!-- /block-equivalents -->

### Variant Type

Variants represent sequence changes at specific positions:

```biolang
let snv = variant("chr7", 55249071, "C", "T")
println(snv.chrom)    # => "chr7"
println(snv.pos)      # => 55249071
println(snv.ref_allele)  # => "C"
println(snv.alt_allele)  # => "T"

# Classify variant type
println(variant_type(snv))   # => "Snp"

let indel = variant("chr7", 55249071, "CT", "C")
println(variant_type(indel)) # => "Indel"
```

<!-- block-equivalents: book-types-variant -->
<details>
<summary>The same in Python and R, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
# BioLang's variant_type() labels: "Snp", "Indel", "Mnp" or "Other"
def variant_type(ref, alt):
    if len(ref) == 1 and len(alt) == 1:
        return "Snp"
    if len(ref) != len(alt):
        return "Indel"
    return "Mnp"


snv = {"chrom": "chr7", "pos": 55249071, "ref": "C", "alt": "T"}
print(snv["chrom"])
print(snv["pos"])
print(snv["ref"])
print(snv["alt"])

# Classify variant type
print(variant_type(snv["ref"], snv["alt"]))

indel = {"chrom": "chr7", "pos": 55249071, "ref": "CT", "alt": "C"}
print(variant_type(indel["ref"], indel["alt"]))
```

*R*

```r
# BioLang's variant_type() labels: "Snp", "Indel", "Mnp" or "Other"
variant_type <- function(ref, alt) {
  if (nchar(ref) == 1 && nchar(alt) == 1) return("Snp")
  if (nchar(ref) != nchar(alt)) return("Indel")
  "Mnp"
}

snv <- list(chrom = "chr7", pos = 55249071L, ref = "C", alt = "T")
print(snv$chrom)
print(snv$pos)
print(snv$ref)
print(snv$alt)

# Classify variant type
print(variant_type(snv$ref, snv$alt))

indel <- list(chrom = "chr7", pos = 55249071L, ref = "CT", alt = "C")
print(variant_type(indel$ref, indel$alt))
```

</details>
<!-- /block-equivalents -->

## Records

Records are BioLang's primary structured data type. They map naturally to the
tabular, metadata-rich world of bioinformatics:

```biolang
let sample = {
  sample_id: "S001",
  patient: "P-4821",
  tissue: "tumor",
  reads: 45_000_000,
  mean_coverage: 32.5,
  contamination: 0.02
}

println(sample.sample_id)       # => "S001"
println(sample.mean_coverage)   # => 32.5
```

<!-- block-equivalents: book-types-records -->
<details>
<summary>The same in Python and R, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
sample = {
    "sample_id": "S001",
    "patient": "P-4821",
    "tissue": "tumor",
    "reads": 45_000_000,
    "mean_coverage": 32.5,
    "contamination": 0.02,
}

print(sample["sample_id"])
print(sample["mean_coverage"])
```

*R*

```r
sample <- list(
  sample_id = "S001",
  patient = "P-4821",
  tissue = "tumor",
  reads = 45000000,
  mean_coverage = 32.5,
  contamination = 0.02
)

print(sample$sample_id)
print(sample$mean_coverage)
```

</details>
<!-- /block-equivalents -->

### String Keys

Record keys can be identifiers or strings:

```text
# Conceptual or diagnostic example; not directly executable.
let annotation = {
  "gene_name": "EGFR",
  "Gene Ontology": "GO:0005524",
  chrom: "chr7"
}

println(annotation."Gene Ontology")   # => "GO:0005524"
```

### Record Spread

The spread operator `...` merges one record into another. Later keys override
earlier ones:

```biolang
let defaults = {
  aligner: "bwa-mem2",
  min_mapq: 30,
  mark_duplicates: true,
  reference: "GRCh38"
}

let sample_config = {
  ...defaults,
  sample_id: "S001",
  min_mapq: 20   # override the default
}

println(sample_config.aligner)   # => "bwa-mem2"
println(sample_config.min_mapq)  # => 20
```

<!-- block-equivalents: book-types-spread -->
<details>
<summary>The same in Python and R, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
defaults = {
    "aligner": "bwa-mem2",
    "min_mapq": 30,
    "mark_duplicates": True,
    "reference": "GRCh38",
}

sample_config = {
    **defaults,
    "sample_id": "S001",
    "min_mapq": 20,  # override the default
}

print(sample_config["aligner"])
print(sample_config["min_mapq"])
```

*R*

```r
defaults <- list(
  aligner = "bwa-mem2",
  min_mapq = 30L,
  mark_duplicates = TRUE,
  reference = "GRCh38"
)

# modifyList keeps the defaults and overrides what the second list names
sample_config <- modifyList(defaults, list(
  sample_id = "S001",
  min_mapq = 20L
))

print(sample_config$aligner)
print(sample_config$min_mapq)
```

</details>
<!-- /block-equivalents -->

This pattern is essential for bioinformatics pipelines where you have standard
parameters with per-sample overrides.

### Nested Records

Records can nest to arbitrary depth:

```biolang
let variant_annotation = {
  variant: variant("chr17", 7674220, "C", "T"),
  gene: {
    name: "TP53",
    transcript: "NM_000546.6",
    exon: 7,
    consequence: "missense_variant"
  },
  population: {
    gnomad_af: 0.00003,
    clinvar: "Pathogenic",
    cosmic_count: 4521
  },
  prediction: {
    sift: {score: 0.001, label: "deleterious"},
    polyphen: {score: 0.998, label: "probably_damaging"}
  }
}

println(variant_annotation.gene.consequence)
println(variant_annotation.prediction.sift.score)
```

<!-- block-equivalents: book-types-nested -->
<details>
<summary>The same in Python and R, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
variant_annotation = {
    "variant": {"chrom": "chr17", "pos": 7674220, "ref": "C", "alt": "T"},
    "gene": {
        "name": "TP53",
        "transcript": "NM_000546.6",
        "exon": 7,
        "consequence": "missense_variant",
    },
    "population": {
        "gnomad_af": 0.00003,
        "clinvar": "Pathogenic",
        "cosmic_count": 4521,
    },
    "prediction": {
        "sift": {"score": 0.001, "label": "deleterious"},
        "polyphen": {"score": 0.998, "label": "probably_damaging"},
    },
}

print(variant_annotation["gene"]["consequence"])
print(variant_annotation["prediction"]["sift"]["score"])
```

*R*

```r
variant_annotation <- list(
  variant = list(chrom = "chr17", pos = 7674220L, ref = "C", alt = "T"),
  gene = list(
    name = "TP53",
    transcript = "NM_000546.6",
    exon = 7L,
    consequence = "missense_variant"
  ),
  population = list(
    gnomad_af = 0.00003,
    clinvar = "Pathogenic",
    cosmic_count = 4521L
  ),
  prediction = list(
    sift = list(score = 0.001, label = "deleterious"),
    polyphen = list(score = 0.998, label = "probably_damaging")
  )
)

print(variant_annotation$gene$consequence)
print(variant_annotation$prediction$sift$score)
```

</details>
<!-- /block-equivalents -->

## Type Checking

BioLang provides introspection functions for runtime type checking:

```biolang
let seq = dna"ATCG"
println(type(seq))       # => "DNA"
println(is_dna(seq))     # => true
println(is_rna(seq))     # => false

let rec = {name: "BRCA1", chrom: "chr17"}
println(type(rec))       # => "Record"
println(is_record(rec))  # => true
println(is_str(rec))     # => false
```

<!-- block-equivalents: book-types-checks -->
<details>
<summary>The same in BioPython and Bioconductor, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*BioPython*

```python
from Bio.Seq import Seq


# BioPython's Seq carries no alphabet, so tell the kind from the letters
def molecule_type(s):
    letters = set(str(s).upper())
    if letters <= set("ACGTN"):
        return "DNA"
    if letters <= set("ACGUN"):
        return "RNA"
    return "Protein"


seq = Seq("ATCG")
print(molecule_type(seq))
print(molecule_type(seq) == "DNA")
print(molecule_type(seq) == "RNA")

# A dict plays the part of a BioLang record
rec = {"name": "BRCA1", "chrom": "chr17"}
print("Record" if isinstance(rec, dict) else type(rec).__name__)
print(isinstance(rec, dict))
print(isinstance(rec, str))
```

*Bioconductor*

```r
library(Biostrings)

# Biostrings keeps the kind in the class: DNAString, RNAString or AAString
molecule_type <- function(s) {
  unname(c(DNAString = "DNA", RNAString = "RNA", AAString = "Protein")[class(s)[1]])
}

seq <- DNAString("ATCG")
print(molecule_type(seq))
print(is(seq, "DNAString"))
print(is(seq, "RNAString"))

# A named list plays the part of a BioLang record
rec <- list(name = "BRCA1", chrom = "chr17")
print(if (is.list(rec)) "Record" else class(rec))
print(is.list(rec))
print(is.character(rec))
```

</details>
<!-- /block-equivalents -->

Available type check functions:

```biolang
let val = dna"ATCG"
is_int(val)
is_float(val)
is_str(val)
is_bool(val)
is_nil(val)
is_dna(val)
is_rna(val)
is_protein(val)
is_quality(val)
is_list(val)
is_set(val)
is_record(val)
is_table(val)
is_interval(val)
is_variant(val)
```

## Type Coercion with `into`

`into(value, "TargetType")` converts between compatible types:

```biolang
# String to DNA
let seq = into("ATCGATCG", "DNA")

# DNA to RNA (transcription)
let mrna = into(dna"ATCGATCG", "RNA")

# Int to Float
let ratio = into(42, "Float")

# String to Int
let depth = into("30", "Int")

# List of records to Table
let rows = [{gene: "TP53", pval: 0.001}, {gene: "BRCA1", pval: 0.05}]
let tbl = into(rows, "Table")
```

## Type Aliases

Define aliases to make code self-documenting:

```text
# Conceptual or diagnostic example; not directly executable.
type Locus = Record
type SampleMeta = Record
type QCMetrics = Record

let build_locus = |chrom, start, end, gene| {
  chrom: chrom, start: start, end: end, gene: gene
}

let tp53 = build_locus("chr17", 7668421, 7687490, "TP53")
```

## Nil Handling

Bioinformatics data is full of missing values -- absent annotations, failed QC
metrics, unmapped reads. BioLang has two operators for nil handling. (`null`
is another name for `nil`, for readers coming from JavaScript or JSON.)

### `??` Null Coalesce

Returns the left side if non-nil, otherwise the right:

```biolang
let depth = sample.coverage ?? 0
let gene_name = annotation.symbol ?? annotation.id ?? "unknown"

# Useful for optional settings in a config record
let config = {min_quality: 30}
let min_qual = config.min_quality ?? 20
let threads = config.threads ?? 4
```

### `?.` Optional Chain

Safely accesses nested fields, returning nil if any intermediate value is nil:

```biolang
let variant_record = {
  annotation: {clinvar: {significance: "Pathogenic"}}
}
let clinvar_status = variant_record?.annotation?.clinvar?.significance
# Returns nil if annotation, clinvar, or significance is missing

# Combine with ??
let pathogenicity = variant_record?.annotation?.clinvar?.significance ?? "Unknown"
```

## Example: Building a Sample Metadata Registry

```biolang
# sample_registry.bl
# Parse a sample sheet and build a typed metadata registry.

let defaults = {
  platform: "Illumina",
  chemistry: "NovaSeq 6000",
  read_length: 150,
  paired: true,
  reference: "GRCh38"
}

let raw_sheet = read_csv("sample_sheet.csv")

let registry = raw_sheet |> map(|row| {
  ...defaults,
  sample_id: row.Sample_ID,
  patient_id: row.Patient ?? "unknown",
  tissue: row.Tissue,
  condition: row.Condition ?? "normal",
  fastq_r1: row.FASTQ_R1,
  fastq_r2: row.FASTQ_R2 ?? nil,
  paired: !is_nil(row.FASTQ_R2),
  library_prep: row.Library ?? "WGS",
  date: row.Date
})

# Validate: every sample must have R1
let invalid = registry |> filter(|s| is_nil(s.fastq_r1))
if len(invalid) > 0 then {
  println(f"ERROR: {len(invalid)} samples missing FASTQ R1:")
  invalid |> each(|s| println(f"  {s.sample_id}"))
  exit(1)
}

# Group by condition for downstream analysis
let by_condition = registry |> group_by("condition")
by_condition |> keys() |> each(|condition| {
  println(f"{condition}: {len(by_condition[condition])} samples")
  by_condition[condition] |> each(|s| println(f"  {s.sample_id} ({s.tissue})"))
})

# Summary
let tumor_count = registry |> filter(|s| s.condition == "tumor") |> len()
let normal_count = registry |> filter(|s| s.condition == "normal") |> len()
println(f"\nRegistry: {len(registry)} samples ({tumor_count} tumor, {normal_count} normal)")
```

## Example: Parsing and Validating Variant Records

```biolang
# validate_variants.bl
# Read a VCF file, parse variants into typed records, validate, classify.

let raw_variants = read_vcf("data/variants.vcf")

# Build typed variant records with full annotation
let typed_variants = raw_variants |> map(|v| {
  var: variant(v.chrom, v.pos, v.ref, v.alt),
  qual: into(v.qual ?? "0", "Float"),
  depth: into(v.info?.DP ?? "0", "Int"),
  allele_freq: into(v.info?.AF ?? "0.0", "Float"),
  genotype: v.gt ?? "./.",
  filter_status: v.filter
})

# Validate variant quality
let validate = |v| {
  let issues = []
  if v.qual < 30.0 then issues = issues ++ ["low_qual"]
  if v.depth < 10 then issues = issues ++ ["low_depth"]
  if v.allele_freq < 0.05 then issues = issues ++ ["low_af"]
  if v.genotype == "./." then issues = issues ++ ["missing_gt"]
  {...v, issues: issues, is_valid: len(issues) == 0}
}

let validated = typed_variants |> map(validate)

# Classify variants
let classify = |v| {
  let vtype = variant_type(v.var)
  let size = if vtype == "Snp" then 1
    else abs(len(v.var.alt_allele) - len(v.var.ref_allele))
  {...v, variant_type: vtype, size: size}
}

let classified = validated |> map(classify)

# Report summary
let total = len(classified)
let valid = classified |> filter(|v| v.is_valid) |> len()
let by_type = classified |> group_by("variant_type")

println(f"Total variants: {total}")
println(f"Passing filters: {valid} ({valid * 100.0 / total:.1f}%)")
println(f"\nBy type:")
by_type |> keys() |> each(|vtype| println(f"  {vtype}: {len(by_type[vtype])}"))

# Flag high-impact variants
let high_impact = classified
  |> filter(|v| v.is_valid && v.variant_type != "Snp" && v.size > 50)
  |> sort_by(|v| -v.size)

println(f"\nHigh-impact structural variants (>50bp): {len(high_impact)}")
high_impact |> take(10) |> each(|v| {
  println(f"  {v.var.chrom}:{v.var.pos} {v.variant_type} size={v.size} AF={v.allele_freq:.3f}")
})
```

<!-- block-equivalents: book-types-validate-variants -->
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

# validate_variants.py
# Read a VCF file, parse variants into typed records, validate, classify.

def read_vcf(path):
    variants = []
    for line in open(path):
        if line.startswith("#"):
            continue
        chrom, pos, vid, ref, alt, qual, filt, info, fmt, sample = line.rstrip("\n").split("\t")[:10]
        info = dict(kv.split("=", 1) for kv in info.split(";") if "=" in kv)
        # The first sample's GT, as BioLang's v.gt
        gt = dict(zip(fmt.split(":"), sample.split(":"))).get("GT")
        variants.append({"chrom": chrom, "pos": int(pos), "ref": ref, "alt": alt,
                         "qual": float(qual), "filter": filt, "info": info, "gt": gt})
    return variants


# BioLang's variant_type() labels: "Snp", "Indel", "Mnp" or "Other"
def variant_type(ref, alt):
    if len(ref) == 1 and len(alt) == 1:
        return "Snp"
    if len(ref) != len(alt):
        return "Indel"
    return "Mnp"


raw_variants = read_vcf("data/variants.vcf")

# Build typed variant records with full annotation
typed_variants = [{
    "var": {"chrom": v["chrom"], "pos": v["pos"], "ref": v["ref"], "alt": v["alt"]},
    "qual": float(v["qual"] or 0),
    "depth": int(v["info"].get("DP", "0")),
    "allele_freq": float(v["info"].get("AF", "0.0")),
    "genotype": v["gt"] or "./.",
    "filter_status": v["filter"],
} for v in raw_variants]


# Validate variant quality
def validate(v):
    issues = []
    if v["qual"] < 30.0:
        issues.append("low_qual")
    if v["depth"] < 10:
        issues.append("low_depth")
    if v["allele_freq"] < 0.05:
        issues.append("low_af")
    if v["genotype"] == "./.":
        issues.append("missing_gt")
    return {**v, "issues": issues, "is_valid": len(issues) == 0}


validated = [validate(v) for v in typed_variants]


# Classify variants
def classify(v):
    vtype = variant_type(v["var"]["ref"], v["var"]["alt"])
    size = 1 if vtype == "Snp" else abs(len(v["var"]["alt"]) - len(v["var"]["ref"]))
    return {**v, "variant_type": vtype, "size": size}


classified = [classify(v) for v in validated]

# Report summary
total = len(classified)
valid = sum(1 for v in classified if v["is_valid"])
by_type = {}
for v in classified:
    by_type.setdefault(v["variant_type"], []).append(v)

print(f"Total variants: {total}")
print(f"Passing filters: {valid} ({valid * 100.0 / total:.1f}%)")
print(f"\nBy type:")
# BioLang lists a group_by map's keys in sorted order
for vtype in sorted(by_type):
    print(f"  {vtype}: {len(by_type[vtype])}")

# Flag high-impact variants
high_impact = sorted(
    (v for v in classified if v["is_valid"] and v["variant_type"] != "Snp" and v["size"] > 50),
    key=lambda v: -v["size"],
)

print(f"\nHigh-impact structural variants (>50bp): {len(high_impact)}")
for v in high_impact[:10]:
    print(f"  {v['var']['chrom']}:{v['var']['pos']} {v['variant_type']} size={v['size']} AF={v['allele_freq']:.3f}")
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

# validate_variants.R
# Read a VCF file, parse variants into typed records, validate, classify.

read_vcf <- function(path) {
  lines <- readLines(path)
  lines <- lines[!startsWith(lines, "#")]
  lapply(strsplit(lines, "\t"), function(f) {
    kv <- strsplit(strsplit(f[8], ";")[[1]], "=")
    info <- setNames(lapply(kv, `[`, 2), sapply(kv, `[`, 1))
    # The first sample's GT, as BioLang's v.gt
    sample <- setNames(strsplit(f[10], ":")[[1]], strsplit(f[9], ":")[[1]])
    list(chrom = f[1], pos = as.integer(f[2]), ref = f[4], alt = f[5],
         qual = as.numeric(f[6]), filter = f[7], info = info, gt = sample[["GT"]])
  })
}

# BioLang's variant_type() labels: "Snp", "Indel", "Mnp" or "Other"
variant_type <- function(ref, alt) {
  if (nchar(ref) == 1 && nchar(alt) == 1) return("Snp")
  if (nchar(ref) != nchar(alt)) return("Indel")
  "Mnp"
}

`%||%` <- function(a, b) if (is.null(a)) b else a

raw_variants <- read_vcf("data/variants.vcf")

# Build typed variant records with full annotation
typed_variants <- lapply(raw_variants, function(v) list(
  var = list(chrom = v$chrom, pos = v$pos, ref = v$ref, alt = v$alt),
  qual = as.numeric(v$qual %||% 0),
  depth = as.integer(v$info$DP %||% "0"),
  allele_freq = as.numeric(v$info$AF %||% "0.0"),
  genotype = v$gt %||% "./.",
  filter_status = v$filter
))

# Validate variant quality
validate <- function(v) {
  issues <- character(0)
  if (v$qual < 30) issues <- c(issues, "low_qual")
  if (v$depth < 10) issues <- c(issues, "low_depth")
  if (v$allele_freq < 0.05) issues <- c(issues, "low_af")
  if (v$genotype == "./.") issues <- c(issues, "missing_gt")
  c(v, list(issues = issues, is_valid = length(issues) == 0))
}

validated <- lapply(typed_variants, validate)

# Classify variants
classify <- function(v) {
  vtype <- variant_type(v$var$ref, v$var$alt)
  size <- if (vtype == "Snp") 1 else abs(nchar(v$var$alt) - nchar(v$var$ref))
  c(v, list(variant_type = vtype, size = size))
}

classified <- lapply(validated, classify)

# Report summary
total <- length(classified)
valid <- sum(sapply(classified, function(v) v$is_valid))
by_type <- split(classified, sapply(classified, function(v) v$variant_type))

print(sprintf("Total variants: %d", total))
print(sprintf("Passing filters: %d (%.1f%%)", valid, valid * 100 / total))
print("\nBy type:")
# BioLang lists a group_by map's keys in sorted order
for (vtype in sort(names(by_type))) cat(sprintf("  %s: %d\n", vtype, length(by_type[[vtype]])))

# Flag high-impact variants
high_impact <- Filter(function(v) v$is_valid && v$variant_type != "Snp" && v$size > 50, classified)
high_impact <- high_impact[order(-vapply(high_impact, function(v) v$size, numeric(1)))]

print(sprintf("\nHigh-impact structural variants (>50bp): %d", length(high_impact)))
for (v in head(high_impact, 10)) {
  cat(sprintf("  %s:%d %s size=%d AF=%.3f\n", v$var$chrom, v$var$pos, v$variant_type, v$size, v$allele_freq))
}
```

</details>
<!-- /block-equivalents -->

## Summary

BioLang's type system combines standard programming types with biological data types
and record-based data modeling. Records with spread make it natural to build layered
configurations and annotated data structures. Nil handling with `??` and `?.` keeps
pipelines resilient to the missing data that pervades genomics workflows.

The next chapter covers collections and tables -- the workhorses for processing the
large tabular datasets that dominate bioinformatics.
