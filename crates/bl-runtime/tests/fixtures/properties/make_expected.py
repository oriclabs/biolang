"""Expected values for seq_properties_tests.rs, from Biopython 1.87.

Run from this folder: python make_expected.py  (writes expected.json)

Each melting temperature has the options BioLang is given beside it."""

import json
import random

import Bio
from Bio.Seq import Seq
from Bio.SeqUtils import MeltingTemp as mt
from Bio.SeqUtils import ProtParamData
from Bio.SeqUtils.ProtParam import ProteinAnalysis

TABLES = {
    "breslauer_1986": mt.DNA_NN1,
    "sugimoto_1996": mt.DNA_NN2,
    "allawi_1997": mt.DNA_NN3,
    "santalucia_2004": mt.DNA_NN4,
    "freier_1986": mt.RNA_NN1,
    "xia_1998": mt.RNA_NN2,
    "chen_2012": mt.RNA_NN3,
    "sugimoto_1995": mt.R_DNA_NN1,
}
CORRECTIONS = [
    "none",
    "schildkraut_1965",
    "wetmur_1991",
    "santalucia_1996",
    "santalucia_1998_tm",
    "santalucia_1998",
    "owczarzy_2004",
    "owczarzy_2008",
]
# The enthalpy printed in the patent for this terminal mismatch does not fit
# the free energy beside it (melting_tables.rs); BioLang has the one that does.
TERMINAL = dict(mt.DNA_TMM1) | {"GG/CG": (-6.9, -19.2)}

random.seed(20260112)


def bases(n, letters="ACGT"):
    return "".join(random.choice(letters) for _ in range(n))


def complement(sequence):
    return str(Seq(sequence).complement())


def starting_at(table, sequence, ends):
    """The table with the starting values of the pairs that close the helix.
    Biopython takes them from the first and last base of the sequence even
    where those are not paired."""

    def start(base):
        return table["init_A/T" if base in "AT" else "init_G/C"]

    enthalpy, entropy = table["init"]
    for true, taken in zip(ends, sequence[0] + sequence[-1]):
        enthalpy += start(true)[0] - start(taken)[0]
        entropy += start(true)[1] - start(taken)[1]
    return table | {"init": (enthalpy, entropy)}


def nn(sequence, ends=None, **options):
    """One melting temperature, with BioLang's names for the options. `ends`
    are the first and last paired bases of the sequence, when those are not
    the first and last."""
    given = dict(options)
    table = given.pop("table", "allawi_1997")
    ends = ends or sequence[0] + sequence[-1]
    rna = table in ("freier_1986", "xia_1998", "chen_2012")
    value = mt.Tm_NN(
        sequence,
        nn_table=starting_at(TABLES[table], sequence, ends),
        tmm_table=TERMINAL,
        # Biopython uses the DNA values for RNA unless told, even for the
        # G·U pairs the table of Chen et al. has.
        imm_table={"none": (0, 0)} if rna else mt.DNA_IMM1,
        de_table=mt.RNA_DE1 if rna else mt.DNA_DE1,
        saltcorr=CORRECTIONS.index(given.pop("salt_correction", "santalucia_1998")),
        c_seq=given.pop("complement", None),
        shift=given.pop("shift", 0),
        dnac1=given.pop("conc", 25),
        dnac2=given.pop("template_conc", 25),
        selfcomp=given.pop("self_complementary", False),
        Na=given.pop("na", 50),
        K=given.pop("k", 0),
        Tris=given.pop("tris", 0),
        Mg=given.pop("mg", 0),
        dNTPs=given.pop("dntps", 0),
    )
    assert not given, given
    rna = rna or table == "sugimoto_1995"
    return {"seq": sequence, "rna": rna, "options": options, "tm": value}


def melting():
    out = []
    for length in (2, 8, 14, 20, 35):
        for table in TABLES:
            out.append(nn(bases(length), table=table))
    out.append(nn("ATATATATATATTTAA", table="breslauer_1986"))
    solutions = [
        {},
        {"na": 1000},
        {"na": 0, "k": 50, "tris": 10, "mg": 1.5, "dntps": 0.6},
        {"na": 50, "mg": 3},
        {"na": 0, "mg": 5, "dntps": 1},
        {"na": 20, "tris": 20, "mg": 0.1},
        {"na": 120, "mg": 2, "dntps": 2.5},
    ]
    for correction in CORRECTIONS:
        for solution in solutions:
            out.append(nn(bases(21), salt_correction=correction, **solution))
    out.append(nn(bases(20), conc=250, template_conc=0))
    out.append(nn(bases(20), conc=500, template_conc=25))
    for table in TABLES:
        if table != "sugimoto_1995":
            out.append(nn("GCGAATTCGC", self_complementary=True, conc=100, table=table))

    # Every mismatch inside, with every neighbour on both sides.
    for left in "ACGT":
        for right in "ACGT":
            for x in "ACGTI":
                for y in "ACGTI":
                    top = "GACC" + left + x + right + "GTCA"
                    bottom = "CTGG" + complement(left) + y + complement(right) + "CAGT"
                    try:
                        out.append(nn(top, complement=bottom))
                    except ValueError:
                        out.append({"seq": top, "options": {"complement": bottom}, "tm": None})
    # Every mismatch and every unpaired base at each end.
    for table in ("allawi_1997", "xia_1998"):
        for near in "ACGT":
            middle = "GACCTGTA"
            for x in "ACGT":
                cases = [
                    (near + middle, x + complement(near + middle), 1),
                    (middle + near, complement(middle + near) + x, 0),
                    (x + near + middle, complement(near + middle), -1),
                    (middle + near + x, complement(middle + near), 0),
                ]
                for i, (top, bottom, shift) in enumerate(cases):
                    ends = near + "A" if i % 2 == 0 else "G" + near
                    options = {"complement": bottom, "shift": shift, "table": table}
                    out.append(nn(top, ends, **options))
                if table == "xia_1998":
                    continue
                for y in "ACGT":
                    if y == complement(x):
                        continue
                    top, bottom = near + middle, complement(near + middle)
                    out.append(nn(x + top, near + "A", complement=y + bottom))
                    top, bottom = middle + near, complement(middle + near)
                    out.append(nn(top + x, "G" + near, complement=bottom + y))
    # Several unpaired bases, at both ends.
    out.append(nn("GACCTGTAAC", complement="TTTCTGGACATTGCCC", shift=3))
    out.append(nn("TTTGACCTGTAACGG", "GC", complement="CTGGACATTG", shift=-3))
    out.append(nn("TTGACCTGTAAC", "GC", complement="CTGGACATTGAA", shift=-2))
    # G·U pairs in RNA.
    out.append(nn("GAGGUACGUC", complement="CTCTGTGCAG", table="chen_2012"))
    return out


