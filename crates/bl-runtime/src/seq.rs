//! Core sequence builtins — WASM-safe (no filesystem or network deps).
//!
//! These provide `transcribe`, `translate`, `gc_content`, `complement`,
//! `reverse_complement`, `base_counts`, `dna`, `rna`, `protein`, `subseq`,
//! `find_motif`, `kmers`, `find_orfs`, `seq_len`, `codon_usage`, `tm`,
//! `validate_seq`, `ani`, `containment`, `dereplicate`, `enrichment_score`,
//! `gsea_score`, `resolve`, `blast`, `diff_table`, `qc_report`,
//! `primer_design`, `liftover`, `clinvar_lookup`, `gnomad_freq`,
//! `go_enrichment`, `fetch_sra`, `blast_remote`, `scan_bio`, and `read_pdf`.
//!
//! All logic delegates to `bio_core::seq_ops` — pure string transforms.
//! `resolve` uses the fetch hook for WASM-safe HTTP.

use bl_core::bio_core::number_order::NumberOrder;
use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::RecordMap;
use bl_core::value::{Arity, BioSequence, Table, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

pub fn seq_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("dna", Arity::Exact(1)),
        ("rna", Arity::Exact(1)),
        ("protein", Arity::Exact(1)),
        ("transcribe", Arity::Exact(1)),
        ("translate", Arity::Range(1, 2)),
        ("reverse_complement", Arity::Exact(1)),
        ("complement", Arity::Exact(1)),
        ("gc_content", Arity::Range(1, 2)),
        ("base_counts", Arity::Exact(1)),
        ("subseq", Arity::Range(2, 3)),
        ("find_motif", Arity::Exact(2)),
        ("kmers", Arity::Exact(2)),
        ("find_orfs", Arity::Range(1, 2)),
        ("seq_len", Arity::Exact(1)),
        ("codon_usage", Arity::Exact(1)),
        ("tm", Arity::Range(1, 2)),
        ("validate_seq", Arity::Exact(1)),
        ("ani", Arity::Exact(2)),
        ("containment", Arity::Exact(2)),
        ("dereplicate", Arity::Exact(2)),
        ("enrichment_score", Arity::Exact(2)),
        ("gsea_score", Arity::Exact(2)),
        ("resolve", Arity::Range(1, 2)),
        ("blast", Arity::Range(1, 2)),
        ("diff_table", Arity::Range(2, 3)),
        ("qc_report", Arity::Exact(1)),
        ("primer_design", Arity::Range(3, 4)),
        ("liftover", Arity::Range(3, 5)),
        ("clinvar_lookup", Arity::Exact(1)),
        ("gnomad_freq", Arity::Exact(1)),
        ("go_enrichment", Arity::Range(1, 2)),
        ("fetch_sra", Arity::Exact(1)),
        ("blast_remote", Arity::Range(1, 2)),
        ("scan_bio", Arity::Exact(1)),
        ("read_pdf", Arity::Exact(1)),
        ("cite", Arity::Range(1, 2)),
        ("find_pattern", Arity::Range(2, 3)),
        ("kmer_index", Arity::Exact(2)),
        ("windows", Arity::Range(2, 3)),
        ("gc_skew", Arity::Range(1, 2)),
        ("restriction_sites", Arity::Exact(2)),
        ("align", Arity::Range(2, 8)),
        // Pure string distances. They also exist in bl-bio's compatibility
        // layer, but that crate is native-only, which left the browser build
        // without two primitives that need nothing native.
        ("hamming_distance", Arity::Exact(2)),
        ("edit_distance", Arity::Exact(2)),
        ("score_matrix", Arity::Exact(1)),
        ("entropy", Arity::Range(1, 3)),
        ("iupac_match", Arity::Exact(2)),
        // Section 5: Advanced genomic/sequence primitives
        ("six_frame_translate", Arity::Exact(1)),
        ("cpg_islands", Arity::Range(1, 4)),
        ("splice_sites", Arity::Exact(1)),
        ("genomic_bins", Arity::Exact(2)),
        ("tile_genome", Arity::Range(2, 3)),
        ("extend_interval", Arity::Exact(3)),
        ("flank", Arity::Range(2, 3)),
        ("center_interval", Arity::Exact(1)),
    ]
}

pub fn is_seq_builtin(name: &str) -> bool {
    matches!(
        name,
        "dna"
            | "rna"
            | "protein"
            | "transcribe"
            | "translate"
            | "reverse_complement"
            | "complement"
            | "gc_content"
            | "base_counts"
            | "subseq"
            | "find_motif"
            | "kmers"
            | "find_orfs"
            | "seq_len"
            | "codon_usage"
            | "tm"
            | "validate_seq"
            | "ani"
            | "containment"
            | "dereplicate"
            | "enrichment_score"
            | "gsea_score"
            | "resolve"
            | "blast"
            | "diff_table"
            | "qc_report"
            | "primer_design"
            | "liftover"
            | "clinvar_lookup"
            | "gnomad_freq"
            | "go_enrichment"
            | "fetch_sra"
            | "blast_remote"
            | "scan_bio"
            | "read_pdf"
            | "cite"
            | "find_pattern"
            | "kmer_index"
            | "windows"
            | "gc_skew"
            | "restriction_sites"
            | "align"
            | "hamming_distance"
            | "edit_distance"
            | "score_matrix"
            | "entropy"
            | "iupac_match"
            // Section 5: Advanced genomic/sequence primitives
            | "six_frame_translate"
            | "cpg_islands"
            | "splice_sites"
            | "genomic_bins"
            | "tile_genome"
            | "extend_interval"
            | "flank"
            | "center_interval"
    )
}

pub fn call_seq_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "dna" => {
            let s = require_str(&args[0], "dna")?;
            validate_dna(&s)?;
            Ok(Value::DNA(BioSequence {
                data: s.to_uppercase(),
            }))
        }
        "rna" => {
            let s = require_str(&args[0], "rna")?;
            validate_rna(&s)?;
            Ok(Value::RNA(BioSequence {
                data: s.to_uppercase(),
            }))
        }
        "protein" => {
            let s = require_str(&args[0], "protein")?;
            validate_protein(&s)?;
            Ok(Value::Protein(BioSequence {
                data: s.to_uppercase(),
            }))
        }
        "transcribe" => {
            let seq = require_dna(&args[0], "transcribe")?;
            Ok(Value::RNA(BioSequence {
                data: bl_core::bio_core::seq_ops::transcribe(&seq.data),
            }))
        }
        "translate" => {
            require_rna_or_dna(&args[0], "translate")?;
            let seq_data = match &args[0] {
                Value::DNA(s) => &s.data,
                Value::RNA(s) => &s.data,
                _ => unreachable!(),
            };
            builtin_translate(seq_data, args.get(1))
        }
        "reverse_complement" => match &args[0] {
            Value::DNA(seq) => Ok(Value::DNA(BioSequence {
                data: bl_core::bio_core::seq_ops::reverse_complement_dna(&seq.data),
            })),
            Value::RNA(seq) => Ok(Value::RNA(BioSequence {
                data: bl_core::bio_core::seq_ops::reverse_complement_rna(&seq.data),
            })),
            other => Err(BioLangError::type_error(
                format!(
                    "reverse_complement() requires DNA or RNA, got {}",
                    other.type_of()
                ),
                None,
            )),
        },
        "complement" => match &args[0] {
            Value::DNA(seq) => Ok(Value::DNA(BioSequence {
                data: bl_core::bio_core::seq_ops::complement_dna(&seq.data),
            })),
            Value::RNA(seq) => Ok(Value::RNA(BioSequence {
                data: bl_core::bio_core::seq_ops::complement_rna(&seq.data),
            })),
            other => Err(BioLangError::type_error(
                format!("complement() requires DNA or RNA, got {}", other.type_of()),
                None,
            )),
        },
        // Of every sequence in a list, such as a column of a table.
        "gc_content" if matches!(args[0], Value::List(_)) => {
            let Value::List(column) = &args[0] else {
                unreachable!("matched above")
            };
            let mut values = bl_core::memory::list(column.len())?;
            for (i, seq) in column.iter().enumerate() {
                values.push(match seq {
                    Value::Nil => Value::Nil,
                    Value::DNA(seq) | Value::RNA(seq) => {
                        Value::Float(bl_core::gc::gc_content_with(&seq.data, args.get(1))?)
                    }
                    other => {
                        return Err(BioLangError::type_error(
                            format!(
                                "gc_content(): item {i} is {}, not DNA or RNA",
                                other.type_of()
                            ),
                            None,
                        ))
                    }
                });
            }
            Ok(Value::List(values.into()))
        }
        "gc_content" => {
            let seq = require_nucleic(&args[0], "gc_content")?;
            Ok(Value::Float(bl_core::gc::gc_content_with(
                &seq.data,
                args.get(1),
            )?))
        }
        "base_counts" => builtin_base_counts(&args[0]),
        "subseq" => {
            let seq_val = &args[0];
            let start = require_int(&args[1], "subseq")?;
            let data = get_seq_data(seq_val, "subseq")?;

            let end = if args.len() > 2 {
                require_int(&args[2], "subseq")?
            } else {
                data.len() as i64
            };

            // Checked as signed numbers, so a negative start is shown as given
            // rather than as the huge number it wraps to.
            let len = data.len() as i64;
            if start < 0 || end < 0 || start > len || end > len || start > end {
                return Err(BioLangError::runtime(
                    ErrorKind::IndexOutOfBounds,
                    format!(
                        "subseq({start}, {end}) out of bounds for sequence of length {}",
                        data.len()
                    ),
                    None,
                ));
            }

            let sub = &data[start as usize..end as usize];
            match seq_val {
                Value::DNA(_) => Ok(Value::DNA(BioSequence {
                    data: sub.to_string(),
                })),
                Value::RNA(_) => Ok(Value::RNA(BioSequence {
                    data: sub.to_string(),
                })),
                Value::Protein(_) => Ok(Value::Protein(BioSequence {
                    data: sub.to_string(),
                })),
                _ => unreachable!(),
            }
        }
        "find_motif" => {
            let seq = get_seq_data_or_str(&args[0], "find_motif")?;
            let motif = get_seq_data_or_str(&args[1], "find_motif")?;
            let positions = bl_core::bio_core::seq_ops::find_motif(&seq, &motif);
            Ok(Value::List(
                positions
                    .into_iter()
                    .map(|p| Value::Int(p as i64))
                    .collect::<Vec<_>>()
                    .into(),
            ))
        }
        "kmers" => {
            let seq = get_seq_data(&args[0], "kmers")?;
            let k = require_int(&args[1], "kmers")?;
            if k < 1 {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("kmers() k must be at least 1, got {k}"),
                    None,
                ));
            }
            let k = k as usize;
            let count = (seq.len() + 1).saturating_sub(k);
            bl_core::memory::ensure(
                count.saturating_mul(std::mem::size_of::<&str>()),
                &format!("kmers(): a list of {count} k-mers"),
            )?;
            let result = bl_core::bio_core::seq_ops::kmers(&seq, k);
            let kmers = result.into_iter().map(|s| Value::Str(s.to_string()));
            Ok(Value::List(
                bl_core::memory::collect(kmers, "the list of k-mers")?.into(),
            ))
        }
        "find_orfs" => {
            let seq = get_seq_data(&args[0], "find_orfs")?;
            let min_length = if args.len() > 1 {
                bl_core::bio_rows::whole_number(&args[1], "find_orfs")?
            } else {
                100
            };

            let orfs = bl_core::bio_core::seq_ops::find_orfs(&seq, min_length);
            let values: Vec<Value> = orfs
                .into_iter()
                .map(|orf| {
                    let mut fields = RecordMap::new();
                    fields.insert("start".to_string(), Value::Int(orf.start as i64));
                    fields.insert("end".to_string(), Value::Int(orf.end as i64));
                    fields.insert(
                        "length".to_string(),
                        Value::Int((orf.end - orf.start) as i64),
                    );
                    fields.insert("frame".to_string(), Value::Int(orf.frame as i64));
                    fields.insert(
                        "protein".to_string(),
                        Value::Protein(BioSequence { data: orf.protein }),
                    );
                    Value::Record((fields).into())
                })
                .collect();
            Ok(Value::List((values).into()))
        }
        "seq_len" => {
            let seq = get_seq_data(&args[0], "seq_len")?;
            Ok(Value::Int(seq.len() as i64))
        }
        "codon_usage" => {
            let seq = get_seq_data(&args[0], "codon_usage")?;
            // Sorted by codon, so the record's key order is the same every run.
            let mut usage: BTreeMap<String, i64> = BTreeMap::new();
            let bytes = seq.as_bytes();
            let mut i = 0;
            while i + 3 <= bytes.len() {
                let codon = std::str::from_utf8(&bytes[i..i + 3])
                    .unwrap_or("???")
                    .to_uppercase();
                *usage.entry(codon).or_insert(0) += 1;
                i += 3;
            }
            let mut result = RecordMap::new();
            for (codon, count) in usage {
                result.insert(codon, Value::Int(count));
            }
            Ok(Value::Record((result).into()))
        }
        "tm" => {
            // Without options it keeps the formula it has always used.
            let plain = match args.get(1) {
                None | Some(Value::Nil) => true,
                Some(Value::Record(opts)) => opts.is_empty(),
                Some(_) => false,
            };
            if !plain {
                return crate::seq_properties::tm_with_options(&args);
            }
            let seq = get_seq_data(&args[0], "tm")?;
            // Wallace rule for short oligos, nearest-neighbor approx for longer
            let len = seq.len();
            let gc = seq
                .chars()
                .filter(|c| matches!(c.to_ascii_uppercase(), 'G' | 'C'))
                .count() as f64;
            let at = seq
                .chars()
                .filter(|c| matches!(c.to_ascii_uppercase(), 'A' | 'T' | 'U'))
                .count() as f64;
            let tm = if len < 14 {
                // Wallace rule
                2.0 * at + 4.0 * gc
            } else {
                // Basic salt-adjusted: Tm = 81.5 + 16.6*log10(0.05) + 41*(GC/N) - 600/N
                81.5 + 16.6 * 0.05_f64.log10() + 41.0 * (gc / len as f64) - 600.0 / len as f64
            };
            Ok(Value::Float(tm))
        }
        // The alphabets the constructors accept: dna("ACGTR") is valid, so
        // validate_seq of it is true. A string is valid as DNA or RNA.
        "validate_seq" => {
            use bl_core::bio_core::seq_ops::{is_iupac_dna, is_iupac_protein, is_iupac_rna};
            let is_valid = match &args[0] {
                Value::DNA(seq) => is_iupac_dna(&seq.data),
                Value::RNA(seq) => is_iupac_rna(&seq.data),
                Value::Protein(seq) => is_iupac_protein(&seq.data),
                Value::Str(s) => is_iupac_dna(s) || is_iupac_rna(s),
                other => {
                    return Err(BioLangError::type_error(
                        format!(
                            "validate_seq() requires a sequence or Str, got {}",
                            other.type_of()
                        ),
                        None,
                    ))
                }
            };
            Ok(Value::Bool(is_valid))
        }
        "ani" => {
            let s1 = get_seq_data_or_str(&args[0], "ani")?;
            let s2 = get_seq_data_or_str(&args[1], "ani")?;
            let k = 21;
            if s1.len() < k || s2.len() < k {
                return Ok(Value::Float(0.0));
            }
            let set1: HashSet<&str> = (0..=s1.len() - k).map(|i| &s1[i..i + k]).collect();
            let set2: HashSet<&str> = (0..=s2.len() - k).map(|i| &s2[i..i + k]).collect();
            let intersection = set1.intersection(&set2).count() as f64;
            let union = set1.union(&set2).count() as f64;
            let jaccard = if union > 0.0 {
                intersection / union
            } else {
                0.0
            };
            Ok(Value::Float(jaccard))
        }
        "containment" => {
            let s1 = get_seq_data_or_str(&args[0], "containment")?;
            let s2 = get_seq_data_or_str(&args[1], "containment")?;
            let k = 21;
            if s1.len() < k || s2.len() < k {
                return Ok(Value::Float(0.0));
            }
            let set1: HashSet<&str> = (0..=s1.len() - k).map(|i| &s1[i..i + k]).collect();
            let set2: HashSet<&str> = (0..=s2.len() - k).map(|i| &s2[i..i + k]).collect();
            let intersection = set1.intersection(&set2).count() as f64;
            let containment = if !set1.is_empty() {
                intersection / set1.len() as f64
            } else {
                0.0
            };
            Ok(Value::Float(containment))
        }
        "dereplicate" => {
            let sequences = match &args[0] {
                Value::List(list) => list.clone(),
                other => {
                    return Err(BioLangError::type_error(
                        format!(
                            "dereplicate() requires a List of sequences, got {}",
                            other.type_of()
                        ),
                        None,
                    ))
                }
            };
            let threshold = match &args[1] {
                Value::Float(f) => *f,
                Value::Int(n) => *n as f64,
                other => {
                    return Err(BioLangError::type_error(
                        format!(
                            "dereplicate() threshold requires Float, got {}",
                            other.type_of()
                        ),
                        None,
                    ))
                }
            };

            let k = 21;
            // Pre-extract k-mer sets for each sequence
            let seq_data: Vec<String> = sequences
                .iter()
                .map(|v| get_seq_data_or_str(v, "dereplicate"))
                .collect::<Result<Vec<_>>>()?;

            let kmer_sets: Vec<HashSet<String>> = seq_data
                .iter()
                .map(|s| {
                    if s.len() < k {
                        HashSet::new()
                    } else {
                        (0..=s.len() - k).map(|i| s[i..i + k].to_string()).collect()
                    }
                })
                .collect();

            // Greedy clustering
            let mut clusters: Vec<(usize, Vec<usize>)> = Vec::new(); // (representative, members)

            for i in 0..sequences.len() {
                let mut assigned = false;
                for cluster in &mut clusters {
                    let rep = cluster.0;
                    // Compute ANI (Jaccard) between i and representative
                    let intersection = kmer_sets[i]
                        .iter()
                        .filter(|k| kmer_sets[rep].contains(k.as_str()))
                        .count() as f64;
                    let union_size = kmer_sets[i].len() + kmer_sets[rep].len()
                        - kmer_sets[i]
                            .iter()
                            .filter(|k| kmer_sets[rep].contains(k.as_str()))
                            .count();
                    let jaccard = if union_size > 0 {
                        intersection / union_size as f64
                    } else {
                        0.0
                    };
                    if jaccard >= threshold {
                        cluster.1.push(i);
                        assigned = true;
                        break;
                    }
                }
                if !assigned {
                    clusters.push((i, vec![i]));
                }
            }

            let result: Vec<Value> = clusters
                .into_iter()
                .map(|(rep, members)| {
                    let mut fields = RecordMap::new();
                    fields.insert("representative".to_string(), Value::Int(rep as i64));
                    fields.insert(
                        "members".to_string(),
                        Value::List(
                            members
                                .iter()
                                .map(|&m| Value::Int(m as i64))
                                .collect::<Vec<_>>()
                                .into(),
                        ),
                    );
                    fields.insert("size".to_string(), Value::Int(members.len() as i64));
                    Value::Record((fields).into())
                })
                .collect();
            Ok(Value::List((result).into()))
        }
        "enrichment_score" => {
            let values = match &args[0] {
                Value::Record(map) => map.clone(),
                other => {
                    return Err(BioLangError::type_error(
                        format!(
                            "enrichment_score() requires a Record of gene:value, got {}",
                            other.type_of()
                        ),
                        None,
                    ))
                }
            };
            let gene_set = match &args[1] {
                Value::List(list) => list.clone(),
                other => {
                    return Err(BioLangError::type_error(
                        format!(
                            "enrichment_score() gene_set requires a List, got {}",
                            other.type_of()
                        ),
                        None,
                    ))
                }
            };

            // Compute mean of all values
            let all_vals: Vec<f64> = values
                .values()
                .filter_map(|v| match v {
                    Value::Float(f) => Some(*f),
                    Value::Int(n) => Some(*n as f64),
                    _ => None,
                })
                .collect();
            let global_mean = if all_vals.is_empty() {
                0.0
            } else {
                all_vals.iter().sum::<f64>() / all_vals.len() as f64
            };

            // Compute mean of gene set values that exist in the record
            let mut set_sum = 0.0;
            let mut set_count = 0usize;
            for gene in gene_set.iter() {
                let gene_name = match gene {
                    Value::Str(s) => s.clone(),
                    other => other.to_string(),
                };
                if let Some(val) = values.get(&gene_name) {
                    match val {
                        Value::Float(f) => {
                            set_sum += f;
                            set_count += 1;
                        }
                        Value::Int(n) => {
                            set_sum += *n as f64;
                            set_count += 1;
                        }
                        _ => {}
                    }
                }
            }
            let set_mean = if set_count == 0 {
                0.0
            } else {
                set_sum / set_count as f64
            };

            let score = if global_mean != 0.0 {
                set_mean / global_mean
            } else {
                0.0
            };
            Ok(Value::Float(score))
        }
        "gsea_score" => {
            let ranked_list = match &args[0] {
                Value::List(list) => list.clone(),
                other => {
                    return Err(BioLangError::type_error(
                        format!(
                            "gsea_score() requires a ranked List of gene names, got {}",
                            other.type_of()
                        ),
                        None,
                    ))
                }
            };
            let gene_set = match &args[1] {
                Value::List(list) => list.clone(),
                other => {
                    return Err(BioLangError::type_error(
                        format!(
                            "gsea_score() gene_set requires a List, got {}",
                            other.type_of()
                        ),
                        None,
                    ))
                }
            };

            let gene_set_names: HashSet<String> = gene_set
                .iter()
                .map(|v| match v {
                    Value::Str(s) => s.clone(),
                    other => other.to_string(),
                })
                .collect();

            let names: Vec<String> = ranked_list
                .iter()
                .map(|v| match v {
                    Value::Str(s) => s.clone(),
                    other => other.to_string(),
                })
                .collect();
            // N_H counts the set's genes that are in the ranking: a gene the
            // ranking does not have can never be a hit (Subramanian et al. 2005).
            let n = names.len() as f64;
            let nh = names
                .iter()
                .filter(|name| gene_set_names.contains(*name))
                .count() as f64;

            if n == 0.0 || nh == 0.0 || n == nh {
                return Ok(Value::Float(0.0));
            }

            // The running sum of Subramanian et al. (2005, PNAS 102:15545)
            // with p = 0: each hit adds 1/N_H and each miss takes 1/(N - N_H),
            // so the sum ends at 0 and the score lies between -1 and 1.
            let hit_inc = 1.0 / nh;
            let miss_dec = 1.0 / (n - nh);

            let mut running_sum = 0.0_f64;
            let mut max_dev = 0.0_f64;

            for gene_name in &names {
                if gene_set_names.contains(gene_name) {
                    running_sum += hit_inc;
                } else {
                    running_sum -= miss_dec;
                }
                if running_sum.abs() > max_dev.abs() {
                    max_dev = running_sum;
                }
            }

            Ok(Value::Float(max_dev))
        }
        "resolve" => builtin_resolve(&args),
        "blast" => builtin_blast(&args),
        "diff_table" => builtin_diff_table(&args),
        "qc_report" => builtin_qc_report(&args),
        "primer_design" => builtin_primer_design(&args),
        "liftover" => builtin_liftover(&args),
        "clinvar_lookup" => builtin_clinvar_lookup(&args),
        "gnomad_freq" => builtin_gnomad_freq(&args),
        "go_enrichment" => builtin_go_enrichment(&args),
        "fetch_sra" => builtin_fetch_sra(&args),
        "blast_remote" => builtin_blast_remote(&args),
        "scan_bio" => builtin_scan_bio(&args),
        "read_pdf" => builtin_read_pdf(&args),
        "cite" => builtin_cite(&args),
        "find_pattern" => builtin_find_pattern(args),
        "kmer_index" => builtin_kmer_index(args),
        "windows" => builtin_windows(args),
        "gc_skew" => builtin_gc_skew(args),
        "restriction_sites" => builtin_restriction_sites(args),
        "align" => builtin_align(args),
        "hamming_distance" => builtin_hamming_distance(args),
        "edit_distance" => builtin_edit_distance(args),
        "score_matrix" => builtin_score_matrix(args),
        "entropy" => builtin_entropy(args),
        "iupac_match" => builtin_iupac_match(args),
        // Section 5: Advanced genomic/sequence primitives
        "six_frame_translate" => builtin_six_frame_translate(args),
        "cpg_islands" => builtin_cpg_islands(args),
        "splice_sites" => builtin_splice_sites(args),
        "genomic_bins" => builtin_genomic_bins(args),
        "tile_genome" => builtin_tile_genome(args),
        "extend_interval" => builtin_extend_interval(args),
        "flank" => builtin_flank(args),
        "center_interval" => builtin_center_interval(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown seq builtin: {name}"),
            None,
        )),
    }
}

