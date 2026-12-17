# Nextflow fixtures

Test input for `nf_parse` and `nf_to_bl` (crates/bl-runtime/src/nf_parse.rs).

- `modules/fastqc/main.nf` is the FASTQC process from
  [nextflow-io/rnaseq-nf](https://github.com/nextflow-io/rnaseq-nf)
  (`modules/fastqc/main.nf`), unchanged.
- `main.nf` is cut down from that repository's `main.nf`: its parameters,
  an `include` of the FASTQC module, and a two-line workflow block.

rnaseq-nf is Copyright the Nextflow authors (Seqera Labs) and licensed under
the Apache License, Version 2.0: http://www.apache.org/licenses/LICENSE-2.0
