# Data Wrangling Benchmark Report

**Platform**: Linux 7.0.0-1020-azure x86_64, AMD EPYC 7763 64-Core Processor, 15 GB
**Date**: 2026-12-17 00:53:43

## Execution Time (seconds, best of 3)

| Task | BioLang | Python | R | BL vs Py | BL vs R |
|---|---|---|---|---|---|
| CSV Join + Group-by | 0.029 | 0.058 | 0.531 | 2.0x | 18.3x |

## Output Comparison

### CSV Join + Group-by

**BioLang**:
```
Cohort Summary:
  treatment_C: n=1244, depth=42.9, qual=27.6, reads=6438309898.0
  treatment_B: n=1233, depth=42.8, qual=27.4, reads=6187278991.0
  treatment_A: n=1268, depth=42.4, qual=27.5, reads=6439472843.0
  control: n=1255, depth=42.0, qual=27.5, reads=6467124256.0

High-quality samples: 1618 / 5000
```

**Python**:
```
Cohort Summary:
  treatment_C: n=1244, depth=42.9, qual=27.6, reads=6438309898
  treatment_B: n=1233, depth=42.8, qual=27.4, reads=6187278991
  treatment_A: n=1268, depth=42.4, qual=27.5, reads=6439472843
  control: n=1255, depth=42.0, qual=27.5, reads=6467124256

High-quality samples: 1618 / 5000
```

**R**:
```
Cohort Summary:
  treatment_C: n=1244, depth=42.9, qual=27.6, reads=6438309898
  treatment_B: n=1233, depth=42.8, qual=27.4, reads=6187278991
  treatment_A: n=1268, depth=42.4, qual=27.5, reads=6439472843
  control: n=1255, depth=42.0, qual=27.5, reads=6467124256

High-quality samples: 1618 / 5000
```