// ── resolve() — unified bioinformatics ID resolver ──────────────────

fn builtin_resolve(args: &[Value]) -> Result<Value> {
    let identifier = match &args[0] {
        Value::Str(s) => s.trim().to_string(),
        Value::Int(n) => n.to_string(),
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "resolve() requires Str or Int identifier, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    let db_filter = if args.len() > 1 {
        match &args[1] {
            Value::Str(s) => Some(s.to_lowercase()),
            _ => None,
        }
    } else {
        None
    };

    let id_type = detect_id_type(&identifier);

    match db_filter.as_deref() {
        Some("ncbi") => resolve_ncbi(&identifier, &id_type),
        Some("ensembl") => resolve_ensembl(&identifier, &id_type),
        Some("uniprot") => resolve_uniprot(&identifier, &id_type),
        Some(other) => Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!("resolve(): unknown database '{other}', use 'ncbi', 'ensembl', or 'uniprot'"),
            None,
        )),
        None => {
            // Auto-route based on ID type
            match id_type.as_str() {
                "ensembl_gene" | "ensembl_transcript" | "ensembl_protein" => {
                    resolve_ensembl(&identifier, &id_type)
                }
                "uniprot" => resolve_uniprot(&identifier, &id_type),
                _ => resolve_ncbi(&identifier, &id_type),
            }
        }
    }
}

fn detect_id_type(id: &str) -> String {
    let upper = id.to_uppercase();
    if upper.starts_with("ENSG") {
        "ensembl_gene".to_string()
    } else if upper.starts_with("ENST") {
        "ensembl_transcript".to_string()
    } else if upper.starts_with("ENSP") {
        "ensembl_protein".to_string()
    } else if upper.starts_with("NM_") || upper.starts_with("NR_") {
        "refseq_mrna".to_string()
    } else if upper.starts_with("NP_") {
        "refseq_protein".to_string()
    } else if upper.starts_with("NC_") {
        "refseq_chromosome".to_string()
    } else if is_uniprot_accession(id) {
        "uniprot".to_string()
    } else if id.chars().all(|c| c.is_ascii_digit()) && !id.is_empty() {
        "ncbi_gene_id".to_string()
    } else {
        "gene_symbol".to_string()
    }
}

fn is_uniprot_accession(id: &str) -> bool {
    // UniProt: starts with P, Q, or O followed by digit(s) and alphanumerics, 6-10 chars
    let bytes = id.as_bytes();
    if bytes.len() < 6 || bytes.len() > 10 {
        return false;
    }
    matches!(
        bytes[0],
        b'P' | b'Q'
            | b'O'
            | b'A'
            | b'B'
            | b'C'
            | b'D'
            | b'E'
            | b'F'
            | b'G'
            | b'H'
            | b'I'
            | b'J'
            | b'K'
            | b'L'
            | b'M'
            | b'N'
            | b'R'
            | b'S'
            | b'T'
            | b'U'
            | b'V'
            | b'W'
            | b'X'
            | b'Y'
            | b'Z'
    ) && bytes.get(1).is_some_and(|b| b.is_ascii_digit())
        && bytes[2..].iter().all(|b| b.is_ascii_alphanumeric())
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for c in s.chars() {
        match c {
            ' ' => out.push('+'),
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' => out.push(c),
            _ => {
                let mut buf = [0u8; 4];
                for &b in c.encode_utf8(&mut buf).as_bytes() {
                    out.push('%');
                    out.push_str(&format!("{b:02X}"));
                }
            }
        }
    }
    out
}

fn fetch_json(url: &str) -> Result<serde_json::Value> {
    if let Some(result) = crate::csv::fetch_url_text(url) {
        let text = result.map_err(|e| {
            BioLangError::runtime(
                ErrorKind::IOError,
                format!("resolve(): fetch error: {e}"),
                None,
            )
        })?;
        serde_json::from_str(&text).map_err(|e| {
            BioLangError::runtime(
                ErrorKind::IOError,
                format!("resolve(): JSON parse error: {e}"),
                None,
            )
        })
    } else {
        Err(BioLangError::runtime(
            ErrorKind::IOError,
            "resolve(): no fetch hook available (network not configured)".to_string(),
            None,
        ))
    }
}

fn json_str(v: &serde_json::Value, key: &str) -> Value {
    match v.get(key) {
        Some(serde_json::Value::String(s)) => Value::Str(s.clone()),
        Some(serde_json::Value::Number(n)) => Value::Str(n.to_string()),
        _ => Value::Nil,
    }
}

fn resolve_ncbi(identifier: &str, id_type: &str) -> Result<Value> {
    let gene_id = if id_type == "ncbi_gene_id" {
        identifier.to_string()
    } else {
        // Search for the gene symbol/accession
        let search_url = format!(
            "https://eutils.ncbi.nlm.nih.gov/entrez/eutils/esearch.fcgi?db=gene&term={}[sym]+AND+human[orgn]&retmode=json",
            url_encode(identifier)
        );
        let search_json = fetch_json(&search_url)?;
        let id_list = search_json
            .pointer("/esearchresult/idlist")
            .and_then(|v| v.as_array());
        match id_list.and_then(|arr| arr.first()).and_then(|v| v.as_str()) {
            Some(id) => id.to_string(),
            None => {
                let mut fields = RecordMap::new();
                fields.insert("input".to_string(), Value::Str(identifier.to_string()));
                fields.insert("type".to_string(), Value::Str(id_type.to_string()));
                fields.insert(
                    "error".to_string(),
                    Value::Str("no results found".to_string()),
                );
                return Ok(Value::Record((fields).into()));
            }
        }
    };

    // Fetch gene summary
    let summary_url = format!(
        "https://eutils.ncbi.nlm.nih.gov/entrez/eutils/esummary.fcgi?db=gene&id={gene_id}&retmode=json"
    );
    let summary_json = fetch_json(&summary_url)?;

    let gene_data = summary_json
        .pointer(&format!("/result/{gene_id}"))
        .cloned()
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));

    let mut fields = RecordMap::new();
    fields.insert("input".to_string(), Value::Str(identifier.to_string()));
    fields.insert("type".to_string(), Value::Str(id_type.to_string()));
    fields.insert("ncbi_gene_id".to_string(), Value::Str(gene_id));
    fields.insert("symbol".to_string(), json_str(&gene_data, "name"));
    fields.insert("name".to_string(), json_str(&gene_data, "description"));
    fields.insert("chromosome".to_string(), json_str(&gene_data, "chromosome"));

    // Extract aliases (otheraliases field is comma-separated)
    let aliases = match gene_data.get("otheraliases").and_then(|v| v.as_str()) {
        Some(s) if !s.is_empty() => Value::List(
            s.split(',')
                .map(|a| Value::Str(a.trim().to_string()))
                .collect::<Vec<_>>()
                .into(),
        ),
        _ => Value::List((vec![]).into()),
    };
    fields.insert("aliases".to_string(), aliases);

    // Try to extract other designations
    fields.insert(
        "description".to_string(),
        json_str(&gene_data, "otherdesignations"),
    );

    Ok(Value::Record((fields).into()))
}

fn resolve_ensembl(identifier: &str, id_type: &str) -> Result<Value> {
    let url = format!(
        "https://rest.ensembl.org/lookup/id/{}?content-type=application/json;expand=1",
        url_encode(identifier)
    );
    let json = fetch_json(&url)?;

    let mut fields = RecordMap::new();
    fields.insert("input".to_string(), Value::Str(identifier.to_string()));
    fields.insert("type".to_string(), Value::Str(id_type.to_string()));
    fields.insert("ensembl_id".to_string(), json_str(&json, "id"));
    fields.insert("symbol".to_string(), json_str(&json, "display_name"));
    fields.insert("name".to_string(), json_str(&json, "description"));
    fields.insert("biotype".to_string(), json_str(&json, "biotype"));
    fields.insert("species".to_string(), json_str(&json, "species"));

    // Chromosome/location
    fields.insert("chromosome".to_string(), json_str(&json, "seq_region_name"));
    if let (Some(start), Some(end)) = (
        json.get("start").and_then(|v| v.as_i64()),
        json.get("end").and_then(|v| v.as_i64()),
    ) {
        fields.insert("start".to_string(), Value::Int(start));
        fields.insert("end".to_string(), Value::Int(end));
    }
    fields.insert(
        "strand".to_string(),
        match json.get("strand").and_then(|v| v.as_i64()) {
            Some(1) => Value::Str("+".to_string()),
            Some(-1) => Value::Str("-".to_string()),
            _ => Value::Nil,
        },
    );

    Ok(Value::Record((fields).into()))
}

fn resolve_uniprot(identifier: &str, id_type: &str) -> Result<Value> {
    let url = format!(
        "https://rest.uniprot.org/uniprotkb/{}.json",
        url_encode(identifier)
    );
    let json = fetch_json(&url)?;

    let mut fields = RecordMap::new();
    fields.insert("input".to_string(), Value::Str(identifier.to_string()));
    fields.insert("type".to_string(), Value::Str(id_type.to_string()));
    fields.insert(
        "uniprot_id".to_string(),
        json_str(&json, "primaryAccession"),
    );

    // Protein name
    let protein_name = json
        .pointer("/proteinDescription/recommendedName/fullName/value")
        .and_then(|v| v.as_str())
        .map(|s| Value::Str(s.to_string()))
        .unwrap_or(Value::Nil);
    fields.insert("name".to_string(), protein_name);

    // Gene name
    let gene_name = json
        .pointer("/genes/0/geneName/value")
        .and_then(|v| v.as_str())
        .map(|s| Value::Str(s.to_string()))
        .unwrap_or(Value::Nil);
    fields.insert("symbol".to_string(), gene_name);

    // Organism
    let organism = json
        .pointer("/organism/scientificName")
        .and_then(|v| v.as_str())
        .map(|s| Value::Str(s.to_string()))
        .unwrap_or(Value::Nil);
    fields.insert("organism".to_string(), organism);

    // Cross-references: extract Ensembl and NCBI gene IDs
    if let Some(xrefs) = json
        .get("uniProtKBCrossReferences")
        .and_then(|v| v.as_array())
    {
        for xref in xrefs {
            let db = xref.get("database").and_then(|v| v.as_str()).unwrap_or("");
            let id = xref.get("id").and_then(|v| v.as_str()).unwrap_or("");
            match db {
                "Ensembl" => {
                    if !fields.contains_key("ensembl_id") {
                        // Look in properties for gene ID
                        if let Some(props) = xref.get("properties").and_then(|v| v.as_array()) {
                            for prop in props {
                                if prop.get("key").and_then(|v| v.as_str()) == Some("GeneId") {
                                    if let Some(gid) = prop.get("value").and_then(|v| v.as_str()) {
                                        fields.insert(
                                            "ensembl_id".to_string(),
                                            Value::Str(gid.to_string()),
                                        );
                                    }
                                }
                            }
                        }
                        if !fields.contains_key("ensembl_id") {
                            fields.insert("ensembl_id".to_string(), Value::Str(id.to_string()));
                        }
                    }
                }
                "GeneID" => {
                    if !fields.contains_key("ncbi_gene_id") {
                        fields.insert("ncbi_gene_id".to_string(), Value::Str(id.to_string()));
                    }
                }
                _ => {}
            }
        }
    }

    // Fill missing xrefs with Nil
    fields.entry("ensembl_id".to_string()).or_insert(Value::Nil);
    fields
        .entry("ncbi_gene_id".to_string())
        .or_insert(Value::Nil);

    Ok(Value::Record((fields).into()))
}

// ── blast() — local k-mer overlap BLAST-like search ─────────────────

