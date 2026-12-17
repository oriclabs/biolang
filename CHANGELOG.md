# Changelog

All notable changes to BioLang will be documented in this file.

Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
This project uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [Unreleased]

### Added: BioLang in a Web Worker for pages

- `import { BioLangWorker } from "biolang/worker"` runs BioLang in a Web
  Worker. It has a session's methods, each returning a Promise, and the page
  stays responsive while BioLang works. What BioLang prints arrives as it
  prints it.
- `mountFile(path, file)` makes a File readable to BioLang a piece at a
  time, so a multi-GB FASTQ, VCF or BAM never has to fit in memory: a 60 MB
  FASTQ is counted while BioLang holds under 40 MB.
- `cancel()` stops at once and starts a new worker with the same modules,
  packages and files (not the variables).
- A memory limit, 512 MB on phones and tablets and 1.5 GB elsewhere by
  default (`memoryLimit`, 0 for none): a step that would need more fails
  with a MemoryError a script can catch, and running out starts a new worker
  instead of ending the tab.
- Files BioLang writes come back as Blobs (`files`, `file(path)`, `onFile`).
- Tested in Chromium on every pull request, and in Chromium, Firefox and
  WebKit each night and for each release.
- The browser module has `set_memory_limit()` and `memory_held()`, and
  `BioLang.create()` takes `files`, readers for files the page holds.

### Changed: a region of a file with no index

- `read_bam`, `bam`, `read_vcf`, `vcf`, `read_bed` and `read_gff` with a
  region no longer refuse a file that has no index: they read the whole file
  and return the same records an index gives, in any order the file is in,
  and say once that `index_file()` would make later reads faster. Plain
  (not bgzipped) VCF, BED and GFF files can be asked for a region too.
- An index made for another file is refused instead of giving wrong
  answers: a BAM index with a different number of sequences, or a tabix
  index naming a sequence the VCF's header does not list.
- In the browser (biolang/worker, or files handed to the npm package),
  region reads through `.bai`, `.csi` and `.tbi`, `index_file()` and CRAM with
  a reference give what the desktop gives; the browser tests compare them.

### Changed: the database clients are a package

- The clients for public databases (NCBI, Ensembl, UniProt, GO, KEGG,
  Reactome, STRING, PDB and the others) move out of the engine into the
  `apis` package, written in BioLang and bundled with every release.
  Nothing changes for a script: the package is imported the first time one
  of its functions is called, so `ncbi_gene("TP53")` works without an
  import and gives what it gave in 1.9. Each client was checked against
  1.9.1's live answers before its builtin was removed. `import "apis"`
  still works, and `import "apis" as db` keeps the names apart.
- In the SDKs the typed methods keep their names (`bl.ncbi_gene("TP53")`,
  `session.NcbiGene("TP53")`), and the package's methods are also grouped
  under it: `bl.apis.ncbi_gene("TP53")` in Python,
  `session.Apis.NcbiGene("TP53")` in .NET. In C, call `"ncbi_gene"` by name
  as before.
- When a service changes, a new version of the package fixes it without a
  new BioLang: `bl install apis` fetches it from the BioLang Registry,
  checks every file against its SHA-256, and puts it where the CLI and
  every SDK find it first. An installed copy older than the one a newer
  BioLang carries is passed over, with a note.
- From a script or an SDK the same install is `package_update("apis")`, or
  `bl.apis.update()` in Python, `session.Apis.Update()` in .NET and
  `bl$apis$update()` in R; the next session uses the new copy. Given a
  version (`bl.apis.update("1.10.1")`) it installs that release, an older one
  too, which is how an update with a fault is rolled back. A release older
  than the one built in is refused with an error, since imports would never
  use it. `package_version("apis")` (`bl.apis.version()`) gives the version
  installed, the one built in, and the one an import uses. Both take only a
  package name (`apis` or `oriclabs/apis`), and `package_update` keeps to the
  host's policy: its allowed hosts and the folder files may be written in.
- The private name each SDK imports a package under no longer merges names:
  `a-b` and `a_b` used to share one. The rule is the same in every SDK and is
  checked by a shared case.
- New builtins for writing clients, with the pacing, retries, disk cache
  and cached-answer fallback the clients always had: `api_get`, `api_post`,
  `api_url`, `api_key` and `api_check`, and `url_encode` and
  `biolang_version`.
- The daily live check of the clients runs against the package, and
  reports a client only when it fails on two days in a row.

### Added

- `get(value, "a.b.0", default)` reads a path through records, maps and lists
  and gives the default when a step is missing or holds another kind of
  value; `pluck(list, path, default)` reads it from every item. For JSON and
  web answers whose fields may be absent, without a helper per field.
- `bl install <name>` installs a package from the BioLang Registry, every
  file checked against its SHA-256 before the installed copy is replaced.
  The registry signs each package's manifest (Ed25519), and BioLang checks
  the signature with a key built into it, so a changed index, mirror or
  manifest cannot install code: an unsigned or altered package is refused.
  An older version does not replace a newer one unless asked for by version
  (`bl install apis@1.10.0`).
- A package's `biolang.toml` can say which BioLang it is for
  (`biolang = ">=1.10.0"`) and what its code may do
  (`capabilities = ["net-read", "env"]`). Its code then runs with only what
  both the script and the package allow, wherever it is called from; a
  package that declares `[]` reads no files, makes no requests and sees no
  API keys. It still imports its own modules and reads the files it ships.
  The `apis` package declares `net-read`, `net-write` and `env`.
- Every SDK uses any BioLang package by name, as it already used `apis`:
  `bl.use("pgx").star_alleles(calls)` in Python, `bl_use("pgx")$star_alleles`
  in R, `session.use("pgx")` in JavaScript, React Native and Dart, and
  `Use("pgx")` in Go and .NET. The package is imported on first use under a
  private name, and lists its functions (`dir()`, `functions()`).
- Hosts without a packages folder (the browser, phones, apps that ship their
  packages) register a package whole: `registerPackage(bundle)`
  (`register_package`, `bl_register_package`, `RegisterPackage`) takes JSON
  with the package's name, version, the BioLang it needs, its capabilities
  and its modules' sources. `import` and `use` then find it, and its code
  runs within the capabilities it declares. Registering again replaces it.
  The C interface has `bl_register_package`; an SDK given an older library
  says so instead of failing to load.

- `nb_fit(counts, design, {gene_dispersions: ...})` starts from given gene-wise
  estimates, such as DESeq2's, and still fits the curve and shrinks towards it.
  Given DESeq2's estimates, the curve is DESeq2's to six digits.
- `select(t, ["a", "b"])` takes the names in one list as well as one by one,
  and `to_table()` of a table gives it back.
- `ma_plot(res, {alpha: 0.05, y_limits: [-2, 2], x_scale: "log10"})` draws as DESeq2's `plotMA(res, ylim = c(-2, 2))` does: the genes with padj below alpha in blue, changes beyond the limits as triangles at the edge, the mean in counts.
- `pca(data, n, {sign: "loading"})` turns each component as scikit-learn 1.5 and later do (and so PyDESeq2), `{sign: "score"}` as scikit-learn before 1.5. BioLang's own rule stays the default.
- `clustered_heatmap` takes pheatmap's colours with `colors: "rdylbu"`, the same 100 as R's, and `column_label_angle: 90` for upright column names; with `row_labels_side: "right"` it is laid out as pheatmap's.
- `pca_plot(t, {palette: "ggplot"})` gives the groups ggplot's colours in sorted order, as ggplot and DESeq2's `plotPCA` do.
- `dispersion_plot(fit)` draws the dispersions of what `nb_fit` returns as DESeq2's `plotDispEsts` does: each gene's own estimate in black, the curve in red, the final values in blue, and circled the genes that kept their own.
- `layered_plot` counts and estimates as ggplot does: `{geom: "bar"}` counts
  the rows of each category (geom_bar), stacked by fill or colour, and
  `{geom: "density"}` draws a Gaussian kernel density estimate for each group
  (geom_density). `facet_layout: "rows"` or `"columns"` lays the panels out as
  facet_grid, `theme: "base"` draws as R's base graphics (`plot(factor)`),
  `font_family` sets the typeface, Bool values read TRUE and FALSE (level lists
  may still name them in lower case), and tick
  labels turn scientific (1e+06) where R's format() would. The grey theme's
  facet strips lose their border, as in ggplot.
- `layered_plot` draws bars and reference lines as ggplot does:
  `{geom: "col", fill_by: "antibody"}` stacks bars from zero (geom_col), and
  `{geom: "hline", yintercept: 20, linetype: "dashed"}` and `vline` cross the
  panel (geom_hline, geom_vline); both count in the axis range. `flip: true`
  lays x up the left side (coord_flip), for every kind of layer. `minor_grid`,
  `title_align: "center"`, `legend_title` and `legend_title_align` give
  ggplot's minor grid lines, centred title and legend headings.
- `layered_plot` layers take `{geom: "abline", intercept, slope, color}`, a straight line on the axes as drawn, so on log axes, as ggplot's `geom_abline`. With `expand` given, `x_limits` and `y_limits` widen as ggplot's do; without it they stay exact.
- `clustered_heatmap` takes `colors` as a list, each colour an equal share of the range as pheatmap's `color` gives it, with a key of as many blocks; `border: false` leaves the cell borders off and `border: "#999999"` colours them. With `palette: "ggplot"` the groups of `column_annotations` are listed in sorted order.
- `layered_plot(t, {y_limits: [-2, 2], oob: "squish"})` draws values beyond the
  limits at the edge instead of cutting them off, as DESeq2's `plotMA` does.
- `layered_plot(t, {y_scale: "log10"})` draws a log y axis, as `x_scale` does
  for x: for a dispersion plot, say. Values of 0 or below are left out and
  counted, and very small or large powers of ten are written as `1e-8`.
- JavaScript: a matrix reads the same whether it is small or held in
  BioLang's memory as a handle: both have `rowNames`, `columnNames`, `shape`,
  `toFloat64Array()` and `toArrays()` (its rows as arrays of numbers).
- `vst(counts, {trend: {asymptotic, extra}})` uses a dispersion curve of its own,
  such as the one DESeq2 fitted. With DESeq2's curve its values are DESeq2's.
- `read_gtf()` works in every package, not only in JavaScript: a GTF file as
  records whose attributes are a record too, such as `{gene_id, gene_name}`.
  An attribute given twice, as `tag` often is, has the list of its values.
- `read_text()`, `read_lines()` and `read_gmt()` read files compressed as `.gz`,
  as the other readers do.
- `read_csv()` and `read_tsv()` read a compressed table from a web address, such
  as the `.txt.gz` files of GEO.
- JavaScript has nearly all the functions of the other packages: 1,227 of 1,316,
  where 1.9.1 has 1,084. New are reading a region of a BAM, VCF, BED, GFF or
  FASTA file, indexes, `bgzip`, CRAM and bigWig, trimming and filtering reads
  from file to file, writing files, and the public databases (NCBI, Ensembl,
  UniProt, KEGG, PDB, STRING, gnomAD and others).
- JavaScript keeps the databases' answers in memory for a day while the program
  runs, up to 32 MB, so that the same question is asked once. The variables
  `BIOLANG_API_CACHE` and `BIOLANG_API_CACHE_TTL_SECS` work as elsewhere.
- JavaScript writes files only in a session opened with
  `BioLang.create({ write: true })`. A file that was there stays until the new
  one is complete.

- `@parallel` above a function runs it on several threads: `map`, `filter`,
  `flat_map` and `each` over a list or a table call it for several items at
  once. `@parallel(workers: 4)` sets how many. The results are in the order of
  the list and do not depend on the number of threads, also when the function
  draws random numbers. What it assigns outside itself is lost after each item.
  In JavaScript, which has no threads here, the items are done one after another.
- `mutation_burden()` gives the mutations per megabase of each sample of a MAF
  or VCF table. It counts those that change the protein, as the Friends of
  Cancer Research harmonization project does, and those in the target regions.
  Its other columns say how many variants were left out and why.
- `msi_score()` compares the lengths of short repeats in a tumor BAM with those
  in its normal, as MSIsensor does, and gives the percent that differ.
  `microsatellites()` finds the repeats in a FASTA file.

- `nb_test(fit, {reduced: design})` makes a likelihood ratio test: which genes
  fit a design with terms left out worse. Use it for a factor with more than two
  levels, or for a time course.

- `trim_quality()` trims a read, its sequence together with its quality, and
  every read of a table. `mean_phred()`, `min_phred()`, `max_phred()`,
  `error_rate()` and `gc_content()` of a column give a value for each row.
- `reduce()` goes over the rows of a table, as `map()` and `filter()` do.
- `read_json()` and `write_json()` read and write compressed files, named
  `.gz`. `write_json()` wrote plain text under such a name.
- `align()` takes its settings as a record, so a call names only those it
  changes: `align(a, b, {gap_open: -5})`.
- `iupac_scan()`, `pwm_from_seqs()`, `pwm_scan()` and `motif_enrichment()` take
  DNA and RNA as well as text, and read U as T. An item of a list that is not a
  sequence is named by its place.
- Python: keyword arguments, sent as the record of options a function takes
  last: `bl.align(a, b, gap_open=-5)`. Sequences join with `+` and answer `in`,
  which was always False. Editors and type checkers know what each function
  returns, and `help(bl.align)` says what it does. `table["seq"]` is a column.
- R: `bl_help("align")` shows a function's signature, what it does and an
  example, and `bl_help("phred")` lists the functions about a word.
- C#: `table.Column<double>("score")` and `table.Column<Dna>("seq")` give a
  column's values in that type, and `Wire.Letters(orf["protein"])` the letters
  of a sequence inside a record.
- `cox_ph()` takes `{ties: "efron"}`, the way R and lifelines treat events at the
  same time. Breslow's stays the default.
- `cbs_segment()` takes `alpha`, `min_width` and `seed`, and leaves out bins that
  have no ratio.
- `align()` says which part of each sequence is aligned: `start1`, `end1`,
  `start2` and `end2`, from 0 and half-open.
- `read_fasta()` and `fasta()` also take FASTA text, such as `ncbi_sequence()`
  and `uniprot_fasta()` give: `read_fasta(ncbi_sequence("NM_007294"))`.

### Results to check

These functions gave wrong results up to 1.9.1. Look again at what you took from
them:

- `gsea()`: the p-values were about half of what they should be, and so was the
  false discovery rate. A score is now compared with the shuffled ones of its own
  sign, as the method says, and the p-values are those of fgsea. The scores
  themselves were right, and so were the p-values of `gsea_multilevel()`.
- `cbs_segment()` cut profiles at places where only the noise changes. It now is
  circular binary segmentation, as its name says, and cuts where DNAcopy does. It
  no longer joins neighbours that differ by less than 0.1.
- `pwm_scan()` took no notice of a share written as a whole number, 1 instead of
  1.0, and gave that base no score. From JavaScript this was every profile with
  a base that is always the same, as 1.0 is 1 there. In RNA every U scored nothing.
- `kaplan_meier()`, `cox_ph()` and the Kaplan-Meier plot counted an event of 2 as
  an event. In data that says 1 for censored and 2 for an event, as R's examples
  do, everyone had one. Anything but 1, 0, true and false is now an error.
- `par_map()` and `par_filter()` with a function that changes a variable outside
  itself: an item saw what the items before it on the same thread had assigned,
  so results could differ from run to run. Every item now starts with the
  variables as they are at the call.
- A function made and returned inside `par_map()`, a step of a stream, a
  generator or `await_all()` used the wrong variables, never ended, or ended the
  program. It is now an error that says so. A function that `@memoize` or `@once`
  had kept in one thread did the same in another, and is worked out again there.
- `genomic_inflation()` took the p-values as one-sided, and gave too little for
  inflated ones: 5.9 for a median p-value of 0.05, which is 8.4. `lambda_gc()`
  was right, and both are now the same.
- `ld_decay()` was described as linkage disequilibrium, but from frequencies it
  gives only the largest r² they allow, for linked and unlinked variants alike.
  The help now says so. With `genotypes` in place of `freq` it measures r².
- `mode()` rounded every number first: the mode of 1.5, 2.5 and 2.5 was 3. It is
  now 2.5, the number that is there most often.
- `quantile_norm()` gave two equal values of a sample the larger of their two
  targets. They now get the mean of both, as in limma's `normalizeQuantiles()`.
  Its help said that rows are samples; columns are.
- `normalize_counts()` takes each row as a sample, also for `quantile`, which
  took the columns. `rpkm` and, for several samples, `zscore` were errors, and
  `tpm` with a wrong number of lengths gave nothing. A list of the counts of one
  sample works with every method.

### Changed

- A linear axis of `layered_plot()` is marked where ggplot marks it: by the
  extended algorithm of Talbot, Lin and Hanrahan, so bars to 125 are marked at
  0, 40, 80 and 120. Tick labels are grey, as ggplot's.
- In the npm package, a large matrix's `rowNames` and `columnNames` are copied
  once and the same array given after, as a small matrix gives its own, so
  `m.rowNames[i]` in a loop no longer copies every name each time.
- A log axis of `layered_plot()` is marked at whole powers of ten, every second
  or third when it spans many, and writes them all as `1e-8` once one needs it.
- `par_map()` and `par_filter()` hand each thread the next item when it is
  done with one, so items that take long no longer hold up a whole share of the
  list. When several items fail, the error is that of the first in the list.
- `index_file()` looks at the order of the reads in a BAM file itself, and no
  longer at what the header says about it. A file that is sorted but not marked
  so can now be indexed, and one that is marked but not sorted is an error.
- `write_csv()` and `write_tsv()` write very small and very large numbers with
  an exponent: `1e-200`, and not two hundred zeros.
- A decorator that does not exist, such as `@paralel`, is named in a warning. It
  was ignored without a word.
- The published benchmarks are BioLang 1.9.1 on GitHub-hosted runners
  (ubuntu-24.04 and windows-2025, AMD EPYC 7763, 4 vCPU), run by
  `.github/workflows/benchmarks.yml`. BioLang is faster than Python on 27 of 32
  tasks on Linux and 19 of 32 on Windows, with smaller margins than the August
  2026 set, which is kept in `benchmarks/results/archive/2026-08/`.

### Fixed
- On Windows, `bl` and `bl-lsp` start in about a third of the time: `bl --version`
  went from 92 ms to 34 ms, and `bl run` of an empty script from 153 ms to 88 ms.
  Both executables loaded `opengl32.dll` at start, through the GPU library's
  OpenGL backend, and a process that has loaded it takes about 60 ms longer to
  exit. The DLL is now delay-loaded and the GPU code uses DirectX 12 or Vulkan on
  Windows; `WGPU_BACKEND=gl` still selects OpenGL.
- `xs = xs + [item]` in a loop copied the whole list each time: 20,000 items
  took 3.5 s, now as fast as `push`. A copy taken earlier is unaffected.
- The shrunken changes of `nb_shrink` no longer depend on the last bit of the arithmetic: near the peak the search went on or stopped as rounding fell, so the packages for other languages could differ from BioLang in the seventh digit. It now goes on to where the slope is zero.
- A heatmap's colour key over a narrow range wrote the same label twice ("1.00, 1.00, 0.99"); it now has as many decimals as keep them apart.

- `pca_plot(t, {precomputed: true})` no longer labels its axes "PC1 (0.0%)":
  without `pc1_variance_percent` and `pc2_variance_percent`, which it now
  documents, an axis says only "PC1".
- `cor_matrix()` and `cov_matrix()` keep the names of the columns, on both
  the rows and the columns, so a table of a correlation says which sample
  is which. They came back as V1, V2, ...
- `nb_test(fit, {reduced: ...})` lost digits of the statistic where the two
  likelihoods are large: it is now the difference sample by sample, so the
  packages give the same value to nine digits.
- In JavaScript, `read_csv()` and `read_tsv()` could not read `.gz` files, and
  `{stream: true}` could not read any file.
- `read_csv()` and `read_tsv()` stopped at 10 MB when reading from a web address.
- A GTF value with a `;` between its quotes was cut at the `;`, also in
  `parse_gff_attributes()`.
- **`nb_fit()` missed most changed genes in some studies.** The curve of the
  dispersion over the mean was given up when its first step went below 0, and
  one average dispersion was used for every gene. In study GSE50499 it found 672
  genes where DESeq2 finds 6,511; now it finds 6,468, all of them DESeq2's. Run an analysis again if
  its `notes` say "the dispersions do not follow the curve". `vst()` uses the
  same curve.
- `nb_test()` leaves out genes with a low mean at the same mean as DESeq2. The
  curve that decides it was smoothed over more points than there. With DESeq2's
  dispersions both now find the same genes.
- **`pca()` on a table or a list stopped too early** when two components explain
  nearly the same share: later scores were up to 5% off. It now gives what
  R's `prcomp` gives. A matrix gets the same fields as a table (`scores`,
  `loadings`, `mean`), besides its own `components` and `transformed`, and a
  matrix with many more features than samples no longer needs much memory.
- `nb_fit()`, `nb_test()` and `nb_shrink()` gave slightly different numbers, from
  the 5th digit on, in builds made by different compilers, such as `bl` and the
  R package. The search for a gene's dispersion now goes on to the last digits.
- `nb_fit()` takes the dispersions of an earlier fit also when some genes have
  no counts.
- `resume_checkpoint()` is described and typed as giving the saved value. The
  help and the types said text.
- `kaplan_meier()` and `cox_ph()` take events written as 1.0 and 0.0, as every
  plain number from R is. So do `reversal_distance()`, `cut()` and the
  `ms_level` of `read_mzml()` with a list of whole numbers.
- The Kaplan-Meier plot takes a column of true and false.
- `network: false` in a browser also holds for files read by their address. It
  held in Node only.
- `save_svg()` and `save_plot()` work in JavaScript, in a session with
  `write: true`. `save_` functions, `write_excel()` and `checkpoint()` leave the
  old file when they fail.
- `wc()`, `grep()` and `grep_count()` read the file in JavaScript too when they
  are given its path. They counted and searched the letters of the path.
- `checkpoint()` saves in JavaScript, in a session with `write: true`, and
  `resume_checkpoint()` finds it. It saved nothing and did not say so. Without
  `write: true` it is now an error.
- A large result in JavaScript gives its parts by any name: `genes.field("HLA-A")`
  and a column called "the word" were refused as no BioLang identifier.
- A region that starts after its end, `chr1:1520-1500`, is an error. Readers gave
  the reads over both ends, or nothing.
- `bl.read10x()`, `read10xH5()` and `read10xSparse()` work in JavaScript. Only
  `bl.read_10x()` did.
- A writer that fails leaves the old file also when it has a very long name, when
  its folder takes no new files, and when another program has it open. In 1.9.1
  the old file was emptied first in these cases. Where there can be no new file
  beside the old one, writing is now refused. `write_text()` and the other
  writers of whole files, `bl fmt` and saving a notebook follow the same rule.
- JavaScript draws the same random numbers as the other packages from one seed in
  `gsea()`, `shuffle()`, the bootstrap functions and the single-cell neighbours.
- `align()` of two sequences too long for the memory is an error that can be
  caught, and no longer ends the program.
- `read_json()` of a compressed file looks at the memory as it decompresses, not
  only at the size of the file.
- Python: an option named `function` reaches its function, and `help()` of a
  function without help cannot show the next one's.
- C#: `table.Column<Dna>("seq")` is a list of `Dna`, not of `Dna?`.
- A decorator belongs to the function below it. `@memoize`, `@once`,
  `@validate` and `@vectorize` also took hold of any other function of the same
  name: one inside another function, or one written again without the decorator
  as in a notebook, so that `@memoize` gave the results of the wrong function. A
  function returned by another lost its decorators.
- Decorators work together: `@time_it` above `@memoize` switched the memory
  off, `@memoize` dropped the names of named returns, and a `where` clause took
  away a decorator of the script's own.
- A contrast with `versus` can name the reference in Python, R, JavaScript, C#,
  Go, Dart and React Native too. A design from `model_matrix()` lost its
  categories on the way out of BioLang and back; a matrix now has them as
  `levels`.
- `essential_genes()` refuses a negative number, which gave every gene. The
  functions for databases refuse a negative limit, which was sent as a huge one.
- `feature_seq()` and `feature_translate()` no longer copy the whole genome for
  each feature.


## [1.9.1] - 2026-12-14

### Check earlier results

These gave a wrong answer in 1.9.0 without an error. Results that came from one
of them need to be worked out again.

- `nb_fit()` found too many genes in studies with few samples left over after
  the design. Genes that vary no more than chance by their variance no longer
  pull the dispersion trend down. Genes with an adjusted p-value below 0.05 in
  airway (8 samples): 3,858, where DESeq2 finds 4,000 and 1.9.0 found 5,361. In
  pasilla (7 samples): 1,064, where DESeq2 finds 1,080 and 1.9.0 found 1,329.
- **Random numbers in parallel work were the same in every thread.** `par_map()`
  and `par_filter()` start several threads, and each began with the same number,
  whatever `set_seed()` said. A bootstrap or a permutation test run with
  `par_map()` repeated one draw, so its spread was far too small and its p-values
  meant nothing. The same was true of `async` functions under `await_all()`, of
  generators (`fn*`), and of `map()` and `filter()` on a stream. Each item now
  has random numbers of its own. They follow from the seed, and do not depend on
  how many threads the computer has. `map()` on a list was right and gives the
  same numbers as before.
- `sc_pca()` could stop before its last components were right, on data whose
  later components explain about as much as each other, as in real single-cell
  data. It said so in `converged`. It now goes on until they are right. On the
  PBMC 3k cells, with 50 components, the space they span went from 0.69 to 1.0
  of the exact one, and with 30 from 0.91 to 1.0.
- `variant_summary(variants, "filter")` grouped by chromosome, whichever field
  was named. It now groups by that field, which may be an INFO field, and gives
  an error when no variant has it.
- `normalize_variant()` changed some sites with several ALT alleles into another
  variant: REF `TA`, ALT `T,TAA` became `T` and `T,TA`. It now removes only the
  bases that all the alleles share, and leaves `*` and `<DEL>` alone.
- `classify_variants()`, `variant_summary()`, `filter_by()`, `multi_filter_by()`
  and `count_where()` counted a `*` allele as a SNP, and the first two counted a
  substitution of several bases as an indel. They now give the same kinds as
  `variant_type()`. `variant_summary()` has a new last column, `other`, for
  variants that are neither SNPs nor indels.
- Some functions used their default, without a word, when an optional count was
  given as a decimal such as `4.0`. **From R that is every plain number**, so
  `bl$filter_low_counts(counts, 10, 4)` asked for 2 samples instead of 4, unless
  it was written `4L`. The others are `kmer_count` (`top_n`), `sketch`,
  `consensus_peaks` (`min_overlap`), `gc_bias` (`window`), `read_length_hist`
  (`bins`), `slice`, and the options of `umap`, `tsne` and `primer_design` that
  are whole numbers.
- **A damaged file could read as a shorter one.** `read_sam`, `read_vcf`,
  `read_bed`, `read_gff`, `read_maf`, `read_bedgraph` and their streams left out
  lines with too few columns, and put 0 or nil where a number was not one. The
  streams `bam`, `cram`, `bigwig`, `csv` and `stream_lines`, and
  `detect_adapters` and `fastq_qc`, stopped at the first thing they could not
  read, so half of a `.bam` or `.gz` whose copy had failed looked like a whole
  file. All of these are now errors that name the line and what is wrong with
  it. A BAM without the block that ends every complete one is read, with a
  warning, as samtools does. `read_fasta`, `read_fastq`, `fasta` and `fastq`
  already gave an error for a file cut short.
