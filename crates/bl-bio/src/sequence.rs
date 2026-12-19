use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::RecordMap;
use bl_core::value::{Arity, BioSequence, GenomicInterval, Strand, Value};
use std::borrow::Cow;
use std::collections::HashMap;

/// Register all bio-related builtin functions.
pub fn register_bio_builtins(env: &mut bl_core::value::Value) {
    // This is called differently — we register through the runtime's env
    // See register_bio_functions() below
    let _ = env;
}

/// Returns a list of (name, arity) for all bio builtins to register.
pub fn bio_builtin_list() -> Vec<(&'static str, Arity)> {
    let mut builtins = vec![
        ("dna", Arity::Exact(1)),
        ("rna", Arity::Exact(1)),
        ("protein", Arity::Exact(1)),
        ("transcribe", Arity::Exact(1)),
        ("translate", Arity::Exact(1)),
        ("reverse_complement", Arity::Exact(1)),
        ("complement", Arity::Exact(1)),
        ("gc_content", Arity::Range(1, 2)),
        ("subseq", Arity::Range(2, 3)),
        ("find_motif", Arity::Exact(2)),
        ("kmers", Arity::Exact(2)),
        ("find_orfs", Arity::Range(1, 2)),
        ("seq_len", Arity::Exact(1)),
        ("fasta", Arity::Range(1, 2)),
        ("fastq", Arity::Range(1, 2)),
        ("read_fasta", Arity::Range(1, 2)),
        ("index_file", Arity::Range(1, 2)),
        ("fasta_stats", Arity::Exact(1)),
        ("read_fastq", Arity::Exact(1)),
        ("bed", Arity::Range(1, 2)),
        ("gff", Arity::Range(1, 2)),
        ("vcf", Arity::Range(1, 2)),
        ("read_vcf", Arity::Range(1, 2)),
        ("read_bcf", Arity::Exact(1)),
        ("bcf", Arity::Exact(1)),
        ("read_bed", Arity::Range(1, 2)),
        ("read_gff", Arity::Range(1, 2)),
        ("read_gtf", Arity::Exact(1)),
        ("read_sam", Arity::Range(1, 2)),
        ("read_bam", Arity::Range(1, 2)),
        ("read_cram", Arity::Range(1, 2)),
        ("validate", Arity::Exact(1)),
        ("vcf_filter", Arity::Exact(2)),
        // New format readers
        ("sam", Arity::Range(1, 2)),
        ("bam", Arity::Range(1, 2)),
        ("cram", Arity::Range(1, 2)),
        ("sam_header", Arity::Exact(1)),
        ("maf", Arity::Range(1, 2)),
        ("read_maf", Arity::Exact(1)),
        ("bedgraph", Arity::Range(1, 2)),
        ("read_bedgraph", Arity::Exact(1)),
        ("read_bigwig", Arity::Range(1, 2)),
        ("bigwig", Arity::Range(1, 2)),
        // Bio accessor builtins
        ("to_interval", Arity::Exact(1)),
        ("parse_info", Arity::Range(1, 2)),
        ("parse_attr", Arity::Range(1, 2)),
        ("parse_qual", Arity::Exact(1)),
        ("base_counts", Arity::Exact(1)),
        // Bio format writers
        ("write_fasta", Arity::Exact(2)),
        ("write_fastq", Arity::Exact(2)),
        ("write_bed", Arity::Exact(2)),
        ("write_bedgraph", Arity::Exact(2)),
        ("write_vcf", Arity::Exact(2)),
        ("write_gff", Arity::Exact(2)),
        // FASTQ read trimming builtins
        ("trim_reads", Arity::Range(2, 3)),
        ("trim_adapters", Arity::Exact(3)),
        ("detect_adapters", Arity::Exact(1)),
        ("trim_quality", Arity::Exact(3)),
        ("filter_reads", Arity::Exact(3)),
        ("read_stats", Arity::Exact(1)),
        // Variant analysis builtins
        ("normalize_variant", Arity::Exact(1)),
        ("tstv_ratio", Arity::Exact(1)),
        ("het_hom_ratio", Arity::Exact(1)),
        ("variant_stats", Arity::Exact(1)),
        ("decompose_mnp", Arity::Exact(1)),
        ("filter_pass", Arity::Exact(1)),
        // RNA-seq normalization
        ("tpm", Arity::Exact(2)),
        ("fpkm", Arity::Exact(3)),
        ("cpm", Arity::Exact(1)),
        // Sequence analysis
        ("codon_usage", Arity::Exact(1)),
        ("tm", Arity::Exact(1)),
        ("restriction_sites", Arity::Exact(2)),
        // BAM analysis
        ("depth", Arity::Range(1, 2)),
        ("insert_size", Arity::Exact(1)),
        ("mapping_rate", Arity::Exact(1)),
        ("coverage_hist", Arity::Range(1, 2)),
        ("gc_bias", Arity::Exact(1)),
        ("on_target", Arity::Exact(2)),
    ];
    builtins.extend(crate::intervals::interval_builtin_list());
    builtins.extend(crate::alignment::alignment_builtin_list());
    builtins
}

/// Execute a bio builtin function by name.
pub fn call_bio_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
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
            Ok(Value::Protein(BioSequence {
                data: s.to_uppercase(),
            }))
        }
        "transcribe" => {
            let seq = require_dna(&args[0], "transcribe")?;
            Ok(Value::RNA(BioSequence {
                data: bio_core::seq_ops::transcribe(&seq.data),
            }))
        }
        "translate" => {
            require_rna_or_dna(&args[0], "translate")?;
            let seq_data = match &args[0] {
                Value::DNA(s) => &s.data,
                Value::RNA(s) => &s.data,
                _ => unreachable!(),
            };
            Ok(Value::Protein(BioSequence {
                data: bio_core::seq_ops::translate_to_stop(seq_data),
            }))
        }
        "reverse_complement" => match &args[0] {
            Value::DNA(seq) => Ok(Value::DNA(BioSequence {
                data: bio_core::seq_ops::reverse_complement_dna(&seq.data),
            })),
            Value::RNA(seq) => Ok(Value::RNA(BioSequence {
                data: bio_core::seq_ops::reverse_complement_rna(&seq.data),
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
                data: bio_core::seq_ops::complement_dna(&seq.data),
            })),
            Value::RNA(seq) => Ok(Value::RNA(BioSequence {
                data: bio_core::seq_ops::complement_rna(&seq.data),
            })),
            other => Err(BioLangError::type_error(
                format!("complement() requires DNA or RNA, got {}", other.type_of()),
                None,
            )),
        },
        "gc_content" => {
            let seq = require_nucleic(&args[0], "gc_content")?;
            Ok(Value::Float(bl_core::gc::gc_content_with(
                &seq.data,
                args.get(1),
            )?))
        }
        "subseq" => {
            let seq_val = &args[0];
            let start = bl_core::bio_rows::whole_number(&args[1], "subseq")?;
            let data = get_seq_data(seq_val, "subseq")?;

            let end = if args.len() > 2 {
                bl_core::bio_rows::whole_number(&args[2], "subseq")?
            } else {
                data.len()
            };

            if start > data.len() || end > data.len() || start > end {
                return Err(BioLangError::runtime(
                    ErrorKind::IndexOutOfBounds,
                    format!(
                        "subseq({start}, {end}) out of bounds for sequence of length {}",
                        data.len()
                    ),
                    None,
                ));
            }

            let sub = &data[start..end];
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
            let seq = get_seq_data(&args[0], "find_motif")?;
            let motif = require_str(&args[1], "find_motif")?;
            let positions = bio_core::seq_ops::find_motif(&seq, &motif);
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
            let result = bio_core::seq_ops::kmers(&seq, k);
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
                100 // default minimum ORF length in bases
            };

            let orfs = bio_core::seq_ops::find_orfs(&seq, min_length);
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
        "fasta" => {
            let path = require_str(&args[0], "fasta")?;
            if let Some(region) = region_arg(&args, "fasta")? {
                return if wants_no_stream(&args) {
                    crate::region::read_fasta_region(&path, &region)
                } else {
                    crate::region::fasta_region_stream(&path, &region)
                };
            }
            if wants_no_stream(&args) {
                crate::io::read_fasta_table(&path)
            } else {
                crate::io::read_fasta(&path)
            }
        }
        "read_fasta" => {
            let path = require_str(&args[0], "read_fasta")?;
            match region_arg(&args, "read_fasta")? {
                Some(region) => crate::region::read_fasta_region(&path, &region),
                None => crate::io::read_fasta_table(&path),
            }
        }
        "fasta_stats" => {
            let path = require_str(&args[0], "fasta_stats")?;
            crate::io::fasta_stats(&path)
        }
        "fastq" => {
            let path = require_str(&args[0], "fastq")?;
            if wants_no_stream(&args) {
                crate::io::read_fastq_table(&path)
            } else {
                crate::io::read_fastq(&path)
            }
        }
        "read_fastq" => {
            let path = require_str(&args[0], "read_fastq")?;
            crate::io::read_fastq_table(&path)
        }
        "bed" => {
            let path = require_str(&args[0], "bed")?;
            if let Some(region) = region_arg(&args, "bed")? {
                return if wants_no_stream(&args) {
                    crate::region::read_bed_region(&path, &region)
                } else {
                    crate::region::bed_region_stream(&path, &region)
                };
            }
            if wants_no_stream(&args) {
                crate::io::read_bed(&path)
            } else {
                crate::io::read_bed_stream(&path)
            }
        }
        "read_bed" => {
            let path = require_str(&args[0], "read_bed")?;
            match region_arg(&args, "read_bed")? {
                Some(region) => crate::region::read_bed_region(&path, &region),
                None => crate::io::read_bed(&path),
            }
        }
        "gff" => {
            let path = require_str(&args[0], "gff")?;
            if let Some(region) = region_arg(&args, "gff")? {
                return if wants_no_stream(&args) {
                    crate::region::read_gff_region(&path, &region)
                } else {
                    crate::region::gff_region_stream(&path, &region)
                };
            }
            if wants_no_stream(&args) {
                crate::io::read_gff(&path)
            } else {
                crate::io::read_gff_stream(&path)
            }
        }
        "read_gtf" => crate::io::read_gtf(&require_str(&args[0], "read_gtf")?),
        "read_gff" => {
            let path = require_str(&args[0], "read_gff")?;
            match region_arg(&args, "read_gff")? {
                Some(region) => crate::region::read_gff_region(&path, &region),
                None => crate::io::read_gff(&path),
            }
        }
        "vcf" => {
            let path = require_str(&args[0], "vcf")?;
            if let Some(region) = region_arg(&args, "vcf")? {
                return if wants_no_stream(&args) {
                    crate::region::read_vcf_region(&path, &region)
                } else {
                    crate::region::vcf_region_stream(&path, &region)
                };
            }
            if wants_no_stream(&args) {
                crate::io::read_vcf(&path)
            } else {
                crate::io::read_vcf_stream(&path)
            }
        }
        "read_bcf" | "bcf" => {
            let path = require_str(&args[0], name)?;
            crate::io::read_bcf(&path)
        }
        "read_vcf" => {
            let path = require_str(&args[0], "read_vcf")?;
            match region_arg(&args, "read_vcf")? {
                Some(region) => crate::region::read_vcf_region(&path, &region),
                None => crate::io::read_vcf(&path),
            }
        }
        "read_bigwig" => {
            let path = require_str(&args[0], "read_bigwig")?;
            let region = region_arg(&args, "read_bigwig")?;
            crate::bigwig::read_bigwig(&path, region.as_deref())
        }
        "bigwig" => {
            let path = require_str(&args[0], "bigwig")?;
            let region = region_arg(&args, "bigwig")?;
            if wants_no_stream(&args) {
                crate::bigwig::read_bigwig(&path, region.as_deref())
            } else {
                crate::bigwig::bigwig_stream(&path, region.as_deref())
            }
        }
        "index_file" => {
            let path = require_str(&args[0], "index_file")?;
            let mut format = crate::region::IndexFormat::Auto;
            match args.get(1) {
                None => {}
                Some(Value::Record(options)) => {
                    for (key, value) in options.iter() {
                        match (key.as_str(), value) {
                            ("format", Value::Str(name)) if name.eq_ignore_ascii_case("csi") => {
                                format = crate::region::IndexFormat::Csi
                            }
                            ("format", Value::Str(name)) if name.eq_ignore_ascii_case("auto") => {}
                            ("format", other) => {
                                return Err(BioLangError::type_error(
                                    format!("index_file(): format must be \"csi\" or \"auto\", got {other}"),
                                    None,
                                ))
                            }
                            (other, _) => {
                                return Err(BioLangError::type_error(
                                    format!("index_file() has no option '{other}'. Its option is format"),
                                    None,
                                ))
                            }
                        }
                    }
                }
                Some(other) => {
                    return Err(BioLangError::type_error(
                        format!(
                            "index_file(): the second argument must be options such as {{format: \"csi\"}}, got {}",
                            other.type_of()
                        ),
                        None,
                    ))
                }
            }
            crate::region::index_file_as(&path, format)
        }
        "validate" => {
            let path = require_str(&args[0], "validate")?;
            crate::io::validate_file(&path)
        }
        "vcf_filter" => {
            let path = require_str(&args[0], "vcf_filter")?;
            let expr = require_str(&args[1], "vcf_filter")?;
            crate::io::vcf_filter(&path, &expr)
        }
        "sam" => {
            let path = require_str(&args[0], "sam")?;
            if wants_no_stream(&args) {
                crate::io::read_sam(&path)
            } else {
                crate::io::read_sam_stream(&path)
            }
        }
        "read_sam" => {
            let path = require_str(&args[0], "read_sam")?;
            match region_arg(&args, "read_sam")? {
                Some(region) => crate::io::read_sam_region(&path, &region),
                None => crate::io::read_sam(&path),
            }
        }
        "bam" => {
            let path = require_str(&args[0], "bam")?;
            if let Some(region) = region_arg(&args, "bam")? {
                return if wants_no_stream(&args) {
                    crate::region::read_bam_region(&path, &region)
                } else {
                    crate::region::bam_region_stream(&path, &region)
                };
            }
            if wants_no_stream(&args) {
                crate::io::read_bam(&path)
            } else {
                crate::io::read_bam_stream(&path)
            }
        }
        "read_bam" => {
            let path = require_str(&args[0], "read_bam")?;
            match region_arg(&args, "read_bam")? {
                Some(region) => crate::region::read_bam_region(&path, &region),
                None => crate::io::read_bam(&path),
            }
        }
        "read_cram" => {
            let path = require_str(&args[0], "read_cram")?;
            crate::cram::read_cram(&path, &cram_options(&args, "read_cram")?)
        }
        "cram" => {
            let path = require_str(&args[0], "cram")?;
            let options = cram_options(&args, "cram")?;
            if wants_no_stream(&args) {
                crate::cram::read_cram(&path, &options)
            } else {
                crate::cram::cram_stream(&path, &options)
            }
        }
        "sam_header" => {
            let path = require_str(&args[0], "sam_header")?;
            crate::io::read_sam_header(&path)
        }
        "maf" => {
            let path = require_str(&args[0], "maf")?;
            if wants_no_stream(&args) {
                crate::io::read_maf(&path)
            } else {
                crate::io::read_maf_stream(&path)
            }
        }
        "read_maf" => {
            let path = require_str(&args[0], "read_maf")?;
            crate::io::read_maf(&path)
        }
        "bedgraph" => {
            let path = require_str(&args[0], "bedgraph")?;
            if wants_no_stream(&args) {
                crate::io::read_bedgraph(&path)
            } else {
                crate::io::read_bedgraph_stream(&path)
            }
        }
        "read_bedgraph" => {
            let path = require_str(&args[0], "read_bedgraph")?;
            crate::io::read_bedgraph(&path)
        }
        // ── Bio accessor builtins ─────────────────────────────────
        "to_interval" => builtin_to_interval(&args[0]),
        "parse_info" => {
            let key = if args.len() > 1 {
                Some(require_str(&args[1], "parse_info")?)
            } else {
                None
            };
            builtin_parse_info(&args[0], key.as_deref())
        }
        "parse_attr" => {
            let key = if args.len() > 1 {
                Some(require_str(&args[1], "parse_attr")?)
            } else {
                None
            };
            builtin_parse_attr(&args[0], key.as_deref())
        }
        "parse_qual" => builtin_parse_qual(&args[0]),
        "base_counts" => builtin_base_counts(&args[0]),
        // ── Bio format writers ──────────────────────────────────────
        "write_fasta" => {
            let path = require_str(&args[1], "write_fasta")?;
            crate::io::write_fasta(&args[0], &path)
        }
        "write_fastq" => {
            let path = require_str(&args[1], "write_fastq")?;
            crate::io::write_fastq(&args[0], &path)
        }
        "write_bed" => {
            let path = require_str(&args[1], "write_bed")?;
            crate::io::write_bed(&args[0], &path)
        }
        "write_bedgraph" => {
            let path = require_str(&args[1], "write_bedgraph")?;
            crate::io::write_bedgraph(&args[0], &path)
        }
        "write_vcf" => {
            let path = require_str(&args[1], "write_vcf")?;
            crate::io::write_vcf(&args[0], &path)
        }
        "write_gff" => {
            let path = require_str(&args[1], "write_gff")?;
            crate::io::write_gff(&args[0], &path)
        }
        // ── FASTQ read trimming builtins ────────────────────────────
        "trim_reads" => {
            let path = require_str(&args[0], "trim_reads")?;
            let output = require_str(&args[1], "trim_reads")?;
            let opts = if args.len() > 2 {
                require_record(&args[2], "trim_reads")?
            } else {
                RecordMap::new()
            };
            builtin_trim_reads(&path, &output, &opts)
        }
        "trim_adapters" => {
            let path = require_str(&args[0], "trim_adapters")?;
            let output = require_str(&args[1], "trim_adapters")?;
            let adapters = require_list(&args[2], "trim_adapters")?;
            let adapter_strs: Vec<String> = adapters
                .iter()
                .map(|v| require_str(v, "trim_adapters"))
                .collect::<Result<Vec<_>>>()?;
            builtin_trim_adapters(&path, &output, &adapter_strs)
        }
        "detect_adapters" => {
            let path = require_str(&args[0], "detect_adapters")?;
            builtin_detect_adapters(&path)
        }
        "trim_quality" => {
            let path = require_str(&args[0], "trim_quality")?;
            let output = require_str(&args[1], "trim_quality")?;
            let threshold = require_float_or_int(&args[2], "trim_quality")?;
            builtin_trim_quality(&path, &output, threshold)
        }
        "filter_reads" => {
            let path = require_str(&args[0], "filter_reads")?;
            let output = require_str(&args[1], "filter_reads")?;
            let opts = require_record(&args[2], "filter_reads")?;
            builtin_filter_reads(&path, &output, &opts)
        }
        "read_stats" => {
            let path = require_str(&args[0], "read_stats")?;
            builtin_read_stats(&path)
        }
        // Variant analysis
        "normalize_variant" => builtin_normalize_variant(args),
        "tstv_ratio" => builtin_tstv_ratio(args),
        "het_hom_ratio" => builtin_het_hom_ratio(args),
        "variant_stats" => builtin_variant_stats(args),
        "decompose_mnp" => builtin_decompose_mnp(args),
        "filter_pass" => builtin_filter_pass(args),
        // RNA-seq normalization
        "tpm" => builtin_tpm(args),
        "fpkm" => builtin_fpkm(args),
        "cpm" => builtin_cpm(args),
        // Sequence analysis
        "codon_usage" => builtin_codon_usage(args),
        "tm" => builtin_tm(args),
        "restriction_sites" => builtin_restriction_sites(args),
        // BAM analysis
        "depth" => builtin_depth(args),
        "insert_size" => builtin_insert_size(args),
        "mapping_rate" => builtin_mapping_rate(args),
        "coverage_hist" => builtin_coverage_hist(args),
        "gc_bias" => builtin_gc_bias(args),
        "on_target" => builtin_on_target(args),
        _ if crate::intervals::is_interval_builtin(name) => {
            crate::intervals::call_interval_builtin(name, args)
        }
        _ if crate::alignment::is_alignment_builtin(name) => {
            crate::alignment::call_alignment_builtin(name, args)
        }
        _ => {
            let mut err = BioLangError::runtime(
                ErrorKind::NameError,
                format!("unknown bio builtin '{name}'"),
                None,
            );
            if let Some(suggestion) = suggest_bio_builtin(name) {
                err = err.with_suggestion(format!("did you mean '{suggestion}'?"));
            }
            Err(err)
        }
    }
}

