"""Integer peptide masses: BioLang's peptide_mass on Python strings."""
import json
import sys

import biolang as bl

peptides = ["SKADYEK", "MTEITAAMVKELRESTGAGMMDCK", "WYVGA", "PEPTIDEK"]
results = [{"peptide": p, "mass": bl.peptide_mass(bl.Protein(p))} for p in peptides]

json.dump({"peptides": results}, sys.stdout, indent=2)
print()
