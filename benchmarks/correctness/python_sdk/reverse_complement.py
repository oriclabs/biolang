"""Reverse complements: BioPython reads the FASTA, BioLang computes."""
import json
import sys

import biolang as bl
from Bio import SeqIO

results = {}
for record in SeqIO.parse("data/sequences.fa", "fasta"):
    results[record.id] = str(bl.reverse_complement(bl.DNA(str(record.seq))))

json.dump({"sequences": results}, sys.stdout, indent=2)
print()
