# Variant Pipeline Benchmark Report

**Category**: pipelines / variant_pipeline
**Platform**: Microsoft Windows 10.0.26100 , AMD EPYC 7763 64-Core Processor, 16 GB
**Date**: 2026-12-17 00:47:12

## Execution Time (seconds, best of 3)

| Task | BioLang | Python | R | BL vs Py | BL vs R |
|---|---|---|---|---|---|
| Variant Analysis Pipeline | 0.174 | 0.199 | - | 1.1x | - |
| ClinVar Variant Pipeline | 0.184 | 0.201 | - | 1.1x | - |

## Lines of Code

| Task | BioLang | Python | R |
|---|---|---|---|
| Variant Analysis Pipeline | 8 | 29 | - |
| ClinVar Variant Pipeline | 16 | 31 | - |

## Output Comparison

### Variant Analysis Pipeline

**BioLang**:
```
Variant Pipeline Results:
  Chromosomes analyzed: 24
  chr11: 1117 variants (891 SNPs, 226 indels)
  chr7: 1115 variants (872 SNPs, 243 indels)
  chr15: 1090 variants (878 SNPs, 212 indels)
  chr1: 1088 variants (888 SNPs, 200 indels)
  chr13: 1081 variants (854 SNPs, 227 indels)
```

**Python**:
```
Variant Pipeline Results:
  Chromosomes analyzed: 24
  chr11: 1117 variants (891 SNPs, 226 indels, mean QUAL 45.6)
  chr7: 1115 variants (872 SNPs, 243 indels, mean QUAL 44.9)
  chr15: 1090 variants (878 SNPs, 212 indels, mean QUAL 45.0)
  chr1: 1088 variants (888 SNPs, 200 indels, mean QUAL 44.6)
  chr13: 1081 variants (854 SNPs, 227 indels, mean QUAL 45.1)
```

### ClinVar Variant Pipeline

**BioLang**:
```
Variant Pipeline (ClinVar Real Data):
  Chromosomes analyzed: 24
  1: 1000 variants (922 SNPs, 78 indels)
  10: 1000 variants (884 SNPs, 116 indels)
  11: 1000 variants (976 SNPs, 24 indels)
  12: 1000 variants (961 SNPs, 39 indels)
  13: 1000 variants (895 SNPs, 105 indels)
```

**Python**:
```
Variant Pipeline (ClinVar Real Data):
  Chromosomes analyzed: 24
  1: 1000 variants (923 SNPs, 77 indels)
  2: 1000 variants (948 SNPs, 52 indels)
  3: 1000 variants (986 SNPs, 14 indels)
  4: 1000 variants (950 SNPs, 50 indels)
  5: 1000 variants (944 SNPs, 56 indels)
```

