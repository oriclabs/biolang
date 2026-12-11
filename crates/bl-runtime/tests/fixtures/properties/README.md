# Protein properties and melting temperatures

`expected.json` is what Biopython 1.87 gives (`make_expected.py`) for random
and real sequences. BioLang differs from Biopython's defaults in these, and
the script asks Biopython for the same thing in another way:

- The start of a helix is scored by its first and last pairs. Biopython uses
  the first and last bases of the sequence, also when those are unpaired or
  mismatched; the script gives it starting values that make up for that.
- RNA gets RNA values for dangling ends and G·U pairs. Biopython uses the DNA
  ones unless it is given others.
- The terminal mismatch GG/CG has an enthalpy of -6.9. The patent the values
  come from (WO 01/94611, table 2), and Biopython after it, has -0.7, which
  does not agree with the free energy in the same row.
- Flexibility is the published average over nine residues, as Biopython's
  `protein_scale()` gives it. Its `flexibility()` gives the middle weight to
  the residue after the middle, and leaves out the last window.
- The isoelectric point is exact, where Biopython stops within 0.0001 and
  searches only from 4.05 to 12.
