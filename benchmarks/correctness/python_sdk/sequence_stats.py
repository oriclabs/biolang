"""Length and GC summary: BioPython reads the FASTA, BioLang gives GC
content, N50 and the mean."""
import json
import sys

import biolang as bl
from Bio import SeqIO

lengths = []
gc_values = []
for record in SeqIO.parse("data/sequences.fa", "fasta"):
    seq = bl.DNA(str(record.seq))
    lengths.append(len(record.seq))
    gc_values.append(bl.gc_content(seq))

json.dump({
    "n_sequences": len(lengths),
    "total_length": sum(lengths),
    "n50": bl.n50(lengths),
    "min_length": min(lengths),
    "max_length": max(lengths),
    "mean_gc": round(bl.mean(gc_values), 6),
}, sys.stdout, indent=2)
print()
