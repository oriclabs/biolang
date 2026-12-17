# Protein Analysis Benchmark Report

**Platform**: Linux 7.0.0-1020-azure x86_64, AMD EPYC 7763 64-Core Processor, 15 GB
**Date**: 2026-12-17 00:53:43

## Execution Time (seconds, best of 3)

| Task | BioLang | Python | R | BL vs Py | BL vs R |
|---|---|---|---|---|---|
| Protein K-mers | 0.020 | 0.238 | 1.819 | 11.9x | 90.9x |

## Output Comparison

### Protein K-mers

**BioLang**:
```
Proteins: 4531
Total residues: 1387926
Mean length: 306.3
Min length: 8
Max length: 2339
N50: 392
Short (<200 aa): 1566
Medium (200-499 aa): 2369
Long (>=500 aa): 596
```

**Python**:
```
Proteins: 4531
Total residues: 1387926
Mean length: 306.3
Min length: 8
Max length: 2339
N50: 392
Short (<200 aa): 1566
Medium (200-499 aa): 2369
Long (>=500 aa): 596
```

**R**:
```
Proteins: 4531
Total residues: 1387926
Mean length: 306.3
Min length: 8
Max length: 2339
N50: 392
Short (<200 aa): 1566
Medium (200-499 aa): 2369
Long (>=500 aa): 596
```

