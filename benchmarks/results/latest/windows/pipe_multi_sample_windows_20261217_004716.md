# Multi-Sample Pipeline Benchmark Report

**Category**: pipelines / multi_sample
**Platform**: Microsoft Windows 10.0.26100 , AMD EPYC 7763 64-Core Processor, 16 GB
**Date**: 2026-12-17 00:47:12

## Execution Time (seconds, best of 3)

| Task | BioLang | Python | R | BL vs Py | BL vs R |
|---|---|---|---|---|---|
| Multi-Sample Aggregation | 0.107 | 0.083 | - | 0.8x | - |

## Lines of Code

| Task | BioLang | Python | R |
|---|---|---|---|
| Multi-Sample Aggregation | 22 | 42 | - |

## Output Comparison

### Multi-Sample Aggregation

**BioLang**:
```
Multi-Sample Pipeline Results:
  Total samples: 5000
  Cohorts: 4

  control:
    Samples: 1255
    Mean depth: 42.0
    Mean quality: 27.5
    Total reads: 6467124256.0
  treatment_A:
    Samples: 1268
    Mean depth: 42.4
    Mean quality: 27.5
    Total reads: 6439472843.0
  treatment_B:
    Samples: 1233
    Mean depth: 42.8
    Mean quality: 27.4
    Total reads: 6187278991.0
  treatment_C:
    Samples: 1244
    Mean depth: 42.9
    Mean quality: 27.6
    Total reads: 6438309898.0

  Overall mean depth: 42.5
  Overall mean quality: 27.5
  Depth std dev: 21.77
```

**Python**:
```
Multi-Sample Pipeline Results:
  Total samples: 5000
  Cohorts: 4

  control:
    Samples: 1255
    Mean depth: 42.0
    Mean quality: 27.5
    Total reads: 6467124256
  treatment_A:
    Samples: 1268
    Mean depth: 42.4
    Mean quality: 27.5
    Total reads: 6439472843
  treatment_B:
    Samples: 1233
    Mean depth: 42.8
    Mean quality: 27.4
    Total reads: 6187278991
  treatment_C:
    Samples: 1244
    Mean depth: 42.9
    Mean quality: 27.6
    Total reads: 6438309898

  Overall mean depth: 42.5
  Overall mean quality: 27.5
  Depth std dev: 21.77
```

