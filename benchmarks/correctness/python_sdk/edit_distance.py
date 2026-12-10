"""Pairwise edit distance over five sequences: BioPython reads them,
BioLang computes."""
import json
import sys

import biolang as bl
from Bio import SeqIO

records = []
for i, rec in enumerate(SeqIO.parse("data/sequences.fa", "fasta")):
    if i >= 5:
        break
    records.append((rec.id, str(rec.seq)[:300]))

pairs = []
for i in range(len(records)):
    for j in range(i + 1, len(records)):
        pairs.append({"a": records[i][0], "b": records[j][0],
                      "distance": bl.edit_distance(records[i][1], records[j][1])})

json.dump({"pairs": pairs}, sys.stdout, indent=2)
print()