fn builtin_blast(args: &[Value]) -> Result<Value> {
    let protein = matches!(&args[0], Value::Protein(_));
    let query = get_seq_data_or_str(&args[0], "blast")?.to_ascii_uppercase();
    let targets = match args.get(1) {
        Some(Value::List(list)) => list.clone(),
        Some(other) => {
            return Err(BioLangError::type_error(
                format!(
                    "blast() target must be a List of Records, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
        None => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "blast() requires a target sequence list as second argument".to_string(),
                None,
            ))
        }
    };

    let k = 11.min(query.len());
    if k == 0 {
        return Ok(Value::List((vec![]).into()));
    }
    // Each distinct query word, with every place it starts in the query.
    let mut query_words: HashMap<&str, Vec<usize>> = HashMap::new();
    for i in 0..=query.len() - k {
        query_words.entry(&query[i..i + k]).or_default().push(i);
    }

    let mut hits: Vec<(String, f64, f64, usize)> = Vec::new();
    for (index, target_val) in targets.iter().enumerate() {
        let (id, seq) = match target_val {
            Value::Record(fields) => {
                let id = match fields.get("id") {
                    Some(Value::Str(s)) => s.clone(),
                    Some(v) => v.to_string(),
                    None => "unknown".to_string(),
                };
                let seq = match fields.get("sequence") {
                    Some(v) => get_seq_data_or_str(v, "blast")?,
                    None => continue,
                };
                (id, seq)
            }
            // A plain sequence has no name: it is known by its place in the
            // list, counted from 0.
            other => (index.to_string(), get_seq_data_or_str(other, "blast")?),
        };
        let seq = seq.to_ascii_uppercase();

        if seq.len() < k {
            continue;
        }
        // Shared words, and the diagonal (target start - query start) that
        // most of them lie on: the seed the alignment is extended from.
        let mut shared_words: HashSet<&str> = HashSet::new();
        let mut diagonals: BTreeMap<isize, usize> = BTreeMap::new();
        for j in 0..=seq.len() - k {
            if let Some(starts) = query_words.get(&seq[j..j + k]) {
                shared_words.insert(&seq[j..j + k]);
                for &i in starts {
                    *diagonals.entry(j as isize - i as isize).or_default() += 1;
                }
            }
        }
        let shared = shared_words.len();
        if shared == 0 {
            continue;
        }
        let total = query_words.len().max(1);
        let score = shared as f64 / total as f64;
        let mut seed = 0isize;
        let mut seed_count = 0usize;
        for (&diagonal, &count) in &diagonals {
            if count > seed_count {
                seed = diagonal;
                seed_count = count;
            }
        }
        // The part of the target the query can lie on, with room for gaps.
        let margin = 100isize;
        let from = (seed - margin).max(0) as usize;
        let to = ((seed + query.len() as isize + margin).max(0) as usize).min(seq.len());
        let (columns, identical) =
            local_alignment_counts(query.as_bytes(), &seq.as_bytes()[from..to], protein);
        if columns == 0 {
            continue;
        }
        let identity = identical as f64 / columns as f64 * 100.0;
        hits.push((id, score, identity, columns));
    }

    hits.sort_by(|a, b| a.1.order_down(&b.1));
    hits.truncate(10);

    let result: Vec<Value> = hits
        .into_iter()
        .map(|(id, score, identity, alen)| {
            let mut fields = RecordMap::new();
            fields.insert("id".to_string(), Value::Str(id));
            fields.insert("score".to_string(), Value::Float(score));
            fields.insert("identity".to_string(), Value::Float(identity));
            fields.insert("alignment_length".to_string(), Value::Int(alen as i64));
            Value::Record((fields).into())
        })
        .collect();
    Ok(Value::List((result).into()))
}

/// The best local alignment (Smith-Waterman with affine gaps, Gotoh 1982) of
/// a query against a target, as BLAST reports it: the number of alignment
/// columns, gaps included, and how many of them are identical letters.
///
/// Scores are BLAST+'s defaults: blastn +2/-3 with a gap of length L costing
/// 5 + 2L; blastp BLOSUM62 with 11 + 1L. Only the counts are kept, not the
/// path, so memory grows with the target and not with query x target.
fn local_alignment_counts(query: &[u8], target: &[u8], protein: bool) -> (usize, usize) {
    #[derive(Clone, Copy)]
    struct Cell {
        score: i32,
        columns: usize,
        identical: usize,
    }
    const EMPTY: Cell = Cell {
        score: 0,
        columns: 0,
        identical: 0,
    };
    const NONE: Cell = Cell {
        score: i32::MIN / 2,
        columns: 0,
        identical: 0,
    };
    let blosum = if protein {
        bl_core::bio_core::alignment::SubstitutionMatrix::named("blosum62")
    } else {
        None
    };
    let (open, extend) = if protein { (11, 1) } else { (5, 2) };
    let pair = |a: u8, b: u8| -> i32 {
        match &blosum {
            Some(matrix) => matrix.score(a, b).unwrap_or(if a == b { 1 } else { -1 }),
            None if a == b => 2,
            None => -3,
        }
    };
    let best_of = |cells: [Cell; 3]| -> Cell {
        let mut best = EMPTY;
        for cell in cells {
            if cell.score > best.score {
                best = cell;
            }
        }
        best
    };
    let gap = |from: Cell, cost: i32| Cell {
        score: from.score - cost,
        columns: from.columns + 1,
        identical: from.identical,
    };

    let m = target.len();
    // H and F of the previous query row; H is the best cell ending there.
    let mut h_above = vec![EMPTY; m + 1];
    let mut f_above = vec![NONE; m + 1];
    let mut best = EMPTY;
    for &q in query {
        let mut h_row = vec![EMPTY; m + 1];
        let mut f_row = vec![NONE; m + 1];
        let mut e = NONE;
        for j in 1..=m {
            let t = target[j - 1];
            let diagonal = h_above[j - 1];
            let matched = Cell {
                score: diagonal.score + pair(q, t),
                columns: diagonal.columns + 1,
                identical: diagonal.identical + usize::from(q == t),
            };
            // A gap in the query (target letter against nothing) ...
            let opened = gap(h_row[j - 1], open + extend);
            let extended = gap(e, extend);
            e = if extended.score > opened.score {
                extended
            } else {
                opened
            };
            // ... and a gap in the target.
            let opened = gap(h_above[j], open + extend);
            let extended = gap(f_above[j], extend);
            f_row[j] = if extended.score > opened.score {
                extended
            } else {
                opened
            };
            h_row[j] = best_of([matched, e, f_row[j]]);
            if h_row[j].score > best.score {
                best = h_row[j];
            }
        }
        h_above = h_row;
        f_above = f_row;
    }
    (best.columns, best.identical)
}

// ── diff_table() — compare two tables/lists of records ──────────────

fn builtin_diff_table(args: &[Value]) -> Result<Value> {
    let rows_a = extract_rows(&args[0], "diff_table")?;
    let rows_b = extract_rows(&args[1], "diff_table")?;
    let key_col = match args.get(2) {
        Some(Value::Str(s)) => Some(s.clone()),
        _ => None,
    };

    let mut added: Vec<Value> = Vec::new();
    let mut removed: Vec<Value> = Vec::new();
    let mut changed: Vec<Value> = Vec::new();
    let mut unchanged_count: i64 = 0;

    if let Some(ref key) = key_col {
        // Key-based matching
        let map_a: BTreeMap<String, &RecordMap> = rows_a
            .iter()
            .filter_map(|r| r.get(key).map(|v| (format!("{v}"), r)))
            .collect();
        let map_b: BTreeMap<String, &RecordMap> = rows_b
            .iter()
            .filter_map(|r| r.get(key).map(|v| (format!("{v}"), r)))
            .collect();

        for (k, row_a) in &map_a {
            if let Some(row_b) = map_b.get(k) {
                let diffs = diff_records(k, row_a, row_b);
                if diffs.is_empty() {
                    unchanged_count += 1;
                } else {
                    changed.extend(diffs);
                }
            } else {
                removed.push(Value::Record(((*row_a).clone()).into()));
            }
        }
        for (k, row_b) in &map_b {
            if !map_a.contains_key(k) {
                added.push(Value::Record(((*row_b).clone()).into()));
            }
        }
    } else {
        // Index-based matching
        let max_len = rows_a.len().max(rows_b.len());
        for i in 0..max_len {
            match (rows_a.get(i), rows_b.get(i)) {
                (Some(a), Some(b)) => {
                    let key_str = format!("{i}");
                    let diffs = diff_records(&key_str, a, b);
                    if diffs.is_empty() {
                        unchanged_count += 1;
                    } else {
                        changed.extend(diffs);
                    }
                }
                (Some(a), None) => removed.push(Value::Record((a.clone()).into())),
                (None, Some(b)) => added.push(Value::Record((b.clone()).into())),
                (None, None) => {}
            }
        }
    }

    let mut result = RecordMap::new();
    result.insert("added".to_string(), Value::List((added).into()));
    result.insert("removed".to_string(), Value::List((removed).into()));
    result.insert("changed".to_string(), Value::List((changed).into()));
    result.insert("unchanged".to_string(), Value::Int(unchanged_count));
    Ok(Value::Record((result).into()))
}

fn extract_rows(val: &Value, func: &str) -> Result<Vec<RecordMap>> {
    match val {
        Value::List(list) => {
            let mut rows = Vec::new();
            for item in list.iter() {
                match item {
                    Value::Record(fields) => rows.push(fields.as_ref().clone()),
                    _ => {
                        return Err(BioLangError::type_error(
                            format!("{func}() list items must be Records"),
                            None,
                        ))
                    }
                }
            }
            Ok(rows)
        }
        Value::Table(table) => {
            let mut rows = Vec::new();
            for row_vals in table.rows.iter() {
                let mut row = RecordMap::new();
                for (ci, col_name) in table.columns.iter().enumerate() {
                    if let Some(val) = row_vals.get(ci) {
                        row.insert(col_name.clone(), val.clone());
                    }
                }
                rows.push(row);
            }
            Ok(rows)
        }
        other => Err(BioLangError::type_error(
            format!(
                "{func}() requires Table or List of Records, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

fn diff_records(key: &str, a: &RecordMap, b: &RecordMap) -> Vec<Value> {
    let mut diffs = Vec::new();
    let all_keys: std::collections::BTreeSet<&String> = a.keys().chain(b.keys()).collect();
    for field in all_keys {
        let va = a.get(field);
        let vb = b.get(field);
        let old_str = va.map(|v| format!("{v}")).unwrap_or_default();
        let new_str = vb.map(|v| format!("{v}")).unwrap_or_default();
        if old_str != new_str {
            let mut entry = RecordMap::new();
            entry.insert("key".to_string(), Value::Str(key.to_string()));
            entry.insert("field".to_string(), Value::Str(field.clone()));
            entry.insert("old_value".to_string(), va.cloned().unwrap_or(Value::Nil));
            entry.insert("new_value".to_string(), vb.cloned().unwrap_or(Value::Nil));
            diffs.push(Value::Record((entry).into()));
        }
    }
    diffs
}

// ── qc_report() — comprehensive FASTQ QC metrics ───────────────────

fn builtin_qc_report(args: &[Value]) -> Result<Value> {
    let reads = match &args[0] {
        Value::List(list) => list,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "qc_report() requires a List of FASTQ records, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    if reads.is_empty() {
        let mut r = RecordMap::new();
        r.insert("total_reads".to_string(), Value::Int(0));
        r.insert("total_bases".to_string(), Value::Int(0));
        return Ok(Value::Record((r).into()));
    }

    let mut total_bases: i64 = 0;
    let mut lengths: Vec<usize> = Vec::with_capacity(reads.len());
    let mut qual_sums: Vec<f64> = Vec::with_capacity(reads.len());
    let mut gc_fracs: Vec<f64> = Vec::with_capacity(reads.len());
    let mut n_count: i64 = 0;
    let mut seen_seqs: HashMap<String, usize> = HashMap::new();

    for read in reads.iter() {
        let fields = match read {
            Value::Record(f) => f,
            _ => continue,
        };

        let seq_str = match fields.get("sequence").or_else(|| fields.get("seq")) {
            Some(v) => get_seq_data_or_str(v, "qc_report").unwrap_or_default(),
            None => continue,
        };
        let qual_str = match fields.get("quality").or_else(|| fields.get("qual")) {
            Some(Value::Str(s)) => s.clone(),
            _ => String::new(),
        };

        let len = seq_str.len();
        lengths.push(len);
        total_bases += len as i64;

        // GC content, as gc_content() has it
        gc_fracs.push(bl_core::bio_core::seq_ops::gc_content(&seq_str));

        // N count
        n_count += seq_str
            .chars()
            .filter(|c| c.eq_ignore_ascii_case(&'N'))
            .count() as i64;

        // Quality scores (Phred+33)
        if !qual_str.is_empty() {
            let mean_q: f64 = qual_str
                .bytes()
                .map(|b| (b.saturating_sub(33)) as f64)
                .sum::<f64>()
                / qual_str.len().max(1) as f64;
            qual_sums.push(mean_q);
        }

        // Duplicate tracking
        *seen_seqs.entry(seq_str).or_insert(0) += 1;
    }

    let total_reads = reads.len() as i64;
    lengths.sort_unstable();

    let min_len = *lengths.first().unwrap_or(&0) as i64;
    let max_len = *lengths.last().unwrap_or(&0) as i64;
    let mean_len = total_bases as f64 / total_reads.max(1) as f64;

    // Quality stats
    qual_sums.sort_by(|a, b| a.order(b));
    let mean_quality = if qual_sums.is_empty() {
        0.0
    } else {
        qual_sums.iter().sum::<f64>() / qual_sums.len() as f64
    };
    let median_quality = if qual_sums.is_empty() {
        0.0
    } else {
        let mid = qual_sums.len() / 2;
        if qual_sums.len().is_multiple_of(2) {
            (qual_sums[mid - 1] + qual_sums[mid]) / 2.0
        } else {
            qual_sums[mid]
        }
    };

    let q20_count = qual_sums.iter().filter(|&&q| q >= 20.0).count() as f64;
    let q30_count = qual_sums.iter().filter(|&&q| q >= 30.0).count() as f64;
    let q20_pct = if qual_sums.is_empty() {
        0.0
    } else {
        q20_count / qual_sums.len() as f64 * 100.0
    };
    let q30_pct = if qual_sums.is_empty() {
        0.0
    } else {
        q30_count / qual_sums.len() as f64 * 100.0
    };

    let gc_mean = if gc_fracs.is_empty() {
        0.0
    } else {
        gc_fracs.iter().sum::<f64>() / gc_fracs.len() as f64
    };

    let n_pct = if total_bases > 0 {
        n_count as f64 / total_bases as f64 * 100.0
    } else {
        0.0
    };

    let dup_reads = seen_seqs
        .values()
        .filter(|&&c| c > 1)
        .map(|&c| c - 1)
        .sum::<usize>();
    let duplicate_pct = if total_reads > 0 {
        dup_reads as f64 / total_reads as f64 * 100.0
    } else {
        0.0
    };

    let mut result = RecordMap::new();
    result.insert("total_reads".to_string(), Value::Int(total_reads));
    result.insert("total_bases".to_string(), Value::Int(total_bases));
    result.insert("mean_length".to_string(), Value::Float(mean_len));
    result.insert("min_length".to_string(), Value::Int(min_len));
    result.insert("max_length".to_string(), Value::Int(max_len));
    result.insert("mean_quality".to_string(), Value::Float(mean_quality));
    result.insert("median_quality".to_string(), Value::Float(median_quality));
    result.insert("q20_pct".to_string(), Value::Float(q20_pct));
    result.insert("q30_pct".to_string(), Value::Float(q30_pct));
    result.insert("gc_mean".to_string(), Value::Float(gc_mean));
    result.insert("n_pct".to_string(), Value::Float(n_pct));
    result.insert("duplicate_pct".to_string(), Value::Float(duplicate_pct));
    Ok(Value::Record((result).into()))
}

// ── primer_design() — PCR primer design ─────────────────────────────

fn builtin_primer_design(args: &[Value]) -> Result<Value> {
    let seq = get_seq_data_or_str(&args[0], "primer_design")?.to_uppercase();
    let target_start = bl_core::bio_rows::whole_number(&args[1], "primer_design")?;
    let target_end = bl_core::bio_rows::whole_number(&args[2], "primer_design")?;

    if target_start >= target_end || target_end > seq.len() {
        return Err(BioLangError::runtime(
            ErrorKind::IndexOutOfBounds,
            format!("primer_design(): target region {target_start}..{target_end} invalid for sequence of length {}", seq.len()),
            None,
        ));
    }

    // Parse options
    let (min_len, max_len, min_tm, max_tm, min_gc, max_gc) = match args.get(3) {
        Some(Value::Record(opts)) => {
            let get_f = |k: &str, def: f64| {
                crate::arguments::number_or(opts.get(k), def, "primer_design", k)
            };
            let get_i = |k: &str, def: usize| {
                crate::arguments::whole_or(opts.get(k), def, "primer_design", k)
            };
            (
                get_i("min_length", 18)?,
                get_i("max_length", 25)?,
                get_f("min_tm", 55.0)?,
                get_f("max_tm", 65.0)?,
                get_f("min_gc", 0.4)?,
                get_f("max_gc", 0.6)?,
            )
        }
        _ => (18, 25, 55.0, 65.0, 0.4, 0.6),
    };

    let calc_tm = |s: &str| -> f64 {
        let len = s.len() as f64;
        let gc = s.chars().filter(|c| *c == 'G' || *c == 'C').count() as f64;
        64.9 + 41.0 * (gc - 16.4) / len
    };

    let calc_gc = |s: &str| -> f64 {
        let gc = s.chars().filter(|c| *c == 'G' || *c == 'C').count() as f64;
        gc / s.len().max(1) as f64
    };

    let has_poly_run = |s: &str| -> bool {
        let bytes = s.as_bytes();
        for i in 0..bytes.len().saturating_sub(3) {
            if bytes[i] == bytes[i + 1]
                && bytes[i + 1] == bytes[i + 2]
                && bytes[i + 2] == bytes[i + 3]
            {
                return true;
            }
        }
        false
    };

    let has_3prime_self_comp = |s: &str| -> bool {
        // Check if last 4 bases have self-complementarity
        if s.len() < 4 {
            return false;
        }
        let tail: Vec<char> = s.chars().rev().take(4).collect();
        let rc: Vec<char> = tail
            .iter()
            .map(|c| match c {
                'A' => 'T',
                'T' => 'A',
                'G' => 'C',
                'C' => 'G',
                _ => 'N',
            })
            .collect();
        tail == rc
    };

    let score_primer = |s: &str| -> f64 {
        let tm = calc_tm(s);
        let gc = calc_gc(s);
        let mut score = 100.0;
        if tm < min_tm {
            score -= (min_tm - tm) * 5.0;
        }
        if tm > max_tm {
            score -= (tm - max_tm) * 5.0;
        }
        if gc < min_gc {
            score -= (min_gc - gc) * 50.0;
        }
        if gc > max_gc {
            score -= (gc - max_gc) * 50.0;
        }
        if has_poly_run(s) {
            score -= 20.0;
        }
        if has_3prime_self_comp(s) {
            score -= 15.0;
        }
        score
    };

    let rev_comp = |s: &str| -> String {
        s.chars()
            .rev()
            .map(|c| match c {
                'A' => 'T',
                'T' => 'A',
                'G' => 'C',
                'C' => 'G',
                ch => ch,
            })
            .collect()
    };

    // Collect forward primer candidates (upstream of target)
    let mut fwd_candidates: Vec<(String, f64)> = Vec::new();
    let scan_start = target_start.saturating_sub(200);
    for start in scan_start..target_start.saturating_sub(min_len) {
        for plen in min_len..=max_len {
            let end = start + plen;
            if end > target_start || end > seq.len() {
                break;
            }
            let primer = &seq[start..end];
            let s = score_primer(primer);
            if s > 0.0 {
                fwd_candidates.push((primer.to_string(), s));
            }
        }
    }
    fwd_candidates.sort_by(|a, b| a.1.order_down(&b.1));
    fwd_candidates.truncate(10);

    // Collect reverse primer candidates (downstream of target)
    let mut rev_candidates: Vec<(String, f64)> = Vec::new();
    let scan_end = (target_end + 200).min(seq.len());
    for start in target_end..scan_end.saturating_sub(min_len) {
        for plen in min_len..=max_len {
            let end = start + plen;
            if end > seq.len() {
                break;
            }
            let region = &seq[start..end];
            let primer = rev_comp(region);
            let s = score_primer(&primer);
            if s > 0.0 {
                rev_candidates.push((primer, s));
            }
        }
    }
    rev_candidates.sort_by(|a, b| a.1.order_down(&b.1));
    rev_candidates.truncate(10);

    // Pair top forward and reverse primers
    let mut pairs: Vec<Value> = Vec::new();
    for (fwd, _fs) in fwd_candidates.iter().take(5) {
        for (rev, _rs) in rev_candidates.iter().take(5) {
            let fwd_tm = calc_tm(fwd);
            let rev_tm = calc_tm(rev);
            // Estimate product size from primer positions
            let fwd_end = seq.find(fwd.as_str()).unwrap_or(target_start);
            let rev_rc = rev_comp(rev);
            let rev_start = seq.rfind(rev_rc.as_str()).unwrap_or(target_end);
            let product_size = if rev_start + rev_rc.len() > fwd_end {
                rev_start + rev_rc.len() - fwd_end
            } else {
                0
            };
            let mut fields = RecordMap::new();
            fields.insert("forward".to_string(), Value::Str(fwd.clone()));
            fields.insert("reverse".to_string(), Value::Str(rev.clone()));
            fields.insert("product_size".to_string(), Value::Int(product_size as i64));
            fields.insert("fwd_tm".to_string(), Value::Float(fwd_tm));
            fields.insert("rev_tm".to_string(), Value::Float(rev_tm));
            fields.insert("fwd_gc".to_string(), Value::Float(calc_gc(fwd)));
            fields.insert("rev_gc".to_string(), Value::Float(calc_gc(rev)));
            pairs.push(Value::Record((fields).into()));
        }
    }

    // Sort by combined Tm closeness and return top 3
    pairs.sort_by(|a, b| {
        let score = |v: &Value| -> f64 {
            if let Value::Record(f) = v {
                let ft = match f.get("fwd_tm") {
                    Some(Value::Float(f)) => *f,
                    _ => 0.0,
                };
                let rt = match f.get("rev_tm") {
                    Some(Value::Float(f)) => *f,
                    _ => 0.0,
                };
                let mid_tm = (min_tm + max_tm) / 2.0;
                -((ft - mid_tm).abs() + (rt - mid_tm).abs() + (ft - rt).abs())
            } else {
                f64::NEG_INFINITY
            }
        };
        score(b).order(&score(a))
    });
    pairs.truncate(3);
    Ok(Value::List((pairs).into()))
}

// ── liftover() — coordinate mapping between genome builds ───────────

fn builtin_liftover(args: &[Value]) -> Result<Value> {
    let chrom = match &args[0] {
        Value::Str(s) => s.clone(),
        other => {
            return Err(BioLangError::type_error(
                format!("liftover() chrom requires Str, got {}", other.type_of()),
                None,
            ))
        }
    };
    let start = require_int(&args[1], "liftover")?;
    let end = require_int(&args[2], "liftover")?;
    let from_build = match args.get(3) {
        Some(Value::Str(s)) => s.clone(),
        _ => "GRCh37".to_string(),
    };
    let to_build = match args.get(4) {
        Some(Value::Str(s)) => s.clone(),
        _ => "GRCh38".to_string(),
    };

    let url = format!(
        "https://rest.ensembl.org/map/human/{}/{}:{}..{}:1/{}?content-type=application/json",
        url_encode(&from_build),
        url_encode(&chrom),
        start,
        end,
        url_encode(&to_build),
    );

    let json = fetch_json(&url)?;

    // Parse the mappings array
    let mappings = json.get("mappings").and_then(|v| v.as_array());
    if let Some(maps) = mappings {
        if let Some(first) = maps.first() {
            let mapped = first.get("mapped").unwrap_or(first);
            let mut fields = RecordMap::new();
            fields.insert("input_chrom".to_string(), Value::Str(chrom));
            fields.insert("input_start".to_string(), Value::Int(start));
            fields.insert("input_end".to_string(), Value::Int(end));
            fields.insert(
                "mapped_chrom".to_string(),
                json_str(mapped, "seq_region_name"),
            );
            fields.insert(
                "mapped_start".to_string(),
                match mapped.get("start").and_then(|v| v.as_i64()) {
                    Some(n) => Value::Int(n),
                    None => Value::Nil,
                },
            );
            fields.insert(
                "mapped_end".to_string(),
                match mapped.get("end").and_then(|v| v.as_i64()) {
                    Some(n) => Value::Int(n),
                    None => Value::Nil,
                },
            );
            fields.insert(
                "strand".to_string(),
                match mapped.get("strand").and_then(|v| v.as_i64()) {
                    Some(1) => Value::Str("+".to_string()),
                    Some(-1) => Value::Str("-".to_string()),
                    _ => Value::Nil,
                },
            );
            fields.insert("from_build".to_string(), Value::Str(from_build));
            fields.insert("to_build".to_string(), Value::Str(to_build));
            return Ok(Value::Record((fields).into()));
        }
    }

    // No mapping found
    let mut fields = RecordMap::new();
    fields.insert("input_chrom".to_string(), Value::Str(chrom));
    fields.insert("input_start".to_string(), Value::Int(start));
    fields.insert("input_end".to_string(), Value::Int(end));
    fields.insert("from_build".to_string(), Value::Str(from_build));
    fields.insert("to_build".to_string(), Value::Str(to_build));
    fields.insert(
        "error".to_string(),
        Value::Str("no mapping found".to_string()),
    );
    Ok(Value::Record((fields).into()))
}

// ── clinvar_lookup() — query ClinVar via NCBI E-utilities ───────────

fn builtin_clinvar_lookup(args: &[Value]) -> Result<Value> {
    let query = require_str(&args[0], "clinvar_lookup")?;

    // Search ClinVar
    let search_url = format!(
        "https://eutils.ncbi.nlm.nih.gov/entrez/eutils/esearch.fcgi?db=clinvar&term={}&retmode=json",
        url_encode(&query)
    );
    let search_json = fetch_json(&search_url)?;
    let id_list = search_json
        .pointer("/esearchresult/idlist")
        .and_then(|v| v.as_array());
    let cv_id = match id_list.and_then(|arr| arr.first()).and_then(|v| v.as_str()) {
        Some(id) => id.to_string(),
        None => {
            let mut fields = RecordMap::new();
            fields.insert("id".to_string(), Value::Str(query));
            fields.insert(
                "error".to_string(),
                Value::Str("no ClinVar results found".to_string()),
            );
            fields.insert("title".to_string(), Value::Nil);
            fields.insert("clinical_significance".to_string(), Value::Nil);
            fields.insert("review_status".to_string(), Value::Nil);
            fields.insert("gene".to_string(), Value::Nil);
            fields.insert("conditions".to_string(), Value::Nil);
            fields.insert("variation_type".to_string(), Value::Nil);
            return Ok(Value::Record((fields).into()));
        }
    };

    // Fetch summary
    let summary_url = format!(
        "https://eutils.ncbi.nlm.nih.gov/entrez/eutils/esummary.fcgi?db=clinvar&id={cv_id}&retmode=json"
    );
    let summary_json = fetch_json(&summary_url)?;
    let data = summary_json
        .pointer(&format!("/result/{cv_id}"))
        .cloned()
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));

    let mut fields = RecordMap::new();
    fields.insert("id".to_string(), Value::Str(cv_id));
    fields.insert("title".to_string(), json_str(&data, "title"));

    // Clinical significance
    let clin_sig = data
        .pointer("/clinical_significance/description")
        .and_then(|v| v.as_str())
        .or_else(|| data.get("clinical_significance").and_then(|v| v.as_str()))
        .map(|s| Value::Str(s.to_string()))
        .unwrap_or(Value::Nil);
    fields.insert("clinical_significance".to_string(), clin_sig);

    let review = data
        .pointer("/clinical_significance/review_status")
        .and_then(|v| v.as_str())
        .map(|s| Value::Str(s.to_string()))
        .unwrap_or(Value::Nil);
    fields.insert("review_status".to_string(), review);

    // Gene(s)
    let genes = data.get("genes").and_then(|v| v.as_array()).map(|arr| {
        arr.iter()
            .filter_map(|g| g.get("symbol").and_then(|v| v.as_str()))
            .map(|s| Value::Str(s.to_string()))
            .collect::<Vec<_>>()
    });
    fields.insert(
        "gene".to_string(),
        match genes {
            Some(ref g) if g.len() == 1 => g[0].clone(),
            Some(g) if !g.is_empty() => Value::List((g).into()),
            _ => json_str(&data, "gene_sort"),
        },
    );

    // Conditions (trait names)
    let conditions = data
        .get("trait_set")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|t| {
                    t.get("trait_name")
                        .and_then(|v| v.as_str())
                        .map(|s| Value::Str(s.to_string()))
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    fields.insert(
        "conditions".to_string(),
        if conditions.is_empty() {
            Value::Nil
        } else {
            Value::List((conditions).into())
        },
    );

    fields.insert("variation_type".to_string(), json_str(&data, "obj_type"));

    Ok(Value::Record((fields).into()))
}

// ── gnomad_freq() — query allele frequencies via myvariant.info ─────

fn builtin_gnomad_freq(args: &[Value]) -> Result<Value> {
    let rsid = require_str(&args[0], "gnomad_freq")?;

    let url = format!(
        "https://myvariant.info/v1/query?q={}&fields=gnomad_genome.af,gnomad_exome.af,dbsnp.gene,dbsnp.ref,dbsnp.alt",
        url_encode(&rsid)
    );
    let json = fetch_json(&url)?;

    let hits = json.get("hits").and_then(|v| v.as_array());
    let hit = hits.and_then(|arr| arr.first());

    let mut fields = RecordMap::new();
    fields.insert("rsid".to_string(), Value::Str(rsid));

    match hit {
        Some(h) => {
            // Gene
            let gene = h
                .pointer("/dbsnp/gene/symbol")
                .and_then(|v| v.as_str())
                .or_else(|| {
                    h.pointer("/dbsnp/gene")
                        .and_then(|v| v.as_array())
                        .and_then(|arr| arr.first())
                        .and_then(|g| g.get("symbol"))
                        .and_then(|v| v.as_str())
                })
                .map(|s| Value::Str(s.to_string()))
                .unwrap_or(Value::Nil);
            fields.insert("gene".to_string(), gene);

            // Ref/Alt
            let ref_allele = h
                .pointer("/dbsnp/ref")
                .and_then(|v| v.as_str())
                .map(|s| Value::Str(s.to_string()))
                .unwrap_or(Value::Nil);
            fields.insert("ref".to_string(), ref_allele);

            let alt_allele = h
                .pointer("/dbsnp/alt")
                .and_then(|v| v.as_str())
                .map(|s| Value::Str(s.to_string()))
                .unwrap_or(Value::Nil);
            fields.insert("alt".to_string(), alt_allele);

            // gnomAD genome AF
            let genome_af = h
                .pointer("/gnomad_genome/af/af")
                .or_else(|| h.pointer("/gnomad_genome/af"))
                .and_then(|v| v.as_f64())
                .map(Value::Float)
                .unwrap_or(Value::Nil);
            fields.insert("genome_af".to_string(), genome_af);

            // gnomAD exome AF
            let exome_af = h
                .pointer("/gnomad_exome/af/af")
                .or_else(|| h.pointer("/gnomad_exome/af"))
                .and_then(|v| v.as_f64())
                .map(Value::Float)
                .unwrap_or(Value::Nil);
            fields.insert("exome_af".to_string(), exome_af);
        }
        None => {
            fields.insert("gene".to_string(), Value::Nil);
            fields.insert("ref".to_string(), Value::Nil);
            fields.insert("alt".to_string(), Value::Nil);
            fields.insert("genome_af".to_string(), Value::Nil);
            fields.insert("exome_af".to_string(), Value::Nil);
        }
    }

    Ok(Value::Record((fields).into()))
}

// ── go_enrichment() — offline GO enrichment with built-in term db ───

fn builtin_go_enrichment(args: &[Value]) -> Result<Value> {
    let gene_list = match &args[0] {
        Value::List(list) => list
            .iter()
            .map(|v| {
                let otherwise = format!(
                    "go_enrichment() gene list must contain strings, got {}",
                    v.type_of()
                );
                Ok(crate::arguments::gene_name(v, &otherwise)?.to_uppercase())
            })
            .collect::<Result<Vec<_>>>()?,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "go_enrichment() requires a List of gene symbols, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    let ontology = match args.get(1) {
        Some(Value::Str(s)) => s.as_str(),
        _ => "GO_Biological_Process_2023",
    };

    // Built-in GO term database (~50 major biological processes)
    let go_terms: Vec<(&str, &str, &[&str])> = match ontology {
        "GO_Molecular_Function_2023" => go_molecular_function_terms(),
        "GO_Cellular_Component_2023" => go_cellular_component_terms(),
        "KEGG_2021_Human" => kegg_pathway_terms(),
        _ => go_biological_process_terms(), // default
    };

    let gene_set: std::collections::BTreeSet<String> = gene_list.iter().cloned().collect();
    let n_input = gene_set.len();
    let n_bg: usize = 20000; // approximate human protein-coding gene count

    let mut results: Vec<(f64, Value)> = Vec::new();
    for (go_id, term_name, term_genes) in &go_terms {
        let term_set: HashSet<&str> = term_genes.iter().copied().collect();
        let overlap: Vec<String> = gene_set
            .iter()
            .filter(|g| term_set.contains(g.as_str()))
            .cloned()
            .collect();
        if overlap.is_empty() {
            continue;
        }

        let k = overlap.len();
        let n = term_genes.len();
        // Binomial approximation of hypergeometric p-value
        let p = n as f64 / n_bg as f64;
        let expected = n_input as f64 * p;
        let pvalue = if (k as f64) > expected {
            // Poisson approximation: P(X >= k) where X ~ Poisson(expected)
            poisson_sf(k, expected)
        } else {
            1.0
        };

        let mut fields = RecordMap::new();
        fields.insert("term_id".to_string(), Value::Str(go_id.to_string()));
        fields.insert("term".to_string(), Value::Str(term_name.to_string()));
        fields.insert("pvalue".to_string(), Value::Float(pvalue));
        fields.insert("overlap".to_string(), Value::Str(format!("{}/{}", k, n)));
        fields.insert(
            "genes".to_string(),
            Value::List(
                overlap
                    .iter()
                    .map(|g| Value::Str(g.clone()))
                    .collect::<Vec<_>>()
                    .into(),
            ),
        );

        results.push((pvalue, Value::Record((fields).into())));
    }

    // Sort by p-value ascending
    results.sort_by(|a, b| a.0.order(&b.0));

    // Apply Benjamini-Hochberg correction and take top 20
    let n_tests = results.len().max(1);
    let final_results: Vec<Value> = results
        .into_iter()
        .take(20)
        .enumerate()
        .map(|(i, (_pval, val))| {
            if let Value::Record(mut fields) = val {
                let raw_p = match fields.get("pvalue") {
                    Some(Value::Float(f)) => *f,
                    _ => 1.0,
                };
                let adj_p = (raw_p * n_tests as f64 / (i + 1) as f64).min(1.0);
                std::sync::Arc::make_mut(&mut fields)
                    .insert("adjusted_pvalue".to_string(), Value::Float(adj_p));
                Value::Record(fields)
            } else {
                val
            }
        })
        .collect();

    Ok(Value::List((final_results).into()))
}

/// Poisson survival function: P(X >= k) where X ~ Poisson(lambda)
fn poisson_sf(k: usize, lambda: f64) -> f64 {
    if lambda <= 0.0 {
        return if k == 0 { 1.0 } else { 0.0 };
    }
    if k == 0 {
        return 1.0;
    }
    // The lower incomplete gamma function at (k, lambda) is this tail itself;
    // one minus the sum of the other terms is 0 once the tail is below 1e-16.
    bl_core::bio_core::stats_ops::regularized_gamma_p(k as f64, lambda)
}

fn go_biological_process_terms() -> Vec<(&'static str, &'static str, &'static [&'static str])> {
    vec![
        (
            "GO:0006915",
            "apoptotic process",
            &[
                "TP53", "BCL2", "BAX", "CASP3", "CASP9", "BID", "BCL2L1", "XIAP", "CYCS", "APAF1",
            ],
        ),
        (
            "GO:0006281",
            "DNA repair",
            &[
                "BRCA1", "BRCA2", "ATM", "ATR", "RAD51", "XRCC1", "PARP1", "MLH1", "MSH2", "CHEK2",
            ],
        ),
        (
            "GO:0008283",
            "cell proliferation",
            &[
                "MYC", "CCND1", "CDK4", "CDK6", "RB1", "E2F1", "CDKN2A", "PCNA", "MCM2", "MCM7",
            ],
        ),
        (
            "GO:0007049",
            "cell cycle",
            &[
                "CDK1", "CDK2", "CCNA2", "CCNB1", "CCNE1", "CDC25A", "CDC25C", "PLK1", "AURKA",
                "AURKB",
            ],
        ),
        (
            "GO:0006468",
            "protein phosphorylation",
            &[
                "AKT1", "MAPK1", "MAPK3", "SRC", "EGFR", "ERBB2", "JAK2", "ABL1", "BRAF", "RAF1",
            ],
        ),
        (
            "GO:0007165",
            "signal transduction",
            &[
                "KRAS", "HRAS", "NRAS", "PIK3CA", "PTEN", "AKT1", "MTOR", "MAPK1", "STAT3", "JAK2",
            ],
        ),
        (
            "GO:0006955",
            "immune response",
            &[
                "TNF", "IL6", "IL1B", "IFNG", "IL10", "CD4", "CD8A", "FOXP3", "TLR4", "NFKB1",
            ],
        ),
        (
            "GO:0006954",
            "inflammatory response",
            &[
                "TNF", "IL6", "IL1B", "IL8", "CCL2", "COX2", "PTGS2", "NLRP3", "CXCL8", "NFKB1",
            ],
        ),
        (
            "GO:0006260",
            "DNA replication",
            &[
                "PCNA", "MCM2", "MCM3", "MCM4", "MCM5", "MCM6", "MCM7", "POLA1", "POLE", "RFC1",
            ],
        ),
        (
            "GO:0006412",
            "translation",
            &[
                "EIF4E", "EIF4G1", "EIF2S1", "MTOR", "RPS6", "EEF2", "RPS6KB1", "EIF3A", "EIF5A",
                "RPL5",
            ],
        ),
        (
            "GO:0006351",
            "transcription, DNA-templated",
            &[
                "TP53", "MYC", "JUN", "FOS", "SP1", "CTCF", "YY1", "TFIIB", "POLR2A", "MED1",
            ],
        ),
        (
            "GO:0016032",
            "viral process",
            &[
                "ACE2", "TMPRSS2", "IFNAR1", "IFNB1", "MX1", "OAS1", "ISG15", "BST2", "TRIM25",
                "IRF3",
            ],
        ),
        (
            "GO:0007596",
            "blood coagulation",
            &[
                "F2", "F5", "F7", "F8", "F9", "F10", "F11", "FGA", "FGB", "VWF",
            ],
        ),
        (
            "GO:0042981",
            "regulation of apoptotic process",
            &[
                "BCL2", "MCL1", "BCL2L1", "BAX", "BAK1", "BIM", "PUMA", "NOXA", "SURVIVIN", "FLIP",
            ],
        ),
        (
            "GO:0001525",
            "angiogenesis",
            &[
                "VEGFA", "VEGFR2", "FGF2", "ANGPT1", "ANGPT2", "HIF1A", "DLL4", "NOTCH1", "NRP1",
                "ENG",
            ],
        ),
        (
            "GO:0008284",
            "positive regulation of cell proliferation",
            &[
                "EGF", "EGFR", "PDGFB", "FGF2", "IGF1", "ERBB2", "MET", "KIT", "FGFR1", "FGFR2",
            ],
        ),
        (
            "GO:0043065",
            "positive regulation of apoptotic process",
            &[
                "TP53", "BAX", "BID", "BAK1", "CASP8", "FAS", "FASLG", "TRAIL", "DR5", "APAF1",
            ],
        ),
        (
            "GO:0006935",
            "chemotaxis",
            &[
                "CXCL12", "CXCR4", "CCL2", "CCR2", "CCL5", "CCR5", "CXCL8", "CXCR2", "CCL19",
                "CCR7",
            ],
        ),
        (
            "GO:0030154",
            "cell differentiation",
            &[
                "NOTCH1", "WNT3A", "BMP4", "SHH", "SOX2", "PAX6", "GATA1", "PU1", "RUNX1", "MYOD1",
            ],
        ),
        (
            "GO:0001666",
            "response to hypoxia",
            &[
                "HIF1A", "EPAS1", "VHL", "PHD2", "EPO", "VEGFA", "GLUT1", "LDHA", "PDK1", "CA9",
            ],
        ),
        (
            "GO:0006629",
            "lipid metabolic process",
            &[
                "FASN", "ACACA", "HMGCR", "SREBF1", "PPARG", "PPARA", "ACOX1", "CPT1A", "LIPE",
                "DGAT1",
            ],
        ),
        (
            "GO:0006811",
            "ion transport",
            &[
                "SCN5A", "KCNQ1", "KCNH2", "CACNA1C", "CFTR", "SLC12A1", "ATP1A1", "CLCN1",
                "TRPV1", "KCNJ11",
            ],
        ),
        (
            "GO:0006814",
            "sodium ion transport",
            &[
                "SCN1A", "SCN2A", "SCN5A", "SCN9A", "SLC9A1", "SLC5A1", "SLC5A2", "ENaC", "ATP1A1",
                "SCN8A",
            ],
        ),
        (
            "GO:0007399",
            "nervous system development",
            &[
                "BDNF", "NGF", "NTRK2", "NTRK1", "GDNF", "NRXN1", "NLGN1", "DISC1", "DSCAM",
                "ROBO1",
            ],
        ),
        (
            "GO:0006695",
            "cholesterol biosynthetic process",
            &[
                "HMGCR", "HMGCS1", "SQLE", "FDFT1", "DHCR7", "DHCR24", "CYP51A1", "SREBF2",
                "ACAT2", "MVK",
            ],
        ),
        (
            "GO:0055114",
            "oxidation-reduction process",
            &[
                "SOD1", "SOD2", "CAT", "GPX1", "GSR", "NQO1", "TXNRD1", "CYP1A1", "CYP3A4", "ALDH2",
            ],
        ),
        (
            "GO:0007155",
            "cell adhesion",
            &[
                "CDH1", "CDH2", "ITGB1", "ITGA5", "ICAM1", "VCAM1", "SELE", "SELL", "CD44", "EPCAM",
            ],
        ),
        (
            "GO:0016055",
            "Wnt signaling pathway",
            &[
                "WNT1", "WNT3A", "CTNNB1", "APC", "GSK3B", "AXIN1", "LEF1", "TCF7", "FZD1", "LRP6",
            ],
        ),
        (
            "GO:0007219",
            "Notch signaling pathway",
            &[
                "NOTCH1", "NOTCH2", "NOTCH3", "JAG1", "JAG2", "DLL1", "DLL4", "HES1", "HEY1",
                "RBPJ",
            ],
        ),
        (
            "GO:0048015",
            "phosphatidylinositol-mediated signaling",
            &[
                "PIK3CA", "PIK3R1", "PTEN", "AKT1", "AKT2", "PDK1", "MTOR", "INPP5D", "PIK3CB",
                "PIK3CD",
            ],
        ),
        (
            "GO:0006950",
            "response to stress",
            &[
                "HSP90AA1", "HSPA1A", "HSP90B1", "DNAJB1", "HSPA5", "HSPB1", "ATF4", "DDIT3",
                "XBP1", "ATF6",
            ],
        ),
        (
            "GO:0006805",
            "xenobiotic metabolic process",
            &[
                "CYP1A1", "CYP1A2", "CYP2D6", "CYP3A4", "CYP2C9", "CYP2C19", "UGT1A1", "GSTM1",
                "GSTP1", "NAT2",
            ],
        ),
        (
            "GO:0000723",
            "telomere maintenance",
            &[
                "TERT", "TERC", "POT1", "TRF1", "TRF2", "TIN2", "TPP1", "RAP1", "RTEL1", "DKC1",
            ],
        ),
        (
            "GO:0006302",
            "double-strand break repair",
            &[
                "BRCA1", "BRCA2", "RAD51", "RAD50", "MRE11", "NBS1", "XRCC4", "LIG4", "53BP1",
                "RIF1",
            ],
        ),
        (
            "GO:0045944",
            "positive regulation of transcription by RNA pol II",
            &[
                "MYC", "JUN", "FOS", "RELA", "SP1", "CREB1", "SRF", "ETS1", "STAT1", "STAT3",
            ],
        ),
        (
            "GO:0000278",
            "mitotic cell cycle",
            &[
                "CDK1", "CCNB1", "PLK1", "AURKA", "BUB1", "MAD2L1", "CDC20", "APC", "CENPE",
                "KIF11",
            ],
        ),
        (
            "GO:0001837",
            "epithelial to mesenchymal transition",
            &[
                "SNAI1", "SNAI2", "TWIST1", "ZEB1", "ZEB2", "CDH1", "CDH2", "VIM", "TGFB1", "FOXC2",
            ],
        ),
        (
            "GO:0006270",
            "DNA replication initiation",
            &[
                "ORC1", "ORC2", "ORC3", "ORC4", "ORC5", "ORC6", "CDC6", "CDT1", "MCM2", "MCM4",
            ],
        ),
        (
            "GO:0045087",
            "innate immune response",
            &[
                "TLR2", "TLR3", "TLR4", "TLR7", "TLR9", "MYD88", "STING", "CGAS", "RIG1", "MAVS",
            ],
        ),
        (
            "GO:0006979",
            "response to oxidative stress",
            &[
                "NFE2L2", "KEAP1", "SOD1", "SOD2", "CAT", "GPX1", "HMOX1", "NQO1", "TXNRD1",
                "PRDX1",
            ],
        ),
        (
            "GO:0006914",
            "autophagy",
            &[
                "BECN1", "ATG5", "ATG7", "ATG12", "LC3B", "ULK1", "SQSTM1", "MTOR", "AMPK", "VPS34",
            ],
        ),
        (
            "GO:0007169",
            "transmembrane receptor protein tyrosine kinase signaling",
            &[
                "EGFR", "ERBB2", "ERBB3", "PDGFRA", "FGFR1", "MET", "RET", "ALK", "ROS1", "KIT",
            ],
        ),
        (
            "GO:0006936",
            "muscle contraction",
            &[
                "MYH7", "MYH6", "TNNT2", "TNNI3", "TPM1", "ACTC1", "MYL2", "MYL3", "RYR2", "SCN5A",
            ],
        ),
        (
            "GO:0045893",
            "positive regulation of DNA transcription",
            &[
                "TP53", "RB1", "SMAD2", "SMAD3", "SMAD4", "TGFBR1", "TGFBR2", "BMP2", "BMP4",
                "RUNX2",
            ],
        ),
        (
            "GO:0006511",
            "ubiquitin-dependent protein catabolic process",
            &[
                "UBE2I", "UBA1", "UBE2D1", "UBR5", "MDM2", "FBXW7", "BTRC", "CUL1", "SKP2", "VHL",
            ],
        ),
        (
            "GO:0008380",
            "RNA splicing",
            &[
                "SF3B1", "U2AF1", "SRSF2", "ZRSR2", "PRPF8", "PRPF31", "SNRNP200", "HNRNPA1",
                "RBFOX2", "PTBP1",
            ],
        ),
        (
            "GO:0007186",
            "G protein-coupled receptor signaling",
            &[
                "GNAS", "GNAI1", "GNB1", "ADCY5", "ADRB1", "ADRB2", "DRD2", "HTR2A", "OPRM1",
                "GRM5",
            ],
        ),
        (
            "GO:0032496",
            "response to lipopolysaccharide",
            &[
                "TLR4", "MD2", "CD14", "MYD88", "IRAK1", "TRAF6", "NFKB1", "TNF", "IL6", "IL1B",
            ],
        ),
        (
            "GO:0043066",
            "negative regulation of apoptotic process",
            &[
                "BCL2", "BCL2L1", "MCL1", "XIAP", "BIRC5", "AKT1", "FLIP", "SURVIVIN", "IAP",
                "HSP70",
            ],
        ),
    ]
}

fn go_molecular_function_terms() -> Vec<(&'static str, &'static str, &'static [&'static str])> {
    vec![
        (
            "GO:0003677",
            "DNA binding",
            &[
                "TP53", "MYC", "JUN", "FOS", "SP1", "CTCF", "BRCA1", "ATM", "E2F1", "YY1",
            ],
        ),
        (
            "GO:0003723",
            "RNA binding",
            &[
                "FMR1", "HNRNPA1", "HNRNPC", "ELAVL1", "TARDBP", "FUS", "DICER1", "AGO2", "DDX3X",
                "PABPC1",
            ],
        ),
        (
            "GO:0004672",
            "protein kinase activity",
            &[
                "AKT1", "CDK2", "CDK4", "MAPK1", "MAPK3", "EGFR", "SRC", "ABL1", "BRAF", "JAK2",
            ],
        ),
        (
            "GO:0004842",
            "ubiquitin-protein transferase activity",
            &[
                "MDM2", "FBXW7", "RNF8", "UBE3A", "BRCA1", "VHL", "TRIM25", "NEDD4", "ITCH",
                "SMURF1",
            ],
        ),
        (
            "GO:0016301",
            "kinase activity",
            &[
                "PIK3CA", "PIK3CB", "PIK3CD", "AKT1", "AKT2", "MTOR", "RPS6KB1", "PDK1", "SGK1",
                "DYRK1A",
            ],
        ),
        (
            "GO:0003700",
            "DNA-binding transcription factor activity",
            &[
                "TP53", "MYC", "JUN", "FOS", "STAT3", "RELA", "SP1", "ETS1", "GATA1", "PAX6",
            ],
        ),
        (
            "GO:0005524",
            "ATP binding",
            &[
                "ABCB1", "ABCG2", "HSP90AA1", "HSPA1A", "CFTR", "ACTB", "MYH7", "KIF11", "SMC1A",
                "SMC3",
            ],
        ),
        (
            "GO:0004674",
            "protein serine/threonine kinase activity",
            &[
                "BRAF", "RAF1", "MAP2K1", "CDK1", "CDK2", "CHEK1", "CHEK2", "PLK1", "AURKA", "NEK2",
            ],
        ),
        (
            "GO:0046872",
            "metal ion binding",
            &[
                "SOD1", "CA2", "ACE", "ACE2", "MMP2", "MMP9", "ADAM17", "HDAC1", "HDAC2", "HDAC3",
            ],
        ),
        (
            "GO:0003682",
            "chromatin binding",
            &[
                "BRD4", "BRD2", "SMARCA4", "SMARCB1", "ARID1A", "EZH2", "KMT2A", "KDM5A", "BAZ2A",
                "CHD4",
            ],
        ),
    ]
}

fn go_cellular_component_terms() -> Vec<(&'static str, &'static str, &'static [&'static str])> {
    vec![
        (
            "GO:0005634",
            "nucleus",
            &[
                "TP53", "RB1", "MYC", "BRCA1", "BRCA2", "ATM", "ATR", "CTCF", "PCNA", "RAD51",
            ],
        ),
        (
            "GO:0005737",
            "cytoplasm",
            &[
                "AKT1", "MAPK1", "MAPK3", "SRC", "KRAS", "HRAS", "PTEN", "HSP90AA1", "ACTB", "TUBB",
            ],
        ),
        (
            "GO:0005886",
            "plasma membrane",
            &[
                "EGFR", "ERBB2", "CDH1", "ITGB1", "CD44", "EPCAM", "CFTR", "SCN5A", "KCNQ1", "ACE2",
            ],
        ),
        (
            "GO:0005739",
            "mitochondrion",
            &[
                "BCL2", "BAX", "CYCS", "SOD2", "COX4I1", "VDAC1", "MFN1", "MFN2", "DRP1", "PINK1",
            ],
        ),
        (
            "GO:0005783",
            "endoplasmic reticulum",
            &[
                "HSPA5", "CANX", "CALR", "SEC61A1", "ATF6", "IRE1", "XBP1", "PDIA3", "UGGT1",
                "ERO1A",
            ],
        ),
        (
            "GO:0005794",
            "Golgi apparatus",
            &[
                "GOLPH3", "GM130", "GOLGA2", "RAB1A", "SEC23A", "COPI", "COPII", "MAN1A1",
                "B4GALT1", "ST6GAL1",
            ],
        ),
        (
            "GO:0005829",
            "cytosol",
            &[
                "GAPDH", "LDHA", "PKM", "ENO1", "TPI1", "ALDOA", "PFK1", "HK2", "GPI", "PGAM1",
            ],
        ),
        (
            "GO:0000775",
            "chromosome, centromeric region",
            &[
                "CENPA", "CENPB", "CENPC", "CENPF", "CENPE", "INCENP", "AURKB", "BUB1", "MAD2L1",
                "NDC80",
            ],
        ),
        (
            "GO:0005694",
            "chromosome",
            &[
                "SMC1A", "SMC3", "RAD21", "STAG1", "CTCF", "H3F3A", "H2AFX", "TOP2A", "TERT",
                "TERC",
            ],
        ),
        (
            "GO:0005576",
            "extracellular region",
            &[
                "TNF", "IL6", "IL1B", "VEGFA", "EGF", "FGF2", "TGFB1", "BMP2", "WNT3A", "SHH",
            ],
        ),
    ]
}

fn kegg_pathway_terms() -> Vec<(&'static str, &'static str, &'static [&'static str])> {
    vec![
        (
            "hsa05200",
            "Pathways in cancer",
            &[
                "TP53", "KRAS", "PIK3CA", "AKT1", "EGFR", "BRAF", "MYC", "PTEN", "RB1", "CDKN2A",
            ],
        ),
        (
            "hsa04110",
            "Cell cycle",
            &[
                "CDK1", "CDK2", "CDK4", "CDK6", "CCND1", "CCNE1", "RB1", "TP53", "CDKN1A", "E2F1",
            ],
        ),
        (
            "hsa04151",
            "PI3K-Akt signaling",
            &[
                "PIK3CA", "PIK3R1", "AKT1", "AKT2", "PTEN", "MTOR", "PDK1", "GSK3B", "BAD", "FOXO3",
            ],
        ),
        (
            "hsa04010",
            "MAPK signaling",
            &[
                "KRAS", "HRAS", "NRAS", "BRAF", "RAF1", "MAP2K1", "MAPK1", "MAPK3", "JUN", "FOS",
            ],
        ),
        (
            "hsa04064",
            "NF-kappa B signaling",
            &[
                "NFKB1", "RELA", "IKBKB", "IKBKG", "TRAF2", "TRAF6", "TNF", "IL1B", "TLR4", "MYD88",
            ],
        ),
        (
            "hsa04310",
            "Wnt signaling",
            &[
                "WNT1", "WNT3A", "CTNNB1", "APC", "GSK3B", "AXIN1", "FZD1", "LRP6", "DVL1", "TCF7",
            ],
        ),
        (
            "hsa04330",
            "Notch signaling",
            &[
                "NOTCH1", "NOTCH2", "JAG1", "JAG2", "DLL1", "DLL4", "HES1", "HEY1", "RBPJ", "MAML1",
            ],
        ),
        (
            "hsa04350",
            "TGF-beta signaling",
            &[
                "TGFB1", "TGFB2", "TGFBR1", "TGFBR2", "SMAD2", "SMAD3", "SMAD4", "SMAD7", "BMP2",
                "BMP4",
            ],
        ),
        (
            "hsa04630",
            "JAK-STAT signaling",
            &[
                "JAK1", "JAK2", "JAK3", "TYK2", "STAT1", "STAT3", "STAT5A", "STAT5B", "SOCS1",
                "SOCS3",
            ],
        ),
        (
            "hsa04210",
            "Apoptosis",
            &[
                "CASP3", "CASP8", "CASP9", "BAX", "BCL2", "BID", "CYCS", "APAF1", "XIAP", "FAS",
            ],
        ),
        (
            "hsa03030",
            "DNA replication",
            &[
                "MCM2", "MCM3", "MCM4", "MCM5", "MCM6", "MCM7", "PCNA", "POLA1", "POLE", "RFC1",
            ],
        ),
        (
            "hsa03410",
            "Base excision repair",
            &[
                "OGG1", "MUTYH", "UNG", "APEX1", "XRCC1", "POLB", "LIG3", "PARP1", "FEN1", "NEIL1",
            ],
        ),
        (
            "hsa03420",
            "Nucleotide excision repair",
            &[
                "XPA", "XPB", "XPC", "XPD", "XPF", "XPG", "ERCC1", "DDB1", "DDB2", "CSA",
            ],
        ),
        (
            "hsa03430",
            "Mismatch repair",
            &[
                "MLH1", "MSH2", "MSH6", "PMS2", "MSH3", "EXO1", "PCNA", "RFC1", "LIG1", "POLD1",
            ],
        ),
        (
            "hsa04115",
            "p53 signaling",
            &[
                "TP53", "MDM2", "MDM4", "CDKN1A", "BAX", "PUMA", "NOXA", "GADD45A", "SESN2",
                "TIGAR",
            ],
        ),
    ]
}

// ── fetch_sra() — query SRA metadata via NCBI E-utilities ───────────

fn builtin_fetch_sra(args: &[Value]) -> Result<Value> {
    let accession = require_str(&args[0], "fetch_sra")?;

    // Search SRA
    let search_url = format!(
        "https://eutils.ncbi.nlm.nih.gov/entrez/eutils/esearch.fcgi?db=sra&term={}&retmode=json",
        url_encode(&accession)
    );
    let search_json = fetch_json(&search_url)?;
    let id_list = search_json
        .pointer("/esearchresult/idlist")
        .and_then(|v| v.as_array());
    let sra_id = match id_list.and_then(|arr| arr.first()).and_then(|v| v.as_str()) {
        Some(id) => id.to_string(),
        None => {
            let mut fields = RecordMap::new();
            fields.insert("accession".to_string(), Value::Str(accession));
            fields.insert(
                "error".to_string(),
                Value::Str("no SRA results found".to_string()),
            );
            fields.insert("title".to_string(), Value::Nil);
            fields.insert("platform".to_string(), Value::Nil);
            fields.insert("strategy".to_string(), Value::Nil);
            fields.insert("source".to_string(), Value::Nil);
            fields.insert("organism".to_string(), Value::Nil);
            fields.insert("total_runs".to_string(), Value::Nil);
            fields.insert("total_bases".to_string(), Value::Nil);
            fields.insert("download_cmd".to_string(), Value::Nil);
            return Ok(Value::Record((fields).into()));
        }
    };

    // Fetch summary
    let summary_url = format!(
        "https://eutils.ncbi.nlm.nih.gov/entrez/eutils/esummary.fcgi?db=sra&id={sra_id}&retmode=json"
    );
    let summary_json = fetch_json(&summary_url)?;
    let data = summary_json
        .pointer(&format!("/result/{sra_id}"))
        .cloned()
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));

    let mut fields = RecordMap::new();
    fields.insert("accession".to_string(), Value::Str(accession.clone()));
    fields.insert("title".to_string(), json_str(&data, "title"));

    // SRA expxml often contains embedded XML in a string field; extract what we can
    let expxml = data.get("expxml").and_then(|v| v.as_str()).unwrap_or("");

    // Extract platform from expxml
    let platform = extract_xml_attr(expxml, "Platform", "instrument_model")
        .or_else(|| extract_xml_tag(expxml, "Platform"))
        .unwrap_or_default();
    fields.insert(
        "platform".to_string(),
        if platform.is_empty() {
            Value::Nil
        } else {
            Value::Str(platform)
        },
    );

    // Extract strategy
    let strategy = extract_xml_tag(expxml, "Library_Strategy").unwrap_or_default();
    fields.insert(
        "strategy".to_string(),
        if strategy.is_empty() {
            Value::Nil
        } else {
            Value::Str(strategy)
        },
    );

    // Extract source
    let source = extract_xml_tag(expxml, "Library_Source").unwrap_or_default();
    fields.insert(
        "source".to_string(),
        if source.is_empty() {
            Value::Nil
        } else {
            Value::Str(source)
        },
    );

    // Extract organism
    let organism = extract_xml_attr(expxml, "Organism", "ScientificName")
        .or_else(|| extract_xml_tag(expxml, "Organism"))
        .unwrap_or_default();
    fields.insert(
        "organism".to_string(),
        if organism.is_empty() {
            Value::Nil
        } else {
            Value::Str(organism)
        },
    );

    // Runs info from the runs field
    let runs = data.get("runs").and_then(|v| v.as_str()).unwrap_or("");
    let run_count = runs.matches("<Run").count();
    fields.insert("total_runs".to_string(), Value::Int(run_count as i64));

    // Extract total bases from runs XML
    let total_bases = extract_xml_attr(runs, "Run", "total_bases")
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);
    fields.insert(
        "total_bases".to_string(),
        if total_bases > 0 {
            Value::Int(total_bases)
        } else {
            Value::Nil
        },
    );

    // Build download command
    fields.insert(
        "download_cmd".to_string(),
        Value::Str(format!("fasterq-dump {} --split-3 -e 8", accession)),
    );

    Ok(Value::Record((fields).into()))
}

