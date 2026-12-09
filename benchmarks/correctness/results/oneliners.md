# One-liner correctness

48 cases. Values are compared as JSON: floats to 1e-9, integers and strings exactly.

`DIFFER` marks a known convention difference, recorded on purpose; such a case fails if it ever starts agreeing.

| Case | Category | BioLang | Python | R | vs Py | vs R | python SDK | vs | r SDK | vs |
|---|---|---|---|---|---|---|---|---|---|---|
| gc_content_even | bio | `0.5` | `0.5` | `0.5` | PASS | PASS | `0.5` | PASS | `0.5` | PASS |
| gc_content_gc_rich | bio | `1.0` | `1.0` | `1` | PASS | PASS | `1.0` | PASS | `1` | PASS |
| gc_content_at_only | bio | `0.0` | `0.0` | `0` | PASS | PASS | `0.0` | PASS | `0` | PASS |
| reverse_complement | bio | `"ACGTACGT"` | `"ACGTACGT"` | `"ACGTACGT"` | PASS | PASS | `"ACGTACGT"` | PASS | `"ACGTACGT"` | PASS |
| reverse_complement_palindrome | bio | `"GAATTC"` | `"GAATTC"` | `"GAATTC"` | PASS | PASS | `"GAATTC"` | PASS | `"GAATTC"` | PASS |
| complement | bio | `"TGCATGCA"` | `"TGCATGCA"` | `"TGCATGCA"` | PASS | PASS | `"TGCATGCA"` | PASS | `"TGCATGCA"` | PASS |
| transcribe | bio | `"ACGUACGU"` | `"ACGUACGU"` | `"ACGUACGU"` | PASS | PASS | `"ACGUACGU"` | PASS | `"ACGUACGU"` | PASS |
| translate_simple | bio | `"MAIV"` | `"MAIV"` | `"MAIV"` | PASS | PASS | `"MAIV"` | PASS | `"MAIV"` | PASS |
| translate_start | bio | `"MF"` | `"MF"` | `"MF"` | PASS | PASS | `"MF"` | PASS | `"MF"` | PASS |
| seq_len | bio | `10` | `10` | `10` | PASS | PASS | `10` | PASS | `10` | PASS |
| hamming_zero | bio | `0` | `0` | `0` | PASS | PASS | `0` | PASS | `0` | PASS |
| hamming_three | bio | `7` | `7` | `7` | PASS | PASS | `7` | PASS | `7` | PASS |
| edit_distance_classic | bio | `3` | `3` | `3` | PASS | PASS | `3` | PASS | `3` | PASS |
| edit_distance_identical | bio | `0` | `0` | `0` | PASS | PASS | `0` | PASS | `0` | PASS |
| edit_distance_empty | bio | `3` | `3` | `3` | PASS | PASS | `3` | PASS | `3` | PASS |
| melting_temp_wallace | bio | `36.0` | `36` | - | PASS | SKIP | `36.0` | PASS | - | SKIP |
| mean_ints | stats | `2.5` | `2.5` | `2.5` | PASS | PASS | `2.5` | PASS | `2.5` | PASS |
| mean_negative | stats | `0.0` | `0` | `0` | PASS | PASS | `0.0` | PASS | `0` | PASS |
| median_odd | stats | `2.0` | `2` | `2` | PASS | PASS | `2.0` | PASS | `2` | PASS |
| median_even | stats | `2.5` | `2.5` | `2.5` | PASS | PASS | `2.5` | PASS | `2.5` | PASS |
| stdev_sample | stats | `2.138089935` | `2.138089935` | `2.138089935` | PASS | PASS | `2.138089935` | PASS | `2.138089935` | PASS |
| variance_sample | stats | `4.571428571` | `4.571428571` | `4.571428571` | PASS | PASS | `4.571428571` | PASS | `4.571428571` | PASS |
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

vs Python: 48 passed, 0 failed

vs R: 47 passed, 0 failed, 1 skipped

python SDK: 48 passed, 0 failed

r SDK: 47 passed, 0 failed
