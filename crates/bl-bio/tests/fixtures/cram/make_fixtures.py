"""Writes the CRAM files that cram_tests.rs reads, and what htslib reads back.

The files come from htslib (through pysam), the reference implementation of
CRAM, not from BioLang, so the tests check the reader against an independent
writer:

    python make_fixtures.py     # pysam 0.24.1 (samtools 1.24, htslib 1.24)

ref.fa          three sequences: chr1 with a run of N, chr2 with lowercase
                bases (CRAM's reference checksum ignores case), and chrM
v30.cram        CRAM 3.0 against ref.fa, 40 reads per slice
v31.cram        CRAM 3.1 "archive" profile (rANS-Nx16, arithmetic coder,
                fqzcomp qualities, tokenised names), two slices per container
embedded.cram   CRAM 3.0 carrying the reference bases it needs: no ref.fa
noref.cram      CRAM 3.0 storing every base itself: no reference at all
*.crai          htslib's index for each file
expected.sam    samtools view of the CRAMs (all six read the same): every
                field of every read
regions.json    the reads samtools view returns from them for each region
"""

import json
import os
import random

import pysam

random.seed(20261207)
BASES = "ACGT"


def random_bases(n):
    return "".join(random.choice(BASES) for _ in range(n))


chr1 = random_bases(5000) + "N" * 40 + random_bases(6960)
chr2 = random_bases(3000) + random_bases(600).lower() + random_bases(4400)
chrm = random_bases(1500)
reference = {"chr1": chr1, "chr2": chr2, "chrM": chrm}

with open("ref.fa", "w") as f:
    for name, seq in reference.items():
        f.write(f">{name}\n")
        for i in range(0, len(seq), 70):
            f.write(seq[i : i + 70] + "\n")
pysam.faidx("ref.fa")

header = {
    "HD": {"VN": "1.6", "SO": "unsorted"},
    "SQ": [{"SN": name, "LN": len(seq)} for name, seq in reference.items()],
    "RG": [{"ID": "lane1", "SM": "sample1"}],
}
names = list(reference)


def mutate(seq):
    """About one base in fifty changed, and the odd N."""
    out = []
    for b in seq:
        r = random.random()
        if r < 0.02:
            out.append(random.choice([x for x in BASES if x != b.upper()]))
        elif r < 0.022:
            out.append("N")
        else:
            out.append(b.upper())
    return "".join(out)


def make_read(i):
    a = pysam.AlignedSegment()
    a.query_name = f"read{i:04d}" if i % 7 else f"run7:lane1:tile{i % 13}:x{i * 37}:y{i * 11}"
    ref_id = random.choices([0, 1, 2], weights=[6, 4, 1])[0]
    ref = reference[names[ref_id]]
    length = random.randint(60, 100)
    start = random.randint(0, len(ref) - length - 600)
    kind = i % 8
    if kind == 0:
        cigar, seq = f"{length}M", ref[start : start + length]
    elif kind == 1:
        cigar = f"5S{length - 5}M"
        seq = random_bases(5) + ref[start : start + length - 5]
    elif kind == 2:
        a_len = length // 2
        cigar = f"{a_len}M2I{length - a_len - 2}M"
        seq = ref[start : start + a_len] + random_bases(2) + ref[start + a_len : start + length - 2]
    elif kind == 3:
        a_len = length // 3
        cigar = f"{a_len}M3D{length - a_len}M"
        seq = ref[start : start + a_len] + ref[start + a_len + 3 : start + length + 3]
    elif kind == 4:
        a_len = length // 2
        cigar = f"{a_len}M500N{length - a_len}M"
        seq = ref[start : start + a_len] + ref[start + a_len + 500 : start + length + 500]
    elif kind == 5:
        cigar, seq = f"4H{length}M3H", ref[start : start + length]
    elif kind == 6:
        a_len = length // 2
        cigar = f"{a_len}=1X{length - a_len - 1}="
        mid = ref[start + a_len].upper()
        seq = (
            ref[start : start + a_len]
            + random.choice([x for x in BASES if x != mid])
            + ref[start + a_len + 1 : start + length]
        )
    else:
        cigar, seq = f"{length}M", ref[start : start + length]
    seq = mutate(seq) if kind != 6 else seq.upper()
    a.reference_id = ref_id
    a.reference_start = start
    a.cigarstring = cigar
    a.query_sequence = seq
    a.mapping_quality = random.choice([0, 1, 20, 37, 60, 60, 60, 255])
    if i % 11 == 0:
        a.query_qualities = None
    else:
        a.query_qualities = pysam.qualitystring_to_array(
            "".join(chr(33 + random.randint(2, 41)) for _ in range(len(seq)))
        )
    flag = 0
    if i % 2 == 0:
        flag |= 0x1 | 0x40 if i % 4 == 0 else 0x1 | 0x80
        a.next_reference_id = ref_id if i % 10 else (ref_id + 1) % 3
        a.next_reference_start = max(0, start + random.randint(-300, 300))
        a.template_length = random.randint(-500, 500) if a.next_reference_id == ref_id else 0
        if i % 6 == 0:
            flag |= 0x2
    if i % 3 == 0:
        flag |= 0x10
    if i % 17 == 0:
        flag |= 0x400
    if i % 23 == 0:
        flag |= 0x200
    if i % 29 == 0:
        flag |= 0x800
    a.flag = flag
    tags = [("RG", "lane1")]
    if i % 5 == 0:
        tags.append(("NM", random.randint(0, 4)))
    if i % 9 == 0:
        tags.append(("XA", f"{names[(ref_id + 1) % 3]},+{start + 1},{cigar},2;"))
    a.set_tags(tags)
    return a


