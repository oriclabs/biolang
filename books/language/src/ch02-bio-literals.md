# Chapter 2: Bio Literals

BioLang has first-class types for biological sequences. These are not strings -- they
carry domain semantics, validate their contents, and support biological operations
directly. This chapter covers DNA, RNA, Protein, and Quality literals, along with
the operations that make them powerful.

## DNA Literals

A DNA literal is created with the `dna` prefix:

```biolang
let seq = dna"ATCGATCGATCG"
```

DNA literals accept only valid IUPAC nucleotide codes: `A`, `T`, `C`, `G`, and
ambiguity codes `N`, `R`, `Y`, `S`, `W`, `K`, `M`, `B`, `D`, `H`, `V`.

```biolang
# Ambiguous positions are valid
let probe = dna"ATCNNGATCG"

# Case is normalized to uppercase
let lower = dna"atcgatcg"
println(lower)   # => dna"ATCGATCG"
```

<!-- block-equivalents: book-literals-case -->
<details>
<summary>The same in BioPython and Bioconductor, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*BioPython*

```python
from Bio.Seq import Seq

# Ambiguous positions are valid
probe = Seq("ATCNNGATCG")

# BioPython keeps the case it is given, so upper() normalizes it
lower = Seq("atcgatcg").upper()
print(lower)
```

*Bioconductor*

```r
library(Biostrings)

# Ambiguous positions are valid
probe <- DNAString("ATCNNGATCG")

# Biostrings stores DNA in upper case
lower <- DNAString("atcgatcg")
print(lower)
```

</details>
<!-- /block-equivalents -->

Invalid bases cause a compile-time error:

```text
# Conceptual or diagnostic example; not directly executable.
# This is a compile error -- U is not a DNA base
let bad = dna"AUCG"
# Error: invalid character 'U' at position 2 in DNA literal
```

## RNA Literals

RNA uses the `rna` prefix and contains `A`, `U`, `C`, `G`:

```biolang
let mrna = rna"AUGCUUAAGGCUAG"
```

## Protein Literals

Protein sequences use standard single-letter amino acid codes:

```biolang
let p53_fragment = protein"MEEPQSDPSVEPPLSQETFSDLWKLLPENNVLSPLPS"
```

Protein literals validate against the 20 standard amino acids plus `X` (unknown),
`*` (stop), `U` (selenocysteine), and `O` (pyrrolysine):

```biolang
let with_stop = protein"MVLSPADKTNVK*"
```

## Quality Score Literals

Phred+33 quality scores are first-class values:

```biolang
let quals = qual"IIIIIHHHGGFFEEDCBA"
```

Each character maps to a Phred quality score. You can work with them numerically:

```biolang
let q = qual"IIIIIHHHGG"
println(mean_phred(q)) # => 39.3
println(min_phred(q))  # => 38  (G = 38)
println(max_phred(q))  # => 40  (I = 40)

# Filter reads by mean quality
let reads = read_fastq("examples/sample-data/reads.fq")
let hq_reads = reads |> filter(|r| mean_phred(r.quality) >= 30)
```

## Sequence Operations

### Complement and Reverse Complement

```biolang
let forward = dna"ATCGATCG"

let comp = forward |> complement()
println(comp)   # => dna"TAGCTAGC"

let rc = forward |> reverse_complement()
println(rc)     # => dna"CGATCGAT"
```

<!-- block-equivalents: book-literals-complement -->
<details>
<summary>The same in BioPython and Bioconductor, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*BioPython*

```python
from Bio.Seq import Seq

forward = Seq("ATCGATCG")

comp = forward.complement()
print(comp)

rc = forward.reverse_complement()
print(rc)
```

*Bioconductor*

```r
library(Biostrings)

forward <- DNAString("ATCGATCG")

comp <- complement(forward)
print(comp)

rc <- reverseComplement(forward)
print(rc)
```

</details>
<!-- /block-equivalents -->

Reverse complement is the workhorse of strand-aware bioinformatics:

```biolang
# Check if a primer binds to either strand
let template = dna"ATCGATCGAATTCGCTAGC"
let primer = dna"GCTAGC"

let fwd_match = template |> find_motif(primer)
let rev_match = template |> find_motif(primer |> reverse_complement())

println(f"Forward hits: {len(fwd_match)}, Reverse hits: {len(rev_match)}")
```

<!-- block-equivalents: book-literals-primer-strands -->
<details>
<summary>The same in BioPython and Bioconductor, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*BioPython*

