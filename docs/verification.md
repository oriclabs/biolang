# How BioLang is checked

Three kinds of evidence: published answers, agreement with the tools people already use, and measured speed.

## Verified against Rosalind

[Rosalind](https://rosalind.info) is the bioinformatics problem set used in teaching
worldwide. These problems are not mine to choose, and the answers are not mine to mark: every
solution is asserted against the official answer and re-run on each commit — natively, and
again through the same WebAssembly build the website serves.

| Track | Covered | |
|---|---|---|
| [Armory](https://biolang.dev/docs/examples/rosalind-armory.html) | **15 / 15** | complete |
| [Algorithmic Heights](https://biolang.dev/docs/examples/rosalind-algorithmic-heights.html) | **34 / 34** | complete |
| [Stronghold](https://biolang.dev/docs/examples/rosalind-stronghold.html) | **105 / 105** | complete |
| [Textbook Track](https://biolang.dev/docs/examples/rosalind-textbook.html) | **124 / 124** | complete |

**278 problems; 274 are checked on every commit.** The other four reach out to NCBI or UniProt, so
they run in a separate advisory job rather than gating the build on a remote service being
up. All four tracks are complete.

Writing them is also what surfaced most of the language fixes in recent releases: `{}`
parsing as a block rather than an empty map, quadratic `push` and `unique`, and an
alignment builtin that could not reach a substitution matrix.

Solutions are MIT. Problem statements belong to rosalind.info — each example paraphrases
Given/Return in a line or two and links to the original rather than reproducing it.

## Checked against BioPython and Bioconductor

Rosalind answers the question "is this right against a published answer". The other half is
whether it agrees with the tools people already use. [`benchmarks/correctness/`](../benchmarks/correctness)
holds 18 tasks — GC content, k-mer counts, VCF filtering, reverse complement, translation,
group-by aggregation, GFF feature counts, sequence stats, interval merges — each written three
times, in BioLang, in Python with BioPython, and in R with Bioconductor. All three emit JSON and
a recursive comparator checks them: floats to 1e-6, integers and strings exactly.

Nine run on generated data; the [other nine](../benchmarks/correctness/real_world) use real genomes
and variant sets from NCBI, ClinVar and ENCODE, which is where the awkward cases live —
non-standard bases, multi-allelic variants, overlapping bacterial genes.

```bash
cd benchmarks/correctness && ./validate.sh          # generated data
python download_real_data.py && ./validate_real.sh  # real data (~25 MB)
```

Agreement is strong evidence, not proof: it adopts BioPython's and Bioconductor's conventions as
the reference, and a shared misreading of a format would stay invisible to it.

## Benchmarks

Benchmarked against Python (BioPython) and R (Bioconductor) on 32 bioinformatics tasks using real-world data (NCBI, UniProt, ClinVar, ENCODE). Correctness validated on both synthetic and real biological data (E. coli K-12, S. cerevisiae, ClinVar) with 9-task three-way comparison.

| Task | BioLang | Python | Speedup |
|---|---|---|---|
| FASTA Parse (30 KB) | 0.002s | 0.153s | **76.5x** |
| ENCODE Peak Overlap | 0.154s | 2.614s | **17.0x** |
| E. coli Genome Stats | 0.010s | 0.164s | **16.4x** |
| Protein K-mers | 0.011s | 0.154s | **14.0x** |
| GC Content (51 MB) | 0.125s | 0.721s | **5.8x** |
| K-mer Counting (21-mers) | 6.119s | 19.908s | **3.3x** |

Linux (WSL2), Intel i9-12900K. Python wins on VCF/CSV text parsing (optimized C extensions). BioLang scripts average **50-70% fewer lines** of code.

Read from `benchmarks/results/latest/linux/scores.yaml`, which the suite writes
and which the file itself names as the single source for this table. The
figures published here had been stale since before v1.1.0 and understated the
measured result by two to three times.

See the [full benchmark results](https://biolang.dev/benchmarks.html) for all 32 tasks across Linux and Windows, methodology, and correctness validation. Raw data and reproducible scripts in [`benchmarks/`](benchmarks/).

---

[Back to the README](../README.md)
