"""Makes the files of tumor_tests.rs: a tumour and a normal BAM with known
repeat lengths, and what SciPy says of them. Nothing here comes from BioLang.

    python make.py        (needs SciPy)
"""
import random, re, struct, zlib
from scipy.stats import chi2_contingency, false_discovery_control

random.seed(20261214)
FLANK, READS, DEPTH = 5, 100, 20

# ── The reference: repeats between random letters ──
chroms = {}
for name in ("chr1", "chr2"):
    text = "".join(random.choice("ACGT") for _ in range(300))
    for _ in range(12):
        unit = random.choice(["A", "T", "G", "CA", "GT", "AAT", "AGAT", "CCTTT"])
        text += unit * random.randint(10 if len(unit) == 1 else 5, 18 if len(unit) < 3 else 7)
        text += "".join(random.choice("ACGT") for _ in range(250))
    chroms[name] = text
chroms["chr1"] = chroms["chr1"][:40] + "NNNNNNNNNNNN" + chroms["chr1"][40:]

# Leftmost first, the shortest unit first: each alternative is one unit length.
REPEAT = re.compile(
    r"([ACGT])\1{9,}|" + "|".join(rf"([ACGT]{{{k}}})\{k}{{4,}}" for k in range(2, 6))
)
sites = []
for name, text in chroms.items():
    for hit in REPEAT.finditer(text):
        unit = hit.group(hit.lastindex)
        sites.append((name, hit.start(), hit.end(), unit, (hit.end() - hit.start()) // len(unit)))

with open("reference.fa", "w", newline="\n") as out:
    for name, text in chroms.items():
        shown = text.lower() if name == "chr2" else text  # soft-masked letters count too
        out.write(f">{name} made by make.py\n")
        out.writelines(shown[i : i + 60] + "\n" for i in range(0, len(shown), 60))
with open("sites.tsv", "w", newline="\n") as out:
    out.write("chrom\tstart\tend\tunit\tcopies\n")
    out.writelines("\t".join(map(str, site)) + "\n" for site in sites)


# ── Reads ──
def simulate(sample):
    """Reads, and for each site the lengths that count."""
    reads, counted = [], {}
    for s, (chrom, start, end, unit, _) in enumerate(sites):
        k = len(unit)
        depth = 12 if s == 3 else random.randint(25, 70)  # site 3 has too few
        for n in range(depth):
            slip = random.choice([0] * 9 + [-k])
            if sample == "tumor" and s % 4 == 1:
                slip = random.choice([0, 0, -k, -2 * k, -3 * k, k])
            name = f"{sample}_{s}_{n}"
            before = random.randint(FLANK, READS - (end - start) - 3 * k - FLANK)
            cigar = [(before, "M")]
            if slip < 0:
                cigar += [(-slip, "D"), (READS - before, "M")]
            elif slip > 0:
                cigar += [(slip, "I"), (READS - before - slip, "M")]
            else:
                cigar = [(READS, "M")]
            if n % 7 == 0:
                cigar = [(8, "S")] + cigar + [(4, "H")]
            read = [name, 0, chrom, start - before, 60, cigar]
            reads.append(read)
            counted.setdefault(s, []).append(end - start + slip)
            # What must not count: a copy, a mate over the same repeat, a
            # second alignment, an unsure one, one that ends in the flank, one
            # that is spliced over the repeat.
            for other in ({1: 0x400}, {1: 0x80}, {1: 0x100}, {1: 0x800}, {1: 0x200}):
                if random.random() < 0.1:
                    reads.append([other.get(i, value) for i, value in enumerate(read)])
            if random.random() < 0.1:
                reads.append([name + "_q", 0, chrom, start - before, 19, cigar])
            if random.random() < 0.1:
                reads.append([name + "_f", 0, chrom, start - FLANK + 1, 60, [(READS, "M")]])
            if random.random() < 0.1:
                cigar = [(before, "M"), (end - start, "N"), (40, "M")]
                reads.append([name + "_n", 0, chrom, start - before, 60, cigar])
    reads.append(["unmapped", 4, None, -1, 0, []])
    order = list(chroms)
    reads.sort(key=lambda r: (r[2] is None, order.index(r[2]) if r[2] else 0, r[3]))
    return reads, counted


def bam(path, reads):
    names = list(chroms)
    header = "@HD\tVN:1.6\tSO:coordinate\n" + "".join(
        f"@SQ\tSN:{name}\tLN:{len(chroms[name])}\n" for name in names
    )
    data = b"BAM\1" + struct.pack("<i", len(header)) + header.encode() + struct.pack("<i", len(names))
    for name in names:
        data += struct.pack("<i", len(name) + 1) + name.encode() + b"\0" + struct.pack("<i", len(chroms[name]))
    for name, flag, chrom, start, mapq, cigar in reads:
        ops = b"".join(struct.pack("<I", n << 4 | "MIDNSHP=X".index(op)) for n, op in cigar)
        body = struct.pack(
            "<iiBBHHHiiii",
            names.index(chrom) if chrom else -1, start, len(name) + 1, mapq, 4680,
            len(cigar), flag, 0, -1, -1, 0,
        )
        body += name.encode() + b"\0" + ops
        data += struct.pack("<i", len(body)) + body
    with open(path, "wb") as out:
        for i in list(range(0, len(data), 60000)) + [len(data)]:
            block = data[i : i + 60000]
            squeeze = zlib.compressobj(9, zlib.DEFLATED, -15)
            packed = squeeze.compress(block) + squeeze.flush()
            out.write(b"\x1f\x8b\x08\x04\0\0\0\0\0\xff\x06\0BC\x02\0")
            out.write(struct.pack("<H", len(packed) + 25) + packed)
            out.write(struct.pack("<II", zlib.crc32(block), len(block)))


tumor, normal = simulate("tumor"), simulate("normal")
bam("tumor.bam", tumor[0])
bam("normal.bam", normal[0])

tested = [s for s in range(len(sites)) if min(len(x[1].get(s, [])) for x in (tumor, normal)) >= DEPTH]
p = []
for s in tested:
    a, b = tumor[1][s], normal[1][s]
    lengths = sorted(set(a + b))
    table = [[x.count(length) for length in lengths] for x in (a, b)]
    p.append(chi2_contingency(table, correction=False).pvalue if len(lengths) > 1 else 1.0)
padj = false_discovery_control(p)
with open("expected.tsv", "w", newline="\n") as out:
    out.write("chrom\tstart\ttumor_reads\tnormal_reads\ttumor_length\tnormal_length\tp_value\tpadj\n")
    for s, value, adjusted in zip(tested, p, padj):
        a, b = tumor[1][s], normal[1][s]
        row = (*sites[s][:2], len(a), len(b), sum(a) / len(a), sum(b) / len(b), value, adjusted)
        out.write("\t".join(map(str, row)) + "\n")
print(len(sites), "sites,", len(tested), "tested,", sum(q < 0.05 for q in padj), "unstable")
