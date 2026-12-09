# One-liner correctness

94 cases. Values are compared as JSON: floats to 1e-9, integers and strings exactly.

`DIFFER` marks a known convention difference, recorded on purpose; such a case fails if it ever starts agreeing.

| Case | Category | BioLang | Python | R | vs Py | vs R | python SDK | vs | r SDK | vs |
|---|---|---|---|---|---|---|---|---|---|---|
| gc_content_even | bio | `0.5` | `0.5` | `0.5` | PASS | PASS | `0.5` | PASS | `0.5` | PASS |
| gc_content_gc_rich | bio | `1.0` | `1.0` | `1` | PASS | PASS | `1.0` | PASS | `1` | PASS |
| gc_content_at_only | bio | `0.0` | `0.0` | `0` | PASS | PASS | `0.0` | PASS | `0` | PASS |
| reverse_complement | bio | `"TCAGCGGCCCATTACAATGGCCAT"` | `"TCAGCGGCCCATTACAATGGCCAT"` | `"TCAGCGGCCCATTACAATGGCCAT"` | PASS | PASS | `"TCAGCGGCCCATTACAATGGCCAT"` | PASS | `"TCAGCGGCCCATTACAATGGCCAT"` | PASS |
| reverse_complement_palindrome | bio | `"GAATTC"` | `"GAATTC"` | `"GAATTC"` | PASS | PASS | `"GAATTC"` | PASS | `"GAATTC"` | PASS |
| complement | bio | `"TACCGGTAACATTACCCGGCGACT"` | `"TACCGGTAACATTACCCGGCGACT"` | `"TACCGGTAACATTACCCGGCGACT"` | PASS | PASS | `"TACCGGTAACATTACCCGGCGACT"` | PASS | `"TACCGGTAACATTACCCGGCGACT"` | PASS |
| transcribe | bio | `"AUGGCCAUUGUAAUGGGCCGCUGA"` | `"AUGGCCAUUGUAAUGGGCCGCUGA"` | `"AUGGCCAUUGUAAUGGGCCGCUGA"` | PASS | PASS | `"AUGGCCAUUGUAAUGGGCCGCUGA"` | PASS | `"AUGGCCAUUGUAAUGGGCCGCUGA"` | PASS |
| translate_simple | bio | `"MAIV"` | `"MAIV"` | `"MAIV"` | PASS | PASS | `"MAIV"` | PASS | `"MAIV"` | PASS |
| translate_start | bio | `"MF"` | `"MF"` | `"MF"` | PASS | PASS | `"MF"` | PASS | `"MF"` | PASS |
| seq_len | bio | `10` | `10` | `10` | PASS | PASS | `10` | PASS | `10` | PASS |
| gc_content_gene | bio | `0.5416666666666666` | `0.5416666666666666` | `0.5416666666667` | PASS | PASS | `0.5416666666666666` | PASS | `0.5416666666667` | PASS |
| gc_content_ambiguous | bio | `1.0` | `1.0` | `1` | PASS | PASS | `1.0` | PASS | `1` | PASS |
| subseq | bio | `"ATGGCC"` | `"ATGGCC"` | `"ATGGCC"` | PASS | PASS | `"ATGGCC"` | PASS | `"ATGGCC"` | PASS |
| base_count | bio | `8` | `8` | `8` | PASS | PASS | `8` | PASS | `8` | PASS |
| translate_gene | bio | `"MAIVMGR"` | `"MAIVMGR"` | `"MAIVMGR"` | PASS | PASS | `"MAIVMGR"` | PASS | `"MAIVMGR"` | PASS |
| find_motif | bio | `[0, 12]` | `[0, 12]` | `[0, 12]` | PASS | PASS | `[0, 12]` | PASS | `[0, 12]` | PASS |
| gc_skew | bio | `0.23076923076923078` | `0.23076923076923078` | `0.2307692307692` | PASS | PASS | `0.23076923076923078` | PASS | `0.2307692307692` | PASS |
| codon_count | bio | `2` | `2` | `2` | PASS | PASS | `2` | PASS | `2` | PASS |
| mean_phred | bio | `21.0` | `21` | `21` | PASS | PASS | `21.0` | PASS | `21` | PASS |
| min_phred | bio | `2` | `2` | `2` | PASS | PASS | `2` | PASS | `2` | PASS |
| consensus | bio | `"ACGT"` | `"ACGT"` | `"ACGT"` | PASS | PASS | `"ACGT"` | PASS | `"ACGT"` | PASS |
| iupac_match | bio | `true` | `true` | `true` | PASS | PASS | `true` | PASS | `true` | PASS |
| iupac_mismatch | bio | `false` | `false` | `false` | PASS | PASS | `false` | PASS | `false` | PASS |
| motif_count_iupac | bio | `3` | `3` | `3` | PASS | PASS | `3` | PASS | `3` | PASS |
| melting_temp_gc | bio | `50.402902` | `50.402902` | - | PASS | SKIP | `50.402902` | PASS | - | SKIP |
| align_global | bio | `-1` | `-1.0` | `-1` | PASS | PASS | `-1` | PASS | `-1` | PASS |
| align_global_gapped | bio | `22` | `22.0` | `22` | PASS | PASS | `22` | PASS | `22` | PASS |
| max_phred | bio | `40` | `40` | `40` | PASS | PASS | `40` | PASS | `40` | PASS |
| kmer_count_canonical | bio | `2` | `2` | `2` | PASS | PASS | `2` | PASS | `2` | PASS |
| fasta_records | files | `4` | `4` | `4` | PASS | PASS | `4` | PASS | `4` | PASS |
| fasta_total_length | files | `4385` | `4385` | `4385` | PASS | PASS | `4385` | PASS | `4385` | PASS |
| fasta_first_gc | files | `0.5004205214465938` | `0.5004205214465938` | `0.5004205214466` | PASS | PASS | `0.5004205214465938` | PASS | `0.5004205214466` | PASS |
| fastq_records | files | `8` | `8` | `8` | PASS | PASS | `8` | PASS | `8` | PASS |
| fastq_first_mean_phred | files | `32.76923076923077` | `32.76923076923077` | `32.769230769231` | PASS | PASS | `32.76923076923077` | PASS | `32.769230769231` | PASS |
| bed_total_width | files | `52000` | `52000` | `52000` | PASS | PASS | `52000` | PASS | `52000` | PASS |
| bed_overlapping | files | `7` | `7` | `7` | PASS | PASS | `7` | PASS | `7` | PASS |
| vcf_records | files | `12` | `12` | `12` | PASS | PASS | `12` | PASS | `12` | PASS |
| vcf_snps | files | `9` | `9` | `9` | PASS | PASS | `9` | PASS | `9` | PASS |
| gff_genes | files | `6` | `6` | `6` | PASS | PASS | `6` | PASS | `6` | PASS |
| gff_exon_length | files | `4542` | `4542` | `4542` | PASS | PASS | `4542` | PASS | `4542` | PASS |
| hamming_zero | bio | `0` | `0` | `0` | PASS | PASS | `0` | PASS | `0` | PASS |
| hamming_three | bio | `7` | `7` | `7` | PASS | PASS | `7` | PASS | `7` | PASS |
| edit_distance_classic | bio | `3` | `3` | `3` | PASS | PASS | `3` | PASS | `3` | PASS |
| edit_distance_identical | bio | `0` | `0` | `0` | PASS | PASS | `0` | PASS | `0` | PASS |
| edit_distance_empty | bio | `3` | `3` | `3` | PASS | PASS | `3` | PASS | `3` | PASS |
| melting_temp_wallace | bio | `36.0` | `36.0` | - | PASS | SKIP | `36.0` | PASS | - | SKIP |
| mean_ints | stats | `2.5` | `2.5` | `2.5` | PASS | PASS | `2.5` | PASS | `2.5` | PASS |
| mean_negative | stats | `0.0` | `0` | `0` | PASS | PASS | `0.0` | PASS | `0` | PASS |
| median_odd | stats | `2.0` | `2` | `2` | PASS | PASS | `2.0` | PASS | `2` | PASS |
| median_even | stats | `2.5` | `2.5` | `2.5` | PASS | PASS | `2.5` | PASS | `2.5` | PASS |
| stdev_sample | stats | `2.138089935` | `2.138089935` | `2.138089935` | PASS | PASS | `2.138089935` | PASS | `2.138089935` | PASS |
| variance_sample | stats | `4.571428571` | `4.571428571` | `4.571428571` | PASS | PASS | `4.571428571` | PASS | `4.571428571` | PASS |
| ttest_welch | stats | `0.001255678311914527` | `0.0012556783119145821` | `0.001255678311915` | PASS | PASS | `0.001255678311914527` | PASS | `0.001255678311915` | PASS |
| mann_whitney | stats | `0.007936507936507936` | `0.007936507936507936` | `0.007936507936508` | PASS | PASS | `0.007936507936507936` | PASS | `0.007936507936508` | PASS |
| chi_square_fit | stats | `0.054113766222821574` | `0.05411376622282158` | `0.05411376622282` | PASS | PASS | `0.054113766222821574` | PASS | `0.05411376622282` | PASS |
| fisher_exact | stats | `0.03496503496503493` | `0.034965034965034975` | `0.03496503496503` | PASS | PASS | `0.03496503496503493` | PASS | `0.03496503496503` | PASS |
| pearson | stats | `0.9991551336721894` | `0.9991551336721898` | `0.9991551336722` | PASS | PASS | `0.9991551336721894` | PASS | `0.9991551336722` | PASS |
| spearman_rho | stats | `0.8207826816681233` | `0.8207826816681233` | `0.8207826816681` | PASS | PASS | `0.8207826816681233` | PASS | `0.8207826816681` | PASS |
| spearman_p | stats | `0.08858700531354044` | `0.08858700531354384` | `0.08858700531354` | PASS | PASS | `0.08858700531354044` | PASS | `0.08858700531354` | PASS |
| kendall_tau | stats | `0.7378647873726218` | `0.7378647873726218` | `0.7378647873726` | PASS | PASS | `0.7378647873726218` | PASS | `0.7378647873726` | PASS |
| kendall_p | stats | `0.07697417298126316` | `0.07697417298126674` | `0.07697417298127` | PASS | PASS | `0.07697417298126316` | PASS | `0.07697417298126` | PASS |
| p_adjust_bh | stats | `[0.049999999999999996, 0.049999999999999996, 0.0499999999999...` | `[0.05, 0.05, 0.05, 0.05, 0.05]` | `[0.05, 0.05, 0.05, 0.05, 0.05]` | PASS | PASS | `[0.049999999999999996, 0.049999999999999996, 0.0499999999999...` | PASS | `[0.05, 0.05, 0.05, 0.05, 0.05]` | PASS |
| quantile_q1 | stats | `3.25` | `3.25` | `3.25` | PASS | PASS | `3.25` | PASS | `3.25` | PASS |
| ks_two_sample | stats | `0.873015873015873` | `0.873015873015873` | `0.8730158730159` | PASS | PASS | `0.873015873015873` | PASS | `0.8730158730159` | PASS |
| kruskal_wallis | stats | `0.027323722447292562` | `0.02732372244729252` | `0.02732372244729` | PASS | PASS | `0.027323722447292562` | PASS | `0.02732372244729` | PASS |
| anova_oneway | stats | `0.000927987551015752` | `0.0009279875510157005` | `0.0009279875510157` | PASS | PASS | `0.000927987551015752` | PASS | `0.0009279875510158` | PASS |
| hardy_weinberg | stats | `0.6339386838813608` | `0.6339386838813456` | `0.6339386838813` | PASS | PASS | `0.6339386838813608` | PASS | `0.6339386838814` | PASS |
| tpm | stats | `[153846.15384615384, 615384.6153846154, 230769.23076923078]` | `[153846.15384615384, 615384.6153846154, 230769.23076923075]` | `[153846.15384615384, 615384.6153846154, 230769.23076923075]` | PASS | PASS | `[153846.15384615384, 615384.6153846154, 230769.23076923078]` | PASS | `[153846.15384615384, 615384.6153846154, 230769.23076923078]` | PASS |
| sum_floats | math | `7.0` | `7.0` | `7` | PASS | PASS | `7.0` | PASS | `7` | PASS |
| min_list | math | `2.0` | `2` | `2` | PASS | PASS | `2.0` | PASS | `2` | PASS |
| max_list | math | `9.0` | `9` | `9` | PASS | PASS | `9.0` | PASS | `9` | PASS |
| abs_negative | math | `7.5` | `7.5` | `7.5` | PASS | PASS | `7.5` | PASS | `7.5` | PASS |
| sqrt_two | math | `1.414213562` | `1.414213562` | `1.414213562` | PASS | PASS | `1.414213562` | PASS | `1.414213562` | PASS |
| log_natural | math | `2.302585093` | `2.302585093` | `2.302585093` | PASS | PASS | `2.302585093` | PASS | `2.302585093` | PASS |
| pow_int | math | `1024.0` | `1024` | `1024` | PASS | PASS | `1024.0` | PASS | `1024` | PASS |
| round_half_tie | math | `3.0` | `2` | `2` | DIFFER | DIFFER | `3.0` | DIFFER | `3` | DIFFER |
| round_binary_repr | math | `2.68` | `2.67` | `2.67` | DIFFER | DIFFER | `2.68` | DIFFER | `2.68` | DIFFER |
| floor_value | math | `3` | `3` | `3` | PASS | PASS | `3` | PASS | `3` | PASS |
| ceil_value | math | `4` | `4` | `4` | PASS | PASS | `4` | PASS | `4` | PASS |
| upper_case | string | `"ACGT"` | `"ACGT"` | `"ACGT"` | PASS | PASS | `"ACGT"` | PASS | `"ACGT"` | PASS |
| lower_case | string | `"acgt"` | `"acgt"` | `"acgt"` | PASS | PASS | `"acgt"` | PASS | `"acgt"` | PASS |
| trim_spaces | string | `"hello"` | `"hello"` | `"hello"` | PASS | PASS | `"hello"` | PASS | `"hello"` | PASS |
| substr_mid | string | `"CDE"` | `"CDE"` | `"CDE"` | PASS | PASS | `"CDE"` | PASS | `"CDE"` | PASS |
| starts_with_true | string | `true` | `true` | `true` | PASS | PASS | `true` | PASS | `true` | PASS |
| contains_substr | string | `true` | `true` | `true` | PASS | PASS | `true` | PASS | `true` | PASS |
| split_count | string | `4` | `4` | `4` | PASS | PASS | `4` | PASS | `4` | PASS |
| join_strings | string | `"a-b-c"` | `"a-b-c"` | `"a-b-c"` | PASS | PASS | `"a-b-c"` | PASS | `"a-b-c"` | PASS |
| replace_all | string | `"bonono"` | `"bonono"` | `"bonono"` | PASS | PASS | `"bonono"` | PASS | `"bonono"` | PASS |
| list_len | list | `5` | `5` | `5` | PASS | PASS | `5` | PASS | `5` | PASS |
| list_sorted | list | `[1, 2, 3]` | `[1, 2, 3]` | `[1, 2, 3]` | PASS | PASS | `[1, 2, 3]` | PASS | `[1, 2, 3]` | PASS |
| list_reversed | list | `[3, 2, 1]` | `[3, 2, 1]` | `[3, 2, 1]` | PASS | PASS | `[3, 2, 1]` | PASS | `[3, 2, 1]` | PASS |
| list_unique | list | `3` | `3` | `3` | PASS | PASS | `3` | PASS | `3` | PASS |
| kmers_count | kmer | `6` | `6` | `6` | PASS | PASS | `6` | PASS | `6` | PASS |
| kmer_distinct_count | kmer | `1` | `1` | `1` | PASS | PASS | `1` | PASS | `1` | PASS |

vs Python: 94 passed, 0 failed

vs R: 92 passed, 0 failed, 2 skipped

python SDK: 94 passed, 0 failed

r SDK: 92 passed, 0 failed
