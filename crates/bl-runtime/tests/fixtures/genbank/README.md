# GenBank and EMBL fixtures

| File | Source | Covers |
|---|---|---|
| `U49845.gb` | GenBank U49845.1 (NCBI's own sample record), from E-utilities | partial features, `codon_start=3`, both strands |
| `J02482.gb` | GenBank J02482.1 (phage phiX174), from E-utilities | a circular sequence with genes through the origin, `transl_table=11` |
| `NM_000518.gb` | RefSeq NM_000518.5 (human HBB mRNA), from E-utilities | structured comments, long reference lists |
| `NP_000509.gb` | RefSeq NP_000509.1 (its protein), from E-utilities | a protein record, `DBSOURCE` |
| `locations.gb` | written here | every location form of the feature table definition |
| `awkward.gb` | written here | a release title page, several records, wrapped and quoted qualifiers, qualifiers without a value, `/transl_except`, a record with `CONTIG` and no sequence |
| `embl_style.embl` | written here | EMBL, with the ID line used now and the one used before 2006 |
| `expected.json` | Biopython 1.87 (`make_expected.py`) | what the tests expect |

NCBI places no restrictions on the use of GenBank and RefSeq records.

`check_written.py` reads what BioLang writes back with Biopython:

    mkdir written && bl run write_again.bl && python check_written.py
