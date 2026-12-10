"""Count and mean age per cohort: BioLang reads the CSV, pandas groups it."""
import json
import sys

import biolang as bl

meta = bl.csv("data/metadata.csv").to_pandas()
meta["age"] = meta["age"].astype(float)
grouped = meta.groupby("cohort")["age"]

results = {}
for cohort, ages in sorted(grouped):
    results[cohort] = {"count": int(ages.count()), "mean_age": round(float(ages.mean()), 6)}

json.dump({"groups": results}, sys.stdout, indent=2)
print()
