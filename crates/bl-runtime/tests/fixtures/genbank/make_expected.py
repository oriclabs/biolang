"""Expected values for genbank_tests.rs, from Biopython 1.87.

Run from this folder: python make_expected.py  (writes expected.json)

Positions are turned into BioLang's: 1-based with the end included, as the
files have them. Biopython's are 0-based with the end excluded.
"""

import hashlib
import json
import sys
import warnings

import Bio
from Bio import SeqIO
from Bio.Seq import Seq
from Bio.SeqFeature import (
    AfterPosition,
    BeforePosition,
    ExactPosition,
    OneOfPosition,
    WithinPosition,
)

CODES = "ACGTRYSWKMBDHVN"

FILES = {
    "U49845.gb": "genbank",
    "J02482.gb": "genbank",
    "NM_000518.gb": "genbank",
    "NP_000509.gb": "genbank",
    "locations.gb": "genbank",
    "awkward.gb": "genbank",
    "embl_style.embl": "embl",
}

KINDS = [
    (BeforePosition, "before"),
    (AfterPosition, "after"),
    (WithinPosition, "within"),
    (OneOfPosition, "one_of"),
    (ExactPosition, "exact"),
]


def kind(position):
    return next(name for cls, name in KINDS if type(position) is cls)


def strand(value):
    return {1: "+", -1: "-", None: "."}[value]


def part(p):
    return {
        # An empty part (12^13) lies between its start and the next base.
        "start": int(p.start) + (0 if p.start == p.end else 1),
        "end": int(p.end),
        "empty": p.start == p.end,
        "strand": strand(p.strand),
        "start_type": kind(p.start),
        "end_type": kind(p.end),
        "ref": p.ref,
    }


def outcome(function):
    try:
        return str(function())
    except Exception as error:  # the test only needs to know it failed
        return {"error": type(error).__name__}


def feature(f, sequence):
    out = {"type": f.type, "qualifiers": f.qualifiers}
    if f.location is None:
        out["location"] = None
        return out
    location = f.location
    out["start"] = int(location.start) + (0 if location.start == location.end else 1)
    out["end"] = int(location.end)
    out["strand"] = strand(location.strand)
    out["operator"] = getattr(location, "operator", None)
    out["parts"] = [part(p) for p in location.parts]
    out["seq"] = outcome(lambda: f.extract(sequence))
    if f.type == "CDS":
        out["cds"] = outcome(lambda: f.translate(sequence, cds=True))
        out["plain"] = outcome(lambda: f.translate(sequence, cds=False))
    return out


def reference(r):
    return {
        "ranges": [[int(x.start) + 1, int(x.end)] for x in r.location],
        "authors": r.authors,
        "consortium": r.consrtm,
        "title": r.title,
        "journal": r.journal,
        "medline": r.medline_id,
        "pubmed": r.pubmed_id,
        "remark": r.comment,
    }


def record(r):
    annotations = dict(r.annotations)
    annotations["references"] = [reference(x) for x in annotations.get("references", [])]
    try:
        sequence = str(r.seq)
    except Exception:
        sequence = None
    return {
        "id": r.id,
        "name": r.name,
        "description": r.description,
        "length": len(r),
        "seq": sequence,
        "dbxrefs": r.dbxrefs,
        "annotations": annotations,
        "features": [feature(f, r.seq) for f in r.features],
    }


def shorten(value):
    """Long text as its length and MD5, so the file stays small."""
    if isinstance(value, dict):
        return {k: shorten(v) for k, v in value.items()}
    if isinstance(value, list):
        return [shorten(v) for v in value]
    if isinstance(value, str) and len(value) > 100:
        return f"md5:{len(value)}:{hashlib.md5(value.encode()).hexdigest()}"
    return value


def main():
    warnings.simplefilter("ignore")
    expected = {
        name: [shorten(record(r)) for r in SeqIO.parse(name, layout)]
        for name, layout in FILES.items()
    }
    # Every codon of the fifteen nucleotide codes, in three genetic codes.
    codons = "".join(a + b + c for a in CODES for b in CODES for c in CODES)
    ambiguous = {t: str(Seq(codons).translate(table=t)) for t in (1, 2, 11)}
    out = {
        "biopython": Bio.__version__,
        "files": expected,
        "ambiguous": shorten(ambiguous),
    }
    with open("expected.json", "w", newline="\n") as handle:
        json.dump(out, handle, separators=(",", ":"))
        handle.write("\n")


if __name__ == "__main__":
    sys.exit(main())
