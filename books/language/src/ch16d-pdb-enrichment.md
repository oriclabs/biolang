# PDB Structures & Enrichment Analysis

BioLang provides direct access to the RCSB Protein Data Bank and built-in gene set enrichment analysis.

## PDB Structures

### Fetching Entries

```biolang
# requires: internet connection
let entry = pdb_entry("4HHB")
println(entry.title)          # "THE CRYSTAL STRUCTURE OF HUMAN DEOXYHAEMOGLOBIN AT 1.74 ANGSTROMS RESOLUTION"
println(entry.method)         # "X-RAY DIFFRACTION"
println(entry.resolution)     # 1.74
println(entry.organism)       # "Homo sapiens"
println(entry.release_date)   # "1984-07-17T00:00:00.000+00:00"
```

### Searching

```biolang
# requires: internet connection
let ids = pdb_search("insulin receptor")
println("Found " + str(len(ids)) + " structures")
ids |> take(5) |> each(|id| println(id))
```

### Chains and Entities

```biolang
# requires: internet connection
# Get all polymer entities (chains) in a structure
let chains = pdb_chains("4HHB")
chains |> each(|c|
    println(c.description + " (" + c.entity_type + "): " + str(len(c.sequence)) + " residues")
)

# Get a specific entity
let entity = pdb_entity("4HHB", 1)
println(entity.description)
println(entity.sequence)

# Get sequence as Protein value
let seq = pdb_sequence("4HHB", 1)
println(len(seq))             # sequence length
```

### Real-World Example: Compare Hemoglobin Chains

```biolang
# requires: internet connection
let alpha = pdb_entity("4HHB", 1)
let beta = pdb_entity("4HHB", 2)
println("Alpha chain: " + str(len(alpha.sequence)) + " residues")
println("Beta chain: " + str(len(beta.sequence)) + " residues")
println("Alpha type: " + alpha.entity_type)
```

## PubMed Integration

Search PubMed and retrieve abstracts:

```biolang
# requires: internet connection
# requires: NCBI_API_KEY (optional, increases rate limit)
# Search for recent CRISPR papers
let results = pubmed_search("CRISPR Cas9 therapy", 5)
println("Total results: " + str(results.count))

# Fetch abstract for a specific paper
let abstract = pubmed_abstract(results.ids[0])
println(abstract)
```

### Literature Review Pipeline

```biolang
# requires: internet connection
# requires: NCBI_API_KEY (optional, increases rate limit)
# Search for papers about a gene of interest
let gene = "BRCA1"
let results = pubmed_search(gene + " cancer therapy 2024", 20)

println("Found " + str(results.count) + " papers for " + gene)
results.ids
  |> take(5)
  |> each(|pmid|
    let text = pubmed_abstract(pmid)
    println("PMID " + pmid + ":")
    println(text)
    println("---")
  )
```

## Enrichment Analysis

### Over-Representation Analysis (ORA)

Test whether your gene list is enriched for specific biological pathways:

```biolang
# Load gene sets (GMT format from MSigDB, GO, KEGG, etc.)
let gene_sets = read_gmt("h.all.v2024.1.Hs.symbols.gmt")

# Your differentially expressed genes
let de_genes = ["BRCA1", "TP53", "CDK2", "CCND1", "RB1", "E2F1", "PCNA", "MCM2"]

# Run ORA with background size (total genes measured)
let results = enrich(de_genes, gene_sets, 20000)

# Filter significant results
results
  |> filter(|r| r.fdr < 0.05)
  |> each(|r| println(r.term + ": p=" + str(r.p_value) + " FDR=" + str(r.fdr)))
```

The `enrich()` function uses the hypergeometric test with Benjamini-Hochberg FDR correction.

Output columns: `term`, `overlap`, `p_value`, `fdr`, `genes`

### Gene Set Enrichment Analysis (GSEA)

For ranked gene lists (e.g., by fold change or t-statistic):

```biolang
# Prepare ranked table with gene and score columns
let ranked = read_tsv("de_results.tsv")
  |> select("gene", "log2fc")
  |> rename("log2fc", "score")
  |> sort_by(|r| -r.score)

# Load gene sets
let gene_sets = read_gmt("c2.cp.kegg.v2024.1.Hs.symbols.gmt")

# Run GSEA (1000 permutations)
let results = gsea(ranked, gene_sets)

# Top enriched pathways
results
  |> filter(|r| r.fdr < 0.25)
  |> each(|r| println(r.term + ": NES=" + str(r.nes) + " FDR=" + str(r.fdr)))
```

Output columns: `term`, `es` (enrichment score), `nes` (normalized ES), `p_value`, `fdr`, `leading_edge`

