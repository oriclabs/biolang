"""Features per type: BioLang reads the GFF, pandas counts."""
import json
import sys

import biolang as bl

features = bl.read_gff("data/annotations.gff3").to_pandas()
by_type = {str(k): int(v) for k, v in features["type"].value_counts().items()}

json.dump({"total_features": len(features), "by_type": dict(sorted(by_type.items()))},
          sys.stdout, indent=2)
print()