```python
from Bio.Seq import Seq
from Bio.SeqUtils import nt_search

# Check if a primer binds to either strand
template = Seq("ATCGATCGAATTCGCTAGC")
primer = Seq("GCTAGC")

# nt_search returns the pattern followed by each start position
fwd_match = nt_search(str(template), str(primer))[1:]
rev_match = nt_search(str(template), str(primer.reverse_complement()))[1:]

print(f"Forward hits: {len(fwd_match)}, Reverse hits: {len(rev_match)}")
```

*Bioconductor*

```r
library(Biostrings)

# Check if a primer binds to either strand
template <- DNAString("ATCGATCGAATTCGCTAGC")
primer <- DNAString("GCTAGC")

fwd_match <- matchPattern(primer, template)
rev_match <- matchPattern(reverseComplement(primer), template)

print(sprintf("Forward hits: %d, Reverse hits: %d", length(fwd_match), length(rev_match)))
```

</details>
<!-- /block-equivalents -->

### Transcription and Translation

```biolang
let gene = dna"ATGAAAGCTTTTCGATAG"

# Transcribe DNA to RNA (T -> U)
let mrna = gene |> transcribe()
println(mrna)   # => rna"AUGAAAGCUUUUCGAUAG"

# Translate RNA (or DNA) to protein; translation ends at the stop codon
let protein_seq = gene |> translate()
println(protein_seq)   # => protein"MKAFR"

let mito_protein = gene |> translate()
println(mito_protein)  # standard genetic code (table 1)
```

<!-- block-equivalents: book-literals-transcribe-translate -->
<details>
<summary>The same in BioPython and Bioconductor, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*BioPython*

```python
from Bio.Seq import Seq

gene = Seq("ATGAAAGCTTTTCGATAG")

# Transcribe DNA to RNA (T -> U)
mrna = gene.transcribe()
print(mrna)

# Translate to protein; BioLang stops at the stop codon, as to_stop=True does
protein_seq = gene.translate(to_stop=True)
print(protein_seq)

mito_protein = gene.translate(table=1, to_stop=True)
print(mito_protein)
```

*Bioconductor*

```r
library(Biostrings)

gene <- DNAString("ATGAAAGCTTTTCGATAG")

# Transcribe DNA to RNA (T -> U)
mrna <- RNAString(gene)
print(mrna)

# Translate to protein; BioLang stops at the stop codon, so drop "*" and after
protein_seq <- sub("[*].*$", "", as.character(translate(gene)))
print(protein_seq)

mito_protein <- sub("[*].*$", "", as.character(translate(gene, genetic.code = getGeneticCode("1"))))
print(mito_protein)
```

</details>
<!-- /block-equivalents -->

### GC Content

```biolang
let contig = dna"ATCGATCGGGCCCATATATGCGCGC"

let gc = contig |> gc_content()
println(f"GC: {gc:.2%}")   # => GC: 60.00%

# Sliding window GC content for detecting isochores
let gc_windows = contig |> window(10) |> map(|w| gc_content(w))
println(gc_windows)
```

<!-- block-equivalents: book-literals-gc-windows -->
<details>
<summary>The same in BioPython and Bioconductor, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*BioPython*

```python
from Bio.Seq import Seq
from Bio.SeqUtils import gc_fraction

contig = Seq("ATCGATCGGGCCCATATATGCGCGC")

gc = gc_fraction(contig)
print(f"GC: {gc:.2%}")

# Sliding window GC content: every window of 10 bases, one base apart
gc_windows = [gc_fraction(contig[i:i + 10]) for i in range(len(contig) - 10 + 1)]
print(gc_windows)
```

*Bioconductor*

```r
library(Biostrings)

contig <- DNAString("ATCGATCGGGCCCATATATGCGCGC")

gc <- as.numeric(letterFrequency(contig, "GC", as.prob = TRUE))
print(sprintf("GC: %.2f%%", gc * 100))

# Sliding window GC content: every window of 10 bases, one base apart
windows <- Views(contig, start = 1:(length(contig) - 10 + 1), width = 10)
gc_windows <- as.numeric(letterFrequency(windows, "GC", as.prob = TRUE))
print(gc_windows)
```

</details>
<!-- /block-equivalents -->

### Subsequences with `slice` and `len`