/// Levenshtein edit distance between two strings.
fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let (m, n) = (a.len(), b.len());
    let mut prev = (0..=n).collect::<Vec<_>>();
    let mut curr = vec![0; n + 1];
    for i in 1..=m {
        curr[0] = i;
        for j in 1..=n {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            curr[j] = (prev[j] + 1).min(curr[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[n]
}

/// Find the most similar bio builtin name using Levenshtein distance.
fn suggest_bio_builtin(name: &str) -> Option<String> {
    let max_dist = (name.len() / 3).max(2);
    let mut best: Option<(String, usize)> = None;
    for (builtin_name, _) in bio_builtin_list() {
        let dist = levenshtein(name, builtin_name);
        if dist > 0 && dist <= max_dist && best.as_ref().is_none_or(|(_, d)| dist < *d) {
            best = Some((builtin_name.to_string(), dist));
        }
    }
    best.map(|(s, _)| s)
}

// ══════════════════════════════════════════════════════════════════════
// FASTQ Read Trimming Implementations
// ══════════════════════════════════════════════════════════════════════

/// Open a FASTQ file (plain or gzipped) and return a boxed BufRead.
fn open_fastq_reader(path: &str) -> Result<Box<dyn std::io::BufRead>> {
    let file = bl_core::disk::File::open(path).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("cannot open '{path}': {e}"),
            None,
        )
    })?;
    if path.ends_with(".gz") {
        let decoder = flate2::read::MultiGzDecoder::new(file);
        Ok(Box::new(std::io::BufReader::new(decoder)))
    } else {
        Ok(Box::new(std::io::BufReader::new(file)))
    }
}

type FastqWriter = noodles_fastq::io::Writer<crate::io::OutputFile>;

/// Create a FASTQ writer to a file, compressed when its name ends in `.gz`.
fn create_fastq_writer(path: &str) -> Result<FastqWriter> {
    crate::io::OutputFile::create(path).map(noodles_fastq::io::Writer::new)
}

/// Write a trimmed FASTQ record given name, sequence slice, and quality slice.
fn write_trimmed_record(
    writer: &mut FastqWriter,
    name: &[u8],
    seq: &[u8],
    qual: &[u8],
) -> Result<()> {
    use noodles_fastq as fq;
    let definition = fq::record::Definition::new(name, b"");
    let record = fq::Record::new(definition, seq, qual);
    writer
        .write_record(&record)
        .map_err(|e| BioLangError::runtime(ErrorKind::IOError, format!("write error: {e}"), None))
}

// ── Sliding window quality trimmer ──────────────────────────────────

/// Trim using a sliding window approach. Returns the (start, end) positions to keep.
/// Quality scores are Phred+33 encoded.
fn trim_sliding_window(
    qual: &[u8],
    window_size: usize,
    threshold: f64,
    cut_front: bool,
    cut_tail: bool,
) -> (usize, usize) {
    let len = qual.len();
    if len == 0 {
        return (0, 0);
    }

    let mut start = 0usize;
    let mut end = len;

    // Trim from 3' end (cut_tail)
    if cut_tail {
        let mut cut_pos = len;
        if len >= window_size {
            for i in (0..=(len - window_size)).rev() {
                let window_end = i + window_size;
                let avg: f64 = qual[i..window_end]
                    .iter()
                    .map(|&q| (q as f64) - 33.0)
                    .sum::<f64>()
                    / window_size as f64;
                if avg >= threshold {
                    cut_pos = window_end;
                    break;
                }
                cut_pos = i;
            }
        } else {
            // Window larger than read — check entire read
            let avg: f64 = qual.iter().map(|&q| (q as f64) - 33.0).sum::<f64>() / len as f64;
            if avg < threshold {
                cut_pos = 0;
            }
        }
        end = cut_pos;
    }

    // Trim from 5' end (cut_front)
    if cut_front && end > 0 {
        let search_end = end;
        let mut found = false;
        if search_end >= window_size {
            for i in 0..=(search_end - window_size) {
                let window_end = i + window_size;
                let avg: f64 = qual[i..window_end]
                    .iter()
                    .map(|&q| (q as f64) - 33.0)
                    .sum::<f64>()
                    / window_size as f64;
                if avg >= threshold {
                    start = i;
                    found = true;
                    break;
                }
            }
            if !found {
                start = end; // discard entire read
            }
        } else if search_end > 0 {
            let avg: f64 = qual[..search_end]
                .iter()
                .map(|&q| (q as f64) - 33.0)
                .sum::<f64>()
                / search_end as f64;
            if avg < threshold {
                start = end;
            }
        }
    }

    (start, end)
}

/// Count N bases in a sequence slice.
fn count_n_bases(seq: &[u8]) -> usize {
    seq.iter().filter(|&&b| b == b'N' || b == b'n').count()
}

/// trim_reads(fastq_path, output_path) or trim_reads(fastq_path, output_path, options)
/// Quality-based read trimming with sliding window (fastp-like).
fn builtin_trim_reads(path: &str, output: &str, opts: &RecordMap) -> Result<Value> {
    let quality_threshold = opt_float(opts, "quality", 20.0);
    let min_len = opt_int(opts, "min_len", 36) as usize;
    let window_size = opt_int(opts, "window", 4) as usize;
    let cut_front = opt_bool(opts, "cut_front", false);
    let cut_tail = opt_bool(opts, "cut_tail", true);
    let n_base_limit = opt_int(opts, "n_base_limit", 5) as usize;

    let reader_buf = open_fastq_reader(path)?;
    let mut reader = noodles_fastq::io::Reader::new(reader_buf);
    let mut writer = create_fastq_writer(output)?;

    let mut total_reads: i64 = 0;
    let mut passed_reads: i64 = 0;
    let mut failed_reads: i64 = 0;
    let mut total_bases_in: i64 = 0;
    let mut total_bases_out: i64 = 0;
    let mut total_len_before: i64 = 0;
    let mut total_len_after: i64 = 0;

    let mut record = noodles_fastq::Record::default();
    loop {
        match reader.read_record(&mut record) {
            Ok(0) => break,
            Ok(_) => {}
            Err(e) => {
                return Err(BioLangError::runtime(
                    ErrorKind::IOError,
                    format!("error reading FASTQ: {e}"),
                    None,
                ));
            }
        }

        let seq = record.sequence();
        let qual = record.quality_scores();
        let len_before = seq.len();
        total_reads += 1;
        total_bases_in += len_before as i64;
        total_len_before += len_before as i64;

        // Sliding window trim
        let (trim_start, trim_end) =
            trim_sliding_window(qual, window_size, quality_threshold, cut_front, cut_tail);

        let trimmed_seq = &seq[trim_start..trim_end];
        let trimmed_qual = &qual[trim_start..trim_end];
        let len_after = trimmed_seq.len();

        // Check min length
        if len_after < min_len {
            failed_reads += 1;
            continue;
        }

        // Check N base limit
        if count_n_bases(trimmed_seq) > n_base_limit {
            failed_reads += 1;
            continue;
        }

        passed_reads += 1;
        total_bases_out += len_after as i64;
        total_len_after += len_after as i64;

        write_trimmed_record(&mut writer, record.name(), trimmed_seq, trimmed_qual)?;
    }
    writer.into_inner().finish()?;

    let mean_before = if total_reads > 0 {
        total_len_before as f64 / total_reads as f64
    } else {
        0.0
    };
    let mean_after = if passed_reads > 0 {
        total_len_after as f64 / passed_reads as f64
    } else {
        0.0
    };

    let mut result = RecordMap::new();
    result.insert("total_reads".to_string(), Value::Int(total_reads));
    result.insert("passed_reads".to_string(), Value::Int(passed_reads));
    result.insert("failed_reads".to_string(), Value::Int(failed_reads));
    result.insert("total_bases_in".to_string(), Value::Int(total_bases_in));
    result.insert("total_bases_out".to_string(), Value::Int(total_bases_out));
    result.insert("mean_length_before".to_string(), Value::Float(mean_before));
    result.insert("mean_length_after".to_string(), Value::Float(mean_after));
    result.insert("output".to_string(), Value::Str(output.to_string()));
    Ok(Value::Record((result).into()))
}

