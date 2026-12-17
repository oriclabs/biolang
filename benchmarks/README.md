# BioLang Benchmarks

Comparative benchmarks: **BioLang** vs **Python + BioPython** vs **R + Bioconductor**.

32 tasks across 12 categories on synthetic and real-world data (NCBI, UniProt, ClinVar, ENCODE, Ensembl).

## Setup

### 1. Install BioLang

```bash
# From the biolang repo root
cargo install --path crates/bl-cli
bl --version
```

### 2. Install Python dependencies

#### Linux / macOS

```bash
cd benchmarks

# Automated (creates .venv, installs biopython)
./setup_python.sh

# — or manual —
python3 -m venv .venv
source .venv/bin/activate
pip install biopython
```

#### Windows (PowerShell)

```powershell
cd benchmarks

# Automated (creates .venv, installs biopython)
powershell -ExecutionPolicy Bypass -File .\setup_python.ps1

# — or manual —
python -m venv .venv
.\.venv\Scripts\Activate.ps1
pip install biopython
```

**Required packages:**

| Package | PyPI | Used by |
|---|---|---|
| `biopython` | `pip install biopython` | FASTA/FASTQ parsing, sequence ops, protein analysis (most benchmarks) |

Standard library modules used (no install needed): `csv`, `re`, `gzip`, `collections`, `statistics`, `math`.

### 3. Install R dependencies (optional)

#### Linux / macOS

```bash
# Automated (installs BiocManager + all Bioconductor packages)
./setup_r.sh

# — or manual —
Rscript -e 'install.packages("BiocManager", repos="https://cloud.r-project.org")'
Rscript -e 'BiocManager::install(c("Biostrings", "ShortRead", "VariantAnnotation", "GenomicRanges"))'
Rscript -e 'install.packages("dplyr", repos="https://cloud.r-project.org")'
```

#### Windows (PowerShell)

```powershell
# Automated
powershell -ExecutionPolicy Bypass -File .\setup_r.ps1

# — or manual —
Rscript -e "install.packages('BiocManager', repos='https://cloud.r-project.org')"
Rscript -e "BiocManager::install(c('Biostrings', 'ShortRead', 'VariantAnnotation', 'GenomicRanges'))"
Rscript -e "install.packages('dplyr', repos='https://cloud.r-project.org')"
```

**Required R packages:**

| Package | Source | Used by |
|---|---|---|
| `Biostrings` | Bioconductor | FASTA parsing, sequence ops, protein, GC content, reverse complement |
| `ShortRead` | Bioconductor | FASTQ parsing and QC |
| `VariantAnnotation` | Bioconductor | VCF parsing and filtering |
| `GenomicRanges` | Bioconductor | BED interval overlap |
| `dplyr` | CRAN | CSV join and group-by |

R is optional -- the runner skips R benchmarks if `Rscript` is not found, and reports failed R benchmarks as `null` if packages are missing.

### 4. Generate benchmark data

```bash
cd benchmarks   # if not already there

# Synthetic data (~55 MB) — required
python3 generate_data.py

# Real-world data (~70 MB compressed) — recommended
python3 download_data.py
```

### 5. Run benchmarks

```bash
# Linux / macOS (activate venv first if you used setup_python.sh)
source .venv/bin/activate
./run_all.sh

# Windows (PowerShell)
powershell -ExecutionPolicy Bypass -File .\run_all.ps1
```

The runner checks dependencies at startup and warns about missing packages. Failed benchmarks are reported as `FAILED` in the console and `null` in the YAML scores file (not silently timed as 0s).

### WSL / Linux notes

If running in WSL, make sure Python packages are installed **inside WSL**, not in the Windows Python. The runner auto-activates `.venv/bin/activate` if present.

```bash
# Verify biopython is available
python3 -c "from Bio import SeqIO; print('biopython OK')"

# Verify R packages (if using R)
Rscript -e 'library(Biostrings); cat("Biostrings OK\n")'
```

---

## Categories

