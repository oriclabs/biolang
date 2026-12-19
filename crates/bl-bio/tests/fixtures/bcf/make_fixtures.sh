#!/bin/sh
# BCF files written by bcftools 1.25, with the records bcftools view prints
# for each (no header). edge.vcf holds the cases a reader can get wrong:
# multi-allelic sites, phased and haploid genotypes, missing values and whole
# missing samples, flags, a list of 20 values (a length past 14 is stored
# apart), a 32-bit integer, floats written with %g. small.vcf is a real
# file's first records.
set -e
for n in edge small; do
  bcftools view -Ob -o $n.bcf $n.vcf
  bcftools view -H $n.bcf > $n.expected.vcf
done
bcftools view -Ou -o edge.uncompressed.bcf edge.vcf
