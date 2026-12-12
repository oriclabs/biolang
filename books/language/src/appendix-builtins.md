# Appendix A: Builtin Reference

BioLang ships with a comprehensive standard library of builtins designed for
bioinformatics workflows. Every function listed here is available without
imports -- they are part of the language runtime.

---

## Layered statistical graphics

| Builtin | Description |
|---|---|
| `layered_plot(table, opts?)` | Ordered point, jitter, boxplot and violin layers with column mappings, scales, legends, themes and facets; SVG, replayable spec or computed geometry |

`layered_plot` is a shared plotting primitive, not an ecology-specific helper or
a complete ggplot2 implementation. Supply any table and its actual column names:

```text
layered_plot(measurements, {
    x: "treatment", y: "response", color_by: "treatment",
    layers: [
        {geom: "jitter", alpha: 0.2},
        {geom: "boxplot", fill: "none", outliers: false}
    ],
    facet_by: "batch", facet_columns: 2, theme: "bw"
})
```

Layers are drawn in list order. `color_by`, `fill_by`, and `shape_by` map columns;
`color`, `fill`, and `shape` set fixed appearances. Global mappings are inherited.
A layer's fixed appearance overrides the corresponding inherited mapping.
Boxplots/violins require categorical x; a mapped summary colour must be constant
within each x/facet group. Use `x_type: "categorical"` for numeric group codes.
There is no implicit subgrouping or dodging.

With a table alone the result is an empty panel. With x/y mappings, the default
is a point layer; `layers: []` draws only trained axes. Missing/non-finite numeric
coordinates and non-positive log-x values are excluded per layer, not imputed.
Categorical `nil` is retained as `"NA"`; `missing_label: ""` preserves a blank
source category. Axis training uses all valid values in each mapped column,
not only complete pairs. No observations are subsampled.

Options:

- Scales: `x_type` (`auto`, `continuous`, `categorical`), `x_scale` (`linear`,
  `log10`), `x_limits`/`y_limits` (two increasing data-space endpoints, no added
  expansion), `expand` (default 0.05 when limits are automatic), `x_breaks`,
  `y_breaks`, `x_minor_breaks`, `y_minor_breaks`. Category axes use 0.6-unit
  expansion. `x_levels`, `color_levels`, `shape_levels`, and `facet_levels`
  explicitly order categories and must include all observed categories.
- Aesthetics: `palette` (a list with at least one colour per mapped category,
  or `"okabe_ito"`, `"viridis"` or `"cividis"`; default hue palette), `color_type: "categorical"` for numeric category codes,
  `color_breaks` for the continuous blue CIELAB scale, `shapes` (circle, triangle,
  square), `alpha` (0–1), and point `size` (radius in pixels).
- Jitter: `jitter_width` (default 0.4 x units), `jitter_height` (default 0),
  numeric `seed` and optional numeric `jitter_id` column. Stable sine-hash
  displacements affect display only. For log x, jitter is in log10 units.
- Summaries: layer-local `width` (0.75 box, 0.9 violin), `outliers` (box symbols
  only; observations remain in the calculation), and `fill: "none"`. Boxes use
  type-7 quartiles and observed 1.5-IQR whiskers. Violin `bandwidth` defaults to
  bw.nrd0; `density_points` defaults to 512 (2–4096), `trim` to true, and
  `density_scale` to `area` (common density peak within a panel) or `width`.
  Density is the direct Gaussian sum, not a cached R curve.
- Layout: `width`/`height` (default 700 pixels), `margin: {left,right,top,bottom}`,
  `facet_by`, `facet_columns`, `facet_gap` (31), `strip_height` (24),
  `label_wrap` (character width, 0 disables wrapping). Facets share scales and
  compute summaries independently; geometry is clipped to each panel.
- Styling: `theme` (`grey`, `bw` or `dark`), `vertical_grid`, `horizontal_grid`,
  `legend`, `legend_width` (reserved space; set 0 when disabling a previously
  explicitly sized legend), `legend_y`, `title`, `subtitle`, `xlabel`, `ylabel`,
  `axis_size`, `title_size`, and `title_bold`.

`format: "data"` returns `x_domain`, `y_domain`, and `panels`. Each panel has
`name` and ordered `layers`; each layer has `geom`, `dropped`, `points` (zero-based
`source_row`, display-space x/y), and `groups` (n, quartiles, whiskers, bandwidth
and a density table). This is the same computed geometry used for rendering.
`format: "spec"` retains the input table and options in a
`biolang.plot.spec/v1` record, accepted by `render_plot`, `plot_grid`, `save_svg`
and native `save_png`. SVG is the default; `html`/`canvas` provide the existing
standalone SVG/canvas export wrapper. Browser figures also use Studio's export
controls. ASCII rendering is not supported for this plot kind.

## Plot themes and palettes

`{theme: "..."}` sets the look of a plot: `publication`, `minimal`, `ggplot`,
`classic` or `dark`. `dark` works on every plot and suits a dark page or slide;
the others apply to the plots that list `theme` in their signature.

`{palette: "..."}` sets the colours of groups and values on the plots that list
`palette`:

| Palette | For |
|---|---|
| `"okabe_ito"` | Up to eight groups. Values drawn under it take viridis |
| `"viridis"` | Ordered groups, and values from low to high |
| `"cividis"` | The same; it looks much alike with and without red-green colour blindness |

All three can be told apart with the common forms of colour blindness. Options that take a colour accept any CSS
colour: a name such as `steelblue`, `#rgb`, `#rrggbb`, `rgb(...)` or `hsl(...)`.

On the dark theme the marks stand out at least 3 to 1 from the page (the ratio
WCAG 2 asks of graphics). Colours that fall short there, such as the usual blue,
are drawn lighter, also when you name one of them yourself. Values drawn as
points or bars under viridis and cividis start at the first colour that stands
out. The cells of a heatmap, which are read against each other, start a fifth of
the way up.

```text
umap_plot(cells, {color: "cluster", palette: "okabe_ito", theme: "dark"})
heatmap(matrix, {palette: "cividis"})
```

## Names on plots

The marks of a plot carry what they stand for: the gene, variant, sample or cell
and the values it was drawn from. A browser, Studio and most SVG viewers show it
when the pointer rests on a mark, and nothing that is drawn changes. A page can
read the same from the mark's `data-label` and `data-value` attributes.

| Plots | What a mark carries |
|---|---|
| `volcano`, `volcano_plot`, `ma_plot` | The gene, its fold change and p-value or mean |
| `manhattan` | The variant, its position and p-value |
| `pca_plot`, `umap_plot`, `feature_plot` | The sample or cell, its position, group and value |
| `plot` (scatter and error bars), `layered_plot` | The row, and the columns plotted |
| `heatmap`, `clustered_heatmap` | The row, the column and the value |
| `forest_plot` | The study, the estimate and its interval |
| `kaplan_meier` | For each step: the group, time, survival, number at risk and events |

Names come from the first of the columns `gene`, `name`, `id`, or a text column
called `symbol`, `gene_name`, `gene_id`, `snp`, `rsid`, `variant`, `sample`,
`sample_id`, `cell`, `cell_id` or `barcode`. `{name_col: "..."}` chooses another.

Each name adds some 150 bytes, so a plot names up to 1,000 marks. Past that it
names the 1,000 that rank highest: the smallest p-values (in a Manhattan plot,
highlighted variants first), the largest changes in an MA plot, the largest
values in a heatmap or a plot coloured by a `feature`. Where nothing ranks the
points, as in a scatter or a PCA, a larger plot names none, or in `umap_plot`
only the labelled ones. `{names: 200}` sets another number, `{names: true}` names
every mark and `{names: false}` none. When the points are drawn as one image,
the named ones still answer the pointer.

```text
volcano(results, {names: 200, name_col: "symbol"})
```

## Figures of several panels

`plot_grid(plots, options)` puts plots side by side, as SVG text or as
specifications (`format: "spec"`), with a letter on each.

| Option | Meaning |
|---|---|
| `columns` | Panels in a row |
| `widths`, `heights` | Weights for the columns and the rows: `widths: [2, 1]` makes the first twice as wide. The figure keeps its size |
| `layout` | Which cells each panel takes, one text for each row: A is the first panel, B the second, `.` an empty cell |
| `panel_width`, `panel_height`, `gap` | The mean size of a cell, and the space between two |
| `panel_labels` | Labels in place of A, B, C |
| `shared_xlabel`, `shared_ylabel` | One axis label for all, in place of each panel's own |
| `legend` | `"shared"`, or a table with `label` and `color` |

A specification is drawn to the shape of its cell, at one scale, so that text has
the same size in every panel. A finished SVG keeps its shape inside the cell.

`legend: "shared"` takes the legend of groups from the panels and draws it once, at
the right. The panels that have one must have the same: the same names in the same
order with the same colours. Where only some write a title over it, that one is
used. Colour bars stay where they are.

```text
let volcano = volcano(results, {format: "spec"})
let ma = ma_plot(results, {format: "spec"})
let pca = pca_plot(samples, {group_col: "condition", format: "spec"})
plot_grid([volcano, ma, pca], {layout: ["AAB", "AAC"]})
```

## Saving a figure

| Builtin | Writes |
|---|---|
| `save_svg(plot, path, {width_mm?, height_mm?, profile?, font?}?)` | SVG, for the web or a drawing program |
| `save_pdf(plot, path, {width_mm?, height_mm?}?)` | A PDF of one page, for a paper or print |
| `save_png(plot, path, {scale?\|dpi?}?)` | PNG, for a slide or a page that takes only images |

Each takes SVG text or a plot specification. In the PDF, lines are lines and text
is text: it can be searched, copied and edited. The points of a large scatter that
the plot drew as one image are an image in the PDF too. `width_mm: 85` alone is a
journal column, with the height the figure's shape gives; with both sides the figure
is fitted inside the page. The PDF and the PNG are not available in the browser.

```text
volcano(results) |> save_pdf("volcano.pdf", {width_mm: 85})
```

## Sequence Operations

Builtins that operate on bio-typed sequences (`dna`, `rna`, `protein`).

