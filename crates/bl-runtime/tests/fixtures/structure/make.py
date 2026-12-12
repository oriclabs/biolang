"""Writes the structures and expected values of structure_tests.rs.

    python make.py <folder with 1CRN, 3NIR, 1D3Z and 1IGT as .cif and .pdb>

The files are from https://files.rcsb.org/download (PDB data are in the public
domain, CC0). 1CRN.cif is whole and 1CRN.pdb its ATOM lines; of the others a few residues are kept, with every
line as it was: 3NIR has alternate locations, 1D3Z models, 1IGT insertion
codes. The expected values are from Biopython 1.87 (numpy 2.5.2), which holds
coordinates in single precision.
"""

import csv
import math
import sys
import warnings
from pathlib import Path

import numpy as np
from Bio.PDB import MMCIFParser, PPBuilder, PDBParser, ShrakeRupley, Superimposer

warnings.simplefilter("ignore")
source, here = Path(sys.argv[1]), Path(__file__).parent

KEEP = {
    "3NIR": lambda model, chain, number: number <= 13,
    "1D3Z": lambda model, chain, number: model <= 3 and number <= 10,
    "1IGT": lambda model, chain, number: chain in "AB" and 78 <= number <= 87,
}


def part(name, keep):
    lines, model = [], 1
    for line in (source / f"{name}.pdb").read_text().splitlines():
        kind = line[:6].strip()
        if kind == "MODEL":
            model = int(line[6:])
        if kind in ("MODEL", "ENDMDL"):
            if keep(model, "A", 1) or name != "1D3Z":
                lines.append(line)
        elif kind in ("ATOM", "HETATM") and keep(model, line[21], int(line[22:26])):
            lines.append(line)
    (here / f"{name}_part.pdb").write_text("\n".join(lines + ["END", ""]), newline="\n")
    text = (source / f"{name}.cif").read_text().splitlines()
    first = next(i for i, l in enumerate(text) if l.startswith("_atom_site.")) - 1
    out, columns = [text[0], "#"], []
    for line in text[first:]:
        if line.startswith("#"):
            break
        if line.startswith("_atom_site."):
            columns.append(line.strip()[len("_atom_site.") :])
        elif not line.startswith("loop_"):
            cell = dict(zip(columns, line.split()))
            at = int(cell["pdbx_PDB_model_num"]), cell["auth_asym_id"], int(cell["auth_seq_id"])
            if not keep(*at):
                continue
        out.append(line)
    (here / f"{name}_part.cif").write_text("\n".join(out + ["#", ""]), newline="\n")


def table(name, header, rows):
    with open(here / name, "w", newline="") as f:
        out = csv.writer(f, delimiter="\t", lineterminator="\n")
        out.writerow(header)
        out.writerows(rows)


def shown(x):
    return "" if x is None else f"{x:.4f}"


for name, keep in KEEP.items():
    part(name, keep)
(here / "1CRN.cif").write_text((source / "1CRN.cif").read_text(), newline="\n")
atoms = [l for l in (source / "1CRN.pdb").read_text().splitlines() if l[:4] in ("ATOM", "TER ")]
(here / "1CRN.pdb").write_text("\n".join(atoms + ["END", ""]), newline="\n")


def model_of(name, number=0):
    return list(MMCIFParser(QUIET=True).get_structure(name, here / f"{name}.cif"))[number]


angles = []
for name in ["1CRN", "1D3Z_part", "1IGT_part"]:
    model = model_of(name)
    phi_psi = {}
    for chain in PPBuilder(radius=1.8).build_peptides(model, aa_only=False):
        for residue, pair in zip(chain, chain.get_phi_psi_list()):
            phi_psi[residue.get_full_id()] = [a and math.degrees(a) for a in pair]
    model.atom_to_internal_coordinates()
    for chain in model:
        residues = [r for r in chain if r.get_full_id() in phi_psi]
        for i, residue in enumerate(residues):
            inner = residue.internal_coord
            after = residues[i + 1] if i + 1 < len(residues) else None
            # Biopython keeps omega with the residue after the bond.
            omega = None
            if after is not None and phi_psi[residue.get_full_id()][1] is not None:
                omega = after.internal_coord.get_angle("omg")
            chi = [inner.get_angle(f"chi{k}") for k in range(1, 6)]
            number = f"{residue.id[1]}{residue.id[2].strip()}"
            row = phi_psi[residue.get_full_id()] + [omega] + chi
            angles.append([name, chain.id, number, residue.resname] + [shown(x) for x in row])
table(
    "angles.tsv",
    ["structure", "chain", "residue", "resname", "phi", "psi", "omega"]
    + [f"chi{k}" for k in range(1, 6)],
    angles,
)

surface = []
for name, points in [("1CRN", 960), ("1D3Z_part", 200)]:
    model = model_of(name)
    for residue in list(model.get_residues()):
        for atom in list(residue):
            if atom.element == "H":
                residue.detach_child(atom.id)
    ShrakeRupley(probe_radius=1.4, n_points=points).compute(model, level="R")
    for residue in model.get_residues():
        surface.append([name, points, residue.id[1], residue.resname, f"{residue.sasa:.4f}"])
table("surface.tsv", ["structure", "points", "residue", "resname", "sasa"], surface)

rows = []
for a, b in [(0, 1), (0, 2), (1, 2)]:
    fixed, moving = [list(model_of("1D3Z_part", k).get_atoms()) for k in (b, a)]
    one = Superimposer()
    one.set_atoms(fixed, moving)
    # Biopython multiplies a row by its matrix, so this is the transpose.
    rotation = np.asarray(one.rotran[0], dtype=float).T
    numbers = [one.rms, *rotation.ravel(), *one.rotran[1]]
    rows.append([a + 1, b + 1] + [f"{x:.7f}" for x in numbers])
table(
    "superposed.tsv",
    ["mobile", "target", "rmsd"]
    + [f"r{i}{j}" for i in range(3) for j in range(3)]
    + ["tx", "ty", "tz"],
    rows,
)
