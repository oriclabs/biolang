"""File I/O: Parse VCF (50K variants, ~2.3 MB)

Each record is parsed as BioLang's vcf() parses it: POS as an integer,
QUAL as a number, and INFO as a dictionary of typed values."""


def typed(text):
    try:
        return int(text)
    except ValueError:
        try:
            return float(text)
        except ValueError:
            return text


count = 0
with open("data/variants.vcf") as f:
    for line in f:
        if line.startswith("#"):
            continue
        chrom, pos, vid, ref, alt, qual, filt, info_text = line.rstrip("\n").split("\t")[:8]
        info = {}
        for item in info_text.split(";"):
            if "=" in item:
                key, value = item.split("=", 1)
                info[key] = typed(value)
            elif item and item != ".":
                info[item] = True
        record = {
            "chrom": chrom,
            "pos": int(pos),
            "id": vid,
            "ref": ref,
            "alt": alt,
            "qual": None if qual == "." else float(qual),
            "filter": filt,
            "info": info,
        }
        count += 1
print(f"Records: {count}")
