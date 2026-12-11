# Rosalind — Bioinformatics Textbook Track

Not a course companion.

The [Textbook Track](https://rosalind.info/problems/list-view/?location=bioinformatics-textbook-track)
follows Compeau and Pevzner's *Bioinformatics Algorithms*. Its 124 problems
exist so that students implement the algorithms themselves — Viterbi, the Gibbs
sampler, Burrows-Wheeler, cyclopeptide sequencing. Handing in
`de_bruijn_graph(reads)` would answer the question and teach nothing.

**If you are taking that course, write these yourself.** The answers exist
because the track is a good external test of the language, not to be handed in.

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

## What it shows

The Textbook Track is the recognised curriculum for bioinformatics algorithms.
Checking its canonical algorithms against BioLang's builtin list is a fair,
externally-defined measure of how much of that curriculum the language already
covers. Sampling twenty of them:

| Algorithm | BioLang |
|---|---|
| Pattern counting, frequent words | `find_motif`, `kmers`, `kmer_count` |
| Reverse complement, Hamming distance | `reverse_complement`, `hamming_distance` |
| k-mer encoding, frequency arrays | `kmer_encode`, `kmer_decode`, `kmer_spectrum` |
| k-mer composition, De Bruijn graphs | `kmers`, `de_bruijn_graph` |
| Translation | `translate` |
| Global, local and edit-distance alignment | `align`, `edit_distance` |
| UPGMA, neighbour joining | `phylo_tree` |
| Lloyd k-means, hierarchical clustering | `kmeans`, `knn_graph`, `leiden_graph` |
| **Suffix arrays** | **none** |
| **Burrows-Wheeler transform** | **none** |
| **HMMs and Viterbi** | **none** |

**17 of 20 already exist as builtins.** The three that do not are a roadmap
derived from an outside standard rather than from opinion: suffix arrays,
Burrows-Wheeler, and hidden Markov models.

## Coverage

All 124, each asserted against the official answer: BA1 to BA11, from pattern
finding through peptide sequencing, assembly graphs, alignment, genome
rearrangement, phylogeny, clustering and suffix structures to hidden Markov
models and spectrum graphs.

## One finding worth keeping

`BA1B` asks for the most frequent k-mers. The obvious call is `kmer_count()`,
and it gives the wrong answer — it tallies **canonical** k-mers, pooling each
with its reverse complement, so `GCAT` and `ATGC` are reported as a single
count of 4 rather than 3 and 1. That is the right default for genomics, where
the strand is often unknown, and the wrong one here.

The example counts raw windows from `kmers()` instead and says why. It is the
kind of mismatch a showcase is useful for surfacing.

## Running it

With the solutions copied into `examples/` (as CI does):

```sh
bl run packs/rosalind-textbook/examples/ba1a.bl   # one problem
bl test packs/rosalind-textbook                   # check every answer
node scripts/run-pack-answers.mjs --check --hermetic   # every pack, one line per problem
```

## Licensing

Solutions are MIT, like the rest of BioLang. Problem statements belong to
[rosalind.info](https://rosalind.info) — each file paraphrases Given/Return in
a line or two and links to the original rather than reproducing the prose.
