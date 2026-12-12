# The most-used builtins, by task

About 120 of BioLang's 1,265 builtins, grouped by what they do. Signatures are as
`bl metadata` gives them, checked against `bl` 1.9.0. A signature marked † has no detailed
metadata (`bl metadata` shows `name(arg1, arg2?)`), so the form shown is the one tested
here. For anything not listed, look it up: `builtin_help` / `list_builtins` over MCP,
`?name` in the REPL, or `bl metadata`.

Every block below runs with `bl`; the data files are in the BioLang repository under
`examples/sample-data/`.

## Sequences

| Builtin | What it does |
|---|---|
| `dna"ACGT"`, `rna"ACGU"`, `protein"MKT"`, `qual"II#"` | Literals, checked before the script runs. |
| `dna(str)`, `rna(str)` †, `protein(str)` † | A sequence from a string built at run time; invalid letters are an error. |
| `len(collection) → Int` | Bases or residues in a sequence, items in a list, rows in a table, bytes in a Str. |
| `seq_len(seq) → Int` | Length of a DNA, RNA or protein sequence. |
| `gc_content(seq, {ambiguous}?) → Float` | Fraction of known bases that are G or C, 0.0 to 1.0; N is left out. |
| `tm(seq, {method, ...}?) → Float` | Melting temperature. `{method: "nn"}` is the nearest-neighbour model, with `na`, `mg`, `dntps` (mM), `conc` (nM), `table`, `salt_correction`, `complement`. |
| `protein_properties(seq, {ph, flexibility}?) → Record` | As ProtParam: `molecular_weight`, `isoelectric_point`, `charge`, `gravy`, `instability_index`, `extinction_reduced`, `helix`, ... |
| `reverse_complement(seq) → DNA/RNA` | The opposite strand, read 5' to 3'. |
| `complement(seq)` † | The complement, not reversed. |
| `transcribe(dna) → RNA` | T becomes U. |
| `translate(rna\|dna) → Protein` | Three bases per amino acid, stopping at the first stop codon. |
| `base_counts(seq)` † | A record of counts per base, plus `GC` and `total`. |
| `subseq(seq, start, end)` † | Bases from `start` to before `end`, counted from 0. |
| `find_motif(seq, pattern) → List[Int]` | Every 0-based position where the pattern occurs. |
| `find_orfs(seq, min_len?)` † | Open reading frames as records: `start`, `end`, `frame`, `length`, `protein`. |
| `codon_usage(seq)` † | A record of codon counts. |
| `kmers(seq, k)` † | Every k-mer in order, as a list of Str. |
| `kmer_count(seq, k, top_n?) → Table\|Stream{kmer, count}` | Canonical k-mer counts (a k-mer and its reverse complement together). |
| `hamming_distance(s1, s2) → Int`, `edit_distance(s1, s2) → Int` | Mismatches at equal length; Levenshtein distance. |
| `mean_phred(quality) → Float` | Mean Phred score of a quality string (Phred+33). |

```biolang
let s = dna"ATGAAACCCGGGTTTAAATAG"
println(seq_len(s), round(gc_content(s), 3))  # 21 0.381
println(complement(dna"ATGC"), reverse_complement(dna"ATGC"))  # TACG GCAT
println(base_counts(dna"AACGTN"))             # {A: 2, C: 1, G: 1, GC: 0.4, N: 1, T: 1, total: 6}
println(subseq(dna"ATGCATGC", 2, 5), find_motif(dna"ATGCATGC", "TGC"))  # GCA [1, 5]
println(find_orfs(s, 3)[0].protein)           # MKPGFK
println(codon_usage(dna"ATGAAAAAGTAA"))       # {AAA: 1, AAG: 1, ATG: 1, TAA: 1}
println(hamming_distance("ACGT", "ACCT"), edit_distance("ACGT", "AGT"))  # 1 1
println(rna("AUGC"), protein("MKT"), seq_len(protein"MKT"))  # AUGC MKT 3
```

## Reading files