```biolang
let genome_fragment = dna"ATCGATCGATCGATCGATCG"

println(seq_len(genome_fragment))           # => 20
println(genome_fragment |> slice(0, 6)) # => dna"ATCGAT"

# Extract a coding region by coordinates
let cds_start = 3
let cds_end = 15
let cds = genome_fragment |> slice(cds_start, cds_end)
```

<!-- block-equivalents: book-literals-slice -->
<details>
<summary>The same in BioPython and Bioconductor, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*BioPython*

```python
from Bio.Seq import Seq

genome_fragment = Seq("ATCGATCGATCGATCGATCG")

print(len(genome_fragment))
print(genome_fragment[0:6])

# Extract a coding region by coordinates (0-based, end excluded, like BioLang)
cds_start = 3
cds_end = 15
cds = genome_fragment[cds_start:cds_end]
```

*Bioconductor*

```r
library(Biostrings)

genome_fragment <- DNAString("ATCGATCGATCGATCGATCG")

print(length(genome_fragment))
# Biostrings counts from 1 and includes the end: BioLang's slice(0, 6)
print(subseq(genome_fragment, start = 1, end = 6))

# Extract a coding region by coordinates: BioLang's 3..15 is 4..15 here
cds_start <- 3
cds_end <- 15
cds <- subseq(genome_fragment, start = cds_start + 1, end = cds_end)
```

</details>
<!-- /block-equivalents -->

### Motif Searching

`find_motif` returns a list of match positions:

```biolang
let seq = dna"ATCGAATTCGATCGAATTCG"

# Find EcoRI recognition site
let ecori_sites = seq |> find_motif(dna"GAATTC")
println(ecori_sites)   # => [3, 13]

# Regex search on sequences (returns the matched text)
let matches = seq |> regex_find("GA[AT]TTC")
matches |> each(|m| println(f"Match: {m}"))
```

<!-- block-equivalents: book-literals-motifs -->
<details>
<summary>The same in BioPython and Bioconductor, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*BioPython*

```python
import re
from Bio.Seq import Seq
from Bio.SeqUtils import nt_search

seq = Seq("ATCGAATTCGATCGAATTCG")

# Find EcoRI recognition site; nt_search gives the pattern, then 0-based starts
ecori_sites = nt_search(str(seq), "GAATTC")[1:]
print(ecori_sites)

# Regex search on sequences (returns the matched text)
matches = re.findall("GA[AT]TTC", str(seq))
for m in matches:
    print(f"Match: {m}")
```

*Bioconductor*

```r
library(Biostrings)

seq <- DNAString("ATCGAATTCGATCGAATTCG")

# Find EcoRI recognition site; Biostrings counts from 1, BioLang from 0
ecori_sites <- start(matchPattern("GAATTC", seq)) - 1
print(ecori_sites)

# Regex search on sequences (returns the matched text)
text <- as.character(seq)
matches <- regmatches(text, gregexpr("GA[AT]TTC", text))[[1]]
for (m in matches) cat("Match:", m, "\n")
```

</details>
<!-- /block-equivalents -->

## Example: Find All ORFs in a DNA Sequence

An open reading frame (ORF) starts with ATG and ends at the first in-frame stop codon
(TAA, TAG, TGA). This script finds all ORFs in all six reading frames.

```biolang
# orf_finder.bl
# Find all open reading frames in a FASTA sequence.

let find_orfs = |seq, min_length| {
  let orfs = []
  let codons = seq |> chunk(3)
  let in_orf = false
  let orf_start = 0

  for i in range(0, len(codons)) {
    let codon = codons[i]
    if !in_orf && codon == dna"ATG" then {
      in_orf = true
      orf_start = i * 3
    }
    if in_orf && (codon == dna"TAA" || codon == dna"TAG" || codon == dna"TGA") then {
      let orf_end = (i + 1) * 3
      let orf_len = orf_end - orf_start
      if orf_len >= min_length then {
        orfs = orfs ++ [{start: orf_start, end: orf_end, length: orf_len, seq: seq |> slice(orf_start, orf_end)}]
      }
      in_orf = false
    }
  }
  orfs
}

let sequences = read_fasta("examples/sample-data/contigs.fa")

# Search all 6 reading frames
let all_orfs = sequences |> flat_map(|entry| {
  let fwd = entry.seq
  let rev = entry.seq |> reverse_complement()

  0..3 |> flat_map(|frame| {
    let fwd_orfs = fwd |> slice(frame, seq_len(fwd)) |> find_orfs(300)
      |> map(|orf| {
        ...orf,
        seq_id: entry.id,
        strand: "+",
        frame: frame,
        start: orf.start + frame
      })
    let rev_orfs = rev |> slice(frame, seq_len(rev)) |> find_orfs(300)
      |> map(|orf| {
        ...orf,
        seq_id: entry.id,
        strand: "-",
        frame: frame
      })
    fwd_orfs ++ rev_orfs
  })
})

println(f"Found {len(all_orfs)} ORFs (>= 300 bp)")
all_orfs
  |> sort_by(|orf| -orf.length)
  |> take(20)
  |> each(|orf| println(f"  {orf.seq_id} {orf.strand}:{orf.start}-{orf.end} ({orf.length} bp)"))
```

