"""Shannon and Simpson diversity of GFF feature types: Python counts the
types, BioLang's alpha_diversity computes both indices."""
import json
import sys
from collections import Counter

import biolang as bl

counts = Counter()
with open("data/annotations.gff3") as f:
    for line in f:
        if line.startswith("#") or not line.strip():
            continue
        parts = line.rstrip("\n").split("\t")
        if len(parts) >= 3:
            counts[parts[2]] += 1

abundances = [counts[k] for k in sorted(counts)]
json.dump({"n_categories": len(abundances), "n_observations": sum(abundances),
           "shannon": round(bl.alpha_diversity(abundances, "shannon"), 9),
           "simpson": round(bl.alpha_diversity(abundances, "simpson"), 9)},
          sys.stdout, indent=2)
print()
