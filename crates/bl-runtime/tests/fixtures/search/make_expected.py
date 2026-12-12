"""Expected tables for search_results_tests.rs, from Biopython 1.87.

Run from this folder: python make_expected.py  (writes expected.json)

Each row is a HSP, with BioLang's column names and positions: 1-based, the
end included, and the subject's start after its end on the minus strand, as
BLAST writes them. Biopython's are 0-based, half-open and sorted."""

import io
import json

import Bio
from Bio import Blast, SearchIO


def span(hsp, side, start, end, reverse):
    a, b = getattr(hsp, f"{side}_start") + 1, getattr(hsp, f"{side}_end")
    return {start: b, end: a} if reverse else {start: a, end: b}


SHARED = {
    "evalue": "evalue",
    "bitscore": "bitscore",
    "score": "bitscore_raw",
    "nident": "ident_num",
    "positive": "pos_num",
    "gaps": "gap_num",
    "pident": "ident_pct",
    "ppos": "pos_pct",
    "mismatch": "mismatch_num",
    "gapopen": "gapopen_num",
    "length": "aln_span",
    "btop": "btop",
}


def gapped(seq):
    return None if seq is None else str(seq.seq)


def blast_row(hit, hsp, query):
    row = {"qseqid": query.id, "sseqid": hit.id}
    for ours, theirs in SHARED.items():
        if getattr(hsp, theirs, None) is not None:
            row[ours] = getattr(hsp, theirs)
    minus = hsp.hit_strand == -1 or getattr(hit, "strand", None) == "minus"
    row |= span(hsp, "query", "qstart", "qend", False)
    row |= span(hsp, "hit", "sstart", "send", minus)
    for key, owner, name in [
        ("qlen", query, "seq_len"),
        ("slen", hit, "seq_len"),
        ("saccver", hit, "accession_version"),
        ("stitle", hit, "title"),
        ("sstrand", hit, "strand"),
        ("qframe", hsp, "query_frame"),
        ("sframe", hsp, "hit_frame"),
    ]:
        if getattr(owner, name, None) is not None:
            row[key] = getattr(owner, name)
    if hsp.query is not None:
        row["qseq"], row["sseq"] = gapped(hsp.query), gapped(hsp.hit)
    return row


def xml_row(hit, hsp, query):
    row = blast_row(hit, hsp, query)
    row["midline"] = hsp.aln_annotation["similarity"]
    row["stitle"] = hit.description
    row["qtitle"] = query.description
    return row


def rows(source, layout, make, **options):
    out = []
    for query in SearchIO.parse(source, layout, **options):
        for hit in query:
            for hsp in hit:
                out.append(make(hit, hsp, query))
        if not len(query):
            out.append({"qseqid": query.id, "qlen": getattr(query, "seq_len", None)})
    return out


def web_table():
    """The website's table without its status comment and PSI-BLAST line,
    which Biopython does not expect."""
    with open("blastn.web.txt") as handle:
        kept = [x for x in handle if not x.startswith(("<", "Q", "\t", "-", "# Iter"))]
    return io.StringIO("".join(kept).replace("# blastn", "# BLASTN 2.18.0+"))


def xml2_rows():
    # Biopython reads only the last of several reports in a file, so each is
    # given to it alone.
    with open("blastn.xml2") as handle:
        head, *reports = handle.read().split("<BlastOutput2>")
    out = []
    for report in reports:
        report = report.split("</BlastXML2>")[0]
        alone = f"{head}<BlastOutput2>{report}</BlastXML2>"
        for record in Blast.parse(io.BytesIO(alone.encode())):
            for hit in record:
                for a in hit:
                    notes = a.annotations
                    q, s = a.coordinates[1], a.coordinates[0]
                    minus = s[0] > s[-1] or q[0] > q[-1]
                    s = sorted([int(s[0]), int(s[-1])])
                    q = sorted([int(q[0]), int(q[-1])])
                    out.append(
                        {
                            "evalue": notes["evalue"],
                            "bitscore": notes["bit score"],
                            "nident": notes["identity"],
                            "score": a.score,
                            "midline": notes["midline"],
                            "sseqid": a.target.id,
                            "stitle": a.target.description,
                            "slen": len(a.target.seq),
                            "qlen": len(a.query.seq),
                            "qstart": q[0] + 1,
                            "qend": q[1],
                            "sstart": s[1] if minus else s[0] + 1,
                            "send": s[0] + 1 if minus else s[1],
                        }
                    )
    return out


def hmmer_tab(hit, hsp, query):
    return {
        "target": hit.id,
        "target_acc": hit.accession,
        "query": query.id,
        "query_acc": query.accession,
        "evalue": hit.evalue,
        "bitscore": hit.bitscore,
        "bias": hit.bias,
        "best_evalue": hsp.evalue,
        "best_bitscore": hsp.bitscore,
        "best_bias": hsp.bias,
        "exp": hit.domain_exp_num,
        "reg": hit.region_num,
        "clu": hit.cluster_num,
        "ov": hit.overlap_num,
        "env": hit.env_num,
        "dom": hit.domain_obs_num,
        "rep": hit.domain_reported_num,
        "inc": hit.domain_included_num,
        "description": hit.description,
    }


def hmmer_domains(hit, hsp, query):
    return {
        "target": hit.id,
        "target_acc": hit.accession,
        "target_len": hit.seq_len,
        "query": query.id,
        "query_acc": query.accession,
        "query_len": query.seq_len,
        "evalue": hit.evalue,
        "bitscore": hit.bitscore,
        "bias": hit.bias,
        "domain": hsp.domain_index,
        "c_evalue": hsp.evalue_cond,
        "i_evalue": hsp.evalue,
        "domain_bitscore": hsp.bitscore,
        "domain_bias": hsp.bias,
        "hmm_start": hsp.query_start + 1,
        "hmm_end": hsp.query_end,
        "ali_start": hsp.hit_start + 1,
        "ali_end": hsp.hit_end,
        "env_start": hsp.env_start + 1,
        "env_end": hsp.env_end,
        "acc": hsp.acc_avg,
        "description": hit.description,
    }


def main():
    out = {
        "biopython": Bio.__version__,
        "standard.tsv": rows("standard.tsv", "blast-tab", blast_row),
        "custom.txt": rows("custom.txt", "blast-tab", blast_row, comments=True),
        "blastn.web.txt": rows(web_table(), "blast-tab", blast_row, comments=True),
        "blastn.xml": rows("blastn.xml", "blast-xml", xml_row),
        "blastp.xml": rows("blastp.xml", "blast-xml", xml_row),
        "blastn.xml2": xml2_rows(),
        "hmm.tblout": rows("hmm.tblout", "hmmer3-tab", hmmer_tab),
        "hmm.domtblout": rows("hmm.domtblout", "hmmsearch3-domtab", hmmer_domains),
    }
    with open("expected.json", "w", newline="\n") as handle:
        json.dump(out, handle, indent=1)
        handle.write("\n")


main()
