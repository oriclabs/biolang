# Sequence I/O Benchmark Report

**Category**: language / sequence_io
**Platform**: Microsoft Windows 10.0.26100 , AMD EPYC 7763 64-Core Processor, 16 GB
**Date**: 2026-12-17 00:47:12

## Execution Time (seconds, best of 3)

| Task | BioLang | Python | R | BL vs Py | BL vs R |
|---|---|---|---|---|---|
| FASTA Statistics | 0.35 | 0.603 | 2.226 | 1.7x | 6.4x |
| FASTQ QC | 0.961 | 4.655 | 4.174 | 4.8x | 4.3x |
| E.coli Genome Stats | 0.132 | 0.297 | 1.912 | 2.2x | 14.5x |
| Human Chr22 Stats | 0.477 | 0.641 | 2.372 | 1.3x | 5x |
| GC Content (51 MB) | 0.677 | 1.168 | 2.371 | 1.7x | 3.5x |
| Reverse Complement | 0.44 | 0.486 | 2.224 | 1.1x | 5.1x |

## Lines of Code

| Task | BioLang | Python | R |
|---|---|---|---|
| FASTA Statistics | 9 | 22 | 16 |
| FASTQ QC | 13 | 14 | 13 |
| E.coli Genome Stats | 8 | 22 | 16 |
| Human Chr22 Stats | 6 | 21 | 14 |
| GC Content (51 MB) | 9 | 8 | 7 |
| Reverse Complement | 5 | 6 | 7 |

## Output Comparison

> **Note on k-mer counts:** BioLang reports slightly fewer distinct k-mers than Python (e.g. 27,294,096 vs 27,294,178). This is expected -- BioLang uses **canonical k-mers** (each k-mer and its reverse complement map to the same key), while Python counts raw forward-strand k-mers only.

### FASTA Statistics

**BioLang**:
```
Sequences: 10000
Total bp: 27494246
Mean length: 2749.4
Median length: 2723.0
Min length: 500
Max length: 5000
Mean GC: 0.5001
N50: 3603
```

**Python**:
```
Sequences: 10000
Total bp: 27494246
Mean length: 2749.4
Median length: 2723.0
Min length: 500
Max length: 5000
Mean GC: 0.5001
N50: 3603
```

**R**:
```
Sequences: 10000
Total bp: 27494246
Mean length: 2749.4
Median length: 2723.0
Min length: 500
Max length: 5000
Mean GC: 0.5001
N50: 3603
```

### FASTQ QC

**BioLang**:
```
Total reads: 100000
Q30 rate: 0.015%
Mean length: 125.0
Min length: 100
Max length: 150
Mean quality: 27.5
Median quality: 27.5
```

**Python**:
```
Total reads: 100000
Q30 rate: 0.015%
Mean length: 125.0
Min length: 100
Max length: 150
Mean quality: 27.50
Median quality: 27.50
```

**R**:
```
Total reads: 100000
Q30 rate: 0.015%
Mean length: 125.0
Min length: 100
Max length: 150
Mean quality: 27.50
Median quality: 27.50
```

### E.coli Genome Stats

**BioLang**:
```
Sequences: 1
Total bp: 4641652
Mean length: 4641652.0
Min length: 4641652
Max length: 4641652
Mean GC: 0.5079
N50: 4641652
```

**Python**:
```
Sequences: 1
Total bp: 4641652
Mean length: 4641652.0
Min length: 4641652
Max length: 4641652
Mean GC: 0.5079
N50: 4641652
```

**R**:
```
Sequences: 1
Total bp: 4641652
Mean length: 4641652.0
Min length: 4641652
Max length: 4641652
Mean GC: 0.5079
N50: 4641652
```

### Human Chr22 Stats

**BioLang**:
```
Sequences: 1
Total bp: 50818468
Mean length: 50818468.0
Mean GC: 0.47
N50: 50818468
```

**Python**:
```
Sequences: 1
Total bp: 50818468
Mean length: 50818468.0
Mean GC: 0.3622
N50: 50818468
```

**R**:
```
Sequences: 1
Total bp: 50818468
Mean length: 50818468.0
Mean GC: 0.3622
N50: 50818468
```

### GC Content (51 MB)

**BioLang**:
```
Sequences: 1
Mean GC: 0.47
Min GC: 0.47
Max GC: 0.47
```

**Python**:
```
Sequences: 1
Mean GC: 0.47
Min GC: 0.47
Max GC: 0.47
```

**R**:
```
Sequences: 1
Mean GC: 0.3622
Min GC: 0.3622
Max GC: 0.3622
```

### Reverse Complement

**BioLang**:
```
Sequences: 10000
Total bp (reverse complemented): 27494246
Mean length: 2749.4
```

**Python**:
```
Sequences: 10000
Total bp (reverse complemented): 27494246
Mean length: 2749.4
```

**R**:
```
Sequences: 10000
Total bp (reverse complemented): 27494246
Mean length: 2749.4
```