/// Simple XML attribute extraction: find `<tag ... attr="value"` and return value
fn extract_xml_attr(xml: &str, tag: &str, attr: &str) -> Option<String> {
    let tag_start = xml.find(&format!("<{}", tag))?;
    let rest = &xml[tag_start..];
    let tag_end = rest.find('>')?;
    let tag_content = &rest[..tag_end];
    let attr_pattern = format!("{}=\"", attr);
    let attr_start = tag_content.find(&attr_pattern)?;
    let value_start = attr_start + attr_pattern.len();
    let value_end = tag_content[value_start..].find('"')?;
    Some(tag_content[value_start..value_start + value_end].to_string())
}

/// Simple XML tag content extraction: `<Tag>content</Tag>` → content
fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{}", tag);
    let close = format!("</{}", tag);
    let start_pos = xml.find(&open)?;
    let rest = &xml[start_pos..];
    let content_start = rest.find('>')? + 1;
    let content_end = rest.find(&close)?;
    if content_start < content_end {
        Some(rest[content_start..content_end].trim().to_string())
    } else {
        None
    }
}

// ── blast_remote() — submit to NCBI BLAST and return RID ────────────

fn builtin_blast_remote(args: &[Value]) -> Result<Value> {
    let sequence = get_seq_data_or_str(&args[0], "blast_remote")?;
    let database = match args.get(1) {
        Some(Value::Str(s)) => s.clone(),
        _ => "nt".to_string(),
    };

    // Determine program from sequence content
    let program = if sequence
        .chars()
        .all(|c| matches!(c.to_ascii_uppercase(), 'A' | 'T' | 'G' | 'C' | 'N' | 'U'))
    {
        "blastn"
    } else {
        "blastp"
    };

    // Submit BLAST request via PUT
    let submit_url = format!(
        "https://blast.ncbi.nlm.nih.gov/blast/Blast.cgi?CMD=Put&PROGRAM={}&DATABASE={}&QUERY={}",
        program,
        url_encode(&database),
        url_encode(&sequence),
    );

    let mut fields = RecordMap::new();
    fields.insert("program".to_string(), Value::Str(program.to_string()));
    fields.insert("database".to_string(), Value::Str(database));
    fields.insert(
        "query_length".to_string(),
        Value::Int(sequence.len() as i64),
    );

    // Try to submit and parse the RID
    if let Some(result) = crate::csv::fetch_url_text(&submit_url) {
        match result {
            Ok(text) => {
                // Parse RID from the response (HTML/text format)
                // Look for: RID = XXXXXXXX
                let rid = text
                    .lines()
                    .find(|line| line.trim().starts_with("RID"))
                    .and_then(|line| line.split('=').nth(1).map(|s| s.trim().to_string()))
                    .or_else(|| {
                        // Also try QBlastInfo format
                        text.find("RID = ").map(|pos| {
                            let start = pos + 6;
                            let end = text[start..]
                                .find('\n')
                                .map(|e| start + e)
                                .unwrap_or(text.len());
                            text[start..end].trim().to_string()
                        })
                    });

                match rid {
                    Some(rid) if !rid.is_empty() => {
                        fields.insert("rid".to_string(), Value::Str(rid.clone()));
                        fields.insert("submitted".to_string(), Value::Bool(true));
                        fields.insert(
                            "status_url".to_string(),
                            Value::Str(format!(
                                "https://blast.ncbi.nlm.nih.gov/blast/Blast.cgi?CMD=Get&RID={}&FORMAT_TYPE=JSON2",
                                rid
                            )),
                        );
                        fields.insert(
                            "results_url".to_string(),
                            Value::Str(format!(
                                "https://blast.ncbi.nlm.nih.gov/Blast.cgi?CMD=Get&RID={}&FORMAT_TYPE=Text",
                                rid
                            )),
                        );
                    }
                    _ => {
                        fields.insert("rid".to_string(), Value::Nil);
                        fields.insert("submitted".to_string(), Value::Bool(false));
                        fields.insert(
                            "error".to_string(),
                            Value::Str("could not parse RID from BLAST response".to_string()),
                        );
                        fields.insert("status_url".to_string(), Value::Nil);
                        fields.insert("results_url".to_string(), Value::Nil);
                    }
                }
            }
            Err(e) => {
                fields.insert("rid".to_string(), Value::Nil);
                fields.insert("submitted".to_string(), Value::Bool(false));
                fields.insert(
                    "error".to_string(),
                    Value::Str(format!("BLAST submission failed: {e}")),
                );
                fields.insert("status_url".to_string(), Value::Nil);
                fields.insert("results_url".to_string(), Value::Nil);
            }
        }
    } else {
        fields.insert("rid".to_string(), Value::Nil);
        fields.insert("submitted".to_string(), Value::Bool(false));
        fields.insert(
            "error".to_string(),
            Value::Str("no fetch hook available (network not configured)".to_string()),
        );
        fields.insert("status_url".to_string(), Value::Nil);
        fields.insert("results_url".to_string(), Value::Nil);
    }

    Ok(Value::Record((fields).into()))
}

