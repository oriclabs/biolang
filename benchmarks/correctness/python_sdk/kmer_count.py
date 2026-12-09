"""Canonical 5-mers of the first sequence: BioPython reads it, BioLang's
kmer_count counts, and Python ranks the table it returns."""
import json
import sys

import biolang as bl
from Bio import SeqIO

record = next(SeqIO.parse("data/sequences.fa", "fasta"))
k = 5
counts = {row["kmer"]: row["count"] for row in bl.kmer_count(bl.DNA(str(record.seq)), k).to_dicts()}

top = sorted(counts.items(), key=lambda x: (-x[1], x[0]))[:20]
json.dump({"sequence_id": record.id, "k": k, "total_kmers": sum(counts.values()),
           "unique_canonical": len(counts), "top_20": dict(top)}, sys.stdout, indent=2)
print()
