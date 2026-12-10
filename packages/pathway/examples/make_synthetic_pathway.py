"""Synthetic DE results and gene sets for pathway_enrichment.bl.

Writes two files into data/ next to this script:

  hallmarks.gmt   ten invented gene sets in GMT format. The set names and
                  memberships are made up for this example; they are NOT
                  MSigDB Hallmark or KEGG sets (those may not be
                  redistributed). Real gene symbols are used so the output
                  reads naturally.
  de_results.csv  gene, log2fc, pvalue, padj, significant for ~770 genes:
                  every gene in the sets (a few left out, so overlaps are
                  partial) plus neutral filler genes named GENE0001...

Planted signal: the interferon, mitotic and antigen-presentation sets go
up, the inflammatory set goes up a little, the mitochondrial-respiration
and lipid-synthesis sets go down, and the other sets are null. Run from any
folder; the output goes next to this script.
"""
import math
import os
import random

random.seed(31)

# name -> (mean log2FC of affected members, share of members affected, genes)
GENE_SETS = {
    "SYNTH_INTERFERON_SIGNALING": (1.6, 0.85, """
        ISG15 IFI6 IFI27 IFIT1 IFIT2 IFIT3 MX1 MX2 OAS1 OAS2 OAS3 OASL RSAD2
        STAT1 IRF7 IRF9 BST2 XAF1 HERC5 USP18 DDX58 IFIH1 GBP1 CXCL10"""),
    "SYNTH_MITOTIC_PROGRESSION": (1.3, 0.8, """
        MKI67 TOP2A CCNB1 CCNB2 CDK1 CDC20 PLK1 AURKA AURKB BUB1 BUB1B KIF11
        KIF2C CENPF CENPE TPX2 NUSAP1 PRC1 UBE2C BIRC5 CCNA2 MAD2L1"""),
    "SYNTH_ANTIGEN_PRESENTATION": (1.0, 0.7, """
        HLA-A HLA-B HLA-C B2M TAP1 TAP2 TAPBP PSMB8 PSMB9 PSME1 PSME2 CIITA
        HLA-DRA HLA-DRB1 CD74 NLRC5 STAT1 IRF1"""),
    "SYNTH_INFLAMMATORY_CYTOKINES": (0.7, 0.5, """
        IL1B IL6 TNF CXCL8 CCL2 CCL3 CCL4 PTGS2 NFKBIA ICAM1 SOCS3 IL1A CXCL2
        CXCL1 TNFAIP3 IER3"""),
    "SYNTH_MITOCHONDRIAL_RESPIRATION": (-1.2, 0.8, """
        NDUFA1 NDUFA2 NDUFA4 NDUFB3 NDUFB8 NDUFS2 NDUFS3 SDHA SDHB UQCRC1
        UQCRC2 UQCRFS1 COX4I1 COX5A COX6C COX7B ATP5F1A ATP5F1B ATP5PO CYC1"""),
    "SYNTH_LIPID_SYNTHESIS": (-0.9, 0.6, """
        FASN ACACA SCD HMGCR HMGCS1 LDLR SREBF1 SREBF2 INSIG1 FDFT1 SQLE MVD
        MVK IDI1 ACLY ELOVL6"""),
    "SYNTH_HYPOXIA_RESPONSE": (0.0, 0.0, """
        VEGFA SLC2A1 PGK1 LDHA ENO1 ALDOA CA9 BNIP3 EGLN3 ADM P4HA1 NDRG1
        ANKRD37 PDK1 HK2"""),
    "SYNTH_DNA_REPAIR": (0.0, 0.0, """
        BRCA1 BRCA2 RAD51 XRCC1 XRCC5 XRCC6 PARP1 MSH2 MSH6 MLH1 ERCC1 ERCC2
        ATM ATR LIG4 POLB"""),
    "SYNTH_MESENCHYMAL_MARKERS": (0.0, 0.0, """
        VIM CDH2 FN1 SNAI1 SNAI2 TWIST1 ZEB1 ZEB2 COL1A1 COL1A2 COL3A1 SPARC
        TAGLN ACTA2 MMP2 THBS1"""),
    "SYNTH_APOPTOSIS_REGULATORS": (0.0, 0.0, """
        BAX BAK1 BCL2 BCL2L1 MCL1 CASP3 CASP8 CASP9 BID BAD FAS FADD CYCS
        APAF1 XIAP DIABLO"""),
}
N_FILLER = 600
N_LEFT_OUT_PER_SET = 1   # set members absent from the DE table
SE = 0.35                # standard error of every log2FC estimate

sets = {name: (mu, share, spec.split()) for name, (mu, share, spec) in GENE_SETS.items()}

# true effect per gene; a gene in two sets takes the larger effect
effect = {}
left_out = set()
for name, (mu, share, genes) in sets.items():
    for g in random.sample(genes, N_LEFT_OUT_PER_SET):
        left_out.add(g)
    for g in genes:
        e = random.gauss(mu, abs(mu) * 0.3) if random.random() < share else 0.0
        if abs(e) > abs(effect.get(g, 0.0)):
            effect[g] = e
        else:
            effect.setdefault(g, 0.0)
for i in range(N_FILLER):
    effect[f"GENE{i + 1:04d}"] = 0.0

genes = [g for g in effect if g not in left_out]
random.shuffle(genes)


def two_sided_p(z):
    return math.erfc(abs(z) / math.sqrt(2.0))


rows = []
for g in genes:
    lfc = effect[g] + random.gauss(0.0, SE)
    p = max(two_sided_p(lfc / SE), 1e-300)
    rows.append([g, lfc, p])

# Benjamini-Hochberg
order = sorted(range(len(rows)), key=lambda i: rows[i][2])
n = len(rows)
padj = [0.0] * n
running = 1.0
for rank in range(n, 0, -1):
    i = order[rank - 1]
    running = min(running, rows[i][2] * n / rank)
    padj[i] = running

out_dir = os.path.join(os.path.dirname(os.path.abspath(__file__)), "data")
os.makedirs(out_dir, exist_ok=True)

de_path = os.path.join(out_dir, "de_results.csv")
with open(de_path, "w", newline="\n") as f:
    f.write("gene,log2fc,pvalue,padj,significant\n")
    for (g, lfc, p), q in zip(rows, padj):
        f.write(f"{g},{lfc:.4f},{p:.4g},{q:.4g},{'true' if q < 0.05 else 'false'}\n")

gmt_path = os.path.join(out_dir, "hallmarks.gmt")
with open(gmt_path, "w", newline="\n") as f:
    f.write("# Synthetic gene sets for the BioLang pathway example. Names and\n")
    f.write("# memberships are invented; these are not MSigDB or KEGG gene sets.\n")
    for name, (mu, share, members) in sets.items():
        f.write("\t".join([name, "synthetic"] + members) + "\n")

n_sig = sum(1 for q in padj if q < 0.05)
print(f"{n} genes ({n_sig} significant) -> {de_path}")
print(f"{len(sets)} gene sets -> {gmt_path}")
