# Alignment files

- `RF00500.sto`: the Rfam seed alignment of TCV_H5, and `PF03487.sto`: the Pfam
  seed alignment of IL13, as downloaded from rfam.org and InterPro. Rfam and
  Pfam are in the public domain (CC0).
- The others are made from random sequences by `make_expected.py`:
  `biopython.*`, `strict.phy`, `relaxed.phy`, `sequential.phy` and
  `several.phy` written by Biopython 1.87, and `clustal21.aln`, `counts.aln`,
  `two_blocks.sto` and `grouped.phy` laid out as the programs named there do.

`expected.json` is what Biopython reads in them. `write_again.bl` writes them
all in every format, and `check_written.py` reads those with Biopython.

BioLang differs from Biopython in these:

- Stockholm's `.` is kept, where Biopython makes every gap `-`.
- A Stockholm file that ends without `//` is an error.
- Names are never cut to fit or changed; a name a format cannot hold is an
  error.
- A PHYLIP file need not be said to be strict, relaxed or sequential.