// ── Helper functions ────────────────────────────────────────────────

fn builtin_base_counts(val: &Value) -> Result<Value> {
    // A protein's letters are amino acids: its A, C, G and T are alanine,
    // cysteine, glycine and threonine, and counting them as bases is wrong.
    if let Value::Protein(_) = val {
        return Err(BioLangError::type_error(
            "base_counts() counts the bases of DNA or RNA, and a protein has none",
            None,
        ));
    }
    let data = get_seq_data(val, "base_counts")?;
    let mut counts: HashMap<char, i64> = HashMap::new();
    for c in data.chars() {
        *counts.entry(c).or_insert(0) += 1;
    }

    let mut result = RecordMap::new();
    let bases = match val {
        Value::DNA(_) => vec!['A', 'T', 'G', 'C', 'N'],
        Value::RNA(_) => vec!['A', 'U', 'G', 'C', 'N'],
        _ => vec!['A', 'T', 'G', 'C', 'N'],
    };
    for b in bases {
        result.insert(b.to_string(), Value::Int(*counts.get(&b).unwrap_or(&0)));
    }
    result.insert(
        "GC".to_string(),
        Value::Float(bl_core::bio_core::seq_ops::gc_content(&data)),
    );
    result.insert("total".to_string(), Value::Int(data.len() as i64));
    Ok(Value::Record((result).into()))
}

fn require_str(val: &Value, func: &str) -> Result<String> {
    match val {
        Value::Str(s) => Ok(s.clone()),
        other => Err(BioLangError::type_error(
            format!("{func}() requires Str, got {}", other.type_of()),
            None,
        )),
    }
}

fn require_int(val: &Value, func: &str) -> Result<i64> {
    match val {
        Value::Int(n) => Ok(*n),
        other => Err(BioLangError::type_error(
            format!(
                "{func}() requires Int, got {}{}",
                other.type_of(),
                other.int_hint()
            ),
            None,
        )),
    }
}

fn require_dna<'a>(val: &'a Value, func: &str) -> Result<&'a BioSequence> {
    match val {
        Value::DNA(seq) => Ok(seq),
        other => Err(BioLangError::type_error(
            format!("{func}() requires DNA, got {}", other.type_of()),
            None,
        )),
    }
}

fn require_rna_or_dna<'a>(val: &'a Value, func: &str) -> Result<&'a BioSequence> {
    match val {
        Value::DNA(seq) | Value::RNA(seq) => Ok(seq),
        other => Err(BioLangError::type_error(
            format!("{func}() requires DNA or RNA, got {}", other.type_of()),
            None,
        )),
    }
}

fn require_nucleic<'a>(val: &'a Value, func: &str) -> Result<&'a BioSequence> {
    match val {
        Value::DNA(seq) | Value::RNA(seq) => Ok(seq),
        other => Err(BioLangError::type_error(
            format!("{func}() requires DNA or RNA, got {}", other.type_of()),
            None,
        )),
    }
}

// ── scan_bio(text) — detect biological entities in text ──────────────

fn builtin_scan_bio(args: &[Value]) -> Result<Value> {
    let text = require_str(&args[0], "scan_bio")?;

    let mut genes = Vec::new();
    let mut variants = Vec::new();
    let mut accessions = Vec::new();
    let mut species = Vec::new();
    let mut files = Vec::new();
    let mut seen = HashSet::new();

    // --- Gene detection ---
    let gene_set: HashSet<&str> = [
        "TP53", "BRCA1", "BRCA2", "PTEN", "RB1", "APC", "VHL", "KRAS", "NRAS", "BRAF", "PIK3CA",
        "EGFR", "ERBB2", "HER2", "ALK", "RET", "MET", "ROS1", "MYC", "MYCN", "CDKN2A", "CDK4",
        "CDK6", "MDM2", "ATM", "ATR", "CHEK2", "PALB2", "RAD51", "MLH1", "MSH2", "MSH6", "PMS2",
        "JAK2", "FLT3", "KIT", "ABL1", "BCR", "NOTCH1", "CTNNB1", "SMAD4", "STK11", "NF1", "NF2",
        "IDH1", "IDH2", "DNMT3A", "TET2", "NPM1", "RUNX1", "WT1", "TERT", "FGFR1", "FGFR2",
        "FGFR3", "MTOR", "AKT1", "EZH2", "ARID1A", "BCL2", "BCL6", "BTK", "CFTR", "HTT", "DMD",
        "GBA", "LRRK2", "SNCA", "APP", "APOE", "HBB", "MTHFR", "CYP2D6", "ACE2", "GAPDH", "ACTB",
        "VEGFA", "TNF", "IL6", "STAT3", "SOX2", "FOXL2", "SHH", "PDGFRA", "MAP2K1", "CCND1",
        "CCNE1", "PBRM1", "SETD2", "KDM6A", "TSC1", "TSC2", "BAP1", "SMARCB1", "DICER1", "POLE",
        "POLD1", "RAD51C", "RAD51D", "BRIP1", "BARD1", "FANCA", "FANCC", "NBN", "MRE11", "SMN1",
        "SMN2", "PKD1", "PKD2", "F5", "F2", "SERPINA1", "VKORC1", "TPMT", "NUDT15", "DPYD",
        "UGT1A1", "CYP2C19", "CYP3A4", "SLCO1B1", "PSEN1", "PSEN2", "MAPT", "GRN", "C9orf72",
        "SOD1", "FUS", "TARDBP", "HBA1", "HBA2", "G6PD", "GATA1", "GATA2", "CEBPA", "SPI1", "PAX5",
        "CD79A", "CD79B", "MYD88", "CARD11", "PLCG2", "IL2", "IL7", "IFNG", "TGFB1", "SMAD2",
        "SMAD3", "BMP4", "WNT1", "WNT3A", "GLI1", "PTCH1", "SMO", "TMPRSS2", "FMR1", "NAT2",
        "ABCB1",
    ]
    .iter()
    .copied()
    .collect();

    // Exclude common English words that look like gene symbols
    let exclude: HashSet<&str> = [
        "THE", "AND", "FOR", "NOT", "WITH", "FROM", "BUT", "ALL", "ARE", "WAS", "SET", "MAP",
        "LET", "RUN", "USE", "AGE", "END", "TOP", "CAN", "MAY", "HAS", "HAD", "BEEN", "HAVE",
        "THAT", "THIS", "WILL", "HER", "HIS",
    ]
    .iter()
    .copied()
    .collect();

    let gene_re = regex::Regex::new(r"\b([A-Z][A-Z0-9]{1,9})\b").unwrap();
    for cap in gene_re.captures_iter(&text) {
        let s = &cap[1];
        if gene_set.contains(s) && !exclude.contains(s) && seen.insert(format!("g:{s}")) {
            genes.push(Value::Str(s.to_string()));
        }
    }

    // --- Variant detection ---
    // rsIDs
    let rs_re = regex::Regex::new(r"(?i)\b(rs\d{3,12})\b").unwrap();
    for cap in rs_re.captures_iter(&text) {
        let id = cap[1].to_lowercase();
        if seen.insert(format!("v:{id}")) {
            variants.push(Value::Str(id));
        }
    }
    // HGVS notation
    let hgvs_re = regex::Regex::new(r"\b((?:NM_|NP_|NC_)\d+(?:\.\d+)?:[cpg]\.\w+)\b").unwrap();
    for cap in hgvs_re.captures_iter(&text) {
        let id = cap[1].to_string();
        if seen.insert(format!("v:{id}")) {
            variants.push(Value::Str(id));
        }
    }
    // ClinVar VCV IDs
    let vcv_re = regex::Regex::new(r"\b(VCV\d{6,12})\b").unwrap();
    for cap in vcv_re.captures_iter(&text) {
        let id = cap[1].to_string();
        if seen.insert(format!("v:{id}")) {
            variants.push(Value::Str(id));
        }
    }

    // --- Accession detection ---
    let acc_patterns: Vec<regex::Regex> = vec![
        regex::Regex::new(r"\b(GSE\d{3,8})\b").unwrap(),
        regex::Regex::new(r"\b(GSM\d{3,8})\b").unwrap(),
        regex::Regex::new(r"\b(SRR\d{5,10})\b").unwrap(),
        regex::Regex::new(r"\b(SRP\d{5,10})\b").unwrap(),
        regex::Regex::new(r"\b(SRX\d{5,10})\b").unwrap(),
        regex::Regex::new(r"\b(ERR\d{5,10})\b").unwrap(),
        regex::Regex::new(r"\b(PRJNA\d{4,8})\b").unwrap(),
        regex::Regex::new(r"\b(PRJEB\d{4,8})\b").unwrap(),
        regex::Regex::new(r"\b(SAMN\d{6,10})\b").unwrap(),
        regex::Regex::new(r"\b(ENSG\d{11})\b").unwrap(),
        regex::Regex::new(r"\b(ENST\d{11})\b").unwrap(),
        regex::Regex::new(r"\b(NM_\d{6,9}(?:\.\d+)?)\b").unwrap(),
        regex::Regex::new(r"\b(GCA_\d{9}\.\d)\b").unwrap(),
        regex::Regex::new(r"\b(GCF_\d{9}\.\d)\b").unwrap(),
    ];
    for re in &acc_patterns {
        for cap in re.captures_iter(&text) {
            let id = cap[1].to_string();
            if seen.insert(format!("a:{id}")) {
                accessions.push(Value::Str(id));
            }
        }
    }

    // --- Species detection ---
    let species_patterns: Vec<(&str, regex::Regex)> = vec![
        (
            "Human",
            regex::Regex::new(r"(?i)\b(?:Homo sapiens|human)\b").unwrap(),
        ),
        (
            "Mouse",
            regex::Regex::new(r"(?i)\b(?:Mus musculus|mouse)\b").unwrap(),
        ),
        (
            "Rat",
            regex::Regex::new(r"(?i)\b(?:Rattus norvegicus)\b").unwrap(),
        ),
        (
            "Fruit fly",
            regex::Regex::new(r"(?i)\b(?:Drosophila melanogaster)\b").unwrap(),
        ),
        (
            "C. elegans",
            regex::Regex::new(r"(?i)\b(?:C\. elegans|Caenorhabditis elegans)\b").unwrap(),
        ),
        (
            "Zebrafish",
            regex::Regex::new(r"(?i)\b(?:Danio rerio|zebrafish)\b").unwrap(),
        ),
        (
            "Yeast",
            regex::Regex::new(r"(?i)\b(?:Saccharomyces cerevisiae|budding yeast)\b").unwrap(),
        ),
        (
            "E. coli",
            regex::Regex::new(r"(?i)\b(?:E\. coli|Escherichia coli)\b").unwrap(),
        ),
        (
            "Arabidopsis",
            regex::Regex::new(r"(?i)\b(?:Arabidopsis thaliana)\b").unwrap(),
        ),
    ];
    for (name, re) in &species_patterns {
        if re.is_match(&text) && seen.insert(format!("s:{name}")) {
            species.push(Value::Str(name.to_string()));
        }
    }

    // --- DOI detection ---
    let doi_re = regex::Regex::new(r"\b(10\.\d{4,9}/[^\s]{5,50})\b").unwrap();
    for cap in doi_re.captures_iter(&text) {
        let id = cap[1].trim_end_matches(['.', ',', ')', ';']).to_string();
        if seen.insert(format!("a:doi:{id}")) {
            accessions.push(Value::Str(id));
        }
    }

    // --- File URL detection (scan for bio file extensions in URLs) ---
    let url_re = regex::Regex::new(
        r"(https?://\S+\.(?:fasta|fa|fastq|fq|vcf|bed|gff|gtf|bam|sam|csv|tsv)(?:\.gz)?)",
    )
    .unwrap();
    for cap in url_re.captures_iter(&text) {
        let url = cap[1].to_string();
        if seen.insert(format!("f:{url}")) {
            files.push(Value::Str(url));
        }
    }

    let total = genes.len() + variants.len() + accessions.len() + species.len() + files.len();

    let mut result = RecordMap::new();
    result.insert("genes".to_string(), Value::List((genes).into()));
    result.insert("variants".to_string(), Value::List((variants).into()));
    result.insert("accessions".to_string(), Value::List((accessions).into()));
    result.insert("species".to_string(), Value::List((species).into()));
    result.insert("files".to_string(), Value::List((files).into()));
    result.insert("total".to_string(), Value::Int(total as i64));

    Ok(Value::Record((result).into()))
}

