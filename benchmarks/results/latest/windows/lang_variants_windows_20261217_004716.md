# Variant Analysis Benchmark Report

**Category**: language / variants
**Platform**: Microsoft Windows 10.0.26100 , AMD EPYC 7763 64-Core Processor, 16 GB
**Date**: 2026-12-17 00:47:12

## Execution Time (seconds, best of 3)

| Task | BioLang | Python | R | BL vs Py | BL vs R |
|---|---|---|---|---|---|
| VCF Filtering | 0.159 | 0.133 | 9.191 | 0.8x | 57.8x |
| ClinVar Variants | 0.265 | 0.156 | 1.175 | 0.6x | 4.4x |

## Lines of Code

| Task | BioLang | Python | R |
|---|---|---|---|
| VCF Filtering | 11 | 28 | 19 |
| ClinVar Variants | 20 | 28 | 36 |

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

