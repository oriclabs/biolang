"""File I/O: Parse real Ensembl GFF3 annotations (chr22)

Every feature is kept, with its nine columns parsed as BioLang's gff()
parses them: start and end as integers, score as a number or None."""

features = []
with open("data_real/ensembl_chr22.gff3") as f:
    for line in f:
        if line.startswith("#"):
            continue
        fields = line.rstrip("\n").split("\t")
        if len(fields) < 9:
            continue
        seqid, source, ftype, start, end, score, strand, phase, attributes = fields[:9]
        features.append((
            seqid, source, ftype, int(start), int(end),
            None if score == "." else float(score),
            strand, phase, attributes,
        ))

genes = sum(1 for feature in features if feature[2] == "gene")
exons = sum(1 for feature in features if feature[2] == "exon")
print(f"Total features: {len(features)}")
print(f"Genes: {genes}")
print(f"Exons: {exons}")