`read_*` loads the whole file and gives a reusable value; the short names give a one-shot
Stream that reads one record at a time. `.gz` files are recognised by their extension.

| Builtin | What it does |
|---|---|
| `read_fasta(path) → Table` | Columns `id`, `description`, `seq` (DNA), `length`. |
| `read_fastq(path) → Table` | Columns `id`, `description`, `seq`, `length`, `quality`. |
| `read_vcf(path) → List[Variant]` | Variants with `chrom`, `pos` (1-based), `id`, `ref`, `alt`, `qual`, `filter`, `info` (a record), and `is_snp`, `is_indel`, `is_transition`, `is_transversion`, `is_multiallelic`, `alt_alleles`, `is_het`, `is_hom_ref`, `is_hom_alt`. |
| `read_bed(path) → Table` | `chrom`, `start` (0-based), `end`, then `name`, `score`, `strand` when present. |
| `read_genbank(path) → List[Record]` | GenBank or EMBL: `id`, `seq`, `organism`, ..., and `features` with `type`, `location`, `start`/`end` (1-based inclusive) and `qualifiers` (a list per name). `feature_seq(rec, f)`, `feature_translate(rec, f)`; `write_genbank(records, path)`. |
| `read_blast(path, {columns, no_hits}?) → Table` | BLAST `-outfmt 6`, `7` or XML: `qseqid`, `sseqid`, `pident`, `length`, ..., `evalue`, `bitscore`, a row per HSP. |
| `read_hmmer(path) → Table` | HMMER3 `--tblout` or `--domtblout`: `target`, `query`, `evalue`, `bitscore`, ...; domain tables add `i_evalue`, `env_start`, `env_end`. |
| `read_alignment(path, {format, names, layout}?) → Record` | Clustal, Stockholm, PHYLIP or aligned FASTA, as `msa()` returns it: `names`, `sequences`, `n_seqs`, `length`. Goes to `consensus`, `distance_matrix`, `conservation_scores`, `alignment_view`. `alignments(path)` streams many; `write_alignment(aln, path)`. |
| `read_gff(path) → Table` | `seqid`, `source`, `type`, `start` (1-based), `end`, `score`, `strand`, `phase`, `attributes`. |
| `read_sam(path)` †, `read_bam(path)` † | Alignments as a table: `qname`, `flag`, `rname`, `pos`, `mapq`, `cigar`, ... |
| `read_csv(path, {sep, header, stream}?) → Table\|Stream` | Column names from the first row; `stream: true` reads row by row. |
| `read_tsv(path) → Table` | Tab-separated. |
| `read_lines(path) → List[Str]`, `read_text(path) → Str`, `read_json(path)` † | Plain files. |
| `fasta(path)` †, `fastq(path)` †, `vcf(path)` †, `bed(path)` †, `gff(path)` †, `sam(path)` †, `bam(path)` † | Streams of records with the same fields. |

```biolang
let reads = read_fastq("examples/sample-data/reads.fq")
println(nrow(reads), columns(reads))          # 8 [id, description, seq, length, quality]
let contigs = read_fasta("examples/sample-data/contigs.fa")
println(contigs |> col("id") |> take(2))      # [contig_001, contig_002]
let vs = read_vcf("examples/sample-data/calls.vcf")
println(vs[0].pos, vs[0].info.DP, vs[3].alt_alleles)  # 10177 30 [G, T]
println(read_bed("examples/sample-data/promoters.bed")[0].start)  # 10000
println(read_gff("examples/sample-data/annotations.gff")[0].start)  # 11874
println(read_sam("examples/sample-data/data.sam")[0].cigar)  # 100M
println(vcf("examples/sample-data/calls.vcf") |> filter(|v| v.filter == "PASS") |> count())  # 10
```

## Writing files

Table or records first, path second; except `write_text` and `write_lines`, which take
the path first. The folder must exist (`mkdir(path)`).