- SAS (`.sas7bdat` and `.xpt`), SPSS (`.sav`) and mzML files cut short were read
  as tables with fewer rows, or none. They are errors now. A SAS file says how
  many pages and rows it has and an SPSS file how many cases, and both are
  compared. An `.xpt` file of version 5 says neither, so one that ends exactly
  between two rows cannot be told from a whole one.
- **Interval functions gave an empty table when a position had a decimal point or
  a chromosome was a number.** `data.frame(chrom = "chr1", start = 100, end =
  200)` in R holds 100.0 and 200.0, and `read_csv` reads the chromosomes 1 and 2
  as numbers. `merge_intervals`, `intersect`, `subtract`, `closest`, `flank` and
  `interval_tree` left out every such row, and with numbers for chromosomes
  `annotate_peaks`, `consensus_peaks`, `merge_peaks`, `interval_overlap`,
  `gene_bodies`, `promoters`, `classify_variants`, `clump`, `manhattan_data`
  and the `atac_` functions took all chromosomes for one or found nothing. A row
  that is not an interval is now an error that names it.
- **Genes given as numbers, such as Entrez ids.** In `tpm`, `fpkm` and `cpm` of
  tables all of them became one gene, with one length. `gsea` left them out, and
  `network_enrichment` found none. `size_factors`, `tpm_matrix`,
  `sample_correlation`, `filter_low_counts`, `normalize_samples` and the
  proteomics functions took a column such as `gene_id` for one more sample.
- `tpm()` and `fpkm()` of tables took a gene without a length to be 1,000 bases
  long, which also changes the TPM of every other gene. It is now an error that
  names the gene, and so is a count that is not a number.
- `dbinom()` and `pbinom()` gave infinity or NaN with more than about 1,000
  trials: `pbinom(500, 2000, 0.25)` is 0.512. `qbinom(1, n, p)` gave a count
  below `n`.
- **k-mers of 32 bases were counted wrongly.** For `k = 32` the other strand was
  turned round but not complemented, so `kmer_count`, `kmer_distinct` and
  `minimizers` did not bring the two strands together. Smaller `k` was right. A
  `k` above 255 was cut to a small number in `kmer_distinct`, `minimizers` and
  `kmer_encode`: all take 1 to 32 now, and say so.
- `minimizers()` gave the wrong `pos` for every minimizer after an `N`.
- `ora()` and `enrich()` left out the genes of a set that were given as numbers.
- `tpm_matrix()` took a missing gene length for 1 base, which gave that gene nearly
  all of the TPM; it is now an error. `cn_call()` gave 2 copies to a segment
  without a ratio, and gives `nil` now.
- **A missing value was taken for 0.** In a table or matrix given to
  `size_factors`, `tpm_matrix`, `sample_correlation`, `beta_diversity`, `umap`,
  `tsne`, `leiden`, `upgma`, `neighbor_joining`, `nnls`, `crispr_qc`,
  `cnv_summary`, `taxonomic_collapse`, the Hi-C functions and the methylation
  functions. It is now an error that says so, as in the other statistics.
  `rank_col()` ranked it lowest and `drug_rank()` put a drug without an IC50
  first: both leave the rank missing now. `upgma()` and `nnls()` also filled a
  table that was too small with zeros.
- **The same data gives the same answer every time.** `leiden()`,
  `leiden_cluster()`, `louvain_cluster()` and the two functions for graphs broke
  a tie in random order, so a cell between two clusters could change sides from
  run to run. `group_apply()` gave its groups in random order, and they now come
  sorted by their key, as from `group_by()`. `msa()` and its consensus, shared
  clonotypes, cell-to-cell signalling, pathway tables with equal p-values and
  some plots also followed the random order. Of equal communities the first one
  wins, and of equally common letters the first of the alphabet.
- `phylo_tree()` drew a tree with short branches, such as one of close relatives,
  in a small part of the picture: it reserved room for a length of 1. The
  longest branch now reaches the edge, with room for the longest name. A tree
  without lengths was one vertical line, and is drawn by its branching. What
  came after a comment such as `[&&NHX:...]` or a damaged branch length was left
  out: comments are skipped now, and damage is an error. The lines were also
  written in a different order each time, so the same tree gave different files.
- `nw_parse()` read a branch length that is not a number, such as `0.1x`, as
  another leaf of the tree. It is now an error.
- `median()` and `quantile()` of a list with NaN in it are NaN, as `mean()` is. They
  gave a number that depended on where the NaN was.
- `p_adjust()` leaves NaN as it is and corrects for the other p-values, as R does.
- `wnn_graph()` could keep other neighbours from one run to the next when several
  had the same weight.
- **`parse_featurecounts` read fractions as 0.** featureCounts writes them with
  `--fraction`, and every such count became 0. In
  the same way `parse_salmon` gave a `length` of 0 for a gene in
  `quant.genes.sf`, whose lengths are means.
- Other tables left out lines that were not whole and read text as 0:
  `parse_gtf`, `vcf_parse`, `vcf_filter` on a file, `load_ppi`, `read_gmt`,
  `load_maxquant`, `parse_sumstats` and the targets of `on_target`. `read_10x`
  and `read_10x_sparse` read a matrix cut short as one with fewer counts, and
  made up names such as `gene_7` when the names did not match the matrix. These
  are now errors that say what is wrong.
- **`read_csv` and `read_tsv` misread some files.** A quoted value with a line
  break in it became two rows. Values beyond the last column were dropped, which
  for a table written by R's `write.table` with row names put every value under
  the wrong column: the row names now have the column `row_names`. A quote
  inside a value, as in `5" end`, could join two values. And a text column kept
  only some of its text: in one with `007` and `ABC`, the first became `7`.

### Added

- Go, C#, Dart and React Native: `ReleaseAll(batch)` (`releaseAll` in Dart and
  JavaScript) frees every value a batch holds. The session keeps each variant,
  and the interval of each read, until it is released, so going through a VCF,
  SAM or BAM in batches took more and more memory.
- **Work that does not fit in memory is an error, not a crash.** When memory ran
  out, the whole process ended, and with it the Python or R session or the app
  that BioLang ran in. Reading files, collecting streams, growing lists, joins,
  matrices and long texts now look at the memory that is left, also under the
  limit of a container or a batch job on Linux, and raise a `MemoryError`. A
  script can catch it, and the session goes on. If an allocation fails all the
  same, only the session is lost: the call gives a `MemoryError`, and the program
  can open a new one. In JavaScript, the error says when WebAssembly's 4 GB ran
  out.

### Changed

- Memory is the limit where fixed numbers were: files over 500 MB in the readers
  that return everything, texts over 100 MB from `repeat()` and `*`, lists over
  10 million items from `range()` and `repeat()`, and 2 GB from `gunzip()`.
- `for i in 0..n` counts through the range instead of building a list of it
  first, so `n` can be any size.
- `gzip()`, `gunzip()` and `verify_checksum()` go through a file in pieces, and
  `read_lines()` no longer holds the text twice.

### Fixed

- A function that calls itself 100 times or more ended the whole program, and
  the Python or R session with it, when it ran in `par_map()`, `par_filter()`,
  `await_all()`, a generator or a step of a stream. It now works there as
  deeply as anywhere else, up to 600 calls.
- A damaged BAM file could end the program: one wrong bit in the size that a
  block states. It is an error that says the file is damaged.
- An optional argument that cannot be used is now an error in the functions
  above and in `vcf_filter`, `pwm_scan`, `cpg_islands`, `leiden`,
  `leiden_cluster`, `load_ppi`, `pca`, `bootstrap`, `permutation_test` and the
  distribution functions such as `pnorm`: `vcf_filter(t, "30")` kept every
  variant. `nil` still means the default, and a decimal without a fraction
  counts as a whole number. In JavaScript, where sizes have 32 bits, a count
  above 4,294,967,295 is an error instead of being cut to a small number, and
  the `seed` of `umap` keeps all its digits.
- JavaScript: a table over 1 MB, which stays in the session as a
  `BioValueHandle`, now has `toRows()` and `column()` as a small one does, and a
  table or list handle can be used in `for...of`. `page()` gives as many rows as
  `limit` asks for; it stopped at 1,000 without saying so.
- JavaScript: a text over 1 MB, such as the SVG of a volcano plot of every gene,
  is a string. It was a `BioValueHandle`, which had no way to read it.
- JavaScript: in Node, `fastq()`, `fasta()` and the other streams of records
  read a local file in pieces. The whole file was read first, so one over
  536 MB gave an error. A `.gz` file can be read by its path too.
- JavaScript: work that needs a lot of memory is many times faster. The engine's
  memory grew 64 KB at a time, which costs more the larger it is: reading a
  million FASTQ records into a table took 38 seconds, and now takes 2. Tables
  from FASTA, FASTQ and BAM files take half the memory they did.
- C#: a sequence or text of more than 166,666,666 characters, such as human
  chromosome 1, can be passed to BioLang. It gave the error "The JSON value ...
  is too large and not supported".
- Reading a stream in batches with `stream_take()` stops with an empty list. When
  the last batch was not full, the call after it gave the error "stream already
  consumed", so the loop in the SDK guides failed for most files.
- A negative count is an error. `head(x, -1)`, `take`, `tail` and others gave
  the whole list, and `find_orfs(seq, -5)` nothing.
- From R, counts that a function requires can be written as plain numbers too:
  `bl$stream_take(stream, 5000)`. It had to be `5000L`. So `take(x, 4 / 2)` works
  in BioLang as well; a count with a fraction is still an error that names
  `idiv()`, and so is a decimal as an index or in `range()`.
- `head()`, `take()`, `stream_take()`, `stream_chunks()` and `stream_batch()` with
  a very large count no longer reserve memory for all of it first.
- `ppois()`, `pbinom()`, `phyper()`, `qpois()` and `qbinom()` take the same time
  for a count of a billion as for ten, where a large one kept them busy for
  minutes or for ever, and so do `factorial()` and `choose()`. `fisher_exact()`
  with read counts of 100,000 takes under a second instead of minutes. Both keep
  more digits for large counts. A negative or fractional count, and a probability
  above 1, are errors.
- **One NaN could end the whole program.** With more than about 20 values, one of
  them NaN, `sort`, `quantile`, `summary`, `wilcoxon`, `spearman`, `kendall`,
  `ks_test`, `p_adjust`, `kaplan_meier` and `bootstrap` stopped with an internal
  error. Every sort now puts NaN last, up or down, and the tests that need an
  order say which value is NaN. So could a compare function in `sort` or
  `sort_by` that contradicts itself, and a column with texts and numbers in
  `arrange`. `sort` takes whole numbers and decimals in one list.
- Rows of different lengths in `quantile_normalize`, `quantile_norm`,
  `batch_correct`, `impute_minvalue` and `leiden`, an empty list in `violin`,
  `density`, `bar_chart` and `grouped_bar_plot`, letters of several bytes in
  `normalize_chrom` and `six_frame_translate`, and a negative or enormous number
  of values in `rnorm`, `runif` and the other random functions, `gen_str`,
  `hist`, `kfold` and `bench` stopped with an internal error. Each now has an
  answer or an error that says what is wrong.
- `snn_graph()`, `wnn_graph()` and `diff_table()` give their rows in the same order
  every time.
- `zeros()`, `ones()` and `eye()` with a negative size give an error that says
  so, and `str_repeat()` with a negative count gives an empty text. Both stopped
  with an internal error.
- `read_csv`, `csv` with `stream: true`, and a CSV from a URL or in the browser
  follow the same rules: the same texts mean "no value" (nothing, `NA`, `na`,
  `N/A`, `null` and `.`), and columns without names are `col1`, `col2` and so on.
  A row with more values than there are columns, and a quote that is never
  closed, are errors that name the line. `write_csv` puts quotes around a column
  name that needs them.
- FASTA: spaces inside a sequence are not bases, and a file that does not start
  with `>` is an error. FASTQ: blank lines between records or at the end are
  passed. `read_sam`, `read_bed`, `read_gff` and `read_maf` read `.gz` files,
  `read_bed` takes columns set apart by spaces, and `read_gff` stops at the
  sequences some GFF3 files end with. In the browser the readers do the same.
- `read_csv`, `read_tsv` and their streams have the option `comment`, such as
  `{comment: "#"}`, for files with notes between the lines. `sep` must be one
  character: a longer one was cut to its first, without a word. An option with
  another name gives a warning.
- **`rsync()` ignored `dry_run: true`**, which its page names, so a trial run
  copied the files, and with `delete: true` removed some. It also ignored a list
  in `exclude`. Both work, and an option it does not have is an error.
- `shell(command, {cwd: "folder"})` runs the command in that folder. The record
  was given to the command as its input.
  `nil` as input is no input; the command got the text "nil".
- `write_fasta`, `write_fastq`, `write_bed`, `write_bedgraph`, `write_vcf` and
  `write_gff` say which record lacks a field the file needs, and what its fields
  are called. Given `sequence` for `seq` they wrote empty sequences, without a
  start they wrote 0, and an item that is no record was left out, all without a
  word. `write_fastq` also refuses a read with more or fewer qualities than bases.
  No file is left behind.
- `read_csv` and `write_csv` take `separator` for `sep`, and `read_csv` the number
  of lines to `skip` before the header. The documentation named both, but with
  `separator` the whole line became one column.
- **A stream can be written to the file it is read from.**
  `fastq("a.fastq") |> filter(...) |> write_fastq("a.fastq")` emptied the file,
  and its reads were lost. The writers now put the new file in its place when it
  is complete, so a write that fails also leaves the old file as it was. The
  same goes for `write_csv`, `write_tsv`, `gzip`, `gunzip` and the functions that
  trim and filter FASTQ files.
- `write_csv`, `write_tsv` and the functions that trim and filter FASTQ files
  compress their output when its name ends in `.gz`. They wrote plain text under
  that name, which `read_csv` and other programs then could not read. A full
  disk at the end of trimming is an error.
- Numbers read from JSON, and those the SDKs pass to BioLang, are exact. Some
  with 16 or 17 digits came out different in their last digit.
- `validate()` checks every line of a SAM and a GFF file. It only looked whether
  the file was empty.
- `stream_concat()` reads its streams as their values are asked for. It read both
  into memory first.
- R: `bl$head(x, 2)` works. A single whole number was sent as a Float, so a
  function that needs a count gave an error unless it was written `2L`. Numbers
  in vectors and data frames are sent as before.
- `diff_expr()` takes group labels given as `0.0` and `1.0`, as R's
  `c(0, 0, 1, 1)` are.
- The variant functions take both what `read_vcf()` gives and a table, with the
  REF column named `ref`, `REF` or `ref_`. `variant_stats`, `normalize_variant`,
  `decompose_mnp`, `filter_pass`, `vcf_filter`, `allele_freq` and `titv_ratio`
  took only a table, and `tstv_ratio` and `classify_variants` only a list.

## [1.9.0] - 2026-12-13

### Check earlier results

These gave a wrong answer in a released version, without an error. Results that
came from one of them need to be worked out again. The first three matter most.

- **`backbone_angles` had every phi and psi with the wrong sign.** An alpha
  helix came out at +60, +45 instead of -60, -45, as if the protein were its
  mirror image, and so did the Ramachandran angles of the `structure` package.
  **Angles from every release up to and including
  1.8.0 need their sign changed.** The angles are now
  those of Biopython. It also gave angles across a gap in the chain, which are
  now NaN.
- **`lm` and `glm` fitted a smaller model than the one written.** In a formula
  literal, anything but a column name or `+` was left out without a word:
  `lm(~y ~ x + factor(c), t)` fitted `y ~ x`, and `~y ~ x * c` fitted only an
  intercept. The text form, `"y ~ x + factor(c)"`, already gave an error.
  **Results from such formulas, in every release up to and
  including 1.8.0, are for the smaller model and need to be run again.**
  Formula literals with only names and `+` were fitted as written. Both forms
  are now read by one parser. Factors and interactions are fitted, and a term
  that cannot be is an error that names it and says what to write instead.
- **`epigenetic_age` raises an error.** Its ages came from made-up weights on
  the first CpGs given; no published clock's coefficients ship with BioLang.
- **`lm` takes a column declared nominal or ordinal as categories.** Numbers
  that `set_measure` had declared so were fitted as a slope.
- **`eigenvalues`, `svd` and matrix `pca` give correct results.** The
  eigen solver's QR iteration shifted by the bottom-right entry, which could
  stall or make the shifted matrix singular: `eigenvalues` of
  `[[2, 1], [1, 2]]` gave `[2, 2]` for 3 and 1, and `svd` inherited the error.
  It is now a Jacobi solver for symmetric matrices, with eigenvalues largest
  first, and a non-symmetric matrix, or one holding NaN or infinity, is an
  error instead of a wrong answer.
  Matrix `pca` started every component's power iteration from the same
  vector, so `pca(matrix([[1, 2], [2, 1], [3, 4], [4, 3]]), 2)` reported
  variance ratios `[0.8, 0.0]` where NumPy and R give `[0.8, 0.2]`. It now
  uses the same solver.
- **`pca`'s `explained_variance_ratio` is each component's share of the total variance**, as
  R's `summary(prcomp())` and scikit-learn report it. It was the share of the components
  requested, so it always summed to 1: two components of a four-column matrix "explained"
  100% where R says 93.8%. PCA plot axis percentages change accordingly. (`sc_pca` was
  already right.)
- **Very small p-values are no longer 0.** The F tests of `lm`, `anova` and
  Welch's ANOVA gave exactly 0 once the p-value was below about 1e-16, as did
  the Poisson tail used for enrichment counts. They are now worked out from
  the upper tail, as the t, normal and chi-squared ones were, and keep their
  digits down to about 1e-300. The log-gamma function under all of them is now
  accurate to the last digits instead of about seven. Checked against R.
- **`ora` and `enrich` p-values.** The hypergeometric test was given the background size and
  the number of query genes the wrong way round, so nearly every gene set came out with
  p = 0 however small its overlap. P-values now match R's `phyper` (to 1e-10 in the tests),
  and a background smaller than a gene set or the query is an error instead of an overflow.
  Results from earlier versions should be recomputed.
- **`gsea` normalises an enrichment score as GSEA and fgsea do**, by the mean of the
  null scores of the same sign (Subramanian et al., 2005). It used the mean size of
  every null score, which mixes in the other tail: 1.976 where GSEA gives 1.898.
- **`kendall` handles ties as R and SciPy do.** It divided by every pair
  (tau-a) and used the variance for data without ties. When either side had
  ties, tau was too small and the p-value too large: for `[1, 2, 3, 4, 5]`
  against `[5, 6, 7, 8, 7]` it gave tau 0.7 and p 0.0864 where R's
  `cor.test(method = "kendall", exact = FALSE)` gives 0.7379 and 0.0770. It now
  reports tau-b with the tie-corrected variance. Results without ties are
  unchanged, and so is the exact p-value, which already refused ties.
- **`not` binds as it does in Python.** `not a == b` was parsed as `(not a) == b`, which is
  false for any string or number, with no error: `not line[0..1] == "#"` dropped every
  line of a GMT file. It now means `not (a == b)`, and `and`/`or` stay outside it. `!` is
  still a tight prefix.
- **Window functions treat missing values as R does.** `cumsum`, `cummax` and `cummin` on a
  table column are missing from the first missing value on, where they used to skip it and
  carry on; `rank` leaves a missing value unranked instead of ranking it first (dplyr's
  `min_rank`); `cumsum` of a whole-number column stays whole-number.
- **`sort_by` with a list key now sorts.** A key such as `|r| [r.chrom, r.start]`
  compared equal for every row, so the list came back in its original order. List
  keys now order by their first element and break ties with the next, and Bool keys
  put `false` first.
- **Join keys match by value.** Keys were compared as printed text, so `1` and `1.0`
  did not match, and a missing key matched the text `"nil"` and every other missing
  key. Equal numbers now match, and a row with no key matches nothing. The same holds
  for `anti_join` and `semi_join`.
- **The `differential` package pairs each cell with its own label.** `marker_genes`,
  `de_wilcoxon`, `pseudo_bulk` and the size-factor functions read the sample columns with
  `keys()`, which sorts, so `cell_10` came before `cell_2` and labels landed on the wrong
  cells. They now read columns in the order they were written.
- **Volcano plots draw a p-value of 0 as the top hit, and use your title.** A p-value that
  underflowed to 0 (the most significant result there is) was drawn at the bottom and
  classed as not significant by `volcano` and `volcano_plot`. It is now drawn at the top
  of the axis, and the plot spec notes how many there were. Negative or NaN p-values are
  no longer drawn at all. `volcano` and `ma_plot` also ignored `title`.
- **The `clustering` package's `leiden` finds the communities that are there.** It moved
  a node to any neighbouring community with more than half a unit of edge weight, even
  out of a better one, and nothing held a large community back, so two cliques joined by
  one edge came out as a single cluster. It now uses the modularity gain, which accounts
  for community size. Reading a community not yet seen also raised an error.
- **The `pathway` package's `ora` keeps small FDRs.** Adjusted p-values were rounded to
  six places, so a strongly enriched set was reported with an FDR of exactly 0.
- **`motif_count` and `motif_find` include overlapping matches.** They resumed
  the search after each match, so `motif_count(dna"AAAA", "AA")` was 2 where
  `find_motif`, Biostrings' `countPattern` and BioPython's `nt_search` give 3.
- **An aligned read's `interval` is the BED interval.** It started at SAM's
  1-based POS, one base to the right: POS 10 with CIGAR 5M is now `9..14`,
  as samtools and pysam give it. `end_pos` is the last reference base
  covered (`pos + aligned_length - 1`, 14 there), as pysam's
  `reference_end` is; it was one past it.
- **`coord_convert` reads a VCF-style `pos`.**
  `coord_convert(coord_vcf({chrom: "chr1", pos: 1001}), "bed")` gave
  -1..0; it is now 1000..1001, spanning the `ref` allele when there is one.
  A record with neither `start` nor `pos` is an error instead of 0.
- **`align` with affine gaps returns strings that score what it reports.**
  The traceback went back to the match matrix after each gap base, so it
  could split one gap into several: `align("GGT", "G", "global", 1, -1, -1,
  -4)` said -5 with the strings `GGT` / `-G-`, which score -9 (92 of 300
  random pairs disagreed). It now follows each gap to where it opened. An
  unknown mode, such as `"locl"`, is an error; it ran a global alignment.
- **`trim_quality` trims a read with no good window to nothing, and every
  form uses one rule.** The rule: keep the read up to the end of the
  rightmost 5-base window whose mean Phred score reaches the threshold,
  scanning from the 3' end (a sliding-window trimmer, checked against a
  Biopython version of the same rule; not cutadapt's running sum). When no
  window passed it kept four bases: `trim_quality("#####", 20)` gave
  `"####"`, and it now gives `""`. The file form,
  `trim_quality(fastq, out, threshold)`, cut base by base instead; it now
  uses the same rule. `trim_reads` keeps its own fastp-style options.
- **`flagstat` counts as samtools does.** The pair counts (paired, properly
  paired, read1, read2) are over primary records only; secondary and
  supplementary alignments were counted again. It also takes the records
  `sam()` streams and `read_sam`'s table, which gave all zeros or a type
  error, and reports `primary` and `primary_mapped`.
- **N50 is the smallest length whose contigs cover at least half the
  total.** `n50([3, 2, 2])` gave 3, because half of 7 was rounded down to 3;
  it is 2. `fastq_stats`, `fasta_stats` and `read_stats` had the same
  rounding.
- **More builtins that gave a wrong number.** `kmer_encode` and `minimizers`
  gave nothing for a sequence of 256 bases or more. `index_of`, `pad_left` and
  `pad_right` counted bytes, not characters. `lambda_gc` counted a missing
  p-value as 0. `betweenness_centrality` was double what networkx gives and
  counted an edge listed both ways twice; the network builtins now also take a
  record of neighbours. `has_edge` and `remove_edge` on an undirected graph
  missed an edge named the other way round. `size_factors`, `tpm_matrix` and
  `sample_correlation` treated the gene id column as a sample.
  `normalize_sparse(m, "scale")` left zeros unscaled. `cnv_segment` split at the
  start of a step, not at it. `gc_bias(path)` measured the path's letters.
  `sparse_get` outside the matrix gave 0.0. Distances over a tree with a
  negative branch were wrong.
- **`query_nearest` no longer returns the first interval twice** when the
  query lies before every interval on the chromosome and k is 2 or more.
- **A VCF QUAL of `.` is nil, not 0.** `read_vcf` and the VCF streams read
  a missing QUAL as 0.0, so `v.qual == nil` was never true and
  `variant_summary` counted it as 0 in `mean_qual`. It is now nil, left out
  of the mean (which is nil for a group with no QUAL), written back as `.`
  by `write_vcf`, and nil in the SDKs. A `variant()` made without a QUAL
  has none either.
- **`is_het`, `is_hom_ref`, `is_hom_alt` and `het_hom_ratio` read the genotype.**
  `read_vcf` dropped the FORMAT and sample columns, and these looked for GT in INFO,
  where it never is, so `is_het` was always false and `het_hom_ratio` 0. A Variant now
  keeps the first sample's GT as `v.genotype` (nil when the file has no samples), and
  all four use it. `het_hom_ratio` on a table no longer counts `0/0` as homozygous
  alternate.
- **`pdb_parse` keeps atoms whose alternate locations have no letter A.** They
  were left out. `st.ca_atoms` and `secondary_structure` no longer take a
  calcium ion, also called CA, for an alpha carbon.
- **`pdb_parse` starts a new model after `ENDMDL`** when no `MODEL` record
  does, so copies are no longer stacked, and refuses coordinates that are not
  finite numbers.
- **A CSV or TSV column with any text in it is read as text.** Each cell's type was
  guessed on its own, so a chromosome column holding 7, 17 and X became two Ints and a
  Str, and `describe` gave it a mean. Its numbers are now text too, as R and pandas
  read it; missing cells stay `nil`.
- **`trim_adapters` and `detect_adapters` find an adapter followed by more bases.** When
  the insert is shorter than the read, the adapter sits inside the read, followed by
  whatever the sequencer read next. Both looked only for an adapter running off the end
  of the read, so they missed these reads entirely. The whole adapter is now looked for
  anywhere in the read (with about one mismatch in ten), then a partial one at the end
  as before, and `detect_adapters` finds adapters exactly as `trim_adapters` does.
- **`kmer_count` reads U as T**, so an RNA gives the k-mers of its DNA. Each U broke the
  window it was in. Text with a letter that is no nucleotide code, such as a protein, is
  an error; it gave an empty table. The help says the k-mers are canonical, as they
  always were, not every k-mer.
- **`base_counts` refuses a protein.** A protein's A, C, G and T are amino acids, and
  it counted them as bases, with a GC content.
- **`ncbi_gene("MYC")` gives the current gene only.** Its symbol search found records
  NCBI has retired into another, so it returned three IDs, two of them now 4609. In the
  browser a symbol was searched as free text, where "BRCA1" matches 38,000 records of
  every organism; it is now looked up as a human gene symbol there too.
- **`reactome_pathways` gives the pathways a gene is in**, from Reactome's mapping
  service. It ran a text search, so `reactome_pathways("MYC")` began with "Infection
  with Mycobacterium tuberculosis". A species Reactome does not have is an error.
