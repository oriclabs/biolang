# Interval Operations Benchmark Report

**Platform**: Linux 7.0.0-1020-azure x86_64, AMD EPYC 7763 64-Core Processor, 15 GB
**Date**: 2026-12-17 00:53:43

## Execution Time (seconds, best of 3)

| Task | BioLang | Python | R | BL vs Py | BL vs R |
|---|---|---|---|---|---|
| BED Interval Overlap | 0.024 | 0.053 | 1.685 | 2.2x | 70.2x |
| ENCODE Peak Overlap | 0.159 | 5.477 | - | 34.4x | - |

## Output Comparison

### BED Interval Overlap

**BioLang**:
```
Regions: 10000
Queries: 1000
Total overlaps: 13
```

**Python**:
```
Regions: 10000
Queries: 1000
Total overlaps: 13
```

**R**:
```
Regions: 10000
Queries: 1000
Total overlaps: 13
```

### ENCODE Peak Overlap

**BioLang**:
```
H3K27ac peaks (regions): 52455
CTCF peaks (queries): 41952
Total overlaps: 7301
```

**Python**:
```
H3K27ac peaks (regions): 52455
CTCF peaks (queries): 41952
Total overlaps: 7301
```

