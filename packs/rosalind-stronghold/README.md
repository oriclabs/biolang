# Rosalind — Bioinformatics Stronghold

Worked solutions to the [Bioinformatics Stronghold](https://rosalind.info/problems/list-view/),
**all 105 of its problems**, every one asserted against the official answer or
against a property that answer must satisfy.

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

## Notes on a few of them

Several problems have more than one correct answer, and those assert the
defining property rather than the published string:

- `GASM` returns a rotation of the reverse-complement strand. A read carries no
  strand information, so the graph holds every read and its mirror and falls
  into two cycles; either spells the genome.
- `GREP` returns all six Eulerian cycles rather than one. Repeats make the
  assembly genuinely ambiguous, and reporting a single genome would be picking
  arbitrarily.
- `ALPH` and `CHBP` find a different labelling and a different rooting at the
  same cost, so they recount the changes and compare induced splits.

Two carry caveats worth reading before trusting them at scale:

- `KSIM` checks every (start, length) pair, which is O(n^2). Correct and instant
  on the sample; a 50 kbp genome would need the fitting-alignment form instead.
- `MPRT` fetches from UniProt, so it is left out of the hermetic gate. CI runs
  it against responses recorded from UniProt, and live in an advisory job.

`REAR` and `SORT` are the only two whose search lives in Rust rather than in
BioLang. Ten elements admit 45 reversals and 3.6 million reachable orders, and
the distance reaches 9 — a bidirectional search finishes in milliseconds
compiled and not at all interpreted.

## Running it

With the solutions copied into `examples/` (as CI does):

```sh
bl run packs/rosalind-stronghold/examples/dna.bl   # one problem
bl test packs/rosalind-stronghold                  # check every answer
node scripts/verify-packs.mjs --require-sources    # check the manifest
node scripts/run-pack-answers.mjs --check --hermetic   # every pack, one line per problem
```

## Licensing

Solutions are MIT, like the rest of BioLang. Problem statements belong to
[rosalind.info](https://rosalind.info) — each file paraphrases Given/Return in
a line or two and links to the original rather than reproducing the prose.
