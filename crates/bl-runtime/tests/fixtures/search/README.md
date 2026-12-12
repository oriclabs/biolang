# Search result fixtures

| File | Source | Covers |
|---|---|---|
| `blastn.web.txt`, `blastn.xml`, `blastn.xml2` | one blastn search (BLASTN 2.18.0+) on NCBI's website of two pieces of phage phiX174 (J02482.1), saved in three layouts | the minus strand, gaps, several HSPs, a hit shared by identical sequences |
| `standard.tsv` | written here | `-outfmt 6` |
| `custom.txt` | written here | `-outfmt 7` with other columns, `N/A`, a query without hits |
| `psiblast.txt` | written here | `-outfmt 7` with two rounds |
| `blastp.xml` | written here | `-outfmt 5` with made-up query and subject ids, a left-out `Hsp_gaps`, a query without hits |
| `hmm.tblout`, `hmm.domtblout` | `make_hmmer.py`, from the layout in the HMMER User's Guide | HMMER3 tables; the numbers are made up |
| `expected.json` | Biopython 1.87 (`make_expected.py`) | what the tests expect |
