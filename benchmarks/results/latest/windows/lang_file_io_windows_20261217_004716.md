# File I/O Benchmark Report

**Category**: language / file_io
**Platform**: Microsoft Windows 10.0.26100 , AMD EPYC 7763 64-Core Processor, 16 GB
**Date**: 2026-12-17 00:47:12

## Execution Time (seconds, best of 3)

| Task | BioLang | Python | R | BL vs Py | BL vs R |
|---|---|---|---|---|---|
| FASTA Small (30 KB) | 0.09 | 0.241 | 1.859 | 2.7x | 20.7x |
| FASTA Medium (4.6 MB) | 0.131 | 0.26 | 1.866 | 2x | 14.2x |
| FASTA Large (51 MB) | 0.485 | 0.471 | 2.22 | 1x | 4.6x |
| FASTQ (26 MB) | 0.619 | 1.626 | 4.013 | 2.6x | 6.5x |
| VCF (2.3 MB) | 0.123 | 0.037 | 0.216 | 0.3x | 1.8x |
| CSV (0.1 MB) | 0.091 | 0.042 | 0.182 | 0.5x | 2x |
| FASTA gzipped (1.3 MB) | 0.14 | 0.28 | 1.9 | 2x | 13.6x |
| FASTA Large gzipped (10 MB) | 0.554 | 0.67 | 2.457 | 1.2x | 4.4x |
| Write Filtered FASTA | 0.457 | 0.673 | 2.158 | 1.5x | 4.7x |
| GFF3 (1.7 MB) | 0.109 | 0.043 | 0.328 | 0.4x | 3x |
| GFF3 Ensembl chr22 | 0.175 | 0.092 | - | 0.5x | - |

## Lines of Code

| Task | BioLang | Python | R |
|---|---|---|---|
| FASTA Small (30 KB) | 3 | 5 | 4 |
| FASTA Medium (4.6 MB) | 3 | 5 | 4 |
| FASTA Large (51 MB) | 3 | 5 | 4 |
| FASTQ (26 MB) | 3 | 5 | 5 |
| VCF (2.3 MB) | 2 | 6 | 3 |
| CSV (0.1 MB) | 3 | 6 | 3 |
| FASTA gzipped (1.3 MB) | 3 | 7 | 4 |
| FASTA Large gzipped (10 MB) | 3 | 7 | 4 |
| Write Filtered FASTA | 6 | 7 | 7 |
| GFF3 (1.7 MB) | 6 | 17 | 7 |
| GFF3 Ensembl chr22 | 6 | 18 | - |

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

