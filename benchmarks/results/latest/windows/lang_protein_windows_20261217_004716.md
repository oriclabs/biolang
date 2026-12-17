# Protein Analysis Benchmark Report

**Category**: language / protein
**Platform**: Microsoft Windows 10.0.26100 , AMD EPYC 7763 64-Core Processor, 16 GB
**Date**: 2026-12-17 00:47:12

## Execution Time (seconds, best of 3)

| Task | BioLang | Python | R | BL vs Py | BL vs R |
|---|---|---|---|---|---|
| Protein K-mers | 0.105 | 0.273 | 1.868 | 2.6x | 17.8x |

## Lines of Code

| Task | BioLang | Python | R |
|---|---|---|---|
| Protein K-mers | 13 | 26 | 19 |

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

