"""GC content per sequence: BioPython reads the FASTA, BioLang computes."""
import json
import sys

import biolang as bl
from Bio import SeqIO

results = {}
for record in SeqIO.parse("data/sequences.fa", "fasta"):
    results[record.id] = round(bl.gc_content(bl.DNA(str(record.seq))), 6)

json.dump({"gc_per_sequence": results, "n_sequences": len(results)}, sys.stdout, indent=2)
print()