// ── Adapter trimming ────────────────────────────────────────────────

/// Where a 3' adapter starts in a read, or None.
///
/// The adapter is either all there, followed by more bases when the insert is
/// shorter than the read (read-through), or cut off by the end of the read,
/// leaving only its first bases. The whole adapter is looked for first, at
/// the earliest place it occurs, with about one mismatch in ten (at least
/// one) allowed; then the longest of its prefixes, at least `min_overlap`
/// long, that ends the read, with one mismatch. Requiring the whole adapter
/// anywhere but the end keeps chance matches rare: a 12-base adapter turns up
/// by chance in about 3 reads in 10,000.
fn find_adapter_overlap(read: &[u8], adapter: &[u8], min_overlap: usize) -> Option<usize> {
    let mismatches = |at: usize, len: usize| {
        read[at..at + len]
            .iter()
            .zip(&adapter[..len])
            .filter(|(a, b)| !a.eq_ignore_ascii_case(b))
            .count()
    };
    if !adapter.is_empty() && read.len() >= adapter.len() {
        let allowed = (adapter.len() / 10).max(1);
        if let Some(start) =
            (0..=read.len() - adapter.len()).find(|&at| mismatches(at, adapter.len()) <= allowed)
        {
            return Some(start);
        }
    }

    let max_overlap = read.len().min(adapter.len());
    if max_overlap < min_overlap {
        return None;
    }
    for overlap_len in (min_overlap..=max_overlap).rev() {
        let read_start = read.len() - overlap_len;
        let mismatches: usize = read[read_start..]
            .iter()
            .zip(&adapter[..overlap_len])
            .filter(|(a, b)| !a.eq_ignore_ascii_case(b))
            .count();
        if mismatches <= 1 {
            return Some(read_start);
        }
    }
    None
}

/// trim_adapters(fastq_path, output_path, adapters)
/// Adapter removal from reads.
fn builtin_trim_adapters(path: &str, output: &str, adapters: &[String]) -> Result<Value> {
    let min_overlap: usize = 8;
    let min_len: usize = 36;

    let adapter_bytes: Vec<Vec<u8>> = adapters.iter().map(|a| a.as_bytes().to_vec()).collect();

    let reader_buf = open_fastq_reader(path)?;
    let mut reader = noodles_fastq::io::Reader::new(reader_buf);
    let mut writer = create_fastq_writer(output)?;

    let mut total_reads: i64 = 0;
    let mut trimmed_reads: i64 = 0;
    let mut untrimmed_reads: i64 = 0;
    let mut written_reads: i64 = 0;

    let mut record = noodles_fastq::Record::default();
    loop {
        match reader.read_record(&mut record) {
            Ok(0) => break,
            Ok(_) => {}
            Err(e) => {
                return Err(BioLangError::runtime(
                    ErrorKind::IOError,
                    format!("error reading FASTQ: {e}"),
                    None,
                ));
            }
        }

        total_reads += 1;
        let seq = record.sequence();
        let qual = record.quality_scores();

        // Try each adapter, keep the best (earliest) match
        let mut best_pos: Option<usize> = None;
        for adapter in &adapter_bytes {
            if let Some(pos) = find_adapter_overlap(seq, adapter, min_overlap) {
                best_pos = Some(match best_pos {
                    Some(prev) => prev.min(pos),
                    None => pos,
                });
            }
        }

        let (out_seq, out_qual, was_trimmed) = match best_pos {
            Some(pos) => (&seq[..pos], &qual[..pos], true),
            None => (seq, qual, false),
        };

        if out_seq.len() < min_len {
            // Discarded (too short after trim)
            if was_trimmed {
                trimmed_reads += 1;
            } else {
                untrimmed_reads += 1;
            }
            continue;
        }

        if was_trimmed {
            trimmed_reads += 1;
        } else {
            untrimmed_reads += 1;
        }
        written_reads += 1;

        write_trimmed_record(&mut writer, record.name(), out_seq, out_qual)?;
    }
    writer.into_inner().finish()?;

    let adapter_rate = if total_reads > 0 {
        trimmed_reads as f64 / total_reads as f64
    } else {
        0.0
    };

    let mut result = RecordMap::new();
    result.insert("total_reads".to_string(), Value::Int(total_reads));
    result.insert("trimmed_reads".to_string(), Value::Int(trimmed_reads));
    result.insert("untrimmed_reads".to_string(), Value::Int(untrimmed_reads));
    result.insert("written_reads".to_string(), Value::Int(written_reads));
    result.insert("adapter_rate".to_string(), Value::Float(adapter_rate));
    result.insert("output".to_string(), Value::Str(output.to_string()));
    Ok(Value::Record((result).into()))
}

// ── Adapter detection ───────────────────────────────────────────────

/// Known adapter sequences for detection.
const KNOWN_ADAPTERS: &[(&str, &str)] = &[
    ("AGATCGGAAGAG", "Illumina Universal"),
    ("CTGTCTCTTATA", "Nextera"),
    ("TGGAATTCTCGG", "Small RNA"),
];

/// detect_adapters(fastq_path)
/// Count the reads, of the first 100,000, that hold each known adapter, found
/// as trim_adapters finds it.
fn builtin_detect_adapters(path: &str) -> Result<Value> {
    let max_reads: usize = 100_000;
    let min_overlap: usize = 8;

    let reader_buf = open_fastq_reader(path)?;
    let mut reader = noodles_fastq::io::Reader::new(reader_buf);

    let mut total_reads: usize = 0;
    let mut adapter_counts: Vec<usize> = vec![0; KNOWN_ADAPTERS.len()];

    let mut record = noodles_fastq::Record::default();
    loop {
        if total_reads >= max_reads {
            break;
        }
        let damaged = |error: std::io::Error| {
            BioLangError::runtime(
                ErrorKind::IOError,
                format!("'{path}' has a record that is not valid FASTQ: {error}"),
                None,
            )
        };
        crate::io::skip_blank_lines(reader.get_mut()).map_err(damaged)?;
        if reader.read_record(&mut record).map_err(damaged)? == 0 {
            break;
        }

        let seq = record.sequence();
        total_reads += 1;

        for (i, (adapter_seq, _)) in KNOWN_ADAPTERS.iter().enumerate() {
            if find_adapter_overlap(seq, adapter_seq.as_bytes(), min_overlap).is_some() {
                adapter_counts[i] += 1;
            }
        }
    }

    let mut results = Vec::new();
    for (i, (adapter_seq, adapter_name)) in KNOWN_ADAPTERS.iter().enumerate() {
        let count = adapter_counts[i];
        if count > 0 {
            let rate = if total_reads > 0 {
                count as f64 / total_reads as f64
            } else {
                0.0
            };
            let mut rec = RecordMap::new();
            rec.insert("adapter".to_string(), Value::Str(adapter_seq.to_string()));
            rec.insert("name".to_string(), Value::Str(adapter_name.to_string()));
            rec.insert("count".to_string(), Value::Int(count as i64));
            rec.insert("rate".to_string(), Value::Float(rate));
            results.push(Value::Record((rec).into()));
        }
    }

    // Sort by count descending
    results.sort_by(|a, b| {
        let ca = match a {
            Value::Record(r) => match r.get("count") {
                Some(Value::Int(n)) => *n,
                _ => 0,
            },
            _ => 0,
        };
        let cb = match b {
            Value::Record(r) => match r.get("count") {
                Some(Value::Int(n)) => *n,
                _ => 0,
            },
            _ => 0,
        };
        cb.cmp(&ca)
    });

    Ok(Value::List((results).into()))
}

// ── Simple quality trimming ─────────────────────────────────────────

/// trim_quality(fastq_path, output_path, threshold)
/// 3' quality trimming with the same rule as `trim_quality(quality, threshold)`:
/// keep each read up to the end of the rightmost 5-base window whose mean
/// Phred score reaches the threshold (`QualityOps::trim_quality_window`).
fn builtin_trim_quality(path: &str, output: &str, threshold: f64) -> Result<Value> {
    let reader_buf = open_fastq_reader(path)?;
    let mut reader = noodles_fastq::io::Reader::new(reader_buf);
    let mut writer = create_fastq_writer(output)?;

    let mut total_reads: i64 = 0;
    let mut passed_reads: i64 = 0;
    let mut bases_trimmed: i64 = 0;

    let mut record = noodles_fastq::Record::default();
    loop {
        match reader.read_record(&mut record) {
            Ok(0) => break,
            Ok(_) => {}
            Err(e) => {
                return Err(BioLangError::runtime(
                    ErrorKind::IOError,
                    format!("error reading FASTQ: {e}"),
                    None,
                ));
            }
        }

        let seq = record.sequence();
        let qual = record.quality_scores();
        let original_len = seq.len();
        total_reads += 1;

        let phred: Vec<u8> = qual.iter().map(|&q| q.saturating_sub(33)).collect();
        let end = bio_core::gene::QualityOps::trim_quality_window(&phred, threshold, 5);

        if end == 0 {
            // Entire read trimmed away
            bases_trimmed += original_len as i64;
            continue;
        }

        bases_trimmed += (original_len - end) as i64;
        passed_reads += 1;
        write_trimmed_record(&mut writer, record.name(), &seq[..end], &qual[..end])?;
    }
    writer.into_inner().finish()?;

    let mut result = RecordMap::new();
    result.insert("total_reads".to_string(), Value::Int(total_reads));
    result.insert("passed_reads".to_string(), Value::Int(passed_reads));
    result.insert("bases_trimmed".to_string(), Value::Int(bases_trimmed));
    result.insert("output".to_string(), Value::Str(output.to_string()));
    Ok(Value::Record((result).into()))
}

// ── Read filtering ──────────────────────────────────────────────────

/// Compute Shannon entropy of dinucleotide frequencies (0-1 scale).
fn dinucleotide_entropy(seq: &[u8]) -> f64 {
    if seq.len() < 2 {
        return 0.0;
    }
    let mut counts: std::collections::BTreeMap<(u8, u8), usize> = std::collections::BTreeMap::new();
    let total = seq.len() - 1;
    for i in 0..total {
        *counts.entry((seq[i], seq[i + 1])).or_insert(0) += 1;
    }
    let total_f = total as f64;
    let mut entropy = 0.0f64;
    for &count in counts.values() {
        if count > 0 {
            let p = count as f64 / total_f;
            entropy -= p * p.log2();
        }
    }
    // Normalize to 0-1: max entropy for 16 dinucleotides = log2(16) = 4
    let max_entropy = 4.0f64;
    (entropy / max_entropy).min(1.0)
}

/// filter_reads(fastq_path, output_path, options)
fn builtin_filter_reads(path: &str, output: &str, opts: &RecordMap) -> Result<Value> {
    let min_len = opt_int(opts, "min_len", 36) as usize;
    let max_len = opt_int(opts, "max_len", 500) as usize;
    let min_quality = opt_float(opts, "min_quality", 20.0);
    let max_n = opt_int(opts, "max_n", 5) as usize;
    let complexity = opt_float(opts, "complexity", 0.3);

    let reader_buf = open_fastq_reader(path)?;
    let mut reader = noodles_fastq::io::Reader::new(reader_buf);
    let mut writer = create_fastq_writer(output)?;

    let mut total: i64 = 0;
    let mut passed: i64 = 0;
    let mut too_short: i64 = 0;
    let mut too_long: i64 = 0;
    let mut low_quality: i64 = 0;
    let mut low_complexity: i64 = 0;
    let mut too_many_n: i64 = 0;

    let mut record = noodles_fastq::Record::default();
    loop {
        match reader.read_record(&mut record) {
            Ok(0) => break,
            Ok(_) => {}
            Err(e) => {
                return Err(BioLangError::runtime(
                    ErrorKind::IOError,
                    format!("error reading FASTQ: {e}"),
                    None,
                ));
            }
        }

        let seq = record.sequence();
        let qual = record.quality_scores();
        total += 1;

        // Length filters
        if seq.len() < min_len {
            too_short += 1;
            continue;
        }
        if seq.len() > max_len {
            too_long += 1;
            continue;
        }

        // N count filter
        if count_n_bases(seq) > max_n {
            too_many_n += 1;
            continue;
        }

        // Mean quality filter
        let mean_q: f64 = if !qual.is_empty() {
            qual.iter().map(|&q| (q as f64) - 33.0).sum::<f64>() / qual.len() as f64
        } else {
            0.0
        };
        if mean_q < min_quality {
            low_quality += 1;
            continue;
        }

        // Complexity filter (Shannon entropy of dinucleotides)
        let ent = dinucleotide_entropy(seq);
        if ent < complexity {
            low_complexity += 1;
            continue;
        }

        passed += 1;
        write_trimmed_record(&mut writer, record.name(), seq, qual)?;
    }
    writer.into_inner().finish()?;

    let mut result = RecordMap::new();
    result.insert("total".to_string(), Value::Int(total));
    result.insert("passed".to_string(), Value::Int(passed));
    result.insert("too_short".to_string(), Value::Int(too_short));
    result.insert("too_long".to_string(), Value::Int(too_long));
    result.insert("low_quality".to_string(), Value::Int(low_quality));
    result.insert("low_complexity".to_string(), Value::Int(low_complexity));
    result.insert("too_many_n".to_string(), Value::Int(too_many_n));
    Ok(Value::Record((result).into()))
}

