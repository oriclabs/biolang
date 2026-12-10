"""Variants with QUAL >= 30 per chromosome: BioLang reads and filters the
VCF, and its variants pass through Python unchanged between the calls."""
import json
import sys

import biolang as bl

variants = bl.read_vcf("data/variants.vcf")
passed = bl.filter_by(variants, "quality", ">=", 30)
per_chrom = {row["key"]: row["count"] for row in bl.count_by(passed, "chrom")}

json.dump({"total_variants": len(variants), "passed_qual30": len(passed),
           "per_chromosome": dict(sorted(per_chrom.items()))}, sys.stdout, indent=2)
print()
