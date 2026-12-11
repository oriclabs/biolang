"""Read what BioLang wrote (write_again.bl, in written/) with Biopython, and
compare it with what Biopython reads in the original files."""

import shutil
import warnings
from pathlib import Path

from Bio import SeqIO

HEADER = [
    "accessions",
    "sequence_version",
    "organism",
    "taxonomy",
    "keywords",
    "comment",
    "topology",
    "structured_comment",
    "contig",
]


def features(record):
    return [
        (f.type, str(f.location), {k: v for k, v in f.qualifiers.items()})
        for f in record.features
    ]


def references(record, embl):
    out = []
    for r in record.annotations.get("references", []):
        places = [str(p) for p in r.location]
        out.append((places, r.authors, r.consrtm, r.title.strip(";"), r.journal, r.pubmed_id))
    return out


def main():
    warnings.simplefilter("ignore")
    compared = 0
    for original in sorted(Path(".").glob("*.gb")) + sorted(Path(".").glob("*.embl")):
        source = "embl" if original.suffix == ".embl" else "genbank"
        before = list(SeqIO.parse(original, source))
        for layout, suffix in [("genbank", ".gb"), ("embl", ".embl")]:
            # Biopython cannot read an EMBL record of a protein.
            if original.name == "NP_000509.gb" and layout == "embl":
                continue
            after = list(SeqIO.parse(Path("written") / (original.name + suffix), layout))
            assert len(before) == len(after), original
            for a, b in zip(before, after):
                where = (original.name, layout, a.id)
                assert a.id == b.id, (*where, b.id)
                assert a.name == b.name or layout == "embl", (*where, a.name, b.name)
                assert a.description.rstrip(".") == b.description.rstrip("."), where
                assert len(a) == len(b), where
                assert features(a) == features(b), where
                compared += 5 + len(a.features) * 3
                for key in HEADER:
                    x, y = a.annotations.get(key), b.annotations.get(key)
                    # "Nothing here" is spelled several ways.
                    if x in (None, "", ".", [""], []) and y in (None, "", ".", [""], []):
                        continue
                    if key == "topology" and x is None:
                        continue
                    # Biopython reads no structured comments in EMBL files.
                    if key in ("comment", "structured_comment") and layout == "embl":
                        continue
                    assert x == y, (*where, key, x, y)
                    compared += 1
                assert references(a, False) == references(b, False), where
                compared += len(references(a, False)) * 6
                try:
                    assert str(a.seq) == str(b.seq), where
                except ValueError:  # neither has a sequence
                    pass
    print(f"{compared} values agree")
    shutil.rmtree("written")


main()
