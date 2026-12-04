# A tour of the language

Short examples of what BioLang code looks like. The complete guide is the [language reference](https://biolang.dev/books/language/html/), and every example on [biolang.dev](https://biolang.dev) can be run in the browser.

## Hello FASTQ

```
# hello.bl
let reads = read_fastq("sample.fq.gz") |> collect()
let total = len(reads)
let passing = reads |> filter(|r| mean_phred(r.quality) >= 30) |> len()
println("Total: " + str(total) + ", Passing Q30: " + str(passing))
```

```bash
bl run hello.bl
```

## Pipeline example

```
# Variant QC pipeline — sequential pipe-first style
let variants = read_vcf("calls.vcf") |> collect()
let filtered = variants |> filter_by("quality", ">=", 30)
let classified = filtered |> classify_variants()
let by_chrom = classified |> group_by("chrom")
let chrom_names = keys(by_chrom)

println(f"Total: {len(variants)}, Filtered: {len(filtered)}")
chrom_names |> each(|c| {
    let vs = by_chrom[c]
    let snps = vs |> filter_by("variant_type", "==", "SNP") |> len()
    println(f"  {c}: {len(vs)} variants ({snps} SNPs)")
})
```


## Bio literals

```
let seq = dna"ATCGATCG"
let rna_seq = rna"AUGCAUGC"
let protein = protein"MVLSPADKTNVKAAWGKVGAHAGEYGAEALERMFLSFPTTKTYFPHFDLSH"

gc_content(seq)        # 0.5
reverse_complement(seq) # DNA(CGATCGAT)
translate(rna_seq)     # Protein(MH)
```

## Tables

```
let samples = read_tsv("samples.tsv")
samples
  |> filter(|r| r.depth > 30)
  |> mutate("pass_rate", |r| r.passing / r.total * 100)
  |> group_by("cohort")
  |> summarize(|key, rows| { mean_depth: mean(col(rows, "depth")) })
  |> arrange("-mean_depth")
  |> println()
```

## Genomic intervals

```
let exons = read_bed("exons.bed")
let peaks = read_bed("peaks.bed")
let overlaps = interval_intersect(exons, peaks)
println("Peaks overlapping exons: " + str(len(overlaps)))
```

## API queries

```
# ncbi_gene returns a Record only when the search matches exactly one gene.
# A bare symbol matches it across organisms, so it returns the list of ids;
# pass a limit to get the summary Record, and prefer a qualified query when
# you mean one particular gene.
let ids = ncbi_gene("BRCA1")
println(len(ids))

let gene = ncbi_gene("BRCA1[sym] AND human[orgn]", 1)
println(gene.symbol + ": " + gene.description)

# ensembl_vep queries Ensembl's HGVS endpoint, so it takes HGVS notation
# rather than a colon-delimited position.
let variants = ensembl_vep("ENST00000269305.9:c.215C>G")
println(len(variants))
```

## Knowledge graphs

```
# Build a protein interaction network
let g = graph()
let g = add_edge(g, "BRCA1", "TP53", {score: 0.99})
let g = add_edge(g, "TP53", "MDM2", {score: 0.97})
let g = add_edge(g, "BRCA1", "BARD1", {score: 0.95})

neighbors(g, "BRCA1")       # ["BARD1", "TP53"]
shortest_path(g, "MDM2", "BARD1")  # ["MDM2", "TP53", "BRCA1", "BARD1"]
degree(g, "BRCA1")          # 2
```

## Enrichment analysis

```
let gene_sets = read_gmt("hallmark.gmt")
let my_genes = ["BRCA1", "TP53", "CDK2", "CCND1", "RB1"]
let results = enrich(my_genes, gene_sets, 20000)
results |> filter(|r| r.fdr < 0.05) |> println()
```

## PDB structures

```
let entry = pdb_entry("4HHB")
println(entry.title)          # "THE CRYSTAL STRUCTURE OF HUMAN DEOXYHAEMOGLOBIN"
let chains = pdb_chains("4HHB")
chains |> each(|c| println(c.description + ": " + str(len(c.sequence)) + " residues"))
```

## LLM chat

```
# Ask an LLM about your data (Anthropic, OpenAI, or Ollama)
let variants = read_vcf("filtered.vcf") |> collect()
let snps = variants |> filter(|v| is_snp(v)) |> len()

let answer = chat("I found " + str(snps) + " SNPs in my VCF. What's a typical Ti/Tv ratio for exome data?")
println(answer)

# Generate code from a description
let code = chat_code("Write a BioLang script to compute GC content per chromosome from a FASTA file")
println(code)
```

## Literate notebooks

```bash
# Run a .bln notebook (Markdown + BioLang code cells)
bl notebook analysis.bln

# Open the notebook editor with a native, contextual local kernel
bl notebook serve analysis.bln

# Export to HTML report
bl notebook analysis.bln --export html

# Export editable cells backed by BioLang WebAssembly
bl notebook analysis.bln --export html-wasm > analysis-live.html

# Convert to/from Jupyter
bl notebook analysis.bln --to-ipynb > analysis.ipynb
bl notebook imported.ipynb --from-ipynb > imported.bln
```

The live HTML export uses dependency-free editors and one shared browser session.
It preserves SVG plots and prepares a selectable canvas fallback. Native libraries,
GPU work, unrestricted file access, and very large analyses can use
`bl notebook serve`: it exposes a loopback-only, launch-token-protected local
kernel with persistent cell context and a SOMER-compatible job API subset.
Selecting a later cell automatically runs the missing earlier cells, avoiding
undefined setup variables in tutorial notebooks.

Sample `.bln` notebook:

````markdown
# QC Report

This notebook analyzes FASTQ quality metrics.

```bl
let reads = read_fastq("sample.fq.gz") |> collect()
let total = len(reads)
let q30 = reads |> filter(|r| mean_phred(r.quality) >= 30) |> len()
println(f"Total: {total}, Q30: {q30}, Rate: {round(q30 / total * 100, 1)}%")
```

## GC Distribution

```bl {plot}
reads |> map(|r| gc_content(r.seq)) |> histogram("GC Content")
```
````

---

[Back to the README](../README.md)