`gsea` counts among 1000 random sets, so no p-value is below 0.001 and the
strongest pathways all look alike. `gsea_multilevel` estimates small p-values
with the adaptive multilevel split of fgsea:

```biolang
let out = gsea_multilevel(ranked, gene_sets, {min_size: 15, max_size: 500})
println(out.method)
println(out.left_out |> head(5))       # sets too small or too large, and why
println(out.notes)                     # ties, missing scores, limits reached

gsea_plot(ranked, gene_sets.KEGG_CELL_CYCLE, {title: "Cell cycle"})
```

The columns of `out.results` are those of `gsea` with `size` and `log2_error`,
the standard error of the base-2 logarithm of the p-value: 0.5 means the
p-value is likely within a factor of 1.4 of the exact one. `{sample_size: 1001}` makes
it about three times smaller. A p-value says how often a random set of the
same size scores as much, among those that score on the same side.

Genes with equal scores have no order. `gsea_multilevel` takes them as one step
of the walk, so the results do not depend on how the table was sorted;
`{ties: "in_order"}` keeps the order of the table, as fgsea does. The results
of `nb_test` go in directly with `{score_col: "stat"}`.

### GMT File Format

The GMT (Gene Matrix Transposed) format is tab-delimited:

```
PATHWAY_NAME\tDescription\tGENE1\tGENE2\tGENE3\t...
```

Standard sources:
- **MSigDB** (Broad Institute) — Hallmark, KEGG, Reactome, GO sets
- **Enrichr** — curated gene set libraries
- **WikiPathways** — community-curated pathways

### Real-World Example: RNA-seq Enrichment Pipeline

```biolang
# 1. Read differential expression results
let de = read_tsv("deseq2_results.tsv")

# 2. Get significant genes
let sig_genes = de
  |> filter(|r| r.padj < 0.05 and abs(r.log2FoldChange) > 1)
  |> map(|r| r.gene)
  |> collect()

println("Significant DE genes: " + str(len(sig_genes)))

# 3. Load pathway gene sets
let hallmark = read_gmt("h.all.v2024.1.Hs.symbols.gmt")
let kegg = read_gmt("c2.cp.kegg.v2024.1.Hs.symbols.gmt")

# 4. Run ORA on both
let h_results = enrich(sig_genes, hallmark, 20000)
let k_results = enrich(sig_genes, kegg, 20000)

# 5. Report significant pathways
println("\n=== Hallmark Pathways ===")
h_results |> filter(|r| r.fdr < 0.05) |> each(|r|
    println(r.term + " (overlap=" + str(r.overlap) + ", FDR=" + str(r.fdr) + ")")
)

println("\n=== KEGG Pathways ===")
k_results |> filter(|r| r.fdr < 0.05) |> each(|r|
    println(r.term + " (overlap=" + str(r.overlap) + ", FDR=" + str(r.fdr) + ")")
)
```

## Builtin Reference

### PDB

| Function | Args | Returns | Description |
|---|---|---|---|
| `pdb_entry(id)` | Str | Record | Fetch PDB entry metadata |
| `pdb_search(query)` | Str | List[Str] | Full-text search, returns up to 25 PDB IDs |
| `pdb_entity(id, entity_id)` | Str, Int | Record | Get specific polymer entity |
| `pdb_sequence(id, entity_id)` | Str, Int | Protein | Get entity sequence as Protein value |
| `pdb_chains(id)` | Str | List[Record] | Get all polymer entities for a structure |

### PubMed

| Function | Args | Returns | Description |
|---|---|---|---|
| `pubmed_search(query, [max])` | Str, [Int] | Record{count, ids} | Search PubMed articles |
| `pubmed_abstract(pmid)` | Str | Str | Fetch abstract text |

### Enrichment

| Function | Args | Returns | Description |
|---|---|---|---|
| `read_gmt(path)` | Str | Map{name -> List[Str]} | Parse GMT gene set file |
| `enrich(genes, sets, bg)` | List, Map, Int | Table | ORA with hypergeometric test + BH FDR |
| `ora(genes, sets, bg)` | List, Map, Int | Table | Alias for `enrich()` |
| `gsea(ranked, sets, seed?)` | Table, Map, Int | Table | GSEA with permutation test + BH FDR; fixed default seed, pass `seed:` to vary |
| `gsea_multilevel(ranked, sets, options?)` | Table, Map, Record | Record | GSEA with accurate small p-values, set size limits and tie handling |
| `running_enrichment(ranked, genes, options?)` | Table, List, Record | Record | Running sum of one set as numbers |
| `gsea_plot(ranked, genes, options?)` | Table, List, Record | Str (SVG) | Figure of the running sum |
| `parse_gmt(text)` | Str | Map{name -> List[Str]} | `read_gmt` for text |