def formulas():
    out = []
    for length in (14, 25, 60):
        for formula in range(1, 9):
            for salt in [{}, {"na": 0, "k": 50, "tris": 10, "mg": 1.5, "dntps": 0.6}]:
                names = {"na": "Na", "k": "K", "tris": "Tris", "mg": "Mg", "dntps": "dNTPs"}
                sequence = bases(length)
                value = mt.Tm_GC(
                    sequence, valueset=formula, **{names[k]: v for k, v in salt.items()}
                )
                options = {"method": "gc", "formula": formula, **salt}
                out.append({"seq": sequence, "options": options, "tm": value})
        sequence = bases(length)
        options = {"method": "wallace"}
        out.append({"seq": sequence, "options": options, "tm": mt.Tm_Wallace(sequence)})
    # A mismatch, which Biopython marks with X and leaves out of the GC
    # content; here the base is an A, which is not in it either.
    options = {"method": "gc", "complement": "GACGACTACCGTGCTCCAATACC"}
    out.append(
        {
            "seq": "CTGCTGATAGCACGAGGTTATGG",
            "options": options,
            "tm": mt.Tm_GC("CTGCTGATXGCACGAGGTTATGG"),
        }
    )
    return out


def protein(sequence):
    p = ProteinAnalysis(sequence)
    reduced, cystines = p.molar_extinction_coefficient()
    helix, turn, sheet = p.secondary_structure_fraction()
    # protein_scale() gives the published average; flexibility() gives the
    # middle weight to the residue after the middle, and leaves the last
    # window out.
    flexibility = []
    if len(sequence) >= 9:
        flexibility = p.protein_scale(ProtParamData.Flex, 9, 0.25)
    return {
        "seq": sequence,
        "length": p.length,
        "molecular_weight": p.molecular_weight(),
        "isoelectric_point": p.isoelectric_point(),
        "charge": p.charge_at_pH(7.0),
        "charge_at_4.5": p.charge_at_pH(4.5),
        "gravy": p.gravy(),
        "aromaticity": p.aromaticity(),
        "instability_index": p.instability_index(),
        "extinction_reduced": reduced,
        "extinction_cystines": cystines,
        "helix": helix,
        "turn": turn,
        "sheet": sheet,
        "flexibility": flexibility,
    }


def proteins():
    amino_acids = "ACDEFGHIKLMNPQRSTVWY"
    out = [
        # Human haemoglobin beta (P68871) and hen lysozyme (P00698).
        "MVHLTPEEKSAVTALWGKVNVDEVGGEALGRLLVVYPWTQRFFESFGDLSTPDAVMGNPKVKAHGKKVLGAFSDGLAHLDN"
        "LKGTFATLSELHCDKLHVDPENFRLLGNVLVCVLAHHFGKEFTPPVQAAYQKVVAGVANALAHKYH",
        "MRSLLILVLCFLPLAALGKVFGRCELAAAMKRHGLDNYRGYSLGNWVCAAKFESNFNTQATNRNTDGSTDYGILQINSRWW"
        "CNDGRTPGSRNLCNIPCSALLSSDITASVNCAKKIVSDGNGMNAWVAWRNRCKGTDVQAWIRGCRL",
        "G",
        "MK",
        "DDDDDDDD",
        "RRRRRRRR",
        "CCCYYYWW",
        # Every pair of amino acids next to each other.
        "".join(a + b for a in amino_acids for b in amino_acids),
    ]
    out += [a + bases(12, amino_acids) + b for a, b in zip("AMSPTVEGK", "DEDEKRGHC")]
    return [protein(s) for s in out]


def main():
    out = {
        "biopython": Bio.__version__,
        "melting": melting() + formulas(),
        "proteins": proteins(),
    }
    with open("expected.json", "w", newline="\n") as handle:
        json.dump(out, handle, separators=(",", ":"))
        handle.write("\n")


main()