- **JSON keeps the order fields were written in.** `json_stringify`, `write_json` and the
  `r()`/`py()` bridges sorted keys, so a table reached R with its columns alphabetised and
  `counts[, -(1:2)]` dropped the wrong ones.
- **`json_stringify` writes a Matrix as its rows, in full.** It wrote the text
  shown on screen, rounded to four digits. Sparse matrices, sets and quality
  scores are written as `write_json` writes them.
- **`venn` writes the count of every region where that region is**, for two, three or
  four sets. It wrote the A∩B count at the centre whatever the number of sets, and no
  other region had a count. Four sets are drawn as four tilted ellipses, since four
  circles cannot show all fifteen regions.
- **`venn` and `upset` count the items of Sets.** A field that was not a List was read as
  an empty set, so a record of Sets drew every count as 0; a field that is neither is
  now an error naming it.

Also see `/` and `depth`, `coverage_hist` and `vaf_to_ccf` under Breaking changes.

### Breaking changes

A script that worked in 1.8.0 may stop, warn or give another answer because of these.

- **`/` gives a Float, as in R, Python and JavaScript.** `5 / 2` is 2.5 (it was 2) and
  `4 / 2` is 2.0: the result no longer depends on whether both operands are Ints, so a
  proportion of two counts is no longer 0. **This changes results of existing programs.**
  The new `idiv(a, b)` is the old Int division, rounding toward zero as `/` did, so writing
  `idiv(a, b)` where a program relied on it keeps its results exactly. A quotient used as an
  index or a count (`xs[len(xs) / 2]`, `range(0, n / 2)`) now stops with an error that
  points to `idiv`, rather than giving a wrong number. Of the 673 BioLang programs in this
  repository, 658 print exactly what they printed before; six Rosalind genome-graph and
  phylogeny exercises now use `idiv` and match their old output; and one was wrong under
  the old rule: the single-cell example reported 100% sparsity, where it is 67.5%.
- **Options that are not a record are an error.** `distance_matrix(a, "k80")`
  gave p-distances without a word, and the plots, the builtins that save them,
  `umap`, `tsne`, the single-cell integration builtins, `nls`, `primer_design`,
  `plan_backend`, `rsync` and the window functions (`cumsum`, `lag`, `rank`, ...) ignored
  such an argument too. The error shows what to write: `{model: "k80"}`.
- **Table columns keep the order you wrote them in.** `table({sample_id: ..., condition:
  ..., age: ...})` and `table([{...}, ...])` used to sort columns by name, giving
  `age, condition, sample_id`. They now come out as written, as R's `data.frame()` does,
  and the order is still the same on every run. Scripts that relied on alphabetical
  order can pass the result through `select()` with the order they want.
- **Joins keep both copies of a column the two tables share.** A column other than the
  key that both tables have came out twice under one name, so the right table's copy
  could not be read. It is now named with `_right`, as `bio_join` already did:
  `score` and `score_right`. This holds for `inner_join`, `left_join`, `right_join`,
  `outer_join` and `cross_join`.
- **`right_join` keeps the left table's columns first**, as the other joins do. It was
  `left_join` with the tables swapped, so the right table's columns came first.
- **`defer` runs when its block exits.** It ran at once, where it was
  written. A deferred expression now runs as the enclosing block (a function
  body, a loop body, a `pipeline`, a whole script) ends, however it ends:
  normally, by `return`, `break` or an error. Several run last-in first-out.
  An error in a deferred expression is raised if the block had succeeded; if
  the block was already failing, its error is the one reported and the
  cleanup failure is added to it as a hint.
- **`&`, `|` and `^` bind tighter than `==` and the other comparisons,** as
  the language book already said: `flags & 0x4 == 0` is
  `(flags & 0x4) == 0`. It was read as `flags & (0x4 == 0)`.
- **Builtin arguments that were read and dropped are implemented or gone.**
  Implemented: `depth(bam, region)` counts only the region; `coverage_hist(bam, bin_size)` gives a row per bin; `read_sam(path,
  region)` keeps only reads overlapping the region; `vaf_to_ccf`'s fourth
  argument is the mutation's multiplicity (CCF = vaf * (2(1-p) + p*cn) /
  (p*m)); `gene_qc` adds a `gene` column from its names; `email`'s fourth
  argument `{cc}` sends copies; `tool_search` sorts by `sort` ("name",
  "pulls", "popularity") and `order`. Removed, so passing them is an error:
  `msa`'s, `ecdf_data`'s and `normal_qq_data`'s options record;
  `frip_score` takes exactly `(reads_in_peaks, total_reads)`, the two counts it
  used, not the peaks table it ignored; `tool_search`'s `all_fields`,
  `toolclass`, `organization`, `registry` and `author`, which Quay cannot
  filter by; `sparse_matrix` with two arguments.
- **`consensus` is one function,** returning a string: gaps do not vote, a
  column of gaps gives `-`, and RNA and protein work. Ties go to the letter
  that sorts first (A, C, G, T), as in BioPython's `Bio.motifs`; a tie between
  A and T gave T.
- **Plots drawn only as SVG** (`volcano_plot`, `density`, `venn` and eight
  more) give an HTML page for `format: "html"` or `"canvas"`, and refuse
  `"spec"` and `"data"`, which they have no form for.
- **`memory_usage()` reports `{rss_bytes, peak_rss_bytes}`**, the process's
  resident memory from the operating system (Linux, macOS, Windows; nil
  elsewhere), in place of a `heap_bytes` that was always 0.
- **`sample(list)` takes n as optional** (five by default) and `sample(table,
  n)` draws rows at random; it took every other row.
- **A FASTQ read whose quality line is not as long as its sequence is an error**,
  naming the record. It was read as it was.
- **A used-up stream is an error for every consumer.** `count()` on a
  consumed stream returned 0; now it says "stream already consumed", as
  `collect` and `map` did.
- **A FASTQ or FASTA file that cannot be read to the end is an error, not a shorter
  file.** The readers treated a record they could not parse as the end of the data, so
  a truncated FASTQ read as one with fewer reads, and a file that was not FASTQ at all
  (a zip, say) as an empty one, with nothing said. Draining the stream now raises an
  error naming the file and the record. The same holds through `map`, `filter`,
  `take` and the other stream steps.
- **An error in the function a lazy `map`, `filter`, `flat_map` or `scan` calls on a
  stream is raised.** It ended the stream instead, so
  `read_fastq(p) |> map(|r| r.nope) |> count()` gave 0. An error raised in a generator
  (`fn*`) ended its stream quietly too.
- **The text plots refuse an option they do not take**, listing the ones they do, and a
  format other than ascii or svg. `dotplot(a, b, {title: "x"})` drew the plot as if
  the title had not been written.
- **`validate_seq` accepts what `dna()` and `rna()` accept.**
  `validate_seq(dna("ACGTR"))` was false because only ACGTN counted; IUPAC
  ambiguity codes are valid now. It also takes a string, which was an
  error.
- **`protein()` checks its letters.**
- **Error positions count from 1** in "invalid character ... at position n"
  for DNA, RNA and protein.
- **The WebAssembly module throws an `Error` with `kind` and `hint`** for a
  BioLang error in `eval_value`, `call_value`, `call_value_named` and
  `field_value`, with the same message as before: JavaScript can tell a
  `DivisionByZero` from a `NameError` without reading the text.
- **A proxy is chosen by scheme.** `https://` addresses use `https_proxy`,
  then `all_proxy`, then `http_proxy`; `http://` addresses use `http_proxy`,
  then `all_proxy`. `all_proxy` used to win over both.
- **`ftps://` URLs are refused instead of fetched without encryption.** `ftp_download`,
  `ftp_list` and `ftp_upload` accepted `ftps://` but always made a plain FTP
  connection, so a login meant for an encrypted connection crossed the network in the
  clear. They now stop with an error that says so. The FTP client no longer pulls in
  OpenSSL, which it never used, so the engine also cross-compiles for Android and iOS.
- **The minimum Rust version for building from source is 1.90,** which the
  locked dependencies already required.

### Added

#### Analysis and files

- **GenBank and EMBL flat files.** `read_genbank(path)` reads either, plain
  or gzipped, with every header field, the references, and the features with
  their qualifiers; `genbank(path)` streams a large file and
  `parse_genbank(text)` takes text. `write_genbank(records, path)` and
  `genbank_text(records)` write them again in either layout. Every form of
  location is understood (join, order, complement, `<` and `>`, one-of,
  parts on other sequences, joins through the origin of a circular
  sequence): `feature_seq(record, feature)` gives a feature's sequence, and
  `feature_translate(record, feature)` its protein, using its
  `/transl_table`, `/codon_start` and `/transl_except`. Checked against
  Biopython 1.87.
- **BLAST and HMMER results.** `read_blast(path)` reads BLAST tables
  (`-outfmt 6` and `7`, with any columns) and XML (`5`, `14` and `16`) into
  a table with a row for each alignment, under BLAST's own column names.
  `read_hmmer(path)` does the same for HMMER3's `--tblout` and
  `--domtblout`. `parse_blast(text)` and `parse_hmmer(text)` take text.
- **Protein properties.** `protein_properties(seq)` gives what ProtParam
  reports: molecular weight, isoelectric point, charge at a pH, GRAVY,
  aromaticity, instability index, extinction coefficients, the fractions
  that favour helix, turn and sheet and, when asked, flexibility.
- **Melting temperatures by the nearest-neighbour model.** `tm(seq,
  {method: "nn"})` takes eight published tables for DNA, RNA and hybrids,
  strand and salt concentrations with seven corrections, mismatches and
  dangling ends. `{method: "gc"}` and `{method: "wallace"}` are the simpler
  formulas. `tm(seq)` with no options is unchanged. Differences from
  Biopython, each where it departs from the published values, are in the
  builtin's help.
- **Alignment files.** `read_alignment(path)` reads Clustal, Stockholm and
  PHYLIP (strict or relaxed names, interleaved or sequential) and tells which
  it is. The result is the record `msa()` gives, with Stockholm's annotations
  and Clustal's conservation line beside it. `alignments(path)` streams a file
  of many, such as Pfam, and `parse_alignment(text)` takes text.
  `write_alignment(alignment, path)` and `alignment_text(alignment)` write all
  three. `consensus` and `alignment_view` take such a record, and
  `distance_matrix` and `conservation_scores` count Stockholm's `.` as a gap.
- **A dark theme and colour-blind-safe palettes for plots.**
  `{theme: "dark"}` draws any plot for a dark page, including the plots that
  had only one look. `{palette: "okabe_ito"}`, `"viridis"` and `"cividis"`
  colour the groups or values of the plots that have them, with the steps
  matplotlib publishes; `layered_plot` takes the names beside its list of
  colours. A palette name that is not known gives a warning. On the dark theme
  every mark stands out at least 3 to 1 from the page: the colours that would
  not, such as the usual blue, are drawn lighter.
- **The marks of a plot say what they are.** Rest the pointer on a point of a
  volcano, MA, Manhattan, PCA, UMAP or scatter plot, a cell of a heatmap, a row
  of a forest plot or a step of a survival curve, and it shows the gene, sample,
  variant or cell and its values. They are in the SVG as a `<title>`,
  `data-label` and `data-value`; the drawing is the same. A plot names up to
  1,000 marks, the highest ranked when there are more; `names` sets another
  number and `name_col` the column of names.
- **`plot_grid` takes cells of unequal size, panels that span cells and one
  shared legend.** `{widths: [2, 1], heights: [1, 3]}` weights the columns and
  rows, `{layout: ["AAB", "CCB"]}` gives each panel its cells, and
  `{legend: "shared"}` draws the legend the panels have in common once. A plot
  specification is drawn to the shape of its cell. Without these options the
  figure is as before.
- **`save_pdf(plot, path, {width_mm?, height_mm?}?)`** writes a figure as a PDF
  with lines as lines and text as text, beside `save_svg` and `save_png`.
- **`lm` and `glm` take R's formulas in full.** `factor(x)`, text columns,
  interactions (`a:b`, `a * b`, `a / b`) and `- 1` for no intercept, in the
  text form and the literal, with `{reference: {col: level}}` in `lm` too.
  Results name their coefficients (`terms`) and the category each factor is
  compared with (`references`). `lmer` and `glmer` take `factor(x)` as well.
  `model_matrix(table, "~ batch + group")` gives the design matrix. Checked
  against R's `lm`, `glm` and `model.matrix` on 24 models.
- **Differential expression for any design.** `nb_fit`, `nb_test` and
  `nb_shrink` model RNA-seq counts as DESeq2's paper describes: shrunken
  dispersions, Wald tests of any contrast, tests against a fold-change
  threshold, outlier counts, independent filtering and shrunken fold changes.
  `gene_lm_fit` and `gene_lm_test` are moderated linear models for log values,
  with t and F tests. `vst` gives variance-stabilised counts and `tmm_factors`
  TMM scaling factors. In the `differential` package `rnaseq_de` and
  `moderated_de` go from counts, a sample table and a formula such as
  `"~ batch + condition"` to results in one call. Checked against DESeq2,
  apeglm, edgeR and limma; the differences are in the builtins' reference.
- **GSEA with accurate small p-values.** `gsea_multilevel` estimates p-values
  far below one in the number of permutations, with their error, as fgsea does;
  it has set size limits, says which sets it left out, and takes genes of equal
  score together, so that their order does not change the result. `gsea_plot`
  draws the running sum of a set and `running_enrichment` gives its numbers.
  `parse_gmt` reads gene sets from text. `gsea` is as it was.
- **Structures from mmCIF files, and more to work out from them.**
  `read_structure(path)` reads PDB and mmCIF, plain or gzipped, into the table
  `pdb_parse` gives; `mmcif_parse(text)` takes text. All three choose models and
  alternate locations (`{model: "all", altloc: "highest"}`) and can add the
  insertion code and occupancy. `torsion_angles(atoms)` gives phi, psi, omega and
  the side-chain angles, `solvent_accessibility(atoms)` the surface per residue
  or atom, `plddt(atoms)` AlphaFold's confidence, and `superpose(mobile, target)`
  the rotation and translation as well as the RMSD, for `transform_coords` to
  apply. The `structure` package has them as `torsions`, `surface`, `confidence`
  and `superposed`. Compared with Biopython.
- **Trees can be rooted, pruned, compared and written.** `tree_reroot`,
  `tree_midpoint_root`, `tree_prune`, `tree_ladderize` and `robinson_foulds`
  take the table of `nw_parse`, Newick text or a `neighbor_joining` tree.
  `nexus_trees` reads every tree of a Nexus file and `to_nexus` writes one;
  `to_newick` writes tree tables too. `neighbor_joining` takes an alignment,
  and `distance_matrix` has the models `k80`, `tn93`, `poisson` and
  `kimura_protein`. Quotes doubled inside a quoted Newick name are read as one,
  and `phylo_tree` draws quoted names without the quotes. Checked against ape and phangorn.
- **Aligned FASTA is an alignment.** `read_alignment` and `write_alignment` take
  it, and `distance_matrix`, `neighbor_joining` and `conservation_scores` take the
  table of `read_fasta`, with its names.
- **`to_table` takes a Matrix,** with the row names as a first column `name`, so a
  distance matrix can be saved with `write_csv`.
- **Figures in the terminal.** `bl` shows a figure as an image in terminals known
  to take them (Kitty, Ghostty, iTerm2, WezTerm, foot, mlterm).
  `--plot kitty|iterm|sixel|blocks` or `BIOLANG_PLOT` asks for one elsewhere,
  and `--plot unicode` keeps the Braille preview. Redirected output is the SVG,
  as before.
- **Mixed-effects models.** `lmer(formula, table, options?)` and
  `glmer(formula, table, family_or_options?)` fit linear and generalised (binomial,
  Poisson) mixed models as lme4 does, with the formula as text: random intercepts
  `(1 | g)`, correlated or uncorrelated slopes `(x | g)` and `(x || g)`, nested
  `(1 | site/subject)` and crossed groupings, `cbind(successes, failures)` outcomes (or `cbind(successes, trials - successes)`).
  lmer gives Satterthwaite degrees of freedom and p-values as lmerTest does; both give
  variance components, conditional modes, log-likelihood, AIC and BIC, and flag singular
  fits. Checked against lme4 2.1 and lmerTest 3.2 on twelve models (lme4's sleepstudy,
  Penicillin, Pastes, cake, cbpp and grouseticks, and simulated trials), converged
  tightly in R: estimates, standard errors, degrees of freedom and log-likelihoods agree
  to about 1e-6 or better. glmer's standard errors come from a Richardson-extrapolated
  Hessian, closer to the exact value than lme4's own finite differences (which differ
  from it by up to ~4e-5). The R importer translates `lmer()` and `glmer()` calls.
  Pure Rust, so it works in the browser build too.
- **SAS transport files.** `read_xpt(path, dataset?)` reads `.xpt` files, versions 5 (the
  format FDA submissions use) and 8 (long names, labels and strings), with variable and
  dataset labels; `xpt_members` lists a file's datasets. Dates and datetimes come as ISO
  text, SAS's missing values (`.`, `.A`-`.Z`, `._`) as nil. Tested against files written
  by R's haven. Works in the browser build too.
- **AnnData `.h5ad` and Cell Ranger `.h5` files.** `read_h5ad(path)` reads what Scanpy and
  CELLxGENE write: X sparse (CSR or CSC) or dense, obs and var with every column
  (categoricals, nullable integers, booleans and strings, pandas 3 string indexes), layers,
  obsm and raw. `read_10x_h5(path)` reads Cell Ranger 2 and 3+ matrices, keeping Gene
  Expression features by default as scanpy does. Pure Rust (the `hdf5-reader` crate, with
  h5py's LZF filter added), in native and browser builds: both HDF5 layouts, gzip, LZF,
  shuffle and Fletcher32. `read_anndata` takes a `.h5ad` file and `read_10x` a `.h5` file;
  Python and R imports of `read_h5ad`/`read_10x_h5`/`Read10X_h5` now translate to these.
  Files anndata wrote before 0.7 read too, as example datasets such as CELLxGENE's pbmc3k
  still use that layout. Tested against anndata 0.13 on eight files, and checked against
  anndata and scanpy on CELLxGENE's pbmc3k, scanpy's pbmc68k_reduced and 10x Genomics'
  PBMC 1k v3 matrix.
- **CRAM alignment files.** `read_cram(path, {reference, region})` reads CRAM 3.0 and 3.1
  (every 3.1 codec: rANS-Nx16, arithmetic, fqzcomp, name tokenizer) into the columns
  `read_bam` gives, and `cram()` streams them a container at a time. `reference` is the FASTA
  the file was compressed against; files that carry their own bases need none. A region
  reads only the containers the `.crai` index points to. A missing, unindexed or wrong
  reference (checked by MD5) is an error that says which; CRAM 2.x is refused with the
  samtools command that converts it, and `read_bam` given a CRAM points to `read_cram`.
  Tested against htslib 1.24 on every field of 470 reads and eight region queries.
- **mzML mass spectrometry files.** `read_mzml(path, {ms_level, peaks})` reads the spectra
  of an mzML file, one row each, with the header (MS level, retention time in seconds,
  polarity, precursor, isolation window, activation, collision energy, scan numbers) and
  the peaks as `mz` and `intensity` lists; `mzml_chromatograms` reads TIC and SRM
  chromatograms. 32/64-bit arrays, zlib, every MS-Numpress codec (alone or followed by
  zlib), shared parameter groups and `.mzML.gz`, in native and browser builds. Tested
  against pyteomics on ProteoWizard's example file and files written with psims.
- **SAS datasets.** `read_sas(path)` reads `.sas7bdat` files from any platform: 32- and
  64-bit, either byte order, uncompressed or compressed (`COMPRESS=CHAR` and `BINARY`),
  with variable labels, dates as ISO text and missing values as nil. Tested against files
  SAS wrote (pandas' test set, with pandas' expected values) and files haven wrote. Value
  labels kept in a separate format catalog (`.sas7bcat`) are not read yet.
- **SPSS, Stata, Excel and Prism files in the browser.** The browser build reads `.sav`,
  `.dta`, `.xlsx`/`.xls`/`.ods` and `.pzfx` files that the page hands over: the JavaScript
  SDK's `registerFile(path, bytes)` (with `unregisterFile` and `clearFiles`), or a bridge
  that answers `syncBytes` (the Node SDK reads the disk; the browser SDK takes
  `fetchBytesSync`). Reading spreadsheets adds 0.4 MB to the gzipped module; writing them
  stays native-only and says so.
- **GraphPad Prism files and drc-grade curve fitting.** `read_pzfx` and `pzfx_tables` read
  Prism's `.pzfx` tables as R's pzfx package does (replicates, mean/SD/N columns, row
  titles, excluded cells). `fit_dose_response` fits LL.4 and LL.5 log-logistic curves as
  R's drc does, with fixed parameters, standard errors and p-values; `effective_dose`,
  `back_calculate` (ELISA standard curves) and `predict_dose_response` give delta-method
  intervals. Back-calculation standard errors match `car::deltaMethod`; drc's own
  `ED(type = "absolute")` errors are wrong.
- **Medical coding.** `icd_normalize`, `icd_chapter` and `icd_match` (prefixes and ranges
  as case definitions) for ICD-10 and ICD-10-CM; `charlson_index` and `elixhauser_index`
  from one patient's codes or a long diagnosis table, with Charlson, Quan and van Walraven
  weights; and `atc_level` for drug codes. The comorbidity code lists give the same
  conditions as R's `comorbidity` on every 3- and 4-character ICD-10 code. No dictionaries
  are bundled.
- **More power and sample-size calculators, each checked against R.** `power_anova(k, f,
  {power: 0.8})` for a one-way ANOVA (pwr's `pwr.anova.test`, by the noncentral F);
  `power_survival(hr, {power: 0.8})` for a log-rank trial, giving events by Schoenfeld or
  Freedman and, with `p_event`, patients per arm (powerSurvEpi); and
  `power_cluster(delta, sd, m, icc, {power: 0.8})` for cluster randomised trials, with the
  design effect and n4means' small-sample correction (CRTSize). Each also turns a size
  into the power it gives.
- **Geary's C.** `spatial_gearysc(values, neighbours)` takes the same neighbour table as
  `spatial_moransi` and matches spdep's `geary`, one-way neighbour links included.
- **An unknown option is a warning.** A builtin that takes an options record
  says once, for each place in the script, when the record has a key it does
  not read: `volcano(t, {titel: "x"})` warns "volcano(): unknown option
  'titel' is ignored; did you mean 'title'?". The warning goes to stderr in
  `bl`, to Python's `warnings` and to the output of the C interface's SDKs.
  The keys each builtin reads are found in its source when the runtime is
  built, so the list cannot fall behind; the search follows a builtin into
  the methods of its helper types and into a list of options its dispatcher
  checks first, so `layered_plot`'s `x`, `y` and `layers` and the text
  plots' `format` are not reported. An unknown value where a builtin
  takes one of a few is an error that lists them: a heatmap colour scheme,
  and a `restriction_sites` enzyme that is neither a known name nor a site in
  IUPAC letters (a site such as `"GANTC"` still works).
- **Aligned reads from the readers have the aligned-read fields.** `read_bam`,
  `read_sam`, `bam()`, `sam()` and `read_cram` give, after the eleven SAM
  fields, `is_paired`, `is_proper_pair`, `is_mapped`, `is_unmapped`,
  `is_reverse`, `is_mate_unmapped`, `is_mate_reverse`, `is_read1`,
  `is_read2`, `is_secondary`, `is_qc_fail`, `is_duplicate`,
  `is_supplementary`, `is_primary`, `aligned_length`, `query_length`,
  `end_pos` and `interval`, as `aligned_read()` computes them. An
  AlignedRead also has `is_mate_unmapped`, `is_mate_reverse`, `is_qc_fail`
  and `cigar_ops`. `read_sam` given a BAM file says to use `read_bam`.
- **`cor_test(x, y, options?)`**, R's `cor.test`: the estimate, t statistic,
  degrees of freedom, p-value and Fisher-z confidence interval for Pearson,
  with `method` (pearson, spearman, kendall), `alternative` and
  `conf_level`. Checked against R 4.5.2 and scipy.
- **`quantile` takes a list of probabilities and R's nine types**
  (`{type: 1..9}`, default 7), each checked against R.
- **`translate` takes a genetic code and Biopython's options:** `{table: n}`
  for any NCBI table, `{to_stop: false}` to read through stops (shown as
  `*`), and `{cds: true}` to check a whole coding sequence. Checked against
  Biopython.
- **`to_record(value)`** gives the fields of a Variant, Interval, aligned
  read, Gene, Quality, Matrix, sparse matrix, k-mer, enum value or stream as
  a record.
- **`group_by` takes a key function:** `group_by(t, |r| r.depth > 30)`
  groups a table, list or stream by what the function gives.
- **`bed_intersect(a, b, {keep_b: true})`** keeps b's columns, as `b_chrom`,
  `b_start` and so on.
- **`chi_square_contingency` takes a Matrix; `sort` takes a Set; `read_tsv`
  takes `read_csv`'s options; `sparse_matrix` takes a table** (row/col/val
  triplets, or a wide numeric table with a text column of row names).
- **`date_add` moves months and years along the calendar:** 2024-01-31 plus
  one month is 2024-02-29. Weeks and singular units (`"day"`) are accepted.
- **`write_excel` writes `.xlsx` workbooks**, so results go back to collaborators in the
  format they asked for. `write_excel(t, "out.xlsx")` writes one sheet;
  `write_excel({"Table S1": a, "Table S2": b}, "supplement.xlsx")` writes one sheet per
  table, in the order given. Headers are bold and stay in view when scrolling, and
  columns are sized to fit. R's readxl and openxlsx read the result back with the same
  values and types, empty cells as `NA`.
- **Window functions work within groups.** `lag`, `lead`, `rank`, `row_number`, `cumsum`,
  `cummax`, `cummin`, `rolling_mean` and `rolling_sum` take a last argument `{by: "patient"}`
  or `{by: ["site", "arm"]}` and compute within each group in row order, as dplyr's
  `group_by() |> mutate()` does; rows keep their order. Values match base R's `ave()` on
  the same data.

#### BioLang from other languages

- **A C interface for SDKs** (`crates/bl-ffi`, `include/biolang.h`). Programs in C#,
  Dart, Go, Swift or any language that calls C can open sessions, run BioLang, call
  builtins and session functions, read and set variables, and stream what is printed.
  Values cross as JSON, with tags for sequences, tables, sets, matrices and NaN, so
  they convert both ways without loss. Sessions are numbers rather than pointers, values
  are copied, panics stop at the boundary, and bad input is an error rather than a
  crash. Each session runs on a thread of its own with the stack `bl run` has
  (`crates/bl-embed`), so a deep recursion is an error instead of a crash of the host,
  and `bl_session_interrupt` stops a running call from another thread. Sequences sent
  in are checked as `dna()` checks them. `sdk/conformance/cases.json` holds the cases
  every SDK must pass.
- **A .NET package** (`sdk/dotnet`, `BioLang`) over the C interface, with
  cancellation and a sample, for .NET 8 and later.
- **A Python package** (`crates/bl-py`, `import biolang`). Every builtin is a function
  of the module and a method of a sequence (`bl.DNA("ATGC").reverse_complement()`),
  called with Python values; `bl.Session` runs BioLang code with its own variables.
  pandas, polars and Arrow tables go in as Tables and come back with `to_pandas()` and
  the like, NumPy arrays become lists and matrices, and values Python has no type for
  are held and passed back unchanged. Errors raise `BioLangError`, warnings are Python
  warnings, printing goes to `sys.stdout` as it happens, and Ctrl-C stops a running
  call. One abi3 build serves Python 3.9 and later. Generated stubs list every builtin
  with its parameters, so editors complete them. A source distribution
  (`scripts/build-python-sdist.mjs`) installs with pip wherever Rust is. The `sdks` CI job runs the shared
  conformance cases through it and through the .NET SDK.
- **BioLang cells in Jupyter.** With the Python package, `%load_ext biolang` adds
  `%%biolang` cells: `-i` gives a cell Python variables, `-o` makes its variables
  Python ones, tables and plots are shown, and the cells share one session.
  `%biolang` runs one line.
- **Python: a `biolang.Value` reads its fields as attributes** (`v.pos`),
  `.to_dict()` gives them all, a stream is a Python iterator, and
  `Session.call` takes a function value as well as a name.
- **An R package** (`crates/bl-r`, `library(biolang)`), through extendr. `bl$name(...)`
  calls any builtin with R values, and `bl_eval()` runs BioLang code, with `bindings`
  for R values it should see. Vectors, named lists, data frames and matrices go in and
  come back as the same; `NA` is nil, a factor is its labels, `5L` is an Int and `5` a
  Float. Errors are `biolang_error` conditions with a `$kind`, warnings are R warnings,
  printing reaches the console as it happens, and Ctrl-C stops a running call. The
  engine thread never calls R. CI builds it and runs its tests and the shared cases.
- **An R source package that installs anywhere Rust is.** `scripts/build-r-package.mjs`
  copies in the engine crates and vendors every crates.io dependency, so
  `R CMD INSTALL biolang_X.Y.Z.tar.gz` needs neither this repository nor the network.
  Releases attach it.
- **Dart and Go packages** (`sdk/dart`, `sdk/go`) over the C interface. Both take and
  return their own language's values (`6.0` stays a Float, sequences, sets, tuples,
  tables and matrices have types), throw or return BioLang's errors with their kind and
  what was printed, and pass the shared cases. In Dart, `evalAsync` runs a call on a
  background isolate and `interrupt()` stops it from the UI isolate. A build hook
  compiles the engine for whatever Dart or Flutter builds, Android and iOS included,
  and bundles it, so `BioLang.open()` needs no path. Installed on its own (as from
  pub.dev) it instead downloads the library its release lists, checked against a
  recorded SHA-256, so no Rust is needed; `sdk/dart/flutter_example` is an
  app with an integration test, which passes on an Android emulator. In Go, the
  library is loaded at run time, a session can be shared across goroutines, and
  `EvalContext` interrupts a call when its context ends.