// ── Comprehensive read statistics ───────────────────────────────────

/// read_stats(fastq_path)
/// Comprehensive FASTQ statistics.
fn builtin_read_stats(path: &str) -> Result<Value> {
    let max_dup_reads: usize = 10_000;
    let dup_prefix_len: usize = 50;

    let reader_buf = open_fastq_reader(path)?;
    let mut reader = noodles_fastq::io::Reader::new(reader_buf);

    let mut total_reads: i64 = 0;
    let mut total_bases: i64 = 0;
    let mut lengths: Vec<usize> = Vec::new();
    let mut gc_count: i64 = 0;
    let mut gc_known: i64 = 0;
    let mut q20_bases: i64 = 0;
    let mut q30_bases: i64 = 0;
    let mut qual_sum: f64 = 0.0;
    let mut total_qual_bases: i64 = 0;

    // Per-position quality sums and counts (up to 300bp)
    let max_pos: usize = 300;
    let mut pos_qual_sum: Vec<f64> = vec![0.0; max_pos];
    let mut pos_qual_count: Vec<i64> = vec![0; max_pos];
    let mut pos_n_count: Vec<i64> = vec![0; max_pos];

    // Adapter detection counts
    let mut adapter_hit_counts: Vec<i64> = vec![0; KNOWN_ADAPTERS.len()];

    // Duplication estimation (hash first N read prefixes)
    let mut dup_set: HashMap<Vec<u8>, usize> = HashMap::new();
    let mut dup_sampled: usize = 0;

    let mut record = noodles_fastq::Record::default();
    loop {
        let damaged = |error: std::io::Error| {
            BioLangError::runtime(
                ErrorKind::IOError,
                format!("'{path}' has a record that is not valid FASTQ: {error}"),
                None,
            )
        };
        crate::io::skip_blank_lines(reader.get_mut()).map_err(damaged)?;
        if reader.read_record(&mut record).map_err(damaged)? == 0 {
            break;
        }

        let seq = record.sequence();
        let qual = record.quality_scores();
        let len = seq.len();

        total_reads += 1;
        total_bases += len as i64;
        lengths.push(len);

        // GC over the bases that were called, as gc_content() has it.
        let (gc, known) = bio_core::seq_ops::gc_counts(seq);
        gc_count += gc as i64;
        gc_known += known as i64;

        // Quality stats
        for (i, &q) in qual.iter().enumerate() {
            let phred = (q as f64) - 33.0;
            qual_sum += phred;
            total_qual_bases += 1;
            if phred >= 20.0 {
                q20_bases += 1;
            }
            if phred >= 30.0 {
                q30_bases += 1;
            }
            if i < max_pos {
                pos_qual_sum[i] += phred;
                pos_qual_count[i] += 1;
            }
        }

        // Per-position N count
        for (i, &b) in seq.iter().enumerate() {
            if i >= max_pos {
                break;
            }
            if b == b'N' || b == b'n' {
                pos_n_count[i] += 1;
            }
        }

        // Adapter contamination check (in tail of read)
        if seq.len() >= 20 {
            let tail = &seq[seq.len() - 20..];
            for (ai, (adapter_seq, _)) in KNOWN_ADAPTERS.iter().enumerate() {
                let ab = adapter_seq.as_bytes();
                let check_len = ab.len().min(tail.len());
                if check_len >= 8 {
                    for start in 0..tail.len() {
                        let remaining = tail.len() - start;
                        let cl = check_len.min(remaining);
                        if cl >= 8 {
                            let mm: usize = tail[start..start + cl]
                                .iter()
                                .zip(&ab[..cl])
                                .filter(|(a, b)| !a.eq_ignore_ascii_case(b))
                                .count();
                            if mm <= 1 {
                                adapter_hit_counts[ai] += 1;
                                break;
                            }
                        }
                    }
                }
            }
        }

        // Duplication sampling
        if dup_sampled < max_dup_reads && seq.len() >= dup_prefix_len {
            let prefix = seq[..dup_prefix_len].to_vec();
            *dup_set.entry(prefix).or_insert(0) += 1;
            dup_sampled += 1;
        }
    }

    if total_reads == 0 {
        let mut result = RecordMap::new();
        result.insert("total_reads".to_string(), Value::Int(0));
        result.insert("total_bases".to_string(), Value::Int(0));
        return Ok(Value::Record((result).into()));
    }

    // Length distribution
    lengths.sort_unstable();
    let min_len = *lengths.first().unwrap() as i64;
    let max_len_val = *lengths.last().unwrap() as i64;
    let mean_len = total_bases as f64 / total_reads as f64;
    let median_len = lengths[lengths.len() / 2] as i64;

    let n50 = bio_core::seq_ops::n50(&lengths.iter().map(|&l| l as i64).collect::<Vec<_>>());

    // GC content
    let gc_fraction = if gc_known > 0 {
        gc_count as f64 / gc_known as f64
    } else {
        0.0
    };

    // Quality stats
    let mean_quality = if total_qual_bases > 0 {
        qual_sum / total_qual_bases as f64
    } else {
        0.0
    };
    let q20_pct = if total_qual_bases > 0 {
        q20_bases as f64 / total_qual_bases as f64 * 100.0
    } else {
        0.0
    };
    let q30_pct = if total_qual_bases > 0 {
        q30_bases as f64 / total_qual_bases as f64 * 100.0
    } else {
        0.0
    };

    // Per-position mean quality (trim to actual max read length)
    let actual_max_pos = lengths.last().copied().unwrap_or(0).min(max_pos);
    let per_pos_quality: Vec<Value> = (0..actual_max_pos)
        .map(|i| {
            if pos_qual_count[i] > 0 {
                Value::Float(pos_qual_sum[i] / pos_qual_count[i] as f64)
            } else {
                Value::Float(0.0)
            }
        })
        .collect();

    // Per-position N fraction
    let per_pos_n: Vec<Value> = (0..actual_max_pos)
        .map(|i| {
            if pos_qual_count[i] > 0 {
                Value::Float(pos_n_count[i] as f64 / pos_qual_count[i] as f64)
            } else {
                Value::Float(0.0)
            }
        })
        .collect();

    // Adapter contamination rates
    let mut adapter_results = Vec::new();
    for (i, (adapter_seq, adapter_name)) in KNOWN_ADAPTERS.iter().enumerate() {
        let rate = adapter_hit_counts[i] as f64 / total_reads as f64;
        let mut rec = RecordMap::new();
        rec.insert("adapter".to_string(), Value::Str(adapter_seq.to_string()));
        rec.insert("name".to_string(), Value::Str(adapter_name.to_string()));
        rec.insert("count".to_string(), Value::Int(adapter_hit_counts[i]));
        rec.insert("rate".to_string(), Value::Float(rate));
        adapter_results.push(Value::Record((rec).into()));
    }

    // Duplication rate
    let dup_rate = if dup_sampled > 0 {
        let unique = dup_set.len();
        1.0 - (unique as f64 / dup_sampled as f64)
    } else {
        0.0
    };

    // Build result record
    let mut result = RecordMap::new();
    result.insert("total_reads".to_string(), Value::Int(total_reads));
    result.insert("total_bases".to_string(), Value::Int(total_bases));

    // Length distribution sub-record
    let mut len_dist = RecordMap::new();
    len_dist.insert("min".to_string(), Value::Int(min_len));
    len_dist.insert("max".to_string(), Value::Int(max_len_val));
    len_dist.insert("mean".to_string(), Value::Float(mean_len));
    len_dist.insert("median".to_string(), Value::Int(median_len));
    len_dist.insert("n50".to_string(), Value::Int(n50));
    result.insert("length".to_string(), Value::Record((len_dist).into()));

    // Quality distribution sub-record
    let mut qual_dist = RecordMap::new();
    qual_dist.insert("mean".to_string(), Value::Float(mean_quality));
    qual_dist.insert("q20_pct".to_string(), Value::Float(q20_pct));
    qual_dist.insert("q30_pct".to_string(), Value::Float(q30_pct));
    qual_dist.insert(
        "per_position".to_string(),
        Value::List((per_pos_quality).into()),
    );
    result.insert("quality".to_string(), Value::Record((qual_dist).into()));

    result.insert("gc_content".to_string(), Value::Float(gc_fraction));
    result.insert("n_content".to_string(), Value::List((per_pos_n).into()));
    result.insert(
        "adapters".to_string(),
        Value::List((adapter_results).into()),
    );
    result.insert("duplication_rate".to_string(), Value::Float(dup_rate));

    Ok(Value::Record((result).into()))
}

// ── Bio accessor implementations ───────────────────────────────────