| Builtin | What it does |
|---|---|
| `write_fasta(records, path) → Int (count)` | Records or a table with `id` and `seq`. |
| `write_fastq(records, path) → Int (count)` | Records with `id`, `seq`, `quality`. |
| `write_vcf(records, path) → Int (count)` | Variants. |
| `write_bed(records\|table, path) → Int (count)` | `chrom`, `start`, `end` and the optional columns. |
| `write_gff(records, path) → Int (count)` | GFF3. |
| `write_csv(table, path, {sep, header}?)`, `write_tsv(table, path)` | Tables. |
| `write_text(path, text)`, `write_lines(path, lines)`, `write_json(value, path)` † | Plain files. |
| `temp_file() → Str (path)`, `temp_dir() → Str (path)`, `file_exists(path) → Bool`, `mkdir(path)`, `path_join(base, child) → Str` | Paths. |

```biolang
let out = temp_file()
let n = write_fasta([{id: "s1", seq: dna"ATGC"}, {id: "s2", seq: dna"GGCC"}], out)
println(n, read_fasta(out) |> col("id"))      # 2 [s1, s2]
write_text(out, "line one\nline two\n")
println(read_lines(out))                      # [line one, line two]
```

## Variants

| Builtin | What it does |
|---|---|
| `tstv_ratio(variants)` † | Transitions over transversions among the SNPs of a list of variants. |
| `is_snp(v)` †, `is_indel(v)` †, `is_transition(v)` † | Also available as fields: `v.is_snp`. |

```biolang
let vs = read_vcf("examples/sample-data/calls.vcf")
let snps = vs |> filter(|v| v.is_snp)
println(len(snps), tstv_ratio(snps))          # 9 4.0
println(is_snp(vs[0]), is_indel(vs[0]))       # false true
```

## Intervals

BED tables (`chrom`, `start`, `end`) work with the `bed_*` builtins directly.

| Builtin | What it does |
|---|---|
| `interval(chrom, start, end, strand?) → Interval` | One interval; `.chrom`, `.start`, `.end`, `.strand`, `len(iv)`. |
| `bed_intersect(a, b) → Table` | One row per overlap: a's columns plus `overlap_start`, `overlap_end`, `overlap_length`. |
| `bed_merge(a, gap?) → Table` | Merge intervals that overlap or lie within `gap` bases. |
| `bed_subtract(a, b) → Table` | Parts of a's intervals not covered by b. |
| `bed_closest(a, b) → Table` | For each interval of a, the nearest of b and the distance. |
| `interval_tree(table) → Record` | An index for repeated lookups. |
| `query_overlaps(tree, chrom, start, end) → Table` | Rows of the indexed table overlapping a region. |

```biolang
let iv = interval("chr1", 100, 200, "+")
println(iv, len(iv))                          # chr1:100-200(+) 100
let promoters = read_bed("examples/sample-data/promoters.bed")
let peaks = read_bed("examples/sample-data/chip_peaks.bed")
println(nrow(bed_intersect(peaks, promoters)))  # 7
let tree = interval_tree(promoters)
println(query_overlaps(tree, "chr7", 55185000, 55195000) |> col("name"))  # [EGFR_promoter]
let merged = bed_merge(table([{chrom: "chr1", start: 1, end: 10}, {chrom: "chr1", start: 5, end: 20}]))
println(merged[0].start, merged[0].end)       # 1 20
```

## Tables

| Builtin | What it does |
|---|---|
| `table(records) → Table`, `from_records(records) → Table` | A table from a list of records (`table` also takes a record of columns). |
| `select(table, cols...) → Table` | Keep the named columns, in that order. |
| `filter(list\|table, fn) → List\|Table` | Rows for which `fn(row)` is true. |
| `mutate(table, col, fn) → Table` | Add or replace a column computed from each row. |
| `arrange(table, cols...) → Table` | Sort by columns; `"-col"` sorts downwards. |
| `sort_by(list, fn) → List` | Sort by a key `\|x\| key` or a comparison `\|a, b\|`. |
| `group_by(collection, col) → Map` | Groups keyed by a column's value. |
| `summarize(grouped, fn) → Table` | One row per group: `fn(key, rows)` returns a record. |
| `count_by(collection, col) → Table` | Rows per value of a column. |
| `col(table, name)` † | One column as a list. |
| `columns(table)` †, `nrow(table) → Int`, `ncol(table) → Int` | Shape. |
| `head(list, n?) → List`, `tail(list, n?) → List` | First or last n rows (5 by default). |
| `inner_join(left, right, key) → Table`, `left_join`, `anti_join` | Joins on a shared column. |
| `bio_join(left, right, key?, how?) → Table` | Join on gene identifiers despite case and Ensembl version suffixes. |
| `distinct(table, col?) → Table`, `rename(table, old_name, new_name) → Table` | |
| `pivot_longer(table, cols, names_to, values_to) → Table`, `pivot_wider(table, names_from, values_from) → Table` | Reshape. |
| `describe(table) → Table` | count, mean, sd, min, max per numeric column. |