### Language Benchmarks

| Category | Benchmarks | What It Tests |
|---|---|---|
| **Sequence I/O** | FASTA stats, FASTQ QC, genome stats, chr22 stats | Parsing + basic analysis |
| **K-mer Analysis** | K-mer counting (synthetic), chr22 21-mers (real) | Hash-based counting at scale |
| **Variant Analysis** | VCF filtering, ClinVar pathogenicity | Structured variant processing |
| **Data Wrangling** | CSV join + group-by + summarize | Table operations |
| **Protein Analysis** | Proteome stats, protein k-mers | Protein sequence processing |
| **File I/O** | FASTA (small/medium/large), FASTQ, VCF, CSV, GFF3 | Pure parsing speed |
| **Intervals** | BED overlap (synthetic), ENCODE peak overlap (real) | Genomic interval operations |

### Pipeline Benchmarks

| Category | Stages | What It Tests |
|---|---|---|
| **QC Pipeline** | Read FASTQ -> filter -> stats -> report | Multi-stage pipe chain |
| **Variant Pipeline** | Read VCF -> filter -> classify -> summarize | Pipeline with grouping |
| **Multi-Sample** | Load sheets -> join -> per-cohort stats -> aggregate | Batch processing pattern |
| **RNA-seq Mini** | Count matrix -> normalize -> DE analysis | Expression analysis |
| **Annotation** | Read VCF -> classify -> annotate -> report | Variant annotation workflow |

## Filtering

```bash
# By group
./run_all.sh language              # All language benchmarks
./run_all.sh pipelines             # All pipeline benchmarks

# By category
./run_all.sh kmer                  # K-mer analysis only
./run_all.sh file_io               # File I/O only
./run_all.sh qc                    # QC pipeline only
./run_all.sh variant               # Variant benchmarks (language + pipeline)
```

```powershell
powershell -ExecutionPolicy Bypass -File .\run_all.ps1 kmer
powershell -ExecutionPolicy Bypass -File .\run_all.ps1 file_io
powershell -ExecutionPolicy Bypass -File .\run_all.ps1 pipelines
```

## Directory Structure

```
benchmarks/
  setup_python.sh         # Python dependency installer (creates .venv)
  setup_r.sh              # R/Bioconductor dependency installer
  generate_data.py        # Synthetic data generator
  download_data.py        # Real-world data downloader
  run_all.sh              # Linux/macOS runner
  run_all.ps1             # Windows runner
  language/
    sequence_io/          # FASTA/FASTQ stats, genome analysis
      biolang/  python/  r/
    kmer/                 # K-mer counting and analysis
      biolang/  python/  r/
    variants/             # VCF filtering and annotation
      biolang/  python/  r/
    wrangling/            # CSV joins, group-by, summarize
      biolang/  python/  r/
    protein/              # Protein sequence analysis
      biolang/  python/  r/
    file_io/              # Pure file parsing speed
      biolang/  python/  r/
    intervals/            # BED/ENCODE interval overlap
      biolang/  python/  r/
  pipelines/
    qc_pipeline/          # Multi-stage QC workflow
      biolang/  python/
    variant_pipeline/     # Variant analysis workflow
      biolang/  python/
    multi_sample/         # Batch sample processing
      biolang/  python/
    rnaseq_mini/          # Expression analysis
      biolang/  python/
    annotation/           # Variant annotation
      biolang/  python/
  data/                   # Synthetic data (generate_data.py)
  data_real/              # Real-world data (download_data.py)
  results/                # Output reports and YAML scores
```

## Data

### Synthetic Data

```bash
python3 generate_data.py
```

| File | Size | Contents |
|---|---|---|
| `sequences.fa` | 27 MB | 10,000 random sequences (500-5000 bp, seed=42) |
| `reads.fq` | 26 MB | 100,000 random reads (100-150 bp, Q15-Q40) |
| `variants.vcf` | 2.3 MB | 50,000 random variants (80% SNPs, 20% indels) |
| `samples.csv` | 0.1 MB | 5,000 samples with depth/quality/read_count |
| `metadata.csv` | 0.1 MB | 5,000 samples with cohort/site/age/sex |

