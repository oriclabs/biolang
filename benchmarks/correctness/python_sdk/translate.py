"""Translation of the first three sequences, trimmed to whole codons:
BioPython reads them, BioLang transcribes and translates."""
import json
import sys

import biolang as bl
from Bio import SeqIO

results = {}
for i, record in enumerate(SeqIO.parse("data/sequences.fa", "fasta")):
    if i >= 3:
        break
    seq = str(record.seq)
    seq = seq[:(len(seq) // 3) * 3]
    results[record.id] = str(bl.translate(bl.transcribe(bl.DNA(seq))))

json.dump({"translations": results}, sys.stdout, indent=2)
print()
