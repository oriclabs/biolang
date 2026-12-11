"""Alignment files, and what Biopython 1.87 reads in them, for
alignment_files_tests.rs.

Run from this folder: python make_expected.py
It writes the files Biopython can write, the two layouts below it only reads,
and expected.json."""

import json
import random

import Bio
from Bio import AlignIO
from Bio.Align import MultipleSeqAlignment
from Bio.Seq import Seq
from Bio.SeqRecord import SeqRecord

random.seed(1987)


def save(name, text):
    with open(name, "w", newline="\n") as handle:
        handle.write(text)


def made(names, length, letters):
    """Related sequences, with gaps."""
    first = [random.choice(letters) for _ in range(length)]
    out = []
    for name in names:
        changed = [random.choice(letters) if random.random() < 0.2 else c for c in first]
        start = random.randrange(length)
        for i in range(start, min(length, start + random.randrange(8))):
            changed[i] = "-"
        out.append(SeqRecord(Seq("".join(changed)), id=name))
    return MultipleSeqAlignment(out)


def clustal(alignment, counts):
    """The layout of CLUSTAL 2.1 and Clustal Omega: 60 columns, a line of
    marks, and the count of letters so far when it is asked for."""
    out = "CLUSTAL 2.1 multiple sequence alignment\n\n\n"
    width = max(len(r.id) for r in alignment) + 6
    length = alignment.get_alignment_length()
    for start in range(0, length, 60):
        for r in alignment:
            piece = str(r.seq[start : start + 60])
            count = len(str(r.seq[: start + 60]).replace("-", ""))
            out += r.id.ljust(width) + piece + (f"\t{count}" if counts else "") + "\n"
        marks = ""
        for i in range(start, min(length, start + 60)):
            column = set(alignment[:, i])
            alike = column <= set("ILVM") or column <= set("DE") or column <= set("KR")
            marks += "*" if len(column) == 1 else ":" if alike else " "
        out += " " * width + marks + "\n\n"
    return out


STOCKHOLM = """\
# STOCKHOLM 1.0
#=GF ID   TwoBlocks
#=GF DE   Sequences in two blocks, as HMMER and Infernal wrap them
#=GF CC   first line
#=GF CC   second line
#=GS one/3-13 AC P00001.1
#=GS one/3-13 DR PDB; 1abc A; 3-9;
#=GS one/3-13 DR PDB; 2abc A; 3-9;
#=GS two OS Homo sapiens

# a comment
one/3-13          ACDe.fGH
#=GR one/3-13 SS  HHHH.CCC
two               AC-EkfG-
#=GC SS_cons      HHHH.CCC
#=GC RF           xxxx.xxx

one/3-13          KLMN
#=GR one/3-13 SS  EEEE
two               K--N
#=GC SS_cons      EEEE
#=GC RF           xxxx
//
"""

NAMES = {
    "secondary_structure": "SS",
    "surface_accessibility": "SA",
    "posterior_probability": "PP",
    "reference_annotation": "RF",
}
COLUMN_NAMES = NAMES | {"secondary_structure": "SS_cons"}


def read(name, form):
    out = []
    for alignment in AlignIO.parse(name, form):
        columns = dict(alignment.column_annotations)
        columns = {COLUMN_NAMES.get(k, k.removeprefix("GC:")): v for k, v in columns.items()}
        conservation = columns.pop("clustal_consensus", None)
        rows = []
        for r in alignment:
            row = {
                "name": r.id,
                "sequence": str(r.seq),
                "residues": {NAMES.get(k, k): v for k, v in r.letter_annotations.items()},
            }
            if form == "stockholm":
                # Biopython gives the name where there is no accession.
                accession = r.annotations.get("accession")
                row["AC"] = None if accession == r.id.split("/")[0] else accession
                row["OS"] = r.annotations.get("organism")
                row["DR"] = r.dbxrefs
            rows.append(row)
        out.append({"rows": rows, "columns": columns, "conservation": conservation})
    return {"file": name, "format": form, "alignments": out}


def main():
    protein = made(["sp|P1|ONE", "two", "Three_of_them", "4"], 143, "ACDEFGHIKLMNPQRSTVWY")
    short = made(["Homo sapie", "Pan trogl", "Mus", "ABCDEFGHIJ"], 130, "ACGT")
    plain = made(["human", "chimp", "mouse"], 125, "ACGTacgtN")
    save("clustal21.aln", clustal(protein, False))
    save("counts.aln", clustal(plain, True))
    save("two_blocks.sto", STOCKHOLM)
    AlignIO.write([protein, plain], "biopython.aln", "clustal")
    AlignIO.write([protein, plain], "biopython.sto", "stockholm")
    AlignIO.write(short, "strict.phy", "phylip")
    AlignIO.write(protein, "relaxed.phy", "phylip-relaxed")
    AlignIO.write(short, "sequential.phy", "phylip-sequential")
    AlignIO.write([plain, made("abcde", 61, "ACGT")], "several.phy", "phylip")
    # A sequence over several lines, in groups of ten.
    text = f"  {len(plain)} {plain.get_alignment_length()}\n"
    for r in plain:
        text += r.id.ljust(10)
        for i in range(0, len(r.seq), 10):
            text += str(r.seq[i : i + 10]) + ("\n" if i % 60 == 50 else " ")
        text += "\n"
    save("grouped.phy", text)

    files = [
        read("clustal21.aln", "clustal"),
        read("counts.aln", "clustal"),
        read("biopython.aln", "clustal"),
        read("two_blocks.sto", "stockholm"),
        read("biopython.sto", "stockholm"),
        read("RF00500.sto", "stockholm"),
        read("PF03487.sto", "stockholm"),
        read("strict.phy", "phylip"),
        read("relaxed.phy", "phylip-relaxed"),
        read("sequential.phy", "phylip-sequential"),
        read("several.phy", "phylip"),
        read("grouped.phy", "phylip-sequential"),
    ]
    out = {"biopython": Bio.__version__, "files": files}
    with open("expected.json", "w", newline="\n") as handle:
        json.dump(out, handle, indent=1)
        handle.write("\n")


main()
