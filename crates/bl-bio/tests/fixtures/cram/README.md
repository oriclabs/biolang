# CRAM fixtures

Written by `make_fixtures.py` with pysam 0.24.1 (samtools and htslib 1.24), the
reference implementation of CRAM, so `cram_tests.rs` checks BioLang's reader
against an independent writer. The reads and the reference are random, generated
with a fixed seed: no real sequence data.

| File | What it is |
|---|---|
| `ref.fa`, `ref.fa.fai` | Three sequences: `chr1` with a run of N, `chr2` with soft-masked (lowercase) bases, `chrM` |
| `v30.cram` | CRAM 3.0 against `ref.fa`, 40 reads per slice |
| `v31.cram` | CRAM 3.1, samtools' `archive` profile (rANS-Nx16, arithmetic coder, fqzcomp, name tokenizer), two slices per container |
| `embedded.cram` | CRAM 3.0 carrying the reference bases it needs |
| `embedded.samtools.sam`, `v31.samtools.sam` | `samtools view embedded.cram` and `samtools view -T ref.fa v31.cram` (samtools 1.25), whole lines with the MD and NM it puts back |
| `noref.cram` | CRAM 3.0 storing every base itself |
| `multiref.cram`, `multiref_noref.cram` | CRAM 3.0 with slices holding reads of several sequences, as htslib writes for small contigs; against `ref.fa`, and storing every base |
| `*.crai` | htslib's index for each |
| `expected.sam` | `samtools view` of the CRAMs, the eleven mandatory fields (all six read the same) |
| `regions.json` | The reads (name and flag) `samtools view` returns for each of eight regions |

The 470 reads cover matches, soft and hard clips, insertions, deletions, spliced
reads, `=`/`X` CIGARs (which CRAM returns as `M`), missing qualities, paired,
duplicate, QC-fail and supplementary flags, tags, and unmapped reads both placed
beside a mate and at the end of the file.

To regenerate: `python make_fixtures.py` in this folder, with pysam installed.
