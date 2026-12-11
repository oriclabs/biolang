"""What Biopython reads in the files write_again.bl wrote, against what it
read in the first place (expected.json)."""

import json
from pathlib import Path

from Bio import AlignIO

FORMATS = {
    ".aln": "clustal",
    ".sto": "stockholm",
    ".phylip-relaxed.phy": "phylip-relaxed",
    ".phylip.phy": "phylip",
    ".phylip-sequential.phy": "phylip-sequential",
}
values = files = 0


def same(got, want, what):
    global values
    assert got == want, (what, got, want)
    values += 1


for entry in json.load(open("expected.json"))["files"]:
    for ending, form in FORMATS.items():
        path = Path("written") / (entry["file"] + ending)
        if not path.exists():
            continue
        files += 1
        got = list(AlignIO.parse(path, form))
        same(len(got), len(entry["alignments"]), path)
        for a, want in zip(got, entry["alignments"]):
            same(len(a), len(want["rows"]), path)
            for r, row in zip(a, want["rows"]):
                same(r.id, row["name"], path)
                same(str(r.seq), row["sequence"], path)
                if form == entry["format"] == "stockholm":
                    same(list(r.letter_annotations.values()), list(row["residues"].values()), path)
                    same(r.dbxrefs, row["DR"], path)
            if form == entry["format"] == "stockholm":
                columns = sorted(a.column_annotations.values())
                same(columns, sorted(want["columns"].values()), path)
            if form == entry["format"] == "clustal":
                marks = a.column_annotations.get("clustal_consensus")
                same(marks, want["conservation"], path)
print(f"{files} files, {values} values agree")