## Example: Codon Usage Table

Given a coding sequence, calculate the frequency of each codon and display
the codon usage bias.

```biolang
# codon_usage.bl
# Build a codon usage table from a coding sequence.

let cds_records = read_fasta("examples/sample-data/contigs.fa")

# Aggregate codons across all coding sequences
let codon_list = cds_records
  |> flat_map(|rec| rec.seq |> chunk(3))
  |> filter(|codon| seq_len(codon) == 3)
  |> map(|codon| {codon: str(codon)})

let codon_counts = table(codon_list)
  |> group_by("codon")
  |> summarize(|key, group| {codon: key, count: len(group)})

let total = codon_counts |> map(|c| c.count) |> sum()

let usage_table = codon_counts
  |> map(|c| {
    ...c,
    amino_acid: dna(c.codon) |> translate() |> str(),
    frequency: float(c.count) / total,
    per_thousand: float(c.count) / total * 1000.0
  })
  |> sort_by(|c| c.amino_acid)

println(f"Codon usage from {len(cds_records)} sequences ({total} codons)\n")
println("Codon  AA  Count     Freq   /1000")
println("-----  --  --------  -----  -----")
usage_table |> each(|row|
  println(f"{row.codon}    {row.amino_acid}   {row.count:>8}  {row.frequency:.4f}  {row.per_thousand:.1f}")
)

# Identify rare codons (< 10 per thousand)
let rare = usage_table |> filter(|c| c.per_thousand < 10.0)
println(f"\nRare codons ({len(rare)}):")
rare |> each(|c| println(f"  {c.codon} ({c.amino_acid}): {c.per_thousand:.1f}/1000"))
```

## Example: Restriction Enzyme Site Finder

Find all restriction enzyme recognition sites in a sequence and predict
fragment sizes for a virtual digest.

```biolang
# digest.bl
# Virtual restriction digest of a DNA sequence.

# Common restriction enzymes: name -> recognition site
let enzymes = [
  {name: "EcoRI",   site: dna"GAATTC",  cut_offset: 1},
  {name: "BamHI",   site: dna"GGATCC",  cut_offset: 1},
  {name: "HindIII", site: dna"AAGCTT",  cut_offset: 1},
  {name: "NotI",    site: dna"GCGGCCGC", cut_offset: 2},
  {name: "XhoI",    site: dna"CTCGAG",  cut_offset: 1},
  {name: "SalI",    site: dna"GTCGAC",  cut_offset: 1},
  {name: "NcoI",    site: dna"CCATGG",  cut_offset: 1},
  {name: "PstI",    site: dna"CTGCAG",  cut_offset: 5}
]

let entry = read_fasta("examples/sample-data/contigs.fa") |> first()
let seq = entry.seq
println(f"Sequence length: {seq_len(seq)} bp\n")

# Find all cut sites for each enzyme
let results = enzymes |> map(|enzyme| {
  let sites = seq |> find_motif(enzyme.site)
  let cut_positions = sites |> map(|pos| pos + enzyme.cut_offset)
  {name: enzyme.name, site: str(enzyme.site), n_cuts: len(sites), positions: cut_positions}
})

# Report
results |> each(|r| {
  if r.n_cuts > 0 then {
    println(f"{r.name} ({r.site}): {r.n_cuts} site(s) at {r.positions}")
  } else {
    println(f"{r.name} ({r.site}): no sites")
  }
})

# Virtual double digest with EcoRI + BamHI
let ecori_result = results |> find(|r| r.name == "EcoRI")
let ecori_cuts = ecori_result.positions
let bamhi_result = results |> find(|r| r.name == "BamHI")
let bamhi_cuts = bamhi_result.positions
let all_cuts = (ecori_cuts ++ bamhi_cuts) |> sort() |> unique()

# Calculate fragment sizes (circular plasmid)
let fragments = if len(all_cuts) == 0 then [seq_len(seq)]
  else {
    let sorted_cuts = all_cuts |> sort()
    let frags = sorted_cuts
      |> window(2)
      |> map(|pair| pair[1] - pair[0])
    # Add the wrap-around fragment for circular DNA
    let wrap = seq_len(seq) - last(sorted_cuts) + first(sorted_cuts)
    frags ++ [wrap]
  }

println(f"\nEcoRI + BamHI double digest: {len(fragments)} fragments")
fragments
  |> sort() |> reverse()
  |> enumerate()
  |> each(|pair| println(f"  Fragment {pair[0] + 1}: {pair[1]} bp"))
```