| Builtin | Description |
|---|---|
| `complement(seq) -> Dna \| Rna` | Watson-Crick complement of a nucleotide sequence |
| `reverse_complement(seq) -> Dna \| Rna` | Reverse complement -- the opposing strand |
| `transcribe(seq) -> Rna` | Transcribe DNA to RNA (T to U) |
| `translate(seq, {table, to_stop, cds}?) -> Protein` | Translate an RNA or DNA coding sequence to amino acids. It stops at the first stop codon unless `{to_stop: false}` (then a stop is `*`); `table` is an NCBI genetic code id (default 1; 2 vertebrate mitochondrial, 11 bacterial, and the rest of NCBI's list), and `{cds: true}` checks a whole coding sequence as Biopython does: whole codons, a start codon (read as M), one stop at the end |
| `gc_content(seq, {ambiguous}?) -> Float` | GC fraction (0.0 -- 1.0) of the bases that are known: `S` counts as GC, `W` as not, and `N`, other ambiguity codes and gaps are left out. 0.0 when no base is known. `{ambiguous: "count"}` gives G and C over the full length instead |
| `find_motif(seq, pattern) -> List[Int]` | All start positions where `pattern` occurs in `seq` |
| `hamming_distance(a, b) -> Int` | Number of mismatched positions between equal-length sequences |
| `edit_distance(a, b) -> Int` | Edit distance between two sequences |
| `find_orfs(seq, min_len?) -> List[Record]` | Open reading frames with start, stop, and frame fields |
| `restriction_sites(seq, enzyme?) -> List[Record]` | Recognition sites for restriction enzymes. `enzyme` is a name (`"EcoRI"`), `"all"`, or a recognition site in IUPAC letters (`"GAATTC"`, `"GANTC"`); a name that is neither is an error that lists the known enzymes |
| `consensus(seqs) -> Str` | The most common letter in each column of aligned DNA, RNA, protein or strings; gaps (`-`, `.`) do not vote, a column of only gaps gives `-`, and a tie goes to the letter that sorts first |
| `tm(seq) -> Float` | Melting temperature estimate for a short oligonucleotide |
| `tm(seq, {method: "nn", na, mg, conc, ...}) -> Float` | Melting temperature from the nearest-neighbour model, with salt, strand concentrations, mismatches and dangling ends; `{method: "gc"}` and `{method: "wallace"}` are simpler formulas |
| `protein_properties(seq, {ph, flexibility}?) -> Record` | `molecular_weight`, `isoelectric_point`, `charge`, `gravy`, `instability_index` and the rest of what ProtParam reports |
| `slice(seq, start, end) -> Dna \| Rna \| Protein` | Extract a subsequence by 0-based coordinates |

```biolang
# Example: quick primer analysis
let primer = dna"ATCGATCGATCG"
let rc     = reverse_complement(primer)
let temp   = tm(primer)
println("Primer Tm = " + str(temp) + "C, reverse complement = " + str(rc))
```

<!-- block-equivalents: book-builtins-tm -->
<details>
<summary>The same in BioPython and Bioconductor, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*BioPython*

```python
from Bio.Seq import Seq
from Bio.SeqUtils import MeltingTemp

# Example: quick primer analysis
primer = Seq("ATCGATCGATCG")
rc = primer.reverse_complement()
# tm() uses the Wallace rule, 2(A+T) + 4(G+C), up to 14 bases
temp = MeltingTemp.Tm_Wallace(primer)
print("Primer Tm = " + str(temp) + "C, reverse complement = " + str(rc))
```

*Bioconductor*

```r
library(Biostrings)

# Example: quick primer analysis
primer <- DNAString("ATCGATCGATCG")
rc <- reverseComplement(primer)
# tm() uses the Wallace rule, 2(A+T) + 4(G+C), up to 14 bases
at <- letterFrequency(primer, "AT")[[1]]
gc <- letterFrequency(primer, "GC")[[1]]
temp <- 2 * at + 4 * gc
# BioLang writes a whole float with ".0"
print(paste0("Primer Tm = ", sprintf("%.1f", temp), "C, reverse complement = ", as.character(rc)))
```

</details>
<!-- /block-equivalents -->

---

## Collection Operations

General-purpose operations on lists, records, and sets.

| Builtin | Description |
|---|---|
| `len(coll) -> Int` | Number of elements in a list, string, or sequence |
| `push(list, item) -> List` | Append an element, returning a new list |
| `pop(list) -> List` | Remove the last element, returning a new list |
| `concat(a, b) -> List` | Concatenate two lists |
| `flatten(nested) -> List` | Flatten one level of nesting |
| `reverse(list) -> List` | Reverse element order |
| `contains(coll, item) -> Bool` | True if `item` is present |
| `index_of(list, item) -> Int` | First index of `item` in a list (or of a substring in a string), or -1 |
| `last(list) -> Any` | Last element |
| `first(list) -> Any` | First element |
| `head(list, n) -> List` | First `n` elements |
| `tail(list, n) -> List` | Last `n` elements |
| `unique(list) -> List` | Remove duplicates, preserving order |
| `zip(a, b) -> List` | Pair elements from two lists into a list of tuples |
| `enumerate(list) -> List` | Pair each element with its 0-based index |
| `chunk(list, size) -> List[List]` | Split into fixed-size sublists |
| `window(list, size) -> List[List]` | Sliding window of the given size |
| `scan(list, init, fn) -> List` | Running accumulation (like reduce but keeps intermediates) |
| `range(start, end, step?) -> List` | Integer range |
| `set(list) -> Set` | Convert a list to a deduplicated set |
| `keys(record) -> List[Str]` | Field names of a record |
| `values(record) -> List` | Field values of a record |
| `has_key(record, key) -> Bool` | True if the record contains the named field |
| `sort_by(list, fn) -> List` | Sort by a key function |
| `group_by(list, field) -> Map` | Group records or variants by the value of a field, into a map of lists |
| `partition(list, fn) -> [List, List]` | Split into elements that pass and fail a predicate |

```biolang
# Example: enumerate quality-filtered reads
let good_reads = read_fastq("data/reads.fastq")
  |> filter(|r| mean_phred(r.quality) > 30)
  |> enumerate()
  |> head(5)
```

---

## Higher-Order Functions

Functions that accept other functions as arguments -- the backbone of
BioLang's pipeline style.

| Builtin | Description |
|---|---|
| `map(coll, fn) -> List` | Apply `fn` to every element |
| `filter(coll, fn) -> List` | Keep elements where `fn` returns true |
| `reduce(coll, init, fn) -> Any` | Fold elements into a single value |
| `sort(coll, fn?) -> List` | Sort, optionally by comparator |
| `each(coll, fn) -> Nil` | Execute `fn` for side effects on every element |
| `flat_map(coll, fn) -> List` | Map then flatten one level |
| `take_while(coll, fn) -> List` | Take leading elements while predicate holds |
| `any(coll, fn) -> Bool` | True if `fn` returns true for at least one element |
| `all(coll, fn) -> Bool` | True if `fn` returns true for every element |
| `none(coll, fn) -> Bool` | True if `fn` returns true for no elements |
| `find(coll, fn) -> Any \| Nil` | First element satisfying `fn` |
| `find_index(coll, fn) -> Int \| Nil` | Index of first element satisfying `fn` |
| `par_map(coll, fn) -> List` | Parallel map across available cores |
| `par_filter(coll, fn) -> List` | Parallel filter across available cores |
| `mat_map(matrix, fn) -> Matrix` | Apply `fn` element-wise to a matrix |
| `try_call(fn, args) -> Result` | Call `fn` with `args`, capturing errors instead of panicking |

```biolang
# Example: parallel GC content across a genome's chromosomes
let chromosomes = [
  {name: "chrA", seq: dna"ATGCGCGTAA"},
  {name: "chrB", seq: dna"ATATATGCAT"}
]
let gc_values = chromosomes
  |> par_map(|chr| {name: chr.name, gc: gc_content(chr.seq)})
  |> sort_by(|r| r.gc)
```

---

## Table Operations

Tabular data manipulation inspired by dataframe semantics -- designed for
sample sheets, variant tables, and expression matrices.

| Builtin | Description |
|---|---|
| `table(data) -> Table` | Create a table from a list of records, from a record of columns, or from a Matrix, whose row names become a first column `name`. Columns keep the order they were written in |
| `select(tbl, ...cols) -> Table` | Pick columns by name |
| `mutate(tbl, name, fn) -> Table` | Add or transform a column |
| `summarize(grouped, \|key, rows\| {...}) -> Table` | Aggregate grouped data via closure |
| `group_by(tbl, col) -> Map` | Group rows by the value of a column, into a map of tables. Give a function instead of a column, `group_by(tbl, \|r\| r.depth > 30)`, to group by what it gives for each row (and for each item of a list or stream) |
| `inner_join(a, b, on) -> Table` | Keep rows whose key occurs in both tables |
| `left_join(a, b, on) -> Table` | Keep every left row and attach matching right columns |
| `read_csv(path) -> Table` | Read a CSV file into a table |
| `read_tsv(path, options?) -> Table` | Read a TSV file into a table; takes `read_csv`'s options, such as `{header: false}` |
| `read_pzfx(path, table?, {strike}?) -> Table` | One table of a GraphPad Prism `.pzfx` file, by number (default 1) or title, named as R's pzfx names them (`Dose`, `Compound A_1`, `IL-6_MEAN`); excluded cells are nil, or kept with `{strike: "keep"}` |
| `pzfx_tables(path) -> List[Str]` | The titles of a `.pzfx` file's tables |
| `read_xpt(path, dataset?) -> Table` | One dataset of a SAS transport file (`.xpt`, version 5 or 8), by number (default 1) or name, with variable and dataset labels; dates and datetimes as ISO text, SAS missing values (`.`, `.A`-`.Z`, `._`) as nil |
| `xpt_members(path) -> List[Str]` | The names of the datasets in a `.xpt` file |
| `read_mzml(path, {ms_level, peaks}?) -> Table` | The spectra of an mzML mass spectrometry file, one row each: `ms_level`, `rt` (seconds), `polarity`, `precursor_mz`, `precursor_charge`, `activation`, ..., and the peaks as `mz` and `intensity` lists (`{peaks: false}` for headers only); zlib, MS-Numpress and `.mzML.gz` |
| `mzml_chromatograms(path) -> Table` | The chromatograms of an mzML file (TIC, SRM...), times in seconds |
| `read_sas(path) -> Table` | A SAS dataset (`.sas7bdat`) from any platform, compressed (RLE or RDC) or not, with variable labels; dates and datetimes as ISO text, SAS missing values as nil |
| `write_csv(tbl, path) -> Nil` | Write a table to CSV |
| `write_tsv(tbl, path) -> Nil` | Write a table to TSV |
| `len(tbl) -> Int` | Number of rows |
| `ncol(tbl) -> Int` | Number of columns |
| `columns(tbl) -> List[Str]` | Column name list |
| `row_names(tbl) -> List[Str]` | Row name list (if set) |

```biolang
# Example: summarize variant counts per chromosome
read_tsv("variants.tsv")
  |> group_by("chrom")
  |> summarize(|chrom, rows| {chrom: chrom, count: len(rows), mean_qual: mean(col(rows, "quality"))})
  |> write_tsv("chrom_summary.tsv")
```

---

## Bio File I/O

Read and write standard bioinformatics file formats. The `read_` functions
load the whole file into a table or list. For files too large for memory,
`fastq()`, `fasta()`, `vcf()`, `bam()`, `bed()` and `gff()` return lazy
streams instead (see Streams & Scale). Writers given a path ending in `.gz`
or `.bgz` write BGZF-compressed output.

| Builtin | Description |
|---|---|
| `read_fasta(path, region?) -> Table` | Parse FASTA; columns are `id`, `description`, `seq`, and `length`. Each `seq` is Protein, RNA or DNA by its letters |
| `read_fastq(path) -> Table` | Parse FASTQ; columns are `id`, `description`, `seq`, `length`, and `quality` |
| `read_vcf(path, region?) -> List[Variant]` | Parse VCF. Each Variant has `chrom`, `pos`, `id`, `ref`, `alt`, `quality`, `filter`, `info`, and `genotype` (the first sample's GT, or nil); `to_table` makes a table of them |
| `read_bed(path, region?) -> Table` | Parse BED; columns include `chrom`, `start`, and `end` |
| `read_genbank(path) -> List` | The records of a GenBank or EMBL file, with their header fields, references and `features`; `genbank(path)` streams them and `parse_genbank(text)` takes text |
| `write_genbank(records, path, {format}?) -> Int` | Write GenBank, or EMBL with `{format: "embl"}`; `genbank_text(records)` returns the text |
| `feature_seq(record, feature, {references}?) -> DNA` | The sequence of a GenBank feature, or of a location such as `"complement(1..9)"` |
| `feature_translate(record, feature, options?) -> Protein` | The protein of a GenBank CDS, by its own `/transl_table` and `/codon_start` |
| `read_blast(path, {columns, no_hits}?) -> Table` | BLAST results, `-outfmt 6`, `7` or XML, one row per alignment under BLAST's column names; `parse_blast(text)` takes text |
| `read_hmmer(path) -> Table` | HMMER3 `--tblout` or `--domtblout`; `parse_hmmer(text)` takes text |
| `read_alignment(path, {format, names, layout}?) -> Record` | A Clustal, Stockholm, PHYLIP or aligned FASTA alignment: `names`, `sequences`, `n_seqs`, `length`, and Stockholm's annotations; `alignments(path)` streams a file of many, `parse_alignment(text)` and `parse_alignments(text)` take text |
| `write_alignment(alignment, path, {format, names, layout}?) -> Int` | Write Clustal, Stockholm, PHYLIP or FASTA, by the extension or `format`; `alignment_text(alignment)` returns the text |
| `read_gff(path, region?) -> Table` | Parse GFF/GTF; columns include `seqid`, `type`, `start`, `end`, and raw `attributes` text |
| `read_bam(path, region?) -> Table` | Parse BAM; with a region, only the reads overlapping it (needs an index). The columns are the eleven SAM fields (`qname`, `flag`, `rname`, `pos`, `mapq`, `cigar`, `rnext`, `pnext`, `tlen`, `seq`, `qual`) and what `aligned_read()` computes from them: `is_paired`, `is_proper_pair`, `is_mapped`, `is_unmapped`, `is_reverse`, `is_mate_unmapped`, `is_mate_reverse`, `is_read1`, `is_read2`, `is_secondary`, `is_qc_fail`, `is_duplicate`, `is_supplementary`, `is_primary`, `aligned_length`, `query_length`, `end_pos` and `interval`. `read_sam`, `bam()`, `sam()` and `read_cram` give the same fields; `read_sam` on a BAM file says to use `read_bam` |
| `read_cram(path, region?)`, `read_cram(path, {reference, region}) -> Table` | Parse CRAM 3.0/3.1 into `read_bam`'s columns. `reference` is the FASTA (with `.fai`) the file was compressed against, not needed when it carries its own bases; a region reads only the containers the `.crai` points to |
| `read_bigwig(path, region?) -> Table` | Signal intervals of a bigWig: `chrom`, `start`, `end`, `value` |
| `bam`, `cram`, `vcf`, `bed`, `gff`, `fasta`, `bigwig` `(path, region?) -> Stream` | The same records as a stream, one decoded at a time |
| `index_file(path, {format}?) -> Str` | Write the index a region read needs: `.bai`, `.fai`, `.tbi`, or `.csi` for long sequences |
| `bgzip(input, output) -> Str` | Compress in blocks, as an index requires |
| `write_fasta(records, path) -> Nil` | Write records to FASTA format |
| `write_fastq(records, path) -> Nil` | Write records to FASTQ format |
| `write_bed(records, path) -> Nil` | Write records to BED format |

```biolang
# Example: filter FASTQ reads by quality and write survivors
read_fastq("data/reads.fastq")
  |> filter(|r| mean_phred(r.quality) > 30)
  |> write_fastq("sample_R1.filtered.fq")
```

---

## Genomic Intervals

Interval arithmetic for coordinate-based genomic analysis. Intervals carry
`chrom`, `start`, `end`, and optional `strand` and `data` fields.

| Builtin | Description |
|---|---|
| `interval(chrom, start, end, strand?) -> Interval` | Create a genomic interval |
| `interval_tree(intervals) -> IntervalTree` | Build an index for fast overlap queries |
| `query_overlaps(tree, chrom, start, end) -> Table` | Rows overlapping a half-open query range |
| `count_overlaps(tree, chrom, start, end) -> Int` | Number of rows overlapping a query range |
| `coverage(tree) -> Table` | Coverage segments with `chrom`, `start`, `end`, and `depth` |
| `merge_intervals(tbl) -> Table` | Merge overlapping intervals of a table with `chrom`, `start` and `end` columns |
| `intersect(a, b) -> Table` | The rows of table `a` whose interval overlaps any interval in table `b` |
| `subtract(a, b) -> Table` | The rows of table `a` whose interval overlaps no interval in table `b` |

```biolang
# Example: find promoter-peak overlaps
let promoters = read_bed("data/regions.bed") |> map(|r| interval(r.chrom, r.start, r.end))
let peaks     = read_bed("data/exons.bed") |> map(|r| interval(r.chrom, r.start, r.end))
let tree      = interval_tree(peaks)
let hits      = promoters |> flat_map(|p| query_overlaps(tree, p.chrom, p.start, p.end))
println("Found " + str(len(hits)) + " promoter-peak overlaps")
```

---

## Variants

Builtins for working with genetic variant records. Variant objects carry
`chrom`, `pos`, `ref`, `alt`, `qual`, and `info` fields.

| Builtin | Description |
|---|---|
| `variant(chrom, pos, ref, alt) -> Variant` | Construct a variant record |
| `is_snp(v) -> Bool` | True if single-nucleotide polymorphism |
| `is_indel(v) -> Bool` | True if insertion or deletion |
| `is_transition(v) -> Bool` | True if purine-purine or pyrimidine-pyrimidine substitution |
| `is_transversion(v) -> Bool` | True if purine-pyrimidine substitution |
| `variant_type(v) -> Str` | Classification string: "Snp", "Indel", "Mnp" or "Other" |
| `is_het(v) -> Bool` | True if the first sample's genotype is heterozygous |
| `is_hom_ref(v) -> Bool` | True if the first sample's genotype is homozygous reference |
| `is_hom_alt(v) -> Bool` | True if the first sample's genotype is homozygous alternate |
| `is_multiallelic(v) -> Bool` | True if more than one alt allele |
| `parse_vcf_info(info_str) -> Record` | Parse a VCF INFO field string into a record |
| `variant_summary(variants) -> Table` | For a parsed VCF table, a row per variant type (SNP, insertion, deletion, MNV) with its count. For a list of variants, a row per chromosome with its total, SNPs, indels and mean quality, largest first, ties in the order first seen |

```biolang
# Example: compute Ti/Tv ratio for a VCF
let vars = vcf_filter(vcf_parse(read_text("data/variants.vcf")), 30)
let summary = variant_summary(vars)
let snp_rows = summary |> filter(|row| row.type_ == "SNP")
let snp_count = if len(snp_rows) > 0 { snp_rows[0].count } else { 0 }
println(summary)
println("Ti/Tv = " + str(titv_ratio(vars)) + ", SNPs = " + str(snp_count))
```

<!-- block-equivalents: book-builtins-titv -->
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

# Example: compute Ti/Tv ratio for a VCF
def read_vcf(path):
    rows = []
    for line in open(path):
        if line.startswith("#"):
            continue
        f = line.rstrip("\n").split("\t")
        rows.append({"chrom": f[0], "pos": int(f[1]), "ref": f[3], "alt": f[4],
                     "qual": float(f[5]), "filter": f[6]})
    return rows


def kind(v):
    if len(v["ref"]) == 1 and len(v["alt"]) == 1:
        return "SNP"
    if len(v["ref"]) < len(v["alt"]):
        return "insertion"
    if len(v["ref"]) > len(v["alt"]):
        return "deletion"
    return "MNV"


# vcf_filter(variants, 30) keeps QUAL >= 30 (the FILTER column only with pass_only)
vars_ = [v for v in read_vcf("data/variants.vcf") if v["qual"] >= 30]
# variant_summary: a row per kind present, in the order SNP, insertion, deletion, MNV
summary = [{"type_": k, "count": n} for k in ("SNP", "insertion", "deletion", "MNV")
           if (n := sum(1 for v in vars_ if kind(v) == k))]
snp_rows = [row for row in summary if row["type_"] == "SNP"]
snp_count = snp_rows[0]["count"] if snp_rows else 0
print(summary)

purines = {"A", "G"}
snps = [v for v in vars_ if kind(v) == "SNP"]
ti = sum(1 for v in snps if ({v["ref"], v["alt"]} <= purines) or not ({v["ref"], v["alt"]} & purines))
tv = len(snps) - ti
print("Ti/Tv = " + str(ti / tv) + ", SNPs = " + str(snp_count))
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

# Example: compute Ti/Tv ratio for a VCF
lines <- readLines("data/variants.vcf")
f <- do.call(rbind, strsplit(lines[!startsWith(lines, "#")], "\t"))
vcf <- data.frame(ref = f[, 4], alt = f[, 5], qual = as.numeric(f[, 6]))

kind <- ifelse(nchar(vcf$ref) == 1 & nchar(vcf$alt) == 1, "SNP",
          ifelse(nchar(vcf$ref) < nchar(vcf$alt), "insertion",
            ifelse(nchar(vcf$ref) > nchar(vcf$alt), "deletion", "MNV")))

# vcf_filter(variants, 30) keeps QUAL >= 30 (the FILTER column only with pass_only)
keep <- vcf$qual >= 30
vars <- vcf[keep, ]
kind <- kind[keep]
# variant_summary: a row per kind present, in the order SNP, insertion, deletion, MNV
counts <- table(factor(kind, levels = c("SNP", "insertion", "deletion", "MNV")))
summary <- data.frame(type_ = names(counts), count = as.integer(counts))[counts > 0, ]
snp_count <- if (any(summary$type_ == "SNP")) summary$count[summary$type_ == "SNP"] else 0
print(summary)

snps <- vars[kind == "SNP", ]
purine <- function(b) b %in% c("A", "G")
ti <- sum(purine(snps$ref) == purine(snps$alt))
tv <- nrow(snps) - ti
# BioLang writes a whole float with ".0"
print(paste0("Ti/Tv = ", sprintf("%.1f", ti / tv), ", SNPs = ", snp_count))
```

</details>
<!-- /block-equivalents -->

---

## Statistics

Statistical functions for quality control, expression analysis, and
hypothesis testing.

| Builtin | Description |
|---|---|
| `mean(xs) -> Float` | Arithmetic mean |
| `median(xs) -> Float` | Median value |
| `stdev(xs) -> Float` | Sample standard deviation |
| `variance(xs) -> Float` | Sample variance |
| `quantile(xs, q, {type}?) -> Float \| List` | Quantile at fraction `q` (0.0 -- 1.0), or a list of them for a list of fractions. `type` is one of R's nine definitions, 1 to 9; the default, 7, is R's and numpy's |
| `min(xs) -> Num` | Minimum value |
| `max(xs) -> Num` | Maximum value |
| `sum(xs) -> Num` | Sum of all elements |
| `cor(xs, ys) -> Float` | Pearson correlation coefficient |
| `cor_test(xs, ys, options?) -> Record` | A correlation test, as R's `cor.test`: `estimate`, `statistic` (t), `df`, `p_value` and `conf_int` (Fisher z) for Pearson. Options: `method` (`"pearson"`, `"spearman"`, `"kendall"`), `alternative` (`"two.sided"`, `"less"`, `"greater"`), `conf_level` (0.95) |
| `ttest(xs, ys, options?) -> Record` | Two-sample t-test. Welch's test by default, as in R; `{variance: "pooled"}` selects the Student test. Returns method, mean difference, confidence interval, Cohen's d/Hedges' g, statistic, df, and p-value. |
| `chi_square(observed, expected) -> Record` | Chi-squared test; returns `{statistic, pvalue, df}` |
| `wilcoxon(xs, ys, options?) -> Record` | Independent-group Mann-Whitney/Wilcoxon rank-sum. Default is the normal approximation without continuity correction; `{method: "exact"}` selects an untied small-sample exact calculation and `{continuity: true}` selects R's normal correction. |
| `wilcoxon_paired(before, after, options?) -> Record` | Paired Wilcoxon signed-rank test on `before - after`. Default is a tie-corrected normal approximation; exact mode requires distinct non-zero absolute differences. Reports V and paired rank-biserial effect size. |
| `anova(groups, options?) -> Record` | One-way analysis of means. One argument retains classical equal-variance ANOVA; `{variance: "welch"}` selects Welch ANOVA. Returns method, sums of squares, eta-squared, and omega-squared. |
| `kruskal_wallis(groups) -> Record` | Kruskal-Wallis independent-group rank-sum test with tie correction and epsilon-squared. |
| `tukey_hsd(groups, options?) -> Record` | Tukey-Kramer all-pairs comparisons with studentized-range adjusted p-values and simultaneous family-wise intervals. |
| `pairwise_ttest(groups, options?) -> Record` | Explicit pairwise t-tests; defaults to Welch with Holm correction. Supports `variance: "welch"|"pooled"` and `adjust: "holm"|"bonferroni"|"bh"|"none"`. |
| `fisher_exact(a, b, c, d, options?) -> Record` | Fisher's exact test on a 2x2 table; labels its sample cross-product odds ratio and Wald log-odds confidence interval. |
| `p_adjust(pvals, method?) -> List[Float]` | Multiple testing correction (default: Benjamini-Hochberg) |
| `lm(xs, ys) -> Record` | Simple linear regression; returns `{slope, intercept, r_squared}`. `lm("y ~ x1 + x2", table)` takes several predictors: see [model formulas](#model-formulas) |
| `ks_test(xs, ys) -> Record` | Kolmogorov-Smirnov test |
| `mean_phred(quals) -> Float` | Mean Phred quality score from a quality string |

```biolang
# Example: differential expression significance
let control   = [5.2, 4.8, 5.1, 4.9]
let treatment = [8.1, 7.5, 8.3, 7.9]
let result    = ttest(control, treatment)
println("p-value = " + str(result.pvalue))
```

---

## Linear Algebra

Matrix operations for expression matrices, PCA, distance calculations, and
numerical biology.

| Builtin | Description |
|---|---|
| `matrix(data) -> Matrix` | Create a matrix from a list of lists (row-major) |
| `transpose(m) -> Matrix` | Transpose rows and columns |
| `mat_mul(a, b) -> Matrix` | Matrix multiplication |
| `determinant(m) -> Float` | Determinant of a square matrix |
| `inverse(m) -> Matrix` | Matrix inverse |
| `eigenvalues(m) -> Record` | Eigenvalues of a symmetric matrix, largest first, as `{values, vectors}`; the eigenvectors are the columns of `vectors` |
| `svd(m) -> Record` | Singular value decomposition; returns `{u, d, vt}`, `d` the singular values |
| `solve(a, b) -> List[Float]` | Solve the linear system Ax = b |
| `trace(m) -> Float` | Sum of diagonal elements |
| `norm(m, p?) -> Float` | Matrix or vector norm (default: Frobenius / L2) |
| `rank(m) -> Int` | Numerical rank |
| `eye(n) -> Matrix` | n x n identity matrix |
| `zeros(rows, cols) -> Matrix` | Matrix of zeros |
| `ones(rows, cols) -> Matrix` | Matrix of ones |
| `diag(values) -> Matrix` | Diagonal matrix from a list of values |
| `mat_map(m, fn) -> Matrix` | Apply `fn` element-wise |

```biolang
# Example: PCA on a gene expression matrix
let expr = read_tsv("data/counts.tsv")
let m    = matrix_from_table(expr, ["ctrl_1", "ctrl_2", "treat_1"])
let decomp = svd(m)
println("Top 3 singular values: " + str(head(decomp.d, 3)))
```

---

## Math

Standard mathematical functions available for scoring, normalization, and
modeling.

| Builtin | Description |
|---|---|
| `abs(x) -> Num` | Absolute value |
| `ceil(x) -> Int` | Round up to nearest integer |
| `floor(x) -> Int` | Round down to nearest integer |
| `idiv(a, b) -> Int` | Divide two Ints, rounding toward zero: `idiv(7, 2)` is 3. `/` always gives a Float (`7 / 2` is 3.5) |
| `round(x, digits?) -> Float` | Round to `digits` decimal places (default: 0) |
| `sqrt(x) -> Float` | Square root |
| `log(x) -> Float` | Natural logarithm |
| `log2(x) -> Float` | Base-2 logarithm (common in fold-change analysis) |
| `log10(x) -> Float` | Base-10 logarithm |
| `exp(x) -> Float` | Euler's number raised to `x` |
| `pow(base, exp) -> Float` | Exponentiation |
| `sin(x) -> Float` | Sine |
| `cos(x) -> Float` | Cosine |
| `tan(x) -> Float` | Tangent |
| `ode_solve(fn, y0, t_span, dt?) -> List[Record]` | Numerical ODE integration (Runge-Kutta) |

```biolang
# Example: log2 fold-change between conditions
let control   = 12.5
let treatment = 50.0
let lfc = log2(treatment / control)
println("Log2 fold-change = " + str(lfc))
```

<!-- block-equivalents: book-builtins-log2 -->
<details>
<summary>The same in Python and R, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
import math

# Example: log2 fold-change between conditions
control = 12.5
treatment = 50.0
lfc = math.log2(treatment / control)
print("Log2 fold-change = " + str(lfc))
```

*R*

```r
# Example: log2 fold-change between conditions
control <- 12.5
treatment <- 50.0
lfc <- log2(treatment / control)
# BioLang writes a whole float with ".0"
print(paste0("Log2 fold-change = ", sprintf("%.1f", lfc)))
```

</details>
<!-- /block-equivalents -->

---

## String Operations

Text manipulation for parsing identifiers, annotations, and formatted output.

| Builtin | Description |
|---|---|
| `split(s, delim) -> List[Str]` | Split string on delimiter |
| `join(list, delim) -> Str` | Join list elements into a string |
| `trim(s) -> Str` | Strip leading and trailing whitespace |
| `upper(s) -> Str` | Convert to uppercase |
| `lower(s) -> Str` | Convert to lowercase |
| `starts_with(s, prefix) -> Bool` | True if `s` begins with `prefix` |
| `ends_with(s, suffix) -> Bool` | True if `s` ends with `suffix` |
| `replace(s, from, to) -> Str` | Replace all occurrences |
| `regex_match(s, pattern) -> Bool` | True if regex `pattern` matches |
| `format(template, ...args) -> Str` | Printf-style formatting |

BioLang also supports **f-strings** for inline interpolation. `{expr}` inserts a
value, `{expr:.3f}` formats it (`{n:>8}` right-aligns in 8 characters and
`{n:03}` pads with zeros, as in Python), and `\{` and `\}` are literal braces:

```biolang
# Example: parse a FASTA header
let header = ">sp|P12345|MYG_HUMAN Myoglobin OS=Homo sapiens"
let acc    = split(header, "|")[1]
println(f"Accession: {acc}")
println(f"GC: {gc_content(dna\"ATGC\"):.3f}")
println(f"\{acc\} is {acc}")    # {acc} is P12345
println(f"read_{7:03}")         # read_007
```

<!-- block-equivalents: book-builtins-fstrings -->
<details>
<summary>The same in BioPython and Bioconductor, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*BioPython*

```python
from Bio.Seq import Seq
from Bio.SeqUtils import gc_fraction

# Example: parse a FASTA header
header = ">sp|P12345|MYG_HUMAN Myoglobin OS=Homo sapiens"
acc = header.split("|")[1]
print(f"Accession: {acc}")
print(f"GC: {gc_fraction(Seq('ATGC')):.3f}")
print(f"{{acc}} is {acc}")    # {acc} is P12345
print(f"read_{7:03}")         # read_007
```

*Bioconductor*

```r
library(Biostrings)

# Example: parse a FASTA header
header <- ">sp|P12345|MYG_HUMAN Myoglobin OS=Homo sapiens"
# R counts from 1: BioLang's [1] is the second field
acc <- strsplit(header, "|", fixed = TRUE)[[1]][2]
print(sprintf("Accession: %s", acc))
print(sprintf("GC: %.3f", letterFrequency(DNAString("ATGC"), "GC", as.prob = TRUE)[[1]]))
print(sprintf("{acc} is %s", acc))
print(sprintf("read_%03d", 7L))
```

</details>
<!-- /block-equivalents -->

---

## Type Operations

Runtime type inspection and conversion -- useful for dynamic dispatch in
pipelines that handle mixed bio types.

| Builtin | Description |
|---|---|
| `type(val) -> Str` | Runtime type name as a string |
| `is_dna(val) -> Bool` | True if val is a DNA sequence |
| `is_rna(val) -> Bool` | True if val is an RNA sequence |
| `is_protein(val) -> Bool` | True if val is a protein sequence |
| `is_interval(val) -> Bool` | True if val is a genomic interval |
| `is_variant(val) -> Bool` | True if val is a variant record |
| `is_record(val) -> Bool` | True if val is a record |
| `is_list(val) -> Bool` | True if val is a list |
| `is_table(val) -> Bool` | True if val is a table |
| `is_nil(val) -> Bool` | True if val is nil |
| `is_int(val) -> Bool` | True if val is an integer |
| `is_float(val) -> Bool` | True if val is a float |
| `is_str(val) -> Bool` | True if val is a string |
| `is_bool(val) -> Bool` | True if val is a boolean |
| `into(val, target_type) -> Any` | Convert between compatible types |

```biolang
# Example: route processing based on sequence type
let seq = read_fasta("data/sequences.fasta") |> first() |> |r| r.seq
if is_dna(seq) then
  println("DNA, GC = " + str(gc_content(seq)))
else if is_protein(seq) then
  println("Protein, length = " + str(len(seq)))
```

<!-- block-equivalents: book-builtins-route -->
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
from Bio.SeqUtils import gc_fraction


# BioPython's Seq carries no alphabet, so tell the kind from the letters
def molecule_type(s):
    letters = set(str(s).upper())
    if letters <= set("ACGTN"):
        return "DNA"
    if letters <= set("ACGUN"):
        return "RNA"
    return "Protein"


# Example: route processing based on sequence type
seq = next(SeqIO.parse("data/sequences.fasta", "fasta")).seq
if molecule_type(seq) == "DNA":
    print("DNA, GC = " + str(gc_fraction(seq)))
elif molecule_type(seq) == "Protein":
    print("Protein, length = " + str(len(seq)))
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

# A number written as BioLang and Python write it: the shortest digits that
# read back as the same double
num <- function(x) {
  if (x == trunc(x)) return(sprintf("%.1f", x))
  for (d in 15:17) {
    s <- sprintf("%.*g", d, x)
    if (as.numeric(s) == x) return(s)
  }
}

# Example: route processing based on sequence type; readDNAStringSet reads
# DNA, readAAStringSet would read protein
seq <- readDNAStringSet("data/sequences.fasta")[[1]]
if (is(seq, "DNAString")) {
  cat("DNA, GC = ", num(letterFrequency(seq, "GC", as.prob = TRUE)[[1]]), "\n", sep = "")
} else if (is(seq, "AAString")) {
  cat("Protein, length = ", length(seq), "\n", sep = "")
}
```

</details>
<!-- /block-equivalents -->

---

## Bio APIs

Remote database queries for annotation enrichment. All API builtins are
async-aware and return structured records.

| Builtin | Description |
|---|---|
| `ncbi_search(db, query, max?) -> List[Str]` | Search NCBI Entrez databases (returns ID list) |
| `ncbi_gene(symbol, max?) -> Record or List[Str]` | Gene lookup: Record if single match, else ID list. A bare symbol is looked up as a current human gene symbol first; anything else is searched as written |
| `ncbi_sequence(acc) -> Str` | Fetch sequence by accession as FASTA text |
| `ensembl_gene(ensembl_id) -> Record` | Ensembl gene lookup by Ensembl ID |
| `ensembl_symbol(species, symbol) -> Record` | Ensembl gene lookup by species and symbol |
| `ensembl_vep(variants) -> List[Record]` | Variant Effect Predictor annotation |
| `uniprot_search(query, max?) -> List[Record]` | Search UniProt by keyword or accession |
| `uniprot_entry(acc) -> Record` | Full UniProt entry |
| `ucsc_sequence(genome, chrom, start, end) -> Dna` | Fetch genomic sequence from UCSC DAS |
| `kegg_get(entry) -> Record` | Retrieve a KEGG database entry |
| `kegg_find(db, query) -> List[Record]` | Search KEGG databases |
| `string_network(proteins, species) -> List[Record]` | STRING interactions: {protein_a, protein_b, score} |
| `pdb_entry(pdb_id) -> Record` | Fetch PDB structure metadata; `organism` is the source organism of the first polymer entity that has one |
| `reactome_pathways(gene, species?) -> List[Record]` | The lowest-level Reactome pathways a gene (symbol, UniProt accession or Ensembl gene ID) is in; species defaults to Homo sapiens. Empty for a gene with none |
| `go_term(go_id) -> Record` | Gene Ontology term details |
| `go_annotations(gene, limit?) -> List[Record]` | GO annotations for a UniProt accession, or for a human gene symbol, looked up as its reviewed UniProt entry; limit defaults to 25 |
| `cosmic_gene(symbol) -> Record` | COSMIC cancer gene census entry |
| `datasets_gene(symbol, taxon?) -> Record` | NCBI Datasets gene data |
| `biomart_query(dataset, attributes, filters?) -> Table` | BioMart query returning a table |
| `nfcore_list(sort_by?, limit?) -> List[Record]` | List nf-core pipelines |
| `nfcore_search(query, limit?) -> List[Record]` | Search nf-core pipelines by name/topic |
| `nfcore_info(name) -> Record` | Detailed nf-core pipeline metadata |
| `nfcore_releases(name) -> List[Record]` | Release history for an nf-core pipeline |
| `nfcore_params(name) -> Record` | Parameter schema for an nf-core pipeline |
| `biocontainers_search(query, limit?) -> List[Record]` | Search BioContainers registry |
| `biocontainers_popular(limit?) -> List[Record]` | Popular BioContainers tools |
| `biocontainers_info(tool) -> Record` | Detailed tool info with versions |
| `biocontainers_versions(tool) -> List[Record]` | All versions with container image URIs |
| `galaxy_search(query, limit?) -> List[Record]` | Search Galaxy ToolShed repositories |
| `galaxy_popular(limit?) -> List[Record]` | Popular Galaxy ToolShed tools |
| `galaxy_categories() -> List[Record]` | Galaxy ToolShed tool categories |
| `galaxy_tool(owner, name) -> Record` | Galaxy ToolShed repository details |
| `nf_parse(path) -> Record` | Parse a Nextflow .nf file into a structured Record |
| `nf_to_bl(record) -> Str` | Generate BioLang pipeline code from parsed Nextflow |
| `galaxy_to_bl(record) -> Str` | Generate BioLang pipeline code from Galaxy workflow |
| `api_endpoints() -> Record` | Show current API endpoint URLs |

```biolang
# requires: internet connection
# Example: annotate a gene list with pathway data
let genes = ["BRCA1", "TP53", "EGFR"]
genes |> each(|g| {
  let pathways = reactome_pathways(g)
  println(g + ": " + str(len(pathways)) + " pathways")
})
```

---

## Utility

General-purpose helpers for debugging, timing, unit conversion, and
serialization.

| Builtin | Description |
|---|---|
| `print(values...) -> Nil` | Print values separated by spaces, with no newline after them |
| `println(values...) -> Nil` | Print values separated by spaces, then a newline |
| `assert cond, msg?` | Abort with `msg` if `cond` is false |
| `sleep(ms) -> Nil` | Pause execution for `ms` milliseconds |
| `now() -> Str` | Current UTC time in ISO 8601 format |
| `timestamp() -> Int` | Current Unix timestamp in seconds; subtract two values to measure elapsed time |
| `bp(n) -> Int` | Identity; documents that `n` is in base pairs |
| `kb(n) -> Int` | Convert kilobases to base pairs (`n * 1000`) |
| `mb(n) -> Int` | Convert megabases to base pairs (`n * 1_000_000`) |
| `gb(n) -> Int` | Convert gigabases to base pairs (`n * 1_000_000_000`) |
| `json_stringify(val) -> Str` | Serialize any value to a JSON string; a Matrix becomes a list of its rows |
| `json_parse(s) -> Any` | Parse a JSON string into a BioLang value |
| `env(name) -> Str \| Nil` | Read an environment variable |
| `exit(code?) -> Never` | Terminate the process with an exit code (default: 0) |

```biolang
# Example: time a heavy operation
let t0 = timestamp()
let result = read_fasta("data/sequences.fasta")
  |> flat_map(|r| find_orfs(r.seq, 300))
println("Found " + str(len(result)) + " ORFs in " + str(timestamp() - t0) + "s")
```

---

## Single-Cell Analysis

Builtins for single-cell RNA-seq workflows. Higher-level operations are
available via the `singlecell`, `cellchat`, `spatial`, `velocity`,
`celltypes`, `multimodal`, and `grn` packages.

| Builtin | Arity | Description |
|---|---|---|
| `read_h5ad(path, {layers, raw, obsm}?)` | 1-2 | An AnnData `.h5ad` file: `matrix` (X, sparse or dense), `genes`, `barcodes`, `obs` and `var` tables with every column (categories as their labels, missing values as nil), `layers`, `obsm` and `raw`. Files anndata wrote before 0.7 (compound `obs` and `var`, as in CELLxGENE's pbmc3k example) read too. `read_anndata` reads a `.h5ad` file as well as a Zarr store |
| `read_10x_h5(path, {gene_column, gex_only, genome}?)` | 1-2 | A Cell Ranger `.h5` count matrix (version 2, or 3 and later) as `read_10x_sparse` reads a matrix folder. As scanpy does, Gene Expression features only, named by symbol, unless `gex_only: false` or `gene_column: 1`. `read_10x` and `read_10x_sparse` take a `.h5` file too |
| `lr_score(matrix, cell_labels, lr_pairs)` | 3 | Pairwise ligand-receptor scoring between clusters; a gene index outside the matrix is an error |
| `lr_aggregate(lr_scores, pathway_map)` | 2 | Pathway-level aggregation of LR scores |
| `spatial_neighbors(coords, k)` | 2 | 2-D k-NN adjacency from spatial coordinates |
| `spatial_moransi(expr_vec, spatial_adj)` | 2 | Moran's I spatial autocorrelation statistic; NaN when the values do not vary |
| `spatial_gearysc(expr_vec, spatial_adj)` | 2 | Geary's C over the same neighbours: below 1 neighbouring spots are alike, above 1 they differ (`spdep::geary`); NaN when the values do not vary |
| `reference_classify(query, ref_matrix, ref_labels)` | 3 | Cosine k-NN label transfer from a reference dataset. Both matrices are genes × cells (one column per cell) |
| `pseudobulk_aggregate(matrix, cell_labels, sample_labels)` | 3 | Sum cells×genes counts per (cluster, sample); rows are genes |
| `wnn_graph(matrix_a, matrix_b, k)` | 3 | Neighbour graph over two modalities (cells × dims each): k nearest cells by the average of the two distances. A simplification of Seurat WNN, which weights each cell's modalities separately |
| `velocity_estimate(spliced, unspliced)` | 2 | RNA velocity (β·u − s) per gene per cell. Both matrices are genes × cells |

```biolang
import "singlecell" as sc
import "cellchat"   as cc

let obj = sc.load("data/pbmc3k/filtered_gene_bc_matrices/hg19/")
  |> sc.filter_cells(200, 5000, 20.0)
  |> sc.normalize
  |> sc.variable_genes(2000)
  |> sc.neighbors(15)
  |> sc.cluster

let scores = cc.score(obj)
cc.top(scores, 20)
cc.senders(scores)
cc.pathways(scores) |> take(10)
```

---

## Variants & Population Genetics

Builtins for VCF-level variant analysis and population genetics statistics.
The `variants` and `popgen` packages provide higher-level workflows.

### Variant Parsing

| Builtin | Arity | Description |
|---|---|---|
| `vcf_parse(text)` | 1 | Parse VCF text into a table of variant records |
| `vcf_filter(variants, min_qual, pass_only?)` | 1-3 | Filter a parsed VCF table by minimum QUAL and optional `PASS` status |
| `titv_ratio(variants)` | 1 | Transition / transversion ratio over every ALT allele; inf or NaN when there are no transversions |
| `variant_summary(variants)` | 1 | Aggregate SNP, insertion, deletion, and MNV counts |
| `allele_freq(variants, field?)` | 1-2 | Extract an INFO allele-frequency field (default `AF`); nil where absent |

### Population Genetics

| Builtin | Arity | Description |
|---|---|---|
| `hwe_test(n_aa, n_ab, n_bb)` | 3 | Hardy-Weinberg chi-square test |
| `fst_weir_cockerham(pop1, pop2)` | 2 | Weir-Cockerham Fst from matching `[n_ref, n_total]` rows |
| `tajima_d(site_differences, n_sequences)` | 2 | Tajima's D neutrality test statistic |
| `ld_r2(geno_a, geno_b)` | 2 | Linkage disequilibrium r² between two variants |
| `allele_freq_spectrum(counts, n_sequences?)` | 1-2 | Folded site frequency spectrum |
| `nucleotide_diversity(geno_matrix)` | 1 | Nucleotide diversity (π) across sites |

```biolang
import "variants" as vcf
import "popgen"   as pg

let pass = vcf.load_filtered("results/calls.vcf", 30.0, true)
vcf.summary(pass)
vcf.titv(pass)

pg.hwe(360, 480, 160)
pg.fst([45, 12, 89], [78, 5, 92], 200, 200)
pg.tajima(15, 20, 1000)
```

---

## Bulk RNA-seq

Builtins for loading and normalising bulk RNA-seq quantification output.

| Builtin | Arity | Description |
|---|---|---|
| `parse_salmon(quant_sf)` | 1 | Parse Salmon `quant.sf` text into a gene expression table |
| `parse_featurecounts(counts_txt)` | 1 | Parse featureCounts output into a counts table |
| `size_factors(count_matrix)` | 1 | DESeq2-style median-ratio size factors |
| `filter_low_counts(count_matrix, min_count, min_samples)` | 3 | Remove genes with fewer than `min_count` in `min_samples` samples |
| `tpm_matrix(count_matrix, gene_lengths)` | 2 | Convert raw counts to TPM |
| `sample_correlation(count_matrix)` | 1 | Pairwise Pearson correlation between samples |

```biolang
import "rnaseq"       as rna
import "differential" as de

let counts = rna.from_featurecounts("results/counts.txt")
let counts = rna.filter_genes(counts, 10, 3)
let norm   = rna.normalize_sf(counts)

let conditions = ["ctrl", "ctrl", "ctrl", "treated", "treated", "treated"]
let results = de.de_welch(norm, [0, 1, 2], [3, 4, 5])
results |> filter(|r| r.padj <= 0.05 && abs(r.log2fc) >= 1.0)
```

### Differential expression

`nb_fit` models raw counts with a negative binomial distribution for any
design `model_matrix` can write, sharing information between genes as Love,
Huber & Anders (2014) describe. `gene_lm_fit` does the same for log values
with the moderated variances of Smyth (2004). The `differential` package puts
the steps together in `rnaseq_de` and `moderated_de`.

| Builtin | Arity | Description |
|---|---|---|
| `nb_fit(counts, design, options?)` | 2-3 | Fit every gene: `genes` (mean, dispersions, outliers), `coefficients`, `standard_errors`, `size_factors`, `trend`. Options `size_factors`, `trend` (`"parametric"`, `"mean"`), `dispersions`, `replace_outliers`, `gene_col` |
| `nb_test(fit, contrast, options?)` | 2-3 | Wald test: `results` with `log2fc`, `se`, `stat`, `pvalue`, `padj`, `status`. Options `threshold`, `alternative`, `alpha`, `filter`, `cooks` |
| `nb_shrink(fit, coefficient, options?)` | 2-3 | Shrunken fold changes with `posterior_sd`, `lfsr`, `svalue`. Options `prior` (`"cauchy"`, `"normal"`), `scale` |
| `vst(counts_or_fit, options?)` | 1-2 | Variance-stabilised log2 counts for PCA and heatmaps |
| `tmm_factors(counts, options?)` | 1-2 | TMM scaling factors (Robinson & Oshlack 2010) |
| `gene_lm_fit(log_expr, design, options?)` | 2-3 | Linear model of every gene with moderated variances. Option `gene_col` |
| `gene_lm_test(fit, contrast)` | 2 | Moderated t test; a list of contrasts gives an F test |

A contrast is the name of a coefficient, `{factor: "group", level: "b",
versus: "a"}` for one category against another (the reference, when `versus` is
left out), weights `{coefficient: weight}`, or a list of weights. `"~ group"`
and `"~ 0 + group"` give the same comparison. When the factor interacts with
another variable, the comparison holds where that variable is at its reference,
or 0, and the result's `contrast` says so. `nb_shrink` needs a design with an
intercept, where differences from the reference are coefficients.

The genes of a table are named by its one column of text. When they are
numbers, such as Entrez identifiers, name the column: `{gene_col: "entrez"}`. A
column of whole numbers with a name like an identifier's is refused otherwise,
as it would be taken for a sample.

With two or three samples a group, the share of false discoveries runs above
the one asked for, as it does with DESeq2: there is little to judge a gene's
spread by. Five or more samples a group bring it to about what was asked, and a
`threshold` on the fold change leaves out most of the doubtful genes.

```biolang
let samples = table({
  sample: ["s1", "s2", "s3", "s4", "s5", "s6"],
  group: ["control", "control", "control", "treated", "treated", "treated"]
})
let counts = table({
  gene: ["A", "B", "C", "D", "E", "F"],
  s1: [52, 110, 300, 18, 75, 940], s2: [47, 98, 341, 25, 66, 1010], s3: [61, 121, 288, 12, 81, 890],
  s4: [210, 105, 310, 20, 70, 1005], s5: [188, 117, 295, 15, 88, 930], s6: [240, 99, 322, 27, 69, 980]
})
let fit = nb_fit(counts, model_matrix(samples, "~ group", {rows: "sample"}), {trend: "mean"})
let test = nb_test(fit, "grouptreated")
println(test.results.gene[0], round(test.results.log2fc[0], 1))
println(test.summary.significant)
```

Where this differs from the packages:

- Dispersions are the peak of the published likelihood found from the
  published starting value. DESeq2's own search stops earlier for many genes,
  so its dispersions, trend and p-values differ a little from these. Given the
  same dispersions, fold changes, standard errors, p-values, the filter and
  the adjusted p-values are the same.
- Genes with an outlying count are nearly always the ones DESeq2 finds. The
  paper does not say how the dispersion behind Cook's distances is kept from
  being inflated by the outlier itself, so that was worked out from the
  distances DESeq2 gives: the largest trimmed variance of the groups, and a
  dispersion of at least 0.04. In 16 simulated designs (groups of 3, 4, 5 and
  8, two or three groups, with and without a batch) 982 of the 984 genes
  DESeq2 left without a p-value were left without one here, and no others;
  the two were within 0.3% of the cut-off.
- In a design with more terms than the compared factor, a gene with no counts
  in either of the two compared groups has a small fold change with a very
  large standard error, where DESeq2 gives exactly 0 and p = 1.
- Outliers are looked for in groups of three or more samples with the same row
  of the design, so never with a numeric covariate that differs between all
  samples.
- `regularised log`, likelihood-ratio tests and `voom` weights are not here.

---

## Phylogenetics

Builtins for reading, changing, comparing and building trees. A tree is the
table of `nw_parse`; every function below also takes Newick text or the result
of `neighbor_joining`, except `tree_leaves` and `tree_mrca`, which take the
table.

| Builtin | Arity | Description |
|---|---|---|
| `nw_parse(newick)` | 1 | Tree table of Newick text: node, parent, label, branch_length |
| `to_newick(tree)` | 1 | Newick text of a tree |
| `nexus_trees(text)` | 1 | Every tree of a Nexus file: name, rooted, newick |
| `nexus_tree(text)` | 1 | The first of them, as Newick text |
| `to_nexus(trees, options?)` | 1-2 | Nexus text of one or more trees |
| `tree_leaves(tree)` | 1 | List all leaf names in the tree |
| `tree_mrca(tree, tips)` | 2 | Node number of the most recent common ancestor, as in ape |
| `tree_reroot(tree, outgroup, options?)` | 2-3 | Root between the outgroup and the other tips |
| `tree_midpoint_root(tree)` | 1 | Root half way between the two tips furthest apart |
| `tree_prune(tree, tips, options?)` | 2-3 | Remove tips, or `{keep: true}` keep only them |
| `tree_ladderize(tree, options?)` | 1-2 | Order branches by the number of tips |
| `robinson_foulds(a, b, options?)` | 2-3 | Distance between two trees |
| `patristic_distance(tree, a, b)` | 3 | Sum of branch lengths between two tips |
| `nw_to_distance_matrix(tree)` | 1 | All-pairs patristic distance matrix |
| `distance_matrix(alignment, {model}?)` | 1-2 | Distances between aligned sequences |
| `neighbor_joining(alignment, {model}?)` | 1-2 | Tree of an alignment, or of a distance matrix |
| `upgma(leaves, dist_matrix)` | 2 | UPGMA tree reconstruction from a distance matrix |

From an alignment to a rooted tree:

```biolang
let alignment = {
  names: ["human", "chimp", "gorilla", "mouse"],
  sequences: ["ACGTACGTACGTACGTACGT", "ACGTACGTACGTACGTACGA",
              "ACGTACGTACGAACGTACCA", "TCGAACGTTCGAACTTACCA"]
}
let tree = neighbor_joining(alignment, {model: "k80"}) |> tree_reroot("mouse") |> tree_ladderize()
println(to_newick(tree))
let other = "((human,gorilla),chimp,mouse);"
let apart = robinson_foulds(tree, other)
println(apart.distance, apart.only_first)
```

Inner names that are all numbers are taken for support values, which belong to
branches: when the root moves they stay with the groups they support. A
negative branch that neighbour joining finds is set to 0. Rooting, pruning and
tree distances were compared with ape and phangorn on trees of 5 to 65 tips,
and distances and trees from an alignment with ape's.

```biolang
import "phylo" as ph

let tree = ph.load("data/sarscov2_sequences.nwk")
ph.n_leaves(tree)
ph.distance(tree, "Alpha", "Delta")

let dmat    = ph.distance_matrix(tree)
let rebuilt = ph.build_upgma(ph.leaves(tree), dmat)
```

---

## ChIP-seq / ATAC-seq

Builtins for peak-level quality control and consensus peak generation.

| Builtin | Arity | Description |
|---|---|---|
| `merge_peaks(peaks)` | 1 | Merge overlapping NarrowPeak records |
| `consensus_peaks(peak_lists, min_samples)` | 2 | Peaks present in at least `min_samples` replicates |
| `frip_score(reads_in_peaks, total_reads)` | 2 | Fraction of Reads In Peaks quality metric |
| `tss_enrichment(peaks, tss_sites)` | 2 | TSS enrichment score for ATAC QC: mean signal at the centre over mean signal at the flanks |
| `peak_annotation(peaks, annotations)` | 2 | Annotate peaks with nearest genomic features |

```biolang
import "chipseq" as cs

let ctrl    = cs.load_narrowpeak("results/ctrl_peaks.narrowPeak")
let treated = cs.load_narrowpeak("results/treated_peaks.narrowPeak")

cs.qc_report(ctrl, 320000, 25000000)

let consensus = cs.consensus([cs.merge(ctrl), cs.merge(treated)], 2)
cs.n_peaks(consensus)
```

---

## Microbiome

Builtins for alpha/beta diversity, rarefaction, and taxonomic composition.

| Builtin | Arity | Description |
|---|---|---|
| `alpha_diversity(count_vec, method)` | 2 | Shannon, Simpson, or Chao1 alpha diversity |
| `beta_diversity(matrix_a, matrix_b, method)` | 3 | Bray-Curtis or Jaccard beta diversity |
| `rarefaction(count_vec, depth)` | 2 | Subsample counts to `depth` without replacement |
| `relative_abundance(count_vec)` | 1 | Fractional abundances (sums to 1.0) |
| `taxonomic_collapse(otu_table, taxonomy, level)` | 3 | Aggregate OTU counts at a given taxonomic rank |

```biolang
import "microbiome" as mb

let otus = read_csv("data/feature_table.tsv")
mb.alpha_table(otus, "shannon")

let rarefied = mb.rarefy_matrix(otus, 5000)
mb.beta(rarefied, "bray_curtis")

let taxonomy = read_csv("data/taxonomy.tsv")
mb.top_taxa(taxonomy, 10, "genus")
```

---

## Statistics (Extended)

Higher-level statistical testing beyond the core `ttest`, `chi_square`, and
`p_adjust` builtins. The `statistics` package wraps these with convenient
defaults.

| Builtin | Arity | Description |
|---|---|---|
| `bh_adjust(p_values)` | 1 | Benjamini-Hochberg FDR correction, order preserved |
| `bonferroni_adjust(p_values)` | 1 | Bonferroni correction, clamped to 1.0 |
| `fisher_exact(a, b, c, d, options?)` | 4-5 | Two-sided Fisher's exact test; returns p-value, labelled sample odds ratio, and confidence interval. |
| `chi_square(observed, expected)` | 2 | Chi-squared goodness-of-fit; returns `{statistic, df, p_value}` |
| `permutation_test(a, b, n)` | 3 | Permutation test with `n` shuffles; returns p-value |
| `bootstrap_ci(values, n, conf)` | 3 | Percentile bootstrap CI; returns `{mean, lower, upper, std_err}` |
| `genomic_inflation(p_values)` | 1 | Genomic inflation factor λ from GWAS p-values |
| `pearson_correlation(x, y)` | 2 | Pearson r; NaN when either input does not vary |

### Model formulas

`lm`, `glm` and `model_matrix` read a formula the way R does, as text
(`"y ~ x + group"`) or as a literal (`~y ~ x + group`). The two forms take the
same things.

| Term | Meaning |
|---|---|
| `x` | A numeric column as it is. A text column, or one declared with `set_measure(t, col, "nominal")`, is categories: one coefficient for each but the first, which is the reference |
| `factor(x)` | A column of codes as categories |
| `a:b` | The interaction of two columns |
| `a * b` | `a + b + a:b` |
| `a / b` | `a + a:b` |
| `- 1` or `0 +` | No intercept |
| `.` | Every column but the outcome (text form) |

`{reference: {group: "control"}}` names the category the others are compared
with. Anything else, such as `log(x)`, is an error: add the values as a column
and name the column. A term is never left out of the model without saying so.

| Builtin | Arity | Description |
|---|---|---|
| `lm(formula, table, options?)` | 2-3 | Least squares: `terms`, `coefficients`, `std_errors`, `t_values`, `p_values`, `r_squared`, `adj_r_squared`, `f_statistic`, `f_p_value` and `references` |
| `glm(formula, table, family_or_options?)` | 2-3 | Generalised linear model: `binomial`, `gaussian`, `poisson`, `quasipoisson` or `negative_binomial` |
| `model_matrix(table, formula, options?)` | 2-3 | The design matrix of `"~ batch + group"`, columns named as R names them. `{rows: "sample"}` names the rows |

```biolang
let plants = table({
  height: [20.1, 22.4, 25.3, 27.9, 19.2, 24.8],
  light: ["low", "low", "high", "high", "low", "high"],
  water: [1, 2, 1, 2, 1, 2]
})
let fit = lm("height ~ light + factor(water)", plants, {reference: {light: "low"}})
println(fit.terms)         # [(Intercept), lighthigh, factor(water)2]
println(fit.references)    # {light: low, factor(water): 1}
```

### Mixed-effects models

Fitted as lme4 fits them and checked against lme4 and lmerTest on lme4's own
example data. Write the formula as text: `(1 | g)` is a random intercept for
each level of `g`, `(x | g)` correlated intercepts and slopes, `(x || g)`
uncorrelated ones, `(1 | site/subject)` subjects nested in sites, and
`(1 | a) + (1 | b)` crossed groupings. Coded categories need
`set_measure(t, col, "nominal")`, as for `glm`.

| Builtin | Arity | Description |
|---|---|---|
| `lmer(formula, table, options?)` | 2-3 | Linear mixed model by REML (`{reml: false}` for ML): fixed effects with Satterthwaite degrees of freedom and p-values as lmerTest gives them, variance components, correlations, conditional modes (`random_effects`), `sigma`, log-likelihood, AIC, BIC, `singular` |
| `glmer(formula, table, family_or_options?)` | 2-3 | Generalised linear mixed model by the Laplace approximation, `binomial` (0/1, or `cbind(successes, failures)`, failures also as `trials - successes`) or `poisson`: Wald z tests, odds or rate ratios, variance components, conditional modes |

### Distributions

`d` is the density (or probability of a count), `p` the probability of a value
at or below `x`, `q` the value below which probability `p` falls. Arguments are
in R's order, and every function is checked against R.

| Builtin | Arity | Description |
|---|---|---|
| `dt(x, df)` | 2 | Student's t density (`pt`, `qt` are above) |
| `dchisq(x, df)`, `pchisq(x, df)`, `qchisq(p, df)` | 2 | Chi-square; `df` need not be whole |
| `df(x, df1, df2)`, `pf(x, df1, df2)`, `qf(p, df1, df2)` | 3 | F distribution |
| `dgamma(x, shape, rate?)`, `pgamma`, `qgamma` | 2-3 | Gamma; `rate` defaults to 1 |
| `dbeta(x, a, b)`, `pbeta`, `qbeta` | 3 | Beta |
| `dlnorm(x, meanlog?, sdlog?)`, `plnorm`, `qlnorm` | 1-3 | Log-normal; defaults 0 and 1 |
| `dweibull(x, shape, scale?)`, `pweibull`, `qweibull` | 2-3 | Weibull; `scale` defaults to 1 |
| `qexp(p, rate?)`, `qunif(p, min?, max?)` | 1-3 | Quantiles to go with `pexp` and `punif` |
| `dgeom(k, prob)`, `pgeom(k, prob)` | 2 | Geometric: failures before the first success |
| `dnbinom(k, size, prob)`, `pnbinom(k, size, prob)` | 3 | Negative binomial: failures before `size` successes |
| `dhyper(x, m, n, k)`, `phyper(x, m, n, k)` | 4 | Hypergeometric: `x` marked items in `k` draws from `m` marked and `n` unmarked |
| `qbinom(p, size, prob)`, `qpois(p, lambda)` | 2-3 | Smallest count whose cumulative probability reaches `p` |
| `runif(n, min?, max?)`, `rexp(n, rate?)`, `rgamma(n, shape, rate?)`, `rbeta(n, a, b)`, `rchisq(n, df)`, `rlnorm(n, meanlog?, sdlog?)`, `rweibull(n, shape, scale?)` | 1-3 | `n` random draws, from the generator `set_seed` seeds. The stream is BioLang's own, not R's |
| `fit_distribution(x, name)` | 2 | Maximum-likelihood fit of `"normal"`, `"lognormal"`, `"exponential"`, `"gamma"`, `"weibull"` or `"poisson"`: `{distribution, parameters, log_likelihood, aic, bic, n}` |

### Power and sample size

Each takes an options record holding the quantity you know: give `power` to
get the size needed, or the size to get the power. `alpha` defaults to 0.05
(two-sided). Every function is checked against the R package named.

| Builtin | Arity | Description |
|---|---|---|
| `power_t_test(d, alpha?, power?, {n})` | 1-4 | Two-sample t-test, n per group (R `power.t.test`) |
| `power_prop_test(p1, p2, {n \| power})` | 3 | Two proportions, n per group (R `power.prop.test`) |
| `power_anova(k, f, {n \| power})` | 3 | One-way ANOVA with `k` equal groups and Cohen's `f`, n per group (`pwr::pwr.anova.test`) |
| `power_survival(hr, {power \| events \| n_treatment, n_control})` | 2 | Log-rank comparison of two arms: the events needed, by Schoenfeld or `method: "freedman"` (`powerSurvEpi`). `p_event` (one probability, or `[treatment, control]`) turns events into subjects per arm; `ratio` is treatment:control |
| `power_cluster(delta, sd, m, icc, {power \| clusters})` | 5 | Cluster randomised trial comparing means, with clusters of size `m`: clusters per arm after the design effect `1 + (m - 1) * icc`, as `CRTSize::n4means`; `ratio` splits them unequally |

```biolang
let trial = power_survival(0.7, {power: 0.8, p_event: [0.25, 0.35]})
println(f"{trial.events} events: {trial.n_treatment} + {trial.n_control} patients")
```

<!-- block-equivalents: book-builtins-power-survival -->
<details>
<summary>The same in Python and R, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
import math
from scipy.stats import norm

# Schoenfeld: events needed for a log-rank test of hazard ratio 0.7, two-sided
# alpha 0.05, power 0.8, 1:1 allocation
hr, alpha, power = 0.7, 0.05, 0.8
p_treatment, p_control = 0.25, 0.35
z = norm.ppf(1 - alpha / 2) + norm.ppf(power)
events_raw = z ** 2 * (1 + 1) ** 2 / math.log(hr) ** 2
events = math.ceil(events_raw)
# Subjects per arm: the events over the arms' event probabilities
n_treatment = math.ceil(events_raw / (p_treatment + p_control))
n_control = math.ceil(events_raw / (p_treatment + p_control))
print(f"{events} events: {n_treatment} + {n_control} patients")
```

*R*

```r
# Schoenfeld: events needed for a log-rank test of hazard ratio 0.7, two-sided
# alpha 0.05, power 0.8, 1:1 allocation
hr <- 0.7; alpha <- 0.05; power <- 0.8
p_treatment <- 0.25; p_control <- 0.35
z <- qnorm(1 - alpha / 2) + qnorm(power)
events_raw <- z^2 * (1 + 1)^2 / log(hr)^2
events <- ceiling(events_raw)
# Subjects per arm: the events over the arms' event probabilities
n_treatment <- ceiling(events_raw / (p_treatment + p_control))
n_control <- ceiling(events_raw / (p_treatment + p_control))
print(sprintf("%d events: %d + %d patients", events, n_treatment, n_control))
```

</details>
<!-- /block-equivalents -->

### Robust summaries

| Builtin | Arity | Description |
|---|---|---|
| `mad(x, constant?)` | 1-2 | Median absolute deviation times `constant` (default 1.4826, as in R; pass 1 for the raw value) |
| `iqr(x)` | 1 | Interquartile range, `quantile(x, 0.75) - quantile(x, 0.25)` |
| `trimmed_mean(x, trim)` | 2 | Mean after dropping the fraction `trim` (0 to 0.5) from each end |
| `winsorize(x, trim)` | 2 | The values with that fraction at each end pulled in to the nearest kept value |
| `geometric_mean(x)`, `harmonic_mean(x)` | 1 | Defined for positive values only |
| `cv(x)` | 1 | Coefficient of variation, SD / mean |
| `skewness(x, type?)`, `kurtosis(x, type?)` | 1-2 | Skewness and excess kurtosis. Type 2 (default) is the adjusted estimator of SAS, SPSS and Excel; 1 is the plain moment ratio; 3 is R's `e1071` default |

### More tests

Each returns a Record with `statistic`, `p_value` and `method`.

| Builtin | Arity | Description |
|---|---|---|
| `mcnemar_test(table, correct?)` | 1-2 | Paired yes/no outcomes from a 2 x 2 table of counts; continuity correction on by default |
| `levene_test(groups, center?)` | 1-2 | Equal spread across groups; `"median"` (Brown-Forsythe, default) or `"mean"`. Also `df1`, `df2` |
| `bartlett_test(groups)` | 1 | Equal variances across groups, assuming normal data. Also `df` |
| `friedman_test(matrix)` | 1 | Rank test for repeated measures: rows are subjects, columns conditions. Also `df`, `rank_sums` |
| `shapiro_wilk(x)` | 1 | Shapiro-Wilk normality test (Royston's algorithm), 3 to 5000 values |

### Classification and multivariate

| Builtin | Arity | Description |
|---|---|---|
| `confusion_matrix(actual, predicted)` | 2 | `{labels, matrix, accuracy, kappa, per_class, n}`; `per_class` has precision, recall, F1 and support |
| `mahalanobis(points, center?, cov?)` | 1-3 | Squared Mahalanobis distance of each row; centre and covariance default to the data's own |
| `hotelling_t2(a, b)` | 2 | Two-sample Hotelling T-squared: `{t2, f, df1, df2, p_value, mean_difference}` |
| `cmdscale(distances, k?)` | 1-2 | Classical multidimensional scaling: `{points, eigenvalues, fit}`; `k` defaults to 2 |
| `lda(points, labels, priors?)` | 2-3 | Linear discriminant analysis: `{classes, priors, means, covariance, predicted, posterior, accuracy}`. Priors default to the class shares |
| `lda_predict(model, points)` | 2 | Classify new rows with a fitted `lda`: `{predicted, posterior}` |
| `kfold(n, k)` | 2 | Row indices for k-fold cross-validation: a list of `{fold, train, test}`; row `i` is held out in fold `i mod k` |
| `aic(log_likelihood, k)`, `bic(log_likelihood, k, n)` | 2-3 | Information criteria from a log-likelihood and its number of parameters |

```biolang
import "statistics" as stat

let p_values = [0.001, 0.005, 0.01, 0.05, 0.1, 0.5, 0.9]
let adj_bh   = stat.bh(p_values)
stat.significant(adj_bh, 0.05)
stat.inflation(p_values)

let group_a = [2.1, 2.3, 1.9, 2.5, 2.2]
let group_b = [3.1, 2.8, 3.4, 2.9, 3.2]
stat.permtest(group_a, group_b, 10000)
```

---

## Medical Coding

Rules only, nothing to download: the ICD-10 code lists are those of Quan et
al. (2005), and every 3- and 4-character code gives the same conditions as
R's `comorbidity` package. Codes are matched on their undotted, upper-case
form, so ICD-10-CM's longer codes count under the category they extend.
ICD-9 codes are not handled.

| Builtin | Arity | Description |
|---|---|---|
| `icd_normalize(code, {dot}?)` | 1-2 | `"e119 "` becomes `"E11.9"` (`{dot: false}` gives `"E119"`); nil when the code is not ICD-10 |
| `icd_chapter(code)` | 1 | `{chapter, roman, title, range}` for WHO ICD-10 and ICD-10-CM; nil outside every chapter |
| `icd_match(code, patterns)` | 2 | True when the code falls under a prefix (`"E11"`) or a range (`"I20-I25"`, `"E11.0-E11.5"`) |
| `charlson_index(codes \| table, options?)` | 1-2 | Charlson comorbidities and score; `weights` `"charlson"` (default), `"quan"` (2011) or `"none"` |
| `elixhauser_index(codes \| table, options?)` | 1-2 | The 31 Elixhauser comorbidities, scored with van Walraven weights (`"vw"`, default) or `"none"` |
| `atc_level(code, level)` | 2 | An ATC code cut to level 1-5: `"N02BE01"` gives `"N"`, `"N02"`, `"N02B"`, `"N02BE"`, `"N02BE01"` |

Each takes one code or a list of codes. The index functions take one
patient's codes, giving `{score, conditions, ...}`, or a long table with one
row per diagnosis, giving one row per patient with a 0/1 column for each
condition (named as in R's `comorbidity`) and the score. The table's columns
default to `id` and `code`; set them with `{id: "patient", code: "dx"}`. With
`hierarchy` on (the default), a milder form is dropped when the severe form
is present: uncomplicated diabetes under complicated, and likewise for liver
disease, cancer under metastatic cancer, and hypertension.

```biolang
let dx = table({patient: [1, 1, 2], code: ["I21.4", "E11.22", "C78.00"]})
charlson_index(dx, {id: "patient"}) |> select("patient", "score")
```

## RT-qPCR

Builtins for ΔCt/ΔΔCt analysis, standard-curve efficiency, and geNorm
reference gene selection.

| Builtin | Arity | Description |
|---|---|---|
| `delta_ct(sample_ct, ref_ct)` | 2 | ΔCt = sample_ct − reference_ct |
| `delta_delta_ct(sample_dct, control_dct)` | 2 | Fold change = 2^(−ΔΔCt) |
| `pcr_efficiency(cts, log_dilutions)` | 2 | Efficiency from standard curve; returns `{efficiency, slope}` |
| `reference_normalize(ct_table, ref_indices)` | 2 | Per-sample normalization using reference gene mean |
| `genorm_stability(ct_table, ref_indices)` | 2 | geNorm M: mean standard deviation of the Ct differences with each other reference gene |

```biolang
import "qpcr" as qpcr

let standard_cts  = [15.2, 18.5, 21.8, 25.1, 28.4]
let log_dilutions = [0.0, -1.0, -2.0, -3.0, -4.0]
qpcr.efficiency(standard_cts, log_dilutions)

let dct         = qpcr.dct(28.5, 22.0)
let fold_change = qpcr.ddct(dct, 6.2)
```

---

## Proteomics

Builtins for MaxQuant LFQ data: loading, normalization, imputation, and
differential abundance.

| Builtin | Arity | Description |
|---|---|---|
| `load_maxquant(text)` | 1 | Parse MaxQuant `proteinGroups.txt` into a matrix; contaminants, reverse hits and site-only identifications are left out |
| `log2_transform(matrix)` | 1 | Log2-transform all intensity values |
| `quantile_normalize(matrix)` | 1 | Quantile normalization across samples |
| `impute_minvalue(matrix, percentile)` | 2 | Impute missing values with a low-percentile constant |
| `protein_ttest(matrix, group_a, group_b, logged?)` | 3-4 | Per-protein two-sample t-test; returns `{log2fc, p_value}`. Pass `true` when the intensities are already log2 |
| `volcano_data(test_result, fc, p)` | 3 | Classify each protein as up/down/unchanged |

```biolang
import "proteomics" as prot

let mat  = prot.full_pipeline("data/proteinGroups.txt")
let de   = prot.ttest(mat, [0, 1, 2], [3, 4, 5])
let hits = prot.significant(de, 1.0, 0.05)
prot.volcano(de, 1.0, 0.05)
```

---

## DNA Methylation

Builtins for RRBS/EPIC array data: beta/M-value conversion, DMR calling,
CpG density, and epigenetic clocks.

| Builtin | Arity | Description |
|---|---|---|
| `beta_to_mvalue(beta_vec)` | 1 | Convert β values to M-values (logit) |
| `mvalue_to_beta(m_vec)` | 1 | Convert M-values back to β (inverse logit) |
| `dmr_find(beta_matrix, group_a, group_b, min_delta, min_cpgs)` | 5 | Find differentially methylated regions |
| `cpg_density(positions, window)` | 2 | CpG density per window of base pairs |
| `epigenetic_age(betas, cpg_ids)` | 2 | Not available: raises an error, since no published clock's coefficients ship with BioLang |
| `differential_methylation(beta_matrix, group_a, group_b)` | 3 | Site-level ΔBeta and p-value for each CpG |

```biolang
import "methylation" as meth

# let m_matrix = beta_matrix |> rows |> map(fn(r) -> meth.to_mvalue(r))
# let dmrs = meth.find_dmrs(beta_matrix, [0,1,2,3,4], [5,6,7,8,9])
# let diff = meth.diff_cpgs(beta_matrix, [0,1,2], [3,4,5])
# meth.significant_cpgs(diff, 0.15, 0.05)

let positions = [100, 120, 145, 300, 320, 340, 360]
meth.density(positions, 200)
```

---

## Protein Structure

Builtins that read PDB and mmCIF files, superpose structures, measure torsion
angles and solvent-accessible surface, and find contacts and secondary structure.

| Builtin | Arity | Description |
|---|---|---|
| `read_structure(path, options?)` | 1-2 | A PDB or mmCIF file, plain or gzipped, as a table of atoms: `record, serial, atom, resname, chain, resseq, x, y, z, bfactor, element` |
| `pdb_parse(text, options?)` | 1-2 | The same from PDB text |
| `mmcif_parse(text, options?)` | 1-2 | The same from mmCIF text |
| `torsion_angles(atoms)` | 1 | `phi`, `psi`, `omega` and `chi1` to `chi5` in degrees per residue |
| `dihedral(a, b, c, d)` | 4 | The dihedral angle of four points, in degrees |
| `solvent_accessibility(atoms, options?)` | 1-2 | Solvent-accessible surface per residue or atom: `sasa` in Å², and `relative` |
| `plddt(atoms)` | 1 | AlphaFold's confidence per residue, with its band |
| `superpose(mobile, target, {pair}?)` | 2-3 | The rotation and translation that bring one set of points nearest to another, and the RMSD left |
| `transform_coords(points, transform)` | 2 | Points or a structure table moved by such a result |
| `rmsd(coords_a, coords_b)` | 2 | Optimal Kabsch RMSD between two Cα coordinate sets |
| `contact_map(coords, dist)` | 2 | Table `i, j, distance` of the pairs of points within `dist` Å |
| `secondary_structure(coords)` | 1 | H (helix), E (strand) or C (coil) per residue, from CA–CA distances to residues i+2, i+3 and i+4. An approximation, not DSSP |
| `backbone_angles(atoms)` | 1 | `chain, resseq, phi, psi` in file order, NaN at chain ends and gaps |

A file may hold an atom more than once. The options of the readers say what to
keep:

| Option | Values |
|---|---|
| `model` | A model's number, or `"all"`. The first when not given |
| `altloc` | `"first"` (the default): location A of a residue, or its first without an A. `"highest"`: the one with the most occupancy. A letter, or `"all"` |
| `details` | `true` adds the columns `icode`, `altloc`, `occupancy` and `model`. On when `model` or `altloc` is `"all"` |
| `names` | For mmCIF: `"author"` (the default) has the chains, numbers and names of the PDB file, `"archive"` those of the archive (`label_`) |

A residue keeps to one location, as two can be two kinds of residue.

`solvent_accessibility` rolls a probe of 1.4 Å over the atoms (Shrake and Rupley
1973) with Bondi's radii. It leaves out water, hydrogens and the other HETATM
atoms unless `hetero` or `hydrogens` is true. `relative` is the share of the most
surface that residue shows in a Gly-X-Gly peptide (Tien and others 2013). An
element without a radius, such as iron, needs one in `{radii: {FE: 1.5}}`.
Against Biopython 1.87 with the same number of test points, the atoms of five
structures were within 0.04 Å², one test point.

The B-factor column of an AlphaFold model holds its confidence (pLDDT), from 0 to
100, where more is better. `plddt` reads it. In an experimental structure the
column holds B factors, where less is better.

```text
let model = read_structure("AF-P69905-F1-model_v6.cif")
let found = read_structure("4hhb.cif") |> filter(|a| a.chain == "A")
let sure = plddt(model) |> filter(|r| r.plddt >= 70)
let fit = superpose(model, found, {pair: "residue"})
fit.rmsd
let moved = transform_coords(model, fit)
```

```biolang
import "structure" as st

let pred    = st.load("data/alphafold_prediction.pdb")
let exp     = st.load("data/experimental.pdb")
let pred_ca = st.ca_atoms(pred)
let exp_ca  = st.ca_atoms(exp)

st.rmsd(pred_ca, exp_ca)
st.ss_composition(pred_ca)
st.contacts(pred_ca, 8.0)
```

---

## Biological Networks

Builtins for protein-protein interaction network analysis: centrality,
shortest paths, connected components, and disease module enrichment.

| Builtin | Arity | Description |
|---|---|---|
| `load_ppi(text)` | 1 | Parse STRING TSV edge list into a table of `{source, target, score}` |
| `degree_centrality(edges)` | 1 | Degree (number of neighbours) for every node |
| `betweenness_centrality(edges)` | 1 | Brandes BFS betweenness for every node |
| `shortest_path(edges, src, tgt)` | 3 | BFS shortest path between two nodes |
| `connected_components(edges)` | 1 | Union-Find component labels for every node |
| `network_enrichment(gene_list, edges, bg_size)` | 3 | Hypergeometric enrichment of a gene set in the network |

```biolang
import "network" as net

let ppi = net.load_string("data/9606.protein.links.v12.0.txt")
  |> net.filter_score(0.7)

net.hub_genes(ppi, 20)
let lcc = net.largest_component(ppi)

let brca = ["TP53", "BRCA1", "BRCA2", "ATM", "CHEK2"]
net.path(lcc, "TP53", "BRCA1")
net.enrichment(brca, ppi, 20000)
```

---

## Copy Number Variation (cnv)

Builtins for CNV analysis from WGS/WES read-depth data.

| Builtin | Arity | Description |
|---|---|---|
| `log2_ratios(tumor, normal, pseudocount?)` | 2-3 | log2((tumor+c)/(normal+c)) per bin; c defaults to 1 |
| `cbs_segment(ratios)` | 1 | Segment by greedy recursive splitting at the most significant change point → Table of segments. Not the permutation-tested CBS of DNAcopy |
| `cn_call(segments, ploidy)` | 2 | Integer CN from log2-ratio segments |
| `allele_specific_cn(baf, ratio)` | 2 | Major/minor allele CN from B-allele freq + ratio |
| `cnv_summary(segments)` | 1 | Fraction altered (segments whose rounded copy number is not 2), n_segments, mean ratio |

```biolang
import "cnv" as cnv

# let ratios   = cnv.ratios(tumor_depths, normal_depths)
# let segments = cnv.segment(ratios)
# cnv.call(segments, ploidy=2)
# cnv.summary(segments)

# Allele-specific CN from SNP heterozygotes
# let baf = read_csv("tumor_snps.tsv") |> col("baf")
# cnv.allelic(baf, ratios)
```

---

## Hi-C & 3D Genomics (hic)

Builtins for chromatin conformation capture data.

| Builtin | Arity | Description |
|---|---|---|
| `ice_normalize(matrix)` | 1 | Balance a contact matrix by iterative row/column scaling (Sinkhorn–Knopp), the same fixed point as ICE |
| `insulation_score(matrix, window)` | 2 | Diamond insulation score per bin: log2 of the diamond sum over its mean. nil where the window does not fit |
| `tad_boundaries(scores, min_delta)` | 2 | Local minima in insulation score → TAD boundaries |
| `distance_decay(matrix)` | 1 | Mean contact frequency vs genomic distance |
| `expected_contacts(matrix)` | 1 | Distance-decay expected contact matrix |

```biolang
import "hic" as hic

# let norm   = hic.normalize(contact_matrix)
# let scores = hic.insulation(norm, 10)
# let tads   = hic.boundaries(scores, delta=0.15)
# hic.decay(norm)
```

---

## ATAC-seq (atac)

Builtins for ATAC-seq quality control and fragment analysis.

| Builtin | Arity | Description |
|---|---|---|
| `fragment_size_dist(lengths)` | 1 | Histogram of fragment lengths in 10-bp bins |
| `nfr_enrichment(lengths)` | 1 | NFR/mono-nucleosome ratio (>1.5 = good quality) |
| `nucleosome_fractions(lengths)` | 1 | Sub-NFR / NFR / mono / di / tri fractions |
| `tss_enrichment_score(lengths, dists, flank)` | 3 | TSS signal / background ratio |
| `atac_qc(lengths)` | 1 | Combined QC record: NFR fraction, median size, etc. |

```biolang
import "atac" as atac

# let frag_lengths = read_csv("fragments.tsv") |> col("tlen") |> map(fn(x) -> abs(x))
# atac.qc(frag_lengths)
# atac.nfr(frag_lengths)
# atac.sizes(frag_lengths)
# atac.nucleosomes(frag_lengths)
```

---

## Drug Response (drug)

Builtins for dose-response modelling and combination synergy.

| Builtin | Arity | Description |
|---|---|---|
| `fit_ic50(concentrations, viabilities)` | 2 | 4-parameter logistic least-squares fit → `{ic50, slope, top, bottom, r2}`; `top` is the response without drug. Needs 4 distinct non-zero concentrations |
| `dose_response_curve(concs, ic50, slope, top, bottom)` | 5 | Evaluate 4PL model at given concentrations |
| `auc_response(concentrations, viabilities)` | 2 | Area under dose-response curve (trapezoidal, log10-normalized) |
| `bliss_synergy(viab_a, viab_b, viab_combo)` | 3 | Bliss independence: expected minus observed viability, positive for synergy |
| `loewe_synergy(ic50_a, ic50_b, conc_a, conc_b, obs)` | 5 | Loewe additivity synergy (1 − CI) at the observed percent inhibition `obs`, positive for synergy |
| `drug_rank(ic50_table, ascending)` | 2 | Rank drugs by IC50 |
| `fit_dose_response(doses, responses, {model, fixed}?)` | 2-3 | Log-logistic fit as R's drc: `"LL.4"` (default) or `"LL.5"`, with `{fixed: {c: 0}}` to hold parameters. Returns `b`, `c`, `d`, `e` (the midpoint), `coefficients` with standard errors and p-values, `rse`, `df`, `ed50` |
| `effective_dose(fit, levels, {type, level}?)` | 2-3 | ED50, ED90...: percentages of the effect, or response values with `{type: "absolute"}`, with delta-method standard errors and t intervals |
| `back_calculate(fit, responses, {level}?)` | 2-3 | Concentrations of unknowns read off a standard curve (ELISA ODs, say); nil beyond the plateaus |
| `predict_dose_response(fit, doses, {level}?)` | 2-3 | The fitted curve with confidence intervals |

`fit_dose_response` reaches the least-squares minimum, where drc stops a
little short at optim's tolerance; the two agree to well within a
thousandth of a standard error. drc's `ED(type = "absolute")` differentiates
through the plateaus incorrectly, so its standard errors for
back-calculated concentrations are wrong; `back_calculate` gives the
delta-method values that `car::deltaMethod` gives.

```biolang
let plate = read_pzfx("assay.pzfx", "IC50 assay")
let long = plate
  |> pivot_longer(["Compound A_1", "Compound A_2", "Compound A_3"], "replicate", "response")
  |> filter(|r| r.response != nil)
let fit = fit_dose_response(col(long, "Dose"), col(long, "response"))
effective_dose(fit, [50, 90])
```

```biolang
import "drug" as drug

let concs  = [0.001, 0.01, 0.1, 1.0, 10.0, 100.0, 1000.0, 10000.0]
let viabs  = [98.0, 95.0, 88.0, 70.0, 45.0, 20.0, 8.0, 3.0]

let params = drug.fit(concs, viabs)
drug.auc(concs, viabs)
drug.bliss(75.0, 60.0, 30.0)
drug.loewe(1.0, 2.0, 0.5, 1.0)
```

---

## GWAS (gwas)

Builtins for genome-wide association study summary statistics.

| Builtin | Arity | Description |
|---|---|---|
| `parse_sumstats(text)` | 1 | Auto-detect column names (CHR/BP/SNP/P/BETA/SE/A1/A2/MAF); tab, comma or space separated; missing numbers are nil |
| `manhattan_data(sumstats)` | 1 | Cumulative positions + -log10(p) for Manhattan plot; `chrom` keeps the chromosome name |
| `qq_data(pvals)` | 1 | Expected vs observed -log10(p) for QQ plot |
| `clump(sumstats, p_threshold, window_kb)` | 3 | Greedy distance-based LD clumping |
| `top_loci(sumstats, p_threshold)` | 2 | Genome-wide significant hits |
| `lambda_gc(pvals)` | 1 | Genomic inflation factor λ |

```biolang
import "gwas" as gwas

let ss   = gwas.load("data/my_gwas_sumstats.txt")
gwas.lambda(ss.pval)
let hits = gwas.hits(ss)
let loci = gwas.clump(ss, 5e-8, 250)
gwas.manhattan(ss)
gwas.qq(ss.pval)
```

---

## Genomic Annotation (annotation)

Builtins for GTF/GFF3 parsing and genomic interval annotation.

| Builtin | Arity | Description |
|---|---|---|
| `parse_gtf(text)` | 1 | Parse GTF or GFF3 → Table with gene_id, gene_name, chrom, start, end, strand |
| `gene_bodies(gtf)` | 1 | Collapse transcripts to gene-level min/max intervals |
| `promoters(gtf, upstream, downstream)` | 3 | Strand-aware TSS ± window intervals, one per gene |
| `interval_overlap(query, subject)` | 2 | Chrom-aware interval overlap between two Tables |
| `annotate_peaks(peaks, gtf)` | 2 | Gene with the nearest TSS, `distance_to_tss`, and Promoter/Intragenic/Distal; nil when the chromosome has no gene |
| `gene_id_map(gtf)` | 1 | Ensembl ID → gene name mapping Table |

```biolang
import "annotation" as ann

let gtf   = ann.load("data/gencode.v45.annotation.gtf")
let genes = ann.genes(gtf)
let proms = ann.promoters(gtf, 2000, 200)
let idmap = ann.id_map(gtf)

# let peaks = read_csv("peaks.narrowPeak")
# ann.annotate(peaks, gtf)
# ann.overlap(peaks, atac_peaks)
```
