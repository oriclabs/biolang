# File I/O Benchmark Report

**Platform**: Linux 7.0.0-1020-azure x86_64, AMD EPYC 7763 64-Core Processor, 15 GB
**Date**: 2026-12-17 00:53:43

## Execution Time (seconds, best of 3)

| Task | BioLang | Python | R | BL vs Py | BL vs R |
|---|---|---|---|---|---|
| FASTA Small (30 KB) | 0.008 | 0.215 | 1.810 | 26.8x | 226.2x |
| FASTA Medium (4.6 MB) | 0.049 | 0.235 | 1.810 | 4.7x | 36.9x |
| FASTA Large (51 MB) | 0.403 | 0.460 | 2.168 | 1.1x | 5.3x |
| FASTQ (26 MB) | 0.522 | 1.793 | 3.852 | 3.4x | 7.3x |
| VCF (2.3 MB) | 0.030 | 0.023 | 0.228 | .7x | 7.6x |
| CSV (0.1 MB) | 0.011 | 0.030 | 0.190 | 2.7x | 17.2x |
| FASTA gzipped (1.3 MB) | 0.057 | 0.258 | 1.845 | 4.5x | 32.3x |
| FASTA Large gzipped (10 MB) | 0.463 | 0.671 | 2.443 | 1.4x | 5.2x |
| Write Filtered FASTA | 0.378 | 0.484 | 2.099 | 1.2x | 5.5x |
| GFF3 (1.7 MB) | 0.039 | 0.028 | 0.331 | .7x | 8.4x |
| GFF3 Ensembl chr22 | 0.121 | 0.069 | - | .5x | - |

## Output Comparison

### FASTA Small (30 KB)

**BioLang**:
```
Records: 1
Total bp: 29903
```

**Python**:
```
Records: 1
Total bp: 29903
```

**R**:
```
Records: 1
Total bp: 29903
```

### FASTA Medium (4.6 MB)

**BioLang**:
```
Records: 1
Total bp: 4641652
```

**Python**:
```
Records: 1
Total bp: 4641652
```

**R**:
```
Records: 1
Total bp: 4641652
```

### FASTA Large (51 MB)

**BioLang**:
```
Records: 1
Total bp: 50818468
```

**Python**:
```
Records: 1
Total bp: 50818468
```

**R**:
```
Records: 1
Total bp: 50818468
```

### FASTQ (26 MB)

**BioLang**:
```
Records: 100000
Total bp: 12501923
```

**Python**:
```
Records: 100000
Total bp: 12501923
```

**R**:
```
Records: 100000
Total bp: 12501923
```

### VCF (2.3 MB)

**BioLang**:
```
Records: 50000
```

**Python**:
```
Records: 50000
```

**R**:
```
Records: 50000
```

### CSV (0.1 MB)

**BioLang**:
```
Rows: 5000
Columns: 4
```

**Python**:
```
Rows: 5000
Columns: 4
```

**R**:
```
Rows: 5000
Columns: 4
```

### FASTA gzipped (1.3 MB)

**BioLang**:
```
Records: 1
Total bp: 4641652
```

**Python**:
```
Records: 1
Total bp: 4641652
```

**R**:
```
Records: 1
Total bp: 4641652
```

### FASTA Large gzipped (10 MB)

**BioLang**:
```
Records: 1
Total bp: 50818468
```

**Python**:
```
Records: 1
Total bp: 50818468
```

**R**:
```
Records: 1
Total bp: 50818468
```

### Write Filtered FASTA

**BioLang**:
```
Input records: 10000
Filtered records: 6627
Written: 6627
```

**Python**:
```
Input records: 10000
Filtered records: 6627
Written: 6627
```

**R**:
```
Input records: 10000
Filtered records: 6627
Written: 6627
```

### GFF3 (1.7 MB)

**BioLang**:
```
Total features: 22646
Genes: 5000
Exons: 17646
```

**Python**:
```
Total features: 22646
Genes: 5000
Exons: 17646
```

**R**:
```
Total features: 22646
Genes: 5000
Exons: 17646
```

### GFF3 Ensembl chr22

**BioLang**:
```
Total features: 73048
Genes: 505
Exons: 34428
```

**Python**:
```
Total features: 73048
Genes: 505
Exons: 34428
```

