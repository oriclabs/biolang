# Annotation Pipeline Benchmark Report

**Platform**: Linux 7.0.0-1020-azure x86_64, AMD EPYC 7763 64-Core Processor, 15 GB
**Date**: 2026-12-17 00:53:43

## Execution Time (seconds, best of 3)

| Task | BioLang | Python | R | BL vs Py | BL vs R |
|---|---|---|---|---|---|
| Variant Annotation | 0.085 | 0.095 | - | 1.1x | - |
| ClinVar + Ensembl Annotation | 0.079 | 0.061 | - | .7x | - |

## Output Comparison

### Variant Annotation

**BioLang**:
```
Annotation Pipeline:
  Total variants: 50000
  After quality filter: 27585
  Chromosomes with variants: 24
  Annotated genes: 500
  Pathways:
    immune_response: 60 genes
    cell_cycle: 59 genes
    apoptosis: 57 genes
    translation: 54 genes
    transcription: 52 genes
```

**Python**:
```
Annotation Pipeline:
  Total variants: 50000
  After quality filter: 27585
  Chromosomes with variants: 24
  Annotated genes: 500
  Pathways:
    immune_response: 60 genes
    cell_cycle: 59 genes
    apoptosis: 57 genes
    translation: 54 genes
    transcription: 52 genes
```

### ClinVar + Ensembl Annotation

**BioLang**:
```
Annotation Pipeline (Real Data):
  ClinVar variants: 23705
  After filter: 23705
  Chromosomes with variants: 24
  Ensembl genes (chr22): 505
  Pathways:
    protein_folding: 45 genes
    cell_adhesion: 41 genes
    lipid_metabolism: 38 genes
    translation: 35 genes
    ion_transport: 35 genes
```

**Python**:
```
Annotation Pipeline (Real Data):
  ClinVar variants: 23705
  After filter: 23705
  Chromosomes with variants: 24
  Ensembl genes (chr22): 505
  Pathways:
    protein_folding: 45 genes
    cell_adhesion: 41 genes
    lipid_metabolism: 38 genes
    translation: 35 genes
    ion_transport: 35 genes
```

