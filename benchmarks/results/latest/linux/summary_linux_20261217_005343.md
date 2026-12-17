# BioLang Benchmark Summary

## Platform

| Field | Value |
|---|---|
| Date | 2026-12-17 00:53:43 |
| OS | Linux 7.0.0-1020-azure x86_64 |
| CPU | AMD EPYC 7763 64-Core Processor |
| Cores | 4 |
| RAM | 15 GB |
| BioLang | bl 1.9.1 |
| Python | 3.12.16 |
| R | 4.6.2 |
| Rust | 1.100.1 (20ddd0171 2026-11-25) |
| Runs | 3 (best of) |
| Runner | GitHub Actions ubuntu-24.04 (image ubuntu24 20261129.29.1) |
| Python libraries | Biopython 1.88; NumPy 2.2.6 |
| R libraries | Bioconductor 3.24 (Biostrings 2.82.0, ShortRead 1.72.1, VariantAnnotation 1.60.1, GenomicRanges 1.66.0); dplyr 1.2.1 |
| BioLang binary | release v1.9.1 biolang-linux-x86_64.tar.gz, sha256 checked |
| Workflow run | https://github.com/oriclabs/biolang/actions/runs/49943977215 |

## Sequence I/O

| Task | BioLang | Python | R | BL vs Py | BL vs R | LOC BL/Py/R |
|---|---|---|---|---|---|---|
| FASTA Statistics | 0.251s | 0.523s | 2.068s | 2.0x | 8.2x | 9 / 22 / 16 |
| FASTQ QC | 0.764s | 4.867s | 3.829s | 6.3x | 5.0x | 13 / 14 / 13 |
| E.coli Genome Stats | 0.047s | 0.263s | 1.797s | 5.5x | 38.2x | 8 / 22 / 16 |
| Human Chr22 Stats | 0.374s | 0.678s | 2.290s | 1.8x | 6.1x | 6 / 21 / 14 |
| GC Content (51 MB) | 0.591s | 1.375s | 2.274s | 2.3x | 3.8x | 9 / 8 / 7 |
| Reverse Complement | 0.360s | 0.384s | 2.131s | 1.0x | 5.9x | 5 / 6 / 7 |

## K-mer Analysis

| Task | BioLang | Python | R | BL vs Py | BL vs R | LOC BL/Py/R |
|---|---|---|---|---|---|---|
| K-mer Counting | 14.893s | 29.391s | - | 1.9x | - | 7 / 15 / - |
| Chr22 21-mer Count | 21.491s | 43.224s | - | 2.0x | - | 7 / 16 / - |

## Variant Analysis

| Task | BioLang | Python | R | BL vs Py | BL vs R | LOC BL/Py/R |
|---|---|---|---|---|---|---|
| VCF Filtering | 0.081s | 0.120s | 9.168s | 1.4x | 113.1x | 11 / 28 / 19 |
| ClinVar Variants | 0.159s | 0.136s | 1.150s | .8x | 7.2x | 20 / 28 / 36 |

## Data Wrangling

| Task | BioLang | Python | R | BL vs Py | BL vs R | LOC BL/Py/R |
|---|---|---|---|---|---|---|
| CSV Join + Group-by | 0.029s | 0.058s | 0.531s | 2.0x | 18.3x | 20 / 35 / 31 |

## Protein Analysis

| Task | BioLang | Python | R | BL vs Py | BL vs R | LOC BL/Py/R |
|---|---|---|---|---|---|---|
| Protein K-mers | 0.020s | 0.238s | 1.819s | 11.9x | 90.9x | 13 / 26 / 19 |

## File I/O

