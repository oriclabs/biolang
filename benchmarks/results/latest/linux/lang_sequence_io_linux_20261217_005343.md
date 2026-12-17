# Sequence I/O Benchmark Report

**Platform**: Linux 7.0.0-1020-azure x86_64, AMD EPYC 7763 64-Core Processor, 15 GB
**Date**: 2026-12-17 00:53:43

## Execution Time (seconds, best of 3)

| Task | BioLang | Python | R | BL vs Py | BL vs R |
|---|---|---|---|---|---|
| FASTA Statistics | 0.251 | 0.523 | 2.068 | 2.0x | 8.2x |
| FASTQ QC | 0.764 | 4.867 | 3.829 | 6.3x | 5.0x |
| E.coli Genome Stats | 0.047 | 0.263 | 1.797 | 5.5x | 38.2x |
| Human Chr22 Stats | 0.374 | 0.678 | 2.290 | 1.8x | 6.1x |
| GC Content (51 MB) | 0.591 | 1.375 | 2.274 | 2.3x | 3.8x |
| Reverse Complement | 0.360 | 0.384 | 2.131 | 1.0x | 5.9x |

## Output Comparison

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

