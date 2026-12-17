# RNA-seq Mini Pipeline Benchmark Report

**Platform**: Linux 7.0.0-1020-azure x86_64, AMD EPYC 7763 64-Core Processor, 15 GB
**Date**: 2026-12-17 00:53:43

## Execution Time (seconds, best of 3)

| Task | BioLang | Python | R | BL vs Py | BL vs R |
|---|---|---|---|---|---|
| RNA-seq DE Analysis | 0.011 | 0.022 | - | 2.0x | - |

## Output Comparison

### RNA-seq DE Analysis

**BioLang**:
```
RNA-seq Mini Pipeline:
  Genes: 100
  Samples: 20
  DE genes (|log2FC| >= 0.585): 2
  Upregulated: 2
  Downregulated: 0
```

**Python**:
```
RNA-seq Mini Pipeline:
  Genes: 100
  Samples: 20
  DE genes (|log2FC| >= 0.585): 2
  Upregulated: 2
  Downregulated: 0
```

