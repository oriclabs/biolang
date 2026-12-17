#!/usr/bin/env nextflow

/*
 * Trimmed from nextflow-io/rnaseq-nf main.nf (Apache-2.0): parameters,
 * one include and a short workflow block. See README.md.
 */

params.reads = null
params.transcriptome = null
params.multiqc = "${projectDir}/multiqc"

include { FASTQC } from './modules/fastqc'

workflow {
    read_pairs_ch = channel.fromFilePairs(params.reads, checkIfExists: true, flat: true)
    FASTQC(read_pairs_ch)
}