- **The Dart package fetches the engine when installed from pub.dev.** Each release
  attaches the C library for Windows, Linux, macOS, Android and iOS as single files, and
  `scripts/write-dart-prebuilt.mjs` lists them, with their SHA-256, in the package's
  `hook/prebuilt.json`; the build hook downloads and checks the one it needs, so no
  Rust is needed.
- **Every builtin is a method in the .NET, Go and Dart SDKs.**
  `session.GcContent(Wire.Dna("ATGC"))` (.NET), `s.GcContent(biolang.DNA("ATGC"))`
  (Go) and `session.gcContent(const Dna('ATGC'))` (Dart) call `gc_content`,
  with the builtin's summary, signature and example in the editor's help,
  as Python, R and JavaScript already could. Generated for every
  builtin by `scripts/generate-sdk-methods.mjs` from `bl metadata`;
  `Call` and `Eval` are unchanged. The .NET package now ships its XML
  documentation, and its `Call` no longer fails when one `JsonNode` is
  passed to a second call.
- **A method returns a .NET, Go or Dart type where the builtin has one.**
  `GcContent` gives a `double` (`float64` in Go), `Len` a `long` (`int64`,
  `int`), `Upper` a string, `Transcribe` an `Rna`, and `ToTable` a `Table`
  (`BlTable` in Dart), for the builtins whose metadata gives one return
  type that matches their signature. The
  rest return the wire value as before, and so do `Call` and `Eval`. The
  only conversion is an Int widened where a Float is expected; any other
  type is a `ReturnTypeError` naming the builtin and both types, such as
  `col_max returned Nil, not Float`. .NET gains `Dna`, `Rna`, `Protein` and
  `Table` types that pass back in as they are. In Dart, `int` and `bool`
  are `intBuiltin` and `boolBuiltin`, as those names are types there.
- **Every public member of the SDKs has a doc comment**, for the editor's
  help and the API pages: the JavaScript declarations (about 380 names),
  Python's value classes, the R functions and S3 methods, and the rest of
  .NET, Go and Dart. The R package now ships its manual pages (`man/`) and
  its README.
- **The C interface sends values with no wire form by handle:**
  `{"$handle": n, "type", "text", "fields"}`. Sending `{"$handle": n}` back
  gives the session's value itself, so a Variant made in BioLang can be
  passed to `is_snp`. Handles last until `bl_handle_release` or the session
  closes. Go's `Session.Release(o)`, Dart's `session.release(o)`, .NET's
  `session.Release(handle)` and React Native's `bl.release(value)` free one early.
- **iOS without Rust, for Flutter, .NET and Xcode.** Each release attaches
  `BioLang.xcframework.zip` (static libraries: device arm64, simulator arm64 and
  x86_64, with `biolang.h` and a module map) and a dynamic library per iOS target.
  The Dart package's build hook downloads the dylib for the target and checks its
  SHA-256, as on the other platforms, and Flutter wraps it in a framework (Dart's
  native assets cannot link a static library yet); `from_source: false` makes a
  checkout use it too. The NuGet package carries the XCFramework, and its
  `buildTransitive/BioLang.targets` links it into .NET for iOS and MAUI apps, where
  the SDK finds the engine in the app itself. CI runs Flutter's integration test,
  a .NET iOS app (Mono and Native AOT) and C programs on the simulator, and builds a
  .NET Android app.
- **React Native: `@biolang/react-native`** (`sdk/react-native`). A C++ TurboModule
  (New Architecture) over the C interface, for iOS and Android, with the JavaScript
  SDK's main surface: `BioLang.create()`, `evalValue`, `callValue`, `run`, their
  `Async` forms on a thread of their own with `interrupt()`, `BioLangError` with the
  error's kind, and every builtin as a method (`bl.gcContent(dna("ATGC"))`),
  generated with the other SDKs' by `scripts/generate-sdk-methods.mjs`. Ints past
  2^53 come back as `bigint`. `pod install` and the Gradle build download the
  engine from the release and check its SHA-256 (`native.json`); it works with
  Expo development builds. Its tests run the shared conformance cases through the
  JavaScript layer against the real library, and CI runs the example app on the
  iOS simulator and an Android emulator.
- **The SDK packages on each release and in their registries.** A `v*` tag attaches the
  Python wheels and source package, the R binary packages, the NuGet package and the C
  library for each platform (Android and iOS included) to the GitHub release, with
  `sdk-checksums.sha256`. Then the Python packages go to PyPI and the .NET package to
  NuGet, both by trusted publishing (no stored token) after a maintainer approves; the
  Go module gets its `sdk/go/v*` tag, which `go get` needs; and the R source package
  replaces `oriclabs/biolang-r`, which R-universe builds for Windows, macOS and Linux.
  npm and pub.dev are published by hand. The SDK READMEs and the book's chapter
  "BioLang from Python, R and Other Languages" give the registry commands first. The
  files come from `.github/workflows/sdk-builds.yml`, which can also be run by hand; it
  installs each package the way a user would and tests it.
- **The packages `bl` ships work in every SDK.** A release puts `packages/` beside
  `bl`, but Python, R, .NET, Go, Dart and phone apps have no such folder, so
  `import "statistics"` failed in all of them. The engine they embed now carries those
  packages (about 400 KB of source) and uses them when nothing of the same name is on
  disk, so a package you install or check out still wins.
- **Correctness through the SDKs.** The correctness suite's 14 tasks now also run
  with BioLang reached from Python, R, C#, Go and Dart, compared with references that
  use no BioLang (BioPython, Bioconductor): Python and R versions that mix BioPython,
  pandas, Biostrings and base R with the biolang packages, and the BioLang task
  scripts run through the .NET, Go and Dart SDKs (`benchmarks/correctness/validate_sdks.py`).
  All 70 agree. The one-liner cases run through the Python and R packages as well
  (`run_oneliners.py --sdk python,r`), and a CI workflow (`correctness.yml`) runs both
  for each release, or when started by hand.
- **`BioLangError` in the JavaScript SDK.** An error from the engine is a
  `BioLangError` (an `Error`) with `kind`, `message` and `hint`, as the
  other SDKs raise one, instead of a plain `Error`.
- **`buildInfo()` in the JavaScript SDK** returns what the WebAssembly module was built
  with: its version, builtin groups, extras and builtin count.
- **An AI assistant can use the session your Python or JavaScript program
  holds.** `biolang.mcp` and `biolang/mcp` offer the tools of `bl mcp`
  (the same names, descriptions and schemas, checked against
  `crates/bl-cli/src/mcp.rs` by the tests) over a live session:
  `tools(session)` gives the definitions and runs the calls for any model
  API that takes tools, and `serve(session)` runs an MCP server with the
  optional MCP SDK (`pip install "biolang[mcp]"`, or
  `@modelcontextprotocol/sdk` as an optional peer dependency). The SDK is
  loaded only when `serve()` runs. `reset_session` is listed but refuses by
  default, as the session belongs to the host program. See "From Python or
  JavaScript, with your live session" in `docs/mcp.md`.

#### The language, `bl` and the browser build

- **A failed run in the browser and npm engine keeps its figures.** `results`
  and `trace` now hold what was displayed before the error, as `output` already
  held what was printed. The C interface returns printed text after an internal
  failure too.
- **An Agent Skill that teaches AI assistants BioLang.** `skills/biolang/`
  is a `SKILL.md` for Claude Code, claude.ai, Claude Desktop and other tools
  that read Agent Skills: how to run code (`bl mcp` first, then `bl run`),
  the core syntax, the rules that most often break BioLang code (`/` gives a
  Float, `take` on a stream is eager, streams are one-shot, `each` returns
  nil, coordinates stay as stored, and others), and to look builtins up
  rather than guess them. `reference/` holds the grammar, about 120 builtins
  by task, the SDKs, the MCP setup and eleven complete programs.
  `scripts/check-skill.mjs` runs every BioLang block in it and compares what
  `bl` prints with what the text says, and CI runs it. `docs/mcp.md` says
  how to install it.
- **WASM builds are configurable, and a slim core build is published.**
  `wasm-targets.json` names each build and its features, and
  `node scripts/build-wasm.mjs --target <name>` (or `--all`, or `--features`
  with `--out` for a one-off set) builds it. The runtime's domain builtins
  are in groups: omics, genetics, clinical, plots, Excel, docs and NCBI.
  `bl-wasm`'s extras are features too: import, format, QC and language
  services. A group left out of the registry is unreachable, so the linker
  drops its code. Every existing build keeps everything.
  - **full:** what the website, books and notebooks use, as before.
  - **core:** the language, tables, statistics and sequences, 731 builtins,
    5.5 MB (2.0 MB gzipped). For embedding, as in BioPeek.
- **A module says what it is.** The build script puts a `biolang-build`
  custom section in each module, holding the target, features and version.
  `WebAssembly.Module.customSections` reads it before the module runs, and
  `build-info.json` beside the module says the same. A new export,
  `build_info()`, reports the builtin groups, extras and builtin count the
  module was compiled with.
- **A licence check.** CI's `licences` job runs `cargo deny check licenses` against
  `deny.toml`: every dependency of everything the workspace builds is under a
  permissive licence, none GPL, and a new one under any other licence fails the
  build. `bl-wasm` had no licence field; it is MIT like the rest.
- **JavaScript spellings.** Arrow functions are another way to write a closure:
  `xs |> map(x => x * 2)`, `(a, b) => a + b`, `() => 1`, with defaults, `...rest`
  and a block body in braces. `[1, ...xs, 4]` spreads a List, Set or Range into a list
  (record and call spread already worked), and spreading a string or a number is an
  error that says what to use instead. `null` is another name for `nil`. `given`
  conditions and `match` guards keep their `=>`: there `flag => ...` is still the
  condition. The JavaScript converter and the SDK builder handle all three.
- **`bl check` warns when `r.f()` names a field that holds a value.** `x.f(a)` calls
  the function `f(x, a)`, and a record's field is called only when it holds a function,
  so `r.count()` on `{count: 5}` called `count(r)` and failed with a confusing error.
  The warning says to write `r.count`. The book now documents chaining with `.`.
- **`bl check` finds misspelled names and wrong argument counts.** It used to stop at
  parsing, so `println(cuont)` or `len(xs, 2)` passed and failed only when the run
  reached it. It now reports names nothing defines, with the closest real name ("did
  you mean 'count'?"), builtins called with the wrong number of arguments or with
  named arguments, and calls to your own functions that miss a parameter. It exits 1
  on any of them. Names from `import "module"` are read from the module without
  running it. `bl run` prints the same findings as warnings before the script starts,
  and the language server shows them in the editor. The check found 22 real mistakes in
  the repository's own examples, now fixed.
- **A warning when a new list is thrown away.** Lists and records never change in place,
  so `push(xs, 2)` on a line of its own builds a new list and drops it. `bl run` and
  `bl check` now say so, with the line and the fix (`xs = push(xs, ...)`), and editors
  show it as a warning through the language server. It covers `push`, `pop`, `sort`,
  `sort_by`, `reverse`, `concat`, `unique` and `merge`, including the `xs |> push(2)`
  form, and stays quiet for the last line of a script, block or function, whose value
  is used.
- **Canonical names for builtins with two names** (`bl-runtime::aliases`). `typeof`,
  `to_string`, `to_table`, `ncols`, `inspect`, `csv`, `tsv` and `stats_normal_qq_plot`
  keep working, and their help now opens with "Alias of `type`." (and so on) followed by
  the canonical function's description. The canonical name's help lists its aliases,
  completions offer the canonical name rather than both, and `bl metadata` marks each
  alias with `aliasOf`.
- **Real help for the functions a first script uses**: `read_csv`, `len`, `map`,
  `filter`, `push`, `sort_by`, `plot` and about forty more had help that said only
  "BioLang core builtin." or gave argument names `arg1`, `arg2`.
- **Smaller additions the book already promised.** `record.field ?? default` gives the
  default when the record has no such field (only the access directly left of `??` is
  forgiven, so misspelled fields elsewhere are still errors). `map`, `filter`, `flat_map`,
  `reduce` and the other higher-order functions take a range as its list of numbers.
  `chunk(seq, 3)` splits a DNA, RNA, protein or string into pieces (codons). `into(x,
  "DNA")`, `"RNA"` and `"Protein"` convert text and transcribe between DNA and RNA.
  `max_phred` joins `min_phred`.

### Changed

- **`differential.de_welch` is the new name of `de_wald`,** which runs Welch's
  t-test on log counts and no Wald test. `de_wald` still works and is
  deprecated.
- **`concat` joins any number of arguments.**
- **The bytecode VM matches the interpreter on a missing key:** `r["k"]` is
  an error and `r["k"] ?? d` is `d`; the VM read any missing key as nil.
- **HTTPS trusts the operating system's certificates too.** Beside the
  Mozilla roots compiled into `bl`, connections now trust the system store, so
  a network whose TLS-inspecting proxy has its certificate installed in the
  system works without setup. `SSL_CERT_FILE` (a PEM bundle) and
  `SSL_CERT_DIR` are read in place of the system store when set. TLS is still
  rustls; nothing links OpenSSL.
- **The Rosalind solutions moved to a private repository.** Rosalind's FAQ
  asks that solutions not be published outside its site, so the 278 `.bl`
  files under `packs/rosalind-*/examples/` are no longer in this repository.
  The problem lists stay: each track's `pack.toml` (ids, titles, links,
  status, notes, which answers are asserted) and README. CI still runs every
  solution on every commit, in a new job, "Rosalind (private solutions)",
  which checks them out with a deploy key, copies them into the packs and
  prints each problem with pass or fail; without the key (forks) it says so
  and passes. `scripts/run-pack-answers.mjs` runs them, and the pack scripts
  treat a pack without `examples/` as private instead of failing. The
  workbench help index no longer carries the solutions' source.
- **WASM builds are link-time optimised.** Each build target picks a Cargo
  profile:
  - **wasm-release** (fat LTO, one codegen unit): for the full browser
    module and npm. It is 13.0 MB against 13.3 MB, and about 5% faster.
  - **wasm-small** (optimised for size): for the core build. It costs about
    35% in speed, a fair trade for an embedded console's small queries.
- **The site's Python and R equivalents are shown only where they were run and
  matched.** The one-liner suite now records the code each verdict is for, and
  `scripts/generate-equivalents.mjs` shows a Python or R pane only if the suite
  last ran exactly that code and got BioLang's value. A tab says BioPython or
  Bioconductor when it uses them, and plain Python or R otherwise. Any page can ask
  for cases by name (`<!-- verified-equivalents: ... -->`), and the generator stops
  if one cannot be shown; the sequences guide now has 17 such blocks.
  `scripts/check-generated.mjs` fails when a row of `cases.tsv` has no matching
  recorded run.
- **Ten new one-liner cases** (58 in all): GC content of a gene and with ambiguous
  bases, subsequences, base counts, translating a gene, codon counts, motif
  positions, GC skew, and mean and minimum Phred quality. Existing sequence cases
  now use BioPython and Bioconductor where those libraries have the function
  (`letterFrequency`, `pwalign::stringDist`, `MeltingTemp.Tm_Wallace`), and the
  reverse-complement and complement cases use a sequence that is not its own
  reverse complement.
- **Thirty-six more one-liner cases** (94 in all), each checked against BioPython
  and Bioconductor or, for statistics, SciPy and R:
  - motifs (consensus, IUPAC matching and counting);
  - alignment scores (`PairwiseAligner`, `pwalign::pairwiseAlignment`);
  - melting temperature, maximum Phred quality and canonical k-mer counts;
  - the common tests (Welch's t, Mann-Whitney, chi-square, Fisher, Pearson,
    Spearman, Kendall, Benjamini-Hochberg, quantiles, Kolmogorov-Smirnov,
    Kruskal-Wallis, one-way ANOVA), Hardy-Weinberg and TPM;
  - reading FASTA, FASTQ, BED, VCF and GFF files, the same example files the
    guides use (`SeqIO`, `readDNAStringSet`, `rtracklayer`, `VariantAnnotation`).
  The motif, alignment, k-mer, formats, intervals, population and statistics
  guides on the site show them beside BioLang's own examples. The correctness
  workflow installs SciPy, rtracklayer and VariantAnnotation for them.
- **The language book shows verified equivalents too.** The sequences, file
  I/O, intervals and statistics chapters ask for cases the same way the site
  does, and the generator fills them as a labelled code block per language,
  which also reads well in the PDF.
- **The guides' own examples have Python and R tabs where they were run and
  matched.** `benchmarks/correctness/blocks/` holds 201 examples from the
  sequences, formats, k-mers, motifs, alignment, intervals, population and
  statistics guides, the core, string, collections, tables, text,
  epidemiology and math builtins pages, the hello-genomics, FASTQ,
  streaming and enrichment tutorials, the patterns and performance
  cookbooks, and 71 from the language book's chapters, each with a BioPython/SciPy and a Bioconductor/R version.
  `blocks/run_blocks.py` runs all three and compares every `# =>` value and
  every printed line; the generator wraps the page's block in tabs only when
  both matched, and `check-generated.mjs` fails if a page's block was edited
  since its last run. The correctness workflow runs the blocks too.
- **Python and R code that reads `data/...` fetches the file itself.** Every
  compared pane and guide tab that reads an example file starts with a few
  lines that download it from https://biolang.dev/books/data/ when it is not
  already there, so the code runs as-is from `python` or `Rscript`. The
  one-liner and block suites run each language in an empty folder to prove it.
- **Guide notes that did not match what the code prints.** The checks found
  wrong values on the site: the sequences guide's translation and GC content,
  k-mer encodings shown as integers, reverse-strand motif hits, the quantile,
  correlation and fold-change comments on the statistics page, the TPM, RPKM
  and FPKM tables on the population page, a bootstrap that resampled without
  replacement, and filters that kept nothing on the formats page. Each now
  shows the value BioLang, Python and R all print.
- **`??` reaches past a missing key anywhere in a chain:** `a ?? m["x"] ?? 4`
  gives 4 when `a` is nil and `m` has no `x`. It is right-associative.
- **`bl fmt` refuses a file that does not parse,** with the parse error, and
  leaves it as it was (with `--stdout`, `--check` and in place).
- **A service that cannot be reached is answered from the cache, with a warning.** When a
  web API call fails for lack of a connection, a timeout, or a service still busy or down
  after the retries, its last cached answer is used if one exists (up to 30 days old),
  and `bl` says so where it happens and again in the run's closing line, with the
  answer's age. `bl run --events` lists these answers in a `staleCache` field. A service
  that answers, even with "not found", is never replaced by the cache.
  `BIOLANG_API_STALE=0` switches this off; `BIOLANG_API_STALE_MAX_DAYS` sets the age
  limit. Expired cache entries are now kept until the cache's size limit needs the space.
- **The live API check runs nightly, and checks refusals too.** It used to run weekly. It
  now never uses the response cache. New cases check that NCBI's refusal of a bad
  database name arrives as an error rather than as no results, and that an RCSB search
  with no hits returns an empty list. The tracking issue gets a new comment only when the
  failures change.
- **`bl doctor` is faster, can't hang, and is easier to read.** Its checks ran one after
  another with no time limit, so it sat silent for ten seconds or more, and indefinitely
  if `docker info` or a Python import stalled. They now run together, each stopped after
  15 seconds and reported as not answering, so the check takes as long as its slowest
  probe (about 4 s instead of 11 here). A live line on a terminal says what it is still
  waiting on. The report opens with a summary (ready, on a fallback, needing setup),
  shows each capability on one line with ✓, ! or ✗ in colour on a terminal, and ends with
  a "To set up" list. Piped output stays plain text.
- **Colour only where a person is looking, and `--color` to choose.** `bl run`, `bl test`,
  notebooks, `bl upgrade` and the runtime's own warnings wrote colour codes even into a
  pipe or a log file. Colour is now on only when the output is a terminal and `NO_COLOR`
  is unset; `FORCE_COLOR` turns it on, and `--color auto|always|never` overrides both.
  Live progress lines (`read_fastq`, `kmer_count`, sorting a stream) appear only on a
  terminal. On a terminal, errors show their kind in bold red with a red caret under the
  source, and a printed table gets a bold header, a dim type row and rules, and grey
  missing values. Text a script prints is never coloured, and piped output is plain.
- **Every archive and package carries `LICENSE` and `THIRD_PARTY_NOTICES.md`.**
  The release archives had only `LICENSE`. The notices cover the code and
  tables from Seurat, Spotify Annoy and Biopython that are compiled in.
  `THIRD_PARTY_LICENSES.txt`, new beside them, has the licence texts of the Rust
  crates each build links, of the C code and data those bundle, and of the Rust
  standard library.

### Fixed

- **A plot specification keeps every option.** Asked for with
  `{format: "spec"}` (or as HTML), `umap_plot`, `pca_plot`, `violin`,
  `dot_plot`, the heatmaps, `volcano` and `ma_plot` lost their palette, and
  `pca_plot`, `volcano` and `ma_plot` also the theme and texts. Such a figure,
  drawn later or in `plot_grid`, is now the one the same call draws as SVG.
- **The axes of `umap_plot` are named by the columns drawn**, not guessed from
  the title: `{title: "Subset"}` turned "UMAP 1" into "Dim 1". Columns `x` and
  `y` with a title that names no embedding are called `x` and `y`. A list of
  records may have the same columns as a table (PCA and t-SNE ones were drawn
  at the origin), and a point without a coordinate is left out.
- **An `anova` of groups that do not vary** has an infinite F and p = 0 when
  the groups differ, where p was NaN. When all values are the same both are NaN.
- **`heatmap` refuses a row longer than the first.** Its last cells were drawn
  past the edge, over the colour scale. Shorter rows still leave cells empty.
- **An apostrophe inside a tree's name is a letter**, as in `(O'Brien:1,B:2);`.
  Only one at the start of a name opens a quoted name, and a quoted name that
  does not end is an error.
- **`plot_grid` accepts a panel with a text such as "x onset = 3".** It took
  the words for an event handler.
- **The outermost points of `volcano` and `ma_plot` are whole.** The edge of the
  plot cut them in half.
- `stats_associations`, `stats_scan` and the model diagnostics gave no error
  for a name in `exclude_columns` or `categorical_columns` that is not in the
  table, so a misspelled column stayed in the model. The diagnostics now also
  list a categorical column that has only one category, which they leave out.
- **A named colour stays that colour in a large scatter.** Above 20,000 points
  a scatter is drawn as an image, where `steelblue`, `#0af` and every other
  colour not written as `#rrggbb` came out black. All the forms SVG takes are
  now read the same on both sides.