// ── read_pdf(path) — extract text from a PDF file ───────────────────

/// Run `work`, turning a panic inside it into an error the script can catch.
///
/// `pdf_extract` unwraps its own parse failures. A PDF it cannot follow - the
/// first real-world file tried here, a 2015 conference deck, hit
/// `Parse(InvalidContentStream)` - therefore does not return `Err`, it aborts
/// the process:
///
///   thread 'bl-main' panicked at pdf-extract-0.10.0/src/lib.rs:1578:
///   called `Result::unwrap()` on an `Err` value: Parse(InvalidContentStream)
///   main thread panicked: Any { .. }
///
/// So `read_pdf` had a careful error path that a malformed file walked straight
/// past, killing the interpreter and taking any unsaved work in a REPL or
/// notebook session with it. A library that panics on bad input needs the
/// boundary drawn here rather than trusted to it.
///
/// The panic hook is silenced for the duration, or the default one prints its
/// own stack notice before the caller ever sees a tidy error. That hook is
/// process-global, so a panic on another thread during this window loses its
/// message; the window is one function call over a byte slice, which is a fair
/// trade for not printing a Rust backtrace at someone who opened the wrong PDF.
#[cfg(all(not(target_arch = "wasm32"), feature = "native"))]
fn without_panicking<T>(who: &str, work: impl FnOnce() -> T + std::panic::UnwindSafe) -> Result<T> {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let outcome = std::panic::catch_unwind(work);
    std::panic::set_hook(previous);

    outcome.map_err(|payload| {
        // Panic payloads are almost always one of these two.
        let detail = payload
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| payload.downcast_ref::<&str>().copied())
            .unwrap_or("no further detail");
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("{who}(): the file could not be parsed ({detail})"),
            None,
        )
    })
}

fn builtin_read_pdf(args: &[Value]) -> Result<Value> {
    let _path = require_str(&args[0], "read_pdf")?;

    #[cfg(target_arch = "wasm32")]
    {
        return Err(BioLangError::runtime(
            ErrorKind::IOError,
            "read_pdf() requires the CLI: bl -e 'read_pdf(\"file.pdf\")'".to_string(),
            None,
        ));
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let path = std::path::Path::new(&_path);
        if !path.exists() {
            return Err(BioLangError::runtime(
                ErrorKind::IOError,
                format!("read_pdf(): file not found: {_path}"),
                None,
            ));
        }
        if path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            != Some("pdf".to_string())
        {
            return Err(BioLangError::runtime(
                ErrorKind::IOError,
                format!("read_pdf(): expected .pdf file, got: {_path}"),
                None,
            ));
        }

        #[cfg(feature = "native")]
        {
            bl_core::memory::ensure_file(path, "read_pdf()")?;
            let bytes = std::fs::read(path).map_err(|e| {
                BioLangError::runtime(ErrorKind::IOError, format!("read_pdf(): {e}"), None)
            })?;
            // Two failure modes, because the extractor uses both: an Err it
            // reports, and a panic it does not.
            let text =
                without_panicking("read_pdf", || pdf_extract::extract_text_from_mem(&bytes))?
                    .map_err(|e| {
                        BioLangError::runtime(
                            ErrorKind::IOError,
                            format!("read_pdf(): failed to extract text: {e}"),
                            None,
                        )
                    })?;
            Ok(Value::Str(text))
        }

        #[cfg(not(feature = "native"))]
        {
            Err(BioLangError::runtime(
                ErrorKind::IOError,
                "read_pdf() requires native mode (not available in WASM)".to_string(),
                None,
            ))
        }
    }
}

