"""Synthetic single-cell count matrix for scrna_clustering.bl.

Writes data/counts_10x.csv: one row per cell, a cell_id column and one
column per gene. The cells are invented. Three populations are planted,
each with its own block of marker genes expressed about ten-fold higher:

    T cells     CD3D CD3E CD3G CD2 IL7R CD8A CD8B GZMK CCR7 LCK TRAC CD247 ...
    B cells     MS4A1 CD79A CD79B CD19 BANK1 PAX5 CD22 IGHM TCL1A FCRL5 ...
    monocytes   CD14 LYZ S100A8 S100A9 FCN1 CST3 CSF1R VCAN TYROBP LST1 ...

(fifteen per population; see MARKERS below)

The other genes are background (13 mitochondrial MT- genes, a few
housekeeping genes, and filler genes named G0001...). A handful of cells
are made low quality (shallow libraries, or a high mitochondrial share) so
the QC step has something to remove. Counts are gamma-Poisson draws, so
they are overdispersed like real UMI counts. Run from any folder; the
output goes next to this script.
"""
import math
import os
import random

random.seed(7)

MARKERS = {
    "T": ["CD3D", "CD3E", "CD3G", "CD2", "IL7R", "CD8A", "CD8B", "GZMK", "CCR7", "LCK",
          "TRAC", "CD247", "CD27", "LEF1", "TCF7"],
    "B": ["MS4A1", "CD79A", "CD79B", "CD19", "BANK1", "PAX5", "CD22", "IGHM", "TCL1A", "FCRL5",
          "BLK", "VPREB3", "CD72", "SPIB", "FCRLA"],
    "Mono": ["CD14", "LYZ", "S100A8", "S100A9", "FCN1", "CST3", "CSF1R", "VCAN", "TYROBP", "LST1",
             "FCER1G", "AIF1", "LGALS2", "MS4A7", "CD68"],
}
MITO = ["MT-ND1", "MT-ND2", "MT-CO1", "MT-CO2", "MT-ATP8", "MT-ATP6", "MT-CO3",
        "MT-ND3", "MT-ND4L", "MT-ND4", "MT-ND5", "MT-ND6", "MT-CYB"]
HOUSEKEEPING = ["ACTB", "GAPDH", "B2M", "MALAT1", "TMSB4X", "EEF1A1", "RPL13", "RPS27"]
N_FILLER = 320
CELLS_PER_POP = {"T": 50, "B": 35, "Mono": 40}
N_LOW_DEPTH = 4   # extra cells with shallow libraries (fail n_genes >= 200)
N_HIGH_MITO = 4   # extra cells dominated by mitochondrial reads

filler = [f"G{i + 1:04d}" for i in range(N_FILLER)]
marker_genes = [g for pop in MARKERS for g in MARKERS[pop]]
genes = marker_genes + HOUSEKEEPING + MITO + filler

# per-gene baseline mean (counts per cell at typical depth)
base = {}
for g in filler:
    base[g] = math.exp(random.gauss(0.6, 0.6))
for g in marker_genes:
    base[g] = math.exp(random.gauss(0.9, 0.3))
for g in HOUSEKEEPING:
    base[g] = math.exp(random.gauss(3.0, 0.4))
for g in MITO:
    base[g] = math.exp(random.gauss(1.0, 0.3))


def poisson(lam):
    if lam > 30:
        return max(0, int(round(random.gauss(lam, math.sqrt(lam)))))
    limit, k, p = math.exp(-lam), 0, 1.0
    while True:
        p *= random.random()
        if p <= limit:
            return k
        k += 1


def gamma_poisson(mean, shape=2.0):
    return poisson(random.gammavariate(shape, mean / shape))


def make_cell(pop, depth, mito_boost=1.0):
    counts = []
    for g in genes:
        mean = base[g] * depth
        if pop is not None and g in MARKERS[pop]:
            mean *= 10.0
        if g in MITO:
            mean *= mito_boost
        counts.append(gamma_poisson(mean))
    return counts


cells = []
for pop, n in CELLS_PER_POP.items():
    for i in range(n):
        depth = math.exp(random.gauss(0.0, 0.25))
        cells.append((f"{pop}_{i + 1:03d}", make_cell(pop, depth)))
for i in range(N_LOW_DEPTH):
    pop = random.choice(list(MARKERS))
    cells.append((f"lowq_{i + 1:02d}", make_cell(pop, 0.08)))
for i in range(N_HIGH_MITO):
    pop = random.choice(list(MARKERS))
    cells.append((f"mito_{i + 1:02d}", make_cell(pop, 1.0, mito_boost=25.0)))
random.shuffle(cells)

out_dir = os.path.join(os.path.dirname(os.path.abspath(__file__)), "data")
os.makedirs(out_dir, exist_ok=True)
path = os.path.join(out_dir, "counts_10x.csv")
with open(path, "w", newline="\n") as f:
    f.write("cell_id," + ",".join(genes) + "\n")
    for cell_id, counts in cells:
        f.write(cell_id + "," + ",".join(str(c) for c in counts) + "\n")

print(f"{len(cells)} cells x {len(genes)} genes -> {path}")