### Real-World Data

```bash
python3 download_data.py               # Download all (~70 MB compressed)
python3 download_data.py ecoli         # Just E. coli genome + proteome
python3 download_data.py clinvar       # Just ClinVar VCF
python3 download_data.py chr22         # Just human chr22
python3 download_data.py encode        # ENCODE ChIP-seq peaks (BED)
python3 download_data.py ensembl       # Ensembl GFF3 gene annotations
```

| File | Size | Source |
|---|---|---|
| `sarscov2_genome.fa` | 30 KB | NCBI RefSeq -- SARS-CoV-2 reference |
| `ecoli_genome.fa` | 4.7 MB | NCBI RefSeq -- E. coli K-12 MG1655 |
| `ecoli_proteome.fa` | 1.9 MB | UniProt -- reviewed E. coli K-12 proteins |
| `clinvar_20k.vcf` | 8.7 MB | NCBI ClinVar -- 20,000 clinical variants (GRCh38, chr1) |
| `clinvar_diverse.vcf` | 9.3 MB | NCBI ClinVar -- ~1000 variants/chrom x 24 chromosomes |
| `human_chr22.fa` | 51 MB | NCBI RefSeq -- Human GRCh38 chromosome 22 |
| `encode_h3k27ac_peaks.bed` | ~3 MB | ENCODE -- H3K27ac ChIP-seq peaks (GM12878) |
| `encode_ctcf_peaks.bed` | ~2 MB | ENCODE -- CTCF ChIP-seq peaks (GM12878) |
| `ensembl_chr22.gff3` | ~5 MB | Ensembl -- GRCh38.112 chr22 gene annotations |
| `gene_annotations.csv` | ~50 KB | Derived from Ensembl GFF3 (gene/pathway/biotype) |

## Output

Each run produces:

- `results/scores_<platform>_<timestamp>.yaml` -- **single source of truth** for all benchmark numbers
- `results/summary_<platform>_<timestamp>.md` -- human-readable report with all categories
- `results/lang_<category>_<platform>_<timestamp>.md` -- per-category detail with output comparison
- `results/pipe_<category>_<platform>_<timestamp>.md` -- pipeline detail with output comparison

At the end of a run, `scores.yaml`, `summary.md` and that run's per-category files are copied to `results/latest/<platform>/`, the set the docs and website quote. Earlier published sets are kept under `results/archive/`.

## Methodology

- **Time**: Wall-clock, best of 3 consecutive runs
- **LOC**: Non-blank, non-comment lines (idiomatic code per language)
- **Data**: Synthetic is reproducible (seed=42); real-world from public databases
- **Conditions**: All tasks run sequentially, no other heavy processes
- **Error handling**: Failed benchmarks (missing dependencies, runtime errors) are reported as `null`, not silently timed
- **K-mer note**: BioLang counts *canonical* (strand-agnostic) 21-mers. Python counts *raw* (forward-only) k-mers. Canonical counting is strictly more work, making BioLang's timing conservative.

## Results

