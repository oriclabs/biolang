# Interval Operations Benchmark Report

**Category**: language / intervals
**Platform**: Microsoft Windows 10.0.26100 , AMD EPYC 7763 64-Core Processor, 16 GB
**Date**: 2026-12-17 00:47:12

## Execution Time (seconds, best of 3)

| Task | BioLang | Python | R | BL vs Py | BL vs R |
|---|---|---|---|---|---|
| BED Interval Overlap | 0.099 | 0.064 | 1.688 | 0.6x | 17.1x |
| ENCODE Peak Overlap | 0.217 | 5.119 | - | 23.6x | - |

## Lines of Code

| Task | BioLang | Python | R |
|---|---|---|---|
| BED Interval Overlap | 7 | 27 | 11 |
| ENCODE Peak Overlap | 7 | 34 | - |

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

