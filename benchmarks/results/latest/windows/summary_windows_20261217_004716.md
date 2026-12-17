# BioLang Benchmark Summary

## Platform

| Field | Value |
|---|---|
| Date | 2026-12-17 00:47:12 |
| OS | Microsoft Windows 10.0.26100  |
| Architecture | X64 |
| CPU | AMD EPYC 7763 64-Core Processor |
| Cores | 2 cores / 4 threads |
| RAM | 16 GB |
| BioLang | 1.9.1 |
| Python | 3.12.10 |
| R | 4.6.2 |
| Rust | 1.100.1 (20ddd0171 2026-11-25) |
| Runs | 3 (best of) |
| Runner | GitHub Actions windows-2025 (image win25-vs2026 20261207.335.1) |
| Python libraries | Biopython 1.88; NumPy 2.2.6 |
| R libraries | Bioconductor 3.24 (Biostrings 2.82.0, ShortRead 1.72.1, VariantAnnotation 1.60.1, GenomicRanges 1.66.0); dplyr 1.2.1 |
| BioLang binary | release v1.9.1 biolang-windows-x86_64.zip, sha256 checked |
| Workflow run | https://github.com/oriclabs/biolang/actions/runs/49943977215 |

## Sequence I/O

| Task | BioLang | Python | R | BL vs Py | BL vs R | LOC BL/Py/R |
|---|---|---|---|---|---|---|
| FASTA Statistics | 0.35s | 0.603s | 2.226s | **1.7x** | **6.4x** | 9 / 22 / 16 |
| FASTQ QC | 0.961s | 4.655s | 4.174s | **4.8x** | **4.3x** | 13 / 14 / 13 |
| E.coli Genome Stats | 0.132s | 0.297s | 1.912s | **2.2x** | **14.5x** | 8 / 22 / 16 |
| Human Chr22 Stats | 0.477s | 0.641s | 2.372s | **1.3x** | **5x** | 6 / 21 / 14 |
| GC Content (51 MB) | 0.677s | 1.168s | 2.371s | **1.7x** | **3.5x** | 9 / 8 / 7 |
| Reverse Complement | 0.44s | 0.486s | 2.224s | 1.1x | **5.1x** | 5 / 6 / 7 |

## K-mer Analysis

| Task | BioLang | Python | R | BL vs Py | BL vs R | LOC BL/Py/R |
|---|---|---|---|---|---|---|
| K-mer Counting | 15.465s | 26.052s | - | **1.7x** | - | 7 / 15 / - |
| Chr22 21-mer Count | 21.917s | 38.536s | - | **1.8x** | - | 7 / 16 / - |

## Variant Analysis

| Task | BioLang | Python | R | BL vs Py | BL vs R | LOC BL/Py/R |
|---|---|---|---|---|---|---|
| VCF Filtering | 0.159s | 0.133s | 9.191s | 0.8x | **57.8x** | 11 / 28 / 19 |
| ClinVar Variants | 0.265s | 0.156s | 1.175s | 0.6x | **4.4x** | 20 / 28 / 36 |

## Data Wrangling

| Task | BioLang | Python | R | BL vs Py | BL vs R | LOC BL/Py/R |
|---|---|---|---|---|---|---|
| CSV Join + Group-by | 0.106s | 0.072s | 0.619s | 0.7x | **5.8x** | 20 / 35 / 31 |

## Protein Analysis

| Task | BioLang | Python | R | BL vs Py | BL vs R | LOC BL/Py/R |
|---|---|---|---|---|---|---|
| Protein K-mers | 0.105s | 0.273s | 1.868s | **2.6x** | **17.8x** | 13 / 26 / 19 |

## File I/O

