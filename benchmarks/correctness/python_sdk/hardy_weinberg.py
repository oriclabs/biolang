"""Hardy-Weinberg expected genotype counts: Python holds the cohorts,
BioLang's hardy_weinberg computes."""
import json
import sys

import biolang as bl

cohorts = [
    {"name": "cohort_1", "aa": 1469, "ab": 138, "bb": 5},
    {"name": "cohort_2", "aa": 900,  "ab": 850, "bb": 250},
    {"name": "cohort_3", "aa": 320,  "ab": 480, "bb": 200},
]

results = []
for c in cohorts:
    hw = bl.hardy_weinberg(c["aa"], c["ab"], c["bb"])
    results.append({
        "name": c["name"], "n": c["aa"] + c["ab"] + c["bb"],
        "p": round(hw["p"], 9), "q": round(hw["q"], 9),
        "exp_aa": round(hw["exp_aa"], 6),
        "exp_ab": round(hw["exp_ab"], 6),
        "exp_bb": round(hw["exp_bb"], 6),
    })

json.dump({"cohorts": results}, sys.stdout, indent=2)
print()
