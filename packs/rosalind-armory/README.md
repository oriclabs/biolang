# Rosalind — Bioinformatics Armory

All 15 problems from the [Bioinformatics Armory](https://rosalind.info/problems/list-view/?location=bioinformatics-armory)
track, worked in BioLang.

The Armory track is about *using* existing bioinformatics tools rather than
implementing algorithms, which makes it a good fit for BioLang: most problems
reduce to one or two builtin calls plus a little glue.

## Where the solutions are

Rosalind's FAQ asks, under "Can I post my solutions somewhere?": "please do not
publish your code outside of the Rosalind website." So the solutions are kept
in a private repository and are not in this one. This folder keeps the problem
list, each problem's status and notes (`pack.toml`), and this README.

CI still runs every solution on every commit: the "Rosalind (private
solutions)" job in `.github/workflows/ci.yml` copies them into `examples/` and
runs them, and its log, which is public, lists each problem with pass or fail.
If you teach with Rosalind or want to check your own answer, see
<https://biolang.dev/docs/examples/rosalind.html> for how to ask for a solution.

## Coverage

| # | Problem | Status | Verified by `bl test` |
|---|---------|--------|-----------------------|
| INI  | Introduction to the Bioinformatics Armory | solved | yes |
| GBK  | GenBank Introduction | solved | no — queries NCBI, whose record counts change |
| FRMT | Data Formats | solved | no — queries NCBI, whose records change |
| MEME | New Motif Discovery | partial | yes (approximation) |
| NEED | Pairwise Global Alignment | solved | yes — against recorded NCBI responses |
| TFSQ | FASTQ format introduction | solved | yes |
| PHRE | Read Quality Distribution | solved | yes |
| PTRA | Protein Translation | solved | yes |
| FILT | Read Filtration by Quality | solved | yes |
| RVCO | Complementing a Strand of DNA | solved | yes |
| SUBO | Suboptimal Local Alignment | solved | yes |
| BPHR | Base Quality Distribution | solved | yes |
| CLUS | Global Multiple Alignment | solved | yes |
| ORFR | Finding Genes with ORFs | solved | yes |
| BFIL | Base Filtration by Quality | solved | yes |

**14 solved, 1 partial. 13 of 15 are asserted against Rosalind's published
sample answer** and run on every commit. GBK, FRMT and NEED call out to NCBI;
CI runs them against responses recorded from NCBI, and live on a separate,
non-blocking schedule. GBK and FRMT assert nothing, because the records they
query change, so there is no fixed answer to assert; CI checks that they run.

### What "partial" means

One problem runs and teaches the technique but does not reproduce the official
answer, and says so in its own output rather than pretending:

- **MEME** expects a position-weight motif from the MEME Suite. BioLang has no
  probabilistic motif discovery, so this finds the exact substrings shared by
  every input instead. It asserts *that* result, not MEME's.

It is recorded in `pack.toml` with a `blocked_on` field naming the missing
capability. NEED was partial too until `align()` gained affine gaps; it now
reproduces EMBOSS Needle's score of 257.

## Running it

With the solutions copied into `examples/` (as CI does):

```sh
bl run packs/rosalind-armory/examples/ini.bl   # run one problem
node scripts/verify-packs.mjs --require-sources # check the manifest matches disk
node scripts/run-pack-answers.mjs --check --hermetic   # every pack, one line per problem
```

`bl test` only executes files that define `test_*` functions, and
`run-pack-answers.mjs --hermetic` leaves out the network problems; `--network`
runs those, against recorded responses when `BIOLANG_NCBI_URL` points at
`scripts/api-fixtures.mjs --serve`.

## Licensing

Solutions are MIT, like the rest of BioLang. Problem statements belong to
[rosalind.info](https://rosalind.info) — each file paraphrases Given/Return in a
line or two and links to the original rather than reproducing the prose. Sample
datasets are the short ones printed in the problem statements; per-user
generated datasets are not redistributed.