BioLang 1.9.1, measured 2026-12-17 by `.github/workflows/benchmarks.yml` on GitHub-hosted runners ([run](https://github.com/oriclabs/biolang/actions/runs/49943977215)). Both jobs ran on an AMD EPYC 7763 with 4 vCPU (2 cores, 4 threads):

- **Linux**: runner `ubuntu-24.04`, 15 GB RAM, Python 3.12.16, R 4.6.2
- **Windows**: runner `windows-2025` (Windows Server 2025, build 26100), 16 GB RAM, Python 3.12.10, R 4.6.2

Biopython 1.88, NumPy 2.2.6, Bioconductor 3.24 (Biostrings 2.82.0, ShortRead 1.72.1, VariantAnnotation 1.60.1, GenomicRanges 1.66.0), dplyr 1.2.1. BioLang is the released v1.9.1 binary, checksum-verified, not a local build. Each task is the best of 3 runs; times are whole-script, so interpreter startup and library imports are included.

Sources: `results/latest/linux/scores.yaml` and `results/latest/windows/scores.yaml` (with `summary.md` beside each). Every figure below comes from those files.

### Summary

| | Linux | Windows |
|---|---|---|
| BioLang faster than Python | 27 of 32 tasks | 19 of 32 tasks |
| BioLang faster than R | all 21 tasks with an R version | all 21 |

#### Where BioLang is clearly faster

| Task | Linux BL / Py | Linux | Windows BL / Py | Windows |
|---|---|---|---|---|
| ENCODE Peak Overlap | 0.159s / 5.477s | **34.4x** | 0.217s / 5.119s | **23.6x** |
| Protein K-mers | 0.020s / 0.238s | **11.9x** | 0.105s / 0.273s | **2.6x** |
| FASTQ QC Pipeline | 1.032s / 7.887s | **7.6x** | 1.177s / 7.509s | **6.4x** |
| FASTQ QC | 0.764s / 4.867s | **6.4x** | 0.961s / 4.655s | **4.8x** |
| E.coli Genome Stats | 0.047s / 0.263s | **5.6x** | 0.132s / 0.297s | **2.2x** |
| GC Content (51 MB) | 0.591s / 1.375s | **2.3x** | 0.677s / 1.168s | **1.7x** |
| Chr22 21-mer Count | 21.491s / 43.224s | **2.0x** | 21.917s / 38.536s | **1.8x** |
| K-mer Counting | 14.893s / 29.391s | **2.0x** | 15.465s / 26.052s | **1.7x** |

The k-mer rows are the ones to cite: they run long enough that startup does not matter. BioLang counts canonical 21-mers, which is more work than Python's forward-only count.

#### Where Python is faster

| Task | Linux BL / Py | Linux | Windows BL / Py | Windows |
|---|---|---|---|---|
| GFF3 Ensembl chr22 | 0.121s / 0.069s | Py 1.8x | 0.175s / 0.092s | Py 1.9x |
| GFF3 (1.7 MB) | 0.039s / 0.028s | Py 1.4x | 0.109s / 0.043s | Py 2.5x |
| VCF (2.3 MB) | 0.030s / 0.023s | Py 1.3x | 0.123s / 0.037s | Py 3.3x |
| ClinVar + Ensembl Annotation | 0.079s / 0.061s | Py 1.3x | 0.158s / 0.090s | Py 1.8x |
| ClinVar Variants | 0.159s / 0.136s | Py 1.2x | 0.265s / 0.156s | Py 1.7x |

On Windows Python also wins CSV (0.1 MB), CSV Join + Group-by, VCF Filtering, BED Interval Overlap, RNA-seq DE Analysis, Multi-Sample Aggregation, Variant Annotation and, narrowly, FASTA Large (51 MB): 13 tasks in all.

#### Windows: process startup

Starting a `bl` process costs far more on the Windows runner than on Linux: the 30 KB FASTA parse, which is almost all startup, takes 0.090s on Windows and 0.008s on Linux. Every BioLang task carries those ~90 ms, so on Windows BioLang loses every task that Python finishes in under 100 ms (nine of them), and the small-file ratios there say more about process creation than about parsing.

#### Compared with the August 2026 set

The previous results (bl 1.0.0 on Linux, bl 1.1.0 on Windows, both on an Intel i9-12900K desktop) are kept in `results/archive/2026-08/`. They are not like-for-like with these: different hardware, a shared 4-vCPU cloud VM instead of a desktop, and different BioLang, Python and R versions. On the runners most speedups over Biopython are smaller than they were in August (K-mer Counting 3.3x then, 2.0x now; GC Content 5.8x then, 2.3x now), because BioLang's times rose more than Python's on this hardware. ENCODE Peak Overlap is the exception: it is wider now.

Full results with output comparison are in `results/latest/`.
