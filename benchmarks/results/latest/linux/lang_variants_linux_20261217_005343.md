# Variant Analysis Benchmark Report

**Platform**: Linux 7.0.0-1020-azure x86_64, AMD EPYC 7763 64-Core Processor, 15 GB
**Date**: 2026-12-17 00:53:43

## Execution Time (seconds, best of 3)

| Task | BioLang | Python | R | BL vs Py | BL vs R |
|---|---|---|---|---|---|
| VCF Filtering | 0.081 | 0.120 | 9.168 | 1.4x | 113.1x |
| ClinVar Variants | 0.159 | 0.136 | 1.150 | .8x | 7.2x |

## Output Comparison

### VCF Filtering

**BioLang**:
```
Total variants: 50000
After filtering: 1088
SNPs: 888
Indels: 200
Ti/Tv ratio: computed from filtered set
```

**Python**:
```
Total variants: 50000
After filtering: 1088
SNPs: 888
Indels: 200
Ti/Tv ratio: computed from filtered set
```

**R**:
```
Total variants: 50000
After filtering: 1088
SNPs: 888
Indels: 200
Ti/Tv ratio: computed from filtered set
```

### ClinVar Variants

**BioLang**:
```
Total variants: 20000
Pathogenic/Likely pathogenic: 645
Pathogenic on chr1: 645
Pathogenic SNPs: 324
Pathogenic Indels: 321
```

**Python**:
```
Total variants: 20000
Pathogenic/Likely pathogenic: 645
Pathogenic on chr1: 645
Pathogenic SNPs: 324
Pathogenic Indels: 321
```

**R**:
```
Total variants: 20000
Pathogenic/Likely pathogenic: 645
Pathogenic on chr1: 645
Pathogenic SNPs: 324
Pathogenic Indels: 321
```

