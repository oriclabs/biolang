"""Global alignment scores (match 1, mismatch -1, gap -2): BioPython reads
the sequences, BioLang aligns."""
import json
import sys

import biolang as bl
from Bio import SeqIO

records = []
for i, rec in enumerate(SeqIO.parse("data/sequences.fa", "fasta")):
    if i >= 4:
        break
    records.append((rec.id, bl.DNA(str(rec.seq)[:120])))

results = []
for (id_a, a), (id_b, b) in zip(records, records[1:]):
    score = bl.align(a, b, "global", 1, -1, -2)["score"]
    results.append({"a": id_a, "b": id_b, "score": score})

json.dump({"alignments": results}, sys.stdout, indent=2)
print()