```biolang
let t = table([
  {gene: "TP53", chrom: "chr17", lfc: 2.1},
  {gene: "BRCA1", chrom: "chr17", lfc: -1.4},
  {gene: "EGFR", chrom: "chr7", lfc: 3.2}
])
println(t |> arrange("-lfc") |> col("gene"))  # [EGFR, TP53, BRCA1]
let up = t |> mutate("dir", |r| if r.lfc > 0 then "up" else "down") |> filter(|r| r.dir == "up")
println(up |> select("gene") |> col("gene"))  # [TP53, EGFR]
let per = t |> group_by("chrom") |> summarize(|chrom, rows| {chrom: chrom, n: nrow(rows)})
println(per |> arrange("chrom") |> map(|r| f"{r.chrom}={r.n}"))  # [chr17=2, chr7=1]
let ann = table([{gene: "TP53", pathway: "p53"}, {gene: "EGFR", pathway: "RTK"}])
println(inner_join(t, ann, "gene") |> col("pathway"))  # [p53, RTK]
println(nrow(t), ncol(t), t[0].gene)          # 3 3 TP53
```

## Lists and functions

| Builtin | What it does |
|---|---|
| `map(list\|table, fn) → List` | Apply to every element or row (on a stream, a lazy stream). |
| `filter(list\|table, fn)` | Keep where true. |
| `reduce(list, fn, init?) → Value` | Fold; `fn(acc, x)`. |
| `each(list, fn)` | For side effects; returns nil. |
| `tap(value, fn) → Value` | Call `fn(value)` and pass `value` on. |
| `flat_map(list, fn)` † | Map, then flatten one level. |
| `zip(list1, list2) → List[[a,b],...]`, `enumerate(list) → List[[i,v],...]` | Pairs. |
| `take(stream\|list, n) → List`, `drop(list, n)` † | First n; all but the first n. |
| `sort(list, cmp_fn?) → List`, `reverse(list)`, `unique(list) → List`, `flatten(list) → List` | Copies. |
| `push(list, x)`, `pop(list)` | New lists; keep the result. |
| `first(list)` †, `last(list)` †, `contains(list\|str, item) → Bool`, `any(list, fn) → Bool`, `all(list, fn) → Bool` | |
| `range(n)`, `range(start, end)` | Lists of integers, end excluded. |
| `keys(map\|record) → List`, `values(map\|record) → List`, `has_key(map, key) → Bool` | Records and maps. |

```biolang
println([3, 1, 2] |> sort() |> reverse())     # [3, 2, 1]
println([1, 2, 3, 4] |> reduce(|a, b| a + b))  # 10
println(flat_map([[1, 2], [3]], |x| x), drop([1, 2, 3], 1))  # [1, 2, 3] [2, 3]
println(zip(["a", "b"], [1, 2]), enumerate(["x"]))  # [[a, 1], [b, 2]] [[0, x]]
println(unique([1, 1, 2]), first([7, 8]), last([7, 8]))  # [1, 2] 7 8
println(any([1, 5], |x| x > 4), all([1, 5], |x| x > 4))  # true false
```

## Streams