| Task | BioLang | Python | R | BL vs Py | BL vs R | LOC BL/Py/R |
|---|---|---|---|---|---|---|
| FASTA Small (30 KB) | 0.008s | 0.215s | 1.810s | 26.8x | 226.2x | 3 / 5 / 4 |
| FASTA Medium (4.6 MB) | 0.049s | 0.235s | 1.810s | 4.7x | 36.9x | 3 / 5 / 4 |
| FASTA Large (51 MB) | 0.403s | 0.460s | 2.168s | 1.1x | 5.3x | 3 / 5 / 4 |
| FASTQ (26 MB) | 0.522s | 1.793s | 3.852s | 3.4x | 7.3x | 3 / 5 / 5 |
| VCF (2.3 MB) | 0.030s | 0.023s | 0.228s | .7x | 7.6x | 2 / 6 / 3 |
| CSV (0.1 MB) | 0.011s | 0.030s | 0.190s | 2.7x | 17.2x | 3 / 6 / 3 |
| FASTA gzipped (1.3 MB) | 0.057s | 0.258s | 1.845s | 4.5x | 32.3x | 3 / 7 / 4 |
| FASTA Large gzipped (10 MB) | 0.463s | 0.671s | 2.443s | 1.4x | 5.2x | 3 / 7 / 4 |
| Write Filtered FASTA | 0.378s | 0.484s | 2.099s | 1.2x | 5.5x | 6 / 7 / 7 |
| GFF3 (1.7 MB) | 0.039s | 0.028s | 0.331s | .7x | 8.4x | 6 / 17 / 7 |
| GFF3 Ensembl chr22 | 0.121s | 0.069s | - | .5x | - | 6 / 18 / - |

## Interval Operations

| Task | BioLang | Python | R | BL vs Py | BL vs R | LOC BL/Py/R |
|---|---|---|---|---|---|---|
| BED Interval Overlap | 0.024s | 0.053s | 1.685s | 2.2x | 70.2x | 7 / 27 / 11 |
| ENCODE Peak Overlap | 0.159s | 5.477s | - | 34.4x | - | 7 / 34 / - |

## QC Pipeline

| Task | BioLang | Python | R | BL vs Py | BL vs R | LOC BL/Py/R |
|---|---|---|---|---|---|---|
| FASTQ QC Pipeline | 1.032s | 7.887s | - | 7.6x | - | 11 / 14 / - |

## Variant Pipeline

| Task | BioLang | Python | R | BL vs Py | BL vs R | LOC BL/Py/R |
|---|---|---|---|---|---|---|
| Variant Analysis Pipeline | 0.094s | 0.190s | - | 2.0x | - | 8 / 29 / - |
| ClinVar Variant Pipeline | 0.103s | 0.174s | - | 1.6x | - | 16 / 31 / - |

## Multi-Sample Pipeline

| Task | BioLang | Python | R | BL vs Py | BL vs R | LOC BL/Py/R |
|---|---|---|---|---|---|---|
| Multi-Sample Aggregation | 0.026s | 0.068s | - | 2.6x | - | 22 / 42 / - |

## RNA-seq Mini Pipeline

| Task | BioLang | Python | R | BL vs Py | BL vs R | LOC BL/Py/R |
|---|---|---|---|---|---|---|
| RNA-seq DE Analysis | 0.011s | 0.022s | - | 2.0x | - | 25 / 36 / - |

## Annotation Pipeline

| Task | BioLang | Python | R | BL vs Py | BL vs R | LOC BL/Py/R |
|---|---|---|---|---|---|---|
| Variant Annotation | 0.085s | 0.095s | - | 1.1x | - | 12 / 29 / - |
| ClinVar + Ensembl Annotation | 0.079s | 0.061s | - | .7x | - | 12 / 31 / - |

## Methodology

- **Time**: Wall-clock via `time` builtin, best of 3 consecutive runs
- **LOC**: Non-blank, non-comment lines (idiomatic code per language)
- **Data**: Synthetic is reproducible (seed=42); real-world from public databases
- **Conditions**: All tasks ran sequentially, no other heavy processes
- **K-mer note**: BioLang counts *canonical* (strand-agnostic) 21-mers -- strictly more work than Python's forward-only approach

---
*Generated by BioLang Benchmark Suite on 2026-12-17 00:53:43*