fn get_seq_data_or_str(val: &Value, func: &str) -> Result<String> {
    match val {
        Value::DNA(seq) | Value::RNA(seq) | Value::Protein(seq) => Ok(seq.data.clone()),
        // Sequence letters are ASCII, and these builtins count positions in
        // bytes: a letter such as "É" would put an index inside a character
        // and end the process, so it is an error here instead.
        Value::Str(s) => match s.chars().find(|c| !c.is_ascii()) {
            Some(letter) => Err(BioLangError::type_error(
                format!(
                    "{func}() reads a sequence, and the text has '{letter}', which is not a sequence letter"
                ),
                None,
            )),
            None => Ok(s.to_uppercase()),
        },
        other => Err(BioLangError::type_error(
            format!(
                "{func}() requires a sequence type or Str, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

fn get_seq_data(val: &Value, func: &str) -> Result<String> {
    match val {
        Value::DNA(seq) | Value::RNA(seq) | Value::Protein(seq) => Ok(seq.data.clone()),
        other => Err(BioLangError::type_error(
            format!("{func}() requires a sequence type, got {}", other.type_of()),
            None,
        )),
    }
}

fn validate_dna(s: &str) -> Result<()> {
    if !bl_core::bio_core::seq_ops::is_valid_dna(s) {
        for (i, c) in s.chars().enumerate() {
            if !matches!(
                c.to_ascii_uppercase(),
                'A' | 'C'
                    | 'G'
                    | 'T'
                    | 'R'
                    | 'Y'
                    | 'S'
                    | 'W'
                    | 'K'
                    | 'M'
                    | 'B'
                    | 'D'
                    | 'H'
                    | 'V'
                    | 'N'
            ) {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("invalid DNA base '{c}' at position {}", i + 1),
                    None,
                ));
            }
        }
    }
    Ok(())
}

/// `translate(seq, {table, to_stop, cds})`. `table` is an NCBI genetic code
/// number (1, the standard code, by default); `to_stop` (true by default)
/// stops at the first stop codon, and `to_stop: false` reads through stops,
/// writing `*` for each; `cds: true` checks a complete coding sequence as
/// Biopython's `cds=True` does and translates its start codon as M.
fn builtin_translate(seq: &str, options: Option<&Value>) -> Result<Value> {
    use bl_core::bio_core::genetic_code::{genetic_code, TranslateOptions, TABLES};
    let options = match options {
        None | Some(Value::Nil) => RecordMap::new(),
        Some(Value::Record(map)) => (**map).clone(),
        Some(other) => {
            return Err(BioLangError::type_error(
                format!(
                    "translate() options must be a Record such as {{table: 11}}, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let table_id = match options.get("table") {
        None => 1,
        Some(Value::Int(n)) => *n,
        Some(other) => {
            return Err(BioLangError::type_error(
                format!(
                    "translate() table must be an Int (an NCBI genetic code number), got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let Some(code) = genetic_code(table_id) else {
        let known: Vec<String> = TABLES.iter().map(|t| t.id.to_string()).collect();
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!(
                "translate(): unknown genetic code table {table_id}; NCBI tables are {}",
                known.join(", ")
            ),
            None,
        ));
    };
    let flag = |key: &str, default: bool| -> Result<bool> {
        match options.get(key) {
            None => Ok(default),
            Some(Value::Bool(b)) => Ok(*b),
            Some(other) => Err(BioLangError::type_error(
                format!("translate() {key} must be a Bool, got {}", other.type_of()),
                None,
            )),
        }
    };
    let settings = TranslateOptions {
        to_stop: flag("to_stop", true)?,
        cds: flag("cds", false)?,
    };
    let protein = code.translate(seq, settings).map_err(|e| {
        BioLangError::runtime(ErrorKind::TypeError, format!("translate(): {e}"), None)
    })?;
    Ok(Value::Protein(BioSequence { data: protein }))
}

/// The letters a `protein"..."` literal accepts: the 20 amino acids, the
/// ambiguity codes B, Z, J and X, selenocysteine (U), pyrrolysine (O) and a
/// `*` stop. Positions count from 1, as the literal's do.
fn validate_protein(s: &str) -> Result<()> {
    for (i, c) in s.chars().enumerate() {
        if !"ACDEFGHIKLMNPQRSTVWYXBZJUO*".contains(c.to_ascii_uppercase()) {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                format!("invalid amino acid '{c}' at position {}", i + 1),
                None,
            ));
        }
    }
    Ok(())
}

fn validate_rna(s: &str) -> Result<()> {
    if !bl_core::bio_core::seq_ops::is_valid_rna(s) {
        for (i, c) in s.chars().enumerate() {
            if !matches!(
                c.to_ascii_uppercase(),
                'A' | 'C'
                    | 'G'
                    | 'U'
                    | 'R'
                    | 'Y'
                    | 'S'
                    | 'W'
                    | 'K'
                    | 'M'
                    | 'B'
                    | 'D'
                    | 'H'
                    | 'V'
                    | 'N'
            ) {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("invalid RNA base '{c}' at position {}", i + 1),
                    None,
                ));
            }
        }
    }
    Ok(())
}

// ── cite(doi, [style]) — fetch citation from CrossRef and format ───────

fn builtin_cite(args: &[Value]) -> Result<Value> {
    let doi = require_str(&args[0], "cite")?;
    let style = if args.len() > 1 {
        require_str(&args[1], "cite")?.to_lowercase()
    } else {
        "all".to_string()
    };

    let url = format!("https://api.crossref.org/works/{}", doi);
    let json = fetch_json(&url)?;

    let msg = &json["message"];
    if msg.is_null() {
        return Err(BioLangError::runtime(
            ErrorKind::IOError,
            format!("cite: DOI not found: {doi}"),
            None,
        ));
    }

    let title = msg["title"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|t| t.as_str())
        .unwrap_or("Untitled");

    let authors: Vec<String> = msg["author"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .map(|a| {
                    let family = a["family"].as_str().unwrap_or("");
                    let given = a["given"].as_str().unwrap_or("");
                    if given.is_empty() {
                        family.to_string()
                    } else {
                        format!("{family}, {}.", given.chars().next().unwrap_or(' '))
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    let year = msg["published-print"]["date-parts"]
        .as_array()
        .or_else(|| msg["published-online"]["date-parts"].as_array())
        .or_else(|| msg["created"]["date-parts"].as_array())
        .and_then(|dp| dp.first())
        .and_then(|d| d.as_array())
        .and_then(|d| d.first())
        .and_then(|y| y.as_u64())
        .map(|y| y.to_string())
        .unwrap_or_else(|| "n.d.".to_string());

    let journal = msg["container-title"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|j| j.as_str())
        .unwrap_or("");

    let volume = msg["volume"].as_str().unwrap_or("");
    let pages = msg["page"].as_str().unwrap_or("");
    let doi_str = msg["DOI"].as_str().unwrap_or(&doi);

    let author_str = if authors.is_empty() {
        "Unknown".to_string()
    } else if authors.len() <= 3 {
        authors.join(", ")
    } else {
        format!("{} et al.", authors[0])
    };

    let full_authors = authors.join(" and ");

    let apa = format!(
        "{} ({}). {}. {}{}{}. https://doi.org/{}",
        author_str,
        year,
        title,
        journal,
        if !volume.is_empty() {
            format!(", {volume}")
        } else {
            String::new()
        },
        if !pages.is_empty() {
            format!(", {pages}")
        } else {
            String::new()
        },
        doi_str
    );

    let bibtex = format!(
        "@article{{{doi_key},\n  author = {{{full_authors}}},\n  title = {{{{{title}}}}},\n  journal = {{{journal}}},\n  year = {{{year}}},\n  volume = {{{volume}}},\n  pages = {{{pages}}},\n  doi = {{{doi_str}}}\n}}",
        doi_key = doi_str.replace(['/', '.'], "_"),
    );

    let ris = format!(
        "TY  - JOUR\n{}TI  - {}\nJO  - {}\nVL  - {}\nSP  - {}\nPY  - {}\nDO  - {}\nER  -",
        authors
            .iter()
            .map(|a| format!("AU  - {a}\n"))
            .collect::<String>(),
        title,
        journal,
        volume,
        pages,
        year,
        doi_str
    );

    // Vancouver
    let vancouver = format!(
        "{}. {}. {}. {}{}{}.  doi:{}",
        author_str,
        title,
        journal,
        year,
        if !volume.is_empty() {
            format!(";{volume}")
        } else {
            String::new()
        },
        if !pages.is_empty() {
            format!(":{pages}")
        } else {
            String::new()
        },
        doi_str
    );

    // Harvard
    let harvard = format!(
        "{} ({}) '{}', {}{}{}.  https://doi.org/{}",
        author_str,
        year,
        title,
        journal,
        if !volume.is_empty() {
            format!(", {volume}")
        } else {
            String::new()
        },
        if !pages.is_empty() {
            format!(", pp. {pages}")
        } else {
            String::new()
        },
        doi_str
    );

    if style == "apa" {
        Ok(Value::Str(apa))
    } else if style == "vancouver" {
        Ok(Value::Str(vancouver))
    } else if style == "harvard" {
        Ok(Value::Str(harvard))
    } else if style == "bibtex" || style == "bib" {
        Ok(Value::Str(bibtex))
    } else if style == "ris" {
        Ok(Value::Str(ris))
    } else {
        let mut result = RecordMap::new();
        result.insert("title".to_string(), Value::Str(title.to_string()));
        result.insert("authors".to_string(), Value::Str(full_authors));
        result.insert("year".to_string(), Value::Str(year));
        result.insert("journal".to_string(), Value::Str(journal.to_string()));
        result.insert("doi".to_string(), Value::Str(doi_str.to_string()));
        result.insert("apa".to_string(), Value::Str(apa));
        result.insert("vancouver".to_string(), Value::Str(vancouver));
        result.insert("harvard".to_string(), Value::Str(harvard));
        result.insert("bibtex".to_string(), Value::Str(bibtex));
        result.insert("ris".to_string(), Value::Str(ris));
        Ok(Value::Record((result).into()))
    }
}

// ── IUPAC helpers ────────────────────────────────────────────────────

/// Returns true if a single DNA/RNA base matches an IUPAC ambiguity code.
fn iupac_base_matches(iupac: char, base: char) -> bool {
    let b = base.to_ascii_uppercase();
    match iupac.to_ascii_uppercase() {
        'A' => b == 'A',
        'T' => b == 'T',
        'U' => b == 'U' || b == 'T',
        'G' => b == 'G',
        'C' => b == 'C',
        'N' => matches!(b, 'A' | 'T' | 'G' | 'C' | 'U'),
        'R' => matches!(b, 'A' | 'G'),
        'Y' => matches!(b, 'C' | 'T' | 'U'),
        'S' => matches!(b, 'G' | 'C'),
        'W' => matches!(b, 'A' | 'T' | 'U'),
        'K' => matches!(b, 'G' | 'T' | 'U'),
        'M' => matches!(b, 'A' | 'C'),
        'B' => matches!(b, 'C' | 'G' | 'T' | 'U'),
        'D' => matches!(b, 'A' | 'G' | 'T' | 'U'),
        'H' => matches!(b, 'A' | 'C' | 'T' | 'U'),
        'V' => matches!(b, 'A' | 'C' | 'G'),
        _ => false,
    }
}

/// Count mismatches between an IUPAC pattern and a same-length sequence slice.
fn iupac_mismatches(pattern: &[char], seq_slice: &[char]) -> usize {
    pattern
        .iter()
        .zip(seq_slice.iter())
        .filter(|(&p, &s)| !iupac_base_matches(p, s))
        .count()
}

/// Return the reverse-complement IUPAC pattern for a DNA IUPAC pattern.
fn iupac_reverse_complement(pattern: &str) -> String {
    pattern
        .chars()
        .rev()
        .map(|c| match c.to_ascii_uppercase() {
            'A' => 'T',
            'T' => 'A',
            'U' => 'A',
            'G' => 'C',
            'C' => 'G',
            'R' => 'Y',
            'Y' => 'R',
            'S' => 'S',
            'W' => 'W',
            'K' => 'M',
            'M' => 'K',
            'B' => 'V',
            'D' => 'H',
            'H' => 'D',
            'V' => 'B',
            'N' => 'N',
            other => other,
        })
        .collect()
}

// ── find_pattern(seq, pattern, max_mismatches=0) ─────────────────────

fn builtin_find_pattern(args: Vec<Value>) -> Result<Value> {
    let seq = get_seq_data_or_str(&args[0], "find_pattern")?;
    let pattern_raw = get_seq_data_or_str(&args[1], "find_pattern")?;
    let max_mm = if args.len() > 2 {
        bl_core::bio_rows::whole_number(&args[2], "find_pattern")?
    } else {
        0
    };

    let pat_fwd: Vec<char> = pattern_raw.chars().collect();
    let pat_rev_str = iupac_reverse_complement(&pattern_raw);
    let pat_rev: Vec<char> = pat_rev_str.chars().collect();
    let seq_chars: Vec<char> = seq.chars().collect();
    let plen = pat_fwd.len();
    let slen = seq_chars.len();

    let mut hits: Vec<Value> = Vec::new();

    if plen == 0 || plen > slen {
        return Ok(Value::List((hits).into()));
    }

    for i in 0..=(slen - plen) {
        let slice = &seq_chars[i..i + plen];

        // Forward strand
        let mm_fwd = iupac_mismatches(&pat_fwd, slice);
        if mm_fwd <= max_mm {
            let matched: String = slice.iter().collect();
            let mut fields = RecordMap::new();
            fields.insert("pos".to_string(), Value::Int(i as i64));
            fields.insert("strand".to_string(), Value::Str("+".to_string()));
            fields.insert("matched".to_string(), Value::Str(matched));
            fields.insert("mismatches".to_string(), Value::Int(mm_fwd as i64));
            hits.push(Value::Record((fields).into()));
        }

        // Reverse complement strand (only if different from forward)
        if pat_rev_str != pattern_raw {
            let mm_rev = iupac_mismatches(&pat_rev, slice);
            if mm_rev <= max_mm {
                let matched: String = slice.iter().collect();
                let mut fields = RecordMap::new();
                fields.insert("pos".to_string(), Value::Int(i as i64));
                fields.insert("strand".to_string(), Value::Str("-".to_string()));
                fields.insert("matched".to_string(), Value::Str(matched));
                fields.insert("mismatches".to_string(), Value::Int(mm_rev as i64));
                hits.push(Value::Record((fields).into()));
            }
        }
    }

    // Sort by position
    hits.sort_by_key(|v| {
        if let Value::Record(f) = v {
            match f.get("pos") {
                Some(Value::Int(n)) => *n,
                _ => 0,
            }
        } else {
            0
        }
    });

    Ok(Value::List((hits).into()))
}

// ── kmer_index(seq, k) ───────────────────────────────────────────────

fn builtin_kmer_index(args: Vec<Value>) -> Result<Value> {
    let seq = get_seq_data_or_str(&args[0], "kmer_index")?;
    let k = bl_core::bio_rows::whole_number(&args[1], "kmer_index")?;

    if k == 0 || k > seq.len() {
        return Ok(Value::Record(RecordMap::new().into()));
    }

    // In the order each k-mer first appears, the same every run.
    let mut order: Vec<String> = Vec::new();
    let mut index: HashMap<String, Vec<i64>> = HashMap::new();
    for i in 0..=(seq.len() - k) {
        let kmer = seq[i..i + k].to_string();
        let positions = index.entry(kmer.clone()).or_default();
        if positions.is_empty() {
            order.push(kmer);
        }
        positions.push(i as i64);
    }

    let result: RecordMap = order
        .into_iter()
        .map(|kmer| {
            let positions = index.remove(&kmer).unwrap_or_default();
            (
                kmer,
                Value::List(
                    positions
                        .into_iter()
                        .map(Value::Int)
                        .collect::<Vec<_>>()
                        .into(),
                ),
            )
        })
        .collect();

    Ok(Value::Record((result).into()))
}

// ── windows(seq, size, step=1) ───────────────────────────────────────

fn builtin_windows(args: Vec<Value>) -> Result<Value> {
    let seq = get_seq_data_or_str(&args[0], "windows")?;
    let sequence_kind = match &args[0] {
        Value::DNA(_) => Some("dna"),
        Value::RNA(_) => Some("rna"),
        Value::Protein(_) => Some("protein"),
        _ => None,
    };
    let size = bl_core::bio_rows::whole_number(&args[1], "windows")?;
    let step = if args.len() > 2 {
        bl_core::bio_rows::whole_number(&args[2], "windows")?
    } else {
        1
    };

    if size == 0 || step == 0 || size > seq.len() {
        return Ok(Value::List((vec![]).into()));
    }

    let mut windows = Vec::new();
    let mut pos = 0usize;
    while pos + size <= seq.len() {
        let end = pos + size;
        let window_seq = seq[pos..end].to_string();
        let mut fields = RecordMap::new();
        fields.insert("pos".to_string(), Value::Int(pos as i64));
        fields.insert("end".to_string(), Value::Int(end as i64));
        let window_value = match sequence_kind {
            Some("dna") => Value::DNA(BioSequence { data: window_seq }),
            Some("rna") => Value::RNA(BioSequence { data: window_seq }),
            Some("protein") => Value::Protein(BioSequence { data: window_seq }),
            _ => Value::Str(window_seq),
        };
        fields.insert("seq".to_string(), window_value);
        fields.insert("length".to_string(), Value::Int(size as i64));
        bl_core::memory::room(&mut windows, "the list of windows")?;
        windows.push(Value::Record((fields).into()));
        pos += step;
    }

    Ok(Value::List((windows).into()))
}

// ── gc_skew(seq, window_size=1000) ───────────────────────────────────

fn builtin_gc_skew(args: Vec<Value>) -> Result<Value> {
    let seq = get_seq_data_or_str(&args[0], "gc_skew")?;
    let window_size = if args.len() > 1 {
        bl_core::bio_rows::whole_number(&args[1], "gc_skew")?
    } else {
        1000
    };

    if window_size == 0 || seq.is_empty() {
        return Ok(Value::List((vec![]).into()));
    }

    let mut results = Vec::new();
    let mut cumulative: f64 = 0.0;
    let mut pos = 0usize;

    while pos < seq.len() {
        let end = (pos + window_size).min(seq.len());
        let window = &seq[pos..end];

        let g = window
            .chars()
            .filter(|c| c.eq_ignore_ascii_case(&'G'))
            .count() as i64;
        let c = window
            .chars()
            .filter(|c| c.eq_ignore_ascii_case(&'C'))
            .count() as i64;

        let gc_sum = g + c;
        let skew = if gc_sum > 0 {
            (g - c) as f64 / gc_sum as f64
        } else {
            0.0
        };
        cumulative += skew;

        let mut fields = RecordMap::new();
        fields.insert("pos".to_string(), Value::Int(pos as i64));
        fields.insert("end".to_string(), Value::Int(end as i64));
        fields.insert("g".to_string(), Value::Int(g));
        fields.insert("c".to_string(), Value::Int(c));
        fields.insert("skew".to_string(), Value::Float(skew));
        fields.insert("cumulative_skew".to_string(), Value::Float(cumulative));
        results.push(Value::Record((fields).into()));

        pos += window_size;
    }

    Ok(Value::List((results).into()))
}

// ── restriction_sites(seq, enzyme_or_pattern) ────────────────────────

fn restriction_enzyme_pattern(name: &str) -> Option<&'static str> {
    match name.to_uppercase().as_str() {
        "ECORI" => Some("GAATTC"),
        "BAMHI" => Some("GGATCC"),
        "HINDIII" => Some("AAGCTT"),
        "NOTI" => Some("GCGGCCGC"),
        "XHOI" => Some("CTCGAG"),
        "XBAI" => Some("TCTAGA"),
        "SALI" => Some("GTCGAC"),
        "KPNI" => Some("GGTACC"),
        "SMAI" => Some("CCCGGG"),
        "ECORV" => Some("GATATC"),
        "MBOI" => Some("GATC"),
        "HAEIII" => Some("GGCC"),
        "ALUI" => Some("AGCT"),
        "TAQI" => Some("TCGA"),
        "MSPI" => Some("CCGG"),
        "DRAI" => Some("TTTAAA"),
        "NCOI" => Some("CCATGG"),
        "SPHI" => Some("GCATGC"),
        "PSTI" => Some("CTGCAG"),
        "CLAI" => Some("ATCGAT"),
        "APAI" => Some("GGGCCC"),
        "NHEI" => Some("GCTAGC"),
        "RSAI" => Some("GTAC"),
        _ => None,
    }
}

/// Known enzyme names (for "all" mode)
static KNOWN_ENZYMES: &[(&str, &str)] = &[
    ("EcoRI", "GAATTC"),
    ("BamHI", "GGATCC"),
    ("HindIII", "AAGCTT"),
    ("NotI", "GCGGCCGC"),
    ("XhoI", "CTCGAG"),
    ("XbaI", "TCTAGA"),
    ("SalI", "GTCGAC"),
    ("KpnI", "GGTACC"),
    ("SmaI", "CCCGGG"),
    ("EcoRV", "GATATC"),
    ("MboI", "GATC"),
    ("HaeIII", "GGCC"),
    ("AluI", "AGCT"),
    ("TaqI", "TCGA"),
    ("MspI", "CCGG"),
    ("DraI", "TTTAAA"),
    ("NcoI", "CCATGG"),
    ("SphI", "GCATGC"),
    ("PstI", "CTGCAG"),
    ("ClaI", "ATCGAT"),
    ("ApaI", "GGGCCC"),
    ("NheI", "GCTAGC"),
    ("RsaI", "GTAC"),
];

fn find_restriction_enzyme(seq: &str, enzyme_name: &str, pattern: &str) -> Vec<Value> {
    let pat_chars: Vec<char> = pattern.chars().collect();
    let pat_rc_str = iupac_reverse_complement(pattern);
    let pat_rc_chars: Vec<char> = pat_rc_str.chars().collect();
    let seq_chars: Vec<char> = seq.chars().collect();
    let plen = pat_chars.len();
    let slen = seq_chars.len();

    let mut hits = Vec::new();
    if plen == 0 || plen > slen {
        return hits;
    }

    for i in 0..=(slen - plen) {
        let slice = &seq_chars[i..i + plen];

        // Forward
        if iupac_mismatches(&pat_chars, slice) == 0 {
            let site: String = slice.iter().collect();
            let mut fields = RecordMap::new();
            fields.insert("pos".to_string(), Value::Int(i as i64));
            fields.insert("end".to_string(), Value::Int((i + plen) as i64));
            fields.insert("strand".to_string(), Value::Str("+".to_string()));
            fields.insert("enzyme".to_string(), Value::Str(enzyme_name.to_string()));
            fields.insert("site".to_string(), Value::Str(site));
            hits.push(Value::Record((fields).into()));
        }

        // Reverse complement (skip if palindrome)
        if pat_rc_str != pattern && iupac_mismatches(&pat_rc_chars, slice) == 0 {
            let site: String = slice.iter().collect();
            let mut fields = RecordMap::new();
            fields.insert("pos".to_string(), Value::Int(i as i64));
            fields.insert("end".to_string(), Value::Int((i + plen) as i64));
            fields.insert("strand".to_string(), Value::Str("-".to_string()));
            fields.insert("enzyme".to_string(), Value::Str(enzyme_name.to_string()));
            fields.insert("site".to_string(), Value::Str(site));
            hits.push(Value::Record((fields).into()));
        }
    }
    hits
}

/// A recognition site in IUPAC nucleotide letters.
fn is_iupac_pattern(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| "ACGTURYSWKMBDHVN".contains(c.to_ascii_uppercase()))
}

fn builtin_restriction_sites(args: Vec<Value>) -> Result<Value> {
    let seq = get_seq_data_or_str(&args[0], "restriction_sites")?;
    let enzyme_arg = match &args[1] {
        Value::Str(s) => s.clone(),
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "restriction_sites() enzyme requires Str, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    let mut all_hits: Vec<Value> = Vec::new();

    if enzyme_arg.to_lowercase() == "all" {
        // Search all known enzymes
        for &(name, pattern) in KNOWN_ENZYMES {
            let hits = find_restriction_enzyme(&seq, name, pattern);
            all_hits.extend(hits);
        }
    } else if let Some(pattern) = restriction_enzyme_pattern(&enzyme_arg) {
        // Known enzyme by name
        all_hits = find_restriction_enzyme(&seq, &enzyme_arg, pattern);
    } else if is_iupac_pattern(&enzyme_arg) {
        // A recognition site written out, such as "GAATTC" or "GANTC".
        all_hits = find_restriction_enzyme(&seq, &enzyme_arg, &enzyme_arg);
    } else {
        // Neither an enzyme it knows nor a site: a misspelt "EcoR1" used to
        // be searched for as a pattern and found nowhere.
        let names: Vec<&str> = KNOWN_ENZYMES.iter().map(|(name, _)| *name).collect();
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!(
                "restriction_sites(): unknown enzyme \"{enzyme_arg}\"; give a recognition site in \
                 IUPAC letters (such as \"GAATTC\"), \"all\", or one of {}",
                names.join(", ")
            ),
            None,
        ));
    }

    // Sort by position then strand
    all_hits.sort_by(|a, b| {
        let pos_a = if let Value::Record(f) = a {
            match f.get("pos") {
                Some(Value::Int(n)) => *n,
                _ => 0,
            }
        } else {
            0
        };
        let pos_b = if let Value::Record(f) = b {
            match f.get("pos") {
                Some(Value::Int(n)) => *n,
                _ => 0,
            }
        } else {
            0
        };
        pos_a.cmp(&pos_b)
    });

    Ok(Value::List((all_hits).into()))
}

// ── hamming_distance(a, b) / edit_distance(a, b) ─────────────────────
//
// These live here rather than only in bl-bio so the browser build has them:
// the logic is pure string comparison, but bl-bio is gated behind the `native`
// feature as a whole because of its filesystem and matrix dependencies.
//
// Because bl-runtime is consulted before bl-bio, this is now the implementation
// the native build uses too, so it deliberately mirrors bl-bio's argument
// handling rather than reusing `get_seq_data_or_str`: that helper upper-cases
// Str, which would change the length-mismatch error text for a lower-case
// input. Case folding belongs to `bio_core`, which compares ASCII-insensitively.

fn distance_arg(val: &Value, func: &str) -> Result<String> {
    match val {
        Value::Str(s) => Ok(s.clone()),
        Value::DNA(seq) | Value::RNA(seq) | Value::Protein(seq) => Ok(seq.data.clone()),
        other => Err(BioLangError::type_error(
            format!(
                "{func}() requires Str/DNA/RNA/Protein, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

fn builtin_hamming_distance(args: Vec<Value>) -> Result<Value> {
    let seq1 = distance_arg(&args[0], "hamming_distance")?;
    let seq2 = distance_arg(&args[1], "hamming_distance")?;
    let distance = bl_core::bio_core::alignment::hamming_distance(&seq1, &seq2)
        .map_err(|error| BioLangError::runtime(ErrorKind::TypeError, error, None))?;
    Ok(Value::Int(distance as i64))
}

fn builtin_edit_distance(args: Vec<Value>) -> Result<Value> {
    let seq1 = distance_arg(&args[0], "edit_distance")?;
    let seq2 = distance_arg(&args[1], "edit_distance")?;
    Ok(Value::Int(
        bl_core::bio_core::alignment::edit_distance(&seq1, &seq2) as i64,
    ))
}

/// score_matrix(name) — BLOSUM62, PAM250 or BLOSUM45 as a named 20x20 matrix.
///
/// Here rather than only in bl-bio for the same reason as the distances above:
/// the substitution tables are static data in `bio_core`, so nothing about them
/// needs the native feature, and the browser build was missing them.
fn builtin_score_matrix(args: Vec<Value>) -> Result<Value> {
    use bl_core::bio_core::alignment::{scoring_matrix, AA_ORDER};

    let name = match &args[0] {
        Value::Str(s) => s.as_str(),
        other => {
            return Err(BioLangError::type_error(
                format!("score_matrix() requires Str, got {}", other.type_of()),
                None,
            ))
        }
    };

    let matrix = scoring_matrix(name).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::TypeError,
            format!(
                "score_matrix() unknown matrix '{name}', expected 'blosum62', 'pam250', or 'blosum45'"
            ),
            None,
        )
    })?;

    let data: Vec<f64> = matrix
        .iter()
        .flat_map(|row| row.iter().map(|&v| v as f64))
        .collect();
    let mut m = bl_core::matrix::Matrix::new(data, 20, 20)
        .map_err(|e| BioLangError::runtime(ErrorKind::TypeError, e, None))?;

    let residues: Vec<String> = AA_ORDER.iter().map(|&b| (b as char).to_string()).collect();
    m.row_names = Some(residues.clone());
    m.col_names = Some(residues);

    Ok(Value::Matrix(m.into()))
}

// ── align(a, b, mode="global", match_score=2, mismatch=-1, gap=-2) ───

/// align(a, b, mode="global", match=2, mismatch=-1, gap=-2, gap_open=0)
///
/// Delegates to `bio_core::alignment::align`, which implements affine gaps with
/// the usual three matrices. This builtin previously carried its own linear-gap
/// DP, so the affine implementation already in the tree was unreachable from
/// BioLang and `result.gaps` — part of the core's result — did not exist.
///
/// `gap` is the per-residue extension penalty and `gap_open` the additional
/// cost of starting a gap. `gap_open` defaults to 0, which makes a gap of
/// length L cost `L * gap` exactly as the previous linear scoring did, so
/// existing callers are unaffected.
/// align()'s arguments in order, from a call whose last one is a record of
/// the scores to change: align(a, b, {gap_open: -5}).
fn align_options(mut args: Vec<Value>) -> Result<Vec<Value>> {
    const NAMES: [&str; 6] = ["mode", "match", "mismatch", "gap", "gap_open", "matrix"];
    let options = match args.last() {
        Some(Value::Record(map)) | Some(Value::Map(map)) if args.len() > 2 => map.clone(),
        _ => return Ok(args),
    };
    args.pop();
    let given = args.len();
    for (name, value) in options.iter() {
        let Some(place) = NAMES.iter().position(|known| known == name) else {
            return Err(BioLangError::type_error(
                format!(
                    "align(): unknown option '{name}'; the options are {}",
                    NAMES.join(", ")
                ),
                None,
            ));
        };
        if place + 2 < given {
            return Err(BioLangError::type_error(
                format!("align(): {name} is given twice, by place and as an option"),
                None,
            ));
        }
        while args.len() <= place + 2 {
            // What each is when it is left out.
            args.push(match args.len() {
                3 => Value::Int(2),
                4 => Value::Int(-1),
                5 => Value::Int(-2),
                6 => Value::Int(0),
                _ => Value::Nil,
            });
        }
        args[place + 2] = value.clone();
    }
    Ok(args)
}

fn builtin_align(args: Vec<Value>) -> Result<Value> {
    use bl_core::bio_core::alignment::{
        align as core_align, AlignMode, AlignParams, SubstitutionMatrix,
    };

    let args = align_options(args)?;
    let seq_a = get_seq_data_or_str(&args[0], "align")?;
    let seq_b = get_seq_data_or_str(&args[1], "align")?;

    let mode = if args.len() > 2 {
        match &args[2] {
            Value::Str(s) => s.to_lowercase(),
            Value::Nil => "global".to_string(),
            other => {
                return Err(BioLangError::type_error(
                    format!("align() mode must be Str, got {}", other.type_of()),
                    None,
                ))
            }
        }
    } else {
        "global".to_string()
    };
    // An unknown mode is an error: a misspelt "locl" used to run a global
    // alignment without a word.
    let align_mode = match mode.as_str() {
        "global" | "nw" => AlignMode::Global,
        "local" | "sw" => AlignMode::Local,
        "semiglobal" | "sg" | "smgb" => AlignMode::Semiglobal,
        "overlap" | "oap" => AlignMode::Overlap,
        "fitting" | "fit" => AlignMode::Fitting,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "align(): unknown mode '{other}'; use \"global\", \"local\", \"semiglobal\", \"overlap\" or \"fitting\""
                ),
                None,
            ))
        }
    };

    let arg_int = |index: usize, fallback: i64| -> Result<i64> {
        if args.len() > index {
            require_int(&args[index], "align")
        } else {
            Ok(fallback)
        }
    };

    // An eighth argument names a substitution matrix. Without it the alignment
    // scores on match/mismatch, which is what every caller so far has done; with
    // it the protein alignments stop needing a hand-written Needleman-Wunsch
    // just to reach BLOSUM62.
    let matrix = if args.len() > 7 {
        match &args[7] {
            Value::Nil => None,
            Value::Str(name) => Some(SubstitutionMatrix::named(name).ok_or_else(|| {
                BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("align(): unknown scoring matrix '{name}'"),
                    None,
                )
            })?),
            other => {
                return Err(BioLangError::type_error(
                    format!(
                        "align() matrix must be a name like \"blosum62\", got {}",
                        other.type_of()
                    ),
                    None,
                ))
            }
        }
    } else {
        None
    };

    let params = AlignParams {
        match_score: arg_int(3, 2)? as i32,
        mismatch_score: arg_int(4, -1)? as i32,
        gap_extend: arg_int(5, -2)? as i32,
        gap_open: arg_int(6, 0)? as i32,
        mode: align_mode,
        matrix,
    };

    // It fills three tables of scores, one cell for each pair of letters.
    let cells = (seq_a.len() + 1).saturating_mul(seq_b.len() + 1);
    bl_core::memory::ensure(
        cells.saturating_mul(3 * std::mem::size_of::<i32>()),
        &format!(
            "align() of sequences of {} and {} letters",
            seq_a.len(),
            seq_b.len()
        ),
    )?;
    let result = core_align(&seq_a, &seq_b, &params);

    let mut fields = RecordMap::new();
    fields.insert("score".to_string(), Value::Int(result.score as i64));
    fields.insert("identity".to_string(), Value::Float(result.identity));
    fields.insert("gaps".to_string(), Value::Int(result.gaps as i64));
    fields.insert("cigar".to_string(), Value::Str(result.cigar));
    // Both spellings: `aligned_a`/`aligned_b` is what this builtin has always
    // returned, `aligned1`/`aligned2` is what the core calls them.
    fields.insert("aligned_a".to_string(), Value::Str(result.aligned1.clone()));
    fields.insert("aligned_b".to_string(), Value::Str(result.aligned2.clone()));
    fields.insert("aligned1".to_string(), Value::Str(result.aligned1));
    fields.insert("aligned2".to_string(), Value::Str(result.aligned2));
    for (name, at) in [
        ("start1", result.range1.start),
        ("end1", result.range1.end),
        ("start2", result.range2.start),
        ("end2", result.range2.end),
    ] {
        fields.insert(name.to_string(), Value::Int(at as i64));
    }
    Ok(Value::Record((fields).into()))
}

#[allow(dead_code)]
fn builtin_align_legacy(args: Vec<Value>) -> Result<Value> {
    let seq_a = get_seq_data_or_str(&args[0], "align")?;
    let seq_b = get_seq_data_or_str(&args[1], "align")?;

    let mode = if args.len() > 2 {
        match &args[2] {
            Value::Str(s) => s.to_lowercase(),
            _ => "global".to_string(),
        }
    } else {
        "global".to_string()
    };

    let match_score: i64 = if args.len() > 3 {
        require_int(&args[3], "align")?
    } else {
        2
    };
    let mismatch_score: i64 = if args.len() > 4 {
        require_int(&args[4], "align")?
    } else {
        -1
    };
    let gap_score: i64 = if args.len() > 5 {
        require_int(&args[5], "align")?
    } else {
        -2
    };

    let a: Vec<char> = seq_a.chars().collect();
    let b: Vec<char> = seq_b.chars().collect();
    let m = a.len();
    let n = b.len();

    // Build DP matrix
    let mut dp = vec![vec![0i64; n + 1]; m + 1];

    match mode.as_str() {
        "local" | "sw" => {
            // Smith-Waterman: initialize to 0
            for i in 0..=m {
                dp[i][0] = 0;
            }
            for j in 0..=n {
                dp[0][j] = 0;
            }
        }
        "semi" => {
            // Semi-global: gaps at ends of b not penalized
            for i in 0..=m {
                dp[i][0] = i as i64 * gap_score;
            }
            for j in 0..=n {
                dp[0][j] = 0;
            } // free gaps at start of b
        }
        _ => {
            // Global (Needleman-Wunsch)
            for i in 0..=m {
                dp[i][0] = i as i64 * gap_score;
            }
            for j in 0..=n {
                dp[0][j] = j as i64 * gap_score;
            }
        }
    }

    for i in 1..=m {
        for j in 1..=n {
            let diag = dp[i - 1][j - 1]
                + if a[i - 1] == b[j - 1] {
                    match_score
                } else {
                    mismatch_score
                };
            let del = dp[i - 1][j] + gap_score;
            let ins = dp[i][j - 1] + gap_score;
            dp[i][j] = if mode == "local" || mode == "sw" {
                diag.max(del).max(ins).max(0)
            } else {
                diag.max(del).max(ins)
            };
        }
    }

    // Traceback
    let (mut i, mut j, final_score) = match mode.as_str() {
        "local" | "sw" => {
            // Find maximum cell
            let mut max_val = 0i64;
            let mut mi = 0;
            let mut mj = 0;
            for ii in 0..=m {
                for jj in 0..=n {
                    if dp[ii][jj] > max_val {
                        max_val = dp[ii][jj];
                        mi = ii;
                        mj = jj;
                    }
                }
            }
            (mi, mj, max_val)
        }
        "semi" => {
            // Find max in last row
            let mut max_val = dp[m][0];
            let mut best_j = 0;
            for jj in 1..=n {
                if dp[m][jj] >= max_val {
                    max_val = dp[m][jj];
                    best_j = jj;
                }
            }
            (m, best_j, max_val)
        }
        _ => (m, n, dp[m][n]),
    };

    let mut aligned_a = Vec::new();
    let mut aligned_b = Vec::new();

    // Traceback loop
    let stop_cond = |ii: usize, jj: usize| -> bool {
        match mode.as_str() {
            "local" | "sw" => dp[ii][jj] == 0,
            _ => ii == 0 && jj == 0,
        }
    };

    while !stop_cond(i, j) {
        if i == 0 {
            aligned_a.push('-');
            aligned_b.push(b[j - 1]);
            j -= 1;
        } else if j == 0 {
            aligned_a.push(a[i - 1]);
            aligned_b.push('-');
            i -= 1;
        } else {
            let diag_score = dp[i - 1][j - 1]
                + if a[i - 1] == b[j - 1] {
                    match_score
                } else {
                    mismatch_score
                };
            if dp[i][j] == diag_score {
                aligned_a.push(a[i - 1]);
                aligned_b.push(b[j - 1]);
                i -= 1;
                j -= 1;
            } else if dp[i][j] == dp[i - 1][j] + gap_score {
                aligned_a.push(a[i - 1]);
                aligned_b.push('-');
                i -= 1;
            } else {
                aligned_a.push('-');
                aligned_b.push(b[j - 1]);
                j -= 1;
            }
        }
    }

    aligned_a.reverse();
    aligned_b.reverse();

    // For semi-global: append trailing gaps for b
    if mode == "semi" {
        while j < n {
            aligned_a.push('-');
            aligned_b.push(b[j]);
            j += 1;
        }
    }

    // Compute identity and CIGAR
    let len = aligned_a.len().max(aligned_b.len());
    let aligned_a_str: String = aligned_a.iter().collect();
    let aligned_b_str: String = aligned_b.iter().collect();

    let mut matches = 0usize;
    let mut cigar = String::new();
    let mut last_op = ' ';
    let mut op_count = 0usize;

    let push_cigar = |cigar: &mut String, count: usize, op: char| {
        if count > 0 {
            cigar.push_str(&count.to_string());
            cigar.push(op);
        }
    };

    for (ca, cb) in aligned_a.iter().zip(aligned_b.iter()) {
        let op = match (ca, cb) {
            ('-', _) => 'I', // gap in a = insertion in b
            (_, '-') => 'D', // gap in b = deletion from b
            (x, y) if x == y => {
                matches += 1;
                'M'
            }
            _ => 'X',
        };
        if op == last_op {
            op_count += 1;
        } else {
            push_cigar(&mut cigar, op_count, last_op);
            last_op = op;
            op_count = 1;
        }
    }
    push_cigar(&mut cigar, op_count, last_op);

    let identity = if len > 0 {
        matches as f64 / len as f64
    } else {
        0.0
    };

    let mut fields = RecordMap::new();
    fields.insert("score".to_string(), Value::Int(final_score));
    fields.insert("aligned_a".to_string(), Value::Str(aligned_a_str));
    fields.insert("aligned_b".to_string(), Value::Str(aligned_b_str));
    fields.insert("identity".to_string(), Value::Float(identity));
    fields.insert("cigar".to_string(), Value::Str(cigar));

    Ok(Value::Record((fields).into()))
}

// ── entropy(seq, window=100, step=1) ─────────────────────────────────

fn builtin_entropy(args: Vec<Value>) -> Result<Value> {
    let seq = get_seq_data_or_str(&args[0], "entropy")?;
    let window = if args.len() > 1 {
        bl_core::bio_rows::whole_number(&args[1], "entropy")?
    } else {
        100
    };
    let step = if args.len() > 2 {
        bl_core::bio_rows::whole_number(&args[2], "entropy")?
    } else {
        1
    };

    if window == 0 || step == 0 || seq.len() < window {
        return Ok(Value::List((vec![]).into()));
    }

    let shannon_entropy = |s: &str| -> f64 {
        let len = s.len() as f64;
        if len == 0.0 {
            return 0.0;
        }
        let mut counts: std::collections::BTreeMap<char, usize> = std::collections::BTreeMap::new();
        for c in s.chars() {
            *counts.entry(c.to_ascii_uppercase()).or_insert(0) += 1;
        }
        counts.values().fold(0.0, |acc, &count| {
            if count == 0 {
                acc
            } else {
                let p = count as f64 / len;
                acc - p * p.log2()
            }
        })
    };

    let mut results = Vec::new();
    let mut pos = 0usize;

    while pos + window <= seq.len() {
        let end = pos + window;
        let h = shannon_entropy(&seq[pos..end]);
        let mut fields = RecordMap::new();
        fields.insert("pos".to_string(), Value::Int(pos as i64));
        fields.insert("end".to_string(), Value::Int(end as i64));
        fields.insert("entropy".to_string(), Value::Float(h));
        results.push(Value::Record((fields).into()));
        pos += step;
    }

    Ok(Value::List((results).into()))
}

// ── iupac_match(seq, pattern) ────────────────────────────────────────

fn builtin_iupac_match(args: Vec<Value>) -> Result<Value> {
    let seq = get_seq_data_or_str(&args[0], "iupac_match")?;
    let pattern = get_seq_data_or_str(&args[1], "iupac_match")?;

    if seq.len() != pattern.len() {
        return Ok(Value::Bool(false));
    }

    let matches = seq
        .chars()
        .zip(pattern.chars())
        .all(|(s, p)| iupac_base_matches(p, s));

    Ok(Value::Bool(matches))
}

// ── Section 5: Advanced genomic/sequence primitives ──────────────────

// ── six_frame_translate(seq) ─────────────────────────────────────────

fn builtin_six_frame_translate(args: Vec<Value>) -> Result<Value> {
    let dna = get_seq_data_or_str(&args[0], "six_frame_translate")?.to_uppercase();
    if !dna.is_ascii() {
        return Err(BioLangError::type_error(
            "six_frame_translate() requires a DNA sequence",
            None,
        ));
    }
    let rc = bl_core::bio_core::seq_ops::reverse_complement_dna(&dna);
    let mut results = Vec::new();
    for (seq_str, sign) in [(&dna, 1i32), (&rc, -1i32)] {
        for offset in 0..3usize {
            let frame_label = if sign > 0 {
                format!("+{}", offset + 1)
            } else {
                format!("-{}", offset + 1)
            };
            if seq_str.len() < offset + 3 {
                continue;
            }
            let codons: String = seq_str[offset..]
                .as_bytes()
                .chunks(3)
                .filter(|c| c.len() == 3)
                .flat_map(|c| std::str::from_utf8(c).ok())
                .collect::<Vec<&str>>()
                .join("");
            let protein = bl_core::bio_core::seq_ops::translate_to_stop(&codons);
            let start = if sign > 0 {
                offset
            } else {
                dna.len().saturating_sub(offset)
            };
            let mut rec = RecordMap::new();
            rec.insert("frame".to_string(), Value::Str(frame_label));
            rec.insert("start".to_string(), Value::Int(start as i64));
            rec.insert(
                "protein".to_string(),
                Value::Protein(bl_core::value::BioSequence {
                    data: protein.clone(),
                }),
            );
            rec.insert("length".to_string(), Value::Int(protein.len() as i64));
            results.push(Value::Record((rec).into()));
        }
    }
    Ok(Value::List((results).into()))
}

// ── cpg_islands(seq, min_length=200, gc_threshold=0.5, obs_exp_threshold=0.6) ──

fn builtin_cpg_islands(args: Vec<Value>) -> Result<Value> {
    let seq = get_seq_data_or_str(&args[0], "cpg_islands")?.to_uppercase();
    let min_length = if args.len() > 1 {
        bl_core::bio_rows::whole_number(&args[1], "cpg_islands")?
    } else {
        200
    };
    let gc_threshold =
        crate::arguments::number_or(args.get(2), 0.5, "cpg_islands", "gc_threshold")?;
    let obs_exp_threshold =
        crate::arguments::number_or(args.get(3), 0.6, "cpg_islands", "obs_exp_threshold")?;

    let window = 200usize;
    let step = 100usize;
    let n = seq.len();

    // Track which windows pass the criteria
    let mut passing_windows: Vec<(usize, usize)> = Vec::new();

    let mut pos = 0usize;
    while pos + window <= n {
        let end = pos + window;
        let win = &seq[pos..end];
        let len = win.len() as f64;
        let g_count = win.chars().filter(|&c| c == 'G').count() as f64;
        let c_count = win.chars().filter(|&c| c == 'C').count() as f64;
        let gc_frac = (g_count + c_count) / len;

        // Count observed CpG dinucleotides
        let obs_cpg = win
            .as_bytes()
            .windows(2)
            .filter(|w| w[0] == b'C' && w[1] == b'G')
            .count() as f64;
        let exp_cpg = (c_count * g_count) / len;

        let obs_exp = if exp_cpg > 0.0 {
            obs_cpg / exp_cpg
        } else {
            0.0
        };

        if gc_frac >= gc_threshold && obs_exp >= obs_exp_threshold {
            passing_windows.push((pos, end));
        }
        pos += step;
    }

    // Merge consecutive/overlapping windows into islands
    let mut islands: Vec<(usize, usize)> = Vec::new();
    for (ws, we) in passing_windows {
        if let Some(last) = islands.last_mut() {
            if ws <= last.1 {
                last.1 = last.1.max(we);
                continue;
            }
        }
        islands.push((ws, we));
    }

    // Filter by minimum length and compute stats
    let mut results = Vec::new();
    for (is, ie) in islands {
        if ie - is < min_length {
            continue;
        }
        let reg = &seq[is..ie];
        let len = reg.len() as f64;
        let g_count = reg.chars().filter(|&c| c == 'G').count() as f64;
        let c_count = reg.chars().filter(|&c| c == 'C').count() as f64;
        let gc_frac = (g_count + c_count) / len;
        let obs_cpg = reg
            .as_bytes()
            .windows(2)
            .filter(|w| w[0] == b'C' && w[1] == b'G')
            .count() as f64;
        let exp_cpg = (c_count * g_count) / len;
        let obs_exp = if exp_cpg > 0.0 {
            obs_cpg / exp_cpg
        } else {
            0.0
        };
        let mut rec = RecordMap::new();
        rec.insert("start".to_string(), Value::Int(is as i64));
        rec.insert("end".to_string(), Value::Int(ie as i64));
        rec.insert("length".to_string(), Value::Int((ie - is) as i64));
        rec.insert("gc_fraction".to_string(), Value::Float(gc_frac));
        rec.insert("obs_cpg".to_string(), Value::Float(obs_cpg));
        rec.insert("exp_cpg".to_string(), Value::Float(exp_cpg));
        rec.insert("obs_exp_ratio".to_string(), Value::Float(obs_exp));
        results.push(Value::Record((rec).into()));
    }
    Ok(Value::List((results).into()))
}

// ── splice_sites(seq) ────────────────────────────────────────────────

fn builtin_splice_sites(args: Vec<Value>) -> Result<Value> {
    let seq = get_seq_data_or_str(&args[0], "splice_sites")?.to_uppercase();
    let rc = bl_core::bio_core::seq_ops::reverse_complement_dna(&seq);
    let n = seq.len();
    let mut results = Vec::new();

    for (strand_seq, strand_label) in [(&seq, "+"), (&rc, "-")] {
        let bytes = strand_seq.as_bytes();
        for i in 0..bytes.len().saturating_sub(1) {
            let di = &bytes[i..i + 2];
            let dinuc = std::str::from_utf8(di).unwrap_or("NN");

            let (site_type, is_canonical) = match dinuc {
                "GT" => ("donor", true),
                "GC" => ("donor", false),
                "AG" => ("acceptor", true),
                _ => continue,
            };

            // Convert position back to forward-strand coordinates for "-" strand
            let pos = if strand_label == "+" {
                i
            } else {
                n.saturating_sub(i + 2)
            };
            let end = pos + 2;

            let mut rec = RecordMap::new();
            rec.insert("pos".to_string(), Value::Int(pos as i64));
            rec.insert("end".to_string(), Value::Int(end as i64));
            rec.insert("strand".to_string(), Value::Str(strand_label.to_string()));
            rec.insert("site_type".to_string(), Value::Str(site_type.to_string()));
            rec.insert("dinucleotide".to_string(), Value::Str(dinuc.to_string()));
            rec.insert("is_canonical".to_string(), Value::Bool(is_canonical));
            results.push(Value::Record((rec).into()));
        }
    }

    // Sort by position
    results.sort_by_key(|v| {
        if let Value::Record(f) = v {
            match f.get("pos") {
                Some(Value::Int(n)) => *n,
                _ => 0,
            }
        } else {
            0
        }
    });

    Ok(Value::List((results).into()))
}

// ── genomic_bins(chrom_sizes, bin_size) ──────────────────────────────

fn builtin_genomic_bins(args: Vec<Value>) -> Result<Value> {
    let bin_size = bl_core::bio_rows::whole_number(&args[1], "genomic_bins")?;
    if bin_size == 0 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "genomic_bins() bin_size must be > 0",
            None,
        ));
    }
    let chrom_list = extract_chrom_sizes(&args[0], "genomic_bins")?;

    let columns = vec![
        "chrom".to_string(),
        "start".to_string(),
        "end".to_string(),
        "bin_id".to_string(),
    ];
    let mut rows: Vec<Vec<Value>> = Vec::new();
    let mut bin_id: i64 = 0;

    for (chrom, size) in chrom_list {
        let mut start = 0usize;
        while start < size {
            let end = (start + bin_size).min(size);
            rows.push(vec![
                Value::Str(chrom.clone()),
                Value::Int(start as i64),
                Value::Int(end as i64),
                Value::Int(bin_id),
            ]);
            bin_id += 1;
            start += bin_size;
        }
    }

    Ok(Value::Table(bl_core::value::Table::new(columns, rows)))
}

