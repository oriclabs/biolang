"""BED summary: BioLang reads the file and merges overlapping intervals,
pandas does the counting."""
import json
import sys

import biolang as bl

regions = bl.read_bed("data/regions.bed")
frame = regions.to_pandas()
per_chrom = {str(k): int(v) for k, v in frame["chrom"].value_counts().items()}

json.dump({
    "n_intervals": len(frame),
    "total_span": int((frame["end"] - frame["start"]).sum()),
    "per_chromosome": dict(sorted(per_chrom.items())),
    "merged_count": len(bl.merge_intervals(regions).to_dicts()),
}, sys.stdout, indent=2)
print()