| Task | BioLang | Python | R | BL vs Py | BL vs R | LOC BL/Py/R |
|---|---|---|---|---|---|---|
| FASTA Small (30 KB) | 0.09s | 0.241s | 1.859s | **2.7x** | **20.7x** | 3 / 5 / 4 |
| FASTA Medium (4.6 MB) | 0.131s | 0.26s | 1.866s | **2x** | **14.2x** | 3 / 5 / 4 |
| FASTA Large (51 MB) | 0.485s | 0.471s | 2.22s | 1x | **4.6x** | 3 / 5 / 4 |
| FASTQ (26 MB) | 0.619s | 1.626s | 4.013s | **2.6x** | **6.5x** | 3 / 5 / 5 |
| VCF (2.3 MB) | 0.123s | 0.037s | 0.216s | 0.3x | **1.8x** | 2 / 6 / 3 |
| CSV (0.1 MB) | 0.091s | 0.042s | 0.182s | 0.5x | **2x** | 3 / 6 / 3 |
| FASTA gzipped (1.3 MB) | 0.14s | 0.28s | 1.9s | **2x** | **13.6x** | 3 / 7 / 4 |
| FASTA Large gzipped (10 MB) | 0.554s | 0.67s | 2.457s | **1.2x** | **4.4x** | 3 / 7 / 4 |
| Write Filtered FASTA | 0.457s | 0.673s | 2.158s | **1.5x** | **4.7x** | 6 / 7 / 7 |
| GFF3 (1.7 MB) | 0.109s | 0.043s | 0.328s | 0.4x | **3x** | 6 / 17 / 7 |
| GFF3 Ensembl chr22 | 0.175s | 0.092s | - | 0.5x | - | 6 / 18 / - |

## Interval Operations

| Task | BioLang | Python | R | BL vs Py | BL vs R | LOC BL/Py/R |
|---|---|---|---|---|---|---|
| BED Interval Overlap | 0.099s | 0.064s | 1.688s | 0.6x | **17.1x** | 7 / 27 / 11 |
| ENCODE Peak Overlap | 0.217s | 5.119s | - | **23.6x** | - | 7 / 34 / - |

## QC Pipeline

| Task | BioLang | Python | R | BL vs Py | BL vs R | LOC BL/Py/R |
|---|---|---|---|---|---|---|
| FASTQ QC Pipeline | 1.177s | 7.509s | - | **6.4x** | - | 11 / 14 / - |

## Variant Pipeline

| Task | BioLang | Python | R | BL vs Py | BL vs R | LOC BL/Py/R |
|---|---|---|---|---|---|---|
| Variant Analysis Pipeline | 0.174s | 0.199s | - | 1.1x | - | 8 / 29 / - |
| ClinVar Variant Pipeline | 0.184s | 0.201s | - | 1.1x | - | 16 / 31 / - |

## Multi-Sample Pipeline

| Task | BioLang | Python | R | BL vs Py | BL vs R | LOC BL/Py/R |
|---|---|---|---|---|---|---|
| Multi-Sample Aggregation | 0.107s | 0.083s | - | 0.8x | - | 22 / 42 / - |

## RNA-seq Mini Pipeline

| Task | BioLang | Python | R | BL vs Py | BL vs R | LOC BL/Py/R |
|---|---|---|---|---|---|---|
| RNA-seq DE Analysis | 0.093s | 0.036s | - | 0.4x | - | 25 / 36 / - |

## Annotation Pipeline

| Task | BioLang | Python | R | BL vs Py | BL vs R | LOC BL/Py/R |
|---|---|---|---|---|---|---|
| Variant Annotation | 0.164s | 0.113s | - | 0.7x | - | 12 / 29 / - |
| ClinVar + Ensembl Annotation | 0.158s | 0.09s | - | 0.6x | - | 12 / 31 / - |


## Methodology

- **Time**: Wall-clock via `Stopwatch`, best of 3 consecutive runs
- **LOC**: Non-blank, non-comment lines (idiomatic code per language)
- **Data**: Synthetic is reproducible (seed=42); real-world from public databases
- **Conditions**: All tasks ran sequentially, no other heavy processes
- **K-mer note**: BioLang counts *canonical* (strand-agnostic) 21-mers -- strictly more work than Python's forward-only approach

---
*Generated by BioLang Benchmark Suite on 2026-12-17 00:47:12*