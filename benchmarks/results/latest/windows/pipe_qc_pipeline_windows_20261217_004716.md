# QC Pipeline Benchmark Report

**Category**: pipelines / qc_pipeline
**Platform**: Microsoft Windows 10.0.26100 , AMD EPYC 7763 64-Core Processor, 16 GB
**Date**: 2026-12-17 00:47:12

## Execution Time (seconds, best of 3)

| Task | BioLang | Python | R | BL vs Py | BL vs R |
|---|---|---|---|---|---|
| FASTQ QC Pipeline | 1.177 | 7.509 | - | 6.4x | - |

## Lines of Code

| Task | BioLang | Python | R |
|---|---|---|---|
| FASTQ QC Pipeline | 11 | 14 | - |

## Output Comparison

### FASTQ QC Pipeline

**BioLang**:
```
QC Pipeline Results:
  Reads passing filter: 99983
  Mean quality: 27.5
  Mean length: 125.0
  Min length: 100
  Max length: 150
```

**Python**:
```
QC Pipeline Results:
  Reads passing filter: 99983
  Mean quality: 27.5
  Mean length: 125.0
  Min length: 100
  Max length: 150
```