/// Convert a Record with {chrom, start, end} or a Table with those columns -> Interval(s).
/// Accepts both BED-style (chrom/start/end) and GFF-style (seqid/start/end).
fn builtin_to_interval(val: &Value) -> Result<Value> {
    match val {
        Value::Record(fields) => record_to_interval(fields).map(Value::Interval),
        Value::Table(t) => {
            let mut intervals = Vec::with_capacity(t.rows.len());
            // Find column indices once
            let chrom_ci = t.col_index("chrom").or_else(|| t.col_index("seqid"));
            let start_ci = t.col_index("start");
            let end_ci = t.col_index("end");
            let strand_ci = t.col_index("strand");

            let chrom_ci = chrom_ci.ok_or_else(|| {
                BioLangError::type_error(
                    "to_interval() table needs 'chrom' or 'seqid' column",
                    None,
                )
            })?;
            let start_ci = start_ci.ok_or_else(|| {
                BioLangError::type_error("to_interval() table needs 'start' column", None)
            })?;
            let end_ci = end_ci.ok_or_else(|| {
                BioLangError::type_error("to_interval() table needs 'end' column", None)
            })?;

            for row in t.rows.iter() {
                let chrom = chromosome(&row[chrom_ci])?;
                let start = val_to_i64(&row[start_ci], "to_interval", "start")?;
                let end = val_to_i64(&row[end_ci], "to_interval", "end")?;
                let strand = strand_ci
                    .and_then(|ci| match &row[ci] {
                        Value::Str(s) => Some(Strand::from_str_lossy(s)),
                        _ => None,
                    })
                    .unwrap_or(Strand::Unknown);
                intervals.push(Value::Interval(GenomicInterval {
                    chrom,
                    start,
                    end,
                    strand,
                }));
            }
            Ok(Value::List((intervals).into()))
        }
        Value::Interval(_) => Ok(val.clone()),
        other => Err(BioLangError::type_error(
            format!(
                "to_interval() requires Record or Table, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

fn chromosome(value: &Value) -> Result<String> {
    value.as_name().map(Cow::into_owned).ok_or_else(|| {
        BioLangError::type_error(
            format!("to_interval() chrom must be Str, got {}", value.type_of()),
            None,
        )
    })
}

fn record_to_interval(fields: &RecordMap) -> Result<GenomicInterval> {
    let chrom = fields
        .get("chrom")
        .or_else(|| fields.get("seqid"))
        .ok_or_else(|| {
            BioLangError::type_error("to_interval() record needs 'chrom' or 'seqid' field", None)
        })?;
    let chrom = chromosome(chrom)?;
    let start = fields.get("start").ok_or_else(|| {
        BioLangError::type_error("to_interval() record needs 'start' field", None)
    })?;
    let end = fields
        .get("end")
        .ok_or_else(|| BioLangError::type_error("to_interval() record needs 'end' field", None))?;
    let start = val_to_i64(start, "to_interval", "start")?;
    let end = val_to_i64(end, "to_interval", "end")?;
    let strand = fields
        .get("strand")
        .and_then(|v| match v {
            Value::Str(s) => Some(Strand::from_str_lossy(s)),
            _ => None,
        })
        .unwrap_or(Strand::Unknown);
    Ok(GenomicInterval {
        chrom,
        start,
        end,
        strand,
    })
}

/// Parse VCF INFO field: "DP=100;AF=0.5;DB" -> Record {DP: 100, AF: 0.5, DB: true}
/// If key is given, return just that value.
/// Accepts a Str (raw INFO) or a Record (extracts .info field).
fn builtin_parse_info(val: &Value, key: Option<&str>) -> Result<Value> {
    let info_str = match val {
        Value::Str(s) => s.clone(),
        Value::Record(fields) => match fields.get("info") {
            Some(Value::Str(s)) => s.clone(),
            Some(Value::Nil) | None => {
                return Ok(if key.is_some() {
                    Value::Nil
                } else {
                    Value::Record(RecordMap::new().into())
                })
            }
            Some(other) => {
                return Err(BioLangError::type_error(
                    format!(
                        "parse_info() info field must be Str, got {}",
                        other.type_of()
                    ),
                    None,
                ))
            }
        },
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "parse_info() requires Str or Record, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    if info_str == "." || info_str.is_empty() {
        return Ok(if key.is_some() {
            Value::Nil
        } else {
            Value::Record(RecordMap::new().into())
        });
    }

    let parsed = parse_vcf_info_str(&info_str);

    if let Some(k) = key {
        Ok(parsed.get(k).cloned().unwrap_or(Value::Nil))
    } else {
        Ok(Value::Record((parsed).into()))
    }
}

fn parse_vcf_info_str(info: &str) -> RecordMap {
    let mut result = RecordMap::new();
    for field in info.split(';') {
        let field = field.trim();
        if field.is_empty() {
            continue;
        }
        if let Some((k, v)) = field.split_once('=') {
            result.insert(k.to_string(), parse_info_value(v));
        } else {
            // Flag field (no value) — treat as true
            result.insert(field.to_string(), Value::Bool(true));
        }
    }
    result
}

fn parse_info_value(v: &str) -> Value {
    // Try int first
    if let Ok(n) = v.parse::<i64>() {
        return Value::Int(n);
    }
    // Try float
    if let Ok(f) = v.parse::<f64>() {
        return Value::Float(f);
    }
    // Multi-value (comma-separated)
    if v.contains(',') {
        let items: Vec<Value> = v.split(',').map(|s| parse_info_value(s.trim())).collect();
        return Value::List((items).into());
    }
    Value::Str(v.to_string())
}

/// Parse GFF/GTF attributes: "ID=gene1;Name=TP53;biotype=protein_coding" -> Record
/// GTF format: 'gene_id "ENSG00000141510"; gene_name "TP53"' also supported.
/// If key is given, return just that value.
fn builtin_parse_attr(val: &Value, key: Option<&str>) -> Result<Value> {
    let attr_str = match val {
        Value::Str(s) => s.clone(),
        Value::Record(fields) => match fields.get("attributes") {
            Some(Value::Str(s)) => s.clone(),
            Some(Value::Nil) | None => {
                return Ok(if key.is_some() {
                    Value::Nil
                } else {
                    Value::Record(RecordMap::new().into())
                })
            }
            Some(other) => {
                return Err(BioLangError::type_error(
                    format!(
                        "parse_attr() attributes field must be Str, got {}",
                        other.type_of()
                    ),
                    None,
                ))
            }
        },
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "parse_attr() requires Str or Record, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    if attr_str == "." || attr_str.is_empty() {
        return Ok(if key.is_some() {
            Value::Nil
        } else {
            Value::Record(RecordMap::new().into())
        });
    }

    let parsed = parse_gff_attr_str(&attr_str);

    if let Some(k) = key {
        Ok(parsed.get(k).cloned().unwrap_or(Value::Nil))
    } else {
        Ok(Value::Record((parsed).into()))
    }
}

fn parse_gff_attr_str(attr: &str) -> RecordMap {
    let mut result = RecordMap::new();
    // Detect format: GTF uses space + quotes, GFF3 uses = and ;
    let is_gtf = attr.contains("\" ") || attr.contains("\";");
    if is_gtf {
        // GTF: gene_id "ENSG..."; gene_name "TP53";
        result = bl_core::bio_rows::gtf_attributes(attr);
    } else {
        // GFF3: ID=gene1;Name=TP53;Dbxref=GeneID:1234,HGNC:5678
        for field in attr.split(';') {
            let field = field.trim();
            if field.is_empty() {
                continue;
            }
            if let Some((k, v)) = field.split_once('=') {
                let v = v.trim();
                if v.contains(',') {
                    let items: Vec<Value> = v
                        .split(',')
                        .map(|s| Value::Str(s.trim().to_string()))
                        .collect();
                    result.insert(k.to_string(), Value::List((items).into()));
                } else {
                    result.insert(k.to_string(), Value::Str(v.to_string()));
                }
            }
        }
    }
    result
}

/// Parse FASTQ quality string -> List of Phred scores (Int).
/// Phred+33 encoding (standard Illumina 1.8+).
fn builtin_parse_qual(val: &Value) -> Result<Value> {
    let qual_str = match val {
        Value::Str(s) => s.clone(),
        Value::Record(fields) => match fields.get("quality") {
            Some(Value::Str(s)) => s.clone(),
            Some(Value::Nil) | None => return Ok(Value::List((Vec::new()).into())),
            Some(other) => {
                return Err(BioLangError::type_error(
                    format!(
                        "parse_qual() quality field must be Str, got {}",
                        other.type_of()
                    ),
                    None,
                ))
            }
        },
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "parse_qual() requires Str or Record, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    let scores: Vec<Value> = qual_str
        .bytes()
        .map(|b| Value::Int((b as i64) - 33))
        .collect();
    Ok(Value::List((scores).into()))
}

/// Base composition of a DNA/RNA sequence -> Record {A: n, T: n, G: n, C: n, N: n, GC: 0.xx}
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
    let total = data.len() as f64;
    let gc = (*counts.get(&'G').unwrap_or(&0) + *counts.get(&'C').unwrap_or(&0)) as f64;

    let mut result = RecordMap::new();
    // Standard bases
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
        Value::Float(if total > 0.0 { gc / total } else { 0.0 }),
    );
    result.insert("total".to_string(), Value::Int(data.len() as i64));
    Ok(Value::Record((result).into()))
}

fn val_to_i64(val: &Value, func: &str, field: &str) -> Result<i64> {
    match val {
        Value::Int(n) => Ok(*n),
        Value::Float(f) => Ok(*f as i64),
        other => Err(BioLangError::type_error(
            format!("{func}() {field} must be numeric, got {}", other.type_of()),
            None,
        )),
    }
}

// ── Helpers ────────────────────────────────────────────────────────

/// The region asked for in a `read_*` reader's second argument, which is a
/// region (`"chr1:100-200"` or `{region: "chr1:100-200"}`) or a mode
/// (`"table"`, `"stream"`, `{stream: false}`).
///
/// Anything else is an error. It used to be ignored, so a typo in the option
/// name or a number where the region belongs read the whole file instead of
/// the part asked for.
fn region_arg(args: &[Value], func: &str) -> Result<Option<String>> {
    let Some(second) = args.get(1) else {
        return Ok(None);
    };
    let usage = "a region such as \"chr1:100-200\" or {region: \"chr1:100-200\"}";
    match second {
        Value::Str(s) if is_mode(s) => Ok(None),
        Value::Str(s) => Ok(Some(s.clone())),
        Value::Record(opts) => {
            let mut region = None;
            for (key, value) in opts.iter() {
                match (key.as_str(), value) {
                    ("region", Value::Str(s)) => region = Some(s.clone()),
                    ("region", other) => {
                        return Err(BioLangError::type_error(
                            format!(
                            "{func}(): region must be a string such as \"chr1:100-200\", got {}",
                            other.type_of()
                        ),
                            None,
                        ))
                    }
                    ("stream" | "table", flag) => mode_flag(func, key, flag)?,
                    (other, _) => {
                        return Err(BioLangError::type_error(
                            format!(
                                "{func}() has no option '{other}'. Its second argument is {usage}"
                            ),
                            None,
                        ))
                    }
                }
            }
            Ok(region)
        }
        other => Err(BioLangError::type_error(
            format!(
                "{func}(): the second argument must be {usage}, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

/// The second argument of `read_cram` and `cram`: a region, or a record of
/// `reference` (the FASTA the file was compressed against), `region` and,
/// for `cram`, `stream`/`table`.
fn cram_options(args: &[Value], func: &str) -> Result<crate::cram::CramOptions> {
    let mut options = crate::cram::CramOptions::default();
    let usage = "a region such as \"chr1:100-200\", or {reference: \"genome.fa\", region: \"chr1:100-200\"}";
    let text = |key: &str, value: &Value| match value {
        Value::Str(s) => Ok(s.clone()),
        other => Err(BioLangError::type_error(
            format!("{func}(): {key} must be a string, got {}", other.type_of()),
            None,
        )),
    };
    match args.get(1) {
        None => {}
        Some(Value::Str(s)) if func == "cram" && is_mode(s) => {}
        Some(Value::Str(s)) => options.region = Some(s.clone()),
        Some(Value::Record(fields)) => {
            for (key, value) in fields.iter() {
                match key.as_str() {
                    "reference" => options.reference = Some(text(key, value)?),
                    "region" => options.region = Some(text(key, value)?),
                    "stream" | "table" if func == "cram" => mode_flag(func, key, value)?,
                    other => {
                        return Err(BioLangError::type_error(
                            format!(
                                "{func}() has no option '{other}'. Its second argument is {usage}"
                            ),
                            None,
                        ))
                    }
                }
            }
        }
        Some(other) => {
            return Err(BioLangError::type_error(
                format!(
                    "{func}(): the second argument must be {usage}, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    }
    Ok(options)
}

/// `stream` and `table` are switches: anything but true or false is a
/// mistake, not a value to guess the truth of.
fn mode_flag(func: &str, key: &str, value: &Value) -> Result<()> {
    match value {
        Value::Bool(_) => Ok(()),
        other => Err(BioLangError::type_error(
            format!(
                "{func}(): {key} must be true or false, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

fn is_mode(text: &str) -> bool {
    text.eq_ignore_ascii_case("table") || text.eq_ignore_ascii_case("stream")
}

fn wants_no_stream(args: &[Value]) -> bool {
    if args.len() > 1 {
        // `fasta(path, "table")` is the form the quickstart, the tutorials, and
        // the docs all use — ten call sites against two for the record form.
        // Only the record was ever implemented, so the string was accepted and
        // silently ignored, handing back a Stream to code that then called
        // nrow() on it.
        if let Value::Str(mode) = &args[1] {
            return mode.eq_ignore_ascii_case("table");
        }
        if let Value::Record(opts) = &args[1] {
            if let Some(v) = opts.get("stream") {
                return !v.is_truthy();
            }
            // Also support {table: true}
            if let Some(v) = opts.get("table") {
                return v.is_truthy();
            }
        }
    }
    false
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
            format!("{func}() requires Int, got {}", other.type_of()),
            None,
        )),
    }
}

#[allow(dead_code)]
fn require_float(val: &Value, func: &str) -> Result<f64> {
    match val {
        Value::Float(f) => Ok(*f),
        Value::Int(n) => Ok(*n as f64),
        other => Err(BioLangError::type_error(
            format!("{func}() requires Float, got {}", other.type_of()),
            None,
        )),
    }
}

/// Accept either Float or Int, returning f64.
fn require_float_or_int(val: &Value, func: &str) -> Result<f64> {
    match val {
        Value::Float(f) => Ok(*f),
        Value::Int(n) => Ok(*n as f64),
        other => Err(BioLangError::type_error(
            format!("{func}() requires a number, got {}", other.type_of()),
            None,
        )),
    }
}

fn require_record(val: &Value, func: &str) -> Result<RecordMap> {
    match val {
        Value::Record(r) => Ok((**r).clone()),
        other => Err(BioLangError::type_error(
            format!("{func}() requires Record, got {}", other.type_of()),
            None,
        )),
    }
}

fn require_list(val: &Value, func: &str) -> Result<Vec<Value>> {
    match val {
        Value::List(l) => Ok((**l).clone()),
        other => Err(BioLangError::type_error(
            format!("{func}() requires List, got {}", other.type_of()),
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
    if !bio_core::seq_ops::is_valid_dna(s) {
        for (i, c) in s.chars().enumerate() {
            if !matches!(c.to_ascii_uppercase(), 'A' | 'T' | 'G' | 'C' | 'N') {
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

fn validate_rna(s: &str) -> Result<()> {
    if !bio_core::seq_ops::is_valid_rna(s) {
        for (i, c) in s.chars().enumerate() {
            if !matches!(c.to_ascii_uppercase(), 'A' | 'U' | 'G' | 'C' | 'N') {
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

// ── Option extraction helpers for Record-based options ──────────────

/// Extract an optional integer from a Record, with a default.
fn opt_int(opts: &RecordMap, key: &str, default: i64) -> i64 {
    match opts.get(key) {
        Some(Value::Int(n)) => *n,
        Some(Value::Float(f)) => *f as i64,
        _ => default,
    }
}

/// Extract an optional float from a Record, with a default.
fn opt_float(opts: &RecordMap, key: &str, default: f64) -> f64 {
    match opts.get(key) {
        Some(Value::Float(f)) => *f,
        Some(Value::Int(n)) => *n as f64,
        _ => default,
    }
}

/// Extract an optional bool from a Record, with a default.
fn opt_bool(opts: &RecordMap, key: &str, default: bool) -> bool {
    match opts.get(key) {
        Some(Value::Bool(b)) => *b,
        Some(v) => v.is_truthy(),
        None => default,
    }
}

// ══════════════════════════════════════════════════════════════════════
// Variant Analysis Builtins
// ══════════════════════════════════════════════════════════════════════

/// The variants of an argument as a table: a table with a ref column, or the
/// list of Variants that read_vcf() gives.
fn require_vcf_table<'a>(
    val: &'a Value,
    func: &str,
) -> Result<std::borrow::Cow<'a, bl_core::value::Table>> {
    use std::borrow::Cow;
    match val {
        Value::Table(t) if t.vcf_col("ref").is_some() => Ok(Cow::Borrowed(t)),
        Value::Table(_) => Err(BioLangError::type_error(
            format!("{func}() table needs a 'ref' or 'REF' column"),
            None,
        )),
        Value::List(items) => bl_core::value::Table::from_variants(items)
            .map(Cow::Owned)
            .ok_or_else(|| {
                BioLangError::type_error(
                    format!("{func}() requires a List of Variants or a VCF Table; the list holds other values"),
                    None,
                )
            }),
        other => Err(BioLangError::type_error(
            format!(
                "{func}() requires a List of Variants or a VCF Table, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

fn vcf_ref_alt_cols(t: &bl_core::value::Table) -> (usize, usize) {
    let ref_ci = t.vcf_col("ref").unwrap();
    let alt_ci = t.vcf_col("alt").unwrap_or(ref_ci + 1);
    (ref_ci, alt_ci)
}

fn val_as_str(v: &Value) -> &str {
    match v {
        Value::Str(s) => s.as_str(),
        _ => ".",
    }
}

/// normalize_variant(table) -> Table
/// Left-align and trim variant alleles: remove common suffixes, then common prefixes.
fn builtin_normalize_variant(args: Vec<Value>) -> Result<Value> {
    let t = require_vcf_table(&args[0], "normalize_variant")?;
    let (ref_ci, alt_ci) = vcf_ref_alt_cols(&t);
    let pos_ci = t.col_index("pos").or_else(|| t.col_index("POS"));

    let mut new_rows: Vec<Vec<Value>> = Vec::with_capacity(t.rows.len());
    for row in t.rows.iter() {
        let mut row: Vec<Value> = row.clone();
        let ref_allele = val_as_str(&row[ref_ci]).to_string();
        let alt_allele = val_as_str(&row[alt_ci]).to_string();

        // A site with several ALT alleles (ALT = T,TAA) loses only what all of
        // them share with REF, as one position holds for all of them. An
        // allele that is not bases (`*`, `<DEL>`, `.`) leaves the row as it is.
        let alts: Vec<&str> = alt_allele.split(',').collect();
        let bases =
            |allele: &str| !allele.is_empty() && allele.bytes().all(|b| b.is_ascii_alphabetic());
        if !bases(&ref_allele) || !alts.iter().all(|alt| bases(alt)) {
            new_rows.push(row);
            continue;
        }
        let alleles: Vec<&[u8]> = std::iter::once(ref_allele.as_bytes())
            .chain(alts.iter().map(|alt| alt.as_bytes()))
            .collect();
        let shortest = alleles.iter().map(|a| a.len()).min().unwrap_or(1);
        // Trim the common suffix, then the common prefix, and keep a base.
        let mut suffix_trim = 0;
        while suffix_trim + 1 < shortest
            && alleles.iter().all(|a| {
                a[a.len() - 1 - suffix_trim] == alleles[0][alleles[0].len() - 1 - suffix_trim]
            })
        {
            suffix_trim += 1;
        }
        let mut prefix_trim = 0;
        while prefix_trim + 1 + suffix_trim < shortest
            && alleles
                .iter()
                .all(|a| a[prefix_trim] == alleles[0][prefix_trim])
        {
            prefix_trim += 1;
        }
        let trimmed = |allele: &str| allele[prefix_trim..allele.len() - suffix_trim].to_string();
        row[ref_ci] = Value::Str(trimmed(&ref_allele));
        row[alt_ci] = Value::Str(
            alts.iter()
                .map(|alt| trimmed(alt))
                .collect::<Vec<_>>()
                .join(","),
        );

        // Adjust position if we trimmed prefix
        if prefix_trim > 0 {
            if let Some(pi) = pos_ci {
                if let Value::Int(p) = &row[pi] {
                    row[pi] = Value::Int(p + prefix_trim as i64);
                }
            }
        }

        new_rows.push(row);
    }

    Ok(Value::Table(bl_core::value::Table::new(
        t.columns.clone(),
        new_rows,
    )))
}

/// tstv_ratio(table) -> Float
/// Compute transition/transversion ratio from a VCF table.
fn builtin_tstv_ratio(args: Vec<Value>) -> Result<Value> {
    let t = require_vcf_table(&args[0], "tstv_ratio")?;
    let (ref_ci, alt_ci) = vcf_ref_alt_cols(&t);

    let mut transitions: u64 = 0;
    let mut transversions: u64 = 0;

    for row in t.rows.iter() {
        let ref_a = val_as_str(&row[ref_ci]);
        let alt_str = val_as_str(&row[alt_ci]);
        for alt in alt_str.split(',') {
            let alt = alt.trim();
            if ref_a.len() == 1 && alt.len() == 1 {
                if bio_core::vcf_ops::is_transition(ref_a, alt) {
                    transitions += 1;
                } else {
                    transversions += 1;
                }
            }
        }
    }

    let ratio = if transversions > 0 {
        transitions as f64 / transversions as f64
    } else {
        0.0
    };
    Ok(Value::Float(ratio))
}

/// het_hom_ratio(table) -> Float
/// Compute heterozygous/homozygous ratio. Looks for FORMAT and first sample columns.
fn builtin_het_hom_ratio(args: Vec<Value>) -> Result<Value> {
    let t = require_vcf_table(&args[0], "het_hom_ratio")?;
    let fmt_ci = t.col_index("format").or_else(|| t.col_index("FORMAT"));
    // Find first sample column (column after FORMAT, or last column)
    let sample_ci = fmt_ci.map(|f| f + 1).filter(|&s| s < t.columns.len());

    let (fmt_ci, sample_ci) = match (fmt_ci, sample_ci) {
        (Some(f), Some(s)) => (f, s),
        _ => return Ok(Value::Float(0.0)),
    };

    let mut het: u64 = 0;
    let mut hom: u64 = 0;

    for row in t.rows.iter() {
        let format = val_as_str(&row[fmt_ci]);
        let sample = val_as_str(&row[sample_ci]);
        // 0/0 is homozygous reference, which the ratio leaves out.
        match bl_core::value::zygosity(&bl_core::value::sample_genotype(format, sample)) {
            Some(bl_core::value::Zygosity::Het) => het += 1,
            Some(bl_core::value::Zygosity::HomAlt) => hom += 1,
            _ => {}
        }
    }

    let ratio = if hom > 0 {
        het as f64 / hom as f64
    } else {
        0.0
    };
    Ok(Value::Float(ratio))
}

/// variant_stats(table) -> Record
/// Comprehensive variant summary: SNP/indel/MNP counts, Ts/Tv, multiallelic count.
fn builtin_variant_stats(args: Vec<Value>) -> Result<Value> {
    let t = require_vcf_table(&args[0], "variant_stats")?;
    let (ref_ci, alt_ci) = vcf_ref_alt_cols(&t);

    let variant_data: Vec<(String, Vec<String>)> = t
        .rows
        .iter()
        .map(|row| {
            let r = val_as_str(&row[ref_ci]).to_string();
            let a: Vec<String> = val_as_str(&row[alt_ci])
                .split(',')
                .map(|s| s.trim().to_string())
                .collect();
            (r, a)
        })
        .collect();

    let variant_refs: Vec<(&str, Vec<&str>)> = variant_data
        .iter()
        .map(|(r, a)| {
            (
                r.as_str(),
                a.iter().map(|s| s.as_str()).collect::<Vec<&str>>(),
            )
        })
        .collect();
    let pairs: Vec<(&str, &[&str])> = variant_refs
        .iter()
        .map(|(r, a)| (*r, a.as_slice()))
        .collect();
    let summary = bio_core::vcf_ops::summarize_variants(&pairs);

    let mut result = RecordMap::new();
    result.insert("total".to_string(), Value::Int(t.rows.len() as i64));
    result.insert("snp".to_string(), Value::Int(summary.snp as i64));
    result.insert("indel".to_string(), Value::Int(summary.indel as i64));
    result.insert("mnp".to_string(), Value::Int(summary.mnp as i64));
    result.insert("other".to_string(), Value::Int(summary.other as i64));
    result.insert(
        "transitions".to_string(),
        Value::Int(summary.transitions as i64),
    );
    result.insert(
        "transversions".to_string(),
        Value::Int(summary.transversions as i64),
    );
    result.insert("ts_tv_ratio".to_string(), Value::Float(summary.ts_tv_ratio));
    result.insert(
        "multiallelic".to_string(),
        Value::Int(summary.multiallelic as i64),
    );
    Ok(Value::Record((result).into()))
}

/// decompose_mnp(table) -> Table
/// Decompose multi-nucleotide polymorphisms into individual SNPs.
fn builtin_decompose_mnp(args: Vec<Value>) -> Result<Value> {
    let t = require_vcf_table(&args[0], "decompose_mnp")?;
    let (ref_ci, alt_ci) = vcf_ref_alt_cols(&t);
    let pos_ci = t.col_index("pos").or_else(|| t.col_index("POS"));

    let mut new_rows = Vec::new();
    for row in t.rows.iter() {
        let ref_a = val_as_str(&row[ref_ci]);
        let alt_a = val_as_str(&row[alt_ci]);

        // With several ALT alleles the text has the length of none of them.
        if ref_a.len() == alt_a.len() && ref_a.len() > 1 && !alt_a.contains(',') {
            // Decompose: create one SNP per differing position
            let base_pos: Option<i64> = pos_ci.and_then(|pi| match &row[pi] {
                Value::Int(p) => Some(*p),
                _ => None,
            });

            for (i, (rb, ab)) in ref_a.bytes().zip(alt_a.bytes()).enumerate() {
                if rb != ab {
                    let mut new_row = row.clone();
                    new_row[ref_ci] = Value::Str(String::from(rb as char));
                    new_row[alt_ci] = Value::Str(String::from(ab as char));
                    if let (Some(pi), Some(bp)) = (pos_ci, base_pos) {
                        new_row[pi] = Value::Int(bp + i as i64);
                    }
                    new_rows.push(new_row);
                }
            }
        } else {
            new_rows.push(row.clone());
        }
    }

    Ok(Value::Table(bl_core::value::Table::new(
        t.columns.clone(),
        new_rows,
    )))
}

/// filter_pass(table) -> Table
/// Keep only rows where FILTER column is "PASS" or ".".
fn builtin_filter_pass(args: Vec<Value>) -> Result<Value> {
    let t = require_vcf_table(&args[0], "filter_pass")?;
    let filter_ci = t.col_index("filter").or_else(|| t.col_index("FILTER"));

    let new_rows: Vec<Vec<Value>> = match filter_ci {
        Some(fi) => t
            .rows
            .iter()
            .filter(|row| {
                let f = val_as_str(&row[fi]);
                f == "PASS" || f == "." || f.is_empty()
            })
            .cloned()
            .collect(),
        None => t.rows.to_vec(), // No FILTER column — keep all
    };

    Ok(Value::Table(bl_core::value::Table::new(
        t.columns.clone(),
        new_rows,
    )))
}

// ══════════════════════════════════════════════════════════════════════
// RNA-seq Normalization Builtins
// ══════════════════════════════════════════════════════════════════════

fn require_table<'a>(val: &'a Value, func: &str) -> Result<&'a bl_core::value::Table> {
    match val {
        Value::Table(t) => Ok(t),
        other => Err(BioLangError::type_error(
            format!("{func}() requires Table, got {}", other.type_of()),
            None,
        )),
    }
}

/// The gene and the number of each row: the columns `gene` and `name`, else
/// the first two.
fn gene_values(table: &Value, name: &str, func: &str) -> Result<Vec<(String, f64)>> {
    let table = require_table(table, func)?;
    let gene_column = table.col_index("gene").unwrap_or(0);
    let value_column = table.col_index(name).unwrap_or(1);
    if value_column >= table.columns.len() && !table.rows.is_empty() {
        return Err(BioLangError::type_error(
            format!("{func}() needs a table with a gene and a {name} column"),
            None,
        ));
    }
    let number = |gene: &str, value: &Value| match value {
        Value::Int(n) => Ok(*n as f64),
        Value::Float(f) if !f.is_nan() => Ok(*f),
        other => Err(BioLangError::type_error(
            format!("{func}(): the {name} of gene {gene} is not a number, got {other}"),
            None,
        )),
    };
    table
        .rows
        .iter()
        .map(|row| {
            let gene = row[gene_column]
                .as_name()
                .map_or(".".into(), Cow::into_owned);
            let value = number(&gene, &row[value_column])?;
            Ok((gene, value))
        })
        .collect()
}

/// The length of every gene counted. One without a length is an error: a
/// guess would change the result of every other gene as well.
fn gene_lengths(
    counts: &[(String, f64)],
    lengths: &Value,
    func: &str,
) -> Result<HashMap<String, f64>> {
    let mut lengths: HashMap<String, f64> =
        gene_values(lengths, "length", func)?.into_iter().collect();
    lengths.retain(|_, length| *length > 0.0);
    let without: Vec<&str> = counts
        .iter()
        .map(|(gene, _)| gene.as_str())
        .filter(|gene| !lengths.contains_key(*gene))
        .collect();
    let Some(first) = without.first() else {
        return Ok(lengths);
    };
    Err(BioLangError::type_error(
        format!(
            "{func}(): {} of {} genes have no length, such as {first}; add their lengths or leave those genes out",
            without.len(),
            counts.len()
        ),
        None,
    ))
}

/// tpm(counts_table, lengths_table) -> Table
/// Transcripts Per Million normalization.
/// counts_table: columns [gene, count], lengths_table: columns [gene, length]
fn builtin_tpm(args: Vec<Value>) -> Result<Value> {
    let counts = gene_values(&args[0], "count", "tpm")?;
    let lengths = gene_lengths(&counts, &args[1], "tpm")?;

    // Reads per kilobase, then scaled so that they add up to a million.
    let rpk = |(gene, count): &(String, f64)| count / (lengths[gene] / 1000.0);
    let scale = counts.iter().map(rpk).sum::<f64>() / 1_000_000.0;
    let rows = counts
        .iter()
        .map(|row| {
            let tpm = if scale > 0.0 { rpk(row) / scale } else { 0.0 };
            vec![Value::Str(row.0.clone()), Value::Float(tpm)]
        })
        .collect();

    Ok(Value::Table(bl_core::value::Table::new(
        vec!["gene".to_string(), "tpm".to_string()],
        rows,
    )))
}

/// fpkm(counts_table, lengths_table, total_reads) -> Table
/// Fragments Per Kilobase per Million mapped reads.
fn builtin_fpkm(args: Vec<Value>) -> Result<Value> {
    let counts = gene_values(&args[0], "count", "fpkm")?;
    let lengths = gene_lengths(&counts, &args[1], "fpkm")?;
    let total_reads = require_float_or_int(&args[2], "fpkm")?;

    let scale = total_reads / 1_000_000.0;
    let rows = counts
        .into_iter()
        .map(|(gene, count)| {
            let fpkm = if scale > 0.0 {
                count / (scale * (lengths[&gene] / 1000.0))
            } else {
                0.0
            };
            vec![Value::Str(gene), Value::Float(fpkm)]
        })
        .collect();

    Ok(Value::Table(bl_core::value::Table::new(
        vec!["gene".to_string(), "fpkm".to_string()],
        rows,
    )))
}

/// cpm(counts_table) -> Table
/// Counts Per Million normalization.
fn builtin_cpm(args: Vec<Value>) -> Result<Value> {
    let counts = gene_values(&args[0], "count", "cpm")?;
    let scale = counts.iter().map(|(_, count)| count).sum::<f64>() / 1_000_000.0;
    let rows = counts
        .into_iter()
        .map(|(gene, count)| {
            let cpm = if scale > 0.0 { count / scale } else { 0.0 };
            vec![Value::Str(gene), Value::Float(cpm)]
        })
        .collect();

    Ok(Value::Table(bl_core::value::Table::new(
        vec!["gene".to_string(), "cpm".to_string()],
        rows,
    )))
}

// ══════════════════════════════════════════════════════════════════════
// Sequence Analysis Builtins
// ══════════════════════════════════════════════════════════════════════

/// codon_usage(dna_or_rna) -> Record
/// Count occurrences of each codon in a coding sequence.
fn builtin_codon_usage(args: Vec<Value>) -> Result<Value> {
    let data = get_seq_data(&args[0], "codon_usage")?;
    let seq = data.to_uppercase();
    // Sorted by codon, so the record's key order is the same every run.
    let mut counts: std::collections::BTreeMap<String, i64> = std::collections::BTreeMap::new();

    let bases = seq.as_bytes();
    let n_codons = bases.len() / 3;
    for i in 0..n_codons {
        let codon = std::str::from_utf8(&bases[i * 3..i * 3 + 3]).unwrap_or("???");
        *counts.entry(codon.to_string()).or_insert(0) += 1;
    }

    let total = n_codons as f64;
    let mut result = RecordMap::new();
    for (codon, count) in &counts {
        let mut rec = RecordMap::new();
        rec.insert("count".to_string(), Value::Int(*count));
        rec.insert(
            "frequency".to_string(),
            Value::Float(if total > 0.0 {
                *count as f64 / total
            } else {
                0.0
            }),
        );
        result.insert(codon.clone(), Value::Record((rec).into()));
    }

    Ok(Value::Record((result).into()))
}

/// tm(dna) -> Float
/// Calculate melting temperature using the Wallace rule (short oligos) or nearest-neighbor
/// approximation. For sequences <= 14bp: Tm = 2*(A+T) + 4*(G+C).
/// For longer: basic salt-adjusted formula.
fn builtin_tm(args: Vec<Value>) -> Result<Value> {
    let seq = require_dna(&args[0], "tm")?;
    let data = seq.data.to_uppercase();
    let len = data.len();
    if len == 0 {
        return Ok(Value::Float(0.0));
    }

    let gc = data.chars().filter(|&c| c == 'G' || c == 'C').count();
    let at = data.chars().filter(|&c| c == 'A' || c == 'T').count();

    let tm = if len <= 14 {
        // Wallace rule
        (2 * at + 4 * gc) as f64
    } else {
        // Basic salt-adjusted: Tm = 64.9 + 41 * (gc - 16.4) / len
        64.9 + 41.0 * (gc as f64 - 16.4) / len as f64
    };

    Ok(Value::Float(tm))
}

/// Common restriction enzyme recognition sites.
const RESTRICTION_ENZYMES: &[(&str, &str)] = &[
    ("EcoRI", "GAATTC"),
    ("BamHI", "GGATCC"),
    ("HindIII", "AAGCTT"),
    ("NotI", "GCGGCCGC"),
    ("XhoI", "CTCGAG"),
    ("SalI", "GTCGAC"),
    ("NdeI", "CATATG"),
    ("NcoI", "CCATGG"),
    ("XbaI", "TCTAGA"),
    ("SpeI", "ACTAGT"),
    ("BglII", "AGATCT"),
    ("KpnI", "GGTACC"),
    ("SacI", "GAGCTC"),
    ("PstI", "CTGCAG"),
    ("SmaI", "CCCGGG"),
    ("ApaI", "GGGCCC"),
    ("ClaI", "ATCGAT"),
    ("EcoRV", "GATATC"),
    ("ScaI", "AGTACT"),
    ("SphI", "GCATGC"),
];

/// restriction_sites(dna, enzyme_or_list) -> List of Records
/// Find restriction enzyme cut sites in a DNA sequence.
/// Second arg: enzyme name string or list of enzyme names.
fn builtin_restriction_sites(args: Vec<Value>) -> Result<Value> {
    let seq = require_dna(&args[0], "restriction_sites")?;
    let data = seq.data.to_uppercase();

    // Parse enzyme list
    let enzyme_names: Vec<String> = match &args[1] {
        Value::Str(s) => {
            if s == "*" || s == "all" {
                RESTRICTION_ENZYMES
                    .iter()
                    .map(|(n, _)| n.to_string())
                    .collect()
            } else {
                s.split(',').map(|e| e.trim().to_string()).collect()
            }
        }
        Value::List(list) => list
            .iter()
            .filter_map(|v| match v {
                Value::Str(s) => Some(s.clone()),
                _ => None,
            })
            .collect(),
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "restriction_sites() enzyme arg must be Str or List, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    let enzyme_map: HashMap<&str, &str> = RESTRICTION_ENZYMES.iter().copied().collect();
    let mut results = Vec::new();

    for name in &enzyme_names {
        let site = match enzyme_map.get(name.as_str()) {
            Some(s) => *s,
            None => {
                // Treat the name as a literal sequence
                name.as_str()
            }
        };
        let site_upper = site.to_uppercase();
        let positions = bio_core::seq_ops::find_motif(&data, &site_upper);
        if !positions.is_empty() {
            let mut rec = RecordMap::new();
            rec.insert("enzyme".to_string(), Value::Str(name.clone()));
            rec.insert("site".to_string(), Value::Str(site_upper));
            rec.insert("cuts".to_string(), Value::Int(positions.len() as i64));
            rec.insert(
                "positions".to_string(),
                Value::List(
                    positions
                        .into_iter()
                        .map(|p| Value::Int(p as i64))
                        .collect::<Vec<_>>()
                        .into(),
                ),
            );
            results.push(Value::Record((rec).into()));
        }
    }

    Ok(Value::List((results).into()))
}

// ══════════════════════════════════════════════════════════════════════
// BAM Analysis Builtins
// ══════════════════════════════════════════════════════════════════════

/// Open a BAM file and return (header, reader).
fn open_bam_reader(
    path: &str,
) -> Result<(
    noodles_sam::Header,
    noodles_bam::io::Reader<noodles_bgzf::io::Reader<crate::bgzf_blocks::BlockFile>>,
)> {
    let file = bl_core::disk::File::open(path).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("cannot open '{path}': {e}"),
            None,
        )
    })?;
    let mut reader = noodles_bam::io::Reader::new(crate::bgzf_blocks::block_file(file));
    let header = reader.read_header().map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("cannot read BAM header: {e}"),
            None,
        )
    })?;
    Ok((header, reader))
}

/// Read next BAM record; returns false on EOF.
fn read_next_bam(
    reader: &mut noodles_bam::io::Reader<noodles_bgzf::io::Reader<crate::bgzf_blocks::BlockFile>>,
    header: &noodles_sam::Header,
    record: &mut noodles_sam::alignment::RecordBuf,
) -> Result<bool> {
    match reader.read_record_buf(header, record) {
        Ok(0) => Ok(false),
        Ok(_) => Ok(true),
        Err(e) => Err(BioLangError::runtime(
            ErrorKind::IOError,
            format!("BAM read error: {e}"),
            None,
        )),
    }
}

/// Compute alignment span from a RecordBuf's CIGAR.
fn cigar_alignment_span(record: &noodles_sam::alignment::RecordBuf) -> usize {
    use noodles_sam::alignment::record::cigar::op::Kind;
    use noodles_sam::alignment::record::cigar::Op;
    use noodles_sam::alignment::record::Cigar;
    record
        .cigar()
        .iter()
        .filter_map(|r: std::result::Result<Op, _>| r.ok())
        .map(|op: Op| match op.kind() {
            Kind::Match
            | Kind::Deletion
            | Kind::Skip
            | Kind::SequenceMatch
            | Kind::SequenceMismatch => op.len(),
            _ => 0,
        })
        .sum()
}

/// depth(bam_path) or depth(bam_path, region) -> Record
/// Calculate summary depth from a BAM file.
fn builtin_depth(args: Vec<Value>) -> Result<Value> {
    let path = require_str(&args[0], "depth")?;
    // depth(bam, "chr1:1-100"): only that stretch, which used to be ignored.
    // The file is scanned, so no index is needed.
    let bounds = match args.get(1) {
        None | Some(Value::Nil) => None,
        Some(Value::Str(text)) => Some(crate::region::Bounds::parse("depth", text)?),
        Some(other) => {
            return Err(BioLangError::type_error(
                format!(
                    "depth() region must be a string such as \"chr1:100-200\", got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let (header, mut reader) = open_bam_reader(&path)?;
    let ref_names: Vec<String> = header
        .reference_sequences()
        .keys()
        .map(|name| name.to_string())
        .collect();
    let ref_lengths: Vec<i64> = header
        .reference_sequences()
        .values()
        .map(|rs| rs.length().get() as i64)
        .collect();
    let region_ref = match &bounds {
        None => None,
        Some(b) => match ref_names.iter().position(|name| *name == b.name) {
            Some(index) => Some(index),
            None => return Err(crate::region::unknown_name("depth", &b.name, &ref_names)),
        },
    };

    let mut total_bases: i64 = 0;
    let mut mapped_reads: i64 = 0;
    let mut total_reads: i64 = 0;

    let mut record = noodles_sam::alignment::RecordBuf::default();
    while read_next_bam(&mut reader, &header, &mut record)? {
        let flags = record.flags();
        let mapped = !(flags.is_unmapped() || flags.is_secondary() || flags.is_supplementary());
        let (Some(b), Some(region_ref)) = (&bounds, region_ref) else {
            total_reads += 1;
            if mapped {
                mapped_reads += 1;
                total_bases += cigar_alignment_span(&record) as i64;
            }
            continue;
        };
        // In a region, a read counts when it is placed there.
        if record.reference_sequence_id() != Some(region_ref) {
            continue;
        }
        let Some(start) = record.alignment_start().map(|p| usize::from(p) as i64) else {
            continue;
        };
        let span = (cigar_alignment_span(&record) as i64).max(1);
        let covered = b.overlap(&b.name, start, start + span - 1);
        if covered == 0 {
            continue;
        }
        total_reads += 1;
        if mapped {
            mapped_reads += 1;
            total_bases += covered;
        }
    }

    let genome_size: i64 = match (&bounds, region_ref) {
        (Some(b), Some(index)) => b.length_on(ref_lengths[index]),
        _ => ref_lengths.iter().sum(),
    };

    let mean_depth = if genome_size > 0 {
        total_bases as f64 / genome_size as f64
    } else {
        0.0
    };

    let mut result = RecordMap::new();
    result.insert("total_reads".to_string(), Value::Int(total_reads));
    result.insert("mapped_reads".to_string(), Value::Int(mapped_reads));
    result.insert("total_aligned_bases".to_string(), Value::Int(total_bases));
    result.insert("genome_size".to_string(), Value::Int(genome_size));
    result.insert("mean_depth".to_string(), Value::Float(mean_depth));
    Ok(Value::Record((result).into()))
}

/// insert_size(bam_path) -> Record
/// Calculate insert size distribution statistics from paired-end BAM.
fn builtin_insert_size(args: Vec<Value>) -> Result<Value> {
    let path = require_str(&args[0], "insert_size")?;
    let (header, mut reader) = open_bam_reader(&path)?;

    let mut sizes: Vec<i64> = Vec::new();

    let mut record = noodles_sam::alignment::RecordBuf::default();
    while read_next_bam(&mut reader, &header, &mut record)? {
        let flags = record.flags();
        if !flags.is_segmented()
            || flags.is_unmapped()
            || flags.is_mate_unmapped()
            || flags.is_secondary()
            || flags.is_supplementary()
        {
            continue;
        }

        let tlen = record.template_length();
        if tlen > 0 {
            sizes.push(tlen as i64);
        }
    }

    if sizes.is_empty() {
        let mut result = RecordMap::new();
        result.insert("count".to_string(), Value::Int(0));
        result.insert("mean".to_string(), Value::Float(0.0));
        result.insert("median".to_string(), Value::Int(0));
        result.insert("std_dev".to_string(), Value::Float(0.0));
        return Ok(Value::Record((result).into()));
    }

    sizes.sort_unstable();
    let count = sizes.len();
    let sum: i64 = sizes.iter().sum();
    let mean = sum as f64 / count as f64;
    let median = sizes[count / 2];
    let variance: f64 = sizes
        .iter()
        .map(|&s| (s as f64 - mean).powi(2))
        .sum::<f64>()
        / count as f64;
    let std_dev = variance.sqrt();

    let p25 = sizes[count / 4];
    let p75 = sizes[3 * count / 4];

    let mut result = RecordMap::new();
    result.insert("count".to_string(), Value::Int(count as i64));
    result.insert("mean".to_string(), Value::Float(mean));
    result.insert("median".to_string(), Value::Int(median));
    result.insert("std_dev".to_string(), Value::Float(std_dev));
    result.insert("p25".to_string(), Value::Int(p25));
    result.insert("p75".to_string(), Value::Int(p75));
    result.insert("min".to_string(), Value::Int(sizes[0]));
    result.insert("max".to_string(), Value::Int(sizes[count - 1]));
    Ok(Value::Record((result).into()))
}

/// mapping_rate(bam_path) -> Record
/// Calculate mapping statistics from a BAM file.
fn builtin_mapping_rate(args: Vec<Value>) -> Result<Value> {
    let path = require_str(&args[0], "mapping_rate")?;
    let (header, mut reader) = open_bam_reader(&path)?;

    let mut total: i64 = 0;
    let mut mapped: i64 = 0;
    let mut paired: i64 = 0;
    let mut proper_pair: i64 = 0;
    let mut duplicates: i64 = 0;
    let mut secondary: i64 = 0;
    let mut supplementary: i64 = 0;
    let mut primary_mapped: i64 = 0;

    let mut record = noodles_sam::alignment::RecordBuf::default();
    while read_next_bam(&mut reader, &header, &mut record)? {
        let flags = record.flags();
        total += 1;

        if flags.is_secondary() {
            secondary += 1;
            continue;
        }
        if flags.is_supplementary() {
            supplementary += 1;
            continue;
        }
        if flags.is_duplicate() {
            duplicates += 1;
        }
        if flags.is_segmented() {
            paired += 1;
        }
        if !flags.is_unmapped() {
            mapped += 1;
            primary_mapped += 1;
        }
        if flags.is_properly_segmented() {
            proper_pair += 1;
        }
    }

    let mapping_rate = if total > 0 {
        mapped as f64 / total as f64
    } else {
        0.0
    };

    let mut result = RecordMap::new();
    result.insert("total".to_string(), Value::Int(total));
    result.insert("mapped".to_string(), Value::Int(mapped));
    result.insert("primary_mapped".to_string(), Value::Int(primary_mapped));
    result.insert("paired".to_string(), Value::Int(paired));
    result.insert("proper_pair".to_string(), Value::Int(proper_pair));
    result.insert("duplicates".to_string(), Value::Int(duplicates));
    result.insert("secondary".to_string(), Value::Int(secondary));
    result.insert("supplementary".to_string(), Value::Int(supplementary));
    result.insert("mapping_rate".to_string(), Value::Float(mapping_rate));
    Ok(Value::Record((result).into()))
}

/// coverage_hist(bam_path) or coverage_hist(bam_path, bin_size) -> Table
/// Per-chromosome coverage summary.
fn builtin_coverage_hist(args: Vec<Value>) -> Result<Value> {
    let path = require_str(&args[0], "coverage_hist")?;
    // coverage_hist(bam, bin_size): one row per bin of that many bases rather
    // than per sequence. The size used to be accepted and ignored.
    let bin_size = match args.get(1) {
        None | Some(Value::Nil) => None,
        Some(Value::Int(n)) if *n > 0 => Some(*n),
        Some(other) => {
            return Err(BioLangError::type_error(
                format!("coverage_hist() bin_size must be a positive Int, got {other}"),
                None,
            ))
        }
    };
    let (header, mut reader) = open_bam_reader(&path)?;

    let ref_seqs: Vec<(String, i64)> = header
        .reference_sequences()
        .iter()
        .map(|(name, rs)| (name.to_string(), rs.length().get() as i64))
        .collect();

    let mut chrom_bases: HashMap<usize, i64> = HashMap::new();
    let mut chrom_reads: HashMap<usize, i64> = HashMap::new();
    // Per bin: (reads overlapping it, aligned bases inside it).
    let mut bins: HashMap<usize, Vec<(i64, i64)>> = HashMap::new();

    let mut record = noodles_sam::alignment::RecordBuf::default();
    while read_next_bam(&mut reader, &header, &mut record)? {
        let flags = record.flags();
        if flags.is_unmapped() || flags.is_secondary() || flags.is_supplementary() {
            continue;
        }

        if let Some(ref_id) = record.reference_sequence_id() {
            *chrom_reads.entry(ref_id).or_insert(0) += 1;
            let aligned_len = cigar_alignment_span(&record);
            *chrom_bases.entry(ref_id).or_insert(0) += aligned_len as i64;
            if let (Some(size), Some(start), Some((_, length))) = (
                bin_size,
                record.alignment_start().map(|p| usize::from(p) as i64),
                ref_seqs.get(ref_id),
            ) {
                let n_bins = ((*length + size - 1) / size).max(1) as usize;
                let slots = bins.entry(ref_id).or_insert_with(|| vec![(0, 0); n_bins]);
                // 0-based half-open [first, last) on the reference.
                let first = start - 1;
                let last = first + (aligned_len as i64).max(1);
                let mut bin = (first / size) as usize;
                while bin < slots.len() && (bin as i64) * size < last {
                    let (lo, hi) = (bin as i64 * size, (bin as i64 + 1) * size);
                    slots[bin].0 += 1;
                    slots[bin].1 += last.min(hi) - first.max(lo);
                    bin += 1;
                }
            }
        }
    }

    if let Some(size) = bin_size {
        // Every bin of each sequence that has reads, so empty stretches show
        // as zero rather than as missing rows.
        let mut rows = Vec::new();
        for (idx, (name, length)) in ref_seqs.iter().enumerate() {
            let Some(slots) = bins.get(&idx) else {
                continue;
            };
            for (bin, (reads, bases)) in slots.iter().enumerate() {
                let start = bin as i64 * size;
                let end = (start + size).min(*length);
                let width = (end - start).max(1);
                rows.push(vec![
                    Value::Str(name.clone()),
                    Value::Int(start),
                    Value::Int(end),
                    Value::Int(*reads),
                    Value::Int(*bases),
                    Value::Float(*bases as f64 / width as f64),
                ]);
            }
        }
        return Ok(Value::Table(bl_core::value::Table::new(
            vec![
                "chrom".to_string(),
                "start".to_string(),
                "end".to_string(),
                "reads".to_string(),
                "bases".to_string(),
                "mean_coverage".to_string(),
            ],
            rows,
        )));
    }

    let mut rows = Vec::new();
    for (idx, (name, length)) in ref_seqs.iter().enumerate() {
        let bases = chrom_bases.get(&idx).copied().unwrap_or(0);
        let reads = chrom_reads.get(&idx).copied().unwrap_or(0);
        let mean_cov = if *length > 0 {
            bases as f64 / *length as f64
        } else {
            0.0
        };
        rows.push(vec![
            Value::Str(name.clone()),
            Value::Int(*length),
            Value::Int(reads),
            Value::Int(bases),
            Value::Float(mean_cov),
        ]);
    }

    Ok(Value::Table(bl_core::value::Table::new(
        vec![
            "chrom".to_string(),
            "length".to_string(),
            "reads".to_string(),
            "bases".to_string(),
            "mean_coverage".to_string(),
        ],
        rows,
    )))
}

/// The GC percentage bin (0-100) of a mapped primary read, or None for a
/// read gc_bias leaves out: unmapped, secondary, supplementary, no bases or
/// nothing but Ns.
fn gc_bias_bin(flags: u16, seq: &[u8]) -> Option<usize> {
    if flags & (0x4 | 0x100 | 0x800) != 0 || seq.is_empty() || seq == b"*" {
        return None;
    }
    let counts = bio_core::seq_ops::gc_counts(seq);
    if counts.1 == 0 {
        return None;
    }
    let gc_pct = (bio_core::seq_ops::gc_fraction(counts) * 100.0).round() as usize;
    Some(gc_pct.min(100))
}

/// gc_bias(path) -> Table
/// Compute GC content vs coverage bias from a BAM, SAM or CRAM file.
/// Groups reads into GC% bins (0-100) and reports normalized coverage.
/// The format comes from the name, as read_sam and read_cram take it: a
/// `.sam` (or `.sam.gz`) file is read as SAM text, a `.cram` as CRAM (whose
/// reads must not need a reference to decode), anything else as BAM.
fn builtin_gc_bias(args: Vec<Value>) -> Result<Value> {
    let path = require_str(&args[0], "gc_bias")?;
    let lower = path.to_ascii_lowercase();

    let mut bin_counts = vec![0i64; 101];
    let mut total_reads: i64 = 0;
    let mut count = |bin: Option<usize>| {
        if let Some(bin) = bin {
            bin_counts[bin] += 1;
            total_reads += 1;
        }
    };

    if lower.ends_with(".sam") || lower.ends_with(".sam.gz") {
        let bins = crate::io::open_lines(&path, "gc_bias", "sam")?.all(|line| {
            Ok(bl_core::bio_rows::sam_read(line)?
                .map(|read| gc_bias_bin(read.flag, read.seq.as_bytes())))
        })?;
        bins.into_iter().for_each(&mut count);
    } else if lower.ends_with(".cram") {
        crate::cram::each_read(&path, "gc_bias", |read| {
            count(gc_bias_bin(read.flags().bits(), read.sequence().as_ref()))
        })?;
    } else {
        let (header, mut reader) = open_bam_reader(&path)?;
        let mut record = noodles_sam::alignment::RecordBuf::default();
        while read_next_bam(&mut reader, &header, &mut record)? {
            count(gc_bias_bin(
                record.flags().bits(),
                record.sequence().as_ref(),
            ));
        }
    }

    let expected = if total_reads > 0 {
        total_reads as f64 / 101.0
    } else {
        1.0
    };

    let mut rows = Vec::new();
    for (gc_pct, &count) in bin_counts.iter().enumerate() {
        if count > 0 {
            let normalized = count as f64 / expected;
            rows.push(vec![
                Value::Int(gc_pct as i64),
                Value::Int(count),
                Value::Float(normalized),
            ]);
        }
    }

    Ok(Value::Table(bl_core::value::Table::new(
        vec![
            "gc_pct".to_string(),
            "read_count".to_string(),
            "normalized".to_string(),
        ],
        rows,
    )))
}

/// on_target(bam_path, bed_path) -> Record
/// Calculate on-target rate: fraction of reads overlapping BED regions.
fn builtin_on_target(args: Vec<Value>) -> Result<Value> {
    let bam_path = require_str(&args[0], "on_target")?;
    let bed_path = require_str(&args[1], "on_target")?;

    // Load BED regions
    let targets =
        crate::io::open_lines(&bed_path, "on_target", "bed")?.all(bl_core::bio_rows::bed_values)?;
    let mut regions: HashMap<String, Vec<(i64, i64)>> = HashMap::new();
    for target in targets {
        if let [Value::Str(chrom), Value::Int(start), Value::Int(end), ..] = target.as_slice() {
            let region = regions.entry(chrom.clone()).or_default();
            region.push((*start, *end));
        }
    }
    for intervals in regions.values_mut() {
        intervals.sort_unstable();
    }

    let (header, mut reader) = open_bam_reader(&bam_path)?;
    let ref_names: Vec<String> = header
        .reference_sequences()
        .keys()
        .map(|n| n.to_string())
        .collect();

    let mut total: i64 = 0;
    let mut on_target: i64 = 0;
    let mut off_target: i64 = 0;

    let mut record = noodles_sam::alignment::RecordBuf::default();
    while read_next_bam(&mut reader, &header, &mut record)? {
        let flags = record.flags();
        if flags.is_unmapped() || flags.is_secondary() || flags.is_supplementary() {
            continue;
        }
        total += 1;

        let ref_id = match record.reference_sequence_id() {
            Some(id) => id,
            None => {
                off_target += 1;
                continue;
            }
        };

        let chrom = match ref_names.get(ref_id) {
            Some(name) => name.as_str(),
            None => {
                off_target += 1;
                continue;
            }
        };

        let pos = record
            .alignment_start()
            .map(|p| usize::from(p) as i64 - 1) // 0-based
            .unwrap_or(0);
        let aligned_len = cigar_alignment_span(&record) as i64;
        let end = pos + aligned_len;

        // Binary search for overlapping intervals
        if let Some(intervals) = regions.get(chrom) {
            let idx = intervals.partition_point(|&(_, e)| e <= pos);
            let mut found = false;
            for &(istart, iend) in &intervals[idx..] {
                if istart >= end {
                    break;
                }
                if iend > pos && istart < end {
                    found = true;
                    break;
                }
            }
            if found {
                on_target += 1;
            } else {
                off_target += 1;
            }
        } else {
            off_target += 1;
        }
    }

    let on_target_rate = if total > 0 {
        on_target as f64 / total as f64
    } else {
        0.0
    };

    let mut result = RecordMap::new();
    result.insert("total_reads".to_string(), Value::Int(total));
    result.insert("on_target".to_string(), Value::Int(on_target));
    result.insert("off_target".to_string(), Value::Int(off_target));
    result.insert("on_target_rate".to_string(), Value::Float(on_target_rate));
    Ok(Value::Record((result).into()))
}