## The Same in BioPython and Bioconductor

BioLang's correctness suite runs each of these in BioLang, in Python and in R, and they appear here only because the values matched on the last run; the suite also runs them through BioLang's Python and R packages. A block is labelled BioPython or Bioconductor when it uses them, and plain Python or R otherwise. The full set is on the [equivalents page](https://biolang.dev/docs/examples/equivalents.html).

<!-- verified-equivalents: gc_content_gene subseq reverse_complement transcribe translate_gene codon_count find_motif gc_skew mean_phred -->

#### `gc_content`

*BioLang*

```biolang
println(gc_content(dna"ATGGCCATTGTAATGGGCCGCTGA"))
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println(bl.gcContent(bl.dna("ATGGCCATTGTAATGGGCCGCTGA")));
```

*BioPython*

```python
from Bio.Seq import Seq
from Bio.SeqUtils import gc_fraction
print(gc_fraction(Seq("ATGGCCATTGTAATGGGCCGCTGA")))
```

*Bioconductor*

```r
library(Biostrings)
print(as.numeric(letterFrequency(DNAString("ATGGCCATTGTAATGGGCCGCTGA"), "GC", as.prob = TRUE)))
```

Returns `0.5416666666666666` in BioLang, `0.5416666666666666` in BioPython, `0.5416666666667` in Bioconductor.

#### `subseq`

*BioLang*

```biolang
println(str(subseq(dna"ATGGCCATTGTAATGGGCCGCTGA", 0, 6)))
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println(bl.str(bl.subseq(bl.dna("ATGGCCATTGTAATGGGCCGCTGA"), 0, 6)));
```

*BioPython*

```python
from Bio.Seq import Seq
print(str(Seq("ATGGCCATTGTAATGGGCCGCTGA")[0:6]))
```

*Bioconductor*

```r
library(Biostrings)
print(as.character(subseq(DNAString("ATGGCCATTGTAATGGGCCGCTGA"), start = 1, end = 6)))
```

Returns `"ATGGCC"` in BioLang, `"ATGGCC"` in BioPython, `"ATGGCC"` in Bioconductor.

#### `reverse_complement`

*BioLang*

```biolang
println(str(reverse_complement(dna"ATGGCCATTGTAATGGGCCGCTGA")))
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println(bl.str(bl.reverseComplement(bl.dna("ATGGCCATTGTAATGGGCCGCTGA"))));
```

*BioPython*

```python
from Bio.Seq import Seq
print(str(Seq("ATGGCCATTGTAATGGGCCGCTGA").reverse_complement()))
```

*Bioconductor*

```r
library(Biostrings)
print(as.character(reverseComplement(DNAString("ATGGCCATTGTAATGGGCCGCTGA"))))
```

Returns `"TCAGCGGCCCATTACAATGGCCAT"` in BioLang, `"TCAGCGGCCCATTACAATGGCCAT"` in BioPython, `"TCAGCGGCCCATTACAATGGCCAT"` in Bioconductor.

#### `transcribe`

*BioLang*

```biolang
println(str(transcribe(dna"ATGGCCATTGTAATGGGCCGCTGA")))
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println(bl.str(bl.transcribe(bl.dna("ATGGCCATTGTAATGGGCCGCTGA"))));
```

*BioPython*

```python
from Bio.Seq import Seq
print(str(Seq("ATGGCCATTGTAATGGGCCGCTGA").transcribe()))
```

*Bioconductor*

```r
library(Biostrings)
print(as.character(RNAString(DNAString("ATGGCCATTGTAATGGGCCGCTGA"))))
```

Returns `"AUGGCCAUUGUAAUGGGCCGCUGA"` in BioLang, `"AUGGCCAUUGUAAUGGGCCGCUGA"` in BioPython, `"AUGGCCAUUGUAAUGGGCCGCUGA"` in Bioconductor.

#### `translate`

*BioLang*

```biolang
println(str(translate(dna"ATGGCCATTGTAATGGGCCGCTGA")))
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println(bl.str(bl.translate(bl.dna("ATGGCCATTGTAATGGGCCGCTGA"))));
```

*BioPython*

```python
from Bio.Seq import Seq
print(str(Seq("ATGGCCATTGTAATGGGCCGCTGA").translate(to_stop=True)))
```

*Bioconductor*

```r
library(Biostrings)
print(sub("[*].*$", "", as.character(translate(DNAString("ATGGCCATTGTAATGGGCCGCTGA")))))
```

Returns `"MAIVMGR"` in BioLang, `"MAIVMGR"` in BioPython, `"MAIVMGR"` in Bioconductor.

#### `codon_usage`

*BioLang*

```biolang
println(codon_usage(dna"ATGGCCATTGTAATGGGCCGCTGA").ATG)
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println((bl.codonUsage(bl.dna("ATGGCCATTGTAATGGGCCGCTGA"))).ATG);
```

*Python*

```python
print(["ATGGCCATTGTAATGGGCCGCTGA"[i:i + 3] for i in range(0, 24, 3)].count("ATG"))
```

*Bioconductor*

```r
library(Biostrings)
print(as.integer(trinucleotideFrequency(DNAString("ATGGCCATTGTAATGGGCCGCTGA"), step = 3)[["ATG"]]))
```

Returns `2` in BioLang, `2` in Python, `2` in Bioconductor.

#### `find_motif`

*BioLang*

```biolang
println(find_motif(dna"ATGGCCATTGTAATGGGCCGCTGA", "ATG"))
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println(bl.findMotif(bl.dna("ATGGCCATTGTAATGGGCCGCTGA"), "ATG"));
```

*BioPython*

```python
from Bio.SeqUtils import nt_search
print(nt_search("ATGGCCATTGTAATGGGCCGCTGA", "ATG")[1:])
```

*Bioconductor*

```r
library(Biostrings)
print(start(matchPattern("ATG", DNAString("ATGGCCATTGTAATGGGCCGCTGA"))) - 1L)
```

Returns `[0,12]` in BioLang, `[0,12]` in BioPython, `[0,12]` in Bioconductor.

#### `gc_skew`

*BioLang*

```biolang
println(gc_skew(dna"ATGGCCATTGTAATGGGCCGCTGA")[0].skew)
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println((bl.indexValue(bl.gcSkew(bl.dna("ATGGCCATTGTAATGGGCCGCTGA")), 0)).skew);
```

*BioPython*

```python
from Bio.Seq import Seq
from Bio.SeqUtils import GC_skew
print(GC_skew(Seq("ATGGCCATTGTAATGGGCCGCTGA"))[0])
```

*Bioconductor*

```r
library(Biostrings)
print(with(as.list(letterFrequency(DNAString("ATGGCCATTGTAATGGGCCGCTGA"), c("G", "C"))), (G - C) / (G + C)))
```

Returns `0.23076923076923078` in BioLang, `0.23076923076923078` in BioPython, `0.2307692307692` in Bioconductor.

#### `mean_phred`

*BioLang*

```biolang
println(mean_phred("IIIII#####"))
```

*JavaScript*

```javascript
import { BioLang } from "biolang";
const bl = await BioLang.create();

bl.println(bl.meanPhred("IIIII#####"));
```

*BioPython*

```python
import io
import statistics
from Bio import SeqIO
print(statistics.mean(SeqIO.read(io.StringIO("@r\nACGTACGTAC\n+\nIIIII#####\n"), "fastq").letter_annotations["phred_quality"]))
```

*Bioconductor*

```r
library(Biostrings)
print(mean(as.integer(PhredQuality("IIIII#####"))))
```

Returns `21` in BioLang, `21` in BioPython, `21` in Bioconductor.

<!-- /verified-equivalents -->

## Summary

Bio literals are the foundation of BioLang. They carry biological meaning, enforce
validity at parse time, and chain naturally with biological operations through pipes.
Instead of calling string manipulation functions on raw text, you work directly with
typed sequences that know about complements, codons, reading frames, and motifs.

In the next chapter, we will cover the full type system -- variables, records, type
coercion, and nil handling -- which builds on these bio types to represent complex
biological data structures.