// ── tile_genome(chrom_sizes, tile_size, overlap=0) ───────────────────

fn builtin_tile_genome(args: Vec<Value>) -> Result<Value> {
    let tile_size = bl_core::bio_rows::whole_number(&args[1], "tile_genome")?;
    if tile_size == 0 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "tile_genome() tile_size must be > 0",
            None,
        ));
    }
    let overlap = if args.len() > 2 {
        bl_core::bio_rows::whole_number(&args[2], "tile_genome")?
    } else {
        0
    };
    if overlap >= tile_size {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "tile_genome() overlap must be < tile_size",
            None,
        ));
    }
    let step = tile_size - overlap;
    let chrom_list = extract_chrom_sizes(&args[0], "tile_genome")?;

    let columns = vec![
        "chrom".to_string(),
        "start".to_string(),
        "end".to_string(),
        "bin_id".to_string(),
    ];
    let mut rows: Vec<Vec<Value>> = Vec::new();
    let mut bin_id: i64 = 0;

    for (chrom, size) in chrom_list {
        let mut start = 0usize;
        while start < size {
            let end = (start + tile_size).min(size);
            rows.push(vec![
                Value::Str(chrom.clone()),
                Value::Int(start as i64),
                Value::Int(end as i64),
                Value::Int(bin_id),
            ]);
            bin_id += 1;
            // The tile reached the chromosome's end: a next one would lie
            // wholly inside this one (2400-2500 after 1600-2500).
            if end == size {
                break;
            }
            start += step;
        }
    }

    Ok(Value::Table(bl_core::value::Table::new(columns, rows)))
}

/// Helper: extract (chrom, size) pairs from Map<Str,Int> or List<Record{chrom,size}>
fn extract_chrom_sizes(val: &Value, func: &str) -> Result<Vec<(String, usize)>> {
    match val {
        Value::Map(m) | Value::Record(m) => {
            let mut out = Vec::new();
            for (k, v) in m.iter() {
                let sz = match v {
                    Value::Int(n) => *n as usize,
                    Value::Float(f) => *f as usize,
                    _ => {
                        return Err(BioLangError::type_error(
                            format!("{func}() chrom_sizes values must be Int"),
                            None,
                        ))
                    }
                };
                out.push((k.clone(), sz));
            }
            Ok(out)
        }
        Value::List(list) => {
            let mut out = Vec::new();
            for item in list.iter() {
                match item {
                    Value::Record(fields) => {
                        let chrom = match fields.get("chrom").and_then(Value::as_name) {
                            Some(name) => name.into_owned(),
                            None => {
                                return Err(BioLangError::type_error(
                                    format!(
                                        "{func}() chrom_sizes records must have 'chrom' Str field"
                                    ),
                                    None,
                                ))
                            }
                        };
                        let sz = match fields.get("size") {
                            Some(Value::Int(n)) => *n as usize,
                            Some(Value::Float(f)) => *f as usize,
                            _ => {
                                return Err(BioLangError::type_error(
                                    format!(
                                        "{func}() chrom_sizes records must have 'size' Int field"
                                    ),
                                    None,
                                ))
                            }
                        };
                        out.push((chrom, sz));
                    }
                    _ => {
                        return Err(BioLangError::type_error(
                            format!("{func}() chrom_sizes list items must be Records"),
                            None,
                        ))
                    }
                }
            }
            Ok(out)
        }
        _ => Err(BioLangError::type_error(
            format!("{func}() chrom_sizes must be Map or List<Record>"),
            None,
        )),
    }
}

// ── extend_interval(record_or_list, upstream, downstream) ────────────

fn builtin_extend_interval(args: Vec<Value>) -> Result<Value> {
    let upstream = require_int(&args[1], "extend_interval")?;
    let downstream = require_int(&args[2], "extend_interval")?;

    fn extend_one(rec: &RecordMap, upstream: i64, downstream: i64) -> RecordMap {
        let start = match rec.get("start") {
            Some(Value::Int(n)) => *n,
            Some(Value::Float(f)) => *f as i64,
            _ => 0,
        };
        let end = match rec.get("end") {
            Some(Value::Int(n)) => *n,
            Some(Value::Float(f)) => *f as i64,
            _ => 0,
        };
        let strand = rec.get("strand").and_then(|v| v.as_str()).unwrap_or(".");

        let (new_start, new_end) = if strand == "-" {
            // 5' is the end side for minus strand
            (start - downstream, end + upstream)
        } else {
            (start - upstream, end + downstream)
        };

        let mut out = rec.clone();
        out.insert("start".to_string(), Value::Int(new_start.max(0)));
        out.insert("end".to_string(), Value::Int(new_end));
        out
    }

    match &args[0] {
        Value::Record(rec) => Ok(Value::Record(
            (extend_one(rec, upstream, downstream)).into(),
        )),
        Value::List(list) => {
            let extended: Vec<Value> = list
                .iter()
                .map(|item| match item {
                    Value::Record(rec) => {
                        Value::Record((extend_one(rec, upstream, downstream)).into())
                    }
                    other => other.clone(),
                })
                .collect();
            Ok(Value::List((extended).into()))
        }
        other => Err(BioLangError::type_error(
            format!(
                "extend_interval() requires Record or List, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

// ── flank(record_or_list, size, side="both") ─────────────────────────

fn builtin_flank(args: Vec<Value>) -> Result<Value> {
    let size = require_int(&args[1], "flank")?;
    let side = if args.len() > 2 {
        match &args[2] {
            Value::Str(s) => s.clone(),
            _ => "both".to_string(),
        }
    } else {
        "both".to_string()
    };

    fn flank_one(rec: &RecordMap, size: i64, side: &str) -> Vec<RecordMap> {
        let start = match rec.get("start") {
            Some(Value::Int(n)) => *n,
            Some(Value::Float(f)) => *f as i64,
            _ => 0,
        };
        let end = match rec.get("end") {
            Some(Value::Int(n)) => *n,
            Some(Value::Float(f)) => *f as i64,
            _ => 0,
        };

        let mut flanks = Vec::new();

        let make_flank = |fs: i64, fe: i64| -> RecordMap {
            let mut f = rec.clone();
            f.insert("start".to_string(), Value::Int(fs.max(0)));
            f.insert("end".to_string(), Value::Int(fe));
            f
        };

        let strand = rec.get("strand").and_then(|v| v.as_str()).unwrap_or(".");
        let is_minus = strand == "-";

        match side {
            "left" => {
                flanks.push(make_flank(start - size, start));
            }
            "right" => {
                flanks.push(make_flank(end, end + size));
            }
            "5'" => {
                if is_minus {
                    flanks.push(make_flank(end, end + size));
                } else {
                    flanks.push(make_flank(start - size, start));
                }
            }
            "3'" => {
                if is_minus {
                    flanks.push(make_flank(start - size, start));
                } else {
                    flanks.push(make_flank(end, end + size));
                }
            }
            _ => {
                // "both"
                flanks.push(make_flank(start - size, start));
                flanks.push(make_flank(end, end + size));
            }
        }
        flanks
    }

    match &args[0] {
        Value::Record(rec) => {
            let flanks = flank_one(rec, size, &side);
            if flanks.len() == 1 {
                Ok(Value::Record((flanks.into_iter().next().unwrap()).into()))
            } else {
                Ok(Value::List(
                    flanks
                        .into_iter()
                        .map(|f| Value::Record(f.into()))
                        .collect::<Vec<_>>()
                        .into(),
                ))
            }
        }
        Value::List(list) => {
            let mut all_flanks = Vec::new();
            for item in list.iter() {
                match item {
                    Value::Record(rec) => {
                        for f in flank_one(rec.as_ref(), size, &side) {
                            all_flanks.push(Value::Record((f).into()));
                        }
                    }
                    other => all_flanks.push(other.clone()),
                }
            }
            Ok(Value::List((all_flanks).into()))
        }
        // A table of intervals (read_bed, read_gff): the flanks as rows with
        // the same columns, start and end moved. This lived in bl-bio, where
        // this builtin shadowed it, so a table was refused.
        Value::Table(table) => {
            for needed in ["start", "end"] {
                if table.col_index(needed).is_none() {
                    return Err(BioLangError::type_error(
                        format!(
                            "flank() needs a table with start and end columns, got {}",
                            table.columns.join(", ")
                        ),
                        None,
                    ));
                }
            }
            let mut rows = Vec::new();
            for row in table.rows.iter() {
                let rec: RecordMap = table
                    .columns
                    .iter()
                    .cloned()
                    .zip(row.iter().cloned())
                    .collect();
                for f in flank_one(&rec, size, &side) {
                    // A flank cut to nothing at the start of a sequence is
                    // left out.
                    let width = |key: &str| match f.get(key) {
                        Some(Value::Int(n)) => *n,
                        _ => 0,
                    };
                    if width("end") <= width("start") {
                        continue;
                    }
                    rows.push(
                        table
                            .columns
                            .iter()
                            .map(|c| f.get(c).cloned().unwrap_or(Value::Nil))
                            .collect(),
                    );
                }
            }
            Ok(Value::Table(
                Table::new(table.columns.clone(), rows).with_meta(table.meta.clone()),
            ))
        }
        other => Err(BioLangError::type_error(
            format!(
                "flank() requires a Record, List or Table, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

// ── center_interval(record_or_list) ──────────────────────────────────

fn builtin_center_interval(args: Vec<Value>) -> Result<Value> {
    fn center_one(rec: &RecordMap) -> RecordMap {
        let start = match rec.get("start") {
            Some(Value::Int(n)) => *n,
            Some(Value::Float(f)) => *f as i64,
            _ => 0,
        };
        let end = match rec.get("end") {
            Some(Value::Int(n)) => *n,
            Some(Value::Float(f)) => *f as i64,
            _ => 0,
        };
        let mid = (start + end) / 2;
        let mut out = rec.clone();
        out.insert("start".to_string(), Value::Int((mid - 1).max(0)));
        out.insert("end".to_string(), Value::Int(mid + 1));
        out
    }

    match &args[0] {
        Value::Record(rec) => Ok(Value::Record((center_one(rec)).into())),
        Value::List(list) => {
            let centered: Vec<Value> = list
                .iter()
                .map(|item| match item {
                    Value::Record(rec) => Value::Record((center_one(rec)).into()),
                    other => other.clone(),
                })
                .collect();
            Ok(Value::List((centered).into()))
        }
        other => Err(BioLangError::type_error(
            format!(
                "center_interval() requires Record or List, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

#[cfg(all(test, not(target_arch = "wasm32"), feature = "native"))]
mod panic_boundary_tests {
    use super::*;

    /// Serialises these tests against each other.
    ///
    /// `without_panicking` swaps the process-global panic hook, and cargo runs
    /// the tests in one binary on parallel threads. Left alone they race: one
    /// test installs the silencing hook while another is checking that its own
    /// hook survived, so `the_panic_hook_is_left_as_it_was_found` fails roughly
    /// whenever it runs beside its siblings and passes when run alone. The
    /// property being tested is real; the interference is an artefact of
    /// sharing one global between concurrent tests.
    static HOOK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Takes the lock, ignoring poisoning — a failed assertion in one test
    /// should report that failure, not turn every sibling into a panic about
    /// the mutex.
    fn serialised() -> std::sync::MutexGuard<'static, ()> {
        HOOK.lock().unwrap_or_else(|e| e.into_inner())
    }

    // The behaviour under test is the boundary, not pdf_extract's internals:
    // a library that panics must not be able to end the process. Reproducing
    // pdf_extract's own InvalidContentStream panic would mean committing a
    // fixture that provokes one specific version of one dependency; this
    // asserts the property that has to hold for any of them.

    #[test]
    fn a_panic_becomes_an_error_rather_than_a_dead_process() {
        let _guard = serialised();
        let result = without_panicking("read_pdf", || -> u32 {
            panic!("called `Result::unwrap()` on an `Err` value: Parse(InvalidContentStream)")
        });
        let error = result.expect_err("the panic escaped");
        let message = format!("{error}");
        assert!(message.contains("read_pdf()"), "unattributed: {message}");
        assert!(
            message.contains("InvalidContentStream"),
            "the cause was thrown away: {message}"
        );
    }

    #[test]
    fn a_panic_with_a_static_message_is_reported_too() {
        let _guard = serialised();
        // &str and String payloads take different downcasts, and only one of
        // them being handled would silently drop half the causes.
        let error = without_panicking("read_pdf", || -> u32 { panic!("static reason") })
            .expect_err("the panic escaped");
        assert!(format!("{error}").contains("static reason"));
    }

    #[test]
    fn work_that_succeeds_passes_its_value_through() {
        let _guard = serialised();
        assert_eq!(without_panicking("read_pdf", || 41 + 1).unwrap(), 42);
    }

    #[test]
    fn the_panic_hook_is_left_as_it_was_found() {
        let _guard = serialised();
        // The hook is process-global and silenced during the call. Leaking that
        // would mute every later panic in the process, turning a crash anywhere
        // else into silence.
        let marker = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let seen = marker.clone();
        std::panic::set_hook(Box::new(move |_| {
            seen.store(true, std::sync::atomic::Ordering::SeqCst);
        }));

        let _ = without_panicking("read_pdf", || -> u32 { panic!("swallowed") });

        // Our hook must be back in place, so this panic reaches it.
        let _ = std::panic::catch_unwind(|| panic!("after"));
        let restored = marker.load(std::sync::atomic::Ordering::SeqCst);
        let _ = std::panic::take_hook();
        assert!(restored, "the silencing hook was left installed");
    }
}