- **JavaScript: a WebAssembly trap no longer poisons the process.** A trap (a
  recursion about 200 deep gives "memory access out of bounds") left the module's
  memory corrupt, and every later call, in any session and in each new
  `BioLang.create()`, failed with the same bare `RuntimeError`. Now every session on
  that module throws an error saying the module stopped and why, nothing more runs
  in it (not even `dispose()`'s free), and in Node the next `BioLang.create()` loads
  a fresh module. In a browser, reload the page or start a new Worker.
- **More builtins that crashed, refused valid input or did nothing.**
  `kaplan_meier` with no events list and `sample(list)` with no count
  panicked. `write_parquet` refused gzip, zstd and lz4, and wrote text as bytes
  that came back as lists of numbers. A seeded `gen_int` could fall outside its
  range, and `gen_str` derived every letter after the first from it. `memoize`,
  `once` and `time_it` called directly returned the function unchanged, and
  the `@once` and `@time_it` decorators did nothing; all three wrap now.
  `pipe_fuse` returned its list untouched. `flank` refused a table of
  intervals. `write_gff` wrote a missing score as `nil`. `write_anndata`
  refused a dense matrix. `heatmap` drew a gene-name column as data.
  `abs_path` on Windows gave a `\\?\` path. `biocontainers` resolved the
  tag "latest", which most images lack, and sorted versions as text.
  `guide_gc` refused a DNA value.
- **`a |> f(c: 5)` is exactly `f(a, c: 5)`.** A named argument after a pipe
  was passed by position, so it went to whichever parameter came next, and a
  `...list` spread was passed as one list. Pipes, method calls and direct
  calls now share one way of reading arguments.
- **`@memoize`, `@vectorize`, `@validate` and named returns apply to every
  call.** They took effect only through a pipe or a higher-order builtin; a
  plain `f(x)` ignored them. Likewise an `async fn` called directly now
  returns a future for `await`, as it did through a pipe. A memoized recursive function also kept only its
  outermost result, so `fib(25)` ran its body thousands of times.
- **A builtin such as `map` evaluates its arguments once.** A direct call
  evaluated every argument twice, so `map(read_csv(path), f)` read the file
  twice.
- **`from "lib/qc.bl" import check_quality` binds only `check_quality`.** It
  imported every top-level name of the module first. A struct named in the
  list keeps its constructor and methods.
- **`impl Trait for Type { ... }` parses, and trait methods can declare `->
  Type` and a default body.** A type implementing the trait gets the default
  of any method its `impl` leaves out; a method with no default is still
  required, and an `impl` of an undeclared trait is an error.
- **Struct fields take their defaults.** `struct Q { a, b = "x" }` then
  `Q { a: 1 }.b` failed with "no field 'b'", and `Q(1)` and `Q(a: 1)`
  returned nil. Both forms now fill in defaults, take values by position or
  name, and report a missing, unknown or doubled field.
- **A negative index out of range reports the index as written**:
  `index -5 out of bounds (len 2)`, not `index 18446744073709551613`. Lists,
  strings, tuples and table rows all count negative indices from the end, a
  string by characters rather than bytes, `xs[-1] = v` assigns to the last
  item, and a range index such as `xs[-3..len(xs)]` counts from the end too.
- **`break`, `continue` and `return` in the wrong place say so.** A top-level
  `break` reported `Break: break` and a top-level `return 5` an empty
  `Return:`. They are now `SyntaxError: 'break' outside a loop` and
  `'return' outside a function` (use `exit()` to stop a script early). A
  `break` inside a function no longer escapes into the caller's loop.
- **`let and = 1` names `and`** in its "reserved word" error, where it said
  `'&&'`; likewise `or`.
- **`xs.where(...)` filters,** as the alias of `filter` it is registered as.
  It crashed the interpreter.
- **The REPL honours `--color never|always|auto` and `NO_COLOR`,** and is
  plain when its output is piped. Its colours were fixed.
- **`NO_PROXY` / `no_proxy` is honoured** by every request BioLang makes: a
  comma-separated list of host names (each also covering the names under
  it), `host:port`, IP addresses, address blocks such as `10.0.0.0/8`, or
  `*`. Loopback addresses are always reached directly.
- **Every request goes through the configured proxy.** `bl update`, remote
  scripts, `bl data` and lesson downloads, and `read_csv` of a URL connected
  directly whatever the proxy settings said.
- **An unsupported proxy setting is reported.** A `socks5://` or `https://`
  proxy address was silently ignored; `bl` now warns once and tries the next
  proxy variable.
- Editor completion offered nothing after any earlier `.` in a file (a full
  stop in a comment, a decimal, an earlier `x.len()`): the language server
  took the last dot anywhere before the cursor as a member access. Only a
  dot directly before the word being typed counts now.
- `bl lsp` accepts `--stdio`, which many editors' language clients pass.
- **`write_fasta`, `write_fastq`, `write_bed`, `write_bedgraph`, `write_vcf`
  and `write_gff` compress a `.gz` or `.bgz` file.** They wrote plain text
  under the compressed name, which the readers then refused as an invalid
  gzip header. The output is BGZF, so gzip, samtools and tabix read it too.
- **`float(true)` is 1.0 and `float(false)` 0.0,** as `int` already gave 1
  and 0. It was a type error.
- **The tap pipe `|>>` runs what it is given.** `xs |>> |v| println(len(v))`
  never called the lambda, `xs |>> each |v| ...` failed with an ArityError,
  and `xs |>> println()` printed a blank line: the right side was evaluated
  on its own and its result called, with any error thrown away. It now
  applies like `|>` (the value goes in first, or `_` stands for it) and
  passes the value on; an error in it stops the pipeline. A lambda after
  `|>>` ends at the next pipe, so the pipeline carries on after the tap.
- **A trailing lambda ends at a pipe on the next line.** In
  `xs |> sort_by |a, b| b - a` followed by a line `|> map |x| x * 10`, the
  `map` became part of the `sort_by` lambda. A pipe on the same line still
  belongs to the lambda.
- **`flat_map` adds the rows of a table its function returns,** as it adds
  a list's items; the table itself was added as one item.
- **`collect()` takes a Set,** as the hint on `map` over a Set says to.
- **`++` joins two tables** as `concat` does, instead of an error saying
  Table and Table do not match.
- **`trim_quality` takes a FASTQ record's quality string** with a threshold
  and returns the trimmed string, as `mean_phred` already took it. A string
  was always read as the three-argument file form.
- **`nfcore_releases` lists every release.** It read GitHub's first page of
  30, so rnaseq's history stopped at 3.8.1.
- **`nf_to_bl` and `galaxy_to_bl` write BioLang that runs.** The pipeline
  had no name, stages were not `stage name -> ...`, parameters lacked
  `let`, and a `"` in an input or output ended its string. Each stage is
  now a record of its tool, container, inputs, outputs and command.
- **`wilcoxon` runs the exact test it chooses.** It picks R's exact test for
  untied groups of under 50 each, but the exact test refused more than 50
  observations in all, so two groups of 30 were an error. It now takes what
  R takes; for 30 and 45 a group its p-values match R's to 12 digits.
- **`index_of` finds an item in a list,** as the reference says; it took
  only text. Both forms give -1 when there is no match.
- **`count_by` on records says when no record has the field,** as it
  already did for a table, instead of counting everything under nil.
- **`kmer_count` lists k-mers with the same count alphabetically.** Ties came
  out in hash-map order, which changed between runs; a top-N count also
  chose which tied k-mers to keep at random.
- **`write_lines` ends the last line with a newline,** as Python and R
  write lines, so text appended afterwards starts a line of its own.
- **`fastq_stats` takes a path,** as `fasta_stats` does (`.gz` too). A path
  was read as FASTQ text and gave all zeros.
- **`resume_checkpoint` returns the value saved.** It returned the value's
  printed text, so `resume_checkpoint("k").genes` failed. Checkpoints are
  JSON now, and a write that fails is an error instead of being ignored. A
  checkpoint name is letters, digits, `-`, `_` and `.`; `"../x"` wrote
  outside the checkpoint folder and is refused.
- **Sums of nothing are 0.0, not -0.0.** `sparse_row_sums` of an empty row
  and `cell_qc`'s `total_counts` and `pct_mito` for a cell with no
  (mitochondrial) counts printed -0.0.
- **`round(x, places)` decides on the exact value of x.** A literal 2.675 is
  stored as 2.67499999..., which Python and R round to 2.67; BioLang scaled
  it to exactly 267.5 first and gave 2.68. Values that are exactly halfway
  still round away from zero (`round(0.125, 2)` is 0.13, `round(2.5)` is 3),
  where Python and R round them to even.
- **A deep recursion in WebAssembly is a RecursionLimit error.** Around 200
  nested calls the npm package's module ran out of its 1 MB stack and
  trapped with "memory access out of bounds", after which nothing in the
  process could use it; with more stack, the JavaScript engine's own stack
  ran out instead, between 170 and 335 calls. A call is now refused once the
  interpreter has used 2 MB of its stack, which keeps both short of their
  ends: about 200 levels of a small function, where native builds allow
  600. The module is linked with a 4 MB stack so builtins have room beyond
  that.
- **`await_all` runs in WebAssembly,** one future after another. It started
  a thread for each, which a browser build cannot do ("failed to spawn
  thread").
- **JavaScript numbers cross into BioLang as they do from the other SDKs.**
  `-0` is the Float -0.0 (it was the Int 0); `NaN`, `Infinity` and
  `-Infinity`, alone or in a matrix, are Floats instead of being refused;
  and a whole number past the Int range, such as `1e308`, is a Float.
  Whole numbers between 2^53 and 2^63 are still refused: pass a `BigInt`.
- **A plugin's operations can be called through its import name.** With
  `import "motif-finder" as mf`, `mf.find_motifs(...)` was "cannot call
  field 'find_motifs' on Record", though `let f = mf.find_motifs` worked.
- **A plugin operation named like a builtin is warned about.** Importing a
  plugin without `as` replaced a builtin of the same name, such as
  `consensus`, for the rest of the script without a word.
- **Python plugins run on Windows when `python3` is the Store alias.** The
  alias starts and exits with "Python was not found", and it counted as
  Python. BioLang now uses the first of `python3`, `python` and `py -3` that
  runs `--version` successfully.
- **`aligned_read` takes SAM's `*` for a read with no qualities.**
  `qual: "*"` was "seq length (4) must match qual length (1)"; the read now
  has no qualities.
- **`kmer_count` refuses k outside 1 to 32** instead of overflowing.
- **`subseq` shows a negative start as given** (-5, not a huge number).
- **`write_bed` takes Interval values, and `read_bed` keeps BED7–12
  columns** (`thick_start`, `thick_end`, `item_rgb`, `block_count`,
  `block_sizes`, `block_starts`), so a BED12 file reads and writes back
  unchanged.
- **The writers take a stream:** `write_fasta(fasta(path), out)` and the
  other writers. `write_fastq` warns once when it makes up qualities.
- **xz support is built in.** On Linux and macOS, `bl` and the engine's library linked
  the build machine's `liblzma` when it had one, so a binary copied to a machine
  without it could fail to start, and the Python wheel could not be built without
  bundling it. xz is now compiled in, as zstd and bzip2 already were.
- **`glm` fits a binomial model whose outcome a predictor separates, with a warning,
  as R does.** When every row with some value of a predictor had the same outcome, it
  stopped with "the predictors are collinear", which they were not. It now gives the
  (very large) estimates and its existing warning that the fitted probabilities
  reached 0 or 1, so the estimate and interval for that predictor mean nothing.
  Predictors that are combinations of each other are still refused as collinear.
- **An error raised in an imported module is shown at its own line.** Its position was
  read against the text of the file being run, so an error in `lib/qc.bl` line 4 was
  shown at some unrelated line of `main.bl`. The message now names the module and
  shows its line, and a stack frame shows the file its call is written in.
- **`r["key"] ?? default` gives the default for a key the record does not have**, as
  `r.key ?? default` already did for a field. It raised "key not found".
- **`"\x41"` is the character `A`.** `\x` and two hex digits, 00 to 7F, give an ASCII
  character, as in Rust and Python; any other `\x` is an error. The four characters
  were kept as written.
- **`split(s, "")` gives the characters of `s`.** It gave an empty string at each end
  as well: `["", "A", "B", "C", ""]`.
- **`variant_summary` and `enrich` give ties a fixed order.** Rows with equal values
  came out of a hash table in a different order on each run. `variant_summary` keeps
  chromosomes with equal totals in the order first seen, and `enrich` keeps gene sets
  with equal p-values in the order given. The builtin appendix said
  `variant_summary` returns a Record; it returns a Table.
- **`tpm(counts, lengths)` takes a table of gene and count with a table of gene and
  length**, as documented. The list form answered first and refused the tables.
- **`bar_chart` draws a list of records whose field names it does not know**, such as
  `{category, count}`, from the first text field and the first number, and the `label`
  and `value` options name the fields. Such records were skipped without a word, as
  was a list of numbers, which now draws a bar for each, labelled by its index.
- **`heatmap_ascii` labels the rows of a table with its text column** (or the column the
  `label` option names). The column was drawn as blank cells and the rows were called
  row0, row1 and so on.
- **`go_annotations` takes a gene symbol**, looked up as its reviewed human UniProt
  entry. QuickGO takes only IDs, so a symbol got HTTP 400.
- **`pdb_entry` finds the organism of an entry that starts with DNA.** Only the first
  polymer entity was read, so 1TUP, two DNA strands and then p53, had none.
- **The builtin appendix**: `group_by` returns a Map; `print` adds no newline, and `println` does. The help gave `boxplot`,
  `heatmap_ascii`, `quality_plot` and `dotplot` as returning a string; they print and
  return nil, or return the SVG with `format: "svg"`.
- **`read_fasta` and `fasta` type a protein sequence as Protein and an RNA one as RNA.**
  Every sequence was DNA, so a protein file gave each protein a GC content. A record is
  Protein when it has a letter no nucleotide code uses (E, F, I, J, L, O, P, Q, Z or
  `*`), RNA when it has U and no T, and DNA otherwise; IUPAC codes and X masking stay
  DNA. A protein's `gc` is nil.
- **`to_table` accepts the list `read_vcf` returns**, with the columns `chrom`, `pos`,
  `id`, `ref`, `alt`, `qual`, `filter`, `info` and `genotype`, and `het_hom_ratio`
  accepts that table.
- **`write_vcf` writes a variant's INFO as it was read**, not as `_raw=DP=10`, and
  writes its genotype in a sample column.
- **A lazy `map`, `filter`, `flat_map` or `scan` on a stream calls its function only
  for values that are taken.** The function ran ahead on a worker thread, so one with
  side effects (printing, say) ran more times than values were taken, and its output
  could appear after the pipeline's result had been printed.
- **`count_by` lists keys with the same count in the order they first appear.** They
  came out in hash order, which changed from run to run.
- **`{n:03}` in an f-string pads with zeros**, as in Python: `f"{7:03}"` is `007` and
  `f"{-7:04}"` is `-007`. The `0` was read as part of the width and the value padded
  with spaces, so a script naming reads `read_{i:03}` wrote `read_  7`; a FASTQ id ends
  at the first space, so every read got the id `read_`.
- **A whole-valued Float stays a Float through JavaScript's builder form.** JavaScript has
  one number type, so the `2.0` the converter wrote reached BioLang as the Int `2`, and
  `typeof(2.0 + 3)` converted and run gave "Int". The converter now writes
  `bio.floatLiteral(2)`, a new builder that always renders a Float (and may be a literal
  pattern).
- **`\{` and `\}` in an f-string are literal braces.** The lexer dropped the backslash
  before the parser saw it, so `f"\{n\} is {n}"` interpolated both and printed `3 is 3`.
- **`reduce` called directly takes its initial value before or after the function.**
  `xs |> reduce(0, f)` worked, but the same call written as `reduce(xs, 0, f)` failed with
  "Int is not callable". Both now take `reduce(xs, f, init)` and `reduce(xs, init, f)`.
- **BioLang converted to JavaScript computes what BioLang computes.** `transpileJavaScript`
  wrote BioLang's operators as JavaScript's, so `"ab" * 3` gave NaN, `if []` took the true
  branch, `true && nil` gave `null` instead of false, dividing by zero gave Infinity and
  `7 % 0` NaN rather than an error, `nil - 1` gave -1, `nil < 1` gave true, `1 << 62` gave
  1073741824 (JavaScript's bitwise operators use 32 bits), `"a" in {a: 1}` threw and
  `[1, 2] in [[1, 2]]` gave false, integers past 2^53 lost their last digits or threw when
  mixed with a number, and a missing `r?.a` gave `undefined`. These now go through helpers
  that keep BioLang's meaning (`bl.divide`, `bl.subtractValues`, `bl.moduloValues`,
  `bl.powerValues`, `bl.bitwiseValues`, `bl.compareValues`, `bl.containsValue`,
  `bl.multiplyValues`, `bl.truthy`, bigint literals), and an Int past 64 bits is an
  overflow error, as in BioLang. The builder form, used for constructs
  plain JavaScript has no form for, now gives the program's value rather than a run record,
  and a pipe used inside `+` or `==` keeps its parentheses (`"> " + (xs |> join(" "))` had run
  as `("> " + xs) |> join(" ")`). The equivalence check runs these cases and now compares
  builder-form corpus programs too: 271 corpus programs give the same value both ways,
  up from 199.
- **Printing from the JavaScript SDK.** What BioLang printed during `evalValue`, `callValue`
  or a direct call such as `bl.print(...)` was discarded. It now goes to stdout (Node) or
  the console (browser), or to an `onOutput` function given to `BioLang.create`.
- **Dates far outside the calendar.** `read_sav` and `read_dta` overflowed (a panic in
  debug builds, a wrong date in release) on a huge number in a date column, such as a
  sentinel value. Such numbers now stay numbers.
- **`++` in transpiled JavaScript.** `a ++ b` between two variables became JavaScript's
  `a + b`, which joins two arrays into a string. It now calls the SDK's `concatValues`,
  with BioLang's meaning.
- **`keywords()` in the JavaScript SDK** wraps the browser build's `list_keywords`, which
  had no SDK method.
- **Web pages are no longer cached as API data.** A maintenance or login page served with
  status 200 (sometimes labelled as plain text by a proxy) was cached and replayed for a
  day. Such an answer is now an error saying what came back. FASTA from NCBI and UniProt
  must start with `>`, so an error line is no longer returned as a sequence.
- **API answers missing what a client reads are errors, not empty values.** The error
  names the missing fields and quotes the service's own message when it gives one.
  Found while adding this: an NCBI search with a bad database name returned no results
  instead of NCBI's error; NCBI database information always had a count of 0; Ensembl's
  ortholog lookup used a retired path; an RCSB PDB search with no hits failed to parse.
- **Book examples that did not run.** Command-line values now use `--param` and
  `run_param()` (ch01); the R/Python bridge example runs against real R and Python
  (ch00b); per-chromosome summaries keep the chromosome and no longer divide whole numbers
  (ch05); the file-writing, sliding-window, ORF-finder and codon-usage examples read the
  bundled sample data and run (ch02, ch09, ch16); `nfcore_list` takes positional
  arguments (ch12); and the quality example's mean is 39.3, not 39.2.
- **An error inside an f-string points at its own line.** `f"{s.message}"` failing on
  line 40 was reported at line 1, column 1.
- **No "did you mean" for one-letter names.** Every one-letter name is one edit from every
  other, so `y` was offered `r` (and `py` by `bl check`). Two-letter names now allow one
  edit; longer names are unchanged.
- **The error-handling chapter matches the language.** It used `e.message` and `e.kind`, but
  the name after `catch` holds the message as a string; the examples now use `e`, and
  the "specific errors" example branches on the message.
- **`bl run` no longer starts a GPU before every script.** The run header
  looked for one to name it, which took about half a second: a one-line
  script took 0.6 s with the default `BIOLANG_GPU=auto` and 0.13 s with it
  off. A GPU is now looked for when a GPU operation first runs, and the run
  record names the device only if the run used one. `bl doctor` still
  reports the GPU.
- **`csv` and `read_csv` are now the same function**, as are `tsv` and `read_tsv`, and
  `ncol` and `ncols`. They had drifted apart: `read_csv` ignored `{stream: true}`, `csv`
  could not read URLs or the browser's in-memory files, and `ncol` refused a matrix.
- **Builtin help prefers the runtime's own description to the book's appendix.** Some
  entries had picked up the wrong column of an appendix table and read "2-3" or "1", and
  `len` was described as "Number of rows".

## [1.8.0] - 2026-12-06

### Added

- **Biostatistics for factorial, repeated and agreement designs** (`bl-runtime::biostat`,
  WASM-safe, each held to R in `biostat_conformance_tests.rs`): `anova_two_way`
  (Type 1, 2 or 3 sums of squares; Type 3 by default), `anova_rm` (with Mauchly's test
  and Greenhouse-Geisser and Huynh-Feldt corrections), `dunn_test`, `cohen_kappa`
  (unweighted, linear or quadratic weights), `icc` (one-way and two-way, consistency
  and agreement, single and average) and `bland_altman`.
- **Table variable dictionary & declared missing codes** (`bl-core::value::TableMeta`,
  `bl-runtime::table_meta`, WASM-safe): first-class SPSS/Stata-style dataset & column
  metadata (`set_dataset_label`, `set_var_label`, `set_value_labels`, `set_missing`,
  `set_measure`, `apply_missing`, `decode_labels`, `codebook`, `col_meta`). Metadata
  propagates across `select`, `drop_cols`, `rename`, `arrange`, `distinct`, `head`,
  `tail`, `slice`, `sample`, `filter_by`, `multi_filter_by`, `group_by`, `drop_null`,
  and `fill_null`. Column summaries (`col_mean`, `col_sum`, `col_stdev`, `col_min`,
  `col_max`, `group_stats`, `describe`, and `table1`) automatically exclude user-declared
  missing codes and decode value labels.
- **Pure-Rust SPSS `.sav`/`.zsav` and Stata `.dta` importers** (`bl-runtime::stat_formats`):
  `read_sav(path)` and `read_dta(path)` (Stata versions 114, 115, 117, 118, 119; SPSS
  uncompressed, bytecode-compressed, and ZLIB `.zsav`), populating `TableMeta` variable
  labels, value labels, declared missing codes, and measurement levels with zero C
  dependencies. Date and date-time columns are read as ISO 8601 text
  (`2024-01-15`, `2024-01-15T13:45:30`), which the date functions accept.
  Checked against files written by R's haven for every supported format.
- **Local MCP server (`bl mcp`)** (`bl-cli::mcp`): JSON-RPC 2.0 stdio Model Context
  Protocol server exposing deterministic BioLang `eval`, `run_file`, `codebook`,
  `inspect_table`, `list_variables`, `list_builtins`, and `reset_session` tools.
  An assistant's code is confined by default as a fetched script is under
  `bl run <url>`: files under the starting folder and network reads, no programs,
  environment or uploads. `--allow` and `--allow-host` widen it; `--trust` lifts it.
  Only replies reach standard output, so stray output cannot corrupt the protocol.
  `builtin_help` gives a function's real signature and example, `list_builtins`
  searches summaries ("epidemic curve" finds `epi_curve`), a plot comes back as a PNG
  image, and `--root` names the folder for assistants that start the server elsewhere.
  Setup for Claude Code, Claude Desktop, VS Code and Cursor is in `docs/mcp.md`.
- **Epidemiology & public-health builtins** (`bl-runtime::epi`, WASM-safe and verified
  against R reference values): `odds_ratio`, `risk_ratio`, `attributable_risk`,
  `mantel_haenszel` (RBG CI + CMH chi² + Woolf homogeneity test), `diagnostic_accuracy`,
  `incidence_rate` (exact Poisson-chi² CI), `prevalence` (Wilson CI), `age_standardize`
  (Fay-Feuer gamma CI), `survey_mean`, `survey_prop`, and `table1` baseline characteristics.
- **`bl-apis` disk response cache** (`~/.biolang/cache/apis/`, 24 h default TTL via
  `BIOLANG_API_CACHE_TTL_SECS`, opt-out via `BIOLANG_API_CACHE=0`). Skips loopback
  hosts and credentialed requests, and strips `api_key` values before hashing cache keys.
  Only JSON that parses is cached for JSON callers; the directory is kept under
  `BIOLANG_API_CACHE_MAX_MB` (512 MB by default).
- **Adaptive rate pacing** across Ensembl (`rest.ensembl.org`), KEGG (`rest.kegg.jp`),
  and UniProt (`rest.uniprot.org`) in addition to NCBI, plus `X-RateLimit-Remaining` /
  `X-RateLimit-Reset` header backoff.
- **Shared HTTP connection pool & configurable timeouts** (`BIOLANG_API_TIMEOUT_SECS`,
  `BaseClient::with_timeout`, and a 90 s default for `BioMartClient`).
- **Regression for rates and overdispersed counts** (`glm`, held to R's `glm` and
  `MASS::glm.nb` in `glm_count_conformance_tests.rs`): `{family: "poisson", exposure:
  "person_years"}` fits a rate model with the follow-up as an offset (`offset` takes a
  column that is already its log), and the new families `quasipoisson` and
  `negative_binomial` handle counts more variable than Poisson allows. Count models
  report rate ratios with confidence intervals, and the negative binomial reports theta
  with its standard error.
- **Categorical predictors and odds ratios in `glm`** (held to R in
  `glm_factor_conformance_tests.rs`). A text column, or a coded column declared nominal
  or ordinal with `set_measure`, enters as categories compared with a reference: the
  first in order, or the one `{reference: {region: "west"}}` names. Terms are named as R
  names them (`sexmale`, `edusecondary`, using value labels). Logistic models now report
  term names, odds ratios with Wald intervals, the null deviance, and a warning when a
  predictor separates the outcomes completely.
- **Outbreak investigation tools** (`bl-runtime::outbreak`, WASM-safe, held to R and
  lubridate in `outbreak_conformance_tests.rs`): `epi_week` (ISO weeks, or CDC MMWR weeks
  with `"mmwr"`; checked on every day across eleven new years), `age_group` (bands from
  their lower bounds, as `cut(right = FALSE)`), `epi_curve` (counts per day, week or month
  with the empty periods kept, optionally one column per group) and `attack_rates` (the
  food-history table: attack rates, risk ratios with intervals and Fisher's exact p).
- **Excel and OpenDocument import** (`read_excel`, `excel_sheets`; pure Rust through the
  `calamine` crate, behind the `excel` feature that `native` turns on). A sheet is chosen
  by name or position; whole-number columns read as Int, dates as ISO text, and empty
  cells and Excel errors as nil, as R's readxl reads them (`excel_tests.rs`).

### Changed

- **Help for 189 statistics, epidemiology and table builtins.** Completion, hover text
  and `bl metadata` showed these as `glm(arg1, arg2, arg3?)` with no description. Each
  now names its arguments, says what it returns and has a one-line summary, and a test
  holds every signature to the number of arguments the runtime accepts.

### Fixed

- **Confined runs no longer refuse files reached through a link to their folder.** On macOS
  `/var` is a link to `/private/var`, so under `bl run <url>` or `bl mcp` a script's own
  folder could be named in a form the folder check took for outside. Links are now resolved
  before a path is refused; a path that leads outside is still refused.
- **A misspelled `glm` option changed the model.** `{familly: "poisson"}` was ignored and
  the default family is binomial, so a count model was fitted as a logistic one without
  a word. An unknown option is now an error that lists the options.
- **Declared missing codes were fitted as data in `lm` and `glm`.** A column with
  `set_missing(t, "age", [999])`, or one read from SPSS with missing codes, had its 999s
  used as ages. Model rows now leave them out, as they leave out nil.
- **`describe()` reported the population standard deviation** (dividing by n), so its
  `std` column disagreed with `stdev()`, `col_stdev()`, R's `sd` and SPSS for the same
  column. It now divides by n - 1, and gives nil for a column with a single value.

## [1.7.2] - 2026-12-05

### Added

- **`gc_content(seq, {ambiguous: "count"})`** returns G and C over the full
  length, counting `N` and every other letter as a base that is not GC. This
  is the value Bioconductor's `letterFrequency(x, "GC", as.prob = TRUE)`
  gives, for checking a result against an R pipeline. The default,
  `{ambiguous: "remove"}`, is unchanged.

### Changed

- **`gc_content()` now computes GC over bases with known GC state:
  `(G + C + S) / (A + T + U + G + C + S + W)`.** Ambiguity codes whose GC
  state is unknown (`N`, `R`, `Y`, `K`, `M`, `B`, `D`, `H`, `V`) and gaps
  (`-`) are excluded from the denominator, matching Biopython's
  `gc_fraction(..., ambiguous="remove")` so assembly gaps no longer deflate
  GC content (e.g., `gc_content(dna"GGNN")` is now `1.0` instead of `0.5`;
  all-`N` sequences return `0.0`). Use `n_content()` for N-fraction.
- **Every builtin that reports a GC fraction now uses that one definition.**
  `base_counts().GC`, `qc_report().gc_mean`, `read_stats().gc_content`,
  `gc_per_read()`, `guide_gc()`, the windows of the sequence `gc_bias()`, the
  bins of the BAM `gc_bias()` and the GC line of a file preview each counted
  G and C over the full length, so a read with Ns had two GC values depending
  on which function was asked. Results change only for sequences holding `N`,
  another ambiguity code or a gap. To count GC bases, multiply by the number
  of known bases, not by the length.

### Fixed

- **`reverse_complement()` and `complement()` complement the IUPAC ambiguity
  codes.** `R` and `Y`, `K` and `M`, `B` and `V`, `D` and `H` are each other's
  complements, and they were left as they were: `dna"ATCGDDDD"` came back as
  `DDDDCGAT` where `HHHHCGAT` is right. Sequences of plain A, C, G, T (or U)
  and N are unaffected.

## [1.7.1] - 2026-12-05

### Added

- **Region reads from indexed files.** `read_bam`, `read_vcf`, `read_bed`,
  `read_gff` and `read_fasta` take a region as a second argument,
  `read_bam("sample.bam", "chr17:7661779-7687538")` or `{region: "..."}`, and
  read only the blocks the index points at instead of the whole file. On a
  2-million-variant VCF a region read took about 15 ms against 12 s for the
  whole file, and returned the same rows as filtering it. Regions are written
  as samtools writes them: 1-based, both ends included, for every format. A
  deletion or structural variant that starts before the region and runs into
  it is included. Asking for `1` in a file that says `chr1`, or `chrM` in one
  that says `MT`, is an error that names the difference, not an empty table.
  A second argument that is neither a region nor a mode (`{reg: ...}`, a
  number) is an error instead of a silent read of the whole file. VCF, BED
  and GFF files are read through a `.tbi` or a `.csi` index.
- **Region streams.** `bam()`, `vcf()`, `bed()`, `gff()` and `fasta()` take
  the same region, `bam("sample.bam", "chr1")`, and return a stream that
  decodes each record as it is asked for. A whole chromosome of a
  whole-genome BAM or a population VCF then costs the memory of one record,
  where `read_bam` would hold every row at once. The index, the header and
  the sequence name are checked when the stream is made, so a mistake is an
  error there and not an empty stream later.
- **`bl run --trace`** prints, after the run, one line per `|>` stage: the
  rows or items it was handed, what it passed on, and the time it took. The
  stage where a pipeline ran out of rows is marked, a stage that failed is
  shown as failed, and a stage inside a function that ran many times is one
  line with totals, with the number of runs that failed. Stages are listed in
  the order they started, and a stage inside a function imported from another
  file is shown against that file. The script does not change. With `--events` the same
  facts are emitted as `pipe_stage` events for an editor to place beside the
  source. Streams are not counted, because counting would consume them.
- **`nls(x, y, model, start)`** fits a model you write as a function to data
  by nonlinear least squares: Michaelis-Menten kinetics, dose-response
  curves, growth and decay. `start` names the parameters,
  `nls(s, v, |c, p| p.vmax * c / (p.km + c), {vmax: 5, km: 1})`, and the
  result carries `params`, `std_errors`, `fitted`, `residuals`, `rss`,
  `sigma` and `df`. `x` can be a table, and the model then receives a row.
  Checked against all 27 NIST nonlinear datasets: 27 fit from NIST's nearer
  starting point and 25 from the farther one, to between 6.6 and 11 matching
  digits. A search that ends on a flat region, or finds no minimum, is an
  error that says so, not a result. A division by zero in the model is a
  point the search steps around; anything else it raises, including Ctrl+C,
  ends the fit and is reported as itself.
- **Warnings for interval inputs that cannot mean what was intended.**
  `intersect`, `subtract`, `closest`, `bulk_overlaps` and the two-table
  `bed_*` functions warn when one input says `chr1` and the other `1`, so
  that nothing can overlap, and the first three warn when one table has BED columns and the other GFF columns, whose
  starts differ by one for the same base. `chrM` against `MT` is recognised
  as the same mismatch. Each warning is printed once per
  run and results are unchanged; two runs on different threads of one host
  keep separate counts. With `--events` a warning is a `warning`
  event; on stderr it is coloured only when stderr is a terminal. The convention is read from the column
  names `read_bed` and `read_gff` produce, so a table whose columns were
  renamed is not judged.
- **`strip_chr()` and `add_chr()` take a table** and return a copy with its
  `chrom`, `chr` or `seqid` column renamed, which is the fix the warning
  above suggests.
- **`read_bigwig(path, region?)` and `bigwig(path, region?)`** read bigWig
  signal tracks (ChIP-seq, ATAC-seq and RNA-seq coverage): the first as a
  table of `chrom`, `start`, `end` and `value`, the second as a stream for a
  track too large to hold. A bigWig is its own index, so a region read
  decompresses only the blocks that can hold the region. All three wiggle
  layouts, compressed or not, in either byte order. The reader is BioLang's
  own, with no C library behind it, and is checked against files written by
  `bigtools`; on a 100,000-interval track the two return the same intervals.
- **`index_file(path)`** writes the index a region read needs: `.bai` for a
  sorted BAM, `.fai` for FASTA, `.tbi` for bgzip-compressed VCF, BED and GFF.
  It refuses unsorted input and plain gzip, and says which. A `.bai` or
  `.tbi` cannot address a position past 512 Mb, which wheat, barley and
  several amphibian chromosomes exceed: for such a file it writes a `.csi`
  instead, and `index_file(path, {format: "csi"})` asks for one outright.
- **NIST StRD numerical verification suite (31 datasets, 29 of them through a builtin)**
  (`crates/bl-runtime/tests/nist_strd_tests.rs`, `tests/data/nist-strd/`), checking `mean()`,
  `stdev()`, `cor()`, `pearson_correlation()`, `anova()`, and `lm()` against NIST's certified
  values on every commit.
- **Bio format & genomic interval conformance suite (`hts-specs` / `bedtools` / GFF3 / FASTA / FASTQ)**
  (`crates/bl-runtime/tests/bio_conformance_tests.rs`), verifying half-open interval algebra,
  multi-member `.gz` readers, SAM/BAM binary parity, GFF3 `##FASTA`, and adversarial FASTQ on
  every commit.
- **A weekly live check of every API client** (`.github/workflows/api-health.yml`,
  `scripts/api-health/`). It calls each client against its real service,
  checks that the fields that matter are filled in, and keeps one issue
  labelled `api-health` open while anything fails. It runs on a timer and on
  demand, never on push. Run it by hand before a release with
  `node scripts/api-health/run.mjs --bl target/release/bl`.

- **`bl doctor` lists the programs the transfer functions need.** A new
  "File transfer and cloud storage" section shows whether `aws`, `gsutil`,
  `rsync`, `scp`, `ascp`, `prefetch` and `fasterq-dump` are installed and
  which functions depend on each. `download`, `upload`, the HTTP functions
  and `ftp_*` are built in and need nothing.
- **`bl run` warns before a script starts when a program it calls on is
  missing**, for example `s3_download()` without the AWS CLI, instead of
  failing when the call is reached.

### Changed

- **Passing a table no longer copies its rows.** A table handed to a
  function, bound to a second name or returned from one shares its rows;
  they are copied only when one of the holders changes them.
  Passing a 200,000-row table to a function 300 times took 55 s and now
  takes half a second.
- **Values take about a quarter of the memory they did.** Every table cell,
  list item and variable is one value; its size goes from 208 bytes to 56.
  Passing a function no longer copies its body.
  A list of four million numbers peaks at 440 MB where it took 1.6 GB, and a
  million calls of a small function run in half the time.
- **Ctrl+C in the REPL now says how to leave, and a second press leaves.** It
  used to print `^C` and nothing else, so a new user had no way to find
  `:quit` or Ctrl+D from the prompt. A line typed in between starts the count
  again, so clearing a mistyped line never quits.
- **`quit`, `exit` and `help` work in the REPL without the colon.** `quit`
  was reported as an undefined variable with the hint "did you mean 'cut'?",
  and `exit` and `help` printed `<builtin exit>` and `<builtin help>`. A
  variable you have given one of those names is still a variable.
- **Ctrl+C while a statement is running stops the statement and keeps the
  session**, with its variables and history. It used to end the process. A
  single builtin that runs for a long time does not see the request until it
  returns; a second Ctrl+C ends the process as before. A script piped in on
  stdin is unaffected: there Ctrl+C still ends it at once.

### Security

- **Credentials are not sent on after a redirect from https to plain http.**
  They were dropped only when the host changed. A `Host` header is dropped on
  a redirect to another host too, and only 301, 302, 303, 307 and 308 are
  followed: a 300 or 304 carrying a `Location` used to be.
  Once dropped, credentials stay dropped for the rest of a redirect chain; a
  second hop on the new host used to get them back.
- **`unzip` limits what a whole archive may unpack to (64 GiB).** The limit
  was per member, so an archive of many members could still fill a disk.
- **Search text is escaped in Galaxy, Reactome and GTEx requests.** A query
  containing `&` or `#` could add its own parameters to the request.
- **A confined script can no longer open a database outside its folder.**
  `sqlite("file:///...")` named a file in address form, which the path check
  skipped as a URL and SQLite then opened. Under a confined policy SQLite now
  reads its argument as a plain file name, and every file builtin refuses a
  `file:` address.
- **`--allow-host` now holds across redirects and for addresses BioLang
  chooses.** Each redirect is put to the policy before it is followed, in the
  HTTP builtins and in every API client, so an allowed host cannot pass a
  request on to one that is not allowed. `bio_fetch` and `ref_genome` check
  the address they download from.
- `bl install --git` refuses a host that begins with `-` and a branch name
  containing control characters.
- `unzip` writes each member straight to disk instead of holding it in
  memory, and stops at 64 GiB per member.
- A refused one-argument `download()` no longer creates `~/.biolang/downloads`.
- The import check and the module resolver now find the home folder the same
  way, so they agree on where installed packages live when `USERPROFILE` is
  overridden on Windows.
- **`download()` and `ftp_download()` could write outside the downloads
  folder.** With no destination given, the file name came straight from the
  address, and on Windows a name containing `..\` was followed. The name is
  now a plain file name, and a script confined to a folder cannot have a
  download written outside it.
- **A confined script could open any SQLite file on the machine** through
  `ATTACH` or `VACUUM INTO` in `sql()`. Under a confined policy a connection
  now allows no second database.
- **`bl install` trusted the names and addresses in `biolang.toml`.** A
  dependency name with `..` in it removed a folder outside the packages
  directory, and a git address beginning with `-` was read by git as an
  option. Names must be plain, and addresses must be `https://`, `ssh://` or
  `git@host:path`.
- **`bl notebook serve` gave its access token to any local request for the
  page.** The page is now served only through the launch link, which carries
  the token; the link printed at start-up has changed accordingly.
- **`NCBI_API_KEY` appeared in error messages**, which a script can read. It
  is replaced with `***`.
- **`chat()` and `chat_code()` now need `--allow net-write`** when run from a
  URL: they send the prompt to a provider using your key.
- `SECURITY.md` states what the remote-script policy does not stop.

### Fixed

- **`bgzip(path, path)` no longer empties the file.** Compressing a file onto
  itself is refused before anything is written.
- **A BED record on a sequence whose name starts with `track` or `browser`**
  (`track1`, `browserX`) was skipped as a header line by every BED reader. A
  header line is now the keyword followed by a space.
- **`gzip`, `gunzip`, `bgzip` and `index_file` need permission to read as
  well as to write**, since they read their input. Under a policy that
  confines file access, `index_file` checks where the index will actually be
  written, and a region such as `C:1-100` or `file:1-100` is no longer
  mistaken for a path.
- `bgzip()` wrote ordinary gzip, which no index can seek into, so its output
  could not be indexed by tabix. It now writes real BGZF.

- **Multiple linear regression (`lm`) uses column-scaled Householder QR with
  pivoting instead of normal equations.** Forming $X^T X$ squared the condition
  number, giving 0 accurate digits on the NIST StRD degree-10 `Filip` polynomial
  and losing precision on `Longley` and `Wampler`. The nine NIST StRD linear
  regression datasets that have an intercept now pass; see
  `docs/verification.md` for the accuracy each is held to.
- **`mean()`, `variance()`, `stdev()`, `anova()`, and `pearson_correlation()`
  use shifted Neumaier compensated two-pass sums.** Eliminates catastrophic
  cancellation on inputs with large constant leading digits (NIST StRD `NumAcc`
  and `SmLs`). Infinite values and values near the largest float still give
  the mean they did.
- **`read_bed()`, `read_gff()`, and `read_vcf()` decompress `.gz` / `.bgz`
  files** (matching `read_fasta()` and `read_fastq()`), **`read_gff()` stops at
  `##FASTA`** per the GFF3 specification, **`validate()` checks BGZF-decompressed
  BAM magic** instead of failing on every compressed BAM file, and **`flank()`
  handles `"5'"` / `"3'"` relative to strand**.
- **An enum variant with fields can be built.** `Circle(2)` returned nil, so
  `match` arms such as `Circle(r) => ...` never matched. Only variants
  without fields worked. Fields can be named (`Rect(width: 3, height: 4)`),
  the variant can be reached through a module or record (`shapes.Circle(2)`)
  or piped into, and the wrong number or name of fields is an error.
- **`clinvar_pathogenic` returns only pathogenic and likely pathogenic
  variants.** Its search named a field ClinVar does not have, so Entrez
  searched every field for the word: 14,336 BRCA1 records matched where 4,752
  are classified that way, and 42 of the first 100 rows were neither.
- **`gnomad_gene` reports the allele number for exome-only variants.** 1,360
  of the 4,544 PCSK9 rows came back with `an: 0`. `gnomad_variant` now fills
  in `gene`.
- **The API clients pace and retry.** Requests to NCBI keep to its limit (3 a
  second, 10 with `NCBI_API_KEY`), and a 429, 502, 503 or 504 from any service
  is tried again twice before it is reported. Eight NCBI calls in a row used
  to fail with "rate limited".
- `gtex_expression` accepts a gene symbol or an unversioned Ensembl ID, and a
  gene GTEx does not know is an error where it was an empty list.
- `ot_target` reports an unknown ID as an error where it returned a record of
  empty strings.
- `galaxy_search` returns up to its limit (it stopped at 10), and
  `reactome_pathways` returns every pathway for a gene (it stopped at 10; TP53
  is in 55).
- `pdb_sequence` returns DNA and RNA entities as DNA and RNA; they came back
  as Protein. `pdb_chains` lists every polymer entity of an entry (it stopped
  at ten), adds `chains` and `polymer_type` to each, and reports an unknown
  entry as an error. `pdb_entity` returns the same record.
- `paper_score` returns a bare DOI (it carried a `doi: ` prefix, or was empty)
  and uses its database argument for the lookup as well as the search.
- ClinVar conditions are listed once each, and the GEO functions use the
  NCBI address `api_endpoints()` reports for them.
- **The tutorial example scripts print one line per result.** Sixteen scripts
  under `examples/tutorials/` reported with `print`, which ends no line, so
  their output ran together. They use `println` now, `databases.bl` follows
  the corrected tutorial page (field-tagged NCBI searches, a pause between
  NCBI calls), and the examples check refuses `print` in an example.
- **Output printed from `par_map` and other worker threads now goes where
  the rest of the script's output goes.** In a notebook or the REPL it went
  straight to the terminal instead of the cell.
- **`import` now obeys the file-access policy.** A script run from a URL is
  confined to its working folder, but `import` read any file on the machine.
  It is now confined like every other file read, and needs the file-read
  capability. The standard library and installed packages stay importable.
- **`resolve`, `liftover`, `fetch_sra` and `blast_remote` work in the CLI.**
  They only knew how to reach the network in the browser and reported "no
  fetch hook available" everywhere else.
- **Three `bio_fetch` entries pointed at files that no longer exist**
  (`bwa_hg38`, `test_fastq`, `test_bam`). The small test files are now
  pinned to a release rather than a branch.
- **A failed `ftp_download` no longer leaves an empty file** that looks like
  a finished download.
- **A missing helper program is reported by name with what to install.** It
  used to read "'aws' not found — program not found", followed by a hint
  about relative file paths.
- **A rejected or rate-limited LLM key says so** and names the environment
  variable to check, instead of a bare "status code 401".
- **A notebook whose `@chat` cell gets no answer now exits with status 1**,
  like any other failed cell.
- **API clients that had stopped working, or never did, work again.** Each
  was checked against the live service.
  - `biomart_query` failed its TLS handshake: the Ensembl mirror it used is
    gone. It uses `www.ensembl.org` again.
  - `cbio_mutations` called an address cBioPortal does not have, and
    `geo_samples` a database NCBI does not have.
  - `gnomad_variant`, `ot_associations`, `ot_drugs` and `ot_safety` asked for
    GraphQL fields the services have since removed or renamed.
  - `go_parents`, `go_ancestors` and `go_descendants` returned the term that
    was asked about. They now return its direct parents (`is_a` and
    `part_of`), its ancestors and its descendants.
  - Fields that always came back empty are filled in: clinical significance,
    review status and conditions in the four ClinVar functions; organism,
    platform and publications in `geo_search`, `geo_series` and
    `geo_platforms`; `rs_id`, `chr` and `p_value` in `gtex_eqtls`;
    `sample_count` in `gtex_tissues`; `go_name` in `go_annotations`;
    `organism` in `pdb_entry`; `schema_class` in `reactome_search`.
  - `gtex_eqtls` reported every p-value as 1.0. A missing p-value is now
    `nil`, and so is `q_value`, which the service does not provide.
  - `reactome_pathways` names no longer contain search-highlight HTML.
  - `ncbi_gene("BRCA1")` returned ten unrelated gene ids. A bare symbol is
    now looked up as a human gene symbol first; a query with a field tag,
    spaces or a wildcard is searched as written, as before.
  - `ot_drugs` rows gain `max_stage`, the service's own stage name;
    `max_phase` is derived from it.
- **`bl init` no longer replaces an existing `biolang.toml`.** Run in a
  folder that was already a project, it rewrote the manifest with a default
  name and version and no dependencies, and reported "Created". It now
  refuses and changes nothing.
- **`bl notebook` exits 1 when a cell fails.** It printed the error among the
  output and exited 0, so a scheduled or CI run could not tell. Later cells
  still run; the run ends with a count of failed cells. A failing cell's
  error is shown even when the cell hides its output.
- **A module that failed to load can be imported again once fixed.** After a
  syntax error in an imported file, every later import of that file in the
  same session reported "circular import detected" until the REPL or
  Workbench was restarted.
- **`bl run <folder>` says the path is a folder**, instead of "Access is
  denied" followed by a guess at a file name.
- **`bl-lsp --help` and `--version` answer.** They started the server, which
  waited silently on stdin.
- **A number or a variable typed alone in the REPL is no longer sent to a
  database.** Any four-digit number (`2024`), and `1e10`, has the shape of a
  PDB id and was looked up at RCSB; any name with an underscore
  (`gene_list`) was looked up at UniProt, even when the session had just
  defined it. A defined name is now always the variable, a number is a
  number, and the UniProt shorthand needs the upper-case form that entry
  names and accessions have (`P53_HUMAN`, `P04637`).
- **A session fed from a pipe no longer writes to the REPL history.**
  `bl repl < script.bl` added every line of the script to what Up-arrow
  recalls.
- **`|> f()` and `:save` with no previous result say so**, instead of
  reporting an undefined variable `_`.
- **A failed web request no longer suggests checking relative file paths.**
  A 404 from a database says "not found", which the hint for a missing file
  matched.
- **Ctrl+C part-way through a multi-line statement discards it.** The REPL
  ran the unfinished lines and reported a parse error for code the user had
  just abandoned.

## [1.7.0] - 2026-12-04

### Added

- **The distributions, summaries and tests a general statistics text
  expects**, 60 builtins, each checked against R (676 values in
  `packages/statistics/validation/builtins/extended_*`):
  - Distributions, with R's names and argument order: `dt`; `dchisq`,
    `pchisq`, `qchisq`; `df`, `pf`, `qf`; `dgamma`, `pgamma`, `qgamma`;
    `dbeta`, `pbeta`, `qbeta`; `dlnorm`, `plnorm`, `qlnorm`; `dweibull`,
    `pweibull`, `qweibull`; `dgeom`, `pgeom`; `dnbinom`, `pnbinom`; `dhyper`,
    `phyper`; and the quantiles `qexp`, `qunif`, `qbinom`, `qpois`.
  - Robust summaries: `mad`, `iqr`, `trimmed_mean`, `winsorize`,
    `geometric_mean`, `harmonic_mean`, `cv`. `mad(x)` is scaled by 1.4826 as
    in R; `mad(x, 1)` is the raw median absolute deviation.
  - Tests: `mcnemar_test`, `levene_test` (Brown-Forsythe by default),
    `bartlett_test`, `friedman_test`, `shapiro_wilk`.
  - `confusion_matrix`, with accuracy, kappa and per-class precision, recall
    and F1; `mahalanobis`, `hotelling_t2` and `cmdscale`.
  - `skewness` and `kurtosis`, with the three usual estimators; `aic` and
    `bic`; `fit_distribution` (maximum likelihood for normal, log-normal,
    exponential, gamma, Weibull and Poisson, as `MASS::fitdistr`).
  - `lda` and `lda_predict` (linear discriminant analysis, as `MASS::lda`)
    and `kfold` for cross-validation splits.
  - Random draws: `runif`, `rexp`, `rgamma`, `rbeta`, `rchisq`, `rlnorm`,
    `rweibull`, from the generator `set_seed` seeds.
- **Bayesian estimates in the statistics package**: `bayes_proportion`,
  `bayes_rate` and `bayes_compare_proportions` return the exact posterior
  (mean, median, credible interval, probability above a threshold) from a
  Beta or Gamma prior that the result names.

- **Tests for the 23 packages that had none**: 206 tests with worked
  values, and the repairs they forced. Most of these packages had functions
  that could not run at all (calls to functions that do not exist, a package
  function that hid the builtin it wrapped, matrices passed the wrong way
  round). 300 package tests now run.
- **`differential.de_moderated`**: a moderated t-test for two groups, the
  method of limma's `eBayes`. Each gene's variance is pulled toward a value
  shared across genes, which steadies the test with few samples a side. The
  prior, statistics, p-values and adjusted p-values match limma.
- **Tests for eleven more packages**: `survival`, `popgen`, `differential`,
  `pathway`, `network`, `methylation`, `microbiome`, `rnaseq`, `oric`,
  `longread` and `clustering`. The first three hold values from R.
- **`survival.km` takes `{interval: "log"}`** (and `"log-log"`), passed through
  to `kaplan_meier`.
- **`kaplan_meier(times, events, {interval: "log"})`** gives the log
  interval, which is R's default, and `"log-log"` the other common one. The
  plain interval stays the default.
- **`spearman` and `kendall` take `{exact: true}`** for the exact p-value R
  reports for small samples without ties. For 12 pairs the large-sample
  Spearman p-value was 0.00026 where the exact value is 0.00044.
- **`p_adjust` gains `"hochberg"`, `"hommel"` and `"by"`**
  (Benjamini-Yekutieli), matching R's `p.adjust`.
- **Every statistical builtin is now checked against R.**
  `packages/statistics/validation/builtins` runs about sixty calls beside
  R 4.6.1 and compares 551 values to one part in a million, including the
  statistics package's interval functions against `epitools`, `vcd` and
  `metafor`, and the diagnostic reports against base R. Its README lists
  the places where BioLang follows a different convention from R's default.
- **`to_newick(tree)`** writes the tree `neighbor_joining()` returns as Newick
  text, and **`phylo_tree()` now draws that tree directly**. Until now nothing
  produced Newick and `phylo_tree()` read nothing else, so the path from a
  distance matrix to a drawn tree stopped one step short. (#31)
- **`qt(p, df)` and `pt(t, df)`**, the Student's t quantile and probability.
  `qt(0.975, n - 1)` is the multiplier for a 95% interval for a mean; until
  now a script had to use 1.96, which is too narrow for a small sample.
- **`cox_ph` reports `standard_errors`, `hazard_ratio_lower` and
  `hazard_ratio_upper`**, so a hazard ratio can be reported with its 95%
  interval without a second fit. `glm` reports `standard_errors` for
  logistic and Poisson models.
- **`glm` and `lm` accept the formula as text**: `glm("y ~ x1 + x2", table)`
  now works alongside `glm(~y ~ x1 + x2, table)`.
- **statistics package 0.2.0** adds estimates with intervals:
  `proportion_ci` (Wilson by default), `risk_comparison` (risk difference,
  relative risk and odds ratio for a 2x2 table), `kappa`,
  `limits_of_agreement`, `prediction_interval` for a random-effects
  meta-analysis, and `mean_ci` (t interval).

### Changed

- **`ttest(a, b)` is now Welch's test**, as `t.test(a, b)` is in R and as
  `pairwise_ttest` already was. It was the pooled Student test, which assumes
  both groups share a variance and gives a different p-value when they do
  not. A script that called `ttest(a, b)` with no options will see its
  statistic, degrees of freedom and p-value change. For the old result, pass
  `{variance: "pooled"}`.

- **Results that change meaning, in the domain builtins.** Each was wrong or
  ambiguous before; a script that relied on the old value needs a look.
  - `bliss_synergy` is expected minus observed viability, so synergy is
    positive. It was the other way round.
  - `four_pl` (and `drug.curve`) falls as the dose rises: `top` is the
    response with no drug. `fit_ic50` is a real least-squares fit of that
    curve (it matches R's `nls`), needs four distinct non-zero
    concentrations, and reports a positive slope.
  - `loewe_synergy` uses its `obs` argument (observed percent inhibition),
    which it used to ignore.
  - `pdb_parse` keeps the first model and the first alternate location only,
    and `serial` and `resseq` are whole numbers. `backbone_angles` returns
    `chain, resseq, phi, psi` in file order.
  - `manhattan_data` keeps chromosome names in `chrom` (`"X"`, not `23`).
  - `annotate_peaks` returns one gene per peak, chosen by distance to the
    TSS, with a new `distance_to_tss` column; a peak on a chromosome with no
    gene gets nil, not a made-up neighbour.
  - `lfc_guides` and `mageck_score` bring samples to a common sequencing
    depth (median-of-ratios size factors) before taking fold changes.
  - `deconvolve` returns a `cell_type` column naming each row, and
    `cell_type_correlation` labels its matrix with those names.
  - `pathway_enrichment` p-values are one-sided (over-representation).
  - `titv_ratio`, `tss_enrichment`, `insulation_score`, `allele_freq`,
    `pearson_correlation`, `spatial_moransi` and `odds_ratio` no longer
    return 0 for "cannot be computed". They return nil, NaN or infinity,
    whichever says what happened. `insulation_score` is log2 of the diamond
    sum over its mean (no +1), and `spatial_moransi` is no longer clamped
    to [-1, 1].
  - `genorm_stability` is the geNorm M value (standard deviation of Ct
    differences); `secondary_structure` assigns from CA distances;
    `cnv_summary` counts a segment as altered when its rounded copy number
    is not 2.

### Fixed

- **`import "statistics"` failed in the browser.** The Workbench, Playground
  and notebook runtime compiled in only five of the package's files, so the
  import stopped at the first missing one. All seven are now included, and a
  test fails if a file is added without being registered.
- **Domain builtins that read bad input as good data.** `parse_vdj`,
  `parse_sumstats` and `parse_newick` raise an error for input they cannot
  read (no known columns, unbalanced parentheses) and return nil for missing
  fields, where they used to return empty tables or zeros. `parse_vdj`
  handles quoted fields; `parse_sumstats` reads tab, comma or space
  separated text; `parse_newick` handles comments and quoted labels.
  `load_maxquant` leaves out contaminants and reverse hits. `deconvolve`,
  `normalize_samples`, `log_transform` and `protein_ttest` ignore name
  columns and refuse missing values. `lr_score`, `lfc_guides` and
  `protein_ttest` refuse an index outside the table. `pwm_from_seqs`
  refuses sequences of different lengths.
- **`pwm_scan` and `variant_summary` given a Table** reached a different
  builtin of the same name and failed; both now work.
- **`qnorm`** is accurate to full double precision (it was good to about
  nine digits) and is exactly 0 at 0.5.
- `vj_usage` takes a second argument for the segment (`"v"`, `"d"`, `"j"`,
  `"c"`); `log2_ratios` takes the pseudocount; `protein_ttest` takes a flag
  for intensities that are already log2. `clonotype_diversity` counts cells
  by barcode. `tad_boundaries` skips bins with no score. `gc_bias` no
  longer reports a part-window at the end of a sequence.
- **`nnls` and `deconvolve` gave different fractions when the data was
  rescaled**, and all zeros for large values: the solver took a fixed step
  for a fixed number of rounds. It now runs to convergence and matches R's
  `nnls` package.
- **`estimate_purity` returned 1.0 for a cell type that was not in the
  table.** It is now an error.
- **`marker_score` returned all zeros**: it looked genes up among the sample
  columns. It now reads a `gene` column and returns the mean expression of
  each cell type's markers per sample, with a `cell_type` column. The 0-to-1
  rescaling across samples is gone (with two samples it always gave 0 and 1).
- **`pathway_enrichment` crashed** when many hits were not in the database.
  Hits the database does not contain are now left out of the test.
- **`nw_parse` read a branch length such as `2.5E+1` as 0** and made a leaf
  of the rest. **`upgma` wrote an extra closing bracket.**
- **`clump` made a SNP with a missing p-value a lead SNP**, and
  `manhattan_data` and `qq_data` plotted it as the strongest signal. Such
  rows are now left out.
- **`quantile_normalize` gave tied values different results** depending on
  row order. Ties now share the mean of their ranks.
- **`reference_classify` broke a tied vote at random.** A tie now goes to the
  label that sorts first.
- **`fst_weir_cockerham` forced negative estimates to 0.** Two samples from
  one population give a slightly negative estimate; it is now returned as it
  is, matching `hierfstat::wc`. Averages of estimates were biased upward.
- **Plots drew a missing value as zero.** `bar_chart`, `coverage` and
  `quality_plot` now stop with a message instead. `pdb_parse` names the line
  of an atom whose coordinates cannot be read where it used to place the
  atom at the origin, and `secondary_structure` and `backbone_angles` refuse
  a missing coordinate.
- **Methylation and proteomics t-tests reported p-values that were far too
  small.** `differential_methylation` and `protein_ttest` read the p-value
  off a normal curve. With three samples a side that gave 1.6e-7 where the t
  distribution gives 0.0136. Both now use the t distribution on the Welch
  degrees of freedom and match R's `t.test`. `cnv_segment`'s change-point
  test used a similar rough formula and now uses the same exact one.
- **`hwe_test` p-values were approximate.** They came from a cube-root normal
  approximation that is poor on one degree of freedom: out by a factor of ten
  in the tail, and 0.95 for counts in exact equilibrium. They now match R's
  `pchisq`.
- **`lambda_gc`** used a rough inverse-normal and a rounded constant; it now
  matches `median(qchisq(p, 1, lower.tail = FALSE)) / qchisq(0.5, 1)`.
- **`ld_r2` accepted genotype dosages** (0, 1, 2) and returned a meaningless
  value capped at 1. It takes haplotypes and now says so.
- **`gsea` could report a p-value of exactly 0**, and its `leading_edge` was
  the first ten genes of the set. The p-value is now (b + 1) / (m + 1), and
  the leading edge is the set's genes up to the peak of the running sum (after
  the trough for a depleted set).
- **`NaN <= x` and `NaN >= x` were true.** Every ordered comparison with NaN
  is now false, so a filter on a threshold no longer keeps undefined values.
- **`kaplan_meier` log and log-log limits at zero survival** are NaN, as R
  reports NA, where they used to be 0.
- **`load_ppi` read the header line of a STRING file as an edge.**
- **Missing values counted as zero** in `spatial_moransi`,
  `spatial_neighbors`, `cnv_segment`, `tumor_purity`, `mutational_signature`
  and in every single-cell function that reads a matrix from a table. They
  now stop with a message, as the model fitters do.
- **Twenty-five packages had functions that could not run.** They called builtins
  that do not exist (`append`, `set_field`, `in_list`), passed the wrong
  number of arguments, or shared a builtin's name and so called themselves
  until the stack ran out. About a hundred calls across `annotation`,
  `cellchat`, `celltypes`, `chipseq`, `clustering`, `crispr`,
  `deconvolution`, `differential`, `grn`, `gwas`, `immune`, `longread`,
  `metabolomics`, `methylation`, `microbiome`, `multimodal`, `network`,
  `oric`, `pathway`, `popgen`, `proteomics`, `rnaseq`, `spatial`,
  `structure` and `velocity` are repaired.
- **`survival` package.** Every function failed. It is rewritten on the
  current `kaplan_meier` and `cox_ph` results: p-values come from the normal
  distribution in place of a lookup table, the median's interval follows
  Brookmeyer and Crowley, the restricted mean is no longer rounded, and
  `c_index` uses the same pair rule as R's `concordance`. Checked against R's
  `survival`.
- **`differential.de_wald`** divided a log fold change by a standard error on
  the count scale and read the p-value from a lookup table (0.58 for a gene
  R puts at 0.0015). It is now Welch's t-test on log2 normalised counts and
  matches `t.test`; its documentation says plainly that it is not DESeq2.
  `differential.auroc` returned 0 through integer division, and
  `deseq2_norm` no longer rounds to two decimals.
- **`pathway.gsea_preranked`** expected a result shape no builtin produced,
  and `plot_enrichment` drew a simulated curve. Both now report what `gsea`
  computed.
- **`popgen`**: `fst` and `tajima` take the inputs the builtins need, and `ld`
  handles genotype dosages with the squared correlation. `oric.at_content`
  returned 0 through integer division.
- **`stats_multiple_linear_diagnostics` intervals were too narrow in small
  samples.** Coefficient, fitted and prediction intervals used a normal
  multiplier beside t-based p-values. They now use the t distribution on the
  residual degrees of freedom, as R's `confint` and `predict` do.
- **`statistics.kappa` used a simplified standard error.** Its interval now
  uses the large-sample formula of Fleiss, Cohen and Everitt, matching
  `vcd::Kappa` in R.
- **Poisson `glm` reported the wrong AIC.** The log likelihood left out
  log(y!), so the AIC was often negative and could not be compared with any
  other model's. It now matches R's `AIC()`.
- **`ks_test` p-values were off for small samples, and the statistic was too
  large when values repeat.** Two samples of ten gave p = 0.007 where the
  exact value is 0.012. Samples with fewer than 10,000 pairs now get the
  exact p-value, as in R's `ks.test`; larger ones use the limiting
  distribution without the small-sample correction.
- **`cox_ph` concordance ignored a subject censored at the moment another had
  the event.** That subject outlived the other, so the pair counts.
- **`kaplan_meier` intervals used 1.96** where the normal quantile is 1.959964.
- **`power_analysis` asked for too few subjects.** It used a normal
  approximation (63 per group where the answer is 64). It now gives the same
  answer as `power_t_test`.
- **`lm`, `glm` and `cox_ph` read a missing value as zero.** A blank cell in
  a predictor column was fitted as 0.0, with no warning, so one missing age
  became a newborn and moved every coefficient. A fit now uses the rows where
  the response and every predictor are present, as R does by default, and
  reports `rows_used` and `rows_dropped`. Text in a numeric column is an
  error that names the column and row. `pca`, `kmeans`, `quantile_norm` and
  `batch_correct`, which cannot simply leave a row out, refuse data with
  missing values and say how to remove or fill them.
- **A formula literal took only one predictor.** `lm(~y ~ x1 + x2, table)`
  stopped reading at the first `+` and failed with "undefined variable 'x2'".
- **`glm` returned `NaN` for the log likelihood and AIC on perfectly
  separated data** in a one-predictor logistic model.
- **`cox_ph` concordance counted tied predictions as wrong.** A model with a
  single yes/no covariate scored below 0.5 however it was coded (0.31 on the
  `lung` data by sex, where R gives 0.58). Ties now count as half, as in R's
  `survival::concordance`, and the value agrees with
  `stats_cox_diagnostics`.
- **One-predictor logistic `glm` stopped short of the best fit.** It stepped
  each coefficient separately and met its stopping rule early: slope 0.931
  against 0.935 on the Wisconsin biopsy data. It now takes full Newton steps
  and agrees with `stats_glm_diagnostics`.
- **`boxplot()` disagreed with `quantile()`.** The text box plot used a
  nearest-rank rule, so it printed median 32 and Q3 64 for ozone where
  `quantile` gives 31.5 and 63.25. It now uses the same quartiles, stops each
  whisker at the furthest value within 1.5 IQR of the box, and draws values
  beyond as `o` with a count.
- **BioContainers search no longer claims a tool has no versions.** A search
  or popular hit reported `version_count: 0` because those calls do not fetch
  versions. `version_count`, `latest_version` and `latest_image` are now `nil`
  there, meaning "not fetched". `biocontainers_info` fills them in, and now
  carries `latest_image` too, so a record from either call has the same
  fields. (#40)

## [1.6.1] - 2026-12-03

Upgrading from 1.6.0 or earlier runs the old upgrade code, which replaces
`bl` only. Run the install script once, or `bl upgrade` again at the next
release, to bring the companion programs and bundled packages up to date.

### Fixed

- **`bl upgrade` updates the whole installation.** It replaced `bl` and left
  `bl-lsp`, `bl-convert` and the bundled `packages` folder at the old version.
  It now refreshes whichever of those are installed beside `bl`, from the same
  verified download. Nothing is added that was not installed, and files of
  your own inside `packages` are kept.
- **Script installs get the bundled packages.** The install scripts put only
  the programs on the PATH, so `import "statistics"` and the other shipped
  packages did not resolve after a script install. Imports now also search
  `~/.biolang/bundled-packages`, where the install scripts and `bl upgrade`
  put the packages of the release. A package of the same name that you
  installed or checked out still wins. The editor support resolves them too.

## [1.6.0] - 2026-12-03

### Added

- **Remote scripts, with a capability policy.** `bl run` accepts an `https://`
  URL, and `bl fetch` downloads one without running it. A `.bl` file is source
  rather than data — the runtime gives every script `env()` for any environment
  variable, `http_post()` for any destination, `py()`/`r()` for a full
  interpreter, and `container_run()` for a shell — so a URL is fetched to a
  content-addressed cache under `~/.biolang/remote/<sha256>/`, reported (size,
  digest, and the builtins it calls), confirmed, and then run under a policy
  that starts restricted: reads and writes confined to the working directory,
  network fetches allowed, and subprocesses, environment variables and outbound
  POSTs denied until granted by name with `--allow` or `--allow-host`. Each
  denial names the flag that lifts it, and granting one capability does not
  imply the next: `--allow env` still refuses to POST the key it just read.

  Confirmation is keyed on the digest rather than the URL, so identical bytes
  never ask twice and a script that changes behind its link asks again;
  `--sha256` pins reviewed content and doubles as the confirmation, which is
  what makes a pinned remote run usable unattended. Downloads are HTTPS-only,
  capped at 8 MB, and refuse redirects, and the filename is taken from the URL
  only when it is already safe. Local `bl run script.bl` is unchanged — the
  default policy grants everything, exactly as before.

  Enforcement is a single gate at `call_builtin`. Its classifier is checked
  against the live `*_builtin_list()` functions by a test, so a new builtin that
  reaches outside the interpreter fails the build until it is classified rather
  than silently defaulting to unrestricted. Costs 408 KB on a 41.8 MB binary and
  adds no dependencies.

- **`--sandbox wasm`, scaffolded.** The mode, the cargo feature, and the
  messaging are in place; the wasmtime host is not, and the flag refuses rather
  than quietly downgrading to the weaker in-process policy. The feature is
  opt-in because wasmtime adds roughly 15 MB to the binary, and a build without
  it names the install command and states what protection is in force meanwhile.

- **`ErrorKind::PermissionDenied`.** A policy refusal is not an `IOError`:
  nothing went wrong, the operation was well-formed and was declined, and the
  fix is a flag rather than a change to the script.

- **Shared-scale scatterplot matrices.** `scatterplot_matrix()` renders one
  coordinated SVG with diagonal densities, open observations, least-squares
  lines, LOESS curves, and dashed conditional-spread curves. Square panels and
  panel borders are independent opt-ins; `boxed_panels: true` enables the
  compact contiguous base-R style, while explicit per-variable ticks support
  source-faithful teaching figures.

- **Nexus trees and common ancestors.** `nexus_tree()` extracts the first tree
  from a Nexus/BEAST document as ordinary Newick, expanding translation-table
  tip identifiers and dropping square-bracket annotations; the Nexus text stays
  authoritative for posterior support, rates and node heights. `tree_mrca()`
  returns the most recent common ancestor of two or more tip labels. The phylo
  package exposes both as `phylo.from_nexus` and `phylo.mrca`.

- **`read_text()` in the browser runtime.** The filesystem builtin is now
  registered in the bio/WASM surface, so the JavaScript SDK reaches it like any
  other builtin rather than only the native CLI.

- **Composable JavaScript/WASM SDK.** Every WASM builtin is available through
  an isolated `BioLang` session. Direct `bl.*` calls now return decoded values
  and throw `Error` objects, so typed sequences, tables, matrices, handles and
  nested calls compose normally; `run()` and `invoke()` retain the formatted
  result envelope. Generated TypeScript declarations use builtin metadata for
  named parameters, hover documentation and useful return types. Differential
  checks compare readable transpiler output with BioLang execution, while
  unknown functions report a `TypeError` with a close-name suggestion.

- **Native contingency-table mosaic plots.** `mosaic_plot()` draws category
  rectangles whose area is exactly proportional to observed counts, while
  `mosaic_data()` exposes replayable counts, expected values, proportions,
  Pearson residuals, colours and rectangle boundaries. Count/row/column/total
  labels, residual shading, SVG, HTML/Canvas and terminal output share the same
  renderer-neutral specification.

- **Base-R mosaic layout.** `mosaic_plot(..., {layout: "base"})` adds the
  unshaded grey, gapped, outer-labelled layout used by base R's
  `mosaicplot(..., main=NA)`, with configurable axis labels and fill while
  preserving inspectable count-area geometry.

- **R-compatible t-test power tails.** `power_t_test()` accepts
  `{strict: false}` to reproduce the default `strict=FALSE` convention of
  R's `power.t.test()` for fixed-power and required-sample-size calculations.

- **Verified dataset registry client.** `bl data search`, `info`, `fetch`, and
  `path` consume versioned dataset/provider entries from the separate BioLang
  Registry. Downloads are explicit, size-bounded, SHA-256 verified, cached
  outside the executable, and activated atomically. Verified manifests are
  cached with their digest so warm fetches avoid registry round trips and
  `bl data path` works fully offline. Cache identity/version segments are
  traversal-safe, malformed registry entries are isolated, versions use one
  semantic ordering, and cross-origin redirects are refused. Manifests disclose
  source, licence, citation, access conditions, formats, and suggested BioLang
  readers.

- **Reproducible recorded CLI runs.** `bl run --record` writes a versioned JSON
  manifest with SHA-256 hashes for the script, imported modules, executable,
  package manifest, declared inputs and declared outputs; typed `--param`
  values exposed through `run_param()`; random seed; CPU/GPU decision; elapsed
  time; and peak resident memory. Missing inputs fail before execution and
  missing expected outputs fail the postflight check.

- **Single-cell object and axis validation.** `sc.validate()` returns a
  structured report and `sc.assert_valid()` stops at invalid object boundaries.
  Checks cover matrix dimensions, exact HVG/ranked-feature identity mappings,
  layers, assays, active assay, annotations, cell-aligned values, reductions,
  and graph endpoints. Constructors and `sc.standard()` now validate
  automatically, including compatible foreign objects using `cells` rather
  than `barcodes`.

- **Opt-in publication plotting theme.** Generic Cartesian plots, UMAP,
  FeaturePlot, violin and density plots, PCA, single-cell dot plots, heatmaps,
  clustered marker panels, Hi-C maps, OncoPrints, Venn/UpSet diagrams, sequence
  logos and phylogenetic trees accept `theme: "publication"`, which adds deterministic
  text-aware margins, consistent typography, subtle grids, external legends,
  subtitles and captions without changing the historical default theme. UMAP
  uses equal coordinate units in this theme; FeaturePlot adds a perceptually
  ordered continuous scale, explicit missing-value colour, high-values-on-top
  draw order, and numeric or `q05`/`q95` cutoffs. Violin labels adapt to narrow
  figures without changing KDE geometry. Dot plots use area for detection rate
  and a zero-centred diverging scale for expression z-scores. Both are checked
  at notebook, 85 mm and 180 mm logical widths.

- **Generated biological plot gallery.** The website catalogue is generated
  by executing all 21 documented biological plot examples in the current WASM
  runtime. Every preview records the renderer's actual theme, links to its
  builtin documentation, opens in a keyboard-accessible large preview, and
  provides SVG plus high-resolution PNG downloads. Structural and browser
  tests reject missing, stale, blank or low-resolution gallery artifacts.

- **Publication heatmaps without analytical drift.** Generic heatmaps retain
  input order, or their documented row-mean order with `cluster: true`.
  `clustered_heatmap` retains its deterministic nearest-neighbour traversal and
  now discloses it in accessible metadata. Publication heatmaps add adaptive
  row/column labels, subtitles, captions, named colour guides, automatic
  zero-centred diverging colour for signed data, and perceptually ordered
  sequential colour otherwise. Single-cell marker helpers now pass explicitly
  named numeric matrices instead of mixing a gene-name string column into the
  heatmap values.

- **Explicit R-validated hierarchical heatmaps.** `clustered_heatmap` now
  accepts `order: "hierarchical"` with Euclidean or Manhattan distance,
  complete/average/single/Ward D2 linkage and selectable row, column or both
  dendrograms. The default nearest-neighbour order is unchanged. Leaf order and
  merge heights are checked against base R 4.5.2 for all four linkages, and SVG
  metadata records the exact method and geometry. An in-place cluster-slot
  distance grid uses roughly one quarter of the memory of a `2n × 2n` design.

- **Inspectable UMAP and FeaturePlot specifications.** Both embedding plots can
  return `biolang.plot.spec/v1` with `format: "spec"`. The specification keeps
  every source coordinate, group, point label and feature value together with
  resolved quantile cutoffs, publication draw rank, aspect choice and raster
  decision. `render_plot()` replays it to byte-identical SVG or standalone
  HTML/Canvas, while dense embeddings retain the bounded embedded-PNG point
  layer. Non-finite coordinate pairs are disclosed and excluded from rendered
  geometry instead of emitting invalid SVG coordinates.

- **Replayable PCA, volcano and MA specifications.** `pca_plot()`, `volcano()`
  and `ma_plot()` now accept `format: "spec"` and replay through
  `render_plot()`. PCA stores the computed PC1/PC2 scores, groups, labels and
  explained-variance percentages, so replay never recomputes the decomposition.
  Differential-expression specs retain raw and transformed coordinates, gene
  labels, resolved thresholds and per-row classification. Direct and replayed
  SVGs are byte-identical, dense gene clouds retain their bounded raster mark
  layer, and non-finite geometry is reported rather than written into SVG. PCA
  now identifies genuinely numeric table columns, so text sample or group
  columns can no longer silently become NaN scores, and rejects non-finite
  numeric input explicitly.

- **Inspectable violin, dot and heatmap specifications.** `violin()`,
  `violin_plot()`, `dot_plot()`, `heatmap()` and `clustered_heatmap()` accept
  `format: "spec"` and replay through `render_plot()`. Violin specifications
  retain the resolved KDE grid, bandwidth, sample count and median. Dot plots
  expose mean expression, detected-cell fraction and clipped per-gene z-score
  for every gene-cluster pair. Heatmaps retain source and display order,
  resolved colour domains and, for hierarchical clustering, every merge and
  height. SVG replay is byte-identical and HTML includes the Canvas fallback.

- **Inspectable survival, diagnostic and effect-size specifications.**
  `kaplan_meier()`, `roc_curve()` and `forest_plot()` accept `format: "spec"`
  and replay through `render_plot()`. Kaplan-Meier records each tied risk set,
  event/censor count, product-limit estimate and Greenwood standard error. ROC
  records one point per distinct score threshold with TP/FP/TN/FN counts and a
  frozen trapezoidal AUC, removing the previous input-order dependence for tied
  scores. Forest plots retain every estimate, interval, weight, reference line,
  linear/log scale and resolved display domain. Dense survival and ROC curves
  use bounded SVG path elements, and HTML includes the Canvas fallback.

- **Inspectable genomic-association specifications.** `manhattan()`, the
  genetic `qq_plot()` and `rainfall()` now accept `format: "spec"` and replay
  through `render_plot()`. Manhattan records first-observed chromosome order,
  cumulative offsets, raw/transformed p-values, resolved significance and
  optional highlighting. Genetic Q-Q records expected plotting positions,
  observed p-values, genomic inflation factor λGC and an opt-in exact beta
  order-statistic confidence envelope. Rainfall records stable
  within-chromosome ordering, raw and plotted distances, and duplicate-position
  floors separately. Dense marks rasterise without discarding analytical rows.

- **Inspectable genomic-track specifications.** `ideogram()`, `cnv_plot()` and
  `coverage_track()` now accept `format: "spec"` and replay through
  `render_plot()`. Ideograms retain cytobands and standard stain classes on one
  shared chromosome-length scale. CNV profiles retain real genomic segment
  bounds, log2 ratios, thresholds and gain/loss states. Coverage tracks preserve
  point versus interval geometry, require an explicit chromosome for mixed
  inputs and clip half-open overlapping intervals to requested regions. Dense
  inputs use bounded path layers without dropping analytical rows; coordinate
  geometry is checked independently against base R.

- **Replayable regional annotation and splicing plots.** `genome_track()`,
  `lollipop()` and `sashimi()` now accept `format: "spec"` and replay through
  `render_plot()`. Genome features retain original and region-clipped bounds
  and use deterministic non-overlapping lanes. Lollipop plots honour `length`
  as the full sequence domain and freeze collision-limited labels. Sashimi
  plots retain sorted coverage, complete splice junctions, read-count scaling
  and reproducible arc lanes. Dense inputs stay complete in the specification
  while bounded path layers keep SVG documents responsive.

- **Deterministic multi-track circular genomes.** `circos()` now uses
  chromosome-length-weighted arcs, interval ribbons or point links, and typed
  line, bar, point, heatmap, CNV and annotation tracks. Its PlotSpec freezes
  every chromosome, mark, link, angular coordinate and radial coordinate for
  byte-identical replay. Dense inputs retain all analytical rows while grouped
  paths bound SVG complexity. Independent base-R formulas check 83 circular
  coordinate and scaling values, including link widths and track radii.

- **Replayable multi-panel figures.** `plot_grid()` composes SVG plots and
  PlotSpecs into deterministic equal-size cells with spreadsheet-style panel
  tags, figure titles/captions, shared outer labels and an explicit shared
  legend. Child SVG is screened for active content, the complete composition
  can be stored as `biolang.plot.spec/v1`, and SVG replay is byte-identical.
  Standalone HTML retains the Canvas fallback.

- **Publication export controls.** `save_svg()` accepts a publication profile,
  controlled font stacks and paired physical `width_mm`/`height_mm` dimensions
  while preserving vector viewBox geometry. `save_png()` accepts exact `dpi`
  as an alternative to `scale` and rejects ambiguous requests containing both.
  Both exporters accept a PlotSpec directly and replay it internally, avoiding
  a separate `render_plot()` step in analysis scripts.
  The browser workbench continues to expose SVG, screen PNG, 300-DPI PNG and
  print/PDF controls.

- **Terminal plot previews instead of raw SVG dumps.** The CLI recognises a
  complete SVG plot whether it is the final value or passed to `println`, and
  renders a compact Braille/Unicode preview in an interactive terminal. Plain
  ASCII, automatic SVG files, opening in the platform viewer, suppression and
  raw markup are explicit `--plot` / `:plot` modes, selectable per run
  (`--plot`, `--plot-dir`) or per session (`:plot`). The original SVG remains
  the value, so `save_plot` and structured notebook/event clients are
  unaffected.

- **Faceting with shared scales.** `stats_facet_plot(values, facets, options?)`
  draws one panel per level of a factor against a single domain, and for a
  histogram against a single set of bin edges. This is what `plot_grid` cannot
  do: it composes independently rendered figures, so every panel picks its own
  scale and the panels cannot be compared by eye. `scales: "free"`, `"free_x"`,
  and `"free_y"` opt back out per axis; `columns` sets the grid width; panels
  carry ggplot2-style strip labels in alphabetical level order, and only the
  outer panels are labelled while the scale is shared.

- **`theme_classic` preset.** `{theme: "classic"}` gives a white panel, no
  gridlines, and black axis lines, for reproducing figures drawn with
  ggplot2's `theme_classic()`.

- **Marker opacity on scatter plots.** `stats_relationship_plot` takes
  `{alpha: 0.35}`, matching `geom_point(alpha = )`, for dense clouds that
  overplot themselves.

- **Outlier and jitter modes on grouped plots.** `stats_group_plot` takes
  `{points: "outliers" | "jitter" | "none"}`. `outliers` is ggplot2's
  `geom_boxplot()` behaviour, `jitter` keeps the every-observation overlay, and
  `none` draws the five-number summary alone.

- **A ggplot2 conformance suite.** Every ggplot2 behaviour BioLang claims to
  reproduce is pinned to R's own answer: `scales::hue_pal()` at each group
  count, the grey60 `geom_smooth()` ribbon, per-group fitted-line ranges, the
  5% scale expansion, `theme_grey` and `theme_classic`, `geom_boxplot()`
  defaults, `bins` semantics, and text measurement. The tests were verified by
  mutation - each behaviour was reverted in turn and the matching test had to
  fail. A drift away from ggplot2 is now a decision, not an accident.

### Changed

- **`bins` now means what it means in ggplot2, and existing histograms will
  redraw.** ggplot2 uses a bin width of `range / (bins - 1)` with the first bin
  centred on the minimum; BioLang cut `[min, max]` into `bins` equal parts, the
  matplotlib and `hist(breaks = n)` reading. Same option, different bars: on
  the NHANES BMI column at `bins: 30`, 22 of the 30 bar heights change. The
  ggplot rule is now the default because these plots exist to reproduce
  analyses taught in R. Pass `{bin_rule: "span"}` to restore the previous
  behaviour exactly.

- **The statistical plots default to ggplot2's appearance.** `histogram`,
  `stats_relationship_plot`, `stats_group_plot`, `stats_linear_diagnostic_plot`
  and the rest of the `stats_*` family now render on `theme_grey`'s grey panel
  with white gridlines instead of BioLang's legacy palette, since they exist to
  reproduce analyses taught in R. Biological figures are unaffected and keep
  their own look. Pass `{theme: "biolang"}` for the previous appearance.

- **Grouped plots mark outliers rather than every observation.**
  `stats_group_plot` previously overlaid every value as a jittered point. It now
  marks only the points beyond the whiskers, as `geom_boxplot()` does. Pass
  `{points: "jitter"}` to restore the overlay.

- **Scatter plots draw points in data order.** Each group used to be emitted as
  a block, so the last group sat on top of every earlier one wherever they
  overlapped. Points are now drawn in the order their rows appear, as ggplot2
  does, and markers are opaque at ggplot2's effective radius rather than
  translucent. Pass `{alpha: 0.7}` for the previous translucency.

- **Discrete group colours are computed, not tabulated.** The palette was a
  fixed table copied from ggplot2's output at one group count, so it was
  correct for two groups and wrong for every other count. Colours now come from
  the same CIE-LUV construction `scales::hue_pal()` uses, so a three-, four- or
  six-group figure matches R. Two-group figures are unchanged.

- **Text is measured from real font metrics.** Label widths came from a
  character-class estimate that ran up to 16% wide, which inflated every margin
  and legend box computed from it. Widths now come from the advance-width table
  that Arial, Helvetica and Liberation Sans share, which is the font stack every
  BioLang plot names. Margins and legends are correspondingly tighter.

- **Continuous scales expand 5% per side, not 8%.** This is ggplot2's default
  expansion. Data now fills slightly more of the panel.

- **Plot status lines now go to standard error.** Where a figure was saved, why
  a preview could not be drawn, and that display is suppressed are diagnostics,
  not data. Standard output carries only the figure itself, so
  `bl run figure.bl --print-result > figure.svg` still writes an SVG: the
  default `auto` mode draws terminal graphics only when standard output is a
  terminal, and passes a redirected stream through untouched. Ask for `unicode`
  or `ascii` explicitly to draw into a redirected stream, or `raw` to force SVG
  onto a terminal.
- **Records keep the order their fields were written in.** A record was a hash
  map, so `from_records` and `to_table` took their column order from it and
  the same script produced a different column order on each run. Anything
  positional downstream inherited that, including the sample columns
  `diff_expr` reads. Records and maps are now insertion-ordered: a table built
  from records has the columns in the order they were written, and a table row
  read back as a record has them in column order. Printing a record, `keys()`
  and `table([...])` still sort alphabetically, as before.
- **`-2 ** 2` is `-4`.** Unary minus bound tighter than `**`, giving `4`.
- **Integer overflow is an error.** `+`, `-`, `*`, `/`, `**`, shifts and
  negation on integers report a `TypeError` instead of wrapping silently.
- **`diff_expr` reports Welch t-test p-values.** It previously used a normal
  approximation, which understated p-values at the sample sizes the function
  is used with. Degrees of freedom are Welch-Satterthwaite; a gene
  that cannot be tested gets `NaN` and is left out of the Benjamini-Hochberg
  adjustment. The gene-name column is found wherever it is rather than assumed
  to be first, and non-numeric counts, group labels other than 0 and 1, or a
  label count that does not match the samples are errors instead of being
  read as zeros.

### Fixed

- **A software renderer no longer counts as a GPU.** On a machine whose only
  graphics adapter is a CPU emulation (Windows' Basic Render Driver, llvmpipe),
  `BIOLANG_GPU=auto` picked it up; it is slower than the CPU path and could
  crash. Such adapters are now skipped and the CPU path is used.

- **Records compare by content.** `{a: 1} == {a: 1}` was `false`; records and
  maps are now equal when their fields are, whatever order they were written
  in.
- **Comprehensions with a condition parse.** `[x for x in xs if x > 1]` read
  the `if` as part of the iterable and failed; list and map comprehensions
  both accept a filter now.
- **A bare name in `match` matches the enum variant of that name** instead of
  binding a new variable that matched everything.
- **Errors from builtins point at the call** rather than carrying no location.
- **Multi-member gzip files are read to the end.** bgzip output and
  concatenated `.gz` files stopped after the first member, so a FASTQ, VCF or
  CSV in that form was silently truncated.
- **Every builtin is registered once.** 54 names were registered by two or
  three modules and the last registration decided the arity, which was not
  always the arity of the implementation a call reaches: `flank` refused its
  third argument, `gc_bias` and `variant_summary` their second, and
  `vcf_filter` anything but exactly two. The list of builtin names is now
  derived from the registry instead of being kept by hand beside it, so the
  count the REPL reports no longer includes repeats.
- **`bl lsp` finds the language server on Windows**, where the binary has an
  `.exe` suffix.

### Security

- **The capability policy covers every builtin that reaches outside the
  script.** Around 230 builtins are classified by what they do (read or write
  files, fetch or send over the network, start a process, read the
  environment, load a plugin), and a builtin can require more than one
  capability: `s3_download` needs both the network and a subprocess. A test
  fails when a new builtin is added without being classified or explicitly
  listed as needing nothing. Previously a restricted run could still start
  programs through `shell`, `msa`, the cloud transfer verbs and the external
  single-cell solver, load plugins, post to chat services, and write through
  several file-writing builtins.
- **Threads started by a script inherit its policy.** The parallel builtins
  ran their closures on new threads, which started with the
  unrestricted default.
- **The database clients honour `--allow-host`.** Requests made by the typed
  API clients are checked against the host allowlist where they are sent.
- **`bl upgrade` verifies what it downloads.** The archive's SHA-256 is
  checked against the release's `checksums.sha256`, and the upgrade stops if
  the checksum is missing or does not match. Archive members that would
  unpack outside the install directory are refused.

## [1.5.0] - 2026-08-21

### Added
- `ecdf_plot(list, opts?)` and `density_plot(list, opts?)`. Both show a
  distribution without a histogram's bin width deciding what it looks like: the
  ECDF has no smoothing parameter at all and is drawn as the step function it
  is, and the density's bandwidth is stated rather than implied by where the bin
  edges happened to fall. The default bandwidth is Silverman's rule computed the
  way R's `bw.nrd0` computes it, fallback chain included, and is checked against
  R 4.6.1 on five cases including the tied and constant columns where every
  measure of spread is zero.

- **Several series on one pair of axes.** `plot(table, {y: ["a", "b", "c"]})`
  draws one line, scatter or bar group per named column, on one shared vertical
  scale, with a legend naming them. Drawing them separately and placing them
  side by side is not the same picture: each panel gets its own scale, so the
  comparison the figure exists to make is the one thing it cannot show.

- **`chi_square_contingency(table, opts?)`**, a chi-square test of independence
  on an r x c table. `chi_square(observed, expected)` is a goodness-of-fit test
  and reports k - 1 degrees of freedom, which is wrong for a table whose
  expected counts came from its own margins — on the Berkeley 2x2 that is 3
  where the answer is 1. Yates' continuity correction is applied to 2x2 tables
  by default and to no other shape, as R does.
- **`fisher_exact` reports the conditional odds ratio too.** `odds_ratio` is
  still the sample cross-product; `conditional_odds_ratio` is the conditional
  MLE R's `fisher.test` prints, with an exact interval from inverting the same
  test rather than a Wald interval on the sample ratio.
- `regularized_gamma_q`, `chi_square_sf`, `normal_sf` and `students_t_sf` in
  `bio-core`: each upper tail computed from the branch that has the digits,
  rather than as one minus its opposite.

### Fixed
- **Upper tails no longer underflow to zero.** Every p-value was computed as
  `1 - some_cdf(x)`, a subtraction with nothing left where the answer is
  interesting: chi-square p-values drifted below 1e-15 and hit exactly 0.0 past
  it, so a chi2 of 81 reported 0.0 where the answer is 2.2572e-19, and
  `spearman` returned 0.0 on n = 272 where it should return 1.9895e-56. A
  p-value of zero is not a stronger result, it is a missing one, and it breaks
  every `-log10(p)`. Now accurate to about 1e-13 down to 9.5e-111.
- **`pnorm` is no longer a seven-figure approximation.** It was Abramowitz &
  Stegun, good to 1.5e-7 *absolute* — which in a tail is the whole answer. It
  now computes the tail from the incomplete gamma already in the module and
  agrees with R to about 4e-14, including `pnorm(-10) = 7.6199e-24`.
- **Student's t no longer becomes the normal above 100 degrees of freedom.**
  The CDF short-circuited to `normal_cdf` for df > 100. The t has heavier tails
  at every finite df, so this returned p-values too small — a factor of four at
  df = 101 and t = 5, and still 8% out at df = 2000. Every t-test, correlation
  test and regression coefficient on a sample above 100 was affected.
- **`wilcoxon` defaults to the test R would choose.** All three modes were
  implemented and each matched R, but the default was the normal approximation
  with no continuity correction — the least accurate of the three, and chosen
  for none of them. It now uses the exact distribution when both groups are
  under 50 with no ties, and the corrected approximation otherwise.
- **`permutation_test` accepts its documented fourth argument.** It was
  registered in two modules; dispatch reached `stats.rs` for the behaviour while
  the copy in `statistics.rs` decided the arity, so `Exact(3)` rejected the
  optional permutation count before the implementation that accepts it ran.
  `fisher_exact` and `chi_square` were duplicated the same way. All three copies
  are gone.
- **Inference builtins no longer ignore options they do not read.**
  `ttest(a, b, {welch: true})` returned the pooled-variance result with no
  warning, and so did a mistyped `{varianse: "welch"}` — a call that reads as
  deliberate, runs, and answers a different question. (Welch was available the
  whole time as `{variance: "welch"}`, and agrees with R exactly.) Each of the
  nine inference builtins now declares the keys it reads; anything else is
  refused by name, with the accepted list and a "did you mean" for a near miss.
  The lists differ per builtin — `anova` reads neither `alternative` nor
  `confidence` — because accepting them everywhere would put the silence back.
- **Errors printed every explicit hint twice.** `format_with_source` started
  from the `Display` rendering, which prints the suggestions itself, and then
  printed them again after the source excerpt — so a "did you mean" appeared
  once above the file location and once below it. Both renderings now share a
  header helper, and the hint appears once, below the excerpt.
- **A bar chart's y axis now includes zero.** It scaled to the range of the
  data, so counts of 100 and 104 were drawn as a bar of nothing beside a
  full-height one. A bar's length is read as the quantity; anchoring it
  anywhere but zero is the best-known way to mislead with a chart, and it was
  the default. Negative bars hang below the line rather than collapsing.
- **A bar chart labels its x axis with its categories.** The x column was read
  as numbers, so "Biology" became NaN and the axis ran 0.0 to 1.0 underneath
  bars that had nothing to do with those numbers. Labels are thinned when there
  are more than the axis can fit.
- **The box plot agrees with `quantile()`.** It took `sorted[n / 4]` and
  `sorted[3 * n / 4]` — the nearest-rank rule — while `quantile()` interpolates
  (type 7, as R does). On the ozone column that drew the top of the box at 64
  next to a printed third quartile of 63.25. The whiskers now follow Tukey's
  rule, stopping at the last value within 1.5 IQR of the box with anything
  beyond it drawn as its own mark, instead of reaching to the extremes and
  drawing every dataset as though it had no outliers.
- Plot builtins hardcoded their axis labels. `histogram` drew `"Value"` and
  `"Count"` and accepted an `xlabel` option it then ignored, so a figure had to
  string-replace the rendered SVG to say what had been measured. `plot`,
  `histogram`, `volcano`, `ma_plot` and `genome_track` now honour `xlabel` and
  `ylabel`.

## [1.4.0] - 2026-08-16

### Added
- **Guided, explainable statistics** (`packages/statistics`). Around forty
  functions — `explore`, `compare`, `relationship`, `scan`, `report`,
  `linear_diagnostics`, `distribution_clues`, `associations` and the rest —
  that return the calculated facts, clues, alternatives and limitations as
  ordinary records. They never delete outliers, transform values, or pick a
  test: `input_modified` and `model_selected` are asserted fields, not
  promises in a README.
- **GLM, random-intercept and Cox diagnostics**, validated against
  `stats::glm`, `nlme::lme` (REML) and `survival::coxph` (Breslow ties) on
  `mtcars`, `warpbreaks`, `ChickWeight` and `survival::lung`. The external
  oracle now compares 147 scale-sensitive metrics against R.
- **Frozen model conformance** (`crates/bl-runtime/tests/stats_model_conformance.rs`).
  The R oracle needs R and is run by hand, so it could not fail a refactor,
  and every other automated check on these fitters asserted shape rather than
  arithmetic. R's answers are now pinned for fixtures small enough to inline,
  so they run under `cargo test` anywhere without R and without redistributing
  an R dataset. Mutating the IRLS tolerance, the Cox information matrix, the
  reported AIC or the REML bracket each fails a pinned value.
- `glm_diagnostics` reports `converged` and `iterations`. IRLS returned its
  final iterate either way, so an unconverged fit was indistinguishable from a
  converged one; R's `glm()` warns and sets `$converged`. A fit that did not
  settle is now disclosed as a blocking `fit_not_converged` issue and marked in
  the rendered summary.
- **Practical Biostatistics in 30 Days**, with an audit that parses all 318
  BioLang blocks across the 30 chapters on every run.
- **Modern Statistics for Modern Biology**, a BioLang companion to Holmes &
  Huber, and the **HBC single-cell course** as its own book worked on the
  course's own data rather than a synthetic stand-in.
- Seurat-style single-cell plots, matrix interchange for external SCTransform
  providers, and an exact optional Seurat integration boundary.
- **Seurat conformance fixtures in core CI.** The parity harness lives in
  `biolang-workflows`, so this repository could not run it, and two of its
  results were bit-identical equivalences with Seurat's MIT C++ — `ComputeSNN`
  and `LogNorm` — that nothing here would have noticed drifting. Reference
  outputs are checked in, so the guarantee holds with no R, no network and no
  oracle. Both were mutation-tested: flipping the SNN prune comparison moves
  the edge count from 9,085 to 9,934 and fails.
- An internal link checker that fails CI on a broken site link — 8,205 links
  across 367 tracked pages in about a second.

### Changed
- **`find_all_markers` now matches Seurat 5.5.1 exactly.** Differential-tested
  on a 3-cluster fixture, BioLang returned 156 markers where Seurat returned
  72. Four separate causes, none of them the threshold mismatch expected:
  Seurat adds the pseudocount to the *sum* rather than the mean; `return.thresh`
  discards tests above p = 0.01; multiple testing is Bonferroni over every gene
  in the assay, not Benjamini-Hochberg; and the Wilcoxon test was missing tie
  and continuity corrections. Now `avg_log2FC` 4.9e-15, `p_val` 1.4e-07,
  `p_val_adj` 1.1e-05, membership identical.
- `mann_whitney_u` takes the continuity correction as a choice rather than
  assuming one. R's `wilcox.test` applies it and Scanpy does not, so it is a
  genuine fork; `mann_whitney_test` keeps the existing behaviour.
- **lang.bio is published solely by `oriclabs/biolang-website`.** Both
  repositories deployed Pages, so a deploy from here could only ever publish
  the part of the site it could see. `books/hbc-scrnaseq-validated` is the
  proof: built from the workflows repository, it was absent from every deploy
  this one made. The build steps stay as verification, without the deploy.
- The site's books page lists only the language reference; the practical books
  and courses are hidden rather than removed, and their URLs keep working.
- The count matrix is no longer copied on every value clone, and SCTransform
  no longer pays for its output three times.

### Fixed
- Three stale site links, none of which looked broken: a missing
  `js/components.js` 404'd on every load of three documentation pages that
  already loaded the script doing the work, and two book chapters pointed at
  `lang.bio/playground` rather than `playground.html`.
- The sitemap advertised `studio.html` and `docs/tools/studio-help.html`.
  Neither is built — the pages are `workbench.html` and `workbench-help.html`,
  and the sitemap was the only place still carrying the Studio name.
- UMAP was missing its repulsion term, and axis ticks were drawn too close to
  tell apart.
- Exported notebooks escaped their figures instead of rendering them.
- Large scatters render as raster rather than one node per cell, and plot
  options are no longer discarded.
- Generated AnnData `.zarr` stores are no longer tracked. The example that
  reads `pbmc_synth.zarr` writes it first, so the committed store was a
  byproduct; it was tracked twice, and the ignore rule was anchored to the root
  so the copy under `packages/` never matched.

## [1.3.0] - 2026-08-06

### Added
- **The single-cell analysis path, end to end.** The Harvard Chan scRNA-seq
  curriculum goes from 10 of its 14 lessons represented to all 14:
  `variable_feature_plot` (mean vs dispersion), `dot_plot` (genes × clusters,
  area = detection, colour = z-score), `find_all_markers` (each cluster against
  the rest, Mann-Whitney), `harmony_integrate` (per-cluster batch correction)
  and `cca`. `find_all_markers` and `variable_feature_plot` share their
  selection logic with `highly_variable_genes` rather than reimplementing the
  ranking, so a figure cannot drift from the pipeline it illustrates.
- `violin_plot`, `elbow_plot` and `feature_plot` — the figures QC, dimension
  selection and marker inspection are read from. A boxplot draws five numbers
  and cannot show bimodality, which is the whole reason to reach for a violin.
- The **MSMB companion**: nine chapters of statistics worked in BioLang.
- PNG export, and `:paste` and `die()` in the REPL.
- **A gate that detects a committed browser runtime falling behind its
  source.** `check-generated` compared the two committed copies against each
  other, which passes when both are equally stale — the common case. The new
  check compares the module against the source two ways: its own
  `list_builtins()` against the crate, and a fingerprint of the sources it is
  compiled from. It found six builtins already missing from the browser, and a
  module whose manifest still read 1.1.0.

### Changed
- Scatter plots rasterise above 5,000 cells. One `<circle>` per cell is fine at
  PBMC3k's 2,700 and ruinous at atlas scale: a million cells measured 65.5 MB
  and 1,000,039 DOM nodes, now 37 KB and 39. Axes and labels stay vector.
- Variable genes are ranked against expression level rather than in absolute
  terms, and cluster plots carry enough colours to name their clusters.
- The pipe operator is cheaper, and deep recursion no longer kills the process.

### Fixed
- Harmony corrected each cluster in place, so later clusters regressed against
  data earlier ones had already moved. Clusters overlap, so the corrections
  compounded and the batch effect got *worse*, 2.52 → 3.55. Every cluster now
  regresses against one snapshot and the shifts are summed.
- `read_pdf` killed the process. `pdf_extract` unwraps its own parse failures,
  so a PDF it could not follow panicked rather than returning an error, taking
  any unsaved REPL or notebook work with it.
- Five statistics functions that returned confident wrong answers.
- Multi-line paste in the REPL.

## [1.2.0] - 2026-08-05

### Added
- **A table-driven one-liner correctness harness** (#20, #21, #22), recording
  what each language produced rather than only whether it matched (#23), with
  Python and R equivalents generated from the verified set and shown as tabs
  (#24). Correctness gets its own section on the home page (#25).
- f-string format specifiers.
- One-line installers, in the documentation that tells people how to install
  them (#18).

### Changed
- Studio renamed to Workbench.
- Notebooks export in a form that stays runnable, and the playground is shown
  to be working.
- Benchmarks re-measured on Windows after fixing a runner that was timing
  itself (#15).

### Fixed
- Six API clients that had drifted, found by testing them against the real
  APIs.
- Four features that were documented but did not work.
- A UTF-8 BOM at the start of a script is now accepted (#17).
- The documented install paths (#16), five broken links found by checking them
  rather than reading them (#12), hollow references on the equivalents page
  (#26), and every GitHub link pointed at an org that exists (#13).
- mdBook pinned so the Pages deploy stops failing on a rate limit (#11).
- The playground no longer ligates `|>`.
- Published counts corrected to match the code, with a gate on the ones that
  drift (#7, #8, #9).

## [1.1.0] - 2026-08-04

### Added
- **Rosalind Stronghold complete (105/105)**, bringing all four tracks to
  278 problems — Algorithmic Heights 34, Armory 15, Stronghold 105,
  Textbook 124. 277 are solved and 276 carry assertions. The exceptions:
  Armory MEME is `partial`, since it finds exact shared substrings rather than
  a position-weight motif, and 4 problems fetch from remote databases, so they
  are asserted but excluded from the hermetic CI gate. 274 are additionally
  verified to run in the browser against the real WASM module.
- A short context note on every Rosalind example saying what the problem is for,
  rather than only how it is solved.
- `reversal_distance(a, b)` and `sorting_reversals(a, b)` — bidirectional BFS
  over permutations.
- `chars(text)` — splits a string into characters. `split(text, "")` was the
  workaround and it yields spurious empty strings at both ends.
- Guide to embedding the WASM module in other applications, at
  `/docs/tools/embedding.html`. Every claim in it is checked against the module
  actually shipped.
- Container image for the benchmark suite (`bench/Dockerfile`) carrying BioLang,
  Python and R/Bioconductor together, so the three are measured by one kernel
  rather than compared across machines.

### Changed
- `edit_distance` now uses Myers' bit-parallel algorithm, which computes 64
  cells of the DP table per word operation. The previous quadratic
  implementation is kept as `edit_distance_dp` and is the oracle the new one is
  tested against, over 2352 random pairs at lengths straddling the word
  boundary (63, 64, 65, 127, 128, 129, 257).
- The published benchmark figures were re-measured on this release. They had
  been labelled v0.3.0, were actually from 0.2.1, and were understating current
  performance: ENCODE overlap 7.1x → 17.0x, protein k-mers 7.0x → 14.0x. See
  #4 for the five separate faults that had kept the suite from being re-run.
- The Playwright Run-button test now discovers all 45 documentation section
  pages instead of three hardcoded ones, and reads `network = true` from pack
  manifests so a legitimately disabled button is not reported as a failure.

### Fixed
- A `@compile`-decorated function reported "Function is not callable" the moment
  it was called by name. Two call-dispatch paths exist and only one handled
  `CompiledClosure`; the unhandled one is the path every ordinary named call
  takes. The bytecode feature is off by default, so nothing had exercised it.
- `eulerian_cycle` accepted a walk that did not close, and `eulerian_path`
  missed the wrap-around edge because it inspected the path with `windows(2)`.
- `.sh` files were committed with CRLF from a Windows checkout, which makes them
  unrunnable on Linux — the shebang resolves to `bash\r`. `.gitattributes` now
  pins them to LF.
- `benchmarks/run_all.sh` never wrote to `results/latest/`, the directory the
  website quotes, so re-running the suite could not change any published number.

## [1.0.0] - 2026-08-03

### Added
- **Rosalind Textbook Track complete (124/124)** and the language work it
  needed: hidden Markov models (Viterbi, forward, forward-backward, Baum-Welch,
  profile HMMs with silent deletion states), Eulerian cycles and paths via
  Hierholzer's algorithm, cyclopeptide sequencing and spectral convolution,
  suffix arrays by prefix doubling with Kasai LCP, and motif profile builtins.
- Rosalind example packs for the Armory and Algorithmic Heights tracks, with
  the pack manifest format (`packs/<id>/pack.toml`) and the CI gates that verify
  every example still runs.

## [0.3.1] - 2026-03-16

### Added
- BioGist extension v1.1 — 18 entity types (clinical trials, funding,
  repositories, p-values), 500+ drugs, 450+ cell lines, 43 species; inline
  PubMed search, database links, compare tabs, co-occurrence matrix.

## [0.3.0] - 2026-03-12

### Added
- Benchmark suite with native table builtins and I/O optimizations.
- Correctness validation across 9 tasks, including R/Bioconductor comparisons.
- WASM inline SVG rendering.
- BLViewer Chrome extension; biostatistics book.

### Fixed
- Parser handling of `if`/`else` across newlines.
- Builtin count corrected to 750+; plugin test isolation.

## [0.2.1] - 2026-03-09

### Added
- `node_count()` and `edge_count()` graph builtins
- Tutorials: Knowledge Graphs, Enrichment Analysis, LLM Chat, Notebooks
- Tutorial `.bl` scripts in `examples/tutorials/` for all documentation chapters
- CHANGELOG.md for release tracking

### Fixed
- API return type mismatches across 90+ example scripts, website docs, and book chapters
- `string_network()` examples now pass List argument (was incorrectly passing single String)
- `ncbi_search()` documented as returning `List[Str]` (was incorrectly shown as Record with `.ids`/`.count`)
- `ncbi_fetch()`/`ncbi_summary()` examples use correct ids-first argument order
- `uniprot_entry()` field names corrected: `.name`, `.sequence_length`, `.gene_names`
- `ensembl_vep()` examples index into returned List with `[0]`
- `kegg_find()` field names corrected: `.id`, `.description`
- Fabricated function references removed from tutorials and docs
- Added `is_record()` guards for polymorphic `ncbi_gene()` returns
- REPL history for multi-line inputs

---

## [0.2.0] - 2026-03-09

### Added
- **Literate notebooks** — mixed markdown + code cells, export to HTML/PDF
- **Knowledge graphs** — `graph()`, `add_node()`, `add_edge()`, `shortest_path()`, `connected_components()`
- **PDB enrichment** — `pdb_entry()`, `pdb_search()`, `pdb_sequence()` builtins
- **Enrichment analysis** — `go_enrichment()`, `kegg_enrichment()`, `pathway_enrichment()`
- **Self-update** — `bl update` checks GitHub releases and updates in-place
- **IUPAC validation** for bio literals (`dna"..."`, `rna"..."`, `protein"..."`) and type constructors
- CARGO_PKG_VERSION used for CLI and REPL version strings (no more hardcoded versions)

---

## [0.1.0] - 2026-03-08

### Added
- **Core language**: pipe-first syntax (`|>`), lambdas (`|x| expr`), pattern matching
- **Bio literals**: `dna"ATCG"`, `rna"AUGC"`, `protein"MKT..."` with compile-time type
- **750+ builtins** covering:
  - Sequence ops: `complement`, `reverse_complement`, `translate`, `gc_content`, `kmer_count`
  - File I/O: `read_fasta`, `read_fastq`, `read_vcf`, `read_bed`, `read_gff`, `write_fasta`
  - Statistics: `mean`, `median`, `sd`, `cor`, `t_test`, `chi_sq`, `p_adjust`, `anova`
  - Linear algebra: `matrix`, `dot`, `transpose`, `solve`, `eigenvalues`
  - Tables: `select`, `filter`, `mutate`, `group_by`, `summarize`, `join`, `pivot`
  - Intervals: `interval_tree`, `query_overlaps`, `query_nearest`, `coverage`
  - Plotting: `plot`, `histogram`, `scatter`, `heatmap`, `volcano_plot`, `genome_track`
  - Parallel: `par_map`, `par_filter`
  - Streams: lazy evaluation with `stream`, `take`, `collect`
- **12 API clients**: NCBI, Ensembl, UniProt, UCSC, BioMart, KEGG, STRING, PDB, Reactome, GO, COSMIC, NCBI Datasets
- **Plugin system**: subprocess JSON protocol, supports Python/Deno/R/native plugins
- **REPL**: `:env`, `:reset`, `:load`, `:save`, `:time`, `:type`, `:plugins`, `:profile`
- **LSP**: diagnostics, completion, hover (via `bl-lsp` / `bl lsp`)
- **CLI**: `bl run`, `bl repl`, `bl lsp`, `bl init`, `bl plugins`, `bl add`, `bl remove`
- **Bytecode compiler** (experimental) and **JIT** (Cranelift, feature-gated)
- **mdBook documentation** — 18 chapters covering language, APIs, and workflows
- **Website** with getting started guide, API docs, tutorials, and examples
- **GitHub Actions** — CI, release builds (Linux/macOS/Windows), GitHub Pages deployment
- **bio-core** shared types: `BioSequence`, `GenomicInterval`, `Variant`, `Gene`, `Genome`, `AlignedRead`

---

[Unreleased]: https://github.com/oriclabs/biolang/compare/v0.2.1...HEAD
[0.2.1]: https://github.com/oriclabs/biolang/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/oriclabs/biolang/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/oriclabs/biolang/releases/tag/v0.1.0
