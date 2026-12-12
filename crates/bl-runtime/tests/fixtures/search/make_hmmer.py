"""Writes the hmm*.tblout and hmm*.domtblout fixtures.

The numbers are made up; the layout is the one the HMMER 3.4 User's Guide
gives under "Tabular output formats": space-padded columns, %.2g E-values,
one decimal for scores, and the description last."""

TARGETS = [
    # name, accession, length, description
    ("sp|P68871|HBB_HUMAN", "-", 147, "Hemoglobin subunit beta  OS=Homo sapiens # 1"),
    ("fusion", "-", 301, "two globins end to end"),
    ("123", "X1.2", 142, "-"),
]
QUERIES = [("Globin", "PF00042.27", 110), ("a-very-long-profile-name-indeed", "-", 99)]
TBL_HEAD = """\
#                                                               --- full sequence ---- --- best 1 domain ---- --- domain number estimation ----
# target name        accession  query name           accession    E-value  score  bias   E-value  score  bias   exp reg clu  ov env dom rep inc description of target
#------------------- ---------- -------------------- ---------- --------- ------ ----- --------- ------ -----   --- --- --- --- --- --- --- --- ---------------------
"""
DOM_HEAD = """\
#                                                                            --- full sequence --- -------------- this domain -------------   hmm coord   ali coord   env coord
# target name        accession   tlen query name           accession   qlen   E-value  score  bias   #  of  c-Evalue  i-Evalue  score  bias  from    to  from    to  from    to  acc description of target
#------------------- ---------- ----- -------------------- ---------- ----- --------- ------ ----- --- --- --------- --------- ------ ----- ----- ----- ----- ----- ----- ----- ---- ---------------------
"""
TAIL = """\
#
# Program:         hmmsearch
# Version:         3.4 (Aug 2023)
# Pipeline mode:   SEARCH
# Query file:      profiles.hmm
# Target file:     proteins.fa
# Option settings: hmmsearch --tblout t --domtblout d profiles.hmm proteins.fa
# Current dir:     /home/someone
# Date:            Mon Jan  5 10:00:00 2026
# [ok]
"""
# target, query, full (E, score, bias), exp, domains:
#   (c-E, i-E, score, bias, hmm from/to, ali from/to, env from/to, acc)
HITS = [
    (0, 0, (3.1e-33, 112.4, 0.1), 1.0,
     [(2.5e-35, 3.7e-33, 112.1, 0.1, 1, 110, 8, 113, 8, 113, 0.98)]),
    (1, 0, (1.4e-60, 201.0, 3.25), 2.1,
     [(3.3e-35, 4.9e-33, 111.7, 0.1, 1, 110, 8, 113, 8, 113, 0.98),
      (9e-30, 1.3e-27, 94.0, 0.0, 2, 109, 166, 268, 165, 269, 0.951)]),
    (2, 0, (0.0, 1200.5, 0.0), 1.0,
     [(0.0, 0.0, 1200.2, 0.0, 1, 110, 7, 108, 7, 108, 1.0)]),
    (1, 1, (6.7, -3.2, 0.0), 0.4,
     [(0.011, 7.2, -3.3, 0.0, 40, 58, 12, 30, 5, 33, 0.8)]),
]


def main():
    tbl, dom = [], []
    for t, q, full, exp, domains in HITS:
        name, acc, length, text = TARGETS[t]
        query, qacc, qlen = QUERIES[q]
        best = max(domains, key=lambda d: d[2])
        n = len(domains)
        tbl.append(
            f"{name:<20} {acc:<10} {query:<20} {qacc:<10} "
            + "{:9.2g} {:6.1f} {:5.1f} ".format(*full)
            + "{:9.2g} {:6.1f} {:5.1f} ".format(best[1], best[2], best[3])
            + f"{exp:5.1f} {n:3d} {0:3d} {0:3d} {n:3d} {n:3d} {n:3d} {n:3d} {text}\n"
        )
        for i, d in enumerate(domains):
            dom.append(
                f"{name:<20} {acc:<10} {length:5d} {query:<20} {qacc:<10} {qlen:5d} "
                + "{:9.2g} {:6.1f} {:5.1f} ".format(*full)
                + f"{i + 1:3d} {n:3d} "
                + "{:9.2g} {:9.2g} {:6.1f} {:5.1f} {:5d} {:5d} {:5d} {:5d} {:5d} {:5d} {:4.2f} ".format(*d)
                + f"{text}\n"
            )
    for path, head, rows in [("hmm.tblout", TBL_HEAD, tbl), ("hmm.domtblout", DOM_HEAD, dom)]:
        with open(path, "w", newline="\n") as out:
            out.write(head + "".join(rows) + TAIL)


main()