def unmapped(i, placed):
    a = pysam.AlignedSegment()
    a.query_name = f"unmapped{i:03d}"
    a.flag = 0x4 | (0x1 | 0x40 if placed else 0)
    seq = random_bases(75)
    a.query_sequence = seq
    a.query_qualities = pysam.qualitystring_to_array("I" * 75)
    if placed:
        # Placed beside its mate, as aligners do: a position, no alignment.
        a.reference_id = 0
        a.reference_start = 2000 + i * 10
        a.next_reference_id = 0
        a.next_reference_start = 2000 + i * 10
    else:
        a.reference_id = -1
        a.reference_start = -1
    return a


reads = [make_read(i) for i in range(1, 461)]
reads += [unmapped(i, True) for i in range(5)]
reads += [unmapped(i, False) for i in range(5, 10)]

with pysam.AlignmentFile("unsorted.bam", "wb", header=header) as out:
    for r in reads:
        out.write(r)
pysam.sort("-o", "sorted.bam", "unsorted.bam")
pysam.index("sorted.bam")

variants = {
    "v30.cram": ["version=3.0", "seqs_per_slice=40"],
    "v31.cram": ["version=3.1", "archive", "seqs_per_slice=40", "slices_per_container=2"],
    "embedded.cram": ["version=3.0", "embed_ref=1", "seqs_per_slice=40"],
    "noref.cram": ["version=3.0", "no_ref=1", "seqs_per_slice=40"],
    # Slices holding reads of several sequences, as htslib writes for small
    # contigs: against the reference, and storing every base.
    "multiref.cram": ["version=3.0", "multi_seq_per_slice=1", "seqs_per_slice=300"],
    "multiref_noref.cram": ["version=3.0", "no_ref=1", "multi_seq_per_slice=1", "seqs_per_slice=300"],
}
for name, options in variants.items():
    args = ["-C", "-T", "ref.fa", "-o", name]
    for option in options:
        args += ["--output-fmt-option", option]
    pysam.view(*args, "sorted.bam", catch_stdout=False)
    pysam.index(name)

# What htslib reads back from each CRAM: the eleven mandatory fields (the
# reader's table has no tags). CRAM keeps less than BAM (a CIGAR's = and X
# come back as M), so this, not the BAM, is the reference. All six files
# must read the same.
def fields(text):
    return "".join("\t".join(line.split("\t")[:11]) + "\n" for line in text.splitlines())


views = {name: fields(pysam.view("-T", "ref.fa", name)) for name in variants}
for name, view in views.items():
    if view != views["v30.cram"]:
        a, b = views["v30.cram"].splitlines(), view.splitlines()
        diff = next(i for i in range(len(a)) if a[i] != b[i])
        raise SystemExit(f"{name} reads differently from v30.cram:\n{a[diff]}\n{b[diff]}")
with open("expected.sam", "w") as f:
    f.write(views["v30.cram"])

regions = [
    "chr1:1000-1200",
    "chr1:4990-5050",
    "chr1:2000-2100",
    "chr1:5000-9000",
    "chr2",
    "chr2:3100-3300",
    "chrM:1-1500",
    "chr1:11900-12000",
]
expected = {}
for region in regions:
    answers = set()
    for name in variants:
        lines = pysam.view("-T", "ref.fa", name, region).splitlines()
        answers.add(tuple("\t".join(line.split("\t")[:2]) for line in lines))
    assert len(answers) == 1, f"the CRAM files answer {region} differently"
    expected[region] = list(answers.pop())
with open("regions.json", "w") as f:
    json.dump(expected, f, indent=1)

for name in ["unsorted.bam", "sorted.bam", "sorted.bam.bai"]:
    os.remove(name)