| Builtin | What it does |
|---|---|
| `collect(stream) → List` | Read everything into a list. |
| `count(collection) → Int` | Records left in a stream (0 once it is used up), rows, or items. |
| `take(stream\|list, n) → List` | Read n records now. |
| `stream_skip(stream, n) → Stream (skip first n)` | Lazy. |
| `stream_concat(a, b) → Stream (lazy concat)` | One stream after another. |
| `stream_chunks(stream, n) → Stream of List (chunks of n)` | Batches. |

```biolang
let lens = fastq("examples/sample-data/reads.fq") |> map(|r| r.length) |> collect()
println(len(lens))                            # 8
let sizes = fastq("examples/sample-data/reads.fq") |> stream_chunks(3) |> map(|c| len(c)) |> collect()
println(sizes)                                # [3, 3, 2]
println(fasta("examples/sample-data/contigs.fa") |> stream_skip(3) |> count())  # 1
```

## Statistics

| Builtin | What it does |
|---|---|
| `mean(list) → Float`, `median(list) → Float`, `stdev(list) → Float`, `variance(list) → Float` | Sample statistics (n - 1). |
| `quantile(list, q) → Float`, `min(list\|args...)`, `max(list\|args...)`, `sum(list)` | |
| `summary(list) → Record{count,min,median,mean,max,sd}` | |
| `cor(list1, list2) → Float` | Pearson correlation. |
| `ttest(list1, list2)` | Welch's two-sample t test (`{variance: "pooled"}` for Student's); record with `p_value`, `df`, `mean_diff`, `cohens_d`, `confidence_lower`, ... |
| `ttest_paired(list1, list2)`, `ttest_one(list, mu)` | |
| `wilcoxon(list1, list2) → Record{u_statistic,p_value,effect_size}` | Mann-Whitney rank-sum test. |
| `anova(groups, options?)` | One-way ANOVA over a list of groups. |
| `fisher_exact(a,b,c,d)` | 2x2 table; `p_value`, `odds_ratio`. |
| `chi_square(obs, exp) → Record{chi2,p_value,df}` | Goodness of fit. |
| `lm(x, y) → Record{slope,intercept,r_squared,p_value,std_error}` | Simple linear regression. |
| `lm("y ~ x + group", table, options?)`, `glm(formula, table, family_or_options?)` | Formulas as in R: text columns and `factor(x)` are categories, `a:b`, `a * b`, `- 1`; `{reference: {group: "control"}}`. `terms` names the coefficients. |
| `neighbor_joining(alignment, {model})`, `tree_reroot(tree, outgroup)`, `robinson_foulds(a, b)`, `to_newick(tree)` | Build, root, compare and write trees. A tree is an `nw_parse` table, Newick text or the `neighbor_joining` result. |
| `read_structure(path, {model, altloc})`, `torsion_angles(atoms)`, `solvent_accessibility(atoms)`, `plddt(atoms)`, `superpose(mobile, target, {pair: "residue"})` | PDB and mmCIF structures as a table of atoms, and what to work out from it. `transform_coords(atoms, fit)` moves one onto another. |
| `gsea_multilevel(ranked, sets, {min_size, max_size})`, `gsea_plot(ranked, genes)` | Preranked GSEA with accurate small p-values (fgsea's method), and its figure. `ranked` is a table with `gene` and `score`. |
| `nb_fit(counts, design)`, `nb_test(fit, contrast)`, `nb_shrink(fit, coefficient)` | RNA-seq counts for any design (DESeq2's method). `import "differential" as de; de.rnaseq_de(counts, samples, "~ batch + group", {factor: "group", level: "treated"})` does all steps. |
| `gene_lm_fit(log_expr, design)`, `gene_lm_test(fit, contrast)` | Log values with moderated variances (limma's method); a list of contrasts is an F test. |
| `vst(counts)`, `tmm_factors(counts)` | Counts for PCA and heatmaps; TMM factors. |
| `model_matrix(table, "~ batch + group")` | The design matrix, coded as R codes it. |
| `p_adjust(pvals, method) → List` | Method `bh`, `by`, `bonferroni`, `holm`, `hochberg` or `hommel`. |
| `log2(n)`, `log10(n)`, `log(n)`, `abs(n)`, `sqrt(n)`, `round(n, digits?)`, `floor(n)`, `ceil(n)`, `idiv(a, b)` | Arithmetic. |

```biolang
let data = [2.0, 4.0, 4.0, 5.0, 7.0]
println(mean(data), median(data), round(stdev(data), 3))  # 4.4 4.0 1.817
println(quantile(data, 0.25), min(data), max(data))  # 4.0 2.0 7.0
println(round(cor([1, 2, 3, 4], [2, 4, 5, 9]), 4))  # 0.9648
println(round(fisher_exact(10, 2, 3, 12).p_value, 5))  # 0.00184
println(chi_square([10, 20, 30], [20, 20, 20]).chi2)  # 10.0
println(round(lm([1, 2, 3, 4], [2.1, 3.9, 6.2, 7.8]).slope, 3))  # 1.94
println(round(wilcoxon([1.0, 2.0, 3.0, 4.0], [5.0, 6.0, 7.0, 8.0]).p_value, 4))  # 0.0286
println(p_adjust([0.01, 0.04, 0.03], "bonferroni"))  # [0.03, 0.12, 0.09]
println(log2(8), log10(1000), sqrt(16))       # 3.0 3.0 4.0
```

## Plots

Plot builtins return SVG text (a Str); `save_svg` writes it. `boxplot`, `bar_chart` and
`quality_plot` print a text chart to the terminal instead and return nil.

| Builtin | What it does |
|---|---|
| `histogram(list, opts?) → Str (SVG)` | Options include `title`, `bins`. |
| `scatter(list1, list2) → Str (SVG)` | x and y lists. |
| `plot(table, opts?) → Str (SVG)` | `type` ("line", "scatter", ...), `x`, `y`, `title`, `width`, `height`. |
| `volcano(table, opts?) → SVG/PlotSpec` | A table with `log2fc` and `pvalue` columns. |
| `heatmap(table, opts?) → SVG/PlotSpec`, `violin_plot(data, opts?)`, `density_plot(list, opts?)` | |
| `save_svg(svg_or_spec, path, {profile, width_mm?, height_mm?, font?}?) -> Str` | Write SVG; returns the path. |
| `save_pdf(svg_or_spec, path, {width_mm?, height_mm?}) -> Str (path)` | Write PDF; text stays text. |
| `save_png(svg_or_spec, path, {scale?\|dpi?}) -> Str (path)` | Write PNG. |

```biolang
let svg = histogram([1, 2, 2, 3, 3, 3], {title: "Values"})
println(type(svg), starts_with(svg, "<svg"))  # Str true
let line = plot(table([{x: 1, y: 2}, {x: 2, y: 3}]), {type: "line", x: "x", y: "y"})
let path = save_svg(line, temp_dir() + "/line.svg")
println(file_exists(path))                    # true
```

## Strings, types and the script

| Builtin | What it does |
|---|---|
| `split(str, sep) → List`, `join(list, sep?) → Str`, `replace(str, from, to)` † | |
| `upper(str)`, `lower(str)`, `trim(str)`, `starts_with(str, prefix)`, `ends_with(str, suffix)`, `substr(str, start, len?)` | |
| `str(value) → Str`, `int(value) → Int`, `float(value) → Float`, `type(value) → Str` | Conversions; `int(3.7)` is 3. |
| `println(values...)`, `print(values...)` | `print` adds no line ending. |
| `error(message)`, `exit(code?)` † | Raise an error; stop the script. |
| `run_param(name, default?)` | A value from `bl run --param NAME=VALUE`. |
| `env(name) → Str\|Nil` | An environment variable. |
| `shell(cmd, stdin?) → {stdout, stderr, exit_code}` | Run a command; a failure is not an error, so check `exit_code`. |

```biolang
println(split("a,b,c", ",") |> join("-"), replace("chr1", "chr", ""))  # a-b-c 1
println(upper("tp53"), substr("BioLang", 0, 3), int("42") + 1)  # TP53 Bio 43
println(run_param("min_q", 30))               # 30
```
