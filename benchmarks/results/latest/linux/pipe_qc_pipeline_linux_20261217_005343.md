# QC Pipeline Benchmark Report

**Platform**: Linux 7.0.0-1020-azure x86_64, AMD EPYC 7763 64-Core Processor, 15 GB
**Date**: 2026-12-17 00:53:43

## Execution Time (seconds, best of 3)

| Task | BioLang | Python | R | BL vs Py | BL vs R |
|---|---|---|---|---|---|
| FASTQ QC Pipeline | 1.032 | 7.887 | - | 7.6x | - |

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

